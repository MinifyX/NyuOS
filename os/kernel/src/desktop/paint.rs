// SPDX-License-Identifier: GPL-2.0-or-later
//! Bildaufbau: Hintergrund, Fenster mit Schatten und Rahmen, Taskleiste, Mauszeiger.
//! Gezeichnet wird nur, was sich geändert hat, und erst fertig kommt es auf den Bildschirm.
use super::{timing::{part, Stage}, *};
use grafik::{mix, Canvas, Color, Mask, Path, Pixels, BOLD, CONSOLE, pointer_area};
use alloc::{borrow::Cow, vec};
use nt::window::ICON_SIDE;

/// Halbe Breite der Schattenkante und wie weit er nach unten versetzt ist
pub const BLUR: i32 = 20;
pub const DROP: i32 = 8;
pub const SHADE: Color = 0x14121a;

/// Obere linke Fensterecke: was zum Fenster gehört und was davon Rand ist. Alles in echten Punkten, `side` je Zeile
pub struct Corner {
    side: usize,
    inside: Vec<u8>,
    border: Vec<u8>,
}
impl Corner {
    pub fn new(scale: Scale) -> Self {
        let radius = scale.size(WINDOW_RADIUS);
        let side = radius as usize;
        let cover = |inset: i32| {
            let mut path = Path::default();
            path.rounded(Rect::new(inset, inset, 4 * radius, 4 * radius), radius - inset, radius - inset);
            let mask = path.fill(&Rect::new(0, 0, radius, radius));
            let mut result = vec![0; side * side];
            for y in mask.bounds.top..mask.bounds.bottom {
                result[y as usize * side..][mask.bounds.left as usize..mask.bounds.right as usize].copy_from_slice(mask.row(y));
            }
            result
        };
        let (inside, inner) = (cover(0), cover(scale.line(1)));
        let border = inside.iter().zip(&inner).map(|(all, inner): (&u8, &u8)| all.saturating_sub(*inner)).collect();
        Corner { side, inside, border }
    }
    pub fn side(&self) -> i32 {
        self.side as i32
    }
    /// Farbe eines Punkts samt Rand und wie viel davon zum Fenster gehört, `x` und `y` ab der Ecke gezählt
    pub fn inner(&self, x: usize, y: usize, window: Color, edge: Color) -> (Color, u32) {
        let (inside, border) = (u32::from(self.inside[y * self.side + x]), u32::from(self.border[y * self.side + x]));
        (if inside == 0 { window } else { mix(window, edge, border * 255 / inside) }, inside)
    }
    /// Fertige Farbe eines Punkts
    fn shape(&self, x: usize, y: usize, under: Color, window: Color, edge: Color) -> Color {
        let (color, inside) = self.inner(x, y, window, edge);
        mix(under, color, inside)
    }
}

pub fn copy(from: &Surface, to: &mut Surface) {
    let both = from.bounds().meet(&to.bounds());
    if both.is_empty() {
        return;
    }
    let left = (both.left - to.bounds().left) as usize;
    for y in both.top..both.bottom {
        to.row(y)[left..left + both.width() as usize].copy_from_slice(from.span(y, both.left, both.right));
    }
}

/// Dasselbe Bild in einer anderen Größe
pub fn stretch(from: &Surface, to: &mut Surface) {
    let (old, new) = (from.bounds(), to.bounds());
    if old.is_empty() {
        return;
    }
    // Welche Spalte wohin kommt, ist in jeder Zeile gleich. Einzeln gerechnet dauerte es bei vielen Fenstern eine halbe Sekunde.
    let columns: Vec<u32> = (0..new.right as usize).map(|x| (x * old.right as usize / new.right as usize) as u32).collect();
    for y in 0..new.bottom {
        let source = from.read((i64::from(y) * i64::from(old.bottom) / i64::from(new.bottom)) as i32);
        for (pixel, &column) in to.row(y).iter_mut().zip(&columns) {
            *pixel = source[column as usize];
        }
    }
}

/// Weicher Übergang von 0 auf 255 zwischen -`blur` und `blur`
fn soft(distance: i32, blur: i32) -> i32 {
    let t = (distance + blur).clamp(0, 2 * blur);
    let whole = 2 * blur;
    255 * t * t * (3 * whole - 2 * t) / (whole * whole * whole)
}

/// `inset` ist die Rundung der Ecken.
pub fn shadow(canvas: &mut Canvas, frame: Rect, inset: i32, strength: i32) {
    let scale = canvas.scale();
    let (area, frame, inset) = (scale.rect(&frame.grown(SHADOW)), scale.rect(&frame), scale.size(inset));
    let (cast, blur) = (frame.moved(0, scale.size(DROP)), scale.size(BLUR));
    let soft = |distance: i32| soft(distance, blur);
    let mut canvas = canvas.real();
    let shown = area.meet(&canvas.visible());
    if shown.is_empty() {
        return;
    }
    // Waagerecht ist er in jeder Zeile gleich, deshalb nur einmal rechnen. In der Mitte ist er überall gleich stark.
    let across: Vec<u8> = (shown.left..shown.right)
        .map(|x| (soft(x - cast.left) + soft(cast.right - 1 - x) - 255).clamp(0, 255) as u8).collect();
    let middle = {
        let start = across.iter().position(|&part| part == 255).unwrap_or(across.len());
        start..across.iter().rposition(|&part| part == 255).map_or(start, |last| last + 1)
    };
    canvas.rows(&shown, |y, first, row| {
        let vertical = soft(y - cast.top) + soft(cast.bottom - 1 - y) - 255;
        if vertical <= 0 {
            return;
        }
        // Unter dem Fenster sieht ihn niemand, außer an den runden Ecken.
        let hidden = if !(frame.top..frame.bottom).contains(&y) {
            0..0
        } else if (frame.top + inset..frame.bottom - inset).contains(&y) {
            frame.left..frame.right
        } else {
            frame.left + inset..frame.right - inset
        };
        let amount = |horizontal: i32| (horizontal * vertical / 255 * strength / 255) as u32;
        let at = |x: i32| (x - first).clamp(0, row.len() as i32) as usize;
        let hidden = at(hidden.start)..at(hidden.end);
        for side in [0..hidden.start, hidden.end..row.len()] {
            let inner = middle.start.clamp(side.start, side.end)..middle.end.clamp(side.start, side.end);
            for edge in [side.start..inner.start, inner.end..side.end] {
                for (pixel, &part) in row[edge.clone()].iter_mut().zip(&across[edge]) {
                    *pixel = mix(*pixel, SHADE, amount(part.into()));
                }
            }
            let amount = amount(255);
            row[inner].iter_mut().for_each(|pixel| *pixel = mix(*pixel, SHADE, amount));
        }
    });
}

