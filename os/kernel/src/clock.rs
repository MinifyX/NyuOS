// SPDX-License-Identifier: GPL-2.0-or-later
//! Einstellungen der Uhr und der Abgleich mit Zeitservern.
//!
//! Der Abgleich läuft im Kernel, weil sonst ein Programm die Uhr stellen dürfen müsste. Die Antworten liest die Kiste `netz`.
//!
//! Wenn ein Server es kann, sind sie unterschrieben (NTS, Kiste `nts`). Die Schlüssel dafür holt ein eigenes Programm im Container, damit
//! TLS und Zertifikate nicht im Kernel gelesen werden. Es kann dem Kernel nur Schlüssel geben, nicht die Uhr stellen.
use crate::{desktop, events, fat, firewall, helper, network, println, process::Process, random, scheduler::{self, Event, Mutex, FOREVER, NORMAL}, security, time::{self, SystemTime, SECOND}};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use netz::{dns, ntp::{self, Sample, Trust}, Address};
use nts::{Deal, Dice, Report};
use nt::{clock::*, zone::{DEFAULT, PLACES}, Status};

const PLACE: &str = r"C:\Windows\Uhr.txt";
const PLACE_NEW: &str = r"C:\Windows\Uhr.neu";
const HOUR: u64 = 3600 * SECOND;
/// So oft im Normalfall. Mehr brauchen die Server nicht zu ertragen.
const PERIOD: u64 = 6 * HOUR;
/// Nach einem Fehlschlag, danach jedes Mal doppelt so lang bis `HOUR`
const FIRST: u64 = 4 * SECOND;
/// So lange darf eine einzelne Antwort dauern.
const PATIENCE: u64 = 3 * SECOND / 2;
/// So lange darf das Programm brauchen, das die Schlüssel holt.
const HELP: u64 = 8 * SECOND;

struct State {
    zone: usize,
    automatic: bool,
    servers: String,
    last: u64,
    corrected: i64,
    secured: bool,
    /// Gilt für `servers`, nur die letzte gesicherte Zeit gilt immer.
    trust: Trust,
    state: u32,
    /// Zählt bei jeder Änderung weiter. Ein Abgleich, der vorher anfing, gilt dann nicht mehr.
    round: u32,
    /// Steht schon im Ereignisprotokoll, dass es nicht klappt?
    told: bool,
}
static STATE: Mutex<State> = Mutex::new(State { zone: DEFAULT, automatic: false, servers: String::new(), last: 0, corrected: 0, secured: false,
    trust: Trust { worked: false, sure: false, floor: 0, moved: 0 },
    state: SYNC_NEVER, round: 0, told: false });
static WAKE: Event = Event::new(false);
/// „Jetzt abgleichen“: Der nächste Abgleich stellt die Uhr sofort ganz richtig.
static BY_HAND: AtomicBool = AtomicBool::new(false);
/// Vom Startmedium aus gehört der PC jemand anderem. Seine Uhr bleibt dann, wie sie ist.
static HARDWARE: AtomicBool = AtomicBool::new(false);

/// Läuft, sobald der Datenträger da ist: Erst mit der Zeitzone steht fest, was die Hardware-Uhr meint.
pub fn init(own_disk: bool) {
    HARDWARE.store(own_disk, Relaxed);
    let wide: Vec<u16> = PLACE.encode_utf16().collect();
    let text = match fat::open(&wide).and_then(|file| file.load()) {
        Ok(text) => text,
        Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) => Vec::new(),
        // Vielleicht hatte der Benutzer den Abgleich abgeschaltet, also bleibt er aus.
        Err(status) => {
            println!("Einstellungen der Uhr nicht lesbar: {}", status.text());
            b"Abgleich nein".to_vec()
        }
    };
    let mut state = STATE.lock();
    (state.automatic, state.servers) = (true, SERVERS[0].1.into());
    for (word, value) in core::str::from_utf8(&text).unwrap_or("").lines().filter_map(|line| line.split_once(' ')) {
        match word {
            "Zeitzone" => state.zone = PLACES.iter().position(|place| place.key == value).unwrap_or(state.zone),
            "Abgleich" => state.automatic = value == "ja",
            "Server" if ntp::servers(value).is_some() => state.servers = value.into(),
            // Unsinn zählt nicht, sonst käme die Uhr davon nie wieder los.
            "Gesichert" => state.trust.floor = value.parse().ok().filter(|time| TIMES.contains(time)).unwrap_or(0),
            "Unterschrift" => state.trust.worked = value == "ja",
            _ => {}
        }
    }
    time::set_zone(state.zone);
    time::read_again();
    drop(state);
    scheduler::spawn("Zeitabgleich", NORMAL, run);
}
fn save(state: &State) -> Result<(), Status> {
    let word = |yes| if yes { "ja" } else { "nein" };
    let text = format!("Zeitzone {}\nAbgleich {}\nServer {}\nGesichert {}\nUnterschrift {}\n", PLACES[state.zone].key, word(state.automatic), state.servers,
        state.trust.floor, word(state.trust.worked));
    fat::replace(PLACE, PLACE_NEW, text.as_bytes())
}

