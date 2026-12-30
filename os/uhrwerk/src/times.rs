// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeiterfassung: welches Programm wie lange vorn war und wie lange nur offen. Ab Werk ist sie aus. Hier wird nur gerechnet, hinsehen tut
//! der Schreibtisch, und gespeichert wird je Tag für sich.
use crate::{clean, sheet::{Cell, Sheet}, DAY};
use alloc::{format, string::{String, ToString}, vec::Vec};

/// So lange ohne Eingabe ist es eine Pause, in Sekunden. Läuft ein Film, zählt das als Eingabe.
pub const PAUSE: u64 = 5 * 60;
/// Lag so viel zwischen zwei Blicken, hat der PC geschlafen.
const GAP: u64 = 60;
/// Mehr merkt sich ein Tag nicht. Sonst würde das Speichern mit jedem Wechsel länger dauern.
const MOST_BLOCKS: usize = 600;
const MOST_PROGRAMS: usize = 100;
const MOST_TITLES: usize = 200;
const MOST_LISTED: usize = 60;
pub const MOST_PROJECTS: usize = 20;
const LONGEST_PATH: usize = 260;

/// Ein Programm mit seinem Pfad und seinem Namen
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Program {
    pub path: String,
    pub name: String,
}
impl Program {
    pub fn new(path: &str, name: &str) -> Self {
        Program { path: path.chars().filter(|c| !c.is_control()).take(LONGEST_PATH).collect(), name: clean(name) }
    }
    fn is(&self, path: &str) -> bool {
        self.path.eq_ignore_ascii_case(path)
    }
}
/// Was der Benutzer eingestellt hat
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    pub on: bool,
    pub pauses: bool,
    pub titles: bool,
    /// Nur die zweite Liste zählt, sonst alle außer der ersten.
    pub only: bool,
    pub lists: [Vec<Program>; 2],
    pub projects: Vec<String>,
    /// Pfad und Projekt
    pub ties: Vec<(String, String)>,
    /// Von Hand gestartet, das geht vor.
    pub project: Option<String>,
}
impl Rules {
    pub const NEW: Self = Rules { on: false, pauses: true, titles: false, only: false, lists: [Vec::new(), Vec::new()], projects: Vec::new(), ties: Vec::new(), project: None };
    pub fn list(&self) -> &[Program] {
        &self.lists[usize::from(self.only)]
    }
    pub fn counts(&self, path: &str) -> bool {
        self.on && self.list().iter().any(|program| program.is(path)) == self.only
    }
    /// Zu welchem Projekt ein Programm gehört
    pub fn tie(&self, path: &str) -> Option<&str> {
        self.ties.iter().find(|tie| tie.0.eq_ignore_ascii_case(path)).map(|tie| tie.1.as_str())
    }
    /// Ein Auftrag aus der Uhr, die Teile hinter „zeiten“
    pub(crate) fn obey(&mut self, parts: &[&str]) -> Option<()> {
        let known = |own: &Self, name: &str| own.projects.iter().find(|project| *project == name).cloned();
        match *parts {
            ["an"] => self.on = true,
            // Ein Projekt, das von Hand läuft, liefe sonst nach dem nächsten Einschalten einfach weiter.
            ["aus"] => (self.on, self.project) = (false, None),
            // Speichern und löschen muss, wer die Tage hat.
            ["jetzt" | "leeren"] => {}
            ["pausen"] => self.pauses ^= true,
            ["titel"] => self.titles ^= true,
            ["alle"] => self.only = false,
            ["nur"] => self.only = true,
            ["liste", path, name] => {
                let (program, list) = (Program::new(path, name), &mut self.lists[usize::from(self.only)]);
                if let Some(at) = list.iter().position(|own| own.is(&program.path)) {
                    list.remove(at);
                } else if program.path.is_empty() || list.len() >= MOST_LISTED {
                    return None;
                } else {
                    list.push(program);
                }
            }
            ["projekt", name] => {
                let name = clean(name);
                if name.is_empty() || self.projects.len() >= MOST_PROJECTS || self.projects.contains(&name) {
                    return None;
                }
                self.projects.push(name);
            }
            ["projekt-weg", name] => {
                self.projects.remove(self.projects.iter().position(|project| project == name)?);
                self.ties.retain(|tie| tie.1 != name);
                self.project.take_if(|project| *project == name);
            }
            ["zuordnen", path, name] => {
                let project = if name.is_empty() { None } else { Some(known(self, name)?) };
                self.ties.retain(|tie| !tie.0.eq_ignore_ascii_case(path));
                if let Some(project) = project {
                    if self.ties.len() >= MOST_LISTED {
                        return None;
                    }
                    self.ties.push((Program::new(path, "").path, project));
                }
            }
            ["läuft", name] => self.project = if name.is_empty() { None } else { Some(known(self, name)?) },
            _ => return None,
        }
        Some(())
    }
    pub(crate) fn write(&self) -> String {
        if *self == Self::NEW {
            return String::new();
        }
        let bits = u32::from(self.on) | u32::from(self.pauses) << 1 | u32::from(self.titles) << 2 | u32::from(self.only) << 3;
        let mut text = format!("Z\t{bits}\t{}\n", self.project.as_deref().unwrap_or(""));
        self.projects.iter().for_each(|name| text += &format!("ZP\t{name}\n"));
        for (kind, list) in ["ZA", "ZN"].iter().zip(&self.lists) {
            list.iter().for_each(|program| text += &format!("{kind}\t{}\t{}\n", program.path, program.name));
        }
        self.ties.iter().for_each(|(path, project)| text += &format!("ZT\t{path}\t{project}\n"));
        text
    }
    pub(crate) fn read_line(&mut self, kind: &str, parts: &[&str]) -> Option<()> {
        let text = |at: usize| parts.get(at).copied();
        match kind {
            "Z" => {
                let bits: u32 = text(0)?.parse().ok()?;
                (self.on, self.pauses, self.titles, self.only) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
                self.project = text(1).map(clean).filter(|name| !name.is_empty());
            }
            "ZP" if self.projects.len() < MOST_PROJECTS => self.projects.push(clean(text(0)?)),
            "ZA" | "ZN" => {
                let list = &mut self.lists[usize::from(kind == "ZN")];
                if list.len() < MOST_LISTED {
                    list.push(Program::new(text(0)?, text(1)?));
                }
            }
            "ZT" if self.ties.len() < MOST_LISTED => self.ties.push((Program::new(text(0)?, "").path, clean(text(1)?))),
            _ => {}
        }
        Some(())
    }
}

