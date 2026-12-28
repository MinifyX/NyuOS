// SPDX-License-Identifier: GPL-2.0-or-later
//! Zwischenablage über Programme hinweg: Bilder, Dateilisten, eigene Formate, Nachgeliefertes und kaputte Pakete
use crate::{api::*, wide};
use alloc::{vec, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, Ordering::SeqCst}};
use gui::{CreateWindowExW, DefWindowProcW, DestroyWindow, SetWindowLongPtrW};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn OpenClipboard(window: u64) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, handle: u64) -> u64;
    fn GetClipboardData(format: u32) -> u64;
    fn IsClipboardFormatAvailable(format: u32) -> i32;
    fn EnumClipboardFormats(last: u32) -> u32;
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
    fn GetClipboardFormatNameW(format: u32, buffer: *mut u16, size: i32) -> i32;
    fn SetForegroundWindow(window: u64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GlobalAlloc(flags: u32, size: usize) -> *mut u8;
    fn GlobalSize(block: u64) -> usize;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateBitmap(width: i32, height: i32, planes: u32, depth: u32, bits: *const u32) -> u64;
    fn GetObjectW(object: u64, size: i32, buffer: *mut u8) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn DragQueryFileW(list: u64, index: u32, target: *mut u16, size: u32) -> u32;
}
const BITMAP: u32 = 2;
const DIB: u32 = 8;
const UNICODE: u32 = 13;
const FILES: u32 = 15;
const DIB_V5: u32 = 17;
const PRIVATE: u32 = 0x201;
const LATER: &str = "Pruefung Nachgeliefert";
const HTML: &str = "HTML Format";
static ASKED: AtomicU32 = AtomicU32::new(0);

unsafe fn block(bytes: &[u8]) -> u64 {
    let block = GlobalAlloc(2, bytes.len());
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), block, bytes.len());
    block as u64
}
unsafe fn bytes<'a>(block: u64) -> &'a [u8] {
    core::slice::from_raw_parts(block as *const u8, GlobalSize(block))
}
unsafe fn format(name: &str) -> u32 {
    RegisterClipboardFormatW(wide(name).as_ptr())
}
/// Liefert auf Nachfrage. Dafür ist die Zwischenablage nicht zu öffnen.
#[bridge::callback]
unsafe extern "system" fn owner(window: u64, message: u32, first: u64, second: i64) -> i64 {
    if message == 0x305 {
        ASKED.fetch_add(1, SeqCst);
        assert!(first as u32 == format(LATER) && SetClipboardData(first as u32, block(&[5; 70_000])) != 0);
        return 0;
    }
    DefWindowProcW(window, message, first, second)
}
unsafe fn open() -> u64 {
    let window = CreateWindowExW(0, wide("STATIC").as_ptr(), wide("Ablage").as_ptr(), 0x10cf_0000, 50, 50, 300, 200, 0, 0, 0, 0);
    assert!(window != 0);
    SetForegroundWindow(window);
    SetWindowLongPtrW(window, -4, owner as *const () as i64);
    window
}
fn files() -> Vec<u8> {
    let mut list: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
    list.extend("C:\\Größe.txt\0C:\\b\0\0".encode_utf16().flat_map(u16::to_le_bytes));
    list
}
fn colors() -> Vec<u32> {
    (0..300 * 200).map(|i| i * 77 & 0xff_ffff).collect()
}
unsafe fn size(bitmap: u64) -> [i32; 2] {
    let mut info = [0i32; 8];
    assert!(GetObjectW(bitmap, crate::api::PICTURE, info.as_mut_ptr().cast()) == crate::api::PICTURE);
    [info[1], info[2]]
}

