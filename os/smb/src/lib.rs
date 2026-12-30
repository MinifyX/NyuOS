// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien auf einem anderen Rechner über SMB 2.1 bis 3.1.1 (MS-SMB2). SMB 1 gibt es nicht, auch nicht zum Aushandeln.
//!
//! Die Kiste kennt weder Netz noch Uhr: Bytes gehen über [`Wire`], Zufall und Zeit kommen von außen. Jede Nachricht nach der Anmeldung ist
//! unterschrieben, ab SMB 3 verschlüsselt, wenn der Server es kann. Als Gast oder ohne Namen meldet sie nie an, denn dafür gibt es keinen
//! Schlüssel. Was der Server schickt, gilt als fremd: Es wird geprüft, bevor es jemand benutzt.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod bytes;
mod ntlm;
mod rpc;
mod seal;
#[cfg(test)]
mod tests;

use alloc::{format, string::String, vec, vec::Vec};
use bytes::{put, units, utf16, View};
use krypto::{aes::Aes, hash::{Hash, Sha512}, Secret};
pub use rpc::Share;
use seal::{derive, Cipher, Sealer, Signer};

pub const PORT: u16 = 445;
/// So viel geht höchstens auf einmal hin oder her.
const MOST: u32 = 1 << 20;
/// Mehr als das und ein wenig Drumherum schickt kein Server, der sich an unsere Fragen hält.
const LONGEST: usize = MOST as usize + 0x1_0000;
const HEAD: usize = 64;

/// Status von Windows, die hier etwas bedeuten
pub mod status {
    pub const PENDING: u32 = 0x103;
    pub const BUFFER_OVERFLOW: u32 = 0x8000_0005;
    pub const NO_MORE_FILES: u32 = 0x8000_0006;
    pub const MORE_PROCESSING: u32 = 0xc000_0016;
    pub const END_OF_FILE: u32 = 0xc000_0011;
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Error {
    /// Die Verbindung ist weg oder der Server antwortet nicht mehr.
    Lost,
    /// Der Server sagt etwas, das keinen Sinn ergibt.
    Protocol,
    /// Eine Prüfsumme stimmt nicht: Jemand hat unterwegs etwas verändert.
    Forged,
    /// Der Server kann nur SMB 1 oder nichts, was wir auch können.
    Old,
    /// Er lässt uns nur als Gast hinein, also ohne Schutz.
    Guest,
    /// Seine Antwort, ein Status von Windows
    Status(u32),
}
impl Error {
    /// Danach ist mit dieser Verbindung nichts mehr anzufangen.
    pub fn is_final(self) -> bool {
        !matches!(self, Error::Status(_))
    }
}
/// Eine Verbindung zum Server. `false`: Sie ist weg oder es dauert zu lange.
pub trait Wire {
    fn send(&mut self, bytes: &[u8]) -> bool;
    /// Füllt `into` ganz.
    fn receive(&mut self, into: &mut [u8]) -> bool;
}
pub struct Login<'a> {
    pub user: &'a str,
    /// Leer für ein Konto des Servers selbst
    pub domain: &'a str,
    pub password: &'a str,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct File {
    id: [u8; 16],
    tree: u32,
}
/// Wie bei `NtCreateFile`, SMB hat die Werte von dort übernommen.
#[derive(Clone, Copy)]
pub struct Open {
    pub access: u32,
    pub attributes: u32,
    pub share: u32,
    pub disposition: u32,
    pub options: u32,
}
/// Zeiten in 100 ns seit 1601: angelegt, zuletzt gelesen, geschrieben, irgendetwas geändert
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Info {
    pub times: [u64; 4],
    pub allocated: u64,
    pub size: u64,
    pub attributes: u32,
}
pub struct Opened {
    pub file: File,
    /// Was geschah: geöffnet, angelegt, überschrieben
    pub action: u32,
    pub info: Info,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Found {
    pub name: Vec<u16>,
    pub info: Info,
}

#[repr(u16)]
#[derive(Clone, Copy, PartialEq)]
enum Command {
    Negotiate, Setup, Logoff, Tree, Leave, Create, Close, Flush, Read, Write, Lock, Control, List = 14, Query = 16, Set,
}
struct Answer {
    status: u32,
    /// Ganze Nachricht. Stellen darin zählen vom Kopf an, der Inhalt beginnt bei `HEAD`.
    bytes: Vec<u8>,
}
impl Answer {
    fn view(&self) -> View<'_> {
        View(&self.bytes)
    }
    /// Der Teil, dessen Stelle und Länge in der Antwort stehen
    fn part(&self, at: usize, length: usize) -> Result<&[u8], Error> {
        if length == 0 { Ok(&[]) } else { self.view().part(at, length) }
    }
    fn fine(self) -> Result<Self, Error> {
        if self.status == 0 { Ok(self) } else { Err(Error::Status(self.status)) }
    }
}

