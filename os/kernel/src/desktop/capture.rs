// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufnahmen vom Bildschirm für „Bildschirmfoto“, Fenster, die darauf nicht erscheinen wollen, und Fenster, die immer vorn bleiben.
//!
//! Wer das Kürzel drückt, meint genau diesen Moment. Deshalb entsteht das Bild schon hier und nicht erst, wenn das Programm läuft: So sind auch
//! offene Menüs darauf.
use super::*;
use grafik::pointer_area;
use nt::window::{CAPTURE_BLACK, CAPTURE_GONE, CAPTURE_SHOWN, MARK_ASK, MARK_CAPTURE, MARK_FRONT, MARK_LEAST};

/// So lange wartet das Bild vom Kürzel auf das Programm.
const WAITS: u64 = 20 * SECOND;

/// Ein Bildschirm in echten Punkten
pub struct Shot {
    pub plain: Surface,
    /// Derselbe Ausschnitt mit Zeiger und wo er beginnt. `None`: Hier ist er nicht.
    pub pointer: Option<((i32, i32), Surface)>,
}
#[derive(Default)]
pub struct Capture {
    shots: Vec<Shot>,
    /// Vom Kürzel und noch nicht abgeholt: seit wann
    fresh: Option<u64>,
    /// Gerade entsteht eines. Dann fehlen Farben fürs Auge am Abend und Übergänge.
    pub busy: bool,
}
/// Ein Stück eines Bilds. `from` zählt in dessen Punkten.
fn cut(image: &Surface, from: &Rect) -> Option<Surface> {
    let mut new = Surface::new(from.width(), from.height(), 0)?;
    for y in 0..from.height() {
        let row = &image.read(from.top + y)[from.left as usize..from.right as usize];
        grafik::Pixels::row(&mut new, y).iter_mut().zip(row).for_each(|(to, &from)| *to = from & 0xff_ffff);
    }
    Some(new)
}

