// SPDX-License-Identifier: GPL-2.0-or-later
//! Holt sich eine Adresse (RFC 2131).
use crate::{stack::Config, wire::{self, u32_at, v4, Mac}};
use alloc::{string::String, vec::Vec};

const COOKIE: u32 = 0x6382_5363;
const DISCOVER: u8 = 1;
const OFFER: u8 = 2;
const REQUEST: u8 = 3;
const ACK: u8 = 5;
const NAK: u8 = 6;

enum State {
    /// Sucht einen Server.
    Looking,
    /// Hat eine Adresse und einen Server im Blick.
    Asking(u32, u32),
    /// Darf die Adresse bis dahin benutzen, vom ersten Zeitpunkt an fragt es nach mehr Zeit.
    Bound { ip: u32, server: u32, renew: u64, end: u64 },
}
pub struct Dhcp {
    state: State,
    number: u32,
    next: u64,
    wait: u64,
    tries: u32,
    /// Eine Verlängerung ist unterwegs. Ohne sie zählt keine Antwort mehr, sonst könnte jeder im Netz alles umstellen.
    asked: bool,
    /// So nennt der Server das Netz, etwa `fritz.box`. Leer: gar nicht
    pub name: String,
    /// So nennt sich der PC dem Server. `None`: Er sagt seinen Namen nicht.
    host: Option<String>,
    /// Wer sonst noch eine Adresse angeboten hat: er selbst, sein Router, seine Nameserver
    others: Vec<(u32, u32, [u32; 2])>,
    /// Wo das Netz Regeln für einen Vermittler hat. Benutzt wird er nicht, es fällt nur auf.
    pub proxy: String,
}
/// Mehr merkt er sich davon nicht.
const MOST_OTHERS: usize = 8;
/// Der Name kommt von einem Fremden. Mehr als ein gewöhnlicher Name im Netz darf er nicht sein.
pub fn name(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());
    let fits = end <= 40 && bytes[..end].iter().all(|&byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'));
    bytes[..end].iter().filter(|_| fits).map(|&byte| char::from(byte)).collect()
}
fn is_host(ip: u32) -> bool {
    wire::is_host(v4(ip))
}
/// Ein Vermittler, den man nicht direkt erreicht, taugt nicht. Dann geht es nur im eigenen Netz.
fn is_near(gateway: u32, ip: u32, mask: u32) -> bool {
    is_host(gateway) && gateway & mask == ip & mask && gateway != ip
}
/// Manche Router schicken hier absichtlich nur einen Zeilenumbruch, damit niemand weitersucht.
fn web_address(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|byte| !byte.is_ascii_graphic()).unwrap_or(bytes.len());
    let text = core::str::from_utf8(&bytes[..end]).unwrap_or("");
    if text.starts_with("http://") || text.starts_with("https://") { text.into() } else { String::new() }
}
/// Was sich ändert
pub enum News {
    Nothing,
    Has(Config),
    Lost,
}

