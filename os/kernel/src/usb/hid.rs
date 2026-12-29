// SPDX-License-Identifier: GPL-2.0-or-later
//! Tastaturen und Mäuse nach „Device Class Definition for HID“, Fassung 1.11.
//!
//! Tastaturen laufen in der einfachen Betriebsart, die jede beherrscht. Mäuse beschreiben selbst,
//! wo in ihren Meldungen was steht.
use crate::mouse::{Event, Motion};
use alloc::vec::Vec;

/// Nummern der PS/2-Tastatur zu denen von USB ab 4. 0x100 = mit vorangestelltem 0xe0, 0 = keine
const SCANS: [u16; 98] = [
    0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, // A bis M
    0x31, 0x18, 0x19, 0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c, // N bis Z
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, // 1 bis 0
    0x1c, 0x01, 0x0e, 0x0f, 0x39, 0x0c, 0x0d, 0x1a, 0x1b, 0x2b, 0x2b, 0x27, 0x28, 0x29, 0x33, 0x34, 0x35, 0x3a,
    0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57, 0x58, // F1 bis F12
    0x137, 0x46, 0, 0x152, 0x147, 0x149, 0x153, 0x14f, 0x151, 0x14d, 0x14b, 0x150, 0x148, // Druck bis Pfeil hoch
    0x45, 0x135, 0x37, 0x4a, 0x4e, 0x11c, 0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d, 0x47, 0x48, 0x49, 0x52, 0x53, // Ziffernblock
    0x56, 0x15d,
];
/// Stumm, leiser und lauter in derselben Zählung, auf der Tastaturseite und auf der für Unterhaltungsgeräte. Die meisten Tastaturen melden sie nur dort.
pub const VOLUME: [u16; 3] = [0x120, 0x12e, 0x130];
const VOLUME_KEYS: [u8; 3] = [0x7f, 0x81, 0x80];
const VOLUME_USAGES: [u32; 3] = [0xc_00e2, 0xc_00ea, 0xc_00e9];
const MODIFIERS: [u16; 8] = [0x1d, 0x2a, 0x38, 0x15b, 0x11d, 0x36, 0x138, 0x15c];

/// Vergleicht zwei Meldungen einer Tastatur und meldet jede Änderung an `change`.
pub fn compare(old: &[u8; 8], new: &[u8; 8], mut change: impl FnMut(u16, bool)) {
    for (bit, scan) in MODIFIERS.into_iter().enumerate() {
        let down = new[0] >> bit & 1;
        if down != old[0] >> bit & 1 {
            change(scan, down != 0);
        }
    }
    let volume = |key: u8| VOLUME_KEYS.iter().position(|&own| own == key).map(|at| VOLUME[at]);
    let scan = |key: u8| SCANS.get(usize::from(key).wrapping_sub(4)).copied().filter(|&scan| scan != 0).or(volume(key));
    for (from, to, down) in [(old, new, false), (new, old, true)] {
        for (i, &key) in from.iter().enumerate().skip(2) {
            if !to[2..].contains(&key) && !from[2..i].contains(&key) {
                scan(key).into_iter().for_each(|scan| change(scan, down));
            }
        }
    }
}

/// Stelle eines Werts in einer Meldung, in Bits
#[derive(Clone, Copy, PartialEq, Debug)]
struct Field {
    report: u8,
    at: u32,
    size: u32,
    low: i32,
    high: i32,
    relative: bool,
}
impl Field {
    fn read(&self, report: &[u8]) -> i32 {
        let mut value = 0u32;
        for i in 0..self.size {
            let at = self.at + i;
            let bit = report.get(at as usize / 8).map_or(0, |byte| byte >> (at % 8) & 1);
            value |= u32::from(bit) << i;
        }
        // Mit Vorzeichen, wenn auch der kleinste Wert eines hat
        if self.low < 0 && self.size < 32 && value >> (self.size - 1) & 1 != 0 {
            value |= u32::MAX << self.size;
        }
        value as i32
    }
}

/// Aufbau der Meldungen einer Maus
#[derive(Default, PartialEq, Debug)]
pub struct Layout {
    /// Meldungen beginnen mit ihrer Nummer.
    numbered: bool,
    buttons: [Option<Field>; 3],
    x: Option<Field>,
    y: Option<Field>,
    wheel: Option<Field>,
    /// Die drei aus `VOLUME`, jede mit eigenem Bit
    volume: [Option<Field>; 3],
    /// Oder ein Feld aus mehreren gleichen, in dem die Nummern der gedrückten Tasten stehen: das erste, wie viele, und welche Nummer welche Taste ist
    pressed: Option<(Field, u32, [Option<i32>; 3])>,
}

