// SPDX-License-Identifier: GPL-2.0-or-later
//! Hat der Aussteller ein Zertifikat zurückgezogen? Liest seine Sperrlisten (RFC 5280, 5) und Auskünfte (OCSP, RFC 6960).
//!
//! Geholt wird hier nichts. Was sich nicht sicher sagen lässt, heißt `Offline` oder `Unnamed` und nie `Good`.
use crate::{der::*, method, Certificate, Method};
use alloc::{string::String, vec::Vec};
use krypto::{hash::{Hash, Sha256}, old::Sha1, rsa::Kind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Good,
    /// Seit wann, in Sekunden seit 1970
    Revoked(u64),
    /// Der Aussteller sagt, wo es steht, aber dort war keine brauchbare Antwort zu bekommen.
    Offline,
    /// Das Zertifikat nennt keine Stelle, bei der man fragen könnte.
    Unnamed,
}
/// Ein Zustand, und bis wann er gilt
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    pub state: State,
    pub until: u64,
}
/// So viele Stellen je Zertifikat fragen wir höchstens.
const MOST_PLACES: usize = 4;
/// Länger ist kein Weg, und mehr nimmt der Kernel nicht an.
pub const MOST: usize = 10;
/// So viel dürfen alle Zertifikate eines Wegs zusammen belegen.
pub const LONGEST_ORDER: usize = 1 << 16;
/// Um so viel darf die Uhr des Ausstellers vorgehen.
const AHEAD: u64 = 300;
/// Unterschreiben darf er damit auch Sperrlisten (`cRLSign`).
const SIGNS_LISTS: u8 = 2;
const URL: u8 = 0x86;
const ENUMERATED: u8 = 10;
const OCSP: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 0x30, 1];
const BASIC: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 0x30, 1, 1];
/// Dieser Schlüssel darf für den Aussteller Auskunft geben.
const ANSWERS: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 3, 9];
const SHA1: &[u8] = &[0x2b, 14, 3, 2, 26];

fn address(bytes: &[u8]) -> Option<&str> {
    let text = core::str::from_utf8(bytes).ok()?;
    // Über HTTPS bräuchte es dafür wieder ein Zertifikat. Unterschrieben ist die Antwort ohnehin.
    let is_plain = text.get(..7).is_some_and(|start| start.eq_ignore_ascii_case("http://"));
    // Leerzeichen gehören nicht in eine Adresse, bei Microsoft stehen trotzdem welche darin. `place` schreibt sie richtig.
    (is_plain && text.len() <= 1024 && text.bytes().all(|byte| byte == b' ' || byte.is_ascii_graphic())).then_some(text)
}
/// Alle Adressen in einer Angabe nach `DistributionPointName`
fn full_name<'a>(name: &'a [u8], out: &mut Vec<&'a str>) -> Option<()> {
    let mut names = Der(name).inside(0xa0)?;
    while !names.is_empty() {
        let (tag, text, _) = names.any()?;
        if tag == URL {
            out.extend(address(text));
        }
    }
    Some(())
}
fn bare(serial: &[u8]) -> &[u8] {
    serial.strip_prefix(&[0]).filter(|rest| !rest.is_empty()).unwrap_or(serial)
}
impl<'a> Certificate<'a> {
    /// Wo die Sperrliste liegt, die für dieses Zertifikat gilt
    pub fn lists(&self) -> Vec<&'a str> {
        let mut found = Vec::new();
        let Some(mut points) = self.points.and_then(|points| Der(points).inside(SEQUENCE)) else { return found };
        while let Some(mut point) = points.inside(SEQUENCE) {
            // Eine Liste nur für manche Gründe oder von jemand anderem sagt nie, dass alles gut ist.
            if let (Some(Some(name)), true) = (point.maybe(0xa0), point.is_empty()) {
                full_name(name, &mut found);
            }
        }
        found.truncate(MOST_PLACES);
        found
    }
    /// Wer Auskunft über dieses Zertifikat gibt
    pub fn responders(&self) -> Vec<&'a str> {
        let mut found = Vec::new();
        let Some(mut list) = self.access.and_then(|access| Der(access).inside(SEQUENCE)) else { return found };
        while let Some(mut one) = list.inside(SEQUENCE) {
            if let (Some(OCSP), Some((URL, text, _))) = (one.take(OID), one.any()) {
                found.extend(address(text));
            }
        }
        found.truncate(MOST_PLACES);
        found
    }
    /// Nennt es überhaupt eine Stelle?
    pub fn is_listed(&self) -> bool {
        !self.lists().is_empty() || !self.responders().is_empty()
    }
    /// Der Schlüssel ohne sein Verfahren
    pub(crate) fn key_bits(&self) -> Option<&'a [u8]> {
        let mut owner = self.owner;
        owner.take(SEQUENCE)?;
        owner.bits()
    }
    fn has_issued(&self, own: &Certificate) -> bool {
        own.issuer == self.subject && self.has_signed(own.method, own.body, own.signature)
    }
    /// Nur mit Verfahren, die noch halten
    fn has_signed(&self, method: Option<Method>, body: &[u8], signature: &[u8]) -> bool {
        let is_old = matches!(method, None | Some(Method::Rsa(Kind::Sha1 | Kind::Md5Sha1)));
        !is_old && method.zip(self.key()).is_some_and(|(method, key)| key.verify(method, body, signature))
    }
}
/// Etwas Unterschriebenes: Inhalt, unterschriebene Bytes, Verfahren, Unterschrift, und was noch dahinter steht
struct Sealed<'a> {
    content: &'a [u8],
    body: &'a [u8],
    kind: &'a [u8],
    kind_raw: &'a [u8],
    signature: &'a [u8],
    rest: Der<'a>,
}
impl<'a> Sealed<'a> {
    fn read(raw: &'a [u8]) -> Option<Self> {
        let mut outer = Der(raw);
        let mut all = outer.inside(SEQUENCE)?;
        let (SEQUENCE, content, body) = all.any()? else { return None };
        let (SEQUENCE, kind, kind_raw) = all.any()? else { return None };
        let signature = all.bits()?;
        outer.is_empty().then_some(Sealed { content, body, kind, kind_raw, signature, rest: all })
    }
}
/// Ruft `known` für jede Erweiterung. `None` auch, wenn eine wichtig ist, die es nicht kennt.
fn extensions<'a>(raw: &'a [u8], mut known: impl FnMut(&'a [u8], &'a [u8]) -> Option<bool>) -> Option<()> {
    let mut outer = Der(raw);
    let mut list = outer.inside(SEQUENCE)?;
    while !list.is_empty() {
        let mut one = list.inside(SEQUENCE)?;
        let (oid, critical, value) = (one.take(OID)?, one.flag()?, one.take(BYTES)?);
        if !one.is_empty() || !known(oid, value)? && critical {
            return None;
        }
    }
    outer.is_empty().then_some(())
}
fn is_time(tag: Option<u8>) -> bool {
    matches!(tag, Some(UTC | TIME))
}

