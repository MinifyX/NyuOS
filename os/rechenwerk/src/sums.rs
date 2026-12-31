// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest eine Rechnung und rechnet sie aus. Punkt geht vor Strich, Hoch davor, und ein fehlendes Malzeichen denkt er sich dazu: 2π, 3(4+1).
//! Prozent zählt wie auf dem Taschenrechner: 149 − 19 % zieht 19 % von 149 ab. Klammern am Ende dürfen fehlen.
use crate::{big::Big, roots, Ratio};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trouble {
    /// Da kommt noch etwas.
    Open,
    /// Das ist keine Rechnung.
    Unclear,
    Zero,
    /// Dafür gibt es kein Ergebnis, etwa die Wurzel aus −1.
    Never,
    Large,
}
impl Trouble {
    pub fn text(self) -> &'static str {
        match self {
            Trouble::Open => "Da fehlt noch etwas",
            Trouble::Unclear => "Das ist keine Rechnung",
            Trouble::Zero => "Durch null geht nicht",
            Trouble::Never => "Dafür gibt es kein Ergebnis",
            Trouble::Large => "Das wird zu groß",
        }
    }
}
/// Was außer der Rechnung selbst noch gilt
#[derive(Clone, Copy, Default)]
pub struct World<'a> {
    /// Winkel im Bogenmaß statt in Grad
    pub radians: bool,
    pub names: &'a [(char, Ratio)],
    /// Beginnt die Rechnung mit diesem Text, steht er für diesen genauen Wert. So bleibt 1 ÷ 3 × 3 genau 1.
    pub start: Option<(&'a str, &'a Ratio)>,
    /// Für Kurven: kurze Zahlen, dafür schnell
    pub coarse: bool,
}
/// So viele Klammern ineinander, jede braucht Platz auf dem Stapel.
const DEEP: u32 = 60;
const NAMES: [&str; 8] = ["sin", "cos", "tan", "log", "ln", "wurzel", "sqrt", "√"];

struct Reader<'a> {
    whole: &'a str,
    rest: &'a str,
    deep: u32,
    world: World<'a>,
}
impl Reader<'_> {
    fn next(&mut self) -> Option<char> {
        self.rest = self.rest.trim_start_matches([' ', '\u{a0}']);
        self.rest.chars().next()
    }
    fn eat(&mut self, all: &[char]) -> Option<char> {
        let found = self.next().filter(|c| all.contains(c))?;
        self.rest = &self.rest[found.len_utf8()..];
        Some(found)
    }
    fn short(&self, value: Ratio) -> Ratio {
        if self.world.coarse && value.under.bits() > 80 { value.rounded(18) } else { value }
    }
    fn sum(&mut self) -> Result<Ratio, Trouble> {
        let mut value = self.product()?.0;
        while let Some(sign) = self.eat(&['+', '-', '−', '–']) {
            let (part, percent) = self.product()?;
            let part = if percent { value.mul(&part)? } else { part };
            value = if sign == '+' { value.add(&part)? } else { value.sub(&part)? };
        }
        Ok(self.short(value))
    }
    /// `true`: Es war nur eine Zahl mit Prozentzeichen.
    fn product(&mut self) -> Result<(Ratio, bool), Trouble> {
        let (mut value, mut percent) = self.signed()?;
        loop {
            let sign = self.eat(&['×', '*', '·', '÷', '/', ':']);
            // Zwei Zahlen hintereinander sind ein Versehen.
            if sign.is_none() && !self.next().is_some_and(|c| c == '(' || c == 'π' || c == '√' || c.is_alphabetic()) {
                return Ok((value, percent));
            }
            let part = self.signed()?.0;
            value = if matches!(sign, Some('÷' | '/' | ':')) { value.div(&part)? } else { value.mul(&part)? };
            value = self.short(value);
            percent = false;
        }
    }
    fn signed(&mut self) -> Result<(Ratio, bool), Trouble> {
        let mut minus = false;
        while let Some(sign) = self.eat(&['-', '−', '–', '+']) {
            minus ^= sign != '+';
        }
        let (mut value, percent) = self.part()?;
        if self.eat(&['^']).is_some() {
            self.enter()?;
            let by = self.signed()?.0;
            self.deep -= 1;
            value = roots::power(&value, &by)?;
        }
        Ok((if minus { value.negated() } else { value }, percent))
    }
    fn part(&mut self) -> Result<(Ratio, bool), Trouble> {
        let (mut value, mut percent) = (self.value()?, false);
        while let Some(sign) = self.eat(&['%', '²', '³', '!']) {
            value = match sign {
                '%' => value.div(&Ratio::from(100))?,
                '²' => value.power(2)?,
                '³' => value.power(3)?,
                _ => factorial(&value)?,
            };
            percent = sign == '%';
        }
        Ok((value, percent))
    }
    fn enter(&mut self) -> Result<(), Trouble> {
        self.deep += 1;
        if self.deep > DEEP { Err(Trouble::Large) } else { Ok(()) }
    }
    fn value(&mut self) -> Result<Ratio, Trouble> {
        let first = self.next().ok_or(Trouble::Open)?;
        if self.eat(&['(']).is_some() {
            self.enter()?;
            let value = self.sum()?;
            self.deep -= 1;
            return if self.eat(&[')']).is_some() || self.next().is_none() { Ok(value) } else { Err(Trouble::Unclear) };
        }
        if first.is_ascii_digit() || first == ',' || first == '.' {
            return self.number();
        }
        if let Some(name) = NAMES.into_iter().find(|name| self.rest.starts_with(name)) {
            self.rest = &self.rest[name.len()..];
            self.enter()?;
            // Ohne Klammer gilt sie für das Nächste: √2 × 3.
            let value = if self.next() == Some('(') { self.value()? } else { self.part()?.0 };
            self.deep -= 1;
            let degrees = !self.world.radians;
            let value = match name {
                "sin" => roots::sin(&value, degrees),
                "cos" => roots::cos(&value, degrees),
                "tan" => roots::tan(&value, degrees),
                "log" => roots::log(&value),
                "ln" => roots::ln(&value),
                _ => roots::root(&value),
            }?;
            return Ok(self.short(value));
        }
        self.rest = &self.rest[first.len_utf8()..];
        if self.rest.strip_prefix('i').is_some() && first == 'p' {
            self.rest = &self.rest[1..];
            return roots::pi();
        }
        match first {
            'π' => roots::pi(),
            _ if self.world.names.iter().any(|one| one.0 == first) => Ok(self.world.names.iter().find(|one| one.0 == first).ok_or(Trouble::Unclear)?.1.clone()),
            'e' => roots::exp(&Ratio::from(1)),
            _ => Err(Trouble::Unclear),
        }
    }
    fn number(&mut self) -> Result<Ratio, Trouble> {
        let at_start = self.rest.len() == self.whole.len();
        let end = self.rest.find(|c: char| !c.is_ascii_digit() && c != ',' && c != '.').unwrap_or(self.rest.len());
        let (digits, rest) = self.rest.split_at(end);
        self.rest = rest;
        if let Some((_, value)) = self.world.start.filter(|start| at_start && start.0 == digits) {
            return Ok(value.clone());
        }
        // Ein Komma allein ist angefangen, aber noch keine Zahl.
        if digits.len() == 1 && !digits.as_bytes()[0].is_ascii_digit() {
            return Err(Trouble::Open);
        }
        Ratio::read(&digits.replace(',', ".")).ok_or(Trouble::Unclear)
    }
}
fn factorial(value: &Ratio) -> Result<Ratio, Trouble> {
    let count = value.whole().filter(|count| *count >= 0).ok_or(Trouble::Never)?;
    if count > 1000 {
        return Err(Trouble::Large);
    }
    Ratio::new(false, (2..=count as u32).fold(Big::one(), |product, by| product.times(by)), Big::one())
}
pub fn solve(text: &str, world: World) -> Result<Ratio, Trouble> {
    let text = text.trim();
    let mut reader = Reader { whole: text, rest: text, deep: 0, world };
    let value = reader.sum()?;
    if reader.next().is_some() { Err(Trouble::Unclear) } else { Ok(value) }
}

