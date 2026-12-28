// SPDX-License-Identifier: GPL-2.0-or-later
//! Eingebettete Objekte: `IRichEditOle`, der Platz eines Objekts (`IOleClientSite`) und Daten für andere (`IDataObject`)
//!
//! Ein Objekt gehört einem Programm und darf bei jedem Aufruf alles tun, auch dem Feld schreiben oder es schließen. Darum
//! läuft kein Aufruf und kein Freigeben, solange die Felder gesperrt sind. Was unter der Sperre wegfällt, sammelt `TRASH`.
use crate::{
    host,
    clipboard,
    control::{act, notify, paste, with, Control},
    format::FAR,
    link::{self, counted, Field, Link, DENIED, GONE},
    picture::{Kind as PictureKind, Picture, PICTURE},
    rtf,
    text::*,
};
use alloc::{boxed::Box, sync::Arc, vec, vec::Vec};
use base::text::{from_utf16, utf16, utf8};
use client::Mutex;
use com::*;
use core::{
    ops::Range,
    sync::atomic::{AtomicI32, AtomicU32, Ordering::SeqCst},
};
use grafik::{Point, Rect};
use gui::*;

macro_rules! table {
    ($($method:expr),* $(,)?) => { Table([$($method as *const ()),*]) };
}
/// Ruft Methode `$number` eines fremden Objekts.
macro_rules! call {
    ($object:expr, $number:expr $(, $value:expr => $kind:ty)*) => {{
        let object: u64 = $object;
        bridge::call!(com::address(object, $number); unsafe extern "system" fn(u64 $(, $kind)*) -> u32; object $(, $value)*)
    }};
}
pub static TABLE: Table<19> = table![link::field_query, link::hold, link::release, client_site, object_count, link_count, get_object, insert_object,
    convert, activate_as, set_host_names, set_link_available, set_aspect, hands_off, save_completed, deactivate_now, field_help, clipboard_data, import_data];

const fn ole(number: u32) -> Guid {
    guid(number, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46])
}
const SINK: Guid = ole(0x10f);
const DATA: Guid = ole(0x10e);
const FORMATS: Guid = ole(0x103);
const STORED: Guid = ole(0x10a);
const VIEW: Guid = ole(0x10d);
const OBJECT: Guid = ole(0x112);
const IN_PLACE: Guid = ole(0x113);
const WINDOW: Guid = ole(0x114);
const CLIENT_SITE: Guid = ole(0x118);
const IN_PLACE_SITE: Guid = ole(0x119);
const LINKED: Guid = ole(0x11d);
const RUNNABLE: Guid = ole(0x126);
const CALLBACK: Guid = ole(0x2_0d03);

/// Dieses Format gibt es nicht (DV_E_FORMATETC).
const NO_FORMAT: u32 = 0x8004_0064;
/// REGDB_E_CLASSNOTREG
const NO_CLASS: u32 = 0x8004_0154;
/// OLE_E_ADVISENOTSUPPORTED
const NO_ADVICE: u32 = 0x8004_0003;

/// Diese Eigenschaften nennt das Programm, den Rest ergänzt das Feld (REO_).
const GIVEN: u32 = 0x3ff;
const RESIZABLE: u32 = 1;
const LINK_THERE: u32 = 0x80_0000;
const IS_LINK: u32 = 0x8000_0000;
const ACTIVE: u32 = 0x200_0000;
const IS_OPEN: u32 = 0x400_0000;
const CHOSEN: u32 = 0x800_0000;

/// Zustand im Fenster: nichts, bekommt gerade Eingaben, wird gerade beendet
const IDLE: u32 = 0;
const LIVE: u32 = 1;
const ENDING: u32 = 2;

/// Ein Objekt im Text. Kopien des Bilds, etwa in anderer Größe oder zum Rückgängigmachen, teilen es sich.
pub struct Item {
    number: u32,
    object: u64,
    storage: AtomicStorage,
    site: u64,
    class: Guid,
    linked: bool,
    /// Kann es sich zeichnen?
    view: bool,
    advice: Option<u32>,
    aspect: AtomicU32,
    flags: AtomicU32,
    user: u32,
    /// Größe in Hundertstelmillimetern
    extent: (AtomicI32, AtomicI32),
    state: AtomicU32,
}
type AtomicStorage = core::sync::atomic::AtomicU64;
static NUMBER: AtomicU32 = AtomicU32::new(1);

/// Fremde Zeiger, die niemand mehr braucht
struct Waste {
    object: u64,
    storage: u64,
    site: u64,
    view: bool,
    advice: Option<u32>,
    aspect: u32,
}
static TRASH: Mutex<Vec<Waste>> = Mutex::new(Vec::new());
impl Drop for Item {
    fn drop(&mut self) {
        let waste = Waste { object: self.object, storage: self.storage.load(SeqCst), site: self.site, view: self.view, advice: self.advice, aspect: self.aspect.load(SeqCst) };
        TRASH.lock().push(waste);
    }
}
/// Gibt frei, was unter der Sperre weggefallen ist. Nur ohne Sperre aufrufen.
pub unsafe fn sweep() {
    loop {
        // Erst holen, dann freigeben: Beim Freigeben kann schon das nächste dazukommen.
        let all = core::mem::take(&mut *TRASH.lock());
        if all.is_empty() {
            return;
        }
        for waste in all {
            if let Some(object) = face(waste.object, &OBJECT) {
                call!(object.0, 3, 0 => u64);
                if let Some(advice) = waste.advice {
                    call!(object.0, 20, advice => u32);
                }
            }
            if let Some(view) = face(waste.object, &VIEW).filter(|_| waste.view) {
                call!(view.0, 7, waste.aspect => u32, 2 => u32, 0 => u64);
            }
            [waste.object, waste.storage, waste.site].into_iter().for_each(|object| release(object));
        }
    }
}

/// Eine Bindung an ein fremdes Objekt. Nur ohne Sperre fallen lassen.
pub struct Bound(pub u64);
impl Bound {
    /// Fragt ein Objekt nach `IDataObject`.
    pub unsafe fn data(object: u64) -> Option<Self> {
        let mut found = 0;
        (query(object, &DATA, &mut found) == OK && found != 0).then_some(Bound(found))
    }
}
impl Drop for Bound {
    fn drop(&mut self) {
        unsafe { release(self.0) };
    }
}
/// Schnittstelle eines Objekts, wenn es sie hat
unsafe fn face(object: u64, kind: &Guid) -> Option<Bound> {
    if object == 0 {
        return None;
    }
    let mut found = 0;
    let answer = query(object, kind, &mut found);
    (answer as i32 >= 0 && found != 0).then_some(Bound(found))
}

