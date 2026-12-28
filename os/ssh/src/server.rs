// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein kleiner Server nur für die Tests. Er führt nichts aus und kennt nur Dateien im Arbeitsspeicher. Manches macht er auf Wunsch falsch.
use crate::{keys::{self, KeyFile, Private, Public}, transport::{cipher, code, exchange_hash, Cipher, Way, KEX}, wire::{Put, Reader}, Random};
use krypto::{hash::{Hash, Sha256}, p256, x25519, Secret};
use std::collections::BTreeMap;

/// Was er anbietet und wie er sich verhält
#[derive(Clone)]
pub struct Rules {
    pub kex: String,
    pub ciphers: String,
    pub macs: String,
    pub strict: bool,
    /// Zeilen vor der Version
    pub before: String,
    pub password: String,
    /// Öffentlicher Schlüssel, der hineindarf
    pub key: Option<Public>,
    /// Fragt nach dem Schlüssel oder dem Kennwort noch einmal mit keyboard-interactive.
    pub both: bool,
    /// Nach so vielen Paketen verlangt er neue Schlüssel.
    pub renew: Option<u32>,
    /// Höchstens so viele Bytes je Antwort beim Lesen einer Datei
    pub piece: usize,
    /// Fenster und größtes Paket für das, was der Client schickt
    pub window: u32,
    pub packet: u32,
}
impl Default for Rules {
    fn default() -> Self {
        Rules { kex: KEX[..1].join(","), ciphers: "chacha20-poly1305@openssh.com".into(), macs: "hmac-sha2-256".into(), strict: true, before: String::new(), password: "geheim".into(), key: None,
            both: false, renew: None, piece: 32768, window: 1 << 21, packet: 32768 }
    }
}
#[derive(Clone, PartialEq, Debug)]
pub enum Node {
    Folder,
    File(Vec<u8>),
}
pub struct Server {
    random: Random,
    pub rules: Rules,
    pub host: Private,
    pub files: BTreeMap<String, Node>,
    incoming: Vec<u8>,
    pub outgoing: Vec<u8>,
    their_version: Vec<u8>,
    offers: [Vec<u8>; 2],
    /// Seine Liste ist weg, die des Clients fehlt noch.
    offered: bool,
    /// Von seiner Liste bis zu den neuen Schlüsseln
    busy: bool,
    held: Vec<Vec<u8>>,
    session: Option<[u8; 32]>,
    pub read: Way,
    pub write: Way,
    next_read: Option<Cipher>,
    chosen: [String; 5],
    pub user: String,
    asked: bool,
    half: bool,
    pub logged_in: bool,
    theirs: u32,
    room: usize,
    taken: u32,
    /// Ausgabe, die noch nicht ins Fenster passt
    waiting: Vec<u8>,
    close: Option<u32>,
    pub pty: Option<(String, u32, u32)>,
    mode: String,
    input: Vec<u8>,
    handles: BTreeMap<u32, (String, bool)>,
    packets: u32,
    pub renewed: u32,
    pub closed: bool,
}
const VERSION: &str = "SSH-2.0-Testserver";
impl Server {
    pub fn new(random: Random, rules: Rules, host: &str) -> Self {
        let host = KeyFile::read(host).and_then(|file| file.open(b"")).ok().expect("Schlüssel des Testservers");
        let files = BTreeMap::from([(String::new(), Node::Folder)]);
        let outgoing = format!("{}{VERSION}\r\n", rules.before).into_bytes();
        let mut new = Server { random, rules, host, files, incoming: vec![], outgoing, their_version: vec![], offers: [vec![], vec![]], offered: false, busy: false, held: vec![], session: None, read: Way::START, write: Way::START,
            next_read: None, chosen: Default::default(), user: String::new(), asked: false, half: false, logged_in: false, theirs: 0, room: 0, taken: 0, waiting: vec![], close: None, pty: None,
            mode: String::new(), input: vec![], handles: BTreeMap::new(), packets: 0, renewed: 0, closed: false };
        new.offer();
        new
    }
    /// Während neuer Schlüssel wartet alles Gewöhnliche.
    pub fn send(&mut self, payload: &[u8]) {
        if self.logged_in && self.busy && !(20..=31).contains(&payload[0]) {
            return self.held.push(payload.into());
        }
        self.write.seal(payload, &mut self.outgoing, self.random);
    }
    pub fn offer(&mut self) {
        let mut out = vec![code::KEXINIT];
        out.raw(&[7; 16]);
        let host = match self.host.public {
            Public::Rsa { .. } => "rsa-sha2-512,rsa-sha2-256",
            ref key => key.name(),
        };
        let kex = format!("{}{}", self.rules.kex, if self.rules.strict { ",kex-strict-s-v00@openssh.com" } else { "" });
        let (ciphers, macs) = (&self.rules.ciphers, &self.rules.macs);
        for list in [&kex, host, ciphers, ciphers, macs, macs, "none,zlib", "none", "", ""] {
            out.string(list.as_bytes());
        }
        out.flag(false);
        out.number(0);
        self.send(&out);
        self.offers[1] = out;
        self.offered = true;
        self.busy = true;
    }
    /// Verarbeitet, was der Client schickt. Der Client gilt hier als gutmütig: Bei Unsinn endet der Test.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.incoming.extend_from_slice(bytes);
        if self.their_version.is_empty() {
            let Some(end) = self.incoming.windows(2).position(|pair| pair == b"\r\n") else { return };
            self.their_version = self.incoming[..end].to_vec();
            self.incoming.drain(..end + 2);
        }
        let mut data = std::mem::take(&mut self.incoming);
        let mut at = 0;
        while let Some((packet, size)) = self.read.open(&mut data[at..]).expect("Paket vom Client") {
            at += size;
            self.packets += 1;
            self.handle(packet);
            if self.rules.renew.is_some_and(|after| self.packets % after == 0) && self.logged_in && !self.busy {
                self.offer();
            }
        }
        data.drain(..at);
        self.incoming = data;
        self.flush();
    }
    fn handle(&mut self, packet: Vec<u8>) {
        let mut from = Reader(&packet[1..]);
        match packet[0] {
            code::DISCONNECT => self.closed = true,
            code::IGNORE | code::DEBUG | code::UNIMPLEMENTED => {}
            code::KEXINIT => {
                if !std::mem::take(&mut self.offered) {
                    self.offer();
                    self.offered = false;
                }
                from.take(16).unwrap();
                let lists: Vec<String> = (0..10).map(|_| from.names().unwrap().into()).collect();
                let choose = |theirs: &str, ours: &str| theirs.split(',').find(|name| ours.split(',').any(|own| own == *name)).unwrap_or_default().to_string();
                let host = if let Public::Rsa { .. } = self.host.public { choose(&lists[1], "rsa-sha2-512,rsa-sha2-256") } else { self.host.public.name().into() };
                self.chosen = [choose(&lists[0], &self.rules.kex), host, choose(&lists[2], &self.rules.ciphers), choose(&lists[4], &self.rules.macs), String::new()];
                self.offers[0] = packet;
            }
            code::ECDH_INIT => {
                let point = from.string().unwrap().to_vec();
                let mut own = [0; 32];
                (self.random)(&mut own);
                let (public, shared) = if self.chosen[0] == KEX[2] { (p256::public(&own).unwrap().to_vec(), p256::agree(&own, &point).unwrap()) }
                    else { (x25519::public(&own).to_vec(), x25519::agree(&own, point[..].try_into().unwrap()).unwrap()) };
                let mut number = Secret::default();
                number.big(&shared);
                let blob = self.host.public.write();
                let hash = exchange_hash([&self.their_version, VERSION.as_bytes()], [&self.offers[0], &self.offers[1]], &blob, [&point, &public], &number);
                let session = *self.session.get_or_insert(hash);
                let mut out = vec![code::ECDH_REPLY];
                out.string(&blob);
                out.string(&public);
                out.string(&self.host.sign(&self.chosen[1], &hash).unwrap());
                self.send(&out);
                self.send(&[code::NEWKEYS]);
                let make = |letters| cipher(&self.chosen[2], &self.chosen[3], &number, &hash, &session, letters);
                let (read, write) = (make(*b"ACE"), make(*b"BDF"));
                self.write.renew(write, self.rules.strict);
                self.next_read = Some(read);
                self.renewed += 1;
            }
            code::NEWKEYS => {
                self.read.renew(self.next_read.take().unwrap(), self.rules.strict);
                self.busy = false;
                for payload in std::mem::take(&mut self.held) {
                    self.send(&payload);
                }
                if !self.logged_in {
                    let mut out = vec![code::EXT_INFO];
                    out.number(1);
                    out.string(b"server-sig-algs");
                    out.string(b"ssh-ed25519,ecdsa-sha2-nistp256,rsa-sha2-256");
                    self.send(&out);
                }
            }
            5 => self.send(&[&[6][..], &packet[1..]].concat()),
            50 => self.login(&packet),
            61 => {
                assert_eq!(from.number().unwrap(), 2);
                let good = from.string().unwrap() == self.rules.password.as_bytes() && from.string().unwrap() == b"42";
                self.decide(good, false);
            }
            80 => if from.string().is_ok() && from.flag().unwrap() { self.send(&[82]) },
            90 => {
                assert_eq!(from.string().unwrap(), b"session");
                (self.theirs, self.room) = (from.number().unwrap(), from.number().unwrap() as usize);
                let mut out = vec![91];
                [self.theirs, 5, self.rules.window, self.rules.packet].into_iter().for_each(|number| out.number(number));
                self.send(&out);
            }
            93 => {
                from.number().unwrap();
                self.room += from.number().unwrap() as usize;
            }
            94 => {
                from.number().unwrap();
                let bytes = from.string().unwrap();
                assert!(bytes.len() <= self.rules.packet as usize);
                self.taken += bytes.len() as u32;
                assert!(self.taken <= self.rules.window, "Client schickt mehr als erlaubt");
                if self.taken > self.rules.window / 2 {
                    let mut out = vec![93];
                    out.number(self.theirs);
                    out.number(std::mem::take(&mut self.taken));
                    self.send(&out);
                }
                self.input(bytes);
            }
            96 => match &self.mode[..] {
                "eingabe" => {
                    let text = format!("{} {}\n", self.input.len(), crate::wire::base64(&<Sha256 as Hash>::of(&[&self.input])));
                    self.waiting.extend(text.bytes());
                    self.close = Some(0);
                }
                _ => self.close = self.close.or(Some(0)),
            },
            97 => self.closed = true,
            98 => {
                from.number().unwrap();
                let (name, answer) = (from.string().unwrap().to_vec(), from.flag().unwrap());
                let good = self.request(&name, from.clone());
                if answer {
                    let mut out = vec![if good { 99 } else { 100 }];
                    out.number(self.theirs);
                    self.send(&out);
                }
                if good && name == b"exec" {
                    let line = String::from_utf8(from.string().unwrap().into()).unwrap();
                    self.command(&line);
                }
            }
            99 | 100 => {}
            other => panic!("unerwartet: {other}"),
        }
    }
    fn decide(&mut self, good: bool, first: bool) {
        self.asked = false;
        if good && !(first && self.rules.both) {
            self.logged_in = true;
            return self.send(&[52]);
        }
        self.half |= good;
        let mut out = vec![51];
        out.string(if self.half { b"keyboard-interactive" } else { b"publickey,password,keyboard-interactive" });
        out.flag(good);
        self.send(&out);
    }
    fn login(&mut self, packet: &[u8]) {
        let mut from = Reader(&packet[1..]);
        self.user = from.text().unwrap();
        from.string().unwrap();
        match from.string().unwrap() {
            b"none" => {
                let mut out = vec![53];
                out.string("Willkommen\u{1b}[31m, das ist nur ein Test\n".as_bytes());
                out.string(b"");
                self.send(&out);
                self.decide(false, true);
            }
            b"password" => {
                from.flag().unwrap();
                let good = from.string().unwrap() == self.rules.password.as_bytes();
                self.decide(good, true);
            }
            b"keyboard-interactive" => {
                let mut out = vec![60];
                [&b"Anmeldung"[..], b"Zwei Fragen", b""].into_iter().for_each(|text| out.string(text));
                out.number(2);
                for (text, visible) in [("Kennwort: ", false), ("Wie viel ist 6 mal 7? ", true)] {
                    out.string(text.as_bytes());
                    out.flag(visible);
                }
                self.send(&out);
            }
            b"publickey" => {
                let (signed, algorithm, blob) = (from.flag().unwrap(), from.text().unwrap(), from.string().unwrap());
                let key = Public::read(blob).ok().filter(|key| self.rules.key.as_ref() == Some(key));
                match key {
                    Some(key) if signed => {
                        let end = packet.len() - from.0.len();
                        let mut message = vec![];
                        message.string(&self.session.unwrap());
                        message.raw(&packet[..end]);
                        let good = key.verify(&algorithm, &message, from.string().unwrap()).is_ok();
                        assert!(!matches!(key, Public::Rsa { .. }) || algorithm == keys::RSA_256);
                        self.decide(good, true);
                    }
                    Some(_) => {
                        let mut out = vec![60];
                        out.string(algorithm.as_bytes());
                        out.string(blob);
                        self.send(&out);
                    }
                    None => self.decide(false, true),
                }
            }
            _ => self.decide(false, true),
        }
    }
    fn request(&mut self, name: &[u8], mut from: Reader) -> bool {
        match name {
            b"pty-req" => self.pty = Some((from.text().unwrap(), from.number().unwrap(), from.number().unwrap())),
            b"window-change" => if let Some(pty) = &mut self.pty {
                (pty.1, pty.2) = (from.number().unwrap(), from.number().unwrap());
                let text = format!("[{} x {}]", pty.1, pty.2);
                self.waiting.extend(text.bytes());
            },
            b"shell" => {
                self.mode = "shell".into();
                self.waiting.extend(b"Hallo\r\n$ ");
            }
            b"exec" => {}
            b"subsystem" => self.mode = from.text().unwrap(),
            _ => return false,
        }
        true
    }
    fn command(&mut self, line: &str) {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        match word {
            "echo" => {
                self.waiting.extend(format!("{rest}\n").bytes());
                self.close = Some(0);
            }
            "fehler" => {
                self.waiting.extend(b"auf Ausgabe\n");
                let mut out = vec![95];
                out.number(self.theirs);
                out.number(1);
                out.string(b"auf Fehlerausgabe\n");
                self.send(&out);
                self.close = Some(rest.parse().unwrap());
            }
            "gross" => {
                self.waiting = (0..rest.parse::<usize>().unwrap()).map(|i| (i ^ i >> 8 ^ i >> 16) as u8).collect();
                self.close = Some(0);
            }
            "weg" => {
                self.waiting.extend(b"gleich weg\n");
                self.flush();
                self.closed = true;
            }
            _ => self.mode = word.into(),
        }
    }
    fn input(&mut self, bytes: &[u8]) {
        self.input.extend_from_slice(bytes);
        match &self.mode[..] {
            "shell" => for &byte in bytes {
                match byte {
                    b'\r' => self.waiting.extend(b"\r\n$ "),
                    3 => self.waiting.extend(b"^C\r\n$ "),
                    4 => self.close = Some(7),
                    byte => self.waiting.push(byte),
                }
            },
            "sftp" => while let Some(length) = self.input.first_chunk().map(|head| u32::from_be_bytes(*head) as usize).filter(|length| self.input.len() >= 4 + length) {
                let question: Vec<u8> = self.input.drain(..4 + length).skip(4).collect();
                let answer = self.sftp(&question);
                self.waiting.number(answer.len() as u32);
                self.waiting.extend(answer);
            },
            _ => {}
        }
    }
    fn sftp(&mut self, question: &[u8]) -> Vec<u8> {
        let mut from = Reader(&question[1..]);
        let number = from.number().unwrap();
        let answer = |kind: u8| {
            let mut out = vec![kind];
            out.number(number);
            out
        };
        let status = |code: u32| {
            let mut out = answer(101);
            out.number(code);
            out.string(b"");
            out.string(b"");
            out
        };
        fn attributes(out: &mut Vec<u8>, node: &Node) {
            out.number(1 | 4 | 8);
            out.long(if let Node::File(bytes) = node { bytes.len() as u64 } else { 0 });
            out.number(if let Node::File(_) = node { 0o100644 } else { 0o40755 });
            out.number(1_700_000_000);
            out.number(1_700_000_000);
        }
        let clean = |path: &[u8]| String::from_utf8(path.into()).unwrap().trim_start_matches("./").trim_end_matches('/').trim_start_matches('.').to_string();
        if question[0] == 1 {
            return vec![2, 0, 0, 0, 3];
        }
        let first = from.string().unwrap();
        let handle = first.try_into().ok().map(u32::from_be_bytes);
        let open = |handles: &mut BTreeMap<u32, (String, bool)>, path: String| {
            let new = handles.keys().last().map_or(1, |last| last + 1);
            handles.insert(new, (path, false));
            let mut out = answer(102);
            out.string(&new.to_be_bytes());
            out
        };
        match question[0] {
            3 => {
                let (path, flags) = (clean(first), from.number().unwrap());
                let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
                if flags & 8 != 0 {
                    if self.files.get(parent) != Some(&Node::Folder) || self.files.get(&path) == Some(&Node::Folder) {
                        return status(4);
                    }
                    self.files.insert(path.clone(), Node::File(vec![]));
                }
                if let Some(Node::File(_)) = self.files.get(&path) { open(&mut self.handles, path) } else { status(2) }
            }
            4 => status(if self.handles.remove(&handle.unwrap()).is_some() { 0 } else { 4 }),
            5 => {
                let (at, length) = (from.long().unwrap() as usize, from.number().unwrap() as usize);
                let Node::File(bytes) = &self.files[&self.handles[&handle.unwrap()].0] else { return status(4) };
                if at >= bytes.len() {
                    return status(1);
                }
                let mut out = answer(103);
                out.string(&bytes[at..(at + length.min(self.rules.piece)).min(bytes.len())]);
                out
            }
            6 => {
                let (at, new) = (from.long().unwrap() as usize, from.string().unwrap());
                let Some(Node::File(bytes)) = self.files.get_mut(&self.handles[&handle.unwrap()].0) else { return status(4) };
                bytes.resize(bytes.len().max(at + new.len()), 0);
                bytes[at..at + new.len()].copy_from_slice(new);
                status(0)
            }
            10 => status(0),
            11 => {
                let path = clean(first);
                if self.files.get(&path) == Some(&Node::Folder) { open(&mut self.handles, path) } else { status(2) }
            }
            12 => {
                let (path, done) = self.handles.get_mut(&handle.unwrap()).unwrap();
                if std::mem::replace(done, true) {
                    return status(1);
                }
                let start = if path.is_empty() { String::new() } else { format!("{path}/") };
                let mut found = vec![(".".to_string(), Node::Folder), ("..".to_string(), Node::Folder)];
                found.extend(self.files.iter().filter_map(|(name, node)| Some((name.strip_prefix(&start)?.to_string(), node.clone())))
                    .filter(|(name, _)| !name.is_empty() && !name.contains('/')).map(|(name, node)| (name.replace('|', "/"), node)));
                let mut out = answer(104);
                out.number(found.len() as u32);
                for (name, node) in found {
                    out.string(name.as_bytes());
                    out.string(b"-rw-r--r-- wer auch immer");
                    attributes(&mut out, &node);
                }
                out
            }
            14 => {
                let path = clean(first);
                if self.files.contains_key(&path) {
                    return status(4);
                }
                self.files.insert(path, Node::Folder);
                status(0)
            }
            17 => match self.files.get(&clean(first)) {
                Some(node) => {
                    let mut out = answer(105);
                    attributes(&mut out, node);
                    out
                }
                None => status(2),
            },
            _ => status(8),
        }
    }
    /// Schickt Ausgabe, soweit das Fenster reicht.
    pub fn flush(&mut self) {
        if self.busy || !self.logged_in {
            return;
        }
        let mut at = 0;
        while at < self.waiting.len() && self.room > 0 {
            let count = (self.waiting.len() - at).min(self.room).min(32768);
            let mut out = vec![94];
            out.number(self.theirs);
            out.string(&self.waiting[at..at + count]);
            self.send(&out);
            self.room -= count;
            at += count;
        }
        self.waiting.drain(..at);
        if let Some(code) = self.close.filter(|_| self.waiting.is_empty() && !self.closed) {
            let mut out = vec![96];
            out.number(self.theirs);
            self.send(&out);
            let mut out = vec![98];
            out.number(self.theirs);
            out.string(b"exit-status");
            out.flag(false);
            out.number(code);
            self.send(&out);
            let mut out = vec![97];
            out.number(self.theirs);
            self.send(&out);
            self.close = None;
            self.mode.clear();
        }
    }
}