/// Stärke des Schattens an einem echten Punkt, einzeln gerechnet. Nur zum Vergleichen
#[cfg(feature = "selftest")]
pub fn shade_at(frame: Rect, scale: Scale, x: i32, y: i32, strength: i32) -> u32 {
    let (cast, blur) = (frame.moved(0, scale.size(DROP)), scale.size(BLUR));
    let vertical = soft(y - cast.top, blur) + soft(cast.bottom - 1 - y, blur) - 255;
    let horizontal = soft(x - cast.left, blur) + soft(cast.right - 1 - x, blur) - 255;
    if vertical <= 0 || horizontal <= 0 { 0 } else { (horizontal * vertical / 255 * strength / 255) as u32 }
}

/// Fläche mit runden Ecken, die durchscheint
pub fn plate(canvas: &mut Canvas, area: &Rect, radius: i32, (color, alpha): (Color, u32)) {
    let scale = canvas.scale();
    let (area, radius) = (scale.rect(area), scale.size(radius));
    canvas.real().strips(&area, |canvas| {
        let mut path = Path::default();
        path.rounded(area, radius, radius);
        let mask = path.fill(&canvas.visible());
        canvas.rows(&mask.bounds, |y, first, row| {
            let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
            row.iter_mut().zip(cover).for_each(|(pixel, &cover)| *pixel = mix(*pixel, color, u32::from(cover) * alpha / 255));
        });
    });
}
/// Feld mit Rand, beides kann durchscheinen. `line` ist die Breite des Rands.
pub fn field(canvas: &mut Canvas, area: &Rect, radius: i32, line: i32, edge: (Color, u32), fill: (Color, u32)) {
    if fill.1 == 255 {
        if line == 1 {
            return canvas.field(area, radius, edge.0, fill.0);
        }
        canvas.rounded(area, radius, edge.0);
        return canvas.rounded(&area.grown(-line), radius - line, fill.0);
    }
    let scale = canvas.scale();
    let (area, radius, line) = (scale.rect(area), scale.size(radius), scale.line(line));
    canvas.real().strips(&area, |canvas| {
        let seen = canvas.visible();
        let [outer, inner] = [0, line].map(|line| {
            let mut path = Path::default();
            path.rounded(area.grown(-line), radius - line, radius - line);
            path.fill(&seen)
        });
        canvas.rows(&outer.bounds, |y, first, row| for (x, pixel) in (first..).zip(row) {
            let at = |mask: &Mask| if mask.bounds.contains(x, y) { u32::from(mask.row(y)[(x - mask.bounds.left) as usize]) } else { 0 };
            let (all, own) = (at(&outer), at(&inner));
            *pixel = mix(mix(*pixel, edge.0, all.saturating_sub(own) * edge.1 / 255), fill.0, own * fill.1 / 255);
        });
    });
}
/// Schneidet ein Bild mit runden Ecken aus. Seine Punkte haben danach eine Deckkraft. Alles in echten Punkten
pub fn cut(image: &mut Surface, area: Rect, radius: i32) {
    // Rund ist es nur oben und unten. Eine Maske über alles bräuchte bei großen Fenstern mehr Speicher am Stück, als es gibt.
    let all = image.bounds();
    let ends = [Rect { bottom: area.top + radius, ..all }, Rect { top: (area.bottom - radius).max(area.top + radius), ..all }].map(|end| {
        let mut path = Path::default();
        path.rounded(area, radius, radius);
        path.fill(&end.meet(&all))
    });
    for y in 0..all.bottom {
        let mask = ends.iter().find(|mask| (mask.bounds.top..mask.bounds.bottom).contains(&y));
        let straight = mask.is_none() && (area.top + radius..area.bottom - radius).contains(&y);
        let row = image.row(y);
        row.iter_mut().for_each(|pixel| *pixel &= 0xff_ffff);
        let within = |from: i32, to: i32| from.clamp(0, all.right) as usize..to.clamp(from.clamp(0, all.right), all.right) as usize;
        match mask {
            Some(mask) => row[within(mask.bounds.left, mask.bounds.right)].iter_mut().zip(&mask.row(y)[(-mask.bounds.left).max(0) as usize..])
                .for_each(|(pixel, &cover)| *pixel |= u32::from(cover) << 24),
            None if straight => row[within(area.left, area.right)].iter_mut().for_each(|pixel| *pixel |= 0xff << 24),
            None => {}
        }
    }
}

