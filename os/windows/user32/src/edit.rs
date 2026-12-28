// SPDX-License-Identifier: GPL-2.0-or-later
//! Eingabefelder mit einer oder mehreren Zeilen
use crate::{button::{begin, common}, gdi::*, message::*, window::*, *};
use grafik::theme::*;

const MULTILINE: u32 = 4;
const PASSWORD: u32 = 0x20;
const AUTO_SCROLL: u32 = 0x80;
const READONLY: u32 = 0x800;
const NUMBER: u32 = 0x2000;
const UPPER: u32 = 8;
const LOWER: u32 = 0x10;
const SHOW_SELECTION: u32 = 0x100;
const PADDING: (i32, i32) = (5, 3);

type Lines = Vec<core::ops::Range<usize>>;
struct Edit {
    handle: u64,
    data: Data,
    style: u32,
    text: Vec<u16>,
    size: Rect,
    dc: u64,
}
/// Arbeitet auf einer Kopie, damit die Sperre beim Rechnen frei ist.
impl Edit {
    unsafe fn new(handle: u64) -> Option<Self> {
        let state = state();
        let window = state.windows.get(&handle)?;
        let edit = Edit { handle, data: window.data, style: window.style, text: window.text.clone(),
            size: window.size(), dc: CreateCompatibleDC(0) };
        SelectObject(edit.dc, if edit.data.font != 0 { edit.data.font } else { GetStockObject(17) });
        Some(edit)
    }
    fn multi(&self) -> bool {
        self.style & MULTILINE != 0
    }
    /// Text, wie er zu sehen ist
    fn shown(&self) -> Vec<u16> {
        if self.style & PASSWORD != 0 { alloc::vec![0x2022; self.text.len()] } else { self.text.clone() }
    }
    fn area(&self) -> Rect {
        let vertical = if self.multi() { PADDING.1 } else { 0 };
        Rect::new(PADDING.0, vertical, self.size.right - PADDING.0, self.size.bottom - vertical)
    }
    unsafe fn lines(&self) -> Lines {
        if !self.multi() {
            return alloc::vec![0..self.text.len()];
        }
        let limit = (self.style & AUTO_SCROLL == 0).then(|| self.area().width().max(1));
        draw::lines(self.dc, &self.text, limit)
    }
    fn line_of(&self, lines: &Lines, at: usize) -> usize {
        lines.iter().rposition(|line| line.start <= at).unwrap_or(0)
    }
    /// Linker oberer Punkt des ersten Zeichens, schon gerollt
    unsafe fn corner(&self) -> (i32, i32) {
        let area = self.area();
        let top = if self.multi() { area.top } else { (self.size.height() - line_height(self.dc)) / 2 };
        (area.left - self.data.scroll.0, top - self.data.scroll.1)
    }
    unsafe fn indent(&self, line: &[u16]) -> i32 {
        let free = (self.area().width() - width(self.dc, line)).max(0);
        match self.style & 3 {
            1 => free / 2,
            2 => free,
            _ => 0,
        }
    }
    unsafe fn place(&self, lines: &Lines, at: usize) -> (i32, i32) {
        let (row, text, corner) = (self.line_of(lines, at), self.shown(), self.corner());
        let line = lines[row].clone();
        let x = corner.0 + self.indent(&text[line.clone()]) + width(self.dc, &text[line.start..at.min(line.end)]);
        (x, corner.1 + row as i32 * line_height(self.dc))
    }
    unsafe fn index_at(&self, lines: &Lines, x: i32, y: i32) -> usize {
        let (text, corner) = (self.shown(), self.corner());
        let row = ((y - corner.1).div_euclid(line_height(self.dc))).clamp(0, lines.len() as i32 - 1) as usize;
        let line = lines[row].clone();
        let mut left = corner.0 + self.indent(&text[line.clone()]);
        let mut at = line.start;
        while at < line.end {
            let next = self.step(at, true);
            let wide = width(self.dc, &text[at..next]);
            if x < left + wide / 2 {
                break;
            }
            (left, at) = (left + wide, next);
        }
        // Hinter dem Leerzeichen am Umbruch beginnt schon die nächste Zeile.
        if at == line.end && row + 1 < lines.len() && lines[row + 1].start == at && at > line.start {
            at = self.step(at, false);
        }
        at
    }
    /// Nächste oder vorige Stelle, ohne Paare zu trennen
    fn step(&self, at: usize, forward: bool) -> usize {
        let pair = |i: usize| {
            let get = |i: usize| self.text.get(i).copied().unwrap_or(0);
            get(i) == 13 && get(i + 1) == 10 || get(i) & 0xfc00 == 0xd800 && get(i + 1) & 0xfc00 == 0xdc00
        };
        if forward {
            (at + if pair(at) { 2 } else { 1 }).min(self.text.len())
        } else if at >= 2 && pair(at - 2) {
            at - 2
        } else {
            at.saturating_sub(1)
        }
    }
    /// Anfang des nächsten oder vorigen Worts
    fn word(&self, mut at: usize, forward: bool) -> usize {
        let space = |i: usize| matches!(self.text[i], 9 | 10 | 13 | 32);
        if forward {
            while at < self.text.len() && !space(at) {
                at += 1;
            }
            while at < self.text.len() && space(at) {
                at += 1;
            }
        } else {
            while at > 0 && space(at - 1) {
                at -= 1;
            }
            while at > 0 && !space(at - 1) {
                at -= 1;
            }
        }
        at
    }
    fn selection(&self) -> core::ops::Range<usize> {
        self.data.caret.min(self.data.anchor)..self.data.caret.max(self.data.anchor)
    }
    fn select(&mut self, at: usize, keep: bool) {
        self.data.caret = at;
        if !keep {
            self.data.anchor = at;
        }
    }
    fn replace(&mut self, new: &[u16]) {
        let old = self.selection();
        let mut new: Vec<u16> = new.iter().copied()
            .filter(|&c| c >= 32 || c == 9 || self.multi() && (c == 13 || c == 10)).collect();
        if self.style & (UPPER | LOWER) != 0 {
            let upper = self.style & UPPER != 0;
            new = utf16(from_utf16(&new).map(|c| {
                if upper { c.to_uppercase().next().unwrap_or(c) } else { c.to_lowercase().next().unwrap_or(c) }
            })).collect();
        }
        // Mehr als erlaubt passt nicht hinein.
        let room = self.data.limit.saturating_sub(self.text.len() - old.len());
        if new.len() > room {
            new.truncate(room);
            if new.last().is_some_and(|c| c & 0xfc00 == 0xd800 || *c == 13) {
                new.pop();
            }
        }
        let end = old.start + new.len();
        self.text.splice(old, new);
        self.select(end, false);
    }
    /// Rollt, bis die Schreibstelle zu sehen ist.
    unsafe fn reveal(&mut self) {
        let lines = self.lines();
        let (area, line) = (self.area(), line_height(self.dc));
        let (x, y) = self.place(&lines, self.data.caret);
        let scroll = &mut self.data.scroll;
        if x < area.left {
            scroll.0 = (scroll.0 - (area.left - x) - area.width() / 4).max(0);
        } else if x >= area.right {
            scroll.0 += x - area.right + 1 + area.width() / 4;
        }
        if self.style & MULTILINE != 0 {
            if y < area.top {
                scroll.1 = (scroll.1 - (area.top - y)).max(0);
            } else if y + line > area.bottom && area.height() >= line {
                scroll.1 += y + line - area.bottom;
            }
        }
    }
    /// Übernimmt alles und meldet Änderungen am Text.
    unsafe fn finish(mut self, by_user: bool) {
        self.data.caret = self.data.caret.min(self.text.len());
        self.data.anchor = self.data.anchor.min(self.text.len());
        self.reveal();
        let (changed, parent, number) = {
            let mut state = state();
            let Some(window) = state.windows.get_mut(&self.handle) else { return };
            let changed = window.text != self.text;
            if changed {
                // Zusammenhängendes Tippen ist ein Schritt.
                if !(self.data.typing && window.data.typing) || window.undo.is_none() {
                    let old = window.data;
                    window.undo = Some((core::mem::take(&mut window.text), old.anchor, old.caret));
                }
                window.text = self.text.clone();
                self.data.modified = by_user;
            }
            self.data.typing &= changed;
            window.data = self.data;
            let result = (changed, window.parent, window.number);
            state.invalidate(self.handle, &self.size, true);
            result
        };
        self.set_caret();
        self.show_bars();
        if changed {
            for code in [0x400u64, 0x300] {
                send(parent, WM_COMMAND, number & 0xffff | code << 16, self.handle as i64); // EN_UPDATE, EN_CHANGE
            }
        }
    }
    /// Stellt die Bildlaufleisten auf die sichtbaren Zeilen.
    unsafe fn show_bars(&self) {
        if self.style & (WS_VSCROLL | WS_HSCROLL) == 0 || !self.multi() {
            return;
        }
        let (lines, line) = (self.lines(), line_height(self.dc));
        if self.style & WS_VSCROLL != 0 {
            let page = (self.area().height() / line).max(1);
            frame::set_bar(self.handle, frame::VERTICAL, lines.len() as i32 - 1, page, (self.data.scroll.1 + line - 1) / line, true);
        }
        if self.style & WS_HSCROLL != 0 {
            let wide = lines.iter().map(|part| width(self.dc, &self.text[part.clone()])).max().unwrap_or(0);
            frame::set_bar(self.handle, frame::HORIZONTAL, wide, self.area().width(), self.data.scroll.0, true);
        }
    }
    /// Rollt ohne die Schreibstelle.
    unsafe fn scroll_to(&mut self, x: i32, y: i32) {
        let lines = self.lines();
        let far = (line_height(self.dc) * lines.len() as i32 - self.area().height()).max(0);
        let wide = lines.iter().map(|part| width(self.dc, &self.text[part.clone()])).max().unwrap_or(0);
        self.data.scroll = (x.clamp(0, (wide + 1 - self.area().width()).max(0)), y.clamp(0, far));
        if let Some(window) = state().windows.get_mut(&self.handle) {
            window.data.scroll = self.data.scroll;
        }
        self.set_caret();
        self.show_bars();
        paint::InvalidateRect(self.handle, core::ptr::null(), 1);
    }
    /// Bildlaufleiste: Zeile, Seite, Ziehen, Anfang und Ende
    unsafe fn scroll(&mut self, down: bool, first: u64) {
        let (line, area) = (line_height(self.dc), self.area());
        let (x, y) = self.data.scroll;
        let track = i32::from((first >> 16) as u16);
        let (now, step, page) = if down { (y, line, area.height() / line * line) } else { (x, 8, area.width()) };
        let to = match first & 0xffff {
            0 => now - step,
            1 => now + step,
            2 => now - page,
            3 => now + page,
            4 | 5 => if down { track * line } else { track },
            6 => 0,
            7 => 1 << 24,
            _ => return,
        };
        if down { self.scroll_to(x, to) } else { self.scroll_to(to, y) }
    }
    unsafe fn undo(mut self) -> bool {
        let old = state().windows.get_mut(&self.handle).and_then(|window| window.undo.take());
        let Some((text, anchor, caret)) = old.filter(|_| self.style & READONLY == 0) else { return false };
        self.text = text;
        (self.data.anchor, self.data.caret, self.data.typing) = (anchor, caret, false);
        self.finish(true); // merkt sich den Stand davor, noch einmal stellt ihn also wieder her.
        true
    }
    unsafe fn clear(mut self) {
        if self.style & READONLY == 0 && !self.selection().is_empty() {
            self.replace(&[]);
            self.data.typing = false;
            self.finish(true);
        }
    }
    /// Rechtsklick
    unsafe fn context_menu(self, place: (i32, i32)) {
        let (handle, writable) = (self.handle, self.style & READONLY == 0);
        let (selected, text) = (!self.selection().is_empty(), !self.text.is_empty());
        let secret = self.style & PASSWORD != 0;
        drop(self);
        clipboard::sync();
        let (can_undo, can_paste) = {
            let state = state();
            (state.windows.get(&handle).is_some_and(|window| window.undo.is_some()), !state.clipboard.is_empty())
        };
        let menu = menu::CreatePopupMenu();
        let entries = [("&Rückgängig\tStrg+Z", 0x304u64, writable && can_undo), ("", 0, false),
            ("&Ausschneiden\tStrg+X", 0x300, writable && selected && !secret), ("&Kopieren\tStrg+C", 0x301, selected && !secret),
            ("&Einfügen\tStrg+V", 0x302, writable && can_paste), ("&Löschen\tEntf", 0x303, writable && selected), ("", 0, false),
            ("Alles &markieren\tStrg+A", 0xb1, text)];
        for (label, id, enabled) in entries {
            let flags = if id == 0 { 0x800 } else { u32::from(!enabled) };
            let label = label.split_once('\t').map_or_else(|| label.into(), |(name, keys)| alloc::format!("{name}\t{}", client::shortcuts::fixed(keys)));
            menu::AppendMenuW(menu, flags, id, zero(encode(&label)).as_ptr() as u64);
        }
        input::SetFocus(handle);
        let chosen = menu::TrackPopupMenu(menu, 0x100, place.0, place.1, 0, handle, core::ptr::null()) as u32;
        menu::DestroyMenu(menu);
        if chosen != 0 {
            send(handle, chosen, 0, if chosen == 0xb1 { -1 } else { 0 });
        }
    }
    unsafe fn set_caret(&self) {
        if input::GetFocus() == self.handle {
            let (x, y) = self.place(&self.lines(), self.data.caret);
            input::SetCaretPos(x, y);
        }
    }
    unsafe fn paint(&self) {
        let mut paint = paint::Paint::default();
        let Some((dc, brush)) = begin(self.handle, &mut paint, WM_CTLCOLOREDIT) else { return };
        let (enabled, focus) = (self.style & WS_DISABLED == 0, input::GetFocus() == self.handle);
        // Den Rand zeichnet der Rahmen.
        let plain = !enabled || self.style & READONLY != 0;
        NyuFillRect(dc, &self.size, if plain { draw::GetSysColorBrush(15) } else { brush });
        if !enabled {
            SetTextColor(dc, color(FAINT));
        }
        let area = self.area();
        IntersectClipRect(dc, area.left - 1, 0, area.right + 1, self.size.bottom);
        let (text, corner, height) = (self.shown(), self.corner(), line_height(dc));
        if text.is_empty() && !self.multi() {
            let cue = state().windows.get(&self.handle).map_or((Vec::new(), false), |window| window.cue.clone());
            if !focus || cue.1 {
                SetTextColor(dc, color(FAINT));
                gdi::text(dc, corner.0 + self.indent(&cue.0), corner.1, &cue.0);
            }
        }
        let selection = if focus || self.style & SHOW_SELECTION != 0 { self.selection() } else { 0..0 };
        for (row, line) in self.lines().into_iter().enumerate() {
            let y = corner.1 + row as i32 * height;
            if y + height < 0 || y > self.size.bottom {
                continue;
            }
            let x = corner.0 + self.indent(&text[line.clone()]);
            gdi::text(dc, x, y, &text[line.clone()]);
            let part = selection.start.clamp(line.start, line.end)..selection.end.clamp(line.start, line.end);
            if !part.is_empty() {
                let x = x + width(dc, &text[line.start..part.start]);
                let wide = width(dc, &text[part.clone()]);
                fill(dc, &Rect::sized(x, y, wide, height), system::accent());
                SaveDC(dc);
                SetTextColor(dc, color(ON_ACCENT));
                gdi::text(dc, x, y, &text[part]);
                RestoreDC(dc, -1);
            }
        }
        paint::EndPaint(self.handle, &paint);
    }

