// SPDX-License-Identifier: GPL-2.0-or-later
//! „Über dieses System“: was im PC steckt, mit Modell. Nur Festes, was gerade ausgelastet ist, zeigt der Systemmonitor.
use crate::{naming, hardware::{plain, report, Card, Facts, Section}, *};
use client::ntdll::NtQuerySystemInformation;
use nt::{system::*, Status};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemFirmwareTable(provider: u32, table: u32, buffer: *mut u8, size: u32) -> u32;
    fn GlobalAlloc(flags: u32, size: usize) -> u64;
    fn GlobalLock(block: u64) -> *mut u16;
    fn GlobalUnlock(block: u64) -> i32;
    fn GlobalFree(block: u64) -> u64;
}
#[bridge::import]
#[link(name = "comdlg32", kind = "raw-dylib")]
extern "system" {
    pub fn GetSaveFileNameW(request: *mut Request) -> i32;
}

const VERSION: &str = concat!("Version ", env!("FASSUNG"), " vom ", env!("STAND"), ", 64 Bit, UEFI");
/// Name, Version mit Build und Tag der letzten Änderung
const PARTS: &[[&str; 3]] = include!(concat!(env!("OUT_DIR"), "/teile.rs"));
/// Was nicht von hier kommt, ausführlich in `docs/Fremde-Teile.md`
const OTHERS: &[[&str; 3]] = &[["Vorlage für den Player", "Juxtopposed", "CC BY 4.0"], ["Opus abspielen", "Xiph.Org und andere", "BSD-3-Clause"], ["Tabellen für MP3", "minimp3", "CC0"], ["RAR entpacken", "libarchive", "BSD-2-Clause"],
    ["Schriften und Emojis", "Braille Institute, Google", "OFL 1.1"], ["Tastaturen", "Unicode", "Unicode"]];
const TOP: i32 = 88;
/// Zeile, Platz für eine Überschrift und zwischen zwei Abschnitten
const ROW: i32 = 36;
const TITLE: i32 = 32;
const GAP: i32 = 20;
/// Ab dieser Breite stehen zwei Karten nebeneinander, darunter werden Tabellen zu Listen.
const TWO: i32 = 720;
const LISTS: i32 = 560;
/// Platz für den Namen in einer Karte aus Paaren
const NAMES: i32 = 150;

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Copy,
    Save,
}
#[derive(Default)]
pub struct Page {
    sections: Vec<Section>,
}
/// Wo ein Abschnitt steht, ohne die Überschrift darüber, und die Höhe seiner Zeilen
struct Place {
    area: Rect,
    rows: Vec<i32>,
}

pub fn ask(class: u32) -> Vec<u8> {
    let (mut data, mut needed) = (vec![0u8; 4096], 0);
    loop {
        match unsafe { NtQuerySystemInformation(class, data.as_mut_ptr(), data.len() as u32, &mut needed) } {
            Status::SUCCESS => {
                data.truncate(needed as usize);
                return data;
            }
            Status::INFO_LENGTH_MISMATCH if needed as usize > data.len() => data.resize(needed as usize + 256, 0),
            _ => return Vec::new(),
        }
    }
}
unsafe fn read() -> Vec<Section> {
    let mut table = vec![0u8; GetSystemFirmwareTable(FIRMWARE_SMBIOS, 0, null_mut(), 0) as usize];
    GetSystemFirmwareTable(FIRMWARE_SMBIOS, 0, table.as_mut_ptr(), table.len() as u32);
    let numbers: Vec<u32> = ask(SYSTEM_CARDS).chunks_exact(4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]])).collect();
    let cards: Vec<Card> = numbers.chunks_exact(3).map(|row| Card { id: row[0], class: row[1], link: row[2] }).collect();
    let numbers: Vec<u32> = ask(SYSTEM_DRIVES).chunks_exact(4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]])).collect();
    let drives: Vec<DriveRow> = numbers.chunks_exact(4).map(|row| DriveRow { letter: row[0], disk: row[1], sectors: [row[2], row[3]] }).collect();
    let disk = ask(SYSTEM_DEVICES).first_chunk::<8>().map_or(0, |first| u64::from_le_bytes(*first));
    let (mut usable, mut all, mut free) = (0, 0, 0);
    GetDiskFreeSpaceExW(wide("C:\\").as_ptr(), &mut usable, &mut all, &mut free);
    let screen = wallpaper::screen();
    let names = wallpaper::read_file(crate::hardware::NAMES).and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default();
    let parts = Section { title: "Teile von NyuOS".into(), head: vec!["Teil", "Version", "Zuletzt geändert"], rows: PARTS.iter().map(|row| row.map(String::from).to_vec()).collect() };
    let mut sections = report(&Facts { names: &names, smbios: table.get(8..).unwrap_or(&[]), edid: &ask(SYSTEM_SCREEN), shown: (screen[16], screen[17]), cards: &cards, disk: (disk, all), drives: &drives });
    sections.push(parts);
    sections.push(Section { title: "Von anderen".into(), head: vec!["Was", "Von wem", "Lizenz"], rows: OTHERS.iter().map(|row| row.map(String::from).to_vec()).collect() });
    sections
}
/// So hoch wird ein Text, wenn er umbrechen darf.
unsafe fn tall(dc: u64, text: &str, width: i32) -> i32 {
    let high = |text: &str| {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut area = Rect::new(0, 0, width.max(40), 0);
        // DT_WORDBREAK, DT_CALCRECT, DT_NOPREFIX
        DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut area, 0xc10);
        area.bottom - area.top
    };
    ROW + (high(text) - high("X")).max(0)
}
/// Eine Zeile einer Tabelle als Name und Rest, wenn für Spalten kein Platz ist
fn folded(row: &[String]) -> (String, String) {
    (row[0].clone(), row[1..].iter().filter(|cell| !cell.is_empty()).cloned().collect::<Vec<_>>().join(", "))
}

