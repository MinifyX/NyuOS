// SPDX-License-Identifier: GPL-2.0-or-later
//! Zahlen lesen und schreiben: `num_get`, `num_put` und `numpunct`, das Zeichen und Namen dafür kennt.
use crate::{buf::Buf, facet::{give, Facet}, ios::{self, IosBase}, locale::{Info, Locale}, *};
use alloc::vec::Vec;

pub const PUT_POINTER: usize = 3;
pub const PUT_LONG_DOUBLE: usize = 4;
pub const PUT_F64: usize = 5;
pub const PUT_U64: usize = 6;
pub const PUT_I64: usize = 7;
pub const PUT_U32: usize = 8;
pub const PUT_I32: usize = 9;
pub const PUT_BOOL: usize = 10;

pub const GET_POINTER: usize = 3;
pub const GET_LONG_DOUBLE: usize = 4;
pub const GET_F64: usize = 5;
pub const GET_F32: usize = 6;
pub const GET_U64: usize = 7;
pub const GET_I64: usize = 8;
pub const GET_U32: usize = 9;
pub const GET_I32: usize = 10;
pub const GET_UINT: usize = 11;
pub const GET_U16: usize = 12;
pub const GET_BOOL: usize = 13;

const CATEGORY: usize = 4;

/// `ostreambuf_iterator`
#[repr(C)]
pub struct OutIter<K: Kind> {
    pub failed: bool,
    buffer: *mut Buf<K>,
}
impl<K: Kind> Clone for OutIter<K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K: Kind> Copy for OutIter<K> {}
impl<K: Kind> OutIter<K> {
    pub fn new(buffer: *mut Buf<K>) -> Self {
        OutIter { failed: false, buffer }
    }
    pub unsafe fn put(&mut self, c: K::Char) {
        if self.buffer.is_null() || buf::sputc(self.buffer, c) == K::EOF {
            self.failed = true;
        }
    }
    unsafe fn put_all(&mut self, text: &[K::Char]) {
        for &c in text {
            self.put(c);
        }
    }
    unsafe fn repeat(&mut self, c: K::Char, count: usize) {
        for _ in 0..count {
            self.put(c);
        }
    }
}
/// `istreambuf_iterator`. Ohne Puffer ist es das Ende.
#[repr(C)]
pub struct InIter<K: Kind> {
    buffer: *mut Buf<K>,
    got: bool,
    value: K::Char,
}
impl<K: Kind> Clone for InIter<K> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K: Kind> Copy for InIter<K> {}
impl<K: Kind> InIter<K> {
    pub fn new(buffer: *mut Buf<K>) -> Self {
        InIter { buffer, got: buffer.is_null(), value: K::Char::default() }
    }
    /// Das nächste Zeichen, am Ende nichts
    unsafe fn look(&mut self) -> Option<K::Char> {
        if !self.got {
            match self.buffer.is_null() {
                true => K::EOF,
                false => buf::sgetc(self.buffer),
            }
            .pipe(|c| if c == K::EOF { self.buffer = null_mut() } else { self.value = K::char(c) });
            self.got = true;
        }
        if self.buffer.is_null() { None } else { Some(self.value) }
    }
    /// Das nächste Zeichen vor `last`. Das ist sonst immer das Ende.
    pub unsafe fn peek(&mut self, last: &mut Self) -> Option<K::Char> {
        match (self.look(), last.look()) {
            (Some(c), None) => Some(c),
            _ => None,
        }
    }
    pub unsafe fn next(&mut self) {
        if self.buffer.is_null() || buf::sbumpc(self.buffer) == K::EOF {
            (self.buffer, self.got) = (null_mut(), true);
        } else {
            self.got = false;
        }
    }
}
trait Pipe: Sized {
    fn pipe<R>(self, work: impl FnOnce(Self) -> R) -> R {
        work(self)
    }
}
impl<T> Pipe for T {}

unsafe fn make_facet(table: usize) -> *mut Facet {
    new(Facet::new(table, 0))
}
pub unsafe fn make_put<K: Kind>() -> *mut Facet {
    make_facet(place::vt_num_put::<K>())
}
pub unsafe fn make_get<K: Kind>() -> *mut Facet {
    make_facet(place::vt_num_get::<K>())
}
pub unsafe fn make_punct<K: Kind>() -> *mut Facet {
    make_facet(place::vt_numpunct::<K>())
}
pub unsafe fn num_put<K: Kind>(locale: &Locale) -> *const u8 {
    locale.facet(place::id_num_put::<K>(), make_put::<K>)
}
pub unsafe fn num_get<K: Kind>(locale: &Locale) -> *const u8 {
    locale.facet(place::id_num_get::<K>(), make_get::<K>)
}

// ---- numpunct. Programme bringen die Klasse selbst mit, gerufen werden nur ihre virtuellen Funktionen. ----

pub unsafe extern "system" fn decimal_point<K: Kind>(_this: *const u8) -> K::Char {
    K::ascii(b'.')
}
pub unsafe extern "system" fn thousands_sep<K: Kind>(_this: *const u8) -> K::Char {
    K::ascii(b',')
}
pub unsafe extern "system" fn grouping<K: Kind>(_this: *const u8, result: *mut Text<u8>) -> *mut Text<u8> {
    result.write(Text::empty());
    result
}
unsafe fn name<K: Kind>(result: *mut Text<K::Char>, text: &[u8]) -> *mut Text<K::Char> {
    let text: Vec<K::Char> = text.iter().map(|&c| K::ascii(c)).collect();
    result.write(Text::new(&text));
    result
}
pub unsafe extern "system" fn falsename<K: Kind>(_this: *const u8, result: *mut Text<K::Char>) -> *mut Text<K::Char> {
    name::<K>(result, b"false")
}
pub unsafe extern "system" fn truename<K: Kind>(_this: *const u8, result: *mut Text<K::Char>) -> *mut Text<K::Char> {
    name::<K>(result, b"true")
}
const TRUE: usize = 7;
const FALSE: usize = 6;
/// Was die Region eines Stroms dazu sagt, auch wenn das Programm eine eigene Facette hat
pub struct Punctuation<K: Kind> {
    facet: *const u8,
    kind: core::marker::PhantomData<K>,
}
impl<K: Kind> Punctuation<K> {
    unsafe fn of(locale: *const Locale) -> Self {
        Punctuation { facet: (*locale).facet(place::id_numpunct::<K>(), make_punct::<K>), kind: core::marker::PhantomData }
    }
    unsafe fn char(&self, slot: usize) -> K::Char {
        facet::method::<this_call!(fn(*const u8) -> K::Char)>(self.facet, slot)(self.facet)
    }
    unsafe fn point(&self) -> K::Char {
        self.char(3)
    }
    unsafe fn separator(&self) -> K::Char {
        self.char(4)
    }
    unsafe fn text<C: Copy + Default>(&self, slot: usize) -> Vec<C> {
        let mut text = Text::<C>::empty();
        facet::method::<this_call!(fn(*const u8, *mut Text<C>) -> *mut Text<C>)>(self.facet, slot)(self.facet, &mut text);
        let copy = text.units().to_vec();
        text.destroy();
        copy
    }
    /// Größen der Gruppen von rechts, die letzte wiederholt sich. 127 oder 0 heißt: ab hier keine mehr.
    unsafe fn groups(&self) -> Vec<u8> {
        self.text(5)
    }
}