/// Quadratisches Bild mit der Durchsichtigkeit oben, `side` Punkte groß
pub fn picture_into(canvas: &mut Canvas, icon: &[u32], side: i32, tint: Option<Color>, (left, top): (i32, i32)) {
    let scale = canvas.scale();
    let (own, side) = (icon.len().isqrt() as i32, scale.size(side));
    let (left, top) = (scale.to(left), scale.to(top));
    // Gleich nach einer Umstellung passt es noch nicht.
    let mut icon = if own == side { Cow::Borrowed(icon) } else { Cow::Owned(grafik::icon::scaled(own, own, icon, side)) };
    if grafik::is_dark() {
        grafik::icon::rim(icon.to_mut());
    }
    canvas.real().rows(&Rect::sized(left, top, side, side), |y, first, row| {
        let start = ((y - top) * side + first - left) as usize;
        for (pixel, &color) in row.iter_mut().zip(&icon[start..]) {
            let own = tint.map_or(color, |tint| grafik::tinted(color, tint));
            *pixel = mix(*pixel, own & 0xff_ffff, color >> 24);
        }
    });
}
#[allow(clippy::too_many_arguments)]
/// Symbol eines Fensters, `side` breit und hoch. Ohne eigenes steht dort sein Anfangsbuchstabe, bei der Konsole eine Eingabezeile.
pub fn icon_into(canvas: &mut Canvas, cache: &mut TextCache, icon: &[u32], side: i32, title: &str, console: bool, tint: Option<Color>, (left, top): (i32, i32)) {
    let (area, part) = (Rect::sized(left, top, side, side), |usual: i32| usual * side / ICON_SIDE);
    if !icon.is_empty() {
        return picture_into(canvas, icon, side, tint, (left, top));
    }
    let mut letter = [0; 4];
    let (font, size, text, back) = match title.chars().next() {
        _ if console => (&CONSOLE, part(12), ">_", tint.map_or(TERMINAL, |tint| grafik::tinted(TERMINAL, tint))),
        Some(c) => (&BOLD, part(14), &*c.encode_utf8(&mut letter), grafik::accent(tint)),
        None => (&BOLD, part(14), "", grafik::accent(tint)),
    };
    canvas.rounded(&area, part(6), back);
    let place = (left + (side - font.width(text, size)) / 2, top + (side - font.line(size)) / 2);
    // Die Konsole bleibt immer dunkel, ihr Zeichen also hell.
    canvas.text(cache, font, size, place.0, place.1, text, if console { TERMINAL_INK } else { grafik::on_accent(tint) });
}

/// Kleines Kreuz in der Mitte, `side` breit
pub fn cross(canvas: &mut Canvas, area: &Rect, side: i32, color: Color) {
    let scale = canvas.scale();
    let (area, side, wide) = (scale.rect(area), scale.size(side) * 256, scale.size(1).max(1) * 362);
    let (x, y) = ((area.left + area.right) * 128 - side / 2, (area.top + area.bottom) * 128 - side / 2);
    for flip in [false, true] {
        let points = [(0, wide), (wide, 0), (side, side - wide), (side - wide, side)];
        let mut path = Path::default();
        path.polygon(points.map(|(px, py)| (x + if flip { side - px } else { px }, y + py)));
        canvas.real().path(path, color);
    }
}

impl Desktop {
    /// Zeichnet alles Geänderte und bringt es auf den Bildschirm.
    pub fn paint(&mut self) {
        if self.is_dark() {
            // Nach dem Wecken entsteht ohnehin alles neu.
            return self.dirty.clear();
        }
        if self.on_3d.is_some() && (self.passage.is_some() || self.lock.is_some()) {
            // Ab hier zeichnet der Prozessor, und er kennt nur seinen eigenen Stand.
            self.on_3d = None;
            self.damage(self.all());
        }
        if self.paint_passage() {
            return;
        }
        let minute = SystemTime::now().0 / (600_000_000);
        if minute != self.minute {
            self.minute = minute;
            self.damage_taskbar();
            if self.lock.is_some() {
                self.damage(self.all());
            }
        }
        let second = SystemTime::now().0 / 10_000_000;
        if second != self.second {
            self.second = second;
            self.show_second();
            self.follow_day();
            self.follow_scene();
        }
        self.render_terminal();
        self.keep_ground();
        // Das Schild am Zeiger hängt auch davon ab, was offen ist und was sich gerade bewegt hat.
        self.renew_label();
        self.fit_card();
        self.fit_panes();
        self.follow_fade();
        self.fit_caret();
        self.fit_aid();
        let areas = core::mem::take(&mut self.dirty);
        if self.on_3d.is_some() {
            part(Stage::Show, || self.paint_on_card(areas));
            if let Some(ask) = &mut self.ask {
                ask.mark_shown();
            }
            return;
        }
        // Erst wenn alles fertig ist, sonst wären die Teile einzeln zu sehen.
        for area in self.assemble(areas) {
            part(Stage::Show, || self.show(&area));
        }
        self.present();
        if let Some(ask) = &mut self.ask {
            ask.mark_shown();
        }
    }
    /// Alles Gezeigte erscheint jetzt.
    fn present(&self) {
        if let Some(card) = crate::virtio::gpu::active().filter(|_| self.on_card) {
            card.present();
        }
    }

    pub fn render_terminal(&mut self) {
        for at in 0..=self.consoles.len() {
            let console = if at == 0 { &mut self.console } else { &mut self.consoles[at - 1] };
            let id = console.window;
            let Some(terminal) = console.front() else { continue };
            let Some(window) = self.windows.iter_mut().find(|w| w.id == id) else { continue };
            let changed = terminal.render(&mut window.image, &mut self.cache);
            if window.is_shown() && !changed.is_empty() {
                // Das Bild rundet auf feinen Bildschirmen für sich, die Stelle des Fensters auch. Zusammen kann das einen echten Punkt mehr sein.
                let (client, scale) = (window.client(), window.scale);
                self.damage_part(scale, (client.left, client.top), &scale.rect(&changed), &client);
            }
        }
    }

