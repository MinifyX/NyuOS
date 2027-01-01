// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Fläche hinter allen Fenstern, auf der die Symbole des Schreibtischs liegen. Gezeichnet und bedient werden sie von einem
//! gewöhnlichen Programm, siehe `shell::draws_desktop`. Der Kernel sorgt nur dafür, dass dieses eine Fenster immer hinten und so
//! groß wie alle Bildschirme zusammen bleibt.
use super::*;
use crate::memory::frames;
use nt::window::{BACKDROP_BE, BACKDROP_LIGHT, BACKDROP_MENU};

/// Seite einer Kachel in echten Punkten
const TILE: i32 = 128;
/// So viele Kacheln reichen für so viele Punkte.
fn tiles(points: i32) -> i32 {
    (points + TILE - 1) / TILE
}
/// Inhalt aus Kacheln, jeder Punkt mit eigener Deckkraft. Wo nichts liegt, fehlt die Kachel: Ein paar Symbole brauchen so kaum
/// Speicher, auch auf großen Bildschirmen.
pub struct Sheet {
    size: (i32, i32),
    tiles: Vec<Vec<u32>>,
}
impl Sheet {
    pub fn new(size: (i32, i32)) -> Result<Self, Status> {
        let count = (tiles(size.0) * tiles(size.1)) as usize;
        let mut tiles = Vec::new();
        tiles.try_reserve_exact(count).map_err(|_| Status::NO_MEMORY)?;
        tiles.resize_with(count, Vec::new);
        Ok(Sheet { size, tiles })
    }
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.size.0, self.size.1)
    }
    /// Kachel, Stelle darin, und wie viele Punkte es von dort bis zu ihrem rechten Rand sind
    fn at(&self, x: i32, y: i32) -> (usize, usize, usize) {
        ((y / TILE * tiles(self.size.0) + x / TILE) as usize, (y % TILE * TILE + x % TILE) as usize, (TILE - x % TILE) as usize)
    }
    /// `part` liegt ganz in `bounds`. `read` füllt ein Stück einer Zeile.
    pub fn write(&mut self, part: &Rect, mut read: impl FnMut(i32, i32, &mut [u32]) -> Result<(), Status>) -> Result<(), Status> {
        let mut line = [0u32; TILE as usize];
        let clear = |row: &[u32]| row.iter().all(|pixel| pixel >> 24 == 0);
        for y in part.top..part.bottom {
            let mut x = part.left;
            while x < part.right {
                let (tile, start, room) = self.at(x, y);
                let row = &mut line[..room.min((part.right - x) as usize)];
                read(x, y, row)?;
                x += row.len() as i32;
                let tile = &mut self.tiles[tile];
                if tile.is_empty() {
                    if clear(row) {
                        continue;
                    }
                    let size = (TILE * TILE) as usize;
                    if frames::user_pages() < 256 || tile.try_reserve_exact(size).is_err() {
                        return Err(Status::NO_MEMORY);
                    }
                    tile.resize(size, 0);
                }
                tile[start..start + row.len()].copy_from_slice(row);
            }
        }
        for y in (part.top / TILE..tiles(part.bottom)).map(|row| row * TILE) {
            for x in (part.left / TILE..tiles(part.right)).map(|column| column * TILE) {
                let tile = self.at(x, y).0;
                if clear(&self.tiles[tile]) {
                    self.tiles[tile] = Vec::new();
                }
            }
        }
        Ok(())
    }
    /// Legt eine Zeile über das, was schon in `row` steht.
    pub fn lay_on(&self, y: i32, first: i32, row: &mut [grafik::Color]) {
        let mut done = 0;
        while done < row.len() {
            let (tile, start, room) = self.at(first + done as i32, y);
            let count = room.min(row.len() - done);
            if let Some(from) = self.tiles[tile].get(start..start + count) {
                row[done..done + count].iter_mut().zip(from).for_each(|(pixel, &over)| *pixel = paint::lay(*pixel, over, 255));
            }
            done += count;
        }
    }
    #[cfg(feature = "selftest")]
    pub fn used(&self) -> usize {
        self.tiles.iter().filter(|tile| !tile.is_empty()).count()
    }
}