/// So lange war ein Programm am Stück vorn, in Sekunden seit Mitternacht.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// Stelle in `Day::programs`
    pub program: usize,
    pub from: u32,
    pub to: u32,
    pub project: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Day {
    pub programs: Vec<Program>,
    /// So lange war jedes davon offen, in Sekunden.
    pub open: Vec<u32>,
    pub blocks: Vec<Block>,
    /// Programm, Titel seines Fensters und wie lange
    pub titles: Vec<(usize, String, u32)>,
}
impl Day {
    fn find(&mut self, program: &Program) -> Option<usize> {
        let at = self.programs.iter().position(|own| own.is(&program.path));
        if at.is_none() && self.programs.len() < MOST_PROGRAMS {
            self.programs.push(program.clone());
            self.open.push(0);
            return Some(self.programs.len() - 1);
        }
        at
    }
    fn add(&mut self, program: usize, (from, to): (u32, u32), project: &str) {
        if let Some(last) = self.blocks.last_mut().filter(|last| last.program == program && last.to == from && last.project == project) {
            last.to = to;
            return;
        }
        if self.blocks.len() >= MOST_BLOCKS {
            // Das kürzeste Stück geht im Nachbarn auf, die Summe des Tages bleibt.
            let short = (1..self.blocks.len()).filter(|&at| self.blocks[at - 1].to == self.blocks[at].from).min_by_key(|&at| self.blocks[at].to - self.blocks[at].from);
            let Some(at) = short else { return };
            self.blocks[at - 1].to = self.blocks[at].to;
            self.blocks.remove(at);
        }
        self.blocks.push(Block { program, from, to, project: project.into() });
    }
    /// Seit hier hat niemand mehr etwas getan. Liefert, wie viel wieder weg ist.
    fn cut(&mut self, end: u32) -> u64 {
        let before = self.total();
        while let Some(last) = self.blocks.last_mut().filter(|last| last.to > end) {
            if last.from < end {
                last.to = end;
                break;
            }
            self.blocks.pop();
        }
        before - self.total()
    }
    /// Was noch kein Projekt hat, gehört zu dem seines Programms. So gilt eine Zuordnung auch für die Zeit davor.
    pub fn tie(&mut self, rules: &Rules) {
        for block in self.blocks.iter_mut().filter(|block| block.project.is_empty()) {
            block.project = rules.tie(&self.programs[block.program].path).unwrap_or("").into();
        }
    }
    /// Lässt nur dieses Projekt übrig. Was sonst noch offen war, gehört nicht dazu.
    pub fn keep(&mut self, project: &str) {
        self.blocks.retain(|block| block.project == project);
        for (at, open) in self.open.iter_mut().enumerate() {
            *open = self.blocks.iter().filter(|block| block.program == at).map(|block| block.to - block.from).sum();
        }
        self.titles.clear();
    }
    /// So lange wurde gearbeitet, in Sekunden.
    pub fn total(&self) -> u64 {
        self.blocks.iter().map(|block| u64::from(block.to - block.from)).sum()
    }
    pub fn write(&self) -> Vec<String> {
        let programs = self.programs.iter().zip(&self.open).map(|(program, open)| format!("P\t{open}\t{}\t{}", program.path, program.name));
        let blocks = self.blocks.iter().map(|block| format!("B\t{}\t{}\t{}\t{}", block.program, block.from, block.to, block.project));
        let titles = self.titles.iter().map(|(program, title, long)| format!("T\t{program}\t{long}\t{title}"));
        programs.chain(blocks).chain(titles).collect()
    }
    /// Zeilen, die nicht stimmen, zählen nicht.
    pub fn read<'a>(lines: impl Iterator<Item = &'a str>) -> Self {
        const LONG: u32 = DAY as u32;
        let mut day = Day::default();
        for line in lines {
            let parts: Vec<&str> = line.split('\t').collect();
            let number = |at: usize| parts.get(at).and_then(|part| part.parse::<u32>().ok());
            match (parts[0], number(1), number(2), number(3)) {
                ("P", Some(open), ..) if parts.len() == 4 && day.programs.len() < MOST_PROGRAMS => {
                    day.programs.push(Program::new(parts[2], parts[3]));
                    day.open.push(open.min(LONG));
                }
                ("B", Some(program), Some(from), Some(to)) if (program as usize) < day.programs.len() && from < to && to <= LONG
                    && day.blocks.len() < MOST_BLOCKS && day.blocks.last().is_none_or(|last| last.to <= from) =>
                    day.blocks.push(Block { program: program as usize, from, to, project: clean(parts.get(4).unwrap_or(&"")) }),
                ("T", Some(program), Some(long), _) if (program as usize) < day.programs.len() && parts.len() == 4 && day.titles.len() < MOST_TITLES =>
                    day.titles.push((program as usize, clean(parts[3]), long.min(LONG))),
                _ => {}
            }
        }
        day
    }
}

