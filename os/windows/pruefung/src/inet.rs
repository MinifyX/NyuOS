// SPDX-License-Identifier: GPL-2.0-or-later
//! WinINet ohne Netz: Adressen, Kekse, Einstellungen, Fehler. Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};
use nt::Word;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
#[bridge::import]
#[link(name = "wininet", kind = "raw-dylib")]
extern "system" {
    fn InternetCrackUrlA(url: *const u8, length: u32, flags: u32, parts: *mut Parts) -> i32;
    fn InternetCrackUrlW(url: *const u16, length: u32, flags: u32, parts: *mut Parts) -> i32;
    fn InternetCreateUrlA(parts: *const Parts, flags: u32, buffer: *mut u8, length: *mut u32) -> i32;
    fn InternetCreateUrlW(parts: *const Parts, flags: u32, buffer: *mut u16, length: *mut u32) -> i32;
    fn InternetCanonicalizeUrlA(url: *const u8, buffer: *mut u8, length: *mut u32, flags: u32) -> i32;
    fn InternetCanonicalizeUrlW(url: *const u16, buffer: *mut u16, length: *mut u32, flags: u32) -> i32;
    fn InternetCombineUrlA(base: *const u8, relative: *const u8, buffer: *mut u8, length: *mut u32, flags: u32) -> i32;
    fn InternetOpenA(agent: *const u8, access: u32, proxy: *const u8, bypass: *const u8, flags: u32) -> u64;
    fn InternetConnectA(session: u64, host: *const u8, port: u16, user: *const u8, password: *const u8, service: u32, flags: u32, context: u64) -> u64;
    fn HttpOpenRequestA(connect: u64, method: *const u8, object: *const u8, version: *const u8, referrer: *const u8, accept: *const Word, flags: u32, context: u64) -> u64;
    fn HttpAddRequestHeadersA(request: u64, headers: *const u8, length: u32, flags: u32) -> i32;
    fn HttpQueryInfoA(request: u64, level: u32, buffer: *mut u8, length: *mut u32, index: *mut u32) -> i32;
    fn HttpSendRequestA(request: u64, headers: *const u8, length: u32, body: *const u8, body_length: u32) -> i32;
    fn InternetReadFile(request: u64, buffer: *mut u8, length: u32, count: *mut u32) -> i32;
    fn InternetWriteFile(request: u64, buffer: *const u8, length: u32, count: *mut u32) -> i32;
    fn InternetCloseHandle(handle: u64) -> i32;
    fn InternetQueryOptionA(handle: u64, option: u32, buffer: *mut u8, length: *mut u32) -> i32;
    fn InternetQueryOptionW(handle: u64, option: u32, buffer: *mut u8, length: *mut u32) -> i32;
    fn InternetSetOptionA(handle: u64, option: u32, buffer: *const u8, length: u32) -> i32;
    fn InternetSetCookieA(url: *const u8, name: *const u8, data: *const u8) -> i32;
    fn InternetGetCookieA(url: *const u8, name: *const u8, buffer: *mut u8, length: *mut u32) -> i32;
    fn InternetGetCookieExA(url: *const u8, name: *const u8, buffer: *mut u8, length: *mut u32, flags: u32, reserved: u64) -> i32;
    fn InternetTimeFromSystemTimeA(time: *const [u16; 8], format: u32, text: *mut u8, room: u32) -> i32;
    fn InternetTimeToSystemTimeA(text: *const u8, time: *mut [u16; 8], reserved: u32) -> i32;
    fn InternetSetStatusCallbackA(handle: u64, callback: u64) -> u64;
}
/// URL_COMPONENTS, Feld für Feld wie in wininet.h
#[repr(C)]
#[derive(Default)]
struct Parts {
    size: u32,
    scheme: Word,
    scheme_length: u32,
    kind: i32,
    host: Word,
    host_length: u32,
    port: u16,
    user: Word,
    user_length: u32,
    password: Word,
    password_length: u32,
    path: Word,
    path_length: u32,
    extra: Word,
    extra_length: u32,
}
fn parts() -> Parts {
    Parts { size: size_of::<Parts>() as u32, ..Parts::default() }
}
fn zero(text: &str) -> Vec<u8> {
    text.bytes().chain([0]).collect()
}
fn shown(bytes: &[u8]) -> String {
    bytes.iter().take_while(|&&byte| byte != 0).flat_map(|&byte| core::ascii::escape_default(byte)).map(char::from).collect()
}
/// Ergebnis samt Fehler, wenn es keins ist
unsafe fn went(result: i32) -> String {
    if result == 0 { format!("0/{}", GetLastError()) } else { format!("{result}") }
}

