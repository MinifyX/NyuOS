// SPDX-License-Identifier: GPL-2.0-or-later
//! Bildschirm ausschalten und sperren, wenn lange niemand etwas tut, auf Wunsch wach bleiben, und die Ein/Aus-Taste.
//!
//! Entschieden wird nur in `rest`, vor und nach den Eingaben, nie beim Zeichnen. Solange der Bildschirm aus ist, zeichnet niemand:
//! Im Speicher steht dann nur Schwarz, und nach dem Wecken entsteht das ganze Bild neu, bevor die Grafikkarte es zeigt.
use super::*;
use crate::power;
use grafik::Pixels;
use nt::energy::*;

const MINUTE: u64 = 60 * SECOND;

/// Was `OPTION_ENERGY` annimmt
#[derive(Clone, Copy, PartialEq)]
pub struct Plan(pub u32);
impl Plan {
    /// Mitten in einem Selbsttest soll nichts ausgehen.
    pub const FIRST: Self = Plan(if cfg!(feature = "selftest") { ENERGY_VIDEOS } else { ENERGY_FIRST });
    pub fn is_fine(self) -> bool {
        self.0 & !ENERGY_ALL == 0
    }
    /// So lange ohne Eingabe, bis der Bildschirm ausgeht und bis gesperrt wird. `None` = nie
    fn waits(self) -> [Option<u64>; 2] {
        [self.0 & ENERGY_DARK, (self.0 & ENERGY_LOCK) / ENERGY_LOCK_ONE].map(|minutes| (minutes > 0).then(|| u64::from(minutes) * MINUTE))
    }
}

/// „Wach halten“: Solange es gilt, geht der Bildschirm nicht aus, und gesperrt wird nur von Hand.
#[derive(Clone, PartialEq)]
pub struct Awake {
    /// So viele Minuten waren gewählt, 0 = bis zum Ausschalten.
    pub minutes: u32,
    until: Option<u64>,
    /// „Bis 14:30“ oder „An“
    pub text: String,
}
pub struct Energy {
    pub plan: Plan,
    pub awake: Option<Awake>,
    /// Bis dahin blieb er zuletzt wach. Erst ab dann zählt die Zeit ohne Eingabe.
    kept: u64,
    pub button: u32,
    /// Letzte Eingabe
    touched: u64,
    /// Letzte Taste und letztes Mausrad
    typed: u64,
    scrolled: u64,
    dark: bool,
    /// Diese Taste hat geweckt. Bis sie wieder oben ist, geht sie niemanden etwas an.
    keys: [u64; 4],
    /// Dasselbe für die Tasten der Maus, und wie sie zuletzt standen
    buttons: u8,
    before: u8,
}
impl Energy {
    pub fn new() -> Self {
        Energy { plan: Plan::FIRST, awake: None, kept: 0, button: BUTTON_ASK, touched: time::now(), typed: 0, scrolled: 0, dark: false, keys: [0; 4], buttons: 0, before: 0 }
    }
}

/// Im Kontrollzentrum umgestellt, das sollen sich die Einstellungen merken. `u32::MAX` = nichts
static CHANGED: AtomicU32 = AtomicU32::new(u32::MAX);
pub fn remember(plan: Plan) {
    CHANGED.store(plan.0, Relaxed);
    start::remember();
}
pub fn changed() -> Option<u32> {
    Some(CHANGED.swap(u32::MAX, Relaxed)).filter(|&plan| plan != u32::MAX)
}

/// Der Bildschirm ist eben schwarz geworden, die Karte zeigt ihn aber noch.
static DARKEN: AtomicBool = AtomicBool::new(false);
/// Schaltet ihn ganz ab, wenn das Gerät es kann. Gehört in den Thread, der auch zeichnet, und dauert zu lange, um dabei etwas zu sperren.
pub fn finish() {
    if DARKEN.swap(false, Relaxed) {
        crate::virtio::gpu::active().into_iter().for_each(|card| card.sleep());
    }
}

/// Wünsche von Threads, dass etwas anbleibt. Sie gelten, bis der Thread sie ändert oder endet.
struct Wish {
    thread: u32,
    flags: u32,
    program: Arc<Program>,
    /// Ein Dienst hat vielleicht keinen, dann ist er auch nirgends zu sehen.
    desk: Option<Arc<Desk>>,
}
static WISHES: Mutex<Vec<Wish>> = Mutex::new(Vec::new());

