// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{card, pick::{self, Choice, Kind, Pick, Taken}, png, sheet::{Brush, Sheet, Tool}, state::{Act, Job, Past, State}};
use grafik::{Canvas, Pixels, Rect, Scale, Surface, TextCache, BOLD, NORMAL};
use std::{format, string::ToString, vec::Vec};

/// Mit `EDITOR_BILDER` entstehen Bilder zum Ansehen, mit `DUNKEL` dunkel.
fn show(image: &Surface, name: &str) {
    if let Ok(folder) = std::env::var("EDITOR_BILDER") {
        let bounds = image.bounds();
        let mut out = format!("P6\n{} {}\n255\n", bounds.width(), bounds.height()).into_bytes();
        (0..bounds.height()).for_each(|y| image.read(y).iter().for_each(|&pixel| out.extend([pixel >> 16, pixel >> 8, pixel].map(|part| part as u8))));
        std::fs::write(format!("{folder}/{name}.ppm"), out).unwrap();
    }
}
fn shade() {
    grafik::set_shade(if std::env::var("DUNKEL").is_ok() { grafik::shade::DARK } else { 0 });
}
/// Etwas, das wie ein Bildschirm aussieht
fn screen(width: i32, height: i32) -> Surface {
    let mut image = Surface::new(width, height, 0).unwrap();
    for y in 0..height {
        image.row(y).iter_mut().enumerate().for_each(|(x, pixel)| *pixel = grafik::mix(0x2b3a8c, 0xd9dcf2, ((x as i32 * 120 / width) + (y * 130 / height)) as u32));
    }
    let mut cache = TextCache::new();
    let mut canvas = Canvas::new(&mut image);
    canvas.rounded(&Rect::sized(60, 50, width / 2, height * 2 / 3), 14, 0xfbfbfd);
    for (at, line) in ["Einkauf für Samstag", "Brot, Tomaten, Kaffee", "Konto 1234 5678 90", "Die Regentonne muss vor dem Frost leer sein."].iter().enumerate() {
        canvas.text(&mut cache, if at == 0 { &BOLD } else { &NORMAL }, 20, 90, 90 + 44 * at as i32, line, 0x1b1a1f);
    }
    image
}
fn same(one: &Surface, other: &Surface) -> bool {
    one.bounds() == other.bounds() && (0..one.bounds().height()).all(|y| one.read(y) == other.read(y))
}
fn brush(tool: Tool) -> Brush {
    Brush { tool, color: 0xd92d44, wide: 5, unit: 256, seed: 7 }
}
fn at(x: i32, y: i32) -> (i32, i32) {
    (x << 8, y << 8)
}

