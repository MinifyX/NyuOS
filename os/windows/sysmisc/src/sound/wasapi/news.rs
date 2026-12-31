// SPDX-License-Identifier: GPL-2.0-or-later
//! Meldet Programmen, was sich am Ton ändert: Gerät da oder weg, Lautstärke, die eigene Sitzung. Was die Aufrufe antworten, ist an Windows gemessen.
//!
//! Ein einziger Thread ruft alle an, und nur solange jemand zuhört. Was das Programm selbst ändert, meldet er sofort, für den Rest sieht er nach.
use super::*;
use client::kernel32::Sleep;

/// So oft, in Millisekunden. Der Kernel kennt dafür kein Ereignis.
const PAUSE: u32 = 250;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// `IMMNotificationClient`
    Device,
    /// `IAudioEndpointVolumeCallback` am Lautsprecher
    Loud,
    /// Dasselbe am Mikrofon, das immer gleich laut ist
    Hush,
    /// `IAudioSessionEvents`
    Session,
    /// `IAudioSessionNotification`
    Made,
}
pub enum News {
    Device(u32, bool),
    Loud(Guid),
    Simple(f32, bool, Guid),
    /// Beide Seiten, und welche sich geändert hat. `u32::MAX` sind alle.
    Sides([f32; 2], u32, Guid),
    Name(Vec<u16>, Guid),
    Icon(Vec<u16>, Guid),
    Group(Guid, Guid),
    State(bool),
    Made,
}
#[derive(Clone, Copy, PartialEq)]
struct Look {
    there: [bool; 2],
    loud: (u32, bool),
    running: bool,
    used: bool,
}
impl Look {
    unsafe fn now() -> Self {
        let state = whole();
        let (used, running) = {
            let together = TOGETHER.lock();
            let open: Vec<_> = together.all.iter().filter_map(Weak::upgrade).collect();
            (!open.is_empty(), open.iter().any(|open| open.running.load(SeqCst) != 0))
        };
        Look { there: [state.on != 0, state.hears != 0], loud: (state.loud, state.mute != 0), running, used }
    }
}
struct Desk {
    listeners: Vec<(Kind, Word)>,
    waiting: Vec<News>,
    /// Was die Zuhörer schon wissen
    known: Option<Look>,
    /// Weckt den Thread
    wake: u64,
    /// Wen der Thread gerade anruft, und welcher Thread das ist
    calling: (Word, u32),
}
static DESK: Mutex<Desk> = Mutex::new(Desk { listeners: Vec::new(), waiting: Vec::new(), known: None, wake: 0, calling: (0, 0) });

