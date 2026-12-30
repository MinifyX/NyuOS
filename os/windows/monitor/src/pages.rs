// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Bereiche
use crate::{common, connections, data::{bytes, count, duration, percent, rate, Data, Group, Kind, Process, POINTS}, past::{self, limit, Past, PAST}, ui::*, Action, App, Asking, HISTORY, PAGES, SPEEDS};
use alloc::{format, string::String, vec::Vec};
use grafik::{theme::*, Rect};
use gui::MARK;

pub const RES: [&str; 5] = ["CPU", "Arbeitsspeicher", "Grafikkarte", "Datenträger", "Netzwerk"];
const CPU: usize = 0;
const MEMORY: usize = 1;
const CARD: usize = 2;
const DISK: usize = 3;
/// Welcher Verlauf zu welchem Wert gehört
const SERIES: [usize; 5] = [0, 2, 5, 3, 4];
/// Die Werte, die es auf diesem PC gibt
pub fn resources(data: &Data) -> Vec<usize> {
    (0..RES.len()).filter(|&res| res != CARD || data.has_card()).collect()
}
pub const COLUMN: i32 = 98;

/// Ganze Prozent, aufgerundet: Wer etwas tut, steht nicht mit 0 da.
pub fn whole(thousandths: u32) -> String {
    format!("{} %", thousandths.div_ceil(10).min(100))
}
fn value(data: &Data, res: usize) -> String {
    let now = &data.now;
    match res {
        CPU => whole(now.cpu),
        MEMORY => format!("{} %", now.memory[0] * 100 / now.memory[1].max(1)),
        CARD => whole(now.card),
        DISK => rate(now.disk.iter().sum()),
        _ => rate(now.net.iter().sum()),
    }
}
fn about(data: &Data, res: usize) -> String {
    let now = &data.now;
    match res {
        CPU if data.processors == 1 => "1 Kern".into(),
        CPU => format!("{} Kerne", data.processors),
        MEMORY => format!("{} von {}", bytes(now.memory[0]), bytes(now.memory[1])),
        CARD => "Bildaufbau".into(),
        DISK => format!("{} % aktiv", now.disk_busy / 10),
        _ => format!("{} empfangen", rate(now.net[0])),
    }
}
pub fn details(data: &Data, res: usize) -> Vec<(&'static str, String)> {
    let (now, devices) = (&data.now, &data.devices);
    match res {
        CPU => Vec::from([("Prozesse", count(data.processes.len() as u64)), ("Threads", count(now.threads as u64)), ("Handles", count(now.handles.into())),
            ("Läuft seit", duration(now.running_for)), ("Davon das System", percent(now.kernel)), ("Wechsel je Sekunde", count(now.switches))]),
        MEMORY => Vec::from([("In Benutzung", bytes(now.memory[0])), ("Verfügbar", bytes(now.memory[1] - now.memory[0])), ("Insgesamt", bytes(now.memory[1])),
            ("Davon Programme", bytes(data.processes.iter().map(|process| process.memory).sum()))]),
        CARD => Vec::from([("Aktive Zeit", percent(now.card)), ("Grafikspeicher", bytes(devices.card_memory))]),
        DISK => Vec::from([("Aktive Zeit", percent(now.disk_busy)), ("Lesen", rate(now.disk[0])), ("Schreiben", rate(now.disk[1])), ("Größe", bytes(devices.disk_size)),
            ("Gelesen seit dem Start", bytes(devices.disk_read)), ("Geschrieben seit dem Start", bytes(devices.disk_written))]),
        _ => Vec::from([("Empfangen", rate(now.net[0])), ("Senden", rate(now.net[1])), ("Empfangen seit dem Start", bytes(devices.received)),
            ("Gesendet seit dem Start", bytes(devices.sent))]),
    }
}
/// Obergrenze der Kurve: 100 % oder die nächste runde Zahl über dem höchsten Wert
fn scale(values: &[u64], res: usize) -> (u64, String) {
    if res < DISK {
        return (1000, "100 %".into());
    }
    let limit = limit(values, 1 << 20);
    (limit, format!("{} MB/s", limit >> 20))
}

pub fn title(ui: &mut Ui, app: &App, name: &str, back: bool) {
    let mut left = ui.left;
    if back {
        let area = Rect::sized(left - 12, ui.y - HEAD + 21, 32, 32);
        ui.button(area, Action::Back, "‹", INK);
        left += 32;
    }
    if !app.narrow {
        ui.mark(left, ui.y - HEAD + 19, PAGES[app.page].1, crate::lines(app.page));
        left += MARK + 14;
    }
    ui.write(Font::Title, Rect::new(left, ui.y - HEAD + 16, ui.right, ui.y - 16), INK, name, LEFT);
}
/// Kacheln mit den Werten, nebeneinander oder in der kleinen Ansicht untereinander
fn tiles(ui: &mut Ui, app: &App, columns: i32) -> i32 {
    let (width, height, all) = (ui.width() / columns, 84, resources(&app.data));
    let rows = (all.len() as i32 + columns - 1) / columns;
    for (at, i) in all.into_iter().enumerate() {
        let (column, row) = (at as i32 % columns, at as i32 / columns);
        let area = Rect::sized(ui.left + column * width, ui.y + row * height, if column == columns - 1 { ui.right - ui.left - column * width } else { width }, height);
        let (action, inner) = (Action::Resource(i), area.grown(-4));
        ui.item(area, action);
        let chosen = app.resource == i && !app.small;
        if chosen || ui.hot(action) || ui.focused(action) {
            ui.round(&inner, CONTROL_RADIUS, if chosen { ELEVATED } else { CANVAS }, if ui.focused(action) { CONTROL } else if chosen { ELEVATED } else { CANVAS });
        }
        let text = Rect { left: area.left + GAP, right: area.right - 10, ..area };
        ui.text(Rect { top: area.top + 10, bottom: area.top + 30, ..text }, MUTED, RES[i]);
        ui.write(Font::Number, Rect { top: area.top + 28, bottom: area.top + 54, ..text }, INK, &value(&app.data, i), LEFT);
        ui.text(Rect { top: area.top + 53, bottom: area.top + 73, ..text }, MUTED, &about(&app.data, i));
    }
    height * rows
}

