// SPDX-License-Identifier: GPL-2.0-or-later
//! Ressourcen einer Programmdatei suchen und lesen
use crate::*;
use client::resource::{Data, Id, Resources};

const NOT_FOUND: u32 = 1814;

/// Name auf "A": eine Nummer oder ein Text
pub unsafe fn widen(name: *const u8) -> (Vec<u16>, *const u16) {
    if (name as u64) < 0x10000 {
        return (Vec::new(), name.cast());
    }
    let mut text = wide(name);
    text.push(0);
    let start = text.as_ptr();
    (text, start)
}
#[bridge::export]
pub unsafe extern "system" fn FindResourceExW(module: u64, kind: *const u16, name: *const u16, language: u16) -> *const Data {
    let found = Resources::of(module).ok_or(1812).and_then(|all| all.search(&Id::from(kind), &Id::from(name), language));
    found.map_or_else(|error| fail(error) as *const Data, |data| data)
}
#[bridge::export]
pub unsafe extern "system" fn FindResourceW(module: u64, name: *const u16, kind: *const u16) -> *const Data {
    FindResourceExW(module, kind, name, 0)
}
#[bridge::export]
pub unsafe extern "system" fn FindResourceExA(module: u64, kind: *const u8, name: *const u8, language: u16) -> *const Data {
    let (kind, name) = (widen(kind), widen(name));
    FindResourceExW(module, kind.1, name.1, language)
}
#[bridge::export]
pub unsafe extern "system" fn FindResourceA(module: u64, name: *const u8, kind: *const u8) -> *const Data {
    FindResourceExA(module, kind, name, 0)
}
/// Die Ressource liegt schon im Speicher, das "Handle" ist ihr Anfang.
#[bridge::export]
pub unsafe extern "system" fn LoadResource(module: u64, data: *const Data) -> *const u8 {
    match Resources::of(module).filter(|_| !data.is_null()) {
        Some(all) => all.bytes(&*data).as_ptr(),
        None => fail(NOT_FOUND) as *const u8,
    }
}
#[bridge::export]
pub extern "system" fn LockResource(data: *const u8) -> *const u8 {
    data
}
#[bridge::export]
pub extern "system" fn FreeResource(_data: *const u8) -> i32 {
    0
}
#[bridge::export]
pub unsafe extern "system" fn SizeofResource(_module: u64, data: *const Data) -> u32 {
    if data.is_null() { 0 } else { (*data).size }
}

/// Führt `work` mit dem Namen als Zeiger aus, bei Nummern ist er die Nummer selbst.
unsafe fn pass(name: Id, ansi: bool, work: impl FnOnce(u64) -> i32) -> bool {
    0 != match name {
        Id::Number(number) => work(number.into()),
        Id::Text(text) if ansi => {
            let mut text = narrow(text);
            text.push(0);
            work(text.as_ptr() as u64)
        }
        Id::Text(text) => {
            let mut text = text.to_vec();
            text.push(0);
            work(text.as_ptr() as u64)
        }
    }
}
unsafe fn each(module: u64, path: &[Id], ansi: bool, mut work: impl FnMut(u64) -> i32) -> i32 {
    let Some(all) = Resources::of(module) else { return fail(1812) };
    all.each(path, |name| unsafe { pass(name, ansi, &mut work) }).into()
}
type Types = unsafe extern "system" fn(nt::Word, nt::Word, nt::SignedWord) -> i32;
type Names = unsafe extern "system" fn(nt::Word, nt::Word, nt::Word, nt::SignedWord) -> i32;
pub type Languages = unsafe extern "system" fn(nt::Word, nt::Word, nt::Word, u16, nt::SignedWord) -> i32;
#[bridge::export]
pub unsafe extern "system" fn EnumResourceTypesW(module: u64, work: Types, parameter: i64) -> i32 {
    each(module, &[], false, |kind| work(module as nt::Word, kind as nt::Word, parameter as nt::SignedWord))
}
#[bridge::export]
pub unsafe extern "system" fn EnumResourceTypesA(module: u64, work: Types, parameter: i64) -> i32 {
    each(module, &[], true, |kind| work(module as nt::Word, kind as nt::Word, parameter as nt::SignedWord))
}
#[bridge::export]
pub unsafe extern "system" fn EnumResourceNamesW(module: u64, kind: *const u16, work: Names, parameter: i64) -> i32 {
    each(module, &[Id::from(kind)], false, |name| work(module as nt::Word, (kind as u64) as nt::Word, name as nt::Word, parameter as nt::SignedWord))
}
#[bridge::export]
pub unsafe extern "system" fn EnumResourceNamesA(module: u64, kind: *const u8, work: Names, parameter: i64) -> i32 {
    let wide = widen(kind);
    each(module, &[Id::from(wide.1)], true, |name| work(module as nt::Word, (kind as u64) as nt::Word, name as nt::Word, parameter as nt::SignedWord))
}
#[bridge::export]
pub unsafe extern "system" fn EnumResourceLanguagesW(module: u64, kind: *const u16, name: *const u16, work: Languages,
    parameter: i64) -> i32 {
    each_language(module, kind, name, [kind as u64, name as u64], work, parameter)
}
/// `own`: Art und Name so, wie das Programm sie genannt hat
pub unsafe fn each_language(module: u64, kind: *const u16, name: *const u16, own: [u64; 2], work: Languages, parameter: i64) -> i32 {
    each(module, &[Id::from(kind), Id::from(name)], false,
        |language| work(module as nt::Word, own[0] as nt::Word, own[1] as nt::Word, language as u16, parameter as nt::SignedWord))
}