    /// Eine Zeile des Hintergrunds auf dem Bildschirm, der gerade dran ist
    pub fn wallpaper_row(&self, y: i32, first: i32, row: &mut [Color]) {
        let corner = self.corner_on(self.view);
        self.wallpaper_on(self.view, y - corner.1, first - corner.0, row);
        self.light_row(self.view, y - corner.1, first - corner.0, row);
    }
    /// Dasselbe ab der Ecke dieses Bildschirms gezählt und ohne das Licht der gezogenen Effekte
    pub fn wallpaper_on(&self, at: usize, y: i32, first: i32, row: &mut [Color]) {
        let (wallpaper, evening) = at.checked_sub(1).map_or((&self.wallpaper, &self.evening), |at| (&self.others[at].wallpaper, &self.others[at].evening));
        let share = self.share_on(at);
        if let (Some(evening), 255) = (evening, share) {
            return screens::copy_row(evening, y, first, row);
        }
        match wallpaper {
            Some(image) => screens::copy_row(image, y, first, row),
            None => row.fill(mix(DESKTOP_COLORS.0, DESKTOP_COLORS.1, (y * 255 / self.real_on(at).1.max(1)).min(255) as u32)),
        }
        let Some(evening) = evening else {
            return if self.scene_on(at).is_none() { grafik::shade::darken(row, self.day.picture) };
        };
        if share > 0 && y < evening.bounds().bottom {
            let from = evening.read(y).get(first as usize..).unwrap_or(&[]);
            row.iter_mut().zip(from).for_each(|(pixel, &other)| *pixel = mix(*pixel, other, share));
        }
    }
    /// Feld aus Milchglas: Der Hintergrund scheint durch, Fenster nicht, sonst wäre nichts mehr zu lesen.
    /// `area` und `radius` zählen in echten Punkten.
    pub fn glass(&self, canvas: &mut Canvas, area: &Rect, radius: i32, white: u32) {
        self.glass_around(canvas, area, radius, white, &Rect::default());
    }
    /// Was in `inner` läge, verdeckt gleich etwas anderes, dort bleibt es weg.
    pub fn glass_around(&self, canvas: &mut Canvas, area: &Rect, radius: i32, white: u32, inner: &Rect) {
        let canvas = &mut canvas.real();
        // Im Dunkeln ist es dunkles Glas.
        let milk = tone(SURFACE);
        // Zwischen den runden Ecken deckt es ganz, dort braucht es keine Maske.
        let middle = Rect { left: (area.left + radius + 1).min(area.right), right: (area.right - radius - 1).max(area.left), ..*area };
        let sides = if middle.left < middle.right {
            let inner = inner.meet(&middle);
            for part in if inner.is_empty() { [middle, inner, inner, inner] } else { glass::beside(&middle, &inner) } {
                canvas.rows(&part, |y, first, row| {
                    self.wallpaper_row(y, first, row);
                    row.iter_mut().for_each(|pixel| *pixel = mix(*pixel, milk, white));
                });
            }
            [Rect { right: middle.left, ..*area }, Rect { left: middle.right, ..*area }]
        } else {
            [*area, Rect::default()]
        };
        let mut line = Vec::new();
        for side in sides {
            let canvas = &mut canvas.clipped(&side);
            if canvas.visible().is_empty() {
                continue;
            }
            let mut path = Path::default();
            path.rounded(*area, radius, radius);
            let mask = path.fill(&canvas.visible());
            canvas.rows(&mask.bounds, |y, first, row| {
                line.resize(row.len(), 0);
                self.wallpaper_row(y, first, &mut line);
                let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
                for ((pixel, &under), &cover) in row.iter_mut().zip(&line).zip(cover) {
                    *pixel = mix(*pixel, mix(under, milk, white), cover.into());
                }
            });
        }
    }

    /// Bild eines Fensters, wie es gerade aussieht, mit durchsichtigen Ecken
    pub fn window_picture(&mut self, id: u32) -> Option<Surface> {
        let at = self.screen_of(&self.find(id)?.frame);
        self.on(at, |own| own.picture_of(id))
    }
    fn picture_of(&mut self, id: u32) -> Option<Surface> {
        let mut cache = core::mem::take(&mut self.cache);
        let image = self.find(id).and_then(|window| {
            let frame = window.frame;
            let mut image = Surface::scaled(frame.width(), frame.height(), self.scale, tone(BORDER))?;
            let mut whole = Canvas::new(&mut image);
            self.window_into(&mut whole.from(-frame.left, -frame.top), &mut cache, window);
            for guest in self.windows.iter().filter(|w| w.is_hosted() && w.outermost() == id && w.has(VISIBLE)) {
                self.layer_into(&mut whole.from(-frame.left, -frame.top).clipped(&guest.seen()), &mut cache, guest);
            }
            let all = image.bounds();
            cut(&mut image, all, if window.is_round() { self.scale.size(WINDOW_RADIUS) } else { 0 });
            Some(image)
        });
        self.cache = cache;
        image
    }

    /// Hier verdeckt das Fenster alles dahinter.
    pub fn solid(window: &Window) -> Rect {
        match window.is_shown() && window.is_opaque() {
            true if window.flying => Rect::default(),
            true if window.is_round() => window.frame.grown(-WINDOW_RADIUS),
            true => window.seen(),
            false => Rect::default(),
        }
    }
    /// Zerlegt `area` so, dass große Teile ganz hinter einem Fenster liegen. Was dort verdeckt ist, zeichnet dann niemand,
    /// auch keinen Schatten. `below` ist die Zahl der Fenster, die noch in Frage kommen.
    fn split(&self, area: Rect, below: usize, depth: u32, pieces: &mut Vec<Rect>) {
        /// Kleinere Teile lohnen sich nicht.
        const LEAST: i64 = 64 * 64;
        const MOST: usize = 48;
        if area.is_empty() {
            return;
        }
        let found = (0..below).rev().map(|at| (at, Self::solid(&self.windows[at]).meet(&area)))
            .find(|(_, inner)| !inner.is_empty() && i64::from(inner.width()) * i64::from(inner.height()) >= LEAST);
        match found {
            Some((at, inner)) if inner != area && depth < 6 && pieces.len() < MOST => {
                pieces.push(inner);
                for rest in glass::beside(&area, &inner) {
                    self.split(rest, at, depth + 1, pieces);
                }
            }
            _ => pieces.push(area),
        }
    }

