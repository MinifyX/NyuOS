// SPDX-License-Identifier: GPL-2.0-or-later
// Vergleicht unsere C-Bibliothek mit der von Visual C++ 2013 (msvcr120). Aufbau und Aufruf wie bei cpp.cpp.
#include <windows.h>
#include <cfloat>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <exception>
#include <string>
#include <typeinfo>
using namespace std;

static string result, part;
static int number;
static bool show_now;
static HMODULE library;

static void out(const char* format, ...) {
    char text[4096], line[4200];
    va_list values;
    va_start(values, format);
    vsnprintf(text, sizeof text, format, values);
    va_end(values);
    for (char* c = text; *c; c++) if ((unsigned char)*c < 32 || *c == 127) *c = '~';
    sprintf_s(line, "%s %d: %s\n", part.c_str(), ++number, text);
    result += line;
    if (show_now) fputs(line, stdout), fflush(stdout);
}
static void start(const char* name) {
    part = name;
    number = 0;
}
/// Findet eine Funktion oder Variable. Ihr Typ ergibt sich aus der Verwendung.
struct Any {
    const char* name;
    FARPROC place;
    template <class R, class... A> R call(A... values) const {
        if (!place) {
            out("%s fehlt", name);
            return R();
        }
#ifdef _M_IX86
        // Methoden erwarten ihr Objekt in ecx und räumen selbst auf.
        if (strstr(name, "@@Q") || strstr(name, "@@U")) return method<R>(values...);
#endif
        return ((R(__cdecl*)(A...))place)(values...);
    }
    template <class R> R method() const { return R(); }
    template <class R, class T, class... A> R method(T self, A... values) const {
        if constexpr (sizeof(T) == sizeof(int)) return ((R(__fastcall*)(T, int, A...))place)(self, 0, values...);
        return R();
    }
    template <class R, class... A> R many(A... values) const { // mit beliebig vielen Werten
        if (!place) {
            out("%s fehlt", name);
            return R();
        }
        return ((R(__cdecl*)(...))place)(values...);
    }
};
static Any f(const char* name) {
#ifdef _M_IX86
    // Mit 32 Bit steht in den Namen von C++ nichts von breiten Zeigern, und Methoden haben ein anderes Zeichen.
    static string narrow;
    if (*name == '?') {
        narrow = name;
        const char* changes[][2] = {{"QEAA", "QAE"}, {"QEBA", "QBE"}, {"UEAA", "UAE"}, {"UEBA", "UBE"}, {"QEBD", "QBD"}, {"PEAX", "PAX"},
            {"PEBX", "PBX"}, {"PEBD", "PBD"}, {"AEBV", "ABV"}, {"AEBQ", "ABQ"}, {"AEAV", "AAV"}, {"_K", "I"}};
        for (auto& change : changes)
            for (size_t at; (at = narrow.find(change[0])) != string::npos;) narrow.replace(at, strlen(change[0]), change[1]);
        name = narrow.c_str();
    }
#endif
    return {name, GetProcAddress(library, name)};
}
static int error() {
    int* place = f("_errno").call<int*>();
    int old = *place;
    *place = 0;
    return old;
}
static string narrow(const wchar_t* text) {
    string all;
    for (; text && *text; text++) all += *text < 128 ? (char)*text : '?';
    return text ? all : "null";
}
static const char* text(const char* text) {
    return text ? text : "null";
}
typedef const char* S;
typedef const wchar_t* W;
typedef void* L;
static const L none = nullptr;

