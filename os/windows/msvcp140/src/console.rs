// SPDX-License-Identifier: GPL-2.0-or-later
//! `cin`, `cout`, `cerr` und `clog`. Sie haben keinen eigenen Puffer, sondern benutzen den der C-Bibliothek, damit sich
//! `printf` und `cout` abwechseln dürfen.
use crate::{buf::Buf, ios::UNITBUF, istream::Istream, ostream::Ostream, *};
use core::sync::atomic::{AtomicI32, Ordering::*};

#[repr(C)]
pub struct Console<K: Kind> {
    base: Buf<K>,
    file: *mut u8,
    /// Zuletzt gelesen, für `unget`
    last: K::Int,
}
#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn __acrt_iob_func(number: u32) -> *mut u8;
    fn _lock_file(file: *mut u8);
    fn _unlock_file(file: *mut u8);
    fn fputc(c: i32, file: *mut u8) -> i32;
    fn fgetc(file: *mut u8) -> i32;
    fn ungetc(c: i32, file: *mut u8) -> i32;
    fn fputwc(c: u16, file: *mut u8) -> u16;
    fn fgetwc(file: *mut u8) -> u16;
    fn ungetwc(c: u16, file: *mut u8) -> u16;
    fn fwrite(from: *const u8, size: usize, count: usize, file: *mut u8) -> usize;
    fn fflush(file: *mut u8) -> i32;
}
unsafe fn file<K: Kind>(this: *mut Buf<K>) -> *mut u8 {
    (*this.cast::<Console<K>>()).file
}
/// Aus dem schmalen oder breiten Ergebnis der C-Bibliothek. Beide Typen kann Rust hier nicht unterscheiden.
unsafe fn int<K: Kind>(narrow: i32, wide: u16) -> K::Int {
    match K::INDEX {
        0 => core::mem::transmute_copy(&narrow),
        _ => core::mem::transmute_copy(&wide),
    }
}
pub unsafe extern "system" fn lock<K: Kind>(this: *mut Buf<K>) {
    _lock_file(file(this));
}
pub unsafe extern "system" fn unlock<K: Kind>(this: *mut Buf<K>) {
    _unlock_file(file(this));
}
pub unsafe extern "system" fn overflow<K: Kind>(this: *mut Buf<K>, c: K::Int) -> K::Int {
    if c == K::EOF {
        return K::SOME;
    }
    let code = K::code(K::char(c));
    match K::INDEX {
        0 => int::<K>(fputc(code as i32, file(this)), 0),
        _ => int::<K>(0, fputwc(code as u16, file(this))),
    }
}
pub unsafe extern "system" fn xsputn<K: Kind>(this: *mut Buf<K>, text: *const K::Char, count: i64) -> i64 {
    let count = count.max(0);
    if K::INDEX == 0 {
        return fwrite(text.cast(), 1, count as usize, file(this)) as i64;
    }
    (0..count).find(|&i| overflow(this, K::int(*text.add(i as usize))) == K::EOF).unwrap_or(count)
}
pub unsafe extern "system" fn uflow<K: Kind>(this: *mut Buf<K>) -> K::Int {
    let c = match K::INDEX {
        0 => int::<K>(fgetc(file(this)), 0),
        _ => int::<K>(0, fgetwc(file(this))),
    };
    (*this.cast::<Console<K>>()).last = c;
    c
}
unsafe fn give_back<K: Kind>(this: *mut Buf<K>, c: K::Int) -> K::Int {
    let code = K::code(K::char(c));
    match K::INDEX {
        0 => int::<K>(ungetc(code as i32, file(this)), 0),
        _ => int::<K>(0, ungetwc(code as u16, file(this))),
    }
}
pub unsafe extern "system" fn underflow<K: Kind>(this: *mut Buf<K>) -> K::Int {
    let before = (*this.cast::<Console<K>>()).last;
    let c = uflow(this);
    if c != K::EOF {
        give_back(this, c);
        (*this.cast::<Console<K>>()).last = before;
    }
    c
}
pub unsafe extern "system" fn pbackfail<K: Kind>(this: *mut Buf<K>, c: K::Int) -> K::Int {
    let last = core::mem::replace(&mut (*this.cast::<Console<K>>()).last, K::EOF);
    let c = if c == K::EOF { last } else { c };
    if c == K::EOF { K::EOF } else { give_back(this, c) }
}
pub unsafe extern "system" fn sync<K: Kind>(this: *mut Buf<K>) -> i32 {
    if fflush(file(this)) == 0 { 0 } else { -1 }
}

/// Eingabe, Ausgabe, Fehler
pub type Buffers<K> = [core::mem::MaybeUninit<Console<K>>; 3];
static mut NARROW: Buffers<Narrow> = [const { core::mem::MaybeUninit::uninit() }; 3];
static mut WIDE: Buffers<Wide> = [const { core::mem::MaybeUninit::uninit() }; 3];
static mut SHORT: Buffers<Short> = [const { core::mem::MaybeUninit::uninit() }; 3];

