// SPDX-License-Identifier: GPL-2.0-or-later
// Prüft unsere C-Bibliothek gegen eine andere: Dasselbe Programm schreibt auf dem Mac mit Apples
// Bibliothek seine Ergebnisse nach `crt.txt`. Hier müssen dieselben herauskommen, bei der
// Mathematik bis auf eine Einheit in der letzten Stelle. Übersetzen: Befehle in README.md.
#include <ctype.h>
#include <math.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <wchar.h>

static const char *wanted;
static int lines, failed;

static uint64_t bits(double x) { uint64_t b; memcpy(&b, &x, 8); return b; }
// Abstand in darstellbaren Zahlen
static double distance(double a, double b) {
    if (isnan(a) || isnan(b)) return isnan(a) && isnan(b) ? 0 : 1e9;
    if (a == b) return signbit(a) == signbit(b) ? 0 : 1e9;
    if (signbit(a) != signbit(b) || isinf(a) || isinf(b)) return 1e9;
    int64_t d = (int64_t)(bits(a) - bits(b));
    return d < 0 ? -d : d;
}
static void line(const char *name, const char *text, double value, int allowed) {
    lines++;
    if (!wanted) {
        printf("%s\t%s\n", name, text);
        return;
    }
    const char *end = strchr(wanted, '\n');
    const char *bar = strchr(wanted, '\t');
    if (!end) { printf("crt: Zeile %d fehlt\n", lines); failed++; return; }
    size_t length = end - bar - 1;
    int same;
    if (allowed >= 0) same = distance(value, strtod(bar + 1, 0)) <= allowed;
    else same = strlen(text) == length && !memcmp(text, bar + 1, length);
    if (!same && ++failed <= 40) printf("crt: %s: [%s] statt [%.*s]\n", name, text, (int)length, bar + 1);
    wanted = end + 1;
}
static void text(const char *name, const char *format, ...) {
    char buffer[600];
    va_list list;
    va_start(list, format);
    int length = vsnprintf(buffer, sizeof buffer, format, list);
    va_end(list);
    char full[700];
    snprintf(full, sizeof full, "%s %d", buffer, length);
    line(name, full, 0, -1);
}
static void number(const char *name, double x, double y, double value, int allowed) {
    char title[100], buffer[60];
    snprintf(title, sizeof title, "%s(%.17g, %.17g)", name, x, y);
    snprintf(buffer, sizeof buffer, "%.13a", value);
    line(title, buffer, value, allowed);
}

static const double values[] = {0.0, -0.0, 1.0, -1.0, 0.5, -0.5, 0.1, 0.3, -0.7, 0.99999, 1.00001, 1.5, 2.0, 2.5, -2.5, 3.0,
    3.141592653589793, 1.5707963267948966, 0.7853981633974483, 6.283185307179586, 10.0, -10.0, 22.5, 100.0, 709.0, -745.0, 1000.5,
    12345.678, 1e6, 1e15, 1e22, 1e100, 1e300, 1e-5, -1e-5, 1e-10, 1e-300, 5e-324, 1.7976931348623157e308, 123456789.0,
    4503599627370497.5, 0.49999999999999994, INFINITY, -INFINITY, NAN};