pub struct Client<W: Wire> {
    wire: W,
    server: String,
    dialect: u16,
    message: u64,
    /// So viele Nachrichten dürfen wir noch schicken. Eine große zählt mehrfach.
    credits: u32,
    session: u64,
    most: [u32; 3],
    signer: Option<Signer>,
    sealer: Option<Sealer>,
    large: bool,
    trees: Vec<(String, u32, u32)>,
}
impl<W: Wire> Client<W> {
    /// Handelt aus, was beide können, und meldet an. `random` füllt mit Zufall, `time` ist die Uhr in 100 ns seit 1601.
    pub fn connect(wire: W, server: &str, login: &Login, time: u64, random: &mut dyn FnMut(&mut [u8])) -> Result<Self, Error> {
        let mut client = Client { wire, server: server.into(), dialect: 0, message: 0, credits: 1, session: 0, most: [0; 3], signer: None, sealer: None, large: false, trees: Vec::new() };
        let mut id = [0; 16];
        random(&mut id);
        let mut salt = [0; 32];
        random(&mut salt);
        // Jede Fassung, die wir können, dazu für 3.1.1 die Prüfsumme und die Verschlüsselungen
        const DIALECTS: [u16; 4] = [0x210, 0x300, 0x302, 0x311];
        const CAPABILITIES: u32 = 0x44; // große Nachrichten, Verschlüsseln
        const SIGNING: u16 = 3; // können wir und verlangen wir
        let mut body = vec![0; 36];
        put(&mut body, 0, &36u16.to_le_bytes());
        put(&mut body, 2, &(DIALECTS.len() as u16).to_le_bytes());
        put(&mut body, 4, &SIGNING.to_le_bytes());
        put(&mut body, 8, &CAPABILITIES.to_le_bytes());
        put(&mut body, 12, &id);
        body.extend(DIALECTS.iter().flat_map(|dialect| dialect.to_le_bytes()));
        body.resize(body.len().next_multiple_of(8), 0);
        let place = (HEAD + body.len()) as u32;
        put(&mut body, 28, &place.to_le_bytes());
        put(&mut body, 32, &2u16.to_le_bytes());
        let hash = [&[1, 0, 32, 0, 1, 0][..], &salt].concat();
        let ciphers: Vec<u8> = [Cipher::ALL.len() as u16].into_iter().chain(Cipher::ALL.map(|cipher| cipher as u16)).flat_map(u16::to_le_bytes).collect();
        for (kind, data) in [(1u16, hash), (2, ciphers)] {
            body.resize(body.len().next_multiple_of(8), 0);
            body.extend(kind.to_le_bytes().into_iter().chain((data.len() as u16).to_le_bytes()).chain([0; 4]));
            body.extend(data);
        }
        let mut sum = [0; 64];
        let (sent, answer) = client.exchange(Command::Negotiate, 0, body, 0)?;
        let answer = match answer.status {
            0 => answer,
            _ => return Err(Error::Old), // STATUS_NOT_SUPPORTED: keine gemeinsame Fassung
        };
        let view = answer.view();
        let (dialect, theirs) = (view.u16(HEAD + 4)?, view.u32(HEAD + 24)?);
        if !DIALECTS.contains(&dialect) {
            return Err(Error::Old);
        }
        client.dialect = dialect;
        client.large = theirs & 4 != 0;
        client.most = [view.u32(HEAD + 28)?, view.u32(HEAD + 32)?, view.u32(HEAD + 36)?].map(|most| most.clamp(0x1000, MOST));
        let mut cipher = (matches!(dialect, 0x300 | 0x302) && theirs & 0x40 != 0).then_some(Cipher::Ccm128);
        if dialect == 0x311 {
            (sum, cipher) = Self::agreed(&answer)?;
            sum = Sha512::of(&[&Sha512::of(&[&sum, &sent]), &answer.bytes]);
        }
        let wanted = (id, SIGNING, CAPABILITIES, DIALECTS);
        let seen = (view.id(HEAD + 8)?, view.u16(HEAD + 2)?, theirs);

        let first = ntlm::hello();
        let mut token = ntlm::pack_first(&first);
        let mut fresh = ntlm::Fresh { challenge: [0; 8], key: [0; 16], time };
        random(&mut fresh.challenge);
        random(&mut fresh.key);
        let mut key = None;
        let last = loop {
            let mut body = vec![0; 24];
            put(&mut body, 0, &25u16.to_le_bytes());
            body[3] = SIGNING as u8;
            put(&mut body, 12, &((HEAD + 24) as u16).to_le_bytes());
            put(&mut body, 14, &(token.len() as u16).to_le_bytes());
            body.extend(&token);
            let (sent, answer) = client.exchange(Command::Setup, 0, body, 0)?;
            if dialect == 0x311 {
                sum = Sha512::of(&[&sum, &sent]);
            }
            match (answer.status, &key) {
                (status::MORE_PROCESSING, None) => {
                    let view = answer.view();
                    client.session = view.u64(40)?;
                    let question = ntlm::unpack(answer.part(view.u16(HEAD + 4)?.into(), view.u16(HEAD + 6)?.into())?)?;
                    let (message, new) = ntlm::answer(login, server, &first, question, &fresh)?;
                    token = ntlm::pack_next(&message);
                    key = Some(new);
                    if dialect == 0x311 {
                        sum = Sha512::of(&[&sum, &answer.bytes]);
                    }
                }
                (0, Some(_)) => break answer,
                (0, None) | (status::MORE_PROCESSING, _) => return Err(Error::Protocol),
                (status, _) => return Err(Error::Status(status)),
            }
        };
        krypto::wipe(&mut fresh.key);
        // Als Gast oder ohne Namen kennt der Server keinen gemeinsamen Schlüssel.
        if last.view().u16(HEAD + 2)? & 3 != 0 {
            return Err(Error::Guest);
        }
        let key: Secret = key.ok_or(Error::Protocol)?;
        let context = (dialect == 0x311).then_some(&sum[..]);
        let signer = match dialect {
            0x210 => Signer::Hmac(key.clone()),
            0x311 => Signer::Cmac(Aes::new(&derive(&key, b"SMBSigningKey\0", &sum, 16))),
            _ => Signer::Cmac(Aes::new(&derive(&key, b"SMB2AESCMAC\0", b"SmbSign\0", 16))),
        };
        // Hier zeigt der Server, dass er das Kennwort auch kennt.
        if !signer.fits(&last.bytes) {
            return Err(Error::Forged);
        }
        client.signer = Some(signer);
        client.sealer = cipher.map(|cipher| Sealer::new(cipher, &key, context, client.session));
        if dialect != 0x311 {
            client.check_agreement(wanted, seen)?;
        }
        Ok(client)
    }
    /// Was der Server bei SMB 3.1.1 dazu schreibt: Prüfsumme und Verschlüsselung
    fn agreed(answer: &Answer) -> Result<([u8; 64], Option<Cipher>), Error> {
        let view = answer.view();
        let (mut at, mut cipher, mut hash) = (view.u32(HEAD + 60)? as usize, None, false);
        for _ in 0..view.u16(HEAD + 6)? {
            let (kind, length) = (view.u16(at)?, usize::from(view.u16(at + 2)?));
            let data = View(view.part(at + 8, length)?);
            match kind {
                1 => hash = data.u16(0)? == 1 && data.u16(4)? == 1,
                2 if data.u16(0)? == 1 => {
                    let chosen = data.u16(2)?;
                    cipher = Cipher::ALL.into_iter().find(|&cipher| cipher as u16 == chosen); // 0: keine
                }
                2 => return Err(Error::Protocol),
                _ => {}
            }
            at = (at + 8 + length).next_multiple_of(8);
        }
        if hash { Ok(([0; 64], cipher)) } else { Err(Error::Protocol) }
    }
    /// Vor 3.1.1 ging das Aushandeln ungeschützt hin und her. Der Server bestätigt es jetzt noch einmal, sonst hätte uns jemand unterwegs
    /// eine ältere Fassung oder keine Verschlüsselung unterschieben können.
    fn check_agreement(&mut self, (id, signing, own, dialects): ([u8; 16], u16, u32, [u16; 4]), (server, security, theirs): ([u8; 16], u16, u32)) -> Result<(), Error> {
        let tree = self.tree("IPC$")?;
        let mut data = [&own.to_le_bytes()[..], &id, &signing.to_le_bytes(), &(dialects.len() as u16).to_le_bytes()].concat();
        data.extend(dialects.iter().flat_map(|dialect| dialect.to_le_bytes()));
        match self.control(File { id: [0xff; 16], tree }, 0x14_0204, &data, 24) {
            Ok((_, answer)) => {
                let view = View(&answer);
                let same = view.u32(0)? == theirs && view.id(4)? == server && view.u16(20)? == security && view.u16(22)? == self.dialect;
                if same { Ok(()) } else { Err(Error::Forged) }
            }
            // Ältere Server kennen die Frage nicht. Auch das Nein ist unterschrieben.
            Err(Error::Status(_)) if self.dialect == 0x210 => Ok(()),
            Err(Error::Status(_)) => Err(Error::Forged),
            Err(error) => Err(error),
        }
    }
    pub fn dialect(&self) -> u16 {
        self.dialect
    }
    pub fn is_sealed(&self) -> bool {
        self.sealer.is_some()
    }
    /// Die Leitung, etwa um ihr eine neue Frist zu geben
    pub fn wire(&mut self) -> &mut W {
        &mut self.wire
    }

