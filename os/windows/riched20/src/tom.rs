// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Textmodell für Programme: `ITextDocument`, Bereiche und Auswahl. Schrift und Absatz stehen in `shape`.
//!
//! Ein Bereich ist nur eine Nummer in `Document::spans`, dort wandert er bei jeder Änderung mit. Die Auswahl des Felds ist
//! auch ein Bereich, ihre Grenzen stehen im Feld selbst.
use crate::{clipboard, control::*, format::*, host, link::{no_types, text_model, whole, Link, DENIED, DISPATCH, GONE}, ole, picture::PICTURE, rtf, shape, text::*, units::*};
use alloc::{boxed::Box, vec::Vec};
use com::{drop_count, hold, query, refuse, release, Guid, Table, FAILED, INVALID, NO, NOT_IMPLEMENTED, NO_INTERFACE, NO_MEMORY, NULL_POINTER, OK, UNKNOWN};
use core::{ops::Range, sync::atomic::AtomicU32};
use grafik::Point;

pub const TRUE: i32 = -1;
pub const TOGGLE: i32 = -9_999_998;
pub const UNDEFINED: i32 = -9_999_999;
pub const DEFAULT: i32 = -9_999_996;
const SUSPEND: i32 = -9_999_995;
const RESUME: i32 = -9_999_994;
/// Klemmt fest, damit kein Programm eine riesige Zahl von Schritten auslöst.
const MOST: i32 = 0x3fff_ffff;

/// `Ok(false)` heißt: ging, aber es gab nichts zu tun (S_FALSE).
pub type Answer = Result<bool, u32>;
pub fn code(answer: Answer) -> u32 {
    match answer {
        Ok(true) => OK,
        Ok(false) => NO,
        Err(error) => error,
    }
}
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysAllocStringLen(text: *const u16, length: u32) -> *mut u16;
    fn SysStringLen(text: *const u16) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn IsClipboardFormatAvailable(format: u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetStringTypeW(kind: u32, from: *const u16, length: i32, types: *mut u16) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, data: *mut u8, length: u32, done: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, data: *const u8, length: u32, done: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(file: u64) -> i32;
    fn GetLastError() -> u32;
}
pub unsafe fn take_text(text: *const u16) -> Vec<u16> {
    if text.is_null() { Vec::new() } else { core::slice::from_raw_parts(text, SysStringLen(text) as usize).to_vec() }
}
pub unsafe fn give_text(text: &[u16], target: *mut *mut u16) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    let made = if text.is_empty() { core::ptr::null_mut() } else { SysAllocStringLen(text.as_ptr(), text.len() as u32) };
    target.write(made);
    if made.is_null() && !text.is_empty() { NO_MEMORY } else { OK }
}
/// Schreibt ein Ergebnis, wenn das Programm es will.
pub unsafe fn put<T>(target: *mut T, value: T) {
    if !target.is_null() {
        target.write(value);
    }
}
/// Schreibt ein Ergebnis, ohne das der Aufruf keinen Sinn hätte.
pub unsafe fn answer<T>(target: *mut T, value: Result<T, u32>) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    match value {
        Ok(value) => {
            target.write(value);
            OK
        }
        Err(error) => error,
    }
}
/// -1 und S_OK oder 0 und S_FALSE
unsafe fn yes(target: *mut i32, value: Result<bool, u32>) -> u32 {
    let Ok(value) = value else { return code(value) };
    put(target, -i32::from(value));
    if value { OK } else { NO }
}
/// Schreibt eine Zahl gezählter Einheiten.
unsafe fn counted_units(target: *mut i32, value: Result<i32, u32>) -> u32 {
    put(target, value.unwrap_or(0));
    code(value.map(|count| count != 0))
}

impl Link {
    /// Das Feld, wenn es das noch gibt
    pub fn with<R>(&self, work: impl FnOnce(&mut Control) -> R) -> Result<R, u32> {
        with(self.handle, |control| (control.serial == self.serial).then(|| work(control))).flatten().ok_or(GONE)
    }
    /// Ändert etwas am Text oder an der Auswahl und meldet es danach. `None`: Es hat sich nichts getan.
    pub unsafe fn change(&self, reveal: bool, work: impl FnOnce(&mut Control) -> Option<Option<Range<usize>>>) -> Answer {
        self.with(|_| ())?;
        Ok(act(self.handle, reveal, work))
    }
    pub fn writable(&self) -> Result<(), u32> {
        if self.with(|control| control.writable())? { Ok(()) } else { Err(DENIED) }
    }
}

/// Nummer, unter der die Auswahl während einer Änderung mitwandert
const CHOICE: u32 = 0;
impl Control {
    fn choice(&self) -> (usize, usize) {
        let seen = self.seen();
        (seen.start, seen.end)
    }
    /// Ändert den Text an einer Stelle, ohne dass die Auswahl dorthin springt.
    pub fn edit<R>(&mut self, range: (usize, usize), work: impl FnOnce(&mut Control) -> R) -> R {
        let (choice, back) = (self.choice(), self.caret < self.anchor);
        self.document.spans.insert(CHOICE, choice);
        let length = self.document.len();
        (self.anchor, self.caret, self.next, self.beyond) = (range.0.min(length), range.1.min(length), None, false);
        self.document.apart = true;
        self.document.choice = Some(if back { (choice.1, choice.0) } else { choice });
        let result = work(self);
        (self.document.apart, self.document.choice) = (true, None);
        let (start, end) = self.document.spans.remove(&CHOICE).unwrap_or_default();
        self.set_choice(start, end, back);
        result
    }
    fn set_choice(&mut self, start: usize, end: usize, back: bool) {
        let length = self.document.len();
        let beyond = end > length && start < end;
        let (start, end) = (start.min(length), end.min(length));
        if back { self.choose(end, start) } else { self.choose(start, end) }
        self.beyond |= beyond;
        // Am Zeilenende steht die Auswahl nur bis zum nächsten Mal.
        self.selection_flags &= !2;
    }
    /// Ersetzt einen Bereich. Liefert, wo das Neue steht.
    pub fn put_piece(&mut self, range: (usize, usize), piece: impl FnOnce(&mut Control) -> Piece) -> Range<usize> {
        self.edit(range, |control| {
            let piece = piece(control);
            control.insert(piece, Kind::Other, true)
        })
    }
    fn put_text(&mut self, range: (usize, usize), text: Vec<u16>) -> Range<usize> {
        self.put_piece(range, |control| {
            let (text, mark, at) = (control.fit(text), control.mark(), control.selection().start);
            control.document.plain(text, mark, at)
        })
    }
    /// Löscht einen Bereich, ganze Zellen und Zeilen einer Tabelle bleiben dabei heil.
    pub fn cut_out(&mut self, (start, end): (usize, usize)) -> bool {
        let length = self.document.len();
        let range = self.document.span(start.min(length)..end.min(length));
        let kept = self.document.keep(&range, false);
        if kept.text == self.document.text()[range.clone()] {
            return false;
        }
        self.edit((range.start, range.end), |control| {
            let marks = (control.anchor, control.caret);
            control.document.replace(range, kept, Kind::Other, marks);
            control.modified = true;
        });
        true
    }
    /// Bewegt das Ende der Auswahl, an dem der Benutzer steht.
    fn reach(&mut self, to: usize, extend: bool) {
        let from = if extend { self.anchor } else { to };
        self.set_choice(from.min(to), from.max(to), to < from);
    }
    /// Zeichen eines Bereichs, das letzte Absatzende zählt mit.
    fn raw(&self, (start, end): (usize, usize)) -> Vec<u16> {
        let length = self.document.len();
        let mut text = self.document.text()[start.min(length)..end.min(length)].to_vec();
        if end > length && start < end {
            text.push(END);
        }
        text
    }
    /// Sucht auch das letzte Absatzende mit.
    fn search(&self, range: Range<usize>, wanted: &[u16], down: bool, whole: bool, exact: bool) -> Option<Range<usize>> {
        let length = self.document.len();
        let inner = range.start.min(length)..range.end.min(length);
        let last = || {
            let body = wanted.strip_suffix(&[END]).filter(|_| range.end > length)?;
            let start = length.checked_sub(body.len()).filter(|&start| start >= range.start)?;
            let after_word = start > 0 && self.document.class(start - 1) == 0;
            (body.is_empty() && !(whole && after_word) || self.document.find(start..length, body, true, whole, exact).is_some()).then_some(start..length + 1)
        };
        if down { self.document.find(inner, wanted, true, whole, exact).or_else(last) } else { last().or_else(|| self.document.find(inner, wanted, false, whole, exact)) }
    }
    /// Geht Einheiten weiter und zählt sie. `most`: bis hierhin
    fn walk(&self, unit: i32, mut at: usize, count: i32, most: usize) -> (usize, i32) {
        let mut done = 0;
        while done < count.unsigned_abs() as i32 {
            let Some(next) = self.beside(unit, at, count > 0).map(|next| next.min(most)).filter(|&next| next != at) else { break };
            (at, done) = (next, done + 1);
        }
        (at, done * count.signum())
    }
}

