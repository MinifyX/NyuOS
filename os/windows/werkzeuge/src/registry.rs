// SPDX-License-Identifier: GPL-2.0-or-later
//! `reg`: Registry ansehen und ändern. Was erlaubt ist, entscheidet der Kernel.
use crate::{hive::Hive, sys, tool::{fail, say, Word, Work}};
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null_mut;
use regwerk::Store;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegOpenKeyExW(key: u64, name: *const u16, options: u32, access: u32, result: *mut u64) -> u32;
    fn RegCreateKeyExW(key: u64, name: *const u16, reserved: u32, class: u64, options: u32, access: u32, security: u64, result: *mut u64, state: *mut u32) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegEnumKeyExW(key: u64, index: u32, name: *mut u16, size: *mut u32, reserved: u64, class: u64, class_size: u64, written: u64) -> u32;
    fn RegEnumValueW(key: u64, index: u32, name: *mut u16, size: *mut u32, reserved: u64, kind: *mut u32, data: *mut u8, length: *mut u32) -> u32;
    fn RegQueryValueExW(key: u64, name: *const u16, reserved: u64, kind: *mut u32, data: *mut u8, length: *mut u32) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, length: u32) -> u32;
    fn RegDeleteValueW(key: u64, name: *const u16) -> u32;
    fn RegDeleteTreeW(key: u64, name: *const u16) -> u32;
}

const KINDS: [&str; 12] = ["REG_NONE", "REG_SZ", "REG_EXPAND_SZ", "REG_BINARY", "REG_DWORD", "REG_DWORD_BIG_ENDIAN", "REG_LINK", "REG_MULTI_SZ",
    "REG_RESOURCE_LIST", "REG_FULL_RESOURCE_DESCRIPTOR", "REG_RESOURCE_REQUIREMENTS_LIST", "REG_QWORD"];
const ROOTS: [(&str, &str, u64); 5] = [("HKCR", "HKEY_CLASSES_ROOT", 0), ("HKCU", "HKEY_CURRENT_USER", 1), ("HKLM", "HKEY_LOCAL_MACHINE", 2),
    ("HKU", "HKEY_USERS", 3), ("HKCC", "HKEY_CURRENT_CONFIG", 5)];
const READ: u32 = 0x2_0019;
const WRITE: u32 = 0x2_0006;

/// Wurzel, ihr voller Name und der Rest des Pfads
fn split(path: &str) -> Option<(u64, String, &str)> {
    let (root, rest) = path.split_once('\\').unwrap_or((path, ""));
    let rest = rest.trim_end_matches('\\');
    let (_, name, number) = ROOTS.iter().find(|(short, long, _)| root.eq_ignore_ascii_case(short) || root.eq_ignore_ascii_case(long))?;
    Some((0xffff_ffff_8000_0000 | number, if rest.is_empty() { String::from(*name) } else { format!("{name}\\{rest}") }, rest))
}
fn text_of(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).collect();
    String::from_utf16_lossy(&units)
}
/// So, wie Windows den Inhalt zeigt
fn shown(kind: u32, data: &[u8]) -> String {
    match (kind, data.len()) {
        (1 | 2, _) => text_of(data).trim_end_matches('\0').into(),
        (7, _) => text_of(data).trim_end_matches('\0').replace('\0', "\\0"),
        (4, 4) => format!("0x{:x}", u32::from_le_bytes([data[0], data[1], data[2], data[3]])),
        (11, 8) => format!("0x{:x}", data.iter().rev().fold(0u64, |all, &byte| all << 8 | u64::from(byte))),
        _ => data.iter().map(|byte| format!("{byte:02X}")).collect(),
    }
}
fn line(name: &str, kind: u32, data: &[u8]) -> String {
    let name = if name.is_empty() { "(Standard)" } else { name };
    format!("    {name}    {}    {}\r\n", KINDS.get(kind as usize).copied().unwrap_or("REG_NONE"), shown(kind, data))
}
unsafe fn value(key: u64, name: &str) -> Option<(u32, Vec<u8>)> {
    let (name, mut kind, mut length) = (sys::wide(name), 0, 0);
    if RegQueryValueExW(key, name.as_ptr(), 0, &mut kind, null_mut(), &mut length) != 0 {
        return None;
    }
    let mut data = vec![0u8; length as usize + 2];
    length = data.len() as u32;
    (RegQueryValueExW(key, name.as_ptr(), 0, &mut kind, data.as_mut_ptr(), &mut length) == 0).then(|| {
        data.truncate(length as usize);
        (kind, data)
    })
}
unsafe fn names(key: u64, values: bool) -> Vec<String> {
    let mut all = Vec::new();
    let mut buffer = vec![0u16; 16384];
    loop {
        let mut size = buffer.len() as u32;
        let error = if values {
            RegEnumValueW(key, all.len() as u32, buffer.as_mut_ptr(), &mut size, 0, null_mut(), null_mut(), null_mut())
        } else {
            RegEnumKeyExW(key, all.len() as u32, buffer.as_mut_ptr(), &mut size, 0, 0, 0, 0)
        };
        if error != 0 {
            return all;
        }
        all.push(String::from_utf16_lossy(&buffer[..size as usize]));
    }
}

