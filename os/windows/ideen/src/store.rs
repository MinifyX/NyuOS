// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Flächen im Ordner `Ideen` unter den Dokumenten: je Fläche eine Markdown-Datei, dazu `Eingang.md`, `Bilder` und `Dateien`
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use client::kernel32::*;
use core::ptr::null;
use gui::wide;
use ideenblatt::board::{file_name, read_inbox, write_inbox, Board};
use rahmen::files::{self, Place};

#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHFileOperationW(order: *mut Order) -> i32;
}
/// SHFILEOPSTRUCTW
#[repr(C)]
struct Order {
    owner: u64,
    work: u32,
    from: *const u16,
    to: *const u16,
    flags: u16,
    aborted: i32,
    names: u64,
    title: *const u16,
}
const INBOX: &str = "Eingang";
/// So groß wird keine Fläche von selbst.
const MOST: u64 = 64 << 20;

pub struct Store {
    pub folder: String,
    /// Was in jeder Datei stand, als wir sie zuletzt gelesen oder geschrieben haben, und wann das war
    kept: BTreeMap<String, (String, u64)>,
}
/// Alles unter der ersten Zeile, daran ist eine umbenannte Fläche zu erkennen.
fn below(text: &str) -> &str {
    text.split_once('\n').map_or("", |parts| parts.1)
}
impl Store {
    pub unsafe fn new() -> Self {
        Store { folder: format!(r"{}\Ideen", files::folder(Place::Documents)), kept: BTreeMap::new() }
    }
    pub fn path(&self, file: &str) -> String {
        format!(r"{}\{}", self.folder, file.replace('/', "\\"))
    }
    fn page(&self, name: &str) -> String {
        self.path(&format!("{name}.md"))
    }
    unsafe fn names(&self) -> Vec<String> {
        files::names(&self.path("*.md")).into_iter().filter_map(|name| Some(name.get(..name.len().checked_sub(3)?)?.into())).collect()
    }
    unsafe fn text(&self, name: &str) -> Option<(String, u64)> {
        let path = self.page(name);
        let stamp = files::stamp(&path)?;
        Some((String::from_utf8_lossy(&files::read(&path, MOST).ok()?).into_owned(), stamp))
    }
    pub unsafe fn read(&mut self) -> (Vec<Board>, Vec<String>) {
        self.kept = self.names().into_iter().filter_map(|name| Some((name.clone(), self.text(&name)?))).collect();
        let boards = self.kept.iter().filter(|one| !one.0.eq_ignore_ascii_case(INBOX)).map(|(name, (text, _))| Board::read(name, text)).collect();
        (boards, self.kept.get(INBOX).map_or(Vec::new(), |one| read_inbox(&one.0)))
    }
    /// Hat jemand anderes etwas geändert?
    pub unsafe fn is_old(&self) -> bool {
        let names = self.names();
        names.len() != self.kept.len() || names.iter().any(|name| self.kept.get(name).map(|one| one.1) != files::stamp(&self.page(name)))
    }
    unsafe fn put(&mut self, name: &str, text: String) -> Result<(), u32> {
        let path = self.page(name);
        files::write(&path, text.as_bytes())?;
        self.kept.insert(name.into(), (text, files::stamp(&path).unwrap_or(0)));
        Ok(())
    }
    /// Schreibt nur, was sich geändert hat.
    pub unsafe fn write(&mut self, boards: &[Board], inbox: &mut Vec<String>) -> Result<(), u32> {
        let texts: Vec<(&str, String)> = boards.iter().map(|board| (board.file.as_str(), board.write())).collect();
        let gone: Vec<String> = self.kept.keys().filter(|name| !name.eq_ignore_ascii_case(INBOX) && !boards.iter().any(|board| board.file == **name)).cloned().collect();
        for old in gone {
            let new = texts.iter().find(|(name, text)| !self.kept.contains_key(*name) && below(text) == below(&self.kept[&old].0));
            let (from, to) = (self.page(&old), new.map(|new| self.page(new.0)));
            let good = match to {
                Some(to) => MoveFileExW(wide(&from).as_ptr(), wide(&to).as_ptr(), 0) != 0,
                None => recycle(&from),
            };
            if !good && files::stamp(&from).is_some() {
                return Err(5);
            }
            self.kept.remove(&old);
        }
        for (name, text) in texts {
            let known = self.kept.get(name);
            if known.is_some_and(|known| known.0 == text) {
                continue;
            }
            // Hat gleichzeitig jemand anderes daran geschrieben, bleibt auch das erhalten.
            if let Some((other, stamp)) = self.text(name).filter(|found| known.is_none_or(|known| known.1 != found.1 && known.0 != found.0)) {
                if other != text {
                    _ = stamp;
                    let aside = file_name(&format!("{name} (andere Fassung)"), |name| files::stamp(&self.page(name)).is_some());
                    files::write(&self.page(&aside), other.as_bytes())?;
                }
            }
            self.put(name, text)?;
        }
        // Was inzwischen schnell festgehalten wurde, kommt dazu.
        let before = self.kept.get(INBOX).map_or(Vec::new(), |one| read_inbox(&one.0));
        let now = self.text(INBOX).map_or(Vec::new(), |one| read_inbox(&one.0));
        let new: Vec<String> = now.into_iter().filter(|text| !before.contains(text) && !inbox.contains(text)).collect();
        inbox.splice(0..0, new);
        if *inbox != before {
            self.put(INBOX, write_inbox(inbox))?;
        }
        Ok(())
    }
    /// Legt eine Datei in einen Unterordner. Zurück kommt, wie eine Fläche sie nennt.
    pub unsafe fn keep(&self, folder: &str, name: &str, data: &[u8]) -> Result<String, u32> {
        let (title, ending) = name.rsplit_once('.').unwrap_or((name, ""));
        let ending = if ending.is_empty() { String::new() } else { format!(".{ending}") };
        // Klammern hätten in Markdown eine Bedeutung.
        let title: String = title.chars().map(|c| if "()[]".contains(c) { '_' } else { c }).collect();
        let title = file_name(&title, |name| files::stamp(&self.path(&format!("{folder}/{name}{ending}"))).is_some());
        let file = format!("{folder}/{title}{ending}");
        files::write(&self.path(&file), data)?;
        Ok(file)
    }
}
/// In den Papierkorb, ohne zu fragen
unsafe fn recycle(path: &str) -> bool {
    let mut from = wide(path);
    from.push(0);
    // FO_DELETE mit FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT
    SHFileOperationW(&mut Order { owner: 0, work: 3, from: from.as_ptr(), to: null(), flags: 0x40 | 0x10 | 0x400 | 4, aborted: 0, names: 0, title: null() }) == 0
}
