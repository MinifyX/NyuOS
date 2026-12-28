// SPDX-License-Identifier: GPL-2.0-or-later
//! Seiten „Adapter“ und „LAN“: Zustand der Netzwerkkarte und ihre IPv4-Adresse, von selbst oder eingetragen. Geprüft, bestätigt und
//! auf Probe gestellt wird im Kernel, hier stehen nur Anzeige und Wünsche.
use crate::{app, clock, complain, disk, face, label, look::{way, ROW}, network::whole, scroll, taskbar::{self, line}, *};
use client::ntdll::*;
use grafik::{sign, NORMAL};
use netz::manual::{read_ip, write_config};
use nt::{net::*, Status};

/// Der Benutzer hat auf der Karte geantwortet, dabei steht der Status.
pub const ANSWERED: u32 = 0x8016;
const TOP: i32 = 62;
const LINES: i32 = 50;
/// Punkt neben einem Adapter, der noch nicht so weit ist
const WAITS: u32 = 0xe0_8a1e;
const FIELD_WIDTH: i32 = 230;
const NAMES: [&str; 4] = ["IP-Adresse", "Subnetzmaske", "Gateway", "DNS-Server"];
const WAYS: [&str; 2] = ["Automatisch", "Selbst eintragen"];

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    /// Den PC trennen oder verbinden
    Line,
    /// Von selbst oder eingetragen (`true`)
    Own(bool),
    /// In allen Netzen (`true`) oder nur in diesem
    All(bool),
    More,
    Take,
}
pub struct Page {
    info: NetworkInfo,
    fields: [u64; 4],
    own: bool,
    all: bool,
    more: bool,
    /// Die Frage des Systems ist noch offen.
    asking: bool,
    /// Diese Werte gelten gerade auf Probe.
    tried: Option<[u32; 5]>,
    /// Zuletzt hat das Gateway nicht geantwortet.
    silent: bool,
}
struct Wish {
    window: u64,
    text: Vec<u16>,
}

fn dotted(ip: u32) -> String {
    if ip == 0 {
        return "–".into();
    }
    let [a, b, c, d] = ip.to_be_bytes();
    format!("{a}.{b}.{c}.{d}")
}
fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[..bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len())]).into_owned()
}
fn query() -> NetworkInfo {
    let mut info = NetworkInfo::default();
    unsafe { NyuQueryNetwork(&mut info) };
    info
}
/// Alles, was sich für IPv4 eintragen lässt
fn four(info: &NetworkInfo) -> [u32; 5] {
    [info.ip, info.mask, info.gateway, info.names[0], info.names[1]]
}
/// Name dieses Netzes, falls es einen hat
fn net(info: &NetworkInfo) -> String {
    text_of(info.name.as_flattened())
}
fn chip(info: &NetworkInfo) -> String {
    text_of(info.chip.as_flattened())
}
/// Farbe des Punkts und ein Wort dazu
fn stand(info: &NetworkInfo) -> (u32, String) {
    match info {
        NetworkInfo { line: 0, .. } => (MUTED, "Getrennt".into()),
        NetworkInfo { ip: 0, .. } => (WAITS, "Wartet auf eine Adresse".into()),
        _ => (ON, Some(net(info)).filter(|name| !name.is_empty()).unwrap_or_else(|| "Verbunden".into())),
    }
}
/// Für die Zeile auf der Seite „Netzwerk“
pub fn about() -> String {
    let info = query();
    match (info.card, info.own) {
        (0, _) => "Keine Netzwerkkarte gefunden".into(),
        (_, 0) => format!("LAN, {}", chip(&info)),
        _ => format!("LAN, {}, eigene Adresse", chip(&info)),
    }
}
/// Die Felder als Werte, sonst was daran nicht stimmt
fn values(texts: [String; 4]) -> Result<netz::Config, &'static str> {
    let [ip, mask, gateway, names] = texts.map(|text| String::from(text.trim()));
    let ip = read_ip(&ip).ok_or("Die IP-Adresse stimmt nicht. Sie sieht zum Beispiel so aus: 192.168.1.20")?;
    // Auch `/24` oder `24`
    let bits = mask.trim_start_matches('/').parse::<u32>().ok().filter(|bits| (1..=32).contains(bits)).map(|bits| u32::MAX << (32 - bits));
    let mask = bits.or_else(|| read_ip(&mask)).ok_or("Die Subnetzmaske stimmt nicht. Meistens ist es 255.255.255.0.")?;
    let gateway = if gateway.is_empty() { 0 } else { read_ip(&gateway).ok_or("Die Adresse des Gateways stimmt nicht.")? };
    let mut servers = [0; 2];
    for (at, name) in names.split([',', ' ', ';']).filter(|name| !name.is_empty()).enumerate() {
        *servers.get_mut(at).ok_or("Es gehen höchstens zwei DNS-Server.")? = read_ip(name).ok_or("Die Adresse eines DNS-Servers stimmt nicht.")?;
    }
    let config = netz::Config { ip, mask, gateway, names: servers };
    match () {
        _ if config.is_good() => Ok(config),
        _ if (netz::Config { gateway: 0, names: [0; 2], ..config }).is_good() && gateway != 0 && gateway & mask != ip & mask => Err("Das Gateway liegt nicht im selben Netz wie die IP-Adresse."),
        _ => Err("IP-Adresse, Subnetzmaske und Gateway passen nicht zusammen."),
    }
}
/// Trennen und Verbinden
pub fn switched(status: Status) -> Result<(), &'static str> {
    match status {
        Status::SUCCESS => Ok(()),
        Status::INVALID_DEVICE_STATE => Err("Die Netzwerkkarte ist ausgeschaltet. Im Geräte-Manager im Admin Center schaltest du sie wieder ein."),
        _ => Err("Das ließ sich gerade nicht ändern."),
    }
}
unsafe extern "system" fn work(wish: u64) -> u32 {
    let wish = Box::from_raw(wish as *mut Wish);
    let status = NyuChangeFirewall(wish.text.as_ptr(), wish.text.len() as u64 - 1, NETWORK_ADDRESS);
    PostMessageW(wish.window, ANSWERED, status.0.into(), 0);
    0
}
fn choice(right: i32, top: i32, names: &[&str]) -> Vec<Rect> {
    let mut left = right - 3 - names.iter().map(|name| NORMAL.width(name, 14) + 28).sum::<i32>();
    names.iter().map(|name| {
        let area = Rect::sized(left, top, NORMAL.width(name, 14) + 28, 28);
        left = area.right;
        area
    }).collect()
}

