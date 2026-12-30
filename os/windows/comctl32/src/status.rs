// SPDX-License-Identifier: GPL-2.0-or-later
//! Statuszeile unten im Fenster (msctls_statusbar32)
use crate::common::*;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
use grafik::{theme, Rect};
use gui::*;
use gui::own_color as color;

struct Status {
    /// Rechte Kanten, -1 = bis zum Rand
    parts: Vec<i32>,
    texts: Vec<(Vec<u16>, u16)>,
    /// Text, solange die Zeile keine Teile zeigt
    plain: Vec<u16>,
    simple: bool,
    font: u64,
    least: i32,
}
static BARS: Store<Status> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Status) -> T) -> Option<T> {
    BARS.with(handle, work)
}
impl Status {
    fn place(&self, at: usize, all: &Rect) -> Rect {
        let right = |at: usize| match self.parts[at] {
            -1 => all.right,
            edge => edge,
        };
        Rect { left: if at == 0 { 0 } else { right(at - 1) }, right: right(at), top: all.top + 1, ..*all }
    }
}
/// Die Schrift aller Statuszeilen. Sie bleibt, solange das Programm läuft.
unsafe fn small_font() -> u64 {
    static FONT: AtomicU64 = AtomicU64::new(0);
    if FONT.load(Relaxed) == 0 {
        let mut about = [0u8; 92];
        GetObjectW(GetStockObject(17), 92, about.as_mut_ptr());
        about[..4].copy_from_slice(&(-theme::SMALL_SIZE).to_le_bytes());
        let font = CreateFontIndirectW(about.as_ptr());
        if FONT.compare_exchange(0, font, Relaxed, Relaxed).is_err() {
            DeleteObject(font);
        }
    }
    FONT.load(Relaxed)
}
unsafe fn fit(handle: u64) {
    let style = style(handle);
    let Some((font, least)) = with(handle, |status| (status.font, status.least)) else { return };
    let height = (measure(font, &[32])[1] + 10).max(least);
    if style & 4 == 0 {
        let all = size(GetParent(handle));
        SetWindowPos(handle, 0, 0, all.bottom - height, all.right, height, 0x14);
    }
    repaint(handle);
}
unsafe fn paint(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let all = size(handle);
    fill(dc, &all, color(theme::CANVAS));
    fill(dc, &Rect { bottom: 1, ..all }, color(theme::HAIRLINE));
    SetBkMode(dc, 1);
    SetTextColor(dc, color(theme::MUTED));
    let look = with(handle, |status| {
        let parts = if status.simple { alloc::vec![(status.plain.clone(), 0, all)] } else {
            (0..status.parts.len()).map(|at| (status.texts[at].0.clone(), status.texts[at].1, status.place(at, &all))).collect()
        };
        (parts, status.font)
    });
    if let Some((parts, font)) = look {
        let old = SelectObject(dc, font);
        for (at, (text, _, place)) in parts.iter().enumerate() {
            if at > 0 {
                fill(dc, &Rect { left: place.left, right: place.left + 1, top: 7, bottom: all.bottom - 6 }, color(theme::BORDER));
            }
            // Ein Tabulator rückt in die Mitte, der zweite nach rechts.
            for (format, part) in text.splitn(3, |&unit| unit == 9).enumerate() {
                let format = [0, 1, 2][format];
                let mut room = Rect { left: place.left + 8, right: place.right - 2, ..*place };
                DrawTextW(dc, part.as_ptr(), part.len() as i32, &mut room, 0x8824 | format);
            }
        }
        SelectObject(dc, old);
    }
    EndPaint(handle, &info);
}
#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let part = first as usize & 0xff;
    match message {
        0x81 => {
            BARS.add(handle, Status { parts: alloc::vec![-1], texts: alloc::vec![Default::default()], plain: Vec::new(), simple: false,
                font: small_font(), least: 0 });
            return DefWindowProcW(handle, message, first, second);
        }
        1 => {
            let title = window_text(handle);
            with(handle, |status| status.texts[0].0 = title);
            fit(handle);
        }
        0x82 => {
            BARS.remove(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        5 => fit(handle),
        0xf => paint(handle),
        0x14 => return 1,
        0xc => {
            let text = read_text(second as u64, true);
            with(handle, |status| status.texts[0].0 = text);
            repaint(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        0x30 => {
            with(handle, |status| status.font = if first == 0 { status.font } else { first });
            fit(handle);
        }
        0x31 => return with(handle, |status| status.font).unwrap_or(0) as i64,
        // SB_SETTEXT: Teil 255 ist der Text ohne Teile.
        0x401 | 0x40b => {
            let kind = (first & 0xff00) as u16;
            // Bei SBT_OWNERDRAW zeigt `second` nicht auf Text.
            let text = if kind & 0x1000 != 0 { Vec::new() } else { read_text(second as u64, message == 0x40b) };
            let done = with(handle, |status| {
                if part == 255 {
                    status.plain = text;
                } else {
                    *status.texts.get_mut(part)? = (text, kind);
                }
                Some(())
            }).flatten().is_some();
            repaint(handle);
            return done.into();
        }
        0x402 | 0x403 | 0x40c | 0x40d => {
            let Some((text, kind)) = with(handle, |status| status.texts.get(part).cloned()).flatten() else { return 0 };
            let wide = message > 0x403;
            let length = text_length(&text, wide);
            if message == 0x402 || message == 0x40d {
                write_text(&text, second as u64, length + 1, wide);
            }
            return length as i64 | i64::from(kind) << 16;
        }
        0x404 => {
            if !(1..=256).contains(&first) {
                return 0;
            }
            let parts = core::slice::from_raw_parts(second as *const i32, first as usize).to_vec();
            with(handle, |status| {
                status.texts.resize(parts.len(), Default::default());
                status.parts = parts;
            });
            repaint(handle);
            return 1;
        }
        0x406 => return with(handle, |status| {
            let wanted = if second == 0 { 0 } else { first as usize };
            status.parts.iter().take(wanted).enumerate().for_each(|(i, &edge)| (second as *mut i32).add(i).write(edge));
            status.parts.len() as i64
        }).unwrap_or(0),
        0x407 => {
            (second as *mut [i32; 3]).write([0, 1, 1]);
            return 1;
        }
        0x408 => {
            with(handle, |status| status.least = (first as i32).clamp(0, 500));
        }
        0x409 => {
            with(handle, |status| status.simple = first != 0);
            repaint(handle);
        }
        0x40a => {
            let all = size(handle);
            let Some(place) = with(handle, |status| (part < status.parts.len()).then(|| status.place(part, &all))).flatten() else { return 0 };
            (second as *mut Rect).write(place);
            return 1;
        }
        0x40e => return with(handle, |status| status.simple.into()).unwrap_or(0),
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn CreateStatusWindowW(style: u32, text: *const u16, parent: u64, number: u32) -> u64 {
    CreateWindowExW(0, wide("msctls_statusbar32").as_ptr(), text, style | 0x4000_0000, 0, 0, 0, 0, parent, number.into(), 0, 0)
}
