// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{state::{Job, Order, Outcome, Tab, Told}, Act, State};
use ablauf::{run::Line, samples::{sample, Folders}};
use ablaufblatt::Auto;
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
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
            assert!(area.left >= 0 && area.right <= self.size.0 && area.top >= 0 && area.bottom <= self.size.1 + 20, "{act:?} ragt hinaus: {area:?}");
        }
    }
    fn click(&mut self, state: &mut State, act: Act) {
        self.draw(state);
        let area = state.base.area_of(act).unwrap_or_else(|| panic!("{act:?} ist nicht zu sehen"));
        let at = (state.base.scale.to((area.left + area.right) / 2), state.base.scale.to((area.top + area.bottom) / 2));
        assert!(state.base.at(at.0, at.1) == Some(act), "{act:?} ist verdeckt von {:?}", state.base.at(at.0, at.1));
        state.hover(at.0, at.1);
        state.press(at.0, at.1);
        state.release(at.0, at.1);
        self.draw(state);
    }
}
fn told(at: usize, account: u32, who: &str, on: bool, history: Vec<Line>) -> Told {
    let mut auto = Auto::new(sample(at, &FOLDERS));
    (auto.file, auto.on, auto.granted, auto.runs) = (auto.flow.name.clone(), on, auto.flow.rights(), 12 * history.len() as u32);
    Told { account, who: who.into(), own: account == 1000, auto, history }
}
fn run(ago: i64, failed: u32, text: &str) -> Line {
    Line { start: NOW - ago, took: 2300, failed, text: text.into(), ..Line::default() }
}
fn all() -> Vec<Told> {
    let mut stuck = told(0, 1001, "Alex", true, vec![]);
    stuck.auto.granted.pop();
    vec![stuck, told(1, 1001, "Alex", false, vec![run(90_000, 0, "")]), told(0, 1000, "Mini", true, vec![run(1200, 3, "„Rechnung.pdf“ ist noch von einem anderen Programm geöffnet."), run(87_600, 0, ""), run(174_000, 0, ""), run(260_400, 0, "")]),
        told(1, 1000, "Mini", true, vec![run(20, 0, "")])]
}
fn state(hidden: u32) -> State {
    let mut state = State::default();
    state.now = NOW;
    state.set_time(1000);
    assert!(state.jobs == [Job::Order(Order::List)]);
    state.jobs.clear();
    state.answered(Order::List, Ok(()), Some((all(), hidden)));
    state
}
fn key(state: &State, who: &str, at: usize) -> u64 {
    let name = sample(at, &FOLDERS).name;
    state.all.iter().find(|one| one.who == who && one.name() == name).unwrap().key()
}
#[test]
fn pictures() {
    for (name, size, percent) in [("breit", (1290, 850), 100), ("mittel", (752, 640), 125), ("schmal", (446, 560), 100)] {
        let mut state = state(1);
        state.alone = size.0 < 500;
        let mut screen = Screen::new(&mut state, size, percent);
        screen.draw(&mut state);
        show(&screen.image, &format!("{name}-liste"));
        let failed = key(&state, "Mini", 0);
        screen.click(&mut state, Act::Choose(failed));
        state.more = true;
        screen.draw(&mut state);
        show(&screen.image, &format!("{name}-fehler"));
        if state.narrow {
            state.act(Act::Back);
        }
        let stuck = key(&state, "Alex", 0);
        screen.click(&mut state, Act::Choose(stuck));
        show(&screen.image, &format!("{name}-wartet"));
        state.act(Act::Tab(Tab::Failed));
        state.all.clear();
        screen.draw(&mut state);
        show(&screen.image, &format!("{name}-leer"));
    }
}
#[test]
fn switching() {
    let mut state = state(0);
    let mut screen = Screen::new(&mut state, (1290, 850), 100);
    // Die eigenen stehen oben, die erste ist gewählt.
    assert_eq!(state.all.iter().map(|one| one.own).collect::<Vec<_>>(), [true, true, false, false]);
    assert_eq!(state.chosen, Some(state.all[0].key()));
    let backup = key(&state, "Alex", 1);
    screen.draw(&mut state);
    state.act(Act::Switch(backup));
    let file = state.all.iter().find(|one| one.key() == backup).unwrap().auto.file.clone();
    assert_eq!(core::mem::take(&mut state.jobs), [Job::Order(Order::Switch(1001, file.clone(), true))]);
    // Solange das unterwegs ist, zählt keine ältere Liste.
    state.answered(Order::List, Ok(()), Some((all(), 0)));
    assert!(state.all.iter().find(|one| one.key() == backup).unwrap().auto.on);
    state.answered(Order::Switch(1001, file, true), Err(5), Some((all(), 0)));
    assert!(!state.all.iter().find(|one| one.key() == backup).unwrap().auto.on);
    assert_eq!(state.note.as_deref(), Some("Dafür braucht es Administratorrechte."));
}
#[test]
fn permission() {
    let mut state = state(0);
    let stuck = key(&state, "Alex", 0);
    let at = state.all.iter().position(|one| one.key() == stuck).unwrap();
    assert_eq!(state.all[at].outcome(), Outcome::Waiting);
    // Ausschalten geht immer, einschalten erst mit dem Ja dessen, dem sie gehört.
    state.act(Act::Switch(stuck));
    assert_eq!(state.jobs.len(), 1);
    state.jobs.clear();
    state.act(Act::Switch(stuck));
    assert!(state.jobs.is_empty() && !state.all[at].auto.on && state.note.as_ref().is_some_and(|note| note.contains("Alex")));
    // Öffnen lassen sich nur die eigenen.
    state.choose(Some(stuck));
    state.act(Act::Open);
    assert!(state.jobs.is_empty());
    let own = key(&state, "Mini", 0);
    state.choose(Some(own));
    assert!(state.key(0xd));
    assert_eq!(state.jobs, [Job::Open(sample(0, &FOLDERS).name.to_string())]);
    state.act(Act::Tab(Tab::Failed));
    assert_eq!(state.shown().map(|one| String::from(one.name())).collect::<Vec<_>>(), [sample(0, &FOLDERS).name]);
}
