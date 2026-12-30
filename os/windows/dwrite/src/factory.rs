// SPDX-License-Identifier: GPL-2.0-or-later
//! `IDWriteFactory`: Hier fängt alles an.
use crate::{analysis::Analyzer, format::{self, Format, Typography}, gdi, layout::{Layout, Sign}, face::{Face, Run}, fallback::Fallback, file::File, fonts::Collection, picture::{Params, Picture, Wish}, sets::*};
use com::{kind, object::{Held, Ref, This}};
use alloc::vec::Vec;
use client::Mutex;
use com::{guid, Guid, INVALID, OK};
use core::ptr::null_mut;

const FACTORY: Guid = guid(0xb859_ee5a, 0xd838, 0x4b5b, [0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48]);
const FACTORY_1: Guid = guid(0x3057_2f99, 0xdac6, 0x41db, [0xa1, 0x6e, 0x04, 0x86, 0x30, 0x7e, 0x60, 0x6a]);
const FACTORY_2: Guid = guid(0x0439_fc60, 0xca44, 0x4994, [0x8d, 0xee, 0x3a, 0x9a, 0xf7, 0xb7, 0x32, 0xec]);
const FACTORY_3: Guid = guid(0x9a1b_41c3, 0xd3bb, 0x466a, [0x87, 0xfc, 0xfe, 0x67, 0x55, 0x6a, 0x3b, 0x65]);
const ALREADY_REGISTERED: u32 = 0x8898_5006;
const NO_COLOR: u32 = 0x8898_500c;
/// Mehr Schriften hat keine eigene Sammlung.
const MOST: usize = 4096;

struct Loaders(Mutex<Vec<Held>>);
impl Loaders {
    unsafe fn add(&self, loader: *mut ()) -> u32 {
        if loader.is_null() {
            return INVALID;
        }
        // Fremdes nie aufrufen, solange die Sperre gilt. Deshalb erst binden und die übrige Bindung danach lösen.
        let new = Held::new(loader);
        let refused = {
            let mut all = self.0.lock();
            if all.iter().any(|one| one.raw() == loader) { Some(new) } else { all.push(new); None }
        };
        if refused.is_some() { ALREADY_REGISTERED } else { OK }
    }
    unsafe fn remove(&self, loader: *mut ()) -> u32 {
        let old = {
            let mut all = self.0.lock();
            all.iter().position(|one| one.raw() == loader).map(|at| all.swap_remove(at))
        };
        if old.is_some() { OK } else { INVALID }
    }
    fn has(&self, loader: *mut ()) -> bool {
        self.0.lock().iter().any(|one| one.raw() == loader)
    }
}
pub struct Factory {
    files: Loaders,
    collections: Loaders,
    system: Mutex<Option<Ref<Collection>>>,
}
impl Default for Factory {
    fn default() -> Self {
        Factory { files: Loaders(Mutex::new(Vec::new())), collections: Loaders(Mutex::new(Vec::new())), system: Mutex::new(None) }
    }
}
// Eigene Listen für den Ersatz fehlender Zeichen gibt es noch nicht.
kind!(Factory, [FACTORY, FACTORY_1, FACTORY_2, FACTORY_3], 40, [system_collection, own_collection, add_collections, remove_collections, file_reference, own_file, font_face,
    params, params_of_monitor, own_params, add_files, remove_files, text_format, typography, interop, text_layout, gdi_layout,
    ellipsis, analyzer, substitution, analysis,
    private_collection, own_params_1,
    system_fallback, none_2, no_colors, own_params_2, analysis_2,
    analysis_2, own_params_2, reference_to_file, reference_to_path, system_set, builder, collection_of_set, system_collection_3, queue]);

