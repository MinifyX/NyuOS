// SPDX-License-Identifier: GPL-2.0-or-later
//! Mehrere Bildschirme. Der erste ist der Hauptbildschirm, seine Ecke ist der Nullpunkt. Leiste und Sperrbild
//! stehen auf jedem. Die anderen liegen rechts daneben oder dort, wo der Benutzer sie haben will.
//!
//! Jeder hat sein eigenes Bild und seine eigene Darstellungsgröße. Fenster, Zeiger und Leisten liegen in den Punkten der Programme,
//! die gehen ohne Lücke über alle hinweg. Echte Punkte gelten nur für den Bildschirm, der gerade dran ist, siehe `turn_to`.
use super::*;
use crate::virtio::gpu::MOST_SCREENS;
use nt::window::SCREEN_WORDS;

/// Größe in echten Punkten je Ausgang der Karte, der erste ist der Hauptbildschirm. (0, 0) = nichts angeschlossen
pub type Sizes = [(i32, i32); MOST_SCREENS];
/// Wo jeder Ausgang liegen soll, siehe `grafik::arrange::Wish`
pub type Places = [u32; MOST_SCREENS];

/// Größe in Prozent je Ausgang, die der Benutzer dafür will, 0 = wie der Hauptbildschirm
pub type Percents = [i32; MOST_SCREENS];

/// Womit für einen Bildschirm gezeichnet wird
pub struct View {
    /// Fertiges Bild, von dem Teile auf den Bildschirm kommen. Sein erster Punkt heißt wie seine Ecke, siehe `corner_on`.
    pub image: Surface,
    pub scale: Scale,
    /// Runde Ecken der Fenster in dieser Größe
    pub corner: paint::Corner,
}
impl View {
    pub fn new(mut image: Surface, scale: Scale, corner: (i32, i32)) -> Self {
        image.set_scale(scale);
        image.set_corner(corner);
        View { image, scale, corner: paint::Corner::new(scale) }
    }
}
/// Ein weiterer Bildschirm
pub struct Other {
    /// Ausgang der Karte
    pub output: usize,
    /// In echten Punkten
    pub size: (i32, i32),
    /// In den Punkten, mit denen auch Programme rechnen
    pub area: Rect,
    /// So heißt sein erster Punkt, wenn man in seinen echten Punkten zählt.
    pub corner: (i32, i32),
    /// Ist er gerade dran, liegt hier das des Hauptbildschirms, siehe `turn_to`.
    pub view: View,
    pub wallpaper: Option<Surface>,
    /// Dahin geht es über, wenn es dunkel wird.
    pub evening: Option<Surface>,
    /// Siehe `Desktop::scene`
    pub scene: Option<[u32; 2]>,
    /// Eigenes Bild fürs Sperrbild
    pub lock_picture: Option<Surface>,
}

/// Bildschirm, auf dem das meiste davon liegt, sonst der nächste
pub fn home(areas: &[Rect], frame: &Rect) -> usize {
    let share = |area: &Rect| {
        let both = area.meet(frame);
        i64::from(both.width().max(0)) * i64::from(both.height().max(0))
    };
    let apart = |area: &Rect| {
        let gap = |low: i32, high: i32, from: i32, to: i32| i64::from((from - high).max(low - to).max(0));
        let (x, y) = (gap(area.left, area.right, frame.left, frame.right), gap(area.top, area.bottom, frame.top, frame.bottom));
        x * x + y * y
    };
    // Bei Gleichstand der vordere
    (0..areas.len()).min_by_key(|&at| (-share(&areas[at]), apart(&areas[at]))).unwrap_or(0)
}
/// Größe jedes Ausgangs. Was der Benutzer wollte, gilt, solange es auf den Bildschirm passt.
pub fn scales(main: Scale, sizes: &Sizes, percents: &Percents) -> [Scale; MOST_SCREENS] {
    core::array::from_fn(|output| match percents[output] {
        0 => main,
        _ if output == 0 => main,
        percent => Scale::new(percent).limited(sizes[output]),
    })
}
/// Legt die weiteren Bildschirme um den ersten, siehe `grafik::arrange`. `image` liefert für jeden ein Bild in seiner Größe.
pub fn layout(scales: &[Scale; MOST_SCREENS], sizes: &Sizes, places: &Places, mut image: impl FnMut(usize, (i32, i32)) -> Result<Surface, Status>) -> Result<Vec<Other>, Status> {
    let spots = grafik::arrange::spots(scales, sizes, places);
    spots.into_iter().zip(sizes).enumerate().skip(1).filter_map(|(output, (spot, &size))| {
        let spot = spot?;
        Some(image(output, size).map(|image| {
            Other { output, size, area: spot.area, corner: spot.corner, view: View::new(image, scales[output], spot.corner), wallpaper: None, evening: None, scene: None, lock_picture: None }
        }))
    }).collect()
}
/// Teil einer Zeile aus einem Bild. Was daneben liegt, wird schwarz.
pub fn copy_row(image: &Surface, y: i32, first: i32, row: &mut [grafik::Color]) {
    let from = if y < image.bounds().bottom { image.read(y).get(first as usize..).unwrap_or(&[]) } else { &[] };
    let count = from.len().min(row.len());
    row[..count].copy_from_slice(&from[..count]);
    row[count..].fill(0);
}