// ---- num_put ----

/// Setzt eine fertige Zahl aus der C-Bibliothek um: Trenner in den Teil von `start` bis `end`, eigenes Komma, Auffüllen.
/// `start` ist auch, wo bei `internal` aufgefüllt wird.
unsafe fn put_number<K: Kind>(mut target: OutIter<K>, ios: *mut IosBase, fill: K::Char, text: &[u8], start: usize,
    end: usize, point: Option<usize>) -> OutIter<K> {
    let locale = (*ios).locale;
    let facet = ctype::facet_of::<K>(&*locale);
    let punctuation = Punctuation::<K>::of(locale);
    let mut wide: Vec<K::Char> = text.iter().map(|&c| ctype::widen_one::<K>(facet, c)).collect();
    if let Some(point) = point {
        wide[point] = punctuation.point();
    }
    let groups = punctuation.groups();
    if groups.first().is_some_and(|&size| (1..127).contains(&size)) {
        let separator = punctuation.separator();
        let (mut at, mut group) = (end, 0);
        while (1..127).contains(&groups[group]) && usize::from(groups[group]) < at - start {
            at -= usize::from(groups[group]);
            wide.insert(at, separator);
            if groups.get(group + 1).is_some_and(|&size| size > 0) {
                group += 1;
            }
        }
    }
    let missing = missing(ios, wide.len());
    let (before, middle, after) = match (*ios).flags & ios::ADJUST {
        ios::LEFT => (0, 0, missing),
        ios::INTERNAL => (0, missing, 0),
        _ => (missing, 0, 0),
    };
    target.repeat(fill, before);
    target.put_all(&wide[..start]);
    target.repeat(fill, middle);
    target.put_all(&wide[start..]);
    (*ios).width = 0;
    target.repeat(fill, after);
    target
}
unsafe fn missing(ios: *const IosBase, length: usize) -> usize {
    usize::try_from((*ios).width).unwrap_or(0).saturating_sub(length)
}
fn sign(text: &[u8]) -> usize {
    matches!(text.first(), Some(b'+' | b'-')).into()
}
fn has_hex_mark(text: &[u8], at: usize) -> bool {
    text.get(at) == Some(&b'0') && matches!(text.get(at + 1), Some(b'x' | b'X'))
}
//= ?_Iput@{np}AEBA?AV{out}V32@AEAVios_base@2@~PEAD_K@Z
pub unsafe extern "system" fn put_integer_text<K: Kind>(_this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, text: *const u8, count: usize) -> *mut OutIter<K> {
    let target = &raw mut target;
    let text = core::slice::from_raw_parts(text, count);
    let mut start = sign(text);
    if (*ios).flags & ios::BASE == ios::HEX && has_hex_mark(text, start) {
        start += 2;
    }
    result.write(put_number(*target, ios, fill, text, start, count, None));
    result
}
//= 2015: ?_Fput@{np}AEBA?AV{out}V32@AEAVios_base@2@~PEBD_K@Z
pub unsafe extern "system" fn put_float_text<K: Kind>(_this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, text: *const u8, count: usize) -> *mut OutIter<K> {
    let target = &raw mut target;
    let text = core::slice::from_raw_parts(text, count);
    let mut start = sign(text);
    let hex = (*ios).flags & ios::FLOAT == ios::FLOAT;
    if hex && has_hex_mark(text, start) {
        start += 2;
    }
    let point = text.iter().position(|&c| c == b'.');
    let exponent = text.iter().position(|c| if hex { b"pP".contains(c) } else { b"eE".contains(c) });
    result.write(put_number(*target, ios, fill, text, start, point.or(exponent).unwrap_or(count), point));
    result
}
/// Setzt noch Nullen ein: vor dem Komma, direkt dahinter und am Ende der Ziffern. So viele Stellen kannte `printf`
/// damals nicht.
//= 2013: [DG] ?_Fput@{np}AEBA?AV{out}V32@AEAVios_base@2@~PEBD_K333@Z
//= 2013: [W] ?_Fput@{np}AEBA?AV{out}V32@AEAVios_base@2@~PEBD_K444@Z
#[cfg(old)]
pub unsafe extern "system" fn put_padded_text<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, text: *const u8, before: usize, after: usize, behind: usize, count: usize) -> *mut OutIter<K> {
    let target = &raw mut target;
    let text = core::slice::from_raw_parts(text, count);
    let marks: &[u8] = if (*ios).flags & ios::FLOAT == ios::FLOAT { b"pP" } else { b"eE" };
    let end = text.iter().position(|c| marks.contains(c)).unwrap_or(count);
    let point = text[..end].iter().position(|&c| c == b'.');
    let mut all = Vec::with_capacity(count + before + after + behind);
    let zeros = |all: &mut Vec<u8>, count: usize| all.resize(all.len() + count, b'0');
    all.extend(&text[..point.unwrap_or(end)]);
    zeros(&mut all, before);
    if let Some(point) = point {
        all.push(b'.');
        zeros(&mut all, after);
        all.extend(&text[point + 1..end]);
        zeros(&mut all, behind);
    }
    all.extend(&text[end..]);
    put_float_text(this, result, *target, ios, fill, all.as_ptr(), all.len())
}
//= ?_Put@{np}AEBA?AV{out}V32@PEB~_K@Z
pub unsafe extern "system" fn put_text<K: Kind>(_this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, text: *const K::Char,
    count: usize) -> *mut OutIter<K> {
    let target = &raw mut target;
    (*target).put_all(core::slice::from_raw_parts(text, count));
    result.write(*target);
    result
}
/// Text aus der C-Bibliothek ausgeben
//= 2010: ?_Putc@{np}AEBA?AV{out}V32@PEBD_K@Z
#[cfg(v2010)]
pub unsafe extern "system" fn put_narrow<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, text: *const u8,
    count: usize) -> *mut OutIter<K> {
    let target = &raw mut target;
    put_grouped(this, result, *target, text, count, K::Char::default())
}
/// Wo im Text eine 0 steht, kommt der Trenner hin. Ist er selbst 0, fällt sie weg.
//= 2010: ?_Putgrouped@{np}AEBA?AV{out}V32@PEBD_K~@Z
#[cfg(v2010)]
pub unsafe extern "system" fn put_grouped<K: Kind>(_this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, text: *const u8,
    count: usize, separator: K::Char) -> *mut OutIter<K> {
    let target = &raw mut target;
    for &c in core::slice::from_raw_parts(text, count) {
        match c {
            0 if separator == K::Char::default() => {}
            0 => (*target).put(separator),
            c => (*target).put(K::ascii(c)),
        }
    }
    result.write(*target);
    result
}
/// Wert einer Hexziffer oder -1. `zero`, `small` und `large` sind `0`, `a` und `A`.
//= 2010: [D] ?_Hexdig@{ng}AEBAHDDDD@Z
//= 2010: [W] ?_Hexdig@{ng}AEBAH_W000@Z
//= 2010: [G] ?_Hexdig@{ng}AEBAHGGGG@Z
#[cfg(v2010)]
pub unsafe extern "system" fn hex_digit<K: Kind>(_this: *const u8, digit: K::Char, zero: K::Char, small: K::Char, large: K::Char) -> i32 {
    let from = |first: K::Char, count: u32, value: u32| {
        let at = K::code(digit).wrapping_sub(K::code(first));
        (at < count).then_some((at + value) as i32)
    };
    from(zero, 10, 0).or(from(small, 6, 10)).or(from(large, 6, 10)).unwrap_or(-1)
}
//= ?_Rep@{np}AEBA?AV{out}V32@~_K@Z
pub unsafe extern "system" fn put_repeated<K: Kind>(_this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, c: K::Char,
    count: usize) -> *mut OutIter<K> {
    let target = &raw mut target;
    (*target).repeat(c, count);
    result.write(*target);
    result
}
/// Format für `printf`: Vorzeichen, `#`, dann die Größe aus `kind` und die Zahlenbasis. `kind` endet auf `d` oder `u`.
//= ?_Ifmt@{np}AEBAPEADPEADPEBDH@Z
pub unsafe extern "system" fn integer_format<K: Kind>(_this: *const u8, format: *mut u8, kind: *const u8, flags: i32) -> *mut u8 {
    let mut at = Appender(format);
    at.add(b'%');
    if flags & ios::SHOWPOS != 0 {
        at.add(b'+');
    }
    if flags & ios::SHOWBASE != 0 {
        at.add(b'#');
    }
    let kind = core::ffi::CStr::from_ptr(kind.cast()).to_bytes();
    let (&decimal, size) = kind.split_last().unwrap_or((&b'd', b""));
    size.iter().for_each(|&c| at.add(c));
    at.add(match flags & ios::BASE {
        ios::OCT => b'o',
        ios::HEX if flags & ios::UPPERCASE != 0 => b'X',
        ios::HEX => b'x',
        _ => decimal,
    });
    at.add(0);
    format
}
pub struct Appender(*mut u8);
impl Appender {
    unsafe fn add(&mut self, c: u8) {
        self.0.write(c);
        self.0 = self.0.add(1);
    }
}
//= ?_Ffmt@{np}AEBAPEADPEADDH@Z
pub unsafe extern "system" fn float_format<K: Kind>(_this: *const u8, format: *mut u8, size: u8, flags: i32) -> *mut u8 {
    let mut at = Appender(format);
    at.add(b'%');
    if flags & ios::SHOWPOS != 0 {
        at.add(b'+');
    }
    if flags & ios::SHOWPOINT != 0 {
        at.add(b'#');
    }
    at.add(b'.');
    at.add(b'*');
    if size != 0 {
        at.add(size);
    }
    let letter = match flags & ios::FLOAT {
        ios::FIXED => b'f',
        ios::SCIENTIFIC => b'e',
        ios::FLOAT => b'a',
        _ => b'g',
    };
    at.add(if flags & ios::UPPERCASE != 0 { letter.to_ascii_uppercase() } else { letter });
    at.add(0);
    format
}