#[repr(C)]
pub struct TextRange {
    table: *const (),
    count: AtomicU32,
    pub link: Link,
    /// 0 = die Auswahl
    id: u32,
}
macro_rules! table {
    ($kind:ident $length:literal: $($method:expr),* $(,)?) => { $kind([$($method as *const ()),*]) };
}
macro_rules! range_methods {
    ($length:literal, $($more:expr),*) => { table![Table $length: query_range, hold_range, release_range, no_types, refuse::<4>, refuse::<6>, refuse::<9>,
        get_text, set_text, get_char, set_char, get_duplicate, get_formatted, set_formatted, get_start, set_start, get_end, set_end, get_font, set_font, get_para,
        set_para, get_story_length, get_story_type, collapse, expand, get_index, set_index, set_range, in_range, in_story, is_equal, select, start_of, end_of,
        shift_both, shift_start, shift_end, while_both, while_start, while_end, until_both, until_start, until_end, find_text, find_start, find_end, delete,
        cut, copy, paste_here, can_paste, can_edit, change_case, get_point, set_point, scroll_into_view, get_embedded $(, $more)*] };
}
static RANGE: Table<58> = range_methods!(58,);
static SELECTION: Table<68> = range_methods!(68, get_flags, set_flags, get_kind, left, right, up, down, home, end_key, type_text);
pub static DOCUMENT: Table<26> = table![Table 26: query_document, hold_document, release_document, no_types, refuse::<4>, refuse::<6>, refuse::<9>, get_name, get_selection,
    get_story_count, get_stories, get_saved, set_saved, get_tab, set_tab, new_document, open, save, freeze, unfreeze, begin_edit, end_edit, undo_steps, redo_steps,
    range_of, range_from_point];

fn make_range(link: Link, start: usize, end: usize) -> Result<u64, u32> {
    let id = link.with(|control| {
        let spans = &mut control.document.spans;
        // Nummern laufen im Kreis, eine vergebene kommt nicht noch einmal.
        let mut id = control.last_span.wrapping_add(1).max(1);
        while spans.contains_key(&id) {
            id = id.wrapping_add(1).max(1);
        }
        spans.insert(id, (start, end));
        control.last_span = id;
        id
    })?;
    Ok(Box::into_raw(Box::new(TextRange { table: RANGE.0.as_ptr().cast(), count: AtomicU32::new(1), link, id })) as u64)
}
impl TextRange {
    pub fn is_selection(&self) -> bool {
        self.id == CHOICE
    }
    pub fn span_in(&self, control: &Control) -> (usize, usize) {
        if self.is_selection() { control.choice() } else { control.document.spans.get(&self.id).copied().unwrap_or_default() }
    }
    pub fn span(&self) -> Result<(usize, usize), u32> {
        self.link.with(|control| self.span_in(control))
    }
    /// Setzt die Grenzen. Ein leerer Bereich steht höchstens vor dem letzten Absatzende.
    unsafe fn place(&self, start: usize, end: usize) -> Answer {
        let old = self.span()?;
        let new = self.link.with(|control| {
            let length = control.document.len();
            if start == end { (start.min(length), end.min(length)) } else { (start.min(length + 1), end.min(length + 1)) }
        })?;
        if self.is_selection() {
            if new != old {
                self.link.change(true, |control| {
                    control.set_choice(new.0, new.1, false);
                    Some(None)
                })?;
            }
        } else {
            self.link.with(|control| control.document.spans.insert(self.id, new))?;
        }
        Ok(new != old)
    }
    /// Ändert den Text und lässt den Bereich danach auf dem stehen, was `work` sagt.
    unsafe fn write(&self, work: impl FnOnce(&mut Control, (usize, usize)) -> Option<(usize, usize)>) -> Answer {
        self.link.writable()?;
        let mut span = None;
        let done = self.link.change(false, |control| {
            let own = self.span_in(control);
            span = work(control, own);
            span.map(|(start, end)| Some(start..end))
        })?;
        if let Some((start, end)) = span {
            self.place(start, end)?;
        }
        Ok(done)
    }
}

#[bridge::callback]
unsafe extern "system" fn query_range(this: *mut TextRange, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    let kind = *kind;
    if [UNKNOWN, DISPATCH, text_model(2)].contains(&kind) || (*this).is_selection() && kind == text_model(1) {
        hold_range(this);
        result.write(this as u64);
        return OK;
    }
    result.write(0);
    NO_INTERFACE
}
unsafe extern "system" fn hold_range(this: *mut TextRange) -> u32 {
    (*this).count.fetch_add(1, core::sync::atomic::Ordering::SeqCst) + 1
}
unsafe extern "system" fn release_range(this: *mut TextRange) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        let range = Box::from_raw(this);
        if !range.is_selection() {
            let _ = range.link.with(|control| control.document.spans.remove(&range.id));
        }
    }
    left
}
/// Ein fremder Zeiger, der ein Bereich sein soll. Nur unsere eigenen lassen sich lesen.
unsafe fn known_range<'a>(object: u64) -> Option<&'a TextRange> {
    let table = if object == 0 { 0 } else { (object as *const nt::Word).read() };
    (table == RANGE.0.as_ptr() as nt::Word || table == SELECTION.0.as_ptr() as nt::Word).then(|| &*(object as *const TextRange))
}

