// SPDX-License-Identifier: GPL-2.0-or-later
//! Atome: eigene Texte mit Nummer für dieses Programm, und gemeinsame, die alle Programme des Benutzers sehen.
use crate::{atoms::{Table, LONGEST}, *};
use client::Mutex;

static OWN: Mutex<Table> = Mutex::new(Table::new(0x3fff, locale::upper));

/// Statt eines Textes darf auch gleich die Zahl dastehen.
fn plain(name: usize) -> Option<u16> {
    let number = u16::try_from(name).ok()?;
    if number >= 0xc000 {
        fail(ERROR_INVALID_PARAMETER);
        return Some(0);
    }
    Some(number)
}
fn answer(found: Result<u16, Status>) -> u16 {
    found.unwrap_or_else(|status| done(status) as u16)
}
/// Höchstens ein Zeichen mehr als erlaubt, damit zu lange auffallen
unsafe fn units(name: *const u16) -> Vec<u16> {
    (0..=LONGEST).map(|i| name.add(i).read()).take_while(|&unit| unit != 0).collect()
}
unsafe fn shared(new: bool, name: &[u16]) -> u16 {
    // Ein leerer Text liegt nirgends, der Kernel hielte seine Adresse für eine Zahl.
    let name = if name.is_empty() { &[0u16][..0] } else { name };
    let (mut atom, length) = (0, 2 * name.len() as u32);
    let status = if new { NtAddAtom(name.as_ptr(), length, &mut atom) } else { NtFindAtom(name.as_ptr(), length, &mut atom) };
    answer(if status == Status::SUCCESS { Ok(atom) } else { Err(status) })
}
macro_rules! named {
    ($($wide:ident $narrow:ident = $how:expr;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $wide(name: *const u16) -> u16 {
            if let Some(number) = plain(name as usize) {
                return number;
            }
            $how(&units(name))
        }
        #[bridge::export]
        pub unsafe extern "system" fn $narrow(name: *const u8) -> u16 {
            if let Some(number) = plain(name as usize) {
                return number;
            }
            $how(&wide(name))
        }
    )* };
}
named! {
    AddAtomW AddAtomA = |name: &[u16]| answer(OWN.lock().add(name));
    FindAtomW FindAtomA = |name: &[u16]| answer(OWN.lock().find(name));
    GlobalAddAtomW GlobalAddAtomA = |name: &[u16]| shared(true, name);
    GlobalFindAtomW GlobalFindAtomA = |name: &[u16]| shared(false, name);
}
#[bridge::export]
pub extern "system" fn InitAtomTable(_size: u32) -> i32 {
    1 // wächst von selbst
}
/// 0 heißt immer, dass alles gut ging oder es das Atom nicht gibt. Nur der Fehler sagt, was davon.
#[bridge::export]
pub extern "system" fn DeleteAtom(atom: u16) -> u16 {
    if let Err(status) = OWN.lock().remove(atom) {
        done(status);
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn GlobalDeleteAtom(atom: u16) -> u16 {
    if atom >= 0xc000 {
        done(NtDeleteAtom(atom));
    }
    0
}
/// Was nicht passt, wird abgeschnitten, eine 0 steht immer am Ende.
unsafe fn cut<T: Copy + Default>(text: &[T], buffer: *mut T, size: i32) -> u32 {
    match size as u32 {
        1 => fail(ERROR_INSUFFICIENT_BUFFER) as u32,
        size => {
            let count = text.len().min(size as usize - 1);
            core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, count);
            buffer.add(count).write(T::default());
            count as u32
        }
    }
}
const MORE_DATA: u32 = 234;
/// Ganz ohne Platz fragt niemand nach dem Atom.
fn has_room(size: i32) -> bool {
    size != 0 || fail(MORE_DATA) != 0
}
fn own_name(atom: u16, size: i32) -> Option<Vec<u16>> {
    if !has_room(size) {
        return None;
    }
    OWN.lock().get(atom).map_err(done).ok().map(|(_, _, name)| name)
}
unsafe fn shared_name(atom: u16, size: i32) -> Option<Vec<u16>> {
    if !has_room(size) {
        return None;
    }
    // Anzahl, Schalter, Länge in Bytes, Text
    let mut data = [0u16; 4 + LONGEST];
    if failed(NtQueryInformationAtom(atom, 0, data.as_mut_ptr().cast(), 2 * data.len() as u32, core::ptr::null_mut())) {
        return None;
    }
    Some(data[3..3 + usize::from(data[2]) / 2].to_vec())
}
#[bridge::export]
pub unsafe extern "system" fn GetAtomNameW(atom: u16, buffer: *mut u16, size: i32) -> u32 {
    own_name(atom, size).map_or(0, |name| cut(&name, buffer, size))
}
#[bridge::export]
pub unsafe extern "system" fn GetAtomNameA(atom: u16, buffer: *mut u8, size: i32) -> u32 {
    own_name(atom, size).map_or(0, |name| cut(&narrow(&name), buffer, size))
}
/// Passt der Name genau, fehlt die 0 am Ende. Passt er nicht, fehlt auch der Rest, und beides ist hier kein Fehler.
#[bridge::export]
pub unsafe extern "system" fn GlobalGetAtomNameW(atom: u16, buffer: *mut u16, size: i32) -> u32 {
    if size < 0 {
        return fail(ERROR_INSUFFICIENT_BUFFER) as u32;
    }
    let Some(name) = shared_name(atom, size) else { return 0 };
    let count = name.len().min(size as usize);
    core::ptr::copy_nonoverlapping(name.as_ptr(), buffer, count);
    if count < size as usize {
        buffer.add(count).write(0);
    }
    count as u32
}
/// Schreibt auch, was passt, liefert dann aber 0.
#[bridge::export]
pub unsafe extern "system" fn GlobalGetAtomNameA(atom: u16, buffer: *mut u8, size: i32) -> u32 {
    let Some(name) = shared_name(atom, size) else { return 0 };
    let (name, room) = (narrow(&name), size as u32 as usize - 1);
    let count = name.len().min(room);
    core::ptr::copy_nonoverlapping(name.as_ptr(), buffer, count);
    buffer.add(count).write(0);
    if count < name.len() { fail(MORE_DATA) as u32 } else { count as u32 }
}
