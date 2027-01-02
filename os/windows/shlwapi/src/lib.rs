// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Helfer der Shell: Pfade zerlegen und zusammensetzen, Muster vergleichen, Farben umrechnen.
//! Reine Textarbeit, keine dieser Funktionen sieht auf dem Datenträger nach.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;
mod more;
mod stream;
mod url;
use alloc::vec::Vec;
use base::text::slice;

/// So viele Zeichen samt der 0 passen in jeden Puffer für einen Pfad.
const MAX_PATH: usize = 260;
const BACKSLASH: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;
const COLON: u16 = b':' as u16;
const DOT: u16 = b'.' as u16;

unsafe fn text_of<'a>(text: *const u16) -> &'a [u16] {
    if text.is_null() { &[] } else { slice(text) }
}
/// Schreibt einen Pfad in einen Puffer mit `MAX_PATH` Zeichen. Passt er nicht, steht dort ein leerer Text.
unsafe fn put(path: &[u16], target: *mut u16) -> bool {
    let fits = path.len() < MAX_PATH;
    let path = if fits { path } else { &[] };
    core::ptr::copy(path.as_ptr(), target, path.len());
    target.add(path.len()).write(0);
    fits
}
fn is_letter(c: u16) -> bool {
    u8::try_from(c).is_ok_and(|c| c.is_ascii_alphabetic())
}
fn is_unc(path: &[u16]) -> bool {
    path.starts_with(&[BACKSLASH, BACKSLASH])
}
/// Länge des Anfangs, den `..` nicht verlassen kann: `C:\`, `\`, `\\Server\Freigabe`
fn root(path: &[u16]) -> usize {
    match path {
        [BACKSLASH, BACKSLASH, rest @ ..] => {
            let mut ends = rest.iter().enumerate().filter(|(_, &c)| c == BACKSLASH).map(|(at, _)| at + 2);
            ends.nth(1).unwrap_or(path.len())
        }
        [BACKSLASH, ..] => 1,
        [_, COLON, BACKSLASH, ..] => 3,
        [_, COLON, ..] => 2,
        _ => 0,
    }
}

fn file_name(path: &[u16]) -> usize {
    let is_break = |c: u16| matches!(c, BACKSLASH | SLASH | COLON);
    (1..path.len()).rev().find(|&at| is_break(path[at - 1]) && !matches!(path[at], BACKSLASH | SLASH)).unwrap_or(0)
}
fn extension(path: &[u16]) -> usize {
    let last = path.iter().rposition(|&c| c == DOT || c == BACKSLASH || c == b' '.into());
    last.filter(|&at| path[at] == DOT).unwrap_or(path.len())
}
#[bridge::export]
pub unsafe extern "system" fn PathFindFileNameW(path: *const u16) -> *const u16 {
    path.wrapping_add(file_name(text_of(path)))
}
#[bridge::export]
pub unsafe extern "system" fn PathFindFileNameA(path: *const u8) -> *const u8 {
    let wide: alloc::vec::Vec<u16> = if path.is_null() { alloc::vec::Vec::new() } else { base::text::slice(path).iter().map(|&byte| byte.into()).collect() };
    path.wrapping_add(file_name(&wide))
}
#[bridge::export]
pub unsafe extern "system" fn PathFindExtensionW(path: *const u16) -> *const u16 {
    path.wrapping_add(extension(text_of(path)))
}
#[bridge::export]
pub unsafe extern "system" fn PathStripPathW(path: *mut u16) {
    let text = text_of(path);
    let start = file_name(text);
    if start > 0 {
        core::ptr::copy(path.add(start), path, text.len() - start + 1);
    }
}
#[bridge::export]
pub unsafe extern "system" fn PathRemoveExtensionW(path: *mut u16) {
    let text = text_of(path);
    let end = extension(text);
    if end < text.len() {
        path.add(end).write(0);
    }
}
#[bridge::export]
pub unsafe extern "system" fn PathRemoveFileSpecW(path: *mut u16) -> i32 {
    let text = text_of(path);
    let root = root(text);
    let end = text.iter().rposition(|&c| c == BACKSLASH).unwrap_or(0).max(root);
    if end >= text.len() {
        return 0;
    }
    path.add(end).write(0);
    1
}
#[bridge::export]
pub unsafe extern "system" fn PathIsRelativeW(path: *const u16) -> i32 {
    i32::from(root(text_of(path)) == 0)
}
#[bridge::export]
pub unsafe extern "system" fn PathGetDriveNumberW(path: *const u16) -> i32 {
    match text_of(path) {
        [letter, COLON, ..] if is_letter(*letter) => i32::from((*letter | 0x20) - u16::from(b'a')),
        _ => -1,
    }
}
#[bridge::export]
pub unsafe extern "system" fn PathIsNetworkPathW(path: *const u16) -> i32 {
    let path = text_of(path);
    // `\\?\` und `\\.\` benennen Geräte an diesem PC.
    i32::from(is_unc(path) && !matches!(path.get(2..4), Some([c, BACKSLASH]) if *c == b'?'.into() || *c == DOT))
}

