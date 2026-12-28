// SPDX-License-Identifier: GPL-2.0-or-later
//! Einstellungen in `.ini`-Dateien: `[Abschnitt]`, darunter Zeilen mit `Name=Wert`
use crate::*;
use alloc::{format, string::String};
use base::text::{from_utf16, from_utf8, slice, utf16};
use core::ptr::null;

const LIMIT: u64 = 16 << 20;

/// Datei als Zeilen, jede mit ihrem Umbruch: `\n`, `\r\n` oder nur `\r`. UTF-16 erkennt man an der Kennung am Anfang.
unsafe fn load(name: &[u16]) -> Option<(Vec<String>, bool)> {
    let file = file::CreateFileW(name.as_ptr(), 1 << 31, 7, 0, 3, 0, 0);
    if file == INVALID_HANDLE {
        return None;
    }
    let (mut size, mut count) = (0, 0);
    let known = file::GetFileSizeEx(file, &mut size) != 0 && size <= LIMIT;
    let mut data = alloc::vec![0u8; if known { size as usize } else { 0 }];
    let done = known && file::ReadFile(file, data.as_mut_ptr(), size as u32, &mut count, core::ptr::null_mut()) != 0;
    NtClose(file);
    data.truncate(count as usize);
    if !done {
        return None;
    }
    let is_wide = data.starts_with(&[0xff, 0xfe]);
    let text: String = if is_wide {
        let units: Vec<u16> = data[2..].chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        from_utf16(&units).collect()
    } else {
        from_utf8(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data)).collect()
    };
    let mut rest = text.split('\0').next().unwrap_or("");
    let mut lines = Vec::new();
    while !rest.is_empty() {
        let end = rest.find(['\r', '\n']).map_or(rest.len(), |at| at + if rest[at..].starts_with("\r\n") { 2 } else { 1 });
        lines.push(rest[..end].into());
        rest = &rest[end..];
    }
    Some((lines, is_wide))
}
/// Ohne Ordner meint der Name eine Datei bei den Einstellungen des Systems.
unsafe fn path(name: *const u16) -> Vec<u16> {
    let name = if name.is_null() { &[] } else { slice(name) };
    let folder: Vec<u16> = if name.iter().any(|&c| c == 92 || c == 47 || c == 58) { Vec::new() } else { r"C:\Windows\".encode_utf16().collect() };
    let name = if name.is_empty() { "win.ini".encode_utf16().collect() } else { name.to_vec() };
    [folder, name, alloc::vec![0]].concat()
}
fn same(a: &str, b: &str) -> bool {
    a.trim().chars().flat_map(char::to_lowercase).eq(b.trim().chars().flat_map(char::to_lowercase))
}
fn section(line: &str) -> Option<&str> {
    line.trim().strip_prefix('[').map(|rest| rest.split(']').next().unwrap_or(rest).trim())
}
fn is_comment(line: &str) -> bool {
    let line = line.trim();
    line.is_empty() || line.starts_with(';')
}
/// Zeilen eines Abschnitts, ohne seine Überschrift
fn find(lines: &[String], name: &str) -> Option<core::ops::Range<usize>> {
    let start = lines.iter().position(|line| section(line).is_some_and(|other| same(other, name)))? + 1;
    let length = lines[start..].iter().position(|line| section(line).is_some()).unwrap_or(lines.len() - start);
    Some(start..start + length)
}
fn value(line: &str) -> Option<(&str, &str)> {
    if is_comment(line) { None } else { line.split_once('=').map(|(name, value)| (name.trim(), value.trim())) }
}

/// Texte hintereinander, jeder mit einer 0, am Ende noch eine. Zu viel wird abgeschnitten.
fn list(texts: impl Iterator<Item = String>) -> Vec<u16> {
    texts.flat_map(|text| text.encode_utf16().chain([0]).collect::<Vec<_>>()).collect()
}
unsafe fn give_list(all: &[u16], buffer: *mut u16, size: u32) -> u32 {
    let size = size as usize;
    if buffer.is_null() || size < 2 {
        return 0;
    }
    let count = all.len().min(size - 2);
    core::ptr::copy_nonoverlapping(all.as_ptr(), buffer, count);
    buffer.add(count).write(0);
    if count == size - 2 {
        buffer.add(count + 1).write(0); // vielleicht mitten in einem Text abgeschnitten
    }
    count as u32
}
unsafe fn string(text: *const u16) -> Option<String> {
    (!text.is_null()).then(|| from_utf16(slice(text)).collect())
}
fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

const NOT_FOUND: u32 = 2;

/// Ohne `key` alle Namen im Abschnitt, ohne `name` alle Abschnitte. Als letzter Fehler steht danach immer etwas fest: 0 oder nicht gefunden.
#[bridge::export]
pub unsafe extern "system" fn GetPrivateProfileStringW(name: *const u16, key: *const u16, default: *const u16, buffer: *mut u16,
    size: u32, file: *const u16) -> u32 {
    let loaded = load(&path(file)).map(|loaded| loaded.0);
    let lines = loaded.as_deref().unwrap_or(&[]);
    set_last_error(0);
    let text = match (string(name), string(key)) {
        (None, _) if loaded.is_some() => {
            return give_list(&list(lines.iter().filter_map(|line| section(line)).map(String::from)), buffer, size);
        }
        (None, _) => None,
        (Some(name), key) => {
            let range = find(lines, &name);
            let mut values = range.clone().map_or(&[][..], |range| &lines[range]).iter().filter_map(|line| value(line));
            let Some(key) = key.filter(|_| range.is_some()) else {
                if range.is_some() {
                    return give_list(&list(values.map(|(name, _)| name.into())), buffer, size);
                }
                return give_default(default, buffer, size);
            };
            values.find(|(name, _)| same(name, &key)).map(|(_, value)| {
                // Ein Paar Anführungszeichen außen gehört nicht zum Wert.
                let inner = ['"', '\''].iter().find_map(|&quote| value.strip_prefix(quote)?.strip_suffix(quote));
                String::from(inner.unwrap_or(value))
            })
        }
    };
    match text {
        Some(text) => give_text(&text, buffer, size),
        None => give_default(default, buffer, size),
    }
}
unsafe fn give_default(default: *const u16, buffer: *mut u16, size: u32) -> u32 {
    let text = string(default).unwrap_or_default();
    let count = give_text(text.trim_end_matches(' '), buffer, size);
    set_last_error(NOT_FOUND);
    count
}
unsafe fn give_text(text: &str, buffer: *mut u16, size: u32) -> u32 {
    if buffer.is_null() || size == 0 {
        return 0;
    }
    let text = units(text);
    let count = text.len().min(size as usize - 1);
    core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, count);
    buffer.add(count).write(0);
    count as u32
}
#[bridge::export]
pub unsafe extern "system" fn GetPrivateProfileSectionNamesW(buffer: *mut u16, size: u32, file: *const u16) -> u32 {
    GetPrivateProfileStringW(null(), null(), null(), buffer, size, file)
}
/// `a = b` heißt danach `a=b`.
fn tidy(line: &str) -> String {
    value(line).map_or_else(|| line.trim().into(), |(name, value)| format!("{name}={value}"))
}
/// Alle Zeilen eines Abschnitts
#[bridge::export]
pub unsafe extern "system" fn GetPrivateProfileSectionW(name: *const u16, buffer: *mut u16, size: u32, file: *const u16) -> u32 {
    let Some(name) = string(name).filter(|_| !buffer.is_null()) else { return fail(ERROR_INVALID_PARAMETER) as u32 };
    let lines = load(&path(file)).map_or(Vec::new(), |loaded| loaded.0);
    let range = find(&lines, &name);
    set_last_error(if range.is_some() { 0 } else { NOT_FOUND });
    let range = range.unwrap_or(0..0);
    give_list(&list(lines[range].iter().filter(|line| !is_comment(line)).map(|line| tidy(line))), buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetPrivateProfileIntW(name: *const u16, key: *const u16, default: i32, file: *const u16) -> u32 {
    let mut buffer = [0u16; 32];
    // Ohne Namen kommt eine Liste, und die ist keine Zahl.
    if GetPrivateProfileStringW(name, key, null(), buffer.as_mut_ptr(), 32, file) == 0 {
        return default as u32;
    }
    let text: String = from_utf16(slice(buffer.as_ptr())).collect();
    let (sign, digits) = text.strip_prefix('-').map_or((1, text.strip_prefix('+').unwrap_or(&text)), |rest| (-1, rest));
    let (base, digits) = digits.strip_prefix("0x").or(digits.strip_prefix("0X")).map_or((10, digits), |rest| (16, rest));
    let value = digits.chars().map_while(|digit| digit.to_digit(base)).fold(0i32, |sum, digit| {
        sum.wrapping_mul(base as i32).wrapping_add(digit as i32)
    });
    value.wrapping_mul(sign) as u32
}
unsafe fn load_or_new(path: &[u16]) -> Option<(Vec<String>, bool)> {
    load(path).or_else(|| matches!(client::last_error(), 2 | 3).then_some((Vec::new(), false)))
}
/// Bis hinter den letzten Eintrag. Leere Zeilen und Bemerkungen danach gehören schon zum nächsten Abschnitt.
fn entries(lines: &[String], range: core::ops::Range<usize>) -> core::ops::Range<usize> {
    let count = lines[range.clone()].iter().rposition(|line| !is_comment(line)).map_or(0, |last| last + 1);
    range.start..range.start + count
}
/// Vor `at` endet die Zeile auf jeden Fall.
fn insert(lines: &mut Vec<String>, at: usize, new: impl Iterator<Item = String>) {
    if let Some(before) = at.checked_sub(1).map(|before| &mut lines[before]).filter(|line| !line.ends_with('\n')) {
        before.push_str("\r\n");
    }
    lines.splice(at..at, new.map(|line| line + "\r\n"));
}
/// Schreibt einen Abschnitt neu, ohne `new` verschwindet er.
pub unsafe fn replace(name: *const u16, new: Option<Vec<String>>, file: *const u16) -> i32 {
    let Some(name) = string(name) else { return fail(ERROR_INVALID_PARAMETER) };
    let path = path(file);
    let Some((mut lines, is_wide)) = load_or_new(&path) else { return 0 };
    let range = find(&lines, &name).map(|range| entries(&lines, range));
    match (range, new) {
        (Some(range), Some(new)) => {
            lines.drain(range.clone());
            insert(&mut lines, range.start, new.into_iter());
        }
        (Some(range), None) => drop(lines.drain(range.start - 1..range.end)),
        (None, Some(new)) => {
            let end = lines.len();
            insert(&mut lines, end, [format!("[{}]", name.trim())].into_iter().chain(new));
        }
        (None, None) => {}
    }
    save(&path, &lines, is_wide)
}
/// Ohne `value` verschwindet der Eintrag, ohne `key` der ganze Abschnitt. Alles andere bleibt Zeichen für Zeichen, wie es war.
#[bridge::export]
pub unsafe extern "system" fn WritePrivateProfileStringW(name: *const u16, key: *const u16, value_text: *const u16, file: *const u16) -> i32 {
    // Ohne Abschnitt schreibt Windows nur Zwischengespeichertes heraus. Das gibt es hier nie, und auch dort heißt das nicht Erfolg.
    if name.is_null() {
        return fail(NOT_FOUND);
    }
    let Some(key) = string(key) else { return replace(name, None, file) };
    let name = string(name).unwrap_or_default();
    let path = path(file);
    let Some((mut lines, is_wide)) = load_or_new(&path) else { return 0 };
    let range = find(&lines, &name).map(|range| entries(&lines, range));
    let at = range.clone().and_then(|mut range| range.find(|&at| value(&lines[at]).is_some_and(|(name, _)| same(name, &key))));
    match (at, string(value_text)) {
        (Some(at), Some(new)) => {
            let line = &lines[at];
            let (left, right) = line.split_once('=').unwrap_or((line, ""));
            let end = &right[right.trim_end_matches(['\r', '\n']).len()..];
            lines[at] = format!("{left}={new}{end}");
        }
        (Some(at), None) => drop(lines.remove(at)),
        (None, Some(new)) => {
            let entry = format!("{}={new}", key.trim());
            match range {
                Some(range) => insert(&mut lines, range.end, [entry].into_iter()),
                None => {
                    let end = lines.len();
                    insert(&mut lines, end, [format!("[{}]", name.trim()), entry].into_iter());
                }
            }
        }
        (None, None) => {}
    }
    save(&path, &lines, is_wide)
}
unsafe fn save(path: &[u16], lines: &[String], is_wide: bool) -> i32 {
    let mut text = lines.concat();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push_str("\r\n");
    }
    let data: Vec<u8> = if is_wide { utf16("\u{feff}".chars().chain(text.chars())).flat_map(u16::to_le_bytes).collect() } else { text.into() };
    let file = file::CreateFileW(path.as_ptr(), 1 << 30, 1, 0, 2, 0x80, 0);
    if file == INVALID_HANDLE {
        return 0;
    }
    let mut count = 0;
    let result = file::WriteFile(file, data.as_ptr(), data.len() as u32, &mut count, core::ptr::null_mut());
    NtClose(file);
    result
}
/// Text mit 0 am Ende oder kein Text
pub struct Wide(Option<Vec<u16>>);
impl Wide {
    pub unsafe fn new(text: *const u8) -> Self {
        Wide((!text.is_null()).then(|| wide(text).into_iter().chain([0]).collect()))
    }
    pub fn at(&self) -> *const u16 {
        self.0.as_ref().map_or(null(), |text| text.as_ptr())
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetPrivateProfileStringA(name: *const u8, key: *const u8, default: *const u8, buffer: *mut u8, size: u32,
    file: *const u8) -> u32 {
    if buffer.is_null() || size == 0 {
        return 0;
    }
    let is_list = name.is_null() || key.is_null();
    let (name, key, default, file) = (Wide::new(name), Wide::new(key), Wide::new(default), Wide::new(file));
    let mut text = alloc::vec![0u16; size as usize + 1];
    let count = GetPrivateProfileStringW(name.at(), key.at(), default.at(), text.as_mut_ptr(), size, file.at());
    let mut bytes: Vec<u8> = base::text::utf8(from_utf16(&text[..count as usize])).collect();
    // Hinter einer abgeschnittenen Liste stehen zwei Nullen.
    let most = (size as usize).saturating_sub(1 + usize::from(is_list));
    bytes.truncate(most);
    while core::str::from_utf8(&bytes).is_err() {
        bytes.pop();
    }
    if is_list && bytes.len() == most && size > 1 {
        buffer.add(most + 1).write(0);
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
    buffer.add(bytes.len()).write(0);
    bytes.len() as u32
}
#[bridge::export]
pub unsafe extern "system" fn GetPrivateProfileIntA(name: *const u8, key: *const u8, default: i32, file: *const u8) -> u32 {
    GetPrivateProfileIntW(Wide::new(name).at(), Wide::new(key).at(), default, Wide::new(file).at())
}
#[bridge::export]
pub unsafe extern "system" fn WritePrivateProfileStringA(name: *const u8, key: *const u8, value: *const u8, file: *const u8) -> i32 {
    WritePrivateProfileStringW(Wide::new(name).at(), Wide::new(key).at(), Wide::new(value).at(), Wide::new(file).at())
}