/// Alle `do_put` gleich aufgebaut: die Zahl als Bits für `printf`
unsafe fn put_integer<K: Kind>(result: *mut OutIter<K>, target: *mut OutIter<K>, ios: *mut IosBase, fill: K::Char,
    kind: &core::ffi::CStr, value: Value) -> *mut OutIter<K> {
    let (mut format, mut text) = ([0; 16], [0; 72]);
    integer_format::<K>(null_mut(), format.as_mut_ptr(), kind.as_ptr().cast(), (*ios).flags);
    let count = print(&mut text, format.as_ptr(), &[value]);
    put_integer_text(null_mut(), result, *target, ios, fill, text.as_ptr(), count)
}
//= ?do_put@{np}MEBA?AV{out}V32@AEAVios_base@2@~J@Z
pub unsafe extern "system" fn do_put_i32<K: Kind>(_this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: i32) -> *mut OutIter<K> {
    let target = &raw mut target;
    put_integer(result, target, ios, fill, c"ld", Value::Word(value as usize))
}
//= ?do_put@{np}MEBA?AV{out}V32@AEAVios_base@2@~K@Z
pub unsafe extern "system" fn do_put_u32<K: Kind>(_this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: u32) -> *mut OutIter<K> {
    let target = &raw mut target;
    put_integer(result, target, ios, fill, c"lu", Value::Word(value as usize))
}
//= ?do_put@{np}MEBA?AV{out}V32@AEAVios_base@2@~_J@Z
pub unsafe extern "system" fn do_put_i64<K: Kind>(_this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: i64) -> *mut OutIter<K> {
    let target = &raw mut target;
    put_integer(result, target, ios, fill, c"I64d", Value::Full(value as u64))
}
//= ?do_put@{np}MEBA?AV{out}V32@AEAVios_base@2@~_K@Z
pub unsafe extern "system" fn do_put_u64<K: Kind>(_this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: u64) -> *mut OutIter<K> {
    let target = &raw mut target;
    put_integer(result, target, ios, fill, c"I64u", Value::Full(value))
}
//= ?do_put@{np}MEBA?AV{out}V32@AEAVios_base@2@~PEBX@Z
pub unsafe extern "system" fn do_put_pointer<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: usize) -> *mut OutIter<K> {
    let target = &raw mut target;
    let mut text = [0; 24];
    let count = print(&mut text, c"%p".as_ptr().cast(), &[Value::Word(value)]);
    put_integer_text(this, result, *target, ios, fill, text.as_ptr(), count)
}
//= ?do_put@{np}MEBA?AV{out}V32@AEAVios_base@2@~N@Z
//= ?do_put@{np}MEBA?AV{out}V32@AEAVios_base@2@~O@Z
pub unsafe extern "system" fn do_put_f64<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: f64) -> *mut OutIter<K> {
    let target = &raw mut target;
    let flags = (*ios).flags;
    // Ohne feste Schreibweise zählt die Genauigkeit alle Stellen, weniger als eine gibt es nicht.
    let precision = match (flags & ios::FLOAT, (*ios).precision) {
        // Bis 2013 galt 0 nur bei fester Schreibweise und mit Sechzehnerziffern.
        #[cfg(old)]
        (0 | ios::SCIENTIFIC, 0) => 6,
        #[cfg(not(old))]
        (ios::FLOAT, _) => 13,
        (_, ..0) => 6,
        #[cfg(not(old))]
        (0, 0) => 1,
        (_, wanted) => wanted.min(i32::MAX as i64 / 2),
    };
    #[cfg(old)]
    return put_limited(this, result, target, ios, fill, value, precision as usize);
    #[cfg(not(old))]
    {
        let mut format = [0; 16];
        float_format::<K>(this, format.as_mut_ptr(), 0, flags);
        // Vor dem Komma stehen höchstens 309 Stellen.
        let mut text = alloc::vec![0; precision as usize + 330];
        let values = [Value::Word(precision as usize), Value::Full(value.to_bits())];
        let count = print(&mut text, format.as_ptr(), &values);
        put_float_text(this, result, *target, ios, fill, text.as_ptr(), count)
    }
}
/// Höchstens 36 Stellen kommen von `printf`, der Rest sind Nullen. Bei fester Schreibweise fallen dafür auch sehr große
/// und sehr kleine Zahlen in Schritten von zehn Stellen in den Bereich, der passt.
#[cfg(old)]
unsafe fn put_limited<K: Kind>(this: *const u8, result: *mut OutIter<K>, target: *mut OutIter<K>, ios: *mut IosBase, fill: K::Char,
    mut value: f64, wanted: usize) -> *mut OutIter<K> {
    const MOST: usize = 36;
    let shown = wanted.min(MOST);
    let (mut behind, mut before, mut after) = (wanted - shown, 0, 0);
    if (*ios).flags & ios::FLOAT == ios::FIXED && value.is_finite() && value != 0.0 {
        while value.abs() >= 1e35 {
            value /= 1e10;
            before += 10;
        }
        while behind >= 10 && value.abs() <= 1e-35 {
            value *= 1e10;
            behind -= 10;
            after += 10;
        }
    }
    let (mut format, mut text) = ([0; 16], [0; 128]);
    float_format::<K>(this, format.as_mut_ptr(), 0, (*ios).flags);
    let count = print(&mut text, format.as_ptr(), &[Value::Word(shown), Value::Full(value.to_bits())]);
    put_padded_text(this, result, *target, ios, fill, text.as_ptr(), before, after, behind, count)
}
//= ?do_put@{np}MEBA?AV{out}V32@AEAVios_base@2@~_N@Z
pub unsafe extern "system" fn do_put_bool<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: bool) -> *mut OutIter<K> {
    let target = &raw mut target;
    if (*ios).flags & ios::BOOLALPHA == 0 {
        return put::<K, i32>(PUT_I32, this, result, target, ios, fill, value.into());
    }
    let text = Punctuation::<K>::of((*ios).locale).text::<K::Char>(if value { TRUE } else { FALSE });
    let missing = missing(ios, text.len());
    let left = (*ios).flags & ios::ADJUST == ios::LEFT;
    (*target).repeat(fill, if left { 0 } else { missing });
    (*target).put_all(&text);
    (*ios).width = 0;
    (*target).repeat(fill, if left { missing } else { 0 });
    result.write(*target);
    result
}
unsafe fn put<K: Kind, T>(slot: usize, this: *const u8, result: *mut OutIter<K>, target: *mut OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: T) -> *mut OutIter<K> {
    type F<K, T> = this_call!(fn(*const u8, *mut OutIter<K>, OutIter<K>, *mut IosBase, <K as Kind>::Char, T) -> *mut OutIter<K>);
    facet::method::<F<K, T>>(this, slot)(this, result, *target, ios, fill, value)
}
//= ?put@{np}QEBA?AV{out}V32@AEAVios_base@2@~J@Z
pub unsafe extern "system" fn put_i32<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: i32) -> *mut OutIter<K> {
    let target = &raw mut target;
    put(PUT_I32, this, result, target, ios, fill, value)
}
//= ?put@{np}QEBA?AV{out}V32@AEAVios_base@2@~K@Z
pub unsafe extern "system" fn put_u32<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: u32) -> *mut OutIter<K> {
    let target = &raw mut target;
    put(PUT_U32, this, result, target, ios, fill, value)
}
//= ?put@{np}QEBA?AV{out}V32@AEAVios_base@2@~_J@Z
pub unsafe extern "system" fn put_i64<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: i64) -> *mut OutIter<K> {
    let target = &raw mut target;
    put(PUT_I64, this, result, target, ios, fill, value)
}
//= ?put@{np}QEBA?AV{out}V32@AEAVios_base@2@~_K@Z
pub unsafe extern "system" fn put_u64<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: u64) -> *mut OutIter<K> {
    let target = &raw mut target;
    put(PUT_U64, this, result, target, ios, fill, value)
}
//= ?put@{np}QEBA?AV{out}V32@AEAVios_base@2@~N@Z
pub unsafe extern "system" fn put_f64<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: f64) -> *mut OutIter<K> {
    let target = &raw mut target;
    put(PUT_F64, this, result, target, ios, fill, value)
}
//= ?put@{np}QEBA?AV{out}V32@AEAVios_base@2@~O@Z
pub unsafe extern "system" fn put_long_double<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: f64) -> *mut OutIter<K> {
    let target = &raw mut target;
    put(PUT_LONG_DOUBLE, this, result, target, ios, fill, value)
}
//= ?put@{np}QEBA?AV{out}V32@AEAVios_base@2@~PEBX@Z
pub unsafe extern "system" fn put_pointer<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: usize) -> *mut OutIter<K> {
    let target = &raw mut target;
    put(PUT_POINTER, this, result, target, ios, fill, value)
}
//= ?put@{np}QEBA?AV{out}V32@AEAVios_base@2@~_N@Z
pub unsafe extern "system" fn put_bool<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, value: bool) -> *mut OutIter<K> {
    let target = &raw mut target;
    put(PUT_BOOL, this, result, target, ios, fill, value)
}