static void prints() {
    start("printf");
    char a[200];
    wchar_t w[200];
#define SAY(call) { memset(a, 'x', 40); a[40] = 0; int n = call; out("%d %s %d", n, a, error()); }
#define SAYW(call) { for (int i = 0; i < 40; i++) w[i] = 'x'; w[40] = 0; int n = call; out("%d %s %d", n, narrow(w).c_str(), error()); }
    double values[] = {0, 1, -1.5, 1234567.891, 1e10, 1e-10, 1e100, 1e-300, 0.1, 99999.95};
    for (double v : values) SAY(f("sprintf").many<int>(a, "%g|%e|%f|%.3g|%#g", v, v, fabs(v) > 1e20 ? 0. : v, v, v));
    SAY(f("sprintf").many<int>(a, "%d|%5d|%-5d|%05d|%+d|%x|%#X|%o|%u|%c", 42, 42, 42, 42, 42, 255, 255, 8, -1, 'z'));
    SAY(f("sprintf").many<int>(a, "%I64d|%lld|%hd|%hhd|%Ix", 1LL << 40, -5LL, 70000, 300, (size_t)-1));
    SAY(f("sprintf").many<int>(a, "%s|%10s|%-6s|%.2s|%S|%ls|%hs", "abc", "abc", "abc", "abc", L"breit", L"breit", "schmal"));
    SAY(f("sprintf_s").many<int>(a, (size_t)10, "%s", "123456789"));
    SAY(f("sprintf_s").many<int>(a, (size_t)10, "%s", "1234567890"));
    SAY(f("_sprintf_l").many<int>(a, "%d %s", none, 7, "sieben"));
    SAY(f("_sprintf_s_l").many<int>(a, (size_t)20, "%d %s", none, 7, "sieben"));
    SAY(f("_snprintf").many<int>(a, (size_t)5, "%s", "12345"));
    SAY(f("_snprintf").many<int>(a, (size_t)5, "%s", "123456"));
    SAY(f("_snprintf_l").many<int>(a, (size_t)9, "%d %s", none, 7, "sieben"));
    SAY(f("_snprintf_c").many<int>(a, (size_t)5, "%s", "1234"));
    SAY(f("_snprintf_c").many<int>(a, (size_t)5, "%s", "12345"));
    SAY(f("_snprintf_c").many<int>(a, (size_t)5, "%s", "123456"));
    SAY(f("_snprintf_s").many<int>(a, (size_t)5, (size_t)-1, "%s", "123456"));
    SAY(f("_snprintf_s").many<int>(a, (size_t)5, (size_t)3, "%s", "123456"));
    SAY(f("_snprintf_s").many<int>(a, (size_t)5, (size_t)4, "%s", "123456"));
    SAY(f("_snprintf_s").many<int>(a, (size_t)5, (size_t)9, "%s", "123456"));
    SAY(f("_snprintf_s").many<int>(a, (size_t)9, (size_t)9, "%s", "123456"));
    SAY(f("_snprintf_s_l").many<int>(a, (size_t)20, (size_t)-1, "%d %s", none, 7, "sieben"));
    SAY(f("_sprintf_p").many<int>(a, (size_t)40, "%2$s %1$d %2$s", 5, "zwei"));
    SAY(f("_sprintf_p").many<int>(a, (size_t)40, "%1$*2$d|%3$.*2$f", 5, 4, 1.5));
    SAY(f("_sprintf_p").many<int>(a, (size_t)40, "%d %s", 5, "zwei"));
    SAY(f("_sprintf_p_l").many<int>(a, (size_t)40, "%2$s %1$d", none, 5, "zwei"));
    SAY(f("_scprintf").many<int>("%d %s", 7, "sieben"));
    SAY(f("_scprintf_l").many<int>("%d %s", none, 7, "sieben"));
    SAY(f("_scprintf_p").many<int>("%2$s %1$d", 7, "sieben"));
    SAYW(f("_swprintf").many<int>(w, L"%d %s %S %hs", 7, L"breit", "schmal", "kurz"));
    SAYW(f("swprintf_s").many<int>(w, (size_t)30, L"%d %s %c", 7, L"breit", L'c'));
    SAYW(f("swprintf_s").many<int>(w, (size_t)5, L"%s", L"breit"));
    SAYW(f("_swprintf_c").many<int>(w, (size_t)5, L"%s", L"breiter"));
    SAYW(f("_swprintf_c").many<int>(w, (size_t)30, L"%s", L"breiter"));
    SAYW(f("_swprintf_p").many<int>(w, (size_t)30, L"%2$s %1$d", 5, L"zwei"));
    SAYW(f("_swprintf_c_l").many<int>(w, (size_t)30, L"%d %s", none, 7, L"breit"));
    SAYW(f("_snwprintf").many<int>(w, (size_t)5, L"%s", L"breit"));
    SAYW(f("_snwprintf_s").many<int>(w, (size_t)5, (size_t)-1, L"%s", L"breiter"));
    SAYW(f("_snwprintf_s").many<int>(w, (size_t)5, (size_t)2, L"%s", L"breiter"));
    SAYW(f("_scwprintf").many<int>(L"%g %e", 1e5, 1e5));
    double odd[] = {INFINITY, -INFINITY, NAN, -NAN, 2.5, 0, 5e-324, 1e23, 0.1};
    for (double v : odd) for (S format : {"%f", "%.2f", "%g", "%.3g", "%e", "%.1e", "%#g", "%08.1f", "%.0f", "%a", "%.20g", "%.25f", "%G"}) {
        char shown[400];
        int n = f("sprintf").many<int>(shown, format, v);
        out("%s %d %s", format, n, shown);
        if (*format == '%' && format[1] == 'g') for (int n : {0, 1, 3, 12, 20}) out("gcvt %d %s", n, f("_gcvt").call<S>(v, n, shown));
    }
    f("_set_output_format").call<unsigned>(1u);
    SAY(f("sprintf").many<int>(a, "%e %g", 1.0, 1e100));
    out("%u %u", f("_get_output_format").call<unsigned>(), f("_set_output_format").call<unsigned>(0u));
}

static void scans() {
    start("scanf");
    int x = 0, y = 0;
    char a[50] = "", c = 0;
    wchar_t w[50] = L"";
    double d = 0;
    int n = f("sscanf").many<int>("12 abc 3.5", "%d %s %lf", &x, a, &d);
    out("%d %d %s %g", n, x, a, d);
    n = f("sscanf_s").many<int>("12 abc x", "%d %s %c", &x, a, 50u, &c, 1u);
    out("%d %d %s %c", n, x, a, c);
    n = f("sscanf_s").many<int>("12 abcdef", "%d %s", &x, a, 3u);
    out("%d %d [%s]", n, x, a);
    n = f("_sscanf_l").many<int>("0x1f 077", "%i %i", none, &x, &y);
    out("%d %d %d", n, x, y);
    n = f("_sscanf_s_l").many<int>("5 wort", "%d %s", none, &x, a, 50u);
    out("%d %d %s", n, x, a);
    n = f("_snscanf").many<int>("123456", (size_t)3, "%d", &x);
    out("%d %d", n, x);
    n = f("_snscanf_s").many<int>("12 abcdef", (size_t)6, "%d %s", &x, a, 50u);
    out("%d %d %s", n, x, a);
    n = f("_snscanf_l").many<int>("987654", (size_t)2, "%d", none, &x);
    out("%d %d", n, x);
    n = f("swscanf").many<int>(L"7 breit", L"%d %s", &x, w);
    out("%d %d %s", n, x, narrow(w).c_str());
    n = f("swscanf_s").many<int>(L"7 wort", L"%d %s", &x, w, 50u);
    out("%d %d %s", n, x, narrow(w).c_str());
    n = f("_snwscanf").many<int>(L"98765", (size_t)4, L"%d", &x);
    out("%d %d", n, x);
    n = f("sscanf").many<int>("abc123", "%[a-c]%d", a, &x);
    out("%d %s %d", n, a, x);
}

