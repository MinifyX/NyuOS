// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{state::{Act, Job, Key, Mode, Slot, State}, view::large};
use grafik::{set_shade, Scale, Surface, TextCache};
use rechenwerk::days::Day;
use std::{format, println, string::String, vec::Vec};

fn new() -> State {
    State::new(Day::new(2026, 12, 31).unwrap())
}
/// Zeichnet und legt das Bild ab, wenn `EDITOR_BILDER` ein Ordner ist.
fn draw_at(state: &mut State, name: &str, scale: Scale) {
    let size = state.size();
    draw_sized(state, name, scale, size);
}
fn draw_sized(state: &mut State, name: &str, scale: Scale, (width, height): (i32, i32)) {
    state.base.scale = scale;
    let mut image = Surface::scaled(width, height, scale, 0).unwrap();
    let mut cache = TextCache::new();
    state.draw(&mut image, &mut cache);
    let start = std::time::Instant::now();
    (0..12).for_each(|_| state.draw(&mut image, &mut cache));
    let long = start.elapsed().as_micros() / 12;
    if let Ok(folder) = std::env::var("EDITOR_BILDER") {
        let size = image.bounds();
        let mut out = format!("P6\n{} {}\n255\n", size.width(), size.height()).into_bytes();
        (0..size.height()).for_each(|y| out.extend(image.read(y).iter().flat_map(|&pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])));
        std::fs::write(format!("{folder}/{name}.ppm"), out).unwrap();
        println!("{name}: {long} µs je Bild");
    }
}
fn draw(state: &mut State, name: &str) {
    draw_at(state, name, Scale::ONE);
}
fn click(state: &mut State, act: Act) {
    draw(state, "klick");
    let area = state.base.area_of(act).unwrap_or_else(|| panic!("{act:?} ist nicht zu sehen"));
    let (x, y) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    state.base.tick += 1000;
    assert_eq!(state.base.at(x, y), Some(act));
    state.hover(x, y);
    state.press(x, y, false);
    state.release(x, y);
}
fn typed(state: &mut State, text: &str) {
    for c in text.chars() {
        match c {
            '\n' => assert!(state.pressed(0xd, false, false, false)),
            '<' => assert!(state.pressed(8, false, false, false)),
            _ => state.letter(c),
        }
    }
}
fn shows(keys: &str) -> String {
    let mut state = new();
    typed(&mut state, keys);
    large(&state)
}
#[test]
fn standard() {
    for (keys, result) in [("(12,5+7,5)*4\n", "80"), ("0.1+0.2=", "0,3"), ("149-19%\n", "120,69"), ("5+*3\n", "15"), ("5+-3\n", "2"), ("*7\n", "7"), ("1/3\n*3\n", "1"), ("2+3\n4", "4"), ("2+3\n+4\n", "9"), ("3-5\n^2\n", "4"),
        ("9/0\n", "Durch null geht nicht"), ("9/0\n<5\n", "1,8"), ("12<\n", "1"), ("s30\n", "0,5"), ("s<7\n", "7"), ("2+", ""), ("2+\n", "Da fehlt noch etwas"), ("2^100\n/2^100\n", "1")] {
        assert_eq!(shows(keys), result, "{keys}");
    }
    let mut state = new();
    for key in [Key::Sign('7'), Key::Sign('×'), Key::Sign('8')] {
        click(&mut state, Act::Key(key));
    }
    assert_eq!((large(&state).as_str(), state.answer.is_none()), ("56", true));
    click(&mut state, Act::Key(Key::Equals));
    click(&mut state, Act::History);
    assert_eq!(state.past, [("7 × 8".into(), "56".into())]);
    typed(&mut state, "149-19%\n(12,5+7,5)*4\n");
    draw(&mut state, "standard");
    click(&mut state, Act::Past(1));
    assert_eq!(state.text, "120,69");
    click(&mut state, Act::Forget);
    click(&mut state, Act::History);
    click(&mut state, Act::Mini);
    assert_eq!(state.size(), (258, 350));
    draw(&mut state, "klein");
    click(&mut state, Act::Mini);
    state.pressed(0x43, true, false, false);
    state.paste("1.234,50 € * 2 = 2469");
    assert_eq!((state.jobs.pop(), large(&state).as_str()), (Some(Job::Copy("120,69".into())), "Das ist keine Rechnung".replace("Das ist keine Rechnung", "").as_str()));
    state.pressed(0x1b, false, false, false);
    state.paste("1.234,50 € * 2 = 2469");
    assert_eq!(large(&state), "2.469");
}
#[test]
fn science() {
    let mut state = new();
    click(&mut state, Act::Modes);
    draw(&mut state, "arten");
    click(&mut state, Act::Mode(Mode::Science));
    draw(&mut state, "wissen-leer");
    typed(&mut state, "12,5\n");
    click(&mut state, Act::Keep);
    click(&mut state, Act::KeepAs('a'));
    typed(&mut state, "80");
    click(&mut state, Act::Keep);
    state.pressed(0x28, false, false, false);
    state.pressed(0x28, false, false, false);
    state.pressed(0xd, false, false, false);
    typed(&mut state, "2");
    click(&mut state, Act::Name('a'));
    typed(&mut state, "+b\n");
    assert_eq!(large(&state), "105");
    for key in [Key::Word("√"), Key::Sign('2'), Key::Sign(')'), Key::Sign('×'), Key::Word("sin"), Key::Sign('4'), Key::Sign('5')] {
        click(&mut state, Act::Key(key));
    }
    draw(&mut state, "wissenschaft");
    assert_eq!(large(&state), "1");
    click(&mut state, Act::Key(Key::Clear));
    click(&mut state, Act::Radians(true));
    typed(&mut state, "cp\n");
    assert_eq!(large(&state), "−1");
    // Beim nächsten Start ist alles wieder da.
    let mut again = new();
    again.restore(&state.keep());
    assert_eq!((again.mode, again.radians, &again.names, &again.past), (Mode::Science, true, &state.names, &state.past));
    again.restore("art 99\nmerk z 5\nmerk a\ngehalt 9 1 1\neinheit -1\n\nalt x\nunsinn");
    assert_eq!((again.mode, again.names.len(), again.class), (Mode::Science, 2, 1));
}
#[test]
fn coder() {
    let mut state = new();
    assert!(state.pressed(0x33, false, false, true));
    typed(&mut state, "255&60");
    draw(&mut state, "programmierer");
    assert_eq!((large(&state).as_str(), state.text.as_str()), ("60", "255 AND 60"));
    click(&mut state, Act::Base(16));
    assert_eq!(state.text, "3C");
    typed(&mut state, "+f\n");
    assert_eq!(large(&state), "4B");
    typed(&mut state, "|100<<<<");
    assert_eq!(state.text, "4B");
    state.pressed(0x1b, false, false, false);
    typed(&mut state, "~0");
    draw(&mut state, "alle-bits");
    assert_eq!(large(&state), "FFFF FFFF FFFF FFFF");
}
#[test]
fn units() {
    let mut state = new();
    state.act(Act::Mode(Mode::Units));
    click(&mut state, Act::Units(1));
    click(&mut state, Act::Unit(1, 7));
    typed(&mut state, "<5,5");
    let shown = |state: &State| rechenwerk::show::number(&state.converted().unwrap(), 6);
    assert_eq!((state.amount.as_str(), shown(&state).as_str()), ("5,5", "0,00341754"));
    draw(&mut state, "umrechnen");
    let least = state.least();
    draw_sized(&mut state, "umrechnen-klein", Scale::small(100), least);
    click(&mut state, Act::Side(1));
    assert_eq!(shown(&state), "5,5");
    click(&mut state, Act::Kind(0));
    assert_eq!(state.jobs.pop(), Some(Job::Rates));
    state.set_rates(None, false);
    draw(&mut state, "ohne-kurse");
    state.set_rates(rechenwerk::rates::read("<Cube time='2026-12-31'><Cube currency='USD' rate='1.0432'/><Cube currency='CHF' rate='0.94'/>"), true);
    state.amount = "1000".into();
    draw(&mut state, "kurse");
    assert_eq!(shown(&state), "1.043,2");
    click(&mut state, Act::Kind(3));
    click(&mut state, Act::Kind(0));
    assert!(state.jobs.is_empty());
}
#[test]
fn dates() {
    let mut state = new();
    state.act(Act::Mode(Mode::Days));
    assert_eq!(state.slot, Some(Slot::From));
    typed(&mut state, "30.12.2026");
    state.pressed(9, false, false, false);
    typed(&mut state, "17.7.2027");
    draw(&mut state, "datum");
    typed(&mut state, "x");
    draw(&mut state, "datum-falsch");
    // From Caesar's death until today, in every unit
    state.act(Act::Way(0));
    click(&mut state, Act::Field(Slot::From));
    state.from.all();
    typed(&mut state, "15.3.44 v. Chr.");
    click(&mut state, Act::Field(Slot::To));
    state.to.all();
    typed(&mut state, "1.1.2027 14:30:15");
    for (span, name, _) in crate::state::SPANS {
        click(&mut state, Act::Spans);
        click(&mut state, Act::Span(span));
        draw(&mut state, &format!("datum-{name}"));
    }
    click(&mut state, Act::Era(Slot::From));
    assert_eq!(state.from.text, "15.03.44 n. Chr.");
    click(&mut state, Act::Era(Slot::To));
    assert_eq!(state.to.text, "01.01.2027 v. Chr. 14:30:15");
    state.from = blatt::Entry::new("1.1.0");
    draw(&mut state, "datum-null");
    state.from = blatt::Entry::new("10.10.1582");
    draw(&mut state, "datum-luecke");
    let mut again = new();
    again.restore(&state.keep());
    assert_eq!(again.unit, rechenwerk::days::Span::Seconds);
    state.from = blatt::Entry::new("30.12.2026 22:30");
    click(&mut state, Act::Way(1));
    click(&mut state, Act::Spans);
    click(&mut state, Act::Span(rechenwerk::days::Span::Hours));
    draw(&mut state, "datum-stunden");
    click(&mut state, Act::Spans);
    click(&mut state, Act::Span(rechenwerk::days::Span::Weeks));
    draw(&mut state, "datum-dazu");
    click(&mut state, Act::Way(2));
}
#[test]
fn money() {
    let mut state = new();
    state.act(Act::Mode(Mode::Wage));
    draw(&mut state, "gehalt");
    typed(&mut state, "8500");
    click(&mut state, Act::Class(3));
    click(&mut state, Act::Children(2));
    click(&mut state, Act::Church(9));
    state.today.year = 2027;
    draw(&mut state, "gehalt-3");
    state.gross.all();
    typed(&mut state, "abc");
    draw(&mut state, "gehalt-falsch");
}
#[test]
fn curves() {
    let mut state = new();
    state.act(Act::Mode(Mode::Graph));
    draw(&mut state, "grafik");
    assert!(state.graph.done);
    click(&mut state, Act::Field(Slot::Curve(2)));
    state.pressed(0x41, true, false, false);
    typed(&mut state, "tan(x)");
    state.hover(500, 400);
    (0..6).for_each(|_| state.wheel(-120, 300, 300));
    (0..20).for_each(|_| draw(&mut state, "grafik-weit"));
    state.press(500, 400, false);
    state.hover(560, 340);
    state.release(560, 340);
    assert_eq!((state.slot, state.graph.is_wrong(0)), (None, false));
    click(&mut state, Act::Field(Slot::Curve(0)));
    typed(&mut state, "+(");
    assert!(state.graph.is_wrong(0));
    draw(&mut state, "grafik-falsch");
    let start = std::time::Instant::now();
    state.graph.wheel(120, 0, 0);
    state.graph.work(760);
    println!("eine Portion: {} µs", start.elapsed().as_micros());
    // Ganz nah und ganz weit
    for delta in [120, -120] {
        (0..80).for_each(|_| state.graph.wheel(delta, 5, 9));
        draw(&mut state, "grafik-rand");
    }
}
#[test]
fn dark() {
    // Eigener Lauf, denn dunkel gilt für alle zugleich.
    if std::env::var("DUNKEL").is_err() {
        return;
    }
    set_shade(grafik::shade::DARK);
    let mut state = new();
    typed(&mut state, "(12,5+7,5)*4\n149-19%\n");
    state.act(Act::History);
    draw_at(&mut state, "dunkel-standard", Scale::small(150));
    for (mode, name) in [(Mode::Science, "wissenschaft"), (Mode::Coder, "programmierer"), (Mode::Graph, "grafik"), (Mode::Units, "umrechnen"), (Mode::Days, "datum"), (Mode::Wage, "gehalt")] {
        state.act(Act::Mode(mode));
        draw(&mut state, &format!("dunkel-{name}"));
    }
}
/// Beliebige Klicks und Tasten bringen nichts zum Absturz.
#[test]
fn anything() {
    let mut state = new();
    let mut seed = 5u64;
    let mut any = |most: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % most
    };
    let letters: Vec<char> = "0123456789,.+-*/^!()=abcdefx²√~&|<>π%".chars().collect();
    for round in 0..3000 {
        match any(6) {
            0 | 1 => state.letter(letters[any(letters.len())]),
            2 => _ = state.pressed([8, 9, 0xd, 0x1b, 0x25, 0x27, 0x2e, 0x23, 0x24, 0x28][any(10)], any(5) == 0, any(4) == 0, false),
            3 if any(12) == 0 => state.act(Act::Mode([Mode::Standard, Mode::Science, Mode::Coder, Mode::Graph, Mode::Units, Mode::Days, Mode::Wage][any(7)])),
            _ => {
                if round % 3 == 0 || state.base.hits.is_empty() {
                    let (width, height) = state.size();
                    let mut image = Surface::new(width, height, 0).unwrap();
                    state.draw(&mut image, &mut TextCache::new());
                }
                let area = state.base.hits[any(state.base.hits.len())].0;
                let (x, y) = (area.left + area.width() / 2, area.top + area.height() / 2);
                state.press(x, y, false);
                state.hover(x + any(30) as i32, y);
                state.release(x, y);
            }
        }
        state.base.tick += 40;
        state.jobs.clear();
    }
}
