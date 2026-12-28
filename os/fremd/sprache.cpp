// SPDX-License-Identifier: GPL-2.0-or-later
// Prüft, was der Compiler von Microsoft selbst von der Laufzeit braucht: C++-Ausnahmen mit Objekten, die mitzählen, `__try` mit
// allen Wegen hinaus, `setjmp`, Typen zur Laufzeit und die Rechenhilfen. Mit 32 Bit ist das alles anders gebaut als mit 64 Bit.
// Vergleicht mit Windows, Aufbau und Aufruf wie bei cpp.cpp.
#include <windows.h>
#include <float.h>
#include <math.h>
#include <process.h>
#include <setjmp.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <exception>
#include <initializer_list>
#include <new>
#include <typeinfo>

extern "C" int __cdecl __uncaught_exceptions();
static char result[200000];
static size_t length;
static const char* part;
static int number_, show_now;
static char trace[4000];

static void out(const char* format, ...) {
    char text[4096];
    va_list values;
    va_start(values, format);
    vsnprintf(text, sizeof text, format, values);
    va_end(values);
    int used = snprintf(result + length, sizeof result - length, "%s %d: %s\n", part, ++number_, text);
    if (show_now) fputs(result + length, stdout), fflush(stdout);
    length += used;
}
static void start(const char* name) { part = name; number_ = 0; }
static void add(const char* format, ...) {
    va_list values;
    va_start(values, format);
    size_t used = strlen(trace);
    vsnprintf(trace + used, sizeof trace - used, format, values);
    va_end(values);
}
static void tell(const char* name) { out("%s: %s", name, trace); trace[0] = 0; }
#define NOINLINE __declspec(noinline)
#define RUN(work) { work(); tell(#work); }

// Jedes Objekt hat eine Nummer. So fällt auf, wenn eines doppelt oder gar nicht verschwindet.
struct Item {
    static int alive;
    char name;
    Item(char name) : name(name) { alive++; add("%c", name); }
    Item(const Item& from) : name(from.name) { alive++; add("(%c+)", name); }
    ~Item() { alive--; add("~%c", name); name = '#'; }
};
int Item::alive;
struct Large : Item { double numbers[40]; Large() : Item('L') { for (double& n : numbers) n = 1.5; } };
struct Base { virtual ~Base() {} virtual int kind() { return 1; } int base = 11; };
struct Second { virtual ~Second() {} int second = 22; };
struct Both : Base, Second { int kind() override { return 2; } int both = 33; };
struct Left : virtual Base { int left = 44; };
struct Right : virtual Base { int right = 55; };
struct Four : Left, Right { int kind() override { return 4; } int four = 66; };
struct Hidden : private Base { int kind() override { return 5; } };

template <class T> NOINLINE void raise(T value) { Item r('r'); throw value; }

// ---- C++-Ausnahmen

