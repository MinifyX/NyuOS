// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{state::{Act, Focus, Job, State, Which}, view, HEIGHT, WIDTH};
use alloc::{format, string::{String, ToString}, vec::Vec};
use grafik::{set_shade, Scale, Surface, TextCache};
use std::println;

const DEVICES: &str = "Geräte im Haus\r\n\r\nDrucker Flur     192.0.2.10   seit 2024-03-18\r\nDrucker Büro     192.0.2.11   seit 2025-11-02\r\nKamera Tür       192.0.2.24   seit 2026-01-30\r\nKamera Garten    192.0.2.25   seit 2026-05-09\r\nFernseher        192.0.2.40   seit 2023-12-24\r\nLautsprecher     192.0.2.41   seit 2026-08-15\r\n\r\nKamera Garage folgt im Frühling\r\n";
const PLAN: &str = "# Gartenplan\n\nAlles, was bis **Ostern** fertig sein soll.\n\n## Beete\n\n- [x] Rosen schneiden\n- [x] Erde bestellen, `12 Säcke`\n- [ ] Tomaten vorziehen\n- [ ] Rasen nachsäen\n\n## Bestellung\n\n1. Zwei Johannisbeeren\n2. Eine Stachelbeere\n3. Rindenmulch\n\n> Den großen Topf bekommt Mia zurück.\n\n```\nBeet = 3 m x 1,2 m\nErde = 0,4 m³\n```\n\nMehr dazu im [Pflanzkalender](https://example.org/kalender).\n\n| Pflanze | Abstand |\n|---|---|\n| Tomate | 60 cm |\n| Salat | 25 cm |\n\n![Beet von oben](beet.png)\n";

/// Zeichnet und legt das Bild ab, wenn `EDITOR_BILDER` ein Ordner ist.
fn draw_at(state: &mut State, name: &str, scale: Scale, (width, height): (i32, i32)) {
    state.scale = scale;
    let mut image = Surface::scaled(width, height, scale, 0).unwrap();
    let mut cache = TextCache::new();
    view::draw(state, &mut image, &mut cache);
    let start = std::time::Instant::now();
    (0..4).for_each(|_| view::draw(state, &mut image, &mut cache));
    let long = start.elapsed().as_micros() / 4;
    if let Ok(folder) = std::env::var("EDITOR_BILDER") {
        let size = image.bounds();
        let mut out = format!("P6\n{} {}\n255\n", size.width(), size.height()).into_bytes();
        (0..size.height()).for_each(|y| out.extend(image.read(y).iter().flat_map(|&pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])));
        std::fs::write(format!("{folder}/{name}.ppm"), out).unwrap();
        println!("{name}: {long} µs je Bild");
    }
}
fn draw(state: &mut State, name: &str) {
    draw_at(state, name, Scale::ONE, (WIDTH, HEIGHT));
}
fn click(state: &mut State, act: Act) {
    draw(state, "klick");
    let area = state.area_of(act).unwrap_or_else(|| panic!("{act:?} ist nicht zu sehen"));
    let (x, y) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    state.tick += 1000;
    assert_eq!(state.at(x, y), Some(act));
    state.press(x, y, false);
    state.release(x, y);
}
/// Wählt einen Eintrag im offenen Menü.
fn choose(state: &mut State, text: &str) {
    let at = state.menu.as_ref().and_then(|menu| menu.items.iter().position(|item| item.text == text)).unwrap_or_else(|| panic!("„{text}“ steht nicht im Menü"));
    click(state, Act::Item(at));
}
fn typed(state: &mut State, text: &str) {
    text.chars().for_each(|c| state.letter(c));
}
fn whole(state: &State) -> String {
    let rope = state.tab().doc.rope();
    rope.slice(0..rope.len())
}
fn full() -> State {
    let mut state = State::new();
    state.size = (WIDTH, HEIGHT);
    for (path, text) in [("C:\\Notizen.txt", "Milch\nBrot\n"), ("C:\\Gartenplan.md", PLAN), ("C:\\geraete.txt", DEVICES), ("C:\\drucker.ini", "; Drucker\n[Flur]\nadresse=192.0.2.10\nfarbe=ja\n")] {
        state.opened(path, text.as_bytes(), 1);
    }
    state.act(Act::New);
    typed(&mut state, "Neu");
    state
}
/// Die Schatten gelten für alles, darum laufen die Bilder nacheinander.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn pictures() {
    let _turn = TURN.lock().unwrap_or_else(|lock| lock.into_inner());
    for (shade, tail) in [(0, ""), (150, "-dunkel")] {
        set_shade(shade);
        let mut state = full();
        assert_eq!(state.tabs.len(), 5);
        click(&mut state, Act::Tab(2));
        state.act(Act::Replace);
        typed(&mut state, "seit {Zahl:4}-{Zahl:2}-{Zahl:2}");
        state.focus = Focus::With;
        typed(&mut state, "seit {3}.{2}.{1}");
        state.focus = Focus::Find;
        click(&mut state, Act::Toggle(4));
        draw(&mut state, &format!("suche{tail}"));
        assert_eq!(state.find.matches.len(), 6);
        draw_at(&mut state, &format!("suche-150{tail}"), Scale::new(150), (WIDTH * 3 / 2, HEIGHT * 3 / 2));
        click(&mut state, Act::Menu(Which::Blocks));
        draw(&mut state, &format!("bausteine{tail}"));
        state.menu = None;
        state.act(Act::Hide);
        click(&mut state, Act::Tab(1));
        draw(&mut state, &format!("markdown{tail}"));
        state.wheel(-1200, 100, 300, false, false);
        draw(&mut state, &format!("markdown-unten{tail}"));
        click(&mut state, Act::Tab(3));
        click(&mut state, Act::Menu(Which::File));
        draw(&mut state, &format!("menue{tail}"));
        state.menu = None;
        click(&mut state, Act::CloseTab(4));
        draw(&mut state, &format!("frage{tail}"));
        click(&mut state, Act::Answer(2));
        state.unsaved("C:\\Ablage\\Ein sehr langer Ordnername ohne Ende\\drucker.ini", 5);
        click(&mut state, Act::More);
        draw(&mut state, &format!("fehler{tail}"));
        draw_at(&mut state, "winzig", Scale::ONE, (300, 200));
    }
    set_shade(0);
}

