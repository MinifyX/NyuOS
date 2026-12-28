// SPDX-License-Identifier: GPL-2.0-or-later
//! Gemeinsame Textausgabe auf Bildschirm und serielle Schnittstelle.
use crate::{desktop, process::Process, scheduler::Mutex, screen::{Screen, BACK}, serial::Serial, splash};
use alloc::string::String;
use bootinfo::Framebuffer;
use core::fmt::{self, Write};

struct Console {
    serial: Serial,
    screen: Option<Screen>,
    /// Bisherige Ausgabe für das Fenster der Konsole. `None`, sobald es offen ist.
    log: Option<String>,
    /// In diesen Tab wird gerade geschrieben, `None` ist der älteste.
    tab: Option<u32>,
    /// Solange das Startbild da ist, geht der Text am Bildschirm vorbei.
    quiet: bool,
}
impl Write for Console {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.serial.write_str(text)?;
        match &mut self.log {
            Some(log) => {
                // Davor geht es auch ohne Speicherverwaltung.
                if log.capacity() - log.len() >= text.len() {
                    log.push_str(text);
                }
                self.screen.as_mut().filter(|_| !self.quiet).map_or(Ok(()), |s| s.write_str(text))
            }
            None => {
                desktop::print(self.tab, text);
                Ok(())
            }
        }
    }
}

/// Andere Threads schlafen, solange einer schreibt. Aus Interrupts nicht benutzen.
static CONSOLE: Mutex<Console> = Mutex::new(Console { serial: Serial::OFF, screen: None, log: Some(String::new()), tab: None, quiet: false });

/// # Safety
/// Nur einmal beim Start aufrufen, `fb` muss gültig sein.
pub unsafe fn init(fb: Framebuffer, show_text: bool) {
    let mut console = CONSOLE.lock();
    console.serial = Serial::new();
    console.screen = Screen::new(fb);
    console.quiet = !show_text;
}

/// Nach dem Wechsel der Seitentabellen liegt der Bildspeicher an einer neuen Adresse.
pub fn move_screen(base: u64) {
    if let Some(screen) = &mut CONSOLE.lock().screen {
        screen.move_to(base);
    }
}

pub fn print(text: fmt::Arguments) {
    print_in(None, text);
}
/// Dasselbe in einem bestimmten Tab. Ist er schon zu, steht es nur im Protokoll.
pub fn print_in(tab: Option<u32>, text: fmt::Arguments) {
    let mut console = CONSOLE.lock();
    console.tab = tab;
    let _ = console.write_fmt(text);
}

/// Ausgabe eines Programms, dessen Steuerfolgen gelten sollen. Ins Protokoll kommt nur `plain`, und `only_down` heißt, dass ein
/// Zeilenvorschub in der Spalte bleibt.
pub fn control(process: &Process, bytes: &[u8], plain: fmt::Arguments, only_down: bool) {
    let mut console = CONSOLE.lock();
    if console.log.is_some() {
        console.tab = process.tab();
        let _ = console.write_fmt(plain);
        return;
    }
    let _ = console.serial.write_fmt(plain);
    desktop::escape::control(process, bytes, only_down);
}

/// Nur ins Protokoll, nicht auf den Bildschirm
pub fn log(text: fmt::Arguments) {
    let _ = CONSOLE.lock().serial.write_fmt(text);
}

/// Ab jetzt ist Speicher da: Die Ausgabe wird für das spätere Fenster mitgeschrieben, und das Startbild kann kommen.
pub fn keep_log() {
    let mut console = CONSOLE.lock();
    console.log = Some(String::with_capacity(8 * 1024));
    if let Some(screen) = console.screen.as_ref().filter(|_| console.quiet) {
        splash::show(screen.framebuffer(), BACK);
    }
}
/// Holt die bisherigen Meldungen auf den Bildschirm, wenn noch keine Fenster da sind.
pub fn show_text() {
    let console = &mut *CONSOLE.lock();
    if let (Some(log), Some(screen), true) = (&console.log, &mut console.screen, console.quiet) {
        console.quiet = false;
        screen.restart();
        let _ = screen.write_str(log);
    }
}
/// Wechselt vom einfachen Textbildschirm zu Fenstern.
pub fn open_window() {
    let screen = CONSOLE.lock().screen.as_ref().map(Screen::framebuffer);
    let screen = desktop::mode::find(screen);
    let mut console = CONSOLE.lock();
    if let Some(log) = console.log.take() {
        splash::end();
        desktop::start(screen, &log);
    }
    drop(console);
    desktop::mode::start();
    crate::power::watch_button();
}

/// Fehlerbildschirm. Ignoriert die Sperre, weil der Absturz mitten in einer Ausgabe
/// passiert sein kann. Der Aufrufer hält danach an.
pub fn crash(text: fmt::Arguments) {
    let console = unsafe { &mut *CONSOLE.force() };
    // Erst seriell: Scheitert das Zeichnen, ist die Meldung schon draußen.
    let _ = console.serial.write_fmt(text);
    if let Some(screen) = &mut console.screen {
        crate::virtio::gpu::leave();
        screen.crash();
        let _ = screen.write_fmt(text);
    }
}

#[macro_export]
macro_rules! print {
    ($($text:tt)*) => { $crate::console::print(format_args!($($text)*)) };
}

#[macro_export]
macro_rules! println {
    () => { $crate::console::print(format_args!("\n")) };
    ($($text:tt)*) => { $crate::console::print(format_args!("{}\n", format_args!($($text)*))) };
}
