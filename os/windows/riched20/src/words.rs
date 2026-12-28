// SPDX-License-Identifier: GPL-2.0-or-later
//! Eigene Regeln für Wörter (`EM_SETWORDBREAKPROC`): Das Programm entscheidet, wo ein Wort beginnt und endet. Gefragt wird
//! es bei Strg mit den Pfeilen, mit Rücktaste und Entf, beim Doppelklick und bei `EM_FINDWORDBREAK`, nicht beim Umbruch.
use crate::{control::{with, Control}, text::END};
use alloc::vec::Vec;

/// EditWordBreakProc: Text, Stelle darin, Länge, Frage
type Rule = unsafe extern "system" fn(*const u16, i32, i32, i32) -> i32;
const DELIMITER: u64 = 2;
const CLASS: u64 = 3;
const LEFT: u64 = 4;
const RIGHT: u64 = 5;

/// Eine Antwort des Programms zu einem Stück Text
unsafe fn ask(rule: u64, modern: bool, part: &[u16], at: usize, code: u64) -> usize {
    let rule = core::mem::transmute::<usize, Rule>(rule as usize);
    // Die alten Klassen nennen die Länge in Bytes, so wie es immer war.
    let length = part.len() * if modern { 1 } else { 2 };
    // Dahinter liegen Nullen, falls das Programm trotzdem Zeichen zählt.
    let mut safe = part.to_vec();
    safe.resize(part.len() * 2 + 1, 0);
    rule(safe.as_ptr(), at as i32, length as i32, code as i32).max(0) as usize
}
/// Fragt die Regel des Programms. `None`: Es hat keine, dann gelten die eigenen.
pub unsafe fn find(handle: u64, code: u64, from: usize) -> Option<usize> {
    let (rule, modern, length) = with(handle, |control| (control.rule, control.document.modern, control.document.len())).filter(|found| found.0 != 0)?;
    let from = from.min(length);
    let piece = |from: usize, to: usize| with(handle, |control| {
        let text = control.document.text();
        let end = to.min(text.len());
        // Hinter dem Text steht noch das Ende des letzten Absatzes.
        text[from.min(end)..end].iter().copied().chain((to > text.len()).then_some(END)).collect::<Vec<u16>>()
    });
    let wide = if modern { 20 } else { 16 };
    Some(match code {
        DELIMITER | CLASS => ask(rule, modern, &piece(from, from + 1)?, 0, code),
        // Am Anfang eines Absatzes geht es an das Ende des vorigen, ohne zu fragen.
        LEFT if from > 0 && piece(from - 1, from)? == [END] => from - 1,
        0 | LEFT | 6 => {
            let mut at = from;
            loop {
                if at == 0 {
                    break 0;
                }
                let start = at.saturating_sub(wide - 1);
                let part = piece(start, at + 1)?;
                if part.len() <= at - start {
                    // Der Rückruf hat den Text gekürzt.
                    break 0;
                }
                match ask(rule, modern, &part, at - start, code) {
                    found if (1..wide).contains(&found) && found <= part.len() => break start + found,
                    _ if start == 0 => break 0,
                    0 => at = start + 2,
                    _ => at = start,
                }
            }
        }
        RIGHT if piece(from, from + 1)? == [END] => from + 1,
        1 | RIGHT | 7 => {
            let mut at = from;
            loop {
                let mut part = piece(at.saturating_sub(1), at + wide - 1)?;
                if at == 0 {
                    part.insert(0, 32);
                    part.truncate(wide);
                }
                let found = ask(rule, modern, &part, 1, code);
                if (1..part.len()).contains(&found) {
                    break at + found - 1;
                }
                if part.len() < wide || at + wide - 1 > with(handle, |control| control.document.len())? {
                    break length + 1;
                }
                at += if modern && found == wide { wide - 3 } else { wide - 1 };
            }
        }
        _ => return None,
    })
}
/// Wort unter der Maus nach der Regel des Programms
pub unsafe fn under(handle: u64, x: i32, y: i32) -> Option<(usize, usize)> {
    let at = with(handle, |control: &mut Control| control.under(x, y).unwrap_or_else(|| control.index_at(x, y)))?;
    let end = find(handle, RIGHT, at)?;
    Some((find(handle, LEFT, end)?, end))
}
/// Sprung um ein Wort von der Schreibmarke aus
pub unsafe fn jump(handle: u64, forward: bool, shift: bool) -> Option<usize> {
    let at = with(handle, |control| control.standing(shift))?;
    find(handle, if forward { RIGHT } else { LEFT }, at)
}
