// SPDX-License-Identifier: GPL-2.0-or-later
//! Leitungen: zur Vermittlung in der Dienstverwaltung und zu anderen Programmen. Über jede geht eine Frage und dann ihre Antwort. Wer gleichzeitig
//! mehr zu fragen hat, nimmt mehrere.
use super::{values::{In, Out}, wire::*, *};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateNamedPipeW(name: *const u16, mode: u32, kind: u32, most: u32, out: u32, into: u32, wait: u32, security: u64) -> u64;
    fn ConnectNamedPipe(pipe: u64, overlapped: u64) -> i32;
    fn WaitNamedPipeW(name: *const u16, milliseconds: u32) -> i32;
    fn GetNamedPipeServerProcessId(pipe: u64, process: *mut u32) -> i32;
}

pub const UNAVAILABLE: u32 = 0x8007_06ba;
const BROKEN: u32 = 0x8007_06be;
const NO_HANDLE: u64 = u64::MAX;
/// Länger ist kein Aufruf.
const LONGEST_CALL: usize = 64 << 20;
/// So viele Leitungen bleiben für später offen. Mindestens eine muss es sein: Fehlt auch die letzte, vergisst die andere Seite, was wir von ihr haben.
const IDLE: usize = 4;

/// `patience`: So viele Millisekunden darf es dauern, bis es die Leitung überhaupt gibt.
unsafe fn connect(name: &[u16], patience: u64) -> Option<u64> {
    const BUSY: u32 = 231;
    const MISSING: u32 = 2;
    // Die andere Seite sieht, wer wir sind, darf in unserem Namen aber nichts tun. Es zählt, wer den jeweiligen Aufruf schickt.
    const IDENTIFY: u32 = 0x10_0000 | 0x1_0000 | 0x4_0000;
    let begin = GetTickCount64();
    let mut busy = 0;
    while busy < 30 {
        let pipe = CreateFileW(name.as_ptr(), 0xc000_0000, 0, 0, 3, IDENTIFY, 0);
        if pipe != NO_HANDLE {
            return Some(pipe);
        }
        match client::last_error() {
            BUSY => {
                WaitNamedPipeW(name.as_ptr(), 1000);
                busy += 1;
            }
            MISSING if GetTickCount64() - begin < patience => Sleep(5),
            _ => return None,
        }
    }
    None
}

/// Die eine Leitung zur Vermittlung. Solange sie steht, gelten die Klassen, die wir dort anbieten.
static BROKER: Mutex<u64> = Mutex::new(NO_HANDLE);
/// Schickt der Vermittlung einen Auftrag. Zurück kommt, was hinter dem Fehler steht.
pub unsafe fn broker(kind: u32, fill: impl FnOnce(Writer) -> Writer) -> Result<Vec<u8>, u32> {
    let message = fill(Writer::new(kind)).0;
    let mut pipe = BROKER.lock();
    // Die Verwaltung könnte neu gestartet sein, dann gilt die alte Leitung nicht mehr.
    for _ in 0..2 {
        if *pipe == NO_HANDLE {
            // Kurz nach dem Start des PCs oder nach einem Absturz ist sie vielleicht noch nicht da.
            *pipe = connect(&zero(PIPE), 2000).ok_or(UNAVAILABLE)?;
        }
        if let Some(mut answer) = Some(()).filter(|()| send(*pipe, &message)).and_then(|()| receive(*pipe)).filter(|answer| answer.len() >= 4) {
            let rest = answer.split_off(4);
            return match u32::from_le_bytes(*answer.first_chunk().unwrap()) {
                0 => Ok(rest),
                error => Err(0x8007_0000 | error & 0xffff),
            };
        }
        CloseHandle(core::mem::replace(&mut *pipe, NO_HANDLE));
    }
    Err(UNAVAILABLE)
}

