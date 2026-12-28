// SPDX-License-Identifier: GPL-2.0-or-later
// Vergleicht unsere C++-Bibliothek mit der von Visual C++ 2013 (msvcp120) und 2012 (msvcp110). Der Compiler dazu fehlt,
// deshalb baut das Programm die Klassen von Hand nach und ruft alles über seinen Namen. Aufruf wie bei cpp.cpp.
#include <windows.h>
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <exception>
#include <stdexcept>
#include <string>
#include <typeinfo>
#include <vector>
using namespace std;

static string result, part;
static int number;
static bool show_now;
static HMODULE library;
#ifdef _M_IX86
// Die Namen im Programm sind die mit 64 Bit. Hier stehen dieselben mit 32, erzeugt mit `narrow_name` aus windows/exports.rs.
struct Pair { const char *wide, *narrow; bool method; };
static const Pair pairs[] = {
#include "cpp2013_32.h"
    {nullptr, nullptr, false}};
#endif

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
    bool method;
    template <class R, class... A> R call(A... values) const {
        if (!place) {
            out("%s fehlt", name);
            return R();
        }
#ifdef _M_IX86
        // Methoden bekommen ihr Objekt in ecx.
        if constexpr (sizeof...(A) > 0) if (method) return as_method<R>(values...);
#endif
        return ((R(__cdecl*)(A...))place)(values...);
    }
#ifdef _M_IX86
    template <class R, class T, class... A> R as_method(T object, A... values) const {
        if constexpr (is_pointer_v<T>) return ((R(__thiscall*)(T, A...))place)(object, values...);
        else return R();
    }
#endif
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
    if (*name == '?') {
        const Pair* pair = pairs;
        while (pair->wide && strcmp(pair->wide, name)) pair++;
        if (pair->wide) return {name, GetProcAddress(library, pair->narrow), pair->method};
        fprintf(stderr, "NAME %s\n", name);
    }
#endif
    return {name, GetProcAddress(library, name), false};
}
/// Was C++ als ganzen Wert übergibt: mit 64 Bit doch nur die Adresse, wenn es größer ist als ein Register
template <class T> static auto whole(T& value) {
#ifdef _M_IX86
    return value;
#else
    return &value;
#endif
}
typedef void* L;
/// Wo in einem `ostream` der Teil anfängt, den er mit anderen teilt
static const int TO_IOS = 2 * sizeof(L);
static const L none = nullptr;

// ---- Namen: `~` ist der Zeichentyp, dazu dieselben Kürzel wie im Bauskript der Bibliothek ----

static void replace_all(string& text, const string& from, const string& to) {
    for (size_t at = 0; (at = text.find(from, at)) != string::npos; at += to.size()) text.replace(at, from.size(), to);
}
template <class C> static Any n(const char* name) {
    static const char* const shorts[][2] = {
        {"{ios}", "?$basic_ios@~U?$char_traits@~@std@@@std@@"}, {"{is}", "?$basic_istream@~U?$char_traits@~@std@@@std@@"},
        {"{os}", "?$basic_ostream@~U?$char_traits@~@std@@@std@@"}, {"{buf}", "?$basic_streambuf@~U?$char_traits@~@std@@@std@@"},
        {"{buf1}", "?$basic_streambuf@~U?$char_traits@~@std@@@1@"},
        {"{np}", "?$num_put@~V?$ostreambuf_iterator@~U?$char_traits@~@std@@@std@@@std@@"},
        {"{tg}", "?$time_get@~V?$istreambuf_iterator@~U?$char_traits@~@std@@@std@@@std@@"},
        {"{tp}", "?$time_put@~V?$ostreambuf_iterator@~U?$char_traits@~@std@@@std@@@std@@"},
        {"{in}", "?$istreambuf_iterator@~U?$char_traits@~@std@@@2@"}, {"{out}", "?$ostreambuf_iterator@~U?$char_traits@~@std@@@2@"},
        {"{cv}", "?$codecvt@~DH@std@@"}, {"{pos}", "?$fpos@H@2@"}, {"^", sizeof(C) == 1 ? "H" : "G"}, {"~", sizeof(C) == 1 ? "D" : "_W"}};
    string whole = name;
    for (auto& pair : shorts) replace_all(whole, pair[0], pair[1]);
    return f(_strdup(whole.c_str()));
}
template <class C> static string show(const C* text, size_t count) {
    string shown;
    for (size_t i = 0; i < count; i++) {
        unsigned code = sizeof(C) == 1 ? (unsigned char)text[i] : (unsigned)text[i];
        char hex[16];
        sprintf_s(hex, code >= 32 && code < 127 ? "%c" : "<%x>", code);
        shown += hex;
    }
    return shown;
}
template <class C> static vector<C> wide(const char* text) {
    return vector<C>(text, text + strlen(text));
}
/// Führt etwas aus und beschreibt, was es wirft.
template <class W> static string caught(W work) {
    try {
        work();
        return "nichts";
    } catch (const exception& e) {
        string all = typeid(e).name();
        return all + ": " + e.what() + (dynamic_cast<const runtime_error*>(&e) ? " (runtime)" : "")
            + (dynamic_cast<const logic_error*>(&e) ? " (logic)" : "");
    } catch (...) {
        return "etwas anderes";
    }
}

// ---- Ströme über einem festen Stück Speicher ----

struct Position {
    long long offset, place;
    int state;
};
enum { SKIP = 1, UNIT = 2, UPPER = 4, BASE = 8, DOT = 16, PLUS = 32, LEFT = 64, RIGHT = 128, INTERNAL = 256, DEC = 512, OCT = 1024,
    HEX = 2048, SCIENTIFIC = 4096, FIX = 8192, BOOLS = 16384 };
