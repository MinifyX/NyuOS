// SPDX-License-Identifier: GPL-2.0-or-later
//! Alle Anschlüsse der Programme und der Weg der Pakete zwischen ihnen und der Leitung.
//!
//! Zwei Wege bringen Pakete herein: die Leitung und der Rechner selbst. Welcher es war, steht an jedem Paket dabei, und nur
//! danach richtet sich die Firewall.
use crate::{agent::{is_home, Room, Target, HERE}, dhcp::{Dhcp, News}, dns, filter::{Flow, Guard, Verdict, Why}, firewall::{may_enter, Permission, ANSWER_TIME}, identity::Known, manual::Manual, meter::Meter, ndp::{Config6, Discovery, Place}, outside::Outside, tcp::{Alive, Connection, State},
    wire::{self, as_v4, is_any, is_host, is_loopback, v4, Address, Ip, Mac, Segment, ACK, EVERYONE, FIN, LOOPBACK, RST, SYN, V4}, watch::{Sign, Watch}, Error};
use alloc::{boxed::Box, collections::{BTreeMap, VecDeque}, string::String, vec::Vec};

/// IPv4: eigene Adresse, Netzmaske, Weg ins Internet und Nameserver. 0 heißt: gibt es nicht.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub ip: u32,
    pub mask: u32,
    pub gateway: u32,
    pub names: [u32; 2],
}
impl Config {
    /// Passt alles zusammen? Einsen von links in der Maske, die Adresse ist weder die des Netzes noch die an alle, und den Router erreicht man direkt.
    pub fn is_good(&self) -> bool {
        let Config { ip, mask, gateway, names } = *self;
        let whole = mask.leading_ones() + mask.trailing_zeros() == 32 && (8..=30).contains(&mask.leading_ones());
        whole && is_host(v4(ip)) && ip & !mask != 0 && ip | mask != u32::MAX
            && (gateway == 0 || is_host(v4(gateway)) && gateway & mask == ip & mask && gateway != ip && gateway & !mask != 0 && gateway | mask != u32::MAX)
            && names.iter().all(|&name| name == 0 || is_host(v4(name)))
    }
}

/// Zustand eines Anschlusses
pub const READABLE: u32 = 1;
pub const WRITABLE: u32 = 2;
pub const INCOMING: u32 = 4;
pub const FAILED: u32 = 8;
/// Verbunden
pub const CONNECTED: u32 = 16;
/// Die Gegenseite schickt nichts mehr.
pub const FINISHED: u32 = 32;
/// Es liegen wirklich Daten da, `READABLE` meint auch das Ende.
pub const DATA: u32 = 64;
/// Die Verbindung kam nie zustande.
pub const UNOPENED: u32 = 128;

pub const MOST_SOCKETS: usize = 1024;
/// Die letzten Plätze bekommt nur, wer selbst erst wenige hat.
const SPARE: usize = 128;
const FEW: usize = 32;
/// Einer allein soll die anderen nicht aussperren.
const MOST_PER_OWNER: usize = 256;
/// Speicher für alle Verbindungen zusammen, danach werden ihre Puffer kleiner.
const MEMORY: usize = 16 << 20;
const MOST_BUFFER: usize = 256 << 10;
const LEAST_BUFFER: usize = 16 << 10;
const MOST_DATAGRAMS: usize = 128;
const MOST_CONTACTS: usize = 64;
/// So viele Pakete eines Anschlusses warten höchstens auf die Antwort des Benutzers.
const MOST_HELD: usize = 16;
const MOST_NEIGHBOURS: usize = 64;
const MOST_WAITING: usize = 32;
const MOST_FRAMES: usize = 1024;
/// So lange gilt, was ein Nachbar über seine Adresse gesagt hat.
const NEIGHBOUR_TIME: u64 = 60_000;
/// So lange darf der Router über IPv4 auf sich warten lassen.
const PATIENCE: u64 = 10_000;
/// So lange hat der Router Zeit, unter selbst eingetragenen Werten zu antworten. Danach gelten wieder die alten.
pub const TRIAL: u64 = 15_000;
/// So lange sieht der PC nach, ob er das Netz schon kennt, und so oft fragt er dabei. Danach ist es ein fremdes.
const LOOK: u64 = 750;
const LOOK_AGAIN: u64 = 250;
/// Mehr Runden am Stück gibt es nicht, sonst könnten zwei Programme den Rechner aufhalten.
const ROUNDS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Id(pub(crate) u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stream,
    Datagram,
}

/// Welche Adressen ein Anschluss kennt
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Four,
    Six,
    /// IPv6, und IPv4 in der Schreibweise `::ffff:a.b.c.d`
    Both,
}
impl Family {
    fn has(self, ip: u128) -> bool {
        self == Family::Both || (self == Family::Four) == as_v4(ip).is_some()
    }
    /// Jede eigene Adresse
    fn any(self) -> u128 {
        if self == Family::Four { V4 } else { 0 }
    }
    /// Meint ein Anschluss, der auf `own` liegt, auch diese Adresse?
    fn covers(self, own: u128, ip: u128) -> bool {
        match own {
            0 => self.has(ip),
            V4 => as_v4(ip).is_some(),
            _ => own == ip,
        }
    }
    /// Kämen sich zwei Anschlüsse mit demselben Port in die Quere?
    fn meets(self, own: u128, other: Family, others: u128) -> bool {
        match (is_any(own), is_any(others)) {
            (false, _) => other.covers(others, own),
            (_, false) => self.covers(own, others),
            _ => [V4, LOOPBACK].iter().any(|&ip| self.covers(own, ip) && other.covers(others, ip)),
        }
    }
}

enum Role {
    /// Noch weder verbunden noch wartend
    Idle,
    Connection(Box<Connection>),
    /// Fertige Verbindungen, die ein Programm abholen kann, und wie viele es höchstens sind
    Listener(VecDeque<Id>, usize),
    Datagrams { received: VecDeque<(Address, Vec<u8>)>, peer: Option<Address>, contacts: Vec<(Address, u64)>,
        /// Wer von außen etwas geschickt hat und deshalb eine Antwort bekommen darf
        callers: Vec<(Address, u64)>,
        /// Liegt hier, bis der Benutzer gesagt hat, ob es hinaus darf
        held: Vec<(Address, Vec<u8>)>,
        /// Will nichts mehr lesen, nichts mehr schreiben
        shut: [bool; 2] },
}
struct Socket {
    owner: u32,
    permission: Permission,
    /// Darf Verbindungen aus dem eigenen Netz annehmen
    open: bool,
    family: Family,
    local: Address,
    role: Role,
    /// Wartet noch darauf, bei diesem abgeholt zu werden
    parent: Option<Id>,
    /// Zuletzt gemeldeter Zustand
    seen: u32,
    nodelay: bool,
    alive: Alive,
    /// Er gehört einem Programm im Raum dieses KI-Agenten, siehe `agent`. 0 = in keinem
    room: u32,
}
struct Neighbour {
    ip: u128,
    mac: Option<Mac>,
    /// Bis dahin gilt sie, oder: dann wird noch einmal gefragt.
    until: u64,
    tries: u32,
    waiting: Vec<Vec<u8>>,
}

/// Das Kabel steckt frisch, und der PC sieht nach, ob ihm der Router bekannt ist. Vorher holt er sich keine Adresse, sonst bekäme er
/// zu Hause jedes Mal erst eine für eine Karte, die es nicht gibt.
struct Look {
    until: u64,
    again: u64,
    known: Vec<Known>,
}

/// Ein Anschluss für die Übersicht. `state` zählt wie MIB_TCP_STATE, 0 ist UDP.
pub struct Listed {
    pub owner: u32,
    pub state: u32,
    pub local: Address,
    pub peer: Address,
}

pub struct Stack {
    mac: Mac,
    random: fn() -> u32,
    pub config: Option<Config>,
    line: bool,
    /// So nennt er sich in diesem Netz. `None`: gar nicht
    host: Option<String>,
    /// So heißt der PC wirklich.
    pub called: String,
    look: Option<Look>,
    /// `None` ohne Leitung oder mit selbst eingetragener Adresse
    dhcp: Option<Dhcp>,
    /// Selbst eingetragen, gilt statt DHCP
    manual: Option<Manual>,
    /// Bis wann der Router geantwortet haben muss, und was sonst wieder gilt
    trial: Option<(u64, Option<Manual>)>,
    line_since: u64,
    pub watch: Watch,
    pub(crate) six: Place,
    sockets: Vec<(u32, Option<Socket>)>,
    neighbours: Vec<Neighbour>,
    /// Der Router und wo er zu finden ist. Daran erkennt man das Netz wieder.
    router: Option<(u128, Mac)>,
    /// Was auf die Leitung soll
    frames: VecDeque<Vec<u8>>,
    /// Pakete an diesen Rechner selbst
    inner: VecDeque<Vec<u8>>,
    number: u16,
    /// Wann er zuletzt lief. Genauer braucht es „Zuletzt“ bei einer Regel nicht.
    now: u64,
    /// Von außen abgewiesene Pakete
    pub refused: u64,
    /// Was jeder Besitzer von Anschlüssen empfangen und gesendet hat, in Bytes
    pub passed: BTreeMap<u32, [u64; 2]>,
    /// Die eigenen Regeln des Benutzers
    pub guard: Guard,
    /// Antwortet das Internet?
    pub outside: Outside,
    /// Dasselbe je Gegenstelle, für den Netzwerkverlauf und nur, solange er läuft
    pub meter: Meter,
    /// Räume der laufenden KI-Agenten. Wer in einem steckt, den es hier nicht gibt, kommt nirgends hin.
    rooms: BTreeMap<u32, Room>,
    /// Ist noch genug Speicher frei? Sonst fallen Pakete weg wie auf einer vollen Leitung.
    pub plenty: fn() -> bool,
}

