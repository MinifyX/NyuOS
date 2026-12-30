// SPDX-License-Identifier: GPL-2.0-or-later
//! Auf der Seite „Netzwerk“: wie sich der PC in fremden Netzen zeigt, und ob etwas darauf hindeutet, dass jemand mithört. Beides weiß der
//! Kernel. Eine andere Wahl bestätigt der Benutzer auf einer Karte.
use crate::{label, mark, network::{whole, Do}, taskbar::line, *};
use grafik::{sign::{self, Stroke}, NORMAL};
use nt::net::*;

/// Platz für eine Überschrift über einer Karte und eine Zeile
const TITLE: i32 = 60;
const ROW: i32 = 60;
/// Die Zeile ganz oben, wenn etwas auffällt, mit den Knöpfen
const ALERT: i32 = 108;
const MARK: i32 = 36;
const TEXT: i32 = TILE_GAP + MARK + 14;
/// Etwas stimmt nicht, muss aber kein Angriff sein.
const WARN: u32 = 0xc8720e;
const WARN_INK: u32 = 0xa85800;
const GOOD_INK: u32 = 0x17795a;
const CHOICES: [&str; 3] = ["Automatisch", "Erkennbar", "Unerkannt"];
const SHORT: [&str; 3] = ["Auto", "Erkennbar", "Unerkannt"];
/// Was die Wahl heißt, sagt auch die Zeile: Erkennbar mit fester Adresse und Namen, unerkannt mit täglich neuer Adresse ohne Namen.
/// Schmaler passen die langen Namen nicht neben den Text.
const WIDE: i32 = 540;
const WORDS: [&str; 3] = ["automatisch", "echt", "zufaellig"];