pub fn small(ui: &mut Ui, app: &App) {
    (ui.left, ui.right, ui.y) = (12, ui.client.right - 12, 12);
    let count = resources(&app.data).len() as i32;
    let height = 84 * count;
    ui.card(&Rect::sized(ui.left, ui.y, ui.width(), height));
    tiles(ui, app, 1);
    for i in 1..count {
        ui.line(ui.y + 84 * i);
    }
    ui.y += height + 10;
    ui.button(Rect::sized(ui.left, ui.y, ui.width(), 34), Action::Small, "Große Ansicht", INK);
    ui.y += 34;
}
/// Sagt in einem Satz, was gerade auffällt.
fn hint(data: &Data) -> (String, String, Option<u64>) {
    if let Some(group) = data.groups.iter().find(|group| group.hung) {
        return (format!("{} reagiert nicht", group.name), "Warte kurz oder starte das Programm neu.".into(), Some(group.key));
    }
    let [used, all] = data.now.memory;
    let programs = || data.groups.iter().filter(|group| group.kind != Kind::System);
    if let Some(group) = programs().max_by_key(|group| group.cpu).filter(|group| group.cpu > 600) {
        return (format!("{} braucht gerade {} der CPU", group.name, percent(group.cpu)), "Alles andere kann dadurch langsamer werden.".into(), Some(group.key));
    }
    if let Some(group) = programs().max_by_key(|group| group.memory).filter(|_| used * 10 > all * 9) {
        return (format!("Der Arbeitsspeicher ist fast voll. {} belegt {}", group.name, bytes(group.memory)), "Es sind weniger als 10 % frei.".into(), Some(group.key));
    }
    ("Alles ruhig, gerade bremst nichts".into(), format!("{} Arbeitsspeicher sind frei.", bytes(all - used)), None)
}
pub fn overview(ui: &mut Ui, app: &App) {
    let data = &app.data;
    title(ui, app, "Übersicht", app.narrow);
    ui.buttons(ui.right, ui.y - HEAD + 21, &[("Kleine Ansicht", Action::Small, false)]);
    if app.options.tips {
        let (text, below, key) = hint(data);
        let area = Rect::sized(ui.left, ui.y, ui.width(), 72);
        ui.card(&area);
        let mut right = ui.right - GAP;
        if let Some(key) = key {
            right = ui.buttons(right, area.top + 20, &[("Ansehen", Action::Group(key), false)]) - 12;
        }
        ui.write(Font::Section, Rect::new(ui.left + GAP, area.top + 14, right, area.top + 38), INK, &text, LEFT);
        ui.text(Rect::new(ui.left + GAP, area.top + 38, right, area.top + 59), MUTED, &below);
        ui.y += 86;
    }
    let (top, res) = (ui.y, app.resource);
    let count = resources(data).len() as i32;
    let columns = match ui.width() {
        ..560 => 2,
        560..700 if count > 4 => 3,
        _ => count,
    };
    let details = if app.more { details(data, res) } else { Vec::new() };
    let across = (ui.width() / 180).clamp(2, 6);
    let rows = (details.len() as i32 + across - 1) / across;
    let each = res == CPU && app.options.cores && data.cores.len() > 1;
    let grid = Grid::new(data.cores.len(), ui.width() - 2 * GAP);
    // Mit einer Kurve ist sie so hoch wie zwei Reihen von Kernen.
    let more_cores = if each { (grid.rows - 2).max(0) * CORE + if data.cores.len() > FEW { ALL } else { 0 } } else { 0 };
    let tall = 84 * ((count + columns - 1) / columns) + 282 + more_cores + if rows > 0 { rows * 52 + 10 } else { 0 };
    ui.card(&Rect::sized(ui.left, top, ui.width(), tall));
    ui.y += tiles(ui, app, columns);
    ui.line(ui.y);
    ui.write(Font::Section, Rect::sized(ui.left + GAP, ui.y + 17, 200, 24), INK, RES[res], LEFT);
    if res == CPU && data.cores.len() > 1 {
        cores_switch(ui, app, ui.right - GAP, ui.y + 12);
    }
    let seconds = 60 * app.options.every() / 1000;
    if each {
        // Alle passen nicht mehr lesbar hierher. Dann stehen hier die mit der meisten Arbeit, die anderen eine Ebene tiefer.
        few_cores(ui, app, &grid, data.busiest());
        ui.y += 219 + (grid.rows - 2).max(0) * CORE;
        ui.text(Rect::sized(ui.left + GAP, ui.y, ui.width() - 2 * GAP, 22), MUTED, &format!("Jede Kurve: {seconds} Sekunden, bis 100 %"));
        ui.y += 30;
        if data.cores.len() > FEW {
            all_cores_row(ui, data.cores.len());
        }
    } else {
        let values: Vec<u64> = data.series[SERIES[res]].iter().copied().collect();
        let (max, name) = scale(&values, res);
        let share: Option<Vec<u64>> = (res == CPU && app.share).then(|| data.series[1].iter().copied().collect());
        ui.chart(Rect::sized(ui.left + GAP, ui.y + 58, ui.width() - 2 * GAP, 156), POINTS, &values, share.as_deref(), max, SURFACE);
        let below = Rect::sized(ui.left + GAP, ui.y + 219, ui.width() - 2 * GAP, 22);
        ui.text(below, MUTED, &format!("Vor {seconds} Sekunden"));
        ui.write(Font::Normal, below, MUTED, &format!("Bis {name}"), CENTER);
        ui.write(Font::Normal, below, MUTED, "Jetzt", RIGHT);
        ui.y += 249;
    }
    if rows > 0 {
        ui.line(ui.y);
        let width = (ui.width() - 2 * GAP) / across;
        for (i, (name, value)) in details.iter().enumerate() {
            let (x, y) = (ui.left + GAP + i as i32 % across * width, ui.y + 10 + i as i32 / across * 52);
            ui.text(Rect::sized(x, y, width - 8, 21), MUTED, name);
            ui.write(Font::Section, Rect::sized(x, y + 20, width - 8, 22), INK, value, LEFT);
        }
        ui.y += rows * 52 + 10;
    }
    let mut x = ui.link(ui.left + GAP, ui.y, Action::More, if app.more { "Weniger Details" } else { "Mehr Details" }) + 20;
    if res == CPU {
        x = ui.link(x, ui.y, Action::Share, if app.share { "Systemanteil ausblenden" } else { "Systemanteil zeigen" }) + 20;
    }
    ui.link(x, ui.y, Action::Copy, "Werte kopieren");
    ui.y = top + tall;

    ui.section("Am meisten beschäftigt");
    let mut busy: Vec<&Group> = data.groups.iter().collect();
    busy.sort_by(|a, b| (b.cpu, b.memory).cmp(&(a.cpu, a.memory)));
    busy.truncate(4);
    ui.card(&Rect::sized(ui.left, ui.y, ui.width(), ROW * busy.len() as i32));
    for (i, group) in busy.into_iter().enumerate() {
        let area = group_row(ui, group, ROW, i > 0);
        ui.text(Rect { left: ui.left + GAP + 36, right: ui.right - GAP - 2 * COLUMN, ..area }, INK, &group.name);
        for (at, text) in [(1, percent(group.cpu)), (0, bytes(group.memory))] {
            ui.write(Font::Normal, Rect { left: ui.right - GAP - (at + 1) * COLUMN, right: ui.right - GAP - at * COLUMN, ..area }, MUTED, &text, RIGHT);
        }
    }
}
/// So viele Kerne stehen höchstens in der Übersicht.
const FEW: usize = 8;
/// Höhe einer Reihe von Kernen dort und der Zeile zu allen
const CORE: i32 = 84;
const ALL: i32 = 52;
/// Kerne in Spalten, in höchstens zwei Reihen. Nur wenn es zu schmal wird, sind es mehr.
struct Grid {
    columns: i32,
    rows: i32,
    width: i32,
}
impl Grid {
    fn new(cores: usize, width: i32) -> Self {
        let count = cores.clamp(1, FEW) as i32;
        let columns = if count <= 4 { count } else { (count + 1) / 2 }.min((width + 16) / 112).max(1);
        Grid { columns, rows: (count + columns - 1) / columns, width }
    }
    /// Links und rechts einer Spalte. Die letzte endet genau am Rand.
    fn place(&self, left: i32, column: i32, gap: i32) -> Rect {
        let at = |column: i32| column * (self.width + gap) / self.columns;
        Rect::new(left + at(column), 0, left + at(column + 1) - gap, 0)
    }
}
/// Höchstens acht Kerne. Sind es mehr, die ersten aus `busiest`.
fn few_cores(ui: &mut Ui, app: &App, grid: &Grid, busiest: Vec<usize>) {
    let count = app.data.cores.len();
    let mut shown = if count > FEW { busiest } else { (0..count).collect() };
    shown.truncate(FEW);
    let height = if grid.rows == 1 { CORE + 53 } else { 53 };
    for (i, at) in shown.into_iter().enumerate() {
        let (column, row) = (i as i32 % grid.columns, i as i32 / grid.columns);
        let place = grid.place(ui.left + GAP, column, 16).moved(0, ui.y + 56 + row * CORE);
        core_chart(ui, app, at, Rect::sized(place.left, place.top + 22, place.width(), height), Rect { bottom: place.top + 21, ..place }, RIGHT);
    }
}
fn cores_switch(ui: &mut Ui, app: &App, right: i32, top: i32) {
    ui.segments(right, top, &[("Gesamt", Action::Cores(false), !app.options.cores), ("Je Kern", Action::Cores(true), app.options.cores)]);
}
/// Name, Kurve und Wert eines Kerns. Fast ausgelastet ist der Wert fett. Im Verlauf ist es der gewählte Zeitpunkt.
fn core_chart(ui: &mut Ui, app: &App, at: usize, chart: Rect, value: Rect, format: u32) {
    let core = &app.data.cores[at];
    let then = if app.page == HISTORY { app.data.past.at(app.moment) } else { None };
    let load = then.map_or(core.now(), |past| past.core(at));
    ui.text(Rect::sized(chart.left, chart.top - 22, chart.width(), 21), MUTED, &format!("Kern {}", at + 1));
    ui.write(if load > 900 { Font::Section } else { Font::Normal }, value, INK, &whole(load), format);
    if let Some(past) = then {
        ui.chart(chart, PAST, &app.data.past.line(|past| past.core(at).into()), None, 1000, SURFACE);
        ui.item(chart, Action::Moment);
        return marker(ui, app, past, chart, chart);
    }
    let [all, share] = [0, 1].map(|i| core.series[i].iter().copied().collect::<Vec<u64>>());
    ui.chart(chart, POINTS, &all, app.share.then_some(&share[..]), 1000, SURFACE);
}
/// Führt zu allen Kernen.
fn all_cores_row(ui: &mut Ui, count: usize) {
    let area = Rect::sized(ui.left, ui.y, ui.width(), ALL);
    ui.item(area, Action::AllCores);
    let lit = ui.hot(Action::AllCores) || ui.focused(Action::AllCores);
    if lit {
        ui.fill(Rect { left: area.left + 1, right: area.right - 1, ..area }, ELEVATED);
    }
    if ui.focused(Action::AllCores) {
        ui.round(&area.grown(-4), CONTROL_RADIUS, ELEVATED, CONTROL);
    }
    ui.line(area.top);
    ui.line(area.bottom - 1);
    ui.text(Rect { left: area.left + GAP, ..area }, INK, "Alle Kerne anzeigen");
    ui.write(Font::Normal, Rect { right: area.right - GAP - 26, ..area }, MUTED, &format!("{count}"), RIGHT);
    ui.onward(area.right - GAP - 18, area.top + (ALL - 16) / 2, if lit { ELEVATED } else { SURFACE });
    ui.y = area.bottom + 5;
}
/// Unteransicht: jeder Kern, auch bei sehr vielen
pub fn cores(ui: &mut Ui, app: &App) {
    let data = &app.data;
    title(ui, app, "Alle Kerne", true);
    ui.segments(ui.right, ui.y - HEAD + 20, &[("Nach Nummer", Action::ByLoad(false), !app.by_load), ("Nach Last", Action::ByLoad(true), app.by_load)]);
    let then = if app.page == HISTORY { data.past.at(app.moment) } else { None };
    let load = |at: usize| then.map_or(data.cores[at].now(), |past| past.core(at));
    if let Some(at) = (0..data.cores.len()).max_by_key(|&at| (load(at), core::cmp::Reverse(at))) {
        let (most, at) = (whole(load(at)), at + 1);
        ui.paragraph(&match then {
            None => format!("Zusammen {}. Am meisten zu tun hat gerade Kern {at} mit {most}.", whole(data.now.cpu)),
            Some(past) => format!("{}: zusammen {}. Am meisten zu tun hatte Kern {at} mit {most}.", ago(data, past), whole(past.values[past::CPU] as u32)),
        });
    }
    let width = ui.width() - 2 * GAP;
    // Volle Achterreihen lassen sich leichter abzählen.
    let columns = match (width + 12) / 76 {
        16.. => 16,
        8.. => 8,
        few => few.max(1),
    };
    let grid = Grid { columns, rows: (data.cores.len() as i32 + columns - 1) / columns, width };
    let area = Rect::sized(ui.left, ui.y, ui.width(), 12 + 117 * grid.rows + 42);
    ui.card(&area);
    let order = if app.by_load && then.is_some() { data.past.busiest(data.cores.len()) } else if app.by_load { data.busiest() } else { (0..data.cores.len()).collect() };
    for (i, at) in order.into_iter().enumerate() {
        let (column, row) = (i as i32 % columns, i as i32 / columns);
        let place = grid.place(ui.left + GAP, column, 12).moved(0, area.top + 13 + row * 117);
        let chart = Rect::sized(place.left, place.top + 22, place.width(), 57);
        core_chart(ui, app, at, chart, Rect::sized(place.left, chart.bottom + 3, place.width(), 21), LEFT);
    }
    let time = if then.is_some() { "15 Minuten".into() } else { format!("{} Sekunden", 60 * app.options.every() / 1000) };
    ui.text(Rect::sized(ui.left + GAP, area.bottom - 35, width, 22), MUTED, &format!("Jede Kurve: {time}, bis 100 %"));
    ui.y = area.bottom;
}
/// Anklickbare Zeile mit dem Symbol des Programms
fn group_row(ui: &mut Ui, group: &Group, height: i32, line: bool) -> Rect {
    let area = Rect::sized(ui.left, ui.y, ui.width(), height);
    let action = Action::Group(group.key);
    ui.item(area, action);
    if ui.hot(action) || ui.focused(action) {
        ui.round(&area.grown(-4), CONTROL_RADIUS, ELEVATED, if ui.focused(action) { CONTROL } else { ELEVATED });
    }
    if line {
        ui.line(area.top);
    }
    let size = if height > ROW { 32 } else { 24 };
    ui.icon(group.icon, ui.left + GAP, area.top + (height - size) / 2, size);
    ui.y += height;
    area
}

