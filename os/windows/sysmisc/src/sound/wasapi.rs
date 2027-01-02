// SPDX-License-Identifier: GPL-2.0-or-later
//! WASAPI: Geräte (`IMMDevice…`), Ströme (`IAudioClient` bis 3) und was dazugehört.
//!
//! Es gibt je Richtung ein Gerät, das Standardgerät: Lautsprecher und Mikrofon. Allein darf sie kein Programm benutzen.
//! Alle Methoden stehen hier in der Breite des Programms, der Übersetzer für 32 Bit ist deshalb nirgends nötig.
mod news;

use super::{math::{exp, ln, sqrt}, *};
use alloc::{boxed::Box, sync::{Arc, Weak}, vec, vec::Vec};
use core::{ptr::null_mut, sync::atomic::{AtomicU32, Ordering::SeqCst}};
use client::Mutex;
use com::{guid, give, Guid, Table, INVALID, NOT_IMPLEMENTED, NO, NO_INTERFACE, NO_MEMORY, NULL_POINTER, OK, UNKNOWN};
use news::{reason, say, Kind, News};
use nt::Word;

const NOT_READY: u32 = 0x8889_0001;
const TWICE: u32 = 0x8889_0002;
const NOT_STOPPED: u32 = 0x8889_0005;
const TOO_LARGE: u32 = 0x8889_0006;
const OUT_OF_ORDER: u32 = 0x8889_0007;
const BAD_FORMAT: u32 = 0x8889_0008;
const BAD_SIZE: u32 = 0x8889_0009;
const NOT_ALONE: u32 = 0x8889_000e;
const NO_ENDPOINT: u32 = 0x8889_000f;
const NO_EVENT_WANTED: u32 = 0x8889_0011;
const EVENT_MISSING: u32 = 0x8889_0014;
/// AUDCLNT_S_BUFFER_EMPTY
const NOTHING: u32 = 0x0889_0001;
const NOT_FOUND: u32 = 0x8007_0490;

const ENUMERATOR: Guid = guid(0xa956_64d2, 0x9614, 0x4f35, [0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6]);
const COLLECTION: Guid = guid(0x0bd7_a1be, 0x7a1a, 0x44db, [0x83, 0x97, 0xcc, 0x53, 0x92, 0x38, 0x7b, 0x5e]);
const DEVICE: Guid = guid(0xd666_063f, 0x1587, 0x4e43, [0x81, 0xf1, 0xb9, 0x48, 0xe8, 0x07, 0x36, 0x3f]);
const ENDPOINT: Guid = guid(0x1be0_9788, 0x6894, 0x4089, [0x85, 0x86, 0x9a, 0x2a, 0x6c, 0x26, 0x5a, 0xc5]);
const PROPERTIES: Guid = guid(0x886d_8eeb, 0x8cf2, 0x4446, [0x8d, 0x02, 0xcd, 0xba, 0x1d, 0xbd, 0xcf, 0x99]);
const CLIENT: Guid = guid(0x1cb9_ad4c, 0xdbfa, 0x4c32, [0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2]);
const CLIENT_2: Guid = guid(0x7267_78cd, 0xf60a, 0x4eda, [0x82, 0xde, 0xe4, 0x76, 0x10, 0xcd, 0x78, 0xaa]);
const CLIENT_3: Guid = guid(0x7ed4_ee07, 0x8e67, 0x4cd4, [0x8c, 0x1a, 0x2b, 0x7a, 0x59, 0x87, 0xad, 0x42]);
const RENDER: Guid = guid(0xf294_acfc, 0x3146, 0x4483, [0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2]);
const CAPTURE: Guid = guid(0xc8ad_bd64, 0xe71e, 0x48a0, [0xa4, 0xde, 0x18, 0x5c, 0x39, 0x5c, 0xd3, 0x17]);
const CLOCK: Guid = guid(0xcd63_314f, 0x3fba, 0x4a1b, [0x81, 0x2c, 0xef, 0x96, 0x35, 0x87, 0x28, 0xe7]);
const CLOCK_2: Guid = guid(0x6f49_ff73, 0x6727, 0x49ac, [0xa0, 0x08, 0xd9, 0x8c, 0xf5, 0xe7, 0x00, 0x48]);
const SIMPLE_VOLUME: Guid = guid(0x87ce_5498, 0x68d6, 0x44e5, [0x92, 0x15, 0x6d, 0xa4, 0x7e, 0xf8, 0x83, 0xd8]);
const STREAM_VOLUME: Guid = guid(0x9301_4887, 0x242d, 0x4068, [0x8a, 0x15, 0xcf, 0x5e, 0x93, 0xb9, 0x0f, 0xe3]);
const CHANNEL_VOLUME: Guid = guid(0x1c15_8861, 0xb533, 0x4b30, [0xb1, 0xcf, 0xe8, 0x53, 0xe5, 0x1c, 0x59, 0xb8]);
const SESSION: Guid = guid(0xf4b1_a599, 0x7266, 0x4319, [0xa8, 0xca, 0xe7, 0x0a, 0xcb, 0x11, 0xe8, 0xcd]);
const SESSION_2: Guid = guid(0xbfb7_ff88, 0x7239, 0x4fc9, [0x8f, 0xa2, 0x07, 0xc9, 0x50, 0xbe, 0x9c, 0x6d]);
const MANAGER: Guid = guid(0xbfa9_71f1, 0x4d5e, 0x40bb, [0x93, 0x5e, 0x96, 0x70, 0x39, 0xbf, 0xbe, 0xe4]);
const MANAGER_2: Guid = guid(0x77aa_99a0, 0x1bd6, 0x484f, [0x8b, 0xc7, 0x2c, 0x65, 0x4c, 0x9a, 0x9b, 0x6f]);
const SESSIONS: Guid = guid(0xe2f5_bb11, 0x0570, 0x40ca, [0xac, 0xdd, 0x3a, 0xa0, 0x12, 0x77, 0xde, 0xe8]);
const ENDPOINT_VOLUME: Guid = guid(0x5cdf_2c82, 0x841e, 0x4546, [0x97, 0x22, 0x0c, 0xf7, 0x40, 0x78, 0x22, 0x9a]);
const ENDPOINT_VOLUME_2: Guid = guid(0x66e1_1784, 0xf695, 0x4f28, [0xa5, 0x05, 0xa7, 0x08, 0x00, 0x81, 0xa7, 0x8f]);
const METER: Guid = guid(0xc022_16f6, 0x8c67, 0x4b5b, [0x9d, 0x00, 0xd0, 0x08, 0xe7, 0x3e, 0x00, 0x64]);

