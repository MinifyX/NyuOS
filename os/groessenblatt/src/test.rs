// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{paint::Shot, state::{number, Act, Field, Item, Job, State, Zoomed, OWN}, view::bytes};
use alloc::{format, rc::Rc, string::ToString, vec::Vec};
use grafik::{Scale, Surface, TextCache};
use groesse::{file, job, plan::plan, Fit, Format, Method, Unit, Wish};

/// Mit `EDITOR_BILDER` entstehen Bilder zum Ansehen, mit `DUNKEL` dunkel.
fn show(image: &Surface, name: &str) {
    if let Ok(folder) = std::env::var("EDITOR_BILDER") {
        let bounds = image.bounds();
        let mut out = format!("P6\n{} {}\n255\n", bounds.width(), bounds.height()).into_bytes();
        (0..bounds.height()).for_each(|y| image.read(y).iter().for_each(|&pixel| out.extend([pixel >> 16, pixel >> 8, pixel].map(|part| part as u8))));
        std::fs::write(format!("{folder}/{name}.ppm"), out).unwrap();
    }
}
struct Screen {
    image: Surface,
    cache: TextCache,
    size: (i32, i32),
}
impl Screen {
    fn new(state: &mut State, size: (i32, i32), percent: i32) -> Screen {
        if std::env::var("DUNKEL").is_ok() {
            grafik::set_shade(grafik::shade::DARK);
        }
        let scale = Scale::small(percent);
        state.base.scale = scale;
        Screen { image: Surface::new(scale.to(size.0), scale.to(size.1), 0).unwrap(), cache: TextCache::new(), size }
    }
    fn draw(&mut self, state: &mut State) {
        state.draw(&mut self.image, &mut self.cache);
        for (area, act) in &state.base.hits {
            assert!(area.left >= 0 && area.right <= self.size.0 && area.top >= 0 && area.bottom <= self.size.1, "{act:?} ragt hinaus: {area:?}");
        }
    }
}
fn click(state: &mut State, screen: &mut Screen, act: Act) {
    screen.draw(state);
    let area = state.base.area_of(act).unwrap_or_else(|| panic!("{act:?} ist nicht zu sehen"));
    let at = (state.base.scale.to((area.left + area.right) / 2), state.base.scale.to((area.top + area.bottom) / 2));
    state.hover(at.0, at.1);
    state.press(at.0, at.1, false);
    state.release(at.0, at.1);
    screen.draw(state);
}
/// Ein gemaltes Bild, oder das aus `GROESSE_BILD`
fn picture(size: (i32, i32), seed: i32) -> Vec<u8> {
    if let Ok(path) = std::env::var("GROESSE_BILD") {
        return std::fs::read(path).unwrap();
    }
    let pixels: Vec<u32> = (0..size.0 * size.1).map(|at| {
        let (x, y) = (at % size.0 * 100 / size.0 - 50 + seed, at / size.0 * 100 / size.1 - 50);
        let ring = x * x + y * y;
        0xff00_0000 | if (400..900).contains(&ring) { 0xf2b34c } else { ((120 + y) as u32) << 16 | ((150 - x.clamp(-60, 60)) as u32) << 8 | 190 }
    }).collect();
    file::write(&pixels, size, Format::Jpeg, 90, file::Extras::default()).unwrap()
}
fn item(name: &str, data: &[u8]) -> Item {
    let source = file::read(data).unwrap();
    let small = plan(source.size, 72, Wish::Longest(1200)).unwrap();
    let pixels = groesse::Work::new(&source.pixels, source.size, small, Method::Sharp).unwrap().all();
    Item { path: format!(r"C:\Bilder\{name}"), size: source.size, bytes: data.len() as u64, format: source.format, clear: source.clear, moves: source.moves, dpi: source.dpi(), shot: Rc::new(Shot { size: small.size, pixels }) }
}
/// Spielt das Programm.
fn serve(state: &mut State, data: &[u8]) -> Vec<Job> {
    let source = file::read(data).unwrap();
    let mut rest = Vec::new();
    for job in core::mem::take(&mut state.jobs) {
        match &job {
            Job::Weigh(_, settings) => {
                let made = job::make(&source, settings, &|work| work.all()).unwrap();
                state.weighed(job, made.data.len() as u64);
            }
            Job::Zoom { path, part, times, method, .. } => {
                let shot = |times: i32, method| Rc::new(Shot { size: (part.width() * times, part.height() * times), pixels: job::sample(&source, part, times, method).unwrap() });
                state.zoomed = Some(Zoomed { part: *part, times: *times, method: *method, path: path.clone(), before: shot(1, Method::Pixel), after: shot(*times, *method), weight: [400, 1500] });
            }
            _ => rest.push(job),
        }
    }
    rest
}
#[test]
fn numbers() {
    assert!(number("12,5") == Some(1250) && number("1920") == Some(192_000) && number(" 7.25 ") == Some(725));
    for wrong in ["", "0", "-3", "a", "1,234", "99999999999", ",5"] {
        assert!(number(wrong).is_none(), "{wrong}");
    }
    assert!(bytes(4_640_000) == "4,6 MB" && bytes(412_300) == "412 KB" && bytes(12) == "1 KB" && bytes(18_000_000) == "18 MB", "{}", bytes(18_000_000));
}
#[test]
fn one_picture() {
    let data = picture((1500, 1000), 0);
    let mut state = State::default();
    let mut screen = Screen::new(&mut state, (980, 720), 100);
    screen.draw(&mut state);
    show(&screen.image, "a-leer");
    state.act(Act::Add);
    assert!(state.jobs.pop() == Some(Job::Ask) && !state.can_save());
    state.add(item("Urlaub.jpg", &data));
    state.set_time(1000);
    assert!(serve(&mut state, &data).is_empty() && state.weight().is_some_and(|weight| !weight.2));
    screen.draw(&mut state);
    show(&screen.image, "b-klein");
    // Eigene Größe: Die leere Seite rechnet es aus.
    click(&mut state, &mut screen, Act::Size(OWN));
    assert!(state.focus == Some(Field::Wide) && !state.can_save());
    "600x".chars().for_each(|c| state.letter(c));
    assert!(state.wide.text == "600" && state.plan_of(&state.items[0]).unwrap().size.0 == 600 && state.can_save());
    state.key(9, false, false);
    "600".chars().for_each(|c| state.letter(c));
    click(&mut state, &mut screen, Act::Fit(Fit::Fill));
    assert!(state.plan_of(&state.items[0]).unwrap().size == (600, 600));
    state.set_time(2000);
    // Gleich nach einer Änderung rechnet es noch nicht.
    assert!(serve(&mut state, &data).is_empty());
    screen.draw(&mut state);
    show(&screen.image, "c-eigene");
    click(&mut state, &mut screen, Act::Unit(Unit::Percent));
    click(&mut state, &mut screen, Act::Format(Some(Format::Png)));
    assert!(state.base.area_of(Act::Quality(1)).is_none(), "PNG hat keine Qualität");
    // Speichern
    click(&mut state, &mut screen, Act::Size(0));
    click(&mut state, &mut screen, Act::Save);
    let jobs = serve(&mut state, &data);
    assert!(matches!(&jobs[..], [.., Job::Keep, Job::Save { paths, copy: true, .. }] if paths.len() == 1), "{jobs:?}");
    show(&screen.image, "d-laeuft");
    state.act(Act::Size(2));
    assert!(state.size == 0, "Mittendrin ändert sich nichts");
    state.finished(1, &[], Some("C:\\Bilder\\x.png".into()));
    click(&mut state, &mut screen, Act::Folder);
    show(&screen.image, "e-fertig");
    assert!(matches!(state.jobs.pop(), Some(Job::Folder(_))));
    // Alles kommt beim nächsten Mal wieder.
    let mut other = State::default();
    other.restore(&state.keep());
    assert!(other.keep() == state.keep() && other.format == Some(Format::Png) && other.wide.text == "600");
    other.restore("1 9 9 9 9 9 9 9 9 9");
    other.restore("Unsinn");
    assert!(other.keep() == state.keep());
}
#[test]
fn larger() {
    let data = picture((420, 300), 8);
    for percent in [100, 150] {
        let mut state = State::default();
        let mut screen = Screen::new(&mut state, (980, 720), percent);
        state.add(item("Zeichnung.jpg", &data));
        click(&mut state, &mut screen, Act::Grow(true));
        click(&mut state, &mut screen, Act::Times(4));
        state.set_time(10);
        serve(&mut state, &data);
        screen.draw(&mut state);
        assert!(state.weight().unwrap().2);
        show(&screen.image, &format!("f-gross{percent}"));
        // Bild verschieben und Griff ziehen
        let old = state.center;
        let area = state.base.area_of(Act::Picture).unwrap();
        let at = |x: i32, y: i32| (state.base.scale.to(area.left + x), state.base.scale.to(area.top + y));
        let (from, to) = (at(60, 60), at(160, 120));
        state.press(from.0, from.1, false);
        assert!(state.hover(to.0, to.1));
        state.release(to.0, to.1);
        assert!(state.center.0 < old.0, "{old:?} {:?}", state.center);
        screen.draw(&mut state);
        let grip = state.base.area_of(Act::Split).unwrap();
        let y = state.base.scale.to(grip.top + 30);
        state.press(state.base.scale.to((grip.left + grip.right) / 2), y, false);
        state.hover(state.base.scale.to(area.left + 40), y);
        state.release(state.base.scale.to(area.left + 40), y);
        assert!(state.split < 200, "{}", state.split);
        state.set_time(20);
        serve(&mut state, &data);
        screen.draw(&mut state);
    }
}
#[test]
fn many_pictures() {
    let mut state = State::default();
    let mut screen = Screen::new(&mut state, (980, 720), 100);
    let all: Vec<_> = (0..14).map(|at| picture(if at % 3 == 0 { (300, 450) } else { (480, 320) }, at * 5 - 30)).collect();
    all.iter().enumerate().for_each(|(at, data)| state.add(item(&format!("Bild {at}.jpg"), data)));
    state.add(item("Bild 3.jpg", &all[3]));
    assert!(state.items.len() == 14, "Dasselbe Bild zählt nur einmal");
    click(&mut state, &mut screen, Act::Pick(2));
    state.set_time(1000);
    serve(&mut state, &all[2]);
    assert!(state.at == 2 && state.weight().unwrap().2);
    screen.draw(&mut state);
    show(&screen.image, "g-viele");
    state.act(Act::Drop(0));
    assert!(state.at == 1 && state.item().unwrap().name() == "Bild 2.jpg");
    state.finished(12, &[("Bild 9.jpg".to_string(), "Die Datei ist schreibgeschützt.".to_string())], None);
    screen.draw(&mut state);
    // Kleine Fenster: Alles bleibt erreichbar.
    let mut screen = Screen::new(&mut state, (660, 460), 100);
    click(&mut state, &mut screen, Act::Size(OWN));
    assert!(state.most > 0);
    show(&screen.image, "h-schmal");
    let at = (state.controls.left + 20, state.controls.top + 20);
    state.wheel(-12_000, at.0, at.1);
    click(&mut state, &mut screen, Act::Copy);
    assert!(!state.copy);
    while !state.items.is_empty() {
        state.act(Act::Drop(0));
    }
    screen.draw(&mut state);
}
