// SPDX-License-Identifier: GPL-2.0-or-later
//! `regsvr32` meldet die Klassen einer Bibliothek an oder ab, `rundll32` ruft eine einzelne Funktion darin auf.
//! Beide sind dasselbe Programm und erkennen am eigenen Namen, was zu tun ist.
#![no_std]
#![no_main]
extern crate alloc;
use alloc::{format, string::String, vec::Vec};
use client::{kernel32::*, last_error};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCommandLineW() -> *const u16;
    fn WideCharToMultiByte(page: u32, flags: u32, text: *const u16, length: i32, target: *mut u8, room: i32, other: u64, used: u64) -> i32;
    fn ExitProcess(code: u32) -> !;
    fn LoadLibraryExW(name: *const u16, file: u64, flags: u32) -> u64;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn MessageBoxW(owner: u64, text: *const u16, title: *const u16, kind: u32) -> i32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn OleInitialize(reserved: u64) -> u32;
    fn OleUninitialize();
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// Erstes Wort und was danach noch kommt. Anführungszeichen halten es zusammen.
fn word(line: &str) -> (String, &str) {
    let line = line.trim_start_matches([' ', '\t']);
    let mut inside = false;
    let end = line.find(|c| {
        inside ^= c == '"';
        !inside && matches!(c, ' ' | '\t')
    }).unwrap_or(line.len());
    (line[..end].replace('"', ""), &line[end..])
}
unsafe fn tell(title: &str, text: &str, good: bool) {
    MessageBoxW(0, wide(text).as_ptr(), wide(title).as_ptr(), if good { 0x40 } else { 0x10 });
}
unsafe fn narrow(text: &[u16]) -> Vec<u8> {
    let mut result = alloc::vec![0; 4 * text.len()];
    WideCharToMultiByte(0, 0, text.as_ptr(), text.len() as i32, result.as_mut_ptr(), result.len() as i32, 0, 0);
    result
}
unsafe fn find(module: u64, name: &str) -> u64 {
    let name: Vec<u8> = name.bytes().chain([0]).collect();
    GetProcAddress(module, name.as_ptr())
}

#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    let line = String::from_utf16_lossy(base::text::slice(GetCommandLineW()));
    let (_, rest) = word(&line);
    let mut own = [0u16; 1024];
    let length = GetModuleFileNameW(0, own.as_mut_ptr(), 1024) as usize;
    let code = match String::from_utf16_lossy(&own[..length]).to_lowercase().ends_with("rundll32.exe") {
        true => call(rest),
        false => register(rest),
    };
    ExitProcess(code)
}

const USAGE: &str = "regsvr32 [/u] [/s] [/n] [/i[:Angaben]] Bibliothek\n\n/u  Abmelden statt anmelden\n/s  Nichts anzeigen\n\
    /i  Zusätzlich DllInstall aufrufen\n/n  DllRegisterServer nicht aufrufen, geht nur mit /i";