unsafe extern "system" fn get_text(this: &TextRange, target: *mut *mut u16) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    match this.link.with(|control| control.raw(this.span_in(control))) {
        Ok(text) => give_text(&text, target),
        Err(error) => error,
    }
}
unsafe extern "system" fn set_text(this: &TextRange, text: *const u16) -> u32 {
    let text = take_text(text);
    // Aus \r\n wird ein Zeichen, und Programme erfahren, dass die Länge nicht stimmt.
    let shorter = text.windows(2).any(|pair| pair == [13, 10]);
    let text = normalize(text);
    code(this.write(|control, span| {
        if text.is_empty() && span.0 == span.1 {
            return None;
        }
        let new = if text.is_empty() {
            control.cut_out(span);
            span.0..span.0
        } else {
            control.put_text(span, text)
        };
        Some((new.start, new.end))
    }).map(|_| !shorter))
}
unsafe extern "system" fn get_char(this: &TextRange, target: *mut i32) -> u32 {
    answer(target, this.link.with(|control| {
        let at = this.span_in(control).0;
        match (control.unit_at(at), control.unit_at(at + 1)) {
            (high @ 0xd800..=0xdbff, low @ 0xdc00..=0xdfff) => 0x1_0000 + ((i32::from(high) - 0xd800) << 10) + i32::from(low) - 0xdc00,
            (unit, _) => unit.into(),
        }
    }))
}
unsafe extern "system" fn set_char(this: &TextRange, unit: i32) -> u32 {
    let Some(new) = u32::try_from(unit).ok().filter(|&unit| unit <= 0x10_ffff) else { return INVALID };
    let mut units = [0u16; 2];
    let units = match char::from_u32(new) {
        Some(new) => new.encode_utf16(&mut units).to_vec(),
        None => alloc::vec![new as u16],
    };
    code(this.write(|control, (start, end)| {
        let length = control.document.len();
        let next = control.beside(CHAR, start, true).unwrap_or(start).min(length);
        let grown = control.put_text((start, next.max(start)), normalize(units)).end;
        Some((start, if end > next { end + grown - next } else { end }))
    }))
}
#[bridge::callback]
unsafe extern "system" fn get_duplicate(this: &TextRange, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(0);
    answer(target, this.span().and_then(|(start, end)| make_range(this.link, start, end)))
}
#[bridge::callback]
unsafe extern "system" fn get_formatted(this: &TextRange, target: *mut u64) -> u32 {
    wide_get_duplicate(this, target)
}
#[bridge::callback]
unsafe extern "system" fn set_formatted(this: &TextRange, source: u64) -> u32 {
    if source == 0 {
        return INVALID;
    }
    let mut object = 0;
    if query(source, &text_model(2), &mut object) != OK {
        return INVALID;
    }
    let result = match known_range(object) {
        Some(other) => other.link.with(|control| {
            let (start, end) = other.span_in(control);
            let length = control.document.len();
            let piece = control.document.extract(start.min(length)..end.min(length));
            // In einem anderen Feld gelten andere Nummern für das Aussehen.
            if other.link == this.link { Ok(piece) } else { Err(rtf::write(&control.document, &piece, None)) }
        }).and_then(|data| {
            this.write(|control, span| {
                let piece = match data {
                    Ok(piece) => piece,
                    Err(data) => rtf::read(&mut control.document, &data)?.0,
                };
                let new = if piece.text.is_empty() { span.0..span.0 } else { control.put_piece(span, |_| piece) };
                Some((new.start, new.end))
            })
        }).map(|_| true),
        None => Err(INVALID),
    };
    release(object);
    code(result)
}
unsafe extern "system" fn get_start(this: &TextRange, target: *mut i32) -> u32 {
    answer(target, this.span().map(|span| span.0 as i32))
}
unsafe extern "system" fn get_end(this: &TextRange, target: *mut i32) -> u32 {
    answer(target, this.span().map(|span| span.1 as i32))
}
unsafe extern "system" fn set_start(this: &TextRange, at: i32) -> u32 {
    let at = at.max(0) as usize;
    code(this.span().and_then(|(_, end)| this.place(at, end.max(at))))
}
unsafe extern "system" fn set_end(this: &TextRange, at: i32) -> u32 {
    let at = at.max(0) as usize;
    code(this.span().and_then(|(start, _)| this.place(start.min(at), at)))
}
#[bridge::callback]
unsafe extern "system" fn get_font(this: *mut TextRange, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(0);
    answer(target, (*this).span().map(|_| shape::font_of(this)))
}
#[bridge::callback]
unsafe extern "system" fn set_font(this: &TextRange, font: u64) -> u32 {
    code(shape::font_to(this, font))
}
#[bridge::callback]
unsafe extern "system" fn get_para(this: *mut TextRange, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(0);
    answer(target, (*this).span().map(|_| shape::para_of(this)))
}
#[bridge::callback]
unsafe extern "system" fn set_para(this: &TextRange, para: u64) -> u32 {
    code(shape::para_to(this, para))
}
unsafe extern "system" fn get_story_length(this: &TextRange, target: *mut i32) -> u32 {
    answer(target, this.link.with(|control| control.end() as i32))
}
unsafe extern "system" fn get_story_type(this: &TextRange, target: *mut i32) -> u32 {
    answer(target, this.span().map(|_| 1))
}
unsafe extern "system" fn collapse(this: &TextRange, to: i32) -> u32 {
    code(this.span().and_then(|(start, end)| {
        let at = if to == 0 { end } else { start };
        this.place(at, at)
    }))
}
/// Prüft eine Einheit. `Err` ist schon die Antwort.
fn check(unit: i32) -> Result<Known, u32> {
    match known(unit) {
        Known::Refused => Err(NOT_IMPLEMENTED),
        Known::Wrong => Err(INVALID),
        fine => Ok(fine),
    }
}
unsafe extern "system" fn expand(this: &TextRange, unit: i32, target: *mut i32) -> u32 {
    counted_units(target, check(unit).and_then(|_| this.link.with(|control| {
        let (start, end) = this.span_in(control);
        let first = control.around(unit, start)?;
        let last = if end > start { control.around(unit, end - 1)? } else { first.clone() };
        Some((first.start.min(start), last.end.max(end), (end - start) as i32))
    })).and_then(|new| match new {
        Some((start, end, before)) => this.place(start, end).map(|_| (end - start) as i32 - before),
        None => Ok(0),
    }))
}
unsafe extern "system" fn get_index(this: &TextRange, unit: i32, target: *mut i32) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    let found = check(unit).and_then(|kind| if kind == Known::Window { Err(NOT_IMPLEMENTED) } else { this.link.with(|control| control.number_of(unit, this.span_in(control).0)) });
    target.write(found.ok().flatten().unwrap_or(0) as i32);
    code(found.map(|found| found.is_some()))
}
unsafe extern "system" fn set_index(this: &TextRange, unit: i32, number: i32, extend: i32) -> u32 {
    if number == 0 {
        return INVALID;
    }
    code(check(unit).and_then(|kind| if kind == Known::Window { Err(NOT_IMPLEMENTED) } else { this.link.with(|control| control.nth(unit, number)) }).and_then(|found| {
        let found = found.ok_or(INVALID)?;
        this.place(found.start, if extend != 0 { found.end } else { found.start }).map(|_| true)
    }))
}
unsafe extern "system" fn set_range(this: &TextRange, from: i32, to: i32) -> u32 {
    let (from, to) = (from.max(0) as usize, to.max(0) as usize);
    if this.is_selection() && to < from {
        // Der Benutzer steht dann am Anfang der Auswahl.
        let old = this.span();
        let new = this.link.change(true, |control| {
            control.set_choice(to, from, true);
            Some(None)
        }).and_then(|_| this.span());
        return code(old.and_then(|old| Ok(new? != old)));
    }
    code(this.place(from.min(to), from.max(to)))
}
/// Vergleicht mit einem anderen Bereich im selben Feld.
unsafe fn compare(this: &TextRange, other: u64, target: *mut i32, work: impl Fn((usize, usize), (usize, usize)) -> bool) -> u32 {
    let other = known_range(other).filter(|other| other.link == this.link);
    yes(target, this.span().and_then(|own| Ok(match other { Some(other) => work(own, other.span()?), None => false })))
}
#[bridge::callback]
unsafe extern "system" fn in_range(this: &TextRange, other: u64, target: *mut i32) -> u32 {
    compare(this, other, target, |own, other| own.0 >= other.0 && own.1 <= other.1)
}
#[bridge::callback]
unsafe extern "system" fn in_story(this: &TextRange, other: u64, target: *mut i32) -> u32 {
    compare(this, other, target, |_, _| true)
}
#[bridge::callback]
unsafe extern "system" fn is_equal(this: &TextRange, other: u64, target: *mut i32) -> u32 {
    compare(this, other, target, |own, other| own == other)
}
unsafe extern "system" fn select(this: &TextRange) -> u32 {
    code(this.span().and_then(|(start, end)| this.link.change(true, |control| {
        control.set_choice(start, end, false);
        Some(None)
    })).map(|_| true))
}
unsafe extern "system" fn start_of(this: &TextRange, unit: i32, extend: i32, target: *mut i32) -> u32 {
    counted_units(target, check(unit).and_then(|_| {
        let (start, end) = this.span()?;
        let part = this.link.with(|control| control.around(unit, start))?;
        if part.is_none() && unit == OBJECT {
            return Ok(0);
        }
        let to = part.map_or(start, |part| part.start.min(start));
        let moved = to as i32 - start as i32;
        this.place(to, if extend != 0 { end } else { to })?;
        // Zusammenklappen zählt mit.
        Ok(moved - i32::from(extend == 0 && end > start))
    }))
}
unsafe extern "system" fn end_of(this: &TextRange, unit: i32, extend: i32, target: *mut i32) -> u32 {
    counted_units(target, check(unit).and_then(|_| {
        let (start, end) = this.span()?;
        let part = this.link.with(|control| match unit {
            // Am Anfang einer Zeile geht es trotzdem an ihr Ende.
            LINE if start == end => control.around(LINE, end).map(|line| line.end),
            _ => control.until(unit, end),
        })?;
        if part.is_none() && unit == OBJECT {
            return Ok(0);
        }
        let to = this.link.with(|control| part.map(|to| if extend == 0 { to.min(control.document.len()) } else { to }))?.unwrap_or(end);
        let moved = to as i32 - end as i32;
        this.place(if extend != 0 { start } else { to }, to)?;
        Ok(moved + i32::from(extend == 0 && end > start))
    }))
}
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Both,
    Start,
    End,
}
/// Die Stelle ist weiter, die andere Grenze geht mit, wenn sie im Weg ist.
unsafe fn moved(this: &TextRange, side: Side, (start, end): (usize, usize), to: usize) -> Answer {
    match side {
        Side::Both => this.place(to, to),
        Side::Start => this.place(to, end.max(to)),
        Side::End => this.place(start.min(to), to),
    }
}
unsafe fn shift(this: &TextRange, unit: i32, count: i32, side: Side) -> Result<i32, u32> {
    let count = count.clamp(-MOST, MOST);
    let (start, end) = this.span()?;
    let forward = count > 0;
    let from = match side { Side::Both if forward => end, Side::End => end, _ => start };
    let (to, done) = this.link.with(|control| {
        let length = control.document.len();
        if !matches!(known(unit), Known::Whole | Known::Some) {
            if side == Side::Both && start != end && count > 1 && known(unit) == Known::Window {
                return Ok((length, 1));
            }
            return if forward && side != Side::End && from >= length && known(unit) != Known::Wrong { Ok((from, 0)) } else { Err(if known(unit) == Known::Wrong { INVALID } else { NOT_IMPLEMENTED }) };
        }
        if count == 0 {
            return Ok((from, 0));
        }
        let most = if side == Side::End { length + 1 } else { length };
        if side != Side::Both || start == end {
            return Ok(control.walk(unit, from, count, most));
        }
        // Erst klappt der Bereich auf eine Grenze zusammen, das zählt als erster Schritt.
        if unit == OBJECT && count.abs() > 1 && !control.document.text().contains(&PICTURE) {
            return Ok((from, 0));
        }
        let edge = if forward { control.until(unit, end).unwrap_or(end) } else { control.around(unit, start).map_or(start, |part| part.start) };
        let (to, done) = control.walk(unit, edge.min(most), count - count.signum(), most);
        Ok((to, done + count.signum()))
    })??;
    if done != 0 {
        moved(this, side, (start, end), to)?;
    }
    Ok(done)
}
unsafe extern "system" fn shift_both(this: &TextRange, unit: i32, count: i32, target: *mut i32) -> u32 {
    counted_units(target, shift(this, unit, count, Side::Both))
}
unsafe extern "system" fn shift_start(this: &TextRange, unit: i32, count: i32, target: *mut i32) -> u32 {
    counted_units(target, shift(this, unit, count, Side::Start))
}
unsafe extern "system" fn shift_end(this: &TextRange, unit: i32, count: i32, target: *mut i32) -> u32 {
    counted_units(target, shift(this, unit, count, Side::End))
}