#[test]
fn replacing() {
    let mut state = full();
    click(&mut state, Act::Tab(2));
    state.key(0x48, true, false, false);
    typed(&mut state, "seit {Zahl:4}-{Zahl:2}-{Zahl:2}");
    state.key(9, false, false, false);
    typed(&mut state, "seit {3}.{2}.{1}");
    click(&mut state, Act::Toggle(4));
    click(&mut state, Act::Every);
    let text = whole(&state);
    assert!(text.contains("seit 18.03.2024") && text.contains("seit 2023-12-24") && text.contains("seit 15.08.2026"), "{text}");
    // Ein Schritt zurück macht alle rückgängig.
    state.focus = Focus::Text;
    state.key(0x5a, true, false, false);
    assert_eq!(whole(&state), DEVICES);
    // Einzeln: erst hin, dann ersetzen und gleich weiter
    state.act(Act::Next(false));
    assert_eq!(state.tab().doc.selected(), "seit 2024-03-18");
    state.act(Act::One);
    assert_eq!(state.tab().doc.selected(), "seit 2025-11-02");
    // Umschalten übersetzt beide Felder und wieder zurück.
    let before = (state.find.find.text.clone(), state.find.with.text.clone());
    state.act(Act::Way(true));
    assert!(state.find.regex && state.find.find.text.contains("[0-9]"), "{}", state.find.find.text);
    draw(&mut state, "regex");
    assert_eq!(state.find.matches.len(), 5);
    state.act(Act::Way(false));
    assert_eq!((state.find.find.text.clone(), state.find.with.text.clone()), before);
    // Das Menü einer Marke ändert nur diese.
    click(&mut state, Act::Chip(Focus::Find, 0));
    choose(&mut state, "2 Stellen");
    assert!(state.find.find.text.starts_with("seit {Zahl:2}-"), "{}", state.find.find.text);
    assert!(state.key(27, false, false, false) && !state.find.open);
}