NOINLINE void copies() {
    try { throw Item('a'); } catch (Item i) { add("[%c]", i.name); }
    try { throw Item('b'); } catch (Item& i) { add("[%c]", i.name); }
    try { throw Item('c'); } catch (...) { add("[?]"); }
    try { raise(Item('d')); } catch (const Item& i) { add("[%c]", i.name); }
    try { throw Large(); } catch (Large l) { add("[%g]", l.numbers[39]); }
    try { throw new Item('e'); } catch (Item* i) { add("[%c]", i->name); delete i; }
}
NOINLINE void again() { throw; }
NOINLINE void again_inside() {
    try { throw Item('a'); } catch (Item& outer) {
        try { again(); } catch (Item& inner) { add("[%c%d]", inner.name, &inner == &outer); }
        add("[%c]", outer.name);
        try { throw; } catch (Item& inner) { add("[%c]", inner.name); }
        add("[%c]", outer.name);
    }
}
NOINLINE void again_twice() {
    try {
        try { throw Item('a'); } catch (Item& i) { i.name = 'b'; throw; }
    } catch (Item& i) {
        try { try { throw; } catch (Item& j) { j.name = 'c'; throw; } } catch (Item k) { add("[%c%c]", i.name, k.name); }
    }
}
NOINLINE void replaced() {
    try {
        Item before('1');
        try { Item inside('2'); throw Item('a'); }
        catch (Item& i) { Item handler('3'); throw Item('b'); }
    } catch (Item& i) { add("[%c]", i.name); }
}
NOINLINE void three_levels() {
    try { try { try { throw 1; } catch (int n) { Item a('a'); throw n + 1L; } }
        catch (long n) { Item b('b'); throw n + 1.0; } }
    catch (double n) { add("[%g]", n); }
}
NOINLINE void try_in_catch() {
    try { throw Item('a'); } catch (Item& a) {
        Item x('x');
        try { Item y('y'); throw Item('b'); } catch (Item& b) {
            try { throw Item('c'); } catch (Item& c) { add("[%c%c%c]", a.name, b.name, c.name); }
            try { throw 5; } catch (int n) { add("[%d]", n); }
        }
        try { throw 6; } catch (const char*) { add("!"); } catch (int n) { add("[%d]", n); }
        add("[%c]", a.name);
    }
}
NOINLINE void past_inner_try() {
    try { throw Item('a'); } catch (Item&) {
        try { Item b('b'); try { throw 7; } catch (const char*) { add("!"); } } catch (long) { add("!"); } catch (int n) { add("[%d]", n); }
    }
}
NOINLINE void out_of_catch() {
    for (int i = 0; i < 4; i++) {
        Item l('l');
        try { throw Item('a' + i); } catch (Item& item) {
            Item h('h');
            if (i == 0) continue;
            if (i == 1) goto next;
            if (i == 3) return;
            add("[%c]", item.name);
        }
        next: add("-");
    }
}
NOINLINE int value_from_catch(int n) { try { if (n) throw n; return 1; } catch (int v) { Item a('a'); return v * 10; } }
NOINLINE void values() { add("%d %d", value_from_catch(0), value_from_catch(3)); }
NOINLINE void recursion(int depth) {
    Item d('0' + depth);
    try { if (depth) recursion(depth - 1); else throw Item('x'); }
    catch (Item& i) { add("<%d%c>", depth, i.name); if (depth < 3) throw; }
}
NOINLINE void recursive() { recursion(4); }
NOINLINE void classes() {
    try { throw Both(); } catch (Second& s) { add("%d ", s.second); }
    try { throw Both(); } catch (Base b) { add("%d %d ", b.base, b.kind()); }
    static Both both;
    try { throw &both; } catch (Second* s) { add("%d %d ", s->second, dynamic_cast<Both*>(s) == &both); }
    try { throw Four(); } catch (Base& b) { add("%d %d ", b.base, b.kind()); }
    try { throw Four(); } catch (Right r) { add("%d %d %d ", r.right, r.base, r.kind()); }
    try { throw Four(); } catch (Four f) { add("%d %d %d %d ", f.left, f.right, f.four, f.base); }
    try { throw Hidden(); } catch (Base&) { add("!"); } catch (Hidden& h) { add("%d ", h.kind()); }
    try { throw (Both*)nullptr; } catch (Second* s) { add("%d ", s == nullptr); }
    int Both::* member = &Both::both;
    try { throw member; } catch (int Both::* m) { add("%d", both.*m); }
}
struct Loud { ~Loud() { add("{%d", __uncaught_exceptions()); try { throw Item('u'); } catch (Item&) { add("%d", __uncaught_exceptions()); }
    add("%d}", __uncaught_exceptions()); } };
