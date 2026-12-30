// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::f32::consts::TAU;

/// Immer dieselbe Folge
struct Dice(u32);
impl Dice {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / 8_388_608.0 - 1.0
    }
}
fn hiss(seconds: f32, loud: f32) -> Vec<Pair> {
    let mut dice = Dice(7);
    (0..(seconds * RATE as f32) as usize).map(|_| [dice.next() * loud, dice.next() * loud]).collect()
}
/// Ein Schlag, der ausklingt
fn strike(pairs: &mut [Pair], at: f32, loud: f32) {
    let from = (at * RATE as f32) as usize;
    for (at, pair) in pairs[from..].iter_mut().take(RATE / 3).enumerate() {
        let time = at as f32 / RATE as f32;
        let value = loud * (TAU * 1000.0 * time).sin() * (-time * 14.0).exp();
        *pair = pair.map(|own| own + value);
    }
}
fn loud(pairs: &[Pair]) -> f32 {
    (pairs.iter().flatten().map(|value| value * value).sum::<f32>() / (2 * pairs.len()) as f32).sqrt()
}
fn near(place: usize, seconds: f32) -> bool {
    (place as f32 / RATE as f32 - seconds).abs() < 0.03
}

#[test]
fn finds_every_sound_and_the_clearest() {
    let mut pairs = hiss(5.0, 0.01);
    for (at, loud) in [(0.5, 0.15), (2.0, 0.8), (2.25, 0.5), (4.0, 0.2)] {
        strike(&mut pairs, at, loud);
    }
    let take = Take::new(pairs).unwrap();
    assert_eq!(take.found.len(), 3, "{:?}", take.found);
    assert_eq!(take.best, 1);
    // Druck und Loslassen gehören zusammen.
    assert!(near(take.found[1].start, 2.0) && take.found[1].end > (2.4 * RATE as f32) as usize, "{:?}", take.found[1]);
    assert!(take.found[1].end < 3 * RATE);
}
#[test]
fn silence_and_steady_sound_still_give_something() {
    let quiet = Take::new(vec![[0.0; 2]; RATE]).unwrap();
    assert_eq!(quiet.found, [0..RATE]);
    assert!(quiet.cut(0..RATE, &Set::FIRST).iter().flatten().all(|value| *value == 0.0));
    let steady = Take::new((0..RATE).map(|at| [(TAU * 440.0 * at as f32 / RATE as f32).sin() * 0.3; 2]).collect()).unwrap();
    assert_eq!(steady.found, [0..RATE]);
    assert!(Take::new(Vec::new()).is_none());
    // Kürzer als ein Stück
    let tiny = Take::new(vec![[0.5, -0.5]; 3]).unwrap();
    assert_eq!(tiny.cut(0..3, &Set::FIRST).len(), 3);
}
#[test]
fn noise_goes_and_the_sound_stays() {
    let mut pairs = hiss(4.0, 0.03);
    strike(&mut pairs, 2.0, 0.6);
    let (take, plain) = (Take::new(pairs).unwrap(), Set { clean: 0.0, loud: 0.0, ends: 0.0 });
    let part = RATE..3 * RATE;
    let (before, after) = (take.cut(part.clone(), &plain), take.cut(part, &Set { clean: 0.7, ..plain }));
    let (quiet, sound) = (RATE / 4..RATE / 2, RATE..RATE + RATE / 20);
    assert!(loud(&after[quiet.clone()]) * 2.5 < loud(&before[quiet]), "{}", loud(&after[RATE / 4..RATE / 2]));
    let kept = loud(&after[sound.clone()]) / loud(&before[sound]);
    assert!((0.9..1.05).contains(&kept), "{kept}");
}
#[test]
fn without_noise_nothing_changes_by_cleaning() {
    let mut pairs = vec![[0.0; 2]; 2 * RATE];
    strike(&mut pairs, 1.0, 0.5);
    let take = Take::new(pairs).unwrap();
    let set = Set { clean: 0.0, loud: 0.0, ends: 0.0 };
    let (one, two) = (take.cut(take.found[0].clone(), &set), take.cut(take.found[0].clone(), &Set { clean: 1.0, ..set }));
    assert!((loud(&one) / loud(&two) - 1.0).abs() < 0.02);
}
#[test]
fn ends_up_as_loud_as_the_others_and_never_too_loud() {
    for own in [0.02, 0.3, 0.95] {
        let mut pairs = vec![[0.0; 2]; 2 * RATE];
        strike(&mut pairs, 1.0, own);
        let take = Take::new(pairs).unwrap();
        for set in [Set::FIRST, Set { loud: 2.0, ..Set::FIRST }] {
            let cut = take.cut(take.found[0].clone(), &set);
            let top = cut.iter().flatten().fold(0.0f32, |top, value| top.max(value.abs()));
            assert!(top <= 0.99 && top > 0.15, "{own}: {top}");
            assert!(cut[0][0].abs() < 0.001 && cut[cut.len() - 1][0].abs() < 0.001);
        }
    }
}
#[test]
fn sound_is_never_longer_than_the_kernel_takes() {
    let take = Take::new(vec![[0.2, 0.2]; LONGEST_SOUND + RATE]).unwrap();
    assert_eq!(take.found[0].len(), LONGEST_SOUND);
    assert_eq!(take.cut(0..take.len(), &Set { clean: 0.0, ..Set::FIRST }).len(), LONGEST_SOUND);
}
#[test]
fn written_file_reads_back() {
    let pairs: Vec<Pair> = (0..1000).map(|at| [at as f32 / 1000.0, -(at as f32) / 1000.0]).collect();
    let bytes = write(&pairs);
    let back = klang::wave::read(&bytes).unwrap();
    assert_eq!(back.len(), 1000);
    assert!(back.iter().zip(&pairs).all(|(own, pair)| (f32::from(own[0]) / 32_767.0 - pair[0]).abs() < 0.001 && (f32::from(own[1]) / 32_767.0 - pair[1]).abs() < 0.001));
}
/// Beide Dateien kommen aus demselben Ton, geschrieben mit ffmpeg.
#[test]
fn flac_is_exactly_the_wave() {
    for (flac, wave) in [
        (&include_bytes!("proben/mitte.flac")[..], &include_bytes!("proben/mitte.wav")[..]),
        (include_bytes!("proben/tief.flac"), include_bytes!("proben/tief.wav")),
        (include_bytes!("proben/ein.flac"), include_bytes!("proben/ein.wav")),
    ] {
        let (one, two) = (flac::read(flac, LONGEST).unwrap(), klang::wave::read(wave).unwrap());
        assert!(one.len().abs_diff(two.len()) <= 3, "{} {}", one.len(), two.len());
        assert!(one.iter().zip(&two).all(|(one, two)| (0..2).all(|side| one[side].abs_diff(two[side]) <= 1)));
    }
}
#[test]
fn broken_files_do_no_harm() {
    let good = include_bytes!("proben/mitte.flac");
    let mut dice = Dice(3);
    for at in 0..good.len() {
        _ = Take::read(&good[..at]);
    }
    for _ in 0..3000 {
        let mut bad = good.to_vec();
        for _ in 0..3 {
            let at = ((dice.next() + 1.0) / 2.0 * bad.len() as f32) as usize % bad.len();
            bad[at] = (dice.next() * 127.0) as i8 as u8;
        }
        _ = flac::read(&bad, RATE);
    }
}