    /// Schickt einen Auftrag und wartet auf die Antwort. `size`: So viele Bytes gehen dabei hin oder her. Liefert auch, was hinausging.
    fn exchange(&mut self, command: Command, tree: u32, body: Vec<u8>, size: u32) -> Result<(Vec<u8>, Answer), Error> {
        let charge = if self.large { size.max(1).div_ceil(0x1_0000) } else { 1 };
        if self.credits < charge {
            return Err(Error::Protocol); // Darauf achtet `room`, und eine bleibt immer.
        }
        let number = self.message;
        self.message += u64::from(charge);
        self.credits -= charge;
        let mut message = vec![0; HEAD];
        put(&mut message, 0, &[0xfe, b'S', b'M', b'B', HEAD as u8, 0]);
        put(&mut message, 6, &(if self.dialect == 0 { 0 } else { charge as u16 }).to_le_bytes());
        put(&mut message, 12, &(command as u16).to_le_bytes());
        put(&mut message, 14, &(charge as u16 + 32).to_le_bytes());
        put(&mut message, 24, &number.to_le_bytes());
        put(&mut message, 36, &tree.to_le_bytes());
        put(&mut message, 40, &self.session.to_le_bytes());
        message.extend(body);
        let sent = match (&mut self.sealer, &self.signer) {
            (Some(sealer), _) => sealer.seal(message),
            (None, Some(signer)) => {
                message[16] |= 8;
                signer.sign(&mut message);
                message
            }
            (None, None) => message,
        };
        if !self.wire.send(&[&(sent.len() as u32).to_be_bytes()[..], &sent].concat()) {
            return Err(Error::Lost);
        }
        loop {
            let mut length = [0; 4];
            if !self.wire.receive(&mut length) {
                return Err(Error::Lost);
            }
            let length = u32::from_be_bytes(length) as usize;
            if !(HEAD..=LONGEST).contains(&length) {
                return Err(Error::Protocol);
            }
            let mut bytes = vec![0; length];
            if !self.wire.receive(&mut bytes) {
                return Err(Error::Lost);
            }
            if let Some(sealer) = &self.sealer {
                bytes = sealer.open(bytes)?;
            }
            let view = View(&bytes);
            if view.part(0, 4)? != [0xfe, b'S', b'M', b'B'] || view.u16(4)? != HEAD as u16 || view.u32(16)? & 1 == 0 || view.u32(20)? != 0 {
                return Err(Error::Protocol);
            }
            let (status, answered) = (view.u32(8)?, view.u64(24)?);
            if answered == u64::MAX {
                continue; // Der Server nimmt eine Zusage zurück, um die wir nie gebeten haben.
            }
            if answered != number || view.u16(12)? != command as u16 {
                return Err(Error::Protocol);
            }
            // „Dauert noch“ ist nie unterschrieben. Es ändert auch nichts, außer was wir noch schicken dürfen.
            let waits = status == status::PENDING && view.u32(16)? & 2 != 0;
            if self.sealer.is_none() && !waits && self.signer.as_ref().is_some_and(|signer| !signer.fits(&bytes)) {
                return Err(Error::Forged);
            }
            self.credits = (self.credits + u32::from(view.u16(14)?)).min(0x2000);
            if !waits {
                if self.credits == 0 {
                    return Err(Error::Protocol); // Damit ginge nichts mehr.
                }
                return Ok((sent, Answer { status, bytes }));
            }
        }
    }
    fn ask(&mut self, command: Command, tree: u32, body: Vec<u8>, size: u32) -> Result<Answer, Error> {
        self.exchange(command, tree, body, size)?.1.fine()
    }
    /// So viel darf gerade auf einmal hin oder her.
    fn room(&self, most: u32) -> u32 {
        if self.large { most.min(self.credits.saturating_mul(0x1_0000)) } else { most.min(0x1_0000) }
    }

