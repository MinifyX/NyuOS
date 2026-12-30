// SPDX-License-Identifier: GPL-2.0-or-later
//! Welchen Ausstellern NyuOS bei Programmen glaubt und welche Zertifikate nirgends gelten: die beiden Listen des Microsoft Trusted Root Program.
//!
//! Eine Fassung bringt NyuOS mit. Einmal am Tag holt `aussteller.exe` im Container die neuen, der Kernel prüft selbst, ob sie von Microsoft und
//! neuer sind (`zert::lists`). Abschalten lässt sich das wie bei Windows mit `DisableRootAutoUpdate`.
//!
//! Programme lesen die Listen auch. Damit niemand die neuen aufhält, indem er die alten offen lässt, liegen sie erst als `.neu` da. Die liest nur
//! der Kernel, und für ihn gelten sie sofort. Für alle anderen ersetzen sie die alten, sobald es geht.
use crate::{fat::{self, Request}, helper, network, println, scheduler::{self, sleep_until, Mutex, NORMAL}, security::Token, time::{self, SystemTime, SECOND}};
use alloc::{format, sync::Arc, vec::Vec};
use nt::{access::*, Status};
use krypto::hash::{Hash, Sha256};
use zert::{lists::{self, ANCHOR}, Roots};

const ROOTS: &str = r"C:\Windows\Aussteller";
const BLOCKED: &str = r"C:\Windows\Gesperrt";
/// Prüfsummen aller Aussteller aus der letzten Liste, die der Kernel selbst von Microsoft angenommen hat, je 32 Bytes
const TAKEN: &str = r"C:\Windows\Aussteller.sum";
const TAKEN_NEW: &str = r"C:\Windows\Aussteller.stm";
const SWITCH: &str = r"C:\Windows\Registry\Software\Policies\Microsoft\SystemCertificates\AuthRoot\=DisableRootAutoUpdate";
/// Erst soll die Uhr stimmen, sonst scheinen die Listen aus der Zukunft zu kommen.
const FIRST: u64 = 60 * SECOND;
const PERIOD: u64 = 24 * 3600 * SECOND;
/// Nach einem Fehlschlag
const AGAIN: u64 = 3600 * SECOND;
/// Beim ersten Mal sind es vielleicht hunderte Zertifikate.
const HELP: u64 = 120 * SECOND;
const MOST: u32 = 4 << 20;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
fn load(place: &str) -> Vec<u8> {
    ["neu", "bin"].iter().find_map(|end| fat::open(&wide(&format!("{place}.{end}"))).and_then(|file| file.load()).ok()).unwrap_or_default()
}
/// Fast ein halbes Megabyte. Das bei jeder Unterschrift neu vom Datenträger zu lesen, dauerte länger als die Prüfung.
static KEPT: Mutex<Option<Arc<Roots>>> = Mutex::new(None);
/// Womit der Kernel Unterschriften von Programmen prüft
pub fn roots() -> Arc<Roots> {
    let mut kept = KEPT.lock();
    if let Some(roots) = &*kept {
        return roots.clone();
    }
    let roots = Arc::new(Roots::for_programs(load(ROOTS)).with_blocked(load(BLOCKED)));
    // Ging das Lesen schief, dann beim nächsten Mal noch einmal.
    if roots.raw().next().is_some() {
        *kept = Some(roots.clone());
    }
    roots
}
/// Wer bei Programmen als Aussteller gilt und wen davon der Kernel selbst von Microsoft hat, für `watch`
pub fn listed() -> (Roots, Vec<u8>) {
    (Roots::for_programs(load(ROOTS)), fat::open(&wide(TAKEN)).and_then(|file| file.load()).unwrap_or_default())
}
/// Gibt eine neue Fassung an alle weiter. Klappt das nicht, weil gerade jemand liest, dann beim nächsten Mal.
fn pass_on(place: &str) -> Result<(), Status> {
    let request = Request { access: FILE_ALL, share: 0, ..Request::reading() };
    let (file, ..) = fat::open_as(&wide(&format!("{place}.neu")), None, &request)?;
    file.rename(&wide(&format!("{place}.bin"))[2..], true, None)
}
fn keep(place: &str, bytes: &[u8]) -> Result<(), Status> {
    fat::replace(&format!("{place}.neu"), &format!("{place}.tmp"), bytes)?;
    *KEPT.lock() = None;
    // Die Liste gilt schon, auch wenn das nicht klappt.
    let _ = pass_on(place);
    Ok(())
}
/// Holt beide Listen. Liefert, welche davon neu ist.
fn renew([roots, blocked]: [&str; 2], anchor: &[u8]) -> Result<[bool; 2], Status> {
    let order = ((HELP * 3 / 4 * 1000 / SECOND) as u32).to_le_bytes();
    let bytes = helper::run("aussteller", &order, Token::collecting()?, HELP, MOST, true)?;
    let (mut rest, mut parts) = (&bytes[..], Vec::new());
    while let Some((length, after)) = rest.split_first_chunk() {
        let (part, after) = after.split_at_checked(u32::from_le_bytes(*length) as usize).ok_or(Status::INVALID_PARAMETER)?;
        parts.push(part);
        rest = after;
    }
    let [new_roots, new_blocked, more @ ..] = &parts[..] else { return Err(Status::INVALID_PARAMETER) };
    if new_roots.is_empty() || new_blocked.is_empty() {
        return Err(Status::OBJECT_NAME_NOT_FOUND);
    }
    let now = (SystemTime::now().0 / 10_000_000).saturating_sub(11_644_473_600);
    let found = [(roots, lists::authorities(new_roots, &load(roots), more, anchor, now)), (blocked, lists::blocked(new_blocked, &load(blocked), anchor, now))];
    for (place, list) in &found {
        if let Some(list) = list {
            // Erst merken, wer dazukommt, sonst hielte `watch` ihn kurz für untergeschoben.
            if *place == ROOTS {
                let sums: Vec<u8> = Roots::for_programs(list.clone()).iter().flat_map(|one| Sha256::of(&[one.raw()])).collect();
                fat::replace(TAKEN, TAKEN_NEW, &sums)?;
            }
            keep(place, list)?;
        }
    }
    Ok(found.map(|(_, list)| list.is_some()))
}
fn is_off() -> bool {
    // Vorn steht die Art, 4 für eine Zahl.
    fat::open(&wide(SWITCH)).and_then(|file| file.load()).is_ok_and(|bytes| bytes == [4, 0, 0, 0, 1, 0, 0, 0])
}
pub fn init() {
    for place in [ROOTS, BLOCKED] {
        let _ = pass_on(place);
    }
    // Im Test ruft er selbst, was er braucht.
    if cfg!(not(feature = "selftest")) {
        scheduler::spawn("Vertrauenslisten", NORMAL, run);
    }
}
fn run() {
    loop {
        sleep_until(time::now() + FIRST);
        if is_off() || network::place().is_none() {
            continue;
        }
        let pause = match renew([ROOTS, BLOCKED], ANCHOR) {
            Ok(new) => {
                if new.contains(&true) {
                    println!("Neue Listen von Microsoft: Aussteller {}, Gesperrt {}", if new[0] { "ja" } else { "nein" }, if new[1] { "ja" } else { "nein" });
                }
                PERIOD
            }
            Err(status) => {
                println!("Listen von Microsoft: {}", status.text());
                AGAIN
            }
        };
        sleep_until(time::now() + pause - FIRST);
    }
}

