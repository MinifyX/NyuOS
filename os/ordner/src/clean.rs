// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufräumen: was alt genug ist, um wegzukönnen, und wann es von selbst geschieht. Gelöscht wird endgültig, deshalb gilt im Zweifel immer: Es bleibt liegen.
use crate::{names::join, Path};
use alloc::{format, string::String, vec, vec::Vec};

/// Ein Tag in Einheiten von 100 ns, so zählen auch die Zeiten der Dateien.
pub const DAY: u64 = 864_000_000_000;
/// So lange ist eine temporäre Datei tabu.
pub const TEMP_DAYS: u64 = 7;
/// So lange liegt eine Installationsdatei mindestens unter „Downloads“.
pub const SETUP_DAYS: u64 = 30;
/// Zur Auswahl, wie lange etwas im Papierkorb bleibt
pub const BIN_DAYS: [u32; 5] = [7, 14, 30, 60, 90];
/// Mehr merkt es sich nicht zu einem Eintrag. Ein so großer Ordner bleibt liegen.
const MOST: usize = 200_000;

pub struct Entry {
    pub name: Path,
    pub folder: bool,
    pub link: bool,
    pub size: u64,
    /// Angelegt oder geändert, das Spätere. Wer etwas auspackt, legt alte Dateien neu an.
    pub time: u64,
}
pub trait Disk {
    /// `None`, wenn es sich nicht ganz lesen lässt
    fn list(&mut self, folder: &[u16]) -> Option<Vec<Entry>>;
    /// Hat diese Datei gerade niemand offen, und darf sie weg?
    fn is_free(&mut self, file: &[u16]) -> bool;
    fn remove(&mut self, path: &[u16], folder: bool) -> bool;
}
/// Etwas, das weg kann
#[derive(Clone, Debug, PartialEq)]
pub struct Rest {
    pub path: Path,
    pub folder: bool,
    pub size: u64,
    pub files: u32,
    pub time: u64,
}
/// Alles in einem Eintrag, Ordner vor ihrem Inhalt. `None`, sobald etwas darin neuer als `limit` oder eine Verknüpfung ist oder sich nicht lesen lässt.
fn inside(disk: &mut impl Disk, rest: &Rest, limit: u64) -> Option<(Rest, Vec<(Path, bool)>)> {
    let mut sum = Rest { size: 0, files: 0, time: 0, ..rest.clone() };
    let mut all = vec![(rest.path.clone(), rest.folder)];
    if !rest.folder {
        return (rest.time <= limit).then(|| (rest.clone(), all));
    }
    let mut at = 0;
    while at < all.len() {
        let (path, folder) = all[at].clone();
        at += 1;
        for entry in if folder { disk.list(&path)? } else { Vec::new() } {
            if entry.link || entry.time > limit || all.len() >= MOST {
                return None;
            }
            sum.time = sum.time.max(entry.time);
            if !entry.folder {
                sum.size = sum.size.saturating_add(entry.size);
                sum.files += 1;
            }
            all.push((join(&path, &entry.name), entry.folder));
        }
    }
    Some((sum, all))
}
/// Was direkt in diesem Ordner liegt und samt Inhalt seit `limit` unberührt ist. `fits` entscheidet nach Name und Ordner.
/// Ein Programm legt oft einen ganzen Ordner an. Ist daran etwas neu oder offen, bleibt er ganz.
pub fn old(disk: &mut impl Disk, folder: &[u16], limit: u64, fits: impl Fn(&Entry) -> bool) -> Vec<Rest> {
    let mut found = Vec::new();
    for entry in disk.list(folder).unwrap_or_default() {
        if entry.link || entry.time > limit || !fits(&entry) {
            continue;
        }
        let rest = Rest { path: join(folder, &entry.name), folder: entry.folder, size: entry.size, files: 1, time: entry.time };
        let Some((mut sum, all)) = inside(disk, &rest, limit) else { continue };
        sum.time = sum.time.max(entry.time);
        if all.iter().all(|(path, folder)| *folder || disk.is_free(path)) {
            found.push(sum);
        }
    }
    found.sort_by_key(|rest| core::cmp::Reverse(rest.size));
    found
}
/// Löscht einen Eintrag, wenn er immer noch alt und frei ist. Liefert, wie viel in wie vielen Dateien weg ist.
pub fn erase(disk: &mut impl Disk, rest: &Rest, limit: u64) -> (u64, u32) {
    // Seit dem Suchen können Stunden vergangen sein.
    let (name, parent) = match rest.path.iter().rposition(|&unit| unit == 92) {
        Some(at) => (&rest.path[at + 1..], &rest.path[..at]),
        None => return (0, 0),
    };
    let now = disk.list(parent).unwrap_or_default().into_iter().find(|entry| entry.name == name);
    let Some(now) = now.filter(|entry| entry.folder == rest.folder && !entry.link && entry.time <= limit) else { return (0, 0) };
    let Some((sum, all)) = inside(disk, &Rest { size: now.size, files: 1, time: now.time, ..rest.clone() }, limit) else { return (0, 0) };
    if !all.iter().all(|(path, folder)| *folder || disk.is_free(path)) {
        return (0, 0);
    }
    // Rückwärts sind die Ordner leer, wenn sie an der Reihe sind.
    let mut good = true;
    for (path, folder) in all.iter().rev() {
        good &= disk.remove(path, *folder);
    }
    if good { (sum.size, sum.files) } else { (0, 0) }
}
/// Eine Installationsdatei, nach ihrer Endung
pub fn is_setup(entry: &Entry) -> bool {
    let name = crate::names::text(&entry.name).to_lowercase();
    !entry.folder && [".exe", ".msi", ".msix", ".msixbundle", ".appx", ".appxbundle"].iter().any(|end| name.ends_with(end))
}

