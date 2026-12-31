// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Mediathek und die Warteschlange
use crate::{signs, state::{count, time, Act, Page, Song, Sort, State}, view::{art, empty, gone, inside, lifted, View, FIELD}};
use alloc::format;
use blatt::entry::Style as Field;
use grafik::{mix, plate::Shadow, sign::{self, Stroke}, theme::*, tone, Color, Rect, BOLD, NORMAL};

const PLACES: [(&str, &[Stroke], Color); 6] = [("Start", signs::HOME, 0x8a5ce6), ("Titel", sign::NOTE, 0xe8598e), ("Alben", signs::DISC, 0x2f8fe0), ("Interpreten", signs::PERSON, 0x1f9d76), ("Listen", signs::QUEUE, 0xe8892b), ("Zuletzt", sign::TIMER, 0x5f5d66)];
const HIGH: i32 = 54;

pub fn scroll_mark(ui: &mut View, area: &Rect, scroll: i32, most: i32) {
    if most > 0 {
        let long = (area.height() * area.height() / (area.height() + most)).max(28);
        let top = area.top + 4 + scroll * (area.height() - long - 8) / most;
        ui.canvas.rounded(&Rect::sized(area.right - 7, top, 4, long), 2, mix(ui.sheet, tone(INK), 60));
    }
}
pub fn draw(ui: &mut View, state: &mut State, area: &Rect) {
    let nav = if area.width() >= 720 { 190 } else { 60 };
    let right = if area.width() >= 1060 && state.at.is_some() { 292 } else { 0 };
    places(ui, state, &Rect { right: area.left + nav, ..*area }, nav > 100);
    page(ui, state, &Rect { left: area.left + nav, right: area.right - right, ..*area });
    if right > 0 {
        aside(ui, state, &Rect { left: area.right - right, ..*area });
    }
}
fn places(ui: &mut View, state: &State, area: &Rect, words: bool) {
    let now = match state.page { Page::Home => 0, Page::Songs => 1, Page::Albums | Page::Album(..) => 2, Page::Artists | Page::Artist(_) => 3, Page::Lists => 4, Page::Recent => 5, _ => 9 };
    let mut y = area.top + 12;
    let line = |y: i32| Rect::new(area.left + 10, y, area.right - 4, y + 38);
    for (at, (name, strokes, color)) in PLACES.into_iter().enumerate() {
        let (place, act) = (line(y), Act::Go(at as u8));
        if at == now { ui.card(&place, 11) } else { ui.hover(&place, 11, act) }
        let icon = Rect::sized(place.left + 9, place.top + 7, 24, 24);
        ui.plate(&icon, 7, (color, 255), (mix(color, 0, 36), 255), Some(Shadow { color, alpha: 60, blur: 5, down: 2 }));
        ui.sign(strokes, &icon, 16, WHITE);
        if words {
            ui.within(if at == now { &BOLD } else { &NORMAL }, 14, icon.right + 11, &place, place.right - icon.right - 14, name, tone(INK));
        }
        ui.hit(place, act);
        y += 40;
    }
    if words && !state.lists.is_empty() && y + 70 < area.bottom {
        ui.line(&BOLD, 12, area.left + 20, &Rect::sized(area.left, y + 10, 100, 26), "Deine Listen", tone(MUTED));
        y += 38;
        for (at, (name, _)) in state.lists.iter().enumerate() {
            if y + 38 > area.bottom {
                break;
            }
            let (place, act) = (line(y), Act::Pin(at));
            if state.page == Page::List(at) { ui.card(&place, 11) } else { ui.hover(&place, 11, act) }
            ui.sign(signs::QUEUE, &Rect::sized(place.left + 9, place.top, 24, 38), 16, tone(INK));
            ui.within(&NORMAL, 14, place.left + 44, &place, place.width() - 52, name, tone(INK));
            ui.hit(place, act);
            y += 40;
        }
    }
}
fn page(ui: &mut View, state: &mut State, area: &Rect) {
    let (left, right) = (area.left + 14, area.right - 14);
    let head = Rect::new(left, area.top + 12, right, area.top + 50);
    let searching = !state.search.text.trim().is_empty();
    let mut x = right;
    let find = 200.min(head.width() / 2);
    if !matches!(state.page, Page::List(_) | Page::Album(..)) || searching {
        x -= find;
        let field = Rect::sized(x, head.top + 2, find, 34);
        let focused = state.focus == Some(Act::Search);
        state.search.draw(ui, field, Act::Search, &Field { focused, ..FIELD }, "Suchen");
        x -= 8;
    }
    if state.page == Page::Songs || searching {
        let name = match state.sort { Sort::Title => "Titel", Sort::Artist => "Interpret", Sort::Album => "Album", Sort::New => "Neueste" };
        let wide = BOLD.width(name, 13) + 44;
        x -= wide;
        let place = Rect::sized(x, head.top + 2, wide, 34);
        ui.hover(&place, 9, Act::SortMenu);
        ui.sign(signs::SORT, &Rect::sized(x + 8, place.top, 20, 34), 16, tone(INK));
        ui.line(&BOLD, 13, x + 34, &place, name, tone(INK));
        ui.hit(place, Act::SortMenu);
        x -= 4;
    }
    if state.page == Page::Lists && !searching {
        x -= 110;
        ui.button(Rect::sized(x, head.top + 2, 106, 34), "Neue Liste", Act::NewList, true);
        x -= 4;
    }
    let long = !state.songs.is_empty() && (searching || !matches!(state.page, Page::Home));
    let title = if searching { "Gefunden" } else {
        match &state.page { Page::Home => "Start", Page::Songs => "Titel", Page::Albums => "Alben", Page::Artists => "Interpreten", Page::Lists => "Listen", Page::Recent => "Zuletzt gehört", Page::Album(_, name) | Page::Artist(name) => name, Page::List(_) | Page::Stage => "" }
    };
    if matches!(state.page, Page::List(_)) && !searching {
        x -= 90;
        ui.button(Rect::sized(x, head.top + 2, 88, 34), "Löschen", Act::DropList, false);
        let field = Rect::new(left, head.top, (left + 320).min(x - 10), head.bottom);
        if state.focus == Some(Act::Name) {
            state.name.draw(ui, field, Act::Name, &Field { font: &BOLD, ..FIELD }, "Name");
        } else {
            ui.hover(&Rect { left: left - 6, ..field }, 9, Act::Name);
            ui.within(&BOLD, 24, left, &field, field.width(), &state.name.text, tone(INK));
            ui.hit(field, Act::Name);
        }
    } else {
        ui.within(&BOLD, 24, left, &head, x - left - 8, title, tone(INK));
    }
    let mut top = head.bottom + 8;
    if long {
        ui.button(Rect::sized(left, top, 104, 34), "Abspielen", Act::PlayAll, true);
        ui.button(Rect::sized(left + 112, top, 90, 34), "Mischen", Act::MixAll, false);
        let all: f64 = state.songs.iter().map(|song| song.seconds).sum();
        let text = if all > 0.0 { format!("{}, {}", count(state.songs.len()), time(all)) } else { count(state.songs.len()) };
        ui.line(&NORMAL, 14, left + 218, &Rect::sized(left, top, 100, 34), &text, tone(MUTED));
        top += 46;
    }
    let below = Rect { top, ..*area };
    if state.songs.is_empty() && state.tiles.is_empty() {
        let (title, text) = if searching { ("Nichts gefunden", "Versuch es mit einem anderen Wort.") } else if state.scanning { ("Suche Musik …", "Gleich ist deine Mediathek da.") } else {
            match state.page {
                Page::Lists => ("Noch keine Listen", "Stell dir deine Lieblingslieder zusammen."),
                Page::List(_) => ("Noch leer", "Rechtsklick auf ein Lied, dann hier hinein."),
                Page::Recent => ("Noch nichts gehört", "Hier steht, was du zuletzt gehört hast."),
                _ => ("Noch keine Musik", "Leg Lieder in deinen Ordner „Musik“."),
            }
        };
        let y = empty(ui, &below, if searching { signs::GLASS } else { sign::NOTE }, title, text);
        if !searching && !state.scanning && matches!(state.page, Page::Home | Page::Songs | Page::Albums | Page::Artists) {
            ui.button(Rect::sized(area.left + (area.width() - 150) / 2, y, 150, 36), "Ordner dazu", Act::AddFolder, true);
        }
        state.scroll_most = 0;
        return;
    }
    let scroll = state.scroll;
    let mut y = top + 4 - scroll;
    inside(ui, &below, |ui| {
        if !state.tiles.is_empty() {
            if state.page == Page::Home {
                ui.line(&BOLD, 15, left, &Rect::sized(left, y, 100, 28), "Neu bei dir", tone(INK));
                y += 36;
            }
            tiles(ui, state, &Rect { left, right, ..below }, &mut y);
        }
        if !state.songs.is_empty() {
            if !state.tiles.is_empty() {
                ui.line(&BOLD, 15, left, &Rect::sized(left, y, 100, 28), if state.page == Page::Home { "Zuletzt gehört" } else { "Alle Lieder" }, tone(INK));
                y += 36;
            }
            songs(ui, state, &Rect { left: left - 4, right: right + 4, ..below }, &mut y);
        }
    });
    y += 14;
    state.scroll_most = (y + scroll - area.bottom).max(0);
    if state.scroll > state.scroll_most {
        (state.scroll, state.dirty) = (state.scroll_most, true);
    }
    scroll_mark(ui, &below, state.scroll, state.scroll_most);
}
fn tiles(ui: &mut View, state: &mut State, area: &Rect, y: &mut i32) {
    let gap = 14;
    let columns = ((area.width() + gap) / (176 + gap)).max(2);
    let wide = (area.width() - gap * (columns - 1)) / columns;
    let high = wide + 46;
    for at in 0..state.tiles.len() {
        let place = Rect::sized(area.left + at as i32 % columns * (wide + gap), *y + at as i32 / columns * (high + gap), wide, high);
        if place.bottom < area.top || place.top > area.bottom {
            continue;
        }
        let picture = state.cover(&state.tiles[at].cover.clone());
        let tile = &state.tiles[at];
        let (act, play) = (Act::Tile(at), Act::TilePlay(at));
        let hot = ui.hot == Some(act) || ui.hot == Some(play);
        ui.card(&if hot { place.grown(1) } else { place }, 14);
        let front = Rect::sized(place.left + 7, place.top + 7, wide - 14, wide - 14);
        let round = if matches!(tile.page, Page::Artist(_)) { front.width() / 2 } else { 9 };
        art(ui, &picture, &front, round);
        ui.within(&BOLD, 14, place.left + 11, &Rect::sized(place.left, front.bottom + 5, wide, 20), wide - 22, &tile.title, tone(INK));
        ui.within(&NORMAL, 13, place.left + 11, &Rect::sized(place.left, front.bottom + 24, wide, 20), wide - 22, &tile.under, tone(MUTED));
        ui.hit(place, act);
        if hot && !tile.songs.is_empty() {
            let button = Rect::sized(front.right - 46, front.bottom - 46, 38, 38);
            let button = ui.key(button, 19, play, ui.fill);
            signs::play(ui.canvas, &button, 18, false, WHITE);
        }
    }
    let rows = (state.tiles.len() as i32 + columns - 1) / columns;
    *y += rows * (high + gap) + 6;
}
fn songs(ui: &mut View, state: &mut State, area: &Rect, y: &mut i32) {
    let playing = state.now().map(|song| song.path.clone());
    let album = area.width() > 620 && !matches!(state.page, Page::Album(..));
    let first = ((area.top - *y) / HIGH).max(0) as usize;
    for at in first..state.songs.len() {
        let place = Rect::sized(area.left, *y + at as i32 * HIGH, area.width(), HIGH);
        if place.top > area.bottom {
            break;
        }
        let song: Song = state.songs[at].clone();
        let picture = state.cover(&song);
        let act = Act::Row(at);
        let on = playing.as_ref() == Some(&song.path);
        if on { ui.card(&place.grown(-2), 11) } else if ui.hot == Some(Act::More(at)) { ui.plate(&place.grown(-2), 11, (tone(INK), 14), (0, 0), None) } else { ui.hover(&place.grown(-2), 11, act) }
        ui.hit(place, act);
        lifted(ui, &picture, &Rect::sized(place.left + 9, place.top + 7, 40, 40), 7);
        let end = place.right - 104;
        let middle = if album { place.left + (end - place.left) * 58 / 100 } else { end };
        let left = place.left + 61;
        ui.within(&BOLD, 14, left, &Rect { top: place.top + 7, bottom: place.top + 27, ..place }, middle - left - 12, &song.title, if on { ui.link } else { tone(INK) });
        ui.within(&NORMAL, 13, left, &Rect { top: place.top + 27, bottom: place.top + 47, ..place }, middle - left - 12, song.by(), tone(MUTED));
        if album {
            ui.within(&NORMAL, 14, middle, &place, end - middle - 10, &song.album, tone(MUTED));
        }
        if song.seconds > 0.0 {
            ui.right(&NORMAL, 14, &Rect { right: place.right - 48, ..place }, &time(song.seconds), tone(MUTED));
        }
        let more = Rect::sized(place.right - 42, place.top + 11, 32, 32);
        ui.hover(&more, 8, Act::More(at));
        ui.sign(sign::MORE, &more, 18, tone(MUTED));
        ui.hit(more, Act::More(at));
    }
    *y += state.songs.len() as i32 * HIGH;
}
/// Rechts in der Mediathek: was gerade läuft und was danach kommt
fn aside(ui: &mut View, state: &mut State, area: &Rect) {
    let Some(song) = state.now().cloned() else { return };
    let wide = area.width() - 14;
    let one = Rect::sized(area.left, area.top + 14, wide, wide - 60 + 62);
    ui.card(&one, 14);
    let picture = state.art.clone();
    let side = wide - 60;
    lifted(ui, &picture, &Rect::sized(one.left + 30, one.top + 14, side, side - 14), 12);
    let text = Rect::sized(one.left, one.top + side + 8, wide, 22);
    ui.within(&BOLD, 14, one.left + 16, &text, wide - 32, &song.title, tone(INK));
    ui.within(&NORMAL, 13, one.left + 16, &text.moved(0, 21), wide - 32, song.by(), tone(MUTED));
    ui.hit(one, Act::ToLibrary);
    let two = Rect::new(area.left, one.bottom + 10, one.right, area.bottom - 8);
    if two.height() < 100 {
        return;
    }
    ui.card(&two, 14);
    ui.line(&BOLD, 13, two.left + 14, &Rect { bottom: two.top + 40, ..two }, "Als Nächstes", tone(MUTED));
    let below = Rect { top: two.top + 40, bottom: two.bottom - 6, ..two };
    let mut y = below.top;
    inside(ui, &below, |ui| rows(ui, state, &Rect { left: below.left + 4, right: below.right - 4, ..below }, &mut y, state.at.map_or(0, |at| at + 1)));
}
/// Die Spalte neben dem Bild
pub fn queue(ui: &mut View, state: &mut State, area: &Rect, y: &mut i32) {
    if state.queue.is_empty() {
        empty(ui, area, signs::QUEUE, "Nichts in der Schlange", "Zieh Lieder hierher.");
        return;
    }
    let line = Rect::sized(area.left + 18, *y, area.width() - 30, 34);
    ui.line(&NORMAL, 13, line.left, &line, &count(state.queue.len()), tone(MUTED));
    let mut right = line.right - 34;
    for (strokes, act, on) in [(sign::BIN, Act::ClearQueue, false), (signs::REPEAT, Act::Repeat, state.repeat != crate::state::Repeat::Off), (signs::SHUFFLE, Act::Shuffle, state.shuffle)] {
        ui.tool(strokes, Rect::sized(right, line.top, 34, 34), act, on);
        if act == Act::Repeat && state.repeat == crate::state::Repeat::One {
            ui.line(&BOLD, 10, right + 25, &Rect::sized(right, line.top, 34, 16), "1", ui.link);
        }
        right -= 38;
    }
    *y += 42;
    rows(ui, state, &Rect { left: area.left + 8, right: area.right - 10, ..*area }, y, 0);
}
fn rows(ui: &mut View, state: &mut State, area: &Rect, y: &mut i32, from: usize) {
    let high = 56;
    let first = from + ((area.top - *y) / high).max(0) as usize;
    for at in first..state.queue.len() {
        let place = Rect::sized(area.left, *y + (at - from) as i32 * high, area.width(), high);
        if place.top > area.bottom {
            break;
        }
        let song = state.queue[at].song.clone();
        let picture = state.cover(&song);
        let (act, on, hot) = (Act::Queued(at), state.at == Some(at), ui.hot == Some(Act::Queued(at)) || ui.hot == Some(Act::QueuedGone(at)));
        if on { ui.card(&place.grown(-2), 11) } else if hot { ui.plate(&place.grown(-2), 11, (tone(INK), 16), (0, 0), None) }
        ui.hit(place, act);
        lifted(ui, &picture, &Rect::sized(place.left + 9, place.top + 7, 42, 42), 8);
        let left = place.left + 62;
        let end = place.right - 54;
        ui.within(if on { &BOLD } else { &NORMAL }, 14, left, &Rect { top: place.top + 8, bottom: place.top + 28, ..place }, end - left, &song.title, if on { ui.link } else { tone(INK) });
        ui.within(&NORMAL, 13, left, &Rect { top: place.top + 28, bottom: place.top + 48, ..place }, end - left, song.by(), tone(MUTED));
        if hot && !on {
            gone(ui, &Rect::sized(place.right - 40, place.top + 13, 30, 30), Act::QueuedGone(at));
        } else if song.seconds > 0.0 {
            ui.right(&NORMAL, 13, &Rect { right: place.right - 12, ..place }, &time(song.seconds), tone(MUTED));
        }
    }
    *y += (state.queue.len().saturating_sub(from)) as i32 * high + 10;
}