/// Was gerade zu sehen ist
pub struct Seen<'a> {
    /// Sekunden seit 1601, so wie die Uhr an der Wand geht, und wann zuletzt jemand etwas getan hat
    pub wall: u64,
    pub touched: u64,
    /// Stelle in `open`
    pub front: Option<usize>,
    pub title: &'a str,
    pub open: &'a [Program],
}
/// Zählt mit. Ein Blick alle paar Sekunden und bei jedem Wechsel genügt.
#[derive(Clone, Debug, Default)]
pub struct Tracker {
    /// Tag seit 1601
    pub date: u64,
    pub day: Day,
    last: u64,
    front: Option<(usize, String)>,
    title: String,
    open: Vec<usize>,
}
impl Tracker {
    pub fn new(date: u64, day: Day) -> Self {
        Tracker { date, day, ..Self::default() }
    }
    /// Private Fenster zählen nie. Browser schreiben es in den Titel.
    fn is_private(title: &str) -> bool {
        ["Privater Modus", "Private Browsing", "InPrivate", "Inkognito", "Incognito", "(Privat)", "(Private)", "Privates Fenster"].iter().any(|word| title.contains(word))
    }
    /// Liefert den Tag von gestern, wenn gerade einer zu Ende ging.
    pub fn see(&mut self, rules: &Rules, seen: &Seen) -> Option<(u64, Day)> {
        let date = seen.wall / DAY;
        let mut done = None;
        if date != self.date {
            let end = (self.date + 1) * DAY;
            if date == self.date + 1 {
                self.count(rules, end, seen.touched.min(end));
            }
            let old = core::mem::replace(self, Tracker::new(date, Day::default()));
            if date == old.date + 1 {
                // Was über Mitternacht offen war, zählt heute weiter.
                let mut move_on = |at: usize| self.day.find(&old.day.programs[at]);
                self.front = old.front.and_then(|(at, project)| Some((move_on(at)?, project)));
                self.open = old.open.into_iter().filter_map(&mut move_on).collect();
                (self.last, self.title) = (end, old.title);
            }
            done = (old.day != Day::default()).then_some((old.date, old.day));
        }
        self.count(rules, seen.wall, seen.touched);
        self.last = seen.wall;
        self.open.clear();
        self.front = None;
        if !rules.on {
            return done;
        }
        let private = seen.front.is_some() && Self::is_private(seen.title);
        for (at, program) in seen.open.iter().enumerate().filter(|(_, program)| rules.counts(&program.path)) {
            let Some(place) = self.day.find(program) else { continue };
            if !self.open.contains(&place) {
                self.open.push(place);
            }
            if seen.front == Some(at) && !private {
                self.front = Some((place, rules.project.as_deref().or(rules.tie(&program.path)).unwrap_or("").into()));
            }
        }
        self.title = if rules.titles && !private { clean(seen.title) } else { String::new() };
        done
    }
    /// Schreibt gut, was seit dem letzten Blick war.
    fn count(&mut self, rules: &Rules, wall: u64, touched: u64) {
        let start = self.date * DAY;
        // Die Uhr wurde gestellt, oder der PC hat geschlafen.
        let Some(gone) = wall.checked_sub(self.last).filter(|&gone| gone > 0 && gone <= GAP && self.last >= start) else { return };
        for &at in &self.open {
            self.day.open[at] += gone as u32;
        }
        let Some((program, project)) = &self.front else { return };
        if rules.pauses && wall.saturating_sub(touched) >= PAUSE {
            let gone = self.day.cut(touched.saturating_sub(start) as u32) as u32;
            if let Some(own) = self.day.titles.iter_mut().find(|own| own.0 == *program && own.1 == self.title) {
                own.2 = own.2.saturating_sub(gone);
            }
            return;
        }
        self.day.add(*program, ((self.last - start) as u32, (wall - start) as u32), project);
        if !self.title.is_empty() {
            let titles = &mut self.day.titles;
            match titles.iter().position(|own| own.0 == *program && own.1 == self.title) {
                Some(at) => titles[at].2 += gone as u32,
                None if titles.len() < MOST_TITLES => titles.push((*program, self.title.clone(), gone as u32)),
                None => {}
            }
        }
    }
}

