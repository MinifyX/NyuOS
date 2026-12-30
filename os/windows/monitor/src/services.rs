// SPDX-License-Identifier: GPL-2.0-or-later
//! Bereich „Dienste“
use crate::{data::{duration, Process}, pages::{empty, title}, service::Service, ui::*, Action, App, PAGES};
use alloc::{format, string::String, vec::Vec};
use grafik::{theme::*, Rect};

/// Sein Prozess, wenn dieser Benutzer ihn sehen darf
pub fn process<'a>(app: &'a App, service: &Service) -> Option<&'a Process> {
    service.process().and_then(|id| app.data.process(id))
}
pub fn chosen(app: &App) -> Option<&Service> {
    app.services.as_ref()?.as_ref().ok()?.iter().find(|service| service.key == app.service)
}
const LINE: i32 = 56;
/// Breite von Status, PID und Start. Im schmalen Fenster bleibt nur der Status.
const WIDTHS: [i32; 3] = [112, 80, 166];
pub fn page(ui: &mut Ui, app: &App) {
    if app.detail {
        return detail(ui, app);
    }
    title(ui, app, PAGES[app.page].0, app.narrow);
    if !app.narrow {
        ui.field = Some(Rect::sized(ui.right - 200, ui.y - HEAD + 21, 200, 32));
    }
    let all = match &app.services {
        None => return empty(ui, "Einen Moment, die Dienste werden abgefragt."),
        Some(Err(_)) => return empty(ui, "Die Dienstverwaltung antwortet gerade nicht."),
        Some(Ok(all)) if all.is_empty() => return empty(ui, "Hier ist noch kein Dienst eingerichtet. Manche Programme bringen einen mit."),
        Some(Ok(all)) => all,
    };
    let wanted = app.filter.trim().to_lowercase();
    let shown: Vec<&Service> = all.iter().filter(|service| wanted.is_empty() || service.process().is_some_and(|id| format!("{id}") == wanted)
        || [&service.name, &service.display].iter().any(|name| name.to_lowercase().contains(&wanted))).collect();
    if shown.is_empty() {
        return empty(ui, "Kein Dienst gefunden.");
    }
    let widths = if ui.width() < 560 { [WIDTHS[0], 0, 0] } else { WIDTHS };
    let first = ui.right - GAP - widths.iter().sum::<i32>();
    let place = |area: &Rect, i: usize| {
        let left = first + widths[..i].iter().sum::<i32>();
        Rect { left, right: left + widths[i] - 8, ..*area }
    };
    let head = Rect::sized(ui.left, ui.y, ui.width(), 28);
    ui.text(Rect { left: ui.left + GAP, ..head }, MUTED, "Name");
    for (i, name) in ["Status", "PID", "Start"].into_iter().enumerate().filter(|one| widths[one.0] > 0) {
        ui.text(place(&head, i), MUTED, name);
    }
    ui.y += 34;
    ui.card(&Rect::sized(ui.left, ui.y, ui.width(), LINE * shown.len() as i32));
    for (i, service) in shown.iter().enumerate() {
        let area = Rect::sized(ui.left, ui.y, ui.width(), LINE);
        let action = Action::Service(service.key);
        ui.item(area, action);
        let here = service.key == app.service;
        if here || ui.hot(action) || ui.focused(action) {
            let back = if here { ELEVATED } else { CANVAS };
            ui.round(&area.grown(-4), CONTROL_RADIUS, back, if ui.focused(action) { CONTROL } else { back });
        }
        if i > 0 {
            ui.line(area.top);
        }
        let about = service.about.lines().next().filter(|line| !line.is_empty()).unwrap_or(&service.name);
        ui.label(&area, ui.left + GAP, first - 12, &service.display, about);
        let id = service.process().map_or("–".into(), |id| format!("{id}"));
        for (i, text) in [service.state(), &id, service.start()].into_iter().enumerate().filter(|one| widths[one.0] > 0) {
            ui.text(place(&area, i), if i == 0 && service.runs() { INK } else { MUTED }, text);
        }
        ui.y = area.bottom;
    }
    // Die Knöpfe gelten für den gewählten.
    let Some(service) = shown.into_iter().find(|service| service.key == app.service) else { return };
    let mut all = orders(service);
    if process(app, service).is_some() {
        all.insert(0, ("Zum Prozess", Action::ServiceProcess, false));
    }
    if !all.is_empty() {
        ui.y += 14;
        ui.buttons(ui.right, ui.y, &all);
        ui.y += 32;
    }
}
fn orders(service: &Service) -> Vec<(&'static str, Action, bool)> {
    service.orders().into_iter().map(|(text, order)| (text, Action::Order(order), false)).collect()
}
/// Ein Dienst für sich
fn detail(ui: &mut Ui, app: &App) {
    let Some(service) = chosen(app) else {
        title(ui, app, "Entfernt", true);
        return empty(ui, "Diesen Dienst gibt es nicht mehr.");
    };
    let orders = orders(service);
    let head = ui.right;
    if app.narrow {
        title(ui, app, &service.display, true);
    } else {
        // Ein langer Name endet vor den Knöpfen.
        ui.right = ui.buttons(head, ui.y - HEAD + 21, &orders) - 12;
        title(ui, app, &service.display, true);
        ui.right = head;
    }
    if !service.about.is_empty() {
        ui.paragraph(&service.about);
    }
    if service.vital {
        ui.paragraph("Gehört zum System und lässt sich hier nicht anhalten oder ändern.");
    }
    let process = process(app, service);
    let status = match process {
        // Ein Dienst läuft so lange wie sein Programm, geteilte sind selten.
        Some(process) if service.runs() => format!("Läuft seit {}", duration(app.data.age(process))),
        _ => service.state().into(),
    };
    let program = match service.process() {
        Some(id) => format!("{}, PID {id}", service.file()),
        None => service.file().into(),
    };
    let needs: Vec<&str> = service.needs.iter().map(|need| {
        let other = app.services.as_ref().and_then(|all| all.as_ref().ok()).and_then(|all| all.iter().find(|other| other.name.eq_ignore_ascii_case(need)));
        // Mit einem Plus davor ist es eine ganze Gruppe.
        other.map_or(need.trim_start_matches('+'), |other| &other.display)
    }).collect();
    let change = |action: Action| (!service.vital).then_some(action);
    let rows: [(&str, String, Option<Action>); 6] = [("Status", status, None), ("Start", service.start().into(), change(Action::ServiceStart)),
        ("Läuft als", service.account().into(), None), ("Prozess", program, process.map(|_| Action::ServiceProcess)),
        ("Wenn er abstürzt", service.failure().into(), change(Action::ServiceFailure)), ("Braucht", if needs.is_empty() { "Nichts".into() } else { needs.join(", ") }, None)];
    ui.card(&Rect::sized(ui.left, ui.y, ui.width(), 48 * rows.len() as i32));
    for (i, (name, value, action)) in rows.into_iter().enumerate() {
        let area = Rect::sized(ui.left, ui.y, ui.width(), 48);
        let mut back = SURFACE;
        if let Some(action) = action {
            ui.item(area, action);
            if ui.hot(action) || ui.focused(action) {
                back = ELEVATED;
                ui.round(&area.grown(-4), CONTROL_RADIUS, back, if ui.focused(action) { CONTROL } else { back });
            }
        }
        if i > 0 {
            ui.line(area.top);
        }
        let mut right = ui.right - GAP;
        if let Some(action) = action {
            right -= 16;
            ui.arrow(right, area.top + 16, back, action != Action::ServiceProcess);
            right -= 8;
        }
        ui.text(Rect { left: ui.left + GAP, right: ui.left + GAP + 150, ..area }, INK, name);
        ui.write(Font::Normal, Rect { left: ui.left + GAP + 160, right, ..area }, MUTED, &value, RIGHT);
        ui.y = area.bottom;
    }
    if app.narrow && !orders.is_empty() {
        ui.y += 14;
        ui.buttons(ui.right, ui.y, &orders);
        ui.y += 32;
    }
}
