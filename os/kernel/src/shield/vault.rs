// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Quarantäne: Funde liegen verschlüsselt in einem Ordner, in den kein Programm hineinsieht, und kommen nur auf Wunsch zurück.
//!
//! Aufbau: Kennung, acht zufällige Bytes, dann Stücke aus Länge, Prüfwert und verschlüsseltem Inhalt. Das erste nennt, woher die Datei kommt.
//! Stück und Datei gehen in die Einmalzahl ein, deshalb lassen sich Stücke nicht vertauschen.
use super::{sum, Find, Finding, ROUND, SETTINGS};
use crate::{fat::{self, Change, File, Request, Start}, println, random, scheduler::Mutex, time::SystemTime};
use alloc::{format, string::String, vec, vec::Vec};
use core::sync::atomic::Ordering::Relaxed;
use krypto::chacha;
use nt::{access::{DELETE, FILE_ALL, FILE_READ_DATA, FILE_WRITE_ATTRIBUTES}, shield::*, Status, FILE_ATTRIBUTE_READONLY, FILE_CREATE};

const FOLDER: &str = r"C:\Windows\Virenschutz\Quarantäne";
const MAGIC: &[u8; 8] = b"NyuHaft1";
const PIECE: usize = 1 << 16;
/// Länge und Prüfwert vor jedem Stück
const HEAD: usize = 4 + 16;

#[derive(Clone)]
pub struct Kept {
    pub number: u64,
    pub time: u64,
    pub size: u64,
    pub user: u32,
    pub name: String,
    pub path: String,
    sum: [u8; 32],
}
static ALL: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
/// Zurückholen, löschen und wegschließen geht nacheinander.
static TURN: Mutex<()> = Mutex::new(());

