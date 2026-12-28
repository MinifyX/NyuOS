// SPDX-License-Identifier: GPL-2.0-or-later
//! `FormatMessage`: Meldungen des Systems und eigene Vorlagen mit Platzhaltern wie `%1` und `%1!08x!`
use crate::*;
use alloc::string::String;
use core::ptr::{null, null_mut};

const ALLOCATE: u32 = 0x100;
const IGNORE_INSERTS: u32 = 0x200;
const FROM_STRING: u32 = 0x400;
const FROM_MODULE: u32 = 0x800;
const FROM_SYSTEM: u32 = 0x1000;
const ARGUMENT_ARRAY: u32 = 0x2000;
const INVALID_PARAMETER: u32 = 87;
const NO_MESSAGE: u32 = 317;
const EMPTY: u32 = 235; // ERROR_NO_WORK_DONE
const NO_RESOURCES: u32 = 1812;
/// Wer eine kaputte Vorlage mitbringt, soll nicht den ganzen Speicher füllen.
const LONGEST: usize = 1 << 20;

fn system_message(code: u32) -> Option<String> {
    // Fehler von Windows, als HRESULT verpackt
    let plain = if code >> 16 == 0x8007 { code & 0xffff } else { code };
    let text = match plain {
        0 => "Der Vorgang wurde erfolgreich beendet.",
        2 => "Datei nicht gefunden.",
        3 => "Ordner nicht gefunden.",
        5 => "Zugriff verweigert.",
        6 => "Ungültiges Handle.",
        8 | 14 => "Zu wenig Speicher.",
        19 => "Der Datenträger ist schreibgeschützt.",
        38 => "Das Dateiende ist erreicht.",
        50 => "Das wird noch nicht unterstützt.",
        87 => "Falscher Parameter.",
        122 => "Der Puffer ist zu klein.",
        123 => "Ungültiger Name.",
        126 => "Bibliothek nicht gefunden.",
        127 => "Funktion nicht gefunden.",
        183 => "Die Datei gibt es schon.",
        193 => "Kein gültiges Programm.",
        206 => "Der Pfad ist zu lang.",
        267 => "Kein Ordner.",
        32 => "Die Datei ist gerade in Benutzung.",
        112 => "Der Datenträger ist voll.",
        145 => "Der Ordner ist nicht leer.",
        225 | 226 => "Der Virenschutz hat eine Bedrohung blockiert.",
        1260 => "Der Virenschutz konnte die Datei nicht prüfen.",
        740 => "Das Programm braucht Administratorrechte.",
        1223 => "Der Vorgang wurde abgebrochen.",
        487 => "Ungültige Adresse.",
        1051 => "Andere Dienste, die noch laufen, brauchen diesen Dienst.",
        1052 => "Diesen Auftrag nimmt der Dienst nicht an.",
        1053 => "Der Dienst hat nicht rechtzeitig geantwortet.",
        1056 => "Der Dienst läuft schon.",
        1057 => "Dieses Konto gibt es nicht, oder Dienste dürfen es nicht benutzen.",
        1058 => "Der Dienst ist ausgeschaltet.",
        1059 => "Die Dienste würden sich im Kreis brauchen.",
        1060 => "Diesen Dienst gibt es nicht.",
        1061 => "Der Dienst nimmt gerade keine Aufträge an.",
        1062 => "Der Dienst läuft nicht.",
        1063 => "Das Programm wurde nicht als Dienst gestartet.",
        1067 => "Der Dienst ist abgestürzt.",
        1068 => "Ein Dienst, den dieser braucht, ließ sich nicht starten.",
        1072 => "Der Dienst wird gelöscht, sobald ihn niemand mehr offen hat.",
        1073 => "Diesen Dienst gibt es schon.",
        1075 => "Ein Dienst, den dieser braucht, fehlt.",
        1077 => "Der Dienst lief seit dem Start des PCs noch nicht.",
        1078 => "Den Namen hat schon ein anderer Dienst.",
        1083 => "Das Programm kennt diesen Dienst nicht.",
        1115 => "Der PC geht gerade aus.",
        1722 => "Die Gegenstelle ist nicht zu erreichen.",
        _ => return Some(alloc::format!("Fehler {}.\r\n", if code >> 31 != 0 { alloc::format!("0x{code:08x}") } else { alloc::format!("{code}") })),
    };
    Some(alloc::format!("{text}\r\n"))
}

