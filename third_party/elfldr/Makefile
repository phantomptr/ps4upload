#   Copyright (C) 2025 John Törnblom
#
# This file is free software; you can redistribute it and/or modify it
# under the terms of the GNU General Public License as published by
# the Free Software Foundation; either version 3 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful, but
# WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU
# General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with this program; see the file COPYING. If not see
# <http://www.gnu.org/licenses/>.

ifdef PS4_PAYLOAD_SDK
    include $(PS4_PAYLOAD_SDK)/toolchain/orbis.mk
else
    $(error PS4_PAYLOAD_SDK is undefined)
endif

CFLAGS := -fPIC -Wall -Werror -mstackrealign

all: elfldr-ps4.elf elfldr-ps4-lean.elf binstart-ps4.bin elfldr-carrier.small

socksrv.elf: socksrv.c elfldr.c elfread.c pt.c uri.c selfldr.c notify.c
	$(CC) $(CFLAGS) $^ -o $@
	$(STRIP) $@

socksrv_elf.c: socksrv.elf
	xxd -i $^ > $@

# (bootstrap-elf.c includes socksrv_elf.c.)
elfldr-ps4.elf: bootstrap-elf.c elfldr.c elfread.c pt.c notify.c socksrv_elf.c
	$(CC) $(CFLAGS) $(filter-out socksrv_elf.c,$^) -o $@
	$(STRIP) $@

# The same sources without libSceNet, which orbis-clang links into everything and the loader never
# calls. Loading it is where the loader's process crashes on one PS4 (14.02, issue 227). It is what the
# app sends when the loader above did not open its port.
LEAN := -nodefaultlibs
LEAN_LIBS := -lc -lSceLibcInternal -lkernel_web
lean/socksrv.elf: socksrv.c elfldr.c elfread.c pt.c uri.c selfldr.c notify.c
	@mkdir -p lean
	$(CC) $(CFLAGS) $(LEAN) $^ $(LEAN_LIBS) -o $@
	$(STRIP) $@

lean/socksrv_elf.c: lean/socksrv.elf
	cd lean && xxd -i socksrv.elf > socksrv_elf.c

# (bootstrap-elf.c is copied beside it: an include looks in its own folder first.)
elfldr-ps4-lean.elf: bootstrap-elf.c elfldr.c elfread.c pt.c notify.c lean/socksrv_elf.c
	cp bootstrap-elf.c lean/
	$(CC) $(CFLAGS) $(LEAN) -I. lean/bootstrap-elf.c elfldr.c elfread.c pt.c notify.c $(LEAN_LIBS) -o $@
	$(STRIP) $@
	! readelf -d $@ | grep libSceNet
	! readelf -d lean/socksrv.elf | grep libSceNet

# The same loader as raw code, for a loader that jumps into what it is sent and knows no ELF files
# (a GoldHEN whose BinLoader starts none): upstream's bootstrap-bin.c in front of the ELF, as in
# upstream's own elfldr.bin. Only its start code is kept (binstart-ps4.bin): the engine puts it
# in front of the ELF loader it sends, this build or a release, and the ELF's length behind it. The
# last line checks the layout that relies on.
elfldr_elf.c: elfldr-ps4.elf
	xxd -i $^ | sed 's/elfldr_ps4_elf/elfldr_elf/g' > $@

bootstrap-bin.o: bootstrap-bin.c elfldr_elf.c
	$(CC) $(CFLAGS) -c $< -o $@

elfldr-ps4.bin: bootstrap-bin.o
	$(LD) -T bin_x86_64.x -o $@ $<
	$(OBJCOPY) -O binary --only-section=.text $@

binstart-ps4.bin: elfldr-ps4.bin elfldr-ps4.elf
	head -c $$(( $$(wc -c < elfldr-ps4.bin) - $$(wc -c < elfldr-ps4.elf) - 4 )) elfldr-ps4.bin > $@
	tail -c +$$(( $$(wc -c < $@) + 1 )) elfldr-ps4.bin | head -c $$(wc -c < elfldr-ps4.elf) | cmp - elfldr-ps4.elf

# The carrier: the same loader with room for one program, PS4Upload's helper, which it starts by itself
# once it listens (carried.c). Kept without its empty room (elfldr-carrier.small): who fills it puts
# the room back (carrier.py does it here, own_loader.rs in the engine). Not a line of the loader is
# changed for it: its call of listen() goes through carried.c, which starts the program after it.
PAYLOAD_SRC := ../../payload/src
carrier/socksrv.elf: socksrv.c elfldr.c elfread.c pt.c uri.c selfldr.c notify.c carried.c $(PAYLOAD_SRC)/inflate.c
	@mkdir -p carrier
	$(CC) $(CFLAGS) -Dlisten=carrier_listen -I$(PAYLOAD_SRC) $^ -o $@
	$(STRIP) $@

carrier/socksrv_elf.c: carrier/socksrv.elf
	cd carrier && xxd -i socksrv.elf > socksrv_elf.c

# (bootstrap-elf.c is copied beside it: an include looks in its own folder first.)
carrier/elfldr-carrier.elf: bootstrap-elf.c elfldr.c elfread.c pt.c notify.c carrier/socksrv_elf.c
	cp bootstrap-elf.c carrier/
	$(CC) $(CFLAGS) -I. carrier/bootstrap-elf.c elfldr.c elfread.c pt.c notify.c -o $@
	$(STRIP) $@

elfldr-carrier.small: carrier/elfldr-carrier.elf carrier.py
	python3 carrier.py shrink carrier/elfldr-carrier.elf $@

clean:
	rm -rf carrier lean
	rm -f *.o socksrv.elf socksrv_elf.c elfldr_elf.c elfldr-ps4.bin

.INTERMEDIATE: socksrv.elf socksrv_elf.c elfldr_elf.c bootstrap-bin.o elfldr-ps4.bin
