// SPDX-License-Identifier: GPL-2.0-or-later
//! Eigene Regeln der Firewall: nach Programm, Port, Protokoll, Adresse und Art des Netzes. Sie kommen zu den Antworten je Programm dazu (`firewall`).
//!
//! Entschieden wird immer in derselben Reihenfolge:
//!
//! 1. Eine Regel, die blockiert, geht vor.
//! 2. Dann die Voreinstellung „alles zu“ für das Netz, an dem der Rechner hängt.
//! 3. Hat der Benutzer dem Programm Nein gesagt, öffnet ihm auch eine erlaubende Regel nichts.
//! 4. Eine Regel, die erlaubt
//! 5. Was der Benutzer dem Programm sonst geantwortet hat. Von außen gilt das nur im eigenen Netz.
use crate::{agent::read_v4, firewall::{Permission, DOMAIN, EVERYWHERE, PRIVATE, PUBLIC}, wire::{as_v4, Address}};
use alloc::{collections::{BTreeMap, VecDeque}, format, string::{String, ToString}, vec::Vec};

pub const MOST_FILTERS: usize = 500;
/// So viele Adressen und Ports passen in eine Regel.
const MOST_PARTS: usize = 64;
pub const MOST_NAME: usize = 80;
/// So viel Blockiertes zeigt die Liste.
const MOST_BLOCKED: usize = 100;
/// Sieht so lange niemand hin, hält auch niemand etwas fest.
const WATCHED: u64 = 5_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Protocol {
    #[default]
    Any,
    Tcp,
    Udp,
}
/// Wie lange eine Regel gilt
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Until {
    #[default]
    Always,
    /// Bis der PC neu startet. Sie steht dann auch in keiner Datei.
    Restart,
    /// Sekunden seit 1970
    Time(u64),
}
/// Von wo oder wohin. Leer und nicht `near`: überall
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peers {
    /// Das eigene Netz, also alles ohne Umweg über den Router
    pub near: bool,
    /// Von, bis
    pub ranges: Vec<(u128, u128)>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// 0 = neu
    pub id: u32,
    pub name: String,
    pub on: bool,
    pub blocks: bool,
    pub incoming: bool,
    /// Leer: alle Programme
    pub path: String,
    /// SHA-256 der Datei beim Erlauben. Ein ausgetauschtes Programm bekommt so nichts geschenkt. Beim Blockieren zählt nur der Pfad.
    pub hash: [u8; 32],
    pub protocol: Protocol,
    /// Von außen die eigenen, nach außen die fremden Ports. Leer: alle
    pub ports: Vec<(u16, u16)>,
    pub peers: Peers,
    pub nets: u8,
    pub until: Until,
    /// Wann sie zuletzt gegriffen hat, in Sekunden seit 1970. 0 = noch nie
    pub last: u64,
}

