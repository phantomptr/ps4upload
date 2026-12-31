# PS4Upload: `make help` lists the targets.
SHELL := /bin/bash
VERSION := $(shell cat VERSION)

# PS4 Payload SDK: /opt first, then ~/opt (scripts/install-ps4-sdk.sh installs one of them).
PS4_PAYLOAD_SDK ?= $(firstword $(wildcard /opt/ps4-payload-sdk/toolchain/orbis.mk $(HOME)/opt/ps4-payload-sdk/toolchain/orbis.mk))
ifneq ($(findstring toolchain/orbis.mk,$(PS4_PAYLOAD_SDK)),)
override PS4_PAYLOAD_SDK := $(patsubst %/toolchain/orbis.mk,%,$(PS4_PAYLOAD_SDK))
endif
# macOS: an LLVM folder with ld.lld (Homebrew's llvm no longer ships it).
LLVM_CONFIG ?= $(firstword $(wildcard /opt/ps4-llvm/bin/llvm-config $(HOME)/opt/ps4-llvm/bin/llvm-config))
export PS4_PAYLOAD_SDK LLVM_CONFIG

PS4_HOST ?=
PS4_PORT ?= 9021
PS4_FTP_PORT ?= 2121
# Payloads to start after a boot, before the helper (ps4-restore), e.g. an FTP server and a DNS
# filter: PS4_BOOT_PAYLOADS="$HOME/payloads/ftpsrv-ps4.elf $HOME/payloads/nanodns-ps4.elf"
PS4_BOOT_PAYLOADS ?=

.PHONY: all help setup install-sdk payload preflight send-payload hello send-hello ps4-log ps4-restore smoke-ps4 engine engine-release client run-client \
        test test-engine test-client fmt lint clean hub test-hub hub-lock play play-ps4 play-pkg test-play \
        minion test-minion

all: payload engine client

help:
	@echo "PS4Upload $(VERSION)"
	@echo "  make install-sdk     PS4 Payload SDK (+ macOS LLVM folder with ld.lld)"
	@echo "  make setup           npm ci for the client; fetch the engine's crates"
	@echo "  make elfldr          our own build of the PS4 ELF loader (checked in; third_party/elfldr)"
	@echo "  make payload         payload/ps4upload.elf (SDK: $(or $(PS4_PAYLOAD_SDK),not found))"
	@echo "  make preflight       check the helper's libraries and imports against the SDK"
	@echo "  make send-payload PS4_HOST=<ip>   send the helper to the PS4's loader ($(PS4_PORT))"
	@echo "  make send-hello PS4_HOST=<ip>     send the tiny test payload instead (loader check)"
	@echo "  make ps4-log PS4_HOST=<ip>        read the helper's startup log over FTP (port $(PS4_FTP_PORT))"
	@echo "  make ps4-restore PS4_HOST=<ip> [PS4_BOOT_PAYLOADS=\"a.elf b.elf\"]  after a boot: those, then the helper"
	@echo "  make smoke-ps4 PS4_HOST=<ip> [SMOKE_ARGS=--stop]   hardware smoke test (tests/smoke-ps4.mjs)"
	@echo "  make engine         engine debug build;  make engine-release for release"
	@echo "  make client          the app's web UI;    make run-client for the desktop dev app"
	@echo "  make hub / test-hub  the Play Together hub (engine/crates/ps4upload-hub): build / fmt, clippy, tests"
	@echo "  make hub-lock        refresh the hub's container lock from engine/Cargo.lock"
	@echo "  make play            PS4Upload Play (apps/play): the PS4 package and the PS5 folder and zip (Docker)"
	@echo "  make play-ps4        only the PS4 package: apps/play/dist/PS4Upload-Play-$(VERSION)-ps4.pkg"
	@echo "  make play-pkg        both packages: apps/play/dist/PS4Upload-Play-$(VERSION)-ps4.pkg and Play-for-PS5-FAKE99265-$(VERSION).pkg"
	@echo "  make test-play       PS4Upload Play's and PS4Upload Minion's host tests (no Docker)"
	@echo "  make minion          PS4Upload Minion's PS4 package: apps/minion/dist/Minion-FAKE99266-$(VERSION).pkg"
	@echo "  make test-minion     PS4Upload Minion's host tests (no Docker)"
	@echo "  make android-init / ios-init   the phone projects (gen/, gitignored), patched as CI does"
	@echo "  make test            engine fmt/clippy/tests + client typecheck/lint/tests"
	@echo "  make stress-new-tests  run each new or changed test 20 times (ASan + UBSan, CPU load, slowed)"
	@echo "  make fuzz-smoke      every fuzz target for 20 s (needs cargo-fuzz + nightly; skips without)"
	@echo "  make fmt / lint      format / lint everything"
	@echo "  make clean"
	@echo "  make release-check   quick pre-release checks, one summary (FULL=1: with the tests; RELEASING.md)"
	@echo "  make security        known-vulnerable dependencies, licenses, pinned actions, secrets"
	@echo "  make sync-version [V=x.y.z]   sync every version file to VERSION (or set it first)"
	@echo "  make dist            a desktop bundle for this computer (heavy)"
	@echo "  make fast-release V=x.y.z     PR, gate, merge, tag, publish, verify"

