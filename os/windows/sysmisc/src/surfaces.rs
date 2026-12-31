// SPDX-License-Identifier: GPL-2.0-or-later
//! dxgi, d3d11 und dcomp, soweit es ohne Grafikkarte geht: Bilder anlegen, kopieren und in einem Fenster austauschen. So zeigen Browser ihre
//! Seiten, wenn der Prozessor sie malt.
//!
//! Zeichnen kann das Gerät nicht. Es gibt es deshalb nur für den, der ausdrücklich ohne Grafikkarte auskommt (WARP) und keine Stufe
//! verlangt. Alle anderen hören, dass es keine Grafikkarte gibt, und nehmen ihren eigenen Weg.
use crate::theme::find;
use alloc::{sync::Arc, vec::Vec};
use client::Mutex;
use com::{guid, kind, object::{Kind, Ref, This}, refuse, Guid, INVALID, NOT_IMPLEMENTED, NO_MEMORY, OK};
use core::{mem::transmute, ptr::null_mut};
use nt::Word;

const INVALID_CALL: u32 = 0x887a_0001;
const NOT_FOUND: u32 = 0x887a_0002;
const UNSUPPORTED: u32 = 0x887a_0004;
const ALREADY_COMPOSED: u32 = 0x8898_0800;
const ACCESS_DENIED: u32 = 0x8007_0005;

const OBJECT: Guid = guid(0xaec2_2fb8, 0x76f3, 0x4639, [0x9b, 0xe0, 0x28, 0xeb, 0x43, 0xa6, 0x7a, 0x2e]);
const FACTORY: Guid = guid(0x7b71_66ec, 0x21c7, 0x44ae, [0xb2, 0x1a, 0xc9, 0xae, 0x32, 0x1a, 0xe3, 0x69]);
const FACTORY1: Guid = guid(0x770a_ae78, 0xf26f, 0x4dba, [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87]);
const FACTORY2: Guid = guid(0x50c8_3a1c, 0xe072, 0x4c48, [0x87, 0xb0, 0x36, 0x30, 0xfa, 0x36, 0xa6, 0xd0]);
const SUB_OBJECT: Guid = guid(0x3d3e_0379, 0xf9de, 0x4d58, [0xbb, 0x6c, 0x18, 0xd6, 0x29, 0x92, 0xf1, 0xa6]);
const CHAIN: Guid = guid(0x310d_36a0, 0xd2e7, 0x4c0a, [0xaa, 0x04, 0x6a, 0x9d, 0x23, 0xb8, 0x88, 0x6a]);
const CHAIN1: Guid = guid(0x790a_45f7, 0x0d42, 0x4876, [0x98, 0x3a, 0x0a, 0x55, 0xcf, 0xe6, 0xf4, 0xaa]);
const CHILD: Guid = guid(0x1841_e5c8, 0x16b0, 0x489b, [0xbc, 0xc8, 0x44, 0xcf, 0xb0, 0xd5, 0xde, 0xae]);
const RESOURCE: Guid = guid(0xdc8e_63f3, 0xd12b, 0x4952, [0xb4, 0x7b, 0x5e, 0x45, 0x02, 0x6a, 0x86, 0x2d]);
const TEXTURE: Guid = guid(0x6f15_aaf2, 0xd208, 0x4e89, [0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c]);
const CONTEXT: Guid = guid(0xc0bf_a96c, 0xe089, 0x44fb, [0x8e, 0xaf, 0x26, 0xf8, 0x79, 0x61, 0x90, 0xda]);
const DEVICE: Guid = guid(0xdb6f_6ddb, 0xac77, 0x4e88, [0x82, 0x53, 0x81, 0x9d, 0xf9, 0xbb, 0xf1, 0x40]);
const COMPOSITION: Guid = guid(0xc37e_a93a, 0xe7aa, 0x450d, [0xb1, 0x6f, 0x97, 0x46, 0xcb, 0x04, 0x07, 0xf3]);
const TARGET: Guid = guid(0xeacd_d04c, 0x117e, 0x4e17, [0x88, 0xf4, 0xd1, 0xb1, 0x2b, 0x0e, 0x3d, 0x89]);
const VISUAL: Guid = guid(0x4d93_059d, 0x097b, 0x4651, [0x9a, 0x60, 0xf0, 0xf2, 0x51, 0x16, 0xe2, 0xf3]);