NOINLINE void uncaught() {
    add("%d", __uncaught_exceptions());
    try { Loud l; Loud m; throw 1; } catch (int) { add("%d", __uncaught_exceptions()); }
    try { try { throw 1; } catch (int) { add("%d", __uncaught_exceptions()); throw; } } catch (int) { add("%d", __uncaught_exceptions()); }
}
struct Parts {
    Item a, b;
    Item c[3];
    Parts(int stop) : a('A'), b('B'), c{'1', '2', '3'} { if (stop) throw 9; }
};
NOINLINE void constructors() {
    try { Parts p(1); } catch (int) { add("|"); }
    try { new Parts(1); } catch (int) { add("|"); }
    { Parts p(0); }
    try { Item list[2] = {'x', 'y'}; throw 1; } catch (int) {}
}
NOINLINE void library() {
    try { add("%s ", typeid(*(Base*)strtol("0", 0, 10)).name()); } catch (std::bad_typeid& e) { add("%s|", e.what()); }
    Base plain;
    try { add("%d", dynamic_cast<Both&>(plain).both); } catch (std::bad_cast& e) { add("%s|", e.what()); }
    try { throw std::exception("Text", 1); } catch (std::exception& e) { add("%s|", e.what()); }
    try { throw std::bad_alloc(); } catch (std::exception e) { add("%s|", e.what()); }
    try { throw std::exception(); } catch (std::exception& e) { std::exception f(e); f = e; add("%s|", f.what()); }
    try { volatile size_t huge = SIZE_MAX / 2; char* p = new char[huge]; add("%d", p[1]); } catch (std::bad_alloc& e) { add("%s", e.what()); }
}
static int __cdecl compare(const void* a, const void* b) { Item c('q'); if (*(int*)a == 3 || *(int*)b == 3) throw 3; return *(int*)a - *(int*)b; }
NOINLINE void through_library() { int list[] = {5, 3, 1}; try { qsort(list, 3, 4, compare); } catch (int n) { add("[%d]", n); } }
__declspec(align(32)) struct Wide { double d[4]; };
NOINLINE void aligned() {
    Wide w = {{1, 2, 3, 4}};
    volatile int five = 5;
    try { Item a('a'); w.d[2] += five; throw w; } catch (Wide& v) { add("%g %g %d", v.d[2], w.d[3], (int)((size_t)&w % 32)); }
    add(" %g", w.d[2]);
}
NOINLINE void many() {
    int sum = 0;
    for (int i = 0; i < 20000; i++) {
        try { try { if (i % 3 == 0) throw i; if (i % 3 == 1) throw 'c'; } catch (int n) { sum += n % 7; if (n % 2) throw; } } catch (...) { sum++; }
    }
    add("%d", sum);
}
static void exceptions() {
    start("Ausnahmen");
    RUN(copies); RUN(again_inside); RUN(again_twice); RUN(replaced); RUN(three_levels); RUN(try_in_catch); RUN(past_inner_try);
    RUN(out_of_catch); RUN(values); RUN(recursive); RUN(classes); RUN(uncaught); RUN(constructors); RUN(library);
    RUN(through_library); RUN(aligned); RUN(many);
    out("übrig %d", Item::alive);
}

// ---- __try

