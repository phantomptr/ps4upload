# PS4Upload Minion - the PS4 app that opens Minion in the PS4's Internet Browser.
#   make -C apps/minion ps4       dist/PS4Upload-Minion-<version>-ps4.pkg (FAKE99266): compiled in
#                                 PS4Upload Play's build image (Docker), packed on this computer
#                                 with the OpenOrbis toolchain's create-fself and cargo
#                                 [MINION_OUT=build/ps4]
#   make -C apps/minion ps4-pkg   only the package, from an already compiled build/ps4/minion.elf
#   make -C apps/minion unit      the portable part's tests on this computer (no Docker)
# Never launch the PS4 package on a PS5 (apps/play/docs/PS4.md: on the owner's FW 13.60 PS5s
# that powers them off).
# SPDX-License-Identifier: GPL-3.0-or-later

HOST_CC ?= clang
SAN ?= -fsanitize=address,undefined
T := build/host-tests
VERSION_TEXT = $(shell tr -d '[:space:]' < ../../VERSION)
MINION_OUT ?= build/ps4
MINION_PKG = dist/PS4Upload-Minion-$(VERSION_TEXT)-ps4.pkg
CONTENT_ID := UP9000-FAKE99266_00-PS4UPLOADMINION0
# PS4Upload Play's build image and pinned toolchain (one copy for both apps).
PLAY_IMAGE := ps4upload-play-build:3
OO = $(or $(OO_PS4_TOOLCHAIN),$(shell bash ../play/tools/fetch-openorbis.sh))

.PHONY: all ps4 ps4-pkg unit test clean

all: ps4

test: unit

unit: $(T)/test_minion
	$(T)/test_minion

$(T)/test_minion: tests/test_minion.c src/minion.c src/words.c src/minion.h
	@mkdir -p $(T)
	$(HOST_CC) -std=c11 -O1 -g -Wall -Wextra -Werror $(SAN) -o $@ tests/test_minion.c src/minion.c src/words.c

ps4:
	@mkdir -p $(MINION_OUT)
	$(eval OO_DIR := $(OO))
	@test -f "$(OO_DIR)/link.x" || { echo "no OpenOrbis PS4Toolchain at '$(OO_DIR)'"; exit 2; }
	docker image inspect $(PLAY_IMAGE) >/dev/null 2>&1 || docker build -t $(PLAY_IMAGE) ../play/docker
	docker run --rm -u "$$(id -u):$$(id -g)" -e HOME=/tmp -e OO_PS4_TOOLCHAIN=/oo -e MINION_OUT=/out \
	    -v "$(abspath ../..):/repo" -v "$(abspath $(OO_DIR)):/oo:ro" -v "$(abspath $(MINION_OUT)):/out" \
	    -w /repo/apps/minion $(PLAY_IMAGE) bash tools/build.sh compile
	$(MAKE) ps4-pkg OO_PS4_TOOLCHAIN="$(OO_DIR)"

ps4-pkg:
	$(eval OO_DIR := $(OO))
	OO_PS4_TOOLCHAIN="$(abspath $(OO_DIR))" MINION_OUT="$(abspath $(MINION_OUT))" bash tools/build.sh pkg
	@mkdir -p dist
	cp $(MINION_OUT)/$(CONTENT_ID).pkg $(MINION_PKG)
	cd ../../engine && cargo run -q --locked -p ps4upload-fpkg --bin ps4-app-pkg -- check $(abspath $(MINION_PKG)) --content-id $(CONTENT_ID) | head -8
	@ls -l $(MINION_PKG)

clean:
	rm -rf build dist
