// SPDX-License-Identifier: GPL-2.0-or-later
//! Grundlage der COM-Objekte eines Felds: das Objekt aus EM_GETOLEINTERFACE und die Verbindung zum Feld.
//!
//! Programme behalten Objekte oft länger als das Fenster. Deshalb merken sie sich nie das Feld selbst, nur seine Nummer.
use crate::{control, ole, tom};
use alloc::boxed::Box;
use com::*;
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

/// Das Feld gibt es nicht mehr (CO_E_RELEASED).
pub const GONE: u32 = 0x8004_01ff;
/// Nur lesen (E_ACCESSDENIED)
pub const DENIED: u32 = 0x8007_0005;
pub const DISPATCH: Guid = guid(0x2_0400, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
pub const RICH_OLE: Guid = guid(0x2_0d00, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
/// ITextDocument und seine Geschwister, sie unterscheiden sich nur in der letzten Ziffer: 0 Dokument, 1 Auswahl, 2 Bereich,
/// 3 Schrift, 4 Absatz, 5 Texte
pub const fn text_model(number: u32) -> Guid {
    guid(0x8cc4_97c0 + number, 0xa1df, 0x11ce, [0x80, 0x98, 0, 0xaa, 0, 0x47, 0xbe, 0x5d])
}

/// Ein Feld, wie Objekte es sich merken. Fenster bekommen Nummern noch einmal, `serial` nicht.
#[derive(Clone, Copy, PartialEq)]
pub struct Link {
    pub handle: u64,
    pub serial: u32,
}
/// `AddRef` und `Release` für ein Objekt mit dem Feld `count`, das aus einer `Box` stammt
macro_rules! counted {
    ($kind:ty, $hold:ident, $release:ident) => {
        unsafe extern "system" fn $hold(this: *mut $kind) -> u32 {
            (*this).count.fetch_add(1, core::sync::atomic::Ordering::SeqCst) + 1
        }
        unsafe extern "system" fn $release(this: *mut $kind) -> u32 {
            let left = com::drop_count(&(*this).count);
            if left == 0 {
                drop(alloc::boxed::Box::from_raw(this));
            }
            left
        }
    };
}
pub(crate) use counted;

/// `IRichEditOle` und `ITextDocument` eines Felds, dasselbe Objekt mit zwei Tabellen
#[repr(C)]
pub struct Field {
    ole: &'static Table<19>,
    document: &'static Table<26>,
    count: AtomicU32,
    pub link: Link,
}
pub fn field(link: Link) -> *mut Field {
    Box::into_raw(Box::new(Field { ole: &ole::TABLE, document: &tom::DOCUMENT, count: AtomicU32::new(1), link }))
}
/// Vom Zeiger auf `ITextDocument` zum ganzen Objekt
pub unsafe fn whole(document: u64) -> *mut Field {
    (document - size_of::<nt::Word>() as u64) as *mut Field
}
#[bridge::callback]
pub unsafe extern "system" fn field_query(this: *mut Field, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    let kind = *kind;
    let place = if [UNKNOWN, RICH_OLE].contains(&kind) { this as u64 } else if [DISPATCH, text_model(0)].contains(&kind) { this as u64 + crate::STEP } else { 0 };
    result.write(place);
    if place == 0 {
        return NO_INTERFACE;
    }
    hold(this);
    OK
}
pub unsafe extern "system" fn hold(this: *mut Field) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
pub unsafe extern "system" fn release(this: *mut Field) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
/// EM_GETOLEINTERFACE: immer dasselbe Objekt, solange es das Feld gibt
pub unsafe fn give_field(handle: u64, target: *mut nt::Word) -> bool {
    let Some(field) = control::with(handle, |control| {
        if control.field == 0 {
            control.field = field(Link { handle, serial: control.serial }) as u64;
        }
        hold(control.field as *mut Field);
        control.field
    }) else { return false };
    target.write(field as nt::Word);
    true
}
/// Für die Methoden 3 bis 6 (`IDispatch`): Namen von Methoden gibt es nicht, nur die Tabelle.
#[bridge::callback]
pub unsafe extern "system" fn no_types(_this: u64, count: *mut u32) -> u32 {
    if count.is_null() {
        return NULL_POINTER;
    }
    count.write(0);
    OK
}