static int filter(const char* name, EXCEPTION_POINTERS* p, int answer) {
    add("%s%08lx:%lu:%lu ", name, p->ExceptionRecord->ExceptionCode, p->ExceptionRecord->ExceptionFlags & 0x7f, p->ExceptionRecord->NumberParameters);
    return answer;
}
static volatile int zero;
static int* volatile nowhere;
NOINLINE void reads() {
    __try { add("%d", *nowhere); } __except (filter("a", GetExceptionInformation(), 1)) { add("[%08lx]", GetExceptionCode()); }
    __try { add("%d", 5 / zero); } __except (filter("b", GetExceptionInformation(), 1)) { add("[%08lx]", GetExceptionCode()); }
    __try { *nowhere = 1; } __except (GetExceptionInformation()->ExceptionRecord->ExceptionInformation[0] == 1 ? 1 : 0) { add("[w]"); }
}
NOINLINE void order() {
    __try {
        __try {
            __try { RaiseException(0xe0000001, 0, 0, 0); add("!"); }
            __finally { add("f%d ", AbnormalTermination()); }
        } __except (filter("n", GetExceptionInformation(), 0)) { add("!"); }
    } __except (filter("j", GetExceptionInformation(), 1)) { add("h "); }
    __try { add("ok "); } __finally { add("f%d", AbnormalTermination()); }
}
NOINLINE void goes_on() {
    ULONG_PTR values[] = {1, 2, 3};
    __try { RaiseException(0xe0000002, 0, 3, values); add("weiter "); } __except (filter("c", GetExceptionInformation(), -1)) { add("!"); }
    __try {
        __try { RaiseException(0xe0000003, EXCEPTION_NONCONTINUABLE, 0, 0); add("!"); }
        __except (filter("d", GetExceptionInformation(), GetExceptionCode() == 0xe0000003 ? -1 : 0)) { add("!"); }
    } __except (filter("e", GetExceptionInformation(), 1)) { add("h"); }
}
NOINLINE int leaves(int how) {
    for (int i = 0; i < 2; i++) {
        __try {
            __try {
                if (how == 0) return 1;
                if (how == 1) break;
                if (how == 2) continue;
                if (how == 3) __leave;
                if (how == 4) goto end;
                add("n");
            } __finally { add("a%d", !!AbnormalTermination()); }
        } __finally { add("b%d", !!AbnormalTermination()); }
        add(".");
    }
end:
    return 2;
}
#pragma warning(push)
#pragma warning(disable : 4532)
NOINLINE void ways() { for (int i = 0; i < 6; i++) add("%d ", leaves(i)); }
NOINLINE void thrown_in_finally() {
    __try {
        __try { __try { RaiseException(1, 0, 0, 0); } __finally { add("a"); RaiseException(2, 0, 0, 0); } }
        __finally { add("b"); }
    } __except (filter("", GetExceptionInformation(), 1)) { add("h%lx", GetExceptionCode()); }
}
NOINLINE void thrown_in_handler() {
    __try {
        __try { RaiseException(3, 0, 0, 0); } __except (1) { add("a"); RaiseException(4, 0, 0, 0); }
    } __except (filter("", GetExceptionInformation(), 1)) { add("h%lx", GetExceptionCode()); }
}
static int nested_filter() {
    __try { RaiseException(6, 0, 0, 0); } __except (filter("i", GetExceptionInformation(), 1)) { add("k "); }
    return 1;
}
NOINLINE void thrown_in_filter() { __try { RaiseException(5, 0, 0, 0); } __except (nested_filter()) { add("h%lx", GetExceptionCode()); } }
#pragma warning(pop)
NOINLINE void deep(int n) { __try { if (n) deep(n - 1); else RaiseException(7, 0, 0, 0); } __finally { add("%d", n); } }
NOINLINE void deeply() { __try { deep(5); } __except (1) { add("h"); } }
NOINLINE void throws_item() { Item a('a'); throw Item('t'); }
NOINLINE void catches_cpp() {
    __try { __try { throws_item(); } __finally { add("f"); } }
    __except (filter("", GetExceptionInformation(), 1)) { add("h"); }
}
NOINLINE void throws_again() { try { throws_item(); } catch (Item& i) { add("[%c]", i.name); throw; } }
NOINLINE void catches_again() {
    __try { throws_again(); } __except (filter("", GetExceptionInformation(), 1)) { add("%d", Item::alive); }
    add(" %d", __uncaught_exceptions());
}
NOINLINE void hurts() { Item a('a'); try { Item b('b'); add("%d", *nowhere); } catch (...) { add("!"); } }
NOINLINE void not_cpp() { __try { hurts(); } __except (filter("", GetExceptionInformation(), 1)) { add("h"); } }
NOINLINE void finally_only() { __try { throws_item(); } __finally { add("f"); } }
NOINLINE void mixed() { try { finally_only(); } catch (Item& i) { add("[%c]", i.name); } }
NOINLINE void overflow(int n) { volatile char room[4000]; room[0] = (char)n; if (n) overflow(n + 1); add("%d", room[1]); }
NOINLINE void too_deep() {
    __try { overflow(1); } __except (GetExceptionCode() == STATUS_STACK_OVERFLOW) { add("h%d", _resetstkoflw()); }
}
static void structured() {
    start("Try");
    RUN(reads); RUN(order); RUN(goes_on); RUN(ways); RUN(thrown_in_finally); RUN(thrown_in_handler); RUN(thrown_in_filter);
    RUN(deeply); RUN(catches_cpp); RUN(catches_again); Item::alive = 0; RUN(not_cpp); Item::alive = 0; RUN(mixed); RUN(too_deep);
}

