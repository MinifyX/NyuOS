// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster aus einem anderen Prozess als Kind im eigenen (`SetParent`), etwa die Seite eines Browsers in einem Programm mit WebView2.
//!
//! Beim Besitzer bleibt es ein äußeres Fenster mit eigenem Bild. Der Kernel legt es über den Gastgeber und hält es an seinem Platz. Wo der ist,
//! sagt ihm `State::guide`, denn die Kindfenster des Gastgebers kennt er nicht. Was der Gastgeber am Gast ändert, führt der selbst aus (`obey`).
use crate::{message::*, window::*, *};
use nt::window::{EMBED_FREE, EMBED_GONE};

/// Beim Gastgeber
pub struct Guest {
    window: u64,
    parent: u64,
    told: Room,
}
impl Guest {
    /// Ein anderer Prozess hat es inzwischen woanders eingehängt, dann ist es nicht mehr unsere Sache.
    fn is_away(&self) -> bool {
        home(self.window).is_none_or(|home| home.parent != self.parent)
    }
}
/// Nummer des äußeren Fensters, Ecke des Elternfensters und sein sichtbarer Teil darin, und ob alles bis dorthin zu sehen ist
type Room = (u32, [i32; 6], bool);

/// Worin ein Fenster eingehängt ist
pub struct Home {
    pub root: u64,
    pub parent: u64,
    pub corner: (i32, i32),
    pub open: bool,
}
pub fn home(handle: u64) -> Option<Home> {
    let id = u32::try_from(handle >> 4).ok().filter(|&id| id != 0 && handle & 15 == 0)?;
    let mut info = [0; 5];
    let known = unsafe { NyuQueryEmbedded(id, &mut info) } == Status::SUCCESS && info[0] != 0;
    known.then(|| Home { root: info[0] << 4, parent: info[1], corner: (info[2] as i32, info[3] as i32), open: info[4] != 0 })
}
/// Ein Schritt nach außen, 0 = weiter geht es nicht. Beim Handle eines Kindfensters aus einem anderen Prozess ist Schluss.
pub fn above(handle: u64) -> u64 {
    let own = state().windows.get(&handle).and_then(|window| window.is_child().then_some(window.parent));
    own.unwrap_or_else(|| home(handle).map_or(0, |home| home.parent))
}

impl State {
    fn room(&self, parent: u64) -> Option<Room> {
        let (root, corner) = self.root(parent)?;
        let (mut seen, mut open, mut next) = (self.windows[&parent].size().moved(corner.0, corner.1), true, parent);
        while next != root {
            open &= self.windows[&next].has(WS_VISIBLE);
            next = self.windows[&next].parent;
            let corner = self.root(next)?.1;
            seen = seen.meet(&self.windows[&next].size().moved(corner.0, corner.1));
        }
        Some((self.windows[&root].kernel, [corner.0, corner.1, seen.left, seen.top, seen.right, seen.bottom], open))
    }
    /// Sagt dem Kernel, wo seine Gäste jetzt hingehören. Aufzurufen, sobald sich ein Fenster bewegt, zeigt oder versteckt.
    pub fn guide(&mut self) {
        if self.guests.is_empty() {
            return;
        }
        let mut guests = core::mem::take(&mut self.guests);
        guests.retain_mut(|guest| {
            if guest.is_away() {
                return false;
            }
            let Some(room) = self.room(guest.parent) else { return false };
            room == guest.told || {
                guest.told = room;
                unsafe { NyuEmbedWindow((guest.window >> 4) as u32, room.0, guest.parent, &room.1, room.2.into()) == Status::SUCCESS }
            }
        });
        self.guests = guests;
    }
    /// Kindfenster von vorn nach hinten. Gäste liegen über den eigenen.
    pub fn inside(&self, handle: u64) -> Vec<u64> {
        let guests = self.guests.iter().rev().filter(|guest| guest.parent == handle).map(|guest| guest.window);
        guests.chain(self.windows.get(&handle).into_iter().flat_map(|window| window.children.iter().copied())).collect()
    }
    /// Eigene Fenster, die der Kernel in `parent` hält. Sie gehen mit ihm wie gewöhnliche Kindfenster.
    pub fn lodgers(&self, parent: u64) -> Vec<u64> {
        let guests = self.guests.iter().filter(|guest| guest.parent == parent && self.windows.contains_key(&guest.window) && !guest.is_away());
        guests.map(|guest| guest.window).collect()
    }
    /// Hängt `handle` in `parent`, ohne dass schon jemand davon erfährt.
    pub fn lodge(&mut self, handle: u64, parent: u64) -> Status {
        let Some(room) = self.room(parent) else { return Status::INVALID_PARAMETER };
        let status = unsafe { NyuEmbedWindow((handle >> 4) as u32, room.0, parent, &room.1, room.2.into()) };
        if status == Status::SUCCESS {
            self.guests.retain(|guest| guest.window != handle);
            self.guests.push(Guest { window: handle, parent, told: room });
        }
        status
    }
    /// Das Elternfenster verschwindet, seine Gäste gehen mit.
    pub fn dismiss(&mut self, parent: u64) {
        self.guests.retain(|guest| {
            let stays = guest.parent != parent;
            if !stays && !guest.is_away() {
                unsafe { NyuEmbedWindow((guest.window >> 4) as u32, 0, EMBED_GONE, core::ptr::null(), 0) };
            }
            stays
        });
    }
}

