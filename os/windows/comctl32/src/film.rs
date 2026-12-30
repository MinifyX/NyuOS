// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Filme ohne Ton (SysAnimate32): AVI, unverdichtet oder mit RLE8
//!
//! Die Datei gilt als feindlich. Jede Stelle wird geprüft, und jedes Bild kostet höchstens so viel, wie es groß ist.
use crate::common::*;
use alloc::vec::Vec;
use client::{kernel32::*, resource::{Id, Resources}};
use grafik::{icon, theme, Rect};
use gui::*;
use gui::own_color as color;

const CENTER: u32 = 1;
const TRANSPARENT: u32 = 2;
const AUTO: u32 = 4;
const MOST_BYTES: u64 = 64 << 20;
const MOST_SIDE: i32 = 1024;

// ---- Datei ----

struct Clip {
    bytes: Vec<u8>,
    /// Kopf und Farbtabelle, davor passt jedes Bild
    head: Vec<u8>,
    packed: bool,
    size: (i32, i32),
    /// Anfang und Ende jedes Bilds
    frames: Vec<(usize, usize)>,
    period: u32,
    /// Das Bild, das gerade gilt, und seine Nummer
    picture: Vec<u32>,
    at: Option<usize>,
    /// Oben links im ersten Bild, mit `TRANSPARENT` ist diese Farbe durchsichtig.
    key: u32,
}
fn long(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}
/// Stücke zwischen zwei Stellen: Name, Anfang und Ende. Bei Listen ist es der Name der Liste, sie beginnt dahinter.
fn chunks(bytes: &[u8], from: usize, to: usize) -> impl Iterator<Item = ([u8; 4], bool, usize, usize)> + '_ {
    let mut at = from;
    core::iter::from_fn(move || {
        let (name, length) = (bytes.get(at..at + 4)?, long(bytes, at + 4)? as usize);
        let (start, end) = (at + 8, (at + 8).checked_add(length)?.min(to));
        if start > to {
            return None;
        }
        at = end + length % 2;
        let list = name == b"LIST" || name == b"RIFF";
        let (name, start) = if list { (bytes.get(start..start + 4)?, start + 4) } else { (name, start) };
        Some((name.try_into().ok()?, list, start.min(end), end))
    })
}
fn find(bytes: &[u8], (from, to): (usize, usize), wanted: &[u8; 4]) -> Option<(usize, usize)> {
    chunks(bytes, from, to).find(|chunk| chunk.0 == *wanted).map(|chunk| (chunk.2, chunk.3))
}
impl Clip {
    fn read(bytes: Vec<u8>) -> Option<Clip> {
        let whole = find(&bytes, (0, bytes.len()), b"AVI ")?;
        let header = find(&bytes, whole, b"hdrl")?;
        // Ton bleibt weg, der erste Bildstrom zählt.
        let (number, stream) = chunks(&bytes, header.0, header.1).filter(|chunk| chunk.0 == *b"strl").enumerate()
            .map(|(number, chunk)| (number, (chunk.2, chunk.3)))
            .find(|(_, stream)| find(&bytes, *stream, b"strh").is_some_and(|(at, _)| bytes.get(at..at + 4) == Some(b"vids")))?;
        let format = find(&bytes, stream, b"strf")?;
        let format = &bytes[format.0..format.1];
        let (start, depth, packing) = (long(format, 0)? as usize, long(format, 12)? >> 16, long(format, 16)?);
        let size = (long(format, 4)? as i32, (long(format, 8)? as i32).checked_abs()?);
        let packed = packing == 1 && depth == 8 && long(format, 8)? as i32 > 0;
        let fits = (1..=MOST_SIDE).contains(&size.0) && (1..=MOST_SIDE).contains(&size.1);
        if number > 99 || !fits || packing != 0 && !packed || !matches!(depth, 1 | 4 | 8 | 16 | 24 | 32) || !(40..=124).contains(&start) {
            return None;
        }
        let colors = match (depth, long(format, 32)? as usize) {
            (16.., _) => 0,
            (_, 0) => 1 << depth,
            (_, used) => used.min(1 << depth),
        };
        let mut head = format.get(..start + 4 * colors)?.to_vec();
        head[16..20].fill(0);
        // Bilder stehen auch zu mehreren in Listen namens „rec “.
        let movie = find(&bytes, whole, b"movi")?;
        let own = [b'0' + number as u8 / 10, b'0' + number as u8 % 10];
        let mut frames = Vec::new();
        for (name, list, from, to) in chunks(&bytes, movie.0, movie.1) {
            let inside = if list { chunks(&bytes, from, to).collect() } else { alloc::vec![(name, false, from, to)] };
            for (name, _, from, to) in inside.into_iter().filter(|chunk| chunk.0[..2] == own) {
                match &name[2..] {
                    b"db" | b"dc" => frames.push((from, to)),
                    b"pc" => return None, // Wechselnde Farben lehnt auch Windows ab.
                    _ => {}
                }
            }
        }
        let main = find(&bytes, header, b"avih").and_then(|(at, _)| long(&bytes, at)).unwrap_or(0);
        let period = if main == 0 { 100 } else { (main / 1000).clamp(10, 10_000) };
        let mut clip = Clip { picture: alloc::vec![0xff00_0000; (size.0 * size.1) as usize], bytes, head, packed, size, frames, period,
            at: None, key: 0 };
        if clip.frames.is_empty() || !clip.show(0) {
            return None;
        }
        clip.key = clip.picture[0];
        Some(clip)
    }
    /// Stellt dieses Bild her. Verdichtete enthalten nur, was sich geändert hat, deshalb kommen alle davor mit.
    fn show(&mut self, to: usize) -> bool {
        let first = match self.at {
            Some(at) if at == to => return true,
            Some(at) if at < to => at + 1,
            _ => 0,
        };
        // Ohne Verdichtung reicht das letzte, das nicht leer ist. Leer heißt: wie das davor.
        let first = if self.packed { first } else { (first..=to).rev().find(|&at| self.frames[at].0 < self.frames[at].1).unwrap_or(to) };
        for at in first..=to {
            let (from, end) = self.frames[at];
            if from == end {
                continue;
            }
            if self.packed {
                self.unpack(from, end);
            } else {
                let image: Vec<u8> = self.head.iter().chain(&self.bytes[from..end]).copied().collect();
                let Some(image) = icon::read(&image, false) else { return false };
                self.picture = image.pixels.into_iter().map(|pixel| pixel | 0xff00_0000).collect();
            }
        }
        self.at = Some(to);
        true
    }
    /// RLE8: Zeilen von unten nach oben. Was über den Rand geht, fällt weg.
    fn unpack(&mut self, from: usize, to: usize) {
        let Clip { bytes, head, picture, size: (width, height), .. } = self;
        let (colors, width, height) = (long(head, 0).unwrap_or(40) as usize, *width as usize, *height as usize);
        let mut put = |x: usize, y: usize, value: u8| if x < width && y < height {
            let color = long(head, colors + 4 * usize::from(value)).unwrap_or(0);
            picture[(height - 1 - y) * width + x] = color & 0xff_ffff | 0xff00_0000;
        };
        let (mut x, mut y) = (0, 0);
        let mut rest = &bytes[from..to];
        while let [count, value, more @ ..] = rest {
            rest = more;
            match (*count, *value) {
                (0, 0) => (x, y) = (0, y + 1),
                (0, 1) => return,
                (0, 2) => {
                    let [right, up, more @ ..] = rest else { return };
                    (x, y, rest) = (x + usize::from(*right), y + usize::from(*up), more);
                }
                (0, count) => {
                    let count = usize::from(count);
                    for (i, &value) in rest.iter().take(count).enumerate() {
                        put(x + i, y, value);
                    }
                    x += count;
                    rest = rest.get(count + count % 2..).unwrap_or(&[]);
                }
                (count, value) => {
                    (0..usize::from(count)).for_each(|i| put(x + i, y, value));
                    x += usize::from(count);
                }
            }
        }
    }
}
unsafe fn file(name: &[u16]) -> Option<Vec<u8>> {
    let name: Vec<u16> = name.iter().copied().chain([0]).collect();
    let file = CreateFileW(name.as_ptr(), 0x8000_0000, 1, 0, 3, 0, 0);
    if file == client::NO_HANDLE {
        return None;
    }
    let mut size = 0;
    let known = GetFileSizeEx(file, &mut size) != 0 && size <= MOST_BYTES;
    let mut bytes = alloc::vec![0u8; if known { size as usize } else { 0 }];
    let mut count = 0;
    let done = known && ReadFile(file, bytes.as_mut_ptr(), size as u32, &mut count, 0) != 0 && u64::from(count) == size;
    CloseHandle(file);
    done.then_some(bytes)
}
/// Aus den Ressourcen des Programms unter „AVI“, sonst aus einer Datei
unsafe fn load(module: u64, name: u64, wide: bool) -> Option<Clip> {
    let text = if name > 0xffff { read_text(name, wide) } else { Vec::new() };
    let id = if name > 0xffff { Id::text(&text) } else { Id::Number(name as u16) };
    let kind: Vec<u16> = "AVI".encode_utf16().collect();
    let found = Resources::of(module).and_then(|all| Some(all.bytes(all.find(&Id::Text(&kind), &id, 0)?).to_vec()));
    let bytes = match found {
        Some(bytes) => bytes,
        None if name > 0xffff => file(&text)?,
        None => return None,
    };
    Clip::read(bytes)
}

