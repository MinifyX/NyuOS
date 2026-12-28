// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Steuerelement: Nachrichten, Tastatur, Maus und Meldungen an das Fenster darüber.
//!
//! Die Daten sind nie gesperrt, während ein Programm eine Nachricht bekommt oder sein Rückruf läuft.
use crate::{clipboard, drag, words, format::*, layout::{Face, Frame, GRIPS}, picture::{Kind as PictureKind, Picture, PICTURE}, ole::{self, Item, Sight}, print::{Order, Paper}, rtf, text::*};
use alloc::{collections::BTreeMap, sync::Arc, vec, vec::Vec};
use base::text::{from_utf16, from_utf8, slice, utf16, utf8};
use client::Mutex;
use core::{ops::Range, sync::atomic::{AtomicU32, Ordering::Relaxed}};
use grafik::{Point, Rect};
use crate::host::{self, focused, repaint, SetCapture, SetFocus};
use gui::*;

const MULTILINE: u32 = 4;
const PASSWORD: u32 = 0x20;
const AUTO_WIDTH: u32 = 0x80;
const SHOW_SELECTION: u32 = 0x100;
const READONLY: u32 = 0x800;
const WANT_RETURN: u32 = 0x1000;
const KEEP_BARS: u32 = 0x2000;
const HORIZONTAL: u32 = 0x10_0000;
const VERTICAL: u32 = 0x20_0000;
/// Diese Stile sind auch über EM_SETOPTIONS zu ändern.
const OPTIONS: u32 = 0x100_99c1;

const TELL_CHANGE: u32 = 1;
const TELL_KEYS: u32 = 0x1_0000;
const TELL_MOUSE: u32 = 0x2_0000;
const TELL_SIZE: u32 = 0x4_0000;
const TELL_SELECTION: u32 = 0x8_0000;
const TELL_PROTECTED: u32 = 0x20_0000;
const TELL_LINK: u32 = 0x400_0000;

/// Bild mit Ziehpunkten: Nummer des Punkts, Lage vorher und jetzt
#[derive(Clone, Copy)]
pub struct Grip {
    pub number: usize,
    pub from: Rect,
    pub now: Rect,
}
pub struct Control {
    pub document: Document,
    /// Schreibt Texte in UTF-16. Die alten Klassen benutzen einzelne Bytes.
    wide_text: bool,
    pub multi: bool,
    pub wrap: bool,
    pub options: u32,
    pub bars: u32,
    pub password: u16,
    /// Nur Text, ein Aussehen für alles
    pub plain: bool,
    auto_url: bool,
    language: u32,
    /// Regel des Programms für Wörter, 0 = keine
    pub rule: u64,
    /// Wohin die nächste Pfeiltaste nach dieser Regel springt
    jump: Option<usize>,
    /// EM_SETTYPOGRAPHYOPTIONS und EM_SETEDITSTYLEEX. Wirkt nicht, bleibt aber gemerkt.
    typography: u32,
    manner: u32,
    pub events: u32,
    pub limit: usize,
    pub modified: bool,
    pub anchor: usize,
    pub caret: usize,
    /// Auswahl, wie sie jetzt ist, und Anfang und Ende, die der Benutzer dafür gewählt hat. In Tabellen wächst sie auf ganze Zellen.
    chosen: Option<((usize, usize), (usize, usize))>,
    /// Die Auswahl reicht über das letzte Zeichen hinaus bis hinter das Ende des letzten Absatzes.
    pub beyond: bool,
    pub hidden: bool,
    /// Aussehen für das nächste getippte Zeichen
    pub next: Option<u32>,
    /// Hierhin will die Schreibstelle bei hoch und runter.
    pub goal: Option<i32>,
    pub caret_height: i32,
    clicked: Option<(u32, i64)>,
    /// Ein Bild, dessen Größe die Maus gerade ändert
    pub grip: Option<Grip>,
    pub scroll: (i32, i32),
    pub size: Rect,
    pub rect: Option<Rect>,
    pub margins: (i32, i32),
    pub background: Option<u32>,
    pub zoom: (i32, i32),
    pub dc: u64,
    font: u64,
    pub faces: BTreeMap<u32, Face>,
    pub frame: Frame,
    asked: i32,
    /// Breite in Twips, an der es statt am Fenster umbricht
    pub wrap_at: Option<i32>,
    /// Umbruch für einen Drucker
    pub paper: Option<Paper>,
    /// Unterscheidet Felder, die nacheinander dieselbe Nummer haben.
    pub serial: u32,
    /// `IRichEditOle` und `ITextDocument`, 0 = noch nicht gebraucht
    pub field: u64,
    /// `ITextSelection`, 0 = noch nicht gebraucht
    pub chosen_object: u64,
    /// So oft hat ein Programm das Zeichnen angehalten.
    pub frozen: u32,
    /// Üblicher Abstand der Tabulatoren in Twips
    pub tab: i32,
    /// 2 = am Zeilenende, 4 = Tippen überschreibt, 8 = aktiv
    pub selection_flags: u8,
    /// Letzte Nummer in `Document::spans`
    pub last_span: u32,
    /// Datei aus `ITextDocument::Open` oder `Save`
    pub file: Vec<u16>,
    /// Fassung des Texts, die ein Programm für gespeichert erklärt hat
    pub saved: Option<u64>,
    /// Ausrichtung aus dem Stil des Fensters, neuer Text beginnt damit.
    side: u16,
    /// Hier begann vielleicht das Ziehen der Auswahl.
    pub grab: Option<(i32, i32)>,
    /// Als Ziel zum Ablegen angemeldet
    pub enlisted: bool,
    /// Auswahl lässt sich nicht herausziehen (ES_NOOLEDRAGDROP).
    pub fixed: bool,
    /// Steckt ohne Fenster in einem Programm.
    pub hosted: bool,
    /// Rollt die Schreibstelle in den Blick: quer, hoch und runter
    pub follow: (bool, bool),
    /// Lässt durchscheinen, was dahinter liegt.
    pub clear: bool,
    /// Farbe für Text ohne eigene
    pub text_color: Option<u32>,
    /// `IRichEditOleCallback` des Programms oder 0
    pub callback: u64,
    /// Objekte, die nach der letzten Änderung im Text standen
    pub objects: Vec<Arc<Item>>,
    /// Objekte, die nach dem Text noch zu zeichnen sind
    pub sights: Vec<Sight>,
}
static SERIAL: AtomicU32 = AtomicU32::new(1);
static CONTROLS: Mutex<BTreeMap<u64, Control>> = Mutex::new(BTreeMap::new());
pub fn with<R>(handle: u64, work: impl FnOnce(&mut Control) -> R) -> Option<R> {
    CONTROLS.lock().get_mut(&handle).map(work)
}

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetClassNameW(window: u64, buffer: *mut u16, size: i32) -> i32;
    fn GetMessageTime() -> u32;
    fn MessageBeep(kind: u32) -> i32;
}
fn put_u32(place: u64, value: u32) {
    if place != 0 {
        unsafe { (place as *mut u32).write_unaligned(value) };
    }
}

