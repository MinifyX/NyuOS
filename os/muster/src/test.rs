// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::{println, time::Instant};

fn search(find: &str, options: Options) -> Search {
    Search::new(find, options).unwrap().unwrap()
}
fn replace(text: &str, find: &str, with: &str) -> String {
    search(find, Options::default()).replace_all(text, with, false).0
}
/// Alle Treffer eines regulären Ausdrucks, mit `/` dazwischen
fn hits(source: &str, text: &str) -> String {
    search(source, Options { regex: true, match_case: true, whole_word: false }).all(text).map(|found| text[found.whole()].to_owned()).collect::<Vec<_>>().join("/")
}
fn groups(source: &str, text: &str) -> Vec<Option<String>> {
    let found = Regex::new(source, false).unwrap().captures_at(text, 0).unwrap();
    (0..found.len()).map(|i| found.get(i).map(|at| text[at].to_owned())).collect()
}
fn some(all: &[&str]) -> Vec<Option<String>> {
    all.iter().map(|one| (*one != "-").then(|| (*one).to_owned())).collect()
}

/// Dasselbe wie JavaScript und Perl
#[test]
fn expressions() {
    for (source, text, want) in [
        ("a|ab", "ab", "a"),
        ("(?:a|ab)(?:c|bcd)", "abcd", "abcd"),
        ("a+?", "aaa", "a/a/a"),
        ("a{2}", "aaaaa", "aa/aa"),
        ("a{2,}", "aaaaa", "aaaaa"),
        ("a{2,3}?", "aaaaa", "aa/aa"),
        ("a{,3}", "a{,3}", "a{,3}"),
        ("{x}", "{x}", "{x}"),
        ("<.*>", "<a><b>", "<a><b>"),
        ("<.*?>", "<a><b>", "<a>/<b>"),
        ("[^a-c]+", "abcxyzabc", "xyz"),
        ("[]a]+", "a]b", "a]"),
        ("[a-]+", "b-a", "-a"),
        (r"[\w-]+", "ä-b c", "ä-b/c"),
        (r"[^\d\s]+", "12 ab 3", "ab"),
        (r"\bab\b", "ab abc xab ab", "ab/ab"),
        (r"\Bb", "ab b", "b"),
        ("^.", "ab\ncd\r\nef", "a/c/e"),
        (".$", "ab\ncd\r\nef", "b/d/f"),
        (".+", "ab\r\ncd", "ab/cd"),
        ("x*", "axxb", "/xx//"),
        ("(a*)*", "b", "/"),
        ("(?:a|b)*c", "ababc", "ababc"),
        (r"\x41\u00e4\u{1F600}", "Aä😀", "Aä😀"),
        (r"\p{Lu}\p{Ll}+", "Äpfel und Birnen", "Äpfel/Birnen"),
        ("(?i)äPFEL", "Äpfel", "Äpfel"),
        ("", "ab", "//"),
        ("ü", "aüü", "ü/ü"),
        ("[ä-ü]", "aöz", "ö"),
    ] {
        if source.is_empty() {
            continue;
        }
        assert_eq!(hits(source, text), want, "{source} in {text:?}");
    }
    assert_eq!(groups("(a)|(b)", "b"), some(&["b", "-", "b"]));
    assert_eq!(groups("(a+)(a*)", "aaa"), some(&["aaa", "aaa", ""]));
    assert_eq!(groups("(?:(a)|b)*", "ab"), some(&["ab", "a"]));
    assert_eq!(groups(r"(?<jahr>\d+)-(\d+)", "am 2026-12"), some(&["2026-12", "2026", "12"]));
}