    /// Wo ein Bildschirm anders aussieht, als er ganz neu gezeichnet aussähe, in seinen echten Punkten, und die beiden Farben am Anfang davon
    #[cfg(feature = "selftest")]
    pub fn stale(&mut self, area: &Rect) -> Option<(Rect, Color, Color)> {
        let old = self.copies();
        let area = area.join(&self.forget_panes());
        self.compose(&area);
        old.iter().enumerate().find_map(|(at, old)| self.on(at, |own| own.differs(old)))
    }
    /// Was gerade auf jedem Bildschirm steht
    #[cfg(feature = "selftest")]
    pub fn copies(&mut self) -> Vec<Surface> {
        (0..self.count_screens()).map(|at| self.on(at, |own| {
            let all = own.image.bounds();
            let mut old = Surface::new(all.width(), all.height(), 0).unwrap();
            old.set_corner((all.left, all.top));
            copy(&own.image, &mut old);
            old
        })).collect()
    }
    #[cfg(feature = "selftest")]
    pub fn differs(&self, old: &Surface) -> Option<(Rect, Color, Color)> {
        let (all, mut found) = (old.bounds(), None);
        for y in all.top..all.bottom {
            let (old, new) = (old.read(y), self.image.read(y));
            // Ganze Zeilen vergleichen sich viel schneller, und fast alle sind gleich.
            if old == new {
                continue;
            }
            for (x, (&old, &new)) in (all.left..).zip(old.iter().zip(new)).filter(|(_, (old, new))| old != new) {
                let (area, ..) = found.get_or_insert((Rect::default(), old, new));
                *area = area.join(&Rect::sized(x, y, 1, 1));
            }
        }
        found
    }
    /// Setzt einen Teil des Bilds neu zusammen.
    #[cfg(feature = "selftest")]
    pub fn compose(&mut self, area: &Rect) {
        self.fit_panes();
        self.assemble([*area].into());
    }
    /// Setzt diese Teile des Bilds neu zusammen, sie überschneiden sich nicht. Liefert sie und was sich dadurch im Glas geändert hat.
    pub fn assemble(&mut self, mut areas: Vec<Rect>) -> Vec<Rect> {
        if areas.is_empty() {
            return areas;
        }
        if self.lock.is_none() {
            self.each(&areas, |own, canvas, cache, area| own.scene_into(canvas, cache, area));
            for more in self.update_panes(&areas) {
                // Nichts zweimal zeichnen, sonst wären Schatten doppelt so dunkel.
                let new = areas.iter().fold(vec![more], |rest, area| rest.iter().flat_map(|one| match one.meet(area) {
                    inner if inner.is_empty() => [*one, inner, inner, inner],
                    inner => glass::beside(one, &inner),
                }).filter(|one| !one.is_empty()).collect());
                self.each(&new, |own, canvas, cache, area| own.scene_into(canvas, cache, area));
                areas.extend(new);
            }
            self.render_motions();
        }
        self.each(&areas, |own, canvas, cache, area| {
            if own.lock.is_some() {
                own.lock_into(&mut canvas.part(&own.area_on(own.view)), cache, own.view);
            } else {
                own.cover_into(canvas, cache, area);
                own.ask_into(canvas, cache);
                own.carried_into(canvas);
            }
        });
        self.warm_into(&areas);
        self.fade_into();
        self.pointer_into(&areas);
        areas
    }
    /// Was gerade auf jedem Bildschirm steht, ohne den Zeiger. `None`: Der Speicher reicht nicht.
    pub fn copies_plain(&mut self) -> Option<Vec<Surface>> {
        let area = [pointer_area(self.pointer)];
        self.fit_panes();
        let kept = core::mem::replace(&mut self.no_pointer, true);
        self.assemble(area.into());
        self.no_pointer = kept;
        self.damage(area[0]);
        (0..self.count_screens()).map(|at| self.on(at, |own| {
            let all = own.image.bounds();
            let mut old = Surface::new(all.width(), all.height(), 0)?;
            old.set_corner((all.left, all.top));
            copy(&own.image, &mut old);
            Some(old)
        })).collect()
    }
    pub fn pointer_into(&mut self, areas: &[Rect]) {
        if self.no_pointer {
            return;
        }
        self.aid_into(areas);
        let (kind, size) = (self.pointer_kind(), self.aid.size());
        let whole = grafik::pointer_area_sized(self.pointer, size);
        for at in 0..self.count_screens() {
            if whole.meet(&self.area_on(at)).is_empty() {
                continue;
            }
            self.turn_to(at);
            for area in areas.iter().filter(|area| !whole.meet(area).is_empty()) {
                self.pointers.draw_sized(&mut Canvas::new(&mut self.image).clipped(area), self.pointer, kind, self.step, size);
            }
        }
        self.turn_to(0);
    }
    /// Zeichnet in jeden dieser Teile, auf jedem Bildschirm das, was auf ihm liegt.
    pub fn each(&mut self, areas: &[Rect], work: impl Fn(&Self, &mut Canvas, &mut TextCache, &Rect)) {
        for at in 0..self.count_screens() {
            let screen = self.area_on(at);
            let mut parts = areas.iter().map(|area| area.meet(&screen)).filter(|part| !part.is_empty()).peekable();
            if parts.peek().is_none() {
                continue;
            }
            self.turn_to(at);
            let (mut image, mut cache) = (core::mem::take(&mut self.image), core::mem::take(&mut self.cache));
            let mut whole = Canvas::new(&mut image);
            parts.for_each(|area| work(self, &mut whole.clipped(&area), &mut cache, &area));
            (self.image, self.cache) = (image, cache);
        }
        self.turn_to(0);
    }