impl Desktop {
    /// Alle Bildschirme, der erste zuerst
    pub fn areas(&self) -> Vec<Rect> {
        core::iter::once(self.bounds).chain(self.others.iter().map(|other| other.area)).collect()
    }
    /// Kleinstes Rechteck um alle
    pub fn all(&self) -> Rect {
        self.others.iter().fold(self.bounds, |all, other| all.join(&other.area))
    }
    pub fn sizes(&self) -> Sizes {
        let mut sizes = [(0, 0); MOST_SCREENS];
        sizes[0] = real_size(&self.screen);
        self.others.iter().for_each(|other| sizes[other.output] = other.size);
        sizes
    }
    /// Von jetzt an gelten `image`, `scale` und `corner` für diesen Bildschirm. Wer das ändert, stellt danach wieder auf den ersten.
    pub fn turn_to(&mut self, at: usize) {
        for at in [core::mem::replace(&mut self.view, at), at] {
            if let Some(view) = at.checked_sub(1).and_then(|at| self.others.get_mut(at)).map(|other| &mut other.view) {
                core::mem::swap(&mut self.image, &mut view.image);
                core::mem::swap(&mut self.scale, &mut view.scale);
                core::mem::swap(&mut self.corner, &mut view.corner);
            }
        }
    }
    /// Führt das für einen anderen Bildschirm aus als den, der gerade dran ist.
    pub fn on<T>(&mut self, at: usize, work: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.view;
        self.turn_to(at);
        let result = work(self);
        self.turn_to(before);
        result
    }
    /// So groß erscheint dort alles, egal welcher gerade dran ist.
    pub fn scale_on(&self, at: usize) -> Scale {
        let other = |at: usize| at.checked_sub(1).and_then(|at| self.others.get(at)).map(|other| other.view.scale);
        match at {
            _ if at == self.view => self.scale,
            0 => other(self.view).unwrap_or(self.scale),
            _ => other(at).unwrap_or(self.scale_on(0)),
        }
    }
    /// Größe für ein Fenster, das dort liegt
    pub fn scale_for(&self, frame: &Rect) -> Scale {
        self.scale_on(self.screen_of(frame))
    }
    /// Erscheint auf einem Bildschirm etwas anders groß als auf einem anderen?
    pub fn is_mixed(&self) -> bool {
        (1..self.count_screens()).any(|at| self.scale_on(at) != self.scale_on(0))
    }
    /// Meldet einen Teil eines Bilds, das für `scale` gezeichnet ist und mit seiner Ecke bei `place` liegt. `part` zählt in echten Punkten ab dort.
    pub fn damage_part(&mut self, scale: Scale, place: (i32, i32), part: &Rect, within: &Rect) {
        let area = scale.around(&part.moved(scale.to(place.0), scale.to(place.1)));
        // Auf einem Bildschirm mit anderer Größe rundet es anders und mischt mit den Nachbarn.
        let area = if self.is_mixed() { area.grown(2) } else { area };
        self.damage(area.meet(within));
    }
    /// Der Schreibtisch hat eine Fläche für alle Bildschirme. Darauf liegen sie nebeneinander, jeder in seinen echten Punkten: Hier beginnt dieser.
    pub fn strip_on(&self, at: usize) -> i32 {
        (0..at).map(|at| self.real_on(at).0).sum()
    }
    /// Sein erster echter Punkt
    pub fn corner_on(&self, at: usize) -> (i32, i32) {
        at.checked_sub(1).and_then(|at| self.others.get(at)).map_or((0, 0), |other| other.corner)
    }
    /// Größe in echten Punkten
    pub fn real_on(&self, at: usize) -> (i32, i32) {
        at.checked_sub(1).and_then(|at| self.others.get(at)).map_or(real_size(&self.screen), |other| other.size)
    }
    /// Bildschirm an dieser Stelle
    pub fn screen_at(&self, (x, y): (i32, i32)) -> Option<usize> {
        if self.bounds.contains(x, y) {
            return Some(0);
        }
        self.others.iter().position(|other| other.area.contains(x, y)).map(|at| at + 1)
    }
    pub fn screen_of(&self, frame: &Rect) -> usize {
        if self.others.is_empty() { 0 } else { home(&self.areas(), frame) }
    }
    pub fn area_on(&self, at: usize) -> Rect {
        at.checked_sub(1).and_then(|at| self.others.get(at)).map_or(self.bounds, |other| other.area)
    }
    /// Platz für Fenster neben der Leiste
    pub fn work_on(&self, at: usize) -> Rect {
        self.work_in(self.area_on(at))
    }
    /// Der Zeiger bleibt auf den Bildschirmen, auch wenn einer kleiner ist als der daneben.
    pub fn keep_on(&self, (x, y): (i32, i32)) -> (i32, i32) {
        let inside = |area: Rect| (x.clamp(area.left, area.right - 1), y.clamp(area.top, area.bottom - 1));
        let place = inside(self.all());
        if self.screen_at(place).is_some() { place } else { inside(self.area_on(self.screen_at(self.pointer).unwrap_or(0))) }
    }

