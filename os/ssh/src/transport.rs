// SPDX-License-Identifier: GPL-2.0-or-later
//! Pakete, Schlüsselaustausch und Verschlüsselung (RFC 4253), mit dem strikten Austausch von OpenSSH gegen Terrapin
use crate::{keys::{self, Public}, wire::{clean, Error, Put, Reader, Result}, Random};
use alloc::{collections::VecDeque, string::{String, ToString}, vec, vec::Vec};
use core::mem::take;
use krypto::{aes::Ctr, chacha::Packets, gcm::Gcm, hash::{Hash, Hmac, Sha256}, p256, wipe, x25519, Secret};

pub const VERSION: &str = "SSH-2.0-NyuOS_1.0";
pub mod code {
    pub const DISCONNECT: u8 = 1;
    pub const IGNORE: u8 = 2;
    pub const UNIMPLEMENTED: u8 = 3;
    pub const DEBUG: u8 = 4;
    pub const SERVICE_ACCEPT: u8 = 6;
    pub const EXT_INFO: u8 = 7;
    pub const KEXINIT: u8 = 20;
    pub const NEWKEYS: u8 = 21;
    pub const ECDH_INIT: u8 = 30;
    pub const ECDH_REPLY: u8 = 31;
}
pub const KEX: [&str; 3] = ["curve25519-sha256", "curve25519-sha256@libssh.org", "ecdh-sha2-nistp256"];
pub const HOST_KEYS: [&str; 4] = [keys::ED25519, keys::P256, keys::RSA_512, keys::RSA_256];
pub const CIPHERS: [&str; 5] = ["chacha20-poly1305@openssh.com", "aes128-gcm@openssh.com", "aes256-gcm@openssh.com", "aes128-ctr", "aes256-ctr"];
pub const MACS: [&str; 2] = ["hmac-sha2-256-etm@openssh.com", "hmac-sha2-256"];
const STRICT: &str = "kex-strict-c-v00@openssh.com";
const STRICT_SERVER: &str = "kex-strict-s-v00@openssh.com";

/// Größer darf kein Paket sein, wie bei OpenSSH.
const MOST_PACKET: usize = 256 * 1024;
/// Neue Schlüssel nach so vielen Bytes, Paketen oder Millisekunden
const MOST_BYTES: u64 = 1 << 30;
const MOST_PACKETS: u64 = 1 << 31;
const MOST_TIME: u64 = 3_600_000;