/// Hundertstelmillimeter in Twips und zurück
fn twips(metric: i32) -> i32 {
    ((i64::from(metric) * 1440 + 1270).div_euclid(2540)).clamp(15, FAR.into()) as i32
}
fn metric(twips: i32) -> i32 {
    ((i64::from(twips) * 2540 + 720) / 1440) as i32
}
impl Item {
    fn sides(&self) -> (i32, i32) {
        (self.extent.0.load(SeqCst), self.extent.1.load(SeqCst))
    }
    /// Größe im Text. Hat der Benutzer daran gezogen, zählt die des Bilds.
    fn shown_sides(&self, picture: &Picture) -> (i32, i32) {
        let own = self.sides();
        if (twips(own.0), twips(own.1)) == picture.size { own } else { (metric(picture.size.0), metric(picture.size.1)) }
    }
    /// Klasse, wie das Objekt sie selbst nennt
    unsafe fn class(&self) -> Guid {
        let Some(object) = face(self.object, &OBJECT) else { return if self.object == 0 { [0; 16] } else { self.class } };
        let mut class = self.class;
        let mut asked = [0; 16];
        if let Some(stored) = face(self.object, &STORED) {
            if call!(stored.0, 3, &mut asked => *mut Guid) == OK {
                class = asked;
            }
        }
        if call!(object.0, 15, &mut asked => *mut Guid) == OK {
            class = asked;
        }
        class
    }
}

/// Arbeitet mit dem Feld, falls es noch dasselbe ist.
fn reach<R>(link: Link, work: impl FnOnce(&mut Control) -> R) -> Option<R> {
    with(link.handle, |control| (control.serial == link.serial).then(|| work(control))).flatten()
}
fn item_of(control: &Control, at: usize) -> Option<&Arc<Item>> {
    control.document.picture(*control.document.marks().get(at)?)?.object.as_ref()
}
/// Alle Objekte im Text mit ihrer Stelle
fn items(control: &Control) -> Vec<(usize, Arc<Item>)> {
    if !control.document.has_objects() {
        return Vec::new();
    }
    (0..control.document.len()).filter_map(|at| Some((at, item_of(control, at)?.clone()))).collect()
}
fn numbered(control: &Control, number: u32) -> Option<(usize, Arc<Item>)> {
    items(control).into_iter().find(|(_, item)| item.number == number)
}
/// Das Objekt an einer Stelle, als `IUnknown`. Die Bindung bleibt beim Feld, wer den Zeiger behält, braucht eine eigene.
/// Für `ITextRange::GetEmbeddedObject`.
pub unsafe fn object_at(control: &Control, at: usize) -> Option<u64> {
    item_of(control, at).map(|item| item.object).filter(|&object| object != 0)
}
/// Art der Auswahl (SEL_): 1 Text, 2 Objekt, dazu 4 und 8, wenn es mehrere sind
pub fn selection_kind(control: &Control) -> u32 {
    let range = control.seen();
    let inside = range.start..range.end.min(control.document.len());
    let objects = if control.document.has_objects() { inside.filter(|&at| item_of(control, at).is_some()).count() } else { 0 };
    let text = range.len() - objects;
    let bits = [(1, text > 0), (4, text > 1), (2, objects > 0), (8, objects > 1)];
    bits.into_iter().filter(|(_, on)| *on).map(|(bit, _)| bit).sum()
}
/// Nur Objekte, die es erlauben, lassen sich größer und kleiner ziehen.
pub fn fixed(picture: &Picture) -> bool {
    picture.object.as_ref().is_some_and(|item| item.flags.load(SeqCst) & RESIZABLE == 0)
}
pub fn drawable(picture: &Picture) -> bool {
    picture.object.as_ref().is_some_and(|item| item.view)
}

/// Der Rückruf des Programms (EM_SETOLECALLBACK)
pub fn has_callback(handle: u64) -> bool {
    with(handle, |control| control.callback != 0) == Some(true)
}
unsafe fn callback(handle: u64) -> Option<Bound> {
    with(handle, |control| control.callback).filter(|&callback| callback != 0).map(|callback| {
        hold(callback);
        Bound(callback)
    })
}
pub unsafe fn set_callback(handle: u64, new: u64) -> i64 {
    hold(new);
    match with(handle, |control| core::mem::replace(&mut control.callback, new)) {
        Some(old) => release(old),
        None => release(new),
    }
    1
}

/// Nach jeder Änderung: meldet Objekte, die nicht mehr im Text stehen, und gibt frei, was auch nicht zurückkommen kann.
/// `moved`: Text oder Auswahl haben sich geändert, das beendet die Eingabe in einem Objekt.
pub unsafe fn after(handle: u64, moved: bool) {
    let gone = with(handle, |control| {
        if control.objects.is_empty() && !control.document.has_objects() {
            return Vec::new();
        }
        let now: Vec<Arc<Item>> = items(control).into_iter().map(|(_, item)| item).collect();
        let gone: Vec<_> = core::mem::replace(&mut control.objects, now).into_iter()
            .filter(|old| !control.objects.iter().any(|item| item.number == old.number)).collect();
        control.document.drop_pictures();
        gone.into_iter().map(|item| (control.document.keeps(|picture| picture.object.as_ref().is_some_and(|other| other.number == item.number)), item)).collect()
    }).unwrap_or_default();
    if moved {
        deactivate(handle);
    }
    for (kept, item) in gone {
        end(handle, &item, Rect::default());
        if let Some(callback) = callback(handle) {
            if let Some(object) = face(item.object, &OBJECT) {
                call!(callback.0, 7, object.0 => u64);
            }
        }
        close(&item, !kept);
        drop(item);
        sweep();
    }
    sweep();
}
/// `lose`: Es kommt nicht wieder, Ungespeichertes ist verloren.
unsafe fn close(item: &Item, lose: bool) {
    if let Some(object) = face(item.object, &OBJECT) {
        call!(object.0, 6, lose.into() => u32);
    }
}
/// Das Fenster ist weg und mit ihm alle Objekte.
pub unsafe fn finish(mut old: Control) {
    let (callback, objects) = (core::mem::take(&mut old.callback), core::mem::take(&mut old.objects));
    drop(old);
    objects.iter().for_each(|item| close(item, true));
    drop(objects);
    sweep();
    release(callback);
}

/// Beendet die Eingabe in einem Objekt, falls dort eine läuft.
unsafe fn deactivate(handle: u64) {
    let live = with(handle, |control| {
        let (at, item) = control.objects.iter().find(|item| item.state.load(SeqCst) == LIVE).and_then(|item| numbered(control, item.number))?;
        Some((control.area_at(at), item))
    }).flatten();
    if let Some((area, item)) = live {
        end(handle, &item, area.unwrap_or_default());
    }
}
unsafe fn end(handle: u64, item: &Item, area: Rect) {
    if item.state.compare_exchange(LIVE, ENDING, SeqCst, SeqCst).is_err() {
        return;
    }
    let (place, object) = (face(item.object, &IN_PLACE), face(item.object, &OBJECT));
    if let Some(place) = &place {
        call!(place.0, 6);
    }
    if let Some(object) = &object {
        // OLEIVERB_HIDE
        call!(object.0, 11, -3 => i32, 0 => u64, item.site => u64, 0 => i32, handle => u64, &area => *const Rect);
    }
    if let Some(place) = &place {
        call!(place.0, 5);
    }
    item.state.store(IDLE, SeqCst);
}

