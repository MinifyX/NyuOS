// SPDX-License-Identifier: GPL-2.0-or-later
//! Welche Tastenkürzel des Systems gerade gelten, samt dem, was der Benutzer umgelegt hat
use crate::ntdll::NtQuerySystemInformation;
use alloc::{string::{String, ToString}, vec, vec::Vec};
use nt::{keyboard::{Layout, LAYOUTS}, layout::{LayoutRow, LAYOUT_BOARD, LAYOUT_LAST}, shortcut::{about, Act, Keys, Template, What, CONTROL, INSIDE, START}, system::{SYSTEM_LAYOUTS, SYSTEM_SHORTCUTS}, Status};

fn ask(class: u32) -> Vec<u8> {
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
/// Kennung und Layout der Tastatur, auf der zuletzt getippt wurde
fn board() -> Option<(u32, u32)> {
    let words: Vec<u32> = ask(SYSTEM_LAYOUTS).chunks_exact(4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]])).collect();
    let boards: Vec<&[u32]> = words.chunks_exact(size_of::<LayoutRow>() / 4).filter(|row| row[0] == LAYOUT_BOARD).collect();
    boards.iter().find(|row| row[4] & LAYOUT_LAST != 0).or(boards.first()).map(|row| (row[1], row[3]))
}
pub fn layout() -> &'static Layout {
    board().and_then(|board| Layout::find(board.1)).unwrap_or(&LAYOUTS[0])
}
/// Hat sie eine eigene Taste für ⌘?
pub fn is_apple() -> bool {
    board().is_some_and(|board| board.0 & 0xffff == 0x05ac)
}

/// Die Vorlage, und was anders ist als dort
#[derive(Default, PartialEq)]
pub struct Shortcuts(pub Template, Vec<(Keys, String)>);
impl Shortcuts {
    pub fn read() -> Self {
        let text = ask(SYSTEM_SHORTCUTS);
        let line = |line: &str| {
            let (keys, what) = line.split_once(' ')?;
            What::read(what)?;
            Some((Keys::from_number(u32::from_str_radix(keys, 16).ok()?)?, what.into()))
        };
        let text = core::str::from_utf8(&text).unwrap_or_default();
        let template = text.lines().find_map(|line| Template::from_number(line.strip_prefix("vorlage ")?.parse().ok()?));
        Shortcuts(template.unwrap_or_default(), text.lines().filter_map(line).collect())
    }
    pub fn is_changed(&self) -> bool {
        !self.1.is_empty()
    }
    pub fn on(&self, keys: Keys) -> What<'_> {
        match self.1.iter().find(|one| one.0 == keys) {
            Some(one) => What::read(&one.1).unwrap_or(What::Nothing),
            None => self.0.on(keys).map_or(What::Nothing, What::Act),
        }
    }
    /// Umgelegte Tasten
    pub fn own(&self) -> impl Iterator<Item = Keys> + '_ {
        self.1.iter().map(|one| one.0)
    }
    /// Kommen diese Tasten beim Programm an?
    pub fn is_free(&self, keys: Keys) -> bool {
        match self.on(keys) {
            What::Nothing => true,
            What::Act(act) => about(act).group == nt::shortcut::Group::Console,
            What::Program(_) => false,
        }
    }
    /// Umgekehrt zu `shown`: was im Programm mit diesem Bit ankommt, wenn jemand diese Tasten drückt
    pub fn inner(&self, keys: Keys, bit: u8) -> Keys {
        let command = self.0.is_mac() && keys.held & START != 0 && keys.held & CONTROL == 0 && self.is_free(keys);
        Keys { held: if command { keys.held & !START | CONTROL } else { keys.held } | bit, ..keys }
    }
    pub fn name(&self, keys: Keys, layout: &Layout) -> String {
        self.shown(keys).on(layout, self.0).to_string()
    }
    /// So nennt man ein Kürzel aus einem Programm. Bei der Vorlage „macOS“ liegt Strg dort auf ⌘, außer das System braucht diese Tasten selbst.
    pub fn shown(&self, keys: Keys) -> Keys {
        let command = Keys { held: keys.held & !(INSIDE | CONTROL) | START, ..keys };
        if self.0.is_mac() && keys.held & INSIDE != 0 && keys.held & CONTROL != 0 && self.is_free(command) { Keys { held: command.held | keys.held & INSIDE, ..keys } } else { keys }
    }
    /// Alles, was belegt ist, erst das vom Werk
    pub fn all(&self) -> Vec<(Keys, What<'_>)> {
        let own = self.own().filter(|&keys| self.0.on(keys).is_none());
        self.0.all().map(|one| one.0).chain(own).map(|keys| (keys, self.on(keys))).filter(|one| one.1 != What::Nothing).collect()
    }
    pub fn of(&self, act: Act) -> Option<Keys> {
        let all = self.all();
        // Das vom Werk geht vor, sonst hieße es anders als im Menü.
        let own = |keys: Keys| self.0.on(keys) == Some(act);
        let mut fits = all.iter().filter(|one| one.1 == What::Act(act)).map(|one| one.0);
        fits.clone().find(|&keys| own(keys)).or_else(|| fits.next())
    }
}
/// Wie das Kürzel dieser Aktion heißt. `None`, wenn es keines mehr hat
pub fn text(act: Act) -> Option<String> {
    let known = Shortcuts::read();
    known.of(act).map(|keys| known.name(keys, layout()))
}
/// Ein festes Kürzel wie „Strg+C“, so wie es bei der gewählten Vorlage heißt
pub fn fixed(text: &str) -> String {
    if !text.contains('+') || !Shortcuts::read().0.is_mac() {
        return text.into();
    }
    let (held, key) = text.rsplit_once('+').unwrap_or_default();
    let has = |name: &str| held.split('+').any(|one| one == name);
    let mut result: String = [("Alt", '⌥'), ("Umschalt", '⇧'), ("Strg", '⌘')].iter().filter(|one| has(one.0)).map(|one| one.1).collect();
    if key.chars().count() > 1 {
        result.push(' ');
    }
    result + key
}
