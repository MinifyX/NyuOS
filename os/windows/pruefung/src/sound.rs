// SPDX-License-Identifier: GPL-2.0-or-later
//! Ton auf vier Wegen: WASAPI, `waveOut`, DirectSound und `PlaySound`. `run.py` nimmt auf, was die Karte bekommt, und misst Höhe und Lautstärke nach.
//! Vom Mikrofon kommt auf zwei Wegen Stille, denn erlaubt hat es hier niemand. Geprüft wird dabei der Takt.
use crate::wide;
use alloc::{boxed::Box, vec, vec::Vec};
use ::com::{guid, Guid};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, Ordering::SeqCst}};
use nt::Word;

#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoUninitialize();
    fn CoCreateInstance(class: *const u8, outer: u64, context: u32, interface: *const u8, result: *mut u64) -> u32;
    fn CoTaskMemFree(memory: *mut u16);
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn CloseHandle(handle: u64) -> i32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn Sleep(milliseconds: u32);
    fn GetCurrentThreadId() -> u32;
}
#[bridge::import]
#[link(name = "winmm", kind = "raw-dylib")]
extern "system" {
    fn waveOutGetNumDevs() -> u32;
    fn waveOutOpen(result: *mut u64, device: u32, format: *const u8, target: u64, instance: u64, flags: u32) -> u32;
    fn waveOutPrepareHeader(handle: u64, header: *mut Header, size: u32) -> u32;
    fn waveOutUnprepareHeader(handle: u64, header: *mut Header, size: u32) -> u32;
    fn waveOutWrite(handle: u64, header: *mut Header, size: u32) -> u32;
    fn waveOutPause(handle: u64) -> u32;
    fn waveOutRestart(handle: u64) -> u32;
    fn waveOutReset(handle: u64) -> u32;
    fn waveOutClose(handle: u64) -> u32;
    fn waveOutGetPosition(handle: u64, time: *mut [u32; 3], size: u32) -> u32;
    fn waveOutGetDevCapsW(device: u64, caps: *mut u8, size: u32) -> u32;
    fn waveInGetNumDevs() -> u32;
    fn waveInGetDevCapsW(device: u64, caps: *mut u8, size: u32) -> u32;
    fn waveInOpen(result: *mut u64, device: u32, format: *const u8, target: u64, instance: u64, flags: u32) -> u32;
    fn waveInPrepareHeader(handle: u64, header: *mut Header, size: u32) -> u32;
    fn waveInUnprepareHeader(handle: u64, header: *mut Header, size: u32) -> u32;
    fn waveInAddBuffer(handle: u64, header: *mut Header, size: u32) -> u32;
    fn waveInStart(handle: u64) -> u32;
    fn waveInStop(handle: u64) -> u32;
    fn waveInReset(handle: u64) -> u32;
    fn waveInClose(handle: u64) -> u32;
    fn PlaySoundW(name: *const u16, module: u64, flags: u32) -> i32;
}
#[bridge::import]
#[link(name = "dsound", kind = "raw-dylib")]
extern "system" {
    fn DirectSoundCreate8(device: *const Guid, result: *mut u64, outer: u64) -> u32;
    fn DirectSoundEnumerateW(call: u64, context: u64) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetDesktopWindow() -> u64;
}
/// WAVEHDR
#[repr(C)]
struct Header {
    data: Word,
    length: u32,
    recorded: u32,
    user: Word,
    flags: u32,
    loops: u32,
    next: Word,
    reserved: Word,
}
const DEVICES: Guid = guid(0xbcde_0395, 0xe52f, 0x467c, [0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e]);
const ENUMERATOR: Guid = guid(0xa956_64d2, 0x9614, 0x4f35, [0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6]);
const CLIENT: Guid = guid(0x1cb9_ad4c, 0xdbfa, 0x4c32, [0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2]);
const RENDER: Guid = guid(0xf294_acfc, 0x3146, 0x4483, [0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2]);
const CAPTURE: Guid = guid(0xc8ad_bd64, 0xe71e, 0x48a0, [0xa4, 0xde, 0x18, 0x5c, 0x39, 0x5c, 0xd3, 0x17]);
const CLOCK: Guid = guid(0xcd63_314f, 0x3fba, 0x4a1b, [0x81, 0x2c, 0xef, 0x96, 0x35, 0x87, 0x28, 0xe7]);
const VOLUME: Guid = guid(0x87ce_5498, 0x68d6, 0x44e5, [0x92, 0x15, 0x6d, 0xa4, 0x7e, 0xf8, 0x83, 0xd8]);

/// Ruft Methode `$at` auf. Alle Werte stehen in der Breite des Programms.
macro_rules! call {
    ($object:expr, $at:literal $(, $value:expr => $kind:ty)*) => {{
        let object = $object;
        let method: unsafe extern "system" fn(Word $(, $kind)*) -> u32 = ::com::method(object.into(), $at);
        method(object $(, $value)*)
    }};
}
/// Eine Sinuswelle, `steps` Werte je Runde. Ohne Bibliothek dreht sich dafür ein Zeiger im Kreis.
fn wave(steps: f64, count: usize) -> Vec<f64> {
    let angle = core::f64::consts::TAU / steps;
    let square = angle * angle;
    let turn = (1..16).rev().fold(1.0, |sum, n| 1.0 - sum * square / f64::from((2 * n - 1) * 2 * n));
    let side = (1..16).rev().fold(1.0, |sum, n| 1.0 - sum * square / f64::from(2 * n * (2 * n + 1))) * angle;
    let (mut x, mut y) = (1.0, 0.0);
    (0..count).map(|_| {
        let value = y;
        (x, y) = (x * turn - y * side, x * side + y * turn);
        value
    }).collect()
}

