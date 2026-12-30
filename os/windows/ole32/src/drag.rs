// SPDX-License-Identifier: GPL-2.0-or-later
//! Ziehen und Ablegen mit `IDropSource` und `IDropTarget`. Zwischen Fenstern desselben Programms geht alles, zu anderen
//! Programmen gehen Dateien. Mehr als dass dort jemand Dateien nimmt, erfährt der Absender nicht.
use alloc::collections::BTreeMap;
use client::Mutex;
use com::{hold, method, release};

const NOT_REGISTERED: u32 = 0x8004_0100;
const ALREADY_REGISTERED: u32 = 0x8004_0101;
const NO_WINDOW: u32 = 0x8004_0102;
const INVALID: u32 = 0x8007_0057;
const OK: u32 = 0;
const DROPPED: u32 = 0x4_0100;
const CANCELLED: u32 = 0x4_0101;
const USUAL_CURSOR: u32 = 0x4_0102;
/// Auch ohne Bewegung erfährt das Ziel so oft vom Ziehen, damit es am Rand rollen kann.
const PERIOD: u32 = 50;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
/// MSG
#[repr(C)]
#[derive(Default)]
pub struct Message {
    window: nt::Word,
    pub message: u32,
    first: nt::Word,
    second: nt::SignedWord,
    time: u32,
    place: Point,
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn IsWindow(window: u64) -> i32;
    fn WindowFromPoint(place: Point) -> u64;
    fn GetParent(window: u64) -> u64;
    fn GetCursorPos(place: *mut Point) -> i32;
    fn GetKeyState(key: i32) -> i16;
    fn GetCapture() -> u64;
    fn SetCapture(window: u64) -> u64;
    fn ReleaseCapture() -> i32;
    fn GetActiveWindow() -> u64;
    fn GetMessageW(target: *mut Message, window: u64, from: u32, to: u32) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> i64;
    fn PostQuitMessage(code: i32);
    fn SetTimer(window: u64, number: u64, period: u32, work: u64) -> u64;
    fn KillTimer(window: u64, number: u64) -> i32;
    fn SetCursor(cursor: u64) -> u64;
    fn LoadCursorW(module: u64, name: *const u16) -> u64;
    fn NyuTakeFiles(window: u64, handler: u64);
    fn NyuOverFiles() -> u32;
    fn NyuGiveFiles(list: *const u8, length: u32, allowed: u32) -> u32;
}

/// Fenster und ihre Ziele, jedes mit einer eigenen Bindung
static TARGETS: Mutex<BTreeMap<u64, u64>> = Mutex::new(BTreeMap::new());