impl Control {
    unsafe fn new(handle: u64) -> Self {
        let (hosted, style) = (host::hosted(handle), host::style(handle));
        let mut name = [0; 32];
        let length = if hosted { 0 } else { GetClassNameW(handle, name.as_mut_ptr(), 32).max(0) as usize };
        let named = |wanted: &[u8]| wanted.len() == length && wanted.iter().zip(&name).all(|(&byte, &unit)| unit | 0x20 == u16::from(byte) | 0x20);
        let old = named(b"richedit20a") || named(b"richedit");
        let mut control = Control {
            document: Document::new(look_of(GetStockObject(17)), hosted || named(b"richedit50w")), wide_text: !old, multi: style & MULTILINE != 0,
            wrap: style & MULTILINE != 0 && style & (HORIZONTAL | AUTO_WIDTH) == 0, options: style & OPTIONS, bars: style & (HORIZONTAL | VERTICAL),
            password: if style & PASSWORD != 0 { 0x2022 } else { 0 }, plain: false, auto_url: false, language: 0, rule: 0, jump: None, typography: 0,
            manner: 0, events: 0, limit: 32767,
            modified: false, anchor: 0, caret: 0, chosen: None, beyond: false, hidden: false, next: None, goal: None, caret_height: 0, clicked: None, grip: None, scroll: (0, 0),
            size: host::size(handle), rect: None, margins: (0, 0), background: None, zoom: (1, 1), dc: CreateCompatibleDC(0), font: GetStockObject(17),
            faces: BTreeMap::new(), frame: Frame::default(), asked: -1, wrap_at: None, paper: None,
            serial: SERIAL.fetch_add(1, Relaxed), field: 0, chosen_object: 0, frozen: 0, tab: 720, selection_flags: 0, last_span: 0, file: Vec::new(), saved: None, side: 0,
            grab: None, enlisted: false, fixed: style & 8 != 0, hosted, follow: (true, true), clear: false, text_color: None,
            callback: 0, objects: Vec::new(), sights: Vec::new(),
        };
        // Vorgaben, die Programme abfragen
        (control.language, control.manner) = if control.document.modern { (0x182, 0x8_0140) } else { (0x82, 0) };
        control.align(style);
        control.arrange();
        control
    }
    /// ES_CENTER und ES_RIGHT gelten für den ersten Absatz, neue übernehmen es.
    fn align(&mut self, style: u32) {
        let align = match style & 3 { 1 => 3, 2 => 2, _ => return };
        self.side = align;
        self.document.reset(Piece::default(), Some(Para { align, ..Para::default() }));
    }
    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
    /// Ab jetzt nur noch lesen
    pub fn lock(&mut self) {
        self.options |= READONLY;
    }
    pub fn writable(&self) -> bool {
        self.options & READONLY == 0
    }
    fn select(&mut self, at: usize, keep: bool) {
        let base = self.pinned().0;
        self.choose(if keep { base } else { at }, at);
    }
    /// Anfang und Ende, die der Benutzer gewählt hat
    fn pinned(&self) -> (usize, usize) {
        self.chosen.filter(|chosen| chosen.0 == (self.anchor, self.caret)).map_or((self.anchor, self.caret), |chosen| chosen.1)
    }
    pub fn choose(&mut self, from: usize, to: usize) {
        let length = self.document.len();
        let (from, to) = (from.min(length), to.min(length));
        if from == to {
            (self.anchor, self.caret) = (self.document.stop(to), self.document.stop(to));
        } else {
            let range = self.document.span(from.min(to)..from.max(to));
            (self.anchor, self.caret) = if from < to { (range.start, range.end) } else { (range.end, range.start) };
        }
        self.chosen = Some(((self.anchor, self.caret), (from, to)));
        // Die alten Klassen nehmen neben einer Tabelle ganze Absätze, auch den letzten.
        let end = self.anchor.max(self.caret);
        self.beyond = !self.document.modern && from != to && end == length && self.document.depth_at(from.min(to)) > 0 && self.document.depth_at(length) == 0;
        (self.next, self.goal, self.document.apart) = (None, None, true);
    }
    /// Auswahl, wie Programme sie sehen: mit dem Ende des letzten Absatzes
    pub fn seen(&self) -> Range<usize> {
        let range = self.selection();
        range.start..range.end + usize::from(self.beyond && range.end == self.document.len())
    }
    /// Anfang und Ende für das Rückgängigmachen, hinter dem Text heißt samt dem letzten Absatzende
    fn marks(&self) -> (usize, usize) {
        let more = |at: usize, other: usize| at + usize::from(self.beyond && at == self.document.len() && at >= other);
        if self.caret >= self.anchor { (self.anchor, more(self.caret, self.anchor)) } else { (more(self.anchor, self.caret), self.caret) }
    }
    /// Das Ende des letzten gewählten Absatzes bleibt beim Tippen stehen.
    fn spare_end(&mut self) {
        let range = self.selection();
        if !self.beyond && !range.is_empty() && self.document.text()[range.end - 1] == END
            && self.document.paras()[self.document.para_at(range.end - 1)].table.is_none() {
            (self.anchor, self.caret) = (range.start, range.end - 1);
        }
    }
    /// Aussehen für neuen Text
    pub fn mark(&mut self) -> u32 {
        let selection = self.selection();
        let mark = self.next.unwrap_or_else(|| match selection.is_empty() {
            true => self.document.mark_at(selection.start),
            false => self.document.marks()[selection.start],
        });
        let look = self.document.look(mark);
        if look.effects & LINK == 0 && look.picture == 0 {
            return mark;
        }
        let look = Look { effects: look.effects & !LINK, picture: 0, ..look.clone() };
        self.document.intern(look)
    }
    /// Ein Feld mit einer Zeile behält nur die erste.
    pub fn fit(&self, mut text: Vec<u16>) -> Vec<u16> {
        if !self.multi {
            let end = text.iter().position(|&unit| unit == END || unit == BREAK).unwrap_or(text.len());
            text.truncate(end);
        }
        text
    }
    /// Text statt der Auswahl. Mehr als erlaubt passt nicht hinein.
    pub fn insert(&mut self, mut new: Piece, kind: Kind, keep_undo: bool) -> Range<usize> {
        if !new.text.is_empty() {
            self.leave_row();
        }
        let old = self.selection();
        let room = self.limit.max(self.document.len()).saturating_sub(self.document.len() - old.len());
        if new.text.len() > room {
            let cut = if room > 0 && new.text[room - 1] & 0xfc00 == 0xd800 { room - 1 } else { room };
            new.text.truncate(cut);
            new.marks.truncate(cut);
            new.paras.truncate(new.text.iter().filter(|&&unit| ends(unit)).count());
        }
        self.document.adapt(&old, &mut new);
        let range = old.start..old.start + new.text.len();
        let kept = self.document.keep(&old, new.paras.last().is_none_or(|para| para.table.is_none()) || new.text.last() != Some(&END));
        new.text.extend(kept.text);
        new.marks.extend(kept.marks);
        new.paras.extend(kept.paras);
        self.document.replace(old, new, kind, self.marks());
        if !keep_undo {
            self.document.forget();
        }
        let place = if range.is_empty() { range.end } else { self.document.place(range.end) };
        (self.anchor, self.caret, self.next, self.goal, self.modified, self.beyond) = (place, place, None, None, true, false);
        range
    }
    /// Hinter dem Ende einer Zeile steht nie Text. Was dort geschrieben wird, kommt dahinter.
    fn leave_row(&mut self) {
        if self.selection().is_empty() {
            let place = self.document.place(self.caret);
            (self.anchor, self.caret) = (place, place);
        }
    }
    pub fn insert_text(&mut self, text: Vec<u16>, kind: Kind, keep_undo: bool) -> Range<usize> {
        if !text.is_empty() {
            self.leave_row();
        }
        let (text, mark) = (self.fit(text), self.mark());
        let piece = self.document.plain(text, mark, self.selection().start);
        self.insert(piece, kind, keep_undo)
    }
    /// Steht die Stelle mitten in geschütztem Text?
    pub fn is_guarded(&self, at: usize) -> bool {
        self.events & TELL_PROTECTED == 0 && at > 0 && at < self.document.len() && self.is_protected(at - 1..at) && self.is_protected(at..at + 1)
    }
    pub fn is_protected(&self, range: Range<usize>) -> bool {
        self.document.marks()[range].iter().any(|&mark| self.document.look(mark).effects & PROTECTED != 0)
    }
    /// Alles ersetzen, ohne Rückgängig
    pub fn load(&mut self, text: Vec<u16>) {
        let (text, normal) = (self.fit(text), self.document.normal);
        let para = Para { align: self.side, ..Para::default() };
        let count = text.iter().filter(|&&unit| unit == END).count();
        let piece = Piece { marks: vec![normal; text.len()], paras: vec![para.clone(); count], text };
        self.document.reset(piece, Some(para));
        self.start_over();
    }
    fn start_over(&mut self) {
        (self.scroll, self.modified) = ((0, 0), false);
        self.choose(0, 0);
    }
    /// RTF statt allem oder statt der Auswahl
    pub fn load_rtf(&mut self, data: &[u8], selection: bool) -> bool {
        let Some((mut piece, mut last)) = rtf::read(&mut self.document, data) else { return false };
        if self.plain || !self.multi {
            piece.text.iter_mut().for_each(|unit| *unit = match *unit { PICTURE => 32, CELL => 9, other => other });
            let text = piece.text;
            if selection { self.insert_text(text, Kind::Other, true); } else { self.load(text) }
            return true;
        }
        if selection {
            self.insert(piece, Kind::Paste, true);
            return true;
        }
        // Das letzte \par beendet den letzten Absatz, es beginnt keinen neuen.
        if piece.text.last() == Some(&END) && piece.paras.last().is_some_and(|para| para.table.is_none()) {
            piece.text.pop();
            piece.marks.pop();
            last = piece.paras.pop().unwrap_or(last);
        }
        self.document.reset(piece, Some(last));
        self.start_over();
        true
    }
    /// Rollt, bis die Schreibstelle zu sehen ist.
    pub fn reveal(&mut self) {
        let area = self.area();
        let (x, y, height) = self.place(self.caret);
        if !self.wrap && self.follow.0 {
            if x < area.left {
                self.scroll.0 = (self.scroll.0 - (area.left - x) - area.width() / 4).max(0);
            } else if x >= area.right {
                self.scroll.0 += x - area.right + 1 + area.width() / 4;
            }
        }
        if self.multi && self.follow.1 {
            if y < area.top || height >= area.height() {
                self.scroll.1 = (self.scroll.1 - (area.top - y)).max(0);
            } else if y + height > area.bottom {
                self.scroll.1 += y + height - area.bottom;
            }
        }
    }
    pub fn far(&self) -> (i32, i32) {
        let area = self.area();
        let wide = if self.wrap { 0 } else { (self.frame.wide.saturating_add(1) - area.width()).max(0) };
        (wide, if self.multi { (self.frame.height - area.height().max(0)).max(0) } else { 0 })
    }
    pub fn scroll_to(&mut self, x: i32, y: i32) {
        let far = self.far();
        self.scroll = (x.clamp(0, far.0), y.clamp(0, far.1));
    }
    /// Text zwischen zwei Stellen, -1 am Ende heißt bis zum Schluss.
    pub fn range(&self, [from, to]: [i32; 2]) -> Range<usize> {
        let length = self.document.len();
        let end = if to < 0 { length } else { (to as usize).min(length) };
        (from.max(0) as usize).min(end)..end
    }
    fn set_selection(&mut self, [from, to]: [i32; 2]) {
        let range = self.range([from, to]);
        if from < 0 {
            self.select(if to < 0 { self.document.len() } else { self.caret }, false);
        } else if to >= 0 && to < from {
            self.choose(from as usize, to as usize);
        } else {
            self.choose(range.start, range.end);
            self.beyond |= to < 0 || to as usize > self.document.len();
        }
    }
    /// Hier steht die Schreibmarke für den Benutzer.
    pub fn standing(&self, shift: bool) -> usize {
        if shift { self.pinned().1 } else { self.caret }
    }
    pub fn key(&mut self, key: u64, shift: bool, control: bool) -> bool {
        // Beim Erweitern zählt, wo der Benutzer steht, nicht, bis wohin die Auswahl gewachsen ist.
        let at = self.standing(shift);
        let place = self.line_at(at);
        let whole = !self.document.modern && self.document.paras()[place.0].depth > 0;
        match key {
            0x25 if self.beyond => self.select(if shift { self.document.len() } else { self.selection().start }, shift),
            0x25 | 0x27 => {
                let (forward, selection) = (key == 0x27, self.selection());
                let to = match (control, selection.is_empty() || shift) {
                    (true, _) => self.jump.take().unwrap_or_else(|| self.document.word(at, forward)),
                    // Die Auswahl darf auch zwischen zwei Zeilen enden.
                    (_, true) if forward && shift && self.document.text().get(at) == Some(&END) => at + 1,
                    (_, true) => self.document.next(at, forward),
                    // Ohne Umschalttaste springt es an das Ende der Auswahl.
                    _ => if forward { selection.end } else { selection.start },
                };
                let last = forward && shift && at == self.document.len();
                self.select(to, shift);
                self.beyond |= last;
            }
            // Bei den alten Klassen ist die Zeile einer Tabelle eine Zeile.
            0x24 => self.select(if control { 0 } else if whole { self.row_range(place).start } else { self.line_range(place).start }, shift),
            0x23 => {
                let end = if control { self.document.len() } else if whole { self.row_range(place).end } else { self.line_end(place) };
                // Mit der Umschalttaste kommt das Ende des Absatzes mit.
                let more = shift && (end == self.document.len() || ends(self.document.text()[end]));
                self.select(end + usize::from(more), shift);
                self.beyond |= more && end == self.document.len();
            }
            0x26 | 0x28 if control => {
                // Absatzweise
                let start = self.document.para_range(place.0).start;
                let to = match key {
                    0x26 if at > start => start,
                    0x26 => self.document.para_range(place.0.saturating_sub(1)).start,
                    _ => (self.document.para_range(place.0).end + 1).min(self.document.len()),
                };
                self.select(to, shift);
            }
            0x21 | 0x22 | 0x26 | 0x28 if self.multi => {
                let goal = self.goal.unwrap_or(self.place(at).0 - self.corner().0);
                let target = match key {
                    0x26 | 0x28 => self.line_beside(place, key == 0x28, goal).unwrap_or(place),
                    _ => {
                        let (page, y) = (self.area().height().max(1), self.place(at).1);
                        let to = self.index_at(0, if key == 0x21 { y - page } else { y + page });
                        self.scroll_to(self.scroll.0, if key == 0x21 { self.scroll.1 - page } else { self.scroll.1.saturating_add(page) });
                        self.line_at(to)
                    }
                };
                let to = self.index_in(target, goal);
                let last = shift && key == 0x28 && target == place;
                self.select(if last { self.document.len() } else { to }, shift);
                self.beyond |= last;
                self.goal = Some(goal);
            }
            _ => return false,
        }
        true
    }
    /// Aussehen am Cursor oder in der Auswahl, dazu was darin nicht einheitlich ist
    fn look(&self) -> (&Look, u32) {
        let selection = self.selection();
        if selection.is_empty() {
            return (self.document.look(self.next.unwrap_or(self.document.mark_at(selection.start))), 0);
        }
        let marks = &self.document.marks()[selection];
        let (first, mut before, mut differs) = (self.document.look(marks[0]), marks[0], 0);
        for &mark in marks {
            if mark != before {
                differs |= first.difference(self.document.look(mark));
                before = mark;
            }
        }
        (first, differs)
    }
    fn set_look(&mut self, which: u64, format: &CharFormat) {
        if which & 4 != 0 || self.plain && which != 0 {
            let selection = (self.anchor, self.caret);
            self.document.restyle(0..self.document.len(), format, selection);
        }
        if which & 5 != 1 || self.plain {
            // Ohne Text soll auch der nächste so aussehen.
            let look = self.document.look(self.document.normal).apply(format);
            self.document.normal = self.document.intern(look);
            self.next = self.next.filter(|_| self.document.len() > 0);
        }
        if which & 1 != 0 && which & 4 == 0 && !self.plain {
            let mut range = self.selection();
            if range.is_empty() && which & 2 != 0 && range.start < self.document.len() && self.document.class(range.start) == 0 {
                let start = (0..range.start).rev().find(|&i| self.document.class(i) != 0).map_or(0, |i| i + 1);
                range = start..(range.start..self.document.len()).find(|&i| self.document.class(i) != 0).unwrap_or(self.document.len());
            }
            if range.is_empty() {
                let look = self.look().0.apply(format);
                self.next = Some(self.document.intern(look));
            } else {
                let selection = (self.anchor, self.caret);
                self.document.restyle(range, format, selection);
            }
        }
    }
    pub fn data(&self, selection: bool, as_rtf: bool) -> Vec<u8> {
        self.data_with(selection, as_rtf, true)
    }
    fn data_with(&self, selection: bool, as_rtf: bool, objects: bool) -> Vec<u8> {
        let range = if selection { self.selection() } else { 0..self.document.len() };
        if as_rtf {
            let last = self.document.paras().last().filter(|_| !selection);
            return rtf::write_with(&self.document, &self.document.extract(range), last, objects);
        }
        utf8(from_utf16(&with_line_feeds(&self.document.shown(range, false)))).collect()
    }
}
impl Control {
    /// Ist genau ein Bild gewählt?
    pub fn chosen_picture(&self) -> Option<&Picture> {
        let selection = self.selection();
        self.document.picture(self.document.marks()[selection.clone()].first().copied()?).filter(|_| selection.len() == 1)
    }
    /// Zieht den Punkt unter der Maus. Ecken behalten das Verhältnis der Seiten.
    fn pull(&mut self, x: i32, y: i32) -> Option<()> {
        let grip = self.grip.as_mut()?;
        let ((column, line), from) = (GRIPS[grip.number], grip.from);
        let least = 8;
        let side = |part: i32, low: i32, high: i32, at: i32| match part { 0 => high - at, 2 => at - low, _ => high - low }.clamp(least, 1 << 14);
        let (mut wide, mut high) = (side(column, from.left, from.right, x), side(line, from.top, from.bottom, y));
        if column != 1 && line != 1 {
            let (w, h) = (i64::from(from.width().max(1)), i64::from(from.height().max(1)));
            if i64::from(wide) * h > i64::from(high) * w {
                high = (i64::from(wide) * h / w).clamp(least.into(), 1 << 14) as i32;
            } else {
                wide = (i64::from(high) * w / h).clamp(least.into(), 1 << 14) as i32;
            }
        }
        grip.now = Rect::sized(if column == 0 { from.right - wide } else { from.left }, if line == 0 { from.bottom - high } else { from.top }, wide, high);
        Some(())
    }
    /// Gibt dem gewählten Bild eine neue Größe in Twips.
    fn resize_picture(&mut self, size: (i32, i32)) -> Option<Range<usize>> {
        let range = self.selection();
        let picture = Picture { size: (size.0.clamp(15, FAR), size.1.clamp(15, FAR)), ..self.chosen_picture()?.clone() };
        let look = self.document.look(self.document.marks()[range.start]).clone();
        let mark = self.document.add_picture(picture, &look);
        self.document.apart = true;
        self.document.replace(range.clone(), Piece { text: vec![PICTURE], marks: vec![mark], paras: Vec::new() }, Kind::Other, (self.anchor, self.caret));
        self.document.apart = true;
        self.modified = true;
        Some(range)
    }
    pub fn insert_picture(&mut self, picture: Picture) -> Range<usize> {
        let look = self.document.look(self.document.normal).clone();
        let mark = self.mark();
        let look = if self.document.len() > 0 { self.document.look(mark).clone() } else { look };
        let mark = self.document.add_picture(picture, &look);
        self.insert(Piece { text: vec![PICTURE], marks: vec![mark], paras: Vec::new() }, Kind::Paste, true)
    }
    /// Zur nächsten oder vorigen Zelle. Hinter der letzten entsteht eine neue Zeile.
    fn next_cell(&mut self, back: bool) -> Option<Option<Range<usize>>> {
        let para = self.document.para_at(self.caret);
        let (cells, end) = self.document.cells(para)?;
        let level = self.document.paras()[end].depth;
        let cell = cells.iter().position(|cell| self.caret <= cell.end)?;
        let mut text = None;
        let target = if back && cell > 0 {
            cells[cell - 1].clone()
        } else if back {
            // Die Zeile darüber, wenn es eine gibt
            let above = row_start(self.document.paras(), para, level).checked_sub(1).filter(|&above| self.document.paras()[above].depth == level)?;
            self.document.paras()[above].table.as_ref()?;
            self.document.cells(above)?.0.pop()?
        } else if let Some(next) = cells.get(cell + 1) {
            next.clone()
        } else {
            if self.document.paras()[end + 1].depth < level {
                if !self.writable() {
                    return None;
                }
                let at = self.document.para_range(end + 1).start;
                let mark = self.document.marks()[at - 1];
                self.document.apart = true;
                let row = self.empty_rows(self.document.paras()[end].table.clone()?, cells.len(), 1, mark, level);
                let count = row.text.len();
                self.document.replace(at..at, row, Kind::Other, (self.anchor, self.caret));
                self.modified = true;
                text = Some(at..at + count);
            }
            // Die nächste Zeile. Ihr erster Absatz kann tiefer stehen.
            self.document.cells(row_end(self.document.paras(), end + 1, level)?)?.0.first()?.clone()
        };
        self.select(target.start, false);
        self.select(target.end, true);
        Some(text)
    }
    /// Leere Zeilen einer Tabelle (EM_INSERTTABLE), in einer Zelle eine Tabelle darin. Die Schreibmarke steht danach dahinter.
    fn insert_table(&mut self, row: Row, count: usize, at: Option<usize>) -> Option<Range<usize>> {
        let target = self.document.stop(at.unwrap_or(self.selection().start));
        if self.document.depth_at(target) >= DEEPEST_TABLE {
            return None;
        }
        if at.is_some() {
            self.choose(target, target);
        }
        let (mark, cells) = (self.mark(), row.cells.len());
        Some(self.insert(empty_rows(Arc::new(row), cells, count, mark, 1), Kind::Other, true))
    }
    /// Leere Zeilen, so wie das Feld sie speichert
    fn empty_rows(&self, row: Arc<Row>, cells: usize, count: usize, mark: u32, level: u8) -> Piece {
        let mut piece = empty_rows(row, cells, count, mark, level);
        if self.document.modern {
            piece.dress(level - 1);
        }
        piece
    }
    /// Entfernen vor einer Tabelle zieht den Text davor in ihre erste Zelle.
    fn merge_down(&mut self, kind: Kind, para: usize, at: usize) -> Option<Range<usize>> {
        let whole = self.document.para_range(para);
        let next = self.document.paras().get(para + 1)?;
        if kind != Kind::Delete || self.caret != at || at != whole.end || !next.opens || self.document.closes(para) {
            return None;
        }
        let mut target = para + 1;
        while self.document.paras()[target].opens {
            target += 1;
        }
        let place = self.document.para_range(target).start;
        let mut piece = self.document.piece(whole.end + 1..place);
        let text = self.document.piece(whole.clone());
        piece.text.extend(text.text);
        piece.marks.extend(text.marks);
        let before = (self.anchor, self.caret);
        self.document.apart = true;
        self.document.replace(whole.start..place, piece, kind, before);
        self.document.apart = true;
        (self.anchor, self.caret, self.modified) = (place - 1, place - 1, true);
        Some(whole.start..place - 1)
    }
    /// Macht die Eingabetaste hier etwas anderes als einen neuen Absatz? Vor einer Tabelle ganz am Anfang käme sonst nie Text,
    /// und die alten Klassen fügen in Tabellen immer eine Zeile ein.
    fn breaks_row(&self) -> bool {
        let (range, para) = (self.selection(), &self.document.paras()[self.document.para_at(self.selection().start)]);
        if self.document.modern {
            range.is_empty() && para.depth > 0 && (range.start == self.document.stop(0) || para.table.is_some())
        } else {
            para.depth > 0 || self.document.row_in(&range).is_some()
        }
    }
    fn break_row(&mut self) -> Option<Range<usize>> {
        let (mark, before, para) = (self.mark(), (self.anchor, self.caret), self.document.para_at(self.caret));
        let (range, behind) = (self.selection(), self.document.paras()[para].table.clone());
        let whole = self.document.row_in(&range);
        if let Some((row, level)) = whole.map_or(behind, |row| self.document.paras()[row].table.clone())
            .map(|row| (row, self.document.paras()[whole.unwrap_or(para)].depth)).filter(|_| self.document.modern || whole.is_some()) {
            // Hinter einer Zeile kommt eine leere dazu, statt ganzer Zeilen auch.
            let at = if range.is_empty() { self.document.para_range(para).end + 1 } else { range.start };
            let count = self.document.cells(whole.unwrap_or(para))?.0.len();
            let piece = self.empty_rows(row, count, 1, mark, level);
            let length = piece.text.len();
            self.document.apart = true;
            self.document.replace(at..at + range.len(), piece, Kind::Other, before);
            self.document.apart = true;
            let place = self.document.place(at);
            (self.anchor, self.caret, self.modified) = (place, place, true);
            return Some(at..at + length);
        }
        let first = row_start(self.document.paras(), para, 1);
        let start = if self.document.modern { 0 } else { self.document.para_range(first).start };
        let above = first.checked_sub(1).map(|above| self.document.paras()[above].depth);
        let (at, piece, caret) = if self.document.modern || self.caret == start && above == Some(0) {
            (start, Piece { text: vec![END], marks: vec![mark], paras: vec![Para::default()] }, if self.document.modern { 0 } else { start + 1 })
        } else {
            let (cells, end) = self.document.cells(para)?;
            let at = if self.caret == start { start } else { self.document.para_range(end).end + 1 };
            (at, self.empty_rows(self.document.paras()[end].table.clone()?, cells.len(), 1, mark, 1), at)
        };
        let count = piece.text.len();
        self.document.apart = true;
        self.document.replace(at..at, piece, Kind::Other, before);
        self.document.apart = true;
        (self.anchor, self.caret, self.modified) = (caret, caret, true);
        Some(at..at + count)
    }
    /// Zeile, die ein Programm meint, als ihr letzter Absatz. `edge`: Es muss ihr Anfang oder Ende sein.
    fn asked_row(&self, place: i32, edge: bool) -> Option<usize> {
        let at = usize::try_from(place).unwrap_or(self.selection().start);
        if at > self.document.len() {
            return None;
        }
        let (para, paras) = (self.document.para_at(at), self.document.paras());
        let level = paras[para].depth;
        row_end(paras, para, level).filter(|_| level > 0 && (!edge || paras[para].opens || paras[para].table.is_some()))
    }
    /// Gibt Zeilen einen neuen Aufbau (EM_SETTABLEPARMS). Eine Zelle darf dazukommen oder wegfallen.
    fn change_table(&mut self, table: &Table) -> Option<Range<usize>> {
        let mut end = self.asked_row(table.place, false)?;
        let (level, before) = (self.document.paras()[end].depth, (self.anchor, self.caret));
        let first = self.document.para_range(row_start(self.document.paras(), end, level)).start;
        let mut piece = Piece::default();
        let mut last = first;
        // Wo die Schreibmarke danach steht
        let mut moved = before;
        // 0 und alles ab 128 heißt bis zum Ende der Tabelle.
        for _ in 0..if (1..128).contains(&table.count) { table.count } else { usize::MAX } {
            let (cells, _) = self.document.cells(end)?;
            let place = self.document.para_range(end).end;
            let mut part = self.document.piece(last..place + 1);
            let wanted = table.row.cells.len();
            if wanted.abs_diff(cells.len()) > 1 || table.cell > cells.len() || wanted < cells.len() && table.cell == cells.len() {
                return None;
            }
            if wanted > cells.len() {
                // Hinter der letzten Zelle kommt noch das Zeichen für das Ende der Zeile.
                let at = cells.get(table.cell).map_or(place - 1, |cell| cell.start) - last;
                let shift = |old: usize, now: &mut usize| if old >= last + at { *now += 1 };
                shift(before.0, &mut moved.0);
                shift(before.1, &mut moved.1);
                let count = part.text[..at].iter().filter(|&&unit| ends(unit)).count();
                part.text.insert(at, CELL);
                part.marks.insert(at, self.document.marks()[place]);
                part.paras.insert(count, Para { depth: level, ..Para::default() });
            } else if wanted < cells.len() {
                let gone = cells[table.cell].start - last..cells[table.cell].end + 1 - last;
                let shift = |old: usize, now: &mut usize| *now -= old.clamp(last + gone.start, last + gone.end) - last - gone.start;
                shift(before.0, &mut moved.0);
                shift(before.1, &mut moved.1);
                let count = |range: Range<usize>| part.text[range].iter().filter(|&&unit| ends(unit)).count();
                let paras = count(0..gone.start)..count(0..gone.end);
                part.text.drain(gone.clone());
                part.marks.drain(gone);
                part.paras.drain(paras);
            }
            part.paras.last_mut()?.table = Some(Arc::new(table.row.clone()));
            piece.text.extend(part.text);
            piece.marks.extend(part.marks);
            piece.paras.extend(part.paras);
            last = place + 1;
            match row_end(self.document.paras(), end + 1, level) {
                Some(next) => end = next,
                None => break,
            }
        }
        self.document.apart = true;
        let count = piece.text.len();
        self.document.replace(first..last, piece, Kind::Other, before);
        self.document.apart = true;
        self.modified = true;
        self.choose(moved.0, moved.1);
        Some(first..first + count)
    }
}
/// Leere Zeilen auf einer Stufe
fn empty_rows(row: Arc<Row>, cells: usize, count: usize, mark: u32, level: u8) -> Piece {
    let text: Vec<u16> = (0..count).flat_map(|_| core::iter::repeat_n(CELL, cells).chain([END])).collect();
    let cell = Para { depth: level, ..Para::default() };
    let paras = text.iter().map(|&unit| Para { table: (unit == END).then(|| row.clone()), ..cell.clone() }).collect();
    Piece { marks: vec![mark; text.len()], text, paras }
}
impl Drop for Control {
    fn drop(&mut self) {
        unsafe {
            self.paper = None;
            self.drop_faces();
            DeleteDC(self.dc);
        }
    }
}

