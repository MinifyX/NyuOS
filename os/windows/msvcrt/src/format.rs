// SPDX-License-Identifier: GPL-2.0-or-later
//! `printf` und Verwandte.
use crate::*;
use alloc::{format, string::String, vec::Vec};
use base::text;
use core::ptr::null_mut;

/// Nimmt der Reihe nach die Werte hinter dem Formattext. Bei Windows liegen sie hintereinander in Feldern, so breit wie ein Zeiger.
/// Mit 32 Bit brauchen lange Zahlen und Kommazahlen zwei davon.
pub struct Values {
    first: *const nt::Word,
    at: *const nt::Word,
}
const MOST_VALUES: usize = 100;
impl Values {
    pub const fn new(first: *const nt::Word) -> Values {
        Values { first, at: first }
    }
    #[allow(clippy::useless_conversion)]
    pub unsafe fn next(&mut self) -> u64 {
        let value = self.at.read();
        self.at = self.at.add(1);
        value.into()
    }
    /// Ein Wert mit immer 8 Byte
    unsafe fn next_full(&mut self) -> u64 {
        let value = self.at.cast::<u64>().read_unaligned();
        self.at = self.at.add(8 / size_of::<nt::Word>());
        value
    }
    unsafe fn next_of(&mut self, size: usize) -> u64 {
        if size == 8 { self.next_full() } else { self.next() }
    }
    /// `1$` in den Fassungen mit `_p`: Der nächste Wert ist der mit dieser Nummer.
    unsafe fn choose(&mut self, format: &[u8], i: &mut usize) {
        let digits = format[*i..].iter().take_while(|c| c.is_ascii_digit()).count();
        if format.get(*i + digits) != Some(&b'$') {
            return;
        }
        let number = format[*i..*i + digits].iter().fold(0, |sum, c| (sum * 10 + usize::from(c - b'0')).min(MOST_VALUES));
        self.at = self.first.add(number.max(1) - 1);
        *i += digits + 1;
    }
}

/// Worin sich die Fassungen von `printf` unterscheiden.
#[derive(Default, Clone, Copy)]
pub struct Style {
    /// Ausgabe in breiten Zeichen: Breite und Genauigkeit zählen dann solche.
    pub wide: bool,
    /// `%s` meint breiten Text, `%S` schmalen, wie es `wprintf` bei Microsoft immer hielt.
    pub swapped: bool,
    /// Exponenten mit zwei statt drei Stellen, seit der `ucrtbase`
    pub short: bool,
    /// Werte dürfen Nummern haben: `%2$d`
    pub numbered: bool,
    /// Wie vor der `ucrtbase`: 17 Ziffern, ab 5 aufgerundet, `1.#INF` und kein `%hhd`
    pub old: bool,
}
impl Style {
    pub const OLD: Style = Style { wide: false, swapped: false, short: false, numbered: false, old: true };
}

