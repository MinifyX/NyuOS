// SPDX-License-Identifier: GPL-2.0-or-later
//! IPv6 im eigenen Netz: Adressen selbst bilden (RFC 4862), Router finden und Nachbarn fragen (RFC 4861), Nameserver aus der
//! Ansage des Routers (RFC 8106) und die Anmeldung bei Switches, die Gruppen filtern (RFC 3810).
//!
//! Der hintere Teil jeder Adresse ist Zufall und nach jedem Start ein anderer. Die Nummer der Karte steht nirgends darin, sonst
//! ließe sich der Rechner in jedem Netz wiedererkennen. DHCPv6 gibt es nicht.
//!
//! Wer im selben Netz sitzt, kann sich als Router ausgeben, das liegt an IPv6. Deshalb zählt immer nur ein Router: Solange er da
//! ist, ändert kein anderer etwas.
use crate::wire::{self, is_host, is_link, u16_at, u32_at, Ip6, Mac};
use alloc::{boxed::Box, vec::Vec};

const ROUTERS: u128 = 0xff02 << 112 | 2;
const ALL: u128 = 0xff02 << 112 | 1;
const REPORTS: u128 = 0xff02 << 112 | 0x16;
const QUERY: u8 = 130;
const ROUTER_ASK: u8 = 133;
const ROUTER_SAYS: u8 = 134;
const ASK: u8 = 135;
const SAYS: u8 = 136;
const REPORT: u8 = 143;
/// Ohne Antwort nach dieser Zeit gehört die Adresse uns.
const CHECK: u64 = 1000;
const TRIES: u32 = 3;
/// Adressen samt der für das eigene Netz
const MOST_OWN: usize = 5;
const TWO_HOURS: u64 = 7_200_000;
/// So oft wird höchstens nach einem Router gefragt, wenn keiner antwortet.
const LONGEST_WAIT: u64 = 120_000;

