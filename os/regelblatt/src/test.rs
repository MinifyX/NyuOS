// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{state::{Field, For, Job, Sent, Tab}, view::when, Act, State};
use alloc::{format, string::String, vec::Vec};
use grafik::{Scale, Surface, TextCache};
use netz::{filter::{read_line, read_ports, write_filters, Defaults, Filter, Peers, Protocol, Until}, firewall::{DOMAIN, PRIVATE, PUBLIC}};

const NOW: u64 = 1_798_675_200; // 31.12.2026, 0 Uhr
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
}
fn click(state: &mut State, screen: &mut Screen, act: Act) {
    screen.draw(state);
    let area = state.base.area_of(act).unwrap_or_else(|| panic!("{act:?} ist nicht zu sehen"));
    let at = (state.base.scale.to((area.left + area.right) / 2), state.base.scale.to((area.top + area.bottom) / 2));
    assert!(state.base.at(at.0, at.1) == Some(act), "{act:?} ist verdeckt von {:?}", state.base.at(at.0, at.1));
    state.hover(at.0, at.1);
    state.press(at.0, at.1);
    state.release(at.0, at.1);
    screen.draw(state);
}
fn filters() -> Vec<Filter> {
    let one = |id: u32, name: &str, path: &str, ports: &str, near: bool, last: u64| Filter { id, name: name.into(), on: true, incoming: true, path: if path.is_empty() { String::new() } else { format!(r"C:\Programme\{path}") }, protocol: Protocol::Tcp,
        ports: read_ports(ports).unwrap(), peers: Peers { near, ranges: Vec::new() }, nets: PRIVATE | DOMAIN, last, ..Filter::default() };
    alloc::vec![
        one(1, "Minecraft-Server", r"Java\bin\java.exe", "25565", true, NOW - 130),
        Filter { peers: netz::filter::read_peers("192.168.1.20").unwrap(), nets: PRIVATE, ..one(2, "Webserver testen", "node.exe", "8080, 8443", false, NOW - 26_000) },
        one(3, "Fernzugriff SSH", "sshd.exe", "22", true, NOW - 86_400),
        Filter { on: false, blocks: true, protocol: Protocol::Any, nets: PRIVATE | DOMAIN | PUBLIC, ..one(4, "Alter Drucker", "", "", false, 0) },
        Filter { incoming: false, blocks: true, protocol: Protocol::Any, nets: PRIVATE | DOMAIN | PUBLIC, ..one(5, "Spiel ohne Internet", "spiel.exe", "", false, NOW - 400_000) },
        Filter { incoming: false, until: Until::Time(NOW + 3000), ..one(6, "Updates nur zu Hause", "update.exe", "443", false, NOW - 30) },
    ]
}
fn list(filters: &[Filter], stale: &str) -> String {
    format!("{PRIVATE}\tZuhause\t{NOW}\t{stale}\n{}", write_filters(filters, &Defaults::default(), false))
}
fn state() -> State {
    let mut state = State::default();
    state.zone = 3600;
    state.set_time(1000);
    assert!(state.jobs == [Job::Order(Sent::List, "liste".into())]);
    state.jobs.clear();
    state.answered(Sent::List, Ok(list(&filters(), "2")));
    state
}
fn orders(state: &mut State) -> Vec<(Sent, String)> {
    core::mem::take(&mut state.jobs).into_iter().filter_map(|job| if let Job::Order(sent, text) = job { Some((sent, text)) } else { None }).filter(|one| one.1 != "liste" && one.1 != "blockiert").collect()
}
/// Antwortet wie der Kernel nach einem Ja.
fn yes(state: &mut State) -> Vec<Filter> {
    orders(state).into_iter().map(|(sent, text)| {
        let filter = read_line(text.strip_prefix("setze\n").unwrap()).unwrap();
        let id = if filter.id == 0 { 50 } else { filter.id };
        state.answered(sent, Ok(format!("{id}")));
        filter
    }).collect()
}