/// Ein Programm in der Auswertung, Zeiten in Sekunden
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub program: Program,
    pub front: u64,
    pub open: u64,
    /// Das Projekt mit der meisten Zeit, leer ohne eines
    pub project: String,
}
/// Fasst Tage zusammen, das meiste zuerst.
pub fn lines(days: &[(u64, Day)]) -> Vec<Line> {
    let mut lines: Vec<(Line, Vec<(String, u64)>)> = Vec::new();
    for (_, day) in days {
        for (at, program) in day.programs.iter().enumerate() {
            let place = lines.iter().position(|line| line.0.program.is(&program.path)).unwrap_or_else(|| {
                lines.push((Line { program: program.clone(), front: 0, open: 0, project: String::new() }, Vec::new()));
                lines.len() - 1
            });
            let (line, projects) = &mut lines[place];
            line.open += u64::from(day.open[at]);
            for block in day.blocks.iter().filter(|block| block.program == at) {
                let long = u64::from(block.to - block.from);
                line.front += long;
                match projects.iter_mut().find(|own| own.0 == block.project) {
                    Some(own) => own.1 += long,
                    None => projects.push((block.project.clone(), long)),
                }
            }
        }
    }
    let mut lines: Vec<Line> = lines.into_iter().map(|(mut line, projects)| {
        line.project = projects.into_iter().max_by_key(|own| own.1).map_or(String::new(), |own| own.0);
        // Vorn ist auch offen, selbst wenn eine Sekunde beim Runden fehlt.
        line.open = line.open.max(line.front);
        line
    }).filter(|line| line.open > 0).collect();
    lines.sort_by(|one, other| (other.front, other.open).cmp(&(one.front, one.open)).then_with(|| one.program.name.cmp(&other.program.name)));
    lines
}
/// Jahr, Monat und Tag aus Tagen seit 1601
pub fn date(mut days: u64) -> (u64, u64, u64) {
    let mut year = 1601;
    let long = |year: u64| if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) { 366 } else { 365 };
    while days >= long(year) {
        days -= long(year);
        year += 1;
    }
    let mut month = 0;
    let months = [31, long(year) - 337, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    while days >= months[month] {
        days -= months[month];
        month += 1;
    }
    (year, month as u64 + 1, days + 1)
}
fn iso(days: u64) -> String {
    let (year, month, day) = date(days);
    format!("{year}-{month:02}-{day:02}")
}
/// „7:30“, Minuten werden gerundet.
pub fn hours(seconds: u64) -> String {
    let minutes = (seconds + 30) / 60;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}
