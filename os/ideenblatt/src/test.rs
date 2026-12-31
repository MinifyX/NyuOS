// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{board::{file_name, read_inbox, write_inbox, Board, Item, Kind, Task}, capture::{Capture, End, WIDE}, date, picture::Picture, state::{tasks_of, Act, Page, Spot, State}, wheel::chance, ICON, PAINTS};
use alloc::{string::String, vec, vec::Vec};
use grafik::{Scale, Surface, TextCache};
use std::format;

const TODAY: i32 = 20_818;
/// Mit `EDITOR_BILDER` entstehen Bilder zum Ansehen, mit `DUNKEL` dunkel.
fn show(image: &Surface, name: &str) {
    if let Ok(folder) = std::env::var("EDITOR_BILDER") {
        let bounds = image.bounds();
        let mut out = format!("P6\n{} {}\n255\n", bounds.width(), bounds.height()).into_bytes();
        (0..bounds.height()).for_each(|y| image.read(y).iter().for_each(|&pixel| out.extend([pixel >> 16, pixel >> 8, pixel].map(|part| part as u8))));
        std::fs::write(format!("{folder}/{name}.ppm"), out).unwrap();
    }
}
fn random() -> u32 {
    static NEXT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(7);
    NEXT.fetch_add(0x9e37_79b9, core::sync::atomic::Ordering::Relaxed).wrapping_mul(0x85eb_ca6b)
}
fn item(id: u32, (x, y, wide, high): (i32, i32, i32, i32), color: usize, kind: Kind) -> Item {
    Item { id, x, y, wide, high, color: PAINTS[color], kind }
}
fn task(text: &str, done: bool, day: Option<i32>) -> Task {
    Task { text: text.into(), done, day }
}
fn boards() -> Vec<Board> {
    let mut room = Board { file: "Zimmer umbauen".into(), order: 1, ..Board::new("Zimmer umbauen", ICON) };
    let note = |text: &str| Kind::Note(text.into());
    let line = |points: &[(i32, i32)]| points.to_vec();
    room.items = vec![
        item(1, (40, 60, 660, 530), 1, Kind::Area("Ideen".into())),
        item(2, (740, 60, 580, 530), 5, Kind::Area("Zu erledigen".into())),
        item(3, (72, 118, 226, 0), 0, note("Schreibtisch ans Fenster\nTageslicht von links, dann spiegelt der Bildschirm nicht.")),
        item(4, (340, 118, 210, 0), 2, note("Teppich oder Regal voller Bücher?")),
        item(5, (95, 290, 245, 150), 1, Kind::Drawing(vec![line(&[(0, 0), (245, 0), (245, 150), (0, 150), (0, 0)]), line(&[(28, 14), (124, 14), (124, 60), (28, 60), (28, 14)]), (0..20).map(|i| (60 + i * 8, 110 + if i % 4 < 2 { 12 } else { -12 })).collect()])),
        item(6, (400, 240, 272, 150), 1, Kind::Picture("So soll das Licht abends sein".into(), "Bilder/licht.png".into())),
        item(7, (400, 460, 236, 0), 1, note("Licht hinter dem Tisch, warm und dimmbar")),
        item(8, (772, 116, 310, 0), 1, Kind::List("Vor dem Umbau".into(), vec![task("Wand ausmessen", true, None), task("Farbe kaufen", true, None), task("Kabel sortieren", false, Some(TODAY)), task("Mia nach dem Bohrer fragen, bevor sie in den Urlaub fährt", false, Some(TODAY + 2))])),
        item(9, (772, 440, 270, 0), 1, Kind::File("Maße.pdf".into(), "Dateien/Maße.pdf".into(), 2_345_678)),
        item(10, (1110, 118, 180, 0), 3, note("Höchstens 400 €\nTisch bleibt, nur Platte neu")),
    ];
    room.links = vec![(3, 5), (4, 6), (6, 7), (7, 9), (8, 10)];
    let mut stream = Board { file: "Stream".into(), order: 2, ..Board::new("Stream", 0x8a5ce6) };
    stream.add(item(0, (0, 0, 280, 0), 1, Kind::List("Diese Woche".into(), vec![task("Alerts leiser machen", false, Some(TODAY - 1)), task("Neue Emotes testen", false, Some(TODAY + 1))])));
    let mut cook = Board { file: "Kochen".into(), order: 3, ..Board::new("Kochen", 0xe58a2b) };
    cook.add(item(0, (0, 0, 280, 0), 1, Kind::List("Einkauf".into(), ["Nudeln", "Pak Choi", "Sesamöl"].map(|text| task(text, false, None)).into())));
    vec![room, stream, cook]
}
fn state() -> State {
    if std::env::var("DUNKEL").is_ok() {
        grafik::set_shade(grafik::shade::DARK);
    }
    let inbox = ["Pflanze fürs Regal\nEine, die wenig Licht braucht", "Lampe von Oma fragen", "Podcast über Akustik fertig hören, war spannend bis zur Hälfte"].map(String::from).into();
    let mut state = State::new(boards(), inbox, TODAY, random);
    let picture = (0..200 * 110).map(|at| { let (x, y) = (at % 200, at / 200); (y as u32) << 16 | (60 + x as u32 / 3) << 8 | (160 - y as u32) }).collect();
    state.pictures.insert("Bilder/licht.png".into(), Some(Picture::new(200, 110, picture)));
    state
}
struct Screen {
    image: Surface,
    cache: TextCache,
}
impl Screen {
    fn new(state: &mut State, percent: i32) -> Screen {
        let scale = Scale::small(percent);
        state.base.scale = scale;
        Screen { image: Surface::new(scale.to(crate::view::SIZE.0), scale.to(crate::view::SIZE.1), 0).unwrap(), cache: TextCache::new() }
    }
    fn draw(&mut self, state: &mut State) {
        state.draw(&mut self.image, &mut self.cache);
    }
}
fn click(state: &mut State, screen: &mut Screen, act: Act) {
    screen.draw(state);
    let area = state.base.area_of(act).unwrap_or_else(|| panic!("{act:?} ist nicht zu sehen"));
    let at = (state.base.scale.to((area.left + area.right) / 2), state.base.scale.to((area.top + area.bottom) / 2));
    assert!(state.base.at(at.0, at.1) == Some(act), "{act:?} ist verdeckt von {:?}", state.base.at(at.0, at.1));
    state.hover(at.0, at.1);
    state.press(at.0, at.1, false);
    state.release(at.0, at.1);
    screen.draw(state);
}
fn later(state: &mut State, by: u64) {
    state.set_time(state.base.tick + by);
}
fn letters(state: &mut State, text: &str) {
    text.chars().for_each(|c| if c == '\n' { _ = state.pressed(0xd, false, false, false) } else { state.letter(c) });
}

