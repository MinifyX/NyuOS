// SPDX-License-Identifier: GPL-2.0-or-later
//! Sucht für das Startmenü nach Dateien und Ordnern des Benutzers, mit seinen Rechten und in einem eigenen Thread, damit das Starten von
//! Programmen nicht darauf wartet. Wird weitergetippt, hört die alte Suche sofort auf.
use crate::{accounts, desktop::start::{self, Found}, fat, security::Token, time::{self, MILLISECOND}, scheduler};
use alloc::{collections::VecDeque, format, string::String, vec, vec::Vec};
use nt::*;

/// So viele Treffer stehen höchstens da, und so viel sieht sich eine Suche höchstens an.
const MOST: usize = 30;
const MOST_ENTRIES: usize = 50_000;
/// Wer schnell tippt, meint nicht jeden Buchstaben einzeln.
const PAUSE: u64 = 80 * MILLISECOND;

/// Namen der sichtbaren Ordner und Dateien darin, und ob es Ordner sind
pub fn list(folder: &str, who: &Token) -> Vec<(String, bool)> {
    visible(folder, who).into_iter().map(|found| (found.name, found.folder)).collect()
}
/// Dasselbe mit Größe und Zeit, aber noch ohne den Ort
fn visible(folder: &str, who: &Token) -> Vec<Found> {
    let mut all = Vec::new();
    let Some(open) = super::files::open(folder, who) else { return all };
    let _ = open.list(|name, entry| {
        let hidden = entry.attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0;
        let name = String::from_utf16_lossy(name.text());
        if hidden || name == "." || name == ".." {
            return false;
        }
        let full = all.try_reserve(1).is_err() || all.len() >= MOST_ENTRIES;
        if !full {
            all.push(Found { name, folder: entry.directory(), size: entry.size(), changed: entry.times()[2], ..Found::default() });
        }
        full
    });
    all
}
/// Wo gesucht wird: im Ordner des Benutzers und in dem, was er von dort auf ein anderes Laufwerk verlegt hat. Dabei steht, wie es in der Liste heißt.
fn roots(home: &str, who: &Token) -> Vec<(String, String)> {
    let mut all = vec![(String::from(home), String::new())];
    for (folder, name) in fat::PLACES {
        let Some(path) = fat::text_value(&format!(r"{home}\{}\={name}", fat::PLACE_KEYS[0]), Some(who)) else { continue };
        let in_home = path.get(..home.len()).is_some_and(|start| start.eq_ignore_ascii_case(home));
        if !path.starts_with('%') && !in_home && !all.iter().any(|one| one.0.eq_ignore_ascii_case(&path)) {
            all.push((path, folder.into()));
        }
    }
    all
}
/// Die besten Treffer unter `roots`, die bessere Übereinstimmung zuerst, dann nach Namen. `None`, wenn `goes_on` es nicht mehr will.
fn find(roots: Vec<(String, String)>, query: &str, who: &Token, goes_on: impl Fn() -> bool) -> Option<Vec<Found>> {
    let mut found: Vec<(u8, String, Found)> = Vec::new();
    let own: String = roots.first().map_or(String::new(), |root| root.0.rsplit('\\').next().unwrap_or("").into());
    let mut folders = VecDeque::from(roots);
    let mut left = MOST_ENTRIES;
    while let Some((folder, shown)) = folders.pop_front() {
        if !goes_on() {
            return None;
        }
        for one in visible(&folder, who) {
            left = left.saturating_sub(1);
            // Was Programme sich merken, sucht hier niemand.
            if one.folder && shown.is_empty() && ["AppData", "Registry"].iter().any(|own| one.name.eq_ignore_ascii_case(own)) {
                continue;
            }
            let path = format!("{folder}\\{}", one.name);
            if one.folder {
                folders.push_back((path.clone(), if shown.is_empty() { one.name.clone() } else { format!("{shown} › {}", one.name) }));
            }
            if let Some(rank) = start::rank(&one.name, query) {
                let about = if shown.is_empty() { own.clone() } else { shown.clone() };
                found.push((rank, one.name.to_lowercase(), Found { path, about, ..one }));
            }
        }
        if found.len() > 4 * MOST {
            found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
            found.truncate(MOST);
        }
        if left == 0 {
            break;
        }
    }
    found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    found.truncate(MOST);
    Some(found.into_iter().map(|found| found.2).collect())
}

pub fn serve() {
    loop {
        start::SEARCHING.wait(u64::MAX);
        let (number, query) = start::search_for();
        if query.is_empty() {
            continue;
        }
        scheduler::sleep_until(time::now() + PAUSE);
        let user = accounts::current();
        if let Some(files) = find(roots(&user.home(), &user.token()), &query, &user.token(), || start::is_searching(number)) {
            start::set_files(number, files);
        }
    }
}

/// Mit echten Ordnern: Verstecktes und die Registry bleiben weg, der bessere Treffer steht vorn.
#[cfg(feature = "selftest")]
pub fn test_disk() {
    use crate::fat::{self, Request};
    let user = accounts::current();
    let (home, who) = (user.home(), user.token());
    let make = |name: &str, folder: bool, attributes: u32| {
        let options = if folder { FILE_DIRECTORY_FILE } else { 0 };
        let request = Request { access: access::FILE_READ_DATA, disposition: FILE_OPEN_IF, options, attributes, ..Request::reading() };
        fat::open_as(&format!("{home}\\{name}").encode_utf16().collect::<Vec<_>>(), Some(&who), &request).unwrap();
    };
    for (name, folder, attributes) in [("Dokumente", true, 0), (r"Dokumente\Schule", true, 0), (r"Dokumente\Schule\Suchprobe 2.txt", false, 0), (r"Dokumente\Meine suchprobe.txt", false, 0),
        (r"Dokumente\Versteckte Suchprobe.txt", false, FILE_ATTRIBUTE_HIDDEN), (r"AppData\Suchprobe.txt", false, 0), ("Suchprobe Ordner", true, 0), ("Versuchprobe.txt", false, 0)] {
        make(name, folder, attributes);
    }
    let found = find(roots(&home, &who), "suchprobe", &who, || true).unwrap();
    let texts: Vec<(&str, &str)> = found.iter().map(|file| (&*file.name, &*file.about)).collect();
    let own = home.rsplit('\\').next().unwrap();
    assert!(texts == [("Suchprobe 2.txt", "Dokumente › Schule"), ("Suchprobe Ordner", own), ("Meine suchprobe.txt", "Dokumente"), ("Versuchprobe.txt", own)], "{texts:?}");
    assert!(found[0].path == format!(r"{home}\Dokumente\Schule\Suchprobe 2.txt") && find(roots(&home, &who), "suchprobe", &who, || false).is_none());
}
