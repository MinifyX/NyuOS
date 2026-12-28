// SPDX-License-Identifier: GPL-2.0-or-later
//! Lesen und Schreiben von RTF, nach der veröffentlichten Beschreibung 1.9. Dateien und Zwischenablage können alles
//! enthalten: Unbekanntes fällt weg, Zahlen sind begrenzt, und verschachtelte Gruppen kosten keinen Stapel.
use crate::{format::*, picture::{Kind, Picture, PICTURE}, text::*};
use alloc::{collections::BTreeMap, format, string::String, sync::Arc, vec::Vec};
use base::text::from_utf16;

const DEEPEST: usize = 500;

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Text,
    Fonts,
    Colors,
    /// Aufzählungszeichen in der alten Schreibweise
    Bullet,
    Picture,
    Skip,
}
#[derive(Clone)]
struct State {
    look: Look,
    para: Para,
    place: Place,
    /// So viele Zeichen ersetzen ein `\u` für alte Programme.
    skip: usize,
    /// In so vielen Tabellen stehen die nächsten Absätze.
    level: u8,
    /// Beschreibung einer inneren Zeile. Danach gilt wieder die der äußeren.
    nested: bool,
}
/// Ein Bild, solange es gelesen wird
#[derive(Default)]
struct Shot {
    kind: Kind,
    data: Vec<u8>,
    /// Erste Hälfte eines Bytes
    digit: Option<u8>,
    /// Maße des Bilds selbst, gewünschte in Twips, Vergrößerung in Prozent
    own: (i32, i32),
    goal: (i32, i32),
    scale: (i32, i32),
}
struct Reader<'a> {
    document: &'a mut Document,
    now: State,
    stack: Vec<State>,
    /// Gruppen, die tiefer liegen als erlaubt
    buried: usize,
    piece: Piece,
    /// Nummer des Aussehens, solange es sich nicht ändert
    mark: Option<u32>,
    fonts: BTreeMap<i32, ([u16; 32], u8)>,
    font: (i32, Vec<u16>, u8),
    /// `None` heißt automatisch.
    colors: Vec<Option<u32>>,
    color: Option<u32>,
    default_font: i32,
    utf8: bool,
    /// Angefangenes Zeichen aus mehreren Bytes
    bytes: Vec<u8>,
    left_out: usize,
    shot: Shot,
    /// Zeile einer Tabelle, wie sie zuletzt beschrieben wurde, und die Zelle, die gerade beschrieben wird
    row: Row,
    cell: Cell,
    /// Rand, den die nächsten Wörter meinen
    side: Option<usize>,
    /// Die äußere Zeile, solange eine innere beschrieben wird
    outer: Vec<(Row, Cell, Option<usize>)>,
    /// Ausrichtung und Füllzeichen für den nächsten Tabulator, wie in `Para::tabs`
    stop: u8,
    /// Seit dem letzten Absatzende kam eine Angabe zum Absatz.
    shaped: bool,
}
/// 0x80 bis 0x9f in Windows-1252
const HIGH: [u16; 32] = [0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039, 0x152, 0x8d, 0x17d, 0x8f,
    0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178];
pub fn latin(byte: u8) -> u16 {
    if (0x80..0xa0).contains(&byte) { HIGH[usize::from(byte) - 0x80] } else { byte.into() }
}

