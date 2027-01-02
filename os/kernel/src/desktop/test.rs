// SPDX-License-Identifier: GPL-2.0-or-later
//! Bedient Fenster wie ein Benutzer und prüft Meldungen, Lage und Bild.
use super::*;
use crate::{println, random};
use alloc::format;
use mouse::Event as Input;

pub fn test() {
    terminal::test();
    mark::test();
    escape::test();
    keys::test();
    crate::pseudo::test();
    lines::test();
}
/// Schließt das Fenster eines Programms, so wie das Kreuz oben. `false`: Es ist noch nicht da.
pub fn test_close(title: &str) -> bool {
    with(|d| {
        let id = d.windows.iter().find(|w| w.is_program() && w.has(VISIBLE) && w.title == title).map(|w| w.id);
        id.inspect(|&id| d.send(id, WM_CLOSE, 0, 0)).is_some()
    }).unwrap_or(false)
}
/// Was ganz vorn steht und die Tasten bekommt
pub fn front_title() -> Option<String> {
    let front = super::front()?;
    with(|d| d.windows.iter().rfind(|w| w.is_program() && w.has(VISIBLE)).filter(|w| w.owner.as_ref().is_some_and(|owner| owner.process == front)).map(|w| w.title.clone())).flatten()
}
/// Bewegt die Maus über den Inhalt dieses Fensters. `false`: Es ist noch nicht da.
pub fn test_point(title: &str) -> bool {
    with(|d| {
        let client = d.windows.iter().find(|w| w.is_program() && w.has(VISIBLE) && w.title == title).map(Window::client);
        client.inspect(|client| d.to(client.left + 40, client.top + 40)).is_some()
    }).unwrap_or(false)
}
pub fn open_windows() -> Vec<u32> {
    let desktop = DESKTOP.lock();
    let mut ids: Vec<_> = desktop.as_ref().map_or(Vec::new(), |d| d.windows.iter().map(|w| w.id).collect());
    ids.sort_unstable();
    ids
}

/// Nur die, die schon zu sehen sind. Angelegt wird ein Fenster vorher, und solange es unsichtbar ist, schließt es niemand.
pub fn shown_windows() -> Vec<u32> {
    DESKTOP.lock().as_ref().map_or(Vec::new(), |d| d.windows.iter().filter(|w| w.has(VISIBLE)).map(|w| w.id).collect())
}

/// Wem das vorderste Fenster gehört und wie hoch es ist. Daran sieht man, was ein Programm gerade zeigt.
pub fn front_height() -> Option<(u32, i32)> {
    let guard = DESKTOP.lock();
    let desktop = guard.as_ref()?;
    let window = desktop.windows.iter().rfind(|w| w.is_program() && w.has(VISIBLE))?;
    Some((window.id, desktop.frame(window.id).height()))
}

/// Drückt in jedem sichtbaren Fenster F5 und liefert, wie lange dort schon etwas liegt, das niemand abholt.
pub fn press_f5() -> u64 {
    let desktop = DESKTOP.lock();
    let Some(desktop) = desktop.as_ref() else { return 0 };
    let shown = || desktop.windows.iter().filter(|w| w.is_program() && w.has(VISIBLE));
    let waits = |queue: &Queue| if queue.entries.lock().is_empty() { 0 } else { time::now().saturating_sub(queue.since.load(Relaxed)) };
    let longest = shown().filter_map(|w| w.owner.as_ref()).map(|owner| waits(&owner.queue)).max().unwrap_or(0);
    shown().for_each(|w| desktop.send(w.id, WM_KEYDOWN, 0x74, 0));
    longest
}

/// Die Warnung bei wenig Platz: Je Laufwerk steht nur die neueste da, und ihre Knöpfe tun, was darauf steht.
fn test_space() {
    use nt::{option::BAR_NO_PILL, space::Room};
    let on = |work: &mut dyn FnMut(&mut Desktop)| with(|desktop| work(desktop)).unwrap();
    while notice::next_space().is_some() {}
    let warn = |letter, room| notice::space(letter, "Daten", room, 9 << 30, 640 << 30);
    // Ab Werk kommt es in die Pille, und die zweite Warnung ersetzt die erste. Ein Klick daneben tut dasselbe wie „Aufräumen“.
    let look = with(|d| d.dock.look).unwrap();
    on(&mut |d| d.set_bar(bar::Look(look.0 & !BAR_NO_PILL)));
    warn(b'D', Room::Tight);
    warn(b'D', Room::Full);
    on(&mut |d| {
        d.age_pills(0);
        let pills = d.pills();
        assert!(d.notices.is_empty() && pills.len() == 1 && pills[0].0 && pills[0].1 == 1, "{pills:?}");
        d.click(pills[0].2.left + 80, pills[0].2.top + 20);
        assert!(d.pills().is_empty());
    });
    assert!(notice::next_space() == Some(notice::Space::Clean(b'D')) && notice::next_space().is_none());
    // Ein Klick in der Liste führt auch später noch dorthin.
    warn(b'F', Room::Tight);
    on(&mut |d| {
        let entry = d.pill_entries()[0];
        d.open_entry(entry);
        d.clear_pills();
    });
    assert!(notice::next_space() == Some(notice::Space::Clean(b'F')) && notice::next_space().is_none());
    // Ohne Pille ist es eine Karte.
    on(&mut |d| d.set_bar(bar::Look(look.0 | BAR_NO_PILL)));
    warn(b'D', Room::Tight);
    warn(b'D', Room::Full);
    on(&mut |d| {
        assert!(d.notices.len() == 1 && d.notices[0].title == "Daten (D:) ist fast voll" && d.notices[0].text == "Noch 9 GB von 640 GB frei.", "{} {}", d.notices[0].title, d.notices[0].text);
        d.paint();
        let area = d.notice_area();
        d.click(area.right - 30, area.bottom - 30);
        assert!(d.notices.is_empty());
    });
    assert!(notice::next_space() == Some(notice::Space::Clean(b'D')) && notice::next_space().is_none());
    warn(b'E', Room::Tight);
    on(&mut |d| {
        let area = d.notice_area();
        d.click(area.left + 30, area.bottom - 30);
    });
    assert!(notice::next_space() == Some(notice::Space::Mute(b'E')));
    notice::cleaned(9 << 30, [3, 1, 0], 17 << 30);
    on(&mut |d| {
        assert!(d.notices[0].title == "9 GB aufgeräumt" && d.notices[0].text.replace('\n', " ") == "Weg: ein Eintrag aus dem Papierkorb, alte temporäre Dateien. Jetzt sind 17 GB frei.", "{}", d.notices[0].text);
        d.paint();
        let area = d.notice_area();
        d.click(area.left + 30, area.bottom - 30);
    });
    assert!(notice::next_space() == Some(notice::Space::Stop));
    // Eine neue Tastatur fragt nach ihrem Layout.
    for (right, wants) in [(true, true), (false, false)] {
        notice::keyboard(7, "Deutsch", right);
        on(&mut |d| {
            assert!(d.notices[0].title == "Neue Tastatur" && d.notices[0].text == if right { "Sie meldet sich als Deutsch." } else { "Gerade gilt Deutsch." });
            d.paint();
            let area = d.notice_area();
            d.click(if right { area.right - 30 } else { area.left + 30 }, area.bottom - 30);
            assert!(d.notices.is_empty());
        });
        assert!(layouts::wants_detect() == wants && layouts::forget_kept() == !wants);
    }
    // Wer nur schließt, hat nichts gewählt.
    warn(b'E', Room::Full);
    on(&mut |d| {
        let area = d.notice_area();
        d.click(area.right - 20, area.top + 20);
        assert!(d.notices.is_empty());
    });
    assert!(notice::next_space().is_none());
    on(&mut |d| d.set_bar(look));
}
/// Stellt die Größe um, auch auf Stufen, die für diesen Bildschirm eigentlich zu groß sind.
pub fn test_scale(percent: i32) {
    with(|d| {
        d.recolor(None);
        (d.look_of_lock, d.lock_picture) = (nt::lock::LockLook::FIRST, None);
        d.rescale(Scale::new(percent))
    }).unwrap().unwrap();
}

/// Stellt die Leiste, wie sie ab Werk ist, und wirft Bilder weg, die bei Bedarf neu entstehen: ihre Symbole und die Zeiger.
pub fn test_forget_images() {
    with(|d| {
        d.set_bar(bar::Look(nt::option::BAR_FIRST));
        d.row.forget_signs();
        d.pointers = grafik::Pointers::default();
    }).unwrap();
}

