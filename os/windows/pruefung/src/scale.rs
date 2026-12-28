// SPDX-License-Identifier: GPL-2.0-or-later
//! Feine Bildschirme: Ein Programm darf davon nichts merken, außer dass sich die Größe des Bildschirms ändert.
use crate::api::{PeekMessageW, DispatchMessageW};
use crate::{say, wide, Random};
use alloc::{vec, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use grafik::{Rect, Scale};
use gui::*;
use nt::window::INFO_WORDS;

nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetDC(window: u64) -> u64;
    fn GetSysColorBrush(index: i32) -> u64;
    fn ReleaseDC(window: u64, dc: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleBitmap(dc: u64, width: i32, height: i32) -> u64;
    fn CreateDIBSection(dc: u64, info: *const u8, usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, code: u32) -> i32;
    fn PatBlt(dc: u64, x: i32, y: i32, width: i32, height: i32, code: u32) -> i32;
    fn SetPixel(dc: u64, x: i32, y: i32, color: u32) -> u32;
    fn GetPixel(dc: u64, x: i32, y: i32) -> u32;
    fn Rectangle(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn GetClipBox(dc: u64, area: *mut Rect) -> i32;
    fn NyuBitmapBits(bitmap: u64, size: *mut [i32; 2]) -> *const u32;
}
const COPY: u32 = 0xcc_0020;
const WIDTH: i32 = 90;
const HEIGHT: i32 = 60;

static CHANGED: AtomicU32 = AtomicU32::new(0);
static COLORS: AtomicU32 = AtomicU32::new(0);
#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x7e => {
            assert!(first == 32 && second == i64::from(GetSystemMetrics(1)) << 16 | i64::from(GetSystemMetrics(0)));
            CHANGED.fetch_add(1, Relaxed);
        }
        0x15 => drop(COLORS.fetch_add(1, Relaxed)),
        0xf => {
            let mut paint = Paint::default();
            let dc = BeginPaint(window, &mut paint);
            fill(dc, &paint.area, 0x20_4060);
            EndPaint(window, &paint);
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}
fn info() -> [u32; INFO_WORDS] {
    let mut info = [0; INFO_WORDS];
    unsafe { NtUserGetDesktopInfo(&mut info) };
    info
}
unsafe fn section(dc: u64) -> (u64, &'static mut [u32]) {
    let (header, mut bits) = ([40, WIDTH as u32, -HEIGHT as u32, 32 << 16 | 1, 0, 0, 0, 0, 0, 0], core::ptr::null_mut());
    let bitmap = CreateDIBSection(dc, header.as_ptr().cast(), 0, &mut bits, 0, 0);
    assert!(bitmap != 0);
    (bitmap, core::slice::from_raw_parts_mut(bits, (WIDTH * HEIGHT) as usize))
}

/// Zeichnet dasselbe in ein Bild für den Bildschirm und in ein eigenes und vergleicht Punkt für Punkt.
unsafe fn drawing(random: &mut Random) {
    let [fine, plain, source] = [0; 3].map(|_| CreateCompatibleDC(0));
    // Passend zum Bildschirm. Zu einem frischen Speicher-DC passt nur ein Bild mit zwei Farben.
    let display = GetDC(0);
    let screen = CreateCompatibleBitmap(display, WIDTH, HEIGHT);
    ReleaseDC(0, display);
    let (own, wanted) = section(plain);
    let (pattern, colors) = section(source);
    colors.iter_mut().for_each(|pixel| *pixel = random.below(1 << 24) as u32);
    for (dc, bitmap) in [(fine, screen), (plain, own), (source, pattern)] {
        SelectObject(dc, bitmap);
    }
    let mut about = [0i32; 8];
    assert!(GetObjectW(screen, crate::api::PICTURE, about.as_mut_ptr().cast()) == crate::api::PICTURE && about[1..3] == [WIDTH, HEIGHT]);
    let mut seen = vec![0; wanted.len()];
    for round in 0..600 {
        let mut at = |most: i32| random.below(most as u64 + 20) as i32 - 10;
        let (x, y, width, height) = (at(WIDTH), at(HEIGHT), at(40).max(1), at(40).max(1));
        let (kind, tone, from) = (at(7) + 10, at(1 << 22) as u32 & 0xff_ffff, (at(WIDTH - 40).max(0), at(HEIGHT - 40).max(0)));
        let clip = Rect::sized(at(WIDTH), at(HEIGHT), at(WIDTH).max(1), at(HEIGHT).max(1));
        let brush = CreateSolidBrush(tone);
        let pen = CreatePen(0, 1, tone);
        let mut boxes = [Rect::default(); 2];
        for (dc, found) in [fine, plain].into_iter().zip(&mut boxes) {
            SaveDC(dc);
            if tone % 3 == 0 {
                IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
            }
            GetClipBox(dc, found);
            SelectObject(dc, brush);
            SelectObject(dc, if kind % 2 == 0 { pen } else { GetStockObject(8) });
            match kind % 7 {
                0 => drop(FillRect(dc, &Rect::sized(x, y, width, height), brush)),
                1 => drop(PatBlt(dc, x, y, width, height, 0x55_0009)),
                2 => drop(SetPixel(dc, x, y, tone)),
                3 => drop(Rectangle(dc, x, y, x + width, y + height)),
                4 => {
                    MoveToEx(dc, x, y, core::ptr::null_mut());
                    LineTo(dc, x + width - 20, y);
                    LineTo(dc, x + width - 20, y + height - 20);
                }
                5 => drop(BitBlt(dc, x, y, width, height, source, from.0, from.1, COPY)),
                _ => drop(BitBlt(dc, x, y, width, height, source, from.0, from.1, 0x66_0046)),
            }
            RestoreDC(dc, -1);
        }
        DeleteObject(brush);
        DeleteObject(pen);
        assert!(boxes[0] == boxes[1], "Ausschnitt {boxes:?}");
        assert!(NyuCopyBitmap(screen, seen.as_mut_ptr(), WIDTH, HEIGHT) == 1);
        let wrong = (0..seen.len()).find(|&i| (seen[i] ^ wanted[i]) & 0xff_ffff != 0);
        assert!(wrong.is_none(), "Runde {round}, Art {}, {:?}, Stelle {wrong:?}", kind % 7, (x, y, width, height));
        assert!(!(0..WIDTH).contains(&x) || !(0..HEIGHT).contains(&y) || GetPixel(fine, x, y) == GetPixel(plain, x, y));
    }
    // Hin und zurück ist es wieder dasselbe.
    BitBlt(fine, 0, 0, WIDTH, HEIGHT, source, 0, 0, COPY);
    BitBlt(plain, 0, 0, WIDTH, HEIGHT, fine, 0, 0, COPY);
    assert!(wanted == colors);
    // Ein Rahmen behält beim Kopieren alle vier Seiten, egal wohin.
    let second = CreateCompatibleBitmap(fine, WIDTH, HEIGHT);
    let target = CreateCompatibleDC(0);
    SelectObject(target, second);
    let scale = Scale::new(info()[7] as i32);
    for (x, y, width, height) in (0..8).flat_map(|x| (20..28).map(move |width| (x, 7 - x, width, width - 3))) {
        let all = Rect::new(0, 0, WIDTH, HEIGHT);
        fill(fine, &all, 0xffffff);
        fill(target, &all, 0xffffff);
        SelectObject(fine, GetStockObject(7));
        Rectangle(fine, 0, 0, width, height);
        BitBlt(target, x, y, width, height, fine, 0, 0, COPY);
        let mut size = [0; 2];
        let bits = NyuBitmapBits(second, &mut size);
        assert!(size == [scale.to(WIDTH), scale.to(HEIGHT)]);
        let real = scale.rect(&Rect::sized(x, y, width, height));
        let black = |x: i32, y: i32| bits.add((y * size[0] + x) as usize).read() & 0xff_ffff == 0;
        let whole = (real.left..real.right).all(|x| black(x, real.top) && black(x, real.bottom - 1))
            && (real.top..real.bottom).all(|y| black(real.left, y) && black(real.right - 1, y));
        assert!(whole, "Am Rahmen fehlt etwas: {:?}", (x, y, width, height));
    }
    for (dc, bitmap) in [(fine, screen), (plain, own), (source, pattern), (target, second)] {
        DeleteDC(dc);
        DeleteObject(bitmap);
    }
}

pub unsafe fn run() {
    let mut random = Random(0x1234_5678_9abc);
    drawing(&mut random);
    let name = wide("Feiner");
    let class = Class { size: size_of::<Class>() as u32, style: 0, proc, class_extra: 0, window_extra: 0, instance: 0, icon: 0, cursor: 0, background: 0,
        menu: core::ptr::null(), name: name.as_ptr(), small_icon: 0 };
    assert!(RegisterClassExW(&class) != 0);
    let window = CreateWindowExW(0, name.as_ptr(), name.as_ptr(), 0x10cf_0000, 40, 40, 420, 200, 0, 0, 0, 0);
    let sizes = || [0, 1].map(|index| GetSystemMetrics(index));
    let before: Vec<i32> = sizes().to_vec();
    for (percent, wanted) in [(100, [1280, 800]), (125, [1024, 640]), (100, [1280, 800])] {
        let (count, new) = (CHANGED.load(Relaxed), info()[7] != percent);
        let status = NyuSetScale(percent);
        assert!(status == nt::Status::SUCCESS, "{percent}: {:x}", status.0);
        let mut message = [0; 6];
        while PeekMessageW(&mut message, 0, 0, 0, 1) != 0 {
            DispatchMessageW(&message);
        }
        assert!(sizes() == wanted && CHANGED.load(Relaxed) == count + u32::from(new), "{percent}: {:?} nach {before:?}", sizes());
        let mut client = Rect::default();
        GetClientRect(window, &mut client);
        assert!(client.width() == 418 || client.width() == 420, "{client:?}");
        let dc = GetDC(window);
        assert!(GetPixel(dc, client.right - 1, client.bottom - 1) == 0x20_4060);
        ReleaseDC(window, dc);
        drawing(&mut random);
    }
    // Der Benutzer färbt alles ein: Das Programm erfährt es und bekommt die neue Farbe.
    for (count, tint) in [Some(0xf5d547), Some(0x1f9d76), None].into_iter().enumerate() {
        assert!(NyuSetTint(tint.map_or(0, |tint| nt::window::TINTED | tint)) == nt::Status::SUCCESS);
        let mut message = [0; 6];
        while PeekMessageW(&mut message, 0, 0, 0, 1) != 0 {
            DispatchMessageW(&message);
        }
        assert!(COLORS.load(Relaxed) == count as u32 + 1 && GetSysColor(13) == color(grafik::accent(tint)), "{tint:x?}");
        let mut brush = [0u32; 4];
        assert!(GetObjectW(GetSysColorBrush(13), 16, brush.as_mut_ptr().cast()) == 16 && brush[1] == GetSysColor(13));
    }
    DestroyWindow(window);
    say!("Feiner Bildschirm geprüft");
}
