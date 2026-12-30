// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Verbindung: Handschlag, Ver- und Entschlüsseln
use crate::{credentials, errors::*, keep_bytes, never, Book, Buffer, Buffers, Handle, ALERT, DATA, EMPTY, EXTRA, HEADER, MISSING, PROTOCOLS, TOKEN, TRAILER};
use alloc::{string::String, vec::Vec};
use client::{letters::Letters::{self, *}, Mutex};
use nt::Word;
use tls::{Cipher, Client, Setup, V10, V13};

pub struct Context {
    pub client: Client,
    pub package: usize,
    /// Was das Programm über zurückgezogene Zertifikate wissen will (`SCH_CRED_REVOCATION_*`), und für welchen Rechner. Leer, wenn es selbst prüft.
    revocation: u32,
    host: String,
    /// Damit ist das Zertifikat durchgefallen. Wer es noch einmal versucht, bekommt dieselbe Antwort.
    refused: u32,
    /// Das Programm will sich verabschieden.
    leaving: bool,
    left: bool,
    /// Anfang eines Pakets, das schon gelesen ist, vom Programm aber noch einmal kommt
    again: Option<Vec<u8>>,
}
pub static BOOK: Book<Mutex<Context>> = Book::new(0x6374_7874);

const ALLOCATE: u32 = 0x100;
const EXTENDED_ERROR: u32 = 0x4000;
const STREAM: u32 = 0x8000;
const MANUAL: u32 = 0x8_0000;
/// Statt eines Stroms einzelne Nachrichten. An den Paketen ändert das nichts, nur `STREAM` fehlt dann in der Antwort.
const CONNECTION: u32 = 0x800;
/// Was sonst noch unverändert zurückkommt: gegenseitig ausweisen, eigenes Zertifikat, DCE. libcurl gibt ohne ein Wort auf, wenn etwas davon fehlt.
const ECHOED: u32 = 0xc82;
/// Reihenfolge, Wiederholungen und Mitlesen: TLS schützt immer davor.
const ALWAYS: u32 = 0x1c;

/// So viel mehr als die Daten ist ein Paket höchstens, vorn und hinten.
pub fn sizes(client: &Client) -> (usize, usize) {
    let (version, suite) = (client.details().0, client.suite());
    match suite.cipher {
        // Hinten ist auch Platz für einen Wechsel der Schlüssel, der gelegentlich davor kommt.
        _ if version == V13 => (5, 17 + 27),
        Cipher::Gcm => (5 + 8, 16),
        Cipher::ChaCha => (5, 16),
        // Vor jedem Paket steht hier noch eines mit nur einem Byte.
        Cipher::Cbc if version == V10 => (5 + 32 + 5, suite.mac.size() + 16),
        Cipher::Cbc => (5 + 16, suite.mac.size() + 16),
    }
}
/// Wo in einem Paket vom Server die Daten anfangen
fn start(client: &Client) -> usize {
    if client.details().0 == V10 { 5 } else { sizes(client).0 }
}
/// Länge des Pakets am Anfang von `bytes`, oder wie viel mindestens noch fehlt. Was gar kein TLS ist, zählt ganz, das Lesen lehnt es dann ab.
fn packet(bytes: &[u8]) -> Result<usize, usize> {
    const LONGEST: usize = (1 << 14) + 2048;
    let Some(&[kind, major, _, high, low]) = bytes.first_chunk() else { return Err(5 - bytes.len()) };
    let length = usize::from(high) << 8 | usize::from(low);
    if !(20..=23).contains(&kind) || major != 3 || length > LONGEST {
        return Ok(bytes.len());
    }
    if bytes.len() < 5 + length { Err(5 + length - bytes.len()) } else { Ok(5 + length) }
}
impl Context {
    /// Reicht ein Paket weiter, außer wir kennen es schon.
    fn feed(&mut self, bytes: &[u8]) -> Result<(), tls::Fault> {
        match self.again.take() {
            Some(known) if bytes == known => Ok(()),
            _ => self.client.feed(bytes),
        }
    }
}

