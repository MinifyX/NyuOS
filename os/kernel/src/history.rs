// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Netzwerkverlauf: Wie viel die Programme eines Benutzers mit wem austauschen. Gezählt wird im Paketstapel (`netz::meter`),
//! hier wird es jede Minute eingesammelt und selten gespeichert.
//!
//! Er ist persönlich: Jedes Konto hat seine eigene Datei, die kein Programm öffnen kann. Lesen, löschen und abschalten können
//! ihn nur die Einstellungen, und nur den des Benutzers, dem sie gehören. Ist er aus, zählt und merkt sich niemand etwas.
use crate::{accounts, fat, firewall, network, println, process::Process, scheduler::{self, Event, Mutex, FOREVER, NORMAL}, time::{self, SystemTime, SECOND}};
use alloc::{format, string::String, vec::Vec};
use netz::history::{History, Keep};
use nt::{net::*, Status};

const COLLECT: u64 = 60 * SECOND;
/// So lange darf Neues nur im Speicher stehen.
const SAVE: u64 = 15 * COLLECT;
const PLACE_NEW: &str = r"C:\Windows\Netzverlauf.neu";
/// 100 ns je Minute
const MINUTE: u64 = 600_000_000;

struct User {
    id: u32,
    history: History,
    /// Seit wann etwas nicht gespeichert ist
    changed: Option<u64>,
}
/// Dieser Prozess wird gezählt.
struct Owner {
    process: u32,
    user: u32,
    path: String,
}
struct State {
    users: Vec<User>,
    owners: Vec<Owner>,
    /// Läuft der Thread, der einsammelt?
    runs: bool,
}
/// Wird vor den Sperren der Firewall und des Netzwerks genommen, nie danach.
static STATE: Mutex<State> = Mutex::new(State { users: Vec::new(), owners: Vec::new(), runs: false });
static WAKE: Event = Event::new(false);

fn place(id: u32) -> String {
    format!(r"C:\Windows\Netzverlauf.{id}")
}
fn minute() -> u32 {
    (SystemTime::now().0 / MINUTE) as u32
}
/// So viele Minuten ist die Ortszeit voraus.
fn zone() -> i32 {
    let now = SystemTime::now();
    (now.local().0.wrapping_sub(now.0) as i64 / MINUTE as i64) as i32
}

impl User {
    fn touch(&mut self) {
        self.changed.get_or_insert(time::now());
    }
    fn save(&mut self) -> Result<(), Status> {
        self.changed = None;
        self.history.tidy(minute(), zone());
        fat::replace(&place(self.id), PLACE_NEW, &self.history.write())
    }
}
impl State {
    /// Holt den Verlauf dieses Benutzers beim ersten Mal vom Datenträger. Lässt er sich nicht lesen, wird auch nichts überschrieben.
    fn user(&mut self, id: u32) -> Result<&mut User, Status> {
        let at = match self.users.iter().position(|user| user.id == id) {
            Some(at) => at,
            None => {
                let history = match fat::open(&place(id).encode_utf16().collect::<Vec<_>>()).and_then(|file| file.load()) {
                    // Ist er beschädigt, fängt er neu an.
                    Ok(bytes) => History::read(&bytes).unwrap_or_default(),
                    Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) => History::default(),
                    Err(status) => return Err(status),
                };
                self.users.push(User { id, history, changed: None });
                self.users.len() - 1
            }
        };
        Ok(&mut self.users[at])
    }
    /// Holt ab, was seit dem letzten Mal gezählt wurde.
    fn collect(&mut self) {
        if self.owners.is_empty() {
            return;
        }
        let (now, zone) = (minute(), zone());
        for moved in network::meter(|meter| meter.take()).unwrap_or_default() {
            let Some(owner) = self.owners.iter().find(|owner| owner.process == moved.owner) else { continue };
            let Some(user) = self.users.iter_mut().find(|user| user.id == owner.user) else { continue };
            user.history.add(now, &owner.path, &moved.name, moved.ip, moved.moved);
            user.touch();
            if user.history.is_full() {
                user.history.tidy(now, zone);
            }
        }
    }
    fn watch(&mut self, process: u32, user: u32, path: String) {
        // Ist er schon zu Ende, käme niemand mehr und räumte auf. Sonst wartet sein Ende auf unsere Sperre.
        if self.owners.iter().any(|owner| owner.process == process) || !firewall::knows(process) {
            return;
        }
        self.owners.push(Owner { process, user, path });
        network::meter(|meter| meter.watch(process));
        if !self.runs {
            self.runs = scheduler::spawn("Netzwerkverlauf", NORMAL, keep).is_some();
        }
        WAKE.signal();
    }
    fn unwatch(&mut self, wanted: impl Fn(&Owner) -> bool) {
        self.owners.retain(|owner| {
            let gone = wanted(owner);
            if gone {
                network::meter(|meter| meter.unwatch(owner.process));
            }
            !gone
        });
    }
}
/// Sammelt ein und speichert. Ohne Programme im Netz schläft der Thread.
fn keep() {
    loop {
        let idle = {
            let state = STATE.lock();
            state.owners.is_empty() && state.users.iter().all(|user| user.changed.is_none())
        };
        WAKE.wait(if idle { FOREVER } else { time::now() + COLLECT });
        let mut state = STATE.lock();
        state.collect();
        for user in &mut state.users {
            if user.changed.is_some_and(|since| time::now() >= since + SAVE) {
                let _ = user.save(); // Ein schreibgeschützter Datenträger merkt sich nichts.
            }
        }
    }
}