/// Rechnen mit ganzen Zahlen in 64 Bits. Läuft etwas über, fallen die oberen Bits weg, wie im Prozessor.
struct Bits<'a> {
    rest: &'a str,
    base: u32,
    deep: u32,
}
/// Von schwach nach stark
const STEPS: [&[&str]; 6] = [&["OR"], &["XOR"], &["AND"], &["<<", ">>"], &["+", "-", "−"], &["×", "÷", "*", "/", "MOD"]];
impl Bits<'_> {
    fn eat(&mut self, all: &[&'static str]) -> Option<&'static str> {
        self.rest = self.rest.trim_start_matches(' ');
        let found = all.iter().find(|word| self.rest.starts_with(**word))?;
        self.rest = &self.rest[found.len()..];
        Some(found)
    }
    fn step(&mut self, at: usize) -> Result<i64, Trouble> {
        if at == STEPS.len() {
            return self.value();
        }
        let mut value = self.step(at + 1)?;
        while let Some(sign) = self.eat(STEPS[at]) {
            let other = self.step(at + 1)?;
            let shift = u32::try_from(other).ok().filter(|by| *by < 64);
            value = match sign {
                "OR" => value | other,
                "XOR" => value ^ other,
                "AND" => value & other,
                "<<" => shift.map_or(0, |by| value << by),
                ">>" => shift.map_or(if value < 0 { -1 } else { 0 }, |by| value >> by),
                "+" => value.wrapping_add(other),
                "-" | "−" => value.wrapping_sub(other),
                "×" | "*" => value.wrapping_mul(other),
                _ if other == 0 => return Err(Trouble::Zero),
                "MOD" => value.wrapping_rem(other),
                _ => value.wrapping_div(other),
            };
        }
        Ok(value)
    }
    fn value(&mut self) -> Result<i64, Trouble> {
        self.deep += 1;
        if self.deep > DEEP {
            return Err(Trouble::Large);
        }
        let value = match self.eat(&["NOT", "-", "−", "("]) {
            Some("NOT") => !self.value()?,
            Some("(") => {
                let value = self.step(0)?;
                if self.eat(&[")"]).is_none() && !self.rest.is_empty() {
                    return Err(Trouble::Unclear);
                }
                value
            }
            Some(_) => self.value()?.wrapping_neg(),
            None => {
                let end = self.rest.find(|c: char| !c.is_digit(self.base)).unwrap_or(self.rest.len());
                if end == 0 {
                    return Err(if self.rest.is_empty() { Trouble::Open } else { Trouble::Unclear });
                }
                let (digits, rest) = self.rest.split_at(end);
                self.rest = rest;
                u64::from_str_radix(digits, self.base).map_err(|_| Trouble::Large)? as i64
            }
        };
        self.deep -= 1;
        Ok(value)
    }
}
/// Rechnet für Programmierer: AND, OR, XOR, NOT, << und >>, Zahlen zur Basis `base`.
pub fn bits(text: &str, base: u32) -> Result<i64, Trouble> {
    let mut reader = Bits { rest: text.trim(), base, deep: 0 };
    let value = reader.step(0)?;
    if reader.rest.trim().is_empty() { Ok(value) } else { Err(Trouble::Unclear) }
}
