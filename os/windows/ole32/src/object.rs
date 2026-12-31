// SPDX-License-Identifier: GPL-2.0-or-later
//! Was alle Objekte der Windows Runtime gemeinsam haben: mehrere Schnittstellen an einem Objekt, Zählen und die drei Auskünfte
//! von `IInspectable`. Jedes darf in jedem Thread benutzt werden.
use crate::{passing::CoCreateFreeThreadedMarshaler, runtime::{build, Header}, *};
use alloc::{boxed::Box, vec::Vec};
use client::Mutex;
use com::{drop_count, query, release, Table, NO_INTERFACE, NO_MEMORY, NULL_POINTER, OK, UNKNOWN};
use core::{ptr::null, sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst}};

const INSPECTABLE: Guid = guid(0xaf86_e2e0, 0xb12d, 0x4c6a, [0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90]);
const AGILE: Guid = guid(0x94ea_2b94, 0xe9cc, 0x49e0, [0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90]);
const MARSHAL: Guid = guid(3, 0, 0, SYSTEM);
const WEAK: Guid = guid(0x37, 0, 0, SYSTEM);
/// `IWeakReferenceSource`: Von solchen Objekten gibt es Verweise, die sie nicht am Leben halten.
pub const WEAK_SOURCE: Guid = guid(0x38, 0, 0, SYSTEM);
const NO_NAME: u32 = 0x8000_000e; // E_ILLEGAL_METHOD_CALL

/// Eine Schnittstelle des Objekts. Das Programm bekommt einen Zeiger hierauf und sieht nur die Tabelle.
#[repr(C)]
pub struct Face {
    table: *const (),
    /// Die wievielte sie ist, damit man von ihr zum Objekt zurückfindet
    at: usize,
}
pub const FACES: usize = 8;
/// Beschreibung einer Art von Objekten
pub struct Class {
    /// Leer, wenn es keinen verrät
    pub name: &'static str,
    /// Schnittstellen und an welcher Stelle sie stehen
    pub kinds: &'static [(Guid, usize)],
    /// Kennt es `IInspectable` und sagt selbst, dass es überall benutzt werden darf? Fehlerobjekte tun beides nicht.
    pub modern: bool,
    /// Gibt das ganze Objekt frei.
    pub free: unsafe fn(*mut Head),
}
/// Damit beginnt jedes Objekt.
#[repr(C)]
pub struct Head {
    faces: [Face; FACES],
    count: AtomicU32,
    class: &'static Class,
    /// Helfer für den Weg in einen anderen Thread, erst wenn jemand danach fragt
    helper: AtomicU64,
    /// Der schwache Verweis, auch erst auf Wunsch
    weak: AtomicU64,
}
unsafe impl Sync for Head {}
impl Head {
    /// `tables`: je Schnittstelle ihre Tabelle, 0 für keine. Es dürfen auch weniger als `FACES` sein.
    pub const fn new<const N: usize>(class: &'static Class, tables: [*const (); N]) -> Self {
        let mut faces = [const { Face { table: null(), at: 0 } }; FACES];
        let mut at = 0;
        while at < N {
            faces[at] = Face { table: tables[at], at };
            at += 1;
        }
        Head { faces, count: AtomicU32::new(1), class, helper: AtomicU64::new(0), weak: AtomicU64::new(0) }
    }
    pub fn is(&self, class: &'static Class) -> bool {
        core::ptr::eq(self.class, class)
    }
    pub fn face(&self, at: usize) -> u64 {
        &raw const self.faces[at] as u64
    }
    /// Einmal mehr verliehen, mit der ersten Schnittstelle
    pub fn lend(&self) -> u64 {
        self.count.fetch_add(1, SeqCst);
        self.face(0)
    }
}
/// Vom Zeiger des Programms zum Objekt
///
/// # Safety
/// `this` muss eine Schnittstelle eines Objekts sein, das mit `Head` beginnt.
pub unsafe fn owner<T>(this: *const Face) -> *mut T {
    this.sub((*this).at).cast_mut().cast()
}
/// Für Objekte, die es immer gibt
pub unsafe fn keep(_: *mut Head) {}

