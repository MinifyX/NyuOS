// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{Act, Answer, Job, Order, State};
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use grafik::{Scale, Surface, TextCache};
use regwerk::{read, Before, Change, What, LARGE};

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
            assert!(area.left >= 0 && area.right <= self.size.0 + 1 && area.top >= 0 && area.bottom <= self.size.1 + 1, "{act:?} ragt hinaus: {area:?}");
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
const FILE: &str = r#"Windows Registry Editor Version 5.00

; Kleine Helfer für ein Spiel
[HKEY_CURRENT_USER\Software\Beispiel\Spiel]
"Name"="Mia"
"Breite"=dword:00000780
"Ordner"="D:\\Spiele\\Beispiel\\Ein ziemlich langer Ordner\\mit noch einem darin\\und noch einem"
"Alt"=-
"Schon"="da"
"Daten"=hex:01,02,03,04,05,06,07,08,09,0a,0b,0c,0d,0e,0f,10,11,12,13,14,15,16,\
  17,18,19,1a

[HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run]
"Beispiel"="\"C:\\Programme\\Beispiel\\start.exe\" /leise"

[HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Beispiel]
"Aus"=dword:00000001

[-HKEY_CURRENT_USER\Software\Beispiel\Rest]
"Kaputt"=dword:xyz
"#;
fn text(value: &str) -> Vec<u8> {
    value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
fn before(change: &Change) -> Before {
    match change.name() {
        Some("Breite") => Before::Value(4, vec![0, 5, 0, 0]),
        Some("Ordner") => Before::Value(1, text(r"C:\Spiele\Beispiel")),
        Some("Alt") => Before::Value(1, text("von früher")),
        Some("Schon") => Before::Value(1, text("da")),
        Some("Aus") => Before::Hidden(5),
        None if change.what == What::DropKey => Before::Key(3, 1),
        _ => Before::Nothing,
    }
}
fn orders(state: &mut State) -> Vec<Order> {
    core::mem::take(&mut state.jobs).into_iter().filter_map(|job| if let Job::Order(order) = job { Some(order) } else { None }).collect()
}
fn start(admin: bool, file: &str, size: (i32, i32), percent: i32) -> (State, Screen) {
    let mut state = State::new(admin);
    let mut screen = Screen::new(&mut state, size, percent);
    state.set_time(1);
    assert_eq!(orders(&mut state), [Order::List]);
    screen.draw(&mut state);
    state.open(r"C:\Benutzer\Mia\Downloads\Spiel.reg");
    let order = orders(&mut state).remove(0);
    let sheet = read(file.as_bytes()).unwrap();
    let old = sheet.changes.iter().map(before).collect();
    state.answered(order, Answer::Sheet(Some(sheet), old));
    screen.draw(&mut state);
    (state, screen)
}
fn at(state: &State, name: &str) -> usize {
    state.rows.iter().position(|row| row.change.name() == Some(name)).unwrap()
}
#[test]
fn looking() {
    let (mut state, mut screen) = start(false, FILE, (1000, 770), 100);
    show(&screen.image, "a");
    // Heikles steht oben, und was schon so ist, ist nicht gewählt.
    let names: Vec<_> = state.order.iter().map(|&at| state.rows[at].change.name().unwrap_or("-")).collect();
    assert_eq!(names, ["Beispiel", "Aus", "Name", "Breite", "Ordner", "Alt", "Schon", "Daten", "-"]);
    assert!(!state.rows[at(&state, "Schon")].on && state.wanted().count() == 8 && state.troubles.len() == 1);
    // Ein Klick im Text wählt die Änderung daneben, auch in der zweiten Zeile davon.
    click(&mut state, &mut screen, Act::Line(10));
    assert_eq!(state.chosen, Some(at(&state, "Daten")));
    let ordner = at(&state, "Ordner");
    click(&mut state, &mut screen, Act::Line(6));
    assert_eq!(state.chosen, Some(ordner));
    show(&screen.image, "b");
    assert!(state.base.area_of(Act::Row(ordner)).is_some());
    // Für den ganzen PC braucht es einen Administrator. Ohne diese Zeile geht es auch so.
    assert!(state.is_locked() && state.base.area_of(Act::Write).is_none());
    click(&mut state, &mut screen, Act::Elevate);
    assert_eq!(state.jobs.pop(), Some(Job::Elevate));
    state.act(Act::Check(at(&state, "Aus")));
    assert!(!state.is_locked());
    click(&mut state, &mut screen, Act::Write);
    let order = orders(&mut state).remove(0);
    let Order::Write { name, changes } = &order else { panic!() };
    assert!(name == "Spiel.reg" && changes.len() == 7 && changes.iter().all(|(at, change)| state.rows[*at].change == *change && !change.is_shared()));
    state.act(Act::Check(0));
    assert!(state.busy && state.rows[0].on, "Während des Eintragens ändert sich nichts");
    let failed = at(&state, "Breite");
    let results = changes.iter().map(|one| (one.0, if one.0 == failed { 5 } else { 0 })).collect();
    state.answered(order, Answer::Written("sicher.reg".into(), results));
    screen.draw(&mut state);
    show(&screen.image, "c");
    assert!(state.rows[failed].on && !state.rows[ordner].on && state.note.as_ref().unwrap().0.starts_with("6 von 7"));
    orders(&mut state);
    click(&mut state, &mut screen, Act::Undo);
    let order = orders(&mut state).remove(0);
    assert_eq!(order, Order::Restore("sicher.reg".into()));
    state.answered(order, Answer::Restored(0));
    assert!(state.rows[ordner].on && state.rows[ordner].done.is_none());
    // Zu groß zum Sichern: nichts geschieht, und alles bleibt gewählt.
    orders(&mut state);
    state.act(Act::Write);
    let order = orders(&mut state).remove(0);
    state.answered(order, Answer::Failed(LARGE));
    assert!(!state.busy && state.wanted().count() == 7 && state.note.as_ref().unwrap().1.is_none());
}
#[test]
fn keys() {
    let (mut state, mut screen) = start(true, FILE, (1000, 500), 125);
    for _ in 0..20 {
        assert!(state.key(0x28, false));
        screen.draw(&mut state);
        screen.draw(&mut state);
        assert!(state.base.area_of(Act::Row(state.chosen.unwrap())).is_some_and(|area| area.height() >= 50), "Die gewählte Zeile ist nicht zu sehen");
    }
    assert_eq!(state.chosen, state.order.last().copied());
    assert!(state.key(0x20, false) && !state.rows[state.chosen.unwrap()].on);
    assert!(state.key(0x41, true) && state.wanted().count() == 8 && !state.is_locked());
    assert!(state.key(0x41, true) && state.wanted().count() == 0);
    // Ein Wert, den der gelöschte Schlüssel mitnimmt, muss wieder hinein.
    let (state, _) = start(true, "REGEDIT4\n[-HKEY_CURRENT_USER\\X]\n[HKEY_CURRENT_USER\\X]\n\"Schon\"=\"da\"\n", (1000, 500), 100);
    assert!(state.wanted().count() == 2);
    // Und Esc führt zur Übersicht, von dort zu den Bereichen.
    let (mut state, _) = start(true, FILE, (1000, 500), 100);
    orders(&mut state);
    assert!(state.key(0x1b, false) && state.path.is_none() && !state.key(0x1b, false));
    state.act(Act::Back);
    assert_eq!(state.jobs, [Job::Order(Order::List), Job::Leave]);
}
#[test]
fn sizes() {
    let long = format!("{FILE}[HKEY_CURRENT_USER\\Software\\Viel]\n") + &(0..300).map(|at| format!("\"Wert {at}\"=dword:{at:x}\n")).collect::<String>();
    for percent in [100, 125, 150, 200] {
        for size in [(1000, 770), (720, 670), (460, 420), (360, 380), (1600, 900)] {
            let (mut state, mut screen) = start(false, &long, size, percent);
            state.alone = true;
            for text in [false, true] {
                state.act(Act::Text(text));
                screen.draw(&mut state);
                if percent == 100 && size.0 < 800 {
                    show(&screen.image, &format!("d{}{}", size.0, u8::from(text)));
                }
                for delta in [-120, -100_000, 100_000] {
                    state.wheel(delta, state.base.scale.to(20), false);
                    state.wheel(delta, state.base.scale.to(20), true);
                    state.wheel(delta, state.base.scale.to(size.0 - 30), false);
                    screen.draw(&mut state);
                }
            }
            state.act(Act::Back);
            screen.draw(&mut state);
            state.answered(Order::List, Answer::List(["2026-12-31 08.45.12 Spiel.reg", "2026-12-30 21.05.00 Explorer aufräumen.reg", "von Hand.reg"].map(|name| format!("C:\\S\\{name}")).to_vec()));
            screen.draw(&mut state);
            if percent == 100 {
                show(&screen.image, &format!("e{}", size.0));
            }
            state.wheel(-10_000, 100, false);
            click(&mut state, &mut screen, Act::Forget(2));
            assert_eq!(orders(&mut state).pop(), Some(Order::Forget(r"C:\S\von Hand.reg".to_string())));
        }
    }
    assert_eq!(["C:\\2026-12-31 08.45.12 a.reg", "C:\\Ein Name mit über zwanzig.reg", "2026-12-31 08.45.12 "].map(crate::plain_name), ["a.reg", "Ein Name mit über zwanzig.reg", "2026-12-31 08.45.12 "]);
    let mut state = State::new(false);
    state.answered(Order::Read(r"C:\x.txt".into()), Answer::Sheet(None, vec![]));
    assert_eq!(state.note.as_ref().unwrap().0, "„x.txt“ ist keine Registrierungsdatei.");
}
