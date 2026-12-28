// SPDX-License-Identifier: GPL-2.0-or-later
//! Bibliotheken, die ein Programm in einem Unterordner mitbringt. Im Manifest des Programms steht der Name eines Pakets, im Ordner dieses Namens
//! liegt ein zweites Manifest mit den Dateien. Chrome findet so die Bibliotheken seiner Fassung. Reihenfolge und Fehler sind auf echtem Windows gemessen.
use alloc::{string::String, vec::Vec};
use crate::{NtClose, NtCreateSection, NtMapViewOfSection, NtOpenFile, NtReadFile, NtUnmapViewOfSection};
use nt::{access::{GENERIC_READ, SECTION_MAP_READ, SYNCHRONIZE}, Attributes, Status, Text, CURRENT_PROCESS, FILE_NON_DIRECTORY_FILE, FILE_SYNCHRONOUS_NONALERT,
    PAGE_READONLY, SEC_COMMIT};

/// Name in Kleinbuchstaben und voller Pfad
pub type Files = Vec<(String, Vec<u16>)>;
/// Mehr hat kein Manifest.
const MOST: usize = 1 << 20;

/// Ein Element ohne seinen Inhalt: Name ohne Vorsatz und die Eigenschaften als Text
struct Tag<'a> {
    name: &'a str,
    rest: &'a str,
}
impl<'a> Tag<'a> {
    fn get(&self, wanted: &str) -> Option<&'a str> {
        let mut rest = self.rest;
        loop {
            let (name, after) = rest.split_once('=')?;
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let (value, next) = after[1..].split_once(quote)?;
            if name.trim() == wanted {
                return Some(value);
            }
            rest = next;
        }
    }
}
fn tags(text: &str) -> impl Iterator<Item = Tag<'_>> {
    let mut rest = text;
    core::iter::from_fn(move || loop {
        rest = &rest[rest.find('<')?..];
        if let Some(note) = rest.strip_prefix("<!--") {
            rest = &note[note.find("-->")? + 3..];
            continue;
        }
        // In Anführungszeichen darf auch ein `>` stehen.
        let mut quote = None;
        let end = rest.bytes().position(|c| {
            match quote {
                Some(open) if open == c => quote = None,
                None if matches!(c, b'"' | b'\'') => quote = Some(c),
                _ => {}
            }
            quote.is_none() && c == b'>'
        })?;
        let inside = &rest[1..end];
        rest = &rest[end + 1..];
        let (name, more) = inside.split_at(inside.find(|c: char| c.is_whitespace()).unwrap_or(inside.len()));
        let name = name.trim_end_matches('/');
        return Some(Tag { name: name.rsplit(':').next().unwrap_or(name), rest: more });
    })
}

