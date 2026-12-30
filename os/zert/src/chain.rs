// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Weg vom Zertifikat eines Servers zu einem Stammzertifikat (RFC 5280, 6.1)
use crate::{lists, name::{self, Host}, Certificate, Fault, Key, Method, SERVERS, STAMPS};
use alloc::vec::Vec;

/// Mehr Aussteller hintereinander gibt es nirgends.
const DEEPEST: usize = 8;
/// Eine böse Kette könnte sonst endlos rechnen lassen.
const MOST_SIGNATURES: usize = 64;
const MOST_CERTIFICATES: usize = 32;
/// Unterschrieben hat der Schlüssel dieses Zertifikats andere Zertifikate (`keyCertSign`).
const SIGNS_CERTIFICATES: u8 = 4;

/// Stammzertifikate, denen das System vertraut: hintereinander, vor jedem die Länge in vier Bytes, das niedrigste zuerst
pub struct Roots {
    all: Vec<u8>,
    /// Gelten nur für diesen Namen und alles darunter
    limited: Option<(Vec<u8>, &'static str)>,
    /// Bürgen nur für Programme und Zeitstempel, jeder mit eigenen Regeln, siehe `lists`
    programs: Vec<u8>,
    /// Was darin steht, gilt nirgends.
    blocked: Vec<u8>,
    /// Gelten nur für den, der die Zeit einer Unterschrift bestätigt
    stamps: Vec<u8>,
}
impl Roots {
    pub fn new(bytes: Vec<u8>) -> Self {
        Roots { all: bytes, limited: None, programs: Vec::new(), blocked: Vec::new(), stamps: Vec::new() }
    }
    /// Die Aussteller für Unterschriften von Programmen. Verbindungen prüft man damit nie.
    pub fn for_programs(list: Vec<u8>) -> Self {
        Roots { programs: list, ..Roots::new(Vec::new()) }
    }
    /// Die Sperrliste gehört zu jeder Prüfung. Lässt sie sich nicht ganz lesen, gilt kein Zertifikat, sonst ginge dann Gesperrtes durch.
    pub fn with_blocked(mut self, list: Vec<u8>) -> Self {
        if !lists::is_whole(&list) {
            return Roots::new(Vec::new());
        }
        self.blocked = list;
        self
    }
    /// Stammzertifikate, die nur für Zeitstempel gelten. Ein Programm oder eine Verbindung bestätigen sie nie.
    pub fn with_stamps(mut self, more: Vec<u8>) -> Self {
        self.stamps = more;
        self
    }
    /// Stammzertifikate, die bei Verbindungen nur für `area` und alles darunter gelten
    pub fn with_limited(mut self, more: Vec<u8>, area: &'static str) -> Self {
        self.limited = Some((more, area));
        self
    }
    /// Alle, die für diesen Rechner gelten
    fn for_host(&self, host: Option<&Host>) -> impl Iterator<Item = Listed<'_>> {
        let limited = self.limited.as_ref().filter(|(_, area)| host.is_some_and(|host| host.is_below(area)));
        self.listed().chain(limited.into_iter().flat_map(|(more, _)| split(more)))
    }
    /// Steht es selbst in der Liste, auch wenn es nur für manche Rechner gilt?
    pub fn has(&self, raw: &[u8]) -> bool {
        self.listed().chain(self.limited.iter().flat_map(|(more, _)| split(more))).any(|one| one.1 == raw) && Certificate::read(raw).is_ok()
    }
    pub fn iter(&self) -> impl Iterator<Item = Certificate<'_>> {
        self.listed().filter_map(read)
    }
    /// Alle so, wie sie in der Liste stehen
    pub fn raw(&self) -> impl Iterator<Item = &[u8]> {
        self.listed().map(|one| one.1)
    }
    fn listed(&self) -> impl Iterator<Item = Listed<'_>> {
        split(&self.all).chain(lists::entries(&self.programs).map(|(rule, raw)| (Some(rule), raw)))
    }
}
/// Ein noch nicht gelesenes Stammzertifikat und seine Regel
type Listed<'a> = (Option<lists::Rule>, &'a [u8]);
fn read((rule, raw): Listed) -> Option<Certificate> {
    Some(Certificate { rule, ..Certificate::read(raw).ok()? })
}
/// Die, bei denen ein Weg aus diesen Zertifikaten enden kann. Alle anderen ganz zu lesen dauerte länger als der Rest der Prüfung.
fn fitting<'a>(roots: impl Iterator<Item = Listed<'a>>, own: &Certificate, given: &[Certificate]) -> Vec<Certificate<'a>> {
    roots.filter(|one| one.1 == own.raw || Certificate::subject_of(one.1).is_some_and(|name| name == own.issuer || given.iter().any(|given| given.issuer == name))).filter_map(read).collect()
}
fn split(mut rest: &[u8]) -> impl Iterator<Item = Listed<'_>> {
    core::iter::from_fn(move || {
        let (length, after) = rest.split_first_chunk()?;
        let (one, after) = after.split_at_checked(u32::from_le_bytes(*length) as usize)?;
        rest = after;
        Some((None, one))
    })
}

