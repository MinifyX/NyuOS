// SPDX-License-Identifier: GPL-2.0-or-later
//! Was gerade in der Registry steht, und wie man nach einer Änderung wieder dorthin kommt
use crate::{Change, What};
use alloc::{collections::BTreeSet, format, string::String, vec, vec::Vec};

/// Ein Zweig hat zu viel darin, um ihn zu sichern. (ERROR_FILE_TOO_LARGE)
pub const LARGE: u32 = 223;
/// So viele Schlüssel und Werte sichert ein gelöschter Zweig höchstens.
const MOST: usize = 20_000;
const MOST_BYTES: usize = 32 << 20;

/// Art und Inhalt
pub type Data = (u32, Vec<u8>);
/// Die Registry, oder in den Tests etwas, das so tut. Namen kommen vollständig, zum Beispiel `HKEY_CURRENT_USER\Software`.
pub trait Store {
    fn has(&self, key: &str) -> Result<bool, u32>;
    fn value(&self, key: &str, name: &str) -> Result<Option<Data>, u32>;
    fn values(&self, key: &str) -> Result<Vec<(String, Data)>, u32>;
    fn keys(&self, key: &str) -> Result<Vec<String>, u32>;
    fn change(&mut self, change: &Change) -> Result<(), u32>;
}
/// Was an der Stelle einer Änderung jetzt steht
#[derive(Clone, Debug, PartialEq)]
pub enum Before {
    Nothing,
    /// Den Schlüssel gibt es, mit so vielen Schlüsseln und Werten direkt darin.
    Key(usize, usize),
    Value(u32, Vec<u8>),
    /// Lesen ging nicht.
    Hidden(u32),
}
impl Before {
    pub fn of(store: &impl Store, change: &Change) -> Before {
        let look = || Ok(match change.name() {
            Some(name) => store.value(&change.key, name)?.map_or(Before::Nothing, |(kind, data)| Before::Value(kind, data)),
            None if store.has(&change.key)? => Before::Key(store.keys(&change.key)?.len(), store.values(&change.key)?.len()),
            None => Before::Nothing,
        });
        look().unwrap_or_else(Before::Hidden)
    }
    /// Steht es schon so da?
    pub fn is_same(&self, what: &What) -> bool {
        match (self, what) {
            (Before::Nothing, What::DropKey | What::DropValue { .. }) | (Before::Key(..), What::Key) => true,
            (Before::Value(old, before), What::Value { kind, data, .. }) => old == kind && before == data,
            _ => false,
        }
    }
}
/// Welche Änderungen davon abhängen, was die Datei weiter oben tut. Für sie sagt der Stand von jetzt nichts: Löscht sie erst den Schlüssel, muss
/// auch ein Wert wieder hinein, der schon genau so dasteht.
pub fn bound(changes: &[Change]) -> Vec<bool> {
    // Unter HKEY_CLASSES_ROOT liegen zwei andere Zweige, das gilt hier als derselbe Ort.
    let place = |key: &str| {
        let key = key.to_lowercase();
        [r"hkey_local_machine\software\classes", r"hkey_current_user\software\classes"].iter().find_map(|top| key.strip_prefix(top).filter(|rest| rest.is_empty() || rest.starts_with('\\')))
            .map(|rest| format!("hkey_classes_root{rest}")).unwrap_or(key)
    };
    // Ein Nullzeichen trennt Schlüssel und Wert, und `\` steht hinter jedem Schlüssel: So stehen alle darin beieinander.
    let (mut dropped, mut touched) = (BTreeSet::new(), BTreeSet::new());
    changes.iter().map(|one| {
        let key = place(&one.key) + "\\";
        let gone = key.match_indices('\\').any(|(at, _)| dropped.contains(&key[..=at]));
        let named = |name: &str| format!("{key}\0{}", name.to_lowercase());
        let own = match &one.what {
            What::DropKey => touched.range(key.clone()..).next().is_some_and(|next: &String| next.starts_with(&key)),
            What::Key => false,
            What::Value { name, .. } | What::DropValue { name } => touched.contains(&named(name)),
        };
        touched.insert(one.name().map_or_else(|| key.clone(), named));
        if one.what == What::DropKey {
            dropped.insert(key);
        }
        gone || own
    }).collect()
}
/// Liegt `key` in `top` oder ist es selbst?
fn is_in(key: &str, top: &str) -> bool {
    let (key, top) = (key.to_lowercase(), top.to_lowercase());
    key.strip_prefix(&top[..]).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}
fn change(key: &str, what: What) -> Change {
    Change { key: key.into(), what, lines: 0..1 }
}
/// Schreibt einen ganzen Zweig auf, höchstens so viele Schlüssel und Werte.
pub fn dump(store: &impl Store, top: &str, out: &mut Vec<Change>, most: usize) -> Result<(), u32> {
    let (mut open, mut bytes, from) = (vec![String::from(top)], 0, out.len());
    while let Some(key) = open.pop() {
        out.push(change(&key, What::Key));
        for (name, (kind, data)) in store.values(&key)? {
            bytes += data.len();
            out.push(change(&key, What::Value { name, kind, data }));
        }
        // Wie bei Windows nach dem Alphabet
        let mut keys = store.keys(&key)?;
        keys.sort_by_cached_key(|key| key.to_uppercase());
        open.extend(keys.into_iter().rev().map(|name| format!("{key}\\{name}")));
        if out.len() - from + open.len() > most || most == MOST && bytes > MOST_BYTES {
            return Err(LARGE);
        }
    }
    Ok(())
}
/// Der oberste Schlüssel auf dem Weg dorthin, den es noch nicht gibt
fn missing<'a>(store: &impl Store, key: &'a str) -> Result<Option<&'a str>, u32> {
    for (at, _) in key.match_indices('\\').skip(1).chain([(key.len(), "")]) {
        if !store.has(&key[..at])? {
            return Ok(Some(&key[..at]));
        }
    }
    Ok(None)
}
/// Womit nach diesen Änderungen wieder alles so ist wie jetzt. Aufrufen, bevor sich etwas ändert.
pub fn undo(store: &impl Store, changes: &[Change]) -> Result<Vec<Change>, u32> {
    let mut out: Vec<Change> = Vec::new();
    // Ganze Zweige zuerst: Was darin liegt, ist damit schon gesichert.
    let mut tops: Vec<&str> = Vec::new();
    let mut whole: Vec<&str> = changes.iter().filter(|one| one.what == What::DropKey).map(|one| &one.key[..]).collect();
    whole.sort_by_key(|key| key.len());
    for key in whole {
        if !tops.iter().any(|top| is_in(key, top)) && store.has(key)? {
            tops.push(key);
            out.push(change(key, What::DropKey));
            dump(store, key, &mut out, MOST)?;
        }
    }
    let mut seen = BTreeSet::new();
    for one in changes {
        if tops.iter().any(|top| is_in(&one.key, top)) || one.what == What::DropKey {
            continue;
        }
        if let Some(new) = missing(store, &one.key)? {
            if !one.deletes() {
                tops.push(new);
                out.push(change(new, What::DropKey));
            }
            continue;
        }
        let Some(name) = one.name() else { continue };
        let place = (one.key.to_lowercase(), name.to_lowercase());
        if seen.insert(place) {
            out.push(change(&one.key, match store.value(&one.key, name)? {
                Some((kind, data)) => What::Value { name: name.into(), kind, data },
                None => What::DropValue { name: name.into() },
            }));
        }
    }
    Ok(out)
}
