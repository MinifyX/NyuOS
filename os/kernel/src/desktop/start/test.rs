// SPDX-License-Identifier: GPL-2.0-or-later
//! Kategorien, Suche, Tasten und Rechtsklick im Startmenü
use super::*;
use alloc::vec;
use crate::println;
use popup::Spot;
use sight::{Door, Kinds, Shown};

fn entry(name: &str, group: Group) -> Entry {
    Entry { name: name.into(), file: name.into(), path: format!(r"C:\Programme\{name}.exe"), about: "Beschreibung".into(), group, helper: false, icons: Icons::default() }
}
fn press(d: &mut Desktop, code: u8, c: Option<char>) {
    for down in [true, false] {
        d.key(Key { code, scan: 1, extended: false, down, c: c.filter(|_| down), dead: None }, &Keyboard::default());
    }
}
fn type_in(d: &mut Desktop, text: &str) {
    text.chars().for_each(|c| press(d, 1, Some(c)));
}
fn click(d: &mut Desktop, (x, y): (i32, i32), button: u8) {
    for buttons in [0, button, 0] {
        d.mouse(mouse::Event { motion: Motion::By(x - d.pointer.0, y - d.pointer.1), buttons, wheel: 0 });
    }
}
fn middle(area: Rect) -> (i32, i32) {
    ((area.left + area.right) / 2, (area.top + area.bottom) / 2)
}
fn on(d: &mut Desktop, what: What, button: u8) {
    let place = middle(d.row(d.cell_of(what)));
    click(d, place, button);
}
fn on_popup(d: &mut Desktop, spot: Spot) {
    let place = d.popup_place(spot);
    click(d, place, 1);
}
/// Was von allem darüber zu sehen ist, und das Bild muss stimmen.
fn paint(d: &mut Desktop, name: &str) {
    d.paint();
    let (all, clock) = (d.all(), d.clock_area());
    // Nur die Uhr darf inzwischen weitergegangen sein.
    let stale = d.stale(&all).filter(|found| found.0.meet(&clock) != found.0);
    assert_eq!(stale, None, "Startmenü: {name}");
}
fn names(d: &Desktop) -> Vec<&str> {
    d.start.cells.iter().filter_map(|cell| match cell.what {
        What::Program(at) => Some(&*d.start.entries[at].name),
        What::File(at) => Some(&*d.start.files[at].name),
        What::Recent(at) => Some(&*d.start.shown[at].name),
        What::Group(group) => Some(group.name()),
        _ => None,
    }).collect()
}

/// So antwortet `Einstellungen.exe /suche`.
const FACTS: &str = "B\tFirefox\nE\tDuckDuckGo\thttps://duckduckgo.com/?q=%s\nT\tHintergrundbild\tAussehen\tFarben und mehr\twallpaper desktop\t0\t0\tb14fd8\n\
    T\tAuflösung\tÜber dieses System\tDieser PC\tbildschirm monitor\t9\t9\t8a8a93\nT\tkaputt\n";
