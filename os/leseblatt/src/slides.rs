// SPDX-License-Identifier: GPL-2.0-or-later
//! PowerPoint (`.pptx`): Folien mit Text, Flächen, Tabellen und Bildern an ihrer Stelle. Übergänge und Diagramme fehlen.
use crate::{doc::*, store::{child, color, number, tinted, value, whole, Store, Theme}};
use alloc::{format, string::String, vec, vec::Vec};
use grafik::{Color, Rect};
use xml::{Id, Tree};

const MOST: usize = 200;

/// Eine Folie, ihre Anordnung oder der Master
struct Layer {
    tree: Tree,
    links: Vec<(String, String)>,
}
impl Layer {
    fn load(store: &mut Store, name: &str) -> Option<Layer> {
        Some(Layer { tree: store.tree(name)?, links: store.links(name) })
    }
    fn next(&self, store: &mut Store, folder: &str) -> Option<Layer> {
        let name = self.links.iter().find(|link| link.1.contains(folder))?.1.clone();
        Layer::load(store, &name)
    }
    fn shapes(&self) -> Option<Id> {
        child(&self.tree, child(&self.tree, self.tree.root()?, "cSld")?, "spTree")
    }
}
/// Von der Folie über die Anordnung zum Master
struct Slide<'a, 'b> {
    layers: Vec<Layer>,
    theme: Theme,
    store: &'a mut Store<'b>,
}
/// Verschiebt und streckt, was in einer Gruppe steckt.
#[derive(Clone, Copy)]
struct Place {
    from: Rect,
    to: Rect,
}
impl Place {
    fn put(&self, area: Rect) -> Rect {
        let one = |at: i32, from: (i32, i32), to: (i32, i32)| (i64::from(to.0) + (i64::from(at) - i64::from(from.0)) * i64::from(to.1 - to.0) / i64::from((from.1 - from.0).max(1))).clamp(-200_000, 200_000) as i32;
        let across = |at| one(at, (self.from.left, self.from.right), (self.to.left, self.to.right));
        let down = |at| one(at, (self.from.top, self.from.bottom), (self.to.top, self.to.bottom));
        Rect::new(across(area.left), down(area.top), across(area.right), down(area.bottom))
    }
}
pub fn read(store: &mut Store) -> Option<Doc> {
    let main = "ppt/presentation.xml";
    let tree = store.tree(main)?;
    let root = tree.root()?;
    let links = store.links(main);
    let size = child(&tree, root, "sldSz").and_then(|one| Some((number(&tree, one, "cx")? / 635, number(&tree, one, "cy")? / 635))).unwrap_or((19_200, 10_800));
    let mut pages = Pages { size: (size.0.clamp(1000, 60_000), size.1.clamp(1000, 60_000)), edges: (0, 0, 0, 0), slides: true, ..Pages::default() };
    for one in tree.elements(child(&tree, root, "sldIdLst")?).take(MOST) {
        // Es gibt zwei Merkmale namens `id`, nur das mit Kürzel führt zur Folie.
        let Some(id) = tree.attributes(one).iter().find(|one| one.0.contains(':') && one.0.ends_with(":id")) else { continue };
        let Some(first) = links.iter().find(|link| link.0 == id.1).and_then(|link| Layer::load(store, &link.1)) else { continue };
        if value(&first.tree, first.tree.root()?, "show") == Some("0") {
            continue;
        }
        let mut layers = vec![first];
        layers.extend(layers[0].next(store, "slideLayouts/"));
        layers.extend(layers.last().and_then(|last| last.next(store, "slideMasters/")));
        let theme = layers.last().and_then(|last| last.links.iter().find(|link| link.1.contains("theme/")).map(|link| link.1.clone())).unwrap_or("ppt/theme/theme1.xml".into());
        let theme = Theme::read(store.tree(&theme));
        if !pages.blocks.is_empty() {
            pages.blocks.push(Block::Break);
        }
        let mut slide = Slide { layers, theme, store };
        slide.draw(pages.size, &mut pages.blocks);
    }
    if pages.blocks.is_empty() {
        return None;
    }
    pages.pictures = core::mem::take(&mut store.pictures);
    Some(Doc::Pages(pages))
}
/// Die Farbe in einem `solidFill` oder am Anfang eines Verlaufs
fn paint(tree: &Tree, of: Id, theme: &Theme) -> Color {
    let Some(one) = tree.below(of).find(|&one| tree.is_element(one) && matches!(tree.local(one), "srgbClr" | "schemeClr" | "sysClr" | "prstClr")) else { return NONE };
    let mut out = match tree.local(one) {
        "srgbClr" => color(value(tree, one, "val").unwrap_or("")),
        "sysClr" => color(value(tree, one, "lastClr").unwrap_or("")),
        "schemeClr" => theme.named(value(tree, one, "val").unwrap_or("")),
        _ => match value(tree, one, "val") { Some("white") => 0xffffff, Some("black") => 0, Some("red") => 0xff0000, _ => NONE },
    };
    let mut brighter = 0;
    for more in tree.elements(one) {
        let part = number(tree, more, "val").unwrap_or(0) / 100;
        match tree.local(more) {
            "lumMod" | "shade" => out = tinted(out, part - 1000),
            "tint" => out = tinted(out, 1000 - part),
            "lumOff" => brighter = part,
            _ => {}
        }
    }
    // Erst dunkler, dann um den Rest heller. Zusammen ergibt das bei 40 und 60 Prozent den hellen Ton des Akzents.
    if brighter > 0 && out != NONE {
        let base = theme.named(value(tree, one, "val").unwrap_or(""));
        out = if base == NONE || base == 0 { tinted(out, brighter) } else { tinted(base, brighter) };
    }
    out
}
fn area(tree: &Tree, one: Id) -> Option<Rect> {
    let own = child(tree, one, "spPr").or(child(tree, one, "grpSpPr")).and_then(|own| child(tree, own, "xfrm")).or(child(tree, one, "xfrm"))?;
    read_area(tree, own, "off", "ext")
}
fn read_area(tree: &Tree, own: Id, from: &str, size: &str) -> Option<Rect> {
    let far = |of: Id, name: &str| value(tree, of, name).and_then(|text| text.parse::<i64>().ok()).map(|at| (at / 635).clamp(-100_000, 100_000) as i32);
    let (from, size) = (child(tree, own, from)?, child(tree, own, size)?);
    Some(Rect::sized(far(from, "x")?, far(from, "y")?, far(size, "cx")?.max(0), far(size, "cy")?.max(0)))
}
fn placeholder(tree: &Tree, one: Id) -> Option<(&str, Option<&str>)> {
    let own = tree.elements(one).find(|&own| tree.local(own).starts_with("nv"))?;
    let ph = child(tree, child(tree, own, "nvPr")?, "ph")?;
    Some((value(tree, ph, "type").unwrap_or("body"), value(tree, ph, "idx")))
}
impl Slide<'_, '_> {
    fn draw(&mut self, size: (i32, i32), out: &mut Vec<Block>) {
        let whole = Rect::new(0, 0, size.0, size.1);
        let back = self.layers.iter().find_map(|layer| {
            let own = child(&layer.tree, child(&layer.tree, layer.tree.root()?, "cSld")?, "bg")?;
            Some(paint(&layer.tree, own, &self.theme)).filter(|&color| color != NONE)
        }).unwrap_or(0xffffff);
        out.push(Block::Frame(Frame { area: whole, fill: back, blocks: Vec::new(), down: 0 }));
        for at in (0..self.layers.len()).rev() {
            if let Some(shapes) = self.layers[at].shapes() {
                self.group(at, shapes, Place { from: whole, to: whole }, out, 0);
            }
        }
    }
    fn group(&mut self, at: usize, of: Id, place: Place, out: &mut Vec<Block>, deep: u32) {
        let all: Vec<Id> = self.layers[at].tree.elements(of).collect();
        for one in all {
            let tree = &self.layers[at].tree;
            match tree.local(one) {
                // Was Anordnung und Master nur vorgeben, zeigt erst die Folie.
                "sp" | "pic" if at > 0 && placeholder(tree, one).is_some() => {}
                "sp" | "cxnSp" => self.shape(at, one, place, out),
                "pic" => self.picture(at, one, place, out),
                "grpSp" if deep < 10 => {
                    let own = child(tree, one, "grpSpPr").and_then(|own| child(tree, own, "xfrm"));
                    let inner = own.and_then(|own| Some(Place { from: read_area(tree, own, "chOff", "chExt")?, to: place.put(read_area(tree, own, "off", "ext")?) })).unwrap_or(place);
                    self.group(at, one, inner, out, deep + 1);
                }
                "graphicFrame" => {
                    let table = tree.below(one).find(|&one| tree.is_element(one) && tree.local(one) == "tbl");
                    if let (Some(area), Some(table)) = (area(tree, one), table) {
                        let table = self.table(at, table);
                        out.push(Block::Frame(Frame { area: place.put(area), fill: NONE, blocks: vec![Block::Table(table)], down: 0 }));
                    }
                }
                _ => {}
            }
        }
    }
    fn picture(&mut self, at: usize, one: Id, place: Place, out: &mut Vec<Block>) {
        let layer = &self.layers[at];
        let tree = &layer.tree;
        let Some(area) = area(tree, one).or_else(|| self.parents(at, one).into_iter().find_map(|(at, one)| area(&self.layers[at].tree, one))) else { return };
        let Some(link) = tree.below(one).find(|&one| tree.is_element(one) && tree.local(one) == "blip").and_then(|one| value(tree, one, "embed")).and_then(|name| layer.links.iter().find(|link| link.0 == name)) else { return };
        let Some(picture) = self.store.picture(&link.1.clone()) else { return };
        let area = place.put(area);
        out.push(Block::Frame(Frame { area, fill: NONE, blocks: vec![Block::Picture(Placed { at: picture, width: area.width().max(15), height: area.height().max(15), align: Align::Left })], down: 0 }));
    }
    /// Dieselbe Form in Anordnung und Master
    fn parents(&self, at: usize, one: Id) -> Vec<(usize, Id)> {
        let Some((kind, number)) = placeholder(&self.layers[at].tree, one) else { return Vec::new() };
        let alike = |a: &str, b: &str| a == b || matches!((a, b), ("ctrTitle", "title") | ("title", "ctrTitle") | ("subTitle", "body") | ("body", "subTitle") | ("obj", "body"));
        (at + 1..self.layers.len()).filter_map(|next| {
            let tree = &self.layers[next].tree;
            let all: Vec<(Id, (&str, Option<&str>))> = tree.elements(self.layers[next].shapes()?).filter_map(|one| Some((one, placeholder(tree, one)?))).collect();
            all.iter().find(|one| number.is_some() && one.1.1 == number).or(all.iter().find(|one| alike(kind, one.1.0))).map(|one| (next, one.0))
        }).collect()
    }
    fn shape(&self, at: usize, one: Id, place: Place, out: &mut Vec<Block>) {
        let tree = &self.layers[at].tree;
        let parents = self.parents(at, one);
        let chain = || [(at, one)].into_iter().chain(parents.iter().copied());
        let Some(area) = chain().find_map(|(at, one)| area(&self.layers[at].tree, one)) else { return };
        let mut area = place.put(area);
        let fill = chain().find_map(|(at, one)| {
            let tree = &self.layers[at].tree;
            let own = child(tree, one, "spPr")?;
            child(tree, own, "noFill").map(|_| NONE).or_else(|| child(tree, own, "solidFill").or(child(tree, own, "gradFill")).map(|fill| paint(tree, fill, &self.theme)))
        }).or_else(|| Some(paint(tree, child(tree, child(tree, one, "style")?, "fillRef").filter(|&fill| value(tree, fill, "idx") != Some("0"))?, &self.theme))).unwrap_or(NONE);
        let stroke = child(tree, one, "spPr").and_then(|own| child(tree, own, "ln")).and_then(|line| child(tree, line, "solidFill")).map_or(NONE, |fill| paint(tree, fill, &self.theme));
        // Eine Linie ist eine Form ohne Höhe oder Breite.
        if area.height() < 30 || area.width() < 30 {
            let color = if stroke != NONE { stroke } else { fill };
            if color != NONE {
                (area.right, area.bottom) = (area.right.max(area.left + 30), area.bottom.max(area.top + 30));
                out.push(Block::Frame(Frame { area, fill: color, blocks: Vec::new(), down: 0 }));
            }
            return;
        }
        if tree.local(one) == "cxnSp" {
            return;
        }
        if fill != NONE {
            out.push(Block::Frame(Frame { area, fill, blocks: Vec::new(), down: 0 }));
        }
        let Some(body) = child(tree, one, "txBody") else { return };
        let style = child(tree, one, "style").and_then(|style| child(tree, style, "fontRef")).map_or(NONE, |font| paint(tree, font, &self.theme));
        let blocks = self.text(at, body, &parents, placeholder(tree, one).map(|one| one.0), style);
        if blocks.iter().all(|block| matches!(block, Block::Text(text) if text.spans.is_empty())) {
            return;
        }
        let set = |name: &str| chain().find_map(|(at, one)| {
            let tree = &self.layers[at].tree;
            value(tree, child(tree, child(tree, one, "txBody")?, "bodyPr")?, name)
        });
        let side = |name: &str, usual: i32| set(name).and_then(whole).unwrap_or(usual) / 635;
        let inner = Rect::new(area.left + side("lIns", 91_440), area.top + side("tIns", 45_720), area.right - side("rIns", 91_440), area.bottom - side("bIns", 45_720));
        let down = match set("anchor") { Some("ctr") => 1, Some("b") => 2, _ => 0 };
        out.push(Block::Frame(Frame { area: inner, fill: NONE, blocks, down }));
    }
    /// Was für Absätze dieser Stufe gilt, vom Allgemeinen zum Eigenen
    fn defaults(&self, parents: &[(usize, Id)], kind: Option<&str>, level: i32) -> (Paragraph, Span) {
        let (mut paragraph, mut span) = (Paragraph { line: 100, ..Paragraph::default() }, Span { size: 360, color: self.theme.named("tx1"), ..Span::default() });
        let name = format!("lvl{}pPr", level + 1);
        if let Some(master) = self.layers.last() {
            let tree = &master.tree;
            let list = match kind { Some("title" | "ctrTitle") => "titleStyle", Some("body" | "subTitle" | "obj") => "bodyStyle", _ => "otherStyle" };
            let own = tree.root().and_then(|root| child(tree, root, "txStyles")).and_then(|all| child(tree, all, list)).and_then(|list| child(tree, list, &name));
            if let Some(own) = own {
                self.set(tree, own, &mut paragraph, &mut span);
            }
        }
        for &(at, one) in parents.iter().rev() {
            let tree = &self.layers[at].tree;
            let own = child(tree, one, "txBody").and_then(|body| child(tree, body, "lstStyle")).and_then(|list| child(tree, list, &name));
            if let Some(own) = own {
                self.set(tree, own, &mut paragraph, &mut span);
            }
        }
        (paragraph, span)
    }
    fn set(&self, tree: &Tree, own: Id, paragraph: &mut Paragraph, span: &mut Span) {
        let side = |name: &str| value(tree, own, name).and_then(whole).map(|side| side / 635);
        paragraph.left = side("marL").unwrap_or(paragraph.left).clamp(0, 20_000);
        paragraph.first = side("indent").unwrap_or(paragraph.first).clamp(-20_000, 20_000);
        match value(tree, own, "algn") {
            Some("ctr") => paragraph.align = Align::Middle,
            Some("r") => paragraph.align = Align::Right,
            Some(_) => paragraph.align = Align::Left,
            None => {}
        }
        for one in tree.elements(own) {
            let part = |name: &str| child(tree, one, name).and_then(|part| number(tree, part, "val"));
            match tree.local(one) {
                "buNone" => paragraph.mark = String::new(),
                "buChar" => paragraph.mark = match value(tree, one, "char") { Some("-" | "–") => "–", _ => "•" }.into(),
                "buAutoNum" => paragraph.mark = "#".into(),
                "lnSpc" => paragraph.line = part("spcPct").map_or(paragraph.line, |part| (part / 1000).clamp(60, 300)),
                "spcBef" => paragraph.before = part("spcPts").map(|part| part / 5).or(part("spcPct").map(|part| span.size * (part / 1000) / 100)).unwrap_or(paragraph.before).clamp(0, 4000),
                "spcAft" => paragraph.after = part("spcPts").map_or(paragraph.after, |part| (part / 5).clamp(0, 4000)),
                "defRPr" => self.span(tree, one, span),
                _ => {}
            }
        }
    }
    fn span(&self, tree: &Tree, own: Id, span: &mut Span) {
        let on = |name: &str, old: bool| value(tree, own, name).map_or(old, |text| !matches!(text, "0" | "false" | "none" | "noStrike"));
        span.bold = on("b", span.bold);
        span.italic = on("i", span.italic);
        span.under = on("u", span.under);
        span.strike = on("strike", span.strike);
        span.size = number(tree, own, "sz").map_or(span.size, |size| (size / 5).clamp(40, 6000));
        span.raised = number(tree, own, "baseline").map_or(span.raised, i32::signum);
        if let Some(fill) = child(tree, own, "solidFill") {
            span.color = paint(tree, fill, &self.theme);
        }
    }
    fn text(&self, at: usize, body: Id, parents: &[(usize, Id)], kind: Option<&str>, style: Color) -> Vec<Block> {
        let tree = &self.layers[at].tree;
        // Passt der Text nicht, hat PowerPoint ausgerechnet, um wie viel er kleiner wird.
        let small = child(tree, body, "bodyPr").and_then(|own| child(tree, own, "normAutofit")).and_then(|fit| number(tree, fit, "fontScale")).map_or(100, |part| (part / 1000).clamp(20, 100));
        let mut count = [0; 9];
        tree.elements(body).filter(|&one| tree.local(one) == "p").map(|one| {
            let own = child(tree, one, "pPr");
            let level = own.and_then(|own| number(tree, own, "lvl")).unwrap_or(0).clamp(0, 8);
            let (mut paragraph, mut base) = self.defaults(parents, kind, level);
            if style != NONE {
                base.color = style;
            }
            if let Some(list) = child(tree, body, "lstStyle").and_then(|list| child(tree, list, &format!("lvl{}pPr", level + 1))) {
                self.set(tree, list, &mut paragraph, &mut base);
            }
            if let Some(own) = own {
                self.set(tree, own, &mut paragraph, &mut base);
            }
            for part in tree.elements(one) {
                let mut span = base.clone();
                child(tree, part, "rPr").into_iter().for_each(|own| self.span(tree, own, &mut span));
                span.size = span.size * small / 100;
                span.text = match tree.local(part) {
                    "r" | "fld" => child(tree, part, "t").map(|text| tree.text(text)).unwrap_or_default(),
                    "br" => "\n".into(),
                    _ => continue,
                };
                paragraph.spans.push(span);
            }
            count[level as usize + 1..].fill(0);
            if paragraph.spans.is_empty() {
                paragraph.mark.clear();
            } else if paragraph.mark == "#" {
                count[level as usize] += 1;
                paragraph.mark = format!("{}.", count[level as usize]);
            } else {
                count[level as usize] = 0;
            }
            Block::Text(paragraph)
        }).collect()
    }
    fn table(&self, at: usize, one: Id) -> Table {
        let tree = &self.layers[at].tree;
        let mut out = Table::default();
        if let Some(grid) = child(tree, one, "tblGrid") {
            out.columns = tree.elements(grid).take(64).map(|column| (number(tree, column, "w").unwrap_or(635_000) / 635).clamp(100, 60_000)).collect();
        }
        for (number_, row) in tree.elements(one).filter(|&row| tree.local(row) == "tr").enumerate() {
            out.rows.push(tree.elements(row).filter(|&cell| tree.local(cell) == "tc" && value(tree, cell, "hMerge").is_none()).map(|cell| {
                let own = child(tree, cell, "tcPr").and_then(|own| child(tree, own, "solidFill")).map(|fill| paint(tree, fill, &self.theme));
                // Die Farben der Vorlagen stehen nicht in der Datei. Die erste Zeile bekommt den ersten Akzent, wie es fast alle tun.
                let first = number_ == 0 && child(tree, one, "tblPr").is_some_and(|own| value(tree, own, "firstRow") == Some("1"));
                let fill = own.unwrap_or(if first { self.theme.named("accent1") } else { NONE });
                let blocks = child(tree, cell, "txBody").map(|body| self.text(at, body, &[], None, if first && own.is_none() { 0xffffff } else { NONE })).unwrap_or_default();
                Field { blocks, fill, span: number(tree, cell, "gridSpan").unwrap_or(1).clamp(1, 64) as u32 }
            }).collect());
        }
        out
    }
}