    /// Betritt eine Freigabe. Beim zweiten Mal ist sie noch offen.
    pub fn tree(&mut self, share: &str) -> Result<u32, Error> {
        if let Some((_, tree, _)) = self.trees.iter().find(|(name, ..)| name.eq_ignore_ascii_case(share)) {
            return Ok(*tree);
        }
        let path = utf16(&format!(r"\\{}\{share}", self.server));
        let mut body = vec![0; 8];
        put(&mut body, 0, &9u16.to_le_bytes());
        put(&mut body, 4, &((HEAD + 8) as u16).to_le_bytes());
        put(&mut body, 6, &(u16::try_from(path.len()).map_err(|_| Error::Protocol)?).to_le_bytes());
        body.extend(path);
        let answer = self.ask(Command::Tree, 0, body, 0)?;
        let tree = answer.view().u32(36)?;
        // 2 ist eine Pipe, 3 ein Drucker.
        if (answer.view().u8(HEAD + 2)? != 1) != share.eq_ignore_ascii_case("IPC$") {
            return Err(Error::Status(0xc000_00cb)); // STATUS_BAD_DEVICE_TYPE
        }
        self.trees.push((share.into(), tree, answer.view().u32(HEAD + 12)?));
        Ok(tree)
    }
    /// Darf man in dieser Freigabe schreiben? Das sagt der Server beim Betreten. Für einzelne Ordner darin kann noch weniger gelten.
    pub fn can_write(&mut self, share: &str) -> Result<bool, Error> {
        let tree = self.tree(share)?;
        Ok(self.trees.iter().any(|one| one.1 == tree && one.2 & 2 != 0)) // FILE_WRITE_DATA, FILE_ADD_FILE
    }
    pub fn leave(&mut self, share: &str) -> Result<(), Error> {
        let Some(at) = self.trees.iter().position(|(name, ..)| name.eq_ignore_ascii_case(share)) else { return Ok(()) };
        let (_, tree, _) = self.trees.remove(at);
        self.ask(Command::Leave, tree, vec![4, 0, 0, 0], 0).map(drop)
    }
    pub fn logoff(&mut self) -> Result<(), Error> {
        self.ask(Command::Logoff, 0, vec![4, 0, 0, 0], 0).map(drop)
    }

