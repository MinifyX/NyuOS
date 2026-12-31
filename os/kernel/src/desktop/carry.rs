// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien, die der Benutzer mit der Maus von einem Programm zu einem anderen zieht.
//!
//! Kein Programm kann einem anderen von sich aus etwas unterschieben: Eine Liste nimmt der Kernel nur an, nachdem die
//! linke Taste in einem Fenster des Absenders hinunterging und über dem Empfänger losgelassen wurde, und dann genau
//! einmal. Wohin sie geht, entscheidet die Maus. Übergeben werden nur Namen, öffnen muss der Empfänger die Dateien
//! mit seinen eigenen Rechten.
use super::{letter::{Answer, Letter}, *};
use nt::window::{DROP_OWN, DROP_REFUSES, DROP_TAKES};

/// So lange darf der Absender brauchen, etwa um eine Datei erst auszupacken.
const LASTS: u64 = 30 * time::SECOND;

pub(super) struct Dropped {
    from: u32,
    window: u32,
    place: (i32, i32),
    at: u64,
}
/// Was sichtbar am Zeiger hängt, solange gezogen wird
pub(super) struct Carried {
    /// Jeder Punkt mit eigener Deckkraft, gezeichnet für diese Größe
    image: Surface,
    scale: Scale,
    /// Ecke ab dem Zeiger, in echten Punkten
    corner: (i32, i32),
}
/// Größer darf es nicht sein, in den Punkten der Programme.
const LARGEST: i32 = 480;

