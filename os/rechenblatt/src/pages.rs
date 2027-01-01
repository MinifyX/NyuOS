// SPDX-License-Identifier: GPL-2.0-or-later
//! Umrechnen, Grafik, Datum und Gehalt
use crate::{state::{Act, Slot, State, SPANS}, view::{unit_keys, View}};
use alloc::{format, string::{String, ToString}, vec::Vec};
use blatt::{entry::Style, trace::trace, ui::wrap};
use grafik::{is_dark, mix, sign, theme::*, tone, Color, Rect, BOLD, CONSOLE, NORMAL};
use rechenwerk::{days::{Moment, Span, Wrong, DAY}, show::{fixed, number, pasted}, units::KINDS, wage::{pay, year, Person}, Ratio};

const CURVES: [Color; 3] = [0xc9731a, 0x2f8fe0, 0x1f9d76];

pub fn style(state: &State, slot: Slot) -> Style {
    let wrong = match slot {
        Slot::Curve(at) => state.graph.is_wrong(at),
        Slot::From => Moment::read(&state.from.text).is_err(),
        Slot::To => Moment::read(&state.to.text).is_err(),
        Slot::Count => count(state).is_none(),
        Slot::Gross => gross(state).is_none(),
    };
    let curve = matches!(slot, Slot::Curve(_));
    Style { font: if curve { &CONSOLE } else { &NORMAL }, right: !curve, focused: state.slot == Some(slot), wrong }
}
fn count(state: &State) -> Option<i64> {
    state.count.text.trim().replace('.', "").parse().ok().filter(|count| (0..=999_999_999_999).contains(count))
}
/// In Cent
fn gross(state: &State) -> Option<i64> {
    let text = pasted(&state.gross.text)?;
    let value = Ratio::read(&text.replace(',', "."))?.mul(&Ratio::from(100)).ok()?.near()?;
    Some(value).filter(|value| (0..=100_000_000).contains(value))
}
/// Karte mit einer Zeile je Einstellung. Zurück kommen die Zeilen.
fn rows(ui: &mut View, sheet: &Rect, top: i32, high: i32, labels: &[&str]) -> Vec<Rect> {
    let area = Rect::sized(sheet.left + 12, top, sheet.width() - 24, labels.len() as i32 * high + 8);
    ui.card(&area, 15);
    labels.iter().zip(0..).map(|(label, at)| {
        let row = Rect::sized(area.left + 16, area.top + 4 + at * high, area.width() - 32, high);
        if at > 0 {
            ui.canvas.fill(&Rect::sized(row.left, row.top, row.width(), 1), tone(HAIRLINE));
        }
        ui.line(&NORMAL, 14, row.left, &row, label, tone(INK));
        row
    }).collect()
}
fn beside(row: &Rect, wide: i32) -> Rect {
    Rect::sized(row.right - wide, row.top + (row.height() - 34) / 2, wide, 34)
}