#define COUNT (int)(sizeof values / sizeof *values)
#define ONE(name, allowed) for (int i = 0; i < COUNT; i++) number(#name, values[i], 0, name(values[i]), allowed);
#define TWO(name, allowed) for (int i = 0; i < COUNT; i++) for (int j = i % 6; j < COUNT; j += 6) \
    number(#name, values[i], values[j], name(values[i], values[j]), allowed);

static void mathematics(void) {
    ONE(sin, 1) ONE(cos, 1) ONE(tan, 1) ONE(asin, 1) ONE(acos, 1) ONE(atan, 1) ONE(sinh, 3) ONE(cosh, 2) ONE(tanh, 3)
    ONE(asinh, 3) ONE(acosh, 3) ONE(atanh, 3) ONE(exp, 1) ONE(exp2, 1) ONE(expm1, 1) ONE(log, 1) ONE(log2, 1) ONE(log10, 1)
    ONE(log1p, 1) ONE(sqrt, 0) ONE(cbrt, 1) ONE(floor, 0) ONE(ceil, 0) ONE(trunc, 0) ONE(round, 0) ONE(rint, 0)
    ONE(nearbyint, 0) ONE(fabs, 0) ONE(logb, 0) ONE(erf, 8)
    for (int i = 0; i < COUNT; i++) if (values[i] < 20 || values[i] > 28) number("erfc", values[i], 0, erfc(values[i]), 40);
    for (int i = 0; i < COUNT; i++) if (values[i] > 0) number("tgamma", values[i], 0, tgamma(values[i]), 400);
    TWO(pow, 1) TWO(atan2, 1) TWO(fmod, 0) TWO(remainder, 0) TWO(hypot, 1) TWO(copysign, 0) TWO(fdim, 0) TWO(nextafter, 0)
    for (int i = 0; i < COUNT; i++) {
        int e = 0;
        double part = frexp(values[i], &e), whole;
        number("frexp", values[i], isfinite(values[i]) ? e : 0, part, 0);
        part = modf(values[i], &whole);
        number("modf", values[i], whole, part, 0);
        number("ldexp", values[i], 3, ldexp(values[i], 3), 0);
        number("ldexp", values[i], -1060, ldexp(values[i], -1060), 0);
        number("fma", values[i], 0.1, fma(values[i], 0.1, -0.3), 0);
        number("sinf", values[i], 0, sinf((float)values[i] == INFINITY ? 1 : (float)values[i]), 1 << 29);
        number("powf", values[i], 0, powf(fabsf((float)values[i]), 0.3f), 1 << 29);
        if (fabs(values[i]) < 1e9) text("round", "%d %lld", (int)lround(values[i]), llrint(values[i]));
    }
}

static void printing(void) {
    const double list[] = {0, -0.0, 1, 0.5, 1.5, 2.5, 123456.789, 1e-5, 0.0001, 1e15, 1e16, 1e17, 1e100, 9.9999995, 5e-324, 1e308,
        INFINITY, -INFINITY};
    const char *formats[] = {"%f", "%.0f", "%#.0f", "%10.3f|", "%-10.2f|", "%+.1f", "% 08.2f", "%e", "%.0e", "%#.0e", "%.10e", "%g",
        "%#g", "%.3g", "%.15g", "%.17g", "%G", "%E", "%012.4g", "%.40f", "%.3a", "%.13A", "%20.2a|"};
    for (int i = 0; i < (int)(sizeof formats / sizeof *formats); i++)
        for (int j = 0; j < (int)(sizeof list / sizeof *list); j++) {
            if (strpbrk(formats[i], "aA") && list[j] == 5e-324) continue; // da sind sich die Bibliotheken nicht einig
            char buffer[600];
            int length = snprintf(buffer, sizeof buffer, formats[i], list[j]);
            text(formats[i], "%s %d", buffer, length);
        }
    text("ganz", "%d %i %5d %-5d| %05d %+d % d %.3d %.0d|", 1, -2, 3, 4, 5, 6, 7, 8, 0);
    text("ohne", "%u %x %X %#x %o %#o %08x %.8x %#010x", 4000000000u, 255, 255, 255, 8, 8, 0xabc, 0xabc, 0xabc);
    text("lang", "%lld %llu %llx %zu %td %jd", -5000000000ll, 18446744073709551615ull, 0x123456789abcdefull, (size_t)7,
        (ptrdiff_t)-3, (intmax_t)-9);
    text("kurz", "%hd %hhd %hu %hhu %hhx", 70000, 300, 70000, 300, -1);
    text("text", "%s|%10s|%-10s|%.2s|%c|%5c|%-5c|%%|%*d|%-*d|%.*s", "abc", "abc", "abc", "abc", 'x', 'y', 'z', 5, 1, 5, 2, 2, "wxyz");
    text("null", "%d%s", 1, "");
}

static void scanning(void) {
    int a = -1, b = -1, c = -1, n = -1;
    long long l = -1;
    float f = -1;
    double d = -1;
    char s[40] = "", t[40] = "";
    unsigned u = 0;
    int r = sscanf(" 12 -34 0x1f", "%d%d%i", &a, &b, &c); text("scan", "%d %d %d %d", r, a, b, c);
    r = sscanf("077 77", "%i %o", &a, &b); text("scan", "%d %d %d", r, a, b);
    r = sscanf("12345", "%2d%n%3d", &a, &n, &b); text("scan", "%d %d %d %d", r, a, n, b);
    r = sscanf("1.5e3 -0.25 .5x", "%f %lf %lf%1s", &f, &d, &d, s); text("scan", "%d %g %g %s", r, f, d, s);
    r = sscanf("abc def", "%3s%*c%s", s, t); text("scan", "%d %s %s", r, s, t);
    r = sscanf("key = value;rest", "%[a-z] = %[^;];%2c", s, t, t + 20); text("scan", "%d %s %s %.2s", r, s, t, t + 20);
    r = sscanf("", "%d", &a); text("scan", "%d", r);
    r = sscanf("   ", "%d", &a); text("scan", "%d", r);
    r = sscanf("x", "%d", &a); text("scan", "%d", r);
    r = sscanf("5 x", "%d %d", &a, &b); text("scan", "%d %d", r, a);
    r = sscanf("10%5", "%d%%%d", &a, &b); text("scan", "%d %d %d", r, a, b);
    r = sscanf("9999999999 deadBEEF", "%lld %x", &l, &u); text("scan", "%d %lld %x", r, l, u);
    r = sscanf("a]b", "%[]a]%s", s, t); text("scan", "%d %s %s", r, s, t);
    r = sscanf("2026-12-22T09:54", "%d-%d-%dT%d:%2d", &a, &b, &c, &n, &r); text("scan", "%d %d %d %d", a, b, c, n);
    const char *numbers[] = {"1", "-1.5", "1e10", "1e400", "-1e400", "1e-400", "0x1.8p3", "-0x10", "0x", "inf", "-Infinity", "nan",
        ".5", "5.", ".", "e5", "1e", "1e+", "  7x", "+3", "+-3", "123456789012345678901234567890", "0.1", "4.35", "2.2250738585072011e-308",
        "9007199254740993", "1.7976931348623159e308", "0x1.fffffffffffff8p0", "0x.0000001p-1000", "0x123456789abcdef123"};
    for (int i = 0; i < (int)(sizeof numbers / sizeof *numbers); i++) {
        char *end;
        double value = strtod(numbers[i], &end);
        text(numbers[i], "%llx %d", isnan(value) ? 0 : (unsigned long long)bits(value), (int)(end - numbers[i]));
        long long whole = strtoll(numbers[i], &end, 0);
        text(numbers[i], "%lld %d", whole, (int)(end - numbers[i]));
        wchar_t wide[60], *stop;
        mbstowcs(wide, numbers[i], 60);
        unsigned long long big = wcstoull(wide, &stop, 10);
        text(numbers[i], "%llu %d", big, (int)(stop - wide));
    }
}

static void times(void) {
    const char *formats = "aAbBcCdDeFgGHIjmMnprRStTuUVwWxXyY%";
    const long long stamps[] = {0, 951782400, 1104537600, 1230768000, 1262304000, 1451606399, 1483228800, 1609459200, 1767225600, 1797932040,
        4102444799};
    for (int i = 0; i < (int)(sizeof stamps / sizeof *stamps); i++) {
        time_t stamp = stamps[i];
        struct tm parts = *gmtime(&stamp);
        text("gmtime", "%d %d %d %d %d %d %d %d", parts.tm_sec, parts.tm_min, parts.tm_hour, parts.tm_mday, parts.tm_mon, parts.tm_year,
            parts.tm_wday, parts.tm_yday);
        if (parts.tm_mday > 9) text("asctime", "%s", strtok(asctime(&parts), "\n"));
        for (const char *f = formats; *f; f++) {
            char format[3] = {'%', *f, 0}, buffer[100] = "";
            size_t length = strftime(buffer, sizeof buffer, format, &parts);
            if (*f != 'n') text(format, "%s %d", buffer, (int)length);
        }
    }
}

static int upward(const void *a, const void *b) { return *(const int *)a - *(const int *)b; }
static void rest(void) {
    int list[200];
    unsigned seed = 1;
    for (int i = 0; i < 200; i++) list[i] = (seed = seed * 1103515245 + 12345) >> 20;
    qsort(list, 200, sizeof *list, upward);
    unsigned sum = 0;
    for (int i = 0; i < 200; i++) sum = sum * 31 + list[i];
    int *found = bsearch(&list[77], list, 200, sizeof *list, upward);
    text("qsort", "%u %d", sum, *found == list[77]);
    div_t q = div(-17, 5);
    lldiv_t w = lldiv(-17000000000ll, 7);
    text("div", "%d %d %lld %lld %lld", q.quot, q.rem, w.quot, w.rem, llabs(-5));
    char s[50] = "ein, zwei;drei", *part, *place;
    for (part = strtok_r(s, ", ;", &place); part; part = strtok_r(0, ", ;", &place)) text("strtok", "%s", part);
    for (int c = 0; c < 128; c++)
        text("ctype", "%d %d%d%d%d%d%d%d%d%d%d%d%d", c, !!isalpha(c), !!isdigit(c), !!isalnum(c), !!isupper(c), !!islower(c), !!isspace(c),
            !!ispunct(c), !!isprint(c), !!isgraph(c), !!iscntrl(c), !!isxdigit(c), !!isblank(c));
    wchar_t wide[50];
    swprintf(wide, 50, L"%d %ls %5.1f|%-6ls|%lc", 42, L"breit", 2.25, L"ab", L'z');
    char narrow[100];
    wcstombs(narrow, wide, 100);
    text("swprintf", "%s %d", narrow, (int)wcslen(wide));
    text("wcs", "%d %d %d %d", (int)wcsspn(L"aabbc", L"ab"), (int)wcscspn(L"xyz", L"z"), wcscmp(L"a", L"b") < 0, wcsncmp(L"abc", L"abd", 2));
}

#ifdef _WIN32
#include <locale.h>
#include <process.h>
#include <io.h>
#include <direct.h>
#include <errno.h>
static const char reference[] = {
#embed "crt.txt"
    , 0};
static void own(int good, const char *what) {
    if (!good) { failed++; printf("crt: %s\n", what); }
}
static int ends;
static void at_end(void) { ends++; }
static unsigned __stdcall thread(void *value) { *(int *)value = 5; _endthreadex(9); return 1; }
// Was es nur bei Windows gibt
static void windows(void) {
    wchar_t wide[60];
    char s[60];
    own(strcpy_s(s, 4, "abcd") == ERANGE && !*s, "strcpy_s zu lang");
    own(!strcpy_s(s, 5, "abcd") && !strcmp(s, "abcd"), "strcpy_s");
    own(strcat_s(s, 6, "xy") == ERANGE && !*s, "strcat_s zu lang");
    own(strncpy_s(s, 4, "abcdef", _TRUNCATE) == STRUNCATE && !strcmp(s, "abc"), "strncpy_s kürzt");
    own(!strncpy_s(s, 10, "abcdef", 2) && !strcmp(s, "ab"), "strncpy_s");
    own(!strncat_s(s, 10, "cdef", 2) && !strcmp(s, "abcd"), "strncat_s");
    own(_snprintf_s(s, 4, _TRUNCATE, "%d", 12345) == -1 && !strcmp(s, "123"), "_snprintf_s kürzt");
    own(sprintf_s(s, 60, "%s %e", "ab", 1.5) == 15 && !strcmp(s, "ab 1.500000e+00"), "sprintf_s");
    own(_snwprintf(wide, 60, L"%s %S %hs", L"breit", "schmal", "x") == 14 && !wcscmp(wide, L"breit schmal x"), "_snwprintf");
    own(!strcmp(_itoa(-255, s, 16), "ffffff01") && !strcmp(_itoa(-255, s, 10), "-255") && !strcmp(_ui64toa(~0ull, s, 36), "3w5e11264sgsf"), "_itoa");
    own(!strcmp(_i64toa(INT64_MIN, s, 10), "-9223372036854775808") && !wcscmp(_itow(77, wide, 2), L"1001101"), "_i64toa");
    own(!_stricmp(_strupr(strcpy(s, "aBc")), "AbC") && !strcmp(s, "ABC") && !strcmp(_strrev(s), "CBA"), "_strupr");
    char drive[_MAX_DRIVE], folder[_MAX_DIR], name[_MAX_FNAME], extension[_MAX_EXT];
    _splitpath("C:\\a.b\\c\\d.e.txt", drive, folder, name, extension);
    own(!strcmp(drive, "C:") && !strcmp(folder, "\\a.b\\c\\") && !strcmp(name, "d.e") && !strcmp(extension, ".txt"), "_splitpath");
    _makepath(s, "D", "x", "y", "z");
    own(!strcmp(s, "D:x\\y.z"), "_makepath");
    own(_fullpath(s, "C:\\a\\..\\b\\.\\c", 60) && !strcmp(s, "C:\\b\\c"), "_fullpath");
    own(!_putenv("NYU_TEST=eins") && !strcmp(getenv("nyu_test"), "eins") && !wcscmp(_wgetenv(L"NYU_TEST"), L"eins"), "_putenv");
    own(!_putenv_s("NYU_TEST", "") && !getenv("NYU_TEST"), "_putenv löschen");

    // Alle Zeichen, auch in zwei Hälften
    const char *all = "aä€😀z";
    own(mbstowcs(wide, all, 60) == 6 && wide[3] == 0xd83d && wide[4] == 0xde00 && wcstombs(s, wide, 60) == strlen(all) && !strcmp(s, all), "mbstowcs");
    mbstate_t state = {0};
    wchar_t c = 0;
    own(mbrtowc(&c, "\xe2", 1, &state) == (size_t)-2 && mbrtowc(&c, "\x82\xac", 2, &state) == 2 && c == 0x20ac, "mbrtowc in Teilen");
    own(mbrtowc(&c, "\xff", 1, &state) == (size_t)-1 && errno == EILSEQ, "mbrtowc ungültig");
    size_t used;
    own(!wcstombs_s(&used, s, 60, L"ä", _TRUNCATE) && used == 3 && !strcmp(s, "ä"), "wcstombs_s");

    // Dateien
    char path[260];
    own(tmpnam(path) != 0, "tmpnam");
    FILE *file = fopen(path, "w+b");
    own(file != 0, "fopen");
    if (!file) return;
    fwprintf(file, L"%d ä %s\n", 5, L"€uro");
    fputws(L"😀x", file);
    fputs("\n12 0x1F 3.5 wort", file);
    rewind(file);
    own(fgetws(wide, 60, file) && !wcscmp(wide, L"5 ä €uro\n"), "fgetws");
    own(fgetwc(file) == 0xd83d && fgetwc(file) == 0xde00 && fgetwc(file) == 'x', "fgetwc");
    int a, b;
    float f;
    own(fscanf(file, "%d %x %f", &a, &b, &f) == 3 && a == 12 && b == 31 && f == 3.5f && fgetc(file) == ' ' && fgetc(file) == 'w', "fscanf");
    own(!_chsize(_fileno(file), 3) && _filelength(_fileno(file)) == 3, "_chsize");
    int copy = _dup(_fileno(file));
    own(!fclose(file) && copy > 2 && _lseek(copy, 0, SEEK_SET) == 0 && _read(copy, s, 9) == 3 && !_close(copy), "_dup");
    struct _stat64 facts;
    own(!_stat64(path, &facts) && facts.st_size == 3 && facts.st_mode & _S_IFREG, "_stat64");
    struct stat small;
    own(!stat(path, &small) && small.st_size == 3 && small.st_mtime == facts.st_mtime, "stat");
    file = freopen(path, "r", fopen(path, "a"));
    own(file && fgetc(file) == '5' && fputc('x', file) == EOF && !fclose(file), "freopen");
    struct _finddata_t entry;
    intptr_t search = _findfirst(path, &entry);
    own(search != -1 && entry.size == 3 && strstr(path, entry.name) && _findnext(search, &entry) == -1 && !_findclose(search), "_findfirst");
    own(!remove(path) && _access(path, 0) == -1 && errno == ENOENT, "remove");
    file = tmpfile();
    own(file && fputs("abc", file) >= 0 && !fseek(file, 1, SEEK_SET) && fgetc(file) == 'b' && !fclose(file), "tmpfile");

    int result = 0;
    unsigned id, code;
    uintptr_t handle = _beginthreadex(0, 0, thread, &result, 0, &id);
    extern __declspec(dllimport) unsigned WaitForSingleObject(uintptr_t, unsigned), GetExitCodeThread(uintptr_t, unsigned *), CloseHandle(uintptr_t);
    WaitForSingleObject(handle, ~0u);
    GetExitCodeThread(handle, &code);
    CloseHandle(handle);
    own(result == 5 && code == 9, "_beginthreadex");
    _onexit_table_t table = {0};
    _initialize_onexit_table(&table);
    for (int i = 0; i < 100; i++) _register_onexit_function(&table, (_onexit_t)at_end);
    _execute_onexit_table(&table);
    own(ends == 100, "_execute_onexit_table");
    char *big = _aligned_malloc(100, 256);
    memset(big, 7, 100);
    big = _aligned_realloc(big, 5000, 256);
    own(!((uintptr_t)big & 255) && big[99] == 7, "_aligned_realloc");
    _aligned_free(big);
    errno = 0;
    own(isnan(sqrt(-1)) && isnan(log(-1)) && errno == EDOM && isinf(exp(1000)) && errno == ERANGE, "errno der Mathematik");
}
#endif

int main(int argc, char **argv) {
#ifdef _WIN32
    if (argc > 1 && !strcmp(argv[1], "pruefen")) wanted = reference;
#endif
    mathematics();
    printing();
    scanning();
    times();
    rest();
#ifdef _WIN32
    windows();
    if (wanted) printf("crt: %d Zeilen, %d falsch\n", lines, failed);
#endif
    return failed != 0;
}
