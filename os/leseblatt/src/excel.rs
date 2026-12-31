// SPDX-License-Identifier: GPL-2.0-or-later
//! Excel (`.xlsx`, `.xlsm`): Blätter mit gespeicherten Ergebnissen, Zahlenformaten und Farben. Gerechnet wird nichts, Makros bleiben liegen.
use crate::{doc::*, format, store::{child, color, number, switch, tinted, value, Store, Theme}};
use alloc::{collections::BTreeMap, string::{String, ToString}, vec::Vec};
use grafik::Color;
use xml::{Id, Tree};

/// Mehr zeigt die Vorschau nicht.
const ROWS: usize = 3000;
const COLUMNS: u32 = 256;
const SHEETS: usize = 40;

#[derive(Clone, Default)]
struct Style {
    bold: bool,
    italic: bool,
    color: Color,
    fill: Color,
    align: Option<Align>,
    code: String,
}
/// Die Farben von früher, die nur eine Nummer haben
const OLD: [Color; 56] = [0x000000, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0xffff00, 0xff00ff, 0x00ffff, 0x800000, 0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xc0c0c0, 0x808080, 0x9999ff, 0x993366, 0xffffcc, 0xccffff, 0x660066,
    0xff8080, 0x0066cc, 0xccccff, 0x000080, 0xff00ff, 0xffff00, 0x00ffff, 0x800080, 0x800000, 0x008080, 0x0000ff, 0x00ccff, 0xccffff, 0xccffcc, 0xffff99, 0x99ccff, 0xff99cc, 0xcc99ff, 0xffcc99, 0x3366ff, 0x33cccc, 0x99cc00, 0xffcc00,
    0xff9900, 0xff6600, 0x666699, 0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333];