/// Meldung aus der Tabelle eines Programms: Abschnitte mit erster und letzter Nummer und der Stelle, an der ihre Texte anfangen
unsafe fn module_message(module: u64, code: u32) -> Result<Vec<u16>, u32> {
    const TABLE: *const u16 = 11 as *const u16;
    let module = if module == 0 { module::GetModuleHandleW(null()) } else { module };
    let found = resource::FindResourceW(module, 1 as *const u16, TABLE);
    let size = resource::SizeofResource(module, found) as usize;
    let place = resource::LockResource(resource::LoadResource(module, found)) as *const u8;
    if found.is_null() || place.is_null() {
        return Err(NO_RESOURCES);
    }
    let data = core::slice::from_raw_parts(place, size);
    let word = |at: usize| data.get(at..at + 4).map(|word| u32::from_le_bytes([word[0], word[1], word[2], word[3]]));
    let look = || {
        for block in 0..word(0)? as usize {
            let (first, last, mut at) = (word(4 + 12 * block)?, word(8 + 12 * block)?, word(12 + 12 * block)? as usize);
            if !(first..=last).contains(&code) {
                continue;
            }
            for _ in first..code {
                at += (word(at)? & 0xffff).max(4) as usize;
            }
            let head = word(at)?;
            let text = data.get(at + 4..at + (head & 0xffff) as usize)?;
            return Some(if head >> 16 & 1 != 0 {
                text.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).take_while(|&unit| unit != 0).collect()
            } else {
                let end = text.iter().position(|&byte| byte == 0).unwrap_or(text.len());
                text::utf16(text::from_utf8(&text[..end])).collect()
            });
        }
        None
    };
    look().ok_or(NO_MESSAGE)
}