impl Desktop {
    /// Darf gerade jemand den Bildschirm sehen? Beim Sperrbild und bei der Frage nach Rechten nicht.
    fn may_shoot(&self) -> bool {
        self.lock.is_none() && self.ask.is_none() && self.is_open()
    }
    /// Alle Bildschirme, wie sie gerade aussehen
    fn shoot(&mut self) -> Option<Vec<Shot>> {
        let gone: Vec<(u32, u32)> = self.windows.iter().filter(|w| w.is_shown() && w.capture & 0x10 != 0).map(|w| (w.id, w.style)).collect();
        // Was noch neu zu zeichnen ist oder gerade verschwindet, steht falsch auf dem Bild.
        let special = !self.dirty.is_empty() || self.motions.iter().any(Option::is_some) || !gone.is_empty() || self.day.warm || self.day.fade.is_some() || self.windows.iter().any(|w| w.is_shown() && w.capture != CAPTURE_SHOWN);
        let spot = pointer_area(self.pointer);
        for (id, style) in &gone {
            if let Some(window) = self.window(*id) {
                window.style = style & !VISIBLE;
            }
        }
        let kept = core::mem::replace(&mut self.no_pointer, true);
        self.camera.busy = true;
        self.fit_panes();
        self.assemble([if special { self.all() } else { spot }].into());
        let plain: Vec<Option<Surface>> = (0..self.count_screens()).map(|at| self.on(at, |own| cut(&own.image, &own.image.bounds()))).collect();
        self.no_pointer = kept;
        self.pointer_into(&[spot]);
        let shots = plain.into_iter().enumerate().map(|(at, plain)| self.on(at, |own| {
            let area = own.scale.rect(&spot).meet(&own.image.bounds());
            let corner = (area.left - own.image.bounds().left, area.top - own.image.bounds().top);
            let pointer = if kept || area.is_empty() { None } else { Some((corner, cut(&own.image, &area)?)) };
            Some(Shot { plain: plain?, pointer })
        })).collect();
        self.camera.busy = false;
        for (id, style) in gone {
            if let Some(window) = self.window(id) {
                window.style = style;
            }
        }
        if special {
            self.damage(self.all());
        }
        shots
    }
    /// Das Kürzel: Das Bild ist da, bevor sich Menüs schließen.
    pub fn shoot_for_later(&mut self) {
        if self.may_shoot() {
            self.camera.shots = self.shoot().unwrap_or_default();
            self.camera.fresh = Some(time::now());
        }
    }
    /// Heftet das Fenster an oder löst es. Ein Dialog gehört zu seinem Fenster, angeheftet wird dann das.
    pub fn turn_pin(&mut self, mut id: u32) {
        while let Some(parent) = self.find(id).map(|w| w.parent).filter(|&parent| parent != 0 && self.find(parent).is_some_and(|w| !w.is_backdrop())) {
            id = parent;
        }
        let Some(window) = self.window(id).filter(|w| !w.is_backdrop() && !w.has(POPUP)) else { return };
        window.pinned = !window.pinned;
        let area = window.area();
        self.damage(area);
        self.settle_front(0);
        self.look();
    }
    /// Wer immer vorn bleibt, liegt nach dem Fenster `raised` wieder darüber. Dessen Menüs bleiben ganz oben.
    pub fn settle_front(&mut self, raised: u32) {
        if !self.windows.iter().any(|w| w.is_on_top() && !w.has(POPUP)) {
            return;
        }
        let root = |mut id: u32| {
            for _ in 0..self.windows.len() {
                match self.find(id) {
                    Some(window) if window.parent != 0 => id = window.parent,
                    _ => break,
                }
            }
            id
        };
        let top = root(raised);
        let levels: Vec<u8> = self.windows.iter().map(|w| {
            let own = root(w.id);
            match w.has(POPUP) && own == top {
                true => 3,
                false => (if w.has(POPUP) { 0 } else { w.level() }).max(self.find(own).filter(|own| !own.is_backdrop()).map_or(0, Window::level)),
            }
        }).collect();
        if levels.windows(2).all(|two| two[0] <= two[1]) {
            return;
        }
        let mut all: Vec<(u8, Window)> = levels.into_iter().zip(core::mem::take(&mut self.windows)).collect();
        all.sort_by_key(|one| one.0);
        self.windows = all.into_iter().map(|one| one.1).collect();
        let areas: Vec<Rect> = self.windows.iter().filter(|w| w.is_on_top() && w.is_shown()).map(Window::area).collect();
        areas.into_iter().for_each(|area| self.damage(area));
    }
}

