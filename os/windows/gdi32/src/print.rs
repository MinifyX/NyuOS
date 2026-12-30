// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnen auf Papier. Was ein Programm in den DC des Druckers malt, landet gleich als Text, Form oder Bild in einem PDF. Nur
//! was sich so nicht sagen lässt, etwa Verläufe und seltene Verknüpfungen, malen wir wie sonst und legen es als Bild auf die Seite.
use crate::*;
use alloc::{boxed::Box, format, string::String};
use base::{printer::{is_named, Mode, DOTS, NAME}, text::{from_ansi, from_utf16, slice, utf16}};
use client::{kernel32::*, NO_HANDLE};
use core::{mem::transmute, ptr::null};
use grafik::{Canvas, Path, Surface};
use pdf::{Mix, Pdf};

pub struct Paper {
    pdf: Pdf,
    mode: Mode,
    pub size: (i32, i32),
    /// Wohin es kommt, solange ein Auftrag offen ist
    goal: Option<Vec<u16>>,
    /// Liegt gerade ein Blatt da?
    page: bool,
}
/// So viele Zeilen malen wir höchstens am Stück, eine ganze Seite wäre 140 MB groß.
const STRIP: i32 = 512;
/// Hier hat niemand gemalt. Darunter ist weißes Papier.
const CLEAR: u32 = 0xfeff_ffff;

/// Was eine Verknüpfung nach `SetROP2` auf Papier heißt. `None`: nur als Bild
fn inked(mode: u32, color: u32) -> Option<(Mix, u32)> {
    Some(match mode {
        1 => (Mix::Cover, 0),
        4 => (Mix::Cover, !color & 0xff_ffff),
        6 => (Mix::Difference, 0xff_ffff),
        7 => (Mix::Difference, color),
        9 => (Mix::Multiply, color),
        13 => (Mix::Cover, color),
        15 => (Mix::Screen, color),
        16 => (Mix::Cover, 0xff_ffff),
        _ => return None,
    })
}
/// Dasselbe für Übertragungen, bei denen nur der Pinsel zählt
pub fn filled(code: u32, color: u32) -> Option<(Mix, u32)> {
    match code >> 16 & 0xff {
        0x00 => inked(1, 0),
        0xff => inked(16, 0),
        0xf0 => inked(13, color),
        0x5a => inked(7, color),
        0x55 => inked(6, 0),
        0xa0 => inked(9, color),
        0xfa => inked(15, color),
        _ => None,
    }
}
/// Und für solche, bei denen nur die Quelle zählt
pub fn copied(code: u32) -> Option<Mix> {
    match code >> 16 & 0xff {
        0xcc => Some(Mix::Cover),
        0x88 => Some(Mix::Multiply),
        0xee => Some(Mix::Screen),
        0x66 => Some(Mix::Difference),
        _ => None,
    }
}
fn side(area: &Rect) -> pdf::Area {
    [area.left, area.top, area.right, area.bottom]
}

