// SPDX-License-Identifier: GPL-2.0-or-later
//! Was wo im Fenster steht. `view` beschreibt es von oben nach unten, siehe `ui`.
use crate::{ui::{tint, Font, Ui, CENTER, LEFT, RIGHT}, *};
use dateiart::Kind;
use grafik::{mix, readable, theme::*};
use nt::space::Room;

pub const ROW: i32 = 42;
/// Zeile einer Datei mit ihrem Ordner darunter
pub const TALL: i32 = 46;
const LINE: i32 = 38;
const EDGE: i32 = 24;
/// Ab hier ist Platz für zwei Hälften.
const WIDE: i32 = 860;
/// Schmaler stehen die Knöpfe unten unter dem Text.
const TIGHT: i32 = 720;
/// So breit ist oben die Auswahl zwischen Ordnern und Aufräumen höchstens.
const SWITCH: i32 = 178;
const TOP: i32 = 125;
const STEP: i32 = 22;
const SELECTED: u32 = 0xe2e1e7;
/// Eine Farbe je Eintrag, der größte zuerst. Was danach kommt, ist grau.
const COLORS: [u32; ordner::usage::SINGLE] = [0x1f9d76, 0x2f8fe0, 0x5f5d66, 0xe8628f, 0x8a5ce6, 0xe58a2b, 0xb07a2a];
const OTHERS: u32 = 0x86858e;
const REST: u32 = 0xc4c3cb;
const SPINNER: i32 = 28;
/// Zeilen unter „Dateiarten“, die letzte ist für alles Übrige.
pub const TYPES: [(&str, Kind); 7] = [("Videos", Kind::Video), ("Programme", Kind::Program), ("Bilder", Kind::Picture), ("Archive", Kind::Archive), ("Musik", Kind::Sound),
    ("Dokumente", Kind::Text), ("Andere", Kind::File)];

pub fn kind_of(name: &[u16]) -> usize {
    let kind = match Kind::of(name, false) {
        Kind::Library => Kind::Program,
        Kind::Disk => Kind::Archive,
        Kind::Print => Kind::Text,
        kind => kind,
    };
    TYPES.iter().position(|one| one.1 == kind).unwrap_or(TYPES.len() - 1)
}
pub fn amount(bytes: u64) -> String {
    ordner::names::rounded(bytes, 1024)
}
fn files(count: u32) -> String {
    if count == 1 { "1 Datei".into() } else { format!("{} Dateien", number(count.into())) }
}

