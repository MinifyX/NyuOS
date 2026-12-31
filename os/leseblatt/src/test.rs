// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{doc::*, format::{built_in, show}, pack, read, table, unpack, view::{column_name, Act, Shape, View}, word::counted};
use grafik::{Canvas, Rect, Surface, TextCache};
use ordner::zip::{Target, Writer};
use std::{format, string::String, vec::Vec};

struct Memory(Vec<u8>);
impl Target for Memory {
    fn write(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
        let at = at as usize;
        self.0.resize(self.0.len().max(at + data.len()), 0);
        self.0[at..at + data.len()].copy_from_slice(data);
        Ok(())
    }
}
fn packed(files: &[(&str, &str)]) -> Vec<u8> {
    let mut memory = Memory(Vec::new());
    let mut writer = Writer::new(&mut memory);
    files.iter().for_each(|file| writer.add_plain(file.0, 0x5c9f_6000, file.1.as_bytes()).unwrap());
    writer.finish().unwrap();
    memory.0
}
/// Mit `EDITOR_BILDER` entstehen Bilder zum Ansehen, mit `DUNKEL` dunkel.
fn save(image: &Surface, name: &str) {
    if let Ok(folder) = std::env::var("EDITOR_BILDER") {
        let bounds = image.bounds();
        let mut out = format!("P6\n{} {}\n255\n", bounds.width(), bounds.height()).into_bytes();
        (0..bounds.height()).for_each(|y| image.read(y).iter().for_each(|&pixel| out.extend([pixel >> 16, pixel >> 8, pixel].map(|part| part as u8))));
        std::fs::write(format!("{folder}/{name}.ppm"), out).unwrap();
    }
}
fn draw(view: &mut View, size: (i32, i32), big: bool, name: &str) -> Vec<(Rect, Act)> {
    grafik::set_shade(if std::env::var("DUNKEL").is_ok() { grafik::shade::DARK } else { 0 });
    let mut image = Surface::new(size.0, size.1, 0xff00ff).unwrap();
    let hits = view.draw(&mut Canvas::new(&mut image), &mut TextCache::new(), &Rect::new(0, 0, size.0, size.1), big);
    assert!((0..size.1).all(|y| !image.read(y).contains(&0xff00ff)), "{name} hat Lücken");
    save(&image, name);
    hits
}
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Target="worksheets/a.xml"/><Relationship Id="rId2" Target="/xl/worksheets/b.xml"/></Relationships>"#;

