// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die `gdi32` nur noch dem Namen nach hat oder auf einem Speicher-DC ablehnt: Farbprofile, Gammakurve, Druck, Punktformate,
//! Farbtafeln des Bildschirms. Dazu Farbverläufe. Läuft genauso auf echtem Windows, `remains.txt` stammt von dort.
use alloc::{format, string::String, vec::Vec};
use core::ptr::null_mut;

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn CreateDIBSection(dc: u64, info: *const u32, usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn GdiFlush() -> i32;
    fn CreateCompatibleBitmap(dc: u64, width: i32, height: i32) -> u64;
    fn GetObjectW(object: u64, size: i32, target: *mut u8) -> i32;
    fn CreatePalette(palette: *const u16) -> u64;
    fn GetPaletteEntries(palette: u64, start: u32, count: u32, colors: *mut u32) -> u32;
    fn ResizePalette(palette: u64, count: u32) -> i32;
    fn AnimatePalette(palette: u64, start: u32, count: u32, colors: *const u32) -> i32;
    fn CreateHalftonePalette(dc: u64) -> u64;
    fn GetSystemPaletteEntries(dc: u64, start: u32, count: u32, colors: *mut u32) -> u32;
    fn GetSystemPaletteUse(dc: u64) -> u32;
    fn CancelDC(dc: u64) -> i32;
    fn GdiGetBatchLimit() -> u32;
    fn GdiSetBatchLimit(limit: u32) -> u32;
    fn GetAspectRatioFilterEx(dc: u64, size: *mut [i32; 2]) -> i32;
    fn GetColorAdjustment(dc: u64, target: *mut [u16; 12]) -> i32;
    fn SetColorAdjustment(dc: u64, from: *const [u16; 12]) -> i32;
    fn GetDeviceGammaRamp(dc: u64, target: *mut u16) -> i32;
    fn SetICMMode(dc: u64, mode: i32) -> i32;
    fn SetICMProfileW(dc: u64, name: *const u16) -> i32;
    fn SetICMProfileA(dc: u64, name: *const u8) -> i32;
    fn CreateColorSpaceW(space: *const u32) -> u64;
    fn CreateColorSpaceA(space: *const u32) -> u64;
    fn DeleteColorSpace(space: u64) -> i32;
    fn CheckColorsInGamut(dc: u64, colors: *const u32, result: *mut u8, count: u32) -> i32;
    fn ColorCorrectPalette(dc: u64, palette: u64, first: u32, count: u32) -> i32;
    fn ColorMatchToTarget(dc: u64, target: u64, action: u32) -> i32;
    fn GetPixelFormat(dc: u64) -> i32;
    fn Escape(dc: u64, kind: i32, size: i32, data: *const u8, target: *mut u8) -> i32;
    fn ExtEscape(dc: u64, kind: i32, size: i32, data: *const u8, room: i32, target: *mut u8) -> i32;
    fn DrawEscape(dc: u64, kind: i32, size: i32, data: *const u8) -> i32;
    fn SetAbortProc(dc: u64, work: u64) -> i32;
    fn ResetDCW(dc: u64, mode: *const u8) -> u64;
    fn AddFontResourceW(name: *const u16) -> i32;
    fn AddFontResourceA(name: *const u8) -> i32;
    fn AddFontResourceExW(name: *const u16, flags: u32, zero: u64) -> i32;
    fn AddFontResourceExA(name: *const u8, flags: u32, zero: u64) -> i32;
    fn RemoveFontResourceW(name: *const u16) -> i32;
    fn RemoveFontResourceA(name: *const u8) -> i32;
    fn RemoveFontResourceExW(name: *const u16, flags: u32, zero: u64) -> i32;
    fn RemoveFontResourceExA(name: *const u8, flags: u32, zero: u64) -> i32;
    fn CreateScalableFontResourceW(hidden: u32, target: *const u16, font: *const u16, path: *const u16) -> i32;
    fn GdiGradientFill(dc: u64, corners: *const Corner, count: u32, mesh: *const u32, figures: u32, mode: u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
#[repr(C)]
struct Corner(i32, i32, [u16; 4]);
macro_rules! tell {
    ($out:ident: $($call:expr),* $(,)?) => { $(
        SetLastError(77);
        let value = $call;
        let error = GetLastError();
        $out += &format!("{} = {} Fehler {error}\n", stringify!($call).split('(').next().unwrap_or(""), value as i64);
    )* };
}
pub unsafe fn run() -> String {
    let mut out = String::from("Reste\n");
    let (dc, no) = (CreateCompatibleDC(0), crate::wide("gibt-es-nicht.xyz"));
    let (wide, narrow) = (no.as_ptr(), c"gibt-es-nicht.xyz".as_ptr().cast::<u8>());
    let palette = CreatePalette([0x300u16, 2, 0x201, 3, 0x605, 7].as_ptr());
    let (mut colors, mut size, mut adjust, mut gamma, mut bytes) = ([9u32; 260], [9; 2], [9u16; 12], [0u16; 768], [0u8; 400]);
    for dc in [dc, 0] {
        out += if dc == 0 { "ohne DC\n" } else { "mit DC\n" };
        tell! { out:
            GetSystemPaletteEntries(dc, 0, 4, colors.as_mut_ptr()), GetSystemPaletteUse(dc), CancelDC(dc),
            GetAspectRatioFilterEx(dc, &mut size), GetColorAdjustment(dc, &mut adjust),
            GetDeviceGammaRamp(dc, gamma.as_mut_ptr()), SetICMMode(dc, 3), SetICMMode(dc, 1), SetICMMode(dc, 2),
            SetICMProfileW(dc, wide), SetICMProfileA(dc, narrow), CheckColorsInGamut(dc, [1, 2].as_ptr(), bytes.as_mut_ptr(), 2),
            ColorCorrectPalette(dc, palette, 0, 1), ColorMatchToTarget(dc, dc, 1), GetPixelFormat(dc),
            Escape(dc, 8, 0, core::ptr::null(), null_mut()), Escape(dc, 15, 4, bytes.as_ptr(), null_mut()), ExtEscape(dc, 8, 4, [15, 0, 0, 0].as_ptr(), 0, null_mut()),
            DrawEscape(dc, 8, 4, [15, 0, 0, 0].as_ptr()), SetAbortProc(dc, 0), ResetDCW(dc, bytes.as_ptr()) != 0,
        }
        out += &format!("{size:?} {adjust:?}\n");
    }
    tell! { out: SetColorAdjustment(dc, &[24, 1, 1, 10_000, 10_000, 10_000, 0, 10_000, 5, 0, 0, 0]), GetColorAdjustment(dc, &mut adjust) }
    out += &format!("{adjust:?}\n");
    tell! { out: SetColorAdjustment(dc, &[23, 1, 1, 10_000, 10_000, 10_000, 0, 10_000, 5, 0, 0, 0]), SetColorAdjustment(dc, &[24, 1, 9, 1, 10_000, 10_000, 0, 10_000, 500, 0, 0, 0]),
        GetColorAdjustment(dc, &mut adjust) }
    out += &format!("{adjust:?}\n");
    tell! { out: GdiGetBatchLimit(), GdiSetBatchLimit(5), GdiGetBatchLimit(), GdiSetBatchLimit(0), GdiGetBatchLimit(), GdiSetBatchLimit(500), GdiGetBatchLimit(), GdiSetBatchLimit(0),
        AddFontResourceW(wide), AddFontResourceA(narrow), AddFontResourceExW(wide, 0x10, 0), AddFontResourceExA(narrow, 0x10, 0), RemoveFontResourceW(wide), RemoveFontResourceA(narrow),
        RemoveFontResourceExW(wide, 0x10, 0), RemoveFontResourceExA(narrow, 0x10, 0), CreateScalableFontResourceW(0, wide, wide, core::ptr::null()),
        DeleteColorSpace(0), CreateColorSpaceW(colors.as_ptr()), CreateColorSpaceA(colors.as_ptr()) }
    // Farbtafeln
    let entries = |palette: u64| {
        let mut colors = [9u32; 260];
        let count = GetPaletteEntries(palette, 0, 260, colors.as_mut_ptr());
        colors[..count as usize].to_vec()
    };
    tell! { out: ResizePalette(palette, 4), AnimatePalette(palette, 1, 5, [0x04_0000_01u32, 0x04_0000_02, 0, 0, 0].as_ptr()), }
    out += &format!("{:x?}\n", entries(palette));
    tell! { out: AnimatePalette(palette, 0, 2, [0x01u32, 0x02].as_ptr()), ResizePalette(palette, 1), ResizePalette(palette, 0), ResizePalette(palette, 1025), ResizePalette(0, 5), AnimatePalette(0, 1, 1, colors.as_ptr()) }
    out += &format!("{:x?}\n", entries(palette));
    let own = CreateHalftonePalette(dc);
    let all = entries(own);
    out += &format!("Halbton {} {:x?}\n", all.len(), &all[..8]);
    DeleteObject(own);
    DeleteObject(palette);
    let mut info = [0u32; 8];
    SetLastError(77);
    let plain = CreateCompatibleBitmap(0, 5, 4);
    let error = GetLastError();
    GetObjectW(plain, core::mem::size_of::<nt::Word>() as i32 + 24, info.as_mut_ptr().cast());
    out += &format!("Bild ohne DC {} Fehler {error} {:?}\n", plain != 0, &info[..5]);
    DeleteObject(plain);
    // Verläufe
    let mut bits = null_mut::<u32>();
    let bitmap = CreateDIBSection(dc, [40u32, 12, -6i32 as u32, 0x20_0001, 0, 0, 0, 0, 0, 0, 0].as_ptr(), 0, &mut bits, 0, 0);
    let old = SelectObject(dc, bitmap);
    let corners = [Corner(1, 1, [0xff00, 0, 0x8000, 0]), Corner(11, 5, [0, 0xff00, 0x8000, 0]), Corner(1, 6, [0x1234, 0x5678, 0x9abc, 0])];
    for (name, mesh, mode) in [("waagerecht", &[0u32, 1][..], 0), ("senkrecht", &[0, 1], 1), ("rückwärts", &[1, 0], 0), ("Dreieck", &[0, 1, 2], 2), ("falsch", &[0, 7], 0), ("falsche Art", &[0, 1, 2], 3)] {
        (0..72).for_each(|i| bits.add(i).write(0));
        SetLastError(77);
        let done = GdiGradientFill(dc, corners.as_ptr(), 3, mesh.as_ptr(), 1, mode);
        let error = GetLastError();
        GdiFlush();
        out += &format!("{name} {done} Fehler {error}\n");
        for y in 0..6 {
            let row: Vec<String> = (0..12).map(|x| format!("{:06x}", bits.add(y * 12 + x).read() & 0xff_ffff)).collect();
            out += &format!("    {}\n", row.join(" "));
        }
    }
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    out
}