install-sdk:
	scripts/install-ps4-sdk.sh

setup:
	git submodule update --init --recursive
	cd client && npm ci
	cd engine && cargo fetch

payload:
	@test -n "$(PS4_PAYLOAD_SDK)" || { echo "PS4 Payload SDK not found: run make install-sdk"; exit 1; }
	$(MAKE) -C payload

# PS4Upload's own build of the ELF loader (third_party/elfldr/README.md). Its ELF is checked in:
# rebuild it only after changing the sources there.
.PHONY: elfldr
elfldr:
	@test -n "$(PS4_PAYLOAD_SDK)" || { echo "PS4 Payload SDK not found: run make install-sdk"; exit 1; }
	$(MAKE) -C third_party/elfldr
	scripts/ps4-preflight.sh third_party/elfldr/elfldr-ps4.elf
	scripts/ps4-preflight.sh third_party/elfldr/elfldr-ps4-lean.elf

preflight: payload
	scripts/ps4-preflight.sh payload/ps4upload.elf

send-payload: preflight
	@test -n "$(PS4_HOST)" || { echo "usage: make send-payload PS4_HOST=<ps4 ip>"; exit 1; }
	@echo "One helper send per session; wait for status + 2 min before another."
	cd engine && cargo run -q -p ps4upload-engine -- send-payload --host $(PS4_HOST) --port $(PS4_PORT) ../payload/ps4upload.elf

hello:
	@test -n "$(PS4_PAYLOAD_SDK)" || { echo "PS4 Payload SDK not found: run make install-sdk"; exit 1; }
	$(MAKE) -C payload hello
	scripts/ps4-preflight.sh payload/hello.elf

send-hello: hello
	@test -n "$(PS4_HOST)" || { echo "usage: make send-hello PS4_HOST=<ps4 ip>"; exit 1; }
	cd engine && cargo run -q -p ps4upload-engine -- send-payload --host $(PS4_HOST) --port $(PS4_PORT) ../payload/hello.elf

# Read-only: the helper's startup logs and hello.txt, from the console's FTP server.
ps4-log:
	@test -n "$(PS4_HOST)" || { echo "usage: make ps4-log PS4_HOST=<ps4 ip>"; exit 1; }
	@for f in ps4upload/startup.log.old ps4upload/startup.log ps4upload_startup.log ps4upload/hello.txt ps4upload/ava1_events.log ps4upload/stderr.log; do \
	  echo "== /data/$$f"; \
	  curl -s --max-time 8 "ftp://$(PS4_HOST):$(PS4_FTP_PORT)/data/$$f" || echo "(not there or FTP did not answer)"; \
	done