template <class C> struct Memory {
    alignas(16) char buffer[128];
    alignas(16) char stream[256];
    C place[8192];
    bool reading;
    explicit Memory(const char* text = nullptr) : reading(text != nullptr) {
        memset(buffer, 0x5a, sizeof buffer), memset(stream, 0x5a, sizeof stream), memset(place, 0, sizeof place);
        n<C>("??0{buf}IEAA@XZ").call<L>((L)buffer);
        if (reading) {
            auto units = wide<C>(text);
            copy(units.begin(), units.end(), place);
            n<C>("?setg@{buf}IEAAXPEA~00@Z").call<void>((L)buffer, place, place, place + units.size());
            n<C>("??0{is}QEAA@PEAV{buf1}_N@Z").call<L>((L)stream, (L)buffer, false, 1);
        } else {
            n<C>("?setp@{buf}IEAAXPEA~0@Z").call<void>((L)buffer, place, place + 8192);
            n<C>("??0{os}QEAA@PEAV{buf1}_N@Z").call<L>((L)stream, (L)buffer, false, 1);
        }
    }
    ~Memory() {
        n<C>(reading ? "??_D{is}QEAAXXZ" : "??_D{os}QEAAXXZ").template call<void>((L)stream);
        n<C>("??1{buf}UEAA@XZ").template call<void>((L)buffer);
    }
    L ios() {
        return stream + (reading ? 24 : TO_IOS);
    }
    void set(int flags, long long precision = 6, long long width = 0, char fill = ' ') {
        n<C>("?flags@ios_base@std@@QEAAHH@Z").template call<int>(ios(), flags);
        n<C>("?precision@ios_base@std@@QEAA_J_J@Z").template call<long long>(ios(), precision);
        n<C>("?width@ios_base@std@@QEAA_J_J@Z").template call<long long>(ios(), width);
        n<C>("?fill@{ios}QEAA~~@Z").template call<C>(ios(), (C)fill);
    }
    int state() {
        return n<C>("?rdstate@ios_base@std@@QEBAHXZ").template call<int>(ios());
    }
    void clear() {
        n<C>("?clear@{ios}QEAAXH_N@Z").template call<void>(ios(), 0, false);
    }
    template <class T> void put(const char* type, T value) {
        char name[200];
        sprintf_s(name, "??6{os}QEAAAEAV01@%s@Z", type);
        n<C>(name).template call<L>((L)stream, value);
    }
    template <class T> T get(const char* type, T value) {
        char name[200];
        sprintf_s(name, "??5{is}QEAAAEAV01@%s@Z", type);
        n<C>(name).template call<L>((L)stream, &value);
        return value;
    }
    string text() {
        size_t count = 0;
        while (place[count]) count++;
        string all = show(place, count);
        return all.size() > 900 ? all.substr(0, 500) + "…" + all.substr(all.size() - 300) + " " + to_string(count) : all;
    }
};

template <class C> static void write_numbers() {
    start(sizeof(C) == 1 ? "schreiben" : "schreiben breit");
    const double values[] = {0, -0.0, 1, 1.5, 2.5, 0.1, 1. / 3, 1234567.891, 9.9999999, 1e15, 1e16, 1.7976931348623157e308, 2.2250738585072014e-308,
        5e-324, -1e35, 9.99e34, 1e-35, 1.1e-36, 123456789012345678., HUGE_VAL, -HUGE_VAL, NAN};
    const int forms[] = {0, FIX, SCIENTIFIC, FIX | SCIENTIFIC, DOT, UPPER | PLUS | FIX, UPPER | SCIENTIFIC | FIX | DOT};
    for (int form : forms) for (int precision : {-1, 0, 1, 6, 17, 36, 37, 60}) {
        Memory<C> m;
        for (double value : values) {
            if (fabs(value) > 1e100 && form & FIX && precision > 6) continue;
            m.set(form, precision, 14, '*'), m.put("N", value), m.put("_N", true);
        }
        out("%x %d %s", form, precision, m.text().c_str());
    }
    for (int side : {0, (int)LEFT, (int)RIGHT, (int)INTERNAL}) for (int base : {0, (int)DEC, (int)OCT, (int)HEX}) for (int more : {0, BASE | PLUS, UPPER | BASE | BOOLS}) {
        Memory<C> m;
        auto put = [&](const char* type, auto value) { m.set(side | base | more, 6, 13, '#'), m.put(type, value); };
        put("H", 0), put("H", -1), put("F", (short)-5), put("G", (unsigned short)60000), put("I", 4000000000u), put("J", 1234567L);
        put("K", 99UL), put("_J", -9000000000LL), put("_K", 18000000000000000000ULL), put("_N", true), put("_N", false);
        put("M", 1.1f), put("N", -2.75), put("O", 1e10), put("PEBX", (const void*)0x1234abcd), put("PEBX", none);
        out("%s", m.text().c_str());
    }
}
template <class C> static void padded() {
    start(sizeof(C) == 1 ? "nullen" : "nullen breit");
    struct Out {
        bool failed;
        L buffer;
    };
    for (const char* text : {"1.5", "-12", "+3.25e+007", "1e5", ".5", "7.", "0x1.8p+3", "1.#INF", ""}) for (int form : {0, (int)LEFT, INTERNAL | FIX, FIX | SCIENTIFIC}) {
        Memory<C> m;
        m.set(form, 6, 20, '_');
        Out target = {false, m.buffer}, result = {};
        alignas(8) char facet[64];
        n<C>("??0{np}QEAA@_K@Z").template call<L>((L)facet, (size_t)1);
        n<C>(sizeof(C) == 1 ? "?_Fput@{np}AEBA?AV{out}V32@AEAVios_base@2@~PEBD_K333@Z" : "?_Fput@{np}AEBA?AV{out}V32@AEAVios_base@2@~PEBD_K444@Z")
            .template call<L>((L)facet, &result, whole(target), m.ios(), (C)'_', text, (size_t)3, (size_t)2, (size_t)4, strlen(text));
        out("%s: %s %d", text, m.text().c_str(), result.failed);
    }
}
template <class C> static void read_numbers() {
    start(sizeof(C) == 1 ? "lesen" : "lesen breit");
    for (const char* text : {"42 rest", "-17", "0x1F", "017", "  99999999999999999999", "-1", "+5", "abc", "", "1,234", "1.5e3x", ".5", "5.", "1e400", "1e-400", "-1e400",
             "0x1.8p3", "inf", "nan", "1e", "1e+", "12345678901234567890123456789012345678901234567890e-30", "0.000000000000000000000000000000000000000000000000012345e45",
             "true", "false", "1", "0", "2", "32768", "-32769", "65535", "65536", "4294967296", "2147483648", "00000000000000000000000000000012", "0x", "+", "123456789.123456789123456789",
             "1e-310", "4.9e-324", "1e39", "1.7976931348623157e308", "0e5", "00x1", "1_2", "1.2.3", "-0", "- 1", "12e", "FFFFFFFFFFFFFFFFF"}) {
        string all;
        char one[200];
        auto read = [&](const char* type, auto zero, const char* format, int flags) {
            Memory<C> m(text);
            m.set(flags);
            auto value = m.get(type, zero);
            sprintf_s(one, format, value);
            all += one;
            sprintf_s(one, "/%d ", m.state());
            all += one;
        };
        read("AEAH", 7, "%d", SKIP | DEC), read("AEAH", 7, "%d", SKIP), read("AEAI", 7u, "%u", SKIP | HEX), read("AEAF", (short)7, "%d", SKIP | DEC);
        read("AEAG", (unsigned short)7, "%d", SKIP | OCT), read("AEA_J", 7LL, "%lld", SKIP | DEC), read("AEA_K", 7ULL, "%llu", SKIP | DEC), read("AEAJ", 7L, "%ld", 0);
        read("AEAN", 7., "%.17g", SKIP), read("AEAM", 7.f, "%.9g", SKIP), read("AEAN", 7., "%.17g", SKIP | FIX | SCIENTIFIC);
        read("AEA_N", false, "%d", SKIP), read("AEA_N", false, "%d", SKIP | BOOLS), read("AEAPEAX", none, "%p", SKIP);
        out("%s: %s", text, all.c_str());
    }
}
template <class C> static void read_text() {
    start(sizeof(C) == 1 ? "text" : "text breit");
    Memory<C> m("erste Zeile\nzweite\n\nvierte und Schluss");
    L s = m.stream;
    C place[40];
    auto told = [&] {
        Position position = {77, 77, 77};
        n<C>("?tellg@{is}QEAA?AV{pos}XZ").template call<L>(s, &position);
        return position.offset;
    };
    auto say = [&](const char* what) {
        size_t count = 0;
        while (count < 40 && place[count]) count++;
        long long got = n<C>("?gcount@{is}QEBA_JXZ").template call<long long>(s);
        int state = m.state();
        out("%s '%s' %lld %d", what, show(place, count).c_str(), got, state);
    };
    memset(place, 0, sizeof place);
    n<C>("?get@{is}QEAAAEAV12@PEA~_J@Z").template call<L>(s, place, 6LL), say("get");
    n<C>("?getline@{is}QEAAAEAV12@PEA~_J@Z").template call<L>(s, place, 40LL), say("getline");
    n<C>("?getline@{is}QEAAAEAV12@PEA~_J@Z").template call<L>(s, place, 4LL), say("zu lang");
    m.clear();
    n<C>("?getline@{is}QEAAAEAV12@PEA~_J@Z").template call<L>(s, place, 4LL), say("genau");
    m.clear();
    n<C>("?getline@{is}QEAAAEAV12@PEA~_J@Z").template call<L>(s, place, 4LL), say("leer");
    n<C>("?get@{is}QEAAAEAV12@PEA~_J@Z").template call<L>(s, place, 9LL), say("get leer");
    m.clear();
    out("peek %d", n<C>("?peek@{is}QEAA^XZ").template call<int>(s) & 0xffff);
    n<C>("?ignore@{is}QEAAAEAV12@_J^@Z").template call<L>(s, 3LL, sizeof(C) == 1 ? -1 : 0xffff), say("ignore");
    n<C>("?putback@{is}QEAAAEAV12@~@Z").template call<L>(s, (C)'e'), say("putback");
    n<C>("?putback@{is}QEAAAEAV12@~@Z").template call<L>(s, (C)'Q'), say("putback falsch");
    m.clear();
    n<C>("?unget@{is}QEAAAEAV12@XZ").template call<L>(s), say("unget");
    n<C>("?read@{is}QEAAAEAV12@PEA~_J@Z").template call<L>(s, place, 5LL), say("read");
    out("tellg %lld", told());
    n<C>("?readsome@{is}QEAA_JPEA~_J@Z").template call<long long>(s, place, 4LL), say("readsome");
    n<C>("?read@{is}QEAAAEAV12@PEA~_J@Z").template call<L>(s, place, 39LL), say("read Ende");
    out("tellg %lld", told());
    out("get %d", n<C>("?get@{is}QEAA^XZ").template call<int>(s) & 0xffff), say("Ende");
    m.clear();
    n<C>("?seekg@{is}QEAAAEAV12@_JH@Z").template call<L>(s, 0LL, 0), say("seekg");
    m.clear();
    Position position = {3, 0, 0};
    n<C>("?seekg@{is}QEAAAEAV12@V{pos}@Z").template call<L>(s, whole(position)), say("seekg");
    m.clear();
    n<C>("?sync@{is}QEAAHXZ").template call<int>(s), say("sync");
    C c = 0;
    n<C>("?get@{is}QEAAAEAV12@AEA~@Z").template call<L>(s, &c), say("get zeichen");
    out("%d", (int)c);

    Memory<C> o;
    n<C>("?put@{os}QEAAAEAV12@~@Z").template call<L>((L)o.stream, (C)'x');
    n<C>("?flush@{os}QEAAAEAV12@XZ").template call<L>((L)o.stream);
    auto text = wide<C>("schreiben");
    n<C>("?write@{os}QEAAAEAV12@PEB~_J@Z").template call<L>((L)o.stream, text.data(), 9LL);
    position = {5, 6, 7};
    n<C>("?tellp@{os}QEAA?AV{pos}XZ").template call<L>((L)o.stream, &position);
    out("%s tellp %lld %lld %d %d", o.text().c_str(), position.offset, position.place, position.state, o.state());
    n<C>("?seekp@{os}QEAAAEAV12@_JH@Z").template call<L>((L)o.stream, 0LL, 0);
    out("seekp %d", o.state());
    for (const char* what : {"?pubseekoff@{buf}QEAA?AV{pos}_JHH@Z", "?pubseekoff@{buf}QEAA?AV{pos}_JII@Z"}) {
        position = {5, 6, 7};
        n<C>(what).template call<L>((L)o.buffer, &position, 1LL, 0, 3);
        out("pubseekoff %lld %lld %d", position.offset, position.place, position.state);
    }
    n<C>("?exceptions@ios_base@std@@QEAAXH@Z").template call<void>(o.ios(), 4);
}