pub const SORTS: [&str; 5] = ["App", "CPU", "Speicher", "Datenträger", "Netzwerk"];
/// Kopf der Liste, ein Klick auf eine Spalte ordnet danach. Zurück kommt, wie viele Spalten hinpassen.
pub fn sorts(ui: &mut Ui, app: &App, first: &str) -> i32 {
    let shown = if ui.width() < 560 { 3 } else { 5 };
    let place = |right: i32, i: i32| right - GAP - (shown - 1 - i) * COLUMN;
    for i in 0..shown {
        let right = place(ui.right, i);
        let text = if i == 0 { first } else { SORTS[i as usize] };
        let area = if i == 0 { Rect::sized(ui.left + GAP, ui.y, ui.measure(Font::Normal, first).max(58) + 2, 28) } else {
            let width = ui.measure(Font::Normal, text) + 2;
            Rect::new(right - width, ui.y, right, ui.y + 28)
        };
        let action = Action::Sort(i as usize);
        ui.item(area, action);
        let chosen = app.sort == i as usize;
        ui.write(Font::Normal, area, if chosen || ui.hot(action) || ui.focused(action) { INK } else { MUTED }, text, if i == 0 { LEFT } else { RIGHT });
        if chosen {
            ui.fill(Rect::new(area.left, area.bottom - 3, if i == 0 { area.left + ui.measure(Font::Normal, text) } else { area.right }, area.bottom - 1), ACCENT);
        }
    }
    ui.y += 34;
    shown
}
pub fn apps(ui: &mut Ui, app: &App) {
    title(ui, app, "Apps", app.narrow);
    let start = ui.buttons(ui.right, ui.y - HEAD + 21, &[("Programm starten", Action::Run, false)]);
    let wide = if app.narrow { 0 } else { 200.min(start - ui.left - 100) };
    if wide > 90 {
        ui.field = Some(Rect::sized(start - 8 - wide, ui.y - HEAD + 21, wide, 32));
    }
    let shown = sorts(ui, app, SORTS[0]);
    let place = |right: i32, i: i32| right - GAP - (shown - 1 - i) * COLUMN;
    let wanted = app.filter.to_lowercase();
    let mut all: Vec<&Group> = app.data.groups.iter().filter(|group| wanted.is_empty() || group.name.to_lowercase().contains(&wanted)
        || group.members.iter().any(|&id| format!("{id}") == wanted || app.data.process(id).is_some_and(|process| process.name.to_lowercase().contains(&wanted)))).collect();
    all.sort_by_key(|group| group.name.to_lowercase());
    match app.sort {
        1 => all.sort_by_key(|group| core::cmp::Reverse(group.cpu)),
        2 => all.sort_by_key(|group| core::cmp::Reverse(group.memory)),
        3 => all.sort_by_key(|group| core::cmp::Reverse(group.disk)),
        4 => all.sort_by_key(|group| core::cmp::Reverse(group.net)),
        _ => {}
    }
    if all.is_empty() {
        empty(ui, "Keine App gefunden.");
    }
    for (kind, name) in [(Kind::App, "Mit Fenster"), (Kind::Background, "Im Hintergrund"), (Kind::System, "System")] {
        let part: Vec<&Group> = all.iter().copied().filter(|group| group.kind == kind).collect();
        if part.is_empty() {
            continue;
        }
        ui.y -= 14;
        ui.section(name);
        ui.card(&Rect::sized(ui.left, ui.y, ui.width(), TALL * part.len() as i32));
        for (i, group) in part.into_iter().enumerate() {
            let area = group_row(ui, group, TALL, i > 0);
            let state = match group {
                Group { hung: true, .. } => "Reagiert nicht".into(),
                Group { paused: true, .. } => "Angehalten".into(),
                Group { key, .. } if *key == key_of_system() => "Der Kernel mit Schreibtisch und Treibern".into(),
                Group { members, .. } if members.len() > 1 => format!("{} Prozesse", members.len()),
                Group { members, .. } => app.data.process(members[0]).map_or(String::new(), |process| process.name.clone()),
            };
            ui.label(&area, ui.left + GAP + 44, place(ui.right, 0) - 8, &group.name, if group.hung { "" } else { &state });
            if group.hung {
                let x = ui.left + GAP + 44 + ui.measure(Font::Normal, &group.name) + 12;
                tag(ui, x, area.top + 18, &state);
            }
            for (i, text) in [percent(group.cpu), bytes(group.memory), rate(group.disk), rate(group.net)].iter().enumerate().take(shown as usize - 1) {
                let right = place(ui.right, i as i32 + 1);
                ui.write(Font::Normal, Rect { left: right - COLUMN, right, ..area }, if app.sort == i + 1 { INK } else { MUTED }, text, RIGHT);
            }
        }
        ui.y += 10;
    }
}
pub fn key_of_system() -> u64 {
    common::key("NyuOS")
}
fn tag(ui: &Ui, x: i32, y: i32, text: &str) {
    let area = Rect::sized(x, y, ui.measure(Font::Normal, text) + 16, 24);
    ui.round(&area, 6, WARNING_BACK, WARNING_BACK);
    ui.write(Font::Normal, area, WARNING, text, CENTER);
}
pub fn empty(ui: &mut Ui, text: &str) {
    let lines = ui.wrapped(text, ui.width() - 2 * GAP);
    let area = Rect::sized(ui.left, ui.y, ui.width(), 51 + 21 * lines.len() as i32);
    ui.card(&area);
    for (i, line) in lines.iter().enumerate() {
        ui.write(Font::Normal, Rect::sized(area.left + GAP, area.top + 25 + 21 * i as i32, area.width() - 2 * GAP, 21), MUTED, line, CENTER);
    }
    ui.y = area.bottom;
}
/// Zeilen „Name, Wert“ in einer Karte
fn facts(ui: &mut Ui, all: &[(&str, String)]) {
    ui.card(&Rect::sized(ui.left, ui.y, ui.width(), ROW * all.len() as i32));
    for (i, (name, value)) in all.iter().enumerate() {
        if i > 0 {
            ui.line(ui.y);
        }
        let area = Rect::new(ui.left + GAP, ui.y, ui.right - GAP, ui.y + ROW);
        ui.text(Rect { right: area.left + 160, ..area }, INK, name);
        ui.write(Font::Normal, Rect { left: area.left + 170, ..area }, MUTED, value, RIGHT);
        ui.y += ROW;
    }
}
/// Eine App für sich
pub fn group(ui: &mut Ui, app: &App, key: u64) {
    let Some(group) = app.data.group(key) else {
        title(ui, app, "Beendet", true);
        return empty(ui, "Dieses Programm läuft nicht mehr.");
    };
    title(ui, app, &group.name, true);
    let own = group.members.contains(&app.own);
    if group.hung {
        ui.paragraph("Reagiert gerade nicht. Warte kurz oder starte das Programm neu.");
    } else if key == key_of_system() {
        ui.paragraph("Der Kernel von NyuOS mit Schreibtisch und Treibern. Ohne ihn läuft nichts, deshalb lässt er sich nicht beenden.");
    } else if group.kind == Kind::System {
        ui.paragraph("Gehört zu NyuOS und lässt sich hier nicht beenden.");
    } else if !group.ours {
        ui.paragraph("Gehört einem anderen Benutzer oder läuft mit Administratorrechten. Beenden kannst du es nur als Administrator.");
    }
    facts(ui, &[("CPU", percent(group.cpu)), ("Arbeitsspeicher", bytes(group.memory)), ("Datenträger", rate(group.disk)), ("Netzwerk", rate(group.net)),
        ("Prozesse", format!("{}", group.members.len())), ("Datei", if group.path.is_empty() { "–".into() } else { group.path.clone() })]);
    ui.y += 14;
    let mut all = Vec::new();
    if app.pro && key != key_of_system() {
        all.push(("Im Prozessbaum", Action::Process(group.members[0]), false));
    }
    if !group.ours && group.kind != Kind::System {
        all.push(("Als Administrator öffnen", Action::Elevate, false));
    }
    if group.ours && group.kind != Kind::System {
        if !own {
            all.push(("Neu starten", Action::Restart, false));
        }
        all.push(("Beenden", Action::End, true));
    }
    ui.buttons(ui.right, ui.y, &all);
    ui.y += 32;
}