/// Ein anderes Programm
pub struct Peer {
    pub process: u32,
    station: Vec<u16>,
    idle: Mutex<Vec<u64>>,
    /// Eine Leitung reißt nur, wenn das Programm zu Ende ist.
    gone: AtomicBool,
}
static PEERS: Mutex<Vec<Arc<Peer>>> = Mutex::new(Vec::new());
fn peer(process: u32, station: Vec<u16>) -> Arc<Peer> {
    let mut peers = PEERS.lock();
    if let Some(known) = peers.iter().find(|peer| peer.process == process && peer.station == station) {
        return known.clone();
    }
    // Die Nummer hatte vorher ein anderes, das es nicht mehr gibt.
    peers.retain(|peer| peer.process != process);
    let new = Arc::new(Peer { process, station, idle: Mutex::new(Vec::new()), gone: AtomicBool::new(false) });
    peers.push(new.clone());
    new
}
impl Drop for Peer {
    fn drop(&mut self) {
        self.idle.lock().iter().for_each(|&pipe| unsafe { _ = CloseHandle(pipe) });
    }
}
impl Peer {
    unsafe fn open(&self) -> Result<u64, u32> {
        let name = String::from_utf16_lossy(&self.station);
        let pipe = connect(&zero(&format!(r"\\.\pipe\{name}")), 0).ok_or(UNAVAILABLE)?;
        // Den Namen könnte sich ein anderes Programm genommen haben.
        let mut process = 0;
        if GetNamedPipeServerProcessId(pipe, &mut process) == 0 || process != self.process || !send(pipe, &Writer::default().text(&name_of_own()).0) {
            CloseHandle(pipe);
            return Err(UNAVAILABLE);
        }
        Ok(pipe)
    }
    unsafe fn done(&self, pipe: u64) {
        let mut idle = self.idle.lock();
        if idle.len() < IDLE {
            idle.push(pipe);
        } else {
            CloseHandle(pipe);
        }
    }
    /// Sorgt dafür, dass die andere Seite merkt, wenn es uns nicht mehr gibt.
    pub unsafe fn ensure(&self) {
        if self.idle.lock().is_empty() {
            if let Ok(pipe) = self.open() {
                self.done(pipe);
            }
        }
    }
    pub unsafe fn ask(&self, message: Out) -> Result<Vec<u8>, u32> {
        if self.gone.load(SeqCst) {
            return Err(UNAVAILABLE);
        }
        let old = self.idle.lock().pop();
        let pipe = match old {
            Some(pipe) => pipe,
            None => self.open()?,
        };
        let answer = rooms::without_blocking(move || {
            if !send(pipe, &message.0) {
                return Err(UNAVAILABLE);
            }
            receive_up_to(pipe, LONGEST_CALL).filter(|answer| answer.len() >= 4).ok_or(BROKEN)
        });
        match answer {
            Ok(mut answer) => {
                self.done(pipe);
                let rest = answer.split_off(4);
                match u32::from_le_bytes(*answer.first_chunk().unwrap()) {
                    0 => Ok(rest),
                    error => Err(error),
                }
            }
            Err(error) => {
                CloseHandle(pipe);
                self.gone.store(true, SeqCst);
                Err(error)
            }
        }
    }
}
/// Welches Programm bietet diese Klasse gerade an?
pub unsafe fn find(class: &Guid) -> Option<Arc<Peer>> {
    let answer = broker(CLASS_FIND, |to| to.guid(class)).ok()?;
    let mut from = Reader(&answer);
    Some(peer(from.number()?, from.text()?))
}
/// Bietet dieser Dienst die Klasse an? Ein Fehler heißt, dass wir ihn nicht benutzen dürfen.
pub unsafe fn find_in_service(class: &Guid, service: &[u16]) -> Result<Option<Arc<Peer>>, u32> {
    const NOT_FOUND: u32 = 0x8007_0490;
    match broker(CLASS_FIND_IN_SERVICE, |to| to.guid(class).text(service)) {
        Ok(answer) => {
            let mut from = Reader(&answer);
            let (Some(process), Some(station)) = (from.number(), from.text()) else { return Err(BAD_MESSAGE) };
            Ok(Some(peer(process, station)))
        }
        Err(NOT_FOUND) => Ok(None),
        Err(error) => Err(error),
    }
}