fn sheets() -> Vec<u8> {
    packed(&[
        ("xl/workbook.xml", r#"<workbook xmlns:r="r"><sheets><sheet name="Szenen" sheetId="1" r:id="rId1"/><sheet name="Technik" sheetId="2" r:id="rId2"/><sheet name="Weg" state="hidden" r:id="rId2"/></sheets></workbook>"#),
        ("xl/_rels/workbook.xml.rels", RELS),
        ("xl/sharedStrings.xml", "<sst><si><t>Szene</t></si><si><r><t>Kame</t></r><r><t>ra</t></r><rPh><t>x</t></rPh></si></sst>"),
        ("xl/styles.xml", r##"<styleSheet><numFmts count="1"><numFmt numFmtId="170" formatCode="#,##0.00\ &quot;€&quot;;[Red]-#,##0.00\ &quot;€&quot;"/></numFmts><fonts><font/><font><b/><color rgb="FFD92D44"/></font></fonts><fills><fill/><fill><patternFill patternType="solid"><fgColor theme="4" tint="0.8"/></patternFill></fill></fills><cellXfs><xf/><xf fontId="1" fillId="1"/><xf numFmtId="14"/><xf numFmtId="170"><alignment horizontal="center"/></xf></cellXfs></styleSheet>"##),
        ("xl/worksheets/a.xml", r#"<worksheet><cols><col min="1" max="2" width="12.5"/></cols><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="3"><c r="A3" s="1" t="inlineStr"><is><t>Start</t></is></c><c r="C3" s="2"><v>46387</v></c><c r="D3" s="3"><f>1+1</f><v>-1234.5</v></c><c r="E3" t="b"><v>1</v></c><c r="F3" t="e"><v>#DIV/0!</v></c></row></sheetData><mergeCells><mergeCell ref="A1:B1"/></mergeCells></worksheet>"#),
        ("xl/worksheets/b.xml", r#"<worksheet><sheetData><row><c><v>7</v></c></row></sheetData></worksheet>"#),
    ])
}
const STYLES: &str = r#"<w:styles xmlns:w="w"><w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="N"><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="H1"><w:basedOn w:val="N"/><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style></w:styles>"#;
const NUMBERS: &str = r#"<w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="3"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1%2)"/></w:lvl></w:abstractNum><w:num w:numId="5"><w:abstractNumId w:val="3"/></w:num></w:numbering>"#;

fn letter(body: &str) -> Vec<u8> {
    let main = format!(r#"<w:document xmlns:w="w"><w:body>{body}<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:left="1440" w:right="1440" w:top="1440" w:bottom="1440"/></w:sectPr></w:body></w:document>"#);
    packed(&[("word/document.xml", &main), ("word/styles.xml", STYLES), ("word/numbering.xml", NUMBERS)])
}
fn texts(blocks: &[Block]) -> Vec<String> {
    blocks.iter().filter_map(|block| if let Block::Text(text) = block { Some(format!("{}{}", text.mark, text.spans.iter().map(|span| &span.text[..]).collect::<String>())) } else { None }).collect()
}

#[test]
fn numbers_like_excel() {
    for (value, code, wanted) in [(1234.5, "General", "1234,5"), (0.1 + 0.2, "General", "0,3"), (-7.0, "General", "-7"), (1e15, "General", "1,00000E+15"), (1234567.891, "#,##0.00", "1.234.567,89"),
        (0.256, "0%", "26%"), (0.5, "0.00%", "50,00%"), (46387.0, "dd.mm.yyyy", "31.12.2026"), (46387.0, "dddd, d. mmmm yyyy", "Donnerstag, 31. Dezember 2026"), (1.0, "dd.mm.yyyy", "01.01.1900"), (60.0, "dd.mm.yyyy", "29.02.1900"), (61.0, "dd.mm.yyyy", "01.03.1900"),
        (0.75, "hh:mm", "18:00"), (0.75, "h:mm AM/PM", "6:00 PM"), (1.5, "[h]:mm", "36:00"), (0.0104166667, "mm:ss", "15:00"), (12345.678, "0.00E+00", "1,23E+04"), (0.75, "# ?/?", "3/4"), (2.5, "# ?/?", "2 1/2"),
        (5.0, "000", "005"), (1234567.0, "#,##0,", "1.235"), (-3.0, "0;(0)", "(3)"), (0.0, "0;-0;\"nichts\"", "nichts"), (9.5, "0.0#", "9,5"), (19.9, "#,##0.00\\ [$€-407]", "19,90 €"), (-0.001, "0.00", "0,00"), (3.0, "0 \"Stück\"", "3 Stück")] {
        assert_eq!(show(value, code, false), wanted, "{value} als {code}");
    }
    assert_eq!(show(0.0, "dd.mm.yyyy", true), "01.01.1904");
    assert_eq!((show(1.0, built_in(9), false), show(f64::NAN, "0", false)), ("100%".into(), "#ZAHL!".into()));
    assert_eq!(["lowerLetter", "upperRoman", "decimal"].map(|kind| counted(29, kind)), ["cc", "XXIX", "29"]);
    assert_eq!([0, 25, 26, 701, 702].map(column_name), ["A", "Z", "AA", "ZZ", "AAA"]);
}
#[test]
fn excel_sheets() {
    let doc = read(&sheets()).unwrap();
    let Doc::Sheets(all) = &doc else { panic!() };
    assert_eq!(all.iter().map(|sheet| &sheet.name[..]).collect::<Vec<_>>(), ["Szenen", "Technik"]);
    let cells: Vec<_> = all[0].rows.iter().flat_map(|row| row.cells.iter().map(|cell| (row.number, cell.column, &cell.text[..], cell.align))).collect();
    assert_eq!(cells, [(0, 0, "Szene", Align::Left), (0, 1, "Kamera", Align::Left), (2, 0, "Start", Align::Left), (2, 2, "31.12.2026", Align::Right), (2, 3, "-1.234,50 €", Align::Middle), (2, 4, "WAHR", Align::Middle), (2, 5, "#DIV/0!", Align::Middle)]);
    assert_eq!((all[0].rows[0].cells[0].span, all[0].rows[1].cells[0].bold, all[0].rows[1].cells[0].color, all[0].widths[0]), (2, true, 0xd92d44, (0, 92)));
    assert_eq!(unpack(&pack(&doc)).as_ref(), Some(&doc));
    let mut view = View::doc(doc);
    assert_eq!((view.count(), view.shape()), (Some("2 Blätter".into()), Shape::Wide));
    let hits = draw(&mut view, (308, 372), false, "excel-klein");
    assert_eq!(hits.iter().map(|hit| hit.1).collect::<Vec<_>>(), [Act::Sheet(0), Act::Sheet(1)]);
    view.act(Act::Sheet(1));
    draw(&mut view, (900, 500), true, "excel-blatt2");
}
#[test]
fn word_text() {
    let list = |level: i32, text: &str| format!(r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="5"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#);
    let body = format!(r#"<w:p><w:pPr><w:pStyle w:val="H1"/></w:pPr><w:r><w:t>Titel</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Eins </w:t></w:r><w:r><w:rPr><w:b/><w:color w:val="FF0000"/></w:rPr><w:t>zwei</w:t></w:r><w:del><w:r><w:delText>weg</w:delText></w:r></w:del><w:r><w:rPr><w:vanish/></w:rPr><w:t>unsichtbar</w:t></w:r></w:p>{}{}{}{}<w:tbl><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="3000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/><w:shd w:fill="1F3864"/></w:tcPr><w:p><w:r><w:t>Kopf</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:br w:type="page"/><w:t>Seite zwei</w:t></w:r></w:p>"#,
        list(0, " A"), list(1, " B"), list(0, " C"), list(1, " D"));
    let doc = read(&letter(&body)).unwrap();
    let Doc::Pages(pages) = &doc else { panic!() };
    assert_eq!(texts(&pages.blocks), ["Titel", "Eins zwei", "1. A", "1a) B", "2. C", "2a) D", "Seite zwei"]);
    assert_eq!((pages.size, pages.edges.0), ((12_240, 15_840), 1440));
    let Block::Text(first) = &pages.blocks[0] else { panic!() };
    assert_eq!((first.spans[0].bold, first.spans[0].size, first.after), (true, 320, 160));
    assert_eq!(unpack(&pack(&doc)).as_ref(), Some(&doc));
    let mut view = View::doc(doc);
    assert_eq!((view.count(), view.shape()), (Some("2 Seiten".into()), Shape::Tall));
    draw(&mut view, (308, 372), false, "word-klein");
    assert!(view.turn(true) && view.end(true) && !view.roll(0, 10));
    draw(&mut view, (700, 900), true, "word-ende");
}
/// Nichts geht verloren, wenn etwas über den Rand einer Seite reicht, und kein Wort steht im Rand.
#[test]
fn pages_break() {
    let words: String = (0..4000).map(|at| format!("Wort{at} ")).collect();
    let long = "x".repeat(3000);
    let inner = format!("<w:p><w:r><w:t>{words}</w:t></w:r></w:p><w:p><w:r><w:t>{long}</w:t></w:r></w:p>");
    for body in [inner.clone(), format!("<w:p><w:r><w:t>oben</w:t></w:r></w:p><w:tbl><w:tr><w:tc>{inner}</w:tc><w:tc><w:p/></w:tc></w:tr></w:tbl>")] {
        let Some(Doc::Pages(pages)) = read(&letter(&body)) else { panic!() };
        let set = crate::page::set(&pages);
        assert!(set.pages.len() > 3 && !set.cut);
        let mut found = String::new();
        for page in &set.pages {
            for op in page {
                if let crate::page::Op::Word { x, y, font, size, text, .. } = op {
                    assert!(*x >= 90 && x + font.width(text.trim_end(), *size) <= set.size.0 - 90, "{text} bei {x}");
                    assert!(*y >= 90 && y + font.line(*size) <= set.size.1 - 90, "{text} bei {y}");
                    found += text;
                }
            }
        }
        assert_eq!(found.replace(' ', "").trim_start_matches("oben").len(), words.replace(' ', "").len() + long.len());
    }
}
#[test]
fn plain_tables() {
    let Doc::Sheets(sheets) = table("Name;Betrag\r\n\"Müller; Söhne\";12,50\n\"Er sagt \"\"ja\"\"\nund geht\";-3") else { panic!() };
    let cells: Vec<Vec<&str>> = sheets[0].rows.iter().map(|row| row.cells.iter().map(|cell| &cell.text[..]).collect()).collect();
    assert_eq!(cells, [["Name", "Betrag"], ["Müller; Söhne", "12,50"], ["Er sagt \"ja\"\nund geht", "-3"]]);
    assert_eq!(sheets[0].rows[1].cells[1].align, Align::Right);
    draw(&mut View::doc(table("")), (300, 200), false, "leer");
    let mut view = View::doc(table("a,b,c\n1,2,3"));
    draw(&mut view, (300, 200), false, "csv");
}
#[test]
fn marks_and_text() {
    let text = "# Ramen mit Miso\n\nFür **zwei Personen**, dauert 30 Minuten.\n\n## Zutaten\n\n- 2 Portionen\n- 800 ml Brühe\n\n1. Kochen, *nicht* zu lange\n2. Essen\n\n> Mit Sesamöl\n\n- [x] Miso\n- [ ] Eier\n\n```\nlet a = 1;\n```\n\n[Link](https://nyuos.de)";
    let mut view = View::markdown(text.into());
    let hits = draw(&mut view, (308, 372), false, "md-klein");
    assert_eq!(hits.iter().map(|hit| hit.1).collect::<Vec<_>>(), [Act::Plain(false), Act::Plain(true)]);
    draw(&mut view, (740, 760), true, "md");
    view.act(Act::Plain(true));
    draw(&mut view, (308, 372), false, "md-text");
    let mut view = View::text(&"Zeile mit etwas Text\n".repeat(500));
    draw(&mut view, (308, 372), false, "txt");
    assert!(view.end(true) && view.roll(0, -5) && view.turn(false));
    let pixels = (0..120 * 80).map(|at| if at % 120 < 60 { 0xffd9_2d44 } else { 0x801f_9d76 }).collect();
    let mut view = View::picture(Picture { width: 120, height: 80, pixels });
    assert_eq!(view.shape(), Shape::Exact(120, 80));
    draw(&mut view, (100, 100), false, "bild");
}
/// Fertige Seiten kommen heil durch die Leitung, und unter der letzten steht, wenn es mehr gibt.
#[test]
fn drawn_pages() {
    let page = |width: i32, height: i32, seed: u32| {
        let pixels = (0..(width * height) as u32).map(|at| 0xff00_0000 | if at / 37 % 3 == 0 { at.wrapping_mul(seed) & 0xff_ffff } else { 0xff_ffff }).collect();
        Picture { width, height, pixels }
    };
    let drawn = Drawn { count: 9, pages: std::vec![page(200, 280, 7919), page(280, 200, 104729), page(1, 1, 3), page(129, 1, 0), page(130, 2, 0)] };
    let doc = Doc::Drawn(drawn);
    let sent = pack(&doc);
    assert_eq!(unpack(&sent), Some(doc.clone()));
    for at in (0..sent.len()).step_by(11) {
        assert!(unpack(&sent[..at]).is_none());
        let mut bad = sent.clone();
        bad[at] ^= 0xff;
        unpack(&bad);
    }
    let mut view = View::doc(doc);
    assert_eq!((view.count().as_deref(), view.shape()), (Some("9 Seiten"), Shape::Tall));
    draw(&mut view, (308, 372), false, "fertig-klein");
    draw(&mut view, (740, 900), true, "fertig-gross");
    assert!(view.end(true));
    draw(&mut view, (740, 900), true, "fertig-ende");
    // Zu groß für das, was wirklich kam
    assert!(unpack(&[2, 1, 0, 0, 0, 1, 0, 0, 0, 0, 32, 0, 0, 0, 32, 0, 0, 255, 1, 2, 3]).is_none());
}
/// Kaputtes und Böses endet mit nichts, nie mit einem Absturz.
#[test]
fn broken_files() {
    let good = sheets();
    assert!(read(b"PK\x03\x04").is_none() && read(b"").is_none() && read(&packed(&[("a.txt", "b")])).is_none());
    for at in (0..good.len()).step_by(7) {
        let mut bad = good.clone();
        bad[at] ^= 0x5a;
        if let Some(doc) = read(&bad) {
            draw(&mut View::doc(doc), (120, 90), false, "kaputt");
        }
        read(&good[..at]);
    }
    let sent = pack(&read(&good).unwrap());
    for at in 0..sent.len() {
        assert!(unpack(&sent[..at]).is_none());
        let mut bad = sent.clone();
        bad[at] = 0xff;
        unpack(&bad);
    }
    for (size, edge) in [("-5", "99999999"), ("0", "-1"), ("999999999999", "x")] {
        let body = format!(r#"<w:p><w:pPr><w:ind w:left="{edge}" w:hanging="{edge}"/><w:spacing w:before="{edge}" w:line="{size}"/></w:pPr><w:r><w:rPr><w:sz w:val="{size}"/></w:rPr><w:t>Text mit Wörtern</w:t></w:r></w:p><w:tbl><w:tblGrid><w:gridCol w:w="{size}"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:gridSpan w:val="{edge}"/></w:tcPr></w:tc></w:tr></w:tbl><w:sectPr><w:pgSz w:w="{size}" w:h="{size}"/><w:pgMar w:left="{edge}" w:top="{edge}"/></w:sectPr>"#);
        let main = format!(r#"<w:document xmlns:w="w"><w:body>{body}</w:body></w:document>"#);
        draw(&mut View::doc(read(&packed(&[("word/document.xml", &main)])).unwrap()), (200, 200), false, "wild");
    }
    let deep = format!("{}{}", "<w:tbl><w:tr><w:tc>".repeat(200), "</w:tc></w:tr></w:tbl>".repeat(200));
    read(&letter(&deep)).and_then(|doc| unpack(&pack(&doc))).unwrap();
}
/// Zeichnet mit `LESE_DATEIEN` alles aus diesem Ordner.
#[test]
fn own_files() {
    let Ok(folder) = std::env::var("LESE_DATEIEN") else { return };
    for file in std::fs::read_dir(folder).unwrap().flatten().filter(|file| file.path().is_file()) {
        let (name, data) = (file.file_name().into_string().unwrap(), std::fs::read(file.path()).unwrap());
        let start = std::time::Instant::now();
        let Some(doc) = read(&data) else { continue };
        let doc = unpack(&pack(&doc)).unwrap();
        let mut view = View::doc(doc);
        std::println!("{name}: {:?} in {:?}", view.count(), start.elapsed());
        draw(&mut view, (308, 372), false, &format!("{name}-klein"));
        let size = if view.shape() == Shape::Tall { (740, 900) } else { (960, 640) };
        draw(&mut view, size, true, &format!("{name}-gross"));
        view.end(true);
        draw(&mut view, (740, 900), true, &format!("{name}-ende"));
    }
}
