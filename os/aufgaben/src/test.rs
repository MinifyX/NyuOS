// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn at(text: &str) -> i64 {
    moment(text).unwrap().seconds
}
fn show(seconds: i64) -> String {
    let (year, month, day) = date(seconds.div_euclid(DAY));
    let clock = seconds.rem_euclid(DAY);
    alloc::format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}", clock / 3600, clock / 60 % 60, clock % 60)
}
fn task(triggers: &str) -> String {
    alloc::format!("<Task version=\"1.2\" xmlns=\"{SPACE}\"><Triggers>{triggers}</Triggers><Actions><Exec><Command>a.exe</Command></Exec></Actions></Task>")
}
/// Die nächsten Male nach einem Zeitpunkt
fn runs(trigger: &str, after: &str, count: usize) -> Vec<String> {
    let task = Task::read(&task(trigger)).unwrap();
    core::iter::successors(Some(at(after)), |&after| task.next(after, 3600)).skip(1).take(count).map(show).collect()
}
#[test]
fn calendar() {
    for day in -200_000..200_000 {
        let (year, month, of_month) = date(day);
        assert!(days(year, month, of_month) == day && (1..=month_length(year, month)).contains(&of_month));
    }
    assert_eq!((days(1970, 1, 1), weekday(0), weekday(days(2026, 12, 25)), show(at("2024-02-29T23:59:59"))), (0, 4, 5, "2024-02-29T23:59:59".into()));
    use time::days;
}
#[test]
fn texts() {
    for (text, seconds) in [("PT0S", 0), ("PT72H", 259_200), ("P1D", DAY), ("P1DT1M", DAY + 60), ("P1Y2M3DT4H5M6S", 428 * DAY + 14_706), ("PT15M", 900), ("P3M", 90 * DAY)] {
        assert_eq!(duration(text), Some(seconds), "{text}");
    }
    for text in ["", "P", "PT", "1D", "P1", "P1DT", "PT1D", "P1H", "PT1S1M", "P1D1D", "PT1M1M", "P-1D", "P99999999999999999999D", "P9999999999999999Y", "PT1ST1M", "PT1S1S", "P1DT1HT1M"] {
        assert_eq!(duration(text), None, "{text}");
    }
    assert_eq!(moment("2026-01-02T03:04:05.123+01:00").unwrap(), Moment { seconds: at("2026-01-02T03:04:05"), zone: Some(3600) });
    assert_eq!(moment("2026-01-02T03:04:05Z").unwrap().local(3600), at("2026-01-02T04:04:05"));
    for text in ["", "2026-01-02", "2026-13-01T00:00:00", "2026-02-29T00:00:00", "2026-01-02T24:00:00", "2026-01-02T03:04:05.", "2026-01-02T03:04:05x", "2026-01-02T03:04:05+1", "2026-ü1-02T03:04:05"] {
        assert_eq!(moment(text), None, "{text}");
    }
}
#[test]
fn next() {
    let day = |inner: &str| alloc::format!("<CalendarTrigger><StartBoundary>2026-01-05T08:00:00</StartBoundary>{inner}</CalendarTrigger>");
    let once = "<TimeTrigger><StartBoundary>2026-01-05T08:00:00</StartBoundary></TimeTrigger>";
    assert_eq!(runs(once, "2026-01-01T00:00:00", 5), ["2026-01-05T08:00:00"]);
    assert!(runs(once, "2026-01-05T08:00:00", 5).is_empty());
    let daily = day("<ScheduleByDay><DaysInterval>3</DaysInterval></ScheduleByDay>");
    assert_eq!(runs(&daily, "2026-01-05T08:00:00", 2), ["2026-01-08T08:00:00", "2026-01-11T08:00:00"]);
    assert_eq!(runs(&daily, "2025-01-05T08:00:00", 1), ["2026-01-05T08:00:00"]);
    let hourly = day("<Repetition><Interval>PT1H</Interval><Duration>P1D</Duration></Repetition><ScheduleByDay/>");
    assert_eq!(runs(&hourly, "2026-01-06T06:30:00", 3), ["2026-01-06T07:00:00", "2026-01-06T08:00:00", "2026-01-06T09:00:00"]);
    let short = day("<Repetition><Interval>PT10M</Interval><Duration>PT30M</Duration></Repetition><ScheduleByDay/>");
    assert_eq!(runs(&short, "2026-01-06T08:09:00", 3), ["2026-01-06T08:10:00", "2026-01-06T08:20:00", "2026-01-07T08:00:00"]);
    // Der 5. Januar 2026 ist ein Montag.
    let weekly = day("<ScheduleByWeek><WeeksInterval>2</WeeksInterval><DaysOfWeek><Monday/><Friday/></DaysOfWeek></ScheduleByWeek>");
    assert_eq!(runs(&weekly, "2026-01-05T08:00:00", 3), ["2026-01-09T08:00:00", "2026-01-19T08:00:00", "2026-01-23T08:00:00"]);
    let monthly = day("<ScheduleByMonth><DaysOfMonth><Day>31</Day><Day>Last</Day></DaysOfMonth><Months><January/><February/></Months></ScheduleByMonth>");
    assert_eq!(runs(&monthly, "2026-01-05T08:00:00", 3), ["2026-01-31T08:00:00", "2026-02-28T08:00:00", "2027-01-31T08:00:00"]);
    let leap = day("<ScheduleByMonth><DaysOfMonth><Day>29</Day></DaysOfMonth><Months><February/></Months></ScheduleByMonth>");
    assert_eq!(runs(&leap, "2096-03-01T00:00:00", 1), ["2104-02-29T08:00:00"]);
    let last = day("<ScheduleByMonthDayOfWeek><Weeks><Week>1</Week><Week>Last</Week></Weeks><DaysOfWeek><Friday/></DaysOfWeek></ScheduleByMonthDayOfWeek>");
    assert_eq!(runs(&last, "2026-01-05T08:00:00", 3), ["2026-01-30T08:00:00", "2026-02-06T08:00:00", "2026-02-27T08:00:00"]);
    let end = day("<EndBoundary>2026-01-07T07:00:00Z</EndBoundary><ScheduleByDay/>");
    assert_eq!(runs(&end, "2026-01-05T08:00:00", 5), ["2026-01-06T08:00:00", "2026-01-07T08:00:00"]);
    assert!(runs(&day("<Enabled>false</Enabled><ScheduleByDay/>"), "2026-01-01T00:00:00", 1).is_empty());
    assert!(runs("<BootTrigger/><LogonTrigger><UserId>S-1-5-18</UserId></LogonTrigger>", "2026-01-01T00:00:00", 1).is_empty());
}
#[test]
fn wrong() {
    use Problem::*;
    let start = "<StartBoundary>2026-01-05T08:00:00</StartBoundary>";
    for (text, problem) in [("kaputt".into(), Malformed), ("<a/>".into(), UnexpectedNode), ("<Task/>".into(), Namespace), (alloc::format!("<Task xmlns=\"{SPACE}\"/>"), MissingNode),
        (alloc::format!("<Task xmlns=\"{SPACE}\"><Actions/></Task>"), MissingNode), (alloc::format!("<Task xmlns=\"{SPACE}\"><Actions><ComHandler/></Actions></Task>"), UnexpectedNode),
        (task("<TimeTrigger/>"), MissingNode), (task("<Unsinn/>"), UnexpectedNode), (task("<TimeTrigger><StartBoundary>morgen</StartBoundary></TimeTrigger>"), InvalidValue),
        (task(&alloc::format!("<CalendarTrigger>{start}</CalendarTrigger>")), MissingNode),
        (task(&alloc::format!("<CalendarTrigger>{start}<ScheduleByDay><DaysInterval>0</DaysInterval></ScheduleByDay></CalendarTrigger>")), InvalidValue),
        (task(&alloc::format!("<TimeTrigger>{start}<Repetition><Interval>PT1S</Interval></Repetition></TimeTrigger>")), InvalidValue),
        (task(&"<BootTrigger/>".repeat(49)), TooMany)] {
        assert_eq!(Task::read(&text).err(), Some(problem), "{text}");
    }
}
/// Schrittweise Suche und die schnelle finden dasselbe.
#[test]
fn compare() {
    let mut state = 7u64;
    let mut below = |most: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % most) as i64
    };
    for _ in 0..2000 {
        let start = at("2026-01-01T00:00:00") + below(400) * DAY + below(24) * 3600;
        let when = match below(4) {
            0 => When::Daily { every: below(9) + 1 },
            1 => When::Weekly { every: below(4) + 1, days: below(127) as u8 + 1 },
            2 => When::Monthly { days: below(1 << 32) as u32, months: 0x1ffe },
            _ => When::Weekdays { weeks: below(31) as u8 + 1, days: below(127) as u8 + 1, months: 0x1ffe },
        };
        let repeat = (below(2) == 0).then(|| (3600 * (below(5) + 1), (below(2) == 0).then(|| 3600 * (below(60) + 5))));
        let trigger = Trigger { when, enabled: true, start: Some(Moment { seconds: start, zone: None }), end: None, delay: 0, random: 0, repeat };
        let after = start + (below(200) - 20) * 3600;
        let Some(found) = trigger.next(after, 0) else { continue };
        let first = start / DAY;
        let hit = |time: i64| {
            let base = |time: i64| time >= start && (time - start) % DAY == 0 && trigger.on_day(first, time.div_euclid(DAY));
            base(time) || repeat.is_some_and(|(interval, length)| {
                (1..24 * 400).map(|hours| time - hours * 3600).take_while(|&time| time >= start).find(|&time| base(time))
                    .is_some_and(|last| (time - last) % interval == 0 && length.is_none_or(|length| time < last + length))
            })
        };
        let slow = (1..24 * 400).map(|hours| after + hours * 3600).find(|&time| hit(time));
        assert_eq!(slow, Some(found), "{trigger:?} nach {}", show(after));
    }
}
/// Was das Admin Center schreibt, liest sich genauso wieder ein, und Unbekanntes bleibt stehen.
#[test]
fn edits() {
    let every = |plan, change_: edit::Change| words::when(&Task::read(&edit::change(&edit::fresh(), &[edit::Change::Start(plan, None), change_, edit::Change::User("S-1-5-18"), edit::Change::Command("a", "", "")]).unwrap()).unwrap(), 0);
    assert_eq!(every(Plan::Once(at("2026-12-31T20:00:00")), edit::Change::Repeat(900)), "Alle 15 Minuten");
    assert_eq!(every(Plan::Daily(at("2026-12-31T20:00:00")), edit::Change::Every(3)), "Alle 3 Tage um 20:00");
    use edit::{change, fresh, Change::*, Plan, IDLE, NETWORK, OWN, POWER};
    let start = at("2026-12-31T20:00:00");
    let me = Some("S-1-5-21-0-0-0-1000");
    for (plan, when) in [(Plan::Once(start), When::Once), (Plan::Daily(start), When::Daily { every: 1 }), (Plan::Weekly(start, 0b100_0010), When::Weekly { every: 1, days: 0b100_0010 }),
        (Plan::Monthly(start, 15), When::Monthly { days: 1 << 15, months: 0x1ffe }), (Plan::Logon, When::Logon(me.map(String::from))), (Plan::Boot, When::Boot), (Plan::Idle, When::Idle)] {
        let text = change(&fresh(), &[Start(plan, me), Command(r"C:\a & b.exe", "/x <y>", ""), Switch(NETWORK, true), Highest(true)]).unwrap();
        let task = Task::read(&text).unwrap_or_else(|problem| panic!("{problem:?} {text}"));
        assert_eq!(task.triggers.len(), 1);
        assert_eq!(task.triggers[0].when, when, "{text}");
        assert!(task.commands == [super::Command { path: r"C:\a & b.exe".into(), arguments: "/x <y>".into(), folder: "".into() }] && task.network && task.highest && !task.idle && !task.power && task.catch_up && task.source == OWN);
        let again = Task::read(&change(&text, &[Switch(IDLE, true), Switch(POWER, true), Start(Plan::Boot, None)]).unwrap()).unwrap();
        assert!(again.idle && again.power && again.triggers[0].when == When::Boot && again.triggers.len() == 1 && again.commands == task.commands);
    }
    let text = task("<IdleTrigger/>").replace("<Actions>", "<Settings><Priority>4</Priority><RestartOnFailure><Interval>PT5M</Interval><Count>3</Count></RestartOnFailure><IdleSettings><WaitTimeout>PT2H</WaitTimeout></IdleSettings></Settings><Actions>");
    let read = Task::read(&change(&text, &[Switch(NETWORK, true)]).unwrap()).unwrap();
    assert!(read.retry == Some((3, 300)) && read.patience == 7200 && read.network && change(&text, &[]).unwrap().contains("<Priority>4</Priority>"));
}
#[test]
fn said() {
    let when = |triggers: &str| words::when(&Task::read(&task(triggers)).unwrap(), 3600);
    let by = |inner: &str| when(&alloc::format!("<CalendarTrigger><StartBoundary>2026-01-05T08:05:00</StartBoundary>{inner}</CalendarTrigger>"));
    let week = |days: &str| by(&alloc::format!("<ScheduleByWeek><WeeksInterval>1</WeeksInterval><DaysOfWeek>{days}</DaysOfWeek></ScheduleByWeek>"));
    assert_eq!(by("<ScheduleByDay/>"), "Täglich um 08:05");
    assert_eq!(by("<RandomDelay>PT2H</RandomDelay><ScheduleByDay/>"), "Täglich um 08:05, bis 2 Std. später");
    assert_eq!(by("<Repetition><Interval>PT1H</Interval><Duration>P1D</Duration></Repetition><ScheduleByDay/>"), "Jede Stunde");
    assert_eq!(week("<Sunday/>"), "Sonntags um 08:05");
    assert_eq!(week("<Sunday/><Monday/>"), "Mo, So um 08:05");
    assert_eq!(when("<LogonTrigger/><IdleTrigger/>"), "Beim Anmelden und 1 weitere");
    assert_eq!(when(""), "Nur von Hand");
    let now = at("2026-12-31T12:00:00");
    for (time, text) in [("2026-12-31T11:59:30", "Gerade eben"), ("2026-12-30T23:10:00", "Gestern, 23:10"), ("2027-01-01T03:00:00", "Morgen, 03:00"), ("2026-12-27T03:00:00", "27.12., 03:00"), ("2025-12-27T03:00:00", "27.12.2025")] {
        assert_eq!(words::moment(at(time), now), text);
    }
    assert_eq!((words::moment(0, now), words::code(2), words::code(0x8007_0002)), ("Noch nie".into(), "2".into(), "0x80070002".into()));
}
