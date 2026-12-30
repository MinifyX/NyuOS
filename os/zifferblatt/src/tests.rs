// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{book::{Picture, Range, PICTURE}, state::{Act, Export, Job, Page, State}, view};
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
/// Nur ein Bild, damit wieder bekannt ist, was wo liegt
fn draw_once(state: &mut State) {
    state.tick += 3000;
    view::draw(state, &mut Surface::new(FULL.0, FULL.1, 0).unwrap(), &mut TextCache::new());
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
    state.tint = Some(0xd1006f);
    draw(&mut state, FULL, "timer-dunkel-rosa");
    state.dark = false;
    draw(&mut state, FULL, "timer-rosa");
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
#[test]
fn focus() {
    let mut state = state();
    draw(&mut state, FULL, "timer-weg");
    click(&mut state, Act::Tab(Page::Focus));
    draw(&mut state, FULL, "fokus-leer");
    for name in ["Logo fertig machen", "Mail an Jana", "Rechnung schreiben"] {
        click(&mut state, Act::NewTask);
        name.chars().for_each(|c| state.letter(c));
        state.key(0xd, false, false);
        draw(&mut state, FULL, "fokus-tippen");
    }
    click(&mut state, Act::Task(2));
    // Vier Tage, und heute eine ganze Runde
    let tasks: String = state.clock.focus.tasks.iter().map(|task| format!("A\t{}\t{}\n", u8::from(task.done), task.name)).collect();
    let days: String = [(6u64, 252u64), (5, 186), (3, 156), (2, 84), (1, 216), (0, 98)].iter().map(|(gone, minutes)| format!("D\t{}\t{}\n", WALL / 86_400 - gone, minutes * 60_000)).collect();
    let text = format!("{}F\t25\t4\t5\t15\t3\t1\t0\t1500000\t0\t0\n{tasks}{days}", state.clock.write().lines().filter(|line| !line.starts_with(['F', 'A', 'D'])).map(|line| format!("{line}\n")).collect::<String>());
    state.clock = Clock::read(&text);
    click(&mut state, Act::Work);
    state.now += 599_000;
    draw(&mut state, FULL, "fokus");
    assert!(state.clock.focus.works() && state.clock.focus.task().unwrap().name == "Logo fertig machen" && state.jobs.contains(&Job::Order("fokus\tweiter".into())));
    click(&mut state, Act::Help(2));
    click(&mut state, Act::Skip);
    assert!(state.clock.focus.pause && state.clock.focus.calm);
    draw(&mut state, FULL, "fokus-pause");
    click(&mut state, Act::Gear);
    draw(&mut state, FULL, "fokus-einstellungen");
    click(&mut state, Act::Count(0, true));
    click(&mut state, Act::Count(2, false));
    click(&mut state, Act::Help(0));
    assert!(state.clock.focus.rounds == 5 && state.clock.focus.breaks == [5, 10] && !state.clock.focus.goes_on);
    // Mit Tab kommt man auch zu dem, was darunter und darüber liegt.
    for act in [Act::Option(6), Act::Rainbow(true)] {
        for _ in 0..60 {
            state.key(9, false, act == Act::Rainbow(true));
            draw_once(&mut state);
            if state.focus == Some(act) {
                break;
            }
        }
        assert!(state.focus == Some(act), "{act:?}");
    }
    state.key(0x1b, false, false);
    state.helps = false;
    draw(&mut state, FULL, "fokus-windows");
    assert!(state.area_of(Act::Help(1)).is_none());
}

/// Ein Programm mit einem runden Symbol in dieser Farbe
fn picture(path: &str, color: u32) -> Picture {
    let half = PICTURE / 2;
    let pixels = (0..PICTURE * PICTURE).map(|at| {
        let (x, y) = (at % PICTURE - half, at / PICTURE - half);
        if x * x + y * y > half * half { 0 } else if x * x + y * y < half * half / 6 { 0xffff_ffff } else { 0xff00_0000 | color }
    });
    Picture::new(path.into(), pixels.collect())
}
/// Wer eine Seite wählt, bleibt dort, auch wenn der Kernel seinen Stand schickt, bevor sie zum ersten Mal gezeichnet ist.
#[test]
fn stays() {
    let mut state = state();
    state.clock.obey("zeiten\tan", NOW, WALL).unwrap();
    draw(&mut state, FULL, "bleibt");
    for page in [Page::Times, Page::Alarm, Page::Focus] {
        click(&mut state, Act::Tab(page));
        state.load(state.clock.clone());
        assert!(state.page == page && state.tab.goal() == page.tab() as i32 * 4096, "{page:?} wird zu {:?}", state.page);
        draw(&mut state, FULL, "bleibt");
    }
    // Ebenso mit `/zeiten`, noch vor dem ersten Bild
    let mut fresh = self::state();
    fresh.act(Act::Tab(Page::Times));
    fresh.load(fresh.clock.clone());
    assert!(fresh.page == Page::Times);
}
#[test]
fn times() {
    use uhrwerk::times::Day;
    let mut state = state();
    draw(&mut state, FULL, "timer-weg");
    click(&mut state, Act::Tab(Page::Times));
    draw(&mut state, FULL, "zeiten-aus");
    click(&mut state, Act::Counting(true));
    assert!(state.clock.times.on && state.jobs.contains(&Job::Order("zeiten\tan".into())));
    draw(&mut state, FULL, "zeiten-leer");

    // Der Tag aus dem Entwurf
    let programs = [("Visual Studio Code", "Code.exe", 0x2489ca, 25_920), ("Firefox", "firefox.exe", 0xff7139, 29_160), ("Notepad++", "notepad++.exe", 0x7bb543, 30_240), ("Blender", "blender.exe", 0xea7600, 3960), ("Spotify", "Spotify.exe", 0x1db954, 23_400)];
    let mut lines: Vec<String> = programs.iter().map(|(name, file, _, open)| format!("P\t{open}\tC:\\{file}\t{name}")).collect();
    for (program, from, to) in [(0, 540, 617), (1, 619, 658), (2, 660, 675), (0, 678, 754), (0, 792, 912), (3, 914, 937), (1, 939, 1011), (2, 1013, 1024), (4, 1026, 1031)] {
        lines.push(format!("B\t{program}\t{}\t{}\t", from * 60, to * 60));
    }
    lines.extend(["T\t0\t9300\tview.rs – NyuOS".into(), "T\t0\t4100\ttimes.rs – NyuOS".into(), "T\t1\t600\tHilfe".into()]);
    let day = Day::read(lines.iter().map(String::as_str));
    let today = WALL / 86_400;
    let read = |state: &mut State| {
        let wanted = state.jobs.iter().rev().find_map(|job| if let Job::Days(first, last) = *job { Some((first, last)) } else { None }).unwrap();
        state.jobs.clear();
        state.give_days((wanted.0..=wanted.1).filter(|day| day % 7 < 5 && *day <= today).map(|at| (at, day.clone())).collect());
        wanted
    };
    assert_eq!(read(&mut state), (today, today));
    assert!(state.jobs.iter().any(|job| matches!(job, Job::Pictures(paths) if paths.len() == 5)));
    state.book.pictures = programs.iter().map(|program| picture(&format!("C:\\{}", program.1), program.2)).collect();
    draw(&mut state, FULL, "zeiten");
    assert_eq!((state.book.lines.len(), state.book.lines[0].program.name.as_str(), uhrwerk::times::hours(state.book.lines[0].front)), (5, "Visual Studio Code", "4:33".into()));

    // Ein neues Projekt gilt auch für das, was schon gezählt ist.
    click(&mut state, Act::Row(0));
    draw_once(&mut state);
    click(&mut state, Act::NewProject);
    "NyuOS".chars().for_each(|c| state.letter(c));
    draw(&mut state, FULL, "zeiten-projekt");
    state.key(0xd, false, false);
    read(&mut state);
    draw_once(&mut state);
    assert!(state.book.menu.is_none() && state.book.lines[0].project == "NyuOS" && state.clock.times.tie(r"c:\code.exe") == Some("NyuOS"));
    click(&mut state, Act::Project);
    draw(&mut state, FULL, "zeiten-starten");
    click(&mut state, Act::Assign(Some(0)));
    assert!(state.clock.times.project.as_deref() == Some("NyuOS"));
    draw_once(&mut state);

    click(&mut state, Act::Range(Range::Week));
    let (first, last) = read(&mut state);
    assert!(first % 7 == 0 && last == today);
    draw(&mut state, FULL, "zeiten-woche");
    click(&mut state, Act::Range(Range::Month));
    let (first, _) = read(&mut state);
    assert_eq!(uhrwerk::times::date(first), (2026, 12, 1));
    draw(&mut state, FULL, "zeiten-monat");
    assert!(state.area_of(Act::Step(true)).is_none());
    click(&mut state, Act::Step(false));
    assert_eq!([read(&mut state).0, state.period().1].map(uhrwerk::times::date), [(2026, 11, 1), (2026, 11, 30)]);
    draw_once(&mut state);
    click(&mut state, Act::Step(true));
    read(&mut state);
    draw_once(&mut state);

    click(&mut state, Act::Give);
    draw(&mut state, FULL, "zeiten-weitergeben");
    click(&mut state, Act::Filter(Some(0)));
    for kind in [Export::Excel, Export::Csv, Export::Pdf, Export::Json] {
        click(&mut state, Act::GiveAs(kind));
        assert!(matches!(state.jobs.last(), Some(Job::Export(own, bytes, name)) if *own == kind && bytes.len() > 100 && name == "NyuOS Dezember 2026"), "{kind:?}");
    }
    state.key(0x1b, false, false);
    draw_once(&mut state);
    click(&mut state, Act::What);
    draw_once(&mut state);
    click(&mut state, Act::Add);
    draw_once(&mut state);
    click(&mut state, Act::Candidate(4));
    draw(&mut state, FULL, "zeiten-was");
    assert!(!state.clock.times.counts(r"C:\Spotify.exe") && state.clock.times.counts(r"C:\Code.exe"));
    state.key(0x1b, false, false);
    state.dark = true;
    draw(&mut state, FULL, "zeiten-dunkel");
    draw(&mut state, (930, 645), "zeiten-klein");
    click(&mut state, Act::What);
    draw(&mut state, FULL, "zeiten-was-dunkel");
    // Löschen fragt einmal nach.
    click(&mut state, Act::Forget);
    assert!(!state.jobs.contains(&Job::Forget));
    draw_once(&mut state);
    click(&mut state, Act::Forget);
    assert!(state.jobs.contains(&Job::Forget) && state.book.days.is_empty());
    // Unter Windows zählt niemand, also gibt es die Seite dort nicht.
    state.helps = false;
    state.key(0x1b, false, false);
    draw_once(&mut state);
    assert!(state.area_of(Act::Tab(Page::Times)).is_none());
}

#[test]
fn care() {
    use crate::{care::Do, state::Typing};
    use uhrwerk::care::{Day, Level};
    let mut state = state();
    state.open_care();
    let act = |state: &mut State, act: Do| {
        draw_once(state);
        // Weiter unten muss man erst hinschieben.
        for _ in 0..30 {
            if state.area_of(Act::Care(act)).is_some_and(|area| area.height() > 20) {
                break;
            }
            state.care_scroll(90);
            state.tick += 400;
            draw_once(state);
        }
        click(state, Act::Care(act));
    };
    assert!(state.jobs.iter().any(|job| matches!(job, Job::CareDays(first, last) if last - first == 7)));
    state.give_care(Vec::new());
    draw(&mut state, FULL, "wohl-leer");
    let today = WALL / 86_400;
    let programs = [("Visual Studio Code", "Code.exe", 0x2489ca, 8640), ("Blender", "blender.exe", 0xea7600, 4080), ("Firefox", "firefox.exe", 0xff7139, 2580), ("Discord", "Discord.exe", 0x5865f2, 1860)];
    let days = (today - 7..=today).map(|date| {
        let part = [4, 5, 6, 2, 1, 3, 7, 6][(date + 7 - today) as usize];
        let hours: Vec<String> = [24, 38, 41, 8, 30, 44, 36, 22, 9].iter().map(|minutes| (minutes * 10 * part).to_string()).collect();
        let mut lines = vec![format!("H\t{part}\t{}\t{}\t{}", ["0"; 9].join("\t"), hours.join("\t"), ["0"; 6].join("\t"))];
        lines.extend(programs.iter().map(|program| format!("O\t{}\t\tC:\\{}\t{}", program.3 * part / 6, program.1, program.0)));
        lines.extend([("YouTube", "Firefox", 240), ("YouTube", "Chrome", 780), ("Instagram", "Firefox", 480), ("Instagram", "Chrome", 240), ("Reddit", "Firefox", 300)].iter().map(|(site, browser, long)| format!("O\t{long}\t{browser}\t\t{site}")));
        (date, Day::read(lines.iter().map(String::as_str)))
    }).collect();
    state.give_care(days);
    state.book.pictures = programs.iter().map(|program| picture(&format!("C:\\{}", program.1), program.2)).collect();
    draw(&mut state, FULL, "wohl");
    act(&mut state, Do::Week(true));
    draw(&mut state, FULL, "wohl-woche");
    act(&mut state, Do::Level(1));
    assert!(state.clock.care.level == Level::Remind && state.jobs.contains(&Job::Order("wohl\tstufe\t1".into())));

    act(&mut state, Do::Page(1));
    for _ in 0..2 {
        act(&mut state, Do::Add);
        act(&mut state, Do::Site(0));
    }
    assert_eq!(state.clock.care.limits.iter().map(|limit| limit.what.name.as_str()).collect::<Vec<_>>(), ["YouTube", "Instagram"]);
    act(&mut state, Do::Limit(1, false));
    assert_eq!(state.clock.care.limits[1].minutes, 25);
    state.key(0x21, false, false);
    state.tick += 400;
    draw(&mut state, FULL, "wohl-scrollen");
    act(&mut state, Do::Add);
    draw(&mut state, FULL, "wohl-dazu");
    act(&mut state, Do::Program(3));
    assert!(state.clock.care.limits.len() == 3 && !state.care.adding);
    act(&mut state, Do::Show);

    act(&mut state, Do::Page(2));
    act(&mut state, Do::Span(0));
    assert!(state.typing == Some(Typing::Span));
    "Arbeit".chars().for_each(|c| state.letter(c));
    draw(&mut state, FULL, "wohl-neu");
    state.key(0xd, false, false);
    act(&mut state, Do::Span(1));
    "Lernen".chars().for_each(|c| state.letter(c));
    for day in [0, 2, 4] {
        act(&mut state, Do::Day(day));
    }
    // Rückwärts von neun Uhr bis neunzehn Uhr dauert länger als nötig, es geht aber um jede Grenze.
    for _ in 0..56 {
        act(&mut state, Do::From(false));
    }
    // Anfang und Ende sind nie gleich, 19:00 überspringt es dabei.
    for _ in 0..13 {
        act(&mut state, Do::To(true));
    }
    act(&mut state, Do::Keep);
    let spans = &state.clock.care.spans;
    assert!(spans.len() == 2 && (spans[0].days, spans[0].from, spans[0].to) == (31, 540, 1020) && (spans[1].days, spans[1].from, spans[1].to) == (10, 1140, 1230), "{spans:?}");
    act(&mut state, Do::Allow);
    act(&mut state, Do::AllowProgram(0));
    draw(&mut state, FULL, "wohl-fokus");
    act(&mut state, Do::Focus);
    assert!(state.clock.focus.is_running());

    act(&mut state, Do::Page(3));
    for hint in 0..2 {
        act(&mut state, Do::Hint(hint));
    }
    act(&mut state, Do::Evening);
    act(&mut state, Do::EveningAt(false));
    assert!(state.clock.care.evening == Some(1050) && state.clock.care.hints == [true, true, false]);
    draw(&mut state, FULL, "wohl-gut");
    act(&mut state, Do::Breathe);
    state.tick += 3000;
    assert_eq!(state.next(), 16);
    draw(&mut state, FULL, "wohl-atmen");
    state.set_time(NOW, WALL, state.utc, state.tick + 60_000);
    assert!(state.care.breath.is_none());
    state.dark = true;
    draw(&mut state, FULL, "wohl-dunkel");
    draw(&mut state, (930, 645), "wohl-klein");
    act(&mut state, Do::Page(1));
    act(&mut state, Do::Forget);
    assert!(!state.jobs.contains(&Job::Forget));
    act(&mut state, Do::Forget);
    assert!(state.jobs.contains(&Job::Forget));
    // Mit den Pfeiltasten und Strg kommt man überallhin.
    assert!(state.key(9, true, false) && state.care.page == 2 && state.key(0x31, true, false) && state.care.page == 0);
}

/// Rauschen mit drei Klängen, wie es ein Handy aufnimmt
fn recording() -> Vec<u8> {
    let (mut dice, rate) = (7u32, klangwerk::RATE);
    let mut pairs: Vec<klangwerk::Pair> = (0..rate * 46 / 10).map(|_| {
        dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        [((dice >> 8) as f32 / 8_388_608.0 - 1.0) * 0.03; 2]
    }).collect();
    for (at, loud) in [(0.5, 0.18), (1.95, 0.85), (2.33, 0.5), (3.75, 0.22)] {
        for (step, pair) in pairs[(at * rate as f32) as usize..].iter_mut().take(rate / 2).enumerate() {
            let time = step as f32 / rate as f32;
            let value = loud * (time * 6900.0).sin() * (-time * 9.0).exp();
            *pair = pair.map(|own| own + value);
        }
    }
    klangwerk::write(&pairs)
}
#[test]
fn own_sounds() {
    use crate::sound::Do;
    use nt::sounds::EVENTS;
    let mut state = state();
    state.open_sound("EmptyRecycleBin");
    draw(&mut state, FULL, "klang-leer");
    click(&mut state, Act::Sound(Do::Open));
    assert_eq!(state.jobs.pop(), Some(Job::OpenSound));
    state.give_sound("Notiz.txt", Some(b"kein Ton"));
    draw(&mut state, FULL, "klang-falsch");
    // Vom Mikrofon: Bis zum Ja auf der Karte kommt Stille, die zählt nicht mit.
    click(&mut state, Act::Sound(Do::Record));
    assert!(state.jobs.pop() == Some(Job::Record(true)) && state.next() == 33);
    state.more_sound(Some(&[[0; 2]; 4800]));
    draw(&mut state, FULL, "klang-frage");
    let spoken: Vec<[i16; 2]> = recording()[44..].chunks_exact(4).map(|pair| [i16::from_le_bytes([pair[0], pair[1]]), i16::from_le_bytes([pair[2], pair[3]])]).collect();
    spoken.chunks(960).for_each(|part| state.more_sound(Some(part)));
    draw(&mut state, FULL, "klang-aufnahme");
    click(&mut state, Act::Sound(Do::Stop));
    assert!(state.jobs.pop() == Some(Job::Record(false)) && state.area_of(Act::Sound(Do::Start)).is_none());
    draw(&mut state, FULL, "klang-aufgenommen");
    assert!(state.area_of(Act::Sound(Do::Found(2))).is_some());
    assert!(state.key(0x1b, false, false));
    // Ohne Ja, ohne Mikrofon, abgebrochen und von selbst zu Ende
    for (part, stops) in [(Some(&[[0i16; 2]; 960][..]), Some(Do::Stop)), (None, None), (Some(&[[9; 2]; 960][..]), Some(Do::Cancel))] {
        draw(&mut state, FULL, "klang-leer");
        click(&mut state, Act::Sound(Do::Record));
        state.more_sound(part);
        draw(&mut state, FULL, "klang-aus");
        if let Some(act) = stops {
            click(&mut state, Act::Sound(act));
        }
        draw(&mut state, FULL, "klang-aus");
        assert!(state.area_of(Act::Sound(Do::Record)).is_some() && state.next() == 1000, "{stops:?}");
    }
    click(&mut state, Act::Sound(Do::Record));
    (0..61).for_each(|_| state.more_sound(Some(&vec![[900; 2]; klangwerk::RATE])));
    assert!(state.jobs.pop() == Some(Job::Record(false)) && state.next() != 33);
    draw(&mut state, FULL, "klang-lang");
    state.jobs.clear();
    state.give_sound("Kamera.wav", Some(&recording()));
    draw(&mut state, FULL, "klang");
    assert!(state.area_of(Act::Sound(Do::Found(2))).is_some() && state.area_of(Act::Sound(Do::Found(3))).is_none());
    click(&mut state, Act::Sound(Do::Listen));
    let Some(Job::PlaySound(first)) = state.jobs.pop() else { panic!() };
    assert!(klangwerk::Take::read(&first).is_some());
    // Der Anfang rückt nach rechts, der Klang wird kürzer.
    let grip = state.area_of(Act::Sound(Do::Start)).unwrap();
    state.press(grip.left + 10, 300);
    state.hover(grip.left + 40, 300);
    state.release(grip.left + 40, 300);
    draw(&mut state, FULL, "klang-kuerzer");
    click(&mut state, Act::Sound(Do::Listen));
    let Some(Job::PlaySound(second)) = state.jobs.pop() else { panic!() };
    assert!(second.len() < first.len());
    state.dark = true;
    draw(&mut state, FULL, "klang-dunkel");
    state.dark = false;
    // Mit der Tastatur: ein Regler bis ganz nach links
    state.focus = Some(Act::Sound(Do::Slide(0)));
    (0..20).for_each(|_| assert!(state.key(0x25, false, false)));
    state.focus = None;
    draw(&mut state, FULL, "klang-ohne");
    state.jobs.clear();
    click(&mut state, Act::Sound(Do::Use));
    let own = EVENTS.iter().position(|event| event.key == "EmptyRecycleBin");
    assert!(state.jobs.iter().any(|job| matches!(job, Job::KeepSound(_, name, events) if name == "Kamera" && events.iter().copied().eq(own))), "{:?}", own);
    state.sound_kept(Some("x".into()));
    draw(&mut state, FULL, "klang-fertig");
    click(&mut state, Act::Sound(Do::More));
    draw(&mut state, FULL, "klang-mehr");
    state.jobs.clear();
    click(&mut state, Act::Sound(Do::Also(3)));
    click(&mut state, Act::Sound(Do::Finish));
    assert!(matches!(&state.jobs[..], [Job::KeepSound(_, _, events), Job::Leave] if *events == [3]));
}
