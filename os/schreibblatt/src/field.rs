// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Feld mit einer Zeile Text. In den Feldern der Suche stehen darin Marken: Eine Marke ist im Text `{Zahl:4}`, zu sehen ist „Zahl, 4-stellig“.
use alloc::{format, string::{String, ToString}, vec::Vec};
use core::ops::Range;
use muster::{choices, parse, parse_replacement, BlockId, Insert, Piece};

/// Was `{…}` in diesem Feld heißt
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Look {
    #[default]
    Plain,
    Find,
    /// So viele Nummern gibt es zum Einsetzen
    Replace(usize),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub label: String,
    /// Steht als kleine Zahl davor
    pub number: Option<usize>,
}
/// Ein Zeichen oder eine Marke. Die Schreibstelle steht nur dazwischen.
#[derive(Clone, Debug, PartialEq)]
pub struct Atom {
    pub at: Range<usize>,
    pub chip: Option<Chip>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    pub text: String,
    pub caret: usize,
    pub anchor: usize,
    pub look: Look,
}
impl Field {
    pub fn new(text: &str, look: Look) -> Field {
        Field { text: text.into(), caret: text.len(), anchor: text.len(), look }
    }
    pub fn set(&mut self, text: &str) {
        *self = Field::new(text, self.look);
    }
    pub fn selected(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }
    pub fn atoms(&self) -> Vec<Atom> {
        let mut out = Vec::new();
        let plain = |range: Range<usize>, out: &mut Vec<Atom>| {
            out.extend(self.text[range.clone()].char_indices().map(|(i, c)| Atom { at: range.start + i..range.start + i + c.len_utf8(), chip: None }));
        };
        match self.look {
            Look::Plain => plain(0..self.text.len(), &mut out),
            Look::Find => for piece in parse(&self.text) {
                match piece {
                    Piece::Text(range) => plain(range, &mut out),
                    Piece::Block(placed) => {
                        let extra = match placed.id {
                            BlockId::Number if !placed.extra.is_empty() => format!(", {}-stellig", placed.extra.replace('-', " bis ")),
                            BlockId::OneOf => format!(" {}", choices(&placed.extra).join(", ")),
                            _ => String::new(),
                        };
                        let label = format!("{}{extra}{}", placed.id.block().label, if placed.optional { "?" } else { "" });
                        out.push(Atom { at: placed.at, chip: Some(Chip { label, number: (placed.number > 0).then_some(placed.number) }) });
                    }
                }
            },
            Look::Replace(numbers) => {
                let mut at = 0;
                while at < self.text.len() {
                    let (len, chip) = insert_at(&self.text[at..], numbers);
                    out.push(Atom { at: at..at + len, chip });
                    at += len;
                }
            }
        }
        out
    }
    /// Ersetzt die Markierung. Umbrüche passen nicht in eine Zeile.
    pub fn insert(&mut self, text: &str) {
        let clean: String = text.chars().filter(|c| !c.is_control() || *c == '\t').collect();
        let range = self.selected();
        self.text.replace_range(range.clone(), &clean);
        self.caret = range.start + clean.len();
        // Mit der letzten Klammer wird alles davor zur Marke, dann steht man dahinter.
        if let Some(atom) = self.atoms().into_iter().find(|atom| atom.at.start < self.caret && self.caret < atom.at.end) {
            self.caret = atom.at.end;
        }
        self.anchor = self.caret;
    }
    pub fn go(&mut self, to: usize, extend: bool) {
        self.caret = to.min(self.text.len());
        if !extend {
            self.anchor = self.caret;
        }
    }
    /// Ein Zeichen oder eine Marke weiter, mit `word` bis zum Ende des Worts
    pub fn step(&self, forward: bool, word: bool) -> usize {
        let letter = |atom: &Atom| atom.chip.is_none() && self.text[atom.at.clone()].chars().all(char::is_alphanumeric);
        let mut atoms = self.atoms();
        if forward {
            atoms.retain(|atom| atom.at.start >= self.caret);
        } else {
            atoms.retain(|atom| atom.at.end <= self.caret);
            atoms.reverse();
        }
        let side = |atom: &Atom| if forward { atom.at.end } else { atom.at.start };
        let mut rest = atoms.iter().peekable();
        let Some(first) = rest.next() else { return self.caret };
        let mut to = side(first);
        while let Some(next) = rest.next_if(|next| word && letter(first) && letter(next)) {
            to = side(next);
        }
        to
    }
    pub fn erase(&mut self, forward: bool, word: bool) {
        let mut range = self.selected();
        if range.is_empty() {
            let to = self.step(forward, word);
            range = range.start.min(to)..range.start.max(to);
        }
        self.text.replace_range(range.clone(), "");
        self.go(range.start, false);
        // Rückt dabei etwas zu einer Marke zusammen, steht man dahinter.
        self.insert("");
    }
    /// Tauscht die Marke bei `at` aus.
    pub fn swap(&mut self, at: Range<usize>, new: &str) {
        self.text.replace_range(at.clone(), new);
        self.go(at.start + new.len(), false);
    }
}

/// Was beim Ersetzen am Anfang von `rest` steht und wie lang es ist
fn insert_at(rest: &str, numbers: usize) -> (usize, Option<Chip>) {
    let chip = || {
        let inner = rest.strip_prefix('{')?;
        let end = inner.find(['{', '}']).filter(|end| inner.as_bytes()[*end] == b'}')?;
        let part = &rest[..end + 2];
        let label = match parse_replacement(part, numbers).pop()? {
            Insert::Number(which, add) => {
                let which = if which == 0 { "Alles".into() } else { which.to_string() };
                if add == 0 { which } else { format!("{which}{add:+}") }
            }
            Insert::Count(1) => "Nr".into(),
            Insert::Count(first) => format!("Nr ab {first}"),
            Insert::Text(text) if text == "\t" => "Tab".into(),
            Insert::Text(text) if text == "\n" => "Neue Zeile".into(),
            Insert::Text(_) => return None,
        };
        Some((part.len(), Some(Chip { label, number: None })))
    };
    chip().unwrap_or((rest.chars().next().map_or(1, char::len_utf8), None))
}