pub fn is_wide(client: &Rect) -> bool {
    client.right >= WIDE
}
pub fn field(client: &Rect) -> Rect {
    let width = (client.right / 3).min(220);
    // Schmaler steht „Aufräumen“ unten.
    let right = client.right - EDGE - if client.right < TIGHT { 0 } else { SWITCH + 12 };
    Rect::sized(right - width, 20, width, 32)
}
/// Die beiden Hälften. Im schmalen Fenster sind sie an derselben Stelle.
fn panes(client: &Rect) -> [Rect; 2] {
    let bottom = client.bottom - if client.right < TIGHT { 88 } else { 56 };
    let whole = Rect::new(EDGE, TOP, client.right - EDGE, bottom);
    if !is_wide(client) {
        return [whole; 2];
    }
    let middle = EDGE + ((whole.width() - 14) * 45 / 100).min(470);
    [Rect { right: middle, ..whole }, Rect { left: middle + 14, ..whole }]
}
/// Die Zeilen der Ordner, wenn sie zu sehen sind
pub fn list(client: &Rect, shown: usize) -> Option<Rect> {
    let pane = panes(client)[0];
    (is_wide(client) || shown == FOLDERS).then(|| Rect::new(pane.left + 1, pane.top + if is_wide(client) { 7 } else { 54 }, pane.right - 1, pane.bottom - 7))
}
pub fn right_list(client: &Rect) -> Rect {
    let pane = panes(client)[1];
    Rect::new(pane.left + 1, pane.top + 54, pane.right - 1, pane.bottom - 7)
}
/// Wo die Kacheln liegen
pub fn ground(client: &Rect) -> Rect {
    let pane = panes(client)[1];
    Rect::new(pane.left + 14, pane.top + 58, pane.right - 14, pane.bottom - 14)
}
/// So weit lassen sich die beiden Listen schieben.
pub fn most(app: &App, client: &Rect) -> [i32; 2] {
    if app.clean.on {
        return [clean::most(app, client), 0];
    }
    let shown = app.shown(client);
    let left = list(client, shown).map_or(0, |body| app.view.rows.len() as i32 * ROW - body.height());
    let right = match shown {
        KINDS => TYPES_HEIGHT - right_list(client).height(),
        FILES => app.largest.len() as i32 * TALL - right_list(client).height(),
        _ => 0,
    };
    [left.max(0), right.max(0)]
}
const TYPES_HEIGHT: i32 = TYPES.len() as i32 * LINE;
/// Liste und Rollbalken, links und rechts, wenn nicht alles zu sehen ist
pub fn thumbs(app: &App, client: &Rect) -> [Option<(Rect, Rect)>; 2] {
    let (most, bodies) = (most(app, client), if app.clean.on { [Some(clean::body(app, client)), None] } else { [list(client, app.shown(client)), Some(right_list(client))] });
    [0, 1].map(|side| {
        let (body, most) = (bodies[side]?, most[side]);
        let height = (i64::from(body.height()).pow(2) / i64::from(body.height() + most).max(1)).max(36) as i32;
        let top = i64::from(body.height() - height) * i64::from(app.scroll[side].clamp(0, most)) / i64::from(most.max(1));
        (most > 0).then(|| (body, Rect::sized(body.right - 9, body.top + top as i32, 6, height)))
    })
}

/// Farbe eines Eintrags und die Schrift darauf. Hat der Benutzer eine Farbe gewählt, sind es Stufen davon.
fn shade(group: usize) -> (u32, u32) {
    let Some(own) = tint().map(readable) else { return (COLORS.get(group).copied().unwrap_or(OTHERS), 0xffffff) };
    let step = group.min(COLORS.len()) as u32 * 24;
    (mix(own, 0xffffff, step), if step > 90 { INK } else { 0xffffff })
}
fn kind_color(kind: Kind) -> u32 {
    tint().map_or(kind.color(), readable)
}
pub fn is_bin(tree: &Tree, id: Id) -> bool {
    id.part == Part::One && id.node != ROOT && tree.up(id.node) == ROOT && tree.kind(id.node) == ordner::usage::Kind::Bin
}
/// Name, wie ihn der Dateimanager auch zeigt
pub fn name(tree: &Tree, node: u32) -> String {
    let own = text(tree.name(node));
    if node == ROOT || tree.up(node) != ROOT || !tree.is_folder(node) {
        return own;
    }
    match &own.to_lowercase()[..] {
        "$recycle.bin" => "Papierkorb".into(),
        "programme (x86)" | "program files (x86)" => "Programme (32 Bit)".into(),
        "programdata" => "Programmdaten".into(),
        _ => own,
    }
}
fn title(tree: &Tree, item: &Item) -> String {
    match item.id.part {
        Part::One => name(tree, item.id.node),
        Part::Files => files(item.count),
        _ => format!("Weitere {}", number(item.count.into())),
    }
}
fn icon(tree: &Tree, id: Id) -> Kind {
    match id.part {
        Part::One if is_bin(tree, id) => Kind::Folder,
        Part::One => Kind::of(tree.name(id.node), tree.is_folder(id.node)),
        Part::Small => Kind::Folder,
        _ => Kind::File,
    }
}
fn picture(ui: &Ui, kind: Kind, x: i32, y: i32, back: u32) {
    ui.picture(Rect::sized(x, y, 22, 22), back, |canvas| dateiart::draw(canvas, kind, 0, 0, 22, tint()));
}
/// Balken einer Zeile, so lang wie sein Anteil am größten
fn bar(ui: &Ui, area: Rect, size: u64, largest: u64, rgb: u32) {
    let width = (area.width() as u128 * u128::from(size) / u128::from(largest.max(1))) as i32;
    ui.pill(&Rect { right: area.left + width.clamp(8, area.width()), ..area }, rgb);
}
pub fn spinner(client: &Rect) -> Rect {
    let bottom = client.bottom - if client.right < TIGHT { 82 } else { 42 };
    Rect::sized(EDGE, bottom, SPINNER, SPINNER)
}
/// Nächstes Bild des Ladesymbols, ohne den Rest neu zu zeichnen
pub fn spin(app: &App, client: Rect, dc: u64) {
    Ui::new(app, dc, client).picture(spinner(&client), CANVAS, |canvas| grafik::loading(canvas, 0, 0, SPINNER, INK, unsafe { GetTickCount64() }));
}