#[repr(C)]
pub struct Variant {
    kind: u16,
    reserved: [u16; 3],
    value: u64,
    #[cfg(target_pointer_width = "64")]
    more: u64,
}
impl Variant {
    /// Der Wert als Zeiger. Mit 32 Bit kann dahinter noch Altes stehen.
    fn place(&self) -> u64 {
        (self.value as nt::Word).into()
    }
}
/// Eine Menge von Zeichen: einzeln genannt oder als Klassen wie bei `GetStringTypeW`
enum Set {
    Units(Vec<u16>),
    Classes(u16),
}
impl Set {
    unsafe fn read(variant: *const Variant) -> Result<Self, u32> {
        let variant = variant.as_ref().ok_or(INVALID)?;
        match variant.kind {
            8 => Ok(Set::Units(take_text(variant.value as *const u16))),
            2 | 3 => Ok(Set::Classes(variant.value as u16 & 0x1ff)),
            _ => Err(INVALID),
        }
    }
    unsafe fn has(&self, unit: u16) -> bool {
        match self {
            Set::Units(units) => units.contains(&unit),
            Set::Classes(classes) => {
                let mut kind = 0;
                GetStringTypeW(1, &unit, 1, &mut kind) != 0 && kind & classes != 0
            }
        }
    }
}
/// `until`: bis zu einem Zeichen der Menge statt über sie hinweg. Findet sich keines, bleibt der Bereich, wie er ist.
unsafe fn glide(this: &TextRange, set: *const Variant, count: i32, side: Side, until: bool) -> Result<(i32, bool), u32> {
    let (start, end) = this.span()?;
    let forward = count > 0;
    if !forward && start == 0 && (side != Side::End || end == 0) {
        return Ok((0, false));
    }
    let set = Set::read(set)?;
    let from = match side { Side::Both if forward => end, Side::End => end, _ => start };
    let text = this.link.with(|control| control.raw((0, control.end())))?;
    let length = text.len() - 1;
    // Nur das Ende eines Bereichs darf hinter das letzte Absatzende.
    let most = if side == Side::End { length + 1 } else { length };
    // Das letzte Absatzende zählt mit, der Bereich bleibt davor.
    let room = (count.unsigned_abs() as usize).min(if forward { (length + 1).saturating_sub(from) } else { from });
    let mut steps = 0;
    let mut found = false;
    while steps < room {
        let unit = text[if forward { from + steps } else { from - steps - 1 }];
        if set.has(unit) == until {
            found = until;
            break;
        }
        steps += 1;
    }
    if until && !found || !until && steps == 0 {
        return Ok((0, false));
    }
    let to = if forward { (from + steps).min(most) } else { from - steps };
    let stays = !until && to == from && start == end;
    moved(this, side, (start, end), to)?;
    // Bei der Suche zählt das gefundene Zeichen mit.
    let steps = (steps + usize::from(until)) as i32;
    Ok((if forward { steps } else { -steps }, !stays))
}
macro_rules! glides {
    ($($name:ident $side:ident $until:literal),*) => { $(unsafe extern "system" fn $name(this: &TextRange, set: *const Variant, count: i32, target: *mut i32) -> u32 {
        let result = glide(this, set, count, Side::$side, $until);
        put(target, result.map_or(0, |(steps, _)| steps));
        code(result.map(|(_, moved)| moved))
    })* };
}
glides!(while_both Both false, while_start Start false, while_end End false, until_both Both true, until_start Start true, until_end End true);

