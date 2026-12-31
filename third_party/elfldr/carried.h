/* PS4Upload's own, not upstream's: the helper this build of the loader carries (carried.c). */
#pragma once

#include <stddef.h>
#include <stdint.h>

/* The most the packed helper may take. */
#define CARRIED_CAP (1792u * 1024u)

/* The carried program, unpacked and checked: 0 and a malloc'd copy, or -1 (none in it, or
 * damaged). */
int carried_program(uint8_t **elf, size_t *len);

/* listen(), as this build's loader calls it: once the port is open, the carried program is started,
 * the first time only, in a process of its own as one that is sent gets. */
int carrier_listen(int fd, int backlog);
