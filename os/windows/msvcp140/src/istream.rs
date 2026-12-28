// SPDX-License-Identifier: GPL-2.0-or-later
//! `basic_istream`: Eingabe, dazu `basic_iostream`, das beides kann.
use crate::{buf::{Buf, Position}, ios::{Ios, IosBase}, ostream::Ostream, *};

#[repr(C)]
pub struct Istream<K: Kind> {
    bases: *const i32,
    /// Was die letzte unformatierte Eingabe gelesen hat
    count: i64,
    kind: core::marker::PhantomData<K>,
}
const TO_IOS: usize = 24 - ios::GAP;
const SIZE: usize = TO_IOS + size_of::<Ios<Narrow>>();

pub unsafe fn ios<K: Kind>(this: *mut Istream<K>) -> *mut Ios<K> {
    this.cast::<u8>().offset((*this).bases.add(1).read() as isize).cast()
}
unsafe fn set_table<K: Kind>(this: *mut Istream<K>) {
    let ios = ios(this);
    (*ios).base.table = place::vt_istream::<K>();
    ios::set_distance(ios, (*this).bases, TO_IOS);
}
unsafe fn prepare<K: Kind>(this: *mut Istream<K>, whole: i32) {
    if whole != 0 {
        (*this).bases = place::vb_istream::<K>() as *const i32;
    }
    (*this).count = 0;
    set_table(this);
}
//= ??0{is}QEAA@PEAV{buf1}_N1@Z
pub unsafe extern "system" fn new_choice<K: Kind>(this: *mut Istream<K>, buffer: *mut Buf<K>, standard: bool, later: bool, whole: i32) -> *mut Istream<K> {
    prepare(this, whole);
    if !later {
        ios::init(ios(this), buffer, standard);
    }
    this
}
//= ??0{is}QEAA@PEAV{buf1}_N@Z
pub unsafe extern "system" fn new_with<K: Kind>(this: *mut Istream<K>, buffer: *mut Buf<K>, standard: bool, whole: i32) -> *mut Istream<K> {
    new_choice(this, buffer, standard, false, whole)
}
//= ??0{is}QEAA@W4_Uninitialized@1@@Z
pub unsafe extern "system" fn new_later<K: Kind>(this: *mut Istream<K>, _later: i32, whole: i32) -> *mut Istream<K> {
    if whole != 0 {
        (*this).bases = place::vb_istream::<K>() as *const i32;
    }
    set_table(this);
    ios::add_standard(ios(this).cast());
    this
}
//= ??0{is}IEAA@$$QEAV01@@Z
pub unsafe extern "system" fn new_moved<K: Kind>(this: *mut Istream<K>, from: *mut Istream<K>, whole: i32) -> *mut Istream<K> {
    prepare(this, whole);
    (*this).count = core::mem::take(&mut (*from).count);
    ios::init(ios(this), null_mut(), false);
    ios::move_from(ios(this), ios(from));
    this
}
//= ??4{is}IEAAAEAV01@$$QEAV01@@Z
pub unsafe extern "system" fn assign<K: Kind>(this: *mut Istream<K>, from: *mut Istream<K>) -> *mut Istream<K> {
    swap(this, from);
    this
}
//= 2012: ?swap@{is}IEAAXAEAV12@@Z
//= 2010: ?swap@{is}QEAAXAEAV12@@Z
pub unsafe extern "system" fn swap<K: Kind>(this: *mut Istream<K>, other: *mut Istream<K>) {
    if this != other {
        ios::swap(ios(this), ios(other));
        core::mem::swap(&mut (*this).count, &mut (*other).count);
    }
}
//= ??1{is}UEAA@XZ
pub unsafe extern "system" fn drop<K: Kind>(at_ios: *mut u8) {
    set_table::<K>(at_ios.sub(TO_IOS).cast());
}
//= ??_D{is}QEAAXXZ
pub unsafe extern "system" fn drop_whole<K: Kind>(this: *mut u8) {
    drop::<K>(this.add(TO_IOS));
    ios::drop::<K>(this.add(TO_IOS).cast());
}
pub unsafe extern "system" fn delete<K: Kind>(at_ios: *mut u8, flags: u32) -> *mut u8 {
    delete_object(at_ios, TO_IOS, SIZE, flags, |this| drop_whole::<K>(this))
}

