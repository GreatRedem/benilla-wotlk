// The little of a C library that Lua 5.1 calls, for a page, where there is none. What prints or reads a number is in
// `web/src/numbers.rs`, whose own are exact; `memcpy` and its like, and the mathematics, come with Rust.

#include <ctype.h>
#include <locale.h>
#include <math.h>
#include <setjmp.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "lua.h"
#include "lauxlib.h"
#include "lualib.h"

// ---- setjmp and longjmp: the three calls clang's `-wasm-enable-sjlj` turns them into

struct thrown { void *env; int val; };
struct jump { void *frame; uint32_t label; struct thrown thrown; };

void __wasm_setjmp(void *env, uint32_t label, void *frame) {
    struct jump *jump = env;
    jump->frame = frame;
    jump->label = label;
}

uint32_t __wasm_setjmp_test(void *env, void *frame) {
    struct jump *jump = env;
    return jump->frame == frame ? jump->label : 0;
}

// 1 is the number LLVM gives the exception that a longjmp is.
void __wasm_longjmp(void *env, int val) {
    struct jump *jump = env;
    jump->thrown.env = env;
    jump->thrown.val = val == 0 ? 1 : val;
    __builtin_wasm_throw(1, &jump->thrown);
}

// ---- characters, all of them ASCII, as in the "C" locale the client runs in

