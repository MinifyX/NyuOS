// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster, die ein anderes Programm in seines eingehängt hat (`SetParent` über Prozessgrenzen). WebView2 zeigt so die Seite eines Browsers
//! mitten in einem Programm.
//!
//! Der Gast behält Bild, Nachrichten und Prozess. Er liegt gleich über dem Gastgeber, geht mit ihm mit und ist nur dort zu sehen, wo der Platz
//! für ihn ist. Er darf selbst Gäste haben: In der Seite des Browsers liegt noch einmal ein Fenster seines Zeichenprozesses. Für alles andere,
//! etwa Dock und Tastatur, zählt er wie ein Aufklappfenster: Nach vorn kommt immer das äußerste.
//!
//! Einhängen darf nur, wem der Gastgeber gehört, und nur Fenster, die auf ihn hören, siehe `Owner::obeys`.
use super::*;

/// So tief dürfen Gäste ineinander liegen. Jede Ebene kostet Stapel.
const DEEPEST: usize = 8;

pub struct Hosted {
    /// Fenster des Gastgebers, 0 = es gibt ihn nicht mehr
    pub host: u32,
    /// Das äußerste Fenster, in dem alles liegt
    root: u32,
    /// Was der Gastgeber als Elternfenster nennt. Der Kernel kennt dessen Kindfenster nicht und reicht es nur weiter.
    parent: u64,
    /// Ecke des Elternfensters im Inhalt des Gastgebers
    corner: (i32, i32),
    /// Dort ist Platz, im Inhalt des Gastgebers
    room: Rect,
    /// Sind das Elternfenster und alle um es herum zu sehen?
    open: bool,
    /// Eigene Lage im Elternfenster
    pub place: (i32, i32),
    /// `room` auf dem Bildschirm
    clip: Rect,
    /// Der Gastgeber ist gerade nicht zu sehen.
    hidden: bool,
    /// So sah es davor aus.
    style: u32,
}

impl Window {
    pub fn is_hosted(&self) -> bool {
        self.hosted.is_some()
    }
    /// Äußerstes Fenster, in dem es liegt, sonst es selbst
    pub fn outermost(&self) -> u32 {
        self.hosted.as_ref().map_or(self.id, |hosted| hosted.root)
    }
    pub fn is_put_away(&self) -> bool {
        self.hosted.as_ref().is_some_and(|hosted| hosted.hidden)
    }
    /// Ein gesperrtes Kindfenster bekommt keine Maus, die geht an das darunter.
    pub fn lets_through(&self) -> bool {
        self.is_hosted() && self.has(DISABLED)
    }
    /// Der Teil, der zu sehen sein kann
    pub fn seen(&self) -> Rect {
        self.hosted.as_ref().map_or(self.frame, |hosted| self.frame.meet(&hosted.clip))
    }
}

