// SPDX-License-Identifier: GPL-2.0-or-later
//! Felder ohne eigenes Fenster (`ITextServices`). Ein Programm reicht ihnen Nachrichten weiter und lässt sie zeichnen.
use crate::{control::{self, with, Control}, drag, format::{read_char, read_para, Look, Para}, host::{self, state}, link::{self, Link}, text::END};
use alloc::{boxed::Box, vec::Vec};
use base::text::slice;
use com::*;
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use grafik::{Point, Rect};

const SERVICES: Guid = guid(0x8d33_f740, 0xcf58, 0x11ce, [0xa8, 0x9d, 0, 0xaa, 0, 0x6c, 0xad, 0xc5]);
const SERVICES2: Guid = guid(0x8d33_f741, 0xcf58, 0x11ce, [0xa8, 0x9d, 0, 0xaa, 0, 0x6c, 0xad, 0xc5]);
const HOST: Guid = guid(0x13e6_70f4, 0x1a5a, 0x11cf, [0xab, 0xeb, 0, 0xaa, 0, 0xb6, 0x5e, 0xa1]);
#[no_mangle]
pub static IID_ITextServices: Guid = SERVICES;
#[no_mangle]
pub static IID_ITextServices2: Guid = SERVICES2;
#[no_mangle]
pub static IID_ITextHost: Guid = HOST;

/// S_MSG_KEY_IGNORED: Hier ist nichts zu schreiben.
const KEY_IGNORED: u32 = 0x4_0201;
/// Hintergrund und Text (COLOR_WINDOW, COLOR_WINDOWTEXT)
const BACK: i32 = 5;
const INK: i32 = 8;

#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysAllocStringLen(text: *const u16, length: u32) -> *mut u16;
}

/// Zwei Tabellen: die Methoden des Felds und das innere `IUnknown`, das ein Objekt darum herum benutzt
#[repr(C)]
struct Service {
    services: &'static Table<23>,
    inner: &'static Table<3>,
    /// Objekt, in dem dieses steckt, sonst das eigene innere
    outer: u64,
    count: AtomicU32,
    handle: u64,
}
/// Bis auf die ersten drei sind es Methoden aus C++. Für die fehlenden zählt das Objekt deshalb nicht mit.
static TABLE: Table<23> = Table([query_outer as *const (), hold_outer as *const (), release_outer as *const (), send as *const (), draw as *const (),
    scroll_across as *const (), scroll_down as *const (), set_cursor as *const (), hit as *const (), activate as *const (), deactivate as *const (),
    fine as *const (), fine as *const (), get_text as *const (), set_text as *const (), caret_x as *const (), refuse::<1> as *const (), natural as *const (),
    drop_target as *const (), properties as *const (), cached as *const (), natural_with_line as *const (), refuse::<4> as *const ()]);
static INNER: Table<3> = Table([query_inner as *const (), hold_inner as *const (), release_inner as *const ()]);

/// Ein Feld ohne Fenster. `outer`: Objekt, das es in sich aufnimmt, meist 0
#[bridge::export]
pub unsafe extern "system" fn CreateTextServices(outer: u64, host: u64, target: *mut u64) -> u32 {
    if target.is_null() || host == 0 {
        return INVALID;
    }
    let this = Box::into_raw(Box::new(Service { services: &TABLE, inner: &INNER, outer, count: AtomicU32::new(1), handle: 0 }));
    let inner = this as u64 + crate::STEP;
    if outer == 0 {
        (*this).outer = inner;
    }
    let handle = host::add(this as u64, host, 0);
    (*this).handle = handle;
    let bits = host::bits(handle, 0x1fff);
    state(handle, |state| state.bits = bits);
    // Dieselben Nachrichten, mit denen auch ein Fenster anfängt
    control::proc(handle as nt::Word, 0x81, 0, 0);
    with(handle, |control| control.rect = Some(control.size));
    configure(handle, u32::MAX, bits);
    target.write(inner);
    OK
}
/// Trennt ein Feld von seinem Programm, auch wenn es noch jemand festhält.
#[bridge::export]
pub unsafe extern "system" fn ShutdownTextServices(services: u64) -> u32 {
    let mut found = 0;
    if services == 0 || query(services, &SERVICES, &mut found) != OK {
        return INVALID;
    }
    end((*(found as *const Service)).handle);
    release(found);
    OK
}
unsafe fn end(handle: u64) {
    control::proc(handle as nt::Word, 0x82, 0, 0);
    host::remove(handle);
}

