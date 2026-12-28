// SPDX-License-Identifier: GPL-2.0-or-later
//! `IFileOpenDialog` und `IFileSaveDialog`: derselbe Dialog als COM-Objekt
//!
//! Zusätzliche Steuerelemente sind Texte, Kästchen, Knöpfe und Felder. Auswahlfelder, Menüs und
//! Gruppen von Optionen lehnt er ab.
use crate::{chars::Char, file::*, *};
use alloc::{boxed::Box, string::String, vec::Vec};
use base::text::from_utf16;
use com::*;
use core::sync::atomic::Ordering::SeqCst;
use gui::*;

const MODAL_WINDOW: Guid = guid(0xb4db_1657, 0x70d7, 0x485e, [0x8e, 0x3e, 0x6f, 0xcb, 0x5a, 0x5c, 0x18, 0x02]);
const DIALOG: Guid = guid(0x42f8_5136, 0xdb7e, 0x439c, [0x85, 0xf1, 0xe4, 0x07, 0x5d, 0x13, 0x5f, 0xc8]);
const OPEN: Guid = guid(0xd57c_7288, 0xd4ad, 0x4768, [0xbe, 0x02, 0x9d, 0x96, 0x95, 0x32, 0xd9, 0x60]);
const SAVE: Guid = guid(0x84bc_cd23, 0x5fde, 0x4cdb, [0xae, 0xa4, 0xaf, 0x64, 0xb8, 0x3d, 0x78, 0xab]);
const CUSTOMIZE: Guid = guid(0xe6fd_d21a, 0x163f, 0x4975, [0x9c, 0x8c, 0xa6, 0x9f, 0x1b, 0xa3, 0x70, 0x34]);
const OLE_WINDOW: Guid = guid(0x114, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const CONTROL_EVENTS: Guid = guid(0x3611_6642, 0xd713, 0x4b97, [0x9b, 0x83, 0x74, 0x84, 0xa9, 0xd0, 0x04, 0x33]);
const CANCELLED: u32 = 0x8007_04c7;
const PICK_FOLDERS: u32 = 0x20;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Text,
    Check,
    Button,
    Edit,
}
#[derive(Clone)]
pub struct Control {
    number: u32,
    pub kind: Kind,
    pub text: Vec<u16>,
    checked: bool,
    /// Bit 0: bedienbar, Bit 1: sichtbar
    state: u32,
}
/// Nummer des ersten eigenen Steuerelements im Dialog
pub const FIRST: i32 = 100;

/// So weit liegen die Schnittstellen auseinander.
const STEP: u64 = size_of::<nt::Word>() as u64;
#[repr(C)]
pub struct Object {
    /// Drei Schnittstellen. Wer die zweite oder dritte hat, zeigt einen oder zwei Zeiger weiter.
    main: *const *const (),
    custom: *const *const (),
    window: *const *const (),
    count: AtomicU32,
    files: Files,
    /// Solange der Dialog offen ist
    handle: u64,
    shown: bool,
    options: u32,
    title: Vec<u16>,
    ok: Vec<u16>,
    label: Vec<u16>,
    default_folder: Vec<u16>,
    listeners: Vec<(u32, u64)>,
    cookie: u32,
    controls: Vec<Control>,
    /// Mit `Close` beendet
    closed: Option<u32>,
}

macro_rules! table {
    ($($method:expr),* $(,)?) => { Table([$($method as *const ()),*]) };
}
macro_rules! main_table {
    ($($more:expr),*) => { table!(query_at::<0>, hold_at::<0>, release_at::<0>, show, set_types, set_type, get_type, advise,
        unadvise, set_options, get_options, set_default_folder, set_folder, get_folder, get_selection, set_name, get_name,
        set_title, set_ok, set_label, get_result, add_place, set_extension, close, accept_any::<2>, accept_any::<1>, refuse::<2>, $($more),*) };
}
static OPEN_TABLE: Table<29> = main_table!(get_results, get_results);
static SAVE_TABLE: Table<32> = main_table!(set_save_as, refuse::<2>, refuse::<3>, refuse::<2>, refuse::<5>);
static CUSTOM_TABLE: Table<30> = table!(query_at::<STEP>, hold_at::<STEP>, release_at::<STEP>, refuse::<2>, refuse::<3>, add_button, refuse::<2>,
    refuse::<2>, add_check, add_edit, add_separator, add_text, set_control_label, get_state, set_state, get_edit, set_edit,
    get_check, set_check, refuse::<4>, refuse::<3>, refuse::<2>, refuse::<4>, refuse::<4>, refuse::<3>, refuse::<3>, start_group, accept_any::<1>, accept_any::<2>, refuse::<4>);
