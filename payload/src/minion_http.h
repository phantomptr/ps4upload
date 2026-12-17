/* Minion on the PS4 (minion_server.h): the pure HTTP pieces. Request heads, form and query fields,
 * cookies, the Host and Origin rules, a growing text buffer with HTML escaping, and sizes as the
 * app writes them. No system calls; host-tested by tests/minion_selftest.c. */
#ifndef PS4UPLOAD_MINION_HTTP_H
#define PS4UPLOAD_MINION_HTTP_H

#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>

#define MH_HEAD_MAX 8192u  /* request line + headers, blank line included */
#define MH_BODY_MAX 65536u /* a form's body */
#define MH_OUT_MAX (8u << 20) /* the largest page or file a buffer grows to */

typedef struct {
    char method[8];
    char path[1024];  /* percent-escapes left as they are; without the query */
    char query[1024]; /* after '?', "" when none */
    char host[128];
    char origin[256];
    char referer[512];
    char cookie[1024];
    char accept_lang[160];
    char content_type[96];
    char range[96];
    uint64_t content_length;
    size_t header_len; /* through the blank line */
    int has_origin;
    int chunked;
    uint32_t peer; /* the client's IPv4 address, host order; set by the server */
} mh_req_t;

enum { MH_OK = 0, MH_MORE = 1, MH_BAD = -1, MH_TOO_BIG = -2 };

/* The head in buf (len bytes so far): MH_OK, MH_MORE (no blank line yet, within MH_HEAD_MAX),
 * MH_BAD, or MH_TOO_BIG (a head over MH_HEAD_MAX, or a body over MH_BODY_MAX). */
int mh_parse(const char *buf, size_t len, mh_req_t *r);

/* `key`'s value in an application/x-www-form-urlencoded text (a query or a form body), decoded
 * ('+' a space, %XX a byte; a NUL byte refused): 1 found (into out, always ended), 0 not there,
 * -1 too long or not valid. The first one counts. */
int mh_field(const char *text, size_t n, const char *key, char *out, size_t cap);
/* The same, for the field's nth time (0 the first): a form sends a ticked box's name once per box. */
int mh_field_nth(const char *text, size_t n, const char *key, int nth, char *out, size_t cap);
/* Cookie `name` from a Cookie header: 1 found (into out), else 0. */
int mh_cookie(const char *cookies, const char *name, char *out, size_t cap);

/* The Host rule (a page that renamed itself to point at the PS4 is refused): "127.0.0.1:<port>",
 * "localhost:<port>" or one of the PS4's own addresses with ":<port>" (any letter case). 1 ok. */
int mh_host_ok(const char *host, uint16_t port, const char *const *own, size_t n_own);
/* A request from another site is refused: no Origin header is fine; else it must be "http://" and
 * the request's own Host. "null" is refused. 1 ok. */
int mh_origin_ok(int has_origin, const char *origin, const char *host);

/* ---- a growing text buffer (never past MH_OUT_MAX; `bad` once memory or room ran out) ---- */
typedef struct {
    char *p;
    size_t len, cap;
    int bad;
} mb_t;

void mb_init(mb_t *b);
void mb_free(mb_t *b);
void mb_putn(mb_t *b, const char *s, size_t n);
void mb_put(mb_t *b, const char *s);
void mb_printf(mb_t *b, const char *fmt, ...) __attribute__((format(printf, 2, 3)));
void mb_vprintf(mb_t *b, const char *fmt, va_list ap);
/* Text for HTML: & < > " ' as entities. */
void mb_esc(mb_t *b, const char *s);
/* A value for a URL's query: all but A-Z a-z 0-9 - _ . ~ percent-encoded. */
void mb_enc(mb_t *b, const char *s);
/* A JSON string with its quotes. */
void mb_json(mb_t *b, const char *s);
/* The text so far (always NUL-ended; "" when nothing). */
const char *mb_str(const mb_t *b);

/* `tmpl` with each "{name}" replaced by its value from vars (name, value, name, value, ..., NULL),
 * every value HTML-escaped and the template itself too. An unknown name stays as it is. */
void mb_fill_esc(mb_t *b, const char *tmpl, const char *const *vars);

/* "4.63 GiB": binary units, as the app shows sizes. */
void mh_size_text(uint64_t n, char out[32]);
/* Whole percent of done in total (0 when the total is unknown, at most 100). */
unsigned mh_percent(uint64_t done, uint64_t total);
/* Percent-decodes `in` (no '+' rule: a path) into out: 0, or -1 (bad escape, NUL byte, too long). */
int mh_unescape(const char *in, char *out, size_t cap);

#endif