/// Siehe `NyuMarkWindow`. Liefert, was bisher galt.
pub fn mark(process: u32, id: u32, what: u32, value: u32) -> Result<u32, Status> {
    let new = value != MARK_ASK;
    let work = |desktop: &mut Desktop| {
        let window = desktop.window(id).ok_or(Status::INVALID_HANDLE)?;
        let old = match what {
            MARK_CAPTURE => {
                if new && !matches!(value, CAPTURE_SHOWN | CAPTURE_BLACK | 0x10 | CAPTURE_GONE) {
                    return Err(Status::INVALID_PARAMETER);
                }
                if new { core::mem::replace(&mut window.capture, value) } else { window.capture }
            }
            MARK_FRONT => {
                if new && value > 1 {
                    return Err(Status::INVALID_PARAMETER);
                }
                let old = window.front;
                if new && old != (value == 1) {
                    window.front = value == 1;
                    let area = window.area();
                    desktop.damage(area);
                    desktop.settle_front(0);
                }
                old.into()
            }
            MARK_ZOOM => {
                if new && value > 1 {
                    return Err(Status::INVALID_PARAMETER);
                }
                let old = desktop.plans.zoom == Some(id);
                if new && old != (value == 1) {
                    desktop.plans.zoom = (value == 1).then_some(id);
                    desktop.plans_touched();
                }
                old.into()
            }
            MARK_LEAST => {
                let old = window.smallest;
                if new {
                    desktop.set_smallest(id, ((value & 0xffff) as i32, (value >> 16) as i32));
                }
                old.0 as u32 | (old.1 as u32) << 16
            }
            _ => return Err(Status::INVALID_PARAMETER),
        };
        Ok(old)
    };
    // Fragen darf jeder, so ist es auch bei Windows.
    if new { with_own(process, id, work) } else { with(work).unwrap_or(Err(Status::INVALID_HANDLE)) }
}
/// Nimmt alle Bildschirme auf, oder mit `pressed` das Bild vom Kürzel, falls es noch wartet. Liefert, wie viele es sind.
pub fn take(pressed: bool) -> Result<u32, Status> {
    with(|desktop| {
        if !desktop.may_shoot() {
            return Err(Status::ACCESS_DENIED);
        }
        let waits = desktop.camera.fresh.take().is_some_and(|since| time::now() - since < WAITS) && desktop.camera.shots.len() == desktop.count_screens();
        if !(pressed && waits) {
            desktop.camera.shots = Vec::new();
            desktop.camera.shots = desktop.shoot().ok_or(Status::NO_MEMORY)?;
        }
        Ok(desktop.camera.shots.len() as u32)
    }).unwrap_or(Err(Status::NOT_SUPPORTED))
}
pub fn forget() {
    let old = with(|desktop| core::mem::take(&mut desktop.camera.shots));
    drop(old);
}
/// Eine Zeile aus dem Bild eines Bildschirms, oder aus dem Stück mit dem Zeiger. Ohne `row` nur dessen Lage und Größe.
pub fn read(screen: usize, pointer: bool, y: i32, row: Option<&mut Vec<grafik::Color>>) -> Result<[i32; 4], Status> {
    with(|desktop| {
        let shot = desktop.camera.shots.get(screen).ok_or(Status::NO_MORE_ENTRIES)?;
        let ((left, top), image) = if pointer {
            shot.pointer.as_ref().map(|one| (one.0, &one.1)).ok_or(Status::NOT_FOUND)?
        } else {
            ((0, 0), &shot.plain)
        };
        let size = image.bounds();
        if let Some(row) = row {
            if y < 0 || y >= size.bottom {
                return Err(Status::INVALID_PARAMETER);
            }
            row.clear();
            row.extend_from_slice(image.read(y));
        }
        Ok([left, top, size.right, size.bottom])
    }).unwrap_or(Err(Status::NOT_SUPPORTED))
}