/// Ein COM-Objekt mit allem, was seine Schnittstelle ausmacht
#[repr(C)]
struct Object<T> {
    table: *const (),
    count: AtomicU32,
    kinds: &'static [Guid],
    inner: T,
}
fn object<T, const N: usize>(table: &'static Table<N>, kinds: &'static [Guid], inner: T) -> Word {
    Box::into_raw(Box::new(Object { table: (&raw const *table).cast(), count: AtomicU32::new(1), kinds, inner })) as Word
}
unsafe extern "system" fn query<T>(this: *mut Object<T>, kind: *const Guid, result: *mut Word) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    let known = *kind == UNKNOWN || (*this).kinds.contains(&*kind);
    result.write(if known { this as Word } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    hold(this);
    OK
}
unsafe extern "system" fn hold<T>(this: *mut Object<T>) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn release<T>(this: *mut Object<T>) -> u32 {
    let left = com::drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
/// Gibt ein neues Objekt nur in der gewünschten Form heraus.
unsafe fn hand_out(object: Word, kind: *const Guid, result: *mut Word) -> u32 {
    let mut found = 0;
    let answer = com::query(object.into(), kind, &mut found);
    com::release(object.into());
    result.write(found as Word);
    answer
}
unsafe fn put<T>(place: *mut T, value: T) -> u32 {
    if place.is_null() {
        return NULL_POINTER;
    }
    place.write_unaligned(value);
    OK
}
fn failed(status: Status) -> u32 {
    if status == Status::NO_MEMORY { NO_MEMORY } else { NO_ENDPOINT }
}

// ---- Geräte ----
/// Kennungen von Lautsprecher und Mikrofon, aufgebaut wie bei Windows
pub const IDS: [&str; 2] = ["{0.0.0.00000000}.{6e79756f-7300-4c61-8000-746f6e000001}", "{0.0.1.00000000}.{6e79756f-7300-4c61-8000-746f6e000002}"];
/// EDataFlow. Jedes Objekt zu einem Gerät trägt seine Richtung bei sich.
const RENDERS: u32 = 0;
const CAPTURES: u32 = 1;
const BOTH: u32 = 2;
const ACTIVE: u32 = 1;
unsafe fn exists(flow: u32) -> bool {
    let state = whole();
    (if flow == CAPTURES { state.hears } else { state.on }) != 0
}
/// Für `CoCreateInstance` in `ole32`
#[bridge::export]
pub unsafe extern "system" fn NyuSoundDevices(kind: *const Guid, result: *mut u64) -> u32 {
    let mut found = 0;
    let answer = hand_out(object(&DEVICES_TABLE, &[ENUMERATOR], ()), kind, &mut found);
    result.write(found.into());
    answer
}
type Plain = Object<()>;
type Device = Object<u32>;
static DEVICES_TABLE: Table<8> = Table([query::<()> as *const (), hold::<()> as *const (), release::<()> as *const (), devices_list as *const (),
    devices_usual as *const (), devices_find as *const (), devices_listen as *const (), devices_leave as *const ()]);
unsafe extern "system" fn devices_listen(_: *mut Plain, listener: Word) -> u32 {
    news::listen(Kind::Device, listener)
}
unsafe extern "system" fn devices_leave(_: *mut Plain, listener: Word) -> u32 {
    news::leave(Kind::Device, listener)
}
/// Leiser macht hier niemand etwas von selbst, davon gibt es nichts zu melden.
unsafe extern "system" fn accept(_: *mut Plain, listener: Word) -> u32 {
    if listener == 0 { NULL_POINTER } else { OK }
}
fn device(flow: u32) -> Word {
    object(&DEVICE_TABLE, &[DEVICE], flow)
}
unsafe extern "system" fn devices_list(_: *mut Plain, flow: u32, states: u32, result: *mut Word) -> u32 {
    if flow > BOTH || states & 0xf == 0 {
        return INVALID;
    }
    let all: Vec<u32> = [RENDERS, CAPTURES].into_iter().filter(|&one| (flow == one || flow == BOTH) && states & ACTIVE != 0 && exists(one)).collect();
    put(result, object(&LIST_TABLE, &[COLLECTION], all))
}
unsafe extern "system" fn devices_usual(_: *mut Plain, flow: u32, role: u32, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    if flow > 1 || role > 2 {
        return INVALID;
    }
    if !exists(flow) { NOT_FOUND } else { put(result, device(flow)) }
}
unsafe extern "system" fn devices_find(_: *mut Plain, id: *const u16, result: *mut Word) -> u32 {
    if id.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let named = |flow: &u32| base::text::from_utf16(base::text::slice(id)).map(|c| c.to_ascii_lowercase()).eq(IDS[*flow as usize].chars());
    [RENDERS, CAPTURES].into_iter().find(named).filter(|&flow| exists(flow)).map_or(NOT_FOUND, |flow| put(result, device(flow)))
}
static LIST_TABLE: Table<5> = Table([query::<Vec<u32>> as *const (), hold::<Vec<u32>> as *const (), release::<Vec<u32>> as *const (), list_count as *const (), list_at as *const ()]);
unsafe extern "system" fn list_count(this: *mut Object<Vec<u32>>, count: *mut u32) -> u32 {
    put(count, (&(*this).inner).len() as u32)
}
unsafe extern "system" fn list_at(this: *mut Object<Vec<u32>>, at: u32, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    (&(*this).inner).get(at as usize).map_or(INVALID, |&flow| put(result, device(flow)))
}

static DEVICE_TABLE: Table<7> = Table([device_query as *const (), hold::<u32> as *const (), release::<u32> as *const (), device_activate as *const (),
    device_properties as *const (), device_id as *const (), device_state as *const ()]);
unsafe extern "system" fn device_query(this: *mut Device, kind: *const Guid, result: *mut Word) -> u32 {
    if !kind.is_null() && !result.is_null() && *kind == ENDPOINT {
        return put(result, object(&ENDPOINT_TABLE, &[ENDPOINT, DEVICE], (*this).inner));
    }
    query(this, kind, result)
}
static ENDPOINT_TABLE: Table<4> = Table([endpoint_query as *const (), hold::<u32> as *const (), release::<u32> as *const (), endpoint_flow as *const ()]);
unsafe extern "system" fn endpoint_query(this: *mut Device, kind: *const Guid, result: *mut Word) -> u32 {
    if !kind.is_null() && !result.is_null() && *kind == DEVICE {
        return put(result, device((*this).inner));
    }
    query(this, kind, result)
}
unsafe extern "system" fn endpoint_flow(this: *mut Device, flow: *mut u32) -> u32 {
    put(flow, (*this).inner)
}
unsafe extern "system" fn device_activate(this: *mut Device, kind: *const Guid, _context: u32, _more: Word, result: *mut Word) -> u32 {
    if kind.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let flow = (*this).inner;
    let new = match *kind {
        CLIENT | CLIENT_2 | CLIENT_3 => object(&CLIENT_TABLE, &[CLIENT, CLIENT_2, CLIENT_3], Client { flow, open: Mutex::new(None), making: Mutex::new(()) }),
        MANAGER | MANAGER_2 => object(&MANAGER_TABLE, &[MANAGER, MANAGER_2], ()),
        ENDPOINT_VOLUME | ENDPOINT_VOLUME_2 => object(&WHOLE_TABLE, &[ENDPOINT_VOLUME, ENDPOINT_VOLUME_2], flow),
        METER => object(&METER_TABLE, &[METER], flow),
        _ => return NO_INTERFACE,
    };
    hand_out(new, kind, result)
}
unsafe extern "system" fn device_properties(this: *mut Device, access: u32, result: *mut Word) -> u32 {
    match access {
        0 => put(result, object(&PROPERTIES_TABLE, &[PROPERTIES], (*this).inner)),
        1 | 2 => 0x8007_0005,
        _ => INVALID,
    }
}
unsafe extern "system" fn device_id(this: *mut Device, result: *mut *mut u16) -> u32 {
    give(&IDS[(*this).inner as usize].encode_utf16().collect::<Vec<_>>(), result)
}
unsafe extern "system" fn device_state(this: *mut Device, state: *mut u32) -> u32 {
    put(state, if exists((*this).inner) { ACTIVE } else { 4 })
}

// ---- Eigenschaften eines Geräts ----
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct Key(Guid, u32);
/// PROPVARIANT, soweit es hier vorkommt
#[repr(C)]
struct Value {
    kind: u16,
    reserved: [u16; 3],
    first: Word,
    second: Word,
}
const NAMES: Guid = guid(0xa45c_254e, 0xdf1c, 0x4efd, [0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0]);
const PARENT: Guid = guid(0x026e_516e, 0xb814, 0x414b, [0x83, 0xcd, 0x85, 0x6d, 0x6f, 0xef, 0x48, 0x22]);
const SHAPE: Guid = guid(0x1da5_d803, 0xd492, 0x4edd, [0x8c, 0x23, 0xe0, 0xc0, 0xff, 0xee, 0x7f, 0x0e]);
const FORM: Guid = guid(0xf19f_064d, 0x082c, 0x4e27, [0xbc, 0x73, 0x68, 0x82, 0xa1, 0xbb, 0x8e, 0x4c]);
const KEYS: [Key; 7] = [Key(NAMES, 14), Key(NAMES, 2), Key(NAMES, 24), Key(PARENT, 2), Key(SHAPE, 0), Key(SHAPE, 3), Key(FORM, 0)];
static PROPERTIES_TABLE: Table<8> = Table([query::<u32> as *const (), hold::<u32> as *const (), release::<u32> as *const (), properties_count as *const (),
    properties_at as *const (), properties_get as *const (), properties_set as *const (), properties_commit as *const ()]);
unsafe extern "system" fn properties_count(_: *mut Device, count: *mut u32) -> u32 {
    put(count, KEYS.len() as u32)
}
unsafe extern "system" fn properties_at(_: *mut Device, at: u32, key: *mut Key) -> u32 {
    KEYS.get(at as usize).map_or(INVALID, |&found| put(key, found))
}
unsafe extern "system" fn properties_get(this: *mut Device, key: *const Key, value: *mut Value) -> u32 {
    if key.is_null() || value.is_null() {
        return NULL_POINTER;
    }
    let ear = (*this).inner == CAPTURES;
    let text = |text: &str, value: *mut Value| {
        let mut place = null_mut();
        let answer = give(&text.encode_utf16().collect::<Vec<_>>(), &mut place);
        value.write(Value { kind: 31, reserved: [0; 3], first: place as Word, second: 0 });
        answer
    };
    let number = |number: u32, value: *mut Value| put(value, Value { kind: 19, reserved: [0; 3], first: number as Word, second: 0 });
    match KEYS.iter().position(|known| *known == *key) {
        Some(0) => text(if ear { "Mikrofon (High Definition Audio)" } else { "Lautsprecher (High Definition Audio)" }, value),
        Some(1) => text(if ear { "Mikrofon" } else { "Lautsprecher" }, value),
        Some(2) => text("HDAUDIO", value),
        Some(3) => text("High Definition Audio", value),
        // EndpointFormFactor: Speakers, Microphone
        Some(4) => number(if ear { 4 } else { 1 }, value),
        Some(5) => number(3, value),
        Some(6) => {
            let place = own_format();
            put(value, Value { kind: 65, reserved: [0; 3], first: 40, second: place as Word });
            if place.is_null() { NO_MEMORY } else { OK }
        }
        _ => put(value, Value { kind: 0, reserved: [0; 3], first: 0, second: 0 }),
    }
}
unsafe extern "system" fn properties_set(_: *mut Device, _key: *const Key, _value: *const Value) -> u32 {
    0x8007_0005
}
unsafe extern "system" fn properties_commit(_: *mut Device) -> u32 {
    OK
}
/// Die Form des Mischers in Speicher, den der Empfänger freigibt
unsafe fn own_format() -> *mut u8 {
    let place = RtlAllocateHeap(client::heap(), 0, 40);
    if !place.is_null() {
        place.cast::<[u8; 40]>().write(Format::MIX.write());
    }
    place
}

// ---- Ströme ----
/// Was alle Ströme dieses Programms gemeinsam haben: eine Sitzung, wie sie in einem Lautstärkemixer stünde
struct Together {
    loud: f32,
    mute: bool,
    sides: [f32; 2],
    name: Vec<u16>,
    icon: Vec<u16>,
    group: Guid,
    all: Vec<Weak<Open>>,
}
static TOGETHER: Mutex<Together> = Mutex::new(Together { loud: 1.0, mute: false, sides: [1.0; 2], name: Vec::new(), icon: Vec::new(), group: [0; 16], all: Vec::new() });
struct Open {
    stream: Mutex<Stream>,
    format: Format,
    frames: u32,
    /// Programm will geweckt werden, und womit
    event: Option<Mutex<u64>>,
    running: AtomicU32,
    /// Lautstärke je Kanal, die ersten zwei zählen
    sides: Mutex<[f32; 8]>,
    /// Bis `ReleaseBuffer` schreibt das Programm hier hinein.
    buffer: Mutex<(Vec<u8>, u32)>,
}
/// Dasselbe für das Mikrofon. Anders als der Ton zum Lautsprecher zählt es in keiner Lautstärke mit.
struct Listener {
    ear: Mutex<Ear>,
    format: Format,
    frames: u32,
    event: Option<Mutex<u64>>,
    running: AtomicU32,
    /// Bis `ReleaseBuffer` liest das Programm hier, und so viele Bilder sind es.
    packet: Mutex<(Vec<u8>, u32)>,
}
#[derive(Clone)]
enum Flow {
    Out(Arc<Open>),
    In(Arc<Listener>),
}
impl Flow {
    fn event(&self) -> Option<&Mutex<u64>> {
        match self { Flow::Out(open) => open.event.as_ref(), Flow::In(open) => open.event.as_ref() }
    }
    fn running(&self) -> &AtomicU32 {
        match self { Flow::Out(open) => &open.running, Flow::In(open) => &open.running }
    }
    unsafe fn control(&self, action: u32, value: u64) -> Status {
        match self { Flow::Out(open) => open.stream.lock().control(action, value), Flow::In(open) => open.ear.lock().control(action, value) }
    }
}
struct Client {
    flow: u32,
    open: Mutex<Option<Flow>>,
    making: Mutex<()>,
}
impl Client {
    fn get(&self) -> Result<Flow, u32> {
        self.open.lock().clone().ok_or(NOT_READY)
    }
}
impl Open {
    unsafe fn set_loud(&self, together: (f32, bool, [f32; 2])) {
        let (loud, mute, sides) = together;
        let own = *self.sides.lock();
        let loud = if mute { 0.0 } else { loud };
        self.stream.lock().control(SOUND_LOUD, both(loud * sides[0] * own[0], loud * sides[1] * own[if self.format.channels > 1 { 1 } else { 0 }]));
    }
}
unsafe fn change_together(work: impl FnOnce(&mut Together)) -> u32 {
    let (loud, all) = {
        let mut together = TOGETHER.lock();
        work(&mut together);
        ((together.loud, together.mute, together.sides), together.all.iter().filter_map(Weak::upgrade).collect::<Vec<_>>())
    };
    all.iter().for_each(|open| open.set_loud(loud));
    direct::refresh();
    OK
}
/// Für `waveOutSetVolume`, das für alles im Programm gilt
pub unsafe fn set_sides(sides: [f32; 2]) {
    change_together(|all| all.sides = sides);
}
/// What applies to everything this program plays, left and right
pub fn together() -> [f32; 2] {
    let together = TOGETHER.lock();
    together.sides.map(|side| if together.mute { 0.0 } else { side * together.loud })
}
unsafe fn refresh(open: &Open) {
    let loud = {
        let together = TOGETHER.lock();
        (together.loud, together.mute, together.sides)
    };
    open.set_loud(loud);
}
macro_rules! opened {
    ($this:expr) => {
        match (*$this).inner.get() {
            Ok(open) => open,
            Err(code) => return code,
        }
    };
}
static CLIENT_TABLE: Table<21> = Table([query::<Client> as *const (), hold::<Client> as *const (), release::<Client> as *const (), client_initialize as *const (),
    client_size as *const (), client_latency as *const (), client_padding as *const (), client_supports as *const (), client_mix as *const (), client_period as *const (),
    client_start as *const (), client_stop as *const (), client_reset as *const (), client_event as *const (), client_service as *const (),
    client_offload as *const (), client_properties as *const (), client_limits as *const (), client_periods as *const (), client_current as *const (), client_low as *const ()]);
type This = *mut Object<Client>;
/// Zeiten in Schritten von 100 ns
const SECOND: i64 = 10_000_000;
const PERIOD: i64 = SECOND / 100;
/// So lange dauert es vom Kernel bis zum Lautsprecher.
const DELAY: i64 = 3 * PERIOD;
const SHARED: u32 = 0;
const LOOPBACK: u32 = 0x2_0000;
const EVENTS: u32 = 0x4_0000;
const CONVERT: u32 = 0x8000_0000;
/// Weniger als so viele Schritte des Mischers fasst kein Strom.
const LEAST: (u64, u64) = (22, 1000);

unsafe extern "system" fn client_initialize(this: This, mode: u32, flags: u32, length: i64, _period: i64, format: *const u8, _session: *const Guid) -> u32 {
    if format.is_null() {
        return NULL_POINTER;
    }
    if mode > 1 || length < 0 {
        return INVALID;
    }
    if mode != SHARED {
        return NOT_ALONE;
    }
    if flags & LOOPBACK != 0 {
        return NOT_IMPLEMENTED;
    }
    let _making = (*this).inner.making.lock();
    if (*this).inner.open.lock().is_some() {
        return TWICE;
    }
    let Some(format) = Format::read(format).filter(|format| flags & CONVERT != 0 || (format.rate, format.channels) == (SOUND_RATE, 2)) else { return BAD_FORMAT };
    let rate = u64::from(format.rate);
    let frames = (length.min(2 * SECOND) as u64 * rate).div_ceil(SECOND as u64).max(rate * LEAST.0 / LEAST.1).min(rate * 19 / 10) as u32;
    let event = (flags & EVENTS != 0).then(|| Mutex::new(0));
    if (*this).inner.flow == CAPTURES {
        let ear = match Ear::open(format, frames) {
            Ok(ear) => Mutex::new(ear),
            Err(status) => return failed(status),
        };
        *(*this).inner.open.lock() = Some(Flow::In(Arc::new(Listener { ear, format, frames, event, running: AtomicU32::new(0), packet: Mutex::new((Vec::new(), 0)) })));
        return OK;
    }
    let stream = match Stream::open(format, frames) {
        Ok(stream) => stream,
        Err(status) => return failed(status),
    };
    let open = Arc::new(Open { stream: Mutex::new(stream), format, frames, event, running: AtomicU32::new(0),
        sides: Mutex::new([1.0; 8]), buffer: Mutex::new((Vec::new(), 0)) });
    {
        let mut together = TOGETHER.lock();
        together.all.retain(|open| open.strong_count() > 0);
        together.all.push(Arc::downgrade(&open));
    }
    refresh(&open);
    *(*this).inner.open.lock() = Some(Flow::Out(open));
    OK
}
unsafe extern "system" fn client_size(this: This, frames: *mut u32) -> u32 {
    put(frames, match opened!(this) { Flow::Out(open) => open.frames, Flow::In(open) => open.frames })
}
unsafe extern "system" fn client_latency(this: This, latency: *mut i64) -> u32 {
    let _ = opened!(this);
    put(latency, DELAY)
}
unsafe extern "system" fn client_padding(this: This, frames: *mut u32) -> u32 {
    let waiting = match opened!(this) {
        Flow::Out(open) => open.stream.lock().waiting(),
        Flow::In(open) => open.ear.lock().fetch() as u32,
    };
    put(frames, waiting)
}
unsafe extern "system" fn client_supports(_: This, mode: u32, format: *const u8, closest: *mut *mut u8) -> u32 {
    if format.is_null() || mode == SHARED && closest.is_null() {
        return NULL_POINTER;
    }
    if !closest.is_null() {
        closest.write(null_mut());
    }
    match mode {
        SHARED => {}
        1 => return BAD_FORMAT,
        _ => return INVALID,
    }
    if Format::read(format).is_some_and(|format| (format.rate, format.channels) == (SOUND_RATE, 2)) {
        return OK;
    }
    closest.write(own_format());
    if (*closest).is_null() { NO_MEMORY } else { NO }
}
unsafe extern "system" fn client_mix(_: This, format: *mut *mut u8) -> u32 {
    if format.is_null() {
        return NULL_POINTER;
    }
    format.write(own_format());
    if (*format).is_null() { NO_MEMORY } else { OK }
}
unsafe extern "system" fn client_period(_: This, usual: *mut i64, least: *mut i64) -> u32 {
    if usual.is_null() && least.is_null() {
        return NULL_POINTER;
    }
    for place in [usual, least] {
        if !place.is_null() {
            place.write_unaligned(PERIOD);
        }
    }
    OK
}
unsafe extern "system" fn client_start(this: This) -> u32 {
    let open = opened!(this);
    if open.event().is_some_and(|event| *event.lock() == 0) {
        return EVENT_MISSING;
    }
    if open.running().swap(1, SeqCst) != 0 {
        return NOT_STOPPED;
    }
    open.control(SOUND_RUN, 1);
    OK
}
unsafe extern "system" fn client_stop(this: This) -> u32 {
    let open = opened!(this);
    let was = open.running().swap(0, SeqCst);
    open.control(SOUND_RUN, 0);
    if was == 0 { NO } else { OK }
}
unsafe extern "system" fn client_reset(this: This) -> u32 {
    let open = opened!(this);
    if open.running().load(SeqCst) != 0 {
        return NOT_STOPPED;
    }
    const PENDING: u32 = 0x8889_000b; // zwischen `GetBuffer` und `ReleaseBuffer`
    match &open {
        Flow::Out(open) if open.buffer.lock().1 == 0 => open.stream.lock().forget(),
        Flow::In(open) if open.packet.lock().1 == 0 => open.ear.lock().forget(),
        _ => return PENDING,
    }
    OK
}
unsafe extern "system" fn client_event(this: This, event: Word) -> u32 {
    let open = opened!(this);
    let Some(place) = open.event() else { return NO_EVENT_WANTED };
    let event = client::sign(event);
    if event == 0 || open.control(SOUND_EVENT, event) != Status::SUCCESS {
        return INVALID;
    }
    *place.lock() = event;
    OK
}
unsafe extern "system" fn client_service(this: This, kind: *const Guid, result: *mut Word) -> u32 {
    if kind.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let open = match opened!(this) {
        Flow::Out(open) => open,
        Flow::In(open) => {
            let new = match *kind {
                CAPTURE => object(&CAPTURE_TABLE, &[CAPTURE], open),
                CLOCK => object(&EAR_CLOCK_TABLE, &[CLOCK], open),
                SIMPLE_VOLUME => simple_volume(),
                SESSION | SESSION_2 => session(),
                _ => return NO_INTERFACE,
            };
            return hand_out(new, kind, result);
        }
    };
    let new = match *kind {
        RENDER => object(&RENDER_TABLE, &[RENDER], open),
        CLOCK => object(&CLOCK_TABLE, &[CLOCK], open),
        CLOCK_2 => object(&CLOCK_2_TABLE, &[CLOCK_2], open),
        STREAM_VOLUME => object(&SIDES_TABLE, &[STREAM_VOLUME], open),
        CHANNEL_VOLUME => object(&TOGETHER_SIDES_TABLE, &[CHANNEL_VOLUME], ()),
        SIMPLE_VOLUME => simple_volume(),
        SESSION | SESSION_2 => session(),
        _ => return NO_INTERFACE,
    };
    hand_out(new, kind, result)
}
unsafe extern "system" fn client_offload(_: This, _kind: u32, can: *mut i32) -> u32 {
    put(can, 0)
}
unsafe extern "system" fn client_properties(_: This, properties: *const u32) -> u32 {
    if properties.is_null() { NULL_POINTER } else { OK }
}
unsafe extern "system" fn client_limits(_: This, _format: *const u8, _events: i32, _least: *mut i64, _most: *mut i64) -> u32 {
    0x8889_0022 // AUDCLNT_E_ENDPOINT_OFFLOAD_NOT_CAPABLE
}
unsafe extern "system" fn client_periods(_: This, format: *const u8, usual: *mut u32, step: *mut u32, least: *mut u32, most: *mut u32) -> u32 {
    if [usual, step, least, most].iter().any(|place| place.is_null()) {
        return NULL_POINTER;
    }
    if Format::read(format).is_none_or(|format| (format.rate, format.channels) != (SOUND_RATE, 2)) {
        return BAD_FORMAT;
    }
    [usual, step, least, most].iter().for_each(|place| place.write(SOUND_STEP));
    OK
}
unsafe extern "system" fn client_current(_: This, format: *mut *mut u8, period: *mut u32) -> u32 {
    if format.is_null() || period.is_null() {
        return NULL_POINTER;
    }
    period.write(SOUND_STEP);
    format.write(own_format());
    if (*format).is_null() { NO_MEMORY } else { OK }
}
unsafe extern "system" fn client_low(this: This, flags: u32, period: u32, format: *const u8, session: *const Guid) -> u32 {
    if period != SOUND_STEP {
        return 0x8889_0020; // AUDCLNT_E_INVALID_DEVICE_PERIOD
    }
    client_initialize(this, SHARED, flags, 0, 0, format, session)
}

type Shared = Arc<Open>;
static RENDER_TABLE: Table<5> = Table([query::<Shared> as *const (), hold::<Shared> as *const (), release::<Shared> as *const (), render_get as *const (), render_release as *const ()]);
unsafe extern "system" fn render_get(this: *mut Object<Shared>, frames: u32, data: *mut *mut u8) -> u32 {
    if data.is_null() {
        return NULL_POINTER;
    }
    data.write(null_mut());
    let open = &(*this).inner;
    let mut buffer = open.buffer.lock();
    if buffer.1 != 0 {
        return OUT_OF_ORDER;
    }
    if frames > open.frames - open.stream.lock().waiting() {
        return TOO_LARGE;
    }
    if frames == 0 {
        return OK;
    }
    let length = frames as usize * open.format.frame();
    if buffer.0.len() < length {
        // Einmal ganz, danach bleibt die Stelle dieselbe.
        buffer.0 = vec![0; open.frames as usize * open.format.frame()];
    }
    buffer.1 = frames;
    data.write(buffer.0.as_mut_ptr());
    OK
}
unsafe extern "system" fn render_release(this: *mut Object<Shared>, frames: u32, flags: u32) -> u32 {
    let open = &(*this).inner;
    let mut buffer = open.buffer.lock();
    if frames > buffer.1 {
        return if buffer.1 == 0 { OUT_OF_ORDER } else { BAD_SIZE };
    }
    buffer.1 = 0;
    let length = frames as usize * open.format.frame();
    let bytes = &mut buffer.0[..length];
    if flags & 2 != 0 {
        bytes.fill(open.format.silence());
    }
    if open.stream.lock().write(bytes) == Status::SUCCESS { OK } else { TOO_LARGE }
}

type Hearing = Arc<Listener>;
static CAPTURE_TABLE: Table<6> = Table([query::<Hearing> as *const (), hold::<Hearing> as *const (), release::<Hearing> as *const (), capture_get as *const (), capture_release as *const (),
    capture_next as *const ()]);
/// Aufgenommenes kommt in Paketen, so lang wie ein Schritt des Mischers.
fn packet(open: &Listener, ready: usize) -> u32 {
    (ready as u32).min(open.format.rate / 100)
}
unsafe extern "system" fn capture_get(this: *mut Object<Hearing>, data: *mut *mut u8, frames: *mut u32, flags: *mut u32, place: *mut u64, time: *mut u64) -> u32 {
    if data.is_null() || frames.is_null() || flags.is_null() {
        return NULL_POINTER;
    }
    (data.write(null_mut()), frames.write(0), flags.write(0));
    let open = &(*this).inner;
    let mut packet = open.packet.lock();
    if packet.1 != 0 {
        return OUT_OF_ORDER;
    }
    let mut ear = open.ear.lock();
    let ready = ear.fetch();
    let count = self::packet(open, ready);
    if count == 0 {
        return NOTHING;
    }
    if !place.is_null() {
        place.write_unaligned(ear.place());
    }
    if !time.is_null() {
        time.write_unaligned(clock().saturating_sub(ready as u64 * SECOND as u64 / u64::from(open.format.rate)));
    }
    let length = count as usize * open.format.frame();
    packet.0.clear();
    packet.0.extend_from_slice(&ear.ready[..length]);
    packet.1 = count;
    // Davor fehlt etwas.
    flags.write(core::mem::take(&mut ear.lost).into());
    frames.write(count);
    data.write(packet.0.as_mut_ptr());
    OK
}
/// Entweder das ganze Paket oder nichts davon, dann kommt es noch einmal.
unsafe extern "system" fn capture_release(this: *mut Object<Hearing>, frames: u32) -> u32 {
    let open = &(*this).inner;
    let mut packet = open.packet.lock();
    if packet.1 == 0 {
        return if frames == 0 { OK } else { OUT_OF_ORDER };
    }
    if frames != 0 && frames != packet.1 {
        return BAD_SIZE;
    }
    packet.1 = 0;
    let mut ear = open.ear.lock();
    let length = (frames as usize * open.format.frame()).min(ear.ready.len());
    ear.ready.drain(..length);
    OK
}
unsafe extern "system" fn capture_next(this: *mut Object<Hearing>, frames: *mut u32) -> u32 {
    let open = &(*this).inner;
    let ready = open.ear.lock().fetch();
    put(frames, packet(open, ready))
}
static EAR_CLOCK_TABLE: Table<6> = Table([query::<Hearing> as *const (), hold::<Hearing> as *const (), release::<Hearing> as *const (), ear_clock_rate as *const (),
    ear_clock_place as *const (), ear_clock_kind as *const ()]);
unsafe extern "system" fn ear_clock_rate(this: *mut Object<Hearing>, rate: *mut u64) -> u32 {
    let format = (&(*this).inner).format;
    put(rate, u64::from(format.rate) * format.frame() as u64)
}
unsafe extern "system" fn ear_clock_place(this: *mut Object<Hearing>, place: *mut u64, time: *mut u64) -> u32 {
    let open = &(*this).inner;
    let captured = open.ear.lock().state().written * u64::from(open.format.rate) / u64::from(SOUND_RATE);
    let answer = put(place, captured * open.format.frame() as u64);
    if !time.is_null() {
        time.write_unaligned(clock());
    }
    answer
}
unsafe extern "system" fn ear_clock_kind(_: *mut Object<Hearing>, kind: *mut u32) -> u32 {
    put(kind, 1)
}

/// Die Stelle zählt hier in Bytes, die Rate dazu nennt `GetFrequency`.
static CLOCK_TABLE: Table<6> = Table([clock_query as *const (), hold::<Shared> as *const (), release::<Shared> as *const (), clock_rate as *const (), clock_place as *const (),
    clock_kind as *const ()]);
unsafe extern "system" fn clock_query(this: *mut Object<Shared>, kind: *const Guid, result: *mut Word) -> u32 {
    if !kind.is_null() && !result.is_null() && *kind == CLOCK_2 {
        return put(result, object(&CLOCK_2_TABLE, &[CLOCK_2], (*this).inner.clone()));
    }
    query(this, kind, result)
}
unsafe fn heard(open: &Open) -> u64 {
    let stream = open.stream.lock();
    stream.own(stream.state().heard)
}
unsafe extern "system" fn clock_rate(this: *mut Object<Shared>, rate: *mut u64) -> u32 {
    let format = (&(*this).inner).format;
    put(rate, u64::from(format.rate) * format.frame() as u64)
}
unsafe extern "system" fn clock_place(this: *mut Object<Shared>, place: *mut u64, time: *mut u64) -> u32 {
    let open = &(*this).inner;
    let answer = put(place, heard(open) * open.format.frame() as u64);
    if !time.is_null() {
        time.write_unaligned(clock());
    }
    answer
}
unsafe extern "system" fn clock_kind(_: *mut Object<Shared>, kind: *mut u32) -> u32 {
    put(kind, 1)
}
static CLOCK_2_TABLE: Table<4> = Table([query::<Shared> as *const (), hold::<Shared> as *const (), release::<Shared> as *const (), clock_frames as *const ()]);
unsafe extern "system" fn clock_frames(this: *mut Object<Shared>, place: *mut u64, time: *mut u64) -> u32 {
    let answer = put(place, heard(&(*this).inner));
    if !time.is_null() {
        time.write_unaligned(clock());
    }
    answer
}

// ---- Lautstärken ----
fn is_level(level: f32) -> bool {
    (0.0..=1.0).contains(&level)
}
static SIDES_TABLE: Table<8> = Table([query::<Shared> as *const (), hold::<Shared> as *const (), release::<Shared> as *const (), sides_count as *const (), sides_set as *const (),
    sides_get as *const (), sides_set_all as *const (), sides_get_all as *const ()]);
unsafe extern "system" fn sides_count(this: *mut Object<Shared>, count: *mut u32) -> u32 {
    put(count, (&(*this).inner).format.channels.into())
}
unsafe extern "system" fn sides_set(this: *mut Object<Shared>, at: u32, level: f32) -> u32 {
    let open = &(*this).inner;
    if at >= open.format.channels.into() || !is_level(level) {
        return INVALID;
    }
    open.sides.lock()[at as usize] = level;
    refresh(open);
    OK
}
unsafe extern "system" fn sides_get(this: *mut Object<Shared>, at: u32, level: *mut f32) -> u32 {
    let open = &(*this).inner;
    if at >= open.format.channels.into() { INVALID } else { put(level, open.sides.lock()[at as usize]) }
}
unsafe extern "system" fn sides_set_all(this: *mut Object<Shared>, count: u32, levels: *const f32) -> u32 {
    let open = &(*this).inner;
    if levels.is_null() {
        return NULL_POINTER;
    }
    if count != u32::from(open.format.channels) {
        return INVALID;
    }
    let levels = core::slice::from_raw_parts(levels, count as usize);
    if !levels.iter().copied().all(is_level) {
        return INVALID;
    }
    open.sides.lock()[..levels.len()].copy_from_slice(levels);
    refresh(open);
    OK
}
unsafe extern "system" fn sides_get_all(this: *mut Object<Shared>, count: u32, levels: *mut f32) -> u32 {
    let open = &(*this).inner;
    if levels.is_null() {
        return NULL_POINTER;
    }
    if count != u32::from(open.format.channels) {
        return INVALID;
    }
    core::slice::from_raw_parts_mut(levels, count as usize).copy_from_slice(&open.sides.lock()[..count as usize]);
    OK
}
/// Dasselbe für alle Ströme des Programms, das hat immer zwei Seiten.
static TOGETHER_SIDES_TABLE: Table<8> = Table([query::<()> as *const (), hold::<()> as *const (), release::<()> as *const (), two as *const (), all_sides_set as *const (),
    all_sides_get as *const (), all_sides_set_all as *const (), all_sides_get_all as *const ()]);
unsafe extern "system" fn two(_: *mut Plain, count: *mut u32) -> u32 {
    put(count, 2)
}
unsafe extern "system" fn all_sides_set(_: *mut Plain, at: u32, level: f32, why: *const Guid) -> u32 {
    if at > 1 || !is_level(level) {
        return INVALID;
    }
    change_together(|all| all.sides[at as usize] = level);
    let sides = TOGETHER.lock().sides;
    say(News::Sides(sides, at, reason(why)));
    OK
}
unsafe extern "system" fn all_sides_get(_: *mut Plain, at: u32, level: *mut f32) -> u32 {
    if at > 1 { INVALID } else { put(level, TOGETHER.lock().sides[at as usize]) }
}
unsafe extern "system" fn all_sides_set_all(_: *mut Plain, count: u32, levels: *const [f32; 2], why: *const Guid) -> u32 {
    if levels.is_null() {
        return NULL_POINTER;
    }
    if count != 2 || !(*levels).iter().copied().all(is_level) {
        return INVALID;
    }
    change_together(|all| all.sides = *levels);
    say(News::Sides(*levels, u32::MAX, reason(why)));
    OK
}
unsafe extern "system" fn all_sides_get_all(_: *mut Plain, count: u32, levels: *mut [f32; 2]) -> u32 {
    if count != 2 { INVALID } else { put(levels, TOGETHER.lock().sides) }
}
fn simple_volume() -> Word {
    object(&SIMPLE_TABLE, &[SIMPLE_VOLUME], ())
}
static SIMPLE_TABLE: Table<7> = Table([query::<()> as *const (), hold::<()> as *const (), release::<()> as *const (), simple_set as *const (), simple_get as *const (),
    simple_mute as *const (), simple_is_mute as *const ()]);
unsafe fn tell_simple(why: *const Guid) -> u32 {
    let (loud, mute) = {
        let all = TOGETHER.lock();
        (all.loud, all.mute)
    };
    say(News::Simple(loud, mute, reason(why)));
    OK
}
unsafe extern "system" fn simple_set(_: *mut Plain, level: f32, why: *const Guid) -> u32 {
    if !is_level(level) {
        return INVALID;
    }
    change_together(|all| all.loud = level);
    tell_simple(why)
}
unsafe extern "system" fn simple_get(_: *mut Plain, level: *mut f32) -> u32 {
    put(level, TOGETHER.lock().loud)
}
unsafe extern "system" fn simple_mute(_: *mut Plain, mute: i32, why: *const Guid) -> u32 {
    change_together(|all| all.mute = mute != 0);
    tell_simple(why)
}
unsafe extern "system" fn simple_is_mute(_: *mut Plain, mute: *mut i32) -> u32 {
    put(mute, TOGETHER.lock().mute.into())
}

// ---- Sitzungen ----
fn session() -> Word {
    object(&SESSION_TABLE, &[SESSION, SESSION_2], ())
}
static SESSION_TABLE: Table<17> = Table([session_query as *const (), hold::<()> as *const (), release::<()> as *const (), session_state as *const (), session_name as *const (),
    session_set_name as *const (), session_icon as *const (), session_set_icon as *const (), session_group as *const (), session_set_group as *const (), session_listen as *const (),
    session_leave as *const (), session_id as *const (), session_id as *const (), session_process as *const (), session_is_system as *const (), session_ducking as *const ()]);
unsafe extern "system" fn session_query(this: *mut Plain, kind: *const Guid, result: *mut Word) -> u32 {
    if !kind.is_null() && !result.is_null() && *kind == SIMPLE_VOLUME {
        return put(result, simple_volume());
    }
    query(this, kind, result)
}
unsafe extern "system" fn session_listen(_: *mut Plain, listener: Word) -> u32 {
    news::listen(Kind::Session, listener)
}
unsafe extern "system" fn session_leave(_: *mut Plain, listener: Word) -> u32 {
    news::leave(Kind::Session, listener)
}
unsafe extern "system" fn session_state(_: *mut Plain, state: *mut u32) -> u32 {
    let running = TOGETHER.lock().all.iter().filter_map(Weak::upgrade).any(|open| open.running.load(SeqCst) != 0);
    put(state, running.into())
}
unsafe extern "system" fn session_name(_: *mut Plain, result: *mut *mut u16) -> u32 {
    let name = TOGETHER.lock().name.clone();
    give(&name, result)
}
unsafe extern "system" fn session_set_name(_: *mut Plain, name: *const u16, why: *const Guid) -> u32 {
    if name.is_null() {
        return NULL_POINTER;
    }
    TOGETHER.lock().name = base::text::slice(name).to_vec();
    say(News::Name(base::text::slice(name).iter().copied().chain([0]).collect(), reason(why)));
    OK
}
unsafe extern "system" fn session_icon(_: *mut Plain, result: *mut *mut u16) -> u32 {
    let icon = TOGETHER.lock().icon.clone();
    give(&icon, result)
}
unsafe extern "system" fn session_set_icon(_: *mut Plain, icon: *const u16, why: *const Guid) -> u32 {
    if icon.is_null() {
        return NULL_POINTER;
    }
    TOGETHER.lock().icon = base::text::slice(icon).to_vec();
    say(News::Icon(base::text::slice(icon).iter().copied().chain([0]).collect(), reason(why)));
    OK
}
unsafe extern "system" fn session_group(_: *mut Plain, group: *mut Guid) -> u32 {
    put(group, TOGETHER.lock().group)
}
unsafe extern "system" fn session_set_group(_: *mut Plain, group: *const Guid, why: *const Guid) -> u32 {
    if group.is_null() {
        return NULL_POINTER;
    }
    TOGETHER.lock().group = *group;
    say(News::Group(*group, reason(why)));
    OK
}
unsafe extern "system" fn session_id(_: *mut Plain, result: *mut *mut u16) -> u32 {
    let id = alloc::format!("{}|{}", IDS[0], client::kernel32::GetCurrentProcessId());
    give(&id.encode_utf16().collect::<Vec<_>>(), result)
}
unsafe extern "system" fn session_process(_: *mut Plain, process: *mut u32) -> u32 {
    put(process, client::kernel32::GetCurrentProcessId())
}
unsafe extern "system" fn session_is_system(_: *mut Plain) -> u32 {
    NO
}
unsafe extern "system" fn session_ducking(_: *mut Plain, _off: i32) -> u32 {
    OK
}
static MANAGER_TABLE: Table<10> = Table([query::<()> as *const (), hold::<()> as *const (), release::<()> as *const (), manager_session as *const (), manager_volume as *const (),
    manager_list as *const (), manager_listen as *const (), manager_leave as *const (), manager_ducking as *const (), accept as *const ()]);
unsafe extern "system" fn manager_session(_: *mut Plain, _id: *const Guid, _flags: u32, result: *mut Word) -> u32 {
    if result.is_null() { NULL_POINTER } else { put(result, session()) }
}
unsafe extern "system" fn manager_volume(_: *mut Plain, _id: *const Guid, _flags: u32, result: *mut Word) -> u32 {
    if result.is_null() { NULL_POINTER } else { put(result, simple_volume()) }
}
unsafe extern "system" fn manager_listen(_: *mut Plain, listener: Word) -> u32 {
    news::listen(Kind::Made, listener)
}
unsafe extern "system" fn manager_leave(_: *mut Plain, listener: Word) -> u32 {
    news::leave(Kind::Made, listener)
}
/// Nur die eigene: Was andere Programme spielen, geht dieses hier nichts an.
unsafe extern "system" fn manager_list(_: *mut Plain, result: *mut Word) -> u32 {
    let used = TOGETHER.lock().all.iter().any(|open| open.strong_count() > 0);
    if result.is_null() { NULL_POINTER } else { put(result, object(&SESSIONS_TABLE, &[SESSIONS], i32::from(used))) }
}
unsafe extern "system" fn manager_ducking(_: *mut Plain, _id: *const u16, _listener: Word) -> u32 {
    OK
}
static SESSIONS_TABLE: Table<5> = Table([query::<i32> as *const (), hold::<i32> as *const (), release::<i32> as *const (), sessions_count as *const (), sessions_at as *const ()]);
unsafe extern "system" fn sessions_count(this: *mut Object<i32>, count: *mut i32) -> u32 {
    put(count, (*this).inner)
}
unsafe extern "system" fn sessions_at(this: *mut Object<i32>, at: i32, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    if !(0..(*this).inner).contains(&at) { INVALID } else { put(result, session()) }
}

// ---- Lautstärke des ganzen PCs ----
/// Ein Regler auf halbem Weg soll halb so laut klingen. Für das Ohr ist das ein Viertel der Höhe.
/// Das Mikrofon ist immer gleich laut. Programme, die es selbst nachregeln wollen, sollen die Lautsprecher in Ruhe lassen.
unsafe fn level(flow: u32) -> f64 {
    if flow == CAPTURES {
        return 1.0;
    }
    sqrt(f64::from(whole().loud) / f64::from(SOUND_FULL))
}
unsafe fn set_level(flow: u32, level: f64, why: *const Guid) -> u32 {
    if flow == CAPTURES {
        return OK;
    }
    let status = NyuControlSound(0, SOUND_LOUD, (level * level * f64::from(SOUND_FULL) + 0.5) as u64);
    if status != Status::SUCCESS {
        return 0x8007_0005;
    }
    say(News::Loud(reason(why)));
    OK
}
/// Leiseste und lauteste Stufe in Dezibel
const RANGE: (f32, f32) = (-65.25, 0.0);
const STEP: f64 = 0.02;
fn decibels(level: f64) -> f32 {
    if level <= 0.0 { RANGE.0 } else { ((40.0 * ln(level) / core::f64::consts::LN_10) as f32).max(RANGE.0) }
}
fn from_decibels(value: f32) -> f64 {
    if value <= RANGE.0 { 0.0 } else { exp(f64::from(value) * core::f64::consts::LN_10 / 40.0) }
}
static WHOLE_TABLE: Table<22> = Table([query::<u32> as *const (), hold::<u32> as *const (), release::<u32> as *const (), whole_listen as *const (), whole_leave as *const (), two_sides as *const (),
    whole_set_decibels as *const (), whole_set as *const (), whole_decibels as *const (), whole_get as *const (), whole_set_side_decibels as *const (), whole_set_side as *const (),
    whole_side_decibels as *const (), whole_side as *const (), whole_mute as *const (), whole_is_mute as *const (), whole_step as *const (), whole_up as *const (),
    whole_down as *const (), whole_hardware as *const (), whole_range as *const (), whole_side_range as *const ()]);
unsafe extern "system" fn two_sides(_: *mut Device, count: *mut u32) -> u32 {
    put(count, 2)
}
fn whole_kind(flow: u32) -> Kind {
    if flow == CAPTURES { Kind::Hush } else { Kind::Loud }
}
unsafe extern "system" fn whole_listen(this: *mut Device, listener: Word) -> u32 {
    news::listen(whole_kind((*this).inner), listener)
}
unsafe extern "system" fn whole_leave(this: *mut Device, listener: Word) -> u32 {
    news::leave(whole_kind((*this).inner), listener)
}
unsafe extern "system" fn whole_set_decibels(this: *mut Device, value: f32, why: *const Guid) -> u32 {
    if (RANGE.0..=RANGE.1).contains(&value) { set_level((*this).inner, from_decibels(value), why) } else { INVALID }
}
unsafe extern "system" fn whole_set(this: *mut Device, value: f32, why: *const Guid) -> u32 {
    if is_level(value) { set_level((*this).inner, value.into(), why) } else { INVALID }
}
unsafe extern "system" fn whole_decibels(this: *mut Device, value: *mut f32) -> u32 {
    put(value, decibels(level((*this).inner)))
}
unsafe extern "system" fn whole_get(this: *mut Device, value: *mut f32) -> u32 {
    put(value, level((*this).inner) as f32)
}
// Beide Seiten sind immer gleich laut.
unsafe extern "system" fn whole_set_side_decibels(this: *mut Device, side: u32, value: f32, reason: *const Guid) -> u32 {
    if side > 1 { INVALID } else { whole_set_decibels(this, value, reason) }
}
unsafe extern "system" fn whole_set_side(this: *mut Device, side: u32, value: f32, reason: *const Guid) -> u32 {
    if side > 1 { INVALID } else { whole_set(this, value, reason) }
}
unsafe extern "system" fn whole_side_decibels(this: *mut Device, side: u32, value: *mut f32) -> u32 {
    if side > 1 { INVALID } else { whole_decibels(this, value) }
}
unsafe extern "system" fn whole_side(this: *mut Device, side: u32, value: *mut f32) -> u32 {
    if side > 1 { INVALID } else { whole_get(this, value) }
}
unsafe extern "system" fn whole_mute(this: *mut Device, mute: i32, why: *const Guid) -> u32 {
    // Stumm macht das Mikrofon nur, wer davor sitzt.
    if (*this).inner == CAPTURES || (whole().mute != 0) == (mute != 0) {
        return NO;
    }
    if NyuControlSound(0, SOUND_MUTE, (mute != 0).into()) != Status::SUCCESS {
        return 0x8007_0005;
    }
    say(News::Loud(reason(why)));
    OK
}
unsafe extern "system" fn whole_is_mute(this: *mut Device, mute: *mut i32) -> u32 {
    put(mute, if (*this).inner == CAPTURES { 0 } else { whole().mute as i32 })
}
unsafe extern "system" fn whole_step(this: *mut Device, step: *mut u32, count: *mut u32) -> u32 {
    for (place, value) in [(step, (level((*this).inner) / STEP + 0.5) as u32), (count, (1.0 / STEP) as u32 + 1)] {
        if !place.is_null() {
            place.write(value);
        }
    }
    OK
}
unsafe extern "system" fn whole_up(this: *mut Device, why: *const Guid) -> u32 {
    set_level((*this).inner, (level((*this).inner) + STEP).min(1.0), why)
}
unsafe extern "system" fn whole_down(this: *mut Device, why: *const Guid) -> u32 {
    set_level((*this).inner, (level((*this).inner) - STEP).max(0.0), why)
}
unsafe extern "system" fn whole_hardware(_: *mut Device, support: *mut u32) -> u32 {
    put(support, 0)
}
unsafe extern "system" fn whole_range(_: *mut Device, least: *mut f32, most: *mut f32, step: *mut f32) -> u32 {
    if least.is_null() || most.is_null() || step.is_null() {
        return NULL_POINTER;
    }
    (least.write(RANGE.0), most.write(RANGE.1), step.write(0.03125));
    OK
}
unsafe extern "system" fn whole_side_range(this: *mut Device, side: u32, least: *mut f32, most: *mut f32, step: *mut f32) -> u32 {
    if side > 1 { INVALID } else { whole_range(this, least, most, step) }
}
/// Wie laut es gerade wirklich ist
static METER_TABLE: Table<7> = Table([query::<u32> as *const (), hold::<u32> as *const (), release::<u32> as *const (), meter_peak as *const (), two_sides as *const (), meter_sides as *const (),
    whole_hardware as *const ()]);
unsafe fn peaks(flow: u32) -> [f32; 2] {
    if flow == CAPTURES {
        return [0.0; 2];
    }
    whole().peak.map(|side| side as f32 / 32768.0)
}
unsafe extern "system" fn meter_peak(this: *mut Device, peak: *mut f32) -> u32 {
    let [left, right] = peaks((*this).inner);
    put(peak, left.max(right))
}
unsafe extern "system" fn meter_sides(this: *mut Device, count: u32, sides: *mut [f32; 2]) -> u32 {
    if count != 2 { INVALID } else { put(sides, peaks((*this).inner)) }
}