const MISSING: &str = "Diesen Schlüssel oder Wert gibt es nicht.";
fn wrong(error: u32) -> Work {
    fail(&if error == 2 { MISSING.into() } else { sys::message(error) }, 1)
}
/// Fragt nach, bevor etwas verloren geht.
fn agrees(question: &str) -> bool {
    say(&format!("{question} (Ja/Nein) "));
    sys::read_line().line().is_some_and(|line| matches!(line.trim().chars().next(), Some('j' | 'J' | 'y' | 'Y')))
}

/// `reg import DATEI`: Ist etwas falsch geschrieben, bleibt alles, wie es ist.
fn import(rest: &[Word]) -> Work {
    let [file] = rest else { return None };
    let sheet = match sys::read_file(&file.text) {
        Ok(data) => regwerk::read(&data),
        Err(error) => return fail(&sys::message(error), 1),
    };
    let Some(sheet) = sheet else { return fail("Das ist keine Registrierungsdatei.", 1) };
    if let Some((line, text)) = sheet.troubles.first() {
        return fail(&format!("Zeile {}: {text} Nichts eingetragen.", line + 1), 1);
    }
    let errors: Vec<u32> = sheet.changes.iter().filter_map(|change| Hive.change(change).err()).collect();
    match errors.first() {
        Some(&error) => fail(&format!("{} von {} Änderungen gingen nicht. {}", errors.len(), sheet.changes.len(), sys::message(error)), 1),
        None => {
            say("Fertig.\r\n");
            Some(0)
        }
    }
}
/// `reg export SCHLÜSSEL DATEI [/y]`
fn export(rest: &[Word]) -> Work {
    let (path, rest) = rest.split_first()?;
    let (file, rest) = rest.split_first()?;
    let force = rest.iter().any(|word| word.switch().as_deref() == Some("y"));
    let Some((_, key, _)) = split(&path.text) else { return fail(ROOT, 1) };
    match Hive.has(&key) {
        Ok(true) => {}
        Ok(false) => return fail(MISSING, 1),
        Err(error) => return wrong(error),
    }
    if !force && sys::attributes(&file.text).is_some() && !agrees(&format!("{} überschreiben?", file.text)) {
        // Ein Nein ist auch bei Windows kein Fehler.
        return fail("Nichts geschrieben.", 0);
    }
    let mut all = Vec::new();
    if let Err(error) = regwerk::dump(&Hive, &key, &mut all, usize::MAX) {
        return wrong(error);
    }
    let bytes: Vec<u8> = [0xfeff].into_iter().chain(regwerk::write(all.iter()).encode_utf16()).flat_map(u16::to_le_bytes).collect();
    let file = match sys::open(&file.text, sys::Open::Write) {
        Ok(file) => file,
        Err(error) => return fail(&sys::message(error), 1),
    };
    let done = sys::write_all(file, &bytes);
    let error = sys::last_error();
    sys::close(file);
    if !done {
        return fail(&sys::message(error), 1);
    }
    say("Fertig.\r\n");
    Some(0)
}
const ROOT: &str = "So einen Schlüssel gibt es nicht. Vorn steht HKLM, HKCU, HKCR, HKU oder HKCC.";
pub fn reg(words: &[Word]) -> Work {
    let (action, rest) = words.split_first()?;
    match &action.text.to_lowercase()[..] {
        "import" => return import(rest),
        "export" => return export(rest),
        _ => {}
    }
    let (path, rest) = rest.split_first()?;
    let Some((root, shown, path)) = split(&path.text) else { return fail(ROOT, 1) };
    let (mut name, mut kind, mut data, mut force, mut below, mut all, mut view) = (None, None, None, false, false, false, 0);
    let mut separator = String::from("\\0");
    let mut rest = rest.iter();
    while let Some(word) = rest.next() {
        match word.switch().as_deref() {
            Some("v") => name = Some(rest.next()?.text.clone()),
            Some("ve") => name = Some(String::new()),
            Some("va") => all = true,
            Some("t") => kind = Some(KINDS.iter().position(|kind| rest.clone().next().is_some_and(|word| word.text.eq_ignore_ascii_case(kind)))?).inspect(|_| _ = rest.next()),
            Some("d") => data = Some(rest.next()?.text.clone()),
            Some("s") if action.text.eq_ignore_ascii_case("add") => separator = rest.next()?.text.clone(),
            Some("s") => below = true,
            Some("f") => force = true,
            Some("reg:64") => view = 0x100,
            Some("reg:32") => view = 0x200,
            _ => return None,
        }
    }
    let mut key = 0;
    unsafe {
        match &action.text.to_lowercase()[..] {
            "query" => {
                let error = RegOpenKeyExW(root, sys::wide(path).as_ptr(), 0, READ | view, &mut key);
                if error != 0 {
                    return wrong(error);
                }
                let result = match &name {
                    Some(name) => {
                        let found = value(key, name);
                        say("\r\n");
                        match found {
                            Some((kind, data)) => _ = say(&format!("{shown}\r\n{}\r\n", line(name, kind, &data))),
                            None if name.is_empty() => _ = say(&format!("{shown}\r\n    (Standard)    REG_SZ    (Wert nicht festgelegt)\r\n\r\n")),
                            None => {
                                say("\r\n");
                                RegCloseKey(key);
                                return fail(MISSING, 1);
                            }
                        }
                        0
                    }
                    None => {
                        list(key, &shown, below);
                        if below {
                            say("\r\n");
                        }
                        0
                    }
                };
                RegCloseKey(key);
                Some(result)
            }
            "add" => {
                let error = RegCreateKeyExW(root, sys::wide(path).as_ptr(), 0, 0, 0, READ | WRITE | view, 0, &mut key, null_mut());
                if error != 0 {
                    return wrong(error);
                }
                if name.is_some() || data.is_some() || kind.is_some() {
                    let name = name.unwrap_or_default();
                    let kind = kind.unwrap_or(1) as u32;
                    let Some(bytes) = parse(kind, &data.unwrap_or_default(), &separator) else {
                        RegCloseKey(key);
                        return fail("Der Inhalt passt nicht zur Art des Werts.", 1);
                    };
                    if !force && value(key, &name).is_some() && !agrees(&format!("Den Wert \"{name}\" gibt es schon. Ersetzen?")) {
                        RegCloseKey(key);
                        return fail("Nichts geändert.", 1);
                    }
                    let error = RegSetValueExW(key, sys::wide(&name).as_ptr(), 0, kind, bytes.as_ptr(), bytes.len() as u32);
                    if error != 0 {
                        RegCloseKey(key);
                        return wrong(error);
                    }
                }
                RegCloseKey(key);
                say("Fertig.\r\n");
                Some(0)
            }
            "delete" => {
                let error = RegOpenKeyExW(root, sys::wide(path).as_ptr(), 0, READ | WRITE | view, &mut key);
                if error != 0 {
                    return wrong(error);
                }
                let question = match &name {
                    Some(name) => format!("Den Wert \"{name}\" endgültig löschen?"),
                    None if all => format!("Alle Werte in {shown} endgültig löschen?"),
                    None => format!("{shown} mit allem darin endgültig löschen?"),
                };
                if !force && !agrees(&question) {
                    RegCloseKey(key);
                    return fail("Nichts gelöscht.", 1);
                }
                let error = match &name {
                    Some(name) => RegDeleteValueW(key, sys::wide(name).as_ptr()),
                    None if all => names(key, true).iter().map(|name| RegDeleteValueW(key, sys::wide(name).as_ptr())).find(|&error| error != 0).unwrap_or(0),
                    None if path.is_empty() => 5, // eine ganze Wurzel nie
                    None => RegDeleteTreeW(root, sys::wide(path).as_ptr()),
                };
                RegCloseKey(key);
                if error != 0 {
                    return wrong(error);
                }
                say("Fertig.\r\n");
                Some(0)
            }
            _ => fail("Von reg gehen query, add, delete, import und export.", 1),
        }
    }
}
/// Umgebungsvariablen dauerhaft setzen. `set` gilt nur für das eine Fenster.
pub fn setx(words: &[Word]) -> Work {
    let (mut plain, mut all, mut from) = (vec![], false, None);
    let mut rest = words.iter();
    while let Some(word) = rest.next() {
        match word.switch().as_deref() {
            Some("m") => all = true,
            Some("k") => from = Some(&rest.next()?.text),
            // Ein Wert wie `/usr/bin` ist kein Schalter.
            Some(_) if plain.len() == 1 && from.is_none() => plain.push(&word.text),
            Some(name) => return fail(&format!("setx kennt \"/{name}\" hier nicht."), 1),
            None => plain.push(&word.text),
        }
    }
    let name = *plain.first()?;
    if name.is_empty() || name.contains(|c: char| c == '=' || c.is_control()) {
        return fail("So kann keine Variable heißen.", 1);
    }
    let value = match (from, &plain[1..]) {
        (None, [value]) => (*value).clone(),
        (Some(path), []) => match unsafe { text_at(path) } {
            Ok(text) => text,
            Err(problem) => return fail(problem, 1),
        },
        _ => return None,
    };
    let (root, path) = if all { (2, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment") } else { (1, "Environment") };
    // Mit `%…%` setzt Windows beim Starten ein, was gerade gilt.
    let (kind, bytes) = (if value.contains('%') { 2 } else { 1 }, parse(1, &value, "")?);
    let mut key = 0;
    unsafe {
        let mut error = RegCreateKeyExW(0xffff_ffff_8000_0000 | root, sys::wide(path).as_ptr(), 0, 0, 0, WRITE, 0, &mut key, null_mut());
        if error == 0 {
            error = RegSetValueExW(key, sys::wide(name).as_ptr(), 0, kind, bytes.as_ptr(), bytes.len() as u32);
            RegCloseKey(key);
        }
        if error != 0 {
            return fail(&sys::message(error), 1);
        }
    }
    say("Gespeichert. Das gilt für alles, was du ab jetzt öffnest.\r\n");
    Some(0)
}
/// Der Text in `HKLM\Schlüssel\Wert`
unsafe fn text_at(path: &str) -> Result<String, &'static str> {
    let ((root, _, path), mut key) = (split(path).ok_or("So einen Schlüssel gibt es nicht. Vorn steht HKLM, HKCU, HKCR, HKU oder HKCC.")?, 0);
    let (path, name) = path.rsplit_once('\\').unwrap_or(("", path));
    if RegOpenKeyExW(root, sys::wide(path).as_ptr(), 0, READ, &mut key) != 0 {
        return Err(MISSING);
    }
    let found = value(key, name);
    RegCloseKey(key);
    match found.ok_or(MISSING)? {
        (1 | 2, data) => Ok(text_of(&data).trim_end_matches('\0').into()),
        (4, data) if data.len() == 4 => Ok(format!("{}", u32::from_le_bytes([data[0], data[1], data[2], data[3]]))),
        _ => Err("Dieser Wert ist kein Text und keine Zahl."),
    }
}
unsafe fn list(key: u64, path: &str, below: bool) {
    let values = names(key, true);
    if !values.is_empty() || !below {
        say("\r\n");
    }
    if !values.is_empty() {
        say(&format!("{path}\r\n"));
        for name in &values {
            if let Some((kind, data)) = value(key, name) {
                say(&line(name, kind, &data));
            }
        }
        if !below {
            say("\r\n");
        }
    }
    for name in names(key, false) {
        let path = format!("{path}\\{name}");
        if !below {
            say(&format!("{path}\r\n"));
            continue;
        }
        let mut inner = 0;
        if RegOpenKeyExW(key, sys::wide(&name).as_ptr(), 0, READ, &mut inner) == 0 {
            list(inner, &path, true);
            RegCloseKey(inner);
        }
    }
}
/// Bytes zu dem, was hinter `/d` steht. `None`: Es passt nicht zur Art.
fn parse(kind: u32, text: &str, separator: &str) -> Option<Vec<u8>> {
    let units = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let number = || match text.to_lowercase().strip_prefix("0x") {
        Some(digits) => u64::from_str_radix(digits, 16).ok(),
        None if text.is_empty() => Some(0),
        None => text.parse().ok(),
    };
    Some(match kind {
        1 | 2 => units(&format!("{text}\0")),
        7 => {
            let parts: Vec<&str> = text.split(separator).filter(|part| !part.is_empty()).collect();
            units(&parts.iter().map(|part| format!("{part}\0")).chain([String::from("\0")]).collect::<String>())
        }
        4 | 5 => {
            let number = u32::try_from(number()?).ok()?;
            (if kind == 4 { number.to_le_bytes() } else { number.to_be_bytes() }).into()
        }
        11 => number()?.to_le_bytes().into(),
        _ => {
            // Eine einzelne Ziffer am Ende zählt als ganzes Byte.
            let digits: Vec<u8> = text.chars().map(|c| c.to_digit(16).map(|digit| digit as u8)).collect::<Option<_>>()?;
            digits.chunks(2).map(|pair| if let [high, low] = pair { high << 4 | low } else { pair[0] }).collect()
        }
    })
}
