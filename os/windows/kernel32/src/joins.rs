// SPDX-License-Identifier: GPL-2.0-or-later
//! Pfade verbinden, glätten und kürzen, mit bekannter Pufferlänge. Gemessen an echtem Windows. Ob es den Pfad gibt, spielt keine Rolle.
use crate::file;
use alloc::vec::Vec;
use base::text::slice;

const SLASH: u16 = b'\\' as u16;
const DOT: u16 = b'.' as u16;
const COLON: u16 = b':' as u16;
const INVALID: u32 = 0x8007_0057;
const TOO_SMALL: u32 = 0x8007_007a;
const TOO_LONG: u32 = 0x8007_00ce;
/// Längere Pfade gibt es nur mit einem Schalter, den diese Funktionen nicht haben. Die 0 am Ende zählt mit.
const MOST: usize = 260;
const MOST_ROOM: usize = 0x8000;

fn has_drive(path: &[u16]) -> bool {
    matches!(path, [letter, COLON, ..] if u8::try_from(*letter).is_ok_and(|c| c.is_ascii_alphabetic()))
}
/// Länge von `\\?\Volume{…}`, sonst 0
fn volume(path: &[u16]) -> usize {
    const LENGTH: usize = r"\\?\Volume{12345678-1234-1234-1234-123456789012}".len();
    if path.len() >= LENGTH && file::same(&path[..11], r"\\?\Volume{") && path[LENGTH - 1] == b'}'.into() { LENGTH } else { 0 }
}
/// Hier geht es nicht weiter nach oben.
fn is_root(path: &[u16]) -> bool {
    matches!(path, [] | [SLASH] | [SLASH, SLASH] | [_, COLON, SLASH]) || path.len() == volume(path) + 1 && path.last() == Some(&SLASH)
}
fn without_prefix(path: &[u16]) -> Vec<u16> {
    match path.get(..4) {
        Some(start) if file::same(start, r"\\?\") => match &path[4..] {
            rest if rest.len() >= 4 && file::same(&rest[..4], r"UNC\") => [&[SLASH, SLASH], &rest[4..]].concat(),
            rest if has_drive(rest) => rest.into(),
            _ => path.into(),
        },
        _ => path.into(),
    }
}
/// Räumt `.` und `..` auf. Doppelte Trennzeichen bleiben stehen.
fn canonical(path: &[u16]) -> Vec<u16> {
    let path = without_prefix(path);
    let (mut out, mut at) = (Vec::with_capacity(path.len() + 1), 0);
    while at < path.len() {
        let end = path[at..].iter().position(|&c| c == SLASH).map_or(path.len(), |count| at + count);
        let part = &path[at..end];
        let up = matches!(part, [DOT, DOT]);
        if !up && !matches!(part, [DOT]) {
            out.extend_from_slice(part);
            out.extend((end < path.len()).then_some(SLASH));
            at = end + 1;
        } else if is_root(&out) {
            at = end + 1;
        } else {
            // Das Trennzeichen nach den Punkten gilt, dafür fällt das davor weg.
            out.pop();
            if up {
                out.truncate(out.iter().rposition(|&c| c == SLASH).unwrap_or(0));
            }
            out.extend((end < path.len()).then_some(SLASH));
            at = end + 1;
        }
    }
    // Punkte am Ende zählen nicht, außer nach einem Stern.
    while matches!(out[..], [.., before, DOT] if before != u16::from(b'*')) || matches!(out[..], [DOT]) {
        out.pop();
    }
    if out.is_empty() || out.len() == 2 && out[1] == COLON || out.len() == volume(&out) {
        out.push(SLASH);
    }
    out
}
/// Bis hierhin reicht der Anfang: das Laufwerk mit seinem Trennzeichen, oder Rechner und Freigabe
fn root(text: &[u16]) -> usize {
    let after = |from: usize| text[from..].iter().position(|&c| c == SLASH).map_or(text.len(), |count| from + count);
    // Rechner und Freigabe
    let share = |from: usize| if after(from) < text.len() { after(after(from) + 1) } else { text.len() };
    let long = text.get(..4).is_some_and(|start| file::same(start, r"\\?\"));
    let drive = |from: usize| from + 2 + usize::from(text.get(from + 2) == Some(&SLASH));
    if volume(text) > 0 {
        text.len().min(volume(text) + 1)
    } else if long && text.len() >= 8 && file::same(&text[4..8], r"UNC\") {
        share(8)
    } else if long && has_drive(&text[4..]) {
        drive(4)
    } else if text.starts_with(&[SLASH, SLASH]) {
        share(2)
    } else if has_drive(text) {
        drive(0)
    } else {
        usize::from(text.first() == Some(&SLASH))
    }
}
unsafe fn put(path: &[u16], to: *mut u16, room: usize) -> u32 {
    let status = if path.len() >= MOST { TOO_LONG } else if path.len() >= room { TOO_SMALL } else { 0 };
    let path = if status == 0 { path } else { &[] };
    core::ptr::copy_nonoverlapping(path.as_ptr(), to, path.len());
    to.add(path.len()).write(0);
    status
}
#[bridge::export]
pub unsafe extern "system" fn PathCchCanonicalize(to: *mut u16, room: usize, from: *const u16) -> u32 {
    if to.is_null() || from.is_null() || !(1..=MOST_ROOM).contains(&room) {
        return INVALID;
    }
    put(&canonical(slice(from)), to, room)
}
/// Ist `more` selbst schon vollständig, gilt es allein.
#[bridge::export]
pub unsafe extern "system" fn PathCchCombine(to: *mut u16, room: usize, start: *const u16, more: *const u16) -> u32 {
    if to.is_null() || start.is_null() && more.is_null() || !(1..=MOST_ROOM).contains(&room) {
        return INVALID;
    }
    let read = |text: *const u16| if text.is_null() { &[][..] } else { slice(text) };
    let (start, more) = (read(start), read(more));
    let full = match more {
        [SLASH, SLASH, ..] => more.into(),
        _ if has_drive(more) => more.into(),
        // Vom Anfang des Laufwerks oder der Freigabe aus
        [SLASH, ..] => {
            let start = without_prefix(start);
            let root = root(&start);
            if root == 0 && !start.is_empty() {
                to.write(0);
                return INVALID;
            }
            [start[..root].strip_suffix(&[SLASH]).unwrap_or(&start[..root]), more].concat()
        }
        [] => start.into(),
        _ => {
            let between: &[u16] = if matches!(start.last(), None | Some(&SLASH)) { &[] } else { &[SLASH] };
            [start, between, more].concat()
        }
    };
    put(&canonical(&full), to, room)
}
#[bridge::export]
pub unsafe extern "system" fn PathCchAppend(path: *mut u16, room: usize, more: *const u16) -> u32 {
    let skipped = usize::from(!more.is_null() && matches!(slice(more), [SLASH, rest @ ..] if rest.first() != Some(&SLASH)));
    if path.is_null() { INVALID } else { PathCchCombine(path, room, path, more.wrapping_add(skipped)) }
}
/// Der Text, wenn er mit seiner 0 in `room` passt
unsafe fn known<'a>(path: *mut u16, room: usize) -> Option<&'a [u16]> {
    if path.is_null() || !(1..=MOST_ROOM).contains(&room) {
        return None;
    }
    let length = (0..room).find(|&at| path.add(at).read() == 0)?;
    Some(core::slice::from_raw_parts(path, length))
}
/// Nimmt die Endung weg. 1, wenn es keine gibt, und eine mit Leerzeichen ist keine.
#[bridge::export]
pub unsafe extern "system" fn PathCchRemoveExtension(path: *mut u16, room: usize) -> u32 {
    let Some(text) = known(path, room) else { return INVALID };
    match text.iter().rposition(|&c| matches!(c, SLASH | 0x2e | 0x20)).filter(|&at| text[at] == 0x2e) {
        Some(at) => {
            path.add(at).write(0);
            0
        }
        None => 1,
    }
}
/// Nimmt einen Schrägstrich am Ende weg, außer er gehört zum Laufwerk.
#[bridge::export]
pub unsafe extern "system" fn PathCchRemoveBackslash(path: *mut u16, room: usize) -> u32 {
    let Some(text) = known(path, room) else { return INVALID };
    let is_root = text.len() <= 1 || text[text.len() - 2] == 0x3a;
    if text.last() != Some(&SLASH) || is_root {
        return 1;
    }
    path.add(text.len() - 1).write(0);
    0
}
/// Nimmt das letzte Stück weg. 1, wenn es nur noch den Anfang gibt.
#[bridge::export]
pub unsafe extern "system" fn PathCchRemoveFileSpec(path: *mut u16, room: usize) -> u32 {
    if path.is_null() || !(1..=MOST_ROOM).contains(&room) {
        return INVALID;
    }
    let text = slice(path);
    if text.len() > room {
        return INVALID;
    }
    let root = root(text);
    let mut end = text.iter().rposition(|&c| c == SLASH).map_or(root, |at| at.max(root));
    while end > root && text[end - 1] == SLASH {
        end -= 1;
    }
    if end == text.len() {
        return 1;
    }
    path.add(end).write(0);
    0
}