// ---- setjmp

static jmp_buf place, other;
NOINLINE void jump(int value) { longjmp(place, value); }
NOINLINE void jump_through_finally(int value) { __try { jump(value); } __finally { add("f%d", !!AbnormalTermination()); } }
NOINLINE void plain_jumps() {
    volatile int count = 0;
    int got = setjmp(place);
    add("%d ", got);
    if (count++ < 3) jump(count == 2 ? 0 : count * 5);
}
NOINLINE void jumps_through() { int got = setjmp(place); add("%d ", got); if (!got) jump_through_finally(8); }
NOINLINE void jump_out_of_try() {
    int got = setjmp(place);
    add("%d ", got);
    if (!got) { __try { __try { jump(9); } __finally { add("a"); } } __finally { add("b"); } }
}
NOINLINE void jump_inside_try() {
    __try {
        int got = setjmp(place);
        add("%d ", got);
        if (!got) { __try { jump(4); } __finally { add("a"); } }
        if (got == 4) RaiseException(8, 0, 0, 0);
    } __except (1) { add("h"); }
}
NOINLINE void jump_in_handler() {
    int got = setjmp(place);
    add("%d ", got);
    if (!got) { __try { RaiseException(9, 0, 0, 0); } __except (1) { add("h"); jump(2); } }
}
NOINLINE void jump_with_item() { Item a('a'); try { Item b('b'); jump(3); } catch (int) { add("!"); } }
NOINLINE void jump_over_items() { int got = setjmp(place); add("%d ", got); if (!got) jump_with_item(); }
NOINLINE void jump_after() {
    int got = setjmp(other);
    if (got) { add("%d ", got); return; }
    __try { RaiseException(10, 0, 0, 0); } __except (1) { add("h"); }
    longjmp(other, 6);
}
static void jumps() {
    start("Sprung");
    RUN(plain_jumps); RUN(jumps_through); RUN(jump_out_of_try); RUN(jump_inside_try); RUN(jump_in_handler); RUN(jump_over_items); Item::alive = 0; RUN(jump_after);
}

// ---- Typen

template <class T> struct Holder { T value; };
namespace room { struct Inner { virtual ~Inner() {} }; }
static void types() {
    start("Typen");
#define NAME(...) out("%s %s", typeid(__VA_ARGS__).name(), typeid(__VA_ARGS__).raw_name())
    NAME(int); NAME(unsigned char*); NAME(const wchar_t*); NAME(room::Inner); NAME(Holder<Both*>); NAME(int(*)(char, double)); NAME(long long[3]);
    NAME(int(__stdcall*)(void*)); NAME(void (Both::*)(int)); NAME(Holder<int(&)[4]>);
    Both both;
    Four four;
    Base* base = &both;
    Base* virtual_base = &four;
    Left* left = &four;
    out("%d %d %d", typeid(*base) == typeid(Both), typeid(*base) != typeid(Base), typeid(*virtual_base) == typeid(Four));
    out("%d %d", typeid(int).before(typeid(char)), typeid(char).before(typeid(int)));
    out("%d %d", dynamic_cast<Second*>(base) == &both, dynamic_cast<Left*>(base) == nullptr);
    out("%d %d %d", dynamic_cast<Right*>(left) == &four, dynamic_cast<Four*>(virtual_base) == &four, dynamic_cast<void*>((Right*)&four) == &four);
    out("%zx", typeid(Both).hash_code());
}

