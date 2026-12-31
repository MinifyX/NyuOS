// SPDX-License-Identifier: GPL-2.0-or-later
//! Word (`.docx`): Text mit Vorlagen, Listen, Tabellen und Bilder
use crate::{doc::*, store::{child, color, number, setting, switch, tinted, value, Store, Theme}};
use alloc::{collections::BTreeMap, format, string::{String, ToString}, vec, vec::Vec};
use grafik::Color;
use xml::{Id, Tree};

/// Mehr Absätze liest die Vorschau nicht.
const MOST: usize = 30_000;

#[derive(Clone, Default)]
struct Look {
    span: Span,
    paragraph: Paragraph,
    /// Zu welcher Liste und auf welche Stufe
    list: Option<(i32, i32)>,
    hidden: bool,
    capital: bool,
    new_page: bool,
}
struct Level {
    kind: String,
    text: String,
    start: i32,
    left: Option<i32>,
    first: Option<i32>,
}
struct Reader<'a, 'b> {
    store: &'a mut Store<'b>,
    theme: Theme,
    links: Vec<(String, String)>,
    styles: BTreeMap<String, Look>,
    tables: BTreeMap<String, Look>,
    /// Vorlagen für einzelne Zeichen, vom Allgemeinen zum Besonderen. Von ihnen zählt nur, was sie selbst sagen.
    marks: Option<(Tree, BTreeMap<String, Vec<Id>>)>,
    lists: BTreeMap<i32, i32>,
    levels: BTreeMap<(i32, i32), Level>,
    counts: BTreeMap<(i32, i32), i32>,
    count: usize,
}
pub fn read(store: &mut Store) -> Option<Doc> {
    // Wo der Text liegt, steht in der Liste ganz oben. Fast immer ist es dieselbe Stelle.
    let main = store.links("_rels").into_iter().map(|link| link.1).chain([String::from("word/document.xml")]).find(|name| name.ends_with("document.xml") && store.has(name))?;
    let tree = store.tree(&main)?;
    let body = child(&tree, tree.root()?, "body")?;
    let links = store.links(&main);
    let theme = Theme::read(store.tree("word/theme/theme1.xml"));
    let mut reader = Reader { store, theme, links, styles: BTreeMap::new(), tables: BTreeMap::new(), marks: None, lists: BTreeMap::new(), levels: BTreeMap::new(), counts: BTreeMap::new(), count: 0 };
    let base = reader.styles();
    reader.numbering();
    let mut pages = Pages::default();
    if let Some(end) = tree.below(body).filter(|&one| tree.is_element(one) && tree.local(one) == "sectPr").last() {
        if let Some(size) = child(&tree, end, "pgSz") {
            if let (Some(wide), Some(high)) = (number(&tree, size, "w"), number(&tree, size, "h")) {
                pages.size = (wide.clamp(1440, 60_000), high.clamp(1440, 60_000));
            }
        }
        if let Some(edges) = child(&tree, end, "pgMar") {
            let side = |name: &str, most: i32, old: i32| number(&tree, edges, name).map_or(old, |side| side.abs().min(most / 3));
            pages.edges = (side("left", pages.size.0, 1417), side("top", pages.size.1, 1417), side("right", pages.size.0, 1417), side("bottom", pages.size.1, 1134));
        }
    }
    reader.blocks(&tree, body, &base, &mut pages.blocks, 0);
    pages.pictures = core::mem::take(&mut reader.store.pictures);
    Some(Doc::Pages(pages))
}
impl Reader<'_, '_> {
    fn color(&self, tree: &Tree, one: Id, attribute: &str) -> Color {
        let themed = self.theme.named(value(tree, one, if attribute == "fill" { "themeFill" } else { "themeColor" }).unwrap_or(""));
        let part = |name: &str| value(tree, one, name).and_then(|text| i32::from_str_radix(text, 16).ok());
        if themed == NONE {
            return color(value(tree, one, attribute).unwrap_or(""));
        }
        let (tint, shade) = if attribute == "fill" { ("themeFillTint", "themeFillShade") } else { ("themeTint", "themeShade") };
        match (part(tint), part(shade)) {
            (Some(tint), _) => tinted(themed, 1000 - tint * 1000 / 255),
            (_, Some(shade)) => tinted(themed, shade * 1000 / 255 - 1000),
            _ => themed,
        }
    }
    fn span(&self, tree: &Tree, of: Id, look: &mut Look) {
        let span = &mut look.span;
        span.bold = switch(tree, of, "b").unwrap_or(span.bold);
        span.italic = switch(tree, of, "i").unwrap_or(span.italic);
        span.under = switch(tree, of, "u").unwrap_or(span.under);
        span.strike = switch(tree, of, "strike").or(switch(tree, of, "dstrike")).unwrap_or(span.strike);
        look.hidden = switch(tree, of, "vanish").unwrap_or(look.hidden);
        look.capital = switch(tree, of, "caps").unwrap_or(look.capital);
        if let Some(size) = child(tree, of, "sz").and_then(|one| number(tree, one, "val")) {
            span.size = (size * 10).clamp(20, 6000);
        }
        if let Some(one) = child(tree, of, "color") {
            span.color = self.color(tree, one, "val");
        }
        if let Some(one) = child(tree, of, "shd") {
            span.fill = self.color(tree, one, "fill");
        }
        if let Some(name) = setting(tree, of, "highlight") {
            span.fill = match name {
                "yellow" => 0xffff00,
                "green" => 0x00ff00,
                "cyan" => 0x00ffff,
                "magenta" => 0xff00ff,
                "blue" => 0x0000ff,
                "red" => 0xff0000,
                "darkBlue" => 0x000080,
                "darkCyan" => 0x008080,
                "darkGreen" => 0x008000,
                "darkMagenta" => 0x800080,
                "darkRed" => 0x800000,
                "darkYellow" => 0x808000,
                "darkGray" => 0x808080,
                "lightGray" => 0xc0c0c0,
                "black" => 0,
                _ => NONE,
            };
        }
        match setting(tree, of, "vertAlign") {
            Some("superscript") => span.raised = 1,
            Some("subscript") => span.raised = -1,
            Some(_) => span.raised = 0,
            None => {}
        }
    }
    fn paragraph(&self, tree: &Tree, of: Id, look: &mut Look) {
        let out = &mut look.paragraph;
        if let Some(space) = child(tree, of, "spacing") {
            let side = |name: &str| number(tree, space, name).map(|side| side.clamp(0, 6000));
            out.before = side("before").unwrap_or(out.before);
            out.after = side("after").unwrap_or(out.after);
            if let Some(line) = side("line") {
                // Sonst ist es eine feste Höhe in Zwanzigsteln, die hängt dann von der Schrift ab.
                out.line = if matches!(value(tree, space, "lineRule"), None | Some("auto")) { line * 100 / 240 } else { line * 100 / (look.span.size * 12 / 10).max(1) }.clamp(60, 400);
            }
        }
        if let Some(ind) = child(tree, of, "ind") {
            let side = |names: [&str; 2]| names.iter().find_map(|name| number(tree, ind, name)).map(|side| side.clamp(-3000, 12_000));
            out.left = side(["left", "start"]).unwrap_or(out.left);
            out.right = side(["right", "end"]).unwrap_or(out.right);
            out.first = side(["hanging", "hanging"]).map(|side| -side).or(side(["firstLine", "firstLine"])).unwrap_or(out.first);
        }
        if let Some(align) = setting(tree, of, "jc") {
            out.align = match align {
                "center" => Align::Middle,
                "right" | "end" => Align::Right,
                _ => Align::Left,
            };
        }
        if let Some(one) = child(tree, of, "shd") {
            out.fill = self.color(tree, one, "fill");
        }
        if let Some(list) = child(tree, of, "numPr") {
            let part = |name: &str| child(tree, list, name).and_then(|one| number(tree, one, "val"));
            let old = look.list.unwrap_or((0, 0));
            look.list = Some((part("numId").unwrap_or(old.0), part("ilvl").unwrap_or(old.1).clamp(0, 8)));
        }
        look.new_page = switch(tree, of, "pageBreakBefore").unwrap_or(look.new_page);
    }
    /// Liest die Vorlagen und liefert, womit jeder Absatz anfängt.
    fn styles(&mut self) -> Look {
        let mut base = Look { span: Span { size: 200, ..Span::default() }, ..Look::default() };
        let Some(tree) = self.store.tree("word/styles.xml") else { return base };
        let Some(root) = tree.root() else { return base };
        if let Some(all) = child(&tree, root, "docDefaults") {
            for one in tree.below(all).filter(|&one| tree.is_element(one)) {
                match tree.local(one) {
                    "rPr" => self.span(&tree, one, &mut base),
                    "pPr" => self.paragraph(&tree, one, &mut base),
                    _ => {}
                }
            }
        }
        let known: BTreeMap<&str, Id> = tree.elements(root).filter(|&one| tree.local(one) == "style").filter_map(|one| Some((value(&tree, one, "styleId")?, one))).collect();
        let (mut default, mut marks) = (base.clone(), BTreeMap::new());
        for (&name, &style) in &known {
            // Von der gewählten Vorlage bis zu der, auf der alles beruht. Im Kreis geht es nicht ewig.
            let (mut chain, mut next) = (vec![style], setting(&tree, style, "basedOn"));
            while let Some(&before) = next.filter(|_| chain.len() < 20).and_then(|name| known.get(name)) {
                chain.push(before);
                next = setting(&tree, before, "basedOn");
            }
            let mut look = base.clone();
            for &one in chain.iter().rev() {
                child(&tree, one, "rPr").into_iter().for_each(|part| self.span(&tree, part, &mut look));
                child(&tree, one, "pPr").into_iter().for_each(|part| self.paragraph(&tree, part, &mut look));
            }
            match value(&tree, style, "type") {
                Some("table") => _ = self.tables.insert(name.into(), look),
                Some("character") => _ = marks.insert(name.to_string(), chain.iter().rev().filter_map(|&one| child(&tree, one, "rPr")).collect::<Vec<_>>()),
                kind => {
                    if kind == Some("paragraph") && matches!(value(&tree, style, "default"), Some("1" | "true")) {
                        default = look.clone();
                    }
                    self.styles.insert(name.into(), look);
                }
            }
        }
        self.marks = Some((tree, marks));
        default
    }
    fn numbering(&mut self) {
        let Some(tree) = self.store.tree("word/numbering.xml") else { return };
        let Some(root) = tree.root() else { return };
        for one in tree.elements(root) {
            match tree.local(one) {
                "num" => if let (Some(number), Some(to)) = (number(&tree, one, "numId"), setting(&tree, one, "abstractNumId").and_then(crate::store::whole)) {
                    self.lists.insert(number, to);
                },
                "abstractNum" => {
                    let Some(of) = number(&tree, one, "abstractNumId") else { continue };
                    for level in tree.elements(one).filter(|&level| tree.local(level) == "lvl") {
                        let mut look = Look::default();
                        look.paragraph.left = i32::MIN;
                        look.paragraph.first = i32::MIN;
                        child(&tree, level, "pPr").into_iter().for_each(|part| self.paragraph(&tree, part, &mut look));
                        let text = |name| setting(&tree, level, name).unwrap_or("").to_string();
                        let known = |side: i32| Some(side).filter(|&side| side != i32::MIN);
                        self.levels.insert((of, number(&tree, level, "ilvl").unwrap_or(0)), Level { kind: text("numFmt"), text: text("lvlText"), start: crate::store::whole(&text("start")).unwrap_or(1),
                            left: known(look.paragraph.left), first: known(look.paragraph.first) });
                    }
                }
                _ => {}
            }
        }
    }
    /// Das Zeichen vor einem Absatz in einer Liste. Zählt dabei weiter.
    fn mark(&mut self, look: &mut Look, own: bool) -> String {
        let Some((list, deep)) = look.list.filter(|list| list.0 != 0) else { return String::new() };
        let Some(&of) = self.lists.get(&list) else { return String::new() };
        let Some(level) = self.levels.get(&(of, deep)) else { return String::new() };
        if !own {
            look.paragraph.left = level.left.unwrap_or(look.paragraph.left);
            look.paragraph.first = level.first.unwrap_or(look.paragraph.first);
        }
        if level.kind == "bullet" {
            // Diese Zeichen kommen meist aus eigenen Schriften für Symbole, darum gibt es hier nur drei.
            return match level.text.chars().next() {
                Some('o' | '◦' | '\u{25cb}') => "◦",
                Some('-' | '–' | '\u{f02d}') => "–",
                _ => "•",
            }.into();
        }
        *self.counts.entry((of, deep)).or_insert(level.start - 1) += 1;
        // Alles Tiefere fängt danach wieder von vorn an.
        self.counts.retain(|key, _| key.0 != of || key.1 <= deep);
        let mut out = String::new();
        let mut letters = level.text.chars();
        while let Some(c) = letters.next() {
            match (c, letters.clone().next().and_then(|c| c.to_digit(10))) {
                ('%', Some(at)) => {
                    letters.next();
                    let key = (of, at as i32 - 1);
                    let count = self.counts.get(&key).copied().unwrap_or(1);
                    out += &counted(count, self.levels.get(&key).map_or("decimal", |level| &level.kind));
                }
                _ => out.push(c),
            }
        }
        out
    }
    fn blocks(&mut self, tree: &Tree, of: Id, base: &Look, out: &mut Vec<Block>, deep: u32) {
        for one in tree.elements(of) {
            if self.count >= MOST {
                return;
            }
            match tree.local(one) {
                "p" => self.text(tree, one, base, out),
                "tbl" if deep < 5 => self.table(tree, one, base, out, deep),
                "sdt" | "sdtContent" | "ins" | "moveTo" | "customXml" | "smartTag" if deep < 20 => self.blocks(tree, one, base, out, deep + 1),
                _ => {}
            }
        }
    }
    fn text(&mut self, tree: &Tree, one: Id, base: &Look, out: &mut Vec<Block>) {
        self.count += 1;
        let own = child(tree, one, "pPr");
        let mut look = own.and_then(|own| setting(tree, own, "pStyle")).and_then(|name| self.styles.get(name)).unwrap_or(base).clone();
        if let Some(own) = own {
            self.paragraph(tree, own, &mut look);
        }
        look.paragraph.mark = self.mark(&mut look, own.is_some_and(|own| child(tree, own, "ind").is_some()));
        if look.new_page && !out.is_empty() {
            out.push(Block::Break);
        }
        let mut after = Vec::new();
        self.runs(tree, one, &look, &mut look.paragraph.clone(), out, &mut after, 0);
        out.extend(after);
    }
    /// Alles in einem Absatz. Bilder kommen dahinter, ein Seitenumbruch teilt ihn.
    #[allow(clippy::too_many_arguments)]
    fn runs(&mut self, tree: &Tree, of: Id, look: &Look, paragraph: &mut Paragraph, out: &mut Vec<Block>, after: &mut Vec<Block>, deep: u32) {
        for one in tree.elements(of) {
            match tree.local(one) {
                "r" => {
                    let mut own = look.clone();
                    if let Some(set) = child(tree, one, "rPr") {
                        if let (Some(name), Some((styles, marks))) = (setting(tree, set, "rStyle"), &self.marks) {
                            marks.get(name).into_iter().flatten().for_each(|&part| self.span(styles, part, &mut own));
                        }
                        self.span(tree, set, &mut own);
                    }
                    if own.hidden {
                        continue;
                    }
                    self.run(tree, one, &own, paragraph, out, after);
                }
                "hyperlink" | "ins" | "moveTo" | "smartTag" | "sdt" | "sdtContent" | "fldSimple" | "customXml" | "dir" | "bdo" if deep < 20 => self.runs(tree, one, look, paragraph, out, after, deep + 1),
                _ => {}
            }
        }
        if deep == 0 {
            out.push(Block::Text(core::mem::take(paragraph)));
        }
    }
    fn run(&mut self, tree: &Tree, one: Id, look: &Look, paragraph: &mut Paragraph, out: &mut Vec<Block>, after: &mut Vec<Block>) {
        let put = |paragraph: &mut Paragraph, text: &str| {
            let text = if look.capital { text.to_uppercase() } else { text.into() };
            match paragraph.spans.last_mut().filter(|last| Span { text: String::new(), ..(*last).clone() } == look.span) {
                Some(last) => last.text += &text,
                None => paragraph.spans.push(Span { text, ..look.span.clone() }),
            }
        };
        for part in tree.elements(one) {
            match tree.local(part) {
                "t" => put(paragraph, &tree.text(part)),
                "tab" => put(paragraph, "\t"),
                "noBreakHyphen" => put(paragraph, "-"),
                "br" | "cr" if value(tree, part, "type") == Some("page") => {
                    let rest = Paragraph { spans: Vec::new(), mark: String::new(), ..paragraph.clone() };
                    let first = core::mem::replace(paragraph, rest);
                    if !first.spans.is_empty() {
                        out.push(Block::Text(first));
                    }
                    out.push(Block::Break);
                }
                "br" | "cr" => put(paragraph, "\n"),
                "drawing" | "pict" | "object" | "AlternateContent" => {
                    let inside = |name: &str| tree.below(part).find(|&one| tree.is_element(one) && tree.local(one) == name);
                    let Some(name) = inside("blip").and_then(|one| value(tree, one, "embed")).or(inside("imagedata").and_then(|one| value(tree, one, "id"))) else { continue };
                    let Some(link) = self.links.iter().find(|link| link.0 == name).map(|link| link.1.clone()) else { continue };
                    let Some(at) = self.store.picture(&link) else { continue };
                    let real = &self.store.pictures[at as usize];
                    // Ein Zoll sind 914400 Einheiten, also 635 je Zwanzigstel.
                    let (width, height) = inside("extent").and_then(|one| Some((number(tree, one, "cx")? / 635, number(tree, one, "cy")? / 635))).filter(|size| size.0 > 0 && size.1 > 0).unwrap_or((real.width * 15, real.height * 15));
                    after.push(Block::Picture(Placed { at, width: width.min(60_000), height: height.min(60_000), align: look.paragraph.align }));
                }
                _ => {}
            }
        }
    }
    fn table(&mut self, tree: &Tree, one: Id, base: &Look, out: &mut Vec<Block>, deep: u32) {
        let mut table = Table::default();
        if let Some(grid) = child(tree, one, "tblGrid") {
            table.columns = tree.elements(grid).map(|column| number(tree, column, "w").unwrap_or(1000).clamp(100, 60_000)).take(64).collect();
        }
        let look = child(tree, one, "tblPr").and_then(|own| setting(tree, own, "tblStyle")).and_then(|name| self.tables.get(name));
        // In Tabellen steht der Text dichter, wenn die Vorlage nichts anderes sagt.
        let mut inner = base.clone();
        if let Some(look) = look {
            (inner.paragraph.before, inner.paragraph.after, inner.paragraph.line) = (look.paragraph.before, look.paragraph.after, look.paragraph.line);
        }
        for row in tree.elements(one).filter(|&row| tree.local(row) == "tr") {
            let mut fields = Vec::new();
            for cell in tree.elements(row).filter(|&cell| tree.local(cell) == "tc") {
                let own = child(tree, cell, "tcPr");
                let mut field = Field { span: 1, fill: NONE, ..Field::default() };
                if let Some(own) = own {
                    field.span = child(tree, own, "gridSpan").and_then(|one| number(tree, one, "val")).unwrap_or(1).clamp(1, 64) as u32;
                    if let Some(shade) = child(tree, own, "shd") {
                        field.fill = self.color(tree, shade, "fill");
                    }
                }
                // Gehört sie zur Zelle darüber, ist sie leer.
                if !own.and_then(|own| child(tree, own, "vMerge")).is_some_and(|one| value(tree, one, "val") != Some("restart")) {
                    self.blocks(tree, cell, &inner, &mut field.blocks, deep + 1);
                }
                fields.push(field);
            }
            table.rows.push(fields);
        }
        out.push(Block::Table(table));
    }
}
/// Eine Zahl so, wie die Liste zählt
pub fn counted(number: i32, kind: &str) -> String {
    match kind {
        "lowerLetter" | "upperLetter" if number > 0 => {
            // Nach z kommt aa, danach bb.
            let letter = (if kind == "lowerLetter" { b'a' } else { b'A' } + ((number - 1) % 26) as u8) as char;
            core::iter::repeat_n(letter, ((number - 1) / 26 + 1).min(20) as usize).collect()
        }
        "lowerRoman" | "upperRoman" if (1..4000).contains(&number) => {
            let mut rest = number;
            let mut out = String::new();
            for (value, text) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
                while rest >= value {
                    out += text;
                    rest -= value;
                }
            }
            if kind == "upperRoman" { out.to_uppercase() } else { out }
        }
        "decimalZero" => format!("{number:02}"),
        "none" => String::new(),
        _ => number.to_string(),
    }
}