/// Der Nachbar, über den es dorthin geht. `None`: kein Weg
fn hop(config: Option<Config>, six: &Place, to: u128) -> Option<u128> {
    let Some(to4) = as_v4(to) else { return six.as_ref()?.hop(to) };
    let config = config?;
    let next = if to4 & config.mask == config.ip & config.mask { to4 } else { config.gateway };
    (next != 0).then(|| v4(next))
}
fn id_of(round: u32, at: usize) -> Id {
    Id(u64::from(round) << 16 | at as u64)
}
/// So viel belegt ein Stück dieser Länge im Kernel wirklich.
fn cost(length: usize) -> usize {
    if length > 1024 { length.next_multiple_of(4096) } else { length.max(16).next_power_of_two() }
}

impl Stack {
    /// Mit `line` holt er sich gleich eine Adresse.
    pub fn new(mac: Mac, random: fn() -> u32, line: bool) -> Self {
        Stack { mac, random, config: None, line, host: None, called: String::new(), look: None, dhcp: line.then(|| Dhcp::new(random(), None)), manual: None, trial: None, line_since: 0, watch: Watch::default(),
            six: line.then(|| Box::new(Discovery::new(mac, random))), sockets: Vec::new(), neighbours: Vec::new(), router: None,
            frames: VecDeque::new(), inner: VecDeque::new(), number: random() as u16, now: 0, refused: 0, passed: BTreeMap::new(), guard: Guard::default(), outside: Outside::default(), meter: Meter::default(), rooms: BTreeMap::new(),
            plenty: || true }
    }

    // Anschlüsse

    fn socket(&mut self, id: Id) -> Result<&mut Socket, Error> {
        match self.sockets.get_mut(id.0 as usize & 0xffff) {
            Some((round, Some(socket))) if u64::from(*round) == id.0 >> 16 => Ok(socket),
            _ => Err(Error::Invalid),
        }
    }
    fn count(&self) -> usize {
        self.sockets.iter().filter(|(_, socket)| socket.is_some()).count()
    }
    /// Platz je Richtung einer Verbindung
    fn limit(&self) -> usize {
        (MEMORY / (2 * self.count().max(1))).clamp(LEAST_BUFFER, MOST_BUFFER)
    }
    fn add(&mut self, socket: Socket) -> Result<Id, Error> {
        // Was schon geschlossen ist und nur noch ausläuft, zählt nicht mit und macht notfalls Platz.
        let left = |socket: &Socket| if let Role::Connection(connection) = &socket.role { connection.orphan } else { None };
        let open = || self.sockets.iter().flat_map(|(_, other)| other).filter(|other| left(other).is_none());
        let own = open().filter(|other| other.owner == socket.owner).count();
        if own >= MOST_PER_OWNER || own >= FEW && open().count() >= MOST_SOCKETS - SPARE {
            return Err(Error::Full);
        }
        if self.count() >= MOST_SOCKETS {
            let oldest = self.sockets.iter().enumerate().filter_map(|(at, (_, other))| Some((left(other.as_ref()?)?, at))).min();
            self.sockets[oldest.ok_or(Error::Full)?.1].1 = None;
        }
        let at = match self.sockets.iter().position(|(_, socket)| socket.is_none()) {
            Some(at) => at,
            None if self.sockets.len() < MOST_SOCKETS => {
                self.sockets.push((0, None));
                self.sockets.len() - 1
            }
            None => return Err(Error::Full),
        };
        let slot = &mut self.sockets[at];
        *slot = (slot.0.wrapping_add(1), Some(socket));
        Ok(id_of(slot.0, at))
    }
    pub fn open(&mut self, kind: Kind, family: Family, owner: u32, permission: Permission) -> Result<Id, Error> {
        let role = match kind {
            Kind::Stream => Role::Idle,
            Kind::Datagram => Role::Datagrams { received: VecDeque::new(), peer: None, contacts: Vec::new(), callers: Vec::new(), held: Vec::new(), shut: [false; 2] },
        };
        self.add(Socket { owner, permission, open: false, family, local: Address::default(), role, parent: None, seen: 0, nodelay: false, alive: Alive::default(), room: 0 })
    }
    pub fn family(&mut self, id: Id) -> Result<Family, Error> {
        Ok(self.socket(id)?.family)
    }
    /// Nimmt ein Anschluss für IPv6 auch IPv4? Das geht nur, bevor er eine Adresse hat.
    pub fn set_both(&mut self, id: Id, on: bool) -> Result<(), Error> {
        let socket = self.socket(id)?;
        if socket.family == Family::Four || socket.local.port != 0 {
            return Err(Error::Invalid);
        }
        socket.family = if on { Family::Both } else { Family::Six };
        Ok(())
    }
    /// Neue Entscheidung des Benutzers. Wer nicht mehr darf, verliert seine Verbindungen nach außen sofort.
    pub fn permit(&mut self, owner: u32, permission: Permission) {
        for socket in self.sockets.iter_mut().flat_map(|(_, socket)| socket).filter(|socket| socket.owner == owner) {
            socket.permission = permission;
            if let (Role::Datagrams { held, .. }, true) = (&mut socket.role, permission != Permission::Allowed) {
                held.clear();
            }
        }
        self.rejudge(Some(owner), false);
    }
    /// Sieht nach neuen Regeln alles durch, was schon läuft. Was nicht mehr darf, endet sofort. `owner`: nur dieser Prozess.
    /// `asks`: Wer noch auf die Antwort des Benutzers wartet, wartet weiter.
    pub fn rejudge(&mut self, owner: Option<u32>, asks: bool) {
        for at in 0..self.sockets.len() {
            let Some(socket) = self.sockets[at].1.as_ref().filter(|socket| owner.is_none_or(|owner| owner == socket.owner)) else { continue };
            match &socket.role {
                Role::Connection(connection) if connection.state != State::Dead => {
                    let verdict = self.judge(socket, true, connection.entered, connection.local.port, connection.remote, connection.inside);
                    let waits = asks && verdict == Verdict::Ask && connection.state == State::Connecting;
                    if let (false, false, Some(Socket { role: Role::Connection(connection), .. })) = (waits, verdict.passes(), &mut self.sockets[at].1) {
                        connection.abort(Error::Denied, false);
                    }
                }
                Role::Datagrams { contacts, callers, .. } if !contacts.is_empty() || !callers.is_empty() => {
                    let keep = |all: &[(Address, u64)], incoming: bool| -> Vec<(Address, u64)> {
                        // Wer von diesem Rechner selbst kam, steht nur im Raum eines Agenten dabei.
                        all.iter().filter(|(to, _)| self.is_own(to.ip) || self.judge(socket, false, incoming, socket.local.port, *to, false).passes()).copied().collect()
                    };
                    let new = (keep(contacts, false), keep(callers, true));
                    if let Some(Socket { role: Role::Datagrams { contacts, callers, .. }, .. }) = &mut self.sockets[at].1 {
                        (*contacts, *callers) = new;
                    }
                }
                _ => {}
            }
        }
    }
    /// Darf dieser Anschluss mit dieser Gegenseite reden? Was den Rechner nicht verlässt, darf immer.
    fn judge(&self, socket: &Socket, tcp: bool, incoming: bool, own: u16, peer: Address, inside: bool) -> Verdict {
        if inside {
            return Verdict::Pass(Why::Yes);
        }
        self.guard.judge(socket.owner, socket.permission, socket.open, &Flow { incoming, tcp, own, peer, near: self.is_near(peer.ip) })
    }
    /// Wartet in diesem Prozess noch etwas darauf, dass der Benutzer es hinauslässt? Oft reicht dafür schon eine eigene Regel.
    pub fn is_asking(&self, owner: u32) -> bool {
        self.sockets.iter().flat_map(|(_, socket)| socket).filter(|socket| socket.owner == owner).any(|socket| {
            let asks = |tcp: bool, to: Address, inside: bool| self.judge(socket, tcp, false, socket.local.port, to, inside) == Verdict::Ask;
            match &socket.role {
                Role::Connection(connection) => connection.state == State::Connecting && asks(true, connection.remote, connection.inside),
                Role::Datagrams { held, .. } => held.iter().any(|(to, _)| asks(false, *to, false)),
                _ => false,
            }
        })
    }
    /// Darf dieser Prozess Verbindungen von außen annehmen? Bei einem Nein enden auch die bestehenden sofort.
    pub fn admit(&mut self, owner: u32, open: bool) {
        for socket in self.sockets.iter_mut().flat_map(|(_, socket)| socket).filter(|socket| socket.owner == owner) {
            // In den Raum eines Agenten kommt von außen niemand.
            socket.open = open && socket.room == 0;
        }
        self.rejudge(Some(owner), true);
    }
    /// Dieser neue Anschluss gehört in den Raum eines Agenten. Heraus kommt er nicht mehr.
    pub fn confine(&mut self, id: Id, room: u32) -> Result<(), Error> {
        let socket = self.socket(id)?;
        (socket.room, socket.permission, socket.open) = (room, Permission::Allowed, false);
        Ok(())
    }
    /// Was für diesen Agenten ab jetzt gilt. Verbindungen, die er nicht mehr haben dürfte, enden sofort.
    pub fn set_room(&mut self, number: u32, targets: Vec<Target>) {
        let room = self.rooms.entry(number).or_default();
        room.targets = targets;
        room.missed.clear();
        for at in 0..self.sockets.len() {
            let Some(Socket { room, role: Role::Connection(connection), .. }) = &self.sockets[at].1 else { continue };
            if *room != number || connection.accepted || connection.state == State::Dead || self.may_go(number, true, connection.remote) {
                continue;
            }
            if let Some(Socket { role: Role::Connection(connection), .. }) = &mut self.sockets[at].1 {
                connection.abort(Error::Denied, false);
            }
        }
    }
    /// Der Agent läuft nicht mehr. Was der Nameserver ihm gesagt hat, ist damit vergessen.
    pub fn drop_room(&mut self, number: u32) {
        self.set_room(number, Vec::new());
        self.rooms.remove(&number);
    }
    /// Wohin er wollte und nicht durfte, seit dem letzten Mal
    pub fn missed(&mut self, number: u32) -> Vec<Target> {
        self.rooms.get_mut(&number).map(|room| core::mem::take(&mut room.missed)).unwrap_or_default()
    }
    /// Darf ein Programm aus diesem Raum dorthin? An Dienste auf diesem Rechner kommt es nur, wenn sie in seinem Raum laufen oder der
    /// Benutzer es erlaubt hat, und an die eines anderen Agenten nie. Wartet dort niemand, erfährt es das.
    fn may_go(&self, number: u32, stream: bool, to: Address) -> bool {
        let Some(room) = self.rooms.get(&number) else { return false };
        if !self.is_own(to.ip) {
            return room.may_reach(to, self.is_home(to.ip));
        }
        let allowed = room.may_reach(Address { ip: HERE, ..to }, true);
        self.sockets.iter().flat_map(|(_, socket)| socket)
            .filter(|socket| socket.local.port == to.port && matches!(socket.role, Role::Listener(..) | Role::Datagrams { .. }) && self.is_stream(socket) == stream
                && socket.family.covers(socket.local.ip, to.ip))
            .all(|socket| socket.room == number || socket.room == 0 && allowed)
    }
    fn is_home(&self, ip: u128) -> bool {
        is_home(ip) || self.is_near(ip)
    }
    fn is_name_server(&self, ip: u128) -> bool {
        self.config.is_some_and(|config| config.names.iter().any(|&own| own != 0 && v4(own) == ip)) || ip != 0 && self.names6().contains(&ip)
    }
    /// Hält fest, was `may_go` verbietet. Mit `packet` ist es UDP, und Nameserver bekommen nur Fragen nach erlaubten Namen.
    fn check_room(&mut self, number: u32, to: Address, packet: Option<&[u8]>) -> Result<(), Error> {
        let serves = to.port == 53 && self.is_name_server(to.ip);
        let near = self.is_home(to.ip);
        let fine = !serves && self.may_go(number, packet.is_none(), to);
        let own = self.is_own(to.ip);
        let Some(room) = self.rooms.get_mut(&number) else { return Err(Error::Denied) };
        let fine = match packet {
            // Durch eine Verbindung zum Nameserver ginge alles, was wir nicht mitlesen.
            _ if !serves => fine,
            None => return Err(Error::Denied),
            Some(packet) => room.may_ask(&dns::asked(packet).ok_or(Error::Denied)?),
        };
        if !fine && !serves {
            room.miss_address(if own { Address { ip: HERE, ..to } } else { to }, near);
        }
        if fine { Ok(()) } else { Err(Error::Denied) }
    }
    /// Port, unter dem dieser Anschluss auch für andere Geräte da wäre, wenn der Benutzer es erlaubt
    pub fn offers(&mut self, id: Id) -> Option<u16> {
        let socket = self.socket(id).ok()?;
        let waits = matches!(socket.role, Role::Listener(..) | Role::Datagrams { .. });
        (waits && !socket.open && !is_loopback(socket.local.ip)).then_some(socket.local.port)
    }
    /// Der Prozess ist zu Ende. Hat ein anderer noch einen seiner Anschlüsse, kommt der damit nicht mehr nach außen.
    pub fn ended(&mut self, owner: u32) {
        self.passed.remove(&owner);
        self.guard.forget(owner);
        for socket in self.sockets.iter_mut().flat_map(|(_, socket)| socket).filter(|socket| socket.owner == owner) {
            socket.owner = 0;
            match &mut socket.role {
                // Was er noch abgeschickt hat, darf zu Ende laufen.
                Role::Connection(connection) if connection.orphan.is_some() => continue,
                Role::Connection(connection) if !connection.inside => connection.abort(Error::Denied, true),
                Role::Datagrams { contacts, callers, held, .. } => {
                    contacts.clear();
                    held.clear();
                    callers.clear();
                }
                _ => {}
            }
            (socket.permission, socket.open) = (Permission::Denied, false);
        }
    }
    pub fn close(&mut self, id: Id, now: u64) {
        let Ok(socket) = self.socket(id) else { return };
        match &mut socket.role {
            Role::Connection(connection) => {
                connection.leave(now);
                socket.parent = None;
            }
            _ => {
                self.sockets[id.0 as usize & 0xffff].1 = None;
                // Was niemand mehr abholt
                for connection in self.sockets.iter_mut().flat_map(|(_, socket)| socket).filter(|socket| socket.parent == Some(id)) {
                    connection.parent = None;
                    if let Role::Connection(connection) = &mut connection.role {
                        connection.abort(Error::Reset, true);
                        connection.orphan = Some(now);
                    }
                }
            }
        }
    }

