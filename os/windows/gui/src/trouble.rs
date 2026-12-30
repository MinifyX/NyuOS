// SPDX-License-Identifier: GPL-2.0-or-later
//! Meldung, dass etwas nicht ging: vorne ein verständlicher Satz, der Fehlercode steht unter „Mehr anzeigen“ und lässt sich kopieren.
use crate::{CloseClipboard, EmptyClipboard, MessageBoxW, OpenClipboard, SetClipboardData};
use alloc::{format, string::String, vec::Vec};
use client::kernel32::{GetProcAddress, LoadLibraryW};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GlobalAlloc(flags: u32, size: usize) -> u64;
    fn GlobalLock(block: u64) -> *mut u8;
    fn GlobalUnlock(block: u64) -> i32;
    fn GlobalFree(block: u64) -> u64;
}

type Callback = unsafe extern "system" fn(nt::Word, u32, nt::Word, nt::SignedWord, nt::SignedWord) -> u32;
/// TASKDIALOGCONFIG
#[repr(C, packed)]
#[derive(Default)]
struct Config {
    size: u32,
    owner: nt::Word,
    instance: nt::Word,
    flags: u32,
    common: u32,
    title: nt::Word,
    icon: nt::Word,
    heading: nt::Word,
    content: nt::Word,
    button_count: u32,
    buttons: nt::Word,
    default: i32,
    radio_count: u32,
    radios: nt::Word,
    default_radio: i32,
    check: nt::Word,
    details: nt::Word,
    close_details: nt::Word,
    open_details: nt::Word,
    footer_icon: nt::Word,
    footer: nt::Word,
    callback: Option<Callback>,
    data: nt::SignedWord,
    width: u32,
}
type Show = unsafe extern "system" fn(*const Config, *mut i32, *mut i32, *mut i32) -> u32;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// Der Code so, wie man ihn sucht: kleine Nummern auch als Zahl
fn words(code: u32) -> String {
    if code >> 31 != 0 { format!("0x{code:08X}") } else { format!("{code} (0x{code:08X})") }
}
unsafe fn copy(window: u64, text: &str) -> bool {
    let text = wide(text);
    if OpenClipboard(window) == 0 {
        return false;
    }
    EmptyClipboard();
    // GMEM_MOVEABLE, CF_UNICODETEXT
    let block = GlobalAlloc(2, 2 * text.len());
    let place = GlobalLock(block).cast::<u16>();
    let done = !place.is_null() && {
        place.copy_from_nonoverlapping(text.as_ptr(), text.len());
        GlobalUnlock(block);
        SetClipboardData(13, block) != 0
    };
    if !done && block != 0 {
        GlobalFree(block);
    }
    CloseClipboard();
    done
}
unsafe extern "system" fn told(window: nt::Word, message: u32, _: nt::Word, _: nt::SignedWord, code: nt::SignedWord) -> u32 {
    // TDN_HYPERLINK_CLICKED: Danach steht im aufgeklappten Teil (TDM_SET_ELEMENT_TEXT), dass es geklappt hat.
    if message == 3 {
        let words = words(code as u32);
        let done = if copy(window as u64, &words) { "Kopiert" } else { "Die Zwischenablage ist gerade besetzt." };
        crate::SendMessageW(window as u64, 0x46c, 1, wide(&format!("Fehlercode: {words}\n{done}")).as_ptr() as i64);
    }
    0
}
/// `code` 0 heißt, dass es keinen gibt.
///
/// # Safety
/// `window` muss dem aufrufenden Thread gehören oder 0 sein.
pub unsafe fn trouble(window: u64, name: &str, text: &str, code: u32) {
    let (title, content) = (wide(name), wide(text));
    if code == 0 {
        MessageBoxW(window, content.as_ptr(), title.as_ptr(), 0x30);
        return;
    }
    let details = wide(&format!("Fehlercode: {}\n<a>Kopieren</a>", words(code)));
    let show = GetProcAddress(LoadLibraryW(wide("comctl32.dll").as_ptr()), c"TaskDialogIndirect".as_ptr().cast());
    let config = Config {
        size: size_of::<Config>() as u32,
        owner: window as nt::Word,
        // Verweise, mit Escape zu schließen. Knopf „OK“, gelbes Warnzeichen
        flags: 1 | 8,
        common: 1,
        title: title.as_ptr() as nt::Word,
        icon: 0xffff,
        content: content.as_ptr() as nt::Word,
        details: details.as_ptr() as nt::Word,
        callback: Some(told),
        data: code as nt::SignedWord,
        ..Config::default()
    };
    let nobody = core::ptr::null_mut();
    if show == 0 || core::mem::transmute::<usize, Show>(show as usize)(&config, nobody, nobody, nobody) != 0 {
        MessageBoxW(window, wide(&format!("{text}\n\nFehlercode: {}", words(code))).as_ptr(), title.as_ptr(), 0x30);
    }
}