/// Dieser Prozess durfte eben ins Netz oder nicht. `first`: Über sein Programm war bis dahin nichts bekannt, so viele Minuten nach 1601.
pub fn asked(process: &Process, path: &str, first: Option<u32>, allowed: bool) {
    // Was dem System gehört, steht in keinem Verlauf.
    let Some(id) = process.token.user.account_id().filter(|&id| accounts::name_of(id).is_some()) else { return };
    let mut state = STATE.lock();
    let Ok(user) = state.user(id) else { return };
    if !user.history.on {
        return;
    }
    if let Some(time) = first {
        user.history.first(time, path, allowed);
        user.touch();
    }
    state.watch(process.id, id, path.into());
}
pub fn now() -> u32 {
    minute()
}
/// Der Prozess ist zu Ende. Was er bis zuletzt übertragen hat, zählt noch.
pub fn ended(process: u32) {
    let mut state = STATE.lock();
    if state.owners.iter().any(|owner| owner.process == process) {
        state.collect();
        state.unwatch(|owner| owner.process == process);
    }
}
/// Der Benutzer hat sich abgemeldet.
pub fn left(id: u32) {
    let mut state = STATE.lock();
    state.collect();
    if let Some(user) = state.users.iter_mut().find(|user| user.id == id && user.changed.is_some()) {
        let _ = user.save();
    }
    if !state.owners.iter().any(|owner| owner.user == id) {
        state.users.retain(|user| user.id != id);
    }
}
/// Der PC geht aus.
pub fn shut_down() {
    let mut state = STATE.lock();
    state.collect();
    for user in state.users.iter_mut().filter(|user| user.changed.is_some()) {
        if let Err(status) = user.save() {
            println!("Netzwerkverlauf: {}", status.text());
        }
    }
}
/// Das Konto gibt es nicht mehr.
pub fn forget(id: u32) -> Result<(), Status> {
    let mut state = STATE.lock();
    state.unwatch(|owner| owner.user == id);
    state.users.retain(|user| user.id != id);
    fat::discard(&place(id))
}

/// Nur die Einstellungen, und nur für ihren eigenen Benutzer
fn caller(process: &Process) -> Result<u32, Status> {
    process.token.user.account_id().filter(|_| firewall::is_settings(process)).ok_or(Status::ACCESS_DENIED)
}
/// Der ganze Verlauf des Benutzers, dem dieser Prozess gehört, in der Form von `netz::history`
pub fn query(process: &Process) -> Result<Vec<u8>, Status> {
    let id = caller(process)?;
    let mut state = STATE.lock();
    state.collect();
    let history = &mut state.user(id)?.history;
    history.tidy(minute(), zone());
    Ok(history.write())
}
pub fn change(process: &Process, action: u32) -> Result<(), Status> {
    let id = caller(process)?;
    let mut state = STATE.lock();
    state.collect();
    let history = &mut state.user(id)?.history;
    match action {
        HISTORY_OFF | HISTORY_ON => history.on = action == HISTORY_ON,
        HISTORY_CLEAR => history.clear(),
        HISTORY_WEEK => history.keep = Keep::Week,
        HISTORY_MONTH => history.keep = Keep::Month,
        HISTORY_YEAR => history.keep = Keep::Year,
        _ => return Err(Status::INVALID_PARAMETER),
    }
    match action {
        HISTORY_OFF => state.unwatch(|owner| owner.user == id),
        // Auch was schon läuft
        HISTORY_ON => firewall::running_of(id).into_iter().for_each(|(process, path)| state.watch(process, id, path)),
        _ => {}
    }
    state.user(id)?.save()
}

