// SPDX-License-Identifier: GPL-2.0-or-later
//! Brutto und Netto für Angestellte in Deutschland. Die Lohnsteuer folgt Schritt für Schritt dem amtlichen Programmablaufplan des
//! Bundesfinanzministeriums, samt seinen Rundungen. Alle Beträge sind Cent, alle Sätze Hunderttausendstel.
//!
//! Nicht dabei: Sachsen mit seinem eigenen Satz für die Pflege, Private Krankenversicherung, Minijobs und der Übergangsbereich bis 2000 Euro.

/// Alles, was sich jedes Jahr ändert
pub struct Year {
    pub year: i64,
    /// Bis hierhin zahlt niemand Steuern, in Euro.
    free: i64,
    /// Bis wohin die drei weiteren Abschnitte des Tarifs reichen
    zones: [i64; 3],
    /// Beiwerte: erster Abschnitt in Hundertsteln, zweiter in Zehnteln und Hundertsteln, die beiden letzten in Hundertsteln
    first: i64,
    second: (i64, i64),
    top: [i64; 2],
    /// Grenzen für die Steuerklassen V und VI
    steps: [i64; 3],
    solidarity: i64,
    child: i64,
    single_parent: i64,
    /// Bis zu diesem Lohn im Jahr zählen Rente und Arbeitslosigkeit, bis zu jenem Krankheit und Pflege, in Cent.
    pension_cap: i64,
    health_cap: i64,
    pension: i64,
    jobless: i64,
    care: i64,
    care_childless: i64,
    /// Durchschnittlicher Zusatzbeitrag der Krankenkassen, ganz
    pub extra: i64,
    /// Was wirklich abgezogen wird, im Monat: dieselben Grenzen und der Zuschlag für Kinderlose
    due: (i64, i64, i64),
    /// Die Lohnsteuer rechnet noch mit den Werten vom Vorjahr.
    pub early: bool,
}
/// 2027 hat noch keinen endgültigen Ablaufplan. Bis er da ist, gilt für die Lohnsteuer der von 2026 weiter (Schreiben vom 4.12.2026).
/// Die Beiträge haben schon ihre neuen Grenzen.
pub const YEARS: [Year; 2] = [OLD, Year { year: 2027, due: (885_000, 637_500, 900), early: true, ..OLD }];
const OLD: Year = Year { year: 2026, free: 12_348, zones: [17_799, 69_878, 277_825], first: 91_451, second: (1_731, 103_487), top: [1_113_563, 1_947_038], steps: [14_071, 34_939, 222_260],
    solidarity: 20_350, child: 9_756, single_parent: 4_260, pension_cap: 10_140_000, health_cap: 6_975_000, pension: 9_300, jobless: 1_300, care: 1_800, care_childless: 600, extra: 2_900,
    due: (845_000, 581_250, 600), early: false };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Person {
    /// Im Monat
    pub gross: i64,
    /// 1 bis 6
    pub class: u8,
    pub children: u8,
    /// Kirchensteuer in Prozent: 0, 8 oder 9
    pub church: i64,
    /// Zusatzbeitrag der Krankenkasse
    pub extra: i64,
}
/// Abzüge im Monat
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Pay {
    pub net: i64,
    pub tax: i64,
    pub solidarity: i64,
    pub church: i64,
    pub pension: i64,
    pub jobless: i64,
    pub health: i64,
    pub care: i64,
}
const PART: i64 = 100_000;
/// Das Jahr, das am besten passt
pub fn year(number: i64) -> &'static Year {
    &YEARS[(number - 2026).clamp(0, 1) as usize]
}

