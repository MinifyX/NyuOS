// SPDX-License-Identifier: GPL-2.0-or-later
// Prüft C++-Ausnahmen in der msvcrt mit dem Code eines fremden Compilers (Clang im Format von Microsoft).
// Übersetzen: Befehle in README.md.
typedef unsigned long long u64;
typedef unsigned int u32;
extern "C" {
__declspec(dllimport) int printf(const char *, ...);
__declspec(dllimport) const char *strstr(const char *, const char *);
__declspec(dllimport) char *GetCommandLineA();
__declspec(dllimport) int strcmp(const char *, const char *);
__declspec(dllimport) void qsort(void *, u64, u64, int (*)(const void *, const void *));
__declspec(dllimport) void exit(int);
__declspec(dllimport) void *CreateThread(void *, u64, u32 (*)(void *), void *, u32, u32 *);
__declspec(dllimport) u32 WaitForSingleObject(void *, u32);
__declspec(dllimport) int CloseHandle(void *);
int _fltused = 1;
}
class type_info {
public:
    virtual ~type_info();
    void *data;
    char name[1];
};
// Die Tabelle der Klasse käme sonst aus der Bibliothek des Compilers. Benutzt wird sie hier nicht.
extern "C" const u64 type_info_table[2] = {};
#pragma comment(linker, "/alternatename:??_7type_info@@6B@=type_info_table")
__declspec(dllimport) void terminate();
extern "C" void __std_terminate() { terminate(); }
void operator delete(void *, u64) noexcept {}

struct Trace {
    char text[200];
    int length;
    void add(char c) {
        if (length < 199) text[length++] = c;
        text[length] = 0;
    }
};
static Trace *trace;
static int failed, checked;
#define NOINLINE __declspec(noinline)

struct Mark {
    char name;
    Mark(char name) : name(name) { trace->add(name); }
    Mark(const Mark &other) : name(other.name) { trace->add('+'); }
    ~Mark() { trace->add(name - 'a' + 'A'); }
};
struct Base { int a = 1; virtual int kind() { return 1; } };
struct Other { int b = 2; virtual int other() { return 2; } };
struct Derived : Base, Other { int c = 3; int kind() override { return 3; } int other() override { return 4; } };
struct Left : virtual Base { int l = 5; };
struct Right : virtual Base { int r = 6; };
struct Diamond : Left, Right { int d = 7; int kind() override { return 8; } };
struct Private : private Base { };
struct Counted {
    static int alive;
    int value;
    Counted(int value) : value(value) { alive++; }
    Counted(const Counted &other) : value(other.value) { alive++; }
    ~Counted() { alive--; }
};
int Counted::alive;

template <class T> NOINLINE void raise(const T &value) { Mark m('r'); throw value; }
NOINLINE void deep(int depth, int value) {
    Mark m('d');
    if (depth) deep(depth - 1, value); else raise(value);
    trace->add('!');
}

NOINLINE void simple() {
    Mark a('a');
    try { Mark b('b'); deep(2, 42); }
    catch (const char *) { trace->add('?'); }
    catch (int value) { trace->add(value == 42 ? '1' : '?'); }
    trace->add('2');
}
NOINLINE void rethrow() {
    try {
        Mark a('a');
        try { raise(7); }
        catch (int &value) { Mark c('c'); value++; throw; }
        trace->add('?');
    } catch (int value) { trace->add('0' + value); }
}
NOINLINE void other_from_catch() {
    try {
        try { Mark a('a'); throw Mark('x'); }
        catch (Mark &) { Mark c('c'); throw 5; }
    } catch (int value) { trace->add('0' + value); }
}
NOINLINE void nested() {
    try { raise(1); }
    catch (int first) {
        Mark a('a');
        try { Mark b('b'); raise("x"); }
        catch (const char *text) { trace->add(*text); trace->add('0' + first); }
        try { raise(2); } catch (int second) { trace->add('0' + second); }
        trace->add('e');
    }
    trace->add('f');
}
// `throw;` nach einem inneren, schon beendeten `catch` meint das äußere Objekt.
NOINLINE void nested_rethrow() {
    try {
        try { raise(3); }
        catch (int) {
            try { raise('q'); } catch (char c) { trace->add(c); }
            throw;
        }
    } catch (int value) { trace->add('0' + value); }
}
NOINLINE void again() { throw; }
NOINLINE void rethrow_elsewhere() {
    try { raise('z'); }
    catch (...) {
        try { again(); } catch (char c) { trace->add(c); }
    }
}
NOINLINE void hierarchy() {
    try { throw Derived(); } catch (Other &o) { trace->add('0' + o.b); trace->add('0' + o.other()); }
    try { throw Derived(); } catch (Other o) { trace->add('0' + o.b); trace->add('0' + o.other()); }
    try { throw Derived(); } catch (Diamond &) { trace->add('?'); } catch (Base &b) { trace->add('0' + b.kind()); }
    static Derived derived;
    try { throw &derived; } catch (Other *o) { trace->add('0' + o->b); trace->add('0' + o->other()); }
    try { throw Diamond(); } catch (Base &b) { trace->add('0' + b.a); trace->add('0' + b.kind()); }
    try { throw Diamond(); } catch (Right r) { trace->add('0' + r.r); trace->add('0' + r.a); }
    try { throw Private(); } catch (Base &) { trace->add('?'); } catch (...) { trace->add('p'); }
}
NOINLINE void qualifiers() {
    static const int number = 1;
    try { throw &number; } catch (int *) { trace->add('?'); } catch (const int *) { trace->add('c'); }
    static int writable = 1;
    try { throw &writable; } catch (const int *) { trace->add('d'); }
    try { throw &writable; } catch (void *) { trace->add('v'); }
    try { throw nullptr; } catch (void *p) { trace->add(p ? '?' : 'n'); }
}
NOINLINE void loop() {
    for (int i = 0; i < 6; i++) {
        Mark a('a');
        try { if (i % 2) raise(i); trace->add('-'); continue; }
        catch (int value) { if (value == 1) continue; if (value == 3) break; trace->add('?'); }
    }
}
NOINLINE int returns() {
    Mark a('a');
    try { raise(1); } catch (int) { Mark b('b'); return 9; }
    return 0;
}
struct Member {
    Mark a, b;
    Member() try : a('a'), b((raise(4), 'b')) { trace->add('?'); } catch (int) { trace->add('m'); }
};
NOINLINE void constructor() { try { Member m; } catch (int value) { trace->add('0' + value); } }
NOINLINE void array() {
    static int count;
    struct Part { int number; Part() : number(count++) { if (number == 2) throw 1; trace->add('0' + number); }
        ~Part() { trace->add('a' + number); } };
    try { Part parts[4]; trace->add('?'); } catch (int) { trace->add('.'); }
}
static int compare(const void *, const void *) { Mark m('s'); throw 6; }
NOINLINE void through_c() {
    int list[] = {3, 1, 2};
    try { qsort(list, 3, 4, compare); } catch (int value) { trace->add('0' + value); }
}
// Ein Destruktor fängt seine eigene Ausnahme, während eine andere unterwegs ist.
struct Careful { ~Careful() { try { raise('k'); } catch (char c) { trace->add(c); } } };
NOINLINE void during_unwind() { try { Careful c; raise(2); } catch (int value) { trace->add('0' + value); } }

