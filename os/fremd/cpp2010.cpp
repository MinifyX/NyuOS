// SPDX-License-Identifier: GPL-2.0-or-later
// Prüft msvcp100.dll. Kopfdateien von Visual C++ 2010 gibt es hier nicht, deshalb stehen die Klassen unten selbst, so
// wie der Compiler sie sehen muss, damit Aufbau und Namen stimmen. Mit -DV90 entsteht dasselbe für msvcp90.dll von
// Visual C++ 2008. Deren Ausgabe ist das Soll in cpp2010.txt, `v100` markiert, was es erst danach gab.
#include <windows.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <vcruntime_exception.h>
#undef min
#undef max
#pragma vtordisp(off)
#define IMPORT extern __declspec(dllimport)

namespace std {
typedef long long streamsize;
template <class E> struct char_traits { typedef unsigned short Int; };
template <> struct char_traits<char> { typedef int Int; };
template <class E> class allocator {};

template <class E, class T = char_traits<E>, class A = allocator<E>> class basic_string {
public:
#ifdef V90
    size_t before = 0;
#endif
    union { E here[16 / sizeof(E)]; E *there; };
    size_t size, room;
#ifndef V90
    size_t behind = 0;
#endif
    basic_string(const E *text) : size(0), room(16 / sizeof(E) - 1) {
        while (text[size]) here[size] = text[size], size++;
        here[size] = 0;
    }
    basic_string() : basic_string(here) {}
    const E *c_str() const { return room >= 16 / sizeof(E) ? there : here; }
};
typedef basic_string<char> string;

class runtime_error : public exception { using exception::exception; };
template <class S> class fpos { public: long long off, at; int state; };
template <class E, class T> class basic_streambuf;
template <class E, class T> class basic_ostream;
template <class E> class numpunct;

class locale {
public:
    class id { public: size_t number; operator size_t(); };
    class facet {
        friend class locale;
        size_t users;
    public:
        void _Incref();
        facet *_Decref();
    protected:
        facet(size_t users = 0) : users(users) {}
        virtual ~facet() {}
    };
    class _Locimp : public facet {
    protected:
        ~_Locimp();
    private:
        friend class locale;
        _Locimp(const _Locimp &);
        void _Addfac(facet *, size_t);
        facet **facets; size_t count; int kinds; bool open; size_t name[5];
    };
    _Locimp *set;
    locale(_Locimp *set) : set(set) {}
    locale(const locale &from) : set(from.set) { set->_Incref(); }
    ~locale() { if (facet *old = set->_Decref()) delete old; }
    template <class F> locale(const locale &from, F *facet) : set(new _Locimp(*from.set)) {
        set->_Addfac(facet, F::id);
#ifdef V90
        set->_Incref(); // Hier darf es nie frei werden, denn msvcr90.dll hat einen anderen Heap als dieses Programm.
#endif
    }
    static const locale &classic();
};

class ios_base {
public:
    virtual ~ios_base();
    void setstate(int state, bool again = false);
    void clear(int state, bool again = false);
    int state_() const { return state; }
    void except_(int value) { except = value; }
    void flags_(int value) { flags = value; }
    void precision_(streamsize value) { precision = value; }
    void width_(streamsize value) { width = value; }
protected:
    ios_base();
private:
    size_t standard; int state, except, flags; streamsize precision, width; void *slots, *calls, *region;
};
template <class E, class T> class basic_ios : public ios_base {
public:
    virtual ~basic_ios();
    locale imbue(const locale &);
    basic_streambuf<E, T> *rdbuf() const;
    E widen(char) const;
    void clear(int state, bool again = false);
protected:
    basic_ios();
    void init(basic_streambuf<E, T> *, bool);
private:
    void *buffer, *tie; E fill;
};
template <class E, class T> class basic_streambuf {
public:
    typedef typename T::Int Int;
    virtual ~basic_streambuf();
    int pubsync();
    Int sputc(E);
    streamsize sputn(const E *, streamsize);
protected:
    basic_streambuf();
    void setg(E *, E *, E *);
    void setp(E *, E *);
#ifdef V90
public:
    void _Lock();
    void _Unlock();
protected:
#else
public:
    virtual void _Lock();
    virtual void _Unlock();
protected:
#endif
    virtual Int overflow(Int);
    virtual Int pbackfail(Int);
    virtual streamsize showmanyc();
    virtual Int underflow();
    virtual Int uflow();
    virtual streamsize xsgetn(E *, streamsize);
#ifdef V90
    virtual streamsize _Xsgetn_s(E *, size_t, streamsize);
#endif
    virtual streamsize xsputn(const E *, streamsize);
    virtual fpos<int> seekoff(long long, int, int);
    virtual fpos<int> seekpos(fpos<int>, int);
    virtual basic_streambuf *setbuf(E *, streamsize);
    virtual int sync();
    virtual void imbue(const locale &);
public:
    void *mutex_; E *first[2]; E **ifirst[2]; E *next[2]; E **inext[2]; int count[2]; int *icount[2]; void *region;
};
template <class E, class T> class basic_ostream : virtual public basic_ios<E, T> {
public:
    explicit basic_ostream(basic_streambuf<E, T> *, bool = false);
    virtual ~basic_ostream();
    basic_ostream &operator<<(int);
    basic_ostream &operator<<(unsigned long long);
    basic_ostream &operator<<(double);
    basic_ostream &operator<<(bool);
    basic_ostream &operator<<(const void *);
    basic_ostream &put(E);
    basic_ostream &write(const E *, streamsize);
    basic_ostream &flush();
};
template <class E, class T> class basic_istream : virtual public basic_ios<E, T> {
public:
    explicit basic_istream(basic_streambuf<E, T> *, bool = false);
    virtual ~basic_istream();
    basic_istream &operator>>(int &);
    basic_istream &operator>>(double &);
    basic_istream &operator>>(bool &);
    basic_istream &getline(E *, streamsize, E);
    streamsize gcount() const;
private:
    streamsize got;
};
template <class E, class T> class basic_iostream : public basic_istream<E, T>, public basic_ostream<E, T> {
public:
    explicit basic_iostream(basic_streambuf<E, T> *);
    virtual ~basic_iostream();
};
IMPORT basic_ostream<char, char_traits<char>> cout;
IMPORT basic_ostream<wchar_t, char_traits<wchar_t>> wcout;

template <> class numpunct<char> : public locale::facet {
public:
    __declspec(dllimport) static locale::id id;
protected:
    virtual char do_decimal_point() const { return ','; }
    virtual char do_thousands_sep() const { return '.'; }
    virtual string do_grouping() const { return "\3"; }
    virtual string do_falsename() const { return "nein"; }
    virtual string do_truename() const { return "ja"; }
};
template <class T> struct numeric_limits {
    static T max(); static T min(); static T epsilon(); static T infinity(); static T quiet_NaN(); static T denorm_min();
    __declspec(dllimport) static const int digits, digits10;
};
class _Mutex {
public:
    _Mutex(); ~_Mutex(); void _Lock(); void _Unlock();
private:
    void *section;
};
#ifndef V90
class error_category {
public:
    virtual ~error_category();
    virtual const char *name() const;
    virtual string message(int) const;
};
const error_category &generic_category();
const error_category &iostream_category();
const error_category &system_category();
struct error_code { int value; const error_category *category; };
class system_error : public runtime_error { public: error_code code; };
#endif
}
using namespace std;

