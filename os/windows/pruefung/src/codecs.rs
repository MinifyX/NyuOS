// SPDX-License-Identifier: GPL-2.0-or-later
//! `windowscodecs`: Farben umrechnen, Farbtafeln, Dateien lesen und schreiben, Angaben in GIF. Läuft genauso auf echtem Windows, `codecs.txt`
//! ist von dort. Die kleinen Bilder unten sind selbst gemacht.
use alloc::{format, string::String, vec, vec::Vec};
use com::{guid, object::Held, Guid};
use core::ptr::{null, null_mut};
use nt::Word;

type Object = *mut ();
type Make = *mut *mut ();
#[bridge::import]
#[link(name = "windowscodecs", kind = "raw-dylib")]
extern "system" {
    fn WICCreateImagingFactory_Proxy(version: u32, result: Make) -> u32;
    fn WICConvertBitmapSource(format: *const Guid, source: Object, result: Make) -> u32;
    fn IWICBitmapSource_GetSize_Proxy(source: Object, width: *mut u32, height: *mut u32) -> u32;
    fn IWICPalette_InitializePredefined_Proxy(palette: Object, kind: u32, clear: i32) -> u32;
    fn IWICPalette_GetColors_Proxy(palette: Object, room: u32, colors: *mut u32, count: *mut u32) -> u32;
    fn WICMapGuidToShortName(id: *const Guid, room: u32, buffer: *mut u16, count: *mut u32) -> u32;
    fn WICMapShortNameToGuid(name: *const u16, id: *mut Guid) -> u32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoUninitialize();
    fn CoCreateInstance(class: *const Guid, outer: u64, context: u32, interface: *const Guid, result: *mut u64) -> u32;
}
const IMAGING: Guid = guid(0xcaca_f262, 0x9370, 0x4615, [0xa1, 0x3b, 0x9f, 0x55, 0x39, 0xda, 0x4c, 0x0a]);
const FACTORY: Guid = guid(0xec5e_c8a9, 0xc395, 0x4314, [0x9c, 0x77, 0x54, 0xd7, 0xa9, 0x35, 0xff, 0x70]);
const READER: Guid = guid(0x3098_9668, 0xe1c9, 0x4597, [0xb3, 0x95, 0x45, 0x8e, 0xed, 0xb8, 0x08, 0xdf]);
const BMP: Guid = guid(0x0af1_d87e, 0xfcfe, 0x4188, [0xbd, 0xeb, 0xa7, 0x90, 0x64, 0x71, 0xcb, 0xe3]);
const PNG: Guid = guid(0x1b7c_faf4, 0x713f, 0x473c, [0xbb, 0xcd, 0x61, 0x37, 0x42, 0x5f, 0xae, 0xaf]);
const BGRA: u8 = 0xf;
const fn pixels(last: u8) -> Guid {
    guid(0x6fdd_c324, 0x4e03, 0x4bfe, [0xb1, 0x85, 0x3d, 0x77, 0x76, 0x8d, 0xc9, last])
}
const GIF_FILE: &[u8] = b"GIF89a\x04\x00\x03\x00\xf1\x02\x00\xff\x00\x00\x00\xff\x00\x00\x00\xff\x09\x08\x07!\xff\x0bNETSCAPE2.0\x03\x01\x05\x00\
    \x00!\xfe\x05Hallo\x00!\xf9\x04\x04\x07\x00\x00\x00,\x00\x00\x00\x00\x04\x00\x03\x00\x00\x02\x08D\xa8qb@\x80\x09\x0b\x00\
    !\xf9\x04\x09\x14\x00\x03\x00,\x01\x00\x01\x00\x02\x00\x02\x00\x81\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x02\
    \x03\xc4\xa8\xb0\x00;";
const NUMBERED: &[u8] = b"\x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x00\x00\x00\x03\x00\x00\x00\x01\x08\x03\x00\x00\x00,>\xe4\x86\x00\x00\x00\
    \x09PLTE\x01\x02\x03\x04\x05\x06\x07\x08\x09%\x85V\xf0\x00\x00\x00\x02tRNS\xff\x80\x08\x0f\xb3j\x00\x00\x00\x0cIDATx\x9c\
    c``d\x02\x00\x00\x08\x00\x046\xe0\xb0\xa6\x00\x00\x00\x00IEND\xaeB`\x82";