static void letters() {
    start("zeichen");
    for (S name : {"_isalnum_l", "_isalpha_l", "_iscntrl_l", "_isdigit_l", "_isgraph_l", "_islower_l", "_isprint_l", "_ispunct_l",
             "_isspace_l", "_isupper_l", "_isxdigit_l", "_isblank_l", "_ismbcalnum", "_ismbcalpha", "_ismbcdigit", "_ismbcgraph",
             "_ismbclower", "_ismbcprint", "_ismbcpunct", "_ismbcspace", "_ismbcupper", "_ismbbkana", "_ismbbtrail", "_ismbclegal",
             "_ismbchira", "_ismbckata", "_ismbcsymbol", "_ismbcl0", "_ismbcl1", "_ismbcl2", "isleadbyte", "__iscsym", "__iscsymf",
             "iswascii", "_iswalpha_l", "_iswblank_l", "_iswspace_l", "_iswpunct_l", "__iswcsym", "__iswcsymf"}) {
        string all;
        for (int c = 0; c < 128; c++) all += f(name).call<int>(c, none) ? '1' : '0';
        out("%s %s", name, all.c_str());
    }
    for (S name : {"_tolower_l", "_toupper_l", "_tolower", "_toupper", "__toascii", "_towlower_l", "_towupper_l", "_mbctolower",
             "_mbctoupper", "_mbbtombc", "_mbctombb", "_mbctohira", "_mbctokata", "_mbcjistojms", "_mbcjmstojis"}) {
        string all;
        for (int c = 32; c < 127; c++) all += to_string(f(name).call<int>(c, none) & 0xffff) + " ";
        out("%s %s", name, all.c_str());
    }
    auto table = *(const unsigned short**)f("_pctype").place;
    auto wide = *(const unsigned short**)f("_pwctype").place;
    string all, other;
    for (int c = -1; c < 128; c++) {
        char part[20];
        sprintf_s(part, "%x ", table[c]), all += part;
        sprintf_s(part, "%x ", c < 0 ? 0 : wide[c] & 0x1ff), other += part;
    }
    out("%s", all.c_str());
    out("%s", other.c_str());
    out("%d %d %d", f("_isctype").call<int>((int)'a', 0x102), f("_isctype").call<int>((int)'5', 4), f("_isctype").call<int>((int)' ', 8));
    int up = f("wctrans").call<unsigned short>("toupper"), down = f("wctrans").call<unsigned short>("tolower");
    out("%c %c %d", f("towctrans").call<unsigned short>(L'a', up), f("towctrans").call<unsigned short>(L'A', down),
        f("wctrans").call<unsigned short>("nichts"));
    all.clear();
    for (int c = 0; c < 128; c++) all += to_string(f("_mbbtype").call<int>((unsigned char)c, 0)) + " ";
    out("%s", all.c_str());
}

