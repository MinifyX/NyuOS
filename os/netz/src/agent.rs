// SPDX-License-Identifier: GPL-2.0-or-later
//! Was ein KI-Agent darf: welche Ordner, welche Ziele im Netz. Hier wird nur gelesen, geschrieben und verglichen, durchgesetzt wird es
//! im Kernel (`agents`).
//!
//! Namen kennt nur, wer beim Nameserver mithört. Deshalb gilt ein Ziel mit Namen für die Adressen, die der Nameserver dem Agenten
//! selbst dafür genannt hat, und schon die Frage nach einem anderen Namen bleibt hier: Auch in ihr ließe sich etwas hinausschmuggeln.
use crate::wire::{as_v4, is_loopback, is_private, v4, Address};
use alloc::{format, string::String, vec::Vec};

/// Mehr Agenten gibt es nicht, und keiner hat mehr Ordner oder Ziele.
pub const MOST_AGENTS: usize = 64;
pub const MOST_FOLDERS: usize = 64;
pub const MOST_TARGETS: usize = 256;
/// So viele Buchstaben hat sein Name höchstens.
pub const LONGEST_NAME: usize = 64;
const HEAD: &str = "NyuOS Agenten 1";
/// Dieser Rechner, egal unter welcher seiner Adressen
pub const HERE: u128 = v4(0x7f00_0001);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Host {
    /// Genau dieser Name, in Kleinbuchstaben
    Name(String),
    /// Alles darunter, aber nicht der Name selbst: `*.example.com`
    Below(String),
    Ip(u128),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub host: Host,
    /// `None`: jeder Port
    pub port: Option<u16>,
}
fn is_name(name: &str) -> bool {
    let fine = |part: &str| (1..=63).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    // Nur aus Zahlen und Punkten wäre es eine misslungene Adresse.
    name.len() <= 253 && name.split('.').all(fine) && name.bytes().any(|byte| byte.is_ascii_alphabetic())
}
pub(crate) fn read_v4(text: &str) -> Option<u128> {
    let mut ip = 0;
    let mut parts = text.split('.');
    for _ in 0..4 {
        // Eine Null davor hieße mancherorts, dass die Zahl anders gemeint ist.
        let part = parts.next().filter(|part| part.bytes().all(|byte| byte.is_ascii_digit()) && (part.len() == 1 || !part.starts_with('0')))?;
        ip = ip << 8 | u32::from(part.parse::<u8>().ok()?);
    }
    parts.next().is_none().then(|| v4(ip))
}
fn read_ip(text: &str) -> Option<u128> {
    let ip = read_v4(text).or_else(|| text.parse::<core::net::Ipv6Addr>().ok().map(u128::from))?;
    Some(if is_loopback(ip) { HERE } else { ip })
}
impl Target {
    /// `example.com`, `*.example.com`, `192.0.2.7`, jeweils auch mit `:443`. IPv6 mit Port braucht Klammern: `[2001:db8::7]:443`.
    pub fn read(text: &str) -> Option<Self> {
        let port = |text: &str| text.parse::<u16>().ok().filter(|&port| port != 0 && text.bytes().all(|byte| byte.is_ascii_digit()));
        let (host, port) = match text.strip_prefix('[') {
            Some(rest) => match rest.split_once(']')? {
                (host, "") => (host, None),
                (host, rest) => (host, Some(port(rest.strip_prefix(':')?)?)),
            },
            None if text.matches(':').count() == 1 => text.split_once(':').and_then(|(host, rest)| Some((host, Some(port(rest)?))))?,
            None => (text, None),
        };
        let host = match read_ip(host) {
            Some(ip) => Host::Ip(ip),
            None if text.starts_with('[') => return None,
            None => {
                let name = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
                match name.strip_prefix("*.") {
                    // `*.com` wäre fast das ganze Netz.
                    Some(name) if is_name(name) && name.contains('.') => Host::Below(name.into()),
                    None if name == "localhost" => Host::Ip(HERE),
                    None if is_name(&name) => Host::Name(name),
                    _ => return None,
                }
            }
        };
        Some(Target { host, port })
    }
    pub fn write(&self) -> String {
        let host = match (&self.host, self.port) {
            (Host::Name(name), _) => name.clone(),
            (Host::Below(name), _) => format!("*.{name}"),
            (Host::Ip(ip), port) => match as_v4(*ip) {
                Some(ip) => format!("{}", core::net::Ipv4Addr::from(ip)),
                None if port.is_some() => format!("[{}]", core::net::Ipv6Addr::from(*ip)),
                None => format!("{}", core::net::Ipv6Addr::from(*ip)),
            },
        };
        self.port.map_or(host.clone(), |port| format!("{host}:{port}"))
    }
    /// Was jemand eintippt oder einfügt. Auch eine Webadresse zählt, davon nur der Rechner mit seinem Port.
    pub fn typed(text: &str) -> Option<Self> {
        let text = text.trim();
        let (rest, usual) = match text.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => (rest, Some(443)),
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => (rest, Some(80)),
            Some(_) => return None,
            None => (text, None),
        };
        let target = Self::read(if usual.is_some() { rest.split(['/', '?', '#']).next()? } else { rest.trim_end_matches('/') })?;
        Some(Target { port: target.port.or(usual), ..target })
    }
    /// So steht es auf dem Bildschirm.
    pub fn shown(&self) -> String {
        let host = Target { port: None, ..self.clone() }.write();
        self.port.map_or(host.clone(), |port| format!("{host}, Port {port}"))
    }
    /// Liegt es in diesem Rechner oder im eigenen Netz? Bei einem Namen lässt sich das nur vermuten.
    pub fn is_near(&self) -> bool {
        match &self.host {
            Host::Ip(ip) => is_home(*ip) || *ip == HERE,
            Host::Name(name) | Host::Below(name) => !name.contains('.') || [".local", ".lan", ".internal", ".home.arpa", ".fritz.box"].iter().any(|end| name.ends_with(end)),
        }
    }
    /// Umfasst es den Namen? Nachschlagen darf ihn der Agent dann, egal für welchen Port. `name` steht in Kleinbuchstaben.
    pub fn names(&self, name: &str) -> bool {
        match &self.host {
            Host::Name(own) => own == name,
            Host::Below(own) => name.strip_suffix(&own[..]).is_some_and(|rest| rest.len() > 1 && rest.ends_with('.')),
            Host::Ip(_) => false,
        }
    }
    /// Erlaubt es mindestens so viel wie `other`?
    pub fn covers(&self, other: &Target) -> bool {
        (self.port.is_none() || self.port == other.port) && (self.host == other.host || match &other.host {
            Host::Name(name) => self.names(name),
            // Was unter `a.b.c` liegt, liegt auch unter `b.c`.
            Host::Below(name) => matches!(self.host, Host::Below(_)) && self.names(name),
            Host::Ip(_) => false,
        })
    }
}