/// Worum es bei einem Paket oder einer Verbindung geht
#[derive(Clone, Copy, Debug)]
pub struct Flow {
    pub incoming: bool,
    pub tcp: bool,
    /// Eigener Port
    pub own: u16,
    pub peer: Address,
    /// Die Gegenseite steht im eigenen Netz.
    pub near: bool,
}
impl Filter {
    /// Passt sie, vom Programm abgesehen, hier in diesem Netz?
    pub fn fits(&self, flow: &Flow, net: u8) -> bool {
        let port = if flow.incoming { flow.own } else { flow.peer.port };
        self.on && self.incoming == flow.incoming && self.nets & net != 0
            && match self.protocol { Protocol::Any => true, Protocol::Tcp => flow.tcp, Protocol::Udp => !flow.tcp }
            && (self.ports.is_empty() || self.ports.iter().any(|&(low, high)| (low..=high).contains(&port)))
            && (self.peers == Peers::default() || self.peers.near && flow.near || self.peers.ranges.iter().any(|&(low, high)| (low..=high).contains(&flow.peer.ip)))
    }
    /// Gilt sie für ein Programm mit diesen Dateien? Greifen mehrere ineinander, reicht zum Blockieren eine, zum Erlauben braucht es alle.
    pub fn is_for(&self, files: &[(String, [u8; 32])]) -> bool {
        let same = |file: &(String, [u8; 32])| self.is_at(&file.0) && (self.blocks || self.hash == file.1);
        self.path.is_empty() || if self.blocks { files.iter().any(same) } else { !files.is_empty() && files.iter().all(same) }
    }
    pub fn is_at(&self, path: &str) -> bool {
        self.path.to_lowercase() == path.to_lowercase()
    }
    /// Ist mit dieser Regel mehr erlaubt als mit der alten? Dann muss der Benutzer erst Ja sagen.
    pub fn loosens(new: Option<&Filter>, old: Option<&Filter>) -> bool {
        // Name und letzter Treffer ändern nichts daran, was durchkommt.
        let plain = |filter: &Filter| Filter { name: String::new(), last: 0, id: 0, ..filter.clone() };
        let (new, old) = (new.filter(|new| new.on).map(plain), old.filter(|old| old.on).map(plain));
        new != old && (new.is_some_and(|new| !new.blocks) || old.is_some_and(|old| old.blocks))
    }
    /// Ist sie so zu gebrauchen? Steuerzeichen teilten die Zeile in der Datei.
    pub fn is_good(&self) -> bool {
        let clean = |text: &str| !text.chars().any(char::is_control);
        !self.name.trim().is_empty() && self.name.chars().count() <= MOST_NAME && clean(&self.name) && clean(&self.path) && self.path.len() < 1024
            && self.nets != 0 && self.nets & !EVERYWHERE == 0 && self.ports.len() <= MOST_PARTS && self.peers.ranges.len() <= MOST_PARTS
            && self.ports.iter().all(|&(low, high)| low <= high) && self.peers.ranges.iter().all(|&(low, high)| low <= high)
    }
    /// Der letzte Teil des Pfads
    pub fn program(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or("")
    }
}

// Als Text

fn read_ip(text: &str) -> Option<u128> {
    read_v4(text).or_else(|| text.parse::<core::net::Ipv6Addr>().ok().map(u128::from))
}
fn number(text: &str) -> Option<u16> {
    text.parse().ok().filter(|_| text.bytes().all(|byte| byte.is_ascii_digit()))
}
/// `80, 443, 8000-8100`
pub fn read_ports(text: &str) -> Option<Vec<(u16, u16)>> {
    let mut all = Vec::new();
    for part in text.split([',', ';']).map(str::trim).filter(|part| !part.is_empty()) {
        let (low, high) = part.split_once(['-', '–']).unwrap_or((part, part));
        let (low, high) = (number(low.trim())?, number(high.trim())?);
        all.push((low.min(high), low.max(high)));
    }
    (all.len() <= MOST_PARTS).then_some(all)
}
pub fn write_ports(ports: &[(u16, u16)]) -> String {
    ports.iter().map(|&(low, high)| if low == high { low.to_string() } else { format!("{low}-{high}") }).collect::<Vec<_>>().join(", ")
}
fn address(ip: u128) -> String {
    match as_v4(ip) {
        Some(ip) => core::net::Ipv4Addr::from(ip).to_string(),
        None => core::net::Ipv6Addr::from(ip).to_string(),
    }
}
/// `eigenes Netz`, `192.168.1.20`, `203.0.113.0/24`, `10.0.0.1-10.0.0.9` oder mehrere davon. Leer: überall
pub fn read_peers(text: &str) -> Option<Peers> {
    let mut peers = Peers::default();
    for part in text.split([',', ';']).map(str::trim).filter(|part| !part.is_empty()) {
        if ["eigenes netz", "localsubnet"].contains(&&part.to_lowercase()[..]) {
            peers.near = true;
            continue;
        }
        let range = if let Some((ip, bits)) = part.split_once('/') {
            let ip = read_ip(ip.trim())?;
            let wide = if as_v4(ip).is_some() { 32 } else { 128 };
            let bits = u32::from(number(bits.trim())?);
            if bits > wide {
                return None;
            }
            let rest = 1u128.checked_shl(wide - bits).map_or(u128::MAX, |one| one - 1);
            (ip & !rest, ip | rest)
        } else if let Some((low, high)) = part.split_once(['-', '–']) {
            let (low, high) = (read_ip(low.trim())?, read_ip(high.trim())?);
            if as_v4(low).is_some() != as_v4(high).is_some() {
                return None;
            }
            (low.min(high), low.max(high))
        } else {
            let ip = read_ip(part)?;
            (ip, ip)
        };
        peers.ranges.push(range);
    }
    (peers.ranges.len() <= MOST_PARTS).then_some(peers)
}
pub fn write_peers(peers: &Peers) -> String {
    let near = peers.near.then(|| "eigenes Netz".into());
    near.into_iter().chain(peers.ranges.iter().map(|&(low, high)| {
        let size = high - low;
        let wide = if as_v4(low).is_some() { 32 } else { 128 };
        match size {
            0 => address(low),
            // Ein ganzes Subnetz: Die Größe ist eine Zweierpotenz, und es fängt an einer solchen Grenze an.
            _ if size & size.wrapping_add(1) == 0 && low & size == 0 => format!("{}/{}", address(low), wide - size.count_ones()),
            _ => format!("{}-{}", address(low), address(high)),
        }
    })).collect::<Vec<String>>().join(", ")
}