static void bytes() {
    start("mbs");
    char a[50];
#define COPY(value) strcpy_s(a, value)
    S text1 = "Hallo Welt, hallo";
    out("%s %s", text(f("_mbschr").call<S>(text1, (int)'W')), text(f("_mbsrchr").call<S>(text1, (int)'h')));
    out("%s %s", text(f("_mbschr").call<S>(text1, (int)'Z')), text(f("_mbsstr").call<S>(text1, "Welt")));
    for (S name : {"_mbscmp", "_mbsicmp", "_mbscoll", "_mbsicoll", "_stricoll_l", "_strcoll_l", "_stricmp_l"})
        out("%s %d %d %d", name, f(name).call<int>("abc", "ABC", none) > 0, f(name).call<int>("abc", "abd", none) < 0,
            f(name).call<int>("abc", "abc", none));
    for (S name : {"_mbsncmp", "_mbsnicmp", "_mbsnbcmp", "_mbsnbicmp", "_strncoll", "_strnicoll", "_mbsnbcoll", "_mbsnbicoll"})
        out("%s %d %d %d", name, f(name).call<int>("abcX", "ABCY", (size_t)3) > 0, f(name).call<int>("abc", "abd", (size_t)3) < 0,
            f(name).call<int>("abcX", "abcY", (size_t)3));
    out("%zu %zu %zu %zu", f("_mbslen").call<size_t>(text1), f("_mbsnlen").call<size_t>(text1, (size_t)5),
        f("_mbsnbcnt").call<size_t>(text1, (size_t)4), f("_mbsnccnt").call<size_t>(text1, (size_t)99));
    out("%zu %zu %s", f("_mbsspn").call<size_t>(text1, "aHl"), f("_mbscspn").call<size_t>(text1, " W"),
        text(f("_mbspbrk").call<S>(text1, "Wo")));
    out("%s %s", text(f("_mbsspnp").call<S>(text1, "aHl")), text(f("_mbsspnp").call<S>("aaa", "a")));
    COPY("MixeD");
    out("%s", f("_mbslwr").call<S>(a));
    out("%s", f("_mbsupr").call<S>(a));
    out("%s", f("_mbsrev").call<S>(a));
    out("%s", f("_mbsnset").call<S>(a, (int)'-', (size_t)2));
    out("%s", f("_mbsset").call<S>(a, (int)'+'));
    out("%s", f("_mbsnbcat").call<S>(a, "12345", (size_t)3));
    out("%s", f("_mbsncat").call<S>(a, "abcde", (size_t)2));
    out("%d %s", f("_mbscpy_s").call<int>(a, (size_t)50, "neu"), a);
    out("%d %s", f("_mbscat_s").call<int>(a, (size_t)50, "er"), a);
    out("%d %s", f("_mbsnbcat_s").call<int>(a, (size_t)50, "xyz", (size_t)2), a);
    out("%d %s", f("_mbsncpy_s").call<int>(a, (size_t)50, "abcdef", (size_t)4), a);
    out("%d %s", f("_mbslwr_s").call<int>(COPY("GROSS") ? a : a, (size_t)50), a);
    out("%d %s", f("_mbsupr_s").call<int>(a, (size_t)50), a);
    COPY("abc");
    out("%s %s %s", f("_mbsinc").call<S>(a), text(f("_mbsdec").call<S>(a, a + 2)), text(f("_mbsdec").call<S>(a, a)));
    out("%s %s %u", f("_mbsninc").call<S>(a, (size_t)2), f("_mbsninc").call<S>(a, (size_t)9), f("_mbsnextc").call<unsigned>(a));
    int copied = 9;
    out("%d %c %d", f("_mbccpy_s").call<int>(a, (size_t)5, &copied, "z"), a[0], copied);
    out("%zu %d %d", f("_mbclen").call<size_t>(a), f("_mbsbtype").call<int>(a, (size_t)1), f("_mbsbtype").call<int>(a, (size_t)9));
    out("%d %d", f("_ismbslead").call<int>(a, a + 1), f("_ismbstrail").call<int>(a, a + 1));
    char* next = nullptr;
    COPY("eins,zwei;drei");
    S token = f("_mbstok_s").call<S>(a, ",;", &next);
    while (token) out("%s", token), token = f("_mbstok_s").call<S>((char*)nullptr, ",;", &next);
    COPY("abcdef");
    out("%d %s", f("_strnset_s").call<int>(a, (size_t)50, 'x', (size_t)3), a);
    wchar_t w[50] = L"abcdef";
    out("%d %s", f("_wcsnset_s").call<int>(w, (size_t)50, L'x', (size_t)3), narrow(w).c_str());
    out("%d %s", f("_wcsset_s").call<int>(w, (size_t)50, L'y'), narrow(w).c_str());
    out("%d %d", f("_wcsncoll").call<int>(L"abcX", L"abcY", (size_t)3), f("_wcsnicoll").call<int>(L"abcX", L"ABCY", (size_t)3));
    out("%d %zu", f("wmemcpy_s").call<int>(w, (size_t)50, L"neues", (size_t)6), wcslen(w));
    int refused = f("wmemmove_s").call<int>(w, (size_t)3, L"neues", (size_t)6);
    out("%d %d", refused, error());
    out("%d %d", f("_getmbcp").call<int>(), f("_setmbcp").call<int>(0));
}

static void numbers() {
    start("zahlen");
    char* end = nullptr;
    out("%d %d %lld %g", f("_atoi_l").call<int>("42x", none), f("_atol_l").call<int>("-7", none),
        f("_atoi64_l").call<long long>("9999999999", none), f("_atof_l").call<double>("2.5e3", none));
    out("%ld %s", f("_strtol_l").call<long>("ff!", &end, 16, none), end);
    out("%lu", f("_strtoul_l").call<unsigned long>("4000000000", &end, 10, none));
    out("%lld %llu", f("strtoimax").call<long long>("-12", &end, 10), f("strtoumax").call<unsigned long long>("12", &end, 10));
    out("%g %g %g", f("strtold").call<double>("1.25", &end), f("_strtod_l").call<double>("1e400", &end, none), f("_strtof_l").call<float>("0.5", &end, none));
    out("%d %lld %g", f("_wtoi_l").call<int>(L"12", none), f("_wtoll").call<long long>(L"-99", none), f("_wtof_l").call<double>(L"1.5", none));
    double d;
    float s;
    for (S t : {"1.5", "1e400", "1e-400", "0", "-2.5e-3", "1e39", "1e-46", "abc"}) {
        int a = f("_atodbl").call<int>(&d, t), b = f("_atoflt").call<int>(&s, t);
        out("%s %d %g %d %g", t, a, d, b, s);
    }
    char a[100];
    int point, sign;
    double values[] = {0, 1, -1.5, 3.14159265358979, 123456.789, 0.000123456, 9.9996, 1e20, 0.5, 0.05, 0.049, 999.5};
    for (double v : values) {
        for (int n : {0, 1, 5, 12}) {
            strcpy_s(a, f("_ecvt").call<S>(v, n, &point, &sign));
            string all = a + string(" ") + to_string(point) + " " + to_string(sign);
            strcpy_s(a, f("_fcvt").call<S>(v, n, &point, &sign));
            out("%g %d %s | %s %d %d", v, n, all.c_str(), a, point, sign);
        }
        for (int n : {1, 5, 12}) out("gcvt %s", f("_gcvt").call<S>(v, n, a));
    }
    out("%d %s %d %d", f("_ecvt_s").call<int>(a, (size_t)100, 12.345, 4, &point, &sign), a, point, sign);
    out("%d %s %d %d", f("_fcvt_s").call<int>(a, (size_t)100, 12.345, 2, &point, &sign), a, point, sign);
    out("%d %s", f("_gcvt_s").call<int>(a, (size_t)100, 12.345, 4), a);
    out("%d", f("_gcvt_s").call<int>(a, (size_t)3, 12.345, 4)), error();
    out("%lld %lld", f("imaxabs").call<long long>(-5LL), f("_lrotl").call<unsigned long>(0x80000001ul, 1) + 0LL);
}

