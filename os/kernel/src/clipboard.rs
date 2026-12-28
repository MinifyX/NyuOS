// SPDX-License-Identifier: GPL-2.0-or-later
//! Was ein Programm für andere kopiert hat: Text, und dazu Bytes, in die `user32` alles Übrige packt.
//!
//! Lesen und ändern darf es nur das Programm, dessen Fenster gerade vorn ist. Im Hintergrund kann also keines
//! mithören, was der Benutzer kopiert, oder ihm etwas unterschieben.
//!
//! Dazu der Verlauf für Windows+V. Den sieht kein Programm, nur der Benutzer. Er steht nur im Speicher, läuft ab und wird
//! danach überschrieben. Was ein Programm wie ein Kennwortspeicher davon ausnimmt, kommt gar nicht erst hinein.
use crate::{desktop, memory::user, process, scheduler::Mutex, time::{self, SECOND}};
use alloc::{collections::VecDeque, format, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{compiler_fence, Ordering};
use nt::{Status, CLIPBOARD_LIMIT};

/// Mehr Text nimmt sie nicht, in Zeichen zu zwei Bytes.
const LIMIT: usize = 4 << 20;
/// Der Heap gibt nichts Großes am Stück her.
const PIECE: usize = 64 * 1024;
/// So viel merkt sich der Verlauf höchstens.
const MOST: usize = 25;
const MOST_BYTES: usize = 16 << 20;
/// Solange bleibt etwas im Verlauf, wenn der Benutzer nichts anderes will.
pub const USUAL: u64 = 5 * 60;
/// So groß ist die Vorschau eines Bilds höchstens.
pub const SMALL: (i32, i32) = (84, 48);

/// Überschreibt. Der Compiler darf das nicht weglassen, auch wenn danach niemand mehr liest.
pub fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    core::hint::black_box(bytes);
    compiler_fence(Ordering::SeqCst);
}
/// Inhalt in Stücken. Weg ist er erst, wenn ihn weder die Zwischenablage noch der Verlauf braucht, dann aber wirklich.
#[derive(Default)]
struct Pieces(Vec<Vec<u8>>);
impl Drop for Pieces {
    fn drop(&mut self) {
        self.0.iter_mut().for_each(|piece| wipe(piece));
    }
}
#[derive(Clone, Default)]
struct Store {
    pieces: Option<Arc<Pieces>>,
    bytes: usize,
}
impl Store {
    const EMPTY: Self = Store { pieces: None, bytes: 0 };

    /// `read` füllt ein Stück ab dieser Stelle.
    fn new(bytes: usize, mut read: impl FnMut(usize, &mut [u8]) -> Result<(), Status>) -> Result<Self, Status> {
        if bytes == 0 {
            return Ok(Store::EMPTY);
        }
        let mut pieces = Pieces::default();
        pieces.0.try_reserve_exact(bytes.div_ceil(PIECE)).map_err(|_| Status::NO_MEMORY)?;
        for at in (0..bytes).step_by(PIECE) {
            let length = PIECE.min(bytes - at);
            process::check_room(length)?;
            let mut piece = Vec::new();
            piece.try_reserve_exact(length).map_err(|_| Status::NO_MEMORY)?;
            piece.resize(length, 0);
            pieces.0.push(piece);
            read(at, pieces.0.last_mut().unwrap())?;
        }
        Ok(Store { pieces: Some(Arc::new(pieces)), bytes })
    }
    fn copy_in(from: u64, bytes: usize) -> Result<Self, Status> {
        Store::new(bytes, |at, piece| user::read_bytes(from.wrapping_add(at as u64), piece))
    }
    fn of(bytes: &[u8]) -> Result<Self, Status> {
        Store::new(bytes.len(), |at, piece| {
            piece.copy_from_slice(&bytes[at..at + piece.len()]);
            Ok(())
        })
    }
    fn pieces(&self) -> &[Vec<u8>] {
        self.pieces.as_ref().map_or(&[], |pieces| &pieces.0)
    }
    fn copy_out(&self, to: u64) -> Result<(), Status> {
        for (i, piece) in self.pieces().iter().enumerate() {
            user::write_bytes(to.wrapping_add((i * PIECE) as u64), piece)?;
        }
        Ok(())
    }
    fn read<const N: usize>(&self, at: usize) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        for (i, byte) in bytes.iter_mut().enumerate() {
            let at = at.checked_add(i).filter(|&at| at < self.bytes)?;
            *byte = self.pieces()[at / PIECE][at % PIECE];
        }
        Some(bytes)
    }
    fn number(&self, at: usize) -> Option<u32> {
        self.read(at).map(u32::from_le_bytes)
    }
    fn chars(&self) -> impl Iterator<Item = char> + '_ {
        let units = self.pieces().iter().flat_map(|piece| piece.chunks_exact(2)).map(|two| u16::from_le_bytes([two[0], two[1]]));
        char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}'))
    }
    fn first_line(&self) -> impl Iterator<Item = char> + '_ {
        self.chars().take_while(|c| !matches!(c, '\r' | '\n')).map(|c| if c == '\t' { ' ' } else { c }).filter(|&c| is_visible(c))
    }
    fn is_same(&self, other: &Store) -> bool {
        self.bytes == other.bytes && self.pieces() == other.pieces()
    }
}