/// Was die Sperrliste `raw` über `own` sagt. `None`: nichts, worauf Verlass ist.
#[must_use]
pub fn by_list(raw: &[u8], own: &Certificate, issuer: &Certificate, now: u64) -> Option<Answer> {
    let list = Sealed::read(raw)?;
    let mut fields = Der(list.content);
    // Fassung 1 kennt keine Erweiterungen und nennt sich nicht.
    let is_second = match fields.maybe(INTEGER)? {
        None => false,
        Some([1]) => true,
        Some(_) => return None,
    };
    if fields.any()?.2 != list.kind_raw || !list.rest.is_empty() || fields.take(SEQUENCE)? != issuer.subject {
        return None;
    }
    let from = fields.time()?;
    // Ohne Ende wüsste niemand, ob jemand eine alte vorzeigt.
    let until = if is_time(fields.peek()) { fields.time()? } else { return None };
    if from > now + AHEAD || until < now || issuer.usage.is_some_and(|usage| usage & SIGNS_LISTS == 0) {
        return None;
    }
    let entries = fields.maybe(SEQUENCE)?.unwrap_or_default();
    match fields.maybe(0xa0)? {
        Some(_) if !is_second => return None,
        Some(more) => extensions(more, |oid, value| Some(match oid {
            // Eine Ergänzung zu einer anderen Liste ist für sich allein unvollständig.
            [0x55, 0x1d, 27] => return None,
            [0x55, 0x1d, 28] => {
                is_meant(value, own)?;
                true
            }
            _ => false,
        }))?,
        None => {}
    }
    if !fields.is_empty() || !issuer.has_issued(own) || !issuer.has_signed(method(Der(list.kind)), list.body, list.signature) {
        return None;
    }
    let (mut entries, mut is_clear) = (Der(entries), true);
    while !entries.is_empty() {
        let mut one = entries.inside(SEQUENCE)?;
        let (serial, mut since) = (one.take(INTEGER)?, one.time()?);
        let is_it = bare(serial) == bare(own.serial);
        if !one.is_empty() {
            let fine = extensions(one.0, |oid, value| Some(match oid {
                [0x55, 0x1d, 21] => true,
                // Ab dann war der Schlüssel vermutlich schon in fremden Händen.
                [0x55, 0x1d, 24] => {
                    since = since.min(Der(value).time().unwrap_or(since));
                    true
                }
                _ => false,
            }));
            is_clear &= fine.is_some();
        }
        if is_it {
            return Some(Answer { state: State::Revoked(since), until });
        }
    }
    // Steht irgendwo etwas Wichtiges, das wir nicht verstehen, sagt die Liste über die anderen nichts Sicheres.
    is_clear.then_some(Answer { state: State::Good, until })
}
/// Gilt eine Liste mit diesem Geltungsbereich für `own`?
fn is_meant(value: &[u8], own: &Certificate) -> Option<()> {
    let mut outer = Der(value);
    let mut scope = outer.inside(SEQUENCE)?;
    if let Some(name) = scope.maybe(0xa0)? {
        let mut names = Vec::new();
        full_name(name, &mut names)?;
        let wanted = own.lists();
        if !names.iter().any(|name| wanted.contains(name)) {
            return None;
        }
    }
    let mut flag = |tag| Some(match scope.maybe(tag)? {
        None | Some([0]) => false,
        Some([255]) => true,
        _ => return None,
    });
    let (only_users, only_issuers) = (flag(0x81)?, flag(0x82)?);
    // Nur manche Gründe, Einträge fremder Aussteller oder nur Attribute: Das kommt praktisch nicht vor.
    let is_meant = !(only_users && own.authority || only_issuers && !own.authority);
    (is_meant && scope.is_empty() && outer.is_empty()).then_some(())
}

