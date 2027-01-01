// SPDX-License-Identifier: GPL-2.0-or-later
//! Holt für das Startmenü, was in der Vorschau steht und was sich in den Einstellungen finden lässt, in einem eigenen Thread.
//!
//! Bilder und Text aus Dateien liest nicht der Kernel, sondern `Dateien.exe /vorschau`, das auch der Dateimanager dafür nimmt. Es läuft
//! hier in einem Container ohne Fähigkeiten und bekommt nur die geöffnete Datei und eine Leitung. Stürzt es ab oder braucht es zu lange,
//! gibt es eben keine Vorschau. Ist inzwischen etwas anderes gewählt, endet es sofort.
use crate::{accounts, desktop::start::{self, sight::{self, Facts, Kinds, Shown}}, fat::{self, File, Request}, object::Object, pipe,
    process::{self, Launch, Process}, resource, scheduler, security::Token, time::{self, MILLISECOND, SECOND}};
use alloc::{string::String, sync::Arc, vec, vec::Vec};
use grafik::{Pixels, Surface};
use nt::{access::*, system::SYSTEM_PROCESS, *};

/// Größere Bilder gibt es hier nicht zu sehen, und so lange darf ein Programm brauchen.
const MOST_BYTES: u32 = 64 << 20;
const PATIENCE: u64 = 5 * SECOND;
/// Wer mit den Pfeiltasten durchläuft, meint nicht jeden Treffer.
const PAUSE: u64 = 40 * MILLISECOND;
const STEP: u64 = 2 * MILLISECOND;
/// Aufbau der Antwort: Art, Breite, Höhe und die wirkliche Größe, oder Art und Zahl der Bytes
const PICTURE: u32 = 1;
const LETTERS: u32 = 2;
const MOST_TEXT: usize = 128 << 10;
const MOST_COLUMNS: usize = 160;

/// Ein Programm, das nur antwortet. Es endet mit diesem Wert.
struct Helper<'a> {
    process: Arc<Process>,
    end: pipe::End,
    until: u64,
    goes_on: &'a dyn Fn() -> bool,
}
impl<'a> Helper<'a> {
    fn new(path: &str, arguments: &str, who: &Token, token: Token, input: Option<File>, goes_on: &'a dyn Fn() -> bool) -> Option<Self> {
        let file = super::files::open(path, who)?;
        let [end, into] = pipe::pair(1 << 16, SYSTEM_PROCESS).ok()?;
        end.set_mode([0, 1]).ok()?;
        let input = input.map(|file| (Object::File(Arc::new(file)), FILE_READ_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE));
        let ends = [input, Some((Object::Pipe(Arc::new(into)), FILE_WRITE_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE)), None];
        let process = Process::launch(Launch { name: "vorschau", path, file: &file, arguments, directory: r"C:\Windows\System32", token: Arc::new(token), tab: None,
            session: process::new_session(), ends, chosen: false, starter: None }).ok()?;
        Some(Helper { process, end, until: time::now() + PATIENCE, goes_on })
    }
    /// Der nächste Teil der Antwort, 0 am Ende. `None`, wenn es zu lange dauert oder niemand mehr darauf wartet.
    fn read(&self, target: &mut [u8]) -> Option<usize> {
        loop {
            if time::now() > self.until || !(self.goes_on)() {
                return None;
            }
            match self.end.read(target) {
                Ok((0, _)) | Err(Status::PIPE_EMPTY) => scheduler::sleep_until(time::now() + STEP),
                Ok((count, _)) => return Some(count),
                Err(Status::PIPE_BROKEN) => return Some(0),
                Err(_) => return None,
            }
        }
    }
    fn fill(&self, target: &mut [u8]) -> Option<()> {
        let mut at = 0;
        while at < target.len() {
            at += self.read(&mut target[at..]).filter(|&count| count > 0)?;
        }
        Some(())
    }
}
impl Drop for Helper<'_> {
    fn drop(&mut self) {
        // Hier absichtlich beendet, also kein Absturz, den eine Mitteilung melden müsste
        self.process.terminate(Status::SUCCESS);
        self.process.finished.wait(u64::MAX);
    }
}