/// Voreinstellung je Art des Netzes
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Preset {
    /// Von außen ist alles zu, auch für erlaubte Programme.
    pub closed: bool,
    /// Nach außen kommt nur, was erlaubt ist. Gefragt wird nicht mehr.
    pub strict: bool,
}
pub type Defaults = [Preset; 3];
/// Der Platz einer Art in `Defaults`
pub fn slot_of(net: u8) -> usize {
    match net { PRIVATE => 0, DOMAIN => 1, _ => 2 }
}

const HEAD: &str = "NyuOS Firewall-Regeln 1";
pub fn write_line(filter: &Filter) -> String {
    let bit = |on: bool| if on { '1' } else { '0' };
    let until = match filter.until {
        Until::Always => "immer".into(),
        Until::Restart => "neustart".into(),
        Until::Time(time) => time.to_string(),
    };
    let protocol = match filter.protocol { Protocol::Any => "alle", Protocol::Tcp => "tcp", Protocol::Udp => "udp" };
    let hash: String = filter.hash.iter().map(|byte| format!("{byte:02x}")).collect();
    [filter.id.to_string(), format!("{}{}{}", bit(filter.on), bit(filter.blocks), bit(filter.incoming)), filter.nets.to_string(), protocol.into(), write_ports(&filter.ports), write_peers(&filter.peers),
        until, filter.last.to_string(), hash, filter.path.clone(), filter.name.clone()].join("\t")
}
/// `None`, wenn etwas daran nicht stimmt. Eine halb verstandene Regel täte etwas anderes, als dasteht.
pub fn read_line(line: &str) -> Option<Filter> {
    let parts: Vec<&str> = line.split('\t').collect();
    let &[id, flags, nets, protocol, ports, peers, until, last, hash, path, name] = &parts[..] else { return None };
    let flag = |at: usize| match flags.as_bytes().get(at) { Some(b'0') => Some(false), Some(b'1') => Some(true), _ => None };
    let mut sum = [0; 32];
    if hash.len() != 64 || !hash.is_ascii() || flags.len() != 3 {
        return None;
    }
    for (i, byte) in sum.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hash[2 * i..2 * i + 2], 16).ok()?;
    }
    let filter = Filter {
        id: id.parse().ok()?, on: flag(0)?, blocks: flag(1)?, incoming: flag(2)?, nets: nets.parse().ok()?, ports: read_ports(ports)?, peers: read_peers(peers)?,
        protocol: match protocol { "alle" => Protocol::Any, "tcp" => Protocol::Tcp, "udp" => Protocol::Udp, _ => return None },
        until: match until { "immer" => Until::Always, "neustart" => Until::Restart, time => Until::Time(time.parse().ok()?) },
        last: last.parse().ok()?, hash: sum, path: path.into(), name: name.into(),
    };
    filter.is_good().then_some(filter)
}
/// Mit `kept` fehlt, was nur bis zum Neustart gilt.
pub fn write_filters(filters: &[Filter], defaults: &Defaults, kept: bool) -> String {
    let mut out = format!("{HEAD}\nvorgabe");
    for one in defaults {
        out.push_str(&format!("\t{}{}", u8::from(one.closed), u8::from(one.strict)));
    }
    out.push('\n');
    for filter in filters.iter().filter(|filter| !kept || filter.until != Until::Restart) {
        out.push_str(&write_line(filter));
        out.push('\n');
    }
    out
}
/// `None`: Das ist keine solche Datei. Einzelne unverständliche Zeilen fallen weg.
pub fn read_filters(text: &str) -> Option<(Vec<Filter>, Defaults)> {
    let mut lines = text.lines();
    if lines.next() != Some(HEAD) {
        return None;
    }
    let mut defaults = Defaults::default();
    for (part, one) in lines.next()?.strip_prefix("vorgabe\t")?.split('\t').zip(&mut defaults) {
        *one = Preset { closed: part.starts_with('1'), strict: part.ends_with('1') };
    }
    let mut filters: Vec<Filter> = Vec::new();
    for filter in lines.filter_map(read_line) {
        if filter.id != 0 && filters.len() < MOST_FILTERS && filters.iter().all(|other| other.id != filter.id) {
            filters.push(filter);
        }
    }
    Some((filters, defaults))
}