/// Werte, die bis auf Widerruf gelten
#[derive(Clone, Copy, Default)]
struct Global {
    page: u32,
    low: i32,
    high: i32,
    size: u32,
    count: u32,
    report: u8,
}

impl Layout {
    /// Einfache Betriebsart: Knöpfe, dann zwei Bewegungen
    pub fn simple() -> Self {
        let field = |at, size, low| Some(Field { report: 0, at, size, low, high: 127, relative: true });
        Layout { numbered: false, buttons: [0, 1, 2].map(|bit| field(bit, 1, 0)), x: field(8, 8, -127),
            y: field(16, 8, -127), ..Layout::default() }
    }

    /// Ist es eine Maus? Sonst hat es nur Sondertasten.
    pub fn has_pointer(&self) -> bool {
        self.x.is_some() && self.y.is_some()
    }
    /// Liest die Beschreibung, die das Gerät liefert. `None`, wenn darin weder eine Maus noch Tasten für die Lautstärke vorkommen.
    pub fn parse(mut data: &[u8]) -> Option<Self> {
        let mut layout = Layout::default();
        let (mut global, mut saved) = (Global::default(), Vec::new());
        let (mut usages, mut range): (Vec<u32>, _) = (Vec::new(), (0, 0));
        // Bits pro Meldung, bisher
        let mut lengths = [0u32; 256];
        let (mut depth, mut mouse) = (0u32, None);
        while let Some((&head, rest)) = data.split_first() {
            if head == 0xfe {
                data = rest.get(2 + usize::from(*rest.first()?)..)?; // lange Einträge benutzt niemand
                continue;
            }
            let length = [0, 1, 2, 4][usize::from(head & 3)];
            let bytes = rest.get(..length)?;
            data = &rest[length..];
            let value = bytes.iter().rev().fold(0u32, |sum, &byte| sum << 8 | u32::from(byte));
            let signed = match length {
                1 => i32::from(value as i8),
                2 => i32::from(value as i16),
                _ => value as i32,
            };
            // Ohne eigene Seite gilt die zuletzt genannte.
            let usage = if length == 4 { value } else { global.page << 16 | value };
            match head & 0xfc {
                0x04 => global.page = value & 0xffff,
                0x14 => global.low = signed,
                0x24 => global.high = signed,
                0x74 => global.size = value,
                0x94 => global.count = value,
                0x84 => (global.report, layout.numbered) = (value as u8, true),
                0xa4 if saved.len() < 16 => saved.push(global),
                0xb4 => global = saved.pop()?,
                0x08 if usages.len() < 256 => usages.push(usage),
                0x18 => range.0 = usage,
                0x28 => range.1 = usage,
                0xa0 => {
                    depth += 1;
                    // Maus oder Zeiger als eigene Anwendung
                    if value == 1 && mouse.is_none() && matches!(usages.first(), Some(0x1_0001 | 0x1_0002)) {
                        mouse = Some(depth);
                    }
                }
                0xc0 => {
                    if mouse == Some(depth) {
                        mouse = None;
                    }
                    depth = depth.checked_sub(1)?;
                }
                0x80 => {
                    if global.size > 32 && value & 1 == 0 || global.size > 1 << 12 || global.count > 1 << 12 {
                        return None;
                    }
                    let at = &mut lengths[usize::from(global.report)];
                    let start = *at;
                    *at = at.checked_add(global.size * global.count).filter(|&bits| bits <= 1 << 16)?;
                    // Bit 0: ohne Bedeutung, Bit 1: jeder Wert hat seine eigene
                    let field = Field { report: global.report, at: start, size: global.size, low: global.low, high: global.high, relative: value & 4 != 0 };
                    if value & 3 == 0 && (1..=32).contains(&global.size) && layout.pressed.is_none() {
                        let known = VOLUME_USAGES.map(|wanted| {
                            let at = match usages.iter().position(|&usage| usage == wanted) {
                                Some(at) => at as u32,
                                None if (range.0..=range.1).contains(&wanted) => wanted - range.0,
                                None => return None,
                            };
                            global.low.checked_add(at as i32)
                        });
                        if known.iter().any(Option::is_some) {
                            layout.pressed = Some((field, global.count.min(16), known));
                        }
                    }
                    let fields = if value & 3 == 2 && global.size > 0 { global.count } else { 0 };
                    for i in 0..fields {
                        let usage = match usages.get(i as usize).or(usages.last()) {
                            Some(&usage) => usage,
                            None => match range.0.checked_add(i) {
                                Some(usage) if usage <= range.1 => usage,
                                _ => break,
                            },
                        };
                        let volume = VOLUME_USAGES.iter().position(|&wanted| wanted == usage);
                        if mouse.is_none() && volume.is_none() {
                            continue;
                        }
                        let place = match usage {
                            _ if volume.is_some() => &mut layout.volume[volume.unwrap_or(0)],
                            0x9_0001..=0x9_0003 => &mut layout.buttons[usage as usize - 0x9_0001],
                            0x1_0030 => &mut layout.x,
                            0x1_0031 => &mut layout.y,
                            0x1_0038 => &mut layout.wheel,
                            _ => continue,
                        };
                        place.get_or_insert(Field { at: start + i * global.size, ..field });
                    }
                }
                _ => {}
            }
            // Nach jedem Haupteintrag gelten die Bedeutungen nicht mehr.
            if head & 0x0c == 0 {
                usages.clear();
                range = (0, 0);
            }
        }
        (layout.has_pointer() || layout.volume.iter().any(Option::is_some) || layout.pressed.is_some()).then_some(layout)
    }
    /// Welche Tasten aus `VOLUME` gerade gedrückt sind, je ein Bit. `None`, wenn es in dieser Meldung nicht darum geht.
    pub fn read_volume(&self, mut report: &[u8]) -> Option<u8> {
        let mut number = 0;
        if self.numbered {
            (number, report) = report.split_first().map(|(&number, rest)| (number, rest))?;
        }
        let single = self.volume.iter().flatten().any(|field| field.report == number);
        let mut down = (0..3).filter(|&at| self.volume[at].is_some_and(|field| field.report == number && field.read(report) != 0)).fold(0, |all, at| all | 1 << at);
        let list = self.pressed.filter(|list| list.0.report == number);
        if let Some((field, count, known)) = list {
            for i in 0..count {
                let value = Field { at: field.at + i * field.size, ..field }.read(report);
                down |= (0..3).filter(|&at| known[at] == Some(value)).fold(0, |all, at| all | 1 << at);
            }
        }
        (single || list.is_some()).then_some(down)
    }