/// Ein Eintrag, so wie er in der Liste steht
#[derive(Clone)]
pub struct Shown {
    pub id: u32,
    pub kind: Kind,
    /// Höchstens ein paar Zeilen, ohne unsichtbare Zeichen
    pub text: String,
    /// Verkleinertes Bild und wie breit es ist
    pub small: Arc<(i32, Vec<u32>)>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Text,
    /// Sieht nach Kennwort oder Schlüssel aus und bleibt verdeckt, bis der Benutzer es sehen will.
    Secret,
    Files,
    Picture,
    Other,
}
impl Drop for Shown {
    fn drop(&mut self) {
        // Nullen sind gültiges UTF-8.
        wipe(unsafe { self.text.as_bytes_mut() });
    }
}
struct Past {
    text: Store,
    more: Store,
    web: bool,
    since: u64,
    shown: Shown,
}
struct Clipboard {
    text: Store,
    more: Store,
    /// Ein Browser hat es hineingelegt.
    web: bool,
    /// Ändert sich mit jedem neuen Inhalt.
    number: u32,
    /// Neueste zuerst
    past: VecDeque<Past>,
    next: u32,
    wanted: bool,
    /// Sekunden, 0 = bis zum Abmelden
    lasts: u64,
}
static CLIPBOARD: Mutex<Clipboard> = Mutex::new(Clipboard { text: Store::EMPTY, more: Store::EMPTY, web: false, number: 0, past: VecDeque::new(), next: 1, wanted: true, lasts: USUAL });

impl Clipboard {
    fn put(&mut self, text: Store, more: Store) {
        (self.text, self.more, self.web) = (text, more, false);
        self.number = self.number.wrapping_add(1).max(1);
    }
    /// Nimmt den jetzigen Inhalt in den Verlauf auf, falls er dorthin darf.
    fn remember(&mut self) {
        let (text, more) = (self.text.clone(), self.more.clone());
        if !self.wanted || text.bytes + more.bytes == 0 || text.bytes + more.bytes > MOST_BYTES {
            return;
        }
        let parts = parts(&more);
        if parts.iter().any(|part| part.is_private(&more)) {
            return;
        }
        // Dasselbe noch einmal rückt nur nach vorn. Manche Programme legen denselben Text mehrmals mit immer mehr dazu ab.
        self.past.retain(|past| !(past.text.is_same(&text) && (text.bytes > 0 || past.more.is_same(&more))));
        let id = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        let Some(shown) = describe(id, &text, &more, &parts) else { return };
        if self.past.try_reserve(1).is_err() {
            return;
        }
        self.past.push_front(Past { text, more, web: self.web, since: time::now(), shown });
        while self.past.len() > MOST || self.past.iter().map(|past| past.text.bytes + past.more.bytes).sum::<usize>() > MOST_BYTES {
            self.past.pop_back();
        }
    }
    fn expire(&mut self) {
        let (now, lasts) = (time::now(), self.lasts.saturating_mul(SECOND));
        self.past.retain(|past| lasts == 0 || now.saturating_sub(past.since) < lasts);
    }
}

