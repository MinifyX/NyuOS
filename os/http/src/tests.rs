// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{body::Body, cookies::Jar, date::Date, head::*, unpack::Unpack, uri, url::*, Broken};

#[test]
fn addresses() {
    let look = |url: &str| split(url).map(|p| (p.kind, [&url[p.user], &url[p.password], &url[p.host], &url[p.path], &url[p.extra]].join("|"), p.port));
    // Gemessen an Windows 11
    for (url, wanted) in [
        ("http://example.com", Ok((Scheme::Http, "||example.com||", 80))),
        ("HTTP://Example.COM:8080/a/b?c=d#e", Ok((Scheme::Http, "||Example.COM|/a/b|?c=d#e", 8080))),
        ("https://u:p@example.com:444/x", Ok((Scheme::Https, "u|p|example.com|/x|", 444))),
        ("http://u@example.com/", Ok((Scheme::Http, "u||example.com|/|", 80))),
        ("http://example.com?x", Ok((Scheme::Http, "||example.com||?x", 80))),
        ("ftp://example.com/", Ok((Scheme::Ftp, "||example.com|/|", 0))),
        ("http://example.com:/", Ok((Scheme::Http, "||example.com|/|", 80))),
        ("http://example.com:0/", Ok((Scheme::Http, "||example.com|/|", 0))),
        ("http://[2001:db8::1]:81/x", Ok((Scheme::Http, "||[2001:db8::1]|/x|", 81))),
        ("http://a@b@c/", Ok((Scheme::Http, "a||b@c|/|", 80))),
        ("http://a:b:c@d/", Ok((Scheme::Http, "a|b:c|d|/|", 80))),
        ("http://:pw@d/", Ok((Scheme::Http, "|pw|d|/|", 80))),
        ("http://example.com//x", Ok((Scheme::Http, "||example.com|//x|", 80))),
        ("example.com/x", Err(Bad::Scheme)), ("", Err(Bad::Scheme)), (" http://a/", Err(Bad::Scheme)), ("file:///c:/x", Err(Bad::Scheme)),
        ("http://", Err(Bad::Address)), ("http:///x", Err(Bad::Address)), ("http:/x", Err(Bad::Address)), ("http:example.com", Err(Bad::Address)),
        ("http://a:65536/", Err(Bad::Address)), ("http://a:abc/", Err(Bad::Address)), ("http://2001:db8::1/", Err(Bad::Address)),
        ("http://[::1/", Err(Bad::Address)), ("http://[::1]x/", Err(Bad::Address)), ("http://a:+1/", Err(Bad::Address)),
    ] {
        assert_eq!(look(url), wanted.map(|(kind, text, port)| (kind, text.to_string(), port)), "{url}");
    }
}
#[test]
fn following() {
    let base = Target::read("https://Example.test/a/b?c=d").unwrap();
    assert_eq!((base.url(), base.authority()), ("https://example.test/a/b?c=d".into(), "example.test".into()));
    for (to, wanted) in [("/x", "https://example.test/x"), ("x", "https://example.test/a/x"), ("?y", "https://example.test/a/b?y"), ("", "https://example.test/a/b?c=d"),
        ("../../../x/./y/..", "https://example.test/x/"), ("//b.test:8/z", "https://b.test:8/z"), ("http://b.test", "http://b.test/"),
        ("http://b.test:443/#anker", "http://b.test:443/"), ("x y\"?ü|", "https://example.test/a/x%20y%22?%C3%BC%7C"), ("a?b=http://c", "https://example.test/a/a?b=http://c"),
        ("http://[2001:DB8::1]:81/x", "http://[2001:db8::1]:81/x"), ("/a\r\nX: y", "https://example.test/a%0D%0AX:%20y")] {
        assert_eq!(base.follow(to).unwrap().url(), wanted, "{to}");
    }
    for bad in ["ftp://a/", "javascript:alert(1)", "http://a b/", "file:///x", "http://", "http://a\r\nb/"] {
        assert!(base.follow(bad).is_none(), "{bad}");
    }
    for bad in ["", "a b", "a/b", "a:80", "http://a", "a\r\nb", "[::1", "a@b"] {
        assert!(!is_host(bad), "{bad}");
    }
    assert!(is_host("a-b_c.test") && is_host("::1") && is_host("[::1]"));
    assert_eq!(escape("/ü %20\"#", Escape { path: false, query: false, percent: false, hash: false }), "/%C3%BC %20\"#");
    assert_eq!(escape("/ %20#", Escape { path: true, query: true, percent: true, hash: true }), "/%20%2520%23");
    assert_eq!(unescape("a%20b%C3%BC%zz%"), "a bü%zz%");
}
#[test]
fn heads() {
    let text = b"HTTP/1.1 200 Alles gut\r\nSet-Cookie: a=1\r\nX-B:  2 \r\nContent-Length: 3\r\nset-cookie: b=2\r\nX-A:\r\n\r\nabc";
    let (head, used) = Head::read(text).unwrap().unwrap();
    assert_eq!((used, head.code, &head.reason[..]), (text.len() - 3, 200, "Alles gut"));
    assert_eq!(head.text("\r\n"), "HTTP/1.1 200 Alles gut\r\nContent-Length: 3\r\nSet-Cookie: a=1\r\nset-cookie: b=2\r\nX-B: 2\r\nX-A: \r\n\r\n");
    assert!((1..used).all(|end| Head::read(&text[..end]) == Ok(None)));
    assert_eq!(Head::read(b"HTTP/1.0 404\n\n").unwrap().unwrap().0.code, 404);
    for bad in ["das ist kein HTTP", "HTTP/1.1 2x0 A\r\n\r\n", "HTTP/1.1 20 A\r\n\r\n", "HTTP/1.1 200 A\r\nX : 1\r\n\r\n", "HTTP/1.1 200 A\r\n X: 1\r\n\r\n",
        "HTTP/1.1 200 A\r\nX\r\n\r\n", "HTTP/1.1 200 A\r\nX: a\rb\r\n\r\n", "HTTP/x.1 200 A\r\n\r\n"] {
        assert_eq!(Head::read(bad.as_bytes()), Err(Broken), "{bad}");
    }
    assert_eq!(Head::read(&[b"HTTP/1.1 200 A\r\nX: ".to_vec(), vec![b'x'; LONGEST]].concat()), Err(Broken));
    let mut headers = Headers::default();
    for name in ["X-Z", "User-Agent", "Connection", "Host", "Accept", "X-A"] {
        headers.add(name, "1");
    }
    assert_eq!(headers.0.iter().map(|one| &one.0[..]).collect::<Vec<_>>(), ["Connection", "Accept", "Host", "User-Agent", "X-Z", "X-A"]);
    assert!(headers.remove("HOST") && !headers.remove("Host") && !is_name("a b") && !is_name("") && !is_value("a\r\nb"));
}
fn body(headers: &str, method: &str, bytes: &[u8]) -> Result<(String, usize, bool), Broken> {
    let head = Head::read(format!("HTTP/1.1 {}\r\n\r\n", headers).as_bytes())?.unwrap().0;
    let mut whole = None;
    for step in [1, 3, 4096] {
        let (mut body, mut out, mut used) = (head.body(method)?, Vec::new(), 0);
        for part in bytes.chunks(step) {
            used += body.feed(part, &mut out)?;
        }
        let result = (String::from_utf8(out).unwrap(), used, body.is_done());
        assert_eq!(whole.get_or_insert(result.clone()), &result);
    }
    Ok(whole.unwrap())
}
#[test]
fn bodies() {
    let chunked = "200 A\r\nTransfer-Encoding: chunked";
    let good = |text: &str, used, done| Ok((text.to_string(), used, done));
    assert_eq!(body("200 A\r\nContent-Length: 3", "GET", b"abcdef"), good("abc", 3, true));
    assert_eq!(body("200 A\r\nContent-Length: 3, 3", "GET", b"ab"), good("ab", 2, false));
    assert_eq!(body("200 A", "GET", b"abcdef"), good("abcdef", 6, false));
    for (head, method) in [("204 A", "GET"), ("304 A\r\nContent-Length: 4", "GET"), ("200 A\r\nContent-Length: 4", "HEAD")] {
        assert_eq!(body(head, method, b"abcd"), good("", 0, true));
    }
    assert_eq!(body(chunked, "GET", b"5\r\nhallo\r\n1;x=y\r\n \r\nA \n0123456789\n0\r\nX: 1\r\n\r\nrest"), good("hallo 0123456789", 45, true));
    for bad in [&b"x\r\n"[..], b"\r\n", b"-1\r\n", b"1\r\nab\r\n", b"1000000000000000\r\n", b"0x1\r\n"] {
        assert_eq!(body(chunked, "GET", bad), Err(Broken), "{bad:?}");
    }
    let mut endless = Body::chunks();
    assert_eq!(endless.feed(&[b'1'; 5000], &mut Vec::new()), Err(Broken));
    for bad in ["200 A\r\nContent-Length: 3\r\nContent-Length: 4", "200 A\r\nContent-Length: -1", "200 A\r\nContent-Length: 99999999999999999999", "200 A\r\nContent-Length:",
        "200 A\r\nTransfer-Encoding: gzip, chunked", "200 A\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked"] {
        assert_eq!(body(bad, "GET", b""), Err(Broken), "{bad}");
    }
}
#[test]
fn dates() {
    let wanted = Date { year: 2026, month: 1, day: 1, hour: 12, minute: 34, second: 56 };
    for text in ["Thu, 01 Jan 2026 12:34:56 GMT", "Thursday, 01-Jan-26 12:34:56 GMT", "Thu Jan  1 12:34:56 2026"] {
        assert_eq!(Date::read(text), Some(wanted), "{text}");
    }
    assert_eq!((wanted.weekday(), wanted.seconds()), (4, 1_767_270_896));
    assert_eq!(Date::read("Thu, 29 Feb 2024 00:00:00 GMT").unwrap().seconds(), 1_709_164_800);
    assert_eq!(Date::read("Thu, 01 Jan 1970 00:00:00 GMT").unwrap().seconds(), 0);
    for bad in ["", "Thu, 29 Feb 2025 00:00:00 GMT", "Thu, 01 Jan 2026 24:00:00 GMT", "Thu, 01 Xyz 2026 12:00:00 GMT", "01 Jan 2026", "0 Jan 2026 1:1:1"] {
        assert_eq!(Date::read(bad), None, "{bad}");
    }
}
#[test]
fn cookies() {
    let target = |url: &str| Target::read(url).unwrap();
    let (mut jar, home, now) = (Jar::default(), target("https://www.example.test/a/b?c"), 1_767_270_896);
    for line in ["a=1", "b=2; Domain=.Example.TEST; Path=/", "c=3; Secure; Path=/", "d=4; Domain=test", "e=5; Domain=other.test", "f=6; Max-Age=0", "g=7; Max-Age=10; Path=/",
        "h=8; Expires=Thu, 01 Jan 2026 12:34:57 GMT; Path=/", "i=9; Expires=Thu, 01 Jan 2025 12:34:57 GMT", "unsinn", "=x", "a=2"] {
        jar.take(&home, line, now);
    }
    let give = |jar: &Jar, url: &str, now| jar.give(&target(url), now).unwrap_or_default();
    assert_eq!(give(&jar, "https://www.example.test/a/x", now), "a=2; h=8; g=7; c=3; b=2");
    assert_eq!(give(&jar, "https://www.example.test/ab", now + 5), "g=7; c=3; b=2");
    assert_eq!(give(&jar, "http://mail.example.test/a", now), "b=2");
    assert_eq!(give(&jar, "http://boeseexample.test/a", now), "");
    jar.take(&target("http://www.example.test/"), "c=falsch; Path=/", now);
    jar.take(&target("http://www.example.test/"), "s=1; Secure", now);
    assert_eq!(give(&jar, "https://www.example.test/", now + 99), "c=3; b=2");
    jar.take(&home, "b=; Domain=example.test; Path=/; Max-Age=-5", now);
    assert_eq!(give(&jar, "http://www.example.test/", now + 99), "");
    let numbers = target("http://192.0.2.1/");
    jar.take(&numbers, "n=1; Domain=2.1", now);
    assert_eq!(jar.give(&numbers, now), None);
    (0..3000).for_each(|number| {
        jar.take(&numbers, &format!("k{number}=1"), now);
    });
    assert_eq!(jar.give(&numbers, now).unwrap().split("; ").count(), 50);
}
#[test]
fn unpacking() {
    let data = include_bytes!("../pruef/gepackt.bin");
    let mut rest = &data[..];
    let mut part = || {
        let (length, after) = rest.split_first_chunk()?;
        let (now, later) = after.split_at(u32::from_le_bytes(*length) as usize);
        rest = later;
        Some(now)
    };
    let plain = part().unwrap();
    let mut seed = 1u32;
    while let Some(packed) = part() {
        let gzip = packed[0] == 0x1f;
        for step in [1, 1000, usize::MAX] {
            let (mut unpack, mut out) = (Unpack::new(gzip), Vec::new());
            packed.chunks(step).for_each(|part| unpack.feed(part, &mut out).unwrap());
            assert!(unpack.is_done() && out == plain);
        }
        for _ in 0..300 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let mut bad = packed.to_vec();
            let at = seed as usize / 8 % bad.len();
            bad[at] ^= 1 << (seed % 8);
            let (mut unpack, mut out) = (Unpack::new(gzip), Vec::new());
            // Zeit, Name und System im Kopf von gzip prüft niemand.
            assert!(unpack.feed(&bad, &mut out).is_err() || !unpack.is_done() || out == plain, "Byte {at}");
        }
    }
}
#[test]
fn names() {
    // Die beiden längeren aus RFC 3492, 7.1
    for (name, wanted) in [("example.test", "example.test"), ("Bücher.test", "xn--bcher-kva.test"), ("münchen", "xn--mnchen-3ya"), ("ü", "xn--tda"), ("faß.test", "xn--fa-hia.test"),
        ("ليهمابتكلموشعربي؟", "xn--egbpdaj6bu4bxfgehfvwxn"), ("porquénopuedensimplementehablarenespañol", "xn--porqunopuedensimplementehablarenespaol-fmd56a"),
        ("他们为什么不说中文", "xn--ihqwcrb4cv8a8dqg056pqjye")] {
        assert_eq!(ascii(name).as_deref(), Some(wanted), "{name}");
    }
    assert_eq!(ascii(&"ü".repeat(64)), None);
}

