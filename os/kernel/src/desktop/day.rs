// SPDX-License-Identifier: GPL-2.0-or-later
//! Hell, gedämpft, dunkel oder nach Uhrzeit, siehe `OPTION_SHADE`. Welche Farbe wann gilt, steht in `grafik::shade`.
use super::*;
use grafik::Pixels;
use grafik::shade::{night, DARK, DIM, TURN};
use nt::option::*;
use uhrwerk::times::Program as Counted;

/// Wer so lange nichts angefasst hat, macht gerade Pause. Und so lange wartet der Wechsel höchstens darauf.
const PAUSE: u64 = 5 * SECOND;
const PATIENCE: u64 = 15 * 60 * SECOND;

/// Wie die Wahl heißt, siehe `shade_name`
pub const SHADE_NAMES: [&str; 5] = ["Hell", "Gedämpft", "Dunkel", "Nach Uhrzeit", "Nach Sonne"];
/// So lange blendet ein Wechsel über. Kommt er von selbst, wechselt nur die Schrift, und das darf ruhiger sein.
const FADE: u64 = 420 * MILLISECOND;
/// Was eben noch zu sehen war, ohne den Zeiger, und seit wann es verschwindet. `None`, solange noch kein Bild davon gezeichnet ist
pub struct Fade {
    old: Vec<Surface>,
    since: Option<u64>,
}

pub struct Day {
    pub option: u32,
    times: [u32; 4],
    /// Gilt gerade
    pub shade: u32,
    /// Was vom Hintergrundbild übrig bleibt
    pub picture: [u32; 3],
    /// Wie viel vom Bild für den Abend zu sehen ist, siehe `grafik::shade::share`
    pub share: u32,
    /// Fremde Fenster blenden weniger.
    calm: bool,
    /// Programme, die selbst dunkel zeichnen
    own: Vec<u32>,
    /// Seit dann wartet der Wechsel zwischen hell und dunkel.
    waits: Option<u64>,
    pub fade: Option<Fade>,
    /// Beim Fokus läuft eine Runde mit „Nicht stören“, oder es ist Fokuszeit oder Feierabend.
    quiet: bool,
    /// Bei welchem davon, so steht es bei den Mitteilungen
    pub why: &'static str,
    /// Feierabend: Das Bild ist wärmer.
    pub warm: bool,
    /// Ruhiges Bild: Alles hinter diesem Fenster ist dunkler.
    pub front: Option<u32>,
    /// Welche Bilder gerade dran sind, wenn sie mit der Sonne wandern, siehe `nt::sun::scene`
    scene: (u32, u32, u32),
    /// Nach diesen beiden hat der Schreibtisch zuletzt gefragt, und wann.
    asked: Option<([u32; 2], u64)>,
}
impl Default for Day {
    fn default() -> Self {
        Day { option: 0, times: shade_parts(SHADE_TIMES_FIRST).unwrap_or([0; 4]), shade: 0, picture: [256; 3], share: 0, calm: false, own: Vec::new(), waits: None, fade: None, quiet: false, why: "", warm: false, front: None, scene: (nt::sun::NOON, nt::sun::NOON, 0), asked: None }
    }
}

/// Für Zeiterfassung und Wohlbefinden: was offen ist und welches davon vorn
#[derive(Default)]
pub struct Shown {
    pub open: Vec<Counted>,
    pub front: Option<usize>,
    /// Titel des Fensters vorn
    pub title: String,
    /// Wann zuletzt jemand etwas getan, getippt und am Rad gedreht hat
    pub touched: u64,
    pub typed: u64,
    pub scrolled: u64,
}
pub fn shown_programs() -> Shown {
    with(|desktop| {
        let front = desktop.front_window();
        let (mut open, mut first, mut title): (Vec<Counted>, _, _) = (Vec::new(), None, String::new());
        for window in desktop.listed().into_iter().filter_map(|id| desktop.find(id)) {
            let path = dock::path_of(window);
            let at = open.iter().position(|program| program.path == path).unwrap_or_else(|| {
                open.push(Counted::new(&path, &desktop.start.name_of(&path)));
                open.len() - 1
            });
            if front == Some(window.id) {
                (first, title) = (Some(at), window.title.clone());
            }
        }
        let (typed, scrolled) = desktop.last_work();
        Shown { open, front: first, title, touched: desktop.last_touch(), typed, scrolled }
    }).unwrap_or_default()
}

