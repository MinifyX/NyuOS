// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Rechenvorschriften in der Datei, meist für Verläufe und Sonderfarben
use crate::{file::File, math::*, object::{Dict, Lexer, Object}};
use alloc::{vec, vec::Vec};

pub enum Function {
    /// Eine Tabelle, dazwischen wird gemischt.
    Table { domain: Vec<f32>, range: Vec<f32>, sizes: Vec<usize>, encode: Vec<f32>, decode: Vec<f32>, values: Vec<f32> },
    Power { domain: Vec<f32>, from: Vec<f32>, to: Vec<f32>, power: f32 },
    Joined { domain: Vec<f32>, parts: Vec<Function>, bounds: Vec<f32>, encode: Vec<f32> },
    Program { domain: Vec<f32>, range: Vec<f32>, code: Vec<Op> },
    /// Jede liefert einen Wert.
    Each(Vec<Function>),
}
pub enum Op {
    Number(f32),
    Do(&'static str),
    If(Vec<Op>),
    Either(Vec<Op>, Vec<Op>),
}
const WORDS: [&str; 39] = ["abs", "add", "atan", "ceiling", "cos", "cvi", "cvr", "div", "exp", "floor", "idiv", "ln", "log", "mod", "mul", "neg", "round", "sin", "sqrt", "sub", "truncate", "and", "bitshift",
    "eq", "false", "ge", "gt", "le", "lt", "ne", "not", "or", "true", "xor", "copy", "dup", "exch", "index", "pop"];

fn clamp(value: f32, bounds: &[f32], at: usize) -> f32 {
    match bounds.get(2 * at..2 * at + 2) {
        Some(&[low, high]) => value.max(low).min(high),
        _ => value,
    }
}
impl Function {
    pub fn load(file: &File, object: &Object, deep: u32) -> Option<Function> {
        if deep > 6 {
            return None;
        }
        let object = file.get(object);
        if let Object::List(all) = &object {
            return Some(Function::Each(all.iter().take(32).map(|one| Function::load(file, one, deep + 1)).collect::<Option<_>>()?));
        }
        let dict: &Dict = object.dict()?;
        let numbers = |name| file.numbers_of(dict, name);
        let domain = numbers("Domain");
        Some(match file.of(dict, "FunctionType").whole()? {
            0 => {
                let Object::Stream(stream) = &object else { return None };
                let (range, sizes) = (numbers("Range"), numbers("Size").iter().map(|&size| size.max(1.0) as usize).collect::<Vec<_>>());
                let (bits, outs) = (file.of(dict, "BitsPerSample").whole()?.clamp(1, 32) as usize, range.len() / 2);
                let count = sizes.iter().try_fold(outs, |all, &size| all.checked_mul(size)).filter(|&count| count <= 1 << 22)?;
                if sizes.is_empty() || sizes.len() > 6 || sizes.len() > domain.len() / 2 {
                    return None;
                }
                let data = file.content(stream).0;
                let mut at = 0;
                let most = ((1u64 << bits) - 1) as f32;
                let values = (0..count).map(|_| {
                    let value = (at..at + bits).fold(0u64, |all, bit| all << 1 | u64::from(data.get(bit / 8).is_some_and(|byte| byte >> (7 - bit % 8) & 1 != 0)));
                    at += bits;
                    value as f32 / most
                }).collect();
                let or = |all: Vec<f32>, usual: Vec<f32>| if all.len() >= usual.len() { all } else { usual };
                let encode = or(numbers("Encode"), sizes.iter().flat_map(|&size| [0.0, size as f32 - 1.0]).collect());
                Function::Table { encode, decode: or(numbers("Decode"), range.clone()), domain, range, sizes, values }
            }
            2 => {
                let or = |all: Vec<f32>, usual: f32| if all.is_empty() { vec![usual] } else { all };
                Function::Power { domain, from: or(numbers("C0"), 0.0), to: or(numbers("C1"), 1.0), power: file.of(dict, "N").number().unwrap_or(1.0) }
            }
            3 => {
                let parts = file.of(dict, "Functions").list()?.iter().map(|one| Function::load(file, one, deep + 1)).collect::<Option<Vec<_>>>()?;
                let (bounds, encode) = (numbers("Bounds"), numbers("Encode"));
                if parts.is_empty() || domain.len() < 2 || bounds.len() + 1 < parts.len() || encode.len() < 2 * parts.len() {
                    return None;
                }
                Function::Joined { domain, parts, bounds, encode }
            }
            4 => {
                let Object::Stream(stream) = &object else { return None };
                let data = file.content(stream).0;
                let mut lexer = Lexer::new(&data, 0);
                while lexer.next_plain()? != Object::Word("{".into()) {}
                Function::Program { domain, range: numbers("Range"), code: program(&mut lexer, 0)? }
            }
            _ => return None,
        })
    }
    pub fn at(&self, input: &[f32]) -> Vec<f32> {
        match self {
            Function::Each(all) => all.iter().map(|one| one.at(input).first().copied().unwrap_or(0.0)).collect(),
            Function::Power { domain, from, to, power } => {
                let share = pow(clamp(input.first().copied().unwrap_or(0.0), domain, 0), *power);
                from.iter().zip(to).map(|(from, to)| from + share * (to - from)).collect()
            }
            Function::Joined { domain, parts, bounds, encode } => {
                let x = clamp(input.first().copied().unwrap_or(0.0), domain, 0);
                let at = bounds[..parts.len() - 1].iter().take_while(|&&bound| x >= bound).count();
                let low = if at == 0 { domain[0] } else { bounds[at - 1] };
                let high = if at + 1 == parts.len() { domain[1] } else { bounds[at] };
                let share = if high > low { (x - low) / (high - low) } else { 0.0 };
                parts[at].at(&[encode[2 * at] + share * (encode[2 * at + 1] - encode[2 * at])])
            }
            Function::Table { domain, range, sizes, encode, decode, values } => {
                let outs = range.len() / 2;
                // Zu jeder Richtung die Stelle davor und wie weit es zur nächsten ist
                let places: Vec<(usize, f32)> = sizes.iter().enumerate().map(|(i, &size)| {
                    let (low, high) = (domain[2 * i], domain[2 * i + 1]);
                    let x = clamp(input.get(i).copied().unwrap_or(0.0), domain, i);
                    let share = if high > low { (x - low) / (high - low) } else { 0.0 };
                    let at = (encode[2 * i] + share * (encode[2 * i + 1] - encode[2 * i])).clamp(0.0, size as f32 - 1.0);
                    let first = (at as usize).min(size.saturating_sub(2));
                    (first, at - first as f32)
                }).collect();
                let mut out = vec![0.0; outs];
                for corner in 0..1usize << sizes.len() {
                    let (mut weight, mut at, mut step) = (1.0, 0, 1);
                    for (i, &(first, far)) in places.iter().enumerate() {
                        let up = corner >> i & 1;
                        weight *= if up == 1 { far } else { 1.0 - far };
                        at += (first + up).min(sizes[i] - 1) * step;
                        step *= sizes[i];
                    }
                    if weight > 0.0 {
                        out.iter_mut().enumerate().for_each(|(j, to)| *to += weight * values[at * outs + j]);
                    }
                }
                out.iter().enumerate().map(|(j, value)| clamp(decode[2 * j] + value * (decode[2 * j + 1] - decode[2 * j]), range, j)).collect()
            }
            Function::Program { domain, range, code } => {
                let mut stack: Vec<f32> = input.iter().enumerate().map(|(i, &value)| clamp(value, domain, i)).collect();
                run(code, &mut stack);
                let outs = range.len() / 2;
                while stack.len() < outs {
                    stack.insert(0, 0.0);
                }
                stack[stack.len() - outs..].iter().enumerate().map(|(i, &value)| clamp(value, range, i)).collect()
            }
        }
    }
}
fn program(lexer: &mut Lexer, deep: u32) -> Option<Vec<Op>> {
    let (mut out, mut blocks): (Vec<Op>, Vec<Vec<Op>>) = (Vec::new(), Vec::new());
    loop {
        match lexer.next_plain()? {
            Object::Number(value) => out.push(Op::Number(value as f32)),
            Object::Bool(value) => out.push(Op::Number(value.into())),
            Object::Word(word) => match word.as_str() {
                "{" if deep < 20 => blocks.push(program(lexer, deep + 1)?),
                "}" => return Some(out),
                "if" => out.push(Op::If(blocks.pop()?)),
                "ifelse" => {
                    let other = blocks.pop()?;
                    out.push(Op::Either(blocks.pop()?, other));
                }
                "roll" => out.push(Op::Do("roll")),
                word => out.push(Op::Do(WORDS.iter().find(|&&known| known == word)?)),
            },
            _ => return None,
        }
    }
}
fn run(code: &[Op], stack: &mut Vec<f32>) {
    for op in code {
        let mut pop = || stack.pop().unwrap_or(0.0);
        let word = match op {
            Op::Number(value) => {
                stack.push(*value);
                continue;
            }
            Op::If(part) => {
                if pop() != 0.0 {
                    run(part, stack);
                }
                continue;
            }
            Op::Either(first, second) => {
                let chosen = if pop() != 0.0 { first } else { second };
                run(chosen, stack);
                continue;
            }
            Op::Do(word) => *word,
        };
        let turn = PI / 180.0;
        let whole = |value: f32| value as i32 as f32;
        let value = match word {
            "true" => 1.0,
            "false" => 0.0,
            "pop" => {
                pop();
                continue;
            }
            "dup" => {
                let one = pop();
                stack.push(one);
                one
            }
            "exch" => {
                let (b, a) = (pop(), pop());
                stack.push(b);
                a
            }
            "copy" => {
                let count = pop().max(0.0) as usize;
                let from = stack.len().saturating_sub(count);
                if stack.len() < 200 {
                    stack.extend_from_within(from..);
                }
                continue;
            }
            "index" => {
                let at = pop().max(0.0) as usize;
                stack.len().checked_sub(at + 1).map_or(0.0, |at| stack[at])
            }
            "roll" => {
                let (by, count) = (pop() as i64, pop().max(0.0) as usize);
                let from = stack.len().saturating_sub(count);
                let part = &mut stack[from..];
                if !part.is_empty() {
                    let by = by.rem_euclid(part.len() as i64) as usize;
                    part.rotate_right(by);
                }
                continue;
            }
            "abs" => pop().abs(),
            "neg" => -pop(),
            "ceiling" => ceil(pop()),
            "floor" => floor(pop()),
            "round" => floor(pop() + 0.5),
            "truncate" | "cvi" => whole(pop()),
            "cvr" => pop(),
            "sqrt" => sqrt(pop()),
            "sin" => sin(pop() * turn),
            "cos" => cos(pop() * turn),
            "ln" => ln(pop()),
            "log" => ln(pop()) / core::f32::consts::LN_10,
            "not" => {
                let one = pop();
                if one == 0.0 { 1.0 } else if one == 1.0 { 0.0 } else { !(one as i32) as f32 }
            }
            _ => {
                let (b, a) = (pop(), pop());
                let (i, j) = (a as i32, b as i32);
                match word {
                    "add" => a + b,
                    "sub" => a - b,
                    "mul" => a * b,
                    "div" => if b == 0.0 { 0.0 } else { a / b },
                    "idiv" => i.checked_div(j).unwrap_or(0) as f32,
                    "mod" => i.checked_rem(j).unwrap_or(0) as f32,
                    "exp" => pow(a, b),
                    "atan" => {
                        let angle = if b == 0.0 { if a >= 0.0 { 90.0 } else { 270.0 } } else { atan(a / b) / turn + if b < 0.0 { 180.0 } else { 0.0 } };
                        if angle < 0.0 { angle + 360.0 } else { angle }
                    }
                    "and" => (i & j) as f32,
                    "or" => (i | j) as f32,
                    "xor" => (i ^ j) as f32,
                    "bitshift" => if j >= 0 { i.checked_shl(j as u32).unwrap_or(0) as f32 } else { i.checked_shr(j.unsigned_abs()).unwrap_or(0) as f32 },
                    "eq" => f32::from(a == b),
                    "ne" => f32::from(a != b),
                    "ge" => f32::from(a >= b),
                    "gt" => f32::from(a > b),
                    "le" => f32::from(a <= b),
                    _ => f32::from(a < b),
                }
            }
        };
        stack.push(value);
    }
}
