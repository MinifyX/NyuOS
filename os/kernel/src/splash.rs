// SPDX-License-Identifier: GPL-2.0-or-later
//! Startbildschirm: Das Zeichen dreht seine Runden, bis die Fenster da sind. Der Start wartet nie darauf.
//!
//! Die Meldungen stehen solange nur im Protokoll. Zu sehen sind sie, wenn der Start zu lange dauert, wenn beim Einschalten T
//! gedrückt wurde und beim Fehlerbildschirm.
use crate::{console, desktop, scheduler::{self, Mutex}, time::{self, MILLISECOND, SECOND}};
use bootinfo::Framebuffer;
use grafik::{Canvas, Scale, Surface, TextCache, BOLD};

const SIDE: i32 = 96;
const WIDTH: i32 = 200;
const HEIGHT: i32 = SIDE + 48;
const TEXT: &str = "NyuOS startet";
const INK: grafik::Color = 0xffffff;
const FRAME: u64 = 16 * MILLISECOND;
/// Danach stimmt wohl etwas nicht, dann helfen die Meldungen mehr.
const PATIENCE: u64 = 10 * SECOND;

struct Splash {
    screen: Framebuffer,
    image: Surface,
    /// Linke obere Ecke auf dem Bildschirm
    place: (i32, i32),
    back: grafik::Color,
}
static SPLASH: Mutex<Option<Splash>> = Mutex::new(None);

impl Splash {
    fn new(screen: Framebuffer, back: grafik::Color) -> Option<Self> {
        let real = desktop::real_size(&screen);
        let scale = Scale::new(desktop::recommended(&screen));
        let mut image = Surface::scaled(WIDTH, HEIGHT, scale, back)?;
        let size = image.bounds();
        if size.right > real.0 || size.bottom > real.1 {
            return None;
        }
        let left = (WIDTH - BOLD.width(TEXT, 16)) / 2;
        Canvas::new(&mut image).text(&mut TextCache::new(), &BOLD, 16, left, SIDE + 22, TEXT, INK);
        Some(Splash { screen, image, place: ((real.0 - size.right) / 2, (real.1 - size.bottom) / 2), back })
    }
    fn draw(&mut self, millis: u64) {
        let left = (WIDTH - SIDE) / 2;
        let mut canvas = Canvas::new(&mut self.image);
        canvas.fill(&grafik::Rect::sized(left, 0, SIDE, SIDE), self.back);
        grafik::loading(&mut canvas, left, 0, SIDE, INK, millis);
        desktop::paint::put(&self.screen, &self.image, &self.image.bounds(), self.place);
    }
}

/// Zeigt das ruhende Zeichen. Braucht schon Speicher, aber noch keine Threads.
pub fn show(screen: Framebuffer, back: grafik::Color) {
    let mut splash = Splash::new(screen, back);
    if let Some(splash) = &mut splash {
        splash.draw(0);
    }
    *SPLASH.lock() = splash;
}
/// Ab hier bewegt es sich.
pub fn run() {
    if SPLASH.lock().is_none() {
        return;
    }
    let start = time::now();
    // Ohne Thread bleibt es stehen, der Start geht trotzdem weiter.
    let _ = scheduler::spawn("Startbild", scheduler::INTERACTIVE, move || {
        loop {
            let past = time::now() - start;
            match SPLASH.lock().as_mut() {
                Some(_) if past > PATIENCE => break,
                Some(splash) => splash.draw(past / MILLISECOND),
                None => return,
            }
            scheduler::sleep_until(time::now() + FRAME);
        }
        // Erst loslassen, dann fragen: Die Konsole hält ihre Sperre, während sie `end` ruft.
        end();
        console::show_text();
    });
}
/// Danach zeichnet hier niemand mehr.
pub fn end() {
    *SPLASH.lock() = None;
}
