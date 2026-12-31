// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{big::Big, show::*, sums::{bits, solve}, Ratio, Trouble, World};
use std::{format, string::String, time::Instant};

fn show(text: &str) -> String {
    solve(text, World::default()).map_or_else(|trouble| format!("{trouble:?}"), |value| number(&value, 15))
}
#[test]
fn exact() {
    assert!(crate::roots::constants());
    for (text, result) in [("0,1+0,2", "0,3"), ("(12,5+7,5)×4", "80"), ("149-19%", "120,69"), ("200×10%", "20"), ("50%", "0,5"), ("100+10%+10%", "121"), ("-2²", "−4"), ("(-2)²", "4"), ("2^3^2", "512"),
        ("2^-2", "0,25"), ("8^(1÷3)", "2"), ("(-8)^(1÷3)", "−2"), ("2^0,5", "1,4142135623731"), ("1÷3", "0,333333333333333"), ("2÷3", "0,666666666666667"), ("1÷3×3", "1"), ("√(2)×sin(45)", "1"),
        ("√2²", "2"), ("√16", "4"), ("√(0,25)", "0,5"), ("√(-1)", "Never"), ("1÷0", "Zero"), ("5!", "120"), ("0!", "1"), ("2,5!", "Never"), ("1001!", "Large"), ("20!", "2,43290200817664 × 10^18"),
        ("sin(30)", "0,5"), ("cos(60)", "0,5"), ("tan(45)", "1"), ("tan(90)", "Never"), ("sin(-390)", "−0,5"), ("cos(180)", "−1"), ("sin(360000180)", "0"), ("log(1000)", "3"), ("ln(e)", "1"), ("ln(e^5)", "5"),
        ("log(0)", "Never"), ("2π", "6,28318530717959"), ("3(4+1)", "15"), ("(1+2)(3+4)", "21"), ("(1+2", "3"), ("√(9", "3"), ("2×", "Open"), ("", "Open"), ("2 3", "Unclear"), (")", "Unclear"), ("1,2,3", "Unclear"), (",", "Open"), (",5", "0,5"),
        ("10^20", "1 × 10^20"), ("10^14", "100.000.000.000.000"), ("1÷10^12", "0,000000000001"), ("1÷3÷10^12", "3,33333333333333 × 10^−13"), ("99999999999999,99", "100.000.000.000.000"), ("0^0", "1"), ("0^-1", "Zero"),
        ("9^9^9", "Large"), ("2^99999", "Large"), ("1^999999", "1"), ("1234567,891", "1.234.567,891"), ("-5+3", "−2"), ("5--3", "8"), ("4!²", "576"), ("√√16", "2")] {
        assert_eq!(show(text), result, "{text}");
    }
    let radians = World { radians: true, ..World::default() };
    assert!(["sin(π)", "sin(100π)", "cos(π÷2)"].iter().all(|text| solve(text, radians).unwrap().is_zero()));
    assert_eq!(solve("tan(π÷2)", radians), Err(Trouble::Never));
    // Fünfzig Stellen von Hand nachgeschlagen
    let digits = |text: &str| number(&solve(text, World::default()).unwrap(), 38);
    assert_eq!([digits("π"), digits("e"), digits("√2"), digits("ln 2")], ["3,1415926535897932384626433832795028842", "2,7182818284590452353602874713526624978", "1,4142135623730950488016887242096980786", "0,69314718055994530941723212145817656808"]);
    let names = [('a', Ratio::read("12.5").unwrap()), ('e', Ratio::from(7))];
    assert_eq!(solve("2a+e", World { names: &names, ..World::default() }).unwrap(), Ratio::from(32));
    let third = Ratio::of(1, 3).unwrap();
    assert_eq!(solve("0,33333×3", World { start: Some(("0,33333", &third)), ..World::default() }).unwrap(), Ratio::from(1));
}
#[test]
fn programmer() {
    for (text, base, result) in [("255 AND 60", 10, Ok(60)), ("FF OR 100", 16, Ok(511)), ("AND", 16, Err(Trouble::Unclear)), ("A AND D", 16, Ok(8)), ("NOT 0", 10, Ok(-1)), ("1<<63", 10, Ok(i64::MIN)), ("1<<64", 10, Ok(0)), ("-8>>1", 10, Ok(-4)),
        ("1+2<<3", 10, Ok(24)), ("6 XOR 3 AND 1", 10, Ok(7)), ("7÷2", 10, Ok(3)), ("7÷0", 10, Err(Trouble::Zero)), ("FFFFFFFFFFFFFFFF", 16, Ok(-1)), ("1FFFFFFFFFFFFFFFF", 16, Err(Trouble::Large)), ("-9223372036854775808÷-1", 10, Ok(i64::MIN)), ("(1+2", 10, Ok(3)), ("12", 2, Err(Trouble::Unclear))] {
        assert_eq!(bits(text, base), result, "{text}");
    }
    assert_eq!([based(60, 2), based(-1, 16), based(-1234567, 10), based(0, 8)], ["11 1100", "FFFF FFFF FFFF FFFF", "−1.234.567", "0"]);
}
#[test]
fn text() {
    assert_eq!([tidy("(12,5+7,5)×4"), tidy("-3×-1234567,1234567"), tidy("149-19%"), tidy("2^-1")], ["(12,5 + 7,5) × 4", "−3 × −1.234.567,1234567", "149 − 19 %", "2^−1"]);
    for (from, to) in [("1.234,56 * 2 = 2469,12", "1234,56×2"), ("1,234.56/2", "1234,56÷2"), ("3.5+1", "3,5+1"), ("1.000 + 1", "1000+1"), ("0.125", "0,125"), ("1.234.567", "1234567"), ("149 € – 19 %", "149-19%"), ("3 x 4", "3×4")] {
        assert_eq!(pasted(from).as_deref(), Some(to), "{from}");
    }
    assert_eq!(pasted("  \n"), None);
    let money = |text: &str| fixed(&Ratio::read(text).unwrap(), 2);
    assert_eq!([money("1234.5"), money("0.005"), money("-0.004"), money("-1234567.899")], ["1.234,50", "0,01", "0,00", "−1.234.567,90"]);
    // Was da steht, lässt sich weiterbenutzen.
    let big = solve("2^100", World::default()).unwrap();
    assert_eq!(typed(&big, 6), "1,26765×10^30");
}
#[test]
fn big_numbers() {
    // Mal und geteilt müssen sich aufheben, auch dort, wo die Schätzung beim Teilen danebenliegt.
    let mut state = 7u64;
    let mut any = |most: u64| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 20) % most
    };
    for round in 0..20_000 {
        let mut make = |count: u64| (0..count).fold(Big::ZERO, |sum, _| {
            let part = match any(4) { 0 => 0, 1 => u32::MAX, 2 => 0x8000_0000, _ => any(1 << 32) as u32 };
            sum.left(32).add(&Big::from(u128::from(part)))
        });
        let (a, b) = (make(1 + round % 9), make(1 + round % 5));
        if b.is_zero() {
            continue;
        }
        let (whole, rest) = a.divide(&b).unwrap();
        assert!(rest < b && whole.mul(&b).add(&rest) == a, "{a:?} {b:?}");
        let root = a.root();
        let next = root.add(&Big::one());
        assert!(root.mul(&root) <= a && next.mul(&next) > a);
        assert_eq!(Big::read(&a.text(10), 10).unwrap(), a);
        assert_eq!(a.left(37).right(37), a);
    }
}
/// Nichts bringt ihn aus dem Tritt, und nichts dauert lange.
#[test]
fn anything() {
    let pieces = ["1", "23", "0", ",", "+", "-", "×", "÷", "(", ")", "^", "!", "²", "%", "√", "sin(", "ln", "π", "e", " ", "99999", "a", "."];
    let (mut state, mut longest) = (3u64, 0);
    for _ in 0..30_000 {
        let mut text = String::new();
        for _ in 0..12 {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            text += pieces[(state >> 33) as usize % pieces.len()];
        }
        let start = Instant::now();
        if let Ok(value) = solve(&text, World::default()) {
            number(&value, 15);
        }
        tidy(&text);
        pasted(&text);
        let took = start.elapsed().as_millis();
        if took > longest {
            longest = took;
            std::println!("{took} ms: {text}");
        }
        _ = bits(&text, 16);
    }
    assert!(longest < 400);
    let deep = "(".repeat(5000);
    assert_eq!(solve(&deep, World::default()), Err(Trouble::Large));
    // Eine Kurve aus tausend Punkten
    let start = Instant::now();
    for at in -500..500 {
        let names = [('x', Ratio::of(at, 46).unwrap())];
        solve("2×sin(x)+x²÷3-√(x²+1)", World { radians: true, names: &names, coarse: true, ..World::default() }).unwrap();
    }
    std::println!("Kurve: {} ms", start.elapsed().as_millis());
}