static char result[30000];
static size_t used;
static void out(const char *format, ...) {
    va_list values;
    va_start(values, format);
    used += vsnprintf(result + used, sizeof result - used, format, values);
    va_end(values);
}

typedef char_traits<char> Traits;
/// Schreibt in ein Feld und merkt sich, welche virtuellen Funktionen gerufen wurden.
struct Buffer : basic_streambuf<char, Traits> {
    char text[4000], input[80], calls[200];
    size_t used = 0;
    Buffer(const char *from = "") {
        calls[0] = 0;
        strcpy(input, from);
        setg(input, input, input + strlen(input));
    }
    void call(const char *name) { if (strlen(calls) < 180) strcat(calls, name); }
    int overflow(int c) override { call("o"); if (c != -1 && used < 3999) text[used++] = (char)c; return 0; }
    int underflow() override { call("u"); return -1; }
    int sync() override { call("s"); return 0; }
    void imbue(const locale &) override { call("i"); }
    streamsize xsputn(const char *from, streamsize count) override {
        call("x");
        for (streamsize i = 0; i < count; i++) text[used++] = from[i];
        return count;
    }
    void show(const char *title) { text[used] = 0; out("%s: [%s] %s\n", title, text, calls); used = 0; calls[0] = 0; }
};
typedef basic_ostream<char, Traits> Out;
typedef basic_istream<char, Traits> In;
typedef basic_iostream<char, Traits> Both;