int isdigit(int c) { return c >= '0' && c <= '9'; }
int islower(int c) { return c >= 'a' && c <= 'z'; }
int isupper(int c) { return c >= 'A' && c <= 'Z'; }
int isalpha(int c) { return islower(c) || isupper(c); }
int isalnum(int c) { return isalpha(c) || isdigit(c); }
int iscntrl(int c) { return (c >= 0 && c < 32) || c == 127; }
int isprint(int c) { return c >= 32 && c < 127; }
int isspace(int c) { return c == ' ' || (c >= '\t' && c <= '\r'); }
int ispunct(int c) { return isprint(c) && c != ' ' && !isalnum(c); }
int isxdigit(int c) { return isdigit(c) || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'); }
int tolower(int c) { return isupper(c) ? c + 32 : c; }
int toupper(int c) { return islower(c) ? c - 32 : c; }

// ---- strings

void *memchr(const void *s, int c, size_t n) {
    const unsigned char *p = s;
    for (; n; n--, p++)
        if (*p == (unsigned char)c) return (void *)p;
    return NULL;
}

int strcmp(const char *a, const char *b) {
    for (; *a && *a == *b; a++, b++);
    return (unsigned char)*a - (unsigned char)*b;
}

int strncmp(const char *a, const char *b, size_t n) {
    for (; n && *a && *a == *b; a++, b++, n--);
    return n ? (unsigned char)*a - (unsigned char)*b : 0;
}

int strcoll(const char *a, const char *b) { return strcmp(a, b); }

char *strchr(const char *s, int c) {
    for (;; s++) {
        if (*s == (char)c) return (char *)s;
        if (!*s) return NULL;
    }
}

char *strrchr(const char *s, int c) {
    const char *last = NULL;
    for (;; s++) {
        if (*s == (char)c) last = s;
        if (!*s) return (char *)last;
    }
}

size_t strspn(const char *s, const char *set) {
    size_t n = 0;
    for (; s[n] && strchr(set, s[n]); n++);
    return n;
}

size_t strcspn(const char *s, const char *set) {
    size_t n = 0;
    for (; s[n] && !strchr(set, s[n]); n++);
    return n;
}

char *strpbrk(const char *s, const char *set) {
    s += strcspn(s, set);
    return *s ? (char *)s : NULL;
}

char *strstr(const char *s, const char *what) {
    size_t n = strlen(what);
    for (; *s || !n; s++) {
        if (!strncmp(s, what, n)) return (char *)s;
        if (!*s) break;
    }
    return NULL;
}

char *strcpy(char *to, const char *from) {
    memcpy(to, from, strlen(from) + 1);
    return to;
}

char *strncpy(char *to, const char *from, size_t n) {
    size_t i = 0;
    for (; i < n && from[i]; i++) to[i] = from[i];
    for (; i < n; i++) to[i] = 0;
    return to;
}

char *strcat(char *to, const char *from) {
    strcpy(to + strlen(to), from);
    return to;
}

char *strncat(char *to, const char *from, size_t n) {
    char *end = to + strlen(to);
    size_t i = 0;
    for (; i < n && from[i]; i++) end[i] = from[i];
    end[i] = 0;
    return to;
}

char *strerror(int code) { return "there are no files here"; }

unsigned long strtoul(const char *s, char **end, int base) {
    const char *p = s;
    unsigned long long n = 0;
    int minus = 0, any = 0, over = 0;
    for (; isspace((unsigned char)*p); p++);
    if (*p == '-' || *p == '+') minus = *p++ == '-';
    if ((base == 0 || base == 16) && p[0] == '0' && (p[1] | 32) == 'x' && isxdigit((unsigned char)p[2])) {
        p += 2;
        base = 16;
    }
    if (base == 0) base = *p == '0' ? 8 : 10;
    for (;; p++, any = 1) {
        int c = (unsigned char)*p;
        int digit = isdigit(c) ? c - '0' : isalpha(c) ? tolower(c) - 'a' + 10 : 99;
        if (digit >= base) break;
        n = n * base + digit;
        if (n > 0xffffffffull) over = 1, n &= 0xffffffffull;
    }
    if (end) *end = (char *)(any ? p : s);
    if (over) return 0xffffffffu;
    return minus ? -(unsigned long)n : (unsigned long)n;
}

// ---- printing

extern size_t benilla_float(char *to, double n, int kind, int precision, int point);
extern void benilla_print(const char *text, size_t len);

struct spec { int left, plus, space, point, zero, width, precision; };

// The text of one number or string, with its sign, brought to its width.
static char *pad(char *out, const struct spec *s, const char *sign, const char *text, size_t len, int zero) {
    size_t signs = strlen(sign), whole = signs + len;
    size_t gap = s->width > 0 && (size_t)s->width > whole ? s->width - whole : 0;
    if (!s->left && !zero) out = (char *)memset(out, ' ', gap) + gap;
    out = (char *)memcpy(out, sign, signs) + signs;
    if (!s->left && zero) out = (char *)memset(out, '0', gap) + gap;
    out = (char *)memcpy(out, text, len) + len;
    if (s->left) out = (char *)memset(out, ' ', gap) + gap;
    return out;
}

static char *whole(char *out, const struct spec *s, const char *sign, unsigned long long n, int base, int upper) {
    char digits[24], text[128];
    int count = 0, len = 0;
    for (; n; n /= base) digits[count++] = (upper ? "0123456789ABCDEF" : "0123456789abcdef")[n % base];
    int least = s->precision < 0 ? 1 : s->precision > 99 ? 99 : s->precision;
    if (base == 8 && s->point && least <= count) least = count + 1;
    for (int i = count; i < least; i++) text[len++] = '0';
    while (count) text[len++] = digits[--count];
    return pad(out, s, sign, text, len, s->zero && s->precision < 0);
}

static size_t print(char *buf, const char *f, va_list args) {
    char *out = buf;
    for (; *f; f++) {
        if (*f != '%') {
            *out++ = *f;
            continue;
        }
        struct spec s = {0};
        s.precision = -1;
        for (f++;; f++) {
            if (*f == '-') s.left = 1;
            else if (*f == '+') s.plus = 1;
            else if (*f == ' ') s.space = 1;
            else if (*f == '#') s.point = 1;
            else if (*f == '0') s.zero = 1;
            else break;
        }
        for (; isdigit(*f); f++) s.width = s.width * 10 + *f - '0';
        if (*f == '.')
            for (f++, s.precision = 0; isdigit(*f); f++) s.precision = s.precision * 10 + *f - '0';
        int longs = 0;
        for (; *f == 'l'; f++) longs++;
        switch (*f) {
        case 'd': case 'i': {
            long long n = longs > 1 ? va_arg(args, long long) : va_arg(args, int);
            const char *sign = n < 0 ? "-" : s.plus ? "+" : s.space ? " " : "";
            out = whole(out, &s, sign, n < 0 ? -(unsigned long long)n : n, 10, 0);
            break;
        }
        case 'u': case 'o': case 'x': case 'X': {
            unsigned long long n = longs > 1 ? va_arg(args, unsigned long long) : va_arg(args, unsigned);
            int base = *f == 'u' ? 10 : *f == 'o' ? 8 : 16;
            out = whole(out, &s, s.point && n && base == 16 ? (*f == 'X' ? "0X" : "0x") : "", n, base, *f == 'X');
            break;
        }
        case 'p': {
            uint32_t n = (uint32_t)va_arg(args, void *);
            s.precision = 8;
            out = whole(out, &s, "", n, 16, 1);
            break;
        }
        case 'c': {
            char c = va_arg(args, int);
            out = pad(out, &s, "", &c, 1, 0);
            break;
        }
        case 's': {
            const char *text = va_arg(args, const char *);
            const char *end = s.precision >= 0 ? memchr(text, 0, s.precision) : NULL;
            out = pad(out, &s, "", text, s.precision < 0 ? strlen(text) : end ? end - text : s.precision, 0);
            break;
        }
        case 'e': case 'E': case 'f': case 'F': case 'g': case 'G': {
            // The longest there is: 309 digits, the point and 99 more.
            char text[512];
            double n = va_arg(args, double);
            int minus = __builtin_signbit(n) != 0, finite = __builtin_isfinite(n);
            const char *sign = minus ? "-" : s.plus ? "+" : s.space ? " " : "";
            int precision = s.precision < 0 ? 6 : s.precision > 99 ? 99 : s.precision;
            size_t len = benilla_float(text, fabs(n), *f, precision, s.point);
            out = pad(out, &s, sign, text, len, s.zero && finite);
            break;
        }
        case '%':
            *out++ = '%';
            break;
        default:
            __builtin_trap();
        }
    }
    *out = 0;
    return out - buf;
}

int sprintf(char *buf, const char *format, ...) {
    va_list args;
    va_start(args, format);
    size_t len = print(buf, format, args);
    va_end(args);
    return len;
}

int fputs(const char *text, FILE *file) {
    benilla_print(text, strlen(text));
    return 0;
}

int fprintf(FILE *file, const char *format, ...) {
    char text[2048];
    va_list args;
    va_start(args, format);
    size_t len = print(text, format, args);
    va_end(args);
    benilla_print(text, len);
    return len;
}

// ---- there are no files, no environment and no locales

FILE *fopen(const char *path, const char *mode) { return NULL; }
FILE *freopen(const char *path, const char *mode, FILE *file) { return NULL; }
int fclose(FILE *file) { return 0; }
int getc(FILE *file) { return EOF; }
int ungetc(int c, FILE *file) { return EOF; }
int ferror(FILE *file) { return 0; }
int feof(FILE *file) { return 1; }
size_t fread(void *to, size_t size, size_t count, FILE *file) { return 0; }
char *fgets(char *to, int most, FILE *file) { return NULL; }
char *getenv(const char *name) { return NULL; }
void exit(int code) { __builtin_trap(); }

struct lconv *localeconv(void) {
    static struct lconv plain = {"."};
    return &plain;
}

// mlua gives Lua an allocator of its own; these are only named by the one Lua would bring.
void *realloc(void *at, size_t size) { __builtin_trap(); }
void free(void *at) { __builtin_trap(); }

// ---- numbers

int abs(int n) { return n < 0 ? -n : n; }

static uint64_t seed = 1;

void srand(unsigned to) { seed = to; }

int rand(void) {
    seed = seed * 6364136223846793005ull + 1442695040888963407ull;
    return seed >> 33;
}

double modf(double n, double *whole) {
    *whole = __builtin_isinf(n) ? n : __builtin_trunc(n);
    return __builtin_copysign(__builtin_isinf(n) ? 0 : n - *whole, n);
}

double frexp(double n, int *power) {
    union { double n; uint64_t bits; } u = {n};
    int e = u.bits >> 52 & 0x7ff;
    *power = 0;
    if (e == 0x7ff || n == 0) return n;
    if (e == 0) {
        n = frexp(n * 0x1p64, power);
        *power -= 64;
        return n;
    }
    *power = e - 0x3fe;
    u.bits = (u.bits & 0x800fffffffffffffull) | 0x3fe0000000000000ull;
    return u.n;
}

// ---- the two libraries left out

int luaopen_io(lua_State *L) {
    lua_newtable(L);
    return 1;
}

int luaopen_os(lua_State *L) {
    lua_newtable(L);
    return 1;
}
