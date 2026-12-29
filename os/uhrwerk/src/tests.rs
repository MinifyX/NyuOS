// SPDX-License-Identifier: GPL-2.0-or-later
use super::{sheet::{Cell, Sheet}, words::{read, Wish}, *};

/// Donnerstag, der 3.1.1601, und die Uhrzeit
fn wall(day: u64, hour: u64, minute: u64) -> u64 {
    day * DAY + hour * 3600 + minute * 60
}

#[test]
fn a_timer_runs_out_once() {
    let mut clock = Clock::NEW;
    let pizza = clock.start(" Pizza\n", 12 * MINUTE, 1000).unwrap();
    let tea = clock.start("", 4 * MINUTE, 1000).unwrap();
    assert!(pizza != tea && clock.timers[0].name == "Pizza" && clock.timers[1].name == "Timer");
    assert_eq!(clock.first(1000).unwrap().id, tea);
    assert!(clock.start("Nichts", 999, 0).is_none() && clock.start("Ewig", LONGEST + 1, 0).is_none());
    assert!(clock.tick(1000 + 4 * MINUTE - 1, 0).is_empty());
    assert_eq!(clock.tick(1000 + 4 * MINUTE, 0), [Ring::Timer(tea)]);
    assert!(clock.tick(1000 + 5 * MINUTE, 0).is_empty() && clock.first(0).unwrap().is_over());
    // Angehalten vergeht nichts.
    let timer = clock.timer(pizza).unwrap();
    timer.toggle(1000 + 2 * MINUTE);
    assert_eq!(timer.left(99 * HOUR), 10 * MINUTE);
    timer.toggle(20 * MINUTE);
    timer.extend(5 * MINUTE, 20 * MINUTE);
    assert_eq!((timer.left(20 * MINUTE), timer.total), (15 * MINUTE, 15 * MINUTE));
    // Ein fertiger läuft mit dem Verlängern neu los.
    let timer = clock.timer(tea).unwrap();
    timer.extend(MINUTE, 30 * MINUTE);
    assert_eq!((timer.total, timer.run), (MINUTE, Run::Until(31 * MINUTE)));
    clock.shift(-(MINUTE as i64));
    assert_eq!(clock.timer(tea).unwrap().run, Run::Until(30 * MINUTE));
    clock.stop(tea);
    assert_eq!(clock.timers.len(), 1);
}

#[test]
fn alarms_know_their_days() {
    let mut clock = Clock::NEW;
    // Montag bis Freitag um 7
    let work = clock.set_alarm(Alarm { name: "Arbeit".into(), minute: 420, days: 0b1_1111, ..Alarm::default() }).unwrap();
    let once = clock.set_alarm(Alarm { minute: 855, ..Alarm::default() }).unwrap();
    // Freitag nach 7: erst am Montag wieder
    assert_eq!(clock.alarms[0].next(wall(4, 7, 0)), wall(7, 7, 0));
    assert_eq!(clock.next_alarm(wall(4, 8, 0)).unwrap().0.id, once);
    assert!(clock.tick(0, wall(4, 6, 59)).is_empty());
    assert_eq!(clock.tick(0, wall(4, 7, 0)), [Ring::Alarm(work)]);
    assert!(clock.tick(0, wall(4, 7, 0) + 1).is_empty());
    clock.snooze(work, wall(4, 7, 1));
    assert!(clock.tick(0, wall(4, 7, 10)).is_empty());
    assert_eq!(clock.tick(0, wall(4, 7, 11)), [Ring::Alarm(work)]);
    clock.stop(work);
    assert!(clock.alarms[0].on && clock.alarms[0].rings.is_none());
    clock.tick(0, wall(4, 14, 0));
    assert_eq!(clock.tick(0, wall(4, 14, 30)), [Ring::Alarm(once)]);
    // Einmal reicht.
    clock.stop(once);
    assert!(!clock.alarms[1].on && clock.next_alarm(wall(4, 15, 0)).unwrap().1 == wall(7, 7, 0));
}

#[test]
fn a_moved_clock_rings_neither_twice_nor_for_yesterday() {
    let mut clock = Clock::NEW;
    let id = clock.set_alarm(Alarm { minute: 150, days: 127, ..Alarm::default() }).unwrap();
    clock.tick(0, wall(1, 1, 59));
    // Sommerzeit: 2:30 gibt es nicht, also um 3.
    assert_eq!(clock.tick(0, wall(1, 3, 0)), [Ring::Alarm(id)]);
    clock.stop(id);
    clock.tick(0, wall(2, 2, 0));
    assert_eq!(clock.tick(0, wall(2, 2, 30)), [Ring::Alarm(id)]);
    clock.stop(id);
    // Winterzeit: 2:30 kommt noch einmal.
    clock.tick(0, wall(2, 2, 0));
    assert!(clock.tick(0, wall(2, 2, 30)).is_empty() && clock.tick(0, wall(2, 3, 0)).is_empty());
    // Der PC war die Nacht über aus.
    assert!(clock.tick(0, wall(3, 9, 0)).is_empty());
    assert!(clock.tick(0, wall(1, 0, 0)).is_empty());
}

