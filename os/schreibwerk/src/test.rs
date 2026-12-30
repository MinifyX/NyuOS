// SPDX-License-Identifier: GPL-2.0-or-later
use super::{encode::*, *};
use std::{borrow::ToOwned, format, string::ToString, vec};

fn whole(document: &Document) -> String {
    document.rope().slice(0..document.rope().len())
}
fn dice(seed: u32) -> impl FnMut(usize) -> usize {
    let mut seed = seed;
    move |below| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 8) as usize % below
    }
}

/// Tausende zufällige Änderungen, daneben derselbe Text am Stück
#[test]
fn rope_is_a_text() {
    let mut roll = dice(3);
    let words = ["a", "äö", "\n", "\r\n", "😀", "Zeile\nzwei\n", "", "x\r"];
    let mut plain = "Wört \n".repeat(6000);
    let mut rope = Rope::new(&plain);
    for round in 0..3000 {
        let mut ends = [roll(plain.len() + 1), 0];
        ends[1] = ends[0] + if round % 50 == 0 { roll(30_000) } else { roll(12) };
        let [from, to] = ends.map(|end| (0..=end.min(plain.len())).rev().find(|end| plain.is_char_boundary(*end)).unwrap());
        let text = if round % 70 == 0 { "lang\nund länger ".repeat(2000) } else { words[roll(words.len())].to_owned() };
        plain.replace_range(from..to, &text);
        rope.replace(from..to, &text);
        assert_eq!((rope.len(), rope.lines()), (plain.len(), plain.matches('\n').count() + 1));
        let at = (0..=roll(plain.len() + 1)).rev().find(|at| plain.is_char_boundary(*at)).unwrap();
        assert_eq!(rope.line_at(at), plain[..at].matches('\n').count());
        assert_eq!(rope.chars(at).take(5).collect::<String>(), plain[at..].chars().take(5).collect::<String>());
        assert_eq!(rope.chars_before(at).take(5).collect::<String>(), plain[..at].chars().rev().take(5).collect::<String>());
        let line = roll(rope.lines());
        let want = plain.split('\n').nth(line).unwrap();
        let want = if line + 1 < rope.lines() { want.strip_suffix('\r').unwrap_or(want) } else { want };
        assert_eq!(rope.slice(rope.line(line)), want);
    }
    assert_eq!(rope.slice(0..rope.len()), plain);
    let empty = Rope::default();
    assert_eq!((empty.lines(), empty.line(0), empty.line_start(5), empty.line_at(0)), (1, 0..0, 0, 0));
}

/// Öffnen und Speichern ändert kein Byte.
#[test]
fn files_stay_the_same() {
    let utf16 = |text: &str, mark: bool| text.encode_utf16().flat_map(u16::to_le_bytes).fold(if mark { vec![0xff, 0xfe] } else { vec![] }, |mut all, byte| {
        all.push(byte);
        all
    });
    let every: Vec<u8> = (0..=255).collect();
    for (bytes, kind, mark) in [
        (b"".to_vec(), Charset::Utf8, false),
        ("Grüße 😀\r\nzwei\ndrei\rvier".as_bytes().to_vec(), Charset::Utf8, false),
        ("\u{feff}Marke\n".as_bytes().to_vec(), Charset::Utf8, true),
        (b"Gr\xfc\xdfe \x80\r\n".to_vec(), Charset::Ansi, false),
        (every, Charset::Ansi, false),
        (utf16("Hallo Welt 😀\r\n", true), Charset::Utf16Le, true),
        (utf16("Hallo Welt\r\n", false), Charset::Utf16Le, false),
        (b"\xfe\xff\0H\0i".to_vec(), Charset::Utf16Be, true),
        (b"alter\rMac\r".to_vec(), Charset::Utf8, false),
    ] {
        let document = Document::open(&bytes);
        assert_eq!(document.encoding, Encoding { kind, mark });
        assert!(!document.damaged && !document.is_changed());
        assert_eq!(document.bytes().unwrap(), bytes);
    }
    assert!(Document::open(b"\xff\xfe\0\xd8").damaged);
    assert!(Document::open_as(b"\xfc", UTF8).damaged);
    let mut document = Document::open(b"\xfc");
    document.insert("😀");
    assert_eq!(document.bytes(), Err(Unknown('😀')));
}

#[test]
fn endings() {
    for (text, ending) in [("", Ending::CrLf), ("a", Ending::CrLf), ("a\nb\r\nc\n", Ending::Lf), ("a\r\nb", Ending::CrLf), ("a\rb", Ending::Cr), ("a\rb\n", Ending::Lf)] {
        assert_eq!(Ending::of(text), ending, "{text:?}");
    }
    let mut document = Document::new("a\r\nb", UTF8);
    document.go(4, false);
    document.insert("\nc\n");
    assert_eq!(whole(&document), "a\r\nb\r\nc\r\n");
    document.set_ending(Ending::Lf);
    assert_eq!((whole(&document).as_str(), document.selection.caret), ("a\nb\nc\n", 6));
    assert!(document.is_changed());
    document.set_ending(Ending::Cr);
    assert_eq!(document.bytes().unwrap(), b"a\rb\rc\r");
    assert_eq!(document.rope().lines(), 4);
    // Rückgängig nimmt auch die Zeilenenden selbst zurück.
    document.undo();
    assert_eq!((document.ending(), whole(&document).as_str()), (Ending::Lf, "a\nb\nc\n"));
    document.redo();
    assert_eq!(document.ending(), Ending::Cr);
}

