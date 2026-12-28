// SPDX-License-Identifier: GPL-2.0-or-later
//! In welchen Ordnern gesucht wird, als Text mit Strichpunkten. Freigeben muss ihn `RtlReleasePath`.
use crate::{loader::*, *};
use alloc::vec::Vec;
use core::ptr::{addr_of_mut, null_mut};

const DOT: u16 = b'.' as u16;
const SEMICOLON: u16 = b';' as u16;

/// Wert einer Umgebungsvariable
unsafe fn variable(name: &str) -> Option<Vec<u16>> {
    let mut at = base::parameters::<*const u16>(PARAMETERS_ENVIRONMENT).read();
    while !at.is_null() && at.read() != 0 {
        let entry = base::text::slice(at);
        let (head, rest) = entry.split_at(name.len().min(entry.len()));
        if is_same(head, name) && rest.first() == Some(&b'='.into()) {
            return Some(rest[1..].to_vec());
        }
        at = at.add(entry.len() + 1);
    }
    None
}
fn is_same(text: &[u16], name: &str) -> bool {
    text.len() == name.len() && text.iter().zip(name.bytes()).all(|(&c, wanted)| u8::try_from(c).is_ok_and(|c| c.eq_ignore_ascii_case(&wanted)))
}
/// Ordner einer Datei, ohne Schrägstrich am Ende. Nichts, wenn keiner dabei steht
fn folder(path: &[u16]) -> Option<&[u16]> {
    path.iter().rposition(|&c| c == b'\\'.into()).map(|end| &path[..end])
}
/// Wo der Arbeitsordner in der Reihe steht
#[derive(PartialEq)]
enum Current {
    First,
    Last,
    Never,
}
unsafe fn usual(own: &[u16], extra: &[u16], current: Current) -> Vec<u16> {
    let mut list = Vec::new();
    let mut add = |place: &[u16]| {
        if !place.is_empty() {
            list.extend_from_slice(place);
            list.push(SEMICOLON);
        }
    };
    add(own);
    add(extra);
    if current == Current::First {
        add(&[DOT]);
    }
    for place in [r"C:\Windows\System32", r"C:\Windows\System", r"C:\Windows"] {
        add(&place.encode_utf16().collect::<Vec<_>>());
    }
    if current == Current::Last {
        add(&[DOT]);
    }
    add(&variable("PATH").unwrap_or_default());
    list.pop();
    list
}
unsafe fn give(mut list: Vec<u16>, path: *mut *mut u16) -> Status {
    list.push(0);
    let place = heap::RtlAllocateHeap(addr_of_mut!(heap::MAIN), 0, 2 * list.len()).cast::<u16>();
    if place.is_null() {
        return Status::NO_MEMORY;
    }
    core::ptr::copy_nonoverlapping(list.as_ptr(), place, list.len());
    path.write(place);
    Status::SUCCESS
}
/// So sucht `SearchPath`.
#[bridge::export]
pub unsafe extern "system" fn RtlGetSearchPath(path: *mut *mut u16) -> Status {
    give(usual(folder(program_path()).unwrap_or(&[]), &[], Current::Last), path)
}
/// So sucht `CreateProcess`. Mit der Variable steht der Arbeitsordner nicht dabei, außer der Name nennt selbst einen Ordner.
#[bridge::export]
pub unsafe extern "system" fn RtlGetExePath(name: *const u16, path: *mut *mut u16) -> Status {
    let has_folder = base::text::slice(name).contains(&b'\\'.into());
    let current = if has_folder || variable("NoDefaultCurrentDirectoryInExePath").is_none() { Current::First } else { Current::Never };
    give(usual(folder(program_path()).unwrap_or(&[]), &[], current), path)
}
/// So sucht `LoadLibraryEx` mit diesen Angaben.
#[bridge::export]
pub unsafe extern "system" fn LdrGetDllPath(module: *const u16, flags: u32, path: *mut *mut u16, unknown: *mut *mut u16) -> Status {
    unknown.write(null_mut());
    let module = if module.is_null() { &[] } else { base::text::slice(module) };
    let mut places = flags & (BESIDE | PROGRAM | ADDED | ONLY_SYSTEM | USUAL);
    if places == 0 {
        // Mit 8 ist der Ordner der Bibliothek der erste, sofern ein Ordner dabei steht.
        let own = if flags & ALTERED != 0 { folder(module) } else { None };
        let extra = extra_folder();
        let current = if extra.is_empty() { Current::Last } else { Current::Never };
        return give(usual(own.or(folder(program_path())).unwrap_or(&[]), &extra, current), path);
    }
    let plain = module.strip_prefix(&[b'\\'.into(), b'\\'.into(), b'?'.into(), b'\\'.into()]).unwrap_or(module);
    if flags & ALTERED != 0 || places & BESIDE != 0 && plain.get(1) != Some(&b':'.into()) {
        return Status::INVALID_PARAMETER;
    }
    if places & USUAL != 0 {
        places |= PROGRAM | ADDED | ONLY_SYSTEM;
    }
    let mut list = Vec::new();
    if places & BESIDE != 0 {
        list.push(folder(module).unwrap_or(&[]).to_vec());
    }
    if places & PROGRAM != 0 {
        list.push(folder(program_path()).unwrap_or(&[]).to_vec());
    }
    if places & ADDED != 0 {
        list.extend(added_folders());
    }
    if places & ONLY_SYSTEM != 0 {
        list.push(r"C:\Windows\System32".encode_utf16().collect());
    }
    give(list.join(&SEMICOLON), path)
}
/// Zahl zu einem Text, wie sie auch in den Listen der Module gilt. Andere Verfahren als dieses kennt auch Windows nicht.
#[bridge::export]
pub unsafe extern "system" fn RtlHashUnicodeString(text: *const nt::NativeText, any_case: u8, kind: u32, hash: *mut u32) -> Status {
    if text.is_null() || hash.is_null() || kind > 1 {
        return Status::INVALID_PARAMETER;
    }
    let units = core::slice::from_raw_parts((*text).start, usize::from((*text).length) / 2);
    hash.write(records::hash(units, any_case != 0));
    Status::SUCCESS
}