# After a PS4 boot: each PS4_BOOT_PAYLOADS file, then the helper, to the ELF loader. The helper is
# checked by its own port (9130), never by connecting to the loader (a connect counts as a send).
ps4-restore: preflight engine
	@test -n "$(PS4_HOST)" || { echo "usage: make ps4-restore PS4_HOST=<ps4 ip> [PS4_BOOT_PAYLOADS=...]"; exit 1; }
	@for f in $(PS4_BOOT_PAYLOADS); do \
	  echo "== $$f"; \
	  engine/target/debug/ps4upload-engine send-payload --host $(PS4_HOST) --port $(PS4_PORT) "$$f" || exit 1; \
	  sleep 3; \
	done
	@echo "== the helper"
	@engine/target/debug/ps4upload-engine send-payload --host $(PS4_HOST) --port $(PS4_PORT) payload/ps4upload.elf
	@for i in $$(seq 1 30); do nc -z -G 1 $(PS4_HOST) 9130 2>/dev/null && { echo "helper ready on 9130"; exit 0; }; sleep 1; done; \
	  echo "the helper did not open 9130 in 30 s: make ps4-log PS4_HOST=$(PS4_HOST)"; exit 1

smoke-ps4: engine
	@test -n "$(PS4_HOST)" || { echo "usage: make smoke-ps4 PS4_HOST=<ps4 ip> [SMOKE_ARGS=--stop]"; exit 1; }
	node tests/smoke-ps4.mjs --ps4=$(PS4_HOST) $(SMOKE_ARGS)

# The engine and its RAR helper ps4upload-unrar, which it looks for next to itself (UnRAR is never
# linked into the engine: LICENSES/UnRAR-exception.md).
engine:
	cd engine && cargo build -p ps4upload-engine -p ps4upload-unrar

engine-release:
	cd engine && cargo build --release -p ps4upload-engine -p ps4upload-unrar

client:
	cd client && npm run build

run-client:
	cd client && npm run tauri dev

test: test-engine test-client

test-engine:
	cd engine && cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo build -p ps4upload-unrar && \
	if cargo nextest --version >/dev/null 2>&1; then cargo nextest run --workspace && cargo test --workspace --doc; else cargo test --workspace; fi

# The Tailscale core (tailnet/): its unit tests, ASan + UBSan.
.PHONY: test-tailnet
test-tailnet:
	$(MAKE) -s -C tailnet test

test-client:
	cd client && npm run typecheck && npm run lint && npm test

# The Play Together hub (engine/crates/ps4upload-hub, deploy/FLY.md): its own server program.
hub:
	cd engine && cargo build -p ps4upload-hub

test-hub:
	cd engine && cargo fmt -p ps4upload-hub -- --check && cargo clippy -p ps4upload-hub --all-targets -- -D warnings && cargo test -p ps4upload-hub

# PS4Upload Play (apps/play/README.md): the console app. The PS4 build is the main one; never
# launch its package on a PS5 (apps/play/docs/PS4.md).
play:
	$(MAKE) -C apps/play ps4
	$(MAKE) -C apps/play release

play-ps4:
	$(MAKE) -C apps/play ps4

play-pkg: play
	$(MAKE) -C apps/play pkg

test-play:
	$(MAKE) -C apps/play unit
	$(MAKE) -C apps/minion unit

# PS4Upload Minion (apps/minion): the small PS4 app that opens Minion in the PS4's Internet
# Browser. Built with Play's image and toolchain; never launch it on a PS5 either.
minion:
	$(MAKE) -C apps/minion ps4

test-minion:
	$(MAKE) -C apps/minion unit

# The hub's container builds from deploy/Cargo.lock, pruned from engine/Cargo.lock: run after
# the hub's dependencies or engine/Cargo.lock change (CI fails when it is stale).
hub-lock:
	sh engine/crates/ps4upload-hub/deploy/refresh-lock.sh

fmt:
	cd engine && cargo fmt --all
	cd client && npx prettier --write "src/**/*.{ts,tsx}" --log-level warn

lint:
	cd engine && cargo clippy --workspace --all-targets -- -D warnings
	cd client && npm run lint

clean:
	-$(MAKE) -C payload clean
	cd engine && cargo clean
	rm -rf client/dist

