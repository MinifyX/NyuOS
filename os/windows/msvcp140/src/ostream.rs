// SPDX-License-Identifier: GPL-2.0-or-later
//! `basic_ostream`: Ausgabe. `basic_ios` ist eine virtuelle Basis, wo sie liegt, steht in einer Tabelle.
use crate::{buf::{Buf, Position}, ios::{Ios, IosBase}, *};

#[repr(C)]
pub struct Ostream<K: Kind> {
    bases: *const i32,
    kind: core::marker::PhantomData<K>,
}
/// Von `basic_ostream` bis `basic_ios`, wenn nichts davon abgeleitet ist
const TO_IOS: usize = if cfg!(target_arch = "x86") { 8 } else { 16 - ios::GAP };
const SIZE: usize = TO_IOS + size_of::<Ios<Narrow>>();

pub unsafe fn ios<K: Kind>(this: *mut Ostream<K>) -> *mut Ios<K> {
    this.cast::<u8>().offset((*this).bases.add(1).read() as isize).cast()
}
/// Trägt die Tabelle ein.
unsafe fn set_table<K: Kind>(this: *mut Ostream<K>) {
    let ios = ios(this);
    (*ios).base.table = place::vt_ostream::<K>();
    ios::set_distance(ios, (*this).bases, TO_IOS);
}
//= ??0{os}QEAA@PEAV{buf1}_N@Z
pub unsafe extern "system" fn new_with<K: Kind>(this: *mut Ostream<K>, buffer: *mut Buf<K>, standard: bool, whole: i32) -> *mut Ostream<K> {
    prepare(this, whole);
    ios::init(ios(this), buffer, standard);
    this
}
//= ??0{os}QEAA@W4_Uninitialized@1@_N@Z
pub unsafe extern "system" fn new_later<K: Kind>(this: *mut Ostream<K>, _later: i32, standard: bool, whole: i32) -> *mut Ostream<K> {
    prepare(this, whole);
    if standard {
        ios::add_standard(ios(this).cast());
    }
    this
}
//= ??0{os}IEAA@$$QEAV01@@Z
pub unsafe extern "system" fn new_moved<K: Kind>(this: *mut Ostream<K>, from: *mut Ostream<K>, whole: i32) -> *mut Ostream<K> {
    prepare(this, whole);
    ios::init(ios(this), null_mut(), false);
    ios::move_from(ios(this), ios(from));
    this
}
unsafe fn prepare<K: Kind>(this: *mut Ostream<K>, whole: i32) {
    if whole != 0 {
        (*this).bases = place::vb_ostream::<K>() as *const i32;
    }
    set_table(this);
}
//= ??4{os}IEAAAEAV01@$$QEAV01@@Z
pub unsafe extern "system" fn assign<K: Kind>(this: *mut Ostream<K>, from: *mut Ostream<K>) -> *mut Ostream<K> {
    swap(this, from);
    this
}
//= 2012: ?swap@{os}IEAAXAEAV12@@Z
//= 2010: ?swap@{os}QEAAXAEAV12@@Z
pub unsafe extern "system" fn swap<K: Kind>(this: *mut Ostream<K>, other: *mut Ostream<K>) {
    if this != other {
        ios::swap(ios(this), ios(other));
    }
}
// Der Zeiger zeigt hier auf den Teil `basic_ios`.
//= ??1{os}UEAA@XZ
pub unsafe extern "system" fn drop<K: Kind>(at_ios: *mut u8) {
    set_table::<K>(at_ios.sub(TO_IOS).cast());
}
//= ??_D{os}QEAAXXZ
pub unsafe extern "system" fn drop_whole<K: Kind>(this: *mut u8) {
    drop::<K>(this.add(TO_IOS));
    ios::drop::<K>(this.add(TO_IOS).cast());
}
pub unsafe extern "system" fn delete<K: Kind>(at_ios: *mut u8, flags: u32) -> *mut u8 {
    delete_object(at_ios, TO_IOS, SIZE, flags, |this| drop_whole::<K>(this))
}