static WINDOW_TABLE: Table<5> = table!(query_at::<{ 2 * STEP }>, hold_at::<{ 2 * STEP }>, release_at::<{ 2 * STEP }>, get_window, refuse::<2>);

/// Für `CoCreateInstance` in ole32
///
/// # Safety
/// `kind` und `result` müssen gültig sein.
#[bridge::export]
pub unsafe extern "system" fn NyuFileDialog(save: i32, kind: *const Guid, result: *mut u64) -> u32 {
    let save = save != 0;
    // Pfad muss es geben, dazu beim Speichern vor dem Ersetzen fragen, beim Öffnen muss es die Datei geben.
    let options = 0x808 | if save { OVERWRITE | 0x8000 } else { MUST_EXIST };
    let object = Box::into_raw(Box::new(Object {
        main: if save { SAVE_TABLE.0.as_ptr() } else { OPEN_TABLE.0.as_ptr() }, custom: CUSTOM_TABLE.0.as_ptr(),
        window: WINDOW_TABLE.0.as_ptr(), count: AtomicU32::new(1), files: Files::new(save), handle: 0, shown: false, options,
        title: Vec::new(), ok: Vec::new(), label: Vec::new(), default_folder: Vec::new(), listeners: Vec::new(), cookie: 0,
        controls: Vec::new(), closed: None,
    }));
    (*object).files.object = object;
    let answer = wide_query_at::<0>(object as u64, kind, result);
    release_at::<0>((object as u64) as nt::Word);
    answer
}
#[bridge::callback]
unsafe extern "system" fn query_at<const N: u64>(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    let object = this - N;
    let own = if (*(object as *const Object)).files.save { SAVE } else { OPEN };
    let kind = kind.read();
    let found = match kind {
        UNKNOWN | MODAL_WINDOW | DIALOG => object,
        CUSTOMIZE => object + STEP,
        OLE_WINDOW => object + 2 * STEP,
        _ if kind == own => object,
        _ => 0,
    };
    result.write(found);
    if found == 0 {
        return NO_INTERFACE;
    }
    hold_at::<0>(object as nt::Word);
    OK
}
#[bridge::callback]
unsafe extern "system" fn hold_at<const N: u64>(this: u64) -> u32 {
    (*((this - N) as *const Object)).count.fetch_add(1, SeqCst) + 1
}
#[bridge::callback]
unsafe extern "system" fn release_at<const N: u64>(this: u64) -> u32 {
    let object = (this - N) as *mut Object;
    let left = drop_count(&(*object).count);
    if left == 0 {
        let object = Box::from_raw(object);
        object.listeners.iter().for_each(|&(_, listener)| release(listener));
    }
    left
}
unsafe extern "system" fn accept_any<const N: usize>(_: nt::Values<N>) -> u32 {
    OK
}

// ---- Was der Dialog unterwegs meldet ----