/// UPTAB26: Steuer nach dem Grundtarif in ganzen Euro
fn tariff(year: &Year, income: i64) -> i64 {
    let [low, middle, high] = year.zones;
    if income <= year.free {
        0
    } else if income <= low {
        // Y in Millionsteln, der Beiwert in Hundertsteln
        let part = i128::from((income - year.free) * 100);
        ((part * i128::from(year.first) + 140_000 * 1_000_000) * part / 100_000_000_000_000) as i64
    } else if income <= middle {
        let part = i128::from((income - low) * 100);
        // ((Y × 173,1 + 2397) × Y + 1034,87)
        (((part * i128::from(year.second.0) + 23_970 * 1_000_000) * part * 10 + i128::from(year.second.1) * 1_000_000_000_000) / 100_000_000_000_000) as i64
    } else if income <= high {
        (42 * income - year.top[0]) / 100
    } else {
        (45 * income - year.top[1]) / 100
    }
}
/// MST5_6 und UP5_6
fn doubled(year: &Year, income: i64) -> i64 {
    let part = |income: i64| (2 * (tariff(year, income * 5 / 4) - tariff(year, income * 3 / 4))).max(income * 14 / 100);
    let [low, middle, high] = year.steps;
    if income > high {
        part(middle) + (high - middle) * 42 / 100 + (income - high) * 45 / 100
    } else if income > middle {
        part(middle) + (income - middle) * 42 / 100
    } else if income > low {
        part(income).min(part(low) + (income - low) * 42 / 100)
    } else {
        part(income)
    }
}
/// Aufgerundet auf ganze Euro
fn up(cents: i64) -> i64 {
    (cents + 99) / 100 * 100
}
pub fn pay(year: &Year, person: &Person) -> Pay {
    let gross = person.gross.clamp(0, 1_000_000_000);
    let children = i64::from(person.children);
    let care_with = |childless: i64| year.care + if children == 0 { childless } else { -250 * (children.min(5) - 1) };
    let yearly = gross * 12;
    let (pension_base, health_base) = (yearly.min(year.pension_cap), yearly.min(year.health_cap));
    // UPEVP: Was für die Vorsorge abgeht. Bei der Krankenkasse zählt der Satz ohne Krankengeld.
    let pension = pension_base * year.pension / PART;
    let health = health_base * (7_000 + person.extra / 2 + care_with(year.care_childless)) / PART;
    let mut provision = up(health + pension);
    if person.class != 6 {
        let least = (pension_base * year.jobless / PART + health).min(190_000);
        provision = provision.max(up(pension + least));
    }
    // MZTABFB: Arbeitnehmer-Pauschbetrag, Sonderausgaben und Entlastung für Alleinerziehende
    let free = if person.class == 6 { 0 } else { up(yearly).min(123_000) + 3_600 } + if person.class == 2 { year.single_parent * 100 } else { 0 };
    let tax_with = |more: i64| {
        let income = (yearly - free - more - provision).max(0) / 100;
        match person.class {
            3 => 2 * tariff(year, income / 2),
            5 | 6 => doubled(year, income),
            _ => tariff(year, income),
        }
    };
    let tax = tax_with(0);
    // Kinder senken nur den Solidaritätszuschlag und die Kirchensteuer. Das Kindergeld gibt es stattdessen.
    let child = match person.class { 3 => year.child, 5 | 6 => 0, _ => year.child / 2 };
    let base = if children > 0 { tax_with(children * child * 100) } else { tax };
    let limit = year.solidarity * if person.class == 3 { 2 } else { 1 };
    let solidarity = if base > limit { (base * 55 / 10).min((base - limit) * 119 / 10) / 12 } else { 0 };
    // Beiträge werden kaufmännisch gerundet.
    let share = |base: i64, rate: i64| (base * rate + PART / 2) / PART;
    let (pension_month, health_month) = (gross.min(year.due.0), gross.min(year.due.1));
    let mut out = Pay { net: 0, tax: tax * 100 / 12, solidarity, church: base * 100 / 12 * person.church / 100, pension: share(pension_month, year.pension), jobless: share(pension_month, year.jobless),
        health: share(health_month, 7_300 + person.extra / 2), care: share(health_month, care_with(year.due.2)) };
    out.net = gross - out.tax - out.solidarity - out.church - out.pension - out.jobless - out.health - out.care;
    out
}
