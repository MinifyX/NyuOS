// SPDX-License-Identifier: GPL-2.0-or-later
//! Rückmeldung beim Öffnen: Das Symbol steht sofort in der Leiste und hüpft, darunter läuft ein bunter Strich, bis das Fenster da ist.
//! Dauert es lange oder klappt es nicht, sagt es ein Hinweis darüber.
//!
//! Gerechnet wird nur zwischen zwei Bildern. Ein Bild entsteht in Teilen, und das Symbol stünde sonst in jedem woanders.
use super::{paint::{plate, TITLE_SIZE}, pins::Item, *};
use alloc::{format, vec};
use grafik::{motion::{hop, Curve, HOP, HOP_LONG, WHOLE}, pane::Inks, Canvas, BOLD, NORMAL};
use nt::option::*;

/// So schnell schiebt sich ein Symbol in die Leiste und wieder heraus.
const SLIDE: u64 = 260 * MILLISECOND;
/// Von einem Hüpfer zum nächsten
const AGAIN: u64 = 1500 * MILLISECOND;
/// Einmal hin und her mit dem Strich
const ROUND: u64 = 1200 * MILLISECOND;
const SHAKE: u64 = 900 * MILLISECOND;
/// So lange dreht sich am Zeiger ein Ring.
const RING: u64 = 900 * MILLISECOND;
/// Danach hüpft nichts mehr, und der Hinweis kommt.
const SLOW: u64 = 5 * SECOND;
/// Manche Programme haben nie ein Fenster.
const ENOUGH: u64 = 30 * SECOND;
/// So lange steht da, dass es nicht geklappt hat.
const TOLD: u64 = 5 * SECOND;
const MOST: usize = 8;
/// So lang ist der Strich, und so lang das bunte Stück darin.
pub const LINE: i32 = 24;
const PIECE: i32 = 12;

/// Was gerade gewählt wurde. Wer etwas wählt, hat den Schreibtisch oft schon in der Hand. `None` ist kein Programm, sondern eine Datei oder Adresse.
static CHOSEN: Mutex<VecDeque<Option<String>>> = Mutex::new(VecDeque::new());
pub fn choose(path: Option<&str>) {
    let mut chosen = CHOSEN.lock();
    if chosen.len() < MOST {
        chosen.push_back(path.map(String::from));
    }
}

