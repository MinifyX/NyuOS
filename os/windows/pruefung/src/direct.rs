// SPDX-License-Identifier: GPL-2.0-or-later
//! Direct2D, gezeichnet mit dem Prozessor. Läuft genauso auf echtem Windows, `direct.txt` ist von dort.
use crate::{ink::*, made, method};
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};
use nt::Word;

#[bridge::import]
#[link(name = "d2d1", kind = "raw-dylib")]
extern "system" {
    fn D2D1MakeRotateMatrix(angle: f32, center: Spot, matrix: *mut [f32; 6]);
    fn D2D1MakeSkewMatrix(x: f32, y: f32, center: Spot, matrix: *mut [f32; 6]);
    fn D2D1IsMatrixInvertible(matrix: *const [f32; 6]) -> i32;
    fn D2D1InvertMatrix(matrix: *mut [f32; 6]) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn CreateWindowExW(more: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: Word, menu: Word, module: Word, own: *const u8) -> Word;
    fn DestroyWindow(window: Word) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn SetPixel(dc: Word, x: i32, y: i32, color: u32) -> u32;
    fn GetPixel(dc: Word, x: i32, y: i32) -> u32;
}
const INTEROP: Guid = Guid(0xe0db_51c3, 0x6f77, 0x4bae, [0xb3, 0xd5, 0xe4, 0x75, 0x09, 0xb3, 0x58, 0x38]);
const UNKNOWN: Guid = Guid(0, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const NONE: Object = null_mut();

/// Senke, die zählt und mitschreibt, was ankommt
#[repr(C)]
struct Sink {
    table: *const usize,
    text: String,
    figures: u32,
    curves: u32,
    /// Fläche der Dreiecke
    area: f32,
}
unsafe extern "system" fn hold(_this: *mut Sink) -> u32 {
    1
}
unsafe extern "system" fn query(_this: *mut Sink, _kind: *const Guid, result: *mut Object) -> u32 {
    result.write(null_mut());
    0x8000_4002
}
unsafe extern "system" fn number(_this: *mut Sink, _value: u32) {}
unsafe extern "system" fn begin(this: *mut Sink, from: Spot, hollow: u32) {
    (*this).figures += 1;
    (*this).text += &format!(" {}({:.2} {:.2})", if hollow == 0 { "voll" } else { "hohl" }, from.x, from.y);
}
unsafe extern "system" fn lines(this: *mut Sink, spots: *const Spot, count: u32) {
    core::slice::from_raw_parts(spots, count as usize).iter().for_each(|spot| (*this).text += &format!(" ({:.2} {:.2})", spot.x, spot.y));
}
unsafe extern "system" fn curves(this: *mut Sink, spots: *const [Spot; 3], count: u32) {
    (*this).curves += count;
    core::slice::from_raw_parts(spots, count as usize).iter().flatten().for_each(|spot| (*this).text += &format!(" [{:.2} {:.2}]", spot.x, spot.y));
}
unsafe extern "system" fn end(this: *mut Sink, closed: u32) {
    (*this).text += if closed == 1 { " zu" } else { " offen" };
}
unsafe extern "system" fn triangles(this: *mut Sink, all: *const [Spot; 3], count: u32) {
    for [a, b, c] in core::slice::from_raw_parts(all, count as usize) {
        (*this).area += ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)).abs() / 2.0;
    }
}
unsafe extern "system" fn close(_this: *mut Sink) -> u32 {
    0
}
static OUTLINES: Table<10> = Table([query as *const (), hold as *const (), hold as *const (), number as *const (), number as *const (), begin as *const (), lines as *const (),
    curves as *const (), end as *const (), close as *const ()]);
static TRIANGLES: Table<5> = Table([query as *const (), hold as *const (), hold as *const (), triangles as *const (), close as *const ()]);
struct Table<const N: usize>([*const (); N]);
unsafe impl<const N: usize> Sync for Table<N> {}
fn sink<const N: usize>(table: &'static Table<N>) -> Sink {
    Sink { table: table.0.as_ptr().cast(), text: String::new(), figures: 0, curves: 0, area: 0.0 }
}

/// D2D1_ARC_SEGMENT
#[repr(C)]
struct Arc {
    end: Spot,
    size: Spot,
    turn: f32,
    clockwise: u32,
    large: u32,
}
/// D2D1_LAYER_PARAMETERS
#[repr(C)]
struct Layer {
    area: [f32; 4],
    mask: Object,
    hard: u32,
    turn: [f32; 6],
    opacity: f32,
    brush: Object,
    options: u32,
}
const SAME: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
const FAR: f32 = 8_388_608.0;

/// Ein Pfad: die Senke bekommt `work`, danach wird geschlossen.
unsafe fn path(factory: Object, work: impl Fn(Object)) -> Object {
    let path = made!(factory, 10; (); ).1;
    let sink = made!(path, 17; (); ).1;
    work(sink);
    assert!(method!(sink, 9; () -> u32;) == 0);
    free(sink);
    path
}
unsafe fn polygon(factory: Object, winding: u32, spots: &[Spot]) -> Object {
    path(factory, |sink| {
        method!(sink, 3; (u32) -> (); winding);
        method!(sink, 5; (Spot, u32) -> (); spots[0], 0);
        method!(sink, 6; (*const Spot, u32) -> (); spots[1..].as_ptr(), spots.len() as u32 - 1);
        method!(sink, 8; (u32) -> (); 1);
    })
}
unsafe fn curved(factory: Object) -> Object {
    path(factory, |sink| {
        method!(sink, 5; (Spot, u32) -> (); at(3.0, 5.0), 0);
        method!(sink, 14; (*const Arc) -> (); &Arc { end: at(13.0, 4.0), size: at(6.0, 4.0), turn: 30.0, clockwise: 1, large: 0 });
        method!(sink, 12; (*const [Spot; 2]) -> (); &[at(16.0, 12.0), at(9.0, 13.0)]);
        method!(sink, 11; (*const [Spot; 3]) -> (); &[at(7.0, 9.0), at(5.0, 14.0), at(2.5, 12.0)]);
        method!(sink, 8; (u32) -> (); 1);
    })
}
/// D2D1_STROKE_STYLE_PROPERTIES: Anfang, Ende, Striche, Ecken, Spitze, Muster, Versatz
unsafe fn style(factory: Object, ends: [u32; 3], join: u32, tip: f32, pattern: u32, offset: f32, own: &[f32]) -> (u32, Object) {
    let about = [ends[0], ends[1], ends[2], join, tip.to_bits(), pattern, offset.to_bits()];
    made!(factory, 11; (*const [u32; 7], *const f32, u32); &about, if own.is_empty() { null() } else { own.as_ptr() }, own.len() as u32)
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let mut factory = null_mut();
    for (kind, interface) in [(2, &FACTORY), (0, &WRITE), (1, &UNKNOWN), (0, &FACTORY)] {
        let status = D2D1CreateFactory(kind, interface, null(), &mut factory);
        out += &format!("Fabrik {kind}: {status:x} {}\n", !factory.is_null());
    }
    matrices(&mut out);
    shapes(factory, &mut out);
    joined(factory, &mut out);
    strokes(factory, &mut out);
    things(factory, &mut out);
    faults(factory, &mut out);
    pictures(factory, &mut out);
    layers(factory, &mut out);
    windows(factory, &mut out);
    letters(factory, &mut out);
    out += &format!("Übrig: {}\n", free(factory));
    out
}

