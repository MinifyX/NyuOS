// SPDX-License-Identifier: GPL-2.0-or-later
//! Nachrichten holen, verteilen und verschicken
use crate::{input::{Caret, Timer}, window::{Create, WS_VISIBLE}, *};
use alloc::{boxed::Box, collections::VecDeque};
use core::{ptr::null, sync::atomic::{AtomicBool, Ordering::{Acquire, Release}}};
use nt::window::{EVENT_ACTIVE, EVENT_LEAST, EVENT_LEAVE, EVENT_LETTER, EVENT_MOVE, EVENT_ORPHAN, EVENT_RELEASE, EVENT_SCALE, EVENT_SIZE, EVENT_TINT, EVENT_UNFOCUS, LETTER_ASKS, LETTER_FILES, WM_TIMECHANGE};

pub const WM_CREATE: u32 = 1;
pub const WM_DESTROY: u32 = 2;
pub const WM_MOVE: u32 = 3;
pub const WM_SIZE: u32 = 5;
pub const WM_ACTIVATE: u32 = 6;
pub const WM_MOUSEACTIVATE: u32 = 0x21;
pub const WM_SETFOCUS: u32 = 7;
pub const WM_KILLFOCUS: u32 = 8;
pub const WM_ENABLE: u32 = 0xa;
pub const WM_SETTEXT: u32 = 0xc;
pub const WM_STYLECHANGING: u32 = 0x7c;
pub const WM_STYLECHANGED: u32 = 0x7d;
pub const WM_GETTEXT: u32 = 0xd;
pub const WM_GETTEXTLENGTH: u32 = 0xe;
pub const WM_PAINT: u32 = 0xf;
pub const WM_CLOSE: u32 = 0x10;
pub const WM_QUIT: u32 = 0x12;
pub const WM_ERASEBKGND: u32 = 0x14;
pub const WM_SHOWWINDOW: u32 = 0x18;
pub const WM_SETCURSOR: u32 = 0x20;
pub const WM_SETFONT: u32 = 0x30;
pub const WM_GETFONT: u32 = 0x31;
pub const WM_COPYDATA: u32 = 0x4a;
pub const WM_NCCREATE: u32 = 0x81;
pub const WM_NCDESTROY: u32 = 0x82;
pub const WM_GETMINMAXINFO: u32 = 0x24;
pub const WM_WINDOWPOSCHANGING: u32 = 0x46;
pub const WM_WINDOWPOSCHANGED: u32 = 0x47;
pub const WM_NCCALCSIZE: u32 = 0x83;
pub const WM_NCHITTEST: u32 = 0x84;
pub const WM_NCPAINT: u32 = 0x85;
pub const WM_GETDLGCODE: u32 = 0x87;
const WM_NCMOUSEMOVE: u32 = 0xa0;
pub const WM_NCLBUTTONDOWN: u32 = 0xa1;
pub const WM_NCLBUTTONUP: u32 = 0xa2;
pub const WM_NCLBUTTONDBLCLK: u32 = 0xa3;
pub const WM_KEYDOWN: u32 = 0x100;
pub const WM_KEYUP: u32 = 0x101;
pub const WM_CHAR: u32 = 0x102;
const WM_DEADCHAR: u32 = 0x103;
pub const WM_SYSKEYDOWN: u32 = 0x104;
pub const WM_SYSKEYUP: u32 = 0x105;
pub const WM_SYSCHAR: u32 = 0x106;
pub const WM_COMMAND: u32 = 0x111;
pub const WM_SYSCOMMAND: u32 = 0x112;
pub const WM_INITDIALOG: u32 = 0x110;
pub const WM_TIMER: u32 = 0x113;
pub const WM_HSCROLL: u32 = 0x114;
pub const WM_VSCROLL: u32 = 0x115;
pub const WM_CTLCOLOREDIT: u32 = 0x133;
pub const WM_CTLCOLORLISTBOX: u32 = 0x134;
pub const WM_CTLCOLORBTN: u32 = 0x135;
pub const WM_CTLCOLORSTATIC: u32 = 0x138;
pub const WM_MOUSEMOVE: u32 = 0x200;
pub const WM_LBUTTONDOWN: u32 = 0x201;
pub const WM_LBUTTONUP: u32 = 0x202;
pub const WM_LBUTTONDBLCLK: u32 = 0x203;
pub const WM_RBUTTONDOWN: u32 = 0x204;
pub const WM_RBUTTONUP: u32 = 0x205;
pub const WM_MOUSEWHEEL: u32 = 0x20a;
pub const WM_MOUSEHOVER: u32 = 0x2a1;
pub const WM_MOUSELEAVE: u32 = 0x2a3;
pub const EM_REPLACESEL: u32 = 0xc2;
const SC_CLOSE: u64 = 0xf060;
/// Aufruf aus einem anderen Thread, der erste Parameter zeigt auf `Sent`.
const SENT: u64 = 0x8000_0010;
/// Weckt nur, damit der Thread nachsieht, was sich geändert hat.
const WAKE: u64 = 0x8000_0011;

/// MSG
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Message {
    pub window: nt::Word,
    pub message: u32,
    pub first: nt::Word,
    pub second: nt::SignedWord,
    pub time: u32,
    pub place: Point,
}

