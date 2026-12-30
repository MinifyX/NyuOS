// SPDX-License-Identifier: GPL-2.0-or-later
//! Timer und Wecker laufen hier, nicht im Programm „Uhr“: So klingelt es auch, wenn das Fenster zu ist, und Leiste, Sperrbild und Suche
//! zeigen dasselbe. Gerechnet wird in `uhrwerk`.
//!
//! Es gilt immer, was der Benutzer vor dem Bildschirm gestellt hat. Meldet sich ein anderer an, steht seines in dessen Registry und
//! läuft dort nach der Uhr weiter, siehe `shell::memory`.
use crate::{accounts, care, desktop, scheduler::{self, Event, NORMAL}, sound::events, sync::SpinLock, time::{self, SystemTime, MILLISECOND}, times};
use alloc::{format, string::{String, ToString}, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use nt::{sounds::{FILES, MEDIA}, Status};
use uhrwerk::{Clock, Ring, MINUTE, SECOND};

/// So lange klingelt ein Timer und ein Wecker, wenn niemand da ist. Danach bleibt ein Timer still stehen, ein Wecker gilt als verschlafen.
const RINGS: [u64; 2] = [MINUTE, 10 * MINUTE];
/// Wer langsam lauter wird, ist nach dieser Zeit ganz da.
const GROWS: u64 = MINUTE;
/// So oft sieht der Thread auch ohne Grund nach. Wird die Uhr gestellt, erfährt er es sonst nicht.
const LOOKS: u64 = 30 * SECOND;
/// Mehr als ein Auftrag braucht, auch mit langem Pfad
pub const LONGEST_ORDER: u32 = 1024;

struct Watch {
    /// Wem gehört das? `None`: Es ist noch nichts geladen.
    owner: Option<u32>,
    clock: Clock,
    unsaved: bool,
    /// Zählt jede Änderung. Daran sieht das Programm, ob es etwas Neues gibt.
    round: u64,
    /// Was gerade zu hören ist, und seit wann
    heard: Option<(Ring, u64)>,
}
static WATCH: SpinLock<Watch> = SpinLock::new(Watch { owner: None, clock: Clock::NEW, unsaved: false, round: 0, heard: None });
static CHANGED: Event = Event::new(false);

fn now() -> u64 {
    time::now() / MILLISECOND
}
/// Was die Zeiterfassung dieses Benutzers zählen darf
pub fn rules() -> Option<(u32, uhrwerk::times::Rules)> {
    let watch = WATCH.lock();
    watch.owner.map(|owner| (owner, watch.clock.times.clone()))
}
/// Was fürs Wohlbefinden eingestellt ist, ob beim Fokus gerade eine Runde läuft und ob dabei Ablenkung zur Seite soll
pub fn care() -> Option<(u32, uhrwerk::care::Care, [bool; 2])> {
    let watch = WATCH.lock();
    watch.owner.map(|owner| (owner, watch.clock.care.clone(), { let focus = &watch.clock.focus; [focus.works(), focus.works() && focus.shut] }))
}
/// Sekunden seit 1601, so wie die Uhr an der Wand geht
pub fn wall() -> u64 {
    SystemTime::now().local().0 / 10_000_000
}
/// So viel weiter ist die Uhr des PCs als die Zeit seit dem Einschalten, in Millisekunden.
fn ahead() -> i64 {
    (SystemTime::now().0 / 10_000) as i64 - now() as i64
}
pub fn init() {
    scheduler::spawn("Wecker", NORMAL, run).expect("Speicher voll");
}

/// Hier wartet neue Arbeit.
pub fn look_again() {
    CHANGED.signal();
}

fn run() {
    loop {
        while let Some(order) = desktop::notice::next_ring() {
            let owner = WATCH.lock().owner;
            // Schon wieder weg, dann ist es ohnehin erledigt.
            let _ = owner.map(|owner| obey(owner, &order));
        }
        let (rings, turned) = {
            let mut watch = WATCH.lock();
            let (now, wall) = (now(), wall());
            let (rings, turned) = (watch.clock.tick(now, wall), watch.clock.focus.tick(now, wall));
            if turned || !rings.is_empty() {
                (watch.unsaved, watch.round) = (true, watch.round + 1);
            }
            (rings, turned)
        };
        for &ring in &rings {
            show(ring);
        }
        if turned {
            show_focus();
            desktop::notice::timers_changed();
        }
        if turned || !rings.is_empty() {
            desktop::start::WANTED.signal();
        }
        // Beim Zählen sieht es öfter nach.
        let looks = [times::look(), care::look()].into_iter().flatten().min().unwrap_or(LOOKS);
        let next = sound().unwrap_or_else(until).min(looks);
        CHANGED.wait(time::now() + next * MILLISECOND);
    }
}
/// So lange passiert nichts, in Millisekunden.
fn until() -> u64 {
    let watch = WATCH.lock();
    let (now, wall) = (now(), wall());
    let timer = watch.clock.timers.iter().filter(|timer| timer.is_running()).map(|timer| timer.left(now)).min();
    let alarm = watch.clock.next_alarm(wall).map(|(_, at)| at.saturating_sub(wall) * SECOND);
    let focus = watch.clock.focus.is_running().then(|| watch.clock.focus.left(now));
    // Die Sekunde an der Wand kann noch fast ganz vor uns liegen.
    [timer, alarm, focus, Some(LOOKS)].into_iter().flatten().min().unwrap_or(LOOKS).max(10)
}

/// Sagt oben in der Mitte Bescheid.
fn show(ring: Ring) {
    let (title, text) = {
        let watch = WATCH.lock();
        match ring {
            Ring::Timer(id) => {
                let Some(timer) = watch.clock.timers.iter().find(|timer| timer.id == id) else { return };
                (format!("{} ist fertig", timer.name), format!("{} sind um.", uhrwerk::long_text(timer.total)))
            }
            Ring::Alarm(id) => {
                let Some(alarm) = watch.clock.alarms.iter().find(|alarm| alarm.id == id) else { return };
                let time = format!("{}:{:02} Uhr", alarm.minute / 60, alarm.minute % 60);
                if alarm.name.is_empty() { (time, "Wecker".to_string()) } else { (alarm.name.clone(), time) }
            }
        }
    };
    desktop::notice::rings(ring, title, text);
}

/// Eine Runde oder eine Pause ist um. Das ist kurz zu hören und zu sehen, geklingelt wird dafür nicht.
fn show_focus() {
    let (title, text, seat) = {
        let watch = WATCH.lock();
        let (focus, now) = (&watch.clock.focus, now());
        let long = uhrwerk::long_text(focus.left(now));
        let (title, text) = match (focus.pause, focus.is_running()) {
            (true, true) => (if focus.is_last() { "Lange Pause" } else { "Pause" }.to_string(), format!("{long}. Steh kurz auf und trink was.")),
            (true, false) => ("Runde geschafft".into(), format!("Jetzt sind {long} Pause dran.")),
            (false, true) => ("Weiter geht's".into(), focus.task().map_or_else(|| format!("Runde {} von {}", focus.round + 1, focus.rounds), |task| task.name.clone())),
            (false, false) if focus.round == 0 => ("Alle Runden geschafft".into(), "Starte neu, wenn du weitermachen willst.".into()),
            (false, false) => ("Die Pause ist um".into(), "Starte die nächste Runde, wenn du so weit bist.".into()),
        };
        (title, text, watch.owner)
    };
    if let Some(seat) = seat.filter(|_| desktop::notice::turned(title, text)) {
        events::play(seat, nt::sounds::number("Notification.Reminder"));
    }
}

/// Spielt, was gerade klingelt, immer wieder von vorn. Liefert, wann es das nächste Mal nachsehen muss, und nichts, wenn alles still ist.
fn sound() -> Option<u64> {
    let quiet = desktop::news::is_quiet();
    let mut late = None;
    let wanted = {
        let mut guard = WATCH.lock();
        let (watch, now) = (&mut *guard, now());
        let clock = &watch.clock;
        // Ein Wecker geht vor.
        let alarm = clock.alarms.iter().find(|alarm| alarm.rings.is_some()).map(|alarm| Ring::Alarm(alarm.id));
        let timer = clock.timers.iter().filter_map(|timer| if let uhrwerk::Run::Over(since) = timer.run { Some((since, timer.id)) } else { None }).max();
        let ring = alarm.or(timer.filter(|&(since, _)| now.saturating_sub(since) < RINGS[0]).map(|(_, id)| Ring::Timer(id)));
        let since = match (ring, watch.heard) {
            (Some(ring), Some((old, since))) if ring == old => since,
            _ => now,
        };
        watch.heard = ring.map(|ring| (ring, since));
        match ring {
            Some(Ring::Alarm(id)) if now - since >= RINGS[1] => {
                late = Some(Ring::Alarm(id));
                watch.clock.stop(id);
                (watch.heard, watch.unsaved, watch.round) = (None, true, watch.round + 1);
                None
            }
            Some(Ring::Alarm(id)) => {
                let (options, alarm) = (clock.options, clock.alarms.iter().find(|alarm| alarm.id == id)?);
                let share = if options.grows { ((now - since) * 85 / GROWS).min(85) as u32 + 15 } else { 100 };
                (options.despite_quiet || !quiet).then(|| (path(&alarm.sound, "Notification.Looping.Alarm"), share))
            }
            Some(Ring::Timer(_)) => (!quiet).then(|| (path("", "Fertig"), 100)),
            None => None,
        }
    };
    if let Some(ring) = late {
        desktop::notice::rings_no_more(ring);
    }
    match wanted {
        Some((path, share)) => {
            // In kurzen Schritten, damit es sofort still ist, wenn jemand auf „Aus“ klickt, und lauter wird, während es spielt.
            events::ring(&accounts::current(), &path, share);
            Some(200)
        }
        None => {
            events::hush();
            // Auch wenn es still ist, geht die Zeit eines verschlafenen Weckers weiter.
            WATCH.lock().heard.map(|_| SECOND)
        }
    }
}
/// Ein Name aus der Liste der Klänge oder ein eigener Pfad, sonst der übliche
fn path(sound: &str, usual: &str) -> String {
    if sound.contains('\\') {
        return sound.into();
    }
    let file = |key: &str| FILES.iter().find(|file| file.0 == key).map(|file| file.1);
    format!(r"{MEDIA}\{}.wav", file(sound).or_else(|| file(usual)).unwrap_or_default())
}

/// Führt einen Auftrag aus, siehe `Clock::obey`. Liefert die Kennung, um die es ging.
pub fn obey(seat: u32, order: &str) -> Result<u32, Status> {
    if order == "zeiten\tleeren" {
        times::forget(seat);
        return Ok(0);
    }
    // Die „Uhr“ will den Tag bis eben zeigen, nicht den von vor einer Minute.
    if order == "zeiten\tjetzt" {
        crate::shell::memory::save_times(seat, true);
        return Ok(0);
    }
    match order {
        "wohl\tleeren" => { care::forget(seat); return Ok(0) }
        "wohl\tjetzt" => { crate::shell::memory::save_care(seat, true); return Ok(0) }
        "wohl\tzeigen" => { care::example(); return Ok(0) }
        _ => {}
    }
    let (id, seen) = {
        let mut watch = WATCH.lock();
        // Vor der Anmeldung und nach einem Wechsel ist noch nichts geladen. Was jetzt käme, ginge gleich wieder verloren.
        if watch.owner != Some(seat) {
            return Err(Status::DEVICE_NOT_READY);
        }
        let id = watch.clock.obey(order, now(), wall()).ok_or(Status::INVALID_PARAMETER)?;
        (watch.unsaved, watch.round) = (true, watch.round + 1);
        let clock = &watch.clock;
        // Klingelt es damit noch?
        let still = clock.timers.iter().any(|timer| timer.id == id && timer.is_over()) || clock.alarms.iter().any(|alarm| alarm.id == id && alarm.rings.is_some());
        (id, !still && id != 0)
    };
    if seen {
        desktop::notice::rings_no_more(Ring::Timer(id));
        desktop::notice::rings_no_more(Ring::Alarm(id));
    }
    desktop::notice::timers_changed();
    CHANGED.signal();
    desktop::start::WANTED.signal();
    Ok(id)
}
/// Der Stand für das Programm „Uhr“: in der ersten Zeile, wie oft sich schon etwas geändert hat und wie spät es für die Timer ist, danach die Datei.
pub fn list(seat: u32) -> String {
    let watch = WATCH.lock();
    let own = watch.owner == Some(seat);
    let text = if own { watch.clock.write() } else { String::new() };
    format!("{}\t{}\n{text}", watch.round, now())
}
/// Rechnet mit dem Stand von jetzt, etwa um die Restzeit in die Leiste zu schreiben.
pub fn look<T>(work: impl FnOnce(&Clock, u64) -> T) -> T {
    let watch = WATCH.lock();
    work(&watch.clock, now())
}

/// Was davon auf dem Sperrbildschirm steht
#[derive(Clone, PartialEq, Debug)]
pub struct Tells {
    pub ring: Ring,
    pub name: String,
    /// „06:42“, „Fertig“ oder wann der Wecker gestellt ist
    pub text: String,
    /// So viel ist noch übrig, von 1024
    pub part: i32,
    pub running: bool,
    /// Alles, was gerade klingelt
    pub finished: Vec<(Ring, String)>,
    /// Name und Zeit der übrigen Timer
    pub others: Vec<(String, String)>,
    pub rainbow: bool,
}
/// Nach dem Abmelden geht es niemanden mehr etwas an, klingeln darf es trotzdem.
static HIDDEN: AtomicBool = AtomicBool::new(false);
pub fn hide(hidden: bool) {
    HIDDEN.store(hidden, Relaxed);
}
/// Dazu, wie viele Millisekunden es dabei bleibt. `front` steht vorn, auch wenn ein anderer früher um ist.
pub fn tells(user: u32, front: Option<u32>) -> Option<(Tells, Option<u64>)> {
    let watch = WATCH.lock();
    let (clock, now) = (&watch.clock, now());
    if watch.owner != Some(user) || !clock.options.on_lock || HIDDEN.load(Relaxed) {
        return None;
    }
    let time = |left: u64| {
        let text = uhrwerk::left_text(left);
        if text.len() == 4 { format!("0{text}") } else { text }
    };
    let named = |alarm: &uhrwerk::Alarm| if alarm.name.is_empty() { "Wecker".to_string() } else { alarm.name.clone() };
    let rainbow = clock.options.rainbow;
    let alarms = clock.alarms.iter().filter(|alarm| alarm.rings.is_some());
    let mut finished: Vec<_> = alarms.clone().map(|alarm| (Ring::Alarm(alarm.id), named(alarm))).collect();
    finished.extend(clock.timers.iter().filter(|timer| timer.is_over()).map(|timer| (Ring::Timer(timer.id), timer.name.clone())));
    let mut waiting: Vec<_> = clock.timers.iter().filter(|timer| !timer.is_over()).collect();
    waiting.sort_by_key(|timer| (Some(timer.id) != front, !timer.is_running(), timer.left(now)));
    // Jede Sekunde sieht es anders aus.
    let next = waiting.iter().filter(|timer| timer.is_running()).map(|timer| (timer.left(now).max(1) - 1) % uhrwerk::SECOND + 1).min();
    let others = |from: usize| waiting.iter().skip(from).map(|timer| (timer.name.clone(), time(timer.left(now)))).collect();
    if let Some((ring, name)) = finished.first().cloned() {
        let text = alarms.clone().next().map_or("Fertig".into(), |alarm| format!("{}:{:02}", alarm.minute / 60, alarm.minute % 60));
        return Some((Tells { ring, name, text, part: 1024, running: false, finished, others: others(0), rainbow }, next));
    }
    let first = waiting.first()?;
    let left = first.left(now);
    Some((Tells { ring: Ring::Timer(first.id), name: first.name.clone(), text: time(left), part: (left * 1024 / first.total.max(1)).min(1024) as i32, running: first.is_running(), finished, others: others(1), rainbow }, next))
}

pub fn is_loaded(user: u32) -> bool {
    WATCH.lock().owner == Some(user)
}
/// Ab jetzt gilt, was dieser Benutzer gespeichert hat. In der Datei steht die Zeit der Uhr: Ein Timer läuft auch weiter, wenn der PC aus ist.
pub fn load(user: u32, lines: &[String]) {
    let mut clock = Clock::read(&lines.join("\n"));
    clock.shift(-ahead());
    // Beim Fokus hat derweil niemand gearbeitet.
    clock.focus.wake();
    let mut watch = WATCH.lock();
    *watch = Watch { owner: Some(user), clock, unsaved: false, round: watch.round + 1, heard: None };
    drop(watch);
    CHANGED.signal();
}
/// Was zu speichern ist, wenn sich seit dem letzten Mal etwas geändert hat
pub fn unsaved(user: u32) -> Option<Vec<String>> {
    let mut watch = WATCH.lock();
    if watch.owner != Some(user) || !core::mem::take(&mut watch.unsaved) {
        return None;
    }
    let mut clock = watch.clock.clone();
    drop(watch);
    clock.shift(ahead());
    Some(clock.write().lines().map(String::from).collect())
}
/// Das Speichern ging schief, beim nächsten Mal klappt es vielleicht.
pub fn save_again(user: u32) {
    let mut watch = WATCH.lock();
    watch.unsaved |= watch.owner == Some(user);
}

/// Ein Timer läuft ab, klingelt, und es steht danach alles so in der Registry, wie es wieder gelesen wird.
#[cfg(feature = "selftest")]
pub fn test() {
    const USER: u32 = 0xfff0;
    let before = core::mem::replace(&mut *WATCH.lock(), Watch { owner: None, clock: Clock::NEW, unsaved: false, round: 0, heard: None });
    assert!(obey(USER, "stoppuhr") == Err(Status::DEVICE_NOT_READY));
    // Im Test spielt nichts von selbst, siehe `events::ring`.
    load(USER, &[]);
    assert!(unsaved(USER).is_none() && obey(USER, "Quatsch") == Err(Status::INVALID_PARAMETER) && unsaved(USER).is_none());
    let short = obey(USER, "start\t1000\tKurz").unwrap();
    let long = obey(USER, "start\t600000\tLang").unwrap();
    let deadline = time::now() + 20 * time::SECOND;
    while !look(|clock, _| clock.timers.iter().any(|timer| timer.id == short && timer.is_over())) {
        assert!(time::now() < deadline, "Der Timer läuft nicht ab");
        scheduler::sleep_until(time::now() + 20 * MILLISECOND);
    }
    let lines = unsaved(USER).unwrap();
    let left = || look(|clock, now| clock.timers.iter().find(|timer| timer.name == "Lang").unwrap().left(now));
    let old = left();
    load(USER, &lines);
    assert!(old.abs_diff(left()) < 5 * SECOND && list(USER).lines().count() == lines.len() + 1 && list(USER + 1).lines().count() == 1);
    // Weggeklickt ist er auch oben in der Mitte weg.
    obey(USER, &format!("fertig\t{short}")).unwrap();
    obey(USER, &format!("weg\t{long}")).unwrap();
    assert!(look(|clock, _| clock.timers.is_empty()));
    // Solange beim Fokus gearbeitet wird, stört nichts, und wer es ausschaltet, hat gleich wieder Ruhe davon.
    let quiet = desktop::news::is_quiet();
    obey(USER, "fokus\tweiter").unwrap();
    assert!(desktop::news::is_quiet() && look(|clock, now| clock.focus.left(now)) > 24 * MINUTE);
    obey(USER, "fokus\tnächste").unwrap();
    assert!(desktop::news::is_quiet() == quiet && look(|clock, _| clock.focus.pause && clock.focus.is_running()));
    obey(USER, "fokus\tweiter").unwrap();
    assert!(path(r"C:\a.wav", "Fertig") == r"C:\a.wav" && path("Notification.Looping.Alarm2", "Fertig").ends_with("Tautropfen.wav") && path("nichts", "Fertig").ends_with("Fertig.wav"));
    times::test(USER);
    care::test(USER);
    *WATCH.lock() = before;
    CHANGED.signal();
    crate::println!("Test Wecker: OK");
}