/// Wann das war
fn ago(data: &Data, past: &Past) -> String {
    match data.past.seconds_ago(past) {
        0 => "Jetzt".into(),
        seconds @ 1..60 => format!("Vor {seconds} Sekunden"),
        60..120 => "Vor einer Minute".into(),
        seconds => format!("Vor {} Minuten", seconds / 60),
    }
}
/// Ein Wert zu einem Zeitpunkt, als Zahl für die Kurve
fn number(past: &Past, res: usize) -> u64 {
    let values = &past.values;
    match res {
        CPU => values[past::CPU],
        MEMORY => values[past::MEMORY],
        CARD => values[past::CARD],
        DISK => values[past::READ] + values[past::WRITTEN],
        _ => values[past::RECEIVED] + values[past::SENT],
    }
}
fn written(value: u64, res: usize) -> String {
    match res {
        CPU | CARD => whole(value as u32),
        MEMORY => bytes(value),
        _ => rate(value),
    }
}
/// Kurve eines Werts über 15 Minuten. Zurück kommt, wo sie oben endet.
fn past_chart(ui: &Ui, data: &Data, res: usize, area: Rect, back: u32) -> u64 {
    let line = data.past.line(|past| number(past, res));
    let most = match res {
        CPU | CARD => 1000,
        MEMORY => data.now.memory[1],
        _ => limit(&line, 0),
    };
    ui.chart(area, PAST, &line, None, most, back);
    most
}
/// Senkrechter Strich beim gewählten Zeitpunkt der Kurve in `chart`
fn marker(ui: &Ui, app: &App, past: &Past, chart: Rect, area: Rect) {
    let x = chart.left + (PAST - 1).saturating_sub(app.data.past.back(past)) as i32 * (chart.width() - 1) / (PAST as i32 - 1);
    ui.fill(Rect { left: x, right: x + 1, ..area }, INK);
}
/// Die Programme mit dem größten Anteil an diesem Wert
fn causes(ui: &mut Ui, app: &App, past: &Past, res: usize, unit: &str) {
    let (title, none, which) = match res {
        MEMORY => ("Wer hat ihn belegt?", "Kein Programm hat nennenswert Speicher belegt.", 1),
        DISK => ("Wer hat gelesen und geschrieben?", "Kein Programm hat etwas gelesen oder geschrieben.", 2),
        CARD => ("Wer hat gezeichnet?", "", 0),
        CPU => ("Das lief da gerade", "Kein Programm hat nennenswert gerechnet.", 0),
        _ => ("Wer hat empfangen und gesendet?", "Kein Programm hat etwas empfangen oder gesendet.", 3),
    };
    ui.section(title);
    // Ihre Aufträge bekommt die Karte nur vom Schreibtisch. Was auf Datenträger und Netz kein Programm war, war der Kernel, etwa beim Laden von Programmen.
    let system = [(key_of_system(), number(past, res))];
    let kernel = res == CARD || which >= 2 && past.top[which].is_empty() && system[0].1 > 0;
    let all = if kernel { &system[..] } else { &past.top[which][..] };
    if all.is_empty() {
        return empty(ui, none);
    }
    ui.card(&Rect::sized(ui.left, ui.y, ui.width(), ROW * all.len() as i32));
    for (i, &(key, value)) in all.iter().enumerate() {
        if i > 0 {
            ui.line(ui.y);
        }
        ui.icon(app.data.icon(key), ui.left + GAP, ui.y + 10, 24);
        let area = Rect::new(ui.left + GAP + 36, ui.y, ui.right - GAP, ui.y + ROW);
        ui.text(Rect { right: area.right - COLUMN, ..area }, INK, app.data.name(key));
        ui.write(Font::Normal, area, MUTED, &(written(value, res) + unit), RIGHT);
        ui.y += ROW;
    }
    if res == CARD {
        ui.y += 10;
        ui.paragraph("NyuOS setzt das Bild für alle Programme zusammen. Welcher Teil davon zu welchem gehört, misst die Grafikkarte nicht.");
    }
}
const WAITING: &str = "In ein paar Sekunden steht hier der erste Wert. Aufgezeichnet wird, solange der Systemmonitor offen ist.";
/// Höhe einer Zeile mit einer Kurve
const VALUE: i32 = 66;
/// Alle Werte untereinander auf derselben Zeitachse. In den Kurven wählt die Maus den Zeitpunkt, links und rechts davon
/// öffnet sie den Wert groß.
pub fn history(ui: &mut Ui, app: &App) {
    if let Some(res) = app.measure {
        return measure(ui, app, res);
    }
    title(ui, app, "Verlauf", app.narrow);
    ui.buttons(ui.right, ui.y - HEAD + 21, &[("Jetzt", Action::Now, false)]);
    let data = &app.data;
    let Some(chosen) = data.past.at(app.moment) else { return empty(ui, WAITING) };
    let head = Rect::sized(ui.left, ui.y - 4, ui.width(), 24);
    ui.write(Font::Section, head, INK, &ago(data, chosen), LEFT);
    ui.write(Font::Normal, head, MUTED, "Letzte 15 Minuten", RIGHT);
    ui.y += 26;
    let all = resources(data);
    let card = Rect::sized(ui.left, ui.y, ui.width(), VALUE * all.len() as i32);
    ui.card(&card);
    let curves = Rect { left: card.left + GAP + 166, right: card.right - GAP - 112, ..card };
    ui.item(curves, Action::Moment);
    for (i, res) in all.into_iter().enumerate() {
        let area = Rect::sized(card.left, card.top + VALUE * i as i32, card.width(), VALUE);
        let action = Action::Measure(res);
        ui.item(area, action);
        let lit = ui.hot(action) || ui.focused(action);
        if lit {
            ui.round(&area.grown(-4), CONTROL_RADIUS, ELEVATED, if ui.focused(action) { CONTROL } else { ELEVATED });
        }
        if i > 0 {
            ui.line(area.top);
        }
        let text = Rect { left: area.left + GAP, right: curves.left - 6, ..area };
        ui.write(Font::Section, Rect { top: area.top + 13, bottom: area.top + 35, ..text }, INK, RES[res], LEFT);
        let about = match res {
            MEMORY => format!("von {}", bytes(data.now.memory[1])),
            DISK => "lesen und schreiben".into(),
            CPU | CARD => about(data, res),
            _ => "empfangen und senden".into(),
        };
        ui.text(Rect { top: area.top + 33, bottom: area.top + 53, ..text }, MUTED, &about);
        past_chart(ui, data, res, Rect { top: area.top + 13, bottom: area.top + 53, ..curves }, if lit { ELEVATED } else { SURFACE });
        ui.write(Font::Section, Rect { left: curves.right + 8, right: area.right - GAP, ..area }, INK, &written(number(chosen, res), res), RIGHT);
    }
    marker(ui, app, chosen, curves, card);
    ui.y = card.bottom;
    causes(ui, app, chosen, CPU, " CPU");
}
/// Ein Wert groß
fn measure(ui: &mut Ui, app: &App, res: usize) {
    let data = &app.data;
    title(ui, app, RES[res], true);
    let count = data.cores.len();
    if res == CPU && count > 1 {
        cores_switch(ui, app, ui.right, ui.y - HEAD + 20);
    }
    let Some(chosen) = data.past.at(app.moment) else { return empty(ui, WAITING) };
    let each = res == CPU && app.options.cores && count > 1;
    let grid = Grid::new(count, ui.width() - 2 * GAP);
    let facts: Vec<String> = match res {
        CPU => Vec::from([format!("Davon das System {}", whole(chosen.values[past::KERNEL] as u32))]),
        MEMORY => Vec::from([format!("{} % von {} belegt", number(chosen, res) * 100 / data.now.memory[1].max(1), bytes(data.now.memory[1]))]),
        CARD => Vec::from([format!("Grafikspeicher {}", bytes(chosen.values[past::CARD_MEMORY]))]),
        DISK => Vec::from([format!("Gelesen {}", rate(chosen.values[past::READ])), format!("Geschrieben {}", rate(chosen.values[past::WRITTEN])),
            format!("{} aktiv", whole(chosen.values[past::DISK_BUSY] as u32))]),
        _ => Vec::from([format!("Empfangen {}", rate(chosen.values[past::RECEIVED])), format!("Gesendet {}", rate(chosen.values[past::SENT]))]),
    };
    let height = if each { 246 + (grid.rows - 2).max(0) * CORE + if count > FEW { ALL } else { 0 } } else { 274 };
    let card = Rect::sized(ui.left, ui.y, ui.width(), height);
    ui.card(&card);
    let inner = Rect { left: card.left + GAP, right: card.right - GAP, ..card };
    let head = Rect { top: card.top + 16, bottom: card.top + 40, ..inner };
    ui.write(Font::Section, head, INK, &ago(data, chosen), LEFT);
    ui.write(Font::Section, head, INK, &written(number(chosen, res), res), RIGHT);
    if each {
        few_cores(ui, app, &grid, data.past.busiest(count));
        ui.y += 219 + (grid.rows - 2).max(0) * CORE;
        ui.text(Rect::sized(inner.left, ui.y, inner.width(), 22), MUTED, "Jede Kurve: 15 Minuten, bis 100 %");
        ui.y += 27;
        if count > FEW {
            all_cores_row(ui, count);
        }
    } else {
        let chart = Rect::sized(inner.left, card.top + 56, inner.width(), 150);
        ui.item(chart, Action::Moment);
        let most = past_chart(ui, data, res, chart, SURFACE);
        marker(ui, app, chosen, chart, chart);
        let below = Rect::sized(inner.left, chart.bottom + 5, inner.width(), 22);
        ui.text(below, MUTED, "Vor 15 Minuten");
        if res >= DISK {
            ui.write(Font::Normal, below, MUTED, &format!("Bis {}", if most < 1 << 20 { rate(most) } else { format!("{} MB/s", most >> 20) }), CENTER);
        }
        ui.write(Font::Normal, below, MUTED, "Jetzt", RIGHT);
        let mut x = inner.left;
        for fact in facts {
            ui.text(Rect::new(x, card.bottom - 36, inner.right, card.bottom - 12), MUTED, &fact);
            x += ui.measure(Font::Normal, &fact) + 20;
        }
    }
    ui.y = card.bottom;
    causes(ui, app, chosen, res, "");
}

