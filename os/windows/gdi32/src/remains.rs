// SPDX-License-Identifier: GPL-2.0-or-later
//! Was es nur noch dem Namen nach gibt oder bei uns nicht geben kann: Farbtafel und Gammakurve des Bildschirms, Farbprofile,
//! Druck, weitere Schriften, Punktformate für OpenGL. Die Fehlerwerte sind die von Windows.
use crate::*;
use core::sync::atomic::AtomicU32;

/// Nur ob es den DC gibt, sonst Fehler 6
fn is_dc(dc: u64) -> bool {
    gdi().dc(dc).is_some() || curves::missing() != 0
}
#[bridge::export]
pub extern "system" fn CancelDC(dc: u64) -> i32 {
    is_dc(dc).into()
}
#[bridge::export]
pub unsafe extern "system" fn GetAspectRatioFilterEx(dc: u64, size: *mut [i32; 2]) -> i32 {
    if size.is_null() || !is_dc(dc) {
        return 0;
    }
    size.write([0; 2]);
    1
}
/// Eine Farbtafel für den ganzen Bildschirm hätte er nur mit 256 Farben. Vorn und hinten stehen trotzdem die des Systems.
#[bridge::export]
pub unsafe extern "system" fn GetSystemPaletteEntries(dc: u64, start: u32, count: u32, colors: *mut u32) -> u32 {
    is_dc(dc);
    let system = palette::system();
    if !colors.is_null() {
        for (i, at) in (start..256.max(start)).take(count as usize).enumerate() {
            let color = match at { 0..=9 => system[at as usize], 246.. => system[at as usize - 236], _ => 0 };
            colors.add(i).write_unaligned(color);
        }
    }
    0
}
/// COLORADJUSTMENT, das wir uns nur merken: 24 Bytes, Schalter, Licht, dreimal Gamma, Schwarz, Weiß, Kontrast, Helligkeit, Farbe, Rot-Grün
#[bridge::export]
pub unsafe extern "system" fn SetColorAdjustment(dc: u64, from: *const [u16; 12]) -> i32 {
    let new = from.read();
    let within = new[0] == 24 && new[1] <= 3 && new[2] <= 8 && new[3..6].iter().all(|gamma| (2500..=65000).contains(gamma))
        && new[6] <= 4000 && (6000..=10_000).contains(&new[7]) && new[8..].iter().all(|&part| (part as i16).unsigned_abs() <= 100);
    if !within || !is_dc(dc) {
        return 0;
    }
    gdi().dc(dc).map_or(0, |dc| {
        dc.state.adjust = new;
        1
    })
}
#[bridge::export]
pub unsafe extern "system" fn GetColorAdjustment(dc: u64, target: *mut [u16; 12]) -> i32 {
    if !is_dc(dc) {
        return 0;
    }
    gdi().dc(dc).map_or(0, |dc| {
        target.write(dc.state.adjust);
        1
    })
}

static BATCH: AtomicU32 = AtomicU32::new(20);
/// So viele Aufrufe sammelt Windows. Wir zeichnen immer sofort.
#[bridge::export]
pub extern "system" fn GdiGetBatchLimit() -> u32 {
    BATCH.load(Relaxed)
}
#[bridge::export]
pub extern "system" fn GdiSetBatchLimit(limit: u32) -> u32 {
    if limit > 20 { 0 } else { BATCH.swap(if limit == 0 { 20 } else { limit }, Relaxed) }
}

/// Ändert nur Einträge, die dafür vorgesehen sind (PC_RESERVED).
#[bridge::export]
pub unsafe extern "system" fn AnimatePalette(palette: u64, start: u32, count: u32, colors: *const u32) -> i32 {
    const RESERVED: u32 = 1 << 24;
    let mut gdi = gdi();
    let Some(Object::Palette(entries)) = gdi.get_mut(palette) else { return 0 };
    let mut done = 0;
    for (entry, &color) in entries.iter_mut().skip(start as usize).zip(curves::list(colors, count as usize)) {
        if *entry & RESERVED != 0 {
            (*entry, done) = (color, 1);
        }
    }
    done
}
/// 256 Farben, vorn und hinten die des Systems
#[bridge::export]
pub extern "system" fn CreateHalftonePalette(_dc: u64) -> u64 {
    gdi().add(Object::Palette(dib::table(8).into_iter().map(swap).collect()))
}

/// Farben gelten hier überall als sRGB, umzurechnen gibt es nichts. 1 aus, 2 an, 3 fragen
#[bridge::export]
pub extern "system" fn SetICMMode(dc: u64, mode: i32) -> i32 {
    if !is_dc(dc) {
        return 0;
    }
    gdi().dc(dc).map_or(0, |dc| match mode {
        1 | 2 => {
            // Nur beim Einschalten setzt Windows den Fehler zurück.
            if mode == 2 {
                client::set_last_error(0);
            }
            dc.state.matching = mode;
            1
        }
        3 => dc.state.matching,
        _ => curves::wrong(),
    })
}
fn is_dc_here(dc: u64) -> i32 {
    if gdi().dc(dc).is_some() { 1 } else { curves::wrong() }
}
#[bridge::export]
pub unsafe extern "system" fn CheckColorsInGamut(dc: u64, _colors: *const u32, result: *mut u8, count: u32) -> i32 {
    if is_dc_here(dc) == 0 || result.is_null() {
        return 0;
    }
    core::ptr::write_bytes(result, 0, count as usize);
    1
}
#[bridge::export]
pub extern "system" fn ColorCorrectPalette(dc: u64, _palette: u64, _first: u32, _count: u32) -> i32 {
    is_dc_here(dc)
}
#[bridge::export]
pub extern "system" fn ColorMatchToTarget(dc: u64, _target: u64, _action: u32) -> i32 {
    is_dc_here(dc)
}

