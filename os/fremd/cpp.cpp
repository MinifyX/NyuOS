// SPDX-License-Identifier: GPL-2.0-or-later
// Vergleicht unsere C++-Bibliothek (msvcp140) mit der von Windows. Ohne Argument schreibt das Programm seine Ergebnisse
// nach cpp.txt, das passiert einmal auf einem echten Windows. "cpp pruefen" vergleicht mit dem, was es davon enthält,
// "cpp zeigen" schreibt die Ergebnisse auf den Bildschirm.
//
// Übersetzt mit Microsofts Compiler, siehe README.md.
#define _SILENCE_ALL_CXX17_DEPRECATION_WARNINGS
#define _SILENCE_EXPERIMENTAL_FILESYSTEM_DEPRECATION_WARNING
#include <windows.h>
#include <algorithm>
#include <any>
#include <bitset>
#include <charconv>
#include <chrono>
#include <cmath>
#include <codecvt>
#include <complex>
#include <condition_variable>
#include <cstdio>
#include <experimental/filesystem>
#include <filesystem>
#include <format>
#include <fstream>
#include <functional>
#include <future>
#include <iomanip>
#include <iostream>
#include <iterator>
#include <limits>
#include <locale>
#include <memory>
#include <mutex>
#include <new>
#include <ppltasks.h>
#include <random>
#include <regex>
#include <shared_mutex>
#include <sstream>
#include <stdexcept>
#include <string>
#include <system_error>
#include <thread>
#include <vector>
using namespace std;

static string result, part;
static int number;
static bool show_now;
static void out(const char* format, ...) {
    char text[4096];
    va_list values;
    va_start(values, format);
    vsnprintf(text, sizeof text, format, values);
    va_end(values);
    char line[4200];
    sprintf_s(line, "%s %d: %s\n", part.c_str(), ++number, text);
    result += line;
    if (show_now) fputs(line, stdout);
}
static void start(const char* name) {
    part = name;
    number = 0;
}
template <class C> static string show(const basic_string<C>& text) {
    string shown;
    for (C c : text) {
        unsigned code = sizeof(C) == 1 ? (unsigned char)c : (unsigned)c;
        if (code >= 32 && code < 127) {
            shown += (char)code;
        } else {
            char hex[16];
            sprintf_s(hex, "<%x>", code);
            shown += hex;
        }
    }
    return shown;
}
template <class C> static const char* s(const basic_string<C>& text) {
    static string kept[4];
    static int at;
    at = (at + 1) % 4;
    kept[at] = show(text);
    return kept[at].c_str();
}
template <class C> static basic_string<C> w(const char* text) {
    return basic_string<C>(text, text + strlen(text));
}

// ---- Zahlen ----

