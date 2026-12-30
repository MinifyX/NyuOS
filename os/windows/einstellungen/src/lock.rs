// SPDX-License-Identifier: GPL-2.0-or-later
//! Was für Sperrbild und Anmelden gewählt ist, und die Unterseite dazu. Gestaltet wird beides im Editor (`editor.rs`), hier steht ein
//! kleines Abbild und was kein Bild braucht.
use crate::{accounts, card, color, editor, stage::{self, Back, People}, store, wallpaper, write, Action, App, EDGE, HEAD, LINE, side, TILE_GAP};
use alloc::{format, string::String, vec::Vec};
use client::ntdll::*;
use grafik::{passage::Arc, scene::{detail, Crew, Scene, Stand}, theme::*, trail::{self, Trail}, Canvas, Color, Rect, Scale, Surface, TextCache, RINGS};
use gui::*;
use nt::{lock::*, Status};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLocalTime(parts: *mut [u16; 8]);
}
const KEY: &str = r"Software\NyuOS\Sperrbild";
/// Was hier noch nicht steht, ist wie am ersten Tag.
const FLAGS: [(&str, u32); 7] = [("Ring", LOCK_RING), ("OhneUhr", LOCK_NO_CLOCK), ("Sekunden", LOCK_SECONDS), ("Datum", LOCK_DATE), ("AnmeldeRing", LOCK_LOGIN_RING), ("AnmeldeUhr", LOCK_LOGIN_CLOCK), ("Zahl", LOCK_COUNT)];
const PICTURE: &str = "Bild";
/// Eigene Stellen, Effekte und Tempo als Zahlen mit Leerzeichen dazwischen, das Gemalte als Bytes
const SPOTS_AT: &str = "Stellen";
const SHOWS: &str = "Effekte";
const PACE: &str = "Tempo";
const HIDDEN: &str = "Ausgeblendet";
const CELLS_AT: &str = "Gemalt";
const TRAILS_AT: &str = "Gezogen";
const DAYS: [&str; 7] = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];
const MONTHS: [&str; 12] = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
/// Ab diesem Unterschied zwischen Nachbarn liest sich Schrift schlecht. Himmel und Wolken bleiben darunter. Dort ist das
/// Motiv aber nur, wenn das übrige Bild ruhiger ist.
const BUSY: u32 = 700;
/// Name, Mitte der Uhr, ihre Größe und was dazugehört
pub const TEMPLATES: [(&str, [u32; 2], u32, u32); 4] = [("Ring", [500, 500], 2, LOCK_RING | LOCK_DATE), ("Ohne Ring", [500, 220], 1, LOCK_DATE),
    ("Ecke", [250, 760], 1, LOCK_DATE), ("Mit Sekunden", [500, 500], 0, LOCK_SECONDS)];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    /// Sperrbild oder Anmelden zeigen
    Login(bool),
    /// Den Editor öffnen
    Edit,
    View(u32),
}
#[derive(Clone, PartialEq)]
pub struct Choice {
    pub look: LockLook,
    /// Die Uhr weicht dem Motiv aus.
    pub motif: bool,
    /// Eigenes Bild statt dem des Schreibtischs
    pub picture: Option<String>,
    /// Was gemalt ist, `PAINTED` lang, siehe `LockLook::cells`
    pub cells: Vec<u8>,
    /// Ausgeblendete Schichten auf jedem der drei Bildschirme, ein Bit für jeden Pinsel
    pub hidden: [u32; 3],
    /// Gezogene Effekte und die auf einem Ding im Bild, siehe `grafik::trail`
    pub trails: Vec<Trail>,
}
impl Choice {
    pub fn load() -> Self {
        let mut look = LockLook { flags: LockLook::FIRST.flags & !LOCK_SKY, ..LockLook::FIRST };
        for (name, flag) in FLAGS {
            if let Some(on) = store::number(KEY, name) {
                look.flags = look.flags & !flag | if on != 0 { flag } else { 0 };
            }
        }
        let [x, y] = &mut look.place;
        for (name, place) in [("Groesse", &mut look.size), ("Kraeftig", &mut look.bold), ("LageX", x), ("LageY", y)] {
            *place = store::number(KEY, name).unwrap_or(*place);
        }
        if !look.is_fine() {
            look = LockLook { flags: look.flags, ..LockLook::FIRST };
        }
        // Jedes für sich: Was davon nicht stimmt, gilt nicht, der Rest bleibt.
        let mut try_on = |work: &dyn Fn(&mut LockLook) -> Option<()>| {
            let mut new = look;
            if work(&mut new).is_some() && new.is_fine() {
                look = new;
            }
        };
        try_on(&|look| numbers::<{ 2 * SPOTS }>(SPOTS_AT).map(|all| look.spots = core::array::from_fn(|i| [all[2 * i], all[2 * i + 1]])));
        try_on(&|look| numbers::<{ 12 * MOST_SHOWS }>(SHOWS).map(|all| look.shows = core::array::from_fn(|on| core::array::from_fn(|i| {
            let [kind, amount, wind, speed] = core::array::from_fn(|k| all[4 * (on * MOST_SHOWS + i) + k]);
            Show { kind, amount, wind, speed }
        }))));
        try_on(&|look| numbers(PACE).map(|all| look.pace = all));
        let cells = store::bytes(KEY, CELLS_AT, PAINTED).filter(|cells| cells.len() == PAINTED).unwrap_or_else(|| alloc::vec![0; PAINTED]);
        Choice { look, motif: store::number(KEY, "MotivFrei") != Some(0), picture: store::text(KEY, PICTURE).filter(|path| !path.is_empty()), cells, hidden: numbers(HIDDEN).unwrap_or_default(),
            trails: store::bytes(KEY, TRAILS_AT, MOST_TRAIL_BYTES).and_then(|bytes| trail::unpack(&bytes)).unwrap_or_default() }
    }
    /// Zählt der Ring beim Tippen der PIN mit?
    pub fn counts(&self) -> bool {
        self.look.flags & LOCK_COUNT != 0
    }
    pub fn save(&self) -> bool {
        let look = &self.look;
        let shows: Vec<u32> = look.shows.iter().flatten().flat_map(|show| [show.kind, show.amount, show.wind, show.speed]).collect();
        let cells: &[u8] = if self.cells.iter().any(|&cell| cell != 0) { &self.cells } else { &[] };
        FLAGS.iter().all(|(name, flag)| store::set_number(KEY, name, u32::from(look.flags & flag != 0)))
            && [("Groesse", look.size), ("Kraeftig", look.bold), ("LageX", look.place[0]), ("LageY", look.place[1]), ("MotivFrei", self.motif.into())]
                .iter().all(|(name, value)| store::set_number(KEY, name, *value))
            && store::set_text(KEY, PICTURE, self.picture.as_deref().unwrap_or(""))
            && set_numbers(SPOTS_AT, look.spots.as_flattened()) && set_numbers(SHOWS, &shows) && set_numbers(PACE, &look.pace) && set_numbers(HIDDEN, &self.hidden)
            && store::set_bytes(KEY, CELLS_AT, cells) && store::set_bytes(KEY, TRAILS_AT, &trail::pack(&self.trails))
    }
    fn key(&self) -> String {
        self.picture.clone().unwrap_or_else(wallpaper::chosen)
    }
    /// Das Gemalte ohne die ausgeblendeten Schichten
    pub fn painted(&self) -> Vec<u8> {
        self.cells.iter().enumerate().map(|(at, &cell)| if self.hidden[at / CELLS] >> (cell >> 5) & 1 != 0 { 0 } else { cell }).collect()
    }
    /// Meldet es dem Kernel. Nur ein eigenes Bild braucht Punkte, das des Schreibtischs hat er schon.
    pub fn apply(&self) -> Result<(), &'static str> {
        let (mut look, key, info) = (self.look, self.key(), wallpaper::screen());
        let (width, height) = (info[16], info[17]);
        let (mut pixels, mut cells, trails) = (None, self.painted(), trail::pack(&self.trails));
        if !trails.is_empty() || cells.iter().any(|&cell| cell != 0) {
            cells.resize(PAINTED, 0);
            cells.extend(&trails);
            (look.cells, look.trails) = (cells.as_ptr() as u64, trails.len() as u32);
        }
        if let Some(ring) = RINGS.iter().find(|ring| ring.key == key) {
            // Zwei Ringe übereinander sähen aus wie ein Fehler, deshalb nur der Himmel dahinter.
            (look.flags, look.sky) = (look.flags | LOCK_SKY, [ring.sky.0, ring.sky.1]);
        } else if self.picture.is_some() {
            pixels = Some(wallpaper::picture(&key, width as i32, height as i32).ok_or(wallpaper::UNREADABLE)?);
        }
        let place = pixels.as_ref().map_or(core::ptr::null(), |pixels| pixels.as_ptr());
        match unsafe { NyuSetLockLook(&look, place, if pixels.is_some() { width } else { 0 }, if pixels.is_some() { height } else { 0 }) } {
            Status::SUCCESS => Ok(()),
            Status::NO_MEMORY => Err("Für das Bild reicht der Speicher nicht."),
            _ => Err("Das Sperrbild lässt sich gerade nicht ändern."),
        }
    }
}
/// Beim Hochfahren und nach dem Anmelden. Ist das eigene Bild weg, tut es das des Schreibtischs.
pub fn start() {
    let choice = Choice::load();
    if choice.apply().is_err() {
        let plain = Choice { picture: None, ..choice };
        // Nimmt der Kernel auch das nicht, bleibt alles wie am ersten Tag.
        if plain.apply().is_err() {
            let _ = Choice { look: LockLook::FIRST, cells: Vec::new(), trails: Vec::new(), ..plain }.apply();
        }
    }
}
fn numbers<const N: usize>(name: &str) -> Option<[u32; N]> {
    let text = store::text(KEY, name)?;
    let all: Vec<u32> = text.split(' ').map_while(|part| part.parse().ok()).collect();
    all.try_into().ok()
}
fn set_numbers(name: &str, all: &[u32]) -> bool {
    let parts: Vec<String> = all.iter().map(|value| format!("{value}")).collect();
    store::set_text(KEY, name, &parts.join(" "))
}
/// Eine Datei heißt jetzt anders. Zeigt das Sperrbild sie, gilt das beim nächsten Start auch.
pub fn moved(old: &str, new: &str) -> bool {
    !store::text(KEY, PICTURE).is_some_and(|path| path.eq_ignore_ascii_case(old)) || store::set_text(KEY, PICTURE, new)
}
/// Der Schreibtisch hat ein anderes Bild.
pub fn follow() {
    let mut choice = Choice::load();
    if choice.picture.is_none() && choice.dodge(&wallpaper::chosen()) {
        choice.save();
    }
    let _ = choice.apply();
}

