// SPDX-License-Identifier: GPL-2.0-or-later
//! Aussehen von Zeichen (CHARFORMAT) und Absätzen (PARAFORMAT). Maße in Twips, 1440 sind ein Zoll.
use alloc::{sync::Arc, vec::Vec};
use base::text::{from_utf16, from_utf8, utf16, utf8};

pub const BOLD: u32 = 1;
pub const ITALIC: u32 = 2;
pub const UNDERLINE: u32 = 4;
pub const STRIKE: u32 = 8;
pub const PROTECTED: u32 = 0x10;
pub const LINK: u32 = 0x20;
pub const HIDDEN: u32 = 0x100;
pub const SUBSCRIPT: u32 = 0x1_0000;
pub const SUPERSCRIPT: u32 = 0x2_0000;
pub const AUTO_BACK: u32 = 0x400_0000;
pub const AUTO_COLOR: u32 = 0x4000_0000;
pub const SMALL_CAPS: u32 = 0x40;
pub const ALL_CAPS: u32 = 0x80;
pub const OUTLINE: u32 = 0x200;
pub const SHADOW: u32 = 0x400;
pub const EMBOSS: u32 = 0x800;
pub const ENGRAVE: u32 = 0x1000;
/// Diese Wirkungen gibt es, andere fallen weg. Die in der zweiten Zeile merkt sich das Feld nur, so wie Windows.
const EFFECTS: u32 = SMALL_CAPS | ALL_CAPS | OUTLINE | SHADOW | EMBOSS | ENGRAVE |
    BOLD | ITALIC | UNDERLINE | STRIKE | PROTECTED | LINK | HIDDEN | SUBSCRIPT | SUPERSCRIPT | AUTO_BACK | AUTO_COLOR;
pub const UNDERLINE_TYPE: u32 = 0x80_0000;
pub const WEIGHT: u32 = 0x40_0000;
pub const CHARSET: u32 = 0x800_0000;
pub const ANIMATION: u32 = 0x4_0000;
pub const KERNING: u32 = 0x10_0000;
pub const SPACING: u32 = 0x20_0000;
pub const LANGUAGE: u32 = 0x200_0000;
pub const OFFSET: u32 = 0x1000_0000;
pub const FACE: u32 = 0x2000_0000;
pub const SIZE: u32 = 0x8000_0000;
/// Größte Schrift, 1638 Punkt
pub const LARGEST: i32 = 32760;
/// Weiter reicht kein Abstand.
pub const FAR: i32 = 100_000;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Look {
    pub effects: u32,
    pub height: i32,
    pub offset: i32,
    pub color: u32,
    pub back: u32,
    pub weight: u16,
    pub charset: u8,
    pub pitch: u8,
    pub name: [u16; 32],
    /// Nummer des Bilds, für das dieses Zeichen steht, 0 = keins
    pub picture: u32,
    /// Art der Unterstreichung, 0 = eine gewöhnliche Linie
    pub line: u8,
    pub animation: u8,
    /// Sprache, 0 = die des Benutzers
    pub language: u16,
    pub kerning: u16,
    pub spacing: i16,
}
/// CHARFORMAT2W. Die älteren Fassungen sind kürzer oder haben einen Namen aus einzelnen Bytes.
pub struct CharFormat {
    pub mask: u32,
    pub look: Look,
}
impl Look {
    pub fn face(&self) -> &[u16] {
        self.name.split(|&unit| unit == 0).next().unwrap_or(&[])
    }
    pub fn apply(&self, format: &CharFormat) -> Look {
        let (mut look, mask, new) = (self.clone(), format.mask, &format.look);
        let bits = mask & EFFECTS;
        look.effects = look.effects & !bits | new.effects & bits;
        if mask & BOLD != 0 && mask & WEIGHT == 0 {
            look.weight = if new.effects & BOLD != 0 { 700 } else { 400 };
        }
        if mask & WEIGHT != 0 {
            look.weight = new.weight;
            look.effects = look.effects & !BOLD | if new.weight >= 600 { BOLD } else { 0 };
        }
        if mask & UNDERLINE_TYPE != 0 {
            look.line = new.line;
            if mask & UNDERLINE == 0 {
                look.effects = look.effects & !UNDERLINE | if new.line != 0 { UNDERLINE } else { 0 };
            }
        } else if mask & UNDERLINE != 0 {
            look.line = 0;
        }
        if mask & ANIMATION != 0 { look.animation = new.animation }
        if mask & LANGUAGE != 0 { look.language = new.language }
        if mask & KERNING != 0 { look.kerning = new.kerning }
        if mask & SPACING != 0 { look.spacing = new.spacing }
        if mask & SIZE != 0 {
            look.height = new.height.clamp(20, LARGEST);
        }
        if mask & OFFSET != 0 {
            look.offset = new.offset.clamp(-LARGEST, LARGEST);
        }
        if mask & AUTO_COLOR != 0 {
            look.color = if new.effects & AUTO_COLOR != 0 { 0 } else { new.color & 0xff_ffff };
        }
        if mask & AUTO_BACK != 0 {
            look.back = if new.effects & AUTO_BACK != 0 { 0 } else { new.back & 0xff_ffff };
        }
        if mask & CHARSET != 0 {
            look.charset = new.charset;
        }
        if mask & FACE != 0 {
            (look.name, look.pitch) = (new.name, new.pitch);
        }
        look
    }
    /// Art der Unterstreichung, wie Programme sie sehen: 0 = keine, 1 = eine Linie
    pub fn underline(&self) -> u8 {
        if self.effects & UNDERLINE != 0 { self.line.max(1) } else { 0 }
    }
    /// Worin sich beide unterscheiden, als CFM_-Bits
    pub fn difference(&self, other: &Look) -> u32 {
        let mut mask = (self.effects ^ other.effects) & EFFECTS;
        let mut check = |bits, same: bool| if !same { mask |= bits };
        check(AUTO_COLOR, self.color == other.color);
        check(AUTO_BACK, self.back == other.back);
        check(WEIGHT, self.weight == other.weight);
        check(SIZE, self.height == other.height);
        check(OFFSET, self.offset == other.offset);
        check(CHARSET, self.charset == other.charset);
        check(FACE, self.name == other.name && self.pitch == other.pitch);
        check(UNDERLINE_TYPE, self.underline() == other.underline());
        check(ANIMATION, self.animation == other.animation);
        check(LANGUAGE, self.language == other.language);
        check(KERNING, self.kerning == other.kerning);
        check(SPACING, self.spacing == other.spacing);
        mask
    }
}

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetUserDefaultLCID() -> u32;
}
/// Eigene Sprache oder die des Benutzers
pub fn language(own: u16) -> u16 {
    if own != 0 { own } else { unsafe { GetUserDefaultLCID() as u16 } }
}