/// Für Methoden, die es nicht gibt. Der letzte Wert nähme sonst das fertige Objekt auf. Die Zahl im Namen sind alle Werte samt Objekt, sie muss
/// stimmen: Sonst landet die Null in einem fremden Wert, in Firefox war das ein fester Text, und der Tab stürzte ab.
macro_rules! none {
    ($($name:ident($($value:ident)*))*) => { $(
        unsafe extern "system" fn $name($($value: usize,)* result: *mut *mut ()) -> u32 {
            let _ = ($($value,)*);
            if !result.is_null() {
                result.write(null_mut());
            }
            com::NOT_IMPLEMENTED
        }
    )* };
}
none! { none_2(a) }
impl Factory {
    pub unsafe fn fonts(&self, renew: bool) -> Ref<Collection> {
        if let Some(collection) = self.system.lock().clone().filter(|_| !renew) {
            return collection;
        }
        let new = Collection::system();
        let old = self.system.lock().replace(new.clone());
        drop(old);
        new
    }
}
unsafe extern "system" fn system_collection(this: This<Factory>, result: *mut *mut (), renew: i32) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    (*this).inner.fonts(renew != 0).give(result)
}
unsafe extern "system" fn system_fallback(this: This<Factory>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    Ref::new(Fallback((*this).inner.fonts(false))).give(result)
}
/// Zeichen, die sich Benutzer selbst gemalt haben, gibt es nicht.
unsafe extern "system" fn private_collection(_this: This<Factory>, result: *mut *mut (), _renew: i32) -> u32 {
    Collection::of([]).give(result)
}
unsafe extern "system" fn own_collection(this: This<Factory>, loader: *mut (), key: *const u8, size: u32, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    if !(*this).inner.collections.has(loader) {
        return INVALID;
    }
    let mut list = null_mut();
    let open = com::method::<unsafe extern "system" fn(*mut (), This<Factory>, *const u8, u32, *mut *mut ()) -> u32>(loader as u64, 3);
    let status = open(loader, this, key, size, &mut list);
    if (status as i32) < 0 || list.is_null() {
        return if (status as i32) < 0 { status } else { com::FAILED };
    }
    let list = Held::taken(list);
    let mut files = Vec::new();
    while files.len() < MOST {
        let (mut more, mut file) = (0, null_mut());
        let status = list.method::<unsafe extern "system" fn(*mut (), *mut i32) -> u32>(3)(list.raw(), &mut more);
        if (status as i32) < 0 {
            return status;
        }
        if more == 0 {
            break;
        }
        let status = list.method::<unsafe extern "system" fn(*mut (), *mut *mut ()) -> u32>(4)(list.raw(), &mut file);
        if (status as i32) < 0 {
            return status;
        }
        let file = Held::taken(file);
        files.extend(Ref::<File>::known(file.raw()));
    }
    Collection::of(files).give(result)
}
unsafe extern "system" fn add_collections(this: This<Factory>, loader: *mut ()) -> u32 {
    (*this).inner.collections.add(loader)
}
unsafe extern "system" fn remove_collections(this: This<Factory>, loader: *mut ()) -> u32 {
    (*this).inner.collections.remove(loader)
}
unsafe extern "system" fn add_files(this: This<Factory>, loader: *mut ()) -> u32 {
    (*this).inner.files.add(loader)
}
unsafe extern "system" fn remove_files(this: This<Factory>, loader: *mut ()) -> u32 {
    (*this).inner.files.remove(loader)
}
unsafe extern "system" fn file_reference(_this: This<Factory>, path: *const u16, time: *const [u32; 2], result: *mut *mut ()) -> u32 {
    if path.is_null() || result.is_null() {
        return INVALID;
    }
    let time = time.as_ref().map(|&[low, high]| u64::from(high) << 32 | u64::from(low));
    File::at(path, time).give(result)
}
unsafe extern "system" fn own_file(this: This<Factory>, key: *const u8, size: u32, loader: *mut (), result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    let factory = &(*this).inner;
    if key.is_null() && size != 0 || !(factory.files.has(loader) || crate::file::local().raw() == loader) {
        return INVALID;
    }
    let key = if size == 0 { Vec::new() } else { core::slice::from_raw_parts(key, size as usize).to_vec() };
    File::new(Held::new(loader), key).give(result)
}
unsafe extern "system" fn font_face(_this: This<Factory>, kind: u32, count: u32, files: *const *mut (), index: u32, simulations: u32, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    if count != 1 || files.is_null() || simulations > 3 {
        return INVALID;
    }
    let Some(file) = Ref::<File>::known(files.read()) else { return INVALID };
    match Face::open(file, index, simulations) {
        // Die genannte Art muss stimmen. „Unbekannt“ (6) gilt nicht.
        Ok(face) if crate::file::face_kind(&match face.file.data() { Ok(data) => data, Err(status) => return status }) == Some(kind) => face.give(result),
        Ok(_) => crate::file::FILE_FORMAT,
        Err(status) => status,
    }
}
unsafe extern "system" fn params(_this: This<Factory>, result: *mut *mut ()) -> u32 {
    Ref::new(Params::default()).give(result)
}
unsafe extern "system" fn params_of_monitor(this: This<Factory>, _monitor: *mut (), result: *mut *mut ()) -> u32 {
    params(this, result)
}
/// Prüft und übergibt eigene Vorgaben.
unsafe fn checked(params: Params, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    let fine = params.gamma > 0.0 && params.gamma <= 256.0 && params.contrast >= 0.0 && params.gray_contrast >= 0.0 && (0.0..=1.0).contains(&params.level)
        && params.geometry <= 2 && params.mode <= 6 && params.fit <= 2;
    if fine { Ref::new(params).give(result) } else { INVALID }
}
unsafe extern "system" fn own_params(_this: This<Factory>, gamma: f32, contrast: f32, level: f32, geometry: u32, mode: u32, result: *mut *mut ()) -> u32 {
    checked(Params { gamma, contrast, level, geometry, mode, ..Params::default() }, result)
}
unsafe extern "system" fn own_params_1(_this: This<Factory>, gamma: f32, contrast: f32, gray_contrast: f32, level: f32, geometry: u32, mode: u32,
    result: *mut *mut ()) -> u32 {
    checked(Params { gamma, contrast, gray_contrast, level, geometry, mode, fit: 0 }, result)
}
unsafe extern "system" fn own_params_2(_this: This<Factory>, gamma: f32, contrast: f32, gray_contrast: f32, level: f32, geometry: u32, mode: u32, fit: u32,
    result: *mut *mut ()) -> u32 {
    checked(Params { gamma, contrast, gray_contrast, level, geometry, mode, fit }, result)
}
unsafe fn paint(run: *const Run, wish: Wish, result: *mut *mut ()) -> u32 {
    if run.is_null() || result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    match Picture::new(&*run, &wish) {
        Ok(picture) => picture.give(result),
        Err(status) => status,
    }
}
unsafe extern "system" fn analysis(_this: This<Factory>, run: *const Run, scale: f32, matrix: *const [f32; 6], mode: u32, _measuring: u32, x: f32, y: f32,
    result: *mut *mut ()) -> u32 {
    paint(run, Wish { scale, matrix: matrix.as_ref().copied(), mode, gray: false, origin: (x, y) }, result)
}
unsafe extern "system" fn analysis_2(_this: This<Factory>, run: *const Run, matrix: *const [f32; 6], mode: u32, _measuring: u32, _fit: u32, smoothing: u32, x: f32, y: f32,
    result: *mut *mut ()) -> u32 {
    paint(run, Wish { scale: 1.0, matrix: matrix.as_ref().copied(), mode, gray: smoothing == 1, origin: (x, y) }, result)
}
/// Kein Zeichen besteht aus bunten Umrissen. Bilder gibt es über `IDWriteFontFace4`.
unsafe extern "system" fn no_colors(_this: This<Factory>, _x: f32, _y: f32, _run: *const Run, _about: *const (), _measuring: u32, _matrix: *const [f32; 6], _palette: u32,
    result: *mut *mut ()) -> u32 {
    if !result.is_null() {
        result.write(null_mut());
    }
    NO_COLOR
}
unsafe fn give<T: com::object::Kind>(new: Result<Ref<T>, u32>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    match new {
        Ok(new) => new.give(result),
        Err(status) => status,
    }
}
unsafe extern "system" fn text_format(this: This<Factory>, family: *const u16, fonts: *mut (), weight: u32, style: u32, stretch: u32, size: f32, language: *const u16, result: *mut *mut ()) -> u32 {
    give(Format::create(|| (*this).inner.fonts(false), family, fonts, weight, style, stretch, size, language), result)
}
unsafe extern "system" fn typography(_this: This<Factory>, result: *mut *mut ()) -> u32 {
    give(Ok(Ref::new(Typography::default())), result)
}
unsafe extern "system" fn interop(this: This<Factory>, result: *mut *mut ()) -> u32 {
    gdi::interop(&(*this).inner, result)
}
unsafe extern "system" fn text_layout(this: This<Factory>, text: *const u16, length: u32, format: *mut (), width: f32, height: f32, result: *mut *mut ()) -> u32 {
    give(Layout::create((*this).inner.fonts(false), text, length, format, [width, height], None), result)
}
unsafe extern "system" fn gdi_layout(this: This<Factory>, text: *const u16, length: u32, format: *mut (), width: f32, height: f32, scale: f32, _matrix: *const [f32; 6], natural: i32, result: *mut *mut ()) -> u32 {
    if !(scale > 0.0 && scale.is_finite()) {
        return give::<Layout>(Err(INVALID), result);
    }
    give(Layout::create((*this).inner.fonts(false), text, length, format, [width, height], Some((scale, natural != 0))), result)
}
unsafe extern "system" fn ellipsis(this: This<Factory>, format: *mut (), result: *mut *mut ()) -> u32 {
    give(Sign::create((*this).inner.fonts(false), format), result)
}
unsafe extern "system" fn analyzer(_this: This<Factory>, result: *mut *mut ()) -> u32 {
    give(Ok(Ref::new(Analyzer)), result)
}
unsafe extern "system" fn substitution(_this: This<Factory>, method: u32, language: *const u16, _ignore: i32, result: *mut *mut ()) -> u32 {
    format::substitution(method, language, result)
}