/// Eine Zahl als Ziffern und die Stelle, vor der das Komma steht. So rechneten alle Laufzeiten bis 2013. Auch
/// unendlich ist dort eine Ziffernfolge, deshalb schreibt `%.2f` davon `1.#J`.
pub struct Digits {
    pub text: Vec<u8>,
    pub point: i32,
}
impl Digits {
    pub fn new(value: f64) -> Digits {
        let special = |text: &[u8]| Digits { text: text.into(), point: 1 };
        let bits = value.to_bits();
        if value.is_infinite() {
            return special(b"1#INF");
        }
        if value.is_nan() {
            return special(match bits {
                0xfff8_0000_0000_0000 => b"1#IND",
                _ if bits >> 51 & 1 == 0 => b"1#SNAN",
                _ => b"1#QNAN",
            });
        }
        if value == 0.0 {
            return Digits { text: b"0".into(), point: 0 };
        }
        let text = format!("{:.16e}", value.abs());
        let (number, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        Digits { text: number.replace('.', "").into(), point: exponent.parse().unwrap_or(0) + 1 }
    }
    /// Kürzt auf so viele Ziffern oder füllt mit 0 auf. Durch Aufrunden kann vorn eine dazukommen.
    pub fn round(mut self, count: i32) -> Digits {
        let Ok(count) = usize::try_from(count) else { return Digits { text: Vec::new(), ..self } };
        let up = self.text.get(count).is_some_and(|&c| c >= b'5');
        self.text.resize(count, b'0');
        if up {
            for digit in self.text.iter_mut().rev() {
                if *digit != b'9' {
                    *digit += 1;
                    return self;
                }
                *digit = b'0';
            }
            self.text.insert(0, b'1');
            self.point += 1;
        }
        self
    }
    /// `123.45`, die Zahl der Nachkommastellen steht fest.
    pub fn fixed(self, after: usize, dot: bool) -> String {
        let point = self.point;
        let Digits { mut text, point: end } = self.round(point.saturating_add(after as i32));
        if end <= 0 {
            // `0,00x`: vorn eine 0 und so viele Nullen, wie noch fehlen
            text.splice(0..0, core::iter::repeat_n(b'0', (1 + after).saturating_sub(text.len())));
        }
        join(text, end.max(1) as usize, dot)
    }
    /// `1.2345` und der Exponent
    pub fn power(self, after: usize, dot: bool) -> (String, i32) {
        let zero = self.text == b"0";
        let Digits { text, point } = self.round(after as i32 + 1);
        (join(text[..after + 1].into(), 1, dot), if zero { 0 } else { point - 1 })
    }
}
/// Setzt den Punkt nach so vielen Ziffern.
fn join(mut text: Vec<u8>, at: usize, dot: bool) -> String {
    if dot || text.len() > at {
        text.insert(at.min(text.len()), b'.');
    }
    String::from_utf8(text).unwrap_or_default()
}
/// Exponenten schreibt die alte Bibliothek immer mit mindestens drei Stellen.
pub fn exponent(value: i32, digits: usize) -> String {
    format!("e{}{:0digits$}", if value < 0 { '-' } else { '+' }, value.abs())
}

#[derive(Default, Clone, Copy)]
struct Options {
    style: Style,
    left: bool,
    plus: bool,
    space: bool,
    alternate: bool,
    zero: bool,
    width: usize,
    precision: Option<usize>,
}
/// Breiter wird nichts aufgefüllt, sonst könnte ein kaputter Formattext allen Speicher
/// verbrauchen.
const LIMIT: usize = 1 << 20;

impl Options {
    /// Vorzeichen oder Vorsatz, dann der Rest. Nullen kommen dazwischen, Leerzeichen außen.
    fn put(&self, out: &mut Vec<u8>, prefix: &str, body: &[u8], zeros: bool) {
        let length = if self.style.wide { text::utf16(text::from_utf8(body)).count() } else { body.len() };
        let fill = self.width.saturating_sub(prefix.len() + length);
        let zeros = zeros && self.zero && !self.left;
        if !self.left && !zeros {
            out.resize(out.len() + fill, b' ');
        }
        out.extend_from_slice(prefix.as_bytes());
        if zeros {
            out.resize(out.len() + fill, b'0');
        }
        out.extend_from_slice(body);
        if self.left {
            out.resize(out.len() + fill, b' ');
        }
    }
    fn sign(&self, minus: bool) -> &'static str {
        match self {
            _ if minus => "-",
            Options { plus: true, .. } => "+",
            Options { space: true, .. } => " ",
            _ => "",
        }
    }
    fn integer(&self, out: &mut Vec<u8>, prefix: &str, digits: String) {
        let mut digits = digits;
        match self.precision {
            Some(0) if digits == "0" => digits.clear(),
            Some(precision) if precision > digits.len() => {
                digits.insert_str(0, &"0".repeat(precision - digits.len()));
            }
            _ => {}
        }
        // Mit Genauigkeit gilt die 0 vor der Breite nicht.
        self.put(out, prefix, digits.as_bytes(), self.precision.is_none());
    }
    fn float(&self, out: &mut Vec<u8>, value: f64, kind: u8) {
        let sign = self.sign(value.is_sign_negative());
        let (whole, value) = (value, value.abs());
        if self.style.old {
            return self.old_float(out, sign, whole, kind);
        }
        let mut text = if !value.is_finite() {
            String::from(if value.is_nan() { "nan" } else { "inf" })
        } else {
            let precision = self.precision.unwrap_or(6);
            match kind.to_ascii_lowercase() {
                b'f' => self.point(format!("{value:.precision$}"), precision),
                b'e' => self.scientific(value, precision),
                b'a' => return self.hexadecimal(out, sign, value, kind),
                _ => self.shortest(value, precision.max(1)),
            }
        };
        if kind.is_ascii_uppercase() {
            text.make_ascii_uppercase();
        }
        self.put(out, sign, text.as_bytes(), value.is_finite());
    }
    fn old_float(&self, out: &mut Vec<u8>, sign: &str, value: f64, kind: u8) {
        let precision = self.precision.unwrap_or(6);
        let digits = Digits::new(value);
        let power = |digits: Digits, after| {
            let (number, power) = digits.power(after, self.alternate);
            (number, exponent(power, self.exponent_digits()))
        };
        let (number, tail) = match kind.to_ascii_lowercase() {
            b'f' => (digits.fixed(precision, self.alternate), String::new()),
            b'e' => power(digits, precision),
            b'a' if value.is_finite() => return self.hexadecimal(out, sign, value.abs(), kind),
            b'a' => (format!("0x{}", digits.power(precision, self.alternate).0), "p+0".into()),
            _ => {
                let precision = precision.max(1);
                let digits = digits.round(precision as i32);
                let place = digits.point - 1;
                let (number, tail) = if place < -4 || place >= precision as i32 {
                    power(digits, precision - 1)
                } else {
                    (digits.fixed((precision as i32 - 1 - place) as usize, self.alternate), String::new())
                };
                let short = number.trim_end_matches('0').trim_end_matches('.');
                (if self.alternate || !number.contains('.') { number } else { short.into() }, tail)
            }
        };
        let mut text = number + &tail;
        if kind.is_ascii_uppercase() {
            text.make_ascii_uppercase();
        }
        self.put(out, sign, text.as_bytes(), true);
    }
    fn exponent_digits(&self) -> usize {
        if self.style.short || old::_get_output_format() == 1 { 2 } else { 3 }
    }
    /// Mit `#` steht auch ohne Nachkommastellen ein Punkt.
    fn point(&self, mut text: String, precision: usize) -> String {
        if precision == 0 && self.alternate {
            text.push('.');
        }
        text
    }
    /// `%a`: Ziffern im Sechzehnersystem, Exponent zur Basis 2
    fn hexadecimal(&self, out: &mut Vec<u8>, sign: &str, value: f64, kind: u8) {
        let bits = value.to_bits();
        let (mut lead, mut rest) = (u64::from(bits >> 52 != 0), bits & (1 << 52) - 1);
        let exponent = if value == 0.0 { 0 } else { ((bits >> 52) as i32).max(1) - 1023 };
        let precision = self.precision.unwrap_or(if self.style.old { 6 } else { 13 });
        let digits = precision.min(13);
        let drop = 4 * (13 - digits);
        if drop > 0 {
            let whole = lead << 52 | rest;
            let (half, below) = (1u64 << (drop - 1), whole & ((1 << drop) - 1));
            let up = match self.style.old {
                // Bis 2013 entschied nur die nächste Ziffer, und die Acht zählte noch nach unten.
                true => below >> (drop - 4) > 8,
                false => below > half || below == half && whole >> drop & 1 == 1,
            };
            let whole = (whole >> drop) + u64::from(up);
            (lead, rest) = (whole >> (4 * digits), whole & ((1u64 << (4 * digits)) - 1));
        }
        let mut text = format!("{lead}");
        if digits > 0 || self.alternate {
            text.push('.');
        }
        if digits > 0 {
            text += &format!("{rest:0digits$x}");
            text += &"0".repeat(precision.saturating_sub(13));
        }
        text += &format!("p{exponent:+}");
        let mut prefix = format!("{sign}0x");
        if kind == b'A' {
            text.make_ascii_uppercase();
            prefix.make_ascii_uppercase();
        }
        self.put(out, &prefix, text.as_bytes(), true);
    }
    fn scientific(&self, value: f64, precision: usize) -> String {
        let text = format!("{value:.precision$e}");
        let (number, power) = text.split_once('e').unwrap_or((&text, "0"));
        self.point(number.into(), precision) + &exponent(power.parse().unwrap_or(0), self.exponent_digits())
    }
    fn shortest(&self, value: f64, precision: usize) -> String {
        let text = format!("{value:.*e}", precision - 1);
        let exponent: i32 = text.split_once('e').and_then(|(_, e)| e.parse().ok()).unwrap_or(0);
        let cut = |text: String| -> String {
            if self.alternate || !text.contains('.') {
                return text;
            }
            text.trim_end_matches('0').trim_end_matches('.').into()
        };
        if exponent < -4 || exponent >= precision as i32 {
            let text = self.scientific(value, precision - 1);
            let (number, exponent) = text.split_once('e').unwrap_or((&text, "+000"));
            return format!("{}e{exponent}", cut(number.into()));
        }
        let after = (precision as i32 - 1 - exponent) as usize;
        cut(self.point(format!("{value:.after$}"), after))
    }
}