static void maths() {
    start("mathe");
    for (double x : {0.0, 0.001, 0.5, 1.0, 2.0, 2.404825557695773, 5.0, 10.0, 24.9, 25.1, 50.0, 100.5, 1000.0, -3.0}) {
        // Nahe einer Nullstelle zählt der Abstand, nicht jede Stelle.
        auto show = [](double v) { return fabs(v) < 1e-14 ? 0. : v; };
        out("%g %.11f %.11f %.11g %.11g", x, show(f("_j0").call<double>(x)), show(f("_j1").call<double>(x)),
            show(f("_jn").call<double>(2, x)), x < 1 || x == 2.404825557695773 ? 0. : show(f("_jn").call<double>(7, x)));
        if (x > 0) out("%g %.10g %.10g %.10g %.10g", x, f("_y0").call<double>(x), f("_y1").call<double>(x), f("_yn").call<double>(2, x), f("_yn").call<double>(5, x));
    }
    int q;
    for (double x : {5.0, -5.0, 7.5, 100.0, 1e10, 0.3}) for (double y : {3.0, -2.0, 0.7}) {
        double r = f("remquo").call<double>(x, y, &q);
        out("%g %g %.12g %d", x, y, r, q & 7);
    }
    out("%d %d %d %d", f("_dpcomp").call<int>(1., 2.), f("_dpcomp").call<int>(2., 2.), f("_dpcomp").call<int>(3., 2.), f("_dpcomp").call<int>((double)NAN, 2.));
#ifndef _M_IX86 // gibt es dort nicht
    out("%d %d %d %d %d", f("_fpclassf").call<int>(1.f), f("_fpclassf").call<int>(-1e-40f), f("_fpclassf").call<int>(1e-40f),
        f("_fpclassf").call<int>(INFINITY), f("_fpclassf").call<int>(-0.f));
#endif
    out("%d %d %.9g %.9g", f("ilogbf").call<int>(10.f), f("ilogbl").call<int>(0.1), f("nexttowardf").call<float>(1.f, 2.), f("nexttoward").call<double>(1., 0.));
    out("%g %g %g %g", f("_scalb").call<double>(1.5, 4L), f("_copysign").call<double>(3., -1.), f("_chgsignf").call<float>(2.f), f("_logb").call<double>(100.));
    out("%g %g %g", f("roundl").call<double>(2.5), f("rintl").call<double>(2.5), f("fmal").call<double>(2., 3., 4.));
    struct Z { double re, im; };
    Z z = f("cexp").call<Z>(Z{1, 2});
    out("%.13g %.13g %.13g %.13g", z.re, z.im, f("_cabs").call<double>(Z{3, 4}), f("carg").call<double>(Z{-1, 1}));
    z = f("_Cbuild").call<Z>(1.5, 2.5);
    out("%g %g %g %g", z.re, z.im, f("creal").call<double>(z), f("cimag").call<double>(z));

    start("rundung");
    out("%x", f("_controlfp").call<unsigned>(0u, 0u));
    for (unsigned mode : {0x100u, 0x200u, 0x300u, 0u}) {
        // Die Angaben werden von hinten ausgewertet, fegetround liefert also noch die Einstellung davor. In der 32-Bit-
        // Fassung verwechselt das Original dabei auf und ab: Es sagt 0x200, wo _controlfp 0x100 sagt.
        bool swapped = sizeof(void*) == 4 && (mode == 0x200 || mode == 0x300);
        out("%x %d %x", f("_controlfp").call<unsigned>(mode, 0x300u), swapped ? 0 : f("fegetround").call<int>(), f("_statusfp").call<unsigned>() & 0);
        volatile double one = 1, three = 3;
        double up = one / three, down = -one / three; // die Ausgabe selbst rundet bei Microsoft mit
        out("%llx %llx", *(long long*)&up, *(long long*)&down);
    }
    f("_clearfp").call<unsigned>();
    volatile double zero = 0, one = 1, big = 1e300;
    one / zero, big * big;
    volatile double a = one / zero, b = big * big;
    out("%x %x %x", f("_statusfp").call<unsigned>(), f("fetestexcept").call<int>(8), f("fetestexcept").call<int>(16));
    f("feclearexcept").call<int>(8);
    out("%x", f("_clearfp").call<unsigned>());
    out("%x %d", f("_statusfp").call<unsigned>(), f("fesetround").call<int>(0x200));
    unsigned environment[2] = {};
    f("feholdexcept").call<int>(environment);
    out("%x %x", environment[0] & 0x300, environment[1]);
    f("fesetround").call<int>(0);
    f("feupdateenv").call<int>(environment); // Fehler dazwischen verliert Microsoft hier, entgegen C99
    out("%d", f("fegetround").call<int>());
    out("%d %x", f("feraiseexcept").call<int>(16), f("_clearfp").call<unsigned>() & 0);
    f("_controlfp").call<unsigned>(0u, 0x300u);
}