/// Teil des Pakets von `user32`: Format, Name und wo sein Inhalt steht
struct Part {
    format: u32,
    name: String,
    at: usize,
    bytes: usize,
}
impl Part {
    /// Damit nehmen Programme etwas vom Verlauf aus.
    fn is_private(&self, more: &Store) -> bool {
        match &*self.name {
            "ExcludeClipboardContentFromMonitorProcessing" | "Clipboard Viewer Ignore" => true,
            "CanIncludeInClipboardHistory" => self.bytes < 4 || more.number(self.at) == Some(0),
            _ => false,
        }
    }
}
/// Liest das Paket. Es kommt von einem Programm und kann alles Mögliche enthalten.
fn parts(more: &Store) -> Vec<Part> {
    let (mut found, mut at) = (Vec::new(), 0);
    while found.len() < 64 {
        let [Some(format), Some(units), Some(bytes)] = [0, 4, 8].map(|i| more.number(at + i)) else { break };
        let (units, bytes) = (units as usize, bytes as usize);
        let start = at + 12 + 2 * units;
        if units > 255 || start.checked_add(bytes).is_none_or(|end| end > more.bytes) {
            break;
        }
        let name = char::decode_utf16((0..units).map_while(|i| more.read(at + 12 + 2 * i).map(u16::from_le_bytes))).map(|c| c.unwrap_or('?')).collect();
        found.push(Part { format, name, at: start, bytes });
        at = start + bytes;
    }
    found
}
const DIB: u32 = 8;
const FILES: u32 = 15;
const DIB_V5: u32 = 17;