unsafe fn matrices(out: &mut String) {
    let mut matrix = [0.0f32; 6];
    for angle in [30.0, 90.0, -400.0] {
        D2D1MakeRotateMatrix(angle, at(3.0, 5.0), &mut matrix);
        *out += &format!("~Drehen {angle}: {matrix:.3?}\n");
    }
    D2D1MakeSkewMatrix(20.0, -10.0, at(3.0, 5.0), &mut matrix);
    *out += &format!("~Neigen: {matrix:.3?}\n");
    let done = D2D1InvertMatrix(&mut matrix);
    *out += &format!("~Umkehren {done}: {matrix:.3?}\n");
    let mut flat = [1.0f32, 2.0, 2.0, 4.0, 0.0, 0.0];
    *out += &format!("Flach: {} {} {flat:?}\n", D2D1IsMatrixInvertible(&flat), D2D1InvertMatrix(&mut flat.clone()));
    flat[3] = 5.0;
    *out += &format!("Nicht flach: {}\n", D2D1IsMatrixInvertible(&flat));
}

unsafe fn shapes(factory: Object, out: &mut String) {
    macro_rules! say { ($($part:tt)*) => { { *out += &format!($($part)*); out.push('\n'); } } }
    let ellipse = made!(factory, 7; (*const [f32; 4]); &[10.0, 8.0, 9.0, 6.0]).1;
    let rectangle = made!(factory, 5; (*const [f32; 4]); &[1.0, 2.0, 11.0, 7.0]).1;
    let rounded = made!(factory, 6; (*const [f32; 6]); &[1.0, 2.0, 11.0, 7.0, 3.0, 2.0]).1;
    let curved = curved(factory);
    let open = path(factory, |sink| {
        method!(sink, 5; (Spot, u32) -> (); at(1.0, 1.0), 1);
        method!(sink, 10; (Spot) -> (); at(8.0, 1.0));
        method!(sink, 10; (Spot) -> (); at(8.0, 6.0));
        method!(sink, 8; (u32) -> (); 0);
    });
    let moved = made!(factory, 9; (Object, *const [f32; 6]); ellipse, &[0.5, 0.25, -0.5, 1.0, 3.0, 4.0]).1;
    let group = made!(factory, 8; (u32, *const Object, u32); 0, [ellipse, rectangle].as_ptr(), 2).1;
    let empty = path(factory, |_| {});
    let slanted = [1.0f32, 0.5, 0.0, 2.0, 5.0, 0.0];
    for (name, shape) in [("Ellipse", ellipse), ("Rechteck", rectangle), ("Rund", rounded), ("Pfad", curved), ("Offen", open), ("Verschoben", moved), ("Gruppe", group), ("Leer", empty)] {
        let mut area = [7.0f32; 4];
        for (turn, how) in [(null(), "so"), (&raw const slanted, "schräg")] {
            let status = method!(shape, 4; (*const [f32; 6], *mut [f32; 4]) -> u32; turn, &mut area);
            say!("~{name} {how}: {status:x} {area:.3?}");
        }
        let status = method!(shape, 5; (f32, Object, *const [f32; 6], f32, *mut [f32; 4]) -> u32; 2.0, NONE, null(), 0.01, &mut area);
        say!("~  mit Rand: {status:x} {area:.2?}");
        let (mut size, mut length) = (7.0f32, 7.0f32);
        let one = method!(shape, 13; (*const [f32; 6], f32, *mut f32) -> u32; null(), 0.001, &mut size);
        let two = method!(shape, 14; (*const [f32; 6], f32, *mut f32) -> u32; null(), 0.001, &mut length);
        say!("~  Fläche {one:x} {size:.2}, Länge {two:x} {length:.2}");
        for far in [-1.0f32, 5.0, 1000.0] {
            let (mut spot, mut way) = (at(7.0, 7.0), at(7.0, 7.0));
            let status = method!(shape, 15; (f32, *const [f32; 6], f32, *mut Spot, *mut Spot) -> u32; far, null(), 0.001, &mut spot, &mut way);
            say!("~  bei {far:.0}: {status:x} {:.2} {:.2} {:.2} {:.2}", spot.x, spot.y, way.x, way.y);
        }
        for only_lines in [0, 1] {
            let mut sink = sink(&OUTLINES);
            let status = method!(shape, 9; (u32, *const [f32; 6], f32, *mut Sink) -> u32; only_lines, null(), 0.25, &mut sink);
            say!("~  einfach {status:x}{}", sink.text);
        }
        let mut filled = sink(&TRIANGLES);
        let status = method!(shape, 10; (*const [f32; 6], f32, *mut Sink) -> u32; null(), 0.001, &mut filled);
        say!("Dreiecke {status:x} {}", (filled.area - size).abs() < 0.5);
        let mut around = sink(&OUTLINES);
        let status = method!(shape, 12; (*const [f32; 6], f32, *mut Sink) -> u32; null(), 0.01, &mut around);
        say!("Umriss {status:x} {}", around.figures);
        let inside: Vec<i32> = [at(2.0, 3.0), at(10.0, 8.0), at(6.0, 5.0), at(1.0, 2.0), at(11.0, 7.0), at(1.0, 1.0)].iter().map(|&spot| {
            let mut contains = 7;
            method!(shape, 7; (Spot, *const [f32; 6], f32, *mut i32) -> u32; spot, null(), 0.25, &mut contains);
            contains
        }).collect();
        let near: Vec<i32> = [at(2.0, 2.5), at(10.0, 8.0), at(8.5, 1.4), at(1.0, 0.0), at(8.0, 7.2)].iter().map(|&spot| {
            let mut contains = 7;
            method!(shape, 6; (Spot, f32, Object, *const [f32; 6], f32, *mut i32) -> u32; spot, 2.0, NONE, null(), 0.25, &mut contains);
            contains
        }).collect();
        say!("Treffer {inside:?} {near:?}");
    }
    let (mut segments, mut figures) = (7u32, 7u32);
    method!(curved, 19; (*mut u32) -> u32; &mut segments);
    method!(curved, 20; (*mut u32) -> u32; &mut figures);
    say!("Stücke {segments} {figures}, Gruppe {} {}", method!(group, 17; () -> u32;), method!(group, 18; () -> u32;));
    let (mut around, mut about, mut turn) = ([0.0f32; 4], [0.0f32; 6], [0.0f32; 6]);
    method!(rectangle, 17; (*mut [f32; 4]) -> (); &mut around);
    method!(rounded, 17; (*mut [f32; 6]) -> (); &mut about);
    say!("Werte {around:?} {about:?}");
    method!(ellipse, 17; (*mut [f32; 4]) -> (); &mut around);
    method!(moved, 18; (*mut [f32; 6]) -> (); &mut turn);
    let mut source = null_mut();
    method!(moved, 17; (*mut Object) -> (); &mut source);
    say!("Werte {around:?} {turn:?} {}", source == ellipse);
    free(source);
    let mut parts = [null_mut(); 3];
    method!(group, 19; (*mut Object, u32) -> (); parts.as_mut_ptr(), 3);
    say!("Teile {} {} {}", parts[0] == ellipse, parts[1] == rectangle, parts[2].is_null());
    parts.into_iter().for_each(|part| { free(part); });
    // Wie oft darf ein Pfad auf- und zugemacht werden?
    let twice = made!(factory, 10; (); ).1;
    let mut count = 7u32;
    say!("Vor dem Öffnen: {:x} {count}", method!(twice, 19; (*mut u32) -> u32; &mut count));
    let (first, sink) = made!(twice, 17; (); );
    let (second, _) = made!(twice, 17; (); );
    say!("Offen: {first:x} {second:x} {:x}", method!(twice, 4; (*const [f32; 6], *mut [f32; 4]) -> u32; null(), &mut around));
    method!(sink, 5; (Spot, u32) -> (); at(1.0, 1.0), 0);
    say!("Ohne Ende: {:x}", method!(sink, 9; () -> u32;));
    say!("Danach: {:x} {:x}", method!(sink, 9; () -> u32;), method!(twice, 19; (*mut u32) -> u32; &mut count));
    free(sink);
    for area in [[f32::NAN, 0.0, 1.0, 1.0], [5.0, 5.0, 1.0, 1.0]] {
        let (status, shape) = made!(factory, 5; (*const [f32; 4]); &area);
        say!("Kaputt: {status:x}");
        free(shape);
    }
    for shape in [twice, empty, group, moved, open, curved, rounded, rectangle, ellipse] {
        free(shape);
    }
}

