// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Automation: Bausteine, Linien dazwischen und die Datei, in der sie steht
use crate::{bag::{read_amount, Bag}, kind::{Kind, Param, Sort, ALWAYS, ANY, HOURLY, LESS, MONTHLY, MORE, QUARTER, WEEKLY, YES}};
use alloc::{collections::BTreeSet, format, string::{String, ToString}, vec, vec::Vec};
use core::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: u32,
    pub kind: Kind,
    pub x: i32,
    pub y: i32,
    pub name: String,
    pub values: Vec<(String, String)>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub from: u32,
    /// Ausgang, siehe `Kind::ports`
    pub port: u8,
    pub to: u32,
}
/// Was nach einem Fehler passiert
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Dreimal versuchen, dann melden
    Again,
    Tell,
    /// Nur im Verlauf
    Quiet,
}
pub const TROUBLES: [(Trouble, &str); 3] = [(Trouble::Again, "Dreimal versuchen, dann melden"), (Trouble::Tell, "Gleich melden"), (Trouble::Quiet, "Nur im Verlauf merken")];

#[derive(Clone, Debug, PartialEq)]
pub struct Flow {
    pub name: String,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub trouble: Trouble,
}
const HEAD: &str = "# NyuOS-Automation 1";
/// So viele Bausteine hat keine Automation von Hand.
const MOST: usize = 500;