/// Rot, Grün, Blau und Deckkraft mit je 8 Bit, Blau zuerst
const BGRA: u32 = 87;
/// So lange Kanten nimmt WARP mindestens, dann entscheidet der Speicher.
const LONGEST: u32 = 65536;
/// D3D_FEATURE_LEVEL_11_0. Die bekommt unter Windows, wer keine Liste mitgibt.
const LEVEL: u32 = 0xb000;

type Area = [i32; 4];
fn meet(a: Area, b: Area) -> Option<Area> {
    let area = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    (area[0] < area[2] && area[1] < area[3]).then_some(area)
}
/// Die Punkte eines Bildes. Eine Textur und die Kette, aus der sie stammt, teilen sie sich.
struct Picture {
    size: [u32; 2],
    pixels: Mutex<Vec<u32>>,
}
impl Picture {
    fn new(size: [u32; 2]) -> Result<Arc<Picture>, u32> {
        let (mut pixels, count) = (Vec::new(), size[0] as usize * size[1] as usize);
        pixels.try_reserve_exact(count).map_err(|_| NO_MEMORY)?;
        pixels.resize(count, 0);
        Ok(Arc::new(Picture { size, pixels: Mutex::new(pixels) }))
    }
    fn all(&self) -> Area {
        [0, 0, self.size[0] as i32, self.size[1] as i32]
    }
    /// Kopiert `area` aus `source` nach `to`. Was übersteht, fällt weg.
    fn copy(&self, to: [i32; 2], source: &Picture, area: Area) {
        let Some(area) = meet(area, source.all()) else { return };
        let by = [to[0].saturating_sub(area[0]), to[1].saturating_sub(area[1])];
        let Some(part) = meet(self.all(), [area[0].saturating_add(by[0]), area[1].saturating_add(by[1]), area[2].saturating_add(by[0]), area[3].saturating_add(by[1])]) else { return };
        let width = (part[2] - part[0]) as usize;
        // Erst herausholen: Quelle und Ziel dürfen dasselbe Bild sein, und nie sind zwei Sperren zugleich zu.
        let mut rows = Vec::with_capacity(width * (part[3] - part[1]) as usize);
        {
            let pixels = source.pixels.lock();
            for y in part[1]..part[3] {
                let start = (y - by[1]) as usize * source.size[0] as usize + (part[0] - by[0]) as usize;
                rows.extend_from_slice(&pixels[start..start + width]);
            }
        }
        let mut pixels = self.pixels.lock();
        for (y, row) in (part[1]..part[3]).zip(rows.chunks_exact(width)) {
            let start = y as usize * self.size[0] as usize + part[0] as usize;
            pixels[start..start + width].copy_from_slice(row);
        }
    }
}
/// Legt das neue Objekt nach `result` oder liefert den Fehler.
unsafe fn answer<T: Kind>(new: Result<Ref<T>, u32>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    new.map_or_else(|status| status, |new| new.give(result))
}
unsafe fn store<T>(place: *mut T, value: T) -> u32 {
    if place.is_null() {
        return INVALID;
    }
    place.write(value);
    OK
}

// dxgi

struct Factory;
kind!(Factory, [OBJECT, FACTORY, FACTORY1, FACTORY2], 25, [refuse::<4>, refuse::<3>, refuse::<4>, refuse::<3>, no_adapter, refuse::<3>, refuse::<2>, refuse::<4>, refuse::<3>,
    no_adapter, is_current, no_stereo, refuse::<7>, refuse::<6>, refuse::<3>, refuse::<4>, refuse::<3>, refuse::<2>, refuse::<4>, refuse::<3>, refuse::<2>, chain]);