/// Was die Regel tut, in einem Satz
pub fn said(filter: &Filter) -> String {
    let who = match (filter.path.is_empty(), filter.blocks) {
        (true, true) => "Kein Programm",
        (true, false) => "Jedes Programm",
        _ => filter.program(),
    };
    // „Kein Programm darf irgendwohin“, aber „spiel.exe darf nirgendwohin“
    let (none, not) = if filter.path.is_empty() { (["von irgendwem", "irgendwohin"], "") } else { (["von niemandem", "nirgendwohin"], "nicht ") };
    let everywhere = filter.peers == Peers::default();
    let place = write_peers(&Peers { near: false, ..filter.peers.clone() });
    let place = match (filter.peers.near, place.is_empty()) {
        _ if everywhere && filter.blocks => none[usize::from(!filter.incoming)].into(),
        (true, true) if filter.incoming => "aus dem eigenen Netz".into(),
        (true, true) => "ins eigene Netz".into(),
        (true, false) if filter.incoming => format!("aus dem eigenen Netz und von {place}"),
        (true, false) => format!("ins eigene Netz und zu {place}"),
        (false, true) if filter.incoming => "von überall".into(),
        (false, true) => "überallhin".into(),
        (false, false) if filter.incoming => format!("von {place}"),
        (false, false) => format!("zu {place}"),
    };
    let not = if filter.blocks && !everywhere { not } else { "" };
    let what = if filter.incoming { "angesprochen werden" } else { "verbinden" };
    let ports = write_ports(&filter.ports);
    let ports = match (filter.protocol, ports.is_empty()) {
        (Protocol::Any, true) => String::new(),
        (Protocol::Any, false) => format!(", Port {ports}"),
        (Protocol::Tcp, true) => ", nur TCP".into(),
        (Protocol::Udp, true) => ", nur UDP".into(),
        (Protocol::Tcp, false) => format!(", TCP-Port {ports}"),
        (Protocol::Udp, false) => format!(", UDP-Port {ports}"),
    };
    format!("{who} darf {not}{place} {what}{ports}, {}.", said_nets(filter.nets))
}
fn said_nets(nets: u8) -> String {
    if nets & EVERYWHERE == EVERYWHERE {
        return "in jedem Netz".into();
    }
    let names: Vec<&str> = [(PRIVATE, "„Privat“"), (DOMAIN, "„Domäne“"), (PUBLIC, "„Öffentlich“")].into_iter().filter(|(net, _)| nets & net != 0).map(|(_, name)| name).collect();
    if names.is_empty() { "in keinem Netz".into() } else { format!("im Netz {}", names.join(" und ")) }
}

