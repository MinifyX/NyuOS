// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Mitteilungen“ unter „Aussehen“: Nicht stören, die Pille, und wer sich melden darf. Die Liste führt der Kernel, hier wird sie nur
//! gelesen. Geändert wird sie über `NyuNotify`.
use crate::*;
use client::ntdll::{NtQuerySystemTime, NyuNotify};
use nt::{notify::*, option::BAR_NO_PILL, Status, Text};

const KEY: &str = r"Software\NyuOS\Mitteilungen";
/// Darunter stehen die Meldungen des Systems.
const MONITOR: &str = r"C:\Programme\Systemmonitor.exe";
/// Eine Minute in Einheiten von `SystemTime`
const MINUTE: u64 = 600_000_000;

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Quiet,
    /// Darf sich dieses Programm melden?
    Program(usize),
}
/// Was gerade gilt. `programs`: Pfad, und bis wann es stumm ist, 0 = gar nicht
#[derive(Default, PartialEq)]
pub struct Page {
    quiet: bool,
    programs: Vec<(String, u64)>,
}
fn now() -> u64 {
    let mut now = 0;
    unsafe { NtQuerySystemTime(&mut now) };
    now
}
impl Page {
    fn read() -> Self {
        let now = now();
        let quiet = store::lines(KEY, "Nicht stören").first().and_then(|line| line.parse().ok()).is_some_and(|until: u64| until > now);
        let mut programs: Vec<(String, u64)> = store::lines(KEY, "Stumm").iter().filter_map(|line| {
            let (until, path) = line.split_once('\t')?;
            Some((path.into(), until.parse().ok().filter(|&until| until > now)?))
        }).collect();
        for line in store::lines(KEY, "Liste") {
            if let Some(path) = line.split('\t').nth(2).filter(|path| !programs.iter().any(|own| own.0.eq_ignore_ascii_case(path))) {
                programs.push((path.into(), 0));
            }
        }
        programs.sort_by_cached_key(|own| title(&own.0).to_lowercase());
        Page { quiet, programs }
    }
    /// Hat sich etwas geändert?
    pub fn refresh(&mut self) -> bool {
        let new = Page::read();
        let changed = new != *self;
        *self = new;
        changed
    }
    pub fn act(&mut self, what: Do) -> Result<(), &'static str> {
        let (action, value, path) = match what {
            Do::Quiet => (NOTIFY_QUIET, u32::from(!self.quiet), String::new()),
            Do::Program(at) => {
                let Some((path, until)) = self.programs.get(at) else { return Ok(()) };
                (NOTIFY_MUTE, if *until == 0 { u32::MAX } else { 0 }, path.clone())
            }
        };
        let units: Vec<u16> = path.encode_utf16().collect();
        if unsafe { NyuNotify(action, 0, value, 0, &Text::new(&units), &Text::new(&[])) } != Status::SUCCESS {
            return Err("Das lässt sich gerade nicht ändern.");
        }
        // Der Kernel merkt es sich gleich, dann steht es auch hier.
        for _ in 0..50 {
            if self.refresh() {
                break;
            }
            unsafe { Sleep(20) };
        }
        Ok(())
    }

    /// Nicht stören und Pille, dann die Programme
    fn rows(&self, client: &Rect, scroll: i32) -> ([Rect; 2], Vec<Rect>) {
        let (left, width) = (side(client) + EDGE, client.right - side(client) - 2 * EDGE);
        let first = [0, RULE].map(|down| Rect::sized(left, HEAD - scroll + down, width, RULE));
        let rows = (0..self.programs.len().max(1) as i32).map(|at| Rect::sized(left, first[1].bottom + 54 + RULE * at, width, RULE)).collect();
        (first, rows)
    }
    pub fn bottom(&self, client: &Rect, scroll: i32) -> i32 {
        self.rows(client, scroll).1.last().map_or(0, |row| row.bottom)
    }
    pub fn items(&self, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let (first, rows) = self.rows(client, scroll);
        let knob = |row: &Rect| Rect::sized(row.right - TILE_GAP - 44, row.top + 18, 44, 24);
        let mut items = vec![(knob(&first[0]), Action::News(Do::Quiet)), (knob(&first[1]), Action::Bar(taskbar::Do::Toggle(BAR_NO_PILL)))];
        items.extend(rows.iter().zip(0..self.programs.len()).map(|(row, at)| (knob(row), Action::News(Do::Program(at)))));
        items
    }
    pub fn about(&self) -> &'static str {
        if self.quiet { "Nicht stören ist an" } else { "Wer sich melden darf" }
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let (first, rows) = self.rows(client, app.scroll);
        let pill = taskbar::look() & BAR_NO_PILL == 0;
        card(dc, &first[0].join(&first[1]));
        taskbar::line(dc, &first[1]);
        label(dc, &first[1], "Pille", if pill { "Neues steht kurz oben in der Mitte." } else { "Neues kommt als Karte unten rechts." }, 60);
        label(dc, &first[0], "Nicht stören", if self.quiet { "Bis 7 Uhr springt nichts mehr auf. Fragen des Systems kommen trotzdem." }
            else { "Mitteilungen stehen dann nur in der Liste über dem Kalender." }, 60);
        write(dc, section, Rect { top: rows[0].top - 32, bottom: rows[0].top - 6, ..rows[0] }, INK, "Programme", LINE);
        card(dc, &rows[0].join(&rows[rows.len() - 1]));
        if self.programs.is_empty() {
            label(dc, &rows[0], "Noch hat sich kein Programm gemeldet.", "Danach steht es hier.", 0);
        }
        for (row, (path, until)) in rows.iter().zip(&self.programs) {
            if row.top > rows[0].top {
                fill(dc, &Rect::new(row.left + TILE_GAP, row.top, row.right - TILE_GAP, row.top + 1), color(HAIRLINE));
            }
            let about = match *until {
                0 => "Darf sich melden".into(),
                u64::MAX => "Stumm, steht nur in der Liste".into(),
                until => match until.saturating_sub(now()).div_ceil(MINUTE) {
                    0 | 1 => "Noch eine Minute stumm".into(),
                    minutes => format!("Noch {minutes} Minuten stumm"),
                },
            };
            label(dc, row, title(path), &about, 60);
        }
        for (area, action) in self.items(client, app.scroll) {
            app.switch(dc, &area, action, match action {
                Action::News(Do::Program(at)) => self.programs[at].1 == 0,
                Action::Bar(_) => pill,
                _ => self.quiet,
            });
        }
    }
}
fn title(path: &str) -> &str {
    if path.eq_ignore_ascii_case(MONITOR) {
        return "Systemmonitor und abgestürzte Programme";
    }
    let name = path.rsplit('\\').next().unwrap_or(path);
    name.len().checked_sub(4).and_then(|end| name.split_at_checked(end)).filter(|(_, end)| end.eq_ignore_ascii_case(".exe")).map_or(name, |parts| parts.0)
}