pub unsafe fn put() {
    let window = open();
    assert!(OpenClipboard(window) == 1 && EmptyClipboard() == 1);
    let picture = CreateBitmap(300, 200, 1, 32, colors().as_ptr());
    assert!(SetClipboardData(BITMAP, picture) == picture && SetClipboardData(FILES, block(&files())) != 0);
    assert!(SetClipboardData(format(HTML), block(b"<b>Gr\xc3\xbc\xc3\x9fe</b>\0")) != 0);
    assert!(SetClipboardData(PRIVATE, 0x1234) != 0 && SetClipboardData(format(LATER), 0) == 0);
    let text: Vec<u8> = wide("Text dazu").into_iter().flat_map(u16::to_le_bytes).collect();
    assert!(SetClipboardData(UNICODE, block(&text)) != 0);
    // Im eigenen Programm gibt es alles sofort, und dasselbe Bild auch als Speicher.
    assert!(GetClipboardData(BITMAP) == picture && bytes(GetClipboardData(DIB)).len() == 40 + 4 * 300 * 200);
    assert!(GetClipboardData(PRIVATE) == 0x1234 && ASKED.load(SeqCst) == 0);
    assert!(bytes(GetClipboardData(format(LATER))) == [5; 70_000] && ASKED.load(SeqCst) == 1);
    // Noch einmal nur ankündigen: Beim Schließen fragt die Zwischenablage selbst nach.
    SetClipboardData(format(LATER), 0);
    assert!(CloseClipboard() == 1 && ASKED.load(SeqCst) == 2);
    assert!(SetClipboardData(UNICODE, 0) == 0 && GetLastError() == 1418);
    DestroyWindow(window);
}

/// Ein anderer Prozess, in dem die Namen andere Nummern haben
pub unsafe fn read() {
    let window = open();
    for name in ["verschiebt", "die", "Nummern"] {
        format(name);
    }
    for there in [BITMAP, DIB, FILES, UNICODE, 1, 7, format(HTML), format(LATER)] {
        assert!(IsClipboardFormatAvailable(there) == 1, "{there}");
    }
    assert!(IsClipboardFormatAvailable(PRIVATE) == 0 && IsClipboardFormatAvailable(DIB_V5) == 0);
    assert!(OpenClipboard(window) == 1);
    assert!(bytes(GetClipboardData(format(HTML))) == b"<b>Gr\xc3\xbc\xc3\x9fe</b>\0" && bytes(GetClipboardData(format(LATER))) == [5; 70_000]);
    let dib = bytes(GetClipboardData(DIB));
    let row = |y: usize| dib[40 + 1200 * (199 - y)..][..1200].chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], 0]));
    assert!((0..200).flat_map(row).eq(colors()) && size(GetClipboardData(BITMAP)) == [300, 200]);
    let list = GetClipboardData(FILES);
    let mut name = [0; 20];
    assert!(DragQueryFileW(list, u32::MAX, null_mut(), 0) == 2 && DragQueryFileW(list, 0, null_mut(), 0) == 12);
    assert!(DragQueryFileW(list, 0, name.as_mut_ptr(), 20) == 12 && name[..13] == wide(r"C:\Größe.txt")[..]);
    assert!(DragQueryFileW(list, 1, name.as_mut_ptr(), 3) == 2 && name[..3] == [67, 58, 0] && DragQueryFileW(list, 2, null_mut(), 0) == 0);
    let mut buffer = [0; 30];
    assert!(GetClipboardFormatNameW(format(HTML), buffer.as_mut_ptr(), 30) == 11 && buffer[..12] == wide(HTML)[..]);
    // Text allein löscht alles andere.
    let text: Vec<u8> = wide("nur Text").into_iter().flat_map(u16::to_le_bytes).collect();
    assert!(EmptyClipboard() == 1 && SetClipboardData(UNICODE, block(&text)) != 0 && CloseClipboard() == 1);
    assert!(IsClipboardFormatAvailable(DIB) == 0 && IsClipboardFormatAvailable(FILES) == 0);
    DestroyWindow(window);
}