#[test]
fn times() {
    for (time, text) in [(0, "Noch nie"), (NOW - 20, "Gerade eben"), (NOW - 119, "Vor einer Minute"), (NOW - 600, "Vor 10 Minuten"), (NOW - 4000, "Gestern"), (NOW - 3600 * 24 * 4, "27.12."), (NOW - 86_400 * 306, "28.2.")] {
        assert!(when(time, NOW, 0) == text, "{text}: {}", when(time, NOW, 0));
    }
    assert!(when(NOW - 4000, NOW, 7200) == "Heute, 00:53", "{}", when(NOW - 4000, NOW, 7200));
}
#[test]
fn pictures() {
    for (size, percent, name) in [((1288, 860), 125, "breit"), ((728, 640), 100, "mittel"), ((452, 640), 125, "schmal")] {
        let mut state = state();
        state.alone = name == "schmal";
        let mut screen = Screen::new(&mut state, size, percent);
        screen.draw(&mut state);
        show(&screen.image, &format!("{name}-ein"));
        click(&mut state, &mut screen, Act::Rule(2));
        show(&screen.image, &format!("{name}-regel"));
        state.act(Act::Tab(Tab::Out));
        screen.draw(&mut state);
        show(&screen.image, &format!("{name}-aus"));
        state.act(Act::Tab(Tab::Blocked));
        screen.draw(&mut state);
        state.answered(Sent::Blocked, Ok(format!("{NOW}\t1\t0\t1\t203.0.113.9\t443\tnein\tC:\\Programme\\Discord\\discord.exe\n{}\t12\t1\t1\t192.168.1.44\t3389\tnichts\t\n{}\t3\t0\t0\t2001:db8::7\t443\t5\tC:\\Programme\\spiel.exe\n", NOW - 60, NOW - 90)));
        screen.draw(&mut state);
        assert!(state.blocked.len() == 3);
        show(&screen.image, &format!("{name}-blockiert"));
        state.act(Act::Tab(Tab::Test));
        for (field, text) in [(Field::TestIp, "192.168.1.44"), (Field::TestPort, "25565")] {
            click(&mut state, &mut screen, Act::Field(field));
            state.insert(text);
        }
        state.program(For::Test, r"C:\Programme\Java\bin\java.exe".into());
        orders(&mut state);
        click(&mut state, &mut screen, Act::Test);
        assert!(orders(&mut state) == [(Sent::Test, "pruefen\t1\t1\t25565\t192.168.1.44\tC:\\Programme\\Java\\bin\\java.exe".into())]);
        state.answered(Sent::Test, Ok("ja\t1".into()));
        screen.draw(&mut state);
        show(&screen.image, &format!("{name}-pruefen"));
    }
}
#[test]
fn works() {
    let mut state = state();
    let mut screen = Screen::new(&mut state, (1288, 1000), 100);
    // An einer Regel, die gilt, ändert sich erst mit „Übernehmen“ etwas.
    click(&mut state, &mut screen, Act::Rule(1));
    click(&mut state, &mut screen, Act::InNet(PUBLIC));
    click(&mut state, &mut screen, Act::Field(Field::Ports));
    state.key(0x41, true, false);
    state.insert("25565-25570");
    assert!(orders(&mut state).is_empty());
    click(&mut state, &mut screen, Act::Apply);
    assert!(state.busy);
    // Solange die Karte offen ist, geht nichts Zweites los.
    state.act(Act::Switch(1));
    let sent = orders(&mut state);
    assert!(sent.len() == 1);
    state.answered(sent[0].0.clone(), Err(String::new()));
    assert!(!state.busy && state.note.is_none() && state.is_changed() && state.saved().unwrap().nets == PRIVATE | DOMAIN);
    click(&mut state, &mut screen, Act::Apply);
    let new = yes(&mut state);
    assert!(new[0].nets == PRIVATE | DOMAIN | PUBLIC && new[0].ports == [(25565, 25570)] && !state.is_changed());
    // Falsche Ports werden nicht gesendet, und Verwerfen holt den alten Stand zurück.
    click(&mut state, &mut screen, Act::Field(Field::Ports));
    state.insert(", 70000");
    state.key(0xd, false, false);
    assert!(!state.is_right(Field::Ports) && !state.is_changed());
    state.act(Act::Discard);
    assert!(state.is_right(Field::Ports));
    // Ausschalten: Der Schalter wartet auf die Antwort.
    click(&mut state, &mut screen, Act::Switch(1));
    assert!(state.saved().unwrap().on);
    assert!(!yes(&mut state)[0].on && !state.saved().unwrap().on);
    // Eine Regel, die aus ist, wird gleich gespeichert.
    click(&mut state, &mut screen, Act::Blocks(true));
    assert!(yes(&mut state)[0].blocks);
    // Neue Regeln sind aus und gelten im Netz von jetzt.
    click(&mut state, &mut screen, Act::New);
    click(&mut state, &mut screen, Act::NewSsh);
    let new = yes(&mut state);
    assert!(new[0].id == 0 && !new[0].on && new[0].nets == PRIVATE && new[0].ports == [(22, 22)] && state.chosen == Some(50) && state.saved().unwrap().name == "SSH");
    // Löschen und zurückholen, auch das nur ausgeschaltet
    click(&mut state, &mut screen, Act::Delete);
    let (sent, text) = orders(&mut state).remove(0);
    assert!(text == "weg\t50");
    state.answered(sent, Ok(String::new()));
    assert!(state.chosen == Some(1) && state.filters.len() == 6);
    click(&mut state, &mut screen, Act::Undo);
    assert!(yes(&mut state)[0].name == "SSH" && state.note.is_none());
    // Voreinstellung
    click(&mut state, &mut screen, Act::Net(2));
    click(&mut state, &mut screen, Act::Preset(2, true, true));
    assert!(orders(&mut state) == [(Sent::Preset, "vorgabe\t2\t1".into())]);
    state.answered(Sent::Preset, Ok(String::new()));
    // Geändertes Programm
    click(&mut state, &mut screen, Act::Rule(2));
    click(&mut state, &mut screen, Act::Renew);
    assert!(yes(&mut state)[0].hash == [0; 32]);
    // Aus „Blockiert“ eine Regel
    state.act(Act::Tab(Tab::Blocked));
    state.answered(Sent::Blocked, Ok(format!("{NOW}\t1\t0\t1\t203.0.113.9\t443\tnein\tC:\\x\\discord.exe\n")));
    click(&mut state, &mut screen, Act::Blocked(0));
    let new = yes(&mut state);
    assert!(new[0].name == "discord" && !new[0].on && !new[0].incoming && new[0].ports == [(443, 443)] && state.tab == Tab::Out);
}
#[test]
fn files() {
    let mut state = state();
    state.act(Act::Save);
    let Some(Job::Save(text)) = state.jobs.pop() else { panic!() };
    // Dieselben Regeln noch einmal: nichts zu tun
    state.load(&text);
    assert!(orders(&mut state).is_empty());
    state.filters.truncate(1);
    state.load(&text);
    let sent = orders(&mut state);
    assert!(sent.len() == 5 && sent.iter().all(|one| { let new = read_line(one.1.strip_prefix("setze\n").unwrap()).unwrap(); !new.on && new.id == 0 && new.hash == [0; 32] }));
    state.load("etwas anderes");
    assert!(state.note.as_ref().is_some_and(|note| note.0.contains("keine Regeln")));
    // Kaputte Antworten ändern nichts.
    for text in ["", "\n", "1\t\t2\n", "x\ty\tz\t\nNyuOS Firewall-Regeln 1\n"] {
        state.answered(Sent::List, Ok(text.into()));
        assert!(state.filters.len() == 1);
    }
}
