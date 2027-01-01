// SPDX-License-Identifier: GPL-2.0-or-later
//! Wallpapers as one file (`.nyuwall`), to keep or to give away: what the editor shows on one screen goes in, and comes out again on
//! another PC. Pictures that come with NyuOS are only named, own ones are inside, without what the camera wrote into them.
use crate::{lock, wallpaper::{self, Series}};
use alloc::{format, string::String, vec::Vec};
use client::{kernel32::*, NO_HANDLE};
use grafik::{jpeg, parcel::{without_traces, Clock, Parcel, Picture, Source, CLOCK_FLAGS, DAY, NIGHT, SERIES}, trail, RINGS};
use gui::wide;
use nt::lock::*;

pub const ENDING: &str = ".nyuwall";
pub const FILTER: &str = "Hintergrund von NyuOS (*.nyuwall)\0*.nyuwall\0";
const SHIPPED: &str = r"C:\Windows\Bilder\";
const DAMAGED: &str = "Das ist kein Hintergrund von NyuOS, oder die Datei ist beschädigt.";
const UNKNOWN: &str = "Dieser Hintergrund braucht ein Bild, das es in dieser Fassung von NyuOS nicht gibt.";
const UNWRITABLE: &str = "Das Bild ließ sich nicht im Ordner „Wallpaper“ ablegen. Vielleicht ist kein Platz mehr.";

pub fn is_parcel(path: &str) -> bool {
    path.len() > ENDING.len() && path.get(path.len() - ENDING.len()..).is_some_and(|end| end.eq_ignore_ascii_case(ENDING))
}

// ---- Out --------------------------------------------------------------------------------------------------------------------------

fn packed(key: &str) -> Result<Picture, &'static str> {
    let name = wallpaper::name(key).chars().take(60).collect();
    let shipped = key.get(..SHIPPED.len()).filter(|start| start.eq_ignore_ascii_case(SHIPPED)).map(|start| &key[start.len()..]);
    let source = if RINGS.iter().any(|ring| ring.key == key) {
        Source::Shipped(key.into())
    } else if let Some(below) = shipped {
        Source::Shipped(below.into())
    } else {
        let file = wallpaper::read_file(key).ok_or("Das Bild lässt sich gerade nicht lesen.")?;
        Source::File(without_traces(&file).ok_or(wallpaper::UNREADABLE)?)
    };
    Ok(Picture { name, source })
}
/// What is on screen `tab`, in front of the picture `key`. `evening` counts only on the desktop.
pub fn pack(choice: &lock::Choice, tab: usize, key: &str, evening: Option<&str>) -> Result<Parcel, &'static str> {
    let look = &choice.look;
    let mut all = Parcel { shows: look.shows[tab], pace: look.pace[tab], hidden: choice.hidden[tab], cells: choice.cells[tab * CELLS..][..CELLS].to_vec(), ..Parcel::default() };
    all.trails = choice.trails.iter().filter(|one| usize::from(one.on) == tab).cloned().map(|one| trail::Trail { on: 0, ..one }).collect();
    let day = packed(key)?;
    match Series::of(key).filter(|_| matches!(day.source, Source::File(_))) {
        Some(series) => for scene in 0..nt::sun::SCENES {
            all.pictures[SERIES + scene] = Some(Picture { name: day.name.clone(), ..packed(&series.at(scene))? });
        },
        None => all.pictures[DAY] = Some(day),
    }
    if let Some(key) = evening.filter(|_| tab == ON_DESKTOP) {
        all.pictures[NIGHT] = Some(packed(key)?);
    }
    if tab == ON_LOCK {
        all.clock = Some(Clock { flags: look.flags & CLOCK_FLAGS, size: look.size, bold: look.bold, place: look.place, spots: [look.spots[SPOT_DATE], look.spots[SPOT_RING]] });
    }
    Ok(all)
}
/// Is there a picture inside that does not come with NyuOS?
pub fn has_own(all: &Parcel) -> bool {
    all.pictures.iter().flatten().any(|one| matches!(one.source, Source::File(_)))
}
pub fn save(path: &str, all: &Parcel) -> Result<(), &'static str> {
    let file = all.pack();
    if file.len() as u64 > wallpaper::MOST_BYTES {
        return Err("Die Bilder sind zusammen größer als 256 MB. So groß darf die Datei nicht werden.");
    }
    if write(path, &file, true) { Ok(()) } else { Err("Dort ließ sich die Datei nicht speichern.") }
}
pub fn write(path: &str, bytes: &[u8], over: bool) -> bool {
    unsafe {
        // CREATE_ALWAYS, CREATE_NEW
        let file = CreateFileW(wide(path).as_ptr(), 0x4000_0000, 0, 0, if over { 2 } else { 1 }, 0x80, 0);
        if file == NO_HANDLE {
            return false;
        }
        let mut count = 0;
        let good = WriteFile(file, bytes.as_ptr(), bytes.len() as u32, &mut count, 0) != 0 && count as usize == bytes.len();
        CloseHandle(file);
        // Half a file helps nobody.
        if !good {
            DeleteFileW(wide(path).as_ptr());
        }
        good
    }
}

// ---- In ---------------------------------------------------------------------------------------------------------------------------