type Told = unsafe extern "system" fn(nt::Word, nt::Word) -> u32;
type Asked = unsafe extern "system" fn(nt::Word, nt::Word, nt::Word) -> u32;
type Answered = unsafe extern "system" fn(nt::Word, nt::Word, nt::Word, *mut u32) -> u32;
/// Ruft alle, die sich angemeldet haben. Sie dürfen sich dabei auch abmelden.
unsafe fn tell(object: *mut Object, mut work: impl FnMut(u64)) {
    let listeners: Vec<u64> = (&(*object).listeners).iter().map(|&(_, listener)| listener).collect();
    listeners.iter().for_each(|&listener| hold(listener));
    for listener in listeners {
        work(listener);
        release(listener);
    }
}
pub unsafe fn opened(object: *mut Object, dialog: u64) {
    (*object).handle = dialog;
    for (at, control) in (&(*object).controls).clone().into_iter().enumerate() {
        let window = GetDlgItem(dialog, FIRST + at as i32);
        SetWindowTextW(window, with_zero(&control.text).as_ptr());
        if control.kind == Kind::Check {
            SendMessageW(window, 0xf1, control.checked.into(), 0);
        }
        show_state(window, control.state);
    }
    if !(&(*object).label).is_empty() {
        SetDlgItemTextW(dialog, LABEL, with_zero(&(*object).label).as_ptr());
    }
    type_changed(object);
    folder_changing(object, &(&(*object).files.folder).clone());
    folder_changed(object);
    selection_changed(object);
}
unsafe fn show_state(window: u64, state: u32) {
    EnableWindow(window, (state & 1).cast_signed());
    ShowWindow(window, if state & 2 != 0 { 5 } else { 0 });
}
unsafe fn simple(object: *mut Object, number: usize) {
    tell(object, |listener| {
        method::<Told>(listener, number)(listener as nt::Word, (object as u64) as nt::Word);
    });
}
pub unsafe fn folder_changed(object: *mut Object) {
    simple(object, 5);
}
pub unsafe fn selection_changed(object: *mut Object) {
    simple(object, 6);
}
pub unsafe fn type_changed(object: *mut Object) {
    simple(object, 8);
}
/// Darf es in diesen Ordner gehen?
pub unsafe fn folder_changing(object: *mut Object, folder: &[u16]) -> bool {
    let (item, mut free) = (item(folder), true);
    tell(object, |listener| {
        let answer = method::<Asked>(listener, 4)(listener as nt::Word, (object as u64) as nt::Word, item as nt::Word);
        free &= answer as i32 >= 0 || answer == NOT_IMPLEMENTED;
    });
    release(item);
    free
}
/// Antwort auf eine vorhandene Datei: `None`, wenn der Dialog selbst fragen soll
pub unsafe fn overwrite(object: *mut Object, path: &[u16]) -> Option<bool> {
    let (item, mut result) = (item(path), None);
    tell(object, |listener| {
        let mut answer = 0;
        if method::<Answered>(listener, 9)(listener as nt::Word, (object as u64) as nt::Word, item as nt::Word, &mut answer) == OK {
            result = [None, Some(true), Some(false)].get(answer as usize).copied().flatten().or(result);
        }
    });
    release(item);
    result
}
pub unsafe fn chosen(object: *mut Object) -> bool {
    let mut free = true;
    tell(object, |listener| {
        let answer = method::<Told>(listener, 3)(listener as nt::Word, (object as u64) as nt::Word);
        free &= answer == OK || answer == NOT_IMPLEMENTED;
    });
    free
}
/// Etwas ist mit einem der eigenen Steuerelemente passiert.
pub unsafe fn touched(object: *mut Object, at: usize, code: u64) {
    let Some(control) = (&(*object).controls).get(at).cloned() else { return };
    let window = GetDlgItem((*object).handle, FIRST + at as i32);
    let checked = SendMessageW(window, 0xf0, 0, 0) == 1;
    let (number, value) = match (control.kind, code) {
        (Kind::Check, 0) => (5, i32::from(checked)),
        (Kind::Button, 0) => (4, 0),
        (Kind::Edit, 0x300) => {
            let text = item_text((*object).handle, FIRST + at as i32);
            (&mut (*object).controls)[at].text = text;
            return;
        }
        _ => return,
    };
    (&mut (*object).controls)[at].checked = checked;
    tell(object, |listener| {
        let mut events = 0;
        if query(listener, &CONTROL_EVENTS, &mut events) == OK && events != 0 {
            let own = (object as u64 + STEP) as nt::Word;
            // Knöpfe haben keinen Wert. Mit 32 Bit muss die Anzahl stimmen.
            if control.kind == Kind::Button {
                let work: unsafe extern "system" fn(nt::Word, nt::Word, u32) -> u32 = method(events, number);
                work(events as nt::Word, own, control.number);
            } else {
                let work: unsafe extern "system" fn(nt::Word, nt::Word, u32, i32) -> u32 = method(events, number);
                work(events as nt::Word, own, control.number, value);
            }
            release(events);
        }
    });
}

// ---- IFileDialog ----