impl Reader<'_> {
    fn unit(&mut self, unit: u16) {
        match self.now.place {
            Place::Text if self.now.look.effects & HIDDEN == 0 || ends(unit) => {
                let mark = match self.mark {
                    Some(mark) => mark,
                    None => self.document.intern(self.now.look.clone()),
                };
                self.mark = Some(mark);
                self.piece.text.push(unit);
                self.piece.marks.push(mark);
                if ends(unit) {
                    self.shaped = false;
                    self.piece.paras.push(Para { depth: self.now.level, table: None, ..self.now.para.clone() });
                }
            }
            Place::Fonts if unit == b';'.into() => self.font_done(),
            Place::Fonts if self.font.1.len() < 31 => self.font.1.push(unit),
            Place::Colors if unit == b';'.into() => {
                let color = self.color.take();
                if self.colors.len() < 4096 {
                    self.colors.push(color);
                }
            }
            _ => {}
        }
    }
    fn font_done(&mut self) {
        let mut name = [0; 32];
        name.iter_mut().zip(core::mem::take(&mut self.font.1)).for_each(|(to, unit)| *to = unit);
        if self.fonts.len() < 4096 {
            self.fonts.insert(self.font.0, (name, self.font.2));
        }
    }
    /// Ein Bild ist zu Ende gelesen.
    fn picture_done(&mut self) {
        let shot = core::mem::take(&mut self.shot);
        if shot.data.is_empty() || self.now.place != Place::Text || self.now.look.effects & HIDDEN != 0 {
            return;
        }
        // Metadateien geben ihre Größe in Hundertstelmillimetern an.
        let metafile = matches!(shot.kind, Kind::Wmf | Kind::Emf);
        let side = |own: i32, goal: i32, scale: i32| {
            let own = if metafile { i64::from(own) * 1440 / 2540 } else { i64::from(own) * 15 };
            let size = if goal > 0 { goal.into() } else { own };
            (size * i64::from(if scale > 0 { scale } else { 100 }) / 100).clamp(0, FAR.into()) as i32
        };
        let size = (side(shot.own.0, shot.goal.0, shot.scale.0), side(shot.own.1, shot.goal.1, shot.scale.1));
        let mut picture = Picture::new(shot.kind, shot.data, size, self.document.room());
        if picture.pixels.is_empty() && (size.0 == 0 || size.1 == 0) {
            return; // Nicht zu lesen, und es steht nicht einmal da, wie viel Platz es braucht.
        }
        // Ohne eigene Angabe zählt die Größe, die im Bild selbst steht.
        for (given, side, scale) in [(size.0, &mut picture.size.0, shot.scale.0), (size.1, &mut picture.size.1, shot.scale.1)] {
            if given == 0 && scale > 0 {
                *side = (i64::from(*side) * i64::from(scale) / 100).clamp(15, FAR.into()) as i32;
            }
        }
        let mark = self.document.add_picture(picture, &self.now.look);
        self.piece.text.push(PICTURE);
        self.piece.marks.push(mark);
    }
    fn picture(&mut self, word: &[u8], number: i32) {
        let shot = &mut self.shot;
        let size = number.clamp(0, 1 << 20);
        match word {
            b"pngblip" => shot.kind = Kind::Png,
            b"jpegblip" => shot.kind = Kind::Jpeg,
            b"dibitmap" => shot.kind = Kind::Dib,
            b"wmetafile" => shot.kind = Kind::Wmf,
            b"emfblip" => shot.kind = Kind::Emf,
            b"picw" => shot.own.0 = size,
            b"pich" => shot.own.1 = size,
            b"picwgoal" => shot.goal.0 = size,
            b"pichgoal" => shot.goal.1 = size,
            b"picscalex" => shot.scale.0 = size.min(10_000),
            b"picscaley" => shot.scale.1 = size.min(10_000),
            _ => {}
        }
    }
    /// Beendet einen Absatz auf einer Stufe, ohne dass sie für die nächsten gilt.
    fn ending(&mut self, unit: u16, level: u8) {
        let old = core::mem::replace(&mut self.now.level, level);
        self.unit(unit);
        self.now.level = old;
    }
    /// Ende einer Zeile. Ohne Beschreibung oder ohne Zellen ist sie ein gewöhnlicher Absatz.
    fn row_done(&mut self, level: u8) {
        let mut row = self.row.clone();
        let start = row_start(&self.piece.paras, self.piece.paras.len(), level);
        // Zellen dieser Stufe. In Absätzen und Enden stehen sie gleich geordnet, von hinten gezählt.
        let closed = self.piece.text.iter().rev().filter(|&&unit| ends(unit));
        let mut count = self.piece.paras[start..].iter().rev().zip(closed).filter(|(para, &unit)| para.depth == level && unit == CELL).count();
        // Hinter der letzten Zelle steht in kaputten Dateien manchmal noch Text.
        if row.cells.is_empty() || count == 0 || count > MOST_CELLS || self.piece.text.last() != Some(&CELL) {
            return self.ending(END, 0);
        }
        let para = core::mem::take(&mut self.now.para);
        while count < row.cells.len() {
            self.ending(CELL, level);
            count += 1;
        }
        row.fit(count);
        self.ending(END, level);
        if let Some(para) = self.piece.paras.last_mut() {
            para.table = Some(Arc::new(row));
        }
        self.now.para = para;
    }
    /// Wörter, die eine Tabelle beschreiben
    fn table(&mut self, word: &[u8], value: Option<i32>, twips: i32) -> bool {
        let number = value.unwrap_or(0);
        let border = |cell: &mut Cell, side: Option<usize>, work: &dyn Fn(&mut Border)| {
            if let Some(border) = side.and_then(|side| cell.borders.get_mut(side)) {
                work(border);
            }
        };
        match word {
            b"trowd" => (self.row, self.cell, self.side) = (Row::default(), Cell::default(), None),
            b"intbl" => self.now.level = self.now.level.max(1),
            b"itap" => self.now.level = number.clamp(0, i32::from(DEEPEST_TABLE) + 1) as u8,
            b"trgaph" => self.row.gap = twips.clamp(0, 1440),
            b"trleft" => self.row.left = twips,
            b"trrh" => self.row.height = twips,
            b"trqc" => self.row.align = 3,
            b"trqr" => self.row.align = 2,
            b"clvertalc" => self.cell.vertical = 1,
            b"clvertalb" => self.cell.vertical = 2,
            b"clmrg" => self.cell.merged = true,
            b"clvmrg" => self.cell.above = true,
            b"clcbpat" => self.cell.back = self.color(number),
            b"clbrdrl" | b"clbrdrt" | b"clbrdrr" | b"clbrdrb" => {
                let side = match word[6] { b'l' => 0, b't' => 1, b'r' => 2, _ => 3 };
                self.side = Some(side);
            }
            // Ränder ganzer Zeilen und Absätze stehen noch einmal bei den Zellen oder fallen weg.
            b"trbrdrl" | b"trbrdrt" | b"trbrdrr" | b"trbrdrb" | b"trbrdrh" | b"trbrdrv" | b"brdrl" | b"brdrt" | b"brdrr" | b"brdrb" | b"box" => self.side = None,
            b"brdrs" | b"brdrth" | b"brdrdb" | b"brdrdot" | b"brdrdash" | b"brdrhair" => border(&mut self.cell, self.side, &|border| border.width = border.width.max(15)),
            b"brdrnone" | b"brdrnil" => border(&mut self.cell, self.side, &|border| border.width = 0),
            b"brdrw" => border(&mut self.cell, self.side, &|border| border.width = twips.clamp(0, 600)),
            b"brdrcf" => {
                let ink = self.color(number);
                border(&mut self.cell, self.side, &|border| border.color = ink);
            }
            b"cellx" => {
                let mut cell = core::mem::take(&mut self.cell);
                let before = self.row.cells.last().map_or(self.row.left, |cell| cell.right);
                cell.right = twips.max(before + 20);
                self.side = None;
                if self.row.cells.len() < MOST_CELLS {
                    self.row.cells.push(cell);
                }
            }
            _ => return false,
        }
        true
    }
    fn byte(&mut self, byte: u8) {
        if self.now.place == Place::Picture {
            if let Some(digit) = (byte as char).to_digit(16) {
                match self.shot.digit.take() {
                    Some(high) => self.shot.data.push(high << 4 | digit as u8),
                    None => self.shot.digit = Some(digit as u8),
                }
            }
            return;
        }
        if self.left_out > 0 {
            self.left_out -= 1;
            return;
        }
        if !self.utf8 || byte < 0x80 {
            self.bytes.clear();
            return self.unit(latin(byte));
        }
        self.bytes.push(byte);
        match core::str::from_utf8(&self.bytes) {
            Ok(text) => {
                let c = text.chars().next().unwrap_or('\u{fffd}');
                self.bytes.clear();
                self.char(c);
            }
            Err(error) if error.error_len().is_some() || self.bytes.len() > 3 => {
                self.bytes.clear();
                self.unit(0xfffd);
            }
            Err(_) => {}
        }
    }
    fn char(&mut self, c: char) {
        let mut units = [0; 2];
        c.encode_utf16(&mut units).iter().for_each(|&unit| self.unit(unit));
    }
    fn color(&self, number: i32) -> Option<u32> {
        usize::try_from(number).ok().and_then(|number| self.colors.get(number).copied()).flatten()
    }
    fn plain(&mut self) {
        let mut look = self.document.look(self.document.normal).clone();
        look.effects = AUTO_BACK | AUTO_COLOR;
        (look.height, look.offset, look.color, look.back, look.weight) = (240, 0, 0, 0, 400);
        self.now.look = look;
        self.set_font(self.default_font);
    }
    fn set_font(&mut self, number: i32) {
        if let Some(&(name, charset)) = self.fonts.get(&number) {
            (self.now.look.name, self.now.look.charset) = (name, charset);
        }
    }
    fn word(&mut self, word: &[u8], value: Option<i32>) {
        let number = value.unwrap_or(0);
        let twips = number.clamp(-FAR, FAR);
        let on = value != Some(0);
        match (self.now.place, word) {
            (Place::Skip, _) => {}
            (_, b"fonttbl") => {
                // Ohne Schriften behält der Text das übliche Aussehen des Felds.
                self.plain();
                if let Some(outer) = self.stack.last_mut() {
                    outer.look = self.now.look.clone();
                }
                self.now.place = Place::Fonts;
            }
            (_, b"colortbl") => self.now.place = Place::Colors,
            (_, b"pict") => (self.now.place, self.shot) = (Place::Picture, Shot::default()),
            (Place::Picture, _) => self.picture(word, number),
            (_, b"stylesheet" | b"info" | b"header" | b"headerl" | b"headerr" | b"headerf" | b"footer" | b"footerl" | b"footerr"
                | b"footerf" | b"footnote" | b"fldinst" | b"objdata" | b"objclass" | b"objname" | b"pntext" | b"listtext" | b"nonshppict" | b"nonesttables"
                | b"pntxtb" | b"pntxta" | b"annotation" | b"tc" | b"xe" | b"falt" | b"filetbl" | b"fontemb") => self.now.place = Place::Skip,
            (Place::Fonts, b"f") => self.font = (number, Vec::new(), 0),
            (Place::Fonts, b"fcharset") => self.font.2 = number as u8,
            (Place::Colors, b"red" | b"green" | b"blue") => {
                let shift = match word[0] { b'r' => 0, b'g' => 8, _ => 16 };
                self.color = Some(self.color.unwrap_or(0) & !(0xff << shift) | u32::from(number.clamp(0, 255) as u8) << shift);
            }
            (Place::Bullet, _) => {
                // Gilt für den Absatz, in dem die Gruppe steht.
                let Some(outer) = self.stack.last_mut() else { return };
                match word {
                    b"pnlvlblt" => outer.para.number = 1,
                    b"pnlvlbody" | b"pndec" => outer.para.number = 2,
                    b"pnlcltr" => outer.para.number = 3,
                    b"pnucltr" => outer.para.number = 4,
                    b"pnlcrm" => outer.para.number = 5,
                    b"pnucrm" => outer.para.number = 6,
                    b"pnindent" => outer.para.tab = twips.max(0) as u16,
                    b"pnstart" => outer.para.first = number.clamp(0, 0xffff) as u16,
                    _ => {}
                }
            }
            (_, b"ansicpg") => self.utf8 = number == 65001,
            (_, b"deff") => self.default_font = number,
            (_, b"uc") => self.now.skip = number.clamp(0, 100) as usize,
            (_, b"u") => {
                self.bytes.clear();
                self.unit(number as u16);
                self.left_out = self.now.skip;
            }
            (Place::Text, b"row") => self.row_done(1),
            (Place::Text, b"nestrow") => self.row_done(self.now.level.max(2)),
            (Place::Text, b"cell") => self.ending(CELL, 1),
            (Place::Text, b"nestcell") => self.ending(CELL, self.now.level.max(2)),
            (_, b"par" | b"sect" | b"page") => self.unit(END),
            (_, b"line") => self.unit(BREAK),
            (_, b"tab") => self.unit(9),
            (_, b"emdash") => self.unit(0x2014),
            (_, b"endash") => self.unit(0x2013),
            (_, b"bullet") => self.unit(0x2022),
            (_, b"lquote") => self.unit(0x2018),
            (_, b"rquote") => self.unit(0x2019),
            (_, b"ldblquote") => self.unit(0x201c),
            (_, b"rdblquote") => self.unit(0x201d),
            (_, b"emspace" | b"enspace" | b"qmspace") => self.unit(32),
            (Place::Text, _) => self.format(word, value, twips, on),
            _ => {}
        }
    }
    fn format(&mut self, word: &[u8], value: Option<i32>, twips: i32, on: bool) {
        if self.table(word, value, twips) {
            return;
        }
        if word == b"pard" {
            self.now.level = 0;
        }
        self.shaped |= PARA_WORDS.iter().any(|other| other.as_bytes() == word);
        let para = &mut self.now.para;
        match word {
            b"pard" => return *para = Para::default(),
            b"ql" => return para.align = 1,
            b"qj" => return para.align = 4,
            b"qr" => return para.align = 2,
            b"qc" => return para.align = 3,
            b"li" => {
                // Die erste Zeile rückt mit, ihr Abstand dazu bleibt.
                return para.start = (twips - para.offset).clamp(0, FAR);
            }
            b"fi" => {
                let left = para.start + para.offset;
                para.offset = -twips;
                return para.start = (left + twips).clamp(0, FAR);
            }
            b"ri" => return para.right = twips.max(0),
            b"sb" => return para.before = twips.max(0),
            b"sa" => return para.after = twips.max(0),
            b"sl" => {
                (para.line, para.rule) = (twips.saturating_abs(), if twips < 0 { 4 } else { 3 });
                return;
            }
            b"slmult" => {
                // Vielfaches einer Zeile, 240 ist eine ganze
                if value == Some(1) && para.rule == 3 {
                    (para.line, para.rule) = (para.line / 12, 5);
                }
                return;
            }
            b"tqc" | b"tqr" | b"tqdec" => return self.stop = self.stop & 0xf0 | match word { b"tqc" => 1, b"tqr" => 2, _ => 3 },
            b"tldot" | b"tlhyph" | b"tlul" | b"tlth" | b"tleq" => {
                return self.stop = self.stop & 0xf | match word { b"tldot" => 0x10, b"tlhyph" => 0x20, b"tlul" => 0x30, b"tlth" => 0x40, _ => 0x50 };
            }
            b"tx" => {
                let stop = core::mem::take(&mut self.stop);
                if para.tabs.len() < 32 {
                    para.tabs.push(twips.max(0) | i32::from(stop) << 24);
                }
                return;
            }
            b"rtlpar" => return para.flags |= 1,
            b"ltrpar" => return para.flags &= !1,
            b"keep" => return para.flags |= 2,
            b"keepn" => return para.flags |= 4,
            b"pagebb" => return para.flags |= 8,
            b"noline" => return para.flags |= 0x10,
            b"nowidctlpar" => return para.flags |= 0x20,
            b"widctlpar" => return para.flags &= !0x20,
            b"hyphpar" => return para.flags = para.flags & !0x40 | if on { 0 } else { 0x40 },
            _ => {}
        }
        self.mark = None;
        let color = self.color(value.unwrap_or(0));
        let mut effect = |bit: u32, on: bool| self.now.look.effects = self.now.look.effects & !bit | if on { bit } else { 0 };
        match word {
            b"plain" => self.plain(),
            b"b" => {
                effect(BOLD, on);
                self.now.look.weight = if on { 700 } else { 400 };
            }
            b"i" => effect(ITALIC, on),
            word if word.starts_with(b"ul") && UNDERLINES.iter().any(|&(other, _)| other.as_bytes() == word) => {
                effect(UNDERLINE, on);
                self.now.look.line = UNDERLINES.iter().find(|(other, _)| other.as_bytes() == word).map_or(0, |found| found.1);
            }
            b"caps" => effect(ALL_CAPS, on),
            b"scaps" => effect(SMALL_CAPS, on),
            b"outl" => effect(OUTLINE, on),
            b"shad" => effect(SHADOW, on),
            b"embo" => effect(EMBOSS, on),
            b"impr" => effect(ENGRAVE, on),
            b"lang" => self.now.look.language = value.unwrap_or(0) as u16,
            b"kerning" => self.now.look.kerning = (value.unwrap_or(0).clamp(0, 3276) * 10) as u16,
            b"expndtw" => self.now.look.spacing = value.unwrap_or(0).clamp(-LARGEST, LARGEST) as i16,
            b"animtext" => self.now.look.animation = value.unwrap_or(0).clamp(0, 18) as u8,
            b"ulnone" => effect(UNDERLINE, false),
            b"strike" | b"striked" => effect(STRIKE, on),
            b"v" => effect(HIDDEN, on),
            b"protect" => effect(PROTECTED, on),
            b"super" | b"sub" => {
                effect(SUPERSCRIPT | SUBSCRIPT, false);
                effect(if word == b"super" { SUPERSCRIPT } else { SUBSCRIPT }, on);
            }
            b"nosupersub" => effect(SUPERSCRIPT | SUBSCRIPT, false),
            b"up" => self.now.look.offset = value.unwrap_or(6).clamp(0, 1000) * 10,
            b"dn" => self.now.look.offset = -value.unwrap_or(6).clamp(0, 1000) * 10,
            b"fs" => self.now.look.height = value.unwrap_or(24).clamp(2, LARGEST / 10) * 10,
            b"f" => self.set_font(value.unwrap_or(0)),
            b"cf" => {
                effect(AUTO_COLOR, color.is_none());
                self.now.look.color = color.unwrap_or(0);
            }
            b"cb" | b"chcbpat" | b"highlight" => {
                effect(AUTO_BACK, color.is_none());
                self.now.look.back = color.unwrap_or(0);
            }
            _ => {}
        }
    }
}

