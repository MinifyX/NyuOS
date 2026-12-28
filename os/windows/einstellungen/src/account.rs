// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Konto“: das eigene mit Bild und Kennwort, sperren und abmelden, und für Administratoren die der anderen
use crate::{accounts::{self, change, Account, Accounts}, card, color, face::{self, Crop, Loaded, Source, MOTIFS}, font, pick_as, wallpaper::UNREADABLE, wide, write, Action, App, EDGE, HEAD, LINE, NAME, RULE, SIGNIN, side, TILE_GAP};
use alloc::{format, string::String, vec, vec::Vec};
use client::ntdll::*;
use grafik::{sign, theme::*, Rect};
use gui::{template::*, *};
use nt::{account::*, lock::{END_LOCK, END_SIGN_OUT}, Status};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    Lock,
    SignOut,
    Add,
    /// Klappt die Knöpfe zu einem anderen Konto auf
    Open(u32),
    /// Unterseite mit PIN und Kennwort, siehe `signin.rs`
    SignIn,
    Rename(u32),
    Password(u32),
    Rights(u32),
    Remove(u32),
    /// Öffnet und schließt die Auswahl des Bilds
    Pick(u32),
    /// Dasselbe mit einem Klick auf das eigene Bild
    Portrait,
    /// Ab hier geht es um das Konto, dessen Auswahl offen ist: Anfangsbuchstabe, Vorlage, Datei, Ausschnitt, kein Bild
    Letter,
    Motif(usize),
    Choose,
    Crop,
    Clear,
    /// Das Bild beim Ausschneiden und der Regler daneben
    View,
    Zoom,
    Apply,
    Cancel,
}
const LEAVE: i32 = 60;
/// Höhe einer Reihe Knöpfe
const BUTTONS: i32 = 40;
/// Das eigene Bild, eines zur Auswahl und der Abstand dazwischen
const PORTRAIT: i32 = 76;
const CHOICE: i32 = 56;
const BETWEEN: i32 = 14;
/// Das Bild beim Ausschneiden, der Regler und sein Knopf
const VIEW: i32 = 240;
const TRACK: i32 = 200;
const KNOB: i32 = 22;

