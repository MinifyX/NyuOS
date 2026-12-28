// SPDX-License-Identifier: GPL-2.0-or-later
//! Fensterklassen
use crate::*;
use alloc::string::String;
use window::MAX_EXTRA;

pub struct Class {
    /// In Kleinbuchstaben, zum Vergleichen
    pub key: String,
    pub name: Vec<u16>,
    pub proc: Proc,
    pub ansi: bool,
    pub style: u32,
    pub cursor: u64,
    pub background: u64,
    pub extra: usize,
    pub icon: u64,
    pub small_icon: u64,
    pub menu: Name,
    /// 0 = gehört zum System
    pub instance: u64,
    pub atom: u16,
    /// Bytes, die das Programm für die ganze Klasse angefordert hat
    pub own: Vec<u8>,
}

pub const DOUBLE_CLICKS: u32 = 8;
/// Nummern der eingebauten Klassen. Die von Dialog und Menü stehen bei Windows fest, Programme nennen sie `WC_DIALOG` und so weiter.
pub const BUTTON: u16 = 0xc001;
pub const STATIC: u16 = 0xc002;
pub const EDIT: u16 = 0xc003;
pub const DIALOG: u16 = 0x8002;
pub const LIST: u16 = 0xc005;
pub const COMBO: u16 = 0xc006;
pub const SCROLLBAR: u16 = 0xc007;
pub const MENU: u16 = 0x8000;

/// `DefDlgProcW` in der Form, in der Fensterfunktionen aufgerufen werden
#[bridge::callback]
unsafe extern "system" fn dialog_proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    dialog::DefDlgProcW(handle, message, first, second)
}
pub fn builtin() -> Vec<Arc<Class>> {
    let class = |name: &str, proc: Proc, cursor, background, atom| Arc::new(Class {
        key: name.to_ascii_lowercase(), name: encode(name), proc, ansi: false, style: DOUBLE_CLICKS, cursor, background,
        // Dialoge haben Platz für ihre Funktion und deren Ergebnis.
        extra: if atom == DIALOG { 30 } else { 0 }, icon: 0, small_icon: 0, menu: Name::Atom(0), instance: 0, atom, own: Vec::new() });
    let arrow = input::cursor(nt::window::CURSOR_ARROW);
    alloc::vec![
        class("Button", button::button_proc, arrow, 0, BUTTON),
        class("Static", button::static_proc, arrow, 0, STATIC),
        class("Edit", edit::edit_proc, input::cursor(nt::window::CURSOR_TEXT), 0, EDIT),
        class("#32770", dialog_proc, arrow, 16, DIALOG),
        class("ListBox", list::list_proc, arrow, 0, LIST),
        class("ComboBox", combo::combo_proc, arrow, 0, COMBO),
        class("ScrollBar", frame::bar_proc, arrow, 0, SCROLLBAR),
        class("#32768", menu::popup_proc, arrow, 0, MENU),
    ]
}

/// Name aus einem Parameter, der auch eine Nummer sein kann
#[derive(Clone, PartialEq)]
pub enum Name {
    Atom(u16),
    Text(Vec<u16>),
}
impl Name {
    pub unsafe fn wide(name: *const u16) -> Self {
        match name as u64 {
            atom @ 0..=0xffff => Name::Atom(atom as u16),
            _ => Name::Text(slice(name).to_vec()),
        }
    }
    pub unsafe fn ansi(name: *const u8) -> Self {
        match name as u64 {
            atom @ 0..=0xffff => Name::Atom(atom as u16),
            _ => Name::Text(wide(name)),
        }
    }
}
fn key(name: &[u16]) -> String {
    from_utf16(name).map(|c| c.to_ascii_lowercase()).collect()
}
/// Kurzform für den Kernel (FNV-1a), nie 0
fn number(key: &str) -> u64 {
    key.bytes().fold(0xcbf2_9ce4_8422_2325, |hash: u64, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)) | 1
}
impl Class {
    pub fn number(&self) -> u64 {
        number(&self.key)
    }
}
impl State {
    /// Auch für Klassen, die nur ein anderer Prozess angemeldet hat. 0 = gibt es nicht.
    pub fn class_number(&self, name: &Name) -> u64 {
        match name {
            Name::Atom(_) => self.class(name).map_or(0, |class| class.number()),
            Name::Text(name) => number(&key(name)),
        }
    }
    pub fn class(&self, name: &Name) -> Option<&Arc<Class>> {
        // Eigene Klassen gehen den eingebauten mit demselben Namen vor.
        match name {
            Name::Atom(atom) => self.classes.iter().find(|class| class.atom == *atom),
            Name::Text(name) => {
                let key = key(name);
                self.classes.iter().rev().find(|class| class.key == key)
            }
        }
    }
}

