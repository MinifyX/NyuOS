// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::f64::consts::TAU;

fn tone(rate: u32, hertz: f64, height: f64, millis: usize) -> Vec<Pair> {
    (0..millis * rate as usize / 1000).map(|at| [(height * (TAU * hertz * at as f64 / f64::from(rate)).sin()).round() as i32; 2]).collect()
}
/// Even noise, the same every time
fn noise(height: i32, millis: usize) -> Vec<Pair> {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    (0..millis * STEP).map(|_| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        [(seed % (2 * height as u64 + 1)) as i32 - height; 2]
    }).collect()
}
fn silence(millis: usize) -> Vec<Pair> {
    vec![[0; 2]; millis * STEP]
}
fn play(chain: &mut Chain, mut sound: Vec<Pair>) -> Vec<Pair> {
    sound.chunks_mut(480).for_each(|piece| chain.run(piece));
    sound
}
fn power(pairs: &[Pair]) -> f64 {
    (pairs.iter().map(|pair| f64::from(pair[0]).powi(2)).sum::<f64>() / pairs.len() as f64).sqrt()
}
fn highest(pairs: &[Pair]) -> i32 {
    pairs.iter().flatten().map(|value| value.abs()).max().unwrap()
}
fn jump(pairs: &[Pair]) -> i32 {
    pairs.windows(2).map(|two| (two[1][0] - two[0][0]).abs()).max().unwrap()
}
fn decibel(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}
fn curve(gains: [i32; 5]) -> Settings {
    let mut set = Settings { on: true, ..Settings::NEW };
    set.bands[1..].iter_mut().zip(gains).for_each(|(band, gain)| band.gain = gain);
    set
}
/// What one tone gains, after the filters have settled. Measured at exactly this pitch, so nothing else counts.
fn measured(chain: &mut Chain, rate: u32, hertz: f64) -> f64 {
    let sound = play(chain, tone(rate, hertz, 4_000.0, 600));
    let skip = sound.len() / 3;
    let (mut sine, mut cosine) = (0.0, 0.0);
    for (at, pair) in sound.iter().enumerate().skip(skip) {
        let angle = TAU * hertz * at as f64 / f64::from(rate);
        // Fades in and out, so that it does not matter where a swing ends
        let weight = 1.0 - (TAU * (at - skip) as f64 / (sound.len() - skip) as f64).cos();
        (sine, cosine) = (sine + weight * f64::from(pair[0]) * angle.sin(), cosine + weight * f64::from(pair[0]) * angle.cos());
    }
    decibel(sine.hypot(cosine) * 2.0 / (sound.len() - skip) as f64 / 4_000.0)
}
/// The same filters in floating point, in the form everybody knows from the "Audio EQ Cookbook"
fn expected(bands: &[Band], rate: u32, hertz: f64) -> f64 {
    bands.iter().map(|band| {
        let height = 10f64.powf(f64::from(band.gain) / 400.0);
        let corner = band.corner() as f64 / 10.0;
        let w = TAU * corner / f64::from(rate);
        let (cos, sin) = (w.cos(), w.sin());
        let half = sin / 2f64.sqrt();
        let shelf = |sign: f64| {
            let root = 2.0 * height.sqrt() * half;
            let (plus, minus) = (height + 1.0, height - 1.0);
            ([height * (plus - sign * minus * cos + root), sign * 2.0 * height * (minus - sign * plus * cos), height * (plus - sign * minus * cos - root)],
                [plus + sign * minus * cos + root, -sign * 2.0 * (minus + sign * plus * cos), plus + sign * minus * cos - root])
        };
        let (b, a) = match band.kind {
            Kind::Cut if band.hertz == 0 => return 0.0,
            Kind::Cut => ([(1.0 + cos) / 2.0, -1.0 - cos, (1.0 + cos) / 2.0], [1.0 + half, -2.0 * cos, 1.0 - half]),
            Kind::Low => shelf(1.0),
            Kind::High => shelf(-1.0),
            Kind::Bell => {
                let half = sin * 50.0 / f64::from(band.narrow);
                ([1.0 + half * height, -2.0 * cos, 1.0 - half * height], [1.0 + half / height, -2.0 * cos, 1.0 - half / height])
            }
        };
        let angle = TAU * hertz / f64::from(rate);
        let size = |[x, y, z]: [f64; 3]| (x + y * angle.cos() + z * (2.0 * angle).cos()).hypot(y * angle.sin() + z * (2.0 * angle).sin());
        decibel(size(b) / size(a))
    }).sum()
}

