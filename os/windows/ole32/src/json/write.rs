// SPDX-License-Identifier: GPL-2.0-or-later
//! Werte zu Text, ohne Leerzeichen
use super::*;

/// Von Hand lassen sich Werte tiefer stecken als gelesen, sogar in sich selbst. Dann ist hier Schluss.
const DEEPEST: usize = 10_000;

/// Eine Liste oder ein Objekt, das gerade geschrieben wird: was noch kommt, und die Klammer am Ende
struct Open {
    rest: alloc::vec::IntoIter<(Option<Vec<u16>>, Held)>,
    first: bool,
    end: u8,
}
/// Ohne Rekursion, der Stapel eines Threads kann klein sein.
pub unsafe fn write(this: *const Face) -> Result<Vec<u16>> {
    let mut out = Vec::new();
    let mut open = Vec::new();
    start(this, &mut out, &mut open)?;
    while let Some(top) = open.last_mut() {
        let Some((name, value)) = top.rest.next() else {
            out.push(top.end.into());
            open.pop();
            continue;
        };
        if !take(&mut top.first) {
            out.push(b','.into());
        }
        if let Some(name) = name {
            string(&name, &mut out);
            out.push(b':'.into());
        }
        if faces::is_own(value.0) {
            start(value.0 as *const Face, &mut out, &mut open)?;
            continue;
        }
        // Ein Wert, den das Programm selbst mitbringt
        let mut written = 0;
        let answer = bridge::call!(address(value.0, 7); unsafe extern "system" fn(u64, *mut u64) -> u32; value.0, &mut written);
        if (answer as i32) < 0 {
            return Err(answer);
        }
        out.extend_from_slice(text(written as usize as *const Header));
        runtime::WindowsDeleteString(written as usize as *mut Header);
    }
    Ok(out)
}
unsafe fn start(this: *const Face, out: &mut Vec<u16>, open: &mut Vec<Open>) -> Result<()> {
    let (rest, begin, end): (Vec<_>, _, _) = match seen(this) {
        Seen::Null => return Ok(out.extend("null".encode_utf16())),
        Seen::Truth(truth) => return Ok(out.extend(if truth == 0 { "false" } else { "true" }.encode_utf16())),
        Seen::Number(number) => return Ok(out.extend(digits(number).encode_utf16())),
        Seen::Text(text) => {
            string(text, out);
            return Ok(());
        }
        Seen::Array(array) => (array.all().into_iter().map(|value| (None, value)).collect(), b'[', b']'),
        Seen::Object(object) => (object.all().into_iter().map(|(name, value)| (Some(name), value)).collect(), b'{', b'}'),
    };
    if open.len() == DEEPEST {
        return Err(TOO_DEEP);
    }
    out.push(begin.into());
    open.push(Open { rest: rest.into_iter(), first: true, end });
    Ok(())
}
fn string(text: &[u16], out: &mut Vec<u16>) {
    out.push(b'"'.into());
    for &unit in text {
        let short = match unit {
            0x22 => b'"',
            0x5c => b'\\',
            8 => b'b',
            12 => b'f',
            10 => b'n',
            13 => b'r',
            9 => b't',
            0..0x20 => {
                out.extend(format!("\\u{unit:04X}").encode_utf16());
                continue;
            }
            _ => {
                out.push(unit);
                continue;
            }
        };
        out.extend([b'\\', short].map(u16::from));
    }
    out.push(b'"'.into());
}
/// Wie `%.15G`, und wenn dabei etwas verloren geht, `%.17G`. Der Exponent hat keine Nullen davor.
fn digits(number: f64) -> String {
    if !number.is_finite() {
        return if number.is_nan() { "1.#QNAN" } else if number > 0.0 { "1.#INF" } else { "-1.#INF" }.into();
    }
    let short = format!("{number:.14e}");
    let (written, places) = if short.parse() == Ok(number) { (short, 15) } else { (format!("{number:.16e}"), 17) };
    let (front, power) = written.split_once('e').unwrap_or((&written, "0"));
    let power: i32 = power.parse().unwrap_or(0);
    if !(-4..places).contains(&power) {
        return format!("{}E{}{}", front.trim_end_matches('0').trim_end_matches('.'), if power < 0 { '-' } else { '+' }, power.unsigned_abs());
    }
    let whole = format!("{number:.*}", (places - 1 - power) as usize);
    if whole.contains('.') { whole.trim_end_matches('0').trim_end_matches('.').into() } else { whole }
}