const CLEAR: &[u8] = b"\x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x00\x00\x00\x02\x00\x00\x00\x01\x08\x06\x00\x00\x00\xf4\x22\x7f\x8a\x00\x00\
    \x00\x11IDATx\x9cc`dbfaec\xe7\x00\x00\x00\x81\x00%\x98u\xd0\x9f\x00\x00\x00\x00IEND\xaeB`\x82";
const PLAIN: &[u8] = b"\x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x00\x00\x00\x02\x00\x00\x00\x01\x08\x02\x00\x00\x00{@\xe8\xdd\x00\x00\x00\
    \x09pHYs\x00\x00\x16%\x00\x00\x0b\x13\x01\xd4\xb0\x85\xa6\x00\x00\x00\x0fIDATx\x9cc`dbfae\x03\x00\x00?\x00\x16!\xba\xd4T\
    \x00\x00\x00\x00IEND\xaeB`\x82";
const GRAY: &[u8] = b"\x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x00\x00\x00\x02\x00\x00\x00\x01\x08\x00\x00\x00\x00\xd1I V\x00\x00\x00\x0bID\
    ATx\x9cc`<\x01\x00\x00\xcd\x00\xca\x00\x03\xcaw\x00\x00\x00\x00IEND\xaeB`\x82";
const BLUE_FIRST: &[u8] = b"BMF\x00\x00\x00\x00\x00\x00\x006\x00\x00\x00(\x00\x00\x00\x03\x00\x00\x00\x01\x00\x00\x00\x01\x00\x18\x00\x00\x00\x00\
    \x00\x0c\x00\x00\x00\xc4\x0e\x00\x00\x88\x1d\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01\x02\x03\x04\x05\x06\x07\x08\
    \x00\x00\x00";
const WIDE: &[u8] = b"BM>\x00\x00\x00\x00\x00\x00\x006\x00\x00\x00(\x00\x00\x00\x02\x00\x00\x00\x01\x00\x00\x00\x01\x00 \x00\x00\x00\x00\x00\
    \x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01\x02\x03\x04\x05\x06\x07";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
/// Ruft `make` mit einem Platz für das neue Objekt auf.
unsafe fn made(make: impl FnOnce(Make) -> u32) -> Result<Held, u32> {
    let mut object = null_mut();
    match make(&mut object) {
        0 => Ok(Held::taken(object)),
        error => Err(error),
    }
}
fn code<T>(result: &Result<T, u32>) -> u32 {
    result.as_ref().err().copied().unwrap_or(0)
}
unsafe fn simple(object: &Held, number: usize) -> Result<Held, u32> {
    made(|result| object.method::<unsafe extern "system" fn(Object, Make) -> u32>(number)(object.raw(), result))
}
/// Format als letzte Zahl, Größe und alle Punkte
unsafe fn shown(source: &Held) -> String {
    let (mut id, mut width, mut height) = ([0u8; 16], 0, 0);
    let mut status = source.method::<unsafe extern "system" fn(Object, *mut Guid) -> u32>(4)(source.raw(), &mut id);
    status |= IWICBitmapSource_GetSize_Proxy(source.raw(), &mut width, &mut height);
    let bits = match id[15] { 1 | 5 => 1, 2 | 6 => 2, 3 | 7 => 4, 4 | 8 => 8, 9..=0xb => 16, 0xc | 0xd => 24, 0xe..=0x11 | 0x14 => 32, 0x15 => 48, _ => 64 };
    let stride = (width * bits).div_ceil(8);
    let mut all = vec![0u8; (stride * height) as usize];
    status |= source.method::<unsafe extern "system" fn(Object, *const [i32; 4], u32, u32, *mut u8) -> u32>(7)(source.raw(), null(), stride, all.len() as u32, all.as_mut_ptr());
    format!("{status:x} {:02x} {width}x{height} {}", id[15], hex(&all))
}
unsafe fn bitmap(factory: &Held, format: u8, size: [u32; 2], stride: u32, data: &[u8]) -> Result<Held, u32> {
    type Copy = unsafe extern "system" fn(Object, u32, u32, *const Guid, u32, u32, *const u8, Make) -> u32;
    made(|result| factory.method::<Copy>(20)(factory.raw(), size[0], size[1], &pixels(format), stride, data.len() as u32, data.as_ptr(), result))
}
unsafe fn memory(factory: &Held, start: *mut u8, count: usize) -> Result<Held, u32> {
    let stream = simple(factory, 14)?;
    match stream.method::<unsafe extern "system" fn(Object, *mut u8, u32) -> u32>(16)(stream.raw(), start, count as u32) {
        0 => Ok(stream),
        error => Err(error),
    }
}
unsafe fn decoder(factory: &Held, file: &[u8]) -> Result<Held, u32> {
    let stream = memory(factory, file.as_ptr().cast_mut(), file.len())?;
    made(|result| factory.method::<unsafe extern "system" fn(Object, Object, *const Guid, u32, Make) -> u32>(4)(factory.raw(), stream.raw(), null(), 0, result))
}
unsafe fn frame(decoder: &Held, index: u32) -> Result<Held, u32> {
    made(|result| decoder.method::<unsafe extern "system" fn(Object, u32, Make) -> u32>(13)(decoder.raw(), index, result))
}
unsafe fn colors(factory: &Held, source: &Held, number: usize) -> String {
    let Ok(palette) = simple(factory, 9) else { return String::from("keine") };
    let status = source.method::<unsafe extern "system" fn(Object, Object) -> u32>(number)(source.raw(), palette.raw());
    let (mut all, mut count) = ([0u32; 256], 0);
    IWICPalette_GetColors_Proxy(palette.raw(), 256, all.as_mut_ptr(), &mut count);
    format!("{status:x} {:x?}", &all[..count as usize])
}