pub fn start(ui: &mut Ui, app: &App) {
    title(ui, app, "Autostart", app.narrow);
    ui.paragraph("Diese Programme starten zusammen mit dem PC.");
    if app.start.is_empty() {
        return empty(ui, "Kein Programm startet mit.");
    }
    ui.card(&Rect::sized(ui.left, ui.y, ui.width(), TALL * app.start.len() as i32));
    for (i, entry) in app.start.iter().enumerate() {
        if i > 0 {
            ui.line(ui.y);
        }
        let area = Rect::sized(ui.left, ui.y, ui.width(), TALL);
        let icon = app.start_icons.get(i).copied().unwrap_or(0);
        if icon != 0 {
            ui.icon(icon, ui.left + GAP, area.top + 14, 32);
        }
        let about = if entry.everyone { format!("Für alle Benutzer: {}", entry.path()) } else { entry.path().into() };
        ui.label(&area, ui.left + GAP + 44, ui.right - GAP - 60, &entry.name, &about);
        ui.switch(area, Action::Start(i), entry.on);
        ui.y += TALL;
    }
}

pub fn files(ui: &mut Ui, app: &App) {
    title(ui, app, "Blockierte Dateien", app.narrow);
    ui.paragraph("Eine Datei lässt sich nicht löschen oder verschieben? Dann hat ein Programm sie noch offen. Wähle sie aus oder zieh sie hierher, dann siehst du, welches.");
    let area = Rect::sized(ui.left, ui.y, ui.width(), TALL);
    ui.card(&area);
    let left = ui.buttons(ui.right - GAP, area.top + 14, &[("Datei auswählen", Action::Pick, false)]);
    let (name, below) = match app.file.rsplit_once('\\') {
        Some((folder, name)) => (name, folder),
        None => ("Keine Datei ausgewählt", ""),
    };
    ui.label(&area, ui.left + GAP, left - 12, name, below);
    ui.y = area.bottom;
    if app.file.is_empty() {
        return;
    }
    ui.section("Wer benutzt sie?");
    let users: Vec<&Process> = app.users.iter().filter_map(|&id| app.data.process(id)).collect();
    if users.is_empty() {
        return empty(ui, "Kein Programm hat diese Datei offen. Du kannst sie löschen, verschieben oder umbenennen.");
    }
    ui.card(&Rect::sized(ui.left, ui.y, ui.width(), TALL * users.len() as i32));
    for (i, process) in users.into_iter().enumerate() {
        if i > 0 {
            ui.line(ui.y);
        }
        let area = Rect::sized(ui.left, ui.y, ui.width(), TALL);
        let group = app.data.group(process.group);
        ui.icon(group.map_or(0, |group| group.icon), ui.left + GAP, area.top + 14, 32);
        let mut all = Vec::from([("Ansehen", Action::Group(process.group), false)]);
        if process.ours && group.is_some_and(|group| group.kind != Kind::System) {
            all.push(("Beenden", Action::EndUser(process.id), true));
        }
        let left = ui.buttons(ui.right - GAP, area.top + 14, &all);
        ui.label(&area, ui.left + GAP + 44, left - 12, group.map_or(&process.name, |group| &group.name), &format!("{}, PID {}", process.name, process.id));
        ui.y += TALL;
    }
}

