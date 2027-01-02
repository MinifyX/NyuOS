// SPDX-License-Identifier: GPL-2.0-or-later
//! Punkte in den Formaten der Programme (DIB). Gezeichnet wird immer mit 32 Bit je Punkt. Gehört das Bild dem Programm
//! und sieht anders aus, holt `Bitmap::line` die Zeile vorher herein, und `Bitmap::settle` schreibt danach zurück, was sich geändert hat.
use crate::*;
use alloc::boxed::Box;
use bitmap::Info;

pub const RGB555: [u32; 3] = [0x7c00, 0x3e0, 0x1f];
pub const RGB888: [u32; 3] = [0xff_0000, 0xff00, 0xff];

#[derive(Clone, PartialEq)]
pub enum Format {
    /// 1, 4 oder 8 Bit, die Farbtafel hat immer alle Einträge.
    Table(u32, Vec<u32>),
    /// 16 oder 32 Bit, je eine Maske für Rot, Grün und Blau
    Masks(u32, [u32; 3]),
    Triple,
}
impl Format {
    pub fn depth(&self) -> u32 {
        match self {
            Format::Table(depth, _) | Format::Masks(depth, _) => *depth,
            Format::Triple => 24,
        }
    }
    /// So liegen die Punkte auch in unseren Bildern.
    pub fn is_own(&self) -> bool {
        *self == Format::Masks(32, RGB888)
    }
    /// Länge einer Zeile, sie endet auf einer Grenze von vier Bytes.
    pub fn stride(&self, width: i32) -> usize {
        (width as usize * self.depth() as usize).div_ceil(32) * 4
    }
    /// Farbe des Punkts an der Stelle `x`
    ///
    /// # Safety
    /// Die Zeile muss so weit lesbar sein.
    pub unsafe fn read(&self, row: *const u8, x: usize) -> u32 {
        match self {
            Format::Table(depth, table) => {
                let depth = *depth as usize;
                let shift = 8 - depth - x * depth % 8;
                table[usize::from(row.add(x * depth / 8).read()) >> shift & ((1 << depth) - 1)]
            }
            Format::Triple => {
                let at = row.add(3 * x);
                u32::from_le_bytes([at.read(), at.add(1).read(), at.add(2).read(), 0])
            }
            Format::Masks(16, masks) => masks.iter().fold(0, |all, &mask| all << 8 | wide(row.cast::<u16>().add(x).read_unaligned().into(), mask)),
            Format::Masks(_, RGB888) => row.cast::<u32>().add(x).read_unaligned() & 0xff_ffff,
            Format::Masks(_, masks) => masks.iter().fold(0, |all, &mask| all << 8 | wide(row.cast::<u32>().add(x).read_unaligned(), mask)),
        }
    }
    /// # Safety
    /// Die Zeile muss so weit beschreibbar sein.
    pub unsafe fn write(&self, row: *mut u8, x: usize, color: u32, last: &mut (u32, u8)) {
        match self {
            Format::Table(depth, table) => {
                if last.0 != color {
                    *last = (color, nearest(table, color));
                }
                let depth = *depth as usize;
                let (at, shift, mask) = (row.add(x * depth / 8), 8 - depth - x * depth % 8, ((1u32 << depth) - 1) as u8);
                at.write(at.read() & !(mask << shift) | (last.1 & mask) << shift);
            }
            Format::Triple => core::ptr::copy_nonoverlapping(color.to_le_bytes().as_ptr(), row.add(3 * x), 3),
            Format::Masks(16, masks) => row.cast::<u16>().add(x).write_unaligned(narrow(color, masks) as u16),
            Format::Masks(_, masks) => row.cast::<u32>().add(x).write_unaligned(narrow(color, masks)),
        }
    }
}
/// Für `write`: Noch ist keine Farbe nachgesehen.
pub const NO_COLOR: (u32, u8) = (u32::MAX, 0);

/// Anteil unter dieser Maske, auf 8 Bit gebracht. Fehlende Stellen füllen wie bei Windows die obersten auf.
fn wide(value: u32, mask: u32) -> u32 {
    let bits = mask.count_ones();
    if bits == 0 {
        return 0;
    }
    let part = (value & mask) >> mask.trailing_zeros();
    if bits >= 8 { part >> (bits - 8) } else { (part << (8 - bits) | part << 8 >> (2 * bits).min(16)) & 255 }
}
fn narrow(color: u32, masks: &[u32; 3]) -> u32 {
    masks.iter().zip([16, 8, 0]).fold(0, |all, (&mask, shift)| {
        let (part, bits) = (color >> shift & 255, mask.count_ones());
        if bits == 0 {
            return all;
        }
        all | (if bits >= 8 { part << (bits - 8) } else { part >> (8 - bits) }) << mask.trailing_zeros()
    })
}
/// Eintrag mit der ähnlichsten Farbe, bei Gleichstand der erste
pub fn nearest(table: &[u32], color: u32) -> u8 {
    let far = |other: u32| (0..3).map(|i| ((other >> (8 * i) & 255) as i32 - (color >> (8 * i) & 255) as i32).pow(2)).sum::<i32>();
    (0..table.len()).min_by_key(|&at| far(table[at])).unwrap_or(0) as u8
}