#[test]
fn everything_comes_back_from_the_file() {
    let mut clock = Clock::NEW;
    clock.start("Pizza", 12 * MINUTE, 5).unwrap();
    let id = clock.start("Tee\tgrün", 4 * MINUTE, 5).unwrap();
    clock.timer(id).unwrap().toggle(5);
    clock.set_alarm(Alarm { name: "Früh".into(), minute: 420, days: 3, sound: r"C:\Töne\a.wav".into(), ..Alarm::default() });
    clock.options = Options { snooze: 5, grows: false, ..Options::FIRST };
    clock.watch.toggle(100);
    clock.watch.round(300);
    let text = clock.write();
    let back = Clock::read(&text);
    assert_eq!((&back.timers, &back.alarms, &back.watch, back.options), (&clock.timers, &clock.alarms, &clock.watch, clock.options));
    // Eine neue Kennung ist auch danach frei.
    let mut back = back;
    let fresh = back.start("Neu", MINUTE, 0).unwrap();
    assert_eq!(back.timers.iter().filter(|timer| timer.id == fresh).count(), 1);
    // Kaputtes stört den Rest nicht, und gar nichts ist auch gut.
    let broken = text.replacen("T\t", "T\tx", 1) + "T\t9\nW\t9\t5000\t0\t1\t0\t0\t\tzu spät\nQ\nT\t\t\n";
    assert_eq!(Clock::read(&broken).timers.len(), 1);
    assert_eq!(Clock::read(&broken).alarms.len(), 1);
    assert_eq!(Clock::read("Quatsch"), Clock::NEW);
    for end in (0..text.len()).filter(|&end| text.is_char_boundary(end)) {
        Clock::read(&text[..end]);
    }
}

#[test]
fn the_stopwatch_counts_rounds() {
    let mut watch = Stopwatch::NEW;
    watch.toggle(1000);
    watch.round(3000);
    watch.round(3000);
    assert!(watch.laps == [2000] && watch.best().is_none());
    watch.round(8000);
    watch.toggle(9000);
    assert!(watch.time(50_000) == 8000 && watch.lap(50_000) == 1000 && watch.best() == Some((0, 1)));
    // Der PC war dazwischen aus: Gespeichert ist die Zeit der Uhr, danach zählt es ab einer neuen Null.
    let mut clock = Clock { watch: Stopwatch { since: Some(1000), before: 500, laps: Vec::new() }, ..Clock::NEW };
    clock.shift(-5000);
    assert_eq!(clock.watch.time(2000), 500 + 4000 + 2000);
    assert!(watch_text(101_480) == "01:41,48" && watch_text(3_600_000) == "1:00:00,00");
    assert!(left_text(1) == "0:01" && left_text(0) == "0:00" && left_text(3_661_000) == "1:01:01" && long_text(90 * MINUTE) == "1 Std. 30 Min.");
}

