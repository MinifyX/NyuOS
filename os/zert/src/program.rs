// SPDX-License-Identifier: GPL-2.0-or-later
//! Von wem ist ein Programm? Liest die Unterschrift in einer PE-Datei („Authenticode“) und prüft sie.
//!
//! Ist das Zertifikat inzwischen abgelaufen, zählt ein Zeitstempel (RFC 3161): Damit bestätigt ein Dritter, dass es beim Unterschreiben noch galt.
use crate::{chain, der::*, revoked::State, method, sha2, Certificate, Fault, Method, Roots, PROGRAMS, RSA};
use alloc::{string::String, vec::Vec};
use core::ops::Range;
use krypto::{hash::{Hash, Sha256, Sha384, Sha512}, rsa::Kind};

const SET: u8 = 0x31;
const SIGNED: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 7, 2];
const CONTENT_TYPE: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 9, 3];
const TIME_SIGNED: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 9, 5];
/// Eine Unterschrift unter der Unterschrift
const COUNTER: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 9, 6];
const DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 7, 1];
const DIGEST: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 9, 4];
/// „Das hier ist die Prüfsumme eines Programms“
const PROGRAM_SUM: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 2, 1, 4];
/// Die Prüfsumme gehört zu etwas anderem als einer PE-Datei, etwa einem Paket.
const PACKAGE: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 2, 1, 30];
/// „Das hier ist ein Zeitstempel“, und wo er an der Unterschrift hängt
const STAMP_INFO: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 9, 16, 1, 4];
const STAMP: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 3, 3, 1];
/// Eine zweite Unterschrift an der ersten: Für ganz alte Windows-Versionen unterschreiben manche außen noch mit SHA-1.
const NESTED: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 2, 4, 1];
/// Wofür das Zertifikat dessen gilt, der die Zeit bestätigt
pub(crate) const STAMPS: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 3, 8];
/// Mit diesem Zweck endet die Unterschrift mit dem Zertifikat, Zeitstempel hin oder her.
const LIFETIME: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 10, 3, 13];
const ORGANIZATION: &[u8] = &[0x55, 4, 10];

/// Mehr Platz braucht eine Unterschrift nicht, die von großen Programmen sind unter 100 KiB lang.
pub const LONGEST: usize = 1 << 20;