/// Ein Objekt, das nach dem Text zu zeichnen ist
pub struct Sight {
    item: Arc<Item>,
    area: Rect,
    /// Gewählt: Breite des Rahmens
    chosen: Option<i32>,
}
pub fn sight(picture: &Picture, area: Rect, chosen: Option<i32>) -> Option<Sight> {
    Some(Sight { item: picture.object.clone()?, area, chosen })
}
/// Zeichnet Objekte. `clip`: Bereich für Text
pub unsafe fn paint(dc: u64, sights: Vec<Sight>, clip: Rect) {
    if sights.is_empty() {
        return;
    }
    for sight in &sights {
        let level = SaveDC(dc);
        IntersectClipRect(dc, clip.left - 1, clip.top, clip.right + 1, clip.bottom);
        draw(&sight.item, dc, &sight.area);
        RestoreDC(dc, level);
        if let Some(edge) = sight.chosen {
            let level = SaveDC(dc);
            IntersectClipRect(dc, clip.left - 1, clip.top, clip.right + 1, clip.bottom);
            crate::layout::mark_chosen(dc, &sight.area, edge);
            RestoreDC(dc, level);
        }
    }
    drop(sights);
    sweep();
}
unsafe fn draw(item: &Item, dc: u64, area: &Rect) -> bool {
    let Some(view) = face(item.object, &VIEW) else { return false };
    call!(view.0, 3, item.aspect.load(SeqCst) => u32, -1 => i32, 0 => u64, 0 => u64, 0 => u64, dc => u64, area => *const Rect, 0 => u64, 0 => u64, 0 => u64) as i32 >= 0
}

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateDIBSection(dc: u64, info: *const u8, usage: u32, bits: *mut *mut u8, section: u64, offset: u32) -> u64;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn TrackPopupMenu(menu: u64, flags: u32, x: i32, y: i32, reserved: i32, window: u64, area: *const Rect) -> i32;
    fn DestroyMenu(menu: u64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GlobalFree(block: u64) -> u64;
}
/// Größer malt sich kein Objekt für andere Programme.
const SIDE: i32 = 2048;
/// Objekte mit Speicher stehen im RTF als Metadatei. Die malen sie hier, bevor jemand das RTF schreibt.
pub unsafe fn render(handle: u64, range: Option<Range<usize>>) {
    let wanted = with(handle, |control| {
        let range = range.unwrap_or(0..control.document.len());
        items(control).into_iter().filter(|(at, item)| range.contains(at) && item.view && item.storage.load(SeqCst) != 0)
            .filter_map(|(at, item)| Some((item, control.document.picture(control.document.marks()[at])?.size))).collect::<Vec<_>>()
    }).unwrap_or_default();
    for (item, size) in &wanted {
        let Some(data) = metafile(item, ((size.0 + 7) / 15, (size.1 + 7) / 15)) else { continue };
        let data = Arc::new(data);
        with(handle, |control| control.document.change_pictures(|picture| {
            if picture.object.as_ref().is_some_and(|other| other.number == item.number) {
                picture.data = data.clone();
            }
        }));
    }
    drop(wanted);
    sweep();
}
/// Metadatei (WMF) mit einem Bild des Objekts
unsafe fn metafile(item: &Item, size: (i32, i32)) -> Option<Vec<u8>> {
    let (wide, high) = (size.0.clamp(1, SIDE), size.1.clamp(1, SIDE));
    let stride = (wide as usize * 3).next_multiple_of(4);
    let mut head = Vec::new();
    for value in [40, wide as u32, high as u32, 1 | 24 << 16, 0, (stride * high as usize) as u32, 0, 0, 0, 0] {
        head.extend(value.to_le_bytes());
    }
    let mut bits = core::ptr::null_mut();
    let dc = CreateCompatibleDC(0);
    let bitmap = CreateDIBSection(dc, head.as_ptr(), 0, &mut bits, 0, 0);
    let mut found = None;
    if bitmap != 0 && !bits.is_null() {
        let old = SelectObject(dc, bitmap);
        let area = Rect::sized(0, 0, wide, high);
        fill(dc, &area, 0xff_ffff);
        if draw(item, dc, &area) {
            // Eine Abfrage wartet, bis alles gemalt ist.
            GetObjectW(bitmap, gui::BITMAP_SIZE, [0u64; 4].as_mut_ptr().cast());
            found = Some(core::slice::from_raw_parts(bits, stride * high as usize).to_vec());
        }
        SelectObject(dc, old);
    }
    DeleteObject(bitmap);
    DeleteDC(dc);
    let bits = found?;
    let mut records: Vec<u8> = Vec::new();
    let mut record = |kind: u16, values: &[u16], data: &[u8]| {
        records.extend((3 + values.len() as u32 + data.len() as u32 / 2).to_le_bytes());
        records.extend(kind.to_le_bytes());
        records.extend(values.iter().flat_map(|value| value.to_le_bytes()));
        records.extend(data);
    };
    let (w, h) = (wide as u16, high as u16);
    record(0x20b, &[0, 0], &[]);
    record(0x20c, &[h, w], &[]);
    head.extend(bits);
    record(0xf43, &[0x20, 0xcc, 0, h, w, 0, 0, h, w, 0, 0], &head);
    record(0, &[], &[]);
    let mut file = Vec::new();
    for value in [1u16, 9, 0x300] {
        file.extend(value.to_le_bytes());
    }
    file.extend((9 + records.len() as u32 / 2).to_le_bytes());
    file.extend(0u16.to_le_bytes());
    file.extend((14 + head.len() as u32 / 2).to_le_bytes());
    file.extend(0u16.to_le_bytes());
    file.extend(records);
    Some(file)
}
/// Text eines Bereichs, in dem Objekte für sich selbst sprechen (SF_TEXTIZED)
pub unsafe fn spoken(handle: u64, range: Range<usize>) -> Vec<u16> {
    let inside = with(handle, |control| items(control)).unwrap_or_default();
    let words: Vec<_> = inside.iter().filter(|(at, _)| range.contains(at)).map(|(at, item)| (*at, words(item))).collect();
    drop(inside);
    sweep();
    with(handle, |control| {
        let range = range.start.min(control.document.len())..range.end.min(control.document.len());
        let (mut text, mut from) = (Vec::new(), range.start);
        for (at, words) in words.into_iter().filter(|(at, _)| range.contains(at)) {
            if let Some(words) = words {
                text.extend(control.document.shown(from..at, false));
                text.extend(words);
                from = at + 1;
            }
        }
        text.extend(control.document.shown(from..range.end, false));
        text
    }).unwrap_or_default()
}
unsafe fn words(item: &Item) -> Option<Vec<u16>> {
    let object = face(item.object, &OBJECT)?;
    let mut data = 0;
    let answer = call!(object.0, 10, 0 => u32, &mut data => *mut u64);
    let data = if answer == OK && data != 0 { Bound(data) } else { face(item.object, &DATA)? };
    Some(normalize(utf16(base::text::from_utf8(&until_zero(fetch(data.0, clipboard::TEXT)?)))))
}
fn until_zero(mut data: Vec<u8>) -> Vec<u8> {
    data.truncate(data.iter().position(|&byte| byte == 0).unwrap_or(data.len()));
    data
}