unsafe fn crack(out: &mut String, url: &str, flags: u32) {
    let text = zero(url);
    let mut room = vec![[0u8; 100]; 6];
    let mut given = parts();
    let at: Vec<Word> = room.iter_mut().map(|one| one.as_mut_ptr() as Word).collect();
    (given.scheme, given.host, given.user, given.password, given.path, given.extra) = (at[0], at[1], at[2], at[3], at[4], at[5]);
    for length in [&mut given.scheme_length, &mut given.host_length, &mut given.user_length, &mut given.password_length, &mut given.path_length, &mut given.extra_length] {
        *length = 100;
    }
    let result = InternetCrackUrlA(text.as_ptr(), 0, flags, &mut given);
    *out += &format!("{url:?} {flags:x}: {}", went(result));
    if result != 0 {
        let texts: Vec<String> = room.iter().map(|one| shown(one)).collect();
        *out += &format!(" {} {} {texts:?} {} {} {}", given.kind, given.port, given.host_length, given.path_length, given.extra_length);
    }
    let mut given = parts();
    for length in [&mut given.scheme_length, &mut given.host_length, &mut given.user_length, &mut given.password_length, &mut given.path_length, &mut given.extra_length] {
        *length = 1;
    }
    let result = InternetCrackUrlA(text.as_ptr(), 0, flags, &mut given);
    *out += &format!(" Zeiger {}", went(result));
    if result != 0 {
        let start = text.as_ptr() as Word;
        for (at, length) in [(given.scheme, given.scheme_length), (given.host, given.host_length), (given.user, given.user_length), (given.password, given.password_length), (given.path, given.path_length), (given.extra, given.extra_length)] {
            *out += &if at == 0 { format!(" -/{length}") } else { format!(" {}/{length}", at - start) };
        }
    }
    *out += "\n";
}
unsafe fn addresses(out: &mut String) {
    for url in ["http://host/a/b?c=d#e", "HTTPS://user:pw@Host.example:8443/x%20y", "http://host", "http://host?x", "http://host#x", "ftp://f.example/dir/file", "host/a",
        "file:///C:/a%20b", "file://server/share/x", "http:/x", "http://", "mailto:a@example.com", "http://h:99999/", "http://h:/", "http://h:x/", "javascript:x", "", "http://[::1]:80/a",
        "http://ho st/", "about:blank", "gopher://x/", "http://u@h/", "http://:p@h/", "res://a.dll/b", "abc://h/p", "x:y", "https://h/?a@b", "c:\\x", "1:x", "x://h/p", "http://@h/", "http://u:@h/", "file://server", "file://server/a%20b", "file:///x", "file:x", "x:"] {
        crack(out, url, 0);
    }
    crack(out, "http://u%41:p@h/x%20y%zz", 0x1000_0000);
    crack(out, "http://h/a b", 0x8000_0000);
    let text = zero("http://langer/pfad?mehr");
    let mut small = [0u8; 4];
    let mut given = Parts { host: small.as_mut_ptr() as Word, host_length: 4, ..parts() };
    let result = InternetCrackUrlA(text.as_ptr(), 0, 0, &mut given);
    *out += &format!("klein {} {}", went(result), given.host_length);
    let mut path = [0u8; 40];
    let mut given = Parts { path: path.as_mut_ptr() as Word, path_length: 40, ..parts() };
    let result = InternetCrackUrlA(text.as_ptr(), 18, 0, &mut given);
    *out += &format!(" gekürzt {} {}", went(result), shown(&path));
    given.path_length = 40;
    let result = InternetCrackUrlA(text.as_ptr(), 0, 0, &mut given);
    *out += &format!(" samt Rest {} {}", went(result), shown(&path));
    given.size = 1;
    *out += &format!(" Größe {}", went(InternetCrackUrlA(text.as_ptr(), 0, 0, &mut given)));
    let wide = crate::wide("https://host/a?b");
    let mut given = Parts { host_length: 1, path_length: 1, extra_length: 1, ..parts() };
    let result = InternetCrackUrlW(wide.as_ptr(), 0, 0, &mut given);
    *out += &format!(" W {} {} {} {}\n", went(result), (given.host - wide.as_ptr() as Word) / 2, (given.path - wide.as_ptr() as Word) / 2, (given.extra - wide.as_ptr() as Word) / 2);
}
unsafe fn cleaning(out: &mut String) {
    let mut clean = |url: &str, flags: u32| {
        let (mut buffer, mut length) = ([0u8; 200], 200);
        let result = InternetCanonicalizeUrlA(zero(url).as_ptr(), buffer.as_mut_ptr(), &mut length, flags);
        *out += &format!("sauber {url:?} {flags:x}: {} {length} {}\n", went(result), shown(&buffer));
    };
    for url in ["http://Host/a/../b/./c d?x y#z w", "http://host", "HTTP://HOST:80/%7ea/%2541", "a b", "http://h/a\\b", " http://h/ ", "http://h/%zz<>\"{}|^`", "https://U:P@H:443?q", "http://h/a/..", "http://h/a/.",
        "http://h/../x", "HTTPS://h:80/", "ftp://h:21/a b", "http://h/a?b/../c", "http://h/a//b", "abc://H/a/../b c", "a/../b c", "/a b", "?a b", "http://h/a\tb"] {
        clean(url, 0);
    }
    for flags in [0x2000_0000, 0x0800_0000, 0x0400_0000, 0x0200_0000, 0x1000, 0x1000_0000] {
        clean("http://Host/a/../b/./c d%41?x y%42#z w", flags);
    }
    for flags in [0x1000_0000, 0x3000_0000, 0x1400_0000, 0x1000_1000] {
        for url in ["http://h/%41%20", "http://h/a%20b/%2e%2e/c", "http://h/<%3c>", "a b%20c", "file://C:\\a b%20c", "http://h/%25%zz"] {
            clean(url, flags);
        }
    }
    for (base, relative) in [("http://h/a/b?c", "d"), ("http://h/a/b", "/d?e#f"), ("http://h/a/b", "//x/y"), ("http://h/a/b", "https://z/"), ("http://h/a/b", "?q"), ("http://h/a/b", "#q"), ("http://h/a/b?c#d", "#q"),
        ("http://h/a/b/", "../../../c d"), ("http://h", "c"), ("http://h/a", ""), ("http://h/a/b", "."), ("http://h/a/b", ".."), ("http://h/a", "./x/"), ("a", "b"), ("http://h/a?b/c", "d")] {
        let (mut buffer, mut length) = ([0u8; 200], 200);
        let result = InternetCombineUrlA(zero(base).as_ptr(), zero(relative).as_ptr(), buffer.as_mut_ptr(), &mut length, 0);
        *out += &format!("zusammen {base} + {relative}: {} {length} {}\n", went(result), shown(&buffer));
    }
    let (mut buffer, mut wide, mut length) = ([0u8; 200], [0u16; 100], 10);
    *out += &format!("Platz {}", went(InternetCanonicalizeUrlA(c"http://host/a".as_ptr().cast(), buffer.as_mut_ptr(), &mut length, 0)));
    *out += &format!(" {length}");
    length = 2;
    *out += &format!(" W {}", went(InternetCanonicalizeUrlW(crate::wide("http://h/a b").as_ptr(), wide.as_mut_ptr(), &mut length, 0)));
    *out += &format!(" {length}\n");
}
unsafe fn creating(out: &mut String) {
    let texts = ["https", "h", "u", "p", "/a b", "?q r"].map(zero);
    let at = |index: usize| texts[index].as_ptr() as Word;
    let all = || Parts { kind: 4, host: at(1), port: 443, path: at(4), extra: at(5), ..parts() };
    for (name, given, flags) in [("übliche", all(), 0), ("Port", Parts { port: 81, ..all() }, 0), ("Port 0", Parts { port: 0, ..all() }, 0), ("Benutzer", Parts { user: at(2), password: at(3), ..all() }, 0),
        ("ohne Kennwort", Parts { user: at(2), ..all() }, 0), ("umgeschrieben", all(), 0x8000_0000), ("Text statt Nummer", Parts { kind: 0, scheme: at(0), ..all() }, 0),
        ("beides", Parts { scheme: at(0), ..all() }, 0), ("nur Pfad", Parts { host: 0, ..all() }, 0)] {
        let (mut buffer, mut length) = ([0u8; 200], 200);
        let result = InternetCreateUrlA(&given, flags, buffer.as_mut_ptr(), &mut length);
        *out += &format!("bauen {name}: {} {length} {}\n", went(result), shown(&buffer));
    }
    let (mut buffer, mut length) = ([0u8; 200], 5);
    *out += &format!("bauen klein {}", went(InternetCreateUrlA(&all(), 0, buffer.as_mut_ptr(), &mut length)));
    let (host, mut wide) = (crate::wide("h"), [0u16; 50]);
    let given = Parts { kind: 3, port: 80, host: host.as_ptr() as Word, ..parts() };
    *out += &format!(" {length} W {}", went(InternetCreateUrlW(&given, 0, wide.as_mut_ptr(), &mut length)));
    *out += &format!(" {length}");
    length = 50;
    *out += &format!(" {} {length}\n", went(InternetCreateUrlW(&given, 0, wide.as_mut_ptr(), &mut length)));
}
unsafe fn cookies(out: &mut String) {
    let show = |url: &str, name: Option<&str>| {
        let (mut buffer, mut length, name) = ([0u8; 200], 200, name.map(zero));
        let result = InternetGetCookieA(zero(url).as_ptr(), name.as_ref().map_or(null(), |name| name.as_ptr()), buffer.as_mut_ptr(), &mut length);
        format!("{} {:?}", went(result), shown(&buffer))
    };
    for (name, data) in [(None, "a=1; path=/x"), (None, "b=2; secure"), (None, "c=3; httponly"), (None, "d=4; path=/x"), (None, "=5"), (None, "e"), (Some("f"), "6"), (None, "a=7; path=/x"),
        (None, "d=4; path=/x; expires=Thu, 01 Jan 2000 00:00:00 GMT"), (None, "g=1; path=/"), (None, "h=1; domain=example.com"), (None, "i=1; domain=anders.test"), (None, "j=1; domain=nyuos-pruefung.example.com")] {
        let own = name.map(zero);
        let result = InternetSetCookieA(c"http://nyuos-pruefung.example.com/x/y".as_ptr().cast(), own.as_ref().map_or(null(), |name| name.as_ptr()), zero(data).as_ptr());
        *out += &format!("Keks {name:?} {data}: {} {} {}\n", went(result), show("http://nyuos-pruefung.example.com/x/z", None), show("http://nyuos-pruefung.example.com/", None));
    }
    *out += &format!("nur a {} fehlt {} leer {}\n", show("http://nyuos-pruefung.example.com/x/z", Some("a")), show("http://nyuos-pruefung.example.com/x/z", Some("zz")), show("http://leer.nyuos-pruefung.test/", None));
    // Erst diese Funktion sieht auf den Namen.
    for name in ["a", "zz"] {
        let (mut buffer, mut length) = ([0u8; 200], 200);
        let result = InternetGetCookieExA(c"http://nyuos-pruefung.example.com/x/z".as_ptr().cast(), zero(name).as_ptr(), buffer.as_mut_ptr(), &mut length, 0, 0);
        *out += &format!("nur {name} mit Ex {} {:?}\n", went(result), shown(&buffer));
    }
    for bad in ["kein", "ftp://c.example/", "http://", ""] {
        *out += &format!("Keks bei {bad:?} {}\n", show(bad, None));
    }
    let mut length = 0;
    let result = InternetGetCookieA(c"http://nyuos-pruefung.example.com/x/z".as_ptr().cast(), null(), null_mut(), &mut length);
    *out += &format!("Länge {} {length}\n", went(result));
}
unsafe fn option(out: &mut String, name: &str, handle: u64, option: u32) {
    let (mut buffer, mut length) = ([0u8; 300], 300);
    let result = InternetQueryOptionA(handle, option, buffer.as_mut_ptr(), &mut length);
    *out += &format!("{name} {option}: {} {length}", went(result));
    let is_text = matches!(option, 28 | 29 | 34 | 41);
    if result != 0 && is_text {
        *out += &format!(" {:?}", shown(&buffer));
    } else if result != 0 && length == 4 {
        *out += &format!(" {:x}", u32::from_le_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]));
    }
    length = 0;
    let result = InternetQueryOptionA(handle, option, null_mut(), &mut length);
    *out += &format!(" ohne Platz {} {length}\n", went(result));
}
unsafe fn handles(out: &mut String) {
    let agent = c"Pr\xc3\xbcfung/1.0".as_ptr().cast();
    *out += &format!("öffnen falsch {} {}", InternetOpenA(agent, 99, null(), null(), 0), GetLastError());
    *out += &format!(" ohne Vermittler {} {}\n", InternetOpenA(agent, 3, null(), null(), 0), GetLastError());
    let session = InternetOpenA(c"Mess/1".as_ptr().cast(), 1, null(), null(), 0);
    let mut dial = |host: &str, port: u16, service: u32| {
        SetLastError(0);
        let connect = InternetConnectA(session, zero(host).as_ptr(), port, null(), null(), service, 0, 0);
        *out += &format!("verbinden {host:?} {port} {service}: {} {}\n", connect != 0, if connect == 0 { GetLastError() } else { 0 });
        InternetCloseHandle(connect);
    };
    dial("", 80, 3);
    dial("h", 80, 9);
    dial("h", 0, 3);
    let connect = InternetConnectA(session, c"Rechner.Example".as_ptr().cast(), 0, c"mia".as_ptr().cast(), c"pw".as_ptr().cast(), 3, 0, 7);
    let accept = [c"text/html".as_ptr() as Word, c"*/*".as_ptr() as Word, 0];
    let open = |method: &core::ffi::CStr, object: &core::ffi::CStr, flags: u32| HttpOpenRequestA(connect, method.as_ptr().cast(), object.as_ptr().cast(), null(), c"http://ref.example/".as_ptr().cast(), accept.as_ptr(), flags, 8);
    let request = open(c"GET", c"/a b?c d", 0);
    let secure = open(c"", c"x", 0x80_0000);
    for (name, handle, list) in [("Sitzung", session, &[2u32, 3, 4, 5, 6, 7, 8, 9, 12, 28, 31, 34, 41, 50, 65][..]), ("Verbindung", connect, &[2, 9, 28, 29, 34, 41]), ("Anfrage", request, &[2, 6, 9, 12, 28, 31, 34, 41, 65]),
        ("sichere", secure, &[31, 34]), ("nichts", 0, &[6, 50, 34, 9999]), ("falsches", 0x1234, &[6])] {
        list.iter().for_each(|&which| option(out, name, handle, which));
    }
    let mut parent = 0 as Word;
    let mut length = size_of::<Word>() as u32;
    InternetQueryOptionA(request, 21, (&raw mut parent).cast(), &mut length);
    *out += &format!("darüber {}", u64::from(parent) == connect);
    InternetQueryOptionA(request, 45, (&raw mut parent).cast(), &mut length);
    *out += &format!(" Zahl {parent}\n");
    let value = 5u32;
    for (name, handle, which, length) in [("Zeit", request, 6, 4), ("zu kurz", request, 6, 2), ("Art", request, 9, 4), ("unbekannt", request, 9999, 4), ("Adresse", request, 34, 4), ("für alle", 0, 6, 4), ("Sicherheit der Sitzung", session, 31, 4)] {
        *out += &format!("setzen {name} {}\n", went(InternetSetOptionA(handle, which, (&raw const value).cast(), length)));
    }
    option(out, "Anfrage", request, 6);
    option(out, "nichts", 0, 6);
    let usual = 30_000u32;
    InternetSetOptionA(0, 6, (&raw const usual).cast(), 4);
    InternetSetOptionA(session, 41, c"Neu/2 mehr".as_ptr().cast(), 5);
    option(out, "Sitzung", session, 41);
    let (mut wide, mut length) = ([0u16; 50], 100);
    let result = InternetQueryOptionW(session, 41, wide.as_mut_ptr().cast(), &mut length);
    *out += &format!("W {} {length}", went(result));
    length = 4;
    *out += &format!(" klein {}", went(InternetQueryOptionW(session, 41, wide.as_mut_ptr().cast(), &mut length)));
    *out += &format!(" {length}\n");
    headers(out, request);
    let mut count = 9;
    let mut byte = [0u8; 4];
    *out += &format!("lesen vorher {}", went(InternetReadFile(request, byte.as_mut_ptr(), 4, &mut count)));
    *out += &format!(" {count} schreiben {}", went(InternetWriteFile(request, byte.as_ptr(), 4, &mut count)));
    *out += &format!(" lesen an Sitzung {}", went(InternetReadFile(session, byte.as_mut_ptr(), 4, &mut count)));
    *out += &format!(" schicken an Verbindung {}", went(HttpSendRequestA(connect, null(), 0, null(), 0)));
    *out += &format!(" ohne Handle {}\n", went(HttpSendRequestA(0, null(), 0, null(), 0)));
    *out += &format!("Rückruf {}", InternetSetStatusCallbackA(request, 0x1234));
    *out += &format!(" {:x}", InternetSetStatusCallbackA(request, 0));
    *out += &format!(" falsch {}\n", InternetSetStatusCallbackA(0x1234, 0) as u32 == u32::MAX);
    *out += &format!("Anfrage an Sitzung {} {}", HttpOpenRequestA(session, null(), null(), null(), null(), null(), 0, 0), GetLastError());
    *out += &format!(" zu {}", went(InternetCloseHandle(connect)));
    *out += &format!(" darunter {}", went(InternetCloseHandle(request)));
    *out += &format!(" noch einmal {}", went(InternetCloseHandle(connect)));
    *out += &format!(" Sitzung {}\n", went(InternetCloseHandle(session)));
}
unsafe fn headers(out: &mut String, request: u64) {
    const ADD: u32 = 0x2000_0000;
    const NEW: u32 = 0x1000_0000;
    const REPLACE: u32 = 0x8000_0000;
    const COMMA: u32 = 0x4000_0000;
    const SEMICOLON: u32 = 0x0100_0000;
    for (text, flags) in [("X-A: 1\r\nX-B: 2", ADD), ("X-A: 3", NEW), ("X-C: 3", REPLACE), ("X-A: 4", REPLACE | ADD), ("X-A: 5", COMMA), ("X-A: 6", SEMICOLON), ("unsinn", ADD), ("X-B:", REPLACE), ("X-D: 1\r\n", ADD), ("X-D: 2", ADD), ("", ADD)] {
        *out += &format!("Kopf {text:?} {flags:x} {}", went(HttpAddRequestHeadersA(request, zero(text).as_ptr(), u32::MAX, flags)));
        let (mut buffer, mut length) = ([0u8; 600], 600);
        let result = HttpQueryInfoA(request, 0x8000_0016, buffer.as_mut_ptr(), &mut length, null_mut());
        *out += &format!(" {} {length} {}\n", went(result), shown(&buffer));
    }
    for (level, name) in [(19, ""), (20, ""), (21, ""), (22, ""), (45, ""), (5, ""), (0xffff, "X-A"), (0x8000_ffff, "X-A"), (0x8000_ffff, "fehlt"), (0x8000_ffff, "X-D"), (0x2000_0013, "")] {
        let (mut buffer, mut length, mut index) = ([0u8; 600], 600, 0);
        buffer[..name.len()].copy_from_slice(name.as_bytes());
        SetLastError(0);
        let result = HttpQueryInfoA(request, level, buffer.as_mut_ptr(), &mut length, &mut index);
        *out += &format!("Angabe {level:x} {name:?} {} {length} {index}", went(result));
        *out += &if result != 0 { format!(" {}\n", shown(&buffer)) } else { "\n".into() };
    }
}
unsafe fn times(out: &mut String) {
    let mut text = [0u8; 40];
    let time = [2026, 1, 4, 1, 12, 34, 56, 0];
    *out += &format!("Zeit {}", went(InternetTimeFromSystemTimeA(&time, 0, text.as_mut_ptr(), 40)));
    *out += &format!(" {} klein {}", shown(&text), went(InternetTimeFromSystemTimeA(&time, 0, text.as_mut_ptr(), 20)));
    for text in ["Thu, 01 Jan 2026 12:34:56 GMT", "Thursday, 01-Jan-26 12:34:56 GMT", "Thu Jan  1 12:34:56 2026"] {
        let mut time = [0; 8];
        *out += &format!(" {} {time:?}", went(InternetTimeToSystemTimeA(zero(text).as_ptr(), &mut time, 0)));
        *out += &format!(" {time:?}");
    }
    *out += "\n";
}

pub fn run() -> String {
    let mut out = String::new();
    unsafe {
        addresses(&mut out);
        cleaning(&mut out);
        creating(&mut out);
        cookies(&mut out);
        handles(&mut out);
        times(&mut out);
    }
    out
}
