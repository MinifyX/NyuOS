// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::f64::consts::TAU;

fn tone(hertz: f64, height: f64, millis: usize) -> Vec<Pair> {
    (0..millis * STEP).map(|at| [(height * (TAU * hertz * at as f64 / 48_000.0).sin()) as i32; 2]).collect()
}
fn height(pairs: &[Pair]) -> f64 {
    let power: f64 = pairs.iter().map(|pair| f64::from(pair[0]).powi(2)).sum();
    (2.0 * power / pairs.len() as f64).sqrt()
}
/// Wie im Kernel, in Stücken von 10 ms
fn play(mut sound: Vec<Pair>, mut run: impl FnMut(&mut [Pair])) -> Vec<Pair> {
    sound.chunks_mut(480).for_each(|piece| run(piece));
    sound
}
fn last(pairs: &[Pair], millis: usize) -> &[Pair] {
    &pairs[pairs.len() - millis * STEP..]
}
/// Kein Knacken: Von einem Wert zum nächsten springt es nicht weiter als erlaubt.
fn jump(pairs: &[Pair]) -> i32 {
    pairs.windows(2).map(|two| (two[1][0] - two[0][0]).abs()).max().unwrap()
}

#[test]
fn voices_end_up_equal() {
    // Leise, laut, leise, dazwischen Pausen
    let mut even = Even::NEW;
    let mut heights = Vec::new();
    for loud in [2_500.0, 26_000.0, 2_500.0, 9_000.0] {
        let out = play([tone(200.0, loud, 1500), tone(200.0, 0.0, 300)].concat(), |piece| even.run(piece));
        heights.push(height(&out[1200 * STEP..1500 * STEP]));
    }
    assert!(heights.iter().all(|&own| (own - 11_000.0).abs() < 1_100.0), "{heights:?}");
}
#[test]
fn a_loud_voice_is_down_quickly() {
    let mut even = Even::NEW;
    play(tone(200.0, 2_500.0, 2000), |piece| even.run(piece));
    let out = play(tone(200.0, 26_000.0, 100), |piece| even.run(piece));
    assert!(height(&out[40 * STEP..60 * STEP]) < 14_000.0, "{}", height(&out[40 * STEP..60 * STEP]));
}
/// Nach langem Leisen ist die Verstärkung ganz oben. Wird es dann laut, darf das nicht knallen.
#[test]
fn suddenly_loud_is_no_bang() {
    for quiet in [500, 503] {
        let sound = || [tone(400.0, 800.0, 3000 + quiet), tone(400.0, 20_000.0, 300)].concat();
        let (mut even, mut steps, mut bangs) = (Even::NEW, Steps::NEW, Bangs::NEW);
        let top = |out: Vec<Pair>| out.iter().map(|pair| pair[0].abs()).max().unwrap();
        let own = top(play(sound(), |piece| even.run(piece)));
        assert!(own <= 15_100, "{own}");
        let own = top(play(sound(), |piece| { steps.run(piece); bangs.run(piece) }));
        assert!(own <= 20_000, "{own}");
    }
}
#[test]
fn noise_in_pauses_stays_quiet() {
    let mut even = Even::NEW;
    play(tone(200.0, 11_000.0, 1000), |piece| even.run(piece));
    let out = play(tone(900.0, 100.0, 5000), |piece| even.run(piece));
    assert!(height(last(&out, 500)) < 200.0, "{}", height(last(&out, 500)));
}
#[test]
fn only_sharp_sounds_get_softer() {
    let mut soft = Soft::NEW;
    let voice = play(tone(300.0, 10_000.0, 2000), |piece| soft.run(piece));
    assert!((height(last(&voice, 500)) - 10_000.0).abs() < 100.0, "{}", height(last(&voice, 500)));
    let sharp = play(tone(8_000.0, 10_000.0, 150), |piece| soft.run(piece));
    let own = height(last(&sharp, 100));
    assert!((1_500.0..5_000.0).contains(&own), "{own}");
    // Danach klingt die Stimme wieder wie vorher, und ein leises S bleibt.
    let voice = play(tone(300.0, 10_000.0, 500), |piece| soft.run(piece));
    assert!((height(last(&voice, 200)) - 10_000.0).abs() < 100.0);
    let quiet = play(tone(8_000.0, 1_500.0, 300), |piece| soft.run(piece));
    assert!((height(last(&quiet, 100)) - 1_500.0).abs() < 60.0, "{}", height(last(&quiet, 100)));
}
#[test]
fn steps_rise_and_the_rest_stays() {
    for (own, from, to) in [(300.0, 540.0, 600.0), (1_000.0, 1_600.0, 1_800.0), (8_000.0, 7_950.0, 8_050.0), (30.0, 0.0, 31.0)] {
        let mut steps = Steps::NEW;
        let out = height(last(&play(tone(400.0, own, 1000), |piece| steps.run(piece)), 300));
        assert!((from..=to).contains(&out), "{own}: {out}");
    }
}
#[test]
fn bangs_lose_their_top() {
    let mut bangs = Bangs::NEW;
    let calm = play(tone(400.0, 6_000.0, 500), |piece| bangs.run(piece));
    assert_eq!(calm, tone(400.0, 6_000.0, 500));
    // Mitten in einem Stück, eines genau am Anfang kann niemand vorhersehen.
    let bang = play([tone(400.0, 6_000.0, 5), tone(400.0, 32_000.0, 95)].concat(), |piece| bangs.run(piece));
    let top = bang.iter().map(|pair| pair[0].abs()).max().unwrap();
    assert!((15_000..18_000).contains(&top), "{top}");
    let after = play(tone(400.0, 6_000.0, 2000), |piece| bangs.run(piece));
    assert!((height(last(&after, 200)) - 6_000.0).abs() < 60.0);
}
#[test]
fn nothing_clicks_or_breaks() {
    // Stille bleibt Stille, und eine Verstärkung, die sich ändert, macht keine Sprünge.
    let runs: [fn() -> Box<dyn FnMut(&mut [Pair])>; 4] = [|| { let mut own = Even::NEW; Box::new(move |piece| own.run(piece)) }, || { let mut own = Soft::NEW; Box::new(move |piece| own.run(piece)) },
        || { let mut own = Steps::NEW; Box::new(move |piece| own.run(piece)) }, || { let mut own = Bangs::NEW; Box::new(move |piece| own.run(piece)) }];
    for (at, new) in runs.into_iter().enumerate() {
        let mut run = new();
        assert!(play(tone(400.0, 0.0, 200), &mut run).iter().all(|pair| *pair == [0; 2]), "{at}");
        let out = play([tone(100.0, 1_000.0, 500), tone(100.0, 20_000.0, 500), tone(100.0, 1_000.0, 500)].concat(), &mut run);
        assert!(jump(&out) < 1_500, "{at}: {}", jump(&out));
        // Das Lauteste, was viele Programme zusammen ergeben, und krumme Längen
        let mut worst = vec![[i32::MAX / 4, i32::MIN / 4]; 1000];
        worst.chunks_mut(77).for_each(|piece| run(piece));
        run(&mut []);
        // Links und rechts werden gleich verändert.
        let mut both: Vec<Pair> = tone(500.0, 9_000.0, 300).into_iter().map(|[left, _]| [left, -left]).collect();
        both.chunks_mut(480).for_each(|piece| run(piece));
        assert!(last(&both, 50).iter().all(|pair| (pair[0] + pair[1]).abs() <= 2), "{at}");
    }
}