/// Neun Stellen, an denen die Uhr einrastet. Der Ring braucht mehr Abstand zum Rand.
fn places(look: &LockLook) -> [[u32; 2]; 9] {
    let edge = if look.flags & LOCK_RING != 0 { [250, 310, 375][look.size.min(2) as usize] } else { 200 };
    core::array::from_fn(|i| [[224, 500, 776][i % 3], [edge, 500, 1000 - edge][i / 3]])
}
/// Hintergrund zum Sperren. Hat das Bild einen Ring, ist es nur sein Verlauf.
pub fn base(key: &str, width: i32, height: i32) -> Option<Surface> {
    let mut image = Surface::new(width, height, 0)?;
    if let Some(ring) = RINGS.iter().find(|ring| ring.key == key) {
        (0..height).for_each(|y| grafik::Pixels::row(&mut image, y).fill(grafik::scene::sky([ring.sky.0, ring.sky.1], y, height)));
    } else {
        copy(&mut image, &wallpaper::picture(key, width, height)?);
    }
    Some(image)
}
pub fn copy(image: &mut Surface, pixels: &[Color]) {
    let width = image.bounds().right.max(1) as usize;
    pixels.chunks_exact(width).enumerate().for_each(|(y, row)| grafik::Pixels::row(image, y as i32).copy_from_slice(row));
}
/// Wo das Bild so unruhig ist, dass dort besser keine Uhr steht
fn motif(image: &Surface, look: &LockLook, place: [u32; 2]) -> bool {
    let size = (image.bounds().right, image.bounds().bottom);
    let look = LockLook { place, ..*look };
    let words = Scene { look: &look, size, scale: Scale::ONE, clock: "00:00", date: "Mittwoch, 23. Dezember", arc: Arc::REST, part: Stand::all(0), crew: Crew::default() }.words();
    detail(image, &words) > BUSY.max(detail(image, &image.bounds()) * 115 / 100)
}
impl Choice {
    /// Schiebt die Uhr vom Motiv weg, an die nächste freie Stelle. Hat sich etwas geändert?
    pub fn dodge(&mut self, desk: &str) -> bool {
        let key = self.picture.clone().unwrap_or_else(|| desk.into());
        if !self.motif || RINGS.iter().any(|ring| ring.key == key) {
            return false;
        }
        let Some(image) = base(&key, 480, 270) else { return false };
        if !motif(&image, &self.look, self.look.place) {
            return false;
        }
        let far = |place: &[u32; 2]| (0..2).map(|i| place[i].abs_diff(self.look.place[i]).pow(2)).sum::<u32>();
        let free = places(&self.look).into_iter().filter(|&place| !motif(&image, &self.look, place)).min_by_key(far);
        free.is_some_and(|place| {
            self.look.place = place;
            true
        })
    }
}