    /// Alles, was durch Glas zu sehen ist
    pub fn scene_into(&self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect) {
        let mut pieces = Vec::new();
        self.split(*area, self.windows.len(), 0, &mut pieces);
        pieces.iter().for_each(|piece| self.desk_into(&mut canvas.clipped(piece), cache, piece));
        self.caret_into(canvas);
        if self.has_glass() {
            part(Stage::Rest, || self.notice_into(canvas, cache));
        }
    }
    /// Hintergrund und Fenster
    fn desk_into(&self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect) {
        // Was ganz hinter einem Fenster liegt, muss niemand zeichnen.
        let first = self.windows.iter().rposition(|w| Self::solid(w).meet(area) == *area);
        if first.is_none() {
            part(Stage::Background, || canvas.rows(area, |y, first, row| self.wallpaper_row(y, first, row)));
            self.shows_into(&mut canvas.part(&self.area_on(self.view)), self.view);
        }
        self.windows_into(canvas, cache, area, first.unwrap_or(0));
    }
    /// Nur die Fenster, ab dem mit dieser Nummer
    pub fn windows_into(&self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, first: usize) {
        for window in &self.windows[first..] {
            if self.day.front == Some(window.id) && Self::solid(window).meet(area) != *area {
                // Ruhiges Bild: Was hinter dem Fenster liegt, tritt zurück.
                canvas.rows(area, |_, _, row| grafik::shade::darken(row, [112, 112, 124]));
            }
            self.snap_into(canvas, window.id);
            if window.is_shown() && !window.flying && !window.area().meet(area).is_empty() {
                if window.is_hosted() {
                    self.layer_into(&mut canvas.clipped(&window.seen()), cache, window);
                } else {
                    self.layer_into(canvas, cache, window);
                }
                self.veil_into(canvas, window);
                if self.camera.busy && window.capture == nt::window::CAPTURE_BLACK {
                    canvas.rounded(&window.frame, if window.is_round() { WINDOW_RADIUS } else { 0 }, 0);
                }
                // Angeheftet: ein Rand in der eigenen Farbe. Auf Aufnahmen gehört er nicht zum Fenster.
                if window.pinned && !self.camera.busy {
                    field(canvas, &window.frame, if window.is_round() { WINDOW_RADIUS } else { 0 }, 2, (grafik::accent(self.tint), 255), (0, 0));
                }
            }
        }
        // Was gerade fliegt, sieht man auf Aufnahmen nicht, sonst wäre auch ein geschütztes Fenster darauf.
        if !self.camera.busy {
            self.flights_into(canvas);
        }
    }
    /// Leiste und alles darüber
    pub fn cover_into(&self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect) {
        self.pills_into(canvas, cache);
        self.care_into(canvas, cache);
        self.loud_into(canvas, cache);
        self.motions_into(canvas);
        for at in (0..self.count_screens()).filter(|&at| !area.meet(&self.bar_reach(at)).is_empty()) {
            part(Stage::Bar, || self.taskbar_into(canvas, cache, at));
        }
        self.launch_hint_into(canvas, cache);
        self.plans_into(canvas);
        part(Stage::Rest, || {
            if !self.has_glass() {
                self.notice_into(canvas, cache);
            }
            self.menu_into(canvas, cache);
            self.popup_into(canvas, cache);
            self.sparks_into(canvas);
        });
    }

    /// Bewegt den Zeiger weiter, solange er ein Ladezeichen zeigt. Liefert, wann das nächste Bild fällig ist.
    pub fn animate(&mut self) -> Option<u64> {
        const PAUSE: u64 = SECOND / 20;
        let now = time::now();
        if !grafik::Pointers::moves(self.pointer_kind()) {
            return None;
        }
        let step = (now / PAUSE % u64::from(grafik::Pointers::STEPS)) as u32;
        if step != self.step {
            self.step = step;
            self.damage(pointer_area(self.pointer));
        }
        Some((now / PAUSE + 1) * PAUSE)
    }

    pub fn pointer_kind(&self) -> u32 {
        if !self.is_open() {
            let text = self.lock.as_ref().is_some_and(|lock| lock.has_text_pointer()) || self.ask.as_ref().is_some_and(|ask| ask.has_text_pointer());
            return if text { CURSOR_TEXT } else { CURSOR_ARROW };
        }
        if self.aid.hides() {
            return CURSOR_NONE;
        }
        let edges = match (self.drag, self.under) {
            (Some(Drag::Resize(_, edges, ..)), _) => edges,
            (None, Hit::Window(_, Part::Edge(edges))) if self.capture == 0 => edges,
            _ => 0,
        };
        match edges {
            0 => {}
            1..=3 => return CURSOR_LEFT_RIGHT,
            4 | 8 | 12 => return CURSOR_UP_DOWN,
            5 | 10 => return CURSOR_DIAGONAL,
            _ => return CURSOR_OTHER_DIAGONAL,
        }
        let id = match self.under {
            // Über fremden Fenstern gilt die festgehaltene Maus nur, solange eine Taste gedrückt ist.
            // Sonst könnte ein Programm den Zeiger überall verstecken.
            Hit::Window(id, _) if self.buttons != 0 || self.process_of(id) == self.process_of(self.capture) => self.capture,
            _ if self.buttons != 0 => self.capture,
            _ => 0,
        };
        let id = match (id, self.under) {
            (0, Hit::Window(id, Part::Client)) => id,
            (id, _) => id,
        };
        match self.find(id).map_or(CURSOR_ARROW, |w| w.cursor) {
            CURSOR_ARROW if self.has_ring() => CURSOR_BUSY,
            cursor => cursor,
        }
    }

