// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die Prüfungen für Direct2D und DirectWrite gemeinsam brauchen: Aufrufe von Methoden, ein Blatt im Speicher und unsere Schrift aus dem
//! Speicher. So rechnen echtes Windows und NyuOS mit denselben Umrissen.
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::ptr::{null, null_mut};
use nt::Word;

#[repr(C)]
pub struct Guid(pub u32, pub u16, pub u16, pub [u8; 8]);
pub type Object = *mut *const usize;

#[macro_export]
macro_rules! method {
    ($object:expr, $at:expr; ($($kind:ty),*) -> $result:ty; $($value:expr),*) => {{
        let object: $crate::ink::Object = $object;
        let method = core::mem::transmute::<usize, unsafe extern "system" fn($crate::ink::Object $(, $kind)*) -> $result>((*object).add($at).read());
        method(object $(, $value)*)
    }};
}
/// Holt ein neues Objekt: Ergebnis und Objekt.
#[macro_export]
macro_rules! made {
    ($object:expr, $at:expr; ($($kind:ty),*); $($value:expr),*) => {{
        let mut new: $crate::ink::Object = core::ptr::null_mut();
        let status = $crate::method!($object, $at; ($($kind,)* *mut $crate::ink::Object) -> u32; $($value,)* &mut new);
        (status, new)
    }};
}

#[bridge::import]
#[link(name = "d2d1", kind = "raw-dylib")]
extern "system" {
    pub fn D2D1CreateFactory(kind: u32, interface: *const Guid, options: *const u32, result: *mut Object) -> u32;
}
#[bridge::import]
#[link(name = "dwrite", kind = "raw-dylib")]
extern "system" {
    fn DWriteCreateFactory(kind: u32, interface: *const Guid, result: *mut Object) -> u32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn CreateCompatibleDC(dc: Word) -> Word;
    fn DeleteDC(dc: Word) -> i32;
    fn SelectObject(dc: Word, object: Word) -> Word;
    fn DeleteObject(object: Word) -> i32;
    fn CreateDIBSection(dc: Word, info: *const [u32; 10], usage: u32, bits: *mut *mut u32, section: Word, offset: u32) -> Word;
}
pub const FACTORY: Guid = Guid(0x0615_2247, 0x6f50, 0x465a, [0x92, 0x45, 0x11, 0x8b, 0xfd, 0x3b, 0x60, 0x07]);
pub const WRITE: Guid = Guid(0xb859_ee5a, 0xd838, 0x4b5b, [0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48]);

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
}
pub const fn at(x: f32, y: f32) -> Spot {
    Spot { x, y }
}
pub unsafe fn free(object: Object) -> u32 {
    if object.is_null() { 0 } else { method!(object, 2; () -> u32;) }
}

/// Bild im Speicher und eine Zeichenfläche darauf, immer mit dem Prozessor gezeichnet
pub struct Sheet {
    pub target: Object,
    pub white: Object,
    pub dc: Word,
    pub width: i32,
    pub height: i32,
    bitmap: Word,
    bits: *mut u32,
}
pub const BGRA: u32 = 87;
pub const PREMULTIPLIED: u32 = 1;
impl Sheet {
    pub unsafe fn new(factory: Object, width: i32, height: i32, alpha: u32) -> Sheet {
        Sheet::with(factory, width, height, alpha, 0)
    }
    pub unsafe fn with(factory: Object, width: i32, height: i32, alpha: u32, usage: u32) -> Sheet {
        const SOFTWARE: u32 = 1;
        let dots = 96f32.to_bits();
        let (status, target) = made!(factory, 16; (*const [u32; 7]); &[SOFTWARE, BGRA, alpha, dots, dots, usage, 0]);
        assert!(status == 0, "Zeichenfläche {status:x}");
        let (dc, mut bits) = (CreateCompatibleDC(0), null_mut());
        let bitmap = CreateDIBSection(0, &[40, width as u32, height.wrapping_neg() as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0], 0, &mut bits, 0, 0);
        SelectObject(dc, bitmap);
        let mut sheet = Sheet { target, white: null_mut(), dc, width, height, bitmap, bits };
        let status = sheet.bind();
        assert!(status == 0, "Verbinden {status:x}");
        sheet.white = sheet.color([1.0; 4]);
        sheet
    }
    pub unsafe fn bind(&self) -> u32 {
        method!(self.target, 57; (Word, *const [i32; 4]) -> u32; self.dc, &[0, 0, self.width, self.height])
    }
    pub unsafe fn color(&self, color: [f32; 4]) -> Object {
        made!(self.target, 8; (*const [f32; 4], *const u8); &color, null()).1
    }
    pub unsafe fn begin(&self) {
        method!(self.target, 48; () -> (););
    }
    pub unsafe fn clear(&self, color: [f32; 4]) {
        method!(self.target, 47; (*const [f32; 4]) -> (); &color);
    }
    /// Auf leerem Grund anfangen
    pub unsafe fn fresh(&self) {
        self.begin();
        self.clear([0.0; 4]);
    }
    /// Ergebnis und die zwei Marken der Stelle mit dem ersten Fehler
    pub unsafe fn end(&self) -> (u32, u64, u64) {
        let mut marks = [0u64; 2];
        let [first, second] = &mut marks;
        let status = method!(self.target, 49; (*mut u64, *mut u64) -> u32; first, second);
        (status, marks[0], marks[1])
    }
    pub unsafe fn rectangle(&self, area: [f32; 4], brush: Object) {
        method!(self.target, 17; (*const [f32; 4], Object) -> (); &area, brush);
    }
    pub unsafe fn fill(&self, shape: Object, brush: Object) {
        method!(self.target, 23; (Object, Object, Object) -> (); shape, brush, null_mut());
    }
    pub unsafe fn draw(&self, shape: Object, brush: Object, width: f32, style: Object) {
        method!(self.target, 22; (Object, Object, f32, Object) -> (); shape, brush, width, style);
    }
    pub unsafe fn turn(&self, matrix: [f32; 6]) {
        method!(self.target, 30; (*const [f32; 6]) -> (); &matrix);
    }
    pub unsafe fn paint_all(&self, color: u32) {
        core::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize).fill(color);
    }
    unsafe fn rows(&self, mark: char, one: impl Fn(u32) -> String) -> String {
        let pixels = core::slice::from_raw_parts(self.bits, (self.width * self.height) as usize);
        pixels.chunks_exact(self.width as usize).map(|row| format!("{mark}{}\n", row.iter().map(|&pixel| one(pixel)).collect::<String>())).collect()
    }
    /// Nur die Deckkraft, zwei Zeichen je Punkt
    pub unsafe fn cover(&self) -> String {
        self.rows('#', |pixel| format!("{:02x}", pixel >> 24))
    }
    pub unsafe fn colors(&self) -> String {
        self.rows('#', |pixel| format!("{pixel:08x}"))
    }
    pub unsafe fn pixel(&self, x: i32, y: i32) -> u32 {
        self.bits.add((y * self.width + x) as usize).read()
    }
}
impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            free(self.white);
            free(self.target);
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

