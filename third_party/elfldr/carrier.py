#!/usr/bin/env python3
"""The carrier build of the ELF loader (carried.c) with and without its empty room, and with a helper in it.

  carrier.py shrink <elfldr-carrier.elf> <out>        the build without its room, as it is checked in
  carrier.py fill <helper.elf> <out.bin>              one file (raw code) that starts the loader and the helper
  carrier.py unpack <file.bin> <out.elf>              the helper that is in such a file

The engine does the same as `fill` (engine own_loader.rs)."""
import os
import struct
import sys
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
MARKER = b"PS4UPLOAD-CARRY1"


def place(data):
    """Where the numbers behind the marker begin, and how much room there is."""
    if data.count(MARKER) != 1:
        raise SystemExit(f"carrier: the marker is there {data.count(MARKER)} times, not once")
    at = data.index(MARKER) + len(MARKER)
    return at, struct.unpack_from("<I", data, at)[0]


def shrink(elf):
    at, cap = place(elf)
    room = at + 16
    if elf[at + 4:room] != bytes(12) or elf[room:room + cap] != bytes(cap):
        raise SystemExit("carrier: its room is not empty")
    return elf[:room] + elf[room + cap:]


def fill(helper):
    if helper[:4] != b"\x7fELF":
        raise SystemExit("carrier: the helper is no ELF file")
    small = open(os.path.join(HERE, "elfldr-carrier.small"), "rb").read()
    start = open(os.path.join(HERE, "binstart-ps4.bin"), "rb").read()
    at, cap = place(small)
    packer = zlib.compressobj(9, zlib.DEFLATED, -15)
    packed = packer.compress(helper) + packer.flush()
    if len(packed) > cap:
        raise SystemExit(f"carrier: the helper takes {len(packed)} bytes packed, there is room for {cap} (CARRIED_CAP in carried.h)")
    numbers = struct.pack("<IIII", cap, len(packed), len(helper), zlib.crc32(helper))
    elf = small[:at] + numbers + packed + bytes(cap - len(packed)) + small[at + 16:]
    return start + elf + struct.pack("<I", len(elf))


def unpack(data):
    at, _cap = place(data)
    _cap, packed, size, crc = struct.unpack_from("<IIII", data, at)
    helper = zlib.decompress(data[at + 16:at + 16 + packed], -15)
    if len(helper) != size or zlib.crc32(helper) != crc:
        raise SystemExit("carrier: the helper in it is damaged")
    return helper


def main():
    does = {"shrink": shrink, "fill": fill, "unpack": unpack}
    if len(sys.argv) != 4 or sys.argv[1] not in does:
        raise SystemExit(__doc__)
    with open(sys.argv[2], "rb") as f:
        out = does[sys.argv[1]](f.read())
    with open(sys.argv[3], "wb") as f:
        f.write(out)
    print(f"{sys.argv[3]}: {len(out)} bytes")


if __name__ == "__main__":
    main()