/// Größe, die das Objekt selbst nennt
unsafe fn own_extent(object: u64, aspect: u32) -> Option<(i32, i32)> {
    let mut size = [0i32; 2];
    let object = face(object, &OBJECT)?;
    (call!(object.0, 18, aspect => u32, size.as_mut_ptr() => *mut i32) == OK).then_some((size[0], size[1]))
}
/// Der Benutzer hat an dem Objekt gezogen.
pub unsafe fn resized(handle: u64) {
    let found = with(handle, |control| {
        let picture = control.chosen_picture()?;
        let item = picture.object.clone()?;
        let size = item.shown_sides(picture);
        Some((item, size))
    }).flatten();
    if let Some((item, size)) = found {
        if let Some(object) = face(item.object, &OBJECT) {
            call!(object.0, 17, item.aspect.load(SeqCst) => u32, [size.0, size.1].as_ptr() => *const i32);
        }
    }
    sweep();
}
/// Doppelklick: das Objekt tut, was es dabei tut. `message`: Nachricht, die dazu geführt hat
pub unsafe fn open(handle: u64, message: (u32, u64, i64)) -> bool {
    let found = with(handle, |control| {
        let range = control.selection();
        let item = item_of(control, range.start).filter(|_| range.len() == 1)?.clone();
        Some((control.area_at(range.start)?, range.start, item))
    }).flatten();
    let Some((area, at, item)) = found else { return false };
    if let Some(object) = face(item.object, &OBJECT) {
        // MSG: Fenster, Nachricht, zwei Werte, Zeit und Ort
        let message = [handle, message.0.into(), message.1, message.2 as u64, 0, 0];
        let answer = call!(object.0, 11, 0 => i32, message.as_ptr() => *const u64, item.site => u64, 0 => i32, handle => u64, &area => *const Rect);
        if (answer as i32) < 0 {
            let number = with(handle, |control| items(control).iter().position(|(place, _)| *place == at)).flatten();
            // EN_OLEOPFAILED: welches Objekt, was es tun sollte (OLEOP_DOVERB) und der Fehler
            notify(handle, 0x709, &[number.unwrap_or(0) as u32, 1, answer]);
        }
    }
    drop(item);
    sweep();
    true
}
/// Rechtsklick und Menütaste. `place` in Bildschirmpunkten, -1 heißt Tastatur. Das Programm nennt das Menü.
pub unsafe fn context_menu(handle: u64, place: i64) {
    let keyboard = place as i32 == -1;
    let mut point = Point { x: low(place), y: high(place) };
    let mut inner = point;
    ScreenToClient(handle, &mut inner);
    let mut hit = None;
    act(handle, false, |control| {
        let range = control.selection();
        if keyboard {
            hit = range.clone().find_map(|at| item_of(control, at).cloned());
            return None;
        }
        let at = control.under(inner.x, inner.y)?;
        hit = Some(item_of(control, at)?.clone());
        (range != (at..at + 1)).then(|| {
            control.choose(at, at + 1);
            None
        })
    });
    if let Some(callback) = callback(handle) {
        let Some((kind, range, area)) = with(handle, |control| {
            let range = control.seen();
            (selection_kind(control), [range.start as i32, range.end as i32], control.place(control.selection().start))
        }) else { return };
        if keyboard {
            point = Point { x: area.0, y: area.1.saturating_add(area.2) };
            host::to_screen(handle, &mut point);
        }
        let object = hit.as_ref().and_then(|item| face(item.object, &OBJECT));
        let mut menu = 0u64;
        let kind = kind | if keyboard { 0 } else { 0x2000 };
        let answer = call!(callback.0, 12, kind as u16 => u16, object.as_ref().map_or(0, |object| object.0) => u64, range.as_ptr() => *const i32, &mut menu => *mut u64);
        if answer == OK && menu != 0 {
            TrackPopupMenu(menu, 2, point.x, point.y, 0, GetParent(handle), core::ptr::null());
            DestroyMenu(menu);
        }
    }
    if hit.is_none() && !keyboard {
        // Neben einem Objekt geht die Schreibstelle mit, solange nichts gewählt ist.
        act(handle, false, |control| {
            let at = control.index_at(inner.x, inner.y);
            (control.selection().is_empty() && at != control.selection().start).then(|| {
                control.choose(at, at);
                None
            })
        });
    }
    drop(hit);
    sweep();
}

/// REOBJECT
#[repr(C)]
struct Info {
    size: u32,
    at: i32,
    class: Guid,
    object: nt::Word,
    storage: nt::Word,
    site: nt::Word,
    extent: (i32, i32),
    aspect: u32,
    flags: u32,
    user: u32,
}
/// Das gewählte Objekt (-1), das an einer Stelle (-2) oder eines mit Nummer
fn nth(control: &Control, number: i32, at: i32) -> Option<(usize, Arc<Item>)> {
    let mut all = items(control).into_iter();
    match number {
        -1 => {
            let range = control.selection();
            all.find(|(place, _)| range.contains(place))
        }
        -2 => all.find(|&(place, _)| place as i32 == at),
        _ => all.nth(usize::try_from(number).ok()?),
    }
}
unsafe fn item(this: *mut Field, number: i32) -> Option<Arc<Item>> {
    reach((*this).link, |control| nth(control, number, -1)).flatten().map(|(_, item)| item)
}

