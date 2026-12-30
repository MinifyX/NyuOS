// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Drucker, der immer da ist: Er schreibt die Seiten als PDF. Was `gdi32`, `winspool` und `comdlg32` von ihm wissen müssen.

pub const NAME: &str = "Als PDF sichern";
pub const DRIVER: &str = "winspool";
pub const PORT: &str = "PDF:";
/// Punkte je Zoll
pub const DOTS: i32 = 600;

pub struct Paper {
    /// `DMPAPER_…`
    pub number: i16,
    pub name: &'static str,
    /// In 1/10 mm, hochkant
    pub size: (i16, i16),
}
const fn paper(number: i16, name: &'static str, width: i16, height: i16) -> Paper {
    Paper { number, name, size: (width, height) }
}
pub const PAPERS: [Paper; 8] = [paper(9, "A4", 2100, 2970), paper(8, "A3", 2970, 4200), paper(11, "A5", 1480, 2100), paper(70, "A6", 1050, 1480),
    paper(13, "B5", 1820, 2570), paper(1, "Letter", 2159, 2794), paper(5, "Legal", 2159, 3556), paper(3, "Tabloid", 2794, 4318)];

/// Was ein Programm in DEVMODE einstellt und wir davon brauchen
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mode {
    /// Quer statt hoch
    pub wide: bool,
    /// 0 oder 256: eigene Größe
    pub paper: i16,
    /// In 1/10 mm, hochkant
    pub size: (i16, i16),
}
impl Mode {
    /// Welche Angaben gelten, `dmFields`
    pub const FIELDS: u32 = 1 | 2 | 4 | 8 | 0x100 | 0x400 | 0x800 | 0x2000 | 0x1_0000;
    pub const DEFAULT: Mode = Mode { wide: false, paper: 9, size: PAPERS[0].size };
    /// Größe eines DEVMODE. In der Fassung für ANSI sind beide Namen halb so lang.
    pub const fn length(narrow: bool) -> usize {
        if narrow { 156 } else { 220 }
    }
    pub fn choose(&mut self, number: i16) {
        if let Some(paper) = PAPERS.iter().find(|paper| paper.number == number) {
            (self.paper, self.size) = (number, paper.size);
        }
    }
    /// Übernimmt, was in einem DEVMODE angekreuzt ist, der Rest bleibt.
    ///
    /// # Safety
    /// `at` ist 0 oder zeigt auf so viele Bytes, wie darin steht.
    pub unsafe fn merge(&mut self, at: *const u8, narrow: bool) {
        if at.is_null() {
            return;
        }
        let head = if narrow { 32 } else { 64 };
        let size = usize::from(at.add(head + 4).cast::<u16>().read_unaligned());
        let fields = at.add(head + 8).cast::<u32>().read_unaligned();
        let value = |bit: u32, place: usize| (fields & bit != 0 && head + place + 2 <= size).then(|| at.add(head + place).cast::<i16>().read_unaligned());
        if let Some(way) = value(1, 12) {
            self.wide = way == 2;
        }
        if let Some(number) = value(2, 14) {
            self.choose(number);
        }
        if let (Some(height), Some(width)) = (value(4, 16).filter(|&v| v > 0), value(8, 18).filter(|&v| v > 0)) {
            // Nur wer keine der bekannten Größen nennt, meint eine eigene.
            if value(2, 14).is_none_or(|number| PAPERS.iter().all(|paper| paper.number != number)) {
                (self.paper, self.size) = (256, (width, height));
            }
        }
    }
    /// # Safety
    /// `at` hat Platz für `length(narrow)` Bytes.
    pub unsafe fn write(&self, at: *mut u8, narrow: bool) {
        let head = if narrow { 32 } else { 64 };
        at.write_bytes(0, Self::length(narrow));
        let name = |place: usize, text: &str| for (i, c) in text.bytes().take(31).enumerate() {
            if narrow { at.add(place + i).write(c) } else { at.add(place + 2 * i).cast::<u16>().write_unaligned(c.into()) }
        };
        name(0, NAME);
        name(head + 38, PAPERS.iter().find(|paper| paper.number == self.paper).map_or("", |paper| paper.name));
        let put = |place: usize, value: i16| at.add(head + place).cast::<i16>().write_unaligned(value);
        [(0, 0x401), (2, 1), (4, Self::length(narrow) as i16), (12, 1 + i16::from(self.wide)), (14, self.paper), (16, self.size.1), (18, self.size.0), (20, 100), (22, 1),
            (26, DOTS as i16), (28, 2), (30, 1), (32, DOTS as i16)].iter().for_each(|&(place, value)| put(place, value));
        at.add(head + 8).cast::<u32>().write_unaligned(Self::FIELDS);
    }
    /// Breite und Höhe der Seite in 1/10 mm, so wie sie liegt
    pub fn page(&self) -> (i32, i32) {
        let (width, height) = (i32::from(self.size.0), i32::from(self.size.1));
        if self.wide { (height, width) } else { (width, height) }
    }
    /// Dasselbe in Punkten des Druckers
    pub fn dots(&self) -> (i32, i32) {
        let to = |value: i32| (value * DOTS + 127) / 254;
        let (width, height) = self.page();
        (to(width), to(height))
    }
}
/// Meint dieser Name den Drucker? Groß und klein ist egal.
pub fn is_named(name: impl Iterator<Item = u16>) -> bool {
    name.map(|unit| (unit as u8).to_ascii_lowercase() as u16 | unit & 0xff00).eq(NAME.bytes().map(|c| c.to_ascii_lowercase().into()))
}