pub fn units(ui: &mut View, state: &State, sheet: &Rect) {
    let (mut x, mut y) = (sheet.left + 12, sheet.top + 12);
    for at in 0..=KINDS.len() {
        let name = at.checked_sub(1).map_or("Währung", |at| KINDS[at].name);
        let (chosen, act) = (at == state.kind, Act::Kind(at));
        let font = if chosen { &BOLD } else { &NORMAL };
        let wide = font.width(name, 13) + 22;
        if x + wide > sheet.right - 12 {
            (x, y) = (sheet.left + 12, y + 35);
        }
        let place = Rect::sized(x, y, wide, 30);
        ui.canvas.rounded(&place, 10, if chosen { ui.fill } else { tone(ELEVATED) });
        if !chosen {
            ui.hover(&place, 10, act);
        }
        ui.middle(font, 13, &place, name, if chosen { WHITE } else { tone(INK) });
        ui.hit(place, act);
        x += wide + 5;
    }
    y += 44;
    let names = state.units();
    if names.is_empty() {
        let text = if state.offline { "Die Kurse ließen sich nicht holen. Dafür braucht es das Internet." } else { "Die Kurse werden geholt" };
        for line in wrap(&NORMAL, 14, sheet.width() - 48, text) {
            ui.text(&NORMAL, 14, sheet.left + 24, y + 8, &line, tone(MUTED));
            y += 22;
        }
        y += 30;
    } else {
        for side in 0..2 {
            let area = Rect::sized(sheet.left + 12, y, sheet.width() - 24, 88);
            if state.side == side {
                let link = ui.link;
                ui.canvas.rounded(&area.grown(2), 17, link);
            }
            ui.card(&area, 15);
            ui.hit(area, Act::Side(side));
            let (name, sign) = names[state.picks[state.kind][side].min(names.len() - 1)];
            let place = Rect::sized(area.left + 10, area.top + 9, NORMAL.width(name, 14) + 34, 26);
            ui.hover(&place, 7, Act::Units(side));
            let end = ui.line(&NORMAL, 14, place.left + 6, &place, name, tone(MUTED));
            ui.sign(sign::DOWN, &Rect::sized(end + 5, place.top, 16, 26), 14, tone(MUTED));
            ui.hit(place, Act::Units(side));
            let text = if state.side != side {
                state.converted().map_or("…".into(), |value| if state.kind == 0 { fixed(&value, 2) } else { number(&value, 9) })
            } else {
                let text = state.amount.replace('-', "−");
                let (whole, part) = text.split_once(',').map_or((text.as_str(), None), |parts| (parts.0, Some(parts.1)));
                // Punkt alle drei Stellen, auch während man tippt
                let whole = Ratio::read(whole.trim_start_matches('−')).map_or("0".into(), |value| number(&value, 20));
                format!("{}{whole}{}{}", if text.starts_with('−') { "−" } else { "" }, if part.is_some() { "," } else { "" }, part.unwrap_or(""))
            };
            let row = Rect::sized(area.left + 16, area.top + 37, area.width() - 32, 42);
            let room = row.width() - NORMAL.width(sign, 18) - 8;
            let size = (16..=32).rev().find(|size| BOLD.width(&text, *size) <= room).unwrap_or(16);
            let end = ui.line(&BOLD, size, row.left, &row, &text, tone(INK));
            ui.line(&NORMAL, 18, end + 8, &row, sign, tone(MUTED));
            y += 98;
        }
        if let (0, Some(rates)) = (state.kind, &state.rates) {
            let mut parts = rates.day.split('-').rev();
            let day = [parts.next(), parts.next(), parts.next()].map(|part| part.unwrap_or("")).join(".");
            ui.line(&NORMAL, 13, sheet.left + 18, &Rect::sized(0, y - 4, 1, 20), &format!("Kurse der EZB vom {day}"), tone(MUTED));
            y += 22;
        }
    }
    unit_keys(ui, state, &Rect::new(sheet.left + 12, y + 2, sheet.right - 12, sheet.bottom - 12));
}

pub fn graph(ui: &mut View, state: &mut State, sheet: &Rect) {
    let mut y = sheet.top + 10;
    for (at, color) in CURVES.into_iter().enumerate() {
        let row = Rect::sized(sheet.left + 12, y, sheet.width() - 24, 34);
        ui.canvas.dot(((row.left + 8) * 256, (row.top + 17) * 256), 6 * 256, color, 255);
        ui.line(&NORMAL, 14, row.left + 24, &row, "y =", tone(MUTED));
        let slot = Slot::Curve(at);
        state.graph.entries[at].draw(ui, Rect { left: row.left + 56, ..row }, Act::Field(slot), &style(state, slot), "Funktion mit x");
        y += 40;
    }
    let area = Rect::new(sheet.left + 12, y + 6, sheet.right - 12, sheet.bottom - 12);
    state.plot = area;
    ui.card(&area, 13);
    ui.hit(area, Act::Plot);
    state.graph.work(area.width());
    let inside = area.grown(-4);
    let middle = (area.left + area.width() / 2, area.top + area.height() / 2);
    let origin = (middle.0 + state.graph.origin.0, middle.1 + state.graph.origin.1);
    let faint = mix(tone(if is_dark() { ELEVATED } else { SURFACE }), tone(BORDER), 150);
    for (at, label) in state.graph.lines(area.width() / 2 - 5, false) {
        let x = middle.0 + at;
        ui.canvas.fill(&Rect::sized(x, inside.top, 1, inside.height()), if label.is_empty() { tone(CONTROL) } else { faint });
        if x + 4 + NORMAL.width(&label, 12) < inside.right {
            ui.text(&NORMAL, 12, x + 4, (origin.1 + 3).clamp(inside.top + 2, inside.bottom - 18), &label, tone(MUTED));
        }
    }
    for (at, label) in state.graph.lines(area.height() / 2 - 5, true) {
        let y = middle.1 + at;
        ui.canvas.fill(&Rect::sized(inside.left, y, inside.width(), 1), if label.is_empty() { tone(CONTROL) } else { faint });
        if y - 16 > inside.top {
            ui.text(&NORMAL, 12, (origin.0 + 5).clamp(inside.left + 4, inside.right - 6 - NORMAL.width(&label, 12)), y - 16, &label, tone(MUTED));
        }
    }
    let scale = ui.canvas.scale();
    let real = Rect::new(scale.to(inside.left), scale.to(inside.top), scale.to(inside.right), scale.to(inside.bottom));
    let percent = i64::from(scale.percent());
    for (at, color) in CURVES.into_iter().enumerate() {
        let line: Vec<_> = state.graph.line(at, &area).into_iter().map(|point| point.map(|(x, y)| ((x + i64::from(area.left) * 256) * percent / 100, (y + i64::from(area.top) * 256) * percent / 100))).collect();
        trace(ui.canvas, &real, &line, 660 * percent / 100, color);
    }
    let text = if ui.hot == Some(Act::Plot) && state.drag.is_none() { state.graph.read(state.mouse.0 - middle.0).map(|(x, y)| format!("x = {x}   y = {y}")) } else { None };
    let text = text.unwrap_or_else(|| "Ziehen verschiebt, Mausrad zoomt".to_string());
    let place = Rect::sized(area.left + 8, area.top + 8, NORMAL.width(&text, 13) + 16, 24);
    ui.plate(&place, 7, (tone(if is_dark() { ELEVATED } else { SURFACE }), 225), (0, 0), None);
    ui.line(&NORMAL, 13, place.left + 8, &place, &text, tone(MUTED));
}

