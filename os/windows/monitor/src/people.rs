// SPDX-License-Identifier: GPL-2.0-or-later
//! Bereich „Benutzer“: was jedes Konto gerade braucht. Gezählt wird, was dieser Benutzer sehen darf, wer mehr sehen will, braucht
//! Administratorrechte.
use crate::{accounts::{face, Account, SYSTEM}, data::{bytes, rate, Data}, pages::{empty, sorts, title, whole, COLUMN}, ui::*, Action, App, PAGES};
use alloc::{format, string::String, vec::Vec};
use core::cmp::Reverse;
use grafik::{theme::*, Rect};

/// CPU in Tausendsteln, Speicher, Datenträger und Netzwerk
type Use = [u64; 4];
pub struct Person {
    pub id: u32,
    pub name: String,
    about: &'static str,
    total: Use,
    /// Programme mit allem, was er davon gestartet hat
    programs: Vec<(u64, Use)>,
}
fn add(to: &mut Use, more: &Use) {
    to.iter_mut().zip(more).for_each(|(to, more)| *to += more);
}
/// Wer gerade etwas laufen hat, geordnet wie die Liste der Apps
pub fn all(data: &Data, accounts: &[Account], sort: usize) -> Vec<Person> {
    let mut found: Vec<Person> = Vec::new();
    for process in &data.processes {
        let at = found.iter().position(|person| person.id == process.seat).unwrap_or_else(|| {
            let account = accounts.iter().find(|account| account.id == process.seat);
            let about = match account {
                None if process.seat == SYSTEM => "Kernel und Dienste",
                None => "",
                Some(Account { here: true, admin: true, .. }) => "Angemeldet, Administrator",
                Some(Account { here: true, .. }) => "Angemeldet",
                // Zu einem anderen Konto geht es nur über das Anmeldebild.
                Some(Account { admin: true, .. }) => "Gesperrt, Administrator",
                Some(_) => "Gesperrt",
            };
            let name = account.map_or_else(|| if process.seat == SYSTEM { "System".into() } else { "Gelöschtes Konto".into() }, |account| account.name.clone());
            found.push(Person { id: process.seat, name, about, total: [0; 4], programs: Vec::new() });
            found.len() - 1
        });
        let (person, used) = (&mut found[at], [process.cpu.into(), process.memory, process.disk, process.net]);
        add(&mut person.total, &used);
        match person.programs.iter_mut().find(|program| program.0 == process.group) {
            Some(program) => add(&mut program.1, &used),
            None => person.programs.push((process.group, used)),
        }
    }
    let by = |used: &Use| Reverse(used[sort.max(1) - 1]);
    for person in &mut found {
        person.programs.sort_by_cached_key(|program| data.name(program.0).to_lowercase());
        // Auch nach Namen geordnet steht bei den Programmen das hungrigste oben.
        person.programs.sort_by_key(|program| by(&program.1));
    }
    found.sort_by_cached_key(|person| (person.id == SYSTEM, person.name.to_lowercase()));
    if sort > 0 {
        found.sort_by_key(|person| by(&person.total));
    }
    found
}

