// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{state::{Act, Job, Page, State}, view};
use grafik::{Surface, TextCache, TURN};
use nt::zone::PLACES;
use uhrwerk::Clock;

/// Dienstag, 29. Dezember 2026, 21:47:08 in Berlin
const WALL: u64 = 155_590 * 86_400 + 21 * 3600 + 47 * 60 + 8;
const NOW: u64 = 10_000_000;
fn state() -> State {
    let home = PLACES.iter().position(|place| place.key == "Europe/Berlin").unwrap();
    let mut state = State::new(NOW, WALL, (WALL - 3600) * 10_000_000, 5000, home);
    assert_eq!(view::date(WALL), (2026, 12, 29));
    let mut clock = Clock::NEW;
    clock.start("Nudeln", 600_000, NOW - 198_000);
    clock.start("Wäsche", 5_400_000, NOW - 3_110_000);
    clock.start("Tee", 240_000, NOW - 105_000);
    for order in ["wecker\t0\t420\t31\t\tArbeit", "wecker\t0\t570\t96\t\tAusschlafen", "wecker\t0\t855\t0\t\tPaket"] {
        clock.obey(order, NOW, WALL).unwrap();
    }
    let id = clock.alarms[2].id;
    clock.obey(&format!("aus\t{id}"), NOW, WALL).unwrap();
    clock.watch.since = Some(NOW - 141_480);
    clock.watch.laps = vec![51_510, 48_900];
    state.load(clock);
    state
}
fn click(state: &mut State, act: Act) {
    let area = state.area_of(act).unwrap_or_else(|| panic!("{act:?} ist nicht zu sehen"));
    let (scale, left, top) = view::fit(state.size);
    let (x, y) = (scale.to((area.left + area.right) / 2 + left), scale.to((area.top + area.bottom) / 2 + top));
    state.press(x, y);
    state.release(x, y);
}
/// Wartet, bis sich nichts mehr bewegt.
fn draw(state: &mut State, size: (i32, i32), name: &str) {
    let mut image = Surface::new(size.0, size.1, 0).unwrap();
    let mut cache = TextCache::new();
    view::draw(state, &mut image, &mut cache);
    state.tick += 3000;
    let start = std::time::Instant::now();
    for _ in 0..12 {
        state.tick += 400;
        view::draw(state, &mut image, &mut cache);
    }
    let long = start.elapsed().as_micros() / 12;
    if let Ok(folder) = std::env::var("UHR_BILDER") {
        let mut out = format!("P6\n{} {}\n255\n", size.0, size.1).into_bytes();
        (0..size.1).for_each(|y| out.extend(image.read(y).iter().flat_map(|&pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])));
        std::fs::write(format!("{folder}/{name}.ppm"), out).unwrap();
        println!("{name}: {long} µs je Bild");
    }
}
const FULL: (i32, i32) = (1240, 860);