unsafe fn open<K: Kind>(buffers: *mut Buffers<K>) {
    let [input, output, error] = core::array::from_fn(|i| {
        let buffer = (*buffers)[i].as_mut_ptr();
        buf::new_buf(buffer.cast::<Buf<K>>());
        buf::set_table(buffer.cast::<Buf<K>>(), place::vt_console::<K>());
        ((*buffer).file, (*buffer).last) = (__acrt_iob_func(i as u32), K::EOF);
        buffer.cast::<Buf<K>>()
    });
    let stream = |place: usize| place as *mut Ostream<K>;
    let (cout, cerr, clog) = (stream(place::std_out::<K>()), stream(place::std_err::<K>()), stream(place::std_log::<K>()));
    let cin = place::std_in::<K>() as *mut Istream<K>;
    ostream::standard(cout, output, null_mut());
    ostream::standard(cerr, error, cout);
    ostream::standard(clog, error, null_mut());
    (*ostream::ios(cerr)).base.flags |= UNITBUF;
    istream::standard(cin, input, cout);
    (place::ptr_in::<K>() as *mut *mut Istream<K>).write(cin);
    for (place, stream) in [(place::ptr_out::<K>(), cout), (place::ptr_err::<K>(), cerr), (place::ptr_log::<K>(), clog)] {
        (place as *mut *mut Ostream<K>).write(stream);
    }
}
/// Die Ströme gibt es ab dem Laden der Bibliothek und bis zum Ende des Programms.
pub fn prepare() {
    unsafe {
        open(&raw mut NARROW);
        open(&raw mut WIDE);
        open(&raw mut SHORT);
        (place::init_count() as *mut i32).write(1);
        (place::winit_count() as *mut i32).write(1);
    }
}
unsafe fn flush_all<K: Kind>() {
    for place in [place::ptr_out::<K>(), place::ptr_err::<K>(), place::ptr_log::<K>()] {
        ostream::flush(*(place as *mut *mut Ostream<K>));
    }
}

// Jede Datei eines Programms, die die Ströme benutzt, meldet sich an und wieder ab. Nach der letzten wird geleert.
fn count(place: usize) -> &'static AtomicI32 {
    unsafe { AtomicI32::from_ptr(place as *mut i32) }
}
//= ??0Init@ios_base@std@@QEAA@XZ
pub unsafe extern "system" fn init_new(this: *mut u8) -> *mut u8 {
    init_enter(this);
    this
}
//= ?_Init_ctor@Init@ios_base@std@@CAXPEAV123@@Z
pub unsafe extern "C" fn init_enter(_this: *mut u8) {
    count(place::init_count()).fetch_add(1, AcqRel);
}
//= ??1Init@ios_base@std@@QEAA@XZ
//= ?_Init_dtor@Init@ios_base@std@@CAXPEAV123@@Z
pub unsafe extern "system" fn init_leave(_this: *mut u8) {
    if count(place::init_count()).fetch_sub(1, AcqRel) == 2 {
        flush_all::<Narrow>();
    }
}
//= ?_Init_cnt_func@Init@ios_base@std@@CAAEAHXZ
pub extern "C" fn init_counter() -> *mut i32 {
    place::init_count() as *mut i32
}
//= ??0_Winit@std@@QEAA@XZ
//= ??0_UShinit@std@@QEAA@XZ
pub unsafe extern "system" fn winit_new(this: *mut u8) -> *mut u8 {
    count(place::winit_count()).fetch_add(1, AcqRel);
    this
}
//= ??1_Winit@std@@QEAA@XZ
//= ??1_UShinit@std@@QEAA@XZ
pub unsafe extern "system" fn winit_leave(_this: *mut u8) {
    if count(place::winit_count()).fetch_sub(1, AcqRel) == 2 {
        flush_all::<Wide>();
        flush_all::<Short>();
    }
}
// Diese Klassen haben keinen Inhalt, beim Zuweisen ist nichts zu tun.
//= ??4Init@ios_base@std@@QEAAAEAV012@AEBV012@@Z
//= ??4_Winit@std@@QEAAAEAV01@AEBV01@@Z
//= ??4_UShinit@std@@QEAAAEAV01@AEBV01@@Z
//= ??4_Init_locks@std@@QEAAAEAV01@AEBV01@@Z
//= 2012: ??4_Facet_base@std@@QEAAAEAV01@AEBV01@@Z
//= ??4_Crt_new_delete@std@@QEAAAEAU01@$$QEAU01@@Z
//= ??4_Crt_new_delete@std@@QEAAAEAU01@AEBU01@@Z
//= ??4?$_Iosb@H@std@@QEAAAEAV01@AEBV01@@Z
//= ??4?$_Iosb@H@std@@QEAAAEAV01@$$QEAV01@@Z
pub extern "system" fn same(this: *mut u8, _from: *const u8) -> *mut u8 {
    this
}