#[test]
fn it_understands_what_people_type() {
    let timer = |name: &str, long: u64| Some(Wish::Timer(name.into(), long));
    let alarm = |name: &str, hour: u16, minute: u16| Some(Wish::Alarm(name.into(), hour * 60 + minute));
    for (text, wanted) in [("Pizza 12 Minuten", timer("Pizza", 12 * MINUTE)), ("pizza 12", timer("Pizza", 12 * MINUTE)), ("12 min tee", timer("Tee", 12 * MINUTE)), ("timer 5", timer("", 5 * MINUTE)), ("timer 90s", timer("", 90 * SECOND)),
        ("Stelle einen Timer für 1 Stunde 30 Minuten", timer("", 90 * MINUTE)), ("1,5 h Wäsche", timer("Wäsche", 90 * MINUTE)), ("eine halbe Stunde Pause", timer("Pause", 30 * MINUTE)), ("viertelstunde", timer("", 15 * MINUTE)),
        ("set a timer for 10 minutes", timer("", 10 * MINUTE)), ("half an hour nap", timer("Nap", 30 * MINUTE)), ("Pizza Timer", timer("Pizza", 12 * MINUTE)), ("weck mich in 20 minuten", timer("", 20 * MINUTE)),
        ("eine Minute Plank", timer("Plank", MINUTE)),
        ("weck mich um 7", alarm("", 7, 0)), ("Wecker 6:30 Arbeit", alarm("Arbeit", 6, 30)), ("weck mich um halb 8", alarm("", 7, 30)), ("wecker 7 uhr 15", alarm("", 7, 15)), ("wake me up at 7 pm", alarm("", 19, 0)), ("alarm 7am", alarm("", 7, 0)),
        ("wecker 12 am", alarm("", 0, 0)), ("wecker 24 uhr", alarm("", 0, 0)), ("wecker 8 abends", alarm("", 20, 0)), ("weck mich halb 1", alarm("", 0, 30)),
        ("7-zip", None), ("7 zip", None), ("firefox", None), ("minecraft", None), ("gta 5", None), ("tee", None), ("wecker", None), ("alarm 99", None), ("wecker 7:99", None), ("office 2021", None), ("", None), ("timer", None), ("m", None),
        ("3 h", timer("", 3 * HOUR)), ("99999 stunden", None), ("0 min", None), ("timer 0", None), ("pizza 5 6", None), ("...", None), ("12:", None), (":", None)] {
        assert_eq!(read(text), wanted, "{text}");
    }
    read(&"9".repeat(200));
    read(&"99999 h ".repeat(24));
}

#[test]
fn tables_are_safe_and_open_in_excel() {
    let text = |text: &str| Cell::Text(text.into());
    let sheet = Sheet { name: "Runden", rows: vec![vec![text("Runde"), text("Zeit")], vec![Cell::Number(1), Cell::Time(51_510)], vec![text("=1+1;\"<ä>"), Cell::Time(90_000_000)]] };
    assert_eq!(sheet.text(';'), "Runde;Zeit\r\n1;0:00:51,51\r\n\"'=1+1;\"\"<ä>\";25:00:00,00\r\n");
    assert!(sheet.csv().starts_with(b"\xef\xbb\xbfRunde"));
    let file = sheet.xlsx();
    assert!(file.starts_with(b"PK\x03\x04") && crc_of(b"123456789") == 0xcbf4_3926);
    let has = |part: &str| file.windows(part.len()).any(|found| found == part.as_bytes());
    assert!(has("=1+1;&quot;&lt;ä&gt;") && has("<v>1.041666666666</v>") && has("<v>0.000596180555</v>"));
    if let Ok(path) = std::env::var("UHRWERK_XLSX") {
        std::fs::write(path, file).unwrap();
    }
}
fn crc_of(bytes: &[u8]) -> u32 {
    super::sheet::crc(bytes)
}

#[test]
fn it_obeys_the_program_and_nothing_else() {
    let mut clock = Clock::NEW;
    let pizza = clock.obey("start\t720000\tPizza", 0, 0).unwrap();
    assert_eq!(clock.obey(&format!("länger\t{pizza}\t60000"), 0, 0), Some(pizza));
    clock.obey(&format!("weiter\t{pizza}"), MINUTE, 0).unwrap();
    assert_eq!(clock.timers[0].run, Run::Held(12 * MINUTE));
    let early = clock.obey("wecker\t0\t420\t31\t\tArbeit", 0, 0).unwrap();
    assert_eq!(clock.obey(&format!("wecker\t{early}\t430\t31\t\tArbeit"), 0, 0), Some(early));
    assert!(clock.alarms.len() == 1 && clock.alarms[0].minute == 430);
    assert_eq!(clock.obey(&format!("aus\t{early}"), 0, 0), Some(early));
    assert!(!clock.alarms[0].on);
    ["stoppuhr", "runde"].iter().for_each(|order| assert_eq!(clock.obey(order, 0, 0), Some(0)));
    clock.obey("einstellung\t1\t15", 0, 0).unwrap();
    assert!(clock.options.rainbow && !clock.options.grows && clock.options.snooze == 15 && Options::read(Options::FIRST.bits().into(), 10) == Options::FIRST);
    let before = clock.clone();
    for order in ["", "start", "start\tx\ty", "start\t0\tNull", "weiter\t99", "länger\t1\t-5", "länger\t1\t99999999999999", "wecker\t0\t1440\t0\t\tx", "wecker\t0\t1\t128\t\tx", "an\t99", "schlummern\t2", "löschen\t1", "runde\t1"] {
        assert!(clock.obey(order, 0, 0).is_none() && clock == before, "{order}");
    }
    clock.obey(&format!("weg\t{early}"), 0, 0).unwrap();
    clock.obey(&format!("fertig\t{pizza}"), 0, 0).unwrap();
    assert!(clock.timers.is_empty() && clock.alarms.is_empty());
}
