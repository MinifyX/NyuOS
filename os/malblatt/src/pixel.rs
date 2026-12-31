// SPDX-License-Identifier: GPL-2.0-or-later
//! Durchsichtige Farben: 0xAARRGGBB, die drei Farben schon mit der Deckkraft malgenommen. So lassen sie sich ohne Teilen übereinanderlegen.
use grafik::Color;

pub type Ink = u32;

/// Wie eine Ebene auf das wirkt, was unter ihr liegt
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Normal,
    Darken,
    Lighten,
    Contrast,
    Tint,
}
pub const MODES: [(Mode, &str, &str); 5] = [(Mode::Normal, "Normal", "svg:src-over"), (Mode::Darken, "Abdunkeln", "svg:multiply"), (Mode::Lighten, "Aufhellen", "svg:screen"), (Mode::Contrast, "Kontrast", "svg:overlay"),
    (Mode::Tint, "Nur Farbe", "svg:color")];

pub fn part(one: u32, other: u32) -> u32 {
    let value = one * other + 128;
    value + (value >> 8) >> 8
}
/// Alles vier mit `amount` von 255 malgenommen
pub fn faded(ink: Ink, amount: u32) -> Ink {
    if amount >= 255 {
        return ink;
    }
    let two = |value: u32| {
        let value = value * amount + 0x80_0080;
        value + (value >> 8 & 0xff_00ff) >> 8 & 0xff_00ff
    };
    two(ink & 0xff_00ff) | two(ink >> 8 & 0xff_00ff) << 8
}
pub fn over(under: Ink, new: Ink) -> Ink {
    match new >> 24 {
        0 => under,
        255 => new,
        strong => new + faded(under, 255 - strong),
    }
}
/// Eine Farbe mit dieser Deckkraft
pub fn ink(color: Color, strong: u32) -> Ink {
    faded(0xff00_0000 | color & 0xff_ffff, strong)
}
pub fn channels(ink: Ink) -> [u32; 4] {
    [ink >> 24, ink >> 16 & 255, ink >> 8 & 255, ink & 255]
}
pub fn join([strong, red, green, blue]: [u32; 4]) -> Ink {
    strong << 24 | red << 16 | green << 8 | blue
}
/// Zurück zu Farben, die nicht malgenommen sind
pub fn plain(ink: Ink) -> u32 {
    let [strong, red, green, blue] = channels(ink);
    match strong {
        0 => 0,
        255 => ink,
        _ => join([strong, red, green, blue].map(|part| ((part * 255 + strong / 2) / strong).min(255))) & 0xff_ffff | strong << 24,
    }
}
fn bright([red, green, blue]: [i32; 3]) -> i32 {
    (red * 77 + green * 151 + blue * 28) >> 8
}
/// Die Farbe von `new`, so hell wie `under`
fn tinted(under: [i32; 3], new: [i32; 3]) -> [i32; 3] {
    let want = bright(under);
    let by = want - bright(new);
    let all = new.map(|part| part + by);
    let (low, high) = (all[0].min(all[1]).min(all[2]), all[0].max(all[1]).max(all[2]));
    all.map(|part| {
        let part = if low < 0 { want + (part - want) * want / (want - low).max(1) } else { part };
        if high > 255 { want + (part - want) * (255 - want) / (high - want).max(1) } else { part }.clamp(0, 255)
    })
}
pub fn blend(mode: Mode, under: Ink, new: Ink) -> Ink {
    let strong = new >> 24;
    if mode == Mode::Normal || strong == 0 || under >> 24 == 0 {
        return over(under, new);
    }
    let (below, above) = (channels(under), channels(new));
    let all = below[0] + strong - part(below[0], strong);
    let apart = |at: usize| part(above[at], 255 - below[0]) + part(below[at], 255 - strong);
    let mut out = [all; 4];
    if mode == Mode::Tint {
        let straight = |ink: Ink| { let [_, red, green, blue] = channels(plain(ink)); [red as i32, green as i32, blue as i32] };
        let both = part(below[0], strong);
        let mixed = tinted(straight(under), straight(new));
        (0..3).for_each(|at| out[at + 1] = (apart(at + 1) + part(both, mixed[at] as u32)).min(all));
        return join(out);
    }
    for at in 1..4 {
        let (b, s) = (below[at], above[at]);
        let mixed = match mode {
            Mode::Darken => part(b, s),
            Mode::Lighten => (part(s, below[0]) + part(b, strong)).saturating_sub(part(b, s)),
            _ if 2 * b <= below[0] => 2 * part(b, s),
            _ => part(below[0], strong).saturating_sub(2 * part(below[0] - b.min(below[0]), strong - s.min(strong))),
        };
        out[at] = (apart(at) + mixed).min(all);
    }
    join(out)
}
/// Nur dort, wo schon etwas ist
pub fn atop(under: Ink, new: Ink) -> Ink {
    let strong = under >> 24;
    let all = faded(new, strong);
    let kept = faded(under, 255 - (new >> 24));
    let [_, a, b, c] = channels(all);
    let [_, d, e, f] = channels(kept);
    join([strong, (a + d).min(strong), (b + e).min(strong), (c + f).min(strong)])
}
