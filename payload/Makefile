# The PS4 helper: payload/ps4upload.elf, an ELF for the PS4's ELF loader (port 9021; GoldHEN's 9090 also works) (PS4 Payload SDK).
# PS4_PAYLOAD_SDK and LLVM_CONFIG come from the root Makefile (`make payload`); run by hand with
#   PS4_PAYLOAD_SDK=/opt/ps4-payload-sdk make -C payload

# `make host-test` builds the host tests with this computer's compiler: no SDK needed.
ifeq ($(filter host-test minion-harness,$(MAKECMDGOALS)),)
ifdef PS4_PAYLOAD_SDK
    include $(PS4_PAYLOAD_SDK)/toolchain/orbis.mk
else
    $(error PS4_PAYLOAD_SDK is undefined)
endif
endif

ELF ?= ps4upload.elf
# Where objects go (B=build-x keeps a second build apart, e.g. two at once in one checkout).
B ?= build
VERSION := $(shell cat ../VERSION)

# AVA1 (github.com/phantomptr/ava1) is the ../third_party/ava1 submodule; BLAKE3 and Monocypher
# come with it. Its platform file for this console is ours (src/platform_ps4.c), not the submodule's.
AVA1 := ../third_party/ava1/c
BLAKE3_DIR := $(AVA1)/third_party/blake3
MONO_DIR := $(AVA1)/third_party/monocypher

# The Tailscale core (src/tailnet_node.c, ../tailnet): its own Makefile builds it for the PS4, with
# BearSSL and lwIP (../third_party).
TAILNET_DIR := ../tailnet
TAILNET_LIBS := $(addprefix $(TAILNET_DIR)/build/ps4/,libtailnet.a liblwip.a libbearssl.a)

AVA1_LIB := ava1_wire.c ava1_frame.c ava1_keys.c ava1_noise.c ava1_conn.c \
            ava1_store.c ava1_pairlimit.c ava1_server.c ava1_trust.c \
            ava1_aead.c ava1_chacha_avx2.c ava1_b3.c ava1_ranges.c \
            ava1_journal.c ava1_tune.c ava1_thread.c ava1_manifest.c \
            ava1_job.c ava1_data.c ava1_apply.c ava1_recv.c ava1_send.c \
            ava1_copy.c ava1_calibrate.c ava1_op.c ava1_parked.c ava1_events.c gen/ava1_gen.c

# BLAKE3: the C dispatcher picks SSE2/SSE4.1 at run time (the PS4's Jaguar has AVX but no AVX2;
# the AVX2/AVX-512 kernels are linked but never chosen there).
BLAKE3_C := blake3.c blake3_portable.c blake3_dispatch.c
BLAKE3_S := blake3_sse2_x86-64_unix.S blake3_sse41_x86-64_unix.S \
            blake3_avx2_x86-64_unix.S blake3_avx512_x86-64_unix.S

# Minion on the PS4 (src/minion_server.h): the pages the helper serves on port 9133, their screens,
# network shares (libsmb2, MINION_SMB below) and downloads (src/net_fetch.c, BearSSL).
MINION_SRCS := src/minion_tr.c src/minion_http.c src/minion_conf.c src/minion_server.c src/minion_pages.c \
        src/minion_games.c src/minion_saves.c src/minion_power.c src/minion_install.c src/minion_queue.c \
        src/minion_pkg.c src/minion_src.c \
        src/minion_collection.c src/minion_cheats.c src/minion_payloads.c src/minion_catalog.c src/minion_smb.c src/net_fetch.c