/// Namen und Adressen, die der Nameserver dem Agenten genannt hat. Das zuletzt gehörte steht am Ende.
#[derive(Default)]
pub struct Heard(Vec<(u128, String)>);
const MOST_HEARD: usize = 1024;
impl Heard {
    pub fn add(&mut self, name: &str, addresses: &[u128]) {
        for &ip in addresses.iter().take(64) {
            self.0.retain(|known| known.0 != ip || known.1 != name);
            if self.0.len() >= MOST_HEARD {
                self.0.remove(0);
            }
            self.0.push((ip, name.into()));
        }
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    /// So heißt die Adresse, der zuletzt gehörte Name zuerst.
    pub fn names(&self, ip: u128) -> impl Iterator<Item = &str> {
        self.0.iter().rev().filter(move |known| known.0 == ip).map(|known| &known.1[..])
    }
}
/// Darf er dorthin? `near`: Es liegt im eigenen Netz. Dann zählt nur die Adresse selbst, denn wem ein Name gehört, der kann ihn auch
/// auf den Router oder die NAS zeigen lassen. Für diesen Rechner steht `HERE`.
pub fn may_reach<'a>(mut targets: impl Iterator<Item = &'a Target>, heard: &Heard, to: Address, near: bool) -> bool {
    targets.any(|target| target.port.is_none_or(|port| port == to.port) && match &target.host {
        Host::Ip(ip) => *ip == to.ip,
        _ => !near && heard.names(to.ip).any(|name| target.names(name)),
    })
}

