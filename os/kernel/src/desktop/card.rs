// SPDX-License-Identifier: GPL-2.0-or-later
//! Setzt Hintergrund, Fenster und Schatten auf der Grafikkarte zusammen, sofern sie 3D kann und es eingeschaltet ist, siehe `WANTED`.
//!
//! Jedes Fenster liegt dafür als eigene Fläche auf der Karte, samt Rahmen und runden Ecken. Bewegt es sich nur, muss niemand seinen Inhalt
//! noch einmal anfassen. Leiste, Menüs und der Mauszeiger entstehen weiter auf dem Prozessor, und nur diese Stellen wandern zur Karte.
//! Gerechnet wird dort mit ganzen Zahlen und denselben Formeln wie in `paint`, deshalb ist jeder Punkt gleich.
//!
//! `Desktop::image` ist an diesen Stellen veraltet. Das macht nichts: Der Prozessor zeichnet jeden Teil immer von Grund auf.
use super::{paint::{BLUR, DROP, SHADE}, *};
use crate::virtio::gpu::{self, three::{Context, Fence}, virgl::{Stage, Stream, CORNERS}, Gpu, Image, CLEAR, MOST_SCREENS};
use alloc::{boxed::Box, format};
use core::fmt::Write;
use grafik::{Canvas, TextCache};

/// Ab Werk aus: In der VM dieses PCs ist der Prozessor schneller, siehe `docs/Kernel-Grafikkarte.md`.
pub static WANTED: AtomicBool = AtomicBool::new(false);
/// So viele Bilder kamen von der Karte.
pub static DRAWN: AtomicU32 = AtomicU32::new(0);

/// Fenster übereinander, die ein Aufruf zusammensetzt. Sind es irgendwo mehr, zeichnet dort der Prozessor.
const MOST_LAYERS: usize = 8;
/// Werte je Fenster für den Schattierer, in Vierergruppen
const VALUES: usize = 3;
/// Mehr Teile je Bild lohnen sich nicht.
const MOST_PARTS: usize = 24;
/// Feste Nummern auf der Karte, danach kommen die der Flächen.
const STATE: u32 = 1;
const VERTEX: u32 = STATE + Stream::STATE;
const FRAGMENT: u32 = VERTEX + 1;
const FIRST: u32 = FRAGMENT + MOST_LAYERS as u32 + 1;

/// Ein Fenster als Fläche, in echten Punkten ab seiner Ecke oben links
struct Sheet {
    window: u32,
    image: Image,
    view: u32,
    /// Hier zeigt die Karte noch etwas Altes.
    dirty: Rect,
}
struct View {
    output: usize,
    /// Nummern des Bilds, das zu sehen ist: beim Treiber und als Ziel zum Zeichnen
    shown: u32,
    surface: u32,
    size: (i32, i32),
    /// Der Hintergrund mit den Symbolen darauf
    ground: Image,
    view: u32,
    dirty: Rect,
}
pub struct Card {
    gpu: &'static Gpu,
    context: Context,
    next: u32,
    views: Vec<View>,
    sheets: Vec<Sheet>,
    /// Das vorletzte Bild. Mehr als zwei sind nie unterwegs, sonst hinkte die Maus hinterher.
    fences: [Option<Fence>; 2],
}

