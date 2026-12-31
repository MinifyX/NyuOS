// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Fenster mit runden Ecken und durchsichtigem Rand: die Karte nach einer Aufnahme, das Herunterzählen und angeheftete Bilder
use crate::pick::picture;
use alloc::{string::ToString, vec::Vec};
use blatt::ui::CROSS;
use grafik::{mix, plate::{plate, Shadow}, sign, theme::*, tone, Canvas, Pixels, Rect, Scale, Surface, TextCache, BOLD, NORMAL};

/// Rand für den Schatten
pub const ROOM: i32 = 26;
/// So groß wird die Vorschau auf der Karte höchstens und ein angeheftetes Bild am Anfang.
pub const PREVIEW: (i32, i32) = (272, 154);
pub const PINNED: (i32, i32) = (420, 300);
const WIDE: i32 = 296;
const RADIUS: i32 = 14;

/// Verkleinert ein Bild, bis es in `most` Punkte passt. Größer wird es nie.
pub fn fitted(image: &Surface, most: (i32, i32)) -> Option<Surface> {
    let size = (image.bounds().width(), image.bounds().height());
    if size.0 <= most.0 && size.1 <= most.1 {
        return crate::pick::cut(image, None, &image.bounds());
    }
    // Die knappere Seite entscheidet.
    let wide = i64::from(size.0) * i64::from(most.1) > i64::from(size.1) * i64::from(most.0);
    let (own, to) = if wide { (size.0, most.0) } else { (size.1, most.1) };
    let side = |value: i32| ((i64::from(value) * i64::from(to) / i64::from(own)) as i32).max(1);
    let (width, height) = (side(size.0), side(size.1));
    let mut new = Surface::new(width, height, 0)?;
    // Jeder neue Punkt ist das Mittel der alten darunter.
    let cut = |at: i32, own: i32, new: i32| (i64::from(at) * i64::from(own) / i64::from(new)) as i32;
    let mut sums = alloc::vec![[0u32; 3]; width as usize];
    for y in 0..height {
        let (top, bottom) = (cut(y, size.1, height), cut(y + 1, size.1, height));
        sums.fill([0; 3]);
        for line in top..bottom.max(top + 1) {
            let line = image.read(line);
            for (x, sum) in (0..).zip(&mut sums) {
                for &pixel in &line[cut(x, size.0, width) as usize..cut(x + 1, size.0, width).max(cut(x, size.0, width) + 1) as usize] {
                    sum.iter_mut().zip([16, 8, 0]).for_each(|(sum, by)| *sum += pixel >> by & 255);
                }
            }
        }
        for ((x, to), sum) in (0..).zip(new.row(y)).zip(&sums) {
            let count = (bottom - top).max(1) as u32 * (cut(x + 1, size.0, width) - cut(x, size.0, width)).max(1) as u32;
            *to = sum.iter().fold(0, |all, sum| all << 8 | (sum + count / 2) / count);
        }
    }
    Some(new)
}
/// Zeichnet einmal auf Schwarz und einmal auf Weiß. Aus dem Unterschied folgt, wie durchsichtig jeder Punkt ist. Die Farben sind danach
/// schon mit ihrer Deckkraft malgenommen, wie es `UpdateLayeredWindow` will.
pub fn clear(size: (i32, i32), scale: Scale, mut draw: impl FnMut(&mut Canvas)) -> Option<Vec<u32>> {
    let mut both = [Surface::new(size.0, size.1, 0)?, Surface::new(size.0, size.1, 0xff_ffff)?];
    both.iter_mut().for_each(|image| {
        image.set_scale(scale);
        draw(&mut Canvas::new(image));
    });
    let mut out = Vec::with_capacity(size.0 as usize * size.1 as usize);
    for y in 0..size.1 {
        out.extend(both[0].read(y).iter().zip(both[1].read(y)).map(|(&black, &white)| {
            let alpha = 255 - (white >> 8 & 255).saturating_sub(black >> 8 & 255);
            let part = |by: u32| (black >> by & 255).min(alpha) << by;
            alpha << 24 | part(16) | part(8) | part(0)
        }));
    }
    Some(out)
}
/// Eine Karte in den Maßen des Entwurfs, dahinter in echten Punkten
pub struct Card {
    pub pixels: Vec<u32>,
    pub size: (i32, i32),
    /// Der Knopf zum Schließen, in echten Punkten
    pub close: Rect,
}
fn cross(canvas: &mut Canvas, place: &Rect, hot: bool) {
    plate(canvas, place, 9, (tone(if hot { SURFACE } else { CANVAS }), 235), (tone(BORDER), 255), None);
    sign::drawn(canvas, CROSS, place.left + (place.width() - 16) / 2, place.top + (place.height() - 16) / 2, 16, tone(INK), 16);
}
/// Nach der Aufnahme: das kleine Bild, was damit geschehen ist und was man tun kann. `hot`: 1 = Maus darüber, 2 = auf dem Kreuz
pub fn taken(cache: &mut TextCache, scale: Scale, small: &Surface, title: &str, hot: u8) -> Option<Card> {
    let high = scale.from(small.bounds().height()).max(60);
    let all = (WIDE + 2 * ROOM, high + 76 + 2 * ROOM);
    let size = (scale.size(all.0), scale.size(all.1));
    let area = Rect::sized(ROOM, ROOM, WIDE, high + 76);
    let close = Rect::sized(area.right - 40, area.top + 10, 30, 30);
    let pixels = clear(size, scale, |canvas| {
        let back = mix(tone(SURFACE), tone(CANVAS), 70);
        plate(canvas, &area, RADIUS, (back, 255), (tone(BORDER), 255), Some(Shadow { color: 0x0c0c1a, alpha: 90, blur: 22, down: 7 }));
        let frame = Rect::sized(area.left + 12, area.top + 12, WIDE - 24, high);
        plate(canvas, &frame, 9, (mix(tone(CANVAS), tone(INK), 14), 255), (0, 0), None);
        let real = scale.rect(&frame);
        picture(canvas, small, (real.left + (real.width() - small.bounds().width()) / 2, real.top + (real.height() - small.bounds().height()) / 2), scale.size(9));
        canvas.text(cache, &BOLD, 14, frame.left + 2, frame.bottom + 11, title, tone(INK));
        canvas.text(cache, &NORMAL, 13, frame.left + 2, frame.bottom + 33, "Zum Bearbeiten anklicken", tone(MUTED));
        if hot > 0 {
            cross(canvas, &close, hot > 1);
        }
    })?;
    Some(Card { pixels, size, close: scale.rect(&close) })
}
/// Zählt herunter, bevor aufgenommen wird.
pub fn waiting(cache: &mut TextCache, scale: Scale, left: u32) -> Option<Card> {
    let area = Rect::sized(ROOM, ROOM, WIDE, 72);
    let size = (scale.size(WIDE + 2 * ROOM), scale.size(72 + 2 * ROOM));
    let text = left.to_string();
    let pixels = clear(size, scale, |canvas| {
        plate(canvas, &area, RADIUS, (mix(tone(SURFACE), tone(CANVAS), 70), 255), (tone(BORDER), 255), Some(Shadow { color: 0x0c0c1a, alpha: 90, blur: 22, down: 7 }));
        let round = Rect::sized(area.left + 14, area.top + 14, 44, 44);
        plate(canvas, &round, 13, (crate::COLOR, 255), (0, 0), None);
        canvas.text(cache, &BOLD, 24, round.left + (44 - BOLD.width(&text, 24)) / 2, round.top + (44 - BOLD.line(24)) / 2, &text, WHITE);
        canvas.text(cache, &BOLD, 14, round.right + 14, area.top + 16, "Gleich wird aufgenommen", tone(INK));
        canvas.text(cache, &NORMAL, 13, round.right + 14, area.top + 38, "Zum Abbrechen anklicken", tone(MUTED));
    })?;
    Some(Card { pixels, size, close: Rect::default() })
}
/// Ein angeheftetes Bild
pub fn pinned(scale: Scale, image: &Surface, hot: u8) -> Option<Card> {
    let room = scale.size(ROOM);
    let bounds = image.bounds();
    let size = (bounds.width() + 2 * room, bounds.height() + 2 * room);
    let close = Rect::sized(scale.from(room + bounds.width()) - 38, ROOM + 8, 30, 30);
    let pixels = clear(size, scale, |canvas| {
        let area = scale.around(&bounds.moved(room, room));
        plate(canvas, &area, RADIUS, (0, 0), (0, 0), Some(Shadow { color: 0x0c0c1a, alpha: 110, blur: 22, down: 7 }));
        picture(canvas, image, (room, room), scale.size(RADIUS));
        if hot > 0 {
            cross(canvas, &close, hot > 1);
        }
    })?;
    Some(Card { pixels, size, close: scale.rect(&close) })
}