/// Was in der Liste davon steht
fn describe(id: u32, text: &Store, more: &Store, parts: &[Part]) -> Option<Shown> {
    /// Mehr passt nie in zwei Zeilen.
    const LONG: usize = 240;
    let none = || Arc::new((0, Vec::new()));
    let plain = |c: &char| is_visible(*c) || *c == '\n';
    if let Some(names) = parts.iter().find(|part| part.format == FILES).and_then(|part| files(more, part)) {
        let lines = names.iter().map(|name| name.chars().filter(|&c| is_visible(c)).take(LONG).collect::<String>()).collect::<Vec<_>>().join("\n");
        return Some(Shown { id, kind: Kind::Files, text: lines, small: none() });
    }
    if text.bytes > 0 {
        // Der ganze Text entscheidet, ob er verdeckt wird, gezeigt wird nur der Anfang.
        let mut all: String = text.chars().take_while(|&c| c != '\0').take(16 * 1024).collect();
        let kind = if konten::geheim::is_secret(&all) { Kind::Secret } else { Kind::Text };
        let short = all.trim().chars().map(|c| if c == '\t' { ' ' } else { c }).filter(plain).take(LONG).collect();
        wipe(unsafe { all.as_bytes_mut() });
        return Some(Shown { id, kind, text: short, small: none() });
    }
    if let Some(((width, height), small)) = parts.iter().filter(|part| matches!(part.format, DIB | DIB_V5)).find_map(|part| picture(more, part)) {
        return Some(Shown { id, kind: Kind::Picture, text: format!("{width} × {height}"), small: Arc::new(small) });
    }
    (more.bytes > 0).then(|| Shown { id, kind: Kind::Other, text: String::new(), small: none() })
}
/// Namen aus einer Dateiliste (DROPFILES), höchstens drei und dahinter, wie viele es noch sind
fn files(more: &Store, part: &Part) -> Option<Vec<String>> {
    let (start, wide) = (more.number(part.at)? as usize, more.number(part.at + 16)? != 0);
    let end = part.at + part.bytes;
    if !wide || part.bytes < 20 {
        return None;
    }
    let (mut names, mut name, mut count, mut at) = (Vec::new(), String::new(), 0usize, part.at.checked_add(start)?);
    let mut units = core::iter::from_fn(|| {
        let unit = (at + 2 <= end).then(|| more.read(at).map(u16::from_le_bytes)).flatten()?;
        at += 2;
        Some(unit)
    }).take(64 * 1024);
    loop {
        let one: Vec<u16> = units.by_ref().take_while(|&unit| unit != 0).collect();
        if one.is_empty() {
            break;
        }
        count += 1;
        if names.len() < 3 {
            name.clear();
            name.extend(char::decode_utf16(one).map(|c| c.unwrap_or('?')));
            names.push(name.trim_end_matches('\\').rsplit('\\').next().unwrap_or("").into());
        }
    }
    if count > names.len() {
        names.push(format!("und {} mehr", count - names.len()));
    }
    (count > 0).then_some(names)
}
type Small = (i32, Vec<u32>);
/// Größe eines Bilds und eine Vorschau davon. Die gibt es nur bei 24 und 32 Bit, das nehmen fast alle.
fn picture(more: &Store, part: &Part) -> Option<((i32, i32), Small)> {
    let number = |at: usize| (at + 4 <= part.bytes).then(|| more.number(part.at + at)).flatten();
    let (head, width, height) = (number(0)? as usize, number(4)? as i32, number(8)? as i32);
    let (depth, packing) = ((number(12)? >> 16) as usize, number(16)?);
    if !(40..=124).contains(&head) || !(1..=1 << 15).contains(&width) || height == 0 || height.unsigned_abs() > 1 << 15 {
        return None;
    }
    let (rows, size) = (height.abs(), (width, height.abs()));
    let start = head + if packing == 3 && head == 40 { 12 } else { 0 };
    let stride = (width as usize * depth).div_ceil(32) * 4;
    if !matches!((depth, packing), (24 | 32, 0) | (32, 3)) || start + stride * rows as usize > part.bytes {
        return Some((size, (0, Vec::new())));
    }
    // So groß es geht, ohne es zu verzerren. Kleine Bilder bleiben, wie sie sind.
    let wide = SMALL.0.min(width).min((SMALL.1 * width / rows).max(1));
    let high = (wide * rows / width).clamp(1, SMALL.1);
    let point = |x: i32, y: i32| -> [u32; 3] {
        let line = if height > 0 { rows - 1 - y } else { y } as usize;
        let color: [u8; 3] = more.read(part.at + start + line * stride + x as usize * depth / 8).unwrap_or_default();
        color.map(u32::from)
    };
    let small = (0..wide * high).map(|i| {
        let (x, y) = (i % wide, i / wide);
        // Mittel aus neun Stellen, einzelne Punkte flimmerten.
        let mut sum = [0; 3];
        for (dx, dy) in (0..9).map(|i| (i % 3, i / 3)) {
            let color = point((x * 6 + 2 * dx + 1) * width / (6 * wide), (y * 6 + 2 * dy + 1) * rows / (6 * high));
            sum.iter_mut().zip(color).for_each(|(sum, part)| *sum += part);
        }
        let [blue, green, red] = sum.map(|sum| sum / 9);
        red << 16 | green << 8 | blue
    }).collect();
    Some((size, (wide, small)))
}

fn check(process: u32) -> Result<(), Status> {
    if desktop::is_active(process) { Ok(()) } else { Err(Status::ACCESS_DENIED) }
}

/// Für den nächsten Benutzer. Dessen Einstellungen kommen gleich nach dem Anmelden.
pub fn clear() {
    let mut clipboard = CLIPBOARD.lock();
    clipboard.put(Store::EMPTY, Store::EMPTY);
    clipboard.past.clear();
    (clipboard.wanted, clipboard.lasts) = (true, USUAL);
}

