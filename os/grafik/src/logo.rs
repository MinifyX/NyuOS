// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Logo: ein offener Ring, dessen Lücke ein bunter Bogen schließt. Dieselbe Form steht in `logo.svg`.
use crate::{mix, pointer::rainbow, Canvas, Color, Rect};

/// Der Entwurf ist 64 mal 64 groß, die Mitte liegt bei 0. Maße in 1/256 davon
const fn unit(value: i64) -> i64 {
    value * 256
}
const RADIUS: i64 = unit(22);
const HALF: i64 = unit(5);
const DOT: i64 = unit(6);
/// Enden des dunklen Bogens
const DARK: [(i64, i64); 2] = [(-393, -5618), (5618, 393)];
/// Winkel zählen im Uhrzeigersinn von oben, ein voller Kreis ist 65536.
pub const TURN: i64 = 1 << 16;
/// Wo der ruhende bunte Bogen anfängt und wie lang er ist
pub(crate) const REST_ARC: (i64, i64) = (REST.from, REST.length);
/// So weit läuft die Zeit einer Bewegung, siehe `LogoPose`.
pub const LOGO_TIME: i64 = 1024;

pub(crate) fn length(x: i64, y: i64) -> i64 {
    ((x * x + y * y) as u64).isqrt() as i64
}
pub(crate) fn ends((x, y): (i64, i64), ends: [(i64, i64); 2]) -> [i64; 2] {
    ends.map(|end| length(x - end.0, y - end.1))
}
/// Winkel eines Punktes, auf ein Viertelgrad genau
pub(crate) fn angle(x: i64, y: i64) -> i64 {
    let (long, short) = (x.abs().max(y.abs()).max(1), x.abs().min(y.abs()));
    let ratio = short * 4096 / long;
    let part = ratio * 2 + ratio * (4096 - ratio) * 2847 / (4096 * 4096);
    // Erst im rechten oberen Viertel, dann gespiegelt
    let part = if x.abs() > y.abs() { TURN / 4 - part } else { part };
    let half = if y > 0 { TURN / 2 - part } else { part };
    if x < 0 { TURN - half } else { half }
}
/// Sinus mal 4096 nach Bhaskara, auf zwei Tausendstel genau
fn sine(angle: i64) -> i64 {
    let angle = angle.rem_euclid(TURN);
    let half = angle % (TURN / 2);
    let product = half * (TURN / 2 - half);
    let value = 4 * product * 4096 / (5 * (TURN / 2) * (TURN / 2) / 4 - product);
    if angle < TURN / 2 { value } else { -value }
}
/// Stelle auf einem Kreis um 0
pub fn around(angle: i64, radius: i64) -> (i64, i64) {
    (sine(angle) * radius / 4096, -sine(angle + TURN / 4) * radius / 4096)
}
/// Sanft anfahren und bremsen, von 0 bis `LOGO_TIME`
fn ease(time: i64) -> i64 {
    let time = time.clamp(0, LOGO_TIME);
    let part = |time: i64| 4 * time * time * time / (LOGO_TIME * LOGO_TIME);
    if time < LOGO_TIME / 2 { part(time) } else { LOGO_TIME - part(LOGO_TIME - time) }
}

/// Der bunte Bogen und wie weit das ganze Zeichen eingedrückt ist
struct Pose {
    from: i64,
    length: i64,
    /// So viele Farben liegen auf dem Bogen, mal 256. Alle sechs schließen den Kreis ohne Kante.
    colors: i64,
    /// Größe in 4096steln
    scale: i64,
}
const REST: Pose = Pose { from: TURN / 12, length: TURN / 12, colors: 5 * 256, scale: 4096 };

/// Zeichnet es `size` Punkte groß, der Ring in der Farbe `ink`.
pub fn logo(canvas: &mut Canvas, left: i32, top: i32, size: i32, ink: Color) {
    draw(canvas, left, top, size, ink, &REST);
}

/// Wie das bewegte Zeichen gerade aussieht.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct LogoPose {
    /// Eine Runde des Bogens, von 0 bis `LOGO_TIME`, an beiden Enden ruht er: Das vordere Ende zieht einmal herum, das hintere holt auf. Beide laufen nur vorwärts,
    /// dazwischen ist der ganze Ring bunt.
    pub turn: i64,
    /// So weit ist es eingedrückt: 0 gar nicht, `LOGO_TIME` ganz. Unter 0 schwingt es darüber hinaus.
    pub push: i64,
    /// Der ganze Ring ist bunt und so weit gedreht, dann zählt `turn` nicht.
    pub whole: Option<i64>,
    /// So viel fehlt an seiner Größe, `LOGO_TIME` ist alles. Unter 0 ist es größer.
    pub less: i64,
}
pub fn moving_logo(canvas: &mut Canvas, left: i32, top: i32, size: i32, ink: Color, pose: LogoPose) {
    draw(canvas, left, top, size, ink, &posed(pose));
}
fn posed(pose: LogoPose) -> Pose {
    // Jedes Ende braucht drei Fünftel der Zeit, das vordere die ersten, das hintere die letzten.
    let turn = pose.turn.clamp(0, LOGO_TIME);
    let front = ease(turn * 5 / 3) * TURN / LOGO_TIME;
    let back = ease((turn - LOGO_TIME * 2 / 5) * 5 / 3) * TURN / LOGO_TIME;
    let (from, length) = match pose.whole {
        Some(turned) => (REST.from + turned, TURN),
        None => (REST.from + back, (REST.length + front - back).min(TURN)),
    };
    Pose {
        from,
        length,
        colors: REST.colors + (length - REST.length) * 256 / (TURN - REST.length),
        // Ganz eingedrückt ist es ein Achtel kleiner.
        scale: (4096 - pose.push.clamp(-LOGO_TIME, LOGO_TIME * 5 / 4) * 512 / LOGO_TIME) * (LOGO_TIME - pose.less) / LOGO_TIME,
    }
}

