// SPDX-License-Identifier: GPL-2.0-or-later
//! Wo die Automationen liegen: je eine `.ablauf` mit den Schritten, eine `.stand` mit an oder aus und dem, was sie darf, eine `.lauf` mit dem
//! letzten Lauf und eine `.merk` mit dem, was sie sich gemerkt hat. Schritte und Stand schreibt nur das Fenster, den Rest nur, wer sie ausführt.
use crate::sys::Turn;
use ablauf::{place::{clean, is_same}, run::{Line, Report}, Flow};
use ablaufblatt::Auto;
use alloc::{collections::BTreeMap, format, string::{String, ToString}, vec::Vec};
use client::kernel32::MoveFileExW;
use gui::wide;
use rahmen::files;

const MOST: u64 = 64 << 20;
/// So viele Läufe stehen höchstens im Verlauf.
const LINES: usize = 500;
/// Wer den Verlauf ändert, hält diesen Namen. Automationen heißen nie so, der Strich fehlt ihnen.
const HISTORY: &str = "|verlauf";
const PARTS: [&str; 4] = ["ablauf", "stand", "lauf", "merk"];

pub struct Store {
    pub folder: String,
    /// Schritte und Stand, wie sie zuletzt auf dem Datenträger standen
    kept: BTreeMap<String, [String; 2]>,
    /// Wann sich etwas geändert hat, je Datei
    stamps: Vec<(String, Option<u64>)>,
}
/// Eine Zeile bleibt eine Zeile.
fn flat(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "")
}
fn unflat(text: &str) -> String {
    let (mut out, mut parts) = (String::new(), text.chars());
    while let Some(c) = parts.next() {
        out.push(if c != '\\' { c } else if parts.next() == Some('n') { '\n' } else { '\\' });
    }
    out
}
fn state(auto: &Auto) -> String {
    auto.granted.iter().fold(String::from(if auto.on { "An\n" } else { "Aus\n" }), |all, right| all + "Darf: " + &flat(right) + "\n")
}
unsafe fn text(path: &str) -> String {
    files::read(path, MOST).map_or(String::new(), |data| String::from_utf8_lossy(&data).into_owned())
}
impl Store {
    pub unsafe fn new() -> Self {
        Store { folder: format!(r"{}\NyuOS\Automationen", rahmen::variable("LOCALAPPDATA")), kept: BTreeMap::new(), stamps: Vec::new() }
    }
    pub fn path(&self, file: &str, part: &str) -> String {
        format!(r"{}\{file}.{part}", self.folder)
    }
    fn history_path(&self) -> String {
        format!(r"{}\Verlauf.txt", self.folder)
    }
    unsafe fn all(&self) -> Vec<String> {
        files::names(&format!(r"{}\*.ablauf", self.folder)).into_iter().filter_map(|name| Some(name.get(..name.len().checked_sub(7)?)?.to_string())).collect()
    }
    unsafe fn look(&self) -> Vec<(String, Option<u64>)> {
        let mut all: Vec<_> = self.all().iter().flat_map(|file| PARTS[..3].iter().map(move |part| self.path(file, part))).map(|path| (path.clone(), files::stamp(&path))).collect();
        all.push((String::new(), files::stamp(&self.history_path())));
        all
    }
    pub unsafe fn is_old(&self) -> bool {
        self.stamps != self.look()
    }
    pub unsafe fn one(&self, file: &str) -> Option<Auto> {
        let mut auto = Auto::new(Flow::read(&text(&self.path(file, "ablauf")))?);
        auto.file = file.into();
        for line in text(&self.path(file, "stand")).lines() {
            match line.strip_prefix("Darf: ") {
                Some(right) => auto.granted.push(unflat(right)),
                None => auto.on = line == "An",
            }
        }
        let last = text(&self.path(file, "lauf"));
        if let Some((count, report)) = last.split_once('\n') {
            (auto.runs, auto.report) = (count.strip_prefix("Läufe ").and_then(|count| count.trim().parse().ok()).unwrap_or(0), Some(Report::read(report)));
        }
        Some(auto)
    }
    pub unsafe fn read(&mut self) -> (Vec<Auto>, Vec<Line>) {
        // Zuerst nachsehen: Was sich danach ändert, fällt beim nächsten Mal auf.
        self.stamps = self.look();
        let autos: Vec<Auto> = self.all().iter().filter_map(|file| self.one(file)).collect();
        self.kept = autos.iter().map(|auto| (auto.file.clone(), [auto.flow.write(), state(auto)])).collect();
        (autos, text(&self.history_path()).lines().filter_map(Line::read).collect())
    }
    /// Ein freier Dateiname für diesen Namen
    fn name_for(&self, name: &str, taken: &[String]) -> String {
        let base: String = clean(name).chars().take(80).collect();
        let base = base.trim_end_matches(['.', ' ']).to_string();
        (1..).map(|at| if at == 1 { base.clone() } else { format!("{base} {at}") }).find(|name| !taken.iter().any(|other| is_same(other, name))).unwrap_or(base)
    }
    /// Schreibt, was sich geändert hat. Neue Automationen bekommen dabei ihre Datei, umbenannte einen neuen Namen.
    pub unsafe fn write(&mut self, autos: &mut [Auto], history: &mut [Line]) -> Result<(), u32> {
        // Zuerst weg, was gelöscht ist: So wird sein Name frei.
        let gone: Vec<String> = self.kept.keys().filter(|file| !autos.iter().any(|auto| auto.file == **file)).cloned().collect();
        for file in gone {
            for part in PARTS {
                let path = self.path(&file, part);
                if files::stamp(&path).is_some() {
                    // Die Schritte hat jemand gebaut, sie kommen in den Papierkorb.
                    if part != PARTS[0] || papierkorb::throw(&path.encode_utf16().collect::<Vec<u16>>()).is_err() {
                        files::remove(&path);
                    }
                }
            }
            self.kept.remove(&file);
        }
        for at in 0..autos.len() {
            let taken: Vec<String> = autos.iter().enumerate().filter(|other| other.0 != at).map(|other| other.1.file.clone()).collect();
            let (old, wanted) = (autos[at].file.clone(), self.name_for(&autos[at].flow.name, &taken));
            if old.is_empty() {
                autos[at].file = wanted;
            } else if old != wanted && !Turn::is_taken(&old) {
                self.rename(&old, &wanted, history)?;
                autos[at].file = wanted;
            }
            let auto = &autos[at];
            let new = [auto.flow.write(), state(auto)];
            let known = self.kept.get(&auto.file);
            // Den Stand zuletzt: Eine Automation, die anders ist als erlaubt, wartet nur, bis er stimmt.
            for (part, text) in new.iter().enumerate().filter(|(part, text)| known.is_none_or(|known| known[*part] != **text)) {
                files::write(&self.path(&auto.file, PARTS[part]), text.as_bytes())?;
            }
            // Zurückgeholt nach dem Löschen
            if known.is_none() && auto.runs > 0 && files::stamp(&self.path(&auto.file, PARTS[2])).is_none() {
                self.keep_report(&auto.file, auto.runs, auto.report.as_ref())?;
            }
            self.kept.insert(auto.file.clone(), new);
        }
        self.stamps = self.look();
        Ok(())
    }
    unsafe fn rename(&mut self, old: &str, new: &str, history: &mut [Line]) -> Result<(), u32> {
        for part in PARTS {
            let (from, to) = (self.path(old, part), self.path(new, part));
            if files::stamp(&from).is_some() && MoveFileExW(wide(&from).as_ptr(), wide(&to).as_ptr(), 0) == 0 {
                return Err(client::last_error().max(1));
            }
        }
        if let Some(kept) = self.kept.remove(old) {
            self.kept.insert(new.into(), kept);
        }
        history.iter_mut().filter(|line| line.file == old).for_each(|line| line.file = new.into());
        self.change_history(|all| all.iter_mut().filter(|line| line.file == old).for_each(|line| line.file = new.into()))
    }
    unsafe fn change_history(&self, change: impl FnOnce(&mut Vec<Line>)) -> Result<(), u32> {
        let _turn = Turn::take(HISTORY);
        let mut all: Vec<Line> = text(&self.history_path()).lines().filter_map(Line::read).collect();
        change(&mut all);
        all.truncate(LINES);
        files::write(&self.history_path(), all.iter().map(Line::write).collect::<String>().as_bytes())
    }
    unsafe fn keep_report(&self, file: &str, runs: u32, report: Option<&Report>) -> Result<(), u32> {
        files::write(&self.path(file, "lauf"), format!("Läufe {runs}\n{}", report.map_or(String::new(), Report::write)).as_bytes())
    }
    /// Ein Lauf ist vorbei.
    pub unsafe fn ran(&self, report: &Report, line: &Line) {
        let runs = self.one(&line.file).map_or(0, |auto| auto.runs) + 1;
        _ = self.keep_report(&line.file, runs, Some(report));
        _ = self.change_history(|all| all.insert(0, line.clone()));
    }
    /// Was sich die Schritte dieser Automation gemerkt haben
    pub unsafe fn memory(&self, file: &str) -> BTreeMap<String, String> {
        text(&self.path(file, "merk")).lines().filter_map(|line| line.split_once('\t')).map(|(name, value)| (name.into(), value.into())).collect()
    }
    pub unsafe fn remember(&self, file: &str, memory: &BTreeMap<String, String>) {
        let all: String = memory.iter().map(|(name, value)| format!("{name}\t{value}\n")).collect();
        _ = files::write(&self.path(file, "merk"), all.as_bytes());
    }
}