/// Pakete, wie sie ein böswilliges Programm hinterlassen könnte. Jedes darf fehlen oder falsch aussehen, aber niemand
/// darf darüber stolpern.
pub unsafe fn broken() {
    let window = open();
    let entry = |format: u32, name: &str, length: u32, bytes: &[u8]| {
        let name: Vec<u16> = name.encode_utf16().collect();
        let head = [format, name.len() as u32, length].into_iter().flat_map(u32::to_le_bytes);
        head.chain(name.into_iter().flat_map(u16::to_le_bytes)).chain(bytes.iter().copied()).collect::<Vec<u8>>()
    };
    let whole = |format, bytes: &[u8]| entry(format, "", bytes.len() as u32, bytes);
    let image = |size: u32, width: i32, height: i32, depth: u32, compression: u32, used: u32, points: usize| {
        let head = [size, width as u32, height as u32, depth << 16 | 1, compression, 0, 0, 0, used, 0];
        whole(DIB, &head.into_iter().flat_map(u32::to_le_bytes).chain(vec![7; points]).collect::<Vec<u8>>())
    };
    let mut number = 0;
    let mut give = |packed: &[u8]| {
        assert!(crate::modes::NyuSetClipboard(null(), 0, packed.as_ptr(), packed.len(), &mut number) == nt::Status::SUCCESS);
        assert!(OpenClipboard(window) == 1);
    };
    // Bilder, die größer sind als ihre Punkte
    for (packed, good) in [(image(40, 10, 10, 32, 0, 0, 400), true), (image(40, 10, 10, 32, 0, 0, 399), false),
        (image(40, 10, -10, 24, 0, 0, 320), true), (image(40, 60_000, 60_000, 32, 0, 0, 400), false),
        (image(40, i32::MAX, i32::MIN, 32, 0, 0, 400), false), (image(40, -5, 5, 32, 0, 0, 400), false),
        (image(40, 5, 0, 32, 0, 0, 400), false), (image(40, 10, 10, 8, 0, 0, 1024 + 120), true),
        (image(40, 10, 10, 8, 0, 0, 1024 + 119), false), (image(40, 10, 10, 8, 0, 257, 5000), false),
        (image(40, 10, 10, 32, 0, u32::MAX, 5000), false), (image(40, 10, 10, 32, 3, 0, 5000), false),
        (image(40, 10, 10, 16, 0, 0, 5000), false), (image(4000, 10, 10, 32, 0, 0, 5000), false),
        (image(0, 10, 10, 32, 0, 0, 5000), false), (whole(DIB, &[40, 0, 0, 0, 1]), false), (whole(DIB, &[]), false)] {
        give(&packed);
        let bitmap = GetClipboardData(BITMAP);
        assert!((bitmap != 0) == good, "{:?}", &packed[12..]);
        assert!(!good || size(bitmap) == [10, 10]);
        CloseClipboard();
    }
    // Längen, die nicht stimmen, Formate, die niemand schicken darf, und doppelte
    for (packed, found) in [(entry(DIB, "", 100, &[1; 99]), 0), (entry(DIB, "", u32::MAX, &[1; 99]), 0), (vec![1; 11], 0),
        (entry(0xc000, &"x".repeat(256), 1, &[1]), 0), (entry(0xc000, &"x".repeat(255), 1, &[1]), 1), (whole(0xc001, &[1]), 0),
        (whole(0xffff_ffff, &[1]), 0), ([BITMAP, 3, 9, 14, 0x80, PRIVATE, 0x300, UNICODE].map(|f| whole(f, &[1; 40])).concat(), 0),
        ([whole(FILES, &[1]), whole(FILES, &[2]), whole(12, &[3])].concat(), 2), (whole(12, &[3]).repeat(1000), 1),
        ((0..200).flat_map(|i| entry(0xc000, &alloc::format!("Name {i}"), 1, &[1])).collect(), 64)] {
        give(&packed);
        let (mut last, mut count) = (0, 0);
        loop {
            last = EnumClipboardFormats(last);
            if last == 0 {
                break;
            }
            assert!(GetClipboardData(last) != 0);
            count += 1;
        }
        assert!(count == found, "{count} statt {found}");
        CloseClipboard();
    }
    // Dateilisten ohne Ende oder mit falscher Stelle
    let mut endless = files();
    endless.truncate(endless.len() - 4);
    let mut far = files();
    far[..4].copy_from_slice(&u32::MAX.to_le_bytes());
    for (list, wanted) in [(&endless[..], 2), (&far[..], 0), (&[20, 0, 0, 0, 1], 0), (&[], 0)] {
        give(&whole(FILES, list));
        assert!(DragQueryFileW(GetClipboardData(FILES), u32::MAX, null_mut(), 0) == wanted, "{wanted}");
        CloseClipboard();
    }
    DestroyWindow(window);
}