impl Desktop {
    /// Hat der Gastgeber nach `id` gesehen, was sich ändert? Aufzurufen, wenn er sich bewegt, zeigt oder versteckt.
    pub fn take_guests_along(&mut self, id: u32) {
        let guests: Vec<u32> = self.guests(id).map(|w| w.id).collect();
        for guest in guests {
            let size = self.find(guest).map_or((0, 0), |w| (w.frame.width(), w.frame.height()));
            // Seine Größe bleibt, also braucht es höchstens für eine andere Darstellungsgröße Speicher, und dann geht auch die alte.
            let _ = self.put_guest(guest, size);
        }
    }
    fn guests(&self, id: u32) -> impl Iterator<Item = &Window> {
        self.windows.iter().filter(move |w| w.hosted.as_ref().is_some_and(|hosted| hosted.host == id && id != 0))
    }
    /// Legt ihn dorthin, wo er nach `Hosted` hingehört.
    pub fn put_guest(&mut self, id: u32, size: (i32, i32)) -> Result<(), Status> {
        let window = self.find(id).ok_or(Status::INVALID_HANDLE)?;
        let hosted = window.hosted.as_ref().ok_or(Status::INVALID_HANDLE)?;
        let (style, old, shown) = (window.style, window.area(), window.is_shown());
        let host = self.find(hosted.host);
        let inner = host.map_or(Rect::default(), Window::client);
        let frame = place(inner.left + hosted.corner.0 + hosted.place.0, inner.top + hosted.corner.1 + hosted.place.1, size.0, size.1);
        let clip = hosted.room.moved(inner.left, inner.top).meet(&inner).meet(&host.map_or(Rect::default(), Window::seen));
        let root = host.map_or(0, Window::outermost);
        let hidden = !hosted.open || !host.is_some_and(Window::is_shown);
        let flying = host.is_some_and(|host| host.flying);
        self.reshape(id, frame, style)?;
        let window = self.window(id).ok_or(Status::INVALID_HANDLE)?;
        window.flying = flying;
        if let Some(hosted) = &mut window.hosted {
            (hosted.clip, hosted.hidden, hosted.root) = (clip, hidden, root);
        }
        let (new, shows) = (window.area(), window.is_shown());
        if (old, shown) != (new, shows) {
            self.damage(old);
            self.damage(new);
        }
        if shown && !shows {
            self.let_go(id);
        }
        self.take_guests_along(id);
        Ok(())
    }
    /// Wie viele Ebenen über `id` liegen, es selbst mitgezählt
    fn above(&self, id: u32) -> impl Iterator<Item = &Window> {
        core::iter::successors(self.find(id), |window| self.find(window.hosted.as_ref()?.host))
    }
    /// Wie viele Ebenen Gäste in ihm liegen
    fn levels(&self, id: u32) -> usize {
        self.guests(id).map(|guest| 1 + self.levels(guest.id)).max().unwrap_or(0)
    }
    /// Hängt es ein oder sagt ihm, wo jetzt Platz ist. `area`: Ecke des Elternfensters und der Platz, beides im Inhalt des Gastgebers
    fn embed(&mut self, id: u32, host: u32, parent: u64, area: [i32; 6], open: bool) -> Result<(), Status> {
        let [x, y, left, top, right, bottom] = area.map(|value| value.clamp(-32000, 32000));
        let (corner, room) = ((x, y), Rect::new(left, top, right, bottom));
        let window = self.find(id).ok_or(Status::INVALID_HANDLE)?;
        let size = (window.frame.width(), window.frame.height());
        if window.hosted.as_ref().is_none_or(|hosted| hosted.host != host) {
            let outer = self.find(host).ok_or(Status::INVALID_HANDLE)?;
            let circle = outer.parent == id || self.above(host).any(|w| w.id == id);
            if circle || window.is_backdrop() || outer.is_backdrop() || outer.owner.is_none() {
                return Err(Status::INVALID_PARAMETER);
            }
            if self.above(host).count() + self.levels(id) >= DEEPEST {
                return Err(Status::NOT_SUPPORTED);
            }
            self.free(id, false)?;
            if self.active == id {
                self.activate(host);
            }
            let window = self.window(id).ok_or(Status::INVALID_HANDLE)?;
            let (frame, style) = (window.frame, window.style);
            // Die Zahlen bleiben, sie zählen jetzt nur von der Ecke des Elternfensters aus.
            window.hosted = Some(Hosted { host, root: host, parent, corner, room, open, place: (frame.left, frame.top), clip: Rect::default(), hidden: true, style });
            self.damage(frame.grown(SHADOW));
            self.reshape(id, frame, style & (VISIBLE | DISABLED) | POPUP)?;
            // Gleich über dem Gastgeber und allem, was schon in ihm liegt. Eigene Gäste kommen mit.
            let family = |id: u32, windows: &[Window]| {
                let mut all = alloc::vec![id];
                for window in windows.iter().filter(|w| w.id != id) {
                    if window.hosted.as_ref().is_some_and(|hosted| all.contains(&hosted.host)) {
                        all.push(window.id);
                    }
                }
                all
            };
            let moving = family(id, &self.windows);
            let (mut own, mut rest): (Vec<Window>, Vec<Window>) = core::mem::take(&mut self.windows).into_iter().partition(|w| moving.contains(&w.id));
            if let Some(window) = own.iter_mut().find(|w| w.id == id) {
                window.parent = host;
            }
            let there = family(host, &rest);
            let below = rest.iter().rposition(|w| there.contains(&w.id)).map_or(rest.len(), |at| at + 1);
            let last = rest.split_off(below);
            self.windows = rest.into_iter().chain(own).chain(last).collect();
            self.damage_taskbar();
        }
        if let Some(hosted) = self.window(id).and_then(|w| w.hosted.as_mut()) {
            (hosted.parent, hosted.corner, hosted.room, hosted.open) = (parent, corner, room, open);
        }
        self.put_guest(id, size)
    }
    /// Löst es. `gone`: Mit dem Elternfenster geht auch der Gast, wie es jedes Kindfenster täte.
    fn free(&mut self, id: u32, gone: bool) -> Result<(), Status> {
        let window = self.window(id).ok_or(Status::INVALID_HANDLE)?;
        let area = window.area();
        let Some(hosted) = &mut window.hosted else { return Ok(()) };
        let (place, style) = (hosted.place, hosted.style);
        (hosted.host, hosted.root) = (0, 0);
        hosted.hidden = true;
        self.windows.iter_mut().filter(|outer| outer.inner == id).for_each(|outer| outer.inner = 0);
        self.damage(area);
        self.let_go(id);
        if gone {
            self.take_guests_along(id);
            self.send(id, EVENT_ORPHAN, 0, 0);
            return Ok(());
        }
        let window = self.window(id).ok_or(Status::INVALID_HANDLE)?;
        let (size, visible) = ((window.frame.width(), window.frame.height()), window.style & (VISIBLE | DISABLED));
        (window.hosted, window.parent) = (None, 0);
        self.reshape(id, Rect::sized(place.0, place.1, size.0, size.1), style & !(VISIBLE | DISABLED | MINIMIZED | MAXIMIZED) | visible)?;
        self.damage(self.find(id).map_or(area, Window::area));
        self.take_guests_along(id);
        self.damage_taskbar();
        Ok(())
    }
    /// Der Gastgeber verschwindet.
    pub fn free_guests(&mut self, id: u32) {
        let guests: Vec<u32> = self.guests(id).map(|w| w.id).collect();
        for guest in guests {
            let _ = self.free(guest, true);
        }
    }
    /// Gehört ihm das Fenster vorn oder etwas, das darin eingehängt ist? Dann sitzt der Benutzer vor ihm.
    pub fn is_in_front(&self, process: u32) -> bool {
        self.active != 0 && (self.process_of(self.active) == Some(process) || self.windows.iter().any(|w| w.outermost() == self.active && w.process() == Some(process)))
    }
    /// Wem die Tasten gerade gehören
    pub fn listener_of_keys(&self) -> Option<&Window> {
        let front = self.find(self.active)?;
        self.find(front.inner).filter(|inner| inner.is_shown()).or(Some(front))
    }
    /// Die Tastatur gehört wieder dem Gastgeber.
    pub fn take_keys_back(&mut self, host: u32) {
        let inner = self.window(host).map_or(0, |outer| core::mem::take(&mut outer.inner));
        self.send(inner, EVENT_UNFOCUS, 0, 0);
    }
    fn give_keys(&mut self, process: u32, id: u32) -> Result<(), Status> {
        let host = self.find(id).ok_or(Status::INVALID_HANDLE)?.outermost();
        if host == id {
            self.take_keys_back(id);
            return Ok(());
        }
        if self.active != host {
            if !self.may_come_forward(process) {
                return Err(Status::ACCESS_DENIED);
            }
            self.activate(host);
        }
        let thread = |window: Option<&Window>| window.and_then(|w| w.owner.as_ref()).map(|owner| owner.thread);
        let old = self.find(host).map_or(0, |outer| outer.inner);
        if self.active != host || old == id {
            return Ok(());
        }
        // Im selben Thread hat `user32` das schon selbst geregelt.
        let loser = if old != 0 { old } else { host };
        if thread(self.find(loser)) != thread(self.find(id)) {
            self.send(loser, EVENT_UNFOCUS, 0, 0);
        }
        if let Some(outer) = self.window(host) {
            outer.inner = id;
        }
        Ok(())
    }
    /// Darf er wissen, wo dieses Fenster liegt? Auch der Gast sieht seinen Gastgeber.
    pub fn may_see(&self, caller: &Caller, window: &Window) -> bool {
        window.owner.as_ref().is_some_and(|owner| owner.shows(caller) || owner.obeys(caller)) || self.guests(window.id).any(|w| w.process() == Some(caller.process))
    }
}

