// SPDX-License-Identifier: GPL-2.0-or-later
//! Ziehen und Ablegen: Ein Feld nimmt Text, RTF und Bilder entgegen (`IDropTarget`) und lässt seine Auswahl herausziehen
//! (`IDropSource`).
use crate::{control::{self, act, with, Control}, host, link::{counted, Link}, ole, text::Kind};
use alloc::boxed::Box;
use client::Mutex;
use com::*;
use core::{ops::Range, sync::atomic::AtomicU32};
use grafik::Point;
use gui::*;

const DROP_TARGET: Guid = guid(0x122, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const DROP_SOURCE: Guid = guid(0x121, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const COPY: u32 = 1;
const MOVE: u32 = 2;
/// DRAGDROP_S_DROP, DRAGDROP_S_CANCEL und DRAGDROP_S_USEDEFAULTCURSORS
const DROPPED: u32 = 0x4_0100;
const CANCELLED: u32 = 0x4_0101;
const USUAL_CURSOR: u32 = 0x4_0102;
/// MK_LBUTTON, MK_RBUTTON, MK_SHIFT und MK_CONTROL
const LEFT: u32 = 1;
const RIGHT: u32 = 2;
const SHIFT: u32 = 4;
const CONTROL: u32 = 8;
/// ES_NOOLEDRAGDROP
const NO_DRAG: u32 = 8;
/// So nah am Rand rollt das Feld beim Ziehen.
const EDGE: i32 = 12;

#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn RegisterDragDrop(window: u64, target: u64) -> u32;
    fn RevokeDragDrop(window: u64) -> u32;
    fn DoDragDrop(data: u64, source: u64, allowed: u32, effect: *mut u32) -> u32;
}

/// Was gerade aus einem Feld gezogen wird
struct Drag {
    link: Link,
    range: Range<usize>,
    /// Das Feld hat den Text schon selbst verschoben.
    moved: bool,
}
static DRAG: Mutex<Option<Drag>> = Mutex::new(None);

/// Meldet das Feld als Ziel an oder ab. Nur wer schreiben lässt, nimmt etwas entgegen.
pub unsafe fn enlist(handle: u64) {
    if host::hosted(handle) {
        return;
    }
    let wanted = gui::GetWindowLongPtrW(handle, -16) as u32 & NO_DRAG == 0;
    let change = with(handle, |control| {
        let wanted = wanted && control.writable();
        (core::mem::replace(&mut control.enlisted, wanted) != wanted).then_some((wanted, control.serial))
    });
    match change.flatten() {
        Some((true, serial)) => {
            let target = target(Link { handle, serial });
            RegisterDragDrop(handle, target);
            release(target);
        }
        Some(_) => {
            RevokeDragDrop(handle);
        }
        None => {}
    }
}
/// Das Fenster geht zu.
pub unsafe fn retire(handle: u64) {
    if with(handle, |control| core::mem::take(&mut control.enlisted)) == Some(true) {
        RevokeDragDrop(handle);
    }
}

/// `IDropTarget`
#[repr(C)]
struct Target {
    table: &'static Table<7>,
    count: AtomicU32,
    link: Link,
}
static TARGET: Table<7> = Table([target_query as *const (), target_hold as *const (), target_release as *const (), enter as *const (), over as *const (),
    leave as *const (), dropped as *const ()]);
counted!(Target, target_hold, target_release);
pub fn target(link: Link) -> u64 {
    Box::into_raw(Box::new(Target { table: &TARGET, count: AtomicU32::new(1), link })) as u64
}
#[bridge::callback]
unsafe extern "system" fn target_query(this: *mut Target, kind: *const Guid, result: *mut u64) -> u32 {
    ole::single(this as u64, &DROP_TARGET, kind, result)
}
impl Target {
    fn with<R>(&self, work: impl FnOnce(&mut Control) -> R) -> Option<R> {
        with(self.link.handle, |control| (control.serial == self.link.serial).then(|| work(control))).flatten()
    }
    fn writable(&self) -> bool {
        self.with(|control| control.writable()) == Some(true)
    }
    unsafe fn at(&self, mut place: Point) -> Option<usize> {
        host::to_client(self.link.handle, &mut place);
        self.with(|control| control.index_at(place.x, place.y))
    }
    /// Verschieben, mit Strg oder wenn nichts anderes erlaubt ist kopieren. Strg und Umschalt hieße verknüpfen, das geht hier nicht.
    unsafe fn answer(&self, fine: bool, keys: u32, place: Point, effect: *mut u32, dragging: bool) -> u32 {
        if effect.is_null() {
            return INVALID;
        }
        let allowed = effect.read();
        let open = fine && self.writable() && self.at(place).is_some_and(|at| self.with(|control| !control.is_guarded(at)) == Some(true));
        effect.write(match keys & (SHIFT | CONTROL) {
            _ if !open => 0,
            key if key == SHIFT | CONTROL => 0,
            CONTROL => allowed & COPY,
            _ if allowed & MOVE != 0 => MOVE,
            _ => allowed & COPY,
        });
        ole::choose_effect(self.link.handle, dragging, keys, effect);
        OK
    }
    /// Zeigt, wo der Text landet, und rollt am Rand weiter.
    unsafe fn hover(&self, mut place: Point) {
        let handle = self.link.handle;
        if host::hosted(handle) {
            return;
        }
        host::to_client(handle, &mut place);
        let goal = self.with(|control| {
            let (area, old, far) = (control.area(), control.scroll, control.far());
            let push = |place: i32, from: i32, to: i32| if place < from + EDGE { -EDGE } else if place >= to - EDGE { EDGE } else { 0 };
            let x = old.0.saturating_add(push(place.x, area.left, area.right)).clamp(0, far.0);
            let y = old.1.saturating_add(push(place.y, area.top, area.bottom)).clamp(0, far.1);
            ((x, y) != old).then_some((x, y))
        });
        if let Some(Some((x, y))) = goal {
            act(handle, false, |control| {
                control.scroll_to(x, y);
                Some(None)
            });
        }
        let Some((x, y, height)) = self.with(|control| control.place(control.index_at(place.x, place.y))) else { return };
        CreateCaret(handle, 0, 1, height);
        SetCaretPos(x, y);
        ShowCaret(handle);
    }
    /// Die Schreibmarke steht wieder, wo sie war.
    unsafe fn settle(&self) {
        let handle = self.link.handle;
        if host::hosted(handle) || self.with(|control| control.caret_height = -1).is_none() {
            return;
        }
        if host::focused(handle) { control::set_caret(handle) } else { DestroyCaret(); }
    }
}
#[bridge::callback]
unsafe extern "system" fn enter(this: *mut Target, data: u64, keys: u32, place: Point, effect: *mut u32) -> u32 {
    if !(*this).writable() {
        return NO;
    }
    let answer = (*this).answer(ole::acceptable(data, (*this).link.handle, false), keys, place, effect, true);
    if answer == OK && *effect != 0 {
        (*this).hover(place);
    }
    answer
}
unsafe extern "system" fn over(this: *mut Target, keys: u32, place: Point, effect: *mut u32) -> u32 {
    let answer = (*this).answer(true, keys, place, effect, true);
    if answer == OK && *effect != 0 {
        (*this).hover(place);
    }
    answer
}
unsafe extern "system" fn leave(this: *mut Target) -> u32 {
    (*this).settle();
    OK
}
#[bridge::callback]
unsafe extern "system" fn dropped(this: *mut Target, data: u64, keys: u32, place: Point, effect: *mut u32) -> u32 {
    target_hold(this);
    let this = Held(this);
    let link = this.link;
    this.settle();
    let answer = this.answer(ole::acceptable(data, link.handle, true), keys, place, effect, false);
    if answer != OK || *effect == 0 {
        return answer;
    }
    let Some(at) = this.at(place) else { return FAILED };
    let own = DRAG.lock().as_ref().filter(|drag| drag.link == link).map(|drag| drag.range.clone());
    if let Some(range) = own.filter(|_| *effect == MOVE) {
        if (range.start..=range.end).contains(&at) || !shift(link, range, at) {
            effect.write(0);
        } else if let Some(drag) = DRAG.lock().as_mut() {
            drag.moved = true;
        }
        return OK;
    }
    // Gemeldet wird die neue Auswahl erst mit dem Text.
    let full = this.with(|control| {
        control.choose(at, at);
        control.document.len() >= control.limit
    }) != Some(false);
    if full || !ole::take(link, data, 0) {
        act(link.handle, false, |control| (control.serial == link.serial).then_some(None));
        return FAILED;
    }
    this.with(|control| control.document.name_last(Kind::Drop));
    OK
}
/// Hält das Ziel fest, solange Rückrufe laufen.
struct Held(*mut Target);
impl core::ops::Deref for Held {
    type Target = Target;
    fn deref(&self) -> &Target {
        unsafe { &*self.0 }
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        unsafe { target_release(self.0) };
    }
}
/// Verschiebt einen Bereich im selben Feld, als ein Schritt.
unsafe fn shift(link: Link, range: Range<usize>, at: usize) -> bool {
    control::may_change(link.handle, Some(range.clone()), (0x233, 0, 0)) && act(link.handle, true, |control| {
        if control.serial != link.serial || range.end > control.document.len() {
            return None;
        }
        let whole = control.document.len();
        let piece = control.document.extract(range.clone());
        control.document.gather(true);
        let new = control.put_piece((at, at), |_| piece);
        let more = control.document.len() - whole;
        let old = if at <= range.start { range.start + more..range.end + more } else { range.clone() };
        control.cut_out((old.start, old.end));
        control.document.gather(false);
        control.document.name_last(Kind::Drop);
        // Lag das Alte davor, rutscht das Neue nach vorn.
        let gone = whole + more - control.document.len();
        let end = if at <= range.start { new.end } else { new.end - gone };
        control.choose(end, end);
        Some(Some(at.min(range.start)..at.max(range.end).min(control.document.len())))
    })
}

/// `IDropSource`
#[repr(C)]
struct Source {
    table: &'static Table<5>,
    count: AtomicU32,
}
static SOURCE: Table<5> = Table([source_query as *const (), source_hold as *const (), source_release as *const (), go_on as *const (), feedback as *const ()]);
counted!(Source, source_hold, source_release);
#[bridge::callback]
unsafe extern "system" fn source_query(this: *mut Source, kind: *const Guid, result: *mut u64) -> u32 {
    ole::single(this as u64, &DROP_SOURCE, kind, result)
}
unsafe extern "system" fn go_on(_this: *mut Source, escape: i32, keys: u32) -> u32 {
    if escape != 0 || keys & RIGHT != 0 { CANCELLED } else if keys & LEFT == 0 { DROPPED } else { OK }
}
unsafe extern "system" fn feedback(_this: *mut Source, _effect: u32) -> u32 {
    USUAL_CURSOR
}

/// Lässt sich herausziehen, was hier unter der Maus liegt?
pub fn grabbable(control: &Control, x: i32, y: i32) -> bool {
    let range = control.selection();
    !range.is_empty() && control.password == 0 && !control.fixed && control.under(x, y).is_some_and(|at| range.contains(&at))
}
/// Ist die Maus seit dem Klick weit genug gewandert, beginnt das Ziehen. `false`: Es war keines vorgemerkt.
pub unsafe fn moved(handle: u64, x: i32, y: i32) -> bool {
    let Some(Some((from, link))) = with(handle, |control| control.grab.map(|from| (from, Link { handle, serial: control.serial }))) else { return false };
    if from.0.abs_diff(x) < GetSystemMetrics(68).max(1) as u32 && from.1.abs_diff(y) < GetSystemMetrics(69).max(1) as u32 {
        return true;
    }
    let Some((range, free)) = with(handle, |control| {
        control.grab = None;
        (control.selection(), control.writable() && !control.is_protected(control.selection()))
    }) else { return true };
    if host::captured(handle) {
        host::release_capture(handle);
    }
    let Ok(data @ 1..) = ole::data_of(link, range.clone()) else { return true };
    let source = Box::into_raw(Box::new(Source { table: &SOURCE, count: AtomicU32::new(1) }));
    *DRAG.lock() = Some(Drag { link, range: range.clone(), moved: false });
    let mut effect = 0;
    let answer = DoDragDrop(data, source as u64, if free { COPY | MOVE } else { COPY }, &mut effect);
    source_release(source);
    release(data);
    let moved = DRAG.lock().take().is_some_and(|drag| drag.moved);
    if answer != DROPPED {
        return true;
    }
    if effect == MOVE && free && !moved {
        act(handle, false, |control| {
            if control.serial != link.serial || control.selection() != range {
                return None;
            }
            control.cut_out((range.start, range.end));
            control.document.name_last(Kind::Drop);
            control.choose(range.start, range.start);
            Some(Some(range.start..range.start))
        });
    }
    // EN_DRAGDROPDONE
    if with(handle, |control| control.serial == link.serial && control.events & 0x10 != 0) == Some(true) {
        control::notify(handle, 0x70c, &[(range.end - range.start) as u32, 0, 0]);
    }
    true
}
