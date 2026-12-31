// SPDX-License-Identifier: GPL-2.0-or-later
//! Auflösung: Mit einer Grafikkarte, die wir ansprechen können, wechselt sie im Betrieb. Sonst bleibt es bei der, die die
//! Firmware eingestellt hat.
use super::{screens::Sizes, *};
use crate::virtio::gpu::MOST_SCREENS;
use crate::{println, scheduler::NORMAL, virtio::gpu};
use nt::window::{mode_other, MODE_BRIEF, MODE_FOLLOW, MODE_KEEP, MODE_OUTPUT, MODE_PLACE, MODE_SCALE, MODE_SESSION, MODE_TEST, MODE_TOUCHED, MODE_WORDS};

/// Kleiner wird es nicht, sonst passen Taskleiste und Fenster nicht mehr. Der Bildschirm streckt das Bild dann selbst.
pub const LEAST: (i32, i32) = (800, 600);
/// So lange muss Ruhe sein, bevor es sich nach dem Bildschirm richtet. Wer ein VM-Fenster zieht, meldet ständig neue Größen.
const CALM: u64 = 250 * MILLISECOND;
/// Gewünschte Auflösung. Ohne Wunsch gilt die von Haus aus.
#[derive(Clone, Copy)]
struct Wish {
    /// Vom Benutzer je Ausgang, `FOLLOW` = immer nach dem Bildschirm
    kept: [Option<(i32, i32)>; MOST_SCREENS],
    /// Von einem Programm, bis zum Abmelden
    session: Option<(i32, i32)>,
    /// Von einem Programm für einen Ausgang, nur solange es läuft
    brief: Option<(u32, usize, (i32, i32))>,
    /// Was davor galt, solange `set` es noch ausprobiert
    before: Option<(u32, usize, (i32, i32))>,
}
const FOLLOW: (i32, i32) = (MODE_FOLLOW as i32, MODE_FOLLOW as i32);
static WISH: Mutex<Wish> = Mutex::new(Wish { kept: [None; MOST_SCREENS], session: None, brief: None, before: None });
/// Was die Bildschirme am liebsten haben
static BEST: Mutex<Option<Sizes>> = Mutex::new(None);
/// Die von Haus aus: womit das Startprogramm begonnen hat. Zieht jemand das Fenster der VM größer, bleibt sie, wie sie ist.
static FIRST: Mutex<Option<(i32, i32)>> = Mutex::new(None);
/// Die eigenen Bilder gibt es noch nicht in der neuen Größe.
static STRETCHED: AtomicBool = AtomicBool::new(false);
/// Sie entstehen gerade.
static RENEWING: AtomicBool = AtomicBool::new(false);
/// Nur einer wechselt.
static TURN: Mutex<()> = Mutex::new(());
/// Punkte je Zoll bei der Auflösung, die der Bildschirm am liebsten hat, 0 = unbekannt
static DENSITY: AtomicU32 = AtomicU32::new(0);

