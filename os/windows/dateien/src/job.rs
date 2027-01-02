// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Streifen für einen laufenden Auftrag: Satz, Balken und, wenn man mag, der Verlauf dazu.
use crate::{art, disk, jobs::{self, State}, ui::{self, Font, Ui, LEFT}, view::{clock, count}, Action, App};
use alloc::{format, string::String, vec::Vec};
use client::kernel32::GetTickCount64;
use grafik::{stroke, theme::*, Path, Rect, PASS};
use ordner::names::{name, number, size, text};
use restzeit::Time;

const CLOSED: i32 = 62;
/// So viel kommt aufgeklappt dazu.
const MORE: i32 = 208;
const RIGHT: u32 = LEFT | 2;
/// Frühestens nach dieser Zeit läuft der Regenbogen noch einmal.
const EVERY: u64 = 3000;
/// Kommt so lange nichts, steht das da.
const STALLED: u64 = 10_000;
/// Der ganze Balken
const WHOLE: u64 = 1 << 20;

/// Wann der Regenbogen zuletzt loslief, und wie weit der Auftrag da war
#[derive(Clone, Copy, Default)]
pub struct Pass {
    start: u64,
    at: (u64, u64),
}
impl Pass {
    /// Läuft er gerade? Neu fängt er nur an, wenn seitdem wirklich etwas fertig wurde.
    pub fn runs(&mut self, job: &State) -> bool {
        let (now, at) = (unsafe { GetTickCount64() }, (job.progress.files, job.progress.bytes));
        if now - self.start >= EVERY && at != self.at && at != (0, 0) && !job.progress.counting && !jobs::paused() {
            *self = Pass { start: now, at };
        }
        now - self.start <= PASS
    }
}
/// Wie es dem Auftrag gerade geht
enum Mood {
    Counting,
    Paused,
    Asking,
    /// An archive needs a password.
    Locked,
    /// Seit so vielen Sekunden kommt nichts.
    Stalled(u64),
    Fine,
}
fn mood(job: &State) -> Mood {
    let still = unsafe { GetTickCount64() }.saturating_sub(job.moved);
    if jobs::paused() { Mood::Paused } else if job.question.is_some() { Mood::Asking } else if job.locked().is_some() { Mood::Locked } else if job.progress.counting { Mood::Counting } else if still > STALLED { Mood::Stalled(still / 1000) } else { Mood::Fine }
}
fn time(job: &State) -> Option<Time> {
    job.estimate.as_ref()?.time(job.worked)
}
/// Was unter dem Balken steht: links, wie lange noch, rechts, was dazu zu sagen ist
fn words(job: &State) -> (String, String) {
    let (time, now) = (time(job), text(name(&job.now)));
    match mood(job) {
        Mood::Counting => (format!("Zählt, bisher {}", count(job.progress.all_files as usize, "Datei", "Dateien")), String::new()),
        Mood::Paused => (time.filter(|time| time.high >= 10_000).map_or("Angehalten".into(), |time| format!("Angehalten, danach {}", time.text().replacen('N', "n", 1))), String::new()),
        Mood::Asking => ("Wartet auf dich".into(), now),
        Mood::Locked => ("Wartet auf Kennwort".into(), now),
        Mood::Stalled(seconds) => ("Wartet auf das Laufwerk".into(), format!("Seit {seconds} Sekunden kommt nichts")),
        Mood::Fine => {
            let slower = job.estimate.as_ref().is_some_and(|estimate| estimate.slower());
            (time.map_or_else(|| "Restzeit wird geschätzt".into(), Time::text), if slower { "Das Laufwerk ist langsamer als am Anfang".into() } else { now })
        }
    }
}
/// `4.812 von 8.240 Dateien, 11,2 GB von 19,4 GB`
fn amounts(job: &State) -> String {
    let progress = &job.progress;
    if progress.counting || progress.all_files == 0 && progress.all_bytes == 0 {
        return String::new();
    }
    // Some archives only show while unpacking how many files are in them.
    if progress.all_files == 0 {
        return format!("{} von {}", size(progress.bytes), size(progress.all_bytes));
    }
    let files = format!("{} von {}", number(progress.files), count(progress.all_files as usize, "Datei", "Dateien"));
    if progress.all_bytes == 0 { files } else { format!("{files}, {} von {}", size(progress.bytes), size(progress.all_bytes)) }
}
/// `2 Minuten 9 Sekunden`
fn lasted(time: u64) -> String {
    let (minutes, seconds) = (time / 60_000, time / 1000 % 60);
    let seconds = count(seconds as usize, "Sekunde", "Sekunden");
    if minutes == 0 { seconds } else { format!("{} {seconds}", count(minutes as usize, "Minute", "Minuten")) }
}

