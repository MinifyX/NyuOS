// SPDX-License-Identifier: GPL-2.0-or-later
//! TLS, die Seite des Clients: 1.3 (RFC 8446) und 1.2 (RFC 5246), auf Wunsch auch 1.1 und 1.0. Kennt kein Netz: Bytes vom Server gehen in
//! [`Client::feed`] hinein, was hinaus soll, steht in [`Client::outgoing`].
//!
//! Angeboten wird, was auch Windows 11 ab Werk anbietet. Wie dort sind 1.0 und 1.1 aus, solange sie niemand einschaltet. SSL, RC4, DES
//! und alles ohne Verschlüsselung gibt es nicht. Neu aushandeln, Wiederaufnahme und Ausweise des Clients fehlen.
#![cfg_attr(not(test), no_std)]
extern crate alloc;
mod cbc;
mod keys;
mod record;
mod suite;
#[cfg(test)]
mod fake;
#[cfg(test)]
mod tests;
mod wire;

use alloc::{string::String, sync::Arc, vec::Vec};
use core::ops::RangeInclusive;
use krypto::{dh, p256, p384, rsa, same, x25519, Secret};
use record::Guard;
use suite::{scheme, SCHEMES, SUITES};
pub use suite::{Cipher, Exchange, Suite, Sum};
use wire::{extensions, list, short, Reader};
pub use record::MOST;
pub use zert::Roots;
use zert::{Certificate, Key};

pub const V10: u16 = 0x0301;
pub const V11: u16 = 0x0302;
pub const V12: u16 = 0x0303;
pub const V13: u16 = 0x0304;
/// So steht es ab Werk.
pub const USUAL: RangeInclusive<u16> = V12..=V13;

/// Arten von Paketen
const CHANGE: u8 = 20;
const ALERT: u8 = 21;
pub(crate) const HANDSHAKE: u8 = 22;
const DATA: u8 = 23;

/// Nachrichten im Handschlag
const CLIENT_HELLO: u8 = 1;
const SERVER_HELLO: u8 = 2;
const TICKET: u8 = 4;
const EXTENSIONS: u8 = 8;
const CERTIFICATE: u8 = 11;
const SERVER_KEY: u8 = 12;
const REQUEST: u8 = 13;
const SERVER_DONE: u8 = 14;
const VERIFY: u8 = 15;
const CLIENT_KEY: u8 = 16;
const FINISHED: u8 = 20;
const KEY_UPDATE: u8 = 24;
const HASH_OF_FIRST: u8 = 254;

const NAME: u16 = 0;
const GROUPS: u16 = 10;
const POINTS: u16 = 11;
const SIGNATURES: u16 = 13;
const PROTOCOLS: u16 = 16;
const EXTENDED_MASTER: u16 = 23;
const VERSIONS: u16 = 43;
const COOKIE: u16 = 44;
const SHARE: u16 = 51;
const RENEGOTIATION: u16 = 0xff01;

const X25519: u16 = 29;
const P256: u16 = 23;
const P384: u16 = 24;

/// Mehr schickt kein ehrlicher Server als eine Nachricht.
const LONGEST: usize = 1 << 18;
/// Danach gibt es neue Schlüssel, weit vor der Grenze von AES-GCM (RFC 8446, 5.5).
const KEY_LASTS: u64 = 1 << 23;
/// „Bitte noch einmal“: ein Server-Hello mit dieser festen Zufallszahl
const RETRY: [u8; 32] = [0xcf, 0x21, 0xad, 0x74, 0xe5, 0x9a, 0x61, 0x11, 0xbe, 0x1d, 0x8c, 0x02, 0x1e, 0x65, 0xb8, 0x91, 0xc2, 0xa2, 0x11, 0x16, 0x7a, 0xbb,
    0x8c, 0x5e, 0x07, 0x9e, 0x09, 0xe2, 0xc8, 0xa8, 0x33, 0x9c];

/// Warum die Verbindung nicht zustande kam oder abbrach
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Der Server hält sich nicht an das Protokoll.
    Protocol,
    /// Ein Paket wurde unterwegs verändert.
    Damaged,
    /// Der Server kann nur eine Fassung, die hier ausgeschaltet ist.
    Version,
    /// Keine gemeinsamen Verfahren
    Nothing,
    /// Die Unterschrift des Servers stimmt nicht.
    Signature,
    Certificate(zert::Fault),
    /// Der Server hat abgebrochen, mit dieser Kennzahl.
    Alert(u8),
    /// Die Leitung riss ab, ohne dass der Server sich verabschiedet hat. Vielleicht fehlt etwas.
    Cut,
    /// Noch nicht oder nicht mehr offen
    Closed,
}
impl core::fmt::Display for Fault {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Fault::Protocol => "Der Server antwortet nicht so, wie TLS es verlangt.",
            Fault::Damaged => "Die Daten vom Server sind unterwegs verändert worden.",
            Fault::Version => "Der Server kann nur eine veraltete Verschlüsselung (vor TLS 1.2). Sie ist ausgeschaltet.",
            Fault::Nothing | Fault::Alert(40 | 71) => "Der Server und NyuOS haben kein gemeinsames Verfahren zur Verschlüsselung.",
            Fault::Signature => "Der Server konnte nicht beweisen, dass das Zertifikat ihm gehört.",
            Fault::Certificate(fault) => return fault.fmt(f),
            Fault::Alert(70) => "Der Server kann keine Fassung von TLS, die hier eingeschaltet ist.",
            Fault::Alert(112) => "Der Server kennt diesen Namen nicht.",
            Fault::Alert(116) => "Der Server verlangt ein eigenes Zertifikat zur Anmeldung. Das geht noch nicht.",
            Fault::Alert(code) => return write!(f, "Der Server hat die Verbindung abgelehnt (TLS-Meldung {code})."),
            Fault::Cut => "Die Verbindung ist abgerissen, bevor alles da war.",
            Fault::Closed => "Die Verbindung ist nicht offen.",
        })
    }
}
impl From<zert::Fault> for Fault {
    fn from(fault: zert::Fault) -> Self {
        Fault::Certificate(fault)
    }
}
impl Fault {
    /// Was der Server davon erfährt
    fn alert(self) -> Option<u8> {
        Some(match self {
            Fault::Protocol => 47,
            Fault::Damaged => 20,
            Fault::Version => 70,
            Fault::Nothing => 40,
            Fault::Signature => 51,
            Fault::Certificate(zert::Fault::Unknown) => 48,
            Fault::Certificate(zert::Fault::Expired | zert::Fault::Early) => 45,
            Fault::Certificate(_) => 42,
            Fault::Alert(_) | Fault::Cut | Fault::Closed => return None,
        })
    }
}

