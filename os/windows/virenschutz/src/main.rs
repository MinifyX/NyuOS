// SPDX-License-Identifier: GPL-2.0-or-later
//! `virenschutz.exe` prüft Dateien für den Kernel, siehe dort `shield`. Nur der Kernel startet es, und nur ihm antwortet es.
//!
//! Es läuft in einem Container ohne Netz und liest von sich aus nichts als seine Signaturen. Den Inhalt der Dateien bekommt es über
//! `NyuShieldWork` und erfährt dabei weder Namen noch Ort. Wer es mit einer kaputten Datei übernimmt, gewinnt also fast nichts.
//!
//! Womit geprüft wird, steht nur in `examine`. Ein anderer Prüfer, etwa ClamAV als eigenes Programm, käme dort dazu.
#![no_std]
#![no_main]
extern crate alloc;

use alloc::{string::String, vec, vec::Vec};
use client::{kernel32::*, ntdll, Found, NO_HANDLE};
use nt::{shield::*, Status};
use signaturen::{Base, Kind, Source};

const FOLDER: &str = r"C:\Windows\Virenschutz\Signaturen";

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn CreateThread(security: u64, stack: u64, entry: u64, argument: u64, flags: u32, id: *mut u32) -> u64;
}

fn work(action: u32, number: u64, offset: u64, buffer: &mut [u8]) -> Result<[u64; 2], Status> {
    let mut result = [0; 2];
    let status = unsafe { ntdll::NyuShieldWork(action, number, offset, buffer.as_mut_ptr(), buffer.len() as u64, &mut result) };
    if status == Status::SUCCESS { Ok(result) } else { Err(status) }
}
/// Die Datei, die der Kernel geprüft haben will
struct Job {
    number: u64,
    size: u64,
}
impl Source for Job {
    fn size(&self) -> u64 {
        self.size
    }
    fn read(&mut self, at: u64, to: &mut [u8]) -> Option<usize> {
        let mut done = 0;
        while done < to.len() {
            let end = to.len().min(done + SHIELD_PIECE);
            match work(SHIELD_READ, self.number, at + done as u64, &mut to[done..end]).ok()?[0] as usize {
                0 => break,
                count => done += count,
            }
        }
        Some(done)
    }
}
/// Eine offene Datei mit Signaturen
struct List {
    handle: u64,
    size: u64,
}
impl Source for List {
    fn size(&self) -> u64 {
        self.size
    }
    fn read(&mut self, at: u64, to: &mut [u8]) -> Option<usize> {
        let mut done = 0;
        while done < to.len() {
            let place = at + done as u64;
            let overlapped = client::Overlapped { offset: [place as u32, (place >> 32) as u32], ..Default::default() };
            let mut count = 0;
            let ok = unsafe { ReadFile(self.handle, to[done..].as_mut_ptr(), (to.len() - done) as u32, &mut count, &raw const overlapped as u64) } != 0;
            const END: u32 = 38;
            if !ok && client::last_error() != END {
                return None;
            }
            if !ok || count == 0 {
                break;
            }
            done += count as usize;
        }
        Some(done)
    }
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// Namen und Arten aller Listen, in fester Reihenfolge
fn names() -> Vec<(Vec<u16>, Kind)> {
    let mut all = Vec::new();
    let mut found = Found::EMPTY;
    let search = unsafe { FindFirstFileW(wide(&alloc::format!("{FOLDER}\\*")).as_ptr(), &mut found) };
    if search == NO_HANDLE {
        return all;
    }
    loop {
        let name = String::from_utf16_lossy(found.name());
        if let Some(kind) = Kind::of(&name).filter(|_| !found.is_folder()) {
            all.push((wide(&alloc::format!("{FOLDER}\\{name}")), kind));
        }
        if unsafe { FindNextFileW(search, &mut found) } == 0 {
            break;
        }
    }
    unsafe { FindClose(search) };
    all.sort_by(|one, other| one.0.cmp(&other.0));
    all
}
fn open(names: &[(Vec<u16>, Kind)]) -> Option<Vec<List>> {
    const GENERIC_READ: u32 = 1 << 31;
    names.iter().map(|(name, _)| unsafe {
        // Nur Lesen teilen: Tauscht jemand die Liste aus, während sie gebraucht wird, stimmten die Stellen nicht mehr.
        let handle = CreateFileW(name.as_ptr(), GENERIC_READ, 1, 0, 3, 0, 0);
        let mut size = 0;
        (handle != NO_HANDLE && GetFileSizeEx(handle, &mut size) != 0).then_some(List { handle, size })
    }).collect()
}
fn load(names: &[(Vec<u16>, Kind)]) -> Option<Base> {
    let (mut base, mut lists) = (Base::default(), open(names)?);
    for kind in [Kind::Files, Kind::Sections] {
        let bytes: u64 = lists.iter().zip(names).filter(|(_, name)| name.1 == kind).map(|(list, _)| list.size).sum();
        if bytes != 0 {
            base.expect(kind, bytes)?;
        }
    }
    for (list, (_, kind)) in lists.iter_mut().zip(names) {
        base.load(*kind, list)?;
    }
    lists.iter().for_each(|list| unsafe { CloseHandle(list.handle); });
    Some(base)
}
fn examine(base: &Base, lists: &mut [List], job: &mut Job) -> Result<Option<String>, ()> {
    base.scan(job, lists)
}

struct Shared {
    base: Base,
    names: Vec<(Vec<u16>, Kind)>,
}
/// `only_urgent` 1: Dieser Thread bleibt für Programme frei, die gerade starten wollen. Sonst warteten sie auf den Rest.
fn serve(shared: &Shared, only_urgent: u64) -> Option<()> {
    let mut lists = open(&shared.names)?;
    loop {
        let [number, size] = work(SHIELD_WAIT, only_urgent, 0, &mut []).ok()?;
        let result = examine(&shared.base, &mut lists, &mut Job { number, size });
        let (state, mut name) = match result {
            Ok(None) => (SHIELD_CLEAN, Vec::new()),
            Ok(Some(name)) => (SHIELD_INFECTED, name.into_bytes()),
            Err(()) => (SHIELD_UNKNOWN, Vec::new()),
        };
        // Der Auftrag kann inzwischen weg sein, etwa weil jemand den Schutz abschaltet.
        let _ = work(SHIELD_ANSWER, number, state, &mut name);
    }
}
unsafe extern "system" fn urgent(shared: *const Shared) -> u32 {
    serve(&*shared, 1);
    ExitProcess(1)
}

#[no_mangle]
unsafe extern "C" fn start() -> ! {
    let names = names();
    let Some(base) = load(&names) else { ExitProcess(2) };
    let mut result = [0; 2];
    ntdll::NyuShieldWork(SHIELD_READY, base.count.into(), base.skipped.into(), vec![0u8; 0].as_mut_ptr(), base.memory() as u64, &mut result);
    let shared = Shared { base, names };
    if CreateThread(0, 0, urgent as *const () as u64, &raw const shared as u64, 0, &mut 0) != 0 {
        serve(&shared, 0);
    }
    ExitProcess(1)
}