/// Schattierer für `layers` Fenster über dem Hintergrund. `SAMP[0]` ist er, danach kommen die Fenster von hinten nach vorn.
fn fragment(layers: usize) -> String {
    let mut text = String::from("FRAG\nDCL IN[0], GENERIC[0], PERSPECTIVE\nDCL OUT[0], COLOR\n");
    (0..=layers).for_each(|at| { let _ = write!(text, "DCL SAMP[{at}]\nDCL SVIEW[{at}], 2D, FLOAT\n"); });
    if layers > 0 {
        let _ = writeln!(text, "DCL CONST[0..{}]", layers * VALUES - 1);
    }
    let [red, green, blue] = [16, 8, 0].map(|shift| SHADE >> shift & 255);
    let _ = write!(text, "DCL TEMP[0..7]
IMM[0] FLT32 {{ 255.0, 0.5, 0.00392156862745098, 1.0 }}
IMM[1] UINT32 {{ 255, 127, 0, 2 }}
IMM[2] UINT32 {{ {red}, {green}, {blue}, 0 }}
IMM[3] INT32 {{ 1, -1, 1, -1 }}
IMM[4] INT32 {{ 0, 255, -255, 3 }}
");
    let mut lines = 0;
    let mut step = |line: &str| {
        let _ = writeln!(text, "  {lines}: {line}");
        lines += 1;
    };
    // TEMP[0] = Stelle, TEMP[1] = Farbe bis hierhin
    step("F2I TEMP[0].xy, IN[0].xyyy");
    step("MOV TEMP[0].zw, IMM[1].zzzz");
    step("TXF TEMP[1], TEMP[0], SAMP[0], 2D");
    step("MAD TEMP[1], TEMP[1], IMM[0].xxxx, IMM[0].yyyy");
    step("F2U TEMP[1], TEMP[1]");
    for layer in 0..layers {
        // Ecken des Fensters, dann links, rechts, oben, unten für den Schatten, dann seine Stärke, die Weite des Verlaufs und deren dritte Potenz
        let [frame, cast, look] = [0, 1, 2].map(|at| layer * VALUES + at);
        // Der weiche Verlauf in allen vier Richtungen zugleich, wie `paint::soft`
        step(&format!("UMAD TEMP[2], TEMP[0].xxyy, IMM[3], CONST[{cast}]"));
        step("IMAX TEMP[2], TEMP[2], IMM[4].xxxx");
        step(&format!("IMIN TEMP[2], TEMP[2], CONST[{look}].yyyy"));
        step(&format!("UMAD TEMP[3], TEMP[2], IMM[3].yyyy, CONST[{look}].wwww"));
        step("UMAD TEMP[3], TEMP[2], IMM[3].yyyy, TEMP[3]");
        step("UMUL TEMP[2], TEMP[2], TEMP[2]");
        step("UMUL TEMP[2], TEMP[2], TEMP[3]");
        step("UMUL TEMP[2], TEMP[2], IMM[1].xxxx");
        step(&format!("UDIV TEMP[2], TEMP[2], CONST[{look}].zzzz"));
        step("UADD TEMP[2].xy, TEMP[2].xzzz, TEMP[2].ywww");
        step("UADD TEMP[2].xy, TEMP[2].xyyy, IMM[4].zzzz");
        step("IMAX TEMP[2].xy, TEMP[2].xyyy, IMM[4].xxxx");
        step("UMUL TEMP[2].x, TEMP[2].xxxx, TEMP[2].yyyy");
        step("UDIV TEMP[2].x, TEMP[2].xxxx, IMM[1].xxxx");
        step(&format!("UMUL TEMP[2].x, TEMP[2].xxxx, CONST[{look}].xxxx"));
        step("UDIV TEMP[2].x, TEMP[2].xxxx, IMM[1].xxxx");
        // Schatten daraufmischen, wie `grafik::mix`
        step("UMAD TEMP[2].y, TEMP[2].xxxx, IMM[3].yyyy, IMM[1].xxxx");
        step("UMAD TEMP[1].xyz, TEMP[1].xyzz, TEMP[2].yyyy, IMM[1].yyyy");
        step("UMAD TEMP[1].xyz, IMM[2].xyzz, TEMP[2].xxxx, TEMP[1].xyzz");
        step("UDIV TEMP[1].xyz, TEMP[1].xyzz, IMM[1].xxxx");
        // Das Fenster selbst. Außerhalb ist seine Deckkraft 0, gelesen wird dort irgendein Punkt darin.
        step(&format!("ISGE TEMP[4].xy, TEMP[0].xyyy, CONST[{frame}].xyyy"));
        step(&format!("ISLT TEMP[4].zw, TEMP[0].xxxy, CONST[{frame}].zzzw"));
        step("AND TEMP[4].xy, TEMP[4].xyyy, TEMP[4].zwww");
        step("AND TEMP[4].x, TEMP[4].xxxx, TEMP[4].yyyy");
        step(&format!("INEG TEMP[5].xy, CONST[{frame}].xyyy"));
        step("UADD TEMP[5].xy, TEMP[0].xyyy, TEMP[5].xyyy");
        step("AND TEMP[5].xy, TEMP[5].xyyy, TEMP[4].xxxx");
        step("MOV TEMP[5].zw, IMM[1].zzzz");
        step(&format!("TXF TEMP[6], TEMP[5], SAMP[{}], 2D", layer + 1));
        step("MAD TEMP[6], TEMP[6], IMM[0].xxxx, IMM[0].yyyy");
        step("F2U TEMP[6], TEMP[6]");
        step("AND TEMP[6].w, TEMP[6].wwww, TEMP[4].xxxx");
        step("UMAD TEMP[7].x, TEMP[6].wwww, IMM[3].yyyy, IMM[1].xxxx");
        step("UMAD TEMP[1].xyz, TEMP[1].xyzz, TEMP[7].xxxx, IMM[1].yyyy");
        step("UMAD TEMP[1].xyz, TEMP[6].xyzz, TEMP[6].wwww, TEMP[1].xyzz");
        step("UDIV TEMP[1].xyz, TEMP[1].xyzz, IMM[1].xxxx");
    }
    step("U2F TEMP[1], TEMP[1]");
    step("MUL TEMP[1], TEMP[1], IMM[0].zzzz");
    step("MOV TEMP[1].w, IMM[0].wwww");
    step("MOV OUT[0], TEMP[1]");
    step("END");
    text
}

impl Card {
    /// `None`, wenn die Karte kein 3D kann oder nicht will.
    pub fn new() -> Option<Self> {
        let gpu = gpu::active().filter(|gpu| gpu.is_3d())?;
        let limits = gpu.limits(&gpu.skills())?;
        if limits.language < 130 || !limits.reads || !limits.paints {
            return None;
        }
        let context = gpu.context("Schreibtisch").ok()?;
        let mut stream = Stream::default();
        stream.flat_state(STATE);
        stream.shader(VERTEX, Stage::Vertex, CORNERS);
        stream.use_shader(VERTEX, Stage::Vertex);
        let mut card = Card { gpu, context, next: FIRST, views: Vec::new(), sheets: Vec::new(), fences: [None; 2] };
        // Nicht alle auf einmal, sonst passt es nicht in einen Auftrag.
        for layers in 0..=MOST_LAYERS {
            stream.shader(FRAGMENT + layers as u32, Stage::Fragment, &fragment(layers));
            if layers % 3 == 2 {
                card.send(&core::mem::take(&mut stream))?;
            }
        }
        Some(card)
    }
    /// Schickt Befehle und sorgt dafür, dass höchstens zwei Aufträge unterwegs sind.
    fn send(&mut self, stream: &Stream) -> Option<()> {
        if let Some(fence) = self.fences[0].take() {
            self.gpu.wait_for(fence).ok()?;
        }
        let fence = self.gpu.submit(&self.context, stream).ok()?;
        self.fences = [self.fences[1], Some(fence)];
        Some(())
    }
    fn number(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }
    fn drop_sheets(&mut self, stream: &mut Stream, keep: impl Fn(&Sheet) -> bool) {
        let mut at = 0;
        while at < self.sheets.len() {
            if keep(&self.sheets[at]) {
                at += 1;
                continue;
            }
            let sheet = self.sheets.swap_remove(at);
            stream.destroy_view(sheet.view);
            self.retire(sheet.image);
        }
    }
    /// Die Karte behält eine Fläche von selbst, solange noch Befehle sie brauchen.
    fn retire(&self, image: Image) {
        self.gpu.part(&self.context, image.id());
        self.gpu.discard(image);
    }
}
impl Drop for Card {
    fn drop(&mut self) {
        for fence in self.fences.iter_mut().filter_map(Option::take) {
            let _ = self.gpu.wait_for(fence);
        }
        let views = core::mem::take(&mut self.views).into_iter().map(|view| view.ground);
        let sheets = core::mem::take(&mut self.sheets).into_iter().map(|sheet| sheet.image);
        views.chain(sheets).for_each(|image| self.retire(image));
        self.gpu.end(core::mem::replace(&mut self.context, Context::NONE));
    }
}

/// Was von `areas` übrig bleibt, wenn `hole` fehlt
fn without(areas: Vec<Rect>, hole: &Rect) -> Vec<Rect> {
    areas.into_iter().flat_map(|one| match one.meet(hole) {
        inner if inner.is_empty() => [one, Rect::default(), Rect::default(), Rect::default()],
        inner => glass::beside(&one, &inner),
    }).filter(|one| !one.is_empty()).collect()
}

impl Desktop {
    /// Etwas in diesem Teil sieht anders aus, also auch auf den Flächen der Karte. Aus `damage`
    pub fn spoil(&mut self, area: &Rect) {
        let Some(card) = &mut self.on_3d else { return };
        for sheet in &mut card.sheets {
            if let Some(window) = self.windows.iter().find(|w| w.id == sheet.window) {
                let part = area.meet(&window.frame);
                if !part.is_empty() {
                    let frame = window.scale.rect(&window.frame);
                    sheet.dirty = sheet.dirty.join(&window.scale.rect(&part).moved(-frame.left, -frame.top));
                }
            }
        }
        for (at, view) in card.views.iter_mut().enumerate() {
            let (scale, corner) = if at == 0 { (self.scale, (0, 0)) } else { self.others.get(at - 1).map_or((self.scale, (0, 0)), |other| (other.view.scale, other.corner)) };
            view.dirty = view.dirty.join(&scale.rect(area).moved(-corner.0, -corner.1).meet(&view.ground.bounds()));
        }
    }
    /// Ein Fenster hat sich nur bewegt. Zu zeichnen ist dasselbe wie bei `damage`, aber sein Inhalt bleibt.
    pub fn damage_place(&mut self, area: Rect) {
        let card = self.on_3d.take();
        self.damage(area);
        self.on_3d = card;
    }

    /// Kann die Karte gerade alles hinter Leiste und Zeiger zeichnen? Was sie nicht kennt, macht weiter der Prozessor, dann das ganze Bild.
    fn fits_card(&self) -> bool {
        let plain = |window: &&Window| window.is_opaque() && !window.flying && window.scale == self.scale && window.seen() == window.frame;
        // Die Flächen hinter allen Fenstern gehören zum Hintergrund.
        let windows = &self.windows[self.backdrops()..];
        self.on_card && self.lock.is_none() && self.passage.is_none() && self.ask.is_none() && self.scale.percent() % 100 == 0 && !self.is_mixed()
            && self.count_flakes() == 0 && self.row.flights.is_empty() && self.windows.iter().all(|w| !w.flying) && windows.iter().filter(|w| w.is_shown()).all(|w| plain(&w))
    }
    /// Hier zeichnet weiter der Prozessor: Zeiger, Leiste und alles, was sonst noch über den Fenstern liegt.
    fn own_parts(&self) -> Vec<Rect> {
        let mut parts = alloc::vec![grafik::pointer_area(self.pointer)];
        for at in 0..self.count_screens() {
            parts.push(self.bar_reach(at).join(&self.bar_zone(at)));
        }
        // Glas braucht auch, was knapp daneben liegt.
        parts.extend(self.panes.iter().map(|pane| pane.reach(self.scale_on(pane.at()))));
        let [popup, sub, news] = self.areas_at_bar();
        let popups = self.popup.as_ref().map(|popup| [popup.area, popup.sub.map_or(Rect::default(), |sub| sub.1)]).into_iter().flatten();
        let own = [self.menu_area(), popup, sub, news, self.pill_zone(), self.plans_area(), self.loud_area(), self.notice_area(), self.launches.hint.as_ref().map_or(Rect::default(), |hint| hint.area)];
        parts.extend(own.into_iter().chain(popups).filter(|area| !area.is_empty()).map(|area| area.grown(SHADOW)));
        parts.extend(self.motions.iter().flatten().map(motion::Motion::reach));
        parts.push(self.start.ring.area(self.ring_middle(self.dock.here)));
        parts.extend(self.caret.drops.map(|drops| drops.area()));
        parts.extend(self.snap_area());
        parts.extend(self.aid_parts());
        parts.extend(self.carried_area().map(|area| self.scale.around(&area)));
        parts
    }
    /// Zeichnet auf der Karte, was sie kann. Liefert, was für den Prozessor bleibt, oder `None`, wenn er alles machen muss.
    fn draw_on_card(&mut self, areas: &[Rect]) -> Option<(Vec<Rect>, Vec<Rect>)> {
        let mut card = self.on_3d.take()?;
        if (0..self.count_screens()).any(|at| card.gpu.shown(self.output_on(at)).is_none()) {
            // Gerade wechselt die Auflösung.
            self.on_3d = Some(card);
            return None;
        }
        let Some(done) = self.compose_on(&mut card, areas) else {
            // Was die Karte jetzt noch weiß, ist unklar. Ohne sie geht es immer, und dann muss alles neu.
            WANTED.store(false, Relaxed);
            return Some((alloc::vec![self.all()], Vec::new()));
        };
        self.on_3d = Some(card);
        Some(done)
    }
    /// `None`, wenn die Karte etwas ablehnt.
    fn compose_on(&mut self, card: &mut Card, areas: &[Rect]) -> Option<(Vec<Rect>, Vec<Rect>)> {
        let (mut own, mut left) = (Vec::new(), areas.to_vec());
        for hole in self.own_parts() {
            own.extend(left.iter().map(|area| area.meet(&hole)).filter(|area| !area.is_empty()));
            left = without(left, &hole);
        }
        if left.len() > MOST_PARTS {
            return Some((areas.to_vec(), Vec::new()));
        }
        let mut stream = Stream::default();
        self.fit_views(card, &mut stream)?;
        let windows: Vec<usize> = (self.backdrops()..self.windows.len()).filter(|&at| self.windows[at].is_shown()).collect();
        // Welche Fenster in welchem Teil liegen. Was ganz verdeckt ist, bleibt weg.
        let mut parts = Vec::new();
        for area in left {
            let inside: Vec<usize> = windows.iter().copied().filter(|&at| !self.windows[at].area().meet(&area).is_empty()).collect();
            let first = inside.iter().rposition(|&at| Self::solid(&self.windows[at]).meet(&area) == area).unwrap_or(0);
            if inside.len() - first > MOST_LAYERS {
                own.push(area);
            } else {
                parts.push((area, inside[first..].to_vec()));
            }
        }
        let used: Vec<u32> = parts.iter().flat_map(|(_, inside)| inside).map(|&at| self.windows[at].id).collect();
        self.fit_sheets(card, &mut stream, &used)?;
        for at in 0..card.views.len() {
            self.fit_ground(card, at)?;
            let (screen, scale, corner) = (self.area_on(at), self.scale_on(at), self.corner_on(at));
            let view = &card.views[at];
            let mut begun = false;
            for (area, inside) in &parts {
                let area = scale.rect(&area.meet(&screen)).moved(-corner.0, -corner.1);
                if area.is_empty() {
                    continue;
                }
                if !core::mem::replace(&mut begun, true) {
                    stream.target(view.surface, view.size.0, view.size.1, true);
                }
                let mut views = alloc::vec![view.view];
                let mut values = Vec::new();
                for &at in inside {
                    let window = &self.windows[at];
                    let frame = scale.rect(&window.frame).moved(-corner.0, -corner.1);
                    let (drop, blur) = (scale.size(DROP), scale.size(BLUR));
                    let strength = if window.has(MAXIMIZED) || window.is_hosted() { 0 } else if window.id == self.active { 72 } else { 36 };
                    let wide = 2 * blur;
                    let all = [frame.left, frame.top, frame.right, frame.bottom,
                        blur - frame.left, frame.right - 1 + blur, blur - frame.top - drop, frame.bottom + drop - 1 + blur,
                        strength, wide, wide * wide * wide, 3 * wide];
                    values.extend(all.map(|value| value as u32));
                    views.push(card.sheets.iter().find(|sheet| sheet.window == window.id)?.view);
                }
                stream.use_shader(FRAGMENT + inside.len() as u32, Stage::Fragment);
                stream.read_from(STATE + 4, &views);
                if !values.is_empty() {
                    stream.constants(Stage::Fragment, &values);
                }
                stream.scissor(&area);
                stream.draw();
            }
        }
        if !stream.words().is_empty() {
            card.send(&stream)?;
        }
        Some((own, parts.into_iter().map(|part| part.0).collect()))
    }
    /// Zu jedem Bildschirm das Bild, das er zeigt, und sein Hintergrund. Beide wechseln mit der Auflösung.
    fn fit_views(&self, card: &mut Card, stream: &mut Stream) -> Option<()> {
        let count = self.count_screens();
        for at in 0..count {
            let output = self.output_on(at);
            let (size, shown) = (self.real_on(at), card.gpu.shown(output)?);
            if card.views.get(at).is_some_and(|view| (view.output, view.shown, view.size) == (output, shown, size)) {
                continue;
            }
            // Was dahinter kommt, passt vielleicht auch nicht mehr.
            Self::drop_views(card, stream, at);
            card.gpu.join_shown(&card.context, output).ok()?;
            let ground = card.gpu.sheet(&card.context, size.0, size.1, false).ok()?;
            let (surface, view) = (card.number(), card.number());
            stream.surface(surface, shown, CLEAR);
            stream.view(view, ground.id(), CLEAR);
            let dirty = ground.bounds();
            card.views.push(View { output, shown, surface, size, ground, view, dirty });
        }
        Self::drop_views(card, stream, count);
        Some(())
    }
    fn drop_views(card: &mut Card, stream: &mut Stream, from: usize) {
        for view in card.views.split_off(from.min(card.views.len())) {
            stream.destroy_surface(view.surface);
            stream.destroy_view(view.view);
            card.retire(view.ground);
        }
    }
    /// Der Hintergrund und darauf der Schreibtisch mit seinen Symbolen
    fn fit_ground(&mut self, card: &mut Card, at: usize) -> Option<()> {
        let view = &mut card.views[at];
        let dirty = core::mem::take(&mut view.dirty);
        if dirty.is_empty() {
            return Some(());
        }
        let strip = self.strip_on(at);
        view.ground.fill(&dirty, |y, first, row| {
            self.wallpaper_on(at, y, first, row);
            for sheet in self.windows.iter().filter(|w| w.is_shown()).map_while(|w| w.sheet.as_ref()) {
                sheet.lay_on(y, first + strip, row);
            }
        });
        card.gpu.upload(&card.context, &view.ground, &dirty).ok()
    }
    /// Bringt neue und geänderte Fenster auf die Karte, soweit sie gebraucht werden.
    fn fit_sheets(&mut self, card: &mut Card, stream: &mut Stream, used: &[u32]) -> Option<()> {
        let size = |window: &Window| {
            let frame = window.scale.rect(&window.frame);
            Rect::new(0, 0, frame.width(), frame.height())
        };
        // Versteckte und solche in anderer Größe brauchen ihre alte Fläche nicht mehr.
        card.drop_sheets(stream, |sheet| self.windows.iter().any(|w| w.id == sheet.window && w.is_shown() && size(w) == sheet.image.bounds()));
        for &id in used {
            let window = self.find(id)?;
            let at = match card.sheets.iter().position(|sheet| sheet.window == id) {
                Some(at) => at,
                None => {
                    let whole = size(window);
                    let image = card.gpu.sheet(&card.context, whole.right, whole.bottom, false).ok()?;
                    let view = card.number();
                    stream.view(view, image.id(), CLEAR);
                    card.sheets.push(Sheet { window: id, image, view, dirty: whole });
                    card.sheets.len() - 1
                }
            };
            let sheet = &mut card.sheets[at];
            let dirty = core::mem::take(&mut sheet.dirty).meet(&sheet.image.bounds());
            if dirty.is_empty() {
                continue;
            }
            let mut cache = core::mem::take(&mut self.cache);
            let done = self.sheet_into(&mut sheet.image, &dirty, id, &mut cache);
            self.cache = cache;
            done?;
            card.gpu.upload(&card.context, &sheet.image, &dirty).ok()?;
        }
        Some(())
    }
    /// Zeichnet einen Teil eines Fensters ohne Schatten. In der Deckkraft steht, wie viel von einem Punkt es bedeckt.
    fn sheet_into(&self, sheet: &mut Image, dirty: &Rect, id: u32, cache: &mut TextCache) -> Option<()> {
        const STRIP: i32 = 64;
        let window = self.find(id)?;
        let (scale, real) = (window.scale, window.scale.rect(&window.frame));
        let edge = if window.has(TABS) { tabs::EDGE } else { tone(BORDER) };
        let side = if window.is_round() { self.corner.side() } else { 0 };
        for top in (dirty.top..dirty.bottom).step_by(STRIP as usize) {
            let strip = Rect { top, bottom: (top + STRIP).min(dirty.bottom), ..*dirty };
            let mut image = Surface::new(strip.width(), strip.height(), tone(BORDER))?;
            image.set_scale(scale);
            image.set_corner((strip.left + real.left, strip.top + real.top));
            self.body_into(&mut Canvas::new(&mut image), cache, window);
            sheet.fill(&strip, |y, first, row| {
                row.copy_from_slice(image.read(y + real.top));
                let down = if y < side { y } else { real.height() - 1 - y };
                for (x, pixel) in (first..).zip(row) {
                    let across = if x < side { x } else { real.width() - 1 - x };
                    let (color, cover) = if across < side && down < side { self.corner.inner(across as usize, down as usize, *pixel, edge) } else { (*pixel, 255) };
                    *pixel = color & 0xff_ffff | cover << 24;
                }
            });
        }
        Some(())
    }

    /// Wie `assemble` und `show`, aber auf der Karte, soweit es geht.
    pub fn paint_on_card(&mut self, areas: Vec<Rect>) {
        if areas.is_empty() {
            return;
        }
        let gpu = self.on_3d.as_ref().map(|card| card.gpu);
        let (own, drawn) = if self.fits_card() { self.draw_on_card(&areas) } else { None }.unwrap_or_else(|| (areas, Vec::new()));
        DRAWN.fetch_add(u32::from(!drawn.is_empty()), Relaxed);
        let own = self.assemble(own);
        let Some(gpu) = gpu else { return };
        for at in 0..self.count_screens() {
            let (screen, scale, corner, output) = (self.area_on(at), self.scale_on(at), self.corner_on(at), self.output_on(at));
            let real = |areas: &[Rect]| areas.iter().map(|area| scale.rect(&area.meet(&screen))).filter(|area| !area.is_empty()).collect::<Vec<_>>();
            let (own, drawn) = (real(&own), real(&drawn));
            self.on(at, |desktop| gpu.show_parts(output, &desktop.image, &own, &drawn, corner));
        }
    }
    fn output_on(&self, at: usize) -> usize {
        at.checked_sub(1).map_or(0, |at| self.others[at].output)
    }
    /// Schaltet um, wenn sich etwas geändert hat. Danach ist alles neu zu zeichnen. Sperrbild und Übergang macht immer der Prozessor.
    pub fn fit_card(&mut self) {
        let wanted = WANTED.load(Relaxed) && self.on_card && self.lock.is_none() && self.passage.is_none();
        if wanted == self.on_3d.is_some() {
            return;
        }
        self.on_3d = if wanted { Card::new().map(Box::new) } else { None };
        if wanted && self.on_3d.is_none() {
            // Kein zweiter Versuch, bis es jemand wieder einschaltet.
            WANTED.store(false, Relaxed);
        }
        self.damage(self.all());
    }
}
const _: () = assert!(MOST_SCREENS <= MOST_PARTS);

/// Was die Karte zeigt, muss Punkt für Punkt dem gleichen, was der Prozessor zeichnet.
#[cfg(feature = "selftest")]
pub fn test() {
    use nt::option::{BAR_GLASS, BAR_MOTION_NONE};
    // Ohne Karte bleibt es aus.
    WANTED.store(true, Relaxed);
    if !gpu::active().is_some_and(Gpu::is_3d) {
        with(|d| {
            d.damage(d.all());
            d.paint();
            assert!(d.on_3d.is_none() && !WANTED.load(Relaxed));
        });
        return;
    }
    scheduler::sleep_until(3 * SECOND);
    let mut drawn = 0;
    with(|d| {
        let (look, pointer, all) = (d.dock.look, d.pointer, d.all());
        d.show_console();
        let mut check = |d: &mut Desktop, what: &str, on_card: bool| {
            let before = DRAWN.load(Relaxed);
            d.paint();
            let used = DRAWN.load(Relaxed) != before;
            assert!(used || !on_card, "{what}: Die Karte hat nichts gezeichnet");
            drawn += u32::from(used);
            let shown = d.shown_on_card();
            d.stale(&all);
            for (at, shown) in shown.iter().enumerate() {
                let found = d.on(at, |own| own.differs(shown));
                assert!(found.is_none(), "{what}: Bildschirm {at} sieht anders aus: {found:x?}{}", d.on(at, |own| own.explain(shown)));
            }
        };
        d.set_bar(bar::Look(BAR_MOTION_NONE));
        d.to(5, 5);
        d.damage(all);
        check(d, "Anfang", true);
        // Fenster mit buntem Inhalt übereinander
        let mut ids = Vec::new();
        for at in 0..5 {
            let id = d.add(None, 0, format!("Fenster {at}"), Rect::sized(80 + 70 * at, 60 + 45 * at, 420 - 30 * at, 300), VISIBLE | CAPTION).unwrap();
            let window = d.window(id).unwrap();
            let whole = window.image.bounds();
            Canvas::new(&mut window.image).real().rows(&whole, |y, first, row| {
                row.iter_mut().enumerate().for_each(|(x, pixel)| *pixel = (((first + x as i32) as u32).wrapping_mul(0x1_0307) ^ (y as u32 * 0x5_0b01 + at as u32)) & 0xff_ffff);
            });
            let area = d.find(id).unwrap().area();
            d.damage(area);
            d.damage_taskbar();
            ids.push(id);
            check(d, "Neues Fenster", true);
        }
        // Bewegen, auch halb hinaus, dann in anderer Größe
        for (x, y) in [(100, 70), (103, 71), (-90, 30), (all.right - 60, 200), (400, 300)] {
            d.set_frame(ids[4], Rect::sized(x, y, 300, 300)).unwrap();
            check(d, "Bewegt", true);
        }
        d.set_frame(ids[4], Rect::sized(400, 200, 500, 260)).unwrap();
        check(d, "Andere Größe", true);
        // Ein kleiner Teil des Inhalts ändert sich.
        let window = d.window(ids[4]).unwrap();
        let client = window.client();
        let part = Rect::sized(10, 12, 33, 21);
        Canvas::new(&mut window.image).real().fill(&part, 0x12_3456);
        d.damage(part.moved(client.left, client.top));
        check(d, "Inhalt", true);
        for &id in &ids {
            d.activate(id);
            check(d, "Nach vorn", true);
        }
        for x in [300, 340, all.right - 3] {
            d.to(x, 250);
            check(d, "Zeiger", false);
        }
        for look in [BAR_MOTION_NONE, BAR_MOTION_NONE | BAR_GLASS] {
            d.set_bar(bar::Look(look));
            d.damage(all);
            check(d, "Leiste", true);
            for toggle in [Desktop::toggle_start as fn(&mut Desktop), Desktop::toggle_calendar] {
                toggle(d);
                check(d, "Menü auf", false);
                d.set_frame(ids[0], Rect::sized(200, 380, 390, 300)).unwrap();
                check(d, "Fenster dahinter", false);
                toggle(d);
                d.set_frame(ids[0], Rect::sized(60, 90, 390, 300)).unwrap();
                check(d, "Menü zu", false);
            }
        }
        // Mehr Fenster übereinander, als die Karte auf einmal schafft
        for at in 0..MOST_LAYERS as i32 + 2 {
            ids.push(d.add(None, 0, "Stapel".into(), Rect::sized(300 + at, 200 + at, 200, 150), VISIBLE | CAPTION).unwrap());
        }
        d.damage(all);
        // Das eine große Stück mit allen Fenstern macht der Prozessor, eines daneben wieder die Karte.
        check(d, "Stapel", false);
        d.damage(Rect::sized(8, 8, 40, 40));
        check(d, "Neben dem Stapel", true);
        d.lock(true);
        d.finish_passage();
        d.paint();
        assert!(d.on_3d.is_none(), "Gesperrt braucht es die Karte nicht");
        d.unlock();
        d.finish_passage();
        d.damage(all);
        check(d, "Entsperrt", false);
        for &id in &ids {
            let area = d.find(id).unwrap().area();
            d.remove(id);
            d.damage(area);
        }
        d.damage_taskbar();
        check(d, "Geschlossen", true);
        // Aus und wieder an
        WANTED.store(false, Relaxed);
        d.paint();
        assert!(d.on_3d.is_none());
        d.set_bar(look);
        d.pointer = pointer;
        d.damage(all);
        d.paint();
    });
    crate::println!("Test Zusammensetzen: OK, {drawn} Bilder von der Karte");
}
#[cfg(feature = "selftest")]
impl Desktop {
    /// Wo die Karte etwas anderes zeigt, und zu welcher Zeile es passen würde.
    fn explain(&self, shown: &Surface) -> String {
        let mut text = String::new();
        let all = shown.bounds();
        for y in (all.top..all.bottom).step_by(50) {
            let (card, own) = (shown.read(y), self.image.read(y));
            let wrong = card.iter().zip(own).filter(|(a, b)| a != b).count();
            let fits = (all.top..all.bottom).find(|&other| self.image.read(other)[..40] == card[..40]);
            let at = card.iter().zip(own).position(|(a, b)| a != b).unwrap_or(0);
            let _ = write!(text, "\nZeile {y}: {wrong} falsch, ab {at}: {:06x} statt {:06x}, Anfang wie Zeile {fits:?}", card[at], own[at]);
        }
        text
    }
    /// Holt zurück, was die Karte auf jedem Bildschirm zeigt.
    fn shown_on_card(&self) -> Vec<Surface> {
        let card = self.on_3d.as_ref().expect("Die Karte hat aufgegeben");
        (0..self.count_screens()).map(|at| {
            let ((width, height), corner) = (self.real_on(at), self.corner_on(at));
            let mut image = Surface::new(width, height, 0).unwrap();
            card.gpu.fetch_shown(&card.context, self.output_on(at), |y, line| grafik::Pixels::row(&mut image, y).iter_mut().zip(line).for_each(|(to, from)| *to = from & 0xff_ffff)).unwrap();
            image.set_corner(corner);
            image
        }).collect()
    }
}