/// Vor jeder Ausgabe: erst den Strom leeren, der an diesem hängt.
//= ?opfx@{os}QEAA_NXZ
pub unsafe extern "system" fn prefix<K: Kind>(this: *mut Ostream<K>) -> bool {
    let ios = ios(this);
    if (*ios).base.state == 0 && !(*ios).tie.is_null() && (*ios).tie != this {
        flush((*ios).tie);
    }
    (*ios).base.state == 0
}
//= ?osfx@{os}QEAAXXZ
//= ?_Osfx@{os}QEAAXXZ
pub unsafe extern "system" fn suffix<K: Kind>(this: *mut Ostream<K>) {
    let ios = ios(this);
    throw::catch(|| {
        if (*ios).base.state == 0 && (*ios).base.flags & ios::UNITBUF != 0 && buf::pubsync((*ios).buffer) == -1 {
            ios::set_state(ios, ios::BAD);
        }
    }, || ());
}
/// Rahmen aller Ausgaben: Puffer sperren, `work` ausführen, danach leeren, falls verlangt. `refused` gilt, wenn der
/// Strom schon vorher einen Fehler hatte.
unsafe fn output<K: Kind>(this: *mut Ostream<K>, refused: i32, work: impl FnOnce(*mut Ios<K>, *mut Buf<K>) -> i32) -> *mut Ostream<K> {
    let ios = ios(this);
    let buffer = (*ios).buffer;
    if !buffer.is_null() {
        buf::lock(buffer.cast());
    }
    let state = match prefix(this) {
        true => throw::guard(ios.cast(), buffer.cast(), || work(ios, buffer)).unwrap_or(0),
        false => refused,
    };
    if __uncaught_exceptions() == 0 {
        suffix(this);
    }
    if !buffer.is_null() {
        buf::unlock(buffer.cast());
    }
    ios::set_state(ios, state);
    this
}

//= ?put@{os}QEAAAEAV12@~@Z
pub unsafe extern "system" fn put<K: Kind>(this: *mut Ostream<K>, c: K::Char) -> *mut Ostream<K> {
    output(this, ios::BAD, |_, buffer| if buf::sputc(buffer, c) == K::EOF { ios::BAD } else { 0 })
}
//= ?write@{os}QEAAAEAV12@PEB~_J@Z
pub unsafe extern "system" fn write<K: Kind>(this: *mut Ostream<K>, text: *const K::Char, count: i64) -> *mut Ostream<K> {
    output(this, ios::BAD, |_, buffer| match count > 0 && buf::sputn(buffer, text, count) != count {
        true => ios::BAD,
        false => 0,
    })
}
//= ?flush@{os}QEAAAEAV12@XZ
pub unsafe extern "system" fn flush<K: Kind>(this: *mut Ostream<K>) -> *mut Ostream<K> {
    let ios = ios(this);
    let buffer = (*ios).buffer;
    #[cfg(old)]
    if !buffer.is_null() {
        return output(this, 0, |_, buffer| if buf::pubsync(buffer) == -1 { ios::BAD } else { 0 });
    }
    if !buffer.is_null() && !ios::fail(ios.cast()) {
        let failed = throw::guard(ios.cast(), null_mut(), || buf::pubsync(buffer) == -1);
        if failed == Some(true) {
            ios::set_state(ios, ios::BAD);
        }
    }
    this
}
//= ?seekp@{os}QEAAAEAV12@V{pos}@Z
pub unsafe extern "system" fn seek_to<K: Kind>(this: *mut Ostream<K>, mut position: Position) -> *mut Ostream<K> {
    let position = &raw mut position;
    seek(this, |buffer, result| buf::pubseekpos(buffer, result, *position, 2))
}
//= ?seekp@{os}QEAAAEAV12@_JH@Z
pub unsafe extern "system" fn seek_by<K: Kind>(this: *mut Ostream<K>, offset: i64, way: i32) -> *mut Ostream<K> {
    seek(this, |buffer, result| buf::pubseekoff(buffer, result, offset, way, 2))
}
unsafe fn seek<K: Kind>(this: *mut Ostream<K>, work: impl FnOnce(*mut Buf<K>, *mut Position) -> *mut Position) -> *mut Ostream<K> {
    held(this, |ios| if !ios::fail(ios.cast()) {
        let mut result = buf::start();
        if (*work((*ios).buffer, &mut result)).is_bad() {
            ios::set_state(ios, ios::FAIL);
        }
    });
    this
}
/// Bis 2013 war der Puffer auch dabei gesperrt.
unsafe fn held<K: Kind, R>(this: *mut Ostream<K>, work: impl FnOnce(*mut Ios<K>) -> R) -> R {
    let ios = ios(this);
    #[cfg(old)]
    if !(*ios).buffer.is_null() {
        let buffer = (*ios).buffer;
        buf::lock(buffer.cast());
        let result = throw::catch(|| work(ios), || {
            buf::unlock(buffer.cast());
            throw::again()
        });
        buf::unlock(buffer.cast());
        return result.unwrap_or_else(|| abort());
    }
    work(ios)
}
//= ?tellp@{os}QEAA?AV{pos}XZ
pub unsafe extern "system" fn tell<K: Kind>(this: *mut Ostream<K>, result: *mut Position) -> *mut Position {
    held(this, |ios| match ios::fail(ios.cast()) {
        true => {
            result.write(buf::start());
            result
        }
        false => buf::pubseekoff((*ios).buffer, result, 0, 1, 2),
    })
}