#[test]
fn pages() {
    let mut state = state();
    draw(&mut state, FULL, "timer");
    assert!(state.page == Page::Timer && state.main().unwrap().name == "Tee");
    let pasta = state.clock.timers[0].id;
    click(&mut state, Act::Pick(pasta));
    draw(&mut state, FULL, "timer");
    assert!(state.main().unwrap().name == "Nudeln" && state.others().len() == 2);
    click(&mut state, Act::Toggle);
    assert!(!state.main().unwrap().is_running());
    click(&mut state, Act::Toggle);
    click(&mut state, Act::New);
    draw(&mut state, FULL, "neu");
    assert!(state.page == Page::New);
    // Über einem Rad stellen auch Ziffern und Pfeile.
    state.focus = Some(Act::Wheel(1));
    "07".chars().for_each(|c| state.letter(c));
    state.key(0x28, false, false);
    state.focus = Some(Act::Wheel(2));
    "59".chars().for_each(|c| state.letter(c));
    state.key(0x28, false, false);
    assert!([0, 1, 2].map(|at| state.wheel_value(at)) == [0, 8, 0]);
    click(&mut state, Act::Preset(1));
    click(&mut state, Act::Go);
    assert!(state.page == Page::Timer && state.main().unwrap().name == "Tee" && state.main().unwrap().total == 240_000);
    assert!(state.jobs.contains(&Job::Order("start\t240000\tTee".into())), "{:?}", state.jobs);
    draw(&mut state, FULL, "timer-neu");
    for (page, name) in [(Page::Alarm, "wecker"), (Page::Watch, "stopp"), (Page::World, "welt")] {
        click(&mut state, Act::Tab(page));
        draw(&mut state, FULL, name);
        assert!(state.page == page);
    }
    // Auch klein, breit und hoch muss alles zu treffen sein.
    for size in [(700, 486), (1900, 860), (900, 1300), (2480, 1720), (60, 40), (1, 1)] {
        draw(&mut state, size, &format!("welt-{}", size.0));
        assert!(state.area_of(Act::Tab(Page::Timer)).is_some());
    }
}
#[test]
fn alarms() {
    let mut state = state();
    draw(&mut state, FULL, "timer-weg");
    click(&mut state, Act::Tab(Page::Alarm));
    draw(&mut state, FULL, "wecker");
    assert!(state.chosen().unwrap().minute == 420 && state.hour == 7000);
    click(&mut state, Act::Later);
    assert!(state.chosen().unwrap().minute == 435);
    // Ziffern über der Stunde springen weiter zur Minute.
    state.hot = Some(Act::Hour);
    "0545".chars().for_each(|c| state.letter(c));
    assert!(state.chosen().unwrap().minute == 345, "{:?}", state.chosen());
    click(&mut state, Act::Day(6));
    assert!(state.chosen().unwrap().days == 31 | 64);
    click(&mut state, Act::AlarmName);
    state.key(8, false, false);
    state.letter('ä');
    assert!(state.chosen().unwrap().name == "Arbeiä");
    draw(&mut state, FULL, "wecker-frueh");
    click(&mut state, Act::Tone);
    draw(&mut state, FULL, "toene");
    click(&mut state, Act::Take(3));
    assert!(state.chosen().unwrap().sound == "Notification.Looping.Alarm4" && state.playing == Some(3));
    click(&mut state, Act::ShutTones);
    assert!(state.jobs.last() == Some(&Job::Play(String::new())));
    draw(&mut state, FULL, "wecker-neu");
    for _ in 0..3 {
        click(&mut state, Act::Remove);
        draw(&mut state, FULL, "wecker-leer");
    }
    assert!(state.clock.alarms.is_empty() && state.chosen().is_none());
    click(&mut state, Act::NewAlarm);
    assert!(state.chosen().unwrap().minute == 480);
}
#[test]
fn finished() {
    let mut state = state();
    draw(&mut state, FULL, "timer-weg");
    state.now += 500_000;
    state.clock.tick(state.now, state.wall);
    assert!(state.finished().len() == 2);
    draw(&mut state, FULL, "fertig-zwei");
    let id = state.finished()[0].id;
    click(&mut state, Act::Done(id));
    draw(&mut state, FULL, "fertig");
    assert!(state.finished().len() == 1 && state.next() == 16);
    click(&mut state, Act::Toggle);
    assert!(state.finished().is_empty() && state.clock.timers.len() == 1);
    click_after(&mut state, Act::Cancel);
    assert!(state.page == Page::New);
}
fn click_after(state: &mut State, act: Act) {
    draw(state, FULL, "danach");
    click(state, act);
}
#[test]
fn places() {
    let mut state = state();
    draw(&mut state, FULL, "timer-weg");
    click(&mut state, Act::Tab(Page::World));
    state.towns = "=Europe/Berlin|Asia/Tokyo\n@DE\tDeutschland\n@JP\tJapan\nKöln\tDE\t0\t\nOsaka\tJP\t1\t\n".into();
    draw(&mut state, FULL, "welt");
    assert!(state.columns().iter().map(|city| city.0.short()).collect::<Vec<_>>() == ["Los Angeles", "New York", "Berlin", "Tokio"]);
    click(&mut state, Act::AddCity);
    "osa".chars().for_each(|c| state.letter(c));
    draw(&mut state, FULL, "welt-suche");
    state.key(0xd, false, false);
    assert!(state.cities.iter().any(|city| city.name == "Osaka, Japan"), "{:?}", state.cities);
    let text = state.write();
    let old = state.cities.clone();
    state.cities.clear();
    state.read(&text);
    assert!(state.cities == old);
    state.key(0x1b, false, false);
    draw(&mut state, FULL, "welt-zu");
    click(&mut state, Act::City(0));
    // Über den Streifen fahren
    state.key(0x27, false, false);
    draw(&mut state, FULL, "welt-karte");
    assert!(state.slide.goal() > 60 && state.card.goal() > 0);
    click(&mut state, Act::Near(0));
    draw(&mut state, FULL, "welt-karte2");
}
#[test]
fn stopwatch_and_settings() {
    let mut state = state();
    draw(&mut state, FULL, "timer-weg");
    click(&mut state, Act::Tab(Page::Watch));
    draw(&mut state, FULL, "stopp");
    click(&mut state, Act::Share);
    draw(&mut state, FULL, "stopp-export");
    click(&mut state, Act::ShareAs(crate::state::Export::Copy));
    let Some(Job::Export(_, bytes, name)) = state.jobs.last() else { panic!() };
    assert!(String::from_utf8_lossy(bytes).contains("0:00:51,51") && name.starts_with("Stoppuhr 20"));
    click(&mut state, Act::Gear);
    draw(&mut state, FULL, "einstellungen");
    click(&mut state, Act::Option(1));
    click(&mut state, Act::Snooze(5));
    click(&mut state, Act::Rainbow(false));
    assert!(!state.clock.options.grows && state.clock.options.snooze == 5 && !state.clock.options.rainbow);
    click(&mut state, Act::Shut);
    state.dark = true;
    draw(&mut state, FULL, "stopp-dunkel");
    click(&mut state, Act::Tab(Page::Timer));
    draw(&mut state, FULL, "timer-dunkel");
    // Mit der Tastatur kommt man überall hin.
    for _ in 0..40 {
        state.key(9, false, false);
        assert!(state.focus.is_some());
    }
}
#[test]
fn angles() {
    for (x, y, wanted) in [(0, -100, 0), (100, 0, TURN / 4), (0, 100, TURN / 2), (-100, 0, TURN * 3 / 4), (100, -100, TURN / 8)] {
        assert!((crate::paint::angle(x, y) - wanted).abs() < 200, "{x} {y}");
    }
}