template <class C> static void write_integers() {
    start(sizeof(C) == 1 ? "ganz" : "ganz breit");
    const ios_base::fmtflags bases[] = {ios::dec, ios::oct, ios::hex, {}}, sides[] = {ios::left, ios::right, ios::internal, {}};
    for (auto base : bases) for (auto side : sides) for (int more = 0; more < 8; ++more) {
        basic_ostringstream<C> o;
        o.flags(base | side);
        if (more & 1) o.setf(ios::showbase);
        if (more & 2) o.setf(ios::showpos);
        if (more & 4) o.setf(ios::uppercase);
        o.fill(C('*'));
        auto put = [&](auto value) { o << setw(12) << value << C('|'); };
        put(0), put(-1), put(1234567), put((short)-5), put((unsigned short)60000), put(4000000000u), put(-9000000000LL);
        put(18000000000000000000ULL), put(42L), put(42UL), put(true);
        out("%s", s(o.str()));
    }
    basic_ostringstream<C> o;
    o << boolalpha << true << false << setw(8) << true << left << setw(8) << false << C('|') << (void*)0x1234abcd << C('|') << setw(20)
      << (void*)0 << C('|') << nullptr;
    out("%s %d", s(o.str()), (int)o.width());
}
template <class C> static void write_floats() {
    start(sizeof(C) == 1 ? "komma" : "komma breit");
    const double values[] = {0.0, -0.0, 1.0, -1.5, 3.14159265358979, 1e10, 1.5e-7, 123456789.125, 1e300, 5e-324, 0.1, 2.5, 999999.5,
        numeric_limits<double>::infinity(), -numeric_limits<double>::infinity(), numeric_limits<double>::quiet_NaN()};
    const ios_base::fmtflags notations[] = {{}, ios::fixed, ios::scientific, ios::fixed | ios::scientific};
    for (auto notation : notations) for (int precision : {-1, 0, 1, 6, 17, 40}) for (int more = 0; more < 4; ++more) {
        basic_ostringstream<C> o;
        o.setf(notation, ios::floatfield);
        if (more & 1) o << showpoint << showpos;
        if (more & 2) o << uppercase << internal;
        o << setprecision(precision) << setfill(C('_'));
        for (double value : values) if (notation != ios::fixed || abs(value) < 1e20 || isinf(value)) o << setw(14) << value << C('|');
        o << 1.1f << C('|') << 2.25L;
        out("%s", s(o.str()));
    }
}
template <class C> struct Dots : numpunct<C> {
    string groups;
    explicit Dots(string groups) : groups(groups) {}
    C do_decimal_point() const override { return C(','); }
    C do_thousands_sep() const override { return C('.'); }
    string do_grouping() const override { return groups; }
    basic_string<C> do_truename() const override { return w<C>("wahr"); }
    basic_string<C> do_falsename() const override { return w<C>("falsch"); }
};
template <class C> static void grouped() {
    start(sizeof(C) == 1 ? "gruppen" : "gruppen breit");
    for (string groups : {"\3", "\3\2", "\1\2\3", "\3\177", "\177", ""}) {
        locale region(locale::classic(), new Dots<C>(groups));
        basic_ostringstream<C> o;
        o.imbue(region);
        o << 1234567890 << C('|') << -1234567.891 << C('|') << fixed << 9876543.21 << C('|') << 12 << C('|') << boolalpha << true << false;
        o << C('|') << hex << showbase << 0xabcdef12 << C('|') << dec << internal << setfill(C('0')) << setw(20) << -1234567 << C('|') << 1e15;
        out("%s", s(o.str()));
        for (const char* text : {"1.234.567", "12.34.567", "1234567", "1.23", ".123", "1..234", "1.234.", "1.234,5", "12.345.678,25x", "wahr", "falsch", "fa"}) {
            basic_istringstream<C> i(w<C>(text));
            i.imbue(region);
            int whole = -7;
            i >> whole;
            int first = i.rdstate();
            basic_istringstream<C> j(w<C>(text));
            j.imbue(region);
            double real = -7;
            j >> real;
            basic_istringstream<C> k(w<C>(text));
            k.imbue(region);
            bool truth = false;
            k >> boolalpha >> truth;
            out("%s: %d %d, %g %d, %d %d", text, whole, first, real, j.rdstate(), truth, k.rdstate());
        }
    }
}
template <class T, class C> static void read_as(const char* text, ios_base::fmtflags base) {
    basic_istringstream<C> i(w<C>(text));
    i.setf(base, ios::basefield);
    T value = T(77);
    i >> value;
    int state = i.rdstate();
    i.clear();
    basic_string<C> rest;
    getline(i, rest);
    ostringstream o;
    o.imbue(locale::classic());
    o << setprecision(17) << +value;
    out("%s -> %s %d [%s]", text, o.str().c_str(), state, s(rest));
}
template <class C> static void read_numbers() {
    start(sizeof(C) == 1 ? "lesen" : "lesen breit");
    for (const char* text : {"0", "42", "-42", "+17", "  99 x", "0x1F", "0X", "0xg", "017", "089", "ff", "-", "", "abc", "2147483647", "2147483648",
        "-2147483648", "-2147483649", "4294967295", "4294967296", "-1", "65535", "65536", "-32769", "9223372036854775808", "18446744073709551615",
        "18446744073709551616", "99999999999999999999999999999999999999999999", "000000000000000000000000000000000000000000012", "1 2", "1,5"}) {
        for (auto base : {ios::dec, ios::oct, ios::hex, ios_base::fmtflags{}}) {
            read_as<int, C>(text, base);
            read_as<unsigned, C>(text, base);
        }
        read_as<short, C>(text, ios::dec), read_as<unsigned short, C>(text, ios::dec), read_as<long long, C>(text, ios::dec);
        read_as<unsigned long long, C>(text, ios::dec), read_as<bool, C>(text, ios::dec), read_as<long, C>(text, ios::dec);
    }
    for (const char* text : {"0", "1.5", "-2.25e3x", ".5", "5.", ".", "1e", "1e+", "1e5", "1E-5", "1e400", "-1e400", "1e-400", "0x1.8p3", "inf", "nan", "1.2.3", "000.0001",
        "123456789012345678901234567890", "0.1", "3.4e39", "1e-46", "+7", "- 7", "12e", "0.000000000000000000000000000000000000000000000001234"}) {
        read_as<double, C>(text, ios::dec), read_as<float, C>(text, ios::dec), read_as<long double, C>(text, ios::dec);
    }
    for (const char* text : {"true", "false", "tru", "truex", "1", "f"}) {
        basic_istringstream<C> i(w<C>(text));
        bool value = true;
        i >> boolalpha >> value;
        out("%s: %d %d", text, value, i.rdstate());
    }
    for (const char* text : {"1234", "0x1234", "00000000DEADBEEF", "x"}) {
        basic_istringstream<C> i(w<C>(text));
        void* value = nullptr;
        i >> value;
        out("%s: %p %d", text, value, i.rdstate());
    }
}
static void convert() {
    start("umwandeln");
    auto attempt = [](const char* name, auto work) {
        try {
            ostringstream o;
            o << setprecision(17) << work();
            out("%s = %s", name, o.str().c_str());
        } catch (const exception& e) {
            out("%s: %s %s", name, typeid(e).name(), e.what());
        }
    };
    attempt("stoi", [] { return stoi("  -12x"); });
    attempt("stoi x", [] { return stoi("x"); });
    attempt("stoi gross", [] { return stoi("99999999999"); });
    attempt("stoull", [] { return stoull("0xffffffffffffffff", nullptr, 0); });
    attempt("stod", [] { return stod("1.25e3"); });
    attempt("stod gross", [] { return stod("1e999"); });
    attempt("stof", [] { return stof("0.1"); });
    attempt("stold", [] { return stold(L"2.5"); });
    attempt("to_string", [] { return to_string(1.0 / 3) + to_string(-7LL); });
    char buffer[64];
    for (double value : {0.1, 1e23, 123456.0, 5e-324}) {
        auto end = to_chars(buffer, buffer + sizeof buffer, value).ptr;
        out("%s", string(buffer, end).c_str());
    }
    out("%s", format("{:>8}|{:08.3f}|{:#x}|{:L}|{}", "rechts", 3.14159, 255, 1234567, true).c_str());
}