impl Desktop {
    /// In echten Punkten des Bildschirms, der gerade dran ist
    pub(super) fn carried_area(&self) -> Option<Rect> {
        let Carried { image, scale, corner } = self.carried.as_ref()?;
        let here = |length: i32| length * self.scale.percent() / scale.percent();
        let size = image.bounds();
        Some(Rect::sized(self.scale.to(self.pointer.0) + here(corner.0), self.scale.to(self.pointer.1) + here(corner.1), here(size.right), here(size.bottom)))
    }
    pub(super) fn damage_carried(&mut self) {
        if let Some((scale, area)) = self.carried.as_ref().map(|carried| (carried.scale, carried.image.bounds().moved(carried.corner.0, carried.corner.1))) {
            self.damage_part(scale, self.pointer, &area, &self.all());
        }
    }
    /// Hängt dem Zeiger etwas an, das der Schreibtisch selbst gezeichnet hat.
    pub(super) fn hang(&mut self, image: Option<Surface>, scale: Scale, corner: (i32, i32)) {
        self.drop_carried();
        self.carried = image.map(|image| Carried { image, scale, corner });
        self.damage_carried();
    }
    pub(super) fn drop_carried(&mut self) {
        self.damage_carried();
        self.carried = None;
    }
    pub(super) fn carried_into(&self, canvas: &mut grafik::Canvas) {
        let (Some(area), Some(carried)) = (self.carried_area(), &self.carried) else { return };
        if carried.scale != self.scale {
            let mut line = Vec::new();
            return canvas.real().rows(&area, |y, first, row| {
                line.resize(row.len(), 0);
                carried.image.read_as((carried.scale, self.scale), y - area.top, first - area.left, &mut line, true);
                row.iter_mut().zip(&line).for_each(|(pixel, &over)| *pixel = paint::lay(*pixel, over, 255));
            });
        }
        canvas.real().rows(&area, |y, first, row| {
            let from = &carried.image.read(y - area.top)[(first - area.left) as usize..];
            row.iter_mut().zip(from).for_each(|(pixel, &over)| *pixel = paint::lay(*pixel, over, 255));
        });
    }
    /// Nur wer die Maus mit gedrückter linker Taste festhält, darf etwas daran hängen.
    fn may_carry(&self, id: u32) -> Result<(), Status> {
        if self.capture == id && self.buttons & 1 != 0 && self.is_open() { Ok(()) } else { Err(Status::ACCESS_DENIED) }
    }
    /// Nimmt das Fenster Dateien von einem anderen Programm? Ein Programm ohne Administratorrechte gibt keinem mit ihnen etwas.
    fn takes(&self, id: u32, admin: bool) -> bool {
        self.find(id).is_some_and(|w| w.is_shown() && !w.has(DISABLED) && w.takes.is_some_and(|other| admin || !other))
    }
    /// Die linke Taste geht gerade hoch. Danach weiß der Kernel, woher und wohin gezogen wurde.
    pub(super) fn note_drop(&mut self) {
        let Hit::Window(window, Part::Client) = self.under else { return };
        self.dropped = self.process_of(self.capture).filter(|&from| self.process_of(window).is_some_and(|to| to != from))
            .map(|from| Dropped { from, window, place: self.pointer, at: time::now() });
    }
}
/// Darf dieses Fenster ein Bild dieser Größe an den Zeiger hängen?
pub fn may_carry(process: u32, id: u32, (width, height): (i32, i32)) -> Result<(), Status> {
    with_own(process, id, |desktop| {
        let most = desktop.window(id).map_or(Scale::ONE, |window| window.scale).size(LARGEST);
        if !(1..=most).contains(&width) || !(1..=most).contains(&height) {
            return Err(Status::INVALID_PARAMETER);
        }
        desktop.may_carry(id)
    })
}
/// Hängt es an, ohne `image` ist es wieder weg. Beim Loslassen verschwindet es von selbst.
pub fn set_carried(process: u32, id: u32, image: Option<Surface>, corner: (i32, i32)) -> Result<(), Status> {
    with_own(process, id, |desktop| {
        desktop.may_carry(id)?;
        desktop.drop_carried();
        let scale = desktop.window(id).ok_or(Status::INVALID_HANDLE)?.scale;
        let near = |at: i32| at.clamp(-4096, 4096);
        desktop.carried = image.map(|image| Carried { image, scale, corner: (near(corner.0), near(corner.1)) });
        desktop.damage_carried();
        Ok(())
    })
}
/// Ein Fenster nimmt Dateien oder nimmt sie nicht mehr. `admin`: Sein Programm hat Administratorrechte.
pub fn accept_files(process: u32, id: u32, on: bool, admin: bool) -> Result<(), Status> {
    with_own(process, id, |desktop| {
        desktop.window(id).ok_or(Status::INVALID_HANDLE)?.takes = on.then_some(admin);
        Ok(())
    })
}
/// Worüber die Maus steht. Das erfährt nur, wer sie gerade festhält.
pub fn over_files(process: u32, admin: bool) -> Result<u32, Status> {
    let desktop = DESKTOP.lock();
    let desktop = desktop.as_ref().filter(|d| d.capture != 0 && d.process_of(d.capture) == Some(process)).ok_or(Status::ACCESS_DENIED)?;
    Ok(match desktop.under {
        Hit::Window(id, _) if desktop.process_of(id) == Some(process) => DROP_OWN,
        Hit::Window(id, Part::Client) if desktop.takes(id, admin) => DROP_TAKES,
        _ => DROP_REFUSES,
    })
}
/// Schickt die Liste dorthin, wo losgelassen wurde, und holt das Fenster nach vorn.
pub fn give_files(process: u32, admin: bool, allowed: u32, data: Data) -> Result<Arc<Reply>, Status> {
    with(|desktop| {
        let Some(Dropped { window, place, .. }) = desktop.dropped.take_if(|d| d.from == process).filter(|d| time::now() - d.at < LASTS) else {
            return Err(Status::ACCESS_DENIED);
        };
        if !desktop.takes(window, admin) {
            return Err(Status::ACCESS_DENIED);
        }
        let reply = Arc::new(Reply::new());
        let values = [u64::from(place.0 as u32) | u64::from(place.1 as u32) << 32, allowed.into()];
        let owner = desktop.find(window).and_then(|w| w.owner.as_ref()).ok_or(Status::ACCESS_DENIED)?;
        owner.queue.deliver(Letter { window, values, data, kind: nt::window::LETTER_FILES, answer: Arc::new(Answer::new(&reply)) })?;
        desktop.activate(window);
        Ok(reply)
    }).unwrap_or(Err(Status::ACCESS_DENIED))
}