/// Legt Zeichen und Bytes hinein, jeweils ab einer Adresse. Geht das nicht, ist sie danach leer, sonst fügte der Benutzer woanders
/// unbemerkt etwas Altes ein.
pub fn set(process: u32, (text, units): (u64, u64), (more, bytes): (u64, u64)) -> Result<u32, Status> {
    check(process)?;
    let web = is_browser(process);
    let number = {
        let mut clipboard = CLIPBOARD.lock();
        clipboard.put(Store::EMPTY, Store::EMPTY);
        clipboard.number
    };
    let within = |size: u64, limit| usize::try_from(size).ok().filter(|&size| size <= limit).ok_or(Status::INSUFFICIENT_RESOURCES);
    let (units, bytes) = (within(units, LIMIT)?, within(bytes, CLIPBOARD_LIMIT)?);
    let text = Store::copy_in(text, 2 * units)?;
    let more = Store::copy_in(more, bytes)?;
    // Das kann gedauert haben. Inzwischen ist vielleicht ein anderes Programm vorn oder ein anderer Benutzer da.
    check(process)?;
    let mut clipboard = CLIPBOARD.lock();
    if clipboard.number != number {
        return Err(Status::ACCESS_DENIED);
    }
    clipboard.put(text, more);
    clipboard.web = web;
    clipboard.remember();
    Ok(clipboard.number)
}
// shortcut: nur bekannte Namen. Ein Browser, der anders heißt, fällt nicht auf, bis Programme sagen, dass sie einer sind.
fn is_browser(process: u32) -> bool {
    const BROWSERS: [&str; 9] = ["firefox", "chrome", "chromium", "msedge", "brave", "opera", "vivaldi", "librewolf", "waterfox"];
    let mut found = false;
    crate::scheduler::visit_programs(|thread| if thread.process.id == process {
        let name = &thread.process.name;
        let name = name.get(..name.len().saturating_sub(4)).filter(|_| name.to_ascii_lowercase().ends_with(".exe")).unwrap_or(name);
        found = BROWSERS.iter().any(|own| name.eq_ignore_ascii_case(own));
    });
    found
}
/// Kommt der jetzige Inhalt aus einem Browser?
pub fn is_from_web() -> bool {
    CLIPBOARD.lock().web
}
#[cfg(feature = "selftest")]
pub fn pretend_web() {
    CLIPBOARD.lock().web = true;
}
/// Text vom System selbst, etwa die Uhrzeit
pub fn set_text(text: &str) {
    let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let Ok(text) = Store::of(&bytes) else { return };
    let mut clipboard = CLIPBOARD.lock();
    clipboard.put(text, Store::EMPTY);
    clipboard.remember();
}

/// Alles, was noch nicht abgelaufen ist, Neuestes zuerst
pub fn past() -> Vec<Shown> {
    let mut clipboard = CLIPBOARD.lock();
    clipboard.expire();
    clipboard.past.iter().map(|past| past.shown.clone()).collect()
}
/// Macht einen Eintrag wieder zum Inhalt. `false`, wenn es ihn nicht mehr gibt
pub fn take(id: u32) -> bool {
    let mut clipboard = CLIPBOARD.lock();
    clipboard.expire();
    let Some(at) = clipboard.past.iter().position(|past| past.shown.id == id) else { return false };
    let Some(past) = clipboard.past.remove(at) else { return false };
    clipboard.put(past.text.clone(), past.more.clone());
    clipboard.web = past.web;
    clipboard.past.push_front(past);
    true
}
/// Vergisst einen Eintrag. Ist er noch der Inhalt, ist auch der weg: Wer ein Kennwort löscht, will es nicht mehr einfügen können.
pub fn forget(id: u32) {
    let mut clipboard = CLIPBOARD.lock();
    let Some(past) = clipboard.past.iter().position(|past| past.shown.id == id).and_then(|at| clipboard.past.remove(at)) else { return };
    if past.text.is_same(&clipboard.text) && past.more.is_same(&clipboard.more) {
        clipboard.put(Store::EMPTY, Store::EMPTY);
    }
}
pub fn forget_all() {
    let mut clipboard = CLIPBOARD.lock();
    clipboard.past.clear();
    clipboard.put(Store::EMPTY, Store::EMPTY);
}
/// Alle paar Sekunden, damit Abgelaufenes auch dann aus dem Speicher kommt, wenn niemand nachsieht
pub fn expire() {
    CLIPBOARD.lock().expire();
}
/// Ohne Verlauf ist auch der bisherige weg.
pub fn want(wanted: bool) {
    let mut clipboard = CLIPBOARD.lock();
    clipboard.wanted = wanted;
    if !wanted {
        clipboard.past.clear();
    }
}
pub fn set_lasts(seconds: u64) {
    let mut clipboard = CLIPBOARD.lock();
    clipboard.lasts = seconds;
    clipboard.expire();
}
/// Gibt es ihn, und wie viele Sekunden bleibt etwas darin?
pub fn options() -> (bool, u64) {
    let clipboard = CLIPBOARD.lock();
    (clipboard.wanted, clipboard.lasts)
}