/// Bild oder Text. Die Antwort kommt von einem Programm, das fremde Daten gelesen hat, also gilt sie nur, wenn sie passt.
fn paper(path: &str, (across, down): (i32, i32), who: &Token, goes_on: &dyn Fn() -> bool) -> Option<Shown> {
    let request = Request { access: FILE_READ_DATA | FILE_READ_ATTRIBUTES, options: FILE_SYNCHRONOUS_NONALERT, ..Request::reading() };
    let file = fat::open_as(&path.encode_utf16().collect::<Vec<_>>(), Some(who), &request).ok()?.0;
    if file.is_directory() || file.size() > MOST_BYTES {
        return None;
    }
    let helper = Helper::new(start::FILES, &alloc::format!("/vorschau {across}x{down}"), who, Token::viewing().ok()?, Some(file), goes_on)?;
    let mut head = [0; 20];
    helper.fill(&mut head)?;
    let [kind, width, height, real_width, real_height] = core::array::from_fn(|i| u32::from_le_bytes([head[4 * i], head[4 * i + 1], head[4 * i + 2], head[4 * i + 3]]));
    match kind {
        PICTURE if (1..=across as u32).contains(&width) && (1..=down as u32).contains(&height) => {
            let mut image = Surface::new(width as i32, height as i32, 0)?;
            let mut line = vec![0; 4 * width as usize];
            for y in 0..height as i32 {
                helper.fill(&mut line)?;
                for (pixel, four) in image.row(y).iter_mut().zip(line.chunks_exact(4)) {
                    *pixel = u32::from_le_bytes([four[0], four[1], four[2], 0]);
                }
            }
            Some(Shown::Picture(image, (real_width, real_height)))
        }
        LETTERS if width as usize <= MOST_TEXT => {
            let mut bytes = vec![0; width as usize];
            helper.fill(&mut bytes)?;
            let text = String::from_utf8_lossy(&bytes);
            let plain = |line: &str| line.replace('\t', "    ").chars().filter(|&c| crate::clipboard::is_visible(c)).take(MOST_COLUMNS).collect();
            Some(Shown::Text(text.lines().take(sight::MOST_LINES).map(plain).collect()))
        }
        _ => None,
    }
}
/// Die ersten Namen darin, Ordner zuerst
fn folder(path: &str, who: &Token) -> Option<Shown> {
    super::files::open(path, who)?;
    let mut all = super::search::list(path, who);
    all.sort_by_cached_key(|(name, folder)| (!folder, name.to_lowercase()));
    let count = all.len();
    all.truncate(sight::MOST_LINES);
    Some(Shown::Folder(all, count))
}
fn look(path: &str, kinds: &Kinds, who: &Token, goes_on: &dyn Fn() -> bool) -> Shown {
    let found = match *kinds {
        Kinds::Paper(across, down) => paper(path, (across, down), who, goes_on),
        Kinds::Folder => folder(path, who),
        Kinds::Program(side) => super::files::open(path, who).map(|file| Shown::Program(resource::large(&file, side), resource::maker(&file))),
    };
    found.unwrap_or(Shown::Nothing)
}
/// Was `Einstellungen.exe /suche` sagt. Es läuft als der Benutzer, denn es liest seine Registry.
fn facts(who: Token) -> Option<Facts> {
    const MOST: usize = 1 << 16;
    let helper = Helper::new(start::SETTINGS, "/suche", &who.clone(), who, None, &|| true)?;
    let (mut all, mut part) = (Vec::new(), vec![0; 4096]);
    loop {
        match helper.read(&mut part)? {
            0 => break,
            count => all.extend_from_slice(&part[..count]),
        }
        if all.len() > MOST {
            return None;
        }
    }
    Some(Facts::read(&String::from_utf8_lossy(&all)))
}

