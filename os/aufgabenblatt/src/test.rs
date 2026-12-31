// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{state::{Field, Job, Kind, Only, Order, Tab, Told, RUNNING, WAITING}, Act, State};
use alloc::{format, string::String, vec::Vec};
use aufgaben::{edit::{change, fresh, Change, Plan}, words::{self, read_clock, read_day}, Task};
use grafik::{Scale, Surface, TextCache};

const NOW: i64 = 1_798_675_200 + 23 * 3600 + 20 * 60; // 31.12.2026, 23:20 Uhr
const TODAY: i64 = 1_798_675_200;
const ME: &str = "S-1-5-21-0-0-0-1000";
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
fn key(state: &State, name: &str) -> u64 {
    state.lines.iter().find(|line| line.name() == name).unwrap().key()
}
fn told(path: &str, plan: Plan, program: &str, last: i64, history: &[(i64, u32)]) -> Told {
    let text = change(&fresh(), &[Change::Start(plan, Some(ME)), Change::Command(program, "", "")]).unwrap();
    let text = text.replace("<Triggers", &format!("<Principals><Principal><UserId>{ME}</UserId></Principal></Principals><Triggers"));
    Told { path: path.into(), text, state: 3, result: history.last().map_or(0x4_1303, |run| run.1), last, next: TODAY + 86_400 + 20 * 3600, managed: true, history: history.to_vec(), who: "Mini".into() }
}
fn all() -> Vec<Told> {
    let evening = TODAY + 20 * 3600;
    let day = 86_400;
    let mut sort = told(r"\Downloads sortieren", Plan::Daily(evening), r"C:\Werkzeuge\sortieren.exe", evening, &[(evening - 3 * day, 0), (evening - 2 * day, 0), (evening - day, 0), (evening, 0x8007_0002)]);
    sort.text = change(&sort.text, &[Change::Switch(aufgaben::edit::NETWORK, true)]).unwrap();
    let backup = told(r"\Sicherung aufs NAS", Plan::Weekly(TODAY + 3 * 3600, 1), "robocopy.exe", TODAY - 4 * day + 3 * 3600, &[(TODAY - 4 * day + 3 * 3600, 0)]);
    let mut report = told(r"\Bericht", Plan::Logon, "pwsh.exe", NOW - 20, &[]);
    (report.state, report.next) = (RUNNING, 0);
    let mut update = told(r"\Google\GoogleUpdaterTaskSystem{1234}", Plan::Daily(evening), r"C:\Programme\Google\updater.exe", evening - 7000, &[(evening - 7000, 0)]);
    (update.managed, update.who) = (false, "NyuOS".into());
    update.text = update.text.replace("NyuOS Admin Center", "Google").replace("<ScheduleByDay>", "<RandomDelay>PT2H</RandomDelay><ScheduleByDay>");
    let mut clean = told(r"\Aufräumen", Plan::Idle, "aufraeumen.exe", evening - day, &[(evening - day, 0x4_1306)]);
    clean.text = clean.text.replace("<Settings>", "<Settings><Enabled>false</Enabled>");
    (clean.next, clean.state) = (0, 1);
    let mut flow = told(r"\Automationen\Mini\USB-Stick sichern", Plan::Logon, r"C:\Programme\Automationen.exe", evening - 60, &[(evening - 60, 0)]);
    flow.text = change(&flow.text, &[Change::Source(aufgaben::edit::AUTOMATIONS)]).unwrap();
    alloc::vec![sort, backup, report, update, clean, flow]
}
fn state() -> State {
    let mut state = State::default();
    (state.now, state.zone) = (NOW, 3600);
    state.set_time(1000);
    assert!(state.jobs == [Job::Order(Order::List)]);
    state.jobs.clear();
    state.answered(Order::List, Ok(()), Some(all()));
    assert_eq!(state.lines.len(), 6);
    state
}
fn orders(state: &mut State) -> Vec<Order> {
    core::mem::take(&mut state.jobs).into_iter().map(|job| match job {
        Job::Order(order) => order,
        other => panic!("{other:?}"),
    }).collect()
}
#[test]
fn reading() {
    assert_eq!(["20:00", "8", "8:5", "0:59"].map(read_clock), [72_000, 28_800, 29_100, 3540].map(Some));
    assert_eq!(["", "24:00", "1:60", "a", "-1", "1:2:3"].map(read_clock), [None; 6]);
    assert_eq!(["31.12.", "1.1", "29.2.2028", "30.12."].map(|text| read_day(text, NOW).map(words::day)), ["31.12.2026", "1.1.2027", "29.2.2028", "30.12.2027"].map(|day| Some(day.into())));
    assert_eq!(["", "1", "29.2.2027", "1.13.2027", "1.1.27", "1.1.2027.3"].map(|text| read_day(text, NOW)), [None; 6]);
}
#[test]
fn pictures() {
    for (name, size, percent) in [("breit", (1290, 850), 100), ("mittel", (752, 640), 125), ("schmal", (446, 560), 100)] {
        let mut state = state();
        state.alone = size.0 < 500;
        let mut screen = Screen::new(&mut state, size, percent);
        let sort = key(&state, "Downloads sortieren");
        screen.draw(&mut state);
        show(&screen.image, &format!("{name}-liste"));
        click(&mut state, &mut screen, Act::Task(sort));
        show(&screen.image, &format!("{name}-taeglich"));
        click(&mut state, &mut screen, Act::When);
        show(&screen.image, &format!("{name}-auswahl"));
        state.base.menu = None;
        state.act(Act::Plan(Kind::Weekly));
        state.act(Act::More);
        screen.draw(&mut state);
        show(&screen.image, &format!("{name}-woche"));
        state.act(Act::Plan(Kind::Once));
        state.admin = true;
        screen.draw(&mut state);
        show(&screen.image, &format!("{name}-einmal"));
        let other = state.lines.iter().find(|line| !line.told.managed).unwrap().key();
        state.act(Act::Task(other));
        screen.draw(&mut state);
        show(&screen.image, &format!("{name}-fremd"));
        state.detail = false;
        state.tab = Tab::Own;
        state.lines.clear();
        screen.draw(&mut state);
        show(&screen.image, &format!("{name}-leer"));
    }
}
#[test]
fn works() {
    let mut state = state();
    let mut screen = Screen::new(&mut state, (1290, 850), 100);
    let sort = key(&state, "Downloads sortieren");
    let path = String::from(r"\Downloads sortieren");
    click(&mut state, &mut screen, Act::Task(sort));
    click(&mut state, &mut screen, Act::Start);
    click(&mut state, &mut screen, Act::Only(Only::Power));
    click(&mut state, &mut screen, Act::Switch(sort));
    let sent = orders(&mut state);
    let [Order::Run(run), Order::Set(at, text), Order::Enable(_, false)] = &sent[..] else { panic!("{sent:?}") };
    let task = Task::read(text).unwrap();
    assert!((run, at) == (&path, &path) && task.power && task.network && state.line().is_some_and(|line| line.task.power && !line.task.enabled));
    // Solange noch etwas unterwegs ist, gilt keine alte Liste.
    state.answered(sent[0].clone(), Ok(()), Some(all()));
    assert!(state.line().is_some_and(|line| line.task.power));
    state.answered(sent[1].clone(), Ok(()), Some(all()));
    state.answered(sent[2].clone(), Err(0x8007_0005), Some(all()));
    assert!(state.line().is_some_and(|line| !line.task.power) && state.note.as_ref().is_some_and(|note| note.0.contains("Administrator")));

    // Uhrzeit, Wochentage, Tag im Monat
    let last = |state: &mut State| {
        let Some(Order::Set(_, text)) = orders(state).pop() else { panic!() };
        words::when(&Task::read(&text).unwrap(), 3600)
    };
    click(&mut state, &mut screen, Act::Field(Field::Time));
    state.entries[Field::Time as usize].all();
    state.insert("7:30");
    assert!(state.key(0xd, false, false) && last(&mut state) == "Täglich um 07:30");
    state.act(Act::Plan(Kind::Weekly));
    screen.draw(&mut state);
    click(&mut state, &mut screen, Act::Weekday(1));
    assert_eq!(last(&mut state), "Mo, Do um 07:30");
    state.act(Act::Weekday(1));
    state.act(Act::Weekday(4));
    assert_eq!(last(&mut state), "Donnerstags um 07:30");
    state.act(Act::Plan(Kind::Monthly));
    screen.draw(&mut state);
    click(&mut state, &mut screen, Act::Field(Field::Day));
    state.entries[Field::Day as usize].all();
    state.insert("40");
    state.key(0xd, false, false);
    assert!(state.entries[Field::Day as usize].text == "31" && last(&mut state) == "Am 31. jedes Monats um 07:30");
    state.act(Act::Plan(Kind::Once));
    assert_eq!(last(&mut state), "Am 1.1.2027 um 07:30");
    state.act(Act::Plan(Kind::Logon));
    let Some(Order::Set(_, text)) = orders(&mut state).pop() else { panic!() };
    assert!(Task::read(&text).unwrap().triggers[0].when == aufgaben::When::Logon(Some(ME.into())));

    // Umbenennen, löschen, zurückholen
    let mut state = self::state();
    state.act(Act::Task(sort));
    screen.draw(&mut state);
    click(&mut state, &mut screen, Act::Field(Field::Name));
    state.entries[Field::Name as usize].all();
    state.insert("Auf/räumen");
    state.key(9, false, false);
    assert!(orders(&mut state).is_empty() && state.entries[Field::Name as usize].text == "Downloads sortieren");
    state.focus = None;
    click(&mut state, &mut screen, Act::Field(Field::Name));
    state.key(0x23, false, false);
    state.insert(" 2");
    state.key(0xd, false, false);
    let new = String::from(r"\Downloads sortieren 2");
    assert_eq!(orders(&mut state), [Order::Rename(path.clone(), new.clone())]);
    let mut list = all();
    list[0].path = new.clone();
    state.answered(Order::Rename(path, new.clone()), Ok(()), Some(list.clone()));
    assert!(state.chosen.as_ref() == Some(&new));
    state.key(0x2e, false, false);
    assert_eq!(orders(&mut state), [Order::Delete(new.clone())]);
    list.remove(0);
    state.answered(Order::Delete(new.clone()), Ok(()), Some(list));
    assert!(state.lines.len() == 5 && state.chosen.is_some() && state.chosen.as_ref() != Some(&new));
    click(&mut state, &mut screen, Act::Undo);
    assert!(matches!(&orders(&mut state)[..], [Order::Add(path, _, false)] if *path == new));
}
#[test]
fn new() {
    let mut state = state();
    state.act(Act::New);
    assert!(state.jobs.pop() == Some(Job::Program(true)));
    state.program(true, r"C:\Werkzeuge\Bericht.exe");
    let sent = orders(&mut state);
    let [order @ Order::Add(path, text, true)] = &sent[..] else { panic!("{sent:?}") };
    let task = Task::read(text).unwrap();
    assert!(path == r"\Bericht 2" && task.commands[0].path == r"C:\Werkzeuge\Bericht.exe" && words::when(&task, 3600) == "Täglich um 20:00");
    let mut list = all();
    list.push(Told { path: path.clone(), text: text.clone(), managed: true, state: WAITING, ..Told::default() });
    state.tab = Tab::Programs;
    state.answered(order.clone(), Ok(()), Some(list));
    assert!(state.line().is_some_and(|line| line.name() == "Bericht 2") && state.tab == Tab::All && state.detail);
    // Was für den ganzen PC gilt, bleibt ohne Administratorrechte, wie es ist.
    let other = state.lines.iter().find(|line| !line.told.managed).unwrap().key();
    for act in [Act::Task(other), Act::Switch(other), Act::Only(Only::Idle), Act::Plan(Kind::Boot), Act::Delete] {
        state.act(act);
    }
    assert!(orders(&mut state).is_empty());
    let utf16: Vec<u8> = [0xfeff].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    state.load(r"D:\Meine Aufgabe.xml", &utf16);
    assert!(matches!(&orders(&mut state)[..], [Order::Add(path, _, true)] if path == r"\Meine Aufgabe"));
    state.load("x.xml", b"<html/>");
    assert!(orders(&mut state).is_empty() && state.note.is_some());
}