    /// Nach `rearrange`: Hintergründe und Sperrbild in der neuen Größe
    pub fn fit_screens(&mut self) {
        self.panes.clear();
        self.fit_wallpapers();
        self.fit_lock_pictures();
        self.rearrange_lock();
    }
    /// Jeder weitere Bildschirm bekommt den Hintergrund in seiner Größe. Ein eigenes Bild wird erst einmal gestreckt.
    pub fn fit_wallpapers(&mut self) {
        for other in self.others.iter_mut().filter(|other| other.wallpaper.is_none()) {
            let Some(mut image) = Surface::new(other.size.0, other.size.1, 0) else { continue };
            match &self.wallpaper {
                Some(own) if self.own_wallpaper => paint::stretch(own, &mut image),
                _ => grafik::wallpaper(&mut grafik::Canvas::new(&mut image), other.size.0, other.size.1, &grafik::RINGS[0]),
            }
            other.wallpaper = Some(image);
            other.scene = self.scene.filter(|_| self.own_wallpaper);
            other.evening = self.evening.as_ref().filter(|_| self.own_wallpaper).and_then(|own| {
                let mut image = Surface::new(other.size.0, other.size.1, 0)?;
                paint::stretch(own, &mut image);
                Some(image)
            });
        }
        self.fit_evening();
    }
    /// Der gezeichnete Ring bekommt seine Nachtfassung erst, wenn sie zu sehen ist. Reicht der Speicher nicht, wird er nur dunkler.
    pub fn fit_evening(&mut self) {
        let Some(ring) = grafik::evening(grafik::RINGS[0].key).filter(|_| self.day.share > 0 && !self.own_wallpaper) else { return };
        let size = real_size(&self.screen);
        for (evening, (width, height)) in core::iter::once((&mut self.evening, size)).chain(self.others.iter_mut().map(|other| (&mut other.evening, other.size))).filter(|one| one.0.is_none()) {
            *evening = Surface::new(width, height, 0).map(|mut image| {
                grafik::wallpaper(&mut grafik::Canvas::new(&mut image), width, height, ring);
                image
            });
        }
    }
    /// Windows+Umschalt mit einem Pfeil: auf den nächsten Bildschirm, an dieselbe Stelle
    pub fn carry_over(&mut self, id: u32, right: bool) {
        let count = self.others.len() + 1;
        let Some(window) = self.find(id).filter(|_| count > 1) else { return };
        let (frame, normal, style, least) = (window.frame, window.normal, window.style, window.smallest);
        let from = self.screen_of(&frame);
        let to = (from + if right { 1 } else { count - 1 }) % count;
        let (old, new) = (self.area_on(from), self.work_on(to));
        let moved = |frame: &Rect| {
            let (mut width, mut height) = (frame.width(), frame.height());
            if style & RESIZABLE != 0 {
                (width, height) = (width.min(new.width().max(MIN_SIZE.0)), height.min(new.height().max(MIN_SIZE.1)));
            }
            let place = |at: i32, low: i32, high: i32| at.min(high).max(low);
            Rect::sized(place(frame.left - old.left + self.area_on(to).left, new.left, new.right - width),
                place(frame.top - old.top + self.area_on(to).top, new.top, new.bottom - height), width, height)
        };
        let zone = self.zone_of(&frame, least);
        let (target, normal) = match zone {
            _ if style & MAXIMIZED != 0 => (new, moved(&normal)),
            Some(zone) => (zone.fit(&new, least), moved(&normal)),
            None => (moved(&frame), moved(&frame)),
        };
        // Reicht der Speicher nicht, bleibt es, wo es ist.
        if self.reshape(id, target, style).is_ok() {
            if let Some(window) = self.window(id) {
                window.normal = normal;
            }
        }
    }
}

/// Siehe `NyuQueryScreens`.
pub fn list() -> Result<[[i32; SCREEN_WORDS]; MOST_SCREENS], Status> {
    let desktop = DESKTOP.lock();
    let desktop = desktop.as_ref().ok_or(Status::NOT_SUPPORTED)?;
    let mut list = [[0; SCREEN_WORDS]; MOST_SCREENS];
    for (at, entry) in list.iter_mut().enumerate().take(desktop.others.len() + 1) {
        let (area, work) = (desktop.area_on(at), desktop.work_on(at));
        let (size, output) = (desktop.real_on(at), at.checked_sub(1).map_or(0, |at| desktop.others[at].output));
        *entry = [area.left, area.top, area.right, area.bottom, work.left, work.top, work.right, work.bottom, size.0, size.1, desktop.scale_on(at).percent(), output as i32];
    }
    Ok(list)
}