/// Erste Zeile zum Einfügen in die Konsole, höchstens `most` Zeichen. Nie mehr: Ein Zeilenende führte dort sofort aus,
/// was ein Programm hineingelegt hat. Unsichtbare Zeichen bleiben weg, damit man sieht, was man bestätigt.
pub fn first_line(most: usize) -> String {
    CLIPBOARD.lock().text.first_line().take(most).collect()
}
/// Dasselbe für ein Eingabefeld, ohne dass davon im Speicher etwas liegen bleibt. Liefert die Anzahl.
pub fn read_line(to: &mut [char]) -> usize {
    CLIPBOARD.lock().text.first_line().zip(to).map(|(c, to)| *to = c).count()
}
/// Kein Steuerzeichen, auch keines, das nur die Schreibrichtung ändert
pub fn is_visible(c: char) -> bool {
    !c.is_control() && !matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
        | '\u{e000}'..='\u{f8ff}')
}

/// Schreibt nach `info` Nummer, Zeichen und Bytes. Den Inhalt gibt es nur, wenn beides ganz in die Puffer passt.
pub fn get(process: u32, (text, units): (u64, u64), (more, bytes): (u64, u64), info: u64) -> Result<(), Status> {
    check(process)?;
    let (own_text, own_more, number) = {
        let clipboard = CLIPBOARD.lock();
        (clipboard.text.clone(), clipboard.more.clone(), clipboard.number)
    };
    user::write(info, [number, (own_text.bytes / 2) as u32, own_more.bytes as u32])?;
    if units < (own_text.bytes / 2) as u64 || bytes < own_more.bytes as u64 {
        return Err(Status::BUFFER_TOO_SMALL);
    }
    own_text.copy_out(text)?;
    own_more.copy_out(more)
}

