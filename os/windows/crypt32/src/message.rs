// SPDX-License-Identifier: GPL-2.0-or-later
//! Unterschriebene Nachrichten nach PKCS #7: aus Dateien holen, zerlegen und prüfen. Selbst schreiben kann das hier noch keine.
use crate::{answer, cert::{algorithm, bytes_of, issued, reversed, same_number, Body, Context, Parts, INFO}, encode, fail, layout::{give, oid_text, Out, W}, store::Store,
    sys::File, INVALID, PKCS7, X509};
use alloc::{boxed::Box, vec::Vec};

use client::Mutex;
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use krypto::{hash::{Hash, Sha256, Sha384, Sha512}, old::Sha1};
use nt::Word;
use ordner::zip::Source;
use zert::{der::*, Kind, Layout};

const SET: u8 = 0x31;
const SIGNED: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 7, 2];
const MESSAGE_ERROR: u32 = 0x8009_1001;
const BAD_TYPE: u32 = 0x8009_1004;
const BAD_INDEX: u32 = 0x8009_1008;
const NO_SIGNER: u32 = 0x8009_100e;
const BAD_SIGNATURE: u32 = 0x8009_0006;
const NO_MATCH: u32 = 0x8009_2009;
/// Mehr als das liest hier niemand auf einmal.
const LARGEST: u64 = 64 << 20;

