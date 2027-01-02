// SPDX-License-Identifier: GPL-2.0-or-later
//! Wer ans Mikrofon darf. NyuOS fragt bei jedem Programm einmal, wie bei der Firewall, und merkt sich die Antwort je Konto.
//!
//! Aufnehmen darf jedes Programm sofort, es hört nur nichts als Stille, bis jemand auf der Karte Ja sagt. So hängt keines, während die
//! Frage offen ist. Eine Antwort gilt für eine Datei mit genau diesem Inhalt. Greift ein anderes Programm in eines ein, brauchen beide ein Ja.
use crate::{accounts, desktop::rights::{self as card, Card, Choice}, fat, firewall, println, process::Process, sound::ear, scheduler::{self, Event, Mutex, FOREVER, NORMAL}};
use alloc::{format, string::String, sync::{Arc, Weak}, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use nt::{hearing::*, Status};

const PLACE: &str = r"C:\Windows\Mikrofon.txt";
const PLACE_NEW: &str = r"C:\Windows\Mikrofon.neu";
/// So viele Antworten merkt er sich, die älteste muss weichen.
const MOST: usize = 500;

#[derive(Clone, PartialEq, Debug)]
struct Rule {
    user: u32,
    path: String,
    hash: [u8; 32],
    yes: bool,
}
impl Rule {
    fn is_about(&self, user: u32, path: &str) -> bool {
        self.user == user && self.path.to_lowercase() == path.to_lowercase()
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    /// Noch nicht nachgesehen, oder die Frage steht noch da
    New,
    Yes,
    /// Auch für dieses eine Mal
    No,
}
/// Ein laufendes Programm, das aufnehmen will
struct Asker {
    process: Weak<Process>,
    id: u32,
    user: Option<u32>,
    path: String,
    state: State,
    /// Danach richtet sich der Mischer.
    allowed: Arc<AtomicBool>,
}
impl Asker {
    fn set(&mut self, state: State) {
        self.state = state;
        self.allowed.store(state == State::Yes, Relaxed);
    }
}
/// `None`, solange sie sich nicht lesen ließen. Dann hört niemand mit, und nichts wird überschrieben.
static RULES: Mutex<Option<Vec<Rule>>> = Mutex::new(None);
static ASKERS: Mutex<Vec<Asker>> = Mutex::new(Vec::new());
static ASK: Event = Event::new(false);
/// Nummern der Karten. Die der Firewall fangen bei 1 an.
static NUMBER: AtomicU32 = AtomicU32::new(0x8000_0000);

/// Läuft vor dem ersten Programm.
pub fn init() {
    let text = match firewall::load(PLACE) {
        Err(status) => return println!("Antworten zum Mikrofon nicht lesbar: {}", status.text()),
        Ok(text) => text,
    };
    let started = scheduler::spawn("Mikrofonfragen", NORMAL, || {
        #[cfg(feature = "selftest")]
        crate::selftest::MEASURED.wait(FOREVER);
        loop {
            ASK.wait(FOREVER);
            while let Some(process) = next() {
                decide(&process);
            }
        }
    });
    if started.is_some() {
        *RULES.lock() = Some(core::str::from_utf8(&text).map(read).unwrap_or_default());
    }
}
/// Je Zeile `Konto|ja|Prüfsumme|Pfad`
fn write(rules: &[Rule]) -> String {
    rules.iter().map(|rule| {
        let hash: String = rule.hash.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("{}|{}|{hash}|{}\r\n", rule.user, u32::from(rule.yes), rule.path)
    }).collect()
}
fn read(text: &str) -> Vec<Rule> {
    let one = |line: &str| {
        let mut parts = line.splitn(4, '|');
        let (user, yes, digits, path) = (parts.next()?.parse().ok()?, parts.next()?, parts.next()?, parts.next()?);
        if !matches!(yes, "0" | "1") || digits.len() != 64 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) || path.is_empty() {
            return None;
        }
        let mut hash = [0; 32];
        for (at, byte) in hash.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&digits[2 * at..2 * at + 2], 16).ok()?;
        }
        Some(Rule { user, path: path.into(), hash, yes: yes == "1" })
    };
    text.lines().filter_map(one).take(MOST).collect()
}
fn answer_of(rules: &[Rule], user: u32, path: &str, hash: &[u8; 32]) -> Option<bool> {
    rules.iter().find(|rule| rule.is_about(user, path) && rule.hash == *hash).map(|rule| rule.yes)
}
/// `None` vergisst die Antwort. Eine frühere zu diesem Programm gilt nicht mehr, auch keine zu einer anderen Fassung.
fn set(rules: &mut Vec<Rule>, user: u32, path: &str, answer: Option<([u8; 32], bool)>) {
    rules.retain(|rule| !rule.is_about(user, path));
    let Some((hash, yes)) = answer else { return };
    // Mit einem Zeilenumbruch im Namen wären es zwei Zeilen.
    if path.contains(['\r', '\n']) {
        return;
    }
    if rules.len() >= MOST {
        rules.remove(0);
    }
    rules.push(Rule { user, path: path.into(), hash, yes });
}
fn with_rules<T>(work: impl FnOnce(&mut Vec<Rule>) -> T) -> Result<T, Status> {
    RULES.lock().as_mut().map(work).ok_or(Status::IO_DEVICE_ERROR)
}
fn save(rules: &[Rule]) -> Result<(), Status> {
    fat::replace(PLACE, PLACE_NEW, write(rules).as_bytes())
}