// ---- Fenster ----

#[derive(Default)]
struct Film {
    clip: Option<Clip>,
    /// Was zu sehen ist
    now: usize,
    /// Von, bis und wie oft noch, `u32::MAX` = immer
    playing: Option<(usize, usize, u32)>,
}
static ALL: Store<Film> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Film) -> T) -> Option<T> {
    ALL.with(handle, work)
}
/// ACN_START und ACN_STOP
unsafe fn tell(handle: u64, code: u64) {
    SendMessageW(GetParent(handle), 0x111, code << 16 | u64::from(number(handle) as u16), handle as i64);
}
unsafe fn stop(handle: u64) {
    if with(handle, |film| film.playing.take()).flatten().is_some() {
        KillTimer(handle, 1);
        tell(handle, 2);
    }
}
unsafe fn open(handle: u64, module: u64, name: u64, wide: bool) -> bool {
    stop(handle);
    with(handle, |film| *film = Film::default());
    repaint(handle);
    if name == 0 {
        return true;
    }
    let module = if module == 0 { GetWindowLongPtrW(handle, -6) as u64 } else { module };
    let Some(clip) = load(module, name, wide) else { return false };
    let (width, height) = clip.size;
    with(handle, |film| film.clip = Some(clip));
    let style = style(handle);
    if style & CENTER == 0 {
        SetWindowPos(handle, 0, 0, 0, width, height, 0x16);
    }
    if style & AUTO != 0 {
        play(handle, u32::MAX, 0, usize::MAX);
    }
    true
}
unsafe fn play(handle: u64, times: u32, from: usize, to: usize) -> bool {
    let Some(period) = with(handle, |film| {
        let clip = film.clip.as_ref()?;
        let last = clip.frames.len() - 1;
        let to = to.min(last);
        film.now = from.min(to);
        film.playing = (times != 0).then_some((film.now, to, times));
        Some(clip.period)
    }).flatten() else {
        return false;
    };
    repaint(handle);
    if times != 0 {
        SetTimer(handle, 1, period, 0);
        tell(handle, 1);
    }
    true
}
unsafe fn tick(handle: u64) {
    let go = with(handle, |film| {
        let Some((from, to, times)) = &mut film.playing else { return false };
        if film.now < *to {
            film.now += 1;
        } else if *times == 1 {
            return false; // Das letzte Bild bleibt stehen.
        } else {
            *times -= u32::from(*times != u32::MAX);
            film.now = *from;
        }
        true
    });
    if go == Some(true) { repaint(handle) } else { stop(handle) }
}
unsafe fn paint(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let (all, style) = (size(handle), style(handle));
    let brush = SendMessageW(GetParent(handle), 0x138, dc, handle as i64) as u64;
    if brush == 0 {
        fill(dc, &all, color(theme::CANVAS));
    } else {
        FillRect(dc, &all, brush);
    }
    let image = with(handle, |film| {
        let clip = film.clip.as_mut()?;
        clip.show(film.now);
        let clear = |pixel: &u32| if style & TRANSPARENT != 0 && *pixel == clip.key { 0 } else { *pixel };
        Some((clip.picture.iter().map(clear).collect::<Vec<_>>(), clip.size))
    }).flatten();
    if let Some((pixels, (width, height))) = image {
        let (x, y) = if style & CENTER != 0 { ((all.right - width) / 2, (all.bottom - height) / 2) } else { (0, 0) };
        NyuDrawPixels(dc, &Rect::sized(x, y, width, height), pixels.as_ptr(), width, height);
    }
    EndPaint(handle, &info);
}
#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x81 => ALL.add(handle, Film::default()),
        0x82 => drop(ALL.remove(handle)),
        2 => with(handle, |film| film.playing = None).unwrap_or(()),
        5 => repaint(handle),
        0xf => {
            paint(handle);
            return 0;
        }
        0x14 => return 1,
        0x113 => {
            tick(handle);
            return 0;
        }
        // ACM_OPEN in beiden Zeichenarten, ACM_PLAY, ACM_STOP, ACM_ISPLAYING
        0x464 | 0x467 => return open(handle, first, second as u64, message == 0x467).into(),
        0x465 => {
            let to = (second >> 16) as u16;
            return play(handle, first as u32, second as u16 as usize, if to == u16::MAX { usize::MAX } else { to.into() }).into();
        }
        0x466 => {
            stop(handle);
            return 1;
        }
        0x468 => return with(handle, |film| film.playing.is_some()).unwrap_or(false).into(),
        _ => {}
    }
    DefWindowProcW(handle, message, first, second)
}
