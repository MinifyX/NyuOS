// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Lauf: Werte wandern an den Linien entlang von Baustein zu Baustein.
use crate::{bag::{read_amount, Bag}, flow::{read_bag, write_bag, Flow, Node, Trouble}, kind::{sort_of, Kind, ANY, HAS, IS_NOT, LESS, MORE}};
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use core::fmt::Write;

/// Was man beim Zusehen erfährt
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Begins(u32),
    Ends(u32, bool),
}
pub trait World {
    /// Führt einen Schritt aus und sagt, welche Werte neu sind. Im Probelauf ändert er nichts und sagt nur, was er täte.
    fn act(&mut self, node: &Node, bag: &Bag, dry: bool) -> Result<Bag, String>;
    /// Dateien in einem Ordner, vielleicht auch darunter
    fn files(&mut self, folder: &str, deep: bool) -> Result<Vec<Bag>, String>;
    /// Wartet so viele Sekunden. `false`, wenn der Lauf abgebrochen ist
    fn rest(&mut self, seconds: u32) -> bool;
    fn is_stopped(&self) -> bool;
    fn told(&mut self, event: Event);
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    pub node: u32,
    pub good: u32,
    pub bad: u32,
}
/// Was über eine Linie ging. Aufgehoben werden nur die ersten.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pass {
    /// Von, Ausgang, nach
    pub link: (u32, u8, u32),
    pub count: u32,
    pub bags: Vec<Bag>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub node: u32,
    pub bag: Bag,
    pub text: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub marks: Vec<Mark>,
    pub passes: Vec<Pass>,
    pub failures: Vec<Failure>,
    /// Zu viele Fehler, um sie alle aufzuheben
    pub failed: u32,
    pub stopped: bool,
}
const KEPT: usize = 20;
/// So viele Schritte macht kein Lauf, der noch einen Sinn hat.
const MOST: u32 = 200_000;
const PAUSE: u32 = 2;