    pub fn is_own(&self, ip: u128) -> bool {
        is_loopback(ip) || match as_v4(ip) {
            Some(ip) => self.config.is_some_and(|config| config.ip == ip),
            None => self.six.as_ref().is_some_and(|six| six.is_own(ip)),
        }
    }
    /// Eigene Adresse für den Weg dorthin, und ob er den Rechner gar nicht verlässt
    fn way(&self, to: u128) -> Result<(u128, bool), Error> {
        if self.is_own(to) {
            return Ok((if is_loopback(to) && as_v4(to).is_some() { v4(0x7f00_0001) } else { to }, true));
        }
        if !is_host(to) {
            return Err(Error::Unreachable);
        }
        let Some(to) = as_v4(to) else {
            return self.six.as_ref().and_then(|six| six.source(to)).map(|own| (own, false)).ok_or(Error::Unreachable);
        };
        let config = self.config.ok_or(Error::Unreachable)?;
        let near = to & config.mask == config.ip & config.mask;
        // An alle gleichzeitig geht nicht.
        if near && (to & !config.mask == 0 || to | config.mask == u32::MAX) || !near && config.gateway == 0 {
            return Err(Error::Unreachable);
        }
        Ok((v4(config.ip), false))
    }
    /// Gehört diese Adresse zu einem Gerät im eigenen Netz, also ohne Umweg über den Router? Antworten gehen dann auch nur dorthin.
    pub fn is_near(&self, ip: u128) -> bool {
        self.way(ip).is_ok_and(|(_, inside)| !inside) && hop(self.config, &self.six, ip) == Some(ip)
    }
    fn is_stream(&self, socket: &Socket) -> bool {
        !matches!(socket.role, Role::Datagrams { .. })
    }
    pub fn is_stream_id(&mut self, id: Id) -> bool {
        self.socket(id).is_ok_and(|socket| !matches!(socket.role, Role::Datagrams { .. }))
    }
    /// `taken` = auch der Port einer bestehenden Verbindung zählt als belegt.
    fn is_free(&self, stream: bool, family: Family, address: Address, taken: bool) -> bool {
        // Damit holt sich der Rechner seine Adresse.
        if !stream && address.port == 68 {
            return false;
        }
        !self.sockets.iter().flat_map(|(_, socket)| socket).any(|other| {
            (taken || !matches!(other.role, Role::Connection(_))) && self.is_stream(other) == stream && other.local.port == address.port
                && family.meets(address.ip, other.family, other.local.ip)
        })
    }
    fn free_port(&self, stream: bool, family: Family, ip: u128) -> Result<u16, Error> {
        // Zufällig, damit niemand von außen die Nummer errät.
        let start = (self.random)() % 16384;
        (0..16384).map(|i| 49152 + ((start + i) % 16384) as u16).find(|&port| self.is_free(stream, family, Address { ip, port }, true)).ok_or(Error::Full)
    }
    pub fn bind(&mut self, id: Id, mut address: Address) -> Result<(), Error> {
        let family = self.socket(id)?.family;
        if address.ip == 0 {
            address.ip = family.any();
        }
        if !family.has(address.ip) || !is_any(address.ip) && !self.is_own(address.ip) {
            return Err(Error::Unreachable);
        }
        let socket = self.socket(id)?;
        if socket.local.port != 0 || !matches!(socket.role, Role::Idle | Role::Datagrams { .. }) {
            return Err(Error::Invalid);
        }
        let stream = !matches!(socket.role, Role::Datagrams { .. });
        if address.port == 0 {
            address.port = self.free_port(stream, family, address.ip)?;
        } else if !self.is_free(stream, family, address, false) {
            return Err(Error::InUse);
        }
        self.socket(id)?.local = address;
        Ok(())
    }
    /// Legt bei Bedarf einen Port fest. Dahinter steht die eigene Adresse für diesen Weg. `answers` = dorthin darf er antworten.
    fn source(&mut self, id: Id, to: Address, answers: bool) -> Result<(Address, bool), Error> {
        let (ip, inside) = self.way(to.ip)?;
        if to.port == 0 {
            return Err(Error::Invalid);
        }
        // Eine Adresse, die der Rechner nicht mehr hat, darf auch niemand mehr als Absender benutzen.
        let own = self.socket(id)?.local.ip;
        let fixed = !is_any(own);
        if !self.socket(id)?.family.covers(own, to.ip) && !fixed || fixed && (!self.is_own(own) || as_v4(own).is_some() != to.is_v4()) {
            return Err(Error::Unreachable);
        }
        // Wer sich auf eine Adresse festgelegt hat, kommt von ihr nicht auf den anderen Weg.
        if fixed && !inside && is_loopback(own) {
            return Err(Error::Unreachable);
        }
        if !answers {
            self.may_out(id, to, inside)?;
        }
        if self.socket(id)?.local.port == 0 {
            self.bind(id, Address::default())?;
        }
        let local = self.socket(id)?.local;
        Ok((Address { ip: if fixed { local.ip } else { ip }, port: local.port }, inside))
    }
    /// `Asking`: Erst muss der Benutzer gefragt werden.
    fn may_out(&mut self, id: Id, to: Address, inside: bool) -> Result<(), Error> {
        let now = self.now;
        let near = !inside && self.is_near(to.ip);
        let socket = self.socket(id)?;
        if inside {
            return Ok(());
        }
        let flow = Flow { incoming: false, tcp: !matches!(socket.role, Role::Datagrams { .. }), own: socket.local.port, peer: to, near };
        let (owner, permission) = (socket.owner, socket.permission);
        let verdict = self.guard.judge(owner, permission, false, &flow);
        self.guard.note(now, owner, &flow, verdict);
        match verdict {
            Verdict::Pass(_) => Ok(()),
            Verdict::Ask => Err(Error::Asking),
            Verdict::Block(_) => Err(Error::Denied),
        }
    }
    /// Beginnt eine Verbindung. Ob sie zustande kommt, zeigt später der Zustand.
    pub fn connect(&mut self, id: Id, to: Address) -> Result<(), Error> {
        self.connect_soon(id, to, false).map(drop)
    }
    /// Mit `soon` beginnt sie auch, wenn der Benutzer erst noch gefragt werden muss, dann ist das Ergebnis `true`. Bis zu einem Ja
    /// geht nichts hinaus, bei einem Nein endet sie. Bei UDP legt es nur das Ziel fest, dafür braucht niemand eine Erlaubnis.
    pub fn connect_soon(&mut self, id: Id, to: Address, soon: bool) -> Result<bool, Error> {
        // Nach einem Fehlschlag darf man es noch einmal versuchen.
        let socket = self.socket(id)?;
        if matches!(&socket.role, Role::Connection(connection) if connection.state == State::Dead && !connection.was_open) {
            socket.role = Role::Idle;
        }
        match &self.socket(id)?.role {
            Role::Listener(..) => return Err(Error::Invalid),
            Role::Connection(connection) => return Err(match connection.state {
                State::Connecting => Error::WouldBlock,
                State::Dead => connection.error.unwrap_or(Error::Reset),
                _ => Error::Connected,
            }),
            Role::Datagrams { .. } if to.port == 0 => {
                if let Role::Datagrams { peer, .. } = &mut self.socket(id)?.role {
                    *peer = None;
                }
                return Ok(false);
            }
            _ => {}
        }
        let socket = self.socket(id)?;
        let (stream, room) = (!matches!(socket.role, Role::Datagrams { .. }), socket.room);
        let mut asks = false;
        let (local, inside) = match self.source(id, to, !stream) {
            Err(Error::Asking) if soon => {
                asks = true;
                self.source(id, to, true)?
            }
            result => result?,
        };
        // Bei UDP geht jetzt noch nichts hinaus, geprüft wird dann jedes Paket.
        if stream && room != 0 {
            self.check_room(room, to, None)?;
        }
        let first = (self.random)();
        let same = |socket: &Socket| matches!(&socket.role, Role::Connection(connection)
            if connection.state != State::Dead && connection.local == local && connection.remote == to);
        if self.sockets.iter().flat_map(|(_, socket)| socket).any(same) {
            return Err(Error::InUse);
        }
        let socket = self.socket(id)?;
        match &mut socket.role {
            Role::Datagrams { peer, received, .. } => {
                *peer = Some(to);
                received.retain(|(from, _)| *from == to);
            }
            role => {
                let mut connection = Connection::connect(local, to, inside, first);
                (connection.nodelay, connection.alive) = (socket.nodelay, socket.alive);
                *role = Role::Connection(Box::new(connection));
            }
        }
        Ok(asks)
    }
    /// Nimmt Verbindungen von Programmen auf diesem Rechner an. Von außen kommen nur welche, wenn der Benutzer es erlaubt hat.
    pub fn listen(&mut self, id: Id, most: usize) -> Result<(), Error> {
        let most = most.clamp(1, 128);
        if self.socket(id)?.local.port == 0 {
            return Err(Error::Invalid);
        }
        match &mut self.socket(id)?.role {
            role @ Role::Idle => *role = Role::Listener(VecDeque::new(), most),
            Role::Listener(_, old) => *old = most,
            Role::Connection(_) => return Err(Error::Connected),
            Role::Datagrams { .. } => return Err(Error::Invalid),
        }
        Ok(())
    }
    pub fn accept(&mut self, id: Id) -> Result<(Id, Address), Error> {
        let Role::Listener(ready, _) = &mut self.socket(id)?.role else { return Err(Error::Invalid) };
        let new = ready.pop_front().ok_or(Error::WouldBlock)?;
        let socket = self.socket(new)?;
        socket.parent = None;
        match &socket.role {
            Role::Connection(connection) => Ok((new, connection.remote)),
            _ => Err(Error::Invalid),
        }
    }
    /// Wie `accept`, aber die Verbindung kommt in einen vorhandenen, noch freien Anschluss desselben Prozesses.
    pub fn accept_into(&mut self, id: Id, target: Id) -> Result<Address, Error> {
        self.can_accept_into(id, target)?;
        let (new, from) = self.accept(id)?;
        // Der Platz der Verbindung wird frei, sie selbst zieht um.
        let Some(socket) = self.sockets[new.0 as usize & 0xffff].1.take() else { return Err(Error::Invalid) };
        let place = self.socket(target)?;
        let (nodelay, alive) = (place.nodelay, place.alive);
        *place = Socket { nodelay, alive, seen: 0, ..socket };
        if let Role::Connection(connection) = &mut place.role {
            (connection.nodelay, connection.alive) = (nodelay, alive);
        }
        Ok(from)
    }
    pub fn can_accept_into(&mut self, id: Id, target: Id) -> Result<(), Error> {
        let listener = self.socket(id)?;
        let (owner, family, listens) = (listener.owner, listener.family, matches!(listener.role, Role::Listener(..)));
        let place = self.socket(target)?;
        let free = matches!(place.role, Role::Idle) && place.local.port == 0;
        if listens && free && place.owner == owner && (place.family == Family::Four) == (family == Family::Four) { Ok(()) } else { Err(Error::Invalid) }
    }
    /// Trennt die Verbindung wie `close`, der Anschluss selbst bleibt und ist frei für eine neue. Mit `keep` behält er seinen
    /// Port. Die alte läuft auf einem anderen Platz aus.
    pub fn renew(&mut self, id: Id, keep: bool, now: u64) -> Result<(), Error> {
        let socket = self.socket(id)?;
        match &socket.role {
            Role::Connection(connection) if !matches!(connection.state, State::Connecting | State::Accepting) => {}
            _ => return Err(Error::NotConnected),
        }
        let fresh = Socket { owner: socket.owner, permission: socket.permission, open: socket.open, family: socket.family, local: if keep { socket.local } else { Address::default() },
            role: Role::Idle, parent: None, seen: 0, nodelay: socket.nodelay, alive: socket.alive, room: socket.room };
        let mut old = core::mem::replace(socket, fresh);
        if let Role::Connection(connection) = &mut old.role {
            connection.leave(now);
        }
        // Ist nirgends Platz, fällt sie weg wie sonst die älteste auslaufende.
        if let Some((round, place)) = self.sockets.iter_mut().find(|(_, socket)| socket.is_none()) {
            (*round, *place) = (round.wrapping_add(1), Some(old));
        } else if self.sockets.len() < MOST_SOCKETS {
            self.sockets.push((1, Some(old)));
        }
        Ok(())
    }
    pub fn local(&mut self, id: Id) -> Result<Address, Error> {
        let socket = self.socket(id)?;
        let local = socket.local;
        Ok(match &socket.role {
            Role::Connection(connection) => connection.local,
            // Mit festem Ziel steht auch die eigene Adresse fest.
            &Role::Datagrams { peer: Some(peer), .. } if is_any(local.ip) => Address { ip: self.way(peer.ip).map_or(local.ip, |(ip, _)| ip), ..local },
            _ => local,
        })
    }
    pub fn peer(&mut self, id: Id) -> Result<Address, Error> {
        match &self.socket(id)?.role {
            Role::Connection(connection) if connection.state == State::Open => Ok(connection.remote),
            Role::Datagrams { peer: Some(peer), .. } => Ok(*peer),
            _ => Err(Error::NotConnected),
        }
    }
    pub fn error(&mut self, id: Id) -> Result<Option<Error>, Error> {
        Ok(match &self.socket(id)?.role {
            Role::Connection(connection) => connection.error,
            _ => None,
        })
    }
    pub fn available(&mut self, id: Id) -> Result<usize, Error> {
        Ok(match &self.socket(id)?.role {
            Role::Connection(connection) => connection.available(),
            Role::Datagrams { received, .. } => received.front().map_or(0, |(_, data)| data.len()),
            _ => 0,
        })
    }
    /// Kleine Stücke sofort senden, statt sie zu sammeln
    pub fn set_nodelay(&mut self, id: Id, on: bool) -> Result<(), Error> {
        let socket = self.socket(id)?;
        socket.nodelay = on;
        if let Role::Connection(connection) = &mut socket.role {
            connection.nodelay = on;
        }
        Ok(())
    }
    /// Changes when a silent peer is asked whether it is still there.
    pub fn set_alive(&mut self, id: Id, change: impl FnOnce(&mut Alive)) -> Result<(), Error> {
        let socket = self.socket(id)?;
        change(&mut socket.alive);
        if let Role::Connection(connection) = &mut socket.role {
            connection.alive = socket.alive;
        }
        Ok(())
    }
    /// `other` = Gegenstelle, falls sie nicht am Anschluss steht
    fn pass(&mut self, id: Id, way: usize, count: usize, other: Option<u128>) {
        let Ok(socket) = self.socket(id) else { return };
        let owner = socket.owner;
        // Was den Rechner nicht verlässt, gehört nicht in den Verlauf.
        let other = match &socket.role {
            Role::Connection(connection) => (!connection.inside).then_some(connection.remote.ip),
            Role::Datagrams { peer, .. } => other.or(peer.map(|peer| peer.ip)),
            _ => None,
        };
        if owner == 0 {
            return;
        }
        self.passed.entry(owner).or_default()[way] += count as u64;
        if count > 0 && self.meter.watches(owner) {
            if let Some(ip) = other.filter(|&ip| !self.is_own(ip)) {
                self.meter.add(owner, ip, way, count);
            }
        }
    }
    /// Hat ein Nameserver dem Prozess eben eine Adresse genannt, heißt sie im Verlauf so.
    fn overhear(&mut self, id: Id, from: Address, bytes: &[u8]) {
        let Ok(&mut Socket { owner, role: Role::Datagrams { .. }, .. }) = self.socket(id) else { return };
        if from.port != 53 || !self.meter.watches(owner) {
            return;
        }
        if !self.is_name_server(from.ip) {
            return;
        }
        if let Some((name, addresses)) = dns::told(bytes) {
            self.meter.learn(owner, &name, &addresses);
        }
    }
    pub fn send(&mut self, id: Id, bytes: &[u8], now: u64) -> Result<usize, Error> {
        let count = self.send_open(id, bytes, now)?;
        self.pass(id, 1, count, None);
        Ok(count)
    }
    pub fn send_to(&mut self, id: Id, bytes: &[u8], to: Address, now: u64) -> Result<usize, Error> {
        let count = self.send_there(id, bytes, to, now)?;
        self.pass(id, 1, count, Some(to.ip));
        Ok(count)
    }
    fn send_open(&mut self, id: Id, bytes: &[u8], now: u64) -> Result<usize, Error> {
        let (limit, plenty) = (self.limit(), (self.plenty)());
        match &mut self.socket(id)?.role {
            Role::Connection(connection) if plenty || connection.state != State::Open => connection.send(bytes, limit),
            Role::Connection(_) => Err(Error::Full),
            Role::Datagrams { peer: Some(peer), .. } => {
                let peer = *peer;
                self.send_there(id, bytes, peer, now)
            }
            _ => Err(Error::NotConnected),
        }
    }
    fn send_there(&mut self, id: Id, bytes: &[u8], to: Address, now: u64) -> Result<usize, Error> {
        if !matches!(self.socket(id)?.role, Role::Datagrams { .. }) {
            return self.send_open(id, bytes, now); // Bei einer Verbindung steht das Ziel fest.
        }
        // Nur, was ungeteilt passt
        let mtu = self.six.as_ref().filter(|_| !self.is_own(to.ip)).map_or(wire::MTU, |six| six.mtu);
        if bytes.len() > if to.is_v4() { wire::MTU - 28 } else { mtu - 48 } {
            return Err(Error::TooLong);
        }
        if let Role::Datagrams { shut: [_, true], .. } = self.socket(id)?.role {
            return Err(Error::Shut);
        }
        if !(self.plenty)() {
            return Err(Error::Full);
        }
        let answers = matches!(&self.socket(id)?.role, Role::Datagrams { callers, .. } if callers.iter().any(|&(address, since)| address == to && now < since + ANSWER_TIME));
        let (from, inside) = self.source(id, to, answers)?;
        let room = self.socket(id)?.room;
        if room != 0 && !answers {
            self.check_room(room, to, Some(bytes))?;
        }
        // Die Antwort an jemanden, der von sich aus kam, macht ihn nicht zu einem, den das Programm gefragt hat.
        if !inside && !answers || !inside && self.may_out(id, to, inside).is_ok() {
            let Role::Datagrams { contacts, .. } = &mut self.socket(id)?.role else { return Err(Error::Invalid) };
            contacts.retain(|&(address, since)| address != to && now < since + ANSWER_TIME);
            if contacts.len() >= MOST_CONTACTS {
                contacts.remove(0);
            }
            contacts.push((to, now));
        }
        let packet = self.packet(from.ip, to.ip, wire::UDP, &wire::udp(from, to, bytes));
        self.route(now, to.ip, inside, packet);
        Ok(bytes.len())
    }
    /// Hebt ein UDP-Paket auf, das erst nach einem Ja des Benutzers hinaus darf. Wird es zu viel, fällt es weg wie auf einer
    /// vollen Leitung.
    pub fn hold(&mut self, id: Id, bytes: &[u8], to: Option<Address>) -> Result<usize, Error> {
        let Role::Datagrams { peer, .. } = &self.socket(id)?.role else { return Err(Error::Invalid) };
        let to = to.or(*peer).ok_or(Error::NotConnected)?;
        // Wie beim Schicken steht danach der Port fest, unter dem die Antwort kommt.
        self.source(id, to, true)?;
        let plenty = (self.plenty)();
        if let Role::Datagrams { held, .. } = &mut self.socket(id)?.role {
            if plenty && held.len() < MOST_HELD {
                held.push((to, bytes.into()));
            }
        }
        Ok(bytes.len())
    }
    /// Der Benutzer hat Ja gesagt: Was liegen blieb, geht hinaus.
    fn release(&mut self, now: u64) {
        for at in 0..self.sockets.len() {
            let (round, Some(Socket { role: Role::Datagrams { held, .. }, .. })) = &mut self.sockets[at] else { continue };
            let (id, held) = (id_of(*round, at), core::mem::take(held));
            for (to, bytes) in held {
                // Noch keine Antwort, und auch keine Regel sagt etwas dazu.
                if self.way(to.ip).is_ok_and(|(_, inside)| self.may_out(id, to, inside) == Err(Error::Asking)) {
                    if let Ok(Socket { role: Role::Datagrams { held, .. }, .. }) = self.socket(id) {
                        held.push((to, bytes));
                    }
                    continue;
                }
                let _ = self.send_to(id, &bytes, to, now); // Gibt es den Weg nicht mehr, ist das Paket eben verloren.
            }
        }
    }
    /// Länge und Absender. Ist `into` für ein UDP-Paket zu klein, geht der Rest verloren, die Länge bleibt die echte.
    pub fn receive(&mut self, id: Id, into: &mut [u8], keep: bool) -> Result<(usize, Address), Error> {
        let (count, from) = self.take(id, into, keep)?;
        if !keep {
            self.pass(id, 0, count, Some(from.ip));
            self.overhear(id, from, &into[..count.min(into.len())]);
        }
        Ok((count, from))
    }
    fn take(&mut self, id: Id, into: &mut [u8], keep: bool) -> Result<(usize, Address), Error> {
        let limit = self.limit();
        match &mut self.socket(id)?.role {
            Role::Connection(connection) => Ok((connection.receive(into, keep, limit)?, connection.remote)),
            Role::Datagrams { shut: [true, _], .. } => Err(Error::Shut),
            Role::Datagrams { received, .. } => {
                let (from, data) = received.front().ok_or(Error::WouldBlock)?;
                let (count, result) = (data.len().min(into.len()), (data.len(), *from));
                into[..count].copy_from_slice(&data[..count]);
                if !keep {
                    received.pop_front();
                }
                Ok(result)
            }
            _ => Err(Error::NotConnected),
        }
    }
    pub fn shut(&mut self, id: Id, reading: bool, writing: bool) -> Result<(), Error> {
        match &mut self.socket(id)?.role {
            Role::Connection(connection) if connection.state == State::Open => {
                if reading {
                    connection.stop_listening();
                }
                if writing {
                    connection.finish();
                }
                Ok(())
            }
            Role::Datagrams { shut, received, .. } => {
                *shut = [shut[0] || reading, shut[1] || writing];
                if reading {
                    received.clear();
                }
                Ok(())
            }
            _ => Err(Error::NotConnected),
        }
    }
    fn state_of(socket: &Socket, limit: usize) -> u32 {
        let bit = |set, bit| if set { bit } else { 0 };
        match &socket.role {
            Role::Idle => 0,
            Role::Listener(ready, _) => bit(!ready.is_empty(), INCOMING | READABLE),
            Role::Datagrams { received, shut, .. } => WRITABLE | bit(!received.is_empty(), READABLE | DATA) | bit(shut[0], READABLE),
            Role::Connection(connection) => {
                let dead = connection.state == State::Dead;
                // Ab ein paar Paketen Platz lohnt es sich weiterzuschreiben. Auch ein Fehler soll dabei sofort auffallen.
                // Wer selbst abgeschaltet hat, soll nicht ewig warten, sondern es beim nächsten Aufruf erfahren.
                bit(connection.space(limit) >= limit.min(8192) / 2 || dead && connection.was_open || connection.finished, WRITABLE) | bit(connection.state == State::Open, CONNECTED)
                    | bit(connection.available() > 0 || connection.peer_finished || connection.deaf || dead, READABLE)
                    | bit(connection.available() > 0, DATA) | bit(connection.peer_finished, FINISHED) | bit(dead, FAILED)
                    | bit(dead && !connection.was_open, UNOPENED)
            }
        }
    }
    pub fn state(&mut self, id: Id) -> Result<u32, Error> {
        let limit = self.limit();
        Ok(Self::state_of(self.socket(id)?, limit))
    }
    /// Meldet jeden Anschluss, dessen Zustand sich seit dem letzten Mal geändert hat.
    pub fn changes(&mut self, mut tell: impl FnMut(Id, u32)) {
        let limit = self.limit();
        for (at, (round, socket)) in self.sockets.iter_mut().enumerate() {
            let Some(socket) = socket else { continue };
            let state = Self::state_of(socket, limit);
            if state != socket.seen {
                socket.seen = state;
                tell(id_of(*round, at), state);
            }
        }
    }