#[test]
fn typing() {
    let mut state = State::new();
    state.size = (WIDTH, HEIGHT);
    typed(&mut state, "Hallo Welt");
    state.key(13, false, false, false);
    typed(&mut state, "zwei");
    state.key(38, false, false, false);
    assert_eq!(state.tab().doc.selection.caret, 4);
    state.key(35, false, true, false);
    assert_eq!(state.tab().doc.selected(), "o Welt");
    state.key(8, false, false, false);
    assert_eq!(whole(&state), "Hall\r\nzwei");
    state.key(36, true, false, false);
    state.key(37, true, false, false);
    state.key(0x41, true, false, false);
    state.key(0x58, true, false, false);
    assert!(state.jobs.contains(&Job::Copy("Hall\r\nzwei".into())) && whole(&state).is_empty());
    state.key(0x5a, true, false, false);
    assert_eq!(whole(&state), "Hall\r\nzwei");
    // Lange Zeilen brechen um, und hoch und runter geht es in Zeilen am Bildschirm.
    state.key(0x41, true, false, false);
    state.insert(&"wort ".repeat(60));
    state.key(36, true, false, false);
    state.key(40, false, false, false);
    let caret = state.tab().doc.selection.caret;
    assert!(caret > 40 && caret < 120 && caret % 5 == 0, "{caret}");
    draw(&mut state, "umbruch");
    state.act(Act::Wrap);
    state.key(35, true, false, false);
    assert!(state.tab().side > 0);
    draw(&mut state, "breit");
}

#[test]
fn mouse() {
    let mut state = full();
    click(&mut state, Act::Tab(2));
    draw(&mut state, "maus");
    let real = crate::sheet::places(&state);
    let at = |line: i32, column: i32| (real.real.left + column * real.cell + 2, real.real.top + line * real.line + 5);
    // Doppelt ist ein Wort, dreimal die Zeile.
    let (x, y) = at(2, 2);
    for want in ["", "Drucker", "Drucker Flur     192.0.2.10   seit 2024-03-18\r\n"] {
        state.press(x, y, false);
        state.release(x, y);
        assert_eq!(state.tab().doc.selected(), want);
    }
    state.tick += 1000;
    let (from, to) = (at(2, 0), at(3, 7));
    state.press(from.0, from.1, false);
    state.hover(to.0, to.1);
    state.release(to.0, to.1);
    assert!(state.tab().doc.selected().ends_with("\nDrucker"));
    state.context(to.0, to.1 + 200);
    assert!(state.menu.is_some() && state.tab().doc.selection.is_empty());
    choose(&mut state, "Alles markieren");
    assert_eq!(state.tab().doc.selected(), whole(&state));
    // Tabs lassen sich verschieben.
    draw(&mut state, "maus");
    let (first, last) = (state.area_of(Act::Tab(0)).unwrap(), state.area_of(Act::Tab(3)).unwrap());
    state.press(first.left + 20, 20, false);
    for x in (first.left + 20..last.left + 20).step_by(10).chain([last.left + 20]) {
        state.hover(x, 20);
        draw(&mut state, "maus");
    }
    state.release(last.left + 20, 20);
    assert_eq!(state.tabs[3].name, "Notizen.txt");
    assert!(state.shift.held().is_none() && state.pulled.is_none());
    // Aus dem Fenster gezogen, geht genau dieser Tab mit seinem Text und seiner Schreibstelle in ein neues.
    let later = state.tick + 3000;
    state.set_time(later);
    state.turn(1);
    draw(&mut state, "maus");
    let from = state.area_of(Act::Tab(1)).unwrap();
    let (name, text, count) = (state.tab().name.clone(), whole(&state), state.tabs.len());
    state.press(from.left + 20, 20, false);
    state.hover(from.left + 60, 200);
    assert_eq!(state.loose(), Some(name.as_str()));
    draw(&mut state, "maus-draussen");
    assert!(state.area_of(Act::Tab(1)).is_none());
    let mut cache = TextCache::new();
    let (pixels, size, _) = crate::view::loose(&state, &name, Scale::ONE, &mut cache).unwrap();
    // Am Rand ist nichts, in der Mitte deckt die Karte, und kein Punkt ist heller als seine Deckkraft.
    assert!(pixels[0] == 0 && pixels[(size.0 * size.1 / 2 + size.0 / 2) as usize] >> 24 == 255);
    assert!(pixels.iter().all(|pixel| [0, 8, 16].iter().all(|shift| pixel >> shift & 255 <= (pixel >> 24) + 1)));
    // Zurück in der Leiste bleibt er hier.
    state.hover(from.left + 20, 20);
    assert!(state.loose().is_none());
    state.release(from.left + 20, 20);
    assert!(state.pulled.is_none() && state.tabs.len() == count);
    state.set_time(later);
    let later = state.tick + 3000;
    state.set_time(later);
    assert!(!state.shift.runs());
    draw(&mut state, "maus");
    state.press(from.left + 20, 20, false);
    state.hover(from.left + 60, 200);
    state.release(from.left + 60, 200);
    let tab = state.pulled.take().unwrap();
    assert!(state.tabs.len() == count - 1 && state.tabs.iter().all(|other| other.id != tab.id));
    let mut other = state.beside(tab);
    assert_eq!((other.tabs.len(), &other.tab().name, whole(&other), other.zoom), (1, &name, text, state.zoom));
    draw(&mut other, "maus-neu");
    // Geht es zu, kommt nur zurück, was noch nirgends gespeichert ist.
    other.key(0x4e, true, false, false);
    other.letter('x');
    let unsaved = other.unsaved_tabs();
    assert!(unsaved.iter().any(|tab| tab.path.is_none()));
    let many = unsaved.len();
    state.adopt(unsaved);
    assert!(state.tabs.len() == count - 1 + many);
    let mut ids: Vec<u32> = state.tabs.iter().map(|tab| tab.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), state.tabs.len());
    draw(&mut state, "maus-zurueck");
}