/// Spalten der Prozessliste, die Zahl ist die Breite. Bei einer negativen steht der Text links.
pub const COLUMNS: [(&str, i32); 10] = [("PID", 64), ("Status", -124), ("CPU", 70), ("Speicher", 86), ("Datenträger", 96), ("Netzwerk", 92), ("Threads", 74),
    ("Handles", 76), ("Benutzer", -120), ("Priorität", -154)];
pub const PRIORITIES: [(&str, i32, u32); 6] = [("Echtzeit", 24, 0x100), ("Hoch", 13, 0x80), ("Höher als normal", 10, 0x8000), ("Normal", 8, 0x20),
    ("Niedriger als normal", 6, 0x4000), ("Niedrig", 4, 0x40)];
fn priority(base: i32) -> &'static str {
    PRIORITIES.iter().find(|one| base >= one.1).map_or("Niedrig", |one| one.0)
}
fn state(process: &Process) -> &'static str {
    if process.hung { "Reagiert nicht" } else if process.paused { "Angehalten" } else { "Läuft" }
}
fn cell(process: &Process, column: usize) -> String {
    match column {
        0 => format!("{}", process.id),
        1 => state(process).into(),
        2 => percent(process.cpu),
        3 => bytes(process.memory),
        4 => rate(process.disk),
        5 => rate(process.net),
        6 => format!("{}", process.threads.len()),
        7 => format!("{}", process.handles),
        8 => process.user.clone(),
        _ => priority(process.base).into(),
    }
}
/// Reihenfolge in der Liste, mit Tiefe und ob darunter noch etwas hängt
pub fn rows(app: &App) -> Vec<(&Process, i32, bool)> {
    let all = &app.data.processes;
    let wanted = app.filter.to_lowercase();
    if app.tree && wanted.is_empty() {
        let mut out = Vec::new();
        // Ein Elternprozess fängt vor seinen Kindern an, sonst trägt ein anderer inzwischen seine Nummer.
        let parent = |process: &Process| all.iter().find(|other| other.id == process.parent && other.id != process.id && other.started <= process.started).map(|other| other.id);
        let mut open: Vec<(&Process, i32)> = all.iter().rev().filter(|process| parent(process).is_none()).map(|process| (process, 0)).collect();
        while let Some((process, depth)) = open.pop() {
            let below: Vec<_> = all.iter().rev().filter(|other| parent(other) == Some(process.id)).map(|other| (other, depth + 1)).collect();
            out.push((process, depth, !below.is_empty()));
            if !app.folded.contains(&process.id) {
                open.extend(below);
            }
        }
        return out;
    }
    let mut found: Vec<&Process> = all.iter().filter(|process| wanted.is_empty() || format!("{} {} {}", process.name, process.id, process.user).to_lowercase().contains(&wanted)).collect();
    let by = |value: fn(&Process) -> u64| move |process: &&Process| core::cmp::Reverse(value(process));
    match app.column {
        None => found.sort_by_key(|process| process.name.to_lowercase()),
        Some(0) => found.sort_by_key(|process| process.id),
        Some(1) => found.sort_by_key(|process| state(process)),
        Some(2) => found.sort_by_key(by(|process| process.cpu.into())),
        Some(3) => found.sort_by_key(by(|process| process.memory)),
        Some(4) => found.sort_by_key(by(|process| process.disk)),
        Some(5) => found.sort_by_key(by(|process| process.net)),
        Some(6) => found.sort_by_key(by(|process| process.threads.len() as u64)),
        Some(7) => found.sort_by_key(by(|process| process.handles.into())),
        Some(8) => found.sort_by_key(|process| process.user.to_lowercase()),
        Some(_) => found.sort_by_key(by(|process| process.base as u64)),
    }
    found.into_iter().map(|process| (process, 0, false)).collect()
}
pub const LINE: i32 = 30;
const DETAILS: i32 = 210;
pub fn processes(ui: &mut Ui, app: &App) {
    title(ui, app, "Prozesse", app.narrow || app.came.is_some());
    let top = ui.y - HEAD + 21;
    let mut left = ui.segments(ui.right, top - 1, &[("Baum", Action::Tree(true), app.tree), ("Liste", Action::Tree(false), !app.tree)]) - 8;
    left = ui.buttons(left, top, &[("Spalten", Action::Columns, false)]) - 8;
    let wide = 200.min(left - ui.left - 130);
    if wide > 90 && !app.narrow {
        ui.field = Some(Rect::sized(left - wide, top, wide, 32));
    }
    let bottom = (ui.client.bottom - EDGE - DETAILS - 14).max(ui.y + 5 * LINE);
    let card = Rect::new(ui.left, ui.y, ui.right, bottom);
    ui.card(&card);
    // Was nicht hinpasst, fällt hinten weg.
    let mut room = ui.width() - 220;
    let columns: Vec<usize> = (0..COLUMNS.len()).filter(|&i| app.columns & 1 << i != 0).filter(|&i| {
        room -= COLUMNS[i].1.abs();
        room >= 0
    }).collect();
    let wide: i32 = columns.iter().map(|&i| COLUMNS[i].1.abs()).sum();
    let place = |area: &Rect, at: usize| {
        let before: i32 = columns[..at].iter().map(|&i| COLUMNS[i].1.abs()).sum();
        let left = card.right - GAP - wide + before;
        Rect { left: left + if COLUMNS[columns[at]].1 < 0 { 22 } else { 8 }, right: left + COLUMNS[columns[at]].1.abs(), ..*area }
    };
    let head = Rect::sized(card.left, card.top, card.width(), 34);
    let mut header = |area: Rect, action: Action, text: &str, on: bool, format: u32| {
        ui.item(area, action);
        ui.write(Font::Normal, area, if on || ui.hot(action) || ui.focused(action) { INK } else { MUTED }, text, format);
    };
    header(Rect { left: head.left + GAP, right: head.left + GAP + 60, ..head }, Action::Column(usize::MAX), "Name", !app.tree && app.column.is_none(), LEFT);
    for (at, &i) in columns.iter().enumerate() {
        header(place(&head, at), Action::Column(i), COLUMNS[i].0, !app.tree && app.column == Some(i), if COLUMNS[i].1 < 0 { LEFT } else { RIGHT });
    }
    ui.line(head.bottom - 1);
    let body = Rect::new(card.left + 1, head.bottom, card.right - 1, card.bottom - 4);
    let all = rows(app);
    ui.table = Some((body, LINE * all.len() as i32));
    ui.clip(Some(body));
    for (i, (process, depth, below)) in all.iter().enumerate() {
        let area = Rect::sized(card.left + 4, body.top + LINE * i as i32 - app.table_scroll, card.width() - 8, LINE);
        if area.bottom <= body.top || area.top >= body.bottom {
            continue;
        }
        let action = Action::Select(process.id);
        let x = card.left + GAP + if app.tree { depth.min(&8) * 18 } else { 0 };
        if *below {
            ui.item(Rect::sized(x - 4, area.top + 4, 22, 22), Action::Fold(process.id));
        }
        ui.item(area, action);
        let chosen = app.selected == process.id;
        if chosen || ui.hot(action) || ui.focused(action) {
            ui.round(&area, 6, if chosen { ELEVATED } else { CANVAS }, if ui.focused(action) { CONTROL } else if chosen { ELEVATED } else { CANVAS });
        }
        let text = x + if app.tree { 20 } else { 0 };
        if *below {
            ui.text(Rect { left: x, right: x + 18, ..area }, MUTED, if app.folded.contains(&process.id) { "+" } else { "−" });
        }
        ui.icon(app.data.icon(process.group), text, area.top + 6, 18);
        ui.text(Rect { left: text + 26, right: card.right - GAP - wide, ..area }, INK, &process.name);
        for (at, &i) in columns.iter().enumerate() {
            let ink = if i == 1 && process.hung { WARNING } else { MUTED };
            ui.write(Font::Normal, place(&area, at), ink, &cell(process, i), if COLUMNS[i].1 < 0 { LEFT } else { RIGHT });
        }
    }
    ui.clip(None);
    ui.y = bottom + 14;
    detail(ui, app);
}
fn detail(ui: &mut Ui, app: &App) {
    let card = Rect::sized(ui.left, ui.y, ui.width(), DETAILS);
    ui.card(&card);
    ui.y = card.bottom;
    let Some(process) = app.data.process(app.selected) else {
        return ui.write(Font::Normal, card, MUTED, "Wähle einen Prozess aus.", CENTER);
    };
    let system = app.data.group(process.group).is_none_or(|group| group.kind == Kind::System);
    let mut all = Vec::new();
    if process.ours && !system {
        if process.id != app.own {
            all.push((if process.paused { "Fortsetzen" } else { "Anhalten" }, Action::Pause, false));
        }
        all.push(("Priorität", Action::Priority, false));
        if app.data.processes.iter().any(|other| other.parent == process.id && other.started >= process.started) {
            all.push(("Mit Unterprozessen beenden", Action::EndTree, true));
        }
        all.push(("Beenden", Action::EndProcess, true));
    }
    // Die Knöpfe stehen unten, dann bleibt oben Platz für lange Namen.
    ui.buttons(card.right - GAP, card.bottom - 46, &all);
    ui.icon(app.data.icon(process.group), card.left + GAP, card.top + 12, 24);
    ui.write(Font::Section, Rect::sized(card.left + GAP + 34, card.top + 10, 260, 28), INK, &process.name, LEFT);
    ui.segments(card.right - GAP, card.top + 8, &[("Allgemein", Action::Tab(false), !app.threads), ("Threads", Action::Tab(true), app.threads)]);
    let mut y = card.top + 50;
    let mut row = |name: &str, value: &str| {
        ui.text(Rect::sized(card.left + GAP, y, 120, 24), MUTED, name);
        ui.text(Rect::new(card.left + GAP + 128, y, card.right - GAP, y + 24), INK, value);
        y += 25;
    };
    if app.threads {
        for thread in process.threads.iter().take(4) {
            row(&format!("Thread {}", thread.id), &format!("{}, Priorität {}, {} CPU-Zeit", thread.state, thread.priority, seconds(thread.time)));
        }
        if process.threads.len() > 4 && all.is_empty() {
            row("", &format!("und {} weitere", process.threads.len() - 4));
        }
        return;
    }
    let parent = app.data.process(process.parent).filter(|parent| parent.started <= process.started);
    row("Datei", if process.path.is_empty() { "–" } else { &process.path });
    row("Befehlszeile", if process.command.is_empty() { "–" } else { &process.command });
    row("Gestartet von", &parent.map_or("Das läuft nicht mehr".into(), |parent| if process.id == nt::system::SYSTEM_PROCESS { "Beim Hochfahren".into() } else { format!("{}, PID {}", parent.name, parent.id) }));
    row("CPU-Zeit", &format!("{}, Priorität {}", seconds(process.time), priority(process.base)));
}
/// Verbrauchte Zeit, eingegeben in 100 ns
fn seconds(time: u64) -> String {
    match time / 10_000_000 {
        all @ 60.. => duration(all),
        all => format!("{all},{} s", time / 1_000_000 % 10),
    }
}