    /// Alle Anschlüsse, die ein Programm offen hat
    pub fn listed(&self) -> Vec<Listed> {
        self.sockets.iter().flat_map(|(_, socket)| socket).filter(|socket| socket.owner != 0).map(|socket| {
            let (state, local, peer) = match &socket.role {
                Role::Idle => (1, socket.local, Address::default()),
                Role::Listener(..) => (2, socket.local, Address::default()),
                Role::Datagrams { peer, .. } => (0, socket.local, peer.unwrap_or_default()),
                Role::Connection(connection) => (match connection.state {
                    State::Connecting => 3,
                    State::Accepting => 4,
                    State::Dead => 1,
                    State::Open => match (connection.finished, connection.peer_finished) {
                        (false, false) => 5,
                        (true, false) => 6,
                        (false, true) => 8,
                        (true, true) => 10,
                    },
                }, connection.local, connection.remote),
            };
            Listed { owner: socket.owner, state, local, peer }
        }).collect()
    }

    // Weg der Pakete

    fn packet(&mut self, from: u128, to: u128, protocol: u8, content: &[u8]) -> Vec<u8> {
        let (Some(from), Some(to)) = (as_v4(from), as_v4(to)) else { return wire::ip6(from, to, protocol, 64, content) };
        self.number = self.number.wrapping_add(1);
        wire::ip(from, to, protocol, self.number, content)
    }
    pub fn frame(&mut self) -> Option<Vec<u8>> {
        self.frames.pop_front()
    }
    fn put(&mut self, to: Mac, kind: u16, content: &[u8]) {
        if self.frames.len() < MOST_FRAMES {
            self.frames.push_back(wire::frame(to, self.mac, kind, content));
        }
    }
    fn put_packet(&mut self, to: Mac, packet: &[u8]) {
        self.put(to, if packet[0] >> 4 == 6 { wire::IPV6 } else { wire::IPV4 }, packet);
    }
    /// Was IPv6 für sich selbst zu sagen hat
    fn put_six(&mut self) {
        for (to, packet) in self.six.as_mut().map(|six| core::mem::take(&mut six.out)).unwrap_or_default() {
            self.put(to, wire::IPV6, &packet);
        }
    }
    fn ask(&mut self, ip: u128) {
        let Some(ip) = as_v4(ip) else {
            if let Some(six) = &mut self.six {
                six.ask(ip);
            }
            return self.put_six();
        };
        let Some(config) = self.config else { return };
        let question = wire::Arp { asks: true, from: (self.mac, config.ip), to: ([0; 6], ip) };
        self.put(EVERYONE, wire::ARP, &wire::arp(&question));
    }
    fn route(&mut self, now: u64, to: u128, inside: bool, packet: Vec<u8>) {
        // Kleine, vor allem Bestätigungen, kommen auch bei knappem Speicher durch, sonst würde er nie wieder frei.
        if packet.len() > 256 && !(self.plenty)() {
            return;
        }
        if inside {
            if self.inner.len() < MOST_FRAMES {
                self.inner.push_back(packet);
            }
            return;
        }
        let Some(next) = hop(self.config, &self.six, to) else { return };
        self.outside.ask(now, to, &packet);
        if let Some(neighbour) = self.neighbours.iter_mut().find(|neighbour| neighbour.ip == next) {
            match neighbour.mac {
                Some(mac) if now < neighbour.until => return self.put_packet(mac, &packet),
                Some(_) => {
                    // Veraltet: neu fragen
                    (neighbour.mac, neighbour.until, neighbour.tries) = (None, now + 1000, 1);
                    neighbour.waiting.push(packet);
                    return self.ask(next);
                }
                None if neighbour.waiting.len() < MOST_WAITING => neighbour.waiting.push(packet),
                None => {}
            }
            return;
        }
        if self.neighbours.len() >= MOST_NEIGHBOURS {
            // Der, der am längsten nichts mehr gesagt hat
            let oldest = self.neighbours.iter().enumerate().min_by_key(|(_, neighbour)| neighbour.until).map_or(0, |(at, _)| at);
            self.neighbours.swap_remove(oldest);
        }
        self.neighbours.push(Neighbour { ip: next, mac: None, until: now + 1000, tries: 1, waiting: Vec::from([packet]) });
        self.ask(next);
    }

