// SPDX-License-Identifier: GPL-2.0-or-later
//! Schreibt PDF-Dateien (ISO 32000): Text mit eingebetteten Schriften, der sich markieren und durchsuchen lässt, Flächen,
//! Linien und Bilder. Auf einer Seite zählen Punkte eines Druckers, y nach unten.
#![no_std]
extern crate alloc;

mod face;
#[cfg(test)]
mod test;

use alloc::{collections::BTreeMap, format, string::String, vec, vec::Vec};
use core::fmt::Write;
use ordner::deflate::{Deflate, BLOCK};

/// Wie sich Neues mit dem verbindet, was schon auf der Seite steht
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Mix {
    Cover,
    /// Nur dunkler machen, wie „und“ bei Schwarz und Weiß
    Multiply,
    /// Nur heller machen, wie „oder“
    Screen,
    /// Umkehren, wie „entweder oder“
    Difference,
}
/// Rechteck: links, oben, rechts, unten
pub type Area = [i32; 4];
/// Ein Zeichen: seine Nummer in der Schrift, was es bedeutet und wie weit es bis zum nächsten ist
pub type Letter = (u16, char, f32);

struct Picture {
    size: (u32, u32),
    colors: Vec<u8>,
    alpha: Option<Vec<u8>>,
}
#[derive(Default)]
struct Page {
    /// Größe in 1/72 Zoll
    size: (f32, f32),
    content: Vec<u8>,
}
/// Was auf der offenen Seite gerade gilt
#[derive(Default)]
struct Now {
    clip: Option<Vec<Area>>,
    fill: Option<u32>,
    line: Option<u32>,
    mix: Option<(Mix, u8)>,
}
#[derive(Default)]
pub struct Pdf {
    title: String,
    pages: Vec<Page>,
    faces: Vec<face::Face>,
    pictures: Vec<Picture>,
    mixes: BTreeMap<(Mix, u8), usize>,
    now: Now,
    open: String,
}

