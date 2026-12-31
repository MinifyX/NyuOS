// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Einstieg (`IWICImagingFactory`): macht alle anderen Objekte.
use crate::{color::Context, info, palette::Palette, source::*, *};
use nt::Word;

const FACTORY: Guid = guid(0xec5e_c8a9, 0xc395, 0x4314, [0x9c, 0x77, 0x54, 0xd7, 0xa9, 0x35, 0xff, 0x70]);
pub struct Factory;
// Hinter den eigenen Methoden stehen die von `IWICComponentFactory`: WPF ruft zwei davon auf, ohne vorher zu fragen.
kind!(Factory, [FACTORY], 35, [from_file, from_stream, from_handle, component, decoder, encoder, palette, simple::<Converter>, simple::<Scaler>, simple::<Clipper>,
    simple::<Rotator>, stream, simple::<Context>, com::refuse::<2>, bitmap, bitmap_from_source, bitmap_from_part, bitmap_from_memory, bitmap_from_handle, bitmap_from_icon,
    com::refuse::<4>, no_writer::<3>, no_writer::<3>, no_writer::<4>, no_writer::<4>,
    no_writer::<6>, no_writer::<6>, no_writer::<5>, no_writer::<4>, no_writer::<3>, no_writer::<3>, no_writer::<4>]);