    /// Ein Rahmen von der Leitung
    pub fn receive_frame(&mut self, now: u64, frame: &[u8]) {
        let Some((to, sender, kind, content)) = wire::read_frame(frame) else { return };
        // Gruppen gibt es nur bei IPv6, für die Fragen der Nachbarn.
        if to != self.mac && to != EVERYONE && !(kind == wire::IPV6 && to[..2] == [0x33; 2]) {
            return;
        }
        match kind {
            wire::ARP => self.arp(now, content),
            wire::IPV4 => {
                let Some(packet) = wire::read_ip(content) else { return };
                if self.dhcp_answer(now, &packet) {
                    return;
                }
                // Nur an unsere Adresse. Was angeblich von hier kommt, ist gefälscht.
                let own = self.config.is_some_and(|config| v4(config.ip) == packet.to);
                if own {
                    self.outside.hear(now, packet.from);
                }
                if to == EVERYONE || !own || self.is_own(packet.from) || !is_host(packet.from) || !self.deliver(now, &packet, false) {
                    self.refused += 1;
                }
            }
            wire::IPV6 => {
                let Some(packet) = wire::read_ip6(content) else { return };
                let Some(six) = &mut self.six else { return };
                if packet.protocol == wire::ICMP6 {
                    // Auch hier kein Ping und keine Fehlermeldung, nur was Nachbarn und Router voneinander wissen müssen.
                    let before = six.out.len();
                    let found = six.receive(now, sender, &packet);
                    let used = found.is_some() || six.out.len() > before;
                    // Wer als Router spricht, zeigt dabei seine Karte.
                    let gateway = six.config().gateway;
                    if let Some((_, mac)) = found.filter(|found| gateway != 0 && found.0 == gateway) {
                        self.watch.claim(now, gateway, mac);
                    } else if gateway != 0 && packet.from == gateway && packet.hops == 255 && packet.content.first() == Some(&134) && wire::is_icmp6(&packet) {
                        self.watch.claim(now, gateway, sender);
                    }
                    if let Some((ip, mac)) = found {
                        self.found(now, ip, mac);
                    } else if !used && packet.content.first().is_some_and(|kind| !(130..=143).contains(kind)) {
                        self.refused += 1;
                    }
                    self.put_six();
                    return self.check_own(false);
                }
                let own = six.is_own(packet.to);
                let packet = Ip { from: packet.from, to: packet.to, protocol: packet.protocol, content: packet.content };
                if own {
                    self.outside.hear(now, packet.from);
                }
                if to != self.mac || !own || self.is_own(packet.from) || !is_host(packet.from) || !self.deliver(now, &packet, false) {
                    self.refused += 1;
                }
            }
            _ => {}
        }
    }
    fn arp(&mut self, now: u64, bytes: &[u8]) {
        let Some(arp) = wire::read_arp(bytes) else { return };
        // Nur wer dieselbe Adresse und denselben Router hat, ist das bekannte Netz.
        let own = self.mac;
        if let Some(known) = self.look.as_ref().filter(|_| !arp.asks && arp.to.0 == own).and_then(|look| look.known.iter().find(|known| (known.router, known.gateway) == arp.from)).copied() {
            self.look = None;
            (self.mac, self.host) = (known.mac, known.named.then(|| self.called.clone()));
            return self.start(now);
        }
        let Some(config) = self.config else { return };
        if config.gateway != 0 && arp.from.1 == config.gateway {
            self.watch.claim(now, v4(config.gateway), arp.from.0);
        }
        if arp.to.1 != config.ip {
            return;
        }
        if arp.asks {
            // Unsere Adresse muss man erfahren, sonst kämen keine Antworten an. Gemerkt wird dabei nichts.
            let answer = wire::Arp { asks: false, from: (self.mac, config.ip), to: arp.from };
            return self.put(arp.from.0, wire::ARP, &wire::arp(&answer));
        }
        if arp.from.0[0] & 1 == 0 { // Adresse eines einzelnen Geräts
            self.found(now, v4(arp.from.1), arp.from.0);
        }
    }
    /// Ein Nachbar sagt, wo er zu finden ist. Es zählt nur, wonach wir gerade gefragt haben.
    fn found(&mut self, now: u64, ip: u128, mac: Mac) {
        let Some(neighbour) = self.neighbours.iter_mut().find(|neighbour| neighbour.ip == ip && neighbour.mac.is_none()) else { return };
        neighbour.mac = Some(mac);
        neighbour.until = now + NEIGHBOUR_TIME;
        // Steckt das Kabel inzwischen woanders, antwortet unter derselben Adresse ein anderer Router.
        if let Some(router) = self.router.as_mut().filter(|router| router.0 == ip) {
            router.1 = mac;
        }
        for packet in core::mem::take(&mut neighbour.waiting) {
            self.put_packet(mac, &packet);
        }
    }
    /// `false`, wenn die Firewall es abweist oder es zu nichts gehört
    fn deliver(&mut self, now: u64, packet: &Ip, inside: bool) -> bool {
        match packet.protocol {
            wire::UDP => self.datagram(now, packet, inside),
            wire::TCP => wire::read_tcp(packet).is_some_and(|segment| self.segment(now, packet, &segment, inside)),
            // Auch kein Ping. Niemand muss wissen, dass es uns gibt.
            _ => false,
        }
    }
    fn datagram(&mut self, now: u64, packet: &Ip, inside: bool) -> bool {
        let Some((from, to, data)) = wire::read_udp(packet) else { return false };
        let (limit, plenty) = (self.limit(), (self.plenty)());
        let from = Address { ip: packet.from, port: from };
        let near = self.is_near(from.ip);
        let sender = self.sockets.iter().flat_map(|(_, socket)| socket).find(|socket| inside && socket.local.port == from.port
            && !self.is_stream(socket) && socket.family.covers(socket.local.ip, from.ip)).map_or(0, |socket| socket.room);
        let told = if !inside && from.port == 53 && self.is_name_server(from.ip) { dns::told(data) } else { None };
        for socket in self.sockets.iter_mut().flat_map(|(_, socket)| socket) {
            let Role::Datagrams { received, peer, contacts, callers, shut, .. } = &mut socket.role else { continue };
            if socket.local.port != to || !socket.family.covers(socket.local.ip, packet.to) {
                continue;
            }
            let asked = contacts.iter().any(|&(address, since)| address == from && now < since + ANSWER_TIME);
            let flow = Flow { incoming: false, tcp: false, own: to, peer: from, near };
            let asked = asked && (inside || self.guard.judge(socket.owner, socket.permission, socket.open, &flow).passes());
            let flow = Flow { incoming: true, ..flow };
            let verdict = self.guard.judge(socket.owner, socket.permission, socket.open, &flow);
            if !inside && !asked {
                self.guard.note(now, socket.owner, &flow, verdict);
            }
            if !may_enter(inside, asked, verdict.passes()) || peer.is_some_and(|peer| peer != from) {
                return false;
            }
            if inside && sender != socket.room && socket.room != 0 && sender != 0 {
                return false; // Zwei Agenten treffen sich nicht.
            }
            // Was der Nameserver sagt, gilt im ganzen Raum, ob es das Programm liest oder nicht.
            if let (Some(room), Some((name, addresses))) = (self.rooms.get_mut(&socket.room), &told) {
                room.heard.add(&name.to_ascii_lowercase(), addresses);
            }
            if if inside { socket.room != 0 && sender == 0 } else { !asked } {
                callers.retain(|&(address, since)| address != from && now < since + ANSWER_TIME);
                if callers.len() >= MOST_CONTACTS {
                    callers.remove(0);
                }
                callers.push((from, now));
            }
            let used: usize = received.iter().map(|(_, data)| cost(data.len())).sum();
            if plenty && !shut[0] && received.len() < MOST_DATAGRAMS && used + cost(data.len()) <= limit {
                received.push_back((from, data.into()));
            }
            return true;
        }
        // An alle gerichtetes Rauschen gehört nicht in die Liste.
        if !inside && self.is_own(packet.to) {
            self.guard.note(now, 0, &Flow { incoming: true, tcp: false, own: to, peer: from, near }, Verdict::Block(Why::Nothing));
        }
        false
    }
    fn segment(&mut self, now: u64, packet: &Ip, segment: &Segment<&[u8]>, inside: bool) -> bool {
        // Nicht angenommen heißt nicht bestätigt, es kommt also später noch einmal.
        if !segment.data.is_empty() && !(self.plenty)() {
            return true;
        }
        let (limit, first) = (self.limit(), (self.random)());
        let (local, remote) = (Address { ip: packet.to, port: segment.to }, Address { ip: packet.from, port: segment.from });
        let mut listener = None;
        for (at, (round, socket)) in self.sockets.iter_mut().enumerate() {
            let Some(socket) = socket else { continue };
            let id = id_of(*round, at);
            match &mut socket.role {
                Role::Connection(connection) if connection.local == local && connection.remote == remote => {
                    if connection.state == State::Dead {
                        continue;
                    }
                    if connection.inside != inside || !may_enter(inside, true, false) {
                        return false;
                    }
                    let before = connection.state;
                    connection.segment(now, segment, limit);
                    let (state, parent) = (connection.state, socket.parent);
                    if before == State::Accepting && state == State::Open {
                        if let Some(Ok(Socket { role: Role::Listener(ready, _), .. })) = parent.map(|parent| self.socket(parent)) {
                            ready.push_back(id);
                        }
                    }
                    return true;
                }
                Role::Listener(..) if socket.local.port == local.port && socket.family.covers(socket.local.ip, local.ip) => {
                    listener = Some((id, socket.owner, socket.permission, socket.open, socket.family, (socket.nodelay, socket.alive), socket.room));
                }
                _ => {}
            }
        }
        let starts = segment.flags & (SYN | ACK | RST | FIN) == SYN;
        let mut open = inside;
        if !inside && starts && self.is_own(local.ip) {
            let flow = Flow { incoming: true, tcp: true, own: local.port, peer: remote, near: self.is_near(remote.ip) };
            // Ein Anschluss im Raum eines Agenten ist von außen nie zu erreichen, auch nicht mit einer Regel.
            let (owner, verdict) = match listener {
                Some((_, owner, permission, open, _, _, 0)) => (owner, self.guard.judge(owner, permission, open, &flow)),
                Some((_, owner, ..)) => (owner, Verdict::Block(Why::No)),
                None => (0, Verdict::Block(Why::Nothing)),
            };
            self.guard.note(now, owner, &flow, verdict);
            open = verdict.passes();
        }
        if !may_enter(inside, false, open) {
            return false;
        }
        // Ab hier nur noch Programme auf demselben Rechner und neue Verbindungen, die der Benutzer erlaubt hat
        if segment.has(RST) {
            return true;
        }
        if segment.flags & (SYN | ACK) == SYN {
            if let Some((parent, owner, permission, open, family, (nodelay, alive), room)) = listener {
                // Seit dem Verbinden kann hier ein anderer angefangen haben zu warten.
                let caller = self.sockets.iter().flat_map(|(_, socket)| socket).find(|socket| matches!(&socket.role, Role::Connection(connection)
                    if inside && connection.local == remote && connection.remote == local)).map_or(0, |socket| socket.room);
                if caller != 0 && !self.may_go(caller, true, local) {
                    return false;
                }

                let waiting = self.sockets.iter().flat_map(|(_, socket)| socket).filter(|socket| socket.parent == Some(parent)).count();
                let Ok(Socket { role: Role::Listener(_, most), .. }) = self.socket(parent) else { return false };
                if waiting < *most {
                    let mut connection = Connection::accept(local, remote, inside, first, segment, limit);
                    (connection.nodelay, connection.alive, connection.entered) = (nodelay, alive, !inside);
                    // Ist kein Platz, versucht es die andere Seite noch einmal.
                    let _ = self.add(Socket { owner, permission, open, family, local, role: Role::Connection(Box::new(connection)),
                        parent: Some(parent), seen: 0, nodelay, alive, room });
                }
                return true;
            }
        }
        // Dahinter ist niemand. Das erfahren nur eigene Programme, nach außen bleibt es still.
        let (number, ack, flags) = if segment.has(ACK) { (segment.ack, 0, RST) } else {
            (0, segment.number.wrapping_add(segment.data.len() as u32 + segment.has(SYN) as u32), RST | ACK)
        };
        let answer = Segment { from: segment.to, to: segment.from, number, ack, flags, ..Segment::default() };
        let packet = self.packet(packet.to, packet.from, wire::TCP, &wire::tcp(packet.to, packet.from, &answer));
        self.route(now, remote.ip, true, packet);
        true
    }