#[bridge::callback]
unsafe extern "system" fn query_inner(inner: u64, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    let (this, kind) = ((inner - crate::STEP) as *mut Service, *kind);
    result.write(0);
    if [link::RICH_OLE, link::DISPATCH, link::text_model(0)].contains(&kind) {
        let mut field = 0;
        if !link::give_field((*this).handle, &mut field) {
            return NO_INTERFACE;
        }
        let answer = query(field.into(), &kind, result);
        release(field.into());
        return answer;
    }
    let place = if kind == UNKNOWN { inner } else if [SERVICES, SERVICES2].contains(&kind) { this as u64 } else { return NO_INTERFACE };
    result.write(place);
    hold(place);
    OK
}
#[bridge::callback]
unsafe extern "system" fn hold_inner(inner: u64) -> u32 {
    (*((inner - crate::STEP) as *mut Service)).count.fetch_add(1, SeqCst) + 1
}
#[bridge::callback]
unsafe extern "system" fn release_inner(inner: u64) -> u32 {
    let this = (inner - crate::STEP) as *mut Service;
    let left = drop_count(&(*this).count);
    if left == 0 {
        end((*this).handle);
        drop(Box::from_raw(this));
    }
    left
}
#[bridge::callback]
unsafe extern "system" fn query_outer(this: *mut Service, kind: *const Guid, result: *mut u64) -> u32 {
    query((*this).outer, kind, result)
}
unsafe extern "system" fn hold_outer(this: *mut Service) -> u32 {
    method::<unsafe extern "system" fn(nt::Word) -> u32>((*this).outer, 1)(((*this).outer) as nt::Word)
}
unsafe extern "system" fn release_outer(this: *mut Service) -> u32 {
    method::<unsafe extern "system" fn(nt::Word) -> u32>((*this).outer, 2)(((*this).outer) as nt::Word)
}
/// Führt etwas aus. Das Programm darf das Objekt dabei schon loslassen.
unsafe fn safely<R>(this: *mut Service, work: impl FnOnce(u64) -> R) -> R {
    hold_inner((this as u64 + crate::STEP) as nt::Word);
    let result = work((*this).handle);
    release_inner((this as u64 + crate::STEP) as nt::Word);
    result
}