    /// Ein durchscheinendes Fenster entsteht streifenweise wie jedes andere und wird dann mit dem gemischt, was vorher
    /// da war. So braucht es keinen großen Speicher am Stück.
    fn layer_into(&self, canvas: &mut Canvas, cache: &mut TextCache, window: &Window) {
        if let Some(sheet) = &window.sheet {
            let ((left, top), (width, height), strip) = (self.corner_on(self.view), self.real_on(self.view), self.strip_on(self.view));
            return canvas.real().rows(&Rect::sized(left, top, width, height), |y, first, row| sheet.lay_on(y - top, first - left + strip, row));
        }
        if window.is_opaque() {
            return self.window_into(canvas, cache, window);
        }
        if window.deep {
            let client = self.scale.rect(&window.client());
            if window.scale != self.scale {
                let mut line = Vec::new();
                return canvas.real().rows(&client, |y, first, row| {
                    line.resize(row.len(), 0);
                    window.image.read_as((window.scale, self.scale), y - client.top, first - client.left, &mut line, true);
                    row.iter_mut().zip(&line).for_each(|(pixel, &over)| *pixel = lay(*pixel, over, window.alpha.into()));
                });
            }
            let part = client.meet(&window.image.bounds().moved(client.left, client.top));
            return canvas.real().rows(&part, |y, first, row| {
                let from = &window.image.read(y - client.top)[(first - client.left) as usize..];
                row.iter_mut().zip(from).for_each(|(pixel, &over)| *pixel = lay(*pixel, over, window.alpha.into()));
            });
        }
        const STRIP: i32 = 32;
        let area = window.area().meet(&canvas.visible());
        let client = self.scale.rect(&window.client());
        let width = self.scale.rect(&area).width().max(0) as usize;
        let mut under = Vec::new();
        for top in (area.top..area.bottom).step_by(STRIP as usize) {
            let strip = Rect { top, bottom: (top + STRIP).min(area.bottom), ..area };
            under.clear();
            // Ohne Speicher ist es eben deckend.
            let room = under.try_reserve_exact(width * self.scale.rect(&strip).height() as usize).is_ok();
            if room {
                canvas.rows(&strip, |_, _, row| under.extend_from_slice(row));
            }
            self.window_into(&mut canvas.clipped(&strip), cache, window);
            let mut under = under.chunks_exact(width);
            canvas.rows(&strip, |y, first, row| {
                let Some(under) = under.next() else { return };
                for (x, (pixel, &under)) in (first..).zip(row.iter_mut().zip(under)) {
                    let gone = window.key == Some(*pixel) && client.contains(x, y);
                    *pixel = if gone { under } else { mix(under, *pixel, window.alpha.into()) };
                }
            });
        }
    }

    fn window_into(&self, canvas: &mut Canvas, cache: &mut TextCache, window: &Window) {
        let frame = window.frame;
        let active = window.id == self.active;
        let round = window.is_round();
        if !window.has(MAXIMIZED) && !window.is_hosted() {
            let (inset, strength) = (if round { WINDOW_RADIUS } else { 0 }, if active { 72 } else { 36 });
            part(Stage::Shadow, || shadow(canvas, frame, inset, strength));
        }
        let (r, real) = (self.corner.side as i32, self.scale.rect(&frame));
        let radius = self.corner.side;
        let corners = [(real.left, real.top), (real.right - r, real.top), (real.left, real.bottom - r),
            (real.right - r, real.bottom - r)].map(|(x, y)| Rect::sized(x, y, r, r));
        let mut under = vec![0; if round { 4 * radius * radius } else { 0 }];
        if round {
            part(Stage::Corners, || for (corner, saved) in corners.iter().zip(under.chunks_exact_mut(radius * radius)) {
                canvas.real().rows(corner, |y, first, row| {
                    let start = (y - corner.top) as usize * radius + (first - corner.left) as usize;
                    saved[start..start + row.len()].copy_from_slice(row);
                });
            });
        }
        self.body_into(canvas, cache, window);
        if round {
            let edge = if window.has(TABS) { tabs::EDGE } else { tone(BORDER) };
            let saved = under.chunks_exact(radius * radius);
            part(Stage::Corners, || for (i, (corner, saved)) in corners.iter().zip(saved).enumerate() {
                canvas.real().rows(corner, |y, first, row| {
                    let down = (y - corner.top) as usize;
                    for (x, pixel) in ((first - corner.left) as usize..).zip(row) {
                        let across = if i % 2 == 0 { x } else { radius - 1 - x };
                        let from_edge = if i < 2 { down } else { radius - 1 - down };
                        *pixel = self.corner.shape(across, from_edge, saved[down * radius + x], *pixel, edge);
                    }
                });
            });
        }
    }
    /// Rahmen und Inhalt eines Fensters, noch mit eckigen Ecken
    pub fn body_into(&self, canvas: &mut Canvas, cache: &mut TextCache, window: &Window) {
        let (frame, active, round) = (window.frame, window.id == self.active, window.is_round());
        if window.has(TABS) {
            part(Stage::Window, || self.tabs_into(&mut canvas.clipped(&frame), cache, window, active));
        } else if window.has(CAPTION) && !window.has(BARE) {
            part(Stage::Window, || self.frame_into(&mut canvas.clipped(&frame), cache, window, active));
        }
        let client = self.scale.rect(&window.client());
        part(Stage::Window, || canvas.real().rows(&client, |y, first, row| {
            if window.scale != self.scale {
                // Es ragt von einem Bildschirm mit anderer Größe herüber. Eine durchsichtige Farbe darf sich mit nichts mischen.
                return window.image.read_as((window.scale, self.scale), y - client.top, first - client.left, row, window.key.is_none());
            }
            let from = &window.image.read(y - client.top)[(first - client.left) as usize..];
            row.copy_from_slice(&from[..row.len()]);
        }));
        if self.is_glaring(window) {
            // So hell wie eine Lampe im Zimmer statt wie ein Scheinwerfer. Alles darin wird gleich viel dunkler, die Schrift bleibt also lesbar.
            let (real, glare) = (self.scale.rect(&frame), grafik::shade::glare(self.day.shade));
            part(Stage::Window, || canvas.real().rows(&real, |_, _, row| grafik::shade::darken(row, glare)));
        }
        if round && window.has(BARE) {
            // Wer die Titelleiste selbst zeichnet, bekommt trotzdem unseren Rand. Browser malen dort sonst nur oben eine Linie, die an den Ecken übersteht.
            part(Stage::Window, || [Rect { bottom: frame.top + 1, ..frame }, Rect { top: frame.bottom - 1, ..frame },
                Rect { right: frame.left + 1, ..frame }, Rect { left: frame.right - 1, ..frame }].iter().for_each(|side| canvas.fill(side, tone(BORDER))));
        }
    }