/// So lange nach einer Änderung in den Einstellungen räumt es nicht von selbst auf.
const CALM: u64 = DAY / 24 / 6;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum When {
    Never,
    /// Sobald es auf einem Laufwerk knapp wird
    Tight,
    Weekly,
}
/// Was von selbst geschieht. Ab Werk nichts.
#[derive(Clone, PartialEq, Debug)]
pub struct Plan {
    pub when: When,
    pub temp: bool,
    pub bin: bool,
    /// So viele Tage bleibt etwas im Papierkorb.
    pub days: u32,
    pub browsers: bool,
    /// Wann es zuletzt geändert wurde
    pub changed: u64,
}
impl Default for Plan {
    fn default() -> Self {
        Plan { when: When::Never, temp: true, bin: true, days: 30, browsers: false, changed: 0 }
    }
}
impl Plan {
    /// Unter diesem Namen steht er in `nt::space::KEY`, je Zeile eine Einstellung.
    pub const NAME: &str = "Aufräumen";
    pub fn read(lines: &[String]) -> Self {
        let mut plan = Plan::default();
        for (name, value) in lines.iter().filter_map(|line| line.split_once(' ')) {
            if name == "Geändert" {
                plan.changed = value.parse().unwrap_or(0);
            }
            let Ok(value) = value.parse::<u32>() else { continue };
            match name {
                "Wann" => plan.when = [When::Never, When::Tight, When::Weekly].get(value as usize).copied().unwrap_or(When::Never),
                "Temporär" => plan.temp = value == 1,
                "Papierkorb" => plan.bin = value == 1,
                "Tage" if BIN_DAYS.contains(&value) => plan.days = value,
                "Browser" => plan.browsers = value == 1,
                _ => {}
            }
        }
        plan
    }
    pub fn lines(&self) -> Vec<String> {
        [("Wann", self.when as u64), ("Temporär", self.temp.into()), ("Papierkorb", self.bin.into()), ("Tage", self.days.into()), ("Browser", self.browsers.into()), ("Geändert", self.changed)]
            .map(|(name, value)| format!("{name} {value}")).into()
    }
    /// Ist es wieder so weit? `last` ist das letzte Mal, 0 = noch nie. Bei wenig Platz höchstens einmal am Tag, sonst fände es nur nichts.
    pub fn is_due(&self, last: u64, now: u64, tight: bool) -> bool {
        // Steht die Uhr falsch, wartet es lieber. Wer gerade erst einstellt, was weg darf, soll dafür Zeit haben.
        let since = now.saturating_sub(last);
        (self.temp || self.bin || self.browsers) && now.saturating_sub(self.changed) >= CALM && match self.when {
            When::Never => false,
            When::Tight => tight && since >= DAY,
            When::Weekly => since >= 7 * DAY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::{text, units};
    use std::collections::BTreeMap;

    /// Pfad: Ordner, Zeit, offen, Verknüpfung
    #[derive(Default)]
    struct Fake(BTreeMap<String, (bool, u64, bool, bool)>);
    impl Fake {
        fn new(all: &[(&str, bool, u64)]) -> Self {
            Fake(all.iter().map(|&(path, folder, time)| (path.into(), (folder, time, false, false))).collect())
        }
        fn left(&self) -> Vec<&str> {
            self.0.keys().map(|path| &path[..]).collect()
        }
    }
    impl Disk for Fake {
        fn list(&mut self, folder: &[u16]) -> Option<Vec<Entry>> {
            let start = text(folder) + "\\";
            Some(self.0.iter().filter_map(|(path, &(folder, time, _, link))| {
                let name = path.strip_prefix(&start).filter(|name| !name.contains('\\'))?;
                Some(Entry { name: units(name), folder, link, size: 10, time })
            }).collect())
        }
        fn is_free(&mut self, file: &[u16]) -> bool {
            !self.0[&text(file)].2
        }
        fn remove(&mut self, path: &[u16], folder: bool) -> bool {
            assert!(!folder || self.list(path).unwrap().is_empty(), "{} ist nicht leer", text(path));
            self.0.remove(&text(path)).is_some()
        }
    }
    const ALL: &[(&str, bool, u64)] = &[(r"T\alt.tmp", false, 5), (r"T\neu.tmp", false, 50), (r"T\a", true, 1), (r"T\a\b", true, 2), (r"T\a\b\c", false, 9), (r"T\d", true, 1), (r"T\d\alt", false, 1), (r"T\d\neu", false, 11)];
    fn names(rests: &[Rest]) -> Vec<String> {
        rests.iter().map(|rest| text(&rest.path)).collect()
    }
    #[test]
    fn only_old_things_go() {
        let (mut disk, folder) = (Fake::new(ALL), units("T"));
        let found = old(&mut disk, &folder, 10, |_| true);
        // In `d` ist etwas neu, deshalb bleibt auch das Alte darin.
        assert_eq!(names(&found), [r"T\a", r"T\alt.tmp"]);
        assert_eq!((found[0].size, found[0].files, found[0].time), (10, 1, 9));
        assert_eq!(found.iter().map(|rest| erase(&mut disk, rest, 10)).collect::<Vec<_>>(), [(10, 1), (10, 1)]);
        assert_eq!(disk.left(), [r"T\d", r"T\d\alt", r"T\d\neu", r"T\neu.tmp"]);
    }
    #[test]
    fn what_is_open_or_linked_stays() {
        let mut disk = Fake::new(ALL);
        disk.0.get_mut(r"T\a\b\c").unwrap().2 = true;
        disk.0.get_mut(r"T\alt.tmp").unwrap().3 = true;
        assert!(old(&mut disk, &units("T"), 10, |_| true).is_empty());
    }
    #[test]
    fn it_looks_again_before_erasing() {
        type Change = fn(&mut Fake);
        let changes: [Change; 5] = [|disk| disk.0.get_mut(r"T\a\b\c").unwrap().1 = 60, |disk| disk.0.get_mut(r"T\a\b\c").unwrap().2 = true, |disk| disk.0.get_mut(r"T\a").unwrap().3 = true,
            |disk| { disk.0.insert(r"T\a\frisch".into(), (false, 60, false, false)); }, |disk| disk.0.get_mut(r"T\a\b").unwrap().3 = true];
        for change in changes {
            let mut disk = Fake::new(ALL);
            let found = old(&mut disk, &units("T"), 10, |entry| entry.folder);
            change(&mut disk);
            let before = disk.0.len();
            assert_eq!((names(&found), erase(&mut disk, &found[0], 10), disk.0.len()), (vec![String::from(r"T\a")], (0, 0), before));
        }
    }
    #[test]
    fn setups() {
        let entry = |name: &str, folder| Entry { name: units(name), folder, link: false, size: 0, time: 0 };
        assert!(is_setup(&entry("Setup.EXE", false)) && is_setup(&entry("a.msi", false)) && !is_setup(&entry("a.exe", true)) && !is_setup(&entry("exe", false)) && !is_setup(&entry("a.exe.txt", false)));
    }
    #[test]
    fn plans() {
        let plan = Plan { when: When::Weekly, temp: false, bin: true, days: 14, browsers: true, changed: 5 << 40 };
        assert_eq!(Plan::read(&plan.lines()), plan);
        assert_eq!(Plan::read(&["Wann 9".into(), "Tage 0".into(), "Unsinn".into(), "Browser x".into()]), Plan::default());
        assert!(!Plan::default().is_due(0, 100 * DAY, true));
        assert!(plan.is_due(0, 100 * DAY, false) && !plan.is_due(94 * DAY, 100 * DAY, true) && plan.is_due(93 * DAY, 100 * DAY, false) && !plan.is_due(200 * DAY, 100 * DAY, true));
        let tight = Plan { when: When::Tight, ..plan };
        assert!(tight.is_due(0, 100 * DAY, true) && !tight.is_due(0, 100 * DAY, false) && !tight.is_due(100 * DAY - 1, 100 * DAY, true));
        assert!(!Plan { changed: 100 * DAY - CALM + 1, ..tight.clone() }.is_due(0, 100 * DAY, true) && Plan { changed: 100 * DAY - CALM, ..tight.clone() }.is_due(0, 100 * DAY, true));
        assert!(!Plan { temp: false, bin: false, browsers: false, ..tight }.is_due(0, 100 * DAY, true));
    }
}