#[derive(Default)]
pub struct Queue {
    /// Vom Kernel, noch nicht zugeordnet. Zu welchem Fenster eine Taste oder ein Klick gehört, entscheidet sich wie bei Windows erst,
    /// wenn er an der Reihe ist: Vielleicht wechselt eine Nachricht davor noch das Feld.
    raw: VecDeque<[u64; 6]>,
    /// Bei Tasten mit dem Zeichen, das sie schreiben
    posted: VecDeque<(Message, char)>,
    quit: Option<i32>,
    pub timers: Vec<Timer>,
    pub focus: u64,
    /// Nummer seines Desktops, 0 = der des Prozesses. Fenster nimmt er keine mit, also liegen dort alle seine.
    pub desk: u32,
    pub active: u64,
    /// Fenster unter der Maus
    pub hover: u64,
    pub hovers: Option<input::Hover>,
    pub caret: Caret,
    /// Letzte Taste und was sie schreibt, für `TranslateMessage`
    pub typed: (Message, char),
    /// Tottaste, auf die `ToUnicodeEx` noch wartet
    pub dead: Option<char>,
    /// Letzter Tastendruck der Maus, um Doppelklicks zu erkennen
    click: Message,
    /// Aufrufe aus anderen Threads, die hier gerade laufen: `Sent`, nach der Antwort 0, und wer wartet
    serving: Vec<(usize, u32)>,
    /// Gedrückte Tasten beim Stand der zuletzt geholten Nachricht
    pub keys: [u64; 4],
    /// Umschaltzustand, etwa der Feststelltaste
    pub toggled: [u64; 4],
    pub last: Message,
}
impl Queue {
    pub fn forget(&mut self, window: u64) {
        self.posted.retain(|entry| entry.0.window != window as nt::Word);
        self.timers.retain(|timer| timer.window != window);
        self.hovers = self.hovers.filter(|hovers| hovers.window != window);
        for place in [&mut self.focus, &mut self.active, &mut self.hover] {
            if *place == window {
                *place = 0;
            }
        }
        if self.click.window == window as nt::Word {
            self.click.window = 0;
        }
        if self.caret.window == window {
            self.caret = Caret::default();
        }
    }
    /// Merkt sich, was eine geholte Nachricht über Tasten sagt.
    fn note(&mut self, message: &Message, c: char) {
        (self.last, self.typed) = (*message, (*message, c));
        let before = self.keys;
        let mut set = |code: usize, down: bool| {
            let bit = 1 << (code % 64);
            let old = self.keys[code / 64] & bit != 0;
            if down && !old {
                self.toggled[code / 64] ^= bit;
            }
            self.keys[code / 64] = self.keys[code / 64] & !bit | if down { bit } else { 0 };
        };
        match message.message {
            WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP =>
{
                let (code, down) = (message.first as usize & 255, message.message & 1 == 0);
                // Left and right have numbers of their own. Git Bash tells AltGr from Ctrl by them.
                let right = if code == 0x10 { message.second >> 16 & 0xff == 0x36 } else { message.second >> 24 & 1 != 0 };
                match code {
                    0x10..=0x12 => {
                        let left = 0xa0 + 2 * (code - 0x10);
                        set(left + usize::from(right), down);
                        // The one for both is down as long as one of them is.
                        let other = left + usize::from(!right);
                        let held = before[other / 64] >> (other % 64) & 1 != 0;
                        set(code, down || held);
                    }
                    _ => set(code, down),
                }
            }
            // Im Rahmen: links, rechts, Mitte, jeweils drücken, loslassen und Doppelklick
            WM_NCLBUTTONDOWN..=0xa9 => {
                let at = message.message - WM_NCLBUTTONDOWN;
                set([1, 2, 4][at as usize / 3], at % 3 != 1);
            }
            WM_MOUSEMOVE..=WM_MOUSEWHEEL => {
                for (code, state) in [(1, 1), (2, 2), (4, 0x10)] {
                    set(code, message.first & state != 0);
                }
            }
            _ => {}
        }
    }
}

struct Sent {
    window: u64,
    message: u32,
    first: u64,
    second: i64,
    ansi: bool,
    result: i64,
    /// Thread, der auf das Ergebnis wartet, bei 0 keiner. Dann gehört das hier dem Empfänger.
    sender: u32,
    done: AtomicBool,
}

/// Holt alles, was im Kernel wartet. Aufrufe aus anderen Threads werden sofort bedient.
unsafe fn fetch(timeout: *const i64) {
    let (mut entry, mut timeout, nothing) = ([0u64; 6], timeout, 0i64);
    while NtUserGetMessage(&mut entry, timeout) == Status::SUCCESS {
        timeout = &nothing;
        if entry[0] == 0 && entry[1] == SENT {
            let sent = entry[2] as *mut Sent;
            let Sent { window, message, first, second, ansi, sender, .. } = *sent;
            state().queue().serving.push((sent as usize, sender));
            let result = send_from(window, message, first, second, ansi);
            let served = state().queue().serving.pop();
            match served {
                Some((_, 0)) => drop(Box::from_raw(sent)),
                Some((1.., _)) => answer(sent, result),
                _ => {}
            }
        } else if entry[..2] == [0, EVENT_LETTER.into()] {
            receive_data();
        } else if entry[..2] != [0, WAKE] {
            state().queue().raw.push_back(entry);
        }
    }
}
/// Danach gehört `sent` uns nicht mehr.
unsafe fn answer(sent: *mut Sent, result: i64) {
    let sender = (*sent).sender;
    (*sent).result = result;
    (*sent).done.store(true, Release);
    wake(sender);
}
/// Nummer im Kernel, wenn das Fenster nicht diesem Prozess gehört. Kindfenster sieht niemand von außen.
pub fn outside(window: u64) -> Option<u32> {
    let id = u32::try_from(window >> 4).ok().filter(|&id| id != 0 && window & 15 == 0)?;
    (!state().windows.contains_key(&window)).then_some(id)
}
/// COPYDATASTRUCT: ein Wert, Länge, Daten
type CopyData = [nt::Word; 3];

/// Schickt WM_COPYDATA an ein Fenster desselben Programms in einem anderen Prozess und wartet auf die Antwort.
pub unsafe fn give_data(id: u32, first: u64, data: i64, milliseconds: u32) -> Option<i64> {
    let [value, length, start] = (data as *const CopyData).read().map(client::sign);
    let mut reply = 0;
    match NyuSendData(&mut reply, id, first, value, start as *const u8, length as u32) {
        Status::INVALID_HANDLE => fail(ERROR_INVALID_WINDOW),
        status => done(status),
    };
    if reply == 0 { None } else { await_answer(reply, milliseconds) }
}
/// Wartet auf die Antwort des anderen Programms.
pub unsafe fn await_answer(reply: u64, milliseconds: u32) -> Option<i64> {
    let mut answer = 0;
    let end = now().saturating_add(milliseconds.into());
    loop {
        let left = -(end.saturating_sub(now()) as i64 * 10_000);
        let timeout = if milliseconds == u32::MAX { null() } else { &raw const left };
        match NtWaitForMultipleObjects(1, &reply, nt::window::WAIT_ANY_OR_MESSAGE, 0, timeout) {
            Status::SUCCESS => break,
            // Beim Warten bedienen wir andere, sonst könnten zwei ewig aufeinander warten.
            Status(1) => fetch(&0),
            _ => {
                NtClose(reply);
                fail(1460); // ERROR_TIMEOUT
                return None;
            }
        }
    }
    NyuReadAnswer(reply, &mut answer);
    NtClose(reply);
    Some(answer as i64)
}
unsafe fn receive_data() {
    let (mut answer, mut info) = (0, [0; 4]);
    let mut buffer: Vec<u64> = Vec::new();
    loop {
        match NyuTakeData(&mut answer, &mut info, buffer.as_mut_ptr().cast(), 8 * buffer.len() as u32) {
            Status::SUCCESS => break,
            Status::BUFFER_TOO_SMALL => buffer = alloc::vec![0; info[3].div_ceil(8) as usize],
            _ => return, // Der Absender wartet nicht mehr.
        }
    }
    let [window, first, value, length] = info;
    if window & LETTER_FILES != 0 {
        let bytes = core::slice::from_raw_parts(buffer.as_ptr().cast(), length as usize);
        let effect = files::receive((window ^ LETTER_FILES) << 4, first, value as u32, bytes);
        NyuAnswerData(answer, effect.into());
        NtClose(answer);
        return;
    }
    if window & LETTER_ASKS != 0 {
        let handle = (window ^ LETTER_ASKS) << 4;
        state().refresh(handle);
        let values = core::slice::from_raw_parts(buffer.as_ptr().cast(), length as usize / 8);
        NyuAnswerData(answer, embedded::obey(handle, first, values) as u64);
        NtClose(answer);
        return;
    }
    let data: CopyData = [value as nt::Word, length as nt::Word, if length == 0 { 0 } else { buffer.as_ptr() as nt::Word }];
    // Vielleicht hat es der Absender gerade nach vorn geholt.
    state().refresh(window << 4);
    let result = send(window << 4, WM_COPYDATA, first, &raw const data as i64);
    NyuAnswerData(answer, result as u64);
    NtClose(answer);
}
/// Nach einer Änderung an einem äußeren Fenster: Größe und Lage sofort übernehmen, nicht erst
/// mit der nächsten Nachricht. Gemeldet wird danach alles zusammen.
pub unsafe fn settle(handle: u64) {
    fetch(&0);
    loop {
        let next = {
            let mut state = state();
            let raw = &mut state.queue().raw;
            let found = raw.iter().position(|e| e[0] << 4 == handle && [EVENT_SIZE, EVENT_MOVE].contains(&(e[1] as u32)));
            found.and_then(|at| raw.remove(at))
        };
        match next {
            Some(entry) if entry[1] as u32 == EVENT_SIZE => resized(handle),
            Some(_) => {}
            None => break,
        }
    }
    state().refresh(handle);
}