impl Paper {
    fn new(mode: Mode) -> Self {
        Paper { pdf: Pdf::new(""), mode, size: mode.dots(), goal: None, page: false }
    }
    /// Malt wie auf einem Bildschirm und legt das Ergebnis als Bild aufs Blatt.
    pub fn raster(&mut self, region: &[Rect], cache: &mut TextCache, work: &mut dyn FnMut(&mut Canvas, &mut TextCache)) {
        if !self.page {
            return;
        }
        self.pdf.clip(None);
        self.pdf.mix(Mix::Cover, 255);
        for part in region {
            for top in (part.top..part.bottom).step_by(STRIP as usize) {
                let strip = Rect { top, bottom: part.bottom.min(top + STRIP), ..*part };
                let Some(mut surface) = Surface::new(strip.width(), strip.height(), CLEAR) else { return };
                surface.set_corner((strip.left, strip.top));
                work(&mut Canvas::new(&mut surface), cache);
                let pixels: Vec<u32> = (strip.top..strip.bottom).flat_map(|y| surface.read(y).iter().copied()).collect();
                let alpha: Vec<u8> = pixels.iter().map(|&pixel| if pixel == CLEAR { 0 } else { 255 }).collect();
                if alpha.iter().any(|&value| value != 0) {
                    self.pdf.image((strip.width() as u32, strip.height() as u32), &pixels, Some(&alpha),
                        [(strip.left as f32, strip.top as f32), (strip.width() as f32, 0.0), (0.0, strip.height() as f32)]);
                }
            }
        }
    }
}
impl Gdi {
    pub fn is_paper(&mut self, handle: u64) -> bool {
        self.dc(handle).is_some_and(|dc| dc.paper.is_some())
    }
    /// Das offene Blatt, wenn in `area` gezeichnet werden darf. `tight`: Auch der Ausschnitt reicht dann nur so weit.
    fn sheet(&mut self, handle: u64, area: &Rect, tight: bool) -> Option<&mut Pdf> {
        let all = self.region(handle);
        let inside = region::within(&all, &[*area]);
        let dc = self.dc(handle)?;
        dc.touch(area);
        let paper = dc.paper.as_mut().filter(|paper| paper.page && !inside.is_empty())?;
        let whole = [Rect::new(0, 0, paper.size.0, paper.size.1)];
        let clip = if tight { inside } else { all };
        let clip: Option<Vec<pdf::Area>> = (clip != whole).then(|| clip.iter().map(side).collect());
        paper.pdf.clip(clip.as_deref());
        Some(&mut paper.pdf)
    }
    /// Einfarbiges Rechteck. `false`, wenn das nur als Bild geht
    pub fn paper_fill(&mut self, handle: u64, area: &Rect, mix: Mix, color: u32) {
        if let Some(pdf) = self.sheet(handle, area, false) {
            pdf.mix(mix, 255);
            pdf.fill(&side(area), color);
        }
    }
    pub fn paper_flood(&mut self, handle: u64, area: &Rect, brush: &Brush, mode: u32) -> bool {
        match brush {
            Brush::Empty => true,
            Brush::Solid(_) if mode == 11 => true,
            Brush::Solid(color) => match inked(mode, *color) {
                Some((mix, color)) => {
                    self.paper_fill(handle, area, mix, color);
                    true
                }
                None => false,
            },
            Brush::Pattern(_) => false,
        }
    }
    pub fn paper_shape(&mut self, handle: u64, path: &Path, color: u32, mode: u32, even: bool) -> bool {
        let Some((mix, color)) = inked(mode, color) else { return mode == 11 };
        // Sehr flache Formen haben keine Fläche, die sich mit dem Rand schneidet.
        if let Some(pdf) = self.sheet(handle, &path.bounds().grown(1), false) {
            pdf.mix(mix, 255);
            let to = |value: i32| value as f32 / 256.0;
            let figures: Vec<Vec<(f32, f32)>> = path.figures().into_iter().map(|figure| figure.into_iter().map(|(x, y)| (to(x), to(y))).collect()).collect();
            pdf.shape(&figures, color, even);
        }
        true
    }
    /// Dünne Linie, `back` füllt die Lücken
    pub fn paper_line(&mut self, handle: u64, pen: &Pen, mode: u32, from: (i32, i32), to: (i32, i32), back: Option<u32>, start: i64) -> bool {
        let Some((mix, color)) = inked(mode, pen.color) else { return mode == 11 };
        let area = Rect::new(from.0.min(to.0), from.1.min(to.1), from.0.max(to.0) + 1, from.1.max(to.1) + 1);
        let Some(pdf) = self.sheet(handle, &area, false) else { return true };
        pdf.mix(mix, 255);
        let middle = |(x, y): (i32, i32)| (x as f32 + 0.5, y as f32 + 0.5);
        let (from, to) = (middle(from), middle(to));
        // Die Längen der Striche sind für den Bildschirm gedacht.
        let dashes: Vec<i64> = pen.pattern().iter().map(|length| length * i64::from(DOTS) / 96).collect();
        if let (false, Some(back)) = (dashes.is_empty(), back) {
            pdf.line(from, to, 1.0, back, &[], 0);
        }
        pdf.line(from, to, 1.0, color, &dashes, start);
        true
    }
    /// Bild mit eigenen Punkten. `pixel` liefert Farbe und Deckkraft, `area` ist die Stelle auf dem Blatt.
    pub fn paper_image(&mut self, handle: u64, area: &Rect, size: (i32, i32), mirrored: [bool; 2], mix: Mix, opacity: u8, pixel: impl Fn(i32, i32) -> (u32, u8)) {
        if size.0 <= 0 || size.1 <= 0 || i64::from(size.0) * i64::from(size.1) > 1 << 26 {
            return;
        }
        let Some(pdf) = self.sheet(handle, area, false) else { return };
        let (pixels, alpha): (Vec<u32>, Vec<u8>) = (0..size.1).flat_map(|y| (0..size.0).map(move |x| (x, y))).map(|(x, y)| pixel(x, y)).unzip();
        let way = |start: i32, end: i32, turned: bool| if turned { (end as f32, (start - end) as f32) } else { (start as f32, (end - start) as f32) };
        let ((x, width), (y, height)) = (way(area.left, area.right, mirrored[0]), way(area.top, area.bottom, mirrored[1]));
        pdf.mix(mix, opacity);
        pdf.image((size.0 as u32, size.1 as u32), &pixels, Some(&alpha), [(x, y), (width, 0.0), (0.0, height)]);
    }
    /// Eine Zeile ab ihrer Grundlinie in echten Punkten. `along`: Richtung mit Länge 1, `glyphs`: Zeichen, Breite und Versatz nach unten
    pub fn paper_text(&mut self, handle: u64, font: &Font, start: (f64, f64), along: (f64, f64), glyphs: &[(char, i32, i32)], color: u32, clip: Option<&Rect>) {
        let file = truetype::file(font);
        let area = clip.copied().unwrap_or(dc::EVERYWHERE);
        let place = |at: f64, lower: i32| (start.0 + at * along.0 - f64::from(lower) * along.1, start.1 + at * along.1 + f64::from(lower) * along.0);
        let (mut at, mut rest) = (0.0, glyphs);
        while let Some(&(_, _, lower)) = rest.first() {
            let number = |c: char| truetype::number_of(font, c);
            let count = rest.iter().take_while(|glyph| glyph.2 == lower && number(glyph.0) != 0).count();
            let spot = place(at, lower);
            if count == 0 {
                // Das Zeichen kommt aus einer anderen Schrift, hier zählt nur sein Umriss.
                let path = font.face().outline(rest[0].0, font.size, font.italic).mapped(|(x, y)| {
                    let (x, y) = (f64::from(x), f64::from(y));
                    (space::round(spot.0 * 256.0 + x * along.0 - y * along.1), space::round(spot.1 * 256.0 + x * along.1 + y * along.0))
                });
                self.paper_shape(handle, &path, color, 13, false);
            } else if let Some(pdf) = self.sheet(handle, &area, clip.is_some()) {
                pdf.mix(Mix::Cover, 255);
                let letters: Vec<pdf::Letter> = rest[..count].iter().map(|&(c, width, _)| (number(c), c, width as f32)).collect();
                pdf.text(file, font.size as f32, (spot.0 as f32, spot.1 as f32), (along.0 as f32, along.1 as f32), if font.italic { 0.2 } else { 0.0 }, &letters, color);
            }
            let (done, more) = rest.split_at(count.max(1));
            at += done.iter().map(|glyph| f64::from(glyph.1)).sum::<f64>();
            rest = more;
        }
    }
}