unsafe fn converted(factory: &Held, out: &mut String) -> Result<(), u32> {
    let points = [0xffff_0000u32, 0xff00_ff00, 0xff00_00ff, 0xffff_ffff, 0x80ff_8040, 0x0012_3456, 0xff80_8080, 0x4010_2030];
    let bytes: Vec<u8> = points.iter().flat_map(|point| point.to_le_bytes()).collect();
    let source = bitmap(factory, BGRA, [8, 1], 32, &bytes)?;
    // Grau mit 16 Bit fehlt: Da rechnen wir genauer als Windows, das bis zu zwei von 65535 danebenliegt.
    for last in [5, 6, 7, 8, 9, 0xa, 0xc, 0xd, 0xe, 0x10, 0x14, 0x15, 0x16, 0x17] {
        let new = made(|result| WICConvertBitmapSource(&pixels(last), source.raw(), result))?;
        *out += &format!("aus BGRA: {}\n", shown(&new));
    }
    for (last, stride, data) in [(0x10, 32, &bytes[..]), (0xe, 32, &bytes), (0xa, 16, &bytes[..16]), (9, 16, &bytes[..16]), (8, 8, &bytes[8..16]), (5, 1, &[0xa5]), (0x16, 64, &[bytes.clone(), bytes.clone()].concat())] {
        let source = bitmap(factory, last, [8, 1], stride, data)?;
        let new = made(|result| WICConvertBitmapSource(&pixels(BGRA), source.raw(), result))?;
        *out += &format!("aus {last:02x}: {}\n", shown(&new));
    }
    // Mit fester Farbtafel, halb durchsichtig zählt je nach Schwelle
    type Begin = unsafe extern "system" fn(Object, Object, *const Guid, u32, Object, f64, u32) -> u32;
    let palette = simple(factory, 9)?;
    IWICPalette_InitializePredefined_Proxy(palette.raw(), 3, 1);
    for (last, threshold) in [(4, 0.0), (4, 40.0), (4, 60.0)] {
        let new = simple(factory, 10)?;
        let status = new.method::<Begin>(8)(new.raw(), source.raw(), &pixels(last), 0, palette.raw(), threshold, 0);
        *out += &format!("mit Farbtafel {status:x}: {}\n", shown(&new));
    }
    let new = simple(factory, 10)?;
    *out += &format!("unbekanntes Format: {:x}\n", new.method::<Begin>(8)(new.raw(), source.raw(), &[1; 16], 0, null_mut(), 0.0, 0));
    *out += &format!("noch leer: {:x}\n", IWICBitmapSource_GetSize_Proxy(new.raw(), &mut 0, &mut 0));
    Ok(())
}
unsafe fn palettes(factory: &Held, out: &mut String) -> Result<(), u32> {
    for kind in 2..=12 {
        for clear in [0, 1] {
            let palette = simple(factory, 9)?;
            let status = IWICPalette_InitializePredefined_Proxy(palette.raw(), kind, clear);
            let (mut all, mut count) = ([0u32; 256], 0);
            IWICPalette_GetColors_Proxy(palette.raw(), 256, all.as_mut_ptr(), &mut count);
            let all = &all[..count as usize];
            let sum = all.iter().fold(0u32, |sum, color| sum.wrapping_mul(31).wrapping_add(*color));
            let flag = |number| {
                let mut is = 0;
                palette.method::<unsafe extern "system" fn(Object, *mut i32) -> u32>(number)(palette.raw(), &mut is);
                is
            };
            *out += &format!("Farbtafel {kind} {clear}: {status:x} {count} {sum:08x} {:08x?} {} {} {}\n", &all[count as usize - 2..], flag(10), flag(11), flag(12));
        }
    }
    let palette = simple(factory, 9)?;
    *out += &format!("leere Farbtafel: {:x}\n", IWICPalette_GetColors_Proxy(palette.raw(), 1, &mut 0, &mut 0));
    Ok(())
}
unsafe fn shaped(factory: &Held, out: &mut String) -> Result<(), u32> {
    let source = bitmap(factory, 8, [3, 2], 3, &[1, 2, 3, 4, 5, 6])?;
    for how in [0, 1, 2, 3, 8, 16, 9, 17, 11] {
        let new = simple(factory, 13)?;
        let status = new.method::<unsafe extern "system" fn(Object, Object, u32) -> u32>(8)(new.raw(), source.raw(), how);
        *out += &format!("gedreht {how} {status:x}: {}\n", shown(&new));
    }
    for area in [[1, 0, 2, 2], [0, 1, 3, 1], [2, 0, 2, 1]] {
        let new = simple(factory, 12)?;
        let status = new.method::<unsafe extern "system" fn(Object, Object, *const [i32; 4]) -> u32>(8)(new.raw(), source.raw(), &area);
        *out += &if status == 0 { format!("Ausschnitt: {}\n", shown(&new)) } else { format!("Ausschnitt: {status:x}\n") };
    }
    let new = simple(factory, 11)?;
    let status = new.method::<unsafe extern "system" fn(Object, Object, u32, u32, u32) -> u32>(8)(new.raw(), source.raw(), 6, 4, 0);
    *out += &format!("doppelt {status:x}: {}\n", shown(&new));
    let mut row = [0u8; 3];
    let copy = |stride, room, row: *mut u8| source.method::<unsafe extern "system" fn(Object, *const [i32; 4], u32, u32, *mut u8) -> u32>(7)(source.raw(), null(), stride, room, row);
    *out += &format!("zu wenig Platz: {:x} {:x}\n", copy(3, 3, row.as_mut_ptr()), copy(2, 6, row.as_mut_ptr()));
    // Schreiben geht nur allein.
    let bitmap = made(|result| factory.method::<unsafe extern "system" fn(Object, Object, u32, Make) -> u32>(18)(factory.raw(), source.raw(), 2, result))?;
    let lock = |flags| made(|result| bitmap.method::<unsafe extern "system" fn(Object, *const [i32; 4], u32, Make) -> u32>(8)(bitmap.raw(), &[1, 1, 2, 1], flags, result));
    let first = lock(3)?;
    let (mut room, mut data, mut stride) = (0, null_mut::<u8>(), 0);
    first.method::<unsafe extern "system" fn(Object, *mut u32) -> u32>(4)(first.raw(), &mut stride);
    first.method::<unsafe extern "system" fn(Object, *mut u32, *mut *mut u8) -> u32>(5)(first.raw(), &mut room, &mut data);
    *out += &format!("gesperrt: {room} {stride} {} zweimal {:x}\n", *data, code(&lock(1)));
    *data = 99;
    drop(first);
    *out += &format!("geändert: {}\n", shown(&bitmap));
    Ok(())
}
unsafe fn files(factory: &Held, out: &mut String) -> Result<(), u32> {
    for (name, file) in [("numeriert", NUMBERED), ("durchsichtig", CLEAR), ("farbig", PLAIN), ("grau", GRAY), ("BMP 24", BLUE_FIRST), ("BMP 32", WIDE), ("GIF", GIF_FILE)] {
        let decoder = decoder(factory, file)?;
        let mut count = 0;
        decoder.method::<unsafe extern "system" fn(Object, *mut u32) -> u32>(12)(decoder.raw(), &mut count);
        for i in 0..count {
            let picture = frame(&decoder, i)?;
            let (mut x, mut y) = (0.0, 0.0);
            picture.method::<unsafe extern "system" fn(Object, *mut f64, *mut f64) -> u32>(5)(picture.raw(), &mut x, &mut y);
            *out += &format!("{name} {i}/{count}: {} {x:.3} {y:.3}\n  Farben {}\n", shown(&picture), colors(factory, &picture, 6));
        }
        *out += &format!("  zu viel {:x}, Vorschau {:x}, Farben {}\n", code(&frame(&decoder, count)), code(&simple(&decoder, 9)), colors(factory, &decoder, 7));
    }
    *out += &format!("kein Bild: {:x}\n", code(&decoder(factory, b"Das ist kein Bild, sondern Text.")));
    Ok(())
}
unsafe fn wide(place: *const u16) -> String {
    let count = (0..).take_while(|&i| *place.add(i) != 0).count();
    String::from_utf16_lossy(core::slice::from_raw_parts(place, count))
}
/// Alle Angaben unter einem Leser, Äste eingerückt
unsafe fn listed(reader: &Held, depth: usize, out: &mut String) -> Result<(), u32> {
    let (mut place, mut length, mut id) = ([0u16; 64], 0, [0; 16]);
    reader.method::<unsafe extern "system" fn(Object, *mut Guid) -> u32>(3)(reader.raw(), &mut id);
    let status = reader.method::<unsafe extern "system" fn(Object, u32, *mut u16, *mut u32) -> u32>(4)(reader.raw(), 64, place.as_mut_ptr(), &mut length);
    *out += &format!("{:1$}Ort {status:x} {2} {length} {3}\n", "", 2 * depth, wide(place.as_ptr()), hex(&id[..4]));
    let names = simple(reader, 6)?;
    loop {
        let (mut name, mut count) = (null_mut::<u16>(), 0);
        if names.method::<unsafe extern "system" fn(Object, u32, *mut *mut u16, *mut u32) -> u32>(3)(names.raw(), 1, &mut name, &mut count) != 0 {
            return Ok(());
        }
        let mut value: [Word; 6] = [0; 6];
        let place: *mut u16 = value.as_mut_ptr().cast();
        let status = reader.method::<unsafe extern "system" fn(Object, *const u16, *mut u16) -> u32>(5)(reader.raw(), name, place);
        let content: *const Word = place.cast::<u8>().add(8).cast();
        let text = match *place {
            11 => format!("{}", *content.cast::<u16>()),
            17 => format!("{}", *content.cast::<u8>()),
            18 => format!("{}", *content.cast::<u16>()),
            30 => core::ffi::CStr::from_ptr(*content as *const _).to_string_lossy().into_owned(),
            0x1011 => hex(core::slice::from_raw_parts(*content.add(1) as *const u8, *content.cast::<u32>() as usize)),
            _ => String::new(),
        };
        *out += &format!("{:1$}{2} {status:x} {3:x} {text}\n", "", 2 * depth, wide(name), *place);
        if *place == 13 {
            let branch = Held::taken(*content as Object);
            let branch = made(|result| branch.method::<unsafe extern "system" fn(Object, *const Guid, Make) -> u32>(0)(branch.raw(), &READER, result))?;
            listed(&branch, depth + 1, out)?;
        }
    }
}
unsafe fn notes(factory: &Held, out: &mut String) -> Result<(), u32> {
    let decoder = decoder(factory, GIF_FILE)?;
    listed(&simple(&decoder, 8)?, 0, out)?;
    for i in 0..2 {
        listed(&simple(&frame(&decoder, i)?, 8)?, 0, out)?;
    }
    let reader = simple(&frame(&decoder, 1)?, 8)?;
    for name in ["/grctlext/Delay", "/GRCTLEXT/delay", "/grctlext/Nichts", "/nichts", "grctlext", "/[0]imgdesc/Left", "/[1]imgdesc/Left"] {
        let mut value: [u64; 3] = [0; 3];
        let status = reader.method::<unsafe extern "system" fn(Object, *const u16, *mut u64) -> u32>(5)(reader.raw(), crate::wide(name).as_ptr(), value.as_mut_ptr());
        *out += &format!("gefragt {name}: {status:x} {:x} {}\n", value[0] as u16, value[1] as u16);
    }
    let about = simple(&decoder, 6)?;
    let mut texts = Vec::new();
    for number in [10, 16, 17] {
        let (mut text, mut length) = ([0u16; 64], 0);
        about.method::<unsafe extern "system" fn(Object, u32, *mut u16, *mut u32) -> u32>(number)(about.raw(), 64, text.as_mut_ptr(), &mut length);
        texts.push(format!("{} {length}", wide(text.as_ptr())));
    }
    *out += &format!("Leser: {texts:?}\n");
    Ok(())
}
/// Schreibt ein Bild und liest es wieder. Die Dateien selbst dürfen sich unterscheiden.
unsafe fn written(factory: &Held, out: &mut String) -> Result<(), u32> {
    let points: Vec<u8> = (0..24).map(|i| i * 10 + 3).collect();
    for (container, last) in [(&PNG, BGRA), (&BMP, 0xc)] {
        let mut file = vec![0u8; 4096];
        let stream = memory(factory, file.as_mut_ptr(), file.len())?;
        let encoder = made(|result| factory.method::<unsafe extern "system" fn(Object, *const Guid, *const Guid, Make) -> u32>(8)(factory.raw(), container, null(), result))?;
        let mut all = vec![encoder.method::<unsafe extern "system" fn(Object, Object, u32) -> u32>(3)(encoder.raw(), stream.raw(), 2)];
        let picture = made(|result| encoder.method::<unsafe extern "system" fn(Object, Make, Make) -> u32>(10)(encoder.raw(), result, null_mut()))?;
        let number = |number: usize| picture.method::<unsafe extern "system" fn(Object) -> u32>(number)(picture.raw());
        let mut format = pixels(last);
        all.push(picture.method::<unsafe extern "system" fn(Object, Object) -> u32>(3)(picture.raw(), null_mut()));
        all.push(picture.method::<unsafe extern "system" fn(Object, u32, u32) -> u32>(4)(picture.raw(), 2, 3));
        all.push(picture.method::<unsafe extern "system" fn(Object, f64, f64) -> u32>(5)(picture.raw(), 144.0, 72.0));
        all.push(picture.method::<unsafe extern "system" fn(Object, *mut Guid) -> u32>(6)(picture.raw(), &mut format));
        let stride = if last == BGRA { 8 } else { 6 };
        let lines = |lines: u32, data: &[u8]| picture.method::<unsafe extern "system" fn(Object, u32, u32, u32, *const u8) -> u32>(10)(picture.raw(), lines, stride, data.len() as u32, data.as_ptr());
        all.push(lines(2, &points[..2 * stride as usize]));
        all.push(lines(1, &points[2 * stride as usize..3 * stride as usize]));
        all.push(number(12));
        all.push(encoder.method::<unsafe extern "system" fn(Object) -> u32>(11)(encoder.raw()));
        drop((picture, encoder, stream));
        let again = frame(&decoder(factory, &file)?, 0)?;
        let (mut x, mut y) = (0.0, 0.0);
        again.method::<unsafe extern "system" fn(Object, *mut f64, *mut f64) -> u32>(5)(again.raw(), &mut x, &mut y);
        *out += &format!("geschrieben {all:x?} {:02x}: {} {x:.2} {y:.2}\n", format[15], shown(&again));
    }
    Ok(())
}

