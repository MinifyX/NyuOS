// SPDX-License-Identifier: GPL-2.0-or-later
//! Seiten für Drucker und Vorschau (EM_FORMATRANGE, EM_DISPLAYBAND). Gezeichnet wird in den DC, den das Programm nennt.
use crate::{control::Control, layout::{Broken, Face, Frame}};
use alloc::{collections::BTreeMap, vec::Vec};
use core::{mem::swap, ops::Range};
use grafik::Rect;
use gui::*;

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn GetDeviceCaps(dc: u64, index: i32) -> i32;
}
/// FORMATRANGE, Maße in Twips
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Order {
    pub dc: nt::Word,
    target: nt::Word,
    area: Rect,
    page: Rect,
    range: [i32; 2],
}
/// Umbruch für das Papier. Er bleibt bis zur nächsten Änderung, sonst bräche jede Seite alles neu um.
pub struct Paper {
    /// Punkte je Zoll, Breite, Stand des Texts
    key: (i32, i32, u64),
    dc: u64,
    faces: BTreeMap<u32, Face>,
    broken: Vec<Option<Broken>>,
    frame: Frame,
    rect: Option<Rect>,
    margins: (i32, i32),
    zoom: (i32, i32),
    wrap: bool,
    wrap_at: Option<i32>,
    /// Was zuletzt gemessen wurde, für EM_DISPLAYBAND
    last: Option<(u64, Range<usize>, Rect)>,
}
impl Drop for Paper {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            for face in self.faces.values() {
                DeleteObject(face.font);
            }
        }
    }
}
impl Control {
    /// Tauscht den Umbruch am Bildschirm gegen den fürs Papier und zurück.
    fn trade(&mut self, paper: &mut Paper) {
        swap(&mut self.dc, &mut paper.dc);
        swap(&mut self.faces, &mut paper.faces);
        swap(&mut self.document.broken, &mut paper.broken);
        swap(&mut self.frame, &mut paper.frame);
        swap(&mut self.rect, &mut paper.rect);
        swap(&mut self.margins, &mut paper.margins);
        swap(&mut self.zoom, &mut paper.zoom);
        swap(&mut self.wrap, &mut paper.wrap);
        swap(&mut self.wrap_at, &mut paper.wrap_at);
    }
    unsafe fn on_paper<R>(&mut self, dpi: i32, width: i32, target: u64, work: impl FnOnce(&mut Control) -> R) -> R {
        let key = (dpi, width, self.document.version);
        let mut paper = self.paper.take().filter(|paper| paper.key == key).unwrap_or_else(|| Paper {
            key, dc: CreateCompatibleDC(target), faces: BTreeMap::new(), broken: Vec::new(), frame: Frame::default(),
            rect: Some(Rect::sized(0, 0, width, 1)), margins: (0, 0), zoom: (dpi, 96), wrap: true, wrap_at: None, last: None,
        });
        let new = paper.broken.is_empty();
        if new {
            paper.broken.resize_with(self.document.broken.len(), || None);
        }
        self.trade(&mut paper);
        if new {
            self.arrange();
        }
        let result = work(self);
        self.trade(&mut paper);
        self.paper = Some(paper);
        result
    }
    /// Liefert die Stelle, an der die nächste Seite beginnt. `order.area` endet danach da, wo der Text endet.
    pub unsafe fn format_range(&mut self, order: &mut Order, draw: bool) -> usize {
        let range = self.range(order.range);
        let target = if order.target != 0 { order.target } else { order.dc };
        let dpi = match GetDeviceCaps(client::sign(target), 90) { found if found > 0 => found, _ => 96 };
        let real = |twips: i32| (i64::from(twips) * i64::from(dpi) / 1440).clamp(-(1 << 24), 1 << 24) as i32;
        let area = Rect::new(real(order.area.left), real(order.area.top), real(order.area.right), real(order.area.bottom));
        if area.is_empty() || range.is_empty() {
            return range.end;
        }
        let (next, bottom) = self.on_paper(dpi, area.width(), client::sign(target), |control| control.page(draw.then_some(client::sign(order.dc)), &area, &range));
        order.area.bottom = (i64::from(bottom) * 1440 / i64::from(dpi)) as i32;
        if let Some(paper) = &mut self.paper {
            paper.last = Some((client::sign(order.dc), range.start..next, area));
        }
        next
    }
    /// Zeichnet einen Teil der zuletzt gemessenen Seite.
    pub unsafe fn display_band(&mut self, band: &Rect) -> Option<(u64, Rect)> {
        let Some((key, (dc, range, area))) = self.paper.as_ref().and_then(|paper| Some((paper.key, paper.last.clone()?))) else { return None };
        if key.2 != self.document.version {
            return None;
        }
        let real = |twips: i32| (i64::from(twips) * i64::from(key.0) / 1440).clamp(-(1 << 24), 1 << 24) as i32;
        let level = SaveDC(dc);
        let clip = Rect::new(real(band.left), real(band.top), real(band.right), real(band.bottom));
        IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
        self.on_paper(key.0, key.1, dc, |control| control.page(Some(dc), &area, &range));
        RestoreDC(dc, level);
        Some((dc, clip))
    }
}
