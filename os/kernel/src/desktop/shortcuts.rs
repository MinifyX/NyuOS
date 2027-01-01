// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die Tastenkürzel des Systems tun, und was jeder Benutzer daran umgelegt hat. Welche es ab Werk gibt, steht in `nt::shortcut`.
//!
//! Die Änderungen liegen in einer Datei, die kein Programm schreiben darf. Sonst legte sich ein Schädling Starttaste+L auf ein falsches Sperrbild.
use super::*;
use crate::{accounts, fat, firewall, println, process::Process, scheduler::Mutex, sync::SpinLock};
use alloc::{format, string::ToString};
use nt::shortcut::{about, Action, Group, Keys, Template, What, ALT, CONTROL, SHIFT, SHORTCUTS_MOST, SHORTCUT_LISTEN, SHORTCUT_RESET, SHORTCUT_SET, SHORTCUT_SWAP, SHORTCUT_TEMPLATE, START, WM_SHORTCUT};

const PLACE: &str = r"C:\Windows\Kuerzel.txt";
const PLACE_NEW: &str = r"C:\Windows\Kuerzel.neu";
const HEAD: &str = "NyuOS Tastenkürzel 1";

#[derive(Clone, PartialEq)]
struct Change {
    person: u32,
    keys: Keys,
    /// Wie `What` es liest
    what: String,
}
/// Was in der Datei steht. Wer keine Vorlage gewählt hat, fehlt darin.
#[derive(Clone, PartialEq)]
struct Known {
    all: Vec<Change>,
    templates: Vec<(u32, Template)>,
}
static CHANGES: SpinLock<Known> = SpinLock::new(Known { all: Vec::new(), templates: Vec::new() });
/// Nur eine Änderung zugleich. `false`: Die Datei ließ sich nicht lesen, dann wird sie auch nicht überschrieben.
static CHANGING: Mutex<bool> = Mutex::new(false);