/// Aussehen, das einer Schrift von Windows entspricht
unsafe fn look_of(font: u64) -> Look {
    let mut data = [0u8; 92];
    GetObjectW(font, 92, data.as_mut_ptr());
    let number = |at: usize| i32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
    let mut name = [0; 32];
    name.iter_mut().take(31).zip(data[28..].chunks(2)).for_each(|(to, unit)| *to = u16::from_le_bytes([unit[0], unit[1]]));
    let weight = if number(16) == 0 { 400 } else { number(16).clamp(1, 1000) as u16 };
    let effects = [(BOLD, weight >= 600), (ITALIC, data[20] != 0), (UNDERLINE, data[21] != 0), (STRIKE, data[22] != 0)];
    Look { effects: effects.into_iter().filter(|(_, on)| *on).fold(AUTO_COLOR | AUTO_BACK, |all, (bit, _)| all | bit),
        height: number(0).saturating_abs().clamp(1, LARGEST / 15) * 15, picture: 0, offset: 0, color: 0, back: 0, weight, charset: data[23], pitch: data[27], name,
        line: 0, animation: 0, language: 0, kerning: 0, spacing: 0 }
}

/// Meldung an das Fenster darüber. `rest` steht hinter dem Kopf (NMHDR), `richedit.h` packt auf 4 Bytes.
pub unsafe fn notify(handle: u64, code: u32, rest: &[u32]) -> i64 {
    let hosted = host::hosted(handle);
    let (window, number) = if hosted { (0, 0) } else { (handle, GetWindowLongPtrW(handle, -12) as u32) };
    let mut data = [0u32; 14];
    let head = if size_of::<nt::Word>() == 8 {
        (data[0], data[1], data[2], data[4]) = (window as u32, (window >> 32) as u32, number, code);
        6
    } else {
        (data[0], data[1], data[2]) = (window as u32, number, code);
        3
    };
    data[head..head + rest.len()].copy_from_slice(rest);
    // Der Kopf enthält Zeiger, die sollen an einer geraden Stelle liegen.
    #[repr(align(8))]
    struct Aligned([u32; 14]);
    let mut data = Aligned(data);
    if hosted {
        return host::tell(handle, code, data.0.as_mut_ptr() as u64);
    }
    SendMessageW(GetParent(handle), 0x4e, number.into(), data.0.as_mut_ptr() as i64)
}
/// Nachricht als MSGFILTER, ENLINK und ENPROTECTED sie enthalten
fn packed(message: u32, first: u64, second: i64, range: Range<usize>) -> Vec<u32> {
    [&filtered(message, first, second)[..], &[range.start as u32, range.end as u32]].concat()
}
/// Der Anfang davon, MSGFILTER
fn filtered(message: u32, first: u64, second: i64) -> Vec<u32> {
    match size_of::<nt::Word>() {
        8 => [message, first as u32, (first >> 32) as u32, second as u32, (second >> 32) as u32].to_vec(),
        _ => [message, first as u32, second as u32].to_vec(),
    }
}
pub unsafe fn command(handle: u64, code: u64) {
    if host::hosted(handle) {
        // CHANGENOTIFY: Der Text ist anders.
        host::tell(handle, code as u32, if code == 0x300 { &[1u64, 0] as *const u64 as u64 } else { 0 });
        return;
    }
    SendMessageW(GetParent(handle), 0x111, GetWindowLongPtrW(handle, -12) as u64 & 0xffff | code << 16, handle as i64);
}
/// Darf der Benutzer hier schreiben? Bei geschütztem Text entscheidet das Programm.
pub unsafe fn may_change(handle: u64, range: Option<Range<usize>>, (message, first, second): (u32, u64, i64)) -> bool {
    let state = with(handle, |control| {
        let range = range.unwrap_or(control.selection());
        (control.writable(), control.is_protected(range.clone()), control.events & TELL_PROTECTED != 0, range)
    });
    let Some((writable, protected, ask, range)) = state else { return false };
    let fine = writable && (!protected || ask && notify(handle, 0x704, &packed(message, first, second, range)) == 0);
    if !fine && writable && host::may_beep(handle) {
        MessageBeep(0);
    }
    fine
}