fn counted(count: i64, one: &str, many: &str) -> String {
    format!("{} {}", number(&Ratio::from(count), 12), if count == 1 { one } else { many })
}
/// Button that opens the list of units
fn spans(ui: &mut View, area: Rect, span: Span) {
    let place = ui.key(area, 9, Act::Spans, tone(ELEVATED));
    ui.line(&BOLD, 13, place.left + 12, &place, SPANS.iter().find(|one| one.0 == span).map_or("", |one| one.1), tone(INK));
    ui.sign(sign::DOWN, &Rect::sized(place.right - 26, place.top, 16, place.height()), 14, tone(INK));
}
/// Date with a switch for the years BC
fn date(ui: &mut View, state: &State, row: &Rect, slot: Slot, entry: &blatt::Entry) -> Result<Moment, Wrong> {
    let moment = Moment::read(&entry.text);
    let area = beside(row, 270);
    entry.draw(ui, Rect { right: area.right - 76, ..area }, Act::Field(slot), &style(state, slot), "TT.MM.JJJJ");
    let before = moment.is_ok_and(|moment| moment.day.year < 1);
    let place = ui.key(Rect { left: area.right - 70, ..area }, 9, Act::Era(slot), if before { ui.fill } else { tone(ELEVATED) });
    ui.middle(if before { &BOLD } else { &NORMAL }, 13, &place, "v. Chr.", if before { WHITE } else { tone(INK) });
    moment
}
fn help(wrong: Wrong) -> &'static str {
    match wrong {
        Wrong::Unclear => "Schreib das Datum wie 31.12.2026 oder 15.3.44 v. Chr., gern mit Uhrzeit wie 14:30",
        Wrong::NoYear => "Ein Jahr 0 gibt es nicht. Auf 1 v. Chr. folgt 1 n. Chr.",
        Wrong::Skipped => "Den Tag gab es nie. Nach dem 4. Oktober 1582 kam gleich der 15. Oktober.",
    }
}
/// "1 Monat, 3 Tage und 2 Stunden"
fn parts(months: i64, rest: i64) -> String {
    let all = [(months / 12, Span::Years), (months % 12, Span::Months), (rest / DAY, Span::Days), (rest / 3600 % 24, Span::Hours), (rest / 60 % 60, Span::Minutes), (rest % 60, Span::Seconds)];
    let mut parts: Vec<String> = all.into_iter().filter(|part| part.0 > 0).map(|(count, span)| SPANS.iter().find(|one| one.0 == span).map_or(String::new(), |one| counted(count, one.2, one.1))).collect();
    match parts.pop() {
        Some(last) if parts.is_empty() => last,
        Some(last) => format!("{} und {last}", parts.join(", ")),
        None => "Derselbe Zeitpunkt".into(),
    }
}
pub fn days(ui: &mut View, state: &State, sheet: &Rect) {
    ui.choice(Rect::sized(sheet.left + 12, sheet.top + 12, sheet.width() - 24, 34), &[("Dazwischen", Act::Way(0)), ("Dazu", Act::Way(1)), ("Davor", Act::Way(2))], state.way);
    let labels: &[&str] = match state.way { 0 => &["Von", "Bis", "Anzeigen in"], 1 => &["Datum", "Dazu"], _ => &["Datum", "Weniger"] };
    let places = rows(ui, sheet, sheet.top + 58, 46, labels);
    let from = date(ui, state, &places[0], Slot::From, &state.from);
    let mut more = Vec::new();
    // The other calendar and the hour that comes and goes in spring and autumn
    let (mut old, mut hours) = (from.is_ok_and(|from| from.day.is_julian()), false);
    let (large, small) = if state.way == 0 {
        let to = date(ui, state, &places[1], Slot::To, &state.to);
        spans(ui, beside(&places[2], 120), state.unit);
        match from.and_then(|from| Ok((from, to?))) {
            Ok((from, to)) => {
                let between = from.until(to);
                let shown = |span: Span| {
                    let count = from.tenths(to, span);
                    let (_, many, one) = SPANS.iter().find(|one| one.0 == span).unwrap_or(&SPANS[0]);
                    format!("{} {}", Ratio::of(count, 10).map_or(String::new(), |count| number(&count, 15)), if count == 10 { one } else { many })
                };
                old |= to.day.is_julian();
                hours = state.unit.seconds().is_some_and(|seconds| seconds < DAY) && from.max(to).day.year > 1900;
                more.push(if state.unit == Span::Days { ("Wochen", shown(Span::Weeks)) } else { ("Tage", shown(Span::Days)) });
                more.push(("Montag bis Freitag", counted(between.working, "Tag", "Tage")));
                // "1 Tag" once is enough.
                let (large, small) = (shown(state.unit), parts(between.months, between.rest));
                let small = if small == large { String::new() } else { small };
                (large, small)
            }
            Err(wrong) => ("…".into(), help(wrong).into()),
        }
    } else {
        let area = beside(&places[1], 270);
        state.count.draw(ui, Rect { right: area.right - 126, ..area }, Act::Field(Slot::Count), &style(state, Slot::Count), "0");
        spans(ui, Rect { left: area.right - 120, ..area }, state.span);
        match from.map(|from| count(state).and_then(|count| from.plus(if state.way == 1 { count } else { -count }, state.span))) {
            Ok(Some(to)) => {
                old |= to.day.is_julian();
                hours = state.span.seconds().is_some_and(|seconds| seconds < DAY) && to.day.year > 1900;
                let time = to.time();
                (to.day.text(), if time.is_empty() { to.day.long() } else { format!("{}, {time} Uhr", to.day.long()) })
            }
            Ok(None) => ("…".into(), "So weit reicht der Kalender hier nicht. Er geht von 9999 v. Chr. bis 9999 n. Chr.".into()),
            Err(wrong) => ("…".into(), help(wrong).into()),
        }
    };
    let mut y = places.last().map_or(sheet.top, |row| row.bottom) + 24;
    let wide = sheet.width() - 56;
    let size = [38, 32, 27, 22].into_iter().find(|size| BOLD.width(&large, *size) <= wide).unwrap_or(18);
    ui.text(&BOLD, size, sheet.left + 28, y + (38 - size) / 2, &large, tone(INK));
    y += 50;
    for line in wrap(&NORMAL, 14, wide, &small) {
        ui.text(&NORMAL, 14, sheet.left + 29, y, &line, tone(MUTED));
        y += 20;
    }
    y += 12;
    if !more.is_empty() {
        let labels: Vec<&str> = more.iter().map(|one| one.0).collect();
        let places = rows(ui, sheet, y, 44, &labels);
        for (row, (_, value)) in places.iter().zip(&more) {
            ui.right(&BOLD, 14, row, value, tone(INK));
        }
        y = places.last().map_or(y, |row| row.bottom) + 14;
    }
    let mut note = String::new();
    if old && !large.starts_with('…') {
        note += "Bis zum 4. Oktober 1582 gilt der julianische Kalender, danach der heutige. ";
    }
    if hours {
        note += "Die Zeitumstellung zählt nicht mit.";
    }
    for line in wrap(&NORMAL, 13, wide, note.trim_end()) {
        ui.text(&NORMAL, 13, sheet.left + 28, y, &line, tone(MUTED));
        y += 18;
    }
}

