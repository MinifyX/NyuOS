// SPDX-License-Identifier: GPL-2.0-or-later
//! Sieht für „Ausführen“ auf dem Datenträger nach, was zu einem Text gehört, mit den Rechten des Benutzers und in einem eigenen Thread.
use crate::{accounts::{self, User}, desktop::{run::{self, Answer, Found, Go, Icon}, start}, fat::{self, Request}, object::Object, pe, pipe, println, scheduler, security::Token,
    time::{self, MILLISECOND}};
use alloc::{format, string::String, vec::Vec};
use nt::access::*;

/// Dass es etwas nicht gibt, steht erst da, wenn niemand mehr weitertippt.
const PAUSE: u64 = 500 * MILLISECOND;

pub fn serve() {
    loop {
        run::ASKING.wait(u64::MAX);
        let (number, text) = run::asked();
        if text.is_empty() {
            continue;
        }
        let user = accounts::current();
        let mut answer = find(&text, &user);
        if let Answer::Missing(guess) = &mut answer {
            *guess = run::guess(&text);
            let end = time::now() + PAUSE;
            while time::now() < end && run::is_asked(number) && !run::hurries() {
                scheduler::sleep_until(time::now() + 20 * MILLISECOND);
            }
        }
        run::tell(number, answer);
    }
}
/// Setzt `%NAME%` ein. Was es nicht gibt, bleibt stehen, wie in der Eingabezeile.
fn expand(text: &str, environment: &str) -> String {
    let (mut done, mut rest) = (String::new(), text);
    while let Some((before, after)) = rest.split_once('%') {
        done += before;
        let value = after.split_once('%').and_then(|(name, next)| {
            let line = environment.split('\0').filter_map(|line| line.split_once('=')).find(|line| !name.is_empty() && line.0.eq_ignore_ascii_case(name))?;
            Some((line.1, next))
        });
        match value {
            Some((value, next)) => {
                done += value;
                rest = next;
            }
            None => {
                done.push('%');
                rest = after;
            }
        }
    }
    done + rest
}
/// Wie sich ein Text in Pfad und Rest teilen lässt, der längste Pfad zuerst. So startet nie `C:\Ein.exe`, wenn `C:\Ein Programm.exe` dasteht.
fn cuts(text: &str) -> Vec<(&str, &str)> {
    if text.starts_with('"') {
        return Vec::from([run::split(text)]);
    }
    let spaces: Vec<usize> = text.char_indices().filter(|one| one.1.is_whitespace()).map(|one| one.0).collect();
    let mut all = Vec::from([(text, "")]);
    all.extend(spaces.into_iter().rev().map(|at| (text[..at].trim_end(), text[at..].trim_start())));
    all
}
/// Vollständige Pfade, die mit diesem Namen gemeint sein können. Nur für sich zählt der Ordner des Benutzers zuletzt, dorthin kann jedes Programm schreiben.
fn places(name: &str, home: &str, path: &str) -> Vec<String> {
    let name = name.replace('/', "\\");
    let short = name.trim_end_matches('\\');
    if name.as_bytes().get(1) == Some(&b':') {
        // Hinter dem Laufwerk allein fehlt der Schrägstrich.
        return Vec::from([if short.len() == 2 { format!("{short}\\") } else { short.into() }]);
    }
    if name.starts_with('\\') {
        return Vec::from([format!("C:{}", if short.is_empty() { "\\" } else { short })]);
    }
    let folders = path.split(';').filter(|folder| !folder.is_empty()).chain([r"C:\Windows", home]);
    folders.map(|folder| format!("{}\\{short}", folder.trim_end_matches('\\'))).collect()
}
/// Ist da etwas, und ist es ein Ordner?
fn kind(path: &str, who: &Token) -> Option<bool> {
    let request = Request { access: FILE_READ_ATTRIBUTES, ..Request::reading() };
    fat::open_as(&path.encode_utf16().collect::<Vec<_>>(), Some(who), &request).ok().map(|found| found.0.is_directory())
}
fn has_ending(path: &str, endings: &[&str]) -> bool {
    path.rsplit_once('.').is_some_and(|(_, own)| endings.iter().any(|ending| own.eq_ignore_ascii_case(ending)))
}
/// `None`: Mit diesem Rest dahinter ist es das nicht.
fn describe(path: &str, folder: bool, shown: &str, rest: &str, who: &Token) -> Option<Found> {
    let name = path.trim_end_matches('\\').rsplit('\\').next().unwrap_or(path);
    if folder || !has_ending(path, &["exe", "com", "bat", "cmd"]) {
        let icon = if folder { Icon::Folder } else { Icon::File(name.into()) };
        return rest.is_empty().then(|| Found { icon, title: name.into(), about: path.into(), go: Go::Open(path.into()), harmless: folder });
    }
    let console = has_ending(path, &["bat", "cmd"]) || super::files::open(path, who).is_some_and(|file| pe::is_console(&file) == Ok(true));
    if console {
        let end = if rest.is_empty() { String::new() } else { format!(" {rest}") };
        return Some(run::console(format!("\"{path}\"{end}"), &format!("{shown}{end}")));
    }
    let about = if rest.is_empty() { path.into() } else { format!("Startet mit: {rest}") };
    Some(Found { icon: Icon::Program(path.into()), title: name.get(..name.len() - 4).unwrap_or(name).into(), about, go: Go::Program(path.into(), rest.into()), harmless: false })
}
fn find(text: &str, user: &User) -> Answer {
    let (who, home) = (user.token(), user.home());
    let environment = accounts::environment(&who, true);
    let full = expand(text, &environment);
    if full != text {
        if let Some(answer) = run::known(&full) {
            return answer;
        }
    }
    // Der Schreibtisch hat es nur durchgereicht, weil dahinter ein Ordner steht.
    let (word, rest) = run::split(&full);
    let full = if !rest.is_empty() && !rest.starts_with('/') && ["explorer", "explorer.exe"].iter().any(|own| word.eq_ignore_ascii_case(own)) { rest } else { &full };
    let path = environment.split('\0').find_map(|line| line.strip_prefix("Path=")).unwrap_or("");
    for (name, rest) in cuts(full).into_iter().filter(|one| !one.0.is_empty() && !one.0.contains(['"', '*', '?', '<', '>', '|'])) {
        for place in places(name, &home, path) {
            let place = crate::packages::behind_name(&place, &who).unwrap_or(place);
            if let Some(found) = kind(&place, &who).and_then(|folder| describe(&place, folder, name, rest, &who)) {
                return Answer::Found(found);
            }
            for ending in ["com", "exe", "bat", "cmd"] {
                let place = format!("{place}.{ending}");
                let place = crate::packages::behind_name(&place, &who).unwrap_or(place);
                if let Some(found) = kind(&place, &who).filter(|folder| !folder).and_then(|_| describe(&place, false, name, rest, &who)) {
                    return Answer::Found(found);
                }
            }
        }
    }
    Answer::Missing(None)
}
/// Lässt den Benutzer eine Datei auswählen. Das Fenster dafür gehört einem Programm, den Pfad schreibt es in seine Ausgabe.
pub fn browse() {
    let user = accounts::current();
    let Ok([from, into]) = pipe::pair(0, 0) else { return };
    let ends = [None, Some((Object::Pipe(alloc::sync::Arc::new(into)), 0x12_0116)), None];
    if let Err(message) = super::launch_with(super::OPENER, "/durchsuchen", true, false, ends) {
        return println!("{message}");
    }
    let (mut bytes, mut piece) = (Vec::new(), [0; 512]);
    while let Ok((count, _)) = from.read(&mut piece) {
        if bytes.len() > 4096 {
            return;
        }
        bytes.extend_from_slice(&piece[..count]);
    }
    let path = String::from_utf8(bytes).unwrap_or_default();
    // Ein Programm schreibt hier, es darf nichts Unsichtbares unterschieben.
    if !path.is_empty() && path.chars().all(crate::clipboard::is_visible) {
        run::show(user.id, &path);
    }
}
/// Startet, was dort bestätigt wurde.
pub fn obey(path: &str, arguments: &str, admin: bool) -> Result<(), String> {
    let process = super::launch_as(path, arguments, true, admin)?;
    crate::desktop::launch::started(path, process.id);
    start::note_used(path);
    Ok(())
}