impl Pdf {
    pub fn new(title: &str) -> Self {
        Pdf { title: title.into(), ..Pdf::default() }
    }
    pub fn pages(&self) -> usize {
        self.pages.len()
    }
    /// Beginnt eine Seite mit so vielen Punkten und so vielen davon je Zoll.
    pub fn page(&mut self, width: i32, height: i32, dots: i32) {
        self.end();
        let by = 72.0 / dots.max(1) as f32;
        let size = (width as f32 * by, height as f32 * by);
        self.pages.push(Page { size, content: Vec::new() });
        self.now = Now::default();
        _ = write!(self.open, "{} 0 0 {} 0 {} cm\n", Number(by), Number(-by), Number(size.1));
        // Erst das weiße Papier, sonst hätten Verknüpfungen nichts, womit sie rechnen.
        _ = writeln!(self.open, "1 g 0 0 {width} {height} re f\nq");
    }
    /// Schließt die offene Seite. Danach zählt nichts mehr, bis eine neue beginnt.
    pub fn end(&mut self) {
        if self.open.is_empty() {
            return;
        }
        self.open.push_str("Q\n");
        if let Some(page) = self.pages.last_mut() {
            page.content = pack(self.open.as_bytes());
        }
        self.open.clear();
    }
    fn is_closed(&self) -> bool {
        self.open.is_empty()
    }
    /// Ab jetzt bleibt nur, was in einem dieser Rechtecke liegt. `None`: alles
    pub fn clip(&mut self, areas: Option<&[Area]>) {
        if self.is_closed() || self.now.clip.as_deref() == areas {
            return;
        }
        // Zurück geht es nur über einen gemerkten Stand, der auch die Farben vergisst.
        self.open.push_str("Q\nq\n");
        self.now = Now { clip: areas.map(<[Area]>::to_vec), ..Now::default() };
        let Some(areas) = areas else { return };
        for area in areas {
            self.rect(area);
        }
        self.open.push_str(if areas.is_empty() { "0 0 0 0 re W n\n" } else { "W n\n" });
    }
    fn rect(&mut self, [left, top, right, bottom]: &Area) {
        _ = writeln!(self.open, "{left} {top} {} {} re", right - left, bottom - top);
    }
    fn paint(&mut self, color: u32, line: bool) {
        let last = if line { &mut self.now.line } else { &mut self.now.fill };
        if last.replace(color) == Some(color) {
            return;
        }
        let part = |shift: u32| Number((color >> shift & 255) as f32 / 255.0);
        _ = writeln!(self.open, "{} {} {} {}", part(16), part(8), part(0), if line { "RG" } else { "rg" });
    }
    /// Verknüpfung und Deckkraft für alles danach
    pub fn mix(&mut self, mix: Mix, opacity: u8) {
        if self.is_closed() || self.now.mix.unwrap_or((Mix::Cover, 255)) == (mix, opacity) {
            return;
        }
        let next = self.mixes.len();
        let number = *self.mixes.entry((mix, opacity)).or_insert(next);
        _ = writeln!(self.open, "/G{number} gs");
        self.now.mix = Some((mix, opacity));
    }
    /// Füllt ein Rechteck. Farben stehen als 0xRRGGBB.
    pub fn fill(&mut self, area: &Area, color: u32) {
        if self.is_closed() || area[0] >= area[2] || area[1] >= area[3] {
            return;
        }
        self.paint(color, false);
        self.rect(area);
        self.open.push_str("f\n");
    }
    /// Füllt Umrisse. Jeder ist eine Folge von Stellen und schließt sich selbst. `even`: Wo sie sich überdecken, ist abwechselnd ein Loch.
    pub fn shape(&mut self, figures: &[Vec<(f32, f32)>], color: u32, even: bool) {
        if self.is_closed() || figures.iter().all(|figure| figure.len() < 3) {
            return;
        }
        self.paint(color, false);
        for figure in figures.iter().filter(|figure| figure.len() > 2) {
            for (i, &(x, y)) in figure.iter().enumerate() {
                _ = writeln!(self.open, "{} {} {}", Number(x), Number(y), if i == 0 { 'm' } else { 'l' });
            }
            self.open.push_str("h\n");
        }
        self.open.push_str(if even { "f*\n" } else { "f\n" });
    }
    /// Gerade Linie. `dashes` nennt abwechselnd Striche und Lücken, `start`, wie weit das Muster schon ist.
    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: u32, dashes: &[i64], start: i64) {
        if self.is_closed() {
            return;
        }
        self.paint(color, true);
        self.open.push('[');
        for dash in dashes {
            _ = write!(self.open, "{dash} ");
        }
        _ = writeln!(self.open, "] {start} d {} w 2 J {} {} m {} {} l S", Number(width), Number(from.0), Number(from.1), Number(to.0), Number(to.1));
    }
    /// Setzt Zeichen auf die Grundlinie ab `start`. `along` ist die Richtung der Zeile (Länge 1), `slant` neigt sie nach rechts.
    pub fn text(&mut self, font: &'static [u8], size: f32, start: (f32, f32), along: (f32, f32), slant: f32, letters: &[Letter], color: u32) {
        if self.is_closed() || letters.is_empty() {
            return;
        }
        let at = self.faces.iter().position(|face| face.is(font)).unwrap_or_else(|| {
            self.faces.push(face::Face::new(font));
            self.faces.len() - 1
        });
        self.paint(color, false);
        let (x, y) = along;
        let sides = [x, y, slant * x + y, slant * y - x].map(|value| Number(value * size));
        _ = write!(self.open, "BT /F{at} 1 Tf {} {} {} {} {} {} Tm [", sides[0], sides[1], sides[2], sides[3], Number(start.0), Number(start.1));
        let face = &mut self.faces[at];
        let mut run = String::new();
        // Was die Schrift von selbst weiterrückt, weicht bei jedem Zeichen etwas ab. Es zählt die Summe.
        let (mut wanted, mut reached) = (0.0f32, 0.0f32);
        for &(glyph, letter, step) in letters {
            let off = (reached - wanted) * 1000.0 / size;
            if off.abs() >= 1.0 {
                if !run.is_empty() {
                    _ = write!(self.open, "<{run}>");
                    run.clear();
                }
                _ = write!(self.open, "{}", Number(off));
                reached = wanted;
            }
            _ = write!(run, "{glyph:04x}");
            reached += face.note(glyph, letter) * size;
            wanted += step;
        }
        _ = writeln!(self.open, "<{run}>] TJ ET");
    }
    /// Bild, von oben links zeilenweise. `place`: Ecke oben links, dann der Weg nach rechts und der nach unten.
    pub fn image(&mut self, size: (u32, u32), pixels: &[u32], alpha: Option<&[u8]>, place: [(f32, f32); 3]) {
        if self.is_closed() || size.0 == 0 || size.1 == 0 || pixels.len() != size.0 as usize * size.1 as usize {
            return;
        }
        let colors = pack(&pixels.iter().flat_map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]).collect::<Vec<u8>>());
        let alpha = alpha.filter(|alpha| alpha.len() == pixels.len() && alpha.iter().any(|&value| value != 255)).map(pack);
        // Dasselbe Bild, zum Beispiel ein Logo auf jeder Seite, steht nur einmal in der Datei.
        let same = |picture: &Picture| picture.size == size && picture.colors == colors && picture.alpha == alpha;
        let at = self.pictures.iter().position(same).unwrap_or(self.pictures.len());
        if at == self.pictures.len() {
            self.pictures.push(Picture { size, colors, alpha });
        }
        let [corner, right, down] = place;
        let sides = [right.0, right.1, -down.0, -down.1, corner.0 + down.0, corner.1 + down.1].map(Number);
        self.open.push_str("q ");
        for side in sides {
            _ = write!(self.open, "{side} ");
        }
        _ = writeln!(self.open, "cm /I{at} Do Q");
    }

    /// Die fertige Datei
    pub fn finish(mut self) -> Vec<u8> {
        self.end();
        let mut file = File { data: b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec(), places: Vec::new() };
        // 1 Übersicht, 2 Liste der Seiten, 3 Angaben, 4 alles, was die Seiten benutzen
        let first = 5 + 2 * self.pages.len();
        let faces: Vec<usize> = (0..self.faces.len()).map(|i| first + i * face::OBJECTS).collect();
        let first = first + self.faces.len() * face::OBJECTS;
        let pictures: Vec<usize> = (0..self.pictures.len()).map(|i| first + 2 * i).collect();
        file.add("<< /Type /Catalog /Pages 2 0 R >>");
        let kids: String = (0..self.pages.len()).map(|i| format!("{} 0 R ", 5 + 2 * i)).collect();
        file.add(&format!("<< /Type /Pages /Count {} /Kids [{kids}] >>", self.pages.len()));
        file.add(&format!("<< /Title {} /Producer (NyuOS) >>", text(&self.title)));
        let mut list = String::from("<< /Font <<");
        faces.iter().enumerate().for_each(|(i, object)| _ = write!(list, " /F{i} {object} 0 R"));
        list.push_str(" >> /XObject <<");
        pictures.iter().enumerate().for_each(|(i, object)| _ = write!(list, " /I{i} {object} 0 R"));
        list.push_str(" >> /ExtGState <<");
        for ((mix, opacity), i) in &self.mixes {
            let mix = match mix {
                Mix::Cover => "Normal",
                Mix::Multiply => "Multiply",
                Mix::Screen => "Screen",
                Mix::Difference => "Difference",
            };
            _ = write!(list, " /G{i} << /BM /{mix} /ca {0} /CA {0} >>", Number(f32::from(*opacity) / 255.0));
        }
        list.push_str(" >> >>");
        file.add(&list);
        for (i, page) in self.pages.iter().enumerate() {
            file.add(&format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources 4 0 R /Contents {} 0 R >>", Number(page.size.0), Number(page.size.1), 6 + 2 * i));
            file.stream("", &page.content);
        }
        for (face, object) in self.faces.iter().zip(faces) {
            face.write(&mut file, object);
        }
        for (picture, object) in self.pictures.iter().zip(pictures) {
            let head = |space: &str| format!("/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /{space} /BitsPerComponent 8", picture.size.0, picture.size.1);
            let mask = if picture.alpha.is_some() { format!(" /SMask {} 0 R", object + 1) } else { String::new() };
            file.stream(&(head("DeviceRGB") + &mask), &picture.colors);
            match &picture.alpha {
                Some(alpha) => file.stream(&head("DeviceGray"), alpha),
                None => file.add("null"),
            }
        }
        file.finish()
    }
}