pub fn info() -> ClockInfo {
    let state = STATE.lock();
    let mut servers = [0; 256];
    servers[..state.servers.len()].copy_from_slice(state.servers.as_bytes());
    ClockInfo { zone: state.zone as u32, automatic: state.automatic.into(), last: state.last, corrected: state.corrected, state: state.state,
        length: state.servers.len() as u32, secured: state.secured.into(), reserved: 0, servers }
}
/// Dass die Uhr stimmt, ist eine Frage der Sicherheit: Daran hängt, ob Zertifikate gelten. Ändern dürfen sie nur die Einstellungen.
pub fn change(caller: &Process, action: u32, value: u64, text: &str) -> Result<(), Status> {
    if !firewall::is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    let mut state = STATE.lock();
    match action {
        CLOCK_ZONE => {
            state.zone = usize::try_from(value).ok().filter(|&at| at < PLACES.len()).ok_or(Status::INVALID_PARAMETER)?;
            time::set_zone(state.zone);
            desktop::show_time();
            store();
        }
        CLOCK_AUTOMATIC if value < 2 => state.automatic = value == 1,
        CLOCK_SERVERS => {
            ntp::servers(text).ok_or(Status::INVALID_PARAMETER)?;
            if state.servers != text {
                state.servers = text.into();
                // Die neuen können es vielleicht nicht.
                state.trust = Trust { floor: state.trust.floor, ..Trust::default() };
            }
        }
        CLOCK_SYNC if state.automatic => {
            drop(state);
            BY_HAND.store(true, Relaxed);
            WAKE.signal();
            return Ok(());
        }
        CLOCK_TIME if !state.automatic && TIMES.contains(&value) => {
            let by = value.wrapping_sub(SystemTime::now().0) as i64;
            time::correct(by, true);
            events::add(events::SYSTEM, events::INFORMATION, events::kind::CLOCK_SET, Some(&caller.token), alloc::vec![format!("{}", by / 10_000)]);
            state.round = state.round.wrapping_add(1);
            desktop::show_time();
            store();
            // Wer sie selbst stellt, hat recht, auch wenn das vor der letzten gesicherten Zeit liegt.
            state.trust.moved = 0;
            if state.trust.is_past(value) {
                state.trust.floor = 0;
                return save(&state);
            }
            return Ok(());
        }
        _ => return Err(Status::INVALID_PARAMETER),
    }
    if action != CLOCK_ZONE {
        state.round = state.round.wrapping_add(1);
        state.state = SYNC_NEVER;
    }
    let saved = save(&state);
    drop(state);
    if action != CLOCK_ZONE {
        WAKE.signal();
    }
    saved
}
/// Es gibt jetzt ein Netz.
pub fn connected() {
    WAKE.set();
}
/// Das Internet antwortet wieder. Was vorhin nicht ging, muss nicht noch eine Stunde warten.
pub fn reachable() {
    if STATE.lock().state == SYNC_FAILED {
        WAKE.signal();
    }
}
/// Stößt etwas an, worauf das Internet antworten müsste: Fragt die ersten beiden Zeitserver, ohne die Uhr zu stellen. `false`: Der Benutzer will keinen
/// Abgleich, dann fragt hier auch niemand.
pub fn knock() -> bool {
    let (automatic, servers) = {
        let state = STATE.lock();
        (state.automatic, state.servers.clone())
    };
    automatic && {
        servers.split(' ').take(2).any(|name| resolve(name).is_some_and(|ip| ask_once(1, || plain(ip)).is_some()));
        true
    }
}
/// Stellt die Hardware-Uhr, damit es nach dem nächsten Start gleich stimmt.
fn store() {
    if HARDWARE.load(Relaxed) {
        time::write_hardware();
    }
}