/// Sucht eine Klasse. Verlangt das Programm in seinem Manifest die Bedienelemente, lädt es `comctl32` oft nie selbst. Wie bei Windows
/// kommt die Bibliothek dann, sobald eine Klasse gebraucht wird, die es sonst nicht gibt.
pub unsafe fn known(name: &Name) -> Option<Arc<Class>> {
    const MANIFEST: u16 = 24;
    const WANTED: &[u8] = b"Microsoft.Windows.Common-Controls";
    let find = || state().class(name).cloned();
    if let Some(class) = find() {
        return Some(class);
    }
    let manifest = matches!(name, Name::Text(_)).then(|| resource::find(0, MANIFEST, &Name::Atom(1)))??;
    if !manifest.windows(WANTED.len()).any(|part| part == WANTED) {
        return None;
    }
    let library = "comctl32.dll".encode_utf16().collect::<Vec<_>>();
    // Sie bleibt geladen, noch einmal laden kostet nur das Nachsehen. Ihre Klassen meldet sie dabei an.
    let status = LdrLoadDll(core::ptr::null(), core::ptr::null(), &nt::NativeText::new(&library), &mut 0);
    (status == nt::Status::SUCCESS).then(find)?
}

/// WNDCLASSEX für beide Zeichenarten
#[repr(C)]
pub struct ClassEx<T> {
    size: u32,
    style: u32,
    rest: Rest<T>,
    small_icon: nt::Word,
}
/// WNDCLASS
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Plain<T> {
    style: u32,
    rest: Rest<T>,
}
/// Alles hinter `style`. In der größeren Fassung steht `style` dichter davor.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Rest<T> {
    proc: Option<Proc>,
    class_extra: i32,
    window_extra: i32,
    instance: nt::Word,
    icon: nt::Word,
    cursor: nt::Word,
    background: nt::Word,
    menu: *const T,
    name: *const T,
}

unsafe fn register<T>(style: u32, class: Rest<T>, ansi: bool, name: Name, menu: Name, small_icon: u64) -> u16 {
    let (Some(proc), Name::Text(name)) = (class.proc, name) else {
        return fail(ERROR_INVALID_PARAMETER) as u16;
    };
    let extra = class.window_extra;
    let Some(own) = usize::try_from(class.class_extra).ok().filter(|&own| own <= MAX_EXTRA) else {
        return fail(ERROR_INVALID_PARAMETER) as u16;
    };
    if name.is_empty() || name.len() > 256 || extra < 0 || extra as usize > MAX_EXTRA {
        return fail(ERROR_INVALID_PARAMETER) as u16;
    }
    let mut state = state();
    let key = key(&name);
    if state.classes.iter().any(|class| class.key == key && class.instance != 0) {
        return fail(ERROR_CLASS_EXISTS) as u16;
    }
    let Some(atom) = (0xc010..0xf000).find(|atom| state.classes.iter().all(|class| class.atom != *atom)) else {
        return fail(8) as u16;
    };
    state.classes.push(Arc::new(Class { key, name, proc, ansi, style, cursor: client::sign(class.cursor),
        background: client::sign(class.background), extra: extra as usize, icon: client::sign(class.icon), small_icon, menu,
        instance: client::sign(class.instance.max(1)), atom, own: alloc::vec![0; own] }));
    atom
}
#[bridge::export]
pub unsafe extern "system" fn RegisterClassExW(class: *const ClassEx<u16>) -> u16 {
    register((*class).style, (*class).rest, false, Name::wide((*class).rest.name),
        Name::wide((*class).rest.menu), client::sign((*class).small_icon))
}
#[bridge::export]
pub unsafe extern "system" fn RegisterClassExA(class: *const ClassEx<u8>) -> u16 {
    register((*class).style, (*class).rest, true, Name::ansi((*class).rest.name),
        Name::ansi((*class).rest.menu), client::sign((*class).small_icon))
}
#[bridge::export]
pub unsafe extern "system" fn RegisterClassW(class: *const Plain<u16>) -> u16 {
    register((*class).style, (*class).rest, false, Name::wide((*class).rest.name),
        Name::wide((*class).rest.menu), 0)
}
#[bridge::export]
pub unsafe extern "system" fn RegisterClassA(class: *const Plain<u8>) -> u16 {
    register((*class).style, (*class).rest, true, Name::ansi((*class).rest.name),
        Name::ansi((*class).rest.menu), 0)
}