/// Zahl ausgeben: Den Text macht die Facette `num_put`.
unsafe fn number<K: Kind, T>(this: *mut Ostream<K>, value: T, slot: usize) -> *mut Ostream<K> {
    output(this, 0, |ios, buffer| {
        let facet = numbers::num_put::<K>(&*(*ios).base.locale);
        let (target, mut result) = (numbers::OutIter::new(buffer), numbers::OutIter::new(buffer));
        type F<K, T> = this_call!(fn(*const u8, *mut numbers::OutIter<K>, numbers::OutIter<K>, *mut IosBase,
            <K as Kind>::Char, T) -> *mut numbers::OutIter<K>);
        facet::method::<F<K, T>>(facet, slot)(facet, &mut result, target, ios.cast(), (*ios).fill, value);
        if result.failed { ios::BAD } else { 0 }
    })
}
//= ??6{os}QEAAAEAV01@F@Z
pub unsafe extern "system" fn put_i16<K: Kind>(this: *mut Ostream<K>, value: i16) -> *mut Ostream<K> {
    let bits = matches!((*ios(this)).base.flags & ios::BASE, ios::OCT | ios::HEX);
    number(this, if bits { i32::from(value as u16) } else { value.into() }, numbers::PUT_I32)
}
//= ??6{os}QEAAAEAV01@G@Z
pub unsafe extern "system" fn put_u16<K: Kind>(this: *mut Ostream<K>, value: u16) -> *mut Ostream<K> {
    number(this, u32::from(value), numbers::PUT_U32)
}
//= ??6{os}QEAAAEAV01@H@Z
//= ??6{os}QEAAAEAV01@J@Z
pub unsafe extern "system" fn put_i32<K: Kind>(this: *mut Ostream<K>, value: i32) -> *mut Ostream<K> {
    number(this, value, numbers::PUT_I32)
}
//= ??6{os}QEAAAEAV01@I@Z
//= ??6{os}QEAAAEAV01@K@Z
pub unsafe extern "system" fn put_u32<K: Kind>(this: *mut Ostream<K>, value: u32) -> *mut Ostream<K> {
    number(this, value, numbers::PUT_U32)
}
//= ??6{os}QEAAAEAV01@_J@Z
pub unsafe extern "system" fn put_i64<K: Kind>(this: *mut Ostream<K>, value: i64) -> *mut Ostream<K> {
    number(this, value, numbers::PUT_I64)
}
//= ??6{os}QEAAAEAV01@_K@Z
pub unsafe extern "system" fn put_u64<K: Kind>(this: *mut Ostream<K>, value: u64) -> *mut Ostream<K> {
    number(this, value, numbers::PUT_U64)
}
//= ??6{os}QEAAAEAV01@M@Z
pub unsafe extern "system" fn put_f32<K: Kind>(this: *mut Ostream<K>, value: f32) -> *mut Ostream<K> {
    number(this, f64::from(value), numbers::PUT_F64)
}
//= ??6{os}QEAAAEAV01@N@Z
pub unsafe extern "system" fn put_f64<K: Kind>(this: *mut Ostream<K>, value: f64) -> *mut Ostream<K> {
    number(this, value, numbers::PUT_F64)
}
//= ??6{os}QEAAAEAV01@O@Z
pub unsafe extern "system" fn put_long_double<K: Kind>(this: *mut Ostream<K>, value: f64) -> *mut Ostream<K> {
    number(this, value, numbers::PUT_LONG_DOUBLE)
}
//= ??6{os}QEAAAEAV01@_N@Z
pub unsafe extern "system" fn put_bool<K: Kind>(this: *mut Ostream<K>, value: bool) -> *mut Ostream<K> {
    number(this, value, numbers::PUT_BOOL)
}
//= ??6{os}QEAAAEAV01@PEBX@Z
pub unsafe extern "system" fn put_pointer<K: Kind>(this: *mut Ostream<K>, value: *const u8) -> *mut Ostream<K> {
    number(this, value, numbers::PUT_POINTER)
}
//= ??6{os}QEAAAEAV01@P6AAEAV01@AEAV01@@Z@Z
pub unsafe extern "system" fn apply<K: Kind>(this: *mut Ostream<K>, function: unsafe extern "C" fn(*mut Ostream<K>) -> *mut Ostream<K>) -> *mut Ostream<K> {
    function(this)
}
//= ??6{os}QEAAAEAV01@P6AAEAV?$basic_ios@~U?$char_traits@~@std@@@1@AEAV21@@Z@Z
//= ??6{os}QEAAAEAV01@P6AAEAVios_base@1@AEAV21@@Z@Z
pub unsafe extern "system" fn apply_ios<K: Kind>(this: *mut Ostream<K>, function: unsafe extern "C" fn(*mut Ios<K>) -> *mut Ios<K>) -> *mut Ostream<K> {
    function(ios(this));
    this
}
//= ??6{os}QEAAAEAV01@PEAV{buf1}@Z
pub unsafe extern "system" fn put_buffer<K: Kind>(this: *mut Ostream<K>, source: *mut Buf<K>) -> *mut Ostream<K> {
    if source.is_null() {
        ios::set_state(ios(this), ios::BAD);
        return this;
    }
    let mut state = ios::FAIL;
    output(this, 0, |ios, buffer| {
        // Fehler der Quelle sind kein Fehler dieses Stroms, die beendet nur das Kopieren.
        while let Some(c) = throw::catch(|| buf::sgetc(source), || {
            if (*ios).base.except & ios::FAIL != 0 {
                (*ios).base.state |= ios::FAIL;
                if !buffer.is_null() {
                    buf::unlock(buffer.cast());
                }
                throw::again()
            }
        }) {
            if c == K::EOF || buf::sputc(buffer, K::char(c)) == K::EOF {
                break;
            }
            state = 0;
            buf::sbumpc(source);
        }
        0
    });
    (*ios(this)).base.width = 0;
    ios::set_state(ios(this), state);
    this
}
/// Setzt die Tabelle für `basic_iostream` und alles darin.
pub unsafe fn set_bases<K: Kind>(this: *mut Ostream<K>, bases: usize) {
    (*this).bases = bases as *const i32;
}
/// Einer der Standardströme, der seinen Platz schon hat
pub unsafe fn standard<K: Kind>(this: *mut Ostream<K>, buffer: *mut Buf<K>, tie: *mut Ostream<K>) {
    new_with(this, buffer, false, 1);
    (*ios(this)).tie = tie;
}
