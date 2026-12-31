// SPDX-License-Identifier: GPL-2.0-or-later
//! COM-Objekte mit mehreren Schnittstellen. `com::object` kennt je Objekt nur eine, hier hat der Verwalter eines Threads gleich acht.
use alloc::boxed::Box;
use com::{drop_count, Guid, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use core::{ops::Deref, ptr::null_mut, sync::atomic::{AtomicU32, Ordering::SeqCst}};

pub const FACES: usize = 8;
pub trait Many: Sized {
    /// Schnittstellen und an welcher Stelle sie stehen. `IUnknown` ist immer die erste.
    const KINDS: &'static [(Guid, usize)];
    fn tables() -> [*const *const (); FACES];
    /// Weitere, die erst das einzelne Objekt kennt
    fn also(&self, _kind: &Guid) -> bool {
        false
    }
}
/// Darauf zeigt das Programm. `T` ist, was dahinter steckt.
#[repr(C)]
pub struct Face<T> {
    table: *const *const (),
    at: usize,
    owner: core::marker::PhantomData<T>,
}
#[repr(C)]
struct Whole<T> {
    faces: [Face<T>; FACES],
    count: AtomicU32,
    inner: T,
}
pub type This<T> = *mut Face<T>;

unsafe fn whole<T>(this: This<T>) -> *mut Whole<T> {
    this.sub((*this).at).cast()
}
pub unsafe extern "system" fn query<T: Many>(this: This<T>, kind: *const Guid, result: *mut *mut ()) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    let whole = whole(this);
    let at = match T::KINDS.iter().find(|known| known.0 == *kind) {
        Some(known) => Some(known.1),
        None => (*kind == UNKNOWN || (*whole).inner.also(&*kind)).then_some(0),
    };
    result.write(at.map_or(null_mut(), |at| (&raw mut (*whole).faces[at]).cast()));
    if at.is_none() {
        return NO_INTERFACE;
    }
    hold(this);
    OK
}
pub unsafe extern "system" fn hold<T: Many>(this: This<T>) -> u32 {
    (*whole(this)).count.fetch_add(1, SeqCst) + 1
}
pub unsafe extern "system" fn release<T: Many>(this: This<T>) -> u32 {
    let left = drop_count(&(*whole(this)).count);
    if left == 0 {
        drop(Box::from_raw(whole(this)));
    }
    left
}
/// Tabelle einer Schnittstelle: die drei von `IUnknown`, dann ihre eigenen Methoden
#[macro_export]
macro_rules! table {
    ($name:ty, $count:literal, [$($method:expr),* $(,)?]) => {{
        static TABLE: com::Table<$count> = com::Table([$crate::faces::query::<$name> as *const (), $crate::faces::hold::<$name> as *const (),
            $crate::faces::release::<$name> as *const (), $($method as *const ()),*]);
        TABLE.0.as_ptr()
    }};
}

/// Eine Bindung an ein Objekt
pub struct Own<T: Many>(This<T>);
impl<T: Many> Own<T> {
    pub fn new(inner: T) -> Self {
        let mut at = 0;
        let faces = T::tables().map(|table| {
            at += 1;
            Face { table, at: at - 1, owner: core::marker::PhantomData }
        });
        Own(Box::into_raw(Box::new(Whole { faces, count: AtomicU32::new(1), inner })).cast())
    }
    pub unsafe fn of(this: This<T>) -> Self {
        let first = whole(this).cast();
        hold::<T>(first);
        Own(first)
    }
    /// Ein Objekt, das ein Programm uns gibt. `None`, wenn es keins von uns ist.
    pub unsafe fn known(object: *mut ()) -> Option<Self> {
        let this: This<T> = object.cast();
        if object.is_null() || !T::tables().contains(&(*this).table) {
            return None;
        }
        Some(Own::of(this))
    }
    pub unsafe fn give(self, result: *mut *mut ()) -> u32 {
        result.write(self.0.cast());
        core::mem::forget(self);
        OK
    }
    pub unsafe fn query(&self, kind: *const Guid, result: *mut *mut ()) -> u32 {
        query(self.0, kind, result)
    }
    pub fn raw(&self) -> *mut () {
        self.0.cast()
    }
}
impl<T: Many> Clone for Own<T> {
    fn clone(&self) -> Self {
        unsafe { Own::of(self.0) }
    }
}
impl<T: Many> Drop for Own<T> {
    fn drop(&mut self) {
        unsafe { release(self.0) };
    }
}
impl<T: Many> Deref for Own<T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &(*whole(self.0)).inner }
    }
}
/// Das Objekt hinter `this`, solange die laufende Methode dauert
pub unsafe fn inner<'a, T: Many>(this: This<T>) -> &'a T {
    &(*whole(this)).inner
}