/// Dieser Prozess nimmt ab jetzt auf. Liefert, woran der Mischer sieht, ob er etwas hören darf. Fragt, falls das noch niemand weiß.
pub fn start(process: &Arc<Process>) -> Arc<AtomicBool> {
    let mut askers = ASKERS.lock();
    askers.retain(|asker| asker.process.strong_count() > 0);
    if let Some(known) = askers.iter().find(|asker| asker.id == process.id) {
        return known.allowed.clone();
    }
    let allowed = Arc::new(AtomicBool::new(false));
    // Ein KI-Agent hört nie mit.
    let state = if process.token.agent().is_some() { State::No } else { State::New };
    let path = fat::with_drive(&String::from_utf16_lossy(&process.program.path));
    askers.push(Asker { process: Arc::downgrade(process), id: process.id, user: process.token.user.account_id(), path, state, allowed: allowed.clone() });
    ASK.signal();
    allowed
}
pub fn forget(process: u32) {
    let old = {
        let mut askers = ASKERS.lock();
        askers.iter().position(|asker| asker.id == process).map(|at| askers.swap_remove(at))
    };
    if old.is_some_and(|old| old.state == State::New) {
        withdraw();
    }
}
/// Ein anderes Programm hat in diesen Prozess eingegriffen. Ab jetzt zählen beide.
pub fn touched(process: u32) {
    if let Some(asker) = ASKERS.lock().iter_mut().find(|asker| asker.id == process && asker.state == State::Yes) {
        asker.set(State::New);
        ASK.signal();
    }
}
/// Ein anderer sitzt jetzt vor dem Bildschirm. Seine Programme können fragen, die der anderen warten.
pub fn look() {
    ASK.signal();
}
/// Es steht immer nur eine Karte von hier da, die mit der neuesten Nummer. Ist sie noch nötig, kommt sie gleich wieder.
fn withdraw() {
    card::withdraw(NUMBER.load(Relaxed));
}
/// Das nächste Programm, über das noch zu entscheiden ist
fn next() -> Option<Arc<Process>> {
    let here = accounts::current().id;
    let mut askers = ASKERS.lock();
    askers.iter_mut().filter(|asker| asker.state == State::New && asker.user.is_none()).for_each(|asker| asker.set(State::No));
    askers.iter().filter(|asker| asker.state == State::New && asker.user == Some(here)).find_map(|asker| asker.process.upgrade())
}
fn settle(process: &Process, state: State) {
    if let Some(asker) = ASKERS.lock().iter_mut().find(|asker| asker.id == process.id) {
        asker.set(state);
    }
}
fn decide(process: &Arc<Process>) {
    let Some(user) = process.token.user.account_id() else { return settle(process, State::No) };
    let Ok((all, seen)) = firewall::everyone(process) else { return settle(process, State::No) };
    for (path, hash) in &all {
        let yes = match with_rules(|rules| answer_of(rules, user, path, hash)) {
            Ok(Some(yes)) => yes,
            Ok(None) => {
                let is_open = || accounts::current().id == user && ASKERS.lock().iter().any(|asker| asker.id == process.id && asker.state == State::New);
                match question(path, hash, user, false, (*path != all[0].0).then_some(&all[0].0), is_open) {
                    Some(yes) => yes,
                    // Die Frage hat sich erledigt.
                    None => return,
                }
            }
            Err(_) => false,
        };
        if !yes {
            return settle(process, State::No);
        }
    }
    let mut askers = ASKERS.lock();
    let Some(asker) = askers.iter_mut().find(|asker| asker.id == process.id) else { return };
    // Hat inzwischen noch jemand eingegriffen, geht es von vorn los.
    if process.touched.lock().len() == seen {
        asker.set(State::Yes);
    }
}
/// Fragt und merkt sich ein Ja oder Nein. Wer die Karte wegdrückt, sagt nur für dieses Mal nein. `into`: In dieses Programm greift es ein.
fn question(path: &str, hash: &[u8; 32], user: u32, wished: bool, into: Option<&String>, is_open: impl Fn() -> bool) -> Option<bool> {
    let number = NUMBER.fetch_add(1, Relaxed) + 1;
    let known = firewall::maker(path, hash);
    let file = |path: &str| String::from(path.rsplit('\\').next().unwrap_or(path));
    // Nur bei bekanntem Hersteller fällt die Endung weg, sonst sähe `Rechnung.pdf.exe` harmlos aus.
    let name = || {
        let full = file(path);
        match full.rsplit_once('.') {
            Some((name, _)) if known.is_some() => name.into(),
            _ => full,
        }
    };
    let maker = known.clone().unwrap_or_else(|| "Unbekannt".into());
    let answer = firewall::show(is_open, || Card::of_network(alloc::vec![("Hersteller", maker.clone()), ("Datei", path.into())], wished, Choice {
        number,
        title: ("Darf ", name(), " dein Mikrofon benutzen?"),
        text: into.map_or_else(|| "Bis dahin hört es nur Stille.".into(), |into| format!("Es greift in {} ein. Ohne dein Ja hören beide nur Stille.", file(into))),
        hint: "Solange etwas zuhört, siehst du in der Leiste ein Mikrofon.",
        nets: 1,
        here: 0,
        microphone: true,
        plain: false,
    }))?;
    let yes = match answer {
        card::Answer::Nets(_) => true,
        card::Answer::No => false,
        _ => return Some(false),
    };
    let _ = with_rules(|rules| {
        set(rules, user, path, Some((*hash, yes)));
        let _ = save(rules); // Ein schreibgeschützter Datenträger merkt sich nichts, gefragt wird dann beim nächsten Start.
    });
    Some(yes)
}

