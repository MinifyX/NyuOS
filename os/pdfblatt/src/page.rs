// SPDX-License-Identifier: GPL-2.0-or-later
//! Führt die Befehle einer Seite aus und malt dabei.
use crate::{color::Space, file::File, font::Font, image::Image, math::*, object::{is_space, Dict, Lexer, Object, Stream}, raster::*, shade::Shade};
use alloc::{borrow::ToOwned, collections::{BTreeMap, BTreeSet}, rc::Rc, string::String, vec::Vec};

/// So tief dürfen Formen, Muster und Schriften ineinander stecken.
const DEEP: u32 = 12;

#[derive(Clone)]
struct Ink {
    space: Space,
    values: Vec<f32>,
    pattern: Option<String>,
    color: u32,
}
impl Ink {
    fn black() -> Ink {
        Ink { space: Space::Gray, values: alloc::vec![0.0], pattern: None, color: 0 }
    }
    fn of(space: Space, values: Vec<f32>) -> Ink {
        Ink { color: space.color(&values), space, values, pattern: None }
    }
}
#[derive(Clone)]
struct State {
    matrix: Matrix,
    clip: Clip,
    fill: Ink,
    line: Ink,
    wide: f32,
    cap: u8,
    join: u8,
    miter: f32,
    dash: (Vec<f32>, f32),
    alpha: (f32, f32),
    blend: Blend,
    soft: Option<Rc<Mask>>,
    font: Option<Rc<Font>>,
    size: f32,
    /// Zwischen Zeichen, zwischen Wörtern, Breite, Zeilenabstand, Höhe über der Linie
    gap: f32,
    word: f32,
    across: f32,
    leading: f32,
    rise: f32,
    mode: i64,
}
pub struct Painter<'a, 'b> {
    file: &'a File<'b>,
    pub sheet: Sheet,

    state: State,
    /// Zu jedem Muster zählt der Raum, in dem die Seite oder Form begann.
    ground: Matrix,
    go: &'a mut dyn FnMut() -> bool,
    pub cut: bool,
    fonts: BTreeMap<u32, Rc<Font>>,
    images: BTreeMap<u32, Rc<Image>>,
    /// Ebenen, die ausgeschaltet sind
    hidden: BTreeSet<u32>,
    deep: u32,
    steps: u32,
}

fn corners([left, bottom, right, top]: [f32; 4], matrix: &Matrix) -> [Point; 4] {
    [(left, bottom), (right, bottom), (right, top), (left, top)].map(|point| matrix.to(point))
}
impl<'a, 'b> Painter<'a, 'b> {
    pub fn new(file: &'a File<'b>, width: i32, height: i32, base: Matrix, go: &'a mut dyn FnMut() -> bool) -> Self {
        let sheet = Sheet::new(width, height, u32::MAX);
        let state = State {
            matrix: base, clip: Clip::new(sheet.area()), fill: Ink::black(), line: Ink::black(), wide: 1.0, cap: 0, join: 0, miter: 10.0, dash: (Vec::new(), 0.0), alpha: (1.0, 1.0),
            blend: Blend::Normal, soft: None, font: None, size: 1.0, gap: 0.0, word: 0.0, across: 1.0, leading: 0.0, rise: 0.0, mode: 0,
        };
        let mut hidden = BTreeSet::new();
        let root = file.of(&file.trailer, "Root");
        let layers = root.dict().map(|root| file.of(root, "OCProperties")).unwrap_or_default();
        if let Some(usual) = layers.dict().map(|all| file.of(all, "D")) {
            let off = usual.dict().map(|usual| file.of(usual, "OFF")).unwrap_or_default();
            hidden.extend(off.list().unwrap_or(&[]).iter().filter_map(|one| if let Object::Ref(number) = one { Some(*number) } else { None }));
        }
        Painter { file, sheet, state, ground: base, go, cut: false, fonts: BTreeMap::new(), images: BTreeMap::new(), hidden, deep: 0, steps: 0 }
    }
    pub fn page(&mut self, page: &Dict) {
        let file = self.file;
        let mut code = Vec::new();
        let content = file.of(page, "Contents");
        for one in content.list().unwrap_or(core::slice::from_ref(&content)) {
            if let Object::Stream(stream) = file.get(one) {
                code.extend(file.content(&stream).0);
                code.push(b'\n');
            }
        }
        let resources = file.of(page, "Resources");
        let start = self.state.clone();
        self.run(&code, resources.dict().unwrap_or(&Dict::new()));
        for note in file.of(page, "Annots").list().unwrap_or(&[]).iter().take(5000) {
            self.state = start.clone();
            self.note(&file.get(note));
        }
    }
    /// Notizen, Stempel und Felder von Formularen, so wie die Datei sie zeigt
    fn note(&mut self, note: &Object) -> Option<()> {
        let file = self.file;
        let note = note.dict()?;
        if file.of(note, "F").whole().unwrap_or(0) & (2 | 32) != 0 || file.of(note, "Subtype").name() == Some("Popup") || self.is_hidden(note.get("OC")) {
            return None;
        }
        let look = file.of(note, "AP");
        let mut normal = file.of(look.dict()?, "N");
        if let Object::Dict(states) = &normal {
            normal = file.of(states, file.of(note, "AS").name()?);
        }
        let Object::Stream(form) = normal else { return None };
        let sides = *file.numbers_of(note, "Rect").first_chunk::<4>()?;
        let bounds = *file.numbers_of(&form.dict, "BBox").first_chunk::<4>()?;
        let own = Matrix::of(&file.numbers_of(&form.dict, "Matrix")).unwrap_or(Matrix::ONE);
        let [left, bottom, right, top] = around(&corners(bounds, &own));
        let target = around(&[(sides[0], sides[1]), (sides[2], sides[3])]);
        let share = |real: f32, wanted: f32| if real > 0.0 { wanted / real } else { 1.0 };
        let (x, y) = (share(right - left, target[2] - target[0]), share(top - bottom, target[3] - target[1]));
        self.state.matrix = Matrix([x, 0.0, 0.0, y, target[0] - left * x, target[1] - bottom * y]).then(self.state.matrix);
        self.form(&form, &Dict::new());
        Some(())
    }
    fn is_hidden(&self, layer: Option<&Object>) -> bool {
        let Some(layer) = layer else { return false };
        if let Object::Ref(number) = layer {
            if self.hidden.contains(number) {
                return true;
            }
        }
        // Eine Gruppe von Ebenen: Zu sehen, wenn eine davon an ist.
        let object = self.file.get(layer);
        let Some(inner) = object.dict().and_then(|dict| dict.get("OCGs")) else { return false };
        match inner {
            Object::Ref(number) if self.hidden.contains(number) => true,
            _ => {
                let all = self.file.get(inner);
                all.list().is_some_and(|all| !all.is_empty() && all.iter().all(|one| matches!(one, Object::Ref(number) if self.hidden.contains(number))))
            }
        }
    }