unsafe fn create(this: *mut Facet, table: usize, users: usize) -> *mut Facet {
    this.write(Facet::new(table, users as u32));
    this
}
//= ??0{np}QEAA@_K@Z
pub unsafe extern "system" fn new_put<K: Kind>(this: *mut Facet, users: usize) -> *mut Facet {
    create(this, place::vt_num_put::<K>(), users)
}
//= ??0{np}QEAA@AEBV_Locinfo@1@_K@Z
pub unsafe extern "system" fn new_put_info<K: Kind>(this: *mut Facet, _info: *const Info, users: usize) -> *mut Facet {
    new_put::<K>(this, users)
}
//= ??_F{np}QEAAXXZ
pub unsafe extern "system" fn new_put_usual<K: Kind>(this: *mut Facet) {
    new_put::<K>(this, 0);
}
//= ??0{ng}QEAA@_K@Z
pub unsafe extern "system" fn new_get<K: Kind>(this: *mut Facet, users: usize) -> *mut Facet {
    create(this, place::vt_num_get::<K>(), users)
}
//= ??0{ng}QEAA@AEBV_Locinfo@1@_K@Z
pub unsafe extern "system" fn new_get_info<K: Kind>(this: *mut Facet, _info: *const Info, users: usize) -> *mut Facet {
    new_get::<K>(this, users)
}
//= ??_F{ng}QEAAXXZ
pub unsafe extern "system" fn new_get_usual<K: Kind>(this: *mut Facet) {
    new_get::<K>(this, 0);
}
//= ?_Init@{np}IEAAXAEBV_Locinfo@2@@Z
//= ?_Init@{ng}IEAAXAEBV_Locinfo@2@@Z
pub extern "system" fn init(_this: *mut Facet, _info: *const Info) {}
//= ?_Getcat@{np}SA_KPEAPEBVfacet@locale@2@PEBV42@@Z
pub unsafe extern "C" fn put_category<K: Kind>(result: *mut *mut Facet, _locale: *const Locale) -> usize {
    give(result, make_put::<K>, CATEGORY)
}
//= ?_Getcat@{ng}SA_KPEAPEBVfacet@locale@2@PEBV42@@Z
pub unsafe extern "C" fn get_category<K: Kind>(result: *mut *mut Facet, _locale: *const Locale) -> usize {
    give(result, make_get::<K>, CATEGORY)
}