    /// Übersetzt eine Meldung. `buttons` sind die bisher gedrückten Knöpfe.
    pub fn read(&self, mut report: &[u8], buttons: &mut u8) -> Option<Event> {
        let mut number = 0;
        if self.numbered {
            (number, report) = report.split_first().map(|(&number, rest)| (number, rest))?;
        }
        let value = |field: &Option<Field>| field.filter(|f| f.report == number).map(|f| (f, f.read(report)));
        let mut known = false;
        for (i, button) in self.buttons.iter().enumerate() {
            if let Some((_, down)) = value(button) {
                known = true;
                *buttons = *buttons & !(1 << i) | u8::from(down != 0) << i;
            }
        }
        let wheel = value(&self.wheel).map(|(_, wheel)| wheel.clamp(-100, 100));
        let motion = match (value(&self.x), value(&self.y)) {
            (Some((fx, x)), Some((fy, y))) if !fx.relative && !fy.relative => {
                let scale = |field: Field, value: i32| {
                    let (low, high) = (i64::from(field.low), i64::from(field.high));
                    ((i64::from(value).clamp(low, high.max(low)) - low) * 65535 / (high - low).max(1)) as i32
                };
                Motion::To(scale(fx, x), scale(fy, y))
            }
            (x, y) => {
                let step = |value: Option<(Field, i32)>| value.map_or(0, |(_, value)| value.clamp(-10_000, 10_000));
                known |= x.is_some() || y.is_some();
                Motion::By(step(x), step(y))
            }
        };
        (known || wheel.is_some() || matches!(motion, Motion::To(..)))
            .then_some(Event { motion, buttons: *buttons, wheel: wheel.unwrap_or(0) })
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    let changes = |old: [u8; 8], new: [u8; 8]| {
        let mut found = Vec::new();
        compare(&old, &new, |scan, down| found.push((scan, down)));
        found
    };
    let none = [0; 8];
    assert!(changes(none, [2, 0, 4, 0, 0, 0, 0, 0]) == [(0x2a, true), (0x1e, true)]);
    assert!(changes([0, 0, 4, 5, 0, 0, 0, 0], [0, 0, 5, 0, 0, 0, 0, 0]) == [(0x1e, false)]);
    assert!(changes(none, [0, 0, 0x52, 0x52, 0xff, 3, 0x48, 0x65]) == [(0x148, true), (0x15d, true)]);
    // Jede Taste der Tabelle landet dort, wo sie auch bei PS/2 liegt.
    for (usage, scan) in [(0x1c, 0x15), (0x1d, 0x2c), (0x28, 0x1c), (0x39, 0x3a), (0x45, 0x58), (0x4c, 0x153),
        (0x58, 0x11c), (0x62, 0x52), (0x64, 0x56)] {
        assert!(changes(none, [0, 0, usage, 0, 0, 0, 0, 0]) == [(scan, true)], "Taste {usage:x}");
    }

    // Maus mit 5 Knöpfen, 12-Bit-Bewegung und Rad, dazu eine Meldung für Sondertasten
    const MOUSE: [u8; 75] = [0x05, 1, 0x09, 2, 0xa1, 1, 0x85, 2, 0x09, 1, 0xa1, 0,
        0x05, 9, 0x19, 1, 0x29, 5, 0x15, 0, 0x25, 1, 0x95, 5, 0x75, 1, 0x81, 2, 0x95, 1, 0x75, 3, 0x81, 1,
        0x05, 1, 0x16, 1, 0xf8, 0x26, 0xff, 7, 0x75, 12, 0x95, 2, 0x09, 0x30, 0x09, 0x31, 0x81, 6,
        0x15, 0x81, 0x25, 0x7f, 0x75, 8, 0x95, 1, 0x09, 0x38, 0x81, 6, 0xc0, 0xc0,
        0x05, 12, 0x09, 1, 0xa1, 1, 0x85, 3, 0xc0];
    let layout = Layout::parse(&MOUSE).unwrap();
    let mut buttons = 0;
    let event = layout.read(&[2, 0b101, 0xfe, 0x3f, 0x00, 0xff], &mut buttons);
    assert!(event == Some(Event { motion: Motion::By(-2, 3), buttons: 5, wheel: -1 }), "{event:?}");
    assert!(layout.read(&[3, 1, 1, 1, 1, 1], &mut buttons).is_none() && buttons == 5);
    assert!(layout.read(&[], &mut buttons).is_none());
    let event = Layout::simple().read(&[1, 0xff, 2], &mut buttons);
    assert!(event == Some(Event { motion: Motion::By(-1, 2), buttons: 1, wheel: 0 }));
    assert!(layout.has_pointer() && layout.read_volume(&[2, 0xff, 0xff, 0xff]).is_none() && layout.read_volume(&[]).is_none());
    // Sondertasten, einmal als Liste gedrückter Nummern, einmal mit einem Bit je Taste
    const LIST: [u8; 25] = [0x05, 12, 0x09, 1, 0xa1, 1, 0x85, 3, 0x19, 0, 0x2a, 0x3c, 2, 0x15, 0, 0x26, 0x3c, 2, 0x95, 2, 0x75, 16, 0x81, 0, 0xc0];
    const BITS: [u8; 27] = [0x05, 12, 0x09, 1, 0xa1, 1, 0x15, 0, 0x25, 1, 0x75, 1, 0x95, 4, 0x09, 0xb5, 0x09, 0xe9, 0x09, 0xea, 0x09, 0xe2, 0x81, 2, 0x95, 4, 0xc0];
    let (list, bits) = (Layout::parse(&LIST).unwrap(), Layout::parse(&BITS).unwrap());
    assert!(!list.has_pointer() && !bits.has_pointer() && list.read(&[3, 0xe9, 0, 0, 0], &mut buttons).is_none() && bits.read(&[0xf], &mut buttons).is_none());
    for (report, down) in [([3, 0xe9, 0, 0, 0], Some(4)), ([3, 0xe2, 0, 0xea, 0], Some(3)), ([3, 0, 0, 0, 0], Some(0)), ([3, 0xe9, 1, 0, 0], Some(0)), ([4, 0xe9, 0, 0, 0], None)] {
        assert!(list.read_volume(&report) == down, "{report:x?}: {:?}", list.read_volume(&report));
    }
    assert!([1, 2, 4, 8, 0xf0].map(|byte| bits.read_volume(&[byte])) == [Some(0), Some(4), Some(2), Some(1), Some(0)]);
    // Beschädigte Beschreibungen dürfen nichts anrichten.
    for length in 0..MOUSE.len() {
        let _ = Layout::parse(&MOUSE[..length]);
    }
    // Der Bereich endet bei der größten Zahl, dahinter geht es nicht weiter.
    let _ = Layout::parse(&[0x05, 1, 0x09, 2, 0xa1, 1, 0x1b, 0xff, 0xff, 0xff, 0xff, 0x2b, 0xff, 0xff, 0xff, 0xff,
        0x75, 1, 0x95, 2, 0x81, 2]);
    let mut bytes = [0; 64];
    for _ in 0..2000 {
        bytes.iter_mut().for_each(|b| *b = crate::random::below(256) as u8);
        if let Some(layout) = Layout::parse(&bytes) {
            let _ = (layout.read(&bytes, &mut buttons), layout.read_volume(&bytes));
        }
        let mut changed = MOUSE;
        changed[crate::random::below(75) as usize] = bytes[0];
        if let Some(layout) = Layout::parse(&changed) {
            let _ = layout.read(&bytes[..8], &mut buttons);
        }
    }
}
