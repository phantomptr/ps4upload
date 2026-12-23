/* third_party/elfldr/elfread.c: what the ELF loader takes off the socket, on a computer. */
#include <elf.h>
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

int elfldr_read(int fd, uint8_t **elf, size_t *elf_size);
int elfldr_sanity_check(uint8_t *elf, size_t elf_size);

static int failed;
#define CHECK(c) ((c) ? (void)0 : (void)(failed++, fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #c)))

typedef struct {
    int fd;
    const uint8_t *p;
    size_t n;
} send_t;

static void *sender(void *a) {
    send_t *s = a;
    size_t at = 0;
    while (at < s->n) {
        ssize_t w = send(s->fd, s->p + at, s->n - at, MSG_NOSIGNAL);
        if (w <= 0) break;
        at += (size_t)w;
    }
    shutdown(s->fd, SHUT_WR);
    return NULL;
}

/* 0 when the loader takes it, and then has the bytes that were sent. */
static int take(const uint8_t *p, size_t n) {
    int sv[2], rc;
    uint8_t *got = NULL;
    size_t len = 0;
    pthread_t t;
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, sv) != 0) abort();
    send_t s = { sv[0], p, n };
    if (pthread_create(&t, NULL, sender, &s) != 0) abort();
    rc = elfldr_read(sv[1], &got, &len);
    close(sv[1]);
    pthread_join(t, NULL);
    close(sv[0]);
    if (rc == 0) {
        CHECK(len <= n && !memcmp(got, p, len));
        free(got);
    }
    return rc;
}

typedef struct {
    Elf64_Ehdr eh;
    Elf64_Phdr ph;
    uint8_t body[64];
    Elf64_Shdr sh[2];
} img_t;

static img_t good(void) {
    img_t i;
    memset(&i, 0, sizeof i);
    memcpy(i.eh.e_ident, ELFMAG, SELFMAG);
    i.eh.e_phoff = offsetof(img_t, ph);
    i.eh.e_phnum = 1;
    i.eh.e_shoff = offsetof(img_t, sh);
    i.eh.e_shnum = 2;
    i.ph.p_type = PT_LOAD;
    i.ph.p_offset = offsetof(img_t, body);
    i.ph.p_filesz = i.ph.p_memsz = sizeof i.body;
    i.sh[1].sh_type = SHT_PROGBITS;
    i.sh[1].sh_offset = offsetof(img_t, body);
    i.sh[1].sh_size = sizeof i.body;
    return i;
}

int main(int argc, char **argv) {
    img_t i = good();
    int a;
    CHECK(take((uint8_t *)&i, sizeof i) == 0);
    /* No section headers (stripped): it wrote its header past an empty buffer. */
    i = good(), i.eh.e_shoff = 0, i.eh.e_shnum = 0;
    CHECK(take((uint8_t *)&i, sizeof i) == -1);
    i = good(), i.eh.e_shnum = 0;
    CHECK(take((uint8_t *)&i, sizeof i) == -1);
    i = good(), i.eh.e_shoff = 8;
    CHECK(take((uint8_t *)&i, sizeof i) == -1);
    /* Sizes that wrap around, or a part outside the file. */
    i = good(), i.eh.e_shoff = ~0ull - 8;
    CHECK(take((uint8_t *)&i, sizeof i) == -1);
    i = good(), i.sh[1].sh_offset = ~0ull - 8;
    CHECK(take((uint8_t *)&i, sizeof i) == -1);
    i = good(), i.ph.p_offset = 1 << 20;
    CHECK(take((uint8_t *)&i, sizeof i) == -1);
    i = good(), i.ph.p_offset = ~0ull - 8, i.ph.p_filesz = 64;
    CHECK(take((uint8_t *)&i, sizeof i) == -1);
    i = good(), i.eh.e_phoff = sizeof i - 8;
    CHECK(take((uint8_t *)&i, sizeof i) == -1);
    /* Cut off on the way, and no ELF. */
    i = good();
    CHECK(take((uint8_t *)&i, sizeof i - 1) == -1);
    CHECK(take((uint8_t *)&i, 10) == -1);
    i.eh.e_ident[1] = 'X';
    CHECK(take((uint8_t *)&i, sizeof i) == -1);
    /* Real payloads, named on the command line, are taken. */
    for (a = 1; a < argc; a++) {
        FILE *f = fopen(argv[a], "rb");
        long n;
        uint8_t *p;
        int rc;
        if (!f) {
            fprintf(stderr, "%s: not there\n", argv[a]);
            failed++;
            continue;
        }
        fseek(f, 0, SEEK_END), n = ftell(f), rewind(f);
        p = malloc((size_t)n + 1);
        if (!p || fread(p, 1, (size_t)n, f) != (size_t)n) abort();
        fclose(f);
        rc = take(p, (size_t)n);
        printf("%s: %s\n", rc == 0 ? "taken" : "REFUSED", argv[a]);
        if (rc != 0) failed++;
        free(p);
    }
    if (failed) return 1;
    puts("elfldr_read_selftest: ok");
    return 0;
}
