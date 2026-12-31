// SPDX-License-Identifier: GPL-2.0-or-later
//! Was sich in einem Ordner getan hat, und wann eine Automation sich nur noch selbst auslöst
use alloc::{collections::{BTreeMap, BTreeSet, VecDeque}, string::{String, ToString}, vec::Vec};

/// Was gerade noch lädt, heißt so. Erst danach bekommt es seinen richtigen Namen.
const LOADING: [&str; 7] = ["crdownload", "part", "partial", "download", "opdownload", "tmp", "neu"];

/// Ein Ordner, in dem auf neue Dateien gewartet wird
#[derive(Default)]
pub struct Seen {
    known: BTreeSet<String>,
    /// Neu, aber vielleicht noch nicht fertig: Größe und Zeit beim letzten Nachsehen
    open: BTreeMap<String, (u64, u64)>,
    began: bool,
}
impl Seen {
    /// `now` sind Name, Größe und Zeit von allem, was jetzt da ist. Zurück kommt, was neu und fertig geschrieben ist. Was beim ersten Mal da ist, zählt nicht.
    pub fn look(&mut self, now: &[(String, u64, u64)], mut is_free: impl FnMut(&str) -> bool) -> Vec<String> {
        let there: BTreeSet<String> = now.iter().map(|one| one.0.to_lowercase()).collect();
        self.known.retain(|name| there.contains(name));
        self.open.retain(|name, _| there.contains(name));
        let mut new = Vec::new();
        for (name, size, time) in now {
            let key = name.to_lowercase();
            if self.known.contains(&key) || LOADING.contains(&crate::place::ending(&key)) {
                continue;
            }
            if !self.began {
                self.known.insert(key);
            } else if self.open.get(&key) == Some(&(*size, *time)) && is_free(name) {
                self.open.remove(&key);
                self.known.insert(key);
                new.push(name.to_string());
            } else {
                self.open.insert(key, (*size, *time));
            }
        }
        self.began = true;
        new
    }
    /// Wartet hier noch etwas darauf, fertig zu werden?
    pub fn is_waiting(&self) -> bool {
        !self.open.is_empty()
    }
    /// Das hat die Automation selbst hierher gelegt.
    pub fn skip(&mut self, name: &str) {
        self.open.remove(&name.to_lowercase());
        self.known.insert(name.to_lowercase());
    }
}
/// Zählt, wie oft eine Automation startet.
#[derive(Default)]
pub struct Pace(VecDeque<i64>);
impl Pace {
    const TIMES: usize = 60;
    const SECONDS: i64 = 300;
    /// Wieder ein Start. `true`: So oft kann es nur sein, dass sie sich selbst auslöst.
    pub fn starts(&mut self, now: i64) -> bool {
        self.0.push_back(now);
        while self.0.front().is_some_and(|first| now - first > Self::SECONDS || now < *first) {
            self.0.pop_front();
        }
        self.0.len() > Self::TIMES
    }
}
