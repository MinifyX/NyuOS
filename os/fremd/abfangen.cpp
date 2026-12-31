// SPDX-License-Identifier: GPL-2.0-or-later
// Prüft, ob Fehler im Code zu C++-Ausnahmen (`_set_se_translator`) und zu Signalen (`signal`) werden. Übersetzt mit /EHa.
// Vergleicht mit Windows, Aufbau und Aufruf wie bei cpp.cpp.
#include <windows.h>
#include <eh.h>
#include <float.h>
#include <process.h>
#include <setjmp.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static char result[16384];
static int length;
static bool show;
static void out(const char* format, ...) {
    va_list list;
    va_start(list, format);
    int start = length;
    length += vsnprintf(result + length, sizeof result - length, format, list);
    va_end(list);
    if (show) fputs(result + start, stdout), fflush(stdout);
}

static volatile int zero;
static int* volatile nowhere = (int*)16;
struct Mark {
    const char* name;
    Mark(const char* name) : name(name) { out("%s", name); }
    ~Mark() { out("~%s", name); }
};
struct Fault {
    unsigned code;
    bool right;
};
// Bei 32 Bit wird es mitten in einem `catch` zweimal gefragt, das zählt hier nicht.
static bool quiet;
static void throws(unsigned code, _EXCEPTION_POINTERS* found) {
    if (!quiet) out("<%x>", code);
    throw Fault{code, found->ExceptionRecord->ExceptionCode == code && found->ContextRecord != nullptr};
}
static void returns(unsigned code, _EXCEPTION_POINTERS*) { out("(%x)", code); }
static void second(unsigned code, _EXCEPTION_POINTERS*) {
    out("[%x]", code);
    throw 7;
}
__declspec(noinline) static int divide(int value) { return value / zero; }
__declspec(noinline) static void write() { *nowhere = 1; }
__declspec(noinline) static void deep() {
    Mark mark("d");
    write();
}
__declspec(noinline) static void raises(DWORD code) { RaiseException(code, 0, 0, nullptr); }

__declspec(noinline) static void inner() {
    Mark mark("i");
    try {
        deep();
    } catch (int) {
        out("falsch");
    }
}
// Erst wer außen steht, fängt den Typ.
__declspec(noinline) static void outer() {
    try {
        Mark mark("o");
        inner();
    } catch (const Fault& fault) {
        out("[%x %d]", fault.code, fault.right);
    }
}
__declspec(noinline) static void everything() {
    try {
        Mark mark("e");
        write();
    } catch (...) {
        out("[alles]");
    }
}
static int filter(unsigned code) {
    out("{%x}", code);
    return EXCEPTION_EXECUTE_HANDLER;
}
__declspec(noinline) static void guarded(void (*work)()) {
    __try {
        work();
    } __except (filter(GetExceptionCode())) {
        out("[außen]");
    }
}
// Im `catch` geht noch einmal etwas schief.
__declspec(noinline) static void again() {
    try {
        try {
            write();
        } catch (const Fault& fault) {
            Mark mark("a");
            out("[%x]", fault.code);
            quiet = true;
            divide(1);
        }
    } catch (const Fault& fault) {
        out("[%x]", fault.code);
    }
    quiet = false;
}
__declspec(noinline) static void rethrow() {
    try {
        try {
            write();
        } catch (...) {
            throw; // mit 64 Bit noch einmal der Fehler selbst
        }
    } catch (const Fault& fault) {
        out("[%x]", fault.code);
    }
}
__declspec(noinline) static void own() {
    try {
        raises(0x1234);
    } catch (const Fault& fault) {
        out("[%x]", fault.code);
    }
}
__declspec(noinline) static void typed() {
    try {
        throw 5;
    } catch (int value) {
        out("[%d]", value);
    }
}
static void __cdecl worker(void*) {
    everything();
    _set_se_translator(second);
    try {
        write();
    } catch (int value) {
        out("[%d]", value);
    }
}
static void run(const char* name, void (*work)()) {
    out("%s: ", name);
    work();
    out("\n");
}
static void translators() {
    run("ohne", everything);
    _se_translator_function old = _set_se_translator(throws);
    out("vorher: %d\n", old == nullptr);
    run("Typ", outer);
    run("Teilen", [] { try { divide(3); } catch (const Fault& fault) { out("[%x]", fault.code); } });
    run("alles", everything);
    run("im catch", again);
    run("weiter", rethrow);
    run("eigene", own);
    run("C++", typed);
    run("Thread", [] {
        HANDLE thread = (HANDLE)_beginthread(worker, 0, nullptr);
        WaitForSingleObject(thread, 10000);
    });
    out("Tausch: %d\n", _set_se_translator(returns) == throws);
    run("kehrt zurück", [] { guarded(everything); });
    run("kehrt zweimal zurück", [] { guarded(outer); });
    out("Ende: %d\n", _set_se_translator(nullptr) == returns);
    run("danach", everything);
}