struct Own {
    ip: u128,
    /// Alle mit demselben vorderen Teil sind direkt erreichbar.
    near: bool,
    /// Wird bis dahin noch geprüft
    check: Option<u64>,
    tries: u32,
    preferred: u64,
    valid: u64,
    /// Für neue Verbindungen nicht mehr
    old: bool,
}
struct Router {
    ip: u128,
    until: u64,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config6 {
    /// Gilt nur im eigenen Netz, 0 = noch keine
    pub link: u128,
    pub addresses: Vec<u128>,
    pub gateway: u128,
    pub names: [u128; 2],
}
pub struct Discovery {
    mac: Mac,
    random: fn() -> u32,
    started: bool,
    own: Vec<Own>,
    router: Option<Router>,
    pub names: [u128; 2],
    names_until: u64,
    pub mtu: usize,
    ask_at: u64,
    wait: u64,
    report_at: Option<u64>,
    /// Was auf die Leitung soll
    pub out: Vec<(Mac, Vec<u8>)>,
}

fn until(now: u64, seconds: u32) -> u64 {
    if seconds == u32::MAX { u64::MAX } else { now + u64::from(seconds) * 1000 }
}
/// Gruppe, in der jeder mithört, dessen Adresse so endet
fn group(ip: u128) -> u128 {
    0xff02 << 112 | 0x1_ff00_0000 | ip & 0xff_ffff
}
fn group_mac(ip: u128) -> Mac {
    let [.., a, b, c, d] = ip.to_be_bytes();
    [0x33, 0x33, a, b, c, d]
}
/// Adresse nur für Netze ohne Internet (RFC 4193)
fn is_private(ip: u128) -> bool {
    ip >> 121 == 0xfc >> 1
}
/// Eine Nachricht samt Zusätzen: Länge in Achterschritten
fn options(mut bytes: &[u8]) -> Option<Vec<(u8, &[u8])>> {
    let mut all = Vec::new();
    while let [kind, length, ..] = *bytes {
        let end = usize::from(length) * 8;
        if end == 0 {
            return None;
        }
        all.push((kind, bytes.get(2..end)?));
        bytes = &bytes[end..];
    }
    bytes.is_empty().then_some(all)
}
fn mac_in(options: &[(u8, &[u8])], wanted: u8) -> Option<Mac> {
    let mac: Mac = options.iter().find(|(kind, _)| *kind == wanted)?.1.try_into().ok()?;
    (mac[0] & 1 == 0).then_some(mac)
}
fn message(kind: u8, flags: u32, target: Option<u128>, option: Option<(u8, Mac)>) -> Vec<u8> {
    let mut out = Vec::with_capacity(32);
    out.extend([kind, 0, 0, 0]);
    out.extend(flags.to_be_bytes());
    out.extend(target.into_iter().flat_map(u128::to_be_bytes));
    if let Some((kind, mac)) = option {
        out.extend([kind, 1]);
        out.extend(mac);
    }
    out
}

impl Discovery {
    pub fn new(mac: Mac, random: fn() -> u32) -> Self {
        Discovery { mac, random, started: false, own: Vec::new(), router: None, names: [0; 2], names_until: 0, mtu: wire::MTU, ask_at: 0,
            wait: 4000, report_at: None, out: Vec::new() }
    }
    fn fresh(&self, front: u128) -> u128 {
        loop {
            let end = u64::from((self.random)()) << 32 | u64::from((self.random)());
            // Diese Bereiche sind vergeben (RFC 5453).
            if end > 0xffff_ffff && end >> 32 != 0xfdff_ffff && end >> 32 != 0x0200_5eff && !self.own.iter().any(|own| own.ip as u64 == end) {
                return front >> 64 << 64 | u128::from(end);
            }
        }
    }
    fn link(&self) -> Option<u128> {
        self.own.iter().find(|own| is_link(own.ip) && own.check.is_none()).map(|own| own.ip)
    }
    pub fn is_own(&self, ip: u128) -> bool {
        self.own.iter().any(|own| own.ip == ip && own.check.is_none())
    }
    /// Eigene Adresse für den Weg zu diesem Ziel (RFC 6724)
    pub fn source(&self, to: u128) -> Option<u128> {
        if is_link(to) {
            return self.link();
        }
        self.hop(to)?;
        let fits = |own: &&Own| own.check.is_none() && !is_link(own.ip) && (is_private(to) || !is_private(own.ip));
        self.own.iter().filter(fits).max_by_key(|own| (!own.old, is_private(own.ip) == is_private(to), (own.ip ^ to).leading_zeros())).map(|own| own.ip)
    }
    /// Der Nachbar, über den es dorthin geht
    pub fn hop(&self, to: u128) -> Option<u128> {
        let near = is_link(to) || self.own.iter().any(|own| own.near && own.check.is_none() && own.ip >> 64 == to >> 64);
        if near { Some(to) } else { self.router.as_ref().map(|router| router.ip) }
    }
    pub fn config(&self) -> Config6 {
        let ready = self.own.iter().filter(|own| own.check.is_none() && !is_link(own.ip));
        Config6 { link: self.link().unwrap_or(0), addresses: ready.map(|own| own.ip).collect(),
            gateway: self.router.as_ref().map_or(0, |router| router.ip), names: self.names }
    }