pub enum Cipher {
    None,
    ChaCha(Packets),
    Gcm(Gcm, [u8; 12]),
    /// `true`: Die Prüfsumme gilt dem verschlüsselten Paket.
    Ctr(Ctr, Hmac<Sha256>, bool),
}
impl Cipher {
    fn tag(&self) -> usize {
        match self {
            Cipher::None => 0,
            Cipher::ChaCha(_) | Cipher::Gcm(..) => 16,
            Cipher::Ctr(..) => 32,
        }
    }
    fn block(&self) -> usize {
        if matches!(self, Cipher::None | Cipher::ChaCha(_)) { 8 } else { 16 }
    }
    /// Zählt das Längenfeld beim Auffüllen mit?
    fn counts_length(&self) -> bool {
        matches!(self, Cipher::None | Cipher::Ctr(_, _, false))
    }
}
/// Zählt die hinteren acht Bytes weiter.
fn advance(nonce: &mut [u8; 12]) {
    let mut number = [0; 8];
    number.copy_from_slice(&nonce[4..]);
    nonce[4..].copy_from_slice(&u64::from_be_bytes(number).wrapping_add(1).to_be_bytes());
}
fn mac(mac: &Hmac<Sha256>, number: u32, packet: &[u8]) -> Hmac<Sha256> {
    let mut mac = mac.clone();
    mac.add(&number.to_be_bytes());
    mac.add(packet);
    mac
}
/// Eine der beiden Richtungen
pub struct Way {
    pub cipher: Cipher,
    pub number: u32,
    bytes: u64,
    packets: u64,
    /// Länge des angefangenen Pakets, schon entschlüsselt
    length: Option<usize>,
}
impl Way {
    pub const START: Way = Way { cipher: Cipher::None, number: 0, bytes: 0, packets: 0, length: None };
    /// Neue Schlüssel. Beim strikten Austausch zählen auch die Pakete von vorn.
    pub fn renew(&mut self, cipher: Cipher, strict: bool) {
        *self = Way { cipher, number: if strict { 0 } else { self.number }, ..Way::START };
    }
    fn is_worn(&self) -> bool {
        self.bytes >= MOST_BYTES || self.packets >= MOST_PACKETS
    }
    fn count(&mut self, bytes: usize) {
        self.number = self.number.wrapping_add(1);
        self.bytes += bytes as u64;
        self.packets += 1;
    }
    pub fn seal(&mut self, payload: &[u8], out: &mut Vec<u8>, random: Random) {
        let (block, counted) = (self.cipher.block(), if self.cipher.counts_length() { 5 } else { 1 });
        let mut fill = block - (counted + payload.len()) % block;
        if fill < 4 {
            fill += block;
        }
        // Beim Anmelden soll die Größe des Pakets nichts über das Kennwort verraten.
        while matches!(payload[0], 50 | 61) && fill + block < 256 && payload.len() + fill < 256 {
            fill += block;
        }
        let start = out.len();
        out.reserve(5 + payload.len() + fill + 32);
        out.number((1 + payload.len() + fill) as u32);
        out.byte(fill as u8);
        out.raw(payload);
        let mut noise = [0; 256];
        random(&mut noise[..fill]);
        out.raw(&noise[..fill]);
        let packet = &mut out[start..];
        match &mut self.cipher {
            Cipher::None => {}
            Cipher::ChaCha(cipher) => {
                let tag = cipher.seal(self.number, packet);
                out.raw(&tag);
            }
            Cipher::Gcm(cipher, nonce) => {
                let (length, data) = packet.split_at_mut(4);
                let tag = cipher.seal(nonce, length, data);
                advance(nonce);
                out.raw(&tag);
            }
            Cipher::Ctr(cipher, key, etm) => {
                let tag = if *etm {
                    cipher.apply(&mut packet[4..]);
                    mac(key, self.number, packet)
                } else {
                    let tag = mac(key, self.number, packet);
                    cipher.apply(packet);
                    tag
                };
                out.raw(&tag.finish());
            }
        }
        let size = out.len() - start;
        self.count(size);
    }
    /// Nimmt das nächste Paket vorn aus `data`. Liefert den Inhalt und die Größe des Ganzen, `None`, solange etwas fehlt.
    pub fn open(&mut self, data: &mut [u8]) -> Result<Option<(Vec<u8>, usize)>> {
        const BAD_LENGTH: Error = Error::Broken("Paket mit falscher Länge");
        let block = self.cipher.block();
        let length = match self.length {
            Some(length) => length,
            None => {
                let Some(head) = data.first_chunk_mut::<4>() else { return Ok(None) };
                let mut plain = *head;
                match &mut self.cipher {
                    Cipher::ChaCha(cipher) => cipher.length(self.number, &mut plain),
                    Cipher::Ctr(cipher, _, false) => {
                        // Die Länge steht im ersten Block, er bleibt danach entschlüsselt liegen.
                        let Some(first) = data.get_mut(..block) else { return Ok(None) };
                        cipher.apply(first);
                        plain.copy_from_slice(&first[..4]);
                    }
                    _ => {}
                }
                let length = u32::from_be_bytes(plain) as usize;
                let counted = length + if self.cipher.counts_length() { 4 } else { 0 };
                if !(6..=MOST_PACKET).contains(&length) || counted % block != 0 || counted < block {
                    return Err(BAD_LENGTH);
                }
                self.length = Some(length);
                length
            }
        };
        let whole = 4 + length + self.cipher.tag();
        let Some((packet, tag)) = data.get_mut(..whole).map(|data| data.split_at_mut(4 + length)) else { return Ok(None) };
        let good = match &mut self.cipher {
            Cipher::None => true,
            Cipher::ChaCha(cipher) => cipher.open(self.number, packet, tag),
            Cipher::Gcm(cipher, nonce) => {
                let (length, data) = packet.split_at_mut(4);
                let good = cipher.open(nonce, length, data, tag);
                advance(nonce);
                good
            }
            Cipher::Ctr(cipher, key, true) => {
                let good = mac(key, self.number, packet).fits(tag);
                if good {
                    cipher.apply(&mut packet[4..]);
                }
                good
            }
            Cipher::Ctr(cipher, key, false) => {
                cipher.apply(&mut packet[block..]);
                mac(key, self.number, packet).fits(tag)
            }
        };
        if !good {
            return Err(Error::Changed);
        }
        self.length = None;
        self.count(whole);
        let fill = usize::from(packet[4]);
        match packet[5..].len().checked_sub(fill) {
            Some(end) if fill >= 4 && end > 0 => Ok(Some((packet[5..5 + end].to_vec(), whole))),
            _ => Err(BAD_LENGTH),
        }
    }
}

