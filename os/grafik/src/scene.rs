// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Sperrbild ohne alles, was man anklicken kann: Schleier, Ring, Uhr und Datum. Der Kernel zeichnet es damit, die
//! Einstellungen ihre Vorschau, so sieht beides immer gleich aus.
use crate::{mix, passage::Arc, sign::{drawn, Stroke}, theme::TEXT_SIZE, Canvas, Color, Font, GlassRing, Path, Rect, Scale, Surface, TextCache, Veil, BOLD, NORMAL};
use nt::lock::*;

pub struct Scene<'a> {
    pub look: &'a LockLook,
    /// Bildschirm in Punkten
    pub size: (i32, i32),
    pub scale: Scale,
    pub clock: &'a str,
    pub date: &'a str,
    /// Wo im Ring gerade die Farbe liegt
    pub arc: Arc,
    pub part: Stand,
    pub crew: Crew,
}
/// Wer beim Anmelden dasteht. Danach richtet sich, wie viel Platz es braucht.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Crew {
    /// Breite des Namens neben dem Bild
    pub name: i32,
    /// Wer sich anmeldet, tippt seinen Namen ein.
    pub named: bool,
    /// So viele andere stehen zur Auswahl.
    pub others: i32,
    /// Breite von „Jemand anderes“, 0 = steht nicht da
    pub else_wide: i32,
    /// So viel Platz braucht, was gleich unter dem Feld steht: PIN oder Kennwort, oder ein Hinweis. Siehe `WAYS`.
    pub below: i32,
}
/// Was zum Anmelden nötig ist. Alles davon liegt immer ganz auf dem Bildschirm, und nichts liegt auf dem anderen. Bild, Name und Feld
/// zählen ab der Ecke einer gedachten Spalte, siehe `ROW_…`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fixed {
    /// Linke obere Ecke von Bild und Name
    pub person: (i32, i32),
    /// Ecke der Spalte, zu der das Feld gehört
    pub input: (i32, i32),
    /// Ecke der Liste, und so viele Zeilen passen
    pub list: (i32, i32),
    pub rows: i32,
    pub power: (i32, i32),
    /// Die Liste steht unter dem Feld und rückt nach unten, wenn dort eine Meldung kommt.
    pub joined: bool,
    /// Alles steht dort, wo es ohne eigene Wahl hingehört.
    pub usual: bool,
}
/// Wie weit die Teile auf dem Weg von der Uhr zum Anmelden sind, von 0 bis 1024. Uhr und Ring schwingen auch darüber hinaus.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stand {
    pub clock: i32,
    pub ring: i32,
    pub veil: i32,
}
impl Stand {
    /// Alles gleich weit
    pub const fn all(part: i32) -> Self {
        Stand { clock: part, ring: part, veil: part }
    }
}
/// Wo alles steht, in Punkten
pub struct Places {
    pub clock: Rect,
    pub clock_size: i32,
    pub date: (i32, i32),
    pub date_size: i32,
    /// In echten Punkten
    pub ring: Option<GlassRing>,
    pub fixed: Fixed,
}
/// Größe des Bilds und des Felds, und wie weit das Feld unter der Ecke seiner Spalte liegt, ohne und mit Feld für den Namen
pub const FACE: i32 = 76;
pub const FIELD: (i32, i32) = (380, 44);
pub const FIELD_DOWN: [i32; 2] = [98, 178];
/// Unter dem Feld: so weit darunter, so hoch, und so viel Platz braucht es über der Liste
pub const WAYS: (i32, i32, i32) = (14, 36, 50);
/// Zeile in der Liste der anderen
pub const ROW: i32 = 60;
/// Drei Punkte zum Neustarten und Ausschalten
pub const POWER: i32 = 40;
/// Platz unter dem Feld für eine Meldung
const SAID: i32 = 48;
/// So viel bleibt mindestens bis zum Rand.
const MARGIN: i32 = 12;

