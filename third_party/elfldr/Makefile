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

all: elfldr-ps4.elf

socksrv.elf: socksrv.c elfldr.c elfread.c pt.c uri.c selfldr.c notify.c
	$(CC) $(CFLAGS) $^ -o $@
	$(STRIP) $@

socksrv_elf.c: socksrv.elf
	xxd -i $^ > $@

# (bootstrap-elf.c includes socksrv_elf.c.)
elfldr-ps4.elf: bootstrap-elf.c elfldr.c elfread.c pt.c notify.c socksrv_elf.c
	$(CC) $(CFLAGS) $(filter-out socksrv_elf.c,$^) -o $@
	$(STRIP) $@

clean:
	rm -f *.o socksrv.elf socksrv_elf.c

.INTERMEDIATE: socksrv.elf socksrv_elf.c