#[test]
fn numbers_are_right() {
    for (part, whole) in [(50, 480_000), (1_000, 48_000), (16_000, 44_100), (2, 5)] {
        let exact = (std::f64::consts::PI * part as f64 / whole as f64).tan();
        assert!((tangent(part, whole) as f64 / UNIT as f64 / exact - 1.0).abs() < 1e-4, "{part}/{whole}");
    }
    for tenths in [-1_040, -450, -120, -1, 0, 1, 60, 120] {
        let exact = 10f64.powf(f64::from(tenths) / 200.0) * UNIT as f64;
        assert!((times(tenths, 1) as f64 - exact).abs() < 4.0, "{tenths}: {} {exact}", times(tenths, 1));
    }
    assert_eq!(times(0, 4), UNIT);
}
/// The curve that is drawn is the one that is heard.
#[test]
fn the_curve_is_exact() {
    let mut wild = curve([-120, 120, -75, 120, 90]);
    (wild.bands[0].hertz, wild.bands[2].narrow, wild.bands[3].hertz, wild.bands[3].narrow, wild.bands[4].narrow) = (80, 500, 720, 25, 300);
    let mut edges = curve([120, -120, 0, 120, -120]);
    (edges.bands[1].hertz, edges.bands[2].hertz, edges.bands[4].hertz, edges.bands[5].hertz) = (50, 50, 16_000, 16_000);
    for (name, set) in [("warm", curve([50, 25, -10, 0, -15])), ("radio", curve([60, -20, -25, 45, 20])), ("hiss", curve([0, 0, 0, -20, -80])), ("wild", wild), ("edges", edges)] {
        for rate in [44_100, 48_000] {
            for hertz in [60.0, 100.0, 130.0, 320.0, 500.0, 720.0, 1_000.0, 2_000.0, 3_000.0, 5_000.0, 7_000.0, 10_000.0, 15_000.0] {
                let (own, exact) = (measured(&mut Chain::new(rate, set), rate, hertz), expected(&set.bands, rate, hertz));
                // Beyond full height the limiter has its say, that is another test.
                if exact < 17.0 {
                    assert!((own - exact).abs() < 0.1, "{name}, {rate}, {hertz}: {own:.2} instead of {exact:.2}");
                }
            }
        }
    }
}
/// A point lies on the curve it makes.
#[test]
fn points_lie_on_the_curve() {
    for (at, hertz) in [130.0, 320.0, 1_000.0, 3_000.0, 7_000.0].into_iter().enumerate() {
        for gain in [-100, 60] {
            let mut gains = [0; 5];
            gains[at] = gain;
            let own = measured(&mut Chain::new(48_000, curve(gains)), 48_000, hertz);
            assert!((own - f64::from(gain) / 10.0).abs() < 1.2, "{at}: {own}");
        }
    }
    let mut set = curve([0; 5]);
    set.bands[0].hertz = 100;
    let own = [25.0, 100.0, 1_000.0].map(|hertz| measured(&mut Chain::new(48_000, set), 48_000, hertz));
    assert!(own[0] < -23.0 && (own[1] + 3.0).abs() < 0.1 && own[2].abs() < 0.05, "{own:?}");
}
#[test]
fn off_does_not_touch_a_bit() {
    let sound = [noise(32_767, 100), vec![[-32_768, 32_767]; 777], tone(48_000, 300.0, 32_767.0, 100)].concat();
    // All of it is set, but off.
    let all = Settings { on: false, noise: true, soft: true, even: true, gate: GateSet { on: true, ..GateSet::NEW }, ..curve([120, -120, 50, 0, 70]) };
    let mut chain = Chain::new(48_000, all);
    assert!(chain.is_idle() && play(&mut chain, sound.clone()) == sound);
    // On, but with nothing to do.
    let mut plain = Chain::new(48_000, Settings { on: true, ..Settings::NEW });
    assert_eq!(play(&mut plain, sound.clone()), sound);
    // Switched on and off again: a moment later every bit is as it was.
    chain.set(Settings { on: true, ..all });
    assert!(play(&mut chain, sound.clone()) != sound);
    chain.set(all);
    assert!(!chain.is_idle());
    play(&mut chain, tone(48_000, 300.0, 9_000.0, 50));
    assert!(chain.is_idle() && play(&mut chain, sound.clone()) == sound);
}
#[test]
fn changes_do_not_click() {
    // From one end to the other in the middle of a tone, and everything on and off
    let sets = [curve([120, 120, 120, 120, 120]), curve([-120; 5]), Settings::NEW, Settings { even: true, soft: true, noise: true, gate: GateSet { on: true, ..GateSet::NEW }, ..curve([60, -20, -25, 45, 20]) },
        curve([0; 5]), Settings { bands: curve([120, -120, 120, -120, 120]).bands.map(|band| Band { hertz: band.hertz * 2, narrow: 400, ..band }), ..curve([0; 5]) }, Settings::NEW];
    let mut chain = Chain::new(48_000, Settings::NEW);
    let mut all = play(&mut chain, tone(48_000, 200.0, 3_000.0, 200));
    let mut begin = all.len();
    for set in sets {
        chain.set(set);
        // The tone goes on where it was.
        let piece = tone(48_000, 200.0, 3_000.0, 200 * (begin / (200 * STEP) + 1)).split_off(begin);
        all.extend(play(&mut chain, piece));
        begin = all.len();
    }
    // At its loudest this tone moves by 31,000 * 200 * 2π / 48,000 = 812 from one value to the next.
    assert!(jump(&all) < 900, "{}", jump(&all));
    // A click is a kink: the slope must not change abruptly either.
    let kink = all.windows(3).map(|three| (three[2][0] - 2 * three[1][0] + three[0][0]).abs()).max().unwrap();
    let place = all.windows(3).position(|three| (three[2][0] - 2 * three[1][0] + three[0][0]).abs() == kink).unwrap();
    assert!(kink < 120, "{kink} at {} {:?}", place / STEP, &all[place - 3..place + 5]);
}
#[test]
fn silence_stays_silent() {
    let set = Settings { even: true, soft: true, noise: true, ..curve([120; 5]) };
    for gate in [false, true] {
        let mut chain = Chain::new(48_000, Settings { gate: GateSet { on: gate, ..GateSet::NEW }, ..set });
        assert_eq!(play(&mut chain, silence(300)), silence(300));
        play(&mut chain, tone(48_000, 60.0, 30_000.0, 500));
        play(&mut chain, silence(1_500));
        // Nothing keeps humming in the filters.
        assert_eq!(play(&mut chain, silence(300)), silence(300), "{gate}");
    }
}
#[test]
fn nothing_gets_too_loud_or_breaks() {
    let mut worst = Settings { even: true, soft: true, noise: true, gate: GateSet { on: true, ..GateSet::NEW }, ..curve([120; 5]) };
    worst.bands[1..].iter_mut().for_each(|band| (band.hertz, band.narrow) = (1_000, 500));
    for set in [worst, Settings { even: false, soft: false, ..worst }, Settings { bands: worst.bands.map(|band| Band { hertz: 50, ..band }), ..worst }, Settings { bands: worst.bands.map(|band| Band { hertz: 16_000, gain: -120, ..band }), ..worst }] {
        for rate in [32_000, 44_100, 48_000, 192_000] {
            let mut chain = Chain::new(rate, set);
            let square: Vec<Pair> = (0..48_000).map(|at| if at / 24 % 2 == 0 { [32_767, -32_768] } else { [-32_768, 32_767] }).collect();
            for sound in [square, noise(32_767, 500), tone(48_000, 1_000.0, 32_767.0, 500), vec![[32_767; 2]; 24_000], vec![[i32::MAX, i32::MIN]; 4_800]] {
                let out = play(&mut chain, sound);
                assert!(highest(&out) <= 31_000, "{}", highest(&out));
            }
            // Odd lengths
            for length in [0, 1, 47, 49, 481, 5_000] {
                chain.run(&mut vec![[32_767; 2]; length]);
            }
        }
    }
}
#[test]
fn boosting_does_not_distort() {
    let mut chain = Chain::new(48_000, curve([120, 0, 0, 0, 0]));
    play(&mut chain, tone(48_000, 100.0, 25_000.0, 500));
    let out = play(&mut chain, tone(48_000, 100.0, 25_000.0, 1_000));
    // What is left without the tone itself
    let part = |wave: fn(f64) -> f64| out.iter().enumerate().map(|(at, pair)| f64::from(pair[0]) * wave(TAU * 100.0 * at as f64 / 48_000.0)).sum::<f64>() * 2.0 / out.len() as f64;
    let (sine, cosine) = (part(f64::sin), part(f64::cos));
    let rest: Vec<Pair> = out.iter().enumerate().map(|(at, pair)| {
        let angle = TAU * 100.0 * at as f64 / 48_000.0;
        [(f64::from(pair[0]) - sine * angle.sin() - cosine * angle.cos()) as i32; 2]
    }).collect();
    assert!(highest(&out) > 29_000 && power(&rest) / power(&out) < 0.01, "{} {}", highest(&out), power(&rest) / power(&out));
}
#[test]
fn both_sides_stay_apart() {
    // Left only: right stays empty, as the same filters run for each side.
    let mut chain = Chain::new(48_000, Settings { even: true, soft: true, noise: true, gate: GateSet { on: true, ..GateSet::NEW }, ..curve([60, -20, -25, 45, 20]) });
    let out = play(&mut chain, tone(48_000, 300.0, 9_000.0, 500).into_iter().map(|[left, _]| [left, 0]).collect());
    assert!(out.iter().all(|pair| pair[1] == 0) && highest(&out) > 5_000);
    // A microphone with one channel comes as two equal sides and stays that way.
    let mut chain = Chain::new(48_000, chain.settings());
    let out = play(&mut chain, noise(9_000, 300));
    assert!(out.iter().all(|pair| pair[0] == pair[1]));
}