/// Baut den fertigen Text. `None` bei einem ungültigen Formattext.
pub unsafe fn build(format: &[u8], values: *const nt::Word, style: Style) -> Option<Vec<u8>> {
    let (mut out, mut values, mut i) = (Vec::new(), Values::new(values), 0);
    while i < format.len() {
        let c = format[i];
        i += 1;
        if c != b'%' {
            out.push(c);
            continue;
        }
        let mut options = Options { style, ..Options::default() };
        if style.numbered {
            values.choose(format, &mut i);
        }
        while let Some(&flag) = format.get(i) {
            match flag {
                b'-' => options.left = true,
                b'+' => options.plus = true,
                b' ' => options.space = true,
                b'#' => options.alternate = true,
                b'0' => options.zero = true,
                _ => break,
            }
            i += 1;
        }
        let mut number = |i: &mut usize| -> i64 {
            if format.get(*i) == Some(&b'*') {
                *i += 1;
                if !style.numbered {
                    return i64::from(values.next() as i32);
                }
                let value = values.at;
                values.choose(format, i);
                let number = i64::from(values.next() as i32);
                // Mit Nummer ist der Wert selbst noch nicht verbraucht.
                if format.get(*i - 1) == Some(&b'$') {
                    values.at = value;
                }
                return number;
            }
            let mut value = 0i64;
            while let Some(digit) = format.get(*i).filter(|c| c.is_ascii_digit()) {
                value = (value * 10 + i64::from(digit - b'0')).min(LIMIT as i64);
                *i += 1;
            }
            value
        };
        let width = number(&mut i);
        options.left |= width < 0;
        options.width = (width.unsigned_abs() as usize).min(LIMIT);
        if format.get(i) == Some(&b'.') {
            i += 1;
            let precision = number(&mut i);
            options.precision = usize::try_from(precision).ok().map(|p| p.min(LIMIT));
        }
        // Größe in Byte. `long` ist bei Windows nur 4 Byte groß.
        let (mut size, mut wide, mut narrow) = (4, false, false);
        loop {
            match format.get(i..) {
                Some([b'I', b'6', b'4', ..]) => {
                    size = 8;
                    i += 3;
                }
                Some([b'I', b'3', b'2', ..]) => i += 3,
                Some([b'l', b'l', ..]) => {
                    size = 8;
                    i += 2;
                }
                Some([b'h', b'h', ..]) if !style.old => {
                    size = 1;
                    i += 2;
                }
                Some([b'h', ..]) => {
                    (size, narrow) = (2, true);
                    i += 1;
                }
                Some([b'l' | b'w', ..]) => {
                    wide = true;
                    i += 1;
                }
                Some([c @ (b'I' | b'z' | b't' | b'j'), ..]) => {
                    size = if *c == b'j' { 8 } else { size_of::<usize>() };
                    i += 1;
                }
                Some([b'L', ..]) => i += 1,
                _ => break,
            }
        }
        let kind = *format.get(i)?;
        i += 1;
        match kind {
            b'%' => out.push(b'%'),
            b'd' | b'i' => {
                let value = values.next_of(size);
                let value = match size {
                    1 => i64::from(value as i8),
                    2 => i64::from(value as i16),
                    4 => i64::from(value as i32),
                    _ => value as i64,
                };
                options.integer(&mut out, options.sign(value < 0), format!("{}", value.unsigned_abs()));
            }
            b'u' | b'x' | b'X' | b'o' => {
                let value = values.next_of(size) & u64::MAX >> (64 - 8 * size);
                let (prefix, digits) = match kind {
                    b'u' => ("", format!("{value}")),
                    b'x' => ("0x", format!("{value:x}")),
                    b'X' => ("0X", format!("{value:X}")),
                    _ if options.alternate && value != 0 => ("", format!("0{value:o}")),
                    _ => ("", format!("{value:o}")),
                };
                let prefix = if options.alternate && value != 0 { prefix } else { "" };
                options.integer(&mut out, prefix, digits);
            }
            b'p' => options.put(&mut out, "", format!("{:0digits$X}", values.next(), digits = 2 * size_of::<usize>()).as_bytes(), false),
            b'c' | b'C' => {
                let value = values.next();
                if wide || (kind == b'C') != style.swapped && !narrow {
                    let c = char::from_u32(u32::from(value as u16)).unwrap_or('\u{fffd}');
                    options.put(&mut out, "", c.encode_utf8(&mut [0; 4]).as_bytes(), false);
                } else {
                    options.put(&mut out, "", &[value as u8], false);
                }
            }
            b's' | b'S' => {
                let pointer = values.next();
                let limit = options.precision.unwrap_or(usize::MAX);
                if pointer == 0 {
                    options.put(&mut out, "", &b"(null)"[..limit.min(6)], false);
                } else if wide || (kind == b'S') != style.swapped && !narrow {
                    let start = pointer as *const u16;
                    let units = core::slice::from_raw_parts(start, string::wcsnlen(start, limit));
                    let bytes: Vec<u8> = text::utf8(text::from_utf16(units)).collect();
                    let limit = if style.wide { usize::MAX } else { limit };
                    let mut end = bytes.len().min(limit);
                    while end < bytes.len() && bytes[end] & 0xc0 == 0x80 {
                        end -= 1; // kein halbes Zeichen
                    }
                    options.put(&mut out, "", &bytes[..end], false);
                } else {
                    // Nur bis zur Genauigkeit lesen, dahinter muss keine 0 stehen.
                    let start = pointer as *const u8;
                    let bytes = core::slice::from_raw_parts(start, string::strnlen(start, limit));
                    options.put(&mut out, "", bytes, false);
                }
            }
            b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A' => {
                options.float(&mut out, f64::from_bits(values.next_full()), kind);
            }
            // `%n` schreibt in den Speicher und ist ein bekanntes Einfallstor. Auch bei
            // Microsoft ist es abgeschaltet.
            _ => {
                set_errno(code::EINVAL);
                return None;
            }
        }
    }
    Some(out)
}

