// SPDX-License-Identifier: GPL-2.0-or-later
//! `msxml3.dll` und `msxml6.dll`: XML-Dokumente über COM (`IXMLDOMDocument` und alles darunter). Bäume, Schreiben und Suchen kommen aus
//! `dom`, hier stehen nur die Schnittstellen. Beide Fassungen sind eine Bibliothek, ein Dokument merkt sich, welche es ist.
//!
//! Es fehlen und lehnen ab: XSLT, Schemas, Dokumenttypen, SAX, `XMLHTTP`, Ereignisse und Aufrufe über Namen (`IDispatch::Invoke`).
//! Geladen wird immer sofort, auch wenn `async` an ist.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;
use client as _;

mod document;
mod faces;
mod files;
mod lists;
mod node;
mod values;

use com::Guid;

/// `ole32` legt darüber die Klassen `DOMDocument` an. `version`: 3 oder 6
#[bridge::export]
pub unsafe extern "system" fn NyuXmlDocument(version: u32, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return com::NULL_POINTER;
    }
    let face = faces::WORLD.lock().document(version == 6) as usize;
    let mut found = 0;
    let answer = faces::find(face as *mut _, kind, &mut found);
    result.write(found as u64);
    faces::release(face as *mut _);
    answer
}
#[bridge::export]
pub unsafe extern "system" fn DllCanUnloadNow() -> u32 {
    com::NO
}