struct Search<'a> {
    blocked: &'a [u8],
    given: Vec<Certificate<'a>>,
    roots: Vec<Certificate<'a>>,
    now: u64,
    /// Wofür die Kette gut sein muss, `None` für nichts Bestimmtes
    purpose: Option<&'a [u8]>,
    /// Das vertraute Stammzertifikat am Ende und, solange es keins gibt, der längste Weg nach oben
    root: Option<Certificate<'a>>,
    longest: Vec<Certificate<'a>>,
    signatures: usize,
    /// Was dem Ziel am nächsten kam. Das sagt mehr als „unbekannt“.
    fault: Fault,
}
impl<'a> Search<'a> {
    /// Unterschrieben mit dem Schlüssel von `issuer`? Nur mit Verfahren, die noch halten.
    fn is_signed(&mut self, certificate: &Certificate, key: Key) -> bool {
        self.signatures += 1;
        let Some(method) = certificate.method else { return false };
        !matches!(method, Method::Rsa(krypto::rsa::Kind::Sha1 | krypto::rsa::Kind::Md5Sha1)) && key.verify(method, certificate.body, certificate.signature)
    }
    fn time(&self, certificate: &Certificate) -> Result<(), Fault> {
        if self.now < certificate.from {
            Err(Fault::Early)
        } else if self.now > certificate.until {
            Err(Fault::Expired)
        } else {
            Ok(())
        }
    }
    /// Darf dieser Aussteller alles ausgestellt haben, was darunter hängt?
    fn may(&self, issuer: &Certificate, path: &[Certificate<'a>], is_root: bool) -> Result<(), Fault> {
        if is_root && issuer.rule.is_some_and(|rule| !rule.allows(self.purpose, self.now, path[0].from)) {
            return Err(Fault::Unknown);
        }
        if lists::is_blocked(self.blocked, issuer) {
            return Err(Fault::Blocked);
        }
        // Alte Stammzertifikate sagen selbst nicht, dass sie Aussteller sind. Dass wir ihnen vertrauen, genügt.
        if !is_root && !issuer.authority || issuer.usage.is_some_and(|usage| usage & SIGNS_CERTIFICATES == 0) {
            return Err(Fault::Forbidden);
        }
        // Wer sich selbst einen neuen Schlüssel ausstellt, zählt nicht als weitere Stufe.
        let below = path[1..].iter().filter(|one| one.subject != one.issuer).count();
        if issuer.depth.is_some_and(|depth| below > depth) {
            return Err(Fault::Forbidden);
        }
        if !is_root && self.purpose.is_some_and(|purpose| !issuer.is_for(purpose)) {
            return Err(Fault::Purpose);
        }
        if let Some(limits) = issuer.limits {
            for one in path {
                match name::is_allowed(one, limits) {
                    Some(true) => {}
                    Some(false) => return Err(Fault::Forbidden),
                    None => return Err(Fault::Broken),
                }
            }
        }
        self.time(issuer)
    }
    fn climb(&mut self, path: &mut Vec<Certificate<'a>>) -> bool {
        let last = path[path.len() - 1];
        if path.len() > self.longest.len() {
            self.longest.clone_from(path);
        }
        if path.len() > DEEPEST {
            return false;
        }
        for (list, is_root) in [(self.roots.clone(), true), (self.given.clone(), false)] {
            for issuer in list {
                if issuer.subject != last.issuer || !is_root && path.iter().any(|one| one.raw == issuer.raw) {
                    continue;
                }
                if self.signatures >= MOST_SIGNATURES {
                    return false;
                }
                let Some(key) = issuer.key() else { continue };
                if !self.is_signed(&last, key) {
                    continue;
                }
                if let Err(fault) = self.may(&issuer, path, is_root) {
                    self.fault = fault;
                    continue;
                }
                if is_root {
                    self.root = Some(issuer);
                    return true;
                }
                path.push(issuer);
                if self.climb(path) {
                    return true;
                }
                path.pop();
            }
        }
        false
    }
}

/// Ein Weg nach oben
pub struct Trace {
    /// Vom eigenen Zertifikat an, zuletzt das vertraute Stammzertifikat, wenn es eins gibt
    pub path: Vec<Vec<u8>>,
    pub is_trusted: bool,
    pub faults: Vec<Fault>,
}
/// Was am Weg von `own` zu einem Stammzertifikat nicht stimmt, und der Weg selbst. Ohne `purpose` ist jeder Zweck recht.
pub fn trace(own: Certificate, given: &[Vec<u8>], roots: &Roots, purpose: Option<&[u8]>, now: u64) -> Trace {
    trace_to(own, given, roots.listed(), &roots.blocked, purpose, now)
}
/// Der Weg von jemandem, der die Zeit einer Unterschrift bestätigt
pub(crate) fn trace_stamp(own: Certificate, given: &[Vec<u8>], roots: &Roots, then: u64) -> Trace {
    trace_to(own, given, roots.listed().chain(split(&roots.stamps)), &roots.blocked, Some(STAMPS), then)
}
fn trace_to<'a>(own: Certificate, given: &[Vec<u8>], roots: impl Iterator<Item = Listed<'a>>, blocked: &[u8], purpose: Option<&[u8]>, now: u64) -> Trace {
    let given: Vec<_> = given.iter().take(MOST_CERTIFICATES).filter_map(|raw| Certificate::read(raw).ok()).collect();
    let roots = fitting(roots, &own, &given);
    let mut search = Search { blocked, given, roots, now, purpose, root: None, longest: Vec::new(), signatures: 0, fault: Fault::Unknown };
    let (mut faults, mut path) = (Vec::new(), alloc::vec![own]);
    // Steht das eigene selbst in der Liste, ist der Weg schon zu Ende.
    let is_root = search.roots.iter().any(|root| root.raw == own.raw && root.rule.is_none_or(|rule| rule.allows(purpose, now, own.from)));
    let is_trusted = is_root || search.climb(&mut path);
    if !is_trusted {
        path = core::mem::take(&mut search.longest);
        faults.push(search.fault);
        // Woran es auch lag: Der Aussteller ist damit nicht bestätigt. Wer nur über das Datum hinwegsieht, soll das nicht übersehen.
        if search.fault != Fault::Unknown {
            faults.push(Fault::Unknown);
        }
    }
    faults.extend(search.time(&own).err());
    if purpose.is_some_and(|purpose| !own.is_for(purpose)) {
        faults.push(Fault::Purpose);
    }
    if lists::is_blocked(blocked, &own) {
        faults.insert(0, Fault::Blocked);
    }
    Trace { path: path.iter().chain(&search.root).map(|one| one.raw.to_vec()).collect(), is_trusted, faults }
}
/// Für jemanden, der auch bei einer schlechten Kette wissen will, wie sie aussieht: Der Weg geht so weit wie möglich nach oben, auch über Aussteller, die nicht
/// durften, und alles zählt, was daran nicht stimmt. Ob sie gilt, entscheidet weiter `trace`.
pub fn describe(own: Certificate, given: &[Vec<u8>], roots: &Roots, purpose: Option<&[u8]>, now: u64) -> Trace {
    let good = trace(own, given, roots, purpose, now);
    if good.is_trusted {
        return good;
    }
    let given: Vec<_> = given.iter().take(MOST_CERTIFICATES).filter_map(|raw| Certificate::read(raw).ok()).collect();
    let mut search = Search { blocked: &roots.blocked, roots: fitting(roots.listed(), &own, &given), given, now, purpose, root: None, longest: Vec::new(), signatures: 0, fault: Fault::Unknown };
    let (mut path, mut faults) = (alloc::vec![own], Vec::new());
    let mut ends_well = false;
    while path.len() <= DEEPEST && search.signatures < MOST_SIGNATURES && !ends_well {
        let last = path[path.len() - 1];
        let all: Vec<_> = search.roots.iter().map(|one| (*one, true)).chain(search.given.iter().map(|one| (*one, false))).collect();
        let next = all.into_iter().find(|(one, _)| one.subject == last.issuer && path.iter().all(|old| old.raw != one.raw) && one.key().is_some_and(|key| search.is_signed(&last, key)));
        let Some((issuer, is_root)) = next else { break };
        faults.extend(search.may(&issuer, &path, is_root).err());
        path.push(issuer);
        ends_well = is_root;
    }
    if !ends_well {
        faults.push(Fault::Unknown);
    }
    faults.extend(search.time(&own).err());
    if purpose.is_some_and(|purpose| !own.is_for(purpose)) {
        faults.push(Fault::Purpose);
    }
    if lists::is_blocked(&roots.blocked, &own) {
        faults.insert(0, Fault::Blocked);
    }
    if faults.is_empty() {
        return good;
    }
    Trace { path: path.iter().map(|one| one.raw.to_vec()).collect(), is_trusted: false, faults }
}
/// Der Weg vom Zertifikat eines Servers zu dem Stammzertifikat, dem wir dafür vertrauen. `None`, wenn es keinen gibt.
pub fn path_to(given: &[Vec<u8>], roots: &Roots, host: &str, now: u64) -> Option<Vec<Vec<u8>>> {
    let own = Certificate::read(given.first()?).ok()?;
    let found = trace_to(own, &given[1..], roots.for_host(Host::read(host).as_ref()), &roots.blocked, Some(SERVERS), now);
    found.is_trusted.then_some(found.path)
}
/// Gilt das erste Zertifikat für `host`? Die übrigen helfen nur beim Weg nach oben, ihre Reihenfolge ist egal.
/// `now`: Sekunden seit 1970
pub fn check(given: &[Vec<u8>], roots: &Roots, host: &str, now: u64) -> Result<(), Fault> {
    judge(given, roots, host, now)?.first().map_or(Ok(()), |&fault| Err(fault))
}
/// Alles, was an dem Zertifikat nicht stimmt. Der Fehler dagegen heißt, dass sich damit gar nichts anfangen lässt.
pub fn judge(given: &[Vec<u8>], roots: &Roots, host: &str, now: u64) -> Result<Vec<Fault>, Fault> {
    let own = Certificate::read(given.first().ok_or(Fault::Broken)?)?;
    // Zu dem, was kein Name ist, passt kein Zertifikat.
    let host = Host::read(host);
    // Den Schlüssel braucht gleich der Handschlag.
    own.key().ok_or(Fault::Broken)?;
    let mut faults = trace_to(own, &given[1..], roots.for_host(host.as_ref()), &roots.blocked, Some(SERVERS), now).faults;
    faults.extend(host.map_or(Err(Fault::Name), |host| name::check(&own, &host)).err());
    Ok(faults)
}