fn preferred() -> Option<Sizes> {
    let gpu = gpu::active()?;
    crate::inspect::screens(gpu.describe());
    let sizes = gpu.preferred()?;
    let best = Some(sizes.map(|(width, height)| if width == 0 { (0, 0) } else { (width.max(LEAST.0), height.max(LEAST.1)) }));
    *BEST.lock() = best;
    best
}
/// Sucht eine Karte. Ohne Bildspeicher von der Firmware gibt es sonst gar kein Bild.
pub fn find(screen: Option<Framebuffer>) -> Option<Framebuffer> {
    let found = gpu::init().is_some();
    println!("Grafikkarte: {}", if found { "bereit, VirtIO" } else { "Bildspeicher der Firmware" });
    DENSITY.store(screen.map_or(0, |screen| screen.dpi), Relaxed);
    *FIRST.lock() = screen.map(|screen| ((screen.width as i32).max(LEAST.0), (screen.height as i32).max(LEAST.1)));
    screen.or_else(|| preferred().map(|[(width, height), ..]| Framebuffer { base: 0, width: width as u32, height: height as u32, stride: width as u32, bgr: 1, dpi: 0 }))
}
/// Übernimmt den Bildschirm und richtet sich danach nach ihm.
pub fn start() {
    let Some(card) = gpu::active() else { return };
    if card.is_3d() {
        let skills: Vec<_> = card.skills().iter().map(|skill| alloc::format!("{} {}", skill.name(), skill.version)).collect();
        println!("Grafikkarte: 3D mit {}", if skills.is_empty() { "nichts Bekanntem".into() } else { skills.join(", ") });
    }
    if let Err(status) = follow() {
        println!("Grafikkarte: {}", status.text());
    }
    STRETCHED.store(false, Relaxed);
    scheduler::spawn("Bildschirm", NORMAL, || loop {
        gpu::CHANGED.wait(scheduler::FOREVER);
        while gpu::CHANGED.wait(time::now() + CALM) {}
        preferred();
        // Scheitert es, bleibt das alte Bild.
        let _ = follow();
        if STRETCHED.swap(false, Relaxed) {
            #[cfg(not(feature = "selftest"))]
            {
                RENEWING.store(true, Relaxed);
                crate::shell::apply_settings();
                RENEWING.store(false, Relaxed);
            }
        }
    });
}
fn follow() -> Result<(), Status> {
    let _turn = TURN.lock();
    let wish = *WISH.lock();
    let (best, first) = (*BEST.lock(), *FIRST.lock());
    let now = DESKTOP.lock().as_ref().map(|desktop| real_size(&desktop.screen)).ok_or(Status::NOT_SUPPORTED)?;
    let mut sizes = best.unwrap_or_default();
    let own = best.map(|best| best[0]);
    let chosen = match wish.kept[0] {
        Some(FOLLOW) => own,
        kept => kept.or(first).or(own),
    };
    let brief = |output: usize| wish.brief.filter(|brief| brief.1 == output).map(|brief| brief.2);
    sizes[0] = brief(0).or(wish.session).or(chosen).unwrap_or(now);
    for (output, size) in sizes.iter_mut().enumerate().skip(1).filter(|(_, size)| size.0 != 0) {
        *size = brief(output).or(wish.kept[output]).unwrap_or(*size);
    }
    match switch(sizes) {
        // Lieber nur der erste als gar nichts
        Err(Status::NO_MEMORY) if sizes[1..].iter().any(|size| size.0 != 0) => {
            sizes[1..].fill((0, 0));
            switch(sizes)
        }
        done => done,
    }
}
/// Siehe `NyuQueryMode`.
pub fn state() -> Result<[u32; MODE_WORDS], Status> {
    let (now, places, touched) = DESKTOP.lock().as_ref().map(|desktop| (real_size(&desktop.screen), desktop.places, desktop.last_touch())).ok_or(Status::NOT_SUPPORTED)?;
    let best = FIRST.lock().or_else(|| BEST.lock().map(|best| best[0])).unwrap_or(now);
    let kept = WISH.lock().kept.map(|kept| kept.unwrap_or((0, 0)));
    let others = BEST.lock().unwrap_or_default();
    let mut state = [0; MODE_WORDS];
    state[MODE_TOUCHED] = (touched / crate::time::SECOND) as u32;
    state[..7].copy_from_slice(&[now.0 as u32, now.1 as u32, best.0 as u32, best.1 as u32, gpu::active().is_some().into(), kept[0].0 as u32, kept[0].1 as u32]);
    for output in 1..MOST_SCREENS {
        let (best, kept) = (others[output], kept[output]);
        state[mode_other(output)..][..5].copy_from_slice(&[best.0 as u32, best.1 as u32, kept.0 as u32, kept.1 as u32, places[output]]);
    }
    Ok(state)
}
/// Siehe `NyuSetMode`.
pub fn set(process: u32, width: u32, height: u32, kind: u32) -> Result<(), Status> {
    let (kind, output) = (kind & (1 << MODE_OUTPUT) - 1, (kind >> MODE_OUTPUT) as usize);
    // Was es selbst ausprobiert, nimmt ein Programm auch zurück, wenn der Benutzer inzwischen woanders ist.
    let back = kind == MODE_BRIEF && (width, height) == (0, 0) && WISH.lock().brief.is_some_and(|brief| (brief.0, brief.1) == (process, output));
    if kind != MODE_TEST && !back && !may_change(process) {
        return Err(Status::ACCESS_DENIED);
    }
    if kind == MODE_PLACE && output == 0 {
        return place(width, height as usize);
    }
    if kind == MODE_SCALE && output == 0 {
        return enlarge(width, height as usize);
    }
    let size = match (width, height) {
        (0, 0) => None,
        (MODE_FOLLOW, MODE_FOLLOW) if kind == MODE_KEEP && output == 0 => Some(FOLLOW),
        _ if width.max(height) <= gpu::MOST_SIDE && width >= LEAST.0 as u32 && height >= LEAST.1 as u32 => Some((width as i32, height as i32)),
        _ => return Err(Status::INVALID_PARAMETER),
    };
    if !matches!(kind, MODE_KEEP | MODE_BRIEF | MODE_SESSION | MODE_TEST) || output >= MOST_SCREENS || output > 0 && kind == MODE_SESSION {
        return Err(Status::INVALID_PARAMETER);
    }
    let now = state()?;
    if gpu::active().is_none() {
        // Was schon gilt, darf man sich wünschen.
        return if size.is_none_or(|size| output == 0 && (size.0 as u32, size.1 as u32) == (now[0], now[1])) { Ok(()) } else { Err(Status::NOT_SUPPORTED) };
    }
    if kind == MODE_TEST {
        return Ok(());
    }
    // Nur einer probiert etwas aus.
    static TRYING: Mutex<()> = Mutex::new(());
    let _trying = TRYING.lock();
    let old = {
        let mut wish = WISH.lock();
        let old = *wish;
        wish.before = old.brief;
        match kind {
            MODE_KEEP => {
                wish.kept[output] = size;
                // Nach einem Wechsel holt `apply_settings` nur die Bilder neu. Was gerade ausprobiert wird, bleibt dabei.
                if !RENEWING.load(Relaxed) {
                    wish.brief = None;
                    if output == 0 {
                        wish.session = None;
                    }
                }
            }
            MODE_BRIEF => wish.brief = size.map(|size| (process, output, size)),
            _ => (wish.session, wish.brief) = (size, None),
        }
        old
    };
    let done = follow();
    {
        let mut wish = WISH.lock();
        let before = wish.before.take(); // `None`, wenn das Programm inzwischen zu Ende ist
        if done.is_err() {
            (wish.kept, wish.session, wish.brief) = (old.kept, old.session, before);
        }
    }
    // Beim Anmelden kommen die Bilder ohnehin gleich danach.
    if STARTING.load(Relaxed) {
        STRETCHED.store(false, Relaxed);
        return done;
    }
    if STRETCHED.load(Relaxed) {
        gpu::CHANGED.signal();
    }
    if kind == MODE_KEEP && done.is_ok() {
        start::remember();
    }
    done
}
/// Legt einen weiteren Bildschirm an eine andere Stelle, siehe `MODE_PLACE`. Das gilt auch, wenn er gerade nicht angeschlossen ist.
fn place(place: u32, output: usize) -> Result<(), Status> {
    // Neben sich selbst kann er nicht liegen.
    if !(1..MOST_SCREENS).contains(&output) || grafik::arrange::Wish::read(place).is_none_or(|wish| wish.at == output) {
        return Err(Status::INVALID_PARAMETER);
    }
    if gpu::active().is_none() {
        return Err(Status::NOT_SUPPORTED);
    }
    let _turn = TURN.lock();
    {
        let mut desktop = DESKTOP.lock();
        let desktop = desktop.as_mut().ok_or(Status::NOT_SUPPORTED)?;
        desktop.put_at(output, place)?;
    }
    CHANGED.signal();
    if !STARTING.load(Relaxed) {
        start::remember();
    }
    Ok(())
}
/// Siehe `MODE_SCALE`. Das gilt auch, wenn der Bildschirm gerade nicht angeschlossen ist.
fn enlarge(percent: u32, output: usize) -> Result<(), Status> {
    if output >= MOST_SCREENS || percent != 0 && !(100..=300).contains(&percent) {
        return Err(Status::INVALID_PARAMETER);
    }
    let _turn = TURN.lock();
    let done = DESKTOP.lock().as_mut().ok_or(Status::NOT_SUPPORTED)?.enlarge(output, percent as i32);
    CHANGED.signal();
    done
}
/// Dieses Programm läuft nicht mehr. Hatte es die Auflösung nur für sich geändert, gilt wieder die alte.
pub fn ended(process: u32) {
    let mut wish = WISH.lock();
    if wish.before.is_some_and(|before| before.0 == process) {
        wish.before = None;
    }
    if wish.brief.is_some_and(|brief| brief.0 == process) {
        wish.brief = None;
        gpu::CHANGED.signal();
    }
}

