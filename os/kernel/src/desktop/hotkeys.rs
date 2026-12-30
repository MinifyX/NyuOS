// SPDX-License-Identifier: GPL-2.0-or-later
//! Tasten, die ein Programm auch hört, wenn ein anderes vorn ist (`RegisterHotKey`). Es erfährt nur von genau dieser Kombination.
//!
//! Damit niemand auf diesem Weg mitliest, geht das nicht mit Tasten, mit denen man schreibt. Windows erlaubt sie. Auf dem Sperrbild und bei
//! der Frage nach Administratorrechten erfährt kein Programm etwas, und was das System selbst braucht, bekommt keines.
use super::*;
use nt::{shortcut::{Keys, ALT, CONTROL, HOTKEY_GONE, HOTKEY_ONCE, SHIFT, START}, window::WM_HOTKEY};

/// Die Taste „Wiedergabe/Pause“
pub const MEDIA: u8 = 0xb3;
/// So viele darf ein Programm haben, und so viele gibt es zusammen.
const MOST: usize = 128;
const MOST_ALL: usize = 1024;

pub struct HotKey {
    owner: Owner,
    /// 0: Der Thread selbst bekommt die Nachricht.
    window: u32,
    /// Vom Programm gewählt
    number: u32,
    keys: Keys,
    /// Gehalten meldet sie sich nicht noch einmal.
    once: bool,
}
impl HotKey {
    pub fn is_for(&self, window: u32) -> bool {
        self.window == window
    }
}
fn is_allowed(keys: Keys) -> bool {
    // F1 bis F24, Pause, Drucken, Rollen und die Tasten für Browser und Musik schreiben nichts.
    keys.held & (START | CONTROL | ALT) != 0 || matches!(keys.code, 0x70..=0x87 | 0x13 | 0x2c | 0x91 | 0xa6..=0xb7)
}

