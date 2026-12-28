// SPDX-License-Identifier: GPL-2.0-or-later
//! Wann ein Foto aufgenommen wurde, aus den Angaben der Kamera (EXIF). Die Datei kann von überall her kommen, also gilt keine Länge und
//! keine Stelle darin ungeprüft.

/// Weiter vorn als so viele Bytes steht es immer.
pub const MOST: usize = 128 * 1024;

/// Ein TIFF-Verzeichnis, wie es auch in jedem JPEG mit Angaben steckt
struct Tiff<'a> {
    data: &'a [u8],
    big: bool,
}
impl Tiff<'_> {
    fn word(&self, at: usize) -> Option<usize> {
        let two: [u8; 2] = self.data.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.big { u16::from_be_bytes(two) } else { u16::from_le_bytes(two) }.into())
    }
    fn long(&self, at: usize) -> Option<usize> {
        let four: [u8; 4] = self.data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.big { u32::from_be_bytes(four) } else { u32::from_le_bytes(four) } as usize)
    }
    /// Stelle des Eintrags mit dieser Nummer
    fn find(&self, folder: usize, tag: usize) -> Option<usize> {
        (0..self.word(folder)?).map_while(|i| folder.checked_add(2 + 12 * i)).find(|&at| self.word(at) == Some(tag))
    }
    /// `2026:12:24 18:05:09` als Jahr, Monat, Tag, Stunde, Minute, Sekunde
    fn time(&self, folder: usize, tag: usize) -> Option<[u16; 6]> {
        let entry = self.find(folder, tag)?;
        if self.word(entry + 2)? != 2 || self.long(entry + 4)? < 19 {
            return None;
        }
        let at = self.long(entry + 8)?;
        let text = self.data.get(at..at.checked_add(19)?)?;
        let mut all = [0; 6];
        for (value, (start, end)) in all.iter_mut().zip([(0, 4), (5, 7), (8, 10), (11, 13), (14, 16), (17, 19)]) {
            *value = text[start..end].iter().try_fold(0u16, |sum, c| c.is_ascii_digit().then(|| sum * 10 + u16::from(c - b'0')))?;
        }
        let [year, month, day, hour, minute, second] = all;
        (year >= 1800 && (1..=12).contains(&month) && (1..=31).contains(&day) && hour < 24 && minute < 60 && second < 60).then_some(all)
    }
}
/// Ortszeit der Aufnahme. `data` ist der Anfang der Datei.
pub fn taken(data: &[u8]) -> Option<[u16; 6]> {
    let tiff = if data.starts_with(&[0xff, 0xd8]) {
        let mut at = 2usize;
        loop {
            let [0xff, kind, high, low] = *data.get(at..at.checked_add(4)?)? else { return None };
            let inner = data.get(at + 4..)?;
            // Ab hier kommt das Bild selbst.
            if matches!(kind, 0xda | 0xd9) {
                return None;
            }
            if let (0xe1, Some(tiff)) = (kind, inner.strip_prefix(b"Exif\0\0")) {
                break tiff;
            }
            at += 2 + usize::from(u16::from_be_bytes([high, low])).max(2);
        }
    } else {
        data
    };
    let tiff = Tiff { data: tiff, big: tiff.starts_with(b"MM") };
    if !tiff.big && !tiff.data.starts_with(b"II") || tiff.word(2)? != 42 {
        return None;
    }
    let first = tiff.long(4)?;
    // Aufgenommen, sonst eingescannt, sonst zuletzt bearbeitet
    let more = tiff.find(first, 0x8769).and_then(|at| tiff.long(at + 8));
    more.and_then(|more| tiff.time(more, 0x9003).or_else(|| tiff.time(more, 0x9004))).or_else(|| tiff.time(first, 0x132))
}