// ---- basic_iostream: vorn die Eingabe, 16 Bytes dahinter die Ausgabe ----

const BOTH_TO_IOS: usize = 32 - ios::GAP;
const BOTH_SIZE: usize = BOTH_TO_IOS + size_of::<Ios<Narrow>>();
unsafe fn out_part<K: Kind>(this: *mut Istream<K>) -> *mut Ostream<K> {
    this.cast::<u8>().add(16).cast()
}
unsafe fn set_both<K: Kind>(this: *mut Istream<K>) {
    let ios = ios(this);
    (*ios).base.table = place::vt_iostream::<K>();
    ios::set_distance(ios, (*this).bases, BOTH_TO_IOS);
}
unsafe fn prepare_both<K: Kind>(this: *mut Istream<K>, whole: i32) {
    if whole != 0 {
        (*this).bases = place::vb_both_in::<K>() as *const i32;
        ostream::set_bases(out_part(this), place::vb_both_out::<K>());
    }
    (*this).count = 0;
    set_both(this);
}
//= ??0{io}QEAA@PEAV{buf1}@Z
pub unsafe extern "system" fn new_both<K: Kind>(this: *mut Istream<K>, buffer: *mut Buf<K>, whole: i32) -> *mut Istream<K> {
    prepare_both(this, whole);
    ios::init(ios(this), buffer, false);
    this
}
//= ??0{io}IEAA@$$QEAV01@@Z
pub unsafe extern "system" fn new_both_moved<K: Kind>(this: *mut Istream<K>, from: *mut Istream<K>, whole: i32) -> *mut Istream<K> {
    prepare_both(this, whole);
    ios::init(ios(this), null_mut(), false);
    ios::move_from(ios(this), ios(from));
    this
}
//= ??4{io}IEAAAEAV01@$$QEAV01@@Z
pub unsafe extern "system" fn assign_both<K: Kind>(this: *mut Istream<K>, from: *mut Istream<K>) -> *mut Istream<K> {
    swap_both(this, from);
    this
}
//= 2012: ?swap@{io}IEAAXAEAV12@@Z
//= 2010: ?swap@{io}QEAAXAEAV12@@Z
pub unsafe extern "system" fn swap_both<K: Kind>(this: *mut Istream<K>, other: *mut Istream<K>) {
    if this != other {
        ios::swap(ios(this), ios(other));
    }
}
//= ??1{io}UEAA@XZ
pub unsafe extern "system" fn drop_both<K: Kind>(at_ios: *mut u8) {
    set_both::<K>(at_ios.sub(BOTH_TO_IOS).cast());
}
//= ??_D{io}QEAAXXZ
pub unsafe extern "system" fn drop_both_whole<K: Kind>(this: *mut u8) {
    drop_both::<K>(this.add(BOTH_TO_IOS));
    ios::drop::<K>(this.add(BOTH_TO_IOS).cast());
}
pub unsafe extern "system" fn delete_both<K: Kind>(at_ios: *mut u8, flags: u32) -> *mut u8 {
    delete_object(at_ios, BOTH_TO_IOS, BOTH_SIZE, flags, |this| drop_both_whole::<K>(this))
}

// ---- Eingabe ----

//= ?_Ipfx@{is}QEAA_N_N@Z
//= ?ipfx@{is}QEAA_N_N@Z
pub unsafe extern "system" fn prefix<K: Kind>(this: *mut Istream<K>, keep_space: bool) -> bool {
    let ios = ios(this);
    if (*ios).base.state != 0 {
        ios::set_state(ios, ios::FAIL);
        return false;
    }
    if !(*ios).tie.is_null() {
        ostream::flush((*ios).tie);
    }
    if !keep_space && (*ios).base.flags & ios::SKIPWS != 0 {
        let end = throw::guard(ios.cast(), null_mut(), || {
            let facet = ctype::facet_of::<K>(&*(*ios).base.locale);
            let mut c = buf::sgetc((*ios).buffer);
            while c != K::EOF && ctype::is_space::<K>(facet, K::char(c)) {
                c = buf::snextc((*ios).buffer);
            }
            c == K::EOF
        });
        if end == Some(true) {
            ios::set_state(ios, ios::EOF);
        }
    }
    if (*ios).base.state == 0 {
        return true;
    }
    ios::set_state(ios, ios::FAIL);
    false
}
//= ?isfx@{is}QEAAXXZ
pub unsafe extern "system" fn no_suffix<K: Kind>(_this: *mut Istream<K>) {}

