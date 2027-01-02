// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster „Verbinden“: erst Adresse und Anmeldung, dann die Freigaben. Es läuft als eigener Prozess (`/verbinden`), und ins Netz geht nur ein
//! eigener Thread. Deshalb lässt es sich immer bedienen und schließen, auch solange ein Gerät schweigt.
//!
//! Vor „Weiter“ geht nichts ins Netz. Wer ohne Laufwerk aufhört, ist danach auch nicht angemeldet.
use crate::{art, disk, menu::{self, Line}, net::{self, Offer}, ui::{self, Font, Ui, LEFT}, *};
use art::Lines;
use grafik::theme::*;
use gui::Height;
use krypto::Secret;
use nt::share::SHARE_LOST;

/// Die Anmeldung ist entschieden (`Found`).
const FOUND: u32 = 0x8001;
/// Die Laufwerke sind verbunden oder nicht (`Linked`).
const LINKED: u32 = 0x8002;
const CLASS: &str = "NyuVerbinden";
const TITLE: &str = "Verbinden";
const HOST: usize = 0;
const USER: usize = 1;
const PASSWORD: usize = 2;
const FIELDS: [(usize, &str); 3] = [(HOST, "Adresse"), (USER, "Benutzername"), (PASSWORD, "Kennwort")];
/// Noch einmal versuchen
pub const TROUBLE: u32 = 0xe58a2b;
/// So lang ist höchstens, was in einem Feld steht.
const MOST: usize = 250;
pub const TRIANGLE: Lines = &[&[(80, 24), (142, 132), (18, 132), (80, 24)], &[(80, 64), (80, 94)], &[(80, 112), (80, 114)]];
const CHECK: Lines = &[&[(38, 84), (68, 112), (124, 50)]];

const WIDTH: i32 = 576;
/// Rand der Fläche, siehe `gui::sheet`
const SHEET: i32 = 10;
const LEFT_EDGE: i32 = SHEET + 24;
const ROW: i32 = 54;
/// Mehr Freigaben rollen.
const SHOWN: usize = 6;

