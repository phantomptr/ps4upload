#!/usr/bin/env bash
#
# Make PS4Upload's own macOS signing certificate and give it to the release workflow. The owner
# runs this ONCE, on their Mac:
#
#   scripts/release/make-macos-cert.sh
#
# It makes a self-signed code-signing certificate (CN "PS4Upload", 20 years) and its key,
# exports both as a password-protected ~/ps4upload-macos-signing.p12, checks that macOS can
# import it and find a code-signing identity in it, and sets the two repository secrets
# publish.yml reads (scripts/release/macos-sign.sh):
#   MACOS_SIGNING_P12_BASE64    the .p12, base64 on one line
#   MACOS_SIGNING_P12_PASSWORD  its password (made here, never printed)
#
# Every release must be signed with this same certificate: that is what keeps the folder access
# people allowed across updates. A new one resets it for everyone once. So it refuses to run
# again while ~/ps4upload-macos-signing.p12 exists or the secret is already set
# (FORCE=1 replaces the secrets anyway; it still never overwrites the .p12).
#
# The password goes on the clipboard (pbcopy) for the password manager; it is never printed.
#
# Needs: openssl, gh (logged in, with admin rights on the repository), macOS's security tool.

set -euo pipefail

REPO=phantomptr/ps4upload
OUT="$HOME/ps4upload-macos-signing.p12"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# macOS's own base64: a Homebrew one may be first on PATH and write CRLF line breaks.
B64=/usr/bin/base64

die() {
  echo "error: $*" >&2
  exit 1
}

[ "$(uname -s)" = Darwin ] || die "run this on a Mac (it checks the certificate with macOS's security tool)"
command -v openssl >/dev/null || die "openssl is missing"
command -v gh >/dev/null || die "gh is missing (brew install gh, then gh auth login)"
[ -x "$B64" ] || die "$B64 is missing"
[ -x "$HERE/macos-sign.sh" ] || die "$HERE/macos-sign.sh is missing"
gh auth status >/dev/null 2>&1 || die "gh is not logged in (gh auth login)"

[ ! -e "$OUT" ] || die "$OUT already exists. Releases must keep using that certificate; to set
the secrets from it again, see RELEASING.md (\"macOS signing\")."
if gh secret list -R "$REPO" | awk '{ print $1 }' | grep -qx MACOS_SIGNING_P12_BASE64 \
  && [ "${FORCE:-0}" != 1 ]; then
  die "$REPO already has MACOS_SIGNING_P12_BASE64. Replacing it resets every Mac user's folder
access once. Run with FORCE=1 if that is really what you want."
fi

umask 077
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

cat >"$work/cert.cnf" <<'EOF'
[req]
distinguished_name = dn
prompt = no
x509_extensions = v3

[dn]
CN = PS4Upload

[v3]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
subjectKeyIdentifier = hash
EOF

echo "Making the certificate (CN PS4Upload, code signing, 20 years)..."
openssl req -x509 -newkey rsa:3072 -sha256 -days 7305 -nodes \
  -config "$work/cert.cnf" -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null \
  || die "openssl could not make the certificate"

pass="$(openssl rand -base64 24 | tr -d '/+=\n')"
[ "${#pass}" -ge 20 ] || die "could not make a password"

# 3DES and a SHA-1 MAC: the .p12 format macOS's security tool imports, with LibreSSL (macOS's
# openssl) and OpenSSL 3 alike.
P12_PASS="$pass" openssl pkcs12 -export -name PS4Upload \
  -inkey "$work/key.pem" -in "$work/cert.pem" \
  -certpbe PBE-SHA1-3DES -keypbe PBE-SHA1-3DES -macalg sha1 \
  -passout env:P12_PASS -out "$work/id.p12" \
  || die "openssl could not export the .p12"

# The value set as the secret: one line, only base64 characters, and it decodes to the file.
b64="$("$B64" -i "$work/id.p12" | tr -d '\r\n')"
[[ "$b64" =~ ^[A-Za-z0-9+/=]+$ ]] || die "the base64 of the .p12 has other characters in it"
printf '%s' "$b64" | "$B64" -D >"$work/check.p12" || die "the base64 does not decode"
cmp -s "$work/id.p12" "$work/check.p12" || die "the base64 does not decode back to the .p12"

# What the release workflow does with it, in a keychain of its own that is removed right after
# (the login keychain and its search list are left alone).
echo "Checking that macOS finds a code-signing identity in it..."
(
  export MACOS_SIGNING_P12_BASE64="$b64" MACOS_SIGNING_P12_PASSWORD="$pass"
  export MACOS_SIGNING_SEARCH_LIST=0 RUNNER_TEMP="$work"
  unset GITHUB_ENV
  trap '"$HERE/macos-sign.sh" cleanup' EXIT
  "$HERE/macos-sign.sh" setup
) || die "macOS could not use the certificate; nothing was set"

cp "$work/id.p12" "$OUT"
chmod 600 "$OUT"

echo "Setting the repository secrets on $REPO..."
gh secret set MACOS_SIGNING_P12_BASE64 -R "$REPO" --body "$b64"
gh secret set MACOS_SIGNING_P12_PASSWORD -R "$REPO" --body "$pass"

# The password is never printed: it goes on the clipboard for the password manager, and the
# clipboard is cleared once the owner says it is saved.
printf '%s' "$pass" | pbcopy
cat <<EOF

Done. Releases from now on are signed with this certificate (and the same one every time).

Save these two in your password manager NOW. Without them the next certificate would be a new
one, and every Mac user would be asked for folder access again once:
  1. the file  $OUT
  2. its password: it is on your clipboard now (paste it into the password manager entry)

EOF
if [ -t 0 ]; then
  read -r -p "Press Enter once both are saved (this clears the clipboard)... " _
  printf '' | pbcopy
  echo "Clipboard cleared."
else
  echo "Clear the clipboard after you saved the password."
fi
