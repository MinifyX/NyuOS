// SPDX-License-Identifier: GPL-2.0-or-later
//! Messpunkte beim Ziehen und bei Menüs für `messen.py`. Ohne die Einstellung `measure` bleibt davon nichts im Kernel.
//!
//! Gemessen wird vom Interrupt der Maus oder Tastatur bis zu dem Augenblick, in dem das Ergebnis im Bildspeicher steht.
//! Ausgegeben wird erst, wenn wieder Ruhe ist, sonst würde die Ausgabe mitgemessen.

/// Abschnitte eines Bilds
#[derive(Clone, Copy)]
pub enum Stage {
    Background,
    Shadow,
    Window,
    Corners,
    Bar,
    Rest,
    Show,
}

#[cfg(not(feature = "measure"))]
mod inner {
    pub fn arrived() {}
    #[inline(always)]
    pub fn part<T>(_: super::Stage, work: impl FnOnce() -> T) -> T {
        work()
    }
}
#[cfg(feature = "measure")]
mod inner {
    use super::{super::*, Stage};
    use crate::{sync::SpinLock, time::now};
    use alloc::format;
    use core::{fmt::Write, sync::atomic::AtomicU64};

    /// So lange muss Ruhe sein, bevor etwas ausgegeben wird.
    const QUIET: u64 = 400 * MILLISECOND;
    const PARTS: usize = 7;
    const NAMES: [&str; PARTS] = ["hintergrund", "schatten", "fenster", "ecken", "leiste", "rest", "kopieren"];
    /// Älteste Eingabe, die noch in keinem Bild steckt, 0 = keine
    static OLDEST: AtomicU64 = AtomicU64::new(0);
    static SPENT: [AtomicU64; PARTS] = [const { AtomicU64::new(0) }; PARTS];
    static STATE: SpinLock<State> = SpinLock::new(State { frames: Vec::new(), press: 0, content: false, last: 0 });

    struct Frame {
        /// Interrupt der ältesten Eingabe, Anfang der Arbeit, Eingaben verarbeitet, Bild fertig
        times: [u64; 4],
        points: u64,
        dragging: bool,
        parts: [u64; PARTS],
        /// So lange nach dem Druck stand mit diesem Bild ein Menü da, 0 = keines
        menu: u64,
    }
    struct State {
        frames: Vec<Frame>,
        press: u64,
        /// Ein aufgeklapptes Menü hat seinen Inhalt bekommen.
        content: bool,
        last: u64,
    }

    /// Aus der Interrupt-Routine: Eine Eingabe ist da.
    pub fn arrived() {
        let _ = OLDEST.compare_exchange(0, now(), Relaxed, Relaxed);
    }
    pub fn part<T>(part: Stage, work: impl FnOnce() -> T) -> T {
        let start = now();
        let result = work();
        SPENT[part as usize].fetch_add(now() - start, Relaxed);
        result
    }
    /// Älteste wartende Eingabe. Vor dem Abholen aufrufen.
    pub fn begin() -> u64 {
        OLDEST.swap(0, Relaxed)
    }
    pub fn pressed(at: u64) {
        let mut state = STATE.lock();
        (state.press, state.content) = (if at == 0 { now() } else { at }, false);
    }
    pub fn content() {
        STATE.lock().content = true;
    }
    pub fn frame(times: [u64; 3], points: u64, dragging: bool, popup: bool, start: bool) {
        let end = now();
        let mut parts = [0; PARTS];
        parts.iter_mut().zip(&SPENT).for_each(|(to, from)| *to = from.swap(0, Relaxed));
        if points == 0 {
            return;
        }
        let mut state = STATE.lock();
        let mut menu = 0;
        if state.press != 0 && (start || popup && state.content) {
            menu = end - state.press;
            state.press = 0;
        }
        state.last = end;
        if state.frames.len() < 4000 {
            state.frames.push(Frame { times: [times[0], times[1], times[2], end], points, dragging, parts, menu });
        }
    }
    /// Gibt alles aus, sobald Ruhe ist. Liefert, wann es wieder etwas zu tun gibt.
    pub fn report() -> Option<u64> {
        let frames = {
            let mut state = STATE.lock();
            if state.frames.is_empty() {
                return None;
            }
            if now() < state.last + QUIET {
                return Some(state.last + QUIET);
            }
            core::mem::take(&mut state.frames)
        };
        let mut serial = crate::serial::Serial::new();
        let mut text = format!("\nMESSUNG {}\n", NAMES.join(" "));
        for f in &frames {
            let [oldest, start, handled, end] = f.times;
            let _ = write!(text, "BILD {oldest} {start} {handled} {end} {} {} {}", f.points, u8::from(f.dragging), f.menu);
            f.parts.iter().for_each(|time| text.push_str(&format!(" {time}")));
            text.push('\n');
            let _ = serial.write_str(&text);
            text.clear();
        }
        let _ = serial.write_str("MESSUNG ENDE\n");
        None
    }
}
pub use inner::*;
