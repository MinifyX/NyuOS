// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use path::{Language, Query};
#[path = "measured.rs"]
mod measured;

const NEW: Style = Style { new: true, keep: false, file: false, knows: |_| true };
const OLD: Style = Style { new: false, ..NEW };
fn dom(text: &str) -> Dom {
    Dom::read(text, &Options { keep: false, raw: true, deepest: usize::MAX }).unwrap_or_else(|error| panic!("{text}: {error:?}"))
}
#[test]
fn queries() {
    let text = r#"<r xmlns:p="urn:p" xml:lang="de"><b id="1" n="10">eins</b><b id="2" n="9">zwei<c>drei</c></b><p:b id="3" p:n="8"/><!--k--><?z i?><d><b id="4">vier</b><b id="5"> f  </b></d><e>12</e><e>3.5</e><e>x</e></r>"#;
    let dom = dom(text);
    let spaces = path::spaces(r#"xmlns:q="urn:p""#).unwrap();
    let mut wrong = Vec::new();
    for (language, all) in [(Language::Path, measured::PATHS), (Language::Pattern, measured::PATTERNS)] {
        for &(query, expected) in all {
            let found = match Query::new(query, language, &spaces) {
                Err(_) => "!".into(),
                Ok(query) => {
                    let nodes = query.nodes(&dom, DOCUMENT);
                    nodes.iter().fold(format!("{}:", nodes.len()), |all, &id| {
                        let name = match dom.kind(id) {
                            Kind::Text => "#text",
                            Kind::Comment => "#comment",
                            Kind::Document => "#document",
                            _ => dom.name(id),
                        };
                        let more = match dom.kind(id) {
                            Kind::Document => String::new(),
                            Kind::Element => dom.find_attribute(id, "id").map_or(String::new(), |id| format!("#{}", dom.value(id))),
                            _ => format!("={}", dom.value(id)),
                        };
                        format!("{all} {name}{more}")
                    })
                }
            };
            if found.trim_end() != expected {
                wrong.push(format!("{language:?} {query}: {found} statt {expected}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
/// Ausgaben von MSXML 6 und, wo anders, von MSXML 3
#[test]
fn write() {
    for (text, new, old) in [
        ("<?xml version=\"1.0\" encoding='UTF-8'?>\r\n<!-- k --><a x='1' y=\"&lt;&quot;'2\" xmlns:p='urn:p'>\r\n  <b>eins</b> <b p:q='3'>zwei <c/> drei </b><p:b/><![CDATA[<roh>]]><?ziel  inhalt da ?>&#228;</a>\r\n",
            "<?xml version=\"1.0\"?>\r\n<!-- k -->\r\n<a x=\"1\" y=\"&lt;&quot;'2\" xmlns:p=\"urn:p\">\r\n\t<b>eins</b>\r\n\t<b p:q=\"3\">zwei <c/> drei </b><p:b/><![CDATA[<roh>]]><?ziel inhalt da ?>ä</a>\r\n", None),
        ("<a>  eins   zwei <b> drei </b> </a>", "<a>  eins   zwei <b> drei </b>\r\n</a>\r\n", None),
        ("<a xml:space='preserve'>  <b> drei </b> </a>", "<a xml:space=\"preserve\">  <b> drei </b> </a>\r\n", None),
        ("<a> <b>  x </b> <c> </c></a>", "<a>\r\n\t<b>  x </b>\r\n\t<c>\r\n\t</c></a>\r\n", None),
        ("<a> <b> <c/> </b>t <d/></a>", "<a>\r\n\t<b>\r\n\t\t<c/>\r\n\t</b>t <d/></a>\r\n", None),
        ("<a><b></b><c/><d> </d></a>", "<a><b></b><c/><d>\r\n\t</d></a>\r\n", None),
        ("<a> x <!-- k --> <?p  i ?><![CDATA[ d ]]> </a>", "<a> x <!-- k -->\r\n\t<?p i ?><![CDATA[ d ]]>\r\n</a>\r\n", None),
        ("<a x=\" 1\n2\t3\r\n&#10; \"/>", "<a x=\" 1&#xA;2\t3&#xA;&#xA; \"/>\r\n", Some("<a x=\" 1\r\n2\t3\r\n\r\n \"/>\r\n")),
        ("<a><?p?></a>", "<a><?p?></a>\r\n", Some("<a><?p ?></a>\r\n")),
        ("<?xml version=\"1.0\" encoding=\"utf-16\" standalone=\"yes\"?><a/>", "<?xml version=\"1.0\" encoding=\"utf-16\" standalone=\"yes\"?>\r\n<a/>\r\n", None),
        ("<a> <b/>&#32;<c/> &#x20; <d> <![CDATA[ ]]> </d></a>", "<a>\r\n\t<b/> <c/>   <d>\r\n\t\t<![CDATA[ ]]>\r\n\t</d></a>\r\n", None),
    ] {
        let dom = dom(text);
        assert_eq!(dom.write(DOCUMENT, NEW), new);
        assert_eq!(dom.write(DOCUMENT, OLD), old.unwrap_or(new));
    }
    let kept = Dom::read("<!--k--><a>\n <b/> </a>\n", &Options { keep: true, raw: true, deepest: 9 }).unwrap();
    assert_eq!(kept.write(DOCUMENT, Style { keep: true, ..NEW }), "<!--k--><a>\r\n <b/> </a>");
    assert_eq!(kept.write(DOCUMENT, Style { keep: true, ..OLD }), "<!--k-->\r\n<a>\r\n <b/> </a>\r\n");
}
#[test]
fn texts() {
    let dom = dom("<a>\n<b>x</b>\n\n<b> y </b>\n</a>");
    let root = dom.root().unwrap();
    assert_eq!((dom.string(root), dom.text(root, false)), (" x  y  ".into(), "x  y".into()));
    assert_eq!(dom.string(dom.children(root)[1]), " y ");
}
#[test]
fn change() {
    let mut dom = Dom::new();
    let a = dom.create(Kind::Element, "a", "", "");
    let b = dom.create(Kind::Element, "p:b", "urn:p", "");
    let c = dom.create(Kind::Element, "c", "urn:p", "");
    let e = dom.create(Kind::Element, "c", "", "");
    for (parent, child) in [(DOCUMENT, a), (a, b), (b, c), (c, e)] {
        assert_eq!(dom.insert(parent, child, None), Ok(()));
    }
    let x = dom.create(Kind::Attribute, "q:x", "urn:q", "w");
    dom.attach(e, x);
    assert_eq!(dom.write(DOCUMENT, NEW), "<a><p:b xmlns:p=\"urn:p\"><c xmlns=\"urn:p\"><c xmlns=\"\" xmlns:q=\"urn:q\" q:x=\"w\"/></c></p:b></a>\r\n");
    assert_eq!(dom.write(c, NEW), "<c xmlns=\"urn:p\"><c xmlns=\"\" xmlns:q=\"urn:q\" q:x=\"w\"/></c>");
    assert_eq!(dom.write(e, NEW), "<c xmlns:q=\"urn:q\" q:x=\"w\"/>");
    assert_eq!((dom.insert(e, a, None), dom.insert(DOCUMENT, e, None), dom.insert(a, x, None)), (Err(Refusal::Circle), Err(Refusal::SecondRoot), Err(Refusal::Kind)));

    // Leerraum gehört zu dem Knoten davor.
    let mut dom = self::dom("<a>\n<b/>\n<c/>\n</a>");
    let a = dom.root().unwrap();
    let step = |dom: &mut Dom, id, before, expected: &str| {
        dom.insert(a, id, before).unwrap();
        assert_eq!(dom.write(DOCUMENT, NEW), expected);
    };
    dom.detach(dom.children(a)[0]);
    assert_eq!(dom.write(DOCUMENT, NEW), "<a>\r\n\t<c/>\r\n</a>\r\n");
    let (d, e) = (dom.create(Kind::Element, "d", "", ""), dom.create(Kind::Element, "e", "", ""));
    step(&mut dom, d, None, "<a>\r\n\t<c/>\r\n\t<d/></a>\r\n");
    let first = dom.children(a)[0];
    step(&mut dom, e, Some(first), "<a>\r\n\t<e/><c/>\r\n\t<d/></a>\r\n");
    step(&mut dom, first, None, "<a>\r\n\t<e/><d/><c/>\r\n</a>\r\n");

    // In ein anderes Dokument, mit Namensräumen
    let from = self::dom("<a xmlns=\"u1\" xmlns:p=\"u2\"><b><p:c/></b><d/></a>");
    let mut to = self::dom("<x/>");
    let pairs = to.copy_from(&from, from.children(from.root().unwrap())[0], true);
    let x = to.root().unwrap();
    to.insert(x, pairs[0].1, None).unwrap();
    assert_eq!((to.write(DOCUMENT, NEW), pairs.len()), ("<x><b xmlns=\"u1\"><p:c xmlns:p=\"u2\"/></b></x>\r\n".into(), 2));

    let mut dom = self::dom("<a>x<b/>y</a>");
    let a = dom.root().unwrap();
    dom.detach(dom.children(a)[1]);
    dom.normalize(a);
    assert_eq!((dom.children(a).len(), dom.string(a)), (1, "xy".into()));
    dom.set_text(a, "");
    assert_eq!(dom.write(DOCUMENT, NEW), "<a></a>\r\n");
}
/// Zufälliges Umhängen, danach muss alles noch zusammenpassen.
#[test]
fn random() {
    let mut seed = 0x1234_5678_9abc_def1u64;
    let mut next = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    for _ in 0..200 {
        let mut dom = dom("<a> <b x='1'>t</b> <c><d/>u<e/> </c></a>");
        for _ in 0..200 {
            let count = dom.nodes.len();
            let (one, two, three) = (next(count) as Id, next(count) as Id, next(count) as Id);
            match next(8) {
                0 => dom.detach(one),
                1 => _ = dom.create([Kind::Element, Kind::Text, Kind::Fragment, Kind::Comment][next(4)], "n", ["", "u"][next(2)], "v"),
                2 if count < 400 => _ = dom.copy(one, next(2) == 0),
                3 => dom.normalize(one),
                4 => dom.unfold(one),
                _ => _ = dom.insert(one, two, if next(2) == 0 { dom.children(one).get(next(3)).copied() } else { Some(three).filter(|_| next(4) == 0) }),
            }
        }
        for id in 0..dom.nodes.len() as Id {
            for &child in dom.children(id).iter().chain(dom.attributes(id)) {
                assert_eq!(dom.parent(child), Some(id));
            }
            if let Some(parent) = dom.parent(id) {
                assert_eq!(dom.children(parent).iter().chain(dom.attributes(parent)).filter(|&&other| other == id).count(), 1);
            }
        }
        dom.write(DOCUMENT, NEW);
        for query in ["//*[last()]/..", "//node()/following::*|//preceding::text()", "//*[count(preceding::*)=2]"] {
            Query::new(query, Language::Path, &[]).map(|query| query.nodes(&dom, DOCUMENT)).ok();
        }
    }
}
/// Irgendwelche Abfragen dürfen höchstens ein Fehler sein.
#[test]
fn nonsense() {
    let dom = dom("<a><b x='1'>t</b><c/></a>");
    let parts = ["/", "//", "[", "]", "(", ")", "@", "*", "..", ".", "a", "b:c", "text()", "last()", "count(", "\"", "'x'", "1", ".5", "-", "+", "=", "<", "!", "|", "$", "$and$", "$not$", "and", "or", " ", "::", "self",
        "ä", "😀", ",", "||", "&&", "$any$", "not(", "index()", "ancestor(", "value()", "div", "substring("];
    let mut seed = 77u64;
    for _ in 0..300_000 {
        let mut text = String::new();
        loop {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            if (seed >> 33) % 9 == 0 {
                break;
            }
            text.push_str(parts[(seed >> 40) as usize % parts.len()]);
        }
        for language in [Language::Path, Language::Pattern] {
            if let Ok(query) = Query::new(&text, language, &[]) {
                query.nodes(&dom, DOCUMENT);
            }
        }
    }
    for text in ["(".repeat(100_000), "a[".repeat(100_000), "$not$".repeat(100_000), "-".repeat(100_001) + "a", "a|".repeat(100_000) + "a", "a[1".to_owned() + &"+1".repeat(100_000) + "]"] {
        for language in [Language::Path, Language::Pattern] {
            assert!(Query::new(&text, language, &[]).is_err());
        }
    }
}
/// Große Dokumente: Jeder Schritt darf nur so viel kosten, wie es Knoten gibt.
#[test]
fn large() {
    let mut dom = dom(&format!("<a>{}</a>", "<b x='1'><c/></b>".repeat(100_000)));
    let root = dom.root().unwrap();
    for (query, count) in [("//b", 100_000), ("/a/b[@x=1]/c/..", 100_000), ("//c/../..", 1), ("//*[@x=//b/@x and position()=1]", 1)] {
        let query = Query::new(query, Language::Path, &[]).unwrap();
        if count > 1 || !format!("{query:?}").contains("Compare") {
            assert_eq!(query.nodes(&dom, DOCUMENT).len(), count);
        }
    }
    while let Some(&first) = dom.children(root).first() {
        dom.detach(first);
        if dom.children(root).len() < 90_000 {
            break;
        }
    }
    let mut at = Some(dom.children(root)[0]);
    let mut count = 0;
    while let Some(id) = at {
        at = dom.position(id).and_then(|place| dom.children(root).get(place + 1).copied());
        count += 1;
    }
    assert_eq!(count, dom.children(root).len());
    let deep = self::dom(&("<a>".repeat(100_000) + &"</a>".repeat(100_000)));
    assert_eq!(deep.write(DOCUMENT, NEW).len(), 7 * 100_000 + 2);
    assert_eq!(Query::new("//a", Language::Path, &[]).unwrap().nodes(&deep, DOCUMENT).len(), 100_000);
}
#[test]
fn bytes() {
    use base64::*;
    let all: Vec<u8> = (0..=60).collect();
    assert_eq!(encode(&all), "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEyMzQ1\nNjc4OTo7PA==");
    for length in 0..200 {
        let bytes: Vec<u8> = (0..length).map(|at| (at * 37) as u8).collect();
        assert_eq!((decode(&encode(&bytes)).as_ref(), from_hex(&to_hex(&bytes)).as_ref()), (Some(&bytes), Some(&bytes)));
    }
    assert!(decode("A").is_none() && decode("QQ=").is_none() && decode("Q$==").is_none() && from_hex("abc").is_none() && from_hex("0g").is_none());
}
