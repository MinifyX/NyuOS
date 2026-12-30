// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Mikrofon“ unter „Ton“: wer zuhören darf. Gefragt wird beim ersten Mal, hier lässt sich die Antwort ändern oder vergessen.
use crate::{network::{whole, TILE}, taskbar::line, *};
use client::ntdll::{NyuMicrophone, NyuQuerySound};
use nt::{hearing::*, sound::SoundState, Status};

/// Der andere Thread ist fertig. Beim Erlauben wartet der Kernel auf den Benutzer.
pub const ANSWERED: u32 = 0x8019;
const ROW: i32 = 60;
/// Satz unter der Karte und wie hoch er wird
const NOTE: (i32, i32) = (14, 44);
/// Breite des Schalters und von „Vergessen“
const SWITCH: i32 = 44;
const FORGET: i32 = 96;

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Turn(usize),
    Forget(usize),
}
#[derive(Default)]
pub struct Page {
    /// Pfad, und ob es zuhören darf
    all: Vec<(String, bool)>,
    asking: bool,
}
fn list() -> Vec<(String, bool)> {
    let (mut buffer, mut needed) = (vec![0u8; 4096], 0);
    // Zwischen zwei Versuchen kann eine Antwort dazukommen.
    for _ in 0..4 {
        match unsafe { NyuMicrophone(HEAR_LIST, buffer.as_mut_ptr(), buffer.len() as u32, &mut needed) } {
            Status::SUCCESS => {
                let text = core::str::from_utf8(&buffer[..needed as usize]).unwrap_or("");
                // Die neuesten zuerst
                return text.lines().rev().filter_map(|line| line.split_once('|')).map(|(yes, path)| (path.into(), yes == "1")).collect();
            }
            Status::BUFFER_TOO_SMALL => buffer.resize(needed as usize + 512, 0),
            _ => break,
        }
    }
    Vec::new()
}
/// Was auf der Seite „Ton“ dahinter steht
pub fn about() -> String {
    let mut state = SoundState::default();
    if unsafe { NyuQuerySound(0, &mut state) } == Status::SUCCESS && state.hears == 0 {
        return "Keins gefunden".into();
    }
    match list().iter().filter(|one| one.1).count() {
        0 => "Niemand darf zuhören".into(),
        1 => "Ein Programm darf zuhören".into(),
        count => format!("{count} Programme dürfen zuhören"),
    }
}
impl Page {
    pub unsafe fn open(&mut self) {
        self.all = list();
    }
    pub fn paths(&self) -> Vec<String> {
        self.all.iter().map(|one| one.0.clone()).collect()
    }
    pub fn refresh(&mut self) -> bool {
        let new = list();
        let changed = new != self.all;
        self.all = new;
        changed
    }
    fn card(&self, client: &Rect, scroll: i32) -> Rect {
        whole(client, HEAD - scroll, ROW * self.all.len().max(1) as i32)
    }
    fn row(&self, at: usize, client: &Rect, scroll: i32) -> Rect {
        let card = self.card(client, scroll);
        Rect::sized(card.left, card.top + ROW * at as i32, card.width(), ROW)
    }
    pub fn bottom(&self, client: &Rect, scroll: i32) -> i32 {
        self.card(client, scroll).bottom + NOTE.0 + NOTE.1
    }
    pub fn items(&self, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        (0..self.all.len()).flat_map(|at| {
            let row = self.row(at, client, scroll);
            let turn = Rect::sized(row.right - TILE_GAP - SWITCH, row.top + 18, SWITCH, 24);
            [(Rect::sized(turn.left - 14 - FORGET, row.top + 14, FORGET, 32), Action::Hearing(Do::Forget(at))), (turn, Action::Hearing(Do::Turn(at)))]
        }).collect()
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect) {
        let normal = GetStockObject(17);
        let area = self.card(client, app.scroll);
        card(dc, &area);
        if self.all.is_empty() {
            write(dc, normal, area, MUTED, "Noch hat kein Programm nach dem Mikrofon gefragt.", LINE | 1);
        }
        for (at, (path, yes)) in self.all.iter().enumerate() {
            let row = self.row(at, client, app.scroll);
            if row.bottom < 0 || row.top > client.bottom {
                continue;
            }
            if at > 0 {
                line(dc, &row);
            }
            app.network.tile(dc, row.left + TILE_GAP, row.top + (ROW - TILE) / 2, path);
            let text = Rect { left: row.left + TILE + 14, ..row };
            label(dc, &text, &app.network.name(path), if *yes { "Darf zuhören" } else { "Hört nur Stille" }, SWITCH + FORGET + 40);
        }
        for (area, action) in self.items(client, app.scroll) {
            match action {
                Action::Hearing(Do::Turn(at)) => app.switch(dc, &area, action, self.all[at].1),
                Action::Hearing(Do::Forget(_)) => app.button(dc, &area, action, "Vergessen"),
                _ => {}
            }
        }
        // DT_WORDBREAK
        let note = Rect { left: area.left + 4, top: area.bottom + NOTE.0, right: area.right - 4, bottom: area.bottom + NOTE.0 + NOTE.1 };
        write(dc, normal, note, MUTED, "Jedes Programm fragt einmal. Solange eins zuhört, siehst du in der Leiste ein Mikrofon. Vergisst du eine Antwort, fragt es beim nächsten Mal neu.", 0x10);
    }
}
struct Wish {
    window: u64,
    path: String,
    action: u32,
}
unsafe extern "system" fn work(wish: u64) -> u32 {
    let wish = Box::from_raw(wish as *mut Wish);
    let status = NyuMicrophone(wish.action, wish.path.as_ptr().cast_mut(), wish.path.len() as u32, null_mut());
    PostMessageW(wish.window, ANSWERED, status.0.into(), 0);
    0
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let page = &mut app.hearing;
    let (Do::Turn(at) | Do::Forget(at)) = what;
    let Some((path, yes)) = page.all.get(at).filter(|_| !page.asking) else { return };
    let action = match what {
        Do::Forget(_) => HEAR_FORGET,
        _ if *yes => HEAR_NO,
        _ => HEAR_YES,
    };
    page.asking = disk::thread(work, Wish { window, path: path.clone(), action });
    if !page.asking {
        complain(window, Err("Das lässt sich gerade nicht ändern."));
    }
}
pub unsafe fn answered(window: u64, status: Status) {
    let Some(app) = app(window) else { return };
    app.hearing.asking = false;
    settle(window);
    // Ein Nein auf der Karte ist kein Fehler, und vergessen kann die Antwort inzwischen auch sein.
    complain(window, match status {
        Status::SUCCESS | Status::ACCESS_DENIED | Status::CANCELLED | Status::OBJECT_NAME_NOT_FOUND => Ok(()),
        _ => Err("Das ließ sich gerade nicht ändern."),
    });
}
/// Liest die Liste neu. An der Stelle unter der Maus kann jetzt ein anderes Programm stehen.
pub unsafe fn settle(window: u64) {
    let Some(app) = app(window) else { return };
    if !app.hearing.refresh() || app.page != MICROPHONE {
        return;
    }
    let paths = app.hearing.paths();
    app.network.look_at(window, &paths);
    app.hot = None;
    if !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
        app.focus = app.home();
    }
    scroll(window, 0);
    repaint(window);
}
