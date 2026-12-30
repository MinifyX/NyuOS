// SPDX-License-Identifier: GPL-2.0-or-later
//! „Anmelden“ unter „Konto“: womit man sich ausweist. Und „Bestätigen“ unter „Datenschutz & Sicherheit“: was wie bestätigt wird.
//! Eine PIN tippt niemand hier, sondern auf einer Karte des Kernels. Dieses Programm bekommt sie nie zu sehen.
use crate::{account, accounts::{change, Accounts}, look::TITLE, taskbar, *};
use grafik::{sign::{self, Stroke}, NORMAL};
use nt::account::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Pin,
    RemovePin,
    Password,
    /// Wie ein Administrator Rechte gibt
    Proving,
    /// Ob nach der PIN noch die Eingabetaste kommt
    Enter,
    /// Ob am Ring steht, wie viele Ziffern schon getippt sind
    Count,
}
const KINDS: [&str; 2] = ["Klick", "PIN oder Kennwort"];
const ALWAYS: &str = "Immer so";

#[derive(Default)]
pub struct Page {
    accounts: Accounts,
    counts: bool,
}
impl Page {
    pub fn refresh(&mut self) -> bool {
        let (new, counts) = (Accounts::read(), crate::lock::Choice::load().counts());
        let changed = new != self.accounts || counts != self.counts;
        (self.accounts, self.counts) = (new, counts);
        changed
    }
    fn has_password(&self) -> bool {
        self.accounts.own().is_some_and(|own| own.secret)
    }
    fn text(&self, what: Do) -> &'static str {
        match what {
            Do::Pin if self.accounts.pin.is_none() => "Einrichten",
            Do::RemovePin => "Entfernen",
            Do::Password if !self.has_password() => "Setzen",
            Do::Proving => KINDS[usize::from(self.accounts.proving)],
            _ => "Ändern",
        }
    }
    /// Zeichen, Name, Erklärung und was rechts geht, von rechts nach links. Ohne Knopf steht dort, warum.
    fn ways(&self) -> [(&'static [Stroke], &'static str, String, &'static [Do]); 5] {
        let own = self.accounts.own();
        let (pin, pins): (_, &[Do]) = match self.accounts.pin {
            Some((count, digits)) => (format!("{count} {}, gilt nur auf diesem PC", if digits { "Ziffern" } else { "Zeichen" }), &[Do::Pin, Do::RemovePin]),
            None if self.has_password() => ("Kürzer als das Kennwort, gilt nur auf diesem PC".into(), &[Do::Pin]),
            None => ("Setze zuerst ein Kennwort".into(), &[]),
        };
        let password = match own.map(|own| (own.secret, &own.since)) {
            Some((true, Some(since))) => format!("Geht immer. Zuletzt geändert am {since}"),
            Some((true, None)) => "Geht immer".into(),
            _ => "Noch keins, jeder kann sich hier anmelden".into(),
        };
        [(sign::PIN, "PIN", pin, pins), (sign::FINGER, "Finger", "NyuOS kann noch keine Fingerabdruck-Leser".into(), &[]), (sign::FACE, "Gesicht", "NyuOS kann noch keine Infrarotkameras".into(), &[]),
            (sign::KEY, "Sicherheitsschlüssel", "NyuOS kann noch keine FIDO2-Schlüssel".into(), &[]), (sign::KEYBOARD, "Kennwort", password, &[Do::Password])]
    }
    /// Die Karte oben und die darunter
    fn cards(page: usize, client: &Rect, scroll: i32) -> [Rect; 2] {
        let (left, width) = (side(client) + EDGE, client.right - side(client) - 2 * EDGE);
        if page == PROVE {
            let card = Rect::sized(left, HEAD + TITLE - 8 - scroll, width, RULE);
            return [card, Rect { top: card.bottom + 10, bottom: card.bottom + 74, ..card }];
        }
        let ways = Rect::sized(left, HEAD - scroll, width, 5 * RULE);
        [ways, Rect { top: ways.bottom + 22 + TITLE, bottom: ways.bottom + 22 + TITLE + 4 * RULE, ..ways }]
    }
    pub fn bottom(page: usize, client: &Rect, scroll: i32) -> i32 {
        Self::cards(page, client, scroll)[1].bottom
    }
    pub fn items(&self, page: usize, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let [card, other] = Self::cards(page, client, scroll);
        let place = |row: i32, right: i32, what: Do, more: i32| {
            let width = NORMAL.width(self.text(what), 14) + more;
            Rect::sized(right - width, card.top + RULE * row + 14, width, 32)
        };
        if page == PROVE {
            return vec![(place(0, card.right - TILE_GAP, Do::Proving, 44), Action::SignIn(Do::Proving))];
        }
        let mut items = Vec::new();
        for (row, way) in self.ways().iter().enumerate() {
            let mut right = card.right - TILE_GAP;
            for &what in way.3 {
                let area = place(row as i32, right, what, 28);
                right = area.left - 8;
                items.push((area, Action::SignIn(what)));
            }
        }
        if self.has_digits() {
            items.extend([Do::Enter, Do::Count].into_iter().zip(0..).map(|(what, row)| (Rect::sized(other.right - TILE_GAP - 44, other.top + RULE * row + 18, 44, 24), Action::SignIn(what))));
        }
        items
    }
    fn has_digits(&self) -> bool {
        self.accounts.pin.is_some_and(|pin| pin.1)
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let (normal, [card, other]) = (GetStockObject(17), Self::cards(app.page, client, app.scroll));
        let items = self.items(app.page, client, app.scroll);
        crate::card(dc, &card);
        if app.page == PROVE {
            write(dc, section, Rect { top: card.top - TITLE, bottom: card.top - 6, ..card }, INK, "System", LINE);
            for (area, action) in items {
                label(dc, &card, "Administratorrechte", "Für Administratoren", area.width() + 12);
                taskbar::paint_choice(app, dc, &area, action, self.text(Do::Proving));
            }
            let about = "„PIN oder Kennwort“ heißt: was du unter „Konto › Anmelden“ eingerichtet hast. Wer kein Kennwort hat, bestätigt weiter mit einem Klick, und wer kein Administrator ist, braucht immer PIN oder Kennwort von einem.";
            // DT_WORDBREAK
            return write(dc, normal, Rect { left: other.left + 2, ..other }, MUTED, about, 0x10);
        }
        for (row, (strokes, name, about, does)) in (0..).zip(self.ways()) {
            let area = Rect { top: card.top + RULE * row, bottom: card.top + RULE * (row + 1), ..card };
            if row > 0 {
                fill(dc, &Rect::new(area.left + TILE_GAP, area.top, area.right - TILE_GAP, area.top + 1), color(HAIRLINE));
            }
            let tile = Rect::sized(area.left + TILE_GAP, area.top + 12, 36, 36);
            round(dc, &tile, 10, color(ELEVATED), color(ELEVATED));
            face::icon(dc, &tile.grown(-8), strokes, if does.is_empty() { MUTED } else { INK }, ELEVATED);
            let room = does.iter().map(|&what| NORMAL.width(self.text(what), 14) + 36).sum::<i32>();
            label(dc, &Rect { left: tile.right - TILE_GAP + 14, ..area }, name, &about, room + 8);
        }
        for (area, action) in items {
            if let Action::SignIn(what @ (Do::Pin | Do::RemovePin | Do::Password)) = action {
                app.button(dc, &area, action, self.text(what));
            }
        }
        write(dc, section, Rect { top: other.top - TITLE, bottom: other.top - 6, ..other }, INK, "Sperren", LINE);
        crate::card(dc, &other);
        let quick = ("PIN ohne Eingabetaste", if self.has_digits() { "Mit der letzten Ziffer geht es auf" } else { "Dafür brauchst du eine PIN aus Ziffern" });
        let count = ("Ziffern am Ring mitzählen", if self.has_digits() { "Beim Entsperren steht die Zahl an seiner Spitze" } else { "Dafür brauchst du eine PIN aus Ziffern" });
        for (row, (name, about)) in [quick, count, ("PIN nach dem Einschalten", "Erst nach dem Kennwort"), ("Nach mehreren falschen Versuchen", "NyuOS wartet immer länger")].into_iter().enumerate() {
            let area = Rect { top: other.top + RULE * row as i32, bottom: other.top + RULE * (row as i32 + 1), ..other };
            if row > 0 {
                fill(dc, &Rect::new(area.left + TILE_GAP, area.top, area.right - TILE_GAP, area.top + 1), color(HAIRLINE));
            }
            let wide = NORMAL.width(ALWAYS, 14) + 12;
            label(dc, &area, name, about, wide);
            if row < 2 {
                let (what, on) = if row == 0 { (Do::Enter, !self.accounts.enter) } else { (Do::Count, self.counts) };
                if self.has_digits() {
                    app.switch(dc, &Rect::sized(area.right - TILE_GAP - 44, area.top + 18, 44, 24), Action::SignIn(what), on);
                }
                continue;
            }
            write(dc, normal, Rect { left: area.right - TILE_GAP - wide, right: area.right - TILE_GAP, ..area }, MUTED, ALWAYS, LINE | 2);
        }
    }
    /// Fragt der Kernel nach, dauert der Aufruf, bis die Karte weg ist.
    unsafe fn act(&self, window: u64, area: &Rect, what: Do) -> Result<(), String> {
        let id = self.accounts.own().map_or(0, |own| own.id);
        match what {
            Do::Pin => change(ACCOUNT_PIN, id, ""),
            Do::RemovePin => change(ACCOUNT_PIN_REMOVE, id, ""),
            Do::Password => Ok(()),
            Do::Enter => change(ACCOUNT_ENTER, id, if self.accounts.enter { "0" } else { "1" }),
            Do::Count => {
                let mut choice = crate::lock::Choice::load();
                choice.look.flags ^= nt::lock::LOCK_COUNT;
                if !choice.save() {
                    return Err("Das ließ sich nicht speichern.".into());
                }
                choice.apply().map_err(String::from)
            }
            Do::Proving => match taskbar::choose_from(window, area, &KINDS, Some(usize::from(self.accounts.proving))) {
                Some(at) if (at == 1) != self.accounts.proving => change(ACCOUNT_PROVING, at as u32, ""),
                _ => Ok(()),
            },
        }
    }
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let Some(area) = app.items(&size(window)).into_iter().find(|item| item.1 == Action::SignIn(what)).map(|item| item.0) else { return };
    if what == Do::Password {
        // Derselbe Dialog wie für die anderen Konten
        app.account.refresh();
        let id = app.signin.accounts.own().map_or(0, |own| own.id);
        app.account.act(window, account::Do::Password(id));
    } else if let Some(message) = app.signin.act(window, &area, what).err().filter(|message| !message.is_empty()) {
        MessageBoxW(window, wide(&message).as_ptr(), wide(NAME).as_ptr(), 0x30);
    }
    if let Some(app) = self::app(window) {
        if what == Do::Count {
            // Die Seite „Sperrbild“ kennt sonst noch den alten Stand und schriebe ihn zurück.
            app.lock = crate::lock::Page::new();
        }
        app.signin.refresh();
    }
    scroll(window, 0);
    repaint(window);
}
