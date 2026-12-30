// SPDX-License-Identifier: GPL-2.0-or-later
//! Ganze Absätze mit DirectWrite: Umbruch, Ausrichtung, Bereiche mit eigener Schrift, Treffer, Auswertung und die Brücke zu GDI. Läuft genauso auf
//! echtem Windows, `paragraphs.txt` ist von dort. Gerechnet wird überall mit unserer Schrift aus dem Speicher.
use crate::{ink::*, made, method};
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};
use nt::Word;

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn GetPixel(dc: Word, x: i32, y: i32) -> u32;
    fn SetPixel(dc: Word, x: i32, y: i32, color: u32) -> u32;
}
const NONE: Object = null_mut();
const SOURCE: u32 = 0x688e_1a58;
const EVERYTHING: Range = Range { from: 0, length: u32::MAX };

/// Schrift prüft je Bildpunkt 16 Stellen. An Rundungen darf eine davon anders ausfallen, das ändert den Farbwert um höchstens 31.
pub const MOST: u8 = 31;
/// DWRITE_TEXT_RANGE
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Range {
    from: u32,
    length: u32,
}
const fn range(from: u32, length: u32) -> Range {
    Range { from, length }
}
/// DWRITE_LINE_METRICS
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Line {
    length: u32,
    blank: u32,
    end: u32,
    height: f32,
    base: f32,
    cut: i32,
}
/// DWRITE_CLUSTER_METRICS
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Cluster {
    width: f32,
    length: u16,
    bits: u16,
}
/// DWRITE_HIT_TEST_METRICS
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Hit {
    from: u32,
    length: u32,
    area: [f32; 4],
    level: u32,
    is_text: i32,
    is_cut: i32,
}
impl Hit {
    fn text(&self) -> String {
        format!("{}+{} {:.2?} Ebene {} {} {}", self.from, self.length, self.area, self.level, self.is_text, self.is_cut)
    }
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Nimmt beim Zeichnen alles entgegen und schreibt mit.
#[repr(C)]
struct Painter {
    table: *const usize,
    text: String,
    is_loose: i32,
    dots: f32,
}
/// DWRITE_GLYPH_RUN_DESCRIPTION
#[repr(C)]
struct About {
    language: *const u16,
    text: *const u16,
    length: u32,
    clusters: *const u16,
    from: u32,
}
/// DWRITE_UNDERLINE, DWRITE_STRIKETHROUGH ist dasselbe ohne die vierte Zahl.
#[repr(C)]
struct Stroke {
    sizes: [f32; 3],
    more: [u32; 4],
}
unsafe extern "system" fn query(this: Object, kind: *const Guid, result: *mut Object) -> u32 {
    // Ohne die neueren Schnittstellen: Dann fragt DirectWrite nur, was hier steht.
    let known = [0, 0xef8a_8135, 0xeaf3_a2da, SOURCE, 0x5810_cd44, 0x8339_fde3].contains(&(*kind).0);
    result.write(if known { this } else { null_mut() });
    if known { 0 } else { 0x8000_4002 }
}
unsafe extern "system" fn hold(_this: Object) -> u32 {
    1
}
unsafe extern "system" fn is_loose(this: *mut Painter, _context: usize, result: *mut i32) -> u32 {
    result.write((*this).is_loose);
    0
}
unsafe extern "system" fn view(_this: *mut Painter, _context: usize, matrix: *mut [f32; 6]) -> u32 {
    matrix.write([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    0
}
unsafe extern "system" fn dots(this: *mut Painter, _context: usize, result: *mut f32) -> u32 {
    result.write((*this).dots);
    0
}
unsafe extern "system" fn glyphs(this: *mut Painter, context: usize, x: f32, y: f32, mode: u32, run: *const Run, about: *const About, effect: usize) -> u32 {
    let (run, about) = (&*run, &*about);
    let count = run.count as usize;
    let numbers = core::slice::from_raw_parts(run.glyphs, count);
    let steps = core::slice::from_raw_parts(run.steps, count);
    let text = String::from_utf16_lossy(core::slice::from_raw_parts(about.text, about.length as usize));
    let clusters = core::slice::from_raw_parts(about.clusters, about.length as usize);
    let moved: Vec<[f32; 2]> = if run.offsets.is_null() { Vec::new() } else { core::slice::from_raw_parts(run.offsets, count).to_vec() };
    let moved = if moved.iter().all(|one| *one == [0.0; 2]) { String::new() } else { format!(" versetzt {moved:.2?}") };
    (*this).text += &format!("~ Zeichen {context} {x:.2} {y:.2} Art {mode} Größe {:.2} Ebene {} {} ab {} {text:?} {numbers:?} {steps:.2?}{moved} {clusters:?} {effect}\n", run.size, run.level, run.sideways, about.from);
    0
}
unsafe extern "system" fn underline(this: *mut Painter, _context: usize, x: f32, y: f32, line: *const Stroke, effect: usize) -> u32 {
    let line = &*line;
    (*this).text += &format!("~ Unterstrichen {x:.2} {y:.2} {:.3?} Höhe {:.2} Richtung {} {} {effect}\n", line.sizes, f32::from_bits(line.more[0]), line.more[1], line.more[2]);
    0
}
unsafe extern "system" fn strike(this: *mut Painter, _context: usize, x: f32, y: f32, line: *const Stroke, effect: usize) -> u32 {
    (*this).text += &format!("~ Durchgestrichen {x:.2} {y:.2} {:.3?} {} {} {effect}\n", (*line).sizes, (*line).more[0], (*line).more[1]);
    0
}
unsafe extern "system" fn inline(this: *mut Painter, context: usize, x: f32, y: f32, object: Object, sideways: i32, leftward: i32, effect: usize) -> u32 {
    (*this).text += &format!("~ Objekt {x:.2} {y:.2} {sideways} {leftward} {effect}\n");
    // Das Auslassungszeichen malt sich selbst wieder über uns.
    method!(object, 3; (usize, *mut Painter, f32, f32, i32, i32, usize) -> u32; context, this, x, y, sideways, leftward, effect)
}
struct Table<const N: usize>([*const (); N]);
unsafe impl<const N: usize> Sync for Table<N> {}
static PAINTER: Table<10> = Table([query as *const (), hold as *const (), hold as *const (), is_loose as *const (), view as *const (), dots as *const (), glyphs as *const (),
    underline as *const (), strike as *const (), inline as *const ()]);
fn painter() -> Painter {
    Painter { table: PAINTER.0.as_ptr().cast(), text: String::new(), is_loose: 0, dots: 1.0 }
}

/// Ein Bild mitten im Text
#[repr(C)]
struct Picture {
    table: *const usize,
    breaks: [u32; 2],
}
unsafe extern "system" fn picture_draw(_this: *mut Picture, _context: usize, _painter: Object, _x: f32, _y: f32, _sideways: i32, _leftward: i32, _effect: usize) -> u32 {
    0
}
unsafe extern "system" fn picture_size(_this: *mut Picture, size: *mut [f32; 4]) -> u32 {
    // Breite, Höhe, Schreiblinie und kann es gedreht werden
    size.write([22.0, 30.0, 24.0, 0.0]);
    0
}
unsafe extern "system" fn picture_over(_this: *mut Picture, over: *mut [f32; 4]) -> u32 {
    over.write([1.0, 2.0, 3.0, 4.0]);
    0
}
unsafe extern "system" fn picture_breaks(this: *mut Picture, before: *mut u32, after: *mut u32) -> u32 {
    before.write((*this).breaks[0]);
    after.write((*this).breaks[1]);
    0
}
static PICTURE: Table<7> = Table([query as *const (), hold as *const (), hold as *const (), picture_draw as *const (), picture_size as *const (), picture_over as *const (), picture_breaks as *const ()]);

/// Quelle und Senke der Auswertung
#[repr(C)]
struct Source {
    table: *const usize,
    sink: *const usize,
    text: Vec<u16>,
    /// So viel gibt es auf einmal.
    step: usize,
    leftward: u32,
    digits: Object,
    out: String,
    breaks: Vec<u8>,
}
unsafe extern "system" fn source_text(this: *mut Source, at: u32, part: *mut *const u16, length: *mut u32) -> u32 {
    let own = &(*this).text;
    let rest = own.get(at as usize..).unwrap_or(&[]);
    part.write(if rest.is_empty() { null() } else { rest.as_ptr() });
    length.write(rest.len().min((*this).step) as u32);
    0
}
unsafe extern "system" fn source_before(this: *mut Source, at: u32, part: *mut *const u16, length: *mut u32) -> u32 {
    let own = &(*this).text;
    let count = (at as usize).min(own.len());
    part.write(if count == 0 { null() } else { own.as_ptr() });
    length.write(count as u32);
    0
}
unsafe extern "system" fn source_direction(this: *mut Source) -> u32 {
    (*this).leftward
}
unsafe extern "system" fn source_language(this: *mut Source, at: u32, length: *mut u32, name: *mut *const u16) -> u32 {
    static GERMAN: [u16; 6] = [b'd' as u16, b'e' as u16, b'-' as u16, b'D' as u16, b'E' as u16, 0];
    let own = &(*this).text;
    length.write(own.len() as u32 - at);
    name.write(GERMAN.as_ptr());
    0
}
unsafe extern "system" fn source_digits(this: *mut Source, at: u32, length: *mut u32, digits: *mut Object) -> u32 {
    let own = &(*this).text;
    length.write(own.len() as u32 - at);
    digits.write((*this).digits);
    0
}
/// Die Senke liegt ein Wort weiter im selben Objekt.
unsafe fn owner(this: *mut *const usize) -> &'static mut Source {
    &mut *this.sub(1).cast::<Source>()
}
/// DWRITE_SCRIPT_ANALYSIS: Welche Zahl eine Schriftart hat, kann sich mit jeder Fassung ändern. Verglichen wird deshalb nur, ob es dieselbe ist wie bei „a“.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct Script {
    number: u16,
    shapes: u32,
}
static mut LATIN: Script = Script { number: 0, shapes: 0 };
unsafe extern "system" fn sink_script(this: *mut *const usize, from: u32, length: u32, script: *const Script) -> u32 {
    if owner(this).step == usize::MAX {
        LATIN = *script;
    } else {
        owner(this).out += &format!(" {from}+{length}:{}/{}", if (*script).number == (*(&raw const LATIN)).number { "lateinisch" } else { "andere" }, (*script).shapes);
    }
    0
}
unsafe extern "system" fn sink_breaks(this: *mut *const usize, from: u32, length: u32, breaks: *const u8) -> u32 {
    let own = owner(this);
    own.breaks.resize(own.text.len(), 0);
    own.breaks[from as usize..][..length as usize].copy_from_slice(core::slice::from_raw_parts(breaks, length as usize));
    0
}
unsafe extern "system" fn sink_level(this: *mut *const usize, from: u32, length: u32, told: u8, level: u8) -> u32 {
    owner(this).out += &format!(" {from}+{length}:{told}/{level}");
    0
}
unsafe extern "system" fn sink_digits(this: *mut *const usize, from: u32, length: u32, digits: Object) -> u32 {
    owner(this).out += &format!(" {from}+{length}:{}", !digits.is_null());
    0
}
static READING: Table<8> = Table([query as *const (), hold as *const (), hold as *const (), source_text as *const (), source_before as *const (), source_direction as *const (),
    source_language as *const (), source_digits as *const ()]);
static WRITING: Table<7> = Table([query as *const (), hold as *const (), hold as *const (), sink_script as *const (), sink_breaks as *const (), sink_level as *const (), sink_digits as *const ()]);
fn source(text: &str, leftward: u32) -> Source {
    Source { table: READING.0.as_ptr().cast(), sink: WRITING.0.as_ptr().cast(), text: text.encode_utf16().collect(), step: 5, leftward, digits: NONE, out: String::new(), breaks: Vec::new() }
}

struct Room {
    writer: Object,
    fonts: Object,
}
impl Room {
    unsafe fn format(&self, size: f32) -> Object {
        let (status, format) = self.make(Some("UwU Sans"), [400, 0, 5], size, Some("de-DE"));
        assert!(status == 0, "Textformat {status:x}");
        format
    }
    unsafe fn make(&self, family: Option<&str>, [weight, style, stretch]: [u32; 3], size: f32, language: Option<&str>) -> (u32, Object) {
        let (family, language) = (family.map(wide), language.map(wide));
        let start = |text: &Option<Vec<u16>>| text.as_ref().map_or(null(), |text| text.as_ptr());
        made!(self.writer, 15; (*const u16, Object, u32, u32, u32, f32, *const u16); start(&family), self.fonts, weight, style, stretch, size, start(&language))
    }
    unsafe fn layout(&self, text: &str, format: Object, width: f32, height: f32) -> Object {
        let text: Vec<u16> = text.encode_utf16().collect();
        let (status, layout) = made!(self.writer, 18; (*const u16, u32, Object, f32, f32); text.as_ptr(), text.len() as u32, format, width, height);
        assert!(status == 0, "Absatz {status:x}");
        layout
    }
}

/// Alle Maße eines Absatzes
unsafe fn sizes(layout: Object) -> String {
    let (mut m, mut over, mut least) = ([0f32; 9], [0f32; 4], 0f32);
    let status = method!(layout, 60; (*mut [f32; 9]) -> u32; &mut m);
    let mut out = format!("~ Maße {status:x} {:.2?} Tiefe {} Zeilen {}\n", &m[..7], m[7].to_bits(), m[8].to_bits());
    let status = method!(layout, 61; (*mut [f32; 4]) -> u32; &mut over);
    out += &format!("~ Überhang {status:x} {over:.2?}");
    let status = method!(layout, 63; (*mut f32) -> u32; &mut least);
    out += &format!(" mindestens {status:x} {least:.2}\n");
    let (mut count, mut lines) = (0, [Line::default(); 20]);
    let early = method!(layout, 59; (*mut Line, u32, *mut u32) -> u32; null_mut(), 0, &mut count);
    let status = method!(layout, 59; (*mut Line, u32, *mut u32) -> u32; lines.as_mut_ptr(), 20, &mut count);
    out += &format!("  Zeilen {early:x} {status:x}\n");
    for line in lines.iter().take(count as usize) {
        out += &format!("~  {} {} {} {:.2} {:.2} {}\n", line.length, line.blank, line.end, line.height, line.base, line.cut);
    }
    out
}
unsafe fn clusters(layout: Object) -> String {
    let (mut count, mut all) = (0, [Cluster::default(); 64]);
    let early = method!(layout, 62; (*mut Cluster, u32, *mut u32) -> u32; null_mut(), 0, &mut count);
    let status = method!(layout, 62; (*mut Cluster, u32, *mut u32) -> u32; all.as_mut_ptr(), 64, &mut count);
    let mut out = format!("~ Gruppen {early:x} {status:x}");
    // Umbruch, Leerraum, Zeilenende, weicher Trennstrich, nach links
    all.iter().take(count as usize).for_each(|one| out += &format!(" {:.2} {} {:x},", one.width, one.length, one.bits & 0x1f));
    out + "\n"
}
unsafe fn drawn(layout: Object) -> String {
    let mut own = painter();
    let status = method!(layout, 58; (usize, *mut Painter, f32, f32) -> u32; 7, &mut own, 10.0, 20.0);
    if status != 0 {
        own.text += &format!("  Zeichnen {status:x}\n");
    }
    core::mem::take(&mut own.text)
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let writer = writer();
    let room = Room { writer, fonts: collection(writer) };
    formats(&room, &mut out);
    paragraphs(&room, &mut out);
    parts(&room, &mut out);
    hits(&room, &mut out);
    cuts(&room, &mut out);
    analysis(&room, &mut out);
    shaping(&room, &mut out);
    bridge_to_gdi(&room, &mut out);
    painted(&room, &mut out);
    free(room.fonts);
    out
}

unsafe fn formats(room: &Room, out: &mut String) {
    for (what, family, [weight, style, stretch], size, language) in [("ohne Familie", None, [400, 0, 5], 12.0, Some("de-DE")), ("ohne Sprache", Some("UwU Sans"), [400, 0, 5], 12.0, None), ("leere Größe", Some("UwU Sans"), [400, 0, 5], 0.0, Some("")),
        ("negativ", Some("UwU Sans"), [400, 0, 5], -3.0, Some("")), ("zu dick", Some("UwU Sans"), [1000, 0, 5], 12.0, Some("")), ("Stil 3", Some("UwU Sans"), [400, 3, 5], 12.0, Some("")), ("Breite 0", Some("UwU Sans"), [400, 0, 0], 12.0, Some("")),
        ("Breite 10", Some("UwU Sans"), [400, 0, 10], 12.0, Some("")), ("dünn 0", Some("UwU Sans"), [0, 0, 5], 12.0, Some("")), ("unbekannt", Some("Gibt es nicht"), [700, 2, 9], 12.5, Some("en-US"))] {
        let (status, format) = room.make(family, [weight, style, stretch], size, language);
        *out += &format!("Format {what}: {status:x}");
        if !format.is_null() {
            let mut name = [7u16; 20];
            let length = method!(format, 20; () -> u32;);
            let short = method!(format, 21; (*mut u16, u32) -> u32; name.as_mut_ptr(), length);
            let first = name[0];
            let status = method!(format, 21; (*mut u16, u32) -> u32; name.as_mut_ptr(), length + 1);
            *out += &format!(" {length} {short:x} {first} {status:x} {:?}", String::from_utf16_lossy(&name[..length as usize]));
            let length = method!(format, 26; () -> u32;);
            let status = method!(format, 27; (*mut u16, u32) -> u32; name.as_mut_ptr(), length + 1);
            *out += &format!(" {length} {status:x} {:?}", String::from_utf16_lossy(&name[..length as usize]));
            *out += &format!(" {} {} {} {}", method!(format, 22; () -> u32;), method!(format, 23; () -> u32;), method!(format, 24; () -> u32;), method!(format, 25; () -> f32;));
            free(format);
        }
        out.push('\n');
    }
    let format = room.format(12.0);
    let set = |at: usize, value: u32| {
        let status = match at {
            3 => method!(format, 3; (u32) -> u32; value),
            4 => method!(format, 4; (u32) -> u32; value),
            5 => method!(format, 5; (u32) -> u32; value),
            6 => method!(format, 6; (u32) -> u32; value),
            _ => method!(format, 7; (u32) -> u32; value),
        };
        let now = match at {
            3 => method!(format, 11; () -> u32;),
            4 => method!(format, 12; () -> u32;),
            5 => method!(format, 13; () -> u32;),
            6 => method!(format, 14; () -> u32;),
            _ => method!(format, 15; () -> u32;),
        };
        format!(" {value}:{status:x}/{now}")
    };
    for (what, at) in [("Ausrichtung", 3), ("Absatz", 4), ("Umbruch", 5), ("Leserichtung", 6), ("Zeilenrichtung", 7)] {
        *out += what;
        (0..7).for_each(|value| *out += &set(at, value));
        set(at, 0);
        out.push('\n');
    }
    *out += &format!("~Tabulator {:.3}", method!(format, 16; () -> f32;));
    for value in [0.0f32, -1.0, 20.0] {
        let status = method!(format, 8; (f32) -> u32; value);
        *out += &format!(" {status:x} {:.3}", method!(format, 16; () -> f32;));
    }
    let (mut method, mut space, mut base) = (9u32, 9.0f32, 9.0f32);
    for wanted in [None, Some((1u32, 20.0f32, 15.0f32)), Some((1, -1.0, 2.0)), Some((2, 1.5, 0.8)), Some((3, 1.0, 1.0)), Some((0, 0.0, 0.0))] {
        let status = wanted.map(|(method, space, base)| method!(format, 10; (u32, f32, f32) -> u32; method, space, base));
        method!(format, 18; (*mut u32, *mut f32, *mut f32) -> u32; &mut method, &mut space, &mut base);
        *out += &format!(" Abstand {:x} {method} {space:.2} {base:.2}", status.unwrap_or(0));
    }
    let mut same = null_mut();
    let status = method!(format, 19; (*mut Object) -> u32; &mut same);
    *out += &format!("\nSammlung {status:x} {}", same == room.fonts);
    free(same);
    let (mut how, mut sign) = ([9u32; 3], 7 as Object);
    let status = method!(format, 17; (*mut [u32; 3], *mut Object) -> u32; &mut how, &mut sign);
    *out += &format!(" Kürzen {status:x} {how:?} {}", sign.is_null());
    for wanted in [[1u32, b'\\'.into(), 1], [2, 0, 0], [3, 0, 0]] {
        let status = method!(format, 9; (*const [u32; 3], Object) -> u32; &wanted, NONE);
        method!(format, 17; (*mut [u32; 3], *mut Object) -> u32; &mut how, &mut sign);
        *out += &format!(" {status:x} {how:?}");
    }
    *out += &format!(" übrig {}\n", free(format));
}

const FOX: &str = "Der schnelle braune Fuchs springt über den faulen Hund.";
unsafe fn paragraphs(room: &Room, out: &mut String) {
    let format = room.format(16.0);
    for (what, text, width, height) in [("kurz", "AVATAR Tüte", 500.0f32, 100.0f32), ("umbrochen", FOX, 120.0, 100.0), ("sehr schmal", "Donaudampf schiff", 40.0, 50.0), ("ohne Breite", "ab cd", 0.0, 0.0), ("leer", "", 100.0, 50.0),
        ("Zeilenenden", "eins\r\nzwei\n\ndrei\r", 200.0, 100.0), ("Leerzeichen", "  vorn und   hinten    ", 90.0, 100.0), ("Tabulator", "a\tbb\tccc\t", 300.0, 40.0), ("Trennen", "Donau\u{ad}dampf-schiff/fahrt", 70.0, 90.0),
        ("Zeichen darüber", "a\u{308}o\u{302}e\u{301}x\u{301}", 200.0, 40.0), ("fest", "10\u{a0}kg und 5\u{a0}m", 60.0, 90.0), ("Bruch", "1\u{2044}2 \u{200b}null", 200.0, 40.0)] {
        let layout = room.layout(text, format, width, height);
        *out += &format!("Absatz {what}\n");
        *out += &sizes(layout);
        *out += &clusters(layout);
        *out += &drawn(layout);
        free(layout);
    }
    for (what, at, value) in [("rechts", 3, 1u32), ("mittig", 3, 2), ("Blocksatz", 3, 3), ("unten", 4, 1), ("in der Mitte", 4, 2), ("nie umbrechen", 5, 1), ("Notfall", 5, 2), ("ganze Wörter", 5, 3), ("Zeichen", 5, 4), ("von rechts", 6, 1)] {
        let format = room.format(16.0);
        match at {
            3 => method!(format, 3; (u32) -> u32; value),
            4 => method!(format, 4; (u32) -> u32; value),
            5 => method!(format, 5; (u32) -> u32; value),
            _ => method!(format, 6; (u32) -> u32; value),
        };
        let layout = room.layout("Ein kurzer Text und Donaudampfschiff ", format, 100.0, 200.0);
        *out += &format!("Absatz {what}\n");
        *out += &sizes(layout);
        *out += &drawn(layout);
        free(layout);
        free(format);
    }
    for (how, space, base) in [(1u32, 30.0f32, 22.0f32), (2, 1.5, 1.2)] {
        method!(format, 10; (u32, f32, f32) -> u32; how, space, base);
        let layout = room.layout("eins\nzwei", format, 100.0, 100.0);
        *out += &format!("Abstand {how}\n");
        *out += &sizes(layout);
        free(layout);
    }
    free(format);
    // Schreibrichtung mitten im Satz, mit Zeichen, die jede Schrift hat
    let format = room.format(16.0);
    let layout = room.layout("ab \u{202e}cd 12 ef\u{202c} gh \u{2067}(i) j\u{2069}.", format, 300.0, 40.0);
    *out += "Absatz gemischt\n";
    *out += &sizes(layout);
    *out += &clusters(layout);
    *out += &drawn(layout);
    for x in [5.0f32, 30.0, 50.0, 80.0, 110.0] {
        *out += &format!("~  {}\n", point(layout, x, 5.0));
    }
    free(layout);
    // So, wie GDI rechnet: auf ganze Punkte
    let text: Vec<u16> = "Tief AV\nim Tal".encode_utf16().collect();
    for natural in [0i32, 1] {
        let (status, layout) = made!(room.writer, 19; (*const u16, u32, Object, f32, f32, f32, *const u8, i32); text.as_ptr(), text.len() as u32, format, 200.0, 50.0, 1.25, null(), natural);
        *out += &format!("Wie GDI {natural}: {status:x}\n");
        *out += &sizes(layout);
        *out += &drawn(layout);
        free(layout);
    }
    free(format);
}
unsafe fn point(layout: Object, x: f32, y: f32) -> String {
    let (mut trailing, mut inside, mut hit) = (9i32, 9i32, Hit::default());
    let status = method!(layout, 64; (f32, f32, *mut i32, *mut i32, *mut Hit) -> u32; x, y, &mut trailing, &mut inside, &mut hit);
    format!("Punkt {x} {y}: {status:x} {trailing} {inside} {}", hit.text())
}

/// Bereiche mit eigener Schrift, Strichen, Größe und Bildern
unsafe fn parts(room: &Room, out: &mut String) {
    let format = room.format(16.0);
    let layout = room.layout("Klein GROSS unten durch 0123 Bild* hier", format, 400.0, 100.0);
    let (mut own, picture) = (Range::default(), Picture { table: PICTURE.0.as_ptr().cast(), breaks: [0, 0] });
    let ask = |at: u32, own: &mut Range| {
        let (mut weight, mut size, mut under) = (0u32, 0f32, 9i32);
        method!(layout, 47; (u32, *mut u32, *mut Range) -> u32; at, &mut weight, own);
        let mut text = format!("{weight} {}+{}", own.from, own.length);
        method!(layout, 50; (u32, *mut f32, *mut Range) -> u32; at, &mut size, own);
        text += &format!(" {size} {}+{}", own.from, own.length);
        let status = method!(layout, 51; (u32, *mut i32, *mut Range) -> u32; at, &mut under, own);
        text + &format!(" {under} {}+{} {status:x}", own.from, own.length)
    };
    *out += &format!("Bereich vorher {}\n", ask(3, &mut own));
    *out += &format!("Setzen {:x}", method!(layout, 35; (f32, Range) -> u32; 24.0, range(6, 5)));
    *out += &format!(" {:x}", method!(layout, 35; (f32, Range) -> u32; 0.0, range(6, 5)));
    *out += &format!(" {:x}", method!(layout, 32; (u32, Range) -> u32; 700, range(6, 5)));
    *out += &format!(" {:x}", method!(layout, 33; (u32, Range) -> u32; 2, range(0, 5)));
    *out += &format!(" {:x}", method!(layout, 36; (i32, Range) -> u32; 1, range(8, 9)));
    *out += &format!(" {:x}", method!(layout, 37; (i32, Range) -> u32; 1, range(18, 5)));
    *out += &format!(" {:x}", method!(layout, 39; (*const Picture, Range) -> u32; &picture, range(33, 1)));
    let (status, features) = made!(room.writer, 16; (););
    *out += &format!(" Merkmale {status:x} {:x}", method!(features, 3; (Range) -> u32; range(u32::from_le_bytes(*b"tnum"), 1)));
    let mut one = [0u32; 2];
    *out += &format!(" {} {:x} {}", method!(features, 4; () -> u32;), method!(features, 5; (u32, *mut [u32; 2]) -> u32; 0, &mut one), one == [u32::from_le_bytes(*b"tnum"), 1]);
    *out += &format!(" {:x}", method!(features, 5; (u32, *mut [u32; 2]) -> u32; 1, &mut one));
    *out += &format!(" {:x}\n", method!(layout, 40; (Object, Range) -> u32; features, range(24, 4)));
    free(features);
    for at in [0, 6, 9, 11, 20, 39, 100] {
        *out += &format!("Bereich {at}: {}\n", ask(at, &mut own));
    }
    *out += &sizes(layout);
    *out += &clusters(layout);
    *out += &drawn(layout);
    // Danach schmaler und niedriger
    *out += &format!("Breite {:x} {:x} {:x}\n", method!(layout, 28; (f32) -> u32; -1.0), method!(layout, 28; (f32) -> u32; 150.0), method!(layout, 29; (f32) -> u32; 60.0));
    *out += &format!("~ {} {}\n", method!(layout, 42; () -> f32;), method!(layout, 43; () -> f32;));
    *out += &sizes(layout);
    *out += &drawn(layout);
    let mut name = [0u16; 30];
    let (mut length, mut kept) = (0u32, 9i32);
    *out += &format!("Familie {:x}", method!(layout, 45; (u32, *mut u32, *mut Range) -> u32; 2, &mut length, &mut own));
    *out += &format!(" {length} {:x}", method!(layout, 46; (u32, *mut u16, u32, *mut Range) -> u32; 2, name.as_mut_ptr(), 30, &mut own));
    *out += &format!(" {:?} {}+{}", String::from_utf16_lossy(&name[..length as usize]), own.from, own.length);
    method!(layout, 52; (u32, *mut i32, *mut Range) -> u32; 19, &mut kept, &mut own);
    *out += &format!(" durch {kept} {}+{}", own.from, own.length);
    let mut object: *const Picture = null();
    method!(layout, 54; (u32, *mut *const Picture, *mut Range) -> u32; 33, &mut object, &mut own);
    *out += &format!(" Bild {} {}+{}\n", object == &picture, own.from, own.length);
    free(layout);
    // Unterschneiden und Abstand zwischen den Zeichen
    let layout = room.layout("AVAVA To", format, 400.0, 100.0);
    let (status, newer) = made!(layout, 0; (*const Guid); &Guid(0x9064_d822, 0x80a7, 0x465c, [0xa9, 0x86, 0xdf, 0x65, 0xf7, 0x8b, 0x8f, 0xeb]));
    let mut kept = 9;
    *out += &format!("Neuer {status:x} {:x} {kept}", method!(newer, 68; (u32, *mut i32, *mut Range) -> u32; 0, &mut kept, &mut own));
    *out += &format!(" {:x} {:x}\n", method!(newer, 67; (i32, Range) -> u32; 1, range(0, 3)), method!(newer, 69; (f32, f32, f32, Range) -> u32; 1.0, 2.0, 0.0, range(4, 3)));
    let mut spaces = [9f32; 3];
    let [before, after, least] = &mut spaces;
    let status = method!(newer, 70; (u32, *mut f32, *mut f32, *mut f32, *mut Range) -> u32; 5, before, after, least, &mut own);
    *out += &format!(" {status:x} {spaces:?} {}+{}\n", own.from, own.length);
    *out += &clusters(layout);
    *out += &drawn(layout);
    free(newer);
    free(layout);
    // Zwei verschieden große Zeilen und ein Strich durch beide
    let layout = room.layout("klein RIESIG klein weiter", format, 110.0, 100.0);
    method!(layout, 35; (f32, Range) -> u32; 32.0, range(6, 6));
    method!(layout, 36; (i32, Range) -> u32; 1, EVERYTHING);
    *out += "Zwei Größen\n";
    *out += &sizes(layout);
    *out += &drawn(layout);
    free(layout);
    free(format);
}

unsafe fn hits(room: &Room, out: &mut String) {
    let format = room.format(16.0);
    let layout = room.layout("Hallo Welt, wie\ngeht es dir heute?", format, 90.0, 100.0);
    for (x, y) in [(-5.0f32, 5.0f32), (3.0, 3.0), (12.0, 3.0), (20.0, 25.0), (200.0, 5.0), (10.0, 500.0), (30.0, -10.0), (88.0, 45.0)] {
        *out += &format!("~{}\n", point(layout, x, y));
    }
    for (at, trailing) in [(0u32, 0i32), (0, 1), (5, 0), (6, 0), (11, 1), (12, 0), (15, 0), (16, 0), (33, 0), (34, 0), (60, 0)] {
        let (mut x, mut y, mut hit) = (0f32, 0f32, Hit::default());
        let status = method!(layout, 65; (u32, i32, *mut f32, *mut f32, *mut Hit) -> u32; at, trailing, &mut x, &mut y, &mut hit);
        *out += &format!("~Stelle {at} {trailing}: {status:x} {x:.2} {y:.2} {}\n", hit.text());
    }
    for (from, length, room) in [(2u32, 6u32, 8u32), (2, 25, 8), (2, 25, 1), (0, 0, 8), (40, 3, 8)] {
        let (mut count, mut all) = (0, [Hit::default(); 8]);
        let status = method!(layout, 66; (u32, u32, f32, f32, *mut Hit, u32, *mut u32) -> u32; from, length, 3.0, 4.0, all.as_mut_ptr(), room, &mut count);
        *out += &format!("~Bereich {from}+{length}: {status:x} {count}\n");
        if status == 0 {
            all.iter().take(count as usize).for_each(|hit| *out += &format!("~  {}\n", hit.text()));
        }
    }
    free(layout);
    free(format);
}

/// Kürzen mit Auslassungspunkten
unsafe fn cuts(room: &Room, out: &mut String) {
    let format = room.format(16.0);
    let (status, sign) = made!(room.writer, 20; (Object); format);
    let (mut size, mut over, mut breaks) = ([9f32; 4], [9f32; 4], [9u32; 2]);
    let [before, after] = &mut breaks;
    *out += &format!("Auslassung {status:x} {:x}", method!(sign, 4; (*mut [f32; 4]) -> u32; &mut size));
    *out += &format!(" {:x}", method!(sign, 5; (*mut [f32; 4]) -> u32; &mut over));
    *out += &format!(" {:x}", method!(sign, 6; (*mut u32, *mut u32) -> u32; before, after));
    *out += &format!(" {breaks:?}\n~  {:.2?} {} {over:.2?}\n", &size[..3], size[3].to_bits());
    method!(format, 5; (u32) -> u32; 1);
    for (what, how, sign) in [("Zeichen", [1u32, 0, 0], sign), ("Wort", [2, 0, 0], sign), ("ohne Zeichen", [1, 0, 0], NONE), ("bis zum Strich", [1, b'/'.into(), 1], sign)] {
        method!(format, 9; (*const [u32; 3], Object) -> u32; &how, sign);
        let layout = room.layout("Ein viel zu langer Text/Ende", format, 100.0, 40.0);
        *out += &format!("Gekürzt {what}\n");
        *out += &sizes(layout);
        *out += &drawn(layout);
        *out += &format!("~  {}\n", point(layout, 95.0, 5.0));
        free(layout);
    }
    free(sign);
    free(format);
}

unsafe fn analysis(room: &Room, out: &mut String) {
    let analyzer = made!(room.writer, 21; (););
    *out += &format!("Auswertung {:x}\n", analyzer.0);
    let analyzer = analyzer.1;
    let run = |at: usize, own: &mut Source, from: u32, length: u32| {
        own.out.clear();
        let sink = &mut own.sink as *mut *const usize;
        let own: *mut Source = own;
        let status = match at {
            3 => method!(analyzer, 3; (*mut Source, u32, u32, *mut *const usize) -> u32; own, from, length, sink),
            4 => method!(analyzer, 4; (*mut Source, u32, u32, *mut *const usize) -> u32; own, from, length, sink),
            5 => method!(analyzer, 5; (*mut Source, u32, u32, *mut *const usize) -> u32; own, from, length, sink),
            _ => method!(analyzer, 6; (*mut Source, u32, u32, *mut *const usize) -> u32; own, from, length, sink),
        };
        format!("{status:x}{}", (*own).out)
    };
    let mut first = source("a", 0);
    first.step = usize::MAX;
    run(3, &mut first, 0, 1);
    for text in ["Hallo Welt 12", "abc \u{5d0}\u{5d1}\u{5d2} (x)", "\u{3b1}\u{3b2} \u{436} a\r\nb", "\u{4f60}\u{597d}, \u{3053}\u{3093}\u{ac00}\u{b098}", "\u{1f600}a\u{301}"] {
        *out += &format!("Schriftart {text:?}: {}\n", run(3, &mut source(text, 0), 0, text.encode_utf16().count() as u32));
    }
    for (text, leftward) in [("Hallo Welt 12", 0u32), ("Hallo", 1), ("abc \u{5d0}\u{5d1}\u{5d2} (12) x", 0), ("abc \u{5d0}\u{5d1}\u{5d2} (12) x", 1), ("\u{627}\u{628} 12,5 % a", 1), ("\u{5d0}(\u{5d1})c 1-2", 0), ("a\u{202e}bc\u{202c}d", 0), ("a \u{2067}b, 1\u{2069} c", 0),
        ("\u{5d0} a\n\u{5d1} b", 0), ("a\u{2068}\u{5d0} b\u{2069} c", 1), ("\u{202b}\u{5d0} \u{202a}x y\u{202c} z\u{202c}", 0), ("a [\u{5d0}] b", 1)] {
        *out += &format!("Richtung {leftward} {text:?}: {}\n", run(4, &mut source(text, leftward), 0, text.encode_utf16().count() as u32));
    }
    for text in ["Hallo Welt, 12.5 % und (so)!", "Donau-Dampf \u{2013} ja/nein a\u{ad}b", "eins\r\nzwei\nx\u{2028}y", "10 000 \u{20ac}, $5 #1 a.b", "\u{4f60}\u{597d}\u{3002}\u{3053}\u{3093}\u{ff08}a\u{ff09}", "a\u{a0}b c\u{2060} d \u{200b}e", "\u{1f600}\u{1f3fd}\u{1f468}\u{200d}\u{1f469} \"x\" 'y' \u{ab}z\u{bb}",
        "\u{ac00}\u{b098} \u{5d0}-\u{5d1} C:\\Test\\x http://a.b/c?d=e", "e\u{301}x\u{308} -5 a-1 1-2 \u{2026}so"] {
        let mut own = source(text, 0);
        let count = own.text.len() as u32;
        let status = run(6, &mut own, 0, count);
        // Vor und nach jedem Zeichen: 0 egal, 1 darf, 2 darf nicht, 3 muss. Danach Leerraum und weicher Trennstrich
        let all: Vec<String> = own.breaks.iter().map(|&one| format!("{}{}{}", one & 3, one >> 2 & 3, if one & 0x20 != 0 { "-" } else if one & 0x10 != 0 { "_" } else { "" })).collect();
        *out += &format!("Umbrüche {text:?}: {status} {}\n", all.join(" "));
    }
    let mut own = source("Teil Zwei", 0);
    *out += &format!("Umbrüche im Teil: {} {:x?}\n", run(6, &mut own, 5, 4), own.breaks);
    *out += &format!("Ziffern ohne: {}", run(5, &mut source("a 12", 0), 0, 4));
    let german = wide("de-DE");
    let digits = made!(room.writer, 22; (u32, *const u16, i32); 0, german.as_ptr(), 1);
    let mut own = source("a 12", 0);
    own.digits = digits.1;
    *out += &format!(" mit {:x}: {}\n", digits.0, run(5, &mut own, 0, 4));
    free(digits.1);
    *out += &format!("Auswertung übrig {}\n", free(analyzer));
}

/// DWRITE_SHAPING_TEXT_PROPERTIES und DWRITE_SHAPING_GLYPH_PROPERTIES haben beide 16 Bit.
unsafe fn shaping(room: &Room, out: &mut String) {
    let analyzer = made!(room.writer, 21; (););
    let analyzer = analyzer.1;
    let face = face(room.writer);
    let language = wide("de-DE");
    for (text, leftward, feature, size) in [("AVATAR", 0i32, None, 16.0f32), ("a\u{308}x\u{330}\u{301}", 0, None, 16.0), ("1\u{2044}2 11", 0, Some(*b"tnum"), 20.0), ("1/2", 0, Some(*b"frac"), 20.0), ("To", 1, None, 10.0), ("To", 0, Some(*b"kern"), 10.0), ("\u{fffe}\u{4f60}", 0, None, 10.0)] {
        let text: Vec<u16> = text.encode_utf16().collect();
        let (mut map, mut text_marks, mut numbers, mut marks, mut count) = ([0u16; 16], [0u16; 16], [0u16; 48], [0u16; 48], 0u32);
        // `kern` wird abgeschaltet, alles andere ein.
        let one = feature.map(|name| [u32::from_le_bytes(name), u32::from(&name != b"kern")]);
        let list = one.as_ref().map(|one| (one as *const [u32; 2], 1u32));
        let lists = [list.as_ref().map_or(null(), |list| list as *const (*const [u32; 2], u32))];
        let lengths = [text.len() as u32];
        let (lists_at, lengths_at, lists_count) = if one.is_some() { (lists.as_ptr(), lengths.as_ptr(), 1) } else { (null(), null(), 0) };
        let script = LATIN;
        let mut get = |room: u32| method!(analyzer, 7; (*const u16, u32, Object, i32, i32, *const Script, *const u16, Object, *const *const (*const [u32; 2], u32), *const u32, u32, u32, *mut u16, *mut u16, *mut u16, *mut u16, *mut u32) -> u32;
            text.as_ptr(), text.len() as u32, face, 0, leftward, &script, language.as_ptr(), NONE, lists_at, lengths_at, lists_count, room, map.as_mut_ptr(), text_marks.as_mut_ptr(), numbers.as_mut_ptr(), marks.as_mut_ptr(), &mut count);
        let small = get(1);
        let status = get(48);
        let length = count as usize;
        *out += &format!("Formen {:?} {leftward}: {small:x} {status:x} {:?} {:?} Marken {:x?}\n", String::from_utf16_lossy(&text), &numbers[..length], &map[..text.len()], marks[..length].iter().map(|mark| mark & 0x7f).collect::<Vec<_>>());
        let (mut steps, mut moved) = ([0f32; 48], [[0f32; 2]; 48]);
        let status = method!(analyzer, 8; (*const u16, *const u16, *mut u16, u32, *const u16, *const u16, u32, Object, f32, i32, i32, *const Script, *const u16, *const *const (*const [u32; 2], u32), *const u32, u32, *mut f32, *mut [f32; 2]) -> u32;
            text.as_ptr(), map.as_ptr(), text_marks.as_mut_ptr(), text.len() as u32, numbers.as_ptr(), marks.as_ptr(), count, face, size, 0, leftward, &script, language.as_ptr(), lists_at, lengths_at, lists_count, steps.as_mut_ptr(), moved.as_mut_ptr());
        *out += &format!("~  Plätze {status:x} {:.3?} {:.3?}\n", &steps[..length], &moved[..length]);
        let status = method!(analyzer, 9; (*const u16, *const u16, *mut u16, u32, *const u16, *const u16, u32, Object, f32, f32, *const u8, i32, i32, i32, *const Script, *const u16, *const *const (*const [u32; 2], u32), *const u32, u32, *mut f32, *mut [f32; 2]) -> u32;
            text.as_ptr(), map.as_ptr(), text_marks.as_mut_ptr(), text.len() as u32, numbers.as_ptr(), marks.as_ptr(), count, face, size, 1.0, null(), 0, 0, leftward, &script, language.as_ptr(), lists_at, lengths_at, lists_count, steps.as_mut_ptr(), moved.as_mut_ptr());
        *out += &format!("~  wie GDI {status:x} {:.3?} {:.3?}\n", &steps[..length], &moved[..length]);
    }
    free(face);
    free(analyzer);
}

/// LOGFONTW
#[repr(C)]
#[derive(Clone, Copy)]
struct LogFont {
    sizes: [i32; 5],
    marks: [u8; 8],
    name: [u16; 32],
}
unsafe fn bridge_to_gdi(room: &Room, out: &mut String) {
    let (status, interop) = made!(room.writer, 17; (););
    *out += &format!("Brücke {status:x}");
    let mut font = LogFont { sizes: [-16, 0, 0, 0, 700], marks: [1, 0, 0, 0, 0, 0, 0, 0], name: [0; 32] };
    "Gibt es nicht".encode_utf16().enumerate().for_each(|(i, unit)| font.name[i] = unit);
    let (status, none) = made!(interop, 3; (*const LogFont); &font);
    *out += &format!(" unbekannt {status:x} {}", none.is_null());
    font.name = [0; 32];
    "Arial".encode_utf16().enumerate().for_each(|(i, unit)| font.name[i] = unit);
    let (status, found) = made!(interop, 3; (*const LogFont); &font);
    *out += &format!(" Arial {status:x} {} {}", method!(found, 4; () -> u32;) >= 600, method!(found, 6; () -> u32;) != 0);
    let (mut back, mut system) = (font, 9i32);
    back.name = [7; 32];
    let status = method!(interop, 4; (Object, *mut LogFont, *mut i32) -> u32; found, &mut back, &mut system);
    *out += &format!(" zurück {status:x} {system} {:?} {} {:?}\n", back.sizes, back.marks[0], ![0, 7].contains(&back.name[0]));
    free(found);
    let (status, sheet) = made!(interop, 7; (Word, u32, u32); 0, 24, 14);
    let dc = method!(sheet, 4; () -> Word;);
    let (mut size, mut turn) = ([0i32; 2], [9f32; 6]);
    *out += &format!("Blatt {status:x} {} {:x} {size:?} {}", dc != 0, method!(sheet, 9; (*mut [i32; 2]) -> u32; &mut size), method!(sheet, 5; () -> f32;));
    *out += &format!(" {:x} {turn:?}", method!(sheet, 7; (*mut [f32; 6]) -> u32; &mut turn));
    *out += &format!(" {:x} {:x}\n", method!(sheet, 6; (f32) -> u32; 1.0), method!(sheet, 6; (f32) -> u32; -1.0));
    let (face, glyphs, steps) = (face(room.writer), [0u16; 3], [7.25f32, 7.5, 7.0]);
    let codes = ['a', 'R', 'g'].map(u32::from);
    let mut glyphs = glyphs;
    method!(face, 11; (*const u32, u32, *mut u16) -> u32; codes.as_ptr(), 3, glyphs.as_mut_ptr());
    let run = Run { face, size: 12.0, count: 3, glyphs: glyphs.as_ptr(), steps: steps.as_ptr(), offsets: null(), sideways: 0, level: 0 };
    // Hart, damit jeder Punkt genau stimmt
    let (status, params) = made!(room.writer, 12; (f32, f32, f32, u32, u32); 1.8, 0.5, 1.0, 1, 1);
    *out += &format!("Vorgaben {status:x}");
    for y in 0..14 {
        (0..24).for_each(|x| { SetPixel(dc, x, y, 0x00ff_ffff); });
    }
    let mut area = [9i32; 4];
    let status = method!(sheet, 3; (f32, f32, u32, *const Run, Object, u32, *mut [i32; 4]) -> u32; 1.0, 10.0, 0, &run, params, 0x0000_00ff, &mut area);
    *out += &format!(" gemalt {status:x} {area:?}\n");
    for y in 0..14 {
        out.push('!');
        (0..24).for_each(|x| out.push(match GetPixel(dc, x, y) & 0xff_ffff { 0xff_ffff => '.', 0xff => '#', _ => '?' }));
        out.push('\n');
    }
    let status = method!(sheet, 10; (u32, u32) -> u32; 10, 5);
    method!(sheet, 9; (*mut [i32; 2]) -> u32; &mut size);
    *out += &format!("Größe {status:x} {size:?} übrig {}", free(sheet));
    free(params);
    free(face);
    *out += &format!(" {}\n", free(interop));
}

/// Derselbe Text über Direct2D
unsafe fn painted(room: &Room, out: &mut String) {
    let mut factory = null_mut();
    D2D1CreateFactory(0, &FACTORY, null(), &mut factory);
    let sheet = Sheet::new(factory, 60, 34, PREMULTIPLIED);
    method!(sheet.target, 34; (u32) -> (); 2);
    let format = room.format(14.0);
    let text: Vec<u16> = "Ein Text, der bricht".encode_utf16().collect();
    sheet.fresh();
    method!(sheet.target, 27; (*const u16, u32, Object, *const [f32; 4], Object, u32, u32) -> (); text.as_ptr(), text.len() as u32, format, &[2.0, 0.0, 58.0, 34.0], sheet.white, 0, 0);
    *out += &format!("DrawText {:x}\n", sheet.end().0);
    *out += &sheet.cover();
    let layout = room.layout("Rot unten", format, 56.0, 34.0);
    let red = sheet.color([1.0, 0.0, 0.0, 1.0]);
    method!(layout, 38; (Object, Range) -> u32; red, range(0, 3));
    method!(layout, 36; (i32, Range) -> u32; 1, range(4, 5));
    method!(layout, 37; (i32, Range) -> u32; 1, range(0, 3));
    sheet.fresh();
    method!(sheet.target, 28; (Spot, Object, Object, u32) -> (); at(1.5, 3.25), layout, sheet.white, 0);
    *out += &format!("DrawTextLayout {:x}\n", sheet.end().0);
    *out += &sheet.colors();
    *out += &format!("Absatz übrig {}\n", free(layout));
    free(red);
    free(format);
    drop(sheet);
    *out += &format!("Fabrik übrig {}\n", free(factory));
}