/// Zwei Formen zusammen
unsafe fn joined(factory: Object, out: &mut String) {
    let ring = polygon(factory, 0, &[at(0.0, 0.0), at(10.0, 0.0), at(10.0, 10.0), at(0.0, 10.0)]);
    let beside = polygon(factory, 0, &[at(5.0, 5.0), at(15.0, 5.0), at(10.0, 15.0)]);
    let inside = polygon(factory, 0, &[at(2.0, 2.0), at(4.0, 2.0), at(3.0, 4.0)]);
    let away = polygon(factory, 0, &[at(20.0, 20.0), at(22.0, 20.0), at(21.0, 22.0)]);
    let star = polygon(factory, 0, &[at(5.0, 0.0), at(8.0, 10.0), at(0.0, 3.5), at(10.0, 3.5), at(2.0, 10.0)]);
    let full = polygon(factory, 1, &[at(5.0, 0.0), at(8.0, 10.0), at(0.0, 3.5), at(10.0, 3.5), at(2.0, 10.0)]);
    let round = made!(factory, 7; (*const [f32; 4]); &[5.0, 5.0, 4.0, 4.0]).1;
    let size = |shape: Object| {
        let mut size = 0.0f32;
        method!(shape, 13; (*const [f32; 6], f32, *mut f32) -> u32; null(), 0.001, &mut size);
        size
    };
    *out += &format!("~Stern {:.2}, voll {:.2}\n", size(star), size(full));
    for (name, one, other) in [("daneben", ring, beside), ("darin", ring, inside), ("weg", ring, away), ("umgekehrt", inside, ring), ("gleich", ring, ring), ("Stern", ring, star), ("Kreis", ring, round),
        ("Stern und Kreis", star, round)] {
        let mut relation = 7u32;
        let status = method!(one, 8; (Object, *const [f32; 6], f32, *mut u32) -> u32; other, null(), 0.01, &mut relation);
        let mut sizes = Vec::new();
        for mode in 0..4 {
            let both = made!(factory, 10; (); ).1;
            let sink = made!(both, 17; (); ).1;
            let done = method!(one, 11; (Object, u32, *const [f32; 6], f32, Object) -> u32; other, mode, null(), 0.001, sink);
            let closed = method!(sink, 9; () -> u32;);
            sizes.push(format!("{done:x} {closed:x} {:.2}", size(both)));
            free(sink);
            free(both);
        }
        *out += &format!("~{name}: {status:x} {relation} {}\n", sizes.join(" "));
    }
    for shape in [ring, beside, inside, away, star, full, round] {
        free(shape);
    }
}

unsafe fn strokes(factory: Object, out: &mut String) {
    macro_rules! say { ($($part:tt)*) => { { *out += &format!($($part)*); out.push('\n'); } } }
    for (what, one) in [("eigene ohne Liste", style(factory, [0; 3], 0, 1.0, 5, 0.0, &[])), ("Liste ohne eigene", style(factory, [0; 3], 0, 1.0, 1, 0.0, &[1.0])),
        ("negativ", style(factory, [0; 3], 0, 1.0, 5, 0.0, &[1.0, -1.0])), ("Spitze 0", style(factory, [0; 3], 0, 0.0, 0, 0.0, &[])), ("falsches Ende", style(factory, [4, 0, 0], 0, 1.0, 0, 0.0, &[])),
        ("falsche Ecke", style(factory, [0; 3], 4, 1.0, 0, 0.0, &[])), ("nur Nullen", style(factory, [0; 3], 0, 1.0, 5, 0.0, &[0.0, 0.0])), ("ungerade", style(factory, [0; 3], 0, 1.0, 5, 0.0, &[1.0, 2.0, 3.0]))] {
        say!("Linienart {what}: {:x}", one.0);
        free(one.1);
    }
    for pattern in 0..5 {
        let (status, style) = style(factory, [1, 2, 3], 2, 4.0, pattern, 0.5, &[]);
        let count = method!(style, 11; () -> u32;);
        let mut dashes = [7.0f32; 7];
        method!(style, 12; (*mut f32, u32) -> (); dashes.as_mut_ptr(), 7);
        say!("Muster {pattern}: {status:x} {count} {dashes:?} {} {} {} {} {} {} {}", method!(style, 4; () -> u32;), method!(style, 5; () -> u32;), method!(style, 6; () -> u32;),
            method!(style, 7; () -> f32;), method!(style, 8; () -> u32;), method!(style, 9; () -> f32;), method!(style, 10; () -> u32;));
        free(style);
    }
    let sheet = Sheet::new(factory, 26, 18, PREMULTIPLIED);
    let angle = path(factory, |sink| {
        method!(sink, 5; (Spot, u32) -> (); at(4.0, 14.0), 1);
        method!(sink, 10; (Spot) -> (); at(10.0, 4.0));
        method!(sink, 10; (Spot) -> (); at(13.0, 13.0));
        method!(sink, 10; (Spot) -> (); at(22.0, 11.0));
        method!(sink, 8; (u32) -> (); 0);
    });
    for (ends, join, tip) in [([0, 0, 0], 0, 10.0), ([1, 3, 0], 1, 10.0), ([2, 1, 0], 2, 10.0), ([3, 2, 0], 0, 1.2), ([0, 0, 0], 3, 1.2)] {
        let style = style(factory, ends, join, tip, 0, 0.0, &[]).1;
        sheet.fresh();
        sheet.draw(angle, sheet.white, 3.0, style);
        let mut area = [0.0f32; 4];
        method!(angle, 5; (f32, Object, *const [f32; 6], f32, *mut [f32; 4]) -> u32; 3.0, style, null(), 0.01, &mut area);
        let status = sheet.end().0;
        say!("~Winkel {ends:?} {join} {tip:.1}: {status:x} {area:.2?}");
        *out += &sheet.cover();
        free(style);
    }
    let round = made!(factory, 7; (*const [f32; 4]); &[13.0, 9.0, 10.0, 6.5]).1;
    for (ends, pattern, offset, own) in [([0, 0, 0], 1, 0.0, &[][..]), ([0, 0, 2], 3, 1.0, &[]), ([2, 1, 3], 5, 0.7, &[3.0, 2.5, 0.0, 2.5]), ([1, 1, 1], 2, 0.0, &[])] {
        let style = style(factory, ends, 0, 10.0, pattern, offset, own).1;
        sheet.fresh();
        sheet.draw(if pattern == 1 { round } else { angle }, sheet.white, 1.5, style);
        say!("Striche {pattern}: {:x}", sheet.end().0);
        *out += &sheet.cover();
        free(style);
    }
    sheet.fresh();
    method!(sheet.target, 15; (Spot, Spot, Object, f32, Object) -> (); at(2.0, 2.0), at(20.0, 9.0), sheet.white, 3.0, NONE);
    method!(sheet.target, 16; (*const [f32; 4], Object, f32, Object) -> (); &[1.5, 9.5, 12.5, 16.25], sheet.white, 1.0, NONE);
    method!(sheet.target, 18; (*const [f32; 6], Object, f32, Object) -> (); &[14.0, 10.0, 24.0, 16.0, 3.0, 2.0], sheet.white, 1.0, NONE);
    method!(sheet.target, 20; (*const [f32; 4], Object, f32, Object) -> (); &[20.0, 4.0, 4.0, 3.0], sheet.white, 1.5, NONE);
    say!("Linien: {:x}", sheet.end().0);
    *out += &sheet.cover();
    // Der Strich verzerrt sich mit.
    sheet.fresh();
    sheet.turn([1.5, 0.3, -0.4, 0.6, 4.0, 1.0]);
    method!(sheet.target, 16; (*const [f32; 4], Object, f32, Object) -> (); &[2.0, 2.0, 12.0, 14.0], sheet.white, 2.0, NONE);
    say!("Schräg: {:x}", sheet.end().0);
    *out += &sheet.cover();
    sheet.turn(SAME);
    free(round);
    free(angle);
}

