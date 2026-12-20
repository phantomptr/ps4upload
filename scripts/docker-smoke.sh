#!/usr/bin/env bash
# Start a built engine image and check what someone running it meets first.
#
#   scripts/docker-smoke.sh <image> [--webui]
#
# SMOKE_BASE_PATH=/ps4 runs it under that URL prefix (PS4UPLOAD_BASE_URL). SMOKE_EXPECT_HELPER=1
# fails an image without the helper built in. SMOKE_PORT picks the
# host port (19323). Needs docker and curl; touches no console.
set -euo pipefail

image="$1"
webui="${2:-}"
name="ps4upload-smoke-$$"
port="${SMOKE_PORT:-19323}"
prefix="${SMOKE_BASE_PATH:-}"
base="http://127.0.0.1:${port}${prefix}"
tmp="$(mktemp -d)"
prefix_env=()
if [ -n "$prefix" ]; then prefix_env=(-e "PS4UPLOAD_BASE_URL=${prefix}/"); fi

cleanup() {
  if [ "${ok:-0}" != 1 ]; then docker logs "$name" 2>&1 | tail -40 || true; fi
  docker rm -f "$name" >/dev/null 2>&1 || true
  rm -rf "$tmp"
}
trap cleanup EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }

wait_up() {
  for _ in $(seq 1 30); do
    curl -sS -m 2 -o /dev/null "$base/api/version" 2>/dev/null && return 0
    sleep 1
  done
  fail "the engine never answered on port $port"
}

# 1. Without PS4UPLOAD_ALLOW_IP, another computer is refused, and told what to set. The runner
#    reaches the container through Docker's NAT, so it is "another computer" here.
docker run -d --name "$name" -p "${port}:19310" ${prefix_env[@]+"${prefix_env[@]}"} "$image" >/dev/null
wait_up
code="$(curl -sS -m 5 -o "$tmp/refused.json" -w '%{http_code}' "$base/api/version")"
[ "$code" = 403 ] || fail "without PS4UPLOAD_ALLOW_IP another computer got $code, not 403"
grep -q PS4UPLOAD_ALLOW_IP "$tmp/refused.json" || fail "the refusal does not name PS4UPLOAD_ALLOW_IP"
echo "ok: another computer is refused until PS4UPLOAD_ALLOW_IP lets it in"
docker rm -f "$name" >/dev/null

# 2. Let in, it answers.
docker run -d --name "$name" -p "${port}:19310" -e PS4UPLOAD_ALLOW_IP=0.0.0.0/0 \
  ${prefix_env[@]+"${prefix_env[@]}"} "$image" >/dev/null
wait_up
curl -fsS -m 5 "$base/api/version" | grep -q '"name":"ps4upload-engine"' \
  || fail "GET $prefix/api/version did not answer"
echo "ok: the engine answers through the published port"

# A release image must carry the helper (SMOKE_EXPECT_HELPER=1 in docker-engine.yml's release build).
if [ "${SMOKE_EXPECT_HELPER:-0}" = 1 ]; then
  curl -fsS -m 5 "$base/api/version" | grep -q '"helper_bundled":true' \
    || fail "the helper is not built into this engine"
  echo "ok: the helper is built in"
fi

# RAR archives are read by the separate ps4upload-unrar program next to the engine (UnRAR is
# never linked into the engine): an image without it cannot open a .rar.
docker run --rm --entrypoint /ps4upload-unrar "$image" --version | grep -q '^ps4upload-unrar ' \
  || fail "the RAR helper /ps4upload-unrar is missing or does not run"
echo "ok: the RAR helper is next to the engine"

# A page on another site is refused even from an allowed computer.
code="$(curl -sS -m 5 -o /dev/null -w '%{http_code}' -X POST -H 'Origin: https://evil.example' \
  "$base/api/ps4/shutdown?addr=192.0.2.1")"
[ "$code" = 403 ] || fail "a request from another site got $code, not 403"
echo "ok: a page on another site is refused"

if [ "$webui" = "--webui" ]; then
  ctype="$(curl -fsS -m 5 -o /dev/null -w '%{content_type}' "$base/")" || fail "the web UI did not load"
  case "$ctype" in text/html*) ;; *) fail "the web UI served $ctype, not HTML" ;; esac
  page="$(curl -fsS -m 5 "$base/")"
  grep -q "name=\"ps4upload-base\" content=\"${prefix}\"" <<<"$page" || fail "the page was not told its prefix"
  # The app's own bundle (type="module"); the small classic scripts in <head> come before it.
  script="$(grep -oE '<script type="module"[^>]+src="[^"]+"' <<<"$page" | head -1 | sed -E 's/.*src="([^"]+)"/\1/')"
  [ -n "$script" ] || fail "the page names no script"
  case "$script" in "$prefix"/assets/*) ;; *) fail "the page names $script, not $prefix/assets/..." ;; esac
  ctype="$(curl -fsS -m 5 -o /dev/null -w '%{content_type}' "http://127.0.0.1:${port}${script}")" \
    || fail "$script did not load"
  case "$ctype" in *javascript*) ;; *) fail "$script served $ctype, not JavaScript" ;; esac
  echo "ok: the web UI loads, knows its prefix and finds its script"
fi

for _ in $(seq 1 40); do
  status="$(docker inspect -f '{{.State.Health.Status}}' "$name")"
  [ "$status" = healthy ] && break
  sleep 2
done
[ "$status" = healthy ] || fail "the container's health is '$status', not healthy"
echo "ok: the built-in health check reports healthy"

if docker logs "$name" 2>&1 | grep -qiE 'permission denied|no AVA1 identity|no data folder'; then
  fail "the engine could not keep its files in /data"
fi
echo "ok: the engine keeps its files in /data"

# 3. A Compose `user:` override must still be able to keep its files.
docker rm -f "$name" >/dev/null
docker run -d --name "$name" --user 1000:1000 -p "${port}:19310" -e PS4UPLOAD_ALLOW_IP=0.0.0.0/0 \
  ${prefix_env[@]+"${prefix_env[@]}"} "$image" >/dev/null
wait_up
curl -fsS -m 5 "$base/api/version" >/dev/null || fail "as uid 1000, the engine did not answer"
if docker logs "$name" 2>&1 | grep -qiE 'permission denied|no AVA1 identity|no data folder'; then
  fail "as uid 1000, the engine could not keep its files in /data"
fi
echo "ok: a user: override (uid 1000) works"

ok=1
echo "docker smoke test passed: $image"
