// SPDX-License-Identifier: GPL-2.0-or-later
//! Schrift auswählen
use crate::{chars::*, *};
use gui::{template::*, *};

/// LOGFONT
#[repr(C)]
#[derive(Clone, Copy)]
struct Font<T> {
    height: i32,
    width: i32,
    angles: [i32; 2],
    weight: i32,
    italic: u8,
    underline: u8,
    strike: u8,
    set: u8,
    quality: [u8; 3],
    pitch: u8,
    name: [T; 32],
}
/// CHOOSEFONT
#[repr(C)]
pub struct Request<T> {
    size: u32,
    owner: nt::Word,
    dc: nt::Word,
    font: *mut u8,
    points: i32,
    flags: u32,
    color: u32,
    data: nt::SignedWord,
    hook: nt::Word,
    template: *const T,
    instance: nt::Word,
    style: *mut T,
    kind: u16,
    smallest: i32,
    largest: i32,
}
const FIXED_ONLY: u32 = 0x4000;
const LIMITED: u32 = 0x2000;
const EFFECTS: u32 = 0x100;

struct Choice {
    fixed_only: bool,
    effects: bool,
    fixed: bool,
    points: i32,
    limits: (i32, i32),
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    /// Schrift der Probe
    sample: u64,
}
/// Unsere beiden Schriften
const NAMES: [&str; 2] = ["UwU Sans", "UwU Console"];
const FONTS: i32 = 10;
const SIZE: i32 = 11;
const BOLD: i32 = 12;
const ITALIC: i32 = 13;
const UNDERLINE: i32 = 14;
const STRIKE: i32 = 15;
const SAMPLE: i32 = 16;

