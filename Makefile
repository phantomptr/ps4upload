# PS4Upload: `make help` lists the targets.
SHELL := /bin/bash
VERSION := $(shell cat VERSION)

# PS4 Payload SDK: /opt first, then ~/opt (scripts/install-ps4-sdk.sh installs one of them).
PS4_PAYLOAD_SDK ?= $(firstword $(wildcard /opt/ps4-payload-sdk/toolchain/orbis.mk $(HOME)/opt/ps4-payload-sdk/toolchain/orbis.mk))
ifneq ($(findstring toolchain/orbis.mk,$(PS4_PAYLOAD_SDK)),)
override PS4_PAYLOAD_SDK := $(patsubst %/toolchain/orbis.mk,%,$(PS4_PAYLOAD_SDK))
endif
# macOS: an LLVM folder with ld.lld (Homebrew's llvm no longer ships it).
LLVM_CONFIG ?= $(firstword $(wildcard $(HOME)/opt/ps4-llvm/bin/llvm-config))
export PS4_PAYLOAD_SDK LLVM_CONFIG

PS4_HOST ?=
PS4_PORT ?= 9021

.PHONY: all help setup install-sdk payload send-payload engine engine-release client run-client \
        test test-engine test-client fmt lint clean

all: payload engine client

help:
	@echo "PS4Upload $(VERSION)"
	@echo "  make install-sdk     PS4 Payload SDK (+ macOS LLVM folder with ld.lld)"
	@echo "  make setup           npm ci for the client; fetch the engine's crates"
	@echo "  make payload         payload/ps4upload.elf (SDK: $(or $(PS4_PAYLOAD_SDK),not found))"
	@echo "  make send-payload PS4_HOST=<ip>   send the helper to the PS4's loader ($(PS4_PORT))"
	@echo "  make engine          engine debug build;  make engine-release for release"
	@echo "  make client          the app's web UI;    make run-client for the desktop dev app"
	@echo "  make test            engine fmt/clippy/tests + client typecheck/lint/tests"
	@echo "  make fmt / lint      format / lint everything"
	@echo "  make clean"

install-sdk:
	scripts/install-ps4-sdk.sh

setup:
	git submodule update --init --recursive
	cd client && npm ci
	cd engine && cargo fetch

payload:
	@test -n "$(PS4_PAYLOAD_SDK)" || { echo "PS4 Payload SDK not found: run make install-sdk"; exit 1; }
	$(MAKE) -C payload

send-payload: payload
	@test -n "$(PS4_HOST)" || { echo "usage: make send-payload PS4_HOST=<ps4 ip>"; exit 1; }
	@echo "One helper send per session; wait for status + 2 min before another."
	cd engine && cargo run -q -p ps4upload-engine -- send-payload --host $(PS4_HOST) --port $(PS4_PORT) ../payload/ps4upload.elf

engine:
	cd engine && cargo build -p ps4upload-engine

engine-release:
	cd engine && cargo build --release -p ps4upload-engine

client:
	cd client && npm run build

run-client:
	cd client && npm run tauri dev

test: test-engine test-client

test-engine:
	cd engine && cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace

test-client:
	cd client && npm run typecheck && npm run lint && npm test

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
