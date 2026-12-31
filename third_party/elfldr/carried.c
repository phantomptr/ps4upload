/* PS4Upload's own, not upstream's: the "carrier" build of the loader (elfldr-carrier.elf) holds one
 * program, PS4Upload's helper, and starts it as soon as it listens on its port, exactly as if it had
 * been sent there: one file that starts both.
 *
 * The place for it is empty here. Whoever makes the file fills it (engine own_loader.rs,
 * scripts/release/helper-bin.py): how long the packed program is, how long it is unpacked, its
 * CRC-32, and the program as raw DEFLATE. The marker is spelled out once, so that place is found
 * by it. */
#undef listen /* the Makefile names carrier_listen for the loader's call */
#include "carried.h"

#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>

#include "inflate.h"
#ifndef CARRIED_HOST_TEST
#include "elfldr.h"
#include "notify.h"
#endif

static __attribute__((used, aligned(16))) volatile struct {
  char marker[16];
  uint32_t cap, packed, size, crc;
  uint8_t data[CARRIED_CAP];
} g_carried = {
  .marker = { 'P', 'S', '4', 'U', 'P', 'L', 'O', 'A', 'D', '-', 'C', 'A', 'R', 'R', 'Y', '1' },
  .cap = CARRIED_CAP,
};

/* More than any helper: a length beyond it is damage. */
#define SIZE_MOST (32u * 1024u * 1024u)

typedef struct {
  size_t in, out;
  uint8_t *to;
  size_t size;
} unpack_t;

static int
fill(void *ctx, uint8_t *buf, size_t cap, size_t *got) {
  unpack_t *u = ctx;
  size_t n = g_carried.packed - u->in;
  if(n > cap) {
    n = cap;
  }
  memcpy(buf, (const uint8_t *)g_carried.data + u->in, n);
  u->in += n;
  *got = n;
  return 0;
}

static int
flush(void *ctx, const uint8_t *p, size_t n) {
  unpack_t *u = ctx;
  if(n > u->size - u->out) {
    return 1;
  }
  memcpy(u->to + u->out, p, n);
  u->out += n;
  return 0;
}

int
carried_program(uint8_t **elf, size_t *len) {
  unpack_t u = { .size = g_carried.size };
  inflate_t *s;
  int ok;

  if(!g_carried.packed || g_carried.packed > CARRIED_CAP || u.size < 64
     || u.size > SIZE_MOST) {
    return -1;
  }
  s = calloc(1, sizeof(*s));
  u.to = malloc(u.size);
  if(!s || !u.to) {
    free(s);
    free(u.to);
    return -1;
  }
  s->fill = fill;
  s->flush = flush;
  s->ctx = &u;
  ok = inflate_run(s) == INFLATE_OK && u.out == u.size
       && inflate_crc32(0, u.to, u.size) == g_carried.crc
       && !memcmp(u.to, "\177ELF", 4);
  free(s);
  if(!ok) {
    free(u.to);
    return -1;
  }
  *elf = u.to;
  *len = u.size;
  return 0;
}

#ifndef CARRIED_HOST_TEST
int
carrier_listen(int fd, int backlog) {
  static char *const argv[] = { "payload.elf", 0 };
  static int done;
  int rc = listen(fd, backlog);
  uint8_t *elf;
  size_t len;

  if(rc || done) {
    return rc;
  }
  done = 1;
  if(carried_program(&elf, &len)) {
    notify("This PS4Upload file is damaged. Download it again");
    return rc;
  }
  if(elfldr_spawn(-1, argv, elf, len) < 0) {
    notify("The PS4Upload helper could not be started");
  }
  free(elf);
  return rc; /* the port serves either way */
}
#endif
