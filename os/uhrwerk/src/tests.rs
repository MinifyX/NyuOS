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

#[test]
fn focus() {
    let (mut clock, mut now, day) = (Clock::NEW, 1_000_000, 155_590 * 86_400);
    let obey = |clock: &mut Clock, order: &str, now: u64| clock.obey(order, now, day + now / 1000);
    assert!(!clock.focus.is_running() && clock.write() == Clock::NEW.write());
    for order in ["fokus", "fokus\tlänge\t26", "fokus\teinstellung\t1\t5\t15\t3", "fokus\terledigt\t0", "fokus\tweg\t0", "fokus\taufgabe\t  "] {
        assert!(obey(&mut clock, order, now).is_none(), "{order}");
    }
    for name in ["Logo", "Mail", "Rechnung", "Kaffee"] {
        assert_eq!(obey(&mut clock, &format!("fokus\taufgabe\t{name}"), now), Some(0));
    }
    assert!(obey(&mut clock, "fokus\taufgabe\tZu viel", now).is_none());
    obey(&mut clock, "fokus\terledigt\t0", now).unwrap();
    obey(&mut clock, "fokus\tweg\t2", now).unwrap();
    assert!(clock.focus.task().unwrap().name == "Mail" && clock.focus.tasks.len() == 3);
    // Eine Runde mit einer Unterbrechung
    obey(&mut clock, "fokus\tweiter", now).unwrap();
    now += 10 * MINUTE;
    obey(&mut clock, "fokus\tweiter", now).unwrap();
    now += 60 * MINUTE;
    assert!(clock.focus.left(now) == 15 * MINUTE && clock.focus.week(now, day)[6] == 10 * MINUTE);
    obey(&mut clock, "fokus\tweiter", now).unwrap();
    now += 15 * MINUTE + 300;
    assert!(clock.focus.tick(now, day) && clock.focus.pause && clock.focus.left(now) == 5 * MINUTE && clock.focus.week(now, day)[6] == 25 * MINUTE);
    // Zweite Runde, gleich länger. Was schon gearbeitet war, zählt.
    now += 5 * MINUTE;
    assert!(clock.focus.tick(now, day) && clock.focus.works() && clock.focus.round == 1);
    now += 5 * MINUTE;
    obey(&mut clock, "fokus\tlänge\t50", now).unwrap();
    assert!(clock.focus.left(now) == 50 * MINUTE && clock.focus.works() && clock.focus.week(now, day)[6] == 30 * MINUTE);
    let old = clock.clone();
    let mut read = Clock::read(&clock.write());
    assert!(read.focus == old.focus);
    read.shift(5000);
    assert!(read.focus.left(now + 5000) == old.focus.left(now));
    // Der PC war aus: Die Runde beginnt von vorn und zählt nicht.
    read.focus.wake();
    assert!(!read.focus.is_running() && read.focus.left(now) == 50 * MINUTE && read.focus.week(now, day)[6] == 30 * MINUTE);
    let mut late = old.clone();
    assert!(late.focus.tick(now + 300 * MINUTE, day) && !late.focus.is_running() && late.focus.pause);
    // Nach der letzten Runde kommt die lange Pause, danach ist Schluss.
    for _ in 0..5 {
        obey(&mut clock, "fokus\tnächste", now).unwrap();
    }
    assert!(clock.focus.pause && clock.focus.is_last() && clock.focus.left(now) == 15 * MINUTE);
    now += 15 * MINUTE;
    assert!(clock.focus.tick(now, day) && !clock.focus.is_running() && !clock.focus.pause && clock.focus.round == 0);
    obey(&mut clock, "fokus\teinstellung\t2\t1\t60\t4", now).unwrap();
    assert!(clock.focus.calm && !clock.focus.quiet && !clock.focus.goes_on && clock.focus.rounds == 2);
    // Morgen ist heute gestern, und nach einer Woche ist es vergessen.
    assert!(clock.focus.week(now, day + 86_400)[5] == 30 * MINUTE && clock.focus.week(now, day + 7 * 86_400) == [0; 7]);
    // Kaputte Zeilen schaden nicht.
    let broken = Clock::read("NyuOS Uhr 1\nF\t7\t99\t0\t0\t3\t99\t1\t99999999999\t5\t4\nF\nA\nA\t1\nD\t1\nD\tx\ty\n");
    assert!(broken.focus.rounds >= 2 && !broken.focus.is_running());
}

