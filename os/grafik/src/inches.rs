// SPDX-License-Identifier: GPL-2.0-or-later
//! Überall gleich groß: Aus der Diagonale jedes Bildschirms und seinen Punkten folgt, wie groß er alles zeigen muss, damit es gemessen
//! überall gleich ist. Die Diagonale meldet er meist selbst (EDID). Alle Längen in Zehntelzoll.
use crate::Scale;
use alloc::{format, string::String, vec::Vec};

/// Was als Diagonale gelten kann
pub const LEAST: i32 = 50;
pub const MOST: i32 = 1500;
/// Unterscheiden sich die Bildschirme stärker, steht einer davon wohl weit weg. Dann gilt „überall gleich groß“ nicht von sich aus.
const NEAR: i32 = 160;
/// Breite und Höhe einer Bankkarte in Zehntelmillimetern (ISO 7810, ID-1)
pub const CARD: (i32, i32) = (856, 540);

/// Ist das die Beschreibung eines Bildschirms, und stimmt ihre Prüfsumme?
fn is_whole(edid: &[u8]) -> bool {
    edid.len() >= 128 && edid[..8] == [0, 255, 255, 255, 255, 255, 255, 0] && edid[..128].iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte)) == 0
}
/// Diagonale, die der Bildschirm meldet. Projektoren und manche Fernseher melden keine oder nur ihr Seitenverhältnis.
pub fn told(edid: &[u8]) -> Option<i32> {
    if !is_whole(edid) {
        return None;
    }
    let mut size = (i32::from(edid[21]) * 10, i32::from(edid[22]) * 10);
    // Die erste genaue Auflösung nennt auch die Millimeter.
    if let Some(block) = edid[54..126].chunks(18).find(|block| block[..2] != [0, 0]) {
        let exact = (i32::from(block[12]) | i32::from(block[14] >> 4) << 8, i32::from(block[13]) | i32::from(block[14] & 15) << 8);
        if exact.0 > 0 && exact.1 > 0 {
            size = exact;
        }
    }
    if size.0 == 0 || size.1 == 0 || matches!(size, (160, 90 | 100) | (1600, 900 | 1000)) {
        return None;
    }
    // Die Millimeter sind abgerundet, deshalb zählt schon etwas weniger als die Hälfte als ganzes Zehntel.
    let hundredths = ((size.0 * size.0 + size.1 * size.1) as u64 * 100_000_000).isqrt() / 254;
    Some(((hundredths + 55) / 100) as i32).filter(|tenths| (LEAST..=MOST).contains(tenths))
}
/// Woran derselbe Bildschirm wiederzuerkennen ist, auch an einem anderen Anschluss: Hersteller, Modell und Seriennummer
pub fn name(edid: &[u8]) -> Option<String> {
    is_whole(edid).then(|| {
        let maker = u16::from_be_bytes([edid[8], edid[9]]);
        let letters: String = [10, 5, 0].iter().map(|shift| char::from(b'@' + (maker >> shift) as u8 % 32)).collect();
        let serial = u32::from_le_bytes([edid[12], edid[13], edid[14], edid[15]]);
        format!("{letters}-{:04X}-{serial:08X}", u16::from_le_bytes([edid[10], edid[11]]))
    })
}