#[bridge::export]
pub unsafe extern "C" fn vfprintf(stream: *mut file::File, format: *const u8, values: *const nt::Word) -> i32 {
    let Some(text) = build(text::slice(format), values, Style::OLD) else { return -1 };
    if file::put(stream, &text) { text.len() as i32 } else { -1 }
}
#[bridge::export]
pub unsafe extern "C" fn vprintf(format: *const u8, values: *const nt::Word) -> i32 {
    vfprintf(file::output(), format, values)
}
/// Ohne 0 am Ende, wenn es genau passt, und -1, wenn es nicht passt. So steht es in der Doku.
#[bridge::export]
pub unsafe extern "C" fn _vsnprintf(buffer: *mut u8, size: usize, format: *const u8, values: *const nt::Word) -> i32 {
    let Some(text) = build(text::slice(format), values, Style::OLD) else { return -1 };
    if buffer.is_null() && size == 0 {
        return text.len() as i32;
    }
    let used = text.len().min(size);
    core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, used);
    if used < size {
        buffer.add(used).write(0);
    } else {
        set_errno(code::ERANGE);
    }
    if text.len() > size { -1 } else { text.len() as i32 }
}
#[bridge::export]
pub unsafe extern "C" fn vsprintf(buffer: *mut u8, format: *const u8, values: *const nt::Word) -> i32 {
    _vsnprintf(buffer, usize::MAX >> 1, format, values)
}

