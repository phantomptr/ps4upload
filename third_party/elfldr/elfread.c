/* Copyright (C) 2025 John Törnblom

This program is free software; you can redistribute it and/or modify it
under the terms of the GNU General Public License as published by the
Free Software Foundation; either version 3, or (at your option) any
later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with this program; see the file COPYING. If not, see
<http://www.gnu.org/licenses/>.  */

// Taking an ELF off a socket and checking it, apart from elfldr.c so that it can be tested on a
// computer (payload/tests/elfldr_read_selftest.c).

#include <elf.h>
#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/types.h>

#include "elfldr.h"

// Larger than any payload; keeps the sizes below from wrapping around.
#define ELF_MAX_SIZE 0x20000000ul

/**
 * Everything the loader reads of the ELF is inside its elf_size bytes.
 **/
int
elfldr_sanity_check(uint8_t *elf, size_t elf_size) {
  Elf64_Ehdr *ehdr = (Elf64_Ehdr *)elf;
  Elf64_Phdr *phdr;

  if(elf_size < sizeof(Elf64_Ehdr)
     || ehdr->e_phoff > elf_size
     || elf_size - ehdr->e_phoff < ehdr->e_phnum * sizeof(Elf64_Phdr)
     || ehdr->e_shoff > elf_size
     || elf_size - ehdr->e_shoff < ehdr->e_shnum * sizeof(Elf64_Shdr)) {
    return -1;
  }

  if(ehdr->e_ident[0] != 0x7f || ehdr->e_ident[1] != 'E'
     || ehdr->e_ident[2] != 'L' || ehdr->e_ident[3] != 'F') {
    return -1;
  }

  phdr = (Elf64_Phdr *)(elf + ehdr->e_phoff);
  for(int i = 0; i < ehdr->e_phnum; i++) {
    if(phdr[i].p_offset > elf_size
       || phdr[i].p_filesz > elf_size - phdr[i].p_offset) {
      return -1;
    }
  }

  return 0;
}

/**
 * Read an ELF from a given socket.
 **/
int
elfldr_read(int fd, uint8_t **elf, size_t *elf_size) {
  Elf64_Shdr *shdr;
  Elf64_Ehdr ehdr;
  uint8_t *buf;
  uint8_t *bak;
  size_t size;
  size_t shend;
  size_t rem;

  if(recv(fd, &ehdr, sizeof(ehdr), MSG_WAITALL) != sizeof(ehdr)) {
    return -1;
  }

  if(ehdr.e_ident[0] != 0x7f || ehdr.e_ident[1] != 'E'
     || ehdr.e_ident[2] != 'L' || ehdr.e_ident[3] != 'F') {
    errno = ENOEXEC;
    return -1;
  }

  // The section headers say how much to read: without them the header below did not fit.
  if(!ehdr.e_shnum || ehdr.e_shoff < sizeof(ehdr) || ehdr.e_shoff > ELF_MAX_SIZE) {
    errno = ENOEXEC;
    return -1;
  }

  size = ehdr.e_shoff + ehdr.e_shnum * sizeof(Elf64_Ehdr);
  if(!(buf = malloc(size))) {
    return -1;
  }

  memcpy(buf, &ehdr, sizeof(ehdr));
  rem = size - sizeof(ehdr);
  if(recv(fd, buf + sizeof(ehdr), rem, MSG_WAITALL) != (ssize_t)rem) {
    free(buf);
    return -1;
  }

  shend = 0;
  shdr = (Elf64_Shdr *)(buf + ehdr.e_shoff);
  for(int i = 0; i < ehdr.e_shnum; i++) {
    if(shdr[i].sh_type == SHT_NOBITS) {
      continue;
    }
    if(shdr[i].sh_offset > ELF_MAX_SIZE || shdr[i].sh_size > ELF_MAX_SIZE) {
      free(buf);
      errno = ENOEXEC;
      return -1;
    }
    size_t end = shdr[i].sh_offset + shdr[i].sh_size;
    if(end > shend) {
      shend = end;
    }
  }

  // sections appear before section headers
  if(shend <= size) {
    if(elfldr_sanity_check(buf, size)) {
      free(buf);
      errno = ENOEXEC;
      return -1;
    }
    *elf = buf;
    *elf_size = size;
    return 0;
  }

  bak = buf;
  if(!(buf = realloc(buf, shend))) {
    free(bak);
    return -1;
  }

  rem = shend - size;
  if(recv(fd, buf + size, rem, MSG_WAITALL) != (ssize_t)rem) {
    free(buf);
    return -1;
  }

  if(elfldr_sanity_check(buf, shend)) {
    free(buf);
    errno = ENOEXEC;
    return -1;
  }

  *elf = buf;
  *elf_size = shend;

  return 0;
}
