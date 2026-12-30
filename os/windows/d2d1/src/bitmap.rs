// SPDX-License-Identifier: GPL-2.0-or-later
//! `ID2D1Bitmap` und der Speicher dahinter. Innen haben alle Bilder denselben Aufbau: 32 Bit, verrechnete Deckkraft, Blau zuerst.
use crate::{factory::*, hand, math::*, mix, target, PIXEL_FORMAT};
use alloc::{sync::Arc, vec::Vec};
use com::{guid, kind, object::{Ref, This}, Guid, INVALID, NO_MEMORY, OK};
use core::{cell::UnsafeCell, ptr::null_mut};

const IMAGE: Guid = guid(0x6501_9f75, 0x8da2, 0x497c, [0xb3, 0x2c, 0xdf, 0xa3, 0x4e, 0x48, 0xed, 0xe6]);
pub const BITMAP: Guid = guid(0xa229_6057, 0xea42, 0x4099, [0x98, 0x3b, 0x53, 0x9f, 0xb6, 0x50, 0x54, 0x26]);
/// So breit und hoch darf ein Bild höchstens sein, wie bei Windows ohne Grafikkarte.
pub const LARGEST: u32 = 8_388_608;

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn CreateDIBSection(dc: u64, info: *const [u32; 10], usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
}