/// `mine` und `theirs` sind die Einstellungen zweier Benutzer, `other` ist ein anderes Programm des ersten.
#[cfg(feature = "selftest")]
pub fn test(mine: &Process, theirs: &Process, other: &Process) {
    use crate::security::Token;
    let [id, second] = [mine, theirs].map(|process| process.token.user.account_id().unwrap());
    assert!(id != second);
    let read = |process: &Process| History::read(&query(process).unwrap()).unwrap();
    for (process, path) in [(mine, "eins"), (theirs, "zwei")] {
        change(process, HISTORY_CLEAR).unwrap();
        let mut state = STATE.lock();
        let user = state.user(process.token.user.account_id().unwrap()).unwrap();
        user.history.add(minute(), path, "example.com", 7, [5, 3]);
        user.history.first(minute(), path, true);
        user.save().unwrap();
    }
    // Jeder sieht nur seinen, und nur in den Einstellungen.
    for (process, path) in [(mine, "eins"), (theirs, "zwei")] {
        let history = read(process);
        assert!(history.on && history.keep == Keep::Month && history.programs == ["", path] && history.firsts.len() == 1);
    }
    assert!(query(other) == Err(Status::ACCESS_DENIED));
    for action in [HISTORY_OFF, HISTORY_ON, HISTORY_CLEAR, HISTORY_WEEK, HISTORY_MONTH, HISTORY_YEAR, 99] {
        assert!(change(other, action) == Err(Status::ACCESS_DENIED));
    }
    assert!(change(mine, 99) == Err(Status::INVALID_PARAMETER));
    // An die Dateien kommt niemand.
    let wide = |path: &str| path.encode_utf16().collect::<Vec<u16>>();
    for who in [&mine.token, &Token::admin().into(), &Token::system().into()] {
        for path in [place(id), place(second), PLACE_NEW.into()] {
            assert!(fat::open_as(&wide(&path), Some(who), &fat::Request::reading()).is_err(), "{path} lässt sich öffnen");
        }
    }
    // Löschen trifft nur den eigenen, Abschalten auch, und beides überlebt den Neustart.
    change(mine, HISTORY_CLEAR).unwrap();
    change(mine, HISTORY_OFF).unwrap();
    change(mine, HISTORY_YEAR).unwrap();
    STATE.lock().users.clear();
    assert!(read(mine) == History { on: false, keep: Keep::Year, ..History::default() });
    assert!(read(theirs).on && read(theirs).cells.len() == 1);
    // Ist er aus, bleibt nichts hängen.
    asked(mine, "eins", Some(minute()), true);
    assert!(read(mine).firsts.is_empty() && STATE.lock().owners.is_empty());
    change(mine, HISTORY_ON).unwrap();
    asked(mine, "eins", Some(minute()), false);
    assert!(read(mine).firsts.len() == 1);
    for id in [id, second] {
        forget(id).unwrap();
        assert!(fat::open(&wide(&place(id))).is_err());
    }
    // Was es kostet, einen vollen Verlauf aufzuräumen und zu schreiben
    let mut full = History::default();
    (0..8000).for_each(|at| full.add(minute() - at % 50, "voll", "", u128::from(at / 50), [1 << 20, 1 << 10]));
    let start = time::now();
    full.tidy(minute(), zone());
    let bytes = full.write();
    println!("Netzwerkverlauf: OK, {} Einträge aufräumen und schreiben {} µs, {} KiB", full.cells.len(), (time::now() - start) / 1000, bytes.len() / 1024);
}
