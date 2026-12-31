// SPDX-License-Identifier: GPL-2.0-or-later
//! Wurzel, Winkel, Logarithmus und Potenzen. Gerechnet wird mit ganzen Zahlen, die für Vielfache von 2^-`FINE` stehen, herauskommen Brüche mit
//! `PLACES` Stellen hinter dem Komma. So ist der Sinus von 30° genau 0,5.
use crate::{big::Big, Ratio, Trouble};

const FINE: usize = 256;
/// Weniger, als in `FINE` und in π steckt. So verschwinden die letzten krummen Stellen, und der Sinus von 100π ist null.
const PLACES: u32 = 40;

/// Eine Zahl mit Vorzeichen in Vielfachen von 2^-`FINE`
#[derive(Clone)]
struct Fine(bool, Big);
impl Fine {
    fn one() -> Self {
        Fine(false, Big::one().left(FINE))
    }
    fn of(value: &Ratio) -> Self {
        Fine(value.minus, value.over.left(FINE).divide(&value.under).map_or(Big::ZERO, |parts| parts.0))
    }
    fn ratio(self) -> Result<Ratio, Trouble> {
        Ok(Ratio::new(self.0, self.1, Big::one().left(FINE))?.rounded(PLACES))
    }
    fn add(&self, other: &Self) -> Self {
        if self.0 == other.0 {
            Fine(self.0, self.1.add(&other.1))
        } else if self.1 >= other.1 {
            Fine(self.0, self.1.sub(&other.1))
        } else {
            Fine(other.0, other.1.sub(&self.1))
        }
    }
    fn mul(&self, other: &Self) -> Self {
        Fine(self.0 != other.0, self.1.mul(&other.1).right(FINE))
    }
    fn split(&self, by: u32) -> Self {
        Fine(self.0, self.1.split(by).0)
    }
}
/// π und ln 2 in Vielfachen von 2^-`FINE`, die größte Stelle zuerst. Ob sie stimmen, rechnet der Test nach.
const PI: [u32; 9] = [3, 0x243f_6a88, 0x85a3_08d3, 0x1319_8a2e, 0x0370_7344, 0xa409_3822, 0x299f_31d0, 0x082e_fa98, 0xec4e_6c89];
const HALF: [u32; 8] = [0xb172_17f7, 0xd1cf_79ab, 0xc9e3_b398, 0x03f2_f6af, 0x40f3_4326, 0x7298_b62d, 0x8a0d_175b, 0x8baa_fa2b];
fn pi_fine() -> Big {
    Big::of(&PI)
}
fn half() -> Big {
    Big::of(&HALF)
}
#[cfg(test)]
pub fn constants() -> bool {
    // Nach Machin: π = 16 arctan(1/5) − 4 arctan(1/239), und ln 2 = 2 artanh(1/3)
    let series = |start: u32, by: u32, swings: bool| {
        let (mut term, mut sum, mut minus, mut at) = (Big::one().left(FINE + 32).split(start).0, Big::ZERO, Big::ZERO, 1);
        while !term.is_zero() {
            let part = term.split(at).0;
            if at % 4 == 1 || !swings { sum = sum.add(&part) } else { minus = minus.add(&part) }
            term = term.split(by).0;
            at += 2;
        }
        sum.sub(&minus)
    };
    series(5, 25, true).left(4).sub(&series(239, 239 * 239, true).left(2)).right(32) == pi_fine() && series(3, 9, false).left(1).right(32) == half()
}
pub fn pi() -> Result<Ratio, Trouble> {
    Ok(Ratio::new(false, pi_fine(), Big::one().left(FINE))?.rounded(PLACES + 20))
}
/// e hoch `value`, das klein sein muss
fn grown(value: &Fine) -> Fine {
    // Erst durch 256 teilen, dann ist die Reihe kurz. Danach achtmal quadrieren.
    let small = Fine(value.0, value.1.right(8));
    let (mut sum, mut term) = (Fine::one(), Fine::one());
    for at in 1.. {
        term = term.mul(&small).split(at);
        if term.1.is_zero() {
            break;
        }
        sum = sum.add(&term);
    }
    for _ in 0..8 {
        sum = sum.mul(&sum);
    }
    sum
}
pub fn exp(value: &Ratio) -> Result<Ratio, Trouble> {
    if value.size() > Ratio::from(6000) {
        return Err(Trouble::Large);
    }
    // e^x = 2^n · e^r mit kleinem r. Für große Ergebnisse fehlen r sonst Stellen, darum rechnet der ganze Teil getrennt.
    let (ln, fine) = (half(), Fine::of(value));
    let times = fine.1.divide(&ln).map_or(Big::ZERO, |parts| parts.0);
    let rest = Fine(value.minus, fine.1.sub(&times.mul(&ln)));
    let times = times.small().unwrap_or(0) as i64;
    grown(&rest).ratio()?.mul(&Ratio::from(2).power(if value.minus { -times } else { times })?)
}
fn ln_fine(value: &Ratio) -> Result<Fine, Trouble> {
    if value.minus || value.is_zero() {
        return Err(Trouble::Never);
    }
    // Auf 0,7 bis 1,4 bringen, dann wird jeder Schritt der Reihe mindestens dreißigmal kleiner.
    let mut power = value.over.bits() as i64 - value.under.bits() as i64;
    let mut near = value.div(&Ratio::from(2).power(power)?)?;
    if near > Ratio::of(7, 5)? {
        near = near.div(&Ratio::from(2))?;
        power += 1;
    } else if near < Ratio::of(7, 10)? {
        near = near.mul(&Ratio::from(2))?;
        power -= 1;
    }
    let one = Ratio::from(1);
    let base = Fine::of(&near.sub(&one)?.div(&near.add(&one)?)?);
    let square = base.mul(&base);
    let (mut term, mut sum, mut at) = (base, Fine(false, Big::ZERO), 1);
    while !term.1.is_zero() {
        sum = sum.add(&term.split(at));
        term = term.mul(&square);
        at += 2;
    }
    Ok(Fine(sum.0, sum.1.left(1)).add(&Fine(power < 0, half().times(power.unsigned_abs() as u32))))
}
pub fn ln(value: &Ratio) -> Result<Ratio, Trouble> {
    ln_fine(value)?.ratio()
}
pub fn log(value: &Ratio) -> Result<Ratio, Trouble> {
    let (over, under) = (ln_fine(value)?, ln_fine(&Ratio::from(10))?);
    Fine(over.0, over.1.left(FINE).divide(&under.1).map_or(Big::ZERO, |parts| parts.0)).ratio()
}
pub fn root(value: &Ratio) -> Result<Ratio, Trouble> {
    if value.minus {
        return Err(Trouble::Never);
    }
    let (over, under) = (value.over.root(), value.under.root());
    if over.mul(&over) == value.over && under.mul(&under) == value.under {
        return Ratio::new(false, over, under);
    }
    let fine = value.over.left(2 * FINE).divide(&value.under).map_or(Big::ZERO, |parts| parts.0);
    Fine(false, fine.root()).ratio()
}
/// Sinus und Kosinus von `value` in Grad oder im Bogenmaß
fn turned(value: &Ratio, degrees: bool) -> Result<(Fine, Fine), Trouble> {
    let quarter = pi_fine().right(1);
    // Welches Viertel des Kreises, und wie weit darin. In Grad geht das ganz genau.
    let (count, rest) = if degrees {
        let turns = value.size().div(&Ratio::from(90))?;
        let count = turns.floor();
        let rest = turns.sub(&Ratio::new(false, count.clone(), Big::one())?)?;
        (count, Fine::of(&rest).mul(&Fine(false, quarter)).1)
    } else {
        if value.over.bits() > value.under.bits() + 100 {
            return Err(Trouble::Large);
        }
        Fine::of(value).1.divide(&quarter).ok_or(Trouble::Zero)?
    };
    let rest = Fine(false, rest);
    let square = rest.mul(&rest);
    let series = |start: Fine, first: u32| {
        let (mut sum, mut term, mut at) = (start.clone(), start, first);
        while !term.1.is_zero() {
            term = term.mul(&square).split(at * (at + 1));
            term.0 = !term.0;
            sum = sum.add(&term);
            at += 2;
        }
        sum
    };
    let (sine, cosine) = (series(rest.clone(), 2), series(Fine::one(), 1));
    let turn = |value: Fine| Fine(!value.0, value.1);
    let (sine, cosine) = match count.low() & 3 {
        0 => (sine, cosine),
        1 => (cosine, turn(sine)),
        2 => (turn(sine), turn(cosine)),
        _ => (turn(cosine), sine),
    };
    Ok((if value.minus { turn(sine) } else { sine }, cosine))
}
pub fn sin(value: &Ratio, degrees: bool) -> Result<Ratio, Trouble> {
    turned(value, degrees)?.0.ratio()
}
pub fn cos(value: &Ratio, degrees: bool) -> Result<Ratio, Trouble> {
    turned(value, degrees)?.1.ratio()
}
pub fn tan(value: &Ratio, degrees: bool) -> Result<Ratio, Trouble> {
    let (sine, cosine) = turned(value, degrees)?;
    // Bei 90° ist der Kosinus genau null.
    if cosine.clone().ratio()?.is_zero() {
        return Err(Trouble::Never);
    }
    Fine(sine.0 != cosine.0, sine.1.left(FINE).divide(&cosine.1).ok_or(Trouble::Never)?.0).ratio()
}
/// Hoch, auch mit krummen Zahlen. Bei negativen Zahlen gehen nur ganze Hochzahlen und ungerade Wurzeln.
pub fn power(base: &Ratio, by: &Ratio) -> Result<Ratio, Trouble> {
    if base.is_zero() {
        return if by.minus { Err(Trouble::Zero) } else { Ok(Ratio::from(i64::from(by.is_zero()))) };
    }
    if by.is_whole() {
        return base.power(by.whole().ok_or(Trouble::Large)?);
    }
    if base.minus {
        if !by.under.is_odd() {
            return Err(Trouble::Never);
        }
        let value = power(&base.size(), by)?;
        return Ok(if by.over.is_odd() { value.negated() } else { value });
    }
    // Geht die Wurzel auf, ist auch das Ergebnis genau: 8^(1/3) = 2.
    let guess = exp(&ln(base)?.mul(by)?)?;
    if let Some(count) = by.under.small().filter(|&count| count <= 64) {
        let near = guess.rounded(12);
        let (over, under) = (i64::try_from(by.over.small().unwrap_or(u128::MAX)).unwrap_or(i64::MAX), count as i64);
        if over <= 64 && near.power(under).ok() == base.power(if by.minus { -over } else { over }).ok() {
            return Ok(near);
        }
    }
    Ok(guess)
}