/// `keys` wie `Keys::number`, dazu `HOTKEY_ONCE`, oder `HOTKEY_GONE` zum Abmelden
pub fn change(owner: Owner, window: u32, number: u32, keys: u32) -> Result<(), Status> {
    with(|desktop| {
        if window != 0 && !desktop.find(window).and_then(|one| one.owner.as_ref()).is_some_and(|one| one.thread == owner.thread) {
            return Err(Status::INVALID_HANDLE);
        }
        if keys == HOTKEY_GONE {
            let before = desktop.hotkeys.len();
            desktop.hotkeys.retain(|one| (one.owner.thread, one.window, one.number) != (owner.thread, window, number));
            return if desktop.hotkeys.len() < before { Ok(()) } else { Err(Status::NOT_FOUND) };
        }
        let (once, keys) = (keys & HOTKEY_ONCE != 0, keys & !HOTKEY_ONCE);
        let wanted = Keys { held: (keys >> 8) as u8, code: keys as u8 };
        // Die Umschalttasten selbst gehen nicht.
        if keys >> 12 != 0 || matches!(wanted.code, 0 | 0x10..=0x12 | 0x5b | 0x5c | 0xa0..=0xa5) {
            return Err(Status::INVALID_PARAMETER);
        }
        if !is_allowed(wanted) {
            return Err(Status::ACCESS_DENIED);
        }
        let taken = desktop.hotkeys.iter().any(|one| one.keys == wanted && one.owner.program.seat == owner.program.seat);
        if taken || shortcuts::is_taken(wanted) {
            return Err(Status::OBJECT_NAME_COLLISION);
        }
        let own = desktop.hotkeys.iter().filter(|one| one.owner.process == owner.process).count();
        if own >= MOST || desktop.hotkeys.len() >= MOST_ALL || desktop.hotkeys.try_reserve(1).is_err() {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        desktop.hotkeys.push(HotKey { owner, window, number, keys: wanted, once });
        Ok(())
    }).ok_or(Status::NOT_SUPPORTED)?
}
pub fn thread_gone(thread: u32) {
    if let Some(desktop) = DESKTOP.lock().as_mut() {
        desktop.hotkeys.retain(|one| one.owner.thread != thread);
    }
}

impl Desktop {
    /// Meldet eine einzelne Taste nur diesem Programm. `false`, wenn es sie nicht angemeldet hat
    pub fn tell_hotkey(&mut self, path: &str, code: u8) -> bool {
        let fits = |one: &&HotKey| one.keys == Keys { held: 0, code } && String::from_utf16_lossy(&one.owner.program.path).trim_start_matches(r"\??\").eq_ignore_ascii_case(path);
        let Some(one) = self.hotkeys.iter().find(fits) else { return false };
        let _ = post_thread(&one.owner.queue, u64::from(WM_HOTKEY) | u64::from(one.window) << 36, one.number.into(), u64::from(code) << 16);
        true
    }
    /// `true`: Ein Programm hat diese Tasten angemeldet, dann bekommt sie sonst niemand.
    pub fn hotkey(&mut self, key: &Key, keys: Keys, repeated: bool) -> bool {
        let Some(one) = self.hotkeys.iter().find(|one| key.down && one.keys == keys && !self.hides(&one.owner)) else { return false };
        if !(repeated && one.once) {
            // Bei Windows zählen Alt und die Starttaste andersherum.
            let held = [(ALT, 1), (CONTROL, 2), (SHIFT, 4), (START, 8)].into_iter().filter(|bit| keys.held & bit.0 != 0).fold(0, |all, bit| all | bit.1);
            let _ = post_thread(&one.owner.queue, u64::from(WM_HOTKEY) | u64::from(one.window) << 36, one.number.into(), held | u64::from(keys.code) << 16);
        }
        if self.windows_key.is_some() {
            self.windows_key = Some(false);
        }
        true
    }
}

/// `owner` hat das Fenster `window`, und beide bekommen ihre Nachrichten über `owner.queue`.
#[cfg(feature = "selftest")]
pub fn test(owner: &Owner, window: u32) {
    let ask = |window, number, keys| change(owner.clone(), window, number, keys);
    let keys = |held: u8, code: u8| Keys { held, code }.number();
    const F9: u8 = 0x78;
    assert!(ask(window, 1, keys(CONTROL | ALT, F9)).is_ok() && ask(0, 2, keys(0, F9) | HOTKEY_ONCE).is_ok());
    // Belegt, vom System belegt, zum Mitlesen geeignet, kein Fenster von ihm, nichts zum Abmelden
    assert!(ask(0, 3, keys(CONTROL | ALT, F9)) == Err(Status::OBJECT_NAME_COLLISION) && ask(0, 3, keys(START, b'L')) == Err(Status::OBJECT_NAME_COLLISION));
    for (held, code) in [(0, b'A'), (SHIFT, b'A'), (0, b'7'), (0, 0x0d), (SHIFT, 0x20), (0, 0x61)] {
        assert!(ask(0, 3, keys(held, code)) == Err(Status::ACCESS_DENIED), "{held} {code:x}");
    }
    assert!(ask(0, 3, keys(CONTROL, 0x10)) == Err(Status::INVALID_PARAMETER) && ask(u32::MAX, 3, keys(CONTROL, F9)) == Err(Status::INVALID_HANDLE));
    assert!(ask(0, 1, HOTKEY_GONE) == Err(Status::NOT_FOUND));
    let press = |control: bool, alt: bool, times: usize| {
        let mut keyboard = if control { Keyboard::control() } else { Keyboard::default() };
        keyboard.alt = alt;
        owner.queue.entries.lock().clear();
        with(|desktop| {
            let key = |down| Key { code: F9, scan: 0x43, extended: false, down, c: None, dead: None };
            (0..times).for_each(|_| desktop.key(key(true), &keyboard));
            desktop.key(key(false), &keyboard);
        });
        let found: Vec<_> = owner.queue.entries.lock().drain(..).map(|m| (m[0], m[1], m[2], m[3])).collect();
        found.into_iter().filter(|m| m.1 as u32 == WM_HOTKEY || matches!(m.1 as u32, WM_KEYDOWN | WM_SYSKEYDOWN)).collect::<Vec<_>>()
    };
    let hot = |window: u32, number, held: u64| (0, u64::from(WM_HOTKEY) | u64::from(window) << 36, number, held | u64::from(F9) << 16);
    assert!(press(true, true, 2) == [hot(window, 1, 3); 2] && press(false, false, 3) == [hot(0, 2, 0)]);
    // Andere Tasten dazu: Das geht sie nichts an.
    assert!(press(true, false, 1).iter().all(|m| m.1 as u32 != WM_HOTKEY));
    assert!(ask(window, 1, HOTKEY_GONE).is_ok() && ask(0, 2, HOTKEY_GONE).is_ok());
    assert!(press(false, false, 1).iter().all(|m| m.1 as u32 == WM_KEYDOWN));
}