/// Ein Bildschirm: seine Punkte und die Diagonale, wenn sie bekannt ist
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shown {
    pub size: (i32, i32),
    pub inches: Option<i32>,
}
impl Shown {
    fn diagonal(&self) -> u128 {
        let square = |side: i32| (i64::from(side) * i64::from(side)) as u128;
        square(self.size.0) + square(self.size.1)
    }
    /// So viele Prozent braucht er, damit alles so groß ist wie auf `first` bei `percent`.
    fn like(&self, first: &Shown, percent: i32) -> Option<i32> {
        let square = |value: i32| (i64::from(value) * i64::from(value)) as u128;
        let below = first.diagonal() * square(self.inches?);
        (below > 0).then(|| ((4 * square(percent) * self.diagonal() * square(first.inches?) / below).isqrt() as i32 + 1).checked_div(2)).flatten()
    }
    /// So breit ist eine Bankkarte auf diesem Bildschirm, in den Punkten der Programme.
    pub fn card(&self, scale: Scale) -> Option<i32> {
        let real = self.diagonal().isqrt() as i64 * i64::from(CARD.0) * 10 / (254 * i64::from(self.inches.filter(|&inches| inches > 0)?));
        Some(scale.from(real as i32))
    }
    /// Und umgekehrt die Diagonale, wenn sie so breit erscheint.
    pub fn measured(&self, scale: Scale, card: i32) -> i32 {
        let real = i64::from(scale.to(card)).max(1);
        ((self.diagonal().isqrt() as i64 * i64::from(CARD.0) * 10 / 127 / real + 1) / 2).clamp(LEAST.into(), MOST.into()) as i32
    }
}
/// Prozent für jeden, wenn der erste `percent` hat. `None`: Von ihm oder vom ersten fehlt die Diagonale.
pub fn percents(percent: i32, all: &[Shown]) -> Vec<Option<i32>> {
    all.iter().enumerate().map(|(at, one)| if at == 0 { Some(percent) } else { one.like(&all[0], percent) }).collect()
}
/// Kleinste Größe des ersten, bei der keiner unter 100 % muss. Darunter verschwänden feine Linien.
pub fn least(all: &[Shown]) -> i32 {
    (100..300).find(|&percent| percents(percent, all).into_iter().flatten().all(|other| other >= 100)).unwrap_or(300)
}
/// Soll es ohne Zutun gelten? Dafür müssen alle Diagonalen bekannt sein und die Bildschirme zueinander passen.
pub fn is_near(all: &[Shown]) -> bool {
    all.iter().all(|one| one.like(&all[0], 100).is_some_and(|percent| (100 * 100 / NEAR..=NEAR).contains(&percent)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edid(maker: &[u8; 3], (wide, high): (u16, u16), coarse: (u8, u8)) -> [u8; 128] {
        let mut edid = [0u8; 128];
        edid[1..7].fill(255);
        let code = maker.iter().fold(0u16, |code, letter| code << 5 | u16::from(letter - b'@'));
        edid[8..10].copy_from_slice(&code.to_be_bytes());
        edid[10..16].copy_from_slice(&[0x34, 0x12, 1, 2, 3, 4]);
        (edid[21], edid[22]) = coarse;
        edid[54] = 1;
        (edid[66], edid[67], edid[68]) = (wide as u8, high as u8, (wide >> 8 << 4 | high >> 8) as u8);
        edid[127] = edid.iter().fold(0u8, |sum, &byte| sum.wrapping_sub(byte));
        edid
    }
    const DESK: Shown = Shown { size: (2560, 1440), inches: Some(270) };
    const LAPTOP: Shown = Shown { size: (1920, 1080), inches: Some(156) };
    const TV: Shown = Shown { size: (1920, 1080), inches: Some(550) };

    #[test]
    fn screens_tell_their_size() {
        for (size, inches) in [((597, 336), 270), ((344, 194), 156), ((527, 296), 238), ((531, 299), 240), ((697, 392), 315), ((797, 334), 340), ((1210, 681), 547)] {
            assert_eq!(told(&edid(b"DEL", size, (0, 0))), Some(inches), "{size:?}");
        }
        assert_eq!(told(&edid(b"DEL", (0, 0), (60, 34))), Some(272));
        for size in [(0, 0), (160, 90), (1600, 900), (12, 8)] {
            assert_eq!(told(&edid(b"DEL", size, (0, 0))), None);
        }
        let mut broken = edid(b"DEL", (597, 336), (60, 34));
        assert_eq!(name(&broken).as_deref(), Some("DEL-1234-04030201"));
        broken[20] ^= 1;
        assert!(told(&broken).is_none() && name(&broken).is_none() && told(&[0; 128]).is_none() && told(&[]).is_none());
    }
    #[test]
    fn everything_is_equally_big() {
        assert_eq!(percents(100, &[DESK, LAPTOP]), [Some(100), Some(130)]);
        assert_eq!(percents(150, &[DESK, LAPTOP]), [Some(150), Some(195)]);
        assert_eq!((least(&[DESK, LAPTOP]), least(&[LAPTOP, DESK])), (100, 130));
        assert_eq!(percents(130, &[LAPTOP, DESK]), [Some(130), Some(100)]);
        let unknown = Shown { inches: None, ..DESK };
        assert_eq!(percents(125, &[DESK, unknown, LAPTOP]), [Some(125), None, Some(162)]);
        assert_eq!(percents(125, &[unknown, LAPTOP]), [Some(125), None]);
        assert_eq!((least(&[unknown, LAPTOP]), least(&[LAPTOP]), least(&[LAPTOP, TV])), (100, 100, 300));
        assert!(is_near(&[DESK, LAPTOP]) && is_near(&[LAPTOP, DESK]) && !is_near(&[DESK, TV]) && !is_near(&[DESK, unknown]) && !is_near(&[unknown, DESK]));
        // Gemessen: Hundert Punkte der Programme sind auf beiden gleich lang, auf ein halbes Prozent genau.
        for (first, other) in [(DESK, LAPTOP), (LAPTOP, DESK), (DESK, Shown { size: (3840, 2160), inches: Some(315) })] {
            let percent = least(&[first, other]).max(125);
            let length = |one: &Shown, percent: i32| f64::from(percent) * f64::from(one.inches.unwrap()) / (one.diagonal() as f64).sqrt();
            let both = (length(&first, percent), length(&other, other.like(&first, percent).unwrap()));
            assert!((both.0 / both.1 - 1.0).abs() < 0.005, "{both:?}");
        }
    }
    #[test]
    fn a_card_measures_the_screen() {
        for (one, percent) in [(DESK, 100), (LAPTOP, 130), (TV, 100), (Shown { size: (3840, 2160), inches: Some(133) }, 250)] {
            let scale = Scale::new(percent);
            let card = one.card(scale).unwrap();
            let back = one.measured(scale, card);
            assert!((back - one.inches.unwrap()).abs() * 100 <= one.inches.unwrap(), "{one:?}: {card}, {back}");
        }
        assert_eq!(DESK.card(Scale::ONE), Some(366));
        assert_eq!((DESK.measured(Scale::ONE, 0), DESK.measured(Scale::ONE, 9999)), (MOST, LEAST));
    }
}