#[derive(Default)]
pub struct Page {
    accounts: Accounts,
    open: Option<u32>,
    font: u64,
    /// Bilder der Konten, die eins haben, wie sie im Kernel stehen
    faces: Vec<(u32, Vec<u32>)>,
    /// Die Vorlagen in derselben Größe
    motifs: Vec<Vec<u32>>,
    /// Für dieses Konto ist die Auswahl offen.
    picking: Option<u32>,
    /// Woher die Bilder kamen, soweit es feststeht: Vorlage oder Pfad und der Ausschnitt
    origins: Vec<(u32, String, Crop)>,
    /// Hier wird gerade ausgeschnitten.
    source: Option<Source>,
    /// Was die Maus hält, wo sie dabei anfing und der Ausschnitt von da
    held: Option<(Do, (i32, i32), Crop)>,
    loading: bool,
}
impl Page {
    pub fn refresh(&mut self) -> bool {
        let new = Accounts::read();
        let changed = new != self.accounts;
        self.accounts = new;
        if self.font == 0 {
            self.font = unsafe { font(18, 600) };
            self.motifs = (0..MOTIFS.len()).filter_map(face::motif).map(|whole| face::cut(&whole, Crop::middle(&whole), FACE_SIDE as i32)).collect();
            if let (Some(own), Some((name, crop))) = (self.accounts.own(), face::remembered()) {
                self.origins.push((own.id, name, crop));
            }
        }
        if changed {
            self.read_faces();
        }
        changed
    }
    fn read_faces(&mut self) {
        self.faces = self.accounts.list.iter().filter_map(|account| Some((account.id, accounts::face(account.id)?))).collect();
    }
    fn face(&self, id: u32) -> Option<&Vec<u32>> {
        self.faces.iter().find(|face| face.0 == id).map(|face| &face.1)
    }
    fn others(&self) -> &[Account] {
        let own = self.accounts.own().is_some() as usize;
        &self.accounts.list[own..]
    }
    /// Welche Auswahl den Ring bekommt. `None`: ein eigenes Bild
    fn chosen(&self, id: u32) -> Option<Do> {
        let Some(face) = self.face(id) else { return Some(Do::Letter) };
        let origin = || MOTIFS.iter().position(|motif| self.origins.iter().any(|origin| origin.0 == id && origin.1 == *motif));
        self.motifs.iter().position(|motif| motif == face).or_else(origin).map(Do::Motif)
    }
    /// Vorlage oder Datei hinter dem Bild und der Ausschnitt davon, sofern das noch feststeht
    fn origin(&self, id: u32) -> Option<(String, Option<Crop>)> {
        let known = self.origins.iter().find(|origin| origin.0 == id);
        match self.chosen(id)? {
            Do::Motif(at) => Some((MOTIFS[at].into(), known.filter(|known| known.1 == MOTIFS[at]).map(|known| known.2))),
            _ => None,
        }
    }
    fn file(&self, id: u32) -> Option<(String, Option<Crop>)> {
        let known = self.origins.iter().find(|origin| origin.0 == id).filter(|_| self.chosen(id).is_none())?;
        Some((known.1.clone(), Some(known.2)))
    }
    /// Setzt das Bild eines Kontos und merkt sich, woher es kommt.
    fn set(&mut self, id: u32, new: Option<(String, Crop, Vec<u32>)>) -> Result<(), String> {
        accounts::set_face(id, new.as_ref().map(|new| &new.2[..]))?;
        self.origins.retain(|origin| origin.0 != id);
        if self.accounts.own().is_some_and(|own| own.id == id) {
            let (name, crop) = new.as_ref().map_or(("", Crop { x: 0, y: 0, side: 0 }), |new| (&new.0, new.1));
            face::remember(name, crop);
        }
        if let Some((name, crop, _)) = new {
            self.origins.push((id, name, crop));
        }
        self.read_faces();
        Ok(())
    }
    pub fn is_cropping(&self) -> bool {
        self.source.is_some()
    }
    /// Eine Bilddatei ist gelesen, oder es ging nicht.
    pub fn loaded(&mut self, loaded: Loaded) -> Result<(), String> {
        self.loading = false;
        let whole = loaded.whole.ok_or(UNREADABLE)?;
        // Ein neues Bild wird nie einfach übernommen: Erst wählt man, welcher Teil zu sehen ist.
        if self.picking == Some(loaded.id) {
            let crop = loaded.crop.unwrap_or_else(|| Crop::middle(&whole));
            self.source = Some(Source { id: loaded.id, name: loaded.name, whole, crop });
        }
        Ok(())
    }
    fn text(&self, what: Do) -> (&'static str, i32) {
        let find = |id: u32| self.accounts.list.iter().find(|account| account.id == id);
        match what {
            Do::Lock => ("Sperren", 100),
            Do::SignOut => ("Abmelden …", 110),
            Do::Rename(_) => ("Umbenennen …", 126),
            Do::Password(id) if find(id).is_some_and(|account| account.secret) => ("Kennwort ändern …", 158),
            Do::Password(_) => ("Kennwort setzen …", 158),
            Do::Rights(id) if find(id).is_some_and(|account| account.admin) => ("Administratorrechte nehmen", 214),
            Do::Rights(_) => ("Zum Administrator machen", 204),
            Do::Remove(_) => ("Entfernen …", 110),
            Do::Pick(_) => ("Bild ändern", 108),
            Do::Choose => ("Bild auswählen …", 146),
            Do::Crop => ("Ausschnitt wählen", 144),
            Do::Clear => ("Entfernen", 96),
            Do::Apply => ("Übernehmen", 112),
            Do::Cancel => ("Abbrechen", 102),
            _ => ("", 0),
        }
    }
    /// Knöpfe nebeneinander, und in der nächsten Reihe weiter, wenn kein Platz mehr ist. Dazu die Unterkante
    fn flow(&self, area: Rect, buttons: &[Do]) -> (Vec<(Rect, Do)>, i32) {
        let (mut left, mut top) = (area.left, area.top);
        let places = buttons.iter().map(|&what| {
            let width = self.text(what).1;
            if left > area.left && left + width > area.right {
                (left, top) = (area.left, top + BUTTONS);
            }
            let place = Rect::sized(left, top, width, 32);
            left += width + 8;
            (place, what)
        }).collect();
        (places, top + BUTTONS)
    }
    /// Die Auswahl des Bilds unter ihrer Überschrift, dazu die Unterkante. `area` ist so breit wie der Inhalt der Karte.
    fn picker(&self, area: Rect, id: u32) -> (Vec<(Rect, Do)>, i32) {
        let top = area.top + 46;
        if self.source.is_some() {
            let view = Rect::sized(area.left, top, VIEW, VIEW);
            let beside = area.width() >= VIEW + 24 + TRACK;
            let (left, first) = if beside { (view.right + 24, view.top) } else { (area.left, view.bottom + 10) };
            let knob = Rect::sized(left, first + 76, TRACK, KNOB);
            let (buttons, bottom) = self.flow(Rect { left, top: knob.bottom + 22, ..area }, &[Do::Apply, Do::Cancel]);
            let mut items = vec![(view, Do::View), (knob, Do::Zoom)];
            items.extend(buttons);
            return (items, bottom.max(view.bottom + 8) + 8);
        }
        let columns = ((area.width() + BETWEEN) / (CHOICE + BETWEEN)).max(1);
        let place = |at: i32| Rect::sized(area.left + at % columns * (CHOICE + BETWEEN), top + at / columns * (CHOICE + BETWEEN), CHOICE, CHOICE);
        let mut items: Vec<_> = [Do::Letter].into_iter().chain((0..self.motifs.len()).map(Do::Motif)).zip(0..).map(|(what, at)| (place(at), what)).collect();
        let mut buttons = vec![Do::Choose];
        buttons.extend((self.origin(id).is_some() || self.file(id).is_some()).then_some(Do::Crop));
        buttons.extend(self.face(id).is_some().then_some(Do::Clear));
        let (buttons, bottom) = self.flow(Rect { top: items.last().map_or(top, |last| last.0.bottom) + BETWEEN, ..area }, &buttons);
        items.extend(buttons);
        (items, bottom + 8)
    }
    /// Karten: das eigene Konto, sein Bild, Kennwort und Name, sperren und abmelden, die anderen. Dazu alles, was man anklicken kann
    fn places(&self, client: &Rect, scroll: i32) -> ([Rect; 5], Vec<Rect>, Vec<(Rect, Do)>) {
        let (left, right, mut items) = (side(client) + EDGE, client.right - EDGE, Vec::new());
        let id = self.accounts.own().map_or(0, |own| own.id);
        let own = Rect::sized(left, HEAD - scroll, right - left, PORTRAIT + 2 * TILE_GAP);
        items.push((Rect::sized(left + TILE_GAP, own.top + TILE_GAP, PORTRAIT, PORTRAIT), Do::Portrait));
        items.push((Rect::sized(right - TILE_GAP - self.text(Do::Pick(id)).1, own.top + (own.height() - 32) / 2, self.text(Do::Pick(id)).1, 32), Do::Pick(id)));
        let mut choice = Rect { top: own.bottom, ..own };
        if self.picking == Some(id) {
            choice.top += 14;
            let (more, bottom) = self.picker(Rect { left: left + TILE_GAP, right: right - TILE_GAP, ..choice }, id);
            choice.bottom = bottom;
            items.extend(more);
        }
        let admin = self.accounts.admin();
        let rows: &[Do] = if admin { &[Do::SignIn, Do::Rename(id), Do::Add] } else { &[Do::SignIn, Do::Rename(id)] };
        let access = Rect::sized(left, choice.bottom + 14, right - left, RULE * rows.len() as i32);
        items.extend(rows.iter().zip(0..).map(|(&what, at)| (Rect::sized(left, access.top + RULE * at, access.width(), RULE), what)));
        let leave = Rect::new(left, access.bottom + 14, right, access.bottom + 14 + 2 * LEAVE);
        for (i, what) in [Do::Lock, Do::SignOut].into_iter().enumerate() {
            let width = self.text(what).1;
            items.push((Rect::sized(right - TILE_GAP - width, leave.top + LEAVE * i as i32 + 14, width, 32), what));
        }
        let mut others = Rect::new(left, leave.bottom + 54, right, leave.bottom + 54);
        let mut rows = Vec::new();
        for account in self.others() {
            let mut row = Rect { top: others.bottom, bottom: others.bottom + RULE, ..others };
            if admin {
                items.push((row, Do::Open(account.id)));
                if self.open == Some(account.id) {
                    let id = account.id;
                    let area = Rect { left: left + TILE_GAP + 52, right: right - TILE_GAP, top: row.bottom, bottom: row.bottom };
                    let (buttons, bottom) = self.flow(area, &[Do::Pick(id), Do::Rename(id), Do::Password(id), Do::Rights(id), Do::Remove(id)]);
                    items.extend(buttons);
                    row.bottom = bottom + 6;
                    if self.picking == Some(id) {
                        let (more, bottom) = self.picker(Rect { top: row.bottom, ..area }, id);
                        items.extend(more);
                        row.bottom = bottom;
                    }
                }
            }
            others.bottom = row.bottom;
            rows.push(row);
        }
        if rows.is_empty() {
            others.bottom += RULE;
        }
        ([own, choice, access, leave, others], rows, items)
    }
    pub fn bottom(&self, client: &Rect, scroll: i32) -> i32 {
        self.places(client, scroll).0[4].bottom
    }
    pub fn items(&self, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        self.places(client, scroll).2.into_iter().map(|(area, what)| (area, action_of(what))).collect()
    }
    /// Rund, mit dem Bild oder dem Anfangsbuchstaben, wie auf dem Anmeldebild
    unsafe fn portrait(&self, dc: u64, font: u64, area: &Rect, account: &Account) {
        match self.face(account.id) {
            Some(pixels) => face::circle(dc, area, pixels),
            None => letter(dc, font, area, &account.name),
        }
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect) {
        let (normal, [large, section]) = (GetStockObject(17), app.fonts);
        let ([own, choice, access, leave, others], rows, items) = self.places(client, app.scroll);
        card(dc, &own);
        if let Some(account) = self.accounts.own() {
            let place = Rect::sized(own.left + TILE_GAP, own.top + TILE_GAP, PORTRAIT, PORTRAIT);
            self.portrait(dc, large, &place, account);
            // Der Stift sitzt auf dem Rand.
            let badge = Rect::sized(place.right - 24, place.bottom - 26, 28, 28);
            round(dc, &badge, 14, color(SURFACE), color(SURFACE));
            round(dc, &badge.grown(-2), 12, color(ACCENT), color(ACCENT));
            face::icon(dc, &badge.grown(-7), sign::PEN, ON_ACCENT, ACCENT);
            let text = Rect { left: place.right + TILE_GAP, right: own.right - TILE_GAP - 120, ..own };
            let middle = (own.top + own.bottom) / 2;
            write(dc, self.font, Rect { top: middle - 25, bottom: middle + 1, ..text }, INK, &account.name, LINE);
            write(dc, normal, Rect { top: middle + 1, bottom: middle + 23, ..text }, MUTED, if account.admin { "Administrator" } else { "Benutzer" }, LINE);
        }
        if choice.bottom > own.bottom {
            card(dc, &choice);
            self.title(dc, section, &choice, choice.left + TILE_GAP);
        }
        card(dc, &access);
        for at in 1..access.height() / RULE {
            let top = access.top + RULE * at;
            fill(dc, &Rect::new(access.left + TILE_GAP, top, access.right - TILE_GAP, top + 1), color(HAIRLINE));
        }
        card(dc, &leave);
        let hint = client::shortcuts::text(nt::shortcut::Act::Lock).map_or_else(|| "Programme laufen weiter.".into(), |keys| format!("Programme laufen weiter. Geht auch mit {keys}."));
        crate::label(dc, &Rect { bottom: leave.top + LEAVE, ..leave }, "Sperren", &hint, 116);
        fill(dc, &Rect::new(leave.left + TILE_GAP, leave.top + LEAVE, leave.right - TILE_GAP, leave.top + LEAVE + 1), color(HAIRLINE));
        crate::label(dc, &Rect { top: leave.top + LEAVE, ..leave }, "Abmelden", "Schließt alle Programme.", 126);
        write(dc, section, Rect { top: others.top - 38, bottom: others.top - 12, ..others }, INK, "Andere Konten", LINE);
        card(dc, &others);
        if rows.is_empty() {
            let text = if self.accounts.admin() { "Hier meldet sich noch niemand anderes an." } else { "Niemand anderes. Konten legt ein Administrator an." };
            write(dc, normal, Rect { left: others.left + TILE_GAP, right: others.right - TILE_GAP, ..others }, MUTED, text, LINE);
        }
        for (i, (account, row)) in self.others().iter().zip(&rows).enumerate() {
            if i > 0 {
                fill(dc, &Rect::new(row.left + TILE_GAP, row.top, row.right - TILE_GAP, row.top + 1), color(HAIRLINE));
            }
            let action = Action::Account(Do::Open(account.id));
            let focus = app.keys && app.focus == action;
            if focus || app.hot == Some(action) {
                let area = Rect::new(row.left + 6, row.top + 5, row.right - 6, row.top + RULE - 5);
                round(dc, &area, CONTROL_RADIUS, color(ELEVATED), color(if focus { CONTROL } else { ELEVATED }));
            }
            self.portrait(dc, section, &Rect::sized(row.left + TILE_GAP, row.top + 10, 40, 40), account);
            let line = Rect { left: row.left + TILE_GAP + 52, right: row.right - TILE_GAP - 30, bottom: row.top + RULE, ..*row };
            write(dc, normal, Rect { top: row.top + 10, bottom: row.top + 31, ..line }, INK, &account.name, LINE);
            write(dc, normal, Rect { top: row.top + 30, bottom: row.top + 50, ..line }, MUTED, &about(account), LINE);
            if self.accounts.admin() {
                arrow(dc, row.right - TILE_GAP - 12, row.top + RULE / 2, self.open == Some(account.id));
            }
            if self.picking == Some(account.id) && self.open == self.picking {
                if let Some(first) = items.iter().find(|item| matches!(item.1, Do::Letter | Do::View)) {
                    self.title(dc, section, &Rect { top: first.0.top - 46, ..*row }, line.left);
                }
            }
        }
        for (area, what) in items {
            self.item(app, dc, &area, what, large);
        }
    }
    /// Überschrift der Auswahl
    unsafe fn title(&self, dc: u64, font: u64, card: &Rect, left: i32) {
        let text = match (self.is_cropping(), self.loading) {
            (true, _) => "Ausschnitt wählen",
            (_, true) => "Das Bild wird gelesen …",
            _ => "Bild für dieses Konto",
        };
        write(dc, font, Rect::new(left, card.top + 12, card.right - TILE_GAP, card.top + 36), INK, text, LINE);
    }
    unsafe fn item(&self, app: &App, dc: u64, area: &Rect, what: Do, large: u64) {
        let (action, picking) = (action_of(what), self.picking.unwrap_or(0));
        let own = self.accounts.own().map_or(0, |own| own.id);
        let (hot, focus) = (app.hot == Some(action), app.keys && app.focus == action);
        match what {
            Do::Open(_) | Do::Portrait => {}
            Do::SignIn => {
                let secret = self.accounts.own().is_some_and(|own| own.secret);
                let about = if self.accounts.pin.is_some() { "PIN und Kennwort" } else if secret { "Kennwort" } else { "Noch kein Kennwort, jeder kann sich hier anmelden" };
                face::row(app, dc, area, action, sign::KEY, "Anmelden", about);
            }
            Do::Rename(id) if id == own => face::row(app, dc, area, action, sign::PEN, "Umbenennen", ""),
            Do::Add => face::row(app, dc, area, action, sign::PLUS, "Weiteres Konto anlegen", ""),
            Do::Letter | Do::Motif(_) => {
                let chosen = self.chosen(picking) == Some(what);
                if chosen || focus || hot {
                    // Erst der Ring, dann ein heller Abstand, dann das Bild
                    let edge = color(if chosen && !focus { ACCENT } else if focus { INK } else { BORDER });
                    round(dc, &area.grown(5), CHOICE / 2 + 5, edge, edge);
                    round(dc, &area.grown(2), CHOICE / 2 + 2, color(SURFACE), color(SURFACE));
                }
                match what {
                    Do::Motif(at) => face::circle(dc, area, &self.motifs[at]),
                    _ => letter(dc, large, area, self.accounts.list.iter().find(|account| account.id == picking).map_or("", |account| &account.name)),
                }
            }
            Do::View => {
                let Some(source) = &self.source else { return };
                if focus {
                    round(dc, &area.grown(3), CONTROL_RADIUS + 3, color(SURFACE), color(INK));
                }
                face::view(dc, area, source, source.crop);
            }
            Do::Zoom => {
                let Some(source) = &self.source else { return };
                let text = Rect { top: area.top - 74, bottom: area.top - 52, right: area.left + TRACK + 40, ..*area };
                write(dc, GetStockObject(17), text, MUTED, "Zieh das Bild an seinen Platz.", LINE);
                write(dc, GetStockObject(17), Rect { top: area.top - 30, bottom: area.top - 8, ..text }, INK, "Größe", LINE);
                let (middle, zoom) = (area.top + KNOB / 2, source.crop.zoom(&source.whole));
                let bar = Rect { top: middle - 2, bottom: middle + 2, ..*area };
                let knob = Rect::sized(area.left + (area.width() - KNOB) * zoom / 100, area.top, KNOB, KNOB);
                round(dc, &bar, 2, color(BORDER), color(BORDER));
                round(dc, &Rect { right: knob.left + KNOB / 2, ..bar }, 2, color(ACCENT), color(ACCENT));
                if focus {
                    round(dc, &knob.grown(3), KNOB / 2 + 3, color(SURFACE), color(INK));
                }
                round(dc, &knob, KNOB / 2, color(SURFACE), color(if hot || focus { INK } else { CONTROL }));
            }
            Do::Choose | Do::Apply => {
                round(dc, area, CONTROL_RADIUS, color(ACCENT), color(if focus { INK } else { ACCENT }));
                if focus {
                    round(dc, &area.grown(-2), CONTROL_RADIUS - 2, color(ACCENT), color(ON_ACCENT));
                }
                write(dc, GetStockObject(17), *area, ON_ACCENT, self.text(what).0, LINE | 1);
            }
            Do::Pick(id) if self.picking == Some(id) => {
                round(dc, area, CONTROL_RADIUS, color(ELEVATED), color(if focus { CONTROL } else { BORDER }));
                write(dc, GetStockObject(17), *area, INK, self.text(what).0, LINE | 1);
            }
            _ => app.button(dc, area, action, self.text(what).0),
        }
    }