struct Own {
    name: Vec<u16>,
    /// Rang und Konto, so wie sie der Kernel sieht. Erst bekannt, wenn die Tür offen ist.
    who: Option<[u32; 2]>,
}
static OWN: Mutex<Own> = Mutex::new(Own { name: Vec::new(), who: None });
fn name_of_own() -> Vec<u16> {
    let mut own = OWN.lock();
    if own.name.is_empty() {
        // Zufällig, damit niemand den Namen vorher besetzt.
        let mut number = [0; 16];
        unsafe { CoCreateGuid(&mut number) };
        own.name = format!("com-{:032x}", u128::from_le_bytes(number)).encode_utf16().collect();
    }
    own.name.clone()
}
pub fn name() -> Vec<u16> {
    name_of_own()
}
unsafe fn listener(first: bool) -> Option<u64> {
    const BOTH: u32 = 3;
    const FIRST: u32 = 0x8_0000;
    const MOST: u32 = 255;
    let name = zero(&format!(r"\\.\pipe\{}", String::from_utf16_lossy(&name_of_own())));
    let pipe = CreateNamedPipeW(name.as_ptr(), BOTH | if first { FIRST } else { 0 }, 0, MOST, 4096, 4096, 0, 0);
    (pipe != NO_HANDLE).then_some(pipe)
}
/// Macht das eigene Programm für andere erreichbar.
pub unsafe fn open() -> Result<(), u32> {
    if OWN.lock().who.is_some() {
        return Ok(());
    }
    let answer = broker(CLASS_WHO, |to| to)?;
    let mut from = Reader(&answer);
    let (Some(rank), Some(account)) = (from.number(), from.number()) else { return Err(BAD_MESSAGE) };
    static OPENING: Mutex<()> = Mutex::new(());
    let _one = OPENING.lock();
    if OWN.lock().who.is_some() {
        return Ok(());
    }
    let first = listener(true).ok_or(UNAVAILABLE)?;
    // Ab jetzt laufen hier Threads, `ole32` muss also bleiben.
    LoadLibraryW(zero("ole32.dll").as_ptr());
    OWN.lock().who = Some([rank, account]);
    if !spawn(move || unsafe { listen(first) }) {
        OWN.lock().who = None;
        CloseHandle(first);
        return Err(com::NO_MEMORY);
    }
    Ok(())
}
unsafe fn listen(mut pipe: u64) {
    const ALREADY: u32 = 535;
    loop {
        if ConnectNamedPipe(pipe, 0) != 0 || client::last_error() == ALREADY {
            if !spawn(move || unsafe { serve(pipe) }) {
                CloseHandle(pipe);
            }
        } else {
            CloseHandle(pipe);
        }
        pipe = loop {
            match listener(false) {
                Some(next) => break next,
                None => Sleep(50),
            }
        };
    }
}
/// So viele Aufrufe von außen laufen gerade.
static RUNNING: AtomicU32 = AtomicU32::new(0);
/// Wartet, bis alle ihre Antwort haben. Oft beendet sich ein Programm gleich danach, weil der letzte Aufruf es nicht mehr braucht.
pub unsafe fn finish() {
    // Kommt der Wunsch selbst aus einem Aufruf, endet der vorher nie.
    const LONGEST: u32 = 2000;
    for _ in 0..LONGEST {
        if RUNNING.load(SeqCst) == 0 {
            break;
        }
        Sleep(1);
    }
}
/// So viele Leitungen hat jedes Programm gerade zu uns.
static LINES: Mutex<alloc::collections::BTreeMap<u32, u32>> = Mutex::new(alloc::collections::BTreeMap::new());
/// Darf der herein? Er braucht dasselbe Konto und dieselben Rechte. Administratoren und das System dürfen ohnehin alles voneinander, deshalb reden
/// sie auch miteinander, in beide Richtungen, denn ein Dienst ruft vielleicht zurück.
fn is_welcome([rank, account]: [u32; 2]) -> bool {
    const SYSTEM: u32 = 2;
    OWN.lock().who.is_some_and(|own| own == [rank, account] || own[0] > 0 && rank > 0 && (own[0] == SYSTEM || rank == SYSTEM))
}
unsafe fn serve(pipe: u64) {
    let (mut result, mut who) = ([0; 2], [0u32; 3]);
    let known = NtFsControlFile(pipe, 0, 0, 0, &mut result, nt::pipe::FSCTL_PIPE_CLIENT, core::ptr::null(), 0, who.as_mut_ptr().cast(), 12) == nt::Status::SUCCESS;
    if known && is_welcome([who[1], who[2]]) {
        if let Some(station) = receive(pipe).and_then(|message| Reader(&message).text()) {
            let peer = peer(who[0], station);
            *LINES.lock().entry(peer.process).or_insert(0) += 1;
            while let Some(message) = receive_up_to(pipe, LONGEST_CALL) {
                RUNNING.fetch_add(1, SeqCst);
                let good = send(pipe, &object::answer(In(&message, &peer), pipe));
                RUNNING.fetch_sub(1, SeqCst);
                if !good {
                    break;
                }
            }
            let last = {
                let mut lines = LINES.lock();
                let count = lines.get_mut(&peer.process).map_or(0, |count| {
                    *count -= 1;
                    *count
                });
                if count == 0 {
                    lines.remove(&peer.process);
                }
                count == 0
            };
            if last {
                object::forget(peer.process);
            }
        }
    }
    CloseHandle(pipe);
}
