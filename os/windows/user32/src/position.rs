// SPDX-License-Identifier: GPL-2.0-or-later
//! Was ein Fenster über seine Lage erfährt: WM_WINDOWPOSCHANGING vorher, dann darf es noch etwas ändern, und WM_WINDOWPOSCHANGED nachher.
//! WM_MOVE und WM_SIZE macht erst DefWindowProc daraus. Reihenfolge und Angaben sind auf echtem Windows gemessen.
use crate::{message::*, window::*, *};

pub const SWP_NOSIZE: u32 = 1;
pub const SWP_NOMOVE: u32 = 2;
pub const SWP_NOZORDER: u32 = 4;
pub const SWP_NOACTIVATE: u32 = 0x10;
pub const SWP_FRAMECHANGED: u32 = 0x20;
pub const SWP_SHOWWINDOW: u32 = 0x40;
pub const SWP_HIDEWINDOW: u32 = 0x80;
const SWP_NOSENDCHANGING: u32 = 0x400;
const SWP_NOCLIENTSIZE: u32 = 0x800;
const SWP_NOCLIENTMOVE: u32 = 0x1000;
pub const SWP_STATECHANGED: u32 = 0x8000;
/// Der Benutzer hat gezogen, oder es ergab sich von selbst.
pub const BY_ITSELF: u32 = SWP_NOZORDER | SWP_NOACTIVATE;

/// WINDOWPOS
#[repr(C)]
pub struct Place {
    pub window: nt::Word,
    pub after: nt::Word,
    /// Links, oben, Breite, Höhe
    pub area: [i32; 4],
    pub flags: u32,
}
/// Rahmen, Inhalt und Zustand, wie das Fenster sie zuletzt erfuhr
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Told {
    frame: Rect,
    client: Rect,
    state: u32,
}
impl Window {
    fn tells(&self) -> Told {
        let state = self.style & (WS_MINIMIZE | WS_MAXIMIZE);
        // Verkleinert liegt es bei Windows weit draußen und hat keinen Inhalt.
        let (frame, client) = if state & WS_MINIMIZE != 0 {
            (Rect::sized(-32000, -32000, 160, 28), Rect::sized(-32000, -32000, 0, 0))
        } else {
            // Ist es eingehängt, zählt seine Lage wie bei jedem Kindfenster im Elternfenster.
            let inside = |rect: &Rect| rect.moved(-self.corner.0, -self.corner.1);
            (inside(&self.frame), inside(&self.client))
        };
        Told { frame, client, state }
    }
    /// Nach dem Anlegen kennt es seine Lage schon.
    pub fn knows(&mut self) {
        self.told = self.tells();
    }
}

/// `None`: Das Fenster gibt es nicht mehr.
pub unsafe fn before(handle: u64, after: u64, area: [i32; 4], flags: u32) -> Option<Place> {
    let mut place = Place { window: handle as nt::Word, after: after as nt::Word, area, flags };
    if flags & SWP_NOSENDCHANGING == 0 {
        send(handle, WM_WINDOWPOSCHANGING, 0, &raw mut place as i64);
    }
    state().windows.contains_key(&handle).then_some(place)
}
/// Sagt dem Fenster, was sich seit dem letzten Mal geändert hat. `SWP_SHOWWINDOW` und `SWP_HIDEWINDOW` stehen nur in `flags`, wenn das wirklich geschah.
pub unsafe fn after(handle: u64, after: u64, flags: u32) {
    const ALWAYS: u32 = SWP_FRAMECHANGED | SWP_SHOWWINDOW | SWP_HIDEWINDOW;
    const SAME: u32 = SWP_NOSIZE | SWP_NOMOVE | SWP_NOCLIENTSIZE | SWP_NOCLIENTMOVE;
    let place = {
        let mut state = state();
        let Some(window) = state.windows.get_mut(&handle) else { return };
        let new = window.tells();
        let old = core::mem::replace(&mut window.told, new);
        let size = |rect: &Rect| (rect.width(), rect.height());
        let corner = |rect: &Rect| (rect.left, rect.top);
        let mut flags = flags & !SAME;
        for (same, flag) in [(size(&old.frame) == size(&new.frame), SWP_NOSIZE), (corner(&old.frame) == corner(&new.frame), SWP_NOMOVE),
            (size(&old.client) == size(&new.client), SWP_NOCLIENTSIZE), (corner(&old.client) == corner(&new.client), SWP_NOCLIENTMOVE)] {
            flags |= if same { flag } else { 0 };
        }
        if old.state != new.state {
            flags |= SWP_STATECHANGED | SWP_FRAMECHANGED;
        }
        if flags & SAME == SAME && flags & ALWAYS == 0 {
            return;
        }
        let frame = new.frame;
        Place { window: handle as nt::Word, after: after as nt::Word, area: [frame.left, frame.top, frame.width(), frame.height()], flags }
    };
    send(handle, WM_WINDOWPOSCHANGED, 0, &raw const place as i64);
}