fn sum(kind: Kind, parts: &[&[u8]]) -> Option<Vec<u8>> {
    Some(match kind {
        Kind::Sha256 => <Sha256 as Hash>::of(parts).to_vec(),
        Kind::Sha384 => Sha384::of(parts).to_vec(),
        Kind::Sha512 => Sha512::of(parts).to_vec(),
        Kind::Sha1 | Kind::Md5Sha1 => return None,
    })
}
/// Wo in der Datei steht, was unterschrieben ist, und wo die Unterschrift. So muss niemand die ganze Datei auf einmal im Speicher haben.
///
/// Ausgenommen sind nur die Prüfsumme im Kopf, der Verweis auf die Unterschrift und sie selbst, und sie muss ganz am Ende stehen: Dahinter
/// ließe sich sonst etwas anhängen.
pub struct Layout {
    pub parts: [Range<usize>; 3],
    pub signature: Range<usize>,
}
impl Layout {
    /// `head` ist der Anfang der Datei, `size` ihre ganze Länge. `None`: Es gibt keine Unterschrift, mit der sich etwas anfangen lässt.
    pub fn read(head: &[u8], size: usize) -> Option<Self> {
        let number = |at: usize| Some(u32::from_le_bytes(*head.get(at..)?.first_chunk()?) as usize);
        let start = number(0x3c)?;
        if !head.starts_with(b"MZ") || head.get(start..start.checked_add(4)?)? != b"PE\0\0" {
            return None;
        }
        let optional = start + 24;
        let entries = optional + match number(optional)? & 0xffff {
            0x10b => 96,
            0x20b => 112,
            _ => return None,
        };
        let (checksum, entry) = (optional + 64, entries + 4 * 8);
        if number(entries - 4)? <= 4 || entry + 8 > optional + (number(start + 20)? & 0xffff) {
            return None;
        }
        let (at, length) = (number(entry)?, number(entry + 4)?);
        if at < entry + 8 || at % 8 != 0 || at.checked_add(length)? != size || !(8..=LONGEST).contains(&length) {
            return None;
        }
        Some(Layout { parts: [0..checksum, checksum + 4..entry, entry + 8..at], signature: at..size })
    }
}
/// Die Firma in einem Namen aus einem Zertifikat, etwa `Certificate::subject`
pub fn organization(name: &[u8]) -> Option<String> {
    let (mut parts, mut found) = (Der(name), None);
    while !parts.is_empty() {
        let mut set = parts.inside(SET)?;
        while !set.is_empty() {
            let mut one = set.inside(SEQUENCE)?;
            if one.take(OID)? == ORGANIZATION {
                let (tag, text, _) = one.any()?;
                // UTF8String oder PrintableString. Zwei Namen wären nicht eindeutig.
                if !matches!(tag, 12 | 19) || found.is_some() {
                    return None;
                }
                found = Some(core::str::from_utf8(text).ok()?.into());
            }
        }
    }
    found
}
impl Certificate<'_> {
    /// Wie sich der Inhaber nennt, nur zum Anzeigen: sein allgemeiner Name, sonst die Firma
    pub fn label(&self) -> Option<String> {
        let (mut parts, mut found) = (Der(self.subject()), None);
        // Je nach Zertifikat steht der Name noch in einer Hülle.
        if let Some(inner) = Der(self.subject()).inside(SEQUENCE).filter(|inner| !inner.is_empty()) {
            parts = inner;
        }
        while !parts.is_empty() {
            let mut one = parts.inside(SET)?.inside(SEQUENCE)?;
            let kind = one.take(OID)?;
            let (tag, text, _) = one.any()?;
            if let (12 | 19, true, Ok(text)) = (tag, kind == ORGANIZATION || kind == [0x55, 4, 3], core::str::from_utf8(text)) {
                found = Some(String::from(text));
                if kind == [0x55, 4, 3] {
                    break;
                }
            }
        }
        found
    }
}
/// Die Firma, die dieses Programm unterschrieben hat, so wie der Aussteller des Zertifikats sie bestätigt.
/// `now`: Sekunden seit 1970. `revoked` weiß, ob auf einem Weg etwas zurückgezogen ist.
pub fn signer(file: &[u8], roots: &Roots, now: u64, revoked: &mut dyn FnMut(&[Vec<u8>]) -> State) -> Result<String, Fault> {
    let layout = Layout::read(file, file.len()).ok_or(Fault::Broken)?;
    signer_of(&file[layout.signature], &mut |kind| sum(kind, &layout.parts.clone().map(|part| &file[part])), roots, now, revoked)
}
/// Dasselbe für eine Datei, die niemand ganz im Speicher hat: `digest` rechnet die Prüfsumme über `Layout::parts` aus.
pub fn signer_of(signature: &[u8], digest: &mut dyn FnMut(Kind) -> Option<Vec<u8>>, roots: &Roots, now: u64, revoked: &mut dyn FnMut(&[Vec<u8>]) -> State) -> Result<String, Fault> {
    let found = examine(signature, digest, roots, now)?;
    match found.fault {
        Some(fault) => Err(fault),
        None if found.is_revoked(revoked(&found.path)) => Err(Fault::Revoked),
        None => organization(Certificate::read(&found.path[0])?.subject).ok_or(Fault::Name),
    }
}
/// Eine Unterschrift, die zur Datei passt
pub struct Examined {
    /// Das eigene Zertifikat und der Weg nach oben
    pub path: Vec<Vec<u8>>,
    pub is_trusted: bool,
    /// Für diesen Zeitpunkt gilt das Urteil. Mit einem Zeitstempel zählt der, wenn das Zertifikat inzwischen abgelaufen ist.
    pub time: u64,
    /// Was gegen den Unterzeichner spricht
    pub fault: Option<Fault>,
    /// Wann es unterschrieben wurde, und der Weg vom Zertifikat dessen, der das bestätigt, nach oben
    pub stamp: Option<(u64, Vec<Vec<u8>>)>,
}
impl Examined {
    /// Zählt es, dass das Zertifikat zurückgezogen wurde? Was nachweislich vorher unterschrieben wurde, gilt weiter.
    pub fn is_revoked(&self, state: State) -> bool {
        matches!(state, State::Revoked(since) if self.stamp.as_ref().is_none_or(|stamp| stamp.0 >= since))
    }
}
/// Der Fehler dagegen heißt, dass die Unterschrift nicht zur Datei gehört oder nicht lesbar ist.
pub fn examine(signature: &[u8], digest: &mut dyn FnMut(Kind) -> Option<Vec<u8>>, roots: &Roots, now: u64) -> Result<Examined, Fault> {
    judge(program(signature, digest).ok_or(Fault::Broken)?, roots, now)
}
/// Dasselbe für ein MSIX-Paket. Dort steht statt einer Prüfsumme eine kleine Tabelle mit mehreren, `check` vergleicht sie.
/// `signature` ist `AppxSignature.p7x` ohne die vier Bytes am Anfang.
pub fn examine_package(signature: &[u8], check: &mut dyn FnMut(Kind, &[u8]) -> bool, roots: &Roots, now: u64) -> Result<Examined, Fault> {
    judge(package(signature, check).ok_or(Fault::Broken)?, roots, now)
}
fn judge(signed: Signed, roots: &Roots, now: u64) -> Result<Examined, Fault> {
    let own = Certificate::read(&signed.certificates[signed.own])?;
    let trace = |now| chain::trace(own, &signed.certificates, roots, Some(PROGRAMS), now);
    let first = trace(now);
    // Hier muss ausdrücklich dastehen, dass es für Programme gilt.
    let fault = if own.purposes.is_none() { Some(Fault::Purpose) } else { first.faults.first().copied() };
    let stamp = signed.stamp(roots).filter(|stamp| stamp.0 <= now);
    if let (Some(purposes), Some(_), Some(&(then, _))) = (own.purposes, fault, stamp.as_ref()) {
        let mut list = Der(purposes);
        if !core::iter::from_fn(|| list.take(OID)).any(|oid| oid == LIFETIME) {
            let old = trace(then);
            if old.faults.is_empty() {
                return Ok(Examined { path: old.path, is_trusted: true, time: then, fault: None, stamp });
            }
        }
    }
    Ok(Examined { path: first.path, is_trusted: first.is_trusted, time: now, fault, stamp })
}
/// Prüft alles bis auf die Kette.
fn program<'a>(table: &'a [u8], digest: &mut dyn FnMut(Kind) -> Option<Vec<u8>>) -> Option<Signed<'a>> {
    // Fassung 2 und Art PKCS #7
    let (length, kind) = (u32::from_le_bytes(*table.first_chunk()?) as usize, table.get(4..8)?);
    if kind != [0, 2, 2, 0] {
        return None;
    }
    // Dahinter ist bis zur nächsten Achtergrenze aufgefüllt.
    let bytes = table.get(8..length)?;
    let signed = Signed::read(bytes, PROGRAM_SUM, SEQUENCE).or_else(|| Signed::read(nested(bytes)?, PROGRAM_SUM, SEQUENCE))?;
    // Die Datei passt zur Prüfsumme.
    let (_, kind, sum) = imprint(signed.content)?;
    (sum == digest(kind)?).then_some(signed)
}
fn package<'a>(bytes: &'a [u8], check: &mut dyn FnMut(Kind, &[u8]) -> bool) -> Option<Signed<'a>> {
    let signed = Signed::read(bytes, PROGRAM_SUM, SEQUENCE)?;
    let (found, kind, sum) = imprint(signed.content)?;
    (found == PACKAGE && check(kind, sum)).then_some(signed)
}
/// Wovon die Prüfsumme ist, ihr Verfahren und sie selbst
fn imprint(content: &[u8]) -> Option<(&[u8], Kind, &[u8])> {
    let mut inner = Der(content);
    let art = inner.inside(SEQUENCE)?.take(OID)?;
    let mut parts = inner.inside(SEQUENCE)?;
    let kind = sha2(parts.inside(SEQUENCE)?.take(OID)?)?;
    let sum = parts.take(BYTES)?;
    inner.is_empty().then_some((art, kind, sum))
}

