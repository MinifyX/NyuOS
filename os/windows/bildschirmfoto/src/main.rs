// SPDX-License-Identifier: GPL-2.0-or-later
//! „Bildschirmfoto“: Was zu sehen ist, steht in `bildblatt`. Hier sind die Fenster dazu, Dateien, Zwischenablage und der Weg einer Aufnahme:
//! auswählen, kopieren, speichern, Karte zeigen und auf Wunsch bearbeiten oder anheften.
//!
//! Es läuft immer nur einmal. Ein zweiter Start gibt seinen Auftrag an den ersten weiter und endet.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;
mod edit;
mod shoot;

use alloc::{boxed::Box, format, rc::Rc, string::String, sync::Arc, vec::Vec};
use bildblatt::{card, color::{self, Format}, ease, pick::{self, Choice, Kind, Pick, Taken}, png};
use client::kernel32::{CloseHandle, GetModuleHandleW, GetTickCount64};
use core::{cell::{RefCell, UnsafeCell}, ptr::null, sync::atomic::{AtomicBool, Ordering}};
use edit::{Desk, Editor, Wish};
use grafik::{Point, Rect, Surface, TextCache};
use gui::{wide, *};
use rahmen::{clip, files::{self, Place}, float::{Event, Float}, is_dark, pin::Pins, window::{self, Held, Look, Part, Program, Setup, Style}, Host};
use shoot::Shot;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn GetLocalTime(parts: *mut [u16; 8]);
    fn CreateThread(security: u64, stack: u64, start: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn GetFileAttributesW(path: *const u16) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn PostQuitMessage(code: i32);
    fn SetCursorPos(x: i32, y: i32) -> i32;
}
#[bridge::import]
#[link(name = "winmm", kind = "raw-dylib")]
extern "system" {
    fn PlaySoundW(name: *const u16, module: u64, flags: u32) -> i32;
}
const CLASS: &str = "NyuBildschirmfoto";
/// So lange bleibt die Karte, wenn keine Maus darauf ist, und so lange dauert der Blitz, in Millisekunden.
const STAYS: u64 = 9000;
const FLASH: u64 = 420;
const COMES: u64 = 380;
/// Und so lange die Karte mit der kopierten Farbe
const TELLS: u64 = 2600;
/// Unter Windows ist das eigene Fenster erst nach einem Augenblick weg.
const HIDES: u64 = 160;

pub unsafe fn now() -> [u16; 8] {
    let mut parts = [0; 8];
    GetLocalTime(&mut parts);
    parts
}
/// Aufträge von weiteren Starten
static ORDERS: Orders = Orders(UnsafeCell::new(Vec::new()));
struct Orders(UnsafeCell<Vec<String>>);
/// Nur der eine Thread mit den Fenstern benutzt sie.
unsafe impl Sync for Orders {}

#[bridge::callback]
unsafe extern "system" fn control(window: u64, message: u32, first: u64, second: i64) -> i64 {
    if message != 0x4a {
        return DefWindowProcW(window, message, first, second);
    }
    let data = second as *const u64;
    let (length, from) = ((data.add(1).read() as u32) as usize, data.add(2).read() as *const u8);
    if length > 1 << 16 || from.is_null() {
        return 0;
    }
    (*ORDERS.0.get()).push(String::from_utf8_lossy(core::slice::from_raw_parts(from, length)).into_owned());
    SetTimer(window, 1, 10, 0);
    1
}

