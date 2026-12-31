// SPDX-License-Identifier: GPL-2.0-or-later
//! `WinVerifyTrust`: Ist diese Datei unverändert, und bürgt jemand dafür, dem NyuOS vertraut?
use crate::{chain::{errors, revoked, verdict, Chain}, fail, layout::{self, W}, message::{self, embedded, in_table, open, CryptMsgClose, Message}, sys::{self, File}};
use alloc::{boxed::Box, vec::Vec};
use krypto::hash::{Hash, Sha256, Sha384, Sha512};
use nt::Word;
use ordner::zip::Source;
use zert::{Fault, Kind, Layout};

const NO_SIGNATURE: u32 = 0x800b_0100;
const UNKNOWN_FORM: u32 = 0x800b_0003;
const UNKNOWN_ACTION: u32 = 0x800b_0002;
const NOT_EXPLICIT: u32 = 0x800b_0004;
const CHANGED: u32 = 0x8009_6010;
const NO_FILE: u32 = 0x8009_2003;
const REVOKED: u32 = 0x800b_010c;
const REVOCATION_FAILED: u32 = 0x800b_010e;

/// WINTRUST_DATA
#[repr(C)]
pub struct Data {
    size: u32,
    policy: Word,
    subject: Word,
    dialogs: u32,
    revocation: u32,
    choice: u32,
    file: Word,
    action: u32,
    state: Word,
    link: Word,
    flags: u32,
    place: u32,
}
/// CRYPT_PROVIDER_CERT
#[repr(C)]
#[derive(Default)]
struct Certificate {
    size: u32,
    context: Word,
    is_commercial: i32,
    is_root: i32,
    is_self_signed: i32,
    is_test: i32,
    revoked: u32,
    confidence: u32,
    error: u32,
    list: Word,
    signs_list: i32,
    list_context: Word,
    list_error: u32,
    is_cyclic: i32,
    element: Word,
}
/// CRYPT_PROVIDER_SGNR
#[repr(C)]
#[derive(Default)]
struct Signer {
    size: u32,
    time: [u32; 2],
    count: u32,
    certificates: Word,
    kind: u32,
    info: Word,
    error: u32,
    counters: u32,
    counter: Word,
    chain: Word,
}
/// CRYPT_PROVIDER_DATA
#[repr(C)]
#[derive(Default)]
struct Provider {
    size: u32,
    data: Word,
    opened: i32,
    window: Word,
    action: Word,
    crypt: Word,
    error: u32,
    security: u32,
    policy: u32,
    functions: Word,
    steps: u32,
    step_errors: Word,
    stores: u32,
    store_list: Word,
    encoding: u32,
    message: Word,
    signers: u32,
    signer: Word,
    private: u32,
    private_list: Word,
    subject_choice: u32,
    subject: Word,
    usage: Word,
    recall: i32,
    time: [u32; 2],
    list_usage: Word,
    flags: u32,
    last_error: u32,
    request: Word,
    publisher: u32,
    dialogs: u32,
    signature_state: Word,
    settings: Word,
}
/// Was sich ein Programm nach dem Prüfen ansehen darf, bis es schließt
#[derive(Default)]
struct State {
    provider: Provider,
    signer: Signer,
    counter: Signer,
    lists: Vec<Vec<Certificate>>,
    chains: Vec<u64>,
    info: Vec<u64>,
    message: u64,
}
impl State {
    /// Der Weg eines Unterzeichners nach oben, in beiden Schreibweisen
    fn path(&mut self, path: &[Vec<u8>], error: u32, each: &[u32], is_trusted: bool, time: u64) -> Signer {
        let chain = Chain::new(path, error, each);
        self.chains.push(chain as u64);
        let (chain, verdict) = (unsafe { &*chain }, verdict(each.iter().fold(error, |all, one| all | one)));
        let last = path.len() - 1;
        let list: Vec<_> = chain.elements().enumerate().map(|(n, (element, context))| {
            let is_self_signed = crate::cert::Parts::read(&path[n]).is_some_and(|parts| parts.issuer == parts.subject);
            Certificate { size: size_of::<Certificate>() as u32, context: context as Word, is_root: i32::from(is_trusted && n == last), is_self_signed: is_self_signed.into(),
                confidence: if error == 0 { 0x1111_1000 } else { 0x1000_0000 }, error: if n == last { verdict } else { 0 }, element: element as Word, ..Default::default() }
        }).collect();
        let time = sys::file_time(time);
        let new = Signer { size: size_of::<Signer>() as u32, time: [time as u32, (time >> 32) as u32], count: list.len() as u32, certificates: list.as_ptr() as Word,
            error: verdict, chain: core::ptr::from_ref(chain) as Word, ..Default::default() };
        self.lists.push(list);
        new
    }
}
impl Drop for State {
    fn drop(&mut self) {
        unsafe {
            for &chain in &self.chains {
                Chain::release(chain as *mut Chain);
            }
            CryptMsgClose(self.message);
        }
    }
}