struct File {
    data: Vec<u8>,
    places: Vec<usize>,
}
impl File {
    fn begin(&mut self) {
        self.places.push(self.data.len());
        self.data.extend(format!("{} 0 obj\n", self.places.len()).bytes());
    }
    fn add(&mut self, content: &str) {
        self.begin();
        self.data.extend(content.bytes());
        self.data.extend(b"\nendobj\n");
    }
    /// `data` ist schon gepackt.
    fn stream(&mut self, head: &str, data: &[u8]) {
        self.begin();
        self.data.extend(format!("<< {head} /Filter /FlateDecode /Length {} >>\nstream\n", data.len()).bytes());
        self.data.extend(data);
        self.data.extend(b"\nendstream\nendobj\n");
    }
    fn finish(mut self) -> Vec<u8> {
        let (start, count) = (self.data.len(), self.places.len() + 1);
        self.data.extend(format!("xref\n0 {count}\n0000000000 65535 f \n").bytes());
        for place in &self.places {
            self.data.extend(format!("{place:010} 00000 n \n").bytes());
        }
        self.data.extend(format!("trailer\n<< /Size {count} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{start}\n%%EOF\n").bytes());
        self.data
    }
}

/// Zahl mit höchstens drei Stellen hinter dem Komma, denn „1e-5“ versteht PDF nicht.
struct Number(f32);
impl core::fmt::Display for Number {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        // Bei kleinen Zahlen, vor allem in der Umrechnung am Anfang der Seite, zählt mehr davon.
        let digits = if self.0.abs() < 1.0 { 6 } else { 3 };
        let text = format!("{:.digits$}", if self.0.is_finite() { self.0.clamp(-1e7, 1e7) } else { 0.0 });
        let text = text.trim_end_matches('0').trim_end_matches('.');
        f.write_str(if matches!(text, "-0" | "") { "0" } else { text })
    }
}
/// Text als Wert: UTF-16 mit Kennung, als Hexzahlen. So kann nichts darin die Datei durcheinanderbringen.
fn text(value: &str) -> String {
    value.encode_utf16().take(1000).fold(String::from("<feff"), |mut all, unit| {
        _ = write!(all, "{unit:04x}");
        all
    }) + ">"
}
/// Packt nach RFC 1950.
fn pack(data: &[u8]) -> Vec<u8> {
    let mut packer = Deflate::default();
    packer.out = vec![0x78, 0x9c];
    let last = data.len().saturating_sub(1) / BLOCK;
    if data.is_empty() {
        packer.add(&[], true);
    }
    data.chunks(BLOCK).enumerate().for_each(|(i, part)| packer.add(part, i == last));
    let mut all = packer.out;
    let (mut a, mut b) = (1u32, 0u32);
    for part in data.chunks(5000) {
        for &byte in part {
            a += u32::from(byte);
            b += a;
        }
        (a, b) = (a % 65521, b % 65521);
    }
    all.extend((b << 16 | a).to_be_bytes());
    all
}