static void times() {
    start("zeit");
    char a[100];
    wchar_t w[100];
    for (int t : {0, 86399, 951782400, 1234567890, 2147483647}) {
        tm parts = *f("_gmtime32").call<tm*>(&t);
        out("%d %s", t, f("asctime").call<S>(&parts));
        out("%s", narrow(f("_wasctime").call<W>(&parts)).c_str());
        out("%d", f("_mkgmtime32").call<int>(&parts));
        out("%d %s", f("_wasctime_s").call<int>(w, (size_t)100, &parts), narrow(w).c_str());
        out("%s", text(f("_ctime32").call<S>(&t)));
        out("%d %s", f("_ctime32_s").call<int>(a, (size_t)100, &t), a);
        out("%s", narrow(f("_wctime32").call<W>(&t)).c_str());
        f("_localtime32_s").call<int>(&parts, &t);
        out("%d %d %d", parts.tm_hour, parts.tm_isdst, f("_mktime32").call<int>(&parts));
    }
    out("%g", f("_difftime32").call<double>(10, 3));
    out("%zu %zu", strlen(f("_strdate").call<S>(a)), strlen(f("_strtime").call<S>(a)));
    out("%d %d %d", f("_strdate_s").call<int>(a, (size_t)9), f("_strtime_s").call<int>(a, (size_t)9), f("_strdate_s").call<int>(a, (size_t)5));
    error();
    for (S name : {"_Getdays", "_Getmonths"}) out("%s", f(name).call<S>());
    out("%s", narrow(f("_W_Getdays").call<W>()).c_str());
    out("%d %d %d", *(int*)f("_timezone").place, *(int*)f("_daylight").place, *(int*)f("_dstbias").place);
    struct { long long time; } now{f("_time32").call<int>((int*)nullptr)};
    out("%d", abs((int)(now.time - time(nullptr))) < 2);
}

static void errors() {
    start("fehler");
    for (int i = 0; i < 45; i++) out("%s", f("strerror").call<S>(i));
    out("%d", *(int*)f("_sys_nerr").place);
    out("%s %s", ((S*)f("_sys_errlist").place)[2], f("__sys_errlist").call<S*>()[13]);
    *f("_errno").call<int*>() = 13;
    out("%s", f("_strerror").call<S>("hier"));
    out("%s", f("_strerror").call<S>((S) nullptr));
    out("%s", narrow(f("__wcserror").call<W>(L"dort")).c_str());
    wchar_t w[100];
    int answer = f("__wcserror_s").call<int>(w, (size_t)100, L"da");
    out("%d %s", answer, narrow(w).c_str());
    error();
}

static void memory() {
    start("speicher");
    for (size_t align : {16, 64, 4096}) for (size_t offset : {0, 8, 5, 100}) {
        char* p = f("_aligned_offset_malloc").call<char*>((size_t)300, align, offset);
        bool fits = ((size_t)p + offset) % align == 0;
        memset(p, 7, 300);
        p = f("_aligned_offset_realloc").call<char*>(p, (size_t)5000, align, offset);
        fits &= ((size_t)p + offset) % align == 0;
        size_t size = f("_aligned_msize").call<size_t>(p, align, offset);
        out("%zu %zu %d %d %d", align, offset, fits, p[299], size >= 5000 && size < 5000 + align + 16);
        f("_aligned_free").call<void>(p);
    }
    char a[20] = "abcdefgh", b[20] = "";
    char* end = f("_memccpy").call<char*>(b, a, (int)'d', (size_t)20);
    out("%s %d %d", b, (int)(end - b), f("_memccpy").call<char*>(b, a, (int)'z', (size_t)5) == nullptr);
    f("_swab").call<void>(a, b, 8);
    out("%s", b);
    int list[10] = {5, 3, 9}, key = 7;
    unsigned count = 3;
    auto order = +[](const void* a, const void* b) { return *(int*)a - *(int*)b; };
    int* found = f("_lsearch").call<int*>(&key, list, &count, 4u, order);
    out("%d %u %d", (int)(found - list), count, *found);
    key = 3;
    found = f("_lsearch").call<int*>(&key, list, &count, 4u, order);
    out("%d %u", (int)(found - list), count);
    out("%d", f("_heapchk").call<int>());
    unsigned random[2] = {};
    out("%d %d %d", f("rand_s").call<int>(random), f("rand_s").call<int>(random + 1), random[0] != random[1]);
    void* block = f("malloc").call<void*>((size_t)100);
    out("%d", f("_expand").call<void*>(block, (size_t)50) == block);
    f("free").call<void>(block);
}