/// Links 400 Hertz, halb laut, als Kommazahlen
unsafe fn modern() {
    let (mut devices, mut result) = (0u64, 0);
    assert_eq!(CoCreateInstance((&DEVICES as *const Guid).cast(), 0, 1, (&ENUMERATOR as *const Guid).cast(), &mut devices), 0);
    let devices = devices as Word;
    let (mut device, mut list, mut count, mut name) = (0, 0, 9u32, null_mut::<u16>());
    assert_eq!(call!(devices, 3, 2 => u32, 1 => u32, &mut list => *mut Word), 0);
    assert_eq!((call!(list, 3, &mut count => *mut u32), count), (0, 2));
    assert_eq!(call!(devices, 4, 0 => u32, 0 => u32, &mut device => *mut Word), 0);
    // Über seine Kennung findet man es wieder.
    assert_eq!(call!(device, 5, &mut name => *mut *mut u16), 0);
    assert_eq!(call!(devices, 5, name => *const u16, &mut result => *mut Word), 0);
    ::com::release(result.into());
    CoTaskMemFree(name);
    let (mut client, mut format, mut period, mut frames) = (0, null_mut::<u8>(), 0i64, 0u32);
    assert_eq!(call!(device, 3, &CLIENT => *const Guid, 1 => u32, 0 => Word, &mut client => *mut Word), 0);
    assert_eq!(call!(client, 4, &mut frames => *mut u32), 0x8889_0001);
    assert_eq!(call!(client, 8, &mut format => *mut *mut u8), 0);
    // Zwei Kanäle, 48000 Hertz, 8 Bytes je Bild
    assert_eq!((format.add(2).cast::<u16>().read(), format.add(4).cast::<u32>().read(), format.add(12).cast::<u16>().read()), (2, 48_000, 8));
    assert_eq!((call!(client, 9, &mut period => *mut i64, null_mut() => *mut i64), period), (0, 100_000));
    // Mit einer anderen Rate nur, wenn das Programm das Umrechnen erlaubt
    let (other, mut closest) = (shape(1, 44_100, 16, 1), null_mut::<u8>());
    assert_eq!(call!(client, 7, 0 => u32, other.as_ptr() => *const u8, &mut closest => *mut *mut u8), 1);
    CoTaskMemFree(closest.cast());
    assert_eq!(call!(client, 3, 0 => u32, 0 => u32, 0 => i64, 0 => i64, other.as_ptr() => *const u8, null() => *const Guid), 0x8889_0008);
    assert_eq!(call!(client, 3, 1 => u32, 0 => u32, 0 => i64, 0 => i64, format => *const u8, null() => *const Guid), 0x8889_000e);
    assert_eq!(call!(client, 3, 0 => u32, 0x4_0000 => u32, 1_000_000 => i64, 0 => i64, format => *const u8, null() => *const Guid), 0);
    CoTaskMemFree(format.cast());
    assert_eq!((call!(client, 4, &mut frames => *mut u32), frames), (0, 4800));
    assert_eq!(call!(client, 10), 0x8889_0014, "Ohne Ereignis startet er nicht");
    let event = CreateEventW(0, 0, 0, null());
    assert_eq!(call!(client, 13, event as Word => Word), 0);
    let (mut render, mut clock, mut volume) = (0, 0, 0);
    for (kind, place) in [(&RENDER, &mut render), (&CLOCK, &mut clock), (&VOLUME, &mut volume)] {
        assert_eq!(call!(client, 14, kind => *const Guid, place => *mut Word), 0);
    }
    assert_eq!(call!(volume, 3, 1.5 => f32, null() => *const Guid), 0x8007_0057);
    assert_eq!(call!(volume, 3, 0.5 => f32, null() => *const Guid), 0);
    let sound = wave(120.0, 24_000);
    let (mut at, mut started, mut last) = (0, false, 0u64);
    while at < sound.len() {
        let (mut waiting, mut data) = (0u32, null_mut::<u8>());
        assert_eq!(call!(client, 6, &mut waiting => *mut u32), 0);
        assert_eq!(call!(render, 3, frames - waiting + 1 => u32, &mut data => *mut *mut u8), 0x8889_0006);
        let count = ((frames - waiting) as usize).min(sound.len() - at);
        if count > 0 {
            assert_eq!(call!(render, 3, count as u32 => u32, &mut data => *mut *mut u8), 0);
            for (i, value) in sound[at..at + count].iter().enumerate() {
                data.cast::<[f32; 2]>().add(i).write([*value as f32, 0.0]);
            }
            assert_eq!(call!(render, 4, count as u32 => u32, 0 => u32), 0);
            at += count;
        }
        if !started {
            started = true;
            assert_eq!(call!(client, 10), 0);
            assert_eq!(call!(client, 10), 0x8889_0005);
        }
        assert_eq!(WaitForSingleObject(event, 2000), 0, "Der Mischer meldet sich nicht");
        let (mut place, mut time) = (0u64, 0u64);
        assert_eq!(call!(clock, 4, &mut place => *mut u64, &mut time => *mut u64), 0);
        assert!(place >= last && place <= 8 * at as u64 && time != 0, "{place} nach {last}, {at}");
        last = place;
    }
    // Am Ende war alles zu hören, und zwar genau so viel.
    for _ in 0..200 {
        assert_eq!(call!(clock, 4, &mut last => *mut u64, null_mut() => *mut u64), 0);
        if last == 8 * sound.len() as u64 {
            break;
        }
        Sleep(10);
    }
    assert_eq!(last, 8 * sound.len() as u64);
    assert_eq!((call!(client, 11), call!(client, 11), call!(client, 12)), (0, 1, 0));
    assert_eq!((call!(clock, 4, &mut last => *mut u64, null_mut() => *mut u64), last), (0, 0));
    assert_eq!(call!(volume, 3, 1.0 => f32, null() => *const Guid), 0);
    for object in [volume, clock, render, client, device, list, devices] {
        ::com::release(object.into());
    }
    CloseHandle(event);
}
/// Ein Zuhörer, der mitschreibt. Alle Schnittstellen dafür beginnen gleich, die Nummer der Methode sagt, was kam.
#[repr(C)]
struct Hearer {
    table: *const [*const (); 10],
    count: AtomicU32,
    heard: [AtomicU32; 10],
    thread: AtomicU32,
}
impl Hearer {
    fn note(&self, at: usize, value: u32) {
        self.thread.store(unsafe { GetCurrentThreadId() }, SeqCst);
        self.heard[at].store(value, SeqCst);
    }
    /// Wartet auf eine Meldung und vergisst sie.
    unsafe fn wait(&self, at: usize) -> u32 {
        for _ in 0..500 {
            let value = self.heard[at].swap(0, SeqCst);
            if value != 0 {
                return value;
            }
            Sleep(10);
        }
        panic!("Meldung {at} blieb aus");
    }
}
unsafe extern "system" fn hearer_query(this: *const Hearer, _kind: *const Guid, result: *mut Word) -> u32 {
    (*this).count.fetch_add(1, SeqCst);
    result.write(this as Word);
    0
}
unsafe extern "system" fn hearer_hold(this: *const Hearer) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn hearer_release(this: *const Hearer) -> u32 {
    (*this).count.fetch_sub(1, SeqCst) - 1
}
/// OnNotify mit AUDIO_VOLUME_NOTIFICATION_DATA
unsafe extern "system" fn hearer_whole(this: *const Hearer, data: *const u32) -> u32 {
    assert!((0.0..=1.0).contains(&data.add(5).cast::<f32>().read()) && data.add(6).read() == 2);
    (*this).note(3, data.read_unaligned());
    0
}
unsafe extern "system" fn hearer_name(this: *const Hearer, name: *const u16, _reason: *const Guid) -> u32 {
    (*this).note(3, name.read().into());
    0
}
unsafe extern "system" fn hearer_simple(this: *const Hearer, level: f32, mute: i32, reason: *const u32) -> u32 {
    (*this).note(5, (level * 100.0) as u32 + 1000 * mute as u32 + 10_000 * reason.read_unaligned());
    0
}
unsafe extern "system" fn hearer_state(this: *const Hearer, state: u32) -> u32 {
    (*this).note(8, state + 1);
    0
}
unsafe extern "system" fn hearer_two(_: *const Hearer, _: Word, _: Word) -> u32 {
    0
}
unsafe extern "system" fn hearer_four(_: *const Hearer, _: u32, _: Word, _: u32, _: Word) -> u32 {
    0
}
fn hearer(third: *const (), sixth: *const ()) -> &'static Hearer {
    let table = [hearer_query as *const (), hearer_hold as *const (), hearer_release as *const (), third, hearer_two as *const (),
        hearer_simple as *const (), sixth, hearer_two as *const (), hearer_state as *const (), hearer_two as *const ()];
    Box::leak(Box::new(Hearer { table: Box::leak(Box::new(table)), count: AtomicU32::new(1), heard: Default::default(), thread: AtomicU32::new(0) }))
}
/// Was sich am Ton ändert, erfährt, wer sich dafür anmeldet. Alle Antworten sind an Windows gemessen.
unsafe fn news() {
    const SESSIONS: Guid = guid(0x77aa_99a0, 0x1bd6, 0x484f, [0x8b, 0xc7, 0x2c, 0x65, 0x4c, 0x9a, 0x9b, 0x6f]);
    const WHOLE: Guid = guid(0x5cdf_2c82, 0x841e, 0x4546, [0x97, 0x22, 0x0c, 0xf7, 0x40, 0x78, 0x22, 0x9a]);
    let mut devices = 0u64;
    assert_eq!(CoCreateInstance((&DEVICES as *const Guid).cast(), 0, 1, (&ENUMERATOR as *const Guid).cast(), &mut devices), 0);
    let devices = devices as Word;
    let (mut device, mut sessions, mut session, mut volume, mut whole) = (0, 0, 0, 0, 0);
    assert_eq!(call!(devices, 4, 0 => u32, 0 => u32, &mut device => *mut Word), 0);
    assert_eq!(call!(device, 3, &SESSIONS => *const Guid, 1 => u32, 0 => Word, &mut sessions => *mut Word), 0);
    assert_eq!(call!(device, 3, &WHOLE => *const Guid, 1 => u32, 0 => Word, &mut whole => *mut Word), 0);
    assert_eq!(call!(sessions, 3, null() => *const Guid, 0 => u32, &mut session => *mut Word), 0);
    assert_eq!(call!(sessions, 4, null() => *const Guid, 0 => u32, &mut volume => *mut Word), 0);

    // Geräte: Das Objekt wird nicht gezählt.
    let one = hearer(hearer_two as *const (), hearer_two as *const ());
    let (own, other) = (one as *const Hearer as Word, hearer(hearer_two as *const (), hearer_two as *const ()) as *const Hearer as Word);
    assert_eq!((call!(devices, 6, 0 => Word), call!(devices, 7, 0 => Word), call!(devices, 7, other => Word)), (0x8000_4003, 0x8000_4003, 0x8007_0490));
    assert_eq!((call!(devices, 6, own => Word), one.count.load(SeqCst), call!(devices, 7, own => Word)), (0, 1, 0));

    // Die eigene Sitzung. Der Grund kommt mit, und zwar aus einem anderen Thread.
    let one = hearer(hearer_name as *const (), hearer_four as *const ());
    let own = one as *const Hearer as Word;
    assert_eq!((call!(session, 10, 0 => Word), call!(session, 11, other => Word)), (0x8000_4003, 0x8007_0490));
    assert_eq!((call!(session, 10, own => Word), one.count.load(SeqCst)), (0, 2));
    let reason = [7u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!((call!(volume, 3, 0.5 => f32, reason.as_ptr() => *const u8), one.wait(5)), (0, 70_050));
    assert_ne!(one.thread.load(SeqCst), GetCurrentThreadId());
    // Auch wenn es dabei bleibt, wie es war
    assert_eq!((call!(volume, 3, 0.5 => f32, reason.as_ptr() => *const u8), one.wait(5)), (0, 70_050));
    assert_eq!((call!(volume, 5, 1 => i32, null() => *const u8), one.wait(5)), (0, 1050));
    assert_eq!((call!(volume, 5, 0 => i32, null() => *const u8), one.wait(5)), (0, 50));
    assert_eq!((call!(volume, 3, 1.0 => f32, null() => *const u8), one.wait(5)), (0, 100));
    assert_eq!((call!(session, 5, wide("Test").as_ptr() => *const u16, null() => *const u8), one.wait(3)), (0, u32::from(b'T')));
    assert_eq!(call!(session, 5, wide("").as_ptr() => *const u16, null() => *const u8), 0);
    // Ein Strom läuft an und hält wieder.
    let (mut client, mut format) = (0, null_mut::<u8>());
    assert_eq!(call!(device, 3, &CLIENT => *const Guid, 1 => u32, 0 => Word, &mut client => *mut Word), 0);
    assert_eq!(call!(client, 8, &mut format => *mut *mut u8), 0);
    assert_eq!(call!(client, 3, 0 => u32, 0 => u32, 1_000_000 => i64, 0 => i64, format => *const u8, null() => *const Guid), 0);
    CoTaskMemFree(format.cast());
    assert_eq!((call!(client, 10), one.wait(8), call!(client, 11), one.wait(8)), (0, 2, 0, 1));
    assert_eq!(call!(session, 11, own => Word), 0);
    Sleep(50);
    assert_eq!(one.count.load(SeqCst), 1);
    one.heard[5].store(0, SeqCst);
    assert_eq!(call!(volume, 3, 1.0 => f32, null() => *const u8), 0);
    Sleep(300);
    assert_eq!(one.heard[5].load(SeqCst), 0, "Nach dem Abmelden kommt nichts mehr");

    // Die Lautstärke des ganzen Rechners
    let one = hearer(hearer_whole as *const (), hearer_two as *const ());
    let own = one as *const Hearer as Word;
    assert_eq!((call!(whole, 3, 0 => Word), call!(whole, 4, 0 => Word), call!(whole, 4, other => Word)), (0x8007_0057, 0x8007_0057, 0));
    assert_eq!((call!(whole, 3, own => Word), one.count.load(SeqCst)), (0, 2));
    let mut level = 0f32;
    assert_eq!(call!(whole, 9, &mut level => *mut f32), 0);
    assert_eq!((call!(whole, 7, level => f32, reason.as_ptr() => *const u8), one.wait(3)), (0, 7));
    assert_eq!(call!(whole, 4, own => Word), 0);
    Sleep(50);
    assert_eq!(one.count.load(SeqCst), 1);
    for object in [client, volume, session, sessions, whole, device, devices] {
        ::com::release(object.into());
    }
}
/// Aufnehmen: Der Takt stimmt, und ohne Ja kommt nur Stille.
unsafe fn listen() {
    let mut devices = 0u64;
    assert_eq!(CoCreateInstance((&DEVICES as *const Guid).cast(), 0, 1, (&ENUMERATOR as *const Guid).cast(), &mut devices), 0);
    let devices = devices as Word;
    let (mut device, mut same, mut name, mut client, mut capture, mut wrong) = (0, 0, null_mut::<u16>(), 0, 0, 0);
    assert_eq!(call!(devices, 4, 1 => u32, 2 => u32, &mut device => *mut Word), 0);
    assert_eq!(call!(device, 5, &mut name => *mut *mut u16), 0);
    assert_eq!(call!(devices, 5, name => *const u16, &mut same => *mut Word), 0);
    // Die zweite Stelle der Kennung nennt die Richtung.
    assert_eq!(name.add(5).read(), u16::from(b'1'));
    CoTaskMemFree(name);
    assert_eq!(call!(same, 3, &CLIENT => *const Guid, 1 => u32, 0 => Word, &mut client => *mut Word), 0);
    // Ein Kanal, 16000 Hertz, 16 Bit, so nimmt Sprache oft auf.
    let (format, event, mut frames) = (shape(1, 16_000, 16, 1), CreateEventW(0, 0, 0, null()), 0u32);
    assert_eq!(call!(client, 3, 0 => u32, 0x8004_0000 => u32, 2_000_000 => i64, 0 => i64, format.as_ptr() => *const u8, null() => *const Guid), 0);
    assert_eq!((call!(client, 4, &mut frames => *mut u32), frames), (0, 3200));
    assert_eq!((call!(client, 14, &RENDER => *const Guid, &mut wrong => *mut Word), wrong), (0x8000_4002, 0));
    assert_eq!(call!(client, 14, &CAPTURE => *const Guid, &mut capture => *mut Word), 0);
    let (mut data, mut flags, mut place, mut time) = (null_mut::<u8>(), 0u32, 0u64, 0u64);
    assert_eq!(call!(capture, 3, &mut data => *mut *mut u8, &mut frames => *mut u32, &mut flags => *mut u32, null_mut() => *mut u64, null_mut() => *mut u64), 0x0889_0001);
    assert_eq!((call!(client, 13, event as Word => Word), call!(client, 10)), (0, 0));
    let (mut got, mut last, mut again) = (0u32, 0, true);
    while got < 8000 {
        assert_eq!(WaitForSingleObject(event, 2000), 0, "Vom Mikrofon kommt nichts");
        loop {
            let mut next = 0;
            assert_eq!(call!(capture, 5, &mut next => *mut u32), 0);
            if next == 0 {
                break;
            }
            assert_eq!(call!(capture, 3, &mut data => *mut *mut u8, &mut frames => *mut u32, &mut flags => *mut u32, &mut place => *mut u64, &mut time => *mut u64), 0);
            assert!(frames >= next && frames <= 160 && (place >= last || got == 0) && time != 0, "{frames} {next} {place} {last}");
            assert!(core::slice::from_raw_parts(data.cast::<i16>(), frames as usize).iter().all(|value| *value == 0), "Das Mikrofon hört ohne Erlaubnis mit");
            assert_eq!(call!(capture, 4, frames + 1 => u32), 0x8889_0009);
            // Einmal zurückgelegt, kommt dasselbe noch einmal.
            if core::mem::take(&mut again) {
                let before = place;
                assert_eq!(call!(capture, 4, 0 => u32), 0);
                assert_eq!(call!(capture, 3, &mut data => *mut *mut u8, &mut frames => *mut u32, &mut flags => *mut u32, &mut place => *mut u64, &mut time => *mut u64), 0);
                assert!(place == before, "{place} statt {before}");
            }
            assert_eq!(call!(capture, 4, frames => u32), 0);
            (got, last) = (got + frames, place + u64::from(frames));
        }
    }
    assert_eq!((call!(client, 11), call!(client, 12)), (0, 0));
    for object in [capture, client, same, device, devices] {
        ::com::release(object.into());
    }
    // Dasselbe mit `waveIn`: zwei Kanäle, 44100 Hertz, zwei ganze Stücke, und das dritte kommt halb voll zurück.
    const SIZE: u32 = size_of::<Header>() as u32;
    let mut caps = [0u8; 84];
    assert_eq!((waveInGetNumDevs(), waveInGetDevCapsW(0, caps.as_mut_ptr(), 80), caps[8], caps[76]), (1, 0, b'M', 2));
    let (format, mut wave) = (shape(2, 44_100, 16, 1), 0);
    assert_eq!(waveInOpen(&mut wave, u32::MAX, format.as_ptr(), event, 0, 0x5_0000), 0);
    assert_eq!(waveOutClose(wave), 5, "Das ist keine Ausgabe");
    let mut sound = [vec![7u8; 17_640], vec![7u8; 17_640], vec![7u8; 176_400]];
    let mut headers: Vec<Header> = sound.iter_mut().map(|part| Header { data: part.as_mut_ptr() as Word, length: part.len() as u32, recorded: 0, user: 0, flags: 0, loops: 0, next: 0, reserved: 0 }).collect();
    for header in &mut headers {
        assert_eq!((waveInPrepareHeader(wave, header, SIZE), waveInAddBuffer(wave, header, SIZE)), (0, 0));
    }
    assert_eq!((waveInStart(wave), waveInClose(wave)), (0, 33));
    let is_done = |header: &Header| (&raw const header.flags).read_volatile() & 0x11 == 1;
    for _ in 0..400 {
        if headers[..2].iter().all(is_done) {
            break;
        }
        WaitForSingleObject(event, 10);
    }
    Sleep(50);
    assert_eq!(waveInStop(wave), 0);
    assert!(headers.iter().all(is_done) && headers[0].recorded == 17_640 && headers[1].recorded == 17_640 && headers[2].recorded > 0 && headers[2].recorded < 176_400, "{:?}", headers.iter().map(|header| (header.flags, header.recorded)).collect::<Vec<_>>());
    assert!(sound.iter().zip(&headers).all(|(part, header)| part[..header.recorded as usize].iter().all(|byte| *byte == 0) && part[header.recorded as usize..].iter().all(|byte| *byte == 7)));
    // Zurücksetzen gibt auch ein leeres Stück her.
    assert_eq!((waveInAddBuffer(wave, &mut headers[0], SIZE), waveInReset(wave), headers[0].flags & 0x11, headers[0].recorded), (0, 0, 1, 0));
    for header in &mut headers {
        assert_eq!(waveInUnprepareHeader(wave, header, SIZE), 0);
    }
    assert_eq!((waveInClose(wave), waveInClose(wave)), (0, 5));
    CloseHandle(event);
}
/// WAVEFORMATEX
fn shape(channels: u16, rate: u32, bits: u16, kind: u16) -> Vec<u8> {
    let frame = channels * bits / 8;
    [&kind.to_le_bytes()[..], &channels.to_le_bytes(), &rate.to_le_bytes(), &(rate * u32::from(frame)).to_le_bytes(), &frame.to_le_bytes(), &bits.to_le_bytes(), &[0, 0]].concat()
}
/// Rechts 800 Hertz mit 44100 Werten in der Sekunde, in fünf Stücken
unsafe fn older() {
    const SIZE: u32 = size_of::<Header>() as u32;
    let mut caps = [0u8; 84];
    assert_eq!((waveOutGetNumDevs(), waveOutGetDevCapsW(0, caps.as_mut_ptr(), 84), caps[76]), (1, 0, 2));
    let format = shape(2, 44_100, 16, 1);
    let (event, mut out) = (CreateEventW(0, 0, 0, null()), 0);
    assert_eq!(waveOutOpen(null_mut(), 0, format.as_ptr(), 0, 0, 1), 0);
    assert_eq!(waveOutOpen(&mut out, u32::MAX, format.as_ptr(), event, 0, 0x5_0000), 0);
    let sound: Vec<[i16; 2]> = wave(44_100.0 / 800.0, 22_050).into_iter().map(|value| [0, (value * 8000.0) as i16]).collect();
    let mut headers: Vec<Header> = sound.chunks(4410).map(|part| Header { data: part.as_ptr() as Word, length: 4 * part.len() as u32, recorded: 0, user: 0, flags: 0, loops: 0,
        next: 0, reserved: 0 }).collect();
    assert_eq!(waveOutWrite(out, &mut headers[0], SIZE), 34, "Nicht vorbereitet");
    // Angehalten wartet alles.
    assert_eq!(waveOutPause(out), 0);
    for header in &mut headers {
        assert_eq!((waveOutPrepareHeader(out, header, SIZE), waveOutWrite(out, header, SIZE)), (0, 0));
    }
    Sleep(50);
    assert!(headers.iter().all(|header| (&raw const header.flags).read_volatile() & 0x11 == 0x10));
    assert_eq!((waveOutClose(out), waveOutRestart(out)), (33, 0));
    for _ in 0..400 {
        if headers.iter().all(|header| (&raw const header.flags).read_volatile() & 0x11 == 1) {
            break;
        }
        WaitForSingleObject(event, 10);
    }
    assert!(headers.iter().all(|header| (&raw const header.flags).read_volatile() & 0x11 == 1), "Nicht alles gespielt");
    Sleep(100);
    let mut time = [2, 0, 0];
    assert_eq!(waveOutGetPosition(out, &mut time, 12), 0);
    // Beim Umrechnen bleiben zuletzt wenige Werte liegen.
    assert!((22_000..=22_050).contains(&time[1]), "{}", time[1]);
    for header in &mut headers {
        assert_eq!(waveOutUnprepareHeader(out, header, SIZE), 0);
    }
    // Zurücksetzen gibt alles sofort wieder her.
    let silence = vec![0u8; 44_100 * 4];
    let mut long = Header { data: silence.as_ptr() as Word, length: silence.len() as u32, recorded: 0, user: 0, flags: 0, loops: 0, next: 0, reserved: 0 };
    assert_eq!((waveOutPrepareHeader(out, &mut long, SIZE), waveOutWrite(out, &mut long, SIZE), waveOutReset(out)), (0, 0, 0));
    assert_eq!((long.flags & 0x11, waveOutUnprepareHeader(out, &mut long, SIZE), waveOutClose(out), waveOutClose(out)), (1, 0, 0, 5));
    CloseHandle(event);
}
/// Auf beiden Seiten 1000 Hertz, ein Kanal, 8 Bit, 24000 Werte in der Sekunde
unsafe fn clip() {
    let sound: Vec<u8> = wave(24.0, 12_000).into_iter().map(|value| (128.5 + value * 64.0) as u8).collect();
    let form = &shape(1, 24_000, 8, 1)[..16];
    let file = [b"RIFF", &(36 + sound.len() as u32).to_le_bytes()[..], b"WAVEfmt ", &16u32.to_le_bytes(), form, b"data", &(sound.len() as u32).to_le_bytes(), &sound].concat();
    assert_eq!(PlaySoundW(file.as_ptr().cast(), 0, 4), 1);
    assert_eq!(PlaySoundW(wide("C:\\gibt-es-nicht.wav").as_ptr(), 0, 0x2_0002), 0);
    assert_eq!(PlaySoundW(null(), 0, 0), 1);
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn MessageBeep(kind: u32) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegSetKeyValueW(key: u64, below: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegDeleteTreeW(key: u64, below: *const u16) -> u32;
}
/// Klänge des Systems: von `MessageBeep`, unter ihrem Namen, getauscht und ausgeschaltet. Was davon herauskommt, prüft auch `run.py`.
unsafe fn events() {
    const USER: u64 = 0x8000_0001;
    const ALIAS: u32 = 0x1_0000;
    let own = wide(r"AppEvents\Schemes\Apps\.Default\SystemAsterisk");
    let choose = |file: &str| {
        let text = wide(file);
        assert_eq!(RegSetKeyValueW(USER, wide(r"AppEvents\Schemes\Apps\.Default\SystemAsterisk\.Current").as_ptr(), null(), 1, text.as_ptr().cast(), 2 * text.len() as u32), 0);
    };
    assert_eq!(MessageBeep(0x10), 1);
    Sleep(2000);
    assert_eq!(PlaySoundW(wide("SystemExclamation").as_ptr(), 0, ALIAS), 1);
    choose(r"C:\Windows\Media\Textnachricht.wav");
    assert_eq!(MessageBeep(0x40), 1);
    Sleep(1500);
    // Still heißt nicht, dass etwas schiefging.
    choose("");
    assert_eq!(PlaySoundW(wide("SystemAsterisk").as_ptr(), 0, ALIAS), 1);
    assert_eq!(PlaySoundW(wide("SystemExit").as_ptr(), 0, ALIAS), 1);
    assert_eq!(RegDeleteTreeW(USER, own.as_ptr()), 0);
}
/// DSBUFFERDESC
#[repr(C)]
struct Wish {
    size: u32,
    flags: u32,
    bytes: u32,
    reserved: u32,
    format: Word,
    algorithm: [u8; 16],
}
/// DSBPOSITIONNOTIFY
#[repr(C)]
struct Mark {
    offset: u32,
    event: Word,
}
static DEVICES_SEEN: AtomicU32 = AtomicU32::new(0);
#[bridge::callback]
unsafe extern "system" fn see(device: u64, name: *const u16, _module: *const u16, context: u64) -> i32 {
    // The first one is "whatever is usual" and has no identifier.
    assert_eq!((device == 0, context), (DEVICES_SEEN.fetch_add(1, SeqCst) == 0, 7));
    assert_ne!(name.read(), 0);
    1
}
/// 600 hertz on both sides, the right one half as loud: a buffer of a quarter second that goes round twice. All answers are measured on Windows.
unsafe fn direct() {
    const NOTIFY: Guid = guid(0xb021_0783, 0x89cd, 0x11d0, [0xaf, 0x08, 0, 0xa0, 0xc9, 0x25, 0xcd, 0x16]);
    const INVALID: u32 = 0x8007_0057;
    const INVALID_CALL: u32 = 0x8878_0032;
    const NO_CONTROL: u32 = 0x8878_001e;
    assert_eq!((DirectSoundEnumerateW(see as *const () as u64, 7), DirectSoundEnumerateW(0, 0)), (0, INVALID));
    assert!(DEVICES_SEEN.load(SeqCst) >= 2);
    let (unknown, mut sound) = (guid(1, 2, 3, [4; 8]), 0u64);
    assert_eq!((DirectSoundCreate8(&unknown, &mut sound, 0), sound), (0x8878_0078, 0));
    assert_eq!(DirectSoundCreate8(null(), &mut sound, 0), 0);
    let sound = sound as Word;
    let window = GetDesktopWindow() as Word;
    assert_eq!((call!(sound, 6, 0 => Word, 2 => u32), call!(sound, 6, window => Word, 5 => u32), call!(sound, 6, window => Word, 2 => u32)), (INVALID, INVALID, 0));
    assert_eq!(call!(sound, 10, null() => *const Guid), 0x8878_0082);

    let format = shape(2, 24_000, 16, 1);
    let create = |flags: u32, bytes: u32, format: *const u8| {
        let wish = Wish { size: size_of::<Wish>() as u32, flags, bytes, reserved: 0, format: format as Word, algorithm: [0; 16] };
        let mut buffer: Word = 0;
        let code = call!(sound, 3, &wish => *const Wish, &mut buffer => *mut Word, 0 => Word);
        (code, buffer)
    };
    // Too small, no size, no form, both kinds of mixing, 3D in stereo, a primary buffer with a form
    for (flags, bytes, form) in [(0, 2, true), (0, 0, true), (0, 4800, false), (0xc, 4800, true), (0x10, 4800, true), (1, 0, true)] {
        assert_eq!(create(flags, bytes, if form { format.as_ptr() } else { null() }), (INVALID, 0), "{flags:#x} {bytes}");
    }
    let (code, primary) = create(1, 0, null());
    assert_eq!((code, create(1, 0, null())), (0, (0, primary)));
    ::com::release(primary.into());
    assert_eq!((call!(primary, 14, format.as_ptr() => *const u8), call!(primary, 12, 0 => u32, 0 => u32, 0 => u32), call!(primary, 12, 0 => u32, 0 => u32, 1 => u32), call!(primary, 18)),
        (0, INVALID, 0, 0));
    let (code, plain) = create(0, 4800, format.as_ptr());
    assert_eq!((code, call!(plain, 15, 0 => i32), call!(plain, 16, 0 => i32), call!(plain, 17, 0 => u32)), (0, NO_CONTROL, NO_CONTROL, NO_CONTROL));
    let mut marks_of: Word = 0;
    assert_eq!(call!(plain, 0, &NOTIFY => *const Guid, &mut marks_of => *mut Word), 0x8000_4002);
    ::com::release(plain.into());

    const SIZE: u32 = 24_000;
    let (code, buffer) = create(0x1e0, SIZE, format.as_ptr());
    let mut caps = [20u32, 0, 0, 0, 0];
    assert_eq!((code, call!(buffer, 3, caps.as_mut_ptr() => *mut u32), caps), (0, 0, [20, 0x1e8, SIZE, 0, 0]));
    assert_eq!((call!(buffer, 15, 1 => i32), call!(buffer, 15, -10_001 => i32), call!(buffer, 16, 10_001 => i32), call!(buffer, 17, 99 => u32), call!(buffer, 17, 200_001 => u32)),
        (INVALID, INVALID, INVALID, INVALID, INVALID));
    let (mut rate, mut pan) = (0u32, 0i32);
    assert_eq!((call!(buffer, 17, 8000 => u32), call!(buffer, 17, 0 => u32), call!(buffer, 8, &mut rate => *mut u32), rate), (0, 0, 0, 24_000));
    assert_eq!((call!(buffer, 16, -602 => i32), call!(buffer, 7, &mut pan => *mut i32), pan), (0, 0, -602));
    // Across the end there are two pieces.
    let (mut first, mut first_size, mut second, mut second_size) = (null_mut::<u8>(), 0u32, null_mut::<u8>(), 0u32);
    let mut lock = |offset: u32, count: u32, flags: u32| {
        let code = call!(buffer, 11, offset => u32, count => u32, &mut first => *mut *mut u8, &mut first_size => *mut u32, &mut second => *mut *mut u8, &mut second_size => *mut u32, flags => u32);
        // Windows does not lock the same place twice. The address stays valid all the same.
        assert_eq!(call!(buffer, 19, first as Word => Word, first_size => u32, second as Word => Word, second_size => u32), 0);
        (code, first, first_size, second, second_size)
    };
    let (_, start, ..) = lock(0, SIZE, 0);
    assert_eq!(lock(SIZE - 4, 12, 0), (0, start.add(SIZE as usize - 4), 4, start, 8));
    assert_eq!((lock(SIZE, 4, 0), lock(4, 0, 0), lock(0, SIZE + 4, 0)), ((INVALID, null_mut(), 0, null_mut(), 0), (INVALID, null_mut(), 0, null_mut(), 0), (INVALID, null_mut(), 0, null_mut(), 0)));
    assert_eq!(lock(0, 0, 2), (0, start, SIZE, null_mut(), 0));
    for (at, value) in wave(40.0, SIZE as usize / 4).into_iter().enumerate() {
        start.cast::<[i16; 2]>().add(at).write([(value * 8000.0) as i16; 2]);
    }

    assert_eq!(call!(buffer, 0, &NOTIFY => *const Guid, &mut marks_of => *mut Word), 0);
    let events: [u64; 3] = core::array::from_fn(|_| CreateEventW(0, 0, 0, null()));
    let mark = |offset, event: u64| Mark { offset, event: event as Word };
    let marks = [mark(0, events[0]), mark(SIZE / 2, events[1]), mark(u32::MAX, events[2])];
    assert_eq!((call!(marks_of, 3, 1 => u32, &mark(SIZE, events[0]) => *const Mark), call!(marks_of, 3, 3 => u32, marks.as_ptr() => *const Mark)), (INVALID, 0));
    let status = || {
        let mut status = 9u32;
        assert_eq!(call!(buffer, 9, &mut status => *mut u32), 0);
        status
    };
    let places = || {
        let (mut play, mut write) = (9u32, 9u32);
        assert_eq!(call!(buffer, 4, &mut play => *mut u32, &mut write => *mut u32), 0);
        (play, write)
    };
    assert_eq!((status(), places()), (0, (0, 0)));
    assert_eq!((call!(buffer, 12, 0 => u32, 0 => u32, 1 => u32), status(), call!(marks_of, 3, 0 => u32, null() => *const Mark)), (0, 5, INVALID_CALL));
    assert_eq!((WaitForSingleObject(events[0], 2000), WaitForSingleObject(events[1], 2000)), (0, 0), "No word from the first round");
    let (play, write) = places();
    assert!(play >= SIZE / 2 && play % 4 == 0 && write != play, "{play} {write}");
    // Back at the start, this round is the last.
    assert_eq!(WaitForSingleObject(events[0], 2000), 0);
    assert_eq!((call!(buffer, 12, 0 => u32, 0 => u32, 0 => u32), status()), (0, 1));
    assert_eq!((WaitForSingleObject(events[1], 2000), WaitForSingleObject(events[2], 2000)), (0, 0), "It never ends");
    assert_eq!((status(), places()), (0, (0, 0)));
    // Stopped in the middle it stays there and says so once.
    assert_eq!((call!(buffer, 13, 1003 => u32), places(), call!(buffer, 13, SIZE => u32)), (0, (1000, 1000), INVALID));
    assert_eq!((call!(buffer, 15, -10_000 => i32), call!(buffer, 12, 0 => u32, 0 => u32, 1 => u32)), (0, 0));
    Sleep(60);
    assert_eq!((call!(buffer, 18), WaitForSingleObject(events[2], 0), call!(buffer, 18), WaitForSingleObject(events[2], 0)), (0, 0, 0, 258));
    let (play, write) = places();
    assert!(play == write && play > 1000, "{play} {write}");
    // A copy shares the sound but not the place.
    let mut copy: Word = 0;
    assert_eq!(call!(sound, 5, buffer => Word, &mut copy => *mut Word), 0);
    let (mut same, mut size) = (null_mut::<u8>(), 0u32);
    assert_eq!(call!(copy, 11, 0 => u32, 4 => u32, &mut same => *mut *mut u8, &mut size => *mut u32, 0 => Word, 0 => Word, 0 => u32), 0);
    assert_eq!((same, call!(buffer, 14, format.as_ptr() => *const u8), call!(buffer, 20)), (start, INVALID_CALL, 0));
    for object in [copy, marks_of, buffer, primary, sound] {
        ::com::release(object.into());
    }
    events.into_iter().for_each(|event| _ = CloseHandle(event));
}
pub fn run() {
    unsafe {
        assert_eq!(CoInitializeEx(0, 0), 0);
        modern();
        listen();
        news();
        CoUninitialize();
        Sleep(100);
        older();
        Sleep(100);
        direct();
        Sleep(100);
        clip();
        Sleep(200);
        events();
        Sleep(200);
    }
}