/// Antworten eines Kontos als Text, je Zeile `ja|Pfad`
pub fn list(user: u32) -> String {
    with_rules(|rules| rules.iter().filter(|rule| rule.user == user).map(|rule| format!("{}|{}\n", u32::from(rule.yes), rule.path)).collect()).unwrap_or_default()
}
/// For the settings: the microphone in use and how its sound is changed for whoever sits at this desktop
pub fn sound(caller: &Process) -> Result<String, Status> {
    if !firewall::is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    let (name, set) = ear::tuned(caller.program.seat).ok_or(Status::NO_SUCH_DEVICE)?;
    Ok(format!("{name}\n{}", set.write()))
}
/// Ändert eine Antwort, das dürfen nur die Einstellungen. Ein Nein gilt sofort, ein Ja erst nach der Karte: Die Einstellungen könnte auch ein Programm bedienen.
pub fn change(caller: &Process, action: u32, path: &str) -> Result<(), Status> {
    let user = caller.token.user.account_id().filter(|_| firewall::is_settings(caller)).ok_or(Status::ACCESS_DENIED)?;
    if action == HEAR_TUNE {
        return ear::tune(caller.program.seat, klang::mic::Settings::read(path).ok_or(Status::INVALID_PARAMETER)?);
    }
    let old = with_rules(|rules| rules.iter().find(|rule| rule.is_about(user, path)).cloned())?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
    let saved = match action {
        HEAR_YES => match question(&old.path, &old.hash, user, true, None, || accounts::current().id == user) {
            Some(true) => Ok(()),
            _ => return Err(Status::ACCESS_DENIED),
        },
        HEAR_NO | HEAR_FORGET => with_rules(|rules| {
            set(rules, user, &old.path, (action == HEAR_NO).then_some((old.hash, false)));
            save(rules)
        })?,
        _ => return Err(Status::INVALID_PARAMETER),
    };
    // Laufende Programme betrifft es sofort, auch die, in die dieses eingegriffen hat.
    for asker in ASKERS.lock().iter_mut().filter(|asker| asker.user == Some(user)) {
        let other = || asker.process.upgrade().is_some_and(|process| !process.touched.lock().is_empty());
        if asker.path.to_lowercase() == old.path.to_lowercase() || other() {
            asker.set(State::New);
        }
    }
    ASK.signal();
    saved
}