/// Wie es gerade aussieht. Längen in 1/256 Punkten
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Pose {
    /// So viel seines Platzes hat es, bis 256.
    wide: i32,
    up: i32,
    aside: i32,
    /// Wo das bunte Stück im Strich ist, bis 256
    line: Option<i32>,
}
pub struct Launch {
    path: String,
    since: u64,
    /// Das Programm und was es selbst gestartet hat, solange es läuft
    processes: Vec<u32>,
    /// Fenster, die es vorher schon gab
    before: Vec<u32>,
    /// Sein erstes Fenster, und seit wann
    window: Option<(u32, u64)>,
    /// Warum es nicht geklappt hat, und wann
    failed: Option<(u64, String)>,
    /// Ab hier geht das Symbol wieder.
    leaves: Option<u64>,
    pose: Pose,
}
impl Launch {
    fn is_open(&self) -> bool {
        self.window.is_none() && self.leaves.is_none()
    }
    /// `None`, wenn es vorbei ist.
    fn pose_at(&self, now: u64, hops: bool, calm: bool) -> Option<Pose> {
        let gone = now.saturating_sub(self.since);
        let part = |from: u64| (now.saturating_sub(from).min(SLIDE) * WHOLE as u64 / SLIDE) as i32;
        let grown = if calm { WHOLE } else { Curve([200, 900, 300, 1000]).at(part(self.since)) };
        let left = match self.leaves {
            Some(from) if now >= from + if calm { 0 } else { SLIDE } => return None,
            Some(from) if now > from => WHOLE - Curve([400, 0, 1000, 1000]).at(part(from)),
            _ => WHOLE,
        };
        // Ein Hüpfer geht zu Ende, auch wenn das Fenster schon da ist.
        let hopping = hops && !calm && self.leaves.is_none() && gone % AGAIN < HOP_LONG && gone / AGAIN * AGAIN < SLOW;
        let up = match self.window {
            Some((_, at)) if !hopping || gone / AGAIN != at.saturating_sub(self.since) / AGAIN || at.saturating_sub(self.since) % AGAIN >= HOP_LONG => return None,
            _ if hopping => hop(gone % AGAIN),
            _ => 0,
        };
        let aside = match &self.failed {
            Some((from, _)) if !calm && now < from + SHAKE => {
                // Je 450 ms: links, rechts, links, rechts, Mitte
                const PLACES: [i64; 6] = [0, -1024, 1024, -1024, 1024, 0];
                let at = (now.saturating_sub(*from) % (SHAKE / 2) * 5 * 256 / (SHAKE / 2)) as i64;
                let [first, last] = [0, 1].map(|next| PLACES[(at / 256) as usize + next]);
                (first + (last - first) * (at % 256) / 256) as i32
            }
            _ => 0,
        };
        let line = self.is_open().then(|| {
            let at = (gone % ROUND * 512 / ROUND) as i32;
            let at = if at < 256 { at } else { 511 - at };
            if calm { 0 } else { Curve([400, 0, 600, 1000]).at(at * (WHOLE / 256)) / (WHOLE / 256) }
        });
        Some(Pose { wide: grown.min(left).clamp(0, WHOLE) / (WHOLE / 256), up, aside, line })
    }
}
/// Hinweis über einem Symbol
#[derive(Clone, PartialEq)]
pub struct Hint {
    pub area: Rect,
    title: String,
    text: String,
}
#[derive(Default)]
pub struct Launches {
    all: Vec<Launch>,
    /// Programme, die für den Schreibtisch etwas öffnen, siehe `shell::open_chosen`
    openers: VecDeque<u32>,
    /// Wann zuletzt etwas gewählt wurde, und ob sich deshalb am Zeiger ein Ring dreht
    chosen: u64,
    ring: bool,
    last: u64,
    /// Wo im letzten Bild etwas hüpfte
    areas: Vec<Rect>,
    pub hint: Option<Hint>,
}

/// Der Kernel hat gestartet, was unter diesem Pfad gewählt wurde.
pub fn started(path: &str, process: u32) {
    with(|desktop| {
        desktop.take_chosen();
        let launch = desktop.launches.all.iter_mut().find(|one| one.is_open() && one.processes.is_empty() && one.path.eq_ignore_ascii_case(path));
        if let Some(launch) = launch {
            launch.processes.push(process);
        }
    });
}
/// Dieses Programm öffnet gleich etwas anderes, das der Benutzer gewählt hat.
pub fn opens(process: u32) {
    with(|desktop| {
        desktop.launches.openers.truncate(MOST - 1);
        desktop.launches.openers.push_front(process);
    });
}
/// Es ließ sich nicht starten.
pub fn failed(path: &str) {
    with(|desktop| {
        desktop.take_chosen();
        let now = time::now();
        let launch = desktop.launches.all.iter_mut().find(|one| one.is_open() && one.processes.is_empty() && one.path.eq_ignore_ascii_case(path));
        if let Some(launch) = launch {
            // Den Grund nennt schon eine Meldung.
            (launch.failed, launch.leaves) = (Some((now, String::new())), Some(now + SHAKE));
        }
    });
}
/// Ein Programm ist zu Ende. `reason`, wenn etwas nicht stimmt. Liefert, ob das jetzt über seinem Symbol steht.
pub fn ended(process: u32, reason: Option<&str>) -> bool {
    with(|desktop| {
        desktop.launches.openers.retain(|&one| one != process);
        desktop.find_windows();
        let now = time::now();
        let Some(launch) = desktop.launches.all.iter_mut().find(|one| one.processes.contains(&process)) else { return false };
        launch.processes.retain(|&one| one != process);
        if !launch.processes.is_empty() || !launch.is_open() {
            return false;
        }
        match reason {
            Some(reason) => (launch.failed, launch.leaves) = (Some((now, reason.into())), Some(now + TOLD)),
            // Vielleicht hat es den Auftrag nur weitergegeben. Einen Hüpfer lang ist es trotzdem zu sehen.
            None => launch.leaves = Some(now.max(launch.since + HOP_LONG)),
        }
        reason.is_some()
    }).unwrap_or(false)
}

