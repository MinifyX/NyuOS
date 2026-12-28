// SPDX-License-Identifier: GPL-2.0-or-later
//! Einfache Textausgabe direkt in den Bildspeicher.
use crate::font;
use bootinfo::Framebuffer;
use core::fmt;

const MARGIN: u32 = 32;
const NORMAL: (u8, u8, u8) = (18, 18, 28);
/// Dieselbe Farbe für das Startbild
pub const BACK: u32 = (NORMAL.0 as u32) << 16 | (NORMAL.1 as u32) << 8 | NORMAL.2 as u32;
const CRASH: (u8, u8, u8) = (110, 20, 35);
const TEXT: (u8, u8, u8) = (240, 240, 245);

/// Kopfzeile und eine Leerzeile bleiben beim Scrollen stehen.
const FIXED: usize = 2;
const COLUMNS: usize = 256;
const ROWS: usize = 128;
/// Was auf dem Bildschirm steht, 0 = leer. Zurücklesen aus dem Bildspeicher wäre langsam.
type Cells = [[u32; COLUMNS]; ROWS];
struct Shared(core::cell::UnsafeCell<Cells>);
unsafe impl Sync for Shared {}
static CELLS: Shared = Shared(core::cell::UnsafeCell::new([[0; COLUMNS]; ROWS]));

pub struct Screen {
    cells: *mut Cells,
    fb: Framebuffer,
    x: u32,
    y: u32,
    background: (u8, u8, u8),
    /// Größe eines Punkts der Schrift
    scale: u32,
    /// Fehlerbildschirm: Was nicht mehr passt, entfällt, damit der Anfang stehen bleibt.
    crashed: bool,
}

// Es gibt nur eine Konsole, und die liegt hinter einer Sperre.
unsafe impl Send for Screen {}

impl Screen {
    /// # Safety
    /// `fb` muss einen gültigen, beschreibbaren Bildspeicher beschreiben.
    pub unsafe fn new(fb: Framebuffer) -> Option<Self> {
        Self::with(fb, CELLS.0.get())
    }
    unsafe fn with(fb: Framebuffer, cells: *mut Cells) -> Option<Self> {
        if fb.base == 0 {
            return None;
        }
        let mut screen = Screen { cells, fb, x: MARGIN, y: MARGIN, background: NORMAL, scale: (fb.width / 640).clamp(3, 8), crashed: false };
        screen.clear(NORMAL);
        Some(screen)
    }

    pub fn move_to(&mut self, base: u64) {
        self.fb.base = base;
    }

    pub fn framebuffer(&self) -> Framebuffer {
        self.fb
    }

    /// Leerer Bildschirm, danach geht es oben los.
    pub fn restart(&mut self) {
        self.clear(NORMAL);
    }

    /// Fehlerbildschirm. Bei kleiner Auflösung mit kleinerer Schrift.
    pub fn crash(&mut self) {
        self.crashed = true;
        self.scale = if self.fb.width >= 1024 && self.fb.height >= 768 { (self.fb.width / 640).clamp(3, 8) } else { 2 };
        self.clear(CRASH);
    }

    fn cell(&self) -> u32 {
        6 * self.scale
    }
    fn line(&self) -> u32 {
        11 * self.scale
    }
    fn full(&self) -> bool {
        self.y + self.line() > self.fb.height.saturating_sub(MARGIN) || self.position().1 >= ROWS
    }
    /// Spalte und Zeile der Schreibposition
    fn position(&self) -> (usize, usize) {
        (((self.x - MARGIN) / self.cell()) as usize, ((self.y - MARGIN) / self.line()) as usize)
    }

    fn clear(&mut self, color: (u8, u8, u8)) {
        self.background = color;
        self.fill(0, 0, self.fb.width, self.fb.height, color);
        (self.x, self.y) = (MARGIN, MARGIN);
    }

    fn fill(&mut self, x: u32, y: u32, width: u32, height: u32, (r, g, b): (u8, u8, u8)) {
        let color = if self.fb.bgr == 1 { [b, g, r, 0] } else { [r, g, b, 0] };
        let color = u32::from_le_bytes(color);
        for row in y..(y + height).min(self.fb.height) {
            for column in x..(x + width).min(self.fb.width) {
                let index = row as usize * self.fb.stride as usize + column as usize;
                unsafe { (self.fb.base as *mut u32).add(index).write_volatile(color) };
            }
        }
    }

    fn newline(&mut self) {
        self.x = MARGIN;
        self.y += self.line();
        if self.full() && !self.crashed {
            self.scroll();
        }
    }