fn unregister(name: Name) -> i32 {
    let mut state = state();
    let Some(class) = state.class(&name).filter(|class| class.instance != 0).cloned() else {
        return fail(ERROR_CLASS_MISSING);
    };
    if state.windows.values().any(|window| Arc::ptr_eq(&window.class, &class)) {
        return fail(ERROR_CLASS_IN_USE);
    }
    state.classes.retain(|other| !Arc::ptr_eq(other, &class));
    1
}
#[bridge::export]
pub unsafe extern "system" fn UnregisterClassW(name: *const u16, _instance: u64) -> i32 {
    unregister(Name::wide(name))
}
#[bridge::export]
pub unsafe extern "system" fn UnregisterClassA(name: *const u8, _instance: u64) -> i32 {
    unregister(Name::ansi(name))
}

unsafe fn describe<T>(name: Name, wanted: *const T) -> Option<Plain<T>> {
    let Some(class) = known(&name) else {
        fail(ERROR_CLASS_MISSING);
        return None;
    };
    Some(Plain { style: class.style, rest: Rest { proc: Some(class.proc), class_extra: class.own.len() as i32,
        window_extra: class.extra as i32, instance: class.instance as nt::Word, icon: class.icon as nt::Word, cursor: class.cursor as nt::Word,
        background: class.background as nt::Word, menu: core::ptr::null(), name: wanted } })
}
macro_rules! class_info {
    ($($name:ident $kind:ty, $size:ident $ex:ident;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $name(_instance: u64, name: *const $kind, target: *mut Plain<$kind>) -> i32 {
            describe(Name::$size(name), name).map_or(0, |class| {
                target.write(class);
                1
            })
        }
        #[bridge::export]
        pub unsafe extern "system" fn $ex(_instance: u64, name: *const $kind, target: *mut ClassEx<$kind>) -> i32 {
            describe(Name::$size(name), name).map_or(0, |class| {
                ((*target).style, (*target).rest) = (class.style, class.rest);
                (*target).small_icon = 0;
                1
            })
        }
    )* };
}
class_info! {
    GetClassInfoW u16, wide GetClassInfoExW;
    GetClassInfoA u8, ansi GetClassInfoExA;
}

