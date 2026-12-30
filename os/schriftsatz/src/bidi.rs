// SPDX-License-Identifier: GPL-2.0-or-later
//! Schreibrichtung nach Anhang 9 von Unicode. Gerade Ebenen laufen nach rechts, ungerade nach links.
use crate::{look, tables};
use alloc::{vec, vec::Vec};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Class {
    L, R, AL, EN, ES, ET, AN, CS, NSM, BN, B, S, WS, ON, LRE, LRO, RLE, RLO, PDF,
}
use Class::*;
const ALL: [Class; 19] = [L, R, AL, EN, ES, ET, AN, CS, NSM, BN, B, S, WS, ON, LRE, LRO, RLE, RLO, PDF];
const DEEPEST: u8 = 125;
/// So viele offene Klammern merkt sich die Regel, danach gibt sie auf.
const MOST_OPEN: usize = 63;

pub fn class(c: u32) -> Class {
    // Zeichen, die etwas für sich stellen (U+2066 bis U+2069), übergeht DirectWrite. So machen wir es auch.
    ALL.get(usize::from(look(&tables::BIDI, c))).copied().unwrap_or(BN)
}
fn is_removed(class: Class) -> bool {
    matches!(class, LRE | LRO | RLE | RLO | PDF | BN)
}
/// Das Spiegelbild einer Klammer
pub fn mirrored(c: u32) -> Option<u32> {
    let pair = tables::BRACKETS.iter().find(|pair| pair.0 == c || pair.1 == c)?;
    Some(if pair.0 == c { pair.1 } else { pair.0 })
}
/// Für jedes Zeichen die Ebene, die im Text steht, und die, die am Ende gilt. Ein Absatzende fängt von vorn an.
pub fn levels(text: &[u32], base: u8) -> Vec<(u8, u8)> {
    let classes: Vec<Class> = text.iter().map(|&c| class(c)).collect();
    let mut all = Vec::with_capacity(text.len());
    let mut start = 0;
    while start < text.len() {
        let end = classes[start..].iter().position(|&class| class == B).map_or(text.len(), |at| start + at + 1);
        paragraph(&text[start..end], &classes[start..end], base, &mut all);
        start = end;
    }
    all
}
fn paragraph(text: &[u32], first_classes: &[Class], base: u8, all: &mut Vec<(u8, u8)>) {
    let count = text.len();
    let mut classes = first_classes.to_vec();
    let mut told = vec![base; count];
    // X1 bis X8: Ebenen, die im Text stehen, und was darin alles überschreibt
    let mut stack: Vec<(u8, Option<Class>)> = vec![(base, None)];
    let mut too_deep = 0u32;
    for i in 0..count {
        let (level, forced) = stack[stack.len() - 1];
        told[i] = level;
        match first_classes[i] {
            class @ (RLE | LRE | RLO | LRO) => {
                let new = if matches!(class, RLE | RLO) { (level + 1) | 1 } else { (level + 2) & !1 };
                if new <= DEEPEST && too_deep == 0 {
                    stack.push((new, match class { RLO => Some(R), LRO => Some(L), _ => None }));
                    told[i] = new;
                } else {
                    too_deep += 1;
                }
            }
            PDF if too_deep > 0 => too_deep -= 1,
            PDF if stack.len() > 1 => {
                stack.pop();
            }
            PDF | BN => {}
            B => told[i] = base,
            class => classes[i] = forced.unwrap_or(class),
        }
    }
    let mut levels = told.clone();
    // X10: Läufe derselben Ebene
    let kept: Vec<usize> = (0..count).filter(|&i| !is_removed(first_classes[i])).collect();
    let mut level_before = base;
    for (number, run) in kept.chunk_by(|&a, &b| told[a] == told[b]).enumerate() {
        let level = told[run[0]];
        let next = kept.iter().find(|&&i| i > run[run.len() - 1]).map_or(base, |&i| told[i]);
        let outside = |other: u8| if other.max(level) % 2 == 1 { R } else { L };
        let (before, after) = (outside(if number == 0 { base } else { level_before }), outside(next));
        level_before = level;
        let mut own: Vec<Class> = run.iter().map(|&i| classes[i]).collect();
        weak(&mut own, before);
        brackets(text, first_classes, run, &mut own, level, [before, after]);
        neutral(&mut own, level, before, after);
        for (&i, &class) in run.iter().zip(&own) {
            levels[i] = level + match (level % 2, class) {
                (0, R) | (1, L | EN | AN) => 1,
                (0, EN | AN) => 2,
                _ => 0,
            };
        }
    }
    // Weggelassene Zeichen gehören zum Zeichen davor.
    for i in 0..count {
        if is_removed(first_classes[i]) {
            levels[i] = if i > 0 { levels[i - 1] } else { base };
        }
    }
    all.extend(told.into_iter().zip(levels));
}
/// W1 bis W7: Ziffern und was dazugehört
fn weak(own: &mut [Class], before: Class) {
    let mut last = before;
    for class in own.iter_mut() {
        if *class == NSM {
            *class = last;
        }
        last = *class;
    }
    let mut strong = before;
    for class in own.iter_mut() {
        match *class {
            L | R | AL => strong = *class,
            EN if strong == AL => *class = AN,
            _ => {}
        }
    }
    own.iter_mut().filter(|class| **class == AL).for_each(|class| *class = R);
    for i in 1..own.len().max(2) - 1 {
        let (a, b) = (own[i - 1], own[i + 1]);
        own[i] = match own[i] {
            ES | CS if a == EN && b == EN => EN,
            CS if a == AN && b == AN => AN,
            class => class,
        };
    }
    let mut i = 0;
    while i < own.len() {
        let end = own[i..].iter().position(|&class| class != ET).map_or(own.len(), |at| i + at);
        if end > i {
            if i > 0 && own[i - 1] == EN || own.get(end) == Some(&EN) {
                own[i..end].fill(EN);
            }
            i = end;
        } else {
            i += 1;
        }
    }
    own.iter_mut().filter(|class| matches!(class, ES | ET | CS)).for_each(|class| *class = ON);
    strong = before;
    for class in own.iter_mut() {
        match *class {
            L | R => strong = *class,
            EN if strong == L => *class = L,
            _ => {}
        }
    }
}
fn strong(class: Class) -> Option<Class> {
    match class {
        L => Some(L),
        R | EN | AN => Some(R),
        _ => None,
    }
}
/// N0: Klammern richten sich nach dem, was darin steht. Stehen dort nur Ziffern, zählt wie bei DirectWrite, was um die Klammern herum steht.
fn brackets(text: &[u32], first_classes: &[Class], sequence: &[usize], own: &mut [Class], level: u8, [before, after]: [Class; 2]) {
    // Zwei Zeichen gelten als gleich, das eine ist nur die alte Nummer des anderen.
    let plain = |c: u32| match c { 0x2329 => 0x3008, 0x232a => 0x3009, c => c };
    let mut open: Vec<(u32, usize)> = Vec::new();
    let mut pairs = Vec::new();
    for (at, &i) in sequence.iter().enumerate() {
        if own[at] != ON {
            continue;
        }
        let Some(pair) = tables::BRACKETS.iter().find(|pair| pair.0 == text[i] || pair.1 == text[i]) else { continue };
        if pair.0 == text[i] {
            if open.len() == MOST_OPEN {
                break;
            }
            open.push((plain(pair.1), at));
        } else if let Some(found) = open.iter().rposition(|one| one.0 == plain(text[i])) {
            pairs.push((open[found].1, at));
            open.truncate(found);
        }
    }
    pairs.sort_unstable();
    let along = if level % 2 == 1 { R } else { L };
    for (from, to) in pairs {
        let (mut same, mut other) = (false, false);
        for class in own[from + 1..to].iter().filter(|class| **class != EN).filter_map(|&class| strong(class)) {
            if class == along { same = true } else { other = true }
        }
        let result = if same { along } else if other {
            let context = own[..from].iter().rev().find_map(|&class| strong(class)).unwrap_or(before);
            if context == along { along } else { context }
        } else if own[from + 1..to].contains(&EN) {
            let left = own[..from].iter().rev().find_map(|&class| strong(class)).unwrap_or(before);
            let right = own[to + 1..].iter().find_map(|&class| strong(class)).unwrap_or(after);
            if left == right { left } else { along }
        } else {
            continue;
        };
        for at in [from, to] {
            own[at] = result;
            // Akzente auf der Klammer gehen mit.
            for next in at + 1..own.len() {
                if first_classes[sequence[next]] != NSM {
                    break;
                }
                own[next] = result;
            }
        }
    }
}
/// N1 und N2: Der Rest nimmt die Richtung seiner Nachbarn, wenn sie sich einig sind.
fn neutral(own: &mut [Class], level: u8, before: Class, after: Class) {
    let is_neutral = |class: Class| matches!(class, B | S | WS | ON);
    let mut i = 0;
    while i < own.len() {
        if !is_neutral(own[i]) {
            i += 1;
            continue;
        }
        let end = own[i..].iter().position(|&class| !is_neutral(class)).map_or(own.len(), |at| i + at);
        let left = if i == 0 { before } else { strong(own[i - 1]).unwrap_or(before) };
        let right = own.get(end).map_or(after, |&class| strong(class).unwrap_or(after));
        let result = if left == right { left } else if level % 2 == 1 { R } else { L };
        own[i..end].fill(result);
        i = end;
    }
}
/// Am Ende einer Zeile gilt für Leerraum wieder die Richtung des Absatzes, ebenso vor einem Tabulator.
pub fn is_blank(c: u32) -> bool {
    matches!(class(c), WS | S | B) || is_removed(class(c))
}
pub fn is_separator(c: u32) -> bool {
    matches!(class(c), S | B)
}
/// Die Reihenfolge, in der Stücke mit diesen Ebenen von links nach rechts stehen
pub fn order(levels: &[u8]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..levels.len()).collect();
    let highest = levels.iter().copied().max().unwrap_or(0);
    let lowest_odd = levels.iter().copied().filter(|level| level % 2 == 1).min().unwrap_or(highest + 1);
    for level in (lowest_odd..=highest).rev() {
        let mut i = 0;
        while i < order.len() {
            let end = order[i..].iter().position(|&at| levels[at] < level).map_or(order.len(), |at| i + at);
            order[i..end].reverse();
            i = end.max(i) + 1;
        }
    }
    order
}