/// `id` ist ein Fenster des Tests, das zu sehen ist.
#[cfg(feature = "selftest")]
pub fn test(process: u32, id: u32) {
    assert!(mark(process + 1, id, MARK_CAPTURE, CAPTURE_GONE) == Err(Status::ACCESS_DENIED) && mark(process + 1, id, MARK_CAPTURE, MARK_ASK) == Ok(CAPTURE_SHOWN));
    assert!(mark(process, id, MARK_CAPTURE, 2) == Err(Status::INVALID_PARAMETER) && mark(process, id, 7, 0) == Err(Status::INVALID_PARAMETER));
    assert!(mark(process + 1, id, MARK_ZOOM, 1) == Err(Status::ACCESS_DENIED) && mark(process, id, MARK_ZOOM, 2) == Err(Status::INVALID_PARAMETER) && mark(process, id, MARK_ZOOM, MARK_ASK) == Ok(0));
    let (kept, at) = with(|d| {
        let kept = (d.pointer, d.day.warm);
        d.activate(id);
        d.end_motions();
        let client = d.find(id).unwrap().client();
        d.pointer = (client.left + 40, client.top + 40);
        d.damage(d.all());
        d.paint();
        (kept, d.scale.rect(&Rect::sized(client.left + 120, client.top + 60, 1, 1)))
    }).unwrap();
    let color = || {
        let mut row = Vec::new();
        read(0, false, at.top, Some(&mut row)).unwrap();
        row[at.left as usize]
    };
    assert!(take(false).unwrap() as usize == with(|d| d.count_screens()).unwrap());
    let shown = color();
    let live = with(|d| d.image.read(at.top)[at.left as usize] & 0xff_ffff).unwrap();
    assert!(shown == live, "{shown:x} statt {live:x}");
    // Der Zeiger liegt daneben und nicht im Bild.
    let [left, top, width, height] = read(0, true, 0, None).expect("Kein Zeiger");
    let differs = (0..height).any(|y| {
        let (mut with, mut without) = (Vec::new(), Vec::new());
        read(0, true, y, Some(&mut with)).unwrap();
        read(0, false, top + y, Some(&mut without)).unwrap();
        with[..] != without[left as usize..(left + width) as usize]
    });
    assert!(differs, "Der Zeiger fehlt oder steht im Bild");
    // Wärmere Farben am Abend sind nur fürs Auge.
    with(|d| { d.day.warm = true; d.damage(d.all()); d.paint(); });
    take(false).unwrap();
    assert!(color() == shown);
    with(|d| { d.day.warm = false; d.damage(d.all()); d.paint(); });
    assert!(mark(process, id, MARK_CAPTURE, CAPTURE_BLACK) == Ok(CAPTURE_SHOWN));
    take(false).unwrap();
    assert!(color() == 0, "{:x} statt Schwarz", color());
    assert!(mark(process, id, MARK_CAPTURE, CAPTURE_GONE) == Ok(CAPTURE_BLACK));
    let style = with(|d| d.find(id).unwrap().style).unwrap();
    take(false).unwrap();
    assert!(color() != 0 && with(|d| d.find(id).unwrap().style) == Some(style));
    mark(process, id, MARK_CAPTURE, CAPTURE_SHOWN).unwrap();
    // Das Bild vom Kürzel gilt genau einmal.
    with(|d| { d.paint(); d.shoot_for_later(); assert!(d.camera.fresh.is_some()); });
    take(true).unwrap();
    assert!(color() == shown && with(|d| d.camera.fresh) == Some(None));
    forget();
    assert!(read(0, false, 0, None) == Err(Status::NO_MORE_ENTRIES));
    with(|d| { (d.pointer, d.day.warm) = kept; d.damage(d.all()); d.paint(); });
}
/// `a` und `b` sind zwei Fenster des Tests nebeneinander im Stapel.
#[cfg(feature = "selftest")]
pub fn test_front(process: u32, a: u32, b: u32) {
    let above = |a: u32, b: u32| with(|d| d.at(a) > d.at(b)).unwrap();
    let active = with(|d| d.active).unwrap();
    with(|d| d.activate(b));
    assert!(above(b, a) && mark(process, a, MARK_FRONT, 1) == Ok(0) && above(a, b));
    with(|d| d.activate(b));
    assert!(above(a, b) && with(|d| d.active) == Some(b), "Nicht mehr vorn");
    assert!(mark(process, a, MARK_FRONT, 0) == Ok(1));
    with(|d| d.activate(b));
    assert!(above(b, a));
    // Vom Benutzer angeheftet bleibt es vorn, auch wenn das Programm es anders will. Davon erfährt es nichts.
    with(|d| d.turn_pin(a));
    assert!(above(a, b) && mark(process, a, MARK_FRONT, MARK_ASK) == Ok(0) && mark(process, a, MARK_FRONT, 0) == Ok(0) && above(a, b));
    with(|d| {
        d.paint();
        assert_eq!(d.stale(&d.all()), None, "Angeheftet");
        d.raise(b);
    });
    assert!(above(a, b));
    with(|d| {
        d.turn_pin(a);
        d.raise(b);
    });
    assert!(above(b, a));
    with(|d| { d.activate(active); d.paint(); });
}