unsafe fn give<T: Kind>(new: Result<Ref<T>, u32>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    new.map_or_else(|error| error, |new| new.give(result))
}
unsafe extern "system" fn from_file(_: This<Factory>, name: *const u16, _vendor: *const Guid, _access: u32, _options: u32, result: *mut *mut ()) -> u32 {
    let stream = stream::new();
    let status = com::method::<unsafe extern "system" fn(*mut (), *const u16, u32) -> u32>(stream.raw() as u64, 15)(stream.raw(), name, 0x8000_0000);
    give(check(status).and_then(|()| stream::rest(stream.raw())).and_then(|file| decode::read(&file)), result)
}
unsafe extern "system" fn from_stream(_: This<Factory>, stream: *mut (), _vendor: *const Guid, _options: u32, result: *mut *mut ()) -> u32 {
    give(if stream.is_null() { Err(INVALID) } else { stream::rest(stream).and_then(|file| decode::read(&file)) }, result)
}
unsafe extern "system" fn from_handle(_: This<Factory>, file: Word, _vendor: *const Guid, _options: u32, result: *mut *mut ()) -> u32 {
    let mut all = Vec::new();
    let mut part = vec![0u8; 1 << 16];
    loop {
        let mut count = 0;
        if ReadFile(file as u64, part.as_mut_ptr(), part.len() as u32, &mut count, 0) == 0 {
            return 0x8007_0000 | client::last_error() & 0xffff;
        }
        if count == 0 {
            break;
        }
        if all.len() > MOST_BYTES || all.try_reserve(count as usize).is_err() {
            return NO_MEMORY;
        }
        all.extend_from_slice(&part[..count as usize]);
    }
    give(decode::read(&all), result)
}
unsafe extern "system" fn component(_: This<Factory>, class: *const Guid, result: *mut *mut ()) -> u32 {
    if class.is_null() || result.is_null() {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    info::find(&*class, result)
}
unsafe extern "system" fn decoder(_: This<Factory>, container: *const Guid, _vendor: *const Guid, result: *mut *mut ()) -> u32 {
    if container.is_null() {
        return INVALID;
    }
    give(info::of_container(&*container).map(decode::empty).ok_or(NO_COMPONENT), result)
}
unsafe extern "system" fn encoder(_: This<Factory>, container: *const Guid, _vendor: *const Guid, result: *mut *mut ()) -> u32 {
    if container.is_null() {
        return INVALID;
    }
    give(info::of_container(&*container).filter(|codec| codec.writes.is_some()).map(encode::new).ok_or(NO_COMPONENT), result)
}
unsafe extern "system" fn palette(_: This<Factory>, result: *mut *mut ()) -> u32 {
    give(Ok(Ref::new(Palette::default())), result)
}
unsafe extern "system" fn simple<T: Kind + Default>(_: This<Factory>, result: *mut *mut ()) -> u32 {
    give(Ok(Ref::new(T::default())), result)
}
unsafe extern "system" fn stream(_: This<Factory>, result: *mut *mut ()) -> u32 {
    give(Ok(stream::new()), result)
}
/// Angaben in Bildern lassen sich noch nicht ändern.
unsafe extern "system" fn no_writer<const N: usize>(_: nt::Values<N>) -> u32 {
    UNSUPPORTED
}
unsafe extern "system" fn bitmap(_: This<Factory>, width: u32, height: u32, format: *const Guid, _option: u32, result: *mut *mut ()) -> u32 {
    if format.is_null() {
        return INVALID;
    }
    give(format::find(&*format).and_then(|format| Bitmap::empty([width, height], format)), result)
}
unsafe extern "system" fn bitmap_from_source(_: This<Factory>, source: *mut (), _option: u32, result: *mut *mut ()) -> u32 {
    give(Bitmap::of(source, None), result)
}
unsafe extern "system" fn bitmap_from_part(_: This<Factory>, source: *mut (), x: u32, y: u32, width: u32, height: u32, result: *mut *mut ()) -> u32 {
    give(Bitmap::of(source, Some(Area { x: x as i32, y: y as i32, width: width as i32, height: height as i32 })), result)
}
unsafe extern "system" fn bitmap_from_memory(_: This<Factory>, width: u32, height: u32, format: *const Guid, stride: u32, room: u32, data: *const u8, result: *mut *mut ()) -> u32 {
    if format.is_null() || data.is_null() || width == 0 || height == 0 {
        return INVALID;
    }
    give((|| {
        let (format, stride) = (format::find(&*format)?, stride as usize);
        let row = format.row(width);
        if stride < row {
            return Err(INVALID);
        }
        let used = (height as usize - 1).checked_mul(stride).and_then(|all| all.checked_add(row)).filter(|&all| all <= room as usize).ok_or(BUFFER)?;
        let mut copy = space(stride.checked_mul(height as usize))?;
        core::ptr::copy_nonoverlapping(data, copy.as_mut_ptr(), used);
        Ok(Bitmap::new([width, height], format, stride, copy))
    })(), result)
}

#[repr(C)]
#[derive(Default)]
struct About {
    kind: i32,
    width: i32,
    height: i32,
    row: i32,
    planes: u16,
    bits: u16,
    data: Word,
}
#[repr(C)]
#[derive(Default)]
struct Icon {
    is_icon: i32,
    x: u32,
    y: u32,
    mask: Word,
    color: Word,
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn GetObjectW(object: u64, size: i32, target: *mut u8) -> i32;
    fn GetDIBits(dc: u64, bitmap: u64, start: u32, lines: u32, bits: *mut u8, info: *mut [u32; 12], usage: u32) -> i32;
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn DeleteObject(object: u64) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetIconInfo(icon: u64, info: *mut Icon) -> i32;
}
/// Alle Punkte einer Bitmap von GDI mit vier Bytes, von oben nach unten
unsafe fn pixels(bitmap: u64) -> Result<([u32; 2], Vec<u8>), u32> {
    let mut about = About::default();
    if bitmap == 0 || GetObjectW(bitmap, size_of::<About>() as i32, (&raw mut about).cast()) == 0 || about.width <= 0 || about.height <= 0 {
        return Err(INVALID);
    }
    let mut all = space((about.width as usize * 4).checked_mul(about.height as usize))?;
    let mut info = [0u32; 12];
    info[..4].copy_from_slice(&[40, about.width as u32, about.height.wrapping_neg() as u32, 32 << 16 | 1]);
    let dc = CreateCompatibleDC(0);
    let lines = GetDIBits(dc, bitmap, 0, about.height as u32, all.as_mut_ptr(), &mut info, 0);
    DeleteDC(dc);
    if lines > 0 { Ok(([about.width as u32, about.height as u32], all)) } else { Err(INVALID) }
}
unsafe extern "system" fn bitmap_from_handle(_: This<Factory>, bitmap: Word, _palette: Word, option: u32, result: *mut *mut ()) -> u32 {
    give((|| {
        // Mit Deckung, schon damit malgenommen oder ohne
        let format = match option { 0 => format::BGRA, 1 => format::READY, 2 => format::BGR32, _ => return Err(INVALID) };
        let (size, mut all) = pixels(bitmap as u64)?;
        if option == 2 {
            all.chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);
        }
        Ok(Bitmap::new(size, format::find(&format)?, size[0] as usize * 4, all))
    })(), result)
}
unsafe extern "system" fn bitmap_from_icon(_: This<Factory>, icon: Word, result: *mut *mut ()) -> u32 {
    let mut info = Icon::default();
    if GetIconInfo(icon as u64, &mut info) == 0 {
        return INVALID;
    }
    let (color, mask) = (pixels(info.color as u64), pixels(info.mask as u64));
    DeleteObject(info.color as u64);
    DeleteObject(info.mask as u64);
    give(mask.and_then(|([width, whole], mask)| {
        // Ohne Farben steht das Bild in der unteren Hälfte der Maske.
        let height = if color.is_ok() { whole } else { (whole / 2).max(1) };
        let bytes = width as usize * height as usize * 4;
        let mut all = color.map_or_else(|_| mask.get(bytes..).unwrap_or_default().to_vec(), |color| color.1);
        all.resize(bytes, 0);
        if all.chunks_exact(4).all(|pixel| pixel[3] == 0) {
            for (pixel, mask) in all.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                if mask[0] == 0 { pixel[3] = 255 } else { pixel.fill(0) }
            }
        }
        Ok(Bitmap::new([width, height], format::find(&format::BGRA)?, width as usize * 4, all))
    }), result)
}