// Entscheiden

/// Warum etwas durchkommt oder nicht
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Diese Regel
    Filter(u32),
    /// Der Benutzer hat das Programm erlaubt.
    Yes,
    /// Er hat Nein gesagt, oder es gilt nicht in diesem Netz.
    No,
    /// Die Voreinstellung: von außen alles zu, nach außen nur Erlaubtes
    Default,
    /// Es gibt keine Regel dafür.
    Nothing,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass(Why),
    Block(Why),
    /// Erst muss der Benutzer antworten.
    Ask,
}
impl Verdict {
    pub fn passes(self) -> bool {
        matches!(self, Verdict::Pass(_))
    }
}
/// `member` sagt, ob eine Regel für dieses Programm gilt, `answer` ist, was der Benutzer zu ihm gesagt hat.
pub fn decide<'a>(filters: impl Iterator<Item = &'a Filter> + Clone, default: Preset, net: u8, answer: Permission, flow: &Flow, member: impl Fn(&Filter) -> bool) -> Verdict {
    let find = |blocks: bool| filters.clone().find(|filter| filter.blocks == blocks && filter.fits(flow, net) && member(filter));
    if let Some(filter) = find(true) {
        return Verdict::Block(Why::Filter(filter.id));
    }
    if flow.incoming && default.closed {
        return Verdict::Block(Why::Default);
    }
    if answer == Permission::Denied {
        return Verdict::Block(Why::No);
    }
    if let Some(filter) = find(false) {
        return Verdict::Pass(Why::Filter(filter.id));
    }
    match answer {
        Permission::Allowed if !flow.incoming || flow.near => Verdict::Pass(Why::Yes),
        Permission::Unknown if !flow.incoming && default.strict => Verdict::Block(Why::Default),
        Permission::Unknown if !flow.incoming => Verdict::Ask,
        _ => Verdict::Block(Why::Nothing),
    }
}

/// Etwas, das nicht durchkam
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    /// Leer: niemand hat darauf gewartet, oder das Programm ist nicht bekannt.
    pub path: String,
    pub flow: Trace,
    pub why: Why,
    /// Wann zuletzt, und wie oft seit dem ersten Mal
    pub at: u64,
    pub count: u32,
}
/// Das von einem `Flow`, was in der Liste eine Zeile ausmacht. Von außen zählt der eigene Port, denn den fremden wechselt jeder ständig.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trace {
    pub incoming: bool,
    pub tcp: bool,
    pub ip: u128,
    pub port: u16,
}