// ---- Ströme ----

template <class C> static void read_text() {
    start(sizeof(C) == 1 ? "text" : "text breit");
    auto text = w<C>("  eins zwei\tdrei\nvier  f\n\nende");
    basic_istringstream<C> i(text);
    basic_string<C> word, line;
    i >> word;
    out("%s %d %d", s(word), (int)i.gcount(), (int)i.tellg());
    getline(i, line);
    out("[%s] %d", s(line), i.rdstate());
    C c = 0;
    i.get(c);
    out("%c %d %d", (char)c, (int)i.gcount(), (int)i.peek());
    i.putback(c);
    i.unget();
    out("%d %d", i.rdstate(), (int)i.tellg());
    i.clear();
    C place[8] = {};
    i.read(place, 5);
    out("[%s] %d %d", s(basic_string<C>(place, 5)), (int)i.gcount(), i.rdstate());
    out("%d [%s]", (int)i.readsome(place, 3), s(basic_string<C>(place, 3)));
    i.getline(place, 8);
    out("[%s] %d %d", s(basic_string<C>(place)), (int)i.gcount(), i.rdstate());
    i.getline(place, 3);
    out("[%s] %d %d", s(basic_string<C>(place)), (int)i.gcount(), i.rdstate());
    i.clear();
    i.ignore(100, C('d'));
    out("%d %d %d", (int)i.gcount(), (int)i.tellg(), i.rdstate());
    i >> ws >> c;
    i.ignore(5);
    out("%c %d %d", (char)c, (int)i.gcount(), i.rdstate());
    out("%d", (int)i.tellg());
    i.clear();
    i.seekg(-3, ios::end);
    out("%d %c", (int)i.tellg(), (char)i.get());
    i.seekg(2).get(place, 8, C('z'));
    out("[%s] %d", s(basic_string<C>(place)), i.rdstate());
    i.seekg(1000);
    out("%d %d", i.rdstate(), (int)i.tellg());
    i.clear();
    i.seekg(0);
    i >> setw(3) >> word;
    i >> noskipws >> c;
    out("%s [%c] %d", s(word), (char)c, i.rdstate());
    basic_ostringstream<C> copy;
    copy << i.rdbuf();
    out("[%s] %d", s(copy.str()), i.rdstate());
    copy << i.rdbuf();
    out("%d", copy.rdstate());

    basic_stringstream<C> both;
    both << w<C>("abc") << 12 << C(' ') << 3.5;
    both.seekp(1);
    both.put(C('X')).write(w<C>("YZ").c_str(), 1);
    out("[%s] %d", s(both.str()), (int)both.tellp());
    both.str(w<C>("7 8 neun"));
    int a = 0, b = 0, d = 5;
    both >> a >> b >> d;
    out("%d %d %d %d %d %d", a, b, d, both.good(), both.fail(), !both);
    basic_ostringstream<C> wide;
    wide << setfill(C('.')) << setw(6) << w<C>("ab") << left << setw(6) << w<C>("cd").c_str() << setw(3) << C('e') << setw(2) << w<C>("lang") << endl << ends;
    out("[%s]", s(wide.str()));

    // Ausnahmen, Verschieben, Einstellungen übernehmen
    for (int kind : {ios::eofbit, ios::failbit, ios::badbit, ios::eofbit | ios::failbit}) {
        basic_istringstream<C> bad(w<C>("x"));
        try {
            bad.exceptions(kind);
            int value;
            bad >> value;
            bad.clear();
            bad.ignore(9);
            bad.setstate(ios::badbit);
            out("nichts %d", bad.rdstate());
        } catch (const ios_base::failure& e) {
            out("%s | %s %d %d", e.what(), e.code().category().name(), e.code().value(), bad.rdstate());
        }
    }
    basic_ostringstream<C> one, two;
    one << hex << setprecision(3) << setfill(C('#'));
    one.iword(ios_base::xalloc() * 0 + 3) = 5;
    two.copyfmt(one);
    two << 255 << setw(8) << 1.23456;
    out("%s %d", s(two.str()), (int)two.iword(3));
    basic_ostringstream<C> moved(move(two));
    moved << C('!') << 16;
    swap(moved, one);
    out("%s", s(one.str()));
    basic_istringstream<C> list(w<C>("1 2 3 4"));
    int sum = 0;
    for (istream_iterator<int, C> at(list), end; at != end; ++at) sum += *at;
    out("%d %d", sum, list.rdstate());
}
static int event_log;
static void on_event(ios_base::event event, ios_base&, int index) {
    event_log = event_log * 10 + (int)event * 3 + index;
}
static void stream_events() {
    start("ereignisse");
    {
        ostringstream o, p;
        o.register_callback(on_event, 1);
        o.register_callback(on_event, 2);
        o.imbue(locale::classic());
        p.copyfmt(o);
    }
    out("%d", event_log);
    ostringstream tied;
    istringstream i("x y");
    out("%d %d %d", i.tie() == nullptr, cin.tie() == &cout, cerr.tie() == &cout);
    out("%d %d", (cerr.flags() & ios::unitbuf) != 0, (clog.flags() & ios::unitbuf) != 0);
    i.tie(&tied);
    char c;
    i >> c;
    out("%c %d", c, ios_base::sync_with_stdio(true));
}
static void files() {
    start("dateien");
    {
        ofstream o("cpp-a.tmp");
        o << "eins\nzwei\n" << 3 << endl;
        out("%d %d", o.is_open(), (int)o.tellp());
    }
    {
        ofstream o("cpp-a.tmp", ios::app);
        o << "vier\n";
    }
    fstream f("cpp-a.tmp", ios::in | ios::out | ios::binary);
    string line;
    while (getline(f, line)) out("%s %d", s(line), (int)f.tellg());
    out("%d", f.rdstate());
    f.clear();
    f.seekp(2);
    f << "XY";
    f.seekg(0);
    getline(f, line);
    out("%s", s(line));
    f.seekg(-6, ios::end);
    out("%d %d", (int)f.tellg(), (int)f.get());
    f.close();
    out("%d %d", f.is_open(), f.rdstate());
    ifstream missing("gibt-es-nicht.tmp");
    out("%d %d", missing.is_open(), missing.rdstate());
    ofstream again("cpp-a.tmp", ios::out | ios::_Noreplace);
    out("%d", again.is_open());
    {
        wofstream o("cpp-b.tmp", ios::binary);
        o.imbue(locale(locale::classic(), new codecvt_utf8<wchar_t>));
        o << L"Grüße €" << L" 日本" << 12;
        out("%d", o.rdstate());
    }
    ifstream bytes("cpp-b.tmp", ios::binary);
    out("%s", s(string(istreambuf_iterator<char>(bytes), {})));
    bytes.close();
    wifstream back("cpp-b.tmp", ios::binary);
    back.imbue(locale(locale::classic(), new codecvt_utf8<wchar_t>));
    wstring all((istreambuf_iterator<wchar_t>(back)), {});
    out("%s", s(all));
    back.close();
    {
        wofstream o("cpp-b.tmp");
        o << L"schmal " << 5 << L" \u00e4";
        out("%d", o.rdstate());
        o << L" \u20ac";
        o.flush();
        out("%d", o.rdstate());
    }
    ifstream large("cpp-b.tmp", ios::ate);
    out("%d", (int)large.tellg());
    large.close();
    {
        ofstream o("cpp-c.tmp", ios::binary);
        for (int i = 0; i < 20000; ++i) o << i << ' ';
    }
    ifstream many("cpp-c.tmp", ios::binary);
    long long sum = 0;
    for (int value; many >> value;) sum += value;
    out("%lld", sum);
    many.close();
    remove("cpp-a.tmp"), remove("cpp-b.tmp"), remove("cpp-c.tmp");
}
static void folders() {
    start("ordner");
    namespace now = filesystem;
    namespace old = experimental::filesystem;
    error_code error;
    now::remove_all("cpp-ordner", error);
    out("%d", now::create_directories("cpp-ordner/a/b"));
    out("%d", now::create_directory("cpp-ordner/a"));
    ofstream("cpp-ordner/a/x.txt") << "hallo";
    ofstream("cpp-ordner/y.txt") << "du";
    vector<string> names;
    for (auto& entry : now::recursive_directory_iterator("cpp-ordner")) names.push_back(entry.path().generic_string() + (entry.is_directory() ? "/" : ""));
    sort(names.begin(), names.end());
    for (auto& name : names) out("%s", name.c_str());
    out("%d %d %d", (int)now::file_size("cpp-ordner/a/x.txt"), now::exists("cpp-ordner/z"), (int)now::status("cpp-ordner/z").type());
    names.clear();
    for (auto& entry : old::directory_iterator("cpp-ordner")) names.push_back(entry.path().generic_string() + (old::is_directory(entry.status()) ? "/" : ""));
    sort(names.begin(), names.end());
    for (auto& name : names) out("%s", name.c_str());
    out("%d %d %d", old::create_directory("cpp-ordner/neu"), old::create_directory("cpp-ordner/neu"), (int)old::file_size("cpp-ordner/y.txt"));
    out("%d %d", old::copy_file("cpp-ordner/y.txt", "cpp-ordner/k.txt"), old::equivalent("cpp-ordner/y.txt", "cpp-ordner/a/../y.txt"));
    out("%d", old::equivalent("cpp-ordner/y.txt", "cpp-ordner/k.txt"));
    old::resize_file("cpp-ordner/k.txt", 10);
    old::rename("cpp-ordner/k.txt", "cpp-ordner/l.txt");
    out("%d %d %d", (int)old::file_size("cpp-ordner/l.txt"), old::exists("cpp-ordner/k.txt"), (int)old::status("cpp-ordner/l.txt").permissions());
    auto time = chrono::system_clock::from_time_t(1000000000);
    old::last_write_time("cpp-ordner/l.txt", time);
    out("%lld", (long long)chrono::system_clock::to_time_t(old::last_write_time("cpp-ordner/l.txt")));
    old::file_size("cpp-ordner/fehlt", error);
    out("%d %s", error.value(), error.category().name());
    try {
        now::file_size("cpp-ordner/fehlt");
    } catch (const now::filesystem_error& e) {
        out("%d %s %d", e.code().value(), e.code().category().name(), e.code() == errc::no_such_file_or_directory);
    }
    out("%d", (int)old::remove_all("cpp-ordner"));
    out("%d", now::exists("cpp-ordner"));
    out("%d %d", old::current_path() == old::path(now::current_path().wstring()), old::exists(old::temp_directory_path()));
}

