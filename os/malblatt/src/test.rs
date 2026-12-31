// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{brush, change, file::{self, Kind}, hue, paint::{Layer, Painting, Shape, Symmetry}, pixel::{ink, plain, Mode}, state::{Act, Job, Side, Slider, State, Tool}, view};
use grafik::{Rect, Scale, Surface, TextCache};
use std::{format, vec, vec::Vec};

/// Mit `EDITOR_BILDER` entstehen Bilder zum Ansehen, mit `DUNKEL` dunkel.
fn show(image: &Surface, name: &str) {
    if let Ok(folder) = std::env::var("EDITOR_BILDER") {
        let bounds = image.bounds();
        let mut out = format!("P6\n{} {}\n255\n", bounds.width(), bounds.height()).into_bytes();
        (0..bounds.height()).for_each(|y| image.read(y).iter().for_each(|&pixel| out.extend([pixel >> 16, pixel >> 8, pixel].map(|part| part as u8))));
        std::fs::write(format!("{folder}/{name}.ppm"), out).unwrap();
    }
}
fn at(x: i32, y: i32) -> (i32, i32) {
    (x << 8 | 128, y << 8 | 128)
}
fn color(painting: &Painting, x: i32, y: i32) -> u32 {
    plain(painting.flat()[(y * painting.size().0 + x) as usize])
}
fn line(painting: &mut Painting, kind: usize, tint: u32, wide: i32, points: &[(i32, i32)]) {
    painting.stroke(&brush::kinds()[kind], tint, wide << 8, 0, false, at(points[0].0, points[0].1), 1000, 5);
    points[1..].iter().for_each(|&(x, y)| painting.drag(at(x, y), Some(1000)));
    painting.finish();
}
/// Etwas mit allem: Ebenen, halb Durchsichtiges und eine andere Mischart
fn rich() -> Painting {
    let mut painting = file::blank((160, 100));
    painting.add();
    line(&mut painting, 0, 0xd92d44, 12, &[(20, 20), (140, 80)]);
    painting.add();
    painting.set(2, |layer| (layer.mode, layer.name, layer.locked, layer.clipped) = (Mode::Darken, "Töne & <Licht>".into(), true, true));
    painting.fill(0x2f8fe0, at(5, 5));
    painting.set(2, |layer| layer.locked = false);
    painting.fill(0x2f8fe0, at(5, 5));
    painting.set_strong(60);
    painting
}