/// Was für jede Verbindung gleich ist
#[derive(Clone)]
pub struct Setup {
    /// Füllt mit sicherem Zufall
    pub random: fn(&mut [u8]),
    pub roots: Arc<Roots>,
    /// Sekunden seit 1970
    pub now: u64,
    /// Erlaubte Fassungen, üblich ist [`USUAL`].
    pub versions: RangeInclusive<u16>,
    /// Mängel am Zertifikat, über die das Programm ausdrücklich hinwegsieht
    pub forgive: Vec<zert::Fault>,
    /// Protokolle darüber (ALPN), das liebste zuerst
    pub protocols: Vec<Vec<u8>>,
}

/// Worauf wir warten
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Hello,
    // TLS 1.3
    Extensions,
    /// Vielleicht fragt der Server vorher nach unserem Ausweis.
    Certificate,
    Verify,
    Finished,
    // Davor
    OldCertificate,
    OldServerKey,
    OldDone,
    OldChange,
    OldFinished,
    Open,
}
/// Der eigene Teil des Schlüsseltauschs
enum Own {
    X25519([u8; 32]),
    P256([u8; 32]),
    P384([u8; 48]),
}
impl Own {
    /// Würfelt ein Geheimnis und rechnet den Punkt dazu aus.
    fn new(group: u16, random: fn(&mut [u8])) -> Option<(Own, Vec<u8>)> {
        let (mut short, mut long) = ([0; 32], [0; 48]);
        let own = loop {
            random(&mut short);
            random(&mut long);
            break match group {
                X25519 => (Own::X25519(short), x25519::public(&short).to_vec()),
                P256 => match p256::public(&short) {
                    Some(point) => (Own::P256(short), point.to_vec()),
                    None => continue,
                },
                P384 => match p384::public(&long) {
                    Some(point) => (Own::P384(long), point.to_vec()),
                    None => continue,
                },
                _ => return None,
            };
        };
        krypto::wipe(&mut short);
        krypto::wipe(&mut long);
        Some(own)
    }
    fn agree(&self, theirs: &[u8]) -> Result<Secret, Fault> {
        match self {
            Own::X25519(secret) => theirs.try_into().ok().and_then(|theirs| x25519::agree(secret, theirs)).map(|shared| Secret::new(&shared)),
            Own::P256(secret) => p256::agree(secret, theirs).map(|shared| Secret::new(&shared)),
            Own::P384(secret) => p384::agree(secret, theirs).map(|shared| Secret::new(&shared)),
        }.ok_or(Fault::Protocol)
    }
}
impl Drop for Own {
    fn drop(&mut self) {
        match self {
            Own::X25519(secret) | Own::P256(secret) => krypto::wipe(secret),
            Own::P384(secret) => krypto::wipe(secret),
        }
    }
}