/// Kleinste und größte Größe, die das Programm auf WM_GETMINMAXINFO nennt. `None`: Die Größe ist fest.
unsafe fn range(handle: u64, near: &Rect) -> Option<[[i32; 2]; 2]> {
    let style = state().windows.get(&handle)?.style;
    let caption = style & WS_CAPTION == WS_CAPTION || style & (WS_POPUP | WS_CHILD) == 0;
    if style & WS_THICKFRAME == 0 && style & (WS_POPUP | WS_CHILD) != 0 {
        return None;
    }
    let work = system::work_near(near);
    let metric = system::GetSystemMetrics;
    let least = if caption { [metric(34), metric(35)] } else { [0; 2] };
    // MINMAXINFO: frei, Größe und Ecke beim Vergrößern, kleinste und größte Größe
    let mut info = [[0; 2], [work.width(), work.height()], [work.left, work.top], least, [metric(59), metric(60)]];
    send(handle, WM_GETMINMAXINFO, 0, info.as_mut_ptr() as i64);
    Some([info[3], info[4]])
}
/// DefWindowProc zu WM_WINDOWPOSCHANGING: Die Größe bleibt in diesen Grenzen.
pub unsafe fn limit(handle: u64, place: *mut Place) {
    let Some(place) = place.as_mut().filter(|place| place.flags & SWP_NOSIZE == 0) else { return };
    let Some([least, most]) = range(handle, &Rect::sized(place.area[0], place.area[1], place.area[2], place.area[3])) else { return };
    for i in 0..2 {
        place.area[2 + i] = place.area[2 + i].min(most[i]).max(least[i]);
    }
}
/// Der Benutzer zieht am Rand oder hat es eingerastet: Auch dabei gilt die kleinste Größe.
pub unsafe fn tell_least(handle: u64) {
    let Some((kernel, frame)) = state().windows.get(&handle).filter(|window| !window.is_child()).map(|window| (window.kernel, window.frame)) else { return };
    let Some([least, _]) = range(handle, &frame) else { return };
    let [width, height] = least.map(|side| side.clamp(0, 0x7fff) as u32);
    NyuMarkWindow(kernel, nt::window::MARK_LEAST, width | height << 16, &mut 0);
}
/// DefWindowProc zu WM_WINDOWPOSCHANGED
pub unsafe fn spread(handle: u64, place: *const Place) {
    let Some(flags) = place.as_ref().map(|place| place.flags) else { return };
    let now = || state().windows.get(&handle).map(Window::tells);
    if let Some(told) = now().filter(|_| flags & SWP_NOCLIENTMOVE == 0) {
        send(handle, WM_MOVE, 0, pack(told.client.left, told.client.top));
    }
    if let Some(told) = now().filter(|_| flags & SWP_NOCLIENTSIZE == 0) {
        let kind = if told.state & WS_MINIMIZE != 0 { 1 } else if told.state != 0 { 2 } else { 0 };
        send(handle, WM_SIZE, kind, pack(told.client.width(), told.client.height()));
    }
}