pub fn tint() -> Option<u32> {
    with(|d| d.tint).unwrap()
}
/// Hängt weitere Bildschirme an oder nimmt sie wieder weg, wie es die Grafikkarte täte. Zu sehen sind sie nur im fertigen Bild.
pub fn plug(sizes: &[(i32, i32)]) {
    with(|d| {
        let mut all = d.sizes();
        all[1..].fill((0, 0));
        all[1..=sizes.len()].copy_from_slice(sizes);
        d.rearrange(d.scale, &all).unwrap();
        d.fit_screens();
    });
}
/// Zeigt auf den weiteren Bildschirmen alles in einer eigenen Größe, 0 = wie auf dem ersten.
pub fn enlarge(percents: [i32; 2]) {
    with(|d| (1..).zip(percents).for_each(|(output, percent)| d.enlarge(output, percent).unwrap()));
}
/// Auf jedem Bildschirm steht eine ganze Leiste, und was sie öffnet, kommt auf demselben.
fn bars(id: u32) {
    use nt::option::*;
    let middle = |area: Rect| ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    let click = |d: &mut Desktop, (x, y): (i32, i32)| {
        d.to(x, y);
        d.buttons(1);
        d.buttons(0);
    };
    with(|d| {
        let areas = d.areas();
        d.restore(id);
        d.maximize(id, true);
        let there = d.screen_of(&d.frame(id));
        for side in [BAR_TOP, BAR_LEFT, BAR_RIGHT, BAR_BOTTOM] {
            d.set_bar(bar::Look(side));
            assert!(d.frame(id) == d.work_on(there), "{side}: Vergrößertes passt nicht mehr");
            for (at, area) in areas.iter().enumerate() {
                let (home, work) = (d.home_on(at), d.work_on(at));
                assert!(home.meet(area) == home && work.meet(area) == work && home.meet(&work).is_empty(), "{side} {at}: {home:?} {work:?}");
                let (button, items) = d.slots_on(at);
                assert!(items.len() == d.slots_on(0).1.len() && items.iter().any(|item| item.0 == id), "{side} {at}: Programme fehlen");
                for (hit, place) in [(Hit::Start, button), (Hit::Clock, d.clock_on(at)), (Hit::Status, d.signs_on(at)), (Hit::Taskbar(items[0].0), items[0].1)] {
                    let (x, y) = middle(place);
                    assert!(d.hit(x, y) == hit && place.meet(&home) == place, "{side} {at}: {hit:?}");
                }
                // Startmenü und Kalender. Ist das Menü noch woanders offen, zieht es um.
                click(d, middle(button));
                assert!(d.start.open && d.menu_area().meet(&work) == d.menu_area(), "{side} {at}: {:?}", d.menu_area());
                click(d, middle(d.clock_on(at)));
                let calendar = d.popup.as_ref().unwrap().area;
                assert!(!d.start.open && d.has_calendar() && calendar.meet(&work) == calendar, "{side} {at}: {calendar:?}");
                d.paint();
                d.to(middle(work).0, middle(work).1);
                d.close_popup();
                click(d, middle(d.signs_on(at)));
                let control = d.popup.as_ref().unwrap().area;
                assert!(d.control().is_some() && control.meet(&work) == control, "{side} {at}: {control:?}");
                d.paint();
                d.close_popup();
                // Damit der Ring nicht für ein Trommeln hält, was nacheinander auf allen passiert.
                d.start.ring = Default::default();
            }
            click(d, middle(d.slots_on(0).0));
            d.start.ring = Default::default();
            click(d, middle(d.slots_on(1).0));
            assert!(d.start.open && d.menu_area().meet(&areas[1]) == d.menu_area(), "{side}: Menü zieht nicht um");
            d.close_start();
            d.start.ring = Default::default();
        }
        // Eine Leiste, die sich ausblendet, kommt nur dort wieder, wo der Zeiger ist.
        d.set_bar(bar::Look(BAR_HIDES));
        d.to(middle(areas[0]).0, 200);
        let run = |d: &mut Desktop| {
            let until = time::now() + 3 * SECOND;
            while d.animate_bar().is_some_and(|next| next < until) {
                assert!(time::now() < until, "Leiste kommt nicht zur Ruhe");
            }
        };
        run(d);
        assert!((0..3).all(|at| d.bar_zone(at).is_empty()));
        d.to(middle(areas[1]).0, areas[1].bottom - 1);
        run(d);
        assert!([0, 1, 2].map(|at| d.bar_zone(at).is_empty()) == [true, false, true]);
        d.set_bar(bar::Look::default());
        d.maximize(id, false);
    });
}
/// Gesperrt: die Uhr überall, das Anmelden dort, wo die Maus ist
fn locked() {
    with(|d| {
        let areas = d.areas();
        let picture = |d: &mut Desktop, at: usize| {
            d.keep_ground();
            d.compose(&areas[at]);
            d.on(at, |d| {
                let (mut sum, area) = (0u64, d.image.bounds());
                for y in area.top..area.bottom {
                    d.image.read(y).iter().for_each(|&pixel| sum = sum.rotate_left(5) ^ u64::from(pixel).wrapping_mul(0x9e37_79b9_7f4a_7c15));
                }
                sum
            })
        };
        d.to(areas[1].left + 40, areas[1].top + 40);
        // Den Übergang prüft `passage::test`.
        let look = d.dock.look;
        d.set_bar(bar::Look(look.0 & !nt::option::BAR_UNLOCK | nt::option::BAR_UNLOCK_NONE));
        d.lock(true);
        // Springt die Uhr gerade um, sieht es zu Recht anders aus.
        for attempt in 0.. {
            let minute = SystemTime::now().0 / 600_000_000;
            d.to(areas[1].left + 40, areas[1].top + 40);
            d.show_login();
            let (closed, open) = (picture(d, 2), picture(d, 1));
            // Hinüber: Das Anmelden zieht um, und der Bildschirm von eben zeigt wieder nur die Uhr.
            d.to(areas[2].left + 40, areas[2].top + 40);
            d.finish_lock();
            assert!(d.login_area().meet(&areas[2]) == d.login_area() && !d.login_area().is_empty());
            let (now_open, now_closed) = (picture(d, 2), picture(d, 1));
            d.to(areas[1].left + 40, areas[1].top + 40);
            d.finish_lock();
            assert!(d.login_area().meet(&areas[1]) == d.login_area());
            if SystemTime::now().0 / 600_000_000 == minute {
                assert!(closed != now_open && open != now_closed, "Das Anmelden bleibt stehen");
                assert!(picture(d, 2) == closed || SystemTime::now().0 / 600_000_000 != minute, "Reste vom Anmelden");
                // Mitten in der Bewegung hinüber: Beide bewegen sich, der eine hinaus, der andere herein. Am Ende steht es nur auf einem.
                d.show_login();
                d.to(areas[2].left + 40, areas[2].top + 40);
                assert!(d.animate_lock().is_some());
                scheduler::sleep_until(time::now() + 150 * MILLISECOND);
                d.animate_lock();
                assert!(d.login_stands() == [false, true, true], "{:?}", d.login_stands());
                d.finish_lock();
                assert!(d.login_stands() == [false, false, true]);
                break;
            }
            assert!(attempt < 3);
        }
        d.paint();
        d.lock = None;
        d.damage(d.all());
        d.look();
        d.set_bar(look);
    });
}
/// Die beiden weiteren liegen woanders, siehe `MODE_PLACE`. Danach sind sie wieder rechts.
fn arranged(id: u32, sides: [u32; 2]) {
    let place = |sides: [u32; 2]| with(|d| (1..).zip(sides).for_each(|(output, side)| d.put_at(output, side).unwrap()));
    with(|d| {
        d.restore(id);
        d.maximize(id, false);
        d.reshape(id, Rect::sized(d.areas()[1].left + 30, 40, 400, 300), d.find(id).unwrap().style).unwrap();
        assert!(d.screen_of(&d.frame(id)) == 1);
    });
    place(sides);
    with(|d| {
        let (areas, all) = (d.areas(), d.all());
        assert!(d.screen_of(&d.frame(id)) == 1, "{sides:?}: Das Fenster bleibt auf seinem Bildschirm");
        assert!(d.find(id).unwrap().scale == d.scale_on(1), "{sides:?}: Es ist nicht für seinen Bildschirm gezeichnet");
        assert!(areas[0].left == 0 && areas[0].top == 0 && d.image.bounds() == Rect::sized(0, 0, d.real_on(0).0, d.real_on(0).1));
        for (at, side) in (1..).zip(sides) {
            let (first, area) = (areas[0], areas[at]);
            // Neben dem anderen weiteren muss er nur neben ihm liegen.
            let (first, side) = (if side >> 2 & 3 == 0 { first } else { areas[(side >> 2 & 3) as usize] }, side & 3);
            assert!(match side {
                0 => area.left >= first.right,
                1 => area.right <= first.left,
                2 => area.bottom <= first.top,
                _ => area.top >= first.bottom,
            }, "{sides:?}: {area:?}");
            assert!((0..at).all(|other| areas[other].meet(&area).is_empty()), "{sides:?}: übereinander");
            // Jeder echte Punkt ist im Bild und gehört zu ihm.
            let (corner, size, scale) = (d.corner_on(at), d.real_on(at), d.scale_on(at));
            let real = Rect::sized(corner.0, corner.1, size.0, size.1);
            assert!(real == d.on(at, |d| d.image.bounds()) && real.meet(&scale.rect(&area)) == real, "{sides:?}: {real:?}");
            assert!((scale.to(area.left), scale.to(area.top)) == corner);
        }
        // Der Zeiger kommt hinüber.
        d.to(areas[0].left + 5, areas[0].top + 5);
        let (dx, dy) = [(0, 0), (-10, 0), (0, -10), (0, 0)][(sides[0] & 3) as usize];
        if (dx, dy) != (0, 0) {
            d.to(5 + dx, 5 + dy);
            assert!(d.screen_at(d.pointer) == Some(1), "{sides:?}: {:?}", d.pointer);
        }
        d.maximize(id, true);
        assert!(d.frame(id) == d.work_on(1), "{sides:?}");
        d.paint();
        assert_eq!(d.stale(&all), None, "{sides:?}");
        // Jeder zeigt seinen eigenen Hintergrund, von der ersten Zeile an.
        d.minimize(id);
        d.end_flights();
        d.to(5, 5);
        d.compose(&all);
        for at in 1..3 {
            d.on(at, |d| {
                let (corner, size, own) = (d.corner_on(at), d.real_on(at), d.others[at - 1].wallpaper.as_ref().unwrap());
                for y in (0..size.1 / 2).step_by(90) {
                    assert!(d.image.read(corner.1 + y) == own.read(y), "{sides:?} {at}: Zeile {y}");
                }
            });
        }
        d.restore(id);
    });
    bars(id);
    locked();
    place([0, 0]);
}
/// Weitere Bildschirme auf allen Seiten des ersten. Ein eigener Lauf je Größe, das zeichnet sehr viel.
pub fn test_sides(percent: i32) {
    // Die Konsole wirft sonst ihren Schatten auf den Bildschirm daneben.
    with(|d| d.minimize(1));
    let id = with(|d| d.add(None, 0, "Schirm".into(), Rect::sized(100, 80, 400, 300), CAPTION | MINIMIZABLE | MAXIMIZABLE | CLOSABLE | RESIZABLE | VISIBLE).unwrap()).unwrap();
    with(|d| d.rescale(Scale::new(percent)).unwrap());
    plug(&[(1024, 768), (1920, 1080)]);
    for sides in [[1, 1], [2, 2], [3, 3], [1, 2], [2, 1], [3, 0], [0, 3]] {
        arranged(id, sides);
    }
    // Frei verschoben: rechts tiefer, der dritte unter dem zweiten, dann links höher
    let placed = |side, at, shift| grafik::arrange::Wish { side, at, shift }.pack();
    // Je Größe eine davon, sonst dauert der Lauf zu lange. Alle anderen Lagen rechnet `grafik::arrange` in seinen eigenen Tests durch.
    arranged(id, if percent == 100 { [placed(0, 0, 333), placed(3, 1, 217)] } else { [placed(1, 0, -251), placed(2, 0, 401)] });
    plug(&[]);
    with(|d| {
        d.remove(id);
        d.rescale(Scale::ONE).unwrap();
    });
    println!("Test Anordnung: OK");
}
/// Jeder Bildschirm zeigt alles in einer eigenen Größe. Fenster passen sich an, sobald sie drüben sind, und dazwischen fehlt nirgends etwas.
pub fn test_mixed() {
    with(|d| d.minimize(1));
    let free = CAPTION | MINIMIZABLE | MAXIMIZABLE | CLOSABLE | RESIZABLE | VISIBLE;
    let id = with(|d| d.add(None, 0, "Schirm".into(), Rect::sized(100, 80, 400, 300), free).unwrap()).unwrap();
    plug(&[(1920, 1080), (1513, 929)]);
    enlarge([130, 118]);
    let placed = |side, at, shift| grafik::arrange::Wish { side, at, shift }.pack();
    for sides in [[0, 0], [placed(1, 0, -210), placed(3, 1, -90)], [placed(2, 0, -333), 3]] {
        arranged(id, sides);
    }
    with(|d| {
        assert!([0, 1, 2].map(|at| d.scale_on(at).percent()) == [100, 130, 118] && d.is_mixed());
        let (all, edge) = (d.all(), d.areas()[0].right);
        let paper = |d: &mut Desktop| {
            let window = d.window(id).unwrap();
            let area = window.image.bounds();
            grafik::Canvas::new(&mut window.image).real().fill(&area, 0x3366cc);
        };
        d.restore(id);
        d.maximize(id, false);
        d.to(5, 5);
        for look in [bar::Look::default(), bar::Look(nt::option::BAR_GLASS | nt::option::BAR_DOCK)] {
            d.set_bar(look);
            // Erst wenig drüben, dann viel: Der Inhalt ist durchgehend zu sehen, und gezeichnet wird für die Seite mit mehr davon.
            for (over, percent) in [(100, 100), (300, 130), (120, 100)] {
                d.set_frame(id, Rect::sized(edge - 400 + over, 80, 400, 300)).unwrap();
                paper(d);
                d.damage(all);
                d.paint();
                let window = d.find(id).unwrap();
                let client = window.client();
                let real = Scale::new(percent).to(client.width());
                assert!(window.scale.percent() == percent && window.image.bounds().right == real, "{over}: {:?}", window.scale);
                for x in [client.left + 3, edge - 1, edge, client.right - 3] {
                    assert!(d.seen((x, 250)) == 0x3366cc, "{over}: Loch bei {x}, {:#x}", d.seen((x, 250)));
                }
                assert_eq!(d.stale(&all), None, "{over}");
            }
            // Durchscheinend, mit durchsichtiger Farbe und mit eigener Deckkraft je Punkt
            for (alpha, key, deep) in [(128, None, false), (255, Some(0x3366cc), false), (200, None, true)] {
                let window = d.window(id).unwrap();
                (window.alpha, window.key, window.deep) = (alpha, key, deep);
                d.damage(all);
                d.paint();
                assert!((d.seen((edge + 10, 250)) == 0x3366cc) == (key.is_none() && alpha == 255), "{alpha} {key:?} {deep}");
                assert_eq!(d.stale(&all), None, "{alpha} {key:?} {deep}");
            }
            let window = d.window(id).unwrap();
            (window.alpha, window.key, window.deep) = (255, None, false);
            // Mit der Maus langsam hinüber und zurück, gezeichnet wird jedes Mal nur, was sich ändert.
            d.activate(id);
            let frame = d.frame(id);
            d.to(frame.left + 60, frame.top + 15);
            d.buttons(1);
            for step in (0..12).chain((0..12).rev()) {
                d.to(frame.left + 60 + 37 * step, frame.top + 15 + 5 * step);
                d.paint();
            }
            d.buttons(0);
            d.paint();
            assert_eq!(d.stale(&all), None, "Nach dem Ziehen bleibt etwas stehen");
        }
        d.set_bar(bar::Look::default());
        // Ein Menü und eine Bewegung direkt neben der Grenze
        d.to(d.areas()[1].left + 20, d.areas()[1].bottom - 10);
        for _ in 0..2 {
            d.toggle_start();
            d.paint();
            for _ in 0..3 {
                d.age_motions(40 * MILLISECOND);
                d.animate_motions();
                d.paint();
            }
            d.end_motions();
            d.paint();
            assert_eq!(d.stale(&all), None, "Startmenü");
        }
        // Was nicht passt, wird so groß wie möglich, und 0 folgt dem ersten.
        d.enlarge(1, 300).unwrap();
        assert!(d.scale_on(1).percent() == 180 && d.areas()[1].width() >= 1000);
        d.enlarge(1, 0).unwrap();
        d.enlarge(0, 110).unwrap();
        assert!([0, 1, 2].map(|at| d.scale_on(at).percent()) == [110, 110, 118]);
        d.enlarge(2, 0).unwrap();
        assert!(!d.is_mixed());
        d.remove(id);
        d.enlarge(1, 100).unwrap();
        d.enlarge(0, 130).unwrap();
        assert!(d.is_mixed());
    });
    super::rights::test_mixed();
    with(super::lock::test_mixed);
    with(super::pill::test_mixed);
    with(super::control::test_mixed);
    with(|d| {
        d.enlarge(1, 0).unwrap();
        d.enlarge(0, 100).unwrap();
    });
    plug(&[]);
    println!("Test Größen je Bildschirm: OK");
}
/// Fenster, Zeiger und Bild über mehrere Bildschirme
pub fn test_screens() {
    test_backdrop();
    let window = |frame: Rect, style: u32| with(|d| d.add(None, 0, "Schirm".into(), frame, style).unwrap()).unwrap();
    let free = CAPTION | MINIMIZABLE | MAXIMIZABLE | CLOSABLE | RESIZABLE | VISIBLE;
    for percent in [100, 125] {
        let id = window(Rect::sized(100, 80, 400, 300), free);
        with(|d| d.rescale(Scale::new(percent)).unwrap());
        plug(&[(1024, 768), (1920, 1080)]);
        with(|d| {
            let areas = d.areas();
            assert!(areas.len() == 3 && areas[1].left == areas[0].right && areas[2].left == areas[1].right);
            // Jeder echte Punkt gehört zu seinem Bildschirm, und das Bild ist groß genug.
            for other in &d.others {
                let (scale, bounds) = (other.view.scale, other.view.image.bounds());
                let left = scale.to(other.area.left);
                assert!(scale.to(other.area.right) >= left + other.size.0 && bounds == Rect::sized(left, scale.to(other.area.top), other.size.0, other.size.1));
                assert!(other.wallpaper.as_ref().unwrap().bounds() == Rect::new(0, 0, other.size.0, other.size.1));
            }
            // Der Zeiger kommt hinüber, aber nicht unter den kleineren Bildschirm.
            let (first, second) = (areas[0], areas[1]);
            d.to(first.right - 1, 20);
            d.to(first.right + 5, 20);
            assert!(d.pointer == (second.left + 5, 20));
            d.to(second.left + 5, second.bottom + 50);
            assert!(d.pointer == (second.left + 5, second.bottom - 1));
            d.to(-50, 20);
            assert!(d.pointer == (0, 20));
            // Hinüberziehen, vergrößern, zurück
            d.activate(id);
            let old = d.frame(id);
            d.to(old.left + 60, old.top + 15);
            d.buttons(1);
            d.to(second.left + 200, 60);
            d.buttons(0);
            let there = d.frame(id);
            assert!(d.screen_of(&there) == 1 && (there.width(), there.height()) == (old.width(), old.height()));
            d.maximize(id, true);
            assert!(d.frame(id) == d.work_on(1));
            d.carry_over(id, true);
            assert!(d.frame(id) == d.work_on(2) && d.find(id).unwrap().has(MAXIMIZED));
            d.carry_over(id, true);
            assert!(d.frame(id) == d.work_area());
            d.carry_over(id, false);
            assert!(d.frame(id) == d.work_on(2));
            d.maximize(id, false);
            assert!(d.screen_of(&d.frame(id)) == 2 && d.frame(id).width() == old.width());
            d.active = id;
            d.arrange(Act::Left);
            assert!(d.frame(id) == d.half_on(2, false));
            d.carry_over(id, false);
            assert!(d.frame(id) == d.half_on(1, false));
            // Wird die Leiste höher oder niedriger, geht ein vergrößertes Fenster mit, auf jedem Bildschirm und an jedem Rand.
            d.maximize(id, true);
            for (height, side) in [40, 50, 68].into_iter().flat_map(|height| (0..4).map(move |side| (height, side))) {
                d.set_bar(bar::Look(nt::option::bar_height_bits(height) | side));
                let (at, frame) = (d.screen_of(&d.frame(id)), d.frame(id));
                assert!(at == 1 && frame == d.work_on(at) && frame.meet(&d.home_on(at)).is_empty(), "{height} {side}: {frame:?}");
                assert!(side > 1 || d.home_on(at).height() == height);
                assert!((0..3).all(|at| d.areas()[at].meet(&d.home_on(at)) == d.home_on(at)), "{height} {side}");
            }
            d.set_bar(bar::Look::default());
            // Gezeichnet kommt überall genau der Hintergrund dieses Bildschirms heraus.
            d.minimize(id);
            d.end_flights();
            d.to(5, 5);
            d.dirty.clear();
            d.compose(&d.all());
            d.on(2, |d| {
                let own = d.others[1].wallpaper.as_ref().unwrap();
                for y in (0..d.scale.to(d.bar_reach(2).top)).step_by(90) {
                    assert!(d.image.read(y) == own.read(y), "Zeile {y}");
                }
            });
            d.restore(id);
        });
        bars(id);
        locked();
        // Ein anderer Hauptbildschirm verschiebt die übrigen. Ist einer weg, kommen seine Fenster zurück.
        plug(&[(1024, 768)]);
        with(|d| assert!(d.screen_of(&d.frame(id)) == 1));
        plug(&[]);
        with(|d| {
            let (frame, work) = (d.frame(id), d.work_area());
            assert!(d.others.is_empty() && frame.left >= 0 && frame.right <= work.right && frame.bottom <= work.bottom && d.bounds.contains(d.pointer.0, d.pointer.1));
            assert!(d.image.bounds() == Rect::new(0, 0, d.screen.width as i32, d.screen.height as i32));
            d.remove(id);
            d.rescale(Scale::ONE).unwrap();
        });
    }
    println!("Test Bildschirme: OK");
}
pub fn percent() -> i32 {
    with(|d| d.scale.percent()).unwrap()
}