fn run() {
    let mut deals = Deals::default();
    let (mut due, mut pause, mut shift) = (0, FIRST, time::zone().minutes(SystemTime::now().0));
    loop {
        // Mehrere Signale bis hierher sind ein einziger Auftrag. Verloren gehen darf keines, sonst schläft er womöglich ewig.
        if WAKE.reset() {
            (due, pause) = (0, FIRST);
        }
        let (automatic, servers, round, trust) = {
            let state = STATE.lock();
            (state.automatic, state.servers.clone(), state.round, state.trust)
        };
        if automatic && time::now() >= due {
            let by_hand = BY_HAND.swap(false, Relaxed);
            let ready = !network::name_servers().is_empty();
            STATE.lock().state = if ready { SYNC_RUNNING } else { SYNC_NO_NETWORK };
            let result = if ready { deals.ask(&servers, &trust) } else { None };
            due = if !ready {
                FOREVER // `connected` weckt uns.
            } else if finish(round, result, &servers, by_hand, deals.worked) {
                pause = FIRST;
                // Nicht alle Rechner sollen im selben Augenblick fragen.
                time::now() + PERIOD + random::next() % HOUR
            } else {
                pause = (2 * pause).min(HOUR);
                time::now() + pause
            };
        }
        // Zwischen Sommer und Winter springt die Ortszeit und mit ihr die Hardware-Uhr.
        let now = time::zone().minutes(SystemTime::now().0);
        if core::mem::replace(&mut shift, now) != now {
            store();
        }
        if WAKE.wait(due.min(time::now() + HOUR)) {
            (due, pause) = (0, FIRST);
        }
    }
}
fn finish(round: u32, result: Option<Found>, servers: &str, by_hand: bool, worked: bool) -> bool {
    let mut state = STATE.lock();
    if state.round != round {
        return false; // Inzwischen gilt etwas anderes, und `WAKE` ist gesetzt.
    }
    state.trust.worked |= worked;
    let now = SystemTime::now().0;
    let fine = result.filter(|Found { sample, secured, .. }| TIMES.contains(&now.wrapping_add_signed(sample.behind)) && (*secured || state.trust.allows(now, sample.behind, by_hand)));
    let Some(Found { sample, at, secured }) = fine else {
        // Nur einmal, bis es wieder klappt. Ohne Netz stünde sonst nichts anderes mehr im Protokoll.
        if !core::mem::replace(&mut state.told, true) {
            events::add(events::SYSTEM, events::WARNING, events::kind::CLOCK_FAILED, None, Vec::new());
        }
        state.state = SYNC_FAILED;
        return false;
    };
    // Direkt nach dem Start zählt die Hardware-Uhr nur ganze Sekunden, da lohnt Schonen auch nicht.
    if time::correct(sample.behind, by_hand || state.last == 0) {
        desktop::show_time();
    }
    // Ins Protokoll nur beim ersten Mal, die Konsole gehört dem Benutzer.
    if state.last == 0 {
        crate::console::log(format_args!("Zeitabgleich mit {}{}: {} ms\n", servers.split(' ').nth(at).unwrap_or(""), if secured { ", gesichert" } else { "" }, sample.behind / 10_000));
    }
    // Kleine Schritte gehören zum Alltag.
    if state.last == 0 || sample.behind.unsigned_abs() > 20_000_000 {
        events::add(events::SYSTEM, events::INFORMATION, events::kind::CLOCK_SYNCED, None, alloc::vec![format!("{}", sample.behind / 10_000)]);
    }
    state.told = false;
    (state.last, state.corrected, state.secured, state.state) = (SystemTime::now().0, sample.behind, secured, SYNC_DONE);
    let now = now.saturating_add_signed(sample.behind);
    state.trust.corrected(now, sample.behind, secured);
    if secured {
        if let Err(status) = save(&state) {
            println!("Einstellungen der Uhr nicht gespeichert: {}", status.text());
        }
    }
    store();
    true
}