/// Hundertstel eines Millimeters in Bildpunkte
fn pixels(value: i32) -> i32 {
    ((i64::from(value) * 96 + 1270) / 2540) as i32
}
/// Platz für Text ohne die Ränder, die das Programm wünscht
fn inside(area: &Rect, inset: &Rect) -> Rect {
    Rect { left: area.left.saturating_add(pixels(inset.left)), top: area.top.saturating_add(pixels(inset.top)),
        right: area.right.saturating_sub(pixels(inset.right)), bottom: area.bottom.saturating_sub(pixels(inset.bottom)) }
}
/// Fragt, wo das Feld gerade liegt. Bevor es zu sehen ist, weiß das Programm es oft noch nicht.
unsafe fn refresh(handle: u64) -> bool {
    let Some(area) = host::client(handle) else { return false };
    let room = inside(&area, &host::inset(handle));
    let changed = with(handle, |control| {
        let changed = (control.size, control.rect) != (area, Some(room));
        if changed {
            (control.size, control.rect) = (area, Some(room));
            control.arrange();
            control.scroll_to(control.scroll.0, control.scroll.1);
        }
        changed
    });
    if changed == Some(true) {
        host::show_bars(handle);
    }
    true
}
/// Übernimmt Eigenschaften (TXTBIT_). `mask` nennt die, die sich geändert haben.
unsafe fn configure(handle: u64, mask: u32, bits: u32) -> u32 {
    let set = |bit| mask & bit != 0;
    if set(0x38_2000) {
        refresh(handle);
    }
    if set(0x4000) {
        let opaque = host::opaque(handle);
        state(handle, |state| state.opaque = opaque);
        with(handle, |control| control.clear = !opaque);
    }
    if set(0x8000) {
        if let Some(most) = host::most(handle) {
            with(handle, |control| control.limit = most as usize);
        }
    }
    if set(0x1_0000) {
        let bars = host::bars(handle);
        with(handle, |control| (control.bars, control.follow) = (bars, (bars & 0x80 != 0, bars & 0x40 != 0)));
    }
    if set(host::PASSWORD) {
        let password = if bits & host::PASSWORD != 0 { host::password(handle).unwrap_or(0) } else { 0 };
        with(handle, |control| {
            control.password = password;
            control.rebreak();
        });
    }
    let look = if set(0x2_0000) { host::char_format(handle).and_then(|place| read_char(place as *const u8)) } else { None };
    let para = if set(0x4_0000) { host::para_format(handle).and_then(|place| read_para(place as *const u8)) } else { None };
    let refused = with(handle, |control| {
        if set(host::RICH) {
            let plain = bits & host::RICH == 0;
            if plain != control.plain && control.document.len() > 0 {
                return true;
            }
            control.plain = plain;
        }
        if set(host::READONLY) {
            control.options = control.options & !0x800 | if bits & host::READONLY != 0 { 0x800 } else { 0 };
        }
        if set(host::HIDE_SELECTION) {
            control.options = control.options & !0x100 | if bits & host::HIDE_SELECTION == 0 { 0x100 } else { 0 };
        }
        if set(host::MULTI) {
            control.multi = bits & host::MULTI != 0;
            first_line(control);
        }
        if set(host::MULTI | host::WRAP) {
            control.wrap = control.multi && bits & host::WRAP != 0;
            control.rebreak();
        }
        if let Some(format) = look {
            // Text mit eigenem Aussehen behält es.
            let old = control.document.look(control.document.normal).clone();
            let new = old.apply(&format);
            control.document.normal = control.document.intern(new.clone());
            control.document.repaint(0..control.document.len(), |look| if *look == old { new.clone() } else { Look { ..look.clone() } });
            control.document.forget();
        }
        if let Some(format) = para {
            let range = 0..control.document.len();
            control.document.reshape(range, &format, (0, 0));
            control.document.forget();
        }
        control.arrange();
        false
    });
    if refused == Some(true) { FAILED } else { OK }
}
/// Ein Feld mit einer Zeile behält nur die erste, so wie sie aussieht.
fn first_line(control: &mut Control) {
    let text = control.document.text();
    let count = control.fit(text.to_vec()).len();
    if count < text.len() {
        let last: Option<Para> = control.document.paras().first().cloned();
        let piece = control.document.piece(0..count);
        control.document.reset(piece, last);
        control.scroll = (0, 0);
    }
}