// Dasselbe für breite Zeichen und unter den neuen Namen der `ucrtbase`

const NO_END_NEEDED: u64 = 1;
const C99: u64 = 2;
const SWAPPED: u64 = 4;
const THREE_DIGITS: u64 = 16;
// Nur hier, kennt Microsoft nicht:
const NUMBERED: u64 = 1 << 32;
const BEFORE: u64 = 1 << 33;
const OLD: u64 = THREE_DIGITS | BEFORE;
const OLD_WIDE: u64 = SWAPPED | OLD;
fn style(options: nt::Full, wide: bool) -> Style {
    Style { wide, swapped: wide && options & SWAPPED != 0, short: options & THREE_DIGITS == 0,
        numbered: options & NUMBERED != 0, old: options & BEFORE != 0 }
}
unsafe fn wide_format(format: *const u16) -> Vec<u8> {
    text::utf8(text::from_utf16(text::slice(format))).collect()
}
/// Legt Text in einen Puffer. Zu lang: nach C99 die nötige Länge, sonst -1.
unsafe fn deliver<T: Copy + Default>(text: &[T], buffer: *mut T, size: usize, options: u64) -> i32 {
    let length = text.len() as i32;
    if buffer.is_null() || size == 0 {
        // Nur nach der Länge gefragt
        return if buffer.is_null() || options & C99 != 0 { length } else { -1 };
    }
    let fits = text.len() < size;
    let end = if fits || options & NO_END_NEEDED != 0 { text.len().min(size) } else { size - 1 };
    core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, end);
    if end < size {
        buffer.add(end).write(T::default());
    } else if options & BEFORE != 0 {
        set_errno(code::ERANGE);
    }
    match options {
        _ if fits || options & C99 != 0 => length,
        _ if options & NO_END_NEEDED != 0 && text.len() == size => length,
        _ => -1,
    }
}
#[bridge::export]
pub unsafe extern "C" fn __stdio_common_vsprintf(options: nt::Full, buffer: *mut u8, size: usize, format: *const u8,
    _locale: u64, values: *const nt::Word) -> i32 {
    let Some(text) = build(text::slice(format), values, style(options, false)) else { return -1 };
    deliver(&text, buffer, size, options)
}
#[bridge::export]
pub unsafe extern "C" fn __stdio_common_vswprintf(options: nt::Full, buffer: *mut u16, size: usize, format: *const u16,
    _locale: u64, values: *const nt::Word) -> i32 {
    let Some(text) = build(&wide_format(format), values, style(options, true)) else { return -1 };
    let units: Vec<u16> = text::utf16(text::from_utf8(&text)).collect();
    deliver(&units, buffer, size, options)
}
#[bridge::export]
pub unsafe extern "C" fn __stdio_common_vfprintf(options: nt::Full, stream: *mut file::File, format: *const u8,
    _locale: u64, values: *const nt::Word) -> i32 {
    let Some(text) = build(text::slice(format), values, style(options, false)) else { return -1 };
    if file::put(stream, &text) { text.len() as i32 } else { -1 }
}
#[bridge::export]
pub unsafe extern "C" fn __stdio_common_vfwprintf(options: nt::Full, stream: *mut file::File, format: *const u16,
    _locale: u64, values: *const nt::Word) -> i32 {
    let Some(text) = build(&wide_format(format), values, style(options, true)) else { return -1 };
    if file::put(stream, &text) { text::utf16(text::from_utf8(&text)).count() as i32 } else { -1 }
}
/// Diese beiden prüfen nur strenger, ob das Format stimmt.
#[bridge::export]
pub unsafe extern "C" fn __stdio_common_vfprintf_s(options: nt::Full, stream: *mut file::File, format: *const u8, locale: u64, values: *const nt::Word) -> i32 {
    __stdio_common_vfprintf(options, stream, format, locale, values)
}
#[bridge::export]
pub unsafe extern "C" fn __stdio_common_vfwprintf_s(options: nt::Full, stream: *mut file::File, format: *const u16, locale: u64, values: *const nt::Word) -> i32 {
    __stdio_common_vfwprintf(options, stream, format, locale, values)
}
/// Mit Längenprüfung: Passt es nicht, ist das Ziel leer und das Ergebnis -1.
macro_rules! checked {
    ($($name:ident $cut:ident $plain:ident $kind:ty;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $name(options: nt::Full, buffer: *mut $kind, size: usize, format: *const $kind,
            locale: u64, values: *const nt::Word) -> i32 {
            $cut(options, buffer, size, usize::MAX - 1, format, locale, values)
        }
        /// `most` = höchstens so viele Zeichen, -1 = so viele wie passen
        #[bridge::export]
        pub unsafe extern "C" fn $cut(options: nt::Full, buffer: *mut $kind, size: usize, most: usize,
            format: *const $kind, locale: u64, values: *const nt::Word) -> i32 {
            if buffer.is_null() || size == 0 {
                set_errno(code::EINVAL);
                return -1;
            }
            let room = size.min(most.saturating_add(1));
            let options = options & !(NO_END_NEEDED | C99);
            let used = $plain(options, buffer, room, format, locale, values);
            if used < 0 && most >= size && most != usize::MAX {
                buffer.write(0);
                set_errno(code::ERANGE);
            }
            used
        }
    )* };
}
checked! {
    __stdio_common_vsprintf_s __stdio_common_vsnprintf_s __stdio_common_vsprintf u8;
    __stdio_common_vswprintf_s __stdio_common_vsnwprintf_s __stdio_common_vswprintf u16;
}
#[bridge::export]
pub unsafe extern "C" fn vfwprintf(stream: *mut file::File, format: *const u16, values: *const nt::Word) -> i32 {
    __stdio_common_vfwprintf(OLD_WIDE, stream, format, 0, values)
}
#[bridge::export]
pub unsafe extern "C" fn vwprintf(format: *const u16, values: *const nt::Word) -> i32 {
    vfwprintf(file::output(), format, values)
}
#[bridge::export]
pub unsafe extern "C" fn _vsnwprintf(buffer: *mut u16, size: usize, format: *const u16, values: *const nt::Word) -> i32 {
    __stdio_common_vswprintf(NO_END_NEEDED | OLD_WIDE, buffer, size, format, 0, values)
}
/// Die alte Fassung ohne Größe
#[bridge::export]
pub unsafe extern "C" fn vswprintf(buffer: *mut u16, format: *const u16, values: *const nt::Word) -> i32 {
    _vsnwprintf(buffer, usize::MAX >> 2, format, values)
}
#[bridge::export]
pub unsafe extern "C" fn _vscprintf(format: *const u8, values: *const nt::Word) -> i32 {
    _vsnprintf(core::ptr::null_mut(), 0, format, values)
}
#[bridge::export]
pub unsafe extern "C" fn _vscwprintf(format: *const u16, values: *const nt::Word) -> i32 {
    _vsnwprintf(core::ptr::null_mut(), 0, format, values)
}
#[bridge::export]
pub unsafe extern "C" fn vsprintf_s(buffer: *mut u8, size: usize, format: *const u8, values: *const nt::Word) -> i32 {
    __stdio_common_vsprintf_s(OLD, buffer, size, format, 0, values)
}
#[bridge::export]
pub unsafe extern "C" fn vswprintf_s(buffer: *mut u16, size: usize, format: *const u16, values: *const nt::Word) -> i32 {
    __stdio_common_vswprintf_s(OLD_WIDE, buffer, size, format, 0, values)
}