// ---- Regionen ----

template <class C> static void kinds() {
    start(sizeof(C) == 1 ? "zeichen" : "zeichen breit");
    auto& facet = use_facet<ctype<C>>(locale::classic());
    const ctype_base::mask masks[] = {ctype_base::alnum, ctype_base::alpha, ctype_base::cntrl, ctype_base::digit, ctype_base::graph, ctype_base::lower,
        ctype_base::print, ctype_base::punct, ctype_base::space, ctype_base::upper, ctype_base::xdigit, ctype_base::blank};
    for (int first = 0; first < 256; first += 16) {
        string line;
        for (int i = first; i < first + 16; ++i) {
            int bits = 0;
            for (int m = 0; m < 12; ++m) bits |= facet.is(masks[m], C(i)) << m;
            char text[32];
            sprintf_s(text, "%x/%x/%x ", bits, (unsigned)(make_unsigned_t<C>)facet.tolower(C(i)), (unsigned)(make_unsigned_t<C>)facet.toupper(C(i)));
            line += text;
        }
        out("%s", line.c_str());
    }
    auto text = w<C>("Ab 12_zZ");
    const C* begin = text.data();
    const C* end = begin + text.size();
    out("%d %d", (int)(facet.scan_is(ctype_base::digit, begin, end) - begin), (int)(facet.scan_not(ctype_base::alpha, begin, end) - begin));
    facet.toupper(&text[0], &text[0] + text.size());
    out("%s", s(text));
    facet.tolower(&text[0], &text[0] + text.size());
    out("%s %c %d", s(text), facet.narrow(C('q'), '?'), (int)facet.widen('\xe4'));
}
static void regions() {
    start("region");
    out("%s %s", locale().name().c_str(), locale::classic().name().c_str());
    out("%d %d", locale() == locale::classic(), locale("C") == locale::classic());
    try {
        locale("gibt es nicht");
    } catch (const exception& e) {
        out("%s %s", typeid(e).name(), e.what());
    }
    locale own(locale::classic(), new Dots<char>("\3"));
    out("%s %d", own.name().c_str(), own == locale::classic());
    out("%d %d", has_facet<numpunct<char>>(own), has_facet<time_put<wchar_t>>(own));
    locale mixed = locale::classic().combine<numpunct<char>>(own);
    out("%s %c", mixed.name().c_str(), use_facet<numpunct<char>>(mixed).thousands_sep());
    locale before = locale::global(own);
    ostringstream o;
    o << 1234567;
    out("%s %s", o.str().c_str(), before.name().c_str());
    locale::global(before);
    out("%d %d", locale::classic()(string("a"), string("b")), use_facet<collate<char>>(locale::classic()).compare("b", "b" + 1, "a", "a" + 1));
    out("%s", s(use_facet<collate<wchar_t>>(locale::classic()).transform(L"xyz", L"xyz" + 3)));
    ostringstream money;
    money << showbase << put_money("123456") << ' ' << put_money(-789.0L);
    out("[%s]", money.str().c_str());
    out("%d %d %d", isalpha('x', locale::classic()), isspace(L'\u00a0', locale::classic()), toupper('q', locale()));
}
template <class C> static void encodings(const char* name, basic_string<C> text) {
    start(name);
    auto& facet = use_facet<codecvt<C, char, mbstate_t>>(locale::classic());
    out("%d %d %d", facet.always_noconv(), facet.encoding(), facet.max_length());
    for (size_t room : {64, 5, 1}) {
        mbstate_t state{};
        const C* next;
        char bytes[64] = {}, *to;
        int code = facet.out(state, text.data(), text.data() + text.size(), next, bytes, bytes + room, to);
        out("%d %d %d [%s]", code, (int)(next - text.data()), (int)(to - bytes), s(string(bytes, to)));
    }
    for (string bytes : {"abc", "\xc3\xa4z", "\xe2\x82\xac", "\xf0\x9f\x98\x80!", "\xc3", "\xff", "a\xc0\x80"}) {
        for (size_t room : {8, 1}) {
            mbstate_t state{};
            const char* next;
            C chars[8] = {}, *to;
            int code = facet.in(state, bytes.data(), bytes.data() + bytes.size(), next, chars, chars + room, to);
            out("%d %d [%s]", code, (int)(next - bytes.data()), s(basic_string<C>(chars, to)));
        }
        mbstate_t state{};
        out("%d", facet.length(state, bytes.data(), bytes.data() + bytes.size(), 3));
    }
}
template <class C> static void times() {
    start(sizeof(C) == 1 ? "zeit" : "zeit breit");
    tm parts{};
    parts.tm_year = 124, parts.tm_mon = 1, parts.tm_mday = 29, parts.tm_hour = 15, parts.tm_min = 4, parts.tm_sec = 5, parts.tm_wday = 4, parts.tm_yday = 59;
    for (char kind : string("aAbBcCdDeFgGhHIjmMnprRStTuUVwWxXyY%")) {
        basic_ostringstream<C> o;
        C format[] = {C('<'), C('%'), C(kind), C('>'), 0}, other[] = {C('%'), C('#'), C(kind), 0};
        o << put_time(&parts, format) << put_time(&parts, other);
        out("%c %s", kind, s(o.str()));
    }
    auto read = [&](const char* text, const char* format) {
        basic_istringstream<C> i(w<C>(text));
        tm found{};
        auto wide = w<C>(format);
        i >> get_time(&found, wide.c_str());
        out("%s %s: %d %d-%d-%d %d:%d:%d %d %d", text, format, i.rdstate(), found.tm_year, found.tm_mon, found.tm_mday, found.tm_hour, found.tm_min, found.tm_sec,
            found.tm_wday, found.tm_yday);
    };
    read("2024-02-29 15:04:05", "%Y-%m-%d %H:%M:%S"), read("29.02.24", "%d.%m.%y"), read("Feb 3 2001", "%b %d %Y"), read("february 3", "%B %d");
    read("Thu", "%a"), read("Thursday!", "%A!"), read("12:30 PM", "%I:%M %p"), read("12:30 AM", "%I:%M %p"), read("03:04", "%R"), read("03:04:05", "%T");
    read("25:00", "%H:%M"), read("13", "%m"), read("0", "%d"), read("60", "%S"), read("61", "%S"), read("366", "%j"), read("99", "%y"), read("68", "%y"), read("69", "%y");
    read("2/3/04", "%D"), read("5", "%w"), read("x", "%Y"), read("", "%Y"), read("20 24", "%C %y"), read("  7", "%e"), read("a b", "a b"), read("ab", "a b"), read("A", "a");
    read("100%", "100%%"), read("2024-1-2", "%F"), read("Mar 04 11:22:33 1999", "%c"), read("03:04:05 PM", "%r"), read("1:2", "%H:%M"), read("123", "%d%H"), read("-5", "%d"), read("+5", "%d");
    auto& facet = use_facet<time_get<C>>(locale::classic());
    using Iterator = istreambuf_iterator<C>;
    auto by = [&](int kind, const char* text) {
        basic_istringstream<C> i(w<C>(text));
        ios_base::iostate state = 0;
        tm found{};
        Iterator end;
        switch (kind) {
        case 0: facet.get_time(Iterator(i), end, i, state, &found); break;
        case 1: facet.get_date(Iterator(i), end, i, state, &found); break;
        case 2: facet.get_weekday(Iterator(i), end, i, state, &found); break;
        case 3: facet.get_monthname(Iterator(i), end, i, state, &found); break;
        default: facet.get_year(Iterator(i), end, i, state, &found);
        }
        out("%d %s: %d %d-%d-%d %d:%d:%d %d", kind, text, state, found.tm_year, found.tm_mon, found.tm_mday, found.tm_hour, found.tm_min, found.tm_sec, found.tm_wday);
    };
    by(0, "11:22:33"), by(0, "1:2:3 x"), by(0, "11:22"), by(2, "Sat"), by(2, "Satur"), by(2, "Xyz"), by(3, "May"), by(3, "December"), by(3, "Ju");
    by(4, "2024"), by(4, "24"), by(4, "70"), by(4, "135"), by(4, "136"), by(4, "1899"), by(4, "x");
    by(1, "3/4/2005"), by(1, "3 4 2005"), by(1, "3,4,05"), by(1, "3:4:99"), by(1, "Mar 4, 2005"), by(1, "31/12/1999 x"), by(1, "x"), by(1, "3/4"), by(1, "32/1/2000"), by(1, "3-4-2005");
}

