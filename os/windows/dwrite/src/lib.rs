// SPDX-License-Identifier: GPL-2.0-or-later
//! DirectWrite für Programme, die Text selbst setzen: Schriften finden, ausmessen, als geglättete Bilder liefern
//! und ganze Absätze setzen. Tabellen und Werte nach der öffentlichen Doku und der `dwrite.h` aus dem SDK, gelesen werden die Schriften in `truetype`.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod analysis;
mod face;
mod factory;
mod fallback;
mod file;
mod fonts;
mod format;
mod gdi;
mod layout;
mod picture;
mod set;
mod sets;
mod shape;

use com::{Guid, INVALID, NULL_POINTER};
use com::object::Ref;

/// 0 = eine Fabrik für alle im Programm, 1 = eine eigene
#[no_mangle]
pub unsafe extern "system" fn DWriteCreateFactory(kind: u32, interface: *const Guid, result: *mut *mut ()) -> u32 {
    static SHARED: client::Mutex<Option<Ref<factory::Factory>>> = client::Mutex::new(None);
    if result.is_null() || interface.is_null() {
        return NULL_POINTER;
    }
    result.write(core::ptr::null_mut());
    let factory = match kind {
        0 => SHARED.lock().get_or_insert_with(|| Ref::new(factory::Factory::default())).clone(),
        1 => Ref::new(factory::Factory::default()),
        _ => return INVALID,
    };
    factory.query(interface, result)
}
