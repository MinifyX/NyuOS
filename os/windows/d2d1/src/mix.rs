// SPDX-License-Identifier: GPL-2.0-or-later
//! Farben auf Bildpunkte legen. Alle Farben sind schon mit ihrer Deckkraft verrechnet, die Reihenfolge ist Blau, Grün, Rot, Deckkraft.
//! Gerechnet wird mit Kommazahlen und SSE2, das hat jeder Prozessor, auf dem NyuOS läuft.
#[cfg(target_arch = "x86")]
use core::arch::x86::*;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::*;

pub type Color = [f32; 4];

#[inline(always)]
unsafe fn load(pixel: u32) -> __m128 {
    let (zero, bytes) = (_mm_setzero_si128(), _mm_cvtsi32_si128(pixel as i32));
    _mm_cvtepi32_ps(_mm_unpacklo_epi16(_mm_unpacklo_epi8(bytes, zero), zero))
}
/// Rundet halbe zur geraden Zahl.
#[inline(always)]
unsafe fn store(color: __m128) -> u32 {
    let whole = _mm_cvtps_epi32(color);
    let words = _mm_packs_epi32(whole, whole);
    _mm_cvtsi128_si32(_mm_packus_epi16(words, words)) as u32
}
#[inline(always)]
unsafe fn over(under: u32, color: __m128, full: __m128) -> u32 {
    let color = _mm_mul_ps(color, full);
    let left = _mm_sub_ps(_mm_set1_ps(1.0), _mm_shuffle_ps::<0xff>(color, color));
    store(_mm_add_ps(_mm_mul_ps(color, _mm_set1_ps(255.0)), _mm_mul_ps(load(under), left)))
}
pub fn pack(color: Color) -> u32 {
    unsafe { store(_mm_mul_ps(_mm_loadu_ps(color.as_ptr()), _mm_set1_ps(255.0))) }
}
pub fn unpack(pixel: u32) -> Color {
    let mut out = [0.0; 4];
    unsafe { _mm_storeu_ps(out.as_mut_ptr(), _mm_mul_ps(load(pixel), _mm_set1_ps(1.0 / 255.0))) };
    out
}
/// Eine Farbe über viele Punkte
pub fn solid(to: &mut [u32], color: &Color, full: f32) {
    if full == 1.0 && color[3] == 1.0 {
        return to.fill(pack(*color));
    }
    unsafe {
        let color = _mm_mul_ps(_mm_loadu_ps(color.as_ptr()), _mm_set1_ps(full));
        let left = _mm_sub_ps(_mm_set1_ps(1.0), _mm_shuffle_ps::<0xff>(color, color));
        let color = _mm_mul_ps(color, _mm_set1_ps(255.0));
        // Gleiches unter gleicher Farbe gibt Gleiches, und meist liegt viel Gleiches nebeneinander.
        let (mut before, mut after) = (0, store(color));
        for pixel in to {
            if *pixel != before {
                before = *pixel;
                after = store(_mm_add_ps(color, _mm_mul_ps(load(before), left)));
            }
            *pixel = after;
        }
    }
}
pub fn colors(to: &mut [u32], from: &[Color], full: f32) {
    unsafe {
        let full = _mm_set1_ps(full);
        to.iter_mut().zip(from).for_each(|(pixel, color)| *pixel = over(*pixel, _mm_loadu_ps(color.as_ptr()), full));
    }
}
pub fn colors_with(to: &mut [u32], from: &[Color], full: &[f32]) {
    unsafe { to.iter_mut().zip(from).zip(full).for_each(|((pixel, color), &full)| *pixel = over(*pixel, _mm_loadu_ps(color.as_ptr()), _mm_set1_ps(full))) };
}
/// Jede Farbe hat ihre eigene Deckung, für Schrift mit Farbstreifen.
pub fn striped(to: &mut u32, color: &Color, full: [f32; 3]) {
    unsafe {
        let full = _mm_setr_ps(full[0], full[1], full[2], full[0].max(full[1]).max(full[2]));
        let color = _mm_loadu_ps(color.as_ptr());
        let left = _mm_sub_ps(_mm_set1_ps(1.0), _mm_mul_ps(_mm_shuffle_ps::<0xff>(color, color), full));
        *to = store(_mm_add_ps(_mm_mul_ps(_mm_mul_ps(color, full), _mm_set1_ps(255.0)), _mm_mul_ps(load(*to), left)));
    }
}
/// So viel vom Neuen, der Rest bleibt alt.
pub fn between(old: u32, new: u32, share: f32) -> u32 {
    unsafe {
        let old = load(old);
        store(_mm_add_ps(old, _mm_mul_ps(_mm_sub_ps(load(new), old), _mm_set1_ps(share))))
    }
}