// ---- Ein eigener Puffer, dessen Methoden die Bibliothek ruft. Die Reihenfolge der Tabelle ist die von 2013. ----

struct Own {
    virtual L destroy(unsigned) { return this; }
    virtual void lock() { calls += "["; }
    virtual void unlock() { calls += "]"; }
    virtual int overflow(int c) {
        calls += "o";
        if (c == 'E') throw runtime_error("geworfen");
        return c == 'F' ? -1 : (text += (char)c, 0);
    }
    virtual int pbackfail(int c) { return calls += "p", c == 'b' ? 0 : -1; }
    virtual long long showmanyc() { return calls += "s", 5; }
    virtual int underflow() { return calls += "u", next < 4 ? "ab7z"[next] : -1; }
    virtual int uflow() { return calls += "U", next < 4 ? "ab7z"[next++] : -1; }
    virtual long long xsgetn(char* to, long long count) { return calls += "g", memset(to, 'g', count), count - 1; }
    virtual long long xsputn(const char* from, long long count) { return calls += "x", text.append(from, count), count; }
    virtual L seekoff(Position* result, long long offset, int way, int which) {
        calls += "k" + to_string(offset) + "," + to_string(way) + "," + to_string(which) + ";";
        *result = {offset + 100, 0, 0};
        return result;
    }
    #ifdef _M_IX86
    virtual L seekpos(Position* result, Position given, int which) {
        Position* position = &given;
#else
    virtual L seekpos(Position* result, const Position* position, int which) {
#endif
        calls += "K" + to_string(position->offset) + "," + to_string(which) + ";";
        *result = *position;
        return result;
    }
    virtual L setbuf(char*, long long) { return calls += "b", this; }
    virtual int sync() { return calls += "y", bad_sync ? -1 : 0; }
    virtual void imbue(L) { calls += "i"; }
    char rest[120];
    string calls, text;
    int next = 0;
    bool bad_sync = false;
    Own() {
        L table = *(L*)this;
        n<char>("??0{buf}IEAA@XZ").call<L>((L)this);
        *(L*)this = table;
    }
    string told() {
        string all = calls + " '" + text + "'";
        calls.clear(), text.clear();
        return all;
    }
};
static void own_buffer() {
    start("puffer");
    Own own;
    alignas(16) char stream[256], input[256];
    n<char>("??0{os}QEAA@PEAV{buf1}_N@Z").call<L>((L)stream, (L)&own, false, 1);
    n<char>("??0{is}QEAA@PEAV{buf1}_N@Z").call<L>((L)input, (L)&own, false, 1);
    L o = stream, i = input, oi = stream + TO_IOS, ii = input + 24;
    auto state = [](L ios) { return n<char>("?rdstate@ios_base@std@@QEBAHXZ").call<int>(ios); };
    auto say = [&](const char* what, L ios) {
        int now = state(ios);
        out("%s %d %s", what, now, own.told().c_str());
        n<char>("?clear@{ios}QEAAXH_N@Z").call<void>(ios, 0, false);
    };
    n<char>("?put@{os}QEAAAEAV12@D@Z").call<L>(o, 'a'), say("put", oi);
    n<char>("?put@{os}QEAAAEAV12@D@Z").call<L>(o, 'F'), say("put voll", oi);
    n<char>("?put@{os}QEAAAEAV12@D@Z").call<L>(o, 'E'), say("put wirft", oi);
    n<char>("??6{os}QEAAAEAV01@H@Z").call<L>(o, 1234), say("zahl", oi);
    n<char>("?write@{os}QEAAAEAV12@PEBD_J@Z").call<L>(o, "hallo", 5LL), say("write", oi);
    n<char>("?flush@{os}QEAAAEAV12@XZ").call<L>(o), say("flush", oi);
    own.bad_sync = true;
    n<char>("?flush@{os}QEAAAEAV12@XZ").call<L>(o), say("flush geht nicht", oi);
    n<char>("?seekp@{os}QEAAAEAV12@_JH@Z").call<L>(o, 5LL, 1), say("seekp", oi);
    Position position = {9, 0, 0};
    n<char>("?seekp@{os}QEAAAEAV12@V{pos}@Z").call<L>(o, whole(position)), say("seekp", oi);
    position = {7, 0, 0};
    n<char>("?tellp@{os}QEAA?AV{pos}XZ").call<L>(o, &position);
    out("%lld", position.offset), say("tellp", oi);
    n<char>("?exceptions@ios_base@std@@QEAAXH@Z").call<void>(oi, 4);
    out("%s", caught([&] { n<char>("?put@{os}QEAAAEAV12@D@Z").call<L>(o, 'F'); }).c_str()), say("wirft", oi);
    out("%s", caught([&] { n<char>("?put@{os}QEAAAEAV12@D@Z").call<L>(o, 'E'); }).c_str()), say("wirft weiter", oi);
    for (int bits : {1, 2, 4}) {
        n<char>("?exceptions@ios_base@std@@QEAAXH@Z").call<void>(oi, bits);
        out("%s", caught([&] { n<char>("?setstate@{ios}QEAAXH_N@Z").call<void>(oi, 7, false); }).c_str());
        n<char>("?clear@{ios}QEAAXH_N@Z").call<void>(oi, 0, false);
    }
    out("get %d", n<char>("?get@{is}QEAAHXZ").call<int>(i)), say("get", ii);
    out("peek %d", n<char>("?peek@{is}QEAAHXZ").call<int>(i)), say("peek", ii);
    n<char>("?putback@{is}QEAAAEAV12@D@Z").call<L>(i, 'b'), say("putback", ii);
    n<char>("?putback@{is}QEAAAEAV12@D@Z").call<L>(i, 'c'), say("putback", ii);
    n<char>("?unget@{is}QEAAAEAV12@XZ").call<L>(i), say("unget", ii);
    char place[20] = {};
    n<char>("?read@{is}QEAAAEAV12@PEAD_J@Z").call<L>(i, place, 6LL), out("%s", place), say("read", ii);
    long long some = n<char>("?readsome@{is}QEAA_JPEAD_J@Z").call<long long>(i, place, 6LL);
    out("%lld", some), say("readsome", ii);
    n<char>("?ignore@{is}QEAAAEAV12@_JH@Z").call<L>(i, 1LL, -1), say("ignore", ii);
    int value = 3;
    n<char>("??5{is}QEAAAEAV01@AEAH@Z").call<L>(i, &value), out("%d", value), say("zahl", ii);
    n<char>("?ignore@{is}QEAAAEAV12@_JH@Z").call<L>(i, 9LL, -1), say("ignore", ii);
    n<char>("?tellg@{is}QEAA?AV{pos}XZ").call<L>(i, &position), out("%lld", position.offset), say("tellg", ii);
    n<char>("?seekg@{is}QEAAAEAV12@_JH@Z").call<L>(i, 2LL, 2), say("seekg", ii);
    n<char>("?setstate@{ios}QEAAXH_N@Z").call<void>(ii, 1, false);
    n<char>("?seekg@{is}QEAAAEAV12@V{pos}@Z").call<L>(i, whole(position)), say("seekg am Ende", ii);
    own.bad_sync = false;
    out("sync %d", n<char>("?sync@{is}QEAAHXZ").call<int>(i)), say("sync", ii);
    n<char>("?pubsetbuf@{buf}QEAAPEAV12@PEAD_J@Z").call<L>((L)&own, place, 20LL), say("setbuf", ii);
    n<char>("??_D{is}QEAAXXZ").call<void>(i), n<char>("??_D{os}QEAAXXZ").call<void>(o);
    n<char>("??1{buf}UEAA@XZ").call<void>((L)&own);
}

// ---- Zeit ----

template <class C> static void times() {
    start(sizeof(C) == 1 ? "zeit" : "zeit breit");
    struct Iterator {
        L buffer;
        bool got;
        C value;
    };
    struct Out {
        bool failed;
        L buffer;
    };
    tm when = {5, 4, 15, 9, 1, 113, 6, 39, 0};
    alignas(8) char put[128], get[128];
    n<C>("??0{tp}QEAA@_K@Z").template call<L>((L)put, (size_t)1), n<C>("??0{tg}QEAA@_K@Z").template call<L>((L)get, (size_t)1);
    for (const char* letters : {"aAbBcdHI", "jmMpSUwW", "xXyY%"}) {
        Memory<C> m;
        for (const char* c = letters; *c; c++) for (int mark : {0, (int)'#'}) {
            // Was es 2013 noch nicht gab, versucht das Original mit immer mehr Speicher, bis keiner mehr da ist.
            Out target = {false, m.buffer}, result = {};
            n<C>("?put@{tp}QEBA?AV{out}V32@AEAVios_base@2@~PEBUtm@@DD@Z").template call<L>((L)put, &result, whole(target), m.ios(), (C)' ', &when, *c, (char)mark);
            m.put("PEBX", none);
        }
        string all = m.text();
        replace_all(all, string(2 * sizeof(L), '0'), "|");
        out("%s: %s", letters, all.c_str());
    }
    out("Reihenfolge %d", n<C>("?date_order@{tg}QEBA?AW4dateorder@time_base@2@XZ").template call<int>((L)get));
    auto parse = [&](const char* what, const char* text, const char* name, int letter) {
        Memory<C> m(text);
        Iterator first = {m.buffer, false, 0}, last = {none, true, 0}, result = {};
        tm got = {};
        int state = 0;
        if (letter) n<C>(name).template call<L>((L)get, &result, whole(first), whole(last), m.ios(), &state, &got, (char)letter, (char)0);
        else n<C>(name).template call<L>((L)get, &result, whole(first), whole(last), m.ios(), &state, &got);
        out("%s '%s' %d: %d-%d-%d %d:%d:%d %d %d", what, text, state, got.tm_year, got.tm_mon, got.tm_mday, got.tm_hour, got.tm_min, got.tm_sec, got.tm_wday, got.tm_yday);
    };
    for (const char* text : {"12:34:56", "1:2:3", "25:00:00", "12:34", "x", "12:61:00", ""}) parse("time", text, "?get_time@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z", 0);
    for (const char* text : {"02/09/13", "2/9/2013", "13/1/2000", "Feb 9 2013", "9", "02-09-13", "2/9/71", "2/9/68", "2/9/1850", "9 Feb 2013", "32/1/2000", "1 2 3", "1,2,3", "1:2:3", " 1/2/3", "1/2", "Feb", "1/feb/2013", "1/13/2013"}) parse("date", text, "?get_date@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z", 0);
    for (const char* text : {"Sun", "Saturday", "monday", "Xyz", "T", "Thu"}) parse("weekday", text, "?get_weekday@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z", 0);
    for (const char* text : {"Jan", "December", "may", "Foo"}) parse("month", text, "?get_monthname@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z", 0);
    for (const char* text : {"2013", "13", "68", "69", "135", "1899", "1900", "99999", "x", "136", "138", "139", "140", "199", "1000", "2035", "2036", "2040", "2100", "2999", "9999", "10000", " 13", "-5", "+5", "000013"}) parse("year", text, "?get_year@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z", 0);
    const char* const single = "?get@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@DD@Z";
    const pair<char, const char*> fields[] = {{'H', "23"}, {'H', "24"}, {'I', "12"}, {'I', "0"}, {'M', "7"}, {'S', "60"}, {'S', "61"}, {'d', "31"}, {'d', "0"}, {'j', "200"},
        {'m', "12"}, {'y', "13"}, {'y', "70"}, {'Y', "2013"}, {'p', "PM"}, {'p', "am"}, {'D', "01/02/03"}, {'T', "10:11:12"}, {'R', "10:11"}, {'r', "10:11:12 PM"},
        {'c', "Sat Feb  9 15:04:05 2013"}, {'x', "02/09/13"}, {'X', "1:2:3"}, {'n', "  x"}, {'%', "%"}, {'C', "20"}, {'e', " 9"}, {'F', "2013-02-09"}, {'q', "1"}, {'w', "3"},
        {'U', "10"}, {'W', "54"}, {'h', "Mar"}, {'a', "Wed"}, {'B', "June"}, {'Z', "x"}, {'u', "7"},
        {'p', "AM"}, {'p', "pm"}, {'I', "11"}, {'S', "59"}, {'d', "  5"}, {'d', "+7"}, {'d', "-3"}, {'d', "007"}, {'d', "123"}, {'d', "1x"}, {'Y', "13"}, {'Y', "1850"}, {'Y', "2040"}, {'y', "99"},
        {'y', "68"}, {'y', "69"}, {'y', "100"}, {'C', "19"}, {'t', "x"}, {'a', "xyz"}, {'b', "jan"}, {'c', "Feb 9 15:04:05 2013"}, {'T', "10:11:S"}, {'j', "0"}, {'j', "367"}, {'w', "7"}};
    for (auto& field : fields) parse(string(1, field.first).c_str(), field.second, single, field.first);
}

// ---- Zeichenumwandlung und Regionen ----

static void regions() {
    start("region");
    alignas(8) char facet[128];
    int state = 5;
    char bytes[16];
    wchar_t units[16];
    const char* next;
    const wchar_t* next_unit;
    char* end;
    wchar_t* end_unit;
    n<wchar_t>("??0{cv}QEAA@_K@Z").call<L>((L)facet, (size_t)1);
    const char* source = "ab\xe4z";
    int r = n<wchar_t>("?in@{cv}QEBAHAEAHPEBD1AEAPEBDPEA~3AEAPEA~@Z").call<int>((L)facet, &state, source, source + 4, &next, units, units + 16, &end_unit);
    out("in %d %d %d %s %d", r, (int)(next - source), (int)(end_unit - units), show(units, end_unit - units).c_str(), state);
    r = n<wchar_t>("?in@{cv}QEBAHAEAHPEBD1AEAPEBDPEA~3AEAPEA~@Z").call<int>((L)facet, &state, source, source + 4, &next, units, units + 2, &end_unit);
    out("in eng %d %d %d", r, (int)(next - source), (int)(end_unit - units));
    for (int room : {0, 1, 4}) {
        r = n<wchar_t>("?in@{cv}QEBAHAEAHPEBD1AEAPEBDPEA~3AEAPEA~@Z").call<int>((L)facet, &state, source, source + 4, &next, units, units + room, &end_unit);
        out("in %d: %d %d %d", room, r, (int)(next - source), (int)(end_unit - units));
        r = n<wchar_t>("?in@{cv}QEBAHAEAHPEBD1AEAPEBDPEA~3AEAPEA~@Z").call<int>((L)facet, &state, source, source, &next, units, units + room, &end_unit);
        out("in leer %d: %d", room, r);
        const wchar_t* given = L"abcd";
        r = n<wchar_t>("?out@{cv}QEBAHAEAHPEB~1AEAPEB~PEAD3AEAPEAD@Z").call<int>((L)facet, &state, given, given + 4, &next_unit, bytes, bytes + room, &end);
        out("out %d: %d %d %d", room, r, (int)(next_unit - given), (int)(end - bytes));
    }
    const wchar_t* text = L"ab\x20acz";
    r = n<wchar_t>("?out@{cv}QEBAHAEAHPEB~1AEAPEB~PEAD3AEAPEAD@Z").call<int>((L)facet, &state, text, text + 2, &next_unit, bytes, bytes + 16, &end);
    out("out %d %d %d %s", r, (int)(next_unit - text), (int)(end - bytes), show(bytes, end - bytes).c_str());
    r = n<wchar_t>("?out@{cv}QEBAHAEAHPEB~1AEAPEB~PEAD3AEAPEAD@Z").call<int>((L)facet, &state, text, text + 4, &next_unit, bytes, bytes + 16, &end);
    out("out fremd %d %d", r, (int)(next_unit - text));
    r = n<wchar_t>("?unshift@{cv}QEBAHAEAHPEAD1AEAPEAD@Z").call<int>((L)facet, &state, bytes, bytes + 16, &end);
    out("unshift %d %d", r, (int)(end - bytes));
    out("length %d", n<wchar_t>("?length@{cv}QEBAHAEAHPEBD1_K@Z").call<int>((L)facet, &state, source, source + 4, (size_t)3));
    for (const char* ask : {"?encoding@codecvt_base@std@@QEBAHXZ", "?max_length@codecvt_base@std@@QEBAHXZ", "?always_noconv@codecvt_base@std@@QEBA_NXZ"})
        out("%d", n<char>(ask).call<int>((L)facet) & 0xff);
    memset(facet, 0x5a, sizeof facet);
    n<char>("??0{cv}QEAA@_K@Z").call<L>((L)facet, (size_t)1);
    out("in char %d", n<char>("?in@{cv}QEBAHAEAHPEBD1AEAPEBDPEAD3AEAPEAD@Z").call<int>((L)facet, &state, source, source + 4, &next, bytes, bytes + 16, &end));
    out("noconv %d", n<char>("?always_noconv@codecvt_base@std@@QEBA_NXZ").call<int>((L)facet) & 0xff);

    // Eine Region ist hier nur ein Zeiger, 2015 kam etwas davor.
    size_t place[3] = {1, 2, 3};
    L first = n<char>("?_Init@locale@std@@CAPEAV_Locimp@12@_N@Z").call<L>(true);
    n<char>("?classic@locale@std@@SAAEBV12@XZ").call<L>();
    n<char>("?empty@locale@std@@SA?AV12@XZ").call<L>(place);
    out("leer %d %d %d", place[0] > 3, (int)place[1], (int)place[2]);
    out("global %d", first == n<char>("?_Getgloballocale@locale@std@@CAPEAV_Locimp@12@XZ").call<L>());
    place[0] = 1;
    Memory<char> m;
    n<char>("?getloc@ios_base@std@@QEBA?AVlocale@2@XZ").call<L>(m.ios(), place);
    out("getloc %d %d", (L)place[0] == first, (int)place[1]);
    size_t before[2] = {1, 2};
    n<char>("?imbue@{ios}QEAA?AVlocale@2@AEBV32@@Z").call<L>(m.ios(), before, place);
    out("imbue %d %d", (L)before[0] == first, (int)before[1]);

    // Wie viel jeder Konstruktor beschreibt
    const pair<const char*, int> kinds[] = {{"??0{cv}QEAA@_K@Z", 0}, {"??0{np}QEAA@_K@Z", 0}, {"??0{tg}QEAA@_K@Z", 0}, {"??0{tp}QEAA@_K@Z", 0}, {"??0{buf}IEAA@XZ", 1}, {"??0_Pad@std@@QEAA@XZ", 1},
        {"??0_Container_base12@std@@QEAA@XZ", 1}, {"??0_Locinfo@std@@QEAA@PEBD@Z", 2}};
    for (auto& kind : kinds) {
        unsigned char a[256], b[256];
        memset(a, 0x5a, 256), memset(b, 0xa5, 256);
        for (unsigned char* object : {a, b}) {
            if (kind.second == 2) n<char>(kind.first).call<L>((L)object, "C"), n<char>("??1_Locinfo@std@@QEAA@XZ").call<void>((L)object);
            else if (kind.second == 1) n<char>(kind.first).call<L>((L)object);
            else n<char>(kind.first).call<L>((L)object, (size_t)0);
        }
        int last = 0;
        for (int i = 0; i < 256; i++) if (a[i] != 0x5a || b[i] != 0xa5) last = i + 1;
        out("%s %d", kind.first, (last + 7) / 8);
    }
}

// ---- Fehler ----

static void errors() {
    start("fehler");
    for (int i = -1; i < 145; i++) {
        const char* text = f("?_Syserror_map@std@@YAPEBDH@Z").call<const char*>(i);
        if (text) out("%d %s", i, text);
    }
    string all;
    for (int i = -1; i < 2000; i++) {
        const char* text = f("?_Winerror_map@std@@YAPEBDH@Z").call<const char*>(i);
        if (text) all += to_string(i) + (strlen(text) > 14 ? text[strlen(text) - 14] : text[0]) + to_string(strlen(text)) + " ";
    }
    out("%s", all.c_str());
    for (const char* name : {"?_Xinvalid_argument@std@@YAXPEBD@Z", "?_Xlength_error@std@@YAXPEBD@Z", "?_Xout_of_range@std@@YAXPEBD@Z", "?_Xoverflow_error@std@@YAXPEBD@Z", "?_Xruntime_error@std@@YAXPEBD@Z",
             "?_Xbad_alloc@std@@YAXXZ", "?_Xbad_function_call@std@@YAXXZ"})
        out("%s", caught([&] { f(name).call<void>("Text dazu"); }).c_str());
    for (int i = -1; i < 16; i++) out("%s", caught([&] { f("?_Xregex_error@std@@YAXW4error_type@regex_constants@1@@Z").call<void>(i); }).c_str());
    for (int i = 1; i < 5; i++) out("%s", caught([&] { f("?_Throw_C_error@std@@YAXH@Z").call<void>(i); }).c_str());
    for (int i = 0; i < 7; i++) out("%s", caught([&] { f("?_Throw_Cpp_error@std@@YAXH@Z").call<void>(i); }).c_str());
}

// ---- Dateisystem ----

static void folders() {
    start("ordner");
    char here[260], folder[260];
    GetCurrentDirectoryA(260, here);
    GetTempPathA(260, folder);
    strcat_s(folder, "cpp2013.tmp");
    CreateDirectoryA(folder, nullptr);
    SetCurrentDirectoryA(folder);
    for (const char* name : {"a.txt", "b.txt", "c.txt"}) DeleteFileA(name);
    RemoveDirectoryA("ordner");
    FILE* file = fopen("a.txt", "wb");
    if (file) fputs("hallo", file), fclose(file);
#define SYS(name, rest) f("?_" name "@sys@tr2@std@@" rest)
    int one = SYS("Make_dir", "YAHPEBD@Z").call<int>("ordner"), two = SYS("Make_dir", "YAHPEBD@Z").call<int>("ordner");
    out("%d %d %d", one, two, SYS("Make_dir", "YAHPEB_W@Z").call<int>(L"nix\\da"));
    for (const char* name : {"a.txt", "ordner", "nix", "", "Q:\\x", "nix\\da", "ordner\\."}) {
        int error = 77, error_wide = 77;
        wchar_t breit[100] = {};
        for (int i = 0; name[i]; i++) breit[i] = name[i];
        int kind = SYS("Stat", "YA?AW4file_type@123@PEBDAEAH@Z").call<int>(name, &error);
        int kind_wide = SYS("Lstat", "YA?AW4file_type@123@PEB_WAEAH@Z").call<int>(breit, &error_wide);
        unsigned long long size = SYS("File_size", "YA_KPEBD@Z").call<unsigned long long>(name);
        out("%s %d %d %d %d %llu", name, kind, error, kind_wide, error_wide, size);
        unsigned long long space[4] = {9, 9, 9, 9};
        SYS("Statvfs", "YA?AUspace_info@123@PEBD@Z").call<L>(space, name);
        out("Platz %d %d %d %llu", space[0] > 0, space[1] > 0, space[2] <= space[1], space[3]);
    }
    SYS("Last_write_time", "YAXPEBD_J@Z").call<void>("a.txt", 1100000000LL);
    // Ob das gesetzte Datum ankommt, wird nicht verglichen: Beim Original bleibt es ohne Wirkung.
    out("%d %lld", SYS("Last_write_time", "YA_JPEBD@Z").call<long long>("a.txt") >= 1100000000, SYS("Last_write_time", "YA_JPEB_W@Z").call<long long>(L"nix"));
    auto copy_file = SYS("Copy_file", "YAHPEBD0_N@Z");
    one = copy_file.call<int>("a.txt", "b.txt", true), two = copy_file.call<int>("a.txt", "b.txt", true);
    out("%d %d", one, two);
    out("%d %d", copy_file.call<int>("a.txt", "b.txt", false), copy_file.call<int>("nix", "c.txt", true));
    auto same = SYS("Equivalent", "YAHPEBD0@Z");
    out("%d %d %d %d", same.call<int>("a.txt", ".\\a.txt"), same.call<int>("a.txt", "b.txt"), same.call<int>("a.txt", "nix"), same.call<int>("nix", "nix"));
    auto rename_file = SYS("Rename", "YAHPEBD0@Z");
    one = rename_file.call<int>("b.txt", "c.txt"), two = rename_file.call<int>("b.txt", "c.txt");
    out("%d %d %d", one, two, rename_file.call<int>("a.txt", "c.txt"));
    for (const char* name : {".", "ordner", "nix", "a.txt", ""}) {
        char found[260] = "zzz";
        int kind = 55, error = 77;
        L search = SYS("Open_dir", "YAPEAXAEAY0BAE@DPEBDAEAHAEAW4file_type@123@@Z").call<L>(found, name, &error, &kind);
        if (search) out("%s: %d", name, error);
        else out("%s: %d '%s' %d", name, error, found, kind);
        if (search) {
            // Die Reihenfolge ist Sache des Dateisystems.
            vector<string> all = {string(found) + to_string(kind)};
            while (*SYS("Read_dir", "YAPEADAEAY0BAE@DPEAXAEAW4file_type@123@@Z").call<char*>(found, search, &kind)) all.push_back(string(found) + to_string(kind));
            sort(all.begin(), all.end());
            for (auto& one : all) out("%s", one.c_str());
            out("%d", kind);
            SYS("Close_dir", "YAXPEAX@Z").call<void>(search);
        }
    }
    one = SYS("Unlink", "YAHPEBD@Z").call<int>("c.txt"), two = SYS("Unlink", "YAHPEBD@Z").call<int>("c.txt");
    out("%d %d", one, two);
    out("%d", SYS("Unlink", "YAHPEB_W@Z").call<int>(L"a.txt"));
    char now[260];
    bool there = SYS("Current_set", "YA_NPEBD@Z").call<bool>("ordner"), not_there = SYS("Current_set", "YA_NPEB_W@Z").call<bool>(L"nix");
    const char* current = SYS("Current_get", "YAPEADAEAY0BAE@D@Z").call<const char*>(now);
    out("%d %d %s", there, not_there, strrchr(current, '\\'));
    SetCurrentDirectoryA(folder);
    one = SYS("Remove_dir", "YA_NPEBD@Z").call<bool>("ordner"), two = SYS("Remove_dir", "YA_NPEBD@Z").call<bool>("ordner");
    out("%d %d", one, two);
    SetCurrentDirectoryA(here);
    RemoveDirectoryA(folder);
}

// ---- Threads ----

struct Thread {
    HANDLE handle;
    unsigned id;
};
static volatile long counter;
static L shared_lock, shared_condition;
struct Pad { // so sieht der Start eines std::thread im Programm aus
    virtual unsigned go() {
        f("?_Release@_Pad@std@@QEAAXXZ").call<void>((L)this);
        for (int i = 0; i < 1000; i++) {
            f("_Mtx_lock").call<int>(&shared_lock);
            counter = counter + 1;
            f("_Mtx_unlock").call<int>(&shared_lock);
        }
        f("_Cnd_do_broadcast_at_thread_exit").call<void>();
        return 17;
    }
    char rest[56];
};
static int once_count;
static void __cdecl once() {
    if (++once_count == 1) throw runtime_error("noch nicht");
}
static void __cdecl once_with(L value) {
    once_count += *(int*)value;
}
static void threads() {
    start("threads");
    for (int kind : {0, 1, 2, 4, 0x100, 0x102, 3}) {
        L lock = none;
        int made = f("_Mtx_init").call<int>(&lock, kind), results[7], at = 0;
        for (const char* name : {"_Mtx_current_owns", "_Mtx_lock", "_Mtx_current_owns", "_Mtx_trylock", "_Mtx_unlock", "_Mtx_current_owns"}) results[at++] = f(name).call<int>(&lock);
        if (results[5]) f("_Mtx_unlock").call<int>(&lock);
        out("%x %d %d%d%d%d%d%d", kind, made, results[0], results[1], results[2], results[3], results[4], results[5]);
        f("_Mtx_destroy").call<void>(&lock);
    }
    f("_Mtx_init").call<int>(&shared_lock, 1), f("_Cnd_init").call<int>(&shared_condition);
    Thread all[4];
    for (auto& thread : all) {
        Pad pad;
        L table = *(L*)&pad;
        f("??0_Pad@std@@QEAA@XZ").call<L>((L)&pad);
        *(L*)&pad = table;
        f("?_Launch@_Pad@std@@QEAAXPEAU_Thrd_imp_t@@@Z").call<void>((L)&pad, &thread);
        f("??1_Pad@std@@QEAA@XZ").call<void>((L)&pad);
    }
    for (auto& thread : all) {
        int code = 0, joined = f("_Thrd_join").call<int>(thread, &code);
        out("%d %d", joined, code);
    }
    out("%ld", counter);
    struct {
        long long seconds;
        long nanoseconds;
    } until;
    f("xtime_get").call<int>(&until, 1);
    until.nanoseconds += 20000000;
    f("_Mtx_lock").call<int>(&shared_lock);
    out("%d", f("_Cnd_timedwait").call<int>(&shared_condition, &shared_lock, &until));
    out("%d %d", f("_Cnd_signal").call<int>(&shared_condition), f("_Cnd_broadcast").call<int>(&shared_condition));
    f("_Mtx_unlock").call<int>(&shared_lock);
    Thread one = {none, 1}, two = {none, 2};
    out("%d %d %d", f("_Thrd_lt").call<int>(one, two), f("_Thrd_lt").call<int>(two, one), f("_Thrd_equal").call<int>(one, one));
    int flag = 0;
    string first = caught([&] { f("_Call_once").call<void>(&flag, once); });
    out("%s %d %d", first.c_str(), flag != 1, once_count);
    f("_Call_once").call<void>(&flag, once), f("_Call_once").call<void>(&flag, once);
    out("%d %d", flag, once_count);
    int more = 0, value = 40;
    f("_Call_onceEx").call<void>(&more, once_with, &value), f("_Call_onceEx").call<void>(&more, once_with, &value);
    out("%d %d", more, once_count);
}

// ---- Dateien: `getc` und `putc` griffen als Makros selbst in FILE, ebenso die Dateiströme von C++ ----

struct File {
    char* next;
    int count;
    char* base;
    int flags, number, one, size;
    char* temporary;
};
static void files(HMODULE c_library) {
    start("datei");
    auto c = [&](const char* name) { return Any{name, GetProcAddress(c_library, name), false}; };
    static_assert(sizeof(File) == (sizeof(L) == 8 ? 48 : 32));
    File* file = c("fopen").call<File*>("cpp2013.tmp", "w+b");
    auto put = [&](int byte) { return --file->count >= 0 ? 0xff & (*file->next++ = (char)byte) : c("_flsbuf").call<int>(byte, file); };
    auto get = [&] { return --file->count >= 0 ? 0xff & *file->next++ : c("_filbuf").call<int>(file); };
    for (int i = 0; i < 10000; i++) if (put(i * 7) != (i * 7 & 0xff)) out("putc %d", i);
    out("%ld", c("ftell").call<long>(file));
    c("fputs").call<int>("Ende", file);
    int moved = c("fseek").call<int>(file, 0L, 0);
    out("%d %ld", moved, c("ftell").call<long>(file));
    int wrong = 0;
    for (int i = 0; i < 10000; i++) wrong += get() != (i * 7 & 0xff);
    out("%d %ld", wrong, c("ftell").call<long>(file));
    int one = get();
    c("ungetc").call<int>(one, file);
    char rest[10] = {};
    size_t read = c("fread").call<size_t>(rest, (size_t)1, (size_t)9, file);
    out("%c %d %s", one, (int)read, rest);
    one = get();
    out("%d %d", one, c("feof").call<int>(file) != 0);
    int closed = c("fclose").call<int>(file);
    out("%d %d", closed, c("remove").call<int>("cpp2013.tmp"));
}

static void single() {
    start("einzeln");
    for (const char* name : {"_Eps", "_LEps", "_LZero", "_Inf", "_LInf", "_Hugeval", "_Denorm", "_LDenorm"}) out("%s %.17g", name, f(name).place ? *(double*)f(name).place : 0);
    for (const char* name : {"_FEps", "_FInf", "_FDenorm"}) out("%s %.9g", name, f(name).place ? *(float*)f(name).place : 0);
    const double values[] = {0, 1, -3.5, 1e300, 1e-300, 5e-324, HUGE_VAL, NAN};
    for (double value : values) for (long power : {0L, 3L, -3L, 100L, -100L, 3000L, -3000L}) {
        double x = value;
        float y = fabs(value) > 1e38 ? 1e38f : (float)value;
        int kind = f("_Dscale").call<short>(&x, power), kind_float = f("_FDscale").call<short>(&y, power);
        out("%d %.17g %d %.9g", kind, x, kind_float, y);
    }
    size_t a[2] = {0x1111, 7}, b[2] = {9, 9}, first[4] = {(size_t)a, 0, 3, 4}, second[4] = {(size_t)b, 0, 7, 8};
    f("??0_Container_base12@std@@QEAA@AEBU01@@Z").call<L>(b, a), out("%d %d", (int)b[0], (int)b[1]);
    a[0] = (size_t)first, b[0] = (size_t)second;
    out("%d", (int)(f("?_Getpfirst@_Container_base12@std@@QEBAPEAPEAU_Iterator_base12@2@XZ").call<size_t>(a) - (size_t)first));
    f("?_Swap_all@_Container_base12@std@@QEAAXAEAU12@@Z").call<void>(a, b);
    out("%d %d %d %d", a[0] == (size_t)second, b[0] == (size_t)first, first[0] == (size_t)b, second[0] == (size_t)a);
    size_t iterator[2] = {(size_t)first, 0};
    first[1] = (size_t)iterator;
    f("?_Orphan_all@_Container_base12@std@@QEAAXXZ").call<void>(b), out("%d %d", iterator[0] != 0, first[1] != 0);
    alignas(16) char text[64] = "1.25abc";
    char* end = nullptr;
    int error = 5;
    double number = f("_Stodx").call<double>(text, &end, 2L, &error);
    out("%.17g %d %d", number, (int)(end - text), error);
    out("Datum %d", f("_Getdateorder").call<int>());
    out("%d", f("?_Getcat@facet@locale@std@@SA_KPEAPEBV123@PEBV23@@Z").call<int>(none, none));
}

int main(int count, char** arguments) {
    setvbuf(stdout, nullptr, _IONBF, 0);
    show_now = count > 1 && !strcmp(arguments[1], "zeigen");
    // "cpp2013 zeigen msvcp110" fragt die von 2012.
    library = LoadLibraryA(count > 2 ? arguments[2] : "msvcp120.dll");
    HMODULE c_library = LoadLibraryA(count > 2 ? "msvcr110.dll" : "msvcr120.dll");
    if (!library || !c_library) return puts("Bibliothek fehlt"), 2;
    auto handler = +[](const wchar_t*, const wchar_t*, const wchar_t*, unsigned, uintptr_t) {};
    ((L(__cdecl*)(L))GetProcAddress(c_library, "_set_invalid_parameter_handler"))((L)handler);
    write_numbers<char>(), write_numbers<wchar_t>(), padded<char>(), padded<wchar_t>(), read_numbers<char>(), read_numbers<wchar_t>();
    read_text<char>(), read_text<wchar_t>(), own_buffer(), times<char>(), times<wchar_t>(), regions(), errors(), folders(), threads(), files(c_library), single();

    if (count < 2) {
        FILE* file = fopen("cpp2013.txt", "wb");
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
    fprintf(stderr, "C++ 2013: %d falsch\n", wrong);
    return wrong ? 1 : 0;
}