/// Bei Geräten zählt Windows das Objekt nicht hoch, sonst schon.
fn counts(kind: Kind) -> bool {
    kind != Kind::Device
}
/// Methode Nummer `at` eines fremden Objekts
unsafe fn method(object: Word, at: usize) -> *const () {
    (*(object as usize as *const *const *const ())).add(at).read()
}
unsafe fn count(object: Word, up: bool) {
    let work: unsafe extern "system" fn(Word) -> u32 = core::mem::transmute(method(object, if up { 1 } else { 2 }));
    work(object);
}
pub unsafe fn listen(kind: Kind, listener: Word) -> u32 {
    if listener == 0 {
        return if matches!(kind, Kind::Loud | Kind::Hush) { INVALID } else { NULL_POINTER };
    }
    let look = Look::now();
    let mut desk = DESK.lock();
    if desk.wake == 0 {
        desk.wake = CreateEventW(0, 0, 0, core::ptr::null());
        let thread = if desk.wake == 0 { 0 } else { CreateThread(0, 0, tell as *const () as u64, 0, 0, null_mut()) };
        if thread == 0 {
            NtClose(core::mem::take(&mut desk.wake));
            return NO_MEMORY;
        }
        NtClose(thread);
    }
    if desk.listeners.is_empty() {
        desk.known = Some(look);
    }
    desk.listeners.push((kind, listener));
    SetEvent(desk.wake);
    drop(desk);
    if counts(kind) {
        count(listener, true);
    }
    OK
}
pub unsafe fn leave(kind: Kind, listener: Word) -> u32 {
    if listener == 0 {
        return if matches!(kind, Kind::Loud | Kind::Hush) { INVALID } else { NULL_POINTER };
    }
    let mut gone = 0;
    {
        let mut desk = DESK.lock();
        // Die Lautstärke meldet alle ab, die gleich sind, der Rest nur einen.
        while let Some(at) = desk.listeners.iter().position(|one| *one == (kind, listener)) {
            desk.listeners.remove(at);
            gone += 1;
            if !matches!(kind, Kind::Loud | Kind::Hush) {
                break;
            }
        }
    }
    // Danach darf das Programm sein Objekt wegwerfen, auch ohne dass wir es gezählt hätten.
    while !counts(kind) && gone > 0 && matches!(DESK.lock().calling, (one, thread) if one == listener && thread != GetCurrentThreadId()) {
        Sleep(1);
    }
    if counts(kind) {
        (0..gone).for_each(|_| count(listener, false));
    }
    if gone > 0 || matches!(kind, Kind::Loud | Kind::Hush) { OK } else { NOT_FOUND }
}
/// Das hat dieses Programm gerade selbst geändert. `TOGETHER` darf dabei nicht gesperrt sein.
pub unsafe fn say(news: News) {
    let look = matches!(news, News::Loud(_)).then(|| whole());
    let mut desk = DESK.lock();
    if desk.listeners.is_empty() {
        return;
    }
    if let (Some(state), Some(known)) = (look, desk.known.as_mut()) {
        known.loud = (state.loud, state.mute != 0);
    }
    desk.waiting.push(news);
    SetEvent(desk.wake);
}
pub unsafe fn reason(given: *const Guid) -> Guid {
    if given.is_null() { [0; 16] } else { *given }
}
unsafe extern "system" fn tell(_: Word) -> u32 {
    let wake = DESK.lock().wake;
    loop {
        let quiet = DESK.lock().listeners.is_empty();
        WaitForSingleObject(wake, if quiet { u32::MAX } else { PAUSE });
        let news = {
            // Erst sperren, dann nachsehen, sonst überholt uns `say` dazwischen.
            let mut desk = DESK.lock();
            let look = Look::now();
            let known = desk.known.replace(look).unwrap_or(look);
            let mut news = core::mem::take(&mut desk.waiting);
            news.extend([RENDERS, CAPTURES].into_iter().filter(|&flow| known.there[flow as usize] != look.there[flow as usize]).map(|flow| News::Device(flow, look.there[flow as usize])));
            if known.loud != look.loud {
                news.push(News::Loud([0; 16]));
            }
            if !known.used && look.used {
                news.push(News::Made);
            }
            if known.running != look.running {
                news.push(News::State(look.running));
            }
            news
        };
        news.iter().for_each(|news| pass_on(news));
    }
}
unsafe fn pass_on(news: &News) {
    let kind = match news {
        News::Device(..) => Kind::Device,
        News::Loud(_) => Kind::Loud,
        News::Made => Kind::Made,
        _ => Kind::Session,
    };
    let all: Vec<Word> = DESK.lock().listeners.iter().filter(|one| one.0 == kind).map(|one| one.1).collect();
    for one in all {
        {
            // Inzwischen kann er sich abgemeldet haben.
            let mut desk = DESK.lock();
            if !desk.listeners.contains(&(kind, one)) {
                continue;
            }
            desk.calling = (one, GetCurrentThreadId());
            if counts(kind) {
                count(one, true);
            }
        }
        call(one, news);
        DESK.lock().calling = (0, 0);
        if counts(kind) {
            count(one, false);
        }
    }
}
type Text = *const u16;
unsafe fn call(one: Word, news: &News) {
    macro_rules! method {
        ($at:literal($($kind:ty),*)($($value:expr),*)) => {
            core::mem::transmute::<*const (), unsafe extern "system" fn(Word $(, $kind)*) -> u32>(method(one, $at))(one $(, $value)*)
        };
    }
    match news {
        &News::Device(flow, there) => {
            let id: Vec<u16> = IDS[flow as usize].encode_utf16().chain([0]).collect();
            // DEVICE_STATE_NOTPRESENT
            method!(3(Text, u32)(id.as_ptr(), if there { ACTIVE } else { 4 }));
            for role in 0..3 {
                method!(6(u32, u32, Text)(flow, role, if there { id.as_ptr() } else { core::ptr::null() }));
            }
        }
        News::Loud(reason) => {
            /// AUDIO_VOLUME_NOTIFICATION_DATA
            #[repr(C)]
            struct Data(Guid, i32, f32, u32, [f32; 2]);
            let level = level(RENDERS) as f32;
            let data = Data(*reason, (whole().mute != 0).into(), level, 2, [level; 2]);
            method!(3(*const Data)(&data));
        }
        News::Simple(loud, mute, reason) => _ = method!(5(f32, i32, *const Guid)(*loud, (*mute).into(), reason)),
        News::Sides(sides, which, reason) => _ = method!(6(u32, *const [f32; 2], u32, *const Guid)(2, sides, *which, reason)),
        News::Name(text, reason) => _ = method!(3(Text, *const Guid)(text.as_ptr(), reason)),
        News::Icon(text, reason) => _ = method!(4(Text, *const Guid)(text.as_ptr(), reason)),
        News::Group(group, reason) => _ = method!(7(*const Guid, *const Guid)(group, reason)),
        News::State(running) => _ = method!(8(u32)((*running).into())),
        News::Made => {
            let session = session();
            method!(3(Word)(session));
            count(session, false);
        }
    }
}