// ---- num_get ----

/// Platz für den Text einer ganzen Zahl, so groß legen ihn auch Programme an
const INTEGER: usize = 32;
/// Platz für eine Kommazahl: Ziffern, dahinter Vorzeichen, Komma und Exponent
const FLOAT: usize = 792;
const DIGITS: usize = 768;

/// Liest Zeichen und vergleicht sie mit denen, die sie in dieser Region bedeuten.
pub struct Reader<'a, K: Kind> {
    first: &'a mut InIter<K>,
    last: &'a mut InIter<K>,
    facet: *const u8,
}
impl<'a, K: Kind> Reader<'a, K> {
    unsafe fn new(first: *mut InIter<K>, last: *mut InIter<K>, locale: *const Locale) -> Self {
        Reader { first: &mut *first, last: &mut *last, facet: ctype::facet_of::<K>(&*locale) }
    }
    unsafe fn peek(&mut self) -> Option<K::Char> {
        self.first.peek(self.last)
    }
    /// Eines dieser Zeichen lesen, falls es als Nächstes kommt
    unsafe fn accept(&mut self, any: &[u8]) -> Option<u8> {
        let c = self.peek()?;
        let found = any.iter().copied().find(|&known| ctype::widen_one::<K>(self.facet, known) == c)?;
        self.first.next();
        Some(found)
    }
    unsafe fn accept_char(&mut self, wanted: K::Char) -> bool {
        let found = self.peek() == Some(wanted);
        if found {
            self.first.next();
        }
        found
    }
}
const HEX_DIGITS: &[u8] = b"0123456789ABCDEFabcdef";

