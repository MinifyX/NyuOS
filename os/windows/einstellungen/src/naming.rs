// SPDX-License-Identifier: GPL-2.0-or-later
//! Auf „Über dieses System“: wie der PC heißt und wer das sieht. Geprüft und gespeichert wird der Name im Kernel, er gilt sofort. Wer kein
//! Administrator ist, bestätigt auf einer Karte.
use crate::{app, complain, disk, label, mark, network::whole, repaint, scroll, taskbar::line, *};
use client::ntdll::*;
use grafik::{sign, NORMAL};
use netz::computer::{is_valid, numbered, short, LONGEST, SUGGESTIONS};
use nt::{net::*, Status};

/// Der Kernel hat geantwortet, dabei steht der Status.
pub const RENAMED: u32 = 0x8017;
pub const FIELD: u64 = 13;
const TITLE: i32 = 32;
const GAP: i32 = 20;
/// Zeichen am Anfang einer Zeile und wo der Text daneben anfängt
const MARK: i32 = 36;
const TEXT: i32 = TILE_GAP + MARK + 14;
const BUTTON: i32 = 116;
const CHIP: i32 = 30;
const ROW: i32 = 62;
/// So viele Vorschläge stehen da, dazu kommen einer mit Nummer und „Andere“.
const FEW: usize = 3;
const RULES: &str = "Erlaubt sind Buchstaben ohne Umlaute, Ziffern und Bindestriche.";

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Take,
    Suggest(usize),
    Others,
    Net,
}
pub struct Page {
    field: u64,
    /// So heißt der PC gerade.
    name: String,
    /// Zeigt er den Namen in diesem Netz?
    named: bool,
    ideas: Vec<String>,
    first: usize,
    asking: bool,
}
struct Wish {
    window: u64,
    text: Vec<u16>,
}
struct Places {
    card: Rect,
    field: Rect,
    button: Rect,
    /// Was der Name bedeutet
    hint: Rect,
    chips: Vec<Rect>,
    rules: Rect,
    seen: Rect,
}