/// Wo auf der Einzelseite was steht
struct Places {
    top: Rect,
    /// Die Werte, eine Zeile je Wert, zuletzt vielleicht, wo sie gelten
    card: Rect,
    note: Rect,
    buttons: [Rect; 2],
    more: Rect,
}
impl Page {
    pub unsafe fn new(window: u64) -> Self {
        // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
        let fields = NAMES.map(|name| {
            let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), wide("").as_ptr(), 0x4401_0080, 0, 0, 10, 10, window, 1, 0, 0);
            SendMessageW(field, 0x30, GetStockObject(17), 0);
            SendMessageW(field, 0xc5, 60, 0);
            // EM_SETCUEBANNER
            SendMessageW(field, 0x1501, 1, wide(match name { "Gateway" | "DNS-Server" => "Keins", _ => "" }).as_ptr() as i64);
            field
        });
        Page { info: NetworkInfo::default(), fields, own: false, all: false, more: false, asking: false, tried: None, silent: false }
    }
    pub unsafe fn open(&mut self) {
        self.info = query();
        (self.own, self.all, self.silent, self.more) = (self.info.own != 0, self.info.own == ADDRESS_ALL, false, false);
        self.tried = (self.info.trial != 0).then(|| four(&self.info));
        self.fill();
    }
    /// Schreibt in die Felder, was gerade gilt.
    unsafe fn fill(&self) {
        let names: Vec<_> = self.info.names.into_iter().filter(|&name| name != 0).map(dotted).collect();
        let shown = |ip: u32| if ip == 0 { String::new() } else { dotted(ip) };
        for (&field, text) in self.fields.iter().zip([shown(self.info.ip), shown(self.info.mask), shown(self.info.gateway), names.join(", ")]) {
            SetWindowTextW(field, wide(&text).as_ptr());
        }
    }
    /// Hat sich etwas Sichtbares geändert?
    pub fn refresh(&mut self) -> bool {
        let old = core::mem::replace(&mut self.info, query());
        let (new, tried) = (&self.info, self.tried);
        if new.trial == 0 {
            if let Some(tried) = self.tried.take() {
                self.silent = four(new) != tried;
            }
        }
        (old.line, old.ip, old.mask, old.gateway, old.names, old.name, old.own, old.trial.div_ceil(1000), old.refused / 100) !=
            (new.line, new.ip, new.mask, new.gateway, new.names, new.name, new.own, new.trial.div_ceil(1000), new.refused / 100) || old.addresses != new.addresses || tried != self.tried
    }
    pub fn is_field(&self, field: u64) -> bool {
        self.fields.contains(&field)
    }
    /// Das nächste Feld für die Tabulatortaste. `None`: Es war das letzte.
    pub fn beside(&self, field: u64, back: bool) -> Option<u64> {
        let at = self.fields.iter().position(|&one| one == field)?;
        self.fields.get(if back { at.checked_sub(1)? } else { at + 1 }).copied()
    }
    /// Netze ohne erkennbaren Router fände der Kernel nicht wieder.
    fn is_known(&self) -> bool {
        self.info.kind != 0
    }
    fn places(&self, client: &Rect, scroll: i32) -> Places {
        let top = whole(client, HEAD - scroll, TOP);
        let rows = 4 + i32::from(self.own);
        let card = whole(client, top.bottom + 58, LINES * rows);
        let note = whole(client, card.bottom + 8, 24);
        let (right, y) = (card.right, note.bottom + 12);
        let more = Rect { left: right - 116, top: y, right, bottom: y + 32 };
        let take = Rect { left: right - 116, ..more };
        let buttons = if self.can_take() { [more.moved(-124, 0), take] } else { [more, Rect::default()] };
        Places { top, card, note, buttons, more: whole(client, y + 48, 40 * self.details().len() as i32) }
    }
    /// Auf „Automatisch“ gibt es nur etwas zu übernehmen, wenn gerade etwas eingetragen ist.
    fn can_take(&self) -> bool {
        self.own || self.info.own != 0
    }
    pub fn bottom(&self, page: usize, client: &Rect, scroll: i32) -> i32 {
        if page == ADAPTERS {
            return whole(client, HEAD - scroll, ROW + 6).bottom;
        }
        let places = self.places(client, scroll);
        if self.more { places.more.bottom } else { places.buttons[0].bottom }
    }
    pub fn items(&self, page: usize, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        if page == ADAPTERS {
            return (self.info.card != 0).then(|| (whole(client, HEAD - scroll, ROW + 6), Action::Page(ADAPTER))).into_iter().collect();
        }
        let places = self.places(client, scroll);
        let act = |what| Action::Adapter(what);
        let mut items = vec![(Rect::sized(places.top.right - TILE_GAP - 100, places.top.top + 15, 100, 32), act(Do::Line))];
        items.extend(choice(places.card.right, places.card.top - 40, &WAYS).into_iter().zip([act(Do::Own(false)), act(Do::Own(true))]));
        if self.own {
            items.extend(choice(places.card.right - TILE_GAP + 3, places.card.bottom - LINES + 11, &self.scopes()).into_iter().zip([act(Do::All(false)), act(Do::All(true))]));
        }
        items.push((places.buttons[0], act(Do::More)));
        if self.can_take() && !self.asking && self.info.trial == 0 {
            items.push((places.buttons[1], act(Do::Take)));
        }
        items
    }
    fn scopes(&self) -> [&'static str; 2] {
        ["Diesem Netzwerk", "Allen Netzwerken"]
    }
    pub unsafe fn arrange(&self, page: usize, client: &Rect, scroll: i32, shown: bool) {
        let card = self.places(client, scroll).card;
        for (at, &field) in (0..).zip(&self.fields) {
            // SWP_NOZORDER, SWP_NOACTIVATE und Zeigen oder Verstecken
            SetWindowPos(field, 0, card.right - TILE_GAP - FIELD_WIDTH, card.top + LINES * at + 10, FIELD_WIDTH, 30, if shown && page == ADAPTER && self.own { 0x54 } else { 0x94 });
        }
    }
    fn details(&self) -> Vec<(&'static str, String)> {
        let info = &self.info;
        let six = |ip: &[u8; 16]| format!("{}", core::net::Ipv6Addr::from(*ip));
        let mut rows = vec![("Karte", chip(info)), ("MAC-Adresse", info.mac[..6].iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join("-"))];
        rows.extend((info.link != [0; 16]).then(|| ("IPv6 im eigenen Netz", six(&info.link))));
        rows.extend(info.addresses.iter().filter(|ip| **ip != [0; 16]).map(|ip| ("IPv6-Adresse", six(ip))));
        rows.extend((info.gateway6 != [0; 16]).then(|| ("IPv6-Gateway", six(&info.gateway6))));
        rows.extend(info.names6.iter().filter(|ip| **ip != [0; 16]).map(|ip| ("IPv6-DNS-Server", six(ip))));
        rows.push(("Von außen abgewiesen", format!("{} Pakete", info.refused)));
        rows
    }
    unsafe fn since(&self) -> String {
        let mut now = 0;
        NtQuerySystemTime(&mut now);
        let (parts, days) = clock::local(now.saturating_sub(self.info.since * 10_000_000));
        let time = taskbar::time(taskbar::is_twelve(), parts[4], parts[5], None);
        if days == 0 { format!("Verbunden seit {time}") } else { format!("Verbunden seit {}.{}., {time}", parts[3], parts[1]) }
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect) {
        let (normal, section, info) = (GetStockObject(17), app.fonts[1], &self.info);
        let tile = |row: &Rect, back: u32| {
            let area = Rect::sized(row.left + TILE_GAP, row.top + (row.height() - 36) / 2, 36, 36);
            round(dc, &area, 10, color(back), color(back));
            face::icon(dc, &area.grown(-8), sign::NET, INK, back);
        };
        if app.page == ADAPTERS {
            let row = whole(client, HEAD - app.scroll, ROW + 6);
            card(dc, &row);
            if info.card == 0 {
                return write(dc, normal, Rect { left: row.left + TILE_GAP, ..row }, MUTED, "Keine Netzwerkkarte gefunden", LINE);
            }
            let lit = way(app, dc, &row, Action::Page(ADAPTER), true);
            tile(&row, if lit { BORDER } else { ELEVATED });
            let (ink, word) = stand(info);
            let width = NORMAL.width(&word, 14) + 2;
            let place = Rect { left: row.right - TILE_GAP - 28 - width, right: row.right - TILE_GAP - 28, ..row };
            write(dc, normal, place, MUTED, &word, LINE | 2);
            round(dc, &Rect::sized(place.left - 18, (row.top + row.bottom) / 2 - 4, 8, 8), 4, color(ink), color(ink));
            return label(dc, &Rect { left: row.left + 48, ..row }, "LAN", &chip(info), width + 60);
        }
        let places = self.places(client, app.scroll);
        card(dc, &places.top);
        tile(&places.top, ELEVATED);
        let about = match info {
            NetworkInfo { line: 0, .. } => "Getrennt, bis du ihn wieder verbindest oder neu startest".into(),
            NetworkInfo { ip: 0, .. } => "Wartet auf eine Adresse vom Router".into(),
            _ => self.since(),
        };
        let name = Some(net(info)).filter(|name| !name.is_empty()).unwrap_or_else(|| "Dieses Netzwerk".into());
        label(dc, &Rect { left: places.top.left + 48, ..places.top }, &name, &about, 112);

        write(dc, section, Rect { top: places.card.top - 38, bottom: places.card.top - 12, ..places.card }, INK, "IPv4", LINE);
        card(dc, &places.card);
        let names: Vec<_> = info.names.into_iter().filter(|&name| name != 0).map(dotted).collect();
        let now = [dotted(info.ip), dotted(info.mask), dotted(info.gateway), if names.is_empty() { "–".into() } else { names.join(", ") }];
        for (at, name) in (0..).zip(NAMES.into_iter().chain(self.own.then_some("Gilt in"))) {
            let row = Rect::sized(places.card.left, places.card.top + LINES * at, places.card.width(), LINES);
            if at > 0 {
                line(dc, &row);
            }
            label(dc, &row, name, "", FIELD_WIDTH);
            if !self.own {
                write(dc, normal, Rect { right: row.right - TILE_GAP, ..row }, MUTED, &now[at as usize], LINE | 2);
            }
        }
        let (ink, note) = match () {
            _ if info.trial != 0 => (INK, format!("Wartet auf eine Antwort vom Gateway, noch {} Sekunden …", info.trial.div_ceil(1000))),
            _ if self.silent => (DANGER, "Das Gateway hat nicht geantwortet. Es gelten wieder die alten Werte.".into()),
            _ if self.own => (MUTED, "Antwortet das Gateway nicht, gelten nach 15 Sekunden wieder die alten Werte.".into()),
            _ if info.own != 0 => (MUTED, "Gerade gilt noch die eingetragene Adresse.".into()),
            _ => (MUTED, "Diese Werte kommen vom Router.".into()),
        };
        write(dc, normal, Rect { left: places.note.left + 2, ..places.note }, ink, &note, LINE);
        let items = self.items(ADAPTER, client, app.scroll);
        for own in [true, false] {
            let group: Vec<_> = items.iter().filter(|item| matches!((item.1, own), (Action::Adapter(Do::Own(_)), true) | (Action::Adapter(Do::All(_)), false))).collect();
            if let [first, .., last] = group[..] {
                round(dc, &first.0.join(&last.0).grown(3), CONTROL_RADIUS, color(ELEVATED), color(ELEVATED));
            }
        }
        for (area, action) in items {
            let Action::Adapter(what) = action else { continue };
            match what {
                Do::Line => app.button(dc, &area, action, if info.line != 0 { "Trennen" } else { "Verbinden" }),
                Do::Own(own) => app.segment(dc, &area, action, own == self.own, WAYS[usize::from(own)]),
                Do::All(all) => app.segment(dc, &area, action, all == self.all, self.scopes()[usize::from(all)]),
                Do::More => app.button(dc, &area, action, if self.more { "Weniger" } else { "Mehr Angaben" }),
                Do::Take => {
                    let back = if app.hot == Some(action) || app.keys && app.focus == action { MUTED } else { ACCENT };
                    round(dc, &area, CONTROL_RADIUS, color(back), color(back));
                    write(dc, normal, area, ON_ACCENT, "Übernehmen", LINE | 1);
                }
            }
        }
        if self.more {
            card(dc, &places.more);
            for (at, (name, value)) in (0..).zip(self.details()) {
                let row = Rect::sized(places.more.left, places.more.top + 40 * at, places.more.width(), 40);
                if at > 0 {
                    line(dc, &row);
                }
                label(dc, &row, name, "", 320);
                write(dc, normal, Rect { left: row.left + 190, right: row.right - TILE_GAP, ..row }, MUTED, &value, LINE | 2);
            }
        }
    }
}

pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let page = &mut app.adapter;
    let mut result = Ok(());
    match what {
        Do::Line => {
            result = switched(NyuChangeFirewall(null(), 0, if page.info.line != 0 { NETWORK_OFF } else { NETWORK_ON }));
            page.refresh();
        }
        Do::Own(own) if own != page.own => {
            (page.own, page.silent) = (own, false);
            if own {
                page.all |= !page.is_known();
                page.fill();
            }
        }
        Do::Own(_) => {}
        Do::All(all) => page.all = all,
        Do::More => page.more = !page.more,
        // Die Tastatur erreicht den Knopf auch, während die Karte noch offen ist.
        Do::Take if page.asking || page.info.trial != 0 => {}
        Do::Take => {
            let text = if page.own {
                values(page.fields.map(|field| String::from_utf16_lossy(&window_text(field)))).map(|config| format!("{} {}", if page.all { "alle" } else { "hier" }, write_config(&config)))
            } else {
                Ok(String::new())
            };
            match text {
                Ok(text) => {
                    page.silent = false;
                    page.asking = disk::thread(work, Wish { window, text: wide(&text) });
                }
                Err(why) => result = Err(why),
            }
        }
    }
    app.arrange(window, &size(window));
    scroll(window, 0);
    repaint(window);
    complain(window, result);
}
pub unsafe fn answered(window: u64, status: Status) {
    let Some(app) = app(window) else { return };
    let page = &mut app.adapter;
    page.asking = false;
    page.refresh();
    page.tried = (page.info.trial != 0).then(|| four(&page.info));
    scroll(window, 0);
    repaint(window);
    // Ein Nein auf der Karte ist kein Fehler.
    complain(window, match status {
        Status::SUCCESS | Status::ACCESS_DENIED | Status::CANCELLED => Ok(()),
        Status::NETWORK_UNREACHABLE => Err("Dieses Netzwerk ist gerade nicht zu erkennen. Wähle „Allen Netzwerken“ oder warte, bis der PC verbunden ist."),
        Status::INVALID_PARAMETER => Err("Diese Werte passen nicht zusammen."),
        _ => Err("Die Adresse ließ sich nicht ändern."),
    });
}
