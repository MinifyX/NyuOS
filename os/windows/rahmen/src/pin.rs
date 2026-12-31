// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder, die vor allen Fenstern angeheftet bleiben, bis man sie schließt. Wie sie aussehen, bestimmt das Programm.
use crate::{float::{Event, Float}, is_dark, Host};
use alloc::vec::Vec;
use grafik::{Point, Rect, Scale, Surface};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn SystemParametersInfoW(what: u32, number: u32, target: *mut Rect, flags: u32) -> i32;
    fn GetCursorPos(point: *mut Point) -> i32;
}
/// Ein gezeichnetes Bild: Größe, Punkte und wo sein Knopf zum Schließen liegt
pub type Drawn = ((i32, i32), Vec<u32>, Rect);
struct Pin {
    float: Float,
    image: Surface,
    /// 0: Maus ist weg, 1: darüber, 2: auf dem Knopf
    hot: u8,
    shown: Option<u8>,
    close: Rect,
    /// Wo die Maus beim Drücken war und wo das Bild
    grip: Option<(Point, (i32, i32))>,
}
#[derive(Default)]
pub struct Pins(Vec<Pin>);
impl Pins {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// `fit` verkleinert das Bild passend zur Feinheit des Bildschirms, `room` ist der Platz für den Schatten daneben.
    pub unsafe fn add(&mut self, host: Host, room: i32, fit: impl FnOnce(Scale) -> Option<Surface>) {
        let Some(mut float) = Float::new(host, 0, false) else { return };
        let scale = float.scale();
        let Some(image) = fit(scale) else { return };
        let mut area = Rect::default();
        SystemParametersInfoW(0x30, 0, &mut area, 0);
        // Jedes weitere liegt etwas versetzt, sonst sähe man nur das letzte.
        let by = 36 * (self.0.len() as i32 % 8);
        let extent = float.extent((image.bounds().width() + 2 * scale.size(room), image.bounds().height()));
        float.place = Rect::sized(area.right - extent.0 - 20 - by, area.top + 20 + by, 0, 0);
        self.0.push(Pin { float, image, hot: 0, shown: None, close: Rect::default(), grip: None });
    }
    /// Gehört hinter jede Nachricht.
    pub unsafe fn tend(&mut self, draw: impl Fn(Scale, &Surface, u8) -> Option<Drawn>) {
        self.0.retain_mut(|pin| {
            let corner = (pin.float.place.left, pin.float.place.top);
            for event in pin.float.events() {
                let mut mouse = Point { x: 0, y: 0 };
                GetCursorPos(&mut mouse);
                match event {
                    Event::Moved(x, y) => {
                        pin.hot = 1 + u8::from(pin.close.contains(x, y));
                        if let Some((from, corner)) = pin.grip {
                            pin.float.move_to((corner.0 + mouse.x - from.x, corner.1 + mouse.y - from.y));
                        }
                    }
                    Event::Left => pin.hot = 0,
                    Event::Pressed(x, y) => if !pin.close.contains(x, y) {
                        pin.grip = Some((mouse, corner));
                    },
                    Event::Released(x, y) => if pin.grip.take().is_none() && pin.close.contains(x, y) {
                        return false;
                    },
                }
            }
            if pin.shown != Some(pin.hot) {
                pin.shown = Some(pin.hot);
                is_dark();
                if let Some((size, pixels, close)) = draw(pin.float.scale(), &pin.image, pin.hot) {
                    pin.close = close;
                    pin.float.show((pin.float.place.left, pin.float.place.top), size, &pixels);
                }
            }
            true
        });
    }
}