/// DC für einen Drucker mit diesem Namen, 0 bei jedem anderen
pub unsafe fn open(name: &[u16], mode: *const u8, narrow: bool) -> u64 {
    if !is_named(name.iter().copied()) {
        return 0;
    }
    let mut wish = Mode::DEFAULT;
    wish.merge(mode, narrow);
    let mut dc = Dc::new(stock(STOCK), (0, 0), None);
    dc.state.space.set_device(resolution(&wish));
    dc.paper = Some(Box::new(Paper::new(wish)));
    gdi().add(Object::Dc(dc))
}
/// Punkte, dann mm
fn resolution(mode: &Mode) -> [i32; 4] {
    let ((width, height), (across, down)) = (mode.dots(), mode.page());
    [width, height, (across + 5) / 10, (down + 5) / 10]
}
/// `GetDeviceCaps` für Papier
pub fn caps(paper: &Paper, index: i32) -> i32 {
    let [width, height, across, down] = resolution(&paper.mode);
    match index {
        2 => 2, // Drucker, der Punkte setzt
        4 => across,
        6 => down,
        8 | 110 => width,
        10 | 111 => height,
        12 => 32,
        14 => 1,
        24 => -1,
        38 => 0x7e99,
        88 | 90 => DOTS,
        _ => 0, // Ränder braucht ein PDF nicht.
    }
}
unsafe fn reset(handle: u64, mode: *const u8, narrow: bool) -> u64 {
    let mut gdi = gdi();
    let Some(dc) = gdi.dc(handle) else {
        client::set_last_error(6);
        return 0;
    };
    // Mitten auf einem Blatt geht es nicht.
    let Some(paper) = dc.paper.as_mut().filter(|paper| !paper.page) else { return 0 };
    paper.mode.merge(mode, narrow);
    paper.size = paper.mode.dots();
    dc.state.space.set_device(resolution(&paper.mode));
    handle
}
#[bridge::export]
pub unsafe extern "system" fn ResetDCW(dc: u64, mode: *const u8) -> u64 {
    reset(dc, mode, false)
}
#[bridge::export]
pub unsafe extern "system" fn ResetDCA(dc: u64, mode: *const u8) -> u64 {
    reset(dc, mode, true)
}