/// So viele Programme stehen unter einem Benutzer, alle übrigen eine Ebene tiefer.
const FEW: usize = 3;
const PROGRAM: i32 = 44;
fn values(ui: &Ui, area: Rect, used: &Use, shown: i32, sort: usize, first: u32) {
    for (i, text) in [whole(used[0] as u32), bytes(used[1]), rate(used[2]), rate(used[3])].iter().enumerate().take(shown as usize - 1) {
        let right = ui.right - GAP - (shown - 2 - i as i32) * COLUMN;
        let ink = if sort == i + 1 { first } else { MUTED };
        ui.write(Font::Normal, Rect { left: right - COLUMN, right, ..area }, ink, text, RIGHT);
    }
}
/// Hintergrund einer Zeile, je nachdem, ob die Maus oder die Tastatur auf ihr steht
fn row(ui: &mut Ui, area: Rect, action: Action, below: bool, end: bool) {
    ui.item(area, action);
    if below {
        let inner = Rect { left: area.left + 1, right: area.right - 1, bottom: area.bottom - i32::from(end), ..area };
        if end {
            // Unten ist die Karte rund.
            ui.round(&inner, WINDOW_RADIUS - 1, ELEVATED, ELEVATED);
        }
        ui.fill(Rect { bottom: if end { inner.bottom - WINDOW_RADIUS } else { inner.bottom }, ..inner }, ELEVATED);
    }
    if ui.hot(action) || ui.focused(action) {
        let back = if below { SURFACE } else { ELEVATED };
        ui.round(&area.grown(-4), CONTROL_RADIUS, back, if ui.focused(action) { CONTROL } else { back });
    }
}
fn program(ui: &mut Ui, app: &App, person: &Person, (key, used): &(u64, Use), shown: i32, below: bool, end: bool) {
    let area = Rect::sized(ui.left, ui.y, ui.width(), PROGRAM);
    row(ui, area, Action::Of(person.id, *key), below, end);
    let left = ui.left + GAP + if below { 38 } else { 0 };
    ui.icon(app.data.icon(*key), left, area.top + 10, 24);
    ui.text(Rect { left: left + 36, right: ui.right - GAP - (shown - 1) * COLUMN, ..area }, INK, app.data.name(*key));
    values(ui, area, used, shown, app.sort, if below { MUTED } else { INK });
    ui.y = area.bottom;
}
pub fn page(ui: &mut Ui, app: &App) {
    let people = all(&app.data, &app.accounts, app.sort);
    if let Some(id) = app.person {
        return alone(ui, app, people.iter().find(|person| person.id == id));
    }
    title(ui, app, PAGES[app.page].0, app.narrow);
    let shown = sorts(ui, app, "Benutzer");
    let open = |person: &Person| app.open.contains(&person.id);
    let extra = |person: &Person| match person.programs.len() {
        _ if !open(person) => 0,
        count @ ..=FEW => PROGRAM * count as i32,
        _ => PROGRAM * (FEW as i32 + 1),
    };
    let card = Rect::sized(ui.left, ui.y, ui.width(), people.iter().map(|person| TALL + extra(person)).sum());
    ui.card(&card);
    for (i, person) in people.iter().enumerate() {
        let area = Rect::sized(ui.left, ui.y, ui.width(), TALL);
        row(ui, area, Action::Person(person.id), false, false);
        if i > 0 {
            ui.line(area.top);
        }
        let back = if ui.hot(Action::Person(person.id)) || ui.focused(Action::Person(person.id)) { ELEVATED } else { SURFACE };
        ui.arrow(ui.left + GAP, area.top + 22, back, open(person));
        face(ui, Rect::sized(ui.left + GAP + 28, area.top + 13, 34, 34), person.id, &person.name);
        ui.label(&area, ui.left + GAP + 74, ui.right - GAP - (shown - 1) * COLUMN, &person.name, person.about);
        values(ui, area, &person.total, shown, app.sort, INK);
        ui.y = area.bottom;
        if !open(person) {
            continue;
        }
        for one in person.programs.iter().take(FEW) {
            program(ui, app, person, one, shown, true, ui.y + PROGRAM == card.bottom);
            ui.line(ui.y - PROGRAM);
        }
        if person.programs.len() > FEW {
            let area = Rect::sized(ui.left, ui.y, ui.width(), PROGRAM);
            let action = Action::Programs(person.id);
            row(ui, area, action, true, area.bottom == card.bottom);
            ui.line(area.top);
            ui.text(Rect { left: ui.left + GAP + 38, ..area }, INK, &format!("Alle {} Programme", person.programs.len()));
            ui.onward(area.right - GAP - 16, area.top + 14, if ui.hot(action) || ui.focused(action) { SURFACE } else { ELEVATED });
            ui.y = area.bottom;
        }
    }
    ui.y = card.bottom;
}
/// Alle Programme eines Benutzers
fn alone(ui: &mut Ui, app: &App, person: Option<&Person>) {
    let Some(person) = person else {
        title(ui, app, "Abgemeldet", true);
        return empty(ui, "Von diesem Benutzer läuft nichts mehr.");
    };
    title(ui, app, &person.name, true);
    let shown = sorts(ui, app, "Programm");
    ui.card(&Rect::sized(ui.left, ui.y, ui.width(), PROGRAM * person.programs.len() as i32));
    let mut programs: Vec<&(u64, Use)> = person.programs.iter().collect();
    if app.sort == 0 {
        programs.sort_by_cached_key(|program| app.data.name(program.0).to_lowercase());
    }
    for (i, one) in programs.into_iter().enumerate() {
        program(ui, app, person, one, shown, false, false);
        if i > 0 {
            ui.line(ui.y - PROGRAM);
        }
    }
}
