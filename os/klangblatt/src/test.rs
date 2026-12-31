// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{art::Art, ear::{Ear, LISTEN}, sight::{Scene, Wish, STYLES}, state::{Act, Job, Page, Side, Slider, State, Track}, tune::{Stretch, Tune, TONES}};
use grafik::{Canvas, Rect, Surface};
use std::{format, vec::Vec};
use tonleser::Pair;

const RATE: u32 = 48_000;
/// Mit `EDITOR_BILDER` entstehen Bilder zum Ansehen, mit `DUNKEL` dunkel.
fn show(image: &Surface, name: &str) {
    if let Ok(folder) = std::env::var("EDITOR_BILDER") {
        let bounds = image.bounds();
        let mut out = format!("P6\n{} {}\n255\n", bounds.width(), bounds.height()).into_bytes();
        (0..bounds.height()).for_each(|y| image.read(y).iter().for_each(|&pixel| out.extend([pixel >> 16, pixel >> 8, pixel].map(|part| part as u8))));
        std::fs::write(format!("{folder}/{name}.ppm"), out).unwrap();
    }
}
fn tone(pitch: f64, count: usize) -> Vec<Pair> {
    (0..count).map(|i| [(i as f64 * pitch * 2.0 * std::f64::consts::PI / f64::from(RATE)).sin() as f32 * 0.5; 2]).collect()
}
/// Etwas mit Schlag, Bass und Melodie
fn music(count: usize) -> Vec<Pair> {
    (0..count).map(|i| {
        let time = i as f64 / f64::from(RATE);
        let beat = time * 2.0 % 1.0;
        let wave = |pitch: f64| (time * pitch * std::f64::consts::TAU).sin();
        let drum = (beat * 60.0 - 14.0 * (-beat * 20.0).exp()).sin() * (-beat * 9.0).exp();
        let hat = (((i as u32).wrapping_mul(0x9e37_79b9) >> 16) as f64 / 65536.0 - 0.5) * (-(time * 4.0 % 1.0) * 24.0).exp();
        let song: f64 = [220.0, 277.2, 330.0, 660.0, 1320.0].iter().enumerate().map(|(at, &pitch)| wave(pitch) * 0.09 / (1.0 + at as f64 * 0.6)).sum();
        [(drum * 0.6 + hat * 0.12 + song) as f32; 2]
    }).collect()
}
fn strength(sound: &[Pair], pitch: f64) -> f64 {
    let (mut a, mut b) = (0.0, 0.0);
    for (i, pair) in sound.iter().enumerate() {
        let turn = i as f64 * pitch * std::f64::consts::TAU / f64::from(RATE);
        (a, b) = (a + f64::from(pair[0]) * turn.cos(), b + f64::from(pair[0]) * turn.sin());
    }
    (a * a + b * b).sqrt() * 2.0 / sound.len() as f64
}