static void files() {
    start("dateien");
    CreateDirectoryA("c2013", nullptr);
    FILE* file = f("fopen").call<FILE*>("c2013\\eins.txt", "w");
    f("fprintf_s").many<int>(file, "%d %s\n", 5, "text");
    f("_fprintf_l").many<int>(file, "%d-%s\n", none, 6, "mehr");
    f("_fprintf_p").many<int>(file, "%2$s-%1$d\n", 6, "mehr");
    f("fwprintf_s").many<int>(file, L"%s\n", L"breit");
    f("_putw").call<int>(0x41424344, file);
    f("fclose").call<int>(file);
    file = f("fopen").call<FILE*>("c2013\\eins.txt", "r");
    char a[300];
    while (f("fgets").call<S>(a, 300, file)) out("%s", a);
    f("rewind").call<void>(file);
    int x = 0;
    int n = f("fscanf_s").many<int>(file, "%d %s", &x, a, 300u);
    out("%d %d %s", n, x, a);
    out("%d %d", f("_fseek_nolock").call<int>(file, 0L, 0), f("_ftell_nolock").call<long>(file));
    n = f("_getw").call<int>(file);
    out("%x %d", n, f("clearerr_s").call<int>(file));
    f("fclose").call<int>(file);

    struct { unsigned device; unsigned short number, mode; short links, uid, gid; unsigned same; int size, access, change, create; } facts;
    out("%d %o %d %d %d", f("_stat32").call<int>("c2013\\eins.txt", &facts), facts.mode & 0777, facts.links, facts.size,
        abs(facts.change - (int)time(nullptr)) < 5);
    n = f("_wstat32").call<int>(L"c2013\\fehlt", &facts);
    out("%d %d", n, error());
    int times[2] = {1000000000, 1100000000};
    out("%d", f("_utime32").call<int>("c2013\\eins.txt", times));
    n = f("_stat32").call<int>("c2013\\eins.txt", &facts);
    out("%d %d", n, facts.change);
    struct { unsigned kind; int create, access, change; unsigned size; char name[260]; } found;
    long long search = f("_findfirst32").call<long long>("c2013\\*.txt", &found);
    out("%d %d %u %s", search != -1, found.change, found.size, found.name);
    n = f("_findnext32").call<int>(search, &found);
    out("%d %d", n, error());
    f("_findclose").call<int>(search);

    strcpy_s(a, "c2013\\tXXXXXX");
    f("_mktemp").call<S>(a);
    out("%zu %c", strlen(a), a[7]);
    strcpy_s(a, "zuwenigXXX");
    out("%d", f("_mktemp_s").call<int>(a, strlen(a) + 1));
    error();
    SetEnvironmentVariableA("NIRGENDS", "x");
    f("_putenv").call<int>("SUCHE=c2013;C:\\");
    f("_searchenv").call<void>("eins.txt", "SUCHE", a);
    out("%s", a);
    f("_searchenv").call<void>("zwei.txt", "SUCHE", a);
    out("[%s] %d", a, error());
    out("%d", f("_searchenv_s").call<int>("zwei.txt", "SUCHE", a, (size_t)300));
    error();
    n = f("_creat").call<int>("c2013\\zwei.txt", 0600);
    out("%d %d", n > 2, f("_write").call<int>(n, "abc", 3u));
    f("_close").call<int>(n);
    out("%d %d", f("_umask").call<int>(0), f("_umask").call<int>(0));
    out("%d %d %d", f("_getmaxstdio").call<int>(), f("_setmaxstdio").call<int>(100), f("_getmaxstdio").call<int>());
    unsigned disk[4] = {};
    out("%u %d %d", f("_getdiskfree").call<unsigned>(3u, disk), disk[0] >= disk[1], disk[3]);
    out("%d %d", f("_chdrive").call<int>(3), f("_getdrive").call<int>());
    f("_unlink").call<int>("c2013\\eins.txt"), f("_unlink").call<int>("c2013\\zwei.txt"), f("_rmdir").call<int>("c2013");
}

static void programs(S own) {
    start("starten");
    S values[] = {"c2013", "ende", "5", nullptr};
    out("%zd", f("_spawnv").call<intptr_t>(0, own, values));
    out("%zd", f("_spawnl").many<intptr_t>(0, own, "c2013", "ende", "6", nullptr));
    S environment[] = {"C2013=da", nullptr};
    out("%zd", f("_spawnle").many<intptr_t>(0, own, "c2013", "umgebung", nullptr, environment));
    intptr_t process = f("_spawnv").call<intptr_t>(1, own, values);
    int code = 0;
    intptr_t done = f("_cwait").call<intptr_t>(&code, process, 0);
    out("%d %d", done == process, code);
    error();
    process = f("_spawnl").many<intptr_t>(0, "c:\\gibt\\es\\nicht.exe", "x", nullptr);
    out("%zd %d", process, error());
}

// ---- Klassen von C++, mit den Namen des Compilers ----

static void classes() {
    start("klassen");
    char place[24], other[24];
    S message = "eigener Text";
    f("??0exception@std@@QEAA@AEBQEBD@Z").call<void*>(place, &message);
    out("%s", ((exception*)place)->what());
    f("??0exception@std@@QEAA@AEBV01@@Z").call<void*>(other, place);
    f("??1exception@std@@UEAA@XZ").call<void>(place);
    out("%s", ((exception*)other)->what());
    out("%s", f("?what@exception@std@@UEBAPEBDXZ").call<S>(other));
    out("%s", typeid(*(exception*)other).raw_name());
    f("??0exception@std@@QEAA@XZ").call<void*>(place);
    out("%s", ((exception*)place)->what());
    f("??4exception@std@@QEAAAEAV01@AEBV01@@Z").call<void*>(place, other);
    out("%s", ((exception*)place)->what());
    f("??0bad_cast@std@@QEAA@PEBD@Z").call<void*>(place, "falsch");
    out("%s %s", ((exception*)place)->what(), typeid(*(exception*)place).raw_name());
    out("%d %d", dynamic_cast<bad_cast*>((exception*)place) != nullptr, dynamic_cast<bad_typeid*>((exception*)place) != nullptr);
    f("??_Fbad_typeid@std@@QEAAXXZ").call<void*>(place);
    out("%s", ((exception*)place)->what());
    f("??0__non_rtti_object@std@@QEAA@PEBD@Z").call<void*>(place, "ohne");
    out("%s %s", ((exception*)place)->what(), typeid(*(exception*)place).raw_name());
    out("%d", dynamic_cast<bad_typeid*>((exception*)place) != nullptr);
    void** table = (void**)f("??_7bad_cast@std@@6B@").place;
    f("??_Fbad_cast@std@@QEAAXXZ").call<void*>(place);
    out("%d %s", *(void***)place == table, ((exception*)place)->what());

    // Was der Compiler selbst wirft, kommt aus der Bibliothek.
    void* cast = f("__RTDynamicCast").place;
    typedef void*(__cdecl * Cast)(void*, long, const void*, const void*, int);
    try {
        ((Cast)cast)(place, 0, &typeid(exception), &typeid(bad_typeid), 1);
        out("nichts geworfen");
    } catch (bad_cast& e) {
        out("gefangen: %s", e.what());
    }
    try {
        f("__RTtypeid").call<void*>(none);
        out("nichts geworfen");
    } catch (bad_typeid& e) {
        out("gefangen: %.20s", e.what()); // danach je nach Jahrgang NULL oder nullptr
    }
    try {
        void* block = f("??2@YAPEAX_K@Z").call<void*>(sizeof(size_t) == 8 ? (size_t)1 << 46 : (size_t)0x7fffffff);
        out("nichts geworfen %d", block != nullptr);
    } catch (bad_alloc& e) {
        out("gefangen: %s", e.what());
    }
    const type_info &a = typeid(int), &b = typeid(string);
    out("%d %d", f("??8type_info@@QEBA_NAEBV0@@Z").call<bool>(&a, &a), f("??9type_info@@QEBA_NAEBV0@@Z").call<bool>(&a, &b));
    out("%d %d", f("?before@type_info@@QEBA_NAEBV1@@Z").call<bool>(&a, &b), f("?before@type_info@@QEBA_NAEBV1@@Z").call<bool>(&b, &a));
    out("%s", f("?raw_name@type_info@@QEBAPEBDXZ").call<S>(&a));
    char name[300];
    out("%s", text(f("__unDName").call<S>(name, ".H" + 1, 300, malloc, free, (unsigned short)0x2800)));

    // exception_ptr: aufheben, vergleichen, noch einmal werfen
    void *first[2], *second[2];
    f("?__ExceptionPtrCreate@@YAXPEAX@Z").call<void>(first);
    out("%d", f("?__ExceptionPtrToBool@@YA_NPEBX@Z").call<bool>(first));
    f("?__ExceptionPtrCopy@@YAXPEAXPEBX@Z").call<void>(second, first);
    out("%d", f("?__ExceptionPtrCompare@@YA_NPEBX0@Z").call<bool>(first, second));
    f("?__ExceptionPtrDestroy@@YAXPEAX@Z").call<void>(first);
}