pub fn network(ui: &mut Ui, app: &App) {
    title(ui, app, "Netzwerk", app.narrow);
    if !app.narrow {
        ui.field = Some(Rect::sized(ui.right - 220, ui.y - HEAD + 21, 220, 32));
    }
    let wanted = app.filter.to_lowercase();
    let name = |id: u32| app.data.process(id).map_or("–".into(), |process| process.name.clone());
    for (listening, title, none) in [(false, "Verbindungen", "Gerade ist nichts verbunden."), (true, "Wer belegt welchen Port?", "Kein Programm nimmt Verbindungen an.")] {
        let part: Vec<&connections::Connection> = app.connections.iter().filter(|one| one.listens() == listening)
            .filter(|one| wanted.is_empty() || format!("{} {} {} {}", name(one.process), one.process, one.peer, one.port).to_lowercase().contains(&wanted)).collect();
        ui.y -= if listening { 0 } else { 22 };
        ui.section(title);
        if part.is_empty() {
            empty(ui, if wanted.is_empty() { none } else { "Nichts gefunden." });
            continue;
        }
        let card = Rect::sized(ui.left, ui.y, ui.width(), 34 + ROW * part.len() as i32);
        ui.card(&card);
        let (first, second) = (ui.left + ui.width() * 2 / 5, ui.right - GAP - 170);
        let head = Rect::sized(ui.left, ui.y, ui.width(), 34);
        ui.text(Rect { left: ui.left + GAP, ..head }, MUTED, "Programm");
        ui.text(Rect { left: first, ..head }, MUTED, if listening { "Port" } else { "Ziel" });
        ui.text(Rect { left: second, ..head }, MUTED, "Status");
        ui.y += 34;
        for one in part {
            let area = Rect::sized(ui.left, ui.y, ui.width(), ROW);
            let action = Action::Process(one.process);
            ui.line(area.top);
            if app.data.process(one.process).is_some() && !ui.items.iter().any(|item| item.1 == action && item.0 == area) {
                ui.item(Rect { right: first - 8, ..area }, action);
            }
            ui.icon(app.data.process(one.process).map_or(0, |process| app.data.icon(process.group)), ui.left + GAP, area.top + 10, 24);
            ui.text(Rect { left: ui.left + GAP + 34, right: first - 8, ..area }, INK, &name(one.process));
            ui.text(Rect { left: first, right: second - 8, ..area }, INK, &if listening { format!("{} ({})", one.port, one.kind()) } else { one.peer.clone() });
            ui.text(Rect { left: second, right: ui.right - GAP, ..area }, MUTED, one.state());
            ui.y += ROW;
        }
    }
}