// ---- Ausnahmen ----

struct Counted {
    static inline int alive = 0;
    int value;
    explicit Counted(int value) : value(value) { ++alive; }
    Counted(const Counted& other) : value(other.value + 100) { ++alive; }
    ~Counted() { --alive; }
};
struct Big {
    char text[5000] = "gross";
};
static void errors() {
    start("fehler");
    auto attempt = [](auto work) {
        try {
            work();
            out("nichts");
        } catch (const system_error& e) {
            out("%s: %s | %s %d", typeid(e).name(), e.what(), e.code().category().name(), e.code().value());
        } catch (const exception& e) {
            out("%s: %s", typeid(e).name(), e.what());
        }
    };
    for (int code = 0; code <= 145; ++code) out("%d %s", code, generic_category().message(code).c_str());
    for (int code : {0, 1, 2}) out("%s | %s", iostream_category().message(code).c_str(), future_category().message(code).c_str());
    out("%d %d", error_code(1, iostream_category()) == io_errc::stream, make_error_code(errc::io_error) == errc::io_error);
    out("%d %s", (int)error_code(5, system_category()).default_error_condition().value(), error_code(5, system_category()).default_error_condition().category().name());
    attempt([] { throw system_error(make_error_code(errc::timed_out), "vorn"); });
    attempt([] { throw system_error(make_error_code(errc::timed_out)); });
    attempt([] { function<void()>()(); });
    attempt([] { vector<int>().at(3); });
    attempt([] { string().substr(5); });
    attempt([] { vector<int> v; v.reserve((size_t)-1); });
    attempt([] { bitset<4>("12"); });
    attempt([] { bitset<64>(string(64, '1') ).to_ulong(); });
    attempt([] { new char[(size_t)1 << 62]; });
    attempt([] { mutex m; unique_lock<mutex> l(m); l.lock(); });
    attempt([] { mutex m; unique_lock<mutex> l(m, defer_lock); l.unlock(); });
    attempt([] { thread().join(); });
    attempt([] { promise<int> p; p.set_value(1); p.set_value(2); });
    attempt([] { promise<int> p; p.get_future(); p.get_future(); });
    attempt([] { future<int> f; { promise<int> p; f = p.get_future(); } f.get(); });
    attempt([] { packaged_task<int()>()(); });
    attempt([] { shared_ptr<int> p(weak_ptr<int>{}); });
    attempt([] { any_cast<int>(any(string())); });
    for (const char* bad : {"[", "(", "*", "a{2,1}", "\\", "[z-a]", "[[:x:]]", "a{", "(?x)", "\\9", "[[.xx.]]"}) attempt([=] { regex r(bad); });
    attempt([] { use_facet<Dots<char>>(locale::classic()); });
    out("%d", uncaught_exceptions());
}
static void carried() {
    start("aufgehoben");
    exception_ptr kept;
    out("%d", kept == nullptr);
    try {
        throw Counted(7);
    } catch (...) {
        kept = current_exception();
        out("%d", kept == current_exception());
    }
    out("%d", Counted::alive);
    for (int i = 0; i < 2; ++i) {
        try {
            rethrow_exception(kept);
        } catch (const Counted& e) {
            out("%d %d", e.value % 100, Counted::alive);
        }
    }
    thread([kept] {
        try {
            rethrow_exception(kept);
        } catch (Counted e) {
            out("%d", e.value % 100);
        }
    }).join();
    exception_ptr other = kept;
    kept = nullptr;
    out("%d %d", Counted::alive, !kept);
    other = make_exception_ptr(runtime_error("gemacht"));
    out("%d", Counted::alive);
    try {
        rethrow_exception(other);
    } catch (const exception& e) {
        out("%s", e.what());
    }
    for (int kind = 0; kind < 4; ++kind) {
        exception_ptr p;
        try {
            if (kind == 0) throw 42;
            if (kind == 1) throw "text";
            if (kind == 2) throw Big();
            throw_with_nested(logic_error("nie"));
        } catch (...) {
            p = current_exception();
        }
        try {
            rethrow_exception(p);
        } catch (int value) {
            out("%d", value);
        } catch (const char* text) {
            out("%s", text);
        } catch (const Big& big) {
            out("%s", big.text);
        } catch (const logic_error& e) {
            out("%s", e.what());
        }
    }
    try {
        try {
            throw runtime_error("innen");
        } catch (...) {
            throw_with_nested(logic_error("aussen"));
        }
    } catch (const exception& e) {
        out("%s", e.what());
        try {
            rethrow_if_nested(e);
        } catch (const exception& inner) {
            out("%s", inner.what());
        }
    }
    auto task = async(launch::async, []() -> int { throw out_of_range("weit"); });
    try {
        task.get();
    } catch (const out_of_range& e) {
        out("%s", e.what());
    }
}