/// Länge des Namens in Bytes und ob die neueren Felder dabei sind
fn shape(size: u32) -> Option<(usize, bool, bool)> {
    match size {
        60 => Some((32, false, false)),
        84 => Some((32, false, true)),
        92 => Some((64, true, false)),
        116 => Some((64, true, true)),
        _ => None,
    }
}
fn number(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}
fn half(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}
pub unsafe fn read_char(place: *const u8) -> Option<CharFormat> {
    let size = place.cast::<u32>().read_unaligned();
    let (length, wide, long) = shape(size)?;
    let bytes = core::slice::from_raw_parts(place, size as usize);
    let raw = &bytes[26..26 + length];
    let mut name = [0; 32];
    if wide {
        name.iter_mut().zip(raw.chunks(2)).for_each(|(to, unit)| *to = half(unit, 0));
    } else {
        let text = raw.split(|&byte| byte == 0).next().unwrap_or(&[]);
        name.iter_mut().zip(utf16(from_utf8(text))).for_each(|(to, unit)| *to = unit);
    }
    name[31] = 0;
    let after = 26 + length;
    let known = if long { u32::MAX } else { 0xf800_003f };
    // Danach ausgerichtet: Hintergrund, Sprache, Vermerk, Vorlage, Unterschneidung, Art der Unterstreichung
    let back = (after + 4).next_multiple_of(4);
    Some(CharFormat {
        mask: number(bytes, 4) & known,
        look: Look { effects: number(bytes, 8), height: number(bytes, 12) as i32, offset: number(bytes, 16) as i32, color: number(bytes, 20),
            charset: bytes[24], pitch: bytes[25], name, weight: if long { half(bytes, after) } else { 400 },
            back: if long { number(bytes, back) } else { 0 }, picture: 0, line: if long { bytes[back + 16] } else { 0 },
            animation: if long { bytes[back + 17] } else { 0 }, language: if long { half(bytes, back + 4) } else { 0 },
            kerning: if long { half(bytes, back + 14) } else { 0 }, spacing: if long { half(bytes, after + 2) as i16 } else { 0 } },
    })
}
/// `differs`: was in der Auswahl nicht überall gleich ist. Liefert, was gilt.
/// Alles andere gilt als einheitlich, so meldet es auch Windows. Einen Vermerk (0x0100_0000) kennt erst `RICHEDIT50W`.
pub unsafe fn write_char(place: *mut u8, look: &Look, differs: u32, modern: bool) -> u32 {
    let size = place.cast::<u32>().read_unaligned();
    let Some((length, wide, long)) = shape(size) else { return 0 };
    let mask = !differs & if !long { 0xf800_003f } else if modern { u32::MAX } else { 0xfeff_ffff };
    let mut bytes = [0u8; 116];
    let mut put = |at: usize, value: u32| bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    for (at, value) in [(0, size), (4, mask), (8, if long { look.effects } else { look.effects & 0x4000_003f }), (12, look.height as u32), (16, look.offset as u32), (20, look.color)] {
        put(at, value);
    }
    let after = 26 + length;
    let back = (after + 4).next_multiple_of(4);
    if long {
        put(back, look.back);
        put(back + 4, language(look.language).into());
    }
    (bytes[24], bytes[25]) = (look.charset, look.pitch);
    if wide {
        bytes[26..after].chunks_mut(2).zip(look.name).for_each(|(to, unit)| to.copy_from_slice(&unit.to_le_bytes()));
    } else {
        bytes[26..after - 1].iter_mut().zip(utf8(from_utf16(look.face()))).for_each(|(to, byte)| *to = byte);
    }
    if long {
        bytes[after..after + 2].copy_from_slice(&look.weight.to_le_bytes());
        bytes[after + 2..after + 4].copy_from_slice(&look.spacing.to_le_bytes());
        bytes[back + 14..back + 16].copy_from_slice(&look.kerning.to_le_bytes());
        (bytes[back + 16], bytes[back + 17]) = (look.underline(), look.animation);
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), place, size as usize);
    mask
}