/// Arten der Unterstreichung wie in CHARFORMAT2
const UNDERLINES: [(&str, u8); 13] = [("ul", 0), ("ulw", 2), ("uldb", 3), ("uld", 4), ("uldash", 5), ("uldashd", 6), ("uldashdd", 7), ("ulwave", 8),
    ("ulth", 9), ("ulhair", 10), ("ululdbwave", 11), ("ulhwave", 12), ("ulldash", 13)];

/// Wörter, die einen Absatz gestalten
const PARA_WORDS: [&str; 21] = ["pard", "ql", "qr", "qc", "qj", "li", "fi", "ri", "sb", "sa", "sl", "slmult", "tx", "keep", "keepn", "pagebb", "noline", "nowidctlpar",
    "hyphpar", "rtlpar", "intbl"];

pub fn is_rtf(data: &[u8]) -> bool {
    let start = data.iter().position(|byte| !byte.is_ascii_whitespace()).unwrap_or(0);
    data[start..].starts_with(b"{\\rtf") || data[start..].starts_with(b"{\\urtf")
}
/// Liefert den Text und das Aussehen des letzten, nicht abgeschlossenen Absatzes.
pub fn read(document: &mut Document, data: &[u8]) -> Option<(Piece, Para)> {
    if !is_rtf(data) {
        return None;
    }
    let look = document.look(document.normal).clone();
    let mut reader = Reader { document, now: State { look, para: Para::default(), place: Place::Text, skip: 1, level: 0, nested: false }, stack: Vec::new(), buried: 0,
        piece: Piece::default(), mark: None, fonts: BTreeMap::new(), font: (0, Vec::new(), 0), colors: Vec::new(), color: None, default_font: 0,
        utf8: false, bytes: Vec::new(), left_out: 0, shot: Shot::default(), row: Row::default(), cell: Cell::default(), side: None, outer: Vec::new(), stop: 0, shaped: false };
    let (mut at, mut last) = (0, Para::default());
    // Nach `\*` darf man die Gruppe überspringen, wenn man das nächste Wort nicht kennt.
    let mut optional = false;
    while let Some(&byte) = data.get(at) {
        at += 1;
        match byte {
            b'{' if reader.stack.len() >= DEEPEST => reader.buried += 1,
            b'{' => {
                reader.left_out = 0;
                reader.stack.push(reader.now.clone());
            }
            b'}' if reader.buried > 0 => reader.buried -= 1,
            b'}' => {
                if reader.now.place == Place::Fonts && !reader.font.1.is_empty() {
                    reader.font_done();
                }
                reader.left_out = 0;
                if reader.now.place == Place::Text {
                    last = reader.now.para.clone();
                }
                let Some(outer) = reader.stack.pop() else { break };
                let picture = reader.now.place == Place::Picture && outer.place != Place::Picture;
                if reader.now.nested && !outer.nested {
                    (reader.row, reader.cell, reader.side) = reader.outer.pop().unwrap_or_default();
                }
                let fonts = reader.now.place == Place::Fonts && outer.place == Place::Text;
                (reader.now, reader.mark) = (outer, None);
                if fonts {
                    reader.set_font(reader.default_font);
                }
                if picture {
                    reader.picture_done();
                }
                if reader.stack.is_empty() {
                    break;
                }
            }
            _ if reader.buried > 0 => {
                // Auch hier kann ein Zeichen hinter \ stehen, das keine Gruppe ist.
                at += usize::from(byte == b'\\');
            }
            b'\\' => {
                let Some(&next) = data.get(at) else { break };
                if !next.is_ascii_alphabetic() {
                    at += 1;
                    match next {
                        b'\'' => {
                            let digit = |i: usize| data.get(i).and_then(|&byte| (byte as char).to_digit(16));
                            let (Some(high), Some(low)) = (digit(at), digit(at + 1)) else { continue };
                            at += 2;
                            reader.byte((high << 4 | low) as u8);
                        }
                        b'*' => optional = true,
                        b'\r' | b'\n' => reader.unit(END),
                        b'~' => reader.unit(0xa0),
                        b'_' => reader.unit(0x2011),
                        b'{' | b'}' | b'\\' => reader.byte(next),
                        b'\t' => reader.unit(9),
                        _ => {}
                    }
                    continue;
                }
                let start = at;
                while data.get(at).is_some_and(u8::is_ascii_alphabetic) && at - start < 32 {
                    at += 1;
                }
                let word = &data[start..at];
                let negative = data.get(at) == Some(&b'-') && data.get(at + 1).is_some_and(u8::is_ascii_digit);
                at += usize::from(negative);
                let mut value = None;
                while let Some(digit) = data.get(at).filter(|byte| byte.is_ascii_digit()) {
                    value = Some(value.unwrap_or(0i32).saturating_mul(10).saturating_add(i32::from(digit - b'0')));
                    at += 1;
                }
                let value = value.map(|value| if negative { -value } else { value });
                at += usize::from(data.get(at) == Some(&b' '));
                let optional = core::mem::take(&mut optional);
                match word {
                    b"bin" => {
                        let end = at.saturating_add(value.unwrap_or(0).max(0) as usize);
                        if reader.now.place == Place::Picture {
                            reader.shot.data.extend_from_slice(&data[at.min(data.len())..end.min(data.len())]);
                        }
                        at = end;
                    }
                    b"shppict" if optional => {}
                    b"nesttableprops" if optional && reader.now.place == Place::Text => {
                        if !core::mem::replace(&mut reader.now.nested, true) {
                            reader.outer.push((core::mem::take(&mut reader.row), core::mem::take(&mut reader.cell), reader.side.take()));
                        }
                    }
                    b"pn" if optional && reader.now.place == Place::Text => reader.now.place = Place::Bullet,
                    _ if optional => reader.now.place = Place::Skip,
                    _ => reader.word(word, value),
                }
            }
            b'\r' | b'\n' => {}
            _ => reader.byte(byte),
        }
    }
    // Ohne neue Angaben fängt der letzte Absatz bei der neuen Klasse von vorn an.
    if reader.document.modern && !reader.shaped && !reader.piece.paras.is_empty() {
        last = Para::default();
    }
    reader.piece.tidy();
    Some((reader.piece, last))
}

