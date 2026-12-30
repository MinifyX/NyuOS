// SPDX-License-Identifier: GPL-2.0-or-later
//! Die beiden Listen aus dem Microsoft Trusted Root Program: `authroot.stl` nennt Aussteller und wofür sie bürgen dürfen, `disallowedcert.stl`
//! nennt Zertifikate, die nie gelten.
//!
//! Hier wird geprüft, ob Microsoft sie unterschrieben hat, und daraus entsteht, was auf dem Datenträger liegt: eine kleine Fassung, die jeder
//! ohne weitere Prüfung lesen kann. NyuOS nutzt die erste Liste nur für Programme und Zeitstempel, die zweite überall.
use crate::{chain::{trace, Roots}, der::*, program::Signed, Certificate, PROGRAMS, STAMPS};
use alloc::{collections::BTreeMap, vec::Vec};
use krypto::{hash::{Hash, Sha256}, old::Md5};

/// Microsoft Root Certificate Authority 2010. Beide Listen führen zu ihr, zu keiner anderen Wurzel dürfen sie das.
pub const ANCHOR: &[u8] = include_bytes!("../listen/microsoft-2010.der");
const LIST: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 10, 1];
/// Was für eine Liste es ist. Das erste ist auch der Zweck, für den das Zertifikat dessen gilt, der sie unterschreibt, bei beiden.
const FOR_ROOTS: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 10, 3, 9];
const FOR_BLOCKED: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 10, 3, 30];
/// Womit die Einträge benannt sind: SHA-1 des Zertifikats, oder so, wie es bei `is_blocked` steht
const BY_SHA1: &[u8] = &[0x2b, 14, 3, 2, 26];
const BY_SIGNED: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 10, 11, 15];
/// Was bei einem Eintrag steht, heißt so und dahinter die Nummer der Eigenschaft.
const PROPERTY: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 10, 11];
const MAGIC: &[u8; 8] = b"NyuListe";
/// Kennung, Nummer der Liste, Zeitpunkt
const HEAD: usize = 8 + 16 + 8;
/// Kürzer ist keine Prüfsumme in der Liste. Ein leerer Eintrag dagegen träfe alles.
const SHORTEST: usize = 16;

/// Wofür und wie lange ein Aussteller bürgt, erst für Programme, dann für Zeitstempel. Zeiten in Sekunden seit 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    /// Ab dann gilt nichts mehr von ihm. Was vorher unterschrieben wurde und einen Zeitstempel hat, gilt weiter.
    until: [u64; 2],
    /// Was er ab dann ausgestellt hat, gilt nicht.
    issued: [u64; 2],
}
impl Rule {
    pub(crate) const SIZE: usize = 32;
    pub const FREE: Rule = Rule { until: [u64::MAX; 2], issued: [u64::MAX; 2] };

    /// `now`: der Zeitpunkt, um den es geht, `from`: ab wann das Zertifikat unten am Weg gilt
    pub(crate) fn allows(&self, purpose: Option<&[u8]>, now: u64, from: u64) -> bool {
        let fits = |at: usize| now < self.until[at] && from < self.issued[at];
        match purpose {
            Some(PROGRAMS) => fits(0),
            Some(STAMPS) => fits(1),
            // Ohne bestimmten Zweck genügt einer. Für alles andere, auch für Server, ist die Liste nicht da.
            None => fits(0) || fits(1),
            Some(_) => false,
        }
    }
    fn is_useful(&self) -> bool {
        (0..2).any(|at| self.until[at] != 0 && self.issued[at] != 0)
    }
    fn write(&self) -> impl Iterator<Item = u8> {
        [self.until, self.issued].into_iter().flatten().flat_map(u64::to_le_bytes)
    }
    fn read(bytes: &[u8]) -> Option<Self> {
        let at = |number: usize| Some(u64::from_le_bytes(*bytes.get(8 * number..)?.first_chunk()?));
        Some(Rule { until: [at(0)?, at(1)?], issued: [at(2)?, at(3)?] })
    }
}

