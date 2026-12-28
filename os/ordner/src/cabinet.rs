// SPDX-License-Identifier: GPL-2.0-or-later
//! Was in den Blöcken einer Cabinet-Datei steckt, nach Microsofts offener Beschreibung (MS-CAB). Jeder ergibt höchstens 32 KiB.
use crate::{deflate::inflate_after, lzx::{Lzx, FRAME}};
use alloc::vec::Vec;

enum Method {
    Stored,
    Zip,
    Lzx(Lzx),
}
pub struct Unpacker {
    method: Method,
    /// Der letzte Block. Bei `Zip` darf sich der nächste darauf beziehen.
    last: Vec<u8>,
}
impl Unpacker {
    /// `kind` steht so beim Ordner. Quantum kennen wir nicht.
    pub fn new(kind: u16) -> Option<Self> {
        let method = match kind & 0xf {
            0 => Method::Stored,
            1 => Method::Zip,
            3 => Method::Lzx(Lzx::new(u32::from(kind >> 8 & 0x1f))?),
            _ => return None,
        };
        Some(Unpacker { method, last: Vec::new() })
    }
    /// Der nächste Block, entpackt zu genau `size` Bytes. Nach einem Fehler geht es in diesem Ordner nicht weiter.
    pub fn block(&mut self, data: &[u8], size: usize) -> Option<&[u8]> {
        if size > FRAME {
            return None;
        }
        match &mut self.method {
            Method::Stored => self.last = data.to_vec(),
            Method::Lzx(lzx) => self.last = lzx.frame(data, size)?.to_vec(),
            Method::Zip => {
                let mut data = data.strip_prefix(b"CK")?;
                let mut new: Vec<u8> = Vec::with_capacity(size);
                let result = inflate_after(&self.last, &mut |part| {
                    part.extend(core::mem::take(&mut data));
                    Ok(())
                }, &mut |part| {
                    new.extend(part);
                    if new.len() > size { Err(()) } else { Ok(()) }
                });
                result.ok()?;
                // Ein kurzer Block kommt nur am Ende, trotzdem reicht der Rückblick immer volle 32 KiB.
                let kept = self.last.len().saturating_sub(FRAME - new.len().min(FRAME));
                self.last.drain(..kept);
                let from = self.last.len();
                self.last.extend(new);
                return self.last.get(from..).filter(|new| new.len() == size);
            }
        }
        Some(&self.last[..]).filter(|new| new.len() == size)
    }
}
/// Prüfsumme über einen Block, `before` ist das Ergebnis des vorigen Stücks.
pub fn checksum(data: &[u8], before: u32) -> u32 {
    let mut words = data.chunks_exact(4);
    let sum = words.by_ref().fold(before, |sum, word| sum ^ u32::from_le_bytes([word[0], word[1], word[2], word[3]]));
    // Der Rest zählt andersherum.
    sum ^ words.remainder().iter().fold(0, |rest, &byte| rest << 8 | u32::from(byte))
}

#[cfg(test)]
mod test {
    use super::*;
    /// Entpackt den ersten Ordner eines Archivs ohne Zusatzfelder.
    fn all(cab: &[u8]) -> Option<Vec<u8>> {
        let short = |at: usize| Some(u16::from_le_bytes(cab.get(at..at + 2)?.try_into().ok()?));
        let mut at = usize::from(short(36)?) | usize::from(short(38)?) << 16;
        let mut unpacker = Unpacker::new(short(42)?)?;
        let mut out = Vec::new();
        for _ in 0..short(40)? {
            let (length, size) = (short(at + 4)?, short(at + 6)?);
            let data = cab.get(at + 8..at + 8 + usize::from(length))?;
            // Manche Packer lassen sie weg.
            assert!(cab[at..at + 4] == [0; 4] || cab[at..at + 4] == checksum(&cab[at + 4..at + 8], checksum(data, 0)).to_le_bytes());
            out.extend(unpacker.block(data, size.into())?);
            at += 8 + usize::from(length);
        }
        Some(out)
    }
    /// Von `makecab` gepackt, dreimal derselbe Inhalt: Text, Programmcode mit Sprüngen und Zufall
    #[test]
    fn all_methods_agree() {
        let plain = all(include_bytes!("../test/ohne.cab")).unwrap();
        assert!(plain.starts_with(b"Zeile 0: ") && plain.len() > 80_000);
        assert!(all(include_bytes!("../test/zip.cab")).unwrap() == plain);
        assert!(all(include_bytes!("../test/lzx.cab")).unwrap() == plain);
    }
    /// Kaputte Daten dürfen nur scheitern oder Unsinn ergeben, nie abstürzen.
    #[test]
    fn survives_damage() {
        let mut chance = 77u32;
        let mut next = |most: usize| {
            chance = chance.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (chance >> 8) as usize % most
        };
        for cab in [&include_bytes!("../test/zip.cab")[..], include_bytes!("../test/lzx.cab")] {
            for _ in 0..400 {
                let from = cab.len() - 15_000 + next(6000);
                let mut data = cab[from..from + 40 + next(9000)].to_vec();
                if cab[42] == 1 {
                    data.splice(..0, *b"CK");
                }
                let mut unpacker = Unpacker::new(u16::from(cab[42]) | u16::from(cab[43]) << 8).unwrap();
                for _ in 0..3 {
                    unpacker.block(&data, 1 + next(FRAME));
                }
            }
            // Und ganze Archive mit ein paar falschen Bytes
            for _ in 0..150 {
                let start = usize::from(cab[36]) | usize::from(cab[37]) << 8;
                let length = usize::from(cab[start + 4]) | usize::from(cab[start + 5]) << 8;
                let mut data = cab[start + 8..start + 8 + length].to_vec();
                for _ in 0..1 + next(4) {
                    let at = next(length);
                    data[at] = next(256) as u8;
                }
                Unpacker::new(u16::from(cab[42]) | u16::from(cab[43]) << 8).unwrap().block(&data, FRAME);
            }
        }
    }
    /// Ein fremdes Archiv aus `CAB`, entpackt nach `ZIEL`, für den Vergleich mit anderen Programmen
    #[test]
    #[ignore]
    fn unpacks_outside() {
        if let (Ok(from), Ok(to)) = (std::env::var("CAB"), std::env::var("ZIEL")) {
            std::fs::write(to, all(&std::fs::read(from).unwrap()).unwrap()).unwrap();
        }
    }
}