    fn send(&mut self, from: u128, to: u128, mac: Mac, content: &[u8]) {
        self.out.push((mac, wire::icmp6(from, to, 255, content)));
    }
    /// Fragt alle, die so enden könnten.
    pub fn ask(&mut self, target: u128) {
        let Some(from) = self.link() else { return };
        self.send(from, group(target), group_mac(group(target)), &message(ASK, 0, Some(target), Some((1, self.mac))));
    }
    /// Sagt Switches, welche Gruppen hier jemand hört. Sonst kämen Fragen nach unseren Adressen nicht an.
    fn report(&mut self, change: bool) {
        let mut groups: Vec<u128> = self.own.iter().map(|own| group(own.ip)).collect();
        groups.sort();
        groups.dedup();
        let mut content = message(REPORT, groups.len() as u32, None, None);
        for group in groups {
            content.extend([if change { 4 } else { 2 }, 0, 0, 0]);
            content.extend(group.to_be_bytes());
        }
        self.out.push((group_mac(REPORTS), wire::icmp6_group(self.link().unwrap_or(0), REPORTS, &content)));
    }
    /// Gehört die neue Adresse schon jemandem?
    fn check(&mut self, now: u64, at: usize) {
        self.own[at].check = Some(now + CHECK);
        let ip = self.own[at].ip;
        self.report(true);
        self.send(0, group(ip), group_mac(group(ip)), &message(ASK, 0, Some(ip), None));
    }
    fn add(&mut self, now: u64, front: u128, near: bool, preferred: u64, valid: u64) {
        if self.own.len() < MOST_OWN {
            self.own.push(Own { ip: self.fresh(front), near, check: None, tries: 1, preferred, valid, old: preferred <= now });
            self.check(now, self.own.len() - 1);
        }
    }
    /// Jemand anderes hat sie.
    fn taken(&mut self, now: u64, at: usize) {
        if self.own[at].tries >= TRIES {
            self.own.remove(at);
            return;
        }
        self.own[at].tries += 1;
        self.own[at].ip = self.fresh(self.own[at].ip);
        self.check(now, at);
    }
    /// Dort antwortet niemand mehr. Dann darf ein anderer Router übernehmen.
    pub fn silent(&mut self, now: u64, ip: u128) {
        if self.router.as_ref().is_some_and(|router| router.ip == ip) {
            self.router = None;
            (self.ask_at, self.wait) = (now, 4000);
        }
    }

    /// Erledigt Fälliges. `true`, wenn eine Adresse weg ist.
    pub fn poll(&mut self, now: u64) -> bool {
        if !self.started {
            self.started = true;
            self.add(now, 0xfe80 << 112, true, u64::MAX, u64::MAX);
        }
        let before = self.own.len();
        self.own.retain(|own| now < own.valid);
        let mut ready = false;
        for own in &mut self.own {
            own.old = own.preferred <= now;
            if own.check.is_some_and(|until| until <= now) {
                own.check = None;
                ready |= is_link(own.ip);
            }
        }
        if ready {
            (self.ask_at, self.wait) = (now, 4000);
        }
        if self.router.as_ref().is_some_and(|router| router.until <= now) {
            self.router = None;
            (self.ask_at, self.wait) = (now, 4000);
        }
        if self.names_until <= now {
            self.names = [0; 2];
        }
        if self.report_at.is_some_and(|at| at <= now) {
            self.report_at = None;
            self.report(false);
        }
        if let (None, Some(link), true) = (&self.router, self.link(), self.ask_at <= now) {
            self.send(link, ROUTERS, group_mac(ROUTERS), &message(ROUTER_ASK, 0, None, Some((1, self.mac))));
            self.ask_at = now + self.wait;
            self.wait = (self.wait * 2).min(LONGEST_WAIT);
        }
        self.own.len() < before
    }
    pub fn deadline(&self) -> u64 {
        let own = self.own.iter().flat_map(|own| [own.check.unwrap_or(u64::MAX), own.valid, if own.old { u64::MAX } else { own.preferred }]);
        let router = match &self.router {
            Some(router) => router.until,
            None if self.link().is_some() => self.ask_at,
            None => u64::MAX,
        };
        let names = if self.names == [0; 2] { u64::MAX } else { self.names_until };
        let start = if self.started { u64::MAX } else { 0 };
        own.chain([router, names, start, self.report_at.unwrap_or(u64::MAX)]).min().unwrap_or(u64::MAX)
    }

