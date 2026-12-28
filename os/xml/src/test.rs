// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn again(text: &str) -> String {
    parse(text, true).unwrap_or_else(|error| panic!("{text}: {error:?}")).write(DOCUMENT, None)
}
#[test]
fn same() {
    for text in ["<a/>", "<a b=\"1\" c='2'>x</a>", "<?xml version=\"1.0\"?><a><b/>t<c>&lt;&amp;&gt;</c></a>", "<!--x--><a><![CDATA[<&]]></a><?ziel und mehr?>",
        "<x:a xmlns:x=\"urn:x\" x:b=\"&quot;&#xA;\"><x:c/></x:a>", "<ä>ü€😀</ä>"] {
        let one = again(text);
        assert_eq!(again(&one), one);
        assert_eq!(one, text.replace("'2'", "\"2\""));
    }
    assert_eq!(again("<a\n b = '&#65;&#x42;\t\r\n'  >\r\nx\r</a >"), "<a b=\"AB  \">\nx\n</a>");
    assert_eq!(parse("<a> <b/>\n</a>", false).unwrap().write(DOCUMENT, None), "<a><b/></a>");
}
#[test]
fn wrong() {
    use Problem::*;
    // Arten und Stellen von echtem MSXML 6
    let all = [
        ("", NoRoot, 0),
        ("<a>", Unclosed, 3),
        ("<a></b>", Mismatch, 5),
        ("<a", OpenTag, 1),
        ("<a x=1/>", Quote, 5),
        (r##"<a x="1" x="2"/>"##, Twice, 16),
        ("<a/><b/>", SecondRoot, 5),
        ("<a>&nix;</a>", Entity, 4),
        ("<a>&#0;</a>", Number, 6),
        ("<p:a/>", Prefix, 6),
        ("text", TopLevel, 0),
        ("<a>]]></a>", SectionEnd, 3),
        ("<!DOCTYPE a><a/>", Doctype, 10),
        (r##"<!DOCTYPE a [<!ENTITY e "x">]><a>&e;</a>"##, Doctype, 10),
        ("<a><!-- -- --></a>", Comment, 10),
        ("<1/>", NameStart, 1),
        ("<a b/>", Name, 4),
        (r##"<?xml version="2.0"?><a/>"##, Version, 15),
        (r##" <?xml version="1.0"?><a/>"##, DeclarationPlace, 3),
        (r##"<a x="<"/>"##, Less, 6),
        ("<a>&</a>", NameStart, 4),
        ("</a>", Closing, 2),
        (r##"<a x="1"y="2"/>"##, Space, 8),
        ("<a>\u{1}</a>", Character, 3),
        ("<a/>rest", TopLevel, 4),
        ("<?xml?><a/>", Declaration, 5),
        (r##"<a xmlns:x=""/>"##, EmptySpace, 15),
        ("<a>&#xD800;</a>", Number, 10),
        ("<a>&#x110000;</a>", Number, 12),
        ("<a>&nix</a>", Semicolon, 7),
        ("<a>&#;</a>", Number, 5),
        ("<a>&#x;</a>", Number, 6),
        ("<a>&#12x;</a>", Digit, 7),
        (r##"<?xml version="1.0"?><?xml version="1.0"?><a/>"##, DeclarationPlace, 23),
        (r##"<a><?xml version="1.0"?></a>"##, DeclarationPlace, 5),
        ("<a><?XML x?></a>", Target, 5),
        ("<a><![CDATA[x</a>", OpenData, 12),
        ("<a><!-- x</a>", OpenComment, 7),
        ("<a><?p x</a>", OpenInstruction, 7),
        (r##"<a x="1"##, OpenText, 6),
        ("<a x", Name, 4),
        ("<a x=", Quote, 5),
        (r##"<a x="1""##, OpenTag, 8),
        ("<a><", OpenLess, 3),
        ("<a></", NameStart, 5),
        ("<a></a", OpenClosing, 5),
        ("<a></a b>", Name, 7),
        ("< a/>", Gap, 1),
        ("<a / >", Gap, 4),
        ("<a:b:c/>", Colons, 4),
        ("<:a/>", NameStart, 1),
        ("<a:/>", Prefix, 5),
        (r##"<a xmlns:xmlns="x"/>"##, Reserved, 3),
        (r##"<a xmlns:xml="x"/>"##, Reserved, 18),
        ("<a><!x></a>", Markup, 5),
        ("<!-- x -->", NoRoot, 10),
        (r##"<?xml version="1.0""##, OpenInstruction, 19),
        (r##"<?xml version="1.0" x="1"?><a/>"##, DeclarationName, 20),
        (r##"<?xml version="1.0" standalone="vielleicht"?><a/>"##, Standalone, 32),
        (r##"<?xml encoding="utf-8"?><a/>"##, NoVersion, 6),
        (r##"<?xml encoding?><a/>"##, NoVersion, 6),
        (r##"<?xml standalone="yes"?><a/>"##, NoVersion, 6),
        (r##"<?xml quatsch?><a/>"##, DeclarationName, 6),
        (r##"<?xml versio="1"?><a/>"##, DeclarationName, 6),
        (r##"<?xml version?><a/>"##, Equals, 13),
        (r##"<?xml 1?><a/>"##, Declaration, 6),
        (r##"<?xml version="1.1"?><a/>"##, Version, 15),
        ("<?xml version=1.0?><a/>", Quote, 14),
        ("<a>x<b/>", Unclosed, 8),
        ("<a><b></a></b>", Mismatch, 8),
        (r##"<a p:x="1"/>"##, Prefix, 12),
        ("<![CDATA[x]]><a/>", TopLevel, 9),
        ("<a/>&#32;", TopLevel, 6),
        (r##"<a x="&nix;"/>"##, Entity, 14),
        (r##"<a x="&#1;"/>"##, Number, 9),
        ("<!DOCTYPE><a/>", Space, 9),
        ("<!DOCTYPEa><a/>", Markup, 2),
        ("<a>x", Unclosed, 4),
        ("<-a/>", NameStart, 1),
        ("<a !/>", NameStart, 3),
        (r##"<a b "1"/>"##, Equals, 5),
        ("<a /x>", TagEnd, 4),
        ("<a;/>", Name, 2),
        ("<a$>x</a$>", Name, 2),
        ("<a></a;>", Name, 6),
        ("<a>&a b;</a>", Semicolon, 5),
        ("<a>&;</a>", NameStart, 4),
        ("<a>& b</a>", Gap, 4),
        ("<a>&#x1g;</a>", Digit, 7),
        ("<a>&#1", OpenEntity, 3),
        ("<a>&am", OpenEntity, 3),
        ("<a>&", OpenEntity, 3),
        (r##"<a b="1" b="2" q:c="1">x</a>"##, Twice, 23),
        (r##"<q:a b="&nix;" b="1"/>"##, Twice, 22),
        ("<a/>&amp;", TopLevel, 5),
        ("<a/>&", OpenEntity, 4),
        ("<a/></a>", Closing, 6),
        ("<a/><", OpenLess, 4),
        (r##"<a b="1" c=>"##, Quote, 11),
        ("<a b=>", Quote, 5),
        ("<a b", Name, 4),
        (r##"<a b="1""##, OpenTag, 8),
        ("<a>x</a", OpenClosing, 6),
        ("<a>x</a ", OpenClosing, 7),
        ("<a>x</ a>", Gap, 6),
        ("<a>x</>", NameStart, 6),
        ("<a>x</1>", NameStart, 6),
        ("<a><!- x --></a>", Comment, 6),
        ("<a><![CDAT[x]]></a>", Section, 10),
        ("<a><!", OpenLess, 4),
        ("<a><!-", OpenComment, 4),
        ("<a><!--", OpenComment, 7),
        ("<a><![CDATA[", OpenData, 12),
        ("<a><?", NameStart, 5),
        ("<a><? x?></a>", Gap, 5),
        ("<a><?1 x?></a>", NameStart, 5),
        ("<a><?p", OpenInstruction, 5),
        ("<a><?p$ x?></a>", Name, 6),
        (r##"<?xml version="1.0" standalone="yes" encoding="utf-8"?><a/>"##, Declaration, 37),
        (r##"<?xml version="1.0"encoding="utf-8"?><a/>"##, DeclarationSpace, 19),
        ("<?xml ", OpenInstruction, 5),
        ("<?xml", OpenInstruction, 2),
        (r##"<a xmlns="http://www.w3.org/XML/1998/namespace"/>"##, Reserved, 49),
        ("<xmlns:a/>", Reserved, 10),
        ("<xml:a/>", Reserved, 8),
        (r##"<a b:="u"/>"##, Prefix, 11),
        (r##"<a b:1="u"/>"##, Name, 12),
        ("<a:1/>", Name, 6),
        ("<a>\u{b}</a>", Character, 3),
        ("<a>]]]></a>", SectionEnd, 3),
        ("<a\n\n  b='\n\n1'  /\n>", Gap, 16), ("<a>&#+65;</a>", Digit, 5),
    ];
    let differs: Vec<_> = all.into_iter().filter_map(|(text, problem, at)| {
        let found = parse(text, true).err();
        (found != Some(Error { problem, at })).then(|| alloc::format!("{text}: {found:?} statt {problem:?} {at}"))
    }).collect();
    assert!(differs.is_empty(), "{differs:#?}");
}
#[test]
fn deep() {
    let depth = 200_000;
    let text = "<a>".repeat(depth) + &"</a>".repeat(depth);
    let mut tree = parse(&text, true).unwrap();
    assert_eq!(tree.write(DOCUMENT, None).len(), text.len() - 3); // innen `<a/>`
    let root = tree.root().unwrap();
    assert_eq!((tree.below(DOCUMENT).count(), tree.text(root).len()), (depth, 0));
    let copy = tree.copy(root, true);
    assert_eq!(tree.below(copy).count(), depth - 1);
}
/// Auch sehr viele Geschwister kosten nicht mehr als ihre Zahl.
#[test]
fn wide() {
    let text = alloc::format!("<a>{}</a>", "<b/>".repeat(300_000));
    let tree = parse(&text, true).unwrap();
    assert_eq!(tree.write(DOCUMENT, None), text);
    assert_eq!(tree.write(DOCUMENT, Some(("\n", ""))).lines().count(), 300_002);
}
#[test]
fn change() {
    let mut tree = parse("<a xmlns='urn:a' xmlns:p='urn:p'><b>1</b><p:c d='e'/></a>", true).unwrap();
    let root = tree.root().unwrap();
    let (b, c) = (tree.child(root, "b").unwrap(), tree.child(root, "c").unwrap());
    assert_eq!((tree.space(c, "p"), tree.space(b, ""), tree.space(b, "q")), (Some("urn:p"), Some("urn:a"), None));
    assert!(!tree.append(b, root) && !tree.append(b, b) && !tree.append(root, DOCUMENT));
    assert!(tree.insert(root, c, Some(b)));
    tree.set_attribute(c, "d", "<\"f\">");
    tree.set_attribute(c, "g", "");
    tree.set_text(b, "zwei & drei");
    assert_eq!(tree.write(root, None), "<a xmlns=\"urn:a\" xmlns:p=\"urn:p\"><p:c d=\"&lt;&quot;f&quot;>\" g=\"\"/><b>zwei &amp; drei</b></a>");
    assert_eq!(tree.write(root, Some(("\n", "  "))), "<a xmlns=\"urn:a\" xmlns:p=\"urn:p\">\n  <p:c d=\"&lt;&quot;f&quot;>\" g=\"\" />\n  <b>zwei &amp; drei</b>\n</a>");
    assert!(tree.remove_attribute(c, "g") && !tree.remove_attribute(c, "g"));
    let copy = tree.copy(root, true);
    tree.detach(b);
    assert_eq!((tree.text(root), tree.text(copy)), (String::new(), "zwei & drei".into()));
}
#[test]
fn encodings() {
    let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain("<ä/>".encode_utf16().flat_map(u16::to_le_bytes)).collect();
    assert_eq!(decode(&wide).unwrap(), "<ä/>");
    assert_eq!(decode(b"<?xml version='1.0' encoding='ISO-8859-1'?><a>\xfc</a>").unwrap().chars().rev().nth(4), Some('ü'));
    assert_eq!(decode(b"<?xml version='1.0' encoding=\"windows-1252\"?><a>\x80</a>").unwrap().chars().rev().nth(4), Some('€'));
    assert!(decode(b"<a>\xfc</a>").is_err() && decode(b"<?xml version='1.0' encoding='klingon'?><a/>").is_err() && decode(&wide[..5]).is_err());
}
/// Kaputte Dateien stürzen nicht ab, und was durchgeht, bleibt beim zweiten Mal gleich.
#[test]
fn random() {
    let mut state = 5u64;
    let mut below = |most: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % most as u64) as usize
    };
    let parts = ["<", ">", "/", "a", "b", ":", "=", "\"", "'", "&", ";", "#", "x41", "lt", "<!--", "-->", "<![CDATA[", "]]>", "<?", "?>", " ", "\r\n", "ü", "<a>", "</a>", "<b/>", " c='1'",
        "xmlns:a='u'", "<?xml version='1.0'?>", "\u{0}", "-"];
    let mut good = 0;
    for _ in 0..300_000 {
        let mut text: String = (0..below(12)).map(|_| parts[below(parts.len())]).collect();
        if below(2) == 0 {
            text = alloc::format!("<a>{text}</a>");
        }
        if let Ok(tree) = parse(&text, true) {
            let one = tree.write(DOCUMENT, None);
            assert_eq!(again(&one), one, "{text:?}");
            good += 1;
        }
        let _ = decode(text.as_bytes());
    }
    assert!(good > 1000, "{good}");
}