/// Dasselbe Zeichen als Mauszeiger: Abstand zur Mitte des dunklen und des bunten Bogens und die Farbe dort. Die Mitte
/// des Rings ist `radius` von 0 entfernt, `turn` läuft wie bei `LogoPose`.
pub(crate) fn logo_at((x, y): (i64, i64), radius: i64, turn: i64) -> (i64, i64, Color) {
    let pose = posed(LogoPose { turn, ..Default::default() });
    let at = (x * RADIUS / radius, y * RADIUS / radius);
    let back = |distance: i64| distance * radius / RADIUS;
    let (bright, color) = colored(at, &pose, around_ends(&pose));
    (back(dark(at)), back(bright), rainbow(color))
}
fn around_ends(pose: &Pose) -> [(i64, i64); 2] {
    [pose.from, pose.from + pose.length].map(|at| around(at, RADIUS))
}
/// Abstand zur Mitte des dunklen Bogens. Er ist alles außer dem Stück zwischen seinen Enden.
fn dark(at: (i64, i64)) -> i64 {
    let gap = DARK[0].0 * at.1 - DARK[0].1 * at.0 > 0 && DARK[1].0 * at.1 - DARK[1].1 * at.0 < 0;
    let [first, last] = ends(at, DARK);
    if gap { first.min(last) } else { (length(at.0, at.1) - RADIUS).abs() }
}
/// Abstand zur Mitte des bunten Bogens und die Stelle im Farbkreis
fn colored(at: (i64, i64), pose: &Pose, tips: [(i64, i64); 2]) -> (i64, i64) {
    let along = (angle(at.0, at.1) - pose.from).rem_euclid(TURN);
    if along <= pose.length {
        return ((length(at.0, at.1) - RADIUS).abs(), along * pose.colors / pose.length);
    }
    let [first, last] = ends(at, tips);
    if first < last { (first, 0) } else { (last, pose.colors) }
}

/// So lange dauert eine Runde beim Laden, in Millisekunden. Im Startknopf ist sie halb so lang.
const LOADING: u64 = 1250;
/// Ladesymbol: Runde um Runde, so lange es dauert. `millis` zählt, seit gewartet wird.
pub fn loading(canvas: &mut Canvas, left: i32, top: i32, size: i32, ink: Color, millis: u64) {
    let turn = (millis % LOADING) as i64 * LOGO_TIME / LOADING as i64;
    moving_logo(canvas, left, top, size, ink, LogoPose { turn, ..Default::default() });
}