pub fn lose_scene() {
    with(|d| d.lose_scene());
}
pub fn has_scene() -> bool {
    with(|d| d.has_scene()).unwrap()
}
/// Einzelne Punkte des Hintergrundbilds, einmal quer über den Schirm. Leert es danach, wenn `clear`.
pub fn wallpaper(clear: bool) -> Vec<u32> {
    let mut desktop = DESKTOP.lock();
    let Some(image) = desktop.as_mut().unwrap().wallpaper.as_mut() else { return Vec::new() };
    let (width, height) = (image.bounds().right, image.bounds().bottom);
    let found = (0..64).map(|i| image.read(i * height / 64)[(i * width / 64) as usize] & 0xff_ffff).collect();
    if clear {
        *image = Surface::new(width, height, 0).unwrap();
    }
    found
}

const THREAD: u32 = 0xffff_fff0;

impl Desktop {
    pub fn to(&mut self, x: i32, y: i32) {
        let by = Motion::By(x - self.pointer.0, y - self.pointer.1);
        self.mouse(Input { motion: by, buttons: self.buttons, wheel: 0 });
    }
    pub fn buttons(&mut self, buttons: u8) {
        self.mouse(Input { motion: Motion::By(0, 0), buttons, wheel: 0 });
    }
    /// Was ein Punkt auf einem Bildschirm zeigt, gefragt in den Punkten der Programme
    pub fn seen(&mut self, (x, y): (i32, i32)) -> grafik::Color {
        let at = self.screen_at((x, y)).unwrap();
        self.on(at, |d| d.image.span(d.scale.to(y), d.scale.to(x), d.scale.to(x) + 1)[0])
    }
    pub fn click(&mut self, x: i32, y: i32) {
        self.to(x, y);
        self.buttons(1);
        self.buttons(0);
    }
    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) {
        self.to(from.0, from.1);
        self.buttons(1);
        self.to((from.0 + to.0) / 2, (from.1 + to.1) / 2);
        self.to(to.0, to.1);
        self.buttons(0);
    }
    fn hold(&mut self, at: (i32, i32), down: bool) {
        self.to(at.0, at.1);
        self.buttons(down.into());
    }
    pub fn frame(&self, id: u32) -> Rect {
        self.find(id).unwrap().frame
    }
    fn press_key(&mut self, code: u8, c: Option<char>, keyboard: &Keyboard) {
        for down in [true, false] {
            self.key(Key { code, scan: 1, extended: false, down, c: c.filter(|_| down), dead: None }, keyboard);
        }
    }
}

/// Ein fremdes Programm darf weder Tasten mitlesen noch Tastatur oder Maus an sich reißen.
/// `victim` ist ein Fenster eines anderen Programms und danach wieder aktiv.
/// Der Schreibtisch bleibt hinten und überall, sein Inhalt liegt durchscheinend auf dem Hintergrundbild.
fn test_backdrop() {
    const DESK: u32 = THREAD - 20;
    let queue = Arc::new(Queue::new());
    let owner = Owner { thread: DESK, process: DESK, queue: queue.clone(), program: Program::unknown(), desk: crate::station::first(0).unwrap(), starter: 0, level: 0 };
    let new = |style| create(owner.clone(), 0, "Tisch".into(), [0, 0, 1, 1], style, 0).unwrap();
    let be = |id| backdrop(DESK, id, nt::window::BACKDROP_BE, Rect::default());
    let window = new(CAPTION | MINIMIZABLE | MAXIMIZABLE | VISIBLE);
    let desk = new(0);
    assert!(be(window) == Err(Status::ACCESS_DENIED), "Ein Fenster mit Rahmen");
    assert!(backdrop(DESK + 1, desk, nt::window::BACKDROP_BE, Rect::default()).is_err(), "Ein fremdes Fenster");
    assert!(backdrop(DESK, desk, nt::window::BACKDROP_MENU, Rect::default()) == Err(Status::ACCESS_DENIED));
    be(desk).unwrap();
    let second = new(0);
    assert!(be(second) == Err(Status::ACCESS_DENIED), "Zwei für einen Benutzer");
    set_position(DESK, desk, [0; 4], SET_SHOWN).unwrap();
    for flags in [SET_PLACE, SET_SIZE, SET_MINIMIZED, SET_MAXIMIZED, SET_RESTORED, SET_BARE] {
        assert!(set_position(DESK, desk, [5, 5, 50, 50], flags) == Err(Status::ACCESS_DENIED), "{flags:#x}");
    }
    let solid = |color: u32| move |_: i32, _: i32, row: &mut [u32]| {
        row.fill(color);
        Ok(())
    };
    for percent in [100, 125] {
        test_scale(percent);
        plug(&[(1024, 768)]);
        with(|d| {
            assert!(d.windows[0].id == desk && d.frame(desk) == d.all() && d.windows[0].sheet.as_ref().unwrap().used() == 0);
            let shown = |d: &Desktop| d.windows.iter().filter(|w| w.is_in_the_way()).count();
            // Nach vorn kommt er nie, auch nicht mit der Tastatur.
            d.activate(desk);
            assert!(d.active == desk && d.windows[0].id == desk);
            assert!(!d.is_full(0) && !d.is_full(1), "Vor dem Schreibtisch bleiben Leiste und Pille");
            d.put_behind(window);
            assert!(d.windows[0].id == desk);
            d.activate(window);
            // Alles weg und wieder da, er selbst bleibt stehen.
            let before = shown(d);
            assert!(before > 0);
            d.toggle_windows();
            assert!(shown(d) == 0 && d.find(desk).unwrap().is_shown());
            d.toggle_windows();
            assert!(shown(d) == before);
            // Freie Stellen gehören ihm, auf beiden Bildschirmen.
            d.toggle_windows();
            let other = d.areas()[1];
            for at in [(300, 300), (other.left + 300, 300)] {
                assert!(d.hit(at.0, at.1) == Hit::Window(desk, Part::Client));
            }
            d.toggle_windows();
        }).unwrap();
        // Halb durchscheinendes Rot: zu sehen ist die Mischung, belegt sind nur die Kacheln darunter.
        with(|d| d.toggle_windows()).unwrap();
        present(DESK, None, desk, Rect::sized(120, 120, 20, 20), solid(0x8080_0000)).unwrap();
        with(|d| {
            assert!(d.find(desk).unwrap().sheet.as_ref().unwrap().used() == 4);
            d.to(600, 500);
            d.dirty.clear();
            d.compose(&d.all());
            let paper = |x: usize, y: i32| d.wallpaper.as_ref().map(|image| image.read(y)[x]);
            if let (Some(inside), Some(outside)) = (paper(130, 130), paper(150, 130)) {
                assert!(d.image.read(130)[130] == paint::lay(inside, 0x8080_0000, 255) && d.image.read(130)[150] == outside);
            }
            d.toggle_windows();
        }).unwrap();
        present(DESK, None, desk, Rect::sized(120, 120, 20, 20), solid(0)).unwrap();
        with(|d| assert!(d.find(desk).unwrap().sheet.as_ref().unwrap().used() == 0, "Leere Kacheln bleiben liegen")).unwrap();
        // Ganz am Rand und darüber hinaus
        let (right, bottom) = with(|d| d.sheet_size()).unwrap();
        present(DESK, None, desk, Rect::sized(right - 3, bottom - 3, 50, 50), solid(0xff00_ff00)).unwrap();
        present(DESK, None, desk, Rect::sized(-20, -20, 25, 25), solid(0xff00_ff00)).unwrap();
        plug(&[]);
        with(|d| assert!(d.frame(desk) == d.all() && d.windows[0].sheet.as_ref().unwrap().used() == 0)).unwrap();
    }
    test_scale(100);
    // Ein Bild am Zeiger gibt es nur, solange das Fenster mit gedrückter Taste zieht.
    let picture = || Surface::new(30, 20, 0xff00_00ff);
    let refused = Err(Status::ACCESS_DENIED);
    assert!(may_carry(DESK, desk, (30, 20)) == refused && set_carried(DESK, desk, picture(), (0, 0)) == refused);
    with(|d| {
        d.toggle_windows();
        d.hold((300, 300), true);
    }).unwrap();
    set_capture(DESK, desk).unwrap();
    assert!(may_carry(DESK, desk, (0, 20)) == Err(Status::INVALID_PARAMETER) && may_carry(DESK, desk, (481, 20)) == Err(Status::INVALID_PARAMETER));
    assert!(may_carry(DESK, window, (30, 20)) == refused);
    set_carried(DESK, desk, picture(), (10, 5)).unwrap();
    with(|d| {
        d.to(400, 320);
        d.compose(&d.all());
        assert!(d.image.read(330)[415] & 0xff_ffff == 0xff && d.image.read(330)[345] & 0xff_ffff != 0xff);
        d.hold((400, 320), false);
        assert!(d.carried.is_none(), "Hängt nach dem Loslassen noch am Zeiger");
        d.toggle_windows();
    }).unwrap();
    thread_gone(DESK);
    with(|d| assert!(d.backdrops() == 0)).unwrap();
    println!("Test Schreibtisch: OK");
}
fn test_spy(victim: u32) {
    const SPY: u32 = THREAD - 1;
    let queue = Arc::new(Queue::new());
    let owner = Owner { thread: SPY, process: SPY, queue: queue.clone(), program: Program::unknown(), desk: crate::station::first(0).unwrap(), starter: 0, level: 0 };
    let keyboard = Keyboard::default();
    let key = |down| Key { code: b'X', scan: 1, extended: false, down, c: None, dead: None };
    let active = || with(|d| d.active).unwrap();
    let seen = || desktop_info(SPY).unwrap()[8..16].iter().any(|word| *word != 0);
    // Gedrückt, bevor es nach vorn kam: geht es nichts an, auch wenn die Taste sich wiederholt.
    with(|d| d.key(key(true), &keyboard));
    let spy = create(owner, 0, "Spion".into(), [500, 100, 200, 200], CAPTION | VISIBLE, 0).unwrap();
    assert!(active() == spy, "Ein neues Programm kommt nach vorn");
    with(|d| d.key(key(true), &keyboard));
    assert!(!seen(), "Taste eines anderen Programms sichtbar");
    with(|d| d.key(key(false), &keyboard));
    with(|d| d.key(key(true), &keyboard));
    assert!(seen(), "Eigene Taste nicht sichtbar");
    // Versteckt es sich, ist wieder ein anderes dran, und dabei bleibt es.
    set_capture(SPY, spy).unwrap();
    set_position(SPY, spy, [0; 4], SET_HIDDEN).unwrap();
    with(|d| {
        assert!(d.capture == 0 && d.active != spy);
        d.activate(victim);
        d.key(key(false), &keyboard);
        d.key(key(true), &keyboard);
        d.to(150, 180);
        d.buttons(1);
    });
    set_position(SPY, spy, [0; 4], SET_SHOWN | SET_ACTIVE).unwrap();
    let info = desktop_info(SPY).unwrap();
    assert!(active() == victim && info[5] == 0 && info[6] == 0 && !seen(), "Fenster drängt sich vor");
    assert!(set_capture(SPY, spy) == Err(Status::ACCESS_DENIED));
    assert!(window_info(SPY, None, victim) == Err(Status::ACCESS_DENIED));
    let covers = || with(|d| d.at(spy) > d.at(victim)).unwrap();
    assert!(!covers(), "Fenster verdeckt das aktive");
    // Auch nicht, wenn es gar nicht aktiv werden will.
    set_position(SPY, spy, [0; 4], SET_HIDDEN).unwrap();
    with(|d| d.raise(spy));
    set_position(SPY, spy, [0; 4], SET_SHOWN).unwrap();
    assert!(!covers(), "Fenster verdeckt das aktive ohne zu fragen");
    // Wer nicht nach vorn darf, kommt auch nicht über ein gestartetes Programm dorthin. Wer es noch darf,
    // teilt sich sein einziges Mal mit allen, die es startet, auch über mehrere Stufen.
    let [fresh, first, second, helper, deep] = [2, 3, 4, 5, 6].map(|n| THREAD - n);
    for (parent, child) in [(SPY, helper), (fresh, first), (fresh, second)] {
        child_started(parent, child, None);
    }
    child_started(first, deep, None);
    let may = |process: u32| with(|d| !d.known.contains(&d.head_of(process))).unwrap();
    assert!([SPY, helper, fresh, first, second, deep].map(may) == [false, false, true, true, true, true]);
    assert!(with(|d| d.may_come_forward(deep)).unwrap());
    assert!([fresh, first, second, deep].iter().all(|&p| !may(p) && !with(|d| d.may_come_forward(p)).unwrap()), "Das eine Mal gab es öfter");
    with(|d| {
        d.buttons(0);
        d.key(key(false), &keyboard);
        // Der Benutzer darf es natürlich holen.
        d.click(600, 110);
        assert!(d.active == spy);
    });
    set_capture(SPY, spy).unwrap();
    with(|d| {
        d.activate(victim);
        assert!(d.capture == 0, "Maus bleibt beim alten Fenster");
        // So groß wie die Arbeitsfläche und dann vergrößert: Der Rahmen bleibt gleich, der Inhalt wächst.
        let work = d.work_area();
        d.set_frame(spy, work).unwrap();
        for on in [true, false] {
            d.maximize(spy, on);
            let window = d.find(spy).unwrap();
            let (image, client) = (window.image.bounds(), window.client());
            assert!((image.right, image.bottom) == (client.width(), client.height()), "Bild passt nicht zum Inhalt");
            d.paint();
        }
    });
    thread_gone(SPY);
    assert!(active() == victim);
}

