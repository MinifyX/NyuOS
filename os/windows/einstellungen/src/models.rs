// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Vorlagen unter „Neu““: eigene Dateien und Ordner, die „Dateien“ beim Rechtsklick anbietet. Hinzufügen, ordnen, umbenennen,
//! entfernen, dazu was im Menü steht und in welchem Ordner sie liegen. Die Regeln für Namen stehen in `ordner::templates`.
use crate::{disk, editor::ShellExecuteW, look::{way, REST, ROW, TITLE}, network::whole, places::{browse, real, Real}, taskbar::line, *};
use grafik::{sign, NORMAL};
use ordner::{names::{check, ending, join, name as last, parent, same, text, units}, templates::{self, *}, work::{self, Control, Disk, Info, Progress, Task}, Path};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLocalTime(parts: *mut [u16; 8]);
}
/// Eine neue Vorlage ist kopiert, dabei steht der Fehler.
pub const COPIED: u32 = 0x8029;
pub const FIELD: u64 = 19;
const CHIP: i32 = 30;
/// So viel höher ist die Zeile, die gerade bearbeitet wird.
const EDIT: i32 = 142;
const ARROW: i32 = 32;
const MARK: i32 = 36;
const TEXT: i32 = MARK + 12;
const SWITCHES: [(&str, &str, &str); 3] = [("„Neuer Ordner“ zeigen", "Das Tastenkürzel dafür geht immer.", NO_FOLDER), ("„Neue Textdatei“ zeigen", "", NO_TEXT), ("Dateiendungen zeigen", "Zum Beispiel „Brief.docx“ statt „Brief“", templates::ENDINGS)];

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    /// Zum Bearbeiten aufklappen oder wieder zu
    One(usize),
    /// Eine Stelle nach oben oder unten
    Up(usize),
    Down(usize),
    /// Baustein in den Namen einsetzen
    Part(usize),
    Take,
    Remove,
    File,
    Folder,
    Switch(usize),
    Open,
    Change,
    Usual,
}
pub struct Page {
    field: u64,
    folder: Path,
    all: Vec<(Path, Info)>,
    /// Welche gerade bearbeitet wird
    at: Option<usize>,
    copying: bool,
}
struct Places {
    rows: Vec<Rect>,
    file: Rect,
    folder: Rect,
    switches: [Rect; 3],
    place: Rect,
    buttons: Vec<(Rect, Do)>,
}
/// Alles in der aufgeklappten Zeile
struct Edit {
    field: Rect,
    hint: Rect,
    chips: Vec<Rect>,
    take: Rect,
    remove: Rect,
}

unsafe fn expanded(path: &str) -> String {
    let mut target = [0u16; 1024];
    let length = client::kernel32::ExpandEnvironmentStringsW(wide(path).as_ptr(), target.as_mut_ptr(), 1024) as usize;
    if (1..=1024).contains(&length) { String::from_utf16_lossy(&target[..length - 1]) } else { path.into() }
}
unsafe fn variable(name: &str) -> Option<String> {
    let mut value = [0u16; 300];
    let length = GetEnvironmentVariableW(wide(name).as_ptr(), value.as_mut_ptr(), 300) as usize;
    (1..300).contains(&length).then(|| String::from_utf16_lossy(&value[..length]))
}
unsafe fn example(name: &str) -> Result<String, &'static str> {
    let mut time = [0; 8];
    GetLocalTime(&mut time);
    templates::made(&units(name), &Now { time, folder: "Urlaub", variable: &|name| variable(name) }).map(|name| text(&name))
}
/// Legt den Ordner samt denen darüber an.
fn prepare(folder: &[u16]) -> Result<(), u32> {
    if Real.info(folder).is_ok_and(|info| info.folder) {
        return Ok(());
    }
    if let Some(above) = parent(folder) {
        prepare(&above)?;
    }
    Real.make_folder(folder)
}
fn reason(error: u32) -> String {
    format!("Das ging nicht: {}.", match error {
        2 | 3 => "Es gibt die Datei oder den Ordner nicht mehr",
        5 => "Dafür fehlen die Rechte",
        32 | 33 => "Die Datei ist noch geöffnet",
        80 | 183 => "Den Namen gibt es schon",
        112 => "Der Datenträger ist voll",
        work::INTO_ITSELF => "Der Ordner mit den Vorlagen liegt selbst darin",
        error => return format!("Das ging nicht (Fehler {error})."),
    })
}
struct Quiet;
impl Control for Quiet {
    fn go(&mut self, _: &[u16], _: &Progress) -> bool {
        true
    }
    fn ask(&mut self, _: &work::Clash) -> work::Choice {
        work::Choice::Skip
    }
}
unsafe extern "system" fn copy(argument: u64) -> u32 {
    let (window, from, to) = *Box::from_raw(argument as *mut (u64, Path, Path));
    let result = prepare(&to).and_then(|()| {
        let outcome = work::run(&mut Real, &mut Quiet, &Task::Fresh { to: join(&to, last(&from)), from });
        outcome.failed.first().map_or(Ok(()), |one| Err(one.1))
    });
    PostMessageW(window, COPIED, result.err().unwrap_or(0).into(), 0);
    0
}