    fn dhcp_answer(&mut self, now: u64, packet: &Ip) -> bool {
        let Some((67, 68, data)) = wire::read_udp(packet).filter(|_| packet.protocol == wire::UDP) else { return false };
        let random = (self.random)();
        let Some(dhcp) = &mut self.dhcp else { return false };
        match dhcp.receive(now, self.mac, random, as_v4(packet.from).unwrap_or(0), data) {
            News::Nothing => {}
            News::Has(config) => self.set_config(Some(config)),
            News::Lost => self.set_config(None),
        }
        if let (Some(dhcp), Some(config)) = (&self.dhcp, &self.config) {
            if let Some((server, other, router)) = dhcp.rival(config) {
                self.watch.tell(Sign::TwoServers { server, other, router });
            }
            if !dhcp.proxy.is_empty() {
                self.watch.tell(Sign::Proxy(dhcp.proxy.clone()));
            }
        }
        true
    }
    pub fn set_config(&mut self, config: Option<Config>) {
        let before = core::mem::replace(&mut self.config, config);
        if before.map(|config| config.ip) == config.map(|config| config.ip) {
            return;
        }
        self.neighbours.retain(|neighbour| as_v4(neighbour.ip).is_none());
        self.outside = Outside::default();
        self.check_own(true);
        for socket in self.sockets.iter_mut().flat_map(|(_, socket)| socket) {
            if let Role::Datagrams { contacts, .. } = &mut socket.role {
                contacts.retain(|(address, _)| !address.is_v4());
            }
        }
    }
    /// Beendet Verbindungen, deren eigene Adresse es nicht mehr gibt. Unter ihr antwortet niemand mehr.
    fn check_own(&mut self, four: bool) {
        let (config, six) = (self.config, &self.six);
        let own = |ip| is_loopback(ip) || match as_v4(ip) {
            Some(ip) => config.is_some_and(|config| config.ip == ip),
            None => six.as_ref().is_some_and(|six| six.is_own(ip)),
        };
        for socket in self.sockets.iter_mut().flat_map(|(_, socket)| socket) {
            match &mut socket.role {
                Role::Connection(connection) if connection.local.is_v4() == four && !own(connection.local.ip) => connection.abort(Error::Unreachable, false),
                _ => {}
            }
        }
    }
    /// Woran sich dieses Netz erkennen lässt: der Router, und wie es sich nennt. `None`: noch nicht zu sagen, oder es gibt keinen.
    pub fn place(&mut self, now: u64) -> Option<(Mac, &str)> {
        let four = self.config.map_or(0, |config| config.gateway);
        let ip = match self.config6().gateway {
            _ if four != 0 => v4(four),
            // Am Anfang ist IPv6 oft schneller. Kommt noch eine Adresse über IPv4, zählt deren Router.
            0 => return None,
            _ if self.config.is_none() && self.dhcp.is_some() && now < self.line_since + PATIENCE => return None,
            ip => ip,
        };
        if self.router.is_none_or(|router| router.0 != ip) {
            match self.neighbours.iter().find(|neighbour| neighbour.ip == ip) {
                Some(neighbour) => self.router = neighbour.mac.map(|mac| (ip, mac)),
                None => {
                    self.router = None;
                    self.seek(ip, now);
                }
            }
        }
        let name = self.dhcp.as_ref().filter(|_| four != 0).map_or("", |dhcp| &dhcp.name);
        self.router.map(|(_, mac)| (mac, name))
    }
    pub fn has_line(&self) -> bool {
        self.line
    }
    /// Was selbst eingetragen ist. `None`: Die Adresse kommt von selbst.
    pub fn manual(&self) -> Option<Manual> {
        self.manual
    }
    /// Wie lange der Router noch Zeit hat, neue Werte zu bestätigen
    pub fn trial(&self, now: u64) -> Option<u64> {
        self.trial.map(|(until, _)| until.saturating_sub(now))
    }
    /// Trägt die Adresse selbst ein oder holt sie mit `None` wieder von selbst. Mit `tries` gilt sie nur auf Probe: Antwortet der Router
    /// nicht, kommen die alten Werte zurück, sonst säße jemand nach einem Tippfehler ohne Netz da.
    pub fn set_manual(&mut self, manual: Option<Manual>, tries: bool, now: u64) -> Result<(), Error> {
        if manual.is_some_and(|manual| !manual.config.is_good()) {
            return Err(Error::Invalid);
        }
        // Läuft schon eine Probe, war auch deren Vorgänger noch nicht bestätigt.
        let before = self.trial.take().map_or(self.manual, |(_, before)| before);
        if manual == self.manual && manual == before {
            return Ok(());
        }
        let gateway = manual.map_or(0, |manual| manual.config.gateway);
        self.trial = (tries && self.line && gateway != 0).then_some((now + TRIAL, before));
        // Was früher bekannt war, belegt nicht, dass der Router jetzt antwortet.
        self.neighbours.retain(|neighbour| neighbour.ip != v4(gateway));
        self.apply(manual);
        Ok(())
    }
    fn apply(&mut self, manual: Option<Manual>) {
        self.manual = manual;
        let starts = self.line && self.look.is_none();
        self.dhcp = (starts && manual.is_none()).then(|| Dhcp::new((self.random)(), self.host.clone()));
        self.set_config(manual.filter(|_| starts).map(|manual| manual.config));
    }
    /// Hat der Router auf die neuen Werte geantwortet?
    fn check_trial(&mut self, now: u64) {
        let (Some((until, before)), Some(Manual { config, .. })) = (self.trial, self.manual) else { return };
        let ip = v4(config.gateway);
        match self.neighbours.iter().find(|neighbour| neighbour.ip == ip) {
            Some(neighbour) if neighbour.mac.is_some() => self.trial = None,
            _ if now >= until => {
                self.trial = None;
                self.apply(before);
            }
            Some(_) => {}
            None => self.seek(ip, now),
        }
    }
    /// Fragt, wo dieser Nachbar zu finden ist, ohne ihm schon etwas zu schicken.
    fn seek(&mut self, ip: u128, now: u64) {
        if self.neighbours.len() < MOST_NEIGHBOURS {
            self.neighbours.push(Neighbour { ip, mac: None, until: now + 1000, tries: 1, waiting: Vec::new() });
            self.ask(ip);
        }
    }
    /// Die Adresse der Karte, die gerade gilt
    pub fn mac(&self) -> Mac {
        self.mac
    }
    /// Nennt der PC in diesem Netz seinen Namen?
    pub fn is_named(&self) -> bool {
        self.host.is_some()
    }
    /// Steckt das Kabel ein. Der PC zeigt sich mit `mac` und ohne Namen, außer der Router ist einer von `known`.
    pub fn connect_line(&mut self, mac: Mac, known: Vec<Known>, now: u64) {
        if self.has_line() {
            return;
        }
        (self.mac, self.host) = (mac, None);
        self.look = (!known.is_empty()).then_some(Look { until: now + LOOK, again: now, known });
        self.set_line(true, now);
    }
    /// Zeigt sich ab jetzt so. Mit einer anderen Adresse der Karte ist er für das Netz ein anderes Gerät, also beginnt dort alles von vorn.
    pub fn show_as(&mut self, mac: Mac, host: Option<String>, now: u64) {
        if self.mac == mac {
            if let Some(dhcp) = self.dhcp.as_mut().filter(|_| self.host != host) {
                dhcp.call(now, host.clone());
            }
            self.host = host;
            return;
        }
        (self.mac, self.host, self.look) = (mac, host, None);
        self.start(now);
    }
    /// Beginnt in diesem Netz von vorn.
    fn start(&mut self, now: u64) {
        self.six = (self.line && self.look.is_none()).then(|| Box::new(Discovery::new(self.mac, self.random)));
        self.line_since = now;
        self.neighbours.clear();
        self.frames.clear();
        self.router = None;
        self.apply(self.manual);
        self.check_own(false);
        self.outside = Outside::default();
        self.watch = Watch::default();
    }
    /// Fragt nach den bekannten Routern. Als Absender steht dabei keine IP-Adresse, wie bei der Prüfung, ob eine frei ist (RFC 5227).
    fn look(&mut self, now: u64) {
        let Some(look) = &mut self.look else { return };
        if now >= look.until {
            self.look = None;
            return self.start(now);
        }
        if now < look.again {
            return;
        }
        look.again = now + LOOK_AGAIN;
        for ip in look.known.iter().map(|known| known.gateway).collect::<Vec<_>>() {
            let question = wire::Arp { asks: true, from: (self.mac, 0), to: ([0; 6], ip) };
            self.put(EVERYONE, wire::ARP, &wire::arp(&question));
        }
    }
    /// Zieht das Kabel, ohne es zu ziehen, oder steckt es wieder ein.
    pub fn set_line(&mut self, on: bool, now: u64) {
        if on == self.has_line() {
            return;
        }
        self.line = on;
        if !on {
            self.look = None;
        }
        // Ohne Leitung bestätigt niemand mehr etwas.
        self.manual = self.trial.take().map_or(self.manual, |(_, before)| before);
        self.start(now);
    }
    pub fn names6(&self) -> [u128; 2] {
        self.six.as_ref().map_or([0; 2], |six| six.names)
    }
    pub fn config6(&self) -> Config6 {
        self.six.as_ref().map(|six| six.config()).unwrap_or_default()
    }