/// Die Werte zum Einsetzen, als Feld oder so, wie eine Funktion mit beliebig vielen Werten sie bekommt
struct Values {
    first: *const nt::Word,
    /// Bei einem Feld zählt der Platz. Sonst holt Windows die Werte der Reihe nach ab und merkt sich, was schon da war.
    taken: Option<Vec<nt::Word>>,
    next: usize,
    last: usize,
}
impl Values {
    /// `None`: der nach dem letzten
    unsafe fn get(&mut self, number: Option<usize>) -> nt::Word {
        let number = number.unwrap_or(self.last + 1);
        let Some(taken) = &mut self.taken else {
            self.last = self.last.max(number);
            return self.first.add(number - 1).read();
        };
        while self.last < number {
            taken.truncate(self.last);
            taken.push(self.first.add(self.next).read());
            (self.next, self.last) = (self.next + 1, self.last + 1);
        }
        taken[number - 1]
    }
    /// Nach einer Breite aus den Werten zählt Windows sie nicht mit.
    fn forget(&mut self) {
        if self.taken.is_some() {
            self.last -= 1;
        }
    }
}
/// Ein Wert, so aufgeschrieben, wie es das Format zwischen den Ausrufezeichen sagt. Wie bei `printf`, nur ohne Kommazahlen.
unsafe fn insert(out: &mut Vec<u16>, format: &[u16], number: usize, values: &mut Values, narrow: bool) {
    let mut at = 0;
    let mut wanted = Some(number);
    let peek = |at: usize| format.get(at).map_or('\0', |&unit| char::from_u32(unit.into()).unwrap_or('\0'));
    let (mut left, mut plus, mut blank, mut sharp, mut zero) = (false, false, false, false, false);
    loop {
        match peek(at) {
            '-' => left = true,
            '+' => plus = true,
            ' ' => blank = true,
            '#' => sharp = true,
            '0' => zero = true,
            _ => break,
        }
        at += 1;
    }
    let count = |at: &mut usize, wanted: &mut Option<usize>, values: &mut Values| {
        if peek(*at) == '*' {
            *at += 1;
            return values.get(wanted.take()) as i32;
        }
        let mut sum = 0i32;
        while let Some(digit) = peek(*at).to_digit(10) {
            sum = sum.saturating_mul(10).saturating_add(digit as i32);
            *at += 1;
        }
        sum
    };
    let mut width = count(&mut at, &mut wanted, values);
    if width < 0 {
        (left, width) = (true, width.saturating_neg());
    }
    let mut precision = None;
    if peek(at) == '.' {
        at += 1;
        precision = usize::try_from(count(&mut at, &mut wanted, values)).ok();
    }
    if wanted.is_none() {
        values.forget();
    }
    // Wie breit der Wert ist
    let rest = String::from_utf16_lossy(&format[at..]);
    let pointer = 8 * size_of::<nt::Word>() as u32;
    let sizes = [("I64", 64), ("I32", 32), ("I", pointer), ("ll", 64), ("l", 32), ("hh", 8), ("h", 16), ("w", 0)];
    let (size, bits) = sizes.into_iter().find(|(size, _)| rest.starts_with(size)).unwrap_or(("", 32));
    let Some(kind) = rest[size.len()..].chars().next() else { return };
    let mut value = u64::from(values.get(wanted));
    if bits == 64 && pointer == 32 {
        value |= u64::from(values.get(None)) << 32;
    }
    let value = value;
    let (sign, body): (&str, Vec<u16>) = match kind {
        's' | 'S' | 'c' | 'C' => {
            let thin = match size {
                "h" => true,
                "l" | "w" => false,
                _ => narrow != (kind == 'S' || kind == 'C'),
            };
            let most = precision.unwrap_or(LONGEST);
            let text = match (matches!(kind, 'c' | 'C'), thin) {
                (true, _) => alloc::vec![value as u16],
                _ if value == 0 => "(null)".encode_utf16().take(most).collect(),
                // Bis zur Genauigkeit muss keine 0 kommen.
                (_, true) => {
                    let text = value as usize as *const u8;
                    let length = (0..most).take_while(|&i| text.add(i).read() != 0).count();
                    text::utf16(text::from_utf8(core::slice::from_raw_parts(text, length))).collect()
                }
                _ => {
                    let text = value as usize as *const u16;
                    (0..most).map(|i| text.add(i).read()).take_while(|&unit| unit != 0).collect()
                }
            };
            ("", text)
        }
        'd' | 'i' | 'u' | 'o' | 'x' | 'X' | 'p' => {
            let bits = if kind == 'p' { pointer } else { bits.max(8) };
            let shift = 64 - bits;
            let signed = ((value << shift) as i64) >> shift;
            let plain = value << shift >> shift;
            let digits = match kind {
                'd' | 'i' => alloc::format!("{}", signed.unsigned_abs()),
                'u' => alloc::format!("{plain}"),
                'o' => alloc::format!("{plain:o}"),
                'x' => alloc::format!("{plain:x}"),
                'X' => alloc::format!("{plain:X}"),
                _ => alloc::format!("{plain:0digits$X}", digits = pointer as usize / 4),
            };
            let sign = match kind {
                'd' | 'i' if signed < 0 => "-",
                'd' | 'i' if plus => "+",
                'd' | 'i' if blank => " ",
                'x' if sharp && plain != 0 => "0x",
                'X' if sharp && plain != 0 => "0X",
                'o' if sharp && plain != 0 => "0",
                _ => "",
            };
            zero &= precision.is_none() && !left;
            let digits = if precision == Some(0) && plain == 0 { String::new() } else { digits };
            let least = precision.unwrap_or(1).min(LONGEST);
            let zeros = least.saturating_sub(digits.len());
            (sign, core::iter::repeat_n(48, zeros).chain(digits.encode_utf16()).collect())
        }
        _ => return,
    };
    let fill = (width as usize).min(LONGEST).saturating_sub(sign.len() + body.len());
    let pad = |out: &mut Vec<u16>, here: bool, unit: u16| out.extend(core::iter::repeat_n(unit, if here { fill } else { 0 }));
    pad(out, !left && !zero, 32);
    out.extend(sign.encode_utf16());
    pad(out, !left && zero, 48);
    out.extend(body);
    pad(out, left, 32);
}

