// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Vorlage“: Kürzel wie bei Windows oder wie bei macOS. Vor dem Umstellen steht da, was sich ändert.
use crate::{keymap::{change, chips, chips_width, settle}, network::whole, taskbar::line, *};
use client::shortcuts::{is_apple, layout, Shortcuts};
use nt::{keyboard::{Layout, LAYOUTS}, shortcut::{Act, Keys, Template, What, CONTROL, SHORTCUT_TEMPLATE, START}};

const ROW: i32 = 48;
const TITLE: i32 = 32;
/// Darunter stehen die beiden Plätze für ⌘ unter der Frage.
const NARROW: i32 = 560;
const SPOTS: [(&str, bool); 2] = [("Alt, neben der Leertaste", true), ("Starttaste", false)];
/// Woran man den Unterschied sieht. `None` ist Kopieren, das liegt fest.
const SHOWN: [(&str, Option<Act>); 5] = [("Kopieren", None), ("Fenster wechseln", Some(Act::Switch)), ("Programm beenden", Some(Act::Quit)), ("Suchen", Some(Act::Search)), ("Sperren", Some(Act::Lock))];

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    /// `true`: macOS
    Pick(bool),
    /// ⌘ auf Alt oder auf die Starttaste
    Spot(bool),
    Leave,
    Take,
}
pub struct Page {
    known: Shortcuts,
    layout: &'static Layout,
    apple: bool,
    pick: Template,
    font: u64,
}
struct Places {
    rows: [Rect; 2],
    spot: Option<(Rect, [Rect; 2])>,
    /// Kopf und Zeilen von „Das ändert sich“
    table: Vec<Rect>,
    buttons: Option<[Rect; 2]>,
    bottom: i32,
}
pub fn name(template: Template) -> &'static str {
    if template.is_mac() { "macOS" } else { "Windows" }
}
impl Page {
    pub unsafe fn new() -> Self {
        Page { known: Shortcuts::default(), layout: &LAYOUTS[0], apple: false, pick: Template::Windows, font: font(13, 600) }
    }
    pub fn open(&mut self) {
        self.refresh();
        self.pick = self.known.0;
    }
    pub fn refresh(&mut self) -> bool {
        let (known, layout, apple) = (Shortcuts::read(), layout(), is_apple());
        let changed = known != self.known || layout.id != self.layout.id || apple != self.apple;
        (self.known, self.layout, self.apple) = (known, layout, apple);
        changed
    }
    fn places(&self, client: &Rect, scroll: i32) -> Places {
        let first = whole(client, HEAD - scroll, ROW);
        let rows = [first, first.moved(0, ROW)];
        let mut bottom = rows[1].bottom;
        let spot = (self.pick.is_mac() && !self.apple).then(|| {
            let below = first.width() < NARROW;
            let row = whole(client, bottom + 14, if below { RULE + 44 } else { RULE });
            let top = if below { row.top + RULE - 2 } else { row.top + 14 };
            let width = |at: usize| grafik::NORMAL.width(SPOTS[at].0, 14) + 28;
            let left = if below { row.left + TILE_GAP } else { row.right - TILE_GAP - width(0) - width(1) };
            bottom = row.bottom;
            (row, [Rect::sized(left, top, width(0), 32), Rect::sized(left + width(0), top, width(1), 32)])
        });
        let mut table = Vec::new();
        if self.pick.is_mac() != self.known.0.is_mac() {
            let top = bottom + look::REST + TITLE;
            table.push(whole(client, top, 36));
            table.extend((0..SHOWN.len() as i32).map(|at| whole(client, top + 36 + 44 * at, 44)));
            bottom = top + 36 + 44 * SHOWN.len() as i32;
        }
        let buttons = (self.pick != self.known.0).then(|| {
            let take = Rect::sized(first.right - 104, bottom + 14, 104, 32);
            bottom = take.bottom;
            [Rect::sized(take.left - 116, take.top, 108, 32), take]
        });
        Places { rows, spot, table, buttons, bottom }
    }
    pub fn bottom(&self, client: &Rect, scroll: i32) -> i32 {
        self.places(client, scroll).bottom
    }
    pub fn items(&self, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let places = self.places(client, scroll);
        let mut items = vec![(places.rows[0], Do::Pick(false)), (places.rows[1], Do::Pick(true))];
        items.extend(places.spot.into_iter().flat_map(|spot| [(spot.1[0], Do::Spot(SPOTS[0].1)), (spot.1[1], Do::Spot(SPOTS[1].1))]));
        items.extend(places.buttons.into_iter().flat_map(|[leave, take]| [(leave, Do::Leave), (take, Do::Take)]));
        items.into_iter().map(|(area, what)| (area, Action::Template(what))).collect()
    }
    /// Eigene Kürzel, auf deren Tasten bei der neuen Vorlage etwas anderes liegt, und die auf ⌘C und Ähnlichem
    fn trouble(&self) -> (usize, usize) {
        let fixed = self.known.own().filter(|&keys| self.pick.is_fixed(keys)).count();
        let taken = self.known.own().filter(|&keys| self.pick.on(keys).is_some_and(|act| self.known.on(keys) != What::Act(act))).count();
        (taken, fixed)
    }
    /// Womit das jetzt geht, und womit nach dem Umstellen
    fn keys(&self, act: Option<Act>, new: bool) -> Option<Keys> {
        let mac = if new { self.pick } else { self.known.0 }.is_mac();
        match act {
            None => Some(Keys { held: if mac { START } else { CONTROL }, code: b'C' }),
            // Windows kennt nur das Schließen des Fensters.
            Some(act) => {
                let act = if act == Act::Quit && !mac { Act::Close } else { act };
                if new { self.pick.of(act) } else { self.known.of(act) }
            }
        }
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let (places, normal) = (self.places(client, app.scroll), GetStockObject(17));
        card(dc, &places.rows[0].join(&places.rows[1]));
        line(dc, &places.rows[1]);
        for (row, mac) in places.rows.iter().zip([false, true]) {
            let on = self.pick.is_mac() == mac;
            // `radio` zeichnet rechts in seinem Feld.
            app.radio(dc, &Rect { right: row.left + 2 * TILE_GAP + 20, ..*row }, Action::Template(Do::Pick(mac)), on);
            let text = if mac { "macOS" } else { "Windows" };
            write(dc, normal, Rect { left: row.left + TILE_GAP + 32, ..*row }, INK, text, LINE);
            let (own, trouble) = (self.known.own().count(), self.trouble());
            if on && own > 0 && self.pick != self.known.0 {
                let note = match (own, trouble.0 + trouble.1) {
                    (1, 0) => "Dein eigenes Kürzel bleibt".into(),
                    (own, 0) => format!("{own} eigene Kürzel bleiben"),
                    (_, trouble) => format!("{trouble} von {own} eigenen im Weg"),
                };
                write(dc, normal, Rect { left: row.left + 120, right: row.right - TILE_GAP, ..*row }, MUTED, &note, LINE | 2);
            }
        }
        if let Some((row, spots)) = places.spot {
            card(dc, &row);
            label(dc, &Rect { bottom: row.top + RULE, ..row }, "Wo soll ⌘ liegen?", "Nur bei Tastaturen ohne ⌘-Taste", if row.height() > RULE { 0 } else { row.right - spots[0].left });
            let back = spots[0].join(&spots[1]).grown(2);
            round(dc, &back, CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
            for (area, (text, on)) in spots.iter().zip(SPOTS) {
                app.segment(dc, area, Action::Template(Do::Spot(on)), self.pick == Template::Mac(on), text);
            }
        }
        if let [head, rows @ ..] = &places.table[..] {
            write(dc, section, Rect { top: head.top - TITLE, bottom: head.top - 6, ..*head }, INK, "Das ändert sich", LINE);
            card(dc, &head.join(&rows[rows.len() - 1]));
            let columns = [head.left + head.width() * 34 / 100, head.left + head.width() * 69 / 100];
            for (left, text) in columns.into_iter().zip(["Bisher", "Neu"]) {
                write(dc, app.small, Rect { left, ..*head }, MUTED, text, LINE);
            }
            for (row, (text, act)) in rows.iter().zip(SHOWN) {
                line(dc, row);
                write(dc, normal, Rect { left: row.left + TILE_GAP, right: columns[0] - 6, ..*row }, INK, text, LINE);
                for (left, new) in columns.into_iter().zip([false, true]) {
                    let template = if new { self.pick } else { self.known.0 };
                    match self.keys(act, new) {
                        Some(keys) => {
                            let width = chips_width(self.font, (keys, template), self.layout, 24);
                            chips(dc, self.font, (left + width, (row.top + row.bottom) / 2), (keys, template), self.layout, 24);
                        }
                        None => write(dc, app.small, Rect { left, ..*row }, MUTED, "Kein Kürzel", LINE),
                    }
                }
            }
        }
        if let Some([leave, take]) = places.buttons {
            app.button(dc, &leave, Action::Template(Do::Leave), "Abbrechen");
            let action = Action::Template(Do::Take);
            let back = color(if app.hot == Some(action) || app.keys && app.focus == action { MUTED } else { ACCENT });
            round(dc, &take, CONTROL_RADIUS, back, back);
            write(dc, normal, take, ON_ACCENT, "Umstellen", LINE | 1);
        }
    }
}
pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let page = &mut app.template;
    match what {
        Do::Pick(false) => page.pick = Template::Windows,
        // Wo ⌘ schon liegt, bleibt es.
        Do::Pick(true) => if !page.pick.is_mac() {
            page.pick = if page.known.0.is_mac() { page.known.0 } else { Template::Mac(true) };
        },
        Do::Spot(on) => page.pick = Template::Mac(on),
        Do::Leave => return crate::act(window, Action::Page(KEYS)),
        Do::Take => {
            page.refresh();
            let (pick, (taken, fixed)) = (page.pick, page.trouble());
            let lost = if fixed > 0 { "\n\nWas auf ⌘A, C, V, X oder Z liegt, fällt weg. Die gehören den Programmen." } else { "" };
            let mut clean = 0;
            if taken > 0 {
                let count = if taken == 1 { "Ein eigenes Kürzel liegt".into() } else { format!("{taken} eigene Kürzel liegen") };
                let text = format!("{count} auf Tasten, die bei {} etwas anderes tun. Sollen deine bleiben?{lost}", name(pick));
                // MB_YESNOCANCEL, MB_ICONQUESTION
                match MessageBoxW(window, wide(&text).as_ptr(), wide(NAME).as_ptr(), 0x23) {
                    6 => {}
                    7 => clean = 1,
                    _ => return,
                }
            // MB_OKCANCEL, MB_ICONWARNING
            } else if fixed > 0 && MessageBoxW(window, wide(&format!("Auf {} umstellen?{lost}", name(pick))).as_ptr(), wide(NAME).as_ptr(), 0x31) != 1 {
                return;
            }
            let result = change(SHORTCUT_TEMPLATE, pick.number(), clean, "").map_err(|_| "Die Vorlage ließ sich nicht speichern.");
            if result.is_ok() {
                crate::act(window, Action::Page(KEYS));
            }
            return complain(window, result);
        }
    }
    settle(window);
}