/// Wo ein Lauf beginnt
#[derive(Clone, Debug, PartialEq)]
pub enum Begin {
    /// Beim Auslöser
    Start(Bag),
    /// Bei diesen Schritten, so wie sie zuletzt gescheitert sind
    Again(Vec<(u32, Bag)>),
    /// Nur ein Schritt
    Only(u32, Bag),
}
impl Report {
    fn mark(&mut self, node: u32, good: bool) {
        let at = self.marks.iter().position(|mark| mark.node == node).unwrap_or_else(|| {
            self.marks.push(Mark { node, ..Mark::default() });
            self.marks.len() - 1
        });
        let mark = &mut self.marks[at];
        if good { mark.good += 1 } else { mark.bad += 1 }
    }
    fn pass(&mut self, link: (u32, u8, u32), bag: &Bag) {
        let at = self.passes.iter().position(|pass| pass.link == link).unwrap_or_else(|| {
            self.passes.push(Pass { link, ..Pass::default() });
            self.passes.len() - 1
        });
        let pass = &mut self.passes[at];
        pass.count += 1;
        if pass.bags.len() < KEPT {
            pass.bags.push(bag.clone());
        }
    }
    pub fn write(&self) -> String {
        let mut out = String::new();
        self.marks.iter().for_each(|mark| _ = writeln!(out, "Schritt {} {} {}", mark.node, mark.good, mark.bad));
        for pass in &self.passes {
            _ = writeln!(out, "Linie {} {} {} {}", pass.link.0, pass.link.1, pass.link.2, pass.count);
            pass.bags.iter().for_each(|bag| _ = write!(out, " Werte\n{}", write_bag(bag)));
        }
        for failure in &self.failures {
            _ = write!(out, "Fehler {} {}\n Werte\n{}", failure.node, failure.text.replace(['\r', '\n'], " "), write_bag(&failure.bag));
        }
        _ = writeln!(out, "Ende {} {}", self.failed, u8::from(self.stopped));
        out
    }
    pub fn read(text: &str) -> Report {
        let mut report = Report::default();
        // Wohin die nächsten Werte gehören
        let mut in_failure = false;
        for line in text.lines() {
            let mut words = line.splitn(2, ' ');
            let (word, rest) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
            let mut numbers = rest.split(' ').map(|number| number.parse::<u32>().unwrap_or(0));
            let mut next = || numbers.next().unwrap_or(0);
            match word {
                "Schritt" => report.marks.push(Mark { node: next(), good: next(), bad: next() }),
                "Linie" => {
                    in_failure = false;
                    report.passes.push(Pass { link: (next(), next() as u8, next()), count: next(), bags: vec![] });
                }
                "Fehler" => {
                    in_failure = true;
                    report.failures.push(Failure { node: next(), bag: Bag::default(), text: rest.split_once(' ').map_or("", |parts| parts.1).into() });
                }
                "Ende" => (report.failed, report.stopped) = (next(), next() != 0),
                _ if line == " Werte" => if let Some(pass) = report.passes.last_mut().filter(|_| !in_failure) {
                    pass.bags.push(Bag::default());
                },
                _ => {
                    let bag = if in_failure { report.failures.last_mut().map(|one| &mut one.bag) } else { report.passes.last_mut().and_then(|pass| pass.bags.last_mut()) };
                    if let Some(bag) = bag {
                        read_bag(bag, line);
                    }
                }
            }
        }
        report
    }
}
/// Beantwortet „Wenn … sonst“.
pub fn decide(node: &Node, bag: &Bag) -> Result<bool, String> {
    let name = node.get("Prüfen");
    let value = bag.get(name).ok_or_else(|| format!("Den Wert „{name}“ gibt es an dieser Stelle nicht."))?;
    let wanted = node.get("Wert").trim();
    let (a, b) = (value.trim().parse::<i64>().ok(), read_amount(wanted));
    let how = node.get("Vergleich");
    let same = || match (name, a, b) {
        ("Größe" | "Alter" | "Anzahl", Some(a), Some(b)) => a == b,
        ("Endung", ..) => value.trim_start_matches('.').to_lowercase() == wanted.trim_start_matches('.').to_lowercase(),
        _ => value.trim().to_lowercase() == wanted.to_lowercase(),
    };
    Ok(match how {
        MORE | LESS => {
            let (Some(a), Some(b)) = (a, b) else { return Err(format!("„{}“ lässt sich nicht mit „{wanted}“ vergleichen.", value.chars().take(40).collect::<String>())) };
            if how == MORE { a > b } else { a < b }
        }
        HAS => value.to_lowercase().contains(&wanted.to_lowercase()),
        IS_NOT => !same(),
        _ => same(),
    })
}
pub fn seconds(node: &Node) -> u32 {
    node.get("Wie lange").trim().parse::<u32>().unwrap_or(1).min(999) * match node.get("Einheit") { "Minuten" => 60, "Stunden" => 3600, _ => 1 }
}
/// Passt eine Datei zur gewählten Art?
pub fn fits(bag: &Bag, sort: &str) -> bool {
    sort == ANY || sort.is_empty() || bag.get("Endung").is_some_and(|ending| sort_of(ending) == sort)
}
pub fn run(flow: &Flow, begin: Begin, dry: bool, world: &mut impl World) -> Report {
    let mut report = Report::default();
    // Von hinten genommen, so ist eine Datei ganz durch, bevor die nächste kommt.
    let (mut open, only) = match begin {
        Begin::Start(bag) => (flow.start().map(|start| (start.id, bag)).into_iter().collect::<Vec<_>>(), false),
        Begin::Again(all) => (all.into_iter().rev().collect(), false),
        Begin::Only(id, bag) => (vec![(id, bag)], true),
    };
    let mut steps = 0;
    while let Some((id, mut bag)) = open.pop() {
        steps += 1;
        if world.is_stopped() || steps > MOST {
            report.stopped = true;
            break;
        }
        let Some(node) = flow.node(id) else { continue };
        world.told(Event::Begins(id));
        // Je Ausgang, was dort weitergeht
        let mut tries = 0;
        let answer = loop {
            let answer: Result<Vec<(u8, Bag)>, String> = match node.kind {
                kind if kind.is_start() => Ok(vec![(0, bag.clone())]),
                Kind::If => decide(node, &bag).map(|yes| vec![(u8::from(!yes), bag.clone())]),
                Kind::Wait => {
                    if !dry && !world.rest(seconds(node)) {
                        report.stopped = true;
                    }
                    Ok(vec![(0, bag.clone())])
                }
                Kind::Each => bag.fill(node.get("Ordner"), crate::bag::Into::Text).and_then(|folder| world.files(&folder, node.is_on("Mit Unterordnern"))).map(|files| {
                    let mut all: Vec<(u8, Bag)> = files.into_iter().filter(|file| fits(file, node.get("Art"))).map(|file| {
                        let mut own = bag.clone();
                        own.add(file);
                        (0, own)
                    }).collect();
                    let count = all.len();
                    all.push((1, bag.clone().with("Anzahl", count)));
                    all
                }),
                _ => world.act(node, &bag, dry).map(|new| {
                    bag.add(new);
                    vec![(0, bag.clone())]
                }),
            };
            tries += 1;
            if answer.is_ok() || dry || only || tries == 3 || flow.trouble != Trouble::Again || !world.rest(PAUSE) {
                break answer;
            }
        };
        world.told(Event::Ends(id, answer.is_ok()));
        report.mark(id, answer.is_ok());
        if report.stopped {
            break;
        }
        let bags = match answer {
            Ok(bags) => bags,
            Err(text) => {
                report.failed += 1;
                if report.failures.len() < KEPT {
                    report.failures.push(Failure { node: id, bag, text });
                }
                continue;
            }
        };
        let mut next = vec![];
        for (port, bag) in bags {
            for link in flow.links.iter().filter(|link| link.from == id && link.port == port) {
                report.pass((link.from, link.port, link.to), &bag);
                if !only {
                    next.push((link.to, bag.clone()));
                }
            }
        }
        open.extend(next.into_iter().rev());
    }
    report
}
/// Eine Zeile im Verlauf
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// Sekunden seit 1970 an der Wand
    pub start: i64,
    /// Dauer in Millisekunden
    pub took: u64,
    pub failed: u32,
    pub stopped: bool,
    /// Datei, in der die Automation steht, ohne Endung
    pub file: String,
    pub name: String,
    /// Der erste Fehler
    pub text: String,
}
impl Line {
    pub fn write(&self) -> String {
        let plain = |text: &str| text.replace(['\t', '\r', '\n'], " ");
        format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\n", self.start, self.took, self.failed, u8::from(self.stopped), plain(&self.file), plain(&self.name), plain(&self.text))
    }
    pub fn read(line: &str) -> Option<Line> {
        let mut parts = line.trim_end_matches(['\r', '\n']).split('\t');
        let mut next = || parts.next();
        Some(Line { start: next()?.parse().ok()?, took: next()?.parse().ok()?, failed: next()?.parse().ok()?, stopped: next()? == "1", file: next()?.to_string(), name: next()?.to_string(), text: next()?.to_string() })
    }
}
pub fn duration(milliseconds: u64) -> String {
    match milliseconds / 1000 {
        0 => "unter 1 s".into(),
        seconds @ 1..=59 => format!("{seconds} s"),
        seconds if seconds < 3600 => format!("{} min {} s", seconds / 60, seconds % 60),
        seconds => format!("{} h {} min", seconds / 3600, seconds / 60 % 60),
    }
}