#[cfg_attr(feature = "selftest", allow(dead_code))] // Der Test ruft die Teile einzeln auf.
pub fn serve() {
    loop {
        sight::LOOKING.wait(u64::MAX);
        let (number, wanted) = sight::look_for();
        if let Some((path, kinds)) = wanted {
            scheduler::sleep_until(time::now() + PAUSE);
            let goes_on = || sight::is_looking(number);
            if goes_on() {
                sight::set_sight(number, look(&path, &kinds, &accounts::current().token(), &goes_on));
            }
        }
        if sight::wants_facts() {
            let user = accounts::current();
            if let Some(facts) = facts(user.token()) {
                sight::set_facts(user.id, facts);
            }
        }
    }
}

/// Mit den echten Programmen: Ein Bild kommt klein und mit seiner wirklichen Größe, Text mit seinen ersten Zeilen, und was keines von
/// beidem ist, hat keine Vorschau. Die Einstellungen nennen sich und den Browser.
#[cfg(feature = "selftest")]
pub fn test_disk() {
    use crate::println;
    let user = accounts::current();
    let (home, who) = (user.home(), user.token());
    let write = |name: &str, data: &[u8]| {
        let path = alloc::format!("{home}\\{name}");
        let request = Request { access: FILE_WRITE_DATA, disposition: FILE_OVERWRITE_IF, ..Request::reading() };
        let file = fat::open_as(&path.encode_utf16().collect::<Vec<_>>(), Some(&who), &request).unwrap().0;
        let mut rest = data;
        file.write(fat::Start::At(0), data.len() as u64, |bytes| {
            let part;
            (part, rest) = rest.split_at(bytes.len());
            bytes.copy_from_slice(part);
            Ok(())
        }).unwrap();
        path
    };
    let paper = |path: &str| look(path, &Kinds::Paper(380, 238), &who, &|| true);
    let begin = time::now();
    let Shown::Picture(image, real) = paper(r"C:\Windows\Bilder\Mondnacht.png") else { panic!("Kein Bild") };
    let (size, took) = (image.bounds(), time::now() - begin);
    assert!(size.right <= 380 && size.bottom <= 238 && (size.right == 380 || size.bottom == 238) && real.0 > 380, "{size:?} von {real:?}");
    assert!((0..size.bottom).any(|y| image.read(y).iter().any(|&color| color != image.read(0)[0])), "Einfarbig");
    let text = write("Vorschau.txt", "Erste Zeile\r\n\tzweite\u{202e}\r\n".as_bytes());
    let Shown::Text(lines) = paper(&text) else { panic!("Kein Text") };
    assert!(lines == ["Erste Zeile", "    zweite"], "{lines:?}");
    for (name, data) in [("Kaputt.png", &b"\x89PNG\r\n\x1a\nabc"[..]), ("Daten.txt", &[1, 0, 2, 0])] {
        assert!(matches!(paper(&write(name, data)), Shown::Nothing), "{name}");
    }
    assert!(matches!(paper(&alloc::format!("{home}\\Gibt es nicht.txt")), Shown::Nothing));
    // Niemand wartet mehr darauf.
    assert!(matches!(look(&text, &Kinds::Paper(380, 238), &who, &|| false), Shown::Nothing));
    // Das Ende des Helfers sieht nicht wie ein Absturz aus, sonst käme bei jedem schnellen Tippen eine Mitteilung.
    let helper = Helper::new(start::FILES, "/vorschau", &who, Token::viewing().unwrap(), None, &|| false).unwrap();
    let process = helper.process.clone();
    drop(helper);
    assert!(!(0xc000_0000..).contains(&process.status().0), "{:?}", process.status());
    let Shown::Folder(names, count) = look(&home, &Kinds::Folder, &who, &|| true) else { panic!("Kein Ordner") };
    assert!(count >= names.len() && names.iter().any(|(_, folder)| *folder), "{names:?}");
    let Shown::Program(icon, _) = look(start::FILES, &Kinds::Program(80), &who, &|| true) else { panic!("Kein Programm") };
    assert!(icon.len() == 80 * 80);
    let facts = facts(who.clone()).expect("Einstellungen antworten nicht");
    assert!(facts.topics.len() > 40 && facts.engine.as_ref().is_some_and(|engine| engine.1.contains("%s")), "{} Einstellungen", facts.topics.len());
    println!("Test Vorschau: OK, Bild in {} ms", took / MILLISECOND);
}