fn der(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
    let length: usize = parts.iter().map(|part| part.len()).sum();
    let mut out = alloc::vec![tag];
    match length {
        0..0x80 => out.push(length as u8),
        0x80..0x100 => out.extend([0x81, length as u8]),
        _ => out.extend([0x82, (length >> 8) as u8, length as u8]),
    }
    parts.iter().for_each(|part| out.extend_from_slice(part));
    out
}
/// Name und Schlüssel des Ausstellers als SHA-1. Hier ist das nur ein Kürzel, und manche verstehen kein anderes.
fn short(issuer: &Certificate) -> Option<[[u8; 20]; 2]> {
    Some([Sha1::of(&[&der(SEQUENCE, &[issuer.subject])]), Sha1::of(&[issuer.key_bits()?])])
}
/// Die Frage nach `own` an die Auskunft
pub fn question(own: &Certificate, issuer: &Certificate) -> Option<Vec<u8>> {
    let [name, key] = short(issuer)?;
    let kind = der(SEQUENCE, &[&der(OID, &[SHA1]), &[5, 0]]);
    let id = der(SEQUENCE, &[&kind, &der(BYTES, &[&name]), &der(BYTES, &[&key]), &der(INTEGER, &[own.serial])]);
    Some((0..4).fold(id, |inner, _| der(SEQUENCE, &[&inner])))
}
/// Was die Auskunft `raw` über `own` sagt. `None`: nichts, worauf Verlass ist.
#[must_use]
pub fn by_answer(raw: &[u8], own: &Certificate, issuer: &Certificate, now: u64) -> Option<Answer> {
    let mut outer = Der(raw);
    let mut all = outer.inside(SEQUENCE)?;
    if all.take(ENUMERATED)? != [0] || !outer.is_empty() || !issuer.has_issued(own) {
        return None;
    }
    let mut inner = all.inside(0xa0)?.inside(SEQUENCE)?;
    if inner.take(OID)? != BASIC {
        return None;
    }
    let mut answer = Sealed::read(inner.take(BYTES)?)?;
    let method = method(Der(answer.kind));
    let is_signed = issuer.has_signed(method, answer.body, answer.signature) || {
        // Meist antwortet jemand in seinem Auftrag, mit einem Zertifikat nur dafür.
        let mut list = answer.rest.maybe(0xa0)?.and_then(|list| Der(list).inside(SEQUENCE))?;
        core::iter::from_fn(|| list.any()).take(4).filter_map(|one| Certificate::read(one.2).ok()).any(|one| {
            one.purposes.is_some() && one.is_for(ANSWERS) && (one.from..=one.until).contains(&now) && issuer.has_issued(&one) && one.has_signed(method, answer.body, answer.signature)
        })
    };
    if !is_signed {
        return None;
    }
    let mut fields = Der(answer.content);
    fields.maybe(0xa0)?;
    fields.any()?; // Wer antwortet, zeigt die Unterschrift.
    fields.time()?;
    let mut list = fields.inside(SEQUENCE)?;
    if let Some(more) = fields.maybe(0xa1)? {
        extensions(more, |_, _| Some(false))?;
    }
    let [name, key] = short(issuer)?;
    while !list.is_empty() {
        let mut one = list.inside(SEQUENCE)?;
        let mut id = one.inside(SEQUENCE)?;
        let is_same = id.inside(SEQUENCE)?.take(OID)? == SHA1 && id.take(BYTES)? == name && id.take(BYTES)? == key && bare(id.take(INTEGER)?) == bare(own.serial);
        if !is_same {
            continue;
        }
        let (tag, status, _) = one.any()?;
        let from = one.time()?;
        let until = Der(one.maybe(0xa0)??).time()?;
        if let Some(more) = one.maybe(0xa1)? {
            extensions(more, |_, _| Some(false))?;
        }
        if from > now + AHEAD || until < now {
            return None;
        }
        let state = match tag {
            0x80 => State::Good,
            0xa1 => State::Revoked(Der(status).time()?),
            _ => return None,
        };
        return Some(Answer { state, until });
    }
    None
}