/// Nachrichten, die ein Feld ohne Fenster dem Programm überlässt, und das Ergebnis dazu
fn foreign(message: u32) -> Option<i64> {
    match message {
        0x21 | 0x106 => Some(1),
        1 | 5 | 0xf | 0x20 | 0x31 | 0x81 | 0x82 | 0x87 | 0x318 => Some(0),
        // Ränder, Rechteck, Stil und Farbe bestimmt das Programm.
        0xb2..=0xb4 | 0xcc | 0xcf | 0xd2..=0xd4 | 0x443 | 0x44d | 0x44e | 0x460 => Some(0),
        _ => None,
    }
}
#[bridge::callback]
unsafe extern "thiscall" fn send(this: *mut Service, message: u32, first: u64, second: i64, result: *mut i64) -> u32 {
    // Ohne Angabe ist es die Schrift des Systems (SYSTEM_FONT).
    let first = if message == 0x30 && first == 0 { gui::GetStockObject(13) } else { first };
    let (answer, value) = safely(this, |handle| {
        // WM_GETFONT kennt es, nur hat es keine.
        if let Some(value) = foreign(message) {
            return (if message == 0x31 { OK } else { NO }, value);
        }
        refresh(handle);
        if message == 0x102 && with(handle, |control| control.writable()) == Some(false) {
            return (KEY_IGNORED, KEY_IGNORED.into());
        }
        // Das Programm kann mittendrin die nächste Nachricht schicken.
        let before = state(handle, |state| {
            match message {
                7 => state.focus = true,
                8 => state.focus = false,
                0x215 => state.capture = false,
                _ => {}
            }
            core::mem::replace(&mut state.foreign, false)
        }).unwrap_or(false);
        let start = with(handle, |control| control.selection().start).unwrap_or(0);
        let mut value = control::proc(handle as nt::Word, message, first as nt::Word, second as nt::SignedWord);
        let foreign = state(handle, |state| core::mem::replace(&mut state.foreign, before)) == Some(true);
        match message {
            // Farben oder Einstellungen von Windows sind anders.
            0x15 | 0x1a => {
                host::repaint(handle);
                return (OK, 0);
            }
            0xa | 0x103 => return (OK, 0),
            0x30 => {
                control::act(handle, false, |_| Some(Some(0..0)));
                value = 1;
            }
            // WM_CONTEXTMENU: Wer ein Menü will, meint dieses Feld.
            0x7b => host::SetFocus(handle),
            0x215 => return (NO, 0),
            0xd6 | 0x459 => value = (value as i32 as i64) as nt::SignedWord,
            // EM_REPLACESEL nennt hier die Zahl der Zeichen.
            0xc2 => value = (with(handle, |control| control.caret.saturating_sub(start)).unwrap_or(0) as i64) as nt::SignedWord,
            _ => {}
        }
        (if foreign { NO } else { OK }, i64::from(value))
    });
    if !result.is_null() {
        result.write(value);
    }
    answer
}
impl Control {
    /// Bricht für einen anderen Platz um, tut etwas und stellt alles wieder her.
    unsafe fn in_room<R>(&mut self, size: Rect, room: Rect, work: impl FnOnce(&mut Control) -> R) -> R {
        let old = (self.size, self.rect);
        if old == (size, Some(room)) {
            return work(self);
        }
        (self.size, self.rect) = (size, Some(room));
        self.arrange();
        let result = work(self);
        (self.size, self.rect) = old;
        self.arrange();
        result
    }
}
/// `view`: 0 ist das Feld, in dem jemand schreibt, -1 nur ein Bild davon. Die Auswahl zeigen beide.
#[bridge::callback]
unsafe extern "thiscall" fn draw(this: *mut Service, _aspect: u32, _index: i32, _more: u64, _device: u64, dc: u64, _target: u64, bounds: *const Rect,
    _whole: *const Rect, _update: *const Rect, _callback: u64, _cookie: u64, view: i32) -> u32 {
    if dc == 0 {
        return INVALID;
    }
    safely(this, |handle| {
        let known = refresh(handle);
        if bounds.is_null() && !known {
            return FAILED;
        }
        // EN_UPDATE: Gleich ist es zu sehen.
        host::tell(handle, 0x400, 0);
        let (back, ink) = (host::system_color(handle, BACK), host::system_color(handle, INK));
        let (inset, focus) = (host::inset(handle), host::focused(handle));
        with(handle, |control| {
            let (area, room) = if bounds.is_null() { (control.size, control.rect.unwrap_or(control.size)) } else { (*bounds, inside(&*bounds, &inset)) };
            let shown = !control.hidden && (focus || control.options & 0x100 != 0);
            let selection = if shown { control.selection() } else { 0..0 };
            (control.background, control.text_color) = (Some(back), Some(ink));
            control.in_room(area, room, |control| {
                control.paint(dc, selection, true);
                if view == 0 && focus && shown {
                    control.paint_grips(dc);
                }
            });
        });
        OK
    })
}
unsafe fn scroll_state(this: *mut Service, down: bool, places: [*mut i32; 5]) -> u32 {
    let Some((length, at, page, needed)) = host::scrolling((*this).handle, down) else { return FAILED };
    for (place, value) in places.into_iter().zip([0, length, at, page, needed.into()]) {
        put(place, value);
    }
    OK
}
unsafe fn put(place: *mut i32, value: i32) {
    if !place.is_null() {
        place.write(value);
    }
}
#[bridge::callback]
unsafe extern "thiscall" fn scroll_across(this: *mut Service, least: *mut i32, most: *mut i32, at: *mut i32, page: *mut i32, enabled: *mut i32) -> u32 {
    scroll_state(this, false, [least, most, at, page, enabled])
}
#[bridge::callback]
unsafe extern "thiscall" fn scroll_down(this: *mut Service, least: *mut i32, most: *mut i32, at: *mut i32, page: *mut i32, enabled: *mut i32) -> u32 {
    scroll_state(this, true, [least, most, at, page, enabled])
}
#[bridge::callback]
unsafe extern "thiscall" fn set_cursor(this: *mut Service, _aspect: u32, _index: i32, _more: u64, _device: u64, _dc: u64, _target: u64, _client: *const Rect,
    x: i32, y: i32) -> u32 {
    safely(this, |handle| {
        refresh(handle);
        control::show_cursor(handle, &Point { x, y }, (0x20, 0, 1));
        OK
    })
}
/// Ein Feld ist überall zu treffen, auch wo es durchscheint. So macht es auch Windows.
#[bridge::callback]
unsafe extern "thiscall" fn hit(_this: *mut Service, _aspect: u32, _index: i32, _more: u64, _device: u64, _dc: u64, _target: u64, _client: *const Rect,
    _x: i32, _y: i32, result: *mut i32) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(3);
    OK
}
#[bridge::callback]
unsafe extern "thiscall" fn activate(this: *mut Service, _client: *const Rect) -> u32 {
    safely(this, |handle| {
        refresh(handle);
        OK
    })
}
#[bridge::callback]
unsafe extern "thiscall" fn deactivate(this: *mut Service) -> u32 {
    safely(this, |handle| {
        host::repaint(handle);
        OK
    })
}
#[bridge::callback]
unsafe extern "thiscall" fn fine(_this: *mut Service) -> u32 {
    OK
}
/// Der ganze Text, auch mit dem Ende des letzten Absatzes
#[bridge::callback]
unsafe extern "thiscall" fn get_text(this: *mut Service, target: *mut *mut u16) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    let mut text = with((*this).handle, |control| control.document.shown(0..control.document.len(), false)).unwrap_or_default();
    text.push(END);
    target.write(SysAllocStringLen(text.as_ptr(), text.len() as u32));
    if (*target).is_null() { NO_MEMORY } else { OK }
}
#[bridge::callback]
unsafe extern "thiscall" fn set_text(this: *mut Service, text: *const u16) -> u32 {
    let text = if text.is_null() { Vec::new() } else { slice(text).to_vec() };
    safely(this, |handle| {
        refresh(handle);
        control::set_text(handle, text);
        OK
    })
}
#[bridge::callback]
unsafe extern "thiscall" fn caret_x(this: *mut Service, target: *mut i32) -> u32 {
    let Some(x) = with((*this).handle, |control| control.place(control.caret).0).filter(|_| !target.is_null()) else { return INVALID };
    target.write(x);
    OK
}
#[bridge::callback]
unsafe extern "thiscall" fn natural(this: *mut Service, aspect: u32, dc: u64, target: u64, device: u64, mode: u32, extent: *const [i32; 2],
    wide: *mut i32, high: *mut i32) -> u32 {
    natural_with_line(this, aspect, dc as nt::Word, target as nt::Word, device as nt::Word, mode, extent, wide, high, core::ptr::null_mut())
}
/// Größe, die das Feld gern hätte: so groß wie sein Text (1, mit Lücken am Ende 3 und 4) oder auf ganze Zeilen gerundet (2)
#[bridge::callback]
unsafe extern "thiscall" fn natural_with_line(this: *mut Service, _aspect: u32, _dc: u64, _target: u64, _device: u64, mode: u32, extent: *const [i32; 2],
    wide: *mut i32, high: *mut i32, ascent: *mut i32) -> u32 {
    if wide.is_null() || high.is_null() || !(1..=4).contains(&(mode & 0xf)) {
        return INVALID;
    }
    if !extent.is_null() && (*extent)[0] == 0 && (*extent)[1] == 0 {
        (wide.write(0), high.write(0));
        return OK;
    }
    let inset = host::inset((*this).handle);
    let area = Rect::new(0, 0, wide.read().max(0), high.read().max(0));
    let (across, down) = (pixels(inset.left) + pixels(inset.right), pixels(inset.top) + pixels(inset.bottom));
    let found = with((*this).handle, |control| control.in_room(area, inside(&area, &inset), |control| {
        let line = control.place(0).2.max(1);
        let base = control.broken(0).lines[0].ascent;
        if mode & 0xf == 2 {
            let room = (area.height() - down).max(1);
            return (area.width(), (room + line - 1) / line * line + down, base);
        }
        let mut width = control.frame.wide;
        if mode & 0xf > 2 {
            // Auch die Lücken am Ende der Zeilen zählen.
            for (broken, &left) in control.document.broken.iter().zip(&control.frame.lefts) {
                for line in broken.iter().flat_map(|broken| broken.lines.iter().map(move |line| (line, &broken.steps[line.start..line.end]))) {
                    width = width.max(line.1.iter().fold(left.saturating_add(line.0.x), |sum, &step| sum.saturating_add(step)));
                }
            }
        }
        (width.saturating_add(1 + across), control.frame.height.saturating_add(down), base)
    }));
    let Some((width, height, base)) = found else { return FAILED };
    (wide.write(width), high.write(height));
    put(ascent, base);
    OK
}
#[bridge::callback]
unsafe extern "thiscall" fn properties(this: *mut Service, mask: u32, bits: u32) -> u32 {
    // Text von oben nach unten gibt es nicht.
    if mask & bits & host::UPRIGHT != 0 {
        return NOT_IMPLEMENTED;
    }
    safely(this, |handle| {
        let answer = configure(handle, mask, bits);
        if answer != OK {
            return answer;
        }
        state(handle, |state| state.bits = state.bits & !mask | bits & mask);
        host::show_bars(handle);
        if mask & !(host::READONLY | host::BEEP | 0x1040) != 0 {
            host::repaint(handle);
        }
        if mask & (host::MULTI | host::WRAP | 0x6_0000 | 0x2000) != 0 {
            control::act(handle, false, |_| Some((mask & (host::MULTI | 0x2_0000) != 0).then_some(0..0)));
        }
        OK
    })
}
#[bridge::callback]
unsafe extern "thiscall" fn cached(this: *mut Service, wide: *mut i32, high: *mut i32) -> u32 {
    let Some(size) = with((*this).handle, |control| control.size).filter(|_| !wide.is_null() && !high.is_null()) else { return INVALID };
    (wide.write(size.width()), high.write(size.height()));
    OK
}

#[bridge::callback]
unsafe extern "thiscall" fn drop_target(this: *mut Service, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    let handle = (*this).handle;
    let Some(serial) = with(handle, |control| control.serial) else { return FAILED };
    target.write(drag::target(Link { handle, serial }));
    OK
}