/// Zeilen mit fester Breite. Umbrochen wird an der letzten Lücke, und ohne eine mitten im Wort.
struct Lines {
    out: Vec<u16>,
    most: usize,
    column: usize,
    /// Anfang und Ende der letzten Lücke
    gap: Option<(usize, usize)>,
}
impl Lines {
    fn end(&mut self) {
        self.out.extend([13, 10]);
        (self.column, self.gap) = (0, None);
    }
    fn check(&mut self) {
        if self.column < self.most {
            return;
        }
        let Some((from, to)) = self.gap else { return self.end() };
        let rest = self.out.split_off(to);
        self.out.truncate(from);
        self.end();
        self.column = rest.len();
        self.out.extend(rest);
    }
    fn put(&mut self, unit: u16, columns: usize) {
        self.out.push(unit);
        self.column += columns;
        self.check();
    }
    fn blank(&mut self, unit: u16, columns: usize) {
        let at = self.out.len();
        self.gap = Some((self.gap.filter(|gap| gap.1 == at).map_or(at, |gap| gap.0), at + 1));
        self.put(unit, columns);
    }
}
unsafe fn fill(template: &[u16], flags: u32, arguments: *const nt::Word, narrow: bool) -> Result<Vec<u16>, u32> {
    let (width, keep) = (flags as usize & 0xff, flags & IGNORE_INSERTS != 0);
    let mut lines = Lines { out: Vec::new(), most: if matches!(width, 0 | 255) { usize::MAX } else { width }, column: 0, gap: None };
    let mut values = None;
    let mut at = 0;
    while let Some(&unit) = template.get(at) {
        at += 1;
        match char::from_u32(unit.into()).unwrap_or('\u{fffd}') {
            '%' => {
                let &next = template.get(at).ok_or(INVALID_PARAMETER)?;
                at += 1;
                match char::from_u32(next.into()).unwrap_or('\u{fffd}') {
                    '0' => break,
                    'n' => lines.end(),
                    'r' => {
                        lines.out.push(13);
                        (lines.column, lines.gap) = (0, None);
                    }
                    't' => lines.blank(9, 8),
                    'b' => lines.blank(32, 1),
                    '1'..='9' => {
                        let start = at - 1;
                        at += template[at..].iter().take(1).take_while(|&&unit| (48..58).contains(&unit)).count();
                        let digits = &template[start..at];
                        let number = digits.iter().fold(0, |sum, &unit| 10 * sum + usize::from(unit - 48));
                        let mut format: &[u16] = &[115];
                        if template.get(at) == Some(&33) {
                            let length = template[at + 1..].iter().position(|&unit| unit == 33).ok_or(INVALID_PARAMETER)?;
                            format = &template[at + 1..at + 1 + length];
                            at += length + 2;
                        }
                        let before = lines.out.len();
                        if keep {
                            let plain = format == [115];
                            lines.out.push(37);
                            lines.out.extend(if plain { digits } else { &template[start..at] });
                        } else {
                            if arguments.is_null() {
                                return Err(INVALID_PARAMETER);
                            }
                            let values = values.get_or_insert_with(|| match flags & ARGUMENT_ARRAY {
                                0 => Values { first: arguments.cast::<*const nt::Word>().read(), taken: Some(Vec::new()), next: 0, last: 0 },
                                _ => Values { first: arguments, taken: None, next: 0, last: 0 },
                            });
                            insert(&mut lines.out, format, number, values, narrow);
                        }
                        lines.column += lines.out.len() - before;
                        lines.check();
                    }
                    _ => {
                        if keep {
                            lines.put(37, 1);
                        }
                        lines.put(next, 1);
                    }
                }
            }
            '\r' | '\n' => {
                at += usize::from(unit == 13 && template.get(at) == Some(&10));
                if width == 0 { lines.end() } else { lines.blank(32, 1) }
            }
            ' ' => lines.blank(32, 1),
            _ => lines.put(unit, 1),
        }
        if lines.out.len() > LONGEST {
            return Err(8);
        }
    }
    Ok(lines.out)
}
unsafe fn format(flags: u32, source: u64, code: u32, arguments: *const nt::Word, narrow: bool) -> Result<Vec<u16>, u32> {
    let template = if flags & FROM_STRING != 0 {
        if narrow { wide(source as usize as *const u8) } else { text::slice(source as usize as *const u16).to_vec() }
    } else if flags & FROM_MODULE != 0 {
        match module_message(source, code) {
            Err(_) if flags & FROM_SYSTEM != 0 => system_message(code).ok_or(NO_MESSAGE)?.encode_utf16().collect(),
            other => other?,
        }
    } else if flags & FROM_SYSTEM != 0 {
        system_message(code).ok_or(NO_MESSAGE)?.encode_utf16().collect()
    } else {
        return Err(INVALID_PARAMETER);
    };
    let text = fill(&template, flags, arguments, narrow)?;
    // Eine leere Meldung hat bei Windows einen eigenen Fehler.
    if text.is_empty() { Err(EMPTY) } else { Ok(text) }
}
unsafe fn give_message<T: Copy + Default>(text: &[T], flags: u32, buffer: *mut T, size: u32) -> u32 {
    if flags & ALLOCATE != 0 {
        let place = memory::LocalAlloc(0, (text.len() + 1).max(size as usize) * size_of::<T>()).cast::<T>();
        if place.is_null() {
            return 0;
        }
        buffer.cast::<*mut T>().write_unaligned(place);
        return give(text, place, u32::MAX);
    }
    if size as usize <= text.len() {
        // Bei Text mit 16 Bit bleibt stehen, was passt.
        if size_of::<T>() == 2 && size > 0 {
            give(&text[..size as usize - 1], buffer, size);
        }
        return fail(ERROR_INSUFFICIENT_BUFFER) as u32;
    }
    give(text, buffer, size)
}
/// Windows löscht den Zeiger, bevor es anfängt.
unsafe fn clear<T>(flags: u32, buffer: *mut T) -> bool {
    if buffer.is_null() {
        return false;
    }
    if flags & ALLOCATE != 0 {
        buffer.cast::<*mut T>().write_unaligned(null_mut());
    }
    true
}
#[bridge::export]
pub unsafe extern "system" fn FormatMessageW(flags: u32, source: u64, code: u32, _language: u32, buffer: *mut u16, size: u32,
    arguments: *const nt::Word) -> u32 {
    if !clear(flags, buffer) {
        return fail(INVALID_PARAMETER) as u32;
    }
    match format(flags, source, code, arguments, false) {
        Ok(text) => give_message(&text, flags, buffer, size),
        Err(error) => {
            if error == EMPTY && flags & ALLOCATE == 0 && size > 0 {
                buffer.write(0);
            }
            fail(error) as u32
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn FormatMessageA(flags: u32, source: u64, code: u32, _language: u32, buffer: *mut u8, size: u32,
    arguments: *const nt::Word) -> u32 {
    if !clear(flags, buffer) {
        return fail(if flags & ALLOCATE != 0 { 8 } else { ERROR_INSUFFICIENT_BUFFER }) as u32;
    }
    match format(flags, source, code, arguments, true) {
        // Mehr als 64 KiB kann diese Fassung auch bei Windows nicht.
        Ok(text) if text.len() >= 0x7fff => fail(INVALID_PARAMETER) as u32,
        Ok(text) => give_message(&narrow(&text), flags, buffer, size),
        Err(error) => fail(error) as u32,
    }
}