/// Ein Fenster aus einem anderen Prozess, eingehängt in dieses: Bild, Maus, Tasten und wer das überhaupt darf
fn test_hosted() {
    const HOST: u32 = THREAD - 20;
    const GUEST: u32 = THREAD - 21;
    const DEEP: u32 = THREAD - 22;
    let desk = crate::station::first(0).unwrap();
    let unknown = Program::unknown();
    let queues = [(); 3].map(|()| Arc::new(Queue::new()));
    let new = |process, queue: &Arc<Queue>, starter, area| {
        let owner = Owner { thread: process, process, queue: queue.clone(), program: Program::unknown(), desk: desk.clone(), starter, level: 5 };
        create(owner, 0, "Gast".into(), area, CAPTION | VISIBLE, 0).unwrap()
    };
    let (guest, host) = (new(GUEST, &queues[1], HOST, [600, 60, 120, 100]), new(HOST, &queues[0], 0, [100, 100, 300, 200]));
    let caller = |process, level| Caller { process, parent: 0, program: Some(&unknown), desk: desk.clone(), level };
    let room = [20, 30, 20, 30, 120, 110];
    let hang = |who: &Caller, open| embed(who, guest, host, 5, room, open);
    // Nur wer ihn gestartet hat und nicht weniger darf, und nur in ein eigenes Fenster
    let refused = Err(Status::INVALID_HANDLE);
    for (process, level) in [(HOST, 4), (HOST + 5, 9), (GUEST, 9)] {
        assert!(hang(&caller(process, level), true) == refused, "{process} {level}");
    }
    assert!(hang(&Caller { program: None, ..caller(HOST, 9) }, true) == refused, "Trotz Einschränkung im Job");
    let owner = caller(HOST, 5);
    hang(&owner, true).unwrap();
    assert!(send_letter(&caller(HOST, 4), guest, LETTER_ASKS, [1, 0], Data::new(0, |_| Ok(())).unwrap()).is_err());
    let heard = |queue: &Queue| queue.entries.lock().drain(..).map(|m| (m[0] as u32, m[1] as u32, m[2], m[3])).collect::<Vec<_>>();
    set_position(GUEST, guest, [10, 5, 200, 40], SET_PLACE | SET_SIZE).unwrap();
    let client = with(|d| d.find(host).unwrap().client()).unwrap();
    let (left, top) = (client.left + 30, client.top + 35);
    const BLUE: u32 = 0x10_20f0;
    present(GUEST, None, guest, Rect::new(0, 0, 200, 40), |_, _, row| {
        row.fill(BLUE);
        Ok(())
    }).unwrap();
    with(|d| {
        let window = d.find(guest).unwrap();
        assert!(window.frame == Rect::sized(left, top, 200, 40) && window.client() == window.frame, "{:?}", window.frame);
        // Rechts ist im Elternfenster kein Platz mehr.
        assert!(window.seen() == Rect::sized(left, top, 90, 40), "{:?}", window.seen());
        assert!(d.at(guest) > d.at(host) && d.active == host);
        // Er zeigt sein Bild nur dort.
        // Das Startmenü aus dem Test davor geht noch zu und läge sonst darüber.
        d.end_motions();
        d.damage(d.find(guest).unwrap().area());
        d.to(0, 0);
        d.paint();
        let row = d.image.read(top + 20);
        assert!(row[left as usize + 50] == BLUE && row[left as usize + 100] != BLUE, "{:x} {:x}", row[left as usize + 50], row[left as usize + 100]);
    });
    queues.iter().for_each(|queue| drop(heard(queue)));
    // Ein Klick trifft ihn, daneben den Gastgeber. Vorn bleibt immer der.
    with(|d| {
        d.click(left + 50, top + 20);
        d.click(left + 100, top + 20);
        assert!(d.active == host);
    });
    let clicks = |queue| heard(queue).into_iter().filter(|m| m.1 == WM_LBUTTONDOWN).map(|m| m.0).collect::<Vec<_>>();
    assert!(clicks(&queues[1]) == [guest] && clicks(&queues[0]) == [host]);
    // Die Tasten bekommt immer nur einer.
    let keyboard = Keyboard::default();
    let typed = || {
        with(|d| [true, false].map(|down| d.key(Key { code: b'X', scan: 1, extended: false, down, c: None, dead: None }, &keyboard)));
        [0, 1].map(|at: usize| heard(&queues[at]).iter().any(|m| m.1 == WM_KEYDOWN))
    };
    assert!(typed() == [true, false]);
    assert!(give_keys(HOST, guest).is_err());
    give_keys(GUEST, guest).unwrap();
    assert!(heard(&queues[0]).iter().any(|m| (m.0, m.1) == (host, EVENT_UNFOCUS)) && typed() == [false, true]);
    give_keys(HOST, host).unwrap();
    assert!(heard(&queues[1]).iter().any(|m| (m.0, m.1) == (guest, EVENT_UNFOCUS)) && typed() == [true, false]);
    // Er geht mit und verschwindet mit.
    let shown = || with(|d| (d.find(guest).unwrap().frame.left, d.find(guest).unwrap().is_shown())).unwrap();
    set_position(HOST, host, [150, 100, 300, 200], SET_PLACE).unwrap();
    assert!(shown() == (left + 50, true));
    hang(&owner, false).unwrap();
    assert!(!shown().1, "Elternfenster versteckt");
    hang(&owner, true).unwrap();
    set_position(HOST, host, [0; 4], SET_HIDDEN).unwrap();
    assert!(!shown().1, "Gastgeber versteckt");
    set_position(HOST, host, [0; 4], SET_SHOWN).unwrap();
    assert!(shown().1);
    // Auskunft bekommt der Gast auch über seinen Gastgeber, sonst keiner.
    let info = embedded(&caller(GUEST, 1), guest).unwrap();
    assert!(info[..2] == [host.into(), 5] && info[4] == 1);
    assert!(window_info(GUEST, Some(&caller(GUEST, 1)), host).is_ok() && window_info(GUEST, Some(&caller(HOST + 5, 9)), host).is_err());
    assert!(embedded(&caller(HOST + 5, 9), guest) == Err(Status::INVALID_HANDLE));
    assert!(embed(&caller(HOST + 5, 9), guest, 0, 0, [0; 6], false) == refused);
    // In ihm liegt noch einer aus einem dritten Prozess. Der ist nur zu sehen, wo auch der erste zu sehen ist.
    let inner = new(DEEP, &queues[2], GUEST, [0, 0, 300, 300]);
    embed(&caller(GUEST, 5), inner, guest, 6, [10, 5, 0, 0, 200, 30], true).unwrap();
    let nested = || with(|d| (d.find(inner).unwrap().seen(), d.find(inner).unwrap().is_shown(), d.find(inner).unwrap().outermost())).unwrap();
    let left = left + 50;
    assert!(nested() == (Rect::new(left + 10, top + 5, left + 90, top + 30), true, host), "{:?}", nested());
    set_position(HOST, host, [100, 100, 300, 200], SET_PLACE).unwrap();
    let left = left - 50;
    assert!(nested().0 == Rect::new(left + 10, top + 5, left + 90, top + 30), "{:?}", nested());
    // Gesperrt lässt er die Maus durch.
    let hit = || with(|d| match d.hit(left + 50, top + 20) {
        Hit::Window(id, _) => id,
        _ => 0,
    });
    assert!(hit() == Some(inner));
    set_position(DEEP, inner, [0; 4], SET_DISABLED).unwrap();
    assert!(hit() == Some(guest));
    hang(&owner, false).unwrap();
    assert!(!nested().1);
    hang(&owner, true).unwrap();
    assert!(nested().1);
    // Den Kreis und fremde Hände lehnt er ab.
    assert!(embed(&owner, inner, host, 5, room, true) == refused);
    thread_gone(DEEP);
    // Gelöst sieht er wieder aus wie vorher.
    embed(&owner, guest, 0, EMBED_FREE, [0; 6], false).unwrap();
    with(|d| assert!(!d.find(guest).unwrap().is_hosted() && d.find(guest).unwrap().has(CAPTION) && d.frame(guest) == Rect::sized(10, 5, 200, 40), "{:?}", d.frame(guest)));
    hang(&owner, true).unwrap();
    heard(&queues[1]);
    thread_gone(HOST);
    assert!(heard(&queues[1]).iter().any(|m| (m.0, m.1) == (guest, EVENT_ORPHAN)) && !shown().1);
    thread_gone(GUEST);
}

/// Dateien gehen nur dorthin, wo der Benutzer sie aus dem Absender heraus losgelassen hat, und nur einmal.
fn test_carry() {
    const FROM: u32 = THREAD - 10;
    const TO: u32 = THREAD - 11;
    let queues = [Arc::new(Queue::new()), Arc::new(Queue::new())];
    let new = |process: u32, queue: &Arc<Queue>, left| {
        let owner = Owner { thread: process, process, queue: queue.clone(), program: Program::unknown(), desk: crate::station::first(0).unwrap(), starter: 0, level: 0 };
        create(owner, 0, "Ziehen".into(), [left, 100, 200, 200], CAPTION | VISIBLE, 0).unwrap()
    };
    let (from, to) = (new(FROM, &queues[0], 100), new(TO, &queues[1], 400));
    let list = || Data::new(3, |bytes| {
        bytes.copy_from_slice(b"abc");
        Ok(())
    }).unwrap();
    let give = |admin| give_files(FROM, admin, 3, list()).map(drop);
    let refused = Err(Status::ACCESS_DENIED);
    // Zieht aus dem Inhalt des einen in den des anderen. Der Absender hält die Maus fest wie jedes Programm beim Ziehen.
    let pull = |target: (i32, i32), over: Result<u32, Status>| {
        with(|d| {
            d.activate(to);
            d.activate(from);
            d.hold((200, 200), true);
        });
        set_capture(FROM, from).unwrap();
        assert!(over_files(FROM, false) == Ok(nt::window::DROP_OWN) && over_files(TO, false).is_err());
        assert!(give(false) == refused, "Dateien vor dem Loslassen");
        with(|d| d.to(target.0, target.1));
        assert!(over_files(FROM, false) == over, "{target:?}");
        with(|d| d.hold(target, false));
        set_capture(FROM, 0).unwrap();
    };
    let inside = (500, 200);
    pull(inside, Ok(nt::window::DROP_REFUSES));
    assert!(give(false) == refused, "Fenster hat nicht zugestimmt");
    assert!(accept_files(FROM, to, true, false) == refused);
    accept_files(TO, to, true, false).unwrap();
    pull((500, 105), Ok(nt::window::DROP_REFUSES)); // Titelleiste
    assert!(give(false) == refused);
    pull(inside, Ok(nt::window::DROP_TAKES));
    assert!(give_files(TO, false, 3, list()).is_err(), "Ein Dritter nutzt das Loslassen");
    let reply = give_files(FROM, false, 3, list()).unwrap();
    assert!(give(false) == refused, "Zweimal bei einem Loslassen");
    let letter = queues[1].take_letter(9).ok().unwrap();
    assert!(letter.info() == [u64::from(to) | nt::window::LETTER_FILES, 500 | 200 << 32, 3, 3] && letter.data.bytes == b"abc");
    letter.answer.give(1);
    assert!(reply.value() == Some(1) && with(|d| d.active) == Some(to), "Empfänger kommt nicht nach vorn");
    // Ein Klick danach macht das alte Loslassen ungültig.
    pull(inside, Ok(nt::window::DROP_TAKES));
    with(|d| d.click(200, 200));
    assert!(give(false) == refused, "Altes Loslassen gilt noch");
    // Ein Klick in den Inhalt holt das Fenster eines anderen Programms sofort nach vorn.
    with(|d| {
        d.activate(to);
        d.click(200, 200);
        assert!(d.active == from, "Fremdes Fenster bleibt hinten");
    });
    // Ohne Administratorrechte kommt nichts bei einem Programm mit ihnen an, umgekehrt schon.
    accept_files(TO, to, true, true).unwrap();
    pull(inside, Ok(nt::window::DROP_REFUSES));
    assert!(give(false) == refused);
    pull(inside, Ok(nt::window::DROP_REFUSES));
    assert!(give(true).is_ok());
    accept_files(TO, to, false, false).unwrap();
    pull(inside, Ok(nt::window::DROP_REFUSES));
    assert!(give(true) == refused);
    thread_gone(FROM);
    thread_gone(TO);
}

/// Der Schatten rechnet zeilenweise und in Stücken. Herauskommen muss dasselbe wie Punkt für Punkt.
fn test_shadow() {
    const SIDE: i32 = 260;
    let ground = |x: i32, y: i32| (x * 7919 ^ y * 104_729) as u32 & 0xff_ffff;
    let middle = Rect::new(60, 50, 180, 170);
    for (frame, inset, strength, percent) in [(middle, 12, 72, 100), (middle, 0, 36, 100),
        (Rect::new(-90, -70, 90, 200), 12, 72, 100), (Rect::new(40, 40, 70, 60), 0, 72, 100),
        (Rect::new(30, 30, 100, 90), 12, 48, 150)] {
        let scale = Scale::new(percent);
        let mut image = Surface::new(SIDE, SIDE, 0).unwrap();
        for y in 0..SIDE {
            (0..).zip(grafik::Pixels::row(&mut image, y)).for_each(|(x, pixel)| *pixel = ground(x, y));
        }
        image.set_scale(scale);
        // In zwei Stücken, damit auch Ränder von Teilbildern vorkommen
        for part in [Rect::new(0, 0, 77, SIDE), Rect::new(77, 0, SIDE, SIDE)] {
            paint::shadow(&mut grafik::Canvas::new(&mut image).clipped(&part), frame, inset, strength);
        }
        let (area, real, inset) = (scale.rect(&frame.grown(SHADOW)), scale.rect(&frame), scale.size(inset));
        for (x, y) in (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y))) {
            let inside = real.contains(x, y) && ((real.top + inset..real.bottom - inset).contains(&y)
                || (real.left + inset..real.right - inset).contains(&x));
            let wanted = match area.contains(x, y) && !inside {
                true => grafik::mix(ground(x, y), 0x14121a, paint::shade_at(real, scale, x, y, strength)),
                false => ground(x, y),
            };
            assert!(image.read(y)[x as usize] == wanted, "Schatten bei {x}, {y} zu {frame:?}, {percent} %");
        }
    }
}