/// Linie am Rand einer Zelle, Breite 0 = keine
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Border {
    pub width: i32,
    /// `None` heißt automatisch.
    pub color: Option<u32>,
}
#[derive(Clone, PartialEq, Default)]
pub struct Cell {
    /// Rechter Rand, ab derselben Stelle gezählt wie `Row::left`
    pub right: i32,
    /// 0 = oben, 1 = Mitte, 2 = unten
    pub vertical: u8,
    pub back: Option<u32>,
    /// Links, oben, rechts, unten
    pub borders: [Border; 4],
    /// Gehört zur Zelle links davon oder darüber.
    pub merged: bool,
    pub above: bool,
}
/// Zeile einer Tabelle. Sie gehört zu dem leeren Absatz, mit dem die Zeile endet.
#[derive(Clone, PartialEq, Default)]
pub struct Row {
    pub left: i32,
    /// Abstand zwischen Rand und Text einer Zelle
    pub gap: i32,
    /// Mindestens so hoch, negativ: genau so hoch
    pub height: i32,
    /// Lage zwischen den Rändern, 2 = rechts, 3 = Mitte
    pub align: u16,
    pub cells: Vec<Cell>,
}
/// Mehr Zellen hat keine Zeile.
pub const MOST_CELLS: usize = 63;
/// So tief dürfen Tabellen ineinander stehen.
pub const DEEPEST_TABLE: u8 = 9;