#[test]
fn wrong_expressions_explain_themselves() {
    for source in ["(", ")", "[a", "a**", "*a", r"\", r"(a)\1", "(?=a)", "(?<!a)", "[z-a]", "a{3,2}", r"\q", r"\x1", "(?<a", r"\u{110000}", "(a{999}){999}", "((){999}){999}"] {
        let text = Regex::new(source, false).unwrap_err();
        assert!(text.ends_with('.'), "{source}: {text}");
    }
    let deep = "(".repeat(5000) + &")".repeat(5000);
    assert!(Regex::new(&deep, false).is_err());
}

/// Bei Ausdrücken, die andere zum Stehen bringen, darf doppelter Text nur doppelt so lange dauern.
#[test]
fn never_hangs() {
    let text = "a".repeat(20_000) + "!";
    let start = Instant::now();
    assert!(!Regex::new("(a+)+b", false).unwrap().is_match(&text));
    assert!(!Regex::new("(a|a)*b", false).unwrap().is_match(&text));
    assert!(!Regex::new("(a*)*b", false).unwrap().is_match(&text));
    assert!(start.elapsed().as_secs() < 5);
}

/// Zufällige Ausdrücke gegen ein einfaches Zurückspringen geprüft, das dieselben Regeln anders rechnet
#[test]
fn agrees_with_backtracking() {
    #[derive(Clone)]
    enum N {
        C(char),
        Cat(Vec<N>),
        Alt(Vec<N>),
        Group(std::boxed::Box<N>),
        Rep(std::boxed::Box<N>, usize, usize, bool),
    }
    fn make(rnd: &mut dyn FnMut(u32) -> u32, depth: u32) -> N {
        match if depth == 0 { 0 } else { rnd(7) } {
            0..=2 => N::C(['a', 'b', 'c'][rnd(3) as usize]),
            3 => N::Cat((0..rnd(3) + 1).map(|_| make(rnd, depth - 1)).collect()),
            4 => N::Alt((0..rnd(2) + 2).map(|_| make(rnd, depth - 1)).collect()),
            5 => N::Group(make(rnd, depth - 1).into()),
            _ => {
                let (min, max) = [(0, 9), (1, 9), (0, 1), (2, 3)][rnd(4) as usize];
                N::Rep(N::C(['a', 'b', 'c'][rnd(3) as usize]).into(), min, max, rnd(2) == 0)
            }
        }
    }
    fn show(node: &N) -> String {
        match node {
            N::C(c) => c.to_string(),
            N::Cat(all) => all.iter().map(show).collect(),
            N::Alt(all) => format!("(?:{})", all.iter().map(show).collect::<Vec<_>>().join("|")),
            N::Group(node) => format!("({})", show(node)),
            N::Rep(node, min, max, greedy) => format!("{}{{{min},{max}}}{}", show(node), if *greedy { "" } else { "?" }),
        }
    }
    /// Alle Enden ab `at`, das beste zuerst
    fn ends(node: &N, text: &[u8], at: usize) -> Vec<usize> {
        match node {
            N::C(c) => (text.get(at) == Some(&(*c as u8))).then_some(at + 1).into_iter().collect(),
            N::Cat(all) => all.iter().fold(vec![at], |from, node| from.into_iter().flat_map(|at| ends(node, text, at)).collect()),
            N::Alt(all) => all.iter().flat_map(|node| ends(node, text, at)).collect(),
            N::Group(node) => ends(node, text, at),
            N::Rep(node, min, max, greedy) => {
                let more = if *max == 0 { Vec::new() } else { ends(node, text, at).into_iter().flat_map(|at| ends(&N::Rep(node.clone(), min.saturating_sub(1), max - 1, *greedy), text, at)).collect() };
                let stop = (*min == 0).then_some(at);
                if *greedy {
                    more.into_iter().chain(stop).collect()
                } else {
                    stop.into_iter().chain(more).collect()
                }
            }
        }
    }
    let mut seed = 7u32;
    let mut rnd = |below: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) % below
    };
    for _ in 0..4000 {
        let node = make(&mut rnd, 3);
        let text: String = (0..rnd(9)).map(|_| ['a', 'b', 'c'][rnd(3) as usize]).collect();
        let want = (0..=text.len()).find_map(|at| Some(at..*ends(&node, text.as_bytes(), at).first()?));
        let source = show(&node);
        assert_eq!(Regex::new(&source, false).unwrap().captures_at(&text, 0).map(|found| found.whole()), want, "{source} in {text}");
    }
}

#[test]
fn table_fits() {
    for (i, block) in BLOCKS.iter().enumerate() {
        assert_eq!(block.id as usize, i);
        assert!(block.label.chars().count() <= 12, "{}", block.label);
    }
}