    /// Nachrichten zwischen Nachbarn. `Some((ip, mac))`: Jemand sagt, wo diese Adresse zu finden ist.
    pub fn receive(&mut self, now: u64, sender: Mac, packet: &Ip6) -> Option<(u128, Mac)> {
        let bytes = packet.content;
        let (kind, 0) = (*bytes.first()?, *bytes.get(1)?) else { return None };
        // Ein Router leitet so etwas nie weiter: Die Zahl 255 kann nur haben, wer im selben Netz sitzt.
        let hops = if kind == QUERY { 1 } else { 255 };
        if packet.hops != hops || sender == self.mac || !wire::is_icmp6(packet) {
            return None;
        }
        match kind {
            QUERY if is_link(packet.from) => {
                self.report_at = self.report_at.or(Some(now + CHECK));
                None
            }
            ROUTER_SAYS if self.link().is_some() && is_link(packet.from) && !self.is_own(packet.from) && (packet.to == ALL || Some(packet.to) == self.link()) => {
                self.router_says(now, packet.from, bytes);
                None
            }
            ASK => {
                self.asked(now, sender, packet);
                None
            }
            SAYS => {
                let target = u128::from_be_bytes(bytes.get(8..24)?.try_into().ok()?);
                if let Some(at) = self.own.iter().position(|own| own.ip == target) {
                    if self.own[at].check.is_some() {
                        self.taken(now, at);
                    }
                    return None;
                }
                Some((target, mac_in(&options(&bytes[24..])?, 2)?))
            }
            _ => None,
        }
    }
    fn asked(&mut self, now: u64, sender: Mac, packet: &Ip6) -> Option<()> {
        let target = u128::from_be_bytes(packet.content.get(8..24)?.try_into().ok()?);
        let at = self.own.iter().position(|own| own.ip == target)?;
        if packet.to != target && packet.to != group(target) {
            return None;
        }
        let checks = packet.from == 0;
        if self.own[at].check.is_some() {
            // Ein anderer prüft gerade dieselbe.
            if checks {
                self.taken(now, at);
            }
            return None;
        }
        // Nur Nachbarn erfahren es, gemerkt wird dabei nichts.
        if !checks && (self.is_own(packet.from) || self.hop(packet.from) != Some(packet.from)) || sender[0] & 1 != 0 {
            return None;
        }
        let mac = mac_in(&options(&packet.content[24..])?, 1);
        const ASKED: u32 = 0x4000_0000;
        const NEWEST: u32 = 0x2000_0000;
        let (to, mac, flags) = if checks { (ALL, group_mac(ALL), NEWEST) } else { (packet.from, mac.unwrap_or(sender), ASKED | NEWEST) };
        self.send(target, to, mac, &message(SAYS, flags, Some(target), Some((2, self.mac))));
        Some(())
    }
    fn router_says(&mut self, now: u64, from: u128, bytes: &[u8]) -> Option<()> {
        let options = options(bytes.get(16..)?)?;
        let time = u16_at(bytes, 6)?;
        if self.router.as_ref().is_some_and(|router| router.ip != from) {
            return None;
        }
        self.router = (time > 0).then(|| Router { ip: from, until: now + u64::from(time) * 1000 });
        for (kind, data) in options {
            match (kind, data.len()) {
                (3, 30) => {
                    let (length, flags) = (data[0], data[1]);
                    let (valid, preferred) = (u32_at(data, 2)?, u32_at(data, 6)?);
                    let front = u128::from_be_bytes(data[14..30].try_into().ok()?) >> 64 << 64;
                    if length != 64 || flags & 0x40 == 0 || !is_host(front) || is_link(front) || preferred > valid {
                        continue;
                    }
                    let (near, preferred, valid) = (flags & 0x80 != 0, until(now, preferred), until(now, valid));
                    match self.own.iter_mut().find(|own| own.ip >> 64 == front >> 64) {
                        Some(own) => {
                            // Eine gefälschte Ansage soll eine Adresse nicht sofort beenden können.
                            let least = own.valid.min(now + TWO_HOURS);
                            (own.near, own.preferred, own.valid) = (near, preferred, valid.max(least));
                            own.old = preferred <= now;
                        }
                        None if valid > now => self.add(now, front, near, preferred, valid),
                        None => {}
                    }
                }
                (5, 6) => {
                    let mtu = u32_at(data, 2)? as usize;
                    if (wire::LEAST_MTU..=wire::MTU).contains(&mtu) {
                        self.mtu = mtu;
                    }
                }
                (25, 22..) => {
                    let mut names = data[6..].chunks_exact(16).map(|name| u128::from_be_bytes(name.try_into().unwrap_or_default())).filter(|&name| is_host(name));
                    let time = u32_at(data, 2)?;
                    let all = [names.next().unwrap_or(0), names.next().unwrap_or(0)];
                    (self.names, self.names_until) = if time > 0 { (all, until(now, time)) } else { ([0; 2], 0) };
                }
                _ => {}
            }
        }
        Some(())
    }
}
/// Klein im Paketstapel, obwohl darin viel steht
pub type Place = Option<Box<Discovery>>;