#[derive(Clone, PartialEq, Default)]
pub struct Para {
    /// In so vielen Tabellen steht der Absatz.
    pub depth: u8,
    /// Damit beginnt eine Zeile. Nur die neue Klasse hat solche Absätze.
    pub opens: bool,
    /// Nur am Ende einer Zeile
    pub table: Option<Arc<Row>>,
    /// 1 = Punkt, 2 = Zahl, 3 und 4 = Buchstabe, 5 und 6 = römisch
    pub number: u16,
    /// 1 = links, 2 = rechts, 3 = Mitte. 0 zählt als links.
    pub align: u16,
    /// Einzug der ersten Zeile, dazu die weiteren
    pub start: i32,
    pub offset: i32,
    pub right: i32,
    pub tabs: Vec<i32>,
    pub before: i32,
    pub after: i32,
    pub line: i32,
    pub rule: u8,
    pub first: u16,
    pub style: u16,
    pub tab: u16,
    /// PFE_: 1 = von rechts, 2 = zusammenhalten, 4 = beim nächsten halten, 8 = neue Seite davor, 0x10 = ohne Zeilennummer,
    /// 0x20 = einzelne Zeilen erlaubt, 0x40 = nicht trennen. 0x800 = keine einzelnen Zeilen, wie es das Textmodell setzt
    pub flags: u16,
    /// Lage der Zahl einer Aufzählung und ihre Stufe
    pub list: u8,
    pub level: u8,
}
pub const P_START: u32 = 1;
pub const P_RIGHT: u32 = 2;
pub const P_OFFSET: u32 = 4;
pub const P_ALIGN: u32 = 8;
pub const P_TABS: u32 = 0x10;
pub const P_NUMBER: u32 = 0x20;
pub const P_BEFORE: u32 = 0x40;
pub const P_AFTER: u32 = 0x80;
pub const P_LINE: u32 = 0x100;
/// Die acht Schalter aus `flags`, im Format eine Hälfte höher
pub const P_FLAGS: u32 = 0xff_0000;
/// `ITextPara::WidowControl`, nur das Textmodell kennt es.
const P_WIDOW: u32 = 0x800_0000;
/// Diese beiden kennt nur das Textmodell, im Format heißen die Bits anders.
pub const P_LIST: u32 = 0x100_0000;
pub const P_LEVEL: u32 = 0x200_0000;
pub const P_NUMBER_STYLE: u32 = 0x2000;
pub const P_NUMBER_TAB: u32 = 0x4000;
pub const P_NUMBER_START: u32 = 0x8000;
/// Der Einzug kommt zum alten dazu.
const P_START_MORE: u32 = 0x8000_0000;
const P_SHORT: u32 = 0x8000_003f;
const P_ALL: u32 = 0xd0ff_fdff;