// ---- Rechnen. rechnen.c gibt es zweimal, für das alte Rechenwerk und für SSE.

extern "C" { typedef double (*Two)(double, double); typedef void (*Calculate)(double, double, double*); 
    void calculate_sse(double, double, double*); void calculate_x87(double, double, double*); long long whole_sse(double); long long whole_x87(double);
    float small_sse(float, float); float small_x87(float, float); }
static void arithmetic() {
    start("Rechnen");
    // Große Winkel rechnet Windows mit 32 Bit ungenau, wir nicht.
    const double values[] = {0, 1, -1, 0.5, 2.25, 10, -3.75, 1e-5, 700};
    for (double x : values) for (double y : {2.0, -0.5, 3.3}) {
        double sse[17], x87[17];
        calculate_sse(x, y, sse);
        calculate_x87(x, y, x87);
        char text[1000];
        int used = 0;
        for (int i = 0; i < 17; i++) used += snprintf(text + used, sizeof text - used, "%.12g %.12g ", sse[i], x87[i]);
        out("%g %g: %s", x, y, text);
    }
    for (double x : {0.0, 1.9, -1.9, 4e9, -4e9, 1e17, 123456789012.75}) out("%lld %lld", whole_sse(x), whole_x87(x));
    out("%.6g %.6g", small_sse(1.25f, 3.5f), small_x87(1.25f, 3.5f));
    unsigned now = 0;
    _controlfp_s(&now, 0, 0);
    out("%x", now);
    _controlfp_s(&now, _RC_DOWN, _MCW_RC);
    out("%x %a %g", now, 1.0 / (zero + 3), rint(2.7));
    _controlfp_s(&now, _RC_UP, _MCW_RC);
    out("%x %a %g", now, 1.0 / (zero + 3), rint(2.2));
    _controlfp_s(&now, _RC_NEAR, _MCW_RC);
#ifdef _M_IX86
    _controlfp_s(&now, _PC_24, _MCW_PC);
    out("%x", now);
    _controlfp_s(&now, _PC_64, _MCW_PC);
    out("%x", now);
    _controlfp_s(&now, _PC_53, _MCW_PC);
    out("%x", now);
#endif
    _clearfp();
    volatile double big = 1 / (double)zero;
    out("%x %x %x", _statusfp(), _clearfp(), _statusfp());
}

// ---- Zahlen mit 8 Byte und Strukturen zwischen Programm und Bibliothek

