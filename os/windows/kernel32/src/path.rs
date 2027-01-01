// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus einem Pfad, wie Programme ihn schreiben, wird ein vollständiger. `ntdll` nimmt diese Datei auch.
use alloc::vec::Vec;
use nt::offset::PARAMETERS_DIRECTORY;

pub const BACKSLASH: u16 = b'\\' as u16;

pub fn same(a: &[u16], b: &str) -> bool {
    a.len() == b.len() && a.iter().zip(b.bytes()).all(|(&x, y)| {
        u8::try_from(x).is_ok_and(|x| x.eq_ignore_ascii_case(&y))
    })
}
pub fn current_directory() -> &'static [u16] {
    unsafe {
        let text = base::parameters::<nt::NativeText>(PARAMETERS_DIRECTORY);
        let path = core::slice::from_raw_parts((*text).start, usize::from((*text).length) / 2);
        // Cygwin writes it with a backslash at the end, as Windows does.
        if path.len() > 3 { path.strip_suffix(&[BACKSLASH]).unwrap_or(path) } else { path }
    }
}

pub fn is_share(full: &[u16]) -> bool {
    matches!(full, [BACKSLASH, BACKSLASH, first, ..] if ![b'?', b'.'].map(u16::from).contains(first))
}
/// So lang ist der Anfang, über den `..` nicht hinausführt: `C:\` oder `\\server\freigabe`.
pub fn root_length(full: &[u16]) -> usize {
    if !is_share(full) {
        return 3;
    }
    let mut ends = full.iter().enumerate().skip(2).filter(|(_, &unit)| unit == BACKSLASH).map(|(at, _)| at);
    ends.nth(1).unwrap_or(full.len())
}
/// Macht aus jeder erlaubten Schreibweise einen vollständigen Pfad mit Laufwerk oder Freigabe.
pub fn full_path(name: &[u16]) -> Option<Vec<u16>> {
    if name.is_empty() {
        return None;
    }
    if name.starts_with(&[BACKSLASH, BACKSLASH, u16::from(b'?'), BACKSLASH]) {
        return Some(name[4..].into()); // ausdrücklich ohne Anpassung
    }
    let name: Vec<u16> = name.iter().map(|&c| if c == u16::from(b'/') { BACKSLASH } else { c }).collect();
    let colon = u16::from(b':');
    let mut full = Vec::new();
    let rest = match name[..] {
        [drive, c, ref rest @ ..] if c == colon => {
            full.extend([drive, colon, BACKSLASH]);
            // "C:datei" geht vom aktuellen Ordner aus, auf einem anderen Laufwerk von dem, der dort zuletzt galt.
            if rest.first() != Some(&BACKSLASH) {
                if same(&[drive], core::str::from_utf8(&[current_directory()[0] as u8]).unwrap_or("")) {
                    full = current_directory().into();
                } else if let Some(folder) = crate::drive_folder(drive).filter(|folder| folder.len() >= 3 && folder[1..3] == [colon, BACKSLASH]) {
                    full = folder;
                }
            }
            rest
        }
        _ if is_share(&name) => {
            let end = root_length(&name);
            full.extend_from_slice(&name[..end]);
            // `\\server\` nennt noch keine Freigabe.
            while full.len() > 2 && full.last() == Some(&BACKSLASH) {
                full.pop();
            }
            &name[end..]
        }
        [BACKSLASH, BACKSLASH, ..] => return None, // Geräte
        [BACKSLASH, ref rest @ ..] => {
            let folder = current_directory();
            full.extend_from_slice(&folder[..root_length(folder)]);
            rest
        }
        ref rest => {
            full.extend_from_slice(current_directory());
            rest
        }
    };
    let root = root_length(&full);
    while full.len() > root && full.last() == Some(&BACKSLASH) {
        full.pop();
    }
    let folder = rest.last() == Some(&BACKSLASH);
    for part in rest.split(|&c| c == BACKSLASH) {
        if part.is_empty() || same(part, ".") {
            continue;
        }
        if same(part, "..") {
            let end = full.iter().rposition(|&c| c == BACKSLASH).unwrap_or(2);
            full.truncate(end.max(root));
            continue;
        }
        if full.last() != Some(&BACKSLASH) {
            full.push(BACKSLASH);
        }
        // Punkte und Leerzeichen am Ende zählen bei Win32 nicht zum Namen.
        let end = part.iter().rposition(|&c| c != u16::from(b' ') && c != u16::from(b'.'));
        full.extend_from_slice(&part[..end.map_or(0, |end| end + 1)]);
    }
    if folder && full.last() != Some(&BACKSLASH) {
        full.push(BACKSLASH);
    }
    Some(full)
}
