// SPDX-License-Identifier: GPL-2.0-or-later
//! Fragt die Dienstverwaltung nach Aufgaben und gibt ihr Aufträge. Was der Fragende darf, entscheidet allein sie.
use crate::wire::{receive, send, Reader, Writer, LONGEST, PIPE};
use alloc::{format, string::String, vec::Vec};
use client::{kernel32::{CloseHandle, CreateFileW, GetTickCount64, Sleep}, last_error};

// Aufträge, siehe `tasks.rs`
pub const LIST: u32 = 100;
pub const GET: u32 = 101;
pub const SET: u32 = 102;
pub const DELETE: u32 = 103;
pub const NEW_FOLDER: u32 = 104;
pub const DELETE_FOLDER: u32 = 105;
pub const RUN: u32 = 106;
pub const STOP: u32 = 107;
pub const ENABLE: u32 = 108;
pub const RENAME: u32 = 110;

const INVALID: u32 = 0x8007_0057;
const UNREACHABLE: u32 = 0x8007_06ba;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
pub fn ask(message: Writer) -> Result<Vec<u8>, u32> {
    const READ_WRITE: u32 = 0xc000_0000;
    const EXISTING: u32 = 3;
    const BUSY: u32 = 231;
    if message.0.len() > LONGEST {
        return Err(INVALID);
    }
    let begin = unsafe { GetTickCount64() };
    let pipe = loop {
        let pipe = unsafe { CreateFileW(wide(PIPE).as_ptr(), READ_WRITE, 0, 0, EXISTING, 0, 0) };
        if pipe != u64::MAX {
            break pipe;
        }
        // Wie bei den Diensten: kurz nach dem Start warten, zwischen zwei Anfragen anderer länger.
        if unsafe { GetTickCount64() } - begin > if last_error() == BUSY { 30_000 } else { 2000 } {
            return Err(UNREACHABLE);
        }
        unsafe { Sleep(5) };
    };
    let answer = send(pipe, &message.0).then(|| receive(pipe)).flatten();
    unsafe { CloseHandle(pipe) };
    let answer = answer.ok_or(UNREACHABLE)?;
    let mut answer = Reader(&answer);
    match answer.number().ok_or(UNREACHABLE)? {
        0 => Ok(answer.0.to_vec()),
        error => Err(error),
    }
}
pub fn to(kind: u32, path: &str) -> Writer {
    Writer::new(kind).text(&path.encode_utf16().collect::<Vec<u16>>())
}
/// Pfade stehen immer von ganz oben. Der oberste Ordner ist leer.
pub fn join(folder: &str, path: &str) -> String {
    let path = path.trim_matches('\\');
    if path.is_empty() { folder.into() } else { format!("{folder}\\{path}") }
}
pub fn last(path: &str) -> &str {
    path.rsplit_once('\\').map_or(path, |(_, name)| name)
}
/// Ordner und Aufgaben darin
pub fn list(folder: &str, hidden: bool) -> Result<[Vec<String>; 2], u32> {
    let answer = ask(to(LIST, folder).number(hidden.into()))?;
    let mut answer = Reader(&answer);
    let mut texts = || answer.texts().map(|all| all.iter().map(|text| String::from_utf16_lossy(text)).collect()).ok_or(UNREACHABLE);
    Ok([texts()?, texts()?])
}
pub struct State {
    pub path: String,
    pub text: String,
    pub state: u32,
    pub result: u32,
    /// Sekunden seit 1970 an der Wand, 0 heißt nie
    pub last: i64,
    pub next: i64,
    /// Darf der Fragende sie ändern?
    pub managed: bool,
    /// Zeit und Ergebnis, das neueste zuletzt
    pub history: Vec<(i64, u32)>,
}
pub fn state(path: &str) -> Result<State, u32> {
    let answer = ask(to(GET, path))?;
    let mut answer = Reader(&answer);
    let mut read = || {
        let mut text = || Some(String::from_utf16_lossy(&answer.text()?));
        let (path, text) = (text()?, text()?);
        let (state, result) = (answer.number()?, answer.number()?);
        let time = |from: &mut Reader| Some(i64::from(from.number()?) | i64::from(from.number()?) << 32);
        let (last, next) = (time(&mut answer)?, time(&mut answer)?);
        let (managed, count) = (answer.number()? != 0, answer.number()?);
        let history = (0..count).map(|_| Some((time(&mut answer)?, answer.number()?))).collect::<Option<_>>()?;
        Some(State { path, text, state, result, last, next, managed, history })
    };
    read().ok_or(UNREACHABLE)
}

/// Alle Aufgaben, die der Fragende sehen darf
pub fn all() -> Result<Vec<State>, u32> {
    let (mut found, mut folders) = (Vec::new(), alloc::vec![String::new()]);
    while let Some(folder) = folders.pop() {
        // Einen Ordner kann inzwischen jemand gelöscht haben, den obersten nicht.
        let [inner, tasks] = match list(&folder, false) {
            Err(error) if folder.is_empty() => return Err(error),
            Err(_) => continue,
            Ok(all) => all,
        };
        folders.extend(inner);
        found.extend(tasks.iter().filter_map(|task| state(task).ok()));
    }
    Ok(found)
}