unsafe extern "system" fn no_adapter(_this: This<Factory>, _index: u32, result: *mut *mut ()) -> u32 {
    if result.is_null() { INVALID_CALL } else { result.write(null_mut()); NOT_FOUND }
}
unsafe extern "system" fn is_current(_this: This<Factory>) -> i32 {
    1
}
unsafe extern "system" fn no_stereo(_this: This<Factory>) -> i32 {
    0
}
unsafe fn factory(interface: *const Guid, result: *mut *mut ()) -> u32 {
    if result.is_null() || interface.is_null() {
        return INVALID_CALL;
    }
    Ref::new(Factory).query(interface, result)
}
#[bridge::export]
pub unsafe extern "system" fn CreateDXGIFactory(interface: *const Guid, result: *mut *mut ()) -> u32 {
    factory(interface, result)
}
#[bridge::export]
pub unsafe extern "system" fn CreateDXGIFactory1(interface: *const Guid, result: *mut *mut ()) -> u32 {
    factory(interface, result)
}
#[bridge::export]
pub unsafe extern "system" fn CreateDXGIFactory2(flags: u32, interface: *const Guid, result: *mut *mut ()) -> u32 {
    // Die Meldungen zur Fehlersuche (1) gehören zu Teilen, die auch bei Windows meist fehlen.
    if flags > 1 { INVALID_CALL } else { factory(interface, result) }
}

/// DXGI_SWAP_CHAIN_DESC1
#[repr(C)]
#[derive(Clone, Copy)]
struct About {
    size: [u32; 2],
    format: u32,
    stereo: i32,
    samples: [u32; 2],
    usage: u32,
    count: u32,
    scaling: u32,
    swap: u32,
    alpha: u32,
    flags: u32,
}
/// Eine Kette von Bildern, die reihum zu sehen sind. Nummer 0 malt das Programm, das letzte ist gerade zu sehen.
struct Chain {
    device: Ref<Device>,
    state: Mutex<ChainState>,
}
struct ChainState {
    about: About,
    pictures: Vec<Arc<Picture>>,
    shown: u32,
    /// Fenster, in denen sie gerade zu sehen ist
    windows: Vec<Word>,
}
kind!(Chain, [OBJECT, SUB_OBJECT, CHAIN, CHAIN1], 29, [refuse::<4>, refuse::<3>, refuse::<4>, refuse::<3>, chain_device, present, buffer, refuse::<3>, refuse::<3>, refuse::<2>, resize,
    refuse::<2>, refuse::<2>, refuse::<2>, count_shown, about, refuse::<2>, no_window, refuse::<3>, present_part, no_mono, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>]);

