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

all: elfldr-ps4.elf binstart-ps4.bin

socksrv.elf: socksrv.c elfldr.c elfread.c pt.c uri.c selfldr.c notify.c
	$(CC) $(CFLAGS) $^ -o $@
	$(STRIP) $@

socksrv_elf.c: socksrv.elf
	xxd -i $^ > $@

# (bootstrap-elf.c includes socksrv_elf.c.)
elfldr-ps4.elf: bootstrap-elf.c elfldr.c elfread.c pt.c notify.c socksrv_elf.c
	$(CC) $(CFLAGS) $(filter-out socksrv_elf.c,$^) -o $@
	$(STRIP) $@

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

clean:
	rm -f *.o socksrv.elf socksrv_elf.c elfldr_elf.c elfldr-ps4.bin

.INTERMEDIATE: socksrv.elf socksrv_elf.c elfldr_elf.c bootstrap-bin.o elfldr-ps4.bin