/// Ein Bildschirm, auf dem man auswählt
struct Field(Pick);
impl Program for Field {
    fn draw(&mut self, look: &Look, image: &mut Surface, cache: &mut TextCache) {
        (self.0.base.scale, self.0.base.tint) = (look.scale, look.tint);
        self.0.draw(image, cache);
    }
    fn part(&self, _x: i32, _y: i32) -> Part {
        Part::Inside
    }
    fn point_at(&mut self, _part: Option<Part>) {}
    fn press(&mut self, x: i32, y: i32, _held: Held) {
        self.0.press(x, y);
    }
    fn release(&mut self, x: i32, y: i32) {
        self.0.release(x, y);
    }
    fn hover(&mut self, x: i32, y: i32) -> bool {
        self.0.hover(x, y)
    }
    fn leave(&mut self) {
        self.0.leave();
    }
    fn wheel(&mut self, _delta: i32, _x: i32, _y: i32, _held: Held) {}
    fn key(&mut self, code: u32, held: Held) -> bool {
        // Bei der Pipette geht es mit den Pfeilen Punkt für Punkt weiter.
        let by = if held.shift { 10 } else { 1 };
        let step = match code { 0x25 => (-by, 0), 0x26 => (0, -by), 0x27 => (by, 0), 0x28 => (0, by), _ => (0, 0) };
        if step != (0, 0) && self.0.base.menu.is_none() && self.0.choice.borrow().kind == Kind::Color {
            let mut mouse = Point { x: 0, y: 0 };
            unsafe {
                GetCursorPos(&mut mouse);
                SetCursorPos(mouse.x + step.0, mouse.y + step.1);
            }
            return true;
        }
        !held.alt && self.0.pressed(code)
    }
    fn letter(&mut self, _c: char) {}
    fn work(&mut self, _window: u64) {}
    fn context(&mut self, _x: i32, _y: i32) {
        self.0.context();
    }
    fn set_time(&mut self, now: u64) {
        self.0.base.tick = now;
    }
    fn next(&self) -> u32 {
        self.0.next_tick()
    }
    fn close(&mut self, _window: u64) -> bool {
        self.0.choice.borrow_mut().taken = Some(Taken::Cancel);
        false
    }
}
struct Picking {
    windows: Vec<u64>,
    choice: Rc<RefCell<Choice>>,
    shots: Vec<Shot>,
}
/// Packt und speichert nebenher.
struct Packing {
    image: Surface,
    percent: i32,
    path: String,
    /// Erst danach liest der andere Thread, was dabei herauskam.
    done: AtomicBool,
    file: UnsafeCell<(Vec<u8>, bool)>,
}
#[bridge::callback]
unsafe extern "system" fn pack(own: u64) -> u32 {
    let own = Box::from_raw(own as *mut Arc<Packing>);
    let file = png::write(&own.image, own.percent);
    let good = files::write(&own.path, &file).is_ok();
    *own.file.get() = (file, good);
    own.done.store(true, Ordering::Release);
    0
}
impl Packing {
    unsafe fn start(image: Surface, percent: i32, path: String) -> Arc<Packing> {
        let new = Arc::new(Packing { image, percent, path, done: AtomicBool::new(false), file: UnsafeCell::new((Vec::new(), false)) });
        let own = Box::into_raw(Box::new(new.clone())) as u64;
        match CreateThread(0, 0, pack, own, 0, core::ptr::null_mut()) {
            // Dann eben hier, das dauert nur einen Augenblick.
            0 => _ = pack(own),
            thread => _ = CloseHandle(thread),
        }
        new
    }
}
/// Die Karte nach einer Aufnahme
struct Card {
    float: Float,
    small: Surface,
    title: &'static str,
    since: u64,
    hot: u8,
    down: bool,
    close: Rect,
    /// Verschwindet ab hier.
    ends: u64,
    shown: Option<(&'static str, u8)>,
    size: (i32, i32),
}
/// Sagt, welche Farbe kopiert ist.
struct Tells {
    float: Float,
    ends: u64,
}
/// Wartet noch, bevor aufgenommen wird.
struct Wait {
    float: Float,
    until: u64,
    shown: u64,
    what: Taken,
    pointer: bool,
}
/// Gleich wird aufgenommen, das eigene Fenster geht erst noch zu.
struct Soon {
    at: u64,
    pressed: bool,
    kind: Kind,
    at_once: bool,
}
struct App {
    host: Host,
    control: u64,
    cache: TextCache,
    soon: Option<Soon>,
    picking: Option<Picking>,
    wait: Option<Wait>,
    packing: Option<Arc<Packing>>,
    card: Option<Card>,
    tells: Option<Tells>,
    flash: Option<(Float, u64, Rect)>,
    pins: Pins,
    editor: u64,
    desk: Rc<RefCell<Desk>>,
}
unsafe fn colors() -> String {
    format!(r"{}\NyuOS\Farben.txt", rahmen::variable("LOCALAPPDATA"))
}
unsafe fn folder() -> String {
    format!(r"{}\Screenshots", files::folder(Place::Pictures))
}
/// Darf sich etwas bewegen? So steht es in den Einstellungen.
unsafe fn moves() -> bool {
    let mut on = Rect { left: 1, ..Rect::default() };
    SystemParametersInfoW(0x1042, 0, &mut on, 0);
    on.left != 0
}
impl App {
    unsafe fn order(&mut self, line: &str) {
        let line = line.trim().trim_matches('"');
        match line {
            "" | "/bereich" => self.begin(!line.is_empty(), Kind::Area, false),
            "/farbe" => self.begin(true, Kind::Color, false),
            "/fenster" => self.begin(true, Kind::Window, true),
            "/bildschirm" => self.begin(true, Kind::Screen, true),
            path => {
                self.desk.borrow_mut().open = Some(edit::Open::Path(files::full(path)));
                self.show_editor();
            }
        }
    }
    unsafe fn begin(&mut self, pressed: bool, kind: Kind, at_once: bool) {
        if self.picking.is_some() || self.wait.is_some() || self.soon.is_some() {
            return;
        }
        let shown = self.editor != 0 && !pressed && IsWindow(self.editor) != 0;
        if shown {
            ShowWindow(self.editor, 0);
        }
        self.soon = Some(Soon { at: GetTickCount64() as u64 + if shown { HIDES } else { 0 }, pressed, kind, at_once });
    }
    unsafe fn show_editor(&mut self) {
        if self.editor == 0 || IsWindow(self.editor) == 0 {
            let setup = Setup { class: "NyuBildschirmfotoFenster", name: "Bildschirmfoto", size: (1260, 800), least: (980, 520), drops: true, prepare: |_| String::new() };
            self.editor = window::open(&setup, self.host, Style::Usual(false), Box::new(Editor::new(&self.desk)), "");
        } else {
            window::raise(self.editor);
            SetTimer(self.editor, 1, 10, 0);
        }
    }
    unsafe fn shoot(&mut self, soon: Soon) {
        let windows = shoot::windows();
        let Some(shots) = shoot::shoot(soon.pressed).filter(|shots| !shots.is_empty()) else {
            self.back();
            MessageBoxW(0, wide("Der Bildschirm lässt sich gerade nicht aufnehmen.").as_ptr(), wide("Bildschirmfoto").as_ptr(), 0x30);
            return;
        };
        if soon.at_once {
            // Der Bildschirm mit dem Zeiger, oder das Fenster, das vorn ist
            let mut mouse = Point { x: 0, y: 0 };
            GetCursorPos(&mut mouse);
            let front = windows.first().filter(|_| soon.kind == Kind::Window).copied();
            let spot = front.map_or((mouse.x, mouse.y), |area| ((area.left + area.right) / 2, (area.top + area.bottom) / 2));
            let at = shots.iter().position(|shot| shot.area.contains(spot.0, spot.1)).unwrap_or(0);
            let area = front.map_or(shots[at].image.bounds(), |area| shots[at].real(&area));
            return self.taken(&shots, Taken::Part(at, area), false);
        }
        let choice = Choice::new(shots.len());
        choice.borrow_mut().kind = soon.kind;
        if soon.kind == Kind::Color {
            let (format, recent) = color::read(&files::read(&colors(), 4096).map_or(String::new(), |data| String::from_utf8_lossy(&data).into_owned()));
            let mut choice = choice.borrow_mut();
            (choice.format, choice.recent) = (format, recent);
        }
        let setup = Setup { class: "NyuBildschirmfotoAuswahl", name: "Bildschirmfoto", size: (0, 0), least: (0, 0), drops: false, prepare: |_| String::new() };
        let mut opened = Vec::new();
        for (at, shot) in shots.iter().enumerate() {
            let Some(image) = pick::cut(&shot.image, None, &shot.image.bounds()) else { continue };
            let mut pick = Pick::new(&choice, at, image);
            pick.pointer = shot.pointer.as_ref().and_then(|(corner, image)| Some((*corner, pick::cut(image, None, &image.bounds())?)));
            pick.windows = windows.iter().map(|area| shot.real(area)).filter(|area| !area.is_empty()).collect();
            opened.push(window::open(&setup, self.host, Style::Bare(shot.area), Box::new(Field(pick)), ""));
        }
        // Die Tasten hat der erste Bildschirm, dort ist auch die Leiste.
        if opened.len() > 1 {
            window::raise(opened[0]);
        }
        self.picking = Some(Picking { windows: opened, choice, shots });
    }
    /// Das Fenster zum Bearbeiten ist wieder da.
    unsafe fn back(&self) {
        if self.editor != 0 && IsWindow(self.editor) != 0 {
            // SW_SHOWNOACTIVATE
            ShowWindow(self.editor, 4);
        }
    }
    unsafe fn chosen(&mut self) {
        let Some(taken) = self.picking.as_ref().and_then(|picking| picking.choice.borrow_mut().taken.take()) else { return };
        let Some(picking) = self.picking.take() else { return };
        picking.windows.iter().for_each(|&window| _ = DestroyWindow(window));
        let (wait, pointer) = { let choice = picking.choice.borrow(); (choice.wait, choice.pointer) };
        if let Taken::Color(color) = taken {
            let choice = picking.choice.borrow();
            self.copy_color(color, choice.format, choice.recent.clone());
        } else if taken == Taken::Cancel {
            self.back();
        } else if wait == 0 {
            self.taken(&picking.shots, taken, pointer);
        } else if let Some(float) = Float::new(self.host, 0, false) {
            float.hide_from_shots();
            self.wait = Some(Wait { float, until: GetTickCount64() as u64 + 1000 * u64::from(wait), shown: 0, what: taken, pointer });
        }
    }
    unsafe fn copy_color(&mut self, color: u32, format: Format, mut recent: Vec<u32>) {
        let text = format.text(color);
        let good = clip::copy(self.control, &text);
        color::keep(&mut recent, color);
        // Gemerkt wird sie nur zum Wiederholen. Geht das nicht, ist sie trotzdem kopiert.
        _ = files::write(&colors(), color::write(format, &recent).as_bytes());
        self.back();
        let Some(mut float) = Float::new(self.host, 0, false) else { return };
        float.hide_from_shots();
        is_dark();
        if let Some(new) = color::copied(&mut self.cache, float.scale(), color, &text, good) {
            let now = GetTickCount64() as u64;
            float.show(corner(&float, new.size, self.host, 0, now), new.size, &new.pixels);
            self.tells = Some(Tells { float, ends: now + TELLS });
        }
    }
    unsafe fn taken(&mut self, shots: &[Shot], taken: Taken, pointer: bool) {
        let made = match taken {
            Taken::Part(at, area) => shots.get(at).and_then(|shot| Some((pick::cut(&shot.image, shot.pointer.as_ref().filter(|_| pointer), &area)?, shot.percent(), shot.area))),
            _ => {
                let fine = shots.iter().map(Shot::percent).max().unwrap_or(100);
                let all: Option<Vec<(Rect, Surface)>> = shots.iter().map(|shot| {
                    let corner = (shot.area.left * fine / 100, shot.area.top * fine / 100);
                    let image = pick::cut(&shot.image, shot.pointer.as_ref().filter(|_| pointer), &shot.image.bounds())?;
                    Some((image.bounds().moved(corner.0, corner.1), image))
                }).collect();
                all.and_then(|all| pick::together(&all)).map(|image| (image, fine, shots[0].area))
            }
        };
        self.back();
        let Some((image, percent, screen)) = made else { return };
        let animated = moves();
        if animated {
            if let Some(float) = Float::new(self.host, 0x20, true) {
                float.hide_from_shots();
                self.flash = Some((float, GetTickCount64() as u64, screen));
            }
        }
        // SND_ALIAS, SND_ASYNC, SND_NODEFAULT
        PlaySoundW(wide("Bildschirmfoto").as_ptr(), 0, 0x1_0003);
        let copied = clip::copy_image(self.control, &image);
        let (folder, name) = (folder(), pick::file_name(&now()));
        let free = (1..).map(|at| if at == 1 { format!(r"{folder}\{name}.png") } else { format!(r"{folder}\{name} ({at}).png") }).find(|path| GetFileAttributesW(wide(path).as_ptr()) == u32::MAX);
        self.card = None;
        if let Some(float) = Float::new(self.host, 0, false) {
            float.hide_from_shots();
            let scale = float.scale();
            if let Some(small) = card::fitted(&image, (scale.size(card::PREVIEW.0), scale.size(card::PREVIEW.1))) {
                let since = GetTickCount64() as u64;
                self.card = Some(Card { float, small, title: if copied { "Kopiert" } else { "Aufgenommen" }, since: if animated { since } else { 0 }, hot: 0, down: false, close: Rect::default(), ends: since + STAYS, shown: None, size: (0, 0) });
            }
        }
        if let Some(path) = free {
            self.packing = Some(Packing::start(image, percent, path));
        }
    }
    unsafe fn packed(&mut self) {
        let Some(packing) = self.packing.as_ref().filter(|packing| packing.done.load(Ordering::Acquire)) else { return };
        let (file, good) = &mut *packing.file.get();
        if file.is_empty() {
            return;
        }
        let file = core::mem::take(file);
        clip::add_png(self.control, &file);
        if let Some(card) = &mut self.card {
            card.title = match (card.title == "Kopiert", *good) {
                (true, true) => "Kopiert und gespeichert",
                (true, false) => "Kopiert, aber nicht gespeichert",
                (_, true) => "Gespeichert",
                _ => "Speichern ging nicht",
            };
        }
        self.desk.borrow_mut().changed = true;
    }
    unsafe fn tend_card(&mut self, now: u64) {
        let Some(card) = &mut self.card else { return };
        let (mut open, mut gone) = (false, false);
        for event in card.float.events() {
            match event {
                Event::Moved(x, y) => card.hot = 1 + u8::from(card.close.contains(x, y)),
                Event::Left => card.hot = 0,
                Event::Pressed(..) => card.down = true,
                Event::Released(x, y) if card.down => {
                    card.down = false;
                    gone = card.close.contains(x, y);
                    open = !gone && x >= 0 && y >= 0 && x < card.size.0 && y < card.size.1;
                }
                Event::Released(..) => {}
            }
        }
        if card.hot > 0 {
            card.ends = card.ends.max(now + STAYS / 3);
        }
        if card.shown != Some((card.title, card.hot)) {
            is_dark();
            if let Some(new) = card::taken(&mut self.cache, card.float.scale(), &card.small, card.title, card.hot) {
                (card.close, card.size, card.shown) = (new.close, new.size, Some((card.title, card.hot)));
                let corner = corner(&card.float, new.size, self.host, card.since, now);
                card.float.show(corner, new.size, &new.pixels);
            }
        } else if now < card.since + COMES + 40 {
            card.float.move_to(corner(&card.float, card.size, self.host, card.since, now));
        }
        if open {
            if let Some(packing) = &self.packing {
                if let Some(image) = pick::cut(&packing.image, None, &packing.image.bounds()) {
                    self.desk.borrow_mut().open = Some(edit::Open::Image(image, packing.path.clone()));
                }
            }
            self.card = None;
            self.show_editor();
        } else if gone || now >= card.ends {
            self.card = None;
        }
    }
    unsafe fn tend_wait(&mut self, now: u64) {
        let Some(wait) = &mut self.wait else { return };
        if wait.float.events().iter().any(|event| matches!(event, Event::Released(..))) {
            self.wait = None;
            return self.back();
        }
        let left = wait.until.saturating_sub(now).div_ceil(1000);
        if left == 0 {
            let Some(wait) = self.wait.take() else { return };
            let (what, pointer) = (wait.what, wait.pointer);
            drop(wait);
            if let Some(shots) = shoot::shoot(false) {
                self.taken(&shots, what, pointer);
            }
        } else if wait.shown != left {
            wait.shown = left;
            is_dark();
            if let Some(new) = card::waiting(&mut self.cache, wait.float.scale(), left as u32) {
                let corner = corner(&wait.float, new.size, self.host, 0, now);
                wait.float.show(corner, new.size, &new.pixels);
            }
        }
    }
    /// Läuft nach jeder Nachricht und tut, was gerade ansteht.
    unsafe fn step(&mut self) {
        let now = GetTickCount64() as u64;
        for line in core::mem::take(&mut *ORDERS.0.get()) {
            self.order(&line);
        }
        if let Some(soon) = self.soon.take_if(|soon| soon.at <= now) {
            self.shoot(soon);
        }
        self.chosen();
        self.packed();
        self.tend_card(now);
        self.tend_wait(now);
        self.tells.take_if(|tells| tells.ends <= now || tells.float.events().iter().any(|event| matches!(event, Event::Released(..))));
        let wishes = core::mem::take(&mut self.desk.borrow_mut().wishes);
        for wish in wishes {
            match wish {
                Wish::New => self.begin(false, Kind::Area, false),
                Wish::Pin(image) => self.pins.add(self.host, card::ROOM, |scale| card::fitted(&image, (scale.size(card::PINNED.0), scale.size(card::PINNED.1)))),
            }
        }
        self.pins.tend(|scale, image, hot| card::pinned(scale, image, hot).map(|new| (new.size, new.pixels, new.close)));
        if let Some((float, since, area)) = &mut self.flash {
            let left = 1024 - ease(now.saturating_sub(*since), FLASH);
            if left <= 8 { self.flash = None } else { float.cover(area, (left * 170 >> 10) as u8) }
        }
        let moving = self.flash.is_some() || self.card.as_ref().is_some_and(|card| now < card.since + COMES + 40);
        let packing = self.packing.as_ref().is_some_and(|packing| unsafe { !(*packing.file.get()).0.is_empty() } || !packing.done.load(Ordering::Acquire));
        let open = self.editor != 0 && IsWindow(self.editor) != 0;
        if moving || self.soon.is_some() || packing {
            SetTimer(self.control, 1, 10, 0);
        } else if self.card.is_some() || self.wait.is_some() || self.tells.is_some() {
            SetTimer(self.control, 1, 80, 0);
        } else {
            KillTimer(self.control, 1);
            if !open && self.pins.is_empty() && self.picking.is_none() && self.wait.is_none() {
                PostQuitMessage(0);
            }
        }
    }
}
/// Unten rechts über der Leiste. Am Anfang kommt die Karte von etwas weiter unten.
unsafe fn corner(float: &Float, size: (i32, i32), host: Host, since: u64, now: u64) -> (i32, i32) {
    let mut area = Rect::default();
    SystemParametersInfoW(0x30, 0, &mut area, 0);
    let (extent, percent) = (float.extent(size), host.window_percent());
    let down = (1024 - ease(now.saturating_sub(since), COMES)) as i32 * 46 >> 10;
    (area.right - extent.0 + (card::ROOM - 14) * percent / 100, area.bottom - extent.1 + (card::ROOM - 14 + down) * percent / 100)
}
#[bridge::export]
pub unsafe extern "system" fn start(_peb: u64) -> u32 {
    let line = window::rest_of_line();
    // Pfade gelten ab dem Ordner, in dem dieser hier gestartet ist.
    let line = match line.trim().trim_matches('"') {
        path if !path.is_empty() && !path.starts_with('/') => files::full(path),
        _ => line,
    };
    if window::pass_on(CLASS, &line) {
        ExitProcess(0);
    }
    let host = Host::new();
    let (class, module) = (wide(CLASS), GetModuleHandleW(null()));
    let new = Class { size: size_of::<Class>() as u32, style: 0, proc: control, class_extra: 0, window_extra: 0, instance: module, icon: 0, cursor: 0, background: 0, menu: null(), name: class.as_ptr(), small_icon: 0 };
    RegisterClassExW(&new);
    // WS_EX_TOOLWINDOW, WS_POPUP: Man sieht es nie.
    let window = CreateWindowExW(0x80, class.as_ptr(), null(), 0x8000_0000, 0, 0, 0, 0, 0, 0, module, 0);
    if window == 0 {
        ExitProcess(1);
    }
    let mut app = App { host, control: window, cache: TextCache::new(), soon: None, picking: None, wait: None, packing: None, card: None, tells: None, flash: None, pins: Pins::default(), editor: 0, desk: Rc::default() };
    app.order(&line);
    app.step();
    window::pump(|| app.step());
    ExitProcess(0)
}