unsafe fn search(this: &TextRange, text: *const u16, count: i32, flags: i32, target: *mut i32, side: Side) -> u32 {
    let wanted = normalize(take_text(text));
    if wanted.is_empty() {
        return NO;
    }
    let result = this.link.with(|control| {
        let ((start, end), all) = (this.span_in(control), control.end());
        let (whole, exact) = (flags & 2 != 0, flags & 4 != 0);
        let far = count.unsigned_abs() as usize;
        let from = if side == Side::End { end } else { start };
        match count {
            // Ohne Strecke nur im Bereich, ein leerer Bereich muss genau davor stehen.
            0 => control.search(start..if start == end { (start + wanted.len()).min(all) } else { end }, &wanted, side != Side::End, whole, exact),
            1.. => control.search(from..from.saturating_add(far).min(all), &wanted, true, whole, exact),
            _ => control.search(start.saturating_sub(far)..if side == Side::Start { start } else { end }, &wanted, false, whole, exact),
        }
    });
    let done = result.and_then(|found| {
        let Some(found) = found else { return Ok(0) };
        let (start, end) = this.span()?;
        match side {
            Side::Both => this.place(found.start, found.end)?,
            Side::Start => this.place(found.start, end.max(found.start))?,
            Side::End => this.place(start.min(found.end), found.end)?,
        };
        Ok(found.len() as i32)
    });
    counted_units(target, done)
}
unsafe extern "system" fn find_text(this: &TextRange, text: *const u16, count: i32, flags: i32, target: *mut i32) -> u32 {
    search(this, text, count, flags, target, Side::Both)
}
unsafe extern "system" fn find_start(this: &TextRange, text: *const u16, count: i32, flags: i32, target: *mut i32) -> u32 {
    search(this, text, count, flags, target, Side::Start)
}
unsafe extern "system" fn find_end(this: &TextRange, text: *const u16, count: i32, flags: i32, target: *mut i32) -> u32 {
    search(this, text, count, flags, target, Side::End)
}
unsafe extern "system" fn delete(this: &TextRange, unit: i32, count: i32, target: *mut i32) -> u32 {
    let count = count.clamp(-MOST, MOST);
    let mut done = 0;
    let result = this.link.writable().and_then(|_| check(unit)).and_then(|_| this.write(|control, (start, end)| {
        let (mut from, mut to) = (start, end);
        let chosen = i32::from(start != end);
        let more = (count.abs() - chosen).max(0) * count.signum();
        let (at, steps) = control.walk(unit, if count > 0 { end } else { start }, more, if matches!(unit, CHAR | WORD) { control.document.len().max(end) } else { control.end() });
        if count > 0 { to = to.max(at) } else { from = from.min(at) }
        done = steps.abs() + chosen;
        (from != to).then(|| {
            control.cut_out((from, to));
            (from, from)
        })
    }));
    put(target, if result.is_err() { 0 } else if count < 0 { -done } else { done });
    code(result.map(|_| done != 0 && done >= count.abs()))
}
unsafe fn on_clipboard(this: &TextRange) -> Answer {
    let data = this.link.with(|control| {
        let (start, end) = this.span_in(control);
        let length = control.document.len();
        let range = start.min(length)..end.min(length);
        // Aus einem Kennwortfeld kommt nichts heraus.
        (!range.is_empty() && control.password == 0).then(|| (with_line_feeds(&control.document.shown(range.clone(), false)),
            (!control.plain).then(|| rtf::write(&control.document, &control.document.extract(range), None))))
    })?;
    let Some((text, rtf)) = data else { return Ok(false) };
    if clipboard::put(this.link.handle, &text, rtf, None) { Ok(true) } else { Err(FAILED) }
}
/// In die Zwischenablage, oder als `IDataObject` an das Programm, wenn es Platz dafür nennt (VT_UNKNOWN | VT_BYREF).
unsafe fn hand_out(this: &TextRange, target: *mut Variant) -> Answer {
    let place = target.as_ref().filter(|target| target.kind == 0x400d && target.place() != 0).map(|target| target.place() as *mut nt::Word);
    let Some(place) = place else { return on_clipboard(this) };
    place.write(0);
    let (start, end) = this.span()?;
    let object = ole::data_of(this.link, start..end)?;
    place.write(object as nt::Word);
    Ok(object != 0)
}
/// `IDataObject` aus einem VT_UNKNOWN. `None`: Dann gilt die Zwischenablage.
unsafe fn handed_in(source: *const Variant) -> Option<ole::Bound> {
    let source = source.as_ref().filter(|source| source.kind == 13 && source.place() != 0)?;
    ole::Bound::data(source.place())
}
unsafe extern "system" fn copy(this: &TextRange, target: *mut Variant) -> u32 {
    code(hand_out(this, target))
}
unsafe extern "system" fn cut(this: &TextRange, target: *mut Variant) -> u32 {
    code(this.link.writable().and_then(|_| hand_out(this, target)).and_then(|done| {
        if done {
            this.write(|control, span| {
                control.cut_out(span);
                Some((span.0, span.0))
            })?;
        }
        Ok(done)
    }))
}
unsafe extern "system" fn paste_here(this: &TextRange, source: *const Variant, format: i32) -> u32 {
    let handle = this.link.handle;
    if let Err(error) = this.link.writable() {
        return error;
    }
    let (rtf_format, rich) = (clipboard::rtf(), this.link.with(|control| !control.plain && control.multi).unwrap_or(false));
    let wants = |other: u32| format == 0 || format as u32 == other;
    let source = handed_in(source);
    let data = match &source {
        _ if !rich || !wants(rtf_format) => None,
        Some(source) => ole::fetch(source.0, rtf_format),
        None => clipboard::get(handle, rtf_format),
    };
    let text = match &source {
        _ if data.is_some() || !wants(clipboard::UNICODE) && !wants(clipboard::TEXT) => None,
        Some(source) => ole::fetch_text(source.0),
        None => clipboard::get_text(handle),
    };
    drop(source);
    if data.is_none() && text.is_none() {
        return NO;
    }
    code(this.write(|control, span| {
        let end = match (data, text) {
            (Some(data), _) => {
                let piece = rtf::read(&mut control.document, &data)?.0;
                control.put_piece(span, |_| piece).end
            }
            (_, text) => control.put_text(span, normalize(text.unwrap_or_default())).end,
        };
        Some((end, end))
    }))
}
unsafe extern "system" fn can_paste(this: &TextRange, source: *const Variant, format: i32, target: *mut i32) -> u32 {
    let source = handed_in(source);
    let there = |format: u32| match &source {
        Some(source) => ole::fetch(source.0, format).is_some(),
        None => IsClipboardFormatAvailable(format) != 0,
    };
    yes(target, this.link.with(|control| control.writable()).map(|writable| writable && match format as u32 {
        0 => [clipboard::rtf(), clipboard::UNICODE, clipboard::TEXT].into_iter().any(there),
        clipboard::UNICODE | clipboard::TEXT => there(clipboard::UNICODE) || there(clipboard::TEXT),
        format => format == clipboard::rtf() && there(format),
    }))
}
unsafe extern "system" fn can_edit(this: &TextRange, target: *mut i32) -> u32 {
    yes(target, this.link.with(|control| control.writable()))
}
/// Nur, wenn aus einem Zeichen wieder genau eines wird
fn single(mut all: impl Iterator<Item = char>, unit: u16) -> u16 {
    let first = all.next();
    first.filter(|_| all.next().is_none()).and_then(|new| u16::try_from(new as u32).ok()).unwrap_or(unit)
}
unsafe extern "system" fn change_case(this: &TextRange, kind: i32) -> u32 {
    if !matches!(kind, 0..=5) {
        return INVALID;
    }
    code(this.write(|control, span| {
        let length = control.document.len();
        let range = span.0.min(length)..span.1.min(length);
        let mut piece = control.document.piece(range.clone());
        for i in 0..piece.text.len() {
            let unit = piece.text[i];
            let Some(old) = char::from_u32(unit.into()) else { continue };
            let upper = single(old.to_uppercase(), unit);
            let lower = single(old.to_lowercase(), unit);
            let before = (range.start + i).checked_sub(1).map(|at| control.document.text()[at]);
            piece.text[i] = match kind {
                0 => lower,
                1 => upper,
                4 if control.document.para_range(control.document.para_at(range.start + i)).start == range.start + i => upper,
                2 if before.is_none_or(|before| !char::from_u32(before.into()).is_some_and(char::is_alphanumeric)) => upper,
                2 => lower,
                5 if upper != unit => upper,
                5 => lower,
                _ => unit,
            };
        }
        if piece.text == control.document.text()[range.clone()] {
            return None;
        }
        control.edit((range.start, range.end), |control| {
            let marks = (control.anchor, control.caret);
            control.document.replace(range, piece, Kind::Other, marks);
            control.modified = true;
        });
        Some(span)
    }))
}
/// 32 = Anfang statt Ende, 256 = Koordinaten im Feld. Darin: 0, 2, 6 = links, rechts, Mitte und 0, 8, 24 = oben, unten, Grundlinie
unsafe extern "system" fn get_point(this: &TextRange, kind: i32, x: *mut i32, y: *mut i32) -> u32 {
    if x.is_null() || y.is_null() {
        return INVALID;
    }
    let place = this.link.with(|control| {
        let (start, end) = this.span_in(control);
        let at = if kind & 32 != 0 { start } else { end }.min(control.document.len());
        let (left, top, height) = control.place(at);
        let (para, line) = control.line_at(at);
        let line = &control.broken(para).lines[line];
        let next = if at < control.document.len() { control.place(at + 1) } else { (left, top, height) };
        let wide = if next.1 == top { (next.0 - left).max(0) } else { 0 };
        let across = match kind & 6 { 2 => wide, 6 => wide / 2, _ => 0 };
        let down = match kind & 24 { 8 => height, 24 => line.ascent.min(height), _ => 0 };
        [left + across, top + down]
    });
    match place {
        Ok(mut place) => {
            if kind & 256 == 0 {
                let mut point = Point { x: place[0], y: place[1] };
                host::to_screen(this.link.handle, &mut point);
                place = [point.x, point.y];
            }
            (*x, *y) = (place[0], place[1]);
            OK
        }
        Err(error) => error,
    }
}
unsafe fn at_point(link: &Link, x: i32, y: i32, client: bool) -> Result<usize, u32> {
    let mut place = [x, y];
    if !client {
        let mut point = Point { x, y };
        host::to_client(link.handle, &mut point);
        place = [point.x, point.y];
    }
    link.with(|control| control.index_at(place[0], place[1]))
}
unsafe extern "system" fn set_point(this: &TextRange, x: i32, y: i32, kind: i32, extend: i32) -> u32 {
    code(at_point(&this.link, x, y, kind & 256 != 0).and_then(|at| {
        let (start, end) = this.span()?;
        match (extend != 0, kind & 32 != 0) {
            (false, _) => this.place(at, at)?,
            (true, true) => this.place(at, end.max(at))?,
            _ => this.place(start.min(at), at)?,
        };
        Ok(true)
    }))
}
unsafe extern "system" fn scroll_into_view(this: &TextRange, kind: i32) -> u32 {
    code(this.link.change(false, |control| {
        let (start, end) = this.span_in(control);
        let old = (control.anchor, control.caret);
        let at = if kind & 32 != 0 { start } else { end }.min(control.document.len());
        (control.anchor, control.caret) = (at, at);
        control.reveal();
        (control.anchor, control.caret) = old;
        Some(None)
    }).map(|_| true))
}
#[bridge::callback]
unsafe extern "system" fn get_embedded(this: &TextRange, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(0);
    let found = this.link.with(|control| {
        let object = ole::object_at(control, this.span_in(control).0);
        object.inspect(|&object| hold(object))
    });
    code(found.map(|object| {
        target.write(object.unwrap_or(0));
        object.is_some()
    }))
}