#[test]
fn days() {
    assert!(date::parts(TODAY) == (2026, 12, 31) && date::day(2026, 12, 31) == TODAY && date::weekday(TODAY) == 3);
    for day in (-200_000..200_000).step_by(37) {
        let (year, month, of_month) = date::parts(day);
        assert!(date::day(year, month, of_month) == day);
    }
    assert!(date::name(TODAY, TODAY) == "Heute" && date::name(TODAY + 2, TODAY) == "Samstag" && date::name(TODAY + 10, TODAY) == "10.1.2027");
    for (text, day) in [("heute", 0), ("Morgen", 1), ("sa", 2), ("Donnerstag", 7), ("1.1.", 1), ("30.12.", 364), ("5.1.27", 5)] {
        assert!(date::said(text, TODAY) == Some(TODAY + day), "{text}: {:?}", date::said(text, TODAY));
    }
    assert!(["example.com", "x", "", "40.1."].iter().all(|text| date::said(text, TODAY).is_none()));
}
#[test]
fn files() {
    for board in boards() {
        assert!(Board::read(&board.file, &board.write()) == board, "{}", board.write());
    }
    // Text, der aussieht wie unsere eigenen Zeilen
    let mut odd = Board::new("Seltsam", ICON);
    odd.add(item(0, (1, 2, 100, 0), 0, Kind::Note("<!-- zettel 1 2 3 4 -->\n\\<!-- x\n\n# Titel\n- [ ] kein Haken".into())));
    assert!(Board::read("", &odd.write()).items == odd.items, "{}", odd.write());
    // Fremdes und Kaputtes
    let plain = Board::read("Notiz", "# Einkauf\nBrot\nMilch\n");
    assert!(plain.name == "Einkauf" && matches!(&plain.items[..], [Item { kind: Kind::Note(text), .. }] if text == "Brot\nMilch"));
    assert!(Board::read("x", "<!-- bild 1 0 0 100x50 #ffffff -->\n![a](<../../geheim.png>)\n<!-- zettel -->\n<!-- datei 9 9 -->").items.is_empty());
    assert!(Board::read("x", "<!-- zettel 1 0 0 99999999999 -->\nA\n<!-- linien 1-1 1-7 x -->").links.is_empty());
    let inbox = vec![String::from("Eins\nmit zweiter Zeile"), "Zwei".into()];
    assert!(read_inbox(&write_inbox(&inbox)) == inbox);
    assert!(file_name("a/b: c?", |_| false) == "a b c" && file_name("CON", |_| false) == "Fläche CON" && file_name("A", |name| name == "A") == "A 2" && file_name("...", |_| false) == "Fläche");
    let (name, tasks) = tasks_of("Einkauf:\n- Brot\n- Milch.\n\n* Eier");
    assert!(name == "Einkauf" && tasks.iter().map(|task| &task.text[..]).collect::<Vec<_>>() == ["Brot", "Milch", "Eier"]);
}
#[test]
fn fair() {
    let mut counts = [0; 6];
    (0..60_000).for_each(|_| counts[chance(6, random) as usize] += 1);
    assert!(counts.iter().all(|count| (9_500..10_500).contains(count)), "{counts:?}");
}
#[test]
fn looks() {
    let mut state = state();
    for percent in [100, 150] {
        let mut screen = Screen::new(&mut state, percent);
        state.page = Page::Board(0);
        screen.draw(&mut state);
        show(&screen.image, &format!("flaeche-{percent}"));
        for (act, name) in [(Act::Today, "heute"), (Act::Inbox, "eingang")] {
            click(&mut state, &mut screen, act);
            show(&screen.image, &format!("{name}-{percent}"));
        }
    }
    let mut screen = Screen::new(&mut state, 100);
    click(&mut state, &mut screen, Act::Board(0));
    state.picked = Some(3);
    click(&mut state, &mut screen, Act::Day(Spot { board: 0, id: 8, task: 2 }));
    show(&screen.image, "tag-100");
    state.base.menu = None;
    state.picked = Some(3);
    screen.draw(&mut state);
    show(&screen.image, "gewaehlt-100");
    let image = state.image(&mut screen.cache).unwrap();
    show(&image, "bild");
    // Weit weg und nah dran, und irgendwohin geschoben
    for (at, (x, y, delta)) in [(700, 400, -960), (600, 350, 1440), (500, 500, 480)].into_iter().enumerate() {
        state.wheel(delta, x, y, false);
        state.wheel(delta, x, y, true);
        screen.draw(&mut state);
        show(&screen.image, &format!("nah-{at}"));
    }
}
#[test]
fn works() {
    let mut state = state();
    let mut screen = Screen::new(&mut state, 125);
    let spot = Spot { board: 0, id: 8, task: 2 };
    click(&mut state, &mut screen, Act::Check(spot));
    assert!(state.task(spot).unwrap().done && state.changed);
    assert!(state.pressed(0x5a, true, false, false) && !state.task(spot).unwrap().done);
    assert!(state.pressed(0x5a, true, true, false) && state.task(spot).unwrap().done);
    state.undo();
    // Neue Aufgaben hintereinander, eine mit Tag
    click(&mut state, &mut screen, Act::Add(8));
    letters(&mut state, "Pinsel leihen @morgen\nFolie\n\n");
    let Kind::List(_, tasks) = &state.boards[0].find(8).unwrap().kind else { panic!() };
    assert!(tasks[4..] == [task("Pinsel leihen", false, Some(TODAY + 1)), task("Folie", false, None)] && !state.is_busy());
    // Zwei Klicks auf einen Zettel, dann schreiben. Zwei ins Leere legen einen hin, leer bleibt keiner.
    for _ in 0..2 {
        click(&mut state, &mut screen, Act::Item(4));
    }
    assert!(state.pressed(0x41, true, false, false));
    letters(&mut state, "Neu\nZweite");
    state.pressed(0x1b, false, false, false);
    assert!(matches!(&state.boards[0].find(4).unwrap().kind, Kind::Note(text) if text == "Neu\nZweite"));
    let (count, past) = (state.boards[0].items.len(), state.boards.clone());
    later(&mut state, 2000);
    screen.draw(&mut state);
    let empty = (state.base.scale.to(700), state.base.scale.to(70));
    assert!(state.base.at(empty.0, empty.1) == Some(Act::Pane));
    for _ in 0..2 {
        state.press(empty.0, empty.1, false);
        state.release(empty.0, empty.1);
    }
    assert!(state.boards[0].items.len() == count + 1 && state.is_busy());
    state.pressed(0x1b, false, false, false);
    assert!(state.boards == past);
    // Ein Bereich nimmt mit, was darin liegt.
    screen.draw(&mut state);
    let area = state.base.area_of(Act::Item(1)).unwrap();
    let (x, y) = (state.base.scale.to(area.left + 20), state.base.scale.to(area.bottom - 14));
    assert!(state.base.at(x, y) == Some(Act::Item(1)));
    // Zwei Klicks darin legen einen Zettel hin, statt den Namen zu ändern.
    later(&mut state, 2000);
    for _ in 0..2 {
        state.press(x, y, false);
        state.release(x, y);
    }
    assert!(state.boards[0].items.len() == count + 1);
    state.pressed(0x1b, false, false, false);
    assert!(state.boards == past);
    later(&mut state, 2000);
    screen.draw(&mut state);
    let before = |state: &State, id: u32| state.boards[0].find(id).map(|item| (item.x, item.y)).unwrap();
    let (old, other) = (before(&state, 3), before(&state, 8));
    state.press(x, y, false);
    state.hover(x + 60, y - 30);
    state.release(x + 60, y - 30);
    assert!(before(&state, 3).0 > old.0 && before(&state, 3).1 < old.1 && before(&state, 8) == other);
    // Eine Linie ins Leere legt einen verbundenen Zettel an.
    let links = state.boards[0].links.len();
    state.picked = Some(10);
    screen.draw(&mut state);
    let grip = state.base.area_of(Act::Grip(10)).unwrap();
    let (x, y) = (state.base.scale.to((grip.left + grip.right) / 2), state.base.scale.to((grip.top + grip.bottom) / 2));
    state.press(x, y, false);
    state.hover(x - 40, y + 260);
    state.release(x - 40, y + 260);
    letters(&mut state, "Platte beim Tischler");
    state.finish();
    assert!(state.boards[0].links.len() == links + 1);
    // Suchen springt auch zu anderen Flächen.
    state.pressed(0x46, true, false, false);
    letters(&mut state, "emotes\n");
    assert!(state.page == Page::Board(1) && state.picked == Some(1));
    state.pressed(0x1b, false, false, false);
    // Umbenennen gibt der Datei einen neuen Namen, Löschen lässt sich zurücknehmen.
    state.act(Act::Rename);
    letters(&mut state, "Kochen\n");
    assert!(state.boards[1].name == "Kochen" && state.boards[1].file == "Kochen 2");
    state.act(Act::DeleteBoard);
    assert!(state.boards.len() == 2);
    state.undo();
    assert!(state.boards.len() == 3);
    // Aus dem Eingang auf eine Fläche
    click(&mut state, &mut screen, Act::Inbox);
    click(&mut state, &mut screen, Act::File(1));
    click(&mut state, &mut screen, Act::Into(2));
    show(&screen.image, "abgelegt");
    assert!(state.inbox.len() == 2 && state.boards[2].items.iter().any(|item| item.has("lampe")));
    click(&mut state, &mut screen, Act::Toast);
    assert!(state.page == Page::Board(2));
}
#[test]
fn turns() {
    let mut state = state();
    let mut screen = Screen::new(&mut state, 100);
    click(&mut state, &mut screen, Act::Today);
    click(&mut state, &mut screen, Act::WheelToday);
    show(&screen.image, "rad");
    later(&mut state, 100_000);
    state.act(Act::Spin);
    for at in 0..3 {
        later(&mut state, 700);
        screen.draw(&mut state);
        show(&screen.image, &format!("rad-{at}"));
        assert!(state.next() == 15);
    }
    later(&mut state, 4600);
    screen.draw(&mut state);
    show(&screen.image, "rad-fertig");
    let wheel = state.wheel.as_ref().unwrap();
    let (result, count) = (wheel.result.unwrap(), wheel.fields.len());
    let text = wheel.fields[result].text.clone();
    click(&mut state, &mut screen, Act::Without);
    assert!(state.wheel.as_ref().unwrap().fields.len() == count - 1 && state.wheel.as_ref().unwrap().fields.iter().all(|field| field.text != text));
    later(&mut state, 5000);
    let wheel = state.wheel.as_ref().unwrap();
    let spot = wheel.fields[wheel.result.unwrap()].task.unwrap();
    click(&mut state, &mut screen, Act::Begin);
    assert!(state.wheel.is_none() && state.task(spot).unwrap().day == Some(TODAY) && state.page == Page::Board(spot.board as usize));
    // Eigene Felder
    state.picked = Some(8);
    state.act(Act::Board(0));
    state.picked = Some(8);
    state.act(Act::Wheel);
    click(&mut state, &mut screen, Act::WheelEdit);
    click(&mut state, &mut screen, Act::FieldAdd);
    letters(&mut state, "Pause machen\nTee kochen\n\n");
    screen.draw(&mut state);
    show(&screen.image, "rad-felder");
    let texts: Vec<_> = state.wheel.as_ref().unwrap().fields.iter().map(|field| field.text.clone()).collect();
    assert!(texts.iter().any(|text| text == "Pause machen") && texts.iter().any(|text| text == "Tee kochen"), "{texts:?}");
}
#[test]
fn catches() {
    _ = state();
    let mut capture = Capture::new(boards().iter().map(|board| (board.name.clone(), board.color)).collect());
    let mut cache = TextCache::new();
    let mut draw = |capture: &mut Capture, name: &str| {
        let mut image = Surface::new(WIDE, capture.high(), 0).unwrap();
        capture.draw(&mut image, &mut cache);
        show(&image, name);
    };
    draw(&mut capture, "fest-leer");
    let high = capture.high();
    "Ein Regal, das über dem Schreibtisch hängt und in dem alle Bücher Platz haben".chars().for_each(|c| capture.letter(c));
    assert!(capture.high() > high);
    draw(&mut capture, "fest-text");
    assert!(capture.key(9, false, false) && capture.high() > high + 100);
    draw(&mut capture, "fest-ziel");
    capture.key(0x28, false, false);
    capture.key(0x28, false, false);
    capture.key(0xd, false, false);
    assert!(capture.target == 1 && capture.end.is_none(), "{}", capture.target);
    capture.key(0xd, false, false);
    assert!(capture.end == Some(End::Keep));
}
