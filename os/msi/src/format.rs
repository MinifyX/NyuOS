// SPDX-License-Identifier: GPL-2.0-or-later
//! Texte mit Platzhaltern. `[1]` ist ein Feld des Datensatzes, `[Name]` eine Eigenschaft, `[#Datei]`, `[!Datei]` und `[$Komponente]` sind Pfade,
//! `[%Name]` ist eine Umgebungsvariable und `[\x]` das Zeichen selbst. Was in `{ }` steht, fällt weg, wenn ein Platzhalter darin leer ist.
use crate::Record;
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};

/// Verschachtelt sich niemand tiefer.
const DEEPEST: usize = 32;
/// Aus einem kleinen Text kann über Eigenschaften ein riesiger werden.
const LONGEST: usize = 1 << 22;

/// Woher der Inhalt der Platzhalter kommt
pub trait Values {
    /// `name` steht ohne Klammern da, mit seinem Zeichen davor. `None` lässt den Platzhalter stehen, wie er ist.
    fn value(&self, name: &str) -> Option<String>;
}
/// Ohne Installation gibt es nur die Felder.
pub struct Nothing;
impl Values for Nothing {
    fn value(&self, _name: &str) -> Option<String> {
        None
    }
}

/// Feld 0 ist die Vorlage. Fehlt sie, stehen alle Felder mit ihrer Nummer da.
pub fn record(record: &Record, values: &dyn Values) -> String {
    let template = record.text(0);
    if !template.is_empty() {
        return text(&template, Some(record), values);
    }
    (1..=record.count()).map(|at| format!("{at}: {} ", record.text(at))).collect()
}
pub fn text(template: &str, record: Option<&Record>, values: &dyn Values) -> String {
    let mut out = String::new();
    let formatter = Formatter { record, values };
    formatter.run(template, &mut out, 0);
    out
}
struct Formatter<'a> {
    record: Option<&'a Record>,
    values: &'a dyn Values,
}
/// Was in einem Stück vorkam
#[derive(Default)]
struct Seen {
    filled: bool,
    empty: bool,
    unknown: bool,
}
/// Zu jeder öffnenden eckigen Klammer die schließende. Einmal für den ganzen Text, sonst dauerten viele offene ewig.
fn pairs(text: &str) -> BTreeMap<usize, usize> {
    let (mut all, mut open, mut skip) = (BTreeMap::new(), Vec::new(), 0);
    for (at, c) in text.char_indices().filter(|(_, c)| matches!(c, '[' | ']')) {
        if at < skip {
            continue;
        }
        if c == '[' {
            // Hinter `[\` steht ein Zeichen, das nichts bedeutet.
            let mut after = text[at + 1..].char_indices();
            if let (Some((_, '\\')), Some(_), Some((end, ']'))) = (after.next(), after.next(), after.next()) {
                all.insert(at, at + 1 + end);
                skip = at + 2 + end;
            } else {
                open.push(at);
            }
        } else if let Some(start) = open.pop() {
            all.insert(start, at);
        }
    }
    all
}
impl Formatter<'_> {
    fn run(&self, text: &str, out: &mut String, depth: usize) -> Seen {
        let (mut rest, pairs, mut no_end) = (text, pairs(text), false);
        let mut seen = Seen::default();
        while let Some(at) = rest.find(['[', '{']) {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            if out.len() > LONGEST || depth > DEEPEST {
                break;
            }
            if rest.starts_with('[') {
                let Some(end) = pairs.get(&(text.len() - rest.len())).map(|end| end - (text.len() - rest.len())) else {
                    out.push('[');
                    rest = &rest[1..];
                    continue;
                };
                self.place(&rest[1..end], out, depth, &mut seen);
                rest = &rest[end + 1..];
                continue;
            }
            // Doppelte Klammern stehen für Text, der nur in Fehlermeldungen gehört.
            if rest.starts_with("{{") {
                if let Some(end) = rest.find("}}").filter(|_| !no_end) {
                    rest = &rest[end + 2..];
                    continue;
                }
                no_end = true;
                out.push_str("{{");
                rest = &rest[2..];
                continue;
            }
            let Some(end) = rest.find('}') else {
                // Ohne Ende bedeutet auch keine weitere etwas, nur eckige zählen noch.
                let found = self.places(rest, out, depth + 1);
                return Seen { filled: seen.filled || found.filled, empty: seen.empty || found.empty, unknown: seen.unknown || found.unknown };
            };
            let mut inside = String::new();
            let found = self.places(&rest[1..end], &mut inside, depth + 1);
            if found.unknown || !found.filled && !found.empty {
                if end > 1 {
                    out.push('{');
                    out.push_str(&inside);
                    out.push('}');
                }
            } else if !found.empty {
                out.push_str(&inside);
            }
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
        seen
    }
    /// Nur eckige Klammern
    fn places(&self, text: &str, out: &mut String, depth: usize) -> Seen {
        let (mut rest, pairs) = (text, pairs(text));
        let mut seen = Seen::default();
        while let Some(at) = rest.find('[').filter(|_| out.len() <= LONGEST && depth <= DEEPEST) {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            match pairs.get(&(text.len() - rest.len())).map(|end| end - (text.len() - rest.len())) {
                Some(end) => {
                    self.place(&rest[1..end], out, depth, &mut seen);
                    rest = &rest[end + 1..];
                }
                None => {
                    out.push('[');
                    rest = &rest[1..];
                }
            }
        }
        out.push_str(rest);
        seen
    }
    fn place(&self, inside: &str, out: &mut String, depth: usize, seen: &mut Seen) {
        let mut name = String::new();
        if inside.starts_with('\\') {
            name.push_str(inside);
        } else {
            self.places(inside, &mut name, depth + 1);
        }
        let is_field = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit()) && name.bytes().any(|byte| byte != b'0');
        let value = match self.record {
            Some(record) if is_field => Some(name.parse().map_or_else(|_| String::new(), |at| record.text(at))),
            _ => self.values.value(&name),
        };
        match value {
            Some(text) => {
                if text.is_empty() { seen.empty = true } else { seen.filled = true }
                out.push_str(&text);
            }
            None => {
                seen.unknown = true;
                out.push('[');
                out.push_str(&name);
                out.push(']');
            }
        }
    }
}
