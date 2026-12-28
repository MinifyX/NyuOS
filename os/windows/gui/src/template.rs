// SPDX-License-Identifier: GPL-2.0-or-later
//! Baut Dialogvorlagen im Speicher (DLGTEMPLATE)
use alloc::vec::Vec;

pub const VISIBLE: u32 = 0x5000_0000; // WS_CHILD | WS_VISIBLE
pub const TAB: u32 = VISIBLE | 0x1_0000;
pub const BUTTON: u16 = 0x80;
pub const EDIT: u16 = 0x81;
pub const STATIC: u16 = 0x82;
pub const LIST: u16 = 0x83;
pub const COMBO: u16 = 0x85;

pub struct Template {
    /// Der Anfang muss an einer durch 4 teilbaren Adresse liegen.
    words: Vec<u32>,
    half: bool,
    count: u16,
}
impl Template {
    /// Dialog mit Titel, in der Mitte über dem Besitzer. Maße in Dialogeinheiten.
    pub fn new(title: &str, width: i16, height: i16) -> Self {
        let mut new = Template { words: Vec::new(), half: false, count: 0 };
        new.long(0x80c8_0800); // WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_CENTER
        new.long(0);
        for word in [0, 0, 0, width as u16, height as u16, 0, 0] {
            new.word(word);
        }
        new.text(title);
        new
    }
    /// Ohne Schließen-Knopf muss man eine Antwort wählen.
    pub fn closable(mut self, on: bool) -> Self {
        self.words[0] = self.words[0] & !0x8_0000 | u32::from(on) << 19;
        self
    }
    /// Mit einem Rand zum Ziehen. Was darin liegt, schiebt dann `WM_SIZE`. Der Dialog zeichnet nicht über seine Steuerelemente.
    pub fn sizable(mut self) -> Self {
        self.words[0] |= 0x0205_0000; // WS_CLIPCHILDREN, WS_THICKFRAME, WS_MAXIMIZEBOX
        self
    }
    fn word(&mut self, word: u16) {
        if self.half {
            *self.words.last_mut().unwrap() |= u32::from(word) << 16;
        } else {
            self.words.push(word.into());
        }
        self.half = !self.half;
    }
    fn long(&mut self, long: u32) {
        self.word(long as u16);
        self.word((long >> 16) as u16);
    }
    fn text(&mut self, text: &str) {
        text.encode_utf16().chain([0]).for_each(|unit| self.word(unit));
    }
    pub fn add(mut self, class: u16, number: u16, style: u32, [x, y, width, height]: [i16; 4], text: &str) -> Self {
        self.half = false; // jeder Eintrag beginnt an einer durch 4 teilbaren Stelle
        self.long(style);
        self.long(0);
        for word in [x as u16, y as u16, width as u16, height as u16, number, 0xffff, class] {
            self.word(word);
        }
        self.text(text);
        self.word(0);
        self.count += 1;
        // Die Anzahl steht hinter Stil und erweitertem Stil.
        self.words[2] = self.words[2] & 0xffff_0000 | u32::from(self.count);
        self
    }
    /// Die fertige Vorlage, mit Platz dahinter: user32 und comctl32 lesen ein festes Stück.
    pub fn finish(mut self) -> Vec<u32> {
        self.words.resize(0x4000, 0);
        self.words
    }
    /// Zeigt den Dialog und wartet, bis er zu ist.
    ///
    /// # Safety
    /// `proc` muss mit `parameter` umgehen können.
    pub unsafe fn show(self, owner: u64, proc: crate::Proc, parameter: i64) -> i64 {
        crate::DialogBoxIndirectParamW(0, self.finish().as_ptr().cast(), owner, proc, parameter)
    }
}