#[test]
fn hears_pitch_and_beat() {
    let mut ear = Ear::default();
    ear.hear(&tone(1000.0, LISTEN), RATE, 0.0, 200);
    let place = |pitch: f64| ((pitch / 40.0).ln() / 350f64.ln()) as f32;
    assert!(ear.at(place(1000.0)) > 0.75 && ear.at(place(4000.0)) < 0.2 && ear.at(place(150.0)) < 0.2);
    (0..200).for_each(|_| ear.hear(&[], RATE, 0.5, 16));
    assert!(ear.is_calm());
    let sound = music(RATE as usize * 3);
    let mut beats = Vec::new();
    for at in (0..sound.len() - LISTEN).step_by(800) {
        let before = ear.beat();
        ear.hear(&sound[at..at + LISTEN], RATE, 0.5, 16);
        if ear.beat() > before + 0.1 && beats.last().is_none_or(|&last| at > last + 12_000) {
            beats.push(at);
        }
    }
    assert!((5..=7).contains(&beats.len()), "{beats:?}");
}
#[test]
fn sound_picture() {
    for (at, (name, values)) in TONES.iter().enumerate() {
        for (pitch, value) in [(45.0, values[0]), (14_000.0, values[5])] {
            let (mut tune, mut sound) = (Tune::default(), tone(pitch, 48_000));
            tune.set(at, RATE);
            sound.chunks_mut(480).for_each(|part| tune.pass(part, 1.0));
            let most = (values.iter().max().unwrap() - 5).max(0);
            let gain = 20.0 * (strength(&sound[24_000..], pitch) / 0.5).log10() + f64::from(most) * 1.05;
            // Die Nachbarn reichen etwas herüber.
            assert!((gain - f64::from(value - 5) * 1.5).abs() < 1.7, "{name} {pitch}: {gain}");
        }
    }
    let (mut tune, mut sound) = (Tune::default(), alloc::vec![[4.0, -4.0]; 9000]);
    (0..3).for_each(|_| tune.pass(&mut sound, 1.0));
    assert!(sound.iter().flatten().all(|value| value.abs() < 1.0));
}
#[test]
fn faster_and_slower() {
    for speed in [0.25f32, 0.5, 0.8, 1.25, 2.0, 4.0] {
        let (sound, mut stretch, mut out) = (tone(440.0, 96_000), Stretch::new(RATE), Vec::new());
        sound.chunks(1000).for_each(|part| stretch.pass(part, speed, &mut out));
        stretch.end(speed, &mut out);
        let wanted = 96_000.0 / f64::from(speed);
        assert!((out.len() as f64 - wanted).abs() < 6000.0, "{speed}: {}", out.len());
        let middle = &out[out.len() / 4..out.len() / 4 + 9600];
        // Gleiche Höhe, kaum Schwankung
        assert!(strength(middle, 440.0) > 0.46, "{speed}: {}", strength(middle, 440.0));
    }
}
#[test]
fn all_sights() {
    let (art, sound, mut ear) = (Art::made("Nachtbus Spätschicht", 512), music(RATE as usize), Ear::default());
    for step in 0..40 {
        ear.hear(&sound[step * 800..step * 800 + LISTEN], RATE, 0.65, 16);
    }
    for (style, name) in STYLES {
        let mut image = Surface::new(1188, 790, 0).unwrap();
        let wish = Wish { style, ..Wish::default() };
        let scene = Scene { wish: &wish, art: &art, logo: None, back: None, accent: crate::ICON, ear: &ear, time: 41_300, mini: false };
        let now = std::time::Instant::now();
        (0..5).for_each(|_| scene.draw(&mut Canvas::new(&mut image), &Rect::sized(0, 0, 1188, 790)));
        std::println!("{name}: {:.1} ms", now.elapsed().as_secs_f64() * 200.0);
        show(&image, &format!("bild-{name}"));
        // In der Mitte und am Rand ist etwas anderes zu sehen, auch in ganz klein geht nichts kaputt.
        assert!(image.read(395)[594] != image.read(5)[5]);
        for size in [(1, 1), (86, 42), (3, 200)] {
            let mut small = Surface::new(size.0, size.1, 0).unwrap();
            Scene { mini: true, ..scene }.draw(&mut Canvas::new(&mut small), &Rect::sized(0, 0, size.0, size.1));
        }
    }
}
fn library() -> Vec<Track> {
    let albums = [("Nachtbus", "Spätschicht", ["Letzte Runde", "Regen auf Glas", "Haltestelle", "Umsteigen", "Vier Uhr zwölf", "Endstation"]), ("Mira Falk", "Leuchtturm", ["Anker", "Kompass", "Treibholz", "Salz", "Seezeichen", "Heimathafen"]),
        ("Kellerkind", "Rohbau", ["Beton", "Staub", "Richtfest", "Estrich", "Gerüst", "Schlüssel"]), ("Ada & die Anderen", "Kreide", ["Tafel", "Große Pause", "Zirkel", "Hitzefrei", "Klingel", "Zeugnis"]), ("Oma Techno", "Kaffeefahrt", ["Filter", "Sahne", "Doppeldecker", "Heizdecke", "Rabatt", "Rückreise"])];
    albums.iter().enumerate().flat_map(|(a, (artist, album, titles))| titles.iter().enumerate().map(move |(i, title)| Track { path: format!("C:\\Musik\\{album}\\{i} {title}.flac"), title: (*title).into(), artist: (*artist).into(), album: (*album).into(),
        genre: "Pop".into(), year: "2026".into(), number: i as u32 + 1, seconds: 150.0 + ((a * 37 + i * 53) % 140) as f64, stamp: (a * 10 + i) as u64 })).collect()
}
fn full() -> State {
    let mut state = State::default();
    state.set_library(library(), true);
    state
}
fn paint(state: &mut State, size: (i32, i32), name: &str) {
    if std::env::var("DUNKEL").is_ok() {
        grafik::set_shade(grafik::shade::DARK);
    }
    let mut image = Surface::new(size.0, size.1, 0).unwrap();
    let mut cache = grafik::TextCache::default();
    // Beim zweiten Mal stehen Rollen und Klickstellen fest.
    state.draw(&mut image, &mut cache);
    state.dirty = true;
    state.draw(&mut image, &mut cache);
    show(&image, name);
}
fn click(state: &mut State, act: Act) {
    let area = state.base.area_of(act).unwrap_or_else(|| panic!("{act:?} fehlt"));
    let (x, y) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    state.hover(x, y);
    state.press(x, y, false);
    state.release(x, y);
}
const SIZE: (i32, i32) = (1240, 780);