impl Page {
    pub fn refresh(&mut self) {
        self.sections = unsafe { read() };
    }
    fn places(&self, client: &Rect, scroll: i32, naming: &naming::Page) -> Vec<Place> {
        let (left, width) = (side(client) + EDGE, client.right - side(client) - 2 * EDGE);
        let top = naming.bottom(client, below(client, scroll)) + GAP;
        let mut ends = [top; 2];
        let half = (width - GAP) / 2;
        unsafe {
            let dc = GetDC(0);
            let old = SelectObject(dc, GetStockObject(17));
            let places = self.sections.iter().enumerate().map(|(at, section)| {
                let pairs = section.head.is_empty();
                // Links der Prozessor, rechts daneben alles andere aus Paaren, Tabellen über die ganze Breite
                let (column, width) = if pairs && width >= TWO { (usize::from(at > 0), half) } else { (0, width) };
                if !pairs || width != half {
                    ends = [ends[0].max(ends[1]); 2];
                }
                let mut rows: Vec<i32> = section.rows.iter().map(|row| match pairs {
                    true => tall(dc, &row[1], width - 2 * TILE_GAP - NAMES),
                    false if width < LISTS => if row.len() > 1 { 56 } else { ROW },
                    false => ROW,
                }).collect();
                if !pairs && width >= LISTS {
                    rows.insert(0, ROW);
                }
                let area = Rect::sized(left + column as i32 * (half + GAP), ends[column] + TITLE, width, rows.iter().sum());
                ends[column] = area.bottom + GAP;
                Place { area, rows }
            }).collect();
            SelectObject(dc, old);
            ReleaseDC(0, dc);
            places
        }
    }
    pub fn bottom(&self, client: &Rect, scroll: i32, naming: &naming::Page) -> i32 {
        self.places(client, scroll, naming).iter().map(|place| place.area.bottom).max().unwrap_or(HEAD)
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, (large, section_font): (u64, u64)) {
        let normal = GetStockObject(17);
        let (left, right) = (side(client) + EDGE, client.right - EDGE);
        let top = HEAD - app.scroll;
        card(dc, &Rect::new(left, top, right, top + head(right - left)));
        logo(dc, left + TILE_GAP + 4, top + 20);
        let end = if head(right - left) == TOP { right - TILE_GAP - WIDTHS[0] - WIDTHS[1] - 20 } else { right - 12 };
        write(dc, large, Rect::new(left + 84, top + 20, end, top + 48), INK, "NyuOS", LINE);
        write(dc, normal, Rect::new(left + 84, top + 47, end, top + 68), MUTED, VERSION, LINE);
        for (area, action) in items(client, app.scroll) {
            app.button(dc, &area, action, if action == Action::About(Do::Copy) { "Alles kopieren" } else { "Als Textdatei speichern" });
        }
        app.naming.paint(app, dc, client, below(client, app.scroll), section_font);
        for (section, place) in self.sections.iter().zip(self.places(client, app.scroll, &app.naming)) {
            let area = place.area;
            if area.bottom < 0 || area.top - TITLE > client.bottom {
                continue;
            }
            write(dc, section_font, Rect { top: area.top - TITLE, bottom: area.top - 6, ..area }, INK, &section.title, LINE);
            card(dc, &area);
            let columns = columns(section, area.width() - 2 * TILE_GAP);
            let mut top = area.top;
            for (at, &height) in place.rows.iter().enumerate() {
                let line = Rect::new(area.left + TILE_GAP, top, area.right - TILE_GAP, top + height);
                if at > 0 {
                    fill(dc, &Rect { bottom: top + 1, ..line }, color(HAIRLINE));
                }
                top += height;
                if section.head.is_empty() {
                    write(dc, normal, Rect { right: line.left + NAMES - 8, bottom: line.top + ROW, ..line }, MUTED, &section.rows[at][0], LINE);
                    let value = Rect { left: line.left + NAMES, ..line };
                    if height == ROW {
                        write(dc, normal, value, INK, &section.rows[at][1], LINE);
                    } else {
                        write(dc, normal, Rect { top: value.top + 8, ..value }, INK, &section.rows[at][1], 0x10);
                    }
                    continue;
                }
                if area.width() < LISTS {
                    let (name, rest) = folded(&section.rows[at]);
                    label(dc, &Rect { left: area.left, right: area.right, ..line }, &name, &rest, 0);
                    continue;
                }
                let mut left = line.left;
                for (cell, &width) in columns.iter().enumerate() {
                    let place = Rect { left, right: (left + width - 12).min(line.right), ..line };
                    match at.checked_sub(1) {
                        None => write(dc, normal, place, MUTED, section.head[cell], LINE),
                        Some(row) => {
                            let text = &section.rows[row][cell];
                            write(dc, normal, place, if text == "leer" { MUTED } else { INK }, text, LINE);
                        }
                    }
                    left += width;
                }
            }
        }
    }
    pub unsafe fn act(&self, window: u64, what: Do) -> Result<(), &'static str> {
        let text = plain(&format!("NyuOS, {VERSION}"), &self.sections);
        match what {
            Do::Copy => if copy(window, &text) { Ok(()) } else { Err("Die Zwischenablage ist gerade belegt. Versuch es gleich noch einmal.") },
            Do::Save => {
                let Some(path) = target(window) else { return Ok(()) };
                // GENERIC_WRITE, CREATE_ALWAYS
                let file = CreateFileW(wide(&path).as_ptr(), 0x4000_0000, 0, 0, 2, 0x80, 0);
                if file == u64::MAX {
                    return Err("Dort lässt sich keine Datei anlegen. Wähl einen anderen Ordner.");
                }
                let mut count = 0;
                let done = WriteFile(file, text.as_ptr(), text.len() as u32, &mut count, 0) != 0 && count as usize == text.len();
                CloseHandle(file);
                if done { Ok(()) } else { Err("Die Datei ist nicht vollständig, vielleicht ist kein Platz mehr frei.") }
            }
        }
    }
}
/// Breite der Spalten nach dem längsten Text darin. Zu schmal wird keine, der Rest wächst mit.
fn columns(section: &Section, width: i32) -> Vec<i32> {
    let wants: Vec<i32> = (0..section.head.len()).map(|at| {
        let texts = section.rows.iter().map(|row| row[at].chars().count()).chain([section.head[at].chars().count()]);
        (texts.max().unwrap_or(0) as i32).clamp(6, 34) + 3
    }).collect();
    let all: i32 = wants.iter().sum::<i32>().max(1);
    wants.iter().map(|want| width * want / all).collect()
}
const WIDTHS: [i32; 2] = [130, 200];
/// Höhe der Karte oben, im schmalen Fenster stehen die Knöpfe darunter.
fn head(width: i32) -> i32 {
    if width >= 700 { TOP } else { TOP + 48 }
}
/// Hier fängt an, wie der PC heißt.
pub fn below(client: &Rect, scroll: i32) -> i32 {
    HEAD + head(client.right - side(client) - 2 * EDGE) + GAP - scroll
}
pub fn items(client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
    let (left, right) = (side(client) + EDGE, client.right - EDGE);
    let wide = head(right - left) == TOP;
    let (start, top) = if wide { (right - TILE_GAP - WIDTHS[0] - WIDTHS[1] - 8, HEAD + 28) } else { (left + TILE_GAP, HEAD + TOP) };
    [Do::Copy, Do::Save].into_iter().enumerate().map(|(at, what)| {
        (Rect::sized(start + at as i32 * (WIDTHS[0] + 8), top - scroll, WIDTHS[at], 32), Action::About(what))
    }).collect()
}
unsafe fn copy(window: u64, text: &str) -> bool {
    let text = wide(text);
    if OpenClipboard(window) == 0 {
        return false;
    }
    EmptyClipboard();
    // GMEM_MOVEABLE, CF_UNICODETEXT
    let block = GlobalAlloc(2, 2 * text.len());
    let target = GlobalLock(block);
    let done = !target.is_null() && {
        target.copy_from_nonoverlapping(text.as_ptr(), text.len());
        GlobalUnlock(block);
        SetClipboardData(13, block) != 0
    };
    if !done && block != 0 {
        GlobalFree(block);
    }
    CloseClipboard();
    done
}
unsafe fn target(window: u64) -> Option<String> {
    let mut file = [0u16; 1024];
    let name = wide("Über dieses System.txt");
    file[..name.len()].copy_from_slice(&name);
    let mut folder = [0u16; 300];
    GetEnvironmentVariableW(wide("USERPROFILE").as_ptr(), folder.as_mut_ptr(), 300);
    let (filter, caption) = (wide("Textdateien (*.txt)\0*.txt\0"), wide("Als Textdatei speichern"));
    // OFN_OVERWRITEPROMPT, OFN_HIDEREADONLY, OFN_PATHMUSTEXIST
    let mut request = Request::new(window, &filter, &mut file, &folder, &caption, 0x806);
    (GetSaveFileNameW(&mut request) != 0).then(|| String::from_utf16_lossy(slice(file.as_ptr())))
}