#[bridge::import]
#[link(name = "mpr", kind = "raw-dylib")]
extern "system" {
    fn WNetAddConnection2W(resource: *const Resource, password: *const u16, user: *const u16, flags: u32) -> u32;
}
/// NETRESOURCEW
#[repr(C)]
struct Resource {
    numbers: [u32; 4],
    local: *const u16,
    remote: *const u16,
    about: *const u16,
    provider: *const u16,
}
/// Was man in diesem Fenster drücken kann
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Field(usize),
    /// Kennwort zeigen
    Show,
    /// Anmeldung merken
    Keep,
    /// Freigabe an oder aus
    Pick(usize),
    /// Menü mit den Buchstaben für diese Freigabe
    Letter(usize),
    Take(usize, u8),
    Reconnect,
    /// Hört auf oder schließt.
    Cancel,
    /// Zum Anfang
    Back,
    /// Weiter, anmelden oder noch einmal
    Next,
    Link,
}
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Form,
    /// Das Kennwort stimmte nicht.
    Login,
    Shares,
    /// Windows-Fehler, und nach wie vielen Sekunden er kam
    Trouble(u32, u64),
}
struct Share {
    name: String,
    about: String,
    rights: String,
    picked: bool,
    letter: Option<u16>,
    /// Ist schon ein Laufwerk.
    linked: Option<u16>,
    failed: Option<u32>,
}
impl Share {
    fn can(&self) -> bool {
        self.linked.is_none() && self.rights != "-"
    }
}
pub struct Connect {
    step: Step,
    server: String,
    /// Diese Freigabe stand schon in der Adresse.
    wanted: Option<String>,
    user: String,
    secret: Option<Secret>,
    sealed: bool,
    shares: Vec<Share>,
    keep: bool,
    again: bool,
    visible: bool,
    /// Was an einem Feld nicht stimmt
    fault: Option<(usize, &'static str)>,
    /// Nummer des Versuchs, der gerade gilt
    run: u32,
    busy: bool,
    /// So viele Threads sind noch unterwegs, auch aufgegebene.
    jobs: u32,
    /// Hier hat erst dieses Fenster angemeldet. Bleibt es dabei ohne Laufwerk, meldet es wieder ab.
    mine: Vec<String>,
    closing: bool,
    scroll: i32,
}
struct Found {
    run: u32,
    result: Result<Vec<Offer>, u32>,
    seconds: u64,
}
struct Linked {
    server: String,
    results: Vec<(String, u16, u32)>,
}
fn equal(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}
/// `nas`, `\\nas`, `\\nas\Fotos` oder `smb://nas/Fotos`: Rechner und Freigabe
fn parse(line: &str) -> Option<(String, Option<String>)> {
    let line = line.trim().trim_matches('"').replace('/', "\\");
    let line = line.strip_prefix("smb:").or(line.strip_prefix("SMB:")).unwrap_or(&line);
    let mut parts = line.trim_start_matches('\\').split('\\').map(str::trim).filter(|part| !part.is_empty());
    let server = parts.next()?;
    let bad = |c: char| c.is_control() || c.is_whitespace() || "|<>\"*?@".contains(c);
    (!server.contains(bad) && server.chars().any(char::is_alphanumeric)).then(|| (server.into(), parts.next().map(String::from)))
}
/// Verbindet mit `\\server` oder einer Freigabe. Das Kennwort bleibt nirgends liegen.
fn attach(letter: Option<u16>, remote: &str, user: &str, secret: Option<&Secret>, flags: u32) -> u32 {
    let (local, remote, user) = (letter.map(|letter| [letter, 58, 0]), wide(remote), wide(user));
    let mut password: Vec<u16> = Vec::with_capacity(secret.map_or(0, |secret| secret.len()) + 1);
    password.extend(secret.and_then(|secret| core::str::from_utf8(secret).ok()).unwrap_or("").encode_utf16().chain([0]));
    let resource = Resource { numbers: [0, 1, 0, 0], local: local.as_ref().map_or(null(), |local| local.as_ptr()), remote: remote.as_ptr(), about: null(), provider: null() };
    let error = unsafe { WNetAddConnection2W(&resource, if secret.is_some() { password.as_ptr() } else { null() }, user.as_ptr(), flags) };
    krypto::wipe(&mut password);
    error
}
/// Buchstaben, die weder vergeben noch für ein anderes Netzlaufwerk gemerkt sind, von hinten her
fn letters() -> Vec<u16> {
    let used = disk::drives();
    (69..=90u16).rev().filter(|&letter| !used.iter().any(|drive| drive[0] == letter) && net::behind(letter).is_none()).collect()
}
/// Das Gerät hat gar nicht geantwortet.
fn silent(error: u32) -> bool {
    matches!(error, 51 | 53 | 54 | 59 | 64 | 121 | 1225 | 1231 | 1232 | 1236)
}
/// Überschrift und Rat zu einem Fehler
fn trouble(error: u32, server: &str) -> (String, &'static str) {
    match error {
        50 | 1240 => (format!("„{server}“ ist zu alt"), "Das Gerät kann nur SMB 1. Das ist unsicher, deshalb verbindet NyuOS sich so nicht. Oft lässt sich am Gerät SMB 2 oder 3 einschalten."),
        5 | 65 => (format!("Kein Zugang zu „{server}“"), "Dein Benutzer darf dort nicht hinein, oder die Firewall lässt „Dateien“ nicht ins Netz. Das änderst du in den Einstellungen."),
        1219 => ("Schon angemeldet".into(), "Bei diesem Gerät bist du schon mit einem anderen Benutzernamen angemeldet. Melde dich zuerst unter „Netzwerk“ ab."),
        67 | 87 | 123 => ("Diese Adresse geht nicht".into(), "Gib nur den Namen oder die IP-Adresse ein, zum Beispiel \\\\nas."),
        1330 | 1331 | 1907 | 1909 => ("Konto gesperrt".into(), "Dein Konto auf diesem Gerät ist gesperrt oder das Kennwort abgelaufen. Das lässt sich nur dort ändern."),
        error if silent(error) => (format!("„{server}“ antwortet nicht"), "Ist das Gerät an und im selben Netz? Oft hilft die IP-Adresse statt des Namens."),
        _ => ("Das ging nicht".into(), "Das Gerät hat anders geantwortet als erwartet. Versuch es noch einmal."),
    }
}

/// Wo in der Reihe der Tabulatortaste etwas steht. Es kommt nicht auf die Reihenfolge der Flächen an, bei denen gilt die vorderste.
fn rank(press: Press) -> usize {
    match press {
        Press::Field(at) => 2 * at,
        Press::Show => 2 * PASSWORD + 1,
        Press::Keep => 10,
        Press::Pick(at) => 100 + 2 * at,
        Press::Letter(at) => 101 + 2 * at,
        Press::Reconnect => usize::MAX - 3,
        Press::Cancel | Press::Back => usize::MAX - 2,
        Press::Next | Press::Link => usize::MAX - 1,
        Press::Take(..) => usize::MAX,
    }
}
fn act_of(press: Press) -> Action {
    Action::Dialog(press)
}
/// Beschreibt das Fenster. In `y` steht danach, wie hoch es sein muss.
pub fn view<'a>(app: &'a App, connect: &Connect, client: Rect, dc: u64) -> Ui<'a> {
    let mut ui = Ui::new(app, dc, client);
    (ui.left, ui.right, ui.y) = (LEFT_EDGE, client.right - LEFT_EDGE, 22);
    let (left, right) = (ui.left, ui.right);
    let (color, lines, title, about) = match connect.step {
        Step::Form => (net::COLOR, net::NET, "Womit verbinden?".into(), "Ein NAS oder ein PC in deinem Netz".into()),
        Step::Login => (DANGER, net::LOCK, "Anmeldung stimmt nicht".into(), connect.server.clone()),
        Step::Shares => (net::COLOR, net::NAS, connect.server.clone(), format!("Angemeldet als {}{}", connect.user, if connect.sealed { ", verschlüsselt" } else { "" })),
        Step::Trouble(error, seconds) => {
            let about = if seconds > 0 && silent(error) { format!("Nach {} aufgehört", view::count(seconds as usize, "Sekunde", "Sekunden")) } else { connect.server.clone() };
            (TROUBLE, TRIANGLE, trouble(error, &connect.server).0, about)
        }
    };
    ui.sheet(SHEET);
    ui.mark(left, ui.y, color, lines);
    ui.write(Font::Number, Rect::new(left + 58, ui.y - 1, right, ui.y + 26), INK, &title, LEFT);
    ui.text(Rect::new(left + 58, ui.y + 24, right, ui.y + 46), MUTED, &about);
    ui.y += 62;
    match connect.step {
        Step::Form => {
            for (at, name) in FIELDS {
                field(&mut ui, connect, at, name);
            }
            keep(&mut ui, connect);
        }
        Step::Login => {
            for (at, name) in &FIELDS[USER..] {
                field(&mut ui, connect, *at, name);
            }
        }
        Step::Shares => shares(&mut ui, connect),
        Step::Trouble(error, _) => {
            let words = ui.wrapped(trouble(error, &connect.server).1, right - left - 36);
            let card = Rect::new(left, ui.y, right, ui.y + 28 + 21 * words.len() as i32);
            ui.card(&card);
            for (at, line) in words.iter().enumerate() {
                ui.text(Rect::sized(left + 16, card.top + 14 + 21 * at as i32, right - left - 24, 21), INK, line);
            }
            ui.y = card.bottom + 20;
        }
    }
    footer(&mut ui, connect);
    ui.y += 32 + 20 + SHEET;
    ui.end_sheet(SHEET);
    ui
}
fn field(ui: &mut Ui, connect: &Connect, at: usize, name: &str) {
    let (left, right) = (ui.left, ui.right);
    ui.text(Rect::new(left, ui.y, right, ui.y + 21), INK, name);
    let place = Rect::new(left, ui.y + 25, right, ui.y + 61);
    if at == PASSWORD {
        let show = Press::Show;
        let word = if connect.visible { "Verbergen" } else { "Zeigen" };
        let area = Rect::new(right - ui.measure(Font::Normal, word) - 26, place.top + 3, right - 3, place.bottom - 3);
        ui.item(area, act_of(show)); // Was zuerst kommt, gilt.
    }
    let action = act_of(Press::Field(at));
    ui.item(place, action);
    let fault = connect.fault.filter(|fault| fault.0 == at).map(|fault| fault.1);
    let edge = if fault.is_some() { Some(DANGER) } else { (ui.app.focus == action).then(|| grafik::readable(ui::tint().unwrap_or(net::COLOR))) };
    match edge {
        Some(edge) => {
            ui.round(&place, gui::BUTTON_RADIUS, edge, edge);
            ui.round(&place.grown(-2), gui::BUTTON_RADIUS - 2, SURFACE, SURFACE);
        }
        None => ui.round(&place, gui::BUTTON_RADIUS, SURFACE, CONTROL),
    }
    if at == PASSWORD {
        let word = if connect.visible { "Verbergen" } else { "Zeigen" };
        let show = act_of(Press::Show);
        let area = Rect::new(right - ui.measure(Font::Normal, word) - 26, place.top + 5, right - 5, place.bottom - 5);
        if ui.focused(show) {
            ui.round(&area, 6, SURFACE, CONTROL);
        }
        ui.write(Font::Normal, area, if ui.hot(show) { INK } else { MUTED }, word, LEFT | 1);
    }
    ui.y = place.bottom;
    if let Some(fault) = fault {
        ui.text(Rect::new(left, ui.y + 5, right, ui.y + 26), DANGER, fault);
        ui.y += 24;
    }
    ui.y += 13;
}
/// Kästchen mit Haken
pub fn tick(ui: &Ui, place: Rect, action: Action, on: bool, enabled: bool) {
    if ui.focused(action) {
        ui.round(&place.grown(3), 8, SURFACE, INK);
    }
    if !on {
        return ui.round(&place, 5, if enabled { SURFACE } else { ELEVATED }, if enabled { CONTROL } else { BORDER });
    }
    let back = grafik::readable(ui::tint().unwrap_or(net::COLOR));
    ui.round(&place, 5, back, back);
    ui.picture(place.grown(-2), back, |canvas| art::lines(canvas, CHECK, 0, 0, place.width() - 4, ON_ACCENT));
}
fn keep(ui: &mut Ui, connect: &Connect) {
    let action = act_of(Press::Keep);
    let (left, right, y) = (ui.left, ui.right, ui.y + 2);
    ui.item(Rect::new(left, y, right, y + 44), action);
    tick(ui, Rect::sized(left, y + 2, 18, 18), action, connect.keep, true);
    ui.text(Rect::new(left + 28, y, right, y + 22), INK, "Anmeldung merken");
    ui.text(Rect::new(left + 28, y + 21, right, y + 43), MUTED, "Verschlossen in deinem Konto, andere Benutzer kommen nicht heran.");
    ui.y = y + 62;
}
fn list_height(connect: &Connect) -> i32 {
    connect.shares.len().clamp(1, SHOWN) as i32 * ROW
}
fn shares(ui: &mut Ui, connect: &Connect) {
    let (left, right) = (ui.left, ui.right);
    let card = Rect::sized(left, ui.y, right - left, list_height(connect));
    ui.card(&card);
    if connect.shares.is_empty() {
        ui.text(Rect { left: left + 16, ..card }, MUTED, "Dieses Gerät gibt für dich keine Ordner frei.");
    }
    // Die Fläche ist schon beschnitten, danach muss das auch wieder so sein.
    ui.clip(Some(Rect { top: card.top + 1, bottom: card.bottom - 1, ..card }));
    for (at, share) in connect.shares.iter().enumerate() {
        let area = Rect::sized(left, card.top + at as i32 * ROW - connect.scroll, right - left, ROW);
        if area.bottom <= card.top || area.top >= card.bottom {
            continue;
        }
        let (action, button) = (act_of(Press::Pick(at)), act_of(Press::Letter(at)));
        let place = share.letter.filter(|_| share.picked).map(|letter| (letter, Rect::sized(area.right - 76, area.top + 11, 60, 32)));
        if let Some((_, place)) = place {
            ui.item(place, button);
        }
        if share.can() {
            ui.item(area, action);
        }
        if at > 0 {
            ui.fill(Rect::new(left + 16, area.top, right - 16, area.top + 1), HAIRLINE);
        }
        tick(ui, Rect::sized(left + 16, area.top + 18, 18, 18), action, share.picked || share.linked.is_some(), share.can());
        let about = match (&share.linked, share.failed) {
            (Some(letter), _) => format!("Ist schon {}:", text(&[*letter])),
            (_, Some(error)) => format!("Ging nicht: {}", disk::reason(error)),
            _ if share.rights == "-" => "Kein Zutritt".into(),
            _ if share.rights == "r" && share.about.is_empty() => "Nur lesen".into(),
            _ if share.rights == "r" => format!("{}, nur lesen", share.about),
            _ => share.about.clone(),
        };
        let words = Rect::new(left + 47, area.top, place.map_or(right - 16, |one| one.1.left - 10), area.bottom);
        if about.is_empty() {
            ui.write(Font::Section, words, INK, &share.name, LEFT);
        } else {
            ui.write(Font::Section, Rect { top: area.top + 7, bottom: area.top + 28, ..words }, if share.can() || share.linked.is_some() { INK } else { MUTED }, &share.name, LEFT);
            ui.text(Rect { top: area.top + 26, bottom: area.top + 47, ..words }, if share.failed.is_some() { DANGER } else { MUTED }, &about);
        }
        if let Some((letter, place)) = place {
            ui.raised(&place, gui::BUTTON_RADIUS, button, Height::Button);
            ui.text(Rect { left: place.left + 14, ..place }, INK, &format!("{}:", text(&[letter])));
            ui.arrow(place.right - 26, place.top + 8, gui::back(ui.hot(button), Height::Button), true);
        }
    }
    ui.clip(None);
    let most = connect.shares.len() as i32 * ROW - card.height();
    if most > 0 {
        let height = card.height() - 24;
        let thumb = height * card.height() / (card.height() + most);
        ui.pill(&Rect::sized(card.right - 9, card.top + 12 + (height - thumb) * connect.scroll / most, 5, thumb), BORDER);
    }
    ui.y = card.bottom + 12;
    // Ohne gemerktes Kennwort ginge es nach dem nächsten Anmelden nicht von selbst.
    if can_again(connect) {
        let row = Rect::new(left, ui.y, right, ui.y + 32);
        ui.text(row, INK, "Beim Anmelden wieder verbinden");
        ui.switch(Rect { right: right + ui::GAP, ..row }, act_of(Press::Reconnect), connect.again);
        ui.y += 44;
    }
    ui.y += 8;
}
fn can_again(connect: &Connect) -> bool {
    connect.keep && connect.secret.is_some() && connect.shares.iter().any(Share::can)
}
fn footer(ui: &mut Ui, connect: &Connect) {
    let picked = connect.shares.iter().filter(|share| share.picked).count();
    let (other, main) = match connect.step {
        Step::Form => ((Press::Cancel, "Abbrechen"), (Press::Next, "Weiter".into())),
        Step::Login => ((Press::Back, "Zurück"), (Press::Next, "Anmelden".into())),
        Step::Shares if picked == 0 => ((Press::Back, "Zurück"), (Press::Link, "Fertig".into())),
        Step::Shares => ((Press::Back, "Zurück"), (Press::Link, format!("{picked} verbinden"))),
        Step::Trouble(..) => ((Press::Back, "Adresse ändern"), (Press::Next, "Noch einmal".into())),
    };
    let other = if connect.busy { (Press::Cancel, "Abbrechen") } else { other };
    let (right, y) = (ui.right, ui.y);
    let width = ui.button_width(&main.1) + 4;
    let place = Rect::sized(right - width, y, width, 32);
    if connect.busy {
        ui.resting(&place, &main.1);
        let logo = Rect::sized(ui.left, y + 7, 18, 18);
        ui.picture(logo, CANVAS, |canvas| grafik::loading(canvas, 0, 0, 18, ui::washed(INK), unsafe { GetTickCount64() }));
        ui.text(Rect::new(ui.left + 28, y, place.left - 120, y + 32), MUTED, if connect.step == Step::Shares { "Verbindet …" } else { "Fragt das Gerät …" });
    } else {
        net::main_button(ui, place, act_of(main.0), &main.1);
    }
    ui.buttons(place.left - 10, y, &[(other.1, act_of(other.0), false)]);
}

