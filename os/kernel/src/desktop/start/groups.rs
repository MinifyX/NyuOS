// SPDX-License-Identifier: GPL-2.0-or-later
//! Kategorien im Startmenü. Was der Benutzer wählt, gilt immer, siehe `memory`. Sonst zählt eine kleine Liste bekannter Programme,
//! danach, was das Programm über sich sagt, und was dann noch übrig ist, steht unter „Weitere“.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Group {
    Internet,
    Office,
    Media,
    Coding,
    System,
    Other,
}
pub const ALL: [Group; 6] = [Group::Internet, Group::Office, Group::Media, Group::Coding, Group::System, Group::Other];
impl Group {
    pub fn name(self) -> &'static str {
        ["Internet", "Büro", "Musik und Video", "Entwicklung", "System", "Weitere"][self as usize]
    }
    pub fn of(name: &str) -> Option<Self> {
        ALL.into_iter().find(|group| group.name() == name)
    }
}

/// Dateien ohne Endung, was sie sind und was unter dem Namen steht. Ein `*` am Ende steht für alles Weitere.
const KNOWN: [(&str, Group, &str); 97] = [
    ("dateien", Group::System, "Dateien und Ordner"),
    ("einstellungen", Group::System, "NyuOS einrichten"),
    ("systemmonitor", Group::System, "Programme und Auslastung"),
    ("speicherplatz", Group::System, "Was wie viel Platz belegt"),
    ("editor", Group::Office, "Texte und Markdown"),
    ("rechner", Group::Office, "Rechnen, Umrechnen und Gehalt"),
    ("bildschirmfoto", Group::Office, "Aufnehmen, zeichnen und messen"),
    ("malen", Group::Office, "Malen mit Pinseln und Ebenen"),
    ("ideen", Group::Office, "Zettel, Aufgaben und Skizzen"),
    ("automationen", Group::System, "Abläufe bauen, die von selbst laufen"),
    ("fotos", Group::Media, "Bilder, Alben und Bearbeiten"),
    ("bildgröße", Group::Media, "Bilder kleiner oder größer machen"),
    ("player", Group::Media, "Musik hören und ansehen"),
    ("admin center", Group::System, "Dienste, Ereignisse und Benutzer"),
    ("7zfm", Group::System, "Archive"),
    ("7zg", Group::System, "Archive"),
    ("winrar", Group::System, "Archive"),
    ("peazip", Group::System, "Archive"),
    ("cpuz*", Group::System, ""),
    ("gpu-z*", Group::System, ""),
    ("hwinfo*", Group::System, ""),
    ("diskinfo*", Group::System, ""),
    ("everything", Group::System, ""),
    ("treesize*", Group::System, ""),
    ("windirstat", Group::System, ""),
    ("rufus*", Group::System, ""),
    ("autoruns*", Group::System, ""),
    ("procexp*", Group::System, ""),
    ("keepass*", Group::System, "Kennwörter"),
    ("chrome", Group::Internet, "Webbrowser"),
    ("firefox", Group::Internet, "Webbrowser"),
    ("private_browsing", Group::Internet, "Firefox ohne Spuren"),
    ("msedge", Group::Internet, "Webbrowser"),
    ("brave", Group::Internet, "Webbrowser"),
    ("opera", Group::Internet, "Webbrowser"),
    ("vivaldi", Group::Internet, "Webbrowser"),
    ("librewolf", Group::Internet, "Webbrowser"),
    ("thunderbird", Group::Internet, "E-Mail und Termine"),
    ("discord", Group::Internet, "Chat und Anrufe"),
    ("telegram", Group::Internet, "Chat und Anrufe"),
    ("signal", Group::Internet, "Chat und Anrufe"),
    ("whatsapp", Group::Internet, "Chat und Anrufe"),
    ("skype", Group::Internet, "Chat und Anrufe"),
    ("slack", Group::Internet, "Chat und Anrufe"),
    ("teams", Group::Internet, "Chat und Anrufe"),
    ("ms-teams", Group::Internet, "Chat und Anrufe"),
    ("zoom", Group::Internet, "Besprechungen"),
    ("putty", Group::Internet, "SSH-Verbindungen"),
    ("filezilla", Group::Internet, "Dateien übertragen"),
    ("winscp", Group::Internet, "Dateien übertragen"),
    ("qbittorrent", Group::Internet, "Dateien laden"),
    ("anydesk", Group::Internet, "Fernsteuerung"),
    ("teamviewer", Group::Internet, "Fernsteuerung"),
    ("rustdesk", Group::Internet, "Fernsteuerung"),
    ("notepad++", Group::Office, "Text und Code"),
    ("notepad", Group::Office, "Texte"),
    ("wordpad", Group::Office, "Texte"),
    ("winword", Group::Office, "Texte"),
    ("excel", Group::Office, "Tabellen"),
    ("powerpnt", Group::Office, "Präsentationen"),
    ("outlook", Group::Office, "E-Mail und Termine"),
    ("onenote", Group::Office, "Notizen"),
    ("soffice", Group::Office, "Texte, Tabellen und mehr"),
    ("swriter", Group::Office, "Texte"),
    ("scalc", Group::Office, "Tabellen"),
    ("simpress", Group::Office, "Präsentationen"),
    ("sdraw", Group::Office, "Zeichnungen"),
    ("sbase", Group::Office, "Datenbanken"),
    ("smath", Group::Office, "Formeln"),
    ("acrobat", Group::Office, "Dokumente ansehen"),
    ("acrord32", Group::Office, "Dokumente ansehen"),
    ("sumatrapdf*", Group::Office, "Dokumente ansehen"),
    ("obsidian", Group::Office, "Notizen"),
    ("joplin", Group::Office, "Notizen"),
    ("vlc", Group::Media, "Musik und Videos"),
    ("mpc-hc*", Group::Media, "Videos"),
    ("mpc-be*", Group::Media, "Videos"),
    ("mpv", Group::Media, "Videos"),
    ("spotify", Group::Media, "Musik"),
    ("foobar2000", Group::Media, "Musik"),
    ("winamp", Group::Media, "Musik"),
    ("musicbee", Group::Media, "Musik"),
    ("itunes", Group::Media, "Musik"),
    ("audacity", Group::Media, "Ton bearbeiten"),
    ("obs64", Group::Media, "Aufnehmen und streamen"),
    ("handbrake", Group::Media, "Videos umwandeln"),
    ("shotcut", Group::Media, "Videos schneiden"),
    ("kdenlive", Group::Media, "Videos schneiden"),
    ("code", Group::Coding, "Code schreiben"),
    ("devenv", Group::Coding, "Code schreiben"),
    ("sublime_text", Group::Coding, "Text und Code"),
    ("idea64", Group::Coding, "Code schreiben"),
    ("pycharm64", Group::Coding, "Code schreiben"),
    ("rustrover64", Group::Coding, "Code schreiben"),
    ("git-gui", Group::Coding, ""),
    ("x64dbg", Group::Coding, "Fehler suchen"),
    ("windbg*", Group::Coding, "Fehler suchen"),
];
/// Ganze Wörter aus der Beschreibung eines Programms
const HINTS: [(Group, &[&str]); 5] = [
    (Group::Coding, &["debugger", "compiler", "ide", "git", "developer", "disassembler", "hex"]),
    (Group::Internet, &["browser", "webbrowser", "mail", "email", "e-mail", "messenger", "chat", "ssh", "ftp", "sftp", "vnc", "torrent"]),
    (Group::Media, &["player", "audio", "video", "music", "musik", "media", "streaming"]),
    (Group::Office, &["pdf", "office", "document", "documents", "spreadsheet", "notes", "calendar", "text"]),
    (Group::System, &["archiver", "archive", "zip", "backup", "disk", "system", "utility", "installer", "uninstaller"]),
];