static void numbers() {
    Buffer buffer;
    Out stream(&buffer);
    double values[] = {0, -0.0, 1, 0.1, 1234567.891, 1e20, 5e-324, 1.0 / 3};
    int flags[] = {1, 0x201, 0x401, 0x801 | 8, 0x805 | 8, 0x1001, 0x2001, 0x31, 0x4001};
    int precisions[] = {0, 3, 12}, sides[] = {0x40, 0x80, 0x100};
    for (int flag : flags) for (int precision : precisions) {
        stream.flags_(flag);
        stream.precision_(precision);
        for (double value : values) (stream << value).put(' ');
        stream << 1234567 << -5 << true << 0xffffffffffffffffull;
        char title[30];
        sprintf(title, "%x/%d", flag, precision);
        buffer.calls[0] = 0;
        buffer.show(title);
    }
    for (int side : sides) {
        stream.flags_(side | 0x201);
        stream.width_(9);
        stream << -42;
        stream.put('|');
        buffer.calls[0] = 0;
        buffer.show("breit");
    }
}
static void facets() {
    Buffer buffer("1.234.567 3,25 ja nein 12 x");
    Both both(&buffer);
    { locale own(locale::classic(), new numpunct<char>); both.imbue(own); }
    both << 1234567 << 2.5;
    both.flags_(0x4201);
    both << true << false;
    buffer.show("eigene Facette");
    int whole = 0; double part = 0; bool yes = false, no = true; int fine = 0, bad = 7;
    both >> whole >> part >> yes >> no >> fine;
    out("gelesen: %d %g %d %d %d Zustand %d\n", whole, part, yes, no, fine, both.state_());
    both >> bad;
    out("danach Zustand %d\n", both.state_());
    both.clear(0);
    both.imbue(locale::classic());
    both << 1234567;
    both.flush();
    buffer.show("wieder C");
}
static void reading() {
    Buffer buffer("eins;zwei;;  17 0x1f -8 1e3 99999999999 ");
    In in(&buffer);
    char line[20];
    for (int i = 0; i < 3; i++) {
        in.getline(line, 20, ';');
        out("Zeile [%s] %lld\n", line, in.gcount());
    }
    int value; double part;
    in >> value; out("%d %d\n", value, in.state_());
    in.flags_(1); in >> value; out("%d %d\n", value, in.state_());
    in >> value; out("%d %d\n", value, in.state_());
    in >> part; out("%g %d\n", part, in.state_());
    in.flags_(0x201); value = 5; in >> value; out("Zustand %d\n", in.state_());
    buffer.show("Aufrufe");
}
static void failures() {
    Buffer buffer;
    Out *stream = new Out(&buffer);
    stream->except_(4);
    for (int kind = 0; kind < 3; kind++) {
        try { stream->clear(4); out("kein Fehler\n"); }
        catch (const runtime_error &error) { out("runtime_error %s\n", strncmp(error.what(), "ios_base::badbit set", 20) ? error.what() : "badbit"); }
        stream->except_(0);
        stream->clear(0);
        stream->except_(4);
    }
#ifdef V90
    stream->~Out();
#else
    delete stream;
#endif
    out("geloescht\n");
#ifndef V90
    Out other(&buffer);
    other.except_(2);
    try { other.clear(2); }
    catch (const system_error &error) {
        out("v100 %s, %d %s %d\n", error.what(), error.code.value, error.code.category->name(), error.code.category == &iostream_category());
    }
    const error_category *kinds[] = {&generic_category(), &iostream_category(), &system_category()};
    for (const error_category *kind : kinds)
        out("v100 %s: %s, %s\n", kind->name(), kind->message(1).c_str(), kind->message(2).c_str());
#endif
}
static void single() {
    typedef numeric_limits<double> D; typedef numeric_limits<int> I; typedef numeric_limits<float> F;
    typedef numeric_limits<unsigned char> C; typedef numeric_limits<long long> L;
    out("%d %d %d %d %d %d %d %d\n", D::digits, D::digits10, I::digits, I::digits10, F::digits, F::digits10, C::digits, L::digits10);
    out("%g %g %g %g %g %g\n", D::max(), D::min(), D::epsilon(), D::infinity(), D::quiet_NaN(), D::denorm_min());
    out("%g %g %g %g\n", F::max(), F::min(), F::epsilon(), F::denorm_min());
    out("%d %d %d %d %lld %lld\n", I::max(), I::min(), C::max(), C::min(), L::max(), L::min());
    _Mutex mutex;
    mutex._Lock(); mutex._Lock(); mutex._Unlock(); mutex._Unlock();
    out("Groessen %d %d %d %d\n", (int)sizeof(Out), (int)sizeof(In), (int)sizeof(Both), (int)sizeof(basic_streambuf<char, Traits>));
    fflush(stdout);
    cout << 42;
    cout.put('\n');
    cout.flush();
    wcout << 43;
    wcout.put(L'\n');
    wcout.flush();
}
int main(int count, char **) {
    numbers();
    facets();
    reading();
    failures();
    single();
    if (count < 2) return fwrite(result, 1, used, stdout) == used ? 0 : 1;
    HRSRC place = FindResourceW(nullptr, MAKEINTRESOURCEW(1), MAKEINTRESOURCEW(10));
    const char *wanted = (const char *)LockResource(LoadResource(nullptr, place));
    size_t size = SizeofResource(nullptr, place), at = 0;
    int wrong = 0;
    for (char *line = strtok(result, "\n"); line; line = strtok(nullptr, "\n")) {
        if (!strncmp(line, "v100", 4)) continue;
        size_t end = at;
        while (end < size && wanted[end] != '\n') end++;
        if (end - at != strlen(line) || memcmp(line, wanted + at, end - at)) {
            printf("ist:  %s\nsoll: %.*s\n", line, (int)(end - at), wanted + at);
            wrong++;
        }
        at = end + 1;
    }
    if (at < size) wrong++;
    fprintf(stderr, "C++ 2010: %d falsch\n", wrong);
    return wrong ? 1 : 0;
}
