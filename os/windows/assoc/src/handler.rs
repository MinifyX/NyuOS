// SPDX-License-Identifier: GPL-2.0-or-later
//! Menüeinträge, die eine Bibliothek ausrechnet (`ExplorerCommandHandler`). Sie läuft nie im Dateimanager, sondern in
//! `oeffnen.exe`: Stürzt sie ab oder hängt sie, fehlt nur ihr Eintrag.
use crate::{wide, Verb, QUOTE};
use alloc::{string::String, vec::Vec};
use client::{kernel32::*, Started, Startup};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreatePipe(read: *mut u64, write: *mut u64, security: *const [nt::Word; 3], size: u32) -> i32;
    fn SetHandleInformation(handle: u64, mask: u32, flags: u32) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn GetTickCount64() -> u64;
}
const HELPER: &str = r"C:\Windows\System32\oeffnen.exe";
/// So lange wartet das Menü höchstens, auf alle zusammen.
const PATIENCE: u64 = 3_000;
/// Mehr Zeichen passen nicht in eine Befehlszeile, etwas bleibt für den Anfang frei.
const LONGEST: usize = 32_000;
/// So viel steht höchstens in der Antwort. Es passt immer in die Leitung, also wartet der Helfer nie aufs Schreiben.
const ANSWER: usize = 1024;

/// Befehl für eine Klasse
pub(crate) fn command(class: &[u16]) -> Vec<u16> {
    [&wide(&alloc::format!("\"{HELPER}\" /befehl ")), class].concat()
}
/// Der Befehl mit allen Dateien auf einmal, bei sehr vielen auf mehrere verteilt
pub fn lines(command: &[u16], paths: &[Vec<u16>]) -> Vec<Vec<u16>> {
    let mut all: Vec<Vec<u16>> = Vec::new();
    for path in paths {
        if all.last().is_none_or(|line| line.len() + path.len() + 3 > LONGEST) {
            all.push(command.to_vec());
        }
        let line = all.last_mut().unwrap();
        line.extend([b' '.into(), QUOTE]);
        line.extend(path);
        line.push(QUOTE);
    }
    all
}
/// Fragt die Bibliotheken, wie ihre Einträge für diese Dateien heißen. Was sich versteckt oder nicht antwortet, fällt weg.
///
/// # Safety
/// Startet nur Programme.
pub unsafe fn ask(verbs: &mut Vec<Verb>, paths: &[Vec<u16>]) {
    let end = GetTickCount64() + PATIENCE;
    // Erst alle starten, dann warten: So dauert es nur so lange wie beim langsamsten.
    let asked: Vec<_> = verbs.iter().map(|verb| verb.together.then(|| start(&verb.command, paths)).flatten()).collect();
    let mut answers = asked.into_iter().map(|one| one.and_then(|one| answer(one, end))).collect::<Vec<_>>().into_iter();
    verbs.retain_mut(|verb| {
        let answer = answers.next().flatten();
        if !verb.together {
            return true;
        }
        let Some((enabled, title)) = answer else { return false };
        verb.enabled = enabled;
        if !title.is_empty() {
            verb.title = title;
        }
        true
    });
}
unsafe fn start(command: &[u16], paths: &[Vec<u16>]) -> Option<(u64, u64)> {
    let mut line = lines(command, paths).into_iter().next()?;
    line.extend(wide(" /frage"));
    line.push(0);
    // SECURITY_ATTRIBUTES, vererbbar
    let inherit = [3 * size_of::<nt::Word>() as nt::Word, 0, 1];
    let (mut read, mut write) = (0, 0);
    if CreatePipe(&mut read, &mut write, &inherit, 4096) == 0 {
        return None;
    }
    SetHandleInformation(read, 1, 0);
    // STARTF_USESTDHANDLES
    let mut startup = Startup { standard: [0, write as nt::Word, 0], ..Startup::EMPTY };
    startup.window[7] = 0x100;
    let (program, mut result) = (wide(HELPER).into_iter().chain([0]).collect::<Vec<u16>>(), Started::default());
    // CREATE_NO_WINDOW
    let good = CreateProcessW(program.as_ptr(), line.as_mut_ptr(), 0, 0, 1, 0x0800_0000, 0, null(), &startup, &mut result) != 0;
    CloseHandle(write);
    if !good {
        CloseHandle(read);
        return None;
    }
    CloseHandle(client::sign(result.thread));
    Some((client::sign(result.process), read))
}
/// Ob der Eintrag wählbar ist und sein Name
unsafe fn answer((process, read): (u64, u64), end: u64) -> Option<(bool, Vec<u16>)> {
    let mut code = 1;
    if WaitForSingleObject(process, end.saturating_sub(GetTickCount64()) as u32) != 0 {
        TerminateProcess(process, 1);
    } else if GetExitCodeProcess(process, &mut code) == 0 {
        code = 1;
    }
    CloseHandle(process);
    let (mut data, mut count) = ([0u8; ANSWER], 0);
    // Nur wer geantwortet hat, endet mit 0. Sonst käme hier nie etwas an.
    let good = code == 0 && ReadFile(read, data.as_mut_ptr(), ANSWER as u32, &mut count, 0) != 0;
    CloseHandle(read);
    let (&first, title) = data[..count as usize].split_first().filter(|_| good)?;
    // Zeilenumbrüche oder ein Tabulator brächten das Menü durcheinander.
    let title: String = String::from_utf8_lossy(title).chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    Some((first == b'1', wide(title.trim())))
}
