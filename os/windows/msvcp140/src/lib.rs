// SPDX-License-Identifier: GPL-2.0-or-later
//! `msvcp140.dll`: die C++-Standardbibliothek von Visual C++ 2015 bis 2022, soweit sie nicht schon beim Übersetzen
//! in die Programme kommt. Hier liegen Ein- und Ausgabeströme, Regionen und ihre Facetten, Sperren und Threads.
//! Mit dem Schalter `old` entsteht daraus `msvcp120.dll` für Visual C++ 2012 und 2013, mit `v2010` dazu `msvcp100.dll`.
//!
//! Aufbau der Klassen und Namen gibt Microsofts Compiler vor, siehe `build.rs`. Ausnahmen laufen durch Rust-Funktionen
//! einfach hindurch. Über Aufrufe hinweg, die werfen können, liegt deshalb nichts, was noch aufzuräumen wäre.
#![no_std]
#![allow(non_snake_case, non_camel_case_types, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

#[macro_use]
mod form;
mod buf;
mod codecvt;
mod console;
mod ctype;
mod facet;
mod files;
mod helpers;
mod ios;
mod istream;
mod locale;
#[cfg(not(old))]
mod more;
mod numbers;
#[cfg(old)]
mod old;
mod ostream;
#[cfg(not(old))]
mod system;
mod tasks;
mod threads;
mod throw;
mod times;
#[cfg(not(old))]
mod unicode;

use core::ptr::null_mut;

include!(concat!(env!("OUT_DIR"), "/names.rs"));

/// Zeichentyp einer Vorlage: `char`, `wchar_t` und `unsigned short`. Die beiden letzten sind in C++ verschieden,
/// tun aber dasselbe.
pub trait Kind: Copy + 'static {
    type Char: Copy + PartialEq + Default + 'static;
    /// Fasst auch das Dateiende
    type Int: Copy + PartialEq + 'static;
    const INDEX: usize;
    const EOF: Self::Int;
    /// Was `not_eof` aus dem Dateiende macht
    const SOME: Self::Int;
    fn int(c: Self::Char) -> Self::Int;
    fn char(value: Self::Int) -> Self::Char;
    /// Ein ASCII-Zeichen
    fn ascii(c: u8) -> Self::Char;
    fn code(c: Self::Char) -> u32;
}
#[derive(Clone, Copy)]
pub struct Narrow;
#[derive(Clone, Copy)]
pub struct Wide;
#[derive(Clone, Copy)]
pub struct Short;
impl Kind for Narrow {
    type Char = u8;
    type Int = i32;
    const INDEX: usize = 0;
    const EOF: i32 = -1;
    const SOME: i32 = 0;
    fn int(c: u8) -> i32 {
        c.into()
    }
    fn char(value: i32) -> u8 {
        value as u8
    }
    fn ascii(c: u8) -> u8 {
        c
    }
    fn code(c: u8) -> u32 {
        c.into()
    }
}
macro_rules! wide {
    ($name:ident, $index:literal) => {
        impl Kind for $name {
            type Char = u16;
            type Int = u16;
            const INDEX: usize = $index;
            const EOF: u16 = 0xffff;
            const SOME: u16 = 0;
            fn int(c: u16) -> u16 {
                c
            }
            fn char(value: u16) -> u16 {
                value
            }
            fn ascii(c: u8) -> u16 {
                c.into()
            }
            fn code(c: u16) -> u32 {
                c.into()
            }
        }
    };
}
wide!(Wide, 1);
wide!(Short, 2);

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetStringTypeW(kind: u32, from: *const u16, length: i32, types: *mut u16) -> i32;
}
// Aus der C-Bibliothek
#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    pub fn malloc(size: usize) -> *mut u8;
    pub fn calloc(count: usize, size: usize) -> *mut u8;
    pub fn free(pointer: *mut u8);
    pub fn abort() -> !;
    pub fn _errno() -> *mut i32;
    pub fn setlocale(kind: i32, name: *const u8) -> *const u8;
    pub fn localeconv() -> *const u8;
    #[cfg(not(old))]
    fn __stdio_common_vsprintf(options: nt::Full, buffer: *mut u8, size: usize, format: *const u8, locale: u64, values: *const nt::Word) -> i32;
    #[cfg(old)]
    fn _vsnprintf(buffer: *mut u8, size: usize, format: *const u8, values: *const nt::Word) -> i32;
    pub fn strtod(text: *const u8, end: *mut *const u8) -> f64;
    pub fn strtof(text: *const u8, end: *mut *const u8) -> f32;
    pub fn __uncaught_exceptions() -> i32;
}