#[test]
fn colors_and_hues() {
    for color in (0..1 << 24).step_by(4099) {
        let back = hue::color(hue::hue(color, 0));
        assert!((0..3).all(|part| (back >> (8 * part) & 255).abs_diff(color >> (8 * part) & 255) <= 2), "{color:06x} {back:06x}");
    }
    assert_eq!(hue::fitting(hue::hue(0xff0000, 0))[0], 0x00ffff);
}
#[test]
fn strokes_and_back() {
    let mut painting = file::blank((200, 120));
    let start = painting.flat().to_vec();
    let mut states = vec![start.clone()];
    for kind in 0..brush::BUILT_IN {
        let y = 10 + 11 * kind as i32;
        line(&mut painting, kind, 0x203040, 8, &[(10, y), (90, y + 3), (190, y)]);
        assert_ne!(painting.flat(), &states[kind][..], "Pinsel {kind} malt nichts");
        states.push(painting.flat().to_vec());
    }
    for state in states.iter().rev().skip(1) {
        painting.undo();
        assert!(painting.flat() == &state[..]);
    }
    assert!(!painting.has_back());
    states.iter().skip(1).for_each(|state| { painting.redo(); assert!(painting.flat() == &state[..]); });
    // Ein abgebrochener Zug lässt nichts zurück.
    let before = painting.flat().to_vec();
    painting.shape(Shape::Ellipse, 0xff0000, 5 << 8, at(20, 20));
    painting.drag(at(150, 100), None);
    painting.cancel();
    assert!(painting.flat() == &before[..]);
}
/// Eine schnelle Maus meldet nur alle paar Zentimeter, wo sie ist. Der Strich darf trotzdem keine Ecken haben.
#[test]
fn fast_strokes_are_round() {
    const INK: usize = 1;
    for smooth in [0, 45] {
        let mut painting = file::blank((400, 400));
        let place = |turn: i64| {
            let (x, y) = grafik::around(turn * grafik::TURN / 12, 150 * 256);
            (200 * 256 + x as i32, 200 * 256 + y as i32)
        };
        painting.stroke(&brush::kinds()[INK], 0, 6 << 8, smooth, false, place(0), 1000, 5);
        (1..=36).for_each(|turn| painting.drag(place(turn), Some(1000)));
        painting.finish();
        // Mittlerer Abstand von der Mitte in jeder Richtung, eine Ecke stünde weiter außen als die Seite daneben.
        let mut rays = Vec::new();
        for turn in 0..240i64 {
            // Die erste Runde zieht sich noch von außen hinein, gemessen wird innen.
            let dark = (60..200i64).find(|&far| {
                let (x, y) = grafik::around(turn * grafik::TURN / 240, far * 256);
                color(&painting, 200 + (x >> 8) as i32, 200 + (y >> 8) as i32) & 255 < 128
            });
            rays.push(dark.unwrap());
        }
        // Am Ende läuft er zur Maus hin aus, dort ist er mit Absicht nicht rund.
        let middle = &rays[20..220];
        let (least, most) = (middle.iter().min().unwrap(), middle.iter().max().unwrap());
        // Zwölf gerade Stücke ergäben 5 Punkte Unterschied.
        assert!(most - least <= 2, "{smooth}: {least} bis {most}");
        if let Ok(folder) = std::env::var("EDITOR_BILDER") {
            let mut out = b"P6\n400 400\n255\n".to_vec();
            painting.flat().iter().for_each(|&ink| { let c = plain(ink); out.extend([(c >> 16) as u8, (c >> 8) as u8, c as u8]) });
            std::fs::write(format!("{folder}/rund{smooth}.ppm"), out).unwrap();
        }
    }
}
#[test]
fn layers_mix() {
    let mut painting = file::blank((40, 40));
    painting.add();
    painting.fill(0xff0000, at(3, 3));
    assert_eq!(color(&painting, 20, 20), 0xffff0000);
    painting.set_strong(50);
    assert!((0x7d..=0x82).contains(&(color(&painting, 20, 20) & 255)), "{:x}", color(&painting, 20, 20));
    painting.set(0, |layer| layer.shown = false);
    assert!((0x7e..=0x81).contains(&(color(&painting, 20, 20) >> 24)));
    assert!(painting.is_clear());
    painting.set(0, |layer| layer.shown = true);
    painting.merge(1);
    assert_eq!(painting.layers().len(), 1);
    painting.undo();
    assert_eq!(painting.layers().len(), 2);
    painting.raise(1, false);
    assert_eq!((painting.now(), color(&painting, 9, 9)), (0, 0xffffffff));
}
#[test]
fn whole_picture() {
    let mut painting = file::blank((60, 30));
    painting.shape(Shape::Line, 0x000000, 4 << 8, at(2, 2));
    painting.drag(at(20, 2), None);
    painting.finish();
    let dark = |painting: &Painting, x, y| color(painting, x, y) & 255 < 100;
    assert!(dark(&painting, 10, 2));
    painting.turn();
    assert!(painting.size() == (30, 60) && dark(&painting, 27, 10));
    painting.mirror(true, false);
    assert!(dark(&painting, 2, 10));
    painting.crop(&Rect::sized(0, 5, 20, 20));
    assert!(painting.size() == (20, 20) && dark(&painting, 2, 5));
    painting.resize((40, 40), true);
    assert!(painting.size() == (40, 40) && dark(&painting, 4, 10));
    (0..4).for_each(|_| painting.undo());
    assert!(painting.size() == (60, 30) && dark(&painting, 10, 2));
    // Gespiegelt gemalt
    painting.symmetry = Symmetry::Four;
    line(&mut painting, 1, 0x000000, 3, &[(5, 8), (12, 8)]);
    assert!([(9, 8), (50, 8), (9, 21), (50, 21)].iter().all(|&(x, y)| dark(&painting, x, y)));
}
#[test]
fn files() {
    let painting = rich();
    let plains = |painting: &Painting| painting.flat().iter().map(|&one| plain(one)).collect::<Vec<_>>();
    let ora = file::write(&painting, Kind::Layers, 0).unwrap();
    assert_eq!(&ora[30..54], b"mimetypeimage/openraster");
    let back = file::read(&ora).unwrap();
    assert_eq!((back.size(), back.layers().len()), (painting.size(), 3));
    for (one, other) in painting.layers().iter().zip(back.layers()) {
        assert!(one.name == other.name && one.shown == other.shown && one.strong == other.strong && one.mode == other.mode && one.locked == other.locked && one.clipped == other.clipped, "{} {}", other.name, other.strong);
        assert!(one.inks.iter().zip(other.inks.iter()).all(|(&one, &other)| (0..4).all(|part| (one >> (8 * part) & 255).abs_diff(other >> (8 * part) & 255) <= 1)));
    }
    let png = file::read(&file::write(&painting, Kind::Png, 0).unwrap()).unwrap();
    assert!(plains(&png) == plains(&painting));
    let bmp = file::read(&file::write(&painting, Kind::Bmp, 0).unwrap()).unwrap();
    assert!(plains(&bmp) == plains(&painting));
    let jpeg = file::read(&file::write(&painting, Kind::Jpeg, 0).unwrap()).unwrap();
    assert!(jpeg.size() == painting.size());
    // Durchsichtiges bleibt durchsichtig.
    let clear = Painting::new((3, 2), vec![Layer::new("".into(), vec![0, ink(0xff0000, 128), ink(0x00ff00, 255), 0, 0, ink(0x0000ff, 10)])]);
    let again = file::read(&file::write(&clear, Kind::Png, 0).unwrap()).unwrap();
    assert_eq!(again.flat(), clear.flat());
    // Kaputte Dateien stürzen nicht ab.
    for (at, data) in [ora, file::write(&painting, Kind::Bmp, 0).unwrap()].into_iter().enumerate() {
        for cut in (0..data.len()).step_by(data.len() / 60 + 1) {
            _ = file::read(&data[..cut]);
            let mut bad = data.clone();
            bad[cut] ^= 0x5a + at as u8;
            _ = file::read(&bad);
        }
    }
    assert!(file::read(b"").is_none() && file::read(b"BM").is_none() && file::kind_of("a.JPEG") == Some(Kind::Jpeg));
}
#[test]
fn cleaning() {
    let mut painting = file::blank((80, 80));
    painting.shape(Shape::Frame, 0x000000, 6 << 8, at(20, 20));
    painting.drag(at(60, 60), None);
    painting.finish();
    painting.cut_out();
    assert_eq!(color(&painting, 2, 2) >> 24, 0);
    assert_eq!(color(&painting, 40, 40), 0xffffffff);
    painting.undo();
    painting.set_filter([50, 100, 100, 0]);
    let shown = color(&painting, 2, 2) & 255;
    assert!((120..=136).contains(&shown), "{shown}");
    painting.set_filter(change::PLAIN);
    assert_eq!(color(&painting, 2, 2), 0xffffffff);
    painting.set_filter([100, 100, 100, 8]);
    painting.take_filter();
    painting.undo();
    assert_eq!(color(&painting, 20, 40), 0xff000000);
}