/// Eine zerlegte Nachricht
pub struct Message {
    raw: Vec<u8>,
    version: u32,
    pub kind: Vec<u8>,
    /// Der Inhalt mit und ohne seine Kennung davor, leer, wenn er woanders liegt
    whole: Vec<u8>,
    pub content: Vec<u8>,
    pub certificates: Vec<Vec<u8>>,
    lists: Vec<Vec<u8>>,
    signers: Vec<Vec<u8>>,
}
pub fn read(raw: &[u8]) -> Option<Message> {
    let mut start = Der(raw);
    let mut outer = Der(start.any().filter(|one| one.0 == SEQUENCE)?.1);
    if outer.take(OID)? != SIGNED {
        return None;
    }
    let raw = raw[..raw.len() - start.0.len()].to_vec();
    let mut all = outer.inside(0xa0)?.inside(SEQUENCE)?;
    let version = all.take(INTEGER)?.last().copied()?.into();
    all.take(SET)?;
    let mut inner = all.inside(SEQUENCE)?;
    let kind = inner.take(OID)?.to_vec();
    let (content, whole) = match inner.maybe(0xa0)? {
        Some(content) => Der(content).any().map(|one| (one.1.to_vec(), one.2.to_vec()))?,
        None => Default::default(),
    };
    let every = |mut list: Der| core::iter::from_fn(|| list.any()).map(|one| one.2.to_vec()).collect::<Vec<_>>();
    let certificates = every(Der(all.maybe(0xa0)?.unwrap_or_default()));
    let lists = every(Der(all.maybe(0xa1)?.unwrap_or_default()));
    let signers = every(all.inside(SET)?);
    // Was jemand unterschrieben hat, muss sich lesen lassen.
    signers.iter().all(|one| Signer::read(one).is_some()).then_some(Message { raw, version, kind, whole, content, certificates, lists, signers })
}
impl Message {
    /// Der `n`-te Unterzeichner
    pub fn signer(&self, n: usize) -> Option<Signer<'_>> {
        self.signers.get(n).and_then(|one| Signer::read(one))
    }
    /// Sein Zertifikat, wenn es dabei ist
    pub fn own(&self, signer: &Signer) -> Option<&Vec<u8>> {
        self.certificates.iter().find(|raw| Parts::read(raw).is_some_and(|parts| parts.issuer == signer.issuer && parts.serial == signer.serial))
    }
}
/// Ein Unterzeichner
pub struct Signer<'a> {
    version: u32,
    issuer: &'a [u8],
    serial: &'a [u8],
    hash: &'a [u8],
    signed: &'a [u8],
    /// Dasselbe mit der Kennung davor
    signed_raw: &'a [u8],
    method: &'a [u8],
    signature: &'a [u8],
    extra: &'a [u8],
}
impl<'a> Signer<'a> {
    fn read(raw: &'a [u8]) -> Option<Self> {
        let mut one = Der(raw).inside(SEQUENCE)?;
        let version = one.take(INTEGER)?.last().copied()?.into();
        let mut who = one.inside(SEQUENCE)?;
        let issuer = who.any().filter(|part| part.0 == SEQUENCE)?.2;
        let serial = who.take(INTEGER)?;
        let mut whole = || one.any().map(|part| part.2);
        let hash = whole()?;
        let (signed, signed_raw) = if one.peek() == Some(0xa0) { one.any().map(|part| (part.1, part.2))? } else { Default::default() };
        let method = one.any()?.2;
        let signature = one.take(BYTES)?;
        Some(Signer { version, issuer, serial, hash, signed, signed_raw, method, signature, extra: one.maybe(0xa1)?.unwrap_or_default() })
    }
    /// CMSG_SIGNER_INFO
    pub fn write(&self, out: &mut Out) -> usize {
        let at = out.space(17 * W);
        out.number(at, self.version);
        out.blob(at + W, self.issuer);
        out.blob(at + 3 * W, &reversed(self.serial));
        algorithm(out, at + 5 * W, self.hash);
        algorithm(out, at + 8 * W, self.method);
        out.blob(at + 11 * W, self.signature);
        attributes(out, at + 13 * W, self.signed);
        attributes(out, at + 15 * W, self.extra);
        at
    }
    /// Die Prüfsumme über das, was er wirklich unterschrieben hat: seine Angaben zum Inhalt oder, ohne solche, den Inhalt selbst
    fn sum(&self, content: &[u8]) -> Option<Vec<u8>> {
        let content = if self.signed_raw.is_empty() { content } else { &[&[SET], &self.signed_raw[1..]].concat() };
        let oid = Der(self.hash).inside(SEQUENCE)?.take(OID)?;
        if oid == [0x2b, 14, 3, 2, 26] {
            return Some(Sha1::of(&[content]).to_vec());
        }
        Some(match zert::sha2(oid)? {
            Kind::Sha384 => Sha384::of(&[content]).to_vec(),
            Kind::Sha512 => Sha512::of(&[content]).to_vec(),
            _ => <Sha256 as Hash>::of(&[content]).to_vec(),
        })
    }
}
/// CRYPT_ATTRIBUTES: Kennungen, zu jeder ein paar Werte
fn attributes(out: &mut Out, at: usize, list: &[u8]) {
    let mut list = Der(list);
    let all: Vec<_> = core::iter::from_fn(|| {
        let mut one = list.inside(SEQUENCE)?;
        let oid = one.take(OID)?;
        let mut values = one.inside(SET)?;
        Some((oid, core::iter::from_fn(|| values.any()).map(|value| value.2).collect::<Vec<_>>()))
    }).collect();
    out.number(at, all.len() as u32);
    if all.is_empty() {
        return;
    }
    let table = out.space(all.len() * 3 * W);
    let place = out.place(table);
    out.pointer(at + W, place);
    for (n, (oid, values)) in all.iter().enumerate() {
        let at = table + 3 * n * W;
        out.oid(at, oid);
        out.number(at + W, values.len() as u32);
        let list = out.space(values.len() * 2 * W);
        let place = out.place(list);
        out.pointer(at + 2 * W, place);
        for (n, value) in values.iter().enumerate() {
            out.blob(list + 2 * n * W, value);
        }
    }
}