/// Was sich geändert hat
struct Change {
    /// Ein neuer Bereich im Text
    text: Option<Range<usize>>,
    reveal: bool,
    before: (usize, usize),
}
/// Bricht neu um, zeichnet und meldet. Danach kann es das Feld nicht mehr geben.
unsafe fn settle(handle: u64, change: Change) {
    // Ohne Fokus bleibt die Ansicht stehen, außer die Auswahl ist immer zu sehen.
    let follows = host::hosted(handle) || focused(handle);
    let news = with(handle, |control| {
        if let Some(range) = &change.text {
            if control.auto_url {
                control.document.find_links(range.start.min(control.document.len())..range.end.min(control.document.len()));
            }
        }
        control.arrange();
        let length = control.document.len();
        (control.anchor, control.caret) = (control.anchor.min(length), control.caret.min(length));
        if change.reveal && (follows || control.options & SHOW_SELECTION != 0) {
            control.reveal();
        }
        control.scroll_to(control.scroll.0, control.scroll.1);
        let asked = core::mem::replace(&mut control.asked, control.frame.height);
        (control.events, (control.anchor, control.caret) != change.before, control.seen(), control.frame.height, asked != control.frame.height, control.frozen > 0)
    });
    let Some((events, moved, selection, height, resized, frozen)) = news else { return };
    ole::after(handle, moved || change.text.is_some());
    let kind = with(handle, |control| ole::selection_kind(control)).unwrap_or(0);
    let place = [selection.start as u32, selection.end as u32, kind];
    if host::hosted(handle) {
        // Hier fragt das Programm erst beim Zeichnen nach (EN_UPDATE), und die Auswahl kommt vor dem Text.
        if !frozen {
            set_caret(handle);
            show_bars(handle);
            host::changed(handle, change.text.is_none());
        }
        if moved && events & TELL_SELECTION != 0 {
            notify(handle, 0x702, &place);
        }
        if change.text.is_some() && events & TELL_CHANGE != 0 {
            command(handle, 0x300);
        }
        if resized && events & TELL_SIZE != 0 {
            ask_size(handle, height);
        }
        return;
    }
    if !frozen {
        show_bars(handle);
        set_caret(handle);
        repaint(handle);
    }
    if change.text.is_some() {
        command(handle, 0x400);
        if events & TELL_CHANGE != 0 {
            command(handle, 0x300);
        }
    }
    if resized && events & TELL_SIZE != 0 {
        ask_size(handle, height);
    }
    if moved && events & TELL_SELECTION != 0 {
        notify(handle, 0x702, &place);
    }
}
/// Gewünschte Größe (EN_REQUESTRESIZE)
unsafe fn ask_size(handle: u64, height: i32) {
    if host::hosted(handle) {
        let area = host::size(handle);
        notify(handle, 0x701, &[area.left as u32, area.top as u32, area.right as u32, area.top.saturating_add(height) as u32]);
        return;
    }
    let mut place = Rect::default();
    GetWindowRect(handle, &mut place);
    let mut corner = Point { x: place.left, y: place.top };
    ScreenToClient(GetParent(handle), &mut corner);
    let border = place.height() - size(handle).bottom + 6;
    let place = Rect::sized(corner.x, corner.y, place.width(), height.saturating_add(border));
    notify(handle, 0x701, &[place.left as u32, place.top as u32, place.right as u32, place.bottom as u32]);
}
pub unsafe fn show_bars(handle: u64) {
    if host::hosted(handle) {
        return host::show_bars(handle);
    }
    let state = with(handle, |control| (control.bars, control.multi, control.options, control.area(), control.scroll, control.frame.height, control.frame.wide));
    let Some((bars, true, options, area, scroll, height, wide)) = state else { return };
    let mask = 7 | if options & KEEP_BARS != 0 { 8 } else { 0 };
    for (bit, bar, max, page, position) in [(HORIZONTAL, 0, wide, area.width(), scroll.0), (VERTICAL, 1, height - 1, area.height(), scroll.1)] {
        if bars & bit != 0 {
            SetScrollInfo(handle, bar, &Scroll { size: 28, mask, min: 0, max: max.max(0), page: page.max(1) as u32, position, track: 0 }, 1);
        }
    }
}
pub unsafe fn set_caret(handle: u64) {
    if !focused(handle) {
        return;
    }
    if host::hosted(handle) {
        return host::show_caret(handle);
    }
    let Some(((x, y, height), old)) = with(handle, |control| {
        let place = control.place(control.caret);
        (place, core::mem::replace(&mut control.caret_height, place.2))
    }) else { return };
    if old != height {
        CreateCaret(handle, 0, 1, height);
        ShowCaret(handle);
    }
    SetCaretPos(x, y);
}
/// Ändert etwas und meldet es. `None`: Es war nichts zu tun.
pub unsafe fn act(handle: u64, reveal: bool, work: impl FnOnce(&mut Control) -> Option<Option<Range<usize>>>) -> bool {
    let done = with(handle, |control| {
        let before = (control.anchor, control.caret);
        work(control).map(|text| Change { text, reveal, before })
    });
    let Some(Some(change)) = done else { return false };
    settle(handle, change);
    true
}