/// Rahmen aller Eingaben: Puffer sperren, bei formatierten Leerraum überspringen, `work` ausführen. Das liefert die
/// Fehler, die danach gelten. Ist nichts zu lesen, bleibt `None`.
unsafe fn input<K: Kind>(this: *mut Istream<K>, raw: bool, work: impl FnOnce(*mut Ios<K>, *mut Buf<K>) -> i32) -> Option<i32> {
    let ios = ios(this);
    let buffer = (*ios).buffer;
    if !buffer.is_null() {
        buf::lock(buffer.cast());
    }
    // Schon hier kann etwas geworfen werden, dann bliebe der Puffer gesperrt.
    let ready = throw::catch(|| prefix(this, raw), || {
        if !buffer.is_null() {
            buf::unlock(buffer.cast());
        }
        throw::again()
    }) == Some(true);
    let state = match ready {
        true => throw::guard(ios.cast(), buffer.cast(), || work(ios, buffer)).or(Some(0)),
        false => None,
    };
    if !buffer.is_null() {
        buf::unlock(buffer.cast());
    }
    state
}
/// Unformatierte Eingabe. Wird nichts gelesen, ist das ein Fehler.
unsafe fn unformatted<K: Kind>(this: *mut Istream<K>, work: impl FnOnce(*mut Buf<K>) -> i32) {
    (*this).count = 0;
    let mut state = input(this, true, |_, buffer| work(buffer)).unwrap_or(0);
    if (*this).count == 0 {
        state |= ios::FAIL;
    }
    ios::set_state(ios(this), state);
}