/// Uhrzeit und Datum, wie das Sperrbild sie jetzt schriebe
pub fn now(seconds: bool) -> [String; 2] {
    let mut now = [0u16; 8];
    unsafe { GetLocalTime(&mut now) };
    let hour = if crate::taskbar::is_twelve() { format!("{}", (now[4] + 11) % 12 + 1) } else { format!("{:02}", now[4]) };
    [if seconds { format!("{hour}:{:02}:{:02}", now[5], now[6]) } else { format!("{hour}:{:02}", now[5]) },
        format!("{}, {}. {}", DAYS[usize::from(now[2]) % 7], now[3], MONTHS[(usize::from(now[1]) + 11) % 12])]
}
pub fn with_template(look: &LockLook, i: usize) -> LockLook {
    let (_, place, size, flags) = TEMPLATES[i];
    let mut look = LockLook { flags: look.flags & !(LOCK_RING | LOCK_SECONDS | LOCK_DATE | LOCK_NO_CLOCK) | flags, size, place, ..*look };
    (look.spots[SPOT_DATE], look.spots[SPOT_RING]) = ([AUTO; 2], [AUTO; 2]);
    look
}

const VIEWS: [(&str, &str); 3] = [("Alle mit Namen und Bild", "Einmal anklicken, dann Kennwort"), ("Nur wer zuletzt da war", "Andere über „Jemand anderes“"),
    ("Keine, Namen eintippen", "Niemand sieht, wer hier ein Konto hat")];