/// `purpose`: 1 kopieren, 2 ausschneiden
unsafe fn copy(handle: u64, purpose: u32) -> bool {
    if let Some((text, rtf, picture)) = ole::own_data(handle, purpose) {
        return clipboard::put(handle, &text, rtf, picture);
    }
    if let Some(range) = with(handle, |control| control.selection()) {
        ole::render(handle, Some(range));
    }
    let data = with(handle, |control| {
        let selection = control.selection();
        // Aus einem Kennwortfeld kommt nichts heraus.
        (!selection.is_empty() && control.password == 0).then(|| (with_line_feeds(&control.document.shown(selection, false)), (!control.plain).then(|| control.data(true, true)),
            control.chosen_picture().filter(|picture| picture.kind == PictureKind::Dib && picture.object.is_none()).map(|picture| picture.data.to_vec())))
    });
    match data {
        Some(Some((text, rtf, picture))) => clipboard::put(host::window(handle), &text, rtf, picture),
        _ => false,
    }
}
pub unsafe fn paste(handle: u64, format: u64, origin: (u32, u64, i64)) {
    let Ok(format) = ole::accept(handle, format, true) else { return };
    if !may_change(handle, None, origin) {
        return;
    }
    let (rtf_format, window) = (clipboard::rtf(), host::window(handle));
    let wants = |other: u32| format == 0 || format == other.into();
    let rich = with(handle, |control| !control.plain && control.multi).unwrap_or(false);
    if rich && wants(rtf_format) {
        if let Some(data) = clipboard::get(window, rtf_format) {
            if act(handle, true, |control| {
                let start = control.selection().start;
                control.load_rtf(&data, true).then(|| Some(start..control.caret))
            }) {
                return;
            }
        }
    }
    // Kommt Text mit, zählt der. Tabellen aus anderen Programmen liegen oft zusätzlich als Bild da.
    let has_text = IsClipboardFormatAvailable(clipboard::UNICODE) != 0;
    if rich && wants(clipboard::DIB) && (format != 0 || !has_text) {
        if let Some(data) = clipboard::get(window, clipboard::DIB) {
            if act(handle, true, |control| {
                let picture = Picture::new(PictureKind::Dib, data, (0, 0), control.document.room());
                (!picture.pixels.is_empty()).then(|| Some(control.insert_picture(picture)))
            }) {
                return;
            }
        }
    }
    if wants(clipboard::UNICODE) || wants(clipboard::TEXT) {
        if let Some(text) = clipboard::get_text(window) {
            act(handle, true, |control| Some(Some(control.insert_text(normalize(text), Kind::Paste, true))));
        }
    }
}
unsafe fn delete(handle: u64, kind: Kind, extend: impl FnOnce(&Control) -> usize, origin: (u32, u64, i64)) {
    let range = with(handle, |control| {
        let selection = control.selection();
        if !selection.is_empty() { return selection }
        let to = extend(control);
        control.caret.min(to)..control.caret.max(to)
    });
    let Some(mut range) = range.filter(|range| !range.is_empty()) else {
        // Nur das letzte Ende war gewählt, und das bleibt.
        act(handle, true, |control| core::mem::take(&mut control.beyond).then_some(None));
        return;
    };
    let spare = |control: &Control| {
        let end = range.end - 1;
        range.len() > 1 && !control.beyond && !control.selection().is_empty() && control.document.text().get(end) == Some(&END)
            && control.document.para_range(control.document.para_at(range.start)).start != range.start
            && control.document.paras()[control.document.para_at(end)].table.is_none()
    };
    if (kind == Kind::Cut || matches!(origin, (0x100, 0x2e, _))) && with(handle, |control| spare(control)) == Some(true) {
        // Entfernen und Ausschneiden lassen den nächsten Absatz, wo er ist.
        range.end -= 1;
    }
    if may_change(handle, Some(range.clone()), origin) {
        act(handle, true, |control| {
            let before = control.marks();
            if control.selection().is_empty() && control.document.modern {
                let first = control.document.para_at(range.start);
                let edge = control.document.paras()[first..=control.document.para_at(range.end)].iter().any(|para| para.opens || para.table.is_some());
                if edge || control.document.text()[range.clone()].contains(&CELL) {
                    return control.merge_down(kind, first, range.start).map(Some);
                }
            }
            let range = range.start.min(control.document.len())..range.end.min(control.document.len());
            let kept = control.document.keep(&range, false);
            if kept.text == control.document.text()[range.clone()] {
                // Nur Ränder von Zellen, die bleiben stehen.
                control.select(range.start, false);
                return Some(None);
            }
            control.document.apart = true;
            control.document.replace(range.clone(), kept, kind, before);
            let place = control.document.place(range.start);
            control.choose(place, place);
            control.modified = true;
            Some(Some(range.start..range.start))
        });
    }
}
pub unsafe fn undo(handle: u64, redo: bool) -> bool {
    act(handle, true, |control| {
        let (anchor, caret) = control.document.step(redo)?;
        let length = control.document.len();
        (control.anchor, control.caret, control.next, control.modified) = (anchor.min(length), caret.min(length), None, true);
        control.beyond = anchor.max(caret) > length;
        Some(Some(0..control.document.len()))
    })
}
/// Schaltet fett, kursiv oder unterstrichen um.
unsafe fn toggle(handle: u64, bit: u32, origin: (u32, u64, i64)) {
    if with(handle, |control| control.plain) == Some(false) && may_change(handle, None, origin) {
        act(handle, false, |control| {
            let look = control.look().0.clone();
            control.set_look(1, &CharFormat::effect(&look, bit));
            control.modified = true;
            Some((!control.selection().is_empty()).then(|| control.selection()))
        });
    }
}
/// Tasten, die etwas schreiben oder ändern. Zeichen für dieselbe Taste (`WM_CHAR`) übergeht das Feld, so wie Windows.
unsafe fn command_key(handle: u64, key: u64, shift: bool, control: bool, origin: (u32, u64, i64)) -> bool {
    let modern = with(handle, |control| control.document.modern) == Some(true);
    // Die Regel des Programms gilt vor der eigenen.
    let ruled = if control && matches!(key, 8 | 0x2e) { words::jump(handle, key == 0x2e, false) } else { None };
    let style = |bit| toggle(handle, bit, origin);
    let shape = |format: ParaFormat| if with(handle, |control| control.plain) == Some(false) && may_change(handle, None, origin) {
        act(handle, false, |control| {
            let (selection, range) = (control.marks(), control.selection());
            control.document.reshape(range.clone(), &format, selection);
            control.modified = true;
            Some(Some(range))
        });
    };
    match (key, control) {
        (8, false) => delete(handle, Kind::Typing, |control| control.document.next(control.caret, false), origin),
        (8, true) => delete(handle, Kind::Delete, |control| ruled.unwrap_or_else(|| control.document.word(control.caret, false)), origin),
        (13, _) => {
            if !shift && with(handle, |control| control.breaks_row()) == Some(true) {
                if may_change(handle, None, origin) {
                    act(handle, true, |control| control.break_row().map(Some));
                }
            } else {
                write(handle, if shift { BREAK } else { END }, origin);
            }
        }
        (0x2e, false) if shift => cut(handle, origin),
        (0x2e, _) if shift => {}
        (0x2e, _) => delete(handle, Kind::Delete, |c| if control { ruled.unwrap_or_else(|| c.document.word(c.caret, true)).min(c.document.len()) } else { c.document.next(c.caret, true) }, origin),
        (0x2d, false) if shift => paste(handle, 0, origin),
        (0x2d, true) | (0x43, true) => drop(copy(handle, 1)),
        (0x56, true) => paste(handle, 0, origin),
        (0x58, true) => cut(handle, origin),
        (0x59 | 0x5a, true) => {
            if with(handle, |control| control.writable()) == Some(true) {
                undo(handle, key == 0x59);
            }
        }
        (0x41, true) => drop(act(handle, false, |control| {
            control.set_selection([0, -1]);
            Some(None)
        })),
        (0x45, true) => shape(ParaFormat::align(3)),
        (0x4a, true) => shape(ParaFormat::align(4)),
        (0x4c, true) if !shift => shape(ParaFormat::align(1)),
        (0x52, true) => shape(ParaFormat::align(2)),
        (0x31, true) => shape(ParaFormat::lines(20)),
        (0x32, true) => shape(ParaFormat::lines(40)),
        (0x35, true) => shape(ParaFormat::lines(30)),
        (0xbb, true) => style(SUBSCRIPT),
        (0xbd, true) if modern => write(handle, if shift { 0x2011 } else { 0xad }, origin),
        (0x20, true) if modern && shift => write(handle, 0xa0, origin),
        _ => return false,
    }
    true
}
/// Schreibt ein Zeichen statt der Auswahl.
unsafe fn write(handle: u64, unit: u16, origin: (u32, u64, i64)) {
    if matches!(unit, END | BREAK) && with(handle, |control| control.multi) != Some(true) {
        return;
    }
    if may_change(handle, None, origin) {
        if host::hosted(handle) && with(handle, |control| control.document.len() - control.selection().len() >= control.limit) == Some(true) {
            // EN_MAXTEXT
            return command(handle, 0x501);
        }
        act(handle, true, |control| {
            let before = control.marks();
            if unit != END {
                control.spare_end();
            }
            let written = {
                // Der eigene Absatz vor dem Rest einer Tabelle ist schon der neue.
                let own = unit == END && control.document.parts(&control.selection());
                control.insert_text(if own { Vec::new() } else { vec![unit] }, Kind::Typing, true)
            };
            if control.document.modern && before.0 != before.1 {
                control.document.chosen_before(before);
            }
            Some(Some(written))
        });
    }
}
unsafe fn typed(handle: u64, unit: u16, origin: (u32, u64, i64)) {
    match unit {
        9 if with(handle, |control| control.document.depth_at(control.caret) > 0) == Some(true) => {
            let shift = GetKeyState(0x10) < 0;
            act(handle, true, |control| control.next_cell(shift));
        }
        0..=31 | 127 if unit != 9 => {}
        _ => write(handle, unit, origin),
    }
}
unsafe fn cut(handle: u64, origin: (u32, u64, i64)) {
    if with(handle, |control| control.writable()) == Some(true) && copy(handle, 2) {
        delete(handle, Kind::Cut, |control| control.caret, origin);
    }
}
unsafe fn scrolled(handle: u64, down: bool, first: u64) {
    let mut info = Scroll { size: 28, mask: 0x10, ..Scroll::default() };
    let hosted = host::hosted(handle);
    if hosted {
        info.track = (first >> 16 & 0xffff) as i32;
    } else {
        GetScrollInfo(handle, down.into(), &mut info);
    }
    act(handle, false, |control| {
        let area = control.area();
        // Ein Schritt ist so hoch wie die oberste Zeile.
        let step = control.place(control.index_at(area.left, area.top)).2.max(1);
        let (now, page) = if down { (control.scroll.1, area.height()) } else { (control.scroll.0, area.width()) };
        let to = match first & 0xffff {
            0 => now.saturating_sub(step),
            1 => now.saturating_add(step),
            2 => now - page,
            3 => now.saturating_add(page),
            4 | 5 => info.track,
            6 => 0,
            7 => i32::MAX,
            _ => return None,
        };
        if down { control.scroll_to(control.scroll.0, to) } else { control.scroll_to(to, control.scroll.1) }
        Some(None)
    });
}
/// Zeiger über den Ziehpunkten eines Bilds
fn grip_cursor(number: usize) -> *const u16 {
    let shape = match GRIPS[number] { (1, _) => 32645, (_, 1) => 32644, (0, 0) | (2, 2) => 32642, _ => 32643 };
    shape as *const u16
}
/// Losgelassen: Das Bild bekommt seine neue Größe.
unsafe fn dropped(handle: u64, origin: (u32, u64, i64)) {
    let Some(Some(grip)) = with(handle, |control| control.grip.take()) else { return };
    repaint(handle);
    if grip.now == grip.from || !may_change(handle, None, origin) {
        return;
    }
    act(handle, false, |control| {
        let old = control.chosen_picture()?.size;
        let part = |old: i32, now: i32, from: i32| (i64::from(old) * i64::from(now) / i64::from(from.max(1))).clamp(1, FAR.into()) as i32;
        control.resize_picture((part(old.0, grip.now.width(), grip.from.width()), part(old.1, grip.now.height(), grip.from.height()))).map(Some)
    });
    ole::resized(handle);
}
unsafe fn pressed(handle: u64, first: u64, second: i64, double: bool) {
    let focus = focused(handle);
    SetFocus(handle);
    SetCapture(handle);
    let grabbed = focus && with(handle, |control| {
        let number = control.grip_under(low(second), high(second))?;
        let from = control.picture_area()?;
        control.grip = Some(Grip { number, from, now: from });
        Some(())
    }).flatten().is_some();
    if grabbed {
        return repaint(handle);
    }
    let ruled = if double { words::under(handle, low(second), high(second)) } else { None };
    let (time, wait) = (GetMessageTime(), GetDoubleClickTime());
    let mut object = false;
    act(handle, true, |control| {
        let at = control.index_at(low(second), high(second));
        let hit = control.under(low(second), high(second)).filter(|&at| control.document.picture(control.document.marks()[at]).is_some_and(|picture| picture.object.is_some()));
        if let Some(at) = hit.filter(|_| double) {
            control.choose(at, at + 1);
            control.clicked = Some((time, i64::MIN));
            object = true;
        } else if double {
            // Das Wort unter der Maus samt der Lücke dahinter
            let word = control.document.word_at(control.under(low(second), high(second)).unwrap_or(at));
            let (from, to) = ruled.unwrap_or((word.start, word.end));
            control.choose(from, to);
            control.clicked = Some((time, second));
        } else if control.clicked.is_some_and(|(then, place)| low(place).abs_diff(low(second)) <= 4 && high(place).abs_diff(high(second)) <= 4 && time.wrapping_sub(then) < wait) {
            // Der dritte Klick nimmt den ganzen Absatz.
            let range = control.document.para_range(control.document.para_at(at));
            control.select(range.start, false);
            // Das Ende einer Zelle gehört nicht dazu.
            control.select(range.end + usize::from(control.document.text().get(range.end) == Some(&END)), true);
            control.beyond |= range.end == control.document.len();
            control.clicked = None;
        } else if first & 4 == 0 && drag::grabbable(control, low(second), high(second)) {
            // Erst wenn die Maus sich bewegt, zeigt sich, ob es Ziehen wird.
            control.grab = Some((low(second), high(second)));
            control.clicked = None;
            return None;
        } else if let Some(at) = control.under(low(second), high(second)).filter(|&at| first & 4 == 0 && control.document.picture(control.document.marks()[at]).is_some()) {
            // Ein Klick auf ein Bild wählt es aus.
            control.select(at, false);
            control.select(at + 1, true);
            control.clicked = Some((time, i64::MIN));
        } else {
            control.select(at, first & 4 != 0);
            control.clicked = None;
        }
        Some(None)
    });
    if object {
        ole::open(handle, (0x203, first, second));
    }
}
/// Verweis unter der Maus
unsafe fn link_under(handle: u64, x: i32, y: i32) -> Option<Range<usize>> {
    with(handle, |control| {
        control.under(x, y).and_then(|at| control.document.link_at(at))
    }).flatten()
}