#[bridge::callback]
unsafe extern "system" fn client_site(this: *mut Field, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(site((*this).link));
    OK
}
unsafe extern "system" fn object_count(this: *mut Field) -> u32 {
    reach((*this).link, |control| items(control).len()).unwrap_or(0) as u32
}
unsafe extern "system" fn link_count(this: *mut Field) -> u32 {
    reach((*this).link, |control| items(control).iter().filter(|(_, item)| item.linked).count()).unwrap_or(0) as u32
}
unsafe extern "system" fn get_object(this: *mut Field, number: i32, target: *mut Info, wanted: u32) -> u32 {
    if target.is_null() || (*target).size != size_of::<Info>() as u32 {
        return INVALID;
    }
    let place = (*target).at;
    let Some(found) = reach((*this).link, |control| {
        let (at, item) = nth(control, number, place)?;
        let sides = item.shown_sides(control.document.picture(control.document.marks()[at])?);
        let chosen = control.selection() == (at..at + 1) || item.state.load(SeqCst) == LIVE;
        Some((at, item, sides, chosen))
    }) else { return GONE };
    let Some((at, item, extent, chosen)) = found else { return INVALID };
    let flags = item.flags.load(SeqCst) | if chosen { CHOSEN } else { 0 } | if item.state.load(SeqCst) == LIVE { ACTIVE } else { 0 } | if item.linked { IS_LINK } else { 0 };
    let part = |bit: u32, object: u64| if wanted & bit != 0 { object } else { 0 };
    let (object, storage, site) = (part(1, item.object), part(2, item.storage.load(SeqCst)), part(4, item.site));
    let class = item.class();
    [object, storage, site].into_iter().for_each(|object| hold(object));
    target.write(Info { size: size_of::<Info>() as u32, at: at as i32, class, object: object as nt::Word, storage: storage as nt::Word, site: site as nt::Word, extent, aspect: item.aspect.load(SeqCst), flags, user: item.user });
    drop(item);
    sweep();
    OK
}
unsafe extern "system" fn insert_object(this: *mut Field, info: *const Info) -> u32 {
    if info.is_null() {
        return INVALID;
    }
    let (info, link) = (info.read(), (*this).link);
    if info.site == 0 {
        return FAILED;
    }
    let full = |control: &Control| {
        let old = if info.at == -1 { control.selection().len() } else { 0 };
        control.document.len() - old + 1 > control.limit
    };
    match reach(link, |control| (control.plain, full(control))) {
        None => return GONE,
        Some((true, _)) => return FAILED,
        Some((_, true)) => return NO_MEMORY,
        _ => {}
    }
    if let Some(callback) = callback(link.handle) {
        let answer = call!(callback.0, 6, &info.class => *const Guid, client::sign(info.storage) => u64, -1 => i32);
        if answer != OK {
            return answer;
        }
    }
    let item = make_item(link, &info);
    let picture = Picture { kind: PictureKind::Wmf, size: (twips(item.sides().0), twips(item.sides().1)), object: Some(item), ..Picture::default() };
    let mut answer = GONE;
    act(link.handle, false, |control| {
        if control.serial != link.serial {
            return None;
        }
        answer = NO_MEMORY;
        if full(control) {
            return None;
        }
        answer = OK;
        let before = (control.anchor, control.caret);
        let at = info.at.max(0) as usize;
        if info.at != -1 {
            control.choose(at.min(control.document.len()), at.min(control.document.len()));
        }
        let mark = control.mark();
        let look = control.document.look(mark).clone();
        let mark = control.document.add_picture(picture, &look);
        let range = control.insert(Piece { text: vec![PICTURE], marks: vec![mark], paras: Vec::new() }, Kind::Other, true);
        if info.at != -1 {
            // Die Auswahl bleibt, wo sie war.
            control.document.chosen_before(before);
            let along = |place: usize| place + if place > range.start { range.len() } else { 0 };
            control.choose(along(before.0), along(before.1));
        }
        Some(Some(range))
    });
    sweep();
    answer
}
unsafe fn make_item(link: Link, info: &Info) -> Arc<Item> {
    // Jedes Objekt hat genau ein `IUnknown`, an dem man es erkennt.
    let object = face(client::sign(info.object), &UNKNOWN).map_or(0, |own| {
        hold(own.0);
        own.0
    });
    let linked = face(object, &LINKED).is_some();
    let (sink, mut view, mut advice) = (Bound(sink(link)), false, None);
    if let Some(face) = face(object, &VIEW) {
        call!(face.0, 7, info.aspect => u32, 2 => u32, sink.0 => u64);
        view = true;
    }
    if let Some(face) = face(object, &OBJECT) {
        let mut number = 0;
        advice = (call!(face.0, 19, sink.0 => u64, &mut number => *mut u32) == OK).then_some(number);
    }
    if let Some(face) = face(object, &RUNNABLE) {
        // SetContainedObject: Es lebt nur, solange das Feld es hält.
        call!(face.0, 7, 1 => i32);
    }
    let mut extent = info.extent;
    if extent.0 <= 0 && extent.1 <= 0 {
        extent = own_extent(object, info.aspect).filter(|&size| size != (0, 0)).unwrap_or((2000, 2000));
    }
    let number = NUMBER.fetch_add(1, SeqCst);
    [info.storage, info.site].into_iter().for_each(|object| hold(client::sign(object)));
    if (info.site as *const usize).read() == &raw const CLIENT as usize {
        (*(info.site as *const Site)).item.store(number, SeqCst);
    }
    Arc::new(Item { number, object, storage: client::sign(info.storage).into(), site: client::sign(info.site), class: info.class, linked, view, advice, aspect: info.aspect.into(),
        flags: (info.flags & GIVEN | if linked { LINK_THERE } else { 0 }).into(), user: info.user, extent: (extent.0.into(), extent.1.into()), state: IDLE.into() })
}
/// Andere Klassen kann hier niemand anmelden, also lässt sich nichts umwandeln.
unsafe extern "system" fn convert(_this: *mut Field, _number: i32, _class: *const Guid, _name: *const u8) -> u32 {
    INVALID
}
unsafe extern "system" fn activate_as(_this: *mut Field, _class: *const Guid, _other: *const Guid) -> u32 {
    NO_CLASS
}
unsafe extern "system" fn set_host_names(_this: *mut Field, _program: *const u8, _document: *const u8) -> u32 {
    OK
}
unsafe extern "system" fn set_link_available(this: *mut Field, number: i32, there: i32) -> u32 {
    let Some(item) = item(this, number).filter(|item| item.linked) else { return INVALID };
    if there != 0 { item.flags.fetch_or(LINK_THERE, SeqCst) } else { item.flags.fetch_and(!LINK_THERE, SeqCst) };
    OK
}
unsafe extern "system" fn set_aspect(this: *mut Field, number: i32, aspect: u32) -> u32 {
    let link = (*this).link;
    let Some(item) = item(this, number) else { return if reach(link, |_| ()).is_some() { INVALID } else { GONE } };
    let extent = own_extent(item.object, aspect).filter(|&size| size != (0, 0));
    item.aspect.store(aspect, SeqCst);
    act(link.handle, false, |control| {
        if control.serial != link.serial {
            return None;
        }
        let (at, _) = numbered(control, item.number)?;
        if let Some((wide, high)) = extent {
            item.extent.0.store(wide, SeqCst);
            item.extent.1.store(high, SeqCst);
            control.document.change_pictures(|picture| {
                if picture.object.as_ref().is_some_and(|other| other.number == item.number) {
                    picture.size = (twips(wide), twips(high));
                }
            });
            control.rebreak();
        }
        control.modified = true;
        Some(Some(at..at + 1))
    });
    drop(item);
    sweep();
    OK
}
/// Das Programm braucht den Speicher für sich.
unsafe extern "system" fn hands_off(this: *mut Field, number: i32) -> u32 {
    let Some(item) = item(this, number) else { return INVALID };
    // Dem Objekt selbst sagt es das Programm.
    release(item.storage.swap(0, SeqCst));
    OK
}
#[bridge::callback]
unsafe extern "system" fn save_completed(this: *mut Field, number: i32, storage: u64) -> u32 {
    let Some(item) = item(this, number) else { return INVALID };
    if storage != 0 {
        hold(storage);
        release(item.storage.swap(storage, SeqCst));
    }
    OK
}
unsafe extern "system" fn deactivate_now(this: *mut Field) -> u32 {
    if reach((*this).link, |_| ()).is_some() {
        deactivate((*this).link.handle);
        sweep();
    }
    OK
}
unsafe extern "system" fn field_help(_this: *mut Field, _on: i32) -> u32 {
    OK
}
#[bridge::callback]
unsafe extern "system" fn clipboard_data(this: *mut Field, range: *const [i32; 2], _purpose: u32, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(0);
    let link = (*this).link;
    let asked = (!range.is_null()).then(|| range.read_unaligned());
    if asked.is_some_and(|[from, to]| to >= 0 && from > to) {
        return INVALID;
    }
    let Some(range) = reach(link, |control| asked.map_or(control.selection(), |asked| control.range(asked))) else { return GONE };
    match data_of(link, range) {
        Ok(object) => {
            target.write(object);
            OK
        }
        Err(error) => error,
    }
}
/// Ein Bereich als `IDataObject`. 0: Er ist leer.
pub unsafe fn data_of(link: Link, range: Range<usize>) -> Result<u64, u32> {
    if range.is_empty() {
        return Ok(0);
    }
    render(link.handle, Some(range.clone()));
    let Some(formats) = reach(link, |control| {
        let document = &control.document;
        let range = range.start.min(document.len())..range.end.min(document.len());
        // Aus einem Kennwortfeld kommt nichts heraus.
        if control.password != 0 {
            return Vec::new();
        }
        let zero = |mut data: Vec<u8>| {
            data.push(0);
            data
        };
        let mut formats = Vec::new();
        if !control.plain {
            let piece = document.extract(range.clone());
            let bare = zero(rtf::write_with(document, &piece, None, false));
            formats = vec![(clipboard::rtf(), zero(rtf::write(document, &piece, None))), (named("Rich Text Format Without Objects"), bare.clone()), (named("RTF As Text"), bare)];
        }
        // Ein Objekt allein ist kein Text.
        if !range.clone().all(|at| item_of(control, at).is_some()) {
            let text = with_line_feeds(&document.shown(range, false));
            formats.push((clipboard::TEXT, zero(utf8(from_utf16(&text)).collect())));
            formats.push((clipboard::UNICODE, text.iter().chain(&[0]).flat_map(|unit| unit.to_le_bytes()).collect()));
        }
        formats
    }) else { return Err(GONE) };
    if formats.is_empty() {
        return Err(DENIED);
    }
    Ok(data(formats.into_iter().map(|(format, data)| (format, Some(data))).collect(), 0))
}
unsafe fn named(name: &str) -> u32 {
    RegisterClipboardFormatW(wide(name).as_ptr())
}
#[bridge::callback]
unsafe extern "system" fn import_data(this: *mut Field, source: u64, format: u16, _icon: u64) -> u32 {
    let link = (*this).link;
    match reach(link, |control| control.writable()) {
        None => return OK,
        Some(false) => return DENIED,
        _ => {}
    }
    if source == 0 {
        paste(link.handle, format.into(), (0x302, 0, 0));
        return OK;
    }
    if take(link, source, format.into()) { OK } else { NO_FORMAT }
}
/// Fügt das Beste ein, was `source` anbietet.
pub unsafe fn take(link: Link, source: u64, format: u32) -> bool {
    let rich = reach(link, |control| !control.plain && control.multi).unwrap_or(false);
    let same = |control: &Control| control.serial == link.serial;
    for kind in [clipboard::rtf(), clipboard::UNICODE, clipboard::TEXT, clipboard::DIB] {
        if format != 0 && format != kind || !rich && ![clipboard::UNICODE, clipboard::TEXT].contains(&kind) {
            continue;
        }
        let Some(data) = fetch(source, kind) else { continue };
        let done = act(link.handle, true, |control| {
            if !same(control) {
                return None;
            }
            let start = control.selection().start;
            if kind == clipboard::rtf() {
                return control.load_rtf(&data, true).then(|| Some(start..control.caret));
            }
            if kind == clipboard::DIB {
                let picture = Picture::new(PictureKind::Dib, data, (0, 0), control.document.room());
                return (!picture.pixels.is_empty()).then(|| Some(control.insert_picture(picture)));
            }
            let text: Vec<u16> = if kind == clipboard::UNICODE {
                data.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).take_while(|&unit| unit != 0).collect()
            } else {
                utf16(base::text::from_utf8(&until_zero(data))).collect()
            };
            Some(Some(control.insert_text(normalize(text), Kind::Paste, true)))
        });
        if done {
            return true;
        }
    }
    false
}