unsafe extern "system" fn get_flags(this: &TextRange, target: *mut i32) -> u32 {
    answer(target, this.link.with(|control| i32::from(control.caret <= control.anchor) | i32::from(control.selection_flags) | 16))
}
unsafe extern "system" fn set_flags(this: &TextRange, flags: i32) -> u32 {
    code(this.link.with(|control| {
        if flags & 31 != 16 {
            control.selection_flags = (flags & 14) as u8;
        }
        if flags & 1 != 0 && control.caret > control.anchor {
            core::mem::swap(&mut control.caret, &mut control.anchor);
        }
        true
    }))
}
unsafe extern "system" fn get_kind(this: &TextRange, target: *mut i32) -> u32 {
    answer(target, this.span().map(|(start, end)| if start == end { 1 } else { 2 }))
}
/// Bewegt die Auswahl wie die Tasten. Liefert, wie oft sie sich bewegt hat.
unsafe fn press(this: &TextRange, key: u64, control_key: bool, count: i32, extend: bool, target: *mut i32) -> u32 {
    let mut done = 0;
    let result = this.link.change(true, |control| {
        let chosen = control.anchor.min(control.caret);
        let empty = control.anchor == control.caret;
        while done < count {
            let before = (control.anchor, control.caret, control.beyond);
            let line = control.line_at(control.caret);
            control.key(key, extend, control_key);
            let (last, now) = (control.document.len(), control.line_at(control.caret));
            let edge = |control: &Control, down: bool| control.line_beside(now, down, 0).is_none_or(|next| next == now);
            match key {
                // Eine Seite weiter ist am Rand der Anfang oder das Ende des Texts, mit Auswahl auch eine Zeile.
                0x21 if edge(control, false) => control.reach(0, extend),
                0x22 if edge(control, true) => control.reach(last + 1, extend),
                0x26 if extend && !control_key && now == line => control.reach(0, extend),
                0x26 if !extend && !empty && !control_key && now == line && done == 0 => control.reach(chosen, false),
                0x28 if extend && control_key && control.caret == last => control.reach(last + 1, extend),
                _ => {}
            }
            if (control.anchor, control.caret, control.beyond) == before {
                break;
            }
            done += 1;
        }
        Some(None)
    });
    counted_units(target, result.map(|_| done))
}
unsafe fn sideways(this: &TextRange, unit: i32, count: i32, extend: i32, target: *mut i32, forward: bool) -> u32 {
    let forward = forward == (count >= 0);
    if !matches!(unit, CHAR | WORD) {
        put(target, 0);
        return INVALID;
    }
    if extend == 0 {
        let steps = count.saturating_abs().min(MOST);
        let done = shift(this, unit, if forward { steps } else { -steps }, Side::Both).map(|done| if count < 0 { -done.abs() } else { done.abs() });
        return counted_units(target, done);
    }
    let result = press(this, if forward { 0x27 } else { 0x25 }, unit == WORD, count.saturating_abs(), extend != 0, target);
    if count < 0 && !target.is_null() {
        *target = -*target;
    }
    result
}
unsafe extern "system" fn left(this: &TextRange, unit: i32, count: i32, extend: i32, target: *mut i32) -> u32 {
    sideways(this, unit, count, extend, target, false)
}
unsafe extern "system" fn right(this: &TextRange, unit: i32, count: i32, extend: i32, target: *mut i32) -> u32 {
    sideways(this, unit, count, extend, target, true)
}
unsafe fn upright(this: &TextRange, unit: i32, count: i32, extend: i32, target: *mut i32, down: bool) -> u32 {
    let down = down == (count >= 0);
    let key = match unit {
        PARA | LINE => if down { 0x28 } else { 0x26 },
        SCREEN | WINDOW => if down { 0x22 } else { 0x21 },
        _ => {
            put(target, 0);
            return INVALID;
        }
    };
    // Der sichtbare Teil ist nur einmal da, auch bei 0.
    let times = if unit == WINDOW { 1 } else { count.saturating_abs() };
    let result = press(this, key, unit == PARA, times, extend != 0, target);
    if count < 0 && !target.is_null() {
        *target = -*target;
    }
    result
}
unsafe extern "system" fn up(this: &TextRange, unit: i32, count: i32, extend: i32, target: *mut i32) -> u32 {
    upright(this, unit, count, extend, target, false)
}
unsafe extern "system" fn down(this: &TextRange, unit: i32, count: i32, extend: i32, target: *mut i32) -> u32 {
    upright(this, unit, count, extend, target, true)
}
unsafe fn edge(this: &TextRange, unit: i32, extend: i32, target: *mut i32, key: u64) -> u32 {
    if !matches!(unit, LINE | STORY) {
        put(target, 0);
        return INVALID;
    }
    let far = |control: &Control| control.caret as i32 + i32::from(control.beyond);
    let before = this.link.with(|control| far(control));
    let result = press(this, key, unit == STORY, 1, extend != 0, target);
    let after = this.link.with(|control| far(control));
    if let (Ok(before), Ok(after)) = (before, after) {
        put(target, after - before);
    }
    result
}
unsafe extern "system" fn home(this: &TextRange, unit: i32, extend: i32, target: *mut i32) -> u32 {
    edge(this, unit, extend, target, 0x24)
}
unsafe extern "system" fn end_key(this: &TextRange, unit: i32, extend: i32, target: *mut i32) -> u32 {
    edge(this, unit, extend, target, 0x23)
}
unsafe extern "system" fn type_text(this: &TextRange, text: *const u16) -> u32 {
    let text = normalize(take_text(text));
    if text.is_empty() {
        return OK;
    }
    code(this.write(|control, (start, mut end)| {
        if control.selection_flags & 4 != 0 {
            // Überschreiben, aber nicht über das Ende des Absatzes hinaus. Das erste Zeichen ersetzt eine Auswahl, Absatzenden überschreiben nichts.
            let last = control.document.para_range(control.document.para_at(end.min(control.document.len()))).end;
            let over = text.iter().skip(usize::from(start != end)).filter(|&&unit| unit != END).count();
            end = end.max((end + over).min(last));
        }
        let end = control.put_text((start, end), text).end;
        Some((end, end))
    }).map(|_| true))
}