unsafe extern "system" fn work(wish: u64) -> u32 {
    let wish = Box::from_raw(wish as *mut Wish);
    let status = NyuChangeFirewall(wish.text.as_ptr(), wish.text.len() as u64 - 1, NETWORK_NAME);
    PostMessageW(wish.window, RENAMED, status.0.into(), 0);
    0
}
impl Page {
    pub unsafe fn new(window: u64) -> Self {
        // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
        let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, FIELD, 0, 0);
        SendMessageW(field, 0x30, GetStockObject(17), 0);
        // EM_SETLIMITTEXT, EM_SETCUEBANNER
        SendMessageW(field, 0xc5, LONGEST as u64, 0);
        SendMessageW(field, 0x1501, 1, wide("Zum Beispiel Wohnzimmer").as_ptr() as i64);
        Page { field, name: String::new(), named: false, ideas: Vec::new(), first: 0, asking: false }
    }
    unsafe fn look(&mut self) {
        let mut info = NetworkInfo::default();
        NyuQueryNetwork(&mut info);
        (self.name, self.named) = (info.computer().into(), info.named != 0 && info.ip != 0);
    }
    pub unsafe fn open(&mut self) {
        self.look();
        self.first = client::kernel32::GetTickCount64() as usize % SUGGESTIONS.len();
        self.suggest();
        SetWindowTextW(self.field, wide(&self.name).as_ptr());
    }
    unsafe fn suggest(&mut self) {
        let others = (0..SUGGESTIONS.len()).map(|at| SUGGESTIONS[(self.first + at) % SUGGESTIONS.len()]);
        self.ideas = others.filter(|name| !name.eq_ignore_ascii_case(&self.name)).take(FEW).map(String::from).collect();
        self.ideas.push(numbered((client::kernel32::GetTickCount64() as u32).wrapping_mul(0x9e37_79b1) >> 7));
    }
    pub fn is_field(&self, field: u64) -> bool {
        field == self.field
    }
    unsafe fn text(&self) -> String {
        String::from_utf16_lossy(&window_text(self.field)).trim().into()
    }
    fn places(&self, client: &Rect, top: i32) -> Places {
        let top = top + TITLE;
        let outer = whole(client, top, 0);
        let (left, right) = (outer.left + TEXT, outer.right - TILE_GAP);
        // Im schmalen Fenster steht der Knopf unter dem Feld.
        let beside = right - left >= 380;
        let field = Rect::new(left, top + 19, if beside { right - BUTTON - 10 } else { right }, top + 51);
        let button = if beside { Rect::new(right - BUTTON, field.top, right, field.bottom) } else { Rect::sized(left, field.bottom + 10, BUTTON, 32) };
        let hint = Rect::new(left, button.bottom + 6, right, button.bottom + 28);
        let (mut x, mut y) = (left, hint.bottom + 8);
        let chips = self.ideas.iter().map(|idea| &idea[..]).chain(["Andere"]).map(|text| {
            let width = NORMAL.width(text, 14) + 28;
            if x > left && x + width > right {
                (x, y) = (left, y + CHIP + 8);
            }
            let chip = Rect::sized(x, y, width, CHIP);
            x = chip.right + 8;
            chip
        }).collect();
        let rules = Rect::new(outer.left, y + CHIP + 14, outer.right, y + CHIP + 14 + 46);
        let card = Rect { bottom: rules.bottom, ..outer };
        Places { card, field, button, hint, chips, rules, seen: whole(client, card.bottom + GAP + TITLE, ROW) }
    }
    /// Bis hierhin reichen beide Karten, wenn sie bei `top` anfangen.
    pub fn bottom(&self, client: &Rect, top: i32) -> i32 {
        self.places(client, top).seen.bottom
    }
    pub fn items(&self, client: &Rect, top: i32) -> Vec<(Rect, Action)> {
        let places = self.places(client, top);
        let mut items = Vec::new();
        if !self.asking {
            items.push((places.button, Action::Naming(Do::Take)));
        }
        let chips = places.chips.len() - 1;
        items.extend(places.chips.iter().enumerate().map(|(at, &chip)| (chip, Action::Naming(if at == chips { Do::Others } else { Do::Suggest(at) }))));
        items.push((Rect::sized(places.seen.right - TILE_GAP - 100, places.seen.top + 15, 100, 32), Action::Naming(Do::Net)));
        items
    }
    pub unsafe fn arrange(&self, client: &Rect, top: i32, shown: bool) {
        let area = self.places(client, top).field;
        // SWP_NOZORDER, SWP_NOACTIVATE und Zeigen oder Verstecken
        SetWindowPos(self.field, 0, area.left, area.top, area.width(), area.height(), if shown { 0x54 } else { 0x94 });
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, top: i32, section: u64) {
        let (normal, places) = (GetStockObject(17), self.places(client, top));
        let caption = |card: &Rect, text: &str| write(dc, section, Rect { top: card.top - TITLE, bottom: card.top - 6, ..*card }, INK, text, LINE);
        caption(&places.card, "Name dieses PCs");
        card(dc, &places.card);
        mark(dc, sign::PEN, &Rect::sized(places.card.left + TILE_GAP, places.field.top - 2, MARK, MARK), page_color(ABOUT), SURFACE);
        let text = self.text();
        let (ink, hint) = match () {
            _ if text == self.name => (MUTED, format!("Im Netz heißt er {}.", short(&self.name))),
            _ if is_valid(&text) => (MUTED, format!("Im Netz heißt er dann {}. Der Name gilt sofort, ohne Neustart.", short(&text))),
            _ if text.is_empty() => (MUTED, "Gib einen Namen ein, oder nimm einen Vorschlag.".into()),
            _ => (DANGER, "So kann der PC nicht heißen.".into()),
        };
        write(dc, normal, places.hint, ink, &hint, LINE);
        line(dc, &places.rules);
        face::icon(dc, &Rect::sized(places.rules.left + TILE_GAP + 10, places.rules.top + 15, 16, 16), sign::SHIELD, MUTED, SURFACE);
        write(dc, normal, Rect { left: places.rules.left + TEXT, right: places.rules.right - TILE_GAP, ..places.rules }, MUTED, RULES, LINE);

        caption(&places.seen, "Wer sieht den Namen?");
        card(dc, &places.seen);
        mark(dc, sign::NET, &Rect::sized(places.seen.left + TILE_GAP, places.seen.top + (ROW - MARK) / 2, MARK, MARK), page_color(NETWORK), SURFACE);
        let now = if self.named { "Dieses Netz kennt ihn. In öffentlichen Netzen nennt sich der PC nicht." } else { "In öffentlichen Netzen nennt sich der PC nicht." };
        label(dc, &Rect { left: places.seen.left + TEXT - TILE_GAP, ..places.seen }, "Nur Netze, denen du vertraust", now, 112);

        for (area, action) in self.items(client, top) {
            let Action::Naming(what) = action else { continue };
            let (hot, focus) = (app.hot == Some(action), app.keys && app.focus == action);
            match what {
                Do::Take if text != self.name && is_valid(&text) => strong(dc, &area, page_color(ABOUT), hot || focus, "Umbenennen"),
                Do::Take => app.button(dc, &area, action, "Umbenennen"),
                Do::Net => app.button(dc, &area, action, "Netzwerk"),
                Do::Suggest(_) | Do::Others => {
                    round(dc, &area, CHIP / 2, color(if hot { BORDER } else { ELEVATED }), color(if focus { INK } else if hot { BORDER } else { ELEVATED }));
                    write(dc, normal, area, INK, if let Do::Suggest(at) = what { &self.ideas[at] } else { "Andere" }, LINE | 1);
                }
            }
        }
    }
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let page = &mut app.naming;
    let mut result = Ok(());
    match what {
        Do::Net => return crate::act(window, Action::Page(NETWORK)),
        Do::Others => {
            page.first += FEW;
            page.suggest();
        }
        Do::Suggest(at) => {
            if let Some(idea) = page.ideas.get(at) {
                SetWindowTextW(page.field, wide(idea).as_ptr());
            }
        }
        // Die Tastatur erreicht den Knopf auch, während die Karte noch offen ist.
        Do::Take if page.asking => {}
        Do::Take => {
            let text = page.text();
            if text == page.name {
            } else if is_valid(&text) {
                page.asking = disk::thread(work, Wish { window, text: wide(&text) });
            } else {
                result = Err("Der Name darf nur Buchstaben ohne Umlaute, Ziffern und Bindestriche haben, am Rand keinen Bindestrich, und nicht nur aus Ziffern bestehen.");
            }
        }
    }
    repaint(window);
    complain(window, result);
}
pub unsafe fn answered(window: u64, status: Status) {
    let Some(app) = app(window) else { return };
    app.naming.asking = false;
    app.naming.look();
    app.naming.suggest();
    app.arrange(window, &size(window));
    scroll(window, 0);
    repaint(window);
    // Ein Nein auf der Karte ist kein Fehler.
    complain(window, match status {
        Status::SUCCESS | Status::ACCESS_DENIED | Status::CANCELLED => Ok(()),
        Status::OBJECT_NAME_INVALID => Err("So kann der PC nicht heißen."),
        _ => Err("Der Name ließ sich nicht ändern."),
    });
}
