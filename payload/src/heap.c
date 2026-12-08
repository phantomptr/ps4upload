/* heap.h. Built without the malloc renames (it calls libc's own). */
#include "heap.h"

#include <errno.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>

typedef void *SceLibcMspace;
SceLibcMspace sceLibcMspaceCreate(const char *name, void *base, size_t capacity, unsigned int flag);
void *sceLibcMspaceMalloc(SceLibcMspace msp, size_t size);
void *sceLibcMspaceCalloc(SceLibcMspace msp, size_t nelem, size_t size);
void *sceLibcMspaceRealloc(SceLibcMspace msp, void *ptr, size_t size);
int sceLibcMspaceFree(SceLibcMspace msp, void *ptr);
int sceLibcMspacePosixMemalign(SceLibcMspace msp, void **ptr, size_t boundary, size_t size);
size_t sceLibcMspaceMallocUsableSize(void *ptr);

static SceLibcMspace g_msp;
static uintptr_t g_lo, g_hi;

static int in_pool(const void *p) { return g_msp && (uintptr_t)p >= g_lo && (uintptr_t)p < g_hi; }

unsigned heap_init(void) {
    static const unsigned sizes_mib[] = { 128, 96, 64, 48, 32, 16 };
    size_t i;
    if (g_msp) return (unsigned)((g_hi - g_lo) >> 20);
    for (i = 0; i < sizeof sizes_mib / sizeof sizes_mib[0]; i++) {
        size_t len = (size_t)sizes_mib[i] << 20;
        void *base = mmap(NULL, len, PROT_READ | PROT_WRITE, MAP_ANON | MAP_PRIVATE, -1, 0);
        SceLibcMspace m;
        if (base == MAP_FAILED) continue;
        m = sceLibcMspaceCreate("ps4upload", base, len, 0);
        if (!m) {
            munmap(base, len);
            continue;
        }
        g_lo = (uintptr_t)base;
        g_hi = g_lo + len;
        g_msp = m;
        return sizes_mib[i];
    }
    return 0;
}

void *heap_malloc(size_t n) {
    void *p = g_msp ? sceLibcMspaceMalloc(g_msp, n ? n : 1) : NULL;
    return p ? p : malloc(n);
}

void *heap_calloc(size_t n, size_t size) {
    void *p = g_msp ? sceLibcMspaceCalloc(g_msp, n ? n : 1, size ? size : 1) : NULL;
    return p ? p : calloc(n, size);
}

void heap_free(void *p) {
    if (!p) return;
    if (in_pool(p)) (void)sceLibcMspaceFree(g_msp, p);
    else free(p);
}

void *heap_realloc(void *p, size_t n) {
    void *q;
    size_t old;
    if (!p) return heap_malloc(n);
    if (!n) {
        heap_free(p);
        return NULL;
    }
    if (!in_pool(p)) return realloc(p, n); /* libc's own pointer stays on libc's heap */
    if ((q = sceLibcMspaceRealloc(g_msp, p, n))) return q;
    /* The pool is full: move it to libc's heap. */
    if (!(q = malloc(n))) return NULL;
    old = sceLibcMspaceMallocUsableSize(p);
    memcpy(q, p, old < n ? old : n);
    (void)sceLibcMspaceFree(g_msp, p);
    return q;
}

int heap_posix_memalign(void **out, size_t align, size_t n) {
    if (g_msp && sceLibcMspacePosixMemalign(g_msp, out, align, n ? n : 1) == 0 && *out) return 0;
    return posix_memalign(out, align, n);
}
