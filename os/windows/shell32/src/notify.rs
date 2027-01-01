// SPDX-License-Identifier: GPL-2.0-or-later
//! `Shell_NotifyIcon`: Symbole im Infobereich. Bild und Text bekommt der Kernel über `NyuTray`, er zeichnet sie in die Leiste und schickt dem Fenster,
//! was der Benutzer damit macht. Hinweise daran erscheinen als Mitteilung. Was gelingt und was nicht, ist wie unter Windows, siehe
//! `pruefung/src/hints.rs` und `pruefung/src/tray.rs`.
use alloc::vec::Vec;
use base::text::{from_ansi, utf16};
use client::{ntdll::{NyuNotify, NyuTray}, set_last_error, Mutex};
use core::{mem::{size_of, zeroed}, ptr::{null, null_mut}};
use nt::{notify::*, Status, Text, Word};

const ADD: u32 = 0;
const MODIFY: u32 = 1;
const DELETE: u32 = 2;
const SET_FOCUS: u32 = 3;
const SET_VERSION: u32 = 4;
/// `NIF_…`
const MESSAGE: u32 = 1;
const ICON: u32 = 2;
const TIP: u32 = 4;
const STATE: u32 = 8;
const INFO: u32 = 0x10;
const GUID: u32 = 0x20;
const REALTIME: u32 = 0x40;
const HIDDEN: u32 = 1;
/// NIIF_NOSOUND
const NO_SOUND: u32 = 0x10;
/// E_FAIL, so meldet es Windows.
const FAILED: u32 = 0x8000_4005;

/// NOTIFYICONDATA, `T` ist ein Zeichen
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Data<T> {
    size: u32,
    window: Word,
    id: u32,
    flags: u32,
    message: u32,
    icon: Word,
    tip: [T; 128],
    state: u32,
    mask: u32,
    info: [T; 256],
    version: u32,
    title: [T; 64],
    kind: u32,
    guid: [u32; 4],
    balloon: Word,
}
struct Icon {
    window: u64,
    id: u32,
    guid: Option<[u32; 4]>,
    message: u32,
    hidden: bool,
    version: u32,
}
static ICONS: Mutex<Vec<Icon>> = Mutex::new(Vec::new());