/// Merkt sich beim Lesen die Größen der Gruppen und prüft sie am Ende.
pub struct Groups {
    wanted: Vec<u8>,
    seen: Vec<u8>,
}
impl Groups {
    fn new(wanted: Vec<u8>, digits: u8) -> Self {
        Groups { wanted, seen: alloc::vec![digits] }
    }
    fn digit(&mut self) {
        let last = self.seen.last_mut().unwrap();
        *last = (*last + 1).min(127);
    }
    /// Gibt es Trenner? Stehen sie falsch, stört das erst am Ende.
    fn may_split(&self) -> bool {
        !self.wanted.is_empty()
    }
    fn split(&mut self) {
        self.seen.push(0);
    }
    fn fits(&self) -> bool {
        if self.seen.len() == 1 {
            return true;
        }
        if self.seen.contains(&0) {
            return false;
        }
        let mut at = 0;
        for (i, &size) in self.seen.iter().enumerate().rev() {
            let wanted = self.wanted[at];
            if wanted == 127 {
                return true;
            }
            if i > 0 && size != wanted || i == 0 && size > wanted {
                return false;
            }
            if self.wanted.get(at + 1).is_some_and(|&next| next > 0) {
                at += 1;
            }
        }
        true
    }
}

/// Text einer ganzen Zahl ohne Trenner, Nullen vorn und `0x`. Ohne eine Zahl bleibt er leer. Liefert die Basis.
//= ?_Getifld@{ng}AEBAHPEADAEAV{in}1HAEBVlocale@2@@Z
pub unsafe extern "system" fn integer_text<K: Kind>(_this: *const u8, text: *mut u8, first: *mut InIter<K>, last: *mut InIter<K>, flags: i32,
    locale: *const Locale) -> i32 {
    let (base, fits) = read_integer(text, first, last, flags, locale);
    if !fits {
        text.write(0);
    }
    base
}
/// Bis 2013 blieb der Wert nach einem Fehler, wie er war.
fn keeps(state: i32) -> bool {
    cfg!(old) && state & ios::FAIL != 0
}
/// Dazu, ob die Trenner richtig stehen
unsafe fn read_integer<K: Kind>(text: *mut u8, first: *mut InIter<K>, last: *mut InIter<K>, flags: i32,
    locale: *const Locale) -> (i32, bool) {
    let punctuation = Punctuation::<K>::of(locale);
    let groups = punctuation.groups();
    let separator = if groups.is_empty() { K::Char::default() } else { punctuation.separator() };
    let mut reader = Reader::new(first, last, locale);
    let mut at = 0;
    if let Some(sign) = reader.accept(b"+-") {
        text.write(sign);
        at = 1;
    }
    let mut base = match flags & ios::BASE {
        ios::OCT => 8,
        ios::HEX => 16,
        0 => 0,
        _ => 10,
    };
    let mut seen = false;
    if reader.accept(b"0").is_some() {
        seen = true;
        if matches!(base, 0 | 16) && reader.accept(b"xX").is_some() {
            (base, seen) = (16, false);
        } else if base == 0 {
            base = 8;
        }
    }
    let digits = &HEX_DIGITS[..match base { 8 => 8, 16 => 22, _ => 10 }];
    let mut groups = Groups::new(groups, seen.into());
    let mut zero = true;
    while reader.peek().is_some() {
        if let Some(digit) = reader.accept(digits) {
            (seen, zero) = (true, zero && digit == b'0');
            if !zero && at < INTEGER - 1 {
                text.add(at).write(digit);
                at += 1;
            }
            groups.digit();
        } else if groups.may_split() && reader.accept_char(separator) {
            groups.split();
        } else {
            break;
        }
    }
    if !seen {
        at = 0;
    } else if zero {
        text.add(at).write(b'0');
        at += 1;
    }
    text.add(at).write(0);
    (base, groups.fits())
}
/// Vorzeichen, Betrag und ob die Trenner stimmen. Fehlt eine Zahl: `None`. Was nicht mehr in 64 Bits passt, wird das größte.
unsafe fn integer<K: Kind>(first: *mut InIter<K>, last: *mut InIter<K>, flags: i32, ios: *const IosBase) -> Option<(bool, u128, bool)> {
    let mut text = [0; INTEGER];
    let (base, fits) = read_integer(text.as_mut_ptr(), first, last, flags, (*ios).locale);
    let base = if base == 0 { 10 } else { base as u128 };
    let start = sign(&text);
    let digits = &text[start..text.iter().position(|&c| c == 0).unwrap_or(0).max(start)];
    if digits.is_empty() {
        return None;
    }
    let value = digits.iter().fold(0, |value: u128, &c| value * base + u128::from((c as char).to_digit(16).unwrap_or(0)));
    Some((text[0] == b'-', value, fits))
}
unsafe fn finish<K: Kind>(result: *mut InIter<K>, first: *mut InIter<K>, last: *mut InIter<K>, state: *mut i32,
    failed: bool) -> *mut InIter<K> {
    let end = (*first).peek(&mut *last).is_none();
    *state = if end { ios::EOF } else { 0 } | if failed { ios::FAIL } else { 0 };
    result.write(*first);
    result
}
unsafe fn signed<K: Kind>(result: *mut InIter<K>, first: *mut InIter<K>, last: *mut InIter<K>, ios: *const IosBase,
    state: *mut i32, highest: i64) -> (*mut InIter<K>, i64) {
    let found = integer(first, last, (*ios).flags, ios);
    let limit = highest as u128;
    let (value, failed) = match found {
        None => (0, true),
        Some((false, value, fits)) => (value.min(limit) as i64, value > limit || !fits),
        Some((true, value, fits)) => (0_i64.wrapping_sub(value.min(limit + 1) as i64), value > limit + 1 || !fits),
    };
    (finish(result, first, last, state, failed), value)
}
/// Ein Minus davor kehrt die Zahl um, das ist in C++ kein Fehler.
unsafe fn unsigned<K: Kind>(result: *mut InIter<K>, first: *mut InIter<K>, last: *mut InIter<K>, flags: i32, ios: *const IosBase,
    state: *mut i32, highest: u64) -> (*mut InIter<K>, u64) {
    let found = integer(first, last, flags, ios);
    let limit = highest as u128;
    let (value, failed) = match found {
        None => (0, true),
        Some((_, value, _)) if value > limit => (highest, true),
        Some((false, value, fits)) => (value as u64, !fits),
        Some((true, value, fits)) => (0_u64.wrapping_sub(value as u64) & highest, !fits),
    };
    (finish(result, first, last, state, failed), value)
}
//= ?do_get@{ng}MEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAJ@Z
pub unsafe extern "system" fn do_get_i32<K: Kind>(_this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, value: *mut i32) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let (result, found) = signed(result, first, last, ios, state, i32::MAX.into());
    if !keeps(*state) {
        value.write(found as i32);
    }
    result
}
//= ?do_get@{ng}MEBA?AV{in}V32@0AEAVios_base@2@AEAHAEA_J@Z
pub unsafe extern "system" fn do_get_i64<K: Kind>(_this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, value: *mut i64) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let (result, found) = signed(result, first, last, ios, state, i64::MAX);
    if !keeps(*state) {
        value.write(found);
    }
    result
}
//= ?do_get@{ng}MEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAG@Z
pub unsafe extern "system" fn do_get_u16<K: Kind>(_this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, value: *mut u16) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let (result, found) = unsigned(result, first, last, (*ios).flags, ios, state, u16::MAX.into());
    if !keeps(*state) {
        value.write(found as u16);
    }
    result
}
//= ?do_get@{ng}MEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAI@Z
//= ?do_get@{ng}MEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAK@Z
pub unsafe extern "system" fn do_get_u32<K: Kind>(_this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, value: *mut u32) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let (result, found) = unsigned(result, first, last, (*ios).flags, ios, state, u32::MAX.into());
    if !keeps(*state) {
        value.write(found as u32);
    }
    result
}
//= ?do_get@{ng}MEBA?AV{in}V32@0AEAVios_base@2@AEAHAEA_K@Z
pub unsafe extern "system" fn do_get_u64<K: Kind>(_this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, value: *mut u64) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let (result, found) = unsigned(result, first, last, (*ios).flags, ios, state, u64::MAX);
    if !keeps(*state) {
        value.write(found);
    }
    result
}
//= ?do_get@{ng}MEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAPEAX@Z
pub unsafe extern "system" fn do_get_pointer<K: Kind>(_this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, value: *mut usize) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let (result, found) = unsigned(result, first, last, ios::HEX, ios, state, usize::MAX as u64);
    value.write(if keeps(*state) { 0 } else { found as usize });
    result
}
//= ?do_get@{ng}MEBA?AV{in}V32@0AEAVios_base@2@AEAHAEA_N@Z
pub unsafe extern "system" fn do_get_bool<K: Kind>(_this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, value: *mut u8) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let (found, failed) = if (*ios).flags & ios::BOOLALPHA != 0 {
        let punctuation = Punctuation::<K>::of((*ios).locale);
        let names = [punctuation.text::<K::Char>(FALSE), punctuation.text(TRUE)];
        let known = match_name::<K>(&mut *first, &mut *last, &names, |c| c);
        (known == Some(1), known.is_none())
    } else {
        match integer(first, last, (*ios).flags, ios) {
            None => (false, true),
            Some((negative, value, fits)) => (value != 0, value > 1 || negative && value != 0 || !fits),
        }
    };
    let result = finish(result, first, last, state, failed);
    if !keeps(*state) {
        value.write(found.into());
    }
    result
}
/// Liest, solange noch einer der Namen passt, und liefert den, der ganz da war. `fold` macht Zeichen vergleichbar.
pub unsafe fn match_name<K: Kind>(first: &mut InIter<K>, last: &mut InIter<K>, names: &[Vec<K::Char>],
    fold: impl Fn(K::Char) -> K::Char) -> Option<usize> {
    let mut possible: Vec<usize> = (0..names.len()).collect();
    let mut at = 0;
    loop {
        let done = possible.iter().copied().find(|&i| names[i].len() == at);
        let next = first.peek(last).map(&fold);
        let left: Vec<usize> = possible.iter().copied()
            .filter(|&i| next.is_some() && names[i].get(at).map(|&c| fold(c)) == next).collect();
        if left.is_empty() {
            return done.filter(|_| at > 0);
        }
        possible = left;
        first.next();
        at += 1;
    }
}