/// Funktionen mit beliebig vielen Werten kann Rust nicht anbieten. Sie legen ihre
/// Register auf den Stapel zu den übrigen Werten und rufen die Fassung mit Zeiger auf. `rax` heißt: Der
/// Zeiger ist dort der fünfte Parameter und steht auf dem Stapel.
#[cfg(target_arch = "x86")]
macro_rules! variadic {
    ($($name:literal $target:ident $register:literal $offset:literal;)*) => {
        $(core::arch::global_asm!(
            concat!(".globl _", $name),
            concat!("_", $name, ":"),
            "push ebp",
            "mov ebp, esp",
            // Hier liegen schon alle Werte auf dem Stapel, je 4 statt 8 Byte. Das Register sagt nur, wie viele feste es sind.
            concat!("lea eax, [ebp + 4 + ", $offset, " / 2]"),
            "push eax",
            concat!(".ifc ", $register, ", rax"),
            "push dword ptr [ebp + 20]",
            "push dword ptr [ebp + 16]",
            ".endif",
            concat!(".ifc ", $register, ", r9"),
            "push dword ptr [ebp + 16]",
            ".endif",
            concat!(".ifnc ", $register, ", rdx"),
            "push dword ptr [ebp + 12]",
            ".endif",
            "push dword ptr [ebp + 8]",
            "call {target}",
            "mov esp, ebp",
            "pop ebp",
            "ret",
            target = sym $target,
        );)*
    };
}
#[cfg(not(target_arch = "x86"))]
macro_rules! variadic {
    ($($name:literal $target:ident $register:literal $offset:literal;)*) => {
        $(core::arch::global_asm!(
            concat!(".globl ", $name),
            concat!(".seh_proc ", $name),
            concat!($name, ":"),
            "mov [rsp + 8], rcx",
            "mov [rsp + 16], rdx",
            "mov [rsp + 24], r8",
            "mov [rsp + 32], r9",
            "sub rsp, 40",
            ".seh_stackalloc 40",
            ".seh_endprologue",
            concat!("lea ", $register, ", [rsp + 40 + ", $offset, "]"),
            "mov [rsp + 32], rax",
            "call {target}",
            "add rsp, 40",
            "ret",
            ".seh_endproc",
            target = sym $target,
        );)*
    };
}
pub(crate) use variadic;
variadic! {
    "printf" vprintf "rdx" 16;
    "fprintf" vfprintf "r8" 24;
    "sprintf" vsprintf "r8" 24;
    "_snprintf" _vsnprintf "r9" 32;
    "wprintf" vwprintf "rdx" 16;
    "fwprintf" vfwprintf "r8" 24;
    "_snwprintf" _vsnwprintf "r9" 32;
    "swprintf" vswprintf "r8" 24;
    "_scprintf" _vscprintf "rdx" 16;
    "_scwprintf" _vscwprintf "rdx" 16;
    "sprintf_s" vsprintf_s "r9" 32;
    "swprintf_s" vswprintf_s "r9" 32;
}

