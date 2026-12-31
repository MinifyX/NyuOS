// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder in Dateien (`IWICBitmapEncoder`): PNG und BMP mit je einem Bild
use crate::{format::{BGR, BGR32, BGRA}, info::{self, Codec}, source::*, *};
use alloc::sync::Arc;

const ENCODER: Guid = wic(0x103);
const FRAME: Guid = wic(0x105);
const BAG: Guid = guid(0x2205_5fb2, 0x8b64, 0x4d85, [0xb0, 0x3f, 0x67, 0x4c, 0x4a, 0x1f, 0x2e, 0x5f]);
const PROPERTY_BAG: Guid = guid(0x22f5_5882, 0x280b, 0x11d0, [0xa8, 0xa9, 0, 0xa0, 0xc9, 0x0c, 0x20, 0x04]);
const TOO_MANY_LINES: u32 = 0x8898_2f46;

#[derive(Default)]
struct Draft {
    is_ready: bool,
    size: Option<[u32; 2]>,
    density: [f64; 2],
    format: Option<&'static format::Format>,
    data: Vec<u8>,
    is_done: bool,
}
pub struct Encoder {
    codec: &'static Codec,
    stream: Mutex<Option<Held>>,
    draft: Mutex<Option<Arc<Mutex<Draft>>>>,
    is_done: Mutex<bool>,
}
kind!(Encoder, [ENCODER], 13, [begin, container, about, com::refuse::<3>, colors, no_picture::<Encoder>, no_picture::<Encoder>, new_frame, commit, no_about::<Encoder>]);
pub fn new(codec: &'static Codec) -> Ref<Encoder> {
    Ref::new(Encoder { codec, stream: Mutex::new(None), draft: Mutex::new(None), is_done: Mutex::new(false) })
}
unsafe extern "system" fn begin(this: This<Encoder>, stream: *mut (), _cache: u32) -> u32 {
    if stream.is_null() {
        return INVALID;
    }
    let mut place = (*this).inner.stream.lock();
    if place.is_some() {
        return WRONG_STATE;
    }
    *place = Some(Held::new(stream));
    OK
}
unsafe extern "system" fn container(this: This<Encoder>, result: *mut Guid) -> u32 {
    put(result, (*this).inner.codec.container)
}
unsafe extern "system" fn about(this: This<Encoder>, result: *mut *mut ()) -> u32 {
    if result.is_null() { INVALID } else { info::encoder((*this).inner.codec).give(result) }
}
/// Farbtafeln braucht keines der Formate, in denen wir schreiben.
unsafe extern "system" fn colors(_: This<Encoder>, _palette: *mut ()) -> u32 {
    UNSUPPORTED
}
unsafe extern "system" fn no_picture<T: Kind>(_: This<T>, _picture: *mut ()) -> u32 {
    UNSUPPORTED
}
unsafe extern "system" fn no_about<T: Kind>(_: This<T>, result: *mut *mut ()) -> u32 {
    if !result.is_null() {
        result.write(core::ptr::null_mut());
    }
    UNSUPPORTED
}
unsafe extern "system" fn new_frame(this: This<Encoder>, result: *mut *mut (), options: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    if (*this).inner.stream.lock().is_none() {
        return NOT_READY;
    }
    let mut draft = (*this).inner.draft.lock();
    if draft.is_some() {
        return UNSUPPORTED;
    }
    let new = Arc::new(Mutex::new(Draft { density: [96.0; 2], ..Default::default() }));
    *draft = Some(new.clone());
    if !options.is_null() {
        Ref::new(Options).give(options);
    }
    Ref::new(Frame { draft: new, is_png: (*this).inner.codec.short == "png" }).give(result)
}
fn bmp(draft: &Draft, [width, height]: [u32; 2], bits: u32) -> Vec<u8> {
    let row = (width * bits / 8) as usize;
    let stride = row.next_multiple_of(4);
    let bytes = (stride * height as usize) as u32;
    let mut file = Vec::from(*b"BM");
    let metric = draft.density.map(|value| (value / 0.0254 + 0.5) as u32);
    for value in [54 + bytes, 0, 54, 40, width, height, 1 | bits << 16, 0, bytes, metric[0], metric[1], 0, 0] {
        file.extend(value.to_le_bytes());
    }
    for line in draft.data.chunks_exact(row).rev() {
        file.extend_from_slice(line);
        file.resize(file.len() + stride - row, 0);
    }
    file
}
unsafe extern "system" fn commit(this: This<Encoder>) -> u32 {
    let own = &(*this).inner;
    let (Some(stream), Some(draft)) = (own.stream.lock().clone(), own.draft.lock().clone()) else { return NOT_READY };
    let mut is_done = own.is_done.lock();
    if *is_done {
        return WRONG_STATE;
    }
    let draft = draft.lock();
    let (true, Some(size), Some(format)) = (draft.is_done, draft.size, draft.format) else { return NOT_READY };
    let file = if own.codec.short == "png" {
        let pixels: Vec<u32> = draft.data.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]])).collect();
        bilder::write::png(size[0], size[1], &pixels, draft.density.map(|value| (value / 0.0254) as u32))
    } else {
        bmp(&draft, size, format.bits)
    };
    *is_done = true;
    answer(stream::write_all(&stream, &file))
}