fn logical(choice: &Choice) -> Font<u16> {
    let mut name = [0; 32];
    name.iter_mut().zip(NAMES[usize::from(choice.fixed)].encode_utf16()).for_each(|(place, unit)| *place = unit);
    Font { height: -((choice.points * 96 + 36) / 72), width: 0, angles: [0; 2], weight: if choice.bold { 700 } else { 400 },
        italic: choice.italic.into(), underline: choice.underline.into(), strike: choice.strike.into(), set: 0,
        quality: [0; 3], pitch: if choice.fixed { 0x31 } else { 0x22 }, name }
}
#[bridge::callback]
unsafe extern "system" fn proc(dialog: u64, message: u32, first: u64, second: i64) -> i64 {
    let Some(choice) = data::<Choice>(dialog, message, second) else { return 0 };
    let number = first as i32 & 0xffff;
    match message {
        INIT => {
            for name in NAMES.iter().skip((*choice).fixed_only.into()) {
                SendDlgItemMessageW(dialog, FONTS, 0x180, 0, wide(name).as_ptr() as i64);
            }
            let at = u64::from((*choice).fixed && !(*choice).fixed_only);
            SendDlgItemMessageW(dialog, FONTS, 0x186, at, 0);
            let checks = [(BOLD, (*choice).bold), (ITALIC, (*choice).italic), (UNDERLINE, (*choice).underline),
                (STRIKE, (*choice).strike)];
            for (number, on) in checks {
                CheckDlgButton(dialog, number, on.into());
            }
            for number in [UNDERLINE, STRIKE] {
                EnableWindow(GetDlgItem(dialog, number), (*choice).effects.into());
            }
            // Löst EN_CHANGE aus, dabei entsteht die erste Probe.
            SetDlgItemInt(dialog, SIZE, (*choice).points as u32, 0);
        }
        COMMAND if number == 2 => drop(EndDialog(dialog, 0)),
        COMMAND => {
            let (smallest, largest) = (*choice).limits;
            let points = GetDlgItemInt(dialog, SIZE, core::ptr::null_mut(), 0) as i32;
            let valid = (smallest..=largest).contains(&points);
            if number == 1 {
                if valid {
                    EndDialog(dialog, 1);
                } else {
                    let text = alloc::format!("Die Größe muss zwischen {smallest} und {largest} liegen.");
                    MessageBoxW(dialog, wide(&text).as_ptr(), wide("Schrift").as_ptr(), 0x30);
                }
                return 1;
            }
            let on = |number| IsDlgButtonChecked(dialog, number) == 1;
            let fixed = (*choice).fixed_only || SendDlgItemMessageW(dialog, FONTS, 0x188, 0, 0) == 1;
            let marks = [BOLD, ITALIC, UNDERLINE, STRIKE].map(on);
            let choice = &mut *choice;
            [choice.bold, choice.italic, choice.underline, choice.strike] = marks;
            choice.fixed = fixed;
            if valid {
                choice.points = points;
            }
            let new = CreateFontIndirectW((&raw const *&logical(choice)).cast());
            let old = core::mem::replace(&mut choice.sample, new);
            SendDlgItemMessageW(dialog, SAMPLE, 0x30, new, 1);
            DeleteObject(old);
        }
        _ => return 0,
    }
    1
}
unsafe fn ask<T: Char>(request: *mut Request<T>) -> i32 {
    const START: u32 = 0x40; // CF_INITTOLOGFONTSTRUCT
    if request.is_null() || (*request).font.is_null() {
        return finish(2);
    }
    let request = &mut *request;
    let font = request.font.cast::<Font<T>>();
    let mut choice = Choice { fixed_only: request.flags & FIXED_ONLY != 0, effects: request.flags & EFFECTS != 0,
        fixed: request.flags & FIXED_ONLY != 0, points: 11, limits: (6, 96), bold: false, italic: false, underline: false,
        strike: false, sample: 0 };
    if request.flags & LIMITED != 0 {
        let smallest = request.smallest.clamp(1, 400);
        choice.limits = (smallest, request.largest.clamp(smallest, 400));
    }
    if request.flags & START != 0 {
        let given = font.read_unaligned();
        // Welche Schrift ein Name bei uns bedeutet, weiß gdi32.
        let made = CreateFontIndirectW((&raw const *&Font { height: given.height, width: given.width, angles: given.angles,
            weight: given.weight, italic: given.italic, underline: given.underline, strike: given.strike, set: given.set,
            quality: given.quality, pitch: given.pitch, name: name(&given.name) }).cast());
        let mut real = logical(&choice);
        GetObjectW(made, size_of::<Font<u16>>() as i32, (&raw mut real).cast());
        DeleteObject(made);
        choice.fixed |= real.pitch & 3 == 1;
        choice.points = (given.height.unsigned_abs().min(1000) as i32 * 72 + 48) / 96;
        (choice.bold, choice.italic) = (given.weight >= 600, given.italic != 0);
        (choice.underline, choice.strike) = (given.underline != 0, given.strike != 0);
    }
    choice.points = choice.points.clamp(choice.limits.0, choice.limits.1);
    let check = TAB | 3;
    let template = Template::new("Schrift", 254, 160)
        .add(STATIC, 0xffff, VISIBLE, [8, 8, 110, 10], "&Schrift:").add(LIST, 10, TAB | 0x80_0101, [8, 20, 118, 56], "")
        .add(STATIC, 0xffff, VISIBLE, [136, 11, 34, 10], "&Größe:").add(EDIT, 11, TAB | 0x80_2080, [172, 8, 40, 15], "")
        .add(BUTTON, 12, check, [136, 28, 54, 12], "&Fett").add(BUTTON, 13, check, [192, 28, 54, 12], "&Kursiv")
        .add(BUTTON, 14, check, [136, 44, 110, 12], "&Unterstrichen")
        .add(BUTTON, 15, check, [136, 60, 110, 12], "&Durchgestrichen")
        .add(STATIC, 16, VISIBLE | 0x80_0201, [8, 84, 238, 48], "AaBbYyZz 0123")
        .add(BUTTON, 1, TAB | 1, [122, 139, 60, 15], "OK").add(BUTTON, 2, TAB, [186, 139, 60, 15], "Abbrechen");
    let answer = template.show(client::sign(request.owner), proc, &raw mut choice as i64);
    DeleteObject(choice.sample);
    if answer != 1 {
        return finish(if answer < 0 { 6 } else { 0 });
    }
    let new = logical(&choice);
    let mut name = [T::default(); 32];
    name.iter_mut().zip(T::make(base::text::slice(new.name.as_ptr()))).for_each(|(place, unit)| *place = unit);
    font.write_unaligned(Font { height: new.height, width: 0, angles: [0; 2], weight: new.weight, italic: new.italic,
        underline: new.underline, strike: new.strike, set: 0, quality: [0; 3], pitch: new.pitch, name });
    request.points = 10 * choice.points;
    request.kind = 0x2000 | if choice.bold { 0x100 } else { 0 } | if choice.italic { 0x200 } else { 0 };
    finish(0);
    1
}
/// Name in UTF-16. Eine 0 am Ende gibt es darin immer.
unsafe fn name<T: Char>(name: &[T; 32]) -> [u16; 32] {
    let mut text = [T::default(); 33];
    text[..32].copy_from_slice(name);
    let mut result = [0; 32];
    result[..31].iter_mut().zip(T::read(text.as_ptr())).for_each(|(place, unit)| *place = unit);
    result
}
#[bridge::export]
pub unsafe extern "system" fn ChooseFontW(request: *mut Request<u16>) -> i32 {
    ask(request)
}
#[bridge::export]
pub unsafe extern "system" fn ChooseFontA(request: *mut Request<u8>) -> i32 {
    ask(request)
}
