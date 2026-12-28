// SPDX-License-Identifier: GPL-2.0-or-later
//! Adressen bei shlwapi und urlmon, dazu Dateitypen und IUri. Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null_mut;
use nt::Word;

#[bridge::import]
#[link(name = "shlwapi", kind = "raw-dylib")]
extern "system" {
    fn UrlCanonicalizeA(url: *const u8, buffer: *mut u8, length: *mut u32, flags: u32) -> u32;
    fn UrlCanonicalizeW(url: *const u16, buffer: *mut u16, length: *mut u32, flags: u32) -> u32;
    fn UrlCombineW(base: *const u16, relative: *const u16, buffer: *mut u16, length: *mut u32, flags: u32) -> u32;
    fn UrlEscapeW(url: *const u16, buffer: *mut u16, length: *mut u32, flags: u32) -> u32;
    fn UrlUnescapeW(url: *mut u16, buffer: *mut u16, length: *mut u32, flags: u32) -> u32;
    fn UrlGetPartW(url: *const u16, buffer: *mut u16, length: *mut u32, part: u32, flags: u32) -> u32;
    fn UrlApplySchemeW(url: *const u16, buffer: *mut u16, length: *mut u32, flags: u32) -> u32;
    fn UrlCreateFromPathW(path: *const u16, buffer: *mut u16, length: *mut u32, reserved: u32) -> u32;
    fn PathCreateFromUrlW(url: *const u16, buffer: *mut u16, length: *mut u32, reserved: u32) -> u32;
    fn UrlIsW(url: *const u16, what: u32) -> i32;
    fn PathIsURLW(url: *const u16) -> i32;
    fn UrlCompareW(one: *const u16, other: *const u16, slash: i32) -> i32;
    fn UrlGetLocationW(url: *const u16) -> u64;
    fn ParseURLW(url: *const u16, parsed: *mut Parsed) -> u32;
}
#[bridge::import]
#[link(name = "urlmon", kind = "raw-dylib")]
extern "system" {
    fn CoInternetParseUrl(url: *const u16, action: u32, flags: u32, buffer: *mut u16, room: u32, length: *mut u32, reserved: u32) -> u32;
    fn CoInternetCombineUrl(base: *const u16, relative: *const u16, flags: u32, buffer: *mut u16, room: u32, length: *mut u32, reserved: u32) -> u32;
    fn IsValidURL(context: u64, url: *const u16, reserved: u32) -> u32;
    fn FindMimeFromData(context: u64, url: *const u16, data: *const u8, size: u32, proposed: *const u16, flags: u32, result: *mut u64, reserved: u32) -> u32;
    fn CreateUri(url: *const u16, flags: u32, reserved: u64, result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysFreeString(text: *mut u16);
}
#[repr(C)]
#[derive(Default)]
struct Parsed {
    size: u32,
    protocol: Word,
    protocol_length: u32,
    suffix: Word,
    suffix_length: u32,
    kind: u32,
}

fn shown(units: &[u16]) -> String {
    units.iter().take_while(|&&c| c != 0).map(|&c| if (32..127).contains(&c) { char::from(c as u8).into() } else { format!("{{{c:x}}}") }).collect()
}
/// Ruft mit 300 Zeichen Platz auf und zeigt, was herauskam.
unsafe fn ask(out: &mut String, name: &str, work: impl FnOnce(*mut u16, *mut u32) -> u32) {
    let (mut buffer, mut length) = ([0u16; 300], 300);
    let result = work(buffer.as_mut_ptr(), &mut length);
    *out += &format!("{name}: {result:x} {length} {}\n", if result as i32 >= 0 { shown(&buffer) } else { String::new() });
}
const TEXTS: [&str; 33] = ["http://Host/a/../b/./c d?x y#z w", "http://h", "a/../b c", "file:///C:/a/../b c%20d?x y#z", "C:\\a\\..\\b c", "\\\\s\\t\\..\\x y", "mailto:A b", "HTTP://H:80/%41", "http://h/a?b#c?d", "..",
    "abc:X/../y z", "  http://h/x  ", "file://C:/x", "file:/C:/x", "javascript:a b/c", "abc://H/a/../b c", "about:a b", "news:a b", "http:x", "/a/../b", "file://srv/a b", "ftp://h/a;b", "http://h/a/../../b", "https://u:p@H:443",
    "http://h/a&b[c]\\d?e&f[g]\\h#i&j", "file:///C:/a&b[c]\\d#e f?g h#i", "C:\\a&b#c[d", "/a/../../b", "a&b[c", "abc://h/a/../../b\\c&d", "file:///C:/../../x", "mailto:a&b?c d", "javascript:a/b?c d"];

unsafe fn cleaning(out: &mut String) {
    for text in TEXTS {
        let wide = crate::wide(text);
        for flags in [0, 0x2000_0000u32, 0x1000_0000, 0x0800_0000, 0x0400_0000, 0x2000_1000] {
            ask(out, &format!("sauber {text:?} {flags:x}"), |buffer, length| UrlCanonicalizeW(wide.as_ptr(), buffer, length, flags));
        }
        ask(out, &format!("umschreiben {text:?}"), |buffer, length| UrlEscapeW(wide.as_ptr(), buffer, length, 0));
    }
    let signs = " !\"#$%&'()*+,-./:;<=>@[\\]^_`{|}~\u{1}\u{7f}\u{e4}\u{20ac}";
    for start in ["", "http://h/", "mailto:", "abc:", "abc://h/", "file:///C:/"] {
        let wide = crate::wide(&(String::from(start) + &signs.replace('#', "")));
        for flags in [0, 0x1000u32, 0x2000, 0x3000, 0x4_0000, 0x0400_0000] {
            ask(out, &format!("Zeichen {start:?} {flags:x}"), |buffer, length| UrlEscapeW(wide.as_ptr(), buffer, length, flags));
        }
    }
    let path = crate::wide(&(String::from("C:\\x") + &signs.replace(['/', '\\', ':', '*', '<', '>', '|', '"', '\u{1}'], "")));
    ask(out, "Zeichen im Pfad", |buffer, length| UrlCreateFromPathW(path.as_ptr(), buffer, length, 0));
    let mut small = [0u16; 4];
    let mut length = 4;
    let result = UrlCanonicalizeW(crate::wide("http://h").as_ptr(), small.as_mut_ptr(), &mut length, 0);
    *out += &format!("klein {result:x} {length}");
    let mut narrow = [0u8; 40];
    length = 40;
    let result = UrlCanonicalizeA(c"http://h/a b".as_ptr().cast(), narrow.as_mut_ptr(), &mut length, 0x2000_0000);
    *out += &format!(" A {result:x} {length} {:?}\n", core::ffi::CStr::from_ptr(narrow.as_ptr().cast()));
    for (text, flags) in [("a%20b%zz%41?x%20y", 0u32), ("a%20b?x%20y", 0x0200_0000), ("%C3%A4%e4", 0), ("%C3%A4", 0x4_0000), ("%", 0), ("%4", 0)] {
        let mut wide = crate::wide(text);
        ask(out, &format!("zurück {text:?} {flags:x}"), |buffer, length| UrlUnescapeW(wide.as_mut_ptr(), buffer, length, flags));
        let result = UrlUnescapeW(wide.as_mut_ptr(), null_mut(), null_mut(), flags | 0x10_0000);
        *out += &format!("  am Platz {result:x} {}\n", shown(&wide));
    }
}
unsafe fn joining(out: &mut String) {
    for (base, relative) in [("http://h/a/b?c", "d"), ("http://h/a/b", "/d?e#f"), ("http://h/a/b", "../../../c d"), ("http://h/a/b", "?q"), ("http://h/a/b?x#y", "#q"), ("http://h/a", ""), ("file:///C:/a/b", "c d"),
        ("C:\\a\\b", "c"), ("a/b", "c"), ("http://h/a/b", "http:c"), ("http://h/a/b", "..\\x"), ("mailto:a", "b"), ("http://h/a/b", "C:\\x"), ("file:///C:/a/b", "/x"), ("file:///C:/a/b", "../../../x"),
        ("abc://h/a/b", "../c"), ("http://h/a/b", "\\\\s\\t"), ("http://h/a/b", "mailto:x"), ("http://h/a/b", "//x/y"), ("http://h/a/b?c", "."), ("javascript:a", "b"), ("file://s/t/u", "v"), ("file://s/t/u", "/x"), ("file://s/t/u", "../../../x"), ("file:///C:/a/b", ".."), ("http://h/a/b", "../../../../x/../y")] {
        let (one, two) = (crate::wide(base), crate::wide(relative));
        ask(out, &format!("zusammen {base} + {relative}"), |buffer, length| UrlCombineW(one.as_ptr(), two.as_ptr(), buffer, length, 0x2000_0000));
    }
}
unsafe fn looking(out: &mut String) {
    for text in ["http://h/a?b#c", "http:", "C:\\x", "abc", "abc:d", "file:///C:/a/", "mailto:x", "\\\\s\\t", ":x", "a b:c", "1a:b", "", "javascript:x", "news:x", "about:x", "vbscript:x", "shell:x", "res://a/b", "http://h", "http://h/d/",
        "http://h/d/?x", "file:///C:/a#b", "mailto:x#y", "abc://h#y", "snews:x", "nntp:x", "telnet:x", "ms-x:y", "local:x", "gopher:x", "wais:x", "mk:x", "https:x", "search:x", "x+y:z", "x_y:z"] {
        let wide = crate::wide(text);
        let kinds: Vec<bool> = (0..7).map(|what| UrlIsW(wide.as_ptr(), what) != 0).collect();
        let place = UrlGetLocationW(wide.as_ptr());
        let mut parsed = Parsed { size: size_of::<Parsed>() as u32, ..Parsed::default() };
        let result = ParseURLW(wide.as_ptr(), &mut parsed);
        *out += &format!("ist {text:?}: {} {kinds:?} Ort {} zerlegt {result:x}", PathIsURLW(wide.as_ptr()) != 0, if place == 0 { -1 } else { (place as i64 - wide.as_ptr() as i64) / 2 });
        if result == 0 {
            *out += &format!(" {} {} {} {}", parsed.protocol_length, (parsed.suffix as usize - wide.as_ptr() as usize) / 2, parsed.suffix_length, parsed.kind);
        }
        out.push('\n');
    }
    for text in ["HTTPS://u:p@h.example:81/a/b?c=d#e", "http://h/", "file:///C:/x", "mailto:a@b", "abc", "http://u@h", "http://u:@h:/x", "abc://u:p@h:5/x?q", "file://s/t?q", "ftp://h/x", "abc:x", "http:x", "news:a@b"] {
        let wide = crate::wide(text);
        for part in 0..8 {
            for flags in 0..2 {
                ask(out, &format!("Teil {text:?} {part} {flags}"), |buffer, length| UrlGetPartW(wide.as_ptr(), buffer, length, part, flags));
            }
        }
    }
    for text in ["file:///C:/a%20b/c", "file://C:/x", "file://server/share/a%23b", "file:C:/x", "http://h/x", "file:///C|/x", "file://localhost/C:/x", "file:///x/y", "C:\\x", "file:///C:/a?b#c", "file:///C:/%C3%A4%e4", "file:", "file:///",
        "file:////s/t", "FILE:/C:/x", "file:x", "file:///C:/a%2Fb", "file:///C:/a%00b"] {
        let wide = crate::wide(text);
        ask(out, &format!("Pfad zu {text:?}"), |buffer, length| PathCreateFromUrlW(wide.as_ptr(), buffer, length, 0));
    }
    for text in ["C:\\a b\\c#d%e", "\\\\server\\share\\x y", "x\\y", "http://h/x", "C:", "", "\\a", "C:\\a\\..\\b"] {
        let wide = crate::wide(text);
        ask(out, &format!("aus Pfad {text:?}"), |buffer, length| UrlCreateFromPathW(wide.as_ptr(), buffer, length, 0));
    }
    for text in ["www.x.example", "ftp.x.example", "C:\\x", "abc", "http://h", "\\\\s\\t", "mailto:a", "WWW.x", "/x"] {
        let wide = crate::wide(text);
        for flags in [0, 1, 2, 3, 4, 5, 7, 8, 9] {
            ask(out, &format!("davor {text:?} {flags}"), |buffer, length| UrlApplySchemeW(wide.as_ptr(), buffer, length, flags));
        }
    }
    for (one, other) in [("http://h/a/", "http://h/a"), ("http://H/a", "http://h/a"), ("http://h/%41", "http://h/A"), ("http://h/a", "http://h/A"), ("http://h", "http://h/"), ("a", "b"), ("http://h/a-b", "http://h/ab"), ("http://h/a b", "http://h/a%20b"), ("http://h/a//", "http://h/a"), ("http://h/a/../b", "http://h/b"), ("http://h:80/", "http://h/"), ("http://h/b", "http://h/B/")] {
        let (first, second) = (crate::wide(one), crate::wide(other));
        *out += &format!("Vergleich {one} {other}: {} {}\n", UrlCompareW(first.as_ptr(), second.as_ptr(), 0).signum(), UrlCompareW(first.as_ptr(), second.as_ptr(), 1).signum());
    }
}
unsafe fn internet(out: &mut String) {
    for text in ["http://H.example/a/../b c%20d?q#z", "file:///C:/a%20b", "C:\\a b", "abc", "mailto:a@b"] {
        let wide = crate::wide(text);
        // 4 (Anfang der Adresse) nennt bei Windows eine Länge, die nicht stimmt.
        for action in [1, 2, 3, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15, 16, 17, 99] {
            ask(out, &format!("Auftrag {text:?} {action}"), |buffer, length| CoInternetParseUrl(wide.as_ptr(), action, 0, buffer, 300, length, 0));
        }
    }
    let (base, mut small, mut length) = (crate::wide("http://h/a/b"), [0u16; 4], 0);
    ask(out, "zusammen", |buffer, length| CoInternetCombineUrl(base.as_ptr(), crate::wide("../c d").as_ptr(), 0, buffer, 300, length, 0));
    let result = CoInternetParseUrl(base.as_ptr(), 1, 0, small.as_mut_ptr(), 4, &mut length, 0);
    *out += &format!("klein {result:x} {length}");
    let result = CoInternetCombineUrl(base.as_ptr(), base.as_ptr(), 0, small.as_mut_ptr(), 4, &mut length, 0);
    *out += &format!(" {result:x} {length}\n");
    for text in ["http://h/", "abc", "C:\\x", "quatsch:x", "", "http://", "file:///C:/x", "mailto:x", "ftp:x", "abc:x", "about:x", "news:x", "javascript:x", "telnet:x", "shell:x", "res:x", "search:x", "\\\\s\\t", "/x", "C:x", "file:x", "https:", "mk:x", "local:x", "gopher:x", "vbscript:x", " http://h"] {
        *out += &format!("gültig {text:?} {:x}\n", IsValidURL(0, crate::wide(text).as_ptr(), 0));
    }
    let types: [(&[u8], &str, &str); 33] = [(b"<html><body>", "", ""), (b"\x89PNG\r\n\x1a\n....", "", ""), (b"GIF89a......", "", ""), (b"GIF87a", "", ""), (b"MZ\x90\0\x03\0\0\0", "", ""), (b"PK\x03\x04.....", "", ""),
        (b"%PDF-1.4....", "", ""), (b"hallo welt", "", ""), (b"\0\x01\x02\x03\x04\x05", "", ""), (b"\xff\xd8\xff\xe0....", "", ""), (b"hallo", "x.css", ""), (b"hallo", "", "text/html"), (b"", "http://h/a.png", ""),
        (b"<html>", "", "text/plain"), (b"BM........", "", ""), (b"RIFF....WAVE", "", ""), (b"hallo", "x.zzz", ""), (b"hallo", "http://h/x.txt?a.exe", ""), (b"PK\x03\x04.....", "", "a/b"),
        (b"MZ......", "", "text/plain"), (b"MZ......", "x.exe", "application/octet-stream"), (b"<?xml version=\"1.0\"?><a/>", "", ""), (b"\x1f\x8b\x08.....", "", ""), (b"  <HTML>", "", ""), (b"<!DOCTYPE html><p>", "", ""),
        (b"<script>x", "", ""), (b"x<b>y</b>", "", ""), (b"%!PS-Adobe", "", ""), (b"{\\rtf1 ", "", ""), (b"\xef\xbb\xbfabc", "", ""), (b"\xff\xfea\0b\0", "", ""), (b"Rar!\x1a\x07\0", "", ""), (b"\x89PNG\r\n\x1a\n", "", "image/gif")];
    for (data, url, proposed) in types {
        let mut room = vec![0u8; 512];
        room[..data.len()].copy_from_slice(data);
        let (address, given) = (crate::wide(url), crate::wide(proposed));
        *out += &format!("Art {} {url:?} {proposed:?}", data.escape_ascii());
        for flags in [0, 0x20] {
            let mut result = 0;
            let pick = |text: &str, wide: &Vec<u16>| if text.is_empty() { core::ptr::null() } else { wide.as_ptr() };
            let status = FindMimeFromData(0, pick(url, &address), if data.is_empty() { core::ptr::null() } else { room.as_ptr() }, data.len() as u32, pick(proposed, &given), flags, &mut result, 0);
            *out += &format!(" {status:x} {}", if result == 0 { "-".into() } else { shown(core::slice::from_raw_parts(result as *const u16, 40).split(|&c| c == 0).next().unwrap_or(&[])) });
        }
        out.push('\n');
    }
}
/// Welche Anfänge für HTML gelten, jeweils vorn, nach Leerraum, nach Text und ohne `>`
unsafe fn tags(out: &mut String) {
    for tag in ["!doctype html", "!DOCTYPE", "!--", "a", "a href=x", "address", "b", "base", "blockquote", "body", "br", "center", "code", "div", "em", "font", "form", "frameset", "h1", "h2", "h3", "head", "hr", "html", "i", "iframe", "img", "input", "isindex", "li",
        "link", "listing", "meta", "ol", "p", "plaintext", "pre", "script", "select", "span", "strong", "style", "table", "td", "title", "tr", "tt", "u", "ul", "xmp", "?xml", "/html", "/body", "channel", "rss", "svg"] {
        *out += &format!("Marke {tag}");
        for text in [format!("<{tag}>x"), format!(" \n<{tag}>x"), format!("abc <{tag}>x"), format!("<{tag}"), format!("<{}>x", tag.to_ascii_uppercase()), format!("<{tag}>x</{tag}>"), format!("<{tag} x=y>")] {
            let mut room = vec![0u8; 512];
            room[..text.len()].copy_from_slice(text.as_bytes());
            let mut result = 0;
            FindMimeFromData(0, core::ptr::null(), room.as_ptr(), text.len() as u32, core::ptr::null(), 0, &mut result, 0);
            *out += &format!(" {}", if result == 0 { "-".into() } else { shown(core::slice::from_raw_parts(result as *const u16, 40).split(|&c| c == 0).next().unwrap_or(&[])) });
        }
        out.push('\n');
    }
}
unsafe fn uris(out: &mut String) {
    let at = |object: u64, number: usize| (object as *const *const usize).read().add(number).read();
    for (text, flags) in [("http://us:pw@H.Example.com:81/a/../b c.txt?q=1#fr", 0x100u32), ("file:///C:/a%20b.txt", 0x100), ("abc", 1), ("abc", 0), ("mailto:x@y.example", 0x100), ("https://h", 0x100), ("C:\\a b", 4), ("C:\\a b", 0),
        ("http://192.0.2.1:80/x.y/z", 0x100), ("http://[2001:db8::1]/", 0x100), ("http://a.b.example.com", 0), ("http://H/a/../b c", 0x10), ("http://h:99999/", 0), ("", 0), ("abc:x/y.z?q", 0x100), ("http://u@h/?#", 0x100), ("ftp://h/x", 0x100), ("http://H:80/A b/../c?d e#f g", 0x10), ("http://[2001:db8::1]:81/", 0x100), ("abc://h/a&b[c] d\\e?f g", 0x100), ("javascript:a/b c", 0x100), ("file:///C:/a b#c d?e", 0x100), ("abc:x/y z", 0x10), ("http://h/a&b[c]\\d<?e f&g[h]<#i j", 0x100), ("http://h/a<b>", 0x10), ("mailto:a&b c", 0x100)] {
        let mut uri = 0;
        let result = CreateUri(crate::wide(text).as_ptr(), flags, 0, &mut uri);
        *out += &format!("Uri {text:?} {flags:x} {result:x}");
        if result != 0 || uri == 0 {
            out.push('\n');
            continue;
        }
        let mut has = 0;
        bridge::call!(at(uri, 26); unsafe extern "system" fn(u64, *mut u32) -> u32; uri, &mut has);
        *out += &format!(" hat {has:x}");
        for which in 0..15 {
            let (mut value, mut length) = (0u64, 99);
            let result = bridge::call!(at(uri, 3); unsafe extern "system" fn(u64, u32, *mut u64, u32) -> u32; uri, which, &mut value, 0);
            let text = if value == 0 { "0".into() } else { shown(core::slice::from_raw_parts(value as *const u16, 99)) };
            let second = bridge::call!(at(uri, 4); unsafe extern "system" fn(u64, u32, *mut u32, u32) -> u32; uri, which, &mut length, 0);
            *out += &format!(" |{which}:{result:x} {text} {second:x} {length}");
            SysFreeString(value as *mut u16);
        }
        for which in 15..19 {
            let (mut value, mut there) = (99, 9);
            let result = bridge::call!(at(uri, 5); unsafe extern "system" fn(u64, u32, *mut u32, u32) -> u32; uri, which, &mut value, 0);
            bridge::call!(at(uri, 6); unsafe extern "system" fn(u64, u32, *mut i32) -> u32; uri, which, &mut there);
            *out += &format!(" |{which}:{result:x} {} {there}", value as i32);
        }
        out.push('\n');
        bridge::call!(at(uri, 2); unsafe extern "system" fn(u64) -> u32; uri);
    }
}

pub fn run() -> String {
    let mut out = String::new();
    unsafe {
        cleaning(&mut out);
        joining(&mut out);
        looking(&mut out);
        internet(&mut out);
        tags(&mut out);
        uris(&mut out);
    }
    out
}