/// Eine Zeile je Tag, Programm und Projekt
fn rows(days: &[(u64, Day)]) -> Vec<(u64, &Program, &str, u64, u64)> {
    let mut rows = Vec::new();
    for (date, day) in days {
        let start = rows.len();
        for (at, program) in day.programs.iter().enumerate() {
            let first = rows.len();
            for block in day.blocks.iter().filter(|block| block.program == at) {
                let long = u64::from(block.to - block.from);
                match rows[first..].iter_mut().find(|row: &&mut (u64, &Program, &str, u64, u64)| row.2 == block.project) {
                    Some(row) => (row.3, row.4) = (row.3 + long, row.4 + long),
                    None => rows.push((*date, program, block.project.as_str(), long, long)),
                }
            }
            if rows.len() == first && day.open[at] > 0 {
                rows.push((*date, program, "", 0, 0));
            }
            // Offen war das Programm nur einmal, auch bei zwei Projekten. Den Rest bekommt das erste, so stimmt die Summe der Spalte.
            let front: u64 = rows[first..].iter().map(|row| row.3).sum();
            if let Some(row) = rows.get_mut(first) {
                row.4 += u64::from(day.open[at]).saturating_sub(front);
            }
        }
        rows[start..].sort_by(|one, other| other.3.cmp(&one.3));
    }
    rows
}
pub fn table(days: &[(u64, Day)]) -> Sheet<'static> {
    let mut all = alloc::vec![["Datum", "Programm", "Projekt", "Vorn", "Offen"].map(|word| Cell::Text(word.into())).to_vec()];
    all.extend(rows(days).into_iter().map(|(date, program, project, front, open)|
        alloc::vec![Cell::Text(iso(date)), Cell::Text(program.name.clone()), Cell::Text(project.into()), Cell::Span(front), Cell::Span(open)]));
    Sheet { name: "Zeiten", rows: all }
}
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
/// Dasselbe für andere Programme, mit jedem Stück für sich. Alle Zeiten sind Sekunden, `from` und `to` zählen ab Mitternacht.
pub fn json(days: &[(u64, Day)]) -> String {
    let days: Vec<String> = days.iter().map(|(date, day)| {
        let programs: Vec<String> = day.programs.iter().zip(&day.open).map(|(program, open)| format!("{{\"name\":{},\"path\":{},\"open\":{open}}}", quoted(&program.name), quoted(&program.path))).collect();
        let blocks: Vec<String> = day.blocks.iter().map(|block| format!("{{\"program\":{},\"from\":{},\"to\":{},\"project\":{}}}", block.program, block.from, block.to, quoted(&block.project))).collect();
        format!("{{\"date\":\"{}\",\"worked\":{},\"programs\":[{}],\"blocks\":[{}]}}", iso(*date), day.total(), programs.join(","), blocks.join(","))
    }).collect();
    format!("{{\"format\":\"nyuos-zeiten\",\"version\":1,\"days\":[{}]}}\n", days.join(","))
}
/// Ein Bericht zum Drucken und Verschicken, mit den Schriften, die jedes PDF-Programm schon hat
pub fn pdf(title: &str, days: &[(u64, Day)]) -> Vec<u8> {
    const ROWS: usize = 34;
    let total: u64 = days.iter().map(|day| day.1.total()).sum();
    let rows = rows(days);
    // In dieser Kodierung sind Umlaute ein Byte wie bei Latin-1. Was es dort nicht gibt, wird zum Fragezeichen.
    let text = |text: &str, most: usize| {
        let mut out = String::new();
        let long = text.chars().count() > most;
        for c in text.chars().take(if long { most - 3 } else { most }).chain(if long { "..." } else { "" }.chars()) {
            match c {
                '(' | ')' | '\\' => out.extend(['\\', c]),
                '–' => out += "\\226",
                '€' => out += "\\200",
                ' '..='~' => out.push(c),
                c if ('\u{a0}'..='\u{ff}').contains(&c) => out += &format!("\\{:03o}", c as u32),
                _ => out.push('?'),
            }
        }
        out
    };
    let put = |bold: bool, size: u32, x: u32, y: u32, text: &str| format!("BT /F{} {size} Tf {x} {y} Td ({text}) Tj ET\n", 1 + u32::from(bold));
    // Ziffern sind in dieser Schrift alle gleich breit, so stehen Zeiten rechtsbündig.
    let right = |bold: bool, x: u32, y: u32, word: &str| {
        let wide: u32 = word.chars().map(|c| if c == ':' { if bold { 333 } else { 278 } } else { 556 }).sum::<u32>() * 10 / 1000;
        put(bold, 10, x - wide, y, word)
    };
    let pages = rows.len().div_ceil(ROWS).max(1);
    let mut streams = Vec::new();
    for page in 0..pages {
        let mut out = String::from("0.11 0.10 0.12 rg\n");
        out += &put(true, 20, 56, 770, &text(title, 48));
        out += &put(false, 11, 56, 750, &text(&format!("Gearbeitet: {} Std.", hours(total)), 80));
        for (word, x) in [("Datum", 56), ("Programm", 130), ("Projekt", 300)] {
            out += &put(true, 10, x, 716, word);
        }
        out += &put(true, 10, 451, 716, "Vorn");
        out += &put(true, 10, 511, 716, "Offen");
        out += "0.8 0.8 0.84 RG 0.7 w 56 708 m 539 708 l S\n";
        for (at, (date, program, project, front, open)) in rows.iter().skip(page * ROWS).take(ROWS).enumerate() {
            let y = 690 - 18 * at as u32;
            out += &put(false, 10, 56, y, &iso(*date));
            out += &put(false, 10, 130, y, &text(&program.name, 30));
            out += &put(false, 10, 300, y, &text(project, 24));
            out += &right(true, 475, y, &hours(*front));
            out += &right(false, 539, y, &hours(*open));
        }
        out += &put(false, 9, 56, 40, &format!("NyuOS Uhr, Seite {} von {pages}", page + 1));
        streams.push(out);
    }
    let kids: Vec<String> = (0..pages).map(|page| format!("{} 0 R", 5 + 2 * page)).collect();
    let mut objects = alloc::vec!["<</Type/Catalog/Pages 2 0 R>>".to_string(), format!("<</Type/Pages/Count {pages}/Kids[{}]>>", kids.join(" ")),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".into(), "<</Type/Font/Subtype/Type1/BaseFont/Helvetica-Bold/Encoding/WinAnsiEncoding>>".into()];
    for (page, stream) in streams.into_iter().enumerate() {
        objects.push(format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</F1 3 0 R/F2 4 0 R>>>>/Contents {} 0 R>>", 6 + 2 * page));
        objects.push(format!("<</Length {}>>\nstream\n{stream}endstream", stream.len()));
    }
    let (mut out, mut places) = (String::from("%PDF-1.4\n"), Vec::new());
    for (at, object) in objects.iter().enumerate() {
        places.push(out.len());
        out += &format!("{} 0 obj\n{object}\nendobj\n", at + 1);
    }
    let start = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    places.iter().for_each(|place| out += &format!("{place:010} 00000 n \n"));
    out += &format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n", objects.len() + 1);
    out.into_bytes()
}
