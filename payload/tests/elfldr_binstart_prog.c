/* What tests/elfldr_binstart_selftest.c puts behind the start code and runs: a program as small as
 * an ELF gets, built the way the ELF loader is (position independent, with addresses to fill in
 * when it is loaded). It writes what it saw on a page the test put at a fixed place. */
#define BOARD ((volatile unsigned long *)0x200000000000UL)

static unsigned long zeroed[64];              /* not in the file: has to read as 0 */
static unsigned long value = 0x1234abcdUL;    /* in the file */
static unsigned long *volatile by_address = &value; /* an address to fill in (R_X86_64_RELATIVE) */
static const char text[] = "loaded";
static const char *volatile by_address_too = text;

void entry(void) {
  unsigned long sum = 0;
  for (unsigned i = 0; i < 64; i++) {
    sum |= zeroed[i];
  }
  BOARD[1] = *by_address;
  BOARD[2] = sum;
  BOARD[3] = (unsigned long)(unsigned char)by_address_too[0] | ((unsigned long)(unsigned char)by_address_too[5] << 8);
  BOARD[4] = (unsigned long)&value; /* where it was loaded */
  zeroed[0] = 1;                    /* and its memory takes a write */
  BOARD[0] = 0x600d;
}
