// SPDX-License-Identifier: GPL-2.0-or-later
//! Was in einer Datei steckt: erst ihr Anfang, dann die Endung, dann was der Server behauptet
use crate::*;

const UNKNOWN: u32 = 0x8007_0002;
const BINARY: &str = "application/octet-stream";
const TEXT: &str = "text/plain";
const ZIP: &str = "application/x-zip-compressed";
/// Bild oder Programm, das man am Anfang erkennt. Der zweite Name gilt mit `FMFD_RETURNUPDATEDIMGMIMES`.
const STARTS: [(&[u8], &str, &str); 11] = [(b"GIF87a", "image/gif", "image/gif"), (b"GIF89a", "image/gif", "image/gif"), (b"\xff\xd8", "image/pjpeg", "image/jpeg"),
    (b"\x89PNG\r\n\x1a\n", "image/x-png", "image/png"), (b"MZ", "application/x-msdownload", "application/x-msdownload"), (b"PK\x03\x04", ZIP, ZIP), (b"%PDF", "application/pdf", "application/pdf"),
    (b"\x1f\x8b", "application/x-gzip-compressed", "application/x-gzip-compressed"), (b"%!", "application/postscript", "application/postscript"), (b"{\\rtf", "text/richtext", "text/richtext"),
    (b"<?xml ", "text/xml", "text/xml")];
const ENDINGS: [(&str, &str); 38] = [("htm", "text/html"), ("html", "text/html"), ("css", "text/css"), ("js", "text/javascript"), ("json", "application/json"), ("xml", "text/xml"), ("txt", TEXT), ("csv", "text/csv"),
    ("png", "image/png"), ("jpg", "image/jpeg"), ("jpeg", "image/jpeg"), ("gif", "image/gif"), ("bmp", "image/bmp"), ("ico", "image/x-icon"), ("svg", "image/svg+xml"), ("webp", "image/webp"), ("tif", "image/tiff"),
    ("tiff", "image/tiff"), ("pdf", "application/pdf"), ("zip", ZIP), ("exe", "application/x-msdownload"), ("dll", "application/x-msdownload"), ("msi", "application/x-msi"), ("gz", "application/x-gzip"), ("tar", "application/x-tar"),
    ("7z", "application/x-7z-compressed"), ("wav", "audio/wav"), ("mp3", "audio/mpeg"), ("m4a", "audio/mp4"), ("mp4", "video/mp4"), ("avi", "video/avi"), ("webm", "video/webm"), ("wmv", "video/x-ms-wmv"),
    ("rtf", "application/msword"), ("doc", "application/msword"), ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
    ("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"), ("pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation")];
const HTML: [&str; 10] = ["<html", "<head", "<title", "<body", "<script", "<a href", "<pre", "<img", "<plaintext", "<table"];

fn by_ending(url: &str) -> Option<&'static str> {
    let path = &url[..url.find(['?', '#']).unwrap_or(url.len())];
    let ending = path[path.rfind(['/', '\\']).map_or(0, |at| at + 1)..].rsplit_once('.')?.1;
    ENDINGS.iter().find(|one| one.0.eq_ignore_ascii_case(ending)).map(|one| one.1)
}
pub fn find(data: &[u8], url: &str, proposed: &str, updated: bool) -> Option<String> {
    let data = &data[..data.len().min(256)];
    let ending = by_ending(url);
    if data.is_empty() {
        return ending.or((!proposed.is_empty()).then_some(proposed)).map(Into::into);
    }
    let start = STARTS.iter().find(|one| data.starts_with(one.0)).map(|one| if updated { one.2 } else { one.1 });
    // Was der Server nennt, gilt, außer er sagt damit nichts.
    let is_vague = proposed.is_empty() || [TEXT, BINARY].iter().any(|vague| vague.eq_ignore_ascii_case(proposed));
    match start {
        // Hinter einem Archiv steckt oft etwas Genaueres, das weiß die Endung.
        Some(ZIP) => return Some(ending.filter(|_| is_vague).unwrap_or(if is_vague { ZIP } else { proposed }).into()),
        Some(found) if is_vague => return Some(found.into()),
        _ if !is_vague => return Some(proposed.into()),
        _ => {}
    }
    let lower: String = data.iter().map(|&byte| char::from(byte.to_ascii_lowercase())).collect();
    // Nach dem Namen muss die Marke weitergehen oder enden.
    if HTML.iter().any(|tag| lower.match_indices(tag).any(|(at, _)| lower[at + tag.len()..].starts_with([' ', '>', '=', '\t', '\r', '\n']))) {
        return Some("text/html".into());
    }
    let is_binary = data.iter().any(|&byte| byte < b' ' && !b"\t\n\x0c\r\x1b".contains(&byte));
    Some(ending.unwrap_or(if is_binary { BINARY } else { TEXT }).into())
}
#[bridge::export]
pub unsafe extern "system" fn FindMimeFromData(_context: u64, url: *const u16, data: *const u8, size: u32, proposed: *const u16, flags: u32, result: *mut *mut u16, _reserved: u32) -> u32 {
    const UPDATED: u32 = 0x20;
    if result.is_null() || url.is_null() && data.is_null() {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    let data = if data.is_null() { &[] } else { core::slice::from_raw_parts(data, size as usize) };
    let (url, proposed) = (text(W, url.cast()).unwrap_or_default(), text(W, proposed.cast()).unwrap_or_default());
    let Some(found) = find(data, &url, &proposed, flags & UPDATED != 0) else { return UNKNOWN };
    com::give(&found.encode_utf16().collect::<alloc::vec::Vec<_>>(), result)
}