unsafe extern "system" fn chain(_this: This<Factory>, device: *mut (), about: *const About, _output: *mut (), result: *mut *mut ()) -> u32 {
    if result.is_null() || about.is_null() {
        return INVALID_CALL;
    }
    result.write(null_mut());
    let Some(device) = Ref::<Device>::known(device) else { return INVALID_CALL };
    let about = *about;
    // Nur die Arten mit Tausch (3, 4), und ohne Fenster gibt es keine Größe, die man übernehmen könnte.
    if about.size.contains(&0) || about.size.iter().any(|&side| side > LONGEST) || about.format == 0 || about.samples != [1, 0] || !(2..=16).contains(&about.count)
        || about.scaling > 1 || !(3..=4).contains(&about.swap) || about.alpha > 3 || about.alpha == 2 {
        return INVALID_CALL;
    }
    if about.format != BGRA || about.stereo != 0 || about.flags != 0 {
        return NOT_IMPLEMENTED;
    }
    let made = pictures(about.size, about.count).map(|pictures| Ref::new(Chain { device, state: Mutex::new(ChainState { about, pictures, shown: 0, windows: Vec::new() }) }));
    answer(made, result)
}
fn pictures(size: [u32; 2], count: u32) -> Result<Vec<Arc<Picture>>, u32> {
    (0..count).map(|_| Picture::new(size)).collect()
}
impl ChainState {
    /// Das nächste Bild ist dran. Mit `areas` gilt davon nur dieser Teil, der Rest bleibt, wie er zu sehen war.
    fn turn(&mut self, areas: Option<&[Area]>) {
        let last = self.pictures.len() - 1;
        if let Some(areas) = areas {
            let (new, old) = (&self.pictures[0], &self.pictures[last]);
            let whole = Picture { size: old.size, pixels: Mutex::new(old.pixels.lock().clone()) };
            areas.iter().for_each(|&area| whole.copy([area[0], area[1]], new, area));
            core::mem::swap(&mut *new.pixels.lock(), &mut *whole.pixels.lock());
        }
        // Die Nummern bleiben an ihrem Platz, nur ihr Inhalt wandert. Ein Programm darf Nummer 0 behalten und malt darin immer das nächste.
        for at in 0..last {
            core::mem::swap(&mut *self.pictures[at].pixels.lock(), &mut *self.pictures[at + 1].pixels.lock());
        }
        self.shown += 1;
    }
}
impl Chain {
    /// Legt einen Teil des sichtbaren Bildes in die Fenster, in denen es zu sehen ist.
    fn show(&self, area: Option<Area>) {
        let (windows, picture, alpha) = {
            let state = self.state.lock();
            (state.windows.clone(), state.pictures[state.pictures.len() - 1].clone(), state.about.alpha)
        };
        for window in windows {
            show(window, Some((&picture, area.unwrap_or(picture.all()), alpha != 1)));
        }
    }
}
unsafe extern "system" fn chain_device(this: This<Chain>, interface: *const Guid, result: *mut *mut ()) -> u32 {
    (*this).inner.device.query(interface, result)
}
unsafe extern "system" fn present(this: This<Chain>, _wait: u32, flags: u32) -> u32 {
    present_all(&(*this).inner, flags, None)
}
/// DXGI_PRESENT_PARAMETERS
#[repr(C)]
struct Changes {
    count: u32,
    areas: *const Area,
    scrolled: *const Area,
    by: *const [i32; 2],
}
unsafe extern "system" fn present_part(this: This<Chain>, _wait: u32, flags: u32, changes: *const Changes) -> u32 {
    let Some(changes) = changes.as_ref() else { return INVALID_CALL };
    if changes.count > 0 && changes.areas.is_null() {
        return INVALID_CALL;
    }
    // Verschieben brauchte das vorige Bild. Ohne Angabe von Teilen ist alles neu.
    if !changes.scrolled.is_null() {
        return NOT_IMPLEMENTED;
    }
    let areas = (changes.count > 0).then(|| core::slice::from_raw_parts(changes.areas, changes.count as usize));
    present_all(&(*this).inner, flags, areas)
}
fn present_all(chain: &Chain, flags: u32, areas: Option<&[Area]>) -> u32 {
    /// DXGI_PRESENT_TEST: nur fragen, ob es ginge
    const TEST: u32 = 1;
    if flags & !TEST != 0 {
        return INVALID_CALL;
    }
    let all = chain.state.lock().pictures[0].all();
    if areas.is_some_and(|areas| areas.iter().any(|&area| meet(area, all) != Some(area))) {
        return INVALID_CALL;
    }
    if flags & TEST != 0 {
        return OK;
    }
    chain.state.lock().turn(areas);
    match areas {
        None => chain.show(None),
        Some(areas) => areas.iter().for_each(|&area| chain.show(Some(area))),
    }
    OK
}
unsafe extern "system" fn buffer(this: This<Chain>, index: u32, interface: *const Guid, result: *mut *mut ()) -> u32 {
    if result.is_null() || interface.is_null() {
        return INVALID_CALL;
    }
    result.write(null_mut());
    let chain = &(*this).inner;
    let (picture, about) = {
        let state = chain.state.lock();
        let Some(picture) = state.pictures.get(index as usize) else { return INVALID_CALL };
        (picture.clone(), state.about)
    };
    let about = TextureAbout { size: about.size, levels: 1, count: 1, format: about.format, samples: [1, 0], usage: 0, binding: 0, access: 0, more: 0 };
    Ref::new(Texture { device: chain.device.clone(), about, picture, mapped: Mutex::new(None) }).query(interface, result)
}
unsafe extern "system" fn resize(this: This<Chain>, count: u32, width: u32, height: u32, format: u32, flags: u32) -> u32 {
    let mut state = (*this).inner.state.lock();
    // Solange noch jemand ein altes Bild hält, geht es nicht.
    if state.pictures.iter().any(|picture| Arc::strong_count(picture) > 1) || count != 0 && !(2..=16).contains(&count) || width.max(height) > LONGEST || flags != 0 {
        return INVALID_CALL;
    }
    if ![0, BGRA].contains(&format) {
        return NOT_IMPLEMENTED;
    }
    // Ohne Fenster gibt es keine Größe, die 0 meinen könnte.
    if width == 0 || height == 0 {
        return INVALID_CALL;
    }
    let count = if count == 0 { state.about.count } else { count };
    match pictures([width, height], count) {
        Ok(pictures) => state.pictures = pictures,
        Err(status) => return status,
    }
    (state.about.size, state.about.count) = ([width, height], count);
    OK
}
unsafe extern "system" fn count_shown(this: This<Chain>, result: *mut u32) -> u32 {
    store(result, (*this).inner.state.lock().shown)
}
unsafe extern "system" fn about(this: This<Chain>, result: *mut About) -> u32 {
    store(result, (*this).inner.state.lock().about)
}
unsafe extern "system" fn no_window(_this: This<Chain>, result: *mut Word) -> u32 {
    if !result.is_null() {
        result.write(0);
    }
    INVALID_CALL
}
unsafe extern "system" fn no_mono(_this: This<Chain>) -> i32 {
    0
}