/// Fehler als Antwort auf eine Nachricht, mit Vorzeichen wie bei Windows
const fn failure(code: u32) -> i64 {
    code as i32 as i64
}
/// Zeiger über einer Stelle: Ziehpunkte, Verweise, sonst der für Text
pub unsafe fn show_cursor(handle: u64, place: &Point, (message, first, second): (u32, u64, i64)) {
    let grip = with(handle, |control| control.grip_under(place.x, place.y)).flatten().filter(|_| focused(handle));
    if let Some(number) = grip {
        return host::set_cursor(handle, LoadCursorW(0, grip_cursor(number)), false);
    }
    if with(handle, |control| control.grip.is_none() && drag::grabbable(control, place.x, place.y)) == Some(true) {
        return host::set_cursor(handle, LoadCursorW(0, 32512 as *const u16), false);
    }
    let link = link_under(handle, place.x, place.y);
    if let Some(link) = link.clone().filter(|_| with(handle, |control| control.events & TELL_LINK != 0) == Some(true)) {
        if notify(handle, 0x70b, &packed(message, first, second, link)) != 0 {
            return;
        }
    }
    host::set_cursor(handle, LoadCursorW(0, if link.is_some() { 32649 } else { 32513 } as *const u16), link.is_none());
}
type Callback = unsafe extern "system" fn(nt::Word, *mut u8, i32, *mut i32) -> u32;
/// EDITSTREAM, auf 4 Bytes gepackt
#[repr(C, packed(4))]
struct Stream {
    cookie: nt::Word,
    error: u32,
    callback: Option<Callback>,
}
const PART: usize = 4096;
const AS_TEXT: u64 = 1;
const AS_RTF: u64 = 2;
const AS_UNICODE: u64 = 0x10;
const OF_SELECTION: u64 = 0x8000;
unsafe fn stream_in(handle: u64, kind: u64, stream: *mut Stream) -> i64 {
    let Some(callback) = (*stream).callback else { return 0 };
    let (cookie, mut data, mut part) = ((*stream).cookie, Vec::new(), [0u8; PART]);
    loop {
        let mut count = 0;
        let error = callback(cookie, part.as_mut_ptr(), PART as i32, &mut count);
        (*stream).error = error;
        if error != 0 || count <= 0 {
            break;
        }
        data.extend_from_slice(&part[..(count as usize).min(PART)]);
    }
    let selection = kind & OF_SELECTION != 0;
    let mut count = 0;
    let fine = act(handle, selection, |control| {
        let start = if selection { control.selection().start } else { 0 };
        if kind & AS_RTF != 0 {
            if !control.load_rtf(&data, selection) {
                return None;
            }
        } else {
            let text: Vec<u16> = if kind & AS_UNICODE != 0 {
                let units = data.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]]));
                normalize(units.skip(usize::from(data.starts_with(&[0xff, 0xfe]))))
            } else {
                normalize(decode(&data, if kind & 0x20 != 0 { (kind >> 16) as u32 } else { 0 }))
            };
            if selection { control.insert_text(text, Kind::Other, true); } else { control.load(text) }
        }
        let end = if selection { control.caret } else { control.document.len() };
        count = end - start;
        Some(Some(start..end))
    });
    if !fine && (*stream).error == 0 {
        (*stream).error = -16i32 as u32; // kein RTF
    }
    count as i64
}
unsafe fn stream_out(handle: u64, kind: u64, stream: *mut Stream) -> i64 {
    let Some(callback) = (*stream).callback else { return 0 };
    let selection = kind & OF_SELECTION != 0;
    let chosen = with(handle, |control| if selection { control.selection() } else { 0..control.document.len() }).unwrap_or_default();
    // SF_RTFNOOBJS ist 3, SF_TEXTIZED 4. Eigene Bilder sind keine Objekte und kommen immer mit.
    let bare = kind & 7 == 3;
    if kind & 7 == 2 {
        ole::render(handle, Some(chosen.clone()));
    }
    let spoken = if kind & 7 == 4 { Some(ole::spoken(handle, chosen)) } else { None };
    let data = with(handle, |control| {
        if kind & AS_RTF == 0 && kind & AS_UNICODE != 0 {
            let range = if selection { control.selection() } else { 0..control.document.len() };
            return with_line_feeds(&control.document.shown(range, false)).into_iter().flat_map(u16::to_le_bytes).collect();
        }
        if let Some(text) = spoken {
            return utf8(from_utf16(&with_line_feeds(&text))).collect();
        }
        control.data_with(selection, kind & AS_RTF != 0, !bare)
    }).filter(|_| kind & (AS_TEXT | AS_RTF | 4) != 0).unwrap_or_default();
    let mut done = 0;
    while done < data.len() {
        let mut part = data[done..data.len().min(done + PART)].to_vec();
        let mut count = 0;
        let error = callback((*stream).cookie, part.as_mut_ptr(), part.len() as i32, &mut count);
        (*stream).error = error;
        if error != 0 || count <= 0 {
            break;
        }
        done += (count as usize).min(part.len());
    }
    done as i64
}
/// Bytes in der genannten Codepage. Wie überall gilt UTF-8, wenn nichts anderes verlangt ist.
pub fn decode(data: &[u8], page: u32) -> Vec<u16> {
    match page {
        1252 | 28591 => data.iter().map(|&byte| rtf::latin(byte)).collect(),
        _ => utf16(from_utf8(data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data))).collect(),
    }
}
/// Programme bekommen statt Bildern und Objekten Leerzeichen.
fn without_pictures(mut text: Vec<u16>) -> Vec<u16> {
    text.iter_mut().filter(|unit| **unit == PICTURE).for_each(|unit| *unit = 32);
    text
}
/// Schreibt Text mit einer 0 am Ende. Liefert die Zahl der Zeichen ohne sie.
pub unsafe fn give(text: &[u16], target: u64, room: usize, wide: bool) -> usize {
    if target == 0 || room == 0 {
        return 0;
    }
    if wide {
        let count = text.len().min(room - 1);
        core::ptr::copy_nonoverlapping(text.as_ptr(), target as *mut u16, count);
        (target as *mut u16).add(count).write(0);
        return count;
    }
    let bytes: Vec<u8> = utf8(from_utf16(text)).collect();
    let mut count = bytes.len().min(room - 1);
    while count > 0 && count < bytes.len() && bytes[count] & 0xc0 == 0x80 {
        count -= 1;
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), target as *mut u8, count);
    (target as *mut u8).add(count).write(0);
    count
}
unsafe fn read(text: u64, wide: bool) -> Vec<u16> {
    match (text, wide) {
        (0, _) => Vec::new(),
        (_, true) => slice(text as *const u16).to_vec(),
        (_, false) => utf16(from_utf8(slice(text as *const u8))).collect(),
    }
}
pub unsafe fn set_text(handle: u64, text: Vec<u16>) {
    let bytes: Vec<u8> = if text.first() == Some(&0x7b) { utf8(from_utf16(&text)).collect() } else { Vec::new() };
    act(handle, false, |control| {
        if control.plain || !rtf::is_rtf(&bytes) || !control.load_rtf(&bytes, false) {
            control.load(normalize(text));
        }
        Some(Some(0..control.document.len()))
    });
}
const NOT_A_PLACE: i64 = -1;

unsafe fn find(handle: u64, flags: u64, place: i64, wide: bool, extended: bool) -> i64 {
    let range = (place as *const [i32; 2]).read_unaligned();
    let wanted = read(client::sign((place as *const u8).add(8).cast::<nt::Word>().read_unaligned()), wide);
    let found = with(handle, |control| {
        let length = control.document.len() as i32;
        let (from, to) = (range[0].clamp(0, length), if range[1] < 0 { if flags & 1 != 0 { length } else { 0 } } else { range[1].min(length) });
        // Rückwärts liegt das Ende des Bereichs vor dem Anfang. Vorwärts gibt es dann nichts zu finden.
        if flags & 1 != 0 && to < from {
            return None;
        }
        control.document.find(from.min(to) as usize..from.max(to) as usize, &normalize(wanted), flags & 1 != 0, flags & 2 != 0, flags & 4 != 0)
    }).flatten();
    if extended {
        let found = found.clone().map_or([-1, -1], |found| [found.start as i32, found.end as i32]);
        (place as *mut u8).add(8 + size_of::<nt::Word>()).cast::<[i32; 2]>().write_unaligned(found);
    }
    found.map_or(NOT_A_PLACE, |found| found.start as i64)
}

#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let origin = (message, first, second);
    let filter = match message {
        0x100..=0x109 => TELL_KEYS,
        0x200..=0x209 | 0x21 => TELL_MOUSE,
        _ => 0,
    };
    if filter != 0 && with(handle, |control| control.events & filter != 0) == Some(true) && notify(handle, 0x700, &filtered(message, first, second)) != 0 {
        return 0;
    }
    if matches!(message, 0x200..=0x206) && with(handle, |control| control.events & TELL_LINK != 0) == Some(true) {
        if let Some(link) = link_under(handle, low(second), high(second)) {
            if notify(handle, 0x70b, &packed(message, first, second, link)) != 0 {
                return 0;
            }
        }
    }
    match message {
        0x81 => {
            let control = Control::new(handle);
            CONTROLS.lock().insert(handle, control);
        }
        0x82 => {
            drag::retire(handle);
            let old = CONTROLS.lock().remove(&handle);
            if let Some(old) = old {
                let objects = [old.chosen_object, old.field];
                ole::finish(old);
                objects.into_iter().for_each(|object| com::release(object));
            }
        }
        // WM_CREATE: der Name aus CREATESTRUCT
        1 => {
            let text = read(client::sign((second as *const u8).add(if size_of::<nt::Word>() == 8 { 56 } else { 36 }).cast::<nt::Word>().read()), true);
            if !text.is_empty() {
                with(handle, |control| {
                    control.load(normalize(text));
                    control.arrange();
                });
            }
            show_bars(handle);
            drag::enlist(handle);
            return 0;
        }
        0xc => {
            set_text(handle, read(second as u64, true));
            return 1;
        }
        0xd => {
            let text = with(handle, |control| with_line_feeds(&control.document.shown(0..control.document.len(), false))).unwrap_or_default();
            return give(&text, second as u64, first as usize, true) as i64;
        }
        // Höchstens so viele, die Zeichen am Rand von Tabellen zählen mit.
        0xe => return with(handle, |control| with_line_feeds(control.document.text()).len()).unwrap_or(0) as i64,
        5 => {
            let area = size(handle);
            act(handle, false, |control| {
                let changed = control.size.width() != area.width() || !control.wrap;
                control.size = area;
                if changed {
                    control.rebreak();
                }
                Some(None)
            });
            return 0;
        }
        0xf => {
            let mut info = Paint::default();
            let dc = BeginPaint(handle, &mut info);
            draw(handle, dc);
            EndPaint(handle, &info);
            return 0;
        }
        0x318 => {
            draw(handle, first);
            return 0;
        }
        0x14 => return 1,
        0xa => repaint(handle),
        0x30 => {
            let font = if first != 0 { first } else { GetStockObject(17) };
            act(handle, false, |control| {
                control.font = font;
                let look = look_of(font);
                control.document.normal = control.document.intern(look.clone());
                let length = control.document.len();
                control.document.repaint(0..length, |old| Look { picture: old.picture, ..look.clone() });
                control.document.forget();
                control.rebreak();
                Some(None)
            });
            return 0;
        }
        0x31 => return with(handle, |control| control.font as i64).unwrap_or(0),
        7 => {
            with(handle, |control| control.caret_height = 0);
            if !host::hosted(handle) {
                act(handle, true, |_| Some(None));
            }
            set_caret(handle);
            repaint(handle);
            command(handle, 0x100);
            return 0;
        }
        8 => {
            DestroyCaret();
            repaint(handle);
            command(handle, 0x200);
            return 0;
        }
        0x20 if second & 0xffff == 1 => {
            let mut place = Point::default();
            GetCursorPos(&mut place);
            ScreenToClient(handle, &mut place);
            show_cursor(handle, &place, origin);
            return 1;
        }
        0x87 => {
            let (multi, options) = with(handle, |control| (control.multi, control.options)).unwrap_or_default();
            // In einem Dialog drückt die Eingabetaste sonst den üblichen Knopf.
            let key = if second != 0 { first } else { 0 };
            let taken = multi && (key != 13 || options & WANT_RETURN != 0) && key != 27;
            return if taken { 0x8d } else { 0x89 };
        }
        0x100 => {
            let held = |key| GetKeyState(key) < 0;
            let (shift, control) = (held(0x10), held(0x11));
            if with(handle, |control| control.grip.is_some()) == Some(true) {
                if first == 27 {
                    host::release_capture(handle);
                }
                return 0;
            }
            // Alt mit Strg (AltGr) schreibt Zeichen.
            if control && held(0x12) || !command_key(handle, first, shift, control, origin) {
                let ruled = if control && matches!(first, 0x25 | 0x27) { words::jump(handle, first == 0x27, shift) } else { None };
                with(handle, |c| c.jump = ruled);
                act(handle, true, |c| c.key(first, shift, control).then_some(None));
            }
            return 0;
        }
        0x102 => {
            typed(handle, first as u16, origin);
            return 0;
        }
        0x201 | 0x203 => {
            pressed(handle, first, second, message == 0x203);
            return 0;
        }
        0x200 if with(handle, |control| control.grip.is_some()) == Some(true) => {
            with(handle, |control| control.pull(low(second), high(second)));
            repaint(handle);
            return 0;
        }
        0x200 if first & 1 != 0 && host::captured(handle) && drag::moved(handle, low(second), high(second)) => return 0,
        0x200 if first & 1 != 0 && host::captured(handle) => {
            act(handle, true, |control| {
                let at = control.index_at(low(second), high(second));
                (at != control.caret && control.clicked.is_none()).then(|| {
                    control.select(at, true);
                    None
                })
            });
            return 0;
        }
        0x202 => {
            // Nach einem Doppelklick zieht erst der nächste wieder.
            dropped(handle, origin);
            // Ein Klick in die Auswahl ohne Ziehen setzt nur die Schreibmarke.
            act(handle, true, |control| {
                control.grab.take().map(|(x, y)| {
                    control.select(control.index_at(x, y), false);
                    None
                })
            });
            if host::captured(handle) {
                host::release_capture(handle);
            }
            return 0;
        }
        // Die Maus gehört jemand anderem: Das Bild bleibt, wie es war.
        0x215 => {
            if with(handle, |control| {
                control.grab = None;
                control.grip.take()
            }).flatten().is_some() {
                repaint(handle);
            }
            return 0;
        }
        // Ohne Fenster und ohne eigenes Menü des Programms geht die Nachricht weiter, siehe `services`.
        0x7b if host::hosted(handle) && !ole::has_callback(handle) => return host::rest(handle, message, first, second),
        0x7b => {
            ole::context_menu(handle, second);
            return 0;
        }
        0x20a => {
            let turn = i32::from((first >> 16) as i16);
            act(handle, false, |control| {
                control.scroll_to(control.scroll.0, control.scroll.1.saturating_sub(turn * 48 / 120));
                Some(None)
            });
            return 0;
        }
        0x114 | 0x115 => {
            scrolled(handle, message == 0x115, first);
            return 0;
        }
        0x300 => {
            cut(handle, origin);
            return 0;
        }
        0x301 => {
            copy(handle, 1);
            return 0;
        }
        0x302 | 0x440 => {
            paste(handle, if message == 0x440 { first } else { 0 }, origin);
            return 0;
        }
        0x303 => {
            delete(handle, Kind::Delete, |control| control.caret, origin);
            return 0;
        }
        0x304 | 0xc7 => return undo(handle, false).into(),
        0x454 => return undo(handle, true).into(),
        0xb0..=0xd7 | 0x425..=0x53f => return edit_message(handle, message, first, second),
        _ => {}
    }
    host::rest(handle, message, first, second)
}
unsafe fn draw(handle: u64, dc: u64) {
    let (focus, enabled) = (focused(handle), IsWindowEnabled(handle) != 0);
    let left = with(handle, |control| {
        let shown = !control.hidden && (focus || control.options & SHOW_SELECTION != 0);
        let selection = if shown { control.selection() } else { 0..0 };
        control.paint(dc, selection, enabled);
        (core::mem::take(&mut control.sights), control.area(), focus && shown)
    });
    let Some((sights, area, grips)) = left else { return };
    ole::paint(dc, sights, area);
    if grips {
        with(handle, |control| control.paint_grips(dc));
    }
}

