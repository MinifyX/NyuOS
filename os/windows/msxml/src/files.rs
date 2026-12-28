// SPDX-License-Identifier: GPL-2.0-or-later
//! Woher ein Dokument kommt und wohin es geht: Datei, Adresse, Datenstrom (`IStream`), Bytefeld oder ein anderes Dokument
use crate::{document::{self, Fault}, faces::*, values::*};
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use client::{kernel32::*, NO_HANDLE};
use com::{guid, Guid, FAILED, INVALID, OK};
use core::ptr::null_mut;
use dom::Style;

const STREAM: Guid = guid(0x0c, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const SEQUENTIAL: Guid = guid(0x0c73_3a30, 0x2a1c, 0x11ce, [0xad, 0xe5, 0, 0xaa, 0, 0x44, 0x77, 0x3d]);
/// `INET_E_OBJECT_NOT_FOUND`, so heißt eine fehlende Datei hier.
const NOT_FOUND: u32 = 0x800c_0006;
/// So groß darf ein Dokument höchstens sein.
const MOST: usize = 256 << 20;

/// `Ok(false)`: Es ging nicht, der Grund steht in `parseError`.
pub unsafe fn load(this: *mut Face, source: Variant) -> Result<bool, u32> {
    if let Some(bytes) = source.bytes() {
        return Ok(from_bytes(this, &bytes, ""));
    }
    if let Some(object) = source.object() {
        if let Ok(other) = ours(object) {
            let (text, is_document) = {
                let mut world = WORLD.lock();
                let place = world.place(other);
                let style = world.style(place);
                (world.dom(place).write(place.id, style), place.id == dom::DOCUMENT)
            };
            return if is_document { Ok(document::read(this, &text, "")) } else { Err(INVALID) };
        }
        return Ok(from_bytes(this, &from_stream(object)?, ""));
    }
    let source = source.direct();
    if !matches!(source.kind, 0 | 1 | 8) {
        return Err(INVALID);
    }
    let name = if source.kind == 8 { source.text()? } else { String::new() };
    if name.is_empty() {
        document::finish(this, dom::Dom::new(), Fault::new(INVALID, "", "Es ist nicht angegeben, was geladen werden soll."), "");
        return Ok(false);
    }
    let start = name.get(..8).unwrap_or(&name).to_ascii_lowercase();
    if start.starts_with("http://") || start.starts_with("https://") {
        return Ok(match from_net(&name) {
            Ok(bytes) => from_bytes(this, &bytes, &name),
            Err(error) => {
                document::finish(this, dom::Dom::new(), Fault::new(error, &name, "Die Adresse ließ sich nicht abrufen."), &name);
                false
            }
        });
    }
    let path = if start.starts_with("file:") { from_address(&name) } else { name.clone() };
    Ok(match read(&path) {
        Ok(bytes) => from_bytes(this, &bytes, &to_address(&path)),
        Err(error) => {
            document::finish(this, dom::Dom::new(), Fault::new(if error == 2 { NOT_FOUND } else { 0x8007_0000 | error }, &name, "Die Datei ließ sich nicht öffnen."), "");
            false
        }
    })
}
unsafe fn from_bytes(this: *mut Face, bytes: &[u8], address: &str) -> bool {
    match xml::decode(bytes) {
        Ok(text) => document::read(this, &text, address),
        Err(error) => {
            // Bis zur kaputten Stelle ist alles lesbar. Ein Zeichen, das es in XML nicht gibt, führt genau dorthin.
            let good = String::from_utf8_lossy(&bytes[..error.at]);
            document::read(this, &format!("{}\u{1}", good), address)
        }
    }
}
unsafe fn read(path: &str) -> Result<Vec<u8>, u32> {
    // Lesen, andere dürfen lesen, schreiben und löschen
    let file = CreateFileW(zero(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0x80, 0);
    if file == NO_HANDLE {
        return Err(client::last_error());
    }
    let mut size = nt::Full::default();
    let answer = if GetFileSizeEx(file, &mut size) == 0 { Err(client::last_error()) } else { usize::try_from(u64::from(size)).ok().filter(|&size| size <= MOST).ok_or(8) };
    let answer = answer.and_then(|size| {
        let mut bytes = vec![0; size];
        let (mut at, mut count) = (0, 1);
        while at < size && count > 0 {
            if ReadFile(file, bytes[at..].as_mut_ptr(), (size - at).min(1 << 24) as u32, &mut count, 0) == 0 {
                return Err(client::last_error());
            }
            at += count as usize;
        }
        bytes.truncate(at);
        Ok(bytes)
    });
    CloseHandle(file);
    answer
}
/// `file:///C:/Ordner/a%20b.xml` als Pfad
fn from_address(address: &str) -> String {
    let rest = address[5..].trim_start_matches('/');
    let rest = if address[5..].starts_with("//") && !address[5..].starts_with("///") && rest.as_bytes().get(1) != Some(&b':') { format!("\\\\{rest}") } else { rest.to_string() };
    let mut bytes = Vec::new();
    let mut all = rest.bytes();
    while let Some(byte) = all.next() {
        let digits = all.as_slice_pair();
        match digits.filter(|_| byte == b'%') {
            Some(value) => {
                bytes.push(value);
                all.nth(1);
            }
            None => bytes.push(if byte == b'/' { b'\\' } else { byte }),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}
trait Pair {
    /// Die nächsten zwei Zeichen als hexadezimale Zahl
    fn as_slice_pair(&self) -> Option<u8>;
}
impl Pair for core::str::Bytes<'_> {
    fn as_slice_pair(&self) -> Option<u8> {
        let mut ahead = self.clone();
        let mut digit = || (ahead.next()? as char).to_digit(16);
        Some((digit()? << 4 | digit()?) as u8)
    }
}
unsafe fn to_address(path: &str) -> String {
    let mut full = vec![0; 1024];
    let length = GetFullPathNameW(zero(path).as_ptr(), full.len() as u32, full.as_mut_ptr(), null_mut()) as usize;
    let path = if (1..full.len()).contains(&length) { String::from_utf16_lossy(&full[..length]) } else { path.into() };
    let path = path.replace('\\', "/").replace('%', "%25").replace(' ', "%20").replace('#', "%23");
    if path.starts_with("//") { format!("file:{path}") } else { format!("file:///{path}") }
}
/// Holt über `urlmon`, damit gelten dieselben Regeln wie für andere Programme.
unsafe fn from_net(address: &str) -> Result<Vec<u8>, u32> {
    let work = GetProcAddress(LoadLibraryW(zero("urlmon.dll").as_ptr()), c"URLOpenBlockingStreamW".as_ptr().cast());
    if work == 0 {
        return Err(FAILED);
    }
    let address = zero(address);
    let mut stream = 0;
    let error = bridge::call!(work; unsafe extern "system" fn(u64, *const u16, *mut u64, u32, u64) -> u32; 0, address.as_ptr(), &mut stream, 0, 0);
    if (error as i32) < 0 || stream == 0 {
        return Err(if error == 0 { FAILED } else { error });
    }
    let bytes = from_stream(stream as usize);
    com::release(stream);
    bytes
}
/// Fragt nach einem Datenstrom. Die Bindung gehört dem Aufrufer.
unsafe fn stream(object: usize) -> Result<u64, u32> {
    let mut found = 0;
    if com::query(object as u64, &STREAM, &mut found) as i32 >= 0 && found != 0 || com::query(object as u64, &SEQUENTIAL, &mut found) as i32 >= 0 && found != 0 { Ok(found) } else { Err(INVALID) }
}
unsafe fn from_stream(object: usize) -> Result<Vec<u8>, u32> {
    let stream = stream(object)?;
    let work: unsafe extern "system" fn(usize, *mut u8, u32, *mut u32) -> u32 = com::method(stream, 3);
    let mut all = Vec::new();
    let mut part = vec![0u8; 0x1_0000];
    let answer = loop {
        let mut count = 0;
        let error = work(stream as usize, part.as_mut_ptr(), part.len() as u32, &mut count);
        if error as i32 >= 0 {
            all.extend_from_slice(&part[..(count as usize).min(part.len())]);
        }
        match error {
            _ if all.len() > MOST => break Err(com::NO_MEMORY),
            _ if error as i32 >= 0 && count > 0 => {}
            _ if error as i32 >= 0 => break Ok(all),
            _ => break Err(error),
        }
    };
    com::release(stream);
    answer
}

pub unsafe fn save(this: *mut Face, target: Variant) -> Result<u32, u32> {
    let (text, encoding) = {
        let mut world = WORLD.lock();
        let place = world.place(this);
        let style = world.style(place);
        let dom = world.dom(place);
        let first = dom.children(place.id).first().filter(|&&id| dom.name(id) == "xml" && dom.kind(id) == dom::Kind::Instruction);
        let encoding = first.and_then(|&id| dom.find_attribute(id, "encoding")).map(|id| dom.value(id).to_ascii_lowercase());
        // MSXML 6 schreibt ein Zeichen, das fehlt, als Nummer. MSXML 3 gibt auf.
        let knows: fn(char) -> bool = match encoding.as_deref() {
            Some("us-ascii") => |c| c.is_ascii(),
            Some("iso-8859-1" | "latin1") => |c| u32::from(c) < 256,
            Some("windows-1252") => |c| in_1252(c).is_some(),
            _ => |_| true,
        };
        (dom.write(place.id, Style { file: true, knows: if style.new && target.object().is_none_or(|object| ours(object).is_err()) { knows } else { |_| true }, ..style }), encoding)
    };
    if let Some(other) = target.object().and_then(|object| ours(object).ok()) {
        return if document::read(other, &text, "") { Ok(OK) } else { Err(INVALID) };
    }
    let bytes = encode(&text, encoding.as_deref().unwrap_or("utf-8")).ok_or(FAILED)?;
    if let Some(object) = target.object() {
        let stream = stream(object)?;
        let work: unsafe extern "system" fn(usize, *const u8, u32, *mut u32) -> u32 = com::method(stream, 4);
        let mut count = 0;
        let error = work(stream as usize, bytes.as_ptr(), bytes.len() as u32, &mut count);
        com::release(stream);
        return match error {
            _ if (error as i32) < 0 => Err(error),
            _ if (count as usize) < bytes.len() => Err(FAILED),
            _ => Ok(OK),
        };
    }
    let target = target.direct();
    if target.kind != 8 {
        return Err(INVALID);
    }
    let name = target.text()?;
    if name.is_empty() {
        return Err(INVALID);
    }
    let path = if name.get(..5).is_some_and(|start| start.eq_ignore_ascii_case("file:")) { from_address(&name) } else { name };
    // Neu anlegen oder ersetzen
    let file = CreateFileW(zero(&path).as_ptr(), 0x4000_0000, 1, 0, 2, 0x80, 0);
    if file == NO_HANDLE {
        return Err(0x8007_0000 | client::last_error());
    }
    let mut count = 0;
    let good = WriteFile(file, bytes.as_ptr(), bytes.len() as u32, &mut count, 0) != 0;
    let error = client::last_error();
    CloseHandle(file);
    if good && count as usize == bytes.len() { Ok(OK) } else { Err(if good { FAILED } else { 0x8007_0000 | error }) }
}
fn in_1252(c: char) -> Option<u8> {
    if c.is_ascii() { Some(c as u8) } else { (128..=255).find(|&byte| base::text::from_1252(byte) == c) }
}
/// `None`: Zeichensatz unbekannt, oder ein Zeichen fehlt darin
fn encode(text: &str, encoding: &str) -> Option<Vec<u8>> {
    match encoding {
        "utf-8" => Some(text.into()),
        "utf-16" => Some([0xfeff].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect()),
        "us-ascii" => text.is_ascii().then(|| text.into()),
        "iso-8859-1" | "latin1" => text.chars().map(|c| u8::try_from(u32::from(c)).ok()).collect(),
        "windows-1252" => text.chars().map(in_1252).collect(),
        _ => None,
    }
}