unsafe fn whole_link(this: u64) -> Link {
    (*whole(this)).link
}
#[bridge::callback]
unsafe extern "system" fn query_document(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    crate::link::wide_field_query(whole(this), kind, result)
}
#[bridge::callback]
unsafe extern "system" fn hold_document(this: u64) -> u32 {
    crate::link::hold(whole(this))
}
#[bridge::callback]
unsafe extern "system" fn release_document(this: u64) -> u32 {
    crate::link::release(whole(this))
}
#[bridge::callback]
unsafe extern "system" fn get_name(this: u64, target: *mut *mut u16) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(core::ptr::null_mut());
    // Einen Namen hat nur, was aus einer Datei kommt.
    match whole_link(this).with(|control| control.file.clone()) {
        Ok(name) if name.is_empty() => NO,
        Ok(name) => give_text(&name, target),
        Err(error) => error,
    }
}
#[bridge::callback]
unsafe extern "system" fn get_selection(this: u64, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(0);
    let link = whole_link(this);
    answer(target, link.with(|control| {
        if control.chosen_object == 0 {
            control.chosen_object = Box::into_raw(Box::new(TextRange { table: SELECTION.0.as_ptr().cast(), count: AtomicU32::new(1), link, id: CHOICE })) as u64;
        }
        hold_range(control.chosen_object as *mut TextRange);
        control.chosen_object
    }))
}
#[bridge::callback]
unsafe extern "system" fn get_story_count(this: u64, target: *mut i32) -> u32 {
    answer(target, whole_link(this).with(|_| 1))
}
/// Es gibt nur einen Text, eine Aufzählung davon gibt es nicht.
#[bridge::callback]
unsafe extern "system" fn get_stories(_this: u64, target: *mut u64) -> u32 {
    put(target, 0);
    NOT_IMPLEMENTED
}
#[bridge::callback]
unsafe extern "system" fn get_saved(this: u64, target: *mut i32) -> u32 {
    answer(target, whole_link(this).with(|control| -i32::from(control.saved == Some(control.document.version))))
}
#[bridge::callback]
unsafe extern "system" fn set_saved(this: u64, saved: i32) -> u32 {
    code(whole_link(this).with(|control| {
        // EM_GETMODIFY bleibt bei Windows, auch wenn ein Programm den Text für gespeichert erklärt.
        control.saved = (saved != 0).then_some(control.document.version);
        control.modified |= saved == 0;
        true
    }))
}
#[bridge::callback]
unsafe extern "system" fn get_tab(this: u64, target: *mut f32) -> u32 {
    answer(target, whole_link(this).with(|control| control.tab as f32 / 20.0))
}
#[bridge::callback]
unsafe extern "system" fn set_tab(this: u64, points: f32) -> u32 {
    if !(points > 0.0) {
        return INVALID;
    }
    let link = whole_link(this);
    code(link.change(false, |control| {
        control.tab = ((points * 20.0) as i32).clamp(1, FAR);
        control.rebreak();
        Some(None)
    }).map(|_| true))
}
#[bridge::callback]
unsafe extern "system" fn new_document(this: u64) -> u32 {
    let link = whole_link(this);
    code(link.with(|_| ()).map(|_| {
        crate::control::set_text(link.handle, Vec::new());
        let _ = link.with(|control| {
            control.file.clear();
            (control.modified, control.saved) = (false, Some(control.document.version));
        });
        true
    }))
}
/// Name aus einem VARIANT mit einer 0 am Ende. Ströme (`IStream`) nehmen nur EM_STREAMIN und EM_STREAMOUT.
unsafe fn file_name(name: *const Variant) -> Result<Vec<u16>, u32> {
    let name = name.as_ref().ok_or(INVALID)?;
    let mut text = if name.kind == 8 { take_text(name.value as *const u16) } else { return Err(INVALID) };
    if text.is_empty() || text.contains(&0) {
        return Err(INVALID);
    }
    text.push(0);
    Ok(text)
}
struct File(u64);
impl File {
    unsafe fn open(name: &[u16], access: u32, share: u32, how: u32) -> Result<Self, u32> {
        let file = CreateFileW(name.as_ptr(), access, share, 0, how, 0x80, 0);
        if file == u64::MAX { Err(0x8007_0000 | GetLastError() & 0xffff) } else { Ok(File(file)) }
    }
}
impl Drop for File {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
/// `flags`: 1 = RTF, 2 = Text, 0x10 bis 0x50 = wie `CreateFileW` anlegt, 0x100 = nur lesen, 0x200 und 0x400 = andere aussperren,
/// 0x1000 = statt der Auswahl einfügen
#[bridge::callback]
unsafe extern "system" fn open(this: u64, name: *const Variant, flags: i32, page: i32) -> u32 {
    let link = whole_link(this);
    code(file_name(name).and_then(|name| {
        let share = 3 & !(flags as u32 >> 9 & 1) & !(flags as u32 >> 9 & 2);
        let file = File::open(&name, 0x8000_0000, share, match flags >> 4 & 7 { 0 => 3, how @ 1..=5 => how as u32, _ => return Err(INVALID) })?;
        let mut data = Vec::new();
        let mut part = alloc::vec![0u8; 0x1_0000];
        loop {
            let mut done = 0;
            if ReadFile(file.0, part.as_mut_ptr(), part.len() as u32, &mut done, 0) == 0 {
                return Err(0x8007_0000 | GetLastError() & 0xffff);
            }
            if done == 0 {
                break;
            }
            data.extend_from_slice(&part[..done as usize]);
        }
        drop(file);
        let rich = flags & 15 != 2 && rtf::is_rtf(&data);
        if flags & 15 == 1 && !rich {
            return Err(FAILED);
        }
        let text = if rich { Vec::new() } else { decode(&data, page as u32) };
        let selection = flags & 0x1000 != 0;
        if !link.change(true, |control| {
            let done = !rich || control.load_rtf(&data, selection);
            if !rich {
                if selection { control.insert_text(normalize(text), Kind::Paste, true); } else { control.load(normalize(text)) }
            }
            if done && !selection {
                (control.file, control.modified, control.saved) = (name[..name.len() - 1].to_vec(), false, Some(control.document.version));
            }
            done.then(|| Some(0..control.document.len()))
        })? {
            return Err(FAILED);
        }
        if flags & 0x100 != 0 {
            link.with(|control| control.lock())?;
        }
        Ok(true)
    }))
}
#[bridge::callback]
unsafe extern "system" fn save(this: u64, name: *const Variant, flags: i32, _page: i32) -> u32 {
    let link = whole_link(this);
    code(link.with(|control| control.file.clone()).and_then(|own| {
        // Ohne Namen gilt der alte.
        let missing = name.is_null() || matches!((*name).kind, 0 | 10);
        let name = if missing && !own.is_empty() { own.into_iter().chain([0]).collect() } else { file_name(name)? };
        let rich = flags & 15 != 2 && link.with(|control| !control.plain)?;
        let data = link.with(|control| control.data(false, rich))?;
        let how = match flags >> 4 & 7 { 0 => 2, how @ 1..=5 => how as u32, _ => return Err(INVALID) };
        let file = File::open(&name, 0x4000_0000, 1, how)?;
        for part in data.chunks(0x10_0000) {
            let mut done = 0;
            if WriteFile(file.0, part.as_ptr(), part.len() as u32, &mut done, 0) == 0 || done as usize != part.len() {
                return Err(0x8007_0000 | GetLastError() & 0xffff);
            }
        }
        link.with(|control| (control.file, control.modified, control.saved) = (name[..name.len() - 1].to_vec(), false, Some(control.document.version)))?;
        Ok(true)
    }))
}
#[bridge::callback]
unsafe extern "system" fn freeze(this: u64, target: *mut i32) -> u32 {
    let count = whole_link(this).with(|control| {
        control.frozen += 1;
        control.frozen as i32
    });
    put(target, count.unwrap_or(0));
    code(count.map(|_| true))
}
#[bridge::callback]
unsafe extern "system" fn unfreeze(this: u64, target: *mut i32) -> u32 {
    let link = whole_link(this);
    let count = link.with(|control| {
        let was = control.frozen;
        control.frozen = was.saturating_sub(1);
        (was, control.frozen)
    });
    if let Ok((1, _)) = count {
        // Was in der Zwischenzeit geschah, kommt jetzt auf einmal.
        let _ = link.change(false, |_| Some(None));
    }
    put(target, count.map_or(0, |count| count.1 as i32));
    code(count.map(|count| count.1 == 0))
}
#[bridge::callback]
unsafe extern "system" fn begin_edit(this: u64) -> u32 {
    code(whole_link(this).with(|control| {
        control.document.gather(true);
        true
    }))
}
#[bridge::callback]
unsafe extern "system" fn end_edit(this: u64) -> u32 {
    code(whole_link(this).with(|control| control.document.gather(false)))
}
unsafe fn steps(this: u64, count: i32, target: *mut i32, redo: bool) -> u32 {
    let link = whole_link(this);
    if matches!(count, SUSPEND | RESUME) {
        return counted_units(target, link.with(|control| {
            control.document.suspended = count == SUSPEND;
            if count == SUSPEND {
                // Wie bei Windows ist danach nichts mehr rückgängig zu machen.
                control.document.forget();
            }
            0
        }));
    }
    let mut done = 0;
    let state = link.with(|control| control.writable());
    while state == Ok(true) && done < count && undo(link.handle, redo) {
        done += 1;
    }
    put(target, done);
    code(state.map(|_| done == count.max(0)))
}
#[bridge::callback]
unsafe extern "system" fn undo_steps(this: u64, count: i32, target: *mut i32) -> u32 {
    steps(this, count, target, false)
}
#[bridge::callback]
unsafe extern "system" fn redo_steps(this: u64, count: i32, target: *mut i32) -> u32 {
    steps(this, count, target, true)
}
#[bridge::callback]
unsafe extern "system" fn range_of(this: u64, from: i32, to: i32, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(0);
    let link = whole_link(this);
    let (from, to) = (from.max(0) as usize, to.max(0) as usize);
    answer(target, link.with(|control| {
        let (start, end) = (from.min(to).min(control.end()), from.max(to).min(control.end()));
        if start == end { (start.min(control.document.len()), end.min(control.document.len())) } else { (start, end) }
    }).and_then(|(start, end)| make_range(link, start, end)))
}
#[bridge::callback]
unsafe extern "system" fn range_from_point(this: u64, x: i32, y: i32, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(0);
    let link = whole_link(this);
    answer(target, at_point(&link, x, y, false).and_then(|at| make_range(link, at, at)))
}