/// Wechselt. Scheitert es, bleibt alles, wie es ist.
fn switch(sizes: Sizes) -> Result<(), Status> {
    let gpu = gpu::active().ok_or(Status::NOT_SUPPORTED)?;
    let (mut screen, scale, own, now) = DESKTOP.lock().as_ref().map(|desktop| (desktop.screen, desktop.scale, desktop.on_card, desktop.sizes())).ok_or(Status::NOT_SUPPORTED)?;
    let size = sizes[0];
    let grows = now != sizes;
    if own && !grows {
        return Ok(());
    }
    let mut images = Vec::new();
    for (output, &size) in sizes.iter().enumerate().filter(|&(output, &size)| size.0 != 0 && (!own || size != now[output])) {
        match gpu.prepare(size.0, size.1) {
            Ok(image) => images.push((output, image)),
            Err(status) => {
                images.into_iter().for_each(|(_, image)| gpu.release(image));
                return Err(status);
            }
        }
    }
    let chosen = scale.percent() != recommended(&screen);
    let density = DENSITY.load(Relaxed);
    let best = BEST.lock().map_or(size.0, |best| best[0].0);
    (screen.width, screen.height, screen.dpi) = (size.0 as u32, size.1 as u32, (u64::from(density) * size.0 as u64 / best as u64) as u32);
    // Eine selbst gewählte Größe bleibt, solange sie passt.
    let scale = if chosen && scale.fits(size) { scale } else { Scale::new(recommended(&screen)) };
    let gone = |output: &usize| now[*output].0 != 0 && sizes[*output].0 == 0;
    let (result, old): (_, Vec<_>) = {
        let mut desktop = DESKTOP.lock();
        let desktop = desktop.as_mut().ok_or(Status::NOT_SUPPORTED)?;
        match if grows { desktop.resize(screen, scale, &sizes) } else { Ok(()) } {
            Ok(()) => {
                desktop.on_card = true;
                desktop.damage(desktop.all());
                let old = images.into_iter().filter_map(|(output, image)| gpu.adopt(output, image)).collect::<Vec<_>>();
                (Ok(()), old.into_iter().chain((0..sizes.len()).filter(gone).filter_map(|output| gpu.abandon(output))).collect())
            }
            Err(status) => (Err(status), images.into_iter().map(|(_, image)| image).collect()),
        }
    };
    CHANGED.signal();
    if result.is_ok() {
        (0..sizes.len()).filter(gone).for_each(|output| {
            gpu.darken(output);
        });
    }
    old.into_iter().for_each(|image| gpu.release(image));
    if grows && result.is_ok() {
        STRETCHED.store(true, Relaxed);
    }
    result
}