/// Was in einer Datei steht
pub enum Content {
    Signed(Message),
    Certificate(Vec<u8>),
}
/// Als Bytes oder als Text, wie ihn Zertifizierungsstellen verschicken
pub fn understand(bytes: &[u8]) -> Option<Content> {
    let plain = |bytes: &[u8]| {
        let raw = Der(bytes).any().filter(|one| one.0 == SEQUENCE)?.2;
        read(raw).map(Content::Signed).or_else(|| Parts::read(raw).map(|_| Content::Certificate(raw.to_vec())))
    };
    plain(bytes).or_else(|| plain(&encode::decode(bytes, 6)?.bytes))
}
pub unsafe fn load(path: *const u16) -> Option<Content> {
    let file = File::open(path)?;
    let size = file.size().filter(|&size| size <= LARGEST)?;
    understand(&file.load(0, size)?)
}
/// Eine Datei als Quelle für ein Archiv
pub struct Archive<'a>(pub &'a File, pub u64);
impl Source for Archive<'_> {
    fn size(&self) -> u64 {
        self.1
    }
    fn read(&mut self, at: u64, target: &mut [u8]) -> Result<(), u32> {
        let mut done = 0;
        self.0.read(at, target.len() as u64, &mut |bytes| {
            target[done..done + bytes.len()].copy_from_slice(bytes);
            done += bytes.len();
        }).ok_or_else(client::last_error)
    }
}
/// Pakete erkennt Windows nur an der Endung, am Inhalt nicht.
pub unsafe fn names_package(path: *const u16) -> bool {
    let name = base::text::slice(path);
    let end = name.iter().rposition(|&unit| unit == u16::from(b'.')).map_or(&[][..], |at| &name[at + 1..]);
    ["msix", "appx", "msixbundle", "appxbundle"].iter().any(|known| end.len() == known.len() && end.iter().zip(known.bytes()).all(|(&unit, known)| u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&known))))
}
/// Die Unterschrift am Ende einer Programmdatei
pub fn embedded(file: &File) -> Option<(Layout, Vec<u8>)> {
    let size = file.size()?;
    // So weit vorn steht der Kopf jeder Datei, die Programme erzeugen.
    let layout = Layout::read(&file.load(0, size.min(1 << 16))?, usize::try_from(size).ok()?)?;
    let table = file.load(layout.signature.start as u64, layout.signature.len() as u64)?;
    Some((layout, table))
}
/// Die Nachricht darin: Davor stehen Länge, Fassung und Art, dahinter Füllbytes.
pub fn in_table(table: &[u8]) -> Option<Message> {
    let length = u32::from_le_bytes(*table.first_chunk()?) as usize;
    if table.get(6..8)? != [2, 0] {
        return None;
    }
    read(table.get(8..length)?)
}