/// Durch blasse Fenster und durchsichtige Stellen sieht und klickt man auf das, was dahinter liegt.
fn test_opacity() {
    const FRONT: u32 = THREAD - 7;
    let owner = Owner { thread: FRONT, process: FRONT, queue: Arc::new(Queue::new()), program: Program::unknown(), desk: crate::station::first(0).unwrap(), starter: 0, level: 0 };
    let frame = [300, 200, 200, 160];
    let [back, front] = [0, 0].map(|_| create(owner.clone(), 0, "Glas".into(), frame, VISIBLE, 0).unwrap());
    let fill = |id, left, color| present(FRONT, None, id, Rect::new(left, 0, 200, 160), |_, _, row| {
        row.fill(color);
        Ok(())
    }).unwrap();
    fill(back, 0, 0x204060);
    fill(front, 0, 0xe0a080);
    fill(front, 100, 0xff00ff);
    with(|d| d.raise(front));
    // Links steht eine gewöhnliche Farbe, rechts die, die durchsichtig sein kann.
    let look = || with(|d| {
        d.to(0, 0);
        d.paint();
        let row = d.image.read(300);
        let hit = |x| match d.hit(x, 300) {
            Hit::Window(id, _) => id,
            _ => 0,
        };
        ([row[350], row[450]], [hit(350), hit(450)])
    }).unwrap();
    let half = |color| grafik::mix(0x204060, color, 128);
    for (alpha, key, colors, hits) in [
        (255, NO_KEY, [0xe0a080, 0xff00ff], [front, front]),
        (128, NO_KEY, [half(0xe0a080), half(0xff00ff)], [front, front]),
        (255, 0xff00ff, [0xe0a080, 0x204060], [front, back]),
        (128, 0xff00ff, [half(0xe0a080), 0x204060], [front, back]),
        (0, NO_KEY, [0x204060; 2], [back; 2]),
        (255, NO_KEY, [0xe0a080, 0xff00ff], [front, front]),
    ] {
        set_opacity(FRONT, front, alpha, key).unwrap();
        assert!(look() == (colors, hits), "Deckkraft {alpha}, Farbe {key:x}: {:x?}", look());
    }
    // Deckkraft je Punkt, und wieder zurück
    set_opacity(FRONT, front, 255, PER_PIXEL).unwrap();
    assert!(look() == ([0x204060; 2], [back; 2]), "Bis etwas kommt, ist es leer");
    let deep = |alpha, colors, hits| {
        set_opacity(FRONT, front, alpha, PER_PIXEL).unwrap();
        assert!(look() == (colors, hits), "Deckkraft {alpha} je Punkt: {:x?}", look());
    };
    fill(front, 0, 0x8070_5040);
    fill(front, 100, 0x00ff_ffff); // heller als erlaubt
    let over = |color, own| grafik::mix(0x204060, color, own);
    deep(255, [0x70_5040 + over(0, 128), 0x204060], [front, back]);
    fill(front, 100, 0xff12_3456);
    deep(255, [0x70_5040 + over(0, 128), 0x12_3456], [front, front]);
    // Ein Fünftel von 128: (0x70, 0x50, 0x40) / 5 + (0x20, 0x40, 0x60) * 0,9
    deep(51, [0x33_4a63, over(0x12_3456, 51)], [back, front]);
    assert!(set_opacity(FRONT, front, 256, PER_PIXEL) == Err(Status::INVALID_PARAMETER));
    set_opacity(FRONT, front, 255, NO_KEY).unwrap();
    assert!(look() == ([0x70_5040, 0x12_3456], [front, front]), "{:x?}", look());
    fill(front, 0, 0xe0a080);
    fill(front, 100, 0xff00ff);
    // Stückweise gezeichnet sieht es genauso aus wie am Stück.
    set_position(FRONT, front, [320, 210, 0, 0], SET_PLACE).unwrap();
    with(|d| d.set_style(front, 0, CAPTION).unwrap());
    assert!(set_opacity(FRONT, front, 255, PER_PIXEL) == Err(Status::NOT_SUPPORTED), "Mit Rahmen");
    set_opacity(FRONT, front, 100, 0xff00ff).unwrap();
    let area = Rect::new(280, 180, 560, 420);
    let sum = |d: &mut Desktop| (area.top..area.bottom).flat_map(|y| d.image.read(y)[280..560].to_vec())
        .fold(0u64, |sum, pixel| sum.wrapping_mul(31).wrapping_add(pixel.into()));
    with(|d| {
        d.paint();
        d.compose(&area);
        let whole = sum(d);
        for y in (area.top..area.bottom).step_by(17) {
            for x in (area.left..area.right).step_by(23) {
                d.compose(&Rect::sized(x, y, 23, 17).meet(&area));
            }
        }
        assert!(sum(d) == whole, "Stückweise sieht es anders aus");
    });
    thread_gone(FRONT);
}

/// Versteckte Fenster kosten kein Bild, gezeigte bleiben begrenzt, und beides hat ein Ende.
fn test_many() {
    const MANY: u32 = THREAD - 6;
    let owner = Owner { thread: MANY, process: MANY, queue: Arc::new(Queue::new()), program: Program::unknown(), desk: crate::station::first(0).unwrap(), starter: 0, level: 0 };
    let work = with(|d| d.work_area()).unwrap();
    let hidden = |style| create(owner.clone(), 0, "Viele".into(), [0, 0, work.width(), work.height()], CAPTION | style, 0);
    let all: Vec<u32> = (0..MAX_OWN_WINDOWS).map(|_| hidden(0).unwrap()).collect();
    assert!(hidden(0) == Err(Status::INSUFFICIENT_RESOURCES), "Beliebig viele Fenster");
    let empty = |id: u32| with(|d| d.find(id).unwrap().image.bounds().is_empty()).unwrap();
    // Zeichnen, Verschieben und Größe ändern geht auch, solange es kein Bild gibt.
    let area = Rect::sized(0, 0, 50, 50);
    present(MANY, None, all[0], area, |_, _, _| panic!("Liest ohne Bild")).unwrap();
    set_position(MANY, all[0], [10, 10, 300, 200], SET_PLACE | SET_SIZE).unwrap();
    assert!(empty(all[0]) && empty(all[1]));
    // Klein gemacht, ohne je zu sehen gewesen zu sein, und dann hergeholt
    set_position(MANY, all[0], [0; 4], SET_MINIMIZED).unwrap();
    set_position(MANY, all[0], [0; 4], SET_RESTORED).unwrap();
    with(|d| {
        let window = d.find(all[0]).unwrap();
        assert!(window.is_shown() && window.image.bounds().right == window.client().width(), "Kein Bild beim Zeigen");
        d.paint();
    });
    let shown = all[1..].iter().take_while(|&&id| set_position(MANY, id, [0; 4], SET_SHOWN).is_ok()).count();
    assert!((4..12).contains(&shown), "{shown} große Fenster gleichzeitig");
    let refused = all[shown + 1];
    assert!(set_position(MANY, refused, [0; 4], SET_SHOWN) == Err(Status::INSUFFICIENT_RESOURCES) && empty(refused));
    with(|d| d.paint());
    thread_gone(MANY);
}

/// Bereich, in dem sich zwei Bilder unterscheiden
/// Auch auf feinen Bildschirmen und an jeder Stelle steht eine neue Zeile der Konsole ganz da, ohne einen Rest der alten.
fn test_console_places() {
    with(|d| {
        let (id, before) = (d.console.window, d.scale);
        let frame = d.window(id).unwrap().frame;
        let mut steps = Surface::new(d.image.bounds().right, d.image.bounds().bottom, 0).unwrap();
        for percent in [125, 150] {
            d.rescale(Scale::new(percent)).unwrap();
            for at in 0..4 {
                d.set_frame(id, Rect::sized(40 + at, 40 + at, 420, 260)).unwrap();
                d.activate(id);
                d.paint();
                let columns = d.console.front().unwrap().columns;
                d.console.front().unwrap().write(&format!("\n{}\r", "█".repeat(columns)));
                d.paint();
                d.console.front().unwrap().write(&" ".repeat(columns - 1));
                d.paint();
                paint::copy(&d.image, &mut steps);
                let client = d.scale.rect(&d.window(id).unwrap().client());
                d.compose(&d.bounds.clone());
                let wrong = difference(&steps, &d.image).meet(&client);
                assert!(wrong.is_empty(), "Konsole lässt etwas stehen: {wrong:?}, {percent} %, Stelle {at}");
            }
        }
        d.rescale(before).unwrap();
        d.set_frame(id, frame).unwrap();
        d.paint();
    });
}
fn difference(one: &Surface, two: &Surface) -> Rect {
    let mut area = Rect::default();
    for y in 0..one.bounds().bottom {
        let (one, two) = (one.read(y), two.read(y));
        if one != two {
            let differs = |x: &usize| one[*x] != two[*x];
            let (first, last) = ((0..one.len()).find(differs).unwrap(), (0..one.len()).rfind(differs).unwrap());
            area = area.join(&Rect::new(first as i32, y, last as i32 + 1, y + 1));
        }
    }
    area
}

/// Startknopf und Programmliste mit Maus und Tastatur. `window` ist vorn und darf davon nichts merken.
fn test_start(window: u32, messages: &dyn Fn() -> Vec<(u32, u32, u64, u64)>) {
    use start::{groups::Group, What};
    // Die ersten vier gehören zu einer eigenen Kategorie.
    let entry = |i: u8| start::Entry { name: format!("{} Programm", char::from(b'a' + i)), file: format!("datei{i}"), path: format!("{i}"), about: String::new(),
        group: if i < 4 { Group::Office } else { Group::Other }, helper: false, icons: Default::default() };
    let middle = |area: Rect| ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    let keyboard = Keyboard::default();
    with(|d| {
        d.activate(window);
        d.start.set((0..20).map(entry).collect());
    });
    messages();
    with(|d| {
        let corner = d.bounds.bottom - 1;
        // Ganz in der Ecke, noch einmal schließt es wieder.
        d.click(0, corner);
        assert!(d.start.open && d.menu_area().bottom <= d.work_area().bottom && d.menu_area().top >= 0);
        assert!(d.animate_start().is_some());
        d.click(0, corner);
        assert!(!d.start.open);
        // Rechtsklick auf den leeren Schreibtisch klappt ein Menü auf, auf den Startknopf die Verwaltung und nie das Startmenü.
        let free = (1..d.bounds.right).find(|&x| d.hit(x, 1) == Hit::Nothing).unwrap();
        for x in [free, 0] {
            d.to(x, if x == 0 { corner } else { 1 });
            d.buttons(2);
            assert!(d.popup.is_none());
            d.buttons(0);
            assert!(d.popup.as_ref().is_some_and(|popup| popup.is_manage() == (x == 0)) && !d.start.open);
            d.close_popup();
        }
        // Gehalten bleibt das Zeichen eingedrückt, danach federt es zurück und ruht.
        let mut ring = ring::Ring::default();
        let mut now = time::now();
        let mut steps = |ring: &mut ring::Ring, count: u32| (0..count).filter(|_| {
            now += time::SECOND / 60;
            ring.step(now, 28)
        }).count();
        ring.press(time::now(), 28);
        ring.hold();
        assert!(steps(&mut ring, 120) < 60 && ring.pose.push == grafik::LOGO_TIME);
        ring.release(time::now() + 2 * time::SECOND);
        assert!((20..100).contains(&steps(&mut ring, 180)) && ring.pose == Default::default());
        // Wer trommelt, sieht statt des Menüs Funken.
        for _ in 0..6 {
            d.start.ring.hurry();
            d.click(0, corner);
            assert!(!d.start.open);
        }
        assert!(d.start.ring.sparks() > 0);
        d.start.ring = Default::default();
        d.click(0, corner);
        // Erst in die ganze Liste, dann auf das zweite Programm
        let word = middle(d.row(d.cell_of(What::All)));
        d.click(word.0, word.1);
        assert!(d.start.open && d.row_count() == 22);
        let place = d.row(1);
        d.click(place.left + 20, place.top + 5);
        assert!(!d.start.open && d.active == window);
        // Windows-Taste, dann suchen, Pfeile über das Ende und die Knöpfe hinaus und Esc
        d.press_key(0x5b, None, &keyboard);
        d.press_key(b'S', Some('s'), &keyboard);
        // Konsole enthält es nur, „s Programm" fängt so an und steht deshalb vorn.
        assert!(d.start.selected == Some(0) && d.row(0).top > d.menu_area().top);
        for c in "xyz".chars() {
            d.press_key(1, Some(c), &keyboard);
        }
        assert!(d.start.selected.is_none());
        d.press_key(13, Some('\n'), &keyboard);
        assert!(d.start.open, "Ohne Treffer startet nichts");
        (0..5).for_each(|_| d.press_key(8, Some('\u{8}'), &keyboard));
        assert!(d.start.selected.is_none());
        // 0 ist die angeheftete Konsole, 1 bis 3 sind die Kategorien, 4 ist „A bis Z“, danach kommen die Knöpfe.
        for (code, now) in [(0x23, 3), (0x28, 5), (0x27, 6), (0x27, 7), (0x27, 7), (0x25, 6), (0x28, 0), (0x26, 7), (0x24, 0), (0x28, 1), (0x27, 2), (0x26, 4), (0x28, 2), (0x28, 3), (0x26, 1),
            (0x26, 0), (0x25, 0), (0x26, 7), (0x26, 3)] {
            d.press_key(code, None, &keyboard);
            assert!(d.start.selected == Some(now), "{code:#x}: {:?} statt {now}", d.start.selected);
        }
        // Mit Text im Feld gehören Pos1, Ende und die Pfeile zur Seite dem Feld, hoch und runter weiter der Liste.
        for (code, c) in [(1, Some('p')), (1, Some('g')), (0x25, None), (1, Some('r')), (1, Some('o')), (0x24, None), (1, Some('j')), (1, Some(' ')), (0x23, None), (0x28, None)] {
            d.press_key(code, c, &keyboard);
        }
        assert!(d.start.query.with(|query| query == "j prog") && d.start.selected == Some(0), "Bei nur einem Treffer bleibt es dabei: {:?}", d.start.selected);
        let control = Keyboard::control();
        d.press_key(1, Some('\u{1}'), &control);
        d.press_key(1, Some('\u{18}'), &control);
        assert!(d.start.query.is_empty() && clipboard::first_line(9) == "j prog");
        d.press_key(1, Some('\u{16}'), &control);
        assert!(d.start.selected == Some(0) && d.start.query.with(|query| query == "j prog"));
        // Mit der Maus markieren. Auch über der Liste bleibt dabei gewählt, was gewählt war.
        let (menu, row) = (d.menu_area(), d.row(0));
        d.drag((menu.left + 20, menu.top + 37), (row.right - 5, row.top + 5));
        assert!(d.start.open && d.start.query.marked() == (0..6) && !d.start.query.is_dragging(), "{:?}", d.start.query.marked());
        d.paint();
        // Esc geht erst eine Ebene zurück.
        d.press_key(0x1b, None, &keyboard);
        assert!(d.start.open && d.start.query.is_wiped() && d.row_count() == 5);
        d.press_key(0x1b, None, &keyboard);
        assert!(!d.start.open);
        clipboard::clear();
        d.start.ring = Default::default();
        d.press_key(0x5b, None, &keyboard);
        d.press_key(0x23, None, &keyboard);
        // In die letzte Kategorie, dort das letzte Programm. Wer die Taste hält, startet darin nichts.
        let enter = |down| Key { code: 13, scan: 1, extended: false, down, c: Some('\n').filter(|_| down), dead: None };
        [true, true, true, false].into_iter().for_each(|down| d.key(enter(down), &keyboard));
        assert!(d.start.open && d.row_count() == 17 && d.start.selected == Some(0));
        d.press_key(0x23, None, &keyboard);
        d.press_key(13, Some('\n'), &keyboard);
        assert!(!d.start.open && d.active == window);
    });
    assert!(core::iter::from_fn(start::next_chosen).collect::<Vec<_>>() == ["1", "19"]);
    with(|d| {
        for typed in ["S", "programm", "DATEI7", "kons"] {
            d.start.ring = Default::default();
            d.press_key(0x5b, None, &keyboard);
            typed.chars().for_each(|c| d.press_key(1, Some(c), &keyboard));
            if typed == "programm" {
                // Bei mehreren gehen hoch und runter durch die Treffer.
                for (code, now) in [(0x28, 1), (0x28, 2), (0x26, 1), (0x26, 0)] {
                    d.press_key(code, None, &keyboard);
                    assert!(d.start.selected == Some(now), "{code:#x}: {:?} statt {now}", d.start.selected);
                }
            }
            if typed != "kons" {
                d.press_key(13, Some('\n'), &keyboard);
            }
        }
        assert!(d.start.open && d.start.selected == Some(0) && d.program_at(0).is_some_and(|found| found.0.is_empty()));
        d.press_key(0x1b, None, &keyboard);
        d.press_key(0x1b, None, &keyboard);
        assert!(!d.start.open && start::next_wish().is_none());
        d.start.ring = Default::default();
        d.click(0, d.bounds.bottom - 1);
        // Der Knopf klappt ein kleines Menü auf, noch ein Klick darauf schließt nur das.
        let button = middle(d.row(d.row_count() + 2));
        for open in [true, false, true] {
            d.click(button.0, button.1);
            assert!(d.start.open && d.popup_over_start() == open);
        }
        d.paint();
        let off = d.popup_place(popup::Spot::Row(0));
        d.click(off.0, off.1);
        assert!(!d.start.open && d.popup.is_none());
    });
    assert!(core::iter::from_fn(start::next_chosen).collect::<Vec<_>>() == ["18", "0", "7"]);
    use crate::power::Kind;
    assert!(start::next_wish() == Some(Kind::Off) && start::next_wish().is_none());
    // Ein Klick auf den Namen führt zum Konto. Die Knöpfe liegen nebeneinander, keiner ragt hinaus.
    for (row, wish) in [(None, None), (Some(2), Some(Kind::SignOut)), (Some(1), Some(Kind::Restart))] {
        with(|d| {
            d.start.ring = Default::default();
            d.toggle_start();
            let (menu, places) = (d.menu_area(), [0, 1, 2].map(|at| d.row(d.row_count() + at)));
            assert!(places.iter().all(|place| place.meet(&menu) == *place) && places.windows(2).all(|two| two[0].right <= two[1].left), "{places:?}");
            let place = middle(places[if row.is_some() { 2 } else { 0 }]);
            d.click(place.0, place.1);
            if let Some(row) = row {
                let place = d.popup_place(popup::Spot::Row(row));
                d.click(place.0, place.1);
            }
            assert!(!d.start.open);
        });
        assert!(start::next_wish() == wish && start::next_chosen().as_deref() == row.is_none().then_some("ms-settings:yourinfo"), "Knopf {row:?}");
    }
    let mut found = messages();
    found.retain(|m| [WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP].contains(&m.1));
    assert!(found.is_empty(), "Das Menü verrät dem Fenster dahinter: {found:x?}");
    // Eine Taste, die schon vor dem Öffnen unten war, lässt das Programm auch wieder los.
    let key = |code, down| Key { code, scan: 1, extended: false, down, c: None, dead: None };
    let frame = with(|d| d.frame(window)).unwrap();
    with(|d| {
        d.start.ring = Default::default();
        // Rechts neben das Menü
        d.set_frame(window, frame.moved(600, 0)).unwrap();
        d.key(key(13, false), &keyboard);
        d.key(key(b'X', true), &keyboard);
        d.press_key(0x5b, None, &keyboard);
        d.key(key(b'X', false), &keyboard);
        // Ein Klick daneben schließt es und kommt trotzdem an.
        let inside = d.find(window).unwrap().client();
        assert!(!d.menu_area().contains(inside.right - 10, inside.top + 20));
        d.click(inside.right - 10, inside.top + 20);
        assert!(!d.start.open);
        d.set_frame(window, frame).unwrap();
    });
    let found = messages();
    let has = |message, code| found.iter().any(|m| m.1 == message && m.2 as u32 == code);
    assert!(has(WM_KEYUP, b'X'.into()) && has(WM_LBUTTONDOWN, 1), "{found:x?}");
}