impl Desktop {
    /// Reicht der Speicher nicht, bleibt es, wo es ist.
    pub fn put_at(&mut self, output: usize, place: u32) -> Result<(), Status> {
        let old = core::mem::replace(&mut self.places[output], place);
        if old == place || self.others.iter().all(|other| other.output != output) {
            return Ok(());
        }
        let done = self.rearrange(self.scale, &self.sizes());
        if done.is_err() {
            self.places[output] = old;
            return done;
        }
        self.fit_screens();
        self.damage(self.all());
        Ok(())
    }
    /// So groß erscheint auf diesem Bildschirm alles, in Prozent, auch zwischen den Stufen. 0 = wie auf dem Hauptbildschirm.
    pub fn enlarge(&mut self, output: usize, percent: i32) -> Result<(), Status> {
        if output == 0 {
            let scale = Scale::new(if percent == 0 { recommended(&self.screen) } else { percent }).limited(real_size(&self.screen));
            return if scale == self.scale { Ok(()) } else { self.rescale(scale) };
        }
        let old = core::mem::replace(&mut self.percents[output], percent);
        let scales = screens::scales(self.scale, &self.sizes(), &self.percents);
        if (1..self.count_screens()).all(|at| self.scale_on(at) == scales[self.others[at - 1].output]) {
            return Ok(());
        }
        let done = self.rescale(self.scale);
        if done.is_err() {
            self.percents[output] = old;
        }
        done
    }
    /// Stellt alles auf einen anderen Bildschirm um. Reicht der Speicher nicht, bleibt alles, wie es ist.
    fn resize(&mut self, screen: Framebuffer, scale: Scale, sizes: &Sizes) -> Result<(), Status> {
        let (width, height) = real_size(&screen);
        let empty = || Surface::new(width, height, 0).ok_or(Status::NO_MEMORY);
        // Eigene Bilder kommen gleich noch einmal in der richtigen Größe, bis dahin wird gestreckt.
        let stretched = |old: &Option<Surface>| old.as_ref().map(|old| empty().map(|mut new| {
            paint::stretch(old, &mut new);
            new
        })).transpose();
        let picture = stretched(&self.lock_picture)?;
        let evening = if self.own_wallpaper { stretched(&self.evening)? } else { None };
        let wallpaper = if self.own_wallpaper {
            stretched(&self.wallpaper)?
        } else {
            let mut image = empty()?;
            grafik::wallpaper(&mut grafik::Canvas::new(&mut image), width, height, &grafik::RINGS[0]);
            Some(image)
        };
        let old = core::mem::replace(&mut self.screen, screen);
        if let Err(status) = self.rearrange(scale, sizes) {
            self.screen = old;
            return Err(status);
        }
        (self.wallpaper, self.evening, self.lock_picture) = (wallpaper, evening, picture);
        self.fit_screens();
        Ok(())
    }
}