// ---- Threads ----

static void threads() {
    start("threads");
    mutex lock;
    long long sum = 0;
    vector<thread> list;
    for (int i = 0; i < 6; ++i) list.emplace_back([&, i] {
        for (int j = 0; j < 2000; ++j) {
            lock_guard<mutex> guard(lock);
            sum += i;
        }
    });
    for (auto& t : list) t.join();
    out("%lld", sum);
    out("%d", lock.try_lock());
    thread([&] { out("%d", lock.try_lock()); }).join();
    lock.unlock();
    recursive_mutex again;
    again.lock();
    out("%d", again.try_lock());
    again.unlock(), again.unlock();
    timed_mutex timed;
    timed.lock();
    thread([&] { out("%d", timed.try_lock_for(20ms)); }).join();
    timed.unlock();
    shared_mutex shared;
    shared.lock_shared();
    out("%d %d", shared.try_lock_shared(), shared.try_lock());
    shared.unlock_shared(), shared.unlock_shared();
    condition_variable changed;
    condition_variable_any any;
    int turn = 0;
    thread partner([&] {
        for (int i = 0; i < 100; ++i) {
            unique_lock<mutex> guard(lock);
            changed.wait(guard, [&] { return turn % 2 == 1; });
            ++turn;
            changed.notify_all();
        }
    });
    for (int i = 0; i < 100; ++i) {
        unique_lock<mutex> guard(lock);
        changed.wait(guard, [&] { return turn % 2 == 0; });
        ++turn;
        changed.notify_all();
    }
    partner.join();
    out("%d", turn);
    {
        unique_lock<mutex> guard(lock);
        out("%d", changed.wait_for(guard, 20ms) == cv_status::timeout);
        out("%d", any.wait_for(guard, 20ms, [] { return false; }));
    }
    auto before = chrono::steady_clock::now();
    this_thread::sleep_for(30ms);
    this_thread::sleep_until(chrono::system_clock::now() + 20ms);
    auto took = chrono::steady_clock::now() - before;
    out("%d", took >= 45ms && took < 5s);
    once_flag once;
    int calls = 0;
    try {
        call_once(once, [&] { ++calls; throw 1; });
    } catch (int) {
    }
    for (int i = 0; i < 3; ++i) call_once(once, [&] { calls += 10; });
    out("%d", calls);
    promise<int> later;
    auto value = later.get_future();
    thread([&] { later.set_value_at_thread_exit(9); }).detach();
    out("%d", value.get());
    auto shared_value = async([] { return string("lang genug, dass er nicht hineinpasst"); }).share();
    out("%s", shared_value.get().c_str());
    out("%d", shared_value.wait_for(0s) == future_status::ready);
    out("%d", async(launch::deferred, [] { return 3; }).wait_for(0s) == future_status::deferred);
    atomic<shared_ptr<int>> atom(make_shared<int>(5));
    out("%d", *atom.load());
    shared_ptr<int> plain = make_shared<int>(6);
    atomic_store(&plain, make_shared<int>(8));
    out("%d %d", *atomic_load(&plain), thread::hardware_concurrency() > 0);
    atomic<int> flag = 0;
    thread waker([&] { flag = 1; flag.notify_all(); });
    flag.wait(0);
    waker.join();
    out("%d", flag.load());
    auto chain = concurrency::create_task([] { return 20; }).then([](int v) { return v + 1; });
    out("%d", chain.get());
    auto broken = concurrency::create_task([]() -> int { throw runtime_error("auftrag"); });
    try {
        broken.get();
    } catch (const exception& e) {
        out("%s", e.what());
    }
    vector<concurrency::task<int>> group;
    for (int i = 1; i <= 5; ++i) group.push_back(concurrency::create_task([i] { return i * i; }));
    int total = 0;
    for (int v : concurrency::when_all(group.begin(), group.end()).get()) total += v;
    out("%d", total);
}
static void maths() {
    start("rechnen");
    for (complex<double> z : {complex<double>(1, 2), complex<double>(-0.5, 700), complex<double>(0, 0), complex<double>(30, -1)}) {
        for (auto v : {exp(z), cosh(z), sinh(z), cos(z), sqrt(z), log(z + 1.0), tanh(z)}) out("%.12g %.12g", v.real(), v.imag());
    }
    complex<float> f = exp(complex<float>(1, 1));
    out("%.4g %.4g", f.real(), f.imag()); // die letzten Stellen rechnet Windows ungenauer
    complex<double> parsed;
    istringstream("(1.5,-2)") >> parsed;
    ostringstream shown;
    shown << parsed;
    out("%s", shown.str().c_str());
    mt19937 random(5);
    mt19937_64 random64(5);
    out("%u %llu %d %d", random(), random64(), uniform_int_distribution<>(1, 6)(random), uniform_int_distribution<>(1, 1000)(random));
    linear_congruential_engine<unsigned long long, 6364136223846793005ULL, 1442695040888963407ULL, 0> large(3);
    linear_congruential_engine<unsigned long long, 6364136223846793005ULL, 1442695040888963407ULL, 9223372036854775783ULL> modulo(3);
    large(), modulo();
    out("%llu %llu", large(), modulo());
    out("%.10g %.10g %.10g", normal_distribution<>()(random), gamma_distribution<>(2.5)(random), poisson_distribution<>(20)(random) + 0.0);
    random_device device;
    unsigned a = device(), b = device(), c = device();
    out("%d", a != b || b != c);
    smatch found;
    string text = "Datum: 2024-02-29!";
    out("%d", regex_search(text, found, regex("(\\d+)-(\\d+)-(\\d+)")));
    out("%s", (found[3].str() + found[1].str()).c_str());
    out("%s", regex_replace(text, regex("[[:digit:]]+", regex::icase), "#").c_str());
    wstring_convert<codecvt_utf8_utf16<wchar_t>> convert;
    out("%s %s", s(convert.to_bytes(L"\u00e4\U0001f600")), s(convert.from_bytes("\xe2\x82\xac\xf0\x9f\x98\x80")));
    try {
        convert.from_bytes("\xff");
    } catch (const exception& e) {
        out("%s", e.what());
    }
}
static int new_calls;
static void memory() {
    start("speicher");
    auto handler = [] {
        if (++new_calls == 3) throw bad_alloc();
    };
    auto old = set_new_handler(handler);
    out("%d %d", old == nullptr, get_new_handler() == (new_handler)handler);
    try {
        operator new((size_t)1 << 62);
    } catch (const bad_alloc& e) {
        out("%d %s", new_calls, e.what());
    }
    set_new_handler(nullptr);
}