/// Vorschau, Knöpfe, Einstellungen und das Web. Hier läuft kein Thread dafür, die Antworten gibt der Test.
fn sights(d: &mut Desktop) {
    let small = d.menu_size().0;
    d.toggle_start();
    d.start.facts = Facts::read(FACTS);
    assert!(d.start.facts.topics.len() == 2 && Facts::read("E\tBöse\thttps://a/?q=%s\"\n").engine.is_none() && Facts::read("E\tBöse\tfile:%s\n").engine.is_none());
    // Passt sonst nichts, steht das Web ganz oben und ist trotzdem nicht gewählt.
    let empty = |d: &mut Desktop| while d.start.is_searching() {
        press(d, 8, None);
    };
    type_in(d, "xqxq");
    assert!(d.cell_of(What::Web) == 0 && d.row_count() == 1 && d.start.cells[0].area.top == 0 && d.start.selected.is_none());
    empty(d);
    type_in(d, "5 km in meilen");
    assert!(d.start.cells[0].what == What::Sum && d.start.text_of(What::Sum) == "3,106856 mi");
    empty(d);
    let narrow = d.menu_area();
    type_in(d, "delta");
    assert!(narrow.width() == small && d.menu_area().width() > small && d.sight_area().width() >= LEAST.1 && d.list_area().right == d.sight_area().left);
    // Das Web steht unten, der Treffer bleibt gewählt.
    let web = d.cell_of(What::Web);
    assert!(web == d.row_count() - 1 && d.start.selected == Some(0) && d.start.doors() == [Door::Open, Door::Show, Door::Admin]);
    let (number, wanted) = sight::look_for();
    assert!(wanted.is_some_and(|wanted| wanted.0.ends_with("Delta.exe") && matches!(wanted.1, Kinds::Program(_))));
    let area = d.sight_area();
    let doors = [0, 1, 2].map(|at| d.door(at));
    assert!(doors.iter().enumerate().all(|(at, door)| door.meet(&area) == *door && door.top >= d.sight_frame().bottom && doors[..at].iter().all(|other| other.meet(door).is_empty())), "{doors:?}");
    paint(d, "breit");
    // Tabulator geht durch die Knöpfe und zurück, die Vorschau bleibt dabei stehen.
    let count = d.row_count() + d.start.feet();
    for wanted in [count, count + 1, count + 2, 0, count] {
        press(d, 9, None);
        assert!(d.start.selected == Some(wanted) && sight::is_looking(number), "{:?} statt {wanted}", d.start.selected);
        paint(d, "Knopf");
    }
    press(d, 0x27, None);
    press(d, 0x0d, Some('\n'));
    assert!(!d.start.open && next_show().as_deref() == Some(r"C:\Programme\Delta.exe") && !sight::is_looking(number));

    // Eine Datei: Erst ist ihr Platz da, dann das Bild. Eine alte Antwort zählt nicht mehr.
    d.toggle_start();
    type_in(d, "bild");
    assert!(d.start.selected == Some(0) && matches!(d.start.cells[0].what, What::Setting(0)) && d.start.cells.len() == 4, "Auch Wörter zählen: {:?}", d.start.cells);
    paint(d, "Einstellung");
    let files = ["Bild.png", "Bilder", "Bildliste.txt", "Bildung.bin"].map(|name| Found { name: name.into(), path: format!(r"C:\{name}"), about: "Dokumente".into(), folder: name == "Bilder", size: 5000, changed: SystemTime::now().0, tags: vec![("Schule".into(), 0xe0922f), ("Wichtig".into(), 0xd94c55)], tag: None });
    d.change_start(|start| (start.files, start.busy) = (files.into(), false));
    assert!(d.start.selected == Some(0) && d.row_count() == 8);
    let image = Surface::new(40, 30, 0x3366cc).unwrap();
    let mut answers = [Shown::Picture(image, (4000, 3000)), Shown::Folder((0..20).map(|i| (format!("Name {i}"), i < 3)).collect(), 25),
        Shown::Text((0..20).map(|i| format!("Zeile {i} ").repeat(12)).collect()), Shown::Nothing].into_iter();
    for at in 0..4 {
        let cell = d.cell_of(What::File(at));
        let before = sight::look_for().0;
        d.reach(cell);
        assert!(!sight::is_looking(before) && d.start.doors().len() == 2 && sight::look_for().1.is_some() == (at < 3));
        paint(d, "wartet");
        d.start.sight.shown = answers.next().unwrap();
        let area = d.sight_area();
        d.damage(area);
        paint(d, "Vorschau");
        if at == 0 {
            let (x, y) = middle(d.scale.rect(&d.sight_frame()));
            assert!(d.image.read(y)[x as usize] & 0xff_ffff == 0x3366cc, "Das Bild fehlt: {:#x}", d.image.read(y)[x as usize]);
        }
    }
    // Ein Tag steht dazwischen wie eine Datei, hat aber keinen Ordner.
    let kept = d.start.files.clone();
    let tag = Found { name: "Bildung".into(), path: "#Bildung".into(), about: "Tag, 2 Dateien".into(), tag: Some((0x3f86dc, vec![("Bild.png".into(), false), ("Bildliste.txt".into(), false)], 2)), ..Found::default() };
    d.change_start(|start| start.files.insert(0, tag));
    let cell = d.cell_of(What::File(0));
    d.reach(cell);
    assert!(d.start.doors().len() == 1 && matches!(d.start.sight.shown, Shown::Folder(_, 2)) && sight::look_for().1.is_none());
    paint(d, "Tag");
    d.change_start(|start| start.files = kept);
    let cell = d.cell_of(What::File(3));
    d.reach(cell);
    // Wer schräg zu den Knöpfen fährt, streift andere Zeilen und meint sie nicht. Gerade nach unten schon.
    let to = |d: &mut Desktop, (x, y): (i32, i32)| d.mouse(mouse::Event { motion: Motion::By(x - d.pointer.0, y - d.pointer.1), buttons: 0, wheel: 0 });
    let row = d.row(d.cell_of(What::File(0)));
    let (from, goal) = ((row.right - 60, row.bottom - 12), middle(d.door(0)));
    if goal.1 > from.1 + 60 && d.content_area().contains(from.0, row.bottom + 5) {
        to(d, from);
        let subject = d.start.subject;
        for step in 1..=4 {
            to(d, (from.0 + (goal.0 - from.0) * step * 12 / (goal.1 - from.1), from.1 + step * 12));
        }
        assert!(d.start.subject == subject, "Schräg wechselt die Auswahl");
        to(d, goal);
        assert!(d.start.selected == Some(d.row_count() + d.start.feet()) && d.start.subject == subject);
        to(d, from);
        (1..=4).for_each(|step| to(d, (from.0, from.1 + step * 12)));
        assert!(d.start.subject != subject, "Gerade nach unten bleibt die Auswahl stehen");
    }

    // Ohne Treffer ist das Web nicht von selbst gewählt, denn sonst ginge mit Enter hinaus, was man gerade getippt hat.
    type_in(d, "ä &q");
    d.change_start(|start| (start.busy, start.wants_best) = (false, true));
    assert!(d.row_count() == 1 && d.start.selected.is_none() && d.start.doors().is_empty());
    paint(d, "nur das Web");
    press(d, 0x0d, Some('\n'));
    assert!(d.start.open);
    press(d, 0x28, None);
    paint(d, "das Web gewählt");
    press(d, 0x0d, Some('\n'));
    // Wer die Websuche abschaltet oder keinen Browser hat, sieht nichts davon.
    d.toggle_start();
    for lost in 0..2 {
        d.start.facts = Facts::read(FACTS);
        if lost == 0 { d.start.facts.engine = None } else { d.start.facts.browser = None }
        d.start.query.clear();
        type_in(d, "delta");
        assert!(d.start.cells.iter().all(|cell| cell.what != What::Web));
    }
    // Leer ist es wieder so schmal wie vorher.
    d.leave_view(true);
    assert!(d.start.open && d.menu_area() == narrow && d.start.doors().is_empty() && sight::look_for().1.is_none());
    paint(d, "wieder schmal");
    d.close_start();
    d.start.facts = Facts::default();
}