    fn run(&mut self, code: &[u8], resources: &Dict) {
        if self.deep >= DEEP {
            return;
        }
        self.deep += 1;
        let file = self.file;
        let section = |name: &str| file.of(resources, name);
        let find = |list: &str, name: &str| section(list).dict().and_then(|all| all.get(name)).cloned();
        let mut lexer = Lexer::new(code, 0);
        let mut args: Vec<Object> = Vec::new();
        let mut kept: Vec<State> = Vec::new();
        // Der Umriss entsteht gleich in Punkten des Bilds. Danach gilt vielleicht ein Ausschnitt.
        let (mut path, mut cut): (Path, Option<bool>) = (Path::default(), None);
        let mut here = (0.0, 0.0);
        let (mut text, mut line) = (Matrix::ONE, Matrix::ONE);
        let mut letters: Option<Path> = None;
        // Zu jedem offenen Abschnitt, ob er zu sehen ist
        let mut marks: Vec<bool> = Vec::new();
        while let Some(next) = lexer.next_plain() {
            let Object::Word(word) = next else {
                if args.len() < 4096 {
                    args.push(next);
                }
                continue;
            };
            self.steps += 1;
            if self.steps % 64 == 0 && !(self.go)() {
                self.cut = true;
            }
            if self.cut {
                break;
            }
            let n = |i: usize| args.get(i).and_then(Object::number).unwrap_or(0.0);
            let numbers = || args.iter().filter_map(Object::number).collect::<Vec<f32>>();
            let name = || args.last().and_then(Object::name);
            let seen = marks.iter().all(|mark| *mark);
            let matrix = self.state.matrix;
            match word.as_str() {
                "q" => if kept.len() < 1000 {
                    kept.push(self.state.clone());
                },
                "Q" => if let Some(old) = kept.pop() {
                    self.state = old;
                },
                "cm" => if let Some(own) = Matrix::of(&numbers()) {
                    self.state.matrix = own.then(matrix);
                },
                "w" => self.state.wide = n(0).abs(),
                "J" => self.state.cap = n(0) as u8,
                "j" => self.state.join = n(0) as u8,
                "M" => self.state.miter = n(0),
                "d" => self.state.dash = (args.first().map(|one| file.numbers(one)).unwrap_or_default(), n(1)),
                "gs" => if let Some(own) = name().and_then(|name| find("ExtGState", name)) {
                    self.settings(&file.get(&own), resources);
                },
                // ---- Umrisse ----
                "m" => {
                    here = (n(0), n(1));
                    path.go(matrix.to(here));
                }
                "l" => {
                    here = (n(0), n(1));
                    path.line(matrix.to(here));
                }
                "c" | "v" | "y" => {
                    let (a, b, end) = match word.as_str() {
                        "c" => ((n(0), n(1)), (n(2), n(3)), (n(4), n(5))),
                        "v" => (here, (n(0), n(1)), (n(2), n(3))),
                        _ => ((n(0), n(1)), (n(2), n(3)), (n(2), n(3))),
                    };
                    here = end;
                    path.curve(matrix.to(a), matrix.to(b), matrix.to(end));
                }
                "h" => path.close(),
                "re" => {
                    let (x, y, wide, high) = (n(0), n(1), n(2), n(3));
                    here = (x, y);
                    path.polygon(&corners([x, y, x + wide, y + high], &matrix));
                }
                "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "n" => {
                    if matches!(word.as_str(), "s" | "b" | "b*") {
                        path.close();
                    }
                    if seen && !path.is_empty() {
                        if matches!(word.as_str(), "f" | "F" | "f*" | "B" | "B*" | "b" | "b*") {
                            self.fill(&path, word.ends_with('*'), resources);
                        }
                        if matches!(word.as_str(), "S" | "s" | "B" | "B*" | "b" | "b*") {
                            self.stroke(&path, resources);
                        }
                    }
                    if let Some(even) = cut.take() {
                        self.state.clip.meet(&path, even);
                    }
                    path = Path::default();
                }
                "W" => cut = Some(false),
                "W*" => cut = Some(true),
                // ---- Farben ----
                "g" | "rg" | "k" | "G" | "RG" | "K" => {
                    let space = match word.as_str() { "g" | "G" => Space::Gray, "rg" | "RG" => Space::Rgb, _ => Space::Ink };
                    let ink = Ink::of(space, numbers());
                    if word.starts_with(|c: char| c.is_lowercase()) { self.state.fill = ink } else { self.state.line = ink }
                }
                "cs" | "CS" => if let Some(space) = args.last().and_then(|one| Space::load(file, one, Some(resources), 0)) {
                    let values = space.first();
                    let ink = Ink::of(space, values);
                    if word == "cs" { self.state.fill = ink } else { self.state.line = ink }
                },
                "sc" | "scn" | "SC" | "SCN" => {
                    let ink = if word.starts_with('s') { &mut self.state.fill } else { &mut self.state.line };
                    let mut new = Ink::of(ink.space.clone(), numbers());
                    new.pattern = args.last().and_then(Object::name).map(ToOwned::to_owned);
                    *ink = new;
                }
                "sh" => if let Some(shade) = name().and_then(|name| find("Shading", name)).filter(|_| seen).and_then(|one| Shade::load(file, &one, Some(resources))) {
                    let mut shade = shade;
                    let mut path = Path::default();
                    let area = self.sheet.area();
                    path.polygon(&corners([0.0, 0.0, area.right as f32, area.bottom as f32], &Matrix::ONE));
                    // Ein eigener Hintergrund gilt nur für Muster.
                    shade.back = None;
                    self.pour(&path, false, &shade, &matrix, self.state.alpha.0);
                },
                // ---- Text ----
                "BT" => (text, line) = (Matrix::ONE, Matrix::ONE),
                "ET" => if let Some(path) = letters.take() {
                    self.state.clip.meet(&path, false);
                },
                "Tc" => self.state.gap = n(0),
                "Tw" => self.state.word = n(0),
                "Tz" => self.state.across = n(0) / 100.0,
                "TL" => self.state.leading = n(0),
                "Ts" => self.state.rise = n(0),
                "Tr" => self.state.mode = n(0) as i64,
                "Tf" => {
                    self.state.size = n(1);
                    if let Some(own) = args.first().and_then(Object::name).and_then(|name| find("Font", name)) {
                        self.state.font = self.font(&own);
                    }
                }
                "Td" | "TD" | "T*" => {
                    if word == "TD" {
                        self.state.leading = -n(1);
                    }
                    let by = if word == "T*" { (0.0, -self.state.leading) } else { (n(0), n(1)) };
                    line = Matrix([1.0, 0.0, 0.0, 1.0, by.0, by.1]).then(line);
                    text = line;
                }
                "Tm" => if let Some(own) = Matrix::of(&numbers()) {
                    (text, line) = (own, own);
                },
                "Tj" | "TJ" | "'" | "\"" => {
                    if word == "\"" {
                        (self.state.word, self.state.gap) = (n(0), n(1));
                    }
                    if word == "'" || word == "\"" {
                        line = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, -self.state.leading]).then(line);
                        text = line;
                    }
                    match args.last() {
                        Some(Object::List(all)) => for one in all.iter() {
                            match one {
                                Object::Text(bytes) => self.write(bytes, &mut text, &mut letters, seen, resources),
                                Object::Number(back) => {
                                    let by = -*back as f32 / 1000.0 * self.state.size;
                                    let upright = self.state.font.as_ref().is_some_and(|font| font.is_upright());
                                    let by = if upright { (0.0, by) } else { (by * self.state.across, 0.0) };
                                    text = Matrix([1.0, 0.0, 0.0, 1.0, by.0, by.1]).then(text);
                                }
                                _ => {}
                            }
                        },
                        Some(Object::Text(bytes)) => self.write(bytes, &mut text, &mut letters, seen, resources),
                        _ => {}
                    }
                }
                // Ein Zeichen ohne eigene Farbe: Ab hier ändern Farbbefehle nichts, das kommt aber kaum vor.
                "d0" | "d1" => {}
                // ---- Bilder und Formen ----
                "Do" => if let Some(own) = name().and_then(|name| find("XObject", name)).filter(|_| seen) {
                    if let Object::Stream(stream) = file.get(&own) {
                        if !self.is_hidden(stream.dict.get("OC")) {
                            match file.of(&stream.dict, "Subtype").name() {
                                Some("Image") => self.image(&stream, resources),
                                Some("Form") => {
                                    let state = self.state.clone();
                                    self.form(&stream, resources);
                                    self.state = state;
                                }
                                _ => {}
                            }
                        }
                    }
                },
                "BI" => {
                    let mut dict = Dict::new();
                    loop {
                        match lexer.next_plain() {
                            Some(Object::Name(name)) => _ = dict.insert(name, lexer.next_plain().unwrap_or_default()),
                            Some(Object::Word(word)) if word == "ID" => break,
                            None => break,
                            _ => {}
                        }
                    }
                    let from = (lexer.at + 1).min(code.len());
                    let to = end_of_image(code, from, self.length(&dict, resources));
                    let wanted = self.wanted();
                    if let Some(image) = Image::inline(file, &dict, code[from..to].to_vec(), Some(resources), wanted).filter(|_| seen) {
                        self.put(&image, resources);
                    }
                    lexer.at = to;
                    while lexer.peek().is_some_and(is_space) {
                        lexer.at += 1;
                    }
                    lexer.at += if code[lexer.at.min(code.len())..].starts_with(b"EI") { 2 } else { 0 };
                }
                "BMC" => marks.push(true),
                "BDC" => {
                    let layer = args.first().and_then(Object::name) == Some("OC");
                    let own = args.get(1).and_then(Object::name).filter(|_| layer).and_then(|name| find("Properties", name));
                    marks.push(!self.is_hidden(own.as_ref()));
                }
                "EMC" => _ = marks.pop(),
                _ => {}
            }
            args.clear();
        }
        if let Some(first) = kept.into_iter().next() {
            self.state = first;
        }
        self.deep -= 1;
    }
    /// So viele Bytes hat ein Bild mitten in der Seite, wenn es nicht gepackt ist.
    fn length(&self, dict: &Dict, resources: &Dict) -> Option<usize> {
        let get = |long: &str, short: &str| dict.get(long).or_else(|| dict.get(short));
        if get("Filter", "F").is_some() {
            return None;
        }
        let whole = |long, short| get(long, short).and_then(Object::whole).and_then(|value| usize::try_from(value).ok());
        let stencil = get("ImageMask", "IM") == Some(&Object::Bool(true));
        let parts = if stencil { 1 } else { get("ColorSpace", "CS").and_then(|one| Space::load(self.file, one, Some(resources), 0)).map_or(1, |space| space.parts()) };
        let bits = if stencil { 1 } else { whole("BitsPerComponent", "BPC")? };
        whole("Width", "W")?.checked_mul(parts * bits)?.div_ceil(8).checked_mul(whole("Height", "H")?)
    }
    fn font(&mut self, object: &Object) -> Option<Rc<Font>> {
        if let Object::Ref(number) = object {
            if let Some(known) = self.fonts.get(number) {
                return Some(known.clone());
            }
        }
        let font = Rc::new(Font::load(self.file, self.file.get(object).dict()?));
        if let Object::Ref(number) = object {
            self.fonts.insert(*number, font.clone());
        }
        Some(font)
    }
    /// Ein Verzeichnis `ExtGState`
    fn settings(&mut self, own: &Object, resources: &Dict) {
        let file = self.file;
        let Some(own) = own.dict() else { return };
        for (name, value) in own {
            let value = file.get(value);
            let number = value.number();
            match (name.as_str(), number) {
                ("LW", Some(value)) => self.state.wide = value.abs(),
                ("LC", Some(value)) => self.state.cap = value as u8,
                ("LJ", Some(value)) => self.state.join = value as u8,
                ("ML", Some(value)) => self.state.miter = value,
                ("ca", Some(value)) => self.state.alpha.0 = value,
                ("CA", Some(value)) => self.state.alpha.1 = value,
                ("D", _) => if let Some([parts, start]) = value.list().and_then(|all| all.first_chunk()) {
                    self.state.dash = (file.numbers(parts), file.get(start).number().unwrap_or(0.0));
                },
                ("Font", _) => if let Some([font, size]) = value.list().and_then(|all| all.first_chunk()) {
                    self.state.font = self.font(font);
                    self.state.size = file.get(size).number().unwrap_or(1.0);
                },
                ("BM", _) => {
                    let first = value.list().and_then(|all| all.first()).map(|one| file.get(one)).unwrap_or(value.clone());
                    self.state.blend = first.name().map_or(Blend::Normal, Blend::named);
                }
                ("SMask", _) => self.state.soft = value.dict().and_then(|mask| self.soft(mask, resources)).map(Rc::new),
                _ => {}
            }
        }
    }
    /// Zeichnet eine Form für sich und nimmt ihre Helligkeit oder Deckung als Maske.
    fn soft(&mut self, mask: &Dict, resources: &Dict) -> Option<Mask> {
        let file = self.file;
        let Object::Stream(form) = file.of(mask, "G") else { return None };
        let bright = file.of(mask, "S").name() == Some("Luminosity");
        let group = file.of(&form.dict, "Group");
        let space = group.dict().and_then(|group| Space::load(file, group.get("CS")?, Some(resources), 0)).unwrap_or(Space::Gray);
        let back = if bright {
            let own = file.numbers_of(mask, "BC");
            0xff00_0000 | space.color(&if own.is_empty() { space.first() } else { own })
        } else {
            0
        };
        let sheet = self.aside(back, |painter| painter.form_plain(&form, resources));
        let change = Some(file.of(mask, "TR")).filter(|one| one.dict().is_some()).and_then(|one| crate::function::Function::load(file, &one, 0));
        let table: Vec<u8> = (0..256u32).map(|i| change.as_ref().and_then(|change| change.at(&[i as f32 / 255.0]).first().copied()).map_or(i as u8, |value| (value.clamp(0.0, 1.0) * 255.0) as u8)).collect();
        let cover = sheet.pixels.iter().map(|pixel| {
            let value = if bright { ((pixel >> 16 & 255) * 77 + (pixel >> 8 & 255) * 151 + (pixel & 255) * 28) >> 8 } else { pixel >> 24 };
            table[value as usize]
        }).collect();
        Some(Mask { area: sheet.area(), cover })
    }
    /// Malt auf ein eigenes leeres Blatt, ohne Durchsicht und Maske von außen.
    fn aside(&mut self, back: u32, work: impl FnOnce(&mut Self)) -> Sheet {
        let blank = Sheet::new(self.sheet.width, self.sheet.height, back);
        let below = core::mem::replace(&mut self.sheet, blank);
        let state = self.state.clone();
        let area = self.sheet.area();
        (self.state.alpha, self.state.blend, self.state.soft, self.state.clip) = ((1.0, 1.0), Blend::Normal, None, Clip::new(area));
        work(self);
        self.state = state;
        core::mem::replace(&mut self.sheet, below)
    }
    fn form(&mut self, form: &Rc<Stream>, resources: &Dict) {
        let group = self.file.of(&form.dict, "Group");
        let group = group.dict().is_some_and(|group| self.file.of(group, "S").name() == Some("Transparency"));
        let plain = self.state.alpha.0 >= 1.0 && self.state.blend == Blend::Normal && self.state.soft.is_none();
        if !group || plain {
            return self.form_plain(form, resources);
        }
        // Erst alles zusammen, dann als Ganzes durchsichtig darüber
        let sheet = self.aside(0, |painter| painter.form_plain(form, resources));
        let state = &self.state;
        self.sheet.cover(&sheet, &state.clip, state.soft.as_deref(), state.alpha.0, state.blend);
    }
    fn form_plain(&mut self, form: &Rc<Stream>, resources: &Dict) {
        let file = self.file;
        if let Some(own) = Matrix::of(&file.numbers_of(&form.dict, "Matrix")) {
            self.state.matrix = own.then(self.state.matrix);
        }
        if let Some(&bounds) = file.numbers_of(&form.dict, "BBox").first_chunk::<4>() {
            let mut path = Path::default();
            path.polygon(&corners(bounds, &self.state.matrix));
            self.state.clip.meet(&path, false);
        }
        if self.state.clip.area.is_empty() {
            return;
        }
        let own = file.of(&form.dict, "Resources");
        let ground = core::mem::replace(&mut self.ground, self.state.matrix);
        self.run(&file.content(form).0, own.dict().unwrap_or(resources));
        self.ground = ground;
    }

    // ---- Malen ----

    fn fill(&mut self, path: &Path, even: bool, resources: &Dict) {
        let (ink, alpha) = (self.state.fill.clone(), self.state.alpha.0);
        self.paint(path, even, &ink, alpha, resources);
    }
    fn stroke(&mut self, path: &Path, resources: &Dict) {
        let size = self.state.matrix.size();
        // Auch die feinste Linie ist zu sehen, dann eben blasser.
        let real = self.state.wide * size;
        let pen = Pen { wide: real.max(0.9), cap: self.state.cap, join: self.state.join, miter: self.state.miter };
        let alpha = self.state.alpha.1 * if real > 0.0 { real.clamp(0.35, 0.9) / 0.9 } else { 1.0 };
        let parts: Vec<f32> = self.state.dash.0.iter().map(|part| part * size).collect();
        let line = if parts.is_empty() { stroke(path, &pen) } else { stroke(&dashed(path, &parts, self.state.dash.1 * size), &pen) };
        let ink = self.state.line.clone();
        self.paint(&line, false, &ink, alpha, resources);
    }
    fn paint(&mut self, path: &Path, even: bool, ink: &Ink, alpha: f32, resources: &Dict) {
        if let (Space::Pattern(under), Some(name)) = (&ink.space, &ink.pattern) {
            let list = self.file.of(resources, "Pattern");
            let Some(pattern) = list.dict().and_then(|all| all.get(name)).map(|one| self.file.get(one)) else { return };
            let color = under.as_ref().map(|space| Ink::of((**space).clone(), ink.values.clone()));
            return self.pattern(path, even, &pattern, color, alpha, resources);
        }
        let mask = thin(path).map_or_else(|| fill(path, even, &self.state.clip.area), |path| fill(&path, even, &self.state.clip.area));
        let color = 0xff00_0000 | ink.color;
        self.sheet.paint(&mask, &self.state.clip, self.state.soft.as_deref(), alpha, self.state.blend, |_, _| color);
    }
    /// Füllt mit einem Verlauf.
    fn pour(&mut self, path: &Path, even: bool, shade: &Shade, matrix: &Matrix, alpha: f32) {
        let Some(back) = matrix.back() else { return };
        let mut clip = self.state.clip.clone();
        if let Some(edge) = shade.edge(matrix) {
            clip.meet(&edge, false);
        }
        let mask = fill(path, even, &clip.area);
        self.sheet.paint(&mask, &clip, self.state.soft.as_deref(), alpha, self.state.blend, |x, y| {
            let (x, y) = back.to((x as f32 + 0.5, y as f32 + 0.5));
            shade.at(x, y)
        });
    }
    fn pattern(&mut self, path: &Path, even: bool, pattern: &Object, color: Option<Ink>, alpha: f32, resources: &Dict) {
        let file = self.file;
        let Some(dict) = pattern.dict() else { return };
        let matrix = Matrix::of(&file.numbers_of(dict, "Matrix")).unwrap_or(Matrix::ONE).then(self.ground);
        if file.of(dict, "PatternType").whole() == Some(2) {
            if let Some(shade) = dict.get("Shading").and_then(|one| Shade::load(file, one, Some(resources))) {
                self.pour(path, even, &shade, &matrix, alpha);
            }
            return;
        }
        let Object::Stream(tile) = pattern else { return };
        let Some(&bounds) = file.numbers_of(dict, "BBox").first_chunk::<4>() else { return };
        let step = |name, usual: f32| Some(file.of(dict, name).number().unwrap_or(0.0).abs()).filter(|step| *step > 0.0).unwrap_or(usual.max(1e-3));
        let (across, down) = (step("XStep", bounds[2] - bounds[0]), step("YStep", bounds[3] - bounds[1]));
        let Some(back) = matrix.back() else { return };
        // Eine Kachel, so fein wie sie auf der Seite zu sehen ist, dann überall wiederholt
        let long = |x: f32, y: f32| sqrt(x * x + y * y);
        let [a, b, c, d, ..] = matrix.0;
        let pixels = |size: f32| (ceil(size.min(4096.0)) as i32).clamp(1, 2048);
        let (wide, high) = (pixels(across * long(a, b)), pixels(down * long(c, d)));
        let mask = fill(path, even, &self.state.clip.area);
        if mask.area.is_empty() || wide * high > 1 << 22 {
            return;
        }
        let own = Matrix([wide as f32 / across, 0.0, 0.0, high as f32 / down, -bounds[0] * wide as f32 / across, -bounds[1] * high as f32 / down]);
        let inner = file.of(dict, "Resources");
        let below = core::mem::replace(&mut self.sheet, Sheet::new(wide, high, 0));
        let (state, ground) = (self.state.clone(), self.ground);
        let area = self.sheet.area();
        (self.state.alpha, self.state.blend, self.state.soft, self.state.clip) = ((1.0, 1.0), Blend::Normal, None, Clip::new(area));
        (self.state.fill, self.state.line) = match (color, file.of(dict, "PaintType").whole()) {
            (Some(ink), Some(2)) => (ink.clone(), ink),
            _ => (Ink::black(), Ink::black()),
        };
        let code = file.content(tile).0;
        // Ragt eine Kachel über ihren Schritt hinaus, gehört der Rest in die nächste.
        let more = |size: f32, step: f32| (ceil(size / step - 0.001) as i32 - 1).clamp(0, 3);
        let (extra, below_too) = (more(bounds[2] - bounds[0], across), more(bounds[3] - bounds[1], down));
        for y in -below_too..=0 {
            for x in -extra..=0 {
                self.state.matrix = own.then(Matrix([1.0, 0.0, 0.0, 1.0, (x * wide) as f32, (y * high) as f32]));
                self.ground = self.state.matrix;
                let start = self.state.clone();
                self.run(&code, inner.dict().unwrap_or(resources));
                self.state = start;
            }
        }
        let tile = core::mem::replace(&mut self.sheet, below);
        (self.state, self.ground) = (state, ground);
        self.sheet.paint(&mask, &self.state.clip, self.state.soft.as_deref(), alpha, self.state.blend, |x, y| {
            let (x, y) = own.to(back.to((x as f32 + 0.5, y as f32 + 0.5)));
            let (x, y) = ((floor(x) as i32).rem_euclid(wide), (floor(y) as i32).rem_euclid(high));
            let pixel = tile.pixels[(y * wide + x) as usize];
            let solid = pixel >> 24;
            if solid == 0 || solid == 255 { pixel } else {
                let part = |shift: u32| ((pixel >> shift & 255) * 255 / solid).min(255) << shift;
                solid << 24 | part(16) | part(8) | part(0)
            }
        });
    }
    /// So groß ist ein Bild in der jetzigen Lage zu sehen.
    fn wanted(&self) -> (f32, f32) {
        let [a, b, c, d, ..] = self.state.matrix.0;
        (sqrt(a * a + b * b), sqrt(c * c + d * d))
    }
    fn image(&mut self, stream: &Rc<Stream>, resources: &Dict) {
        let wanted = self.wanted();
        // Dasselbe Bild kommt oft auf jeder Seite, und manche zeichnen es in Streifen.
        let known = self.images.get(&stream.number).filter(|known| stream.number != 0 && (known.width as f32 >= wanted.0 || known.width >= 2000)).cloned();
        let image = match known {
            Some(image) => image,
            None => match Image::load(self.file, stream, Some(resources), wanted) {
                Some(image) => {
                    let image = Rc::new(image);
                    if self.images.len() > 40 {
                        self.images.clear();
                    }
                    self.images.insert(stream.number, image.clone());
                    image
                }
                None => return self.missing(),
            },
        };
        self.put(&image, resources);
    }
    /// Ein Bild, das sich nicht lesen lässt: Eine graue Fläche zeigt, dass dort etwas ist.
    fn missing(&mut self) {
        let mut path = Path::default();
        path.polygon(&corners([0.0, 0.0, 1.0, 1.0], &self.state.matrix));
        let mask = fill(&path, false, &self.state.clip.area);
        self.sheet.paint(&mask, &self.state.clip, None, 1.0, Blend::Normal, |_, _| 0xffe4_e4e9);
    }
    fn put(&mut self, image: &Image, resources: &Dict) {
        let matrix = self.state.matrix;
        let Some(back) = matrix.back() else { return };
        let mut path = Path::default();
        let four = corners([0.0, 0.0, 1.0, 1.0], &matrix);
        let [a, b, c, d, ..] = matrix.0;
        if b == 0.0 && c == 0.0 || a == 0.0 && d == 0.0 {
            // Gerade Bilder füllen ganze Punkte, sonst blieben zwischen Streifen helle Linien.
            let all = around(&four);
            let area = Area::around([all[0] + 0.02, all[1] + 0.02, all[2] - 0.02, all[3] - 0.02]);
            path.polygon(&corners([area.left as f32, area.top as f32, area.right.max(area.left + 1) as f32, area.bottom.max(area.top + 1) as f32], &Matrix::ONE));
        } else {
            path.polygon(&four);
        }
        // Stark vergrößert bleiben kleine Bilder scharf, wie Strichcodes.
        let smooth = self.wanted().0 < 12.0 * image.width as f32 || image.width > 64;
        let place = |x: i32, y: i32| {
            let (x, y) = back.to((x as f32 + 0.5, y as f32 + 0.5));
            (x.clamp(0.0, 1.0), (1.0 - y).clamp(0.0, 1.0))
        };
        if image.stencil && self.state.fill.pattern.is_some() {
            // Mit einem Muster gefüllt: erst die Form als Ausschnitt, dann das Muster
            let whole = fill(&path, false, &self.state.clip.area);
            let area = whole.area;
            let cover = (area.top..area.bottom).flat_map(|y| (area.left..area.right).map(move |x| (x, y))).map(|(x, y)| {
                let (u, v) = place(x, y);
                (image.at(u, v, smooth) >> 24) as u8
            }).collect();
            let kept = self.state.clip.clone();
            self.state.clip.meet_mask(Mask { area, cover });
            self.fill(&path, false, resources);
            self.state.clip = kept;
            return;
        }
        let color = image.stencil.then_some(self.state.fill.color);
        let mask = fill(&path, false, &self.state.clip.area);
        self.sheet.paint(&mask, &self.state.clip, self.state.soft.as_deref(), self.state.alpha.0, self.state.blend, |x, y| {
            let (x, y) = place(x, y);
            let pixel = image.at(x, y, smooth);
            color.map_or(pixel, |color| pixel & 0xff00_0000 | color)
        });
    }
    /// Schreibt Text und rückt weiter.
    fn write(&mut self, bytes: &[u8], text: &mut Matrix, letters: &mut Option<Path>, seen: bool, resources: &Dict) {
        let Some(font) = self.state.font.clone() else { return };
        let (size, across, mode) = (self.state.size, self.state.across, self.state.mode);
        for char in font.chars(bytes) {
            let place = Matrix([size * across, 0.0, 0.0, size, 0.0, self.state.rise]).then(*text).then(self.state.matrix);
            let unit = font.type3.as_ref().map_or(0.001, |own| own.matrix.0[0].abs());
            if let Some(own) = &font.type3 {
                if let Some(Object::Stream(code)) = own.procs.get(&char.code).map(|one| self.file.get(one)).filter(|_| seen && mode != 3) {
                    let (state, ground) = (self.state.clone(), self.ground);
                    self.state.matrix = own.matrix.then(place);
                    self.ground = self.state.matrix;
                    self.state.line = self.state.fill.clone();
                    let inner = own.resources.as_ref().map(|one| self.file.get(one)).unwrap_or_default();
                    self.run(&self.file.content(&code).0, inner.dict().unwrap_or(resources));
                    (self.state, self.ground) = (state, ground);
                }
            } else if mode != 3 || letters.is_some() {
                let shifted = Matrix([1.0, 0.0, 0.0, 1.0, char.shift.0 / 1000.0, char.shift.1 / 1000.0]).then(place);
                // Was ganz außerhalb liegt, braucht niemand auszurechnen.
                let (x, y) = shifted.to((0.0, 0.0));
                let far = 4.0 * size.abs() * self.state.matrix.size() * text.size() + 50.0;
                let area = &self.state.clip.area;
                if x + far > area.left as f32 && x - far < area.right as f32 && y + far > area.top as f32 && y - far < area.bottom as f32 || mode >= 4 {
                    let mut path = Path::default();
                    font.outline(char.code).put(&shifted, &mut path);
                    if !path.is_empty() {
                        if seen && matches!(mode, 0 | 2 | 4 | 6) {
                            self.fill(&path, false, resources);
                        }
                        if seen && matches!(mode, 1 | 2 | 5 | 6) {
                            self.stroke(&path, resources);
                        }
                    }
                    if mode >= 4 {
                        letters.get_or_insert_default().lines.extend(path.lines);
                    }
                }
            }
            let gap = self.state.gap + if char.blank { self.state.word } else { 0.0 };
            let step = char.step * unit * size + gap;
            let by = if font.is_upright() { (0.0, char.step / 1000.0 * size - gap) } else { (step * across, 0.0) };
            *text = Matrix([1.0, 0.0, 0.0, 1.0, by.0, by.1]).then(*text);
        }
    }
}
/// Linien, die jemand als ganz flaches Rechteck malt, werden so breit, dass man sie sieht.
fn thin(path: &Path) -> Option<Path> {
    let [left, top, right, bottom] = path.bounds();
    let (wide, high) = (right - left, bottom - top);
    if wide >= 0.6 && high >= 0.6 || path.lines.len() != 1 || wide.max(high) < 2.0 {
        return None;
    }
    let (x, y) = ((0.6 - wide).max(0.0) / 2.0, (0.6 - high).max(0.0) / 2.0);
    let mut out = Path::default();
    out.polygon(&corners([left - x, top - y, right + x, bottom + y], &Matrix::ONE));
    Some(out)
}
/// Wo die Daten eines Bilds mitten in der Seite aufhören: vor einem alleinstehenden `EI`
fn end_of_image(code: &[u8], from: usize, length: Option<usize>) -> usize {
    let ends = |at: usize| {
        let mut next = at;
        while code.get(next).copied().is_some_and(is_space) {
            next += 1;
        }
        code[next.min(code.len())..].starts_with(b"EI") && code.get(next + 2).is_none_or(|&c| is_space(c))
    };
    if let Some(to) = length.and_then(|length| from.checked_add(length)).filter(|&to| to <= code.len() && ends(to)) {
        return to;
    }
    let mut at = from;
    while at + 2 < code.len() {
        if is_space(code[at]) && code[at + 1] == b'E' && code[at + 2] == b'I' && code.get(at + 3).is_none_or(|&c| is_space(c)) {
            // Danach muss wieder Text stehen, sonst war es Zufall mitten im Bild.
            if code[at + 3..].iter().take(12).all(|&c| (32..127).contains(&c) || is_space(c)) {
                return at;
            }
        }
        at += 1;
    }
    code.len()
}