int main(int count, char** arguments) {
    set_terminate([] {
        fprintf(stderr, "C++: Abbruch in %s nach %d\n", part.c_str(), number);
        _exit(4);
    });
    show_now = count > 1 && string(arguments[1]) == "zeigen";
    write_integers<char>(), write_integers<wchar_t>(), write_floats<char>(), write_floats<wchar_t>(), grouped<char>(), grouped<wchar_t>();
    read_numbers<char>(), read_numbers<wchar_t>(), convert(), read_text<char>(), read_text<wchar_t>(), stream_events(), files(), folders();
    kinds<char>(), kinds<wchar_t>(), regions(), encodings<wchar_t>("kodierung breit", L"a\u00e4\u00ffz\u20acb"), encodings<char>("kodierung schmal", "abc\xe4z");
    encodings<char16_t>("kodierung 16", u"a\u00e4\u20ac\U0001f600b"), encodings<char32_t>("kodierung 32", U"a\u00e4\u20ac\U0001f600b"), times<char>(), times<wchar_t>();
    errors(), carried(), threads(), maths(), memory();

    if (count < 2) {
        ofstream("cpp.txt", ios::binary) << result;
        cout << count_if(result.begin(), result.end(), [](char c) { return c == '\n'; }) << " Zeilen" << endl;
        return 0;
    }
    if (show_now) return 0;
    HRSRC place = FindResourceW(nullptr, MAKEINTRESOURCEW(1), MAKEINTRESOURCEW(10));
    string wanted((const char*)LockResource(LoadResource(nullptr, place)), SizeofResource(nullptr, place));
    istringstream left(result), right(wanted);
    int wrong = 0;
    for (string is, should; bool(getline(left, is)) | bool(getline(right, should));) {
        if (is != should && ++wrong <= 40) cout << "ist:  " << is << "\nsoll: " << should << '\n';
        is.clear(), should.clear();
    }
    cerr << "C++: " << wrong << " falsch\n";
    return wrong ? 1 : 0;
}