    /// `path` ab der Freigabe, ohne Schrägstrich am Anfang. Leer ist sie selbst.
    pub fn open(&mut self, tree: u32, path: &[u16], open: &Open) -> Result<Opened, Error> {
        let name = units(path);
        let mut body = vec![0; 56];
        put(&mut body, 0, &57u16.to_le_bytes());
        put(&mut body, 4, &2u32.to_le_bytes()); // Der Server darf in unserem Namen handeln, aber nur bei sich.
        for (at, value) in [(24, open.access), (28, open.attributes), (32, open.share), (36, open.disposition), (40, open.options)] {
            put(&mut body, at, &value.to_le_bytes());
        }
        put(&mut body, 44, &((HEAD + 56) as u16).to_le_bytes());
        put(&mut body, 46, &(u16::try_from(name.len()).map_err(|_| Error::Status(0xc000_0106))?).to_le_bytes());
        body.extend(name);
        body.resize(body.len().max(57), 0);
        let answer = self.ask(Command::Create, tree, body, 0)?;
        let view = answer.view();
        let mut info = Info { allocated: view.u64(HEAD + 40)?, size: view.u64(HEAD + 48)?, attributes: view.u32(HEAD + 56)?, ..Info::default() };
        for (at, time) in info.times.iter_mut().enumerate() {
            *time = view.u64(HEAD + 8 + 8 * at)?;
        }
        Ok(Opened { file: File { id: view.id(HEAD + 64)?, tree }, action: view.u32(HEAD + 4)?, info })
    }
    /// Ein Auftrag, in dem außer der Datei nichts steht
    fn plain(&mut self, command: Command, file: File) -> Result<(), Error> {
        let mut body = vec![24, 0, 0, 0, 0, 0, 0, 0];
        body.extend(file.id);
        self.ask(command, file.tree, body, 0).map(drop)
    }
    pub fn close(&mut self, file: File) -> Result<(), Error> {
        self.plain(Command::Close, file)
    }
    pub fn flush(&mut self, file: File) -> Result<(), Error> {
        self.plain(Command::Flush, file)
    }
    /// Höchstens `length` Bytes ab `offset`. Am Ende sind es weniger, dahinter keine.
    pub fn read(&mut self, file: File, offset: u64, length: u32) -> Result<Vec<u8>, Error> {
        let length = length.min(self.room(self.most[1]));
        let mut body = vec![0; 49];
        put(&mut body, 0, &[49, 0, 0x50]);
        put(&mut body, 4, &length.to_le_bytes());
        put(&mut body, 8, &offset.to_le_bytes());
        put(&mut body, 16, &file.id);
        let answer = match self.ask(Command::Read, file.tree, body, length) {
            Err(Error::Status(status::END_OF_FILE)) => return Ok(Vec::new()),
            // Aus einer Pipe kommt der Rest beim nächsten Mal.
            Err(Error::Status(status)) => return Err(Error::Status(status)),
            other => other?,
        };
        let (at, count) = (answer.view().u8(HEAD + 2)?, answer.view().u32(HEAD + 4)?);
        if count > length {
            return Err(Error::Protocol);
        }
        let Answer { mut bytes, .. } = answer;
        let (at, count) = (usize::from(at), count as usize);
        if count > 0 && (at < HEAD || at + count > bytes.len()) {
            return Err(Error::Protocol);
        }
        bytes.truncate(at + count);
        bytes.drain(..at.min(bytes.len()));
        Ok(bytes)
    }
    /// Schreibt höchstens so viel, wie auf einmal geht, und liefert, wie viel es war.
    pub fn write(&mut self, file: File, offset: u64, bytes: &[u8]) -> Result<u32, Error> {
        let length = (bytes.len().min(MOST as usize) as u32).min(self.room(self.most[2]));
        let mut body = vec![0; 48];
        put(&mut body, 0, &49u16.to_le_bytes());
        put(&mut body, 2, &((HEAD + 48) as u16).to_le_bytes());
        put(&mut body, 4, &length.to_le_bytes());
        put(&mut body, 8, &offset.to_le_bytes());
        put(&mut body, 16, &file.id);
        body.extend(&bytes[..length as usize]);
        let count = self.ask(Command::Write, file.tree, body, length)?.view().u32(HEAD + 4)?;
        if count > length || count == 0 && length > 0 { Err(Error::Protocol) } else { Ok(count) }
    }
    /// Die nächsten Einträge eines Ordners, leer am Ende. `.` und `..` sind dabei, wenn der Server sie nennt.
    pub fn list(&mut self, file: File, restart: bool) -> Result<Vec<Found>, Error> {
        // Ein Server, der nur Unbrauchbares nennt, hält uns nicht ewig auf.
        for turn in 0..64 {
            let found = self.list_some(file, restart && turn == 0)?;
            if found.as_ref().is_none_or(|found| !found.is_empty()) {
                return Ok(found.unwrap_or_default());
            }
        }
        Err(Error::Protocol)
    }
    fn list_some(&mut self, file: File, restart: bool) -> Result<Option<Vec<Found>>, Error> {
        let length = self.room(self.most[0]).min(0x1_0000);
        let mut body = vec![0; 32];
        put(&mut body, 0, &[33, 0, 1, restart.into()]); // FileDirectoryInformation
        put(&mut body, 8, &file.id);
        put(&mut body, 24, &((HEAD + 32) as u16).to_le_bytes());
        put(&mut body, 26, &2u16.to_le_bytes());
        put(&mut body, 28, &length.to_le_bytes());
        body.extend(utf16("*"));
        let answer = match self.ask(Command::List, file.tree, body, length) {
            Err(Error::Status(status::NO_MORE_FILES)) => return Ok(None),
            other => other?,
        };
        let data = View(answer.part(answer.view().u16(HEAD + 2)?.into(), answer.view().u32(HEAD + 4)? as usize)?);
        let (mut found, mut at) = (Vec::new(), 0);
        while !data.0.is_empty() {
            let mut info = Info { size: data.u64(at + 40)?, allocated: data.u64(at + 48)?, attributes: data.u32(at + 56)?, ..Info::default() };
            for (i, time) in info.times.iter_mut().enumerate() {
                *time = data.u64(at + 8 + 8 * i)?;
            }
            let name = data.text(at + 64, data.u32(at + 60)? as usize)?;
            // Ein Name mit Schrägstrich führte aus dem Ordner hinaus.
            if !name.is_empty() && !name.iter().any(|&unit| matches!(unit, 0 | 0x2f | 0x5c)) {
                found.push(Found { name, info });
            }
            match data.u32(at)? as usize {
                0 => break,
                next if next < 64 => return Err(Error::Protocol),
                next => at += next,
            }
        }
        Ok(Some(found))
    }
    fn query(&mut self, file: File, kind: u8, class: u8, length: u32) -> Result<Vec<u8>, Error> {
        let mut body = vec![0; 41];
        put(&mut body, 0, &[41, 0, kind, class]);
        put(&mut body, 4, &length.to_le_bytes());
        put(&mut body, 24, &file.id);
        let answer = match self.exchange(Command::Query, file.tree, body, length)?.1 {
            // Der Anfang ist trotzdem da, mehr wollten wir nicht.
            Answer { status: status::BUFFER_OVERFLOW, bytes } => Answer { status: 0, bytes },
            other => other.fine()?,
        };
        let view = answer.view();
        answer.part(view.u16(HEAD + 2)?.into(), view.u32(HEAD + 4)? as usize).map(<[u8]>::to_vec)
    }
    pub fn info(&mut self, file: File) -> Result<Info, Error> {
        let data = self.query(file, 1, 34, 56)?; // FileNetworkOpenInformation
        let view = View(&data);
        Ok(Info { times: [view.u64(0)?, view.u64(8)?, view.u64(16)?, view.u64(24)?], allocated: view.u64(32)?, size: view.u64(40)?, attributes: view.u32(48)? })
    }
    /// Einheiten im Ganzen und frei, Sektoren je Einheit, Bytes je Sektor
    pub fn space(&mut self, file: File) -> Result<(u64, u64, u32, u32), Error> {
        let data = self.query(file, 2, 3, 24)?;
        let view = View(&data);
        Ok((view.u64(0)?, view.u64(8)?, view.u32(16)?, view.u32(20)?))
    }
    /// Seriennummer und Name des Datenträgers dahinter
    pub fn label(&mut self, file: File) -> Result<(u32, Vec<u16>), Error> {
        let data = self.query(file, 2, 1, 0x200)?;
        let view = View(&data);
        Ok((view.u32(8)?, view.text(18, view.u32(12)? as usize)?))
    }
    fn set(&mut self, file: File, class: u8, data: &[u8]) -> Result<(), Error> {
        let mut body = vec![0; 32];
        put(&mut body, 0, &[33, 0, 1, class]);
        put(&mut body, 4, &(data.len() as u32).to_le_bytes());
        put(&mut body, 8, &((HEAD + 32) as u16).to_le_bytes());
        put(&mut body, 16, &file.id);
        body.extend(data);
        self.ask(Command::Set, file.tree, body, data.len() as u32).map(drop)
    }
    /// Zeiten und Merkmale, 0 lässt etwas, wie es ist.
    pub fn change(&mut self, file: File, times: [u64; 4], attributes: u32) -> Result<(), Error> {
        let mut data: Vec<u8> = times.iter().flat_map(|time| time.to_le_bytes()).collect();
        data.extend(u64::from(attributes).to_le_bytes());
        self.set(file, 4, &data)
    }
    /// Neuer Pfad ab der Freigabe
    pub fn rename(&mut self, file: File, to: &[u16], replace: bool) -> Result<(), Error> {
        let name = units(to);
        let mut data = vec![0; 20];
        data[0] = replace.into();
        put(&mut data, 16, &(name.len() as u32).to_le_bytes());
        data.extend(name);
        data.resize(data.len().max(24), 0);
        self.set(file, 10, &data)
    }
    /// Weg ist es erst, wenn alle es geschlossen haben.
    pub fn set_delete(&mut self, file: File, delete: bool) -> Result<(), Error> {
        self.set(file, 13, &[delete.into()])
    }
    pub fn set_size(&mut self, file: File, size: u64) -> Result<(), Error> {
        self.set(file, 20, &size.to_le_bytes())
    }
    /// `None` gibt die Stelle wieder frei. Sonst: allein für uns oder nur gegen das Schreiben. Ist sie besetzt, kommt gleich ein Nein.
    pub fn lock(&mut self, file: File, start: u64, length: u64, alone: Option<bool>) -> Result<(), Error> {
        let flags: u32 = match alone { None => 4, Some(false) => 0x11, Some(true) => 0x12 };
        let mut body = vec![0; 48];
        put(&mut body, 0, &[48, 0, 1, 0]);
        put(&mut body, 8, &file.id);
        put(&mut body, 24, &start.to_le_bytes());
        put(&mut body, 32, &length.to_le_bytes());
        put(&mut body, 40, &flags.to_le_bytes());
        self.ask(Command::Lock, file.tree, body, 0).map(drop)
    }
    /// Schickt der Freigabe oder einer Pipe einen Befehl mit Daten. `true`: Es käme noch mehr.
    fn control(&mut self, file: File, code: u32, data: &[u8], most: u32) -> Result<(bool, Vec<u8>), Error> {
        let mut body = vec![0; 56];
        put(&mut body, 0, &57u16.to_le_bytes());
        put(&mut body, 4, &code.to_le_bytes());
        put(&mut body, 8, &file.id);
        put(&mut body, 24, &((HEAD + 56) as u32).to_le_bytes());
        put(&mut body, 28, &(data.len() as u32).to_le_bytes());
        put(&mut body, 44, &most.to_le_bytes());
        put(&mut body, 48, &1u32.to_le_bytes());
        body.extend(data);
        let (_, answer) = self.exchange(Command::Control, file.tree, body, most.max(data.len() as u32))?;
        let more = answer.status == status::BUFFER_OVERFLOW;
        let answer = if more { answer } else { answer.fine()? };
        let view = answer.view();
        Ok((more, answer.part(view.u32(HEAD + 32)? as usize, view.u32(HEAD + 36)? as usize)?.to_vec()))
    }
}
