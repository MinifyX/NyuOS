// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Fläche und was darauf liegt. Gespeichert wird sie als Markdown, das man auch in jedem Editor lesen kann. Wo etwas liegt, steht
//! davor in einer Zeile, die Markdown nicht zeigt:
//!
//! ```text
//! # Zimmer umbauen
//! <!-- fläche #2a9db0 1 -->
//!
//! <!-- zettel 3 72 118 226 #f2c53d -->
//! Schreibtisch ans Fenster
//! Tageslicht von links
//!
//! <!-- aufgaben 8 752 116 300 -->
//! ### Vor dem Umbau
//! - [x] Wand ausmessen
//! - [ ] Kabel sortieren @2026-12-31
//!
//! <!-- linien 3-8 -->
//! ```
use crate::{date::{self, Day}, ICON, PAINTS};
use alloc::{format, string::String, vec, vec::Vec};
use core::fmt::Write;
use grafik::Color;

pub type Place = (i32, i32);
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub text: String,
    pub done: bool,
    pub day: Option<Day>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Note(String),
    List(String, Vec<Task>),
    /// Ein Bereich mit Namen, der mitnimmt, was darin liegt
    Area(String),
    /// Name und Datei im Ordner der Flächen
    Picture(String, String),
    /// Name, Datei und Größe in Byte
    File(String, String, u64),
    /// Linien ab der Ecke des Elements
    Drawing(Vec<Vec<Place>>),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub wide: i32,
    /// 0: So hoch wie der Inhalt. Beim Bild ohne den Rand
    pub high: i32,
    pub color: Color,
    pub kind: Kind,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub name: String,
    /// Name der Datei ohne Endung
    pub file: String,
    pub color: Color,
    pub order: i32,
    /// Spätere liegen weiter oben.
    pub items: Vec<Item>,
    pub links: Vec<(u32, u32)>,
}
/// Mehr nimmt eine Fläche nicht auf, damit eine kaputte Datei nichts aufhält.
const MOST: usize = 5000;
const FAR: i32 = 200_000;