/// DOCINFO
#[repr(C)]
pub struct Order<T> {
    size: i32,
    name: *const T,
    output: *const T,
    data: *const T,
    kind: u32,
}
/// OPENFILENAMEW
#[repr(C)]
struct Question {
    size: u32,
    owner: nt::Word,
    instance: nt::Word,
    filter: *const u16,
    custom: *mut u16,
    custom_size: u32,
    filter_index: u32,
    file: *mut u16,
    file_size: u32,
    title: *mut u16,
    title_size: u32,
    folder: *const u16,
    caption: *const u16,
    flags: u32,
    offsets: [u16; 2],
    extension: *const u16,
    data: nt::Word,
    hook: nt::Word,
    template: *const u16,
    more: *mut u8,
    reserved: u32,
    extra: u32,
}
const FAILED: i32 = -1; // SP_ERROR
const CANCELLED: u32 = 1223;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn found(library: &str, name: &core::ffi::CStr) -> Option<usize> {
    Some(GetProcAddress(LoadLibraryW(wide(library).as_ptr()), name.as_ptr().cast()) as usize).filter(|&found| found != 0)
}
/// Fragt wie Windows bei seinem PDF-Drucker, wohin die Datei soll. `None`: abgebrochen
unsafe fn ask(name: &[u16]) -> Option<Vec<u16>> {
    type Ask = unsafe extern "system" fn(*mut Question) -> i32;
    // Aus „C:\Briefe\Brief.txt“ wird „Brief“, und kein anderer Name darf ein Pfad werden.
    let name = name.rsplit(|&unit| unit == u16::from(b'\\') || unit == u16::from(b'/')).next().unwrap_or(name);
    let short = |tail: &[u16]| (1..=5).contains(&tail.len()) && tail.iter().all(|&unit| char::from_u32(unit.into()).is_some_and(|c| c.is_ascii_alphanumeric()));
    let name = match name.iter().rposition(|&unit| unit == u16::from(b'.')) {
        Some(at) if at > 0 && short(&name[at + 1..]) => &name[..at],
        _ => name,
    };
    let name: String = from_utf16(name).map(|c| if c < ' ' || "\\/:*?\"<>|".contains(c) { '-' } else { c }).take(100).collect();
    let name = name.trim_matches([' ', '.']);
    let start = format!("{}.pdf", if name.is_empty() { "Dokument" } else { name });
    let mut file = [0u16; 1024];
    file[..1023].iter_mut().zip(start.encode_utf16()).for_each(|(to, unit)| *to = unit);
    let (filter, caption, extension) = (wide("PDF-Dokument\0*.pdf\0"), wide(NAME), wide("pdf"));
    let owner = found("user32.dll", c"GetActiveWindow").map_or(0, |found| transmute::<usize, unsafe extern "system" fn() -> nt::Word>(found)());
    // Der Ordner des Programms ist oft gesperrt, „Dokumente“ gehört immer dem Benutzer.
    type Place = unsafe extern "system" fn(nt::Word, i32, nt::Word, u32, *mut u16) -> i32;
    let mut place = [0u16; 260];
    if let Some(find) = found("shell32.dll", c"SHGetFolderPathW") {
        transmute::<usize, Place>(find)(0, 5, 0, 0, place.as_mut_ptr());
    }
    let mut question = Question { size: size_of::<Question>() as u32, owner, instance: 0, filter: filter.as_ptr(), custom: core::ptr::null_mut(), custom_size: 0, filter_index: 1,
        file: file.as_mut_ptr(), file_size: 1024, title: core::ptr::null_mut(), title_size: 0, folder: place.as_ptr(), caption: caption.as_ptr(),
        flags: 2 | 4 | 0x800, // vorm Ersetzen fragen, nicht nur zum Lesen, Ordner muss es geben
        offsets: [0; 2], extension: extension.as_ptr(), data: 0, hook: 0, template: null(), more: core::ptr::null_mut(), reserved: 0, extra: 0 };
    let show = found("comdlg32.dll", c"GetSaveFileNameW")?;
    (transmute::<usize, Ask>(show)(&mut question) != 0).then(|| slice(file.as_ptr()).to_vec())
}
unsafe fn begin(handle: u64, name: Vec<u16>, output: Vec<u16>) -> i32 {
    match gdi().dc(handle).map(|dc| dc.paper.as_ref().map(|paper| paper.goal.is_some())) {
        None => {
            client::set_last_error(6);
            return FAILED;
        }
        Some(None) => return FAILED,
        Some(Some(true)) => {
            client::set_last_error(87);
            return FAILED;
        }
        _ => {}
    }
    // „FILE:“ und der eigene Anschluss heißen: fragen.
    let goal = if output.is_empty() || output.last() == Some(&u16::from(b':')) { ask(&name) } else { Some(output) };
    let Some(goal) = goal else {
        client::set_last_error(CANCELLED);
        return FAILED;
    };
    let mut gdi = gdi();
    let Some(paper) = gdi.dc(handle).and_then(|dc| dc.paper.as_mut()) else { return FAILED };
    paper.pdf = Pdf::new(&from_utf16(&name).collect::<String>());
    (paper.goal, paper.page) = (Some(goal), false);
    1
}
#[bridge::export]
pub unsafe extern "system" fn StartDocW(dc: u64, order: *const Order<u16>) -> i32 {
    let read = |text: *const u16| if text.is_null() { Vec::new() } else { slice(text).to_vec() };
    match order.is_null() {
        true => curves::wrong() - 1,
        false => begin(dc, read((*order).name), read((*order).output)),
    }
}
#[bridge::export]
pub unsafe extern "system" fn StartDocA(dc: u64, order: *const Order<u8>) -> i32 {
    let read = |text: *const u8| if text.is_null() { Vec::new() } else { utf16(from_ansi(slice(text))).collect() };
    match order.is_null() {
        true => curves::wrong() - 1,
        false => begin(dc, read((*order).name), read((*order).output)),
    }
}
/// Ein Schritt in einem offenen Auftrag
fn step(handle: u64, work: impl FnOnce(&mut Paper) -> bool) -> i32 {
    let mut gdi = gdi();
    let Some(dc) = gdi.dc(handle) else {
        client::set_last_error(6);
        return FAILED;
    };
    let done = dc.paper.as_mut().filter(|paper| paper.goal.is_some()).is_some_and(|paper| work(paper));
    if done { 1 } else { FAILED }
}
#[bridge::export]
pub extern "system" fn StartPage(dc: u64) -> i32 {
    step(dc, |paper| {
        paper.pdf.page(paper.size.0, paper.size.1, DOTS);
        paper.page = true;
        true
    })
}
#[bridge::export]
pub extern "system" fn EndPage(dc: u64) -> i32 {
    step(dc, |paper| {
        paper.pdf.end();
        core::mem::take(&mut paper.page)
    })
}
unsafe fn save(path: &[u16], data: &[u8]) -> bool {
    let path: Vec<u16> = path.iter().copied().chain([0]).collect();
    let file = CreateFileW(path.as_ptr(), 0x4000_0000, 1, 0, 2, 0x80, 0);
    if file == NO_HANDLE {
        return false;
    }
    let good = data.chunks(1 << 20).all(|part| {
        let mut count = 0;
        WriteFile(file, part.as_ptr(), part.len() as u32, &mut count, 0) != 0 && count as usize == part.len()
    });
    CloseHandle(file);
    good
}
#[bridge::export]
pub unsafe extern "system" fn EndDoc(dc: u64) -> i32 {
    let mut found = None;
    let result = step(dc, |paper| {
        paper.page = false;
        found = paper.goal.take().map(|goal| (goal, core::mem::replace(&mut paper.pdf, Pdf::new(""))));
        true
    });
    // Packen und Schreiben dauern, andere Threads zeichnen so lange weiter.
    let good = found.is_none_or(|(goal, pdf)| pdf.pages() == 0 || save(&goal, &pdf.finish()));
    if good { result } else { FAILED }
}
#[bridge::export]
pub extern "system" fn AbortDoc(dc: u64) -> i32 {
    step(dc, |paper| {
        (paper.goal, paper.page, paper.pdf) = (None, false, Pdf::new(""));
        true
    })
}
/// Danach fragt Windows, ob es abbrechen soll. Bei uns ist ein Blatt sofort fertig.
#[bridge::export]
pub extern "system" fn SetAbortProc(dc: u64, _work: u64) -> i32 {
    match gdi().dc(dc) {
        Some(dc) if dc.paper.is_some() => return 1,
        Some(_) => {}
        None => client::set_last_error(6),
    }
    FAILED
}