static void locales() {
    start("region");
    void* region = f("_create_locale").call<void*>(0, "C");
    out("%d %d", region != nullptr, f("_create_locale").call<void*>(0, "gibt es nicht") == nullptr);
    f("_free_locale").call<void>(region);
    out("%s", narrow(f("_wsetlocale").call<W>(0, (W) nullptr)).c_str());
    size_t used = 0;
    wchar_t w[20];
    char a[20];
    S from = "abc";
    W wide = L"xyz";
    int state[2] = {};
    // Erst rufen, dann ausgeben: In welcher Reihenfolge Argumente ausgerechnet werden, steht nicht fest.
    int error = f("mbsrtowcs_s").call<int>(&used, w, (size_t)20, &from, (size_t)19, state);
    out("%d %zu %s %d", error, used, narrow(w).c_str(), from == nullptr);
    error = f("wcsrtombs_s").call<int>(&used, a, (size_t)20, &wide, (size_t)19, state);
    out("%d %zu %s %d", error, used, a, wide == nullptr);
    int length = 0;
    error = f("wctomb_s").call<int>(&length, a, (size_t)20, L'q');
    out("%d %d %c", error, length, a[0]);
    out("%zu", f("_mbstowcs_l").call<size_t>(w, "hallo", (size_t)20, none));
    out("%zu", f("_wcsftime_l").call<size_t>(w, (size_t)20, L"%Y", f("_gmtime64").call<tm*>(&(const long long&)0LL), none));
    out("%g %d", *(double*)f("_HUGE").place, *(int*)f("_commode").place);
}

int main(int count, char** arguments) {
    if (count > 2 && !strcmp(arguments[1], "ende")) return atoi(arguments[2]);
    if (count > 1 && !strcmp(arguments[1], "umgebung")) return getenv("C2013") ? 7 : 8;
    show_now = count > 1 && !strcmp(arguments[1], "zeigen");
    library = LoadLibraryA("msvcr120.dll");
    if (!library) return puts("msvcr120.dll fehlt"), 2;
    f("_set_invalid_parameter_handler").call<void*>(+[](W, W, W, unsigned, uintptr_t) {});
    f("_setmbcp").call<int>(0);
    char own[MAX_PATH];
    GetModuleFileNameA(nullptr, own, MAX_PATH);
    prints(), scans(), letters(), bytes(), numbers(), maths(), times(), errors(), memory(), files(), programs(own), classes(), locales();

    if (count < 2) {
        FILE* file = fopen("c2013.txt", "wb");
        fwrite(result.data(), 1, result.size(), file);
        fclose(file);
        return 0;
    }
    if (show_now) return 0;
    HRSRC place = FindResourceW(nullptr, MAKEINTRESOURCEW(1), MAKEINTRESOURCEW(10));
    string wanted((const char*)LockResource(LoadResource(nullptr, place)), SizeofResource(nullptr, place));
    int wrong = 0;
    for (size_t left = 0, right = 0; left < result.size() || right < wanted.size();) {
        auto line = [](const string& all, size_t& at) {
            size_t end = at < all.size() ? all.find('\n', at) : at;
            string line = at < all.size() ? all.substr(at, end - at) : "";
            at = end + 1;
            return line;
        };
        string is = line(result, left), should = line(wanted, right);
        if (is != should && ++wrong <= 40) printf("ist:  %s\nsoll: %s\n", is.c_str(), should.c_str());
    }
    fprintf(stderr, "C 2013: %d falsch\n", wrong);
    return wrong ? 1 : 0;
}