unsafe fn answered(status: Status) -> bool {
    match status {
        Status::INVALID_HANDLE => fail(ERROR_INVALID_WINDOW) != 0,
        status => done(status) != 0,
    }
}
/// `SetParent` für ein äußeres Fenster, das eigene oder eines, das auf uns hört. Liefert das Elternfenster davor.
pub unsafe fn attach(handle: u64, parent: u64) -> u64 {
    let old = home(handle).map_or(DESKTOP, |home| home.parent);
    let free = parent == 0 || parent == DESKTOP;
    let status = if free {
        if old == DESKTOP {
            return old;
        }
        NyuEmbedWindow((handle >> 4) as u32, 0, EMBED_FREE, core::ptr::null(), 0)
    } else {
        state().lodge(handle, parent)
    };
    if !answered(status) {
        return 0;
    }
    if free {
        state().guests.retain(|guest| guest.window != handle);
    }
    if state().windows.get(&handle).is_some_and(|window| window.thread == thread()) {
        settle(handle);
        position::after(handle, 0, position::BY_ITSELF);
    }
    old
}

const GET: u64 = 1;
const SET: u64 = 2;
const PLACE: u64 = 3;
const SHOW: u64 = 4;
const AWARE: u64 = 5;
/// Bittet das Fenster eines anderen Prozesses und wartet auf seine Antwort. Das geht nur bei einem, das auf uns hört.
unsafe fn order(handle: u64, what: u64, values: &[i64], milliseconds: u32) -> Option<i64> {
    let (id, mut reply) = (outside(handle)?, 0);
    if !answered(NyuAskWindow(&mut reply, id, what, values.as_ptr().cast(), 8 * values.len() as u32)) {
        return None;
    }
    await_answer(reply, milliseconds)
}
/// Führt aus, worum ein anderer Prozess bittet. Der Kernel lässt nur durch, wer das darf.
pub unsafe fn obey(handle: u64, what: u64, values: &[i64]) -> i64 {
    match (what, values) {
        (GET, &[index]) if may_read(index as i32) => GetWindowLongPtrW(handle, index as i32),
        (SET, &[index, value]) if may_write(index as i32) => SetWindowLongW(handle, index as i32, value as i32).into(),
        (PLACE, &[after, x, y, width, height, flags]) => SetWindowPos(handle, after as u64, x as i32, y as i32, width as i32, height as i32, flags as u32).into(),
        (SHOW, &[command]) => ShowWindow(handle, command as i32).into(),
        (AWARE, []) => system::GetWindowDpiAwarenessContext(handle),
        _ => 0,
    }
}
/// Nummer, Stil, erweiterter Stil und der freie Wert. Prozedur und eigene Bytes sind Sache seines Prozesses.
fn may_read(index: i32) -> bool {
    matches!(index, -12 | -16 | -20 | -21)
}
fn may_write(index: i32) -> bool {
    matches!(index, -16 | -20)
}
/// So lange darf ein fremdes Fenster für eine Auskunft brauchen, danach gilt es als hängend.
const PATIENCE: u32 = 5000;

pub fn long(handle: u64, index: i32) -> i64 {
    if !may_read(index) {
        return refuse(handle).into();
    }
    unsafe { order(handle, GET, &[index.into()], PATIENCE) }.unwrap_or(0)
}
pub fn set_long(handle: u64, index: i32, value: i64) -> i64 {
    if !may_write(index) {
        return refuse(handle).into();
    }
    unsafe { order(handle, SET, &[index.into(), value], u32::MAX) }.unwrap_or(0)
}
pub unsafe fn set_position(handle: u64, after: u64, area: [i32; 4], flags: u32) -> i32 {
    let [x, y, width, height] = area.map(i64::from);
    order(handle, PLACE, &[after as i64, x, y, width, height, flags.into()], u32::MAX).unwrap_or(0) as i32
}
pub unsafe fn show(handle: u64, command: i32) -> i32 {
    order(handle, SHOW, &[command.into()], u32::MAX).unwrap_or(0) as i32
}
pub fn awareness(handle: u64) -> i64 {
    unsafe { order(handle, AWARE, &[], PATIENCE) }.unwrap_or(0)
}
/// Gibt es das Fenster bei einem anderen, ist es verboten, sonst gibt es keines.
pub fn refuse(handle: u64) -> i32 {
    let there = outside(handle).is_some() && unsafe { IsWindow(handle) } != 0;
    fail(if there { ERROR_ACCESS_DENIED } else { ERROR_INVALID_WINDOW })
}