struct Frame {
    draft: Arc<Mutex<Draft>>,
    is_png: bool,
}
kind!(Frame, [FRAME], 14, [prepare, set_size, set_density, set_format, com::refuse::<3>, frame_colors, no_picture::<Frame>, write_lines, write_source, finish, no_about::<Frame>]);
unsafe fn change(this: This<Frame>, how: impl FnOnce(&mut Draft) -> Result<(), u32>) -> u32 {
    let mut draft = (*this).inner.draft.lock();
    if !draft.is_ready {
        return NOT_READY;
    }
    if draft.is_done {
        return WRONG_STATE;
    }
    answer(how(&mut draft))
}
unsafe extern "system" fn prepare(this: This<Frame>, _options: *mut ()) -> u32 {
    let mut draft = (*this).inner.draft.lock();
    if draft.is_ready {
        return WRONG_STATE;
    }
    draft.is_ready = true;
    OK
}
unsafe extern "system" fn set_size(this: This<Frame>, width: u32, height: u32) -> u32 {
    change(this, |draft| {
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > (MOST_BYTES / 4) as u64 {
            return Err(INVALID);
        }
        draft.size = Some([width, height]);
        Ok(())
    })
}
unsafe extern "system" fn set_density(this: This<Frame>, x: f64, y: f64) -> u32 {
    change(this, |draft| {
        draft.density = [x, y];
        Ok(())
    })
}
unsafe extern "system" fn set_format(this: This<Frame>, format: *mut Guid) -> u32 {
    if format.is_null() {
        return INVALID;
    }
    let is_png = (*this).inner.is_png;
    change(this, |draft| {
        // Was wir so nicht schreiben, kommt als das nächste zurück, das alles behält.
        let chosen = match *format {
            wanted if !is_png && [BGR, BGR32, BGRA].contains(&wanted) => wanted,
            _ => BGRA,
        };
        draft.format = Some(format::find(&chosen)?);
        format.write(chosen);
        Ok(())
    })
}
unsafe extern "system" fn frame_colors(_: This<Frame>, _palette: *mut ()) -> u32 {
    UNSUPPORTED
}
unsafe extern "system" fn write_lines(this: This<Frame>, lines: u32, stride: u32, room: u32, data: *const u8) -> u32 {
    change(this, |draft| {
        let (Some([width, height]), Some(format)) = (draft.size, draft.format) else { return Err(NOT_READY) };
        let (row, stride) = (format.row(width), stride as usize);
        if data.is_null() || lines == 0 || stride < row {
            return Err(INVALID);
        }
        if (lines as usize - 1) * stride + row > room as usize {
            return Err(BUFFER);
        }
        if draft.data.len() / row + lines as usize > height as usize {
            return Err(TOO_MANY_LINES);
        }
        (0..lines as usize).for_each(|y| draft.data.extend_from_slice(core::slice::from_raw_parts(data.add(y * stride), row)));
        Ok(())
    })
}
unsafe extern "system" fn write_source(this: This<Frame>, source: *mut (), area: *const Area) -> u32 {
    change(this, |draft| {
        let bitmap = Bitmap::of(source, (!area.is_null()).then(|| area.read()))?;
        let size = bitmap.size()?;
        if *draft.size.get_or_insert(size) != size {
            return Err(0x8898_2f49); // Der Ausschnitt passt nicht zur Größe.
        }
        if draft.format.is_none() {
            draft.format = Some(format::find(&BGRA)?);
        }
        let Some(format) = draft.format else { return Err(NOT_READY) };
        draft.data = Any::new(bitmap.raw())?.whole(&format.id)?;
        Ok(())
    })
}
unsafe extern "system" fn finish(this: This<Frame>) -> u32 {
    change(this, |draft| {
        let (Some([width, height]), Some(format)) = (draft.size, draft.format) else { return Err(NOT_READY) };
        if draft.data.len() != format.row(width) * height as usize {
            return Err(NOT_READY);
        }
        draft.is_done = true;
        Ok(())
    })
}

/// Einstellungen des Schreibers (`IPropertyBag2`). Was wir nicht können, lehnt er ab.
struct Options;
kind!(Options, [BAG, PROPERTY_BAG], 8, [com::refuse::<6>, write_options, count_options, com::refuse::<5>, com::refuse::<5>]);
/// PROPBAG2
#[repr(C)]
struct Option2 {
    kind: u32,
    variant: u16,
    clipboard: u16,
    hint: u32,
    name: *const u16,
    class: Guid,
}
/// VARIANT, soweit er hier vorkommt
#[repr(C)]
struct Variant {
    kind: u16,
    spare: [u16; 3],
    value: [nt::Word; 2],
}
unsafe extern "system" fn write_options(_: This<Options>, count: u32, names: *const Option2, values: *const Variant) -> u32 {
    if names.is_null() || values.is_null() {
        return INVALID;
    }
    for i in 0..count as usize {
        let (name, value) = (&*names.add(i), &*values.add(i));
        if name.name.is_null() {
            return INVALID;
        }
        // Der Filter ändert nur, wie klein die Datei wird. Verschränkt schreiben wir nicht.
        match &*text(name.name) {
            "FilterOption" => {}
            "InterlaceOption" | "EnableV5Header32bppBGRA" if value.value[0] as u16 == 0 => {}
            _ => return UNSUPPORTED,
        }
    }
    OK
}
unsafe extern "system" fn count_options(_: This<Options>, result: *mut u32) -> u32 {
    put(result, 2)
}