impl Desktop {
    /// Ein Prozess hat einen anderen gestartet. `file`: der Pfad, wenn er Fenster haben kann und der andere für den Benutzer öffnet
    pub fn launch_child(&mut self, parent: u32, child: u32, file: Option<&str>) {
        if let Some(launch) = self.launches.all.iter_mut().find(|one| one.processes.contains(&parent)) {
            return launch.processes.push(child);
        }
        let opens = self.launches.openers.contains(&parent);
        if let Some(path) = file.filter(|path| opens || !path.eq_ignore_ascii_case(start::FILES)) {
            self.begin_launch(path);
            if let Some(launch) = self.launches.all.last_mut() {
                launch.processes = vec![child];
            }
        }
    }
    pub fn is_opening(&self, process: u32) -> bool {
        self.launches.openers.contains(&process)
    }
    fn take_chosen(&mut self) {
        loop {
            // Eigene Anweisung, sonst bliebe die Sperre bis zum Ende.
            let next = CHOSEN.lock().pop_front();
            let Some(path) = next else { return };
            self.launches.chosen = time::now();
            if let Some(path) = path {
                self.begin_launch(&path);
            }
        }
    }
    fn begin_launch(&mut self, path: &str) {
        let now = time::now();
        self.launches.chosen = now;
        if self.launches.all.len() >= MOST {
            self.launches.all.remove(0);
        }
        let before = self.windows.iter().filter(|w| w.is_program()).map(|w| w.id).collect();
        self.launches.all.push(Launch { path: path.into(), since: now, processes: Vec::new(), before, window: None, failed: None, leaves: None, pose: Pose::default() });
        self.damage_taskbar();
    }
    /// Einmal hüpfen, weil dieses Fenster gesehen werden möchte
    pub fn hop_window(&mut self, id: u32) {
        let Some(window) = self.find(id) else { return };
        let (path, now) = (dock::path_of(window), time::now());
        if self.launches.all.len() < MOST && !self.launches.all.iter().any(|one| one.window.is_some_and(|window| window.0 == id)) {
            self.launches.all.push(Launch { path, since: now, processes: Vec::new(), before: Vec::new(), window: Some((id, now)), failed: None, leaves: None, pose: Pose::default() });
        }
    }
    pub fn forget_launches(&mut self) {
        self.launches = Launches::default();
        CHOSEN.lock().clear();
    }
    /// Welche Programme haben inzwischen ein Fenster?
    fn find_windows(&mut self) {
        let mut all = core::mem::take(&mut self.launches.all);
        for launch in all.iter_mut().filter(|one| one.is_open()) {
            let own = |w: &&Window| w.is_program() && !w.away && w.frame.width() >= LINE && w.frame.height() >= LINE && !launch.before.contains(&w.id)
                && (w.process().is_some_and(|id| launch.processes.contains(&id)) || dock::path_of(w).eq_ignore_ascii_case(&launch.path));
            launch.window = self.windows.iter().find(own).map(|w| (w.id, time::now()));
        }
        self.launches.all = all;
    }
    /// Solange eine Frage davor steht, ruht alles. Was inzwischen ein Fenster hat, soll trotzdem nicht doppelt dastehen.
    pub fn settle_launches(&mut self) {
        let count = self.launches.all.len();
        self.find_windows();
        self.launches.all.retain(|one| one.window.is_none());
        if self.launches.all.len() != count {
            core::mem::take(&mut self.launches.areas).into_iter().for_each(|area| self.damage(area));
            self.damage_taskbar();
        }
    }
    /// Bewegt alles weiter. Liefert, wann das nächste Bild fällig ist.
    pub fn animate_launches(&mut self) -> Option<u64> {
        self.move_launches(time::now())
    }
    fn move_launches(&mut self, now: u64) -> Option<u64> {
        self.take_chosen();
        // Solange der Bildschirm gesperrt war oder eine Frage davor stand, zählt die Zeit nicht.
        let gap = now.saturating_sub(self.launches.last);
        if self.launches.last != 0 && gap > SECOND {
            for launch in &mut self.launches.all {
                launch.since += gap;
                launch.leaves.iter_mut().for_each(|at| *at += gap);
                launch.failed.iter_mut().for_each(|failed| failed.0 += gap);
            }
        }
        self.launches.last = if self.launches.all.is_empty() { 0 } else { now };
        self.find_windows();
        let (hops, calm) = (self.row.set.has(DOCK_HOPS), self.is_calm());
        let (mut moved, mut all) = (false, core::mem::take(&mut self.launches.all));
        all.retain_mut(|launch| {
            if launch.is_open() && now >= launch.since + ENOUGH {
                launch.leaves = Some(now);
            }
            let Some(pose) = launch.pose_at(now, hops, calm) else {
                moved = true;
                return false;
            };
            moved |= pose.wide != launch.pose.wide || launch.window.is_some() && pose.line != launch.pose.line;
            launch.pose = pose;
            true
        });
        self.launches.all = all;
        let after = self.launch_areas();
        // Rückt etwas, ist die ganze Leiste neu, sonst nur, was hüpft. Ein Dock war vorher vielleicht breiter.
        let before = core::mem::replace(&mut self.launches.areas, after.clone());
        before.into_iter().chain(after).for_each(|area| self.damage(area));
        if moved {
            self.damage_taskbar();
        }
        let hint = self.new_hint(now);
        if hint != self.launches.hint {
            for old in [core::mem::replace(&mut self.launches.hint, hint), self.launches.hint.clone()].into_iter().flatten() {
                self.damage(old.area);
            }
        }
        let until = self.launches.chosen + RING;
        let ring = self.launches.chosen != 0 && now < until && !self.launches.all.iter().any(|one| one.window.is_some() || one.failed.is_some());
        if ring != self.launches.ring {
            self.launches.ring = ring;
            self.damage(grafik::pointer_area(self.pointer));
        }
        if !self.launches.all.is_empty() {
            self.fetch_icons();
            self.look();
        }
        // Ohne Bewegung ändert sich nur selten etwas.
        let next = (!self.launches.all.is_empty()).then_some(now + if calm { SECOND / 10 } else { SECOND / 60 });
        next.into_iter().chain(ring.then_some(until)).min()
    }
    /// Dreht sich am Zeiger ein Ring? Nur beim gewöhnlichen Pfeil, alles andere sagt gerade etwas Wichtigeres.
    pub fn has_ring(&self) -> bool {
        self.launches.ring
    }