    /// Erledigt alles Fällige. Danach stehen Rahmen zum Senden bereit, spätestens zur Zeit im Ergebnis soll es weitergehen.
    pub fn run(&mut self, now: u64) -> u64 {
        self.now = now;
        self.look(now);
        if let Some(dhcp) = &mut self.dhcp {
            let (message, lost) = dhcp.poll(now, self.mac, (self.random)());
            if lost {
                self.set_config(None);
            }
            if let Some((message, Some((own, server)))) = message {
                let (from, to) = (Address { ip: v4(own), port: 68 }, Address { ip: v4(server), port: 67 });
                let packet = self.packet(from.ip, to.ip, wire::UDP, &wire::udp(from, to, &message));
                self.route(now, to.ip, false, packet);
            } else if let Some((message, None)) = message {
                let (from, to) = (Address { ip: V4, port: 68 }, Address { ip: v4(u32::MAX), port: 67 });
                let packet = self.packet(from.ip, to.ip, wire::UDP, &wire::udp(from, to, &message));
                self.put(EVERYONE, wire::IPV4, &packet);
            }
        }
        if self.six.as_mut().is_some_and(|six| six.poll(now)) {
            self.check_own(false);
        }
        self.put_six();
        self.neighbour_timers(now);
        self.check_trial(now);
        for ip in self.watch.run(now) {
            self.ask(ip);
        }
        for (_, socket) in &mut self.sockets {
            if let Some(Socket { role: Role::Connection(connection), .. }) = socket {
                connection.timers(now);
            }
        }
        self.release(now);
        for _ in 0..ROUNDS {
            self.transmit(now);
            if self.inner.is_empty() {
                break;
            }
            for packet in core::mem::take(&mut self.inner) {
                if let Some(packet) = wire::read_any(&packet) {
                    self.deliver(now, &packet, true);
                }
            }
        }
        self.clean(now);
        let sockets = self.sockets.iter().filter_map(|(_, socket)| match &socket.as_ref()?.role {
            Role::Connection(connection) => connection.deadline(),
            _ => None,
        });
        let neighbours = self.neighbours.iter().filter(|neighbour| neighbour.mac.is_none()).map(|neighbour| neighbour.until);
        let more = (!self.inner.is_empty()).then_some(now);
        let six = self.six.as_ref().map(|six| six.deadline());
        let look = self.look.as_ref().map(|look| look.again.min(look.until));
        sockets.chain(look).chain([self.watch.deadline()]).chain(neighbours).chain(self.dhcp.as_ref().map(Dhcp::deadline)).chain(six).chain(more).chain(self.trial.map(|(until, _)| until)).min().unwrap_or(u64::MAX)
    }
    fn transmit(&mut self, now: u64) {
        let limit = self.limit();
        for at in 0..self.sockets.len() {
            let Some(socket @ Socket { role: Role::Connection(connection), .. }) = &self.sockets[at].1 else { continue };
            // Schon beim Verbinden geprüft, aber kein Paket verlässt sich darauf.
            let verdict = self.judge(socket, true, connection.entered, connection.local.port, connection.remote, connection.inside);
            // Der Benutzer ist noch gefragt.
            if verdict == Verdict::Ask && connection.state == State::Connecting {
                continue;
            }
            let Some(Socket { role: Role::Connection(connection), .. }) = &mut self.sockets[at].1 else { continue };
            let (from, to, inside) = (connection.local.ip, connection.remote.ip, connection.inside);
            if !verdict.passes() {
                connection.abort(Error::Denied, false);
                continue;
            }
            let mut segments = Vec::new();
            connection.output(now, limit, |segment| segments.push(segment));
            for segment in segments {
                let packet = self.packet(from, to, wire::TCP, &wire::tcp(from, to, &segment));
                self.route(now, to, inside, packet);
            }
        }
    }
    fn clean(&mut self, now: u64) {
        for (_, socket) in &mut self.sockets {
            let over = match socket {
                Some(Socket { role: Role::Connection(connection), parent, .. }) => {
                    // Beim Verbinden gescheitert, bevor ein Programm davon wusste
                    connection.is_over(now) || parent.is_some() && connection.state == State::Dead
                }
                _ => false,
            };
            if over {
                *socket = None;
            }
        }
        // Wer inzwischen weg ist, wird auch nicht mehr angeboten.
        for at in 0..self.sockets.len() {
            let Some(Socket { role: Role::Listener(ready, _), .. }) = &mut self.sockets[at].1 else { continue };
            let mut ready = core::mem::take(ready);
            ready.retain(|&id| self.socket(id).is_ok());
            if let Some(Socket { role: Role::Listener(place, _), .. }) = &mut self.sockets[at].1 {
                *place = ready;
            }
        }
    }
    fn neighbour_timers(&mut self, now: u64) {
        let mut again = Vec::new();
        self.neighbours.retain_mut(|neighbour| {
            if neighbour.mac.is_some() || now < neighbour.until {
                return true;
            }
            neighbour.tries += 1;
            neighbour.until = now + 1000;
            again.push((neighbour.ip, neighbour.tries <= 3));
            neighbour.tries <= 3
        });
        for (ip, asks) in again {
            if asks {
                self.ask(ip);
                continue;
            }
            // Dort ist niemand. Wer sich gerade verbinden will, soll nicht länger warten.
            let (config, six) = (self.config, &self.six);
            for socket in self.sockets.iter_mut().flat_map(|(_, socket)| socket) {
                let Role::Connection(connection) = &mut socket.role else { continue };
                if !connection.inside && connection.state == State::Connecting && hop(config, six, connection.remote.ip) == Some(ip) {
                    connection.abort(Error::Unreachable, false);
                }
            }
            if let Some(six) = &mut self.six {
                six.silent(now, ip);
            }
            // Der Router dieses Netzes ist weg, vielleicht hängt der Rechner längst an einem anderen.
            if self.trial.is_none() && self.manual.is_some_and(|manual| manual.here && v4(manual.config.gateway) == ip) {
                self.router = None;
                self.line_since = now;
                self.apply(None);
            }
        }
    }
    #[cfg(test)]
    pub fn dhcp_off(&mut self) {
        self.dhcp = None;
    }
    #[cfg(test)]
    pub fn sockets_alive(&self) -> usize {
        self.count()
    }
}
