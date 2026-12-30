// SPDX-License-Identifier: GPL-2.0-or-later
//! Was Spotify zum Starten verlangt. Läuft genauso auf echtem Windows, `music.txt` ist von dort.
use alloc::{format, string::String, vec, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, Ordering::SeqCst}};
use nt::Word;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn GetCurrentProcess() -> u64;
    fn GetThreadUILanguage() -> u16;
    fn GetUserDefaultUILanguage() -> u16;
    fn CreateThreadpoolTimer(callback: usize, context: u64, environment: u64) -> u64;
    fn CloseThreadpoolTimer(timer: u64);
    fn WaitForThreadpoolTimerCallbacks(timer: u64, cancel: i32);
    fn Sleep(milliseconds: u32);
}
#[bridge::import]
#[link(name = "api-ms-win-core-threadpool-l1-2-0", kind = "raw-dylib")]
extern "system" {
    fn SetThreadpoolTimerEx(timer: u64, due: *const i64, period: u32, window: u32) -> i32;
}
#[bridge::import]
#[link(name = "api-ms-win-appmodel-runtime-l1-1-0", kind = "raw-dylib")]
extern "system" {
    fn GetPackageFamilyName(process: u64, size: *mut u32, name: *mut u16) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn GetCurrentHwProfileW(profile: *mut u16) -> i32;
    fn RegSetKeyValueA(key: u64, below: *const u8, name: *const u8, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegGetValueA(key: u64, below: *const u8, name: *const u8, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegDeleteKeyA(key: u64, below: *const u8) -> u32;
    fn CryptEnumProvidersW(at: u32, reserved: u64, flags: u32, kind: *mut u32, name: *mut u16, size: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "propsys", kind = "raw-dylib")]
extern "system" {
    fn PSStringFromPropertyKey(key: *const [u32; 5], text: *mut u16, room: u32) -> u32;
}
#[bridge::import]
#[link(name = "gdiplus", kind = "raw-dylib")]
extern "system" {
    fn GdiplusStartup(token: *mut u64, input: *const Start, output: *mut u8) -> i32;
    fn GdiplusShutdown(token: u64);
    fn GdipCreateBitmapFromScan0(width: i32, height: i32, stride: i32, format: i32, bits: *mut u8, bitmap: *mut u64) -> i32;
    fn GdipDisposeImage(image: u64) -> i32;
    fn GdipGetImageGraphicsContext(image: u64, graphics: *mut u64) -> i32;
    fn GdipDeleteGraphics(graphics: u64) -> i32;
    fn GdipCreateSolidFill(color: u32, brush: *mut u64) -> i32;
    fn GdipDeleteBrush(brush: u64) -> i32;
    fn GdipSetInterpolationMode(graphics: u64, mode: i32) -> i32;
    fn GdipSetTextRenderingHint(graphics: u64, hint: i32) -> i32;
    fn GdipDrawImageRectRectI(graphics: u64, image: u64, x: i32, y: i32, width: i32, height: i32, from_x: i32, from_y: i32, from_width: i32, from_height: i32,
        unit: i32, attributes: u64, callback: usize, data: u64) -> i32;
    fn GdipCreateHICONFromBitmap(bitmap: u64, icon: *mut u64) -> i32;
    fn GdipCreateFontFamilyFromName(name: *const u16, collection: u64, family: *mut u64) -> i32;
    fn GdipGetGenericFontFamilySansSerif(family: *mut u64) -> i32;
    fn GdipDeleteFontFamily(family: u64) -> i32;
    fn GdipCreateFont(family: u64, size: f32, style: i32, unit: i32, font: *mut u64) -> i32;
    fn GdipDeleteFont(font: u64) -> i32;
    fn GdipStringFormatGetGenericDefault(format: *mut u64) -> i32;
    fn GdipCloneStringFormat(format: u64, clone: *mut u64) -> i32;
    fn GdipDeleteStringFormat(format: u64) -> i32;
    fn GdipSetStringFormatAlign(format: u64, align: i32) -> i32;
    fn GdipSetStringFormatLineAlign(format: u64, align: i32) -> i32;
    fn GdipDrawString(graphics: u64, text: *const u16, length: i32, font: u64, area: *const [f32; 4], format: u64, brush: u64) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn DestroyIcon(icon: u64) -> i32;
    #[allow(clashing_extern_declarations)] // derselbe Aufbau wie in `icons`
    fn GetIconInfo(icon: u64, info: *mut Icon) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn GetObjectW(object: u64, size: i32, buffer: *mut u8) -> i32;
    fn DeleteObject(object: u64) -> i32;
}
#[repr(C)]
struct Start {
    version: u32,
    debug: Word,
    no_thread: i32,
    no_codecs: i32,
}
/// ICONINFO
#[repr(C)]
#[derive(Default)]
struct Icon {
    icon: i32,
    x: u32,
    y: u32,
    mask: Word,
    color: Word,
}
/// BITMAP
#[repr(C)]
#[derive(Default)]
struct Bitmap {
    kind: i32,
    width: i32,
    height: i32,
    stride: i32,
    planes: u16,
    bits: u16,
    data: Word,
}
const USER: u64 = 0xffff_ffff_8000_0001;
const ARGB: i32 = 0x26_200a;
const SIDE: i32 = 32;

static RUNS: AtomicU32 = AtomicU32::new(0);
#[bridge::callback]
unsafe extern "system" fn tick(_instance: u64, _context: u64, _timer: u64) {
    RUNS.fetch_add(1, SeqCst);
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    system(&mut out);
    let (mut token, start) = (0, Start { version: 1, debug: 0, no_thread: 0, no_codecs: 0 });
    GdiplusStartup(&mut token, &start, null_mut());
    pictures(&mut out);
    letters(&mut out);
    GdiplusShutdown(token);
    out
}
unsafe fn system(out: &mut String) {
    *out += &format!("Sprache: {}\n", GetThreadUILanguage() == GetUserDefaultUILanguage());
    let mut size = 0;
    *out += &format!("Paket: {} {size}\n", GetPackageFamilyName(GetCurrentProcess(), &mut size, null_mut()));
    *out += &format!("Paket ohne Länge: {}\n", GetPackageFamilyName(GetCurrentProcess(), null_mut(), null_mut()));

    let timer = CreateThreadpoolTimer(tick as *const () as usize, 0, 0);
    // Weit weg, neu gestellt, abgesagt, nochmal abgesagt
    let (far, soon) = (-600_000_000i64, -10_000i64);
    let first = SetThreadpoolTimerEx(timer, &far, 0, 0);
    let again = SetThreadpoolTimerEx(timer, &far, 0, 0);
    let stopped = SetThreadpoolTimerEx(timer, null(), 0, 0);
    let nothing = SetThreadpoolTimerEx(timer, null(), 0, 0);
    SetThreadpoolTimerEx(timer, &soon, 0, 0);
    for _ in 0..500 {
        if RUNS.load(SeqCst) != 0 {
            break;
        }
        Sleep(10);
    }
    WaitForThreadpoolTimerCallbacks(timer, 0);
    let after = SetThreadpoolTimerEx(timer, &far, 0, 0);
    *out += &format!("Uhr: {first} {again} {stopped} {nothing}, danach {after}, gelaufen {}\n", RUNS.load(SeqCst));
    SetThreadpoolTimerEx(timer, null(), 0, 0);
    CloseThreadpoolTimer(timer);

    let mut profile = [0u16; 121];
    let status = GetCurrentHwProfileW(profile.as_mut_ptr());
    *out += &format!("Hardware: {status} {} {}, Name {}\n", profile[2] == u16::from(b'{'), profile[39] == u16::from(b'}') && profile[40] == 0, profile[41] != 0);

    const PLACE: &[u8] = b"Software\\Nyu Musik\0";
    let status = RegSetKeyValueA(USER, PLACE.as_ptr(), c"Wert".as_ptr().cast(), 1, b"uber\0".as_ptr(), 5);
    let (mut text, mut size, mut kind) = ([0u8; 16], 16, 0);
    let read = RegGetValueA(USER, PLACE.as_ptr(), c"Wert".as_ptr().cast(), 2, &mut kind, text.as_mut_ptr(), &mut size);
    *out += &format!("Registry: {status} {read} {kind} {size} {:02x?} {}\n", &text[..5], RegDeleteKeyA(USER, PLACE.as_ptr()));

    for at in [0, 3, 99] {
        let (mut kind, mut size, mut name) = (0, 0, [0u16; 100]);
        SetLastError(0);
        let asked = CryptEnumProvidersW(at, 0, 0, &mut kind, null_mut(), &mut size);
        *out += &format!("Anbieter {at}: {asked} {}", if asked == 0 { GetLastError() } else { 0 });
        let mut small = 4;
        SetLastError(0);
        let short = CryptEnumProvidersW(at, 0, 0, &mut kind, name.as_mut_ptr(), &mut small);
        *out += &format!(", zu klein {short} {} {}", GetLastError(), small == size);
        let got = CryptEnumProvidersW(at, 0, 0, &mut kind, name.as_mut_ptr(), &mut size);
        let length = name.iter().position(|&unit| unit == 0).unwrap_or(0);
        *out += &format!(", {got} {}\n", size as usize == 2 * (length + 1));
    }
    let key = [0xf29f_85e0, 0x1068_4ff9, 0x0008_91ab, 0xd9b3_272b, 14];
    let mut text = [0u16; 60];
    let status = PSStringFromPropertyKey(&key, text.as_mut_ptr(), 60);
    let end = text.iter().position(|&unit| unit == 0).unwrap_or(0);
    *out += &format!("Eigenschaft: {status:x} {}\n", String::from_utf16_lossy(&text[..end]));
    *out += &format!("  zu kurz: {:x}\n", PSStringFromPropertyKey(&key, text.as_mut_ptr(), 20));
}
struct Sheet {
    bits: Vec<u32>,
    image: u64,
    graphics: u64,
}
impl Sheet {
    unsafe fn new() -> Self {
        let mut sheet = Sheet { bits: vec![0; (SIDE * SIDE) as usize], image: 0, graphics: 0 };
        GdipCreateBitmapFromScan0(SIDE, SIDE, 4 * SIDE, ARGB, sheet.bits.as_mut_ptr().cast(), &mut sheet.image);
        GdipGetImageGraphicsContext(sheet.image, &mut sheet.graphics);
        sheet
    }
    /// Was bemalt ist: links, oben, rechts, unten
    fn area(&self) -> Option<[i32; 4]> {
        let used = || (0..SIDE * SIDE).filter(|&at| unsafe { self.bits.as_ptr().add(at as usize).read_volatile() } >> 24 > 64);
        Some([used().map(|at| at % SIDE).min()?, used().next()? / SIDE, used().map(|at| at % SIDE).max()?, used().last()? / SIDE])
    }
}
impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.graphics);
            GdipDisposeImage(self.image);
        }
    }
}
unsafe fn pictures(out: &mut String) {
    // Vier Felder zu je zwei Punkten, daraus eins und alles
    let mut source: Vec<u32> = (0..16).map(|at| [0xffff_0000, 0xff00_ff00, 0xff00_00ff, 0xffff_ffff][at % 4 / 2 + at / 8 * 2]).collect();
    let mut image = 0;
    GdipCreateBitmapFromScan0(4, 4, 16, ARGB, source.as_mut_ptr().cast(), &mut image);
    for (name, to, from) in [("gleich groß", [3, 5, 2, 2], [2, 0, 2, 2]), ("doppelt", [0, 0, 8, 8], [0, 0, 4, 4]), ("nichts", [0, 0, 4, 4], [0, 0, 0, 0])] {
        let sheet = Sheet::new();
        GdipSetInterpolationMode(sheet.graphics, 5);
        let ([x, y, width, height], [a, b, c, d]) = (to, from);
        let status = GdipDrawImageRectRectI(sheet.graphics, image, x, y, width, height, a, b, c, d, 2, 0, 0, 0);
        // Vergrößert verwischen die Ränder bei uns immer, unter Windows je nach Einstellung. Darum zählt dann nur die Farbe.
        let area = (width != 2 * c || c == 0).then(|| sheet.area());
        *out += &format!("Stück {name}: {status} {area:?} {:08x}\n", sheet.bits[(y * SIDE + x) as usize]);
    }
    let sheet = Sheet::new();
    *out += &format!("Stück ohne Bild: {}\n", GdipDrawImageRectRectI(sheet.graphics, 0, 0, 0, 4, 4, 0, 0, 4, 4, 2, 0, 0, 0));
    let mut icon = 0;
    let status = GdipCreateHICONFromBitmap(image, &mut icon);
    let (mut info, mut bitmap) = (Icon::default(), Bitmap::default());
    let known = GetIconInfo(icon, &mut info);
    GetObjectW(info.color as u64, size_of::<Bitmap>() as i32, (&raw mut bitmap).cast());
    *out += &format!("Symbol: {status} {known}, {} {}x{} {}\n", info.icon, bitmap.width, bitmap.height, bitmap.bits);
    DeleteObject(info.color as u64);
    DeleteObject(info.mask as u64);
    *out += &format!("  ohne Bild: {}, weg {}\n", GdipCreateHICONFromBitmap(0, &mut icon), DestroyIcon(icon));
    GdipDisposeImage(image);
}
unsafe fn letters(out: &mut String) {
    let (mut family, mut other, mut font, mut brush) = (0, 0, 0, 0);
    let named = GdipCreateFontFamilyFromName(crate::wide("Arial").as_ptr(), 0, &mut family);
    *out += &format!("Familie: {named} {}\n", GdipGetGenericFontFamilySansSerif(&mut other));
    let mut wrong = 0;
    *out += &format!("Schrift: {}", GdipCreateFont(family, 16.0, 0, 2, &mut font));
    for (size, unit) in [(0.0, 2), (-3.0, 2), (16.0, 1), (16.0, 7)] {
        *out += &format!(" {}", GdipCreateFont(family, size, 0, unit, &mut wrong));
    }
    *out += "\n";
    GdipCreateSolidFill(0xffff_ffff, &mut brush);
    let text = crate::wide("H");
    for along in 0..3 {
        for across in 0..3 {
            let (sheet, mut format, mut own) = (Sheet::new(), 0, 0);
            GdipStringFormatGetGenericDefault(&mut format);
            GdipCloneStringFormat(format, &mut own);
            GdipSetTextRenderingHint(sheet.graphics, 4);
            let set = (GdipSetStringFormatAlign(own, along), GdipSetStringFormatLineAlign(own, across));
            let status = GdipDrawString(sheet.graphics, text.as_ptr(), -1, font, &[0.0, 0.0, SIDE as f32, SIDE as f32], own, brush);
            // Wo der Buchstabe liegt: am Anfang, in der Mitte, am Ende. Bei Windows liegt er bei 8, 14 und 20 oder 8, 16 und 24.
            let third = |middle: i32| match middle { ..=10 => "Anfang", 11..=17 => "Mitte", _ => "Ende" };
            let area = sheet.area().unwrap_or_default();
            *out += &format!("Text {along} {across}: {set:?} {status} {} {}\n", third((area[0] + area[2]) / 2), third((area[1] + area[3]) / 2));
            GdipDeleteStringFormat(own);
        }
    }
    let sheet = Sheet::new();
    let area = [0.0, 0.0, 30.0, 30.0];
    *out += &format!("ohne Text {}, ohne Schrift {}, ohne Pinsel {}, ohne Format {}", GdipDrawString(sheet.graphics, null(), 1, font, &area, 0, brush),
        GdipDrawString(sheet.graphics, text.as_ptr(), 1, 0, &area, 0, brush), GdipDrawString(sheet.graphics, text.as_ptr(), 1, font, &area, 0, 0),
        GdipDrawString(sheet.graphics, text.as_ptr(), 1, font, &area, 0, brush));
    *out += &format!(", Rand {:?}, Ausrichtung ohne Format {}\n", [-1, 6].map(|hint| GdipSetTextRenderingHint(sheet.graphics, hint)), GdipSetStringFormatAlign(0, 1));
    GdipDeleteBrush(brush);
    GdipDeleteFont(font);
    GdipDeleteFontFamily(family);
}