/// Die Prüfsumme über alles, was unterschrieben ist
fn digest(file: &File, layout: &Layout, kind: Kind) -> Option<Vec<u8>> {
    fn over<H: Hash>(file: &File, layout: &Layout) -> Option<Vec<u8>> {
        let mut sum = H::default();
        for part in &layout.parts {
            file.read(part.start as u64, part.len() as u64, &mut |bytes| sum.add(bytes))?;
        }
        Some(sum.finish().as_ref().to_vec())
    }
    match kind {
        Kind::Sha256 => over::<Sha256>(file, layout),
        Kind::Sha384 => over::<Sha384>(file, layout),
        Kind::Sha512 => over::<Sha512>(file, layout),
        Kind::Sha1 | Kind::Md5Sha1 => None,
    }
}
/// Wie genau das Programm wissen will, ob etwas zurückgezogen ist
#[derive(Clone, Copy)]
struct Revocation {
    all: bool,
    cached: bool,
}
impl Revocation {
    fn read(data: &Data) -> Option<Self> {
        const WHOLE: u32 = 1;
        const NONE: u32 = 0x10;
        const OWN: u32 = 0x20;
        const WAYS: u32 = 0x40 | 0x80;
        const CACHED: u32 = 0x1000;
        let all = data.revocation == WHOLE || data.flags & WAYS != 0;
        (data.flags & NONE == 0 && (all || data.flags & OWN != 0)).then_some(Revocation { all, cached: data.flags & CACHED != 0 })
    }
}
/// Eine Datei als Quelle für ein Archiv
struct Archive<'a>(&'a File, u64);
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
/// Ein Programm oder ein Paket, dazu die Nachricht mit der Unterschrift und was sie wert ist
fn examined(file: &File, is_package: bool, roots: &zert::Roots, now: u64) -> Result<(Message, Result<zert::Examined, ()>), u32> {
    if is_package {
        let mut source = Archive(file, file.size().ok_or(NO_FILE)?);
        let signed = paket::Signed::read(&mut source, roots, now).map_err(|fault| if fault == paket::Fault::Unsigned { NO_SIGNATURE } else { UNKNOWN_FORM })?;
        return Ok((message::read(&signed.table).ok_or(UNKNOWN_FORM)?, signed.signer.map_err(drop)));
    }
    if !is_program(file) {
        return Err(UNKNOWN_FORM);
    }
    let (layout, table) = embedded(file).ok_or(NO_SIGNATURE)?;
    let message = in_table(&table).ok_or(NO_SIGNATURE)?;
    Ok((message, zert::examine(&table, &mut |kind| digest(file, &layout, kind), roots, now).map_err(drop)))
}
/// Pakete erkennt Windows nur an der Endung, am Inhalt nicht.
unsafe fn names_package(path: *const u16) -> bool {
    let name = base::text::slice(path);
    let end = name.iter().rposition(|&unit| unit == u16::from(b'.')).map_or(&[][..], |at| &name[at + 1..]);
    ["msix", "appx", "msixbundle", "appxbundle"].iter().any(|known| end.len() == known.len() && end.iter().zip(known.bytes()).all(|(&unit, known)| u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&known))))
}
/// Das Urteil. Was dabei herauskam, steht danach in `state`.
fn verify(file: Option<File>, is_package: bool, revocation: Option<Revocation>, state: &mut State) -> u32 {
    let Some(file) = file else { return NO_FILE };
    let (roots, now) = (sys::program_roots(), sys::now());
    let (message, found) = match examined(&file, is_package, &roots, now) {
        Ok(found) => found,
        Err(error) => return error,
    };
    let mut each = Vec::new();
    let (result, path, error, is_trusted, time) = match &found {
        Ok(found) => {
            let error = found.fault.map_or(0, |fault| errors(&[fault], &found.path));
            if let (0, Some(wish)) = (error, revocation) {
                each = revoked(&found.path, wish.cached, found.stamp.as_ref().map(|stamp| stamp.0));
                each.truncate(if wish.all { usize::MAX } else { 1 });
            }
            // Wer danach fragt, soll auch erfahren, wenn es niemand weiß.
            let result = match verdict(each.iter().fold(error, |all, one| all | one)) {
                0x8009_2010 => REVOKED,
                0x8009_2012 | 0x8009_2013 => REVOCATION_FAILED,
                other => other,
            };
            (result, found.path.clone(), error, found.is_trusted, found.stamp.as_ref().map_or(now, |stamp| stamp.0))
        }
        // Ansehen darf man sich den Unterzeichner trotzdem, nur bürgt er für nichts.
        Err(()) => {
            let own = message.signer(0).and_then(|signer| message.own(&signer)).cloned();
            let Some(own) = own else { return CHANGED };
            let path = zert::Certificate::read(&own).map(|own| zert::describe(own, &message.certificates, &roots, Some(zert::PROGRAMS), now));
            let (path, faults) = path.map_or_else(|_| (Vec::new(), alloc::vec![Fault::Unknown]), |found| (found.path, found.faults));
            let path = if path.is_empty() { alloc::vec![own] } else { path };
            let error = errors(&faults, &path);
            (CHANGED, path, error, faults.is_empty(), now)
        }
    };
    let mut signer = state.path(&path, error, &each, is_trusted, time);
    if let Some((time, path)) = found.ok().and_then(|found| found.stamp) {
        const STAMP: u32 = 0x10;
        state.counter = Signer { kind: STAMP, ..state.path(&path, 0, &[], true, time) };
        (signer.counters, signer.counter) = (1, &raw const state.counter as Word);
    }
    state.info = signer_info(&message);
    signer.info = state.info.as_ptr() as Word;
    state.signer = signer;
    (state.provider.signers, state.provider.signer) = (1, &raw const state.signer as Word);
    state.message = open(message);
    state.provider.message = state.message as Word;
    result
}
fn signer_info(message: &Message) -> Vec<u64> {
    layout::own(|out| {
        if let Some(signer) = message.signer(0) {
            signer.write(out);
        }
    })
}
fn is_program(file: &File) -> bool {
    let read = || {
        let start = file.load(0x3c, 4)?;
        let start = u32::from_le_bytes(start.try_into().ok()?);
        Some(file.load(0, 2)? == b"MZ" && file.load(start.into(), 4)? == b"PE\0\0")
    };
    read().unwrap_or(false)
}