/// FORMATETC
#[repr(C)]
#[derive(Clone, Copy)]
struct Format {
    format: u16,
    device: nt::Word,
    aspect: u32,
    index: i32,
    medium: u32,
}
impl Format {
    fn new(format: u32) -> Self {
        Format { format: format as u16, device: 0, aspect: 1, index: -1, medium: 1 }
    }
}
/// STGMEDIUM
#[repr(C)]
#[derive(Default)]
struct Medium {
    kind: u32,
    block: nt::Word,
    owner: nt::Word,
}
/// Holt Daten aus einem fremden `IDataObject`.
pub unsafe fn fetch(source: u64, format: u32) -> Option<Vec<u8>> {
    let format = Format::new(format);
    if call!(source, 5, &format => *const Format) != OK {
        return None;
    }
    let mut medium = Medium::default();
    if call!(source, 3, &format => *const Format, &mut medium => *mut Medium) as i32 != 0 || medium.kind != 1 {
        return None;
    }
    let data = clipboard::read_block(client::sign(medium.block));
    if medium.owner != 0 { release(client::sign(medium.owner)) } else if medium.block != 0 { GlobalFree(client::sign(medium.block)); }
    data
}
/// Text aus einem fremden `IDataObject`
pub unsafe fn fetch_text(source: u64) -> Option<Vec<u16>> {
    if let Some(data) = fetch(source, clipboard::UNICODE) {
        return Some(data.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).take_while(|&unit| unit != 0).collect());
    }
    fetch(source, clipboard::TEXT).map(|data| utf16(base::text::from_utf8(&until_zero(data))).collect())
}
/// `IDataObject` mit fertigen Daten. Ohne Daten stehen sie in der Zwischenablage.
#[repr(C)]
struct Data {
    table: &'static Table<12>,
    count: AtomicU32,
    formats: Vec<(u32, Option<Vec<u8>>)>,
    window: u64,
}
static DATA_TABLE: Table<12> = table![data_query, data_hold, data_release, data_get, refuse::<3>, data_has, refuse::<3>, data_set, data_formats, no_advice::<5>, no_advice::<2>, no_advice::<2>];
counted!(Data, data_hold, data_release);
fn data(formats: Vec<(u32, Option<Vec<u8>>)>, window: u64) -> u64 {
    Box::into_raw(Box::new(Data { table: &DATA_TABLE, count: AtomicU32::new(1), formats, window })) as u64
}
/// `QueryInterface` für Objekte mit einer Schnittstelle
pub unsafe fn single(this: u64, own: &Guid, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    let known = *kind == UNKNOWN || *kind == *own;
    result.write(if known { this } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    hold(this);
    OK
}
#[bridge::callback]
unsafe extern "system" fn data_query(this: *mut Data, kind: *const Guid, result: *mut u64) -> u32 {
    single(this as u64, &DATA, kind, result)
}
unsafe fn offered(this: *mut Data, format: *const Format) -> Option<&'static (u32, Option<Vec<u8>>)> {
    let format = format.as_ref().filter(|format| format.medium & 1 != 0)?;
    (&(*this).formats).iter().find(|(number, _)| *number == format.format.into())
}
unsafe extern "system" fn data_get(this: *mut Data, format: *const Format, medium: *mut Medium) -> u32 {
    if format.is_null() || medium.is_null() {
        return INVALID;
    }
    medium.write(Medium::default());
    let Some((format, data)) = offered(this, format) else { return NO_FORMAT };
    let live = if data.is_none() { clipboard::get((*this).window, *format) } else { None };
    let Some(data) = data.as_ref().or(live.as_ref()) else { return NO_FORMAT };
    let block = clipboard::new_block(data);
    if block == 0 {
        return NO_MEMORY;
    }
    medium.write(Medium { kind: 1, block: block as nt::Word, owner: 0 });
    OK
}
unsafe extern "system" fn data_has(this: *mut Data, format: *const Format) -> u32 {
    if format.is_null() { INVALID } else if offered(this, format).is_some() { OK } else { NO_FORMAT }
}
unsafe extern "system" fn data_set(_this: *mut Data, _format: *const Format, _medium: *const Medium, _yours: i32) -> u32 {
    FAILED
}
#[bridge::callback]
unsafe extern "system" fn data_formats(this: *mut Data, direction: u32, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    // Hineinschreiben kann man nichts.
    target.write(if direction == 1 { formats((&(*this).formats).iter().map(|&(format, _)| Format::new(format)).collect(), 0) } else { 0 });
    OK
}
unsafe extern "system" fn no_advice<const N: usize>(_: nt::Values<N>) -> u32 {
    NO_ADVICE
}
/// `IEnumFORMATETC`
#[repr(C)]
struct Formats {
    table: &'static Table<7>,
    count: AtomicU32,
    all: Vec<Format>,
    at: AtomicU32,
}
static FORMATS_TABLE: Table<7> = table![formats_query, formats_hold, formats_release, formats_next, formats_skip, formats_reset, formats_clone];
counted!(Formats, formats_hold, formats_release);
fn formats(all: Vec<Format>, at: u32) -> u64 {
    Box::into_raw(Box::new(Formats { table: &FORMATS_TABLE, count: AtomicU32::new(1), all, at: at.into() })) as u64
}
#[bridge::callback]
unsafe extern "system" fn formats_query(this: *mut Formats, kind: *const Guid, result: *mut u64) -> u32 {
    single(this as u64, &FORMATS, kind, result)
}
unsafe extern "system" fn formats_next(this: *mut Formats, count: u32, target: *mut Format, done: *mut u32) -> u32 {
    if done.is_null() && count != 1 {
        return INVALID;
    }
    let at = (*this).at.load(SeqCst);
    let part = (&(*this).all).get(at as usize..).unwrap_or_default();
    let found = part.len().min(count as usize);
    if found > 0 && target.is_null() {
        return INVALID;
    }
    part[..found].iter().enumerate().for_each(|(i, format)| target.add(i).write(*format));
    (*this).at.store(at + found as u32, SeqCst);
    if !done.is_null() {
        done.write(found as u32);
    }
    if found == count as usize { OK } else { NO }
}
unsafe extern "system" fn formats_skip(this: *mut Formats, count: u32) -> u32 {
    let (at, all) = ((*this).at.load(SeqCst), (&(*this).all).len() as u32);
    (*this).at.store(at.saturating_add(count).min(all), SeqCst);
    if count <= all - at { OK } else { NO }
}
unsafe extern "system" fn formats_reset(this: *mut Formats) -> u32 {
    (*this).at.store(0, SeqCst);
    OK
}
#[bridge::callback]
unsafe extern "system" fn formats_clone(this: *mut Formats, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(formats((*this).all.clone(), (*this).at.load(SeqCst)));
    OK
}