#[test]
fn undo_goes_word_by_word() {
    let mut document = Document::default();
    for c in "Hallo du".chars() {
        document.insert(&c.to_string());
    }
    document.insert_break();
    assert_eq!(whole(&document), "Hallo du\r\n");
    for want in ["Hallo du", "Hallo", ""] {
        assert!(document.undo());
        assert_eq!(whole(&document), want);
    }
    assert!(!document.undo() && !document.is_changed());
    while document.redo() {}
    assert_eq!((whole(&document).as_str(), document.selection.caret), ("Hallo du\r\n", 10));
    // Nach einem Klick ist es ein neues.
    document.insert("a");
    document.go(0, false);
    document.insert("b");
    document.undo();
    assert_eq!(whole(&document), "Hallo du\r\na");
}

#[test]
fn knows_when_it_is_saved() {
    let mut document = Document::new("a", UTF8);
    document.go(1, false);
    document.insert("b");
    document.set_saved();
    document.insert("c");
    assert!(document.is_changed());
    document.undo();
    assert!(!document.is_changed(), "{}", whole(&document));
    document.undo();
    assert!(document.is_changed());
    document.insert("x");
    document.undo();
    document.redo();
    assert!(document.is_changed(), "Der gespeicherte Stand ist nicht mehr zu erreichen");
}

#[test]
fn erases_and_indents() {
    let mut document = Document::new("eins zwei\r\n  drei\r\nvier", UTF8);
    document.go(9, false);
    document.erase(moves::word_before(document.rope(), 9));
    assert_eq!(whole(&document), "eins \r\n  drei\r\nvier");
    document.undo();
    document.erase(moves::next(document.rope(), 9));
    assert_eq!(whole(&document), "eins zwei  drei\r\nvier");
    document.undo();
    document.go(document.rope().line(1).end, false);
    document.insert_break();
    assert!(whole(&document).contains("  drei\r\n  \r\nvier"));
    document.undo();
    assert!(!document.indent(false));
    document.select(0..document.rope().line_start(2));
    assert!(document.indent(false));
    assert_eq!(whole(&document), "\teins zwei\r\n\t  drei\r\nvier");
    assert!(document.indent(true) && document.indent(true));
    assert_eq!(whole(&document), "eins zwei\r\ndrei\r\nvier");
}

#[test]
fn changes_many_places() {
    let mut document = Document::new("a b a b a", UTF8);
    document.select(4..9);
    document.change(vec![(0..1, "lang".into()), (4..5, "".into()), (8..9, "x\ny".into())]);
    assert_eq!(whole(&document), "lang b  b x\r\ny");
    assert_eq!(document.selected(), " b x\r\ny");
    document.undo();
    assert_eq!((whole(&document).as_str(), document.selected().as_str()), ("a b a b a", "a b a"));
    document.change(vec![(0..1, "a".into())]);
    assert!(!document.is_changed());
}

/// Zufälliges Bearbeiten, dann alles zurück und wieder vor
#[test]
fn undo_is_exact() {
    let mut roll = dice(11);
    let mut document = Document::new(&"Zeile äöü 😀\n".repeat(40), UTF8);
    let mut states = vec![whole(&document)];
    for _ in 0..500 {
        let len = document.rope().len();
        let mut place = || {
            let at = roll(len + 1);
            moves::before(document.rope(), document.rope().line(document.rope().line_at(document.rope().slice(0..document.rope().len()).floor_char_boundary(at))).end)
        };
        let (from, to) = (place(), place());
        match roll(5) {
            0 => document.go(from, false),
            1 => document.select(from..to),
            2 => document.erase(to),
            3 => document.insert("ß"),
            _ => document.insert("viel\nauf einmal"),
        }
        if states.last() != Some(&whole(&document)) {
            states.push(whole(&document));
        }
    }
    let last = whole(&document);
    while document.undo() {
        assert!(states.contains(&whole(&document)));
    }
    assert_eq!(whole(&document), states[0]);
    while document.redo() {}
    assert_eq!(whole(&document), last);
}

#[test]
fn moves_by_sign_and_word() {
    let rope = Rope::new("e\u{301}👨‍👩‍👧🇩🇪🇫🇷\r\nzwei, drei_4  !?\n");
    let mut stops = vec![0];
    while stops.last() != Some(&rope.len()) {
        stops.push(moves::next(&rope, *stops.last().unwrap()));
    }
    let mut back = vec![rope.len()];
    while back.last() != Some(&0) {
        back.push(moves::before(&rope, *back.last().unwrap()));
    }
    back.reverse();
    assert_eq!(stops, back);
    assert_eq!(rope.slice(stops[1]..stops[2]), "👨‍👩‍👧");
    assert_eq!(rope.slice(stops[2]..stops[3]), "🇩🇪");
    let rope = Rope::new("zwei, drei_4  !?\nx");
    let mut at = 0;
    let mut words = vec![];
    while at < rope.len() {
        let next = moves::next_word(&rope, at);
        words.push(rope.slice(at..next));
        at = next;
    }
    assert_eq!(words, ["zwei", ", ", "drei_4  ", "!?", "\n", "x"]);
    assert_eq!(moves::word_before(&rope, 14), 6);
    assert_eq!(moves::word_before(&rope, 17), 16);
    assert_eq!(moves::word(&rope, 8), 6..12);
    assert_eq!(moves::word(&rope, 16), 14..16);
    assert_eq!(moves::count(["Geht's gut? ", "E-Mail ", "– 3\r\n"].into_iter()), (4, 22), "{}", format!("{rope:?}"));
}