/// Der Weg von einem Zertifikat nach oben als Auftrag: vor jedem seine Länge in vier Bytes
pub fn write_order(path: &[Vec<u8>]) -> Vec<u8> {
    path.iter().flat_map(|one| [&(one.len() as u32).to_le_bytes(), &one[..]].concat()).collect()
}
/// Wo in so einem Auftrag die einzelnen Zertifikate stehen
pub fn read_order(bytes: &[u8]) -> Option<Vec<&[u8]>> {
    let (mut rest, mut all) = (bytes, Vec::new());
    while !rest.is_empty() {
        let (length, after) = rest.split_first_chunk()?;
        let (one, after) = after.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        all.push(one);
        rest = after;
    }
    (bytes.len() <= LONGEST_ORDER && all.len() <= MOST).then_some(all)
}
/// Woran sich ein Ergebnis wiederfindet. Der ganze Weg gehört dazu: Unter einem anderen Aussteller gälte vielleicht etwas anderes.
pub fn name_of(path: &[&[u8]]) -> [u8; 32] {
    let sums: Vec<[u8; 32]> = path.iter().map(|one| <Sha256 as Hash>::of(&[one])).collect();
    <Sha256 as Hash>::of(&[sums.as_flattened()])
}
impl Answer {
    pub const SIZE: usize = 24;
    pub fn write(&self) -> [u8; Self::SIZE] {
        let (state, since) = match self.state {
            State::Good => (0u64, 0),
            State::Revoked(since) => (1, since),
            State::Offline => (2, 0),
            State::Unnamed => (3, 0),
        };
        let mut out = [0; Self::SIZE];
        for (place, word) in out.chunks_exact_mut(8).zip([state, since, self.until]) {
            place.copy_from_slice(&word.to_le_bytes());
        }
        out
    }
    pub fn read(bytes: &[u8; Self::SIZE]) -> Option<Self> {
        let word = |at: usize| bytes[8 * at..].first_chunk().map_or(0, |word| u64::from_le_bytes(*word));
        let state = match word(0) {
            0 => State::Good,
            1 => State::Revoked(word(1)),
            2 => State::Offline,
            3 => State::Unnamed,
            _ => return None,
        };
        Some(Answer { state, until: word(2) })
    }
}
/// Das Urteil über einen ganzen Weg: Ein zurückgezogenes Zertifikat zählt mehr als eines, von dem niemand etwas weiß.
pub fn worst(states: &[State]) -> State {
    let weight = |state: &State| match state {
        State::Good => 0,
        State::Unnamed => 1,
        State::Offline => 2,
        State::Revoked(_) => 3,
    };
    // Von mehreren gesperrten zählt das am frühesten gesperrte.
    states.iter().copied().max_by_key(|state| (weight(state), if let State::Revoked(since) = state { u64::MAX - since } else { 0 })).unwrap_or(State::Good)
}
/// Wo etwas zu holen ist: Rechner, Port und der Rest der Adresse
pub fn place(url: &str) -> Option<(String, u16, String)> {
    let rest = address(url.as_bytes())?.get(7..)?;
    let (host, path) = rest.find(['/', '?']).map_or((rest, ""), |at| rest.split_at(at));
    let (host, port) = host.rsplit_once(':').map_or(Some((host, 80)), |(host, port)| Some((host, port.parse().ok()?)))?;
    let path = path.split('#').next().unwrap_or("").replace(' ', "%20");
    let path = if path.starts_with('/') { path } else { alloc::format!("/{path}") };
    crate::is_host(host).then(|| (host.into(), port, path))
}