/// Fragt das Programm, ob es einfügen lässt, was in der Zwischenablage liegt. Liefert das Format oder, wenn das Feld nichts
/// mehr tun soll, ob das Programm einverstanden war.
/// `really`: Es geschieht jetzt, sonst fragt nur jemand, ob es ginge.
pub unsafe fn accept(handle: u64, format: u64, really: bool) -> Result<u64, bool> {
    let Some(callback) = callback(handle) else { return Ok(format) };
    let kinds = [clipboard::rtf(), clipboard::UNICODE, clipboard::TEXT, clipboard::DIB];
    let there = kinds.into_iter().filter(|&kind| IsClipboardFormatAvailable(kind) != 0).map(|kind| (kind, None)).collect();
    let source = Bound(data(there, handle));
    let mut wanted = format as u16;
    // RECO_PASTE ist 0.
    match call!(callback.0, 8, source.0 => u64, &mut wanted => *mut u16, 0 => u32, really.into() => i32, 0 => u64) {
        OK | NOT_IMPLEMENTED => Ok(wanted.into()),
        // Es hat selbst eingefügt oder nachgesehen.
        answer => Err(answer as i32 >= 0),
    }
}
/// Kann das Feld etwas davon brauchen, was gezogen wird? Das Programm darf mitreden (RECO_DROP).
pub unsafe fn acceptable(source: u64, handle: u64, really: bool) -> bool {
    if source == 0 {
        return false;
    }
    let Some((rich, multi)) = with(handle, |control| (!control.plain, control.multi)) else { return false };
    let offers = |kind: u32| call!(source, 5, &Format::new(kind) => *const Format) == OK;
    let fine = [clipboard::UNICODE, clipboard::TEXT].into_iter().any(offers) || rich && multi && [clipboard::rtf(), clipboard::DIB].into_iter().any(offers);
    let Some(callback) = callback(handle) else { return fine };
    let mut wanted = 0u16;
    match call!(callback.0, 8, source => u64, &mut wanted => *mut u16, 1 => u32, really.into() => i32, 0 => u64) {
        OK | NOT_IMPLEMENTED => fine,
        // Es hat selbst eingefügt oder will nicht.
        _ => false,
    }
}
/// Lässt das Programm beim Ziehen über Kopieren oder Verschieben entscheiden (`GetDragDropEffect`).
pub unsafe fn choose_effect(handle: u64, dragging: bool, keys: u32, effect: *mut u32) {
    if let Some(callback) = callback(handle) {
        call!(callback.0, 11, dragging.into() => i32, keys => u32, effect => *mut u32);
    }
}
/// Fragt das Programm beim Kopieren (1) und Ausschneiden (2) nach eigenen Daten: Text, RTF und Bitmap
pub unsafe fn own_data(handle: u64, purpose: u32) -> Option<(Vec<u16>, Option<Vec<u8>>, Option<Vec<u8>>)> {
    let callback = callback(handle)?;
    let range = with(handle, |control| control.seen())?;
    let mut source = 0;
    let answer = call!(callback.0, 10, [range.start as i32, range.end as i32].as_ptr() => *const i32, purpose => u32, &mut source => *mut u64);
    if answer != OK || source == 0 {
        return None;
    }
    let source = Bound(source);
    let text = fetch(source.0, clipboard::UNICODE).map(|data| data.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).take_while(|&unit| unit != 0).collect());
    Some((text.unwrap_or_default(), fetch(source.0, clipboard::rtf()).map(until_zero), fetch(source.0, clipboard::DIB)))
}

/// `IAdviseSink`: Ein Objekt sagt, dass es anders aussieht.
#[repr(C)]
struct Sink {
    table: &'static Table<8>,
    count: AtomicU32,
    link: Link,
}
static SINK_TABLE: Table<8> = table![sink_query, sink_hold, sink_release, sink_ignore, sink_view, sink_ignore, sink_ignore, sink_ignore];
counted!(Sink, sink_hold, sink_release);
fn sink(link: Link) -> u64 {
    Box::into_raw(Box::new(Sink { table: &SINK_TABLE, count: AtomicU32::new(1), link })) as u64
}
#[bridge::callback]
unsafe extern "system" fn sink_query(this: *mut Sink, kind: *const Guid, result: *mut u64) -> u32 {
    single(this as u64, &SINK, kind, result)
}
unsafe extern "system" fn sink_ignore() {}
unsafe extern "system" fn sink_view(this: *mut Sink, _aspect: u32, _index: i32) {
    if reach((*this).link, |_| ()).is_some() {
        repaint((*this).link.handle);
    }
}

/// Platz für ein Objekt: `IOleClientSite` und `IOleInPlaceSite`. Erst beim Einfügen gehört er zu einem.
#[repr(C)]
struct Site {
    client: &'static Table<9>,
    in_place: &'static Table<15>,
    count: AtomicU32,
    link: Link,
    /// Nummer des Objekts, 0 = noch keins
    item: AtomicU32,
}
static CLIENT: Table<9> = table![site_query, site_hold, site_release, save_object, get_moniker, get_container, refuse::<1>, on_show_window, refuse::<1>];
static PLACE: Table<15> = table![place_query, place_hold, place_release, get_window, place_help, can_activate, on_activate, on_ui_activate, window_context,
    refuse::<3>, on_ui_deactivate, on_deactivate, discard_undo, deactivate_and_undo, on_position];