/// Nach dem Wechsel nach vorn: Davon sollen die Fenster gleich erfahren und nicht erst nach dem Klick, der ihn ausgelöst hat.
pub unsafe fn activations() {
    fetch(&0);
    loop {
        let next = {
            let mut state = state();
            let raw = &mut state.queue().raw;
            raw.iter().position(|entry| entry[0] != 0 && entry[1] as u32 == EVENT_ACTIVE).and_then(|at| raw.remove(at))
        };
        let Some(entry) = next else { return };
        convert(entry);
    }
}

fn resized(handle: u64) {
    let mut state = state();
    state.refresh_and_resize(handle);
    state.invalidate_tree(handle);
}
/// Macht aus einer Meldung des Kernels Nachrichten von Windows.
unsafe fn convert(entry: [u64; 6]) {
    let [source, kind, first, second, time, place] = entry;
    let place = (place as i32, (place >> 32) as i32);
    let message = kind as u32;
    let post = |window: u64, message: u32, first: u64, second: i64| {
        state().queue().posted.push_back((Message { window: window as nt::Word, message, first: first as nt::Word, second: second as nt::SignedWord, time: time as u32, place: place.into() }, '\0'));
    };
    if source == 0 {
        let window = kind >> 32;
        let mut state = state();
        if window == 0 || state.windows.contains_key(&window) {
            let place = state.queue().last.place;
            let entry = Message { window: window as nt::Word, message, first: first as nt::Word, second: (second as i64) as nt::SignedWord, time: time as u32, place };
            state.queue().posted.push_back((entry, '\0'));
        }
        return;
    }
    let window = source << 4;
    if !state().windows.contains_key(&window) {
        return;
    }
    match message {
        EVENT_SIZE => {
            resized(window);
            position::after(window, 0, position::BY_ITSELF);
        }
        EVENT_SCALE => {
            {
                let mut state = state();
                if state.windows.get(&window).is_none_or(|found| found.is_child()) {
                    return;
                }
                state.refresh_and_resize(window);
                state.invalidate_tree(window);
            }
            image::show_icon(window);
            let [width, height] = [0, 1].map(|index| system::GetSystemMetrics(index));
            send(window, 0x7e, 32, pack(width, height)); // WM_DISPLAYCHANGE
        }
        EVENT_TINT => {
            system::forget_accent();
            state().invalidate_tree(window);
            send(window, 0x15, 0, 0); // WM_SYSCOLORCHANGE
        }
        EVENT_MOVE => {
            state().refresh(window);
            position::after(window, 0, position::BY_ITSELF);
        }
        EVENT_ACTIVE if first == 1 => {
            let focus = {
                let mut state = state();
                state.queue().active = window;
                state.refresh(window);
                state.menu_faded(window);
                state.windows.get(&window).map_or(0, |found| found.focus)
            };
            clipboard::activated();
            // Kommt es aus der Taskleiste zurück?
            position::after(window, 0, position::BY_ITSELF);
            send(window, WM_ACTIVATE, 1, 0);
            if focus != 0 && state().windows.contains_key(&focus) {
                input::SetFocus(focus);
            } else if input::GetFocus() == 0 {
                input::SetFocus(window);
            }
        }
        EVENT_ACTIVE => {
            {
                let mut state = state();
                let queue = state.queue();
                let focus = queue.focus;
                if queue.active == window {
                    queue.active = 0;
                }
                state.refresh(window);
                state.menu_faded(window);
                let inside = state.contains(window, focus);
                if let Some(found) = state.windows.get_mut(&window).filter(|_| inside) {
                    found.focus = focus;
                }
            }
            position::after(window, 0, position::BY_ITSELF);
            send(window, WM_ACTIVATE, 0, 0);
            let focus = input::GetFocus();
            if state().contains(window, focus) {
                input::SetFocus(0);
            }
        }
        EVENT_LEAST => position::tell_least(window),
        EVENT_ORPHAN => window::destroy(window),
        EVENT_UNFOCUS => input::lose_focus(),
        EVENT_LEAVE => hover(0),
        EVENT_RELEASE => {
            let old = {
                let mut state = state();
                let mine = state.contains(window, state.capture);
                if mine { core::mem::take(&mut state.capture) } else { 0 }
            };
            if old != 0 {
                send(old, 0x215, 0, 0); // WM_CAPTURECHANGED
                post(old, 0, 0, 0); // weckt, wer mit der Maus wartet
            }
        }
        WM_CLOSE if first != 0 => end::ask(first),
        // WM_SETTINGCHANGE: Arbeitsfläche oder Hintergrundbild
        WM_TIMECHANGE | 0x1a => {
            // Hell oder dunkel: Darauf hören Browser und viele andere Programme.
            let name: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();
            let told = message == 0x1a && first == nt::option::SHADE_TOLD;
            send(window, message, if told { 0 } else { first }, if told { name.as_ptr() as i64 } else { 0 });
        }
        WM_CLOSE => post(window, WM_SYSCOMMAND, SC_CLOSE, pack(place.0, place.1)),
        WM_KEYDOWN..=WM_SYSKEYUP => {
            if matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN) {
                menu::key_pressed(first);
            }
            let target = {
                let mut state = state();
                let queue = state.queue();
                if queue.focus != 0 { queue.focus } else { window }
            };
            post(target, message, first, second as u32 as i64);
            // Die Eingabetaste schreibt bei Windows 13, nicht 10.
            let c = char::from_u32((kind >> 32) as u32).unwrap_or('\0');
            if let Some(entry) = state().queue().posted.back_mut() {
                entry.1 = if c == '\n' { '\r' } else { c };
            }
        }
        WM_MOUSEWHEEL => {
            let focus = input::GetFocus();
            post(if focus != 0 { focus } else { window }, message, first, pack(place.0, place.1));
        }
        // Für die Einstellungen, geht immer an das Fenster selbst.
        nt::shortcut::WM_SHORTCUT => post(window, message, first, 0),
        WM_MOUSEMOVE.. => {
            let (target, point, captured) = {
                let state = state();
                let captured = state.capture != 0 && state.windows.contains_key(&state.capture);
                let target = if captured { state.capture } else { state.under(window, place) };
                let corner = state.on_screen(target).unwrap_or((0, 0));
                (target, (place.0 - corner.0, place.1 - corner.1), captured)
            };
            hover(target);
            if let Some(hovers) = &mut state().queue().hovers {
                hovers.moved(place);
            }
            if !captured {
                let screen = pack(place.0, place.1);
                let hit = send(target, WM_NCHITTEST, 0, screen);
                marks::over_zoom(target, hit == 9 && message == WM_MOUSEMOVE);
                // Links, rechts, Mitte und die an der Seite
                if [0x201, 0x204, 0x207, 0x20b].contains(&message) && (!window::click_activates(window, target, hit, message) || !state().windows.contains_key(&target)) {
                    return;
                }
                send(target, WM_SETCURSOR, target, hit & 0xffff | i64::from(message) << 16);
                if hit != frame::HIT_CLIENT {
                    // Der Rahmen hat eigene Nachrichten mit Stellen auf dem Bildschirm.
                    let twice = [0x201, 0x204, 0x207].contains(&message) && {
                        let entry = Message { window: target as nt::Word, message, first: (hit as u64) as nt::Word, second: screen as nt::SignedWord, time: time as u32, place: place.into() };
                        state().double_click(entry)
                    };
                    return post(target, message - WM_MOUSEMOVE + WM_NCMOUSEMOVE + if twice { 2 } else { 0 }, hit as u64, screen);
                }
                frame::set_hot(target, 0);
            }
            let mut entry = Message { window: target as nt::Word, message, first: first as nt::Word, second: pack(point.0, point.1) as nt::SignedWord, time: time as u32,
                place: place.into() };
            let mut state = state();
            if [0x201, 0x204, 0x207].contains(&message) {
                let twice = state.double_click(entry);
                let wants = state.windows.get(&target).is_some_and(|w| w.class.style & class::DOUBLE_CLICKS != 0);
                if twice && wants {
                    entry.message += 2;
                }
            }
            state.queue().posted.push_back((entry, '\0'));
        }
        _ => {}
    }
}
impl State {
    /// Ist das der zweite Klick kurz nach dem ersten?
    fn double_click(&mut self, entry: Message) -> bool {
        let click = &mut self.queue().click;
        let near = (click.place.x - entry.place.x).abs() <= 4 && (click.place.y - entry.place.y).abs() <= 4;
        let quick = entry.time.wrapping_sub(click.time) <= system::DOUBLE_CLICK;
        let twice = click.window == entry.window && click.message == entry.message && near && quick;
        // Ein dritter Klick zählt wieder als erster.
        *click = if twice { Message::default() } else { entry };
        twice
    }
    /// Innerstes Fenster an einer Stelle des Bildschirms, das Mausmeldungen annimmt
    fn under(&self, root: u64, place: (i32, i32)) -> u64 {
        let (mut found, mut corner) = (root, self.on_screen(root).unwrap_or((0, 0)));
        'down: loop {
            let point = (place.0 - corner.0, place.1 - corner.1);
            for child in &self.windows[&found].children {
                let Some(window) = self.windows.get(child) else { continue };
                if window.has(WS_VISIBLE) && window.frame.contains(point.0, point.1)
                    && !window.has(window::WS_DISABLED) && !button::ignores_mouse(window) {
                    corner = (corner.0 + window.client.left, corner.1 + window.client.top);
                    found = *child;
                    continue 'down;
                }
            }
            return found;
        }
    }
}
/// Die Maus ist jetzt über diesem Fenster, 0 = über keinem.
unsafe fn hover(window: u64) {
    let old = state().queue().hover;
    if old != window {
        frame::set_hot(old, 0);
    }
    let left = {
        let mut state = state();
        let queue = state.queue();
        queue.hover = window;
        queue.hovers = queue.hovers.filter(|hovers| hovers.window == window);
        let tracked = state.windows.get_mut(&old).filter(|_| old != window)
            .is_some_and(|window| core::mem::take(&mut window.track));
        tracked.then_some(old)
    };
    if let Some(window) = left {
        send(window, WM_MOUSELEAVE, 0, 0);
    }
}

