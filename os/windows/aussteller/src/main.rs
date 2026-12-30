// SPDX-License-Identifier: GPL-2.0-or-later
//! `aussteller.exe` holt für den Kernel die beiden Listen des Microsoft Trusted Root Program und die Zertifikate, die noch fehlen.
//!
//! Der Kernel startet es in einem Container, der nur ins Internet darf. Es entscheidet nichts: Ob Microsoft die Listen unterschrieben hat und ob sie
//! neuer sind, prüft der Kernel selbst, siehe `zert::lists`. Deshalb genügt HTTP, so holt sie auch Windows.
//!
//! Der Kernel schickt, wie viele Millisekunden Zeit ist. Zurück kommen die Aussteller, die gesperrten Zertifikate und dann die fehlenden
//! Zertifikate, vor jedem Stück seine Länge in vier Bytes. Eine Liste, die nicht zu bekommen war, ist leer.
#![no_std]
#![no_main]
extern crate alloc;

#[allow(dead_code)]
#[path = "../../winhttp/src/errors.rs"]
mod errors;
#[path = "../../widerruf/src/fetch.rs"]
mod fetch;
#[allow(dead_code)]
#[path = "../../winhttp/src/line.rs"]
mod line;
#[allow(dead_code, unused_imports)]
#[path = "../../winhttp/src/sys.rs"]
mod sys;

use alloc::{collections::BTreeSet, format, string::String, vec::Vec};
use client::{kernel32::*, Mutex};
use fetch::{fetch, left};
use krypto::hash::{Hash, Sha256};
use line::Patience;
use zert::Roots;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn GetStdHandle(which: u32) -> u64;
}
const PLACE: &str = "http://ctldl.windowsupdate.com/msdownload/update/v3/static/trustedr/en/";
/// Mehr nimmt der Kernel nicht an.
const LARGEST: usize = 1 << 20;
const LARGEST_CERTIFICATE: usize = 1 << 14;
const MOST: usize = 1000;
const THREADS: usize = 8;

fn list(name: &str, patience: Patience) -> Vec<u8> {
    fetch(&format!("{PLACE}{name}"), None, LARGEST, patience).and_then(|cab| ordner::cabinet::only(&cab, LARGEST)).unwrap_or_default()
}
struct Work {
    /// SHA-1 und SHA-256
    missing: Mutex<Vec<([u8; 20], [u8; 32])>>,
    found: Mutex<Vec<Vec<u8>>>,
    patience: Patience,
}
unsafe extern "system" fn work(work: *const Work) -> u32 {
    let work = &*work;
    loop {
        let Some((name, sum)) = work.missing.lock().pop() else { return 0 };
        let name: String = name.iter().map(|byte| format!("{byte:02x}")).collect();
        let raw = fetch(&format!("{PLACE}{name}.crt"), None, LARGEST_CERTIFICATE, work.patience);
        if let Some(raw) = raw.filter(|raw| Sha256::of(&[raw]) == sum) {
            work.found.lock().push(raw);
        }
    }
}

#[no_mangle]
unsafe extern "C" fn start() -> ! {
    let (mut time, mut count) = ([0; 4], 0);
    if ReadFile(GetStdHandle(-10i32 as u32), time.as_mut_ptr(), 4, &mut count, 0) == 0 || count != 4 {
        ExitProcess(1);
    }
    let patience = Patience::new(0, u32::from_le_bytes(time).clamp(1, 600_000) as i32);
    let (roots, blocked) = (list("authrootstl.cab", patience), list("disallowedcertstl.cab", patience));
    let known: BTreeSet<[u8; 32]> = Roots::for_programs(secure::program_roots()).iter().map(|one| Sha256::of(&[one.raw()])).collect();
    let mut missing = zert::lists::wanted(&roots).unwrap_or_default();
    missing.retain(|one| !known.contains(&one.1));
    missing.truncate(MOST);
    let job = Work { missing: Mutex::new(missing), found: Mutex::new(Vec::new()), patience };
    let threads: Vec<u64> = (0..THREADS).map(|_| sys::CreateThread(0, 0, work as *const () as u64, &raw const job as u64, 0, &mut 0)).collect();
    for thread in threads.into_iter().filter(|&thread| thread != 0) {
        // Namen suchen kennt keine Zeitgrenze. Fehlt danach etwas, merkt es der Kernel.
        sys::WaitForMultipleObjects(1, &(thread as nt::Word), 1, (left(patience) + 300) as u32);
    }
    let mut out = Vec::new();
    for part in [&roots, &blocked].into_iter().chain(job.found.lock().iter()) {
        out.extend((part.len() as u32).to_le_bytes());
        out.extend_from_slice(part);
    }
    let mut rest = &out[..];
    while !rest.is_empty() && WriteFile(GetStdHandle(-11i32 as u32), rest.as_ptr(), rest.len().min(1 << 15) as u32, &mut count, 0) != 0 {
        rest = &rest[count as usize..];
    }
    ExitProcess(0)
}