#[bridge::callback]
pub unsafe extern "system" fn find(this: *const Face, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let head: *mut Head = owner(this);
    let at = match *kind {
        UNKNOWN => Some(0),
        AGILE | INSPECTABLE if (*head).class.modern => Some(0),
        MARSHAL => return helper(head, result),
        _ => (*head).class.kinds.iter().find(|entry| entry.0 == *kind).map(|entry| entry.1),
    };
    let Some(at) = at else { return NO_INTERFACE };
    (*head).count.fetch_add(1, SeqCst);
    result.write((*head).face(at));
    OK
}
unsafe fn helper(head: *mut Head, result: *mut u64) -> u32 {
    if (*head).helper.load(SeqCst) == 0 {
        let mut made = 0;
        let answer = CoCreateFreeThreadedMarshaler((*head).face(0), &mut made);
        if answer != OK {
            return answer;
        }
        // Ein anderer Thread war vielleicht schneller.
        if (*head).helper.compare_exchange(0, made, SeqCst, SeqCst).is_err() {
            release(made);
        }
    }
    query((*head).helper.load(SeqCst), &MARSHAL, result)
}
pub unsafe extern "system" fn hold(this: *const Face) -> u32 {
    (*owner::<Head>(this)).count.fetch_add(1, SeqCst) + 1
}
pub unsafe extern "system" fn leave(this: *const Face) -> u32 {
    let head: *mut Head = owner(this);
    let left = drop_count(&(*head).count);
    if left == 0 {
        // Wer gerade nachsieht, ob es noch lebt, ist danach damit fertig, und der Nächste findet es nicht mehr.
        let weak = (*head).weak.load(SeqCst);
        if weak != 0 {
            *(*(weak as *const Weak)).object.lock() = 0;
            release(weak);
        }
        release((*head).helper.load(SeqCst));
        ((*head).class.free)(head);
    }
    left
}
/// Kennungen aller Schnittstellen. Die Liste gibt der Aufrufer frei.
pub unsafe extern "system" fn kinds(this: *const Face, count: *mut u32, list: *mut *mut Guid) -> u32 {
    if count.is_null() || list.is_null() {
        return NULL_POINTER;
    }
    let all: Vec<Guid> = (*owner::<Head>(this)).class.kinds.iter().map(|entry| entry.0).collect();
    let place = CoTaskMemAlloc(size_of::<Guid>() * all.len().max(1)).cast::<Guid>();
    count.write(0);
    list.write(place);
    if place.is_null() {
        return NO_MEMORY;
    }
    place.copy_from_nonoverlapping(all.as_ptr(), all.len());
    count.write(all.len() as u32);
    OK
}
pub unsafe extern "system" fn name(this: *const Face, result: *mut *mut Header) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let name: Vec<u16> = (*owner::<Head>(this)).class.name.encode_utf16().collect();
    let answer = build(&[&name], result);
    if name.is_empty() { NO_NAME } else { answer }
}
/// Wie sehr Windows dem Objekt traut: 0 heißt, es kann nicht mehr als das Programm selbst.
pub unsafe extern "system" fn trust(_this: *const Face, result: *mut u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    OK
}

/// Ein schwacher Verweis
#[repr(C)]
struct Weak {
    head: Head,
    /// 0, sobald es das Objekt nicht mehr gibt
    object: Mutex<u64>,
}
static WEAK_TABLE: Table<4> = Table([find as *const (), hold as *const (), leave as *const (), resolve as *const ()]);
static WEAK_CLASS: Class = Class { name: "", kinds: &[(WEAK, 0)], modern: true, free: free_weak };
unsafe fn free_weak(head: *mut Head) {
    drop(Box::from_raw(head.cast::<Weak>()));
}
/// Tabelle für `WEAK_SOURCE`
pub static SOURCE_TABLE: Table<4> = Table([find as *const (), hold as *const (), leave as *const (), refer as *const ()]);
#[bridge::callback]
unsafe extern "system" fn refer(this: *const Face, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let head: *mut Head = owner(this);
    if (*head).weak.load(SeqCst) == 0 {
        let made = Box::into_raw(Box::new(Weak { head: Head::new(&WEAK_CLASS, [(&raw const WEAK_TABLE).cast(), null(), null()]), object: Mutex::new(head as u64) }));
        // Ein anderer Thread war vielleicht schneller.
        if (*head).weak.compare_exchange(0, made as u64, SeqCst, SeqCst).is_err() {
            drop(Box::from_raw(made));
        }
    }
    let weak = (*head).weak.load(SeqCst);
    com::hold(weak);
    result.write(weak);
    OK
}
/// Lebt das Objekt noch, gibt es eine richtige Bindung daran. Sonst 0, das ist kein Fehler.
#[bridge::callback]
unsafe extern "system" fn resolve(this: *const Face, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let face = {
        let object = (*owner::<Weak>(this)).object.lock();
        let Some(head) = (*object as *const Head).as_ref() else { return OK };
        // Bei 0 gibt es ein anderer Thread schon frei und wartet nur noch auf die Sperre.
        if head.count.try_update(SeqCst, SeqCst, |count| (count != 0).then(|| count + 1)).is_err() {
            return OK;
        }
        head.face(0)
    };
    let answer = query(face, kind, result);
    release(face);
    answer
}

/// Eine Tabelle: die ersten sechs Methoden, die jedes Objekt der Windows Runtime hat, dann die eigenen
macro_rules! inspectable {
    ($($method:expr),*) => {
        com::Table([$crate::object::find as *const (), $crate::object::hold as *const (), $crate::object::leave as *const (),
            $crate::object::kinds as *const (), $crate::object::name as *const (), $crate::object::trust as *const (), $($method as *const ()),*])
    };
}
pub(crate) use inspectable;
