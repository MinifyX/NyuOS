// SPDX-License-Identifier: GPL-2.0-or-later
//! Drucken: der Drucker in `winspool.drv`, sein DC in `gdi32`, das Druckfenster in `comdlg32` und was danach im PDF steht.
use crate::say;
use alloc::{string::String, vec, vec::Vec};
use core::ptr::null;
use nt::Word;

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateDCW(driver: *const u16, device: *const u16, port: *const u16, mode: *const u8) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn GetDeviceCaps(dc: u64, index: i32) -> i32;
    fn StartDocW(dc: u64, order: *const Order) -> i32;
    fn EndDoc(dc: u64) -> i32;
    fn AbortDoc(dc: u64) -> i32;
    fn StartPage(dc: u64) -> i32;
    fn EndPage(dc: u64) -> i32;
    fn ResetDCW(dc: u64, mode: *const u8) -> u64;
    fn TextOutW(dc: u64, x: i32, y: i32, text: *const u16, count: i32) -> i32;
    fn Rectangle(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn Ellipse(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn CreateSolidBrush(color: u32) -> u64;
    fn CreateFontW(height: i32, width: i32, angle: i32, slope: i32, weight: i32, italic: u32, underline: u32, strike: u32, set: u32, a: u32, b: u32, c: u32, family: u32, name: *const u16) -> u64;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn StretchDIBits(dc: u64, x: i32, y: i32, width: i32, height: i32, from_x: i32, from_y: i32, from_width: i32, from_height: i32, bits: *const u32, info: *const u32, usage: u32, code: u32) -> i32;
    fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, how: u32) -> i32;
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn CreateCompatibleBitmap(dc: u64, width: i32, height: i32) -> u64;
    fn PatBlt(dc: u64, x: i32, y: i32, width: i32, height: i32, code: u32) -> i32;
}
#[bridge::import]
#[link(name = "comdlg32", kind = "raw-dylib")]
extern "system" {
    fn PrintDlgW(request: *mut Print) -> i32;
    fn PageSetupDlgW(request: *mut Setup) -> i32;
    fn CommDlgExtendedError() -> u32;
}
#[bridge::import]
#[link(name = "winspool.drv", kind = "raw-dylib", modifiers = "+verbatim")]
extern "system" {
    fn EnumPrintersW(flags: u32, name: *const u16, level: u32, buffer: *mut u8, size: u32, needed: *mut u32, count: *mut u32) -> i32;
    fn GetDefaultPrinterW(name: *mut u16, size: *mut u32) -> i32;
    fn OpenPrinterW(name: *const u16, handle: *mut Word, defaults: u64) -> i32;
    fn ClosePrinter(printer: u64) -> i32;
    fn DocumentPropertiesW(window: u64, printer: u64, name: *const u16, output: *mut u8, input: *const u8, mode: u32) -> i32;
    fn DeviceCapabilitiesW(name: *const u16, port: u64, capability: u16, output: *mut u8, mode: *const u8) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn SetTimer(window: u64, number: u64, period: u32, work: unsafe extern "system" fn(Word, u32, Word, u32)) -> u64;
    fn KillTimer(window: u64, number: u64) -> i32;
    fn FindWindowW(class: *const u16, title: *const u16) -> u64;
    fn SendMessageW(window: u64, message: u32, first: u64, second: i64) -> i64;
    fn PostMessageW(window: u64, message: u32, first: u64, second: i64) -> i32;
    fn SetDlgItemTextW(dialog: u64, number: i32, text: *const u16) -> i32;
    fn SendDlgItemMessageW(dialog: u64, number: i32, message: u32, first: u64, second: i64) -> i64;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn GetLastError() -> u32;
    fn GlobalFree(memory: u64) -> u64;
    fn CreateFileW(path: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, buffer: *mut u8, size: u32, done: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn DeleteFileW(path: *const u16) -> i32;
}
#[repr(C)]
struct Order {
    size: i32,
    name: *const u16,
    output: *const u16,
    data: *const u16,
    kind: u32,
}
#[repr(C)]
#[cfg_attr(target_arch = "x86", repr(packed))]
#[derive(Clone, Copy)]
struct Print {
    size: u32,
    owner: Word,
    blocks: [Word; 2],
    dc: Word,
    flags: u32,
    pages: [u16; 5],
    instance: Word,
    rest: [Word; 7],
}
#[repr(C)]
struct Setup {
    size: u32,
    owner: Word,
    blocks: [Word; 2],
    flags: u32,
    paper: [i32; 2],
    least: [i32; 4],
    margins: [i32; 4],
    rest: [Word; 6],
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
const NAME: &str = "Als PDF sichern";
const COMMAND: u32 = 0x111;

/// Beantwortet die Fenster, so wie es jemand mit der Maus täte. Dieser Prozess hat sonst keine Fenster mit diesen Titeln.
unsafe extern "system" fn answer(_: Word, _: u32, _: Word, _: u32) {
    let find = |title: &str| Some(FindWindowW(null(), wide(title).as_ptr())).filter(|&window| window != 0);
    let pick = |dialog: u64, number: i32, at: u64| {
        SendDlgItemMessageW(dialog, number, 0x14e, at, 0);
        SendMessageW(dialog, COMMAND, number as u64 | 1 << 16, 0);
    };
    if let Some(dialog) = find("Drucken") {
        // Bereich, A5, quer
        pick(dialog, 11, SendDlgItemMessageW(dialog, 11, 0x146, 0, 0) as u64 - 1);
        SetDlgItemTextW(dialog, 12, wide("2-3").as_ptr());
        pick(dialog, 13, 2);
        pick(dialog, 14, 1);
        PostMessageW(dialog, COMMAND, 1, 0);
    } else if let Some(dialog) = find("Seite einrichten") {
        SetDlgItemTextW(dialog, 30, wide("3,5").as_ptr());
        PostMessageW(dialog, COMMAND, 1, 0);
    } else if let Some(dialog) = find(NAME) {
        SetDlgItemTextW(dialog, SAVE_NAME, wide(&place("gefragt.pdf")).as_ptr());
        PostMessageW(dialog, COMMAND, 1, 0);
    }
}
const SAVE_NAME: i32 = 13;

unsafe fn read(path: &str) -> Vec<u8> {
    let file = CreateFileW(wide(path).as_ptr(), 0x8000_0000, 1, 0, 3, 0, 0);
    assert!(file as Word != Word::MAX, "{path} fehlt, {}", GetLastError());
    let (mut all, mut part, mut done) = (Vec::new(), vec![0; 1 << 16], 1);
    while done > 0 {
        assert!(ReadFile(file, part.as_mut_ptr(), part.len() as u32, &mut done, 0) != 0);
        all.extend(&part[..done as usize]);
    }
    CloseHandle(file);
    all
}
fn find(data: &[u8], text: &str) -> Option<usize> {
    data.windows(text.len()).position(|part| part == text.as_bytes())
}
fn count(data: &[u8], text: &str) -> usize {
    data.windows(text.len()).filter(|part| *part == text.as_bytes()).count()
}
/// Alles Gepackte darin als Text, je Stück. Bilder und Schriften sind keiner und fallen weg.
fn texts(mut data: &[u8]) -> Vec<String> {
    let mut all = Vec::new();
    while let Some(at) = find(data, ">>\nstream\n") {
        data = &data[at + 10..];
        let end = find(data, "\nendstream").unwrap();
        let (mut given, mut out) = (false, Vec::new());
        let done = ordner::deflate::inflate::<()>(&mut |more| {
            if !core::mem::replace(&mut given, true) {
                more.extend(&data[2..end]); // Davor steht der Kopf von zlib.
            }
            Ok(())
        }, &mut |part| {
            out.extend(part);
            Ok(())
        });
        assert!(done.is_ok());
        all.extend(String::from_utf8(out).ok());
        data = &data[end..];
    }
    all
}

unsafe fn printers() {
    let (mut needed, mut found) = (0, 9);
    assert!(EnumPrintersW(6, null(), 4, core::ptr::null_mut(), 0, &mut needed, &mut found) == 0 && GetLastError() == 122 && found == 0 && needed > 32);
    for level in [1, 2, 4, 5] {
        EnumPrintersW(2, null(), level, core::ptr::null_mut(), 0, &mut needed, &mut found);
        let mut buffer = vec![0u64; needed as usize / 8 + 1];
        assert!(EnumPrintersW(2, null(), level, buffer.as_mut_ptr().cast(), needed, &mut needed, &mut found) == 1 && found == 1, "Stufe {level}");
        // An welcher Stelle der Name steht
        let at = [0, 2, 1, 0, 0, 0][level as usize];
        let name = base::text::slice(buffer.as_ptr().cast::<Word>().add(at).read() as usize as *const u16);
        assert!(String::from_utf16_lossy(name) == NAME, "Stufe {level}: {}", String::from_utf16_lossy(name));
    }
    let (mut name, mut size) = ([0u16; 64], 3);
    assert!(GetDefaultPrinterW(name.as_mut_ptr(), &mut size) == 0 && GetLastError() == 122 && size == NAME.len() as u32 + 1);
    assert!(GetDefaultPrinterW(name.as_mut_ptr(), &mut size) == 1 && name.starts_with(&wide(NAME)));
    let mut printer = 5;
    assert!(OpenPrinterW(wide("Fehlt").as_ptr(), &mut printer, 0) == 0 && GetLastError() == 1801 && printer == 0);
    assert!(OpenPrinterW(wide("als pdf sichern").as_ptr(), &mut printer, 0) == 1 && printer != 0);
    let printer = client::sign(printer);
    let mut mode = [0u8; 256];
    assert!(DocumentPropertiesW(0, printer, name.as_ptr(), core::ptr::null_mut(), null(), 0) == 220);
    assert!(DocumentPropertiesW(0, printer, name.as_ptr(), mode.as_mut_ptr(), null(), 2) == 1);
    let word = |mode: &[u8; 256], at: usize| i16::from_le_bytes([mode[at], mode[at + 1]]);
    assert!([68, 76, 78, 90].map(|at| word(&mode, at)) == [220, 1, 9, 600]);
    // Nur was angekreuzt ist, gilt. A3 quer
    (mode[72..76].copy_from_slice(&3u32.to_le_bytes()), mode[76] = 2, mode[78] = 8);
    let mut new = [0u8; 256];
    assert!(DocumentPropertiesW(0, printer, name.as_ptr(), new.as_mut_ptr(), mode.as_ptr(), 10) == 1);
    assert!([76, 78, 80, 82].map(|at| word(&new, at)) == [2, 8, 4200, 2970]);
    let papers = DeviceCapabilitiesW(name.as_ptr(), 0, 2, core::ptr::null_mut(), null());
    assert!(papers == 8 && DeviceCapabilitiesW(name.as_ptr(), 0, 16, core::ptr::null_mut(), null()) == papers);
    assert!(ClosePrinter(printer) == 1 && ClosePrinter(7) == 0 && GetLastError() == 6);
}
/// Eine Datei im Ordner für Vorläufiges, dort darf der Benutzer schreiben.
fn place(name: &str) -> String {
    let mut folder = [0u16; 300];
    let used = unsafe { GetTempPathW(300, folder.as_mut_ptr()) } as usize;
    String::from_utf16_lossy(&folder[..used]) + name
}
unsafe fn begin(dc: u64, name: &str, output: Option<&str>) -> i32 {
    let (name, output) = (wide(name), output.map(wide));
    StartDocW(dc, &Order { size: size_of::<Order>() as i32, name: name.as_ptr(), output: output.as_ref().map_or(null(), |path| path.as_ptr()), data: null(), kind: 0 })
}
unsafe fn write(dc: u64, x: i32, y: i32, text: &str) {
    let text: Vec<u16> = text.encode_utf16().collect();
    assert!(TextOutW(dc, x, y, text.as_ptr(), text.len() as i32) == 1);
}
unsafe fn paper() {
    assert!(CreateDCW(null(), wide("Fehlt").as_ptr(), null(), null()) == 0 && GetLastError() == 1801);
    let dc = CreateDCW(wide("WINSPOOL").as_ptr(), wide(NAME).as_ptr(), null(), null());
    assert!(dc != 0 && [2, 4, 6, 8, 10, 88, 90, 110, 111, 112].map(|index| GetDeviceCaps(dc, index)) == [2, 210, 297, 4961, 7016, 600, 600, 4961, 7016, 0]);
    // Ohne Auftrag gibt es keine Seite, und Zeichnen schadet nicht.
    assert!(StartPage(dc) == -1 && EndPage(dc) == -1 && EndDoc(dc) == -1);
    write(dc, 0, 0, "Nirgends");
    let path = &*place("gedruckt.pdf");
    assert!(begin(dc, "Prüfung", Some(path)) > 0 && begin(dc, "Noch einer", Some(path)) == -1);
    assert!(StartPage(dc) > 0);
    let font = CreateFontW(-100, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, wide("Segoe UI").as_ptr());
    let old_font = SelectObject(dc, font);
    write(dc, 400, 400, "Grüße aus NyuOS");
    let brush = CreateSolidBrush(0x0000_60ff);
    let old = SelectObject(dc, brush);
    assert!(Rectangle(dc, 400, 800, 1400, 1200) == 1 && Ellipse(dc, 1600, 800, 2600, 1200) == 1);
    // Vier Punkte in vier Farben, von unten nach oben
    let info = [40, 2, 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
    let bits = [0xffu32, 0xff00, 0xff_0000, 0xff_ff00];
    assert!(StretchDIBits(dc, 400, 1400, 1000, 1000, 0, 0, 2, 2, bits.as_ptr(), info.as_ptr(), 0, 0x00cc_0020) != 0);
    // Auch der Weg über ein passendes Bild im Speicher
    let (memory, bitmap) = (CreateCompatibleDC(dc), CreateCompatibleBitmap(dc, 40, 30));
    assert!(memory != 0 && bitmap != 0);
    let kept = SelectObject(memory, bitmap);
    assert!(PatBlt(memory, 0, 0, 40, 30, 0x00ff_0062) == 1 && BitBlt(dc, 1600, 1400, 40, 30, memory, 0, 0, 0x00cc_0020) == 1);
    SelectObject(memory, kept);
    assert!(DeleteObject(bitmap) == 1 && DeleteDC(memory) == 1);
    // Eine seltene Verknüpfung geht nur als Bild.
    assert!(BitBlt(dc, 1600, 1600, 100, 100, dc, 0, 0, 0x0055_0009) == 1);
    assert!(EndPage(dc) > 0);
    // Die zweite Seite liegt quer.
    let mut mode = [0u8; 220];
    (mode[68] = 220, mode[72] = 1, mode[76] = 2);
    assert!(ResetDCW(dc, mode.as_ptr()) == dc && GetDeviceCaps(dc, 8) == 7016 && GetDeviceCaps(dc, 10) == 4961);
    SelectObject(dc, font);
    assert!(StartPage(dc) > 0);
    write(dc, 400, 400, "Zweite Seite");
    assert!(ResetDCW(dc, mode.as_ptr()) == 0 && EndPage(dc) > 0 && EndDoc(dc) > 0);
    (SelectObject(dc, old), SelectObject(dc, old_font));
    assert!(DeleteObject(brush) == 1 && DeleteObject(font) == 1);

    let file = read(path);
    assert!(file.starts_with(b"%PDF-1.") && file.trim_ascii_end().ends_with(b"%%EOF") && count(&file, "/Type /Page ") == 2);
    assert!(count(&file, "/MediaBox [0 0 595.32 841.92]") == 1 && count(&file, "/MediaBox [0 0 841.92 595.32]") == 1, "Größe der Seiten");
    // Text steht als Text darin und nicht als Bild, dazu eine Tabelle, mit der er sich kopieren lässt.
    let texts = texts(&file);
    let pages: Vec<_> = texts.iter().filter(|text| text.contains(" TJ ET")).collect();
    assert!(pages.len() == 2 && pages.iter().all(|page| !page.contains("Grüße")));
    assert!(texts.iter().any(|text| text.contains("beginbfchar") || text.contains("beginbfrange")));
    let color = "1 0.376471 0 rg";
    assert!(pages[0].contains(color) && count(pages[0].as_bytes(), " Do") >= 2, "{}", pages[0]);
    // Abgebrochen bleibt keine Datei zurück.
    let gone = &*place("abgebrochen.pdf");
    assert!(begin(dc, "Weg", Some(gone)) > 0 && StartPage(dc) > 0 && AbortDoc(dc) > 0 && EndPage(dc) == -1);
    assert!(CreateFileW(wide(gone).as_ptr(), 0x8000_0000, 1, 0, 3, 0, 0) as Word == Word::MAX);
    assert!(DeleteDC(dc) == 1);
}
unsafe fn dialogs() {
    let timer = SetTimer(0, 0, 200, answer);
    let mut print = Print { size: size_of::<Print>() as u32, owner: 0, blocks: [0; 2], dc: 0, flags: 0x100, pages: [1, 1, 1, 9, 1], instance: 0, rest: [0; 7] };
    // Mit falscher Größe und nur mit den Vorgaben kommt kein Fenster.
    print.size = 7;
    assert!(PrintDlgW(&mut print) == 0 && CommDlgExtendedError() == 1);
    (print.size, print.flags) = (size_of::<Print>() as u32, 0x500);
    assert!(PrintDlgW(&mut print) == 1 && CommDlgExtendedError() == 0);
    let (dc, blocks) = (client::sign(print.dc), print.blocks);
    assert!(GetDeviceCaps(dc, 8) == 4961 && blocks.iter().all(|&block| block != 0) && DeleteDC(dc) == 1);
    // Jetzt mit Fenster: Seiten 2 bis 3 auf A5 quer
    print.flags = 0x100;
    assert!(PrintDlgW(&mut print) == 1, "{}", CommDlgExtendedError());
    let (dc, flags, pages, blocks) = (client::sign(print.dc), print.flags, print.pages, print.blocks);
    assert!(flags & 3 == 2 && pages[..2] == [2, 3], "{flags:x} {pages:?}");
    assert!([8, 10].map(|index| GetDeviceCaps(dc, index)) == [4961, 3496], "{}", GetDeviceCaps(dc, 10));
    let mut setup = Setup { size: size_of::<Setup>() as u32, owner: 0, blocks, flags: 0, paper: [0; 2], least: [0; 4], margins: [0; 4], rest: [0; 6] };
    assert!(PageSetupDlgW(&mut setup) == 1 && setup.paper == [21000, 14800] && setup.margins == [3500, 2500, 2500, 2500], "{:?} {:?}", setup.paper, setup.margins);
    setup.blocks.iter().for_each(|&block| _ = GlobalFree(client::sign(block)));
    // Ohne Datei fragt der Drucker, wohin.
    assert!(begin(dc, "Brief: an Mini", None) > 0, "{}", GetLastError());
    assert!(StartPage(dc) > 0);
    write(dc, 300, 300, "Gefragt");
    assert!(EndPage(dc) > 0 && EndDoc(dc) > 0 && DeleteDC(dc) == 1);
    KillTimer(0, timer);
    let path = &*place("gefragt.pdf");
    assert!(count(&read(path), "/Type /Page ") == 1);
    assert!(DeleteFileW(wide(path).as_ptr()) != 0 && DeleteFileW(wide(&place("gedruckt.pdf")).as_ptr()) != 0);
}
pub unsafe fn run() {
    printers();
    paper();
    dialogs();
    say!("Drucken: OK");
}