impl Desktop {
    /// Wie `OPTION_SHADE` und `OPTION_SHADE_TIMES`. `false`, wenn es den Wert nicht gibt
    pub fn set_day(&mut self, option: u32, value: u32) -> bool {
        match (option, shade_parts(value)) {
            (OPTION_SHADE, _) if value & !SHADE_ALL == 0 => self.day.option = value,
            (OPTION_SHADE_TIMES, Some(times)) => self.day.times = times,
            _ => return false,
        }
        self.day.waits = None;
        // Was jemand selbst umstellt, gilt sofort.
        self.shade_now(self.wanted_shade());
        true
    }
    pub fn shade_name(&self) -> usize {
        let mode = self.day.option & SHADE_MODE;
        (if mode == SHADE_DAY && self.day.option & SHADE_SUN != 0 { 4 } else { mode }) as usize
    }
    /// Der Schalter im Kontrollzentrum. Danach gilt keine Uhrzeit mehr.
    pub fn turn_dark(&mut self) {
        let mode = if grafik::is_dark() { SHADE_LIGHT } else { SHADE_DARK };
        self.set_day(OPTION_SHADE, self.day.option & !SHADE_MODE | mode);
    }
    /// Ein anderer Benutzer: Bis seine Wahl geladen ist, ist alles hell.
    pub fn forget_day(&mut self) {
        self.day = Day { own: core::mem::take(&mut self.day.own), ..Day::default() };
        grafik::set_shade(0);
    }
    /// Dieses Programm zeichnet selbst dunkel.
    pub fn follows_shade(&mut self, process: u32) {
        let mut own = core::mem::take(&mut self.day.own);
        own.retain(|&one| one != process && self.windows.iter().any(|window| window.process() == Some(one)));
        own.push(process);
        self.day.own = own;
    }
    /// Blendet dieses Fenster im Dunkeln und soll es nicht?
    pub fn is_glaring(&self, window: &Window) -> bool {
        const BRIGHT: u32 = 128;
        self.day.calm && !window.has(TABS) && window.key.is_none() && !window.process().is_some_and(|process| self.day.own.contains(&process)) && !window.image.bounds().is_empty()
            && window.image.read(0)[0] >> 8 & 255 >= BRIGHT
    }
    fn wanted_shade(&self) -> u32 {
        match self.day.option & SHADE_MODE {
            SHADE_LIGHT => 0,
            SHADE_DIM => DIM,
            SHADE_DARK => DARK,
            _ => {
                let now = SystemTime::now();
                let times = if self.day.option & SHADE_SUN != 0 { nt::sun::times(time::place(), now.0) } else { self.day.times };
                shade_at(times, (now.local().0 / 600_000_000 % 1440) as u32)
            }
        }
    }
    /// Jede Sekunde: Ist es Zeit für die nächste Stufe? Nie mehr als eine auf einmal, auch wenn nach einem langen Film einige aufzuholen sind.
    pub fn follow_day(&mut self) {
        let (wanted, now) = (self.wanted_shade(), self.day.shade);
        let wanted = wanted.clamp(now.saturating_sub(1), now + 1);
        if wanted == self.day.shade {
            return self.day.waits = None;
        }
        let now = time::now();
        if (wanted >= TURN) != (self.day.shade >= TURN) && self.day.option & SHADE_AT_ONCE == 0 && !self.is_free(now) {
            return;
        }
        self.day.waits = None;
        self.shade_now(wanted);
    }
    /// Stört es gerade niemanden, wenn alles auf einmal anders aussieht?
    fn is_free(&mut self, now: u64) -> bool {
        let since = *self.day.waits.get_or_insert(now);
        let full = self.find(self.active).is_some_and(|window| window.is_shown() && self.area_on(self.screen_of(&window.frame)) == window.frame);
        !full && (now.saturating_sub(self.last_touch()) >= PAUSE || now.saturating_sub(since) >= PATIENCE)
    }
    fn shade_now(&mut self, shade: u32) {
        let (picture, share) = if self.day.option & SHADE_KEEPS_PICTURE != 0 { ([256; 3], 0) } else { (night(shade), grafik::shade::share(shade)) };
        let calm = shade > 0 && self.day.option & SHADE_CALM_OTHERS != 0;
        if self.day.shade == shade && self.day.picture == picture && self.day.calm == calm {
            return;
        }
        // Die kleinen Schritte über den Abend sieht niemand, der Tausch von Schrift und Fläche spränge.
        #[cfg(not(feature = "selftest"))]
        if (shade >= TURN) != (self.day.shade >= TURN) || shade.abs_diff(self.day.shade) > 2 {
            self.start_fade();
        }
        (self.day.shade, self.day.picture, self.day.share, self.day.calm) = (shade, picture, share, calm);
        grafik::set_shade(shade);
        // Gemalte Symbole der Leiste haben ihre Farbe fest im Bild.
        self.row.forget_signs();
        self.fit_evening();
        self.tell_backdrops();
        self.recolored();
        // Auch der Sperrbildschirm wird dunkler, und seine Schrift richtet sich danach.
        if self.lock.is_some() {
            self.prepare_lock();
        }
    }
}