/// Files an import has written. They go again when the wallpaper is not taken after all.
#[derive(Default)]
pub struct Made {
    files: Vec<String>,
    folder: Option<String>,
}
impl Made {
    pub fn is_used(&self, key: &str) -> bool {
        self.files.iter().any(|file| file.eq_ignore_ascii_case(key))
    }
    pub fn remove(&self) {
        unsafe {
            self.files.iter().for_each(|file| _ = DeleteFileW(wide(file).as_ptr()));
            self.folder.iter().for_each(|folder| _ = RemoveDirectoryW(wide(folder).as_ptr()));
        }
    }
    fn write(&mut self, path: String, file: &[u8]) -> Result<String, &'static str> {
        if !write(&path, file, false) {
            return Err(UNWRITABLE);
        }
        self.files.push(path.clone());
        if wallpaper::picture(&path, 64, 36).is_some() { Ok(path) } else { Err(wallpaper::UNREADABLE) }
    }
}
/// What an import brings, with its pictures already in place
pub struct Arrived {
    pub all: Parcel,
    pub key: String,
    pub evening: Option<String>,
    pub made: Made,
}
pub fn load(path: &str) -> Result<Arrived, &'static str> {
    let all = wallpaper::read_file(path).and_then(|file| Parcel::unpack(&file)).ok_or(DAMAGED)?;
    let mut made = Made::default();
    match place(&all, &mut made) {
        Ok((key, evening)) => Ok(Arrived { all, key, evening, made }),
        Err(message) => {
            made.remove();
            Err(message)
        }
    }
}
fn place(all: &Parcel, made: &mut Made) -> Result<(String, Option<String>), &'static str> {
    let key = if let Some(day) = &all.pictures[DAY] { one(day, made)? } else { series(&all.pictures[SERIES..], made)? };
    Ok((key, all.pictures[NIGHT].as_ref().map(|night| one(night, made)).transpose()?))
}
/// Names come from somewhere else and must neither leave the folder nor be one Windows cannot open.
fn safe_name(name: &str) -> String {
    let name: String = name.chars().filter(|&c| c >= ' ' && !"\\/:*?\"<>|".contains(c)).take(60).collect();
    let name = name.trim_matches([' ', '.']);
    if ordner::names::check(name).is_ok() { name.into() } else { "Hintergrund".into() }
}
fn is_there(path: &str) -> bool {
    unsafe { GetFileAttributesW(wide(path).as_ptr()) != u32::MAX }
}
fn ending(file: &[u8]) -> &'static str {
    if jpeg::is_jpeg(file) { "jpg" } else { "png" }
}
fn one(picture: &Picture, made: &mut Made) -> Result<String, &'static str> {
    let file = match &picture.source {
        Source::Shipped(key) => return shipped(key).ok_or(UNKNOWN),
        Source::File(file) => file,
    };
    let folder = wallpaper::make_own_folder().ok_or(UNWRITABLE)?;
    let (name, ending) = (safe_name(&picture.name), ending(file));
    for number in 1..1000 {
        let path = if number == 1 { format!(r"{folder}\{name}.{ending}") } else { format!(r"{folder}\{name} ({number}).{ending}") };
        if !is_there(&path) {
            return made.write(path, file);
        }
        // Imported before? Then there is no need for a second one.
        if wallpaper::read_file(&path).is_some_and(|old| old == *file) {
            return if wallpaper::picture(&path, 64, 36).is_some() { Ok(path) } else { Err(wallpaper::UNREADABLE) };
        }
    }
    Err(UNWRITABLE)
}
fn shipped(key: &str) -> Option<String> {
    if RINGS.iter().any(|ring| ring.key == key) {
        return Some(key.into());
    }
    let plain = key.split('\\').all(|part| !part.trim_matches([' ', '.']).is_empty()) && !key.chars().any(|c| c < ' ' || "/:*?\"<>|".contains(c));
    let path = format!("{SHIPPED}{key}");
    (plain && wallpaper::is_picture(&path) && is_there(&path)).then_some(path)
}
/// Five pictures go into a folder of their own.
fn series(pictures: &[Option<Picture>], made: &mut Made) -> Result<String, &'static str> {
    let files: Vec<&[u8]> = pictures.iter().flatten().filter_map(|one| if let Source::File(file) = &one.source { Some(file.as_slice()) } else { None }).collect();
    let (name, kind) = (pictures.iter().flatten().next().map_or("", |one| &one.name), files.first().map_or("", |file| ending(file)));
    if files.len() != nt::sun::SCENES || files.iter().any(|file| ending(file) != kind) {
        return Err(DAMAGED);
    }
    let (home, name) = (wallpaper::make_own_folder().ok_or(UNWRITABLE)?, safe_name(name));
    for number in 1..1000 {
        let folder = if number == 1 { format!(r"{home}\{name}") } else { format!(r"{home}\{name} ({number})") };
        let all = Series::paths(&folder, kind);
        if !is_there(&folder) {
            if unsafe { CreateDirectoryW(wide(&folder).as_ptr(), 0) } == 0 {
                return Err(UNWRITABLE);
            }
            made.folder = Some(folder);
            for (path, file) in all.iter().zip(&files) {
                made.write(path.clone(), file)?;
            }
            return Ok(all[nt::sun::NOON as usize].clone());
        }
        if all.iter().zip(&files).all(|(path, file)| wallpaper::read_file(path).is_some_and(|old| old == *file)) {
            return Ok(all[nt::sun::NOON as usize].clone());
        }
    }
    Err(UNWRITABLE)
}
