// SPDX-License-Identifier: GPL-2.0-or-later
//! Wo eine Zeile enden darf, nach Anhang 14 von Unicode
use crate::{look, tables};
use alloc::{vec, vec::Vec};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Class {
    AL, BK, CR, LF, SP, ZW, WJ, GL, ZWJ, CM, BA, BB, B2, HY, OP, CL, CP, QU, EX, IS, SY, NU, PR, PO, IN, NS, ID, H2, H3, JL, JV, JT, HL, RI, EB, EM, SA, CB,
}
use Class::*;
const ALL: [Class; 38] = [AL, BK, CR, LF, SP, ZW, WJ, GL, ZWJ, CM, BA, BB, B2, HY, OP, CL, CP, QU, EX, IS, SY, NU, PR, PO, IN, NS, ID, H2, H3, JL, JV, JT, HL, RI, EB, EM, SA, CB];

pub fn class(c: u32) -> Class {
    ALL[usize::from(look(&tables::BREAKS, c)).min(37)]
}
/// Was zwischen zwei Zeichen gilt
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Between {
    May,
    MayNot,
    Must,
}
use Between::*;

/// Für jedes Zeichen, was danach gilt. Nach dem letzten steht immer `May`, außer es beendet die Zeile.
pub fn breaks(text: &[u32]) -> Vec<Between> {
    let first: Vec<Class> = text.iter().map(|&c| match class(c) { SA => AL, class => class }).collect();
    let mut all = vec![May; text.len()];
    // LB9 und LB10: Akzente gehören zu ihrem Zeichen, ohne eins davor zählen sie als Buchstabe.
    let mut own = first.clone();
    for i in 0..own.len() {
        if matches!(own[i], CM | ZWJ) {
            let before = if i > 0 { own[i - 1] } else { SP };
            own[i] = if matches!(before, BK | CR | LF | SP | ZW) { AL } else { before };
        }
    }
    // Zahl aus Ziffern samt Zeichen darin, LB25
    let mut in_number = false;
    let mut flags = 0u32;
    for i in 0..text.len() {
        let (a, next) = (own[i], first.get(i + 1).copied());
        let is_joined = i > 0 && matches!(first[i], CM | ZWJ) && !matches!(first[i - 1], BK | CR | LF | SP | ZW);
        if !is_joined {
            in_number = a == NU || in_number && matches!(a, SY | IS | CL | CP);
            flags = if a == RI { flags + 1 } else { 0 };
        }
        let Some(next) = next else {
            all[i] = if matches!(a, BK | CR | LF) { Must } else { May };
            break;
        };
        let b = own[i + 1];
        // Das letzte Zeichen vor den Leerzeichen
        let solid = (0..=i).rev().find(|&at| own[at] != SP).map(|at| own[at]);
        let is_attached = matches!(next, CM | ZWJ);
        all[i] = match (a, b) {
            (CR, LF) if first[i] == CR => MayNot,
            (BK | CR | LF, _) => Must,
            (_, BK | CR | LF | SP | ZW) => MayNot,
            _ if solid == Some(ZW) => May,
            _ if first[i] == ZWJ => MayNot,
            _ if is_attached && a != SP => MayNot,
            (WJ, _) | (_, WJ) | (GL, _) => MayNot,
            (SP | BA | HY, GL) => May,
            (_, GL) => MayNot,
            (_, CL | CP | EX | IS | SY) => MayNot,
            _ if solid == Some(OP) => MayNot,
            _ if solid == Some(QU) && b == OP => MayNot,
            _ if matches!(solid, Some(CL | CP)) && b == NS => MayNot,
            _ if solid == Some(B2) && b == B2 => MayNot,
            (SP, _) => May,
            (QU, _) | (_, QU) => MayNot,
            (CB, _) | (_, CB) => May,
            (_, BA | HY | NS) | (BB, _) => MayNot,
            (HY | BA, _) if i > 0 && own[i - 1] == HL => MayNot,
            (SY, HL) => MayNot,
            (_, IN) => MayNot,
            (AL | HL, NU) | (NU, AL | HL) => MayNot,
            (PR, ID | EB | EM) | (ID | EB | EM, PO) => MayNot,
            (PR | PO, AL | HL) => MayNot,
            (_, NU) if in_number || matches!(a, PO | PR | HY | IS) => MayNot,
            (_, PO | PR) if in_number => MayNot,
            (PO | PR | HY, OP) if own.get(i + 2) == Some(&NU) => MayNot,
            (JL, JL | JV | H2 | H3) | (JV | H2, JV | JT) | (JT | H3, JT) => MayNot,
            (JL | JV | JT | H2 | H3, PO) | (PR, JL | JV | JT | H2 | H3) => MayNot,
            (AL | HL, AL | HL) | (IS, AL | HL) => MayNot,
            (AL | HL | NU, OP) | (CP, AL | HL | NU) => MayNot,
            (RI, RI) if flags % 2 == 1 => MayNot,
            (EB | ID, EM) => MayNot,
            _ => May,
        };
    }
    all
}
/// Leerraum am Zeilenende, der keinen Platz braucht
pub fn is_blank(c: u32) -> bool {
    matches!(c, 9..=0xd | 0x20 | 0x85 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000)
}
/// Bleibt mit dem Zeichen davor zusammen, die Schreibmarke steht nie dazwischen.
pub fn is_attached(c: u32) -> bool {
    matches!(class(c), CM | ZWJ) && !matches!(c, 0..=0x1f | 0x7f..=0x9f)
}