/// Gemessen mit InternetCanonicalizeUrl und InternetCombineUrl unter Windows 11
#[test]
fn addresses_like_wininet() {
    let usual = uri::Clean::USUAL;
    for (text, how, result) in [
        ("http://Host/a/../b/./c d?x y#z w", usual, "http://host/b/c%20d?x y#z w"),
        ("http://host", usual, "http://host/"),
        ("HTTP://HOST:80/%7ea/%2541", usual, "http://host/%7ea/%2541"),
        ("http://host/\u{e4}\u{20ac}", usual, "http://host/%E4\u{20ac}"),
        ("ftp://h:21/a b", usual, "ftp://h/a%20b"),
        ("http://h/../x", usual, "http://h/../x"),
        ("abc://H/a/../b c", usual, "abc://H/b%20c"),
        ("a/../b c", usual, "b%20c"),
        ("file://C:\\a b", usual, "file://C:\\a%20b"),
        ("a b", usual, "a%20b"),
        ("http://h/a\\b", usual, "http://h/a/b"),
        (" http://h/ ", usual, "http://h/"),
        ("http://h/%zz<>\"{}|^`", usual, "http://h/%zz%3C%3E%22%7B%7D%7C%5E%60"),
        ("http://Host/a/../b/./c d?x y#z w", uri::Clean { escape: false, ..usual }, "http://host/b/c d?x y#z w"),
        ("http://Host/a/../b/./c d?x y#z w", uri::Clean { dots: false, ..usual }, "http://host/a/../b/./c%20d?x y#z w"),
        ("http://Host/a/../b/./c d?x y#z w", uri::Clean { only_spaces: true, ..usual }, "http://host/b/c%20d?x%20y#z%20w"),
        ("http://h/%41%20", uri::Clean { unescape: true, ..usual }, "http://h/A"),
    ] {
        assert_eq!(uri::canonical(text, how), result, "{text}");
    }
    for (base, relative, result) in [
        ("http://h/a/b?c", "d", "http://h/a/d"), ("http://h/a/b", "/d?e#f", "http://h/d?e#f"), ("http://h/a/b", "//x/y", "http://x/y"),
        ("http://h/a/b", "https://z/", "https://z/"), ("http://h/a/b", "?q", "http://h/a/b?q"), ("http://h/a/b", "#q", "http://h/a/b#q"),
        ("http://h/a/b/", "../../../c d", "http://h/c%20d"), ("http://h", "c", "http://h/c"), ("http://h/a", "", "http://h/"), ("a", "b", "b"),
        ("http://h/a?b/c", "d", "http://h/d"), ("http://h/a/b", "..", "http://h/"), ("http://h/a", "./x/", "http://h/x/"),
    ] {
        assert_eq!(uri::combine(base, relative, usual), result, "{base} + {relative}");
    }
    for bad in ["host/a", "http:/x", "http://", ""] {
        assert_eq!(uri::split(bad), Err(uri::Bad::Scheme), "{bad}");
    }
    assert_eq!(uri::split("http://h:99999/"), Err(uri::Bad::Address));
    assert_eq!(uri::file("/C:/a%20b"), "C:\\a b");
}
#[test]
fn cookies_like_wininet() {
    let target = |url: &str| Target::read(url).unwrap();
    let (mut jar, at) = (Jar::oldest_first(), target("http://cook.example/x/y"));
    let show = |jar: &Jar, hidden| jar.show(&target("http://cook.example/x/z"), 1_767_270_896, None, hidden).unwrap_or_default();
    for (line, result) in [("a=1; expires=Thu, 01 Jan 2099 00:00:00 GMT; path=/x", "a=1"), ("b=2; secure", "a=1"), ("d=4; path=/x", "a=1; d=4")] {
        jar.take(&at, line, 1_767_270_896);
        assert_eq!(show(&jar, false), result);
    }
    jar.take(&at, "a=3; path=/x", 1_767_270_896);
    jar.take(&at, "h=1; path=/x; httponly", 1_767_270_896);
    assert_eq!((show(&jar, false), show(&jar, true)), ("a=3; d=4".into(), "a=3; d=4; h=1".into()));
}
/// Vergleicht mit dem, was ein Messprogramm auf echtem Windows ausgegeben hat.
#[test]
fn addresses_like_shlwapi() {
    use crate::shell;
    let texts = ["http://Host/a/../b/./c d?x y#z w", "http://h", "a/../b c", "a b", "file:///C:/a b%20c", "C:\\a\\..\\b c", "\\\\s\\t\\x y", "mailto:A b", "http://h/\u{20ac}\u{e4}", "HTTP://H:80/%41",
        "http://h/a?b#c?d", "./x", "..", "abc:X/../y z", "  http://h/x  ", "http://h/%", "file://C:/x", "javascript:a b"];
    let pairs = [("http://h/a/b?c", "d"), ("http://h/a/b", "/d?e#f"), ("http://h/a/b", "../../../c d"), ("http://h/a/b", "?q"), ("http://h/a/b", "#q"), ("http://h/a", ""), ("file:///C:/a/b", "c d"),
        ("C:\\a\\b", "c"), ("a/b", "c"), ("http://h/a/b", "http:c"), ("http://h/a/b", "https:c"), ("http://h/a/b", "..\\x"), ("mailto:a", "b"), ("http://h/a/b", "C:\\x")];
    let files = ["file:///C:/a%20b/c", "file://C:/x", "file://server/share/a%23b", "file:C:/x", "http://h/x", "file:///C|/x", "file://localhost/C:/x", "file:///x/y", "C:\\x", "file:///C:/a?b#c"];
    let paths = ["C:\\a b\\c#d%e", "\\\\server\\share\\x y", "x\\y", "http://h/x", "C:", "C:\\\u{e4}\u{20ac}"];
    let bare = ["www.x.example", "ftp.x.example", "C:\\x", "abc", "http://h", "x.example/a", "\\\\s\\t", "mailto:a"];
    let mut wrong = String::new();
    for line in include_str!("shell.txt").lines() {
        let part: Vec<&str> = line.split(' ').collect();
        let (at, flags) = (part[1].parse::<usize>().unwrap_or(0), part.get(2).map_or(0, |flags| u32::from_str_radix(flags, 16).unwrap_or(0)));
        let (skip, result) = match part[0] {
            "kanon" => (5, Some(shell::canonical(texts[at], flags))),
            "verbinden" => (5, Some(shell::combine(pairs[at].0, pairs[at].1, if flags == 1 { 0x2000_0000 } else { 0 }))),
            "umschreiben" => (4, Some(shell::escape(texts[at], 0))),
            "segment" => (3, Some(shell::escape("a/b?c#d e%f\u{e4}\u{20ac}+&=;", 0x3000))),
            "utf8" => (3, Some(shell::escape("a/b?c#d e%f\u{e4}\u{20ac}", 0x4_2000))),
            "alles" => (3, Some(shell::escape(" !\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~", 0x3000))),
            "zu" => (5, shell::to_path(files[part[2].parse::<usize>().unwrap()])),
            "von" if part[2] != "3" => (5, Some(shell::from_path(paths[part[2].parse::<usize>().unwrap()]))),
            "davor" => (5, shell::apply(bare[at], flags)),
            _ => continue,
        };
        let shown: String = result.unwrap_or_default().chars().map(|c| if (' '..='~').contains(&c) { c.into() } else { format!("{{{:x}}}", u32::from(c)) }).collect();
        let expected = line.splitn(skip + 1, ' ').nth(skip).unwrap_or("");
        if shown != expected {
            wrong += &format!("{line}\n  wir: {shown}\n");
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
}

/// Dieselben Zeilen, die das Prüfprogramm auf echtem Windows ausgegeben hat, soweit sie nur vom Text abhängen
#[test]
fn shell_like_windows() {
    use crate::shell::{self, Missing};
    let lines = include_str!("../../windows/pruefung/src/urls.txt");
    fn quoted(text: &str) -> Option<(String, &str)> {
        let (mut out, mut chars) = (String::new(), text.strip_prefix('"')?.char_indices());
        while let Some((at, c)) = chars.next() {
            match c {
                '"' => return Some((out, text[at + 2..].trim_start_matches([' ', ':']))),
                '\\' => out.push(chars.next()?.1),
                c => out.push(c),
            }
        }
        None
    }
    let (mut wrong, mut count) = (String::new(), 0);
    let signs = " !\"$%&'()*+,-./:;<=>@[\\]^_`{|}~\u{1}\u{7f}\u{e4}\u{20ac}";
    for line in lines.lines() {
        let (name, rest) = line.split_once(" \"").map_or((line, ""), |(name, _)| (name, &line[name.len() + 1..]));
        let number = |text: &str| u32::from_str_radix(text.split([':', ' ']).next().unwrap(), 16).unwrap();
        let after = |text: &str| text.split_once(": ").map_or(String::new(), |one| one.1.into());
        let (expected, result) = if let Some(rest) = line.strip_prefix("zusammen ").filter(|_| line.contains(" + ")) {
            let (pair, expected) = rest.split_once(": 0 ").unwrap();
            let (base, relative) = pair.split_once(" + ").unwrap();
            (format!("0 {expected}"), Ok(shell::combine(base, relative, shell::ESCAPE)))
        } else {
            let Some((text, rest)) = quoted(rest) else { continue };
            match name {
                "sauber" => (after(rest), Ok(shell::canonical(&text, number(rest)))),
                "umschreiben" => (rest.into(), Ok(shell::escape(&text, 0))),
                "Zeichen" => (after(rest), Ok(shell::escape(&(text + signs), number(rest)))),
                "Teil" if !rest.starts_with('0') && &rest[2..3] == "0" => (after(rest), shell::part(&text, number(rest)).map_err(|missing| match missing {
                    Missing::Never => "80004005",
                    Missing::Here => "80070057",
                    Missing::Unknown => "8000ffff",
                })),
                "Pfad zu" => (rest.into(), if shell::is(&text, 3) { shell::to_path(&text).ok_or("80070057") } else { continue }),
                "aus Pfad" if !shell::is(&text, 0) => (rest.into(), Ok(shell::from_path(&text))),
                "davor" => (after(rest), shell::apply(&text, number(rest)).ok_or("1")),
                "ist" => {
                    let shown = format!("true {:?}", (0..7).map(|what| shell::is(&text, what)).collect::<Vec<_>>());
                    let expected = rest.split_once(" Ort").unwrap().0;
                    if shell::is(&text, 0) && shown != expected {
                        wrong += &format!("{line}\n  wir: {shown}\n");
                    }
                    continue;
                }
                _ => continue,
            }
        };
        let shown = match result {
            Ok(text) => {
                let shown: String = text.chars().map(|c| if (' '..='~').contains(&c) { c.into() } else { format!("{{{:x}}}", u32::from(c)) }).collect();
                format!("0 {} {shown}", text.chars().count())
            }
            Err(error) => format!("{error} 300 "),
        };
        count += 1;
        if shown != expected {
            wrong += &format!("{line}\n  wir: {shown}\n");
        }
    }
    assert!(count > 400, "nur {count} Zeilen verglichen");
    assert!(wrong.is_empty(), "\n{wrong}");
}
