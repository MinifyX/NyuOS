// SPDX-License-Identifier: GPL-2.0-or-later
//! Netzwerk der Programme. Pakete und Regeln macht die Kiste `netz`, hier kommen Karte, Uhr und wartende Programme dazu.
//!
//! Erst steht die Firewall, dann geht die Karte an. Ohne Karte können Programme trotzdem untereinander reden.
use crate::{adapter, clock, desktop, devices, firewall, identity, intel::Intel, println, process::Process, random, scheduler::{self, Event, Mutex, INTERACTIVE},
    memory::frames, time::{self, MILLISECOND}, virtio, watch};
use alloc::{boxed::Box, collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use crate::security::Reach;
use netz::{agent::Target, filter::{Blocked, Defaults, Filter}, identity::Choice, manual::Manual, v4, firewall::Permission, wire::{is_private, Mac, FRAME}, Address, Error, Family, Id, Kind, Stack, CONNECTED, DATA, FAILED, FINISHED, INCOMING, READABLE, UNOPENED, WRITABLE};
use nt::{net::*, Status};

pub mod afd;
pub mod line;
pub mod requests;

/// Mehr Rahmen am Stück nicht, damit zwischendurch auch Programme drankommen.
const AT_ONCE: usize = 64;
/// So viele Threads warten höchstens gleichzeitig auf denselben Anschluss.
const MOST_WATCHERS: usize = 64;
/// Nach so vielen vollen Runden hintereinander bekommen erst die Programme wieder Zeit, sonst hielte eine Paketflut sie an.
const MOST_ROUNDS: u32 = 8;
/// So viele freie Seiten lässt das Netzwerk den Programmen. Der Vorrat des Kernels kommt noch dazu.
const SPARE_PAGES: usize = 1024;

/// Eine Netzwerkkarte schickt und holt nur fertige Rahmen. Was darin steht, prüft der Paketstapel.
pub trait Card: Send {
    fn name(&self) -> &'static str;
    /// Kennung wie im Geräte-Manager
    fn key(&self) -> u64;
    /// Die Adresse, mit der sie gebaut wurde
    fn mac(&self) -> Mac;
    /// Was an eine Adresse geht, die nicht ihre ist, lässt eine Karte weg. Deshalb muss sie eine andere kennen.
    fn listen_to(&mut self, mac: Mac);
    /// Steckt ein Kabel, und ist am anderen Ende jemand?
    fn cable(&mut self) -> bool;
    /// Der Interrupt ist angekommen, danach wird nachgesehen.
    fn acknowledge(&mut self) {}
    fn receive(&mut self, into: &mut [u8; FRAME]) -> Option<usize>;
    fn can_send(&mut self) -> bool;
    /// Nur nach `can_send`
    fn send(&mut self, frame: &[u8]);
}
fn find_card() -> Option<Box<dyn Card>> {
    if let Some(card) = virtio::net::Card::find() {
        return Some(Box::new(card));
    }
    Some(Box::new(Intel::find()?))
}

struct Net {
    stack: Stack,
    card: Option<Box<dyn Card>>,
    buffer: Box<[u8; FRAME]>,
    sockets: BTreeMap<Id, Entry>,
    /// Spätestens dann sieht der Netzwerk-Thread wieder nach.
    next: u64,
    /// Gab es zuletzt einen Nameserver?
    connected: bool,
    /// Router des Netzes und wie es sich nennt, siehe `Stack::place`
    place: Option<(Mac, String)>,
    /// Gelten neue Werte nur auf Probe?
    tries: bool,
    /// Seit wann es diese Adresse hat
    since: Option<(u32, u64)>,
    /// Ist die Karte eingeschaltet, siehe `devices`?
    power: bool,
    /// Will der Benutzer ins Netz? Getrennt wird es, ohne das Kabel zu ziehen.
    wanted: bool,
    /// Steckt ein Kabel? Einmal nachzusehen reicht dafür nicht, beim Aushandeln fällt die Leitung kurz aus.
    cable: bool,
    doubt: bool,
    /// Seit wann eine Leitung da ist
    line_since: u64,
    /// Von diesen Nameservern weiß der Wächter schon.
    told_names: [u32; 2],
    /// Auf diese Adresse hört die Karte.
    heard: Option<Mac>,
    /// Zum wievielten Mal sie da ist
    lines: u32,
    requests: requests::Requests,
}
#[derive(Default)]
struct Entry {
    /// Threads in `poll`
    watchers: Vec<Arc<Event>>,
    watch: Option<Watch>,
    /// Das Programm hat selbst eine Verbindung begonnen, sonst gibt es kein `EVENT_CONNECT`.
    connects: bool,
    waiting: requests::Waiting,
}
/// Für `WSAEventSelect`: setzt ein Ereignis des Programms, jedes Mal nur einmal, bis das Programm darauf reagiert hat.
struct Watch {
    event: Arc<Event>,
    mask: u32,
    ready: u32,
    happened: u32,
}
static NET: Mutex<Option<Net>> = Mutex::new(None);
static WAKE: Event = Event::new(false);

fn now() -> u64 {
    time::now() / MILLISECOND
}
pub fn interrupt() {
    WAKE.set();
    scheduler::tick();
}

pub fn init() {
    firewall::init();
    crate::hearing::init();
    let mut card = find_card();
    println!("Netzwerkkarte: {}", card.as_ref().map_or(String::from("nicht gefunden"), |card| alloc::format!("bereit, {}", card.name())));
    let mac = card.as_ref().map_or([2, 0, 0, 0, 0, 1], |card| card.mac());
    let power = card.as_ref().is_none_or(|card| !devices::is_off(card.key()));
    let (wanted, cable) = (card.is_some() && power, card.as_mut().is_some_and(|card| card.cable()));
    identity::init(mac);
    let mut stack = Stack::new(mac, || random::next() as u32, false);
    if let Some(first) = adapter::init() {
        let _ = stack.set_manual(Some(first), false, now()); // Schon beim Lesen geprüft
    }
    stack.called = crate::computer::name();
    let has_card = card.is_some();
    stack.plenty = || frames::user_pages() > SPARE_PAGES;
    *NET.lock() = Some(Net { stack, card, buffer: Box::new([0; FRAME]), sockets: BTreeMap::new(), next: 0, connected: false, place: None, tries: false, since: None, power, wanted, cable, doubt: false, line_since: now(), told_names: [0; 2], heard: None, lines: 0,
        requests: requests::Requests::default() });
    firewall::apply();
    let _ = with(Net::settle);
    let started = scheduler::spawn("Netzwerk", INTERACTIVE, || {
        let mut rounds = 0;
        loop {
            let next = with(|net| {
                if let Some(card) = &mut net.card {
                    card.acknowledge();
                }
                net.work()
            }).unwrap_or(u64::MAX);
            rounds = if next <= now() { rounds + 1 } else { 0 };
            if rounds >= MOST_ROUNDS {
                rounds = 0;
                scheduler::sleep_until(time::now() + MILLISECOND);
            }
            WAKE.wait(next.saturating_mul(MILLISECOND));
        }
    });
    if started.is_none() || !requests::init() {
        *NET.lock() = None;
    }
    if has_card {
        scheduler::spawn("Internet", scheduler::NORMAL, watch);
    }
}
fn with<T>(work: impl FnOnce(&mut Net) -> T) -> Result<T, Status> {
    NET.lock().as_mut().map(work).ok_or(Status::NETWORK_UNREACHABLE)
}

/// Wie es dem Netz geht
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Health {
    #[default]
    NoCard,
    /// Die Karte ist ausgeschaltet.
    PowerOff,
    /// Der Benutzer hat getrennt.
    LineOff,
    NoCable,
    /// Eine Adresse fehlt noch.
    Connecting,
    /// Es kam auch nach einer Weile keine.
    NoAddress,
    /// Verbunden. Ob dahinter das Internet liegt, ist noch nicht belegt.
    Connected,
    Online,
    /// Verbunden, aber das Internet antwortet nicht.
    Offline,
}
static HEALTH: Mutex<Health> = Mutex::new(Health::NoCard);
pub fn health() -> Health {
    *HEALTH.lock()
}
/// So lange darf es dauern, bis eine Adresse da ist.
const ADDRESS_TIME: u64 = 20_000;
/// So lange nach dem Verbinden kommt von selbst etwas, meist der Zeitabgleich.
const OWN_TIME: u64 = 8000;
/// Ohne Nachfrage gilt das Internet erst nach so langer Stille als weg.
const SILENCE: u64 = 20_000;
/// So oft wird nachgefragt, solange es nicht antwortet: erst nach 15 Sekunden, dann seltener.
const PAUSES: (u64, u64) = (15_000, 60_000);

/// Sieht nach, ob ein Kabel steckt und das Internet antwortet. Pakete schickt er nur im Zweifel, und nur an die Zeitserver, die ohnehin gefragt werden.
fn watch() {
    let (mut due, mut pause, mut online) = (0, PAUSES.0, None);
    loop {
        let Ok((health, answers, since)) = with(|net| {
            net.feel_cable();
            let now = now();
            let answers = net.stack.outside;
            (net.condition(now), answers, net.since.map_or(net.line_since, |since| since.1 / MILLISECOND))
        }) else { return };
        let mut health = health;
        if health == Health::Connected {
            let now = now();
            match answers.answers(now) {
                Some(true) => (online, pause) = (Some(true), PAUSES.0),
                None if now < since + OWN_TIME => online = None,
                _ if now < due => {}
                _ => {
                    let asked = clock::knock();
                    let after = with(|net| net.stack.outside).unwrap_or_default();
                    if after.heard.is_some_and(|heard| heard >= now) {
                        (online, due) = (Some(true), self::now() + PAUSES.1);
                    } else if asked {
                        (online, due) = (Some(false), self::now() + pause);
                        pause = (2 * pause).min(PAUSES.1);
                    } else if after.waiting.is_some_and(|waiting| now >= waiting + SILENCE) {
                        online = Some(false);
                    }
                }
            }
            health = match online { Some(true) => Health::Online, Some(false) => Health::Offline, None => Health::Connected };
        } else {
            (due, pause, online) = (0, PAUSES.0, None);
        }
        let before = core::mem::replace(&mut *HEALTH.lock(), health);
        if before != health {
            if (before, health) == (Health::Offline, Health::Online) {
                clock::reachable();
            }
            desktop::control::network_changed();
        }
        let short = matches!(health, Health::NoCable | Health::Connecting) || with(|net| net.doubt).unwrap_or(false);
        LOOK.wait(time::now() + if short { 500 } else { 2000 } * MILLISECOND);
    }
}
static LOOK: Event = Event::new(false);

impl Net {
    fn feel_cable(&mut self) {
        let Some(card) = &mut self.card else { return };
        let there = card.cable();
        // Weg ist es erst beim zweiten Mal, da ist es sofort.
        if there == self.cable || !there && !core::mem::replace(&mut self.doubt, true) {
            self.doubt &= !there;
            return;
        }
        (self.cable, self.doubt) = (there, false);
        self.settle();
    }
    /// Verbindet oder trennt den Stapel, je nachdem, was gerade gilt.
    fn settle(&mut self) {
        let line = self.wanted && self.cable;
        if line != self.stack.has_line() {
            self.line_since = now();
            if let (true, Some(card)) = (line, &self.card) {
                self.lines = self.lines.wrapping_add(1);
                let (mac, known) = identity::next(card.mac());
                self.stack.connect_line(mac, known, now());
            } else {
                self.stack.set_line(false, now());
            }
            self.push();
        }
    }
    /// Alles, was sich ohne das Internet sagen lässt
    fn condition(&self, now: u64) -> Health {
        let address = self.stack.config.is_some() || !self.stack.config6().addresses.is_empty();
        match () {
            _ if self.card.is_none() => Health::NoCard,
            _ if !self.power => Health::PowerOff,
            _ if !self.wanted => Health::LineOff,
            _ if !self.cable => Health::NoCable,
            _ if address => Health::Connected,
            _ if now < self.line_since + ADDRESS_TIME => Health::Connecting,
            _ => Health::NoAddress,
        }
    }
    /// Die Karte hört auf die Adresse, die gerade gilt.
    fn tune(&mut self) {
        let mac = self.stack.mac();
        if let Some(card) = self.card.as_mut().filter(|_| self.heard != Some(mac)) {
            card.listen_to(mac);
            self.heard = Some(mac);
        }
    }
    /// Alles Fällige in beide Richtungen
    fn work(&mut self) -> u64 {
        let mut more = false;
        self.tune();
        if let Some(card) = &mut self.card {
            more = true;
            for _ in 0..AT_ONCE {
                let Some(length) = card.receive(&mut self.buffer) else {
                    more = false;
                    break;
                };
                MOVED[0].fetch_add(length as u64, Relaxed);
                self.stack.receive_frame(now(), &self.buffer[..length]);
            }
        }
        self.next = self.stack.run(now());
        while self.serve() {
            self.next = self.stack.run(now());
        }
        self.next = self.next.min(self.requests.wake);
        self.tune();
        let connected = self.names().next().is_some();
        if connected != core::mem::replace(&mut self.connected, connected) && connected {
            clock::connected();
        }
        let found = self.stack.place(now());
        if self.place.as_ref().map(|(mac, name)| (*mac, &name[..])) != found {
            self.place = found.map(|(mac, name)| (mac, name.into()));
            firewall::moved();
            adapter::changed();
        }
        let names = self.stack.config.map_or([0; 2], |config| config.names);
        if self.stack.watch.has_signs() || names != self.told_names && names != [0; 2] && self.place.is_some() {
            self.told_names = names;
            watch::moved();
        }
        let tries = self.stack.trial(now()).is_some();
        if core::mem::replace(&mut self.tries, tries) && !tries {
            adapter::changed();
        }
        let ip = self.stack.config.map(|config| config.ip);
        if self.since.map(|since| since.0) != ip {
            self.since = ip.map(|ip| (ip, time::now()));
        }
        match &mut self.card {
            // Ist die Karte voll, geht es nach ihrem nächsten Interrupt weiter.
            Some(card) => while card.can_send() {
                let Some(frame) = self.stack.frame() else { break };
                MOVED[1].fetch_add(frame.len() as u64, Relaxed);
                card.send(&frame);
            },
            None => while self.stack.frame().is_some() {},
        }
        let sockets = &mut self.sockets;
        self.stack.changes(|id, state| if let Some(entry) = sockets.get_mut(&id) { entry.update(state) });
        if more { now() } else { self.next }
    }
    /// Nameserver, erst die über IPv4
    fn names(&self) -> impl Iterator<Item = u128> {
        let four = self.stack.config.map_or([0; 2], |config| config.names).map(|ip| if ip == 0 { 0 } else { netz::v4(ip) });
        four.into_iter().chain(self.stack.names6()).filter(|&ip| ip != 0)
    }
    /// Nach einem Auftrag eines Programms gleich weiterarbeiten, ohne auf den Thread zu warten
    fn push(&mut self) {
        let planned = self.next;
        if self.work() < planned {
            WAKE.signal();
        }
    }
    /// Das Programm hat reagiert, ab jetzt darf dasselbe Ereignis wieder kommen.
    fn arm(&mut self, id: Id, event: u32) {
        let (Some(entry), Ok(state)) = (self.sockets.get_mut(&id), self.stack.state(id)) else { return };
        if let Some(watch) = &mut entry.watch {
            watch.ready |= event;
        }
        entry.report(state);
    }
}
impl Entry {
    fn update(&mut self, state: u32) {
        self.watchers.iter().for_each(|event| event.set());
        self.report(state);
    }
    fn report(&mut self, state: u32) {
        let Some(watch) = &mut self.watch else { return };
        let data = state & DATA != 0;
        let mut events = 0;
        for (event, happens) in [(EVENT_READ, data), (EVENT_WRITE, state & (WRITABLE | FAILED) == WRITABLE), (EVENT_ACCEPT, state & INCOMING != 0),
            (EVENT_CONNECT, state & (CONNECTED | FAILED) != 0),
            // Erst, wenn alles gelesen ist, und nicht bei einer Verbindung, die nie zustande kam
            (EVENT_CLOSE, (state & FINISHED != 0 || state & (FAILED | WRITABLE) == FAILED | WRITABLE) && !data)] {
            events |= if happens { event } else { 0 };
        }
        let new = events & watch.mask & watch.ready;
        if new != 0 {
            watch.ready &= !new;
            watch.happened |= new;
            watch.event.set();
        }
    }
}

pub fn status(error: Error) -> Status {
    match error {
        Error::WouldBlock => Status::DEVICE_NOT_READY,
        Error::Asking | Error::Denied => Status::ACCESS_DENIED,
        Error::Refused => Status::CONNECTION_REFUSED,
        Error::Reset => Status::CONNECTION_RESET,
        Error::TimedOut => Status::IO_TIMEOUT,
        Error::Unreachable => Status::NETWORK_UNREACHABLE,
        Error::InUse => Status::ADDRESS_ALREADY_EXISTS,
        Error::Invalid => Status::INVALID_PARAMETER,
        Error::NotConnected => Status::CONNECTION_INVALID,
        Error::Connected => Status::CONNECTION_ACTIVE,
        Error::TooLong => Status::INVALID_BUFFER_SIZE,
        Error::Full => Status::INSUFFICIENT_RESOURCES,
        Error::Shut => Status::GRACEFUL_DISCONNECT,
    }
}
fn address(address: Address) -> SocketAddress {
    SocketAddress { ip: address.ip.to_be_bytes(), port: address.port.into(), zone: 0 }
}
fn from_program(address: SocketAddress) -> Result<Address, Status> {
    Ok(Address { ip: u128::from_be_bytes(address.ip), port: address.port.try_into().map_err(|_| Status::INVALID_PARAMETER)? })
}

/// Anschluss eines Programms. Er gehört dem Prozess, der ihn aufgemacht hat, auch wenn andere ein Handle dafür bekommen.
pub struct Socket {
    id: Id,
    owner: u32,
    stream: bool,
    /// Das Programm will hier nie warten, auch nicht auf die Antwort des Benutzers.
    hurried: AtomicBool,
}
/// Alle Handles auf einen Anschluss. Mit dem letzten schließt er sich, auch wenn gerade noch ein Thread auf ihn wartet.
pub struct Opened(pub Arc<Socket>);
impl Drop for Opened {
    fn drop(&mut self) {
        self.0.close();
    }
}
impl Drop for Socket {
    fn drop(&mut self) {
        self.close();
    }
}
impl Socket {
    fn close(&self) {
        let _ = with(|net| {
            // Nur einmal, sonst träfe es die Verbindung noch beim Auslaufen.
            net.cancel_socket(self.id);
            if let Some(entry) = net.sockets.remove(&self.id) {
                net.stack.close(self.id, now());
                entry.watchers.iter().for_each(|event| event.set());
                net.push();
            }
        });
    }
    pub fn new(owner: &Process, stream: bool, six: bool) -> Result<Self, Status> {
        let family = if six { Family::Six } else { Family::Four };
        let kind = if stream { Kind::Stream } else { Kind::Datagram };
        with(|net| {
            // Erst hier nachsehen. Wird es gerade verboten, bliebe sonst die alte Erlaubnis am neuen Anschluss hängen.
            let (permission, open) = firewall::known(owner.id);
            let id = net.stack.open(kind, family, owner.id, permission).map_err(status)?;
            net.stack.admit(owner.id, open);
            // Was ein KI-Agent darf, hängt an seinem Raum und nicht am Programm. Ein Ja für `curl` hilft ihm nicht.
            if let Some(agent) = owner.token.agent() {
                net.stack.confine(id, agent.number).map_err(status)?;
            }
            net.sockets.insert(id, Entry::default());
            net.push(); // Mehr Anschlüsse, kleinere Puffer: Das kann Zustände ändern.
            Ok(Socket { id, owner: owner.id, stream, hurried: AtomicBool::new(false) })
        })?
    }
    /// Wer sehr viele verschiedene Ziele anspricht, fällt dem Virenschutz auf. Der Rechner selbst und sein Router für Namen zählen nicht.
    fn count(&self, caller: &Arc<Process>, to: Option<Address>) -> Result<(), Status> {
        let Some(to) = to else { return Ok(()) };
        if to.ip == 0 || to.ip == v4(0) || with(|net| net.stack.is_own(to.ip))? {
            return Ok(());
        }
        crate::shield::reaching(caller, to.ip, to.port, is_private(to.ip))
    }
    /// Ein Programm in einem Container braucht für das Netz eine Fähigkeit, je nachdem, wohin es will.
    fn contained(&self, caller: &Process, to: Option<Address>, serves: bool) -> Result<(), Status> {
        // Bei einem KI-Agenten prüft der Paketstapel jedes Ziel.
        let Some(container) = caller.token.container.as_ref().filter(|container| container.agent.is_none()) else { return Ok(()) };
        if serves && !container.reaches(Reach::Serve) {
            return Err(Status::ACCESS_DENIED);
        }
        let Some(to) = to else { return Ok(()) };
        let own = with(|net| to.ip == 0 || to.ip == v4(0) || net.stack.is_own(to.ip))?;
        let reach = match () {
            _ if own => Reach::Here,
            _ if to.port == 53 && name_servers().contains(&to.ip) => Reach::Names,
            _ if is_private(to.ip) => Reach::Near,
            _ => Reach::Far,
        };
        if container.reaches(reach) { Ok(()) } else { Err(Status::ACCESS_DENIED) }
    }
    /// Führt einen Auftrag aus und fragt den Benutzer, falls das Programm dafür ins Netz muss.
    fn asking<T>(&self, caller: &Arc<Process>, mut work: impl FnMut(&mut Net) -> Result<T, Error>) -> Result<T, Status> {
        // Beim ersten Mal kommen nur die eigenen Regeln für dieses Programm dazu, gefragt wird danach.
        for _ in 0..3 {
            let result = with(|net| {
                let result = work(net);
                net.push();
                result
            })?;
            match result {
                // Für einen fremden Anschluss kann niemand sonst antworten.
                Err(Error::Asking) if caller.id == self.owner => firewall::ask_or_look(caller)?,
                Err(Error::Denied) if caller.token.agent().is_some_and(|agent| agent.ask(caller, !self.hurried.load(Relaxed))) => {}
                result => return result.map_err(status),
            }
        }
        Err(Status::ACCESS_DENIED)
    }
    /// Beginnt eine Verbindung. Darf das Programm noch nicht hinaus, hängt sie, bis der Benutzer antwortet, und nicht das Programm:
    /// Wer viele Dinge in einem Thread erledigt, rechnet damit, dass der Beginn einer Verbindung nie wartet. `true` = er muss
    /// gefragt werden, mit `firewall::seek`.
    fn connect(&self, net: &mut Net, caller: &Process, to: Address) -> Result<bool, Error> {
        let asks = net.stack.connect_soon(self.id, to, caller.id == self.owner)?;
        if let Some(entry) = net.sockets.get_mut(&self.id) {
            entry.connects = true;
        }
        Ok(asks)
    }
    pub fn control(&self, caller: &Arc<Process>, action: u32, to: SocketAddress, value: u32) -> Result<(), Status> {
        let to = from_program(to)?;
        let id = self.id;
        if action == SOCKET_HURRIED {
            self.hurried.store(value != 0, Relaxed);
            return if value < 2 { Ok(()) } else { Err(Status::INVALID_PARAMETER) };
        }
        let waits = action == SOCKET_LISTEN || action == SOCKET_BIND && !self.stream && to.port != 0;
        self.contained(caller, (action == SOCKET_CONNECT).then_some(to), waits)?;
        self.count(caller, (action == SOCKET_CONNECT).then_some(to))?;
        let mut asks = false;
        self.asking(caller, |net| match action {
            SOCKET_BIND => net.stack.bind(id, to),
            SOCKET_CONNECT => {
                asks = self.connect(net, caller, to)?;
                net.arm(id, EVENT_CONNECT | EVENT_WRITE);
                Ok(())
            }
            SOCKET_LISTEN => net.stack.listen(id, value as usize),
            SOCKET_SHUT if value & 2 != 0 && value < 4 && net.sockets.get(&id).is_some_and(|entry| entry.waiting.sending()) => {
                // Was schon in Auftrag ist, geht noch hinaus.
                if let Some(entry) = net.sockets.get_mut(&id) {
                    entry.waiting.shut = true;
                }
                if value & 1 != 0 { net.stack.shut(id, true, false) } else { Ok(()) }
            }
            SOCKET_SHUT if (1..=3).contains(&value) => net.stack.shut(id, value & 1 != 0, value & 2 != 0),
            SOCKET_BOTH if value < 2 => net.stack.set_both(id, value == 1),
            SOCKET_NODELAY => net.stack.set_nodelay(id, value != 0),
            SOCKET_ALIVE => net.stack.set_alive(id, |alive| alive.on = value != 0),
            SOCKET_ALIVE_AFTER => net.stack.set_alive(id, |alive| alive.after = value),
            SOCKET_ALIVE_EVERY => net.stack.set_alive(id, |alive| alive.every = value),
            SOCKET_ALIVE_TRIES => net.stack.set_alive(id, |alive| alive.tries = value),
            _ => Err(Error::Invalid),
        })?;
        if asks {
            firewall::seek(caller);
        }
        // Ab jetzt wartet es auf andere. Für Programme auf diesem Rechner geht das sofort, für andere Geräte erst nach einem Ja.
        if waits && caller.id == self.owner && caller.token.agent().is_none() {
            if let Some(port) = with(|net| net.stack.offers(id).filter(|_| net.card.is_some()))? {
                firewall::offer(caller, port);
            }
        }
        Ok(())
    }
    pub fn accept(&self) -> Result<(Socket, SocketAddress), Status> {
        with(|net| {
            let result = net.stack.accept(self.id).map_err(status);
            // Der Zustand muss gleich als gesehen gelten, sonst fiele die nächste Verbindung nicht auf.
            net.push();
            net.arm(self.id, EVENT_ACCEPT);
            let (id, from) = result?;
            net.sockets.insert(id, Entry::default());
            Ok((Socket { id, owner: self.owner, stream: true, hurried: AtomicBool::new(false) }, address(from)))
        })?
    }
    /// Ohne `to` an die Gegenseite der Verbindung
    pub fn send(&self, caller: &Arc<Process>, bytes: &[u8], to: Option<SocketAddress>) -> Result<usize, Status> {
        let to = to.map(from_program).transpose()?;
        self.contained(caller, to, false)?;
        self.count(caller, to)?;
        self.send_or_hold(caller, bytes, to, self.hurried.load(Relaxed))
    }
    /// Wer nicht warten will, dessen UDP-Paket bleibt bis zur Antwort des Benutzers liegen.
    fn send_or_hold(&self, caller: &Arc<Process>, bytes: &[u8], to: Option<Address>, hurried: bool) -> Result<usize, Status> {
        let mut asks = false;
        let count = self.asking(caller, |net| {
            let result = match to {
                // Aufträge waren zuerst da.
                _ if net.sockets.get(&self.id).is_some_and(|entry| entry.waiting.sending()) => Err(Error::WouldBlock),
                Some(to) => net.stack.send_to(self.id, bytes, to, now()),
                None => net.stack.send(self.id, bytes, now()),
            };
            if result == Err(Error::WouldBlock) {
                net.arm(self.id, EVENT_WRITE);
            }
            if result == Err(Error::Asking) && hurried && caller.id == self.owner {
                asks = true;
                return net.stack.hold(self.id, bytes, to);
            }
            result
        })?;
        if asks {
            firewall::seek(caller);
        }
        Ok(count)
    }
    pub fn receive(&self, into: &mut [u8], keep: bool) -> Result<(usize, SocketAddress), Status> {
        with(|net| {
            if net.sockets.get(&self.id).is_some_and(|entry| entry.waiting.receiving()) {
                return Err(Status::DEVICE_NOT_READY); // Aufträge waren zuerst da.
            }
            let result = net.stack.receive(self.id, into, keep).map_err(status);
            net.push();
            net.arm(self.id, EVENT_READ);
            result.map(|(count, from)| (count, address(from)))
        })?
    }
    pub fn info(&self) -> Result<SocketInfo, Status> {
        with(|net| {
            let stack = &mut net.stack;
            let error = stack.error(self.id).map_err(status)?;
            Ok(SocketInfo { state: stack.state(self.id).map_err(status)?, error: error.map_or(0, |error| status(error).0),
                available: stack.available(self.id).map_err(status)? as u32, stream: self.stream.into(),
                family: match stack.family(self.id).map_err(status)? {
                    Family::Four => FAMILY_FOUR,
                    Family::Six => FAMILY_SIX,
                    Family::Both => FAMILY_BOTH,
                },
                local: address(stack.local(self.id).map_err(status)?), peer: address(stack.peer(self.id).unwrap_or_default()) })
        })?
    }
    /// `mask` 0 beendet es.
    pub fn watch(&self, event: Option<Arc<Event>>, mask: u32) -> Result<(), Status> {
        if mask & !EVENT_ALL != 0 || event.is_none() != (mask == 0) {
            return Err(Status::INVALID_PARAMETER);
        }
        with(|net| {
            let entry = net.sockets.get_mut(&self.id).ok_or(Status::INVALID_HANDLE)?;
            let ready = if entry.connects { EVENT_ALL } else { EVENT_ALL & !EVENT_CONNECT };
            let new = event.map(|event| Watch { event, mask, ready, happened: 0 });
            // Das alte Ereignis gehört dem Programm, hier endet nur unser Anteil daran.
            entry.watch = new;
            net.arm(self.id, 0);
            Ok(())
        })?
    }
    /// Was seit dem letzten Mal geschehen ist
    pub fn happened(&self) -> Result<[u32; 2], Status> {
        with(|net| {
            let error = net.stack.error(self.id).map_err(status)?;
            let watch = net.sockets.get_mut(&self.id).and_then(|entry| entry.watch.as_mut()).ok_or(Status::INVALID_PARAMETER)?;
            Ok([core::mem::take(&mut watch.happened), error.map_or(0, |error| status(error).0)])
        })?
    }
}

/// Wartet, bis einer der Anschlüsse in einem der gewünschten Zustände ist. Liefert, wie viele es sind.
pub fn poll(sockets: &[Arc<Socket>], entries: &mut [SocketPoll], deadline: u64) -> Result<u32, Status> {
    let event = Arc::new(Event::new(false));
    let ready = |net: &mut Net, entries: &mut [SocketPoll]| {
        let mut count = 0;
        for (socket, entry) in sockets.iter().zip(entries) {
            // Inzwischen geschlossen: Der nächste Aufruf sagt es dem Programm.
            // Der Paketstapel kennt ihn dann vielleicht noch, weil die Verbindung erst ausläuft.
            let open = net.sockets.contains_key(&socket.id);
            entry.state = net.stack.state(socket.id).ok().filter(|_| open).unwrap_or(FAILED | entry.wanted);
            count += u32::from(entry.state & entry.wanted != 0);
        }
        count
    };
    let count = with(|net| {
        let count = ready(net, entries);
        if count == 0 && deadline > time::now() {
            for socket in sockets {
                let Some(entry) = net.sockets.get_mut(&socket.id) else { continue };
                if entry.watchers.len() >= MOST_WATCHERS {
                    return Err(Status::INSUFFICIENT_RESOURCES);
                }
                entry.watchers.push(event.clone());
            }
        }
        Ok(count)
    })?;
    let result = count.and_then(|mut count| {
        while count == 0 && event.wait_program(deadline) {
            count = with(|net| ready(net, entries))?;
        }
        Ok(count)
    });
    let _ = with(|net| for socket in sockets {
        if let Some(entry) = net.sockets.get_mut(&socket.id) {
            entry.watchers.retain(|other| !Arc::ptr_eq(other, &event));
        }
    });
    result
}

/// Neue Entscheidung des Benutzers für diesen Prozess
pub fn permit(process: u32, permission: Permission) {
    let _ = with(|net| {
        net.stack.permit(process, permission);
        net.push();
    });
}

/// Wohin die Programme dieses KI-Agenten ab jetzt dürfen
pub fn set_room(agent: u32, targets: Vec<Target>) {
    let _ = with(|net| {
        net.stack.set_room(agent, targets);
        net.push();
    });
}
pub fn drop_room(agent: u32) {
    let _ = with(|net| {
        net.stack.drop_room(agent);
        net.push();
    });
}
/// Wohin er seit dem letzten Mal wollte und nicht durfte
pub fn missed(agent: u32) -> Vec<Target> {
    with(|net| net.stack.missed(agent)).unwrap_or_default()
}

/// Darf dieser Prozess ab jetzt Verbindungen von anderen Geräten annehmen?
/// Die eigenen Regeln des Benutzers und die Art des Netzes, an dem der Rechner hängt
pub fn set_filters(filters: Vec<Filter>, defaults: Defaults, kind: u8) {
    let _ = with(|net| {
        net.stack.guard.set(filters, defaults, kind);
        net.stack.rejudge(None, true);
        net.push();
    });
}
/// Diese Regeln gelten für diesen Prozess.
pub fn enroll(process: u32, path: &str, filters: Vec<u32>) {
    let _ = with(|net| {
        net.stack.guard.enroll(process, path, filters);
        net.push();
    });
}
/// Welche Regeln seit dem letzten Mal gegriffen haben und wann, in Millisekunden seit dem Start
pub fn filter_hits() -> BTreeMap<u32, u64> {
    with(|net| net.stack.guard.hits()).unwrap_or_default()
}
/// Was nicht durchkam, das Neueste zuerst, und wie viele Millisekunden das her ist
pub fn blocked() -> Vec<(u64, Blocked)> {
    with(|net| net.stack.guard.blocked(now()).into_iter().map(|one| (now().saturating_sub(one.at), one)).collect()).unwrap_or_default()
}
/// Wartet in diesem Prozess noch etwas auf die Antwort des Benutzers, das keine eigene Regel entscheidet?
pub fn is_asking(process: u32) -> bool {
    with(|net| net.stack.is_asking(process)).unwrap_or(true)
}
/// Entscheidet eine eigene Regel schon, wer diesen Port erreicht?
pub fn is_ruled(process: u32, port: u16) -> bool {
    with(|net| net.stack.guard.is_settled(process, port)).unwrap_or(false)
}
pub fn is_near(ip: u128) -> bool {
    with(|net| net.stack.is_near(ip)).unwrap_or(false)
}
pub fn admit(process: u32, permission: Permission) {
    let _ = with(|net| {
        net.stack.guard.bar(process, permission == Permission::Denied);
        net.stack.admit(process, permission == Permission::Allowed);
        net.push();
    });
}

/// Woran sich das Netz erkennen lässt, an dem der Rechner gerade hängt
pub fn place() -> Option<(Mac, String)> {
    with(|net| net.place.clone()).ok()?
}
/// Wie sich der PC gerade zeigt
pub struct Shown {
    pub line: u32,
    pub router: Mac,
    /// Die IPv4-Adresse des Routers, 0 = keine
    pub gateway: u32,
    pub mac: Mac,
    pub real: Mac,
}
/// `None`, solange das Netz nicht erkannt ist
pub fn shown() -> Option<Shown> {
    with(|net| Some(Shown { line: net.lines, router: net.place.as_ref()?.0, gateway: net.stack.config.map_or(0, |config| config.gateway), mac: net.stack.mac(),
        real: net.card.as_ref()?.mac() })).ok()?
}
/// Zeigt sich ab jetzt so, aber nur, wenn es noch dieselbe Leitung ist.
pub fn show_as(line: u32, mac: Mac, host: Option<String>) {
    let _ = with(|net| {
        net.stack.called = crate::computer::name();
        if net.lines == line && net.stack.has_line() {
            net.stack.show_as(mac, host, now());
            net.push();
        }
    });
}
/// Was dem Paketstapel aufgefallen ist, und die Nameserver, die das Netz nennt. Selbst eingetragene stehen dort nicht.
pub fn watched() -> Option<(u32, Mac, [u32; 2], Vec<netz::watch::Sign>)> {
    with(|net| {
        let router = net.place.as_ref()?.0;
        let names = net.stack.config.filter(|_| net.stack.manual().is_none()).map_or([0; 2], |config| config.names);
        Some((net.lines, router, names, net.stack.watch.take()))
    }).ok()?
}
/// Trennt den Rechner vom Netz, ohne das Kabel zu ziehen, oder verbindet ihn wieder. Eine ausgeschaltete Karte bleibt still.
pub fn set_line(on: bool) -> Result<(), Status> {
    with(|net| {
        if on && !net.power {
            return Err(Status::INVALID_DEVICE_STATE);
        }
        if net.card.is_some() {
            net.wanted = on;
            net.settle();
        }
        LOOK.signal();
        Ok(())
    })?
}
/// Schaltet die Netzwerkkarte ein oder aus.
pub fn set_power(on: bool) {
    let _ = with(|net| net.power = on);
    let _ = set_line(on);
}

/// Was selbst eingetragen ist, ob es noch auf Probe gilt, und der Router dieses Netzes
pub fn manual() -> Option<(Option<Manual>, bool, Option<Mac>)> {
    with(|net| (net.stack.manual(), net.stack.trial(now()).is_some(), net.place.as_ref().map(|place| place.0))).ok()
}
pub fn set_manual(manual: Option<Manual>, tries: bool) -> Result<(), Status> {
    with(|net| {
        net.stack.set_manual(manual, tries, now()).map_err(status)?;
        net.push();
        Ok(())
    })?
}

/// Der Zähler für den Netzwerkverlauf
pub fn meter<T>(work: impl FnOnce(&mut netz::meter::Meter) -> T) -> Option<T> {
    with(|net| work(&mut net.stack.meter)).ok()
}

/// Der Prozess ist zu Ende.
pub fn ended(process: u32) {
    requests::process_ended(process);
    let _ = with(|net| {
        net.stack.ended(process);
        net.push();
    });
}

/// Bytes, die über die Karte kamen und gingen
static MOVED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
pub fn moved() -> [u64; 2] {
    MOVED.each_ref().map(|moved| moved.load(Relaxed))
}
/// Was jeder Prozess empfangen und gesendet hat
pub fn passed() -> Vec<(u32, [u64; 2])> {
    with(|net| net.stack.passed.iter().map(|(&owner, &bytes)| (owner, bytes)).collect()).unwrap_or_default()
}
/// Alle Anschlüsse von Programmen
pub fn sockets() -> Vec<nt::system::SocketRow> {
    let row = |row: netz::Listed| nt::system::SocketRow { process: row.owner, state: row.state, local: address(row.local), peer: address(row.peer) };
    with(|net| net.stack.listed().into_iter().map(row).collect()).unwrap_or_default()
}

pub fn name_servers() -> Vec<u128> {
    with(|net| net.names().collect()).unwrap_or_default()
}
/// Gibt es einen Weg ins Netz über IPv4, über IPv6?
pub fn ways() -> [bool; 2] {
    with(|net| [net.stack.config.is_some(), !net.stack.config6().addresses.is_empty()]).unwrap_or_default()
}
/// Der Kernel fragt selbst etwas: ein Paket hin, dann so lange lesen, bis `read` eine Antwort erkennt.
pub fn ask<T>(to: Address, question: &[u8], deadline: u64, mut read: impl FnMut(&[u8]) -> Option<T>) -> Option<T> {
    let socket = with(|net| {
        // Prozess 0 gibt es nicht. Der Port ist jedes Mal ein anderer, und nur das Ziel darf antworten.
        let id = net.stack.open(Kind::Datagram, if to.is_v4() { Family::Four } else { Family::Six }, 0, Permission::Allowed).ok()?;
        net.sockets.insert(id, Entry::default());
        Some(Arc::new(Socket { id, owner: 0, stream: false, hurried: AtomicBool::new(false) }))
    }).ok()??;
    with(|net| {
        let sent = net.stack.connect(socket.id, to).and_then(|()| net.stack.send(socket.id, question, now()));
        net.push();
        sent
    }).ok()?.ok()?;
    let mut buffer = [0; 1500];
    let mut entry = [SocketPoll { socket: 0, wanted: STATE_READABLE, state: 0 }];
    loop {
        let got = with(|net| {
            let got = net.stack.receive(socket.id, &mut buffer, false);
            net.push(); // Sonst fällt das nächste Paket nicht als Änderung auf, und niemand wacht auf.
            got
        });
        match got.ok()? {
            Ok((length, _)) => if let Some(answer) = read(&buffer[..length.min(buffer.len())]) {
                return Some(answer);
            },
            Err(Error::WouldBlock) => if poll(core::slice::from_ref(&socket), &mut entry, deadline).ok()? == 0 {
                return None;
            },
            Err(_) => return None,
        }
        if time::now() >= deadline {
            return None; // auch wenn ständig Falsches kommt
        }
    }
}

pub fn info() -> NetworkInfo {
    let number = |choice| match choice {
        Choice::Auto => MAC_AUTO,
        Choice::Real => MAC_REAL,
        Choice::Random => MAC_RANDOM,
    };
    let (kind, called) = firewall::here();
    let own = crate::computer::name();
    let (here, everywhere) = identity::chosen();
    let (mut computer, mut short) = ([[0; 8]; 8], [0; 16]);
    computer.as_flattened_mut().iter_mut().zip(own.bytes()).for_each(|(to, byte)| *to = byte);
    short.iter_mut().zip(netz::computer::short(&own).bytes()).for_each(|(to, byte)| *to = byte);
    let mut name = [[0; 8]; 5];
    name.as_flattened_mut().iter_mut().zip(called.bytes()).for_each(|(to, byte)| *to = byte);
    with(|net| {
        let config = net.stack.config.unwrap_or_default();
        let six = net.stack.config6();
        let mut addresses = [[0; 16]; 4];
        addresses.iter_mut().zip(&six.addresses).for_each(|(to, ip)| *to = ip.to_be_bytes());
        let (mut mac, mut real, mut chip) = ([0; 8], [0; 8], [[0; 8]; 4]);
        if let Some(card) = &net.card {
            mac[..6].copy_from_slice(&net.stack.mac());
            real[..6].copy_from_slice(&card.mac());
            chip.as_flattened_mut().iter_mut().zip(card.name().bytes()).for_each(|(to, byte)| *to = byte);
        }
        NetworkInfo { card: net.card.is_some().into(), ip: config.ip, mask: config.mask, gateway: config.gateway, names: config.names,
            refused: net.stack.refused, mac, link: six.link.to_be_bytes(), addresses, gateway6: six.gateway.to_be_bytes(),
            names6: six.names.map(u128::to_be_bytes), line: net.wanted.into(), kind: kind.into(), name,
            own: net.stack.manual().map_or(0, |manual| if manual.here { ADDRESS_HERE } else { ADDRESS_ALL }),
            trial: net.stack.trial(now()).unwrap_or(0) as u32,
            since: net.since.map_or(0, |since| (time::now() - since.1) / time::SECOND), chip, computer, short,
            real, choice: here.map_or(0, number), choice_all: number(everywhere), named: net.stack.is_named().into(), signs: watch::signs(net.lines) }
    }).unwrap_or(NetworkInfo { computer, short, ..NetworkInfo::default() })
}
