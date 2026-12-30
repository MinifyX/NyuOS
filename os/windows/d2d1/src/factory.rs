// SPDX-License-Identifier: GPL-2.0-or-later
//! `ID2D1Factory` und was alle Objekte gemeinsam haben
use crate::{geometry, style::{self, About, State, StateBlock, Style}, target};
use client::ntdll::*;
use com::{guid, kind, object::{Kind, Ref, This}, Guid, INVALID, OK};
use core::{cell::UnsafeCell, ptr::null_mut};

pub const RESOURCE: Guid = guid(0x2cd9_0691, 0x12e2, 0x11dc, [0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9]);
const FACTORY: Guid = guid(0x0615_2247, 0x6f50, 0x465a, [0x92, 0x45, 0x11, 0x8b, 0xfd, 0x3b, 0x60, 0x07]);
/// E_NOTIMPL: braucht WIC oder DXGI.
const MISSING: u32 = com::NOT_IMPLEMENTED;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    pub fn GetDC(window: u64) -> u64;
    pub fn ReleaseDC(window: u64, dc: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn GetDeviceCaps(dc: u64, index: i32) -> i32;
}
/// RTL_CRITICAL_SECTION, mit 64 Bit 40 Bytes
#[repr(C, align(8))]
pub struct Section([usize; 6]);

/// Jedes Objekt weiß, aus welcher Fabrik es kommt.
pub trait Owned {
    fn factory(&self) -> &Ref<Factory>;
}
pub unsafe extern "system" fn factory_of<T: Kind + Owned>(this: This<T>, result: *mut *mut ()) {
    (*this).inner.factory().clone().give(result);
}

pub struct Factory {
    /// Nur wer mehrere Threads angekündigt hat, zahlt für die Sperre.
    lock: Option<UnsafeCell<Section>>,
}
kind!(Factory, [FACTORY], 17, [reload, desktop_dpi, rectangle, rounded, ellipse, group, moved, path, stroke_style, state_block, wic_target, window_target, surface_target, dc_target]);
pub struct Entered<'a>(Option<&'a UnsafeCell<Section>>);
impl Drop for Entered<'_> {
    fn drop(&mut self) {
        if let Some(lock) = self.0 {
            unsafe { RtlLeaveCriticalSection(lock.get().cast()) };
        }
    }
}
impl Factory {
    pub fn enter(&self) -> Entered<'_> {
        if let Some(lock) = &self.lock {
            unsafe { RtlEnterCriticalSection(lock.get().cast()) };
        }
        Entered(self.lock.as_ref())
    }
}
impl Drop for Factory {
    fn drop(&mut self) {
        if let Some(lock) = &self.lock {
            unsafe { RtlDeleteCriticalSection(lock.get().cast()) };
        }
    }
}
pub fn create(is_shared: bool) -> Ref<Factory> {
    let factory = Ref::new(Factory { lock: is_shared.then(|| UnsafeCell::new(Section([0; 6]))) });
    if let Some(lock) = &factory.lock {
        // Erst hier, denn die Sperre darf danach nicht mehr umziehen.
        unsafe { RtlInitializeCriticalSectionEx(lock.get().cast(), 0, 0) };
    }
    factory
}
/// Gibt ein neues Objekt heraus oder den Fehler.
pub unsafe fn answer<T: Kind>(new: Result<Ref<T>, u32>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    match new {
        Ok(new) => new.give(result),
        Err(status) => {
            result.write(null_mut());
            status
        }
    }
}
/// Punkte je Zoll des Bildschirms
pub fn screen_dpi() -> [f32; 2] {
    unsafe {
        let dc = GetDC(0);
        let dpi = [88, 90].map(|index| GetDeviceCaps(dc, index));
        ReleaseDC(0, dc);
        dpi.map(|dpi| if dpi > 0 { dpi as f32 } else { 96.0 })
    }
}

unsafe extern "system" fn reload(_this: This<Factory>) -> u32 {
    OK
}
unsafe extern "system" fn desktop_dpi(_this: This<Factory>, x: *mut f32, y: *mut f32) {
    let [across, down] = screen_dpi();
    x.write(across);
    y.write(down);
}
unsafe extern "system" fn rectangle(this: This<Factory>, area: *const [f32; 4], result: *mut *mut ()) -> u32 {
    answer(if area.is_null() { Err(INVALID) } else { Ok(geometry::rectangle(Ref::of(this), *area)) }, result)
}
unsafe extern "system" fn rounded(this: This<Factory>, about: *const [f32; 6], result: *mut *mut ()) -> u32 {
    answer(if about.is_null() { Err(INVALID) } else { Ok(geometry::rounded(Ref::of(this), *about)) }, result)
}
unsafe extern "system" fn ellipse(this: This<Factory>, about: *const [f32; 4], result: *mut *mut ()) -> u32 {
    answer(if about.is_null() { Err(INVALID) } else { Ok(geometry::ellipse(Ref::of(this), *about)) }, result)
}
unsafe extern "system" fn group(this: This<Factory>, winding: u32, parts: *const *mut (), count: u32, result: *mut *mut ()) -> u32 {
    let parts = if parts.is_null() { &[][..] } else { core::slice::from_raw_parts(parts, count as usize) };
    answer(geometry::group(Ref::of(this), winding, parts), result)
}
unsafe extern "system" fn moved(this: This<Factory>, source: *mut (), matrix: *const [f32; 6], result: *mut *mut ()) -> u32 {
    answer(geometry::moved(Ref::of(this), source, matrix), result)
}
unsafe extern "system" fn path(this: This<Factory>, result: *mut *mut ()) -> u32 {
    answer(Ok(geometry::path(Ref::of(this))), result)
}
unsafe extern "system" fn stroke_style(this: This<Factory>, about: *const About, dashes: *const f32, count: u32, result: *mut *mut ()) -> u32 {
    answer::<Style>(style::create(Ref::of(this), about, dashes, count), result)
}
unsafe extern "system" fn state_block(this: This<Factory>, state: *const State, params: *mut (), result: *mut *mut ()) -> u32 {
    answer::<StateBlock>(Ok(style::block(Ref::of(this), state, params)), result)
}
unsafe extern "system" fn wic_target(_this: This<Factory>, _bitmap: *mut (), _about: *const target::About, result: *mut *mut ()) -> u32 {
    answer::<Factory>(Err(MISSING), result)
}
unsafe extern "system" fn surface_target(_this: This<Factory>, _surface: *mut (), _about: *const target::About, result: *mut *mut ()) -> u32 {
    answer::<Factory>(Err(MISSING), result)
}
unsafe extern "system" fn window_target(this: This<Factory>, about: *const target::About, window: *const target::Window, result: *mut *mut ()) -> u32 {
    answer(target::window(Ref::of(this), about, window), result)
}
unsafe extern "system" fn dc_target(this: This<Factory>, about: *const target::About, result: *mut *mut ()) -> u32 {
    answer(target::dc(Ref::of(this), about), result)
}