// Die Fassungen von 2013: mit Region (`_l`), Längenprüfung (`_s`), Nummern (`_p`) und für die Konsole (`c`)

macro_rules! variants {
    ($($name:ident($($value:ident: $kind:ty),*) $target:ident($($given:expr),*);)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $name($($value: $kind),*, values: *const nt::Word) -> i32 {
            $target($($given),*, values)
        }
    )* };
}
variants! {
    _vsnprintf_s(to: *mut u8, room: usize, most: usize, format: *const u8)
        __stdio_common_vsnprintf_s(OLD, to, room, most, format, 0);
    _vsnwprintf_s(to: *mut u16, room: usize, most: usize, format: *const u16)
        __stdio_common_vsnwprintf_s(OLD_WIDE, to, room, most, format, 0);
    _vsnprintf_c(to: *mut u8, room: usize, format: *const u8) vsprintf_s(to, room, format);
    _vswprintf_c(to: *mut u16, room: usize, format: *const u16) vswprintf_s(to, room, format);
    _vsprintf_p(to: *mut u8, room: usize, format: *const u8) __stdio_common_vsprintf_s(OLD | NUMBERED, to, room, format, 0);
    _vswprintf_p(to: *mut u16, room: usize, format: *const u16)
        __stdio_common_vswprintf_s(OLD_WIDE | NUMBERED, to, room, format, 0);
    _vfprintf_p(to: *mut file::File, format: *const u8) __stdio_common_vfprintf(OLD | NUMBERED, to, format, 0);
    _vfwprintf_p(to: *mut file::File, format: *const u16) __stdio_common_vfwprintf(OLD_WIDE | NUMBERED, to, format, 0);
    _vprintf_p(format: *const u8) _vfprintf_p(file::output(), format);
    _vwprintf_p(format: *const u16) _vfwprintf_p(file::output(), format);
    _vscprintf_p(format: *const u8) __stdio_common_vsprintf(OLD | NUMBERED, null_mut(), 0, format, 0);
    _vscwprintf_p(format: *const u16) __stdio_common_vswprintf(OLD_WIDE | NUMBERED, null_mut(), 0, format, 0);
}
#[bridge::export]
pub unsafe extern "C" fn _vcprintf(format: *const u8, values: *const nt::Word) -> i32 {
    let Some(text) = build(text::slice(format), values, style(OLD, false)) else { return -1 };
    if keys::show(&text) { text.len() as i32 } else { -1 }
}
#[bridge::export]
pub unsafe extern "C" fn _vcwprintf(format: *const u16, values: *const nt::Word) -> i32 {
    let Some(text) = build(&wide_format(format), values, style(OLD_WIDE, true)) else { return -1 };
    if keys::show(&text) { text::utf16(text::from_utf8(&text)).count() as i32 } else { -1 }
}