pub fn test_windows(rounds: i32) {
    if DESKTOP.lock().is_none() {
        return;
    }
    // Die Prüfungen vergleichen einzelne Punkte, das geht nur bei 100 %.
    let (scale, place) = with(|d| (d.scale, d.frame(1))).unwrap();
    test_scale(100);
    let queue = Arc::new(Queue::new());
    let owner = Owner { thread: THREAD, process: THREAD, queue: queue.clone(), program: Program::unknown(), desk: crate::station::first(0).unwrap(), starter: 0, level: 0 };
    let style = CAPTION | CLOSABLE | MINIMIZABLE | MAXIMIZABLE | RESIZABLE | VISIBLE;
    let open = |x, y, parent, style| create(owner.clone(), parent, "Test".into(), [x, y, 300, 200], style, 0).unwrap();
    let messages = || {
        let entries: Vec<[u64; 6]> = queue.entries.lock().drain(..).collect();
        entries.into_iter().map(|m| (m[0] as u32, m[1] as u32, m[2], m[3])).collect::<Vec<_>>()
    };
    let (a, b) = (open(100, 100, 0, style), open(300, 200, 0, style));
    assert!(messages() == [(a, EVENT_ACTIVE, 1, 0), (a, EVENT_ACTIVE, 0, 0), (b, EVENT_ACTIVE, 1, 0)]);
    let on = |work: &mut dyn FnMut(&mut Desktop)| {
        with(|desktop| work(desktop)).unwrap();
        let mut found = messages();
        // Bewegungen kommen dazwischen, je nachdem, wo der Zeiger war.
        found.retain(|m| ![WM_MOUSEMOVE, EVENT_LEAVE, EVENT_MOVE].contains(&m.1));
        found
    };
    let mut console = Rect::default();
    on(&mut |d| console = d.frame(1));
    // Klick in den Inhalt eines Fensters desselben Programms: Es bekommt die Taste, ob es nach vorn kommt, entscheidet `user32`.
    let found = on(&mut |d| {
        d.click(150, 180);
        assert!(d.active == b);
    });
    assert!(found == [(a, WM_LBUTTONDOWN, 1, 0), (a, WM_LBUTTONUP, 0, 0)], "{found:x?}");
    // An der Titelleiste kommt es sofort.
    let found = on(&mut |d| d.click(250, 110));
    assert!(found == [(b, EVENT_ACTIVE, 0, 0), (a, EVENT_ACTIVE, 1, 0)], "{found:x?}");
    // Verdeckte Stelle gehört dem vorderen Fenster.
    assert!(on(&mut |d| d.click(350, 270)) == [(a, WM_LBUTTONDOWN, 1, 0), (a, WM_LBUTTONUP, 0, 0)]);
    // An der Titelleiste verschieben. Das Fenster selbst erfährt nichts von den Klicks.
    assert!(on(&mut |d| {
        d.drag((150, 110), (200, 140));
        assert!(d.frame(a) == Rect::sized(150, 130, 300, 200));
        // Oben und seitlich bleibt die Titelleiste erreichbar. Ob dort etwas einrastet, prüft `snap::test`.
        d.snap.off = true;
        d.drag((200, 140), (0, 0));
        assert!(d.frame(a).top == 0 && d.frame(a).right >= 60);
        d.drag((20, 10), (d.bounds.right - 1, d.bounds.bottom - 1));
        assert!(d.frame(a).left <= d.bounds.right - 60 && d.frame(a).top <= d.work_area().bottom - TITLE_BAR);
        d.snap.off = false;
        d.set_frame(a, Rect::sized(100, 100, 300, 200)).unwrap();
    }).is_empty());
    // An Ecke und Kante vergrößern, nie unter die kleinste Größe.
    let found = on(&mut |d| {
        d.drag((399, 299), (449, 329));
        assert!(d.frame(a) == Rect::sized(100, 100, 350, 230), "{:?}", d.frame(a));
    });
    assert!(found == [(a, EVENT_LEAST, 0, 0), (a, EVENT_SIZE, 348, 195)], "{found:?}");
    on(&mut |d| {
        d.drag((100, 200), (900, 200));
        assert!(d.frame(a) == Rect::new(450 - MIN_SIZE.0, 100, 450, 330));
        d.set_frame(a, Rect::sized(100, 100, 300, 200)).unwrap();
    });
    // Das Programm zeichnet den Rahmen selbst: Der Inhalt reicht bis an die Kante, Knöpfe und Titelleiste sind weg.
    set_position(THREAD, a, [0; 4], SET_BARE).unwrap();
    assert!(messages().iter().any(|m| m.1 == EVENT_SIZE && (m.2, m.3) == (300, 200)));
    assert!(on(&mut |d| d.click(380, 115)) == [(a, WM_LBUTTONDOWN, 1, 0), (a, WM_LBUTTONUP, 0, 0)]);
    let pull = |edges| super::drag(THREAD, a, edges);
    assert!(pull(0) == Err(Status::ACCESS_DENIED), "Ohne gedrückte Taste");
    let hold = |at: (i32, i32), down: bool| with(|d| d.hold(at, down)).unwrap();
    hold((200, 115), true);
    assert!(super::drag(THREAD + 1, a, 0) == Err(Status::ACCESS_DENIED), "Fremdes Fenster");
    assert!(pull(0).is_ok() && pull(0) == Err(Status::ACCESS_DENIED), "Nur einmal je Klick");
    hold((230, 125), true);
    hold((230, 125), false);
    let found = messages();
    assert!(with(|d| d.frame(a)) == Some(Rect::sized(130, 110, 300, 200)) && !found.iter().any(|m| m.1 == WM_LBUTTONUP));
    hold((300, 200), true);
    assert!(pull(2 | 8).is_ok());
    hold((320, 230), true);
    hold((320, 230), false);
    assert!(with(|d| d.frame(a)) == Some(Rect::sized(130, 110, 320, 230)));
    set_position(THREAD, a, [100, 100, 300, 200], SET_FRAMED | SET_PLACE | SET_SIZE).unwrap();
    assert!(with(|d| d.find(a).unwrap().client().top) == Some(100 + TITLE_BAR));
    messages();
    // Doppelklick vergrößert und stellt wieder her.
    let found = on(&mut |d| {
        d.click(200, 110);
        d.click(200, 110);
        assert!(d.frame(a) == d.work_area() && d.find(a).unwrap().has(MAXIMIZED));
        d.click(200, 10);
        d.click(200, 10);
        assert!(d.frame(a) == Rect::sized(100, 100, 300, 200) && !d.find(a).unwrap().has(MAXIMIZED));
    });
    assert!(found.iter().all(|m| m.1 == EVENT_SIZE) && found.last() == Some(&(a, EVENT_SIZE, 298, 165)));
    // Windows-Taste mit Pfeilen: Hälften, ganz groß, zurück. Das Programm sieht davon nur die Größe, das Menü bleibt zu.
    let found = on(&mut |d| {
        let keyboard = Keyboard::default();
        let key = |code, down| Key { code, scan: 1, extended: true, down, c: None, dead: None };
        let old = d.frame(a);
        let (left, right) = (d.half(false), d.half(true));
        let middle = (left.top + left.bottom) / 2;
        let (low, high) = (|half: Rect| Rect { top: middle, ..half }, |half: Rect| Rect { bottom: middle, ..half });
        d.key(key(0x5b, true), &keyboard);
        for (code, wanted) in [(0x25, left), (0x27, right), (0x28, low(right)), (0x25, low(left)), (0x26, left), (0x28, low(left)), (0x28, old),
            (0x26, d.work_area()), (0x27, right), (0x26, high(right)), (0x26, d.work_area()), (0x28, old)] {
            d.press_key(code, None, &keyboard);
            assert!(d.frame(a) == wanted, "{code:#x}: {:?}", d.frame(a));
        }
        d.press_key(b'R', Some('r'), &keyboard);
        d.key(key(0x5b, false), &keyboard);
        assert!(!d.start.open && d.windows_key.is_none());
    });
    assert!(!found.is_empty() && found.iter().all(|m| matches!(m.1, EVENT_SIZE | EVENT_LEAST)), "{found:x?}");
    // Knöpfe: Schließen fragt nur, wer daneben loslässt, meint es nicht so.
    let (close, smaller) = ((380, 115), (313, 115));
    assert!(on(&mut |d| d.click(close.0, close.1)) == [(a, WM_CLOSE, 0, 0)]);
    assert!(on(&mut |d| d.drag(close, (200, 200))).is_empty());
    let found = on(&mut |d| {
        d.click(smaller.0, smaller.1);
        assert!(!d.find(a).unwrap().is_shown() && d.active == b);
        // Zurück über die Taskleiste
        let button = d.slots().1.into_iter().find(|item| item.0 == a).unwrap().1;
        d.click(button.left + 5, button.top + 5);
        assert!(d.find(a).unwrap().is_shown() && d.active == a);
    });
    assert!(found == [(a, EVENT_ACTIVE, 0, 0), (b, EVENT_ACTIVE, 1, 0), (b, EVENT_ACTIVE, 0, 0), (a, EVENT_ACTIVE, 1, 0)],
        "{found:x?}");
    // Tasten mit ihrem Zeichen, Eingabe als 13, Alt+Tab und Alt+F4
    let mut keyboard = Keyboard::default();
    with(|d| {
        d.press_key(b'X', Some('ä'), &keyboard);
        d.press_key(13, Some('\n'), &keyboard);
        keyboard.alt = true;
        d.press_key(0x73, None, &keyboard);
        d.press_key(9, None, &keyboard);
        assert!(d.active == b);
    });
    let keys: Vec<_> = queue.entries.lock().drain(..).map(|m| (m[0] as u32, m[1])).collect();
    let typed = |c: char, message: u32| u64::from(u32::from(c)) << 32 | u64::from(message);
    assert!(keys[..4] == [(a, typed('ä', WM_KEYDOWN)), (a, WM_KEYUP.into()), (a, typed('\r', WM_KEYDOWN)),
        (a, WM_KEYUP.into())] && keys.contains(&(a, WM_CLOSE.into())), "{keys:x?}");
    // Wechselt das Layout, erfährt es das Fenster vorn, und nur einmal.
    let layouts = layouts::pretend(alloc::vec![0x409]);
    with(|d| {
        d.activate(a);
        queue.entries.lock().clear();
        layouts::next();
        d.renew_layout();
        d.renew_layout();
    });
    let told: Vec<_> = queue.entries.lock().drain(..).filter(|m| m[1] == u64::from(WM_INPUTLANGCHANGE)).map(|m| (m[0] as u32, m[3])).collect();
    assert!(told == [(a, 0x409_0409)], "{told:x?}");
    hotkeys::test(&owner, a);
    hung::test(&owner, a);
    layouts::next();
    layouts::pretend(layouts);
    with(|d| d.renew_layout());
    queue.entries.lock().clear();
    // Festgehaltene Maus: Auch außerhalb bekommt das Fenster alles.
    // Das gilt, bis der Benutzer woandershin klickt.
    on(&mut |d| d.activate(a));
    set_capture(THREAD, a).unwrap();
    let found = on(&mut |d| {
        d.to(150, 180);
        d.buttons(1);
        d.to(5, 5);
        d.buttons(0);
        assert!(d.capture == a);
        d.click(5, 5);
        assert!(d.capture == 0);
    });
    assert!(found == [(a, WM_LBUTTONDOWN, 1, 0), (a, WM_LBUTTONUP, 0, 0), (a, EVENT_RELEASE, 0, 0)], "{found:x?}");
    news::test_program(a, &messages);
    tray::test(a, &messages);
    test_start(a, &messages);
    test_carry();
    test_hosted();
    caret::test(THREAD, a);
    aid::test(a);
    snap::test(a);
    plans::test(a);
    on(&mut |d| d.set_frame(a, Rect::sized(100, 100, 300, 200)).unwrap());
    let other = open(130, 160, 0, CAPTION | VISIBLE);
    capture::test_front(THREAD, a, other);
    destroy(THREAD, THREAD, other).unwrap();
    on(&mut |d| d.activate(a));
    capture::test(THREAD, a);
    messages();
    test_spy(a);
    test_many();
    test_opacity();
    test_shadow();
    messages();
    // Ein Dialog sperrt sein Fenster und bleibt davor.
    let dialog = open(120, 150, a, CAPTION | VISIBLE);
    set_position(THREAD, a, [0; 4], SET_DISABLED).unwrap();
    messages();
    on(&mut |d| {
        d.click(390, 280);
        assert!(d.active == dialog && d.windows.last().unwrap().id == dialog);
    });
    assert!(on(&mut |d| d.click(close.0, 105)).is_empty(), "Gesperrtes Fenster nimmt Klicks an");
    destroy(THREAD, THREAD, dialog).unwrap();
    set_position(THREAD, a, [0; 4], SET_ENABLED).unwrap();
    // Ein Fenster hinten macht auf sich aufmerksam, bis es nach vorn kommt oder es lässt. Ein Dialog meldet sich über sein Fenster.
    on(&mut |d| d.activate(b));
    let alert = |d: &mut Desktop| d.find(a).unwrap().alert;
    for (id, flag, wanted) in [(b, SET_ALERT, false), (a, SET_ALERT, true), (a, SET_QUIET, false), (a, SET_ALERT, true)] {
        set_position(THREAD, id, [0; 4], flag).unwrap();
        on(&mut |d| {
            assert!(alert(d) == wanted && !d.find(b).unwrap().alert, "{id} {flag:x}");
            d.paint();
            assert_eq!(d.stale(&d.all()), None, "aufmerksam {flag:x}");
        });
    }
    on(&mut |d| {
        d.activate(a);
        assert!(!alert(d));
        d.forget_launches();
    });
    messages();
    // Ein Menü bekommt Klicks, die Tastatur bleibt aber bei seinem Fenster.
    assert!(create(owner.clone(), 0, "".into(), [0, 0, 9, 9], POPUP, 0) == Err(Status::INVALID_PARAMETER));
    let menu = open(150, 200, a, POPUP);
    on(&mut |d| d.activate(a));
    set_position(THREAD, menu, [0; 4], SET_SHOWN | SET_ACTIVE).unwrap();
    let found = on(&mut |d| {
        d.click(200, 250);
        assert!(d.active == a && d.windows.last().unwrap().id == menu);
    });
    assert!(found == [(menu, WM_LBUTTONDOWN, 1, 0), (menu, WM_LBUTTONUP, 0, 0)], "{found:x?}");

    test_console_places();
    // Was nach und nach gezeichnet wurde, sieht aus wie in einem Zug gezeichnet.
    let seed = random::next() | 1;
    let mut state = seed;
    let mut below = |limit: i32| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        ((state >> 8) % limit as u64) as i32
    };
    // Nur Höhen, die es gibt, sonst wäre das meiste davon ungültig
    let with_height = |look: i32, height: i32| look as u32 & !nt::option::BAR_HEIGHT | nt::option::bar_height_bits(height);
    let popup = open(500, 300, 0, VISIBLE);
    let ids = [a, b, popup, menu];
    let mut steps = Surface::new(1, 1, 0).unwrap();
    for round in 0..rounds {
        with(|d| {
            // Vielleicht hat eben ein Klick das Startmenü und darin „Sperren“ getroffen.
            d.unlock();
            d.finish_passage();
            let mut done = Vec::new();
            // Jedes vierte Mal liegt Glas über den Fenstern, meist mit Startmenü oder Kalender. Das dauert viermal so lange, deshalb danach
            // erst einmal keines.
            if round % 4 == 1 {
                d.set_bar(bar::Look(d.dock.look.0 & !nt::option::BAR_GLASS));
            }
            if round % 4 == 0 {
                let look = bar::Look(with_height(below(nt::option::BAR_UNLOCK_ONE as i32), below(nt::option::BAR_HIGH + 1)) & !nt::option::BAR_HIDES | nt::option::BAR_GLASS);
                d.set_bar(if look.is_fine() { look } else { bar::Look(nt::option::BAR_GLASS | nt::option::BAR_DOCK) });
                match below(5) {
                    0 | 1 if !d.start.open => d.toggle_start(),
                    2 | 3 => d.toggle_calendar(),
                    _ => {}
                }
                d.paint();
            }
            for _ in 0..6 {
                let (id, x, y) = (ids[below(4) as usize], below(d.bounds.right), below(d.bounds.bottom));
                let step = below(if d.has_glass() { 28 } else { 24 });
                done.push((step, id, x, y));
                match step {
                    0 | 1 => d.to(x, y),
                    2 => d.click(x, y),
                    3 | 4 => {
                        let from = d.pointer;
                        d.drag(from, (x, y));
                    }
                    5 => d.set_frame(id, Rect::sized(x - 100, y - 50, below(500), below(400))).unwrap(),
                    6 => d.hide(id, 0, MINIMIZED),
                    7 | 8 => d.restore(id),
                    9 => {
                        let on = below(2) == 0;
                        d.maximize(id, on);
                    }
                    10 => d.toggle_start(),
                    18 => d.rescale(Scale::new([100, 100, 100, 125, 150, 200][below(6) as usize])).unwrap(),
                    14 => d.recolor([None, Some(0xe8628f), Some(0)][below(3) as usize]),
                    15 => d.show_notice(notice::Notice::new(["a", "Ein langer Titel, der nicht in die Karte passt"][below(2) as usize])),
                    16 => d.close_notice(),
                    19 => {
                        let look = bar::Look(with_height(below(nt::option::BAR_UNLOCK_ONE as i32), below(nt::option::BAR_HIGH + 1)));
                        d.set_bar(if look.is_fine() { look } else { bar::Look::default() });
                    }
                    20 => drop(d.animate_bar()),
                    // Ein Fenster unter das Glas, oft nur ein Stück davon
                    22 | 23 => news::stir(d, a, &mut below),
                    24.. => {
                        let places = [d.home(), d.menu_area(), d.areas_at_bar()[0]];
                        let place = places[1 + below(2) as usize..].iter().find(|place| !place.is_empty()).unwrap_or(&places[0]);
                        let at = (place.left - 200 + below(place.width() + 200), place.top - 150 + below(place.height() + 150));
                        d.restore(id);
                        d.set_frame(id, Rect::sized(at.0, at.1, 200 + below(200), 150 + below(150))).unwrap();
                    }
                    21 => d.toggle_calendar(),
                    12 => d.press_start(),
                    17 if d.start.open => d.press_key(1, Some(['p', 's', '7', '\u{8}'][below(4) as usize]), &Keyboard::default()),
                    13 => {
                        d.animate_start();
                        d.age_motions(40 * time::MILLISECOND);
                        d.animate_motions();
                    }
                    11 => d.console.front().unwrap().write("Neue Zeile in der Konsole\n"),
                    _ => d.window(id).unwrap().cursor = 0,
                }
                d.paint();
            }
            // Traf ein Klick „Sperren“, ist gleich das nächste Bild ein anderes. Den Weg dorthin prüft `passage::test`.
            if d.passage.is_some() {
                d.finish_passage();
                d.paint();
            }
            if steps.bounds() != d.image.bounds() {
                steps = Surface::new(d.image.bounds().right, d.image.bounds().bottom, 0).unwrap();
            }
            paint::copy(&d.image, &mut steps);
            // Sekunden zeigen die Leiste, wenn sie soll, und immer der Kalender.
            let clock = |d: &Desktop| (d.minute, if d.dock.look.has(nt::option::BAR_SECONDS) || d.has_calendar() { d.second } else { 0 });
            let shown = clock(d);
            d.dirty.push(d.bounds);
            d.paint();
            if shown != clock(d) {
                return; // Die Uhr ist gerade weitergesprungen, das Bild darf anders sein.
            }
            let wrong = difference(&steps, &d.image);
            // Auch das Zerlegen in Teile darf nichts ändern.
            let bounds = d.forget_panes().join(&d.bounds);
            d.compose(&bounds);
            let split = difference(&steps, &d.image);
            assert!(wrong.is_empty() && split.is_empty(), "Bildaufbau lässt etwas stehen: {wrong:?}, zerlegt {split:?} nach {done:?}, {} %, \
                Leiste {:#x}, Zeiger {:?} {:?}, Runde {round}, {seed:#x}", d.scale.percent(), d.dock.look.0, d.pointer,
                d.windows.iter().map(|w| (w.id, w.frame, w.style)).collect::<Vec<_>>());
        });
    }
    on(&mut |d| while d.console.terminals.len() > 1 { d.close_tab(1) });
    // Ein vergrößertes Fenster, das sich selbst auf nichts verkleinert hat, bekommt beim Umschalten wieder Platz.
    on(&mut |d| {
        d.unlock();
        d.finish_passage();
        d.rescale(Scale::ONE).unwrap();
        d.restore(a);
        d.maximize(a, true);
        d.set_frame(a, Rect::new(10, 10, 10, 10)).unwrap();
        d.paint();
        d.rescale(Scale::new(125)).unwrap();
        d.paint();
        assert!(d.frame(a) == d.work_area());
        d.maximize(a, false);
    });
    // Umschalten kostet auf Dauer keinen Speicher.
    let free = |rounds: i32| {
        for step in 0..rounds {
            with(|d| {
                d.rescale(Scale::new([125, 200, 150, 100][step as usize % 4])).unwrap();
                d.paint();
            });
            messages();
        }
        crate::memory::frames::free_pages()
    };
    // Ein Leck verliert in jedem Abschnitt. Einmalig kommen bis zu 30 Seiten dazu, je nachdem, was der Zufall offen gelassen hat.
    let (before, after) = (free(4), free(12));
    let later = if after + 9 >= before { after } else { free(12) };
    assert!(later + 9 >= after && later + 40 >= before, "Umschalten der Größe verliert Speicher: {before} zu {after} zu {later}");
    // Beim Ende des Threads verschwinden seine Fenster.
    thread_gone(THREAD);
    assert!(ids.iter().all(|id| !open_windows().contains(id)));
    // Die Konsole hat der Zufall verschoben oder verkleinert, danach braucht sie wieder Tasten.
    on(&mut |d| {
        // Kalender oder Leiste lägen sonst vielleicht über ihren Knöpfen.
        news::start_over(d);
        d.set_bar(bar::Look::default());
        d.close_start();
        d.close_plans();
        d.start.set(Vec::new());
        d.recolor(None);
        d.rescale(Scale::ONE).unwrap();
        d.minimize(1);
        d.maximize(1, false);
        d.restore(1);
        d.set_frame(1, console).unwrap();
        d.activate(1);
        // Sonst fliegt das Fenster noch herein, und unten ist es nicht zu sehen.
        d.end_flights();
        d.paint();
        assert!(d.frame(1) == console && d.active == 1);
    });
    // In der Konsole markieren und kopieren
    on(&mut |d| {
        let kept = crate::clipboard::first_line(99);
        d.console.front().unwrap().write("\u{c}echo eins zwei");
        let client = d.find(1).unwrap().client();
        let (w, h) = terminal::cell();
        let at = |column: i32| (client.left + terminal::PADDING + column * w + 1, client.top + terminal::PADDING + h / 2);
        let mut control = Keyboard::control();
        d.paint();
        let plain = d.seen(at(5));
        d.drag(at(5), at(9));
        d.paint();
        assert!(d.seen(at(5)) != plain && d.drag.is_none() && d.frame(1) == console, "Markiert sieht aus wie vorher");
        // Kopiert einmal. Gehalten kommt es danach nicht als Abbrechen an.
        let c = |down| Key { code: b'C', scan: 0x2e, extended: false, down, c: down.then_some(BREAK), dead: None };
        d.key(c(true), &control);
        assert!(crate::clipboard::first_line(99) == "eins" && d.held[1] & 1 << (b'C' - 64) != 0);
        d.key(c(true), &control);
        d.key(c(false), &control);
        assert!(d.held[1] & 1 << (b'C' - 64) == 0 && d.keys[1] & 1 << (b'C' - 64) == 0);
        d.paint();
        assert!(d.seen(at(5)) == plain);
        // Doppelklick, und mit Escape ist es wieder weg.
        d.click(at(11).0, at(11).1);
        d.click(at(11).0, at(11).1);
        assert!(!d.console.front().unwrap().marked().is_empty());
        control.control = false;
        d.press_key(0x1b, Some('\u{1b}'), &control);
        assert!(d.console.front().unwrap().marked().is_empty() && !d.copy_marked());
        crate::clipboard::set_text(&kept);
        d.console.front().unwrap().clear();
        d.paint();
    });
    // Tabs in ihrer Titelleiste
    on(&mut |d| {
        let numbers = |d: &Desktop| d.console.terminals.iter().map(|terminal| terminal.tab.number).collect::<Vec<_>>();
        let place = |d: &Desktop, part: Strip| {
            let frame = d.console_frame();
            let area = d.strip(frame.width()).parts().find(|found| found.1 == part).unwrap_or_else(|| panic!("{part:?} fehlt")).0;
            (frame.left + area.left + 8, frame.top + area.top + 8)
        };
        let click = |d: &mut Desktop, part: Strip| { let (x, y) = place(d, part); d.click(x, y) };
        let first = numbers(d)[0];
        click(d, Strip::New);
        click(d, Strip::New);
        let [a, b, c] = numbers(d)[..] else { panic!("{:?}", numbers(d)) };
        assert!(a == first && d.console.at == 2 && input::front().number == c);
        // Jeder hat seinen eigenen Inhalt.
        d.console.front().unwrap().write("nur hier");
        d.paint();
        click(d, Strip::Tab(1));
        assert!(input::front().number == b && !d.console.front().unwrap().read().0.contains("nur hier"));
        // Umordnen, der gezogene bleibt vorn.
        let (from, to) = (place(d, Strip::Tab(1)), place(d, Strip::Tab(0)));
        d.drag(from, to);
        assert!(numbers(d) == [b, a, c] && d.console.at == 0 && d.frame(1) == console, "{:?}", numbers(d));
        click(d, Strip::Close(2));
        assert!(numbers(d) == [b, a] && input::front().number == b);
        // Unter dem Zeiger klebt der gezogene, der andere gleitet, und nach dem Loslassen steht wieder alles still.
        // Erst das Gleiten vom Umordnen eben zu Ende bringen. Sonst steht der andere noch auf seinem alten Platz und muss gar nicht zurück.
        while d.animate_tabs().is_some() {}
        let (from, to) = (place(d, Strip::Tab(0)), place(d, Strip::Tab(1)));
        d.hold(from, true);
        d.to(to.0, to.1);
        d.paint();
        // Ob er gleitet, sagt der Zustand. Die Uhr täte es nicht: Auf einem langsamen Rechner wäre er beim Nachsehen schon da.
        assert!(numbers(d) == [a, b] && d.console.shift.runs(), "{:?} {:?}", numbers(d), d.console.shift);
        d.hold(from, false);
        assert!(numbers(d) == [b, a] && d.consoles.is_empty() && d.carried.is_none(), "{:?} statt {:?}, {} Fenster, hängt {}, {:?}, {from:?} {to:?} {:?}", numbers(d), [b, a], d.consoles.len(), d.carried.is_some(), d.console.shift, d.pointer);
        while d.animate_tabs().is_some() {}
        // Aus der Leiste gezogen und wieder zurück: Es bleibt ein Fenster.
        let away = (from.0 + 60, from.1 + 220);
        d.hold(from, true);
        d.to(away.0, away.1);
        d.paint();
        assert!(d.carried.is_some());
        d.to(from.0, from.1);
        assert!(d.carried.is_none());
        d.hold(from, false);
        assert!(numbers(d) == [b, a] && d.consoles.is_empty());
        // Draußen losgelassen, bekommt er sein eigenes. Was darin steht, kommt mit.
        d.console.front().unwrap().write("mitgenommen");
        d.drag(from, away);
        let second = d.console.window;
        assert!(second != 1 && d.active == second && numbers(d) == [b] && input::front().number == b && d.consoles.len() == 1 && d.carried.is_none());
        assert!(d.console.front().unwrap().read().0.contains("mitgenommen") && d.frame(second).contains(away.0, away.1) && d.frame(1) == console);
        d.paint();
        // Der einzige Tab bleibt, wo er ist.
        let from = place(d, Strip::Tab(0));
        d.drag(from, (from.0, from.1 + 200));
        assert!(d.console.window == second && d.consoles.len() == 1);
        // Tasten gehen an das Fenster, das vorn ist. Das andere bekommt trotzdem, was in ihm geschrieben wird.
        d.activate(1);
        assert!(numbers(d) == [a] && input::front().number == a);
        d.terminal(Some(b)).unwrap().write(" weiter");
        assert!(d.terminal(Some(b)).unwrap().read().0.contains("mitgenommen weiter"));
        // Endet das Programm darin, geht das hintere zu, und vorn ändert sich nichts.
        d.with_tab(b, |d, at| d.close_tab(at));
        assert!(d.consoles.is_empty() && d.find(second).is_none() && d.console.window == 1 && input::front().number == a);
        d.new_tab(false, "");
        let [_, b] = numbers(d)[..] else { panic!("{:?}", numbers(d)) };
        let (from, to) = (place(d, Strip::Tab(1)), place(d, Strip::Tab(0)));
        d.drag(from, to);
        assert!(numbers(d) == [b, a] && d.console.at == 0);
        click(d, Strip::Close(0));
        assert!(numbers(d) == [a] && input::front().number == a);
        // Viele passen nur noch mit Pfeilen, und irgendwann ist Schluss.
        (0..40).for_each(|_| d.new_tab(false, ""));
        assert!(numbers(d).len() == 16 && d.console.scroll > 0);
        d.paint();
        let scroll = d.console.scroll;
        click(d, Strip::Back);
        assert!(d.console.scroll < scroll && d.console.at == 15);
        d.scroll_tabs(100);
        assert!(d.console.scroll == scroll);
        // Am Menü öffnet erst das Loslassen, und daneben zieht man das Fenster.
        click(d, Strip::Menu);
        assert!(d.popup.is_some());
        d.close_popup();
        d.paint();
        while d.console.terminals.len() > 1 {
            d.close_tab(0);
        }
        // Der älteste ist jetzt ein anderer.
        assert!(input::front().number == numbers(d)[0] && d.console.at == 0 && d.console.scroll == 0);
        let (x, y) = place(d, Strip::Menu);
        d.drag((x + 40, y), (x + 60, y + 10));
        assert!(d.frame(1) == console.moved(20, 10));
        d.set_frame(1, console).unwrap();
        // Vergrößern über den Knopf, am Rand ziehen, und zurück. Auch ein Tab dahinter geht mit.
        d.new_tab(false, "");
        let columns = |d: &Desktop| d.console.terminals.iter().map(|terminal| terminal.columns()).collect::<Vec<_>>();
        let usual = columns(d);
        click(d, Strip::Button(Button::Maximize));
        d.paint();
        assert!(d.frame(1) == d.work_area() && columns(d).iter().all(|&now| now > usual[0]), "{usual:?} {:?}", columns(d));
        click(d, Strip::Button(Button::Maximize));
        assert!(d.frame(1) == console && columns(d) == usual);
        let middle = (console.top + console.bottom) / 2;
        d.drag((console.right, middle), (console.right - 200, middle));
        assert!(d.frame(1) == Rect { right: console.right - 200, ..console } && columns(d)[0] < usual[0] && columns(d)[0] == columns(d)[1]);
        d.drag((console.right - 200, middle), (console.left, middle));
        assert!(d.frame(1).width() == MIN_CONSOLE.0);
        d.set_frame(1, console).unwrap();
        d.close_tab(1);
        assert!(columns(d) == usual[..1]);
        d.paint();
    });
    // Die Konsole geht zu und kommt nur über das Startmenü wieder.
    on(&mut |d| {
        let keyboard = Keyboard::default();
        let area = d.find(1).unwrap().buttons().next().unwrap().1;
        d.click(area.left + 5, area.top + 5);
        assert!(!d.find(1).unwrap().is_shown() && d.active != 1 && d.slots().1.iter().all(|item| item.0 != 1),
            "Die Konsole geht nicht zu: {:?} statt Schließen, aktiv {}, Meldungen {}", d.hit(area.left + 5, area.top + 5), d.active, d.notices.len());
        d.paint();
        d.start.ring = Default::default();
        d.press_key(0x5b, None, &keyboard);
        d.press_key(0x28, None, &keyboard);
        d.press_key(0x0d, Some('\n'), &keyboard);
        assert!(d.frame(1) == console && d.active == 1 && d.find(1).unwrap().is_shown());
        d.paint();
    });
    while start::next_chosen().is_some() {}
    start::next_wish();
    // Abstürze melden sich, eigene Ergebnisse und Strg+C nicht. Wer oft abstürzt, schüttet nichts zu.
    notice::clear();
    on(&mut |d| {
        news::start_over(d);
        d.set_bar(bar::Look(d.dock.look.0 | nt::option::BAR_NO_PILL));
    });
    for status in [Status::SUCCESS, Status(1), Status(u32::MAX), Status::CONTROL_C_EXIT] {
        notice::ended("still", status, 0, false);
    }
    assert!(with(|d| d.notices.is_empty()).unwrap());
    // Was angeklickt wurde und nie zu sehen war, meldet sich auch ohne Absturz.
    notice::unseen("abgestürzt", Status::ACCESS_VIOLATION, 0, false, false);
    assert!(with(|d| d.notices.is_empty()).unwrap());
    [Status::SUCCESS, Status(5)].into_iter().for_each(|status| notice::unseen("still", status, 0, false, false));
    assert!(with(|d| d.notices.len() == 2).unwrap());
    notice::clear();
    (0..30).for_each(|i| notice::ended(&format!(r"C:\Programme\laut{}.exe", i / 2), Status::ACCESS_VIOLATION, 0, false));
    on(&mut |d| {
        assert!(d.notices.len() == 4 && d.active == 1, "Meldung nimmt die Tastatur");
        d.close(1);
        let area = d.notice_area();
        // Das Zeichen schließt nur, der Rest zeigt das Protokoll in der Konsole.
        d.click(area.right - 20, area.top + 20);
        assert!(d.notices.len() == 3 && !d.find(1).unwrap().is_shown());
        d.click(area.left + 20, area.bottom - 10);
        assert!(d.notices.len() == 2 && d.active == 1);
        d.set_bar(bar::Look(d.dock.look.0 & !nt::option::BAR_NO_PILL));
    });
    notice::clear();
    test_space();
    test_scale(scale.percent());
    on(&mut |d| {
        d.set_frame(1, place).unwrap();
        d.paint();
    });
    println!("Test Fenster: OK");
}