/// Vergleicht wie `same`, aber mit etwas Spielraum: Zeilen mit `#` sind Bildpunkte, jeder Farbwert darf um `most` abweichen, und davon höchstens
/// jeder fünfzigste um mehr als 2. Läuft eine Kante genau durch eine geprüfte Stelle, kippt ein einzelner Punkt auch einmal ganz. Das darf im
/// ganzen Bild höchstens bei einem von tausend Werten sein. In Zeilen mit `~` dürfen Kommazahlen um 0,02 abweichen, größere um ein Tausendstel. Alles andere muss genau stimmen.
pub fn alike(seen: &str, wanted: &str, most: u8) {
    let (mut wrong, mut worst, mut values, mut far, mut flipped) = (0, 0u8, 0, 0, 0);
    for (seen, wanted) in seen.lines().zip(wanted.lines()) {
        let fine = match (seen.strip_prefix('#'), wanted.strip_prefix('#')) {
            (Some(one), Some(other)) if one.len() == other.len() => {
                let bytes = |text: &str| (0..text.len() / 2).map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<_>>();
                let apart: Vec<u8> = bytes(one).iter().zip(bytes(other)).map(|(a, b)| a.abs_diff(b)).collect();
                (values, far) = (values + apart.len(), far + apart.iter().filter(|&&apart| apart > 2).count());
                worst = apart.iter().copied().fold(worst, u8::max);
                let own = apart.iter().filter(|&&apart| apart > most).count();
                flipped += own;
                own <= 2
            }
            _ => seen == wanted || seen.starts_with('~') && close(seen, wanted),
        };
        if !fine {
            wrong += 1;
            crate::say!("{seen}\n  statt: {wanted}");
        }
    }
    assert!(wrong == 0 && seen.lines().count() == wanted.lines().count(), "{wrong} Zeilen anders");
    assert!(far * 50 <= values && flipped * 1000 <= values, "{far} von {values} Farbwerten daneben, {flipped} stark");
    crate::say!("Farbwerte: {values}, mehr als 2 daneben: {far}, höchstens {worst}, stark: {flipped}");
}
fn close(seen: &str, wanted: &str) -> bool {
    let parts = |text: &str| text.split(|c: char| c.is_whitespace() || "(),|[]".contains(c)).filter(|part| !part.is_empty()).map(String::from).collect::<Vec<_>>();
    let (seen, wanted) = (parts(seen), parts(wanted));
    seen.len() == wanted.len() && seen.iter().zip(&wanted).all(|(a, b)| a == b || match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(one), Ok(other)) if b.contains('.') => (one - other).abs() <= (other.abs() / 1000.0).max(0.02),
        _ => false,
    })
}