/// Fragt nie nach, auch wenn das Programm es erlaubt: Wer etwas Unbekanntes trotzdem starten will, entscheidet das beim Start.
#[bridge::export]
pub unsafe extern "system" fn WinVerifyTrust(_window: u64, action: *const [u8; 16], data: *mut Data) -> i32 {
    // WINTRUST_ACTION_GENERIC_VERIFY_V2
    const VERIFY_FILE: [u8; 16] = [0x6b, 0xc5, 0xaa, 0, 0x44, 0xcd, 0xd0, 0x11, 0x8c, 0xc2, 0, 0xc0, 0x4f, 0xc2, 0x95, 0xee];
    const FILE: u32 = 1;
    const KEEP: u32 = 1;
    const CLOSE: u32 = 2;
    /// So fragt, wer nur Herausgeber gelten lässt, denen schon jemand ausdrücklich vertraut hat. Eine solche Liste gibt es nicht.
    const ONLY_KNOWN: u32 = 0x100;
    let answer = |result: u32| {
        client::set_last_error(result);
        result as i32
    };
    let Some(data) = data.as_mut() else { return answer(crate::INVALID) };
    if data.action == CLOSE {
        if data.state != 0 {
            drop(Box::from_raw(data.state as *mut State));
            data.state = 0;
        }
        return answer(0);
    }
    if action.is_null() || action.read_unaligned() != VERIFY_FILE {
        return answer(UNKNOWN_ACTION);
    }
    if data.choice != FILE || data.file == 0 {
        return answer(UNKNOWN_FORM);
    }
    // WINTRUST_FILE_INFO: Größe, Name, offenes Handle
    let info = data.file as *const Word;
    let (path, handle) = (info.add(1).read() as *const u16, client::sign(info.add(2).read()));
    let file = if handle != 0 && handle != client::NO_HANDLE { File::of(handle) } else { File::open(path) };
    let mut state = Box::new(State::default());
    let result = verify(file, !path.is_null() && names_package(path), Revocation::read(data), &mut state);
    if data.action == KEEP {
        let place = core::ptr::from_mut(data) as Word;
        let provider = &mut state.provider;
        (provider.size, provider.data, provider.encoding) = (size_of::<Provider>() as u32, place, crate::X509 | crate::PKCS7);
        (provider.last_error, provider.flags, provider.subject_choice) = (result, data.flags, 1);
        data.state = Box::into_raw(state) as Word;
    } else {
        data.state = 0;
    }
    if result == 0 && data.flags & ONLY_KNOWN != 0 {
        client::set_last_error(NOT_EXPLICIT);
        return 0;
    }
    answer(result)
}
#[bridge::export]
pub unsafe extern "system" fn WinVerifyTrustEx(window: u64, action: *const [u8; 16], data: *mut Data) -> i32 {
    WinVerifyTrust(window, action, data)
}
#[bridge::export]
pub unsafe extern "system" fn WTHelperProvDataFromStateData(state: u64) -> u64 {
    if state == 0 { 0 } else { &raw const (*(state as *const State)).provider as u64 }
}
#[bridge::export]
pub unsafe extern "system" fn WTHelperGetProvSignerFromChain(provider: u64, index: u32, is_counter: i32, counter: u32) -> u64 {
    let Some(provider) = (provider as *const Provider).as_ref().filter(|provider| index < provider.signers) else {
        fail(crate::INVALID);
        return 0;
    };
    let signer = &*(provider.signer as *const Signer);
    if is_counter == 0 {
        return provider.signer as u64;
    }
    if counter < signer.counters { signer.counter as u64 } else { 0 }
}
#[bridge::export]
pub unsafe extern "system" fn WTHelperGetProvCertFromChain(signer: u64, index: u32) -> u64 {
    let Some(signer) = (signer as *const Signer).as_ref().filter(|signer| index < signer.count) else { return 0 };
    signer.certificates as u64 + u64::from(index) * size_of::<Certificate>() as u64
}
const _: () = assert!(size_of::<Data>() == if W == 8 { 80 } else { 48 });
