// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{state::{Page, Target}, Act, Auto, Job, State};
use ablauf::{run::{run, Begin, Event, Line, Report, World}, samples::{sample, Folders}, Bag, Flow, Kind, Node};
use alloc::{format, string::String, vec, vec::Vec};
use grafik::{Scale, Surface, TextCache};

const NOW: i64 = 1_798_675_200 + 23 * 3600 + 20 * 60; // 31.12.2026, 23:20 Uhr
const FOLDERS: Folders = Folders { downloads: r"C:\Benutzer\Mini\Downloads", documents: r"C:\Benutzer\Mini\Dokumente" };
/// Mit `EDITOR_BILDER` entstehen Bilder zum Ansehen, mit `DUNKEL` dunkel.
fn show(image: &Surface, name: &str) {
    if let Ok(folder) = std::env::var("EDITOR_BILDER") {
        let bounds = image.bounds();
        let mut out = format!("P6\n{} {}\n255\n", bounds.width(), bounds.height()).into_bytes();
        (0..bounds.height()).for_each(|y| image.read(y).iter().for_each(|&pixel| out.extend([pixel >> 16, pixel >> 8, pixel].map(|part| part as u8))));
        std::fs::write(format!("{folder}/{name}.ppm"), out).unwrap();
    }
}
struct Screen {
    image: Surface,
    cache: TextCache,
    size: (i32, i32),
}
impl Screen {
    fn new(state: &mut State, size: (i32, i32), percent: i32) -> Screen {
        if std::env::var("DUNKEL").is_ok() {
            grafik::set_shade(grafik::shade::DARK);
        }
        let scale = Scale::small(percent);
        state.base.scale = scale;
        Screen { image: Surface::new(scale.to(size.0), scale.to(size.1), 0).unwrap(), cache: TextCache::new(), size }
    }
    fn draw(&mut self, state: &mut State) {
        state.draw(&mut self.image, &mut self.cache);
        for (area, act) in &state.base.hits {
            assert!(area.left >= 0 && area.right <= self.size.0 && area.top >= -1 && area.bottom <= self.size.1 + 20, "{act:?} ragt hinaus: {area:?}");
        }
    }
    fn save(&mut self, state: &mut State, name: &str) {
        self.draw(state);
        show(&self.image, name);
    }
    fn spot(&mut self, state: &mut State, act: Act) -> (i32, i32) {
        self.draw(state);
        let area = state.base.area_of(act).unwrap_or_else(|| panic!("{act:?} ist nicht zu sehen"));
        let at = (state.base.scale.to((area.left + area.right) / 2), state.base.scale.to((area.top + area.bottom) / 2));
        assert!(state.base.at(at.0, at.1) == Some(act), "{act:?} ist verdeckt von {:?}", state.base.at(at.0, at.1));
        at
    }
    fn click(&mut self, state: &mut State, act: Act) {
        let at = self.spot(state, act);
        state.hover(at.0, at.1);
        state.press(at.0, at.1);
        state.release(at.0, at.1);
        self.draw(state);
    }
    fn drag(&mut self, state: &mut State, from: (i32, i32), to: (i32, i32)) {
        state.press(from.0, from.1);
        state.hover((from.0 + to.0) / 2, (from.1 + to.1) / 2);
        state.hover(to.0, to.1);
        state.release(to.0, to.1);
        self.draw(state);
    }
}
fn letters(state: &mut State, text: &str) {
    text.chars().for_each(|c| state.letter(c));
}
struct Fake(Vec<Bag>);
impl World for Fake {
    fn act(&mut self, node: &Node, bag: &Bag, _dry: bool) -> Result<Bag, String> {
        if node.kind == Kind::Bin && bag.get("Name") == Some("setup.exe") { Err("„setup.exe“ ist noch geöffnet.".into()) } else { Ok(Bag::default()) }
    }
    fn files(&mut self, _folder: &str, _deep: bool) -> Result<Vec<Bag>, String> {
        Ok(self.0.clone())
    }
    fn rest(&mut self, _seconds: u32) -> bool {
        true
    }
    fn is_stopped(&self) -> bool {
        false
    }
    fn told(&mut self, _event: Event) {}
}
fn files() -> Vec<Bag> {
    [("setup.exe", 41, 88i64 << 20), ("rechnung.pdf", 3, 220_000), ("urlaub.jpg", 0, 4_100_000), ("alt.zip", 90, 3 << 30)].into_iter().map(|(name, age, size)| Bag::default().with("Datei", format!(r"C:\Benutzer\Mini\Downloads\{name}"))
        .with("Name", name).with("Endung", name.rsplit('.').next().unwrap()).with("Ordner", FOLDERS.downloads).with("Größe", size).with("Alter", age)).collect()
}
fn report(flow: &Flow) -> Report {
    run(flow, Begin::Start(Bag::default()), false, &mut Fake(files()))
}
fn line(file: &str, start: i64, took: u64, failed: u32, text: &str) -> Line {
    Line { start, took, failed, stopped: false, file: file.into(), name: file.into(), text: text.into() }
}
fn auto(at: usize, name: &str, on: bool) -> Auto {
    let mut flow = sample(at, &FOLDERS);
    flow.name = name.into();
    if at == 2 {
        flow.node_mut(2).unwrap().set("Adresse", "https://nyuos.de/");
    }
    let granted = flow.rights();
    let report = (at == 0).then(|| report(&flow));
    Auto { file: name.into(), flow, on, granted, runs: 89, report }
}
fn state() -> State {
    let day = 86_400;
    let today = NOW - NOW % day;
    let autos = vec![auto(0, "Downloads sortieren", true), auto(1, "USB-Stick sichern", true), auto(2, "NyuOS-Seite beobachten", false)];
    let history = vec![line("Downloads sortieren", today + 20 * 3600, 4200, 1, "„setup.exe“ ist noch geöffnet."), line("USB-Stick sichern", today + 19 * 3600 + 42 * 60, 131_000, 0, ""), line("Alte Automation", today - day + 3600, 300, 0, ""),
        line("Downloads sortieren", today - 4 * 3600, 5000, 0, "")];
    let mut state = State::new(autos, history);
    (state.now, state.downloads, state.documents) = (NOW, FOLDERS.downloads.into(), FOLDERS.documents.into());
    state.set_time(1000);
    state
}
#[test]
fn looks() {
    for (size, percent) in [((1240, 760), 100), ((720, 480), 100), ((1000, 640), 150)] {
        let mut state = state();
        let mut screen = Screen::new(&mut state, size, percent);
        let name = |part: &str| format!("{part}-{}-{percent}", size.0);
        screen.save(&mut state, &name("liste"));
        screen.click(&mut state, Act::Card(0));
        assert!(state.page == Page::Flow(0));
        screen.save(&mut state, &name("fehler"));
        state.act(Act::Node(4));
        state.key(0x1b, false, false, false);
        assert!(state.page == Page::List);
        screen.click(&mut state, Act::History);
        screen.save(&mut state, &name("verlauf"));
        screen.click(&mut state, Act::Row(1));
        screen.save(&mut state, &name("usb"));
        // Zurück führt zum Verlauf und erst dann zur Übersicht.
        screen.click(&mut state, Act::Back);
        assert!(state.page == Page::History);
        screen.click(&mut state, Act::Back);
        assert!(state.page == Page::List);
    }
}
#[test]
fn builds() {
    let mut state = state();
    let mut screen = Screen::new(&mut state, (1240, 760), 100);
    screen.click(&mut state, Act::New);
    screen.save(&mut state, "neu");
    assert!(state.kinds().iter().all(|kind| kind.is_start()));
    screen.click(&mut state, Act::Kind(Kind::File));
    screen.save(&mut state, "ausloeser");
    screen.click(&mut state, Act::Param(0));
    assert!(state.jobs == [Job::Folder(1, "Ordner")]);
    state.jobs.clear();
    state.chosen(1, "Ordner", r"D:\Aufnahmen");
    screen.click(&mut state, Act::Step);
    screen.save(&mut state, "auswahl");
    letters(&mut state, "wenn");
    screen.save(&mut state, "suche");
    state.key(0xd, false, false, false);
    screen.draw(&mut state);
    let flow = state.flow().unwrap();
    assert!(flow.nodes.len() == 2 && flow.links.len() == 1 && flow.problem().is_none());
    screen.click(&mut state, Act::Param(0));
    screen.save(&mut state, "menue");
    screen.click(&mut state, Act::Option(0, 2));
    assert!(state.node().unwrap().get("Prüfen") == "Name");
    screen.click(&mut state, Act::Undo);
    assert!(state.node().unwrap().get("Prüfen") == "Größe");
    // Ein Klick ins Feld, alles weg, neuer Wert
    screen.click(&mut state, Act::Param(2));
    state.key(0x41, true, false, false);
    letters(&mut state, "2,5 GB");
    screen.save(&mut state, "wert");
    state.key(0xd, false, false, false);
    assert!(state.flow().unwrap().node(2).unwrap().get("Wert") == "2,5 GB");
    // Eine Linie ins Leere gezogen, dort kommt der nächste Schritt hin.
    state.act(Act::Fit);
    state.set_time(5000);
    let port = screen.spot(&mut state, Act::Port(2, 1));
    screen.drag(&mut state, port, (port.0 + 40, port.1 + 120));
    screen.click(&mut state, Act::Kind(Kind::Notify));
    screen.click(&mut state, Act::Param(0));
    letters(&mut state, "Zu klein: ");
    screen.click(&mut state, Act::Value(0));
    screen.save(&mut state, "werte");
    let name = state.flow().unwrap().offers(3).iter().position(|name| *name == "Name").unwrap();
    screen.click(&mut state, Act::Put(0, name as u8));
    assert!(state.node().unwrap().get("Text") == "Zu klein: {Name}");
    // Dazwischen kommt noch ein Schritt.
    state.act(Act::Fit);
    state.set_time(9000);
    screen.click(&mut state, Act::Link(1));
    screen.click(&mut state, Act::Insert(1));
    screen.click(&mut state, Act::Kind(Kind::Wait));
    let flow = state.flow().unwrap();
    assert!(flow.links.len() == 3 && flow.behind(2).len() == 3 && flow.nodes.len() == 4);
    state.set_time(12_000);
    screen.save(&mut state, "gebaut");
    // Von Ausgang zu Eingang, im Kreis aber nicht
    state.act(Act::Fit);
    state.set_time(15_000);
    let (port, to) = (screen.spot(&mut state, Act::Port(3, 0)), screen.spot(&mut state, Act::Node(2)));
    screen.drag(&mut state, port, to);
    assert!(state.flow().unwrap().links.len() == 3 && state.toast.is_some());
    let (port, to) = (screen.spot(&mut state, Act::Port(2, 0)), screen.spot(&mut state, Act::Node(3)));
    screen.drag(&mut state, port, to);
    assert!(state.flow().unwrap().links.len() == 4);
    // Verschieben rastet ein und ist wieder rückgängig zu machen.
    let node = screen.spot(&mut state, Act::Node(4));
    let before = state.flow().unwrap().node(4).unwrap().clone();
    screen.drag(&mut state, node, (node.0 + 60, node.1 + 90));
    let after = state.flow().unwrap().node(4).unwrap().clone();
    assert!((after.x, after.y) != (before.x, before.y) && after.x % 14 == 0 && after.y % 14 == 0);
    state.key(0x5a, true, false, false);
    assert!(state.flow().unwrap().node(4) == Some(&before));
    state.key(0x2e, false, false, false);
    assert!(state.flow().unwrap().node(4).is_none());
    assert!(Flow::read(&state.flow().unwrap().write()).as_ref() == state.flow());
}
#[test]
fn asks() {
    let mut state = state();
    let mut screen = Screen::new(&mut state, (1240, 760), 100);
    screen.click(&mut state, Act::Sample(0));
    let at = state.autos.len() - 1;
    assert!(state.page == Page::Flow(at) && state.autos[at].flow.name == "Downloads sortieren 2");
    state.autos[at].file = "neu".into();
    screen.click(&mut state, Act::Switch(at as u16));
    assert!(!state.autos[at].on);
    screen.save(&mut state, "frage");
    screen.click(&mut state, Act::Deny);
    assert!(!state.autos[at].on && state.autos[at].granted.is_empty());
    screen.click(&mut state, Act::Switch(at as u16));
    screen.click(&mut state, Act::Allow);
    assert!(state.autos[at].is_ready());
    // Kommt etwas dazu, hält sie an, bis der Benutzer zustimmt.
    state.set(5, "Ziel", r"D:\Woanders");
    assert!(state.autos[at].on && !state.autos[at].is_ready());
    screen.save(&mut state, "wartet");
    screen.click(&mut state, Act::Allow);
    assert!(state.autos[at].missing() == [r"Dateien nach „D:\Woanders“ verschieben"]);
    screen.click(&mut state, Act::Allow);
    assert!(state.autos[at].is_ready());
    // Ein Schritt, den es noch gar nicht richtig gibt
    state.set(5, "Ziel", "");
    screen.click(&mut state, Act::Switch(at as u16));
    screen.click(&mut state, Act::Switch(at as u16));
    assert!(!state.autos[at].on && state.toast.is_some() && state.picked == Some(5));
    screen.save(&mut state, "fehlt");
}
#[test]
fn tries() {
    let mut state = state();
    let mut screen = Screen::new(&mut state, (1240, 760), 100);
    screen.click(&mut state, Act::Card(0));
    screen.click(&mut state, Act::Run);
    assert!(state.jobs == [Job::Run { file: "Downloads sortieren".into(), dry: true, only: None }]);
    state.jobs.clear();
    [Event::Begins(1), Event::Ends(1, true), Event::Begins(2)].into_iter().for_each(|event| state.event(event));
    screen.save(&mut state, "laeuft");
    screen.click(&mut state, Act::Run);
    assert!(state.jobs == [Job::Stop]);
    let report = report(state.flow().unwrap());
    state.ended("Downloads sortieren", report, line("Downloads sortieren", NOW, 10, 1, "„setup.exe“ ist noch geöffnet."));
    assert!(state.history.len() == 4 && state.autos[0].runs == 89);
    screen.draw(&mut state);
    screen.click(&mut state, Act::Link(1));
    screen.save(&mut state, "daten");
    screen.click(&mut state, Act::More(1));
    assert!(state.bag == 1);
    screen.click(&mut state, Act::Node(4));
    screen.save(&mut state, "schritt");
    screen.click(&mut state, Act::Dry);
    screen.click(&mut state, Act::Again);
    assert!(state.jobs.last() == Some(&Job::Again("Downloads sortieren".into())));
    state.ended("Downloads sortieren", Report::default(), line("Downloads sortieren", NOW, 10, 0, ""));
    assert!(state.history.len() == 5 && state.autos[0].runs == 90);
    // Löschen lässt sich zurücknehmen.
    screen.click(&mut state, Act::Title);
    screen.save(&mut state, "titel");
    screen.click(&mut state, Act::Remove);
    assert!(state.autos.len() == 2);
    screen.save(&mut state, "geloescht");
    screen.click(&mut state, Act::Restore);
    assert!(state.autos.len() == 3 && state.autos[0].flow.name == "Downloads sortieren");
    screen.click(&mut state, Act::Card(0));
    screen.click(&mut state, Act::Title);
    screen.click(&mut state, Act::Rename);
    assert!(state.writing.as_ref().unwrap().0 == Target::Title);
    letters(&mut state, "Aufräumen");
    screen.save(&mut state, "name");
    state.key(0xd, false, false, false);
    assert!(state.autos[0].flow.name == "Aufräumen");
}