/// So stark wird Dunkel gemalt, wenn danach Bunt mit der Deckung `bright` darüber kommt: nur, was Bunt am Ende frei
/// lässt. Voll gemalt schiene es an den geglätteten Kanten als dunkler Rand durch.
pub(crate) fn beneath(dark: u32, bright: u32) -> u32 {
    dark.saturating_sub(bright) * 255 / (255 - bright.min(254))
}
fn draw(canvas: &mut Canvas, left: i32, top: i32, size: i32, ink: Color, pose: &Pose) {
    if size <= 0 || pose.scale <= 0 {
        return;
    }
    let tips = around_ends(pose);
    let scale = canvas.scale();
    let (left, top, size) = (scale.to(left), scale.to(top), scale.size(size));
    let pixels = i64::from(size);
    canvas.real().rows(&Rect::sized(left, top, size, size), |y, first, row| {
        for (x, pixel) in (first..).zip(row) {
            // Mitte des Punktes, im Maß des Entwurfs
            let place = |at: i32, from: i32| {
                ((i64::from(at - from) * 2 + 1) * unit(32) / pixels - unit(32)) * 4096 / pose.scale
            };
            let at = (place(x, left), place(y, top));
            let cover = |distance: i64| (128 + distance * pixels * pose.scale / (64 * 4096)).clamp(0, 255) as u32;
            let (distance, color) = colored(at, pose, tips);
            let bright = cover(HALF - distance);
            *pixel = mix(*pixel, ink, beneath(cover((HALF - dark(at)).max(DOT - length(at.0, at.1))), bright));
            *pixel = mix(*pixel, rainbow(color), bright);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Surface;

    /// Ring rundherum dunkel, oben rechts bunt, dazwischen frei, Ecken und Zwischenraum auch.
    #[test]
    fn logo_shape() {
        for size in [20, 24, 64, 200] {
            let mut image = Surface::new(size, size, 0xffffff).unwrap();
            logo(&mut Canvas::new(&mut image), 0, 0, size, 0);
            let at = |x: i32, y: i32| image.read(y * size / 64)[(x * size / 64) as usize];
            for (x, y) in [(10, 32), (32, 54), (17, 47), (47, 47), (32, 32)] {
                assert_eq!(at(x, y), 0, "{size}: {x}, {y}");
            }
            for (x, y) in [(0, 0), (63, 0), (0, 63), (32, 22), (22, 32)] {
                assert_eq!(at(x, y), 0xffffff, "{size}: {x}, {y}");
            }
            let bright = at(47, 17);
            let parts = [bright >> 16, bright >> 8 & 255, bright & 255];
            assert!(parts.iter().max().unwrap() - parts.iter().min().unwrap() > 90, "{size}: {bright:06x}");
        }
    }
    /// Ist der ganze Ring bunt, macht die Farbe des Rings darunter keinen Unterschied, auch nicht an den Kanten.
    #[test]
    fn nothing_shines_through() {
        for size in [16, 20, 24, 33, 64, 200] {
            let show = |ink, turned| {
                let mut image = Surface::new(size, size, 0xffffff).unwrap();
                moving_logo(&mut Canvas::new(&mut image), 0, 0, size, ink, LogoPose { whole: Some(turned), ..Default::default() });
                (0..size).flat_map(|y| image.read(y).to_vec()).collect::<Vec<_>>()
            };
            for turned in [0, TURN / 7, TURN / 2] {
                let (dark, light) = (show(0, turned), show(0xffffff, turned));
                for (i, (a, b)) in dark.iter().zip(&light).enumerate() {
                    let (x, y) = (i as i32 % size * 2 + 1 - size, i as i32 / size * 2 + 1 - size);
                    // Innen steht der Punkt, der soll dunkel sein.
                    if (x * x + y * y) * 1024 < 121 * size * size {
                        continue;
                    }
                    // Kaum sichtbare Rundungsreste sind erlaubt.
                    let far = [16, 8, 0].map(|part| (a >> part & 255).abs_diff(b >> part & 255));
                    assert!(far.iter().all(|&far| far <= 6), "{size}: {x}, {y}: {a:06x} {b:06x}");
                }
            }
        }
    }
    /// Am Anfang und Ende steht das ruhende Zeichen, mittendrin ist der ganze Ring bunt.
    #[test]
    fn logo_turns() {
        let show = |pose| {
            let mut image = Surface::new(64, 64, 0xffffff).unwrap();
            moving_logo(&mut Canvas::new(&mut image), 0, 0, 64, 0, pose);
            (0..64).flat_map(|y| image.read(y).to_vec()).collect::<Vec<_>>()
        };
        let frame = |time| show(LogoPose { turn: time, ..Default::default() });
        let mut still = Surface::new(64, 64, 0xffffff).unwrap();
        logo(&mut Canvas::new(&mut still), 0, 0, 64, 0);
        let still: Vec<_> = (0..64).flat_map(|y| still.read(y).to_vec()).collect();
        assert!(frame(0) == still && frame(LOGO_TIME) == still);
        let whole = |turned| show(LogoPose { whole: Some(turned), ..Default::default() });
        assert!(whole(0) == whole(TURN) && whole(0) != whole(TURN / 2));
        let places = [(32, 10), (54, 32), (32, 54), (10, 32), (47, 17), (17, 47)];
        for (image, (x, y)) in [frame(LOGO_TIME / 2), whole(TURN / 3)].iter().flat_map(|image| places.map(|at| (image, at))) {
            let color = image[y * 64 + x];
            let parts = [color >> 16, color >> 8 & 255, color & 255];
            assert!(parts.iter().max().unwrap() - parts.iter().min().unwrap() > 90, "{x}, {y}: {color:06x}");
        }
        // Das Ladesymbol ruht zwischen zwei Runden.
        let wait = |millis| {
            let mut image = Surface::new(64, 64, 0xffffff).unwrap();
            loading(&mut Canvas::new(&mut image), 0, 0, 64, 0, millis);
            (0..64).flat_map(|y| image.read(y).to_vec()).collect::<Vec<_>>()
        };
        assert!(wait(0) == still && wait(3 * LOADING) == still && wait(LOADING / 2) != still && wait(400) == wait(LOADING + 400));
        // Eingedrückt bleibt außen mehr frei.
        let count = |frame: Vec<u32>| frame.iter().filter(|&&color| color != 0xffffff).count();
        assert!(count(show(LogoPose { push: LOGO_TIME, ..Default::default() })) < count(still) * 9 / 10);
    }
}