/// Kennen wir es, ist es selbst ein Programm und kein Helfer eines anderen.
pub fn is_known(file: &str) -> bool {
    !guess(file, "").1.is_empty()
}
/// Kategorie eines Programms und was es ist, wenn wir es kennen. `about` ist, was es über sich selbst sagt.
pub fn guess(file: &str, about: &str) -> (Group, &'static str) {
    let file = file.to_lowercase();
    let fits = |known: &str| known.strip_suffix('*').map_or(known == file, |start| file.starts_with(start));
    if let Some(&(_, group, what)) = KNOWN.iter().find(|known| fits(known.0)) {
        return (group, what);
    }
    let about = about.to_lowercase();
    let says = |word: &&str| about.split(|c: char| !c.is_alphanumeric() && c != '-').any(|own| own == *word);
    (HINTS.iter().find(|(_, words)| words.iter().any(|word| says(word))).map_or(Group::Other, |hint| hint.0), "")
}

#[cfg(feature = "selftest")]
pub fn test() {
    assert!(ALL.into_iter().all(|group| Group::of(group.name()) == Some(group)) && Group::of("Spiele").is_none());
    for (file, about, wanted) in [("Notepad++", "", (Group::Office, "Text und Code")), ("SumatraPDF-3.5", "", (Group::Office, "Dokumente ansehen")), ("fenster", "", (Group::Other, "")),
        ("neu", "Ein PDF, schnell", (Group::Office, "")), ("neu", "Video Player", (Group::Media, "")), ("neu", "Contextual Playerin", (Group::Other, "")), ("codec", "", (Group::Other, ""))] {
        assert!(guess(file, about) == wanted, "{file}: {:?}", guess(file, about));
    }
}