pub fn wage(ui: &mut View, state: &State, sheet: &Rect) {
    let places = rows(ui, sheet, sheet.top + 12, 44, &["Brutto im Monat", "Steuerklasse", "Kinder", "Kirchensteuer"]);
    state.gross.draw(ui, beside(&places[0], 138), Act::Field(Slot::Gross), &style(state, Slot::Gross), "Euro");
    let choice = |ui: &mut View, at: usize, wide: i32, labels: &[(&str, Act)], chosen: usize| ui.choice(beside(&places[at], wide), labels, chosen);
    choice(ui, 1, 240, &[("I", Act::Class(1)), ("II", Act::Class(2)), ("III", Act::Class(3)), ("IV", Act::Class(4)), ("V", Act::Class(5)), ("VI", Act::Class(6))], usize::from(state.class) - 1);
    choice(ui, 2, 240, &[("0", Act::Children(0)), ("1", Act::Children(1)), ("2", Act::Children(2)), ("3", Act::Children(3)), ("4", Act::Children(4)), ("5+", Act::Children(5))], state.children.into());
    choice(ui, 3, 240, &[("Nein", Act::Church(0)), ("8 %", Act::Church(8)), ("9 %", Act::Church(9))], match state.church { 0 => 0, 8 => 1, _ => 2 });
    let year = year(state.today.year);
    let gross = gross(state).unwrap_or(0);
    let pay = pay(year, &Person { gross, class: state.class, children: state.children, church: state.church, extra: year.extra });
    let euro = |cents: i64| format!("{} €", Ratio::of(cents, 100).map_or(String::new(), |value| fixed(&value, 2)));
    let x = sheet.left + 28;
    let mut y = sheet.top + 12 + 184 + 18;
    ui.text(&NORMAL, 14, x, y, "Netto im Monat, ungefähr", tone(MUTED));
    ui.text(&BOLD, 38, x, y + 20, &euro(pay.net), tone(INK));
    y += 78;
    let mut parts = alloc::vec![("Lohnsteuer", pay.tax + pay.solidarity, 0xc9731a)];
    if state.church > 0 {
        parts.push(("Kirchensteuer", pay.church, 0x8a5ce6));
    }
    parts.extend([("Rente", pay.pension, 0x2f8fe0), ("Krankenkasse und Pflege", pay.health + pay.care, 0xe8628f), ("Arbeitslosenversicherung", pay.jobless, 0x6d6b76)]);
    if pay.solidarity > 0 {
        parts[0].0 = "Lohnsteuer und Soli";
    }
    let bar = Rect::sized(x, y, sheet.width() - 56, 10);
    ui.canvas.pill(&bar, tone(ELEVATED));
    if gross > 0 && pay.net > 0 {
        let mut sum = 0;
        let cut = |sum: i64| bar.left + (i64::from(bar.width()) * sum / gross) as i32;
        for (at, (amount, color)) in [(pay.net, 0x1f9d76)].into_iter().chain(parts.iter().map(|part| (part.1, part.2))).enumerate() {
            let place = Rect::new(cut(sum), bar.top, cut(sum + amount) - 2, bar.bottom);
            sum += amount;
            // Rund ist es nur ganz außen.
            if place.width() > 0 {
                ui.canvas.clipped(&place).pill(&if at == 0 { Rect { right: place.right + 10, ..place } } else if sum == gross { Rect { left: place.left - 10, ..place } } else { place.grown(6) }, color);
            }
        }
    }
    y += 24;
    let labels: Vec<&str> = alloc::vec![""; parts.len()];
    let places = rows(ui, sheet, y, 36, &labels);
    for (row, (name, amount, color)) in places.iter().zip(&parts) {
        ui.canvas.dot(((row.left + 5) * 256, (row.top + row.height() / 2) * 256), 4 * 256 + 128, *color, 255);
        ui.line(&NORMAL, 14, row.left + 19, row, name, tone(INK));
        ui.right(&NORMAL, 14, row, &euro(*amount), tone(INK));
    }
    y = places.last().map_or(y, |row| row.bottom) + 14;
    let mut note = if year.early { format!("Beiträge für {}, die Lohnsteuer noch nach {}.", year.year, year.year - 1) } else { format!("Werte für {}.", year.year) };
    note += if gross > 0 && gross <= 200_000 { " Bis 2.000 € Brutto gelten eigene Regeln, meist bleibt mehr übrig." } else { " Ersetzt keine Lohnabrechnung." };
    for line in wrap(&NORMAL, 13, sheet.width() - 56, &note) {
        ui.text(&NORMAL, 13, x, y, &line, tone(MUTED));
        y += 18;
    }
}