#[test]
fn packing() {
    let image = screen(333, 201);
    let file = png::write(&image, 125);
    assert!(file.starts_with(b"\x89PNG\r\n\x1a\n") && file.len() < 333 * 201 * 3 / 2, "{}", file.len());
    assert!(same(&png::read(&file).unwrap(), &image));
    assert!(png::read(&file[..file.len() / 2]).is_none() && png::read(b"kein Bild").is_none());
}
#[test]
fn strokes_and_back() {
    let (start, mut cache) = (screen(640, 400), TextCache::new());
    let mut sheet = Sheet::new(screen(640, 400));
    let tools = [Tool::Arrow, Tool::Frame, Tool::Marker, Tool::Pen, Tool::Number, Tool::Ruler, Tool::Black, Tool::Pixels, Tool::Blur];
    let mut states: Vec<Surface> = Vec::new();
    for (step, tool) in tools.into_iter().enumerate() {
        let y = 40 + 35 * step as i32;
        sheet.begin(brush(tool), at(100, y), &mut cache);
        // Unterwegs bleibt nichts liegen, erst das Ende zählt.
        [(500, 390), (3, 3), (639, 0), (300, y + 25)].iter().for_each(|&(x, y)| if !tool.is_free() { sheet.drag(at(x, y), &mut cache) });
        sheet.drag(at(320, y + 30), &mut cache);
        sheet.finish();
        assert!(!same(sheet.image(), states.last().unwrap_or(&start)), "{tool:?}");
        states.push(pick::cut(sheet.image(), None, &sheet.image().bounds()).unwrap());
    }
    show(sheet.image(), "striche");
    assert!(sheet.number == 2 && sheet.version == 9);
    for state in states.iter().rev() {
        assert!(same(sheet.image(), state));
        sheet.undo();
    }
    assert!(same(sheet.image(), &start) && !sheet.has_back() && sheet.number == 1);
    states.iter().for_each(|state| {
        sheet.redo();
        assert!(same(sheet.image(), state));
    });
    assert!(!sheet.has_ahead());
    // Abgebrochen ist, als wäre nichts gewesen, und ein Klick allein ist kein Pfeil.
    sheet.begin(brush(Tool::Arrow), at(10, 10), &mut cache);
    sheet.drag(at(200, 200), &mut cache);
    sheet.cancel();
    sheet.begin(brush(Tool::Arrow), at(10, 10), &mut cache);
    sheet.drag(at(11, 10), &mut cache);
    sheet.finish();
    assert!(same(sheet.image(), states.last().unwrap()) && sheet.version == 27);
}
#[test]
fn hidden_is_hidden() {
    let mut cache = TextCache::new();
    let area = Rect::new(90, 170, 300, 200);
    let run = |tool: Tool, image: Surface, cache: &mut TextCache| {
        let mut sheet = Sheet::new(image);
        sheet.begin(brush(tool), at(area.left, area.top), cache);
        sheet.drag(at(area.right, area.bottom), cache);
        sheet.finish();
        sheet
    };
    let black = run(Tool::Black, screen(640, 400), &mut cache);
    assert!((area.top..area.bottom).all(|y| black.image().span(y, area.left, area.right).iter().all(|&pixel| pixel == 0x17161b)));
    // Außerhalb bleibt alles, und was außen liegt, fließt nicht hinein.
    let start = screen(640, 400);
    for tool in [Tool::Black, Tool::Pixels, Tool::Blur] {
        let sheet = run(tool, screen(640, 400), &mut cache);
        assert!((0..400).all(|y| (0..640).all(|x| area.contains(x, y) || sheet.image().read(y)[x as usize] == start.read(y)[x as usize])), "{tool:?}");
    }
    let mut painted = Surface::new(640, 400, 0xff0000).unwrap();
    Canvas::new(&mut painted).fill(&area, 0x0000ff);
    assert!(run(Tool::Blur, painted, &mut cache).image().span(180, area.left, area.right).iter().all(|&pixel| pixel == 0x0000ff));
}
#[test]
fn cropping() {
    let (start, mut cache) = (screen(640, 400), TextCache::new());
    let mut sheet = Sheet::new(screen(640, 400));
    sheet.begin(brush(Tool::Crop), at(500, 300), &mut cache);
    sheet.drag(at(100, 60), &mut cache);
    assert!(sheet.crop() == Some(Rect::new(100, 60, 500, 300)));
    sheet.finish();
    assert!(sheet.size() == (400, 240) && sheet.take_resized() && sheet.image().read(0)[0] == start.read(60)[100]);
    sheet.undo();
    assert!(same(sheet.image(), &start));
}
#[test]
fn editing_window() {
    shade();
    let mut state = State::default();
    let (mut image, mut cache) = (Surface::new(1260, 800, 0).unwrap(), TextCache::new());
    state.open(screen(1000, 690), "Bildschirmfoto 31.12.2026 02.30.10", "Bilder › Screenshots");
    state.draw(&mut image, &mut cache);
    let click = |state: &mut State, act: Act| {
        let area = state.base.area_of(act).unwrap_or_else(|| panic!("{act:?} fehlt"));
        let (x, y) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
        state.hover(x, y);
        state.press(x, y);
        state.release(x, y);
    };
    let drag = |state: &mut State, from: (i32, i32), to: (i32, i32)| {
        let spot = |state: &State, at: (i32, i32)| (state.origin.0 + at.0 * state.percent / 100, state.origin.1 + at.1 * state.percent / 100);
        let (a, b) = (spot(state, from), spot(state, to));
        state.press(a.0, a.1);
        (1..=10).for_each(|step| _ = state.hover(a.0 + (b.0 - a.0) * step / 10, a.1 + (b.1 - a.1) * step / 10));
        state.release(b.0, b.1);
    };
    for (tool, from, to) in [(Tool::Arrow, (780, 420), (600, 220)), (Tool::Frame, (80, 80), (420, 125)), (Tool::Number, (650, 100), (650, 100)), (Tool::Number, (720, 100), (720, 100)), (Tool::Ruler, (560, 560), (900, 560)), (Tool::Marker, (90, 280), (480, 280))] {
        click(&mut state, Act::Tool(tool));
        drag(&mut state, from, to);
        state.draw(&mut image, &mut cache);
    }
    click(&mut state, Act::Color(4));
    click(&mut state, Act::Tool(Tool::Text));
    drag(&mut state, (120, 420), (120, 420));
    "Hallo Mia".chars().for_each(|c| state.letter(c));
    state.draw(&mut image, &mut cache);
    show(&image, "bearbeiten");
    assert!(state.is_changed() && state.pressed(0xd, false, false, false) && state.sheet.as_ref().unwrap().version == 7, "{}", state.sheet.as_ref().unwrap().version);
    click(&mut state, Act::Covers);
    state.draw(&mut image, &mut cache);
    show(&image, "verdecken");
    click(&mut state, Act::Tool(Tool::Pixels));
    drag(&mut state, (85, 172), (300, 210));
    state.past = (0..5).map(|at| Past { path: at.to_string(), label: format!("22:0{at}, 700 × 420"), small: card::fitted(&screen(700, 420), crate::view::small_size(Scale::ONE)) }).collect();
    click(&mut state, Act::History);
    state.draw(&mut image, &mut cache);
    show(&image, "verlauf");
    assert!(state.jobs == [Job::List]);
    click(&mut state, Act::Past(1));
    click(&mut state, Act::Copy);
    assert!(state.jobs[1..] == [Job::Open(1), Job::Copy]);
    // Klein wird es eng, aber alles bleibt erreichbar.
    let mut small = Surface::new(980, 560, 0).unwrap();
    state.list = false;
    state.draw(&mut small, &mut cache);
    show(&small, "schmal");
    let areas: Vec<Rect> = [Act::Color(5), Act::Pin, Act::SaveAs, Act::Copy].iter().map(|&act| state.base.area_of(act).unwrap()).collect();
    assert!(areas.windows(2).all(|two| two[0].right <= two[1].left), "{areas:?}");
    // Vergrößert bleibt die Stelle unter der Maus.
    (0..4).for_each(|_| state.wheel(120, 400, 300, true, false));
    state.draw(&mut small, &mut cache);
    show(&small, "gezoomt");
    assert!(state.percent > 100);
}
#[test]
fn picking() {
    shade();
    let (choice, mut cache) = (Choice::new(1), TextCache::new());
    let mut image = Surface::new(1600, 900, 0).unwrap();
    let mut pick = Pick::new(&choice, 0, screen(1600, 900));
    pick.windows = [Rect::new(60, 50, 860, 650)].into();
    let mut draw = |pick: &mut Pick, by: u64, name: &str| {
        pick.base.tick += by;
        pick.draw(&mut image, &mut cache);
        if !name.is_empty() {
            show(&image, name);
        }
    };
    draw(&mut pick, 1, "");
    pick.press(200, 120);
    pick.release(203, 121);
    assert!(choice.borrow().taken.is_none());
    pick.press(700, 520);
    pick.hover(200, 120);
    draw(&mut pick, 400, "bereich");
    pick.release(200, 120);
    let taken = choice.borrow_mut().taken.take();
    assert!(taken == Some(Taken::Part(0, Rect::new(200, 120, 700, 520))));
    let part = pick.cut(Some(&Rect::new(200, 120, 700, 520))).unwrap();
    assert!(part.bounds() == Rect::new(0, 0, 500, 400));
    let area = pick.base.area_of(pick::Act::Kind(Kind::Window)).unwrap();
    pick.hover(area.left + 5, area.top + 5);
    pick.press(area.left + 5, area.top + 5);
    pick.release(area.left + 5, area.top + 5);
    pick.hover(300, 300);
    draw(&mut pick, 400, "");
    draw(&mut pick, 400, "fenster");
    pick.press(300, 300);
    pick.release(300, 300);
    assert!(choice.borrow_mut().taken.take() == Some(Taken::Part(0, Rect::new(60, 50, 860, 650))));
    // Neben jedem Fenster gibt es nichts zu nehmen.
    pick.hover(1200, 800);
    draw(&mut pick, 400, "");
    pick.press(1200, 800);
    pick.release(1200, 800);
    assert!(choice.borrow().taken.is_none() && pick.pressed(0x1b) && choice.borrow().taken == Some(Taken::Cancel));
}
#[test]
fn cards() {
    shade();
    let mut cache = TextCache::new();
    for percent in [100, 150] {
        let scale = Scale::new(percent);
        let small = card::fitted(&screen(1600, 900), (scale.size(card::PREVIEW.0), scale.size(card::PREVIEW.1))).unwrap();
        assert!(small.bounds().width() <= scale.size(272) && small.bounds().height() <= scale.size(154));
        let all = [card::taken(&mut cache, scale, &small, "Kopiert und gespeichert", 1).unwrap(), card::waiting(&mut cache, scale, 3).unwrap(), card::pinned(scale, &small, 2).unwrap()];
        for (at, card) in all.iter().enumerate() {
            assert!(card.pixels.len() as i32 == card.size.0 * card.size.1 && card.pixels[0] >> 24 == 0, "{at} {percent} {:?} {} {:x}", card.size, card.pixels.len(), card.pixels[0]);
            let mut image = Surface::new(card.size.0, card.size.1, 0).unwrap();
            for (y, line) in card.pixels.chunks(card.size.0 as usize).enumerate() {
                image.row(y as i32).iter_mut().zip(line).for_each(|(to, &from)| {
                    let rest = 255 - (from >> 24);
                    *to = [16, 8, 0].iter().fold(0, |all, by| all << 8 | ((from >> by & 255) + (0x8090c0 >> by & 255) * rest / 255).min(255));
                });
            }
            show(&image, &format!("karte{at}-{percent}"));
        }
    }
}
#[test]
fn dropper() {
    use crate::color::{self, Format};
    for (value, hex, rgb, hsl) in [(0xff_ffff, "#FFFFFF", "rgb(255, 255, 255)", "hsl(0, 0%, 100%)"), (0, "#000000", "rgb(0, 0, 0)", "hsl(0, 0%, 0%)"), (0x1f9d76, "#1F9D76", "rgb(31, 157, 118)", "hsl(161, 67%, 37%)"),
        (0xff_0000, "#FF0000", "rgb(255, 0, 0)", "hsl(0, 100%, 50%)"), (0xd9_2d44, "#D92D44", "rgb(217, 45, 68)", "hsl(352, 69%, 51%)"), (0x8457de, "#8457DE", "rgb(132, 87, 222)", "hsl(260, 67%, 61%)")] {
        assert_eq!([Format::Hex, Format::Rgb, Format::Hsl].map(|format| format.text(value)), [hex, rgb, hsl]);
    }
    let mut recent = Vec::new();
    [1, 2, 3, 2, 4, 5, 6, 7, 8, 9].into_iter().for_each(|one| color::keep(&mut recent, one));
    assert_eq!(recent, [9, 8, 7, 6, 5, 4, 2, 3]);
    assert_eq!(color::read(&color::write(Format::Hsl, &recent)), (Format::Hsl, recent));
    assert_eq!(color::read("Quatsch\n#12\n#00zz00\n#ABCDEF"), (Format::Hex, std::vec![0xabcdef]));

    shade();
    let mut cache = TextCache::new();
    let choice = Choice::new(1);
    choice.borrow_mut().kind = Kind::Color;
    choice.borrow_mut().recent = std::vec![0x1f9d76, 0xd92d44, 0xffffff, 0x2b3a8c, 0xf4b400];
    let mut pick = Pick::new(&choice, 0, screen(1280, 720));
    let mut image = Surface::new(1280, 720, 0).unwrap();
    // In jeder Ecke bleibt die Lupe im Bild, und ein Klick nimmt genau diesen Punkt.
    for (name, x, y) in [("farbe", 96, 104), ("farbe-ecke", 1279, 719), ("farbe-rand", 0, 0), ("farbe-unten", 700, 700)] {
        pick.hover(x, y);
        pick.draw(&mut image, &mut cache);
        show(&image, name);
        pick.press(x, y);
        pick.release(x, y);
        assert_eq!(choice.borrow_mut().taken.take(), Some(Taken::Color(pick.image.read(y)[x as usize])));
    }
    // Eine der letzten, oben in der Leiste
    let area = pick.base.area_of(pick::Act::Recent(1)).unwrap();
    let middle = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    pick.hover(middle.0, middle.1);
    pick.press(middle.0, middle.1);
    pick.release(middle.0, middle.1);
    assert_eq!(choice.borrow_mut().taken.take(), Some(Taken::Color(0xd92d44)));
    pick.pressed(0x1b);
    assert_eq!(choice.borrow().taken, Some(Taken::Cancel));
    assert!(color::copied(&mut cache, Scale::ONE, 0x1f9d76, "#1F9D76", true).is_some());
}