/// Was `printf` ausgeben soll
#[derive(Clone, Copy)]
pub enum Value {
    /// So breit wie ein Zeiger oder schmaler
    Word(usize),
    /// Immer 64 Bit, auch Kommazahlen
    Full(u64),
}
/// So liegen höchstens zwei Werte auf dem Stapel.
fn list(values: &[Value]) -> [nt::Word; 4] {
    let (mut list, mut at) = ([0; 4], 0);
    for &value in values {
        let (bits, words) = match value {
            Value::Word(value) => (value as u64, 1),
            Value::Full(value) => (value, 8 / size_of::<nt::Word>()),
        };
        for i in 0..words {
            list[at] = (bits >> (32 * i)) as nt::Word;
            at += 1;
        }
    }
    list
}
/// Schreibt wie `printf` in Programmen dieses Jahrgangs. Reicht der Platz nicht, fehlt das Ende.
#[cfg(not(old))]
pub unsafe fn print(buffer: &mut [u8], format: *const u8, values: &[Value]) -> usize {
    const C99: nt::Full = 2;
    let count = __stdio_common_vsprintf(C99, buffer.as_mut_ptr(), buffer.len(), format, 0, list(values).as_ptr());
    (count.max(0) as usize).min(buffer.len() - 1)
}
#[cfg(old)]
pub unsafe fn print(buffer: &mut [u8], format: *const u8, values: &[Value]) -> usize {
    let count = _vsnprintf(buffer.as_mut_ptr(), buffer.len(), format, list(values).as_ptr());
    if count < 0 { buffer.len() - 1 } else { (count as usize).min(buffer.len() - 1) }
}
/// Speicher wie von `operator new`. Reicht er nicht, wirft es wie dort `bad_alloc`.
pub unsafe fn new<T>(value: T) -> *mut T {
    let place = allocate(size_of::<T>()).cast::<T>();
    place.write(value);
    place
}
pub unsafe fn allocate(size: usize) -> *mut u8 {
    let place = malloc(size.max(1));
    if place.is_null() {
        throw::bad_alloc();
    }
    place
}
/// Kopie eines Textes samt Ende
pub unsafe fn copy_text<T: Copy + Default + PartialEq>(text: *const T) -> *mut T {
    let size = base::text::length(text) + 1;
    let copy = allocate(size * size_of::<T>()).cast::<T>();
    copy.copy_from_nonoverlapping(text, size - 1);
    copy.add(size - 1).write(T::default());
    copy
}
/// `delete` eines Objekts oder, mit `flags & 2`, eines Feldes mit der Anzahl davor. `this` ist die Stelle, auf die
/// der Aufruf zeigt, das Objekt fängt `back` Bytes davor an.
pub unsafe fn delete_object(this: *mut u8, back: usize, size: usize, flags: u32, destroy: unsafe fn(*mut u8)) -> *mut u8 {
    let object = this.sub(back);
    if flags & 2 != 0 {
        let start = object.sub(size_of::<usize>());
        (0..start.cast::<usize>().read()).rev().for_each(|i| destroy(object.add(i * size)));
        if flags & 1 != 0 {
            free(start);
        }
        return start;
    }
    destroy(object);
    if flags & 1 != 0 {
        free(object);
    }
    object
}

/// Eintrag der Tabelle mit den virtuellen Funktionen
pub unsafe fn method<F: Copy>(object: *const u8, slot: usize) -> F {
    object.cast::<*const F>().read().add(slot).read()
}

/// `std::string` und `std::wstring`: bis 16 Bytes liegt der Text direkt darin.
#[repr(C)]
pub struct Text<C> {
    place: [u8; 16],
    pub size: usize,
    capacity: usize,
    kind: core::marker::PhantomData<C>,
}
impl<C: Copy + Default> Text<C> {
    const INSIDE: usize = 16 / size_of::<C>() - 1;
    pub fn empty() -> Self {
        Text { place: [0; 16], size: 0, capacity: Self::INSIDE, kind: core::marker::PhantomData }
    }
    pub unsafe fn new(text: &[C]) -> Self {
        let mut new = Self::empty();
        if text.len() > Self::INSIDE {
            let place = allocate((text.len() + 1) * size_of::<C>());
            new.capacity = text.len();
            new.place[..size_of::<usize>()].copy_from_slice(&(place as usize).to_le_bytes());
        }
        new.size = text.len();
        let place = new.as_ptr().cast_mut();
        place.copy_from_nonoverlapping(text.as_ptr(), text.len());
        place.add(text.len()).write(C::default());
        new
    }
    fn as_ptr(&self) -> *const C {
        match self.capacity > Self::INSIDE {
            true => unsafe { self.place.as_ptr().cast::<*const C>().read_unaligned() },
            false => self.place.as_ptr().cast(),
        }
    }
    pub fn units(&self) -> &[C] {
        unsafe { core::slice::from_raw_parts(self.as_ptr(), self.size) }
    }
    /// Gibt den Speicher frei. Bei großen Texten steht der echte Anfang direkt vor dem ausgerichteten.
    pub unsafe fn destroy(&mut self) {
        if self.capacity > Self::INSIDE {
            let place = self.as_ptr().cast::<*mut u8>().cast_mut();
            let large = cfg!(not(old)) && (self.capacity + 1) * size_of::<C>() >= 4096;
            free(if large { place.sub(1).read() } else { place.cast() });
        }
        *self = Self::empty();
    }
}

#[bridge::export]
unsafe extern "system" fn library_entry(_module: u64, reason: u32, _reserved: u64) -> i32 {
    if reason == 1 {
        locale::prepare();
        console::prepare();
    }
    1
}
/// Für Vergleiche mit einem fehlenden Zeiger
pub fn none<T>() -> *mut T {
    null_mut()
}