pub fn all() -> Vec<Kept> {
    ALL.lock().clone()
}
pub fn find(number: u64) -> Result<Kept, Status> {
    ALL.lock().iter().find(|kept| kept.number == number).cloned().ok_or(Status::NOT_FOUND)
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
fn place(number: u64) -> String {
    format!("{FOLDER}\\{number:016x}.haft")
}
/// Liest, was schon darin liegt.
pub fn init() {
    // Sonst läse es auch mit, was gerade erst hineinkommt und vielleicht gleich wieder geht.
    let _turn = TURN.lock();
    if let Err(status) = fat::make_locked(FOLDER) {
        println!("Keine Quarantäne: {}", status.text());
        return;
    }
    let Ok(folder) = fat::open(&wide(FOLDER)) else { return };
    let mut numbers = Vec::new();
    let listed = folder.list(|name, _| {
        numbers.extend(String::from_utf16_lossy(name.text()).strip_suffix(".haft").and_then(|name| u64::from_str_radix(name, 16).ok()));
        false // weiter
    });
    if let Err(status) = listed {
        println!("Quarantäne nur zum Teil gelesen: {}", status.text());
    }
    let mut all: Vec<Kept> = numbers.into_iter().filter_map(|number| {
        let unreadable = |status: Status| println!("Fund {number:016x} nicht lesbar: {}", status.text());
        let mut file = Sealed::open(number).map_err(unreadable).ok()?;
        let head = file.next().map_err(unreadable).ok()?;
        let text = core::str::from_utf8(&head).ok()?;
        let mut parts = text.splitn(6, '\t');
        let mut next = || parts.next();
        Some(Kept { number, time: next()?.parse().ok()?, size: next()?.parse().ok()?, user: next()?.parse().ok()?, sum: super::from_hex(next()?)?, name: next()?.into(), path: next()?.into() })
    }).collect();
    all.sort_by_key(|kept| core::cmp::Reverse(kept.time));
    *ALL.lock() = all;
}

struct Sealed {
    file: File,
    key: [u8; 32],
    salt: [u8; 8],
    count: u32,
    at: u64,
}
impl Sealed {
    fn create(number: u64) -> Result<Self, Status> {
        let request = Request { access: FILE_ALL, share: 0, disposition: FILE_CREATE, ..Request::reading() };
        let (file, ..) = fat::open_as(&wide(&place(number)), None, &request)?;
        let salt = random::next().to_le_bytes();
        put(&file, 0, &[&MAGIC[..], &salt].concat())?;
        Ok(Sealed { file, key: SETTINGS.lock().key, salt, count: 0, at: 16 })
    }
    fn open(number: u64) -> Result<Self, Status> {
        let file = fat::open(&wide(&place(number)))?;
        let head = get(&file, 0, 16)?;
        if head[..8] != MAGIC[..] {
            return Err(Status::FILE_CORRUPT);
        }
        Ok(Sealed { file, key: SETTINGS.lock().key, salt: head[8..].try_into().unwrap(), count: 0, at: 16 })
    }
    fn nonce(&mut self) -> [u8; 12] {
        let mut nonce = [0; 12];
        nonce[..8].copy_from_slice(&self.salt);
        nonce[8..].copy_from_slice(&self.count.to_le_bytes());
        self.count += 1;
        nonce
    }
    fn add(&mut self, bytes: &[u8]) -> Result<(), Status> {
        let mut whole = vec![0; HEAD + bytes.len()];
        whole[..4].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        whole[HEAD..].copy_from_slice(bytes);
        let nonce = self.nonce();
        let tag = chacha::seal(&self.key, &nonce, &[], &mut whole[HEAD..]);
        whole[4..HEAD].copy_from_slice(&tag);
        put(&self.file, self.at, &whole)?;
        self.at += whole.len() as u64;
        Ok(())
    }
    fn next(&mut self) -> Result<Vec<u8>, Status> {
        let head = get(&self.file, self.at, HEAD)?;
        let length = u32::from_le_bytes(head[..4].try_into().unwrap()) as usize;
        if length > PIECE.max(1 << 17) {
            return Err(Status::FILE_CORRUPT);
        }
        let mut bytes = get(&self.file, self.at + HEAD as u64, length)?;
        self.at += (HEAD + length) as u64;
        let nonce = self.nonce();
        if !chacha::open(&self.key, &nonce, &[], &mut bytes, head[4..].try_into().unwrap()) {
            return Err(Status::FILE_CORRUPT);
        }
        Ok(bytes)
    }
}
fn put(file: &File, at: u64, bytes: &[u8]) -> Result<(), Status> {
    let mut rest = bytes;
    file.write(Start::At(at), bytes.len() as u64, |place| {
        let (now, later) = rest.split_at(place.len());
        place.copy_from_slice(now);
        rest = later;
        Ok(())
    }).map(drop)
}
fn get(file: &File, at: u64, length: usize) -> Result<Vec<u8>, Status> {
    let mut bytes = Vec::with_capacity(length);
    file.read(at, length as u64, |piece| {
        bytes.extend_from_slice(piece);
        Ok(())
    })?;
    if bytes.len() == length { Ok(bytes) } else { Err(Status::FILE_CORRUPT) }
}

/// Schließt einen Fund weg und löscht ihn dort, wo er lag. `DELETE_PENDING`: Dort liegt inzwischen etwas anderes.
pub(super) fn take_in(finding: &Finding) -> Result<(), Status> {
    let _turn = TURN.lock();
    let number = random::next() >> 1;
    let path = super::shown_path(&finding.file);
    let done = store(finding, number, &path).and_then(|kept| {
        // Wer die Liste liest, sieht nie eine Datei, die weder dort noch an ihrem Platz ist.
        let mut all = ALL.lock();
        remove(finding, &path)?;
        all.insert(0, kept);
        Ok(())
    });
    match done {
        Ok(()) => Ok(()),
        Err(status) => {
            let _ = fat::discard(&place(number));
            // Beim Lesen hieß es vielleicht nur, dass es die Datei nicht mehr gibt.
            Err(if is_same(finding) { status } else { Status::DELETE_PENDING })
        }
    }
}
fn is_same(finding: &Finding) -> bool {
    !finding.file.is_gone() && finding.file.version() == finding.version
}
fn store(finding: &Finding, number: u64, path: &str) -> Result<Kept, Status> {
    let file = &finding.file;
    let size = u64::from(file.size());
    let kept = Kept { number, time: SystemTime::now().0, size, user: finding.user, name: finding.name.clone(), path: path.into(), sum: sum(file)? };
    let mut sealed = Sealed::create(number)?;
    sealed.add(format!("{}\t{}\t{}\t{}\t{}\t{}", kept.time, kept.size, kept.user, super::hex(&kept.sum), kept.name, kept.path).as_bytes())?;
    let mut at = 0;
    while at < size {
        let piece = get(file, at, PIECE.min((size - at) as usize))?;
        sealed.add(&piece)?;
        at += piece.len() as u64;
    }
    sealed.file.flush()?;
    Ok(kept)
}
fn remove(finding: &Finding, path: &str) -> Result<(), Status> {
    let request = Request { access: DELETE | FILE_READ_DATA | FILE_WRITE_ATTRIBUTES, ..Request::reading() };
    let (file, ..) = fat::open_as(&wide(path), None, &request)?;
    if !file.is_same(&finding.file) || !is_same(finding) {
        return Err(Status::DELETE_PENDING);
    }
    let attributes = file.entry().attributes();
    if attributes & FILE_ATTRIBUTE_READONLY != 0 {
        file.change(&Change { attributes: Some(attributes & !FILE_ATTRIBUTE_READONLY), ..Change::default() })?;
    }
    file.set_delete(true)
}

/// Legt eine Datei wieder dorthin, wo sie war. Derselbe Inhalt gilt von da an als erlaubt.
pub fn restore(number: u64) -> Result<(), Status> {
    let _turn = TURN.lock();
    let kept = find(number)?;
    let mut sealed = Sealed::open(number)?;
    sealed.next()?;
    SETTINGS.lock().allowed.insert(kept.sum);
    ROUND.fetch_add(1, Relaxed);
    let mut write = || {
        let request = Request { access: FILE_ALL, share: 0, disposition: FILE_CREATE, ..Request::reading() };
        let (file, ..) = fat::open_as(&wide(&kept.path), None, &request)?;
        let mut copy = || {
            let mut at = 0;
            while at < kept.size {
                let piece = sealed.next()?;
                if piece.is_empty() {
                    return Err(Status::FILE_CORRUPT);
                }
                put(&file, at, &piece)?;
                at += piece.len() as u64;
            }
            file.flush()
        };
        let done = copy();
        if done.is_err() {
            let _ = file.set_delete(true);
        }
        done
    };
    if let Err(status) = write() {
        SETTINGS.lock().allowed.remove(&kept.sum);
        return Err(status);
    }
    finish(kept, DONE_RESTORED)
}
pub fn delete(number: u64) -> Result<(), Status> {
    let _turn = TURN.lock();
    finish(find(number)?, DONE_DELETED)
}
fn finish(kept: Kept, done: u32) -> Result<(), Status> {
    fat::discard(&place(kept.number))?;
    ALL.lock().retain(|one| one.number != kept.number);
    let kind = if done == DONE_RESTORED { crate::events::kind::THREAT_RESTORED } else { crate::events::kind::THREAT_DELETED };
    crate::events::add(crate::events::SECURITY, crate::events::INFORMATION, kind, None, vec![kept.name.clone(), kept.path.clone()]);
    super::record(Find { time: SystemTime::now().0, user: kept.user, origin: FOUND_SCAN, done, name: kept.name, path: kept.path });
    Ok(())
}
