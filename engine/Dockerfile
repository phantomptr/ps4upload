# PS4Upload's two images, from one build of the engine:
#   engine  the engine alone, for the desktop app on another computer or for scripts
#   webui   the engine with the app in it: open http://<server>:19310 in a browser on your network
#           (the default)
# Build context is the REPO ROOT, not engine/:
#   docker build -f engine/Dockerfile --target engine -t ps4upload-engine .
#   docker build -f engine/Dockerfile --target webui -t ps4upload-engine-webui .
# Published images (multi-arch, .github/workflows/docker-engine.yml):
#   docker pull ghcr.io/phantomptr/ps4upload-engine:latest
#   docker pull ghcr.io/phantomptr/ps4upload-engine-webui:latest
#
# Run one on a Linux server with engine/compose.yaml, or the same by hand:
#   docker run -d --network host -v ps4upload-data:/data -v /srv/ps4/pkgs:/pkgs:ro \
#     -e PS4UPLOAD_ALLOW_IP=192.168.1.0/24 ghcr.io/phantomptr/ps4upload-engine-webui
# then open http://<this server's LAN address>:19310 from a computer PS4UPLOAD_ALLOW_IP lets in.
#
# In a browser, the app has no file picker for this server's files: type the path as the
# container sees it (/pkgs/game.pkg for the folder mounted above). Downloads from the PS4 go to
# the browser's own downloads.
#
# Settings (environment):
#   PS4UPLOAD_ENGINE_PORT  the API's port (19310)
#   PS4UPLOAD_BIND         where it listens: every interface unless set (0.0.0.0 here too);
#                          127.0.0.1 for this computer only
#   PS4UPLOAD_ALLOW_IP     which other computers may use it: addresses or ranges, comma-separated.
#                          Without it every other computer gets a 403 that names its address.
#   PS4UPLOAD_BASE_URL     a path to answer under (/ps4), behind a reverse proxy
#   PS4UPLOAD_HELPER_ELF   a different helper to send instead of the one built in
#
# Host networking (Linux): finding PS4s on the network is a UDP broadcast, and Stream & install
# has the PS4 download the package from this computer (port 19311). Neither works through
# Docker's default bridge network. Docker Desktop (macOS, Windows) cannot do host networking.
#
# SECURITY: neither the engine nor its web UI has a password. Anyone PS4UPLOAD_ALLOW_IP lets in
# can install, delete and read files on your PS4. Only list computers on a network you trust;
# never publish the engine to the internet.
#
# The PS4 helper (ps4upload.elf) is built into the engine when it is staged at
# engine/crates/ps4upload-engine/payload/ps4upload.elf before the build (the release workflow
# builds it with the PS4 Payload SDK and puts it there). Without it the image still builds, and
# the app cannot send the helper to a PS4 unless PS4UPLOAD_HELPER_ELF points at one.

# ── The app (client/dist): the same files for every architecture ────────────
FROM --platform=$BUILDPLATFORM node:26.15.1-alpine3.25@sha256:5f34ae846dc28d3666d2929d94301a3cf79ca946c36f467525ee869dfb171e33 AS frontend

# The client at its place in the repo: its build reads ../VERSION and ../CHANGELOG.md.
WORKDIR /repo/client
COPY client/package.json client/package-lock.json ./
RUN npm ci --silent --no-audit --no-fund
COPY client/ .
COPY VERSION CHANGELOG.md ../
# Relative paths: the engine makes them absolute under its prefix (PS4UPLOAD_BASE_URL) when it
# serves the page, so one image runs at any prefix.
RUN npm run build:vite

# ── The engine ──────────────────────────────────────────────────────────────
FROM rust:1.100.1-alpine3.25@sha256:1906bb6dd3d6de828a5b0707f06fb35c1f1de4e79c3bceb0193df54e7caa6d32 AS builder

# The bundled SQLite (rusqlite, the PS4's games list) is C, and the UnRAR source the RAR helper
# ps4upload-unrar compiles is C++: both built against musl, linked static.
# mimalloc is for the compiler alone (below).
RUN apk add --no-cache musl-dev gcc g++ make mimalloc3

WORKDIR /build
# The MCP server serves API.md to agents (src/mcp/resources.rs).
COPY API.md ./
COPY engine engine
# engine/Cargo.toml patches `unrar` and `sevenz-rust2` to the vendored copies here (../third_party
# from engine/): without them cargo fails with "unable to update /build/third_party/...".
COPY third_party third_party
# The Tailscale core (crates/ps4upload-tailnet builds it with third_party/ava1, a git submodule:
# `git submodule update --init` before a build by hand).
COPY tailnet tailnet
WORKDIR /build/engine
# --locked: the lockfile must already match Cargo.toml. ps4upload-unrar is the RAR helper the
# engine starts (UnRAR is never linked into the engine: LICENSES/UnRAR-exception.md). It goes
# next to the engine below. The programs alone stay in the layer: the build's other
# files are over a gigabyte, too much for a build cache.
# How many crates are compiled at once: every processor unless set. Fewer need less memory.
ARG CARGO_BUILD_JOBS
# musl's own allocator is slow with the compiler's many threads: with mimalloc this took 11 minutes
# instead of 24 (4 cores), and the programs are the same.
RUN LD_PRELOAD=/usr/lib/libmimalloc.so.3 cargo build --locked --release --target-dir /tmp/target -p ps4upload-engine -p ps4upload-unrar \
  && mkdir /out && mv /tmp/target/release/ps4upload-engine /tmp/target/release/ps4upload-unrar /out/ \
  && rm -r /tmp/target

# scratch has no /tmp and no mkdir: make them here and copy them across. /data is world-writable
# (sticky, like /tmp) so a Compose `user:` override can still keep its state there; its owner
# is the default runtime user.
RUN mkdir -p /rootfs/tmp /rootfs-data/data && chmod 1777 /rootfs/tmp /rootfs-data/data

# ── The engine alone ────────────────────────────────────────────────────────
FROM scratch AS engine
COPY LICENSE /LICENSE
COPY --from=builder /out/ps4upload-engine /ps4upload-engine
# The engine looks for the RAR helper next to its own binary.
COPY --from=builder /out/ps4upload-unrar /ps4upload-unrar
# Copied as children of /rootfs: copying a directory applies only its contents.
COPY --from=builder /rootfs/ /
COPY --from=builder --chown=65532:65532 /rootfs-data/ /
# The engine's data folder: its key for talking to the helper, its log, bug reports. Mount a
# volume on it so they survive an upgrade (`-v ps4upload-data:/data`); with a new key a helper
# already running on the PS4 has to be sent again or paired.
ENV HOME=/data TMPDIR=/tmp PS4UPLOAD_DATA_DIR=/data PS4UPLOAD_BIND=0.0.0.0
VOLUME ["/data"]
EXPOSE 19310
# Stream & install: the PS4 downloads the package from here.
EXPOSE 19311
# Unprivileged (65532, "nonroot" by convention; scratch has no /etc/passwd and needs none).
USER 65532:65532
# No shell or HTTP client in scratch: the engine probes itself (GET /api/version, no PS4 needed).
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD ["/ps4upload-engine", "--healthcheck"]
ENTRYPOINT ["/ps4upload-engine"]

# ── The engine with the app in it ───────────────────────────────────────────
FROM engine AS webui
COPY --from=frontend /repo/client/dist/ /webui/
ENV PS4UPLOAD_WEBUI_DIR=/webui