static unsigned __stdcall worker(void* value) { *(int*)value *= 2; return 7; }
static void __cdecl simple_worker(void* value) { SetEvent(*(HANDLE*)value); }
static void border() {
    start("Grenze");
    char text[200];
    long long big = 0x123456789abcdefLL;
    lldiv_t divided = lldiv(big, 1000007);
    out("%lld %lld %lld", divided.quot, divided.rem, llabs(-big));
    div_t parts_of = div(17, 5);
    out("%d %d", parts_of.quot, parts_of.rem);
    _i64toa_s(-big, text, 200, 10);
    out("%s %lld %llx %lld", text, _atoi64(text), _strtoui64("ffffffffffff", 0, 16), strtoll("-99999999999", 0, 10));
    out("%llx %llx", _rotl64(big, 12), _byteswap_uint64(big));
    out("%d %lld %d %g %d", 1, big, 2, 2.5, 3);
    out("%zu %Iu %tx %p", (size_t)77, (size_t)88, (ptrdiff_t)99, (void*)0x1234);
    out("%*.*f|%-*d|%c%s", 9, 3, 3.14159, 6, 42, 'x', "ende");
    int a = 0; long long b = 0; double c = 0; float d = 0; char word[20]; size_t e = 0;
    int got = sscanf_s("12 123456789012 2.5 1.25 wort 9", "%d %lld %lf %f %s %zu", &a, &b, &c, &d, word, 20, &e);
    out("%d %d %lld %g %g %s %zu", got, a, b, c, d, word, e);
    time_t when = 1700000000;
    tm parts;
    gmtime_s(&parts, &when);
    out("%d %d %d %d %d %lld", parts.tm_year, parts.tm_mon, parts.tm_mday, parts.tm_hour, parts.tm_yday, (long long)_mkgmtime(&parts));
    out("%g %d", difftime(when + 5, when), (int)sizeof(time_t));
    FILE* file = nullptr;
    fopen_s(&file, "sprache.tmp", "w+b");
    if (!file) { out("keine Datei"); return; }
    fwrite("0123456789", 1, 10, file);
    out("%d %lld", _fseeki64(file, -3, SEEK_END), _ftelli64(file));
    out("%c %ld", fgetc(file), ftell(file));
    fpos_t position;
    fgetpos(file, &position);
    out("%lld", (long long)position);
    fclose(file);
    struct _stat64 facts;
    struct _stat32 brief;
    struct _stat32i64 middle;
    int answer = _stat64("sprache.tmp", &facts);
    out("%d %lld", answer, facts.st_size);
    answer = _stat32("sprache.tmp", &brief);
    out("%d %ld %d", answer, brief.st_size, brief.st_mtime == facts.st_mtime);
    answer = _stat32i64("sprache.tmp", &middle);
    out("%d %lld %d", answer, middle.st_size, middle.st_mtime == facts.st_mtime);
    remove("sprache.tmp");
    int value = 21;
    HANDLE thread = (HANDLE)_beginthreadex(0, 0, worker, &value, 0, 0);
    DWORD code = 0;
    WaitForSingleObject(thread, INFINITE);
    GetExitCodeThread(thread, &code);
    CloseHandle(thread);
    out("%d %lu", value, code);
    HANDLE event = CreateEventW(0, 1, 0, 0);
    _beginthread(simple_worker, 0, &event);
    out("%lu", WaitForSingleObject(event, 5000));
    CloseHandle(event);
}

int main(int count, char** arguments) {
    if (count > 1 && !strcmp(arguments[1], "niemand")) throws_item();
    if (count > 1 && !strcmp(arguments[1], "beenden")) { []() noexcept { throws_item(); }(); return 1; }
    ULONG reserve = 32768; // damit nach einem Stapelüberlauf noch Platz ist
    SetThreadStackGuarantee(&reserve);
    show_now = count > 1 && !strcmp(arguments[1], "zeigen");
    exceptions(), structured(), jumps(), types(), arithmetic(), border();
    if (count < 2) {
        FILE* file = nullptr;
        fopen_s(&file, "sprache.txt", "wb");
        fwrite(result, 1, length, file);
        fclose(file);
        return 0;
    }
    if (show_now) return 0;
    HRSRC found = FindResourceW(nullptr, MAKEINTRESOURCEW(1), MAKEINTRESOURCEW(10));
    const char* should = (const char*)LockResource(LoadResource(nullptr, found));
    const char* end = should + SizeofResource(nullptr, found);
    int wrong = 0;
    for (const char* is = result; is < result + length || should < end;) {
        const char* is_end = (const char*)memchr(is, '\n', result + length - is);
        const char* should_end = (const char*)memchr(should, '\n', end - should);
        if (!is_end || !should_end) { wrong++; break; }
        if (is_end - is != should_end - should || memcmp(is, should, is_end - is))
            if (++wrong <= 40) printf("ist:  %.*s\nsoll: %.*s\n", (int)(is_end - is), is, (int)(should_end - should), should);
        is = is_end + 1, should = should_end + 1;
    }
    fprintf(stderr, "Sprache: %d falsch\n", wrong);
    return wrong ? 1 : 0;
}