#[test]
fn pictures() {
    let mut state = full();
    paint(&mut state, SIZE, "p0-leer");
    let sound = music(RATE as usize);
    (0..40).for_each(|step| state.ear.hear(&sound[step * 800..step * 800 + LISTEN], RATE, 0.65, 16));
    click(&mut state, Act::ToLibrary);
    paint(&mut state, SIZE, "p1-start");
    state.go(Page::Songs);
    let songs = state.songs.clone();
    state.play(&songs, 6);
    (state.place, state.clock) = (68.0, 41_000);
    state.set_wave(&songs[6].path, (0..600).map(|i: u32| ((i * 7919 >> 3) % 90 + 60 + (i / 40 % 4) * 30) as u8).collect());
    state.scroll = 30;
    paint(&mut state, SIZE, "p2-titel");
    state.go(Page::Albums);
    paint(&mut state, SIZE, "p3-alben");
    state.go(Page::Stage);
    for (side, name) in [(Side::Look, "p4-effekt"), (Side::Flow, "p5-ablauf"), (Side::Tone, "p6-ton"), (Side::Queue, "p7-schlange"), (Side::Words, "p8-text"), (Side::Marks, "p9-marken")] {
        state.side = Some(side);
        if side == Side::Words {
            state.words = crate::state::words("[ti:X]\n[00:10.0]Der letzte Bus fährt ohne mich\n[00:40.0]und auf dem Glas läuft Regen\n[01:05.5]Ich zähl die Lichter bis zu dir\n[01:20.0]und keins davon kommt mir entgegen");
        }
        if side == Side::Marks {
            state.act(Act::Mark);
        }
        paint(&mut state, SIZE, name);
    }
    state.side = None;
    state.act(Act::Style(0));
    paint(&mut state, (760, 520), "pa-klein");
    state.whole = true;
    paint(&mut state, (1280, 800), "pb-voll");
    state.whole = false;
    state.act(Act::Keys);
    paint(&mut state, SIZE, "pc-tasten");
}
#[test]
fn queue() {
    let mut state = full();
    state.go(Page::Songs);
    paint(&mut state, SIZE, "x");
    click(&mut state, Act::Row(2));
    let want = state.want();
    let id = want.now.clone().unwrap().0;
    assert!(state.playing && want.playing && want.now.unwrap().1 == state.songs[2].path && want.next.unwrap().1 == state.songs[3].path);
    // Der Ton geht ohne Pause weiter und sagt es danach.
    state.heard(id + 1, 0.2, 100.0, false);
    assert!(state.at == Some(3) && state.want().now.unwrap().0 == id + 1 && state.length == 100.0);
    // Mischen lässt das aktuelle, wo es ist, und bringt danach die alte Reihenfolge zurück.
    let before: Vec<u32> = state.queue.iter().map(|item| item.id).collect();
    state.act(Act::Shuffle);
    let mixed: Vec<u32> = state.queue.iter().map(|item| item.id).collect();
    assert!(mixed != before && mixed[..4] == before[..4]);
    state.act(Act::Shuffle);
    assert!(state.queue.iter().map(|item| item.id).eq(before.iter().copied()) && state.at == Some(3));
    // Ganz am Ende ist Schluss, mit „Alle“ geht es vorn weiter.
    let last = state.queue.len() - 1;
    state.act(Act::Queued(last));
    assert!(state.want().next.is_none());
    state.act(Act::Repeat);
    assert!(state.want().next.unwrap().0 == before[0]);
    state.act(Act::Repeat);
    assert!(state.want().next == state.want().now);
    state.act(Act::Repeat);
    state.heard(before[last], 100.0, 100.0, true);
    assert!(!state.playing && state.place == 0.0 && state.jobs.last() == Some(&Job::Seek(0.0)));
    // Ein Lied, das nicht geht, fliegt heraus.
    state.act(Act::Queued(1));
    state.failed(before[1]);
    assert!(state.at == Some(1) && state.queue[1].id == before[2] && state.playing);
    // Ein Abschnitt springt zurück an seinen Anfang.
    (state.place, state.length) = (10.0, 100.0);
    state.act(Act::PartFrom);
    state.place = 20.0;
    state.act(Act::PartTo);
    state.heard(before[2], 20.1, 100.0, false);
    assert!(state.jobs.last() == Some(&Job::Seek(10.0)));
}
#[test]
fn pages_and_lists() {
    let mut state = full();
    state.go(Page::Albums);
    paint(&mut state, SIZE, "x");
    click(&mut state, Act::Tile(1));
    assert!(matches!(&state.page, Page::Album(_, name) if name == "Kreide") && state.songs.len() == 6 && state.songs[0].title == "Tafel");
    state.key(8, false, false, false);
    assert!(state.page == Page::Albums);
    // Suchen findet auch Interpret und Album, Enter spielt den ersten Treffer.
    state.key(0x46, true, false, false);
    "oma heiz".chars().for_each(|c| state.letter(c));
    assert!(state.songs.len() == 1 && state.songs[0].title == "Heizdecke");
    state.key(0xd, false, false, false);
    assert!(state.now().unwrap().title == "Heizdecke");
    // Rechtsklick, in eine neue Liste, umbenennen
    paint(&mut state, SIZE, "x");
    let row = state.base.area_of(Act::Row(0)).unwrap();
    state.context(row.left + 80, row.top + 20);
    paint(&mut state, SIZE, "pd-menue");
    click(&mut state, Act::SongToNew);
    assert!(state.page == Page::List(0) && state.focus == Some(Act::Name));
    "Für unterwegs".chars().for_each(|c| state.letter(c));
    state.key(0xd, false, false, false);
    assert!(state.lists[0].0 == "Für unterwegs" && state.songs.len() == 1);
    state.act(Act::Mark);
    state.act(Act::Style(5));
    // Nach dem Neustart ist alles wieder da, aber es spielt nicht von selbst.
    state.place = 33.0;
    let kept = state.keep();
    let mut new = full();
    new.restore(&kept);
    assert!(new.keep() == kept && !new.playing && new.now().unwrap().title == "Heizdecke" && new.want().from == 33.0);
    state.act(Act::DropList);
    assert!(state.lists.is_empty() && state.page != Page::List(0));
}
#[test]
fn stage_clicks_and_keys() {
    let mut state = full();
    let songs = state.library.clone();
    state.play(&songs, 0);
    paint(&mut state, SIZE, "x");
    state.set_time(10_000);
    click(&mut state, Act::Stage);
    assert!(state.playing, "erst abwarten, ob noch ein Klick kommt");
    state.set_time(10_300);
    assert!(!state.playing);
    state.set_time(20_000);
    click(&mut state, Act::Stage);
    state.set_time(20_100);
    click(&mut state, Act::Stage);
    assert!(state.whole && !state.playing);
    state.set_time(20_500);
    assert!(state.whole && !state.playing && state.controls());
    state.set_time(30_000);
    assert!(!state.controls());
    state.key(0x1b, false, false, false);
    assert!(!state.whole);
    // Am Zeitstrahl ziehen: gesprungen wird erst beim Loslassen.
    state.length = 200.0;
    paint(&mut state, SIZE, "x");
    let line = state.base.area_of(Act::Slide(Slider::Time)).unwrap();
    state.press(line.left + 10, line.top + 10, false);
    state.hover(line.left + line.width() / 2, line.top + 10);
    assert!((state.aim.unwrap() - 100.0).abs() < 1.0);
    state.release(line.left + line.width() / 2, line.top + 10);
    assert!((state.place - 100.0).abs() < 1.0 && matches!(state.jobs.last(), Some(Job::Seek(to)) if (to - 100.0).abs() < 1.0));
    state.key(0x27, false, false, false);
    assert!((state.place - 110.0).abs() < 1.0);
    state.act(Act::Sleep(15));
    (state.playing, _) = (true, ());
    state.set_time(30_000 + 15 * 60_000);
    assert!(!state.playing);
}
#[test]
fn quick_is_the_same() {
    let mut state = full();
    let songs = state.library.clone();
    state.play(&songs, 0);
    state.act(Act::Side(Side::Look));
    let (mut image, mut other) = (Surface::new(1000, 700, 0).unwrap(), Surface::new(1000, 700, 0).unwrap());
    let mut cache = grafik::TextCache::default();
    (0..2).for_each(|_| { state.dirty = true; state.draw(&mut image, &mut cache) });
    state.set_time(5000);
    (state.place, state.dirty) = (12.0, false);
    let now = std::time::Instant::now();
    state.draw(&mut image, &mut cache);
    std::println!("schnell {:?}", now.elapsed());
    state.dirty = true;
    let now = std::time::Instant::now();
    state.draw(&mut other, &mut cache);
    std::println!("ganz {:?}", now.elapsed());
    (0..700).for_each(|y| assert!(image.read(y) == other.read(y), "Zeile {y}"));
}