impl Page {
    pub unsafe fn new(window: u64) -> Self {
        // WS_CHILD, WS_CLIPSIBLINGS, WS_TABSTOP, ES_AUTOHSCROLL
        let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, FIELD, 0, 0);
        SendMessageW(field, 0x30, GetStockObject(17), 0);
        SendMessageW(field, 0xc5, 240, 0);
        Page { field, folder: Path::new(), all: Vec::new(), at: None, copying: false }
    }
    pub unsafe fn open(&mut self) {
        self.at = None;
        self.look();
    }
    unsafe fn look(&mut self) {
        self.folder = units(&expanded(&store::text(KEY, FOLDER).unwrap_or_else(|| USUAL.into())));
        self.all = real::list(&self.folder).unwrap_or_default();
        let hidden = |name: &Path| unsafe { GetFileAttributesW(wide(&text(&join(&self.folder, name))).as_ptr()) } & 2 != 0;
        self.all.retain(|one| !hidden(&one.0));
        templates::sort(&mut self.all, &store::lines(KEY, ORDER), |one| &one.0);
        self.at = self.at.filter(|&at| at < self.all.len());
    }
    pub fn is_field(&self, field: u64) -> bool {
        field == self.field
    }
    /// Bei einer Verknüpfung steht die Endung nicht da, sie bleibt einfach.
    fn link(&self, at: usize) -> usize {
        let name = &self.all[at].0;
        let end = ending(name, self.all[at].1.folder);
        if same(&name[end..], &units(".lnk")) { end } else { name.len() }
    }
    unsafe fn text(&self) -> String {
        String::from_utf16_lossy(&window_text(self.field)).trim().into()
    }
    fn places(&self, client: &Rect, scroll: i32) -> Places {
        let mut top = HEAD + TITLE - 6 - scroll;
        let rows: Vec<Rect> = (0..self.all.len().max(1)).map(|at| {
            let area = whole(client, top, if self.at == Some(at) { ROW + EDIT } else { ROW });
            top = area.bottom;
            area
        }).collect();
        let file = Rect::sized(rows[0].left, top + 12, 142, 32);
        let folder = Rect::sized(file.right + 10, file.top, 158, 32);
        let first = file.bottom + REST + TITLE - 6;
        let switches = core::array::from_fn(|at| whole(client, first + ROW * at as i32, ROW));
        let below: Rect = switches[2];
        let area = whole(client, below.bottom + REST + TITLE - 6, ROW);
        let mut left = area.left;
        let buttons = [("Öffnen", Do::Open), ("Anderer Ordner …", Do::Change), ("Üblicher Ordner", Do::Usual)].into_iter().filter(|one| one.1 != Do::Usual || self.is_own()).map(|(text, what)| {
            let button = Rect::sized(left, area.bottom + 12, NORMAL.width(text, 14) + 32, 32);
            left = button.right + 10;
            (button, what)
        }).collect();
        Places { rows, file, folder, switches, place: area, buttons }
    }
    fn is_own(&self) -> bool {
        store::text(KEY, FOLDER).is_some()
    }
    fn edit(row: &Rect) -> Edit {
        let (left, right) = (row.left + TILE_GAP + TEXT, row.right - TILE_GAP);
        let field = Rect::sized(left, row.top + ROW, right - left, 32);
        let hint = Rect::new(left, field.bottom + 4, right, field.bottom + 26);
        let mut x = left;
        let chips: Vec<Rect> = PARTS.iter().map(|part| {
            let chip = Rect::sized(x, hint.bottom + 4, NORMAL.width(part.0, 14) + 26, CHIP);
            x = chip.right + 8;
            chip
        }).collect();
        let take = Rect::sized(left, hint.bottom + 4 + CHIP + 10, 116, 32);
        Edit { field, hint, chips, take, remove: Rect { left: take.right + 10, right: take.right + 126, ..take } }
    }
    fn arrows(row: &Rect) -> [Rect; 2] {
        let up = Rect::sized(row.right - TILE_GAP - 26 - 2 * ARROW - 4, row.top + (ROW - ARROW) / 2, ARROW, ARROW);
        [up, up.moved(ARROW + 4, 0)]
    }
    pub fn bottom(&self, client: &Rect, scroll: i32) -> i32 {
        self.places(client, scroll).buttons[0].0.bottom
    }
    pub fn items(&self, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let places = self.places(client, scroll);
        let mut items = Vec::new();
        for (at, row) in places.rows.iter().enumerate().take(self.all.len()) {
            // Die Pfeile liegen auf der Zeile, deshalb kommen sie davor.
            let [up, down] = Self::arrows(row);
            items.extend((at > 0).then_some((up, Do::Up(at))));
            items.extend((at + 1 < self.all.len()).then_some((down, Do::Down(at))));
            items.push((Rect { bottom: row.top + ROW, ..*row }, Do::One(at)));
            if self.at == Some(at) {
                let edit = Self::edit(row);
                items.extend(edit.chips.iter().enumerate().map(|(at, &chip)| (chip, Do::Part(at))));
                items.extend([(edit.take, Do::Take), (edit.remove, Do::Remove)]);
            }
        }
        if !self.copying {
            items.extend([(places.file, Do::File), (places.folder, Do::Folder)]);
        }
        items.extend(places.switches.iter().enumerate().map(|(at, row)| (Rect::sized(row.right - TILE_GAP - 44, row.top + (ROW - 24) / 2, 44, 24), Do::Switch(at))));
        items.extend(places.buttons);
        items.into_iter().map(|(area, what)| (area, Action::Model(what))).collect()
    }
    pub unsafe fn arrange(&self, client: &Rect, scroll: i32, shown: bool) {
        let area = self.at.and_then(|at| self.places(client, scroll).rows.get(at).copied()).map_or(Rect::default(), |row| Self::edit(&row).field);
        // SWP_NOZORDER, SWP_NOACTIVATE und Zeigen oder Verstecken
        SetWindowPos(self.field, 0, area.left, area.top, area.width(), area.height(), if shown && self.at.is_some() { 0x54 } else { 0x94 });
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let (normal, places) = (GetStockObject(17), self.places(client, app.scroll));
        let caption = |card: &Rect, text: &str| write(dc, section, Rect { top: card.top - TITLE, bottom: card.top - 6, ..*card }, INK, text, LINE);
        let icon = |row: &Rect, strokes, tone| mark(dc, strokes, &Rect::sized(row.left + TILE_GAP, row.top + (ROW - MARK) / 2, MARK, MARK), tone, SURFACE);
        let words = |row: &Rect| Rect { left: row.left + TEXT, bottom: row.top + ROW, ..*row };
        caption(&places.rows[0], "Eigene Vorlagen");
        card(dc, &places.rows[0].join(&places.rows[places.rows.len() - 1]));
        if self.all.is_empty() {
            icon(&places.rows[0], sign::PLUS, 0x5f5d66);
            label(dc, &words(&places.rows[0]), "Noch keine Vorlagen", "Was du hinzufügst, steht beim Rechtsklick unter „Neu“.", 0);
        }
        for (at, ((name, info), row)) in self.all.iter().zip(&places.rows).enumerate() {
            let head = Rect { bottom: row.top + ROW, ..*row };
            let action = Action::Model(Do::One(at));
            way(app, dc, &head, action, at == 0);
            let (strokes, tone) = if info.folder { (sign::DIRECTORY, 0xe5a020) } else if self.link(at) < name.len() { (sign::FORWARD, 0x8a5ce6) } else { (sign::LIST, 0x4f6bd8) };
            icon(row, strokes, tone);
            let shown = text(&name[..self.link(at)]);
            let about = match example(&shown) {
                Ok(new) if new == shown => if info.folder { "Ganzer Ordner mit allem darin".into() } else { String::from("Datei") },
                Ok(new) => format!("Wird zu „{new}“"),
                Err(_) => "Mit diesem Namen lässt sich nichts anlegen".into(),
            };
            label(dc, &words(row), &shown, &about, 2 * ARROW + 40);
            for (area, what, strokes) in [(Self::arrows(row)[0], Do::Up(at), sign::UP), (Self::arrows(row)[1], Do::Down(at), sign::DOWN)] {
                let usable = if what == Do::Up(at) { at > 0 } else { at + 1 < self.all.len() };
                let lit = app.hot == Some(Action::Model(what)) || app.keys && app.focus == Action::Model(what);
                let back = if lit && usable { BORDER } else if app.hot == Some(action) || app.keys && app.focus == action { ELEVATED } else { SURFACE };
                if lit && usable {
                    round(dc, &area, CONTROL_RADIUS, color(back), color(back));
                }
                if usable {
                    face::icon(dc, &area.grown(-8), strokes, MUTED, back);
                }
            }
            if self.at != Some(at) {
                continue;
            }
            let (edit, text) = (Self::edit(row), self.text());
            let (ink, hint) = match example(&text) {
                Ok(new) => (MUTED, format!("Im Ordner „Urlaub“ hieße das jetzt „{new}“.")),
                Err(why) => (DANGER, why.into()),
            };
            write(dc, normal, edit.hint, ink, &hint, LINE);
            for (part, (area, name)) in edit.chips.iter().zip(PARTS).enumerate() {
                let what = Action::Model(Do::Part(part));
                let (hot, focus) = (app.hot == Some(what), app.keys && app.focus == what);
                let back = color(if hot { BORDER } else { ELEVATED });
                round(dc, area, CHIP / 2, back, if focus { color(INK) } else { back });
                write(dc, normal, *area, INK, name.0, LINE | 1);
            }
            app.button(dc, &edit.take, Action::Model(Do::Take), "Umbenennen");
            app.button(dc, &edit.remove, Action::Model(Do::Remove), "Entfernen");
        }
        if self.copying {
            write(dc, normal, Rect { right: places.rows[0].right, ..places.file }, MUTED, "Wird kopiert …", LINE);
        } else {
            app.button(dc, &places.file, Action::Model(Do::File), "Datei hinzufügen");
            app.button(dc, &places.folder, Action::Model(Do::Folder), "Ordner hinzufügen");
        }
        caption(&places.switches[0], "Im Menü");
        card(dc, &places.switches[0].join(&places.switches[2]));
        for (at, (row, (name, about, key))) in places.switches.iter().zip(SWITCHES).enumerate() {
            if at > 0 {
                line(dc, row);
            }
            label(dc, row, name, about, 60);
            let knob = Rect::sized(row.right - TILE_GAP - 44, row.top + (ROW - 24) / 2, 44, 24);
            app.switch(dc, &knob, Action::Model(Do::Switch(at)), (store::number(KEY, key) == Some(1)) == (at == 2));
        }
        caption(&places.place, "Wo sie liegen");
        card(dc, &places.place);
        icon(&places.place, sign::DIRECTORY, 0xe5a020);
        label(dc, &words(&places.place), &text(&self.folder), "Auch ein Ordner auf dem NAS geht. Dann haben alle PCs dieselben Vorlagen.", 0);
        for (area, what) in &places.buttons {
            app.button(dc, area, Action::Model(*what), match what { Do::Open => "Öffnen", Do::Change => "Anderer Ordner …", _ => "Üblicher Ordner" });
        }
    }
    fn keep_order(&self) {
        store::set_lines(KEY, ORDER, &self.all.iter().map(|one| text(&one.0)).collect::<Vec<_>>());
    }
    unsafe fn rename(&mut self) -> Result<(), String> {
        let Some(at) = self.at else { return Ok(()) };
        let old = self.all[at].0.clone();
        let new = self.text() + &text(&old[self.link(at)..]);
        check(&new).map_err(String::from)?;
        if units(&new) != old {
            Real.rename(&join(&self.folder, &old), &join(&self.folder, &units(&new))).map_err(reason)?;
            self.all[at].0 = units(&new);
            self.keep_order();
        }
        self.at = None;
        Ok(())
    }
    unsafe fn add(&mut self, window: u64, from: &str) -> Result<(), String> {
        let from = units(from);
        if from.len() <= 3 {
            return Err("Ein ganzes Laufwerk geht nicht als Vorlage. Nimm einen Ordner darauf.".into());
        }
        self.copying = disk::thread(copy, (window, from, self.folder.clone()));
        if self.copying { Ok(()) } else { Err("Dafür ist gerade kein Platz im Arbeitsspeicher.".into()) }
    }
}
pub unsafe fn copied(window: u64, error: u32) {
    let Some(app) = app(window) else { return };
    app.models.copying = false;
    app.models.look();
    app.arrange(window, &size(window));
    repaint(window);
    if error != 0 {
        complain(window, Err(&reason(error)));
    }
}
pub unsafe fn act(window: u64, what: Do) {
    let mut result = Ok(());
    // Solange ein Fenster zum Aussuchen offen ist, kann sich hier alles ändern, deshalb wird vorher gefragt.
    let chosen = match what {
        Do::File => crate::open_file(window, "Datei als Vorlage", "Alle Dateien (*.*)\0*.*\0", &wide(&variable("USERPROFILE").unwrap_or_default())),
        Do::Folder => browse(window, "Diesen Ordner samt Inhalt als Vorlage nehmen"),
        Do::Change => browse(window, "Ordner, in dem die Vorlagen liegen sollen"),
        _ => None,
    };
    let Some(app) = app(window) else { return };
    let page = &mut app.models;
    match what {
        Do::One(at) if at < page.all.len() => {
            page.at = (page.at != Some(at)).then_some(at);
            if page.at.is_some() {
                let (shown, field) = (text(&page.all[at].0[..page.link(at)]), page.field);
                SetWindowTextW(field, wide(&shown).as_ptr());
            }
        }
        Do::Up(at) | Do::Down(at) => {
            let to = if what == Do::Up(at) { at.wrapping_sub(1) } else { at + 1 };
            if at.max(to) < page.all.len() {
                page.all.swap(at, to);
                page.at = page.at.map(|now| if now == at { to } else if now == to { at } else { now });
                page.keep_order();
            }
        }
        Do::Part(at) => {
            let field = page.field;
            // EM_REPLACESEL: dorthin, wo der Schreibstrich steht
            SendMessageW(field, 0xc2, 1, wide(PARTS[at].1).as_ptr() as i64);
            SetFocus(field);
        }
        Do::Take => result = page.rename(),
        Do::Remove => {
            if let Some(at) = page.at.filter(|&at| at < page.all.len()) {
                let path = join(&page.folder, &page.all[at].0);
                result = papierkorb::throw(&path).map(drop).map_err(|error| if error == work::NO_BIN { "Dort gibt es keinen Papierkorb. Lösch die Vorlage mit „Öffnen“ direkt im Ordner.".into() } else { reason(error) });
                if result.is_ok() {
                    page.at = None;
                }
                page.look();
            }
        }
        Do::File | Do::Folder => if let Some(from) = chosen {
            result = page.add(window, &from);
        },
        Do::Switch(at) => {
            let key = SWITCHES[at].2;
            if store::number(KEY, key) == Some(1) {
                store::remove(KEY, key);
            } else if !store::set_number(KEY, key, 1) {
                result = Err("Das ließ sich nicht merken.".into());
            }
        }
        Do::Change => if let Some(folder) = chosen {
            if !store::set_text(KEY, FOLDER, &folder) {
                result = Err("Das ließ sich nicht merken.".into());
            }
            page.open();
        },
        Do::Usual => {
            store::remove(KEY, FOLDER);
            page.open();
        }
        Do::Open => {
            result = prepare(&page.folder).map_err(reason);
            if result.is_ok() {
                ShellExecuteW(window, wide("open").as_ptr(), wide(&text(&page.folder)).as_ptr(), null(), null(), 1);
            }
        }
        Do::One(_) => {}
    }
    if let Some(app) = crate::app(window) {
        app.arrange(window, &size(window));
    }
    scroll(window, 0);
    repaint(window);
    complain(window, result.as_ref().map(|_| ()).map_err(|text| &text[..]));
}
