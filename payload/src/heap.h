/* The helper's own memory pool.
 *
 * GoldHEN's loader runs payloads inside one shared process whose malloc heap had about 2 MiB free
 * (2026-12-07, PS4 Pro 9.00: the 0.0.1 helper could not allocate one 3 MiB AVA1 lane frame and
 * every upload stalled at 16 MiB). heap_init() maps the largest region it can (128 MiB down to
 * 16 MiB) and runs a libc mspace on it. The Makefile renames malloc/calloc/realloc/free/
 * posix_memalign in the helper's and AVA1's sources to the heap_* calls below, so they use the
 * pool; a pointer from outside the pool (strdup, libc internals) still goes back to libc's free.
 * Before heap_init, or when the pool is full, the calls fall back to libc's heap. */
#ifndef PS4UPLOAD_HEAP_H
#define PS4UPLOAD_HEAP_H

#include <stddef.h>

/* Maps the pool. Returns its size in MiB (0: no pool, libc's heap is used). */
unsigned heap_init(void);

void *heap_malloc(size_t n);
void *heap_calloc(size_t n, size_t size);
void *heap_realloc(void *p, size_t n);
void heap_free(void *p);
int heap_posix_memalign(void **out, size_t align, size_t n);

#endif