unsafe fn state<'a>(window: u64) -> Option<(&'a mut App, &'a mut Connect)> {
    // Beide leben, solange es das Fenster gibt. Den einen Teil benutzt nur diese Datei.
    let app = app(window)?;
    let connect: *mut Connect = app.connect.as_mut()?;
    Some((app, &mut *connect))
}
/// Schiebt die Felder an ihren Platz und macht das Fenster so hoch wie seinen Inhalt.
unsafe fn update(window: u64) {
    let client = size(window);
    let Some((app, connect)) = state(window) else { return };
    let most = (connect.shares.len() as i32 * ROW - list_height(connect)).max(0);
    connect.scroll = connect.scroll.clamp(0, most);
    let ui = view(app, connect, client, 0);
    let (height, items) = (ui.y, ui.items);
    for (at, &field) in app.fields.iter().take(FIELDS.len()).enumerate() {
        let place = items.iter().find(|item| item.1 == act_of(Press::Field(at))).map(|item| item.0);
        let area = place.map_or(Rect::default(), |place| Rect::new(place.left + 12, place.top + 8, place.right - if at == PASSWORD { 92 } else { 10 }, place.bottom - 6));
        if place.is_none() && GetFocus() == field {
            SetFocus(window);
        }
        SetWindowPos(field, 0, area.left, area.top, area.width(), area.height(), if place.is_some() { 0x54 } else { 0x97 });
    }
    if height != client.bottom && !connect.closing {
        let mut whole = Rect::default();
        GetWindowRect(window, &mut whole);
        // SWP_NOMOVE, SWP_NOZORDER, SWP_NOACTIVATE
        SetWindowPos(window, 0, 0, 0, whole.width(), whole.height() + height - client.bottom, 0x16);
    }
    repaint(window);
}
/// Setzt die Tastatur auf etwas. In einem Feld ist danach alles markiert.
unsafe fn focus(window: u64, press: Press, keys: bool) {
    let Some((app, connect)) = state(window) else { return };
    (app.focus, app.keys) = (act_of(press), keys);
    if let Press::Pick(at) | Press::Letter(at) = press {
        let top = at as i32 * ROW;
        connect.scroll = connect.scroll.clamp(top + ROW - list_height(connect), top.max(0));
    }
    let field = if let Press::Field(at) = press { app.fields.get(at).copied() } else { None };
    SetFocus(field.unwrap_or(window));
    if let Some(field) = field {
        SendMessageW(field, 0xb1, 0, -1);
    }
    update(window);
}
unsafe fn typed(app: &App, field: usize) -> String {
    String::from_utf16_lossy(&window_text(app.fields[field])).trim().into()
}
/// What stands in this field, in UTF-8
pub unsafe fn typed_secret(field: u64) -> Secret {
    let mut units = window_text(field);
    let mut plain = Vec::with_capacity(3 * units.len());
    char::decode_utf16(units.iter().copied()).for_each(|c| plain.extend_from_slice(c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut [0; 4]).as_bytes()));
    krypto::wipe(&mut units);
    Secret::from(plain)
}
unsafe fn clear_password(window: u64) {
    if let Some((app, _)) = state(window) {
        SetWindowTextW(app.fields[PASSWORD], wide("").as_ptr());
    }
}
/// Prüft die Felder und fängt an.
unsafe fn next(window: u64) {
    let Some((app, connect)) = state(window) else { return };
    if connect.step == Step::Form {
        let Some((server, wanted)) = parse(&typed(app, HOST)) else {
            connect.fault = Some((HOST, "Gib den Namen oder die IP-Adresse ein, zum Beispiel \\\\nas."));
            return focus(window, Press::Field(HOST), true);
        };
        (connect.server, connect.wanted) = (server, wanted);
    }
    // „Noch einmal“ nimmt, was schon in den Feldern steht.
    let user = typed(app, USER);
    let foreign = net::is_known(&connect.server) && !connect.mine.iter().any(|one| equal(one, &connect.server));
    if user.is_empty() && !foreign {
        (connect.step, connect.fault) = (if connect.step == Step::Login { Step::Login } else { Step::Form }, Some((USER, "Ohne Benutzernamen geht es nicht.")));
        return focus(window, Press::Field(USER), true);
    }
    let secret = typed_secret(app.fields[PASSWORD]);
    // Dasselbe Gerät noch einmal, diesmal mit dem gemerkten Kennwort
    let secret = if secret.is_empty() && connect.secret.is_some() && equal(&connect.user, &user) { connect.secret.take() } else { Some(secret) };
    begin(window, user, secret);
}
/// Meldet in einem eigenen Thread an und fragt nach den Freigaben. Wo der Benutzer schon angemeldet ist, reicht das Fragen.
unsafe fn begin(window: u64, user: String, secret: Option<Secret>) {
    let Some((_, connect)) = state(window) else { return };
    let server = connect.server.clone();
    let old = net::known().into_iter().find(|one| equal(&one.server, &server));
    let mine = connect.mine.iter().any(|one| equal(one, &server));
    // Ein Fehler von vorher bleibt stehen, bis die Antwort da ist, sonst springt das Fenster.
    connect.user = user.clone();
    let fresh = match old {
        Some(old) if !mine => {
            if !user.is_empty() && !equal(&user, &old.user) {
                connect.step = Step::Trouble(1219, 0);
                return focus(window, Press::Next, false);
            }
            // Das Kennwort aus dem Feld ist hier nicht geprüft, also gilt nur das gemerkte.
            (connect.user, connect.secret) = (old.user, net::login(&server));
            // Einen verstummten fragt der Kernel nur, wenn jemand ausdrücklich verbindet.
            old.state == SHARE_LOST
        }
        _ => {
            connect.secret = secret;
            if !mine {
                connect.mine.push(server.clone());
            }
            true
        }
    };
    connect.run += 1;
    connect.jobs += 1;
    connect.busy = true;
    let (run, user, secret, leaves) = (connect.run, connect.user.clone(), connect.secret.clone(), mine);
    disk::spawn(Box::new(move || {
        let begun = GetTickCount64();
        // Vielleicht ist es jetzt ein anderer Benutzer.
        if leaves && net::is_known(&server) {
            net::leave(&server, false);
        }
        let error = if fresh { attach(None, &format!(r"\\{server}"), &user, secret.as_ref(), 0) } else { 0 };
        let result = if error == 0 { net::offers(&server) } else { Err(error) };
        post(window, FOUND, Found { run, result, seconds: (GetTickCount64() - begun + 500) / 1000 });
    }));
    SetTimer(window, TICK, 40, 0);
    focus(window, Press::Cancel, false);
}
unsafe fn post<T>(window: u64, message: u32, what: T) {
    let what = Box::into_raw(Box::new(what));
    if PostMessageW(window, message, 0, what as i64) == 0 {
        drop(Box::from_raw(what));
    }
}
/// Ein Thread ist zurück. `true`: Das Fenster ist inzwischen zu, es gibt nichts mehr zu zeigen.
unsafe fn returned(window: u64) -> bool {
    let Some((_, connect)) = state(window) else { return true };
    connect.jobs -= 1;
    if connect.closing && connect.jobs == 0 {
        finish(window);
        return true;
    }
    connect.closing
}
unsafe fn found(window: u64, found: Found) {
    if returned(window) {
        return;
    }
    let Some((_, connect)) = state(window).filter(|one| one.1.run == found.run) else { return };
    connect.busy = false;
    KillTimer(window, TICK);
    let offers = match found.result {
        Ok(offers) => offers,
        Err(86 | 1326 | 1327) => {
            // Ein gemerktes Kennwort, das nicht mehr stimmt, nützt niemandem.
            net::forget_login(&connect.server);
            (connect.step, connect.secret, connect.fault) = (Step::Login, None, Some((PASSWORD, "Benutzername oder Kennwort ist falsch.")));
            clear_password(window);
            return focus(window, Press::Field(PASSWORD), true);
        }
        Err(error) => {
            connect.step = Step::Trouble(error, found.seconds);
            return focus(window, Press::Next, false);
        }
    };
    clear_password(window);
    let known: Vec<net::Known> = net::known().into_iter().filter(|one| equal(&one.server, &connect.server)).collect();
    if let Some(one) = known.first() {
        (connect.user, connect.sealed) = (one.user.clone(), one.sealed);
    }
    connect.shares = offers.into_iter().map(|offer| Share { linked: known.iter().find(|one| equal(&one.share, &offer.name)).and_then(|one| one.letter),
        name: offer.name, about: offer.about, rights: offer.rights, picked: false, letter: None, failed: None }).collect();
    (connect.step, connect.scroll) = (Step::Shares, 0);
    // Eine aus der Adresse oder die einzige ist gemeint.
    let wanted = match &connect.wanted {
        Some(wanted) => connect.shares.iter().position(|share| equal(&share.name, wanted)),
        None => (connect.shares.len() == 1).then_some(0),
    };
    wanted.into_iter().for_each(|at| pick(connect, at));
    let first = connect.shares.iter().position(Share::can);
    focus(window, match (wanted, first) { (None, Some(first)) => Press::Pick(first), _ => Press::Link }, false);
}
/// Eine gewählte Freigabe bekommt gleich einen Buchstaben, von Z an.
fn pick(connect: &mut Connect, at: usize) {
    let free = letters().into_iter().find(|&letter| !connect.shares.iter().any(|share| share.picked && share.letter == Some(letter)));
    let Some(share) = connect.shares.get_mut(at).filter(|share| share.can()) else { return };
    share.failed = None;
    share.picked = !share.picked && free.is_some();
    share.letter = if share.picked { free } else { None };
}
unsafe fn link(window: u64) {
    let Some((_, connect)) = state(window) else { return };
    let chosen: Vec<(String, u16)> = connect.shares.iter().filter(|share| share.picked).filter_map(|share| Some((share.name.clone(), share.letter?))).collect();
    if chosen.is_empty() {
        // Nur anmelden geht auch. Die Freigaben stehen dann unter „Netzwerk“.
        keep_login(connect);
        PostMessageW(window, 0x10, 0, 0);
        return;
    }
    let again = can_again(connect) && connect.again;
    let (server, user, secret) = (connect.server.clone(), connect.user.clone(), connect.secret.clone());
    connect.jobs += 1;
    connect.busy = true;
    disk::spawn(Box::new(move || {
        let results = chosen.into_iter().map(|(name, letter)| {
            let error = attach(Some(letter), &format!(r"\\{server}\{name}"), &user, secret.as_ref(), again.into());
            (name, letter, error)
        }).collect();
        post(window, LINKED, Linked { server, results });
    }));
    SetTimer(window, TICK, 40, 0);
    focus(window, Press::Cancel, false);
}
/// Die Anmeldung soll bleiben.
fn keep_login(connect: &mut Connect) {
    let server = connect.server.clone();
    connect.mine.retain(|one| !equal(one, &server));
    net::remember(&server, &connect.user);
    match &connect.secret {
        Some(secret) if connect.keep => _ = net::keep_login(&server, secret),
        Some(_) => net::forget_login(&server),
        None => {}
    }
}
unsafe fn linked(window: u64, done: Linked) {
    let Some((_, connect)) = state(window) else { return };
    let good = done.results.iter().all(|one| one.2 == 0);
    if done.results.iter().any(|one| one.2 == 0) && equal(&done.server, &connect.server) {
        keep_login(connect);
    }
    if returned(window) {
        return;
    }
    connect.busy = false;
    KillTimer(window, TICK);
    if good {
        PostMessageW(window, 0x10, 0, 0);
        return;
    }
    for (name, letter, error) in done.results {
        if let Some(share) = connect.shares.iter_mut().find(|share| share.name == name) {
            (share.failed, share.linked) = if error == 0 { (None, Some(letter)) } else { (Some(error), None) };
            share.picked = error != 0;
        }
    }
    focus(window, Press::Link, false);
}
/// Das Fenster verschwindet sofort. Ist noch ein Thread unterwegs, wartet der Prozess unsichtbar auf ihn und räumt dann auf.
unsafe fn close(window: u64) {
    let Some((_, connect)) = state(window) else { return };
    if core::mem::replace(&mut connect.closing, true) {
        return;
    }
    ShowWindow(window, 0);
    clear_password(window);
    if connect.jobs == 0 {
        finish(window);
    }
}
unsafe fn finish(window: u64) {
    if let Some((_, connect)) = state(window) {
        connect.secret = None;
        core::mem::take(&mut connect.mine).iter().filter(|server| net::is_known(server)).for_each(|server| _ = net::leave(server, false));
    }
    DestroyWindow(window);
}
/// Ein Knopf, eine Taste oder eine Zeile aus dem Menü der Buchstaben
pub unsafe fn pressed(window: u64, press: Press) {
    let Some((app, connect)) = state(window) else { return };
    if connect.busy && !matches!(press, Press::Cancel | Press::Field(_) | Press::Show) {
        return;
    }
    match press {
        Press::Field(_) => return focus(window, press, false),
        Press::Show => {
            connect.visible = !connect.visible;
            // EM_SETPASSWORDCHAR
            SendMessageW(app.fields[PASSWORD], 0xcc, if connect.visible { 0 } else { 0x2022 }, 0);
            repaint(app.fields[PASSWORD]);
        }
        Press::Keep => connect.keep = !connect.keep,
        Press::Pick(at) => pick(connect, at),
        Press::Letter(at) => {
            let Some(own) = connect.shares.get(at).and_then(|share| share.letter) else { return };
            let free = letters().into_iter().filter(|&letter| letter == own || !connect.shares.iter().any(|share| share.picked && share.letter == Some(letter)));
            let all: Vec<Line> = free.map(|letter| Line::on(act_of(Press::Take(at, letter as u8)), &format!("{}:", text(&[letter])), "", letter == own)).collect();
            menu::show(window, Some(act_of(press)), 0, &all);
        }
        Press::Take(at, letter) => {
            if let Some(share) = connect.shares.get_mut(at) {
                share.letter = Some(letter.into());
            }
        }
        Press::Reconnect => connect.again = !connect.again,
        // Was unterwegs ist, kommt zurück, gilt aber nicht mehr.
        Press::Cancel if connect.busy && connect.step != Step::Shares => {
            connect.run += 1;
            connect.busy = false;
            KillTimer(window, TICK);
            return focus(window, Press::Next, false);
        }
        Press::Cancel => return close(window),
        Press::Back => {
            (connect.step, connect.fault) = (Step::Form, None);
            return focus(window, Press::Field(HOST), false);
        }
        Press::Next => return next(window),
        Press::Link => return link(window),
    }
    update(window);
}
/// Tasten, auch die aus einem Feld. `false`: Damit kann das Fenster nichts anfangen.
unsafe fn key(window: u64, code: u32) -> bool {
    let client = size(window);
    let Some((app, connect)) = state(window) else { return false };
    let now = if let Action::Dialog(press) = app.focus { press } else { Press::Next };
    let step = |forward: bool, fits: &dyn Fn(Press) -> bool| {
        // Auch was gerade weggerollt ist, kommt an die Reihe.
        let rows = connect.shares.iter().enumerate().filter(|_| connect.step == Step::Shares).flat_map(|(at, share)| [share.can().then_some(Press::Pick(at)), share.picked.then_some(Press::Letter(at))]).flatten();
        let mut all: Vec<Press> = view(app, connect, client, 0).items.into_iter().filter_map(|item| if let Action::Dialog(press) = item.1 { Some(press) } else { None }).chain(rows).filter(|&one| fits(one)).collect();
        all.sort_by_key(|&one| rank(one));
        all.dedup();
        let at = all.iter().position(|&one| one == now);
        let count = all.len();
        match at {
            _ if count == 0 => None,
            None => Some(all[0]),
            Some(at) => Some(all[(at + if forward { 1 } else { count - 1 }) % count]),
        }
    };
    match code {
        0x09 => {
            if let Some(to) = step(GetKeyState(0x10) >= 0, &|_| true) {
                focus(window, to, true);
            }
        }
        0x26 | 0x28 if matches!(now, Press::Pick(_)) => {
            if let Some(to) = step(code == 0x28, &|one| matches!(one, Press::Pick(_))) {
                focus(window, to, true);
            }
        }
        0x1b => pressed(window, Press::Cancel),
        // Enter macht überall weiter, nur auf einem Knopf drückt es diesen.
        0x0d => pressed(window, match now {
            Press::Field(_) | Press::Pick(_) | Press::Keep | Press::Reconnect => if connect.step == Step::Shares { Press::Link } else { Press::Next },
            other => other,
        }),
        0x20 if !matches!(now, Press::Field(_)) => pressed(window, now),
        _ => return false,
    }
    true
}
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let at = |app: &App, connect: &Connect| {
        let (x, y) = (low(second), high(second));
        view(app, connect, size(window), 0).items.into_iter().find(|item| item.0.contains(x, y)).map(|item| item.1)
    };
    match message {
        0x2 => PostQuitMessage(0),
        0x10 => close(window),
        0xf => paint_with(window, |client, dc| {
            if let Some((app, connect)) = state(window) {
                view(app, connect, client, dc);
            }
        }),
        0x14 => return 1,
        // WM_SYSCOLORCHANGE, WM_SETTINGCHANGE, WM_DISPLAYCHANGE
        0x15 | 0x1a | 0x7e => repaint(window),
        0x111 => {
            let (which, what) = ((first & 0xffff) as usize, first >> 16);
            let Some((app, _)) = state(window).filter(|_| (10..10 + FIELDS.len()).contains(&which)) else { return 0 };
            // EN_SETFOCUS
            if what == 0x100 {
                app.focus = act_of(Press::Field(which - 10));
                repaint(window);
            }
        }
        0x113 => repaint(window),
        0x100 if key(window, first as u32) => {}
        0x200 => {
            let Some((app, connect)) = state(window) else { return 0 };
            let hot = at(app, connect);
            if app.hot != hot {
                app.hot = hot;
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window, time: 0 });
                repaint(window);
            }
            let cursor = match hot { None => 32512, Some(Action::Dialog(Press::Field(_))) => 32513, _ => 32649 };
            SetCursor(LoadCursorW(0, cursor as *const u16));
        }
        0x2a3 => {
            if let Some((app, _)) = state(window) {
                app.hot = None;
            }
            repaint(window);
        }
        0x201 | 0x203 => {
            if let Some((app, connect)) = state(window) {
                (app.pressed, app.keys) = (at(app, connect), false);
                SetCapture(window);
                repaint(window);
            }
        }
        0x202 => {
            let Some((app, connect)) = state(window) else { return 0 };
            let action = app.pressed.take().filter(|&pressed| at(app, connect) == Some(pressed));
            ReleaseCapture();
            if let Some(Action::Dialog(press)) = action {
                if let Some((app, connect)) = state(window).filter(|one| !one.1.busy) {
                    if !matches!(press, Press::Show | Press::Field(_)) {
                        app.focus = act_of(press);
                        SetFocus(window);
                    }
                    if let Press::Field(at) = press {
                        // Ein Klick neben den Text wählt nicht alles aus.
                        SetFocus(app.fields[at]);
                        connect.scroll = 0;
                        return 0;
                    }
                }
                pressed(window, press);
            }
        }
        0x20a => {
            if let Some((_, connect)) = state(window) {
                connect.scroll -= high(first as i64) / 2;
            }
            update(window);
        }
        FOUND => found(window, *Box::from_raw(second as *mut Found)),
        LINKED => linked(window, *Box::from_raw(second as *mut Linked)),
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}
/// `path` ist leer oder schon ein Gerät oder eine Freigabe.
pub unsafe fn run(module: u64, path: &str) -> u32 {
    let (class, title) = (wide(CLASS), wide(TITLE));
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    RegisterClassExW(&Class { size: size_of::<Class>() as u32, style: 0, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32), cursor: LoadCursorW(0, 32512 as *const u16),
        background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) });
    let mut work = Rect::default();
    SystemParametersInfoW(0x30, 0, &mut work, 0);
    // WS_CAPTION, WS_SYSMENU, WS_MINIMIZEBOX, WS_CLIPCHILDREN
    let window = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), 0x02ca_0000, work.left + (work.width() - WIDTH) / 2, work.top + ((work.height() - 520) / 2).max(0), WIDTH, 480, 0, 0, module, 0);
    if window == 0 {
        return 1;
    }
    let mut fields = [0; FIELD_COUNT];
    for (at, _) in FIELDS {
        // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL, beim Kennwort ES_PASSWORD
        fields[at] = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), 0x4401_0080 | if at == PASSWORD { 0x20 } else { 0 }, 0, 0, 10, 10, window, 10 + at as u64, 0, 0);
        SendMessageW(fields[at], 0x30, GetStockObject(17), 0);
        SendMessageW(fields[at], 0xc5, MOST as u64, 0);
    }
    SendMessageW(fields[PASSWORD], 0xcc, 0x2022, 0);
    SendMessageW(fields[HOST], 0x1501, 1, wide("\\\\nas oder 192.168.1.20").as_ptr() as i64);
    let mut new = App::new(fields);
    new.connect = Some(Connect { step: Step::Form, server: String::new(), wanted: None, user: String::new(), secret: None, sealed: false, shares: Vec::new(), keep: true, again: true, visible: false,
        fault: None, run: 0, busy: false, jobs: 0, mine: Vec::new(), closing: false, scroll: 0 });
    SetWindowLongPtrW(window, -21, Box::into_raw(Box::new(new)) as i64);
    update(window);
    ShowWindow(window, 5);
    open(window, path);
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        if message[1] as u32 == 0x100 && message[0] != window && key(window, message[2] as u32) {
            continue;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    0
}
/// Füllt aus, was schon bekannt ist. Ist dafür nichts mehr zu fragen, geht es gleich weiter: Dieses Gerät hat der Benutzer gerade selbst gewählt.
unsafe fn open(window: u64, path: &str) {
    let Some((app, connect)) = state(window) else { return };
    let Some((server, wanted)) = parse(path) else { return focus(window, Press::Field(HOST), false) };
    SetWindowTextW(app.fields[HOST], wide(&format!(r"\\{server}{}", wanted.as_ref().map_or(String::new(), |share| format!(r"\{share}")))).as_ptr());
    let user = net::devices().into_iter().find(|device| equal(&device.server, &server)).map_or(String::new(), |device| device.user);
    SetWindowTextW(app.fields[USER], wide(&user).as_ptr());
    let secret = net::login(&server);
    let known = net::is_known(&server);
    (connect.server, connect.wanted) = (server, wanted);
    if known || !user.is_empty() && secret.is_some() {
        return begin(window, if known { String::new() } else { user }, secret);
    }
    focus(window, Press::Field(if user.is_empty() { USER } else { PASSWORD }), false);
}
