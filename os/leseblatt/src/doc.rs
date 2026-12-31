// SPDX-License-Identifier: GPL-2.0-or-later
//! Woraus ein Dokument besteht. Längen sind wie in Word Zwanzigstel eines Punkts, 1440 sind ein Zoll.
use alloc::{string::String, vec::Vec};
use grafik::{Color, Rect};

/// Hier hat niemand eine Farbe bestimmt.
pub const NONE: Color = u32::MAX;

#[derive(Clone, PartialEq, Debug)]
pub enum Doc {
    Pages(Pages),
    Sheets(Vec<Sheet>),
    Drawn(Drawn),
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Align {
    #[default]
    Left,
    Middle,
    Right,
}
/// Ein Stück Text, das überall gleich aussieht
#[derive(Clone, PartialEq, Debug)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub under: bool,
    pub strike: bool,
    pub color: Color,
    pub fill: Color,
    /// Höhe der Schrift, 240 sind zwölf Punkte
    pub size: i32,
    /// 1 hochgestellt, -1 tiefgestellt
    pub raised: i32,
}
impl Default for Span {
    fn default() -> Self {
        Span { text: String::new(), bold: false, italic: false, under: false, strike: false, color: NONE, fill: NONE, size: 220, raised: 0 }
    }
}
#[derive(Clone, PartialEq, Debug)]
pub struct Paragraph {
    pub spans: Vec<Span>,
    pub align: Align,
    pub before: i32,
    pub after: i32,
    /// Abstand der Zeilen in Hundertsteln der Schrift
    pub line: i32,
    pub left: i32,
    pub right: i32,
    /// So viel weiter rechts fängt die erste Zeile an.
    pub first: i32,
    /// Zeichen oder Nummer davor
    pub mark: String,
    pub fill: Color,
}
impl Default for Paragraph {
    fn default() -> Self {
        Paragraph { spans: Vec::new(), align: Align::Left, before: 0, after: 0, line: 100, left: 0, right: 0, first: 0, mark: String::new(), fill: NONE }
    }
}
#[derive(Clone, PartialEq, Debug)]
pub enum Block {
    Text(Paragraph),
    Table(Table),
    Picture(Placed),
    /// Liegt fest an einer Stelle der Seite, so wie alles auf einer Folie.
    Frame(Frame),
    /// Ab hier eine neue Seite
    Break,
}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Table {
    pub columns: Vec<i32>,
    pub rows: Vec<Vec<Field>>,
}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Field {
    pub blocks: Vec<Block>,
    pub fill: Color,
    /// Über so viele Spalten geht sie.
    pub span: u32,
}
/// Ein Bild aus der Liste des Dokuments
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Placed {
    pub at: u32,
    pub width: i32,
    pub height: i32,
    pub align: Align,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Frame {
    pub area: Rect,
    pub fill: Color,
    pub blocks: Vec<Block>,
    /// Wo der Text darin steht: 0 oben, 1 in der Mitte, 2 unten
    pub down: i32,
}
/// Punkte in 0xAARRGGBB
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Picture {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Pages {
    pub size: (i32, i32),
    /// Ränder links, oben, rechts und unten
    pub edges: (i32, i32, i32, i32),
    pub blocks: Vec<Block>,
    pub pictures: Vec<Picture>,
    /// Es sind Folien, keine Seiten.
    pub slides: bool,
}
impl Default for Pages {
    fn default() -> Self {
        // A4 mit den Rändern von Word
        Pages { size: (11906, 16838), edges: (1417, 1417, 1417, 1134), blocks: Vec::new(), pictures: Vec::new(), slides: false }
    }
}
/// Seiten, die schon fertig gezeichnet sind, etwa aus einer PDF-Datei
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Drawn {
    /// So viele hat das Dokument. Gezeichnet sind vielleicht nur die ersten.
    pub count: u32,
    /// Alle im selben Maßstab, ohne Durchsichtigkeit
    pub pages: Vec<Picture>,
}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Sheet {
    pub name: String,
    /// Spalte und Breite in Punkten bei 96 DPI. Fehlt eine, richtet sie sich nach dem Inhalt.
    pub widths: Vec<(u32, i32)>,
    pub rows: Vec<Row>,
}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Row {
    /// Ab 0
    pub number: u32,
    pub cells: Vec<Cell>,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Cell {
    pub column: u32,
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub align: Align,
    pub color: Color,
    pub fill: Color,
    pub span: u32,
}
impl Default for Cell {
    fn default() -> Self {
        Cell { column: 0, text: String::new(), bold: false, italic: false, align: Align::Left, color: NONE, fill: NONE, span: 1 }
    }
}
