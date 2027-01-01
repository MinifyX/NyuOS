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
#[test]
fn units() {
    use crate::units::{convert, KINDS};
    let find = |sign: &str| KINDS.iter().flat_map(|kind| kind.units).find(|unit| unit.sign == sign).unwrap();
    for (value, from, to, result) in [("5", "km", "mi", "3,10685596"), ("1", "in", "cm", "2,54"), ("100", "°C", "°F", "212"), ("-40", "°F", "°C", "−40"), ("0", "K", "°C", "−273,15"), ("1", "GiB", "MB", "1.073,74182"), ("100", "km/h", "m/s", "27,7777778"),
        ("1", "h", "min", "60"), ("1", "ha", "m²", "10.000"), ("1", "kWh", "kJ", "3.600"), ("100", "Mbit", "MB", "12,5")] {
        assert_eq!(number(&convert(&Ratio::read(value).unwrap(), find(from), find(to)).unwrap(), 9), result, "{value} {from}");
    }
    // Hin und zurück kommt genau dasselbe heraus.
    let any = Ratio::read("12.345").unwrap();
    for kind in &KINDS {
        for (a, b) in kind.units.iter().flat_map(|a| kind.units.iter().map(move |b| (a, b))) {
            assert_eq!(convert(&convert(&any, a, b).unwrap(), b, a).unwrap(), any, "{} {}", a.name, b.name);
        }
    }
}
#[test]
fn asked() {
    use crate::units::asked;
    for (text, wanted) in [("5 km in meilen", "3,106856 mi"), ("5km in mi", "3,106856 mi"), ("20 °C in °F", "68 °F"), ("20 grad celsius nach fahrenheit", "68 °F"), ("-40 f in c", "−40 °C"), ("72° f = c", "22,22222 °C"), ("12 in in cm", "30,48 cm"), ("5 zoll in cm", "12,7 cm"), ("5\" in cm", "12,7 cm"),
        ("2,5 Stunden in Minuten", "150 min"), ("1 tag in std", "24 h"), ("1.000 m in km", "1 km"), ("6 fuß in m", "1,8288 m"), ("10 Mbit in MB", "1,25 MB"), ("10 mb in kb", "10.000 KB"), ("1 tonne in kg", "1.000 kg"), ("80 qm in ft²", "861,1128 ft²"), ("100 kmh in m/s", "27,77778 m/s"), ("3 unzen in gramm", "85,04857 g")] {
        assert_eq!(asked(text).as_deref(), Some(wanted), "{text}");
    }
    for text in ["", "5", "5 km", "km in mi", "5 km in", "5 km in kg", "in in in", "5 in in", "- m in km", "5 äpfel in birnen", "1.2.3 m in", "99999999999999999999999999999 m in km", "7 zip", "12-3-2026", "5 m in m in m in"] {
        assert_eq!(asked(text), None, "{text}");
    }
}
#[test]
fn days() {
    use crate::days::{Between, Day, Moment, Span, Wrong, DAY};
    let day = |text: &str| Moment::read(text).unwrap();
    let number = |text: &str| day(text).day.number();
    assert_eq!((number("1.1.1970"), number("29.2.2000"), day("31.12.26").text().as_str()), (0, 11016, "31.12.2026"));
    assert!(["", "29.2.2027", "31.4.2026", "0.1.2026", "1.13.2026", "1.1", "1.1.2026.1", "a.b.c", "1.1.-44", "+1.1.2026", "1.1.10000", "1.1.2026 24:00", "1.1.2026 12", "1.1.2026 1:2 3:4", "1.1.2026 x", "29.2.1900", "1.1.99999999999999999999"]
        .iter().all(|text| Moment::read(text) == Err(Wrong::Unclear)));
    // Every day from 9999 BC to 9999 AD follows the one before it.
    let mut before = day("1.1.9999 v. Chr.").day;
    for number in before.number() + 1..=number("31.12.9999") {
        let next = Day::of(number);
        assert!(next.number() == number && next > before && next.of_week() == (before.of_week() + 1) % 7 && Day::new(next.year, next.month, next.day).is_some());
        before = next;
    }
    assert_eq!(before.text(), "31.12.9999");
    assert_eq!(day("30.12.2026").day.long(), "Mittwoch, 30. Dezember 2026");
    assert_eq!(day("30.12.2026").until(day("17.7.2027")), Between { seconds: 199 * DAY, months: 6, rest: 17 * DAY, working: 143 });
    assert_eq!(day("28.2.2027").until(day("31.1.2027")), Between { seconds: 28 * DAY, months: 1, rest: 0, working: 20 });
    assert_eq!(day("31.1.2028").plus(1, Span::Months).unwrap().text(), "29.02.2028");
    assert_eq!(day("29.2.2028").plus(-1, Span::Years).unwrap().text(), "28.02.2027");
    assert_eq!((day("30.12.2026").plus(100, Span::Days).unwrap().text().as_str(), day("1.1.9999").plus(60, Span::Weeks)), ("09.04.2027", None));
}
#[test]
fn old_days() {
    use crate::days::{Moment, Span, Wrong, DAY};
    let day = |text: &str| Moment::read(text).unwrap();
    // The Julian day numbers are known: noon of 1 January 4713 BC is 0, 1 January 1970 began at 2440587.5.
    for (text, number, long) in [("1.1.4713 v. Chr.", 0, "Montag, 1. Januar 4713 v. Chr."), ("15.3.44 v. Chr.", 1_705_426, "Mittwoch, 15. März 44 v. Chr."), ("1.1.1", 1_721_424, "Samstag, 1. Januar 1 n. Chr."),
        ("4.10.1582", 2_299_160, "Donnerstag, 4. Oktober 1582"), ("15.10.1582", 2_299_161, "Freitag, 15. Oktober 1582"), ("29.2.1500", 2_268_992, "Samstag, 29. Februar 1500")] {
        assert_eq!((day(text).day.number() + 2_440_588, day(text).day.long().as_str()), (number, long));
    }
    assert_eq!((Moment::read("1.1.0"), Moment::read("10.10.1582")), (Err(Wrong::NoYear), Err(Wrong::Skipped)));
    for text in ["15.3.44 v.Chr.", "15.3.44v. Chr.", "15.3.44 V", "15. 3. 44 vor Christus", "15.03.0044 BC", "15.3.44 v. u. Z."] {
        assert_eq!(day(text).text(), "15.03.44 v. Chr.", "{text}");
    }
    assert_eq!((day("1.1.27").day.year, day("1.1.027").day.year, day("1.1.27 n. Chr.").day.year, day("1.1.5").day.year), (2027, 27, 27, 5));
    assert_eq!((Moment::other_era("15.3.44 v. Chr. 8:15").unwrap().as_str(), Moment::other_era("1.1.2027").unwrap().as_str(), Moment::other_era("x")), ("15.03.44 n. Chr. 08:15", "01.01.2027 v. Chr.", None));
    // There is no year 0, and ten days were skipped.
    assert_eq!((day("31.12.1 v. Chr.").until(day("1.1.1")).seconds, day("4.10.1582").until(day("15.10.1582")).seconds), (DAY, DAY));
    assert_eq!((day("1.1.1 v. Chr.").plus(1, Span::Years).unwrap().text().as_str(), day("10.9.1582").plus(1, Span::Months).unwrap().text().as_str()), ("01.01.1 n. Chr.", "15.10.1582"));
    assert_eq!((day("1.1.9999 v. Chr.").plus(-1, Span::Seconds), day("31.12.9999").plus(999_999_999_999, Span::Years)), (None, None));
    // Times and every unit
    let (from, to) = (day("30.12.2026 22:30"), day("1.1.2027, 6:00 Uhr"));
    let all = [Span::Seconds, Span::Minutes, Span::Hours, Span::Days, Span::Weeks, Span::Months, Span::Years];
    assert_eq!(all.map(|span| to.tenths(from, span)), [1_134_000, 18_900, 315, 13, 1, 0, 0]);
    assert_eq!((day("30.12.2026").tenths(day("17.7.2027"), Span::Years), day("15.3.44 v. Chr.").tenths(day("1.1.2027"), Span::Years)), (5, 20_698));
    assert_eq!((from.plus(100, Span::Hours).unwrap().text().as_str(), from.plus(-90, Span::Seconds).unwrap().text().as_str()), ("04.01.2027 02:30", "30.12.2026 22:28:30"));
    assert_eq!((from.until(to).months, from.until(to).rest), (0, 113_400));
}
/// Jede Zeile hat der amtliche Ablaufplan 2026 selbst ausgerechnet: Brutto, Steuerklasse, Kinder, Zusatzbeitrag, dann Lohnsteuer,
/// Solidaritätszuschlag und Grundlage der Kirchensteuer, alles in Cent.
#[test]
fn wage() {
    use crate::wage::{pay, Person, YEARS};
    let mut wrong = 0;
    for line in include_str!("lohn-2026.txt").lines() {
        let all: std::vec::Vec<i64> = line.split(' ').map(|part| part.parse().unwrap()).collect();
        let person = Person { gross: all[0], class: all[1] as u8, children: all[2] as u8, church: 100, extra: all[3] };
        let pay = pay(&YEARS[0], &person);
        if [pay.tax, pay.solidarity, pay.church] != all[4..] {
            wrong += 1;
            if wrong < 12 {
                std::println!("{line}: {pay:?}");
            }
        }
    }
    assert_eq!(wrong, 0);
    // Beiträge: 5000 Euro liegen unter allen Grenzen, 10000 Euro über allen.
    let dues = |number, gross| {
        let pay = pay(crate::wage::year(number), &Person { gross, class: 1, children: 0, church: 9, extra: 2_900 });
        assert_eq!(pay.net, gross - pay.tax - pay.solidarity - pay.church - pay.pension - pay.jobless - pay.health - pay.care);
        [pay.pension, pay.jobless, pay.health, pay.care]
    };
    assert_eq!((dues(2026, 500_000), dues(2026, 1_000_000)), ([46_500, 6_500, 43_750, 12_000], [78_585, 10_985, 50_859, 13_950]));
    assert_eq!((dues(2027, 500_000), dues(2031, 1_000_000)), ([46_500, 6_500, 43_750, 13_500], [82_305, 11_505, 55_781, 17_213]));
}
#[test]
fn rates() {
    let text = "<gesmes:Envelope><Cube><Cube time='2026-12-30'><Cube currency='USD' rate='1.0432'/><Cube currency=\"JPY\" rate=\"163.06\"/><Cube currency='XXX' rate='5'/><Cube currency='GBP' rate='0'/><Cube currency='CHF' rate='x'/></Cube></Cube>";
    let rates = crate::rates::read(text).unwrap();
    assert_eq!((rates.day.as_str(), rates.list.iter().map(|one| (one.sign, number(&one.rate, 9))).collect::<std::vec::Vec<_>>()), ("2026-12-30", std::vec![("€", "1".into()), ("$", "1,0432".into()), ("¥", "163,06".into())]));
    assert!(["", "<Cube time='2026-12-30'>", "<Cube", "<Cube currency='USD' rate='1'/>", "<html><Cube time='heute'><Cube currency='USD' rate='1'/>"].iter().all(|text| crate::rates::read(text).is_none()));
}