#[derive(Default)]
struct Member {
    path: String,
    /// Nummern der Regeln für genau dieses Programm
    filters: Vec<u32>,
    /// Von außen hat der Benutzer Nein gesagt.
    barred: bool,
}
/// Was der Netzstapel davon weiß. Welche Regel für welchen Prozess gilt, sagt ihm der Kernel.
#[derive(Default)]
pub struct Guard {
    filters: Vec<Filter>,
    defaults: Defaults,
    net: u8,
    members: BTreeMap<u32, Member>,
    blocked: VecDeque<Blocked>,
    watched: Option<u64>,
    /// Welche Regeln seit dem letzten Nachsehen gegriffen haben und wann, in Millisekunden
    hits: BTreeMap<u32, u64>,
}
impl Guard {
    /// Alles auf einmal, damit nie die halbe Fassung gilt. Danach muss `Stack::rejudge` laufen.
    pub fn set(&mut self, filters: Vec<Filter>, defaults: Defaults, net: u8) {
        (self.filters, self.defaults, self.net) = (filters, defaults, net);
    }
    /// Diese Regeln gelten für diesen Prozess.
    pub fn enroll(&mut self, owner: u32, path: &str, filters: Vec<u32>) {
        let member = self.members.entry(owner).or_default();
        (member.path, member.filters) = (path.into(), filters);
    }
    pub fn bar(&mut self, owner: u32, on: bool) {
        if on || self.members.contains_key(&owner) {
            self.members.entry(owner).or_default().barred = on;
        }
    }
    pub fn forget(&mut self, owner: u32) {
        self.members.remove(&owner);
    }
    fn default(&self) -> Preset {
        self.defaults[slot_of(self.net)]
    }
    /// `leave`: seine Antwort nach außen, `open`: ob er von außen erreichbar sein darf
    pub fn judge(&self, owner: u32, leave: Permission, open: bool, flow: &Flow) -> Verdict {
        let member = self.members.get(&owner);
        let answer = match flow.incoming {
            false => leave,
            true if open => Permission::Allowed,
            true if member.is_some_and(|member| member.barred) => Permission::Denied,
            true => Permission::Unknown,
        };
        decide(self.filters.iter(), self.default(), self.net, answer, flow, |filter| filter.path.is_empty() || member.is_some_and(|member| member.filters.contains(&filter.id)))
    }
    /// Hat der Benutzer diesem Programm für diesen Port schon eine eigene Regel gegeben, oder ist ohnehin alles zu? Dann braucht niemand mehr zu fragen.
    pub fn is_settled(&self, owner: u32, port: u16) -> bool {
        let own = self.members.get(&owner).map_or(&[][..], |member| &member.filters);
        self.default().closed || self.filters.iter().any(|filter| filter.on && filter.incoming && !filter.blocks && filter.nets & self.net != 0 && own.contains(&filter.id)
            && (filter.ports.is_empty() || filter.ports.iter().any(|&(low, high)| (low..=high).contains(&port))))
    }
    /// Merkt sich, was gerade entschieden wurde, für „Zuletzt“ und für die Liste des Blockierten.
    pub fn note(&mut self, now: u64, owner: u32, flow: &Flow, verdict: Verdict) {
        if let Verdict::Pass(Why::Filter(id)) | Verdict::Block(Why::Filter(id)) = verdict {
            self.hits.insert(id, now);
        }
        let Verdict::Block(why) = verdict else { return };
        if self.watched.is_none_or(|since| now > since + WATCHED) {
            return;
        }
        let path = self.members.get(&owner).map(|member| member.path.clone()).unwrap_or_default();
        let short = Trace { incoming: flow.incoming, tcp: flow.tcp, ip: flow.peer.ip, port: if flow.incoming { flow.own } else { flow.peer.port } };
        // Dasselbe noch einmal rückt nach vorn, statt die Liste zu füllen.
        let old = self.blocked.iter().position(|old| (&old.path, &old.flow, old.why) == (&path, &short, why)).and_then(|at| self.blocked.remove(at));
        self.blocked.truncate(MOST_BLOCKED - 1);
        self.blocked.push_front(Blocked { path, flow: short, why, at: now, count: old.map_or(1, |old| old.count.saturating_add(1)) });
    }
    /// Was seit dem Hinsehen nicht durchkam, das Neueste zuerst. Festgehalten wird nur, solange jemand immer wieder hinsieht.
    pub fn blocked(&mut self, now: u64) -> Vec<Blocked> {
        if self.watched.is_none_or(|since| now > since + WATCHED) {
            self.blocked.clear();
        }
        self.watched = Some(now);
        self.blocked.iter().cloned().collect()
    }
    /// Welche Regeln seit dem letzten Mal gegriffen haben
    pub fn hits(&mut self) -> BTreeMap<u32, u64> {
        core::mem::take(&mut self.hits)
    }
}