pub struct Filter {
    pub window: u64,
    pub from: u32,
    pub to: u32,
}
impl Filter {
    fn takes(&self, state: &State, message: &Message) -> bool {
        let window = match self.window {
            0 => true,
            u64::MAX => message.window == 0,
            window => state.contains(window, client::sign(message.window)),
        };
        window && ((self.from, self.to) == (0, 0) || (self.from..=self.to).contains(&message.message))
    }
}

/// Nächste Nachricht. Ist keine da, kommt die Zeit, zu der ein Timer abläuft.
pub unsafe fn next(filter: &Filter, remove: bool) -> Result<Message, u64> {
    let is_input = |entry: &[u64; 6]| entry[0] != 0 && matches!(entry[1] as u32, WM_KEYDOWN..=WM_SYSKEYUP | WM_MOUSEMOVE..=WM_MOUSEWHEEL);
    loop {
        fetch(&0);
        loop {
            let entry = state().queue().raw.pop_front_if(|entry| !is_input(entry));
            match entry {
                Some(entry) => convert(entry),
                None => break,
            }
        }
        let mut guard = state();
        let state = &mut *guard;
        // Wer einen DC behält, statt ihn zurückzugeben, soll trotzdem etwas sehen.
        paint::collect_open(state);
        let posted = core::mem::take(&mut state.queue().posted);
        let found = posted.iter().position(|entry| filter.takes(state, &entry.0));
        let queue = state.queue();
        queue.posted = posted;
        if let Some(at) = found {
            let (message, c) = queue.posted[at];
            if remove {
                queue.posted.remove(at);
                queue.note(&message, c);
            }
            return Ok(message);
        }
        if let Some(entry) = queue.raw.pop_front() {
            drop(guard);
            convert(entry);
            continue;
        }
        if let Some(code) = state.queue().quit {
            if remove {
                state.queue().quit = None;
            }
            return Ok(Message { message: WM_QUIT, first: (code as u64) as nt::Word, time: now() as u32, ..Message::default() });
        }
        let last = state.queue().last;
        let make = |window, message, first, second| Message { window, message, first, second, time: now() as u32,
            place: last.place };
        let window = state.to_paint();
        if let Some(window) = window.filter(|window| state.windows[window].frame_dirty) {
            drop(guard);
            paint::paint_frame(window);
            continue;
        }
        if let Some(window) = window {
            let message = make(window as nt::Word, WM_PAINT, 0, 0);
            if filter.takes(state, &message) {
                return Ok(message);
            }
        }
        paint::flush(state);
        let time = now();
        let (mut deadline, mut blink) = (u64::MAX, false);
        for i in 0..state.queue().timers.len() {
            let timer = state.queue().timers[i];
            if timer.number == input::BLINK {
                if timer.next <= time {
                    state.queue().timers[i].next = time + timer.period;
                    blink = true;
                }
                deadline = deadline.min(state.queue().timers[i].next);
                continue;
            }
            let message = make(timer.window as nt::Word, WM_TIMER, timer.number as nt::Word, (timer.work as i64) as nt::SignedWord);
            if !filter.takes(state, &message) {
                continue;
            }
            if timer.next <= time {
                if remove {
                    // Verpasste Male werden nicht nachgeholt.
                    let mut timer = state.queue().timers.remove(i);
                    timer.next = time + timer.period;
                    state.queue().timers.push(timer); // hinten anstellen, damit jeder drankommt
                }
                return Ok(message);
            }
            deadline = deadline.min(timer.next);
        }
        if let Some(hovers) = state.queue().hovers {
            let (keys, corner) = (state.queue().keys, state.on_screen(hovers.window).unwrap_or((0, 0)));
            let (first, second) = hovers.message(&keys, corner);
            let message = make(hovers.window as nt::Word, WM_MOUSEHOVER, first as nt::Word, second as nt::SignedWord);
            if filter.takes(state, &message) {
                if hovers.next <= time {
                    if remove {
                        state.queue().hovers = None;
                    }
                    return Ok(message);
                }
                deadline = deadline.min(hovers.next);
            }
        }
        if !blink {
            return Err(deadline);
        }
        input::blink(state);
    }
}