    /// Schließen-Zeichen außerhalb einer Titelleiste
    pub fn close_sign_into(&self, canvas: &mut Canvas, place: &Rect, lit: bool) {
        if lit {
            canvas.rounded(place, 6, mix(tone(SURFACE), CLOSE_COLOR, 36));
        }
        Button::Close.draw(canvas, false, place, CLOSE_COLOR);
    }

    fn frame_into(&self, canvas: &mut Canvas, cache: &mut TextCache, window: &Window, active: bool) {
        let frame = window.frame;
        if !window.has(MAXIMIZED) {
            let [left, right] = [Rect::new(frame.left, frame.top, frame.left + 1, frame.bottom),
                Rect::new(frame.right - 1, frame.top, frame.right, frame.bottom)];
            canvas.fill(&left, tone(BORDER));
            canvas.fill(&right, tone(BORDER));
            canvas.fill(&Rect::new(frame.left, frame.bottom - 1, frame.right, frame.bottom), tone(BORDER));
        }
        let edge = i32::from(!window.has(MAXIMIZED));
        let title = Rect::new(frame.left + edge, frame.top, frame.right - edge, frame.top + TITLE_BAR);
        let back = window.bar(self.tint);
        canvas.fill(&title, back);
        if back == SURFACE {
            canvas.fill(&Rect { top: title.bottom - 1, ..title }, HAIRLINE);
        }
        if edge == 1 {
            canvas.fill(&Rect { bottom: title.top + 1, ..title }, tone(BORDER));
        }
        let mut end = title.right;
        for (button, area) in window.buttons() {
            end = area.left;
            let this = Hit::Window(window.id, Part::Button(button));
            let pressed = matches!(self.drag, Some(Drag::Press(id, b)) if id == window.id && b == button);
            // Solange ein anderer Knopf gedrückt ist, leuchtet dieser nicht auf.
            let lit = self.under == this && (pressed || self.drag.is_none());
            let color = button.color(active);
            let place = Rect::sized(area.left + 3, title.top + 5, 24, 24);
            if lit {
                // Nur unter dem Zeiger liegt ein zartes Feld dahinter.
                canvas.rounded(&place, 6, mix(back, color, if pressed { 72 } else { 36 }));
            }
            button.draw(canvas, window.has(MAXIMIZED), &place, color);
        }
        let width = end - title.left - 24;
        if width > 0 {
            let y = title.top + (TITLE_BAR - BOLD.line(TITLE_SIZE)) / 2;
            let color = if active { INK } else { MUTED };
            // Auf der hellen Leiste eines fremden Programms bleibt die Schrift dunkel.
            let color = if back == SURFACE { color } else { tone(color) };
            canvas.text_within(cache, &BOLD, TITLE_SIZE, title.left + 14, y, width, &window.title, color);
        }
    }

    /// Bringt das ganze Bild auf alle Bildschirme, wie es ist.
    pub fn show_all(&mut self) {
        self.show(&self.all());
        self.present();
    }
    /// Kopiert einen fertigen Teil in den Bildspeicher.
    fn show(&mut self, area: &Rect) {
        let card = crate::virtio::gpu::active().filter(|_| self.on_card);
        for at in 0..self.count_screens() {
            let part = area.meet(&self.area_on(at));
            if part.is_empty() {
                continue;
            }
            self.turn_to(at);
            let (part, corner) = (self.scale.rect(&part).meet(&self.image.bounds()), self.corner_on(at));
            match card {
                Some(card) => card.show(at.checked_sub(1).map_or(0, |at| self.others[at].output), &self.image, &part, corner),
                None if at == 0 && !part.is_empty() => put(&self.screen, &self.image, &part, (0, 0)),
                None => {}
            }
        }
        self.turn_to(0);
    }
}
/// Bringt einen Teil des Bildes auf den Bildschirm. `place` ist die Ecke des ganzen Bildes, alles muss auf den Bildschirm passen.
pub fn put(screen: &Framebuffer, image: &Surface, area: &Rect, place: (i32, i32)) {
    if screen.base == 0 {
        return;
    }
    let blue_first = screen.bgr == 1;
    for y in area.top..area.bottom {
        let row = image.span(y, area.left, area.right);
        let start = (y + place.1) as usize * screen.stride as usize + (area.left + place.0) as usize;
        let to = unsafe { (screen.base as *mut u32).add(start) };
        if blue_first {
            // Der übliche Fall. Am Stück geht es am schnellsten.
            unsafe { to.copy_from_nonoverlapping(row.as_ptr(), row.len()) };
            continue;
        }
        for (i, &pixel) in row.iter().enumerate() {
            unsafe { to.add(i).write_volatile(pixel.swap_bytes() >> 8) };
        }
    }
}

pub const TITLE_SIZE: i32 = 13;

/// Legt einen Punkt mit eigener Deckkraft (oben, schon malgenommen) auf einen anderen, das Ganze nochmals mit `alpha`.
pub fn lay(under: Color, over: Color, alpha: u32) -> Color {
    let part = |color: Color, shift: u32| color >> shift & 255;
    let own = part(over, 24);
    [0, 8, 16].into_iter().map(|shift| {
        // Heller als seine Deckkraft darf ein Punkt nicht sein, sonst liefe es über.
        let bright = part(over, shift).min(own) * alpha;
        ((bright * 255 + part(under, shift) * (255 * 255 - own * alpha) + 255 * 255 / 2) / (255 * 255)) << shift
    }).sum()
}