    /// Programme, die noch kein Fenster haben: Pfad, und wie viel Platz sie gerade bekommen, bis 256
    pub fn launching(&self) -> impl Iterator<Item = (&str, i32)> {
        self.launches.all.iter().filter(|one| one.window.is_none()).map(|one| (one.path.as_str(), one.pose.wide))
    }
    /// Wie weit das Symbol dieses Programms gerade aus seiner Ruhe ist: nach innen und zur Seite. Und wo der Strich steht
    pub fn launch_pose(&self, path: &str) -> ([i32; 2], Option<i32>) {
        let own = self.launches.all.iter().rfind(|one| one.path.eq_ignore_ascii_case(path));
        own.map_or(([0; 2], None), |one| ([one.pose.up, one.pose.aside], one.pose.line))
    }
    /// Dasselbe für ein Fenster, das gerade erst gekommen ist
    pub fn window_hop(&self, id: u32) -> i32 {
        self.launches.all.iter().find(|one| one.window.is_some_and(|window| window.0 == id)).map_or(0, |one| one.pose.up)
    }
    /// Was sich beim Hüpfen ändert, in der gewöhnlichen Leiste. Das Dock zeichnet sich als Ganzes neu.
    fn launch_areas(&self) -> Vec<Rect> {
        let all = &self.launches.all;
        if all.is_empty() {
            return Vec::new();
        }
        let mut areas = Vec::new();
        for at in 0..self.count_screens() {
            if self.bar_zone(at).is_empty() {
                continue;
            }
            if self.has_dock() {
                areas.push(self.dock_part(at));
                continue;
            }
            // Zusammen sind es wenige, und meistens stehen sie nebeneinander.
            let hops = |item: &Item| match item {
                Item::Window(id) => all.iter().any(|one| one.window.is_some_and(|window| window.0 == *id)),
                Item::Pinned(path) | Item::Passing(path) => all.iter().any(|one| one.path.eq_ignore_ascii_case(path)),
            };
            areas.extend(self.cells_on(at).1.into_iter().filter(|one| hops(&one.0)).map(|one| one.1).map(|area| area.join(&self.inward(&area, HOP))).map(|area| area.grown(4).meet(&self.area_on(at))));
        }
        areas
    }
    /// So weit weg vom Rand des Bildschirms
    pub fn inward(&self, area: &Rect, by: i32) -> Rect {
        match self.dock.look.side() {
            BAR_BOTTOM => area.moved(0, -by),
            BAR_TOP => area.moved(0, by),
            BAR_LEFT => area.moved(by, 0),
            _ => area.moved(-by, 0),
        }
    }

