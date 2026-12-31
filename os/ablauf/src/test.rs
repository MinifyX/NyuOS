// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{bag::{read_amount, size, Into}, flow::{host, Trouble}, kind::{Kind, ALL}, plan, run::{run, Begin, Event, Line, Report, World}, samples::{sample, Folders, SAMPLES}, Bag, Flow, Link, Node};
use alloc::{format, string::String, vec, vec::Vec};
use aufgaben::{words, Task};

const FOLDERS: Folders = Folders { downloads: r"C:\Benutzer\Mini\Downloads", documents: r"C:\Benutzer\Mini\Dokumente" };
#[derive(Default)]
struct Fake {
    done: Vec<String>,
    files: Vec<Bag>,
    /// So oft scheitert „Papierkorb“ noch
    fails: u32,
    rested: u32,
    told: u32,
}
impl World for Fake {
    fn act(&mut self, node: &Node, bag: &Bag, dry: bool) -> Result<Bag, String> {
        if node.kind == Kind::Bin && self.fails > 0 {
            self.fails -= 1;
            return Err("Die Datei ist noch geöffnet.".into());
        }
        let text = if node.kind == Kind::Notify { bag.fill(node.get("Text"), Into::Text)? } else { bag.get("Name").unwrap_or("").into() };
        self.done.push(format!("{}{}: {text}", if dry { "(Probe) " } else { "" }, node.kind.title()));
        Ok(Bag::default())
    }
    fn files(&mut self, _folder: &str, _deep: bool) -> Result<Vec<Bag>, String> {
        Ok(self.files.clone())
    }
    fn rest(&mut self, seconds: u32) -> bool {
        self.rested += seconds;
        true
    }
    fn is_stopped(&self) -> bool {
        false
    }
    fn told(&mut self, _event: Event) {
        self.told += 1;
    }
}
fn file(name: &str, age: i64) -> Bag {
    Bag::default().with("Datei", format!(r"C:\x\{name}")).with("Name", name).with("Endung", name.rsplit('.').next().unwrap()).with("Größe", 5i64 << 30).with("Alter", age)
}
#[test]
fn values() {
    assert!(size(0) == "0 Byte" && size(1536) == "1,5 KB" && size(5 << 30) == "5 GB" && size(1023) == "1023 Byte");
    for (text, amount) in [("1 GB", Some(1 << 30)), ("2,5 mb", Some(5 << 19)), ("30 Tage", Some(30)), ("7", Some(7)), ("", None), ("viel", None), ("1 Meter", None), ("99999999999 TB", None)] {
        assert!(read_amount(text) == amount, "{text}");
    }
    let bag = file("a&calc\".txt", 3).with("Antwort", "\" & del *\r\n").with("Laufwerk", "E:\\");
    assert!(bag.fill("{Name} ist {Größe} groß, {Alter} alt {} {a b}", Into::Text).unwrap() == "a&calc\".txt ist 5 GB groß, 3 Tage alt {} {a b}");
    assert!(bag.fill("pack {Name} \"x {Name}\"", Into::Command).unwrap() == "pack \"a&calc.txt\" \"x a&calc.txt\"");
    assert!(bag.fill("echo {Antwort}", Into::Command).unwrap() == "echo \" & del *  \"");
    assert!(bag.fill("dir {Laufwerk}", Into::Command).unwrap() == "dir \"E:\\\\\"");
    assert!(bag.fill("https://a.de/?q={Name}", Into::Web).unwrap() == "https://a.de/?q=a%26calc%22.txt");
    assert!(bag.fill("{Name}", Into::Name).unwrap() == "a&calc_.txt" && bag.fill("{Nichts}", Into::Text).is_err());
    assert!(host("https://nyuos.de/a?b") == Some("nyuos.de") && ["http://a.de", "https://{Name}.de/", "https://x.de@b/", "https://x", "https:///"].iter().all(|text| host(text).is_none()));
}
#[test]
fn files() {
    for at in 0..SAMPLES.len() {
        let mut flow = sample(at, &FOLDERS);
        assert!(Flow::read(&flow.write()) == Some(flow.clone()), "{}", flow.write());
        if at == 2 {
            assert!(flow.problem().unwrap().1.contains("Adresse"));
            flow.node_mut(2).unwrap().set("Adresse", "https://nyuos.de/");
        }
        assert!(flow.problem().is_none(), "{:?}", flow.problem());
        assert!(!flow.rights().is_empty());
    }
    let mut flow = Flow::new("Alles");
    for (at, kind) in ALL.into_iter().filter(|kind| !kind.is_start() || *kind == Kind::Hand).enumerate() {
        let id = flow.add(kind, at as i32 * 10 - 40, -5);
        flow.node_mut(id).unwrap().name = "Name: mit Punkten".into();
        if let Some(param) = kind.params().iter().find(|param| param.normal.is_empty()) {
            flow.node_mut(id).unwrap().set(param.name, "eins\n\n  | zwei: 2");
        }
    }
    assert!(Flow::read(&flow.write()) == Some(flow.clone()), "{}", flow.write());
    assert!(Flow::read("").is_none() && Flow::read("# NyuOS-Automation 1\nSchritt 1 0 0: Rakete starten").is_none());
    // Zwei Auslöser oder ein Kreis
    assert!(Flow::read("# NyuOS-Automation 1\nSchritt 1 0 0: Uhrzeit\nSchritt 2 0 0: Anmelden").is_none());
    assert!(Flow::read("# NyuOS-Automation 1\nSchritt 1 0 0: Warten\nSchritt 2 0 0: Warten\nLinie 1 0 2\nLinie 2 0 1").is_none());
}
#[test]
fn links() {
    let flow = sample(0, &FOLDERS);
    let link = |from, port, to| Link { from, port, to };
    assert!(!flow.may_link(link(4, 0, 2)) && !flow.may_link(link(2, 0, 1)) && !flow.may_link(link(1, 1, 3)) && !flow.may_link(link(2, 0, 3)) && flow.may_link(link(4, 0, 5)));
    assert!(flow.offers(4).contains(&"Datei") && !flow.offers(2).contains(&"Datei") && flow.offers(2).contains(&"Tag"));
    let mut flow = sample(1, &FOLDERS);
    assert!(flow.offers(4).contains(&"Anzahl") && flow.offers(4).contains(&"Laufwerk") && !flow.offers(4).contains(&"Datei"));
    flow.links.push(link(4, 0, flow.nodes.len() as u32 + 1));
    let id = flow.add(Kind::Bin, 0, 0);
    assert!(flow.problem() == Some((Some(id), "„In den Papierkorb“ braucht davor eine Datei".into())));
    flow.remove(id);
    assert!(flow.problem().is_none() && flow.links.len() == 3);
}
#[test]
fn runs() {
    let flow = sample(0, &FOLDERS);
    let mut world = Fake { files: vec![file("alt.zip", 40), file("neu.pdf", 2), file("ur.txt", 90)], fails: 2, ..Fake::default() };
    let report = run(&flow, Begin::Start(Bag::default()), false, &mut world);
    assert!(world.done == ["In den Papierkorb: alt.zip", "Datei verschieben: neu.pdf", "In den Papierkorb: ur.txt"], "{:?}", world.done);
    assert!(report.failed == 0 && world.rested == 4 && world.told == 18 - 2);
    assert!(report.passes.iter().find(|pass| pass.link == (2, 0, 3)).unwrap().count == 3 && Report::read(&report.write()) == report);

    // Scheitert es endgültig, geht der Rest weiter, und danach lässt sich genau das wiederholen.
    world = Fake { files: world.files, fails: 3, ..Fake::default() };
    let report = run(&flow, Begin::Start(Bag::default()), false, &mut world);
    assert!(report.failed == 1 && report.failures[0].bag.get("Name") == Some("alt.zip") && world.done.len() == 2 && Report::read(&report.write()) == report);
    world.done.clear();
    let again = report.failures.iter().map(|one| (one.node, one.bag.clone())).collect();
    assert!(run(&flow, Begin::Again(again), false, &mut world).failed == 0 && world.done == ["In den Papierkorb: alt.zip"]);

    let quick = Flow { trouble: Trouble::Tell, ..flow.clone() };
    world = Fake { files: world.files, fails: 1, ..Fake::default() };
    assert!(run(&quick, Begin::Start(Bag::default()), false, &mut world).failed == 1 && world.rested == 0);

    let mut world = Fake { files: vec![file("a.jpg", 0), file("b.txt", 0)], ..Fake::default() };
    let mut usb = sample(1, &FOLDERS);
    usb.node_mut(2).unwrap().set("Art", "Bilder");
    let start = Bag::default().with("Laufwerk", "E:\\");
    assert!(run(&usb, Begin::Start(start), true, &mut world).failed == 0);
    assert!(world.done == ["(Probe) Datei kopieren: a.jpg", "(Probe) Mitteilung: Der USB-Stick ist gesichert, 1 Dateien."], "{:?}", world.done);
    let line = Line { start: 1_798_675_200, took: 131_000, failed: 1, stopped: false, file: "Downloads".into(), name: "Downloads\tsortieren".into(), text: "Zu\nviel".into() };
    assert!(Line::read(&line.write()) == Some(Line { name: "Downloads sortieren".into(), text: "Zu viel".into(), ..line }));
}
#[test]
fn tasks() {
    let mut flow = sample(0, &FOLDERS);
    let mut when = |values: &[(&str, &str)]| {
        values.iter().for_each(|(name, value)| flow.node_mut(1).unwrap().set(name, value));
        let task = Task::read(&plan::task(&flow, "Downloads", r"C:\Programme\Automationen.exe", None, 1_798_675_200).unwrap()).unwrap();
        assert!(task.commands[0].arguments == "/lauf \"Downloads\"" && task.source == plan::SOURCE);
        words::when(&task, 0)
    };
    assert!(when(&[]) == "Täglich um 20:00" && when(&[("Wann", "An Wochentagen"), ("Tage", "0"), ("Um", "7:05")]) == "Sonntags um 07:05");
    assert!(when(&[("Wann", "Alle 15 Minuten")]) == "Alle 15 Minuten", "{}", when(&[]));
    assert!(plan::task(&sample(1, &FOLDERS), "USB", "x", None, 0).is_none() && Task::read(&plan::watcher("x", None).unwrap()).is_ok());
    // Sonst lehnt die Aufgabenplanung sie ab.
    assert!(plan::watcher("x", Some("S-1-5-21-7")).unwrap().contains("<LogonTrigger>") && matches!(&Task::read(&plan::watcher("x", Some("S-1-5-21-7")).unwrap()).unwrap().triggers[0].when, aufgaben::When::Logon(Some(user)) if user == "S-1-5-21-7"));
}
#[test]
fn lost_values() {
    let mut flow = sample(1, &FOLDERS);
    assert!(flow.problem().is_none());
    let last = flow.nodes.iter_mut().find(|node| node.kind == Kind::Notify).unwrap();
    last.set("Text", "{Tag} {} {a b} {Ausgabe}");
    assert!(flow.problem().unwrap().1.ends_with("„Ausgabe“ gibt es davor nicht"));
}
#[test]
fn places() {
    use crate::place::*;
    assert!(split(r"C:\a\b.txt") == (r"C:\a", "b.txt") && split(r"C:\b.txt") == ("C:\\", "b.txt") && split("b") == ("", "b"));
    assert!(join("E:\\", "x") == "E:\\x" && join(r"C:\a", "") == r"C:\a" && join("E:", "") == "E:\\");
    assert!(ending("a.tar.gz") == "gz" && ending(".git").is_empty() && ending("a").is_empty());
    assert!(clean("a/b:c?. ") == "a_b_c_" && clean("NUL.txt") == "_NUL.txt" && clean("com1") == "_com1" && clean("  ") == "_" && clean("comic") == "comic");
    assert!(numbered("a.b.txt", 2) == "a.b (2).txt" && numbered("a", 3) == "a (3)");
    assert!(renamed("Urlaub", "x.JPG") == "Urlaub.JPG" && renamed("2026 x.jpg", "x.JPG") == "2026 x.jpg" && renamed("a.b", "x") == "a.b");
    assert!(below("E:\\", r"E:\Fotos\2024") == Some(r"Fotos\2024") && below(r"C:\ab", r"C:\abc").is_none() && below(r"c:\AB", r"C:\ab") == Some("") && below("C:\\ä", "C:\\x").is_none());
    let bag = describe(r"C:\x\foto.JPG", 5, 0, 3 * 86_400 + 5);
    assert!(bag.get("Alter") == Some("3") && bag.get("Art") == Some("Bilder") && bag.get("Ordner") == Some(r"C:\x"), "{bag:?}");
    let bag = moment(1_798_675_200 + 3661);
    assert!(bag.get("Tag") == Some("2026-12-31") && bag.get("Zeit") == Some("01:01") && month(1_798_675_200) == "2026-12", "{bag:?}");
}
#[test]
fn watches() {
    use crate::watch::*;
    let mut seen = Seen::default();
    let all = |names: &[(&str, u64)]| names.iter().map(|one| (String::from(one.0), one.1, 1)).collect::<Vec<_>>();
    let free = |_: &str| true;
    assert!(seen.look(&all(&[("alt.txt", 5)]), free).is_empty());
    // Wächst noch, ist noch offen, dann fertig. Halb Geladenes zählt nie.
    assert!(seen.look(&all(&[("alt.txt", 5), ("Neu.zip", 1), ("x.crdownload", 1)]), free).is_empty() && seen.is_waiting());
    assert!(seen.look(&all(&[("alt.txt", 5), ("Neu.zip", 2), ("x.crdownload", 1)]), free).is_empty());
    assert!(seen.look(&all(&[("alt.txt", 5), ("Neu.zip", 2)]), |_| false).is_empty());
    assert!(seen.look(&all(&[("alt.txt", 5), ("Neu.zip", 2)]), free) == ["Neu.zip"] && !seen.is_waiting());
    assert!(seen.look(&all(&[("alt.txt", 9), ("Neu.zip", 2)]), free).is_empty());
    // Weg und wieder da ist wieder neu, außer sie hat es selbst hingelegt.
    assert!(seen.look(&all(&[("Neu.zip", 2)]), free).is_empty());
    seen.skip("Selbst.txt");
    let now = all(&[("alt.txt", 5), ("Neu.zip", 2), ("selbst.txt", 1)]);
    assert!(seen.look(&now, free).is_empty() && seen.look(&now, free) == ["alt.txt"]);
    let mut pace = Pace::default();
    assert!((0..200).all(|at| !pace.starts(at * 10)));
    let mut pace = Pace::default();
    assert!((0..60).all(|at| !pace.starts(at * 2)) && pace.starts(120) && !pace.starts(1000));
}