#[bridge::callback]
unsafe extern "system" fn show(this: *mut Object, owner: u64) -> u32 {
    if (*this).shown {
        return UNEXPECTED;
    }
    hold_at::<0>((this as u64) as nt::Word);
    let object = &mut *this;
    (object.shown, object.closed) = (true, None);
    let files = &mut object.files;
    (files.flags, files.pick) = (object.options, object.options & PICK_FOLDERS != 0);
    files.result.clear();
    if files.folder.is_empty() {
        files.folder.clone_from(&object.default_folder);
    }
    if !is_folder(&files.folder) {
        files.folder = full(&[b'.'.into()]);
    }
    let text = |text: &[u16]| String::from_iter(from_utf16(text));
    let (title, ok) = (text(&object.title), text(&object.ok));
    let kinds: Vec<Kind> = object.controls.iter().map(|control| control.kind).collect();
    let answer = run(&raw mut (*this).files, owner, &title, &ok, &kinds);
    ((*this).shown, (*this).handle) = (false, 0);
    let result = match (*this).closed {
        Some(closed) => closed,
        None if answer == 1 => OK,
        None if answer < 0 => FAILED,
        None => CANCELLED,
    };
    release_at::<0>((this as u64) as nt::Word);
    result
}
unsafe extern "system" fn set_types(this: *mut Object, count: u32, types: *const [*const u16; 2]) -> u32 {
    if count == 0 || types.is_null() {
        return INVALID;
    }
    if (*this).shown {
        return UNEXPECTED;
    }
    let types = core::slice::from_raw_parts(types, count as usize);
    (*this).files.filters = types.iter().map(|&[name, pattern]| [u16::read(name), u16::read(pattern)]).collect();
    OK
}
unsafe extern "system" fn set_type(this: *mut Object, number: u32) -> u32 {
    if number == 0 {
        return INVALID;
    }
    (*this).files.filter = number as usize - 1;
    let dialog = (*this).handle;
    if dialog != 0 {
        SendDlgItemMessageW(dialog, FILTER, 0x14e, u64::from(number) - 1, 0);
        fill_list(dialog, &raw mut (*this).files);
    }
    OK
}
unsafe extern "system" fn get_type(this: *mut Object, number: *mut u32) -> u32 {
    if number.is_null() {
        return NULL_POINTER;
    }
    number.write((*this).files.filter as u32 + 1);
    OK
}
#[bridge::callback]
unsafe extern "system" fn advise(this: *mut Object, listener: u64, cookie: *mut u32) -> u32 {
    if listener == 0 || cookie.is_null() {
        return INVALID;
    }
    hold(listener);
    (*this).cookie += 1;
    let number = (*this).cookie;
    (&mut (*this).listeners).push((number, listener));
    cookie.write(number);
    OK
}
unsafe extern "system" fn unadvise(this: *mut Object, cookie: u32) -> u32 {
    let at = (&(*this).listeners).iter().position(|&(number, _)| number == cookie);
    let Some(at) = at else { return INVALID };
    let (_, listener) = (&mut (*this).listeners).remove(at);
    release(listener);
    OK
}
unsafe extern "system" fn set_options(this: *mut Object, options: u32) -> u32 {
    (*this).options = options;
    OK
}
unsafe extern "system" fn get_options(this: *mut Object, options: *mut u32) -> u32 {
    if options.is_null() {
        return NULL_POINTER;
    }
    options.write((*this).options);
    OK
}
#[bridge::callback]
unsafe extern "system" fn set_default_folder(this: *mut Object, item: u64) -> u32 {
    let Some(path) = item_path(item) else { return INVALID };
    (*this).default_folder = path;
    OK
}
#[bridge::callback]
unsafe extern "system" fn set_folder(this: *mut Object, item: u64) -> u32 {
    let Some(path) = item_path(item) else { return INVALID };
    if (*this).handle != 0 {
        enter((*this).handle, &raw mut (*this).files, &path);
    } else {
        (*this).files.folder = path;
    }
    OK
}
unsafe fn hand_out(path: &[u16], result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(if path.is_empty() { 0 } else { item(path) });
    if path.is_empty() { FAILED } else { OK }
}
#[bridge::callback]
unsafe extern "system" fn get_folder(this: *mut Object, result: *mut u64) -> u32 {
    let files = &(*this).files;
    hand_out(if files.folder.is_empty() { &(*this).default_folder } else { &files.folder }, result)
}
#[bridge::callback]
unsafe extern "system" fn get_selection(this: *mut Object, result: *mut u64) -> u32 {
    let name = current_name(this);
    let path = if name.is_empty() { name } else { full(&join(&(*this).files.folder, &name)) };
    hand_out(&path, result)
}
unsafe fn current_name(this: *mut Object) -> Vec<u16> {
    if (*this).handle != 0 { item_text((*this).handle, NAME) } else { (*this).files.name.clone() }
}
unsafe extern "system" fn set_name(this: *mut Object, name: *const u16) -> u32 {
    let name = u16::read(name);
    if (*this).handle != 0 {
        SetDlgItemTextW((*this).handle, NAME, with_zero(&name).as_ptr());
        // Der neue Name ist markiert, Tippen ersetzt ihn.
        SendDlgItemMessageW((*this).handle, NAME, 0xb1, 0, -1);
    }
    (*this).files.name = name;
    OK
}
unsafe extern "system" fn get_name(this: *mut Object, result: *mut *mut u16) -> u32 {
    give(&current_name(this), result)
}
unsafe extern "system" fn set_title(this: *mut Object, text: *const u16) -> u32 {
    (*this).title = u16::read(text);
    if (*this).handle != 0 {
        SetWindowTextW((*this).handle, with_zero(&(*this).title).as_ptr());
    }
    OK
}
unsafe extern "system" fn set_ok(this: *mut Object, text: *const u16) -> u32 {
    (*this).ok = u16::read(text);
    if (*this).handle != 0 {
        SetDlgItemTextW((*this).handle, 1, with_zero(&(*this).ok).as_ptr());
    }
    OK
}
unsafe extern "system" fn set_label(this: *mut Object, text: *const u16) -> u32 {
    (*this).label = u16::read(text);
    if (*this).handle != 0 {
        SetDlgItemTextW((*this).handle, LABEL, with_zero(&(*this).label).as_ptr());
    }
    OK
}
#[bridge::callback]
unsafe extern "system" fn get_result(this: *mut Object, result: *mut u64) -> u32 {
    if hand_out(&(*this).files.result, result) == FAILED { UNEXPECTED } else { OK }
}
#[bridge::callback]
unsafe extern "system" fn get_results(this: *mut Object, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let path = (*this).files.result.clone();
    result.write(if path.is_empty() { 0 } else { items(alloc::vec![path]) });
    if result.read() == 0 { UNEXPECTED } else { OK }
}
/// Eine Leiste mit Orten hat der Dialog nicht, ohne sie geht es genauso.
#[bridge::callback]
unsafe extern "system" fn add_place(_this: *mut Object, _item: u64, _where: u32) -> u32 {
    OK
}
unsafe extern "system" fn set_extension(this: *mut Object, text: *const u16) -> u32 {
    let text = u16::read(text);
    let dot = usize::from(text.first() == Some(&b'.'.into()));
    (*this).files.extension = text[dot..].to_vec();
    OK
}
unsafe extern "system" fn close(this: *mut Object, answer: u32) -> u32 {
    if (*this).handle == 0 {
        return UNEXPECTED;
    }
    (*this).closed = Some(answer);
    EndDialog((*this).handle, 0);
    OK
}
#[bridge::callback]
unsafe extern "system" fn set_save_as(this: *mut Object, item: u64) -> u32 {
    let Some(path) = item_path(item) else { return INVALID };
    let at = path.iter().rposition(|&c| c == SLASH).map_or(0, |at| at + 1);
    (*this).files.folder = full(&path[..at]);
    set_name(this, with_zero(&path[at..]).as_ptr())
}