    unsafe fn key(mut self, key: u64) {
        let held = |key| input::GetKeyState(key) < 0;
        let (shift, control) = (held(0x10), held(0x11));
        let lines = self.lines();
        let (at, row) = (self.data.caret, self.line_of(&lines, self.data.caret));
        let writable = self.style & READONLY == 0;
        match key {
            0x25 | 0x27 => {
                let forward = key == 0x27;
                let selection = self.selection();
                let to = match (control, selection.is_empty() || shift) {
                    (true, _) => self.word(at, forward),
                    (_, true) => self.step(at, forward),
                    // Ohne Umschalttaste springt es an das Ende der Auswahl.
                    _ => if forward { selection.end } else { selection.start },
                };
                self.select(to, shift);
            }
            0x24 => self.select(if control { 0 } else { lines[row].start }, shift),
            0x23 => self.select(if control { self.text.len() } else { lines[row].end }, shift),
            0x21 | 0x22 | 0x26 | 0x28 if self.multi() => {
                let line = line_height(self.dc);
                let far = if key < 0x23 { (self.area().height() / line - 1).max(1) } else { 1 };
                let (x, y) = self.place(&lines, at);
                let far = if key == 0x21 || key == 0x26 { -far } else { far };
                let to = self.index_at(&lines, x, y + line / 2 + far * line);
                self.select(to, shift);
            }
            0x2e if writable => {
                if self.selection().is_empty() {
                    self.data.anchor = if control { self.word(at, true) } else { self.step(at, true) };
                }
                self.replace(&[]);
            }
            0x2d if shift => return self.paste(),
            0x2d if control => return self.copy(false),
            _ => return,
        }
        self.finish(true);
    }
    unsafe fn char(mut self, c: u16) {
        let typing = core::mem::take(&mut self.data.typing);
        match c {
            1 => {
                (self.data.anchor, self.data.caret) = (0, self.text.len());
                return self.finish(true);
            }
            3 => return self.copy(false),
            22 => return self.paste(),
            24 => return self.copy(true),
            26 => {
                self.undo();
                return;
            }
            _ if self.style & READONLY != 0 => return,
            8 => {
                if self.selection().is_empty() {
                    self.data.anchor = self.step(self.data.caret, false);
                }
                self.replace(&[]);
            }
            127 => {
                // Strg und Rücktaste
                if self.selection().is_empty() {
                    self.data.anchor = self.word(self.data.caret, false);
                }
                self.replace(&[]);
            }
            13 if self.multi() => self.replace(&[13, 10]),
            0..=31 if c != 9 || !self.multi() => return,
            _ if self.style & NUMBER != 0 && !(48..=57).contains(&c) => return,
            _ => {
                let start = !typing || !self.selection().is_empty();
                self.replace(&[c]);
                if start {
                    // Ab hier beginnt ein neuer Schritt.
                    if let Some(window) = state().windows.get_mut(&self.handle) {
                        window.undo = None;
                    }
                }
                self.data.typing = true;
            }
        }
        self.finish(true);
    }
    unsafe fn copy(mut self, cut: bool) {
        // Aus einem Kennwortfeld kommt nichts heraus.
        if self.selection().is_empty() || self.style & PASSWORD != 0 {
            return;
        }
        clipboard::copied(self.text[self.selection()].to_vec());
        if cut && self.style & READONLY == 0 {
            self.replace(&[]);
            self.finish(true);
        }
    }
    unsafe fn paste(mut self) {
        if self.style & READONLY != 0 {
            return;
        }
        clipboard::sync();
        let text = state().clipboard.clone();
        self.data.typing = false;
        self.replace(&text);
        self.finish(true);
    }
}
impl Drop for Edit {
    fn drop(&mut self) {
        unsafe { DeleteDC(self.dc) };
    }
}

