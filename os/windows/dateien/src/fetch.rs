// SPDX-License-Identifier: GPL-2.0-or-later
//! Lässt eine fremde Datei von einem eigenen Prozess lesen, siehe `serve` in `preview.rs`. Das nehmen auch die Einstellungen.
use alloc::{string::String, vec, vec::Vec};
use client::{kernel32::*, NO_HANDLE};
use core::ptr::null;
use papierkorb::ended;

/// So lange darf es dauern.
const PATIENCE: u32 = 15_000;
pub const TEXT: usize = 32 << 10;
pub const PICTURE: u32 = 1;
pub const LETTERS: u32 = 2;
/// Seiten oder Blätter, gepackt von `leseblatt`
pub const PAPER: u32 = 3;
/// Warum es nichts zu sehen gibt: eines aus `Reason`
pub const REASON: u32 = 4;
/// So viel Text zeigt die große Vorschau.
pub const LONG: usize = 1 << 20;
/// Mehr nimmt niemand vom anderen Prozess an.
const MOST: usize = 256 << 20;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreatePipe(read: *mut u64, write: *mut u64, security: *const [nt::Word; 3], size: u32) -> i32;
    fn CreateThread(security: u64, stack: u64, entry: usize, argument: u64, flags: u32, id: u64) -> u64;
    fn DuplicateHandle(from: u64, handle: u64, to: u64, target: *mut u64, access: u32, inherit: i32, options: u32) -> i32;
    fn SetHandleInformation(handle: u64, mask: u32, flags: u32) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
}
#[allow(dead_code)] // Die Einstellungen nehmen nur Bilder.
pub enum Preview {
    /// Punkte in 0xRRGGBB, dazu Breite und Höhe, und wie groß das Bild wirklich ist
    Picture { pixels: Vec<u32>, width: i32, height: i32, real: (u32, u32) },
    Text(String),
    Paper(Vec<u8>),
    Reason(u32),
    Nothing,
}
/// Beendet den Prozess, wenn er zu lange braucht.
#[bridge::callback]
unsafe extern "system" fn limit(process: u64) -> u32 {
    if WaitForSingleObject(process, PATIENCE) != 0 {
        TerminateProcess(process, 1);
    }
    CloseHandle(process);
    0
}
/// Zeiger und Handles in STARTUPINFOW, dazwischen liegen acht Zahlen mit je 32 Bit und zwei mit 16.
const WORDS: usize = 4 + 32 / size_of::<nt::Word>() + 5;
/// Holt eine Vorschau, die in dieses Quadrat passt. `program` ist „Dateien“, sein Pfad endet mit einer 0. Lief der andere Prozess, fand
/// aber nichts zum Zeigen, ist es `Nothing`. `None` heißt, dass er gar nicht erst dazu kam.
#[allow(dead_code)]
pub unsafe fn fetch(program: &[u16], path: &[u16], side: u32) -> Option<Preview> {
    fetch_in(program, path, (side, side), false)
}
/// Dasselbe für ein Rechteck. Mit `rich` kommen auch Dokumente, mehr Text und der Grund, wenn etwas nicht geht.
#[allow(dead_code)]
pub unsafe fn fetch_in(program: &[u16], path: &[u16], room: (u32, u32), rich: bool) -> Option<Preview> {
    // SECURITY_ATTRIBUTES, vererbbar
    let inherit = [3 * size_of::<nt::Word>() as nt::Word, 0, 1];
    // GENERIC_READ, alles teilen, OPEN_EXISTING
    let file = CreateFileW(ended(path).as_ptr(), 0x8000_0000, 7, inherit.as_ptr() as u64, 3, 0, 0);
    if file == NO_HANDLE {
        return None;
    }
    let (mut read, mut write) = (0, 0);
    if CreatePipe(&mut read, &mut write, &inherit, 0) == 0 {
        CloseHandle(file);
        return None;
    }
    SetHandleInformation(read, 1, 0);
    let mut line = gui::wide(&alloc::format!("Dateien /vorschau {}x{}{}", room.0, room.1, if rich { "+" } else { "" }));
    // STARTUPINFOW mit STARTF_USESTDHANDLES
    let (mut info, mut result) = ([0 as nt::Word; WORDS], [0 as nt::Word; 4]);
    (info[0], info[WORDS - 3], info[WORDS - 2]) = (size_of_val(&info) as nt::Word, file as nt::Word, write as nt::Word);
    info.as_mut_ptr().add(4).cast::<u32>().add(7).write(0x100);
    // CREATE_NO_WINDOW, BELOW_NORMAL_PRIORITY_CLASS
    let started = CreateProcessW(program.as_ptr(), line.as_mut_ptr(), 0, 0, 1, 0x0800_4000, 0, null(), info.as_mut_ptr().cast(), result.as_mut_ptr().cast()) != 0;
    CloseHandle(file);
    CloseHandle(write);
    let mut answer = None;
    if started {
        CloseHandle(result[1].into());
        let process = u64::from(result[0]);
        // Beendet es, wenn es zu lange braucht. Dann endet auch das Lesen unten.
        let mut same = 0;
        if DuplicateHandle(u64::MAX, process, u64::MAX, &mut same, 0, 0, 2) != 0 {
            CloseHandle(CreateThread(0, 0, limit as *const () as usize, same, 0, 0));
        }
        answer = receive(read, room, rich);
        if answer.is_none() {
            TerminateProcess(process, 1);
        }
        CloseHandle(process);
        answer = answer.or(Some(Preview::Nothing));
    }
    CloseHandle(read);
    answer
}
pub unsafe fn read_all(file: u64, target: &mut [u8]) -> bool {
    let mut at = 0;
    while at < target.len() {
        let mut count = 0;
        if ReadFile(file, target[at..].as_mut_ptr(), (target.len() - at).min(1 << 20) as u32, &mut count, 0) == 0 || count == 0 {
            return false;
        }
        at += count as usize;
    }
    true
}
/// Der andere Prozess hat fremde Daten gelesen, also gilt seine Antwort auch nur, wenn sie passt.
unsafe fn receive(read: u64, room: (u32, u32), rich: bool) -> Option<Preview> {
    let mut head = [0u8; 20];
    if !read_all(read, &mut head) {
        return None;
    }
    let [kind, width, height, real_width, real_height] = core::array::from_fn(|i| u32::from_le_bytes([head[4 * i], head[4 * i + 1], head[4 * i + 2], head[4 * i + 3]]));
    match kind {
        PICTURE if (1..=room.0).contains(&width) && (1..=room.1).contains(&height) => {
            let mut data = vec![0u8; 4 * (width * height) as usize];
            let pixels = read_all(read, &mut data).then(|| data.chunks_exact(4).map(|four| u32::from_le_bytes([four[0], four[1], four[2], 0])).collect())?;
            Some(Preview::Picture { pixels, width: width as i32, height: height as i32, real: (real_width, real_height) })
        }
        LETTERS if width as usize <= 4 * if rich { LONG } else { TEXT } => {
            let mut data = vec![0u8; width as usize];
            read_all(read, &mut data).then(|| Preview::Text(String::from_utf8_lossy(&data).into_owned()))
        }
        PAPER if rich && width as usize <= MOST => {
            let mut data = Vec::new();
            data.try_reserve_exact(width as usize).ok()?;
            data.resize(width as usize, 0);
            read_all(read, &mut data).then_some(Preview::Paper(data))
        }
        REASON if rich => Some(Preview::Reason(width)),
        _ => None,
    }
}