/// SEC_APPLICATION_PROTOCOLS: Länge aller Listen, dann je Art und Länge und darin Namen mit ihrer Länge
fn protocols(buffers: &[Buffer]) -> Option<Vec<Vec<u8>>> {
    const ALPN: u32 = 2;
    let mut names = Vec::new();
    let Some(buffer) = buffers.iter().find(|buffer| buffer.is(PROTOCOLS)) else { return Some(names) };
    let bytes = unsafe { buffer.bytes() };
    let mut lists = bytes.get(4..)?.get(..u32::from_le_bytes(*bytes.first_chunk()?) as usize)?;
    while !lists.is_empty() {
        let kind = u32::from_le_bytes(*lists.first_chunk()?);
        let length = usize::from(u16::from_le_bytes(*lists.get(4..)?.first_chunk()?));
        let mut list = lists.get(6..)?.get(..length)?;
        // Dahinter geht es auf einem Vielfachen von vier weiter.
        lists = lists.get((6 + length).next_multiple_of(4)..).unwrap_or(&[]);
        while let Some((&length, rest)) = list.split_first().filter(|_| kind == ALPN) {
            names.push(rest.get(..length.into()).filter(|name| !name.is_empty())?.to_vec());
            list = &rest[length.into()..];
        }
    }
    Some(names)
}
fn setup(credentials: &credentials::Credentials, host: &str, wishes: u32, input: &[Buffer]) -> Result<Setup, u32> {
    const NO_NAME: u32 = 4;
    const NO_CHECK: u32 = 8;
    let forgive = if credentials.flags & NO_CHECK != 0 || wishes & MANUAL != 0 {
        zert::Fault::ALL.to_vec()
    } else if credentials.flags & NO_NAME != 0 || host.is_empty() {
        alloc::vec![zert::Fault::Name]
    } else {
        Vec::new()
    };
    Ok(Setup { random: secure::random, roots: secure::roots(), now: secure::now(), versions: secure::range(credentials.versions).ok_or(NOTHING_IN_COMMON)?, forgive,
        protocols: protocols(input).ok_or(INVALID_TOKEN)? })
}