/// Eine Liste, die Microsoft unterschrieben hat
struct List<'a> {
    number: [u8; 16],
    time: u64,
    entries: Der<'a>,
}
impl<'a> Signed<'a> {
    /// `now`: Sekunden seit 1970
    fn list(&self, usage: &[u8], names: &[u8], anchor: &Roots, now: u64) -> Option<List<'a>> {
        const AHEAD: u64 = 24 * 3600;
        let mut fields = Der(self.content);
        let mut usages = fields.inside(SEQUENCE)?;
        if usages.take(OID)? != usage || !usages.is_empty() {
            return None;
        }
        fields.maybe(BYTES)?;
        let digits = fields.number()?;
        let mut number = [0; 16];
        number[16usize.checked_sub(digits.len())?..].copy_from_slice(digits);
        let time = fields.time()?;
        if matches!(fields.peek(), Some(UTC | TIME)) {
            fields.time()?;
        }
        if fields.inside(SEQUENCE)?.take(OID)? != names || time > now + AHEAD {
            return None;
        }
        let entries = fields.inside(SEQUENCE)?;
        fields.maybe(0xa0)?;
        // Die Unterzeichner wechseln jedes Jahr, und eine Liste gilt, bis es eine neue gibt. Also zählt, ob ihr Zertifikat damals galt.
        let own = Certificate::read(&self.certificates[self.own]).ok()?;
        let is_named = own.purposes.is_some_and(|purposes| {
            let mut list = Der(purposes);
            core::iter::from_fn(|| list.take(OID)).any(|oid| oid == FOR_ROOTS)
        });
        let is_good = is_named && trace(own, &self.certificates, anchor, Some(FOR_ROOTS), time).faults.is_empty();
        (fields.is_empty() && !entries.is_empty() && is_good).then_some(List { number, time, entries })
    }
}
impl List<'_> {
    /// Nur eine neuere ersetzt die alte. Sonst könnte jemand mit einer alten Liste Gesperrtes wieder gelten lassen.
    fn is_newer(&self, old: &[u8]) -> bool {
        head(old).is_none_or(|(number, time, _)| self.number > number && self.time >= time)
    }
    fn head(&self) -> Vec<u8> {
        [&MAGIC[..], &self.number, &self.time.to_le_bytes()].concat()
    }
}
fn anchored(anchor: &[u8]) -> Roots {
    Roots::new([&(anchor.len() as u32).to_le_bytes()[..], anchor].concat())
}
fn head(bytes: &[u8]) -> Option<([u8; 16], u64, &[u8])> {
    let (head, rest) = bytes.split_at_checked(HEAD)?;
    let (number, time) = head.strip_prefix(MAGIC)?.split_first_chunk()?;
    Some((*number, u64::from_le_bytes(*time.first_chunk()?), rest))
}
/// Von wann die Liste auf dem Datenträger ist
pub fn time_of(bytes: &[u8]) -> Option<u64> {
    head(bytes).map(|head| head.1)
}

/// Was in einer der Listen steht, bevor jemand die Unterschrift geprüft hat: nur gut, um herauszufinden, welche Zertifikate noch zu holen sind.
/// Liefert deren SHA-1 und SHA-256.
pub fn wanted(raw: &[u8]) -> Option<Vec<([u8; 20], [u8; 32])>> {
    let signed = Signed::read(raw, LIST, SEQUENCE)?;
    let mut fields = Der(signed.content);
    let entries = core::iter::from_fn(|| fields.any()).filter(|part| part.0 == SEQUENCE).nth(2)?;
    read_entries(Der(entries.1))?.into_iter().map(|(name, entry)| Some((name.try_into().ok()?, entry.sum))).collect()
}
struct Entry {
    sum: [u8; 32],
    rule: Rule,
}
/// Alle Einträge, die für Programme oder Zeitstempel bürgen
fn read_entries(mut list: Der<'_>) -> Option<Vec<(&[u8], Entry)>> {
    let mut all = Vec::new();
    while !list.is_empty() {
        let mut one = list.inside(SEQUENCE)?;
        let name = one.take(BYTES)?;
        let (mut sum, mut rule, mut attributes) = (None, Rule::FREE, one.inside(SET)?);
        let (mut purposes, mut denied, mut until, mut issued, mut narrowed) = (None, None, None, None, None);
        while !attributes.is_empty() {
            let mut attribute = attributes.inside(SEQUENCE)?;
            let oid = attribute.take(OID)?;
            let mut values = attribute.inside(SET)?;
            let value = values.take(BYTES)?;
            if !values.is_empty() || !attribute.is_empty() {
                return None;
            }
            match oid.strip_prefix(PROPERTY) {
                Some([9]) => purposes = Some(value),
                Some([98]) => sum = Some(value.try_into().ok()?),
                // Nummer 128 gilt nur für das, was der Aussteller selbst ausstellt. Mehr als dass wir ihm dann nicht mehr trauen, muss niemand wissen.
                Some([104] | [0x81, 0]) => until = moment(value)?.into_iter().chain(until).min(),
                Some([122]) => denied = Some(value),
                Some([126]) => issued = moment(value)?,
                Some([127]) => narrowed = Some(value),
                // Name, Kennung des Schlüssels, strengere Regeln für Server: ändern hier nichts.
                _ => {}
            }
        }
        for (at, purpose) in [PROGRAMS, STAMPS].into_iter().enumerate() {
            let is_listed = |list: Option<&[u8]>| list.map_or(Some(None), |list| has(list, purpose).map(Some));
            if !is_listed(purposes)?.unwrap_or(true) || is_listed(denied)?.unwrap_or(false) {
                (rule.until[at], rule.issued[at]) = (0, 0);
                continue;
            }
            rule.until[at] = until.unwrap_or(u64::MAX);
            if is_listed(narrowed)?.unwrap_or(true) {
                rule.issued[at] = issued.unwrap_or(u64::MAX);
            }
        }
        if rule.is_useful() {
            all.push((name, Entry { sum: sum?, rule }));
        }
    }
    Some(all)
}
/// Eine Liste von Zwecken. `None`: nicht lesbar
fn has(list: &[u8], purpose: &[u8]) -> Option<bool> {
    let (mut outer, mut found) = (Der(list), false);
    let mut list = outer.inside(SEQUENCE)?;
    while !list.is_empty() {
        found |= list.take(OID)? == purpose;
    }
    outer.is_empty().then_some(found)
}
/// Zählt bei Windows in Zehntelmikrosekunden seit 1601. Leer heißt, dass Microsoft das Datum wieder aufgehoben hat.
fn moment(value: &[u8]) -> Option<Option<u64>> {
    if value.is_empty() {
        return Some(None);
    }
    Some(Some((u64::from_le_bytes(value.try_into().ok()?) / 10_000_000).saturating_sub(11_644_473_600)))
}