impl Desktop {
    /// Gehört das Bild auf diesem Bildschirm zu denen, die mit der Sonne wandern?
    pub fn scene_on(&self, at: usize) -> Option<[u32; 2]> {
        at.checked_sub(1).map_or(self.scene, |at| self.others[at].scene)
    }
    /// Wie viel vom zweiten Bild dort zu sehen ist, 0 bis 255
    pub fn share_on(&self, at: usize) -> u32 {
        let (from, to, share) = self.day.scene;
        match self.scene_on(at) {
            None => self.day.share,
            Some(pair) if pair == [from, to] => share,
            // Das nächste Paar ist noch unterwegs. Bis dahin bleibt das Bild, mit dem es anfängt.
            Some(pair) => if pair[1] == from { 255 } else { 0 },
        }
    }
    /// Tut so, als wäre noch ein altes Paar geladen, und fragt nach dem richtigen.
    #[cfg(feature = "selftest")]
    pub fn lose_scene(&mut self) {
        (self.scene, self.day.asked) = (Some([u32::MAX; 2]), None);
        self.follow_scene();
    }
    /// Ist das Paar da, das gerade dran ist?
    #[cfg(feature = "selftest")]
    pub fn has_scene(&self) -> bool {
        self.scene == Some([self.day.scene.0, self.day.scene.1])
    }
    /// Sieht nach der Sonne. Ist jetzt etwas anderes zu sehen?
    pub fn see_scene(&mut self) -> bool {
        let still = self.day.option & SHADE_KEEPS_PICTURE != 0;
        let now = if still { (nt::sun::NOON, nt::sun::NOON, 0) } else { nt::sun::scene(time::place(), SystemTime::now().0) };
        core::mem::replace(&mut self.day.scene, now) != now
    }
    /// Jede Sekunde: Wandert der Hintergrund mit der Sonne, kommt das nächste Stück davon.
    pub fn follow_scene(&mut self) {
        /// Kam es nicht, versucht er es so viel später noch einmal.
        const AGAIN: u64 = 600 * SECOND;
        if self.scene.is_none() {
            return;
        }
        let changed = self.see_scene();
        let wanted = [self.day.scene.0, self.day.scene.1];
        let now = time::now();
        if (0..self.count_screens()).any(|at| self.scene_on(at).is_some_and(|pair| pair != wanted)) {
            if self.day.asked.is_none_or(|(pair, since)| pair != wanted || now.saturating_sub(since) >= AGAIN) {
                self.day.asked = Some((wanted, now));
                crate::shell::load_scene();
            }
        } else {
            self.day.asked = None;
        }
        if changed {
            self.panes.clear();
            self.damage(self.all());
            self.tell_backdrops();
            if self.lock.is_some() {
                self.prepare_lock();
            }
        }
    }
    /// Hält fest, was gerade zu sehen ist. Ohne Speicher dafür geht es ohne Übergang.
    pub fn start_fade(&mut self) {
        self.day.fade = None;
        if self.is_calm() || self.is_dark() || self.passage.is_some() {
            return;
        }
        self.day.fade = self.copies_plain().map(|old| Fade { old, since: None });
    }
    /// Was der Fokus aus der Uhr gerade verlangt. Vor jedem Bild, denn vorn kann inzwischen ein anderes Fenster sein.
    pub fn follow_focus(&mut self, quiet: bool, calm: bool) {
        if core::mem::replace(&mut self.day.quiet, quiet) != quiet {
            self.focus_quiet(quiet);
        }
        let front = if calm { self.front_window() } else { None };
        if front != self.day.front {
            #[cfg(not(feature = "selftest"))]
            if self.day.fade.is_none() {
                self.start_fade();
            }
            self.day.front = front;
            self.damage(self.all());
        }
    }
    /// Nach Feierabend bekommt alles wärmere Farben.
    pub fn follow_evening(&mut self, on: bool, why: &'static str) {
        self.day.why = why;
        if on != self.day.warm {
            #[cfg(not(feature = "selftest"))]
            if self.day.fade.is_none() {
                self.start_fade();
            }
            self.day.warm = on;
            self.damage(self.all());
        }
    }
    /// Macht diese Teile des fertigen Bilds wärmer. Jeder wurde gerade frisch gezeichnet, also trifft es keinen zweimal.
    pub fn warm_into(&mut self, areas: &[Rect]) {
        const WARM: [u32; 3] = [256, 236, 205];
        if !self.day.warm || self.camera.busy {
            return;
        }
        for at in 0..self.count_screens() {
            let screen = self.area_on(at);
            self.on(at, |own| {
                for area in areas.iter().map(|area| area.meet(&screen)).filter(|area| !area.is_empty()) {
                    let real = own.scale.rect(&area).meet(&own.image.bounds());
                    (real.top..real.bottom).for_each(|y| grafik::shade::darken(&mut own.image.row(y)[real.left as usize..real.right as usize], WARM));
                }
            });
        }
    }
    /// Das Fenster, in dem jemand arbeitet. Gehört es zu einem anderen, dann dieses, sonst wäre hinter einer Frage das eigene Programm dunkel.
    pub fn front_window(&self) -> Option<u32> {
        let mut front = self.find(self.active).filter(|window| window.is_shown() && !window.is_backdrop())?;
        for _ in 0..8 {
            let Some(parent) = self.find(front.parent).filter(|window| window.is_shown() && !window.is_backdrop()) else { break };
            front = parent;
        }
        Some(front.id)
    }
    /// Solange es überblendet, ist jedes Bild ganz neu.
    pub fn animate_fade(&self) -> Option<u64> {
        self.day.fade.as_ref().map(|_| time::now() + SECOND / 60)
    }
    /// Vor jedem Bild: Ist der Übergang vorbei, fehlt nur noch das letzte ohne ihn.
    pub fn follow_fade(&mut self) {
        let Some(fade) = &mut self.day.fade else { return };
        let now = time::now();
        if fade.since.is_some_and(|since| now.saturating_sub(since) >= FADE) {
            self.day.fade = None;
        }
        self.damage(self.all());
    }
    /// Legt über das fertige Bild, was vom alten noch da ist.
    pub fn fade_into(&mut self) {
        if self.camera.busy {
            return;
        }
        let Some(mut fade) = self.day.fade.take() else { return };
        // Alles neu zu zeichnen dauert. Die Zeit läuft erst, wenn das erste Bild fertig ist, sonst finge der Wechsel mittendrin an.
        let now = time::now();
        let left = 256 - now.saturating_sub(*fade.since.get_or_insert(now)).min(FADE) * 256 / FADE;
        // Schnell los und sanft ans Ziel
        let share = (left * left * left >> 16) * 255 >> 8;
        for (at, old) in fade.old.iter().enumerate().take(self.count_screens()) {
            self.on(at, |own| {
                let area = own.image.bounds();
                if old.bounds() == area {
                    for y in area.top..area.bottom {
                        own.image.row(y).iter_mut().zip(old.read(y)).for_each(|(new, &old)| *new = grafik::mix(*new, old, share as u32));
                    }
                }
            });
        }
        self.day.fade = Some(fade);
    }
}