/// Objekte auf der Seite, die gerade gezeichnet wurde
unsafe fn draw_page(handle: u64, dc: u64, clip: Rect) {
    let sights = with(handle, |control| core::mem::take(&mut control.sights)).unwrap_or_default();
    ole::paint(dc, sights, clip);
}
/// Nachrichten nur für Textfelder: EM_ aus `winuser.h` und `richedit.h`
unsafe fn edit_message(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    macro_rules! ask {
        (|$control:ident| $work:expr) => { with(handle, |$control| $work as i64).unwrap_or(0) };
    }
    let wide = with(handle, |control| control.wide_text).unwrap_or(true);
    // Eine Zeile oder Stelle, -1 meint die Schreibstelle.
    let at = |control: &Control, value: i64| if value as i32 == -1 { control.selection().start } else { (value.max(0) as usize).min(control.document.len()) };
    match message {
        // Auswahl: EM_GETSEL, EM_EXGETSEL, EM_SETSEL, EM_EXSETSEL, EM_SELECTIONTYPE, EM_HIDESELECTION
        0xb0 => {
            let selection = with(handle, |control| control.seen()).unwrap_or_default();
            put_u32(first, selection.start as u32);
            put_u32(second as u64, selection.end as u32);
            if selection.end > 0xffff { NOT_A_PLACE } else { (selection.start | selection.end << 16) as i64 }
        }
        0x434 => {
            let selection = with(handle, |control| control.seen()).unwrap_or_default();
            (second as *mut [i32; 2]).write([selection.start as i32, selection.end as i32]);
            0
        }
        0xb1 | 0x437 => {
            let range = if message == 0xb1 { [first as i32, second as i32] } else { (second as *const [i32; 2]).read() };
            act(handle, true, |control| {
                control.set_selection(range);
                control.selection_flags &= !2;
                Some(None)
            });
            ask!(|control| control.seen().end)
        }
        0x442 => ask!(|control| ole::selection_kind(control)),
        0x43f => {
            with(handle, |control| control.hidden = first != 0);
            repaint(handle);
            0
        }
        // Text holen: EM_GETSELTEXT, EM_GETTEXTRANGE, EM_GETLINE
        0x43e | 0x44b => {
            let (range, target) = if message == 0x43e { (None, second as u64) } else {
                (Some((second as *const [i32; 2]).read()), client::sign((second as *const u8).add(8).cast::<nt::Word>().read()))
            };
            let text = with(handle, |control| {
                let range = range.map_or(control.selection(), |range| control.range(range));
                without_pictures(control.document.shown(range, false))
            }).unwrap_or_default();
            give(&text, target, usize::MAX, wide) as i64
        }
        0xc4 => {
            let text = with(handle, |control| {
                let range = control.row_range(control.nth_line(first as usize)?);
                let paras = [range.start, range.end].map(|at| control.document.para_at(at));
                let whole = paras[0] == paras[1] || control.document.paras()[paras[0]].depth > 0 && !control.document.modern;
                let end = range.end + usize::from(control.document.text().get(range.end) == Some(&END) && whole);
                let mut text = without_pictures(control.document.shown(range.start..end, false));
                // Auch der letzte Absatz hat ein Ende, es steht nur nicht im Text.
                text.extend((range.end == control.document.len()).then_some(END));
                Some(text)
            }).flatten().unwrap_or_default();
            // Die Größe steht im ersten Feld des Puffers, eine 0 am Ende gibt es nur, wenn Platz ist.
            let room = usize::from((second as *const u16).read_unaligned());
            let count = text.len().min(room);
            core::ptr::copy_nonoverlapping(text.as_ptr(), second as *mut u16, count);
            if count < room {
                (second as *mut u16).add(count).write(0);
            }
            count as i64
        }
        // EM_GETTEXTLENGTHEX: Wünsche, Codepage
        0x45f => {
            let [flags, page] = (first as *const [u32; 2]).read();
            if flags & 0x18 == 0x18 || flags & 6 == 6 {
                return failure(0x8007_0057);
            }
            // Es ist die Obergrenze, samt der Zeichen am Rand von Tabellen.
            let text = with(handle, |control| if flags & 1 != 0 { with_line_feeds(control.document.text()) } else { control.document.text().to_vec() }).unwrap_or_default();
            match (page, flags != 0 && flags & 8 == 0) {
                (1200, true) => 2 * text.len() as i64,
                (1200, false) => text.len() as i64,
                _ => utf8(from_utf16(&text)).count() as i64,
            }
        }
        // EM_GETTEXTEX: Größe in Bytes, Wünsche, Codepage
        0x45e => {
            let [bytes, flags, page] = (first as *const [u32; 3]).read();
            let text = with(handle, |control| {
                let range = if flags & 2 != 0 { control.selection() } else { 0..control.document.len() };
                let text = control.document.shown(range, flags & 4 != 0);
                let text = if flags & 4 != 0 { text } else { without_pictures(text) };
                if flags & 1 != 0 { with_line_feeds(&text) } else { text }
            }).unwrap_or_default();
            let wide = page == 1200;
            give(&text, second as u64, bytes as usize / if wide { 2 } else { 1 }, wide) as i64
        }
        // EM_REPLACESEL, EM_SETTEXTEX
        0xc2 => {
            let text = normalize(read(second as u64, true));
            act(handle, true, |control| Some(Some(control.insert_text(text, Kind::Other, first != 0))));
            0
        }
        0x461 => {
            let [flags, page] = (first as *const [u32; 2]).read();
            let bytes = if second == 0 || page == 1200 { &[][..] } else { slice(second as *const u8) };
            let rich = rtf::is_rtf(bytes);
            let text = if page == 1200 { read(second as u64, true) } else { decode(bytes, page) };
            let mut count = 1;
            act(handle, true, |control| {
                let start = control.selection().start;
                if flags & 2 == 0 {
                    if !(rich && control.load_rtf(bytes, false)) {
                        control.load(normalize(text));
                    }
                    return Some(Some(0..control.document.len()));
                }
                if !(rich && control.load_rtf(bytes, true)) {
                    control.insert_text(normalize(text), Kind::Other, flags & 1 != 0);
                }
                count = (control.caret - start) as i64;
                Some(Some(start..control.caret))
            });
            count
        }
        // Zeilen: EM_GETLINECOUNT, EM_LINEINDEX, EM_LINELENGTH, EM_LINEFROMCHAR, EM_EXLINEFROMCHAR, EM_GETFIRSTVISIBLELINE
        0xba => ask!(|control| control.line_count()),
        0xbb => with(handle, |control| {
            let place = if first as i32 == -1 { Some(control.line_at(control.caret)) } else { control.nth_line(first as usize) };
            place.map_or(NOT_A_PLACE, |place| control.row_range(place).start as i64)
        }).unwrap_or(NOT_A_PLACE),
        0xc1 => ask!(|control| control.row_range(control.line_at(at(control, first as i64))).len()),
        0xc9 | 0x436 => ask!(|control| control.line_number(control.line_at(at(control, if message == 0xc9 { first as i64 } else { second })))),
        0xce => ask!(|control| {
            let area = control.area();
            control.line_number(control.line_at(control.index_at(area.left, area.top)))
        }),
        // Lage: EM_POSFROMCHAR in beiden Fassungen, EM_CHARFROMPOS
        // Die zweite Nummer stammt aus der ersten Fassung.
        0xd6 | 0x426 => {
            let old = first as usize <= ask!(|control| control.document.len()) as usize;
            let (x, y, _) = with(handle, |control| control.place(at(control, if old { first as i64 } else { second }))).unwrap_or_default();
            if old {
                return i64::from(x as i16 as u16) | i64::from(y as i16 as u16) << 16;
            }
            (first as *mut [i32; 2]).write([x, y]);
            0
        }
        0xd7 => {
            let place = (second as *const [i32; 2]).read();
            ask!(|control| control.index_at(place[0], place[1]))
        }
        // Rollen: EM_SCROLL, EM_LINESCROLL, EM_SCROLLCARET, EM_GETSCROLLPOS, EM_SETSCROLLPOS, EM_SHOWSCROLLBAR
        0xb5 => {
            // Oben gelungen, unten um wie viele Zeilen
            let before = edit_message(handle, 0xce, 0, 0);
            scrolled(handle, true, first);
            1 << 16 | (edit_message(handle, 0xce, 0, 0) - before) & 0xffff
        }
        0xb6 => {
            act(handle, false, |control| {
                let area = control.area();
                let now = control.line_number(control.line_at(control.index_at(area.left, area.top))) as i64;
                let line = (now + i64::from(second as i32)).clamp(0, control.line_count() as i64 - 1) as usize;
                let place = control.nth_line(line)?;
                let top = control.frame.tops[place.0].saturating_add(control.broken(place.0).lines[place.1].top);
                control.scroll_to(control.scroll.0.saturating_add((first as i32).saturating_mul(8)), top);
                Some(None)
            });
            1
        }
        0xb7 => {
            act(handle, true, |_| Some(None));
            0
        }
        0x4dd => {
            (second as *mut [i32; 2]).write(with(handle, |control| [control.scroll.0, control.scroll.1]).unwrap_or_default());
            1
        }
        0x4de => {
            let [x, y] = (second as *const [i32; 2]).read();
            act(handle, false, |control| {
                control.scroll_to(x, y);
                Some(None)
            });
            1
        }
        0x460 => {
            with(handle, |control| {
                let bit = if first == 0 { HORIZONTAL } else { VERTICAL };
                control.bars = control.bars & !bit | if second != 0 { bit } else { 0 };
            });
            if second == 0 { ShowScrollBar(handle, i32::from(first != 0), 0); } else { show_bars(handle) }
            0
        }
        // Platz: EM_GETRECT, EM_SETRECT, EM_SETRECTNP, EM_SETMARGINS, EM_GETMARGINS
        0xb2 => {
            (second as *mut Rect).write(with(handle, |control| control.area()).unwrap_or_default());
            0
        }
        0xb3 | 0xb4 => {
            let area = (second != 0).then(|| (second as *const Rect).read());
            act(handle, false, |control| {
                control.rect = area;
                control.rebreak();
                Some(None)
            });
            0
        }
        0xd3 => {
            act(handle, false, |control| {
                let (left, right) = (i32::from(second as u16), i32::from((second >> 16) as u16));
                let real = |value: i32| if value == 0xffff { 0 } else { value };
                control.margins = (if first & 1 != 0 { real(left) } else { control.margins.0 }, if first & 2 != 0 { real(right) } else { control.margins.1 });
                control.rebreak();
                Some(None)
            });
            0
        }
        0xd4 => ask!(|control| control.margins.0 | control.margins.1 << 16),
        // EM_SETTARGETDEVICE: Breite in Twips. 0 = am Fenster umbrechen, 1 = gar nicht. Die Schriften messen überall gleich.
        0x448 => {
            act(handle, false, |control| {
                control.wrap = control.multi && second != 1;
                control.wrap_at = (second > 1).then(|| second.min(FAR.into()) as i32);
                control.scroll.0 = 0;
                control.rebreak();
                Some(None)
            });
            1
        }
        // EM_FORMATRANGE. Mit 0 ist das Programm mit dem Drucken fertig.
        0x439 => {
            if second == 0 {
                return ask!(|control| {
                    control.paper = None;
                    0
                });
            }
            let mut order = (second as *const Order).read();
            let next = ask!(|control| control.format_range(&mut order, first != 0));
            (second as *mut Order).write(order);
            draw_page(handle, client::sign(order.dc), Rect::new(-(1 << 24), -(1 << 24), 1 << 24, 1 << 24));
            next
        }
        // EM_DISPLAYBAND
        0x433 => {
            let band = if second != 0 { (second as *const Rect).read() } else { return 0 };
            let drawn = with(handle, |control| control.display_band(&band)).flatten();
            if let Some((dc, clip)) = drawn {
                draw_page(handle, dc, clip);
            }
            drawn.is_some().into()
        }
        // Tabellen von Programmen gibt es erst seit RICHEDIT50W: EM_INSERTTABLE, EM_GETTABLEPARMS, EM_SETTABLEPARMS
        0x4e8 | 0x509 | 0x533 if with(handle, |control| control.document.modern) != Some(true) => 0,
        0x4e8 => {
            let Some(Table { row, count, place: at, .. }) = read_table(first as *const u8, second as *const u8).filter(|table| table.count > 0) else { return failure(0x8007_0057) };
            let mut failed = with(handle, |control| control.plain || !control.multi) != Some(false);
            failed = failed || !act(handle, true, |control| {
                let at = usize::try_from(at).ok().map(|at| at.min(control.document.len()));
                control.insert_table(row, count, at).map(Some)
            });
            if failed { failure(0x8000_4005) } else { 0 }
        }
        0x509 => {
            let Some(place) = asked_table(first as *const u8, second as *const u8) else { return failure(0x8007_0057) };
            let found = with(handle, |control| {
                let end = control.asked_row(place, true)?;
                let para = &control.document.paras()[end];
                Some((para.table.clone()?, para.depth))
            }).flatten();
            let Some((row, level)) = found else { return failure(0x8000_4005) };
            write_table(first as *mut u8, second as *mut u8, &row, level);
            0
        }
        0x533 => {
            let Some(table) = read_table(first as *const u8, second as *const u8) else { return failure(0x8007_0057) };
            if with(handle, |control| control.writable()) != Some(true) {
                return failure(0x8000_4005);
            }
            if act(handle, false, |control| control.change_table(&table).map(Some)) { 0 } else { failure(0x8007_0057) }
        }
        // Geändert, Länge, Rückgängig
        0xb8 => ask!(|control| control.modified),
        0xb9 => ask!(|control| {
            control.modified = first != 0;
            0
        }),
        0xc5 | 0x435 => {
            let limit = if message == 0xc5 { first as usize } else { second as u32 as usize };
            ask!(|control| {
                control.limit = if limit == 0 { 0x10000 } else { limit };
                0
            })
        }
        0xd5 => ask!(|control| control.limit),
        0xc6 => ask!(|control| control.document.can(false).is_some()),
        0x455 => ask!(|control| control.document.can(true).is_some()),
        0x456 | 0x457 => ask!(|control| control.document.can(message == 0x457).map_or(0, |kind| kind as i64)),
        0xcd => {
            with(handle, |control| control.document.forget());
            ole::after(handle, false);
            0
        }
        0x452 => {
            let limit = ask!(|control| {
                control.document.set_limit((first as usize).min(10_000));
                control.document.limit
            });
            ole::after(handle, false);
            limit
        }
        0x458 => ask!(|control| {
            control.document.apart = true;
            0
        }),
        // EM_SETREADONLY, EM_SETPASSWORDCHAR, EM_GETPASSWORDCHAR
        0xcf => {
            with(handle, |control| control.options = control.options & !READONLY | if first != 0 { READONLY } else { 0 });
            let old = style(handle);
            SetWindowLongPtrW(handle, -16, (old & !READONLY | if first != 0 { READONLY } else { 0 }).into());
            drag::enlist(handle);
            1
        }
        0xcc => {
            act(handle, false, |control| {
                control.password = first as u16;
                control.rebreak();
                Some(None)
            });
            0
        }
        0xd2 => ask!(|control| control.password),
        // EM_SETOPTIONS, EM_GETOPTIONS
        0x44d | 0x44e => {
            let options = with(handle, |control| {
                let new = second as u32 & OPTIONS;
                let keep = control.options & !OPTIONS;
                if message == 0x44d {
                    control.options = keep | match first {
                        1 => new,
                        2 => control.options | new,
                        3 => control.options & new,
                        4 => control.options ^ new,
                        _ => control.options,
                    } & OPTIONS;
                }
                control.options
            }).unwrap_or(0);
            if message == 0x44d {
                let old = style(handle);
                SetWindowLongPtrW(handle, -16, (old & !OPTIONS | options & OPTIONS).into());
                repaint(handle);
            }
            (options & OPTIONS).into()
        }
        // Aussehen: EM_GETCHARFORMAT, EM_SETCHARFORMAT, EM_GETPARAFORMAT, EM_SETPARAFORMAT, EM_SETFONTSIZE, EM_SETBKGNDCOLOR
        0x43a => ask!(|control| {
            let (look, differs) = if first & 1 != 0 { control.look() } else { (control.document.look(control.document.normal), 0) };
            write_char(second as *mut u8, look, differs, control.document.modern)
        }),
        0x444 => {
            let Some(format) = read_char(second as *const u8) else { return 0 };
            act(handle, false, |control| {
                control.set_look(first, &format);
                control.modified = true;
                Some(Some(control.selection()))
            }).into()
        }
        0x43d => ask!(|control| {
            let (first, last) = control.document.paras_of(control.selection());
            let paras = &control.document.paras()[first..=last];
            let differs = paras.iter().filter(|para| !para.opens && para.table.is_none());
            let shown = differs.clone().next().unwrap_or(&paras[0]);
            let differs = differs.fold(0, |all, para| all | shown.difference(para));
            write_para(second as *mut u8, shown, differs)
        }),
        0x447 => {
            let Some(format) = read_para(second as *const u8) else { return 0 };
            act(handle, false, |control| {
                let selection = (control.anchor, control.caret);
                control.document.reshape(control.selection(), &format, selection);
                control.modified = true;
                Some(Some(control.selection()))
            }).into()
        }
        0x4df => act(handle, false, |control| {
            // Um so viele Punkt größer oder kleiner
            let height = (control.look().0.height + (first as i32).clamp(-1638, 1638) * 20).clamp(20, LARGEST);
            control.set_look(1, &CharFormat::size(control.look().0, height));
            Some(Some(control.selection()))
        }).into(),
        0x443 => {
            let old = with(handle, |control| core::mem::replace(&mut control.background, (first == 0).then_some(second as u32 & 0xff_ffff))).flatten();
            repaint(handle);
            old.unwrap_or(GetSysColor(5)).into()
        }
        // EM_GETZOOM, EM_SETZOOM
        0x4e0 => {
            let (over, under) = with(handle, |control| control.zoom).unwrap_or((1, 1));
            put_u32(first, over as u32);
            put_u32(second as u64, under as u32);
            1
        }
        0x4e1 => {
            let (over, under) = (first as u32, second as u32);
            let fine = over == 0 && under == 0 || over > 0 && under > 0 && over <= 0xffff && under <= 0xffff && over < 64 * under && under < 64 * over;
            (fine && act(handle, false, |control| {
                control.zoom = if over == 0 { (1, 1) } else { (over as i32, under as i32) };
                control.drop_faces();
                control.rebreak();
                Some(None)
            })).into()
        },
        // Suchen: EM_FINDTEXT, EM_FINDTEXTEX, EM_FINDTEXTW, EM_FINDTEXTEXW, EM_FINDWORDBREAK
        0x438 | 0x44f => find(handle, first, second, wide, message == 0x44f),
        0x47b | 0x47c => find(handle, first, second, true, message == 0x47c),
        0x44c => if let Some(found) = words::find(handle, first, second.max(0) as usize) { found as i64 } else { ask!(|control| {
            let at = (second.max(0) as usize).min(control.document.len());
            control.document.word_break(first, at) as i64
        }) },
        // EM_SETWORDBREAKPROC und EM_GETWORDBREAKPROC
        0xd0 => ask!(|control| {
            control.rule = second as u64;
            0
        }),
        0xd1 => ask!(|control| control.rule),
        0x4ca => ask!(|control| {
            control.typography = control.typography & !(second as u32) | first as u32 & second as u32;
            1
        }),
        0x4cb => ask!(|control| control.typography),
        0x513 | 0x514 => ask!(|control| {
            if message == 0x513 {
                control.manner = control.manner & !(second as u32) | first as u32 & second as u32;
            }
            control.manner
        }),
        // Ein und aus: EM_STREAMIN, EM_STREAMOUT, EM_CANPASTE
        0x449 => stream_in(handle, first, second as *mut Stream),
        0x44a => stream_out(handle, first, second as *mut Stream),
        0x432 => {
            let first = match ole::accept(handle, first, false) { Ok(format) => format, Err(fine) => return fine.into() };
            let rich = with(handle, |control| !control.plain).unwrap_or(false);
            let formats = [(clipboard::UNICODE, true), (clipboard::TEXT, true), (clipboard::rtf(), rich), (clipboard::DIB, rich)];
            formats.into_iter().any(|(format, fine)| fine && (first == 0 || first == format.into()) && IsClipboardFormatAvailable(format) != 0).into()
        }
        // Meldungen und Verhalten: EM_GETEVENTMASK, EM_SETEVENTMASK, EM_AUTOURLDETECT, EM_GETAUTOURLDETECT, EM_REQUESTRESIZE
        0x43b => ask!(|control| control.events),
        0x445 => ask!(|control| core::mem::replace(&mut control.events, second as u32)),
        0x45b => {
            act(handle, false, |control| {
                control.auto_url = first & 1 != 0;
                Some(None)
            });
            0
        }
        0x45c => ask!(|control| control.auto_url),
        0x441 => {
            let height = ask!(|control| control.frame.height) as i32;
            ask_size(handle, height);
            0
        }
        // EM_SETTEXTMODE geht nur, solange das Feld leer ist.
        0x459 => with(handle, |control| {
            if control.document.len() != 0 || first & 3 == 3 {
                return failure(0x8000_ffff);
            }
            if first & 3 != 0 {
                control.plain = first & 1 != 0;
            }
            if first & 0xc != 0 {
                control.document.set_limit(if first & 4 != 0 { 1 } else { 100 });
            }
            0
        }).unwrap_or(0),
        0x45a => ask!(|control| if control.plain { 1 } else { 2 } | if control.document.limit == 1 { 4 } else { 8 } | 0x20),
        0x478 => ask!(|control| {
            control.language = second as u32;
            1
        }),
        0x479 => ask!(|control| control.language),
        // EM_GETOLEINTERFACE
        0x43c => (second != 0 && crate::link::give_field(handle, second as *mut nt::Word)).into(),
        // EM_SETOLECALLBACK
        0x446 => ole::set_callback(handle, second as u64),
        _ if host::hosted(handle) => host::rest(handle, message, first, second),
        // Nicht nachgebaut: Eingabehilfen für Ostasien (EM_SETIMEOPTIONS) und Nummern ohne Doku
        _ => 0,
    }
}