/// Anfang eines Pfads, wie ihn die Funktionen für Wurzeln sehen: Netz (`\\` oder `\\?\UNC\`), langes Laufwerk (`\\?\C:`) oder sonst etwas
enum Start {
    Net(usize),
    Long,
    /// `\\?\` und dahinter nichts Bekanntes
    Odd,
    Plain,
}
fn starts(path: &[u16]) -> Start {
    const MARK: u16 = b'?' as u16;
    let [BACKSLASH, BACKSLASH, rest @ ..] = path else { return Start::Plain };
    match rest {
        [MARK, BACKSLASH, letter, COLON, ..] if is_letter(*letter) => Start::Long,
        [MARK, BACKSLASH, rest @ ..] => {
            let unc = rest.len() >= 4 && rest[3] == BACKSLASH && rest[..3].iter().zip(b"UNC").all(|(&c, &name)| c & !0x20 == u16::from(name));
            if unc { Start::Net(8) } else { Start::Odd }
        }
        _ => Start::Net(2),
    }
}
/// Hinter dem Server und hinter der Freigabe, jeweils ohne `\`. Fehlt die Freigabe, sind beide gleich.
fn net_parts(path: &[u16], from: usize) -> (usize, usize) {
    let next = |from: usize| path[from..].iter().position(|&c| c == BACKSLASH).map_or(path.len(), |at| from + at);
    let server = next(from);
    let share = if server < path.len() { next(server + 1) } else { server };
    (server, if share == server + 1 { server } else { share })
}
fn is_root(path: &[u16]) -> bool {
    match starts(path) {
        Start::Net(from) => {
            let (server, share) = net_parts(path, from);
            server == path.len() || share == path.len() && share > server
        }
        Start::Long => path.len() == 7 && path[6] == BACKSLASH,
        Start::Odd => false,
        Start::Plain => matches!(path, [BACKSLASH]) || matches!(path, [letter, COLON, BACKSLASH] if is_letter(*letter)),
    }
}
#[bridge::export]
pub unsafe extern "system" fn PathIsRootW(path: *const u16) -> i32 {
    is_root(text_of(path)).into()
}
#[bridge::export]
pub unsafe extern "system" fn PathIsUNCW(path: *const u16) -> i32 {
    matches!(starts(text_of(path)), Start::Net(_)).into()
}
#[bridge::export]
pub unsafe extern "system" fn PathIsUNCServerW(path: *const u16) -> i32 {
    let path = text_of(path);
    matches!(starts(path), Start::Net(from) if !path[from..].contains(&BACKSLASH)).into()
}
#[bridge::export]
pub unsafe extern "system" fn PathIsUNCServerShareW(path: *const u16) -> i32 {
    let path = text_of(path);
    matches!(starts(path), Start::Net(from) if path[from..].iter().filter(|&&c| c == BACKSLASH).count() == 1).into()
}
#[bridge::export]
pub unsafe extern "system" fn PathStripToRootW(path: *mut u16) -> i32 {
    if path.is_null() {
        return 0;
    }
    let text = slice(path);
    let colon = |at: usize| at + usize::from(text.get(at) == Some(&BACKSLASH));
    let end = match starts(text) {
        Start::Net(from) => net_parts(text, from).1,
        Start::Long => colon(6),
        Start::Odd => 0,
        Start::Plain => match text {
            [BACKSLASH, ..] => 1,
            [letter, COLON, ..] if is_letter(*letter) => colon(2),
            _ => 0,
        },
    };
    path.add(end).write(0);
    (end > 0).into()
}
/// Hinter dem Anfang, `NULL` ohne Anfang
#[bridge::export]
pub unsafe extern "system" fn PathSkipRootW(path: *const u16) -> *const u16 {
    let text = text_of(path);
    let after = |end: usize| (end + 1).min(text.len());
    let end = match starts(text) {
        Start::Net(from) => {
            let (server, share) = net_parts(text, from);
            after(share.max(server))
        }
        Start::Long => after(6),
        Start::Odd => return core::ptr::null(),
        Start::Plain => match text {
            [BACKSLASH, ..] => 1,
            [letter, COLON, BACKSLASH, ..] if is_letter(*letter) => 3,
            _ => return core::ptr::null(),
        },
    };
    path.add(end)
}
const QUOTE: u16 = b'"' as u16;
const SPACE: u16 = b' ' as u16;
/// In Anführungszeichen, wenn ein Leerzeichen darin ist und es dann noch passt
#[bridge::export]
pub unsafe extern "system" fn PathQuoteSpacesW(path: *mut u16) -> i32 {
    let text = text_of(path);
    if !text.contains(&SPACE) || text.len() + 3 > MAX_PATH {
        return 0;
    }
    let length = text.len();
    core::ptr::copy(path, path.add(1), length);
    path.write(QUOTE);
    path.add(length + 1).write(QUOTE);
    path.add(length + 2).write(0);
    1
}
/// Groß und klein ist egal.
#[bridge::export]
pub unsafe extern "system" fn StrStrIW(text: *const u16, wanted: *const u16) -> *const u16 {
    if text.is_null() || wanted.is_null() || *wanted == 0 {
        return core::ptr::null();
    }
    let same = |a: &u16, b: &u16| lower(*a) == lower(*b);
    let (all, wanted) = (text_of(text), text_of(wanted));
    let found = all.windows(wanted.len()).position(|part| part.iter().zip(wanted).all(|(a, b)| same(a, b)));
    found.map_or(core::ptr::null(), |at| text.add(at))
}
/// Vorschläge beim Tippen von Pfaden gibt es nicht, das Feld bleibt ein gewöhnliches.
#[bridge::export]
pub extern "system" fn SHAutoComplete(_edit: u64, _flags: u32) -> u32 {
    com::NOT_IMPLEMENTED as u32
}
/// Nimmt Zeichen aus `unwanted` an beiden Enden weg.
#[bridge::export]
pub unsafe extern "system" fn StrTrimW(text: *mut u16, unwanted: *const u16) -> i32 {
    if text.is_null() || unwanted.is_null() {
        return 0;
    }
    let (all, unwanted) = (text_of(text).to_vec(), text_of(unwanted));
    let wanted = |unit: &u16| !unwanted.contains(unit);
    let start = all.iter().position(wanted).unwrap_or(all.len());
    let end = all.iter().rposition(wanted).map_or(start, |last| last + 1);
    if end - start == all.len() {
        return 0;
    }
    core::ptr::copy_nonoverlapping(all[start..end].as_ptr(), text, end - start);
    text.add(end - start).write(0);
    1
}
/// Umgebungsvariablen setzt es nicht ein, der Pfad bleibt also, wie er ist.
#[bridge::export]
pub extern "system" fn PathUnExpandEnvStringsW(_path: *const u16, _target: *mut u16, _size: u32) -> i32 {
    0
}
#[bridge::export]
pub unsafe extern "system" fn PathUnquoteSpacesW(path: *mut u16) -> i32 {
    let text = text_of(path);
    let [QUOTE, inner @ ..] = text else { return 0 };
    let length = match inner {
        [] => 0,
        [inner @ .., QUOTE] => inner.len(),
        _ => return 0,
    };
    core::ptr::copy(path.add(1), path, length);
    path.add(length).write(0);
    1
}
#[bridge::export]
pub unsafe extern "system" fn PathRemoveBlanksW(path: *mut u16) {
    let text = text_of(path);
    let start = text.iter().take_while(|&&c| c == SPACE).count();
    let end = text.iter().rposition(|&c| c != SPACE).map_or(start, |at| at + 1);
    if !path.is_null() {
        core::ptr::copy(path.add(start), path, end - start);
        path.add(end - start).write(0);
    }
}
/// Liefert das Ende, `NULL`, wenn kein Platz mehr ist.
#[bridge::export]
pub unsafe extern "system" fn PathAddBackslashW(path: *mut u16) -> *mut u16 {
    let text = text_of(path);
    let length = text.len();
    if path.is_null() || matches!(text, [] | [.., BACKSLASH]) {
        return path.wrapping_add(length);
    }
    if length + 1 >= MAX_PATH {
        return core::ptr::null_mut();
    }
    path.add(length).write(BACKSLASH);
    path.add(length + 1).write(0);
    path.add(length + 1)
}
/// Liefert das letzte Zeichen von vorher.
#[bridge::export]
pub unsafe extern "system" fn PathRemoveBackslashW(path: *mut u16) -> *mut u16 {
    let text = text_of(path);
    let last = text.len().saturating_sub(1);
    if text.last() == Some(&BACKSLASH) && !is_root(text) {
        path.add(last).write(0);
    }
    path.wrapping_add(last)
}
unsafe fn with_extension(path: *mut u16, end: usize, extension: *const u16) -> i32 {
    let full = [&slice(path)[..end], text_of(extension)].concat();
    if full.len() >= MAX_PATH {
        return 0;
    }
    put(&full, path).into()
}
/// Nur, wenn es noch keine gibt. Ohne Angabe wird es `.exe`.
#[bridge::export]
pub unsafe extern "system" fn PathAddExtensionW(path: *mut u16, new: *const u16) -> i32 {
    let text = text_of(path);
    if path.is_null() || extension(text) < text.len() {
        return 0;
    }
    let program = [b'.' as u16, b'e' as u16, b'x' as u16, b'e' as u16, 0];
    with_extension(path, text.len(), if new.is_null() { program.as_ptr() } else { new })
}
#[bridge::export]
pub unsafe extern "system" fn PathRenameExtensionW(path: *mut u16, new: *const u16) -> i32 {
    if path.is_null() || new.is_null() { 0 } else { with_extension(path, extension(slice(path)), new) }
}
/// Länge des gemeinsamen Anfangs aus ganzen Teilen. Nur bei `C:\` gehört der letzte `\` dazu.
fn common(one: &[u16], two: &[u16]) -> usize {
    let is_net = is_unc(one);
    if is_net != is_unc(two) {
        return 0;
    }
    let same = one.iter().zip(two).take_while(|(&a, &b)| lower(a) == lower(b)).count();
    let ends = |path: &[u16]| path.get(same).is_none_or(|&c| c == BACKSLASH);
    let mut length = if ends(one) && ends(two) { same } else { one[..same].iter().rposition(|&c| c == BACKSLASH).unwrap_or(0) };
    // Sind beide gleich, bleibt ein umgekehrter Schrägstrich am Ende stehen.
    if length == same && same > 0 && one[same - 1] == BACKSLASH && (one.len() > same || two.len() > same) {
        length -= 1;
    }
    // Bei `\\` allein ist noch nichts gemeinsam.
    if is_net && length < 3 {
        return 0;
    }
    // Zwei Zeichen hält Windows immer für ein Laufwerk.
    if length == 2 { 3 } else { length }
}
/// `target` bekommt den gemeinsamen Anfang, wenn es nicht `NULL` ist.
#[bridge::export]
pub unsafe extern "system" fn PathCommonPrefixW(one: *const u16, two: *const u16, target: *mut u16) -> i32 {
    let first = text_of(one);
    let length = if one.is_null() || two.is_null() { 0 } else { common(first, slice(two)) };
    if !target.is_null() {
        put(&first[..length.min(first.len())], target);
    }
    length as i32
}
#[bridge::export]
pub unsafe extern "system" fn PathIsPrefixW(prefix: *const u16, path: *const u16) -> i32 {
    i32::from(!prefix.is_null() && !path.is_null() && common(slice(prefix), slice(path)) == slice(prefix).len())
}
#[bridge::export]
pub unsafe extern "system" fn PathIsSameRootW(one: *const u16, two: *const u16) -> i32 {
    let end = PathSkipRootW(one);
    if end.is_null() || two.is_null() {
        return 0;
    }
    let root = end.offset_from(one) as i32;
    // Der letzte `\` zählt nicht mit, außer bei `C:\`.
    let same = common(slice(one), slice(two)) as i32;
    i32::from(root <= same + 1)
}