#[test]
fn saving() {
    let mut state = full();
    state.jobs.clear();
    // Ohne Pfad fragt es nach einem und schließt erst, wenn gespeichert ist.
    state.key(0x57, true, false, false);
    assert!(state.question.is_some());
    state.key(13, false, false, false);
    let Some(Job::Save { id, path: None, name, bytes }) = state.jobs.pop() else { panic!() };
    assert_eq!((name.as_str(), bytes.as_slice()), ("Unbenannt.txt", &b"Neu"[..]));
    assert_eq!(state.tabs.len(), 5);
    state.saved(id, "C:\\neu.txt", 7);
    assert!(state.tabs.len() == 4 && state.recent[0] == "C:\\neu.txt");
    // Was der Zeichensatz nicht kennt, geht nicht still verloren.
    state.turn(2);
    let ansi = schreibwerk::encode::ENCODINGS.iter().position(|one| one.kind == schreibwerk::encode::Charset::Ansi).unwrap();
    state.act(Act::Charset(ansi));
    state.key(36, true, false, false);
    typed(&mut state, "猫");
    state.key(0x53, true, false, false);
    assert!(state.question.is_some() && !state.jobs.iter().any(|job| matches!(job, Job::Save { .. })));
    state.key(13, false, false, false);
    assert!(state.jobs.iter().any(|job| matches!(job, Job::Save { path: Some(path), bytes, .. } if path == "C:\\geraete.txt" && bytes.starts_with("猫Geräte im Haus\r\n".as_bytes()))));
    // Von außen geändert: Ohne eigene Änderungen wird neu gelesen, sonst gefragt.
    state.jobs.clear();
    let (own, other) = (state.tab().id, state.tabs[0].id);
    state.seen(other, Some(9));
    assert_eq!(state.jobs, [Job::Load(other, "C:\\Notizen.txt".into())]);
    state.seen(own, Some(9));
    assert!(state.question.is_some());
    state.key(27, false, false, false);
    assert!(state.question.is_none());
}

