// SPDX-License-Identifier: GPL-2.0-or-later
//! Mit welcher Adresse der Karte sich der PC in welchem Netz zeigt.
//!
//! In fremden Netzen ist sie zufällig, für jedes Netz und jeden Tag eine andere. So erkennt ihn niemand wieder. Zu Hause ist es immer die
//! echte, denn dort hängen feste Adressen und Regeln des Routers daran. Erkannt wird ein Netz an seinem Router.
use crate::{manual::read_ip, wire::Mac};
use alloc::{format, string::String, vec::Vec};

/// Mehr merkt er sich nicht, das Netz, das am längsten her ist, fällt weg.
pub const MOST: usize = 256;
/// Nach so vielen Netzen wird beim Einstecken gefragt, bevor sich der PC eine Adresse holt. Mehr verriete nur, wo er schon war.
pub const MOST_ASKED: usize = 2;
const HEAD: &str = "NyuOS Netzadressen 1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    #[default]
    Auto,
    Real,
    Random,
}
impl Choice {
    pub fn word(self) -> &'static str {
        match self {
            Choice::Auto => "automatisch",
            Choice::Real => "echt",
            Choice::Random => "zufaellig",
        }
    }
    pub fn read(word: &str) -> Option<Self> {
        [Choice::Auto, Choice::Real, Choice::Random].into_iter().find(|choice| choice.word() == word)
    }
}
/// Ein Netz, in dem der PC schon war
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub router: Mac,
    /// Seine IPv4-Adresse, 0 = keine
    pub gateway: u32,
    pub choice: Choice,
    /// Die zufällige Adresse und der Tag, an dem sie gilt
    pub day: u32,
    pub mac: Mac,
    /// Die Nameserver, die das Netz zuletzt genannt hat, siehe `watch`
    pub names: [u32; 2],
}
/// Das zuletzt besuchte Netz steht am Ende.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identities {
    /// Gilt überall, wo für das Netz selbst nichts gewählt ist
    pub all: Choice,
    pub entries: Vec<Entry>,
}
/// Woran der PC ein Netz erkennt, bevor er sich dort eine Adresse holt, und wie er sich dann zeigt
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known {
    pub gateway: u32,
    pub router: Mac,
    pub mac: Mac,
    /// Nennt er auch seinen Namen?
    pub named: bool,
}

/// Eine zufällige Adresse: von niemandem vergeben (zweites Bit) und für ein einzelnes Gerät (erstes Bit aus)
pub fn random_mac(random: u64) -> Mac {
    let [a, b, c, d, e, f, ..] = random.to_le_bytes();
    [a & 0xfc | 2, b, c, d, e, f]
}
fn write_mac(mac: Mac) -> String {
    mac.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn read_mac(text: &str) -> Option<Mac> {
    let good = text.len() == 12 && text.bytes().all(|digit| digit.is_ascii_hexdigit());
    let [_, _, mac @ ..] = u64::from_str_radix(text, 16).ok().filter(|_| good)?.to_be_bytes();
    Some(mac)
}
impl Identities {
    pub fn write(&self) -> String {
        let mut out = format!("{HEAD}\nalle {}\n", self.all.word());
        for entry in &self.entries {
            let [gateway, one, two] = [entry.gateway, entry.names[0], entry.names[1]].map(|ip| {
                let [a, b, c, d] = ip.to_be_bytes();
                format!("{a}.{b}.{c}.{d}")
            });
            out.push_str(&format!("{} {gateway} {} {} {} {one} {two}\n", write_mac(entry.router), entry.choice.word(), entry.day, write_mac(entry.mac)));
        }
        out
    }
    /// Was unverständlich ist, zählt nicht. Dann ist die Adresse dort eben eine neue.
    pub fn read(text: &str) -> Self {
        let mut lines = text.lines();
        let mut found = Identities::default();
        if lines.next() != Some(HEAD) {
            return found;
        }
        for line in lines {
            if let Some(choice) = line.strip_prefix("alle ").and_then(Choice::read) {
                found.all = choice;
            }
            let entry = || {
                let mut parts = line.split(' ');
                let entry = Entry { router: read_mac(parts.next()?)?, gateway: read_ip(parts.next()?)?, choice: Choice::read(parts.next()?)?, day: parts.next()?.parse().ok()?,
                    mac: read_mac(parts.next()?).filter(|mac| mac[0] & 3 == 2)?, names: [read_ip(parts.next()?)?, read_ip(parts.next()?)?] };
                parts.next().is_none().then_some(entry)
            };
            if let Some(entry) = entry().filter(|_| found.entries.len() < MOST) {
                found.entries.push(entry);
            }
        }
        found
    }
    pub fn find(&self, router: Mac) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.router == router)
    }
    /// Zeigt sich der PC in diesem Netz mit seiner echten Adresse? `home`: Der Benutzer nennt es privat, oder es ist eine Domäne.
    pub fn is_real(&self, router: Mac, home: bool) -> bool {
        let own = self.find(router).map_or(Choice::Auto, |entry| entry.choice);
        match if own == Choice::Auto { self.all } else { own } {
            Choice::Auto => home,
            choice => choice == Choice::Real,
        }
    }
    /// Der PC ist in diesem Netz angekommen. Gibt es dort für heute schon eine zufällige Adresse, bleibt es bei der, sonst wird es `fresh`.
    pub fn arrive(&mut self, router: Mac, gateway: u32, day: u32, fresh: Mac) -> Mac {
        let old = self.entries.iter().position(|entry| entry.router == router).map(|at| self.entries.remove(at));
        let mut entry = old.unwrap_or(Entry { router, gateway, choice: Choice::Auto, day, mac: fresh, names: [0; 2] });
        if entry.day != day {
            (entry.day, entry.mac) = (day, fresh);
        }
        if gateway != 0 {
            entry.gateway = gateway;
        }
        if self.entries.len() >= MOST {
            // Wo der Benutzer etwas gewählt hat, bleibt es möglichst stehen.
            let at = self.entries.iter().position(|entry| entry.choice == Choice::Auto).unwrap_or(0);
            self.entries.remove(at);
        }
        self.entries.push(entry);
        entry.mac
    }
    /// Merkt sich die Nameserver dieses Netzes und sagt, welche es vorher waren. `None`: Es sind dieselben, oder das Netz ist unbekannt.
    pub fn rename(&mut self, router: Mac, names: [u32; 2]) -> Option<[u32; 2]> {
        let entry = self.entries.iter_mut().find(|entry| entry.router == router).filter(|entry| entry.names != names)?;
        Some(core::mem::replace(&mut entry.names, names))
    }
    /// Die Netze, die er vor der ersten Anfrage erkennen soll, und wie er sich dort zeigt. Das letzte zuerst.
    pub fn known(&self, day: u32, real: Mac, is_home: impl Fn(Mac) -> bool) -> Vec<Known> {
        let shown = |entry: &Entry| {
            let home = is_home(entry.router);
            let is_real = self.is_real(entry.router, home);
            // Die von gestern gilt nicht mehr, dann ist jede neue so gut wie die andere.
            (entry.gateway != 0 && (is_real || entry.day == day)).then_some(Known { gateway: entry.gateway, router: entry.router,
                mac: if is_real { real } else { entry.mac }, named: is_real && home })
        };
        self.entries.iter().rev().filter_map(shown).take(MOST_ASKED).collect()
    }
}