/// Mit Region vor den Werten. Es gibt nur eine, sie fällt also weg.
macro_rules! with_locale {
    ($($name:ident $target:ident($($value:ident: $kind:ty),*);)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $name($($value: $kind),*, _locale: u64, values: *const nt::Word) -> i32 {
            $target($($value),*, values)
        }
    )* };
}
with_locale! {
    _vprintf_l vprintf(format: *const u8); _vwprintf_l vwprintf(format: *const u16);
    _vprintf_s_l vprintf(format: *const u8); _vwprintf_s_l vwprintf(format: *const u16);
    _vprintf_p_l _vprintf_p(format: *const u8); _vwprintf_p_l _vwprintf_p(format: *const u16);
    _vfprintf_l vfprintf(to: *mut file::File, format: *const u8);
    _vfwprintf_l vfwprintf(to: *mut file::File, format: *const u16);
    _vfprintf_s_l vfprintf(to: *mut file::File, format: *const u8);
    _vfwprintf_s_l vfwprintf(to: *mut file::File, format: *const u16);
    _vfprintf_p_l _vfprintf_p(to: *mut file::File, format: *const u8);
    _vfwprintf_p_l _vfwprintf_p(to: *mut file::File, format: *const u16);
    _vsprintf_l vsprintf(to: *mut u8, format: *const u8);
    _vswprintf_l vswprintf(to: *mut u16, format: *const u16);
    _vsprintf_s_l vsprintf_s(to: *mut u8, room: usize, format: *const u8);
    _vswprintf_s_l vswprintf_s(to: *mut u16, room: usize, format: *const u16);
    _vsprintf_p_l _vsprintf_p(to: *mut u8, room: usize, format: *const u8);
    _vswprintf_p_l _vswprintf_p(to: *mut u16, room: usize, format: *const u16);
    _vsnprintf_l _vsnprintf(to: *mut u8, room: usize, format: *const u8);
    _vsnwprintf_l _vsnwprintf(to: *mut u16, room: usize, format: *const u16);
    _vsnprintf_c_l _vsnprintf_c(to: *mut u8, room: usize, format: *const u8);
    _vswprintf_c_l _vswprintf_c(to: *mut u16, room: usize, format: *const u16);
    _vsnprintf_s_l _vsnprintf_s(to: *mut u8, room: usize, most: usize, format: *const u8);
    _vsnwprintf_s_l _vsnwprintf_s(to: *mut u16, room: usize, most: usize, format: *const u16);
    _vscprintf_l _vscprintf(format: *const u8); _vscwprintf_l _vscwprintf(format: *const u16);
    _vscprintf_p_l _vscprintf_p(format: *const u8); _vscwprintf_p_l _vscwprintf_p(format: *const u16);
    _vcprintf_l _vcprintf(format: *const u8); _vcwprintf_l _vcwprintf(format: *const u16);
}
variadic! {
    "_printf_l" vprintf "rdx" 24;
    "_wprintf_l" vwprintf "rdx" 24;
    "_fprintf_l" vfprintf "r8" 32;
    "_fwprintf_l" vfwprintf "r8" 32;
    "_sprintf_l" vsprintf "r8" 32;
    "_swprintf_l" vswprintf "r8" 32;
    "_snprintf_l" _vsnprintf "r9" 40;
    "_snwprintf_l" _vsnwprintf "r9" 40;
    "_scprintf_l" _vscprintf "rdx" 24;
    "_scwprintf_l" _vscwprintf "rdx" 24;
    "_printf_s_l" vprintf "rdx" 24;
    "_wprintf_s_l" vwprintf "rdx" 24;
    "_fprintf_s_l" vfprintf "r8" 32;
    "_fwprintf_s_l" vfwprintf "r8" 32;
    "_sprintf_s_l" vsprintf_s "r9" 40;
    "_swprintf_s_l" vswprintf_s "r9" 40;
    "_snprintf_s" _vsnprintf_s "rax" 40;
    "_snprintf_s_l" _vsnprintf_s "rax" 48;
    "_snwprintf_s" _vsnwprintf_s "rax" 40;
    "_snwprintf_s_l" _vsnwprintf_s "rax" 48;
    "_snprintf_c" _vsnprintf_c "r9" 32;
    "_snprintf_c_l" _vsnprintf_c "r9" 40;
    "_swprintf_c" _vswprintf_c "r9" 32;
    "_swprintf_c_l" _vswprintf_c "r9" 40;
    "_printf_p" _vprintf_p "rdx" 16;
    "_printf_p_l" _vprintf_p "rdx" 24;
    "_wprintf_p" _vwprintf_p "rdx" 16;
    "_wprintf_p_l" _vwprintf_p "rdx" 24;
    "_fprintf_p" _vfprintf_p "r8" 24;
    "_fprintf_p_l" _vfprintf_p "r8" 32;
    "_fwprintf_p" _vfwprintf_p "r8" 24;
    "_fwprintf_p_l" _vfwprintf_p "r8" 32;
    "_sprintf_p" _vsprintf_p "r9" 32;
    "_sprintf_p_l" _vsprintf_p "r9" 40;
    "_swprintf_p" _vswprintf_p "r9" 32;
    "_swprintf_p_l" _vswprintf_p "r9" 40;
    "_scprintf_p" _vscprintf_p "rdx" 16;
    "_scprintf_p_l" _vscprintf_p "rdx" 24;
    "_scwprintf_p" _vscwprintf_p "rdx" 16;
    "_scwprintf_p_l" _vscwprintf_p "rdx" 24;
    "_cprintf" _vcprintf "rdx" 16;
    "_cprintf_l" _vcprintf "rdx" 24;
    "_cwprintf" _vcwprintf "rdx" 16;
    "_cwprintf_l" _vcwprintf "rdx" 24;
}