/// Der Server in `gegennetz.py` liefert erst Listen, die nicht von Microsoft sind, dann gute und danach ältere.
#[cfg(feature = "selftest")]
pub fn test() {
    use zert::{trace, Certificate, Fault, PROGRAMS};
    /// Der 1. April 2026, da gelten alle Zertifikate darin
    const THEN: u64 = 1_775_001_600;
    const PLACES: [&str; 2] = [r"C:\Test\Aussteller", r"C:\Test\Gesperrt"];
    let read = |name: &str| crate::selftest::disk::open(name).unwrap().load().unwrap();
    let (anchor, own) = (read(r"C:\Test\listen-anker.der"), read(r"C:\Test\listen-eigenes.der"));
    let faults = |roots: Roots| trace(Certificate::read(&own).unwrap(), &[], &roots, Some(PROGRAMS), THEN).faults;
    assert!(renew(PLACES, &anchor).unwrap() == [false; 2] && load(PLACES[0]).is_empty() && load(PLACES[1]).is_empty());
    fat::replace(r"C:\Test\Aussteller.bin", r"C:\Test\Aussteller.tmp", b"alt").unwrap();
    // Wer die alte offen lässt, hält die neue nicht auf.
    let held = crate::selftest::disk::open(r"C:\Test\Aussteller.bin").unwrap();
    // Bis dahin liest der Kernel seine Listen nur einmal, danach gelten die neuen sofort.
    let before = roots();
    assert!(before.raw().count() > 300 && Arc::ptr_eq(&before, &roots()));
    assert!(renew(PLACES, &anchor).unwrap() == [true; 2]);
    assert!(!Arc::ptr_eq(&before, &roots()));
    let new = load(PLACES[0]);
    assert!(lists::time_of(&new) == Some(THEN) && read(r"C:\Test\Aussteller.bin") == b"alt");
    drop(held);
    pass_on(PLACES[0]).unwrap();
    assert!(read(r"C:\Test\Aussteller.bin") == new && fat::open(&wide(r"C:\Test\Aussteller.neu")).is_err());
    assert!(faults(Roots::for_programs(new.clone())).is_empty());
    assert!(faults(Roots::for_programs(new.clone()).with_blocked(load(PLACES[1]))).contains(&Fault::Blocked));
    assert!(renew(PLACES, &anchor).unwrap() == [false; 2] && load(PLACES[0]) == new);
    println!("Vertrauenslisten: OK");
}