#[cfg(feature = "selftest")]
pub fn test() {
    use crate::println;
    let put = |text: &str, parts: &[(u32, &str, &[u8])]| {
        let mut more = Vec::new();
        for (format, name, bytes) in parts {
            let name: Vec<u16> = name.encode_utf16().collect();
            more.extend([*format, name.len() as u32, bytes.len() as u32].iter().flat_map(|number| number.to_le_bytes()));
            more.extend(name.iter().flat_map(|unit| unit.to_le_bytes()));
            more.extend_from_slice(bytes);
        }
        let text: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut clipboard = CLIPBOARD.lock();
        clipboard.put(Store::of(&text).unwrap(), Store::of(&more).unwrap());
        clipboard.remember();
    };
    clear();
    put("eins", &[]);
    put("zwei\tdrei\r\nvier\u{202e}", &[]);
    put("ghp_x7Kq2mVb9RtLw4ZsNc8YpEj3HdUf6GaTo1Xi", &[]);
    let list = |past: Vec<Shown>| past.iter().map(|one| (one.kind, one.text.clone())).collect::<Vec<_>>();
    let all = list(past());
    assert!(all.len() == 3 && all[0].0 == Kind::Secret && all[1] == (Kind::Text, "zwei drei\nvier".into()) && all[2].1 == "eins", "{all:?}");
    // Zweimal dasselbe steht nur einmal da, und wer es wählt, bekommt es zurück.
    put("eins", &[(0xc000, "HTML Format", b"<b>eins</b>")]);
    assert!(past().len() == 3 && past()[0].text == "eins");
    let last = past()[2].id;
    assert!(take(last) && first_line(99) == "zwei drei" && past()[0].id == last && !take(9999));
    forget(last);
    assert!(past().len() == 2 && first_line(99).is_empty());
    // Was ein Kennwortspeicher markiert, bleibt draußen, lässt sich aber einfügen.
    for (name, bytes) in [("ExcludeClipboardContentFromMonitorProcessing", &[][..]), ("CanIncludeInClipboardHistory", &[0; 4]), ("Clipboard Viewer Ignore", &[1])] {
        put("geheim", &[(0xc000, "Etwas", b"1234"), (0xc000, name, bytes)]);
        assert!(past().len() == 2 && first_line(99) == "geheim", "{name}");
    }
    put("offen", &[(0xc000, "CanIncludeInClipboardHistory", &[1, 0, 0, 0])]);
    assert!(past().len() == 3);
    // Bild mit 2 mal 2 Punkten, unterste Zeile zuerst
    let mut dib: Vec<u8> = [40u32, 2, 2, 24 << 16 | 1, 0, 0, 0, 0, 0, 0].iter().flat_map(|number| number.to_le_bytes()).collect();
    dib.extend([0, 0, 255, 0, 255, 0, 0, 0, 255, 0, 0, 255, 255, 255, 0, 0]);
    put("", &[(DIB, "", &dib)]);
    let picture = past()[0].clone();
    assert!(picture.kind == Kind::Picture && picture.text == "2 × 2" && *picture.small == (2, alloc::vec![0xff, 0xffffff, 0xff0000, 0xff00]), "{:x?}", picture.small);
    // Dateien
    let mut drop_files: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|number| number.to_le_bytes()).collect();
    drop_files.extend("C:\\a\\Eins.txt\0C:\\b\\\0C:\\c\0C:\\d\0C:\\e\0\0".encode_utf16().flat_map(u16::to_le_bytes));
    put("", &[(FILES, "", &drop_files)]);
    assert!(list(past())[0] == (Kind::Files, "Eins.txt\nb\nc\nund 2 mehr".into()));
    // Kaputte Pakete: nichts davon darf schaden.
    for cut in 0..dib.len() {
        put("", &[(DIB, "", &dib[..cut]), (FILES, "", &drop_files[..cut])]);
    }
    for bad in [[u32::MAX; 3], [8, 255, u32::MAX], [15, 0, 40], [8, 256, 0]] {
        let bytes: Vec<u8> = bad.iter().flat_map(|number| number.to_le_bytes()).chain([0xff; 60]).collect();
        let mut clipboard = CLIPBOARD.lock();
        clipboard.put(Store::EMPTY, Store::of(&bytes).unwrap());
        clipboard.remember();
    }
    // Grenzen: Anzahl, Größe, Zeit
    forget_all();
    (0..40).for_each(|i| put(&format!("Eintrag {i}"), &[]));
    assert!(past().len() == MOST && past()[0].text == "Eintrag 39");
    (0..5).for_each(|i| put(&format!("Groß {i}"), &[(0xc001, "Viel", &alloc::vec![i as u8; 1 << 20])]));
    assert!(CLIPBOARD.lock().past.iter().map(|past| past.more.bytes).sum::<usize>() <= MOST_BYTES);
    // Der PC läuft erst ein paar Sekunden, also eine Sekunde Frist und die Hälfte schon älter.
    set_lasts(0);
    CLIPBOARD.lock().past.iter_mut().enumerate().for_each(|(i, past)| past.since = if i < 10 { time::now() } else { 0 });
    let before = past().len();
    set_lasts(1);
    assert!(before == MOST && past().len() == 10, "Läuft nicht ab: {before}, {}", past().len());
    set_lasts(USUAL);
    want(false);
    put("nichts", &[]);
    assert!(past().is_empty() && first_line(99) == "nichts");
    clear();
    println!("Test Zwischenablage: OK");
}