/// Hat das Programm danach gefragt, zählt auch, ob etwas zurückgezogen ist, bevor es etwas schicken darf.
fn revoked(context: &Context) -> u32 {
    use secure::State;
    const OWN: u32 = 0x100;
    const WAYS: u32 = 0x200 | 0x400;
    const MAY_BE_UNNAMED: u32 = 0x800;
    const MAY_BE_OFFLINE: u32 = 0x1000;
    let wanted = context.revocation;
    if wanted & (OWN | WAYS) == 0 {
        return OK;
    }
    let Some(path) = zert::path_to(context.client.chain(), &secure::roots(), &context.host, secure::now()) else { return REVOCATION_OFFLINE };
    let states = secure::revoked(&path, false);
    let count = if wanted & WAYS != 0 { states.len() } else { 1 };
    let states = &states[..count.min(states.len())];
    let has = |state| states.contains(&state);
    if states.iter().any(|state| matches!(state, State::Revoked(_))) {
        REVOKED
    } else if has(State::Offline) && wanted & MAY_BE_OFFLINE == 0 {
        REVOCATION_OFFLINE
    } else if has(State::Unnamed) && wanted & MAY_BE_UNNAMED == 0 {
        NO_REVOCATION
    } else {
        OK
    }
}
/// Übergibt, was zum Server soll. `false`, wenn der Platz dafür nicht reicht
unsafe fn hand_over(bytes: &[u8], target: &mut Buffer, wishes: u32) -> Result<(), u32> {
    if wishes & ALLOCATE != 0 {
        target.data = if bytes.is_empty() { 0 } else { keep_bytes(bytes) as Word };
        if target.data == 0 && !bytes.is_empty() {
            return Err(NO_MEMORY);
        }
    } else if bytes.len() > target.size as usize || target.data == 0 && !bytes.is_empty() {
        return Err(TOO_SMALL);
    } else {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), target.data as usize as *mut u8, bytes.len());
    }
    target.size = bytes.len() as u32;
    Ok(())
}
/// Der eigentliche Handschlag. Liefert die Antwort an das Programm.
unsafe fn shake(context: &mut Context, input: &mut [Buffer]) -> u32 {
    if context.refused != OK {
        return context.refused;
    }
    if context.leaving {
        context.client.hang_up();
        context.left = true;
        return OK;
    }
    let Some(token) = input.iter().position(|buffer| buffer.is(TOKEN)) else { return if context.client.is_open() { OK } else { INVALID_TOKEN } };
    let bytes = input[token].bytes();
    let (mut at, was_open) = (0, context.client.is_open());
    let mut code = CONTINUE;
    while at < bytes.len() || at == 0 {
        match packet(&bytes[at..]) {
            Ok(length) => {
                at += length;
                if let Err(fault) = context.feed(&bytes[at - length..at]) {
                    return errors_of(fault);
                }
                if context.client.is_open() {
                    if !was_open {
                        context.refused = revoked(context);
                        if context.refused != OK {
                            context.client.outgoing().clear();
                            return context.refused;
                        }
                    }
                    code = OK;
                    break;
                }
            }
            Err(missing) if at == 0 => {
                if let Some(empty) = input.iter_mut().find(|buffer| buffer.is(EMPTY)) {
                    (empty.kind, empty.size) = (MISSING, missing as u32);
                }
                return INCOMPLETE;
            }
            Err(_) => break,
        }
    }
    if was_open {
        code = OK;
    }
    let rest = (bytes.len() - at) as u32;
    if let Some(empty) = input.iter_mut().find(|buffer| buffer.is(EMPTY)).filter(|_| rest > 0) {
        (empty.kind, empty.size) = (EXTRA, rest);
    }
    code
}
fn errors_of(fault: tls::Fault) -> u32 {
    code(fault)
}