impl Dhcp {
    pub fn new(number: u32, host: Option<String>) -> Self {
        Dhcp { state: State::Looking, number, next: 0, wait: 1000, tries: 0, asked: false, name: String::new(), host, others: Vec::new(), proxy: String::new() }
    }
    /// Ein anderer Name, oder keiner mehr. Hat der PC schon eine Adresse, erfährt der Server es gleich.
    pub fn call(&mut self, now: u64, host: Option<String>) {
        if let (State::Bound { .. }, true) = (&self.state, self.host != host) {
            self.next = now;
        }
        self.host = host;
    }
    pub fn deadline(&self) -> u64 {
        match self.state {
            State::Bound { end, .. } => self.next.min(end),
            _ => self.next,
        }
    }
    fn restart(&mut self, now: u64, number: u32) {
        *self = Dhcp { next: now, ..Dhcp::new(number, self.host.take()) };
    }
    /// Nachricht, die jetzt fällig ist, mit eigener Adresse und Ziel, falls sie nicht an alle geht. Dahinter: Ist die Adresse abgelaufen?
    #[allow(clippy::type_complexity)]
    pub fn poll(&mut self, now: u64, mac: Mac, random: u32) -> (Option<(Vec<u8>, Option<(u32, u32)>)>, bool) {
        let mut lost = false;
        if matches!(self.state, State::Bound { end, .. } if now >= end) {
            self.restart(now, random);
            lost = true;
        }
        if now < self.next {
            return (None, lost);
        }
        if matches!(self.state, State::Asking(..)) && self.tries >= 4 {
            self.restart(now, random);
        }
        self.tries += 1;
        self.next = now + self.wait;
        self.wait = (self.wait * 2).min(30_000);
        let message = match self.state {
            State::Looking => (self.message(DISCOVER, mac, 0, &[]), None),
            State::Asking(ip, server) => (self.message(REQUEST, mac, 0, &[(50, ip), (54, server)]), None),
            State::Bound { ip, server, renew, end } => {
                // Beim Verlängern steht die Adresse vorn statt in den Zusätzen.
                self.next = now + ((end - now) / 2).max(60_000);
                (self.number, self.asked) = (random, true);
                // Nur der Server sieht die neue Nummer. Antwortet er bis kurz vor Schluss nicht, fragt es alle.
                let near = end - now > (end - renew) / 4;
                (self.message(REQUEST, mac, ip, &[]), near.then_some((ip, server)))
            }
        };
        (Some(message), lost)
    }
    fn message(&self, kind: u8, mac: Mac, own: u32, options: &[(u8, u32)]) -> Vec<u8> {
        let mut out = Vec::with_capacity(300);
        out.extend([1, 1, 6, 0]);
        out.extend(self.number.to_be_bytes());
        // Antworten sollen an alle gehen, solange es noch keine eigene Adresse gibt.
        out.extend([0, 0, if own == 0 { 0x80 } else { 0 }, 0]);
        out.extend(own.to_be_bytes());
        out.resize(28, 0);
        out.extend(mac);
        out.resize(236, 0);
        out.extend(COOKIE.to_be_bytes());
        out.extend([53, 1, kind, 55, 6, 1, 3, 6, 15, 51, 252]);
        for &(option, value) in options {
            out.extend([option, 4]);
            out.extend(value.to_be_bytes());
        }
        // Länger als 63 Zeichen ist er nie, siehe `computer`.
        if let Some(host) = self.host.as_deref().filter(|host| crate::computer::is_valid(host)) {
            out.extend([12, host.len() as u8]);
            out.extend(host.bytes());
        }
        out.push(255);
        out.resize(out.len().max(300), 0);
        out
    }
    /// Ein zweiter Server, der etwas anderes sagt als der, von dem die Adresse ist: beide, und ob er auch einen anderen Router nennt
    pub fn rival(&self, config: &Config) -> Option<(u32, u32, bool)> {
        let State::Bound { server, .. } = self.state else { return None };
        let other_router = |gateway: u32| gateway != 0 && config.gateway != 0 && gateway != config.gateway;
        let other_names = |names: [u32; 2]| names[0] != 0 && config.names[0] != 0 && names.iter().all(|name| *name == 0 || !config.names.contains(name));
        let found = |by_router: bool| self.others.iter().find(|other| if by_router { other_router(other.1) } else { other_names(other.2) }).map(|other| (server, other.0, by_router));
        found(true).or_else(|| found(false))
    }
    pub fn receive(&mut self, now: u64, mac: Mac, random: u32, from: u32, bytes: &[u8]) -> News {
        self.read(now, mac, random, from, bytes).unwrap_or(News::Nothing)
    }
    fn read(&mut self, now: u64, mac: Mac, random: u32, from: u32, bytes: &[u8]) -> Option<News> {
        if bytes.get(..3)? != [2, 1, 6] || u32_at(bytes, 4)? != self.number || bytes.get(28..34)? != mac || u32_at(bytes, 236)? != COOKIE {
            return None;
        }
        let ip = u32_at(bytes, 16)?;
        let (mut kind, mut mask, mut gateway, mut names, mut time, mut server) = (0, 0, 0, [0; 2], 0, 0);
        let (mut called, mut proxy) = (String::new(), String::new());
        let mut rest = &bytes[240..];
        while let [option, tail @ ..] = rest {
            rest = match option {
                0 => tail,
                255 => break,
                _ => {
                    let length = usize::from(*tail.first()?);
                    let value = tail.get(1..1 + length)?;
                    let first = u32_at(value, 0);
                    match option {
                        53 => kind = *value.first()?,
                        1 => mask = first?,
                        3 => gateway = first?,
                        6 => names = [first?, u32_at(value, 4).unwrap_or(0)],
                        15 => called = name(value),
                        252 => proxy = web_address(value),
                        51 => time = first?,
                        54 => server = first?,
                        _ => {}
                    }
                    &tail[1 + length..]
                }
            };
        }
        let gateway = if is_near(gateway, ip, mask) { gateway } else { 0 };
        let chosen = match self.state {
            State::Looking => None,
            State::Asking(_, server) | State::Bound { server, .. } => Some(server),
        };
        if kind == OFFER && server != 0 && chosen.is_some_and(|chosen| chosen != server) && self.others.len() < MOST_OTHERS && self.others.iter().all(|other| other.0 != server) {
            self.others.push((server, gateway, names));
        }
        match (&self.state, kind) {
            (State::Looking, OFFER) if is_host(ip) && server != 0 => {
                self.state = State::Asking(ip, server);
                (self.next, self.wait, self.tries) = (now, 1000, 0);
                None
            }
            (&State::Asking(wanted, chosen), ACK) if ip == wanted && server == chosen => {
                (self.name, self.proxy) = (called, proxy);
                self.bind(now, ip, mask, gateway, names, time, server)
            }
            (&State::Bound { ip: old, server: chosen, .. }, ACK) if self.asked && ip == old && server == chosen && from == chosen => {
                self.bind(now, ip, mask, gateway, names, time, server)
            }
            (&State::Asking(_, chosen), NAK) if server == chosen => {
                self.restart(now + 1000, random);
                None
            }
            (&State::Bound { server: chosen, .. }, NAK) if self.asked && server == chosen && from == chosen => {
                self.restart(now, random);
                Some(News::Lost)
            }
            _ => None,
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn bind(&mut self, now: u64, ip: u32, mask: u32, gateway: u32, names: [u32; 2], time: u32, server: u32) -> Option<News> {
        if !(Config { ip, mask, ..Config::default() }).is_good() {
            return None;
        }
        let time = u64::from(time.max(60)) * 1000;
        self.state = State::Bound { ip, server, renew: now + time / 2, end: now + time };
        (self.next, self.asked) = (now + time / 2, false);
        Some(News::Has(Config { ip, mask, gateway, names: names.map(|name| if is_host(name) { name } else { 0 }) }))
    }
}
