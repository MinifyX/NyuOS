// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Dialoge eines Pakets: Tabellen `Dialog`, `Control`, `ControlEvent`, `ControlCondition` und `EventMapping`.
//!
//! Hier steht, was zu sehen ist und was ein Knopf bewirkt. Die Fenster selbst baut ein `Screen`. Während die Dialoge laufen, ändert sich am
//! Rechner nichts: `ExecuteAction` gibt nur weiter, was jemand gewählt hat, und die Installation beginnt damit von vorn. So steht jede Wahl
//! auch auf der Karte, die nach Administratorrechten fragt.
//!
//! Dialoge, die ohne zu warten neben der Installation stehen, zeigt NyuOS nicht. Dafür gibt es die eigene Fortschrittsanzeige.
use super::{folder_of, is_safe, plan, products::state::{ABSENT, LOCAL}, Flow, Session, Stop};
use crate::{code, condition::Verdict, record::number, Record};
use alloc::{collections::{BTreeMap, BTreeSet}, format, rc::Rc, string::{String, ToString}, vec::Vec};

/// Tiefer öffnet kein Dialog den nächsten.
const DEEPEST: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Text,
    Button,
    Line,
    Group,
    Picture,
    Edit,
    Check,
    Radio,
    /// Zum Aufklappen
    Combo,
    List,
    /// Die Merkmale
    Features,
    /// Nur zum Lesen, meist RTF
    Document,
    Progress,
    Link,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Choice {
    pub value: String,
    pub text: String,
    /// Links, oben, Breite, Höhe im Steuerelement. Nur bei `Radio`
    pub area: [i32; 4],
}
#[derive(Clone, PartialEq, Debug)]
pub struct Branch {
    pub name: String,
    pub title: String,
    pub depth: usize,
    pub on: bool,
    pub open: bool,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Style {
    pub face: String,
    pub size: i32,
    /// 0xBBGGRR
    pub color: i32,
    /// 1 fett, 2 kursiv, 4 unterstrichen, 8 durchgestrichen
    pub bits: i32,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Item {
    pub name: String,
    pub kind: Kind,
    /// Links, oben, Breite, Höhe in Einheiten des Installers
    pub area: [i32; 4],
    pub attributes: i32,
    pub text: String,
    pub style: Option<Style>,
    pub value: String,
    pub choices: Vec<Choice>,
    pub branches: Vec<Branch>,
    pub data: Option<Rc<Vec<u8>>>,
    pub visible: bool,
    pub enabled: bool,
    /// Eingabe drückt ihn.
    pub is_default: bool,
    raw: String,
    source: String,
    help: String,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Page {
    pub name: String,
    pub title: String,
    pub size: [i32; 2],
    /// In der Reihenfolge der Tabulatortaste
    pub items: Vec<Item>,
    cancel: String,
    raw_title: String,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Input {
    Press(usize),
    Value(usize, String),
    /// Ein Eintrag wurde doppelt angeklickt.
    Open(usize),
    /// Ein Merkmal ausgewählt, und wenn es sich ändern soll, wie
    Feature(usize, String, Option<bool>),
    Close,
}
pub trait Screen {
    /// Zeigt den Dialog so, wie er jetzt ist, und wartet auf eine Eingabe.
    fn ask(&self, page: &Page) -> Input;
    fn close(&self, name: &str);
    fn tell(&self, text: &str);
    /// Installiert mit diesen Eigenschaften. Die Zahl ist das Ende von `msiexec`.
    fn execute(&self, properties: &[(String, String)]) -> u32;
}
/// Womit ein Dialog endet
enum End {
    Return,
    Exit,
    New(String),
}
/// Wie es nach einem Ereignis weitergeht
enum Turn {
    Next,
    /// Etwas stimmt nicht, der Rest entfällt.
    Stay,
    End(End),
}
/// Was über die Dialoge hinweg gilt
pub(super) struct Talk {
    screen: Rc<dyn Screen>,
    /// Die Eigenschaften am Anfang
    before: BTreeMap<String, String>,
    /// Hat jemand Merkmale gewählt?
    pub picked: bool,
    /// Das gewählte Merkmal in der Liste
    feature: String,
    depth: usize,
    restart: bool,
}
/// `{\Schrift}Text` in beides zerlegt
fn split_style(text: &str) -> (Option<&str>, &str) {
    let inside = text.strip_prefix("{\\").or_else(|| text.strip_prefix("{&")).and_then(|rest| rest.split_once('}'));
    inside.map_or((None, text), |(style, rest)| (Some(style), rest))
}
fn kind_of(name: &str) -> Option<Kind> {
    Some(match name {
        "Text" => Kind::Text,
        "PushButton" => Kind::Button,
        "Line" => Kind::Line,
        "GroupBox" => Kind::Group,
        "Bitmap" | "Icon" => Kind::Picture,
        "Edit" | "PathEdit" | "MaskedEdit" => Kind::Edit,
        "CheckBox" => Kind::Check,
        "RadioButtonGroup" => Kind::Radio,
        "ComboBox" | "VolumeSelectCombo" | "DirectoryCombo" => Kind::Combo,
        "ListBox" | "ListView" | "DirectoryList" | "VolumeCostList" => Kind::List,
        "SelectionTree" => Kind::Features,
        "ScrollableText" => Kind::Document,
        "ProgressBar" => Kind::Progress,
        "Hyperlink" => Kind::Link,
        _ => return None,
    })
}
fn megabytes(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1 << 20))
}

impl Session {
    /// Gibt es überhaupt etwas zu zeigen?
    pub fn has_dialogs(&self) -> bool {
        !self.rows("SELECT `Dialog` FROM `Dialog`", &[]).is_empty() && !self.rows(&format!("SELECT `Action` FROM `{}`", self.dialog_table()), &[]).is_empty()
    }
    fn dialog_table(&self) -> &'static str {
        if self.get("ACTION") == "ADMIN" { "AdminUISequence" } else { "InstallUISequence" }
    }
    /// Zeigt die Dialoge und installiert, wenn jemand das will.
    pub fn talk(&mut self, screen: Rc<dyn Screen>) -> u32 {
        self.talk = Some(Talk { screen, before: self.properties.clone(), picked: false, feature: String::new(), depth: 0, restart: false });
        if self.get("ACTION").is_empty() {
            self.set("ACTION", "INSTALL");
        }
        let table = self.dialog_table();
        let done = self.sequence(table);
        let (code, last) = match done {
            Ok(()) | Err(Stop::Enough) => (code::SUCCESS, -1),
            Err(Stop::CANCELED) => (code::USER_EXIT, -2),
            Err(stop) => (stop.code(), -3),
        };
        // Diese Zeilen haben feste Nummern: fertig, abgebrochen, gescheitert.
        let row = self.rows(&format!("SELECT `Action`, `Condition` FROM `{table}` WHERE `Sequence`={last}"), &[]);
        if let Some(row) = row.first().filter(|row| self.check(&row.text(2)).allows()) {
            // Wie es ausging, steht schon fest.
            let _ = self.action(&row.text(1));
        }
        let restart = self.talk.take().is_some_and(|talk| talk.restart);
        if code == code::SUCCESS && restart { code::SUCCESS_REBOOT_REQUIRED } else { code }
    }
    /// `ExecuteAction` in der Reihenfolge für Dialoge. `None`: Es laufen keine.
    pub(super) fn execute_talk(&mut self) -> Option<Flow> {
        let screen = self.talk.as_ref()?.screen.clone();
        if self.product.is_none() && self.talk.as_ref().is_some_and(|talk| talk.picked) && self.features.iter().all(|one| one.action != LOCAL) {
            screen.tell("Es ist nichts zum Installieren ausgewählt.");
            return Some(Err(Stop::CANCELED));
        }
        let chosen = self.chosen();
        Some(match screen.execute(&chosen) {
            code::SUCCESS => Ok(()),
            code::SUCCESS_REBOOT_REQUIRED => {
                if let Some(talk) = &mut self.talk {
                    talk.restart = true;
                }
                Ok(())
            }
            code => Err(Stop::Fail(code)),
        })
    }
    /// Die Eigenschaften, die sich seit dem Anfang geändert haben. Nur die mit großen Buchstaben gehen weiter.
    fn chosen(&self) -> Vec<(String, String)> {
        let Some(talk) = &self.talk else { return Vec::new() };
        // Das findet die Installation selbst wieder.
        let found: BTreeSet<String> = self.rows("SELECT `ActionProperty` FROM `Upgrade`", &[]).iter().map(|row| row.text(1)).collect();
        let goes = |name: &str| {
            let is_public = name.starts_with(|c: char| c.is_ascii_uppercase() || c == '_') && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '_' | '.'));
            is_public && !matches!(name, "ACTION" | "EXECUTEACTION" | "ROOTDRIVE") && !found.contains(name) && (!self.folders.contains_key(name) || self.fixed.contains(name))
                // Von selbst ist das der Anfang des Laufwerks.
                && (name != "TARGETDIR" || self.get(name) != self.get("ROOTDRIVE"))
        };
        let names: BTreeSet<&String> = self.properties.keys().chain(talk.before.keys()).filter(|name| goes(name)).collect();
        let mut out: Vec<(String, String)> = names.into_iter().filter(|name| self.properties.get(*name) != talk.before.get(*name)).map(|name| (name.clone(), self.get(name))).collect();
        if talk.picked {
            let list = |wanted: i32| self.features.iter().filter(|one| one.action == wanted).map(|one| &*one.name).collect::<Vec<_>>().join(",");
            let goes_all = self.product.is_some() && self.features.iter().all(|one| one.action == ABSENT || one.installed != LOCAL && one.action != LOCAL);
            out.retain(|one| !matches!(&*one.0, "ADDLOCAL" | "REMOVE"));
            let lists = [("ADDLOCAL", list(LOCAL)), ("REMOVE", if goes_all { "ALL".into() } else { list(ABSENT) })];
            out.extend(lists.into_iter().filter(|one| !one.1.is_empty() || talk.before.contains_key(one.0)).map(|(name, value)| (name.to_string(), value)));
        }
        out
    }
    /// Zeigt einen Dialog, wenn `name` einer ist.
    pub(super) fn dialog(&mut self, name: &str) -> Option<Flow> {
        self.talk.as_ref()?;
        let row = self.rows("SELECT `Attributes` FROM `Dialog` WHERE `Dialog`=?", &[name]).into_iter().next()?;
        const MODAL: i32 = 2;
        if row.get(1).to_int().unwrap_or(0) & MODAL == 0 {
            self.world.log(&format!("Der Dialog {name} wartet auf niemanden und bleibt weg."));
            return Some(Ok(()));
        }
        Some(match self.run_dialog(name) {
            Ok(End::Exit) => Err(Stop::CANCELED),
            Ok(_) => Ok(()),
            Err(stop) => Err(stop),
        })
    }
    /// Von diesem Dialog bis zu dem, der endet. Einer kann den nächsten an seine Stelle setzen.
    fn run_dialog(&mut self, name: &str) -> Flow<End> {
        let mut name = name.to_string();
        let depth = self.talk.as_ref().map_or(DEEPEST, |talk| talk.depth);
        if depth >= DEEPEST {
            return Err(self.error(2762, &[&name, "Zu viele Dialoge übereinander."]));
        }
        if let Some(talk) = &mut self.talk {
            talk.depth += 1;
        }
        let done = loop {
            match self.one_dialog(&name) {
                Ok(End::New(next)) => name = next,
                other => break other,
            }
        };
        if let Some(talk) = &mut self.talk {
            talk.depth = depth;
        }
        done
    }
    fn one_dialog(&mut self, name: &str) -> Flow<End> {
        let Some(screen) = self.talk.as_ref().map(|talk| talk.screen.clone()) else { return Ok(End::Exit) };
        let Some(mut page) = self.page(name) else { return Err(self.error(2762, &[name, "Den Dialog gibt es nicht."])) };
        let done = loop {
            self.refresh(&mut page);
            match self.react(&page, screen.ask(&page), &*screen) {
                Ok(None) => {}
                Ok(Some(end)) => break Ok(end),
                Err(stop) => break Err(stop),
            }
        };
        screen.close(name);
        done
    }
    fn page(&self, name: &str) -> Option<Page> {
        let row = self.rows("SELECT `Width`, `Height`, `Title`, `Control_First`, `Control_Default`, `Control_Cancel` FROM `Dialog` WHERE `Dialog`=?", &[name]).into_iter().next()?;
        let (first, default) = (row.text(4), row.text(5));
        let mut next = BTreeMap::new();
        let mut items: Vec<Item> = Vec::new();
        for row in self.rows("SELECT `Control`, `Type`, `X`, `Y`, `Width`, `Height`, `Attributes`, `Property`, `Text`, `Control_Next`, `Help` FROM `Control` WHERE `Dialog_`=?", &[name]) {
            let (own, kind) = (row.text(1), row.text(2));
            next.insert(own.clone(), row.text(10));
            let Some(shape) = kind_of(&kind) else {
                self.world.log(&format!("Das Steuerelement {own} ({kind}) im Dialog {name} kennt NyuOS nicht."));
                continue;
            };
            let attributes = row.get(7).to_int().unwrap_or(0);
            items.push(Item { kind: shape, area: core::array::from_fn(|at| row.get(3 + at).to_int().unwrap_or(0).clamp(-4000, 4000)), attributes, text: String::new(), style: None, value: String::new(), choices: Vec::new(), branches: Vec::new(), data: None,
                visible: attributes & 1 != 0, enabled: attributes & 2 != 0, is_default: own == default, raw: row.text(9), source: row.text(8), help: kind, name: own });
        }
        // Erst die Kette der Tabulatortaste, dann der Rest
        let (mut order, mut at) = (Vec::new(), first);
        while let Some(found) = items.iter().position(|one| one.name == at) {
            order.push(items.remove(found));
            at = next.get(&at).cloned().unwrap_or_default();
        }
        order.append(&mut items);
        Some(Page { name: name.into(), title: String::new(), size: [1, 2].map(|at| row.get(at).to_int().unwrap_or(0).clamp(20, 2000)), items: order, cancel: row.text(6), raw_title: row.text(3) })
    }
    /// Die Eigenschaft hinter einem Steuerelement. Manche nennen eine, in der erst ihr Name steht.
    fn property_of(&self, item: &Item) -> String {
        const INDIRECT: i32 = 8;
        if item.attributes & INDIRECT != 0 && !item.source.is_empty() { self.get(&item.source) } else { item.source.clone() }
    }
    fn style(&self, name: &str) -> Option<Style> {
        let rows = self.rows("SELECT `FaceName`, `Size`, `Color`, `StyleBits` FROM `TextStyle` WHERE `TextStyle`=?", &[name]);
        rows.first().map(|row| Style { face: row.text(1), size: row.get(2).to_int().unwrap_or(0), color: row.get(3).to_int().unwrap_or(0), bits: row.get(4).to_int().unwrap_or(0) })
    }
    fn choices(&self, item: &Item, property: &str, value: &str) -> Vec<Choice> {
        let of = |rows: Vec<Record>| rows.iter().map(|row| {
            let text = self.text(&row.text(2));
            let value = self.text(&row.text(1));
            Choice { text: if text.is_empty() { value.clone() } else { split_style(&text).1.into() }, value, area: core::array::from_fn(|at| row.get(3 + at).to_int().unwrap_or(0).clamp(-4000, 4000)) }
        }).collect::<Vec<_>>();
        let plain = |text: String| Choice { value: text.clone(), text, area: [0; 4] };
        match &*item.help {
            "RadioButtonGroup" => of(self.rows("SELECT `Value`, `Text`, `X`, `Y`, `Width`, `Height` FROM `RadioButton` WHERE `Property`=? ORDER BY `Order`", &[property])),
            "ComboBox" | "ListBox" | "ListView" => of(self.rows(&format!("SELECT `Value`, `Text` FROM `{}` WHERE `Property`=? ORDER BY `Order`", item.help), &[property])),
            "DirectoryCombo" | "VolumeSelectCombo" => [plain(value.into())].into(),
            "DirectoryList" => {
                let folder = value.trim_end_matches('\\');
                let folder = if folder.ends_with(':') { value } else { folder };
                let inside = |name: &String| self.world.look(&format!("{}\\{name}", folder.trim_end_matches('\\'))).is_some_and(|look| look.is_folder);
                if is_safe(value) { self.world.list(folder).into_iter().filter(inside).map(plain).collect() } else { Vec::new() }
            }
            "VolumeCostList" => {
                let drive = self.get("TARGETDIR").get(..2).unwrap_or("C:").to_string();
                [plain(format!("{drive}  gebraucht {}, frei {}", megabytes(self.cost()), megabytes(self.world.free(&format!("{drive}\\")))))].into()
            }
            _ => Vec::new(),
        }
    }
    fn branches(&self) -> Vec<Branch> {
        // 0 heißt versteckt, ungerade aufgeklappt.
        let mut rows: Vec<(String, String, String, i32)> = self.rows("SELECT `Feature`, `Feature_Parent`, `Title`, `Display` FROM `Feature`", &[]).iter().map(|row| (row.text(1), row.text(2), row.text(3), row.get(4).to_int().unwrap_or(0))).collect();
        rows.sort_by_key(|row| row.3);
        let mut out = Vec::new();
        self.grow(&rows, "", 0, &mut out);
        out
    }
    fn grow(&self, rows: &[(String, String, String, i32)], above: &str, depth: usize, out: &mut Vec<Branch>) {
        for (name, parent, title, display) in rows {
            let is_top = parent.is_empty() || parent == name;
            if depth > DEEPEST || *display == 0 || if above.is_empty() { !is_top } else { is_top || parent != above } {
                continue;
            }
            let Some(one) = self.feature(name).filter(|one| one.level > 0) else { continue };
            let on = one.action == LOCAL || one.installed == LOCAL && one.action != ABSENT;
            out.push(Branch { name: name.clone(), title: if title.is_empty() { name.clone() } else { title.clone() }, depth, on, open: display % 2 != 0 });
            self.grow(rows, name, depth + 1, out);
        }
    }
    /// Bringt den Dialog auf den Stand der Eigenschaften.
    fn refresh(&self, page: &mut Page) {
        page.title = split_style(&self.text(&page.raw_title)).1.into();
        let rules = self.rows("SELECT `Control_`, `Action`, `Condition` FROM `ControlCondition` WHERE `Dialog_`=?", &[&page.name]);
        for row in rules.iter().filter(|row| self.check(&row.text(3)) == Verdict::True) {
            let action = row.text(2);
            if action == "Default" {
                let name = row.text(1);
                page.items.iter_mut().for_each(|one| one.is_default = one.name == name);
            }
            let Some(one) = page.items.iter_mut().find(|one| one.name == row.text(1)) else { continue };
            match &*action {
                "Enable" => one.enabled = true,
                "Disable" => one.enabled = false,
                "Show" => one.visible = true,
                "Hide" => one.visible = false,
                _ => {}
            }
        }
        let chosen = self.talk.as_ref().map(|talk| talk.feature.clone()).unwrap_or_default();
        let events = self.rows("SELECT `Control_`, `Event`, `Attribute` FROM `EventMapping` WHERE `Dialog_`=?", &[&page.name]);
        for item in &mut page.items {
            let property = self.property_of(item);
            item.value = if property.is_empty() { String::new() } else { self.get(&property) };
            let raw = self.text(&item.raw);
            let (style, text) = split_style(&raw);
            item.style = style.and_then(|name| self.style(name));
            item.text = text.into();
            if item.style.is_none() {
                item.style = Some(self.get("DefaultUIFont")).filter(|name| !name.is_empty()).and_then(|name| self.style(&name));
            }
            for row in events.iter().filter(|row| row.text(1) == item.name && row.text(3) == "Text") {
                let found = self.rows("SELECT `Description`, `Directory_` FROM `Feature` WHERE `Feature`=?", &[&chosen]);
                let Some(feature) = found.first() else { continue };
                match &*row.text(2) {
                    "SelectionDescription" => item.text = feature.text(1),
                    "SelectionSize" => item.text = format!("Braucht {}.", megabytes(self.feature_size(&chosen))),
                    "SelectionPath" => item.text = if feature.text(2).is_empty() { String::new() } else { self.path(&feature.text(2)) },
                    _ => {}
                }
            }
            item.choices = self.choices(item, &property, &item.value);
            match item.kind {
                // Hier gehören die Klammern zu RTF und nicht zum Installer.
                Kind::Document => item.text = item.raw.clone(),
                Kind::Features => {
                    item.branches = self.branches();
                    item.value = chosen.clone();
                }
                // Auch auf einem Knopf kann ein Bild sein, dann steht im Text sein Name.
                Kind::Picture | Kind::Button if item.data.is_none() && (item.kind == Kind::Picture || item.attributes & 0x60_0000 != 0) => item.data = self.database.borrow().stream(&format!("Binary.{}", item.text)),
                _ => {}
            }
        }
    }
    fn react(&mut self, page: &Page, input: Input, screen: &dyn Screen) -> Flow<Option<End>> {
        let input = match input {
            Input::Close => match page.items.iter().position(|one| one.name == page.cancel) {
                Some(at) => Input::Press(at),
                None => return Ok(Some(End::Exit)),
            },
            input => input,
        };
        let (at, publishes) = match &input {
            Input::Press(at) => (*at, true),
            Input::Value(at, _) | Input::Open(at) | Input::Feature(at, ..) => (*at, false),
            Input::Close => return Ok(None),
        };
        // Was gesperrt oder versteckt ist, tut auch nichts.
        let Some(item) = page.items.get(at).filter(|one| one.visible && one.enabled) else { return Ok(None) };
        let property = self.property_of(item);
        match input {
            Input::Value(_, value) => {
                if property.is_empty() {
                    return Ok(None);
                }
                let value = match item.kind {
                    Kind::Check if value.is_empty() => String::new(),
                    Kind::Check => {
                        let on = self.rows("SELECT `Value` FROM `CheckBox` WHERE `Property`=?", &[&property]).first().map(|row| self.text(&row.text(1))).unwrap_or_default();
                        if on.is_empty() { "1".into() } else { on }
                    }
                    Kind::Edit => value.chars().take(number(item.raw.trim_matches(['{', '}'])).filter(|&most| most > 0).unwrap_or(4096) as usize).collect(),
                    _ => value,
                };
                // In der Liste der Ordner steht nur der Name, die Wahl zählt erst beim Öffnen.
                self.set(if item.help == "DirectoryList" { PICKED } else { &property }, &value);
                if matches!(item.kind, Kind::Check | Kind::Radio) { self.publish(page, item, screen) } else { Ok(None) }
            }
            Input::Open(_) => {
                if item.help == "DirectoryList" {
                    let picked = self.get(PICKED);
                    self.enter(&property, &picked);
                    return Ok(None);
                }
                self.publish(page, item, screen)
            }
            Input::Feature(_, name, change) => {
                if let Some(on) = change {
                    self.pick(&name, if on { LOCAL } else { ABSENT });
                }
                if let Some(talk) = &mut self.talk {
                    talk.feature = name;
                }
                Ok(None)
            }
            _ if publishes => self.publish(page, item, screen),
            _ => Ok(None),
        }
    }
    fn pick(&mut self, name: &str, wanted: i32) {
        // Eine Liste von der Befehlszeile holte sonst zurück, was gerade jemand abgewählt hat.
        for list in ["ADDLOCAL", "ADDSOURCE", "ADDDEFAULT", "COMPADDLOCAL", "FILEADDLOCAL"] {
            self.set(list, "");
        }
        if self.request(name, wanted) {
            if let Some(talk) = &mut self.talk {
                talk.picked = true;
            }
        }
    }
    /// Geht in einen Unterordner des Ordners in `property`.
    fn enter(&mut self, property: &str, name: &str) {
        let path = format!("{}{name}\\", plan::slashed(&self.get(property)));
        if !name.is_empty() && is_safe(&path) {
            self.set(property, &path);
        }
    }
    /// Was hinter einem Steuerelement in `ControlEvent` steht
    fn publish(&mut self, page: &Page, item: &Item, screen: &dyn Screen) -> Flow<Option<End>> {
        let rows = self.rows("SELECT `Event`, `Argument`, `Condition` FROM `ControlEvent` WHERE `Dialog_`=? AND `Control_`=? ORDER BY `Ordering`", &[&page.name, &item.name]);
        let (mut end, mut happened) = (None, false);
        for row in rows.iter().filter(|row| !row.text(3).is_empty()) {
            if self.check(&row.text(3)) != Verdict::True {
                continue;
            }
            happened = true;
            match self.event(page, row, screen)? {
                Turn::Next => {}
                Turn::Stay => return Ok(None),
                Turn::End(End::Exit) => return Ok(Some(End::Exit)),
                Turn::End(next) => end = Some(next),
            }
        }
        // Ohne Bedingung zählt nur das letzte, und nur, wenn sonst nichts geschah.
        if let Some(row) = rows.iter().rfind(|row| row.text(3).is_empty()).filter(|_| !happened) {
            if let Turn::End(next) = self.event(page, row, screen)? {
                end = Some(next);
            }
        }
        Ok(end)
    }
    fn event(&mut self, page: &Page, row: &Record, screen: &dyn Screen) -> Flow<Turn> {
        let (event, argument) = (self.text(&row.text(1)), self.text(&row.text(2)));
        // Eine Eigenschaft in Klammern, die Klammern selbst sind hier kein Platzhalter.
        let event = if row.text(1).starts_with('[') { row.text(1) } else { event };
        if let Some(name) = event.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            let name = self.text(name);
            self.set(&name, if argument == "{}" { "" } else { &argument });
            return Ok(Turn::Next);
        }
        match &*event {
            "EndDialog" => match &*argument {
                "Exit" => return Ok(Turn::End(End::Exit)),
                "Return" | "Retry" | "Ignore" => return Ok(Turn::End(End::Return)),
                _ => {}
            },
            "NewDialog" => return Ok(Turn::End(End::New(argument))),
            "SpawnDialog" => if let End::Exit = self.run_dialog(&argument)? {
                return Ok(Turn::End(End::Exit));
            },
            "DoAction" => match self.action(&argument) {
                Ok(()) | Err(Stop::Enough) => {}
                Err(Stop::CANCELED) => return Err(Stop::CANCELED),
                // Eine Prüfung sagt selbst, was nicht stimmt. Der Dialog bleibt.
                Err(_) => return Ok(Turn::Stay),
            },
            "AddLocal" | "AddSource" => self.pick(&argument, LOCAL),
            "Remove" => self.pick(&argument, ABSENT),
            "Reinstall" => self.set("REINSTALL", &argument),
            "ReinstallMode" => self.set("REINSTALLMODE", &argument),
            "SetInstallLevel" => {
                self.set("INSTALLLEVEL", &argument);
                self.choose();
            }
            "Reset" => self.reset(page),
            "SetTargetPath" | "CheckTargetPath" => {
                let path = if event == "SetTargetPath" || !argument.contains('\\') { self.get(&argument) } else { argument.clone() };
                let is_good = if event == "SetTargetPath" { self.set_path(&argument, &path) } else { is_safe(&plan::slashed(&path)) };
                if !is_good {
                    screen.tell(&format!("In diesen Ordner lässt sich nicht installieren: {path}"));
                    return Ok(Turn::Stay);
                }
            }
            "SelectionBrowse" => {
                let feature = self.talk.as_ref().map(|talk| talk.feature.clone()).unwrap_or_default();
                let folder = self.rows("SELECT `Directory_` FROM `Feature` WHERE `Feature`=?", &[&feature]).first().map(|row| row.text(1)).unwrap_or_default();
                if !folder.is_empty() {
                    self.set("_BrowseProperty", &folder);
                    if let End::Exit = self.run_dialog(&argument)? {
                        return Ok(Turn::End(End::Exit));
                    }
                }
            }
            "DirectoryListUp" | "DirectoryListOpen" | "DirectoryListNew" => {
                let Some(list) = page.items.iter().find(|one| one.help == "DirectoryList") else { return Ok(Turn::Next) };
                let property = self.property_of(list);
                match &*event {
                    "DirectoryListUp" => {
                        let above = folder_of(self.get(&property).trim_end_matches('\\')).to_string();
                        if above.len() >= 3 {
                            self.set(&property, &above);
                        }
                    }
                    "DirectoryListOpen" => {
                        let picked = self.get(PICKED);
                        self.enter(&property, &picked);
                    }
                    // Angelegt wird er erst beim Installieren.
                    _ => {
                        let taken = |name: &str| list.choices.iter().any(|one| super::same(&one.value, name));
                        let name = (1..).map(|at| if at == 1 { "Neuer Ordner".to_string() } else { format!("Neuer Ordner {at}") }).find(|name| !taken(name)).unwrap_or_default();
                        self.enter(&property, &name);
                    }
                }
            }
            // Gerechnet ist immer schon alles, und zurückgenommen wird auch immer.
            "SpawnWaitDialog" | "EnableRollback" => {}
            other => self.world.log(&format!("Das Ereignis {other} kennt NyuOS nicht.")),
        }
        Ok(Turn::Next)
    }
    fn reset(&mut self, page: &Page) {
        let Some(talk) = &self.talk else { return };
        let before = talk.before.clone();
        for item in &page.items {
            let name = self.property_of(item);
            if !name.is_empty() {
                self.set(&name, before.get(&name).map_or("", |value| value));
            }
        }
        if page.items.iter().any(|one| one.kind == Kind::Features) {
            self.choose();
            if let Some(talk) = &mut self.talk {
                talk.picked = false;
            }
        }
    }
}
/// Der gewählte Eintrag in der Liste der Ordner
const PICKED: &str = "NyuPicked";