// d3d11

struct Device {
    flags: u32,
}
kind!(Device, [DEVICE], 43, [refuse::<4>, refuse::<4>, texture, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<6>, refuse::<5>, refuse::<5>, refuse::<10>, refuse::<5>,
    refuse::<5>, refuse::<5>, refuse::<5>, refuse::<2>, refuse::<3>, refuse::<3>, refuse::<3>, refuse::<3>, refuse::<3>, refuse::<3>, refuse::<3>, refuse::<3>, refuse::<4>,
    refuse::<3>, refuse::<4>, refuse::<2>, refuse::<10>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<3>, level, flags, still_there, context, refuse::<2>, no_exceptions]);
unsafe extern "system" fn level(_this: This<Device>) -> u32 {
    LEVEL
}
unsafe extern "system" fn flags(this: This<Device>) -> u32 {
    (*this).inner.flags
}
unsafe extern "system" fn still_there(_this: This<Device>) -> u32 {
    OK
}
unsafe extern "system" fn no_exceptions(_this: This<Device>) -> u32 {
    0
}
unsafe extern "system" fn context(this: This<Device>, result: *mut *mut ()) {
    if !result.is_null() {
        Ref::new(Context { device: Ref::of(this) }).give(result);
    }
}
#[bridge::export]
pub unsafe extern "system" fn D3D11CreateDevice(adapter: u64, kind: u32, software: u64, flags: u32, levels: *const u32, _count: u32, version: u32,
    device: *mut *mut (), level: *mut u32, context: *mut *mut ()) -> u32 {
    const WARP: u32 = 5;
    /// SINGLETHREADED und BGRA_SUPPORT
    const KNOWN: u32 = 0x21;
    for place in [device, context] {
        if !place.is_null() {
            place.write(null_mut());
        }
    }
    if !level.is_null() {
        level.write(0);
    }
    if version != 7 {
        return INVALID;
    }
    if adapter != 0 || kind != WARP || software != 0 || !levels.is_null() || flags & !KNOWN != 0 {
        return UNSUPPORTED;
    }
    if !level.is_null() {
        level.write(LEVEL);
    }
    if device.is_null() && context.is_null() {
        return com::NO; // S_FALSE: Es ginge.
    }
    let made = Ref::new(Device { flags });
    if !context.is_null() {
        Ref::new(Context { device: made.clone() }).give(context);
    }
    if !device.is_null() {
        made.give(device);
    }
    OK
}