/// Sieht alle fünf Sekunden hin, so wie der Schreibtisch.
fn watch(own: &mut times::Tracker, rules: &times::Rules, from: u64, to: u64, touch: bool, front: Option<usize>, title: &str, open: &[times::Program]) -> Option<(u64, times::Day)> {
    let mut done = None;
    for wall in (from..=to).step_by(5) {
        let seen = times::Seen { wall, touched: if touch { wall } else { from }, front, title, open };
        done = own.see(rules, &seen).or(done);
    }
    done
}
#[test]
fn times_count_what_is_in_front() {
    use times::*;
    let mut clock = Clock::NEW;
    let mut obey = |order: &str| clock.obey(order, 0, 0).map(|_| ());
    for order in ["zeiten", "zeiten\tliste\t\tnichts", "zeiten\tprojekt\t ", "zeiten\tläuft\tfehlt", "zeiten\tzuordnen\tc:\\a.exe\tfehlt", "zeiten\tprojekt-weg\tfehlt"] {
        assert!(obey(order).is_none(), "{order}");
    }
    for order in ["zeiten\tan", "zeiten\ttitel", "zeiten\tprojekt\tNyuOS", "zeiten\tprojekt\tWebseite", "zeiten\tzuordnen\tC:\\Code.exe\tNyuOS", "zeiten\tliste\tC:\\Steam.exe\tSteam"] {
        assert!(obey(order).is_some(), "{order}");
    }
    assert!(obey("zeiten\tprojekt\tNyuOS").is_none());
    assert_eq!(Clock::read(&clock.write()).times, clock.times);
    let mut rules = clock.times.clone();
    assert!(rules.counts(r"c:\code.exe") && !rules.counts(r"C:\STEAM.exe") && rules.tie(r"c:\CODE.exe") == Some("NyuOS"));

    let open = [("Code", r"C:\Code.exe"), ("Firefox", r"C:\Firefox.exe"), ("Steam", r"C:\Steam.exe")].map(|(name, path)| Program::new(path, name));
    let (day, mut own) = (155_590, Tracker::default());
    let nine = wall(day, 9, 0);
    // Eine Stunde Code, zehn Minuten Firefox, zehn Minuten Steam, das nicht zählt.
    watch(&mut own, &rules, nine, nine + 3600, true, Some(0), "main.rs", &open);
    watch(&mut own, &rules, nine + 3600, nine + 4200, true, Some(1), "Seite", &open);
    watch(&mut own, &rules, nine + 4200, nine + 4800, true, Some(2), "Spiel", &open);
    assert_eq!((own.day.blocks.len(), own.day.total(), own.day.programs.len()), (2, 4200, 2));
    assert_eq!((own.day.open.clone(), own.day.blocks[0].project.as_str(), own.day.blocks[1].project.as_str()), (vec![4800, 4800], "NyuOS", ""));
    assert_eq!(own.day.titles, [(0, "main.rs".into(), 3600), (1, "Seite".into(), 600)]);
    // Ein privates Fenster zählt nicht einmal mit seinem Titel.
    watch(&mut own, &rules, nine + 4800, nine + 5400, true, Some(1), "Bank – Mozilla Firefox Privater Modus", &open);
    assert_eq!((own.day.total(), own.day.titles.len()), (4200, 2));
    // Zwei Minuten nichts getan zählt, zwanzig nicht.
    watch(&mut own, &rules, nine + 5400, nine + 5520, false, Some(0), "", &open);
    assert_eq!(own.day.total(), 4320);
    watch(&mut own, &rules, nine + 5520, nine + 6720, false, Some(0), "", &open);
    assert_eq!(own.day.total(), 4320);
    // Von Hand läuft ein anderes Projekt. Danach hat der PC zwei Stunden geschlafen.
    rules.obey(&["läuft", "Webseite"]).unwrap();
    watch(&mut own, &rules, nine + 6720, nine + 7320, true, Some(0), "", &open);
    assert_eq!((own.day.total(), own.day.blocks.last().unwrap().project.as_str()), (4920, "Webseite"));
    watch(&mut own, &rules, nine + 14400, nine + 14400, true, Some(0), "", &open);
    assert_eq!((own.day.total(), Day::read(own.day.write().iter().map(String::as_str))), (4920, own.day.clone()));

    // Über Mitternacht teilt sich ein Stück auf beide Tage.
    let late = wall(day, 23, 50);
    watch(&mut own, &rules, late, late, true, Some(0), "", &open);
    let (date, yesterday) = watch(&mut own, &rules, late, late + 1203, true, Some(0), "", &open).unwrap();
    assert_eq!((date, own.date, yesterday.total(), own.day.total()), (day, day + 1, 4920 + 600, 600));
    assert_eq!((yesterday.blocks.last().unwrap().to, own.day.blocks[0].from), (86_400, 0));

    let days = [(date, yesterday), (own.date, own.day.clone())];
    let all = lines(&days);
    assert_eq!((all.len(), all[0].program.name.as_str(), all[0].front, all[0].project.as_str()), (2, "Code", 3600 + 120 + 600 + 1200, "NyuOS"));
    assert!(all.iter().all(|line| line.open >= line.front));
    // Beide Spalten der Tabelle ergeben dieselbe Summe wie die Übersicht.
    let table = table(&days);
    let sum = |at: usize| table.rows[1..].iter().map(|row| if let Cell::Span(span) = row[at] { span } else { 0 }).sum::<u64>();
    assert_eq!((sum(3), sum(4)), (all.iter().map(|line| line.front).sum(), all.iter().map(|line| line.open).sum()));
    let json = json(&days);
    assert!(json.contains(r#""path":"C:\\Code.exe""#) && json.matches('{').count() == json.matches('}').count());
    let pdf = pdf("Zeiten für Dezember", &days);
    assert!(pdf.starts_with(b"%PDF-1.4") && pdf.is_ascii() && pdf.ends_with(b"%%EOF\n"));
    if let Ok(folder) = std::env::var("UHRWERK_ZEITEN") {
        for (name, data) in [("zeiten.pdf", pdf), ("zeiten.json", json.into_bytes()), ("zeiten.xlsx", table.xlsx()), ("zeiten.csv", table.csv())] {
            std::fs::write(format!("{folder}/{name}"), data).unwrap();
        }
    }
    // Aus heißt aus: Es zählt nichts mehr, und das Projekt läuft nicht weiter.
    rules.obey(&["aus"]).unwrap();
    let before = own.day.clone();
    let start = own.date * DAY + 7200;
    watch(&mut own, &rules, start, start + 600, true, Some(0), "", &open);
    assert!(own.day == before && rules.project.is_none());
}
#[test]
fn a_day_of_times_stays_small() {
    use times::*;
    let rules = Rules { on: true, ..Rules::NEW };
    let open = ["a", "b"].map(|name| Program::new(name, name));
    let mut own = Tracker::default();
    let start = wall(155_590, 0, 0);
    for at in 0..20_000 {
        own.see(&rules, &Seen { wall: start + at * 4, touched: start + at * 4, front: Some(at as usize % 2), title: "", open: &open });
    }
    assert_eq!((own.day.blocks.len(), own.day.total()), (600, 19_999 * 4));
    assert!(own.day.blocks.windows(2).all(|two| two[0].to == two[1].from));
    // Kaputte Zeilen zählen nicht.
    let day = Day::read(["P\t5\ta\tA", "B\t7\t0\t9\t", "B\t0\t9\t9\t", "B\t0\t10\t20\tx", "B\t0\t15\t30\t", "B\t0\t30\t99999\t", "T\t0\tx\ty", "", "P"].into_iter());
    assert_eq!((day.programs.len(), day.total(), day.titles.len()), (1, 10, 0));
    assert_eq!([0, 59, 365, 155_590].map(date), [(1601, 1, 1), (1601, 3, 1), (1602, 1, 1), (2026, 12, 29)]);
    assert_eq!((hours(27_000), hours(29), hours(3599)), ("7:30".into(), "0:00".into(), "1:00".into()));
}

const FIREFOX: &str = r"C:\Programme\Firefox\firefox.exe";
const CHROME: &str = r"C:\Programme\Chrome\chrome.exe";

#[test]
fn sites_from_titles() {
    use care::site;
    for (path, title, wanted) in [(FIREFOX, "Instagram — Mozilla Firefox", Some(("Instagram", ""))), (CHROME, "Wie Licht funktioniert - YouTube - Google Chrome", Some(("YouTube", "Wie Licht funktioniert"))),
        (CHROME, "(3) Wie Licht funktioniert - YouTube - Google Chrome", Some(("YouTube", "Wie Licht funktioniert"))), (FIREFOX, "(12) YouTube — Mozilla Firefox", Some(("YouTube", ""))),
        (r"C:\msedge.exe", "Katzen - YouTube und 2 weitere Seiten - Persönlich – Microsoft\u{200b} Edge", None), (r"C:\msedge.exe", "Katzen - YouTube - Persönlich - Microsoft Edge", Some(("YouTube", "Katzen"))),
        (FIREFOX, "Geschichte von Mac OS X — Mozilla Firefox", None), (FIREFOX, "Start / X — Mozilla Firefox", Some(("X", "Start"))), (FIREFOX, "nyuos.de — Mozilla Firefox", None),
        (FIREFOX, "", None), (r"C:\editor.exe", "Notizen - YouTube", None)] {
        assert_eq!(site(path, title), wanted, "{title}");
    }
}
#[test]
fn care_notices() {
    use care::{Ask, Hint, Seen, Watcher};
    use times::Program;
    let start = 155_590 * DAY + 10 * 3600;
    let mut clock = Clock::NEW;
    let order = |clock: &mut Clock, text: &str| clock.obey(text, 0, start).unwrap();
    let (firefox, chrome) = (Program::new(FIREFOX, "Firefox"), Program::new(CHROME, "Chrome"));
    let mut watcher = Watcher::new(155_590, care::Day::default());
    let mut wall = start;
    // Sieht so lange alle fünf Sekunden hin, bis etwas zu fragen ist.
    let mut run = |watcher: &mut Watcher, clock: &Clock, program: &Program, title: &str, long: u64, scrolls: bool, types: bool| {
        for _ in 0..long / 5 {
            wall += 5;
            let seen = Seen { wall, touched: wall, typed: if types { wall } else { 0 }, scrolled: if scrolls { wall } else { 0 }, front: Some(program), title, focus: false, shut: false };
            if let Some(ask) = watcher.see(&clock.care, &seen).0 {
                return (wall, Some(ask));
            }
        }
        (wall, None)
    };
    // Ab Werk sagt und merkt es nichts.
    assert_eq!(run(&mut watcher, &clock, &firefox, "Instagram — Mozilla Firefox", 7200, true, false).1, None);
    assert_eq!(watcher.day, care::Day::default());

    order(&mut clock, "wohl\tstufe\t1");
    order(&mut clock, "wohl\tgrenze\t\tInstagram\t10");
    // Zwei Browser zählen zusammen: sechs Minuten hier, vier dort.
    assert_eq!(run(&mut watcher, &clock, &firefox, "Instagram — Mozilla Firefox", 365, false, false).1, None);
    let (now, ask) = run(&mut watcher, &clock, &chrome, "Instagram - Google Chrome", 600, false, false);
    assert_eq!(ask, Some(Ask::Remind { place: "Instagram".into(), minutes: 10, endless: false }));
    // Solange die Karte steht, kommt keine zweite, und danach sind fünf Minuten Ruhe.
    assert_eq!(run(&mut watcher, &clock, &chrome, "Instagram - Google Chrome", 60, false, false).1, None);
    watcher.rest("Instagram", now + 60, care::MORE);
    let (then, ask) = run(&mut watcher, &clock, &chrome, "Instagram - Google Chrome", 900, false, false);
    assert!(ask.is_some() && then - now >= 60 + care::MORE && then - now < 70 + care::MORE);
    watcher.rest("Instagram", then, 0);

    // Private Fenster zählen nie.
    let before = watcher.day.places.clone();
    run(&mut watcher, &clock, &chrome, "x", 5, false, false);
    let day = watcher.day.places.clone();
    run(&mut watcher, &clock, &firefox, "Instagram — Mozilla Firefox (Privater Modus)", 600, true, false);
    assert!(before.len() <= day.len() && watcher.day.places.iter().find(|place| place.name == "Instagram").unwrap().total() == day.iter().find(|place| place.name == "Instagram").unwrap().total());

    // Endlos scrollen, auf einer Seite ohne Grenze. Wer tippt, scrollt nicht nur.
    assert_eq!(run(&mut watcher, &clock, &firefox, "Neues — Mozilla Firefox", 1200, true, true).1, None);
    assert!(matches!(run(&mut watcher, &clock, &firefox, "Neues — Mozilla Firefox", 1200, true, false).1, Some(Ask::Remind { endless: true, minutes: 10, .. })));
    watcher.rest("Firefox", 0, 0);

    // Streng, mit Videos: Arbeit läuft weiter, Unklares wird einmal gefragt.
    order(&mut clock, "wohl\tstufe\t2");
    order(&mut clock, "wohl\tgrenze\t\tYouTube\t5");
    assert_eq!(run(&mut watcher, &clock, &chrome, "Rust Tutorial 3 - YouTube - Google Chrome", 900, false, false).1, None);
    let title = "Wie Licht funktioniert - YouTube - Google Chrome";
    assert_eq!(run(&mut watcher, &clock, &chrome, title, 30, false, false).1, Some(Ask::Work { title: "Wie Licht funktioniert".into() }));
    order(&mut clock, "wohl\tvideo\tWie Licht funktioniert\t1");
    watcher.waits = false;
    assert_eq!(run(&mut watcher, &clock, &chrome, title, 300, false, false).1, None);
    order(&mut clock, "wohl\tvideo\tWie Licht funktioniert\t0");
    assert!(matches!(run(&mut watcher, &clock, &chrome, title, 30, false, false).1, Some(Ask::Aside { video: true, .. })));
    watcher.rest("YouTube", 0, 0);
    // Nur in Fokuszeiten: Am 29.12.2026 ist Dienstag.
    order(&mut clock, "wohl\tnur-fokus");
    assert_eq!(run(&mut watcher, &clock, &chrome, title, 60, false, false).1, None);
    order(&mut clock, "wohl\tzeit\t0\tArbeit\t31\t540\t1020");
    assert!(clock.care.span(start).is_some() && clock.care.span(start + 5 * DAY).is_none() && clock.care.span(start + 8 * 3600).is_none());
    assert!(run(&mut watcher, &clock, &chrome, title, 60, false, false).1.is_some());
    assert!(clock.care.left(start) == Some(7 * 3600) && clock.care.left(start + 7 * 3600 - 1) == Some(1) && clock.care.left(start + 7 * 3600).is_none());
    watcher.rest("YouTube", 0, 0);

    // Hinweise und Pausen
    order(&mut clock, "wohl\tstufe\t0");
    order(&mut clock, "wohl\thinweis\t0");
    let editor = Program::new(r"C:\editor.exe", "Editor");
    // Ablenkung zu: In einer Runde rückt eine Seite gleich zur Seite, auch wenn sonst alles aus ist. Der Editor bleibt.
    let mut shut = Watcher::default();
    let (off, chrome_here) = (Clock::NEW.care, Program::new(r"C:\chrome.exe", "Chrome"));
    let mut look = |at: u64, front: &Program, title: &str, on: bool| shut.see(&off, &Seen { wall: start + at, touched: start + at, typed: 0, scrolled: 0, front: Some(front), title, focus: on, shut: on }).0;
    assert!((0..5).all(|at| look(at * 5, &editor, "a", true).is_none()) && look(30, &chrome_here, "Instagram - Google Chrome", true).is_none());
    assert!(matches!(look(35, &chrome_here, "Instagram - Google Chrome", true), Some(Ask::Aside { focus: true, .. })));
    shut.rest("Instagram", start + 35, 0);
    let mut look = |at: u64, on: bool| shut.see(&off, &Seen { wall: start + at, touched: start + at, typed: 0, scrolled: 0, front: Some(&chrome_here), title: "Instagram - Google Chrome", focus: on, shut: on }).0;
    assert!(look(40, false).is_none() && look(45, false).is_none());
    let mut fresh = Watcher::new(155_590, care::Day::default());
    assert_eq!(run(&mut fresh, &clock, &editor, "a", 1300, false, true).1, Some(Ask::Hint(Hint::Eyes)));
    let (now, _) = run(&mut fresh, &clock, &editor, "a", 600, false, true);
    for at in 1..100 {
        fresh.see(&clock.care, &Seen { wall: now + at * 5, touched: now, typed: now, scrolled: 0, front: Some(&editor), title: "a", focus: false, shut: false });
    }
    assert_eq!(fresh.day.pauses, 1);
    // Einstellungen und Tag überstehen das Speichern.
    order(&mut clock, "wohl\tfeierabend\t1080");
    order(&mut clock, "wohl\tdarf\tC:\\a.exe\tA");
    assert_eq!(Clock::read(&clock.write()).care, clock.care);
    let lines = watcher.day.write();
    assert_eq!(care::Day::read(lines.iter().map(String::as_str)), watcher.day);
    // Unsinn ändert nichts.
    for order in ["wohl", "wohl\tstufe\t3", "wohl\tzeit\t9\tA\t1\t0\t5", "wohl\tzeit\t0\tA\t0\t0\t5", "wohl\thinweis\t3", "wohl\tgrenze\t\t\t5", "wohl\tfeierabend\t1440"] {
        assert!(clock.obey(order, 0, start).is_none(), "{order}");
    }
    // Um Mitternacht beginnt ein neuer Tag.
    let night = 155_591 * DAY;
    fresh.see(&clock.care, &Seen { wall: night - 5, touched: night - 5, typed: 0, scrolled: 0, front: Some(&editor), title: "a", focus: false, shut: false });
    let done = fresh.see(&clock.care, &Seen { wall: night + 1, touched: night, typed: 0, scrolled: 0, front: Some(&editor), title: "a", focus: false, shut: false }).1;
    assert!(done.is_some_and(|done| done.0 == 155_590) && fresh.date == 155_591);
}