# AVA1 app schema -> Rust (engine) + C (payload). Run after editing protocol/ps4upload-ava1/app.toml.
.PHONY: ava1-app-gen
ava1-app-gen:
	cargo run -q --manifest-path third_party/ava1/Cargo.toml -p ava1-gen -- --ext app \
		--schema protocol/ps4upload-ava1/app.toml --rust engine/crates/ps4upload-ava1/src/app_gen.rs \
		--c-dir payload/gen --source protocol/ps4upload-ava1/app.toml --regenerate 'run `make ava1-app-gen`' $(ARGS)

# Release tooling (RELEASING.md).
.PHONY: sync-version release-check test-scripts stress-new-tests security dist fast-release

# Sync every version file to VERSION; `make sync-version V=0.0.2` sets VERSION first.
sync-version:
	node scripts/update-version.js $(V)

# The quick checks a release PR must pass (scripts/release/release-check.sh: version sync, Tauri
# versions, i18n, the scripts' tests, shellcheck, the security scan). FULL=1 adds the engine,
# client and payload host tests (heavy).
release-check:
	scripts/release/release-check.sh $(if $(FULL),--full,)

test-scripts:
	node --test scripts/*.test.mjs scripts/release/*.test.mjs scripts/stats/*.test.mjs .github/scripts/*.test.mjs

# Each test this branch added or changed, 20 runs (scripts/stress-new-tests.mjs; ci's
# stress-new-tests job). STRESS_ARGS="--files payload/tests/x.c --runs 5" and the like.
stress-new-tests:
	@node scripts/stress-new-tests.mjs $(STRESS_ARGS)

# Fuzz targets for every parser (engine/fuzz, its own workspace; see its README): builds them and
# runs each for FUZZ_SECONDS (20). Skips with a message without cargo-fuzz or a nightly toolchain.
# `make fuzz-smoke FUZZ_TARGETS="sfo helper_c"` runs only those. Not in the PR gate.
.PHONY: fuzz-smoke
FUZZ_SECONDS ?= 20
fuzz-smoke:
	@FUZZ_SECONDS=$(FUZZ_SECONDS) bash scripts/fuzz-smoke.sh $(FUZZ_TARGETS)

# cargo audit, cargo deny, npm audit, pinned workflow actions, gitleaks (CI's security-scan job).
security:
	bash scripts/security-scan.sh

# A desktop bundle for this computer, like publish.yml builds: the engine and its RAR helper as
# the app's sidecars (client/src-tauri/binaries/ps4upload-{engine,unrar}-<host triple>) and the
# helper ELF as a resource.
# Heavy: a full release build of the engine and the app.
HOST_TRIPLE = $(shell rustc -vV | sed -n 's/^host: //p')
EXE_EXT = $(if $(findstring windows,$(HOST_TRIPLE)),.exe,)
dist: payload engine-release
	mkdir -p client/src-tauri/binaries
	cp engine/target/release/ps4upload-engine$(EXE_EXT) client/src-tauri/binaries/ps4upload-engine-$(HOST_TRIPLE)$(EXE_EXT)
	cp engine/target/release/ps4upload-unrar$(EXE_EXT) client/src-tauri/binaries/ps4upload-unrar-$(HOST_TRIPLE)$(EXE_EXT)
	cd client && npm run build:vite && npx tauri build --config src-tauri/tauri.release.conf.json
	@echo "Bundles: client/src-tauri/target/release/bundle/"

# The phone projects (client/src-tauri/gen, gitignored), scaffolded and patched the way publish.yml
# does it. android-init needs the Android SDK, an NDK and a JDK (25 LTS); ios-init needs Xcode. The
# APK and IPA are built by publish.yml (build-android, build-ios) and ios.yml.
.PHONY: android-init ios-init
android-init:
	cd client && npx tauri android init
	bash scripts/release/android-postinit-patch.sh

ios-init:
	cd client && npx tauri ios init
	bash scripts/release/ios-postinit-patch.sh

# PR, gate, merge, tag, publish, verify: `make fast-release V=0.0.2` (NOGATE=1 merges at once).
fast-release:
	@test -n "$(V)" || { echo "usage: make fast-release V=X.Y.Z [NOGATE=1]"; exit 1; }
	scripts/release/fast-release.sh $(V) $(if $(NOGATE),--no-gate,)