/// Worauf sich die Server geeinigt haben, von welchem die Messung stammt und ob sie unterschrieben war
struct Found {
    sample: Sample,
    at: usize,
    secured: bool,
}
/// Abmachungen mit den Zeitservern. Sie halten bis zum Ausschalten.
#[derive(Default)]
struct Deals {
    servers: String,
    /// Zu welchem Namen in `servers`
    all: Vec<(usize, Deal)>,
    /// Mit diesen Servern ging es schon einmal gesichert.
    worked: bool,
}
impl Deals {
    fn ask(&mut self, servers: &str, trust: &Trust) -> Option<Found> {
        if self.servers != servers {
            *self = Deals { servers: servers.into(), ..Deals::default() };
        }
        self.all.retain(|(_, deal)| !deal.cookies.is_empty());
        let now = SystemTime::now().0;
        let mut plain = None;
        if self.fetch(now) && self.all.is_empty() {
            // Nach unserer Uhr gilt kein Zertifikat. Die ungesicherte Zeit ist dann ein Vorschlag, den die gesicherte bestätigen muss.
            // Vor der letzten gesicherten Zeit nicht: Dort gälten auch Zertifikate wieder, die längst abgelaufen und vielleicht gestohlen sind.
            let guess = ask_plain(servers).filter(|(sample, _)| !trust.is_past(now.saturating_add_signed(sample.behind)));
            self.fetch(now.saturating_add_signed(guess.as_ref()?.0.behind));
            plain = Some(guess);
        }
        let mut found = Vec::new();
        for (at, deal) in &mut self.all {
            let host = if deal.server.is_empty() { servers.split(' ').nth(*at).unwrap_or("") } else { &deal.server };
            match resolve(host).and_then(|ip| ask_secured(ip, deal)) {
                Some(sample) => found.push((sample, *at)),
                // Beim nächsten Mal mit neuen Schlüsseln
                None => deal.cookies.clear(),
            }
        }
        if !found.is_empty() {
            self.worked = true;
            // Sind sie sich uneins, gilt nichts. Auf Antworten ohne Unterschrift auszuweichen wäre schlechter.
            return pick(found).map(|(sample, at)| Found { sample, at, secured: true });
        }
        let (sample, at) = plain.unwrap_or_else(|| ask_plain(servers))?;
        Some(Found { sample, at, secured: false })
    }
    /// Holt Schlüssel für alle, mit denen es noch keine Abmachung gibt. `true`: Bei einem lag es nur an der Uhrzeit.
    fn fetch(&mut self, now: u64) -> bool {
        let names: Vec<(usize, &str)> = self.servers.split(' ').enumerate().filter(|(at, _)| self.all.iter().all(|one| one.0 != *at)).collect();
        if names.is_empty() {
            return false;
        }
        let list = names.iter().map(|one| one.1).collect::<Vec<_>>().join(" ");
        let reports = match security::Token::fetching().and_then(|token| {
            helper::run("zeitabgleich", format!("{} {list}", (now / 10_000_000).saturating_sub(11_644_473_600)).as_bytes(), token, HELP, 1 << 16, true)
        }) {
            Ok(bytes) => nts::read_reports(&bytes),
            Err(status) => {
                println!("Gesicherter Zeitabgleich: {}", status.text());
                return false;
            }
        };
        let mut late = false;
        for (at, report) in reports {
            match (names.get(at), report) {
                (Some(&(at, _)), Report::Deal(deal)) if self.all.iter().all(|one| one.0 != at) => self.all.push((at, deal)),
                (Some(_), Report::Time) => late = true,
                _ => {}
            }
        }
        late
    }
}
/// Fragt alle der Reihe nach, ohne Unterschrift.
fn ask_plain(servers: &str) -> Option<(Sample, usize)> {
    pick(servers.split(' ').enumerate().filter_map(|(at, name)| Some((ask(resolve(name)?)?, at))).collect())
}
fn pick(found: Vec<(Sample, usize)>) -> Option<(Sample, usize)> {
    let samples: Vec<Sample> = found.iter().map(|one| one.0).collect();
    let best = ntp::agree(&samples)?;
    found.into_iter().find(|one| one.0 == best)
}
/// Erst nach IPv4 fragen, ohne Antwort oder ohne Weg dorthin nach IPv6
fn resolve(name: &str) -> Option<u128> {
    let ways = network::ways();
    [false, true].into_iter().filter(|&six| ways[usize::from(six)]).find_map(|six| resolve_as(name, six))
}
fn resolve_as(name: &str, six: bool) -> Option<u128> {
    let servers = network::name_servers();
    for &server in servers.iter().cycle().take(2 * servers.len()) {
        let id = random::next() as u16;
        let heard = network::ask(Address { ip: server, port: 53 }, &dns::question(id, name, six)?, time::now() + PATIENCE,
            |bytes| dns::answer(id, name, six, bytes));
        match heard {
            // Eine Adresse aus dem eigenen Rechner oder für alle ist kein Zeitserver.
            Some(dns::Answer::Found(all)) => return all.into_iter().find(|&ip| netz::wire::is_host(ip)),
            Some(dns::Answer::Unknown | dns::Answer::Empty) => return None,
            Some(dns::Answer::Failed) | None => {}
        }
    }
    None
}
/// Mehrmals, denn unterwegs wartet mal die Frage, mal die Antwort. Am genauesten ist, was am kürzesten gedauert hat.
fn best(mut once: impl FnMut(usize) -> Option<Sample>) -> Option<Sample> {
    const ROUNDS: usize = 3;
    let first = once(2)?;
    (1..ROUNDS).map_while(|_| once(1)).chain([first]).min_by_key(|sample| sample.delay)
}
fn ask(ip: u128) -> Option<Sample> {
    best(|tries| ask_once(tries, || plain(ip)))
}
/// Frage ohne Unterschrift, und wie sich die Antwort liest
fn plain(ip: u128) -> Option<(Address, Vec<u8>, impl FnMut(&[u8]) -> Option<ntp::Answer>)> {
    let number = random::next();
    Some((Address { ip, port: ntp::PORT }, ntp::question(number).to_vec(), move |bytes: &[u8]| ntp::answer(number, bytes)))
}
fn ask_secured(ip: u128, deal: &mut Deal) -> Option<Sample> {
    // Gefragt und gelesen wird nie zugleich.
    let deal = core::cell::RefCell::new(deal);
    best(|tries| ask_once(tries, || {
        let word = |at: usize, dice: &[u64; 6]| dice[at].to_ne_bytes();
        let dice: [u64; 6] = core::array::from_fn(|_| random::next());
        let dice = Dice { number: random::next(), unique: core::array::from_fn(|at| word(at / 8, &dice)[at % 8]), nonce: core::array::from_fn(|at| word(4 + at / 8, &dice)[at % 8]) };
        let (port, question) = {
            let mut deal = deal.borrow_mut();
            (deal.port, deal.question(&dice)?)
        };
        let deal = &deal;
        Some((Address { ip, port }, question, move |bytes: &[u8]| deal.borrow_mut().answer(&dice, bytes)))
    }))
}
/// `ask` liefert jedes Mal eine neue Frage und wie sich die Antwort darauf liest.
fn ask_once<R: FnMut(&[u8]) -> Option<ntp::Answer>>(tries: usize, mut ask: impl FnMut() -> Option<(Address, Vec<u8>, R)>) -> Option<Sample> {
    (0..tries).find_map(|_| {
        let (to, question, mut read) = ask()?;
        let asked = SystemTime::now().0;
        let answer = network::ask(to, &question, time::now() + PATIENCE, |bytes| {
            let heard = SystemTime::now().0;
            read(bytes).map(|answer| (answer, heard))
        });
        match answer? {
            (ntp::Answer::Time(received, sent), heard) => Some(ntp::sample(asked, received, sent, heard)),
            _ => Some(None), // Er will nicht, also nicht noch einmal fragen.
        }
    })?
}