fn gate() -> Settings {
    Settings { on: true, gate: GateSet { on: true, ..GateSet::NEW }, ..Settings::NEW }
}
#[test]
fn the_gate_closes_in_pauses() {
    let mut chain = Chain::new(48_000, gate());
    // -45 dB are 184. The noise lies below, the voice above.
    let hush = play(&mut chain, noise(80, 500));
    assert!(highest(&hush[50 * STEP..]) == 0 && !chain.level().1);
    let voice = tone(48_000, 200.0, 6_000.0, 300);
    let out = play(&mut chain, voice.clone());
    // Open at once: after two milliseconds everything is as it was.
    assert!(chain.level() == (6_000, true) && out[2 * STEP..] == voice[2 * STEP..]);
    let after = play(&mut chain, noise(80, 1_000));
    // It is held, then closes softly, and then there is nothing.
    assert!(highest(&after[150 * STEP..190 * STEP]) >= 79 && highest(&after[600 * STEP..]) == 0, "{}", highest(&after[600 * STEP..]));
    let fading = [200, 240, 280, 320].map(|at| power(&after[at * STEP..(at + 40) * STEP]));
    assert!(fading.windows(2).all(|two| two[1] < two[0]), "{fading:?}");
}
#[test]
fn the_gate_does_not_flutter() {
    // Once open it takes 6 dB less to keep it open. Between both lines it stays the way it was.
    let between = tone(48_000, 200.0, 140.0, 1_500);
    let mut chain = Chain::new(48_000, gate());
    assert!(highest(&play(&mut chain, between.clone())[50 * STEP..]) == 0);
    play(&mut chain, tone(48_000, 200.0, 400.0, 100));
    assert_eq!(play(&mut chain, between.clone()), between);
    // Words with gaps shorter than the hold do not lose anything.
    let words = [tone(48_000, 200.0, 5_000.0, 120), silence(150)].concat().repeat(5);
    play(&mut chain, words.clone());
    assert_eq!(play(&mut chain, words.clone()), words);
}
#[test]
fn the_gate_does_not_click() {
    let mut chain = Chain::new(48_000, gate());
    play(&mut chain, silence(300));
    // The voice starts at the top of a swing, the worst moment.
    let voice: Vec<Pair> = tone(48_000, 200.0, 10_000.0, 400).split_off(60);
    let out = [play(&mut chain, voice), play(&mut chain, noise(100, 800))].concat();
    assert!(jump(&out[..399 * STEP - 100]) < 600, "{}", jump(&out[..399 * STEP - 100]));
    // While it closes, the noise gets quieter bit by bit.
    let heights: Vec<i32> = out[600 * STEP..].chunks(20 * STEP).map(highest).collect();
    assert!(heights.windows(2).all(|two| two[1] <= two[0] + 2), "{heights:?}");
}
#[test]
fn steady_noise_gets_quieter() {
    let mut chain = Chain::new(48_000, Settings { on: true, noise: true, ..Settings::NEW });
    let hum = noise(300, 3_000);
    let out = play(&mut chain, hum.clone());
    let less = decibel(power(&out[1_000 * STEP..]) / power(&hum[1_000 * STEP..]));
    assert!((-16.0..-8.0).contains(&less), "{less}");
    // A voice passes, even a vowel held for two seconds.
    let voice = play(&mut chain, tone(48_000, 480.0, 8_000.0, 2_000));
    let less = decibel(power(&voice[100 * STEP..]) / (8_000.0 / 2f64.sqrt()));
    assert!(less.abs() < 1.0, "{less}");
}
#[test]
fn even_and_soft_still_work_here() {
    let mut chain = Chain::new(48_000, Settings { on: true, even: true, ..Settings::NEW });
    let out = play(&mut chain, tone(48_000, 200.0, 2_500.0, 1_500));
    let own = highest(&out[1_200 * STEP..]);
    assert!((10_000..12_500).contains(&own), "{own}");
}
#[test]
fn bad_values_end_up_in_range() {
    let bad = Band { kind: Kind::Cut, hertz: i32::MAX, gain: i32::MIN, narrow: 0 };
    let set = Settings { bands: [bad; BANDS], gate: GateSet { on: true, open: i32::MAX, below: i32::MIN, attack: 0, hold: i32::MIN, release: i32::MAX }, ..Settings::NEW }.limited();
    assert!(set.bands.iter().zip(Settings::NEW.bands).all(|(own, first)| own.kind == first.kind && (own.hertz, own.gain, own.narrow) == (16_000, -120, 25)));
    assert_eq!(set.gate, GateSet { on: true, open: 0, below: 0, attack: 1, hold: 20, release: 2_000 });
    assert_eq!(Settings::NEW.limited(), Settings::NEW);
    Chain::new(0, set).run(&mut [[1; 2]; 100]);
    Chain::new(u32::MAX, set).run(&mut [[1; 2]; 100]);
}
#[test]
fn survives_being_written_down() {
    let mut set = Settings { on: true, soft: true, gate: GateSet { on: true, open: -385, hold: 350, ..GateSet::NEW }, ..curve([60, -20, -25, 45, 120]) };
    (set.bands[0].hertz, set.bands[3].narrow) = (80, 140);
    let text = set.write();
    assert_eq!(Settings::read(&text), Some(set));
    assert_eq!(Settings::read(&Settings::NEW.write()), Some(Settings::NEW));
    // Cut off anywhere, longer, or with something else in it: not a line of ours, except where only the last number got shorter.
    let last = text.rfind(',').unwrap() + 1;
    assert!((0..=last).all(|end| Settings::read(&text[..end]).is_none()));
    for bad in [text.clone() + "|", text.clone() + ",1", text.replacen('1', "2", 1), text.replacen('|', "", 1), text.replace("80", "ä"), text.replace("80", "99999999999"), text.replace("80", "")] {
        assert!(Settings::read(&bad).is_none(), "{bad}");
    }
    assert_eq!(Settings::read(&text.replace("|80,", "|-2147483648,")).unwrap().bands[0].hertz, 0);
    assert_eq!(Settings::read(&text.replace("|80,", "|2147483647,")).unwrap().bands[0].hertz, 16_000);
}