/// Die Unterschrift, die an dieser hängt. Geprüft ist damit noch nichts.
fn nested(bytes: &[u8]) -> Option<&[u8]> {
    let mut all = Der(bytes).inside(SEQUENCE)?;
    all.take(OID)?;
    let mut all = all.inside(0xa0)?.inside(SEQUENCE)?;
    let mut one = core::iter::from_fn(|| all.any()).filter(|part| part.0 == SET).last().map(|part| Der(part.1))?.inside(SEQUENCE)?;
    let extra = core::iter::from_fn(|| one.any()).find(|part| part.0 == 0xa1)?.1;
    attached(extra, NESTED)
}
/// Was unter diesem Namen an einer Unterschrift hängt
fn attached<'a>(extra: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    let mut list = Der(extra);
    loop {
        let mut one = list.inside(SEQUENCE)?;
        if one.take(OID)? == name {
            return Some(one.inside(SET)?.any()?.2);
        }
    }
}

/// Etwas Unterschriebenes nach PKCS #7
struct Signed<'a> {
    certificates: Vec<Vec<u8>>,
    /// Welches davon unterschrieben hat
    own: usize,
    content: &'a [u8],
    signature: &'a [u8],
    /// Was nachträglich dazukam, etwa der Zeitstempel. Es ist nicht mit unterschrieben.
    extra: &'a [u8],
}
impl<'a> Signed<'a> {
    /// Prüft, ob die Unterschrift zum Inhalt gehört. `kind` ist die Art des Inhalts, `tag` seine Kennung.
    fn read(bytes: &'a [u8], kind: &[u8], tag: u8) -> Option<Self> {
        let mut outer = Der(bytes).inside(SEQUENCE)?;
        if outer.take(OID)? != SIGNED {
            return None;
        }
        let mut all = outer.inside(0xa0)?.inside(SEQUENCE)?;
        all.take(INTEGER)?;
        all.take(SET)?;
        let mut content = all.inside(SEQUENCE)?;
        if content.take(OID)? != kind {
            return None;
        }
        let content = content.inside(0xa0)?.take(tag)?;
        let mut list = all.inside(0xa0)?;
        let mut certificates = Vec::new();
        while !list.is_empty() {
            certificates.push(list.any()?.2.to_vec());
        }
        all.maybe(0xa1)?;
        let mut signers = all.inside(SET)?;
        let mut one = signers.inside(SEQUENCE)?;
        if !signers.is_empty() || !all.is_empty() {
            return None;
        }

        let Signer { own, signature, extra, .. } = signer_info(&mut one, kind, content, &certificates)?;
        Some(Signed { certificates, own, content, signature, extra })
    }
    /// Wann diese Unterschrift spätestens da war, bestätigt von jemandem, dem das System dafür vertraut
    fn stamp(&self, roots: &Roots) -> Option<(u64, Vec<Vec<u8>>)> {
        let Some(stamp) = attached(self.extra, STAMP) else { return self.old_stamp(roots) };
        let stamp = Signed::read(stamp, STAMP_INFO, BYTES)?;
        let mut info = Der(stamp.content).inside(SEQUENCE)?;
        info.take(INTEGER)?;
        info.take(OID)?;
        let mut imprint = info.inside(SEQUENCE)?;
        let kind = sha2(imprint.inside(SEQUENCE)?.take(OID)?)?;
        if imprint.take(BYTES)? != sum(kind, &[self.signature])? {
            return None;
        }
        info.take(INTEGER)?;
        // Anders als in Zertifikaten sind hier Bruchteile von Sekunden erlaubt.
        let whole = info.take(TIME)?.get(..14)?;
        let then = Der(&[&[TIME, 15], whole, b"Z"].concat()).time()?;
        confirm(&stamp.certificates, stamp.own, roots, then)
    }
    /// Die ältere Art: Jemand unterschreibt die Unterschrift noch einmal (PKCS #9), sein Zertifikat liegt bei den anderen. Die Zeit ist mit unterschrieben.
    fn old_stamp(&self, roots: &Roots) -> Option<(u64, Vec<Vec<u8>>)> {
        let mut one = Der(attached(self.extra, COUNTER)?).inside(SEQUENCE)?;
        let signer = signer_info(&mut one, DATA, self.signature, &self.certificates)?;
        confirm(&self.certificates, signer.own, roots, signer.time?)
    }
}
/// Durfte dieser hier die Zeit bestätigen?
fn confirm(certificates: &[Vec<u8>], own: usize, roots: &Roots, then: u64) -> Option<(u64, Vec<Vec<u8>>)> {
    let own = Certificate::read(&certificates[own]).ok()?;
    let found = chain::trace_stamp(own, certificates, roots, then);
    (own.purposes.is_some() && found.faults.is_empty()).then_some((then, found.path))
}
struct Signer<'a> {
    own: usize,
    signature: &'a [u8],
    extra: &'a [u8],
    /// Wann er unterschrieben haben will
    time: Option<u64>,
}
/// Liest einen Unterzeichner und prüft, ob er `content` von der Art `kind` unterschrieben hat.
fn signer_info<'a>(one: &mut Der<'a>, kind: &[u8], content: &[u8], certificates: &[Vec<u8>]) -> Option<Signer<'a>> {
    // Der Inhalt passt zu dem, was unterschrieben ist …
    one.take(INTEGER)?;
    let mut who = one.inside(SEQUENCE)?;
    let (issuer, serial) = (who.take(SEQUENCE)?, who.take(INTEGER)?);
    let hash = sha2(one.inside(SEQUENCE)?.take(OID)?)?;
    let (0xa0, attributes, raw) = one.any()? else { return None };
    let (mut list, mut types, mut sums, mut time) = (Der(attributes), 0, 0, None);
    while !list.is_empty() {
        let mut attribute = list.inside(SEQUENCE)?;
        let (oid, mut values) = (attribute.take(OID)?, attribute.inside(SET)?);
        if oid == CONTENT_TYPE {
            types += if values.take(OID)? == kind && values.is_empty() { 1 } else { 2 };
        } else if oid == DIGEST {
            sums += if values.take(BYTES)? == sum(hash, &[content])? && values.is_empty() { 1 } else { 2 };
        } else if oid == TIME_SIGNED {
            time = Some(values.time()?);
        }
    }
    // Wer eine Unterschrift unterschreibt, muss deren Art nicht nennen.
    if sums != 1 || types != 1 && (types, kind) != (0, DATA) {
        return None;
    }
    // … und das zur Unterschrift. Unterschrieben ist es mit der Kennung einer gewöhnlichen Menge.
    let mut message = raw.to_vec();
    message[0] = SET;
    let algorithm = one.inside(SEQUENCE)?;
    let method = match { algorithm }.take(OID)? {
        RSA => Method::Rsa(hash),
        _ => method(algorithm)?,
    };
    let signature = one.take(BYTES)?;
    let own = certificates.iter().position(|raw| Certificate::read(raw).is_ok_and(|one| one.issuer == issuer && one.serial == serial))?;
    let is_right = Certificate::read(&certificates[own]).ok()?.key()?.verify(method, &message, signature);
    is_right.then_some(Signer { own, signature, extra: one.maybe(0xa1)?.unwrap_or_default(), time })
}
/// Hat der Besitzer dieses Zertifikats `content` unterschrieben? `one` ist die ganze Angabe zum Unterzeichner, `kind` die Art des Inhalts.
pub fn has_signed(one: &[u8], kind: &[u8], content: &[u8], certificate: &[u8]) -> bool {
    Der(one).inside(SEQUENCE).is_some_and(|mut one| signer_info(&mut one, kind, content, &[certificate.to_vec()]).is_some())
}