/// Endzahl wie bei Windows: 1 falsche Angaben, 2 COM geht nicht, 3 Bibliothek lädt nicht, 4 Funktion fehlt, 5 sie scheiterte
unsafe fn register(mut rest: &str) -> u32 {
    let (mut remove, mut silent, mut skip, mut wrong) = (false, false, false, false);
    let (mut install, mut files) = (None, Vec::new());
    loop {
        let (text, after) = word(rest);
        rest = after;
        if text.is_empty() {
            break;
        }
        let Some(switch) = text.strip_prefix(['/', '-']) else {
            files.push(text);
            continue;
        };
        match switch.to_lowercase().split_once(':').map_or(&*switch.to_lowercase(), |(name, _)| name) {
            "u" => remove = true,
            "s" => silent = true,
            "n" => skip = true,
            "i" => install = Some(String::from(switch.get(2..).unwrap_or(""))),
            _ => wrong = true,
        }
    }
    let show = |text: &str, good: bool| if !silent {
        tell("regsvr32", text, good);
    };
    if wrong || files.is_empty() || skip && install.is_none() {
        show(USAGE, false);
        return 1;
    }
    if OleInitialize(0) as i32 & i32::MIN != 0 {
        show("COM ließ sich nicht starten.", false);
        return 2;
    }
    // Scheitern mehrere, zählt der frühere Schritt.
    let mut worst = 0;
    for file in &files {
        let (code, text) = one(file, remove, skip, install.as_deref());
        if code != 0 && (worst == 0 || code < worst) {
            worst = code;
        }
        show(&text, code == 0);
    }
    OleUninitialize();
    worst
}
unsafe fn one(file: &str, remove: bool, skip: bool, install: Option<&str>) -> (u32, String) {
    let module = LoadLibraryExW(wide(file).as_ptr(), 0, 8);
    if module == 0 {
        return (3, format!("{file} ließ sich nicht laden (Fehler {}).", last_error()));
    }
    let plain = |name: &str| match find(module, name) {
        0 => Err((4, format!("{file} hat keine Funktion {name} und lässt sich damit nicht an- oder abmelden."))),
        entry => match core::mem::transmute::<nt::Word, unsafe extern "system" fn() -> u32>(entry as nt::Word)() {
            code if code as i32 >= 0 => Ok(()),
            code => Err((5, format!("{name} in {file} meldet den Fehler 0x{code:08x}."))),
        },
    };
    let more = || match (install, find(module, "DllInstall")) {
        (None, _) => Ok(()),
        (_, 0) => Err((4, format!("{file} hat keine Funktion DllInstall."))),
        (Some(text), entry) => {
            let work: unsafe extern "system" fn(i32, *const u16) -> u32 = core::mem::transmute(entry as usize);
            match work((!remove).into(), wide(text).as_ptr()) {
                code if code as i32 >= 0 => Ok(()),
                code => Err((5, format!("DllInstall in {file} meldet den Fehler 0x{code:08x}."))),
            }
        }
    };
    // Beim Abmelden rückwärts
    let done = match (skip, remove) {
        (true, _) => more(),
        (false, false) => plain("DllRegisterServer").and_then(|()| more()),
        (false, true) => more().and_then(|()| plain("DllUnregisterServer")),
    };
    match done {
        Ok(()) => (0, format!("{file} ist {}.", if remove { "abgemeldet" } else { "angemeldet" })),
        Err(error) => error,
    }
}

/// `rundll32 Bibliothek,Funktion Angaben`. Eine Funktion mit `W` am Namen bekommt die Angaben als UTF-16.
unsafe fn call(rest: &str) -> u32 {
    let (first, mut more) = word(rest);
    let Some((file, name)) = first.split_once(',') else {
        if !first.is_empty() {
            tell("rundll32", &format!("In „{first}“ fehlt hinter der Bibliothek ein Komma und die Funktion."), false);
        }
        return 0;
    };
    // Zwischen Komma und Funktion darf Platz sein.
    let mut name = String::from(name);
    if name.is_empty() {
        (name, more) = word(more);
    }
    let module = LoadLibraryW(wide(file).as_ptr());
    if module == 0 {
        tell("rundll32", &format!("{file} ließ sich nicht laden (Fehler {}).", last_error()), false);
        return 0;
    }
    let text = more.trim_start_matches([' ', '\t']);
    let number = name.strip_prefix('#').and_then(|number| number.parse::<u16>().ok());
    let (entry, is_wide) = match number {
        Some(number) => (GetProcAddress(module, usize::from(number) as *const u8), false),
        None => match find(module, &format!("{name}W")) {
            0 => (Some(find(module, &name)).filter(|&entry| entry != 0).unwrap_or_else(|| find(module, &format!("{name}A"))), false),
            entry => (entry, true),
        },
    };
    if entry == 0 {
        tell("rundll32", &format!("{file} hat keine Funktion {name}."), false);
        return 0;
    }
    let work: unsafe extern "system" fn(nt::Word, nt::Word, nt::Word, i32) = core::mem::transmute(entry as usize);
    let (long, short) = (wide(text), narrow(&wide(text)));
    work(0, module as nt::Word, if is_wide { (long.as_ptr() as u64) as nt::Word } else { (short.as_ptr() as u64) as nt::Word }, 10);
    0
}