// ---- IFileDialogCustomize ----

fn main_of(this: u64) -> *mut Object {
    (this - STEP) as *mut Object
}
unsafe fn add(this: u64, number: u32, kind: Kind, text: *const u16, checked: bool) -> u32 {
    let object = main_of(this);
    if (*object).shown {
        return UNEXPECTED;
    }
    let controls = &mut (*object).controls;
    if controls.iter().any(|control| control.number == number) || controls.len() >= 32 {
        return INVALID;
    }
    controls.push(Control { number, kind, text: u16::read(text), checked, state: 3 });
    OK
}
#[bridge::callback]
unsafe extern "system" fn add_button(this: u64, number: u32, text: *const u16) -> u32 {
    add(this, number, Kind::Button, text, false)
}
#[bridge::callback]
unsafe extern "system" fn add_check(this: u64, number: u32, text: *const u16, checked: i32) -> u32 {
    add(this, number, Kind::Check, text, checked != 0)
}
#[bridge::callback]
unsafe extern "system" fn add_edit(this: u64, number: u32, text: *const u16) -> u32 {
    add(this, number, Kind::Edit, text, false)
}
#[bridge::callback]
unsafe extern "system" fn add_separator(this: u64, number: u32) -> u32 {
    add(this, number, Kind::Text, core::ptr::null(), false)
}
#[bridge::callback]
unsafe extern "system" fn add_text(this: u64, number: u32, text: *const u16) -> u32 {
    add(this, number, Kind::Text, text, false)
}
/// Von einer Gruppe bleibt ihre Überschrift.
#[bridge::callback]
unsafe extern "system" fn start_group(this: u64, number: u32, text: *const u16) -> u32 {
    add(this, number, Kind::Text, text, false)
}
/// Ändert ein Steuerelement. Das Ergebnis kommt mit seinem Fenster, falls der Dialog offen ist.
unsafe fn change<T>(this: u64, number: u32, work: impl FnOnce(&mut Control) -> T) -> Option<(T, u64)> {
    let object = main_of(this);
    let at = (&(*object).controls).iter().position(|control| control.number == number)?;
    let result = work(&mut (&mut (*object).controls)[at]);
    let window = if (*object).handle != 0 { GetDlgItem((*object).handle, FIRST + at as i32) } else { 0 };
    Some((result, window))
}
#[bridge::callback]
unsafe extern "system" fn set_control_label(this: u64, number: u32, text: *const u16) -> u32 {
    let text = u16::read(text);
    let Some((_, window)) = change(this, number, |control| control.text.clone_from(&text)) else { return INVALID };
    if window != 0 {
        SetWindowTextW(window, with_zero(&text).as_ptr());
    }
    OK
}
#[bridge::callback]
unsafe extern "system" fn get_state(this: u64, number: u32, state: *mut u32) -> u32 {
    let Some((found, _)) = change(this, number, |control| control.state).filter(|_| !state.is_null()) else { return INVALID };
    state.write(found);
    OK
}
#[bridge::callback]
unsafe extern "system" fn set_state(this: u64, number: u32, state: u32) -> u32 {
    let Some((_, window)) = change(this, number, |control| control.state = state & 3) else { return INVALID };
    if window != 0 {
        show_state(window, state);
    }
    OK
}
#[bridge::callback]
unsafe extern "system" fn get_edit(this: u64, number: u32, text: *mut *mut u16) -> u32 {
    let found = change(this, number, |control| (control.kind == Kind::Edit).then(|| control.text.clone()));
    let Some((Some(found), _)) = found else { return INVALID };
    give(&found, text)
}
#[bridge::callback]
unsafe extern "system" fn set_edit(this: u64, number: u32, text: *const u16) -> u32 {
    if change(this, number, |control| control.kind == Kind::Edit).is_none_or(|(edit, _)| !edit) {
        return INVALID;
    }
    set_control_label(this as nt::Word, number, text)
}
#[bridge::callback]
unsafe extern "system" fn get_check(this: u64, number: u32, checked: *mut i32) -> u32 {
    let found = change(this, number, |control| (control.kind == Kind::Check).then_some(control.checked));
    let Some((Some(found), _)) = found.filter(|_| !checked.is_null()) else { return INVALID };
    checked.write(found.into());
    OK
}
#[bridge::callback]
unsafe extern "system" fn set_check(this: u64, number: u32, checked: i32) -> u32 {
    let set = change(this, number, |control| {
        control.checked = checked != 0;
        control.kind == Kind::Check
    });
    let Some((true, window)) = set else { return INVALID };
    if window != 0 {
        SendMessageW(window, 0xf1, u64::from(checked != 0), 0);
    }
    OK
}

// ---- IOleWindow ----

#[bridge::callback]
unsafe extern "system" fn get_window(this: u64, window: *mut u64) -> u32 {
    if window.is_null() {
        return NULL_POINTER;
    }
    let handle = (*((this - 2 * STEP) as *const Object)).handle;
    window.write(handle);
    if handle == 0 { FAILED } else { OK }
}