fn call(action: u32, icon: &Icon, title: &[u16], text: &[u16]) -> bool {
    // So heißt das Fenster im Kernel. Kindfenster kennt er nicht.
    if icon.window & 15 != 0 {
        return false;
    }
    unsafe { NyuNotify(action, (icon.window >> 4) as u32, icon.message, icon.id, &Text::new(title), &Text::new(text)) == Status::SUCCESS }
}
/// Zeigt den Hinweis oder nimmt mit einem leeren den vorigen zurück.
fn hint(icon: &Icon, (flags, kind): (u32, u32), title: &[u16], text: &[u16]) -> bool {
    if text.is_empty() {
        return call(NOTIFY_HIDE | NOTIFY_FORGET, icon, &[], &[]);
    }
    let more = if icon.version == 4 { NOTIFY_MODERN } else { 0 } | if flags & REALTIME != 0 { NOTIFY_NOW } else { 0 } | if kind & NO_SOUND != 0 { NOTIFY_SILENT } else { 0 };
    call(NOTIFY_SHOW | more, icon, title, text)
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn NyuIconPixels(icon: u64, pixels: *mut u32, side: i32) -> i32;
}
/// Bringt den Kernel auf diesen Stand. `image`: Handle eines neuen Symbols, `tip`: neuer Text
fn show(icon: &Icon, image: Option<u64>, tip: Option<&[u16]>) -> bool {
    if icon.window & 15 != 0 {
        return false;
    }
    let mut flags = TRAY_MESSAGE | icon.version << TRAY_VERSION | if icon.hidden { TRAY_HIDDEN } else { 0 };
    let mut pixels = Vec::new();
    if let Some(image) = image {
        flags |= TRAY_ICON;
        pixels.resize((TRAY_SIDE * TRAY_SIDE) as usize, 0u32);
        if unsafe { NyuIconPixels(image, pixels.as_mut_ptr(), TRAY_SIDE as i32) } == 0 {
            pixels.clear();
        }
    }
    flags |= if tip.is_some() { TRAY_TIP } else { 0 };
    let (pixels, tip) = (if pixels.is_empty() { null() } else { pixels.as_ptr() }, Text::new(tip.unwrap_or(&[])));
    unsafe { NyuTray(TRAY_SET, (icon.window >> 4) as u32, icon.id, icon.message, flags, pixels, &tip, null_mut()) == Status::SUCCESS }
}
fn work<T: Copy>(action: u32, data: &Data<T>, text: impl Fn(&[T]) -> Vec<u16>) -> bool {
    let mut icons = ICONS.lock();
    icons.retain(|icon| unsafe { gui::IsWindow(icon.window) } != 0);
    let guid = (data.flags & GUID != 0).then_some(data.guid);
    let at = icons.iter().position(|icon| if guid.is_some() { icon.guid == guid } else { icon.window as Word == data.window && icon.id == data.id });
    let hides = data.flags & STATE != 0 && data.mask & HIDDEN != 0;
    let at = match (action, at) {
        (ADD, None) if unsafe { gui::IsWindow(data.window as u64) } != 0 => {
            icons.push(Icon { window: data.window as u64, id: data.id, guid, message: 0, hidden: false, version: 0 });
            icons.len() - 1
        }
        (MODIFY, Some(at)) => at,
        (DELETE, Some(at)) => {
            let icon = icons.remove(at);
            call(NOTIFY_HIDE, &icon, &[], &[]);
            unsafe { NyuTray(TRAY_DROP, (icon.window >> 4) as u32, icon.id, 0, 0, null(), null(), null_mut()) };
            return true;
        }
        (SET_VERSION, Some(at)) if matches!(data.version, 0 | 3 | 4) => {
            icons[at].version = data.version;
            show(&icons[at], None, None);
            return true;
        }
        (SET_FOCUS, Some(_)) => {
            unsafe { NyuTray(TRAY_FOCUS, 0, 0, 0, 0, null(), null(), null_mut()) };
            return true;
        }
        _ => return false,
    };
    let icon = &mut icons[at];
    if data.flags & MESSAGE != 0 {
        icon.message = data.message;
    }
    if hides {
        icon.hidden = data.state & HIDDEN != 0;
    }
    // `NIF_TIP` reicht so weit, wie es in der Fassung des Programms Platz dafür gibt, siehe `read`.
    let tip = (data.flags & TIP != 0).then(|| text(&data.tip));
    let there = show(icon, (data.flags & ICON != 0).then_some(data.icon as u64), tip.as_deref()) || icon.hidden;
    let hinted = data.flags & INFO != 0 && there && hint(icon, (data.flags, data.kind), &text(&data.title), &text(&data.info));
    if !there && action == ADD {
        icons.remove(at);
    }
    there || hinted
}
/// Liest davon so viel, wie es in der Fassung des Programms gibt. Unbekannte Größen gelten als die älteste, die hatte nur Symbol und Text.
unsafe fn read<T: Copy>(data: *const Data<T>) -> Data<T> {
    let mut own: Data<T> = zeroed();
    let first = core::mem::offset_of!(Data<T>, tip) + 64 * size_of::<T>();
    let known = [core::mem::offset_of!(Data<T>, guid), core::mem::offset_of!(Data<T>, balloon), size_of::<Data<T>>()];
    let size = known.into_iter().find(|&size| size == (*data).size as usize).unwrap_or(first);
    core::ptr::copy_nonoverlapping(data.cast::<u8>(), (&raw mut own).cast(), size);
    own
}
fn answer(done: bool) -> i32 {
    set_last_error(if done { 0 } else { FAILED });
    done.into()
}
#[bridge::export]
pub unsafe extern "system" fn Shell_NotifyIconW(action: u32, data: *const Data<u16>) -> i32 {
    answer(!data.is_null() && work(action, &read(data), |text| text.iter().copied().take_while(|&unit| unit != 0).collect()))
}
#[bridge::export]
pub unsafe extern "system" fn Shell_NotifyIconA(action: u32, data: *const Data<u8>) -> i32 {
    answer(!data.is_null() && work(action, &read(data), |text| utf16(from_ansi(text.split(|&byte| byte == 0).next().unwrap_or(&[]))).collect()))
}
/// NOTIFYICONIDENTIFIER
#[repr(C)]
pub struct Which {
    size: u32,
    window: Word,
    id: u32,
    guid: [u32; 4],
}
/// Wo das Symbol in der Leiste liegt, hinter dem Pfeil gilt der Pfeil. Ein verborgenes hat auch unter Windows keinen Platz.
#[bridge::export]
pub unsafe extern "system" fn Shell_NotifyIconGetRect(which: *const Which, place: *mut [i32; 4]) -> u32 {
    const NO_PLACE: u32 = 1; // S_FALSE
    const INVALID: u32 = 0x8007_0057;
    if place.is_null() {
        return INVALID;
    }
    place.write([0; 4]);
    if which.is_null() || (*which).size as usize != size_of::<Which>() {
        return INVALID;
    }
    let (which, mut icons) = (&*which, ICONS.lock());
    icons.retain(|icon| gui::IsWindow(icon.window) != 0);
    let found = icons.iter().find(|icon| if which.guid != [0; 4] { icon.guid == Some(which.guid) } else { icon.window as Word == which.window && icon.id == which.id });
    match found {
        Some(icon) if icon.hidden => NO_PLACE,
        Some(icon) if NyuTray(TRAY_PLACE, (icon.window >> 4) as u32, icon.id, 0, 0, null(), null(), place.cast()) == Status::SUCCESS => 0,
        _ => FAILED,
    }
}