/// Die Suche in der Mitte: Knöpfe unter dem leeren Feld, Rechnen und der Weg ins Menü und zurück
fn spot(d: &mut Desktop) {
    d.toggle_spot();
    let empty = d.menu_area();
    assert!(d.start.is_spot() && empty.height() == FIELD && d.row_count() == CHIPS.len() && d.start.selected.is_none());
    for at in 0..CHIPS.len() {
        let area = d.row(at);
        let (x, y) = middle(area);
        assert!(area.top > empty.bottom && area.left >= empty.left && area.right <= empty.right && d.hit(x, y) == Hit::Menu(Some(at)), "{area:?}");
    }
    paint(d, "leere Suche");
    press(d, 0x28, None);
    assert!(d.start.selected == Some(0));
    paint(d, "Knopf darunter");
    type_in(d, "12*3,5");
    assert!(matches!(d.start.cells[0].what, What::Sum) && d.start.selected == Some(0) && d.start.text_of(What::Sum) == "42");
    paint(d, "Rechnung");
    // Timer und Wecker stehen vor allen Treffern, mit der Eingabetaste laufen sie.
    while notice::next_ring().is_some() {}
    press(d, 0x1b, None);
    for (text, title, order) in [("Pizza 12 Minuten", "Timer: 12 Min.", "start\t720000\tPizza"), ("weck mich um halb 8", "Wecker: 7:30 Uhr", "wecker\t0\t450\t0\t\t")] {
        type_in(d, text);
        assert!(matches!(d.start.cells[0].what, What::Clock) && d.start.selected == Some(0) && d.start.text_of(What::Clock) == title, "{text}");
        paint(d, text);
        press(d, 0x0d, None);
        assert!(!d.start.open && notice::next_ring().as_deref() == Some(order), "{text}");
        d.toggle_spot();
    }
    type_in(d, "12*3,5");
    // Leer bleibt sie offen, anders als wenn sie aus dem Menü kam.
    press(d, 0x1b, None);
    assert!(d.start.open && d.start.is_spot() && d.menu_area() == empty);
    paint(d, "wieder leer");
    type_in(d, "6*7");
    press(d, 0x0d, None);
    assert!(!d.start.open && crate::clipboard::first_line(9) == "42");
    crate::clipboard::clear();
    paint(d, "zu");
    // Befehle: Ausschalten fragt in derselben Zeile nach, und wer weitertippt, fängt von vorn an.
    let order = |d: &Desktop| matches!(d.start.cells[0].what, What::Order(0));
    for again in [false, true] {
        d.toggle_spot();
        type_in(d, "ausschalten");
        assert!(order(d) && d.start.selected == Some(0), "{:?}", d.start.cells);
        press(d, 0x0d, None);
        assert!(d.start.open && d.start.selected == Some(0) && d.start.orders[0].title == "Ausschalten?" && next_wish().is_none());
        paint(d, "Nachfrage");
        if again {
            // Gleich danach zählt es nicht, das könnte ein Doppelklick sein.
            d.start.sure = Some(u64::MAX / 2);
            press(d, 0x0d, None);
            assert!(d.start.open && next_wish().is_none());
            d.start.sure = Some(0);
            press(d, 0x0d, None);
            assert!(!d.start.open && next_wish() == Some(Kind::Off));
        } else {
            press(d, 8, Some('\u{8}'));
            assert!(d.start.orders[0].title == "Ausschalten" && d.start.sure.is_none());
            d.close_start();
        }
    }
    let dark = grafik::is_dark();
    for name in ["dunkel", "hell"] {
        d.toggle_spot();
        type_in(d, name);
        assert!(order(d), "{:?}", d.start.cells);
        press(d, 0x0d, None);
        assert!(!d.start.open && grafik::is_dark() == (name == "dunkel"));
    }
    if dark {
        d.turn_dark();
    }
    d.toggle_spot();
    type_in(d, "base64 Man");
    assert!(order(d) && d.start.doors() == [Door::Open]);
    paint(d, "Antwort");
    press(d, 0x0d, None);
    assert!(!d.start.open && crate::clipboard::first_line(9) == "TWFu");
    crate::clipboard::clear();
    // „Programme“ führt ins Menü, dort führt dasselbe Kürzel in die Suche und noch einmal hinaus.
    d.toggle_spot();
    on(d, What::Chip(0), 1);
    assert!(d.start.open && !d.start.is_spot() && !names(d).is_empty());
    paint(d, "Menü aus der Suche");
    d.toggle_spot();
    assert!(d.start.is_spot() && d.menu_area() == empty);
    d.toggle_spot();
    assert!(!d.start.open);
    // Die Lupe in der Leiste
    for open in [true, false] {
        let place = middle(d.lens_on(0));
        click(d, place, 1);
        assert!(d.start.is_spot() == open);
        paint(d, "Lupe");
    }
}

