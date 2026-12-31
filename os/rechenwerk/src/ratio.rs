// SPDX-License-Identifier: GPL-2.0-or-later
//! Brüche mit Vorzeichen, immer gekürzt
use crate::{big::Big, Trouble};
use core::cmp::Ordering;

/// Größer wird keine Zahl. 1000! hat rund 8500 Bits, und danach dauert Kürzen zu lange.
const MOST: usize = 20_000;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Ratio {
    pub minus: bool,
    pub over: Big,
    pub under: Big,
}
impl From<i64> for Ratio {
    fn from(value: i64) -> Self {
        Ratio { minus: value < 0, over: Big::from(u128::from(value.unsigned_abs())), under: Big::one() }
    }
}
impl PartialOrd for Ratio {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Ratio {
    fn cmp(&self, other: &Self) -> Ordering {
        let by_size = || self.over.mul(&other.under).cmp(&other.over.mul(&self.under));
        match (self.minus, other.minus) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (false, false) => by_size(),
            (true, true) => by_size().reverse(),
        }
    }
}
impl Ratio {
    pub fn new(minus: bool, over: Big, under: Big) -> Result<Self, Trouble> {
        if under.is_zero() {
            return Err(Trouble::Zero);
        }
        let (mut over, mut under) = (over, under);
        if !under.is_one() {
            let shared = over.shared(&under);
            if !shared.is_one() {
                (over, under) = (over.divide(&shared).ok_or(Trouble::Zero)?.0, under.divide(&shared).ok_or(Trouble::Zero)?.0);
            }
        }
        if over.bits().max(under.bits()) > MOST {
            return Err(Trouble::Large);
        }
        Ok(Ratio { minus: minus && !over.is_zero(), over, under })
    }
    pub fn zero() -> Self {
        Self::from(0)
    }
    pub fn of(over: i64, under: i64) -> Result<Self, Trouble> {
        Self::new((over < 0) != (under < 0), Big::from(u128::from(over.unsigned_abs())), Big::from(u128::from(under.unsigned_abs())))
    }
    /// Eine Zahl wie „12.5“ oder „1.5e-3“, immer mit Punkt
    pub fn read(text: &str) -> Option<Self> {
        let (text, minus) = text.strip_prefix('-').map_or((text, false), |rest| (rest, true));
        let (digits, power) = text.split_once(['e', 'E']).map_or(Some((text, 0)), |(digits, power)| Some((digits, power.parse::<i32>().ok()?)))?;
        let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
        if whole.is_empty() && part.is_empty() || digits.len() > 4000 {
            return None;
        }
        let over = Big::read(whole, 10)?.mul(&Big::ten(part.len() as u32)).add(&Big::read(part, 10)?);
        let power = power.checked_sub(part.len() as i32).filter(|power| power.unsigned_abs() < 6000)?;
        let ten = Big::ten(power.unsigned_abs());
        if power < 0 { Self::new(minus, over, ten) } else { Self::new(minus, over.mul(&ten), Big::one()) }.ok()
    }
    pub fn is_zero(&self) -> bool {
        self.over.is_zero()
    }
    pub fn is_minus(&self) -> bool {
        self.minus
    }
    pub fn is_whole(&self) -> bool {
        self.under.is_one()
    }
    pub fn whole(&self) -> Option<i64> {
        let size = i64::try_from(self.over.small().filter(|_| self.is_whole())?).ok()?;
        Some(if self.minus { -size } else { size })
    }
    pub fn negated(&self) -> Self {
        Ratio { minus: !self.minus && !self.is_zero(), ..self.clone() }
    }
    pub fn size(&self) -> Self {
        Ratio { minus: false, ..self.clone() }
    }
    pub fn add(&self, other: &Self) -> Result<Self, Trouble> {
        let (a, b) = if self.under == other.under { (self.over.clone(), other.over.clone()) } else { (self.over.mul(&other.under), other.over.mul(&self.under)) };
        let under = if self.under == other.under { self.under.clone() } else { self.under.mul(&other.under) };
        if self.minus == other.minus {
            Self::new(self.minus, a.add(&b), under)
        } else if a >= b {
            Self::new(self.minus, a.sub(&b), under)
        } else {
            Self::new(other.minus, b.sub(&a), under)
        }
    }
    pub fn sub(&self, other: &Self) -> Result<Self, Trouble> {
        self.add(&other.negated())
    }
    pub fn mul(&self, other: &Self) -> Result<Self, Trouble> {
        Self::new(self.minus != other.minus, self.over.mul(&other.over), self.under.mul(&other.under))
    }
    pub fn div(&self, other: &Self) -> Result<Self, Trouble> {
        Self::new(self.minus != other.minus, self.over.mul(&other.under), self.under.mul(&other.over))
    }
    pub fn power(&self, by: i64) -> Result<Self, Trouble> {
        let count = u32::try_from(by.unsigned_abs()).map_err(|_| Trouble::Large)?;
        // Erst abschätzen, dann rechnen. Null und Eins bleiben immer klein.
        let bits = self.over.bits().max(self.under.bits());
        if bits > 1 && (bits - 1).saturating_mul(count as usize) > MOST {
            return Err(Trouble::Large);
        }
        let (over, under) = (self.over.power(count), self.under.power(count));
        let minus = self.minus && count & 1 != 0;
        if by < 0 { Self::new(minus, under, over) } else { Self::new(minus, over, under) }
    }
    /// So oft passt eins hinein, dazu ob es genau aufgeht. Abgerundet wird zur Null hin.
    pub fn floor(&self) -> Big {
        self.over.divide(&self.under).map_or(Big::ZERO, |parts| parts.0)
    }
    /// Gerundet auf so viele Stellen hinter dem Komma. Die Hälfte geht weg von der Null.
    pub fn rounded(&self, places: u32) -> Self {
        let ten = Big::ten(places);
        let twice = self.over.mul(&ten).left(1).add(&self.under);
        let whole = twice.divide(&self.under.left(1)).map_or(Big::ZERO, |parts| parts.0);
        Self::new(self.minus, whole, ten).unwrap_or_else(|_| self.clone())
    }
    /// Auf ganze Punkte gerundet, für Zeichnungen. Zu Großes gibt es nicht.
    pub fn near(&self) -> Option<i64> {
        self.rounded(0).whole()
    }
}