/// Bildpunkte, eigene oder solche, in die auch GDI malen kann
pub struct Pixels {
    data: *mut u32,
    pub width: i32,
    pub height: i32,
    home: Home,
}
enum Home {
    Own(#[allow(dead_code)] UnsafeCell<Vec<u32>>),
    Section { dc: u64, bitmap: u64 },
}
impl Pixels {
    pub fn new(width: i32, height: i32) -> Option<Pixels> {
        let count = (width.max(0) as usize).checked_mul(height.max(0) as usize)?;
        let mut data = Vec::new();
        data.try_reserve_exact(count).ok()?;
        data.resize(count, 0);
        Some(Pixels { data: data.as_mut_ptr(), width, height, home: Home::Own(UnsafeCell::new(data)) })
    }
    pub fn shared(width: i32, height: i32) -> Option<Pixels> {
        unsafe {
            let mut data = null_mut();
            // Von oben nach unten, 32 Bit
            let info = [40, width.max(1) as u32, height.max(1).wrapping_neg() as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
            let (dc, bitmap) = (CreateCompatibleDC(0), CreateDIBSection(0, &info, 0, &mut data, 0, 0));
            if dc == 0 || bitmap == 0 || data.is_null() {
                DeleteDC(dc);
                DeleteObject(bitmap);
                return None;
            }
            SelectObject(dc, bitmap);
            Some(Pixels { data, width, height, home: Home::Section { dc, bitmap } })
        }
    }
    /// Der Gerätekontext, mit dem GDI hineinmalt
    pub fn dc(&self) -> Option<u64> {
        if let Home::Section { dc, .. } = self.home { Some(dc) } else { None }
    }
    pub fn area(&self) -> Block {
        Block::new(0, 0, self.width, self.height)
    }
    pub fn data(&self) -> *mut u32 {
        self.data
    }
    /// Eine Zeile, oder ein Stück davon. Wer schreibt, hat die Fabrik gesperrt.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn row(&self, y: i32, from: i32, to: i32) -> &mut [u32] {
        core::slice::from_raw_parts_mut(self.data.add(y as usize * self.width as usize + from as usize), (to - from).max(0) as usize)
    }
}
impl Drop for Pixels {
    fn drop(&mut self) {
        if let Home::Section { dc, bitmap } = self.home {
            unsafe {
                DeleteDC(dc);
                DeleteObject(bitmap);
            }
        }
    }
}

/// DXGI_FORMAT, soweit es Bilder davon gibt
pub const BGRA: u32 = 87;
const BGRX: u32 = 88;
pub const RGBA: u32 = 28;
const FLOATS: u32 = 2;
const ALPHA: u32 = 65;
/// D2D1_ALPHA_MODE
pub const PREMULTIPLIED: u32 = 1;
const STRAIGHT: u32 = 2;
pub const IGNORED: u32 = 3;

fn bytes(format: u32) -> usize {
    match format {
        ALPHA => 1,
        FLOATS => 16,
        _ => 4,
    }
}
fn is_known([format, alpha]: [u32; 2]) -> bool {
    matches!((format, alpha), (BGRA | RGBA | FLOATS, PREMULTIPLIED | IGNORED) | (BGRX, IGNORED) | (ALPHA, PREMULTIPLIED | STRAIGHT))
}

pub struct Bitmap {
    factory: Ref<Factory>,
    pub pixels: Arc<Pixels>,
    pub format: [u32; 2],
    pub dpi: [f32; 2],
}
kind!(Bitmap, [RESOURCE, IMAGE, BITMAP], 11, [factory_of::<Bitmap>, size, pixel_size, pixel_format, dpi, copy_bitmap, copy_target, copy_memory]);
impl Owned for Bitmap {
    fn factory(&self) -> &Ref<Factory> {
        &self.factory
    }
}
/// D2D1_BITMAP_PROPERTIES
pub type About = [u32; 4];
pub fn over(factory: Ref<Factory>, pixels: Arc<Pixels>, format: [u32; 2], dpi: [f32; 2]) -> Ref<Bitmap> {
    Ref::new(Bitmap { factory, pixels, format, dpi })
}
/// D2D1_SIZE_U
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Extent {
    pub width: u32,
    pub height: u32,
}
/// `usual` sind die Punkte je Zoll, wenn das Programm keine nennt.
pub unsafe fn create(factory: Ref<Factory>, area: Extent, data: *const u8, pitch: u32, about: *const About, usual: [f32; 2]) -> Result<Ref<Bitmap>, u32> {
    if about.is_null() {
        return Err(INVALID);
    }
    let [format, alpha, x, y] = *about;
    if !is_known([format, alpha]) {
        return Err(PIXEL_FORMAT);
    }
    if area.width > LARGEST || area.height > LARGEST {
        return Err(INVALID);
    }
    let pixels = Pixels::new(area.width as i32, area.height as i32).ok_or(NO_MEMORY)?;
    let dpi = [f32::from_bits(x), f32::from_bits(y)];
    let bitmap = Bitmap { factory, pixels: Arc::new(pixels), format: [format, alpha], dpi: if dpi == [0.0; 2] { usual } else { dpi } };
    if !data.is_null() {
        bitmap.fill(bitmap.pixels.area(), data, pitch as usize);
    } else if alpha == IGNORED {
        // Was keine Deckkraft kennt, ist überall deckend.
        (0..bitmap.pixels.height).for_each(|y| bitmap.pixels.row(y, 0, bitmap.pixels.width).fill(0xff00_0000));
    }
    Ok(Ref::new(bitmap))
}
impl Bitmap {
    /// Übernimmt Bildpunkte eines Programms. `data` beginnt bei der linken oberen Ecke von `area`.
    pub unsafe fn fill(&self, area: Block, data: *const u8, pitch: usize) {
        let inside = area.both(self.pixels.area());
        if inside.is_empty() {
            return;
        }
        let [format, alpha] = self.format;
        let solid = if alpha == IGNORED { 0xff00_0000 } else { 0 };
        for y in inside.top..inside.bottom {
            let line = data.add((y - area.top) as usize * pitch + (inside.left - area.left) as usize * bytes(format));
            let to = self.pixels.row(y, inside.left, inside.right);
            match format {
                ALPHA => to.iter_mut().enumerate().for_each(|(x, to)| *to = u32::from(line.add(x).read()) << 24),
                FLOATS => to.iter_mut().enumerate().for_each(|(x, to)| {
                    let [red, green, blue, alpha] = line.cast::<[f32; 4]>().add(x).read_unaligned();
                    *to = mix::pack([blue, green, red, alpha]) | solid;
                }),
                RGBA => to.iter_mut().enumerate().for_each(|(x, to)| {
                    let pixel = line.cast::<u32>().add(x).read_unaligned();
                    *to = pixel & 0xff00_ff00 | (pixel & 0xff) << 16 | pixel >> 16 & 0xff | solid;
                }),
                _ => {
                    core::ptr::copy_nonoverlapping(line.cast::<u8>(), to.as_mut_ptr().cast(), to.len() * 4);
                    if solid != 0 {
                        to.iter_mut().for_each(|pixel| *pixel |= solid);
                    }
                }
            }
        }
    }
    unsafe fn copy(&self, to: *const Extent, from: &Pixels, area: *const Block) {
        let (x, y) = if to.is_null() { (0, 0) } else { ((*to).width.min(LARGEST) as i32, (*to).height.min(LARGEST) as i32) };
        let area = if area.is_null() { from.area() } else { *area }.both(from.area());
        let wide = area.right.min(area.left + (self.pixels.width - x).max(0));
        for line in 0..area.height() as i32 {
            if y + line < self.pixels.height && wide > area.left {
                let source = from.row(area.top + line, area.left, wide);
                // Es kann dasselbe Bild sein.
                core::ptr::copy(source.as_ptr(), self.pixels.row(y + line, x, x + wide - area.left).as_mut_ptr(), source.len());
            }
        }
    }
}

unsafe extern "system" fn size(this: This<Bitmap>, to: *mut Spot) -> *mut Spot {
    let own = &(*this).inner;
    hand(to, Spot { x: own.pixels.width as f32 * 96.0 / own.dpi[0], y: own.pixels.height as f32 * 96.0 / own.dpi[1] })
}
unsafe extern "system" fn pixel_size(this: This<Bitmap>, to: *mut Extent) -> *mut Extent {
    let own = &(*this).inner.pixels;
    hand(to, Extent { width: own.width as u32, height: own.height as u32 })
}
unsafe extern "system" fn pixel_format(this: This<Bitmap>, to: *mut [u32; 2]) -> *mut [u32; 2] {
    hand(to, (*this).inner.format)
}
unsafe extern "system" fn dpi(this: This<Bitmap>, x: *mut f32, y: *mut f32) {
    let own = (*this).inner.dpi;
    x.write(own[0]);
    y.write(own[1]);
}
unsafe extern "system" fn copy_bitmap(this: This<Bitmap>, to: *const Extent, from: *mut (), area: *const Block) -> u32 {
    let own = &(*this).inner;
    let Some(from) = Ref::<Bitmap>::known(from) else { return INVALID };
    if from.format[0] != own.format[0] {
        return PIXEL_FORMAT;
    }
    let _entered = own.factory.enter();
    own.copy(to, &from.pixels, area);
    OK
}
unsafe extern "system" fn copy_target(this: This<Bitmap>, to: *const Extent, from: *mut (), area: *const Block) -> u32 {
    let own = &(*this).inner;
    let Some(from) = target::known(from) else { return INVALID };
    if own.format[0] != from.0.format()[0] {
        return PIXEL_FORMAT;
    }
    let _entered = own.factory.enter();
    if let Some(pixels) = from.0.shown() {
        own.copy(to, &pixels, area);
    }
    OK
}
unsafe extern "system" fn copy_memory(this: This<Bitmap>, area: *const Block, data: *const u8, pitch: u32) -> u32 {
    if data.is_null() {
        return INVALID;
    }
    let own = &(*this).inner;
    let _entered = own.factory.enter();
    own.fill(if area.is_null() { own.pixels.area() } else { *area }, data, pitch as usize);
    OK
}

/// Ein Bild aus der Schnittstelle von WIC. Wer eine eigene hat, bekommt es, auch wenn es WIC bei uns noch nicht gibt.
pub unsafe fn from_source(factory: Ref<Factory>, source: *mut (), about: *const About) -> Result<Ref<Bitmap>, u32> {
    // GUID_WICPixelFormat32bppPBGRA und …32bppBGR
    const PBGRA: Guid = guid(0x6fdd_c324, 0x4e03, 0x4bfe, [0xb1, 0x85, 0x3d, 0x77, 0x76, 0x8d, 0xc9, 0x10]);
    const BGR: Guid = guid(0x6fdd_c324, 0x4e03, 0x4bfe, [0xb1, 0x85, 0x3d, 0x77, 0x76, 0x8d, 0xc9, 0x0e]);
    if source.is_null() {
        return Err(INVALID);
    }
    let check = |status: u32| if status == OK { Ok(()) } else { Err(status) };
    let (mut area, mut kind, mut x, mut y) = (Extent { width: 0, height: 0 }, [0; 16], 0f64, 0f64);
    let place = source as u64;
    check(com::method::<unsafe extern "system" fn(*mut (), *mut u32, *mut u32) -> u32>(place, 3)(source, &mut area.width, &mut area.height))?;
    check(com::method::<unsafe extern "system" fn(*mut (), *mut Guid) -> u32>(place, 4)(source, &mut kind))?;
    check(com::method::<unsafe extern "system" fn(*mut (), *mut f64, *mut f64) -> u32>(place, 5)(source, &mut x, &mut y))?;
    let alpha = match kind {
        PBGRA => PREMULTIPLIED,
        BGR => IGNORED,
        _ => return Err(PIXEL_FORMAT),
    };
    let mut wanted = if about.is_null() { [0; 4] } else { *about };
    if wanted[0] == 0 {
        wanted[0] = BGRA;
    }
    if wanted[1] == 0 {
        wanted[1] = alpha;
    }
    let bitmap = create(factory, area, core::ptr::null(), 0, &wanted, [if x > 0.0 { x as f32 } else { 96.0 }, if y > 0.0 { y as f32 } else { 96.0 }])?;
    let pitch = area.width as usize * 4;
    let mut data: Vec<u8> = Vec::new();
    data.try_reserve_exact(pitch * area.height as usize).map_err(|_| NO_MEMORY)?;
    data.resize(pitch * area.height as usize, 0);
    check(com::method::<unsafe extern "system" fn(*mut (), *const Block, u32, u32, *mut u8) -> u32>(place, 7)(source, core::ptr::null(), pitch as u32, data.len() as u32, data.as_mut_ptr()))?;
    bitmap.fill(bitmap.pixels.area(), data.as_ptr(), pitch);
    Ok(bitmap)
}
