#include <stddef.h>
#define EOF (-1)
#define BUFSIZ 1024
typedef struct FILE FILE;
#define stdin ((FILE *)1)
#define stdout ((FILE *)2)
#define stderr ((FILE *)3)
int sprintf(char *, const char *, ...), fprintf(FILE *, const char *, ...), fputs(const char *, FILE *);
FILE *fopen(const char *, const char *), *freopen(const char *, const char *, FILE *);
int fclose(FILE *), getc(FILE *), ferror(FILE *), feof(FILE *), ungetc(int, FILE *);
size_t fread(void *, size_t, size_t, FILE *);
char *fgets(char *, int, FILE *);