NOINLINE int many(int count) {
    int sum = 0;
    for (int i = 0; i < count; i++) {
        try {
            try { throw Counted(i); }
            catch (Counted &c) { if (c.value & 1) throw; sum += 1; if (c.value & 2) throw Counted(1); }
        } catch (Counted c) { sum += 2; }
    }
    return sum;
}
static u32 thread(void *result) {
    int sum = 0;
    for (int i = 0; i < 3000; i++)
        try { try { throw i; } catch (int v) { if (v & 1) throw; sum++; } } catch (int) { sum += 2; }
    *(int *)result = sum;
    return 0;
}

static void check(const char *name, const char *got, const char *wanted) {
    checked++;
    if (strcmp(got, wanted)) { failed++; printf("ausnahmen: %s: %s statt %s\n", name, got, wanted); }
}
static void number(const char *name, int got, int wanted) {
    checked++;
    if (got != wanted) { failed++; printf("ausnahmen: %s: %d statt %d\n", name, got, wanted); }
}
#define TRY(work, wanted) { Trace t; t.length = 0; t.text[0] = 0; trace = &t; work(); check(#work, t.text, wanted); }

// Aus einer `noexcept`-Funktion darf nichts entkommen, das Programm endet.
NOINLINE void never() noexcept { raise(1); }

extern "C" void start() {
    Trace first = {};
    trace = &first;
    void (*volatile call)() = never; // sonst weiß der Compiler, dass nichts herauskommt
    if (strstr(GetCommandLineA(), "beenden")) try { call(); } catch (...) { exit(1); }
    if (strstr(GetCommandLineA(), "niemand")) raise(1);
    TRY(simple, "abdddrRDDDB12A");
    TRY(rethrow, "arRcCA8");
    TRY(other_from_catch, "axAcCX5");
    TRY(nested, "rRabrRBx1rR2eAf");
    TRY(nested_rethrow, "rRrRq3");
    TRY(rethrow_elsewhere, "rRz");
    TRY(hierarchy, "24223241861p");
    TRY(qualifiers, "cdvn");
    TRY(loop, "a-AarRAa-AarRA");
    TRY([] { trace->add('0' + returns()); }, "arRbBA9");
    TRY(constructor, "arRAm4");
    TRY(array, "01ba.");
    TRY(through_c, "sS6");
    TRY(during_unwind, "rRrRk2");
    number("viele", many(4000), 8000);
    number("Objekte übrig", Counted::alive, 0);
    int results[4];
    void *threads[4];
    for (int i = 0; i < 4; i++) threads[i] = CreateThread(0, 0, thread, &results[i], 0, 0);
    for (int i = 0; i < 4; i++) { WaitForSingleObject(threads[i], ~0u); CloseHandle(threads[i]); number("Thread", results[i], 4500); }
    if (!failed) printf("ausnahmen: %d Prüfungen in Ordnung\n", checked);
    exit(failed != 0);
}