    /// Die Maus greift das Bild beim Ausschneiden oder den Regler. `false`: Da gibt es nichts zu ziehen.
    pub fn grab(&mut self, client: &Rect, scroll: i32, what: Do, x: i32, y: i32) -> bool {
        let Some(source) = self.source.as_ref().filter(|_| matches!(what, Do::View | Do::Zoom)) else { return false };
        self.held = Some((what, (x, y), source.crop));
        self.drag(client, scroll, x, y);
        true
    }
    pub fn dragging(&self) -> bool {
        self.held.is_some()
    }
    pub fn let_go(&mut self) {
        self.held = None;
    }
    pub fn drag(&mut self, client: &Rect, scroll: i32, x: i32, y: i32) {
        let track = self.places(client, scroll).2.into_iter().find(|item| item.1 == Do::Zoom).map(|item| item.0);
        let (Some((what, from, first)), Some(source), Some(track)) = (self.held, &mut self.source, track) else { return };
        source.crop = if what == Do::Zoom {
            let long = track.width() - KNOB;
            source.crop.zoomed(&source.whole, ((x - track.left - KNOB / 2).clamp(0, long) * 100 + long / 2) / long)
        } else {
            first.moved(&source.whole, (x - from.0) * first.side / VIEW, (y - from.1) * first.side / VIEW)
        };
    }
    /// Pfeiltasten beim Ausschneiden, Escape bricht es ab. `false`: Die Taste hat damit nichts zu tun.
    pub fn key(&mut self, what: Option<Do>, code: u32) -> bool {
        let Some(source) = &mut self.source else { return false };
        let (crop, step) = (source.crop, (source.crop.side / 20).max(1));
        let zoom = crop.zoom(&source.whole);
        source.crop = match (what, code) {
            (_, 0x1b) => {
                (self.source, self.held) = (None, None);
                return true;
            }
            (Some(Do::View), 0x25) => crop.moved(&source.whole, -step, 0),
            (Some(Do::View), 0x26) => crop.moved(&source.whole, 0, -step),
            (Some(Do::View), 0x27) => crop.moved(&source.whole, step, 0),
            (Some(Do::View), 0x28) => crop.moved(&source.whole, 0, step),
            (Some(Do::Zoom), 0x25) => crop.zoomed(&source.whole, zoom - 5),
            (Some(Do::Zoom), 0x27) => crop.zoomed(&source.whole, zoom + 5),
            (Some(Do::Zoom), 0x24) => crop.zoomed(&source.whole, 0),
            (Some(Do::Zoom), 0x23) => crop.zoomed(&source.whole, 100),
            _ => return false,
        };
        true
    }
    pub unsafe fn act(&mut self, window: u64, what: Do) {
        let find = |id: u32| self.accounts.list.iter().find(|account| account.id == id).cloned();
        let result = match what {
            Do::Lock | Do::SignOut => {
                if what == Do::SignOut && !ask(window, "Abmelden? Alle Programme schließen sich. Was noch nicht gespeichert ist, geht verloren.") {
                    return;
                }
                match NyuEndSession(if what == Do::Lock { END_LOCK } else { END_SIGN_OUT }) {
                    Status::SUCCESS => Ok(()),
                    _ => Err(String::from("Das geht gerade nicht.")),
                }
            }
            Do::Open(id) => {
                self.open = if self.open == Some(id) { None } else { Some(id) };
                let own = self.accounts.own().map(|own| own.id);
                if self.picking != own {
                    (self.picking, self.source) = (None, None);
                }
                return;
            }
            Do::Pick(_) | Do::Portrait => {
                let id = if let Do::Pick(id) = what { Some(id) } else { self.accounts.own().map(|own| own.id) };
                self.picking = if self.picking == id { None } else { id };
                self.source = None;
                return;
            }
            Do::Add => {
                Form::add().show(window);
                Ok(())
            }
            Do::Rename(id) | Do::Password(id) | Do::Rights(id) | Do::Remove(id) => {
                let Some(account) = find(id) else { return };
                match what {
                    Do::Rename(_) => {
                        Form::rename(&account).show(window);
                        Ok(())
                    }
                    Do::Password(_) => {
                        Form::password(&account).show(window);
                        Ok(())
                    }
                    Do::Rights(_) => change(if account.admin { ACCOUNT_SET_USER } else { ACCOUNT_SET_ADMIN }, id, ""),
                    _ if !ask(window, &format!("Konto von {} entfernen? Die Dateien bleiben unter C:\\Benutzer\\{} liegen.", account.name, account.folder)) => return,
                    _ => change(ACCOUNT_REMOVE, id, ""),
                }
            }
            // Das macht die Maus oder eine Taste.
            Do::View | Do::Zoom | Do::SignIn => return,
            _ => {
                let Some(id) = self.picking else { return };
                self.act_picture(window, id, what)
            }
        };
        if let Some(message) = result.err().filter(|message| !message.is_empty()) {
            MessageBoxW(window, wide(&message).as_ptr(), wide(NAME).as_ptr(), 0x30);
        }
    }
    unsafe fn act_picture(&mut self, window: u64, id: u32, what: Do) -> Result<(), String> {
        const BUSY: &str = "Dafür reicht der Speicher nicht.";
        match what {
            Do::Letter | Do::Clear if self.face(id).is_none() => Ok(()),
            Do::Letter | Do::Clear => self.set(id, None),
            Do::Motif(at) => {
                let whole = face::motif(at).ok_or(BUSY)?;
                self.set(id, Some((MOTIFS[at].into(), Crop::middle(&whole), self.motifs[at].clone())))
            }
            Do::Choose => {
                let Some(name) = pick_as(window, "Bild auswählen") else { return Ok(()) };
                self.loading = face::load(window, id, name, None);
                if self.loading { Ok(()) } else { Err(BUSY.into()) }
            }
            Do::Crop => {
                if let Some((name, crop)) = self.file(id) {
                    self.loading = face::load(window, id, name, crop);
                    return if self.loading { Ok(()) } else { Err(BUSY.into()) };
                }
                let Some((name, crop)) = self.origin(id) else { return Ok(()) };
                let whole = MOTIFS.iter().position(|motif| *motif == name).and_then(face::motif).ok_or(BUSY)?;
                let crop = crop.unwrap_or(Crop::middle(&whole));
                self.source = Some(Source { id, name, whole, crop });
                Ok(())
            }
            Do::Apply => {
                let Some(source) = &self.source else { return Ok(()) };
                let new = (source.name.clone(), source.crop, face::cut(&source.whole, source.crop, FACE_SIDE as i32));
                self.set(source.id, Some(new))?;
                self.source = None;
                Ok(())
            }
            Do::Cancel => {
                self.source = None;
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
/// Zur Unterseite führt dieselbe Zeile wie von überall.
fn action_of(what: Do) -> Action {
    if what == Do::SignIn { Action::Page(SIGNIN) } else { Action::Account(what) }
}
fn about(account: &Account) -> String {
    format!("{}, {}", if account.admin { "Administrator" } else { "Benutzer" }, if account.secret { "mit Kennwort" } else { "ohne Kennwort" })
}
/// Ja oder Nein, vorausgewählt ist Nein.
unsafe fn ask(window: u64, text: &str) -> bool {
    MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x134) == 6
}
/// Rund, mit dem Anfangsbuchstaben
unsafe fn letter(dc: u64, font: u64, area: &Rect, name: &str) {
    round(dc, area, area.width() / 2, color(ACCENT), color(ACCENT));
    let first: String = name.chars().next().unwrap_or(' ').to_uppercase().collect();
    write(dc, font, *area, ON_ACCENT, &first, LINE | 1);
}
unsafe fn arrow(dc: u64, x: i32, y: i32, open: bool) {
    let pen = CreatePen(0, 2, color(MUTED));
    let old = SelectObject(dc, pen);
    let by = if open { -2 } else { 2 };
    MoveToEx(dc, x - 5, y - by, core::ptr::null_mut());
    LineTo(dc, x, y + by);
    LineTo(dc, x + 5, y - by);
    SelectObject(dc, old);
    DeleteObject(pen);
}

const NAME_FIELD: i32 = 10;
const OLD: i32 = 11;
const NEW: i32 = 12;
const AGAIN: i32 = 13;
const ADMIN: i32 = 14;
/// Kleiner Dialog mit ein paar Feldern
struct Form {
    title: &'static str,
    fine: &'static str,
    id: u32,
    name: Option<String>,
    old: bool,
    new: bool,
    admin: bool,
}
impl Form {
    fn add() -> Self {
        Form { title: "Konto anlegen", fine: "Anlegen", id: 0, name: Some(String::new()), old: false, new: true, admin: true }
    }
    fn rename(account: &Account) -> Self {
        Form { title: "Konto umbenennen", fine: "Umbenennen", id: account.id, name: Some(account.name.clone()), old: false, new: false, admin: false }
    }
    fn password(account: &Account) -> Self {
        Form { title: if account.own { "Dein Kennwort" } else { "Neues Kennwort" }, fine: "Speichern", id: account.id, name: None, old: account.own && account.secret, new: true, admin: false }
    }
    unsafe fn show(self, window: u64) {
        const EDITS: u32 = TAB | 0x80_0080; // WS_BORDER, ES_AUTOHSCROLL
        const SECRET: u32 = EDITS | 0x20;
        let height = 34 + 20 * (self.name.is_some() as i16 + self.old as i16 + 2 * self.new as i16) + if self.new { 16 } else { 0 } + if self.admin { 16 } else { 0 };
        let mut template = Template::new(self.title, 220, height);
        let mut top = 8;
        let fields = [(self.name.is_some(), NAME_FIELD, "&Name:", EDITS), (self.old, OLD, "&Bisheriges Kennwort:", SECRET),
            (self.new, NEW, if self.name.is_some() { "&Kennwort:" } else { "&Neues Kennwort:" }, SECRET), (self.new, AGAIN, "Noch &einmal:", SECRET)];
        for (_, number, label, style) in fields.into_iter().filter(|field| field.0) {
            template = template.add(STATIC, 0xffff, VISIBLE, [8, top + 3, 82, 10], label).add(EDIT, number as u16, style, [92, top, 120, 15], "");
            top += 20;
        }
        if self.new {
            template = template.add(STATIC, 0xffff, VISIBLE, [92, top, 124, 10], "Leer lassen heißt: ohne Kennwort");
            top += 16;
        }
        if self.admin {
            template = template.add(BUTTON, ADMIN as u16, TAB | 3, [92, top, 120, 12], "Ist &Administrator");
            top += 16;
        }
        template.add(BUTTON, 1, TAB | 1, [88, top + 4, 60, 15], self.fine).add(BUTTON, 2, TAB, [152, top + 4, 60, 15], "Abbrechen")
            .show(window, form, &raw const self as i64);
    }
    /// Der Knopf wurde gedrückt. `false`: Es gibt noch etwas zu verbessern.
    unsafe fn finish(&self, dialog: u64) -> bool {
        let read = |number: i32| String::from_utf16_lossy(&item_text(dialog, number));
        let (name, old, new, again) = (read(NAME_FIELD), read(OLD), read(NEW), read(AGAIN));
        let (result, field) = if self.new && new != again {
            (Err(String::from("Die beiden Kennwörter sind verschieden.")), AGAIN)
        } else if self.name.is_some() && self.new {
            let admin = IsDlgButtonChecked(dialog, ADMIN) == 1;
            (change(if admin { ACCOUNT_ADD_ADMIN } else { ACCOUNT_ADD }, 0, &format!("{}\0{new}", name.trim())), NAME_FIELD)
        } else if self.name.is_some() {
            (change(ACCOUNT_RENAME, self.id, name.trim()), NAME_FIELD)
        } else {
            (change(ACCOUNT_PASSWORD, self.id, &format!("{old}\0{new}")), if self.old { OLD } else { NEW })
        };
        for mut text in [old, new, again] {
            // Kennwörter bleiben nicht im Speicher liegen.
            text.as_bytes_mut().iter_mut().for_each(|byte| core::ptr::write_volatile(byte, 0));
        }
        if let Err(message) = result {
            if message.is_empty() {
                return false; // Selbst nein gesagt, der Dialog bleibt offen.
            }
            MessageBoxW(dialog, wide(&message).as_ptr(), wide(self.title).as_ptr(), 0x30);
            SetFocus(GetDlgItem(dialog, field));
            SendDlgItemMessageW(dialog, field, 0xb1, 0, -1); // EM_SETSEL
            return false;
        }
        true
    }
}
unsafe extern "system" fn form(dialog: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x110 => {
            SetWindowLongPtrW(dialog, 16, second); // DWLP_USER
            let form = &*(second as *const Form);
            for (number, most) in [(NAME_FIELD, 20), (OLD, 200), (NEW, 200), (AGAIN, 200)] {
                SendDlgItemMessageW(dialog, number, 0xc5, most, 0); // EM_LIMITTEXT
            }
            if let Some(name) = &form.name {
                SetDlgItemTextW(dialog, NAME_FIELD, wide(name).as_ptr());
            }
            1
        }
        0x111 => {
            let form = &*(GetWindowLongPtrW(dialog, 16) as *const Form);
            match first as u16 {
                2 => drop(EndDialog(dialog, 0)),
                1 if form.finish(dialog) => drop(EndDialog(dialog, 1)),
                _ => return 0,
            }
            1
        }
        _ => 0,
    }
}