pub fn run() -> String {
    let mut out = String::new();
    unsafe {
        CoInitializeEx(0, 0);
        let mut object = 0;
        let status = CoCreateInstance(&IMAGING, 0, 1, &FACTORY, &mut object);
        out += &format!("über COM: {status:x}\n");
        if status == 0 {
            com::release(object);
        }
        out += &format!("falsche Fassung: {:x}\n", code(&made(|result| WICCreateImagingFactory_Proxy(1, result))));
        match made(|result| WICCreateImagingFactory_Proxy(0x236, result)) {
            Ok(factory) => {
                for part in [converted, palettes, shaped, files, notes, written] {
                    if let Err(error) = part(&factory, &mut out) {
                        out += &format!("abgebrochen: {error:x}\n");
                    }
                }
            }
            Err(error) => out += &format!("kein Einstieg: {error:x}\n"),
        }
        let (mut name, mut count, mut id) = ([0u16; 8], 0, [0; 16]);
        let status = WICMapGuidToShortName(&PNG, 8, name.as_mut_ptr(), &mut count);
        out += &format!("kurzer Name: {status:x} {} {count}, zurück {:x} {}, unbekannt {:x}\n", wide(name.as_ptr()),
            WICMapShortNameToGuid(crate::wide("BMP").as_ptr(), &mut id), id == BMP, WICMapShortNameToGuid(crate::wide("quatsch").as_ptr(), &mut id));
        CoUninitialize();
    }
    out
}