/// So hell ist der Hintergrund auf halber Höhe. Fenster zählen nicht, die Konsole ist immer dunkel.
#[cfg(feature = "selftest")]
fn brightness(d: &Desktop) -> u64 {
    let y = d.image.bounds().bottom / 2;
    let free = |x: i32| !d.windows.iter().any(|window| window.is_shown() && window.frame.contains(x, y));
    let row: Vec<_> = d.image.read(y).iter().zip(0..).filter(|&(_, x)| free(x)).map(|(pixel, _)| u64::from(pixel >> 8 & 255)).collect();
    assert!(row.len() > 100, "Vom Hintergrund ist nichts zu sehen");
    row.iter().sum()
}
/// Jede Stufe zeichnet ganz, und danach ist alles wieder wie vorher.
#[cfg(feature = "selftest")]
pub fn test() {
    let sum = || with(|d| {
        d.paint();
        let bounds = d.image.bounds();
        (bounds.top..bounds.bottom).step_by(7).flat_map(|y| d.image.read(y).iter().step_by(5)).fold(0u64, |all, &pixel| all.wrapping_mul(31).wrapping_add(pixel.into()))
    }).unwrap();
    let (before, bright) = (sum(), || with(|d| brightness(d)).unwrap());
    let light = bright();
    let set = |option, value| with(|d| d.set_day(option, value)).unwrap();
    assert!(set(OPTION_SHADE, SHADE_DIM), "Gedämpft geht nicht");
    let calm = { sum(); bright() };
    assert!(set(OPTION_SHADE, SHADE_DARK), "Dunkel geht nicht");
    // Beim Wechsel ist das erste Bild noch das alte, dann wird es immer dunkler, und danach bleibt nichts davon stehen. In einem Zug, sonst malt der
    // Schreibtisch vor dem Messen schon das zweite.
    let first = with(|d| {
        d.start_fade();
        d.paint();
        brightness(d)
    }).unwrap();
    let dark = {
        assert!(first.abs_diff(calm) < calm / 50 || with(|d| d.is_calm()).unwrap(), "Der Wechsel springt: {first} statt {calm}");
        with(|d| d.day.fade.iter_mut().for_each(|fade| fade.since = fade.since.map(|since| since.saturating_sub(FADE / 3))));
        let middle = { sum(); bright() };
        with(|d| d.day.fade.iter_mut().for_each(|fade| fade.since = Some(0)));
        sum();
        assert!(with(|d| d.day.fade.is_none()).unwrap() && middle <= first && middle >= bright(), "Der Wechsel hört nicht auf");
        bright()
    };
    assert!(light > calm && calm > 2 * dark, "Hell {light}, gedämpft {calm}, dunkel {dark}");
    assert!(!set(OPTION_SHADE, SHADE_ALL + 1) && !set(OPTION_SHADE_TIMES, 0), "Unsinn angenommen");
    assert!(set(OPTION_SHADE, SHADE_DAY) && set(OPTION_SHADE_TIMES, SHADE_TIMES_FIRST) && with(|d| d.day.shade == d.wanted_shade()).unwrap(), "Nach Uhrzeit stimmt nicht");
    assert!(set(OPTION_SHADE, SHADE_DAY | SHADE_SUN) && with(|d| d.day.shade == d.wanted_shade()).unwrap(), "Nach Sonnenstand stimmt nicht");
    assert!(set(OPTION_SHADE, SHADE_LIGHT));
    // Ein eigenes Bild für den Abend: am Tag nichts davon, nachts nur noch das. Danach ist wieder der Ring da.
    with(|d| {
        let (width, height) = real_size(&d.screen);
        let kept = d.evening.replace(Surface::new(width, height, 0x00c040).unwrap());
        let mut row = [0; 8];
        let mut look = |d: &mut Desktop, shade: u32| {
            d.shade_now(shade);
            d.wallpaper_on(0, height / 2, 0, &mut row);
            row[0]
        };
        let [day, calm, night] = [0, DIM, grafik::shade::NIGHT].map(|shade| look(d, shade));
        assert!(day != night && calm != day && night == 0x00c040, "Bild für den Abend: {day:06x} {calm:06x} {night:06x}");
        // Wandert es mit der Sonne, zählt nur deren Stand, auch im Dunkeln. Ist das passende Paar noch nicht da, springt nichts.
        d.shade_now(grafik::shade::NIGHT);
        let mut at = |d: &mut Desktop, pair, scene| {
            (d.scene, d.day.scene) = (Some(pair), scene);
            d.wallpaper_on(0, height / 2, 0, &mut row);
            row[0]
        };
        let [start, half, end, next, other] = [([1, 2], (1, 2, 0)), ([1, 2], (1, 2, 129)), ([1, 2], (1, 2, 255)), ([1, 2], (2, 2, 0)), ([1, 2], (4, 0, 200))].map(|(pair, scene)| at(d, pair, scene));
        assert!(start == day && half != day && half != end && end == 0x00c040 && next == end && other == start, "Mit der Sonne: {start:06x} {half:06x} {end:06x} {next:06x} {other:06x}");
        d.evening = None;
        assert!(at(d, [2, 2], (2, 2, 0)) == day, "Ohne zweites Bild zu dunkel");
        d.scene = None;
        d.evening = kept;
        d.shade_now(0);
    });
    // Ruhiges Bild: Hinter dem Fenster vorn ist es dunkler, danach wieder wie vorher.
    let focus = with(|d| {
        let front = d.windows.iter().rfind(|window| window.is_shown() && !window.is_backdrop()).map(|window| window.id)?;
        let mut look = |front| {
            d.day.front = front;
            d.damage(d.all());
            d.paint();
            brightness(d)
        };
        Some((look(Some(front)), look(None)))
    }).flatten();
    assert!(focus.is_none_or(|(dim, full)| dim * 3 < full * 2), "Das ruhige Bild ist nicht dunkler: {focus:?}");
    // Uhr und Sekunden laufen weiter, deshalb zählt nur, dass es wieder so hell ist.
    let _ = (before, sum());
    assert!(bright().abs_diff(light) < light / 50, "Nicht wieder hell");
    crate::println!("Test Hell und Dunkel: OK");
}
