// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{hosts, state::{is_path, Field, CHANGED}, Act, Job, Kind, Loaded, Order, State};
use alloc::{format, string::String, vec, vec::Vec};
use grafik::{Scale, Surface, TextCache};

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
    // Ganz links liegt nie ein Knopf darüber.
    let at = (state.base.scale.to(area.left + 6.min(area.width() / 2)), state.base.scale.to((area.top + area.bottom) / 2));
    assert!(state.base.at(at.0, at.1) == Some(act), "{act:?} ist verdeckt von {:?}", state.base.at(at.0, at.1));
    state.hover(at.0, at.1);
    state.press(at.0, at.1);
    state.release(at.0, at.1);
    screen.draw(state);
}
const FILE: &str = "\u{feff}# Eigene Namen\r\n192.168.1.20\tnas.example nas # Keller\r\n# 192.0.2.10    drucker.example\r\n\r\nfd00::20 nas.example\r\nkaputt nas\r\n10.0.0.5 spiel.example";
fn data() -> Loaded {
    let pair = |name: &str, value: &str| (String::from(name), String::from(value));
    Loaded { own: vec![pair("JAVA_HOME", r"%ProgramFiles%\Java\jdk-25"), pair("Path", r"%USERPROFILE%\bin;C:\Werkzeug\git\cmd;D:\Weg"), pair("EDITOR", "notepad")],
        all: vec![pair("Path", r"%SystemRoot%\System32;C:\Programme"), pair("ComSpec", "x")], hosts: FILE.into() }
}
/// Spielt das System: Speichert und antwortet.
fn serve(state: &mut State, now: &mut Loaded) {
    while !state.jobs.is_empty() {
        for job in core::mem::take(&mut state.jobs) {
            let Job::Order(order) = job else { continue };
            let answer = match &order {
                Order::Load => Ok(()),
                Order::Check(folder) => {
                    state.found(folder, !folder.starts_with("D:"));
                    continue;
                }
                Order::Var { all, old, new } => {
                    let list = if *all { &mut now.all } else { &mut now.own };
                    list.retain(|one| old.as_ref().is_none_or(|old| old.0 != one.0) && new.as_ref().is_none_or(|new| new.0 != one.0));
                    list.extend(new.clone());
                    Ok(())
                }
                Order::Hosts { old, new } if *old == now.hosts => {
                    now.hosts = new.clone();
                    Ok(())
                }
                Order::Hosts { .. } => Err(CHANGED),
            };
            state.answered(order, answer, Some(now.clone()));
        }
    }
}
fn start(kind: Kind, admin: bool, size: (i32, i32), percent: i32) -> (State, Screen, Loaded) {
    let mut state = State::new(kind, admin);
    state.known = vec![("USERPROFILE".into(), r"C:\Benutzer\Mia".into()), ("ProgramFiles".into(), r"C:\Programme".into())];
    let screen = Screen::new(&mut state, size, percent);
    let mut now = data();
    state.set_time(1);
    serve(&mut state, &mut now);
    (state, screen, now)
}
fn type_in(state: &mut State, screen: &mut Screen, field: Field, text: &str) {
    click(state, screen, Act::Field(field));
    state.key(0x41, true, false);
    state.insert(text);
    screen.draw(state);
}
#[test]
fn file() {
    let rows = hosts::rows(FILE);
    let told: Vec<_> = rows.iter().map(|row| (row.id, row.on, &row.value[..], &row.name[..], &row.note[..])).collect();
    assert_eq!(told, [(2, true, "192.168.1.20", "nas.example nas", "Keller"), (3, false, "192.0.2.10", "drucker.example", ""), (5, true, "fd00::20", "nas.example", ""), (7, true, "10.0.0.5", "spiel.example", "")]);
    // Nur diese Zeile ändert sich, auch die letzte ohne Zeilenende.
    let mut row = rows[1].clone();
    row.on = true;
    assert_eq!(hosts::with(FILE, 3, Some(&row)), FILE.replace("# 192.0.2.10    drucker", "192.0.2.10\tdrucker"));
    assert_eq!(hosts::with(FILE, 7, Some(&rows[3])), FILE.replace("5 spiel", "5\tspiel"));
    assert_eq!(hosts::with(FILE, 5, None), FILE.replace("fd00::20 nas.example\r\n", ""));
    assert_eq!(hosts::with(FILE, 0, Some(&rows[3])), format!("{FILE}\r\n10.0.0.5\tspiel.example\r\n"));
    assert_eq!(hosts::with("a\n", 0, Some(&rows[3])), "a\n10.0.0.5\tspiel.example\n");
    assert!(["nas", "a.b-c", "_x.y", "xn--ber-goa.example."].iter().all(|name| hosts::is_name(name)) && !["", "ä", "a b", "-a", "a..b", "1.2.3.4", "a#b"].iter().any(|name| hosts::is_name(name)));
    assert!(is_path("Path") && is_path("PSModulePath") && !is_path("PATHEXT") && !is_path("HOMEPATH") && !is_path("ä"));
}
#[test]
fn variables() {
    let (mut state, mut screen, mut now) = start(Kind::Vars, false, (1040, 700), 100);
    screen.draw(&mut state);
    show(&screen.image, "_v1");
    // Der Suchpfad steht oben, ein Ordner fehlt.
    assert!(state.rows[0].name == "Path" && state.is_missing(r"D:\Weg") && !state.is_missing(r"C:\Werkzeug\git\cmd") && !state.is_changed());
    click(&mut state, &mut screen, Act::Up(2));
    click(&mut state, &mut screen, Act::Drop(0));
    type_in(&mut state, &mut screen, Field::Folder, "\"C:\\Neu\"");
    state.key(0xd, false, false);
    serve(&mut state, &mut now);
    assert_eq!(state.draft.as_ref().unwrap().value, r"D:\Weg;C:\Werkzeug\git\cmd;C:\Neu");
    // Doppelt kommt keiner hinein, und ein gewählter wird ersetzt.
    type_in(&mut state, &mut screen, Field::Folder, r"c:\neu\");
    state.key(0xd, false, false);
    click(&mut state, &mut screen, Act::Folder(0));
    type_in(&mut state, &mut screen, Field::Folder, r"C:\Da");
    show(&screen.image, "_v2");
    // Wer noch nicht gespeichert hat, verliert nichts.
    let java = state.rows[2].id;
    click(&mut state, &mut screen, Act::Row(java));
    assert!(state.note.is_some() && state.draft.as_ref().unwrap().name == "Path");
    click(&mut state, &mut screen, Act::Save);
    serve(&mut state, &mut now);
    screen.draw(&mut state);
    assert!(now.own.contains(&("Path".into(), r"C:\Da;C:\Werkzeug\git\cmd;C:\Neu".into())) && !state.is_changed() && state.draft.as_ref().unwrap().name == "Path");
    show(&screen.image, "_v3");
    click(&mut state, &mut screen, Act::Undo);
    serve(&mut state, &mut now);
    assert!(now.own.contains(&data().own[1]) && now.own.len() == 3);
    // Umbenennen, dabei verschwindet der alte Name.
    click(&mut state, &mut screen, Act::Row(java));
    assert_eq!(state.filled(&state.draft.as_ref().unwrap().value), r"C:\Programme\Java\jdk-25");
    show(&screen.image, "_v4");
    for (name, right) in [("systemroot", false), ("a=b", false), ("editor", false), ("JDK", true)] {
        type_in(&mut state, &mut screen, Field::Name, name);
        assert_eq!(state.problem().is_none(), right, "{name}");
    }
    state.key(0xd, false, false);
    serve(&mut state, &mut now);
    assert!(now.own.len() == 3 && now.own.iter().any(|one| one.0 == "JDK") && !now.own.iter().any(|one| one.0 == "JAVA_HOME"));
    // Neu, und wieder löschen
    click(&mut state, &mut screen, Act::New);
    state.insert("NEU");
    type_in(&mut state, &mut screen, Field::Value, "1");
    click(&mut state, &mut screen, Act::Save);
    serve(&mut state, &mut now);
    assert!(now.own.len() == 4 && state.draft.as_ref().unwrap().name == "NEU");
    click(&mut state, &mut screen, Act::Delete);
    serve(&mut state, &mut now);
    assert!(now.own.len() == 3 && state.draft.is_some());
    // Für den ganzen PC braucht es einen Administrator.
    click(&mut state, &mut screen, Act::All(true));
    show(&screen.image, "_v5");
    assert!(state.base.area_of(Act::New).is_none() && state.base.area_of(Act::Drop(0)).is_none());
    state.key(0x2e, false, false);
    click(&mut state, &mut screen, Act::Elevate);
    assert_eq!(state.jobs.last(), Some(&Job::Elevate));
}
#[test]
fn entries() {
    let (mut state, mut screen, mut now) = start(Kind::Hosts, true, (1040, 700), 100);
    screen.draw(&mut state);
    show(&screen.image, "_h1");
    click(&mut state, &mut screen, Act::Switch(3));
    serve(&mut state, &mut now);
    assert!(now.hosts.contains("\r\n192.0.2.10\tdrucker.example\r\n") && state.chosen == Some(3));
    click(&mut state, &mut screen, Act::New);
    state.insert("10.0.0");
    screen.draw(&mut state);
    assert!(state.problem().is_some_and(|problem| problem.0 == Field::Value));
    state.insert(".9");
    type_in(&mut state, &mut screen, Field::Name, "NAS  neu.example");
    assert_eq!(state.twice(), Some("NAS"));
    show(&screen.image, "_h2");
    // Inzwischen ändert jemand anderes die Datei: Nichts geht verloren.
    now.hosts += "\r\n# fremd\r\n";
    click(&mut state, &mut screen, Act::Save);
    serve(&mut state, &mut now);
    assert!(!now.hosts.contains("neu.example") && state.note.is_some() && state.draft.as_ref().unwrap().value == "10.0.0.9");
    click(&mut state, &mut screen, Act::Save);
    serve(&mut state, &mut now);
    screen.draw(&mut state);
    assert!(now.hosts.ends_with("# fremd\r\n10.0.0.9\tNAS neu.example\r\n") && state.draft.as_ref().unwrap().value == "10.0.0.9" && state.rows.len() == 5);
    click(&mut state, &mut screen, Act::Delete);
    serve(&mut state, &mut now);
    assert!(now.hosts.ends_with("# fremd\r\n") && state.rows.len() == 4);
    click(&mut state, &mut screen, Act::Undo);
    serve(&mut state, &mut now);
    assert!(state.rows.len() == 5);
}
#[test]
fn sizes() {
    for kind in [Kind::Vars, Kind::Hosts] {
        for (size, percent) in [((420, 520), 100), ((640, 560), 125), ((899, 600), 150), ((900, 480), 100), ((1500, 900), 200)] {
            let (mut state, mut screen, mut now) = start(kind, false, size, percent);
            screen.draw(&mut state);
            state.detail = true;
            screen.draw(&mut state);
            for _ in 0..20 {
                state.wheel(-120, screen.image.bounds().right - 30);
                screen.draw(&mut state);
            }
            state.note = Some(("Gespeichert. Es gilt für jedes Programm, das du ab jetzt öffnest.".into(), Some(Order::Load)));
            screen.draw(&mut state);
            serve(&mut state, &mut now);
        }
    }
    // Ohne Einträge und bevor die Antwort da ist
    let mut state = State::new(Kind::Vars, false);
    let mut screen = Screen::new(&mut state, (420, 520), 100);
    screen.draw(&mut state);
    state.set_time(1);
    state.jobs.clear();
    state.answered(Order::Load, Ok(()), Some(Loaded::default()));
    screen.draw(&mut state);
    assert!(state.draft.is_none() && !state.key(9, false, false));
    click(&mut state, &mut screen, Act::New);
    show(&screen.image, "_s1");
    click(&mut state, &mut screen, Act::Back);
    assert!(!state.detail);
}