/// Siehe `NtSetThreadExecutionState`. Liefert, was für diesen Thread bisher galt.
pub fn set_state(thread: u32, program: &Arc<Program>, desk: Option<Arc<Desk>>, flags: u32) -> Result<u32, Status> {
    let lasts = flags & ES_CONTINUOUS != 0;
    // Mehr gibt es auch bei Windows nicht, und `ES_AWAYMODE_REQUIRED` nur auf Dauer.
    if flags & !(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED | ES_AWAYMODE_REQUIRED) != 0 || flags & ES_AWAYMODE_REQUIRED != 0 && !lasts {
        return Err(Status::INVALID_PARAMETER);
    }
    let old = {
        let mut wishes = WISHES.lock();
        let at = wishes.iter().position(|wish| wish.thread == thread);
        let old = at.map_or(0, |at| wishes[at].flags);
        let new = flags & !ES_CONTINUOUS;
        match at {
            _ if !lasts => {}
            Some(at) if new == 0 => drop(wishes.swap_remove(at)),
            Some(at) => wishes[at].flags = new,
            None if new != 0 => wishes.push(Wish { thread, flags: new, program: program.clone(), desk: desk.clone() }),
            None => {}
        }
        old
    };
    // Ab jetzt zählt die Zeit neu, auch wenn ein Video gerade zu Ende ist.
    if (flags | old) & ES_DISPLAY_REQUIRED != 0 {
        with(|desktop| desktop.watched(desk.as_deref(), program));
    }
    Ok(old | ES_CONTINUOUS)
}
pub fn thread_gone(thread: u32) {
    let gone = {
        let mut wishes = WISHES.lock();
        wishes.iter().position(|wish| wish.thread == thread).map(|at| wishes.swap_remove(at))
    };
    if let Some(wish) = gone.filter(|wish| wish.flags & ES_DISPLAY_REQUIRED != 0) {
        with(|desktop| desktop.watched(wish.desk.as_deref(), &wish.program));
    }
}

