// SPDX-License-Identifier: GPL-2.0-or-later
//! Sucht für das Startmenü nach Dateien und Ordnern des Benutzers, mit seinen Rechten und in einem eigenen Thread, damit das Starten von
//! Programmen nicht darauf wartet. Wird weitergetippt, hört die alte Suche sofort auf.
use crate::{accounts, desktop::start::{self, Found}, fat, security::Token, time::{self, MILLISECOND}, scheduler};
use alloc::{collections::VecDeque, format, string::String, vec, vec::Vec};
use nt::*;
use ordner::tags::{searched, title, Query, Tags};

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

/// So viele Tags stehen höchstens über den Dateien.
const MOST_TAGS: usize = 4;
/// Was der Benutzer in „Dateien“ an Tags vergeben hat
fn labels(home: &str, who: &Token) -> Tags {
    let bytes = super::files::open(&format!(r"{home}\AppData\Local\NyuOS\Tags.txt"), who).filter(|file| file.entry().size() < 32 << 20).and_then(|file| file.load().ok());
    bytes.and_then(|bytes| Tags::read(core::str::from_utf8(&bytes).ok()?)).unwrap_or_default()
}
/// Eine Datei mit Tag. `None`: Es gibt sie nicht, oder sie liegt auf einem anderen Rechner.
fn tagged(path: &str, home: &str, tags: &Tags, who: &Token) -> Option<Found> {
    let request = fat::Request { access: access::FILE_READ_ATTRIBUTES, ..fat::Request::reading() };
    let entry = fat::open_as(&path.encode_utf16().collect::<Vec<_>>(), Some(who), &request).ok()?.0.entry();
    let (folder, name) = path.rsplit_once('\\')?;
    let inside = folder.get(..home.len()).filter(|start| start.eq_ignore_ascii_case(home)).map(|_| folder[home.len()..].trim_start_matches('\\'));
    let about = match inside {
        Some("") => home.rsplit('\\').next().unwrap_or("").into(),
        Some(inside) => inside.replace('\\', " › "),
        None => folder.into(),
    };
    Some(Found { name: name.into(), path: path.into(), about, folder: entry.directory(), size: entry.size(), changed: entry.times()[2], tags: named(tags, path), tag: None })
}
fn named(tags: &Tags, path: &str) -> Vec<(String, u32)> {
    tags.of(path).into_iter().map(|tag| (tag.name.clone(), tag.color)).collect()
}
/// Ein Treffer für diese Suche nach Tags, er führt zu „Dateien“.
fn offer(tags: &Tags, query: &str) -> Option<Found> {
    let wanted = Query::read(query)?;
    let all = tags.matching(&wanted);
    let color = wanted.with.first().and_then(|name| tags.position(name)).map_or(ordner::tags::COLORS[6], |at| tags.all[at].color);
    let name = |path: &Vec<u16>| (String::from_utf16_lossy(ordner::names::name(path)), false);
    let about = match all.len() {
        0 => "Tag, noch keine Datei".into(),
        1 => "Tag, 1 Datei".into(),
        count => format!("Tag, {count} Dateien"),
    };
    Some(Found { name: title(query), path: query.into(), about, tag: Some((color, all.iter().take(30).map(name).collect(), all.len())), ..Found::default() })
}
/// Alles zu dem, was im Feld steht: mit `#` Tags und was sie trägt, sonst Dateien und davor Tags, die so heißen
fn look(home: &str, who: &Token, query: &str, goes_on: impl Fn() -> bool) -> Option<Vec<Found>> {
    let tags = labels(home, who);
    let last = query.split_whitespace().last().unwrap_or("");
    if !query.starts_with(['#', '-']) || !query.contains('#') {
        let mut files = find(roots(home, who), query, who, goes_on)?;
        files.iter_mut().for_each(|file| file.tags = named(&tags, &file.path));
        let wanted = |name: &str| query.chars().count() > 2 && start::rank(name, query).is_some_and(|rank| rank < 2) && tags.count(name) > 0;
        let mut all: Vec<Found> = tags.all.iter().filter(|tag| wanted(&tag.name)).take(2).filter_map(|tag| offer(&tags, &searched(&tag.name))).collect();
        all.append(&mut files);
        return Some(all);
    }
    let query = tags.spelled(query);
    let known = last.strip_prefix('#').is_none_or(|name| tags.position(&name.replace('_', " ")).is_some());
    let mut all = Vec::new();
    if known {
        all.extend(offer(&tags, &query));
    } else if let Some(before) = query.strip_suffix(last) {
        // Noch nicht fertig getippt: Tags, die so anfangen
        all.extend(tags.suggested(last).into_iter().take(MOST_TAGS).filter_map(|tag| offer(&tags, &format!("{before}{}", searched(&tag.name)))));
    }
    let found = Query::read(&query).map(|query| tags.matching(&query)).unwrap_or_default();
    all.extend(found.iter().filter_map(|path| tagged(&String::from_utf16_lossy(path), home, &tags, who)).take(MOST));
    Some(all)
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
        if let Some(files) = look(&user.home(), &user.token(), &query, || start::is_searching(number)) {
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
    // Tags: der angefangene Name, der fertige mit seinen Dateien und ohne `#` vor den gewöhnlichen Treffern
    make(r"AppData\Local\NyuOS", true, 0);
    let list = format!("NyuOS-Tags 1\nt\tProbe\t3f86dc\nt\tProst\t5aa869\nf\t{home}\\Dokumente\\Meine suchprobe.txt\tProbe\nf\t{home}\\Weg.txt\tProbe\n");
    let path: Vec<u16> = format!(r"{home}\AppData\Local\NyuOS\Tags.txt").encode_utf16().collect();
    let before = super::files::open(&String::from_utf16_lossy(&path), &who).and_then(|file| file.load().ok());
    let write = |text: &[u8]| {
        let (file, ..) = fat::open_as(&path, Some(&who), &Request { access: access::FILE_ALL, disposition: FILE_OVERWRITE_IF, ..Request::reading() }).unwrap();
        file.write(fat::Start::At(0), text.len() as u64, |place| {
            place.copy_from_slice(&text[..place.len()]);
            Ok(())
        }).unwrap();
    };
    write(list.as_bytes());
    let texts = |query: &str| look(&home, &who, query, || true).unwrap().into_iter().map(|file| (file.name, file.path, file.tags)).collect::<Vec<_>>();
    assert_eq!(texts("#pro").iter().map(|one| &*one.1).collect::<Vec<_>>(), ["#Probe", "#Prost"]);
    let found_by = texts("#probe such");
    assert!(found_by.len() == 2 && found_by[0].0 == "Probe such" && found_by[1].0 == "Meine suchprobe.txt" && found_by[1].2 == [("Probe".into(), 0x3f86dc)], "{found_by:?}");
    assert!(texts("probe").first().is_some_and(|one| one.1 == "#Probe") && texts("#nichts").is_empty());
    match before {
        Some(before) => write(&before),
        None => _ = fat::open_as(&path, Some(&who), &Request { access: access::DELETE, options: FILE_DELETE_ON_CLOSE, ..Request::reading() }).unwrap(),
    }
    assert!(found[0].path == format!(r"{home}\Dokumente\Schule\Suchprobe 2.txt") && find(roots(&home, &who), "suchprobe", &who, || false).is_none());
}