fn color(text: &str) -> Option<Color> {
    text.strip_prefix('#').filter(|text| text.len() == 6).and_then(|text| Color::from_str_radix(text, 16).ok())
}
/// Eine Zeile bleibt eine Zeile.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn link(line: &str) -> Option<(String, String)> {
    let (name, rest) = line.trim_start_matches('!').strip_prefix('[')?.split_once("](")?;
    let file = rest.strip_suffix(')')?;
    let file = file.strip_prefix('<').and_then(|file| file.strip_suffix('>')).unwrap_or(file);
    // Nur Dateien neben der Fläche, sonst zeigte eine fremde Fläche irgendwohin.
    let good = !file.contains("..") && !file.contains([':', '\\']) && !file.starts_with('/');
    good.then(|| (name.into(), file.into()))
}
impl Task {
    fn read(line: &str) -> Option<Task> {
        let rest = line.trim_start().strip_prefix("- [")?;
        let (mark, text) = rest.split_once(']')?;
        let text = text.trim();
        let (text, day) = match text.rsplit_once('@').map(|(text, day)| (text, date::read(day))) {
            Some((text, Some(day))) => (text.trim_end(), Some(day)),
            _ => (text, None),
        };
        Some(Task { text: text.into(), done: matches!(mark, "x" | "X"), day })
    }
}
impl Board {
    pub fn new(name: &str, color: Color) -> Self {
        Board { name: name.into(), file: String::new(), color, order: 0, items: vec![], links: vec![] }
    }
    pub fn find(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }
    pub fn find_mut(&mut self, id: u32) -> Option<&mut Item> {
        self.items.iter_mut().find(|item| item.id == id)
    }
    pub fn add(&mut self, item: Item) -> u32 {
        let id = self.items.iter().map(|item| item.id).max().unwrap_or(0) + 1;
        self.items.push(Item { id, ..item });
        id
    }
    pub fn remove(&mut self, id: u32) {
        self.items.retain(|item| item.id != id);
        self.links.retain(|link| link.0 != id && link.1 != id);
    }
    /// Verbindet zwei oder löst sie wieder.
    pub fn join(&mut self, a: u32, b: u32) {
        let before = self.links.len();
        self.links.retain(|&link| link != (a, b) && link != (b, a));
        if self.links.len() == before {
            self.links.push((a, b));
        }
    }
    pub fn write(&self) -> String {
        let mut out = format!("# {}\n<!-- fläche #{:06x} {} -->\n", flat(&self.name), self.color, self.order);
        for item in &self.items {
            let name = match item.kind {
                Kind::Note(_) => "zettel",
                Kind::List(..) => "aufgaben",
                Kind::Area(_) => "bereich",
                Kind::Picture(..) => "bild",
                Kind::File(..) => "datei",
                Kind::Drawing(_) => "zeichnung",
            };
            _ = write!(out, "\n<!-- {name} {} {} {} {}", item.id, item.x, item.y, item.wide);
            if item.high > 0 {
                _ = write!(out, "x{}", item.high);
            }
            _ = write!(out, " #{:06x}", item.color);
            match &item.kind {
                Kind::Note(text) => {
                    out += " -->\n";
                    for line in text.trim_end().split('\n') {
                        // So sieht nichts im Text aus wie eine Zeile von uns.
                        _ = writeln!(out, "{}{line}", if line.starts_with("<!--") || line.starts_with('\\') { "\\" } else { "" });
                    }
                }
                Kind::List(name, tasks) => {
                    _ = write!(out, " -->\n### {}\n", flat(name));
                    for task in tasks {
                        _ = write!(out, "- [{}] {}", if task.done { 'x' } else { ' ' }, flat(&task.text));
                        if let Some(day) = task.day {
                            _ = write!(out, " @{}", date::write(day));
                        }
                        out.push('\n');
                    }
                }
                Kind::Area(name) => _ = write!(out, " -->\n## {}\n", flat(name)),
                Kind::Picture(name, file) => _ = write!(out, " -->\n![{}](<{file}>)\n", flat(name)),
                Kind::File(name, file, size) => _ = write!(out, " {size} -->\n[{}](<{file}>)\n", flat(name)),
                Kind::Drawing(lines) => {
                    for line in lines {
                        out += " |";
                        line.iter().for_each(|point| _ = write!(out, " {},{}", point.0, point.1));
                    }
                    out += " -->\n";
                }
            }
        }
        if !self.links.is_empty() {
            out += "\n<!-- linien";
            self.links.iter().for_each(|link| _ = write!(out, " {}-{}", link.0, link.1));
            out += " -->\n";
        }
        out
    }
    /// Liest auch, was jemand von Hand geändert hat. Text ohne unsere Zeilen wird ein Zettel.
    pub fn read(file: &str, text: &str) -> Board {
        let mut board = Board { file: file.into(), order: i32::MAX, ..Board::new(file, ICON) };
        let mut now: Option<(Item, String)> = None;
        let mut loose = String::new();
        let mut named = false;
        for line in text.trim_start_matches('\u{feff}').lines() {
            let mark = line.strip_prefix("<!--").and_then(|line| line.trim_end().strip_suffix("-->"));
            let Some(mark) = mark else {
                match &mut now {
                    Some((_, text)) => *text += line,
                    None => match line.strip_prefix("# ").filter(|_| !named) {
                        Some(name) => {
                            (board.name, named) = (flat(name), true);
                            continue;
                        }
                        None => loose += line,
                    },
                }
                now.as_mut().map_or(&mut loose, |now| &mut now.1).push('\n');
                continue;
            };
            let mut words = mark.split_whitespace();
            match words.next() {
                Some("fläche") => {
                    board.color = words.next().and_then(color).unwrap_or(ICON);
                    board.order = words.next().and_then(|word| word.parse().ok()).unwrap_or(i32::MAX);
                }
                Some("linien") => board.links = words.filter_map(|word| word.split_once('-')).filter_map(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).take(MOST).collect(),
                Some(kind) => {
                    if let Some((item, text)) = now.take() {
                        board.take(item, &text);
                    }
                    now = Item::read(kind, words).map(|item| (item, String::new()));
                }
                None => {}
            }
        }
        if let Some((item, text)) = now {
            board.take(item, &text);
        }
        if !loose.trim().is_empty() {
            let item = Item { id: 0, x: 40, y: 40, wide: 420, high: 0, color: PAINTS[0], kind: Kind::Note(loose.trim().into()) };
            board.add(item);
        }
        let all: Vec<u32> = board.items.iter().map(|item| item.id).collect();
        board.links.retain(|link| link.0 != link.1 && all.contains(&link.0) && all.contains(&link.1));
        board
    }
    /// Legt etwas Gelesenes dazu, `text` stand darunter.
    fn take(&mut self, mut item: Item, text: &str) {
        let text = text.trim_end();
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        let good = match &mut item.kind {
            Kind::Note(note) => {
                *note = text.lines().map(|line| line.strip_prefix('\\').filter(|rest| rest.starts_with("<!--") || rest.starts_with('\\')).unwrap_or(line)).collect::<Vec<_>>().join("\n");
                !note.is_empty()
            }
            Kind::List(name, tasks) => {
                for line in lines.take(MOST) {
                    match Task::read(line) {
                        Some(task) => tasks.push(task),
                        None => if let Some(new) = line.strip_prefix("### ") { *name = new.into() },
                    }
                }
                true
            }
            Kind::Area(name) => {
                *name = lines.next().map_or("", |line| line.trim_start_matches('#').trim()).into();
                item.high > 0
            }
            Kind::Picture(name, file) | Kind::File(name, file, _) => match lines.next().and_then(link) {
                Some(found) => {
                    (*name, *file) = found;
                    true
                }
                None => false,
            },
            Kind::Drawing(lines) => !lines.is_empty(),
        };
        if good && self.items.len() < MOST {
            if item.id == 0 || self.find(item.id).is_some() {
                self.add(item);
            } else {
                self.items.push(item);
            }
        }
    }
}
impl Item {
    fn read<'a>(kind: &str, mut words: impl Iterator<Item = &'a str>) -> Option<Item> {
        let mut number = |least: i32| Some(words.next()?.parse::<i32>().ok()?.clamp(least, FAR));
        let (id, x, y) = (number(0)? as u32, number(-FAR)?, number(-FAR)?);
        let size = words.next()?;
        let (wide, high) = size.split_once('x').unwrap_or((size, "0"));
        let (wide, high) = (wide.parse::<i32>().ok()?.clamp(8, FAR), high.parse::<i32>().ok()?.clamp(0, FAR));
        let color = words.next().and_then(color).unwrap_or(PAINTS[0]);
        let kind = match kind {
            "zettel" => Kind::Note(String::new()),
            "aufgaben" => Kind::List(String::new(), vec![]),
            "bereich" => Kind::Area(String::new()),
            "bild" => Kind::Picture(String::new(), String::new()),
            "datei" => Kind::File(String::new(), String::new(), words.next().and_then(|word| word.parse().ok()).unwrap_or(0)),
            "zeichnung" => {
                let mut lines: Vec<Vec<Place>> = vec![];
                for word in words {
                    if word == "|" {
                        lines.push(vec![]);
                    } else if let (Some(line), Some((x, y))) = (lines.last_mut(), word.split_once(',')) {
                        line.push((x.parse::<i32>().ok()?.clamp(-FAR, FAR), y.parse::<i32>().ok()?.clamp(-FAR, FAR)));
                    }
                }
                lines.retain(|line| !line.is_empty());
                Kind::Drawing(lines)
            }
            _ => return None,
        };
        Some(Item { id, x, y, wide, high, color, kind })
    }
    /// Alles darin, was man lesen kann
    pub fn text(&self) -> String {
        match &self.kind {
            Kind::Note(text) => text.clone(),
            Kind::List(name, tasks) => {
                let mut out = name.clone();
                tasks.iter().for_each(|task| _ = write!(out, "\n- [{}] {}", if task.done { 'x' } else { ' ' }, task.text));
                out
            }
            Kind::Area(name) | Kind::Picture(name, _) | Kind::File(name, ..) => name.clone(),
            Kind::Drawing(_) => String::new(),
        }
    }
    /// `wanted` ist klein geschrieben.
    pub fn has(&self, wanted: &str) -> bool {
        self.text().to_lowercase().contains(wanted)
    }
}
/// Der Eingang ist eine Liste, ein Eintrag mit mehreren Zeilen ist eingerückt.
pub fn write_inbox(all: &[String]) -> String {
    let mut out = String::from("# Eingang\n\n");
    for text in all {
        for (at, line) in text.trim_end().split('\n').enumerate() {
            _ = writeln!(out, "{}{line}", if at == 0 { "- " } else { "  " });
        }
    }
    out
}
pub fn read_inbox(text: &str) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for line in text.trim_start_matches('\u{feff}').lines().filter(|line| !line.starts_with("# ")) {
        match (line.strip_prefix("- "), all.last_mut()) {
            (Some(new), _) => all.push(new.into()),
            (None, Some(last)) if !line.trim().is_empty() => {
                last.push('\n');
                *last += line.strip_prefix("  ").unwrap_or(line);
            }
            _ => {}
        }
    }
    all.retain(|text| !text.trim().is_empty());
    all
}
/// Ein Name, den jedes Dateisystem nimmt und den es noch nicht gibt
pub fn file_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).take(60).collect();
    let clean = flat(&clean);
    let clean = clean.trim_matches(['.', ' ']);
    // Namen, die unter Windows Geräten gehören
    let device = ["con", "prn", "aux", "nul"].iter().any(|one| clean.eq_ignore_ascii_case(one)) || clean.len() == 4 && ["com", "lpt"].iter().any(|one| clean.to_ascii_lowercase().starts_with(one));
    let clean = if clean.is_empty() || device { format!("Fläche {clean}").trim_end().into() } else { String::from(clean) };
    (1..).map(|at| if at == 1 { clean.clone() } else { format!("{clean} {at}") }).find(|name| !taken(name)).unwrap_or(clean)
}