/// D3D11_TEXTURE2D_DESC
#[repr(C)]
#[derive(Clone, Copy)]
struct TextureAbout {
    size: [u32; 2],
    levels: u32,
    count: u32,
    format: u32,
    samples: [u32; 2],
    usage: u32,
    binding: u32,
    access: u32,
    more: u32,
}
struct Texture {
    device: Ref<Device>,
    about: TextureAbout,
    picture: Arc<Picture>,
    /// Solange das Programm die Punkte selbst in der Hand hat, liegen sie hier. So stört es niemanden, wenn es darin noch schreibt.
    mapped: Mutex<Option<Vec<u32>>>,
}
kind!(Texture, [CHILD, RESOURCE, TEXTURE], 11, [texture_device, refuse::<4>, refuse::<4>, refuse::<3>, texture_kind, refuse::<2>, no_exceptions_of, texture_about]);
unsafe extern "system" fn texture_device(this: This<Texture>, result: *mut *mut ()) {
    (*this).inner.device.clone().give(result);
}
unsafe extern "system" fn texture_kind(_this: This<Texture>, result: *mut u32) {
    result.write(3); // D3D11_RESOURCE_DIMENSION_TEXTURE2D
}
/// Vorrang im Speicher: keiner
unsafe extern "system" fn no_exceptions_of(_this: This<Texture>) -> u32 {
    0
}
unsafe extern "system" fn texture_about(this: This<Texture>, result: *mut TextureAbout) {
    result.write((*this).inner.about);
}
unsafe extern "system" fn texture(this: This<Device>, about: *const TextureAbout, first: *const (), result: *mut *mut ()) -> u32 {
    const STAGING: u32 = 3;
    const READ_WRITE: u32 = 0x3_0000;
    if !result.is_null() {
        result.write(null_mut());
    }
    let Some(&about) = about.as_ref() else { return INVALID };
    if about.size.iter().any(|side| !(1..=LONGEST).contains(side)) || about.count == 0 || about.samples[0] == 0 || about.usage > STAGING || about.format > 132
        || about.usage == STAGING && (about.binding != 0 || about.access & READ_WRITE == 0) || about.access & !READ_WRITE != 0 {
        return INVALID;
    }
    // Bilder, die ein Programm selbst füllt und liest. Alle anderen wären zum Zeichnen da.
    if about.usage != STAGING || about.levels != 1 || about.count != 1 || about.format != BGRA || about.samples != [1, 0] || about.more != 0 || !first.is_null() {
        return NOT_IMPLEMENTED;
    }
    if result.is_null() {
        return com::NO;
    }
    let device = Ref::of(this);
    answer(Picture::new(about.size).map(|picture| Ref::new(Texture { device, about, picture, mapped: Mutex::new(None) })), result)
}

/// Führt aus, was das Gerät kann: kopieren
struct Context {
    device: Ref<Device>,
}
kind!(Context, [CHILD, CONTEXT], 115, [context_device, refuse::<4>, refuse::<4>, refuse::<3>,
    refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<3>, map, unmap, refuse::<4>, refuse::<2>, refuse::<6>, refuse::<4>, refuse::<6>, refuse::<5>,
    refuse::<4>, refuse::<4>, refuse::<2>, refuse::<4>, refuse::<4>, refuse::<2>, refuse::<2>, refuse::<5>, refuse::<3>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<8>, refuse::<4>,
    refuse::<3>, refuse::<4>, refuse::<1>, refuse::<3>, refuse::<3>, refuse::<4>, refuse::<3>, refuse::<2>, refuse::<3>, refuse::<3>, copy_part, copy_all, refuse::<7>, refuse::<4>,
    refuse::<3>, refuse::<3>, refuse::<3>, refuse::<5>, refuse::<2>, refuse::<3>, refuse::<2>, refuse::<6>, refuse::<3>,
    refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<5>, refuse::<4>, refuse::<4>, refuse::<4>,
    refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<2>, refuse::<6>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<2>, refuse::<4>, refuse::<4>,
    refuse::<3>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<7>, refuse::<4>, refuse::<3>, refuse::<3>, refuse::<2>, refuse::<3>, refuse::<3>,
    refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>, refuse::<4>,
    nothing_to_do, nothing_to_do, nothing_to_do, nothing_to_do, refuse::<3>]);