impl App {
    /// So hoch ist der Streifen, wenn im Fenster noch `room` frei ist.
    pub fn job_height(&self, room: i32) -> i32 {
        if self.unfolded && room >= CLOSED + MORE + 160 { CLOSED + MORE } else { CLOSED }
    }
    /// Größe der Karte auf dem Schreibtisch
    pub fn job_card(&self) -> (i32, i32) {
        if self.unfolded { (680, CLOSED + MORE + 4) } else { (560, CLOSED + 4) }
    }
    /// Nur dieses Stück ändert sich, während der Regenbogen läuft.
    pub fn job_bar(area: &Rect) -> Rect {
        Rect::new(area.left + 16, area.top + 32, area.right - 16, area.top + 38)
    }
    pub fn draw_job(&self, ui: &mut Ui, area: Rect) {
        let Some(job) = &self.job else { return };
        ui.fill(area, CANVAS);
        ui.fill(Rect { bottom: area.top + 1, ..area }, HAIRLINE);
        let (left, right) = (area.left + 16, area.right - 16);
        // Oben: was es ist, und die Knöpfe
        let paused = jobs::paused();
        self.glyph(ui, Rect::sized(right - 24, area.top + 3, 28, 28), Action::Stop, art::CROSS, false, true);
        self.glyph(ui, Rect::sized(right - 54, area.top + 3, 28, 28), Action::Pause, if paused { art::PLAY } else { art::PAUSE }, false, true);
        self.glyph(ui, Rect::sized(right - 84, area.top + 3, 28, 28), Action::Unfold, if self.unfolded { art::DOWN } else { art::PULSE }, self.unfolded, true);
        let mut title = job.title.clone();
        if job.waiting > 0 {
            title += &format!(", danach {}", count(job.waiting, "weiterer Auftrag", "weitere Aufträge"));
        }
        let amounts = amounts(job);
        let wide = ui.measure(Font::Normal, &amounts) + 4;
        let row = Rect::new(left, area.top + 6, right - 94, area.top + 28);
        // Wird es eng, zählt der Name mehr.
        let shown = wide > 4 && row.width() - wide > 200;
        ui.text(Rect { right: if shown { row.right - wide - 12 } else { row.right }, ..row }, INK, &title);
        if shown {
            ui.write(Font::Normal, Rect { left: row.right - wide, ..row }, MUTED, &amounts, RIGHT);
        }
        // Darunter der Balken. Steht der Auftrag, wird er heller.
        let bar = Self::job_bar(&area);
        let share = job.estimate.as_ref().filter(|_| !job.progress.counting).map_or(0, |estimate| estimate.share(WHOLE));
        let moves = matches!(mood(job), Mood::Fine);
        let pass = Some(unsafe { GetTickCount64() } - self.pass.start).filter(|_| moves && self.pass.start != 0);
        let inks = (ui::washed(if moves { ACCENT } else { FAINT }), ui::washed(BORDER));
        ui.picture(bar, CANVAS, |canvas| grafik::progress(canvas, &Rect::sized(0, 0, bar.width(), bar.height()), (share, WHOLE), inks, pass));
        let (time, about) = words(job);
        let row = Rect::new(left, area.top + 39, right, area.top + 60);
        ui.text(row, INK, &time);
        let used = ui.measure(Font::Normal, &time) + 16;
        ui.write(Font::Normal, Rect { left: row.left + used, ..row }, MUTED, &about, RIGHT);
        if area.height() > CLOSED + MORE / 2 {
            self.draw_history(ui, job, Rect::new(left, area.top + CLOSED + 4, right, area.top + CLOSED + MORE - 12));
        }
    }
    /// Links der Verlauf, rechts, was sich daraus ergibt
    fn draw_history(&self, ui: &mut Ui, job: &State, area: Rect) {
        let facts = if area.width() >= 560 { (area.width() * 2 / 5).min(330) } else { 0 };
        let card = Rect { right: area.right - if facts > 0 { facts + 12 } else { 0 }, ..area };
        ui.card(&card);
        let Some(estimate) = &job.estimate else { return };
        let inner = Rect::new(card.left + 14, card.top + 8, card.right - 14, card.bottom - 8);
        let (rest, price) = (time(job), estimate.price());
        let end = job.worked + rest.map_or(0, |time| time.high);
        let tempo: Vec<(u64, u64)> = smooth(estimate.pieces().iter().map(|piece| (piece.to, piece.done.bytes * 1000 / (piece.to - piece.from).max(1))).collect());
        let now = tempo.last().map_or(0, |last| last.1);
        let both = job.progress.all_files > 20 && job.progress.all_bytes > 0;
        let place = |top: i32, bottom: i32| Rect { top: inner.top + top, bottom: inner.top + bottom, ..inner };
        // Ohne Bytes, etwa beim Löschen, zählen nur die Dateien.
        let split = if both { 98 } else { inner.height() - 20 };
        let files: Vec<(u64, u64)> = smooth(estimate.pieces().iter().map(|piece| (piece.to, piece.done.files * 1000 / (piece.to - piece.from).max(1))).collect());
        let each = |bytes: bool| (rest.is_some() && if bytes { price.byte > 0.0 } else { price.file > 0.0 }).then_some(if bytes { now } else { files.last().map_or(0, |last| last.1) });
        if job.progress.all_bytes > 0 {
            heading(ui, place(0, 20), "Tempo", &format!("{} je Sekunde", size(now)));
            curve(ui, place(22, split), &tempo, (job.worked, end), each(true));
        }
        if both || job.progress.all_bytes == 0 {
            let top = if both { split + 4 } else { 0 };
            heading(ui, place(top, top + 20), "Dateien", &format!("{} je Sekunde", number(files.last().map_or(0, |last| last.1))));
            curve(ui, place(top + 22, inner.height() - 20), &files, (job.worked, end), each(false));
        }
        let axis = place(inner.height() - 18, inner.height());
        ui.text(axis, MUTED, "Start");
        if rest.is_some() {
            ui.write(Font::Normal, axis, MUTED, "Fertig", RIGHT);
        }
        if facts == 0 {
            return;
        }
        let card = Rect { left: area.right - facts, ..area };
        ui.card(&card);
        let progress = &job.progress;
        let done = |time: Time| {
            let at = |left: u64| clock(disk::now() + left * 10_000);
            let (low, high) = (at(time.low), at(time.high));
            if low == high { format!("Etwa {low}") } else { format!("{low} bis {high}") }
        };
        let left = (progress.all_files.saturating_sub(progress.files), progress.all_bytes.saturating_sub(progress.bytes));
        let todo = if progress.all_files == 0 && progress.all_bytes > 0 { size(left.1) } else {
            count(left.0 as usize, "Datei", "Dateien") + &if progress.all_bytes > 0 { format!(", {}", size(left.1)) } else { String::new() }
        };
        let unknown = || String::from("Noch nicht klar");
        let rows = [("Fertig um", if jobs::paused() { "Erst wenn es weitergeht".into() } else { rest.map_or_else(unknown, done) }), ("Noch zu tun", todo), ("Läuft seit", lasted(job.worked)),
            ("Am Start", estimate.first().map_or_else(unknown, |time| format!("{} geschätzt", time.words()))), ("Gerade", text(name(&job.now)))];
        let high = card.height() / rows.len() as i32;
        for (at, (name, value)) in (0..).zip(rows) {
            let row = Rect::sized(card.left + 14, card.top + high * at, card.width() - 28, high);
            if at > 0 {
                ui.fill(Rect { bottom: row.top + 1, ..row }, HAIRLINE);
            }
            ui.text(Rect { right: row.left + 92, ..row }, MUTED, name);
            ui.text(Rect { left: row.left + 96, ..row }, INK, &value);
        }
    }
}
fn heading(ui: &Ui, area: Rect, name: &str, about: &str) {
    ui.text(area, INK, name);
    ui.text(Rect { left: area.left + ui.measure(Font::Normal, name) + 8, ..area }, MUTED, about);
}
/// Einzelne Messungen zappeln, deshalb zählen die Nachbarn mit.
fn smooth(all: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    (0..all.len()).map(|at| {
        let near = &all[at.saturating_sub(2)..(at + 3).min(all.len())];
        (all[at].0, near.iter().map(|one| one.1).sum::<u64>() / near.len() as u64)
    }).collect()
}
/// Gemessenes bis `now`, dahinter gestrichelt, wie es wohl weitergeht. Rechts liegt `end`.
fn curve(ui: &Ui, area: Rect, all: &[(u64, u64)], (now, end): (u64, u64), then: Option<u64>) {
    let most = all.iter().map(|one| one.1).max().unwrap_or(0).max(1) * 9 / 8 + 1;
    let (wide, high) = (area.width() * 256, (area.height() - 3) * 256);
    let x = |time: u64| (u128::from(time.min(end)) * wide as u128 / u128::from(end.max(1))) as i32;
    let y = |value: u64| 256 + high - (u128::from(value.min(most)) * high as u128 / u128::from(most)) as i32;
    ui.picture(area, SURFACE, |canvas| {
        for part in 0..3 {
            canvas.fill(&Rect::sized(0, (area.height() - 1) * part / 2, area.width(), 1), ui::washed(HAIRLINE));
        }
        let points: Vec<(i32, i32)> = all.first().map(|first| (0, y(first.1))).into_iter().chain(all.iter().map(|one| (x(one.0), y(one.1)))).collect();
        if let (Some(last), true) = (points.last(), points.len() > 2) {
            let mut path = Path::default();
            path.polygon([(0, high + 512)].into_iter().chain(points.iter().copied()).chain([(last.0, high + 512)]));
            canvas.path(path, grafik::mix(ui::washed(SURFACE), ui::washed(ACCENT), 31));
            stroke(canvas, &points, 200, ui::washed(ACCENT), false);
        }
        if let Some(then) = then {
            stroke(canvas, &[(x(now), y(then)), (wide, y(then))], 170, ui::washed(CONTROL), true);
            canvas.fill(&Rect::sized((x(now) >> 8).min(area.width() - 1), 0, 1, area.height()), ui::washed(CONTROL));
        }
    });
}
