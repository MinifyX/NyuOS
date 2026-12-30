// SPDX-License-Identifier: GPL-2.0-or-later
//! Tabellen zum Mitnehmen: CSV, Text für die Zwischenablage und eine richtige Excel-Datei. Zuerst für die Runden der Stoppuhr, später
//! auch für die Zeiterfassung.
use alloc::{format, string::String, vec::Vec};

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Text(String),
    Number(u64),
    /// In Millisekunden. Excel kann damit weiterrechnen.
    Time(u64),
    /// In Sekunden, ohne Hundertstel. Auch damit rechnet Excel weiter.
    Span(u64),
}
pub struct Sheet<'a> {
    pub name: &'a str,
    /// Die erste Zeile sind die Überschriften.
    pub rows: Vec<Vec<Cell>>,
}
/// „0:01:41,48“
fn time(time: u64) -> String {
    let seconds = time / 1000;
    format!("{}:{:02}:{:02},{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60, time % 1000 / 10)
}
/// Excel zählt in Tagen. Zwölf Stellen reichen für Hundertstel über Jahre.
fn in_days(time: u64) -> String {
    format!("{}.{:012}", time / 86_400_000, u128::from(time % 86_400_000) * 1_000_000_000_000 / 86_400_000)
}
impl Sheet<'_> {
    /// Mit `;` ist es eine CSV-Datei, wie Excel sie hier erwartet, mit Tabulator lässt es sich in jede Tabelle einfügen.
    pub fn text(&self, between: char) -> String {
        let mut all = String::new();
        for row in &self.rows {
            for (at, cell) in row.iter().enumerate() {
                if at > 0 {
                    all.push(between);
                }
                match cell {
                    Cell::Text(text) => {
                        // Beginnt ein Name so, hielte Excel ihn für eine Formel und führte ihn aus.
                        let text = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{text}") } else { text.clone() };
                        if text.contains([between, '"', '\n', '\r']) {
                            all += &format!("\"{}\"", text.replace('"', "\"\""));
                        } else {
                            all += &text;
                        }
                    }
                    Cell::Number(number) => all += &format!("{number}"),
                    Cell::Time(value) => all += &time(*value),
                    Cell::Span(value) => all += &format!("{}:{:02}:{:02}", value / 3600, value / 60 % 60, value % 60),
                }
            }
            all += "\r\n";
        }
        all
    }
    /// Die CSV-Datei. Ohne die drei Bytes am Anfang zeigt Excel keine Umlaute.
    pub fn csv(&self) -> Vec<u8> {
        [b"\xef\xbb\xbf", self.text(';').as_bytes()].concat()
    }
    pub fn xlsx(&self) -> Vec<u8> {
        const OPEN: &str = "http://schemas.openxmlformats.org/";
        const TOP: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
        let mut rows = String::new();
        for (at, row) in self.rows.iter().enumerate() {
            rows += "<row>";
            for cell in row {
                rows += &match cell {
                    Cell::Text(text) => format!("<c t=\"inlineStr\"{}><is><t xml:space=\"preserve\">{}</t></is></c>", if at == 0 { " s=\"2\"" } else { "" }, escaped(text)),
                    Cell::Number(number) => format!("<c><v>{number}</v></c>"),
                    Cell::Time(time) => format!("<c s=\"1\"><v>{}</v></c>", in_days(*time)),
                    Cell::Span(span) => format!("<c s=\"3\"><v>{}</v></c>", in_days(span * 1000)),
                };
            }
            rows += "</row>";
        }
        let wide = self.rows.first().map_or(1, Vec::len).max(1);
        let files = [
            ("[Content_Types].xml", format!("{TOP}<Types xmlns=\"{OPEN}package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
                <Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
                <Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\
                <Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/></Types>")),
            ("_rels/.rels", format!("{TOP}<Relationships xmlns=\"{OPEN}package/2006/relationships\"><Relationship Id=\"r1\" Type=\"{OPEN}officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>")),
            ("xl/workbook.xml", format!("{TOP}<workbook xmlns=\"{OPEN}spreadsheetml/2006/main\" xmlns:r=\"{OPEN}officeDocument/2006/relationships\"><sheets><sheet name=\"{}\" sheetId=\"1\" r:id=\"r1\"/></sheets></workbook>",
                escaped(&self.name.chars().filter(|c| !"[]:*?/\\".contains(*c)).take(31).collect::<String>()))),
            ("xl/_rels/workbook.xml.rels", format!("{TOP}<Relationships xmlns=\"{OPEN}package/2006/relationships\"><Relationship Id=\"r1\" Type=\"{OPEN}officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
                <Relationship Id=\"r2\" Type=\"{OPEN}officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>")),
            ("xl/styles.xml", format!("{TOP}<styleSheet xmlns=\"{OPEN}spreadsheetml/2006/main\"><numFmts count=\"2\"><numFmt numFmtId=\"164\" formatCode=\"[h]:mm:ss.00\"/><numFmt numFmtId=\"165\" formatCode=\"[h]:mm:ss\"/></numFmts>\
                <fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
                <fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border/></borders>\
                <cellStyleXfs count=\"1\"><xf/></cellStyleXfs><cellXfs count=\"4\"><xf/><xf numFmtId=\"164\" applyNumberFormat=\"1\"/><xf fontId=\"1\" applyFont=\"1\"/><xf numFmtId=\"165\" applyNumberFormat=\"1\"/></cellXfs></styleSheet>")),
            ("xl/worksheets/sheet1.xml", format!("{TOP}<worksheet xmlns=\"{OPEN}spreadsheetml/2006/main\"><cols><col min=\"1\" max=\"{wide}\" width=\"16\" customWidth=\"1\"/></cols><sheetData>{rows}</sheetData></worksheet>")),
        ];
        zip(&files.map(|(name, text)| (name, text.into_bytes())))
    }
}
fn escaped(text: &str) -> String {
    let mut all = String::new();
    for c in text.chars() {
        match c {
            '&' => all += "&amp;",
            '<' => all += "&lt;",
            '>' => all += "&gt;",
            '"' => all += "&quot;",
            // Andere Steuerzeichen kennt XML nicht.
            c if c < ' ' && !matches!(c, '\t' | '\n' | '\r') || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => all.push(c),
        }
    }
    all
}

pub(crate) fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |crc, &byte| (0..8).fold(crc ^ u32::from(byte), |crc, _| if crc & 1 != 0 { 0xedb8_8320 ^ crc >> 1 } else { crc >> 1 }))
}
/// Ein ZIP ohne Verdichtung. Diese Dateien sind klein, und so braucht es keinen Packer.
fn zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    // Version 2.0, Namen in UTF-8, nicht verdichtet, 1.1.1980
    fn head(out: &mut Vec<u8>, name: &str, data: &[u8]) {
        [20u16, 0x800, 0, 0, 0x21].iter().for_each(|part| out.extend(part.to_le_bytes()));
        [crc(data), data.len() as u32, data.len() as u32].iter().for_each(|part| out.extend(part.to_le_bytes()));
        [name.len() as u16, 0].iter().for_each(|part| out.extend(part.to_le_bytes()));
    }
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let place = out.len() as u32;
        out.extend(b"PK\x03\x04");
        head(&mut out, name, data);
        out.extend(name.as_bytes());
        out.extend(data);
        list.extend(b"PK\x01\x02\x14\0");
        head(&mut list, name, data);
        list.extend([0; 10]);
        list.extend(place.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let (place, long, count) = (out.len() as u32, list.len() as u32, files.len() as u16);
    out.extend(list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    [count, count].iter().for_each(|part| out.extend(part.to_le_bytes()));
    [long, place].iter().for_each(|part| out.extend(part.to_le_bytes()));
    out.extend([0; 2]);
    out
}