/// Gehört die Adresse zum Zuhause und nicht ins Internet? Neben dem eigenen Netz zählen die Adressen, die sich ein Anbieter oder ein
/// VPN mit vielen teilt (RFC 6598), und IPv4 in IPv6 verpackt (RFC 6052).
pub fn is_home(ip: u128) -> bool {
    if ip >> 32 == 0x0064_ff9b << 64 {
        return is_home(v4(ip as u32));
    }
    is_private(ip) || as_v4(ip).is_some_and(|ip| ip >> 22 == 0x6440_0000 >> 22)
}
/// So viele Wünsche merkt sich ein Raum, bis jemand nachsieht.
const MOST_MISSED: usize = 32;
/// Was im Netzstapel für einen laufenden Agenten gilt. Alle seine Programme teilen es sich.
#[derive(Default)]
pub struct Room {
    pub targets: Vec<Target>,
    pub heard: Heard,
    /// Wohin er wollte und nicht durfte
    pub missed: Vec<Target>,
}
impl Room {
    pub fn may_ask(&mut self, name: &str) -> bool {
        let fine = self.targets.iter().any(|target| target.names(name));
        if !fine {
            self.miss(Target { host: Host::Name(name.into()), port: None });
        }
        fine
    }
    pub fn may_reach(&self, to: Address, near: bool) -> bool {
        may_reach(self.targets.iter(), &self.heard, to, near)
    }
    /// Merkt sich ein Ziel so, wie der Benutzer es erlauben könnte: mit seinem Namen, wenn der dort etwas gilt.
    pub fn miss_address(&mut self, to: Address, near: bool) {
        let host = self.heard.names(to.ip).next().filter(|_| !near).map_or(Host::Ip(to.ip), |name| Host::Name(name.into()));
        self.miss(Target { host, port: Some(to.port) });
    }
    fn miss(&mut self, target: Target) {
        if self.missed.len() < MOST_MISSED && !self.missed.contains(&target) {
            self.missed.push(target);
        }
    }
}

/// Ein Ordner und ob er darin auch ändern darf
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// Voller Pfad ab dem Laufwerk, ohne `\` am Ende
    pub path: String,
    pub changes: bool,
}
/// Alles, was der Benutzer für einen Agenten festgelegt hat
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    /// Wem er gehört, Nummer des Kontos
    pub user: u32,
    pub name: String,
    /// Dieses Programm startet.
    pub program: String,
    pub folders: Vec<Folder>,
    pub targets: Vec<Target>,
    /// So viele MiB darf alles zusammen belegen, was er startet.
    pub memory: u32,
    /// Will er woandershin, wird der Benutzer gefragt. Sonst heißt es gleich nein.
    pub asks: bool,
}
pub const USUAL_MEMORY: u32 = 4096;
const LEAST_MEMORY: u32 = 64;

/// `C:\…` ohne Umwege. Alles andere könnte etwas anderes meinen, als dasteht.
fn is_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() <= 520 && bytes.len() > 3 && bytes[0].is_ascii_uppercase() && &bytes[1..3] == b":\\" && path[3..].split('\\').all(|part|
        !part.is_empty() && !part.ends_with([' ', '.']) && !part.contains(['/', ':', '*', '?', '"', '<', '>', '|']) && !part.chars().any(char::is_control))
}
fn is_title(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= LONGEST_NAME && !name.chars().any(char::is_control)
}
impl Rules {
    pub fn is_fine(&self) -> bool {
        is_title(&self.name) && is_path(&self.program) && self.folders.len() <= MOST_FOLDERS && self.folders.iter().all(|folder| is_path(&folder.path))
            && self.targets.len() <= MOST_TARGETS && self.memory >= LEAST_MEMORY
    }
    /// Eine Zeile je Angabe
    pub fn write(&self) -> String {
        let mut out = format!("konto {}\nname {}\ndatei {}\nspeicher {}\nneues {}\n", self.user, self.name, self.program, self.memory,
            if self.asks { "fragen" } else { "nein" });
        self.folders.iter().for_each(|folder| out += &format!("{} {}\n", if folder.changes { "ändern" } else { "lesen" }, folder.path));
        self.targets.iter().for_each(|target| out += &format!("ziel {}\n", target.write()));
        out
    }
    /// `None`, wenn etwas fehlt oder unverständlich ist: Ein Agent mit halben Grenzen startet nicht.
    pub fn read(text: &str) -> Option<Self> {
        let mut rules = Rules { user: 0, name: String::new(), program: String::new(), folders: Vec::new(), targets: Vec::new(), memory: USUAL_MEMORY, asks: false };
        for line in text.lines().filter(|line| !line.is_empty()) {
            let (kind, value) = line.split_once(' ')?;
            match kind {
                "konto" => rules.user = value.parse().ok()?,
                "name" => rules.name = value.into(),
                "datei" => rules.program = value.into(),
                "neues" if matches!(value, "fragen" | "nein") => rules.asks = value == "fragen",
                "speicher" => rules.memory = value.parse().ok()?,
                "lesen" | "ändern" => rules.folders.push(Folder { path: value.into(), changes: kind == "ändern" }),
                "ziel" => rules.targets.push(Target::read(value)?),
                _ => return None,
            }
        }
        rules.is_fine().then_some(rules)
    }
    /// Darf er hiermit irgendetwas, das er mit `old` nicht durfte? Dann muss der Benutzer es erst auf der Karte erlauben.
    pub fn is_more_than(&self, old: &Rules) -> bool {
        let folder = |new: &Folder| old.folders.iter().any(|old| is_below(&new.path, &old.path) && (old.changes || !new.changes));
        self.user != old.user || fold(&self.program) != fold(&old.program) || self.memory > old.memory || !self.folders.iter().all(folder)
            || !self.targets.iter().all(|new| old.targets.iter().any(|old| old.covers(new)))
    }
}
/// Nur ohne Umlaute und Ähnliches: Was gleich ist, entscheidet sonst das Dateisystem, und im Zweifel wird lieber einmal mehr gefragt.
fn fold(path: &str) -> String {
    path.to_ascii_uppercase()
}
/// Ist `path` dieser Ordner oder etwas darin?
pub fn is_below(path: &str, folder: &str) -> bool {
    let (path, folder) = (fold(path), fold(folder));
    path.strip_prefix(&folder[..]).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\') || folder.ends_with('\\'))
}