//= ?gcount@{is}QEBA_JXZ
pub unsafe extern "system" fn gcount<K: Kind>(this: *const Istream<K>) -> i64 {
    (*this).count
}
//= ?get@{is}QEAA^XZ
pub unsafe extern "system" fn get<K: Kind>(this: *mut Istream<K>) -> K::Int {
    let mut result = K::EOF;
    unformatted(this, |buffer| {
        // Bis 2013 sah die Bibliothek erst nach, ob etwas da ist.
        result = if cfg!(old) { buf::sgetc(buffer) } else { buf::sbumpc(buffer) };
        if result == K::EOF {
            return ios::EOF;
        }
        if cfg!(old) {
            buf::sbumpc(buffer);
        }
        (*this).count = 1;
        0
    });
    result
}
//= ?get@{is}QEAAAEAV12@AEA~@Z
pub unsafe extern "system" fn get_into<K: Kind>(this: *mut Istream<K>, target: *mut K::Char) -> *mut Istream<K> {
    let c = get(this);
    if c != K::EOF {
        target.write(K::char(c));
    }
    this
}
//= ?get@{is}QEAAAEAV12@PEA~_J~@Z
pub unsafe extern "system" fn get_text<K: Kind>(this: *mut Istream<K>, target: *mut K::Char, size: i64, end: K::Char) -> *mut Istream<K> {
    let mut at = target;
    if size > 0 {
        target.write(K::Char::default());
    }
    unformatted(this, |buffer| {
        let (mut left, mut c) = (size, buf::sgetc(buffer));
        while left > 1 {
            if c == K::EOF {
                at.write(K::Char::default());
                return ios::EOF;
            }
            if K::char(c) == end {
                break;
            }
            at.write(K::char(c));
            (at, left) = (at.add(1), left - 1);
            at.write(K::Char::default());
            (*this).count += 1;
            c = buf::snextc(buffer);
        }
        0
    });
    this
}
//= ?get@{is}QEAAAEAV12@PEA~_J@Z
pub unsafe extern "system" fn get_line_part<K: Kind>(this: *mut Istream<K>, target: *mut K::Char, size: i64) -> *mut Istream<K> {
    get_text(this, target, size, ios::widen(ios(this), b'\n'))
}
//= ?get@{is}QEAAAEAV12@AEAV{buf2}~@Z
pub unsafe extern "system" fn get_buffer<K: Kind>(this: *mut Istream<K>, target: *mut Buf<K>, end: K::Char) -> *mut Istream<K> {
    unformatted(this, |buffer| {
        let mut c = buf::sgetc(buffer);
        loop {
            if c == K::EOF {
                return ios::EOF;
            }
            // Fehler beim Schreiben beenden nur das Kopieren.
            let stored = || K::char(c) != end && buf::sputc(target, K::char(c)) != K::EOF;
            if throw::catch(stored, || ()) != Some(true) {
                return 0;
            }
            (*this).count += 1;
            c = buf::snextc(buffer);
        }
    });
    this
}
//= ?get@{is}QEAAAEAV12@AEAV{buf2}@Z
pub unsafe extern "system" fn get_buffer_line<K: Kind>(this: *mut Istream<K>, target: *mut Buf<K>) -> *mut Istream<K> {
    get_buffer(this, target, ios::widen(ios(this), b'\n'))
}
//= ?getline@{is}QEAAAEAV12@PEA~_J~@Z
pub unsafe extern "system" fn getline_until<K: Kind>(this: *mut Istream<K>, target: *mut K::Char, size: i64, end: K::Char) -> *mut Istream<K> {
    let mut at = target;
    if size > 0 {
        target.write(K::Char::default());
    }
    unformatted(this, |buffer| {
        if size <= 0 {
            return 0;
        }
        let (mut left, mut c) = (size, buf::sgetc(buffer));
        loop {
            if c == K::EOF {
                return ios::EOF;
            }
            if K::char(c) == end {
                (*this).count += 1;
                buf::sbumpc(buffer);
                return 0;
            }
            if left <= 1 {
                return ios::FAIL;
            }
            at.write(K::char(c));
            (at, left) = (at.add(1), left - 1);
            at.write(K::Char::default());
            (*this).count += 1;
            c = buf::snextc(buffer);
        }
    });
    this
}
//= ?getline@{is}QEAAAEAV12@PEA~_J@Z
pub unsafe extern "system" fn getline<K: Kind>(this: *mut Istream<K>, target: *mut K::Char, size: i64) -> *mut Istream<K> {
    getline_until(this, target, size, ios::widen(ios(this), b'\n'))
}
//= ?ignore@{is}QEAAAEAV12@_J^@Z
pub unsafe extern "system" fn ignore<K: Kind>(this: *mut Istream<K>, count: i64, end: K::Int) -> *mut Istream<K> {
    (*this).count = 0;
    let state = input(this, true, |_, buffer| {
        let mut left = count;
        loop {
            if left != i64::MAX {
                left -= 1;
                if left < 0 {
                    return 0;
                }
            }
            let c = buf::sbumpc(buffer);
            if c == K::EOF {
                return ios::EOF;
            }
            (*this).count += 1;
            if c == end {
                return 0;
            }
        }
    });
    ios::set_state(ios(this), state.unwrap_or(0));
    this
}
//= ?read@{is}QEAAAEAV12@PEA~_J@Z
pub unsafe extern "system" fn read<K: Kind>(this: *mut Istream<K>, target: *mut K::Char, count: i64) -> *mut Istream<K> {
    (*this).count = 0;
    let state = input(this, true, |_, buffer| {
        (*this).count = if count > 0 { buf::sgetn(buffer, target, count) } else { 0 };
        if (*this).count != count.max(0) { ios::EOF | ios::FAIL } else { 0 }
    });
    ios::set_state(ios(this), state.unwrap_or(0));
    this
}
//= ?readsome@{is}QEAA_JPEA~_J@Z
pub unsafe extern "system" fn readsome<K: Kind>(this: *mut Istream<K>, target: *mut K::Char, count: i64) -> i64 {
    (*this).count = 0;
    let mut ready = 0;
    let fetch = |ready: i64| if ready > 0 && count > 0 {
        read(this, target, ready.min(count));
    };
    let state = input(this, true, |_, buffer| {
        ready = buf::in_avail(buffer);
        // Bis 2013 blieb der Puffer dabei gesperrt.
        if cfg!(old) {
            fetch(ready);
        }
        if ready < 0 { ios::EOF } else { 0 }
    });
    ios::set_state(ios(this), state.unwrap_or(ios::FAIL));
    if !cfg!(old) {
        fetch(ready);
    }
    (*this).count
}
//= ?peek@{is}QEAA^XZ
pub unsafe extern "system" fn peek<K: Kind>(this: *mut Istream<K>) -> K::Int {
    (*this).count = 0;
    let mut result = K::EOF;
    let state = input(this, true, |_, buffer| {
        result = buf::sgetc(buffer);
        if result == K::EOF { ios::EOF } else { 0 }
    });
    ios::set_state(ios(this), state.unwrap_or(0));
    result
}
unsafe fn put_back<K: Kind>(this: *mut Istream<K>, work: impl FnOnce(*mut Buf<K>) -> K::Int) -> *mut Istream<K> {
    (*this).count = 0;
    let ios = ios(this);
    ios::clear_state(ios, (*ios).base.state & !ios::EOF);
    let state = input(this, true, |_, buffer| if work(buffer) == K::EOF { ios::BAD } else { 0 });
    ios::set_state(ios, state.unwrap_or(0));
    this
}
//= ?putback@{is}QEAAAEAV12@~@Z
pub unsafe extern "system" fn putback<K: Kind>(this: *mut Istream<K>, c: K::Char) -> *mut Istream<K> {
    put_back(this, |buffer| buf::sputbackc(buffer, c))
}
//= ?unget@{is}QEAAAEAV12@XZ
pub unsafe extern "system" fn unget<K: Kind>(this: *mut Istream<K>) -> *mut Istream<K> {
    put_back(this, |buffer| buf::sungetc(buffer))
}
//= ?sync@{is}QEAAHXZ
pub unsafe extern "system" fn sync<K: Kind>(this: *mut Istream<K>) -> i32 {
    if (*ios(this)).buffer.is_null() {
        return -1;
    }
    let mut result = -1;
    let state = input(this, true, |_, buffer| {
        result = if buf::pubsync(buffer) == -1 { -1 } else { 0 };
        if result == -1 { ios::BAD } else { 0 }
    });
    ios::set_state(ios(this), state.unwrap_or(0));
    result
}
unsafe fn seek<K: Kind>(this: *mut Istream<K>, work: impl FnOnce(*mut Buf<K>, *mut Position) -> *mut Position) -> *mut Istream<K> {
    let ios = ios(this);
    ios::clear_state(ios, (*ios).base.state & !ios::EOF);
    let state = input(this, true, |_, buffer| {
        let mut result = buf::start();
        if (*work(buffer, &mut result)).is_bad() { ios::FAIL } else { 0 }
    });
    ios::set_state(ios, state.unwrap_or(0));
    this
}
//= ?seekg@{is}QEAAAEAV12@V{pos}@Z
pub unsafe extern "system" fn seek_to<K: Kind>(this: *mut Istream<K>, mut position: Position) -> *mut Istream<K> {
    let position = &raw mut position;
    seek(this, |buffer, result| buf::pubseekpos(buffer, result, *position, 1))
}
//= ?seekg@{is}QEAAAEAV12@_JH@Z
pub unsafe extern "system" fn seek_by<K: Kind>(this: *mut Istream<K>, offset: i64, way: i32) -> *mut Istream<K> {
    seek(this, |buffer, result| buf::pubseekoff(buffer, result, offset, way, 1))
}
//= ?tellg@{is}QEAA?AV{pos}XZ
pub unsafe extern "system" fn tell<K: Kind>(this: *mut Istream<K>, result: *mut Position) -> *mut Position {
    result.write(buf::start());
    input(this, true, |_, buffer| {
        buf::pubseekoff(buffer, result, 0, 1, 1);
        0
    });
    result
}

