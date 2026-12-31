/* third_party/elfldr/binstart-ps4.bin: the start code the engine puts in front of an ELF loader that
 * goes to a loader for raw code (engine own_loader.rs, raw_form). Run here for real, on Linux
 * x86-64: in front of a small program it has to map memory, copy the program's parts, fill in its
 * addresses, run it, and give the memory back. The PS4's two system calls it makes (mmap 477 and
 * munmap 73) are caught and done by this test.
 *
 *   elfldr_binstart_selftest <binstart-ps4.bin> <a small program built as an ELF>
 */
#if defined(__linux__) && defined(__x86_64__)
#define _GNU_SOURCE
#include <errno.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <ucontext.h>
#include <unistd.h>

#define PS4_MMAP 477
#define PS4_MUNMAP 73
#define PS4_MAP_PRIVATE_ANON 0x1002

static struct {
  int mmaps, munmaps, other;
  unsigned long len, prot, flags, at;
  int fd;
  int wrong_unmap;
} seen;

/* A system call of the PS4's: done here, and answered the PS4's way (the carry flag says "failed"). */
static void on_sigsys(int sig, siginfo_t *si, void *raw) {
  ucontext_t *uc = raw;
  greg_t *g = uc->uc_mcontext.gregs;
  long r = -1;
  (void)sig;
  if (si->si_syscall == PS4_MMAP) {
    seen.mmaps++;
    seen.len = (unsigned long)g[REG_RSI];
    seen.prot = (unsigned long)g[REG_RDX];
    seen.flags = (unsigned long)g[REG_R10];
    seen.fd = (int)g[REG_R8];
    void *p = mmap(NULL, seen.len, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (p != MAP_FAILED) {
      seen.at = (unsigned long)p;
      r = (long)p;
    }
  } else if (si->si_syscall == PS4_MUNMAP) {
    seen.munmaps++;
    if ((unsigned long)g[REG_RDI] != seen.at || (unsigned long)g[REG_RSI] != seen.len) {
      seen.wrong_unmap = 1;
    }
    r = munmap((void *)g[REG_RDI], (size_t)g[REG_RSI]);
  } else {
    seen.other++;
  }
  if (r == -1) {
    g[REG_RAX] = ENOMEM;
    g[REG_EFL] |= 1;
  } else {
    g[REG_RAX] = r;
    g[REG_EFL] &= ~1L;
  }
}

static int fails;
#define CHECK(ok, ...)                                    \
  do {                                                    \
    if (!(ok)) {                                          \
      fails++;                                            \
      fprintf(stderr, "FAIL %s:%d: ", __FILE__, __LINE__); \
      fprintf(stderr, __VA_ARGS__);                       \
      fputc('\n', stderr);                                \
    }                                                     \
  } while (0)

static unsigned char *whole(const char *path, size_t *len) {
  FILE *f = fopen(path, "rb");
  if (!f) {
    perror(path);
    exit(2);
  }
  fseek(f, 0, SEEK_END);
  *len = (size_t)ftell(f);
  rewind(f);
  unsigned char *b = malloc(*len ? *len : 1);
  if (!b || fread(b, 1, *len, f) != *len) {
    fprintf(stderr, "%s: could not be read\n", path);
    exit(2);
  }
  fclose(f);
  return b;
}

/* The start code, `behind` and its length as one piece of memory that may run: the layout of the
 * ELF loader's own elfldr.bin, and what the engine sends. (LEAD bytes in front of it: clang's check
 * of a call looks there.) */
#define LEAD 64
static void *raw_form(const unsigned char *start, size_t start_len, const unsigned char *behind, size_t len) {
  unsigned char *m = mmap(NULL, LEAD + start_len + len + 4, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  if (m == MAP_FAILED) {
    perror("mmap");
    exit(2);
  }
  m += LEAD;
  uint32_t n = (uint32_t)len;
  memcpy(m, start, start_len);
  memcpy(m + start_len, behind, len);
  memcpy(m + start_len + len, &n, 4);
  return m;
}

int main(int argc, char **argv) {
  if (argc != 3) {
    fprintf(stderr, "usage: %s <binstart-ps4.bin> <program.elf>\n", argv[0]);
    return 2;
  }
  size_t start_len, prog_len;
  unsigned char *start = whole(argv[1], &start_len);
  unsigned char *prog = whole(argv[2], &prog_len);

  /* It begins by taking the address right behind itself: that is where the ELF has to stand. */
  CHECK(start_len > 15 && start[8] == 0x48 && start[9] == 0x8d && start[10] == 0x3d, "the start code does not begin as expected");
  int32_t rel;
  memcpy(&rel, start + 11, 4);
  CHECK((size_t)(15 + rel) == start_len, "the start code looks for its ELF at %d, and is %zu long", 15 + rel, start_len);
  CHECK(prog_len > 64 && !memcmp(prog, "\x7f" "ELF", 4), "%s is no ELF", argv[2]);

  volatile unsigned long *board = mmap((void *)0x200000000000UL, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0);
  if (board != (void *)0x200000000000UL) {
    perror("mmap of the page the program writes on");
    return 2;
  }

  struct sigaction sa;
  memset(&sa, 0, sizeof sa);
  sa.sa_sigaction = on_sigsys;
  sa.sa_flags = SA_SIGINFO;
  sigaction(SIGSYS, &sa, NULL);
  struct sock_filter filter[] = {
      BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, PS4_MMAP, 2, 0),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, PS4_MUNMAP, 1, 0),
      BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
      BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_TRAP),
  };
  struct sock_fprog fprog = {.len = sizeof filter / sizeof filter[0], .filter = filter};
  if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) || prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &fprog)) {
    /* Not a fault of the start code: say so, and let the other tests go on. */
    printf("elfldr_binstart_selftest: skipped, this computer does not let a test catch system calls (%s)\n", strerror(errno));
    return 0;
  }

  /* Something that is no ELF behind it: it returns, and maps nothing. */
  static const unsigned char junk[256] = {0x55, 0x48, 0x89, 0xe5};
  int (*run)(void) = raw_form(start, start_len, junk, sizeof junk);
  CHECK(run() == 0, "no ELF behind it: it did not return 0");
  CHECK(seen.mmaps == 0 && seen.munmaps == 0, "no ELF behind it: it asked for memory");

  run = raw_form(start, start_len, prog, prog_len);
  int rc = run();
  CHECK(rc == 0, "it returned %d", rc);
  CHECK(seen.mmaps == 1, "memory asked for %d times", seen.mmaps);
  CHECK(seen.prot == (PROT_READ | PROT_WRITE | PROT_EXEC), "memory asked for with protection %lx", seen.prot);
  CHECK(seen.flags == PS4_MAP_PRIVATE_ANON && seen.fd == -1, "memory asked for with flags %lx, file %d", seen.flags, seen.fd);
  CHECK(seen.len >= 4096 && seen.len % 0x4000 == 0, "memory asked for: %lu bytes", seen.len);
  CHECK(board[0] == 0x600d, "the program did not run to its end");
  CHECK(board[1] == 0x1234abcdUL, "an address in the program was not filled in: it read %lx", board[1]);
  CHECK(board[2] == 0, "the program's memory that is not in its file was not 0");
  CHECK(board[3] == ('l' | ((unsigned long)'d' << 8)), "the program's text read %lx", board[3]);
  CHECK(board[4] >= seen.at && board[4] < seen.at + seen.len, "the program ran outside the memory asked for");
  CHECK(seen.munmaps == 1 && !seen.wrong_unmap, "the memory was not given back as it was taken (%d times)", seen.munmaps);
  CHECK(seen.other == 0, "it made a system call this test does not know");

  free(start);
  free(prog);
  if (fails) {
    return 1;
  }
  printf("elfldr_binstart_selftest: ok (%zu bytes of start code ran a %zu byte program)\n", start_len, prog_len);
  return 0;
}
#else
#include <stdio.h>
int main(void) {
  printf("elfldr_binstart_selftest: skipped, it runs on Linux x86-64 only\n");
  return 0;
}
#endif