/// Was gerade gilt
#[derive(Clone, Default, PartialEq)]
pub struct State {
    /// Für dieses Netz, sobald es erkannt ist, und für alle anderen
    here: Option<u32>,
    all: u32,
    named: bool,
    /// Zeigt sich der PC mit einer zufälligen Adresse?
    masked: bool,
    signs: u32,
    online: bool,
    names: [u32; 2],
    gateway: u32,
}
impl From<&NetworkInfo> for State {
    fn from(info: &NetworkInfo) -> Self {
        State { here: (info.kind != 0).then_some(info.choice), all: info.choice_all, named: info.named != 0, masked: info.mac != info.real, signs: info.signs, online: info.ip != 0, names: info.names, gateway: info.gateway }
    }
}
/// Das wichtigste Anzeichen zuerst
const SIGNS: [(u32, &str, &str); 6] = [
    (SIGN_ROUTERS, "Zwei Geräte geben sich als Router aus", "Eines davon könnte mitlesen. Trenne dich, wenn du hier etwas Wichtiges vorhast."),
    (SIGN_ROUTER, "Ein anderer Router antwortet", "Das Gerät, über das deine Daten laufen, hat mitten in der Verbindung gewechselt."),
    (SIGN_SERVERS, "Zwei Geräte verteilen Adressen", "Ein zweites Gerät will bestimmen, welchen Weg deine Daten nehmen."),
    (SIGN_NAMES, "Fremder Nameserver", "Dieses Netz nennt plötzlich einen Nameserver im Internet, den es vorher nicht gab."),
    (SIGN_PROXY, "Vermittler für Webseiten", "Deine Webseiten sollen über einen fremden Rechner laufen."),
    (SIGN_ROOT, "Neues Stammzertifikat", "Wer es hinzugefügt hat, kann verschlüsselte Seiten mitlesen. In Firmen ist das manchmal gewollt."),
];
/// Karten auf der Seite: die Wahl und die Anzeichen
struct Places {
    choice: Rect,
    watch: Rect,
    top: Rect,
}
impl State {
    fn sign(&self) -> Option<&'static (u32, &'static str, &'static str)> {
        SIGNS.iter().find(|sign| self.signs & sign.0 != 0)
    }
    fn places(&self, client: &Rect, above: i32) -> Places {
        let choice = whole(client, above + TITLE, ROW * if self.here.is_some() { 2 } else { 1 });
        let head = if self.sign().is_some() { ALERT } else { ROW };
        let watch = whole(client, choice.bottom + TITLE, head + 3 * ROW);
        Places { choice, watch, top: Rect { bottom: watch.top + head, ..watch } }
    }
    pub fn bottom(&self, client: &Rect, above: i32) -> i32 {
        self.places(client, above).watch.bottom
    }
    fn segments(row: &Rect) -> Vec<Rect> {
        let names = if row.width() < WIDE { SHORT } else { CHOICES };
        let mut left = row.right - TILE_GAP - 3 - names.iter().map(|name| NORMAL.width(name, 14) + 26).sum::<i32>();
        names.iter().map(|name| {
            let area = Rect::sized(left, row.top + 16, NORMAL.width(name, 14) + 26, 28);
            left = area.right;
            area
        }).collect()
    }
    /// Eine Zeile für dieses Netz, eine für alle anderen (`true`)
    fn rows(&self, card: &Rect) -> Vec<(Rect, bool, u32)> {
        let row = |at: i32| Rect::sized(card.left, card.top + ROW * at, card.width(), ROW);
        match self.here {
            Some(here) => vec![(row(0), false, here), (row(1), true, self.all)],
            None => vec![(row(0), true, self.all)],
        }
    }
    pub fn items(&self, client: &Rect, above: i32, asking: bool) -> Vec<(Rect, Action)> {
        let places = self.places(client, above);
        let mut items = Vec::new();
        if !asking {
            for (row, all, _) in self.rows(&places.choice) {
                items.extend((0..).zip(Self::segments(&row)).map(|(at, area)| (area, Action::Network(Do::Mac(all, at)))));
            }
        }
        if self.sign().is_some() {
            let button = |left: i32, width: i32| Rect::sized(places.top.left + left, places.top.bottom - 44, width, 32);
            if self.online {
                items.push((button(TEXT, 100), Action::Network(Do::Leave)));
            }
            items.push((button(if self.online { TEXT + 108 } else { TEXT }, 112), Action::Network(Do::Details)));
        }
        items
    }
    /// Je Zeile ein Zeichen, worum es geht, was gerade gilt, und die Anzeichen, die dazugehören
    fn checks(&self) -> [(&'static [Stroke], &'static str, String, u32); 3] {
        let own = |ip: u32| ip >> 24 == 10 || ip >> 20 == 0xac1 || ip >> 16 == 0xc0a8;
        let names = match self.names[0] {
            _ if !self.online => "Gerade nicht verbunden".into(),
            0 => "Keiner eingetragen".into(),
            ip if ip == self.gateway => "Das macht dein Router.".into(),
            ip if own(ip) => {
                let [a, b, c, d] = ip.to_be_bytes();
                format!("Eigener Server {a}.{b}.{c}.{d}, das ist in Ordnung")
            }
            _ => "Nichts Auffälliges".into(),
        };
        [(sign::NET, "Router", if self.online { "Immer dasselbe Gerät" } else { "Gerade nicht verbunden" }.into(), SIGN_ROUTERS | SIGN_ROUTER),
            (sign::LIST, "Nameserver und Verteiler der Adressen", names, SIGN_SERVERS | SIGN_NAMES),
            (sign::KEY, "Stammzertifikate und Proxy", "Nichts dazugekommen".into(), SIGN_PROXY | SIGN_ROOT)]
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, above: i32, section: u64) {
        let (normal, places) = (GetStockObject(17), self.places(client, above));
        if places.watch.bottom < 0 || places.choice.top - TITLE > client.bottom {
            return;
        }
        let caption = |card: &Rect, text: &str| write(dc, section, Rect { top: card.top - 38, bottom: card.top - 12, ..*card }, INK, text, LINE);
        let badge = |row: &Rect, strokes: &'static [Stroke], tone: u32| mark(dc, strokes, &Rect::sized(row.left + TILE_GAP, row.top + 12, MARK, MARK), tone, SURFACE);
        let text = |row: &Rect| Rect { left: row.left + TEXT - TILE_GAP, ..*row };
        let green = page_color(NETWORK);

        caption(&places.choice, "Unerkannt in fremden Netzen");
        card(dc, &places.choice);
        for (row, all, choice) in self.rows(&places.choice) {
            if row.top > places.choice.top {
                line(dc, &row);
            }
            let segments = Self::segments(&row);
            let (name, about) = match (all, choice) {
                (false, _) => ("Dieses Netz", match (self.online, self.masked, self.named) {
                    (false, ..) => "Gerade nicht verbunden",
                    (_, true, _) => "Erkennt dich nicht wieder",
                    (.., true) => "Kennt Adresse und Name",
                    _ => "Kennt nur die Adresse",
                }),
                (_, MAC_REAL) => ("Alle anderen Netze", "Erkennen dich immer"),
                (_, MAC_RANDOM) => ("Alle anderen Netze", "Erkennen dich nie wieder"),
                _ => ("Alle anderen Netze", "Nur private erkennen dich"),
            };
            badge(&row, if all { sign::LIST } else { sign::FACE }, page_color(if all { SOUND } else { ACCOUNT }));
            label(dc, &text(&row), name, about, row.right - TILE_GAP - segments[0].left + 12);
            round(dc, &segments[0].join(&segments[2]).grown(3), CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
            let names = if row.width() < WIDE { SHORT } else { CHOICES };
            for (at, area) in (0..).zip(segments) {
                app.segment(dc, &area, Action::Network(Do::Mac(all, at)), at == choice, names[at as usize]);
            }
        }

        caption(&places.watch, "Hört jemand mit?");
        card(dc, &places.watch);
        match self.sign() {
            None if !self.online => {
                badge(&places.top, sign::SHIELD, green);
                label(dc, &text(&places.top), "Gerade nicht verbunden", "Sobald du im Netz bist, passt NyuOS auf.", 0);
            }
            None => {
                badge(&places.top, sign::SHIELD, green);
                label(dc, &text(&places.top), "Niemand hört mit", "Nichts Auffälliges gefunden. Wer nur still mitliest, hinterlässt aber keine Spuren.", 0);
            }
            Some((_, name, about)) => {
                badge(&places.top, sign::WARNING, WARN);
                let area = Rect { left: places.top.left + TEXT, right: places.top.right - TILE_GAP, ..places.top };
                write(dc, normal, Rect { top: area.top + 10, bottom: area.top + 31, ..area }, WARN_INK, name, LINE);
                write(dc, normal, Rect { top: area.top + 30, bottom: area.top + 50, ..area }, MUTED, about, LINE);
            }
        }
        for (at, (strokes, name, about, signs)) in (0..).zip(self.checks()) {
            let row = Rect::sized(places.watch.left, places.top.bottom + ROW * at, places.watch.width(), ROW);
            line(dc, &row);
            let sign = SIGNS.iter().find(|sign| sign.0 & signs & self.signs != 0);
            let (tone, ink, word) = if sign.is_some() { (WARN, WARN_INK, "Auffällig") } else { (green, GOOD_INK, "In Ordnung") };
            badge(&row, strokes, tone);
            // Ohne Netz gibt es bei Router und Nameserver nichts zu prüfen.
            if !self.online && sign.is_none() && signs & SIGN_ROOT == 0 {
                label(dc, &text(&row), name, &about, 0);
                continue;
            }
            let width = NORMAL.width(word, 14) + 2;
            label(dc, &text(&row), name, sign.map_or(&about, |sign| sign.1), width + 34);
            write(dc, normal, Rect { left: row.right - TILE_GAP - width, right: row.right - TILE_GAP, ..row }, ink, word, LINE | 2);
            face::icon(dc, &Rect::sized(row.right - TILE_GAP - width - 24, row.top + 22, 16, 16), if sign.is_some() { sign::WARNING } else { sign::CHECK }, ink, SURFACE);
        }
        for (area, action) in self.items(client, above, app.asking) {
            match action {
                Action::Network(Do::Leave) => strong(dc, &area, WARN_INK, app.hot == Some(action) || app.keys && app.focus == action, "Trennen"),
                Action::Network(Do::Details) => app.button(dc, &area, action, "Einzelheiten"),
                _ => {}
            }
        }
    }
}
/// Was der Kernel für eine Wahl hören will
pub fn wish(all: bool, choice: u32) -> String {
    format!("{} {}", if all { "alle" } else { "hier" }, WORDS[choice as usize % 3])
}
