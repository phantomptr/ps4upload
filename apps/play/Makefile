# PS4Upload Play - the console app, for the PS4 (the main build) and the PS5.
#   make -C apps/play ps4       dist/PS4Upload-Play-<version>-ps4.pkg: the PS4 app (FAKE99264) as a
#                               PS4 fake package. Docker for the compile; the OpenOrbis toolchain
#                               (pinned, fetched into .deps/ unless OO_PS4_TOOLCHAIN names one) and
#                               cargo for the package, on this computer. [PS4_OUT=build/ps4]
#   make -C apps/play ps4-pkg   only the PS4 package, from an already compiled play.elf
#   make -C apps/play           the PS5 build: dist/FAKE99265/ (Docker on macOS or Linux)
#   make -C apps/play release   also dist/PS4Upload-Play-<version>-ps5.zip
#   make -C apps/play pkg       dist/Play-for-PS5-FAKE99265-<version>.pkg from dist/FAKE99265/ (after a
#                               build): a PS5 package for PS5s that install fake packages; needs
#                               cargo and git (tools/ps5-pkg.sh)
#   make -C apps/play test      host unit tests + the app's network code against a stand-in
#                               engine (host compiler, cargo and python3, no Docker)
#   make -C apps/play shots     every screen as a picture in build/host-tests/shots (after a build)
# Never launch the PS4 package on a PS5 (docs/PS4.md: on the owner's FW 13.60 PS5s that powers
# them off).
# SPDX-License-Identifier: GPL-3.0-or-later

HOST_CXX ?= clang++
HOST_CC ?= clang
PYTHON ?= python3
HOST_FLAGS ?= -std=c++20 -O1 -g -Wall -Wextra -Werror
SAN ?= -fsanitize=address,undefined
T := build/host-tests

CORE := src/core/json.cpp src/core/ws.cpp src/core/proto.cpp src/core/jitter.cpp src/core/settings.cpp \
        src/core/invite.cpp src/core/friends.cpp src/core/hdr.cpp \
        src/core/rooms.cpp src/core/chat.cpp src/core/voice.cpp src/core/textkb.cpp src/core/resume.cpp \
        src/core/files.cpp src/core/padmap.cpp src/core/hubs.cpp
NET := src/net/net.cpp src/net/hub.cpp src/net/tls.cpp src/net/seal.cpp src/net/route.cpp src/net/route_probe.cpp \
       src/net/rtc.cpp src/app/guest.cpp src/app/guest_route.cpp src/app/guest_rtc.cpp src/app/route_pick.cpp src/app/companion.cpp src/app/helper.cpp \
       src/app/log.cpp src/app/waiting_room.cpp src/app/rooms_net.cpp
UI := src/app/app.cpp src/app/easy.cpp src/app/route_ui.cpp src/app/rooms_ui.cpp src/app/room_host.cpp \
      src/app/room_overlay.cpp src/app/chat_panel.cpp src/app/seats_app.cpp src/ui/canvas.cpp src/ui/strings.cpp src/ui/i18n.cpp