#[cfg(feature = "selftest")]
pub fn test() {
    let (a, b) = ([0xa5; 32], [7; 32]);
    let mut rules = Vec::new();
    set(&mut rules, 1, r"C:\Büro|a.exe", Some((a, true)));
    set(&mut rules, 2, r"C:\büro|A.exe", Some((a, false)));
    assert!(read(&write(&rules)) == rules && rules.len() == 2);
    // Jedes Konto antwortet für sich, und eine andere Fassung kennt niemand.
    assert!(answer_of(&rules, 1, r"c:\BÜRO|a.exe", &a) == Some(true) && answer_of(&rules, 2, r"C:\Büro|a.exe", &a) == Some(false));
    assert!(answer_of(&rules, 1, r"C:\Büro|a.exe", &b).is_none() && answer_of(&rules, 3, r"C:\Büro|a.exe", &a).is_none());
    set(&mut rules, 1, r"C:\BÜRO|a.exe", Some((b, false)));
    assert!(answer_of(&rules, 1, r"C:\Büro|a.exe", &a).is_none() && answer_of(&rules, 1, r"C:\Büro|a.exe", &b) == Some(false) && rules.len() == 2);
    set(&mut rules, 1, r"C:\Büro|a.exe", None);
    set(&mut rules, 1, "C:\\a\r\n2|1", Some((a, true)));
    assert!(rules.len() == 1 && rules[0].user == 2);
    for at in 0..MOST + 3 {
        set(&mut rules, 9, &format!("{at}"), Some((a, true)));
    }
    assert!(rules.len() == MOST && answer_of(&rules, 9, "2", &a).is_none() && answer_of(&rules, 9, "3", &a) == Some(true));
    let hash = "ab".repeat(32);
    for line in ["", "1|1", &format!("1|2|{hash}|C:\\a"), &format!("x|1|{hash}|C:\\a"), &format!("1|1|{}|C:\\a", &hash[1..]), &format!("1|1|{}ä|C:\\a", &hash[2..]), &format!("1|1|{hash}|")] {
        assert!(read(line).is_empty(), "{line}");
    }
}