/// Aus dem gemeinsamen Geheimnis wird je Buchstabe ein Schlüssel (RFC 4253, Abschnitt 7.2).
pub fn derive(shared: &[u8], hash: &[u8; 32], letter: u8, session: &[u8; 32], length: usize) -> Secret {
    let mut out = Secret::default();
    let mut first = Sha256::of_parts(&[shared, hash, &[letter], session]);
    out.extend(&first);
    wipe(&mut first);
    while out.len() < length {
        let mut next = Sha256::of_parts(&[shared, hash, &out]);
        out.extend(&next);
        wipe(&mut next);
    }
    out.truncate(length);
    out
}
trait OfParts {
    fn of_parts(parts: &[&[u8]]) -> [u8; 32];
}
impl OfParts for Sha256 {
    fn of_parts(parts: &[&[u8]]) -> [u8; 32] {
        <Sha256 as Hash>::of(parts)
    }
}
/// `letters`: für Startwert, Schlüssel und Prüfsumme
pub fn cipher(name: &str, mac: &str, shared: &[u8], hash: &[u8; 32], session: &[u8; 32], letters: [u8; 3]) -> Cipher {
    let make = |which: usize, length| derive(shared, hash, letters[which], session, length);
    let width = if name.starts_with("aes128") { 16 } else { 32 };
    let (start, key) = (make(0, 16), make(1, 64));
    // Die Längen stehen fest, `unwrap` kann nicht scheitern.
    match name {
        "chacha20-poly1305@openssh.com" => Cipher::ChaCha(Packets::new(key.first_chunk().unwrap())),
        "aes128-gcm@openssh.com" | "aes256-gcm@openssh.com" => Cipher::Gcm(Gcm::new(&key[..width]), *start.first_chunk().unwrap()),
        _ => Cipher::Ctr(Ctr::new(&key[..width], *start.first_chunk().unwrap()), Hmac::new(&make(2, 32)), mac.ends_with("-etm@openssh.com")),
    }
}
/// Das erste unserer Verfahren, das auch der Server kann
fn choose<'a>(what: &'static str, ours: &[&'a str], theirs: &str) -> Result<&'a str> {
    ours.iter().find(|ours| theirs.split(',').any(|their| their == **ours)).copied()
        .ok_or_else(|| Error::NoMatch(what, clean(theirs.as_bytes()).chars().take(400).collect()))
}
/// Was unterschrieben wird: alles, was beide bisher gesagt haben
pub fn exchange_hash(versions: [&[u8]; 2], offers: [&[u8]; 2], host: &[u8], points: [&[u8]; 2], shared: &[u8]) -> [u8; 32] {
    let mut all = Secret::default();
    for part in versions.into_iter().chain(offers).chain([host]).chain(points) {
        all.string(part);
    }
    all.raw(shared);
    Sha256::of_parts(&[&all])
}

/// Eigene Hälfte des Austauschs
enum Half {
    Curve25519(Secret),
    P256(Secret),
}
impl Half {
    fn new(kex: &str, random: Random) -> (Half, Vec<u8>) {
        let mut secret = Secret::zeros(32);
        loop {
            random(&mut secret);
            let Some(own) = secret.first_chunk() else { unreachable!() };
            if kex != KEX[2] {
                let public = x25519::public(own).to_vec();
                return (Half::Curve25519(secret), public);
            }
            if let Some(public) = p256::public(own) {
                return (Half::P256(secret), public.to_vec());
            }
        }
    }
    fn agree(&self, theirs: &[u8]) -> Option<Secret> {
        let mut shared = match self {
            Half::Curve25519(own) => x25519::agree(own.first_chunk()?, theirs.try_into().ok()?),
            Half::P256(own) => p256::agree(own.first_chunk()?, theirs),
        }?;
        let mut out = Secret::default();
        out.big(&shared);
        wipe(&mut shared);
        Some(out)
    }
}
struct Chosen {
    host: &'static str,
    /// Verfahren und Prüfsumme, erst hin, dann her
    ways: [(&'static str, &'static str); 2],
}
enum Step {
    /// Zwischen zwei Austauschen
    Idle,
    /// Unsere Liste ist weg, die des Servers fehlt noch.
    Offered,
    /// Unser Punkt ist weg.
    Asked(Chosen, Half),
    /// Der Benutzer muss den Schlüssel erst ansehen.
    Unsure(Cipher),
    /// Unsere Seite benutzt schon die neuen Schlüssel.
    Switched(Cipher),
}
pub enum News {
    /// Der Server hat bewiesen, dass ihm dieser Schlüssel gehört. Weiter geht es erst nach `trust`.
    HostKey(Public),
    /// Ab jetzt ist alles verschlüsselt.
    Ready,
    Packet(Vec<u8>),
}

pub struct Transport {
    random: Random,
    host_keys: Vec<&'static str>,
    incoming: Vec<u8>,
    /// So weit ist `incoming` schon verarbeitet.
    done: usize,
    pub outgoing: Vec<u8>,
    /// Wartet, bis der Austausch fertig ist.
    held: VecDeque<Secret>,
    pub read: Way,
    write: Way,
    their_version: Vec<u8>,
    lines: usize,
    our_offer: Vec<u8>,
    our_point: Vec<u8>,
    their_offer: Vec<u8>,
    step: Step,
    strict: bool,
    /// Der erste Austausch ist fertig.
    opened: bool,
    session: Option<[u8; 32]>,
    host: Option<Public>,
    /// Der Server hat falsch geraten, sein nächstes Paket zählt nicht.
    skip: bool,
    /// Seit dem letzten Austausch, `None`: noch nicht bekannt
    since: Option<u64>,
    /// Welche Unterschriften der Server annimmt, wenn er es sagt
    pub accepts: Option<String>,
}
impl Transport {
    /// `known`: Arten von Schlüsseln, die für diesen Server schon bekannt sind. Die kommen in der Liste nach vorn.
    pub fn new(random: Random, known: &[&str]) -> Self {
        let kind = |algorithm: &str| if algorithm.starts_with("rsa") { keys::RSA } else { algorithm }.to_string();
        let (mut host_keys, others): (Vec<_>, Vec<_>) = HOST_KEYS.into_iter().partition(|name| known.contains(&&kind(name)[..]));
        host_keys.extend(others);
        let mut new = Transport { random, host_keys, incoming: Vec::new(), done: 0, outgoing: Vec::new(), held: VecDeque::new(), read: Way::START, write: Way::START,
            their_version: Vec::new(), lines: 0, our_offer: Vec::new(), our_point: Vec::new(), their_offer: Vec::new(), step: Step::Idle, strict: false, opened: false, session: None, host: None, skip: false,
            since: None, accepts: None };
        new.outgoing.raw(VERSION.as_bytes());
        new.outgoing.raw(b"\r\n");
        new.offer();
        new
    }
    pub fn session(&self) -> &[u8; 32] {
        self.session.as_ref().unwrap_or(&[0; 32])
    }
    pub fn version(&self) -> String {
        clean(&self.their_version)
    }
    pub fn feed(&mut self, bytes: &[u8]) {
        self.incoming.drain(..take(&mut self.done));
        self.incoming.extend_from_slice(bytes);
    }
    /// Ein Austausch läuft gerade.
    pub fn is_busy(&self) -> bool {
        !matches!(self.step, Step::Idle)
    }
    /// Verschickt ein Paket. Während eines Austauschs wartet es bis danach.
    pub fn send(&mut self, payload: impl Into<Secret>) {
        let payload = payload.into();
        if self.is_busy() {
            self.held.push_back(payload);
        } else {
            self.write.seal(&payload, &mut self.outgoing, self.random);
        }
    }
    fn send_now(&mut self, payload: &[u8]) {
        self.write.seal(payload, &mut self.outgoing, self.random);
    }
    /// Sagt dem Server, dass Schluss ist. 11: auf Wunsch des Benutzers, 9: Schlüssel nicht vertrauenswürdig
    pub fn hang_up(&mut self, reason: u32) {
        let mut out = vec![code::DISCONNECT];
        out.number(reason);
        out.string(b"");
        out.string(b"");
        self.send_now(&out);
    }
    /// Beginnt einen neuen Austausch, wenn die Schlüssel lange genug in Gebrauch sind. `now` in Millisekunden
    pub fn renew(&mut self, now: u64) {
        if self.is_busy() || self.session.is_none() {
            return;
        }
        let since = *self.since.get_or_insert(now);
        if self.read.is_worn() || self.write.is_worn() || now.saturating_sub(since) >= MOST_TIME {
            self.offer();
        }
    }
    #[cfg(test)]
    pub fn renew_now(&mut self) {
        self.offer();
    }
    fn offer(&mut self) {
        let mut cookie = [0; 16];
        (self.random)(&mut cookie);
        let mut kex = KEX.to_vec();
        if self.session.is_none() {
            kex.extend(["ext-info-c", STRICT]);
        }
        let mut out = vec![code::KEXINIT];
        out.raw(&cookie);
        for names in [&kex[..], &self.host_keys, &CIPHERS, &CIPHERS, &MACS, &MACS, &["none"], &["none"], &[], &[]] {
            out.string(names.join(",").as_bytes());
        }
        out.flag(false);
        out.number(0);
        self.send_now(&out);
        self.our_offer = out;
        self.step = Step::Offered;
    }
    /// Verarbeitet, was da ist. `None`: Es fehlt noch etwas, oder jemand muss erst `trust` rufen.
    pub fn next(&mut self) -> Result<Option<News>> {
        if self.their_version.is_empty() && !self.read_version()? {
            return Ok(None);
        }
        loop {
            if matches!(self.step, Step::Unsure(_)) {
                return Ok(None);
            }
            let Some((packet, size)) = self.read.open(&mut self.incoming[self.done..])? else { return Ok(None) };
            self.done += size;
            if let Some(news) = self.handle(packet)? {
                return Ok(Some(news));
            }
        }
    }
    /// Vor der Zeile mit der Version darf der Server ein paar andere schicken.
    fn read_version(&mut self) -> Result<bool> {
        const MOST_LINES: usize = 64;
        const MOST_LENGTH: usize = 1024;
        loop {
            let rest = &self.incoming[self.done..];
            let Some(end) = rest.iter().take(MOST_LENGTH).position(|&byte| byte == b'\n') else {
                return if rest.len() < MOST_LENGTH { Ok(false) } else { Err(Error::Broken("kein SSH-Server")) };
            };
            let line = rest[..end].strip_suffix(b"\r").unwrap_or(&rest[..end]).to_vec();
            self.done += end + 1;
            self.lines += 1;
            if line.starts_with(b"SSH-") {
                if !line.starts_with(b"SSH-2.0-") && !line.starts_with(b"SSH-1.99-") || line.len() > 253 || line.contains(&0) {
                    return Err(Error::Broken("veraltete oder falsche Version"));
                }
                self.their_version = line;
                return Ok(true);
            }
            if self.lines == MOST_LINES {
                return Err(Error::Broken("kein SSH-Server"));
            }
        }
    }
    fn handle(&mut self, packet: Vec<u8>) -> Result<Option<News>> {
        const UNEXPECTED: Error = Error::Broken("Nachricht zur falschen Zeit");
        let number = self.read.number.wrapping_sub(1);
        let mut from = Reader(&packet[1..]);
        let kind = packet[0];
        if take(&mut self.skip) {
            return Ok(None);
        }
        match kind {
            code::DISCONNECT => {
                let _ = from.number()?;
                return Err(Error::Disconnected(from.text()?));
            }
            code::KEXINIT => return self.negotiate(packet).map(|()| None),
            code::ECDH_REPLY if matches!(self.step, Step::Asked(..)) => return self.agree(&packet),
            code::NEWKEYS if matches!(self.step, Step::Switched(_)) => {
                from.end()?;
                let Step::Switched(cipher) = core::mem::replace(&mut self.step, Step::Idle) else { return Err(UNEXPECTED) };
                self.read.renew(cipher, self.strict);
                self.since = None;
                for payload in take(&mut self.held) {
                    self.send_now(&payload);
                }
                return Ok((!core::mem::replace(&mut self.opened, true)).then_some(News::Ready));
            }
            // Beim ersten Austausch darf strikt nichts dazwischenkommen, sonst könnte jemand unbemerkt Pakete weglassen.
            _ if !self.opened && (self.strict || kind == code::EXT_INFO) || kind >= 20 && !self.is_open() => return Err(UNEXPECTED),
            code::IGNORE | code::DEBUG | code::UNIMPLEMENTED => {}
            code::EXT_INFO => {
                for _ in 0..from.number()?.min(64) {
                    let (name, value) = (from.string()?, from.string()?);
                    if name == b"server-sig-algs" {
                        self.accepts = Some(clean(value));
                    }
                }
            }
            code::SERVICE_ACCEPT if self.opened => return Ok(Some(News::Packet(packet))),
            0..50 => {
                let mut out = vec![code::UNIMPLEMENTED];
                out.number(number);
                self.send(out);
            }
            _ => return Ok(Some(News::Packet(packet))),
        }
        Ok(None)
    }
    /// Darf der Server gerade gewöhnliche Nachrichten schicken? Nach dem ersten Austausch ja, bis seine nächste Liste kommt.
    fn is_open(&self) -> bool {
        self.opened && matches!(self.step, Step::Idle | Step::Offered)
    }
    fn negotiate(&mut self, packet: Vec<u8>) -> Result<()> {
        match self.step {
            Step::Idle => self.offer(),
            Step::Offered => {}
            _ => return Err(Error::Broken("zweite Liste während eines Austauschs")),
        }
        let mut from = Reader(&packet[1..]);
        from.take(16)?;
        let mut lists = [""; 10];
        for list in &mut lists {
            *list = from.names()?;
        }
        let guessed = from.flag()?;
        from.number()?;
        from.end()?;
        if self.session.is_none() && lists[0].split(',').any(|name| name == STRICT_SERVER) {
            self.strict = true;
            // Schon vor der Liste kam etwas.
            if self.read.number != 1 {
                return Err(Error::Broken("Nachricht vor dem Schlüsselaustausch"));
            }
        }
        let kex = choose("den Schlüsselaustausch", &KEX, lists[0])?;
        let host = choose("den Schlüssel des Servers", &self.host_keys, lists[1])?;
        let mut ways = [("", ""); 2];
        for (i, way) in ways.iter_mut().enumerate() {
            way.0 = choose("die Verschlüsselung", &CIPHERS, lists[2 + i])?;
            if way.0.ends_with("-ctr") {
                way.1 = choose("die Prüfsumme", &MACS, lists[4 + i])?;
            }
            choose("die Übertragung ohne Kompression", &["none"], lists[6 + i])?;
        }
        let first = |list: &str| list.split(',').next().map(String::from);
        self.skip = guessed && (first(lists[0]).as_deref() != Some(KEX[0]) || first(lists[1]).as_deref() != self.host_keys.first().copied());
        let (half, public) = Half::new(kex, self.random);
        let mut out = vec![code::ECDH_INIT];
        out.string(&public);
        self.send_now(&out);
        self.our_point = public;
        self.their_offer = packet;
        self.step = Step::Asked(Chosen { host, ways }, half);
        Ok(())
    }
    fn agree(&mut self, packet: &[u8]) -> Result<Option<News>> {
        let Step::Asked(chosen, half) = core::mem::replace(&mut self.step, Step::Offered) else { return Ok(None) };
        let mut from = Reader(&packet[1..]);
        let (blob, theirs, signature) = (from.string()?, from.string()?, from.string()?);
        from.end()?;
        let host = Public::read(blob)?;
        let shared = half.agree(theirs).ok_or(Error::Broken("ungültiger Punkt beim Schlüsselaustausch"))?;
        let hash = exchange_hash([VERSION.as_bytes(), &self.their_version], [&self.our_offer, &self.their_offer], blob, [&self.our_point, theirs], &shared);
        host.verify(chosen.host, &hash, signature)?;
        if self.host.as_ref().is_some_and(|known| *known != host) {
            return Err(Error::OtherKey);
        }
        let session = *self.session.get_or_insert(hash);
        let make = |way: usize, letters| cipher(chosen.ways[way].0, chosen.ways[way].1, &shared, &hash, &session, letters);
        let (ours, theirs) = (make(0, *b"ACE"), make(1, *b"BDF"));
        self.send_now(&[code::NEWKEYS]);
        self.write.renew(ours, self.strict);
        if self.host.is_some() {
            self.step = Step::Switched(theirs);
            return Ok(None);
        }
        self.step = Step::Unsure(theirs);
        self.host = Some(host.clone());
        Ok(Some(News::HostKey(host)))
    }
    /// Der Schlüssel des Servers ist in Ordnung.
    pub fn trust(&mut self) {
        self.step = match core::mem::replace(&mut self.step, Step::Idle) {
            Step::Unsure(cipher) => Step::Switched(cipher),
            other => other,
        };
    }
    /// Wartet noch viel darauf, abgeschickt zu werden? Dann erst einmal nichts Neues.
    pub fn is_full(&self) -> bool {
        self.outgoing.len() > MOST_PACKET || self.held.len() > 256
    }
}
