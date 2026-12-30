// SPDX-License-Identifier: GPL-2.0-or-later
//! `net use` verbindet Ordner auf anderen Rechnern, `net view` zeigt, welche ein Rechner freigibt.
use crate::{ask::ask as typed, sys, tool::{fail, say, Word, Work}};
use alloc::{format, string::String, vec, vec::Vec};
use client::ntdll::NyuQueryShares;
use core::{mem::transmute, ptr::null};
use krypto::Secret;
use nt::{share::*, Status};

/// NETRESOURCEW
#[repr(C)]
struct Resource {
    scope: u32,
    kind: u32,
    shown: u32,
    usage: u32,
    local: *const u16,
    remote: *const u16,
    about: *const u16,
    provider: *const u16,
}
type Connect = unsafe extern "system" fn(*const Resource, *const u16, *const u16, u32) -> u32;
type Cancel = unsafe extern "system" fn(*const u16, u32, i32) -> u32;
// Das Fenster ist in 32 Bit nur halb so breit, sonst verrutscht der Stapel.
type Restore = unsafe extern "system" fn(nt::Word, *const u16) -> u32;

const KEEP: u32 = 1; // CONNECT_UPDATE_PROFILE
const BAD_LOGON: u32 = 1326;

/// `mpr.dll` bringt viel mit und gehört nur hierher, `find` und `sort` sollen nicht darauf warten.
fn library(name: &core::ffi::CStr) -> Option<unsafe extern "system" fn()> {
    sys::function("mpr.dll", name)
}
fn trouble(error: u32) -> Work {
    let text = match error {
        53 => "Diesen Rechner gibt es hier nicht, oder er antwortet nicht.".into(),
        67 => "Diese Freigabe gibt es dort nicht. „net view“ zeigt alle.".into(),
        85 => "Der Buchstabe ist schon vergeben.".into(),
        1202 => "Der Buchstabe ist schon für eine andere Freigabe gemerkt. „net use X: /delete“ gibt ihn frei.".into(),
        1219 => "Mit diesem Rechner bist du schon unter einem anderen Namen verbunden. Trenne das zuerst.".into(),
        BAD_LOGON => "Name oder Kennwort stimmen nicht.".into(),
        2250 => "Diese Verbindung gibt es nicht.".into(),
        2401 => "Dort sind noch Dateien offen. Mit /y wird trotzdem getrennt.".into(),
        error => format!("Systemfehler {error}: {}", sys::message(error)),
    };
    fail(&text, 2)
}
/// Ohne Server die eigenen Verbindungen, sonst dessen Freigaben. Siehe `NyuQueryShares`.
fn ask(server: &str) -> Result<String, Status> {
    let name: Vec<u16> = server.encode_utf16().collect();
    let mut buffer = vec![0u16; 4096];
    loop {
        let mut needed = 0;
        match unsafe { NyuQueryShares(name.as_ptr(), name.len() as u64, buffer.as_mut_ptr(), 2 * buffer.len() as u32, &mut needed) } {
            Status::SUCCESS => return Ok(String::from_utf16_lossy(&buffer[..needed as usize / 2])),
            Status::BUFFER_TOO_SMALL if needed < 1 << 24 => buffer = vec![0; needed as usize],
            status => return Err(status),
        }
    }
}
/// Buchstabe mit Doppelpunkt oder leer, Freigabe, Zustand
fn connected() -> Vec<(String, String, u32)> {
    ask("").unwrap_or_default().lines().filter_map(|line| {
        let mut parts = line.split('|');
        let (letter, remote, _user, state) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?.parse().ok()?);
        Some((if letter.is_empty() { String::new() } else { format!("{letter}:") }, remote.trim_end_matches('\\').into(), state))
    }).collect()
}
fn list() -> Work {
    // Gemerkte stehen sonst erst da, wenn „Dateien“ sie nach dem Anmelden eingetragen hat.
    if let Some(found) = library(c"WNetRestoreConnectionW") {
        unsafe { transmute::<unsafe extern "system" fn(), Restore>(found)(0, null()) };
    }
    let all = connected();
    if all.is_empty() {
        say("Es ist nichts verbunden.\r\n");
        return Some(0);
    }
    say(&format!("{:<14}{:<6}Freigabe\r\n{}\r\n", "Zustand", "", "-".repeat(60)));
    for (letter, remote, state) in all {
        let state = match state { SHARE_READY => "Verbunden", SHARE_LOST => "Getrennt", _ => "Bereit" };
        say(&format!("{state:<14}{letter:<6}{remote}\r\n"));
    }
    Some(0)
}
fn leave(name: &str, force: bool) -> u32 {
    let Some(found) = library(c"WNetCancelConnection2W") else { return 50 };
    unsafe { transmute::<unsafe extern "system" fn(), Cancel>(found)(sys::wide(name).as_ptr(), KEEP, force.into()) }
}
fn connect(letter: &str, remote: &str, user: &str, password: Option<&Secret>, keep: bool) -> u32 {
    let Some(found) = library(c"WNetAddConnection2W") else { return 50 };
    let (local, remote, user) = (sys::wide(letter), sys::wide(remote), sys::wide(user));
    // Einmal groß genug, damit beim Wachsen kein Stück vom Kennwort liegen bleibt.
    let mut secret = Vec::with_capacity(password.map_or(0, |password| password.len()) + 1);
    if let Some(text) = password.and_then(|password| core::str::from_utf8(password).ok()) {
        secret.extend(text.encode_utf16());
    }
    secret.push(0);
    let resource = Resource { scope: 0, kind: 1, shown: 0, usage: 0, local: if letter.is_empty() { null() } else { local.as_ptr() }, remote: remote.as_ptr(), about: null(), provider: null() };
    let error = unsafe { transmute::<unsafe extern "system" fn(), Connect>(found)(&resource, secret.as_ptr(), user.as_ptr(), if keep && !letter.is_empty() { KEEP } else { 0 }) };
    secret.iter_mut().for_each(|unit| unsafe { core::ptr::write_volatile(unit, 0) });
    error
}
/// Der letzte freie, wie unter Windows
fn free_letter() -> Option<String> {
    let used = connected();
    ('E'..='Z').rev().map(|letter| format!("{letter}:")).find(|letter| sys::attributes(&format!("{letter}\\")).is_none() && used.iter().all(|one| one.0 != *letter))
}
fn is_letter(text: &str) -> bool {
    matches!(text.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic())
}
/// `None`: falsch aufgerufen
pub fn use_share(words: &[Word]) -> Work {
    let (mut delete, mut force, mut keep, mut user, mut plain) = (false, false, None, String::new(), Vec::new());
    for word in words {
        match word.switch() {
            Some(switch) if switch == "delete" || switch == "d" => delete = true,
            Some(switch) if switch == "y" || switch == "yes" => force = true,
            Some(switch) if switch == "persistent:yes" || switch == "p:yes" => keep = Some(true),
            Some(switch) if switch == "persistent:no" || switch == "p:no" => keep = Some(false),
            // Den Namen so, wie er dasteht, `switch` macht alles klein.
            Some(switch) if switch.starts_with("user:") || switch.starts_with("u:") => user = word.text[word.text.find(':')? + 1..].into(),
            Some(_) => return None,
            None => plain.push(&word.text[..]),
        }
    }
    if delete {
        let [name] = plain[..] else { return None };
        let all: Vec<String> = if name == "*" { connected().into_iter().map(|(letter, remote, _)| if letter.is_empty() { remote } else { letter }).collect() } else { vec![name.into()] };
        for name in &all {
            let error = leave(name, force);
            // Mit dem Laufwerk kann auch die Verbindung ohne Buchstaben weg sein.
            if error != 0 && !(all.len() > 1 && error == 2250) {
                return trouble(error);
            }
            say(&format!("{name} ist getrennt.\r\n"));
        }
        return Some(0);
    }
    let (letter, rest) = match plain[..] {
        [] if user.is_empty() && keep.is_none() => return list(),
        ["*", ref rest @ ..] => (free_letter()?, rest),
        [letter, ref rest @ ..] if is_letter(letter) => (letter.to_uppercase(), rest),
        ref rest => (String::new(), rest),
    };
    let (remote, given) = match *rest {
        [remote] => (remote, None),
        [remote, password] => (remote, Some(password)),
        _ => return None,
    };
    if !remote.starts_with(r"\\") {
        return None;
    }
    let question = |name: &str| format!("Kennwort von {name} für {remote}: ");
    let mut password = given.filter(|given| *given != "*").map(|given| Secret::from(given.as_bytes().to_vec()));
    if password.is_none() && (given.is_some() || !user.is_empty()) {
        let Some(typed) = typed(&question(&user), false) else { return fail("Ohne Kennwort geht es nicht.", 2) };
        password = Some(typed);
    }
    let mut error = connect(&letter, remote, &user, password.as_ref(), keep.unwrap_or(true));
    // Ohne Namen gilt eine Anmeldung, die es schon gibt. Fehlt sie, fragen wir einmal nach beidem.
    if error == BAD_LOGON && user.is_empty() {
        let name = typed(&format!("Benutzername für {remote}: "), true).filter(|name| !name.is_empty());
        let Some(name) = name.and_then(|name| core::str::from_utf8(&name).ok().map(String::from)) else { return trouble(error) };
        let Some(typed) = typed(&question(&name), false) else { return trouble(error) };
        error = connect(&letter, remote, &name, Some(&typed), keep.unwrap_or(true));
    }
    if error != 0 {
        return trouble(error);
    }
    say(&if letter.is_empty() { format!("{remote} ist verbunden.\r\n") } else { format!("{letter} ist jetzt {remote}.\r\n") });
    Some(0)
}
pub fn view(words: &[Word]) -> Work {
    let [word] = words else { return None };
    let server = word.text.strip_prefix(r"\\")?.trim_end_matches('\\');
    if server.is_empty() || server.contains('\\') {
        return None;
    }
    let found = match ask(server) {
        Ok(found) => found,
        // Von selbst meldet NyuOS niemanden irgendwo an.
        Err(_) => return fail(&format!("Dafür musst du dort angemeldet sein: net use \\\\{server} /user:NAME"), 2),
    };
    say(&format!("Freigaben auf \\\\{server}\r\n\r\n"));
    for line in found.lines() {
        let mut parts = line.splitn(3, '|');
        let (Some(name), Some(kind), about) = (parts.next(), parts.next(), parts.next().unwrap_or("")) else { continue };
        // Verwaltungsfreigaben zeigt auch Windows nicht.
        let kind = match kind { "0" => "Ordner", "1" => "Drucker", _ => continue };
        if !name.ends_with('$') {
            say(&format!("{name:<24}{kind:<10}{about}\r\n"));
        }
    }
    Some(0)
}