/// Farbtafel, die Windows nimmt, wenn das Bild keine hat
pub fn table(depth: u32) -> Vec<u32> {
    const LOW: [u32; 8] = [0, 0x80_0000, 0x8000, 0x80_8000, 0x80, 0x80_0080, 0x8080, 0xc0_c0c0];
    const HIGH: [u32; 8] = [0x80_8080, 0xff_0000, 0xff00, 0xff_ff00, 0xff, 0xff_00ff, 0xffff, 0xff_ffff];
    match depth {
        1 => vec![0, 0xff_ffff],
        // Hier steht das dunkle Grau vor dem hellen.
        4 => LOW[..7].iter().chain(&[0x80_8080, 0xc0_c0c0]).chain(&HIGH[1..]).copied().collect(),
        // Zwischen den Systemfarben: vier Stufen Blau, je acht Stufen Grün und Rot
        _ => {
            let cube = |at: u32| (at % 8 * 32) << 16 | (at / 8 % 8 * 32) << 8 | at / 64 * 64;
            let mut all: Vec<u32> = (0..256).map(cube).collect();
            all[..8].copy_from_slice(&LOW);
            all[8..10].copy_from_slice(&[0xc0_dcc0, 0xa6_caf0]);
            all[246..248].copy_from_slice(&[0xff_fbf0, 0xa0_a0a4]);
            all[248..].copy_from_slice(&HIGH);
            all
        }
    }
}

/// Bild, dessen Punkte das Programm sieht (`CreateDIBSection`)
pub struct Dib {
    pub format: Format,
    pub stride: usize,
    pub bits: *mut u8,
    /// Kopf, wie `GetObject` ihn nennt
    pub header: Info,
    /// Speicher eines Abschnitts: Handle, Stelle darin und wo er eingeblendet ist
    pub section: Option<(u64, u32, u64)>,
    /// The memory belongs to somebody else (`D3DKMTCreateDCFromMemory`).
    is_lent: bool,
    /// Zeilen, die gerade mit 32 Bit je Punkt da sind. Leer, wenn das Bild selbst so aussieht.
    pub open: Vec<bool>,
}
impl Dib {
    /// `None`: Speicher voll, oder der Abschnitt ist zu klein.
    pub unsafe fn new(format: Format, header: Info, section: u64, offset: u32) -> Option<Box<Self>> {
        let stride = format.stride(header.width);
        let size = stride.checked_mul(header.height as usize).filter(|&size| size <= 1 << 30)?;
        let (bits, section) = if section == 0 {
            // Eigene Seiten wie unter Windows: Dahinter liegt nichts, was ein Schreiber über den Rand hinaus träfe.
            (client::kernel32::VirtualAlloc(0, size as u64, 0x3000, 4) as *mut u8, None)
        } else {
            const WRITE: u32 = 2;
            let base = client::kernel32::MapViewOfFile(section, WRITE, 0, 0, u64::from(offset) + size as u64);
            ((base != 0).then_some((base + u64::from(offset)) as *mut u8)?, Some((section, offset, base)))
        };
        let open = if format.is_own() { Vec::new() } else { vec![false; header.height as usize] };
        (!bits.is_null()).then(|| Box::new(Dib { format, stride, bits, header, section, is_lent: false, open }))
    }
    /// Over memory of the caller, each line has room for `whole` points.
    pub fn lent(format: Format, header: Info, bits: *mut u8, whole: i32) -> Box<Self> {
        let open = if format.is_own() { Vec::new() } else { vec![false; header.height as usize] };
        Box::new(Dib { stride: format.stride(whole), format, bits, header, section: None, is_lent: true, open })
    }
}
impl Drop for Dib {
    fn drop(&mut self) {
        match self.section {
            _ if self.is_lent => {}
            Some((.., base)) => unsafe {
                client::kernel32::UnmapViewOfFile(base);
            },
            None => unsafe {
                client::kernel32::VirtualFree(self.bits as u64, 0, 0x8000);
            },
        }
    }
}

/// Packt BI_RLE8 und BI_RLE4 aus. Unten ist die erste Zeile, was fehlt, ist Farbe 0.
pub fn unpack(data: &[u8], width: usize, height: usize, half: bool, stride: usize) -> Option<Vec<u8>> {
    let mut to = Vec::new();
    to.try_reserve_exact(stride.checked_mul(height)?).ok()?;
    to.resize(stride * height, 0u8);
    let mut put = |x: usize, y: usize, value: u8| {
        if x < width && y < height {
            if half { to[y * stride + x / 2] |= value << if x % 2 == 0 { 4 } else { 0 } } else { to[y * stride + x] = value }
        }
    };
    let (mut at, mut x, mut y) = (0, 0usize, 0usize);
    let pick = |byte: u8, i: usize| if !half { byte } else if i % 2 == 0 { byte >> 4 } else { byte & 15 };
    while let (Some(&count), Some(&value)) = (data.get(at), data.get(at + 1)) {
        at += 2;
        match (count, value) {
            (0, 0) => (x, y) = (0, y + 1),
            (0, 1) => break,
            (0, 2) => {
                let (Some(&right), Some(&up)) = (data.get(at), data.get(at + 1)) else { break };
                (x, y, at) = (x + usize::from(right), y + usize::from(up), at + 2);
            }
            // So viele einzelne Punkte, aufgefüllt auf zwei Bytes
            (0, count) => {
                let count = usize::from(count);
                let size = if half { count.div_ceil(2) } else { count };
                let Some(part) = data.get(at..at + size) else { break };
                (0..count).for_each(|i| put(x + i, y, pick(part[if half { i / 2 } else { i }], i)));
                (x, at) = (x + count, at + size.next_multiple_of(2));
            }
            (count, value) => {
                (0..usize::from(count)).for_each(|i| put(x + i, y, pick(value, i)));
                x += usize::from(count);
            }
        }
    }
    Some(to)
}