/// Text einer Kommazahl, so wie `strtod` ihn versteht. Zu viele Ziffern werden zu einem größeren Exponenten.
/// `hex` sagt, dass auch ohne `0x` Sechzehnerziffern kommen. Liefert, ob die Trenner stimmen.
unsafe fn float_text<K: Kind>(text: *mut u8, first: *mut InIter<K>, last: *mut InIter<K>, ios: *const IosBase, mut hex: bool) -> bool {
    let punctuation = Punctuation::<K>::of((*ios).locale);
    let groups = punctuation.groups();
    let separator = if groups.is_empty() { K::Char::default() } else { punctuation.separator() };
    let point = punctuation.point();
    let mut reader = Reader::new(first, last, (*ios).locale);
    let mut at = Appender(text);
    if let Some(sign) = reader.accept(b"+-") {
        at.add(sign);
    }
    let (mut seen, mut kept, mut exponent) = (reader.accept(b"0").is_some(), 0, 0_i64);
    // `0x` galt bis 2013 nur, wenn Sechzehnerziffern verlangt waren.
    if seen && (hex || !cfg!(old)) && reader.accept(b"xX").is_some() {
        (hex, seen) = (true, false);
    }
    if hex {
        at.add(b'0');
        at.add(b'x');
    }
    let (digits, marks): (&[u8], &[u8]) = if hex { (HEX_DIGITS, b"pP") } else { (&HEX_DIGITS[..10], b"eE") };
    let mut groups = Groups::new(groups, seen.into());
    let scale = if hex { 4 } else { 1 };
    while reader.peek().is_some() {
        if let Some(digit) = reader.accept(digits) {
            seen = true;
            groups.digit();
            match kept {
                0 if digit == b'0' => {}
                DIGITS => exponent += scale,
                _ => {
                    at.add(digit);
                    kept += 1;
                }
            }
        } else if groups.may_split() && reader.accept_char(separator) {
            groups.split();
        } else {
            break;
        }
    }
    let fits = groups.fits();
    if kept == 0 {
        at.add(b'0');
    }
    if reader.accept_char(point) {
        at.add(b'.');
        while let Some(digit) = reader.accept(digits) {
            seen = true;
            if kept == 0 && digit == b'0' {
                exponent -= scale;
            } else if kept < DIGITS {
                at.add(digit);
                kept += 1;
            }
        }
    }
    let mut bad = !seen;
    if seen && reader.accept(marks).is_some() {
        let negative = reader.accept(b"+-") == Some(b'-');
        let (mut any, mut value) = (false, 0_i64);
        while let Some(digit) = reader.accept(&HEX_DIGITS[..10]) {
            (any, value) = (true, (value * 10 + i64::from(digit - b'0')).min(1_000_000));
        }
        exponent += if negative { -value } else { value };
        bad |= !any;
    }
    if bad {
        text.write(0);
        return fits;
    }
    if exponent != 0 {
        at.add(marks[0]);
        at.add(if exponent < 0 { b'-' } else { b'+' });
        let exponent = exponent.unsigned_abs().min(9_999_999);
        (0..7).rev().for_each(|i| at.add(b'0' + (exponent / 10_u64.pow(i) % 10) as u8));
    }
    at.add(0);
    fits
}
//= ?_Getffld@{ng}AEBAHPEADAEAV{in}1AEAVios_base@2@PEAH@Z
pub unsafe extern "system" fn decimal_text<K: Kind>(_this: *const u8, text: *mut u8, first: *mut InIter<K>, last: *mut InIter<K>,
    ios: *mut IosBase, _exponent: *mut i32) -> i32 {
    if !float_text(text, first, last, ios, (*ios).flags & ios::FLOAT == ios::FLOAT) {
        text.write(0);
    }
    0
}
//= ?_Getffldx@{ng}AEBAHPEADAEAV{in}1AEAVios_base@2@PEAH@Z
pub unsafe extern "system" fn hex_text<K: Kind>(_this: *const u8, text: *mut u8, first: *mut InIter<K>, last: *mut InIter<K>,
    ios: *mut IosBase, _exponent: *mut i32) -> i32 {
    if !float_text(text, first, last, ios, true) {
        text.write(0);
    }
    0
}
unsafe fn float<K: Kind, T: Default>(result: *mut InIter<K>, first: *mut InIter<K>, last: *mut InIter<K>, ios: *mut IosBase,
    state: *mut i32, value: *mut T, convert: unsafe extern "C" fn(*const u8, *mut *const u8) -> T) -> *mut InIter<K> {
    let mut text = [0; FLOAT];
    let fits = float_text(text.as_mut_ptr(), first, last, ios, (*ios).flags & ios::FLOAT == ios::FLOAT);
    let failed = text[0] == 0;
    let (mut found, mut range) = (T::default(), false);
    if !failed {
        let errno = _errno();
        let old = errno.replace(0);
        found = convert(text.as_ptr(), null_mut());
        range = errno.replace(old) != 0;
    }
    let result = finish(result, first, last, state, failed || range || !fits);
    if !keeps(*state) {
        value.write(found);
    }
    result
}
//= ?do_get@{ng}MEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAN@Z
//= ?do_get@{ng}MEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAO@Z
pub unsafe extern "system" fn do_get_f64<K: Kind>(_this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, value: *mut f64) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    float(result, first, last, ios, state, value, strtod)
}
//= ?do_get@{ng}MEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAM@Z
pub unsafe extern "system" fn do_get_f32<K: Kind>(_this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, value: *mut f32) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    float(result, first, last, ios, state, value, strtof)
}