/// Was gerade wartet, in den Bits von `GetQueueStatus`, und wann der nächste Timer abläuft.
pub unsafe fn waiting() -> (u32, u64) {
    const KEY: u32 = 1;
    const MOVE: u32 = 2;
    const BUTTON: u32 = 4;
    const POSTED: u32 = 0x108; // QS_POSTMESSAGE und QS_ALLPOSTMESSAGE
    const TIMER: u32 = 0x10;
    const PAINT: u32 = 0x20;
    const HOTKEY: u32 = 0x80;
    // Holt ab, was der Kernel hat, und zeichnet, was dabei fällig ist.
    let mut deadline = match next(&Filter { window: 0, from: 0, to: 0 }, false) {
        Ok(_) => u64::MAX,
        Err(deadline) => return (0, deadline),
    };
    let kind = |message: u32| match message {
        WM_KEYDOWN..=WM_SYSKEYUP => KEY,
        WM_MOUSEMOVE => MOVE,
        WM_LBUTTONDOWN..=0x20e => BUTTON,
        0x312 => HOTKEY,
        _ => POSTED,
    };
    let mut state = state();
    let mut bits = if state.to_paint().is_some() { PAINT } else { 0 };
    let queue = state.queue();
    bits |= queue.raw.iter().map(|entry| kind(entry[1] as u32)).chain(queue.posted.iter().map(|entry| kind(entry.0.message))).fold(0, |all, bit| all | bit);
    if queue.quit.is_some() {
        bits |= POSTED;
    }
    let time = now();
    for timer in &queue.timers {
        match timer.next <= time {
            true if timer.number == input::BLINK => {}
            true => bits |= TIMER,
            false => deadline = deadline.min(timer.next),
        }
    }
    if let Some(hovers) = queue.hovers {
        if hovers.next <= time { bits |= POSTED } else { deadline = deadline.min(hovers.next) }
    }
    (bits, deadline)
}