/// Was hinter einem HCRYPTMSG steckt
struct Handle {
    users: AtomicU32,
    /// Kam schon etwas, und war es zu lesen?
    state: Mutex<(bool, Option<Message>)>,
}
impl Handle {
    fn new(message: Option<Message>) -> u64 {
        Box::into_raw(Box::new(Handle { users: AtomicU32::new(1), state: Mutex::new((message.is_some(), message)) })) as u64
    }
}
/// Die Zertifikate in einer offenen Nachricht
pub unsafe fn certificates(handle: u64) -> Vec<Vec<u8>> {
    (*(handle as *const Handle)).state.lock().1.as_ref().map(|message| message.certificates.clone()).unwrap_or_default()
}
/// `Handle` für eine schon gelesene Nachricht
pub fn open(message: Message) -> u64 {
    Handle::new(Some(message))
}
#[bridge::export]
pub unsafe extern "system" fn CryptMsgOpenToDecode(_encoding: u32, _flags: u32, kind: u32, _crypt: u64, _recipient: u64, stream: u64) -> u64 {
    const ANY: u32 = 0;
    const SIGNED: u32 = 2;
    if stream != 0 || ![ANY, SIGNED].contains(&kind) {
        fail(crate::NOT_SUPPORTED);
        return 0;
    }
    Handle::new(None)
}
#[bridge::export]
pub unsafe extern "system" fn CryptMsgUpdate(message: u64, data: *const u8, size: u32, last: i32) -> i32 {
    let Some(handle) = (message as *const Handle).as_ref() else { return fail(INVALID) };
    let mut state = handle.state.lock();
    // Ohne Strom muss alles auf einmal kommen, und nur einmal.
    if last == 0 || state.0 {
        return fail(MESSAGE_ERROR);
    }
    let bytes = core::slice::from_raw_parts(data, size as usize);
    *state = (true, read(bytes));
    if state.1.is_some() { 1 } else { fail(crate::trouble(bytes)) }
}
#[bridge::export]
pub unsafe extern "system" fn CryptMsgDuplicate(message: u64) -> u64 {
    if let Some(handle) = (message as *const Handle).as_ref() {
        handle.users.fetch_add(1, SeqCst);
    }
    message
}
#[bridge::export]
pub unsafe extern "system" fn CryptMsgClose(message: u64) -> i32 {
    if message != 0 && (*(message as *const Handle)).users.fetch_sub(1, SeqCst) == 1 {
        drop(Box::from_raw(message as *mut Handle));
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn CryptMsgGetParam(message: u64, what: u32, index: u32, data: *mut u8, size: *mut u32) -> i32 {
    let Some(handle) = (message as *const Handle).as_ref().filter(|_| !size.is_null()) else { return fail(INVALID) };
    let state = handle.state.lock();
    let missing = |error| {
        size.write(0);
        fail(error)
    };
    let Some(message) = &state.1 else { return missing(BAD_TYPE) };
    let index = index as usize;
    let number = |value: usize| answer(&(value as u32).to_le_bytes(), data, size);
    let one = |list: &[Vec<u8>]| list.get(index).map_or_else(|| missing(BAD_INDEX), |found| answer(found, data, size));
    match what {
        1 => return number(2),
        2 => return answer(if message.whole.first() == Some(&BYTES) { &message.content } else { &message.whole }, data, size),
        4 => return answer(&[oid_text(&message.kind).as_bytes(), &[0]].concat(), data, size),
        5 => return number(message.signers.len()),
        11 => return number(message.certificates.len()),
        12 => return one(&message.certificates),
        13 => return number(message.lists.len()),
        14 => return one(&message.lists),
        28 => return one(&message.signers),
        29 => return answer(&message.raw, data, size),
        30 => return number(message.version as usize),
        6..=10 | 22 => {}
        _ => return missing(BAD_TYPE),
    }
    let Some(signer) = message.signer(index) else { return missing(BAD_INDEX) };
    match what {
        6 => give(data, size, |out| {
            signer.write(out);
        }),
        7 => give(data, size, |out| {
            let at = out.space(INFO);
            out.blob(at + W, &reversed(signer.serial));
            out.blob(at + 6 * W, signer.issuer);
        }),
        8 => give(data, size, |out| {
            let at = out.space(3 * W);
            algorithm(out, at, signer.hash);
        }),
        // Ohne solche Angaben gibt es nichts zu liefern.
        9 | 10 => match if what == 9 { signer.signed } else { signer.extra } {
            [] => missing(0x8009_100f),
            list => give(data, size, |out| {
                let at = out.space(2 * W);
                attributes(out, at, list);
            }),
        },
        _ => signer.sum(&message.content).map_or_else(|| fail(0x8009_0008), |sum| answer(&sum, data, size)),
    }
}
/// Nur das Prüfen der Unterschriften. `about` nennt das Zertifikat dazu.
#[bridge::export]
pub unsafe extern "system" fn CryptMsgControl(message: u64, _flags: u32, what: u32, about: *const Word) -> i32 {
    let Some(handle) = (message as *const Handle).as_ref() else { return fail(INVALID) };
    let state = handle.state.lock();
    let Some(message) = &state.1 else { return fail(BAD_TYPE) };
    let certificate = match what {
        // CERT_INFO
        1 => {
            let (issuer, serial) = issued(about);
            message.certificates.iter().find(|raw| Parts::read(raw).is_some_and(|parts| parts.issuer == issuer && same_number(&reversed(parts.serial), serial))).cloned()
        }
        // CMSG_CTRL_VERIFY_SIGNATURE_EX_PARA: Größe, Anbieter, Nummer des Unterzeichners, Art und Zeiger, hier nur auf ein Zertifikat
        19 if about.add(3).cast::<u32>().read() == 2 => {
            let context = &*(about.add(4).read() as *const Context);
            Some(context.body.raw.clone())
        },
        _ => return fail(crate::NOT_SUPPORTED),
    };
    let Some(certificate) = certificate else { return fail(NO_SIGNER) };
    let mut signers = message.signers.iter().skip(if what == 19 { about.add(2).cast::<u32>().read() as usize } else { 0 });
    let is_right = |one: &Vec<u8>| zert::has_signed(one, &message.kind, &message.content, &certificate);
    let fits = if what == 19 { signers.next().is_some_and(is_right) } else { signers.any(is_right) };
    if fits { 1 } else { fail(BAD_SIGNATURE) }
}

/// Sieht nach, was das ist. `about` ist ein Dateiname oder ein CERT_BLOB.
#[bridge::export]
pub unsafe extern "system" fn CryptQueryObject(kind: u32, about: *const u8, contents: u32, formats: u32, _flags: u32, encoding: *mut u32, content: *mut u32, format: *mut u32,
    store: *mut u64, message: *mut u64, context: *mut u64) -> i32 {
    const CERTIFICATE: u32 = 1;
    const PLAIN: u32 = 8;
    const EMBEDDED: u32 = 10;
    let wants = |what: u32| contents >> what & 1 != 0;
    for place in [store, message, context] {
        if !place.is_null() {
            place.write(0);
        }
    }
    if about.is_null() || !(1..=2).contains(&kind) {
        return fail(INVALID);
    }
    let file = if kind == 1 { File::open(about.cast()) } else { None };
    let mut found = None;
    if let Some(file) = file.as_ref().filter(|_| wants(EMBEDDED)) {
        let message = if names_package(about.cast()) {
            file.size().and_then(|size| paket::signature(&mut Archive(file, size)).ok()).and_then(|table| read(&table))
        } else {
            embedded(file).and_then(|(_, table)| in_table(&table))
        };
        found = message.map(|message| (EMBEDDED, 1, Content::Signed(message)));
    }
    if found.is_none() && (wants(CERTIFICATE) || wants(PLAIN)) {
        let bytes = match &file {
            Some(file) => file.size().filter(|&size| size <= LARGEST).and_then(|size| file.load(0, size)).unwrap_or_default(),
            None if kind == 2 => bytes_of(about.cast()).to_vec(),
            None => Vec::new(),
        };
        let form = if bytes.first() == Some(&SEQUENCE) { 1 } else { 2 };
        found = understand(&bytes).filter(|_| formats >> form & 1 != 0).map(|content| (if matches!(content, Content::Signed(_)) { PLAIN } else { CERTIFICATE }, form, content))
            .filter(|found| wants(found.0));
    }
    let Some((what, form, found)) = found else { return fail(NO_MATCH) };
    for (place, value) in [(encoding, if what == CERTIFICATE { X509 } else { X509 | PKCS7 }), (content, what), (format, form)] {
        if !place.is_null() {
            place.write(value);
        }
    }
    match found {
        Content::Signed(found) => {
            if !store.is_null() {
                store.write(Store::new(found.certificates.clone(), false));
            }
            if !message.is_null() {
                message.write(open(found));
            }
        }
        Content::Certificate(raw) => {
            let handle = Store::new([raw.clone()], false);
            if let Some(body) = Body::new(raw).filter(|_| !context.is_null()) {
                context.write(Context::new(body, Store::of(handle)) as u64);
            }
            if store.is_null() { Store::release(handle) } else { store.write(handle) }
        }
    }
    1
}