unsafe fn open(path: &[u16]) -> Option<u64> {
    let full: Vec<u16> = r"\??\".encode_utf16().chain(path.iter().copied()).collect();
    let (mut file, name) = (0, Text::new(&full));
    let status = NtOpenFile(&mut file, GENERIC_READ | SYNCHRONIZE, &Attributes::new(&name), &mut [0; 2], 1, FILE_SYNCHRONOUS_NONALERT | FILE_NON_DIRECTORY_FILE);
    (status == Status::SUCCESS).then_some(file)
}
/// Das erste Manifest in einer Bibliothek. Sie wird nur gelesen und nicht geladen: Nachsehen darf ein Programm auch in einer, die eine Schutzregel ihm verbietet.
unsafe fn enclosed(path: &[u16]) -> Option<String> {
    let file = open(path)?;
    let mut section = 0;
    let status = NtCreateSection(&mut section, SECTION_MAP_READ, core::ptr::null(), core::ptr::null(), PAGE_READONLY, SEC_COMMIT, file);
    NtClose(file);
    if status != Status::SUCCESS {
        return None;
    }
    let (mut base, mut offset, mut size) = (0, 0, 0);
    let status = NtMapViewOfSection(section, CURRENT_PROCESS, &mut base, 0, 0, &mut offset, &mut size, 2, 0, PAGE_READONLY);
    NtClose(section);
    if status != Status::SUCCESS {
        return None;
    }
    let text = resource(core::slice::from_raw_parts(base as *const u8, size as usize)).map(|text| String::from_utf8_lossy(text).into_owned());
    NtUnmapViewOfSection(CURRENT_PROCESS, base);
    text
}
/// Beigabe der Art 24 mit der kleinsten Nummer. Der Datei ist nicht zu trauen, jede Stelle wird geprüft.
fn resource(data: &[u8]) -> Option<&[u8]> {
    const MANIFEST: u64 = 24;
    // Alles in 64 Bit, damit auch erfundene Angaben nicht überlaufen.
    let from = |at: u64| data.get(usize::try_from(at).ok()?..);
    let long = |at: u64| from(at)?.first_chunk().map(|&bytes| u64::from(u32::from_le_bytes(bytes)));
    let short = |at: u64| from(at)?.first_chunk().map(|&bytes| u64::from(u16::from_le_bytes(bytes)));
    let header = long(0x3c)?;
    if !data.starts_with(b"MZ") || !from(header)?.starts_with(b"PE\0\0") {
        return None;
    }
    let optional = header + 24;
    let first = optional + short(header + 20)?;
    let count = short(header + 6)?;
    let place = |address: u64| (0..count).map(|i| first + 40 * i).find_map(|at| {
        let inside = address.checked_sub(long(at + 12)?)?;
        (inside < long(at + 16)?).then_some(long(at + 20)? + inside)
    });
    let directories = optional + if short(optional)? == 0x20b { 112 } else { 96 };
    let start = place(long(directories + 2 * 8)?)?;
    // Drei Ebenen: Art, Nummer, Sprache. Das oberste Bit sagt, dass noch eine Ebene kommt.
    let step = |at: u64, wanted: Option<u64>| {
        let at = start + (at & 0x7fff_ffff);
        let named = short(at + 12)?;
        (named..named + short(at + 14)?).map(|i| at + 16 + 8 * i).find(|&at| wanted.is_none() || long(at) == wanted).and_then(|at| long(at + 4))
    };
    let entry = start + step(step(step(0, Some(MANIFEST))?, None)?, None)?;
    from(place(long(entry)?)?)?.get(..long(entry + 4)? as usize)
}
unsafe fn load(path: &[u16]) -> Option<String> {
    let file = open(path)?;
    let mut data = Vec::new();
    loop {
        let (start, mut result) = (data.len(), [0; 2]);
        data.resize(start + 4096, 0u8);
        let status = NtReadFile(file, 0, 0, 0, &mut result, data[start..].as_mut_ptr(), 4096, core::ptr::null(), 0);
        data.truncate(start + if status == Status::SUCCESS { result[1] as usize } else { 0 });
        if data.len() == start || data.len() > MOST {
            break;
        }
    }
    NtClose(file);
    Some(String::from_utf8_lossy(&data).into_owned())
}
fn is_plain(name: &str) -> bool {
    !name.is_empty() && !name.contains(['\\', '/', ':']) && name != "." && name != ".."
}

/// `inside` ist das Manifest im Programm. Ohne gilt die Datei daneben. Fehlt ein Paket, kommt sein Name zurück.
/// Ein Paket kann auch eine einzige Bibliothek sein, dann steckt sein Manifest in ihr selbst. So liegt `mozglue` bei Firefox.
pub unsafe fn files(program: &[u16], inside: Option<&[u8]>) -> Result<Files, String> {
    let folder = &program[..program.iter().rposition(|&c| c == u16::from(b'\\')).map_or(0, |at| at + 1)];
    let join = |parts: &[&str]| -> Vec<u16> { folder.iter().copied().chain(parts.iter().flat_map(|part| part.encode_utf16())).collect() };
    let text = match inside {
        Some(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        None => load(&program.iter().copied().chain(".manifest".encode_utf16()).collect::<Vec<_>>()),
    };
    let mut found = Files::new();
    let Some(text) = text else { return Ok(found) };
    let mut take = |text: &str, below: &str| {
        for name in tags(text).filter(|tag| tag.name == "file").filter_map(|tag| tag.get("name")).filter(|name| is_plain(name)) {
            found.push((name.to_lowercase(), join(&[below, name])));
        }
    };
    take(&text, "");
    let mut wanted = false;
    for tag in tags(&text) {
        match tag.name {
            "dependentAssembly" => wanted = true,
            "assemblyIdentity" if core::mem::take(&mut wanted) => {
                let Some(name) = tag.get("name").filter(|name| is_plain(name)) else { continue };
                let inner = String::from(name) + "\\";
                // Das erste, das es gibt, zählt, auch wenn seine Fassung nicht passt.
                let place = ["", inner.as_str()].into_iter().find_map(|below| {
                    let own = enclosed(&join(&[below, name, ".dll"]));
                    Some((below, own.or_else(|| load(&join(&[below, name, ".manifest"])))?))
                });
                let fits = |text: &str| tags(text).find(|tag| tag.name == "assemblyIdentity")
                    .is_some_and(|own| own.get("name").is_some_and(|own| own.eq_ignore_ascii_case(name)) && own.get("version") == tag.get("version"));
                match place {
                    Some((below, text)) if fits(&text) => take(&text, below),
                    // Mit Schlüssel sind es Teile von Windows wie die Steuerelemente. Die hat NyuOS nur einmal und immer.
                    _ if tag.get("publicKeyToken").is_some() => {}
                    _ => return Err(name.into()),
                }
            }
            _ => {}
        }
    }
    Ok(found)
}