/// Macht aus `authroot.stl` die Liste für den Datenträger. Die Zertifikate stehen nicht darin, sie kommen aus der alten Liste und aus `more`.
/// `None`: nicht von Microsoft, nicht neuer oder unvollständig. Dann bleibt es bei der alten.
pub fn authorities(raw: &[u8], old: &[u8], more: &[&[u8]], anchor: &[u8], now: u64) -> Option<Vec<u8>> {
    let signed = Signed::read(raw, LIST, SEQUENCE)?;
    let list = signed.list(FOR_ROOTS, BY_SHA1, &anchored(anchor), now)?;
    if !list.is_newer(old) {
        return None;
    }
    let known: BTreeMap<[u8; 32], &[u8]> = entries(old).map(|(_, raw)| raw).chain(more.iter().copied()).map(|raw| (Sha256::of(&[raw]), raw)).collect();
    let mut out = list.head();
    for (_, entry) in read_entries(list.entries)? {
        let raw = known.get(&entry.sum)?;
        out.extend((raw.len() as u32).to_le_bytes());
        out.extend(entry.rule.write());
        out.extend_from_slice(raw);
    }
    Some(out)
}
/// Dasselbe für `disallowedcert.stl`
pub fn blocked(raw: &[u8], old: &[u8], anchor: &[u8], now: u64) -> Option<Vec<u8>> {
    let signed = Signed::read(raw, LIST, SEQUENCE)?;
    let mut list = signed.list(FOR_BLOCKED, BY_SIGNED, &anchored(anchor), now)?;
    if !list.is_newer(old) {
        return None;
    }
    let mut out = list.head();
    while !list.entries.is_empty() {
        let name = list.entries.inside(SEQUENCE)?.take(BYTES)?;
        if !(SHORTEST..=64).contains(&name.len()) {
            return None;
        }
        out.push(name.len() as u8);
        out.extend_from_slice(name);
    }
    Some(out)
}
/// Die Aussteller aus einer Liste vom Datenträger
pub(crate) fn entries(bytes: &[u8]) -> impl Iterator<Item = (Rule, &[u8])> {
    let mut rest = head(bytes).map_or(&[][..], |head| head.2);
    core::iter::from_fn(move || {
        let (length, after) = rest.split_first_chunk()?;
        let (rule, after) = after.split_at_checked(Rule::SIZE)?;
        let (raw, after) = after.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        rest = after;
        Some((Rule::read(rule)?, raw))
    })
}
/// Eine Liste von Hand, etwa für Tests
pub fn write(all: &[(Rule, &[u8])]) -> Vec<u8> {
    let mut out = [&MAGIC[..], &[0; HEAD - 8]].concat();
    for (rule, raw) in all {
        out.extend((raw.len() as u32).to_le_bytes());
        out.extend(rule.write());
        out.extend_from_slice(raw);
    }
    out
}
/// Steht dieses Zertifikat in der Sperrliste vom Datenträger?
///
/// Benannt ist es mit der Prüfsumme, die darin unterschrieben ist, oder mit der MD5-Summe seines Schlüssels. So steht es in `wincrypt.h`. Mit dem
/// Schlüssel ist auch jedes andere Zertifikat gesperrt, das ihn benutzt.
pub(crate) fn is_blocked(bytes: &[u8], one: &Certificate) -> bool {
    let mut rest = head(bytes).map_or(&[][..], |head| head.2);
    if rest.is_empty() {
        return false;
    }
    let names = [one.signed_sum(), one.key_bits().map(|bits| Md5::of(&[bits]).to_vec())];
    core::iter::from_fn(|| next_blocked(&mut rest)).any(|name| names.iter().flatten().any(|own| own == name))
}
fn next_blocked<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (&length, after) = rest.split_first()?;
    let (name, after) = after.split_at_checked(length.into())?;
    *rest = after;
    Some(name)
}
/// Ist die Sperrliste vom Datenträger da, nicht leer und bis zum Ende lesbar?
pub(crate) fn is_whole(bytes: &[u8]) -> bool {
    let mut rest = head(bytes).map_or(&[][..], |head| head.2);
    let is_filled = !rest.is_empty();
    while next_blocked(&mut rest).is_some() {}
    is_filled && rest.is_empty()
}