/// `only`: Der Lauf hat wenig Zeit und nimmt nur diese Lage und Größe, sonst kommen alle dran.
pub fn run(only: Option<usize>) {
    let begin = time::now();
    groups::test();
    sums::test();
    orders::test();
    memory::test();
    assert!([("Notepad++", "not", Some(0)), ("Meine Notiz", "not", Some(1)), ("Knoten", "not", Some(2)), ("Text", "not", None), ("Üben", "üb", Some(0))].iter().all(|(name, query, wanted)| rank(name, query) == *wanted));
    for (name, query, wanted) in [("Systemmonitor", "sytemmonitor", true), ("Systemmonitor", "sysstem", true), ("Systemmonitor", "sysetm", true), ("Systemmonitor", "sistem", true), ("Rechner", "rehcner", true),
        ("Admin Center", "centre", true), ("Admin Center", "dmin", false), ("Rechner", "sechner", false), ("Rechner", "rehcnre", false), ("Uhr", "ihr", false), ("Uhr", "uhrr", true), ("", "text", false), ("Töne", "töhne", true)] {
        assert!(near(name, query) == wanted, "{name}, {query}");
    }
    assert!(groups::elsewhere("Systemmonitor", "tsak-manager", near) && !groups::elsewhere("Malen", "taskmanager", near));
    let time = |day, hour| SystemTime::from_parts([2026, 12, day, hour, 5, 0]);
    for (then, twelve, wanted) in [(time(24, 9), false, "Heute, 09:05"), (time(23, 23), false, "Gestern, 23:05"), (time(24, 15), true, "Heute, 3:05 PM"), (time(3, 9), false, "3. Dezember"),
        (SystemTime::from_parts([2025, 1, 2, 3, 4, 5]), false, "2. Januar 2025"), (time(25, 1), false, "25. Dezember")] {
        assert!(when(then, time(24, 20), twelve) == wanted, "{wanted}: {}", when(then, time(24, 20), twelve));
    }
    with(|d| {
        let (pointer, scale, entries, memory, owner, look) = (d.pointer, d.scale, core::mem::take(&mut d.start.entries), core::mem::take(&mut d.start.memory), d.start.owner.replace(d.session), d.dock.look);
        d.set_bar(bar::Look(nt::option::BAR_MOTION_NONE));
        let kinds = [("Alpha", Group::Internet), ("Beta", Group::Office), ("Gamma", Group::Office), ("Delta", Group::Office)];
        d.start.set(kinds.map(|(name, group)| entry(name, group)).into());
        // Ab Werk ist angeheftet, was es davon gibt. Leere Kategorien und Abschnitte fehlen.
        d.toggle_start();
        assert!(names(d) == ["Konsole", "Internet", "Büro", "System"], "{:?}", names(d));
        assert!(d.start.titles.iter().map(|title| title.0).eq(["Angeheftet", "Alle Programme"]) && d.start.tiles[1].count == 3 && d.start.changed);
        paint(d, "Anfang");
        // Beim ersten Mal ist nichts neu, danach alles, was dazukommt.
        d.change_start(|start| start.set(kinds.iter().chain(&[("Neues", Group::Other)]).map(|(name, group)| entry(name, *group)).collect()));
        let new = |d: &Desktop, name: &str| d.start.memory.is_new(&entry(name, Group::Other).path);
        assert!(new(d, "Neues") && !new(d, "Alpha") && names(d).last() == Some(&"Weitere"));
        // Ein Helfer steht in keiner Liste. Die Suche nennt ihn nur, wenn sonst nichts passt.
        let helper = Entry { helper: true, ..entry("Alphahelfer", Group::Coding) };
        d.change_start(|start| start.entries.push(helper));
        assert!(!names(d).contains(&"Entwicklung"));
        on(d, What::All, 1);
        assert!(!names(d).contains(&"Alphahelfer"));
        press(d, 0x1b, None);
        type_in(d, "alpha");
        assert!(names(d) == ["Alpha"], "{:?}", names(d));
        type_in(d, "h");
        assert!(names(d) == ["Alphahelfer"], "{:?}", names(d));
        // Vertippt: Gefunden wird es trotzdem, aber nur, wenn sonst nichts passt.
        press(d, 0x1b, None);
        type_in(d, "alhpa");
        assert!(names(d).first() == Some(&"Alpha"), "{:?}", names(d));
        press(d, 0x1b, None);
        type_in(d, "alphah");
        assert!(names(d) == ["Alphahelfer"], "{:?}", names(d));
        press(d, 0x1b, None);
        d.change_start(|start| start.entries.truncate(6));
        assert!(d.start.open && d.start.view == View::Home && d.start.query.is_empty());

        // In eine Kategorie und mit dem Pfeil zurück. Das Menü bleibt dabei gleich groß.
        let area = d.menu_area();
        on(d, What::Group(Group::Office), 1);
        assert!(d.start.view == View::Group(Group::Office) && names(d) == ["Beta", "Delta", "Gamma"] && d.menu_area() == area);
        paint(d, "Kategorie");
        on(d, What::Back, 1);
        assert!(d.start.open && d.start.view == View::Home);
        on(d, What::All, 1);
        assert!(names(d) == ["Alpha", "Beta", "Delta", "Gamma", "Konsole", "Neues"]);
        press(d, 0x1b, None);
        // Mit den Tasten zurück steht die Auswahl dort, wo es hineinging.
        assert!(d.start.selected == Some(d.cell_of(What::All)));
        on(d, What::Group(Group::Office), 1);
        press(d, 0x1b, None);
        assert!(d.start.selected == Some(d.cell_of(What::Group(Group::Office))));
        press(d, 0x0d, None);
        assert!(d.start.view == View::Group(Group::Office) && d.start.selected == Some(0));

        // Rechtsklick: anheften, einsortieren, lösen
        on(d, What::Program(3), 2);
        assert!(d.start.open && d.popup_over_start());
        paint(d, "Rechtsklick");
        on_popup(d, Spot::Row(0));
        let path = entry("Gamma", Group::Office).path;
        assert!(d.start.open && d.popup.is_none() && d.start.memory.is_pinned(&path) && d.program_at(d.cell_of(What::Program(3))) == Some((path.clone(), true, Group::Office)));
        // Once more below: in between is the taskbar.
        on(d, What::Program(3), 2);
        (0..3).for_each(|_| press(d, 0x28, None));
        press(d, 0x0d, None);
        (0..3).for_each(|_| press(d, 0x28, None));
        paint(d, "Untermenü");
        press(d, 0x0d, None);
        assert!(d.start.memory.group(&path) == Some(Group::Coding) && names(d) == ["Beta", "Delta"], "{:?}", d.start.memory);
        // Esc schließt zuerst das kleine Menü. Ein Klick daneben auch, und er startet dabei nichts.
        for key in [true, false] {
            on(d, What::Program(2), 2);
            assert!(d.popup_over_start());
            if key {
                press(d, 0x1b, None);
            } else {
                // Links davon, sonst träfe der Klick das kleine Menü.
                let row = d.row(d.cell_of(What::Program(4)));
                click(d, (row.left + 20, row.top + 20), 1);
            }
            assert!(d.popup.is_none() && d.start.open && d.start.view == View::Group(Group::Office), "{key}");
        }
        // Zieht das letzte Programm aus, ist die Kategorie weg.
        for at in [2, 4] {
            let path = d.start.entries[at].path.clone();
            d.change_memory(|memory| memory.sort(&path, Group::Media));
        }
        assert!(d.start.view == View::Home && names(d) == ["Konsole", "Gamma", "Internet", "Musik und Video", "Entwicklung", "System", "Weitere"], "{:?}", names(d));
        // Auch über die Taste für das Kontextmenü, und die Reihenfolge der angehefteten bleibt.
        press(d, 0x24, None);
        press(d, 0x5d, None);
        assert!(d.popup_over_start());
        press(d, 0x0d, None);
        assert!(names(d)[..2] == ["Gamma", "Internet"] && d.start.titles.len() == 2);

        // Zuletzt benutzt: höchstens zwei, ohne Angeheftetes. Eine Datei ohne Programm steht mit ihrem Namen da.
        let now = SystemTime::now().0;
        let recent = vec![(now, path.clone()), (now - 1, r"C:\Benutzer\Nutzer\Einkaufsliste.txt".into()), (now - 2, entry("Alpha", Group::Other).path), (now - 3, entry("Beta", Group::Other).path)];
        d.change_start(|start| start.recent = recent);
        assert!(names(d)[1..3] == ["Einkaufsliste.txt", "Alpha"] && d.start.titles.len() == 3);
        let file = d.cell_of(What::Recent(0));
        assert!(d.program_at(file).is_none() && d.program_at(file + 1).is_some());
        on(d, What::Recent(0), 2);
        assert!(d.popup.is_none());
        paint(d, "Zuletzt benutzt");

        // Suche: Programme sofort, Dateien danach. Der beste Treffer bleibt gewählt.
        type_in(d, "a");
        assert!(names(d) == ["Alpha", "Beta", "Delta", "Gamma"] && d.start.selected == Some(0) && d.start.busy);
        let found = |names: &[&str]| names.iter().map(|name| Found { name: (*name).into(), path: format!(r"C:\{name}"), about: "Dokumente › Schule".into(), ..Found::default() }).collect::<Vec<_>>();
        let give = |d: &mut Desktop, files: Vec<Found>| d.change_start(|start| (start.files, start.busy, start.wants_best) = (files, false, start.selected.is_none()));
        press(d, 0x28, None);
        give(d, found(&["a.txt", "alpha.txt"]));
        assert!(d.start.selected == Some(1) && names(d).len() == 6);
        paint(d, "Suche");
        type_in(d, "lpha.t");
        assert!(names(d) == ["alpha.txt"] && d.start.selected == Some(0), "{:?}", names(d));
        type_in(d, "q");
        assert!(d.row_count() == 0 && d.start.selected.is_none());
        give(d, Vec::new());
        paint(d, "Nichts gefunden");
        press(d, 0x0d, None);
        assert!(d.start.open);
        give(d, found(&["alpha.tq"]));
        assert!(d.start.selected == Some(0));
        press(d, 0x0d, None);
        assert!(!d.start.open);

        sights(d);
        spot(d);

        // Der Name des Knopfs verschwindet unter seinem kleinen Menü und kommt danach wieder.
        d.toggle_start();
        let power = middle(d.row(d.row_count() + 2));
        for open in [true, false] {
            click(d, power, 1);
            assert!(d.popup_over_start() == open);
            paint(d, "Ausschalten");
        }
        d.close_start();

        // Als Administrator
        d.toggle_start();
        type_in(d, "delta");
        press(d, 0x5d, None);
        (0..3).for_each(|_| press(d, 0x28, None));
        press(d, 0x0d, None);
        assert!(!d.start.open && d.popup.is_none() && next_remove().is_none());
        // Nur was aus einem Paket kommt, lässt sich hier entfernen.
        d.start.set(vec![Entry { path: r"C:\Programme\WindowsApps\Ein.Paket_1.0.0.0_x64__abc\Epsilon.exe".into(), ..entry("Epsilon", Group::Other) }]);
        d.toggle_start();
        type_in(d, "epsilon");
        press(d, 0x5d, None);
        paint(d, "Paket");
        (0..4).for_each(|_| press(d, 0x28, None));
        press(d, 0x0d, None);
        assert!(!d.start.open && next_remove().as_deref() == Some("Ein.Paket_1.0.0.0_x64__abc"));

        // Viele Programme: Rollen mit Rad und Tasten, was hinausgerollt ist, lässt sich nicht treffen.
        d.start.set((0..40).map(|i| entry(&format!("Programm {i:02}"), Group::Other)).collect());
        let places = [(nt::option::BAR_BOTTOM, 100), (nt::option::BAR_TOP, 125), (nt::option::BAR_LEFT, 150), (nt::option::BAR_RIGHT, 200), (nt::option::BAR_GLASS | nt::option::BAR_DOCK, 150)];
        for (side, percent) in places.into_iter().enumerate().filter(|(at, _)| only.is_none_or(|only| only % 5 == *at)).map(|place| place.1) {
            d.rescale(Scale::new(percent)).unwrap();
            d.set_bar(bar::Look(side | nt::option::BAR_MOTION_NONE));
            d.toggle_start();
            let (menu, work) = (d.menu_area(), d.work_area());
            assert!(menu.meet(&work) == menu && menu.width() > 400, "{side:#x} {percent}: {menu:?} in {work:?}");
            paint(d, "klein");
            let all = d.cell_of(What::All);
            d.reach(all);
            press(d, 0x0d, None);
            let content = d.content_area();
            press(d, 0x23, None);
            let last = d.row(40);
            assert!(d.start.selected == Some(40) && last.top >= content.top && last.bottom <= content.bottom, "{percent}: {last:?} in {content:?}");
            paint(d, "gerollt");
            // Hinter dem Fuß und dem Kopf liegt nichts, was sich anklicken lässt.
            assert!((0..41).all(|at| { let place = middle(d.row(at)); content.contains(place.0, place.1) || d.hit(place.0, place.1) != Hit::Menu(Some(at)) }));
            press(d, 0x24, None);
            assert!(d.scrolled() == 0);
            let place = middle(content);
            d.mouse(mouse::Event { motion: Motion::By(place.0 - d.pointer.0, place.1 - d.pointer.1), buttons: 0, wheel: 0 });
            d.mouse(mouse::Event { motion: Motion::By(0, 0), buttons: 0, wheel: -3 });
            assert!(d.scrolled() == 3 * ROW && d.under == Hit::Menu(d.start.selected), "{percent}: {}", d.scrolled());
            paint(d, "Rad");
            // Die Vorschau hat Platz, oder es gibt keine.
            type_in(d, "programm");
            let (menu, list, sight) = (d.menu_area(), d.list_area(), d.sight_area());
            assert!(menu.meet(&work) == menu && list.width() >= LEAST.0 && (sight.is_empty() || sight.width() >= LEAST.1 && d.sight_frame().height() > 60), "{side:#x} {percent}: {list:?} {sight:?}");
            assert!(d.start.doors().len() == if sight.is_empty() { 0 } else { 3 });
            paint(d, "klein mit Vorschau");
            d.close_start();
        }
        d.rescale(scale).unwrap();
        d.set_bar(look);
        (d.start.entries, d.start.memory, d.start.owner, d.start.changed) = (entries, memory, owner, false);
        d.start.recent.clear();
        d.start.files.clear();
        d.start.lay();
        d.pointer = pointer;
        d.damage(d.all());
        d.look();
    });
    assert!(core::iter::from_fn(next_chosen).eq([r"C:\alpha.tq", "https://duckduckgo.com/?q=bild%C3%A4%20%26q"]) && next_admin().as_deref() == Some(r"C:\Programme\Delta.exe") && next_admin().is_none());
    println!("Test Startmenü: OK ({} ms)", (time::now() - begin) / time::MILLISECOND);
}