// `get` ruft nur die virtuelle Fassung.
macro_rules! forward {
    ($($name:ident $slot:ident)*) => { $(
        pub unsafe extern "system" fn $name<K: Kind>(this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
            ios: *mut IosBase, state: *mut i32, value: *mut u8) -> *mut InIter<K> {
            let (first, last) = (&raw mut first, &raw mut last);
            type F<K> = this_call!(fn(*const u8, *mut InIter<K>, InIter<K>, InIter<K>, *mut IosBase, *mut i32,
                *mut u8) -> *mut InIter<K>);
            facet::method::<F<K>>(this, $slot)(this, result, *first, *last, ios, state, value)
        }
    )* };
}
forward! {
    get_i32 GET_I32
    get_u32 GET_U32
    get_i64 GET_I64
    get_u64 GET_U64
    get_u16 GET_U16
    get_uint GET_UINT
    get_bool GET_BOOL
    get_f32 GET_F32
    get_f64 GET_F64
    get_long_double GET_LONG_DOUBLE
    get_pointer GET_POINTER
}
//= ?get@{ng}QEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAJ@Z => numbers::get_i32::<{K}>
//= ?get@{ng}QEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAK@Z => numbers::get_u32::<{K}>
//= ?get@{ng}QEBA?AV{in}V32@0AEAVios_base@2@AEAHAEA_J@Z => numbers::get_i64::<{K}>
//= ?get@{ng}QEBA?AV{in}V32@0AEAVios_base@2@AEAHAEA_K@Z => numbers::get_u64::<{K}>
//= ?get@{ng}QEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAG@Z => numbers::get_u16::<{K}>
//= ?get@{ng}QEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAI@Z => numbers::get_uint::<{K}>
//= ?get@{ng}QEBA?AV{in}V32@0AEAVios_base@2@AEAHAEA_N@Z => numbers::get_bool::<{K}>
//= ?get@{ng}QEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAM@Z => numbers::get_f32::<{K}>
//= ?get@{ng}QEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAN@Z => numbers::get_f64::<{K}>
//= ?get@{ng}QEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAO@Z => numbers::get_long_double::<{K}>
//= ?get@{ng}QEBA?AV{in}V32@0AEAVios_base@2@AEAHAEAPEAX@Z => numbers::get_pointer::<{K}>