# Minion's words, style, script and icon (scripts/build-minion-strings.mjs writes them; committed).
MINION_GEN := gen/minion_strings.c gen/minion_assets.c
MINION_GEN_OBJS := $(patsubst gen/%.c,$(B)/gen/%.o,$(MINION_GEN))
# MINION_SMB: libsmb2 (LGPL-2.1-or-later; third_party/libsmb2/README.md), the SMB2/3 client linked into
# the helper for src/minion_smb.c. Its own objects, built as third-party code, with the helper's pool
# for its memory; its config.h (ours) points the calls the PS4 lacks at src/minion_smb.c.
SMB2_DIR := third_party/libsmb2
SMB2_OBJS := $(patsubst $(SMB2_DIR)/lib/%.c,$(B)/smb2/%.o,$(wildcard $(SMB2_DIR)/lib/*.c))
SMB2_CFLAGS = $(THIRD_CFLAGS) $(HEAP_RENAMES) -Os -DHAVE_CONFIG_H -I$(SMB2_DIR) -I$(SMB2_DIR)/include -I$(SMB2_DIR)/include/smb2

SRCS := src/main.c src/start_trace.c src/log_files.c src/data_root.c src/notify.c src/notify_ring.c src/notify_rpc.c src/life_port.c src/takeover.c \
        src/elevate.c src/proc_self.c src/heap.c src/plog.c src/apps.c src/apps_json.c src/install.c src/pkg_header.c src/pkg_parts.c src/pkg_serve.c src/rp_account.c src/proc_rules.c src/proc_list.c src/usb_eject.c src/mounts.c src/reg_scan.c src/sys_log.c src/klog_relay.c src/wake.c src/rest_quiet.c src/power_tick.c src/cpu_usage.c src/drive_ids.c src/fan.c src/inflate.c src/zip_index.c src/text_name.c src/zip_extract.c src/accounts.c src/np_signin.c src/users_manage.c src/path_policy.c src/path_hold.c src/room.c src/mgmt_fs.c src/net_probe.c src/fs_commit.c src/fs_delete.c src/backup.c src/mesh.c src/play_mesh.c src/app_api.c src/app_api_server.c src/tailnet_node.c src/vpad_ps4.c src/cred_lock.c src/cheats_mem.c src/rp_probe.c src/rp_pair.c src/shell.c src/console_hw.c src/ava1_glue.c \
        $(MINION_SRCS)


INCLUDES := -Isrc -Igen -I$(TAILNET_DIR)/include -I../third_party/bearssl/inc -I$(AVA1) -I$(AVA1)/gen -I$(BLAKE3_DIR) -I$(MONO_DIR)
# NDEBUG: a release build. An assert (AVA1's, BLAKE3's) that fired would abort the whole process,
# and in GoldHEN's shared process that ends every other payload too.
CFLAGS := -Wall -Wextra -Werror -g -DNDEBUG $(INCLUDES) -DPS4UPLOAD_VERSION='"$(VERSION)"'
# The helper's and AVA1's allocations go to the helper's own pool (src/heap.h); heap.c itself calls libc's.
HEAP_RENAMES := -Dmalloc=heap_malloc -Dcalloc=heap_calloc -Drealloc=heap_realloc -Dfree=heap_free \
                -Dposix_memalign=heap_posix_memalign
# AVA1 seals and hashes every byte of a transfer: built at -O2, still under -Werror.
AVA1_CFLAGS = $(CFLAGS) $(HEAP_RENAMES) -O2 \
    -DAVA1_TIMING_FLAG='"/data/ps4upload/debug/ava1-timing"' \
    -DAVA1_LOG_SMALL_OFF_FLAG='"/data/ps4upload/debug/ava1-log-small-off"' \
    -DAVA1_PREALLOC_REOPEN_OFF_FLAG='"/data/ps4upload/debug/ava1-prealloc-reopen-off"'
# Third-party code is not held to our -Werror policy.
THIRD_CFLAGS := -O2 -g0 -DNDEBUG -I$(BLAKE3_DIR) -I$(MONO_DIR)

LIBS := -lpthread -lSceSystemService -lSceUserService -lSceAppInstUtil -lSceRegMgr

AVA1_OBJS := $(patsubst %.c,$(B)/ava1/%.o,$(AVA1_LIB)) $(B)/ava1/platform_ps4.o $(B)/ava1/ava1_app_gen.o
BLAKE3_OBJS := $(patsubst %.c,$(B)/blake3/%.o,$(BLAKE3_C)) $(patsubst %.S,$(B)/blake3/%.o,$(BLAKE3_S))
MONO_OBJ := $(B)/monocypher.o
OBJS := $(patsubst src/%.c,$(B)/%.o,$(SRCS)) $(MINION_GEN_OBJS)

HEADERS := $(wildcard src/*.h) $(wildcard gen/*.h) $(wildcard $(AVA1)/*.h) $(wildcard $(AVA1)/gen/*.h)

.PHONY: all clean host-test hello padprobe padtest minion-harness frame-check

all: $(ELF)

# The helper that is sent carries no debug data (never loaded on the PS4): a smaller send is a
# shorter one on a slow link. The symbol table stays, so a crash address still names its function;
# the full build stays in $(B)/ps4upload.debug.elf for a closer look.
ELF_DEBUG := $(B)/ps4upload.debug.elf

$(ELF_DEBUG): $(OBJS) $(B)/rp_pair_elf.o $(AVA1_OBJS) $(BLAKE3_OBJS) $(MONO_OBJ) $(SMB2_OBJS) $(TAILNET_LIBS) Makefile
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) -o $@ $(OBJS) $(B)/rp_pair_elf.o $(AVA1_OBJS) $(BLAKE3_OBJS) $(SMB2_OBJS) $(TAILNET_LIBS) $(MONO_OBJ) $(LIBS)

$(ELF): $(ELF_DEBUG)
	$(STRIP) --strip-debug -o $@.tmp $(ELF_DEBUG) && mv $@.tmp $@

# Always asks the core's Makefile (it knows its sources); the archives change only when they did.
.PHONY: FORCE
$(TAILNET_LIBS): FORCE
	@$(MAKE) --no-print-directory -s -C $(TAILNET_DIR) TARGET=ps4 "HEAP_RENAMES=$(HEAP_RENAMES)" lib

# The server accepts through tailnet_node_accept: a connection the Tailscale forwarder made has its
# device's address, not 127.0.0.1 (src/tailnet_node.h).
$(B)/ava1/ava1_server.o: $(AVA1)/ava1_server.c $(HEADERS) Makefile ../VERSION
	@mkdir -p $(dir $@)
	$(CC) $(AVA1_CFLAGS) -Daccept=tailnet_node_accept -c -o $@ $<

# ../VERSION is baked into every object (PS4UPLOAD_VERSION): a bump rebuilds them all.
$(B)/%.o: src/%.c $(HEADERS) Makefile ../VERSION
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) $(HEAP_RENAMES) -c -o $@ $<

$(B)/minion_smb.o: CFLAGS += -I$(SMB2_DIR)/include

$(B)/smb2/%.o: $(SMB2_DIR)/lib/%.c $(SMB2_DIR)/config.h Makefile
	@mkdir -p $(dir $@)
	$(CC) $(SMB2_CFLAGS) -c -o $@ $<

$(B)/gen/%.o: gen/%.c $(HEADERS) Makefile
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) -c -o $@ $<

$(B)/heap.o: src/heap.c $(HEADERS) Makefile
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) -c -o $@ $<

$(B)/ava1/%.o: $(AVA1)/%.c $(HEADERS) Makefile ../VERSION
	@mkdir -p $(dir $@)
	$(CC) $(AVA1_CFLAGS) -c -o $@ $<

$(B)/ava1/ava1_chacha_avx2.o: $(AVA1)/ava1_chacha_avx2.c $(HEADERS) Makefile
	@mkdir -p $(dir $@)
	$(CC) $(AVA1_CFLAGS) -mavx2 -c -o $@ $<

$(B)/ava1/platform_ps4.o: src/platform_ps4.c $(HEADERS) Makefile ../VERSION
	@mkdir -p $(dir $@)
	$(CC) $(AVA1_CFLAGS) -c -o $@ $<

$(B)/ava1/ava1_app_gen.o: gen/ava1_app_gen.c $(HEADERS) Makefile
	@mkdir -p $(dir $@)
	$(CC) $(AVA1_CFLAGS) -c -o $@ $<

$(B)/blake3/%.o: $(BLAKE3_DIR)/%.c Makefile
	@mkdir -p $(dir $@)
	$(CC) $(THIRD_CFLAGS) -c -o $@ $<

$(B)/blake3/%.o: $(BLAKE3_DIR)/%.S Makefile
	@mkdir -p $(dir $@)
	$(CC) $(THIRD_CFLAGS) -c -o $@ $<

$(MONO_OBJ): $(MONO_DIR)/monocypher.c $(MONO_DIR)/monocypher.h Makefile
	@mkdir -p $(dir $@)
	$(CC) $(THIRD_CFLAGS) -c -o $@ $<

# The pairing program (rppair/, src/rp_pair_wire.h): stripped, and carried inside the helper, which
# sends it to the PS4's ELF loader when a pairing asks for it (src/rp_pair.c).
$(B)/rppair.elf: rppair/main.c src/start_trace.c $(HEADERS) Makefile ../VERSION
	@mkdir -p $(dir $@)
	$(CC) $(CFLAGS) -Os -o $@ rppair/main.c src/start_trace.c -lpthread -lSceUserService
	$(STRIP) $@

$(B)/rp_pair_elf.o: src/rp_pair_elf.S $(B)/rppair.elf
	$(CC) -DRPPAIR_ELF='"$(B)/rppair.elf"' -c -o $@ $<

# Reports the helper's functions whose own stack frame is over FRAME_MAX bytes (its threads have 256 KiB
# or 512 KiB of stack, and a frame counts once for every caller above it). A report, never a failure.
FRAME_MAX ?= 8192
frame-check:
	@mkdir -p $(B)/frame-check
	@for f in $(SRCS); do \
		$(CC) $(CFLAGS) $(HEAP_RENAMES) -I$(SMB2_DIR)/include -Wno-error -Wframe-larger-than=$(FRAME_MAX) \
			-c -o $(B)/frame-check/$$(basename $$f .c).o $$f 2>&1 | grep 'stack frame size' || true; \
	done | sort | tee $(B)/frame-check/report.txt
	@echo "frame-check: $$(wc -l < $(B)/frame-check/report.txt) function(s) over $(FRAME_MAX) bytes"

# hello.elf: the smallest payload built the same way, to tell loader problems from helper ones.
HELLO := hello.elf
hello: $(HELLO)
$(HELLO): hello/hello.c src/notify.c src/notify_ring.c src/proc_self.c src/notify.h src/notify_ring.h src/proc_self.h src/config.h Makefile
	$(CC) $(CFLAGS) -o $@ hello/hello.c src/notify.c src/notify_ring.c src/proc_self.c -lpthread

# padprobe.elf (read only) and padtest.elf (adds one guest pad for 60 s): the PS4 guest-pad spike's
# console test (payload/padtest/README.md). Not part of `all`: built and sent by hand, one at a time.
PADTEST_SRCS := padtest/padtest.c src/vpad_ps4.c src/cred_lock.c src/apps_json.c src/notify.c src/notify_ring.c src/proc_self.c
PADTEST_DEPS := $(PADTEST_SRCS) src/vpad_ps4.h src/notify.h src/config.h Makefile
padprobe: padprobe.elf
padtest: padtest.elf
padprobe.elf: $(PADTEST_DEPS)
	$(CC) $(CFLAGS) -o $@ $(PADTEST_SRCS) -lpthread -lSceUserService
padtest.elf: $(PADTEST_DEPS)
	$(CC) $(CFLAGS) -DPADTEST_ADD -o $@ $(PADTEST_SRCS) -lpthread -lSceUserService

# The helper's path rules, built and run on this computer.
HOST_CC ?= cc
host-test:
	@mkdir -p $(B)/host
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -DPATH_POLICY_HOST_TEST -o $(B)/host/path_policy_test tests/path_policy_test.c src/path_policy.c
	./$(B)/host/path_policy_test
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/plog_selftest tests/plog_selftest.c src/plog.c
	./$(B)/host/plog_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -DPS4UPLOAD_STARTUP_LOG='"$(B)/host/log_files_startup.log"' -DSTART_TRACE_MAX=4096 -o $(B)/host/log_files_selftest tests/log_files_selftest.c src/log_files.c src/start_trace.c -lpthread
	./$(B)/host/log_files_selftest $(B)/host
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/rpc_fail_log_selftest tests/rpc_fail_log_selftest.c -lpthread
	./$(B)/host/rpc_fail_log_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/apps_selftest tests/apps_selftest.c src/apps_json.c
	./$(B)/host/apps_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/pkg_header_selftest tests/pkg_header_selftest.c src/pkg_header.c
	./$(B)/host/pkg_header_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -DPKG_SERVE_HOST_TEST -DPS4UPLOAD_PARTS_SERVE_PORT=0 -o $(B)/host/pkg_parts_selftest tests/pkg_parts_selftest.c src/pkg_parts.c src/pkg_serve.c src/pkg_header.c -lpthread
	./$(B)/host/pkg_parts_selftest ../tests/pkg-parts-cases.txt
	$(HOST_CC) -Wall -Wextra -Werror -o $(B)/host/elfldr_read_selftest tests/elfldr_read_selftest.c ../third_party/elfldr/elfread.c -lpthread
	./$(B)/host/elfldr_read_selftest ../third_party/elfldr/elfldr-ps4.elf
ifeq ($(shell uname -sm),Linux x86_64)
	$(HOST_CC) -O1 -fPIC -shared -nostdlib -fno-stack-protector -Wl,-e,entry -Wl,-z,nopack-relative-relocs -o $(B)/host/elfldr_binstart_prog.elf tests/elfldr_binstart_prog.c
endif
	$(HOST_CC) -Wall -Wextra -Werror -o $(B)/host/elfldr_binstart_selftest tests/elfldr_binstart_selftest.c
	./$(B)/host/elfldr_binstart_selftest ../third_party/elfldr/binstart-ps4.bin $(B)/host/elfldr_binstart_prog.elf
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -o $(B)/host/carried_selftest tests/carried_selftest.c src/inflate.c
	python3 ../third_party/elfldr/carrier.py fill ../third_party/elfldr/elfldr-ps4.elf $(B)/host/helper.bin
	./$(B)/host/carried_selftest $(B)/host/helper.bin ../third_party/elfldr/elfldr-ps4.elf
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/proc_rules_selftest tests/proc_rules_selftest.c src/proc_rules.c
	./$(B)/host/proc_rules_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/notify_ring_selftest tests/notify_ring_selftest.c src/notify_ring.c src/notify.c -lpthread
	./$(B)/host/notify_ring_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -DUSB_EJECT_HOST_TEST -o $(B)/host/usb_eject_selftest tests/usb_eject_selftest.c src/usb_eject.c
	./$(B)/host/usb_eject_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -DREG_SCAN_HOST_TEST -o $(B)/host/reg_scan_selftest tests/reg_scan_selftest.c src/reg_scan.c
	./$(B)/host/reg_scan_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -DSYS_LOG_HOST_TEST -o $(B)/host/sys_log_selftest tests/sys_log_selftest.c src/sys_log.c src/apps_json.c
	./$(B)/host/sys_log_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/klog_relay_selftest tests/klog_relay_selftest.c src/klog_relay.c -lpthread
	./$(B)/host/klog_relay_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/wake_selftest tests/wake_selftest.c src/wake.c
	./$(B)/host/wake_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -DPS4UPLOAD_STARTUP_LOG='"$(B)/host/rest_quiet_startup.log"' -o $(B)/host/rest_quiet_selftest tests/rest_quiet_selftest.c src/rest_quiet.c src/start_trace.c src/wake.c -lpthread
	./$(B)/host/rest_quiet_selftest $(B)/host
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/data_root_selftest tests/data_root_selftest.c src/data_root.c
	./$(B)/host/data_root_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -I$(AVA1) -DPS4UPLOAD_TAKEOVER_DIR='"$(B)/host"' -DTAKEOVER_WAIT_MS=3000 -o $(B)/host/takeover_selftest tests/takeover_selftest.c src/takeover.c -lpthread
	./$(B)/host/takeover_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/power_tick_selftest tests/power_tick_selftest.c src/power_tick.c
	./$(B)/host/power_tick_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/life_port_selftest tests/life_port_selftest.c
	./$(B)/host/life_port_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/drive_id_selftest tests/drive_id_selftest.c
	./$(B)/host/drive_id_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/cpu_usage_selftest tests/cpu_usage_selftest.c -lpthread
	./$(B)/host/cpu_usage_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -DFAN_HOST_TEST -o $(B)/host/fan_selftest tests/fan_selftest.c src/fan.c
	./$(B)/host/fan_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/fs_commit_selftest tests/fs_commit_selftest.c src/fs_commit.c
	./$(B)/host/fs_commit_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -Igen -I$(AVA1) -I$(AVA1)/gen -DFS_HOST_TEST -DPATH_POLICY_HOST_TEST -DDIR_NEXT_HOST_TEST -o $(B)/host/fs_ops_selftest tests/fs_ops_selftest.c src/mgmt_fs.c src/fs_delete.c src/zip_extract.c src/zip_index.c src/inflate.c src/apps_json.c src/room.c src/fs_commit.c src/path_policy.c src/path_hold.c src/text_name.c gen/ava1_app_gen.c $(AVA1)/ava1_wire.c -lpthread
	./$(B)/host/fs_ops_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -D_DEFAULT_SOURCE -Isrc -o $(B)/host/path_hold_selftest tests/path_hold_selftest.c src/path_hold.c src/room.c src/path_policy.c -lpthread
	./$(B)/host/path_hold_selftest
	$(HOST_CC) -Wall -Wextra -Werror -D_GNU_SOURCE -D_DARWIN_C_SOURCE -Isrc -DPATH_POLICY_HOST_TEST -DBACKUP_HOST_TEST -o $(B)/host/backup_selftest tests/backup_selftest.c src/backup.c src/path_policy.c src/path_hold.c src/room.c -lpthread
	./$(B)/host/backup_selftest
	$(HOST_CC) -O2 -Wall -Wextra -Werror -Isrc -o $(B)/host/inflate_selftest tests/inflate_selftest.c src/inflate.c -lz
	./$(B)/host/inflate_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/zip_index_selftest tests/zip_index_selftest.c src/zip_index.c src/text_name.c -lpthread
	./$(B)/host/zip_index_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -o $(B)/host/text_name_selftest tests/text_name_selftest.c src/text_name.c
	./$(B)/host/text_name_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -DACCOUNTS_HOST_TEST -o $(B)/host/accounts_selftest tests/accounts_selftest.c src/accounts.c src/apps_json.c
	./$(B)/host/accounts_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -DACCOUNTS_HOST_TEST -DNP_SIGNIN_HOST_TEST -o $(B)/host/np_signin_selftest tests/np_signin_selftest.c src/np_signin.c src/accounts.c src/apps_json.c
	./$(B)/host/np_signin_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -DACCOUNTS_HOST_TEST -DUSERS_MANAGE_HOST_TEST -o $(B)/host/users_manage_selftest tests/users_manage_selftest.c src/users_manage.c src/accounts.c src/apps_json.c
	./$(B)/host/users_manage_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/app_api_selftest tests/app_api_selftest.c src/app_api.c src/play_mesh.c src/apps_json.c -lpthread
	./$(B)/host/app_api_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -o $(B)/host/mesh_selftest tests/mesh_selftest.c src/mesh.c -lpthread
	./$(B)/host/mesh_selftest
	$(MAKE) -s -C ../tailnet SAN=1 lib
	$(HOST_CC) -Wall -Wextra -Werror -g -O1 -fsanitize=address,undefined -D_DEFAULT_SOURCE -D_DARWIN_C_SOURCE -Isrc -I../tailnet/include -DTAILNET_NODE_HOST_TEST -o $(B)/host/tailnet_node_selftest tests/tailnet_node_selftest.c src/tailnet_node.c ../tailnet/build/asan/libtailnet.a ../tailnet/build/asan/liblwip.a ../tailnet/build/asan/libbearssl.a -lpthread
	./$(B)/host/tailnet_node_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -DVPAD_HOST_TEST -o $(B)/host/vpad_ps4_selftest tests/vpad_ps4_selftest.c src/vpad_ps4.c src/apps_json.c
	./$(B)/host/vpad_ps4_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -DCHEATS_MEM_HOST_TEST -o $(B)/host/cheats_mem_selftest tests/cheats_mem_selftest.c src/cheats_mem.c src/apps_json.c
	./$(B)/host/cheats_mem_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -DRP_PROBE_HOST_TEST -o $(B)/host/rp_probe_selftest tests/rp_probe_selftest.c src/rp_probe.c src/apps_json.c -lpthread
	./$(B)/host/rp_probe_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Wno-missing-field-initializers -g -fsanitize=address,undefined $(if $(filter Darwin,$(shell uname)),,-D_DEFAULT_SOURCE -DRP_PAIR_NO_SIN_LEN) -Isrc -DRP_PAIR_HOST_TEST -o $(B)/host/rp_pair_selftest tests/rp_pair_selftest.c src/rp_pair.c src/apps_json.c -lpthread
	./$(B)/host/rp_pair_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -DDIR_NEXT_HOST_TEST -DSHELL_HOST_TEST -DPATH_POLICY_HOST_TEST -o $(B)/host/shell_selftest tests/shell_selftest.c src/shell.c src/path_policy.c src/path_hold.c src/room.c -lpthread
	./$(B)/host/shell_selftest
	$(HOST_CC) -Wall -Wextra -Werror -Isrc -DCONSOLE_HW_HOST_TEST -o $(B)/host/console_hw_selftest tests/console_hw_selftest.c src/console_hw.c
	./$(B)/host/console_hw_selftest

	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -Igen -I$(MONO_DIR) -DMINION_HOST_TEST -o $(B)/host/minion_selftest tests/minion_selftest.c src/minion_http.c src/minion_tr.c src/minion_conf.c gen/minion_strings.c gen/minion_assets.c -lpthread
	./$(B)/host/minion_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -o $(B)/host/minion_cheats_selftest tests/minion_cheats_selftest.c src/minion_catalog.c
	./$(B)/host/minion_cheats_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -o $(B)/host/minion_payloads_selftest tests/minion_payloads_selftest.c src/minion_catalog.c
	./$(B)/host/minion_payloads_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -D_DEFAULT_SOURCE -Isrc -DNET_FETCH_HOST_TEST -o $(B)/host/net_fetch_selftest tests/net_fetch_selftest.c src/net_fetch.c src/plog.c -lpthread
	./$(B)/host/net_fetch_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -DMG_HOST_TEST -DMG_ROOT='"$(B)/host/mg_root"' -o $(B)/host/minion_games_selftest tests/minion_games_selftest.c src/minion_games.c
	./$(B)/host/minion_games_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -DDIR_NEXT_HOST_TEST -DMG_HOST_TEST -DMS_HOST_TEST -DMS_HOME='"$(CURDIR)/$(B)/host/ms_root/home"' -DMS_BACKUPS='"$(CURDIR)/$(B)/host/ms_root/backups"' -DMS_USB_ROOT='"$(CURDIR)/$(B)/host/ms_root/mnt"' -DMS_USB_FMT='"$(CURDIR)/$(B)/host/ms_root/mnt/usb%d"' -DMS_WHERE_FILE='"$(CURDIR)/$(B)/host/ms_root/saves-where"' -o $(B)/host/minion_saves_selftest tests/minion_saves_selftest.c src/minion_saves.c src/minion_games.c src/path_policy.c src/path_hold.c -lpthread
	./$(B)/host/minion_saves_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -DDIR_NEXT_HOST_TEST -DMC_HOST_TEST -DPATH_POLICY_HOST_TEST -DMC_ROOT='"$(CURDIR)/$(B)/host/mc_root"' -o $(B)/host/minion_cleanup_selftest tests/minion_cleanup_selftest.c src/minion_power.c src/path_policy.c src/path_hold.c -lpthread
	./$(B)/host/minion_cleanup_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -I$(MONO_DIR) -DMINION_SMB_HOST_TEST -o $(B)/host/minion_smb_selftest tests/minion_smb_selftest.c src/minion_smb.c src/log_files.c $(MONO_DIR)/monocypher.c -lpthread
	./$(B)/host/minion_smb_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -DPATH_POLICY_HOST_TEST -o $(B)/host/minion_pkg_selftest tests/minion_pkg_selftest.c src/minion_pkg.c src/pkg_header.c src/path_policy.c
	./$(B)/host/minion_pkg_selftest
	$(HOST_CC) -Wall -Wextra -Werror -g -fsanitize=address,undefined -Isrc -DMINION_QUEUE_HOST_TEST -DPATH_POLICY_HOST_TEST -DMPK_TEST_ROOT='"$(CURDIR)/$(B)/host"' -o $(B)/host/minion_queue_selftest tests/minion_queue_selftest.c src/wake.c src/minion_queue.c src/minion_pkg.c src/minion_src.c src/pkg_header.c src/pkg_parts.c src/path_policy.c src/minion_http.c src/apps_json.c -lpthread
	./$(B)/host/minion_queue_selftest $(B)/host

# Minion's pages on this computer (harness/minion_harness.c: a program to look at, not a test): every screen with the PS4's own calls
# stood in for, network shares and HTTPS left out, at http://127.0.0.1:9133/ for a desktop browser.
MINION_HARNESS_SRCS := $(filter-out src/minion_smb.c,$(MINION_SRCS)) src/log_files.c src/path_policy.c src/path_hold.c src/pkg_header.c src/pkg_parts.c src/apps_json.c src/wake.c
minion-harness:
	@mkdir -p $(B)/harness
	$(HOST_CC) -Wall -Wextra -Werror -g -D_DARWIN_C_SOURCE -D_DEFAULT_SOURCE -DMINION_SMB_HOST_TEST -DNET_FETCH_HOST_TEST -Isrc -Igen -I$(AVA1) -I$(AVA1)/gen -I$(MONO_DIR) -o $(B)/harness/minion_harness harness/minion_harness.c $(MINION_HARNESS_SRCS) src/minion_smb.c src/plog.c $(MINION_GEN) $(MONO_DIR)/monocypher.c -lpthread

clean:
	rm -rf $(B) $(ELF) $(HELLO) padprobe.elf padtest.elf