/// Legt sich zurecht, was sich mit `at` überschneidet: Was darin schon enthalten ist, fällt weg.
pub fn tidy(folders: &mut Vec<Folder>, at: usize) -> Result<(), &'static str> {
    let own = folders[at].clone();
    let covers = |outer: &Folder, inner: &Folder| is_below(&inner.path, &outer.path) && (outer.changes || !inner.changes);
    if folders.iter().enumerate().any(|(i, other)| i != at && covers(other, &own)) {
        return Err("Das darf er schon, weil es in einem anderen seiner Ordner liegt.");
    }
    folders.retain(|other| *other == own || !covers(&own, other));
    Ok(())
}

/// Je Agent eine Zeile mit seiner Nummer, darunter seine Angaben
pub fn write_all<'a>(agents: impl Iterator<Item = (u32, &'a Rules)>) -> String {
    let mut out = format!("{HEAD}\n");
    agents.for_each(|(number, rules)| out += &format!("agent {number}\n{}", rules.write()));
    out
}
/// Für die Einstellungen und den Schreibtisch: vorn, wie viele Programme jeder gerade laufen hat, dahinter dasselbe wie in der Datei
pub fn write_shown<'a>(running: &[(u32, usize)], agents: impl Iterator<Item = (u32, &'a Rules)>) -> String {
    let lines: String = running.iter().map(|(number, count)| format!("läuft {number} {count}\n")).collect();
    lines + &write_all(agents)
}
pub fn read_shown(text: &str) -> (Vec<(u32, usize)>, Vec<(u32, Rules)>) {
    let (running, rest) = text.split_at(text.find(HEAD).unwrap_or(text.len()));
    let line = |line: &str| {
        let (number, count) = line.strip_prefix("läuft ")?.split_once(' ')?;
        Some((number.parse().ok()?, count.parse().ok()?))
    };
    (running.lines().filter_map(line).collect(), read_all(rest))
}
/// Was unverständlich ist, zählt nicht. Diesen Agenten gibt es dann nicht mehr.
pub fn read_all(text: &str) -> Vec<(u32, Rules)> {
    let Some(rest) = text.strip_prefix(HEAD).and_then(|rest| rest.strip_prefix('\n')) else { return Vec::new() };
    let mut all: Vec<(u32, Rules)> = Vec::new();
    for block in format!("\n{rest}").split("\nagent ").skip(1).take(MOST_AGENTS) {
        let found = block.split_once('\n').and_then(|(number, rules)| Some((number.parse().ok().filter(|&number| number != 0)?, Rules::read(rules)?)));
        if let Some(found) = found.filter(|found| all.iter().all(|known| known.0 != found.0)) {
            all.push(found);
        }
    }
    all
}