fn escape(target: &mut Vec<u8>, unit: u16) {
    match unit {
        0x5c | 0x7b | 0x7d => target.extend([b'\\', unit as u8]),
        9 | CELL => target.extend(b"\\tab "),
        BREAK => target.extend(b"\\line "),
        END => target.extend(b"\\par\r\n"),
        32..=126 => target.push(unit as u8),
        0xa0..=0xff => target.extend(format!("\\'{unit:02x}").bytes()),
        _ => target.extend(format!("\\u{}?", unit as i16).bytes()),
    }
}
fn paragraph(para: &Para) -> Vec<u8> {
    let mut text = String::from("\\pard");
    if para.number == 1 {
        text += &format!("{{\\pntext\\'95\\tab}}{{\\*\\pn\\pnlvlblt\\pnindent{}{{\\pntxtb\\'95}}}}", para.tab);
    } else if para.number > 1 {
        let kind = ["pndec", "pnlcltr", "pnucltr", "pnlcrm", "pnucrm"][usize::from(para.number.min(6)) - 2];
        text += &format!("{{\\*\\pn\\pnlvlbody\\{kind}\\pnindent{}\\pnstart{}}}", para.tab, para.first);
    }
    let mut add = |word: &str, value: i32| if value != 0 { text += &format!("\\{word}{value}") };
    add("fi", -para.offset);
    add("li", para.start + para.offset);
    add("ri", para.right);
    add("sb", para.before);
    add("sa", para.after);
    match para.rule {
        1 => add("sl", 360),
        2 => add("sl", 480),
        3 => add("sl", para.line),
        4 => add("sl", -para.line),
        5 => add("sl", para.line.clamp(-FAR, FAR) * 12),
        _ => {}
    }
    if matches!(para.rule, 1 | 2 | 5) {
        add("slmult", 1);
    }
    for &tab in &para.tabs {
        text += match tab >> 24 & 15 { 1 => "\\tqc", 2 => "\\tqr", 3 => "\\tqdec", _ => "" };
        text += match tab >> 28 & 15 { 1 => "\\tldot", 2 => "\\tlhyph", 3 => "\\tlul", 4 => "\\tlth", 5 => "\\tleq", _ => "" };
        text += &format!("\\tx{}", tab & 0xff_ffff);
    }
    text += match para.align { 2 => "\\qr", 3 => "\\qc", 4.. => "\\qj", _ => "" };
    for (bit, word) in [(1, "\\rtlpar"), (2, "\\keep"), (4, "\\keepn"), (8, "\\pagebb"), (0x10, "\\noline"), (0x20, "\\nowidctlpar"), (0x40, "\\hyphpar0")] {
        text += if para.flags & bit != 0 { word } else { "" };
    }
    if para.depth > 0 {
        text += "\\intbl";
        text += &if para.depth > 1 { format!("\\itap{}", para.depth) } else { String::new() };
    }
    // Hinter einer Klammer wäre ein Leerzeichen schon Text, ein Zeilenwechsel ist es nie.
    text += "\r\n";
    text.into_bytes()
}
/// Beschreibung einer Zeile. `goes_on`: Zellen, die nach unten verbunden sind
fn row_words(row: &Row, below: Option<&Row>, ink: &dyn Fn(u32) -> usize) -> Vec<u8> {
    let mut text = format!("\\trowd\\trgaph{}\\trleft{}", row.gap, row.left);
    if row.height != 0 {
        text += &format!("\\trrh{}", row.height);
    }
    text += match row.align { 2 => "\\trqr", 3 => "\\trqc", _ => "" };
    for (i, cell) in row.cells.iter().enumerate() {
        if !cell.above && below.is_some_and(|below| below.cells.iter().any(|other| other.above && other.right == cell.right)) {
            text += "\\clvmgf";
        }
        if !cell.merged && row.cells.get(i + 1).is_some_and(|next| next.merged) {
            text += "\\clmgf";
        }
        text += if cell.above { "\\clvmrg" } else { "" };
        text += if cell.merged { "\\clmrg" } else { "" };
        text += match cell.vertical { 1 => "\\clvertalc", 2 => "\\clvertalb", _ => "" };
        for (border, side) in cell.borders.iter().zip(["l", "t", "r", "b"]).filter(|(border, _)| border.width > 0) {
            text += &format!("\\clbrdr{side}\\brdrs\\brdrw{}", border.width);
            if let Some(color) = border.color {
                text += &format!("\\brdrcf{}", ink(color));
            }
        }
        if let Some(back) = cell.back {
            text += &format!("\\clcbpat{}", ink(back));
        }
        text += &format!("\\cellx{}", cell.right);
    }
    text += "\r\n";
    text.into_bytes()
}
/// Ein Bild genau so, wie es kam, mit der Größe im Text
fn picture_words(target: &mut Vec<u8>, picture: &Picture) {
    if picture.object.is_some() && picture.data.is_empty() {
        // Ein Objekt ohne Speicher oder ohne Aussehen, so schreibt es auch Windows.
        return target.extend(b"{\\pict{\\*\\picprop}\\wmetafile0 \r\n}");
    }
    let metafile = matches!(picture.kind, Kind::Wmf | Kind::Emf);
    let kind = match picture.kind { Kind::Png => "pngblip", Kind::Jpeg => "jpegblip", Kind::Dib => "dibitmap0", Kind::Wmf => "wmetafile8", Kind::Emf => "emfblip" };
    let own = |twips: i32, pixels: i32| if metafile { (i64::from(twips) * 2540 / 1440) as i32 } else if pixels > 0 { pixels } else { twips / 15 };
    let object = if picture.object.is_some() { "{\\*\\picprop}" } else { "" };
    target.extend(format!("{{\\pict{object}\\{kind}\\picw{}\\pich{}\\picwgoal{}\\pichgoal{}", own(picture.size.0, picture.wide), own(picture.size.1, picture.high),
        picture.size.0, picture.size.1).bytes());
    for line in picture.data.chunks(64) {
        target.extend(b"\r\n");
        target.extend(line.iter().flat_map(|byte| [byte >> 4, byte & 15]).map(|digit| b"0123456789abcdef"[usize::from(digit)]));
    }
    target.push(b'}');
}
/// `last`: Der Text ist der ganze, sein letzter Absatz ist dieser.
pub fn write(document: &Document, piece: &Piece, last: Option<&Para>) -> Vec<u8> {
    write_with(document, piece, last, true)
}
/// Ohne `objects` steht für jedes eingebettete Objekt nur ein Leerzeichen da.
pub fn write_with(document: &Document, piece: &Piece, last: Option<&Para>, objects: bool) -> Vec<u8> {
    let (mut fonts, mut colors) = (Vec::new(), Vec::new());
    let mut used: Vec<u32> = piece.marks.clone();
    used.sort_unstable();
    used.dedup();
    let mut words = BTreeMap::new();
    for mark in used {
        let look = document.look(mark);
        let place = |list: &mut Vec<u32>, color| list.iter().position(|&other| other == color).unwrap_or_else(|| {
            list.push(color);
            list.len() - 1
        }) + 1;
        let ink = if look.effects & AUTO_COLOR != 0 { 0 } else { place(&mut colors, look.color) };
        let back = if look.effects & AUTO_BACK != 0 { 0 } else { place(&mut colors, look.back) };
        let font = fonts.iter().position(|&(name, charset)| (name, charset) == (look.name, look.charset)).unwrap_or_else(|| {
            fonts.push((look.name, look.charset));
            fonts.len() - 1
        });
        let mut text = format!("\\plain\\f{font}\\fs{}", look.height / 10);
        if look.effects & UNDERLINE != 0 {
            text += &format!("\\{}", UNDERLINES.iter().find(|(_, kind)| *kind == look.line).map_or("ul", |found| found.0));
        }
        for (bit, word) in [(BOLD, "\\b"), (ITALIC, "\\i"), (ALL_CAPS, "\\caps"), (SMALL_CAPS, "\\scaps"), (OUTLINE, "\\outl"), (SHADOW, "\\shad"),
            (EMBOSS, "\\embo"), (ENGRAVE, "\\impr"), (STRIKE, "\\strike"), (HIDDEN, "\\v"), (PROTECTED, "\\protect"),
            (SUPERSCRIPT, "\\super"), (SUBSCRIPT, "\\sub")] {
            text += if look.effects & bit != 0 { word } else { "" };
        }
        for (word, value) in [("cf", ink as i32), ("highlight", back as i32), ("up", look.offset.max(0) / 10), ("dn", (-look.offset).max(0) / 10), ("lang", look.language.into()),
            ("kerning", i32::from(look.kerning) / 10), ("expndtw", look.spacing.into()), ("animtext", look.animation.into())] {
            if value != 0 {
                text += &format!("\\{word}{value}");
            }
        }
        words.insert(mark, text + " ");
    }
    for row in piece.paras.iter().filter_map(|para| para.table.as_ref()) {
        for color in row.cells.iter().flat_map(|cell| cell.borders.iter().filter(|border| border.width > 0).filter_map(|border| border.color).chain(cell.back)) {
            if !colors.contains(&color) {
                colors.push(color);
            }
        }
    }
    let known = colors.clone();
    let ink = |color: u32| known.iter().position(|&other| other == color).map_or(0, |at| at + 1);
    let mut target = Vec::from(&b"{\\rtf1\\ansi\\ansicpg1252\\deff0\\uc1{\\fonttbl"[..]);
    for (i, (name, charset)) in fonts.iter().enumerate() {
        target.extend(format!("{{\\f{i}\\fnil\\fcharset{charset} ").bytes());
        // Ein ; würde den Namen beenden.
        from_utf16(name.split(|&unit| unit == 0).next().unwrap_or(&[])).filter(|&c| c != ';' && c >= ' ')
            .for_each(|c| c.encode_utf16(&mut [0; 2]).iter().for_each(|&unit| escape(&mut target, unit)));
        target.extend(b";}");
    }
    target.extend(b"}\r\n{\\colortbl ;");
    for color in colors {
        target.extend(format!("\\red{}\\green{}\\blue{};", color & 0xff, color >> 8 & 0xff, color >> 16 & 0xff).bytes());
    }
    target.extend(b"}\r\n");
    let (paras, mut number, mut before, mut mark) = (&piece.paras, 0, None, None);
    let mut start = true;
    let table = |end: usize| paras[end].table.as_deref();
    // Die Zeile hinter der, die mit `end` endet
    let below = |end: usize| row_end(paras, end + 1, paras[end].depth).and_then(table);
    for (&unit, &now) in piece.text.iter().zip(&piece.marks) {
        let para = paras.get(number).or(last);
        if core::mem::take(&mut start) {
            // Vor der ersten Zelle steht, wie die äußerste Zeile aussieht. Innere stehen an ihrem Ende.
            if paras.get(number).is_some_and(|para| para.depth > 0) && row_start(paras, number, 1) == number {
                if let Some(end) = row_end(paras, number, 1) {
                    target.extend(row_words(table(end).unwrap_or(&Row::default()), below(end), &ink));
                    before = None;
                }
            }
            if let Some(para) = para.filter(|&para| Some(para) != before && para.table.is_none()) {
                target.extend(paragraph(para));
                before = Some(para);
            }
        }
        let row = para.and_then(|para| para.table.as_deref());
        if mark != Some(now) && row.is_none() {
            target.extend(words[&now].bytes());
            mark = Some(now);
        }
        let depth = para.map_or(0, |para| para.depth);
        match (unit, row) {
            (END, Some(_)) if depth == 1 => target.extend(b"\\row\r\n"),
            (END, Some(row)) => {
                target.extend(b"{\\*\\nesttableprops");
                target.extend(row_words(row, below(number), &ink));
                target.extend(b"\\nestrow}{\\nonesttables\\par}\r\n");
            }
            (CELL, _) if depth == 1 => target.extend(b"\\cell\r\n"),
            (CELL, _) if depth > 1 => target.extend(b"\\nestcell{\\nonesttables\\tab}\r\n"),
            (PICTURE, _) if !objects && document.picture(now).is_some_and(|picture| picture.object.is_some()) => target.extend(b"\\objattph\\'20"),
            (PICTURE, _) if document.picture(now).is_some() => document.picture(now).into_iter().for_each(|picture| picture_words(&mut target, picture)),
            _ => escape(&mut target, unit),
        }
        start = ends(unit);
        number += usize::from(start);
    }
    if let Some(last) = last {
        if start && Some(last) != before {
            target.extend(paragraph(last));
        }
        target.extend(b"\\par\r\n");
    }
    target.push(b'}');
    target
}