/// Beschreibt das ganze Fenster und zeichnet es, wenn `dc` nicht 0 ist.
pub fn view(app: &App, client: Rect, dc: u64) -> Ui<'_> {
    let mut ui = Ui::new(app, dc, client);
    ui.fill(client, CANVAS);
    let tree = app.tree.lock();
    let shown = app.shown(&client);
    head(&mut ui, &tree);
    if app.clean.on || client.right >= TIGHT {
        ui.segments(client.right - EDGE, 19, &[(PANES[FOLDERS], Action::Clean(clean::Do::Show(false)), !app.clean.on), (clean::CLEAN, Action::Clean(clean::Do::Show(true)), app.clean.on)]);
    }
    if app.clean.on {
        drop(tree);
        clean::view(&mut ui);
        if app.choosing {
            choice(&mut ui);
        }
        return ui;
    }
    let [left, right] = panes(&client);
    if let Some(body) = list(&client, shown) {
        ui.card(&left);
        rows(&mut ui, &tree, body);
    }
    if shown != FOLDERS {
        ui.card(&right);
    }
    let names = &PANES[usize::from(is_wide(&client))..];
    let all: Vec<_> = names.iter().enumerate().map(|(at, name)| (*name, Action::Pane(at + PANES.len() - names.len()), at + PANES.len() - names.len() == shown)).collect();
    let width = ui.segments_width(names);
    ui.segments((right.left + right.right + width) / 2, right.top + 12, &all);
    match shown {
        MAP => tiles(&mut ui, &tree),
        KINDS => kinds(&mut ui),
        FILES => largest(&mut ui, &tree),
        _ => {}
    }
    foot(&mut ui, &tree);
    if app.choosing {
        choice(&mut ui);
    }
    ui
}
/// Laufwerk, Weg hierher und der Balken über alles
fn head(ui: &mut Ui, tree: &Tree) {
    let (app, client) = (ui.app, ui.client);
    let Some(drive) = app.drive() else {
        return ui.text(Rect::sized(EDGE, 20, client.right - 2 * EDGE, 32), MUTED, "Es ist kein Laufwerk da.");
    };
    let limit = if app.clean.on { client.right - EDGE - SWITCH - 12 } else { field(&client).left - 14 };
    let mut x = EDGE;
    if app.view.can_go_back() && !app.clean.on {
        ui.button(Rect::sized(x, 20, 32, 32), Action::Back, "", INK);
        let back = if ui.hot(Action::Back) { ELEVATED } else { SURFACE };
        ui.picture(Rect::sized(x + 6, 26, 20, 20), back, |canvas| grafik::sign::sign(canvas, grafik::sign::BACK, 0, 0, 20, INK));
        x += 44;
    }
    let area = Rect::sized(x, 20, (ui.measure(Font::Title, &drive.name()) + 26).min(limit - x), 32);
    ui.item(area, Action::Drives);
    if ui.hot(Action::Drives) || ui.focused(Action::Drives) || app.choosing {
        ui.round(&Rect::new(area.left - 8, area.top, area.right + 6, area.bottom), CONTROL_RADIUS, ELEVATED, if ui.focused(Action::Drives) { CONTROL } else { ELEVATED });
    }
    ui.write(Font::Title, Rect { right: area.right - 22, ..area }, INK, &drive.name(), LEFT);
    ui.arrow(area.right - 18, 29, if ui.hot(Action::Drives) || app.choosing { ELEVATED } else { CANVAS }, true);
    x = area.right + 10;

    // Vom Weg steht nur das Ende da, wenn er nicht ganz passt.
    let top = if app.clean.on { Id::ROOT } else { app.view.top(tree) };
    let mut way = Vec::new();
    if top.part == Part::Files {
        way.push((String::from("Dateien"), None));
    }
    let mut at = top.node;
    while at != ROOT {
        way.push((name(tree, at), (!way.is_empty()).then_some(at)));
        at = tree.up(at);
    }
    let sign = ui.measure(Font::Title, "›") + 16;
    let mut used = 0;
    let fits = way.iter().take_while(|part| {
        used += sign + ui.measure(Font::Title, &part.0);
        x + used <= limit
    }).count().max(1).min(way.len());
    for (part, node) in way[..fits].iter().rev() {
        ui.write(Font::Title, Rect::sized(x, 20, sign, 32), FAINT, "›", CENTER);
        x += sign;
        let area = Rect::sized(x, 20, ui.measure(Font::Title, part).min(limit - x).max(0) + 1, 32);
        let mut ink = INK;
        if let &Some(node) = node {
            ui.item(area, Action::Crumb(node));
            if ui.focused(Action::Crumb(node)) {
                ui.round(&Rect::new(area.left - 5, area.top, area.right + 5, area.bottom), CONTROL_RADIUS, CANVAS, CONTROL);
            }
            ink = if ui.hot(Action::Crumb(node)) { INK } else { MUTED };
        }
        ui.write(Font::Title, area, ink, part, LEFT);
        x = area.right;
    }

    // Die Farben sind dieselben wie links in den Zeilen. Der Rest ist auch, was sich nicht lesen ließ.
    if app.clean.on {
        let line = Rect::new(EDGE, 68, client.right - EDGE, 80);
        return summary(ui, drive, &line, &[(drive.used, drive.alarm().unwrap_or_else(|| tint().map_or(COLORS[1], readable)))]);
    }
    let mut parts: Vec<(u64, u32)> = app.view.tops.iter().take(5).filter(|item| item.id.part != Part::Small).enumerate().map(|(at, item)| (item.size, shade(at).0)).collect();
    parts.push((drive.used.saturating_sub(parts.iter().map(|part| part.0).sum()), REST));
    summary(ui, drive, &Rect::new(EDGE, 68, client.right - EDGE, 80), &parts);
}
/// Der Balken über alles und was noch frei ist
fn summary(ui: &Ui, drive: &Drive, bar: &Rect, parts: &[(u64, u32)]) {
    let client = ui.client;
    ui.parts(bar, parts, drive.all);
    let free = format!("{} frei", amount(drive.free()));
    let line = Rect::sized(EDGE, 88, client.right - 2 * EDGE, 21);
    ui.write(Font::Label, line, if drive.room() == Room::Full { DANGER } else { INK }, &free, LEFT);
    ui.text(Rect { left: line.left + ui.measure(Font::Label, &free) + 5, ..line }, MUTED, &format!("von {}", amount(drive.all)));
}
/// Alle Laufwerke zur Auswahl unter ihrem Namen. Solange sie da stehen, gilt nur ein Klick auf eines davon.
fn choice(ui: &mut Ui) {
    let app = ui.app;
    ui.items.retain(|item| item.1 == Action::Drives);
    let area = Rect::sized(EDGE - 8, 58, (ui.client.right - 2 * EDGE + 16).min(520), app.drives.len() as i32 * 36 + 14);
    ui.card(&area);
    for (at, drive) in app.drives.iter().enumerate() {
        let (line, action) = (Rect::sized(area.left + 7, area.top + 7 + at as i32 * 36, area.width() - 14, 36), Action::Drive(at));
        ui.item(line, action);
        let (hot, focus) = (ui.hot(action), ui.focused(action));
        if hot || focus || at == app.chosen {
            let back = if at == app.chosen { SELECTED } else if hot { ELEVATED } else { SURFACE };
            ui.round(&line, CONTROL_RADIUS, back, if focus { CONTROL } else { back });
        }
        let bar = Rect::sized(line.right - 120 - 10 - 110, line.top + 14, 120, 8);
        ui.text(Rect { left: line.left + 10, right: bar.left - 10, ..line }, INK, &drive.name());
        ui.parts(&bar, &[(drive.used, drive.alarm().unwrap_or_else(|| tint().map_or(COLORS[1], readable)))], drive.all);
        ui.write(Font::Normal, Rect { left: bar.right, right: line.right - 10, ..line }, MUTED, &format!("{} frei", amount(drive.free())), RIGHT);
    }
}
pub fn thumb(ui: &mut Ui, side: usize) -> i32 {
    let Some((body, thumb)) = thumbs(ui.app, &ui.client)[side] else { return 0 };
    ui.item(Rect { left: body.right - 14, ..body }, Action::Thumb(side));
    ui.pill(&thumb, if ui.app.held.is_some_and(|held| held.0 == side) { MUTED } else { CONTROL });
    8
}
/// Die Ordner links
fn rows(ui: &mut Ui, tree: &Tree, body: Rect) {
    let app = ui.app;
    let shift = thumb(ui, 0);
    if app.view.rows.is_empty() {
        let text = if app.view.is_searching() { "Nichts gefunden" } else if app.counting { "Gleich steht hier, was am meisten Platz braucht." } else { "Hier ist nichts." };
        return ui.text(Rect::sized(body.left + 16, body.top + 4, body.width() - 32, ROW), MUTED, text);
    }
    let (first, visible) = ((app.scroll[0] / ROW) as usize, (body.height() / ROW) as usize + 2);
    let bar_width = if body.width() >= 400 { 120 } else { 64 };
    let line = Rect::new(body.left + 5, 0, body.right - 5 - shift, 0);
    let size = Rect { left: line.right - 14 - 66, right: line.right - 14, ..line };
    let place = Rect::sized(size.left - 10 - bar_width, 0, bar_width, 8);
    // Tief unten wird es enger, damit der Name noch Platz hat.
    let deepest = app.view.rows.iter().skip(first).take(visible).map(|row| row.depth).max().unwrap_or(0) as i32;
    let step = STEP.min((place.left - 10 - line.left - 70 - 90).max(0) / deepest.max(1));
    let largest = app.view.rows.iter().filter(|row| row.depth == 0).map(|row| row.item.size).max().unwrap_or(0);
    let chosen = app.view.at(tree);
    ui.clip(Some(body));
    for (at, row) in app.view.rows.iter().enumerate().skip(first).take(visible) {
        let top = body.top + at as i32 * ROW - app.scroll[0];
        let line = Rect { top, bottom: top + ROW, ..line };
        let (item, x) = (&row.item, line.left + 10 + step * row.depth as i32);
        let hot = matches!(app.hot, Some(Action::Row(one) | Action::Fold(one)) if one == at);
        let back = if chosen == Some(at) { SELECTED } else if hot { ELEVATED } else { SURFACE };
        if back != SURFACE {
            let focus = chosen == Some(at) && app.keys && matches!(app.focus, Action::Row(_));
            ui.round(&line, CONTROL_RADIUS, back, if focus { CONTROL } else { back });
        }
        if app.view.can_open(tree, row) {
            ui.item(Rect { left: x - 6, right: x + 24, ..line }, Action::Fold(at));
            ui.arrow(x + 1, top + 13, back, app.view.is_open(row));
        }
        ui.item(line, Action::Row(at));
        if !ui.draws(&line) {
            continue;
        }
        picture(ui, icon(tree, item.id), x + 28, top + 10, back);
        let words = Rect { left: x + 60, right: place.left - 10, ..line };
        let title = title(tree, item);
        ui.text(words, INK, &title);
        if app.view.is_searching() {
            // Ein Treffer sagt auch, wo er liegt.
            let after = Rect { left: words.left + ui.measure(Font::Normal, &title) + 10, ..words };
            if after.width() > 40 {
                ui.write(Font::Small, after, FAINT, &way(tree, item.id.node), LEFT);
            }
        }
        // Was sich nicht lesen ließ, bekommt keine Zahl, die nicht stimmt.
        let single = item.id.part == Part::One;
        let note = if single && tree.is_link(item.id.node) { "Verknüpfung" } else if single && tree.is_closed(item.id.node) { "Kein Zugriff" } else { "" };
        if !note.is_empty() {
            ui.write(Font::Normal, Rect { left: place.left, right: size.right, ..line }, MUTED, note, RIGHT);
            continue;
        }
        let own = if row.item.id.part == Part::Small && row.depth == 0 { shade(COLORS.len()).0 } else { shade(row.group).0 };
        let rgb = if row.depth > 0 { mix(own, 0xffffff, 120) } else { own };
        bar(ui, Rect { top: top + 17, bottom: top + 25, ..place }, item.size, largest, rgb);
        ui.write(Font::Normal, Rect { top, bottom: top + ROW, ..size }, INK, &amount(item.size), RIGHT);
    }
    ui.clip(None);
}
/// `Benutzer › Mia › Videos`, für etwas direkt auf dem Laufwerk nur dieses
fn way(tree: &Tree, node: u32) -> String {
    let (mut at, mut parts) = (tree.up(node), Vec::new());
    while at != ROOT {
        parts.push(name(tree, at));
        at = tree.up(at);
    }
    if parts.is_empty() {
        return text(tree.name(ROOT)).trim_end_matches('\\').into();
    }
    parts.reverse();
    parts.join(" › ")
}
fn tiles(ui: &mut Ui, tree: &Tree) {
    let app = ui.app;
    let places = |tile: &Tile| Rect::new(tile.area[0], tile.area[1], tile.area[2], tile.area[3]);
    // Schmaler wäre eine Kachel nur noch ein Strich.
    let is_there = |area: &Rect| area.width() > 4 && area.height() > 4;
    // Die innere liegt vorn, deshalb gilt sie auch beim Klicken zuerst.
    ui.items.extend(app.tiles.iter().enumerate().rev().map(|(at, tile)| (places(tile), Action::Tile(at))).filter(|item| is_there(&item.0)));
    let chosen = app.view.selected.and_then(|id| tree.nearest(id, |id| app.tiles.iter().any(|tile| tile.item.id == id)));
    for (at, tile) in app.tiles.iter().enumerate() {
        let area = places(tile);
        if !is_there(&area) || !ui.draws(&area) {
            continue;
        }
        let (fill, ink) = shade(if tile.item.id.part == Part::Small && !tile.inner { COLORS.len() } else { tile.group });
        let (inset, radius, room, font) = if tile.inner { (1, 4, (64, 22), Font::Small) } else { (2, 7, (70, 34), Font::Label) };
        let mut back = if tile.inner { mix(fill, 0xffffff, 51) } else { fill };
        if app.hot == Some(Action::Tile(at)) {
            back = mix(back, 0xffffff, 26);
        }
        let mut shape = area.grown(-inset);
        if chosen == Some(tile.item.id) {
            // Ein Ring, außen dunkel und auf einer Kachel weiß
            let ring = if tile.inner { ink } else { INK };
            ui.round(&area, radius + 1, ring, ring);
            shape = area.grown(-inset - 1);
        }
        let radius = radius.min(shape.width() / 2).min(shape.height() / 2);
        ui.round(&shape, radius, back, back);
        if area.width() > room.0 && area.height() > room.1 {
            let (x, y, height) = if tile.inner { (7, 3, 18) } else { (9, 5, 20) };
            ui.write(font, Rect::new(area.left + x, area.top + y, area.right - x, area.top + y + height), ink, &title(tree, &tile.item), LEFT);
        }
    }
    if app.tiles.is_empty() {
        let area = ground(&ui.client);
        ui.write(Font::Normal, Rect { bottom: area.top + 40, ..area }, MUTED, if app.counting { "Wird gezählt" } else { "Hier belegt nichts Platz." }, CENTER);
    }
}
/// Symbol, Balken und Größe einer Zeile rechts. Zurück kommt der Platz für den Text.
fn line(ui: &Ui, area: Rect, kind: Kind, back: u32, size: u64, largest: u64, after: i32) -> Rect {
    let middle = (area.top + area.bottom) / 2;
    picture(ui, kind, area.left, middle - 11, back);
    let number = Rect { left: area.right - after - 66, right: area.right - after, ..area };
    let width = if area.width() >= 400 { 120 } else { 60 };
    let place = Rect::sized(number.left - 10 - width, middle - 4, width, 8);
    bar(ui, place, size, largest, kind_color(kind));
    ui.write(Font::Normal, number, INK, &amount(size), RIGHT);
    Rect { left: area.left + 32, right: place.left - 10, ..area }
}
fn kinds(ui: &mut Ui) {
    let (app, body) = (ui.app, right_list(&ui.client));
    let shift = thumb(ui, 1);
    let mut all: Vec<_> = app.kinds.iter().zip(TYPES).filter(|one| one.0.1 > 0).collect();
    // „Andere“ steht zuletzt, auch wenn es viel ist.
    all.sort_by_key(|((size, _), (_, kind))| (*kind == Kind::File, core::cmp::Reverse(*size)));
    let largest = all.iter().map(|one| one.0.0).max().unwrap_or(0);
    ui.clip(Some(body));
    for (at, (&(size, count), (name, kind))) in all.iter().enumerate() {
        let area = Rect::sized(body.left + 16, body.top + at as i32 * LINE - app.scroll[1], body.width() - 32 - shift, LINE);
        if ui.draws(&area) {
            let words = line(ui, area, *kind, SURFACE, size, largest, 64);
            ui.text(words, INK, name);
            ui.write(Font::Normal, Rect { left: area.right - 64, ..area }, MUTED, &number(count.into()), RIGHT);
        }
    }
    ui.clip(None);
    empty(ui, all.is_empty(), body);
}
fn largest(ui: &mut Ui, tree: &Tree) {
    let (app, body) = (ui.app, right_list(&ui.client));
    let shift = thumb(ui, 1);
    let largest = app.largest.first().map_or(0, |item| item.size);
    let chosen = app.file_at();
    ui.clip(Some(body));
    for (at, item) in app.largest.iter().enumerate() {
        let area = Rect::sized(body.left + 5, body.top + at as i32 * TALL - app.scroll[1], body.width() - 10 - shift, TALL);
        ui.item(area, Action::File(at));
        if !ui.draws(&area) {
            continue;
        }
        let back = if chosen == Some(at) { SELECTED } else if ui.hot(Action::File(at)) { ELEVATED } else { SURFACE };
        if back != SURFACE || app.keys && app.focus == Action::File(at) {
            let focus = app.keys && matches!(app.focus, Action::File(_));
            ui.round(&area, CONTROL_RADIUS, back, if focus { CONTROL } else { back });
        }
        let words = line(ui, Rect { left: area.left + 11, right: area.right - 11, ..area }, icon(tree, item.id), back, item.size, largest, 0);
        ui.text(Rect { top: area.top + 3, bottom: area.top + 24, ..words }, INK, &name(tree, item.id.node));
        ui.write(Font::Small, Rect { top: area.top + 23, bottom: area.top + 41, ..words }, MUTED, &way(tree, item.id.node), LEFT);
    }
    ui.clip(None);
    empty(ui, app.largest.is_empty(), body);
}
fn empty(ui: &Ui, is_empty: bool, body: Rect) {
    if is_empty {
        ui.write(Font::Normal, Rect { bottom: body.top + 40, ..body }, MUTED, if ui.app.counting { "Wird gezählt" } else { "Hier liegt keine Datei." }, CENTER);
    }
}
/// Was gewählt ist, und was sich damit tun lässt
fn foot(ui: &mut Ui, tree: &Tree) {
    let (app, client) = (ui.app, ui.client);
    let top = client.bottom - 44;
    let can_erase = app.view.selected.is_some_and(|id| id.part == Part::One && remove::erasable(&text(&tree.path(id.node))));
    let left = if can_erase {
        ui.buttons(client.right - EDGE, top, &[("Im Dateimanager zeigen", Action::Show, false), ("Löschen …", Action::Erase, false)])
    } else {
        // Der Knopf bleibt an seiner Stelle und ist nur blass.
        let area = Rect::sized(client.right - EDGE - ui.button_width("Löschen …"), top, ui.button_width("Löschen …"), 32);
        ui.round(&area, CONTROL_RADIUS, SURFACE, BORDER);
        ui.write(Font::Normal, area, FAINT, "Löschen …", CENTER);
        ui.buttons(area.left - 8, top, &[("Im Dateimanager zeigen", Action::Show, false)])
    };
    let mut area = if client.right < TIGHT { Rect::sized(EDGE, client.bottom - 80, client.right - 2 * EDGE, 24) } else { Rect::new(EDGE, top, left - 12, top + 32) };
    if client.right < TIGHT {
        ui.button(Rect::sized(EDGE, top, ui.button_width(clean::CLEAN), 32), Action::Clean(clean::Do::Show(true)), clean::CLEAN, INK);
    }
    if app.counting {
        if ui.draws(&spinner(&client)) {
            ui.picture(spinner(&client), CANVAS, |canvas| grafik::loading(canvas, 0, 0, SPINNER, INK, unsafe { GetTickCount64() }));
        }
        area.left += SPINNER + 10;
        let width = ui.measure(Font::Normal, "Abbrechen") + 2;
        let words = status(app, tree);
        let x = (area.left + ui.measure(Font::Normal, &words) + 14).min(area.right - width);
        ui.link(x, (area.top + area.bottom) / 2 - 14, Action::Stop, "Abbrechen");
        return ui.text(Rect { right: x - 10, ..area }, MUTED, &words);
    }
    ui.text(area, MUTED, &status(app, tree));
}
fn status(app: &App, tree: &Tree) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(item) = app.view.selected.and_then(|id| app.known(tree, id)) {
        let id = item.id;
        parts.push(title(tree, &item));
        let size = amount(item.size);
        parts.push(match id.part {
            Part::One if tree.is_link(id.node) => "Verknüpfung, zählt an ihrem Ziel".into(),
            Part::One if !tree.is_folder(id.node) => size,
            Part::Files => size,
            _ => format!("{size} in {}", files(item.files)),
        });
        if id.part == Part::One && tree.is_closed(id.node) {
            parts.push("kein Zugriff".into());
        }
        return parts.join(" · ");
    }
    if app.view.is_searching() {
        parts.push(match app.view.rows.len() {
            HITS => format!("Die {HITS} größten Treffer"),
            1 => "1 Treffer".into(),
            count => format!("{count} Treffer"),
        });
        if tree.is_full() {
            parts.push("nicht jede Datei durchsucht".into());
        }
        return parts.join(" · ");
    }
    let top = app.view.top(tree);
    let (size, count) = if top.part == Part::One { (tree.size(top.node), tree.files(top.node)) } else { app.view.tops.iter().fold((0, 0), |all, item| (all.0 + item.size, all.1 + item.files)) };
    parts.push(format!("{}{} in {}", if app.counting { "Bisher " } else { "" }, amount(size), files(count)));
    if app.stopped {
        parts.push("nicht zu Ende gezählt".into());
    }
    match tree.closed {
        _ if top != Id::ROOT => {}
        0 => {}
        1 => parts.push("1 Ordner nicht lesbar".into()),
        count => parts.push(format!("{} Ordner nicht lesbar", number(count.into()))),
    }
    parts.join(" · ")
}
