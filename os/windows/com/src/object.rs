// SPDX-License-Identifier: GPL-2.0-or-later
//! COM-Objekte mit Zähler. Eigene hält `Ref`, fremde `Held`.
use alloc::boxed::Box;
use crate::{drop_count, Guid, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use core::{ops::Deref, sync::atomic::{AtomicU32, Ordering::SeqCst}};

/// Alles, was hinter einem Objekt steckt. Die Tabelle gibt es je Art genau einmal, daran erkennen wir unsere wieder.
pub trait Kind: Sized {
    const KINDS: &'static [Guid];
    fn table() -> *const *const ();
    /// Für Schnittstellen, die ein eigenes Objekt braucht
    ///
    /// # Safety
    /// `result` muss gültig sein.
    unsafe fn more(_this: This<Self>, _interface: &Guid, _result: *mut *mut ()) -> u32 {
        NO_INTERFACE
    }
}
/// Tabelle einer Art: ihre Schnittstellen, dann die Methoden nach den drei von `IUnknown`
#[macro_export]
macro_rules! kind {
    ($name:ty, [$($guid:expr),*], $count:literal, [$($method:expr),* $(,)?] $(, $more:path)?) => {
        impl $crate::object::Kind for $name {
            const KINDS: &'static [$crate::Guid] = &[$($guid),*];
            fn table() -> *const *const () {
                static TABLE: $crate::Table<$count> = $crate::Table([$crate::object::query::<$name> as *const (), $crate::object::hold::<$name> as *const (),
                    $crate::object::release::<$name> as *const (), $($method as *const ()),*]);
                TABLE.0.as_ptr()
            }
            $(unsafe fn more(this: $crate::object::This<Self>, interface: &$crate::Guid, result: *mut *mut ()) -> u32 {
                $more(this, interface, result)
            })?
        }
    };
}
#[repr(C)]
pub struct Object<T: Kind> {
    table: *const *const (),
    count: AtomicU32,
    pub inner: T,
}
pub type This<T> = *mut Object<T>;

pub unsafe extern "system" fn query<T: Kind>(this: This<T>, interface: *const Guid, result: *mut *mut ()) -> u32 {
    if result.is_null() || interface.is_null() {
        return NULL_POINTER;
    }
    let known = *interface == UNKNOWN || T::KINDS.contains(&*interface);
    result.write(if known { this.cast() } else { core::ptr::null_mut() });
    if !known {
        return T::more(this, &*interface, result);
    }
    hold(this);
    OK
}
pub unsafe extern "system" fn hold<T: Kind>(this: This<T>) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
pub unsafe extern "system" fn release<T: Kind>(this: This<T>) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}

/// Eine Bindung an ein eigenes Objekt
pub struct Ref<T: Kind>(This<T>);
// Alle Objekte dürfen von jedem Thread benutzt werden, Veränderliches steckt hinter einer Sperre.
unsafe impl<T: Kind> Send for Ref<T> {}
unsafe impl<T: Kind> Sync for Ref<T> {}
impl<T: Kind> Ref<T> {
    pub fn new(inner: T) -> Ref<T> {
        Ref(Box::into_raw(Box::new(Object { table: T::table(), count: AtomicU32::new(1), inner })))
    }
    /// Noch eine Bindung an das Objekt, dessen Methode gerade läuft
    pub unsafe fn of(this: This<T>) -> Ref<T> {
        hold(this);
        Ref(this)
    }
    /// Ein Objekt, das ein Programm uns gibt. `None`, wenn es keins von uns ist.
    pub unsafe fn known(object: *mut ()) -> Option<Ref<T>> {
        if object.is_null() || object.cast::<*const *const ()>().read() != T::table() {
            return None;
        }
        Some(Ref::of(object.cast()))
    }
    /// Übergibt die Bindung dem Programm.
    pub unsafe fn give(self, result: *mut *mut ()) -> u32 {
        result.write(self.0.cast());
        core::mem::forget(self);
        OK
    }
    pub unsafe fn query(&self, interface: *const Guid, result: *mut *mut ()) -> u32 {
        query(self.0, interface, result)
    }
    pub fn raw(&self) -> *mut () {
        self.0.cast()
    }
}
impl<T: Kind> Clone for Ref<T> {
    fn clone(&self) -> Self {
        unsafe { Ref::of(self.0) }
    }
}
impl<T: Kind> Drop for Ref<T> {
    fn drop(&mut self) {
        unsafe { release(self.0) };
    }
}
impl<T: Kind> Deref for Ref<T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &(*self.0).inner }
    }
}

/// Eine Bindung an ein beliebiges Objekt
pub struct Held(*mut ());
unsafe impl Send for Held {}
unsafe impl Sync for Held {}
impl Held {
    pub unsafe fn new(object: *mut ()) -> Held {
        crate::hold(object as u64);
        Held(object)
    }
    /// Die Bindung gehört schon uns.
    pub fn taken(object: *mut ()) -> Held {
        Held(object)
    }
    pub fn raw(&self) -> *mut () {
        self.0
    }
    pub unsafe fn method<F: Copy>(&self, number: usize) -> F {
        crate::method(self.0 as u64, number)
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        unsafe { crate::release(self.0 as u64) };
    }
}
impl Clone for Held {
    fn clone(&self) -> Self {
        unsafe { Held::new(self.0) }
    }
}
