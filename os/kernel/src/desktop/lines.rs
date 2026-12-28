// SPDX-License-Identifier: GPL-2.0-or-later
//! Striche, Ecken und Blöcke der Konsole. Die Schrift hat sie nicht, und nur gezeichnet schließen sie ohne Lücke aneinander an.
use alloc::vec::Vec;
use grafik::{mix, Color, Rect};

const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const UP: u8 = 4;
const DOWN: u8 = 8;

/// Wohin der Strich aus der Mitte geht. Fette, doppelte und runde sehen aus wie einfache.
fn arms(c: char) -> Option<u8> {
    Some(match c {
        '\u{2500}' | '\u{2501}' | '\u{2504}' | '\u{2505}' | '\u{2508}' | '\u{2509}' | '\u{254c}' | '\u{254d}' | '\u{2550}' | '\u{257c}' | '\u{257e}' => LEFT | RIGHT,
        '\u{2502}' | '\u{2503}' | '\u{2506}' | '\u{2507}' | '\u{250a}' | '\u{250b}' | '\u{254e}' | '\u{254f}' | '\u{2551}' | '\u{257d}' | '\u{257f}' => UP | DOWN,
        '\u{250c}'..='\u{250f}' | '\u{2552}'..='\u{2554}' | '\u{256d}' => RIGHT | DOWN,
        '\u{2510}'..='\u{2513}' | '\u{2555}'..='\u{2557}' | '\u{256e}' => LEFT | DOWN,
        '\u{2514}'..='\u{2517}' | '\u{2558}'..='\u{255a}' | '\u{2570}' => RIGHT | UP,
        '\u{2518}'..='\u{251b}' | '\u{255b}'..='\u{255d}' | '\u{256f}' => LEFT | UP,
        '\u{251c}'..='\u{2523}' | '\u{255e}'..='\u{2560}' => UP | RIGHT | DOWN,
        '\u{2524}'..='\u{252b}' | '\u{2561}'..='\u{2563}' => UP | LEFT | DOWN,
        '\u{252c}'..='\u{2533}' | '\u{2564}'..='\u{2566}' => LEFT | RIGHT | DOWN,
        '\u{2534}'..='\u{253b}' | '\u{2567}'..='\u{2569}' => LEFT | RIGHT | UP,
        '\u{253c}'..='\u{254b}' | '\u{256a}'..='\u{256c}' => LEFT | RIGHT | UP | DOWN,
        '\u{2574}' | '\u{2578}' => LEFT,
        '\u{2575}' | '\u{2579}' => UP,
        '\u{2576}' | '\u{257a}' => RIGHT,
        '\u{2577}' | '\u{257b}' => DOWN,
        _ => return None,
    })
}
/// Flächen, aus denen das Zeichen besteht, in einer Stelle dieser Größe. `None`: Das schreibt die Schrift.
pub fn parts(c: char, (w, h): (i32, i32), ink: Color, back: Color) -> Option<Vec<(Rect, Color)>> {
    let area = |left: i32, top: i32, right: i32, bottom: i32| (Rect::sized(left, top, right - left, bottom - top), ink);
    let (x, y) = (w / 2, h / 2);
    if let Some(arms) = arms(c) {
        let pick = |arm: u8, there: i32, else_: i32| if arms & arm != 0 { there } else { else_ };
        let mut parts = Vec::new();
        if arms & (LEFT | RIGHT) != 0 {
            parts.push(area(pick(LEFT, 0, x), y, pick(RIGHT, w, x + 1), y + 1));
        }
        if arms & (UP | DOWN) != 0 {
            parts.push(area(x, pick(UP, 0, y), x + 1, pick(DOWN, h, y + 1)));
        }
        return Some(parts);
    }
    let n = c as i32 & 0xf;
    Some(match c {
        '\u{2580}' => [area(0, 0, w, y)].into(),
        '\u{2581}'..='\u{2588}' => [area(0, h * (8 - n) / 8, w, h)].into(),
        '\u{2589}'..='\u{258f}' => [area(0, 0, w * (16 - n) / 8, h)].into(),
        '\u{2590}' => [area(x, 0, w, h)].into(),
        '\u{2591}'..='\u{2593}' => [(area(0, 0, w, h).0, mix(back, ink, n as u32 * 64))].into(),
        '\u{2594}' => [area(0, 0, w, h / 8)].into(),
        '\u{2595}' => [area(w - w / 8, 0, w, h)].into(),
        '\u{2596}'..='\u{259f}' => {
            // Viertel: oben links, oben rechts, unten links, unten rechts
            let set = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14][c as usize - 0x2596];
            [(1, area(0, 0, x, y)), (2, area(x, 0, w, y)), (4, area(0, y, x, h)), (8, area(x, y, w, h))].into_iter()
                .filter(|(bit, _)| set & bit != 0).map(|(_, part)| part).collect()
        }
        _ => return None,
    })
}

#[cfg(feature = "selftest")]
pub fn test() {
    let size = (9, 19);
    let covered = |c: char| parts(c, size, 1, 0).map(|parts| parts.iter().map(|(area, _)| {
        assert!(area.left >= 0 && area.top >= 0 && area.right <= size.0 && area.bottom <= size.1 && !area.is_empty(), "{c}: {area:?}");
        area.width() * area.height()
    }).sum::<i32>());
    assert!(covered('─') == Some(9) && covered('│') == Some(19) && covered('█') == Some(171) && covered('┌') == Some(5 + 10));
    assert!(covered('▀').unwrap() + covered('▄').unwrap() <= 171 && covered('a').is_none() && covered('╱').is_none());
    ('\u{2500}'..='\u{259f}').for_each(|c| _ = covered(c));
}