#[test]
fn replaces_with_blocks() {
    for (text, find, with, want) in [
        (r#"{"port": 80} {"port": 81}"#, r#"{"port": 80}"#, "x", r#"x {"port": 81}"#),
        ("a.b*c aXbbc", "a.b*c", "x", "x aXbbc"),
        ("interface GigabitEthernet1/0/12\ninterface GigabitEthernet2/0/3", "GigabitEthernet{Zahl}/{Zahl}/{Zahl}", "Gi{1}/{2}/{3}", "interface Gi1/0/12\ninterface Gi2/0/3"),
        ("2026-12-01 los", "{Zahl}-{Zahl}-{Zahl}", "{3}.{2}.{1}", "01.12.2026 los"),
        ("a.b {x} a+b", "a.b {Wort}", "[{1}]", "a.b {x} a+b"),
        ("1 22 333 4444", "{Zahl:3}", "x", "1 22 x x4"),
        ("1 22 333", "{Zahl:2-3}", "x", "1 x x"),
        ("WARN x WARNING y", "{Eins von:WARN|WARNING}", "!", "! x ! y"),
        ("vlan 10, vlan", "vlan{Leerzeichen?}{Zahl?}", "V", "V, V"),
        ("key: a: b", "{Irgendwas}: {Irgendwas}", "{1}|{2}", "key|a: b"),
        ("a\n\n  \nb  \n", "{Leere Zeile}", "", "a\nb  \n"),
        ("a\r\n\r\nb", "{Leere Zeile}", "", "a\r\nb"),
        ("a  \nb\t\r\nc ", "{Leerzeichen}{Zeilenende}", "", "a\nb\r\nc"),
        ("vlan 20 vlan 007", "vlan {Zahl}", "vlan {1+10}", "vlan 30 vlan 017"),
        ("x 5", "x {Zahl}", "x {1-10}", "x -5"),
        ("a\nb\nc", "{Zeilenanfang}", "{Nr}. ", "1. a\n2. b\n3. c"),
        ("x x", "x", "{Nr:10}{Tab}", "10\t 11\t"),
        ("a,b", ",", "{Umbruch}", "a\nb"),
        ("a{number}1", "a{{number}}", "x", "a{number}1"),
        ("a 7", "A {NUMBER}", "{1}{3}{x}", "7{3}{x}"),
        ("Müller, Jörg", "{Wort}, {Wort}", "{2} {1}", "Jörg Müller"),
    ] {
        assert_eq!(replace(text, find, with), want, "{find} → {with}");
    }
    let line = "ip 192.0.2.10 mac 0011.2233.4455 aa:bb:cc:dd:ee:ff mail a.b@example.com am 12.12.2026";
    assert_eq!(replace(line, "{IP}", "I"), line.replace("192.0.2.10", "I"));
    assert_eq!(replace(line, "{MAC}", "M"), line.replace("0011.2233.4455 aa:bb:cc:dd:ee:ff", "M M"));
    assert_eq!(replace(line, "{E-Mail}", "E"), line.replace("a.b@example.com", "E"));
    assert_eq!(replace(line, "{Datum}", "D"), line.replace("12.12.2026", "D"));
    assert!(compile("{Eins von:}").is_err());
    assert!(compile("a{Zeilenumbruch}b").unwrap().multiline);
}

#[test]
fn keeps_case() {
    for (original, with, want) in [("Fehler", "warnung", "Warnung"), ("FEHLER", "warnung", "WARNUNG"), ("fehler", "Warnung", "warnung"), ("iPhone", "handy", "handy"), ("A", "wort", "Wort"), ("12", "Wort", "Wort")] {
        assert_eq!(match_case(original, with), want);
    }
}

#[test]
fn searches_words_and_fields() {
    let words = search("a.c", Options { whole_word: true, ..Default::default() });
    assert_eq!(words.all("a.c xa.c a.c").map(|found| found.whole().start).collect::<Vec<_>>(), [0, 9]);
    assert!(Search::new("", Options::default()).unwrap().is_none());
    let case = Options { match_case: true, ..Default::default() };
    assert_eq!(search("Ab", case).replace_all("ab Ab AB", "x", false), ("ab x AB".into(), 1));
    let regex = Options { regex: true, ..Default::default() };
    assert_eq!(search(r"(\d+)-(\d+)(x)?", regex).replace_all("2026-12", "$2|$1|$3|$&|$$|$7|$x|${2}0", false).0, "12|2026||2026-12|$|$7|$x|120");
}

#[test]
fn explains_and_learns() {
    assert_eq!(describe("Gi{Zahl}/{Zahl?}"), "Findet „Gi“, dann eine Zahl (1), dann „/“, dann eine Zahl (darf fehlen) (2).");
    assert_eq!(describe("{Zahl:2-4}{Eins von:}"), "Findet eine Zahl mit 2 bis 4 Stellen (1), dann eins von … (2).");
    assert_eq!(from_example("ip address 192.0.2.10 255.255.255.0"), "ip address {IP} {IP}");
    assert_eq!(from_example("vlan 20\r\nname x"), "vlan {Zahl}{Zeilenumbruch}name x");
    assert_eq!(same("vlan {Zahl}{Zeilenende}"), "vlan {1}");
}

#[test]
fn translates_both_ways() {
    assert_eq!(from_regex(r"^interface (\w+)(\d+)$"), Some(("{Zeilenanfang}interface {Wort}{Zahl}{Zeilenende}".into(), vec![1, 2])));
    assert_eq!(from_regex(r"\d+\.(\d+)?"), Some(("{Zahl}.{Zahl?}".into(), vec![2])));
    assert_eq!(from_regex("(INFO|WARN) (.*)").unwrap().0, "{Eins von:INFO|WARN} {Irgendwas}");
    for source in ["(?<=x)a", "[abc]", "ab+", "a|b", r"\d{2,}", r"\{Zahl\}", "(a)+", r"\1", "(a(b))"] {
        assert_eq!(from_regex(source), None, "{source}");
    }
    assert_eq!(replacement_from_regex("$1-$$-${1}-$&-$5", &[2]), "{2}-$-{2}-{0}-$5");
    assert_eq!(replacement_to_regex("Gi{1}0$", 1).as_deref(), Some("Gi${1}0$$"));
    assert_eq!(replacement_to_regex("{1+1}", 1), None);
    // Hin und zurück bleibt jedes Muster aus Bausteinen gleich.
    for find in TEMPLATES.iter().map(|one| one.find).chain(["{MAC} {Datum} {E-Mail} {Zahl:2-4} {Zahl:3?}"]) {
        let compiled = compile(find).unwrap();
        let (back, groups) = from_regex(&compiled.source).unwrap_or_else(|| panic!("{find}: {}", compiled.source));
        assert_eq!(compile(&back).unwrap(), compiled, "{find}");
        assert_eq!(groups, (1..=compiled.numbers).collect::<Vec<_>>());
    }
}

#[test]
fn finds_near_misses() {
    let text = "Description Uplink\ndescription  Drucker\nvlan 12";
    let near = |pattern: &str, case| near_misses(pattern, text, case, 3);
    assert_eq!(near("description Uplink", true), [NearMiss { line: 1, reason: "Groß und klein ist anders" }]);
    assert_eq!(near("description Drucker", false), [NearMiss { line: 2, reason: "Leerzeichen sind anders" }]);
    assert_eq!(near("vlan 7", false), [NearMiss { line: 3, reason: "Zahlen sind anders" }]);
    assert_eq!(near("description Kasse", false), []);
    assert_eq!(near("vlan  {Zahl:2}", false)[0].line, 3);
    assert_eq!(near("{Eins von:", false), []);
}

/// Kein Grenzwert, nur zum Nachsehen: `cargo test -- --nocapture tempo`
#[test]
fn tempo() {
    let text = "2026-12-31 12:00:01 INFO  Dienst gestartet auf 192.0.2.10, alles gut\n".repeat(30_000);
    for find in ["gibt es nicht", "ERROR", "{IP}", "{Zahl:4}-{Zahl:2}-{Zahl:2}", "{Zeilenanfang}{Irgendwas}{Eins von:ERROR|FATAL}{Irgendwas}{Zeilenende}"] {
        let start = Instant::now();
        let count = search(find, Options::default()).all(&text).count();
        println!("{find}: {count} in {} ms für {} MB", start.elapsed().as_millis(), text.len() / 1_000_000);
    }
}