pub struct Client {
    setup: Setup,
    host: String,
    stage: Stage,
    /// Vom Server, noch keine ganzen Pakete
    input: Vec<u8>,
    /// Ausgepackt, noch keine ganzen Nachrichten
    messages: Vec<u8>,
    output: Vec<u8>,
    plain: Vec<u8>,
    /// Alle Nachrichten des Handschlags bis hierher
    transcript: Vec<u8>,
    version: u16,
    suite: &'static Suite,
    reading: Guard,
    writing: Guard,
    /// Die Schlüssel, auf die der Server gleich umschaltet (bis TLS 1.2)
    next: Option<Guard>,
    random: [u8; 32],
    server_random: [u8; 32],
    session: [u8; 32],
    share: (u16, Own),
    /// Der Server wollte schon einmal ein neues Hello.
    retried: Option<u16>,
    chain: Vec<Vec<u8>>,
    /// Mängel am Zertifikat, die nicht verziehen sind
    complaints: Vec<zert::Fault>,
    /// Der Server hat nach unserem Ausweis gefragt, ab 1.3 mit dieser Kennung.
    asked: Option<Vec<u8>>,
    /// Bis 1.2 das Hauptgeheimnis, ab 1.3 das für den Handschlag
    master: Secret,
    /// Geheimnis des Vortauschs samt dem, was der Client dafür schickt (bis TLS 1.2)
    exchange: Option<(Secret, Vec<u8>)>,
    /// Ab 1.3: Geheimnisse der beiden Richtungen, erst des Handschlags, dann der Daten
    ours: Secret,
    theirs: Secret,
    /// Ab 1.3: daraus entstehen Schlüssel für andere Zwecke, siehe [`Client::export`].
    exporter: Secret,
    extended: bool,
    protocol: Option<Vec<u8>>,
    /// Kurve oder Länge der Primzahl, mit der getauscht wurde (bis TLS 1.2)
    group: u16,
    prime_bits: u32,
    warnings: u32,
    closed: bool,
    hung_up: bool,
    failed: Option<Fault>,
}
impl Client {
    /// `host`: Name oder Adresse, für die das Zertifikat gelten muss. Leer passt keines, das muss dann verziehen sein. Der erste Gruß liegt danach bereit.
    pub fn new(host: &str, setup: Setup) -> Result<Client, Fault> {
        if host.is_empty() || zert::is_host(host) {
            let random = setup.random;
            let (own, point) = Own::new(X25519, random).ok_or(Fault::Protocol)?;
            let mut client = Client { setup, host: host.into(), stage: Stage::Hello, input: Vec::new(), messages: Vec::new(), output: Vec::new(), plain: Vec::new(),
                transcript: Vec::new(), version: 0, suite: &SUITES[0], reading: Guard::open(), writing: Guard::open(), next: None, random: [0; 32],
                server_random: [0; 32], session: [0; 32], share: (X25519, own), retried: None, chain: Vec::new(), complaints: Vec::new(), asked: None, master: Secret::default(),
                exchange: None, ours: Secret::default(), theirs: Secret::default(), exporter: Secret::default(), extended: false, protocol: None, group: 0, prime_bits: 0, warnings: 0, closed: false, hung_up: false,
                failed: None };
            random(&mut client.random);
            random(&mut client.session);
            client.greet(&point, &[]);
            return Ok(client);
        }
        Err(Fault::Certificate(zert::Fault::Name))
    }
    /// Der Handschlag ist fertig, das Zertifikat geprüft.
    pub fn is_open(&self) -> bool {
        self.stage == Stage::Open && self.failed.is_none()
    }
    /// Der Server hat sich verabschiedet, es kommt nichts mehr.
    pub fn is_closed(&self) -> bool {
        self.closed
    }
    /// Fassung und Verfahren, sobald sie feststehen
    pub fn details(&self) -> (u16, &'static str) {
        (self.version, self.suite.name)
    }
    pub fn suite(&self) -> &'static Suite {
        self.suite
    }
    /// Die Kurve des Schlüsseltauschs, mit ihrer Nummer in TLS. 0, wenn es keine gab
    pub fn group(&self) -> u16 {
        if self.version == V13 { self.share.0 } else { self.group }
    }
    /// Länge der Primzahl, wenn ohne Kurve getauscht wurde
    pub fn prime_bits(&self) -> u32 {
        self.prime_bits
    }
    pub fn protocol(&self) -> Option<&[u8]> {
        self.protocol.as_deref()
    }
    /// Schlüssel, die nur beide Seiten dieser Verbindung kennen, für etwas außerhalb davon (RFC 8446, 7.5). Erst ab TLS 1.3
    pub fn export(&self, label: &str, context: &[u8], length: usize) -> Option<Secret> {
        let sum = self.suite.sum;
        (self.is_open() && self.version == V13).then(|| sum.expand(&sum.derive(&self.exporter, label, &[]), "exporter", &sum.of(context), length))
    }
    /// Zertifikate des Servers, das eigene zuerst
    pub fn chain(&self) -> &[Vec<u8>] {
        &self.chain
    }
    /// Woran es beim Zertifikat lag, alles auf einmal
    pub fn complaints(&self) -> &[zert::Fault] {
        &self.complaints
    }
    /// Was zum Server soll. Wer es verschickt hat, nimmt es heraus.
    pub fn outgoing(&mut self) -> &mut Vec<u8> {
        &mut self.output
    }
    /// Entschlüsselt und noch nicht abgeholt
    pub fn incoming(&mut self) -> &mut Vec<u8> {
        &mut self.plain
    }
    pub fn write(&mut self, mut bytes: &[u8]) -> Result<(), Fault> {
        if let Some(fault) = self.failed {
            return Err(fault);
        }
        if self.stage != Stage::Open || self.hung_up {
            return Err(Fault::Closed);
        }
        // In TLS 1.0 ist der Vorgänger des nächsten Pakets schon bekannt. Ein Paket mit nur einem Byte macht ihn wieder zufällig.
        if self.version == V10 && bytes.len() > 1 {
            self.seal(DATA, &bytes[..1]);
            bytes = &bytes[1..];
        }
        for part in bytes.chunks(record::MOST) {
            if self.version == V13 && self.writing.number >= KEY_LASTS {
                self.renew_ours();
            }
            self.seal(DATA, part);
        }
        Ok(())
    }
    /// Um wie viel mehr [`Client::write_one`] bei so vielen Bytes verschickt
    pub fn overhead(&self, size: usize) -> usize {
        let packed = |size: usize| (size + self.suite.mac.size() + 16) / 16 * 16;
        match self.suite.cipher {
            _ if self.version == V13 => 5 + 1 + 16 + if self.writing.number >= KEY_LASTS { 5 + 5 + 1 + 16 } else { 0 },
            Cipher::Gcm => 5 + 8 + 16,
            Cipher::ChaCha => 5 + 16,
            Cipher::Cbc if self.version == V10 => 5 + packed(1) + 5 + packed(size.saturating_sub(1)) - size,
            Cipher::Cbc => 5 + 16 + packed(size) - size,
        }
    }
    /// Wie [`Client::write`], aber mit vorhersagbarer Länge: höchstens [`MOST`] Bytes in einem Paket. In TLS 1.0 geht immer ein kleines voraus.
    pub fn write_one(&mut self, bytes: &[u8]) -> Result<(), Fault> {
        if self.version == V10 && bytes.len() < 2 && self.is_open() && !self.hung_up {
            self.seal(DATA, bytes);
            self.seal(DATA, &[]);
            return Ok(());
        }
        if bytes.len() > MOST {
            return Err(Fault::Protocol);
        }
        self.write(bytes)?;
        if bytes.is_empty() {
            if self.version == V13 && self.writing.number >= KEY_LASTS {
                self.renew_ours();
            }
            self.seal(DATA, &[]);
        }
        Ok(())
    }
    /// Verabschiedet sich. Danach nichts mehr schreiben.
    pub fn hang_up(&mut self) {
        if !self.hung_up && self.failed.is_none() {
            self.seal(ALERT, &[1, 0]);
            self.hung_up = true;
        }
    }
    /// Die Leitung ist zu Ende. Nur nach einem Abschied des Servers ist sicher, dass nichts fehlt.
    pub fn end(&mut self) -> Result<(), Fault> {
        match self.failed {
            Some(fault) => Err(fault),
            None if self.closed => Ok(()),
            None => Err(Fault::Cut),
        }
    }
    /// Bytes vom Server. Nach einem Fehler ist die Verbindung verloren, der Grund liegt für den Server schon in [`Client::outgoing`].
    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), Fault> {
        if let Some(fault) = self.failed {
            return Err(fault);
        }
        self.input.extend_from_slice(bytes);
        let mut at = 0;
        let result = loop {
            if self.closed {
                at = self.input.len();
                break Ok(());
            }
            let Some(&[kind, high, low, a, b]) = self.input[at..].first_chunk() else { break Ok(()) };
            let length = usize::from(a) << 8 | usize::from(b);
            // Auch ein Server, der gar kein TLS spricht, fällt hier auf.
            let room = if self.reading.is_open() { 0 } else if self.version == V13 { 256 } else { 2048 };
            if high != 3 || low > 4 || !(CHANGE..=DATA).contains(&kind) || length > record::MOST + room {
                break Err(Fault::Protocol);
            }
            let Some(content) = self.input[at + 5..].get(..length) else { break Ok(()) };
            let mut content = content.to_vec();
            at += 5 + length;
            if let Err(fault) = self.packet(kind, &mut content) {
                break Err(fault);
            }
        };
        self.input.drain(..at);
        if let Err(fault) = result {
            if let Some(code) = fault.alert() {
                self.seal(ALERT, &[2, code]);
            }
            self.failed = Some(fault);
        }
        result
    }

    fn seal(&mut self, kind: u8, content: &[u8]) {
        self.writing.seal(kind, content, &mut self.output, self.setup.random);
    }
    /// Verschickt eine Nachricht des Handschlags und merkt sie sich.
    fn send(&mut self, kind: u8, fill: impl FnOnce(&mut Vec<u8>)) {
        let mut message = alloc::vec![kind];
        list(&mut message, 3, fill);
        self.transcript.extend_from_slice(&message);
        for part in message.chunks(record::MOST) {
            self.seal(HANDSHAKE, part);
        }
    }
    fn greet(&mut self, point: &[u8], cookie: &[u8]) {
        let (random, session, group, versions) = (self.random, self.session, self.share.0, self.setup.versions.clone());
        let (host, protocols) = (self.host.clone(), self.setup.protocols.clone());
        // Wer 1.3 nicht will, sagt es auf die alte Art. Mancher alte Server kennt nur die.
        let (newest, is_new) = (*versions.end(), versions.contains(&V13));
        if !is_new {
            self.writing.version = newest;
        }
        self.send(CLIENT_HELLO, |out| {
            short(out, newest.min(V12)); // Die wahre Fassung steht in einer Erweiterung, weil alte Geräte dazwischen sonst abbrechen.
            out.extend(random);
            list(out, 1, |out| out.extend(if is_new { &session[..] } else { &[] }));
            list(out, 2, |out| SUITES.iter().filter(|suite| versions.clone().any(|version| suite.suits(version))).for_each(|suite| short(out, suite.code)));
            out.extend([1, 0]); // keine Kompression
            list(out, 2, |out| {
                let mut add = |kind: u16, fill: &dyn Fn(&mut Vec<u8>)| {
                    short(out, kind);
                    list(out, 2, |out| fill(out));
                };
                // Adressen gehören hier nicht hinein.
                if !host.is_empty() && !zert::is_address(&host) {
                    add(NAME, &|out| list(out, 2, |out| {
                        out.push(0);
                        list(out, 2, |out| out.extend(host.trim_end_matches('.').as_bytes()));
                    }));
                }
                add(EXTENDED_MASTER, &|_| {});
                add(GROUPS, &|out| list(out, 2, |out| [X25519, P256, P384].into_iter().for_each(|group| short(out, group))));
                add(POINTS, &|out| out.extend([1, 0]));
                add(SIGNATURES, &|out| list(out, 2, |out| SCHEMES.into_iter().for_each(|scheme| short(out, scheme))));
                if !protocols.is_empty() {
                    add(PROTOCOLS, &|out| list(out, 2, |out| protocols.iter().for_each(|name| list(out, 1, |out| out.extend_from_slice(name)))));
                }
                if !is_new {
                    return;
                }
                add(VERSIONS, &|out| list(out, 1, |out| {
                    [V13, V12, V11, V10].into_iter().filter(|version| versions.contains(version)).for_each(|version| short(out, version))
                }));
                if !cookie.is_empty() {
                    add(COOKIE, &|out| list(out, 2, |out| out.extend_from_slice(cookie)));
                }
                add(SHARE, &|out| list(out, 2, |out| {
                    short(out, group);
                    list(out, 2, |out| out.extend_from_slice(point));
                }));
            });
        });
    }

    fn packet(&mut self, kind: u8, content: &mut Vec<u8>) -> Result<(), Fault> {
        // Dieses Paket bedeutet ab 1.3 nichts mehr und ist nur für alte Geräte dazwischen da.
        if kind == CHANGE && self.version == V13 && self.stage != Stage::Open {
            return if content[..] == [1] { Ok(()) } else { Err(Fault::Protocol) };
        }
        if self.version == V13 && !self.reading.is_open() && kind != DATA {
            return Err(Fault::Protocol);
        }
        let kind = self.reading.unseal(kind, content)?;
        // Eine angefangene Nachricht darf nichts anderes unterbrechen.
        if kind != HANDSHAKE && !self.messages.is_empty() {
            return Err(Fault::Protocol);
        }
        match kind {
            HANDSHAKE => {
                self.messages.extend_from_slice(content);
                while let Some(&[kind, a, b, c]) = self.messages.first_chunk() {
                    let length = usize::from(a) << 16 | usize::from(b) << 8 | usize::from(c);
                    if length > LONGEST {
                        return Err(Fault::Protocol);
                    }
                    if self.messages.len() < 4 + length {
                        break;
                    }
                    let message: Vec<u8> = self.messages.drain(..4 + length).collect();
                    self.message(kind, &message)?;
                }
                Ok(())
            }
            ALERT => match content[..] {
                [_, 0] => {
                    self.closed = true;
                    Ok(())
                }
                // Bis 1.2 gibt es Warnungen, mit denen es weitergeht. Auch 1.3 kennt eine davon noch.
                [level, code] if (level == 1 && self.version != V13 || code == 90) && self.warnings < 8 => {
                    self.warnings += 1;
                    Ok(())
                }
                [_, code] => Err(Fault::Alert(code)),
                _ => Err(Fault::Protocol),
            },
            CHANGE => {
                if self.stage != Stage::OldChange || content[..] != [1] {
                    return Err(Fault::Protocol);
                }
                self.reading = self.next.take().ok_or(Fault::Protocol)?;
                self.stage = Stage::OldFinished;
                Ok(())
            }
            DATA if self.stage == Stage::Open => {
                self.plain.extend_from_slice(content);
                Ok(())
            }
            _ => Err(Fault::Protocol),
        }
    }
    /// Beim Wechsel der Schlüssel darf keine halbe Nachricht übrig sein, sonst käme ein Teil davon ohne Schutz.
    fn no_rest(&self) -> Result<(), Fault> {
        if self.messages.is_empty() { Ok(()) } else { Err(Fault::Protocol) }
    }
    fn message(&mut self, kind: u8, message: &[u8]) -> Result<(), Fault> {
        let body = Reader(&message[4..]);
        if self.stage == Stage::Open {
            return self.after(kind, body);
        }
        // Eine Bitte, neu auszuhandeln, zählt nicht zum Handschlag.
        if kind == 0 && self.version != V13 {
            return body.end();
        }
        let before = self.transcript.len();
        self.transcript.extend_from_slice(message);
        if self.transcript.len() > 4 * LONGEST {
            return Err(Fault::Protocol);
        }
        match (self.stage, kind) {
            (Stage::Hello, SERVER_HELLO) => self.hello(message),
            (Stage::Extensions, EXTENSIONS) => {
                self.read_extensions(body)?;
                self.stage = Stage::Certificate;
                Ok(())
            }
            (Stage::Certificate, REQUEST) if self.asked.is_none() => {
                let mut body = body;
                self.asked = Some(body.list(1)?.0.to_vec());
                extensions(body).map(|_| ())
            }
            (Stage::Certificate, CERTIFICATE) => {
                let mut body = body;
                body.list(1)?.end()?;
                self.certificates(&mut body, true)?;
                body.end()?;
                self.stage = Stage::Verify;
                Ok(())
            }
            (Stage::Verify, VERIFY) => {
                let mut signed = alloc::vec![b' '; 64];
                signed.extend(b"TLS 1.3, server CertificateVerify\0");
                signed.extend(self.suite.sum.of(&self.transcript[..before]));
                let mut body = body;
                self.signature(&mut body, &signed)?;
                body.end()?;
                self.stage = Stage::Finished;
                Ok(())
            }
            (Stage::Finished, FINISHED) => self.finish(body, before),
            (Stage::OldCertificate, CERTIFICATE) => {
                let mut body = body;
                self.certificates(&mut body, false)?;
                body.end()?;
                let curve = matches!(self.key()?, Key::P256(_) | Key::P384(_) | Key::Ed25519(_));
                if curve != self.suite.curve {
                    return Err(Fault::Protocol);
                }
                self.stage = if self.suite.exchange == Exchange::Rsa { Stage::OldDone } else { Stage::OldServerKey };
                Ok(())
            }
            (Stage::OldServerKey, SERVER_KEY) => self.server_key(body),
            (Stage::OldDone, REQUEST) if self.asked.is_none() => {
                self.asked = Some(Vec::new());
                Ok(())
            }
            (Stage::OldDone, SERVER_DONE) => {
                body.end()?;
                self.answer()
            }
            (Stage::OldFinished, FINISHED) => {
                self.no_rest()?;
                let wanted = self.old_finish("server finished", before);
                if !same(body.0, &wanted) {
                    return Err(Fault::Damaged);
                }
                self.open();
                Ok(())
            }
            _ => Err(Fault::Protocol),
        }
    }
    fn open(&mut self) {
        self.stage = Stage::Open;
        self.transcript = Vec::new();
    }
    /// Nachrichten nach dem Handschlag
    fn after(&mut self, kind: u8, mut body: Reader) -> Result<(), Fault> {
        match kind {
            // Neu ausgehandelt wird nicht. Das ist eine Absage, kein Abbruch.
            0 if self.version != V13 => {
                body.end()?;
                self.warnings += 1;
                if self.warnings > 8 {
                    return Err(Fault::Protocol);
                }
                self.seal(ALERT, &[1, 100]);
                Ok(())
            }
            // Damit ginge das nächste Verbinden schneller.
            TICKET if self.version == V13 => Ok(()),
            KEY_UPDATE if self.version == V13 => {
                let wants_ours = body.number(1)?;
                body.end()?;
                self.no_rest()?;
                self.theirs = self.suite.sum.expand(&self.theirs, "traffic upd", &[], self.suite.sum.size());
                self.reading = self.guard(&self.theirs);
                match wants_ours {
                    0 => Ok(()),
                    1 => {
                        self.renew_ours();
                        Ok(())
                    }
                    _ => Err(Fault::Protocol),
                }
            }
            _ => Err(Fault::Protocol),
        }
    }
    fn renew_ours(&mut self) {
        self.seal(HANDSHAKE, &[KEY_UPDATE, 0, 0, 1, 0]);
        self.ours = self.suite.sum.expand(&self.ours, "traffic upd", &[], self.suite.sum.size());
        self.writing = self.guard(&self.ours);
    }

    fn hello(&mut self, message: &[u8]) -> Result<(), Fault> {
        let mut body = Reader(&message[4..]);
        let mut version = body.short()?;
        let random: [u8; 32] = body.take(32)?.try_into().unwrap();
        let session = body.list(1)?.0;
        let code = body.short()?;
        if body.number(1)? != 0 || session.len() > 32 {
            return Err(Fault::Protocol);
        }
        let found = extensions(body)?;
        if let Some((_, chosen)) = found.iter().find(|one| one.0 == VERSIONS) {
            let mut chosen = *chosen;
            version = chosen.short()?;
            chosen.end()?;
            if version != V13 {
                return Err(Fault::Protocol);
            }
        } else if version > V12 {
            return Err(Fault::Protocol);
        }
        if !self.setup.versions.contains(&version) {
            return Err(Fault::Version);
        }
        let suite = Suite::find(code).filter(|suite| suite.suits(version)).ok_or(Fault::Protocol)?;
        if version != V13 {
            // Ein Server, der mehr könnte, hinterlässt hier ein Zeichen. Dann hat jemand unterwegs die Fassung gedrückt.
            let newest = *self.setup.versions.end();
            let pressed = match random[24..] {
                [b'D', b'O', b'W', b'N', b'G', b'R', b'D', 1] => newest >= V13,
                [b'D', b'O', b'W', b'N', b'G', b'R', b'D', 0] => newest >= V12,
                _ => false,
            };
            if self.retried.is_some() || pressed {
                return Err(Fault::Protocol);
            }
            (self.version, self.suite, self.server_random) = (version, suite, random);
            self.read_old_extensions(&found)?;
            // Ab jetzt steht die vereinbarte Fassung auch auf unverschlüsselten Paketen.
            self.writing.version = version;
            self.stage = Stage::OldCertificate;
            return Ok(());
        }
        if session != self.session || self.retried.is_some_and(|code| code != suite.code) {
            return Err(Fault::Protocol);
        }
        (self.version, self.suite) = (version, suite);
        let share = found.iter().find(|one| one.0 == SHARE).map(|one| one.1);
        if random == RETRY {
            return self.retry(message, &found, share);
        }
        if found.iter().any(|one| one.0 != VERSIONS && one.0 != SHARE) {
            return Err(Fault::Protocol);
        }
        let mut share = share.ok_or(Fault::Protocol)?;
        let (group, theirs) = (share.short()?, share.list(2)?);
        share.end()?;
        if group != self.share.0 {
            return Err(Fault::Protocol);
        }
        self.no_rest()?;
        let shared = self.share.1.agree(theirs.0)?;
        let (sum, zeros) = (suite.sum, [0; 48]);
        let early = sum.extract(&[], &zeros[..sum.size()]);
        self.master = sum.extract(&sum.derive(&early, "derived", &[]), &shared);
        self.ours = sum.derive(&self.master, "c hs traffic", &self.transcript);
        self.theirs = sum.derive(&self.master, "s hs traffic", &self.transcript);
        self.reading = self.guard(&self.theirs);
        // Das erwarten alte Geräte dazwischen an dieser Stelle.
        self.output.extend([CHANGE, 3, 3, 0, 1, 1]);
        self.writing = self.guard(&self.ours);
        self.stage = Stage::Extensions;
        Ok(())
    }
    /// Der Server will eine andere Kurve oder seinen Keks zurück.
    fn retry(&mut self, message: &[u8], found: &[(u16, Reader)], share: Option<Reader>) -> Result<(), Fault> {
        if self.retried.is_some() || found.iter().any(|one| ![VERSIONS, SHARE, COOKIE].contains(&one.0)) {
            return Err(Fault::Protocol);
        }
        self.no_rest()?;
        let mut cookie = &[][..];
        if let Some((_, one)) = found.iter().find(|one| one.0 == COOKIE) {
            let mut one = *one;
            cookie = one.list(2)?.0;
            one.end()?;
        }
        let mut point = None;
        if let Some(mut share) = share {
            let group = share.short()?;
            share.end()?;
            if group == self.share.0 {
                return Err(Fault::Protocol);
            }
            let (own, new) = Own::new(group, self.setup.random).ok_or(Fault::Protocol)?;
            (self.share, point) = ((group, own), Some(new));
        }
        // Ohne neuen Wunsch käme nur dasselbe noch einmal.
        let point = match point {
            Some(point) => point,
            None if cookie.is_empty() => return Err(Fault::Protocol),
            None => match &self.share.1 {
                Own::X25519(secret) => x25519::public(secret).to_vec(),
                _ => return Err(Fault::Protocol),
            },
        };
        // An die Stelle des ersten Hellos tritt seine Prüfsumme.
        let first = self.suite.sum.of(&self.transcript[..self.transcript.len() - message.len()]);
        self.transcript = [&[HASH_OF_FIRST, 0, 0, first.len() as u8][..], &first, message].concat();
        self.retried = Some(self.suite.code);
        self.output.extend([CHANGE, 3, 3, 0, 1, 1]);
        let cookie = cookie.to_vec();
        self.greet(&point, &cookie);
        Ok(())
    }
    /// Schlüssel einer Richtung ab 1.3
    fn guard(&self, secret: &[u8]) -> Guard {
        let (suite, sum) = (self.suite, self.suite.sum);
        Guard::new(V13, suite.cipher, &sum.expand(secret, "key", &[], suite.key), &sum.expand(secret, "iv", &[], 12), &[], sum)
    }
    fn read_protocol(&mut self, mut body: Reader) -> Result<(), Fault> {
        let mut names = body.list(2)?;
        let name = names.list(1)?.0;
        names.end()?;
        body.end()?;
        self.protocol = Some(self.setup.protocols.iter().find(|own| **own == name).ok_or(Fault::Protocol)?.clone());
        Ok(())
    }
    /// Nur, was wir selbst angeboten haben
    fn read_extensions(&mut self, body: Reader) -> Result<(), Fault> {
        for (kind, content) in extensions(body)? {
            match kind {
                NAME => content.end()?,
                GROUPS => {}
                PROTOCOLS => self.read_protocol(content)?,
                _ => return Err(Fault::Protocol),
            }
        }
        Ok(())
    }
    fn read_old_extensions(&mut self, found: &[(u16, Reader)]) -> Result<(), Fault> {
        for &(kind, content) in found {
            match kind {
                NAME => content.end()?,
                POINTS => {}
                PROTOCOLS => self.read_protocol(content)?,
                EXTENDED_MASTER => {
                    content.end()?;
                    self.extended = true;
                }
                // Beim ersten Handschlag gibt es noch nichts, woran er anknüpft.
                RENEGOTIATION if content.0 == [0] => {}
                _ => return Err(Fault::Protocol),
            }
        }
        Ok(())
    }

    /// Liest und prüft die Zertifikate. Erst danach zählt eine Unterschrift des Servers etwas.
    fn certificates(&mut self, body: &mut Reader, with_extensions: bool) -> Result<(), Fault> {
        let mut all = body.list(3)?;
        while !all.0.is_empty() {
            let one = all.list(3)?;
            if with_extensions {
                all.list(2)?.end()?; // Wir haben nichts dazu erbeten.
            }
            if one.0.is_empty() || self.chain.len() >= 32 {
                return Err(Fault::Protocol);
            }
            self.chain.push(one.0.to_vec());
        }
        if self.chain.is_empty() {
            return Err(Fault::Protocol);
        }
        self.complaints = zert::judge(&self.chain, &self.setup.roots, &self.host, self.setup.now)?;
        self.complaints.retain(|fault| !self.setup.forgive.contains(fault));
        self.complaints.first().map_or(Ok(()), |&fault| Err(Fault::Certificate(fault)))
    }
    fn key(&self) -> Result<Key<'_>, Fault> {
        Certificate::read(self.chain.first().ok_or(Fault::Protocol)?)?.key().ok_or(Fault::Protocol)
    }
    fn signature(&self, body: &mut Reader, signed: &[u8]) -> Result<(), Fault> {
        let key = self.key()?;
        let method = if self.version >= V12 {
            let code = body.short()?;
            if !SCHEMES.contains(&code) {
                return Err(Fault::Protocol);
            }
            scheme(code, self.version, &key).ok_or(Fault::Protocol)?
        } else if self.suite.curve {
            zert::Method::Ecdsa(rsa::Kind::Sha1)
        } else {
            zert::Method::Rsa(rsa::Kind::Md5Sha1)
        };
        let value = body.list(2)?.0;
        if key.verify(method, signed, value) { Ok(()) } else { Err(Fault::Signature) }
    }
    fn finish(&mut self, body: Reader, before: usize) -> Result<(), Fault> {
        let sum = self.suite.sum;
        let proof = |secret: &[u8], seen: &[u8]| sum.mac(&sum.expand(secret, "finished", &[], sum.size()), &sum.of(seen));
        self.no_rest()?;
        if !same(body.0, &proof(&self.theirs, &self.transcript[..before])) {
            return Err(Fault::Damaged);
        }
        let zeros = [0; 48];
        let master = sum.extract(&sum.derive(&self.master, "derived", &[]), &zeros[..sum.size()]);
        // Die Schlüssel für die Daten stehen hier schon fest, der Rest des Handschlags nutzt noch die alten.
        let ours = sum.derive(&master, "c ap traffic", &self.transcript);
        self.theirs = sum.derive(&master, "s ap traffic", &self.transcript);
        self.exporter = sum.derive(&master, "exp master", &self.transcript);
        self.reading = self.guard(&self.theirs);
        if let Some(context) = self.asked.take() {
            // Einen Ausweis haben wir nicht. Ob das reicht, entscheidet der Server.
            self.send(CERTIFICATE, |out| {
                list(out, 1, |out| out.extend(context));
                list(out, 3, |_| {});
            });
        }
        let own = proof(&self.ours, &self.transcript);
        self.send(FINISHED, |out| out.extend_from_slice(&own));
        self.ours = ours;
        self.writing = self.guard(&self.ours);
        self.master = Secret::default();
        self.open();
        Ok(())
    }

    /// Der Teil des Servers am Schlüsseltausch bis TLS 1.2. Er ist unterschrieben, der Rest seines Handschlags erst am Ende geprüft.
    fn server_key(&mut self, body: Reader) -> Result<(), Fault> {
        let mut rest = body;
        let random = self.setup.random;
        let exchange = match self.suite.exchange {
            Exchange::Curve => {
                if rest.number(1)? != 3 {
                    return Err(Fault::Protocol);
                }
                let (group, point) = (rest.short()?, rest.list(1)?);
                let (own, public) = Own::new(group, random).ok_or(Fault::Nothing)?;
                self.group = group;
                let mut message = Vec::new();
                list(&mut message, 1, |out| out.extend(public));
                (own.agree(point.0)?, message)
            }
            _ => {
                let (prime, base, theirs) = (rest.list(2)?, rest.list(2)?, rest.list(2)?);
                let mut secret = [0; 32];
                random(&mut secret);
                let result = dh::agree(prime.0, base.0, theirs.0, &secret);
                krypto::wipe(&mut secret);
                let (public, shared) = result.ok_or(Fault::Protocol)?;
                self.prime_bits = prime.0.iter().position(|&byte| byte != 0).map_or(0, |at| 8 * (prime.0.len() - at) as u32 - prime.0[at].leading_zeros());
                let mut message = Vec::new();
                list(&mut message, 2, |out| out.extend(public));
                // Nullen vorn fallen hier weg (RFC 5246, 8.1.2), anders als bei den Kurven.
                let start = shared.iter().position(|&byte| byte != 0).unwrap_or(0);
                (Secret::new(&shared[start..]), message)
            }
        };
        let signed = [&self.random[..], &self.server_random, &body.0[..body.0.len() - rest.0.len()]].concat();
        self.signature(&mut rest, &signed)?;
        rest.end()?;
        self.exchange = Some(exchange);
        self.stage = Stage::OldDone;
        Ok(())
    }
    /// Unsere Antwort bis TLS 1.2: Schlüsseltausch, Umschalten, Beweis
    fn answer(&mut self) -> Result<(), Fault> {
        self.no_rest()?;
        let (secret, message) = match self.exchange.take() {
            Some(exchange) => exchange,
            None => {
                let mut secret = Secret::zeros(48);
                (self.setup.random)(&mut secret);
                secret[..2].copy_from_slice(&V12.to_be_bytes());
                let Key::Rsa { n, e } = self.key()? else { return Err(Fault::Protocol) };
                let packed = rsa::encrypt(n, e, &secret, self.setup.random).ok_or(Fault::Protocol)?;
                let mut message = Vec::new();
                list(&mut message, 2, |out| out.extend(packed));
                (secret, message)
            }
        };
        if self.asked.take().is_some() {
            self.send(CERTIFICATE, |out| list(out, 3, |_| {}));
        }
        self.send(CLIENT_KEY, |out| out.extend(message));
        let (version, suite) = (self.version, self.suite);
        self.master = if self.extended {
            // Bindet das Geheimnis an genau diesen Handschlag (RFC 7627).
            keys::prf(version, suite.sum, &secret, "extended master secret", &keys::seen(version, suite.sum, &self.transcript), 48)
        } else {
            keys::prf(version, suite.sum, &secret, "master secret", &[self.random, self.server_random].concat(), 48)
        };
        let mac = if suite.cipher == Cipher::Cbc { suite.mac.size() } else { 0 };
        let start = match suite.cipher {
            Cipher::Gcm => 4,
            Cipher::ChaCha => 12,
            // Später bringt jedes Paket seinen eigenen mit.
            Cipher::Cbc => if version == V10 { 16 } else { 0 },
        };
        let all = keys::prf(version, suite.sum, &self.master, "key expansion", &[self.server_random, self.random].concat(), 2 * (mac + suite.key + start));
        let guard = |side: usize| {
            let part = |from: usize, length: usize| &all[from + side * length..][..length];
            Guard::new(version, suite.cipher, part(2 * mac, suite.key), part(2 * (mac + suite.key), start), part(0, mac), suite.mac)
        };
        self.seal(CHANGE, &[1]);
        (self.writing, self.next) = (guard(0), Some(guard(1)));
        let own = self.old_finish("client finished", self.transcript.len());
        self.send(FINISHED, |out| out.extend_from_slice(&own));
        self.stage = Stage::OldChange;
        Ok(())
    }
    fn old_finish(&self, label: &str, until: usize) -> Secret {
        let sum = self.suite.sum;
        keys::prf(self.version, sum, &self.master, label, &keys::seen(self.version, sum, &self.transcript[..until]), 12)
    }
}