impl Desktop {
    /// Größe in echten Punkten, alle Bildschirme nebeneinander, siehe `strip_on`
    pub fn sheet_size(&self) -> (i32, i32) {
        let count = self.count_screens();
        (self.strip_on(count), (0..count).map(|at| self.real_on(at).1).max().unwrap_or(0))
    }
    pub fn is_backdrop(&self, id: u32) -> bool {
        self.find(id).is_some_and(Window::is_backdrop)
    }
    /// So viele liegen hinten, je angemeldetem Benutzer eines.
    pub fn backdrops(&self) -> usize {
        self.windows.iter().take_while(|w| w.is_backdrop()).count()
    }
    /// WM_SETTINGCHANGE mit SPI_SETDESKWALLPAPER: Die Schrift auf dem Schreibtisch muss lesbar bleiben.
    pub fn tell_backdrops(&self) {
        self.windows.iter().filter(|w| w.is_backdrop()).for_each(|w| self.send(w.id, 0x1a, 0x14, 0));
    }
    /// Macht ein noch verstecktes Fenster ohne Rahmen dazu.
    fn become_backdrop(&mut self, id: u32) -> Result<(), Status> {
        let at = self.at(id).ok_or(Status::INVALID_HANDLE)?;
        let window = &self.windows[at];
        let seat = window.owner.as_ref().filter(|owner| owner.desk.is_first()).ok_or(Status::NOT_SUPPORTED)?.program.seat;
        let taken = self.windows.iter().any(|w| w.is_backdrop() && w.owner.as_ref().is_some_and(|owner| owner.program.seat == seat));
        if taken || window.parent != 0 || window.style != 0 {
            return Err(Status::ACCESS_DENIED);
        }
        let sheet = Sheet::new(self.sheet_size())?;
        let mut window = self.windows.remove(at);
        (window.frame, window.normal, window.sheet, window.image) = (self.all(), self.all(), Some(sheet), Surface::default());
        self.windows.insert(0, window);
        Ok(())
    }
    /// Ist der Hintergrund dort eher hell? Es zählt der Bildschirm, auf dem die Ecke oben links liegt.
    fn is_light(&self, area: &Rect) -> bool {
        let at = self.screen_at((area.left, area.top)).unwrap_or(0);
        let (wallpaper, evening) = if at == 0 { (&self.wallpaper, &self.evening) } else { (&self.others[at - 1].wallpaper, &self.others[at - 1].evening) };
        let wallpaper = match evening {
            Some(_) if self.share_on(at) >= 128 => evening,
            // Nachts bleibt von keinem Bild genug Licht übrig. Eines, das mit der Sonne wandert, ist dann von sich aus dunkel.
            None if self.day.picture[0] < 128 && self.scene_on(at).is_none() => return false,
            _ => wallpaper,
        };
        let from = self.corner_on(at);
        wallpaper.as_ref().is_none_or(|image| grafik::is_light(image, &self.scale_on(at).rect(area).moved(-from.0, -from.1)))
    }
}
/// Siehe `NyuBackdrop`. Ob das Programm der Schreibtisch werden darf, hat der Aufrufer geprüft.
pub fn backdrop(process: u32, id: u32, action: u32, area: Rect) -> Result<u32, Status> {
    with_own(process, id, |desktop| {
        if action == BACKDROP_BE {
            return desktop.become_backdrop(id).map(|_| 0);
        }
        if !desktop.is_backdrop(id) {
            return Err(Status::ACCESS_DENIED);
        }
        match action {
            BACKDROP_LIGHT => Ok(desktop.is_light(&area).into()),
            // Nur dort, wo der Benutzer gerade auf ihn zeigt
            BACKDROP_MENU if desktop.is_open() && desktop.under == Hit::Window(id, Part::Client) => {
                desktop.context_menu(Hit::Nothing);
                Ok(0)
            }
            BACKDROP_MENU => Err(Status::ACCESS_DENIED),
            _ => Err(Status::INVALID_PARAMETER),
        }
    })
}