/// Ziffern sind alle gleich breit, sonst wackelte die Uhr. Die Zeichen stehen etwas enger als im Fließtext.
fn steps<'a>(font: &'static Font, text: &'a str, size: i32) -> impl Iterator<Item = (char, i32, i32)> + 'a {
    text.chars().map(move |c| {
        let (inset, step) = font.steady(c, size);
        (c, inset, step - size * 3 / 100)
    })
}
fn faded(strength: i32, part: i32) -> u32 {
    (strength * part / 1024) as u32
}

impl Scene<'_> {
    fn font(&self) -> &'static Font {
        if self.look.bold != 0 { &BOLD } else { &NORMAL }
    }
    /// Der Entwurf ist 1920 mal 1080 groß.
    fn to(&self, value: i32) -> i32 {
        value * (self.size.0 * 1000 / 1920).min(self.size.1 * 1000 / 1080) / 1000
    }
    pub fn places(&self) -> Places {
        let (look, part, (width, height)) = (self.look, self.part, self.size);
        let to = |value| self.to(value);
        let mix = |a: i32, b: i32, part: i32| a + (b - a) * part / 1024;
        let between = |a: i32, b: i32| mix(a, b, part.clock);
        let ring_between = |a: i32, b: i32| mix(a, b, part.ring);
        // In einer kleinen Vorschau muss niemand etwas lesen.
        let least = |size: i32| if width < 1000 { 1 } else { size };
        let (long, ring) = (look.flags & LOCK_SECONDS != 0, look.flags & LOCK_RING != 0);
        let size = [110, 138, 176][look.size.min(2) as usize];
        let radius = size * 21 / 10;
        // Mit Sekunden muss die Uhr kleiner sein, sonst ragt sie in den Ring.
        let size = if long && ring { size * 3 / 4 } else { size };
        let middle = (look.place[0] as i32 * width / 1000, look.place[1] as i32 * height / 1000);
        let clock_wide = |size: i32| steps(self.font(), self.clock, size).map(|step| step.2).sum::<i32>() + size * 3 / 100;
        let (first_size, first_date) = (to(size).max(least(24)), to((size * 3 / 20).max(22)).max(least(14)));
        let clock_size = between(first_size, to(112)).max(least(24));
        // Mit allem, was darunter steht, bleibt sie auf dem Bildschirm.
        let inside = |top: i32, size: i32, date: i32, own: bool| {
            let high = if look.flags & LOCK_DATE != 0 && !own { size * 113 / 100 + date * 3 / 2 } else { size };
            top.clamp(to(20), (height - high - to(20)).max(to(20)))
        };
        let top = middle.1 - to(size) * if look.flags & LOCK_DATE != 0 { 64 } else { 50 } / 100;
        let top = inside(top, first_size, first_date, self.spot(SPOT_DATE).is_some());
        // Der Weg beginnt dort, wo sie in voller Größe steht. Mit der Breite von jetzt zitterte sie unterwegs.
        let first_wide = clock_wide(first_size);
        let start = (middle.0 - first_wide / 2).clamp(to(40), (width - first_wide - to(40)).max(to(40)));
        let (last_size, last_date) = (to(112).max(least(24)), to(22).max(least(14)));
        let date_size = between(first_date, to(22)).max(least(14));
        let date_wide = NORMAL.width(self.date, first_date);
        let date_start = start + (first_wide - date_wide) / 2;
        // Eigene Stellen, sonst steht beim Anmelden beides links oben.
        let (last, last_date) = match self.spot(SPOT_LOGIN_CLOCK) {
            Some((x, y)) => {
                let wide = clock_wide(last_size);
                let left = (x - wide / 2).clamp(to(40), (width - wide - to(40)).max(to(40)));
                let top = y - last_size * if look.flags & LOCK_DATE != 0 { 64 } else { 50 } / 100;
                ((left, inside(top, last_size, last_date, false)), left + (wide - NORMAL.width(self.date, last_date)) / 2)
            }
            None => ((to(150), to(150)), to(150)),
        };
        let clock = Rect::sized(between(start, last.0), between(top, last.1), clock_wide(clock_size), clock_size);
        let below = clock.top + clock_size * 113 / 100;
        let date = match self.spot(SPOT_DATE) {
            Some((x, y)) => {
                let left = (x - date_wide / 2).clamp(to(20), (width - date_wide - to(20)).max(to(20)));
                (between(left, last_date), between((y - first_date * 7 / 10).clamp(to(20), (height - first_date * 3 / 2 - to(20)).max(to(20))), last.1 + last_size * 113 / 100))
            }
            None => (between(date_start, last_date), below),
        };
        let real = |value: i32| self.scale.to(value);
        let (from, goal) = (self.spot(SPOT_RING).unwrap_or(middle), self.spot(SPOT_LOGIN_RING).unwrap_or((width * 69 / 100, height * 54 / 100)));
        let ring = match (ring, look.flags & LOCK_LOGIN_RING != 0) {
            (false, false) => None,
            (true, false) if part.ring > 512 => None,
            (false, true) if part.ring <= 512 => None,
            (true, true) => Some((ring_between(from.0, goal.0), ring_between(from.1, goal.1), ring_between(to(radius), to(420)))),
            (true, false) => Some((from.0, from.1, to(radius))),
            (false, true) => Some((goal.0, goal.1, to(420))),
        };
        Places {
            clock, clock_size, date_size,
            date,
            ring: ring.map(|(x, y, radius)| GlassRing { center: (real(x), real(y)), radius: real(radius), arc: self.arc }),
            fixed: self.fixed(),
        }
    }
    /// Eigene Stelle eines Teils in Punkten
    fn spot(&self, at: usize) -> Option<(i32, i32)> {
        let [x, y] = self.look.spots[at];
        (x <= 1000 && y <= 1000).then(|| (x as i32 * self.size.0 / 1000, y as i32 * self.size.1 / 1000))
    }
    /// Stellt hin, was zum Anmelden nötig ist. Was auch immer in `look` steht: Am Ende ist alles zu sehen und zu bedienen.
    pub fn fixed(&self) -> Fixed {
        let own = self.stand(true);
        let areas = self.areas(&own);
        let apart = (0..4).all(|a| (0..a).all(|b| areas[a].meet(&areas[b]).is_empty()));
        // Wer gar nichts verschoben hat, bekommt immer die übliche Lage, auch auf einem sehr kleinen Bildschirm.
        if own.usual || !apart || own.rows == 0 && self.crew.others > 0 { self.stand(false) } else { own }
    }
    fn stand(&self, own: bool) -> Fixed {
        let ((width, height), crew) = (self.size, &self.crew);
        let spot = |at: usize| self.spot(at).filter(|_| own);
        // Mitte in Ecke umgerechnet, das Ganze bleibt auf dem Bildschirm.
        let corner = |(x, y): (i32, i32), (wide, high): (i32, i32), more: i32| ((x - wide / 2).clamp(MARGIN, (width - wide - MARGIN).max(MARGIN)),
            (y - high / 2).clamp(MARGIN, (height - high - more - MARGIN).max(MARGIN)));
        let down = FIELD_DOWN[usize::from(crew.named)];
        // Auf einem niedrigen Bildschirm rückt alles höher, damit unter dem, was noch dazukommt, eine Zeile Platz hat.
        let highest = if crew.below > 0 && crew.others > 0 { height - (down + FIELD.1 + crew.below + 40 + ROW + 44) } else { height };
        let column = (self.to(150), (height / 2).min(highest.max(MARGIN)));
        // Hier zählt die Mitte des Bilds. Sonst stünde es bei jedem Namen woanders.
        let person = spot(SPOT_PERSON).map(|(x, y)| (corner((x - FACE / 2 + self.person_size().0 / 2, y), self.person_size(), 0).0, corner((x, y), (FACE, FACE), 0).1));
        // Mit Feld für den Namen gehören beide Felder und ihre Überschriften zusammen.
        let (first, high) = if crew.named { (64, down + FIELD.1 - 64) } else { (down, FIELD.1) };
        let input = spot(SPOT_INPUT).map(|at| corner(at, (FIELD.0, high), SAID + crew.below)).map(|(x, y)| (x, y - first));
        // Gemerkt sind nur Tausendstel. Was untereinander gehört, steht trotzdem genau untereinander.
        let input = input.map(|(x, y)| (person.map(|person| person.0).filter(|left| (left - x).abs() * 500 <= width).unwrap_or(x), y));
        let bottom = input.unwrap_or(column).1 + down + FIELD.1;
        let below = (input.unwrap_or(column).0, bottom + crew.below + 40);
        let fit = |room: i32| (room / ROW).clamp(0, crew.others.max(0));
        let high_of = |rows: i32| if crew.else_wide > 0 { 36 } else { rows * ROW };
        // Unten ist kein Platz mehr für wenigstens drei: Dann steht die Liste daneben.
        let beside = input.is_some() && height - below.1 - 44 < high_of(crew.others.clamp(0, 3));
        let (list, rows) = match spot(SPOT_LIST) {
            Some(at) => {
                let rows = fit(height - 2 * MARGIN);
                (corner(at, (320, high_of(rows)), 0), rows)
            }
            None if beside => {
                let (rows, right) = (fit(height * 2 / 3), below.0 + FIELD.0 + 40);
                let left = if right + 320 + MARGIN <= width { right } else { below.0 - 360 };
                (corner((left + 160, bottom - high_of(rows) / 2), (320, high_of(rows)), 0), rows)
            }
            None => (below, fit(height - below.1 - 44)),
        };
        let power = spot(SPOT_POWER).map(|at| corner(at, (POWER, POWER), 0));
        let usual = person.is_none() && input.is_none() && spot(SPOT_LIST).is_none() && power.is_none();
        Fixed { person: person.unwrap_or(column), input: input.unwrap_or(column), list, rows, power: power.unwrap_or((width - 64, height - 64)), joined: spot(SPOT_LIST).is_none() && !beside, usual }
    }
    /// Ohne Bild steht dort nur eine Überschrift.
    fn person_size(&self) -> (i32, i32) {
        if self.crew.named { (self.crew.name, 60) } else { (FACE + 20 + self.crew.name.min(560), FACE) }
    }
    /// Welche Fläche die vier brauchen, das Feld mit Platz für eine Meldung
    pub fn areas(&self, fixed: &Fixed) -> [Rect; 4] {
        let (crew, down) = (&self.crew, FIELD_DOWN[usize::from(self.crew.named)]);
        let first = if crew.named { 64 } else { down };
        let list = if crew.else_wide > 0 { (crew.else_wide, 36) } else { (320, fixed.rows * ROW) };
        // Rutscht die Liste mit der Meldung, stehen die beiden nie aufeinander.
        let said = if fixed.joined { 0 } else { SAID };
        let person = self.person_size();
        [Rect::sized(fixed.person.0, fixed.person.1, person.0, person.1), Rect::sized(fixed.input.0, fixed.input.1 + first, FIELD.0, down + FIELD.1 - first + crew.below + said),
            Rect::sized(fixed.list.0, fixed.list.1, list.0, list.1), Rect::sized(fixed.power.0, fixed.power.1, POWER, POWER)]
    }
    /// Wie stark Uhr und Datum gerade zu sehen sind, von 0 bis 255
    pub fn shown(&self) -> [i32; 2] {
        let (flags, part) = (self.look.flags, self.part.clock.clamp(0, 1024));
        let date = flags & LOCK_DATE != 0;
        let login = flags & LOCK_LOGIN_CLOCK != 0;
        [(flags & LOCK_NO_CLOCK == 0, login), (date, date && login)].map(|(first, last)| match (first, last) {
            (true, true) => 255,
            (false, false) => 0,
            (true, false) => (1024 - part) * 255 / 1024,
            (false, true) => part * 255 / 1024,
        })
    }
    /// Schleier über dem Hintergrund, damit die Schrift lesbar bleibt
    pub fn veil(&self, canvas: &mut Canvas, light: bool) {
        let (places, part) = (self.places(), self.part.veil.clamp(0, 1024));
        let back = if light { 0xffffff } else { 0x0a0b20 };
        let to = |value: i32| self.scale.to(self.to(value));
        let (shown, clock) = (1024 - part, self.scale.rect(&places.clock));
        let middle = ((clock.left + clock.right) / 2, (clock.top + clock.bottom) / 2 + clock.height() / 6);
        let outer = if self.look.flags & LOCK_RING != 0 { places.ring.map_or(to(620), |ring| ring.radius * 11 / 10) } else { to(620).max(clock.width()) };
        // Steht das Anmelden woanders, kommt der Schleier dorthin mit.
        let login = faded(if light { 178 } else { 173 }, part);
        let login = match self.spot(SPOT_INPUT).or(self.spot(SPOT_PERSON)) {
            Some((x, y)) => Veil::Around { center: (self.scale.to(x), self.scale.to(y)), inner: to(200), outer: to(900), strength: login },
            None => Veil::Left { inner: to(300), outer: to(1150), strength: login },
        };
        let veils = [
            login,
            Veil::All { strength: faded(if light { 13 } else { 41 }, shown) },
            Veil::Around { center: middle, inner: to(120), outer, strength: faded(if light { 158 } else { 112 }, shown) },
        ];
        // Was nicht zu sehen ist, wird auch nicht gerechnet.
        Veil::draw(&veils[usize::from(part == 0)..if shown > 0 { 3 } else { 1 }], canvas, back);
    }
    /// Uhr und Datum zusammen, in Punkten
    pub fn words(&self) -> Rect {
        let places = self.places();
        if self.look.flags & LOCK_DATE == 0 || self.spot(SPOT_DATE).is_some() && self.part.clock < 512 {
            return places.clock;
        }
        places.clock.join(&self.date_area())
    }
    pub fn date_area(&self) -> Rect {
        let places = self.places();
        Rect::sized(places.date.0, places.date.1, NORMAL.width(self.date, places.date_size), NORMAL.line(places.date_size))
    }
    /// Farbe der Uhr und des Kleingedruckten
    pub fn inks(light: bool) -> (Color, Color) {
        if light { (crate::theme::INK, 0x3d3c44) } else { (0xffffff, 0xe9e9f0) }
    }
    pub fn clock(&self, canvas: &mut Canvas, cache: &mut TextCache, light: bool) {
        let (places, (ink, _), font) = (self.places(), Self::inks(light), self.font());
        let (size, mut x) = (places.clock_size, places.clock.left);
        let y = places.clock.top + (size - font.line(size)) / 2;
        for (c, inset, step) in steps(font, self.clock, size) {
            canvas.text(cache, font, size, x + inset, y, c.encode_utf8(&mut [0; 4]), ink);
            x += step;
        }
    }
    pub fn date(&self, canvas: &mut Canvas, cache: &mut TextCache, light: bool) {
        let places = self.places();
        canvas.text(cache, &NORMAL, places.date_size, places.date.0, places.date.1, self.date, Self::inks(light).1);
    }
}
/// Ein Feld, das nur mit `amount` von 255 deckt
pub fn pale(canvas: &mut Canvas, area: &Rect, radius: i32, color: Color, amount: u32) {
    let (area, radius) = (canvas.scale().rect(area), canvas.scale().size(radius));
    let mut path = Path::default();
    path.rounded(area, radius, radius);
    let canvas = &mut canvas.real();
    let mask = path.fill(&canvas.visible());
    canvas.rows(&mask.bounds, |y, first, row| {
        let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
        row.iter_mut().zip(cover).for_each(|(pixel, &cover)| *pixel = mix(*pixel, color, u32::from(cover) * amount / 255));
    });
}
/// Breite von „PIN“ oder „Kennwort“ unter dem Feld
pub fn way_width(name: &str) -> i32 {
    46 + NORMAL.width(name, TEXT_SIZE)
}
/// Einer dieser Knöpfe mit seinem Zeichen. `on`: gewählt, und die Maus oder der Rahmen ist da
pub fn way(canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, (strokes, name): (&[Stroke], &str), (on, lit): (bool, bool), light: bool, accent: Color) {
    let radius = area.height() / 2;
    if on {
        // Ein Ring darum, mit etwas Abstand
        canvas.rounded(&area.grown(3), radius + 3, if light { accent } else { 0xe8e6ee });
        canvas.rounded(&area.grown(1), radius + 1, if light { 0xffffff } else { 0x2a2b48 });
    }
    pale(canvas, area, radius, 0xffffff, match (light, lit) {
        (true, false) => 255,
        (true, true) => 200,
        (false, false) => 31,
        (false, true) => 62,
    });
    let ink = Scene::inks(light).0;
    drawn(canvas, strokes, area.left + 11, area.top + (area.height() - 16) / 2, 16, ink, 18);
    canvas.text(cache, &NORMAL, TEXT_SIZE, area.left + 33, area.top + (area.height() - NORMAL.line(TEXT_SIZE)) / 2, name, ink);
}
/// So unruhig ist ein Bild an dieser Stelle: der mittlere Unterschied zwischen Nachbarn in 256steln einer Stufe
pub fn detail(image: &Surface, area: &Rect) -> u32 {
    let area = area.meet(&image.bounds());
    let (mut sum, mut count) = (0u64, 0u64);
    let gray = |color: Color| ((color >> 16 & 255) * 54 + (color >> 8 & 255) * 183 + (color & 255) * 19) as i32;
    for y in area.top..area.bottom - 1 {
        let (row, below) = (image.read(y), image.read(y + 1));
        for x in area.left as usize..(area.right - 1).max(area.left) as usize {
            let here = gray(row[x]);
            sum += u64::from(here.abs_diff(gray(row[x + 1])) + here.abs_diff(gray(below[x])));
            count += 1;
        }
    }
    (sum / count.max(1)) as u32
}
/// Farbe einer Zeile, wenn statt eines Bilds nur ein Verlauf dahinter liegt
pub fn sky(colors: [Color; 2], y: i32, height: i32) -> Color {
    crate::mix(colors[0], colors[1], (y * 255 / height.max(1)) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_looks_like_the_screen() {
        for flags in 0..64 {
            let look = LockLook { flags, size: flags % 3, bold: flags & 1, place: [flags * 16 % 1001, flags * 100 % 1001], ..LockLook::FIRST };
            for part in [Stand::all(0), Stand::all(1024)] {
                let at = |size| Scene { look: &look, size, scale: Scale::ONE, clock: "20:47:05", date: "Mittwoch, 23. Dezember", arc: Arc::REST, part, crew: Crew::default() }.places();
                let (large, small) = (at((1920, 1080)), at((480, 270)));
                let near = |a: i32, b: i32| (a - 4 * b).abs() <= 36; // Kleine Ziffern sind auf ganze Punkte gerundet.
                assert!(near(large.clock.left, small.clock.left) && near(large.clock.top, small.clock.top), "{flags} {part:?}: {:?} {:?}", large.clock, small.clock);
                assert_eq!(large.ring.is_some(), small.ring.is_some());
                assert!(large.ring.zip(small.ring).is_none_or(|(a, b)| near(a.radius, b.radius) && near(a.center.0, b.center.0) && near(a.center.1, b.center.1)));
                assert!(large.clock.left >= 0 && large.clock.right <= 1920, "Die Uhr ragt hinaus");
            }
        }
    }

    /// Was auch immer gespeichert ist: Alles zum Anmelden ist ganz zu sehen, und nichts verdeckt etwas anderes.
    #[test]
    fn login_is_always_usable() {
        let mut seed = 1u32;
        let mut random = |below: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 8) % below
        };
        let mut moved = 0;
        for round in 0..200_000 {
            let mut look = LockLook::FIRST;
            for spot in &mut look.spots {
                // Auch, was der Kernel gar nicht erst annimmt
                *spot = match random(8) {
                    0..=4 => [random(1001), random(1001)],
                    5 => [AUTO; 2],
                    6 => [0, 1000],
                    _ => [random(u32::MAX), random(4000)],
                };
            }
            let others = random(9) as i32;
            let crew = Crew { name: random(900) as i32, named: round % 5 == 0, others: if round % 5 == 0 { 0 } else { others }, else_wide: if round % 7 == 0 { 120 } else { 0 }, below: [0, WAYS.2, 66][round as usize % 3] };
            let crew = if crew.else_wide > 0 { Crew { others: 0, ..crew } } else { crew };
            for size in [(1920, 1080), (1280, 800), (1024, 768), (3440, 1440)] {
                let scene = Scene { look: &look, size, scale: Scale::ONE, clock: "20:47", date: "", arc: Arc::REST, part: Stand::all(1024), crew };
                let fixed = scene.places().fixed;
                let areas = scene.areas(&fixed);
                moved += u32::from(!fixed.usual);
                assert!(crew.others == 0 || fixed.rows > 0, "{size:?} {crew:?}: niemand anderes zu wählen");
                for (i, area) in areas.iter().enumerate().filter(|(_, area)| !area.is_empty()) {
                    // Ein sehr langer Name ragte auf einem schmalen Bildschirm schon immer hinaus, er wird gekürzt.
                    assert!(area.left >= 0 && area.top >= 0 && area.right <= size.0.max(area.left + 700) && area.bottom <= size.1, "{size:?} {i}: {areas:?}");
                    assert!(areas[..i].iter().all(|other| other.meet(area).is_empty()), "{size:?}: {areas:?}");
                }
            }
        }
        // Auch auf dem kleinsten Bildschirm ist mit PIN und Kennwort noch jemand anderes zu wählen.
        for below in [0, WAYS.2, 66] {
            let scene = Scene { look: &LockLook::FIRST, size: (800, 600), scale: Scale::ONE, clock: "20:47", date: "", arc: Arc::REST, part: Stand::all(1024), crew: Crew { name: 200, others: 3, below, ..Crew::default() } };
            let fixed = scene.places().fixed;
            let areas = scene.areas(&fixed);
            assert!(fixed.rows > 0 && areas.iter().all(|area| area.top >= 0 && area.bottom <= 600) && areas[1].meet(&areas[2]).is_empty(), "{below}: {fixed:?} {areas:?}");
        }
        assert!(moved > 100_000, "Eigene Stellen gelten fast nie: {moved}");
    }
    /// Verkleinert steht alles an derselben Stelle.
    #[test]
    fn small_copy_matches() {
        let look = LockLook { spots: [[300, 700]; SPOTS], ..LockLook::FIRST };
        for percent in [40, 60, 73] {
            let at = |scale| Scene { look: &look, size: (1920, 1080), scale, clock: "20:47", date: "Mittwoch", arc: Arc::REST, part: Stand::all(0), crew: Crew::default() }.places();
            let (large, small) = (at(Scale::ONE), at(Scale::small(percent)));
            assert_eq!(large.clock, small.clock);
            assert!((large.ring.unwrap().radius * percent / 100 - small.ring.unwrap().radius).abs() <= 1);
        }
    }
}