/// Löst `.` und `..` auf.
fn canonical(path: &[u16]) -> Vec<u16> {
    let start = root(path);
    let mut parts: Vec<&[u16]> = Vec::new();
    for part in path[start..].split(|&c| c == BACKSLASH) {
        match part {
            [DOT] => {}
            [DOT, DOT] => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    let mut full = path[..start].to_vec();
    full.extend(parts.join(&BACKSLASH));
    if full.is_empty() {
        full.push(BACKSLASH);
    }
    full
}
#[bridge::export]
pub unsafe extern "system" fn PathCanonicalizeW(target: *mut u16, path: *const u16) -> i32 {
    if target.is_null() || path.is_null() {
        client::set_last_error(87);
        return 0;
    }
    let fits = put(&canonical(slice(path)), target);
    if !fits {
        client::set_last_error(206); // ERROR_FILENAME_EXCED_RANGE
    }
    fits.into()
}
#[bridge::export]
pub unsafe extern "system" fn PathCombineW(target: *mut u16, folder: *const u16, name: *const u16) -> *mut u16 {
    if target.is_null() {
        return target;
    }
    let (start, more) = (text_of(folder), text_of(name));
    let full = match more {
        _ if folder.is_null() && name.is_null() => {
            target.write(0);
            return core::ptr::null_mut();
        }
        [BACKSLASH, BACKSLASH, ..] | [_, COLON, ..] => more.to_vec(),
        // Vom Anfang des Laufwerks aus
        [BACKSLASH, rest @ ..] => {
            let mut full = start[..root(start)].to_vec();
            if full.last() != Some(&BACKSLASH) {
                full.push(BACKSLASH);
            }
            full.extend_from_slice(rest);
            full
        }
        _ => {
            let mut full = start.to_vec();
            if !more.is_empty() && !matches!(full.last(), None | Some(&BACKSLASH)) {
                full.push(BACKSLASH);
            }
            full.extend_from_slice(more);
            full
        }
    };
    if put(&canonical(&full), target) { target } else { core::ptr::null_mut() }
}
#[bridge::export]
pub unsafe extern "system" fn PathAppendW(path: *mut u16, more: *const u16) -> i32 {
    if path.is_null() || more.is_null() {
        return 0;
    }
    let skipped = if is_unc(slice(more)) { 0 } else { slice(more).iter().take_while(|&&c| c == BACKSLASH).count() };
    i32::from(!PathCombineW(path, path, more.add(skipped)).is_null())
}

/// Kürzt einen Pfad in der Mitte: `C:\Ein langer\...\Name.txt`. `size` zählt die 0 am Ende mit.
#[bridge::export]
pub unsafe extern "system" fn PathCompactPathExW(target: *mut u16, path: *const u16, size: u32, _flags: u32) -> i32 {
    if target.is_null() || path.is_null() || size == 0 {
        return 0;
    }
    let (path, space) = (slice(path), size as usize - 1);
    let dots = [DOT; 3];
    let short = if path.len() <= space {
        path.to_vec()
    } else {
        let name = file_name(path);
        let end = &path[name.saturating_sub(1)..]; // mit dem Trennzeichen davor
        if name > 0 && end.len() + 3 <= space {
            [&path[..space - 3 - end.len()], &dots, end].concat()
        } else {
            // Selbst der Name ist zu lang.
            let start: &[u16] = if name > 0 && space > 7 { &[DOT, DOT, DOT, BACKSLASH] } else { &[] };
            let kept = space.saturating_sub(3 + start.len());
            let mut short = [start, &path[name..][..kept.min(path.len() - name)], &dots].concat();
            short.truncate(space);
            short
        }
    };
    core::ptr::copy(short.as_ptr(), target, short.len());
    target.add(short.len()).write(0);
    1
}

fn lower(c: u16) -> u16 {
    char::from_u32(c.into()).and_then(|c| c.to_lowercase().next()).and_then(|c| u16::try_from(u32::from(c)).ok()).unwrap_or(c)
}
/// `*` steht für beliebig viele Zeichen, `?` für eines. Braucht auch bei vielen Sternen nur wenig Zeit.
fn matches(name: &[u16], pattern: &[u16]) -> bool {
    let (mut n, mut p, mut star) = (0, 0, None);
    while n < name.len() {
        match pattern.get(p) {
            Some(&c) if c == b'*'.into() => {
                star = Some((p, n));
                p += 1;
            }
            Some(&c) if c == b'?'.into() || lower(c) == lower(name[n]) => (n, p) = (n + 1, p + 1),
            // Der letzte Stern nimmt ein Zeichen mehr.
            _ => match &mut star {
                Some((at, taken)) => {
                    *taken += 1;
                    (p, n) = (*at + 1, *taken);
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|&c| c == b'*'.into())
}
/// Mehrere Muster trennt ein Strichpunkt.
#[bridge::export]
pub unsafe extern "system" fn PathMatchSpecW(name: *const u16, patterns: *const u16) -> i32 {
    let name = text_of(name);
    let mut patterns = text_of(patterns).split(|&c| c == b';'.into());
    i32::from(patterns.any(|pattern| {
        let blanks = pattern.iter().take_while(|&&c| c == b' '.into()).count();
        pattern[blanks..] == [b'*', b'.', b'*'].map(u16::from) || matches(name, &pattern[blanks..])
    }))
}

/// Befehl oder Programm zu einer Endung, einer Klasse oder einer Art von Adresse. Andere Angaben kennen wir nicht.
#[bridge::export]
pub unsafe extern "system" fn AssocQueryStringW(_flags: u32, kind: u32, name: *const u16, verb: *const u16,
    target: *mut u16, size: *mut u32) -> u32 {
    const NOTHING: u32 = 0x8007_0483; // ERROR_NO_ASSOCIATION
    if name.is_null() || size.is_null() {
        return 0x8007_0057;
    }
    let (name, verb) = (text_of(name), if verb.is_null() { &[] } else { text_of(verb) });
    let found = if name.contains(&b'.'.into()) && name.first() == Some(&b'.'.into()) {
        assoc::command(assoc::Target::File(name), verb)
    } else {
        assoc::command(assoc::Target::Scheme(name), verb).or_else(|| assoc::command(assoc::Target::Class(name), verb))
    };
    let Some(command) = found else { return NOTHING };
    let answer = match kind {
        1 => &command[..],
        2 => assoc::program(&command),
        _ => return NOTHING,
    };
    let room = size.read() as usize;
    size.write(answer.len() as u32 + 1);
    if target.is_null() {
        return 1; // S_FALSE: nur die Größe
    }
    if room <= answer.len() {
        return 0x8000_4003; // E_POINTER, so steht es in der Doku
    }
    core::ptr::copy_nonoverlapping(answer.as_ptr(), target, answer.len());
    target.add(answer.len()).write(0);
    0
}

/// Farbton, Helligkeit und Sättigung gehen von 0 bis hier.
const FULL: i32 = 240;
/// Farbton von Grau
const NO_HUE: i32 = FULL * 2 / 3;

fn to_hls(color: u32) -> [i32; 3] {
    let [red, green, blue, _] = color.to_le_bytes().map(i32::from);
    let (high, low) = (red.max(green).max(blue), red.min(green).min(blue));
    let (sum, range) = (high + low, high - low);
    let light = (sum * FULL + 255) / 510;
    if range == 0 {
        return [NO_HUE, light, 0];
    }
    let whole = if light <= FULL / 2 { sum } else { 510 - sum };
    let far = |part: i32| ((high - part) * (FULL / 6) + range / 2) / range;
    let hue = if red == high {
        far(blue) - far(green)
    } else if green == high {
        FULL / 3 + far(red) - far(blue)
    } else {
        FULL * 2 / 3 + far(green) - far(red)
    };
    [hue.rem_euclid(FULL), light, (range * FULL + whole / 2) / whole]
}
fn to_rgb([hue, light, strength]: [i32; 3]) -> u32 {
    let grey = light * 255 / FULL;
    if strength == 0 {
        return u32::from_le_bytes([grey as u8, grey as u8, grey as u8, 0]);
    }
    let high = match light <= FULL / 2 {
        true => (light * (FULL + strength) + FULL / 2) / FULL,
        false => light + strength - (light * strength + FULL / 2) / FULL,
    };
    let low = 2 * light - high;
    let part = |hue: i32| {
        let hue = hue.rem_euclid(FULL);
        let value = match hue {
            0..40 => low + ((high - low) * hue + 20) / 40,
            40..120 => high,
            120..160 => low + ((high - low) * (160 - hue) + 20) / 40,
            _ => low,
        };
        ((value * 255 + FULL / 2) / FULL).clamp(0, 255) as u8
    };
    u32::from_le_bytes([part(hue + FULL / 3), part(hue), part(hue - FULL / 3), 0])
}
#[bridge::export]
pub unsafe extern "system" fn ColorRGBToHLS(color: u32, hue: *mut u16, light: *mut u16, strength: *mut u16) {
    for (target, value) in [hue, light, strength].into_iter().zip(to_hls(color)) {
        if !target.is_null() {
            target.write(value as u16);
        }
    }
}
#[bridge::export]
pub extern "system" fn ColorHLSToRGB(hue: u16, light: u16, strength: u16) -> u32 {
    to_rgb([hue.into(), i32::from(light).min(FULL), i32::from(strength).min(FULL)])
}
/// `change` in Tausendsteln, mit `scale` vom verbleibenden Abstand zu Weiß oder Schwarz.
#[bridge::export]
pub extern "system" fn ColorAdjustLuma(color: u32, change: i32, scale: i32) -> u32 {
    if change == 0 {
        return color;
    }
    let [hue, light, strength] = to_hls(color);
    let change = change.clamp(-1000, 1000);
    let light = match scale != 0 {
        true if change > 0 => light + (FULL - light) * change / 1000,
        true => light * (1000 + change) / 1000,
        false => light + change * FULL / 1000,
    };
    to_rgb([hue, light.clamp(0, FULL), strength])
}
#[bridge::export]
pub unsafe extern "system" fn PathFileExistsW(path: *const u16) -> i32 {
    (!path.is_null() && client::kernel32::GetFileAttributesW(path) != u32::MAX).into()
}
#[bridge::export]
pub unsafe extern "system" fn PathFileExistsA(path: *const u8) -> i32 {
    if path.is_null() {
        return 0;
    }
    let path: Vec<u16> = base::text::from_ansi(base::text::slice(path)).collect::<alloc::string::String>().encode_utf16().chain([0]).collect();
    PathFileExistsW(path.as_ptr())
}
#[bridge::export]
pub unsafe extern "system" fn PathIsDirectoryW(path: *const u16) -> i32 {
    const DIRECTORY: u32 = 0x10;
    let traits = if path.is_null() { u32::MAX } else { client::kernel32::GetFileAttributesW(path) };
    if traits == u32::MAX { 0 } else { (traits & DIRECTORY) as i32 }
}
/// Kopie, die der Aufrufer mit `CoTaskMemFree` freigibt
#[bridge::export]
pub unsafe extern "system" fn SHStrDupW(text: *const u16, copy: *mut *mut u16) -> u32 {
    copy.write(core::ptr::null_mut());
    if text.is_null() {
        return 0x8007_0057;
    }
    let units = core::slice::from_raw_parts(text, slice(text).len() + 1);
    let block = client::ntdll::RtlAllocateHeap(client::heap(), 0, 2 * units.len()).cast::<u16>();
    if block.is_null() {
        return 0x8007_000e;
    }
    core::ptr::copy_nonoverlapping(units.as_ptr(), block, units.len());
    copy.write(block);
    0
}
/// Welche Art Windows läuft, nur als Nummer 437 zu haben. Es gilt dasselbe wie auf einem Windows Pro: aus der Reihe NT, neuer als XP,
/// kein Server. 30 heißt, dass ein 32-Bit-Programm auf 64 Bit läuft. Ab 37 sind die Nummern nicht beschrieben, die Antworten sind gemessen.
#[bridge::export]
pub extern "system" fn IsOS(kind: u32) -> i32 {
    (matches!(kind, 1 | 3 | 4 | 7 | 18 | 20 | 25 | 26 | 37 | 40 | 41 | 43) || cfg!(target_arch = "x86") && kind == 30).into()
}