/// Was für die Leiste gilt
pub fn bar_look() -> u32 {
    with(|d| d.dock.look.0).unwrap()
}
/// Was für Sperrbild und Anmelden gilt
pub fn lock_look() -> nt::lock::LockLook {
    with(|d| d.look_of_lock).unwrap()
}
/// Das echte Programm für den Schreibtisch: zeichnet, merkt neue Dateien, öffnet mit Doppelklick und kommt nach einem Absturz wieder.
pub fn test_desk(make_file: impl FnOnce()) {
    let wait = |what: &str, ready: &mut dyn FnMut() -> bool| {
        let end = time::now() + 20 * SECOND;
        while !ready() {
            assert!(time::now() < end, "Schreibtisch: {what}");
            scheduler::sleep_until(time::now() + 20 * MILLISECOND);
        }
    };
    /// Liegt an dieser Stelle etwas, und welches Fenster ist es?
    fn drawn(x: i32, y: i32) -> bool {
        with(|d| d.windows.first().and_then(|w| w.sheet.as_ref()).is_some_and(|sheet| {
            let mut row = [0; 1];
            let mut other = [0xff_ffff; 1];
            sheet.lay_on(d.scale.to(y), d.scale.to(x), &mut row);
            sheet.lay_on(d.scale.to(y), d.scale.to(x), &mut other);
            (row, other) != ([0], [0xff_ffff])
        })).unwrap()
    }
    crate::shell::keep_desktop();
    // Der Papierkorb liegt oben links, sein Rumpf bei 62, 50. Darunter ist noch nichts.
    wait("Papierkorb fehlt", &mut || drawn(62, 50));
    assert!(!drawn(62, 152));
    make_file();
    wait("Neue Datei erscheint nicht", &mut || drawn(62, 152));
    // Doppelklick auf den Papierkorb
    let bin = || with(|d| d.windows.iter().find(|w| w.is_shown() && !w.is_backdrop() && w.owner.as_ref().is_some_and(|owner| String::from_utf16_lossy(&owner.program.path).ends_with("Dateien.exe"))).map(|w| w.id)).unwrap();
    assert!(bin().is_none());
    with(|d| {
        d.windows.iter().filter(|w| w.is_in_the_way()).map(|w| w.id).collect::<Vec<_>>().into_iter().for_each(|id| d.minimize(id));
        d.click(62, 50);
        d.click(62, 50);
    }).unwrap();
    wait("Doppelklick öffnet nichts", &mut || bin().is_some());
    let id = bin().unwrap();
    with(|d| d.send(id, WM_CLOSE, 0, 0)).unwrap();
    wait("Fenster bleibt offen", &mut || bin().is_none());
    // Auswählen und löschen
    with(|d| d.click(62, 152)).unwrap();
    let keyboard = Keyboard::default();
    with(|d| d.key(Key { code: 0x2e, scan: 0x53, extended: true, down: true, c: None, dead: None }, &keyboard)).unwrap();
    wait("Gelöschtes bleibt liegen", &mut || !drawn(62, 152));
    // Abgestürzt ist er gleich wieder da, abgemeldet nicht.
    let desk = crate::shell::keeper().unwrap();
    assert!(crate::shell::draws_desktop(desk.id) && !crate::shell::draws_desktop(desk.id + 1));
    desk.terminate(Status(1));
    wait("Fenster ohne Programm", &mut || with(|d| d.backdrops() == 0).unwrap());
    wait("Startet nicht neu", &mut || {
        crate::shell::keep_desktop();
        drawn(62, 50)
    });
    let desk = crate::shell::keeper().unwrap();
    crate::shell::forget(crate::accounts::current().id);
    assert!(!crate::shell::draws_desktop(desk.id));
    desk.terminate(Status(1));
    wait("Fenster nach dem Abmelden", &mut || with(|d| d.backdrops() == 0).unwrap());
    println!("Test Symbole auf dem Schreibtisch: OK");
}