#[test]
fn keeping() {
    let mut state = full();
    state.find.own.push(("a\tb".into(), "c\\d".into()));
    state.turn(2);
    state.key(35, true, false, false);
    typed(&mut state, "mehr");
    let (list, texts) = state.keep();
    assert_eq!(texts.len(), 2);
    assert!(state.keep().1.is_empty());
    let mut other = State::new();
    other.restore(&list, |id| texts.iter().find(|text| text.0 == id).map(|text| text.1.clone()));
    let names = |state: &State| state.tabs.iter().map(|tab| tab.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&other), names(&state));
    assert_eq!((other.active, whole(&other)), (2, whole(&state)));
    assert_eq!(other.tab().doc.selection.caret, state.tab().doc.selection.caret);
    assert!(other.tab().doc.is_changed() && other.find.own == state.find.own && other.recent == state.recent);
    assert_eq!(other.tab().doc.bytes().unwrap(), state.tab().doc.bytes().unwrap());
    // Unveränderte kommen aus ihrer Datei.
    let loads = other.jobs.iter().filter(|job| matches!(job, Job::Load(..))).count();
    assert_eq!(loads, 3);
    other.missing(other.tabs[0].id);
    assert_eq!(other.tabs.len(), 4);
    assert_eq!(names(&other)[other.active], "geraete.txt".to_string());
    // Kaputtes stört nicht.
    let mut broken = State::new();
    broken.restore("tab\t1\nansicht\tx\n\u{0}\n", |_| None);
    assert_eq!(broken.tabs.len(), 1);
}

#[test]
fn preview() {
    let mut state = full();
    click(&mut state, Act::Tab(1));
    draw(&mut state, "vorschau");
    let line = PLAN.lines().position(|line| line.contains("Tomaten")).unwrap();
    click(&mut state, Act::Check(line));
    assert!(whole(&state).contains("- [x] Tomaten"));
    click(&mut state, Act::Check(line));
    assert_eq!(whole(&state), PLAN);
    state.key(35, true, false, false);
    draw(&mut state, "vorschau");
    click(&mut state, Act::Link(0));
    assert!(state.jobs.contains(&Job::Link("https://example.org/kalender".into())));
    click(&mut state, Act::Preview);
    assert!(!state.preview);
}

/// Wahllos klicken und tippen: Nichts davon darf abstürzen.
#[test]
fn storm() {
    let mut state = full();
    let mut seed = 7u64;
    let mut random = |most: i32| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) % most as u64) as i32
    };
    let mut image = Surface::new(WIDTH, HEIGHT, 0).unwrap();
    let mut cache = TextCache::new();
    for round in 0..6000 {
        let (x, y) = (random(WIDTH), random(HEIGHT));
        match random(12) {
            0..=3 => {
                state.press(x, y, random(4) == 0);
                if random(3) == 0 {
                    state.hover(random(WIDTH), random(HEIGHT));
                }
                state.release(x, y);
            }
            4 => _ = state.hover(x, y),
            5 => state.wheel(random(960) - 480, x, y, random(8) == 0, random(4) == 0),
            6 => state.context(x, y),
            7 | 8 => typed(&mut state, ["a", "{Zahl}", "ü ", "**x**", "{", "1", "- [ ] ", "|a|b|"][random(8) as usize]),
            9 => state.insert("eins\n\tzwei\n"),
            _ => {
                let keys = [8, 9, 13, 27, 33, 34, 35, 36, 37, 38, 39, 40, 46, 0x46, 0x48, 0x5a, 0x59, 0x57, 0x4e, 0x72, 0x47, 0x74];
                _ = state.key(keys[random(keys.len() as i32) as usize], random(3) == 0, random(3) == 0, random(12) == 0);
            }
        }
        state.jobs.clear();
        state.set_time(state.tick + random(700) as u64);
        if round % 4 == 0 {
            view::draw(&mut state, &mut image, &mut cache);
        }
        if round % 500 == 0 {
            let (list, texts) = state.keep();
            State::new().restore(&list, |id| texts.iter().find(|text| text.0 == id).map(|text| text.1.clone()));
        }
    }
}

/// Auch mit sehr viel Text bleibt Tippen schnell.
#[test]
fn large() {
    let mut state = State::new();
    state.size = (WIDTH, HEIGHT);
    let text = (0..200_000).map(|at| format!("Zeile {at} mit etwas Text darin\n")).collect::<String>();
    state.opened("C:\\gross.txt", text.as_bytes(), 1);
    let start = std::time::Instant::now();
    state.key(35, true, false, false);
    for _ in 0..20 {
        typed(&mut state, "x");
        draw(&mut state, "gross");
    }
    println!("20 Tasten in 7 MB: {:?}", start.elapsed());
    assert!(start.elapsed().as_secs() < 20);
}