#[bridge::export]
pub unsafe extern "system" fn RegisterDragDrop(window: u64, target: u64) -> u32 {
    if target == 0 {
        return INVALID;
    }
    if IsWindow(window) == 0 {
        return NO_WINDOW;
    }
    // Fremdes nie aufrufen, solange die Sperre gilt.
    hold(target);
    let old = {
        let mut targets = TARGETS.lock();
        if targets.contains_key(&window) { true } else { targets.insert(window, target).is_some() }
    };
    if old {
        release(target);
        return ALREADY_REGISTERED;
    }
    NyuTakeFiles(window, arrive as *const () as u64);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn RevokeDragDrop(window: u64) -> u32 {
    let target = TARGETS.lock().remove(&window);
    match target {
        Some(target) => {
            release(target);
            NyuTakeFiles(window, 0);
            OK
        }
        None if IsWindow(window) == 0 => NO_WINDOW,
        None => NOT_REGISTERED,
    }
}
/// Das Ziel unter der Maus: vom innersten Fenster nach außen das erste, das etwas nimmt
unsafe fn find(place: Point) -> Option<Held> {
    let mut window = WindowFromPoint(place);
    for _ in 0..100 {
        if window == 0 {
            return None;
        }
        let target = TARGETS.lock().get(&window).copied();
        if let Some(target) = target {
            hold(target);
            return Some(Held(target));
        }
        window = GetParent(window);
    }
    None
}
/// Dateien aus einem anderen Programm. Für das Ziel ist alles wie sonst, nur kommt es gleich nacheinander.
#[bridge::callback]
unsafe extern "system" fn arrive(window: u64, list: u64, place: Point, allowed: u32) -> u32 {
    // Beim Verschieben müsste der Absender löschen, sobald wir fertig sind. Darauf ist hier niemand vorbereitet.
    let allowed = allowed & 1;
    let Some(target) = TARGETS.lock().get(&window).copied().filter(|_| allowed != 0) else { return 0 };
    hold(target);
    let (target, data) = (Held(target), Held(crate::files::object(list)));
    let mut wanted = allowed;
    if method::<Enter>(target.0, 3)(target.0 as nt::Word, data.0 as nt::Word, 1, place, &mut wanted) != OK {
        return 0;
    }
    // Bei Windows kommt DragOver immer dazwischen, manches Ziel entscheidet sich erst dort.
    wanted = allowed;
    let over = method::<Over>(target.0, 4)(target.0 as nt::Word, 1, place, &mut wanted);
    if over != OK || wanted & allowed == 0 {
        method::<Leave>(target.0, 5)(target.0 as nt::Word);
        return 0;
    }
    wanted = allowed;
    if method::<Enter>(target.0, 6)(target.0 as nt::Word, data.0 as nt::Word, 0, place, &mut wanted) as i32 >= 0 && wanted & allowed != 0 { wanted & allowed } else { 1 << 31 }
}
/// Eine Bindung an ein Objekt
struct Held(u64);
impl Drop for Held {
    fn drop(&mut self) {
        unsafe { release(self.0) };
    }
}
/// MK_LBUTTON, MK_RBUTTON, MK_SHIFT, MK_CONTROL, MK_MBUTTON und MK_ALT
unsafe fn keys() -> u32 {
    [(1, 1), (2, 2), (0x10, 4), (0x11, 8), (4, 0x10), (0x12, 0x20)].iter().filter(|(key, _)| GetKeyState(*key) < 0).map(|(_, bit)| bit).sum()
}

type Enter = unsafe extern "system" fn(nt::Word, nt::Word, u32, Point, *mut u32) -> u32;
type Over = unsafe extern "system" fn(nt::Word, u32, Point, *mut u32) -> u32;
type Leave = unsafe extern "system" fn(nt::Word) -> u32;
type GoOn = unsafe extern "system" fn(nt::Word, i32, u32) -> u32;
type Feedback = unsafe extern "system" fn(nt::Word, u32) -> u32;

/// Führt die Maus, bis der Knopf losgelassen wird oder Escape kommt.
#[bridge::export]
pub unsafe extern "system" fn DoDragDrop(data: u64, source: u64, allowed: u32, effect: *mut u32) -> u32 {
    if data == 0 || source == 0 || effect.is_null() {
        return INVALID;
    }
    effect.write(0);
    [data, source].into_iter().for_each(|object| hold(object));
    let (data, source) = (Held(data), Held(source));
    let holder = match GetCapture() {
        0 => GetActiveWindow(),
        window => window,
    };
    SetCapture(holder);
    let timer = SetTimer(0, 0, PERIOD, 0);
    let mut target: Option<Held> = None;
    let mut wanted = 0;
    let mut escape = false;
    // Über einem anderen Programm, und das nimmt Dateien.
    let mut away = false;
    let has_files = crate::files::has(data.0);
    let answer = loop {
        let keys = keys();
        let answer = method::<GoOn>(source.0, 3)(source.0 as nt::Word, escape.into(), keys);
        if answer != OK {
            break answer;
        }
        let mut place = Point::default();
        GetCursorPos(&mut place);
        // Unter einem fremden Fenster kann auch ein eigenes liegen, das zählt dann nicht.
        let over = NyuOverFiles();
        away = over == 1 && has_files && allowed & 1 != 0;
        let now = if over == 0 { find(place) } else { None };
        wanted = allowed;
        if now.as_ref().map(|now| now.0) != target.as_ref().map(|target| target.0) {
            if let Some(old) = target.take() {
                method::<Leave>(old.0, 5)(old.0 as nt::Word);
            }
            if let Some(new) = &now {
                if method::<Enter>(new.0, 3)(new.0 as nt::Word, data.0 as nt::Word, keys, place, &mut wanted) != OK {
                    wanted = 0;
                }
            }
            target = now;
        } else if let Some(target) = &target {
            if method::<Over>(target.0, 4)(target.0 as nt::Word, keys, place, &mut wanted) != OK {
                wanted = 0;
            }
        }
        if target.is_none() {
            wanted = u32::from(away);
        }
        wanted &= allowed | 0x8000_0000;
        if method::<Feedback>(source.0, 4)(source.0 as nt::Word, wanted) == USUAL_CURSOR {
            // Verboten oder der gewöhnliche Pfeil
            SetCursor(LoadCursorW(0, if wanted & 0x7fff_ffff == 0 { 32648 } else { 32512 } as *const u16));
        }
        // Bis sich Maus oder Tasten rühren, läuft das Programm weiter.
        let mut message = Message::default();
        let go_on = loop {
            if GetMessageW(&mut message, 0, 0, 0) <= 0 {
                PostQuitMessage(message.first as i32);
                break false;
            }
            match message.message {
                0xa0..=0xa9 | 0x200..=0x20e => break true,
                0x100..=0x109 => {
                    escape |= matches!(message.message, 0x100 | 0x104) && message.first == 0x1b;
                    break true;
                }
                0x113 if message.window == 0 && message.first == timer as nt::Word => break true,
                _ => {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        };
        if !go_on || holder != 0 && GetCapture() != holder {
            break CANCELLED;
        }
    };
    KillTimer(0, timer);
    if holder != 0 && GetCapture() == holder {
        ReleaseCapture();
    }
    let mut result = answer;
    if away && answer == DROPPED {
        // Kopieren und nicht Verschieben, denn löschen müsste der Absender, bevor er weiß, ob es dort ankam.
        effect.write(crate::files::with(data.0, |list| NyuGiveFiles(list.as_ptr(), list.len() as u32, 1)).unwrap_or(0));
        return result;
    }
    if let Some(target) = target {
        if answer == DROPPED && wanted & 0x7fff_ffff != 0 {
            let mut place = Point::default();
            GetCursorPos(&mut place);
            wanted = allowed;
            let done = method::<unsafe extern "system" fn(nt::Word, nt::Word, u32, Point, *mut u32) -> u32>(target.0, 6)(target.0 as nt::Word, data.0 as nt::Word, keys(), place, &mut wanted);
            if done as i32 >= 0 {
                effect.write(wanted);
            } else {
                result = done;
            }
        } else {
            method::<Leave>(target.0, 5)(target.0 as nt::Word);
        }
    }
    result
}
