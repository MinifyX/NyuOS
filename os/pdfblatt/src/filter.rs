// SPDX-License-Identifier: GPL-2.0-or-later
//! Entpackt, was in einer PDF-Datei gepackt ist. Kaputte Daten geben, was sich davor noch lesen ließ.
use crate::object::Dict;
use alloc::{vec, vec::Vec};
use ordner::deflate;

/// Größer wird kein Stück ausgepackt.
pub const MOST: usize = 256 << 20;

fn setting(params: Option<&Dict>, name: &str, usual: i64) -> i64 {
    params.and_then(|params| params.get(name)?.whole()).unwrap_or(usual)
}
/// `None`: Das hier ist ein Bildformat oder unbekannt.
pub fn unpack(name: &str, data: &[u8], params: Option<&Dict>) -> Option<Vec<u8>> {
    Some(match name {
        "FlateDecode" | "Fl" => predicted(flate(data), params),
        "LZWDecode" | "LZW" => predicted(lzw(data, setting(params, "EarlyChange", 1) != 0), params),
        "ASCII85Decode" | "A85" => ascii85(data),
        "ASCIIHexDecode" | "AHx" => {
            let digits: Vec<u8> = data.iter().take_while(|&&c| c != b'>').filter_map(|&c| (c as char).to_digit(16)).map(|value| value as u8).collect();
            digits.chunks(2).map(|pair| pair[0] << 4 | pair.get(1).copied().unwrap_or(0)).collect()
        }
        "RunLengthDecode" | "RL" => runs(data),
        "Crypt" => data.to_vec(),
        _ => return None,
    })
}
fn flate(data: &[u8]) -> Vec<u8> {
    let plain = |data: &[u8]| {
        let (mut out, mut given) = (Vec::new(), false);
        let _ = deflate::inflate::<()>(&mut |more| {
            if !core::mem::replace(&mut given, true) {
                more.extend(data);
            }
            Ok(())
        }, &mut |part| {
            out.extend(part);
            if out.len() > MOST { Err(()) } else { Ok(()) }
        });
        out
    };
    let mut from = 0;
    // Manche schreiben noch einen Zeilenumbruch davor.
    while data.get(from).is_some_and(|&c| c == 10 || c == 13) {
        from += 1;
    }
    let data = &data[from..];
    let headed = data.len() > 2 && data[0] & 15 == 8 && (u32::from(data[0]) << 8 | u32::from(data[1])) % 31 == 0;
    plain(if headed { &data[2..] } else { data })
}
fn lzw(data: &[u8], early: bool) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    // Zu jedem Eintrag Anfang und Länge in dem, was schon da ist
    let mut table: Vec<(usize, usize)> = Vec::with_capacity(4096);
    let (mut store, mut count, mut wide) = (0u32, 0, 9);
    let mut last: Option<(usize, usize)> = None;
    for &byte in data {
        store = store << 8 | u32::from(byte);
        count += 8;
        if count < wide {
            continue;
        }
        count -= wide;
        let code = (store >> count & ((1 << wide) - 1)) as usize;
        match code {
            256 => {
                table.clear();
                (wide, last) = (9, None);
                continue;
            }
            257 => break,
            _ => {}
        }
        let from = out.len();
        match (code, last) {
            (0..=255, _) => out.push(code as u8),
            (_, Some(last)) => {
                let (start, length) = match table.get(code - 258) {
                    Some(&found) => found,
                    None if code - 258 == table.len() => (last.0, last.1 + 1),
                    None => break,
                };
                for i in start..start + length {
                    let Some(&one) = out.get(i) else { break };
                    out.push(one);
                }
            }
            _ => break,
        }
        if let Some((start, length)) = last {
            if table.len() < 4096 - 258 {
                table.push((start, length + 1));
            }
        }
        last = Some((from, out.len() - from));
        wide = match table.len() + 259 + usize::from(early) - 1 { 0..=511 => 9, 512..=1023 => 10, 1024..=2047 => 11, _ => 12 };
        if out.len() > MOST {
            break;
        }
    }
    out
}
fn ascii85(data: &[u8]) -> Vec<u8> {
    let (mut out, mut group, mut count) = (Vec::new(), 0u32, 0);
    let data = data.strip_prefix(b"<~").unwrap_or(data);
    for &c in data {
        match c {
            b'z' if count == 0 => out.extend([0; 4]),
            b'!'..=b'u' => {
                group = group.wrapping_mul(85).wrapping_add(u32::from(c - b'!'));
                count += 1;
                if count == 5 {
                    out.extend(group.to_be_bytes());
                    (group, count) = (0, 0);
                }
            }
            b'~' => break,
            _ => {}
        }
    }
    if count > 1 {
        for _ in count..5 {
            group = group.wrapping_mul(85).wrapping_add(84);
        }
        out.extend(&group.to_be_bytes()[..count - 1]);
    }
    out
}
fn runs(data: &[u8]) -> Vec<u8> {
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some(&count) = data.get(at) {
        at += 1;
        match usize::from(count) {
            128 => break,
            count @ 0..=127 => {
                let end = (at + count + 1).min(data.len());
                out.extend(&data[at..end]);
                at = end;
            }
            count => {
                let Some(&one) = data.get(at) else { break };
                out.extend(core::iter::repeat_n(one, 257 - count));
                at += 1;
            }
        }
        if out.len() > MOST {
            break;
        }
    }
    out
}
/// Zeilen, die nur den Unterschied zur Nachbarschaft enthalten
fn predicted(mut data: Vec<u8>, params: Option<&Dict>) -> Vec<u8> {
    let how = setting(params, "Predictor", 1);
    if how < 2 {
        return data;
    }
    let get = |name, usual: i64, most: i64| setting(params, name, usual).clamp(1, most) as usize;
    let (colors, bits, columns) = (get("Colors", 1, 32), get("BitsPerComponent", 8, 16), get("Columns", 1, 1 << 20));
    let (step, wide) = ((colors * bits).div_ceil(8), (colors * bits * columns).div_ceil(8));
    if how == 2 {
        if bits == 8 {
            data.chunks_mut(wide).for_each(|row| (step..row.len()).for_each(|i| row[i] = row[i].wrapping_add(row[i - step])));
        } else if bits == 16 {
            for row in data.chunks_exact_mut(wide) {
                for i in (step..row.len() - 1).step_by(2) {
                    let sum = u16::from_be_bytes([row[i], row[i + 1]]).wrapping_add(u16::from_be_bytes([row[i - step], row[i - step + 1]]));
                    row[i..i + 2].copy_from_slice(&sum.to_be_bytes());
                }
            }
        }
        return data;
    }
    let mut out = Vec::with_capacity(data.len());
    let mut above = vec![0u8; wide];
    for line in data.chunks(wide + 1) {
        let mut row = vec![0u8; wide];
        row[..line.len() - 1].copy_from_slice(&line[1..]);
        for i in 0..wide {
            let (left, up, corner) = (if i >= step { row[i - step] } else { 0 }, above[i], if i >= step { above[i - step] } else { 0 });
            let guess = match line[0] {
                1 => left,
                2 => up,
                3 => ((u32::from(left) + u32::from(up)) / 2) as u8,
                4 => {
                    let [a, b, c] = [left, up, corner].map(i32::from);
                    let far = [(b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs()];
                    if far[0] <= far[1] && far[0] <= far[2] { left } else if far[1] <= far[2] { up } else { corner }
                }
                _ => 0,
            };
            row[i] = row[i].wrapping_add(guess);
        }
        out.extend(&row);
        above = row;
    }
    out
}