pub struct ParaFormat {
    pub mask: u32,
    pub para: Para,
}
fn far(value: u32) -> i32 {
    (value as i32).clamp(-FAR, FAR)
}
/// Ein Tabulator: unten die Stelle, ab Bit 24 die Ausrichtung (1 = Mitte, 2 = rechts, 3 = Komma), ab Bit 28 das Füllzeichen
fn stop(value: u32) -> i32 {
    ((value & 0xff_ffff).min(FAR as u32) | value & 0xff00_0000) as i32
}
pub unsafe fn read_para(place: *const u8) -> Option<ParaFormat> {
    let size = place.cast::<u32>().read_unaligned() as usize;
    if size != 156 && size != 188 {
        return None;
    }
    let mut bytes = [0u8; 188];
    core::ptr::copy_nonoverlapping(place, bytes.as_mut_ptr(), size);
    let count = usize::from(half(&bytes, 26)).min(32);
    Some(ParaFormat {
        mask: number(&bytes, 4) & if size == 156 { P_SHORT } else { !(P_LIST | P_LEVEL | P_WIDOW) },
        para: Para {
            depth: 0, opens: false, table: None, number: half(&bytes, 8), start: far(number(&bytes, 12)), right: far(number(&bytes, 16)), offset: far(number(&bytes, 20)),
            align: half(&bytes, 24), tabs: (0..count).map(|i| stop(number(&bytes, 28 + 4 * i))).collect(),
            before: far(number(&bytes, 156)).max(0), after: far(number(&bytes, 160)).max(0), line: far(number(&bytes, 164)),
            rule: bytes[170], first: half(&bytes, 176), style: half(&bytes, 178), tab: half(&bytes, 180), flags: half(&bytes, 10), list: 0, level: 0,
        },
    })
}
impl ParaFormat {
    pub fn align(align: u16) -> Self {
        ParaFormat { mask: P_ALIGN, para: Para { align, ..Para::default() } }
    }
    /// Abstand der Zeilen in Zwanzigsteln einer Zeile
    pub fn lines(line: i32) -> Self {
        ParaFormat { mask: P_LINE, para: Para { line, rule: 5, ..Para::default() } }
    }
}
impl Para {
    pub fn apply(&self, format: &ParaFormat) -> Para {
        let (mut para, mask, new) = (self.clone(), format.mask, &format.para);
        let set = |bit| mask & bit != 0;
        if set(P_START_MORE) {
            para.start = (para.start + new.start).clamp(0, FAR);
        } else if set(P_START) {
            para.start = new.start.max(0);
        }
        if set(P_RIGHT) { para.right = new.right.max(0) }
        if set(P_OFFSET) { para.offset = new.offset }
        if set(P_ALIGN) { para.align = new.align }
        if set(P_TABS) { para.tabs = new.tabs.clone() }
        if set(P_NUMBER) { para.number = new.number }
        if set(P_BEFORE) { para.before = new.before }
        if set(P_AFTER) { para.after = new.after }
        if set(P_LINE) { (para.line, para.rule) = (new.line, new.rule) }
        if set(P_NUMBER_STYLE) { para.style = new.style }
        if set(P_NUMBER_TAB) { para.tab = new.tab }
        if set(P_NUMBER_START) { para.first = new.first }
        let bits = ((mask & (P_FLAGS | P_WIDOW)) >> 16) as u16;
        para.flags = para.flags & !bits | new.flags & bits;
        if set(P_LIST) { para.list = new.list }
        if set(P_LEVEL) { para.level = new.level }
        para
    }
    pub fn difference(&self, other: &Para) -> u32 {
        [(P_START, self.start == other.start), (P_RIGHT, self.right == other.right), (P_OFFSET, self.offset == other.offset),
            (P_ALIGN, self.align == other.align), (P_TABS, self.tabs == other.tabs), (P_NUMBER, self.number == other.number),
            (P_BEFORE, self.before == other.before), (P_AFTER, self.after == other.after),
            (P_LINE, (self.line, self.rule) == (other.line, other.rule)), (P_NUMBER_STYLE, self.style == other.style),
            (P_NUMBER_TAB, self.tab == other.tab), (P_NUMBER_START, self.first == other.first), (u32::from(self.flags ^ other.flags) << 16 & (P_FLAGS | P_WIDOW), false),
            (P_LIST, self.list == other.list), (P_LEVEL, self.level == other.level)]
            .into_iter().filter(|(_, same)| !same).fold(0, |mask, (bit, _)| mask | bit)
    }
}
pub unsafe fn write_para(place: *mut u8, para: &Para, differs: u32) -> u32 {
    let size = place.cast::<u32>().read_unaligned() as usize;
    if size != 156 && size != 188 {
        return 0;
    }
    let differs = differs & !(P_LIST | P_LEVEL | P_WIDOW);
    let mask = !differs & if size == 156 { 0x8001_003f } else { P_ALL };
    let mut bytes = [0u8; 188];
    let mut put = |at: usize, value: u32| bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    let pair = |low: u16, high: u16| u32::from(low) | u32::from(high) << 16;
    for (at, value) in [(0, size as u32), (4, mask), (8, pair(para.number, para.flags)), (12, para.start as u32), (16, para.right as u32),
        (20, para.offset as u32), (24, pair(para.align.max(1), para.tabs.len().min(32) as u16)), (156, para.before as u32),
        (160, para.after as u32), (164, para.line as u32), (168, 0x0100_ffff | u32::from(para.rule) << 16), (176, pair(para.first, para.style)),
        (180, para.tab.into())] {
        put(at, value);
    }
    para.tabs.iter().take(32).enumerate().for_each(|(i, &tab)| put(28 + 4 * i, tab as u32));
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), place, size);
    mask
}
impl CharFormat {
    /// Schaltet eine Wirkung um.
    pub fn effect(look: &Look, bit: u32) -> Self {
        CharFormat { mask: bit, look: Look { effects: look.effects ^ bit, ..look.clone() } }
    }
    pub fn size(look: &Look, height: i32) -> Self {
        CharFormat { mask: SIZE, look: Look { height, ..look.clone() } }
    }
}
impl Row {
    /// Bringt die Beschreibung auf so viele Zellen. Neue sind einen Zoll breit.
    pub fn fit(&mut self, count: usize) {
        self.cells.truncate(count);
        while self.cells.len() < count {
            let right = self.cells.last().map_or(self.left, |cell| cell.right).saturating_add(1440);
            self.cells.push(Cell { right, ..Cell::default() });
        }
    }
}
/// Kopf von TABLEROWPARMS. Die ältere Fassung endet vor der Stelle.
unsafe fn table_head(row: *const u8, cells: *const u8) -> Option<[u8; 28]> {
    if row.is_null() || cells.is_null() {
        return None;
    }
    let length = usize::from(row.read());
    let mut head = [0u8; 28];
    head[20..24].fill(0xff);
    if length != 28 && length != 20 {
        return None;
    }
    core::ptr::copy_nonoverlapping(row, head.as_mut_ptr(), length);
    (head[1] == 40).then_some(head)
}
/// Eine Zeile, wie sie ein Programm beschreibt
pub struct Table {
    pub row: Row,
    pub count: usize,
    /// -1 = da, wo die Auswahl ist
    pub place: i32,
    /// Diese Zelle kommt dazu oder fällt weg.
    pub cell: usize,
}
/// TABLEROWPARMS und TABLECELLPARMS
pub unsafe fn read_table(row: *const u8, cells: *const u8) -> Option<Table> {
    let head = table_head(row, cells)?;
    let count = usize::from(head[2]);
    if !(1..=MOST_CELLS).contains(&count) {
        return None;
    }
    let left = far(number(&head, 8));
    let mut right = left;
    let cells = (0..count).map(|i| {
        let cell = core::slice::from_raw_parts(cells.add(40 * i), 40);
        right = (right + far(number(cell, 0)).max(20)).min(FAR);
        let flags = half(cell, 4);
        let border = |i: usize| Border { width: i32::from(half(cell, 8 + 2 * i) as i16).clamp(0, 600), color: Some(number(cell, 16 + 4 * i) & 0xff_ffff) };
        let back = number(cell, 32);
        Cell { right, vertical: (flags & 3).min(2) as u8, above: flags & 4 != 0, merged: flags & 8 != 0,
            back: (back & 0xff_ffff != 0xff_ffff && back >> 24 == 0).then_some(back), borders: [border(0), border(1), border(2), border(3)] }
    }).collect();
    let align = match number(&head, 16) & 7 { 2 => 2, 3 => 3, _ => 0 };
    Some(Table { row: Row { left, gap: far(number(&head, 4)).clamp(0, 1440), height: far(number(&head, 12)), align, cells }, count: head[3].into(),
        place: number(&head, 20) as i32, cell: head[25].into() })
}
/// Stelle, nach der EM_GETTABLEPARMS fragt
pub unsafe fn asked_table(row: *const u8, cells: *const u8) -> Option<i32> {
    table_head(row, cells).map(|head| number(&head, 20) as i32)
}
/// Schreibt eine Zeile zurück, höchstens so viele Zellen, wie das Programm wollte. Die Zahl der Zeilen bleibt, wie sie war.
pub unsafe fn write_table(target: *mut u8, cells: *mut u8, row: &Row, level: u8) {
    let mut head = [0u8; 28];
    let length = usize::from(target.read());
    core::ptr::copy_nonoverlapping(target, head.as_mut_ptr(), length);
    let room = usize::from(head[2]);
    (head[2], head[24]) = (row.cells.len().min(MOST_CELLS) as u8, level);
    for (at, value) in [(4, row.gap as u32), (8, row.left as u32), (12, row.height as u32), (16, u32::from(row.align.max(1)))] {
        head[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    core::ptr::copy_nonoverlapping(head.as_ptr(), target, length);
    let mut left = row.left;
    for (i, cell) in row.cells.iter().enumerate().take(room) {
        let mut bytes = [0u8; 40];
        bytes[..4].copy_from_slice(&(cell.right - left).to_le_bytes());
        bytes[4] = cell.vertical | u8::from(cell.above) << 2 | u8::from(cell.merged) << 3;
        for (side, border) in cell.borders.iter().enumerate() {
            bytes[8 + 2 * side..10 + 2 * side].copy_from_slice(&(border.width as u16).to_le_bytes());
            bytes[16 + 4 * side..20 + 4 * side].copy_from_slice(&border.color.unwrap_or(0).to_le_bytes());
        }
        bytes[32..36].copy_from_slice(&cell.back.unwrap_or(0xff_ffff).to_le_bytes());
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), cells.add(40 * i), 40);
        left = cell.right;
    }
}
