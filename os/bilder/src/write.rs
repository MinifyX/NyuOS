// SPDX-License-Identifier: GPL-2.0-or-later
//! PNG schreiben. Gepackt wird einfach: gleiche Punkte hintereinander zählen, alles andere steht mit festen Zeichen da.
use alloc::vec::Vec;

struct Bits {
    all: Vec<u8>,
    held: u32,
    count: u32,
}
impl Bits {
    /// Das niedrigste Bit zuerst
    fn put(&mut self, value: u32, count: u32) {
        self.held |= value << self.count;
        self.count += count;
        while self.count >= 8 {
            self.all.push(self.held as u8);
            self.held >>= 8;
            self.count -= 8;
        }
    }
    /// Zeichen stehen mit dem höchsten Bit zuerst.
    fn code(&mut self, code: u32, count: u32) {
        self.put(code.reverse_bits() >> (32 - count), count);
    }
    /// Wert oder Länge in der festen Tafel
    fn symbol(&mut self, symbol: u32) {
        match symbol {
            0..=143 => self.code(0x30 + symbol, 8),
            144..=255 => self.code(0x190 + symbol - 144, 9),
            256..=279 => self.code(symbol - 256, 7),
            _ => self.code(0xc0 + symbol - 280, 8),
        }
    }
}
/// Vier Bytes zurück liegt derselbe Kanal des Punkts davor.
const BACK: usize = 4;
fn pack(data: &[u8]) -> Vec<u8> {
    let mut bits = Bits { all: Vec::from([0x78, 1]), held: 0, count: 0 };
    bits.put(1, 1);
    bits.put(1, 2);
    let mut at = 0;
    while at < data.len() {
        let same = if at < BACK { 0 } else { data[at..].iter().zip(&data[at - BACK..]).take(258).take_while(|(a, b)| a == b).count() };
        // Längen: 258 ganz, 11 bis 18 mit einem Bit dahinter, sonst Wert für Wert
        let used = match same {
            258 => (bits.symbol(285), 258).1,
            4..=10 => (bits.symbol(254 + same as u32), same).1,
            11.. => {
                let same = same.min(18) as u32;
                bits.symbol(265 + (same - 11) / 2);
                bits.put((same - 11) % 2, 1);
                same as usize
            }
            _ => (bits.symbol(data[at].into()), 0).1,
        };
        if used > 0 {
            bits.code(3, 5);
        }
        at += used.max(1);
    }
    bits.symbol(256);
    bits.put(0, 7);
    let (a, b) = data.iter().fold((1u32, 0u32), |(a, b), &byte| {
        let a = (a + u32::from(byte)) % 65521;
        (a, (b + a) % 65521)
    });
    bits.all.extend((b << 16 | a).to_be_bytes());
    bits.all
}
fn chunk(file: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    file.extend((data.len() as u32).to_be_bytes());
    let start = file.len();
    file.extend(name);
    file.extend(data);
    let sum = file[start..].iter().fold(!0u32, |sum, &byte| (0..8).fold(sum ^ u32::from(byte), |sum, _| sum >> 1 ^ (0xedb8_8320 & (sum & 1).wrapping_neg())));
    file.extend((!sum).to_be_bytes());
}
/// `pixels`: 0xAARRGGBB, Zeile für Zeile. `density`: Punkte je Meter
pub fn png(width: u32, height: u32, pixels: &[u32], density: [u32; 2]) -> Vec<u8> {
    let mut file = Vec::from(*b"\x89PNG\r\n\x1a\n");
    let mut head = Vec::from(width.to_be_bytes());
    head.extend(height.to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    chunk(&mut file, b"IHDR", &head);
    let mut size = Vec::from(density[0].to_be_bytes());
    size.extend(density[1].to_be_bytes());
    size.push(1);
    chunk(&mut file, b"pHYs", &size);
    let mut rows = Vec::with_capacity(pixels.len() * 4 + height as usize);
    for row in pixels.chunks(width.max(1) as usize) {
        rows.push(0);
        row.iter().for_each(|pixel| rows.extend([(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8, (pixel >> 24) as u8]));
    }
    chunk(&mut file, b"IDAT", &pack(&rows));
    chunk(&mut file, b"IEND", &[]);
    file
}
