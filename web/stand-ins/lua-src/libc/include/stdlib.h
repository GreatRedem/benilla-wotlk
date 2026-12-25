#include <stddef.h>
#define EXIT_FAILURE 1
#define RAND_MAX 0x7fffffff
void *realloc(void *, size_t);
void free(void *);
_Noreturn void exit(int);
char *getenv(const char *);
int abs(int);
int rand(void);
void srand(unsigned);
double strtod(const char *, char **);
unsigned long strtoul(const char *, char **, int);