/// Was die Objekte über sich sagen
unsafe fn things(factory: Object, out: &mut String) {
    macro_rules! say { ($($part:tt)*) => { { *out += &format!($($part)*); out.push('\n'); } } }
    let sheet = Sheet::new(factory, 20, 12, PREMULTIPLIED);
    let target = sheet.target;
    let (mut size, mut pixels, mut format, mut dots) = (at(7.0, 7.0), [7u32; 2], [7u32; 2], [7.0f32; 2]);
    // Strukturen kommen über einen Platz zurück, den der Aufrufer nennt.
    let same = method!(target, 53; (*mut Spot) -> *mut Spot; &mut size) == &raw mut size;
    method!(target, 54; (*mut [u32; 2]) -> *mut [u32; 2]; &mut pixels);
    method!(target, 50; (*mut [u32; 2]) -> *mut [u32; 2]; &mut format);
    let [x, y] = &mut dots;
    method!(target, 52; (*mut f32, *mut f32) -> (); x, y);
    say!("Fläche {same} {size:?} {pixels:?} {format:?} {dots:?} {}", method!(target, 55; () -> u32;));
    method!(target, 51; (f32, f32) -> (); 144.0, 192.0);
    method!(target, 53; (*mut Spot) -> *mut Spot; &mut size);
    let [x, y] = &mut dots;
    method!(target, 52; (*mut f32, *mut f32) -> (); x, y);
    say!("Feiner {size:?} {dots:?}");
    method!(target, 51; (f32, f32) -> (); 96.0, -5.0);
    let [x, y] = &mut dots;
    method!(target, 52; (*mut f32, *mut f32) -> (); x, y);
    say!("Unsinn {dots:?}");
    method!(target, 51; (f32, f32) -> (); 0.0, 0.0);
    let [x, y] = &mut dots;
    method!(target, 52; (*mut f32, *mut f32) -> (); x, y);
    say!("Vorgabe {}", dots[0] == dots[1]);
    method!(target, 51; (f32, f32) -> (); 96.0, 96.0);
    for wanted in [[1u32, 87, 1, 0, 0, 0, 0], [0, 0, 0, 0, 0, 0, 0], [1, 28, 1, 0, 0, 0, 0], [1, 65, 1, 0, 0, 0, 0], [2, 87, 1, 0, 0, 0, 0]] {
        *out += &format!(" {}", method!(target, 56; (*const [u32; 7]) -> i32; &wanted));
    }
    out.push('\n');
    let mut color = [7.0f32; 4];
    let brush = made!(target, 8; (*const [f32; 4], *const [f32; 7]); &[0.25, 0.5, 2.0, 0.75], &[0.5, 1.0, 0.0, 0.0, 1.0, 3.0, 4.0]).1;
    method!(brush, 9; (*mut [f32; 4]) -> *mut [f32; 4]; &mut color);
    let mut turn = [7.0f32; 6];
    method!(brush, 7; (*mut [f32; 6]) -> (); &mut turn);
    say!("Pinsel {color:?} {} {turn:?}", method!(brush, 6; () -> f32;));
    method!(brush, 4; (f32) -> (); 1.5);
    say!("Deckkraft {}", method!(brush, 6; () -> f32;));
    let mut own = null_mut();
    method!(brush, 3; (*mut Object) -> (); &mut own);
    say!("Fabrik {}", own == factory);
    free(own);
    free(brush);
    for (count, stops) in [(1u32, &[0.3f32, 1.0, 0.0, 0.0, 1.0][..]), (2, &[0.8, 1.0, 0.0, 0.0, 1.0, 0.2, 0.0, 1.0, 0.0, 1.0])] {
        let (status, all) = made!(target, 9; (*const f32, u32, u32, u32); stops.as_ptr(), count, 0, 1);
        if all.is_null() {
            say!("Verlauf {count}: {status:x}");
            continue;
        }
        let mut told = [7.0f32; 10];
        method!(all, 5; (*mut f32, u32) -> (); told.as_mut_ptr(), 2);
        say!("Verlauf {count}: {status:x} {} {told:?} {} {}", method!(all, 4; () -> u32;), method!(all, 6; () -> u32;), method!(all, 7; () -> u32;));
        let line = made!(target, 10; (*const [f32; 4], *const u8, Object); &[1.0, 2.0, 3.0, 4.0], null(), all).1;
        let (mut from, mut to) = (at(0.0, 0.0), at(0.0, 0.0));
        method!(line, 10; (*mut Spot) -> *mut Spot; &mut from);
        method!(line, 9; (Spot) -> (); at(8.0, 9.0));
        method!(line, 11; (*mut Spot) -> *mut Spot; &mut to);
        let ring = made!(target, 11; (*const [f32; 6], *const u8, Object); &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], null(), all).1;
        let mut middle = at(0.0, 0.0);
        method!(ring, 13; (*mut Spot) -> *mut Spot; &mut middle);
        say!("  {from:?} {to:?} {middle:?} {} {}", method!(ring, 14; () -> f32;), method!(ring, 15; () -> f32;));
        free(ring);
        free(line);
        free(all);
    }
    // Bilder: Größe, Aufbau und Punkte je Zoll
    for (area, format, dots) in [([4u32, 2], [87u32, 1u32], 0.0f32), ([4, 2], [87, 3], 192.0), ([4, 2], [87, 0], 0.0), ([4, 2], [87, 2], 0.0), ([4, 2], [28, 1], 0.0), ([4, 2], [65, 1], 0.0), ([4, 2], [65, 2], 0.0), ([4, 2], [65, 3], 0.0),
        ([4, 2], [0, 0], 0.0), ([4, 2], [88, 3], 0.0), ([4, 2], [2, 1], 0.0), ([0, 2], [87, 1], 0.0), ([9_000_000, 2], [87, 1], 0.0)] {
        let (status, image) = made!(target, 4; ([u32; 2], *const u8, u32, *const [u32; 4]); area, null(), 0, &[format[0], format[1], dots.to_bits(), dots.to_bits()]);
        if status != 0 {
            say!("Bild {area:?} {format:?}: {status:x} {}", image.is_null());
            continue;
        }
        let (mut told, mut dots) = ([7u32; 2], [0.0f32; 2]);
        method!(image, 4; (*mut Spot) -> *mut Spot; &mut size);
        method!(image, 5; (*mut [u32; 2]) -> *mut [u32; 2]; &mut pixels);
        method!(image, 6; (*mut [u32; 2]) -> *mut [u32; 2]; &mut told);
        let [x, y] = &mut dots;
        method!(image, 7; (*mut f32, *mut f32) -> (); x, y);
        say!("Bild {area:?} {format:?}: {size:?} {pixels:?} {told:?} {dots:?}");
        free(image);
    }
    let (status, smaller) = made!(target, 12; (*const Spot, *const [u32; 2], *const [u32; 2], u32); null(), null(), null(), 0);
    method!(smaller, 54; (*mut [u32; 2]) -> *mut [u32; 2]; &mut pixels);
    method!(smaller, 50; (*mut [u32; 2]) -> *mut [u32; 2]; &mut format);
    say!("Dazu {status:x} {pixels:?} {format:?}");
    free(smaller);
    for (area, dots) in [(Some(at(5.5, 3.25)), None), (Some(at(5.0, 3.0)), Some([10u32, 12])), (None, Some([10, 12]))] {
        let smaller = made!(target, 12; (*const Spot, *const [u32; 2], *const [u32; 2], u32); area.as_ref().map_or(null(), |area| area), dots.as_ref().map_or(null(), |dots| dots), null(), 0).1;
        let mut each = [0.0f32; 2];
        method!(smaller, 54; (*mut [u32; 2]) -> *mut [u32; 2]; &mut pixels);
        method!(smaller, 53; (*mut Spot) -> *mut Spot; &mut size);
        let [x, y] = &mut each;
        method!(smaller, 52; (*mut f32, *mut f32) -> (); x, y);
        let (status, image) = made!(smaller, 57; (); );
        say!("~Dazu {pixels:?} {:.2} {:.2} {:.2} {:.2} {status:x}", size.x, size.y, each[0], each[1]);
        free(image);
        free(smaller);
    }
    // Zustand merken und zurückholen
    let block = made!(factory, 12; (*const u8, Object); null(), NONE).1;
    #[repr(C)]
    #[derive(Debug, Default)]
    struct State {
        smooth: [u32; 2],
        marks: [u64; 2],
        turn: [f32; 6],
    }
    let mut state = State::default();
    method!(block, 4; (*mut State) -> (); &mut state);
    say!("Zustand {state:?}");
    method!(target, 38; (u64, u64) -> (); 0x1_0000_0002, 3);
    method!(target, 34; (u32) -> (); 2);
    method!(target, 32; (u32) -> (); 1);
    sheet.turn([1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    method!(target, 43; (Object) -> (); block);
    method!(target, 32; (u32) -> (); 0);
    sheet.turn(SAME);
    method!(block, 4; (*mut State) -> (); &mut state);
    say!("Gemerkt {state:?} {} {}", method!(target, 33; () -> u32;), method!(target, 35; () -> u32;));
    method!(target, 44; (Object) -> (); block);
    method!(target, 31; (*mut [f32; 6]) -> (); &mut turn);
    say!("Zurück {turn:?} {}", method!(target, 33; () -> u32;));
    free(block);
}

/// Fehler zeigen sich erst am Ende, mit den Marken der Stelle.
unsafe fn faults(factory: Object, out: &mut String) {
    let mut other = null_mut();
    D2D1CreateFactory(0, &FACTORY, null(), &mut other);
    let (sheet, foreign) = (Sheet::new(factory, 8, 4, PREMULTIPLIED), Sheet::new(other, 8, 4, PREMULTIPLIED));
    let target = sheet.target;
    let whole = [0.0, 0.0, 8.0, 4.0];
    let mut say = |what: &str, end: (u32, u64, u64)| *out += &format!("{what}: {:x} {} {} {:08x}\n", end.0, end.1, end.2, sheet.pixel(3, 2));
    let mark = |first: u64| method!(target, 38; (u64, u64) -> (); first, first + 1);
    say("Ende ohne Anfang", sheet.end());
    sheet.rectangle(whole, sheet.white);
    say("Malen ohne Anfang", sheet.end());
    sheet.fresh();
    sheet.begin();
    say("Zweimal angefangen", sheet.end());
    sheet.fresh();
    mark(5);
    method!(target, 46; () -> (););
    mark(7);
    sheet.rectangle(whole, sheet.white);
    say("Zu oft zurück", sheet.end());
    sheet.fresh();
    mark(9);
    method!(target, 45; (*const [f32; 4], u32) -> (); &whole, 0);
    say("Nicht zurück", sheet.end());
    sheet.fresh();
    mark(11);
    sheet.rectangle(whole, foreign.white);
    mark(13);
    say("Fremder Pinsel", sheet.end());
    sheet.fresh();
    sheet.rectangle(whole, sheet.white);
    say("Wieder gut", sheet.end());
    sheet.fresh();
    let (mut first, mut second) = (0u64, 0u64);
    method!(target, 41; () -> (););
    let status = method!(target, 42; (*mut u64, *mut u64) -> u32; &mut first, &mut second);
    say("Zwischendurch", (status, first, second));
    say("Danach", sheet.end());
    sheet.fresh();
    sheet.turn([0.0; 6]);
    sheet.rectangle(whole, sheet.white);
    say("Auf nichts", sheet.end());
    sheet.turn(SAME);
    sheet.fresh();
    sheet.rectangle([5.0, 3.0, 1.0, 1.0], sheet.white);
    say("Verkehrt herum", sheet.end());
    sheet.fresh();
    sheet.rectangle([f32::NAN, 0.0, 8.0, 4.0], sheet.white);
    say("Keine Zahl", sheet.end());
    sheet.begin();
    say("Leer", sheet.end());
    let color = sheet.color([0.0, 0.0, 1.0, 0.5]);
    sheet.paint_all(0xff80_8080);
    sheet.begin();
    sheet.rectangle(whole, color);
    say("Über das Bild", sheet.end());
    free(color);
    let unbound = made!(factory, 16; (*const [u32; 7]); &[1, 87, 1, 0, 0, 0, 0]).1;
    method!(unbound, 48; () -> (););
    *out += &format!("Ohne Bild: {:x}\n", method!(unbound, 49; (*mut u64, *mut u64) -> u32; null_mut(), null_mut()));
    free(unbound);
    // Ohne Durchsicht
    let solid = Sheet::new(factory, 8, 4, 3);
    solid.paint_all(0x1280_8080);
    let color = solid.color([0.0, 0.0, 1.0, 0.5]);
    solid.begin();
    solid.rectangle([0.0, 0.0, 4.0, 4.0], color);
    *out += &format!("Ohne Durchsicht: {:x} {:06x} {:06x}\n", solid.end().0, solid.pixel(1, 1) & 0xff_ffff, solid.pixel(6, 1) & 0xff_ffff);
    free(color);
    for (what, wanted) in [("Aufbau 65", [1u32, 65, 1, 0, 0, 0, 0]), ("Aufbau 28", [1, 28, 1, 0, 0, 0, 0]), ("unbekannt", [1, 0, 0, 0, 0, 0, 0]), ("nur Durchsicht unbekannt", [1, 87, 0, 0, 0, 0, 0]), ("nicht verrechnet", [1, 87, 2, 0, 0, 0, 0])] {
        let (status, target) = made!(factory, 16; (*const [u32; 7]); &wanted);
        *out += &format!("Fläche {what}: {status:x}\n");
        free(target);
    }
    drop((sheet, foreign, solid));
    free(other);
}

unsafe fn pictures(factory: Object, out: &mut String) {
    macro_rules! show { ($sheet:expr, $how:ident, $($part:tt)*) => { { let status = $sheet.end().0; *out += &format!($($part)*); *out += &format!(": {status:x}\n"); *out += &$sheet.$how(); } } }
    let sheet = Sheet::new(factory, 20, 12, PREMULTIPLIED);
    let target = sheet.target;
    let half = sheet.color([0.2, 0.4, 0.6, 0.5]);
    sheet.fresh();
    sheet.rectangle([1.3, 1.4, 5.7, 4.6], half);
    sheet.rectangle([2.5, 2.0, 7.0, 5.0], half);
    method!(target, 19; (*const [f32; 6], Object) -> (); &[8.2, 1.0, 18.9, 10.5, 4.0, 3.0], half);
    show!(sheet, colors, "Rechtecke");
    for hard in [0u32, 1] {
        method!(target, 32; (u32) -> (); hard);
        sheet.fresh();
        method!(target, 21; (*const [f32; 4], Object) -> (); &[10.0, 6.0, 9.3, 5.2], sheet.white);
        show!(sheet, cover, "Ellipse {hard}");
        let star = polygon(factory, hard, &[at(9.0, 0.5), at(14.0, 11.5), at(1.0, 4.5), at(18.5, 4.0), at(4.0, 11.5)]);
        sheet.fresh();
        sheet.fill(star, sheet.white);
        show!(sheet, cover, "Stern {hard}");
        free(star);
    }
    method!(target, 32; (u32) -> (); 0);
    let shape = curved(factory);
    let turned = made!(factory, 9; (Object, *const [f32; 6]); shape, &[0.9, 0.2, -0.3, 0.7, 4.0, -1.0]).1;
    sheet.fresh();
    sheet.fill(turned, sheet.white);
    show!(sheet, cover, "Kurven");
    let stops = [0.0f32, 1.0, 0.0, 0.0, 1.0, 0.4, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.5];
    for (gamma, more) in [(0u32, 0u32), (1, 0), (0, 1), (0, 2)] {
        let all = made!(target, 9; (*const f32, u32, u32, u32); stops.as_ptr(), 3, gamma, more).1;
        let line = made!(target, 10; (*const [f32; 4], *const [f32; 7], Object); &[4.0, 1.0, 14.0, 4.0], &[0.8, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0], all).1;
        let ring = made!(target, 11; (*const [f32; 6], *const u8, Object); &[10.0, 8.0, 1.5, -1.0, 7.0, 3.5], null(), all).1;
        sheet.fresh();
        sheet.rectangle([0.0, 0.0, 20.0, 4.0], line);
        sheet.rectangle([0.0, 4.0, 20.0, 12.0], ring);
        show!(sheet, colors, "Verlauf {gamma} {more}");
        free(ring);
        free(line);
        free(all);
    }
    let dots = [0xffff_0000u32, 0xff00_ff00, 0xff00_00ff, 0x8080_8080, 0xff20_4060, 0x4000_4000];
    let (status, image) = made!(target, 4; ([u32; 2], *const u32, u32, *const [u32; 4]); [3, 2], dots.as_ptr(), 12, &[87, 1, 0, 0]);
    *out += &format!("Bild {status:x}\n");
    for (area, part, soft, opacity) in [([1.0f32, 1.0, 10.0, 7.0], None, 1u32, 1.0f32), ([1.0, 1.0, 10.0, 7.0], None, 0, 1.0), ([1.5, 1.25, 4.5, 3.25], None, 1, 0.5), ([2.0, 2.0, 14.0, 10.0], Some([0.5f32, 0.0, 2.0, 1.5]), 1, 1.0)] {
        sheet.fresh();
        method!(target, 26; (Object, *const [f32; 4], f32, u32, *const [f32; 4]) -> (); image, &area, opacity, soft, part.as_ref().map_or(null(), |part| part));
        show!(sheet, colors, "Bild {area:?} {soft}");
    }
    sheet.fresh();
    sheet.turn([0.9, 0.4, -0.5, 0.8, 6.0, 0.0]);
    method!(target, 26; (Object, *const [f32; 4], f32, u32, *const [f32; 4]) -> (); image, &[1.0, 1.0, 13.0, 9.0], 1.0, 1, null());
    sheet.turn(SAME);
    show!(sheet, colors, "Bild gedreht");
    for more in [0u32, 1, 2] {
        let brush = made!(target, 7; (Object, *const [u32; 3], *const u8); image, &[more, 2 - more, 1 - more % 2], null()).1;
        method!(brush, 5; (*const [f32; 6]) -> (); &[2.0, 0.0, 0.0, 2.0, 5.0, 3.0]);
        sheet.fresh();
        sheet.rectangle([0.0, 0.0, 20.0, 12.0], brush);
        show!(sheet, colors, "Bildpinsel {more}");
        free(brush);
    }
    // Aus einer anderen Fläche und stückweise kopiert
    let other = made!(target, 12; (*const Spot, *const [u32; 2], *const [u32; 2], u32); &at(6.0, 5.0), null(), null(), 0).1;
    method!(other, 48; () -> (););
    method!(other, 47; (*const [f32; 4]) -> (); &[0.0, 1.0, 1.0, 0.5]);
    method!(other, 17; (*const [f32; 4], Object) -> (); &[1.0, 1.0, 3.5, 3.0], half);
    let status = method!(other, 49; (*mut u64, *mut u64) -> u32; null_mut(), null_mut());
    let drawn = made!(other, 57; (); ).1;
    let copy = made!(target, 4; ([u32; 2], *const u32, u32, *const [u32; 4]); [6, 5], null(), 0, &[87, 1, 0, 0]).1;
    *out += &format!("Kopieren {status:x} {:x}", method!(copy, 8; (*const [u32; 2], Object, *const [u32; 4]) -> u32; null(), drawn, null()));
    *out += &format!(" {:x}", method!(copy, 10; (*const [u32; 4], *const u32, u32) -> u32; &[2, 3, 5, 5], dots.as_ptr(), 12));
    *out += &format!(" {:x}", method!(copy, 10; (*const [u32; 4], *const u32, u32) -> u32; &[4, 3, 7, 5], dots.as_ptr(), 12));
    *out += &format!(" {:x}", method!(copy, 8; (*const [u32; 2], Object, *const [u32; 4]) -> u32; &[4, 0], drawn, null()));
    sheet.fresh();
    method!(target, 26; (Object, *const [f32; 4], f32, u32, *const [f32; 4]) -> (); copy, null(), 1.0, 1, null());
    method!(target, 26; (Object, *const [f32; 4], f32, u32, *const [f32; 4]) -> (); drawn, &[8.0, 1.0, 14.0, 6.0], 1.0, 1, null());
    show!(sheet, colors, "");
    // Eine Maske
    let grey = [0u8, 64, 128, 255, 255, 128, 64, 0];
    let (status, mask) = made!(target, 4; ([u32; 2], *const u8, u32, *const [u32; 4]); [4, 2], grey.as_ptr(), 4, &[65, 1, 0, 0]);
    sheet.fresh();
    method!(target, 32; (u32) -> (); 1);
    method!(target, 25; (Object, Object, u32, *const [f32; 4], *const [f32; 4]) -> (); mask, half, 0, &[2.0, 2.0, 10.0, 6.0], null());
    method!(target, 32; (u32) -> (); 0);
    show!(sheet, colors, "Maske {status:x}");
    let brush = made!(target, 7; (Object, *const u8, *const u8); image, null(), null()).1;
    sheet.fresh();
    method!(target, 23; (Object, Object, Object) -> (); shape, brush, brush);
    show!(sheet, colors, "Deckpinsel");
    let mesh = made!(target, 14; (); ).1;
    let sink = made!(mesh, 4; (); ).1;
    method!(sink, 3; (*const [Spot; 3], u32) -> (); &[at(1.0, 1.0), at(18.0, 2.0), at(5.0, 11.0)], 1);
    let closed = method!(sink, 4; () -> u32;);
    sheet.fresh();
    method!(target, 32; (u32) -> (); 1);
    method!(target, 24; (Object, Object) -> (); mesh, half);
    method!(target, 32; (u32) -> (); 0);
    show!(sheet, cover, "Netz {closed:x}");
    for object in [sink, mesh, brush, mask, copy, drawn, other, image, turned, shape, half] {
        free(object);
    }
}

unsafe fn layers(factory: Object, out: &mut String) {
    macro_rules! show { ($sheet:expr, $how:ident, $($part:tt)*) => { { let status = $sheet.end().0; *out += &format!($($part)*); *out += &format!(": {status:x}\n"); *out += &$sheet.$how(); } } }
    let sheet = Sheet::new(factory, 20, 12, PREMULTIPLIED);
    let target = sheet.target;
    let half = sheet.color([1.0, 0.0, 0.0, 0.5]);
    for hard in [0u32, 1] {
        sheet.fresh();
        method!(target, 45; (*const [f32; 4], u32) -> (); &[3.3, 1.3, 12.6, 9.9], hard);
        sheet.rectangle([0.0, 0.0, 20.0, 8.5], sheet.white);
        // Zweimal übereinander: Zählt der Rand einmal oder zweimal?
        sheet.rectangle([6.0, 0.0, 9.0, 12.0], sheet.white);
        method!(target, 45; (*const [f32; 4], u32) -> (); &[5.5, 5.5, 18.0, 12.0], 0);
        method!(target, 47; (*const [f32; 4]) -> (); &[0.0, 0.0, 1.0, 1.0]);
        method!(target, 46; () -> (););
        method!(target, 46; () -> (););
        show!(sheet, colors, "Ausschnitt {hard}");
    }
    sheet.fresh();
    sheet.turn([0.8, 0.3, -0.3, 0.8, 6.0, 0.0]);
    method!(target, 45; (*const [f32; 4], u32) -> (); &[2.0, 2.0, 9.0, 8.0], 0);
    sheet.turn(SAME);
    sheet.rectangle([0.0, 0.0, 20.0, 12.0], sheet.white);
    method!(target, 46; () -> (););
    show!(sheet, cover, "Ausschnitt gedreht");
    let shape = polygon(factory, 0, &[at(2.0, 2.0), at(18.0, 3.0), at(3.0, 11.0)]);
    let all = made!(target, 9; (*const f32, u32, u32, u32); [0.0f32, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0].as_ptr(), 2, 0, 0).1;
    let fading = made!(target, 10; (*const [f32; 4], *const u8, Object); &[2.0, 0.0, 18.0, 0.0], null(), all).1;
    for (what, layer) in [("Form", Layer { area: [0.0, 0.0, 15.5, 100.0], mask: shape, hard: 0, turn: SAME, opacity: 0.5, brush: NONE, options: 0 }),
        ("hart und verschoben", Layer { area: [-FAR, -FAR, FAR, FAR], mask: shape, hard: 1, turn: [1.0, 0.0, 0.0, 0.8, 1.5, 0.0], opacity: 1.0, brush: NONE, options: 0 }),
        ("Pinsel", Layer { area: [-FAR, -FAR, FAR, FAR], mask: NONE, hard: 0, turn: SAME, opacity: 0.75, brush: fading, options: 0 })] {
        let (status, room) = made!(target, 13; (*const Spot); null());
        sheet.fresh();
        sheet.rectangle([0.0, 5.0, 20.0, 7.0], sheet.white);
        method!(target, 40; (*const Layer, Object) -> (); &layer, room);
        sheet.rectangle([0.0, 0.0, 12.0, 12.0], half);
        sheet.rectangle([6.0, 0.0, 20.0, 12.0], half);
        method!(target, 41; () -> (););
        show!(sheet, colors, "Ebene {what} {status:x}");
        free(room);
    }
    for object in [fading, all, shape, half] {
        free(object);
    }
}

/// D2D1_HWND_RENDER_TARGET_PROPERTIES
#[repr(C)]
struct Place {
    window: Word,
    size: [u32; 2],
    options: u32,
}
/// Ein Fenster als Zeichenfläche, und GDI, das mitten in Direct2D auf dieselbe Fläche malt
unsafe fn windows(factory: Object, out: &mut String) {
    const COMPATIBLE: u32 = 2;
    let class: Vec<u16> = "Static\0".encode_utf16().collect();
    let window = CreateWindowExW(0, class.as_ptr(), null(), 0x8000_0000, 10, 10, 60, 40, 0, 0, 0, null());
    let dots = 96f32.to_bits();
    for (what, about, place) in [("ohne Fenster", [1, 0, 0, 0, 0, 0, 0], Place { window: 0, size: [8, 8], options: 0 }), ("falsches Format", [1, 28, 1, dots, dots, 0, 0], Place { window, size: [8, 8], options: 0 }),
        ("leer", [1, 0, 0, dots, dots, 0, 0], Place { window, size: [0, 0], options: 0 }), ("doppelt fein", [1, 87, 3, 2 * 96, 0, 0, 0].map(|value| if value == 192 { 192f32.to_bits() } else { value }), Place { window, size: [20, 10], options: 2 }),
        ("mit GDI", [1, 0, 0, dots, dots, COMPATIBLE, 0], Place { window, size: [20, 10], options: 0 })] {
        let (status, target) = made!(factory, 14; (*const [u32; 7], *const Place); &about, &place);
        *out += &format!("Fenster {what}: {status:x}");
        if target.is_null() {
            *out += "\n";
            continue;
        }
        let (mut format, mut size, mut whole) = ([9u32; 2], [9.0f32; 2], [9u32; 2]);
        method!(target, 50; (*mut [u32; 2]) -> *mut [u32; 2]; &mut format);
        method!(target, 53; (*mut [f32; 2]) -> *mut [f32; 2]; &mut size);
        method!(target, 54; (*mut [u32; 2]) -> *mut [u32; 2]; &mut whole);
        *out += &format!(" {format:?} {size:?} {whole:?} {}", method!(target, 59; () -> Word;) == window);
        let brush = made!(target, 8; (*const [f32; 4], *const u8); &[1.0, 0.0, 0.0, 1.0], null()).1;
        for change in [None, Some([30u32, 12]), Some([0, 5])] {
            if let Some(change) = &change {
                let status = method!(target, 58; (*const [u32; 2]) -> u32; change);
                method!(target, 54; (*mut [u32; 2]) -> *mut [u32; 2]; &mut whole);
                *out += &format!(" größer {status:x} {whole:?}");
            }
            method!(target, 48; () -> (););
            method!(target, 47; (*const [f32; 4]) -> (); &[0.0, 0.0, 1.0, 1.0]);
            method!(target, 17; (*const [f32; 4], Object) -> (); &[1.0, 1.0, 5.0, 5.0], brush);
            let status = method!(target, 49; (*mut u64, *mut u64) -> u32; null_mut(), null_mut());
            *out += &format!(" gemalt {status:x}");
        }
        free(brush);
        let interop = made!(target, 0; (*const Guid); &INTEROP).1;
        let mut dc: Word = 0;
        method!(target, 58; (*const [u32; 2]) -> u32; &[8, 8]);
        method!(target, 48; () -> (););
        let got = method!(interop, 3; (u32, *mut Word) -> u32; 1, &mut dc);
        *out += &format!(" GDI {got:x}");
        if got == 0 {
            method!(interop, 4; (*const [i32; 4]) -> u32; null());
        }
        *out += &format!(" {:x}", method!(target, 49; (*mut u64, *mut u64) -> u32; null_mut(), null_mut()));
        free(interop);
        *out += &format!(" übrig {}\n", free(target));
    }
    DestroyWindow(window);
    for usage in [0, COMPATIBLE] {
        let sheet = Sheet::with(factory, 6, 3, PREMULTIPLIED, usage);
        let (status, interop) = made!(sheet.target, 0; (*const Guid); &INTEROP);
        let mut dc: Word = 0;
        let early = method!(interop, 3; (u32, *mut Word) -> u32; 0, &mut dc);
        *out += &format!("GDI {usage}: {status:x} zu früh {early:x}");
        sheet.begin();
        sheet.clear([0.0, 1.0, 0.0, 1.0]);
        let got = method!(interop, 3; (u32, *mut Word) -> u32; 0, &mut dc);
        *out += &format!(" {got:x}");
        if got == 0 {
            *out += &format!(" {:06x}", GetPixel(dc, 1, 1));
            SetPixel(dc, 2, 1, 0x0000_00ff);
            *out += &format!(" zurück {:x}", method!(interop, 4; (*const [i32; 4]) -> u32; null()));
        }
        sheet.rectangle([4.0, 0.0, 5.0, 3.0], sheet.white);
        *out += &format!(" Ende {:x}", sheet.end().0);
        // GDI schreibt keine Deckkraft.
        *out += &format!(" {:06x} {:06x} {:06x}\n", sheet.pixel(1, 1) & 0xff_ffff, sheet.pixel(2, 1) & 0xff_ffff, sheet.pixel(4, 1) & 0xff_ffff);
        free(interop);
    }
}

unsafe fn letters(factory: Object, out: &mut String) {
    let sheet = Sheet::new(factory, 24, 14, PREMULTIPLIED);
    let (writer, mut glyphs) = (writer(), [0u16; 3]);
    let face = face(writer);
    let codes = ['a', 'R', 'g'].map(u32::from);
    method!(face, 11; (*const u32, u32, *mut u16) -> u32; codes.as_ptr(), 3, glyphs.as_mut_ptr());
    let steps = [7.25f32, 7.5, 7.0];
    for (what, size, color, smooth) in [("weiß", 12.0, [1.0f32; 4], 2u32), ("schwarz", 12.0, [0.0, 0.0, 0.0, 1.0], 2), ("rot halb", 13.5, [1.0, 0.0, 0.0, 0.5], 2), ("hart", 12.0, [1.0; 4], 3)] {
        let run = Run { face, size, count: 3, glyphs: glyphs.as_ptr(), steps: steps.as_ptr(), offsets: null(), sideways: 0, level: 0 };
        let brush = sheet.color(color);
        method!(sheet.target, 34; (u32) -> (); smooth);
        sheet.fresh();
        method!(sheet.target, 29; (Spot, *const Run, Object, u32) -> (); at(1.0, 10.0), &run, brush, 0);
        *out += &format!("Schrift {what}: {:x}\n", sheet.end().0);
        *out += &sheet.cover();
        free(brush);
    }
    // Mit Farbstreifen, das geht nur ohne Durchsicht
    let solid = Sheet::new(factory, 24, 14, 3);
    let run = Run { face, size: 12.0, count: 3, glyphs: glyphs.as_ptr(), steps: steps.as_ptr(), offsets: null(), sideways: 0, level: 0 };
    let black = solid.color([0.0, 0.0, 0.0, 1.0]);
    method!(solid.target, 34; (u32) -> (); 1);
    solid.begin();
    solid.clear([1.0; 4]);
    method!(solid.target, 29; (Spot, *const Run, Object, u32) -> (); at(1.0, 10.0), &run, black, 0);
    *out += &format!("Schrift bunt: {:x}\n", solid.end().0);
    *out += &solid.colors();
    // Groß und gedreht wird sie als Fläche gefüllt.
    let run = Run { face, size: 150.0, count: 1, glyphs: &glyphs[1], steps: null(), offsets: null(), sideways: 0, level: 0 };
    method!(sheet.target, 34; (u32) -> (); 2);
    sheet.fresh();
    sheet.turn([0.09, 0.03, -0.03, 0.09, 3.0, 11.0]);
    method!(sheet.target, 29; (Spot, *const Run, Object, u32) -> (); at(0.0, 0.0), &run, sheet.white, 0);
    sheet.turn(SAME);
    *out += &format!("Schrift gedreht: {:x}\n", sheet.end().0);
    *out += &sheet.cover();
    free(black);
    free(face);
    free(writer);
}
pub const MOST: u8 = 24;