# TLS for the hub (docs/EASY_JOIN.md): BearSSL and the ISRG roots (src/net/isrg_roots.h).
BEARSSL := ../../third_party/bearssl
TLS_INC := -I$(BEARSSL)/inc -Isrc/net
BR_SRCS := $(sort $(wildcard $(BEARSSL)/src/*/*.c))
BR_LIB := $(T)/libbearssl.a
# The app's WebRTC library (rtc/, Rust; docs/ROUTES.md), built for this computer with the stable
# toolchain (the console's build is build-in-container.sh's). Its C header beside the TLS one.
RTC_SRCS := $(wildcard rtc/src/*.rs) rtc/Cargo.toml rtc/Cargo.lock
RTC_LIB := $(T)/rtc-target/host/libps5rtc.a
TLS_INC += -Irtc/include
ifeq ($(shell uname -s),Darwin)
RTC_SYS :=
else
RTC_SYS := -ldl -lm
endif
HOST_LIBS := $(BR_LIB) $(RTC_LIB) $(RTC_SYS)
# test_ps4 once more for the PS4's CPU (-march=btver2: the SSE4.1 picture rows); on an Apple
# Silicon Mac as x86_64 under Rosetta. Hosts that can run neither skip it.
HOST_M := $(shell uname -m)
ifeq ($(HOST_M),x86_64)
PS4_CPU := -march=btver2
else ifeq ($(shell uname -s)-$(HOST_M),Darwin-arm64)
PS4_CPU := -arch x86_64 -march=btver2
endif
PS4_CPU_TEST := $(if $(PS4_CPU),$(T)/test_ps4_btver2)

.PHONY: all app release pkg test unit e2e shots ps4 ps4-pkg clean

all: app

app:
	./build.sh

release:
	./build.sh release

# The PS5 build's folder as a PS5 package (tools/ps5-pkg.sh): blocks stored, not compressed, the
# folder's own content id and title id, and its param.json must say VERSION. Read back and
# checked before it is kept.
PLAY_VERSION = $(shell tr -d '[:space:]' < ../../VERSION)
PLAY_PKG = dist/Play-for-PS5-FAKE99265-$(PLAY_VERSION).pkg
pkg:
	bash tools/ps5-pkg.sh build $(PLAY_VERSION) $(PLAY_PKG)

test: unit e2e

unit: $(T)/test_core $(T)/test_route $(T)/test_rooms $(T)/rtc-loop $(T)/test_rtc $(T)/test_ps4 $(PS4_CPU_TEST) \
      $(T)/test_words_ps4 $(T)/test_words_ps5
	$(T)/test_core
	$(T)/test_words_ps4
	$(T)/test_words_ps5
	$(T)/test_ps4
	$(if $(PS4_CPU_TEST),$(PS4_CPU_TEST),@echo "test_ps4_btver2: skipped on this host")
	$(T)/test_route
	$(T)/test_rooms
	$(T)/rtc-loop && $(T)/rtc-loop 2
	$(T)/test_rtc
	$(PYTHON) -I tests/seal_check.py build/host-tests/seal-vector.txt build/host-tests/handoff-vector.txt
	$(PYTHON) -I tools/i18n.py check

e2e: $(T)/play-cli
	$(PYTHON) -I tests/e2e_host.py $(T)/play-cli $(T)/e2e

$(T)/test_core: tests/test_core.cpp $(CORE) src/ui/i18n.cpp src/ui/strings.cpp $(wildcard src/core/*.hpp src/ui/*.hpp)
	@mkdir -p $(T)
	$(HOST_CXX) $(HOST_FLAGS) $(SAN) -o $@ tests/test_core.cpp $(CORE) src/ui/i18n.cpp src/ui/strings.cpp

# The console the words name: "PS4" in the PS4 build, "PS5" in the PS5 build (src/ui/strings.cpp).
$(T)/test_words_%: tests/test_words.cpp src/ui/strings.cpp src/ui/i18n.cpp src/ui/strings.hpp src/ui/i18n.hpp
	@mkdir -p $(T)
	$(HOST_CXX) $(HOST_FLAGS) $(SAN) $(if $(filter ps4,$*),-DPLAY_PS4,-DPLAY_PS5) -o $@ tests/test_words.cpp \
	    src/ui/strings.cpp src/ui/i18n.cpp

$(BR_LIB): $(BR_SRCS) src/net/tls_roots.c
	@mkdir -p $(T)/bearssl
	@for s in $(BR_SRCS); do o=$(T)/bearssl/$$(echo $${s#$(BEARSSL)/src/} | tr / _).o; \
	    [ $$o -nt $$s ] || $(HOST_CC) -O2 -w -I$(BEARSSL)/inc -I$(BEARSSL)/src -c $$s -o $$o || exit 1; done
	$(HOST_CC) -O2 -w $(TLS_INC) -c src/net/tls_roots.c -o $(T)/bearssl/tls_roots.o
	rm -f $@ && ar rcs $@ $(T)/bearssl/*.o

$(RTC_LIB): $(RTC_SRCS)
	@mkdir -p $(T)
	cargo build -q --locked --profile host --lib --manifest-path rtc/Cargo.toml --target-dir $(T)/rtc-target

# The WebRTC library's C interface end to end: two peers on an in-memory network (2 % loss too).
$(T)/rtc-loop: rtc/tests/loop.c rtc/include/ps5rtc.h $(RTC_LIB)
	$(HOST_CC) -O2 -Irtc/include -o $@ rtc/tests/loop.c $(RTC_LIB) $(RTC_SYS) -lpthread

# The app's own data channel (src/net/rtc.cpp): STUN, the SDP checks, the framing, and the channel
# against a host peer over loopback UDP, clean and with loss and delay.
$(T)/test_rtc: tests/test_rtc.cpp src/net/rtc.cpp src/net/rtc.hpp src/net/net.cpp src/net/hub.cpp src/net/tls.cpp \
               $(CORE) $(BR_LIB) $(RTC_LIB)
	$(HOST_CXX) $(HOST_FLAGS) $(SAN) $(TLS_INC) -DPLAY_TEST_LOOPBACK -pthread -o $@ tests/test_rtc.cpp src/net/rtc.cpp \
	    src/net/net.cpp src/net/hub.cpp src/net/tls.cpp $(CORE) $(HOST_LIBS)

# Play Rooms (docs/ROOMS.md): lists, chat, voice, seats, the sealed knock (BearSSL).
$(T)/test_rooms: tests/test_rooms.cpp $(CORE) $(NET) src/ui/strings.cpp src/ui/i18n.cpp $(BR_LIB) $(RTC_LIB) $(wildcard src/*/*.hpp)
	@mkdir -p $(T)
	$(HOST_CXX) $(HOST_FLAGS) $(SAN) $(TLS_INC) -DPLAY_TEST_LOOPBACK -pthread -o $@ tests/test_rooms.cpp $(CORE) $(NET) \
	    src/ui/strings.cpp src/ui/i18n.cpp $(HOST_LIBS)

# The PS4 port (docs/PS4.md): the picture conversion, and the controller's mapping (shared
# with the PS5) from a DualShock 4 sample to the engine's pad frame. Plain C++, tested here.
$(T)/test_ps4: tests/test_ps4.cpp src/ps4/nv12.cpp src/ps4/nv12.hpp $(CORE) $(wildcard src/core/*.hpp)
	@mkdir -p $(T)
	$(HOST_CXX) $(HOST_FLAGS) $(SAN) -o $@ tests/test_ps4.cpp src/ps4/nv12.cpp $(CORE)

$(T)/test_ps4_btver2: tests/test_ps4.cpp src/ps4/nv12.cpp src/ps4/nv12.hpp $(CORE) $(wildcard src/core/*.hpp)
	@mkdir -p $(T)
	$(HOST_CXX) $(HOST_FLAGS) $(SAN) $(PS4_CPU) -o $@ tests/test_ps4.cpp src/ps4/nv12.cpp $(CORE)

# The way to the engine (src/net/route.cpp): tiers, meters, switch rules, the backups' budget.
$(T)/test_route: tests/test_route.cpp src/net/route.cpp src/net/route.hpp
	@mkdir -p $(T)
	$(HOST_CXX) $(HOST_FLAGS) $(SAN) -o $@ tests/test_route.cpp src/net/route.cpp

$(T)/play-cli: tests/play_cli.cpp $(CORE) $(NET) $(BR_LIB) $(RTC_LIB) $(wildcard src/*/*.hpp)
	@mkdir -p $(T)
	$(HOST_CXX) $(HOST_FLAGS) $(TLS_INC) -DPLAY_TEST_LOOPBACK -pthread -o $@ tests/play_cli.cpp $(CORE) $(NET) $(HOST_LIBS)

$(T)/qrcodegen.o: third_party/qrcodegen/qrcodegen.c
	@mkdir -p $(T)
	$(HOST_CC) -O2 -c -o $@ $<

$(T)/ui-shot: tests/ui_shot.cpp $(CORE) $(NET) $(UI) $(T)/qrcodegen.o $(BR_LIB) $(RTC_LIB) $(wildcard src/*/*.hpp)
	$(HOST_CXX) $(HOST_FLAGS) $(TLS_INC) -pthread -o $@ tests/ui_shot.cpp $(CORE) $(NET) $(UI) $(T)/qrcodegen.o $(HOST_LIBS)

# LANG_CODE=ja make shots: the screens in that language
shots: $(T)/ui-shot
	@mkdir -p $(T)/shots
	$(T)/ui-shot build/assets $(T)/shots $(LANG_CODE)

# The PS4 build (docs/PS4.md): the art, font and translations (build-in-container.sh assets),
# then compile and link in the play build image (clang-18/lld-18), then ps4-pkg on this computer:
# the toolchain's create-fself for eboot.bin, our param.sfo and our PS4 package writer
# (engine/crates/ps4upload-fpkg, bin ps4-app-pkg), read back before it is kept.
PLAY_IMAGE := ps4upload-play-build:3
PS4_OUT ?= build/ps4
PS4_PKG = dist/PS4Upload-Play-$(PLAY_VERSION)-ps4.pkg
PS4_CONTENT_ID := UP9000-FAKE99264_00-PS4UPLOADPLAY000
OO = $(or $(OO_PS4_TOOLCHAIN),$(shell bash tools/fetch-openorbis.sh))
ps4:
	@mkdir -p $(PS4_OUT)
	$(eval OO_DIR := $(OO))
	@test -f "$(OO_DIR)/link.x" || { echo "no OpenOrbis PS4Toolchain at '$(OO_DIR)'"; exit 2; }
	docker image inspect $(PLAY_IMAGE) >/dev/null 2>&1 || docker build -t $(PLAY_IMAGE) docker
	docker run --rm -u "$$(id -u):$$(id -g)" -e HOME=/tmp -e OO_PS4_TOOLCHAIN=/oo -e PS4_OUT=/out \
	    -v "$(abspath ../..):/repo" -v "$(abspath $(OO_DIR)):/oo:ro" -v "$(abspath $(PS4_OUT)):/out" \
	    -w /repo/apps/play $(PLAY_IMAGE) bash -c 'bash tools/build-in-container.sh assets && bash tools/ps4-build.sh compile'
	$(MAKE) ps4-pkg OO_PS4_TOOLCHAIN="$(OO_DIR)"

ps4-pkg:
	$(eval OO_DIR := $(OO))
	OO_PS4_TOOLCHAIN="$(abspath $(OO_DIR))" PS4_OUT="$(abspath $(PS4_OUT))" bash tools/ps4-build.sh pkg
	@mkdir -p dist
	cp $(PS4_OUT)/$(PS4_CONTENT_ID).pkg $(PS4_PKG)
	cd ../../engine && cargo run -q --locked -p ps4upload-fpkg --bin ps4-app-pkg -- check $(abspath $(PS4_PKG)) --content-id $(PS4_CONTENT_ID) | head -8
	@ls -l $(PS4_PKG)

clean:
	rm -rf build dist