struct Window {
    state: State,
    image: Surface,
    cache: TextCache,
    scale: Scale,
}
impl Window {
    fn new(size: (i32, i32), percent: i32) -> Self {
        grafik::set_shade(if std::env::var("DUNKEL").is_ok() { grafik::shade::DARK } else { 0 });
        let scale = Scale::small(percent);
        let mut window = Window { state: State::default(), image: Surface::new(scale.size(size.0), scale.size(size.1), 0).unwrap(), cache: TextCache::new(), scale };
        window.state.base.front = true;
        window.draw();
        window
    }
    fn draw(&mut self) {
        self.state.base.scale = self.scale;
        self.state.draw(&mut self.image, &mut self.cache);
        // Einmal mehr, falls ein Schein oder Übergang noch läuft
        self.state.base.tick += 1000;
        self.state.draw(&mut self.image, &mut self.cache);
    }
    fn click(&mut self, act: Act) {
        let area = self.state.base.area_of(act).unwrap_or_else(|| panic!("{act:?} ist nicht zu sehen"));
        let (x, y) = (self.scale.size((area.left + area.right) / 2), self.scale.size((area.top + area.bottom) / 2));
        self.state.press(x, y);
        self.state.release(x, y);
        self.draw();
    }
    /// Stellen in Tausendsteln des Bilds
    fn pull(&mut self, points: &[(i32, i32)]) {
        let size = self.state.painting.size();
        let to = |state: &State, (x, y): (i32, i32)| (state.origin.0 + size.0 * x / 1000 * state.percent / 100, state.origin.1 + size.1 * y / 1000 * state.percent / 100);
        let first = to(&self.state, points[0]);
        self.state.press(first.0, first.1);
        for pair in points.windows(2) {
            for step in 1..=12 {
                self.state.base.tick += 8;
                let place = to(&self.state, (pair[0].0 + (pair[1].0 - pair[0].0) * step / 12, pair[0].1 + (pair[1].1 - pair[0].1) * step / 12));
                self.state.hover(place.0, place.1);
            }
        }
        let last = to(&self.state, points[points.len() - 1]);
        self.state.release(last.0, last.1);
        self.draw();
    }
}
#[test]
fn window() {
    let mut window = Window::new(view::SIZE, 100);
    window.state.open(file::blank((1280, 720)), "Fuchs im Schnee");
    window.draw();
    // Himmel, Berg, Sonne und ein paar Halme
    window.state.color = 0x2f8fe0;
    window.click(Act::Tool(Tool::Gradient));
    window.pull(&[(500, 0), (500, 700)]);
    window.click(Act::Side(Side::Layers));
    window.click(Act::AddLayer);
    window.click(Act::Color(0x1f9d76));
    window.click(Act::Tool(Tool::Brush));
    window.click(Act::Tool(Tool::Brush));
    window.state.wide = 24;
    for (at, tint) in [(0, 0x1f9d76), (1, 0x4f6bd8), (2, 0xe8628f), (3, 0x8a5a3b), (4, 0xd92d44), (5, 0x1b1a1f)] {
        window.state.brush = 2 + at as usize;
        window.state.set_color(tint);
        window.pull(&[(60, 900 - 110 * at), (300, 760 - 110 * at), (600, 880 - 110 * at), (940, 700 - 90 * at)]);
    }
    window.click(Act::Color(0xf2b705));
    window.click(Act::Tool(Tool::Ellipse));
    window.pull(&[(760, 80), (900, 300)]);
    window.draw();
    show(&window.image, "1");
    window.click(Act::Side(Side::Layers));
    window.click(Act::AddLayer);
    window.click(Act::Tool(Tool::Text));
    window.pull(&[(120, 200), (120, 200)]);
    "Hallo Mini".chars().for_each(|c| window.state.letter(c));
    window.draw();
    assert!(window.state.pressed(0xd, false, false, false));
    window.click(Act::More(2));
    window.click(Act::Clip(2));
    window.draw();
    show(&window.image, "2");
    window.click(Act::Side(Side::Colors));
    window.click(Act::Keep);
    window.click(Act::Wheel);
    show(&window.image, "3");
    window.click(Act::Side(Side::Filter));
    window.state.painting.set_filter([110, 130, 40, 0]);
    window.click(Act::Symmetries);
    window.draw();
    show(&window.image, "4");
    window.state.pressed(0x1b, false, false, false);
    window.click(Act::Side(Side::Filter));
    window.click(Act::Picture);
    show(&window.image, "5");
    window.click(Act::Side(Side::Size));
    show(&window.image, "6");
    window.click(Act::Resize);
    let kept = window.state.kept();
    let mut other = State::default();
    other.restore(&kept);
    assert_eq!(other.kept(), kept);
    window.state.pressed(0x53, true, false, false);
    assert!(window.state.jobs.contains(&Job::Save) && window.state.is_changed());
}
#[test]
fn small_windows() {
    for (size, percent, name) in [(view::LEAST, 100, "7"), (view::SIZE, 150, "8")] {
        let mut window = Window::new(size, percent);
        window.click(Act::Tool(Tool::Pen));
        for side in [Side::Brushes, Side::Layers, Side::Colors, Side::Filter, Side::Size] {
            window.state.side = Some(side);
            window.draw();
        }
        window.state.side = Some(Side::Brushes);
        window.state.painting.symmetry = Symmetry::Circle;
        window.pull(&[(200, 200), (300, 300), (420, 250)]);
        show(&window.image, name);
        assert!(window.state.value(Slider::Wide) == 7);
    }
    // Ganz nah heran, mit Kästchen und Raster
    let mut window = Window::new(view::LEAST, 100);
    window.state.open(Painting::new((32, 32), vec![Layer::new("Ebene 1".into(), vec![0; 1024])]), "");
    window.draw();
    window.state.brush = brush::kinds().iter().position(|kind| kind.form == brush::Form::Blocks).unwrap();
    window.state.wide = 2;
    window.click(Act::Tool(Tool::Brush));
    window.pull(&[(200, 200), (800, 800)]);
    show(&window.image, "9");
}