static FONT: &[u8] = include_bytes!("../../../grafik/schrift/UwUSans-Regular.ttf");
/// Lader und Datei zugleich. Es gibt nur diese eine Schrift.
#[repr(C)]
struct Loader(*const usize);
unsafe extern "system" fn any(this: *mut Loader, kind: *const Guid, result: *mut *mut Loader) -> u32 {
    // IUnknown, Lader, Datei, Aufzählung und Sammlung. Nach neueren Schnittstellen wird auch gefragt, die gibt es hier nicht.
    let refused = ![0, 0x727c_ad4e, 0x6d48_65fe, 0x7275_5049, 0xcca9_20e4].contains(&(*kind).0);
    result.write(if refused { null_mut() } else { this });
    if refused { 0x8000_4002 } else { 0 }
}
unsafe extern "system" fn count(_this: *mut Loader) -> u32 {
    1
}
unsafe extern "system" fn open(_this: *mut Loader, _key: *const u8, _size: u32, result: *mut *mut Loader) -> u32 {
    let table = Box::leak(Box::new([any as *const () as usize, count as *const () as usize, count as *const () as usize, read as *const () as usize,
        done as *const () as usize, size as *const () as usize, time as *const () as usize]));
    result.write(Box::into_raw(Box::new(Loader(table.as_ptr()))));
    0
}
unsafe extern "system" fn read(_this: *mut Loader, start: *mut *const u8, from: u64, size: u64, context: *mut *mut ()) -> u32 {
    context.write(null_mut());
    let part = FONT.get(from as usize..(from + size) as usize);
    start.write(part.map_or(null(), <[u8]>::as_ptr));
    if part.is_some() { 0 } else { 0x8000_4005 }
}
unsafe extern "system" fn done(_this: *mut Loader, _context: *mut ()) {}
unsafe extern "system" fn size(_this: *mut Loader, size: *mut u64) -> u32 {
    size.write(FONT.len() as u64);
    0
}
unsafe extern "system" fn time(_this: *mut Loader, time: *mut u64) -> u32 {
    time.write(0);
    0
}
/// Sammlung mit nur dieser Schrift: erst der Lader, dann die Aufzählung
unsafe extern "system" fn list(_this: *mut Loader, factory: Object, _key: *const u8, _size: u32, result: *mut *mut Files) -> u32 {
    let table = Box::leak(Box::new([any as *const () as usize, count as *const () as usize, count as *const () as usize, next as *const () as usize,
        current as *const () as usize]));
    result.write(Box::into_raw(Box::new(Files { table: table.as_ptr(), factory, seen: 0 })));
    0
}
#[repr(C)]
struct Files {
    table: *const usize,
    factory: Object,
    seen: u32,
}
unsafe extern "system" fn next(this: *mut Files, more: *mut i32) -> u32 {
    (*this).seen += 1;
    more.write(((*this).seen == 1).into());
    0
}
unsafe extern "system" fn current(this: *mut Files, result: *mut Object) -> u32 {
    let (status, file) = file((*this).factory);
    result.write(file);
    status
}
unsafe fn loader() -> *mut Loader {
    static mut ONLY: *mut Loader = null_mut();
    if ONLY.is_null() {
        let table = Box::leak(Box::new([any as *const () as usize, count as *const () as usize, count as *const () as usize, open as *const () as usize]));
        ONLY = Box::into_raw(Box::new(Loader(table.as_ptr())));
    }
    ONLY
}
unsafe fn file(factory: Object) -> (u32, Object) {
    made!(factory, 8; (*const u8, u32, *mut Loader); b"UwU".as_ptr(), 3, loader())
}
/// Eine eigene Fabrik von DirectWrite, die unsere Schrift kennt
pub unsafe fn writer() -> Object {
    let mut factory = null_mut();
    assert!(DWriteCreateFactory(1, &WRITE, &mut factory) == 0);
    assert!(method!(factory, 13; (*mut Loader) -> u32; loader()) == 0);
    factory
}
pub unsafe fn face(writer: Object) -> Object {
    let (status, file) = file(writer);
    assert!(status == 0, "Schriftdatei {status:x}");
    const TRUETYPE: u32 = 1;
    let (status, face) = made!(writer, 9; (u32, u32, *const Object, u32, u32); TRUETYPE, 1, &file, 0, 0);
    assert!(status == 0, "Schrift {status:x}");
    free(file);
    face
}
/// Die Sammlung, in der es nur „UwU Sans“ gibt
pub unsafe fn collection(writer: Object) -> Object {
    let table = Box::leak(Box::new([any as *const () as usize, count as *const () as usize, count as *const () as usize, list as *const () as usize]));
    let loader = Box::into_raw(Box::new(Loader(table.as_ptr())));
    assert!(method!(writer, 5; (*mut Loader) -> u32; loader) == 0);
    let (status, collection) = made!(writer, 4; (*mut Loader, *const u8, u32); loader, b"UwU".as_ptr(), 3);
    assert!(status == 0, "Sammlung {status:x}");
    collection
}
/// DWRITE_GLYPH_RUN
#[repr(C)]
pub struct Run {
    pub face: Object,
    pub size: f32,
    pub count: u32,
    pub glyphs: *const u16,
    pub steps: *const f32,
    pub offsets: *const [f32; 2],
    pub sideways: i32,
    pub level: u32,
}