    /// Schiebt alles unter der Kopfzeile eine Zeile hoch. Zeichnet nur, was sich ändert.
    fn scroll(&mut self) {
        let end = self.position().1; // erste Zeile, die nicht mehr passt
        for row in FIXED..end {
            for column in 0..COLUMNS {
                let cells = unsafe { &mut *self.cells };
                let new = if row + 1 < end { cells[row + 1][column] } else { 0 };
                if core::mem::replace(&mut cells[row][column], new) != new {
                    self.x = MARGIN + column as u32 * self.cell();
                    self.y = MARGIN + row as u32 * self.line();
                    self.draw(char::from_u32(new).filter(|&c| c != '\0').unwrap_or(' '));
                }
            }
        }
        self.x = MARGIN;
        self.y = MARGIN + (end.max(FIXED + 1) as u32 - 1) * self.line();
    }

    /// Zeichnet an der Schreibposition und merkt sich das Zeichen.
    fn place(&mut self, c: char) {
        let (column, row) = self.position();
        // Nach einem Absturz nichts mehr merken, gescrollt wird dann nicht.
        if !self.crashed && row < ROWS && column < COLUMNS {
            unsafe { (*self.cells)[row][column] = if c == ' ' { 0 } else { c.into() } };
        }
        self.draw(c);
    }

    fn put(&mut self, c: char) {
        if self.crashed && self.full() {
            return;
        }
        match c {
            '\n' => return self.newline(),
            '\r' => {
                self.x = MARGIN;
                return;
            }
            '\t' => {
                let column = (self.x - MARGIN) / self.cell();
                (column % 8..8).for_each(|_| self.put(' '));
                return;
            }
            '\u{8}' => {
                self.x = self.x.saturating_sub(self.cell()).max(MARGIN);
                return self.place(' ');
            }
            _ => {}
        }
        if self.x + self.cell() > self.fb.width.saturating_sub(MARGIN) || self.position().0 >= COLUMNS {
            self.newline();
            if self.crashed && self.full() {
                return;
            }
        }
        self.place(c);
        self.x += self.cell();
    }

    fn draw(&mut self, c: char) {
        for (row, bits) in font::glyph(c).into_iter().enumerate() {
            for column in 0..6 {
                let color = if bits << 1 & (0x20 >> column) != 0 { TEXT } else { self.background };
                let (x, y) = (self.x + column * self.scale, self.y + row as u32 * self.scale);
                self.fill(x, y, self.scale, self.scale, color);
            }
        }
    }
}

/// Nach vielen Zeilen steht dasselbe da, als hätte man nur die letzten geschrieben.
#[cfg(feature = "selftest")]
pub fn test_scroll() {
    use alloc::{boxed::Box, format, vec};
    // 640 x 480: 32 Spalten, 12 Zeilen
    let show = |lines: core::ops::Range<u32>| {
        let mut pixels = vec![0u32; 640 * 480 + 1];
        let mut cells: Box<Cells> = vec![[0; COLUMNS]; ROWS].into_boxed_slice().try_into().ok().unwrap();
        let fb = Framebuffer { base: pixels.as_mut_ptr() as u64, width: 640, height: 480, stride: 640, bgr: 1, dpi: 0 };
        let mut screen = unsafe { Screen::with(fb, &mut *cells) }.unwrap();
        let mut draw = |text: &str| fmt::Write::write_str(&mut screen, text).unwrap();
        draw("Kopf\n\n");
        lines.for_each(|i| draw(&format!("{}Zeile {i}\n", "#".repeat(i as usize % 40))));
        draw("Fortschritt 10 %\rFortschritt 20 %");
        assert!(pixels.last() == Some(&0));
        pixels
    };
    let few = show(91..100);
    assert!(few == show(0..100) && few != show(0..99), "Scrollen zeigt etwas Falsches");
}

/// Eine lange Meldung bei kleiner Auflösung: Der Anfang muss stehen bleiben.
#[cfg(feature = "selftest")]
pub fn test_crash() {
    for (width, height) in [(640, 480), (800, 600), (1, 1), (0, 0)] {
        let mut pixels = alloc::vec![0u32; (width * height) as usize + 1];
        let fb = Framebuffer { base: pixels.as_mut_ptr() as u64, width, height, stride: width, bgr: 1, dpi: 0 };
        let mut screen = unsafe { Screen::new(fb) }.unwrap();
        screen.crash();
        let draw = |screen: &mut Screen, text: &str| fmt::Write::write_str(screen, text).unwrap();
        draw(&mut screen, "XXXXXXXX\n");
        let first = pixels.clone();
        for _ in 0..50 {
            draw(&mut screen, "Eine lange Zeile, die sicher umgebrochen werden muss, weil sie zu breit ist.\n");
        }
        // Obere Textzeile unverändert, nichts hinter dem Ende beschrieben.
        let top = (width * (MARGIN + screen.line()).min(height)) as usize;
        assert!(pixels[..top] == first[..top], "Fehlerbildschirm löscht seinen Anfang");
        assert!(pixels.last() == Some(&0) && (width < 640 || first != pixels));
    }
}

impl fmt::Write for Screen {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        text.chars().for_each(|c| self.put(c));
        Ok(())
    }
}