unsafe extern "system" fn context_device(this: This<Context>, result: *mut *mut ()) {
    (*this).inner.device.clone().give(result);
}
/// Es wartet nie etwas, also ist auch nichts abzuschicken. Als Art heißt 0 „sofort“.
unsafe extern "system" fn nothing_to_do(_this: This<Context>) -> u32 {
    0
}
/// D3D11_MAPPED_SUBRESOURCE
#[repr(C)]
struct Mapped {
    start: *mut u32,
    row: u32,
    depth: u32,
}
unsafe extern "system" fn map(_this: This<Context>, resource: *mut (), part: u32, kind: u32, _flags: u32, result: *mut Mapped) -> u32 {
    let Some(texture) = Ref::<Texture>::known(resource) else { return INVALID };
    // Lesen 1, Schreiben 2, beides 3
    let wanted = match kind {
        1 => 0x2_0000,
        2 => 0x1_0000,
        3 => 0x3_0000,
        _ => return INVALID,
    };
    if result.is_null() || part != 0 || texture.about.access & wanted != wanted {
        return INVALID;
    }
    let mut mapped = texture.mapped.lock();
    if mapped.is_some() {
        return INVALID;
    }
    let pixels = mapped.insert(core::mem::take(&mut *texture.picture.pixels.lock()));
    let [width, height] = texture.about.size;
    result.write(Mapped { start: pixels.as_mut_ptr(), row: width * 4, depth: width * 4 * height });
    OK
}
unsafe extern "system" fn unmap(_this: This<Context>, resource: *mut (), part: u32) {
    let Some(texture) = Ref::<Texture>::known(resource).filter(|_| part == 0) else { return };
    let pixels = texture.mapped.lock().take();
    if let Some(pixels) = pixels {
        *texture.picture.pixels.lock() = pixels;
    }
}
/// Kopiert, solange niemand eines der beiden in der Hand hat.
unsafe fn copy(target: *mut (), to: [u32; 2], source: *mut (), area: Option<Area>) {
    let (Some(target), Some(source)) = (Ref::<Texture>::known(target), Ref::<Texture>::known(source)) else { return };
    if target.mapped.lock().is_some() || source.mapped.lock().is_some() {
        return;
    }
    let to = to.map(|at| i32::try_from(at).unwrap_or(i32::MAX));
    target.picture.copy(to, &source.picture, area.unwrap_or(source.picture.all()));
}
unsafe extern "system" fn copy_part(_this: This<Context>, target: *mut (), part: u32, x: u32, y: u32, z: u32, source: *mut (), from: u32, area: *const [u32; 6]) {
    // links, oben, vorn, rechts, unten, hinten. Eine leere Kiste kopiert nichts.
    let area = area.as_ref().map(|area| area.map(|at| i32::try_from(at).unwrap_or(i32::MAX)));
    if part != 0 || from != 0 || z != 0 || area.is_some_and(|area| area[2] != 0 || area[5] < 1) {
        return;
    }
    copy(target, [x, y], source, area.map(|area| [area[0], area[1], area[3], area[4]]));
}
unsafe extern "system" fn copy_all(_this: This<Context>, target: *mut (), source: *mut ()) {
    // Beide müssen gleich groß sein, sonst geschieht nichts.
    let sizes = [target, source].map(|texture| Ref::<Texture>::known(texture).map(|texture| texture.about.size));
    if sizes[0] == sizes[1] {
        copy(target, [0, 0], source, None);
    }
}

// dcomp

/// Was in einem Fenster zu sehen sein soll
struct Place {
    window: Word,
    root: Mutex<Option<Ref<Visual>>>,
    /// Seit dem letzten `Commit` wirklich zu sehen
    shown: Mutex<Option<Ref<Chain>>>,
}
impl Place {
    fn change(&self, new: Option<Ref<Chain>>) {
        let old = core::mem::replace(&mut *self.shown.lock(), new.clone());
        if old.as_ref().map(Ref::raw) == new.as_ref().map(Ref::raw) {
            return;
        }
        if let Some(old) = old {
            old.state.lock().windows.retain(|&window| window != self.window);
        }
        match new {
            Some(new) => {
                new.state.lock().windows.push(self.window);
                // Hat sie noch nichts gezeigt, ist ihr letztes Bild leer und durchsichtig.
                new.show(None);
            }
            None => _ = show(self.window, None),
        }
    }
}
struct Composition {
    places: Mutex<Vec<Arc<Place>>>,
}
kind!(Composition, [COMPOSITION], 27, [commit, at_once, refuse::<2>, target, visual, refuse::<6>, refuse::<6>, refuse::<3>, refuse::<3>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>,
    refuse::<4>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<4>, refuse::<2>, refuse::<2>, refuse::<2>, valid]);
