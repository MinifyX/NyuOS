// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Kommazahlen auf ganze runden. Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben. Der Übersetzer macht aus
//! `ceil(x as f64) as f32` von sich aus `ceilf`, auch in `ceilf` selbst: Damit rief es sich bis Dezember 2026 ohne Ende selbst auf.
use alloc::{format, string::String};

type Single = unsafe extern "C" fn(f32) -> f32;
#[bridge::import]
#[link(name = "ucrtbase", kind = "raw-dylib")]
extern "C" {
    fn truncf(x: f32) -> f32;
    fn roundf(x: f32) -> f32;
    fn rintf(x: f32) -> f32;
    fn nearbyintf(x: f32) -> f32;
    fn lroundf(x: f32) -> i32;
    fn lrintf(x: f32) -> i32;
    fn lround(x: f64) -> i32;
    fn lrint(x: f64) -> i32;
    fn llround(x: f64) -> nt::FullSigned;
    fn llrint(x: f64) -> nt::FullSigned;
    fn _errno() -> *mut i32;
}
// Mit 32 Bit gibt es diese beiden bei Windows nur für große Kommazahlen. Der Übersetzer kennt sie und riefe sie sonst an der Bibliothek vorbei.
#[cfg(target_pointer_width = "64")]
#[link(name = "ucrtbase", kind = "raw-dylib")]
extern "C" {
    fn ceilf(x: f32) -> f32;
    fn floorf(x: f32) -> f32;
}
#[cfg(target_pointer_width = "32")]
#[link(name = "ucrtbase", kind = "raw-dylib")]
extern "C" {
    fn ceil(x: f64) -> f64;
    fn floor(x: f64) -> f64;
}
#[cfg(target_pointer_width = "32")]
unsafe extern "C" fn ceilf(x: f32) -> f32 {
    core::hint::black_box(ceil as unsafe extern "C" fn(f64) -> f64)(x.into()) as f32
}
#[cfg(target_pointer_width = "32")]
unsafe extern "C" fn floorf(x: f32) -> f32 {
    core::hint::black_box(floor as unsafe extern "C" fn(f64) -> f64)(x.into()) as f32
}

pub unsafe fn run() -> String {
    const VALUES: [f32; 26] = [0.0, -0.0, 0.3, -0.3, 0.499_999_97, -0.499_999_97, 0.5, -0.5, 0.75, -0.75, 1.0, -1.0, 1.5, -1.5, 2.5, -2.5,
        8_388_607.5, -8_388_607.5, 8_388_608.0, -8_388_609.0, 4_194_303.8, 1e-40, -1e-40, f32::INFINITY, f32::NEG_INFINITY, f32::MAX];
    let all: [(&str, Single); 6] =
        [("ceilf", ceilf), ("floorf", floorf), ("truncf", truncf), ("roundf", roundf), ("rintf", rintf), ("nearbyintf", nearbyintf)];
    let mut text = String::new();
    for (name, round) in all {
        for value in VALUES {
            text += &format!("{name} {value:?} {:08x}\n", round(value).to_bits());
        }
        text += &format!("{name} NaN {}\n", round(f32::NAN).is_nan());
        // Quer durch alle Größen, zusammengefasst
        let mut sum = 0u32;
        for i in 0..200_000u32 {
            let value = f32::from_bits(i.wrapping_mul(2_654_435_761));
            if !value.is_nan() {
                sum = sum.rotate_left(5) ^ round(value).to_bits();
            }
        }
        text += &format!("{name} viele {sum:08x}\n");
    }
    for value in [0.5, -0.5, 1.5, 2.5, -2.5, 1e9, 3e9, -3e9, f32::NAN] {
        text += &format!("lroundf {value:?} {} lrintf {}\n", lroundf(value), lrintf(value));
    }
    *_errno() = 0;
    for value in [2_147_483_647.0, 2_147_483_647.5, 2_147_483_648.0, -2_147_483_648.0, -2_147_483_648.5, -2_147_483_649.0, 9e18, -9e18, 1e19, -1e19,
        f64::INFINITY, f64::NAN] {
        let error = |number: nt::FullSigned| {
            let error = core::mem::take(&mut *_errno());
            format!("{number} {error}")
        };
        text += &format!("{value:?} lround {} lrint {}", error(lround(value).into()), error(lrint(value).into()));
        text += &format!(" llround {} llrint {}\n", error(llround(value)), error(llrint(value)));
    }
    text
}