/// Wie `next`, aber Hooks dürfen mitreden.
unsafe fn next_shown(filter: &Filter, remove: bool) -> Result<Message, u64> {
    loop {
        let mut message = next(filter, remove)?;
        if hook::show(&mut message, remove) {
            return Ok(message);
        }
        if !remove {
            next(filter, true)?;
        }
    }
}
unsafe fn get(target: *mut Message, filter: Filter) -> i32 {
    if !matches!(filter.window, 0 | u64::MAX) && !state().windows.contains_key(&filter.window) {
        fail(ERROR_INVALID_WINDOW);
        return -1;
    }
    loop {
        match next_shown(&filter, true) {
            Ok(message) => {
                target.write(message);
                return i32::from(message.message != WM_QUIT);
            }
            Err(u64::MAX) => fetch(null()),
            Err(deadline) => fetch(&-(deadline.saturating_sub(now()).clamp(1, 1 << 40) as i64 * 10_000)),
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetMessageW(target: *mut Message, window: u64, from: u32, to: u32) -> i32 {
    get(target, Filter { window, from, to })
}
#[bridge::export]
pub unsafe extern "system" fn GetMessageA(target: *mut Message, window: u64, from: u32, to: u32) -> i32 {
    get(target, Filter { window, from, to })
}
#[bridge::export]
pub unsafe extern "system" fn PeekMessageW(target: *mut Message, window: u64, from: u32, to: u32, flags: u32) -> i32 {
    next_shown(&Filter { window, from, to }, flags & 1 != 0).map_or(0, |message| {
        target.write(message);
        1
    })
}
#[bridge::export]
pub unsafe extern "system" fn PeekMessageA(target: *mut Message, window: u64, from: u32, to: u32, flags: u32) -> i32 {
    PeekMessageW(target, window, from, to, flags)
}
/// Was eine eigene Nachrichtenschleife mit einer Nachricht tut
pub enum Next {
    /// Schon erledigt
    Taken,
    /// Ganz normal verteilen
    Pass,
    End,
}
/// Schleife in der Schleife, etwa solange ein Menü offen ist
pub unsafe fn modal(mut work: impl FnMut(&Message) -> Next) {
    let mut message = Message::default();
    loop {
        if get(&mut message, Filter { window: 0, from: 0, to: 0 }) <= 0 {
            PostQuitMessage(message.first as i32); // Das gehört der Schleife außen.
            return;
        }
        match work(&message) {
            Next::Taken => {}
            Next::Pass => {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            Next::End => return,
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn WaitMessage() -> i32 {
    let any = Filter { window: 0, from: 0, to: 0 };
    while let Err(deadline) = next(&any, false) {
        match deadline {
            u64::MAX => fetch(null()),
            _ => fetch(&-(deadline.saturating_sub(now()).clamp(1, 1 << 40) as i64 * 10_000)),
        }
    }
    1
}
#[bridge::export]
pub extern "system" fn PostQuitMessage(code: i32) {
    state().queue().quit = Some(code);
}
#[bridge::export]
pub extern "system" fn GetMessageTime() -> i32 {
    state().queue().last.time as i32
}
#[bridge::export]
pub extern "system" fn GetMessagePos() -> u32 {
    let place = state().queue().last.place;
    pack(place.x, place.y) as u32
}
#[bridge::export]
pub extern "system" fn GetMessageExtraInfo() -> i64 {
    0
}

/// Macht aus einem Tastendruck das Zeichen. Es kommt vor allem anderen, was schon wartet.
#[bridge::export]
pub unsafe extern "system" fn TranslateMessage(message: *const Message) -> i32 {
    let message = message.read();
    if !(WM_KEYDOWN..=WM_SYSKEYUP).contains(&message.message) {
        return 0;
    }
    let mut state = state();
    let ansi = state.windows.get(&client::sign(message.window)).is_some_and(|window| window.ansi);
    let queue = state.queue();
    let (key, c) = queue.typed;
    if key != message || c == '\0' {
        return 1;
    }
    queue.typed.1 = '\0';
    let (kind, c) = match nt::keyboard::alone(c) {
        Some(c) => (WM_DEADCHAR, c),
        None => (if message.message == WM_SYSKEYDOWN { WM_SYSCHAR } else { WM_CHAR }, c),
    };
    let units: Vec<u16> = if ansi {
        utf8(core::iter::once(c)).map(u16::from).collect()
    } else {
        utf16(core::iter::once(c)).collect()
    };
    for unit in units.into_iter().rev() {
        queue.posted.push_front((Message { message: kind, first: unit.into(), ..message }, '\0'));
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn DispatchMessageW(message: *const Message) -> i64 {
    let Message { window, message, first, second, .. } = message.read();
    if message == WM_TIMER && second != 0 {
        let work = core::mem::transmute::<usize, unsafe extern "system" fn(nt::Word, u32, nt::Word, u32)>(second as usize);
        work(window, message, first, now() as u32);
        return 0;
    }
    if window == 0 { 0 } else { deliver(client::sign(window), message, client::sign(first), i64::from(second), false, false) }
}
#[bridge::export]
pub unsafe extern "system" fn DispatchMessageA(message: *const Message) -> i64 {
    DispatchMessageW(message)
}

pub fn wake(id: u32) -> bool {
    unsafe { NtUserPostThreadMessage(id, WAKE, 0, 0) == Status::SUCCESS }
}
pub fn post(window: u64, message: u32, first: u64, second: i64) -> i32 {
    let mut state = state();
    let id = match state.windows.get(&window) {
        Some(window) => window.thread,
        None if window == 0 => thread(),
        None => return fail(ERROR_INVALID_WINDOW),
    };
    if id != thread() {
        drop(state);
        return done(unsafe { NtUserPostThreadMessage(id, u64::from(message) | window << 32, first, second as u64) });
    }
    let queue = state.queue();
    if queue.posted.len() >= 10_000 {
        return fail(1816);
    }
    let place = queue.last.place;
    queue.posted.push_back((Message { window: window as nt::Word, message, first: first as nt::Word, second: second as nt::SignedWord, time: now() as u32, place }, '\0'));
    1
}
#[bridge::export]
pub extern "system" fn PostMessageW(window: u64, message: u32, first: u64, second: i64) -> i32 {
    post(window, message, first, second)
}
#[bridge::export]
pub extern "system" fn PostMessageA(window: u64, message: u32, first: u64, second: i64) -> i32 {
    post(window, message, first, second)
}
#[bridge::export]
pub unsafe extern "system" fn PostThreadMessageW(thread: u32, message: u32, first: u64, second: i64) -> i32 {
    done(NtUserPostThreadMessage(thread, message.into(), first, second as u64))
}
#[bridge::export]
pub unsafe extern "system" fn PostThreadMessageA(thread: u32, message: u32, first: u64, second: i64) -> i32 {
    PostThreadMessageW(thread, message, first, second)
}

/// Reiht einen Klick neu ein, der eine Schleife beendet hat und noch einem Fenster gilt.
pub fn again(window: u64, message: &Message) {
    let mut state = state();
    let place = message.place;
    let on = |window: &Window| window.kernel != 0 && window.has(WS_VISIBLE) && window.surface.contains(place.x, place.y);
    // Zuerst das eigene, sonst irgendeines dieses Programms
    let own = state.root(window).map(|(root, _)| root).filter(|root| on(&state.windows[root]));
    let Some(root) = own.or_else(|| state.windows.iter().find(|(_, window)| on(window)).map(|(&root, _)| root)) else { return };
    let kind = if message.message == WM_LBUTTONDBLCLK { WM_LBUTTONDOWN } else { message.message };
    let place = u64::from(place.x as u32) | u64::from(place.y as u32) << 32;
    state.queue().raw.push_front([root >> 4, kind.into(), client::sign(message.first), 0, message.time.into(), place]);
}

/// Schickt eine Nachricht und wartet auf das Ergebnis. Texte sind UTF-16.
pub unsafe fn send(window: u64, message: u32, first: u64, second: i64) -> i64 {
    send_from(window, message, first, second, false)
}
/// `ansi`: Texte in den Parametern sind UTF-8.
pub unsafe fn send_from(window: u64, message: u32, first: u64, second: i64, ansi: bool) -> i64 {
    deliver(window, message, first, second, ansi, true)
}
/// `sent`: Geschickt und nicht aus der Warteschlange, nur das sehen Hooks.
unsafe fn deliver(window: u64, message: u32, first: u64, second: i64, ansi: bool, sent: bool) -> i64 {
    let found = state().windows.get(&window).map(|window| (window.thread, window.proc, window.ansi));
    let Some((owner, proc, wants)) = found else {
        return match outside(window).filter(|_| message == WM_COPYDATA) {
            Some(id) => give_data(id, first, second, u32::MAX).unwrap_or(0),
            None => fail(ERROR_INVALID_WINDOW).into(),
        };
    };
    if owner == thread() {
        return convert_text(window, message, first, second, ansi, wants, |first, second| {
            let work = || i64::from(proc(window as nt::Word, message, first as nt::Word, second as nt::SignedWord));
            if sent { hook::around(window, message, first, second, work) } else { work() }
        });
    }
    let mut sent = Sent { window, message, first, second, ansi, result: 0, sender: thread(), done: AtomicBool::new(false) };
    if NtUserPostThreadMessage(owner, SENT, &raw mut sent as u64, 0) != Status::SUCCESS {
        return fail(ERROR_INVALID_WINDOW).into();
    }
    // Beim Warten bedienen wir andere, sonst könnten zwei Threads ewig aufeinander warten.
    let sent = &raw mut sent;
    while !(*sent).done.load(Acquire) {
        fetch(&-1_000_000);
        if !(*sent).done.load(Acquire) && !wake(owner) {
            break; // Der andere Thread ist zu Ende.
        }
    }
    (*sent).result
}
#[bridge::export]
pub unsafe extern "system" fn SendMessageW(window: u64, message: u32, first: u64, second: i64) -> i64 {
    send_from(window, message, first, second, false)
}
#[bridge::export]
pub unsafe extern "system" fn SendMessageA(window: u64, message: u32, first: u64, second: i64) -> i64 {
    send_from(window, message, first, second, true)
}
#[bridge::export]
pub extern "system" fn InSendMessage() -> i32 {
    (!state().queue().serving.is_empty()).into()
}
/// ISMEX_…: 1 geschickt, 2 ohne dass jemand wartet, 8 schon beantwortet
#[bridge::export]
pub extern "system" fn InSendMessageEx(_: u64) -> u32 {
    match state().queue().serving.last() {
        None => 0,
        Some((_, 0)) => 2,
        Some((0, _)) => 1 | 8,
        Some(_) => 1,
    }
}
/// Antwortet schon jetzt, der andere Thread macht weiter.
#[bridge::export]
pub unsafe extern "system" fn ReplyMessage(result: i64) -> i32 {
    let sent = match state().queue().serving.last_mut() {
        Some((sent, 1..)) => core::mem::take(sent),
        _ => 0,
    };
    if sent == 0 {
        return 0;
    }
    answer(sent as *mut Sent, result);
    1
}
/// Schickt eine Nachricht, wartet aber nur im eigenen Thread auf das Ergebnis.
unsafe fn notify(window: u64, message: u32, first: u64, second: i64, ansi: bool) -> i32 {
    let Some(owner) = state().windows.get(&window).map(|window| window.thread) else { return fail(ERROR_INVALID_WINDOW) };
    if owner == thread() {
        send_from(window, message, first, second, ansi);
        return 1;
    }
    let sent = Box::into_raw(Box::new(Sent { window, message, first, second, ansi, result: 0, sender: 0, done: AtomicBool::new(false) }));
    let status = NtUserPostThreadMessage(owner, SENT, sent as u64, 0);
    if status != Status::SUCCESS {
        drop(Box::from_raw(sent));
    }
    done(status)
}
#[bridge::export]
pub unsafe extern "system" fn SendNotifyMessageW(window: u64, message: u32, first: u64, second: i64) -> i32 {
    notify(window, message, first, second, false)
}
#[bridge::export]
pub unsafe extern "system" fn SendNotifyMessageA(window: u64, message: u32, first: u64, second: i64) -> i32 {
    notify(window, message, first, second, true)
}

/// Ruft `work` auf und übersetzt vorher und nachher Texte, wenn beide Seiten verschiedene
/// Zeichen benutzen.
pub unsafe fn convert_text(window: u64, message: u32, first: u64, second: i64, from: bool, to: bool, work: impl Fn(u64, i64) -> i64)
    -> i64 {
    if from == to || second == 0 && message != WM_GETTEXTLENGTH {
        return work(first, second);
    }
    match text_in(window, message) {
        Some(false) if from => return work(first, zero(wide(second as *const u8)).as_ptr() as i64),
        Some(false) => return work(first, zero_bytes(slice(second as *const u16)).as_ptr() as i64),
        // Der Platz reicht laut Doku für die Länge, die das Fenster vorher nennt.
        Some(true) if from => {
            let length = send(window, message + if message == 0x148 { 1 } else { 0x18a - 0x189 }, first, 0);
            if length < 0 {
                return length;
            }
            let mut text = alloc::vec![0u16; length as usize + 1];
            work(first, text.as_mut_ptr() as i64);
            let text = narrow(slice(text.as_ptr()));
            return give(&text, second as *mut u8, text.len() + 1) as i64;
        }
        _ => {}
    }
    match message {
        WM_SETTEXT | EM_REPLACESEL if from => {
            let text = zero(wide(second as *const u8));
            work(first, text.as_ptr() as i64)
        }
        WM_SETTEXT | EM_REPLACESEL => {
            let text = zero_bytes(slice(second as *const u16));
            work(first, text.as_ptr() as i64)
        }
        WM_GETTEXT if from => {
            let mut text = alloc::vec![0u16; first.min(1 << 24) as usize + 1];
            work(text.len() as u64, text.as_mut_ptr() as i64);
            give(&narrow(slice(text.as_ptr())), second as *mut u8, first as usize) as i64
        }
        WM_GETTEXT => {
            let mut text = alloc::vec![0u8; 3 * first.min(1 << 24) as usize + 1];
            work(text.len() as u64, text.as_mut_ptr() as i64);
            give(&wide(text.as_ptr()), second as *mut u16, first as usize) as i64
        }
        // Mehr als nötig ist hier erlaubt, weniger nicht.
        WM_GETTEXTLENGTH if from => work(first, second) * 3,
        WM_CREATE | WM_NCCREATE if !from => {
            let create = &*(second as *const Create<u16>);
            let (name, class) = (zero_bytes(slice(create.name)), zero_bytes(slice(create.class)));
            let create = create.with(name.as_ptr(), class.as_ptr());
            work(first, &raw const create as i64)
        }
        WM_CREATE | WM_NCCREATE => {
            let create = &*(second as *const Create<u8>);
            let (name, class) = (zero(wide(create.name)), zero(wide(create.class)));
            let create = create.with(name.as_ptr(), class.as_ptr());
            work(first, &raw const create as i64)
        }
        _ => work(first, second),
    }
}
/// Enthält die Nachricht an eine Liste oder ein Auswahlfeld einen Text? `true`: Das Fenster schreibt ihn.
fn text_in(window: u64, message: u32) -> Option<bool> {
    let state = state();
    let found = state.windows.get(&window)?;
    let (list, combo) = (found.list.is_some(), found.combo.is_some());
    match message {
        0x180 | 0x181 | 0x18c | 0x18f | 0x1a2 if list && list::has_strings(found.style) => Some(false),
        0x143 | 0x14a | 0x14c | 0x14d | 0x158 if combo && combo::has_strings(found.style) => Some(false),
        0x189 if list && list::has_strings(found.style) => Some(true),
        0x148 if combo && combo::has_strings(found.style) => Some(true),
        _ => None,
    }
}
fn zero_bytes(text: &[u16]) -> Vec<u8> {
    let mut text = narrow(text);
    text.push(0);
    text
}

unsafe fn call(proc: Proc, window: u64, message: u32, first: u64, second: i64, ansi: bool) -> i64 {
    let wants = state().classes.iter().find(|class| class.proc as usize == proc as usize)
        .map_or(ansi, |class| class.ansi);
    convert_text(window, message, first, second, ansi, wants, |first, second| i64::from(proc(window as nt::Word, message, first as nt::Word, second as nt::SignedWord)))
}
#[bridge::export]
pub unsafe extern "system" fn CallWindowProcW(proc: Proc, window: u64, message: u32, first: u64, second: i64) -> i64 {
    call(proc, window, message, first, second, false)
}
#[bridge::export]
pub unsafe extern "system" fn CallWindowProcA(proc: Proc, window: u64, message: u32, first: u64, second: i64) -> i64 {
    call(proc, window, message, first, second, true)
}

#[bridge::export]
pub unsafe extern "system" fn DefWindowProcA(window: u64, message: u32, first: u64, second: i64) -> i64 {
    convert_text(window, message, first, second, true, false, |first, second| DefWindowProcW(window, message, first, second))
}
#[bridge::export]
pub unsafe extern "system" fn DefWindowProcW(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        WM_NCCREATE => return 1,
        // WM_QUERYENDSESSION
        0x11 => {
            end::unknown();
            return 1;
        }
        WM_SETTEXT => {
            let text = if second == 0 { Vec::new() } else { slice(second as *const u16).to_vec() };
            window::set_text(handle, text);
            return 1;
        }
        WM_GETTEXTLENGTH => return state().windows.get(&handle).map_or(0, |window| window.text.len() as i64),
        WM_GETTEXT => {
            let text = state().windows.get(&handle).map_or(Vec::new(), |window| window.text.clone());
            return give(&text, second as *mut u16, first as usize) as i64;
        }
        WM_CLOSE => {
            window::DestroyWindow(handle);
        }
        // Erst darf das umgebende Fenster entscheiden, sonst kommt es nach vorn (MA_ACTIVATE).
        WM_MOUSEACTIVATE => {
            let parent = state().windows.get(&handle).filter(|window| window.is_child()).map(|window| window.parent);
            let answer = parent.map_or(0, |parent| send(parent, message, first, second));
            return if answer != 0 { answer } else { 1 };
        }
        WM_PAINT => {
            let mut paint = paint::Paint::default();
            paint::BeginPaint(handle, &mut paint);
            paint::EndPaint(handle, &paint);
        }
        WM_NCHITTEST => {
            let (x, y) = unpack(second);
            return frame::hit(handle, x, y);
        }
        WM_NCPAINT => frame::paint(handle),
        WM_NCMOUSEMOVE => {
            frame::set_hot(handle, first as i64);
            menu::hover_bar(handle, first as i64, unpack(second));
        }
        WM_WINDOWPOSCHANGING => position::limit(handle, second as *mut position::Place),
        WM_WINDOWPOSCHANGED => position::spread(handle, second as *const position::Place),
        WM_NCCALCSIZE => frame::calculate(handle, second as *mut Rect),
        WM_NCLBUTTONDOWN | WM_NCLBUTTONUP | WM_NCLBUTTONDBLCLK => {
            let (x, y) = unpack(second);
            if !frame::own_part(handle, message, first as i64) && message != WM_NCLBUTTONUP {
                frame::press(handle, first as i64, x, y);
            }
        }
        WM_SYSKEYDOWN | WM_SYSKEYUP | WM_SYSCHAR | WM_KEYDOWN | WM_KEYUP => menu::system_key(handle, message, first, second),
        0x7f => return state().windows.get(&handle).map_or(0, |w| w.icons[usize::from(first == 1)] as i64), // WM_GETICON
        0x80 => {
            let place = usize::from(first == 1);
            let old = state().windows.get_mut(&handle)
                .map_or(0, |w| core::mem::replace(&mut w.icons[place], second as u64) as i64); // WM_SETICON
            image::show_icon(handle);
            return old;
        }
        // WM_SETREDRAW: Ein unsichtbares Fenster zeichnet niemand.
        0xb => {
            if let Some(window) = state().windows.get_mut(&handle) {
                window.style = window.style & !WS_VISIBLE | if first != 0 { WS_VISIBLE } else { 0 };
            }
        }
        // WM_PRINT: nur Hintergrund und Inhalt, Rahmen und Kinder zeichnen wir so nicht
        0x317 => {
            const IF_VISIBLE: i64 = 1;
            const CLIENT: i64 = 4;
            const ERASE: i64 = 8;
            if second & IF_VISIBLE != 0 && !state().is_visible(handle) {
                return 0;
            }
            if second & ERASE != 0 {
                send(handle, WM_ERASEBKGND, first, 0);
            }
            if second & CLIENT != 0 {
                send(handle, 0x318, first, second);
            }
        }
        0x318 => paint::print(handle, first),
        WM_ERASEBKGND => {
            let (brush, size) = match state().windows.get(&handle) {
                Some(window) => (window.class.background, window.size()),
                None => return 0,
            };
            return draw::FillRect(first, &size, brush).min((brush != 0).into()).into();
        }
        WM_SYSCOMMAND => match first & 0xfff0 {
            SC_CLOSE => {
                send(handle, WM_CLOSE, 0, 0);
            }
            0xf020 => {
                window::ShowWindow(handle, 6);
            }
            0xf030 => {
                window::ShowWindow(handle, 3);
            }
            0xf120 => {
                window::ShowWindow(handle, 9);
            }
            0xf000 | 0xf010 => frame::drag(handle, first),
            0xf100 => menu::track_bar(handle, None, char::from_u32(second as u32).filter(|&c| c != '\0')),
            _ => {}
        },
        WM_SETCURSOR => {
            let (parent, cursor) = match state().windows.get(&handle) {
                Some(window) => (if window.is_child() { window.parent } else { 0 }, window.class.cursor),
                None => return 0,
            };
            // Das umgebende Fenster darf zuerst.
            if parent != 0 && send(parent, message, first, second) != 0 {
                return 1;
            }
            if let Some(edge) = frame::cursor((second & 0xffff) as i16 as i64) {
                input::SetCursor(input::LoadCursorW(0, edge));
                return 1;
            }
            if cursor != 0 && handle == first {
                input::SetCursor(cursor);
                return 1;
            }
        }
        WM_CTLCOLOREDIT..=WM_CTLCOLORSTATIC => return draw::control_colors(handle, message, first, second as u64) as i64,
        WM_MOUSEWHEEL => {
            let parent = window::GetAncestor(handle, 1);
            if parent != 0 {
                return send(parent, message, first, second);
            }
        }
        0x205 => {
            let mut place = Point::from(unpack(second));
            input::ClientToScreen(handle, &mut place);
            send(handle, 0x7b, handle, pack(place.x, place.y)); // WM_CONTEXTMENU
        }
        0x7b => {
            let parent = window::GetAncestor(handle, 1);
            if parent != 0 {
                return send(parent, message, first, second);
            }
        }
        _ => {}
    }
    0
}