// ---- Formatierte Eingabe ----

/// Zahl lesen. Das macht die Facette `num_get`.
unsafe fn number<K: Kind, T>(this: *mut Istream<K>, value: *mut T, slot: usize) -> i32 {
    input(this, false, |ios, buffer| {
        let facet = numbers::num_get::<K>(&*(*ios).base.locale);
        let (first, last) = (numbers::InIter::new(buffer), numbers::InIter::new(null_mut()));
        let (mut result, mut state) = (numbers::InIter::new(null_mut()), 0);
        type F<K, T> = this_call!(fn(*const u8, *mut numbers::InIter<K>, numbers::InIter<K>, numbers::InIter<K>,
            *mut IosBase, *mut i32, *mut T) -> *mut numbers::InIter<K>);
        facet::method::<F<K, T>>(facet, slot)(facet, &mut result, first, last, ios.cast(), &mut state, value);
        state
    }).unwrap_or(0)
}
unsafe fn read_number<K: Kind, T>(this: *mut Istream<K>, value: *mut T, slot: usize) -> *mut Istream<K> {
    let state = number(this, value, slot);
    ios::set_state(ios(this), state);
    this
}
/// `short` und `int` werden als `long` gelesen und dann auf ihren Bereich begrenzt.
unsafe fn small<K: Kind>(this: *mut Istream<K>, low: i32, high: i32, store: impl FnOnce(i32)) -> *mut Istream<K> {
    let mut value = 0;
    let mut state = number(this, &mut value, numbers::GET_I32);
    // Bis 2013 blieb bei einem Fehler der alte Wert stehen.
    if cfg!(old) {
        match (low..=high).contains(&value) {
            false => state |= ios::FAIL,
            true if state & ios::FAIL == 0 && (*ios(this)).base.state == 0 => store(value),
            true => {}
        }
        ios::set_state(ios(this), state);
        return this;
    }
    if state & ios::FAIL == 0 && (*ios(this)).base.state == 0 || value != 0 {
        if !(low..=high).contains(&value) {
            state |= ios::FAIL;
        }
        store(value.clamp(low, high));
    } else if (*ios(this)).base.state == 0 {
        store(0);
    }
    ios::set_state(ios(this), state);
    this
}
//= ??5{is}QEAAAEAV01@AEAF@Z
pub unsafe extern "system" fn read_i16<K: Kind>(this: *mut Istream<K>, value: *mut i16) -> *mut Istream<K> {
    small(this, i16::MIN.into(), i16::MAX.into(), |number| value.write(number as i16))
}
//= ??5{is}QEAAAEAV01@AEAH@Z
pub unsafe extern "system" fn read_int<K: Kind>(this: *mut Istream<K>, value: *mut i32) -> *mut Istream<K> {
    small(this, i32::MIN, i32::MAX, |number| value.write(number))
}
//= ??5{is}QEAAAEAV01@AEAG@Z
pub unsafe extern "system" fn read_u16<K: Kind>(this: *mut Istream<K>, value: *mut u16) -> *mut Istream<K> {
    read_number(this, value, numbers::GET_U16)
}
//= ??5{is}QEAAAEAV01@AEAI@Z
pub unsafe extern "system" fn read_uint<K: Kind>(this: *mut Istream<K>, value: *mut u32) -> *mut Istream<K> {
    read_number(this, value, numbers::GET_UINT)
}
//= ??5{is}QEAAAEAV01@AEAJ@Z
pub unsafe extern "system" fn read_i32<K: Kind>(this: *mut Istream<K>, value: *mut i32) -> *mut Istream<K> {
    read_number(this, value, numbers::GET_I32)
}
//= ??5{is}QEAAAEAV01@AEAK@Z
pub unsafe extern "system" fn read_u32<K: Kind>(this: *mut Istream<K>, value: *mut u32) -> *mut Istream<K> {
    read_number(this, value, numbers::GET_U32)
}
//= ??5{is}QEAAAEAV01@AEA_J@Z
pub unsafe extern "system" fn read_i64<K: Kind>(this: *mut Istream<K>, value: *mut i64) -> *mut Istream<K> {
    read_number(this, value, numbers::GET_I64)
}
//= ??5{is}QEAAAEAV01@AEA_K@Z
pub unsafe extern "system" fn read_u64<K: Kind>(this: *mut Istream<K>, value: *mut u64) -> *mut Istream<K> {
    read_number(this, value, numbers::GET_U64)
}
//= ??5{is}QEAAAEAV01@AEAM@Z
pub unsafe extern "system" fn read_f32<K: Kind>(this: *mut Istream<K>, value: *mut f32) -> *mut Istream<K> {
    read_number(this, value, numbers::GET_F32)
}
//= ??5{is}QEAAAEAV01@AEAN@Z
pub unsafe extern "system" fn read_f64<K: Kind>(this: *mut Istream<K>, value: *mut f64) -> *mut Istream<K> {
    read_number(this, value, numbers::GET_F64)
}
//= ??5{is}QEAAAEAV01@AEAO@Z
pub unsafe extern "system" fn read_long_double<K: Kind>(this: *mut Istream<K>, value: *mut f64) -> *mut Istream<K> {
    read_number(this, value, numbers::GET_LONG_DOUBLE)
}
//= ??5{is}QEAAAEAV01@AEA_N@Z
pub unsafe extern "system" fn read_bool<K: Kind>(this: *mut Istream<K>, value: *mut u8) -> *mut Istream<K> {
    read_number(this, value, numbers::GET_BOOL)
}
//= ??5{is}QEAAAEAV01@AEAPEAX@Z
pub unsafe extern "system" fn read_pointer<K: Kind>(this: *mut Istream<K>, value: *mut usize) -> *mut Istream<K> {
    read_number(this, value, numbers::GET_POINTER)
}
//= ??5{is}QEAAAEAV01@P6AAEAV01@AEAV01@@Z@Z
pub unsafe extern "system" fn apply<K: Kind>(this: *mut Istream<K>, function: unsafe extern "C" fn(*mut Istream<K>) -> *mut Istream<K>) -> *mut Istream<K> {
    function(this)
}
//= ??5{is}QEAAAEAV01@P6AAEAV?$basic_ios@~U?$char_traits@~@std@@@1@AEAV21@@Z@Z
//= ??5{is}QEAAAEAV01@P6AAEAVios_base@1@AEAV21@@Z@Z
pub unsafe extern "system" fn apply_ios<K: Kind>(this: *mut Istream<K>, function: unsafe extern "C" fn(*mut Ios<K>) -> *mut Ios<K>) -> *mut Istream<K> {
    function(ios(this));
    this
}
//= ??5{is}QEAAAEAV01@PEAV{buf1}@Z
pub unsafe extern "system" fn read_buffer<K: Kind>(this: *mut Istream<K>, target: *mut Buf<K>) -> *mut Istream<K> {
    let mut copied = false;
    let state = input(this, false, |_, buffer| {
        if target.is_null() {
            return 0;
        }
        let mut c = buf::sgetc(buffer);
        loop {
            if c == K::EOF {
                return ios::EOF;
            }
            if throw::catch(|| buf::sputc(target, K::char(c)) != K::EOF, || ()) != Some(true) {
                return 0;
            }
            copied = true;
            c = buf::snextc(buffer);
        }
    });
    ios::set_state(ios(this), state.unwrap_or(0) | if copied { 0 } else { ios::FAIL });
    this
}

// Als Funktion nur in msvcp120, später steht sie in den Kopfdateien.
//= ?ws@std@@YAAEAV?$basic_istream@~U?$char_traits@~@std@@@1@AEAV21@@Z
pub unsafe extern "C" fn skip_space<K: Kind>(this: *mut Istream<K>) -> *mut Istream<K> {
    let state = input(this, true, |ios, buffer| {
        let facet = ctype::facet_of::<K>(&*(*ios).base.locale);
        let mut c = buf::sgetc(buffer);
        while c != K::EOF && ctype::is_space::<K>(facet, K::char(c)) {
            c = buf::snextc(buffer);
        }
        if c == K::EOF { ios::EOF } else { 0 }
    });
    ios::set_state(ios(this), state.unwrap_or(0));
    this
}
/// Eingabe eines Standardstroms, der seinen Platz schon hat
pub unsafe fn standard<K: Kind>(this: *mut Istream<K>, buffer: *mut Buf<K>, tie: *mut Ostream<K>) {
    new_choice(this, buffer, false, false, 1);
    (*ios(this)).tie = tie;
}