#[cfg(feature = "selftest")]
pub fn test_disk() {
    let environment = "APPDATA=C:\\B\\Roaming\0Eins=1\0\0";
    for (text, wanted) in [("%appdata%\\x", "C:\\B\\Roaming\\x"), ("%nix%%eins%", "%nix%1"), ("50% %", "50% %"), ("%%", "%%"), ("a%Eins%b%", "a1b%"), ("", "")] {
        assert!(expand(text, environment) == wanted, "{text}: {}", expand(text, environment));
    }
    assert!(cuts("a b c") == [("a b c", ""), ("a b", "c"), ("a", "b c")] && cuts("\"a b\" c") == [("a b", "c")]);
    assert!(places("C:", "H", "P") == [r"C:\"] && places("D:/a/", "H", "P") == [r"D:\a"] && places(r"\a", "H", "P") == [r"C:\a"] && places("a", "H", r"P;Q\") == [r"P\a", r"Q\a", r"C:\Windows\a", r"H\a"]);
    let user = accounts::current();
    let home = user.home();
    let go = |text: &str| match find(text, &user) {
        Answer::Found(found) => Some(found.go),
        _ => None,
    };
    let open = |path: &str| Some(Go::Open(path.into()));
    for (text, wanted) in [("C:", open(r"C:\")), ("c:/windows/", open(r"c:\windows")), ("%userprofile%", open(&home)), ("system32", open(r"C:\Windows\system32")),
        ("explorer C:\\Windows", open(r"C:\Windows")), (r"C:\Willkommen.txt", open(r"C:\Willkommen.txt")), (r"C:\Willkommen.txt dazu", None), ("gibt es nicht", None), (r"C:\Windows\*", None), ("\"", None),
        ("whoami /all", Some(Go::Console("\"C:\\Windows\\System32\\whoami.exe\" /all".into()))), (r"%windir%\System32\hostname.exe", Some(Go::Console("\"C:\\Windows\\System32\\hostname.exe\"".into())))] {
        assert!(go(text) == wanted, "{text}: {:?}", find(text, &user));
    }
    // Im Selbsttest liegt nicht jedes Programm auf dem Datenträger.
    if kind(start::SETTINGS, &user.token()) == Some(false) {
        assert!(go(&format!("{} /merken x", start::SETTINGS)) == Some(Go::Program(start::SETTINGS.into(), "/merken x".into())));
    }
}