impl Desktop {
    /// Wann zuletzt jemand Maus oder Tasten benutzt hat
    pub fn last_touch(&self) -> u64 {
        self.energy.touched
    }
    /// Wann zuletzt jemand getippt und am Mausrad gedreht hat
    pub fn last_work(&self) -> (u64, u64) {
        (self.energy.typed, self.energy.scrolled)
    }
    pub fn is_dark(&self) -> bool {
        self.energy.dark
    }
    pub fn set_plan(&mut self, plan: Plan) {
        self.energy.plan = plan;
        self.energy.touched = time::now();
    }
    pub fn is_kept_awake(&self) -> bool {
        self.energy.awake.is_some()
    }
    /// Bleibt so viele Minuten wach, mit 0 bis zum Ausschalten. `None` = nicht mehr
    pub fn stay_awake(&mut self, minutes: Option<u32>) {
        let now = time::now();
        // Das Zeichen in der Leiste kommt oder geht, die anderen rücken.
        self.damage_taskbar();
        self.energy.kept = now;
        self.energy.awake = minutes.map(|minutes| {
            let until = SystemTime((self.second + u64::from(minutes) * 60) * 10_000_000).local();
            let text = if minutes == 0 { "An".into() } else { alloc::format!("Bis {}", bar::time_text(until, false, self.dock.look.has(nt::option::BAR_TWELVE))) };
            Awake { minutes, until: (minutes > 0).then(|| now + u64::from(minutes) * MINUTE), text }
        });
        self.damage_taskbar();
        self.fit_control();
        self.look();
    }
    /// Dieses Programm zeigt etwas oder hat es bis eben getan. Nur was hier auch zu sehen ist, zählt.
    fn watched(&mut self, desk: Option<&Desk>, program: &Program) {
        if !self.energy.dark && self.energy.plan.0 & ENERGY_VIDEOS != 0 && desk.is_some_and(|desk| self.is_shown(desk, program)) {
            self.energy.touched = time::now();
        }
    }
    /// Schaltet aus und sperrt, wenn es so weit ist. Liefert, wann wieder nachzusehen ist.
    pub fn rest(&mut self, now: u64) -> Option<u64> {
        if !self.energy.dark && self.energy.plan.0 & ENERGY_VIDEOS != 0
            && WISHES.lock().iter().any(|wish| wish.flags & ES_DISPLAY_REQUIRED != 0 && wish.desk.as_ref().is_some_and(|desk| self.is_shown(desk, &wish.program))) {
            self.energy.touched = now;
        }
        let until = match self.energy.awake.as_ref().map(|awake| awake.until) {
            Some(Some(until)) if until <= now => {
                self.stay_awake(None);
                self.energy.kept = until;
                None
            }
            Some(until) => {
                self.energy.kept = now;
                until
            }
            None => None,
        };
        let from = self.energy.touched.max(self.energy.kept);
        let [dark, lock] = self.energy.plan.waits().map(|wait| wait.map(|wait| from + wait));
        if self.lock.is_none() && lock.is_some_and(|at| at <= now) {
            self.lock(true);
        }
        if !self.energy.dark && dark.is_some_and(|at| at <= now) {
            self.darken();
        }
        [dark.filter(|_| !self.energy.dark), lock.filter(|_| self.lock.is_none()), until].into_iter().flatten().filter(|&at| at > now).min()
    }
    fn darken(&mut self) {
        self.energy.dark = true;
        self.passage = None;
        for at in 0..self.count_screens() {
            self.on(at, |own| {
                let bounds = own.image.bounds();
                (bounds.top..bounds.bottom).for_each(|y| own.image.row(y).fill(0));
            });
        }
        self.dirty.clear();
        self.show_all();
        DARKEN.store(true, Relaxed);
    }
    fn wake(&mut self) {
        self.energy.touched = time::now();
        if core::mem::take(&mut self.energy.dark) {
            // Vielleicht kam es zum Abschalten noch gar nicht.
            DARKEN.store(false, Relaxed);
            self.damage(self.all());
        }
    }
    /// Zählt diese Taste als Eingabe. `true`: Sie hat nur geweckt.
    pub fn wakes_by_key(&mut self, key: &Key) -> bool {
        let (word, bit) = (usize::from(key.code) / 64, 1u64 << (key.code % 64));
        if key.down {
            if self.energy.dark {
                self.energy.keys[word] |= bit;
            }
            self.wake();
            // Mit den Pfeilen und Bild auf und ab liest man nur weiter.
            let pages = matches!(key.code, 0x20..=0x28);
            *(if pages { &mut self.energy.scrolled } else { &mut self.energy.typed }) = self.energy.touched;
        }
        let swallowed = self.energy.keys[word] & bit != 0;
        if !key.down {
            self.energy.keys[word] &= !bit;
        }
        swallowed
    }
    /// Dasselbe für die Maus. `None`: Sie hat nur geweckt. Manche Geräte melden sich auch, wenn sie stillstehen.
    pub fn wakes_by_mouse(&mut self, mut event: mouse::Event) -> Option<mouse::Event> {
        let moved = match event.motion {
            Motion::By(x, y) => (x, y) != (0, 0),
            Motion::To(..) => self.pointed(event.motion) != self.pointer,
        };
        let real = moved || event.wheel != 0 || event.buttons != self.energy.before;
        self.energy.before = event.buttons;
        self.energy.buttons &= event.buttons;
        if real {
            if self.energy.dark {
                // Was schon vorher unten war, lässt ein Programm noch los.
                self.energy.buttons |= event.buttons & !self.buttons;
                self.wake();
                return None;
            }
            self.wake();
            if event.wheel != 0 {
                self.energy.scrolled = self.energy.touched;
            }
        }
        event.buttons &= !self.energy.buttons;
        Some(event)
    }
    /// Die Ein/Aus-Taste am Gehäuse
    fn press_button(&mut self) {
        let was_dark = self.energy.dark;
        if self.energy.button != BUTTON_NOTHING {
            self.wake();
        }
        match self.energy.button {
            BUTTON_OFF => start::wish(1),
            BUTTON_DARK if !was_dark => self.darken(),
            BUTTON_LOCK => self.lock(true),
            // Beim Sperren steht das Ausschalten in einem eigenen Menü.
            BUTTON_ASK if self.lock.is_some() => self.open_power_on_lock(),
            BUTTON_ASK if self.ask.is_none() => self.offer_power(),
            _ => {}
        }
    }
}
pub fn button_pressed() {
    // Ohne Bildschirm gibt es niemanden zu fragen.
    if with(Desktop::press_button).is_none() {
        let _ = power::start(power::Kind::Off);
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    let program = Program::unknown();
    let desk = Some(crate::station::first(0).unwrap());
    let press = |down: bool| Key { code: 0x41, scan: 0x1e, extended: false, down, c: down.then_some('a'), dead: None };
    let click = |motion: Motion, buttons: u8| mouse::Event { motion, buttons, wheel: 0 };
    let still = Motion::By(0, 0);
    let black = |d: &Desktop| (0..d.image.bounds().bottom).all(|y| d.image.read(y).iter().all(|&pixel| pixel & 0xff_ffff == 0));
    with(|d| {
        let (plan, button, now) = (d.energy.plan, d.energy.button, time::now());
        d.stay_awake(None);
        d.energy.kept = 0;
        assert!(d.lock.is_none() && d.ask.is_none() && !d.is_dark());
        assert!(d.rest(now + 1000 * MINUTE).is_none() && !d.is_dark(), "Ohne Frist geschieht nichts");
        // Nur der Bildschirm. Danach sieht niemand mehr nach.
        d.set_plan(Plan(2 | ENERGY_VIDEOS));
        let from = d.energy.touched;
        assert!(d.rest(from + MINUTE) == Some(from + 2 * MINUTE) && !d.is_dark());
        assert!(d.rest(from + 2 * MINUTE).is_none() && d.is_dark() && black(d));
        // Dunkel zeichnet niemand, auch wenn sich etwas ändert.
        d.damage(d.all());
        d.paint();
        assert!(black(d), "Im Dunkeln wurde gezeichnet");
        // Eine ruhende Maus weckt nicht, eine Taste schon. Sie kommt bei niemandem an, die nächste wieder.
        assert!(d.wakes_by_mouse(click(still, d.energy.before)).is_some() && d.is_dark());
        assert!(d.wakes_by_key(&press(true)) && !d.is_dark());
        assert!(d.wakes_by_key(&press(true)), "Die Wiederholung der weckenden Taste");
        assert!(d.wakes_by_key(&press(false)) && !d.wakes_by_key(&press(true)) && !d.wakes_by_key(&press(false)));
        d.paint();
        assert!(!black(d));
        // Ein Loslassen von vorher weckt nicht, und das Programm erfährt davon.
        d.darken();
        assert!(!d.wakes_by_key(&press(false)) && d.is_dark());
        // Der weckende Klick zählt nicht, bis er losgelassen ist.
        d.energy.before = 0;
        assert!(d.wakes_by_mouse(click(still, 1)).is_none() && !d.is_dark());
        assert!(d.wakes_by_mouse(click(Motion::By(1, 0), 1)).is_some_and(|event| event.buttons == 0));
        assert!(d.wakes_by_mouse(click(still, 0)).is_some_and(|event| event.buttons == 0));
        assert!(d.wakes_by_mouse(click(still, 1)).is_some_and(|event| event.buttons == 1));
        d.wakes_by_mouse(click(still, 0));

        // Wach halten: Erst danach zählt die Zeit wieder, und die letzte Eingabe bleibt, wann sie war.
        d.set_plan(Plan(1 | 2 * ENERGY_LOCK_ONE));
        let (long, clock) = (d.sound_long(), time::now());
        d.stay_awake(Some(30));
        assert!(d.sound_long() > long && d.energy.awake.as_ref().is_some_and(|awake| awake.text.starts_with("Bis ")));
        let (touched, until) = (d.energy.touched, d.energy.awake.as_ref().unwrap().until.unwrap());
        assert!(until >= clock + 30 * MINUTE && d.rest(until - 1).is_some() && !d.is_dark() && d.lock.is_none() && d.energy.touched == touched);
        assert!(d.rest(until) == Some(until + MINUTE) && !d.is_dark() && d.energy.awake.is_none() && d.sound_long() == long);
        d.stay_awake(Some(0));
        d.rest(until + 900 * MINUTE);
        assert!(!d.is_dark() && d.lock.is_none() && d.energy.awake.as_ref().is_some_and(|awake| awake.text == "An"));
        // Von Hand ausschalten geht trotzdem, und die nächste Taste weckt.
        d.darken();
        assert!(d.is_dark());
        d.wake();
        d.stay_awake(None);
        d.energy.kept = 0;

        // Erst dunkel, dann gesperrt. Beim Wecken steht nichts vom Schreibtisch im Bild, bevor das Sperrbild da ist.
        d.set_plan(Plan(1 | 2 * ENERGY_LOCK_ONE));
        let from = d.energy.touched;
        assert!(d.rest(from + MINUTE) == Some(from + 2 * MINUTE) && d.is_dark() && d.lock.is_none());
        if accounts_exist() {
            assert!(d.rest(from + 2 * MINUTE).is_none() && d.lock.is_some() && d.is_dark());
            d.paint();
            assert!(black(d));
            d.wake();
            assert!(d.dirty.len() == 1 && d.dirty[0] == d.all(), "Nach dem Wecken fehlt ein Teil");
            let window = d.windows.len();
            d.paint();
            assert!(d.lock.is_some() && d.windows.len() == window && !black(d));
            // Kam die Frist, während niemand nachsah, wird vor der Eingabe gesperrt.
            d.unlock();
            d.set_plan(Plan(ENERGY_LOCK_ONE));
            let late = d.energy.touched + 30 * MINUTE;
            d.rest(late);
            assert!(d.lock.is_some() && !d.is_dark());
            d.unlock();
        }
        d.wake();

        // Die Ein/Aus-Taste
        for (choice, dark) in [(BUTTON_NOTHING, false), (BUTTON_DARK, true), (BUTTON_DARK, false)] {
            d.energy.button = choice;
            d.press_button();
            assert!(d.is_dark() == dark, "Ein/Aus-Taste {choice}");
        }
        d.energy.button = BUTTON_ASK;
        d.press_button();
        assert!(d.start.open && start::next_wish().is_none(), "Fragen heißt nicht ausschalten");
        d.close_start();
        d.energy.button = BUTTON_OFF;
        d.press_button();
        assert!(start::next_wish() == Some(power::Kind::Off));
        (d.energy.plan, d.energy.button) = (plan, button);
        d.wake();
    });

    // Was Programme wünschen, mit denselben Antworten wie Windows
    const THREAD: u32 = u32::MAX - 77;
    let set = |flags: u32| set_state(THREAD, &program, desk.clone(), flags);
    let (lasts, screen, system) = (ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED);
    for (flags, answer) in [(0, Ok(lasts)), (system, Ok(lasts)), (screen, Ok(lasts)), (lasts | screen, Ok(lasts)), (lasts | system, Ok(lasts | screen)), (3, Ok(lasts | system)),
        (lasts | ES_AWAYMODE_REQUIRED | system, Ok(lasts | system)), (ES_AWAYMODE_REQUIRED | system, Err(Status::INVALID_PARAMETER)), (4, Err(Status::INVALID_PARAMETER)),
        (lasts | 4, Err(Status::INVALID_PARAMETER)), (8, Err(Status::INVALID_PARAMETER)), (lasts, Ok(lasts | ES_AWAYMODE_REQUIRED | system)), (lasts, Ok(lasts))] {
        assert!(set(flags) == answer, "Wunsch {flags:#x}");
    }
    let goes_dark = |plan: u32| with(|d| {
        d.set_plan(Plan(plan));
        d.rest(d.energy.touched + 5 * MINUTE);
        let dark = d.is_dark();
        d.wake();
        d.set_plan(Plan::FIRST);
        dark
    }) == Some(true);
    assert!(set(lasts | screen).is_ok() && !goes_dark(1 | ENERGY_VIDEOS), "Mitten im Video ging der Bildschirm aus");
    assert!(goes_dark(1), "Ohne Ausnahme zählt das Video nicht");
    thread_gone(THREAD);
    assert!(goes_dark(1 | ENERGY_VIDEOS) && !WISHES.lock().iter().any(|wish| wish.thread == THREAD), "Der Wunsch überlebt den Thread");
}
#[cfg(feature = "selftest")]
fn accounts_exist() -> bool {
    !crate::accounts::people().is_empty()
}
