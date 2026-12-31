// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Suchkarte: beide Felder, die Treffer und welche davon ersetzt werden.
use crate::field::{Field, Look};
use alloc::{collections::BTreeSet, format, string::{String, ToString}, vec::Vec};
use core::ops::Range;
use muster::{compile, from_regex, near_misses, parse, regex::Captures, replacement_from_regex, replacement_to_regex, BlockId, Options, Piece, Search};
use schreibwerk::Document;

/// So viele Muster merkt es sich von selbst.
const PAST: usize = 15;
/// Alles, wovon die Treffer abhängen: Stand des Texts, Muster und Schalter
type Key = (u64, String, [bool; 4]);

pub struct Find {
    pub open: bool,
    pub replace: bool,
    pub regex: bool,
    pub case: bool,
    pub whole: bool,
    pub keep_case: bool,
    pub find: Field,
    pub with: Field,
    pub matches: Vec<Captures>,
    /// Treffer, die beim Ersetzen bleiben, wie sie sind
    pub off: BTreeSet<usize>,
    /// Der ganze Text, in dem gesucht wurde
    pub text: String,
    pub error: Option<String>,
    /// Nichts gefunden, aber diese Zeile passt fast.
    pub near: Option<(usize, &'static str)>,
    /// Kurzer Hinweis, bis sich etwas ändert
    pub note: Option<String>,
    /// Die erste Zeile der Liste
    pub top: usize,
    /// So viele Zeilen der Liste passen hin.
    pub shown: usize,
    /// Selbst gemerkt und zuletzt benutzt: suchen und ersetzen
    pub own: Vec<(String, String)>,
    pub past: Vec<(String, String)>,
    key: Option<Key>,
    /// Beide Felder vor dem Umschalten auf „Regex“ und der Ausdruck, der daraus wurde
    before: Option<[String; 3]>,
}
impl Default for Find {
    fn default() -> Self {
        Find { open: false, replace: false, regex: false, case: false, whole: false, keep_case: false, find: Field::new("", Look::Find), with: Field::new("", Look::Replace(0)), matches: Vec::new(), off: BTreeSet::new(), text: String::new(),
            error: None, near: None, note: None, top: 0, shown: 0, own: Vec::new(), past: Vec::new(), key: None, before: None }
    }
}
impl Find {
    pub fn has_blocks(&self) -> bool {
        !self.regex && parse(&self.find.text).iter().any(|piece| matches!(piece, Piece::Block(_)))
    }
    /// Die Marken mit Nummer: Nummer und Name
    pub fn numbers(&self) -> Vec<(usize, &'static str)> {
        let pieces = if self.regex { Vec::new() } else { parse(&self.find.text) };
        pieces.iter().filter_map(|piece| match piece { Piece::Block(placed) if placed.number > 0 => Some((placed.number, placed.id.block().label)), _ => None }).collect()
    }
    /// Nach jeder Änderung an den Feldern: Welche Nummern es gibt, entscheidet, was beim Ersetzen eine Marke ist.
    pub fn settle(&mut self) {
        self.note = None;
        self.find.look = if self.regex { Look::Plain } else { Look::Find };
        self.with.look = if self.regex { Look::Plain } else { Look::Replace(self.numbers().len()) };
    }
    pub fn load(&mut self, find: &str, with: &str) {
        self.regex = false;
        self.settle();
        self.find.set(find);
        self.settle();
        self.with.set(with);
        self.replace |= !with.is_empty();
    }
    /// Schaltet zwischen „Einfach“ und „Regex“ um und übersetzt dabei beide Felder. Der Fehler ist ein Satz für den Benutzer.
    pub fn turn(&mut self, regex: bool) -> Result<(), String> {
        if regex == self.regex {
            return Ok(());
        }
        let (find, with) = (self.find.text.clone(), self.with.text.clone());
        let (new, new_with) = if regex {
            let compiled = compile(&find)?;
            let with_new = replacement_to_regex(&with, compiled.numbers).ok_or("Zählen und Rechnen beim Ersetzen geht nur bei „Einfach“.")?;
            self.before = Some([find, with, compiled.source.clone()]);
            (compiled.source, with_new)
        } else if let Some([find, with, _]) = self.before.take_if(|before| before[2] == find) {
            (find, with)
        } else {
            let (new, groups) = from_regex(&find).ok_or("Dieser Ausdruck lässt sich nicht in Bausteine übersetzen.")?;
            let with = replacement_from_regex(&with, &groups);
            (new, with)
        };
        self.regex = regex;
        self.settle();
        self.find.set(&new);
        self.settle();
        self.with.set(&new_with);
        Ok(())
    }
    /// Sucht, wenn sich seit dem letzten Mal etwas geändert hat.
    pub fn run(&mut self, doc: &Document, version: u64) {
        let key = (version, self.find.text.clone(), [self.regex, self.case, self.whole, self.open]);
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let fresh = self.key.as_ref().is_none_or(|old| old.0 != version) || self.text.is_empty();
        self.key = Some(key);
        self.matches.clear();
        self.off.clear();
        (self.error, self.near, self.top) = (None, None, 0);
        if self.find.text.is_empty() {
            // Mit leerem Feld braucht es keine Kopie vom Text.
            self.text = String::new();
            return;
        }
        if fresh {
            self.text = doc.rope().slice(0..doc.rope().len());
        }
        match Search::new(&self.find.text, Options { regex: self.regex, match_case: self.case, whole_word: self.whole }) {
            Ok(Some(search)) => {
                self.matches = search.all(&self.text).collect();
                if self.matches.is_empty() && !self.regex && self.open {
                    self.near = near_misses(&self.find.text, &self.text, self.case, 1).first().map(|near| (near.line, near.reason));
                }
            }
            Ok(None) => {}
            Err(text) => self.error = Some(text),
        }
    }
    /// Welcher Treffer gerade markiert ist
    pub fn current(&self, selection: &Range<usize>) -> Option<usize> {
        let at = self.matches.partition_point(|one| one.whole().start < selection.start);
        self.matches[at..].iter().take_while(|one| one.whole().start == selection.start).position(|one| one.whole() == *selection).map(|more| at + more)
    }
    /// Der nächste Treffer neben der Markierung. Am Ende geht es oben weiter.
    pub fn beside(&self, selection: &Range<usize>, back: bool) -> Option<usize> {
        let count = self.matches.len();
        if count == 0 {
            return None;
        }
        Some(match (self.current(selection), back) {
            (Some(at), true) => (at + count - 1) % count,
            (Some(at), false) => (at + 1) % count,
            (None, true) => (self.matches.partition_point(|one| one.whole().start < selection.start) + count - 1) % count,
            (None, false) => self.matches.partition_point(|one| one.whole().start < selection.end) % count,
        })
    }
    /// Rollt die Liste so weit, dass dieser Treffer zu sehen ist.
    pub fn follow(&mut self, at: usize) {
        self.top = self.top.clamp((at + 1).saturating_sub(self.shown.max(1)), at);
    }
    pub fn roll(&mut self, by: isize) {
        self.top = self.top.saturating_add_signed(by).min(self.matches.len().saturating_sub(self.shown));
    }
    pub fn toggle(&mut self, at: usize) {
        if !self.off.remove(&at) {
            self.off.insert(at);
        }
    }
    fn searcher(&self) -> Option<Search> {
        Search::new(&self.find.text, Options { regex: self.regex, match_case: self.case, whole_word: self.whole }).ok()?
    }
    /// Was aus diesem Treffer wird. Gezählt werden nur die, die auch ersetzt werden.
    pub fn expanded(&self, at: usize) -> String {
        let index = at - self.off.range(..at).count();
        self.searcher().map_or(String::new(), |search| search.expand(&self.with.text, &self.text, &self.matches[at], index, self.keep_case))
    }
    pub fn changes(&self) -> Vec<(Range<usize>, String)> {
        let Some(search) = self.searcher() else { return Vec::new() };
        let chosen = self.matches.iter().enumerate().filter(|(at, _)| !self.off.contains(at));
        chosen.enumerate().map(|(index, (_, one))| (one.whole(), search.expand(&self.with.text, &self.text, one, index, self.keep_case))).collect()
    }
    /// Merkt sich das Muster, wenn es eines ist. Einfache Wörter tippt man schneller neu.
    pub fn remember(&mut self) {
        if self.has_blocks() && !self.matches.is_empty() {
            let find = self.find.text.clone();
            self.past.retain(|one| one.0 != find);
            self.past.insert(0, (find, self.with.text.clone()));
            self.past.truncate(PAST);
        }
    }
    /// Der Satz unter dem Feld
    pub fn sentence(&self) -> String {
        if let Some(note) = &self.note {
            return note.clone();
        }
        if let Some((line, reason)) = self.near {
            return format!("Zeile {line} passt fast: {reason}.");
        }
        if self.has_blocks() { muster::describe(&self.find.text) } else { String::new() }
    }
    /// Unten links, `selection` ist die Markierung im Text
    pub fn summary(&self, selection: &Range<usize>) -> String {
        match (&self.error, self.matches.len()) {
            _ if self.find.text.is_empty() => String::new(),
            (Some(text), _) => text.clone(),
            (_, 0) => "Nichts gefunden".to_string(),
            (_, count) => match self.current(selection) {
                Some(at) => format!("{} von {count}", at + 1),
                None => format!("{count} Treffer"),
            },
        }
    }
}
/// Gibt es diese Marke nur einmal am Anfang oder Ende einer Zeile, trifft sie leeren Text. Dann steht in der Liste ihr Name.
pub fn empty_name(find: &Find) -> &'static str {
    let first = parse(&find.find.text).into_iter().find_map(|piece| match piece { Piece::Block(placed) => Some(placed.id), _ => None });
    match first {
        Some(BlockId::EmptyLine) => "leere Zeile",
        Some(BlockId::LineBreak) => "neue Zeile",
        _ => "",
    }
}