/// Der letzte Teil eines Pfads, bei `C:\` der ganze
pub fn last(path: &str) -> &str {
    let short = path.trim_end_matches('\\').rsplit('\\').next().unwrap_or(path);
    if short.is_empty() || short.ends_with(':') { path } else { short }
}
fn cut(text: &str, most: usize) -> String {
    let line = text.lines().next().unwrap_or("");
    if line.chars().count() > most { line.chars().take(most - 1).collect::<String>() + "…" } else { line.into() }
}
/// Der erste Buchstabe klein, für mitten im Satz
fn lower(text: &str) -> String {
    let mut rest = text.chars();
    rest.next().map_or(String::new(), |first| first.to_lowercase().chain(rest).collect())
}
/// `12345` heißt Montag bis Freitag.
pub fn days(text: &str) -> u8 {
    text.bytes().filter(|day| (b'0'..=b'6').contains(day)).fold(0, |all, day| all | 1 << (day - b'0'))
}
impl Node {
    pub fn new(id: u32, kind: Kind, x: i32, y: i32) -> Self {
        Node { id, kind, x, y, name: kind.title().into(), values: kind.params().iter().filter(|param| !param.normal.is_empty()).map(|param| (param.name.into(), param.normal.into())).collect() }
    }
    pub fn with(mut self, name: &str, value: &str) -> Self {
        self.set(name, value);
        self
    }
    pub fn get(&self, name: &str) -> &str {
        self.values.iter().find(|one| one.0 == name).map_or("", |one| &one.1)
    }
    pub fn set(&mut self, name: &str, value: &str) {
        self.values.retain(|one| one.0 != name);
        if !value.is_empty() {
            self.values.push((name.into(), value.into()));
        }
        // Immer in derselben Reihenfolge, dann ist gleich auch gleich.
        let params = self.kind.params();
        self.values.sort_by_key(|one| params.iter().position(|param| param.name == one.0));
    }
    pub fn is_on(&self, name: &str) -> bool {
        self.get(name) == YES
    }
    /// Was gerade einzustellen ist
    pub fn params(&self) -> impl Iterator<Item = &'static Param> + '_ {
        self.kind.params().iter().filter(|param| match param.only {
            Some((name, value)) => self.get(name) == value,
            None => param.name != "Um" || ![HOURLY, QUARTER].contains(&self.get("Wann")),
        })
    }
    /// Was hier noch fehlt oder nicht stimmt
    pub fn problem(&self) -> Option<String> {
        self.params().find_map(|param| {
            let value = self.get(param.name).trim();
            if value.is_empty() || param.name == "Adresse" && value == "https://" {
                return param.needed.then(|| format!("„{}“ fehlt noch", param.name));
            }
            let good = match param.sort {
                Sort::Time => aufgaben::words::read_clock(value).is_some(),
                Sort::Number(least, most) => value.parse().is_ok_and(|number: u32| (least..=most).contains(&number)),
                Sort::Choice(all) => all.contains(&value),
                Sort::Days => days(value) != 0,
                // Ein Wert allein ist auch ein Ordner, etwa das angesteckte Laufwerk.
                Sort::Folder => value.starts_with('{') || value.starts_with("\\\\") || value.as_bytes().get(1..3) == Some(b":\\"),
                _ => true,
            };
            let good = good && match (self.kind, param.name) {
                (Kind::Web, "Adresse") => host(value).is_some(),
                (Kind::If, "Wert") if [MORE, LESS].contains(&self.get("Vergleich")) => read_amount(value).is_some(),
                _ => true,
            };
            (!good).then(|| format!("„{}“ stimmt so nicht", param.name))
        })
    }
    /// Die kleine Zeile unter dem Namen
    pub fn about(&self) -> String {
        if let Some(problem) = self.problem() {
            return problem;
        }
        let folder = |name: &str| match self.get(name) {
            "{Laufwerk}" => "dem Laufwerk".into(),
            path => format!("„{}“", cut(last(path), 24)),
        };
        match self.kind {
            Kind::Clock => match self.get("Wann") {
                WEEKLY => {
                    let days = days(self.get("Tage"));
                    let text = match days {
                        0x7f => "Täglich".into(),
                        0x3e => "Werktags".into(),
                        _ => [("Mo", 1), ("Di", 2), ("Mi", 3), ("Do", 4), ("Fr", 5), ("Sa", 6), ("So", 0)].iter().filter(|day| days >> day.1 & 1 == 1).map(|day| day.0).collect::<Vec<_>>().join(", "),
                    };
                    format!("{text} um {}", self.get("Um"))
                }
                MONTHLY => format!("Am {}. um {}", self.get("Am Tag"), self.get("Um")),
                when @ (HOURLY | QUARTER) => when.into(),
                _ => format!("Jeden Tag um {}", self.get("Um")),
            },
            Kind::Logon => "Wenn du dich anmeldest".into(),
            Kind::Idle => "Nach zehn ruhigen Minuten".into(),
            Kind::Drive => "USB-Stick oder Festplatte".into(),
            Kind::Hand => "Startet mit „Ausprobieren“".into(),
            Kind::File | Kind::Each => format!("{} in {}", if self.get("Art") == ANY { "Dateien" } else { self.get("Art") }, folder("Ordner")),
            Kind::Program => format!("„{}“ {}", cut(last(self.get("Programm")), 20), self.get("Wann").to_lowercase()),
            Kind::Open => format!("„{}“", cut(last(self.get("Was")), 28)),
            Kind::Command => cut(self.get("Befehl"), 30),
            Kind::Move | Kind::Copy => match self.get("Unterordner") {
                "Keiner" => format!("Nach {}", folder("Ziel")),
                how => format!("{}, {}", folder("Ziel"), lower(how)),
            },
            Kind::Rename => cut(self.get("Neuer Name"), 30),
            Kind::Bin => "Wiederherstellbar".into(),
            Kind::Notify | Kind::Note => format!("„{}“", cut(self.get("Text"), 28)),
            Kind::Web => host(self.get("Adresse")).unwrap_or("").into(),
            Kind::If => format!("{} {} {}?", self.get("Prüfen"), self.get("Vergleich"), cut(self.get("Wert"), 14)),
            Kind::Wait => {
                let one = self.get("Wie lange") == "1";
                format!("{} {}", self.get("Wie lange"), match self.get("Einheit") { "Minuten" if one => "Minute", "Stunden" if one => "Stunde", "Sekunden" if one => "Sekunde", unit => unit })
            }
        }
    }
}
/// Rechner aus einer Adresse. Er steht fest darin, Werte dürfen ihn nicht bestimmen.
pub fn host(address: &str) -> Option<&str> {
    let rest = address.strip_prefix("https://")?;
    let host = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    (host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c))).then_some(host)
}
impl Flow {
    pub fn new(name: &str) -> Self {
        Flow { name: name.into(), nodes: vec![], links: vec![], trouble: Trouble::Again }
    }
    pub fn node(&self, id: u32) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }
    pub fn node_mut(&mut self, id: u32) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|node| node.id == id)
    }
    pub fn start(&self) -> Option<&Node> {
        self.nodes.iter().find(|node| node.kind.is_start())
    }
    pub fn add(&mut self, kind: Kind, x: i32, y: i32) -> u32 {
        let id = self.nodes.iter().map(|node| node.id).max().unwrap_or(0) + 1;
        self.nodes.push(Node::new(id, kind, x, y));
        id
    }
    pub fn remove(&mut self, id: u32) {
        self.nodes.retain(|node| node.id != id);
        self.links.retain(|link| link.from != id && link.to != id);
    }
    /// Alles, was hinter einem Baustein kommt, samt ihm selbst
    pub fn behind(&self, id: u32) -> BTreeSet<u32> {
        let (mut all, mut open) = (BTreeSet::new(), vec![id]);
        while let Some(id) = open.pop() {
            if all.insert(id) {
                open.extend(self.links.iter().filter(|link| link.from == id).map(|link| link.to));
            }
        }
        all
    }
    /// Im Kreis geht es nicht, sonst liefe sie ewig.
    pub fn may_link(&self, link: Link) -> bool {
        link.from != link.to && self.node(link.to).is_some_and(|node| !node.kind.is_start()) && self.node(link.from).is_some_and(|node| usize::from(link.port) < node.kind.ports().len())
            && !self.links.contains(&link) && !self.behind(link.to).contains(&link.from)
    }
    /// Werte, die vor diesem Schritt entstanden sind
    pub fn offers(&self, id: u32) -> Vec<&'static str> {
        let (mut names, mut open, mut seen) = (vec![], vec![id], BTreeSet::new());
        while let Some(id) = open.pop() {
            for link in self.links.iter().filter(|link| link.to == id && seen.insert((link.from, link.port))) {
                if let Some(node) = self.node(link.from) {
                    // Hinter „Danach“ gibt es die einzelne Datei nicht mehr, aber was davor war.
                    names.extend(node.kind.gives(link.port));
                    open.push(link.from);
                }
            }
        }
        let mut all: Vec<&str> = vec![];
        names.into_iter().chain(ALWAYS).for_each(|name| if !all.contains(&name) { all.push(name) });
        all
    }
    /// Der erste Grund, aus dem sie nicht laufen kann
    pub fn problem(&self) -> Option<(Option<u32>, String)> {
        let Some(start) = self.start() else { return Some((None, "Es fehlt noch ein Auslöser".into())) };
        let used = self.behind(start.id);
        if used.len() < 2 {
            return Some((None, "Verbinde den Auslöser mit einem Schritt".into()));
        }
        self.nodes.iter().filter(|node| used.contains(&node.id)).find_map(|node| {
            let offers = self.offers(node.id);
            if node.kind.needs_file() && !offers.contains(&"Datei") {
                return Some((Some(node.id), format!("„{}“ braucht davor eine Datei", node.name)));
            }
            if node.kind == Kind::If && !offers.contains(&node.get("Prüfen")) {
                return Some((Some(node.id), format!("„{}“: „{}“ gibt es davor nicht", node.name, node.get("Prüfen"))));
            }
            // Ein Wert, den es an dieser Stelle nicht gibt
            let lost = node.params().filter(|param| matches!(param.sort, Sort::Filled | Sort::Folder)).find_map(|param| crate::bag::names(node.get(param.name)).find(|name| !offers.contains(name)));
            if let Some(name) = lost {
                return Some((Some(node.id), format!("„{}“: „{name}“ gibt es davor nicht", node.name)));
            }
            node.problem().map(|text| (Some(node.id), format!("„{}“: {text}", node.name)))
        })
    }
    /// Was sie darf. Kommt etwas dazu, muss der Benutzer noch einmal zustimmen.
    pub fn rights(&self) -> Vec<String> {
        let used = self.start().map_or(BTreeSet::new(), |start| self.behind(start.id));
        let mut all: Vec<String> = vec![];
        for node in self.nodes.iter().filter(|node| used.contains(&node.id)) {
            let text = match node.kind {
                Kind::File | Kind::Each => match node.get("Ordner") {
                    "{Laufwerk}" => "Das angesteckte Laufwerk ansehen".into(),
                    folder => format!("„{folder}“ ansehen"),
                },
                Kind::Move => format!("Dateien nach „{}“ verschieben", node.get("Ziel")),
                Kind::Copy => format!("Dateien nach „{}“ kopieren", node.get("Ziel")),
                Kind::Rename => "Dateien umbenennen".into(),
                Kind::Bin => "Dateien in den Papierkorb legen".into(),
                Kind::Open => format!("„{}“ öffnen", node.get("Was")),
                Kind::Command => format!("Diesen Befehl ausführen: {}", node.get("Befehl")),
                Kind::Web => format!("„{}“ abfragen", host(node.get("Adresse")).unwrap_or("")),
                Kind::Notify => "Mitteilungen zeigen".into(),
                Kind::Note => "Zettel in „Spark“ ablegen".into(),
                _ => continue,
            };
            if !all.contains(&text) {
                all.push(text);
            }
        }
        all
    }
    pub fn write(&self) -> String {
        let mut out = format!("{HEAD}\nName: {}\n", self.name);
        _ = writeln!(out, "Fehler: {}", match self.trouble { Trouble::Again => "wiederholen", Trouble::Tell => "melden", Trouble::Quiet => "merken" });
        for node in &self.nodes {
            _ = writeln!(out, "\nSchritt {} {} {}: {}\n  Name: {}", node.id, node.x, node.y, node.kind.title(), node.name);
            for (name, value) in &node.values {
                _ = writeln!(out, "  {name}: {}", value.replace('\n', "\n  | "));
            }
        }
        out.push('\n');
        self.links.iter().for_each(|link| _ = writeln!(out, "Linie {} {} {}", link.from, link.port, link.to));
        out
    }
    /// `None`, wenn das keine Automation ist oder ein Baustein daraus hier fehlt
    pub fn read(text: &str) -> Option<Flow> {
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        if lines.next()?.trim_end() != HEAD {
            return None;
        }
        let mut flow = Flow::new("");
        let mut last = String::new();
        for line in lines.filter(|line| !line.trim().is_empty()) {
            if let Some(more) = line.strip_prefix("  | ") {
                let node = flow.nodes.last_mut()?;
                let value = node.get(&last).to_string() + "\n" + more;
                node.set(&last, &value);
            } else if let Some(rest) = line.strip_prefix("  ") {
                let (name, value) = rest.split_once(':')?;
                let (node, value) = (flow.nodes.last_mut()?, value.strip_prefix(' ').unwrap_or(value));
                if name == "Name" {
                    node.name = value.into();
                } else if node.kind.params().iter().any(|param| param.name == name) {
                    node.set(name, value);
                }
                last = name.into();
            } else if let Some(rest) = line.strip_prefix("Schritt ") {
                let (numbers, kind) = rest.split_once(": ")?;
                let mut numbers = numbers.split(' ').map(|number| number.parse::<i32>().ok().filter(|number| number.abs() < 1_000_000));
                let (id, x, y) = (numbers.next()??, numbers.next()??, numbers.next()??);
                let mut node = Node::new(u32::try_from(id).ok()?, Kind::from_title(kind.trim())?, x, y);
                node.values.clear();
                if flow.node(node.id).is_some() || flow.nodes.len() == MOST || node.kind.is_start() && flow.start().is_some() {
                    return None;
                }
                flow.nodes.push(node);
            } else if let Some(rest) = line.strip_prefix("Linie ") {
                let mut numbers = rest.split(' ').map(|number| number.parse::<u32>().ok());
                let link = Link { from: numbers.next()??, port: numbers.next()??.try_into().ok()?, to: numbers.next()?? };
                if !flow.may_link(link) {
                    return None;
                }
                flow.links.push(link);
            } else if let Some(name) = line.strip_prefix("Name:") {
                flow.name = name.trim().into();
            } else if let Some(how) = line.strip_prefix("Fehler:") {
                flow.trouble = match how.trim() { "melden" => Trouble::Tell, "merken" => Trouble::Quiet, _ => Trouble::Again };
            }
        }
        Some(flow)
    }
}
/// Schreibt Werte so in eine Datei, dass sie wieder zu lesen sind.
pub fn write_bag(bag: &Bag) -> String {
    bag.0.iter().map(|(name, value)| format!("  {name}: {}\n", value.replace('\r', "").replace('\n', "\n  | "))).collect()
}
/// Liest eine Zeile davon.
pub fn read_bag(bag: &mut Bag, line: &str) {
    if let Some(more) = line.strip_prefix("  | ") {
        if let Some(last) = bag.0.last_mut() {
            last.1 = format!("{}\n{more}", last.1);
        }
    } else if let Some((name, value)) = line.trim_start().split_once(':') {
        bag.set(name, value.strip_prefix(' ').unwrap_or(value));
    }
}