    /// Der neueste Fehler zuerst, sonst was schon lange lädt
    fn new_hint(&self, now: u64) -> Option<Hint> {
        let all = &self.launches.all;
        let told = |one: &&Launch| one.failed.as_ref().is_some_and(|failed| !failed.1.is_empty()) && one.leaves.is_some_and(|at| now < at);
        let slow = |one: &&Launch| one.is_open() && now >= one.since + SLOW;
        let launch = all.iter().rfind(told).or_else(|| all.iter().rfind(slow))?;
        let name = self.start.name_of(&launch.path);
        let (title, text) = match &launch.failed {
            Some((_, reason)) => (format!("{name} ließ sich nicht starten"), reason.clone()),
            None => (format!("{name} startet noch …"), String::new()),
        };
        let here = self.dock.here;
        if self.bar_zone(here).is_empty() {
            return None;
        }
        let (middle, away) = if self.has_dock() { self.dock_middle(here, &launch.path)? } else {
            // The newest of them stands last.
            let area = self.cells_on(here).1.into_iter().rfind(|(item, _)| matches!(item, Item::Pinned(path) | Item::Passing(path) if path.eq_ignore_ascii_case(&launch.path)))?.1;
            (self.along(((area.left + area.right) / 2, (area.top + area.bottom) / 2)), bar::LABEL_GAP)
        };
        let font = if text.is_empty() { &NORMAL } else { &BOLD };
        let width = font.width(&title, TITLE_SIZE).max(NORMAL.width(&text, TITLE_SIZE)).min(bar::LABEL_MOST - 28) + 28;
        let height = bar::LABEL + if text.is_empty() { 4 } else { 6 + NORMAL.line(TITLE_SIZE) };
        Some(Hint { area: self.beside_on(here, middle, (width, height), away), title, text })
    }
    pub fn launch_hint_into(&self, canvas: &mut Canvas, cache: &mut TextCache) {
        let Some(Hint { area, title, text }) = &self.launches.hint else { return };
        canvas.field(area, CONTROL_RADIUS, tone(BORDER), tone(SURFACE));
        let (left, width, line) = (area.left + 14, area.width() - 28, NORMAL.line(TITLE_SIZE));
        if text.is_empty() {
            return canvas.text_within(cache, &NORMAL, TITLE_SIZE, left, area.top + (area.height() - line) / 2, width, title, tone(INK));
        }
        let top = area.top + (area.height() - 2 * line) / 2;
        canvas.text_within(cache, &BOLD, TITLE_SIZE, left, top, width, title, tone(INK));
        canvas.text_within(cache, &NORMAL, TITLE_SIZE, left, top + line, width, text, tone(MUTED));
    }
    /// Der Strich unter einem Symbol, solange es lädt. `at` steht in `Pose::line`.
    pub fn launch_line_into(&self, canvas: &mut Canvas, mark: impl Fn(i32, i32) -> Rect, at: i32, inks: &Inks) {
        // `mark` macht aus Anfang und Ende entlang der Leiste, ab der Mitte und in 1/256 Punkten, echte Punkte.
        let all = mark(-LINE * 128, LINE * 128);
        if self.is_calm() {
            return self.pale_mark_into(canvas, all, 140);
        }
        plate(&mut canvas.real(), &all, self.scale.size(2), inks.line);
        let from = -LINE * 128 + (LINE - PIECE) * at;
        self.mark_into(canvas, mark(from, from + PIECE * 256));
    }
}

