// SPDX-License-Identifier: GPL-2.0-or-later
//! Was Kalender, Datumsfeld, IP-Adresse und Tastenkürzel gemeinsam haben: Rahmen, Winkel und Tage
use grafik::{theme, Rect};
use gui::*;
use gui::own_color as color;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    pub fn GetLocalTime(time: *mut Time);
    pub fn GetLocaleInfoW(locale: u32, kind: u32, buffer: *mut u16, size: i32) -> i32;
    pub fn GetDateFormatW(locale: u32, flags: u32, time: *const Time, format: *const u16, buffer: *mut u16, size: i32) -> i32;
    pub fn GlobalAlloc(flags: u32, size: usize) -> u64;
    pub fn GlobalLock(block: u64) -> *mut u8;
    pub fn GlobalUnlock(block: u64) -> i32;
    pub fn GlobalSize(block: u64) -> usize;
}

/// SYSTEMTIME: Jahr, Monat, Wochentag (0 ist Sonntag), Tag, Stunde, Minute, Sekunde, Tausendstel
pub type Time = [u16; 8];
/// Erster und letzter Tag, mit dem Windows hier umgeht
pub const FIRST: i32 = day(1601, 1, 1);
pub const LAST: i32 = day(9999, 12, 31);

/// Laufende Nummer eines Tages. Durch 7 geteilt bleibt der Wochentag, 0 ist Montag.
pub const fn day(year: i32, month: i32, date: i32) -> i32 {
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + date + 1
}
/// Jahr, Monat und Tag dazu
pub fn parts(number: i32) -> (i32, i32, i32) {
    // Höchstens ein Jahr daneben, das zeigt sich am 1. Januar.
    let mut year = number / 366;
    while day(year + 1, 1, 1) <= number {
        year += 1;
    }
    let mut month = 12;
    while day(year, month, 1) > number {
        month -= 1;
    }
    (year, month, number - day(year, month, 1) + 1)
}
pub fn month_length(year: i32, month: i32) -> i32 {
    (if month == 12 { day(year + 1, 1, 1) } else { day(year, month + 1, 1) }) - day(year, month, 1)
}
/// Derselbe Tag einige Monate weiter, notfalls der letzte des Monats
pub fn months_later(number: i32, months: i32) -> i32 {
    let (year, month, date) = parts(number);
    let all = (year * 12 + month - 1).saturating_add(months).clamp(1601 * 12, 9999 * 12 + 11);
    let (year, month) = (all / 12, all % 12 + 1);
    day(year, month, date.min(month_length(year, month)))
}
/// Nummer der Woche mit diesem Tag in der Mitte. Sie gehört zu dem Jahr, in dem er liegt, ab Montag also nach ISO 8601. Windows zählt
/// auch mit anderem Wochenbeginn so, die Region verlangt nur vier Tage im neuen Jahr (LOCALE_IFIRSTWEEKOFYEAR).
pub fn week(number: i32) -> i32 {
    (number - day(parts(number).0, 1, 1)) / 7 + 1
}
/// `None`, wenn es den Tag nicht gibt
pub fn from_time(time: &Time) -> Option<i32> {
    let (year, month, date) = (i32::from(time[0]), i32::from(time[1]), i32::from(time[3]));
    let valid = (1601..=9999).contains(&year) && (1..=12).contains(&month) && (1..=month_length(year, month)).contains(&date);
    valid.then(|| day(year, month, date))
}
/// Der Tag in `time`, die Uhrzeit bleibt
pub fn put_day(time: &mut Time, number: i32) {
    let (year, month, date) = parts(number);
    (time[0], time[1], time[2], time[3]) = (year as u16, month as u16, ((number + 1) % 7) as u16, date as u16);
}
pub fn as_time(number: i32) -> Time {
    let mut time = [0; 8];
    put_day(&mut time, number);
    time
}
pub unsafe fn now() -> Time {
    let mut time = [0; 8];
    GetLocalTime(&mut time);
    time
}
pub unsafe fn today() -> i32 {
    from_time(&now()).unwrap_or(FIRST)
}

/// Fläche mit Rahmen, dahinter die Farbe des Dialogs. Mit Fokus ist der Rahmen stark.
pub unsafe fn frame(dc: u64, area: &Rect, radius: i32, back: u32, focus: bool) {
    fill(dc, area, color(theme::CANVAS));
    if focus {
        round(dc, area, radius, color(crate::accent()), color(crate::accent()));
        round(dc, &area.grown(-2), radius - 2, back, back);
    } else {
        round(dc, area, radius, back, color(theme::CONTROL));
    }
}
/// Diese Felder zeichnen ihren Rahmen selbst, den gewöhnlichen legen sie ab.
pub unsafe fn drop_border(handle: u64) {
    SetWindowLongPtrW(handle, -16, i64::from(style(handle) & !0x80_0000));
    SetWindowLongPtrW(handle, -20, GetWindowLongPtrW(handle, -20) & !0x200);
}
/// Dieselbe Schrift in Halbfett und etwas größer. Der Aufrufer löscht sie.
pub unsafe fn bold(font: u64, larger: i32) -> u64 {
    let mut about = [0u8; 92];
    GetObjectW(font, 92, about.as_mut_ptr());
    let height = i32::from_le_bytes([about[0], about[1], about[2], about[3]]);
    about[..4].copy_from_slice(&(height + height.signum() * larger).to_le_bytes());
    about[16..20].copy_from_slice(&600i32.to_le_bytes());
    CreateFontIndirectW(about.as_ptr())
}
/// Glatter Winkel um eine Mitte herum, siehe `grafik::chevron`
pub unsafe fn chevron(dc: u64, x: i32, y: i32, points: &[(i32, i32)], ink: u32) {
    let (half, fine) = (grafik::CHEVRON / 2, grafik::CHEVRON_FINE);
    let area = Rect::sized(x - half, y - half, 2 * half, 2 * half);
    NyuDrawPixels(dc, &area, grafik::chevron(points, own(ink)).as_ptr(), fine, fine);
}