pub fn init() {
    match firewall::load(PLACE) {
        Err(status) => println!("Tastenkürzel nicht lesbar: {}", status.text()),
        Ok(text) => {
            *CHANGES.lock() = read(core::str::from_utf8(&text).unwrap_or_default());
            *CHANGING.lock() = true;
        }
    }
}
fn read(text: &str) -> Known {
    let (mut known, mut lines) = (Known { all: Vec::new(), templates: Vec::new() }, text.lines());
    if lines.next() != Some(HEAD) {
        return known;
    }
    for line in lines {
        let mut parts = line.splitn(3, ' ');
        let number = |text: &str| u32::from_str_radix(text, 16).ok();
        let (Some(person), Some(keys), Some(what)) = (parts.next().and_then(number), parts.next(), parts.next()) else { continue };
        if keys == "vorlage" {
            if let Some(template) = number(what).and_then(Template::from_number) {
                known.choose(person, template);
            }
        } else if let Some(keys) = number(keys).and_then(Keys::from_number) {
            let _ = known.put(person, keys, what);
        }
    }
    known
}
fn write(known: &Known) -> String {
    // Die Vorlagen zuerst: Ohne sie weiß `put` nicht, was ab Werk gilt.
    let head = known.templates.iter().fold(format!("{HEAD}\r\n"), |text, one| text + &format!("{:08x} vorlage {}\r\n", one.0, one.1.number()));
    known.all.iter().fold(head, |text, one| text + &format!("{:08x} {:04x} {}\r\n", one.person, one.keys.number(), one.what))
}
fn factory(template: Template, keys: Keys) -> What<'static> {
    template.on(keys).map_or(What::Nothing, What::Act)
}
impl Known {
    fn template(&self, person: u32) -> Template {
        self.templates.iter().find(|one| one.0 == person).map_or(Template::Windows, |one| one.1)
    }
    fn choose(&mut self, person: u32, template: Template) {
        self.templates.retain(|one| one.0 != person);
        if template != Template::Windows {
            self.templates.push((person, template));
        }
    }
    /// Stellt auf diese Vorlage um. Eigene Kürzel bleiben, mit `clean` aber nicht dort, wo die Vorlage selbst etwas hat.
    fn switch(&mut self, person: u32, template: Template, clean: bool) {
        self.choose(person, template);
        // Was jetzt ab Werk so liegt, ist keine Änderung mehr.
        self.all.retain(|one| one.person != person
            || !template.is_fixed(one.keys) && !(clean && template.on(one.keys).is_some()) && one.what != factory(template, one.keys).to_string());
    }
    /// Legt das auf diese Tasten. Ist es wie ab Werk, steht dort nichts.
    fn put(&mut self, person: u32, keys: Keys, text: &str) -> Result<(), Status> {
        let what = What::read(text).ok_or(Status::INVALID_PARAMETER)?;
        if !keys.takes(what) || what != What::Nothing && self.template(person).is_fixed(keys) {
            return Err(Status::INVALID_PARAMETER);
        }
        self.all.retain(|one| (one.person, one.keys) != (person, keys));
        if what != factory(self.template(person), keys) {
            if self.all.iter().filter(|one| one.person == person).count() >= SHORTCUTS_MOST {
                return Err(Status::NO_MEMORY);
            }
            self.all.push(Change { person, keys, what: what.to_string() });
        }
        Ok(())
    }
    /// Was bei diesem Benutzer auf diesen Tasten liegt, als Text wie bei `What`
    fn on(&self, person: u32, keys: Keys) -> String {
        match self.all.iter().find(|one| (one.person, one.keys) == (person, keys)) {
            Some(one) => one.what.clone(),
            None => factory(self.template(person), keys).to_string(),
        }
    }
}
/// Die Vorlage dessen, der gerade angemeldet ist
pub fn template() -> Template {
    let person = accounts::current().id;
    CHANGES.lock().template(person)
}
/// Dasselbe für den, der gerade angemeldet ist
enum Found {
    Act(&'static Action),
    Program(String),
}
fn find(keys: Keys) -> Option<Found> {
    let person = accounts::current().id;
    let (changed, template) = {
        let known = CHANGES.lock();
        (known.all.iter().find(|one| (one.person, one.keys) == (person, keys)).map(|one| one.what.clone()), known.template(person))
    };
    match changed {
        None => template.on(keys).map(|act| Found::Act(about(act))),
        Some(text) => match What::read(&text)? {
            What::Nothing => None,
            What::Act(act) => Some(Found::Act(about(act))),
            What::Program(path) => Some(Found::Program(path.into())),
        },
    }
}
/// Braucht das System diese Tasten? Was nur in der Konsole gilt, zählt nicht.
pub fn is_taken(keys: Keys) -> bool {
    find(keys).is_some_and(|found| !matches!(found, Found::Act(one) if one.group == Group::Console))
}
/// Das Kürzel dieser Aktion für Menüs, leer, wenn es keines mehr hat
pub fn text(act: Act) -> String {
    let person = accounts::current().id;
    let (mine, template) = {
        let known = CHANGES.lock();
        (known.all.iter().filter(|one| one.person == person).cloned().collect::<Vec<_>>(), known.template(person))
    };
    let own = || mine.iter().find(|one| What::read(&one.what) == Some(What::Act(act))).map(|one| one.keys);
    let keys = template.all().filter(|one| one.1 == act).map(|one| one.0).find(|&keys| !mine.iter().any(|one| one.keys == keys)).or_else(own);
    keys.map_or_else(String::new, |keys| keys.on(layouts::current(), template).to_string())
}
/// Für `SYSTEM_SHORTCUTS`: die Vorlage des Angemeldeten, dann je Änderung eine Zeile
pub fn list() -> String {
    let (person, known) = (accounts::current().id, CHANGES.lock());
    let head = format!("vorlage {}\n", known.template(person).number());
    known.all.iter().filter(|one| one.person == person).fold(head, |text, one| text + &format!("{:04x} {}\n", one.keys.number(), one.what))
}
/// Das dürfen nur die Einstellungen, und nur, wenn sie vorn sind.
pub fn change(caller: &Process, action: u32, keys: u32, other: u32, text: &str) -> Result<(), Status> {
    if !firewall::is_settings(caller) || !is_active(caller.id) {
        return Err(Status::ACCESS_DENIED);
    }
    if action == SHORTCUT_LISTEN {
        return with(|desktop| {
            if desktop.process_of(keys) != Some(caller.id) || other > 2 {
                return Err(Status::INVALID_PARAMETER);
            }
            desktop.listener = (other > 0).then_some((keys, other == 2));
            Ok(())
        }).ok_or(Status::NOT_SUPPORTED)?;
    }
    let (person, changing) = (accounts::current().id, CHANGING.lock());
    if !*changing {
        return Err(Status::IO_DEVICE_ERROR);
    }
    let mut new = CHANGES.lock().clone();
    let known = |number| Keys::from_number(number).ok_or(Status::INVALID_PARAMETER);
    match action {
        SHORTCUT_SET => new.put(person, known(keys)?, text)?,
        SHORTCUT_SWAP => {
            let (one, two) = (known(keys)?, known(other)?);
            let (first, second) = (new.on(person, one), new.on(person, two));
            new.put(person, one, &second)?;
            new.put(person, two, &first)?;
        }
        SHORTCUT_RESET => new.all.retain(|one| one.person != person),
        SHORTCUT_TEMPLATE => {
            let template = Template::from_number(keys).ok_or(Status::INVALID_PARAMETER)?;
            new.switch(person, template, other & 1 != 0);
        }
        _ => return Err(Status::INVALID_PARAMETER),
    }
    fat::replace(PLACE, PLACE_NEW, write(&new).as_bytes())?;
    *CHANGES.lock() = new;
    Ok(())
}
/// Dieses Konto gibt es nicht mehr.
pub fn forget(person: u32) {
    let changing = CHANGING.lock();
    let mut new = CHANGES.lock().clone();
    new.all.retain(|one| one.person != person);
    new.templates.retain(|one| one.0 != person);
    if *changing && *CHANGES.lock() != new {
        if let Err(status) = fat::replace(PLACE, PLACE_NEW, write(&new).as_bytes()) {
            println!("Tastenkürzel eines entfernten Kontos liegen noch da: {}", status.text());
        }
        *CHANGES.lock() = new;
    }
}

impl Desktop {
    fn held_keys(&self, keyboard: &Keyboard) -> u8 {
        let shift = keyboard.shift != [false; 2] || self.keys[0] >> 0x10 & 1 != 0;
        [(self.windows_key.is_some(), START), (keyboard.control, CONTROL), (shift, SHIFT), (keyboard.alt, ALT)].into_iter().filter(|one| one.0).fold(0, |all, one| all | one.1)
    }
    pub fn shortcut_of(&self, key: &Key, keyboard: &Keyboard) -> Option<Act> {
        match self.pressed(key, keyboard)? {
            Found::Act(one) => Some(one.act),
            Found::Program(_) => None,
        }
    }
    /// Mit AltGr schreibt man, dort liegt nie ein Kürzel.
    fn pressed(&self, key: &Key, keyboard: &Keyboard) -> Option<Found> {
        if keyboard.alt_gr || self.passing { None } else { find(Keys { held: self.held_keys(keyboard), code: key.code }) }
    }
    /// Bei der Vorlage „macOS“ gehört ⌘ mit einer Taste dem Programm vorn, wenn das System sie nicht braucht. Es bekommt Strg mit derselben Taste,
    /// denn so kennt es sie von Windows. `true`: erledigt
    pub fn command_key(&mut self, key: &Key, keyboard: &Keyboard) -> bool {
        let control = |down| Key { code: 0x11, scan: 0x1d, extended: false, down, c: None, dead: None };
        if matches!(key.code, 0x5b | 0x5c) {
            if !key.down && core::mem::take(&mut self.as_control) {
                self.passing = true;
                self.plain_key(control(false), keyboard);
                self.passing = false;
            }
            self.plain_key(*key, keyboard);
            // Allein öffnet ⌘ kein Startmenü.
            if self.windows_key.is_some() {
                self.windows_key = Some(false);
            }
            return true;
        }
        let holds = matches!(key.code, 0x10..=0x12 | 0x14 | 0xa0..=0xa5);
        // Mit Umschalt oder ⌥ tut dieselbe Taste im Programm etwas anderes, also muss es davon wissen.
        if self.windows_key.is_some() && key.down && matches!(key.code, 0x10 | 0x12 | 0xa0 | 0xa1 | 0xa4 | 0xa5) && !keyboard.alt_gr {
            self.told(key, keyboard);
            self.windows_key = None;
            self.passing = true;
            self.plain_key(*key, &keyboard.as_control());
            self.passing = false;
            self.windows_key = Some(false);
            return true;
        }
        if self.windows_key.is_none() || !key.down || holds || keyboard.alt_gr || self.listener.is_some_and(|one| one.1 && one.0 == self.active) {
            return false;
        }
        let covered = self.lock.is_some() || self.ask.is_some() || self.popup.is_some() || self.start.open;
        let in_console = !covered && self.find(self.active).is_some_and(|window| window.owner.is_none());
        match self.pressed(key, keyboard) {
            Some(Found::Act(one)) if one.group == Group::Console => if in_console {
                let repeated = self.keys[usize::from(key.code) / 64] & 1 << (key.code % 64) != 0;
                self.tab_key(key, keyboard, repeated);
                self.keys[usize::from(key.code) / 64] |= 1 << (key.code % 64);
                return true;
            },
            Some(_) => return false,
            None => {}
        }
        // Strg+C bricht dort ab, das soll ⌘C nie. Einfügen tut in beiden dasselbe.
        if in_console && key.code != b'V' {
            if key.code == b'C' && keyboard.shift == [false; 2] {
                self.copy_marked();
            }
            return true;
        }
        let as_control = keyboard.as_control();
        let c = (key.code.is_ascii_uppercase() && !as_control.alt).then(|| char::from(key.code - b'A' + 1));
        let before = self.windows_key.take();
        self.passing = true;
        if !core::mem::replace(&mut self.as_control, true) {
            self.plain_key(control(true), &as_control);
        }
        self.plain_key(Key { c, dead: None, ..*key }, &as_control);
        self.passing = false;
        self.windows_key = before.map(|_| false);
        true
    }
    /// Gehört diese Taste zu einem Kürzel, passiert es hier. Was nur in der Konsole gilt, kommt erst in `tab_key` dran.
    pub fn shortcut_key(&mut self, key: &Key, keyboard: &Keyboard, repeated: bool) -> bool {
        if self.told(key, keyboard) {
            return true;
        }
        let Some(found) = self.pressed(key, keyboard).filter(|_| key.down) else {
            // Programme kommen erst danach dran.
            return !keyboard.alt_gr && self.hotkey(key, Keys { held: self.held_keys(keyboard), code: key.code }, repeated);
        };
        if matches!(found, Found::Act(one) if one.group == Group::Console) {
            return false;
        }
        if self.windows_key.is_some() {
            self.windows_key = Some(false);
        }
        match found {
            Found::Act(one) if !repeated || one.repeats => self.run_shortcut(one.act),
            Found::Program(path) if !repeated => self.open_from_keys(&path),
            _ => {}
        }
        true
    }
    /// Sagt den Einstellungen, was gedrückt wird. `true`: Diese Kombination wollten sie haben.
    fn told(&mut self, key: &Key, keyboard: &Keyboard) -> bool {
        let Some((window, all)) = self.listener.filter(|one| !self.passing && one.0 == self.active && self.popup.is_none() && !self.start.open) else { return false };
        let mut held = self.held_keys(keyboard);
        if matches!(key.code, 0x10..=0x12 | 0x5b | 0x5c | 0xa0..=0xa5) {
            // Die Windows-Taste zählt erst gleich mit.
            if matches!(key.code, 0x5b | 0x5c) {
                held = if key.down { held | START } else { held & !START };
                if key.down && self.windows_key.is_none() {
                    self.held_since = time::now();
                } else if !key.down && self.windows_key.is_some() && time::now() - self.held_since > 400 * MILLISECOND {
                    // Wer sie hält, sieht sich nur die Belegung an und will danach kein Startmenü.
                    self.windows_key = Some(false);
                }
            }
            self.send(window, WM_SHORTCUT, u64::from(held) << 8, 0);
            return false;
        }
        // Ohne Strg, Alt oder Starttaste bedient man damit das Fenster selbst, nur F1 bis F12 gehen allein.
        if !all || !key.down || held & !SHIFT == 0 && !matches!(key.code, 0x70..=0x7b) || keyboard.alt_gr {
            return false;
        }
        if self.windows_key.is_some() {
            self.windows_key = Some(false);
        }
        self.send(window, WM_SHORTCUT, Keys { held, code: key.code }.number().into(), 0);
        true
    }
    pub fn run_shortcut(&mut self, act: Act) {
        match act {
            Act::Lock => self.lock(true),
            Act::News => self.toggle_news(),
            Act::Control => self.toggle_control(true),
            Act::Tray => self.toggle_tray(true),
            Act::Clips => self.toggle_clips(),
            Act::Layout => {
                layouts::next();
                self.renew_layout();
            }
            Act::Search => self.toggle_spot(),
            Act::Run => self.toggle_run(),
            Act::Shot | Act::ShotScreen | Act::ShotWindow | Act::Dropper => {
                self.shoot_for_later();
                self.close_popup();
                self.close_start();
                run::order(start::SHOT, match act {
                    Act::Shot => "/bereich",
                    Act::ShotScreen => "/bildschirm",
                    Act::Dropper => "/farbe",
                    _ => "/fenster",
                });
            }
            Act::Note => {
                self.close_popup();
                self.close_start();
                run::order(start::IDEAS, "/festhalten");
            }
            Act::Pin => {
                self.close_popup();
                self.close_start();
                if self.find(self.active).is_some_and(Window::is_shown) {
                    self.turn_pin(self.active);
                }
            }
            Act::Plans => {
                self.close_popup();
                self.close_start();
                self.toggle_plans();
            }
            Act::Manage => self.toggle_manage(),
            Act::Files => self.open_from_keys(start::FILES),
            Act::Settings => self.open_from_keys(start::SETTINGS),
            Act::Access => self.open_from_keys("ms-settings:easeofaccess"),
            Act::Monitor => {
                (self.windows_key, self.left) = (None, None);
                self.open_from_keys(start::MONITOR);
            }
            Act::HideAll => {
                self.close_popup();
                self.toggle_windows();
            }
            // Sind schon alle weg, bleibt es dabei.
            Act::MinimizeAll => {
                self.close_popup();
                if self.windows.iter().any(Window::is_in_the_way) {
                    self.toggle_windows();
                }
            }
            Act::Left | Act::Right | Act::Up | Act::Down | Act::ScreenLeft | Act::ScreenRight => {
                self.close_popup();
                self.arrange(act);
            }
            Act::Switch => {
                self.close_popup();
                self.close_start();
                // Das vorletzte Fenster, vom Schreibtisch aus das letzte
                let mut order = self.windows.iter().rev().filter(|w| w.has(VISIBLE) && !w.has(DISABLED | POPUP) && !w.away && !w.is_backdrop());
                if let Some(id) = order.nth(usize::from(!self.is_backdrop(self.active))).map(|w| w.id) {
                    self.restore(id);
                }
            }
            Act::Close => {
                self.close_popup();
                self.close_start();
                if self.find(self.active).is_some_and(|w| w.has(CLOSABLE)) {
                    self.close(self.active);
                }
            }
            Act::Minimize => {
                self.close_popup();
                if self.find(self.active).is_some_and(|w| w.is_shown() && w.has(MINIMIZABLE)) {
                    self.minimize(self.active);
                }
            }
            Act::Quit | Act::Hide => {
                self.close_popup();
                self.close_start();
                if self.is_backdrop(self.active) {
                    return;
                }
                let program = self.process_of(self.active);
                let bit = if act == Act::Quit { CLOSABLE } else { MINIMIZABLE };
                let all: Vec<u32> = self.windows.iter().filter(|w| w.is_shown() && w.has(bit) && !w.is_backdrop() && w.process() == program).map(|w| w.id).collect();
                all.into_iter().for_each(|id| if act == Act::Quit { self.close(id) } else { self.minimize(id) });
            }
            Act::Window(at) => if let Some((id, _)) = self.slots().1.into_iter().nth(at.into()) {
                self.close_popup();
                self.close_start();
                self.press_slot(id);
            },
            // Gibt es nur in der Konsole, siehe `tab_key`, oder in einem Programm.
            _ => {}
        }
    }
    fn open_from_keys(&mut self, path: &str) {
        self.close_popup();
        self.close_start();
        start::choose_path(path.into());
    }
    /// Holt das Fenster nach vorn. Ist es das schon, geht es weg.
    pub fn press_slot(&mut self, id: u32) {
        let minimizes = self.active == id && self.find(id).is_some_and(|w| w.is_shown() && w.has(MINIMIZABLE));
        if minimizes { self.minimize(id) } else { self.restore(id) }
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    use nt::{keyboard::Layout, shortcut::{ACTIONS, IN_FILES, IN_MONITOR}};
    // Kein Kürzel doppelt, jede Aktion hat einen Namen und eine Nummer.
    for (at, one) in ACTIONS.iter().enumerate() {
        assert!(!one.name.is_empty() && core::ptr::eq(about(one.act), one), "{:?}", one.act);
        assert!(ACTIONS[..at].iter().all(|other| other.group != one.group || other.name != one.name), "{}", one.name);
        let what = What::Act(one.act).to_string();
        assert!(What::read(&what) == Some(What::Act(one.act)), "{what}");
    }
    for template in [Template::Windows, Template::Mac(true)] {
        for (keys, act) in template.all() {
            assert!(keys.takes(What::Act(act)) && template.on(keys) == Some(act), "{act:?} doppelt");
        }
    }
    assert!(Keys::from_number(0x145) == Some(Keys { held: START, code: b'E' }));
    assert!((0..3).all(|number| Template::from_number(number).is_some_and(|one| one.number() == number)) && Template::from_number(3).is_none());
    assert!(["", &ACTIONS.len().to_string(), "-1", ">", ">C:", ">\\\\pc\\a", ">C:\\a\nb", ">C:\\a\"b"].iter().all(|text| What::read(text).is_none()));
    let german = Layout::find(0x407).unwrap();
    let named = |held, code| Keys { held, code }.on(german, Template::Windows).to_string();
    let mac = |held, code| Keys { held, code }.on(german, Template::Mac(true)).to_string();
    assert!(named(START, b'D') == "Starttaste+D" && named(CONTROL | SHIFT, 0x1b) == "Strg+Umschalt+Esc" && named(ALT, 0x73) == "Alt+F4");
    assert!(mac(START, b'C') == "⌘C" && mac(CONTROL | START, b'Q') == "^⌘Q" && mac(START, 0x20) == "⌘ Leertaste" && mac(START | SHIFT, 0x09) == "⇧⌘ Tab");
    assert!([named(START, 0xba), named(START, 0xc0), named(START, 0xdb)].iter().all(|name| ["Ü", "Ö", "ß"].iter().any(|c| name.ends_with(c))), "{} {}", named(START, 0xba), named(START, 0xdb));
    // Strg+C bleibt beim Programm, Starttaste+C ist frei.
    let usable = |held, code| Keys { held, code }.is_usable(false);
    assert!(!usable(CONTROL, b'C') && !usable(ALT, b'D') && !usable(0, 0x70) && !usable(SHIFT, b'A') && usable(START, b'C') && usable(CONTROL | ALT, b'C') && usable(ALT, 0x20));
    assert!(!Keys { held: START, code: b'G' }.is_usable(true));
    // Was nur in „Dateien“ gilt, bleibt dort. Starttaste, AltGr und Strg+C gehen auch da nicht.
    let inside = |held, code| Keys { held: held | IN_FILES, code };
    let tab = What::Act(Act::FileTab);
    assert!(inside(CONTROL, b'J').takes(tab) && inside(0, 0x76).takes(tab) && inside(ALT, b'J').takes(tab) && !Keys { held: CONTROL | IN_MONITOR, code: b'J' }.takes(tab));
    assert!([inside(START, b'J'), inside(CONTROL | ALT, b'J'), inside(CONTROL, b'C'), inside(0, b'J'), inside(ALT, 0x73), Keys { held: START, code: b'J' }].iter().all(|keys| !keys.takes(tab)));
    assert!(!inside(CONTROL, b'J').takes(What::Act(Act::Lock)) && !inside(CONTROL, b'J').takes(What::Program("C:\\a.exe")) && inside(CONTROL, b'J').on(german, Template::Windows).to_string() == "Strg+J");
    assert!(Keys::from_number(inside(CONTROL, b'J').number()) == Some(inside(CONTROL, b'J')) && Keys::from_number(0x7241).is_none() && Keys::from_number(0x8141).is_none());
    // Tauschen und zurück, je Benutzer für sich.
    let start = |code| Keys { held: START, code };
    let (e, d) = (start(b'E'), start(b'D'));
    let mut all = read("");
    let (files, hide) = (all.on(5, e), all.on(5, d));
    all.put(5, e, &hide).unwrap();
    all.put(5, d, &files).unwrap();
    all.put(5, start(b'K'), ">C:\\Programme\\Ein Editor.exe").unwrap();
    all.put(5, start(b'L'), "-").unwrap();
    assert!(all.all.len() == 4 && all.on(5, e) == hide && all.on(6, e) == files && read(&write(&all)) == all);
    assert!(all.put(5, Keys { held: CONTROL, code: b'C' }, &files) == Err(Status::INVALID_PARAMETER));
    all.put(5, e, &files).unwrap();
    all.put(5, d, &hide).unwrap();
    assert!(all.all.len() == 2);
    // Die Vorlage gilt nur für einen Benutzer, und Eigenes bleibt.
    all.switch(5, Template::Mac(false), false);
    assert!(read(&write(&all)) == all && all.template(5) == Template::Mac(false) && all.template(6) == Template::Windows);
    assert!(all.on(5, start(b'Q')) == What::Act(Act::Quit).to_string() && all.on(6, start(b'Q')) == "-" && all.on(5, start(b'K')).starts_with('>'));
    // Beim Umstellen bleibt Eigenes, nur ⌘C nie, und auf Wunsch auch nicht, was im Weg ist.
    for (clean, left) in [(false, 2), (true, 1)] {
        let mut all = read("");
        for code in [b'C', b'Q', b'K'] {
            all.put(5, start(code), ">C:\\a.exe").unwrap();
        }
        all.switch(5, Template::Mac(true), clean);
        assert!(all.all.len() == left && all.on(5, start(b'C')) == "-" && read(&write(&all)) == all);
        assert!(all.put(5, start(b'C'), ">C:\\a.exe") == Err(Status::INVALID_PARAMETER));
    }
    // Umgelegt tut die Taste etwas anderes, und das Menü nennt es.
    let before = core::mem::replace(&mut *CHANGES.lock(), read(""));
    let me = accounts::current().id;
    assert!(text(Act::HideAll) == "Starttaste+D" && text(Act::NewTab) == "Strg+Umschalt+1");
    CHANGES.lock().put(me, d, "-").unwrap();
    assert!(text(Act::HideAll).is_empty() && find(d).is_none() && list() == "vorlage 0\n0144 -\n");
    CHANGES.lock().put(me, start(b'H'), &hide).unwrap();
    assert!(text(Act::HideAll) == "Starttaste+H" && matches!(find(start(b'H')), Some(Found::Act(one)) if one.act == Act::HideAll));
    *CHANGES.lock() = read("");
    CHANGES.lock().choose(me, Template::Mac(true));
    assert!(text(Act::Lock) == "^⌘Q" && find(start(b'L')).is_none() && template() == Template::Mac(true));
    *CHANGES.lock() = before;
    println!("Test Tastenkürzel: OK");
}
