// SPDX-License-Identifier: GPL-2.0-or-later
use schriftsatz::{bidi, composed, joining, lines::{breaks, Between}, script, tag, Joining};

fn codes(text: &str) -> Vec<u32> {
    text.chars().map(u32::from).collect()
}
fn levels(text: &str, base: u8) -> String {
    bidi::levels(&codes(text), base).iter().map(|level| char::from(b'0' + level.1)).collect()
}
/// `|` steht, wo die Zeile enden darf, `!` wo sie enden muss.
fn marked(text: &str) -> String {
    let all = breaks(&codes(text));
    text.chars().zip(all).enumerate().flat_map(|(i, (c, between))| {
        let mark = match between { Between::Must => "!", Between::May if i + 1 < text.chars().count() => "|", _ => "" };
        format!("{c}{mark}").chars().collect::<Vec<_>>()
    }).collect()
}
#[test]
fn directions() {
    // Hebräisch in lateinischem Text und umgekehrt, Zahlen behalten ihre Richtung.
    assert_eq!(levels("ab \u{5d0}\u{5d1} c", 0), "0001100");
    assert_eq!(levels("\u{5d0}\u{5d1} ab 12", 1), "11122222");
    assert_eq!(levels("\u{5d0} 12 \u{5d1}", 0), "112211");
    assert_eq!(levels("\u{627} 12", 0), "1122");
    // Klammern richten sich nach ihrer Umgebung.
    assert_eq!(levels("a (\u{5d0}) b", 0), "0001000");
    assert_eq!(levels("\u{5d0}(b)\u{5d1}", 1), "11211");
    assert_eq!(levels("\u{5d0} (12) x", 0), "10022000");
    assert_eq!(levels("\u{5d0} (12) \u{5d1}", 0), "11122111");
    assert_eq!(levels("\u{5d0} (\u{5d1}2) x", 0), "11112100");
    assert_eq!(levels("\u{627} (12) x", 0), "11122100");
    // Erzwungen. Was für sich stehen soll, übergeht auch DirectWrite.
    assert_eq!(levels("a\u{202e}bc\u{202c}d", 0), "001110");
    assert_eq!(levels("a\u{2067}b\u{2069}c", 0), "00000");
    assert_eq!(levels("\u{5d0}\n\u{5d1}a", 0), "1010");
}
#[test]
fn pieces_in_order() {
    assert_eq!(bidi::order(&[0, 1, 2, 1, 0]), [0, 3, 2, 1, 4]);
    assert_eq!(bidi::order(&[1, 1]), [1, 0]);
    assert_eq!(bidi::order(&[0, 2, 0]), [0, 1, 2]);
}
#[test]
fn lines_end_where_they_may() {
    for right in ["Hallo |Welt, |und |(so)!", "Donau-|Dampf", "ja/|nein", "a\u{a0}b", "10 |%", "1,5%", "$5", "eins\r\n!zwei\n!drei", "\u{4f60}|\u{597d}\u{3002}|a", "e\u{301}x", "a\u{200b}|b", "\u{ab}z\u{bb} |a", "\u{ac00}|\u{b098}",
        "\u{1f468}\u{200d}\u{1f469}|a", "a |\u{2013} |b"] {
        let plain: String = right.chars().filter(|c| !"|!".contains(*c)).collect();
        let right = right.replace(")!", ")");
        assert_eq!(marked(&plain), right);
    }
}
#[test]
fn letters_and_accents() {
    assert_eq!(composed('a'.into(), 0x308), Some('ä'.into()));
    assert_eq!(composed('x'.into(), 0x301), None);
    // Diese beiden darf man nicht zusammensetzen.
    assert_eq!(composed(0x915, 0x93c), None);
}
#[test]
fn scripts_and_joining() {
    assert_eq!(tag(script('a'.into())), b"latn");
    assert_eq!(tag(script(0x5d0)), b"hebr");
    assert_eq!(script('1'.into()), schriftsatz::COMMON);
    assert_eq!(script(0x301), schriftsatz::INHERITED);
    assert_eq!([joining(0x628), joining(0x627), joining(0x640), joining('a'.into())], [Joining::Both, Joining::Before, Joining::Stretch, Joining::None]);
}
/// Kein Text darf die Regeln zum Absturz bringen.
#[test]
fn any_text_is_fine() {
    let some = [0x61, 0x20, 0x5d0, 0x627, 0x31, 0x2c, 0x25, 0x28, 0x29, 0x5b, 0x5d, 0x202a, 0x202b, 0x202c, 0x202d, 0x202e, 0x2066, 0x2067, 0x2068, 0x2069, 0x301, 0xa, 9, 0xad, 0x10ffff, 0x200d, 0x1f1e6];
    let mut random = 77u64;
    let mut next = |below: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % below as u64) as usize
    };
    for _ in 0..20000 {
        let text: Vec<u32> = (0..next(200)).map(|_| some[next(some.len())]).collect();
        for base in [0, 1] {
            let levels = bidi::levels(&text, base);
            assert_eq!(levels.len(), text.len());
            assert!(levels.iter().all(|level| level.1 <= 127));
            let order = bidi::order(&levels.iter().map(|level| level.1).collect::<Vec<_>>());
            assert_eq!(order.len(), text.len());
        }
        assert_eq!(breaks(&text).len(), text.len());
    }
}