#[bridge::callback]
pub unsafe extern "system" fn edit_proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let combo = state().windows.get(&handle).map_or(0, |window| window.data.combo);
    if combo != 0 {
        if let Some(result) = combo::from_edit(combo, message, first) {
            return result;
        }
    }
    let Some(mut edit) = Edit::new(handle) else { return 0 };
    match message {
        WM_PAINT => edit.paint(),
        WM_GETDLGCODE => return if edit.multi() { 0x8d } else { 0x89 },
        WM_KEYDOWN => edit.key(first),
        WM_CHAR => edit.char(first as u16),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            input::SetFocus(handle);
            input::SetCapture(handle);
            let (x, y) = unpack(second);
            let at = edit.index_at(&edit.lines(), x, y);
            if message == WM_LBUTTONDBLCLK {
                // Das Wort unter der Maus
                let is_space = |c: &u16| matches!(c, 9 | 10 | 13 | 32);
                let start = edit.text[..at].iter().rposition(is_space).map_or(0, |i| i + 1);
                let end = edit.text[at..].iter().position(is_space).map_or(edit.text.len(), |i| at + i);
                (edit.data.anchor, edit.data.caret) = (start, end);
            } else {
                edit.select(at, first & 4 != 0);
            }
            edit.finish(true);
        }
        WM_MOUSEMOVE if first & 1 != 0 && input::GetCapture() == handle => {
            let (x, y) = unpack(second);
            let at = edit.index_at(&edit.lines(), x, y);
            if at != edit.data.caret {
                edit.select(at, true);
                edit.finish(true);
            }
        }
        WM_LBUTTONUP => {
            if input::GetCapture() == handle {
                input::ReleaseCapture();
            }
        }
        0x20a if edit.multi() => {
            // Drei Zeilen je Raste
            let turn = i32::from((first >> 16) as i16);
            let (x, y) = edit.data.scroll;
            edit.scroll_to(x, y - turn * 3 * line_height(edit.dc) / 120);
        }
        WM_VSCROLL | WM_HSCROLL => edit.scroll(message == WM_VSCROLL, first),
        0x7b => edit.context_menu(if second as i32 == -1 {
            let mut corner = Point::default();
            input::ClientToScreen(handle, &mut corner);
            corner.into()
        } else { unpack(second) }),
        WM_SETFOCUS => {
            input::CreateCaret(handle, 0, 1, line_height(edit.dc));
            edit.set_caret();
            input::ShowCaret(handle);
            frame::dirty(handle);
            paint::InvalidateRect(handle, core::ptr::null(), 1);
            send(window::GetAncestor(handle, 1), WM_COMMAND, window_number(handle) | 0x100 << 16, handle as i64);
        }
        WM_KILLFOCUS => {
            input::DestroyCaret();
            frame::dirty(handle);
            paint::InvalidateRect(handle, core::ptr::null(), 1);
            send(window::GetAncestor(handle, 1), WM_COMMAND, window_number(handle) | 0x200 << 16, handle as i64);
        }
        WM_SETTEXT => {
            edit.text = if second == 0 { Vec::new() } else { slice(second as *const u16).to_vec() };
            edit.select(0, false);
            edit.data.scroll = (0, 0);
            edit.data.typing = false;
            edit.finish(false);
            if let Some(window) = state().windows.get_mut(&handle) {
                window.undo = None;
            }
            return 1;
        }
        WM_SIZE => edit.finish(false),
        0x300 => edit.copy(true),
        0x301 => edit.copy(false),
        0x302 => edit.paste(),
        0x303 => edit.clear(),
        // WM_UNDO, EM_UNDO, EM_CANUNDO, EM_EMPTYUNDOBUFFER
        0x304 | 0xc7 => return edit.undo().into(),
        0xc6 => return state().windows.get(&handle).is_some_and(|window| window.undo.is_some()).into(),
        0xcd => {
            if let Some(window) = state().windows.get_mut(&handle) {
                window.undo = None;
            }
        }
        // EM_GETRECT, EM_SCROLL, EM_LINESCROLL
        0xb2 => (second as *mut Rect).write(edit.area()),
        0xb5 => edit.scroll(true, first),
        0xb6 => {
            let ((x, y), line) = (edit.data.scroll, line_height(edit.dc));
            edit.scroll_to(x.saturating_add((first as i32).saturating_mul(8)), y.saturating_add((second as i32).saturating_mul(line)));
            return 1;
        }
        0xce => return (edit.data.scroll.1 / line_height(edit.dc)).into(),
        0xd4 => return pack(PADDING.0, PADDING.0),
        0xd5 => return edit.data.limit as i64,
        // EM_SETCUEBANNER, EM_GETCUEBANNER, wie bei Windows nur in einer Zeile und immer UTF-16
        0x1501 if !edit.multi() && second != 0 => {
            let text = slice(second as *const u16).to_vec();
            if let Some(window) = state().windows.get_mut(&handle) {
                window.cue = (text, first != 0);
            }
            paint::InvalidateRect(handle, core::ptr::null(), 1);
            return 1;
        }
        0x1502 if second != 0 && first as usize > 0 => {
            let text = state().windows.get(&handle).map_or(Vec::new(), |window| window.cue.0.clone());
            give(&text, second as *mut u16, first as usize);
            return (!text.is_empty()).into();
        }
        // Stelle eines Zeichens und umgekehrt
        0xd6 => {
            let (x, y) = edit.place(&edit.lines(), (first as usize).min(edit.text.len()));
            return pack(x, y);
        }
        0xd7 => {
            let (lines, (x, y)) = (edit.lines(), unpack(second));
            let at = edit.index_at(&lines, x, y);
            return pack(at as i32, edit.line_of(&lines, at) as i32);
        }
        0xcb => return 1,
        0xcc | 0xd2 => {
            if message == 0xd2 {
                return if edit.style & PASSWORD != 0 { 0x2022 } else { 0 };
            }
            if let Some(window) = state().windows.get_mut(&handle) {
                window.style = window.style & !PASSWORD | if first != 0 { PASSWORD } else { 0 };
            }
            paint::InvalidateRect(handle, core::ptr::null(), 1);
        }
        // EM_GETSEL
        0xb0 => {
            let selection = edit.selection();
            for (target, value) in [(first, selection.start), (second as u64, selection.end)] {
                if target != 0 {
                    (target as *mut u32).write(value as u32);
                }
            }
            return pack(selection.start as i32, selection.end as i32);
        }
        // EM_SETSEL: -1 am Anfang hebt die Auswahl auf, -1 am Ende heißt bis zum Ende.
        0xb1 => {
            let end = if second as i32 == -1 { edit.text.len() } else { second as u32 as usize };
            if first as i32 == -1 {
                edit.data.anchor = edit.data.caret;
            } else {
                (edit.data.anchor, edit.data.caret) = (first as u32 as usize, end);
            }
            edit.finish(false);
        }
        0xb7 => edit.finish(false),
        0xb8 => return edit.data.modified.into(),
        0xb9 => {
            if let Some(window) = state().windows.get_mut(&handle) {
                window.data.modified = first != 0;
            }
        }
        // Zeilen: Anzahl, Anfang, Länge, Inhalt, Zeile zu einer Stelle
        0xba => return edit.lines().len() as i64,
        0xbb => {
            let lines = edit.lines();
            let row = if first as i32 == -1 { edit.line_of(&lines, edit.data.caret) } else { first as usize };
            return lines.get(row).map_or(-1, |line| line.start as i64);
        }
        0xc1 => {
            let lines = edit.lines();
            let at = if first as i32 == -1 { edit.data.caret } else { first as usize };
            return lines[edit.line_of(&lines, at)].len() as i64;
        }
        0xc4 => {
            let Some(line) = edit.lines().get(first as usize).cloned() else { return 0 };
            // Die Größe steht im ersten Feld des Puffers, eine 0 am Ende gibt es nicht.
            let target = second as *mut u16;
            let count = line.len().min(target.read().into());
            core::ptr::copy_nonoverlapping(edit.text[line].as_ptr(), target, count);
            return count as i64;
        }
        0xc9 => {
            let at = if first as i32 == -1 { edit.data.caret } else { first as usize };
            return edit.line_of(&edit.lines(), at) as i64;
        }
        EM_REPLACESEL => {
            edit.replace(slice(second as *const u16));
            edit.data.typing = false;
            edit.finish(false);
            if first == 0 {
                if let Some(window) = state().windows.get_mut(&handle) {
                    window.undo = None;
                }
            }
        }
        0xc5 => {
            if let Some(window) = state().windows.get_mut(&handle) {
                window.data.limit = if first == 0 { i32::MAX as usize } else { first as usize };
            }
        }
        0xcf => {
            if let Some(window) = state().windows.get_mut(&handle) {
                window.style = window.style & !READONLY | if first != 0 { READONLY } else { 0 };
            }
            frame::dirty(handle);
            paint::InvalidateRect(handle, core::ptr::null(), 1);
            return 1;
        }
        _ => {
            drop(edit);
            return common(handle, message, first, second)
                .unwrap_or_else(|| DefWindowProcW(handle, message, first, second));
        }
    }
    0
}
fn window_number(handle: u64) -> u64 {
    window::GetDlgCtrlID(handle) as u64 & 0xffff
}
