// SPDX-License-Identifier: GPL-2.0-or-later
//! `mfplat`: das wenige an Video, was ohne Decoder geht

const INVALID_TYPE: u32 = 0xc00d_36b4;

/// Bytes je Bildzeile. `format` ist ein D3DFORMAT oder vier Buchstaben wie `NV12`. Negativ heißt, dass die unterste Zeile zuerst kommt.
#[bridge::export]
pub unsafe extern "system" fn MFGetStrideForBitmapInfoHeader(format: u32, width: u32, stride: *mut i32) -> u32 {
    let width = width as i32;
    let full = |bits: i32| (width.wrapping_mul(bits) + 31) / 32 * 4;
    let found = match format {
        20 => Some(-full(24)),
        21 | 22 | 31..=35 | 114 => Some(-full(32)),
        23..=26 | 51 => Some(-full(16)),
        28 | 41 | 50 => Some(-full(8)),
        36 | 113 => Some(-full(64)),
        116 => Some(-full(128)),
        80 | 81 => Some(full(16)),
        _ => match &format.to_le_bytes() {
            b"NV12" | b"NV21" | b"NV11" | b"YV12" | b"I420" | b"IYUV" | b"YVU9" | b"IMC2" | b"IMC4" => Some(width),
            b"P010" | b"P016" | b"P210" | b"v210" => Some(width * 2),
            b"YUY2" | b"UYVY" | b"YVYU" | b"IMC1" | b"IMC3" => Some(full(16)),
            b"AYUV" | b"Y410" | b"Y210" => Some(full(32)),
            b"Y416" => Some(full(64)),
            b"Y41P" => Some(width * 3 / 2),
            _ => None,
        },
    };
    stride.write(found.unwrap_or(0));
    if found.is_some() { 0 } else { INVALID_TYPE }
}