pub fn options(ui: &mut Ui, app: &App) {
    title(ui, app, "Optionen", app.narrow);
    let options = &app.options;
    let start = Rect::sized(ui.left, ui.y, ui.width(), TALL);
    ui.card(&Rect { bottom: start.bottom + TALL, ..start });
    let left = ui.buttons(ui.right - GAP, start.top + 14, &[(PAGES[options.home].0, Action::Home, false)]);
    ui.label(&start, ui.left + GAP, left - 12, "Startseite", "Damit öffnet sich der Systemmonitor");
    ui.line(start.bottom);
    let speed = start.moved(0, TALL);
    let all: Vec<_> = SPEEDS.iter().enumerate().map(|(i, one)| (one.0, Action::Speed(i), options.speed == i)).collect();
    let left = ui.segments(ui.right - GAP, speed.top + 13, &all);
    ui.label(&speed, ui.left + GAP, left - 12, "Werte aktualisieren", "Öfter ist genauer, kostet aber etwas Leistung");
    ui.y = speed.bottom;
    let opens = client::shortcuts::text(nt::shortcut::Act::Monitor);
    let hides = opens.as_ref().map_or_else(|| "Verschwindet dann auch aus der Taskleiste. Das Startmenü holt es zurück".into(), |keys| format!("Verschwindet dann auch aus der Taskleiste. {keys} holt es zurück"));
    for (section, i, name, about, on) in [
        ("Übersicht", 0, "Hinweise zeigen", "Sagt oben in der Übersicht, was gerade bremst oder auffällt", options.tips),
        ("Fenster", 1, "Beim Verkleinern verstecken", &*hides, options.hide),
        ("Beenden", 2, "Vor dem Beenden immer fragen", "Sonst wird nur bei Programmen mit Fenster gefragt", options.ask)] {
        ui.section(section);
        let area = Rect::sized(ui.left, ui.y, ui.width(), TALL);
        ui.card(&area);
        ui.label(&area, ui.left + GAP, ui.right - GAP - 60, name, about);
        ui.switch(area, Action::Option(i), on);
        ui.y = area.bottom;
    }
    ui.section("Tasten");
    facts(ui, &[("Öffnen", opens.unwrap_or_else(|| "Kein Kürzel".into())), ("Suchen", client::shortcuts::text(nt::shortcut::Act::MonitorFind).unwrap_or_else(|| "Kein Kürzel".into())), ("Prozess beenden", "Entf".into())]);
}
/// Was beim Beenden verloren gehen kann, sagt die Frage.
pub fn question(app: &App, asking: Asking) -> Option<String> {
    let (name, window) = match asking {
        Asking::Group(key) => app.data.group(key).map(|group| (group.name.clone(), group.kind == Kind::App))?,
        Asking::Process(id) | Asking::Tree(id) => app.data.process(id).map(|process| (format!("{} (PID {id})", process.name), process.window))?,
    };
    (window || app.options.ask).then(|| format!("{name} beenden?\n\nWas dort nicht gespeichert ist, geht verloren."))
}
/// Für die Zwischenablage
pub fn copied(app: &App) -> String {
    let mut text = format!("{} {}", RES[app.resource], value(&app.data, app.resource));
    for (name, value) in details(&app.data, app.resource) {
        text += &format!("\r\n{name}: {value}");
    }
    if app.resource == CPU && app.options.cores {
        for (at, core) in app.data.cores.iter().enumerate() {
            text += &format!("\r\nKern {}: {}", at + 1, whole(core.now()));
        }
    }
    text
}
