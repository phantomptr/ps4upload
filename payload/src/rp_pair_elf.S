/* The pairing program (rppair/main.c), stripped, as bytes for rp_pair.c to send to the loader. */
    .section .rodata
    .globl rp_pair_elf, rp_pair_elf_end
    .balign 16
rp_pair_elf:
    .incbin "build/rppair.elf"
rp_pair_elf_end:
    .byte 0
    .section .note.GNU-stack,"",@progbits