static jmp_buf back;
static int count;
static void __cdecl caught(int number) {
    auto found = (_EXCEPTION_POINTERS*)*__pxcptinfoptrs();
    out("<%d %x>", number, found ? found->ExceptionRecord->ExceptionCode : 0);
    if (found) longjmp(back, ++count);
}
static void __cdecl calculated(int number, int kind) {
    auto found = (_EXCEPTION_POINTERS*)*__pxcptinfoptrs();
    out("<%d %x %x>", number, kind, *__fpecode() == kind);
    if (found) longjmp(back, ++count);
}
// Nach `raise` liefert Windows bei SIGILL und SIGSEGV eine verschlüsselte Null statt SIG_DFL. Das zählt hier als dasselbe.
static const char* name_of(_crt_signal_t handler) {
    return handler == SIG_DFL ? "wie immer" : handler == SIG_IGN ? "nein" : handler == SIG_ERR ? "Fehler" : handler == caught ? "eigene" : handler == (_crt_signal_t)5 ? "beenden" : "wie immer";
}
static void __cdecl other(void*) { out("%s", name_of(signal(SIGSEGV, SIG_GET))); }
static void signals() {
    const int numbers[] = {SIGINT, SIGILL, SIGFPE, SIGSEGV, SIGTERM, SIGBREAK, SIGABRT, 6};
    for (int number : numbers) {
        const char* first = name_of(signal(number, caught));
        const char* now = name_of(signal(number, SIG_GET));
        out("%d: %s, %s", number, first, now);
        {
            out(", %d", raise(number));
            out(", %s", name_of(signal(number, SIG_IGN)));
            out(", %d", raise(number));
            out(", %s", name_of(signal(number, SIG_DFL)));
        }
        out("\n");
    }
    out("Unbekannte:");
    for (int number = -1; number < 26; number++) {
        bool known = false;
        for (int other : numbers) known |= other == number;
        _set_errno(0);
        if (!known && signal(number, caught) == SIG_ERR) out(" %d=%d", number, errno);
    }
    _set_errno(0);
    out("\nSIG_ACK: %s", name_of(signal(SIGTERM, SIG_ACK)));
    out(" %d, SIG_SGE: ", errno);
    out("%s\n", name_of(signal(SIGTERM, SIG_SGE)));
    signal(SIGFPE, (_crt_signal_t)calculated);
    out("Rechnen: %d\n", raise(SIGFPE));
    signal(SIGSEGV, caught);
    out("Thread: ");
    WaitForSingleObject((HANDLE)_beginthread(other, 0, nullptr), 10000);
    out(", hier: %s\n", name_of(signal(SIGSEGV, SIG_GET)));
}
// Die Laufzeit fragt erst ganz außen, um `main`. Deshalb geht es hier mit `longjmp` zurück.
static void faults() {
    if (!setjmp(back)) {
        signal(SIGSEGV, caught);
        write();
    }
    out(" %d %s\n", count, name_of(signal(SIGSEGV, SIG_GET)));
    if (!setjmp(back)) {
        signal(SIGILL, caught);
        raises(STATUS_ILLEGAL_INSTRUCTION);
    }
    out(" %d\n", count);
    if (!setjmp(back)) {
        signal(SIGFPE, (_crt_signal_t)calculated);
        raises(STATUS_FLOAT_DIVIDE_BY_ZERO);
    }
    out(" %d\n", count);
    signal(SIGFPE, SIG_IGN);
    raises(STATUS_FLOAT_OVERFLOW);
    out("übergangen\n");
    signal(SIGFPE, SIG_DFL);
}

int main(int count, char** arguments) {
    if (count > 1 && !strcmp(arguments[1], "niemand")) {
        write();
    }
    show = count > 1 && !strcmp(arguments[1], "zeigen");
    translators(), signals(), faults();
    if (count < 2) {
        FILE* file = nullptr;
        fopen_s(&file, "abfangen.txt", "wb");
        fwrite(result, 1, length, file);
        fclose(file);
        return 0;
    }
    if (show) return 0;
    HRSRC found = FindResourceW(nullptr, MAKEINTRESOURCEW(1), MAKEINTRESOURCEW(10));
    const char* should = (const char*)LockResource(LoadResource(nullptr, found));
    int size = SizeofResource(nullptr, found);
    bool same = size == length && !memcmp(result, should, size);
    if (!same) printf("ist:\n%.*s\nsoll:\n%.*s\n", length, result, size, should);
    fprintf(stderr, "Abfangen: %s\n", same ? "gleich" : "anders");
    return !same;
}