/// Vom Klick bis zum Fenster, in der Leiste und im Dock
#[cfg(feature = "selftest")]
pub fn test() {
    const PATH: &str = r"C:\Programme\Probe\langsam.exe";
    let begun = time::now();
    // So weit geht die Uhr vor. Zurückstellen ginge nicht, so lange läuft das System noch nicht.
    let ahead = core::cell::Cell::new(0);
    let later = |d: &mut Desktop, by: u64| {
        ahead.set(ahead.get() + by);
        d.launches.last = 0;
        d.move_launches(time::now() + ahead.get());
    };
    with(|d| {
        let screen = d.bounds;
        for style in [0, BAR_TOP, BAR_LEFT, BAR_RIGHT, BAR_DOCK, BAR_DOCK | BAR_LEFT, BAR_CALM, BAR_CALM | BAR_DOCK] {
            let (dock, calm) = (style & BAR_DOCK != 0, style & BAR_CALM != 0);
            d.set_bar(bar::Look(style));
            d.set_dock(dock::Set::default());
            d.forget_launches();
            ahead.set(0);
            d.pointer = (screen.right / 2, screen.bottom / 2);
            d.under = Hit::Nothing;
            let count = d.slots().1.len();
            choose(Some(PATH));
            assert!(d.animate_launches().is_some() && d.launches.all.len() == 1 && d.has_ring(), "{style:#x}");
            d.damage(d.all());
            d.paint();
            // Es wächst hinein, hüpft und kommt wieder herunter.
            later(d, HOP_LONG * 30 / 100);
            let pose = d.launches.all[0].pose;
            assert!(pose.line.is_some() && if calm { (pose.up, pose.wide) == (0, 256) } else { pose.up > 20 * 256 && pose.wide > 200 }, "{style:#x}: {pose:?}");
            d.paint();
            assert_eq!(d.stale(&screen), None, "{style:#x}: hüpfend");
            later(d, HOP_LONG);
            assert!(d.launches.all[0].pose.up == 0 && d.launches.all[0].pose.wide == 256 && d.launches.hint.is_none(), "{style:#x}");
            assert!(d.slots().1.len() == count, "Ohne Fenster lässt sich nichts anklicken");
            if !dock {
                let (button, items) = d.cells_on(0);
                let (new, items): (Vec<_>, Vec<_>) = items.into_iter().partition(|one| matches!(one.0, Item::Passing(_)));
                let new: Vec<Rect> = new.into_iter().map(|one| one.1).collect();
                assert!(new.len() == 1 && new[0].meet(&d.bar()) == new[0] && new[0].meet(&button).is_empty() && items.iter().all(|one| one.1.meet(&new[0]).is_empty()), "{style:#x}: {new:?}");
            }
            d.paint();
            // Nach fünf Sekunden steht ein Hinweis da.
            later(d, SLOW);
            let hint = d.launches.hint.clone().unwrap();
            assert!(hint.title == "langsam startet noch …" && hint.area.meet(&screen) == hint.area && hint.area.meet(&d.bar()).is_empty() && d.launches.all[0].pose.up == 0 && !d.has_ring(), "{style:#x}: {:?}", hint.area);
            d.paint();
            assert_eq!(d.stale(&screen), None, "{style:#x}: Hinweis");
            // Kommt das Fenster, ist beides weg.
            let window = d.add(None, 0, "Langsam".into(), Rect::sized(300, 200, 300, 200), VISIBLE | CAPTION).unwrap();
            d.launches.all[0].window = Some((window, time::now() + ahead.get()));
            later(d, 0);
            assert!(d.launches.all.is_empty() && d.launches.hint.is_none() && d.move_launches(time::now() + ahead.get()).is_none(), "{style:#x}");
            d.damage(Rect::sized(300, 200, 300, 200).grown(SHADOW));
            d.paint();
            assert_eq!(d.stale(&screen), None, "{style:#x}: Fenster da");
            // Auch hinter einer Frage bleibt nichts doppelt stehen.
            ahead.set(0);
            choose(Some(PATH));
            later(d, SLIDE);
            d.paint();
            d.settle_launches();
            assert!(d.launches.all.len() == 1, "{style:#x}: Ohne Fenster bleibt es");
            d.launches.all[0].window = Some((window, time::now()));
            d.settle_launches();
            assert!(d.launches.all.is_empty(), "{style:#x}");
            d.paint();
            assert_eq!(d.stale(&screen), None, "{style:#x}: hinter einer Frage");
            d.forget_launches();
            d.remove(window);
            // Es geht gleich wieder zu Ende.
            d.launch_child(1, 77, Some(PATH));
            d.animate_launches();
            assert!(d.launches.all.len() == 1 && d.launches.all[0].processes == [77]);
            d.launch_child(77, 78, None);
            assert!(d.launches.all[0].processes == [77, 78]);
            d.launch_child(5, 79, None);
            d.launch_child(5, 80, Some(start::FILES));
            assert!(d.launches.all.len() == 1, "Dateien startet sich für vieles selbst");
        }
        d.set_bar(bar::Look::default());
    });
    // Erst wenn das Letzte zu Ende ist, zählt es.
    assert!(!ended(77, Some("Grund")) && ended(78, Some("Grund")) && !ended(78, Some("Grund")));
    ahead.set(0);
    with(|d| {
        d.animate_launches();
        assert!(d.launches.hint.as_ref().is_some_and(|hint| hint.title == "langsam ließ sich nicht starten" && hint.text == "Grund"));
        later(d, SHAKE / 10);
        assert!(d.launches.all[0].pose.aside < -500 && d.launches.all[0].pose.line.is_none(), "{:?}", d.launches.all[0].pose);
        d.paint();
        assert_eq!(d.stale(&d.all()), None, "geschüttelt");
        later(d, TOLD + SLIDE);
        assert!(d.launches.all.is_empty() && d.launches.hint.is_none());
        // Gibt es den Auftrag weiter oder hat es nie ein Fenster, geht es still.
        for quick in [true, false] {
            ahead.set(0);
            choose(Some(PATH));
            d.animate_launches();
            if quick { d.launches.all[0].leaves = Some(time::now()) } else { later(d, ENOUGH) }
            later(d, SLIDE);
            assert!(d.launches.all.is_empty() && d.launches.hint.is_none(), "{quick}");
        }
        // Eine Datei hat kein Symbol, aber der Klick kam an.
        choose(None);
        d.launches.chosen = 0;
        assert!(d.animate_launches().is_some() && d.has_ring() && d.launches.all.is_empty());
    });
    with(|d| {
        d.forget_launches();
        d.damage(d.all());
    });
    crate::println!("Test Programmstart: OK ({} ms)", (time::now() - begun) / MILLISECOND);
}
