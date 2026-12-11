/* The pairing program (rppair/main.c), stripped, as bytes for rp_pair.c to send to the loader.
 * RPPAIR_ELF: its path in the build folder (payload/Makefile). */
    .section .rodata
    .globl rp_pair_elf, rp_pair_elf_end
    .balign 16
rp_pair_elf:
    .incbin RPPAIR_ELF
rp_pair_elf_end:
    .byte 0
    .section .note.GNU-stack,"",@progbits