impl Drop for Composition {
    fn drop(&mut self) {
        self.places.lock().drain(..).for_each(|place| place.change(None));
    }
}
#[bridge::export]
pub unsafe extern "system" fn DCompositionCreateDevice(_device: *mut (), interface: *const Guid, result: *mut *mut ()) -> u32 {
    if result.is_null() || interface.is_null() {
        return INVALID;
    }
    Ref::new(Composition { places: Mutex::new(Vec::new()) }).query(interface, result)
}
unsafe extern "system" fn commit(this: This<Composition>) -> u32 {
    let places = (*this).inner.places.lock().clone();
    for place in places {
        let root = place.root.lock().clone();
        place.change(root.and_then(|root| root.content.lock().clone()));
    }
    // Ziele, die niemand mehr hält, sind jetzt auch vom Bildschirm weg. Eins hält die Liste, eins hielte das Ziel.
    (*this).inner.places.lock().retain(|place| Arc::strong_count(place) > 1);
    OK
}
/// Ein `Commit` ist fertig, wenn es zurückkommt.
unsafe extern "system" fn at_once(_this: This<Composition>) -> u32 {
    OK
}
unsafe extern "system" fn valid(_this: This<Composition>, result: *mut i32) -> u32 {
    store(result, 1)
}
unsafe extern "system" fn target(this: This<Composition>, window: Word, _on_top: i32, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    let places = &(*this).inner.places;
    if places.lock().iter().any(|place| place.window == window) {
        return ALREADY_COMPOSED;
    }
    match ask(window, null_mut(), &[0; 2], &[0; 4], 0) {
        0 => {}
        1400 => return INVALID,
        5 => return ACCESS_DENIED,
        _ => return NOT_IMPLEMENTED,
    }
    let place = Arc::new(Place { window, root: Mutex::new(None), shown: Mutex::new(None) });
    places.lock().push(place.clone());
    Ref::new(Target { place }).give(result)
}
struct Target {
    place: Arc<Place>,
}
kind!(Target, [TARGET], 4, [set_root]);
impl Drop for Target {
    fn drop(&mut self) {
        self.place.root.lock().take();
    }
}
unsafe extern "system" fn set_root(this: This<Target>, visual: *mut ()) -> u32 {
    let new = Ref::<Visual>::known(visual);
    if new.is_none() && !visual.is_null() {
        return INVALID;
    }
    let old = core::mem::replace(&mut *(&(*this).inner.place).root.lock(), new);
    drop(old);
    OK
}
/// Eine Ebene, hier immer die einzige
struct Visual {
    content: Mutex<Option<Ref<Chain>>>,
}
kind!(Visual, [VISUAL], 20, [refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>, refuse::<2>, set_content, refuse::<4>,
    refuse::<2>, refuse::<1>, refuse::<2>]);
unsafe extern "system" fn visual(_this: This<Composition>, result: *mut *mut ()) -> u32 {
    answer(Ok(Ref::new(Visual { content: Mutex::new(None) })), result)
}
unsafe extern "system" fn set_content(this: This<Visual>, content: *mut ()) -> u32 {
    let new = Ref::<Chain>::known(content);
    if new.is_none() && !content.is_null() {
        return INVALID;
    }
    let old = core::mem::replace(&mut *(*this).inner.content.lock(), new);
    drop(old);
    OK
}

/// Fragt `user32`: ohne Punkte, ob das Fenster so ein Bild haben kann, sonst legt es das Bild hinein. Größe 0 nimmt es wieder weg.
fn ask(window: Word, pixels: *const u32, size: &[u32; 2], area: &Area, opaque: i32) -> u32 {
    unsafe {
        let found = find(c"NyuShowSurface");
        if found.is_null() {
            return 1400; // Ohne user32 hat der Prozess kein Fenster.
        }
        transmute::<*const u8, unsafe extern "system" fn(Word, *const u32, *const [u32; 2], *const Area, i32) -> u32>(found)(window, pixels, size, area, opaque)
    }
}
fn show(window: Word, new: Option<(&Picture, Area, bool)>) -> u32 {
    match new {
        None => ask(window, [0].as_ptr(), &[0; 2], &[0; 4], 0),
        Some((picture, area, own)) => {
            let pixels = picture.pixels.lock();
            // Hat das Programm das Bild gerade selbst in der Hand, gibt es nichts zu holen.
            if pixels.is_empty() { 0 } else { ask(window, pixels.as_ptr(), &picture.size, &area, (!own).into()) }
        }
    }
}