#[allow(clippy::too_many_arguments)]
unsafe fn initialize(letters: Letters, credentials: *const Handle, old: *const Handle, host: *const u8, wishes: u32, input: *const Buffers, new: *mut Handle, output: *const Buffers,
    attributes: *mut u32, expiry: *mut [u32; 2]) -> u32 {
    let (input, output) = (Buffers::all(input), Buffers::all(output));
    let place = |kind: u32| output.iter().position(|buffer| buffer.is(kind));
    // Legt die Bibliothek den Speicher an, genügt ein Platz ohne Art. So macht es libcurl.
    let Some(target) = place(TOKEN).or_else(|| place(EMPTY).filter(|_| wishes & ALLOCATE != 0)) else { return INVALID_TOKEN };
    output[target].kind = TOKEN;
    if !attributes.is_null() {
        let stream = if wishes & CONNECTION != 0 { 0 } else { STREAM };
        attributes.write(wishes & (ALLOCATE | EXTENDED_ERROR | MANUAL | ECHOED) | ALWAYS | stream);
    }
    never(expiry);
    if old.is_null() {
        let Some(credentials) = credentials::BOOK.find(credentials) else { return INVALID_HANDLE };
        let host = letters.read(host, None).unwrap_or_default();
        let setup = match setup(&credentials, &host, wishes, input) {
            Ok(setup) => setup,
            Err(code) => return code,
        };
        // Ein Name, den kein Zertifikat tragen kann. Prüft das Programm selbst, geht es ohne.
        let host = if zert::is_host(&host) { host } else if host.is_empty() || setup.forgive.contains(&zert::Fault::Name) { String::new() } else { return WRONG_NAME };
        // Wer das Zertifikat selbst prüft oder nichts prüfen will, wird auch hier nicht aufgehalten.
        let revocation = if setup.forgive.contains(&zert::Fault::Revoked) { 0 } else { credentials.flags };
        let Ok(mut client) = Client::new(&host, setup) else { return WRONG_NAME };
        if let Err(code) = hand_over(&core::mem::take(client.outgoing()), &mut output[target], wishes) {
            return code;
        }
        new.write(BOOK.add(Mutex::new(Context { client, package: credentials.package, revocation, host, refused: OK, leaving: false, left: false, again: None })));
        return CONTINUE;
    }
    let Some(context) = BOOK.find(old) else { return INVALID_HANDLE };
    let mut context = context.lock();
    let code = shake(&mut context, input);
    if !new.is_null() && new.cast_const() != old {
        new.write(old.read());
    }
    if code == INCOMPLETE {
        // Dazu gehört noch nichts, und das Programm soll nichts freigeben.
        output.iter_mut().filter(|buffer| wishes & ALLOCATE != 0 || buffer.is(ALERT)).for_each(|buffer| (buffer.size, buffer.data) = (0, 0));
        return code;
    }
    let bytes = core::mem::take(context.client.outgoing());
    let alert = output.iter().position(|buffer| buffer.is(ALERT));
    if code & 0x8000_0000 != 0 {
        // Warum wir abbrechen, bekommt das Programm nur, wenn es danach gefragt hat.
        output[target].size = 0;
        if wishes & ALLOCATE != 0 {
            output[target].data = 0;
        }
        if wishes & EXTENDED_ERROR != 0 && hand_over(&bytes, &mut output[alert.unwrap_or(target)], wishes).is_err() {
            output[alert.unwrap_or(target)].size = 0;
        }
        return code;
    }
    if let Some(alert) = alert {
        output[alert].size = 0;
    }
    match hand_over(&bytes, &mut output[target], wishes) {
        Ok(()) => code,
        Err(code) => {
            // Mit mehr Platz kann das Programm es noch einmal versuchen.
            *context.client.outgoing() = bytes;
            code
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn InitializeSecurityContextW(credentials: *const Handle, old: *const Handle, host: *const u16, wishes: u32, _reserved: u32, _layout: u32,
    input: *const Buffers, _reserved2: u32, new: *mut Handle, output: *const Buffers, attributes: *mut u32, expiry: *mut [u32; 2]) -> u32 {
    initialize(W, credentials, old, host.cast(), wishes, input, new, output, attributes, expiry)
}
#[bridge::export]
pub unsafe extern "system" fn InitializeSecurityContextA(credentials: *const Handle, old: *const Handle, host: *const u8, wishes: u32, _reserved: u32, _layout: u32,
    input: *const Buffers, _reserved2: u32, new: *mut Handle, output: *const Buffers, attributes: *mut u32, expiry: *mut [u32; 2]) -> u32 {
    initialize(A, credentials, old, host, wishes, input, new, output, attributes, expiry)
}
#[bridge::export]
pub unsafe extern "system" fn DeleteSecurityContext(context: *const Handle) -> u32 {
    BOOK.remove(context)
}
/// Bittet um den Abschied. Er entsteht beim nächsten `InitializeSecurityContext`.
#[bridge::export]
pub unsafe extern "system" fn ApplyControlToken(context: *const Handle, input: *const Buffers) -> u32 {
    const SHUTDOWN: [u8; 4] = [1, 0, 0, 0];
    /// Ob spätere Verbindungen hieran anknüpfen dürfen. Das tun sie bei uns nie.
    const SESSION: [u8; 4] = [3, 0, 0, 0];
    let Some(context) = BOOK.find(context) else { return INVALID_HANDLE };
    let Some(token) = Buffers::all(input).iter().find(|buffer| buffer.is(TOKEN)) else { return INVALID_TOKEN };
    match token.bytes().first_chunk() {
        Some(&SHUTDOWN) => {
            context.lock().leaving = true;
            OK
        }
        Some(&SESSION) => OK,
        Some(_) => UNSUPPORTED,
        None => INVALID_TOKEN,
    }
}

#[bridge::export]
pub unsafe extern "system" fn EncryptMessage(context: *const Handle, _quality: u32, message: *const Buffers, _number: u32) -> u32 {
    let Some(context) = BOOK.find(context) else { return INVALID_HANDLE };
    let mut context = context.lock();
    if context.left {
        return EXPIRED;
    }
    if !context.client.is_open() || context.refused != OK {
        return INVALID_HANDLE;
    }
    let buffers = Buffers::all(message);
    let place = |kind: u32| buffers.iter().position(|buffer| buffer.is(kind));
    let (Some(head), Some(data), Some(tail)) = (place(HEADER), place(DATA), place(TRAILER)) else { return NOT_ENCRYPTED };
    let (before, _) = sizes(&context.client);
    let size = buffers[data].size as usize;
    if (buffers[head].size as usize) < before || size > 1 << 14 {
        return NOT_ENCRYPTED;
    }
    let after = context.client.overhead(size) - before;
    if (buffers[tail].size as usize) < after || context.client.write_one(buffers[data].bytes()).is_err() {
        return NOT_ENCRYPTED;
    }
    let sealed = core::mem::take(context.client.outgoing());
    for (at, from, length) in [(head, 0, before), (data, before, size), (tail, before + size, sealed.len() - before - size)] {
        core::ptr::copy_nonoverlapping(sealed[from..].as_ptr(), buffers[at].data as usize as *mut u8, length);
        buffers[at].size = length as u32;
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn DecryptMessage(context: *const Handle, message: *const Buffers, _number: u32, _quality: *mut u32) -> u32 {
    let Some(context) = BOOK.find(context) else { return INVALID_HANDLE };
    let mut context = context.lock();
    if !context.client.is_open() || context.refused != OK {
        return INVALID_HANDLE;
    }
    let buffers = Buffers::all(message);
    let Some(from) = buffers.iter().position(|buffer| buffer.is(DATA)).filter(|_| buffers.len() >= 4) else { return INVALID_TOKEN };
    let (size, address) = (buffers[from].size as usize, buffers[from].data);
    let base = address as usize as *mut u8;
    let bytes = buffers[from].bytes();
    let length = match packet(bytes) {
        Ok(length) => length,
        Err(missing) => {
            let free = buffers.iter().position(|buffer| buffer.is(EMPTY));
            for at in [Some(from), free].into_iter().flatten() {
                (buffers[at].kind, buffers[at].size) = (MISSING, missing as u32);
            }
            return INCOMPLETE;
        }
    };
    let whole = bytes[..length].to_vec();
    if let Err(fault) = context.feed(&whole) {
        return errors_of(fault);
    }
    if context.client.is_closed() {
        return EXPIRED;
    }
    let plain = core::mem::take(context.client.incoming());
    let begin = start(&context.client).min(length - plain.len());
    core::ptr::copy_nonoverlapping(plain.as_ptr(), base.add(begin), plain.len());
    // Eine Nachricht nach dem Handschlag, etwa neue Schlüssel. Das Programm reicht sie `InitializeSecurityContext`, wie es das von Windows kennt.
    let is_message = plain.is_empty() && (context.client.details().0 == V13 || !context.client.outgoing().is_empty());
    let mut free = (0..buffers.len()).filter(|&at| at == from || buffers[at].is(EMPTY)).collect::<Vec<_>>().into_iter();
    let mut put = |kind: u32, start: usize, size: usize| {
        if let Some(at) = free.next() {
            buffers[at] = Buffer { kind, size: size as u32, data: address + start as Word };
        }
    };
    put(HEADER, 0, begin);
    put(DATA, begin, plain.len());
    // Windows zählt hier auch alles mit, was noch dahinter liegt.
    put(TRAILER, begin + plain.len(), size - begin - plain.len());
    if is_message {
        put(EXTRA, 0, size);
        context.again = Some(whole);
        return RENEGOTIATE;
    }
    if size > length {
        put(EXTRA, length, size - length);
    }
    OK
}