/// Aufruf für den Treiber eines Geräts. Eine WMF nimmt darüber Bemerkungen auf.
#[bridge::export]
pub unsafe extern "system" fn Escape(dc: u64, kind: i32, size: i32, data: *const u8, _target: u64) -> i32 {
    const WHICH: i32 = 8;
    if kind == WHICH && data.is_null() {
        return curves::wrong() - 1;
    }
    ExtEscape(dc, kind, size, data, 0, 0)
}
#[bridge::export]
pub unsafe extern "system" fn ExtEscape(dc: u64, kind: i32, size: i32, data: *const u8, _room: i32, _target: u64) -> i32 {
    const COMMENT: i32 = 15;
    (is_dc(dc) && kind == COMMENT && meta::comment(dc, kind, size, data)).into()
}

/// Dasselbe, wenn es den DC gibt. Sonst kommt Fehler 6.
macro_rules! refuse_with {
    ($($name:ident($($more:ident)*) = $value:literal $(=> $error:literal)?;)*) => { $(
        #[bridge::export]
        pub extern "system" fn $name(dc: u64 $(, $more: u64)*) -> i32 {
            let _ = ($($more,)*);
            if is_dc(dc) {
                $(client::set_last_error($error);)?
            }
            $value
        }
    )* };
}
refuse_with! {
    // Treiber mit eigenen Wünschen
    DrawEscape(_kind _size _data) = 0;
    // Es gibt keine Dateien mit Farbprofilen.
    SetICMProfileW(_name) = 0 => 2016;
    SetICMProfileA(_name) = 0 => 2016;
}
/// Auch keine Gammakurve
#[bridge::export]
pub extern "system" fn GetDeviceGammaRamp(dc: u64, _ramp: u64) -> i32 {
    if gdi().dc(dc).is_some() {
        client::set_last_error(126);
    }
    0
}
#[bridge::export]
pub extern "system" fn SetDeviceGammaRamp(dc: u64, ramp: u64) -> i32 {
    GetDeviceGammaRamp(dc, ramp)
}
/// Die Farbtafel des Bildschirms und ein Punktformat fehlen, das ist kein Fehler.
#[bridge::export]
pub extern "system" fn GetSystemPaletteUse(_dc: u64) -> u32 {
    0
}
#[bridge::export]
pub extern "system" fn SetSystemPaletteUse(_dc: u64, _use: u32) -> u32 {
    0
}
#[bridge::export]
pub extern "system" fn GetPixelFormat(_dc: u64) -> i32 {
    0
}
macro_rules! refuse {
    ($($error:literal => $value:expr => $($name:ident($words:literal))*;)*) => { $($(
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> i32 {
            client::set_last_error($error);
            $value
        }
    )*)* };
}
refuse! {
    // Talking to the driver of the graphics card without Direct3D. The number is STATUS_NOT_SUPPORTED.
    50 => -0x3fff_ff45 => D3DKMTOpenAdapterFromLuid(1) D3DKMTOpenAdapterFromGdiDisplayName(1) D3DKMTOpenAdapterFromHdc(1) D3DKMTCloseAdapter(1) D3DKMTEnumAdapters(1)
        D3DKMTEnumAdapters2(1) D3DKMTQueryAdapterInfo(1) D3DKMTQueryStatistics(1) D3DKMTGetMultiPlaneOverlayCaps(1) D3DKMTSetProcessSchedulingPriorityClass(2);
    // OpenGL
    50 => 0 => ChoosePixelFormat(2) SetPixelFormat(3) SwapBuffers(1) DescribePixelFormat(4);
    // Es gibt keine Dateien mit Farbprofilen,
    2 => 0 => GetICMProfileW(3) GetICMProfileA(3);
    // keine eigenen Farbräume,
    2017 => 0 => CreateColorSpaceW(1) CreateColorSpaceA(1);
    87 => 0 => DeleteColorSpace(1) GetColorSpace(1) SetColorSpace(2) GetLogColorSpaceW(3) GetLogColorSpaceA(3);
    50 => -1 => EnumICMProfilesW(3) EnumICMProfilesA(3);
    50 => 0 => UpdateICMRegKeyW(4) UpdateICMRegKeyA(4);
    50 => 0 => EnumObjects(4);
    // und nur unsere eigenen Schriften.
    2 => 0 => AddFontResourceW(1) AddFontResourceA(1) AddFontResourceExW(3) AddFontResourceExA(3)
        RemoveFontResourceW(1) RemoveFontResourceA(1) RemoveFontResourceExW(3) RemoveFontResourceExA(3);
    87 => 0 => CreateScalableFontResourceW(4) CreateScalableFontResourceA(4);
    50 => 0 => AddFontMemResourceEx(4) RemoveFontMemResourceEx(1);
}
