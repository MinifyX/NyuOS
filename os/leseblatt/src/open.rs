// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Formate von LibreOffice: Text (`.odt`), Tabellen (`.ods`) und Folien (`.odp`)
use crate::{doc::*, store::{child, color, value, whole, Store}};
use alloc::{collections::BTreeMap, string::{String, ToString}, vec, vec::Vec};
use grafik::Rect;
use xml::{Id, Tree};

const ROWS: u32 = 3000;
const COLUMNS: u32 = 256;

#[derive(Clone, Default)]
struct Look {
    span: Span,
    paragraph: Paragraph,
    /// Hintergrund einer Zelle oder Form
    fill: u32,
    width: Option<i32>,
    new_page: bool,
}
type Styles = BTreeMap<String, Look>;

/// `2.5cm`, `12pt`, `0.3in` in Zwanzigsteln eines Punkts
fn length(text: &str) -> Option<i32> {
    let split = text.find(|c: char| c.is_ascii_alphabetic() || c == '%')?;
    let number: f64 = text[..split].parse().ok()?;
    let unit = match &text[split..] { "cm" => 566.93, "mm" => 56.693, "in" => 1440.0, "pt" => 20.0, "pc" => 240.0, "px" => 15.0, _ => return None };
    Some((number * unit).clamp(-200_000.0, 200_000.0) as i32)
}
fn apply(tree: &Tree, style: Id, look: &mut Look) {
    for one in tree.elements(style) {
        let get = |name: &str| value(tree, one, name);
        let side = |name: &str, old: i32| get(name).and_then(length).unwrap_or(old);
        match tree.local(one) {
            "text-properties" => {
                let span = &mut look.span;
                span.bold = get("font-weight").map_or(span.bold, |text| matches!(text, "bold" | "600" | "700" | "800" | "900"));
                span.italic = get("font-style").map_or(span.italic, |text| text != "normal");
                span.under = get("text-underline-style").map_or(span.under, |text| text != "none");
                span.strike = get("text-line-through-style").map_or(span.strike, |text| text != "none");
                span.color = get("color").map_or(span.color, color);
                span.fill = get("background-color").map_or(span.fill, color);
                span.size = side("font-size", span.size).clamp(20, 6000);
                span.raised = get("text-position").map_or(span.raised, |text| if text.starts_with("super") { 1 } else if text.starts_with("sub") { -1 } else { 0 });
            }
            "paragraph-properties" => {
                let paragraph = &mut look.paragraph;
                paragraph.before = side("margin-top", paragraph.before).clamp(0, 6000);
                paragraph.after = side("margin-bottom", paragraph.after).clamp(0, 6000);
                paragraph.left = side("margin-left", paragraph.left).clamp(-3000, 12_000);
                paragraph.right = side("margin-right", paragraph.right).clamp(-3000, 12_000);
                paragraph.first = side("text-indent", paragraph.first);
                paragraph.fill = get("background-color").map_or(paragraph.fill, color);
                paragraph.line = get("line-height").and_then(|text| whole(text.strip_suffix('%')?)).map_or(paragraph.line, |line| line.clamp(60, 400));
                paragraph.align = match get("text-align") {
                    Some("center") => Align::Middle,
                    Some("end" | "right") => Align::Right,
                    Some(_) => Align::Left,
                    None => paragraph.align,
                };
                look.new_page = get("break-before").map_or(look.new_page, |text| text == "page");
            }
            "table-cell-properties" => look.fill = get("background-color").map_or(look.fill, color),
            "graphic-properties" | "drawing-page-properties" => match get("fill") {
                Some("solid") => look.fill = get("fill-color").map_or(look.fill, color),
                Some("none") => look.fill = NONE,
                _ => {}
            },
            "table-column-properties" => look.width = get("column-width").and_then(length),
            _ => {}
        }
    }
}
/// Eine Stufe einer Liste: mit Zahlen oder das Zeichen davor, und wie weit sie eingerückt ist
struct Level {
    sign: Option<&'static str>,
    left: Option<i32>,
}
fn lists(trees: &[Tree]) -> BTreeMap<(String, i32), Level> {
    let mut out = BTreeMap::new();
    for tree in trees {
        for one in tree.root().into_iter().flat_map(|root| tree.below(root)).filter(|&one| tree.is_element(one) && tree.local(one) == "list-style") {
            for level in tree.elements(one) {
                let sign = (tree.local(level) != "list-level-style-number").then(|| match value(tree, level, "bullet-char") {
                    Some("o" | "◦" | "○") => "◦",
                    Some("-" | "–") => "–",
                    _ => "•",
                });
                let place = child(tree, level, "list-level-properties");
                let left = place.and_then(|place| child(tree, place, "list-level-label-alignment")).and_then(|one| value(tree, one, "margin-left")).and_then(length);
                let at = value(tree, level, "level").and_then(whole).unwrap_or(1);
                out.insert((value(tree, one, "name").unwrap_or("").to_string(), at), Level { sign, left: left.map(|left| left.clamp(0, 12_000)) });
            }
        }
    }
    out
}
fn styles(trees: &[Tree]) -> Styles {
    let mut found: BTreeMap<&str, (&Tree, Id)> = BTreeMap::new();
    let mut base = Look { fill: NONE, span: Span { size: 240, ..Span::default() }, ..Look::default() };
    for tree in trees {
        let Some(root) = tree.root() else { continue };
        for one in tree.elements(root).filter(|&one| matches!(tree.local(one), "styles" | "automatic-styles")).flat_map(|all| tree.elements(all)) {
            match tree.local(one) {
                "style" => _ = value(tree, one, "name").map(|name| found.insert(name, (tree, one))),
                "default-style" if value(tree, one, "family") == Some("paragraph") => apply(tree, one, &mut base),
                _ => {}
            }
        }
    }
    found.iter().map(|(&name, &first)| {
        let (mut chain, mut next) = (vec![first], value(first.0, first.1, "parent-style-name"));
        while let Some(&before) = next.filter(|_| chain.len() < 20).and_then(|name| found.get(name)) {
            chain.push(before);
            next = value(before.0, before.1, "parent-style-name");
        }
        let mut look = base.clone();
        chain.iter().rev().for_each(|one| apply(one.0, one.1, &mut look));
        (name.into(), look)
    }).chain([(String::new(), base.clone())]).collect()
}
struct Reader<'a, 'b> {
    store: &'a mut Store<'b>,
    styles: Styles,
    lists: BTreeMap<(String, i32), Level>,
    /// In welcher Liste und auf welcher Stufe wir gerade sind
    list: (String, i32),
    count: usize,
}
pub fn read(store: &mut Store) -> Option<Doc> {
    let content = store.tree("content.xml")?;
    let mut trees: Vec<Tree> = store.tree("styles.xml").into_iter().collect();
    trees.push(content);
    let styles = styles(&trees);
    let (tree, first) = (trees.last()?, trees.first()?);
    let body = tree.elements(child(tree, tree.root()?, "body")?).next()?;
    // Größe und Ränder der Seite. Bei mehreren gilt die erste.
    let layout = first.below(first.root()?).find(|&one| first.is_element(one) && first.local(one) == "page-layout-properties");
    let side = |name: &str| layout.and_then(|one| value(first, one, name)).and_then(length);
    let slides = tree.local(body) == "presentation" || tree.local(body) == "drawing";
    let mut pages = Pages { slides, ..Pages::default() };
    pages.size = (side("page-width").unwrap_or(if slides { 15_874 } else { 11_906 }).clamp(1000, 60_000), side("page-height").unwrap_or(if slides { 8929 } else { 16_838 }).clamp(1000, 60_000));
    let edge = |name: &str, most: i32| side(name).or(side("margin")).unwrap_or(1134).clamp(0, most / 3);
    pages.edges = (edge("margin-left", pages.size.0), edge("margin-top", pages.size.1), edge("margin-right", pages.size.0), edge("margin-bottom", pages.size.1));
    if tree.local(body) == "spreadsheet" {
        let sheets: Vec<Sheet> = tree.elements(body).filter(|&one| tree.local(one) == "table").take(40).map(|one| sheet(tree, one, &styles)).collect();
        return if sheets.is_empty() { None } else { Some(Doc::Sheets(sheets)) };
    }
    let mut reader = Reader { store, styles, lists: lists(&trees), list: (String::new(), 0), count: 0 };
    if slides {
        for one in tree.elements(body).filter(|&one| tree.local(one) == "page").take(200) {
            if !pages.blocks.is_empty() {
                pages.blocks.push(Block::Break);
            }
            let fill = match reader.look(tree, one).fill { NONE => 0xffffff, fill => fill };
            pages.blocks.push(Block::Frame(Frame { area: Rect::new(0, 0, pages.size.0, pages.size.1), fill, blocks: Vec::new(), down: 0 }));
            reader.shapes(tree, one, &mut pages.blocks, 0);
        }
    } else {
        reader.blocks(tree, body, &mut pages.blocks, 0);
    }
    pages.pictures = core::mem::take(&mut reader.store.pictures);
    Some(Doc::Pages(pages))
}
impl Reader<'_, '_> {
    fn look(&self, tree: &Tree, one: Id) -> Look {
        value(tree, one, "style-name").and_then(|name| self.styles.get(name)).or(self.styles.get("")).cloned().unwrap_or_default()
    }
    fn shapes(&mut self, tree: &Tree, of: Id, out: &mut Vec<Block>, deep: u32) {
        for one in tree.elements(of) {
            let kind = tree.local(one);
            if kind == "g" && deep < 10 {
                self.shapes(tree, one, out, deep + 1);
            }
            if !matches!(kind, "frame" | "rect" | "custom-shape" | "ellipse") {
                continue;
            }
            let side = |name: &str| value(tree, one, name).and_then(length).unwrap_or(0);
            let area = Rect::sized(side("x"), side("y"), side("width").max(0), side("height").max(0));
            let fill = if kind == "frame" { NONE } else { self.look(tree, one).fill };
            let mut blocks = Vec::new();
            let inner = child(tree, one, "text-box").unwrap_or(one);
            match self.picture(tree, one, Align::Left) {
                Some(picture) => blocks.push(Block::Picture(picture)),
                None => self.blocks(tree, inner, &mut blocks, 0),
            }
            out.push(Block::Frame(Frame { area, fill, blocks, down: i32::from(kind != "frame") }));
        }
    }
    fn picture(&mut self, tree: &Tree, frame: Id, align: Align) -> Option<Placed> {
        let name = value(tree, child(tree, frame, "image")?, "href")?;
        let at = self.store.picture(name.trim_start_matches("./"))?;
        let real = &self.store.pictures[at as usize];
        let side = |name: &str, usual: i32| value(tree, frame, name).and_then(length).filter(|&side| side > 0).unwrap_or(usual * 15);
        Some(Placed { at, width: side("width", real.width), height: side("height", real.height), align })
    }
    fn blocks(&mut self, tree: &Tree, of: Id, out: &mut Vec<Block>, deep: i32) {
        tree.elements(of).for_each(|one| self.block(tree, one, out, deep));
    }
    fn block(&mut self, tree: &Tree, one: Id, out: &mut Vec<Block>, deep: i32) {
        self.count += 1;
        if self.count > 30_000 || deep > 12 {
            return;
        }
        match tree.local(one) {
            "p" | "h" => {
                let look = self.look(tree, one);
                if look.new_page && !out.is_empty() {
                    out.push(Block::Break);
                }
                let mut paragraph = look.paragraph.clone();
                let mut after = Vec::new();
                self.text(tree, one, &look.span, &mut paragraph, &mut after, 0);
                if paragraph.spans.is_empty() {
                    paragraph.spans.push(look.span.clone());
                }
                out.push(Block::Text(paragraph));
                out.extend(after);
            }
            "list" => {
                let old = self.list.clone();
                self.list = (value(tree, one, "style-name").map_or(old.0.clone(), String::from), old.1 + 1);
                let (sign, left) = self.lists.get(&self.list).map_or((Some("•"), None), |level| (level.sign, level.left));
                let mut number = 0;
                for item in tree.elements(one).filter(|&item| matches!(tree.local(item), "list-item" | "list-header")) {
                    // Steht darin nur eine tiefere Liste, zählt es nicht mit.
                    let mut first = tree.local(item) == "list-item" && tree.elements(item).next().is_some_and(|inner| tree.local(inner) != "list");
                    number += i32::from(first);
                    for part in tree.elements(item) {
                        let mut inner = Vec::new();
                        self.block(tree, part, &mut inner, deep + 1);
                        for block in inner.iter_mut().filter(|_| tree.local(part) != "list") {
                            if let Block::Text(text) = block {
                                (text.left, text.first) = (left.unwrap_or(360 * self.list.1), 0);
                                if core::mem::take(&mut first) {
                                    text.first = -260;
                                    text.mark = sign.map_or_else(|| alloc::format!("{number}."), String::from);
                                }
                            }
                        }
                        out.extend(inner);
                    }
                }
                self.list = old;
            }
            "table" => {
                let table = self.table(tree, one, deep);
                out.push(Block::Table(table));
            }
            "section" | "index-body" | "table-of-content" | "illustration-index" => self.blocks(tree, one, out, deep + 1),
            "frame" => {
                if let Some(picture) = self.picture(tree, one, Align::Left) {
                    out.push(Block::Picture(picture));
                }
            }
            _ => {}
        }
    }
    fn text(&mut self, tree: &Tree, of: Id, span: &Span, paragraph: &mut Paragraph, after: &mut Vec<Block>, deep: u32) {
        let put = |paragraph: &mut Paragraph, text: &str| match paragraph.spans.last_mut().filter(|last| Span { text: String::new(), ..(*last).clone() } == *span) {
            Some(last) => last.text += text,
            None => paragraph.spans.push(Span { text: text.into(), ..span.clone() }),
        };
        for &one in tree.children(of) {
            if !tree.is_element(one) {
                // Mehrere Leerzeichen nacheinander zählen als eins, echte stehen als `text:s` da.
                let mut last = false;
                let text: String = tree.text(one).chars().map(|c| if matches!(c, '\n' | '\t' | '\r') { ' ' } else { c }).filter(|&c| !(core::mem::replace(&mut last, c == ' ') && c == ' ')).collect();
                put(paragraph, &text);
                continue;
            }
            match tree.local(one) {
                "s" => put(paragraph, &" ".repeat(value(tree, one, "c").and_then(whole).unwrap_or(1).clamp(1, 200) as usize)),
                "tab" => put(paragraph, "\t"),
                "line-break" => put(paragraph, "\n"),
                "span" if deep < 20 => {
                    let mut own = span.clone();
                    if let Some(look) = value(tree, one, "style-name").and_then(|name| self.styles.get(name)) {
                        // Nur was die Vorlage anders macht als der Anfang aller Vorlagen
                        let base = self.styles.get("").map(|look| look.span.clone()).unwrap_or_default();
                        let new = &look.span;
                        own.bold = if new.bold != base.bold { new.bold } else { own.bold };
                        own.italic = if new.italic != base.italic { new.italic } else { own.italic };
                        own.under |= new.under;
                        own.strike |= new.strike;
                        own.color = if new.color != base.color { new.color } else { own.color };
                        own.fill = if new.fill != NONE { new.fill } else { own.fill };
                        own.size = if new.size != base.size { new.size } else { own.size };
                        own.raised = new.raised;
                    }
                    self.text(tree, one, &own, paragraph, after, deep + 1);
                }
                "a" | "bookmark-ref" | "date" | "time" | "page-number" | "title" if deep < 20 => {
                    self.text(tree, one, span, paragraph, after, deep + 1);
                }
                "frame" => {
                    let align = paragraph.align;
                    if let Some(picture) = self.picture(tree, one, align) {
                        after.push(Block::Picture(picture));
                    }
                }
                _ => {}
            }
        }
    }
    fn table(&mut self, tree: &Tree, one: Id, deep: i32) -> Table {
        let mut out = Table::default();
        for column in tree.elements(one).filter(|&column| tree.local(column) == "table-column") {
            let wide = self.look(tree, column).width.unwrap_or(2000).clamp(100, 60_000);
            let count = value(tree, column, "number-columns-repeated").and_then(whole).unwrap_or(1).clamp(1, 64);
            out.columns.extend((0..count).map(|_| wide));
        }
        out.columns.truncate(64);
        let rows = tree.elements(one).flat_map(|row| if tree.local(row) == "table-header-rows" { tree.elements(row).collect() } else { vec![row] });
        for row in rows.filter(|&row| tree.local(row) == "table-row").take(5000).collect::<Vec<_>>() {
            let cells = tree.elements(row).filter(|&cell| tree.local(cell) == "table-cell").collect::<Vec<_>>();
            out.rows.push(cells.into_iter().map(|cell| {
                let mut blocks = Vec::new();
                self.blocks(tree, cell, &mut blocks, deep + 1);
                Field { blocks, fill: self.look(tree, cell).fill, span: value(tree, cell, "number-columns-spanned").and_then(whole).unwrap_or(1).clamp(1, 64) as u32 }
            }).collect());
        }
        out
    }
}
fn sheet(tree: &Tree, one: Id, styles: &Styles) -> Sheet {
    let mut out = Sheet { name: value(tree, one, "name").unwrap_or("Blatt").into(), ..Sheet::default() };
    let look = |one: Id| value(tree, one, "style-name").and_then(|name| styles.get(name));
    let repeated = |one: Id, name: &str| value(tree, one, name).and_then(whole).unwrap_or(1).max(1) as u32;
    let (mut row_at, mut column_at) = (0, 0);
    // Gruppen und Kopfzeilen stecken noch einmal in einem eigenen Element.
    let mut open: Vec<Id> = tree.elements(one).collect();
    open.reverse();
    while let Some(part) = open.pop() {
        match tree.local(part) {
            "table-header-rows" | "table-row-group" | "table-rows" | "table-columns" | "table-column-group" | "table-header-columns" => {
                let inner: Vec<Id> = tree.elements(part).collect();
                open.extend(inner.into_iter().rev());
            }
            "table-column" => {
                let count = repeated(part, "number-columns-repeated").min(COLUMNS - column_at);
                if let Some(wide) = look(part).and_then(|look| look.width) {
                    out.widths.extend((column_at..column_at + count).map(|at| (at, wide.clamp(0, 13_000) / 15)));
                }
                column_at += count;
            }
            "table-row" => {
                let mut cells = Vec::new();
                let mut column = 0;
                for cell in tree.elements(part) {
                    let count = repeated(cell, "number-columns-repeated");
                    let text = tree.elements(cell).filter(|&one| tree.local(one) == "p").map(|one| tree.text(one)).collect::<Vec<_>>().join("\n");
                    let own = look(cell).cloned().unwrap_or(Look { fill: NONE, ..Look::default() });
                    let number = matches!(value(tree, cell, "value-type"), Some("float" | "percentage" | "currency" | "date" | "time"));
                    let align = if own.paragraph.align != Align::Left { own.paragraph.align } else if number { Align::Right } else { Align::Left };
                    if !text.is_empty() || own.fill != NONE {
                        for at in 0..count.min(COLUMNS.saturating_sub(column)) {
                            cells.push(Cell { column: column + at, text: text.chars().take(1000).collect::<String>().to_string(), bold: own.span.bold, italic: own.span.italic, align, color: own.span.color, fill: own.fill,
                                span: repeated(cell, "number-columns-spanned").min(COLUMNS) });
                        }
                    }
                    column = column.saturating_add(count);
                    if column >= COLUMNS {
                        break;
                    }
                }
                let count = repeated(part, "number-rows-repeated");
                if !cells.is_empty() {
                    for at in 0..count.min(ROWS.saturating_sub(row_at)) {
                        out.rows.push(Row { number: row_at + at, cells: cells.clone() });
                    }
                }
                row_at = row_at.saturating_add(count);
            }
            _ => {}
        }
        if row_at >= ROWS {
            break;
        }
    }
    out
}