pub struct Page {
    choice: Choice,
    login: bool,
    people: People,
    back: Option<Back>,
    /// Fertiges Bild und seine Größe
    shown: Option<((i32, i32), Vec<Color>)>,
    time: [String; 2],
}
impl Page {
    pub fn new() -> Self {
        Page { choice: Choice::load(), login: false, people: People::default(), back: None, shown: None, time: Default::default() }
    }
    /// Die Seite wird geöffnet, oder jemand kommt aus dem Editor zurück.
    pub fn open(&mut self) {
        (self.choice, self.people, self.back, self.shown) = (Choice::load(), People::read(), None, None);
        self.tick();
    }
    /// Sieht auf die Uhr. Ist etwas neu zu zeichnen?
    pub fn tick(&mut self) -> bool {
        let new = now(self.choice.look.flags & LOCK_SECONDS != 0);
        let changed = new != self.time;
        if changed {
            (self.time, self.shown) = (new, None);
        }
        changed
    }
    /// Das eigene Bild, `None` = das vom Schreibtisch
    pub fn picture(&self) -> Option<&str> {
        self.choice.picture.as_deref()
    }
    /// Kurz, was gerade gilt
    pub fn about(&self) -> String {
        let has = |flag: u32| self.choice.look.flags & flag != 0;
        let clock = if has(LOCK_NO_CLOCK) { "ohne Uhr" } else if has(LOCK_RING) { "Uhr mit Ring" } else { "Uhr ohne Ring" };
        format!("{}, {clock}", if self.choice.picture.is_some() { "Eigenes Bild" } else { "Bild vom Schreibtisch" })
    }
    pub fn reload(&mut self) {
        self.choice.picture = Choice::load().picture;
    }
    fn preview(client: &Rect, scroll: i32) -> Rect {
        let whole = client.right - EDGE - side(client) - EDGE;
        let info = wallpaper::screen();
        let width = whole.min(800);
        Rect::sized(side(client) + EDGE, HEAD - scroll, width, (width * info[17] as i32 / (info[16] as i32).max(1)).clamp(1, width))
    }
    /// Die Zeile zum Editor, dann die Auswahl der Benutzer
    fn rows(client: &Rect, scroll: i32) -> [Rect; 4] {
        let preview = Self::preview(client, scroll);
        let edit = Rect::sized(preview.left, preview.bottom + 12, preview.width(), 60);
        core::array::from_fn(|i| if i == 0 { edit } else { Rect::sized(edit.left, edit.bottom + 54 + 60 * (i as i32 - 1), edit.width(), 60) })
    }
    pub fn bottom(&self, client: &Rect, scroll: i32) -> i32 {
        Self::rows(client, scroll)[3].bottom + 34
    }
    pub fn items(&self, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let (preview, rows) = (Self::preview(client, scroll), Self::rows(client, scroll));
        let mut items: Vec<_> = [false, true].into_iter().zip(0..).map(|(login, i)| (Rect::sized(preview.right - 199 + 98 * i, 21 - scroll, 98, 28), Do::Login(login))).collect();
        items.push((Rect::sized(rows[0].right - TILE_GAP - 110, rows[0].top + 14, 110, 32), Do::Edit));
        if self.people.accounts.admin() {
            items.extend(rows[1..].iter().zip(0..).map(|(row, view)| (*row, Do::View(view))));
        }
        items.into_iter().map(|(area, what)| (area, Action::Lock(what))).collect()
    }
    /// Zeichnet das Abbild, wenn es fehlt. `true`, wenn es etwas Neues zu sehen gibt
    pub fn prepare(&mut self, client: &Rect) -> bool {
        let (scale, info) = (wallpaper::scale(), wallpaper::screen());
        let real = Scale::new(info[7] as i32);
        let screen = (real.covering(info[16] as i32), real.covering(info[17] as i32));
        // Das ist in ganzen Prozent, den Rest gleicht das Zeichnen aus.
        let small = Scale::small(scale.to(Self::preview(client, 0).width()) * 100 / screen.0.max(1));
        let size = (small.to(screen.0), small.to(screen.1));
        if self.shown.as_ref().is_some_and(|shown| shown.0 == size) {
            return false;
        }
        let stand = Stand::all(if self.login { 1024 } else { 0 });
        let scene = Scene { look: &self.choice.look, size: screen, scale: small, clock: &self.time[0], date: &self.time[1], arc: Arc::REST, part: stand, crew: self.people.crew() };
        let key = self.choice.key();
        if self.back.as_ref().is_none_or(|back| !back.is_for(&key, self.login, size)) {
            self.back = base(&key, size.0, size.1).and_then(|ground| Back::new(&key, &ground, grafik::Soft::new(&ground)?.into(), &scene));
        }
        let Some(back) = &self.back else { return false };
        let Some(mut image) = Surface::scaled(screen.0, screen.1, small, 0) else { return false };
        let (canvas, cache) = (&mut Canvas::new(&mut image), &mut TextCache::default());
        back.onto(canvas);
        stage::front(canvas, cache, &scene, back, &mut self.people);
        let radius = scale.size(CONTROL_RADIUS);
        let pixels = (0..size.1).flat_map(|y| (0..).zip(image.read(y)).map(move |(x, &pixel)| pixel & 0xff_ffff | crate::corner(x, y, size.0, size.1, radius) << 24)).collect();
        self.shown = Some((size, pixels));
        true
    }
    pub unsafe fn act(&mut self, what: Do) -> Result<(), String> {
        match what {
            Do::Login(login) => (self.login, self.back, self.shown) = (login, None, None),
            Do::Edit => editor::open(if self.login { ON_LOGIN } else { ON_LOCK }),
            Do::View(view) => {
                accounts::change(nt::account::ACCOUNT_VIEW, view, "")?;
                (self.people, self.shown) = (People::read(), None);
            }
        }
        Ok(())
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect) {
        let (normal, preview, rows) = (GetStockObject(17), Self::preview(client, app.scroll), Self::rows(client, app.scroll));
        match &self.shown {
            Some((size, pixels)) => NyuDrawPixels(dc, &preview, pixels.as_ptr(), size.0, size.1),
            None => round(dc, &preview, CONTROL_RADIUS, color(ELEVATED), color(ELEVATED)),
        }
        card(dc, &rows[0]);
        crate::label(dc, &rows[0], "Sperren und Anmelden gestalten", "Uhr, Ring, Hintergrund und Effekte", 130);
        write(dc, app.fonts[1], Rect::sized(rows[1].left, rows[1].top - 36, rows[1].width(), 26), INK, "Benutzer beim Anmelden", LINE);
        card(dc, &rows[1].join(&rows[3]));
        let accounts = &self.people.accounts;
        for (i, (row, (name, about))) in rows[1..].iter().zip(VIEWS).enumerate() {
            if i > 0 {
                fill(dc, &Rect::new(row.left + TILE_GAP, row.top, row.right - TILE_GAP, row.top + 1), color(HAIRLINE));
            }
            crate::label(dc, row, name, about, 60);
            if !accounts.admin() && accounts.view == i as u32 {
                write(dc, normal, Rect { right: row.right - TILE_GAP, ..*row }, MUTED, "Aktiv", LINE | 2);
            }
        }
        if !accounts.admin() {
            write(dc, normal, Rect::sized(rows[3].left, rows[3].bottom + 6, rows[3].width(), 24), MUTED, "Das ändert ein Administrator.", LINE);
        }
        for (area, action) in app.items(client) {
            let Action::Lock(what) = action else { continue };
            let (hot, focus) = (app.hot == Some(action), app.keys && app.focus == action);
            match what {
                Do::Login(login) => {
                    if !login {
                        round(dc, &area.join(&area.moved(area.width(), 0)).grown(3), CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
                    }
                    let chosen = self.login == login;
                    if chosen || hot || focus {
                        round(dc, &area, 6, color(if chosen { ACCENT } else { BORDER }), color(if focus { INK } else if chosen { ACCENT } else { BORDER }));
                    }
                    write(dc, normal, area, if chosen { ON_ACCENT } else { INK }, if login { "Anmelden" } else { "Sperrbild" }, LINE | 1);
                }
                Do::Edit => app.button(dc, &area, action, "Gestalten"),
                Do::View(view) => app.radio(dc, &area, action, accounts.view == view),
            }
        }
    }
}