/// Siehe `NyuEmbedWindow`. `host` 0 löst es, dann heißt `parent` 1, dass sein Elternfenster verschwunden ist.
pub fn embed(caller: &Caller, id: u32, host: u32, parent: u64, area: [i32; 6], open: bool) -> Result<(), Status> {
    with(|desktop| {
        let window = desktop.find(id).ok_or(Status::INVALID_HANDLE)?;
        let owner = window.owner.as_ref().ok_or(Status::INVALID_HANDLE)?;
        let own = |id: u32| desktop.process_of(id) == Some(caller.process);
        if host == 0 {
            // Lösen dürfen beide Seiten.
            let host = window.hosted.as_ref().map_or(0, |hosted| hosted.host);
            if host == 0 || !own(id) && !own(host) {
                return Err(Status::INVALID_HANDLE);
            }
            return desktop.free(id, parent == nt::window::EMBED_GONE);
        }
        if !own(id) && !owner.obeys(caller) || !own(host) {
            return Err(Status::INVALID_HANDLE);
        }
        if desktop.find(host).and_then(|w| w.owner.as_ref()).is_none_or(|other| !Arc::ptr_eq(&other.desk, &owner.desk)) {
            return Err(Status::INVALID_HANDLE);
        }
        desktop.embed(id, host, parent, area, open)
    }).unwrap_or(Err(Status::INVALID_HANDLE))
}
/// Gastgeber, Elternfenster, dessen Ecke auf dem Bildschirm, und ob dort alles offen ist. Ohne Gastgeber lauter Nullen
pub fn embedded(caller: &Caller, id: u32) -> Result<[u64; 5], Status> {
    let desktop = DESKTOP.lock();
    let desktop = desktop.as_ref().ok_or(Status::INVALID_HANDLE)?;
    let window = desktop.find(id).filter(|w| desktop.may_see(caller, w)).ok_or(Status::INVALID_HANDLE)?;
    let Some((hosted, host)) = window.hosted.as_ref().and_then(|hosted| Some((hosted, desktop.find(hosted.host)?))) else { return Ok([0; 5]) };
    let inner = host.client();
    let open = desktop.above(id).all(|w| (w.id == id || w.has(VISIBLE)) && w.hosted.as_ref().is_none_or(|hosted| hosted.open));
    Ok([window.outermost().into(), hosted.parent, (inner.left + hosted.corner.0) as u32 as u64, (inner.top + hosted.corner.1) as u32 as u64, open.into()])
}
/// Der Prozess gibt diesem Fenster die Tastatur.
pub fn give_keys(process: u32, id: u32) -> Result<(), Status> {
    with_own(process, id, |desktop| desktop.give_keys(process, id))
}