fn paint(tree: &Tree, one: Id, theme: &Theme) -> Color {
    if let Some(at) = number(tree, one, "theme") {
        // In dieser Zählung stehen Hell und Dunkel vertauscht.
        let at = match at { 0 => 1, 1 => 0, 2 => 3, 3 => 2, _ => at };
        let tint: f64 = value(tree, one, "tint").and_then(|text| text.parse().ok()).unwrap_or(0.0);
        return tinted(theme.0.get(at as usize).copied().unwrap_or(NONE), (tint * 1000.0) as i32);
    }
    match number(tree, one, "indexed") {
        Some(at) if at < 8 => OLD.get(at as usize).copied().unwrap_or(NONE),
        Some(at) => OLD.get(at as usize - 8).copied().unwrap_or(NONE),
        None => color(value(tree, one, "rgb").unwrap_or("")),
    }
}
fn styles(store: &mut Store) -> Vec<Style> {
    let theme = Theme::read(store.tree("xl/theme/theme1.xml"));
    let Some(tree) = store.tree("xl/styles.xml") else { return Vec::new() };
    let Some(root) = tree.root() else { return Vec::new() };
    let list = |name: &str| child(&tree, root, name).map(|one| tree.elements(one).collect::<Vec<_>>()).unwrap_or_default();
    let codes: BTreeMap<i32, &str> = list("numFmts").into_iter().filter_map(|one| Some((number(&tree, one, "numFmtId")?, value(&tree, one, "formatCode")?))).collect();
    let (fonts, fills) = (list("fonts"), list("fills"));
    list("cellXfs").into_iter().map(|one| {
        let at = |name: &str| number(&tree, one, name).unwrap_or(0).max(0) as usize;
        let mut style = Style { color: NONE, fill: NONE, ..Style::default() };
        if let Some(&font) = fonts.get(at("fontId")) {
            style.bold = switch(&tree, font, "b").unwrap_or(false);
            style.italic = switch(&tree, font, "i").unwrap_or(false);
            style.color = child(&tree, font, "color").map_or(NONE, |one| paint(&tree, one, &theme));
        }
        if let Some(pattern) = fills.get(at("fillId")).and_then(|&fill| child(&tree, fill, "patternFill")).filter(|&one| value(&tree, one, "patternType") == Some("solid")) {
            style.fill = child(&tree, pattern, "fgColor").map_or(NONE, |one| paint(&tree, one, &theme));
        }
        style.align = child(&tree, one, "alignment").and_then(|one| value(&tree, one, "horizontal")).and_then(|name| match name {
            "center" | "centerContinuous" => Some(Align::Middle),
            "right" => Some(Align::Right),
            "left" => Some(Align::Left),
            _ => None,
        });
        let code = at("numFmtId");
        style.code = codes.get(&(code as i32)).map_or_else(|| format::built_in(code as u32).into(), |code| (*code).into());
        style
    }).collect()
}
/// Der Text ohne die Lautschrift, die in japanischen Dateien daneben steht
fn plain(tree: &Tree, of: Id) -> String {
    tree.elements(of).filter_map(|one| match tree.local(one) {
        "t" => Some(tree.text(one)),
        "r" => child(tree, one, "t").map(|one| tree.text(one)),
        _ => None,
    }).collect()
}
/// `AB12` als Spalte und Zeile, beide ab 0
fn place(name: &str) -> Option<(u32, u32)> {
    let split = name.find(|c: char| c.is_ascii_digit())?;
    let column = name[..split].bytes().try_fold(0u32, |all, c| c.is_ascii_alphabetic().then(|| all.checked_mul(26)?.checked_add(u32::from(c.to_ascii_uppercase() - b'A') + 1)).flatten())?;
    Some((column.checked_sub(1)?, name[split..].parse::<u32>().ok()?.checked_sub(1)?))
}
pub fn read(store: &mut Store) -> Option<Doc> {
    let tree = store.tree("xl/workbook.xml")?;
    let root = tree.root()?;
    let links = store.links("xl/workbook.xml");
    let from_1904 = child(&tree, root, "workbookPr").is_some_and(|one| matches!(value(&tree, one, "date1904"), Some("1" | "true")));
    let styles = styles(store);
    let texts: Vec<String> = store.tree("xl/sharedStrings.xml").and_then(|tree| Some(tree.elements(tree.root()?).map(|one| plain(&tree, one)).collect())).unwrap_or_default();
    let mut sheets = Vec::new();
    for one in tree.elements(child(&tree, root, "sheets")?).filter(|&one| !matches!(value(&tree, one, "state"), Some("hidden" | "veryHidden"))).take(SHEETS) {
        let Some(link) = value(&tree, one, "id").and_then(|id| links.iter().find(|link| link.0 == id)) else { continue };
        // Diagrammblätter haben keine Zellen.
        let Some(inner) = store.tree(&link.1).filter(|tree| tree.root().is_some_and(|root| tree.local(root) == "worksheet")) else { continue };
        sheets.push(Sheet { name: tree.attribute(one, "name").unwrap_or("Blatt").into(), ..sheet(&inner, &styles, &texts, from_1904) });
    }
    if sheets.is_empty() { None } else { Some(Doc::Sheets(sheets)) }
}
fn sheet(tree: &Tree, styles: &[Style], texts: &[String], from_1904: bool) -> Sheet {
    let mut out = Sheet::default();
    let Some(root) = tree.root() else { return out };
    let mut spans = BTreeMap::new();
    for one in child(tree, root, "mergeCells").into_iter().flat_map(|all| tree.elements(all)) {
        if let Some((from, to)) = value(tree, one, "ref").and_then(|text| text.split_once(':')).and_then(|parts| Some((place(parts.0)?, place(parts.1)?))) {
            spans.insert(from, to.0.saturating_sub(from.0).min(COLUMNS) + 1);
        }
    }
    for one in child(tree, root, "cols").into_iter().flat_map(|all| tree.elements(all)) {
        let (Some(first), Some(last)) = (number(tree, one, "min"), number(tree, one, "max")) else { continue };
        let wide = value(tree, one, "width").and_then(|text| text.parse::<f64>().ok()).map_or(64, |wide| (wide * 7.0 + 5.0) as i32).clamp(0, 900);
        let wide = if matches!(value(tree, one, "hidden"), Some("1" | "true")) { 0 } else { wide };
        out.widths.extend((first.max(1) as u32 - 1..(last.max(0) as u32).min(COLUMNS)).map(|at| (at, wide)));
    }
    let mut next = 0;
    for row in child(tree, root, "sheetData").into_iter().flat_map(|all| tree.elements(all)).take(ROWS) {
        let at = number(tree, row, "r").map_or(next, |at| at.max(1) as u32 - 1);
        next = at + 1;
        if matches!(value(tree, row, "hidden"), Some("1" | "true")) {
            continue;
        }
        let mut cells = Vec::new();
        let mut column = 0;
        for cell in tree.elements(row).filter(|&one| tree.local(one) == "c") {
            column = value(tree, cell, "r").and_then(place).map_or(column, |place| place.0);
            if column >= COLUMNS {
                break;
            }
            let plain_style = Style { color: NONE, fill: NONE, code: "General".into(), ..Style::default() };
            let style = number(tree, cell, "s").and_then(|at| styles.get(at.max(0) as usize)).unwrap_or(&plain_style);
            let saved = child(tree, cell, "v").map(|one| tree.text(one)).unwrap_or_default();
            let (text, align) = match value(tree, cell, "t") {
                Some("s") => (saved.trim().parse::<usize>().ok().and_then(|at| texts.get(at)).cloned().unwrap_or_default(), Align::Left),
                Some("inlineStr") => (child(tree, cell, "is").map(|one| plain(tree, one)).unwrap_or_default(), Align::Left),
                Some("str") => (saved, Align::Left),
                Some("b") => (if saved.trim() == "1" { "WAHR" } else { "FALSCH" }.into(), Align::Middle),
                Some("e") => (error(saved.trim()).into(), Align::Middle),
                _ => match saved.trim().parse::<f64>() {
                    Ok(value) => (format::show(value, &style.code, from_1904), Align::Right),
                    Err(_) => (saved, Align::Left),
                },
            };
            let span = spans.get(&(column, at)).copied().unwrap_or(1);
            if !text.is_empty() || style.fill != NONE {
                cells.push(Cell { column, text: text.chars().take(1000).collect(), bold: style.bold, italic: style.italic, align: style.align.unwrap_or(align), color: style.color, fill: style.fill, span });
            }
            column += 1;
        }
        if !cells.is_empty() {
            out.rows.push(Row { number: at, cells });
        }
    }
    out
}
/// Fehler heißen in deutschem Excel anders als in der Datei.
fn error(text: &str) -> String {
    match text {
        "#VALUE!" => "#WERT!",
        "#REF!" => "#BEZUG!",
        "#N/A" => "#NV",
        "#NUM!" => "#ZAHL!",
        "#NULL!" => "#NULL!",
        "#SPILL!" => "#ÜBERLAUF!",
        text => return text.to_string(),
    }.into()
}