const ERROR_INVALID_INDEX: u32 = 1413;
fn class_value(window: u64, index: i32, size: usize) -> Option<u64> {
    let state = state();
    let Some(window) = state.windows.get(&window) else {
        fail(ERROR_INVALID_WINDOW);
        return None;
    };
    let class = &window.class;
    Some(match index {
        -8 => if let Name::Atom(number) = class.menu { number.into() } else { 0 },
        -10 => class.background,
        -12 => class.cursor,
        -14 => class.icon,
        -34 => class.small_icon,
        -16 => class.instance,
        -18 => class.extra as u64,
        -20 => class.own.len() as u64,
        -24 => class.proc as usize as u64,
        -26 => class.style.into(),
        -32 => class.atom.into(),
        _ => {
            let place = usize::try_from(index).ok().and_then(|at| class.own.get(at..at + size));
            let Some(place) = place else {
                fail(ERROR_INVALID_INDEX);
                return None;
            };
            place.iter().rev().fold(0, |value, &byte| value << 8 | u64::from(byte))
        }
    })
}
/// Gilt für alle Fenster dieser Klasse im eigenen Programm.
pub unsafe fn set_class_value(window: u64, index: i32, value: u64, size: usize) -> u64 {
    let Some(old) = class_value(window, index, size) else { return 0 };
    let mut state = state();
    let Some(class) = state.windows.get(&window).map(|window| window.class.clone()) else { return 0 };
    let mut new = Class { key: class.key.clone(), name: class.name.clone(), menu: class.menu.clone(), own: class.own.clone(), ..*class };
    match index {
        -10 => new.background = value,
        -12 => new.cursor = value,
        -14 => new.icon = value,
        -34 => new.small_icon = value,
        -26 => new.style = value as u32,
        -24 if value != 0 => new.proc = core::mem::transmute::<usize, Proc>(value as usize),
        -18 if value as usize <= MAX_EXTRA => new.extra = value as usize,
        0.. => new.own[index as usize..index as usize + size].copy_from_slice(&value.to_le_bytes()[..size]),
        _ => return fail(ERROR_INVALID_PARAMETER) as u64,
    }
    let new = Arc::new(new);
    let others = state.windows.values_mut().map(|window| &mut window.class);
    others.filter(|other| Arc::ptr_eq(other, &class)).for_each(|other| *other = new.clone());
    state.classes.iter_mut().filter(|other| Arc::ptr_eq(other, &class)).for_each(|other| *other = new.clone());
    drop(state);
    if matches!(index, -14 | -34) {
        image::show_icon(window);
    }
    old
}
/// Mit 64 Bit passt kein Zeiger in 32 Bit. Windows lehnt solche Fragen ab, nur Zeiger und Symbol liest es trotzdem.
fn narrow_index(index: i32, reading: bool) -> bool {
    let wide = cfg!(target_pointer_width = "64") && (matches!(index, -8 | -10 | -16 | -24 | -34) || !reading && matches!(index, -12 | -14));
    if wide {
        fail(ERROR_INVALID_INDEX);
    }
    !wide
}
macro_rules! class_values {
    ($($get:ident $get_long:ident $set:ident $set_long:ident;)*) => { $(
        #[bridge::export]
        pub extern "system" fn $get(window: u64, index: i32) -> u64 {
            class_value(window, index, size_of::<nt::Word>()).unwrap_or(0)
        }
        #[bridge::export]
        pub extern "system" fn $get_long(window: u64, index: i32) -> u32 {
            if narrow_index(index, true) { class_value(window, index, 4).unwrap_or(0) as u32 } else { 0 }
        }
        #[bridge::export]
        pub unsafe extern "system" fn $set(window: u64, index: i32, value: u64) -> u64 {
            set_class_value(window, index, value, size_of::<nt::Word>())
        }
        #[bridge::export]
        pub unsafe extern "system" fn $set_long(window: u64, index: i32, value: i32) -> u32 {
            // Ein Handle behält sein Vorzeichen.
            if narrow_index(index, false) { set_class_value(window, index, value as i64 as u64, 4) as u32 } else { 0 }
        }
    )* };
}
class_values! {
    GetClassLongPtrW GetClassLongW SetClassLongPtrW SetClassLongW;
    GetClassLongPtrA GetClassLongA SetClassLongPtrA SetClassLongA;
}
/// Liest nur eigene Bytes der Klasse und ihre Nummer.
#[bridge::export]
pub extern "system" fn GetClassWord(window: u64, index: i32) -> u16 {
    if index < 0 && index != -32 && state().windows.contains_key(&window) {
        return fail(ERROR_INVALID_INDEX) as u16;
    }
    class_value(window, index, 2).unwrap_or(0) as u16
}
fn class_name(window: u64) -> Option<Vec<u16>> {
    let name = state().windows.get(&window).map(|window| window.class.name.clone());
    if name.is_none() {
        fail(ERROR_INVALID_WINDOW);
    }
    name
}
#[bridge::export]
pub unsafe extern "system" fn GetClassNameW(window: u64, buffer: *mut u16, size: i32) -> i32 {
    class_name(window).map_or(0, |name| give(&name, buffer, size.max(0) as usize) as i32)
}
#[bridge::export]
pub unsafe extern "system" fn GetClassNameA(window: u64, buffer: *mut u8, size: i32) -> i32 {
    class_name(window).map_or(0, |name| give(&narrow(&name), buffer, size.max(0) as usize) as i32)
}