counted!(Site, site_hold, site_release);
fn site(link: Link) -> u64 {
    Box::into_raw(Box::new(Site { client: &CLIENT, in_place: &PLACE, count: AtomicU32::new(1), link, item: AtomicU32::new(0) })) as u64
}
impl Site {
    unsafe fn find(&self) -> Option<(usize, Arc<Item>)> {
        let number = self.item.load(SeqCst);
        reach(self.link, |control| numbered(control, number)).flatten()
    }
}
#[bridge::callback]
unsafe extern "system" fn site_query(this: *mut Site, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    let kind = *kind;
    if kind == CALLBACK {
        // Der Rückruf des Programms selbst. Ohne einen ist die Antwort trotzdem ja, so ist es auch bei Windows.
        let found = reach((*this).link, |_| ()).and_then(|_| callback((*this).link.handle));
        result.write(found.as_ref().map_or(0, |found| found.0));
        core::mem::forget(found);
        return OK;
    }
    let place = if [UNKNOWN, CLIENT_SITE].contains(&kind) { this as u64 } else if [WINDOW, IN_PLACE_SITE].contains(&kind) { this as u64 + crate::STEP } else { 0 };
    result.write(place);
    if place == 0 {
        return NO_INTERFACE;
    }
    site_hold(this);
    OK
}
unsafe extern "system" fn save_object(this: *mut Site) -> u32 {
    let Some((_, item)) = (*this).find() else { return UNEXPECTED };
    let storage = item.storage.load(SeqCst);
    if storage == 0 {
        return UNEXPECTED;
    }
    let Some(stored) = face(item.object, &STORED) else { return UNEXPECTED };
    hold(storage);
    let storage = Bound(storage);
    let answer = call!(stored.0, 7, storage.0 => u64, 1 => i32);
    call!(stored.0, 8, 0 => u64);
    answer
}
#[bridge::callback]
unsafe extern "system" fn get_moniker(_this: *mut Site, _assign: u32, _which: u32, target: *mut u64) -> u32 {
    nothing(target, NOT_IMPLEMENTED)
}
#[bridge::callback]
unsafe extern "system" fn get_container(_this: *mut Site, target: *mut u64) -> u32 {
    nothing(target, NO_INTERFACE)
}
unsafe fn nothing(target: *mut u64, answer: u32) -> u32 {
    if target.is_null() {
        return NULL_POINTER;
    }
    target.write(0);
    answer
}
/// Das Objekt ist in einem eigenen Fenster offen oder wieder zu.
unsafe extern "system" fn on_show_window(this: *mut Site, open: i32) -> u32 {
    if let Some((_, item)) = (*this).find() {
        if open != 0 { item.flags.fetch_or(IS_OPEN, SeqCst) } else { item.flags.fetch_and(!IS_OPEN, SeqCst) };
        repaint((*this).link.handle);
    }
    OK
}

/// Vom Zeiger auf `IOleInPlaceSite` zum ganzen Platz
unsafe fn seat(place: u64) -> &'static Site {
    &*((place - crate::STEP) as *const Site)
}
#[bridge::callback]
unsafe extern "system" fn place_query(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    wide_site_query((this - size_of::<nt::Word>() as u64) as *mut Site, kind, result)
}
#[bridge::callback]
unsafe extern "system" fn place_hold(this: u64) -> u32 {
    site_hold((this - size_of::<nt::Word>() as u64) as *mut Site)
}
#[bridge::callback]
unsafe extern "system" fn place_release(this: u64) -> u32 {
    site_release((this - size_of::<nt::Word>() as u64) as *mut Site)
}
#[bridge::callback]
unsafe extern "system" fn get_window(this: u64, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    if seat(this).find().is_none() {
        return UNEXPECTED;
    }
    target.write(seat(this).link.handle);
    OK
}
#[bridge::callback]
unsafe extern "system" fn place_help(this: u64, _on: i32) -> u32 {
    if seat(this).find().is_some() { OK } else { UNEXPECTED }
}
#[bridge::callback]
unsafe extern "system" fn can_activate(this: u64) -> u32 {
    if seat(this).find().is_none() {
        return UNEXPECTED;
    }
    if callback(seat(this).link.handle).is_some() { OK } else { NO }
}
#[bridge::callback]
unsafe extern "system" fn on_activate(_this: u64) -> u32 {
    OK
}
#[bridge::callback]
unsafe extern "system" fn on_ui_activate(this: u64) -> u32 {
    let (Some((_, item)), Some(callback)) = (seat(this).find(), callback(seat(this).link.handle)) else { return UNEXPECTED };
    item.state.store(LIVE, SeqCst);
    call!(callback.0, 5, 0 => i32)
}
/// Fenster des Programms, Platz des Objekts und sichtbarer Bereich
#[bridge::callback]
unsafe extern "system" fn window_context(this: u64, frame: *mut u64, document: *mut u64, place: *mut Rect, clip: *mut Rect, info: *mut u32) -> u32 {
    if [frame, document].into_iter().any(|target| target.is_null()) || place.is_null() || clip.is_null() || info.is_null() {
        return INVALID;
    }
    frame.write(0);
    document.write(0);
    let handle = seat(this).link.handle;
    let (Some((at, _)), Some(callback)) = (seat(this).find(), callback(handle)) else { return UNEXPECTED };
    let answer = call!(callback.0, 4, frame => *mut u64, document => *mut u64, info => *mut u32);
    if answer == OK {
        place.write(with(handle, |control| (at < control.document.len()).then(|| control.area_at(at)).flatten()).flatten().unwrap_or_default());
        clip.write(size(handle));
    }
    answer
}
#[bridge::callback]
unsafe extern "system" fn on_ui_deactivate(this: u64, _undoable: i32) -> u32 {
    let handle = seat(this).link.handle;
    let (Some(_), Some(callback)) = (seat(this).find(), callback(handle)) else { return UNEXPECTED };
    let answer = call!(callback.0, 5, 1 => i32);
    deactivate(handle);
    answer
}
#[bridge::callback]
unsafe extern "system" fn on_deactivate(this: u64) -> u32 {
    let Some((_, item)) = seat(this).find() else { return UNEXPECTED };
    item.state.store(IDLE, SeqCst);
    OK
}
#[bridge::callback]
unsafe extern "system" fn discard_undo(_this: u64) -> u32 {
    OK
}
#[bridge::callback]
unsafe extern "system" fn deactivate_and_undo(this: u64) -> u32 {
    if seat(this).find().is_none() {
        return UNEXPECTED;
    }
    deactivate(seat(this).link.handle);
    OK
}
#[bridge::callback]
unsafe extern "system" fn on_position(this: u64, area: *const Rect) -> u32 {
    if area.is_null() {
        return INVALID;
    }
    let Some((_, item)) = seat(this).find() else { return UNEXPECTED };
    let Some(place) = face(item.object, &IN_PLACE) else { return NO_INTERFACE };
    call!(place.0, 7, area => *const Rect, &size(seat(this).link.handle) => *const Rect)
}
