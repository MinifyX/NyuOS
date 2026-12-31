// SPDX-License-Identifier: GPL-2.0-or-later
//! Seite „Standardprogramme“: eine Zeile je Aufgabe mit dem Programm, das gerade gilt, dahinter die Auswahl. Was ein Programm kann,
//! steht wie bei Windows in der Registry, gemerkt wird die Wahl in `assoc`.
use crate::{network::{DrawIconEx, PrivateExtractIconsW}, face, getting::{Getting, Needs, News}, load::{self, Source, Trouble}, look::{way, ROW}, taskbar::line, web, *};
use assoc::{Application, Target};
use grafik::{sign, NORMAL};

/// Eine Aufgabe und die Adressen und Dateien, die dazugehören
struct Task {
    about: &'static str,
    schemes: &'static [&'static str],
    endings: &'static [&'static str],
}
/// In der Reihenfolge der Unterseiten ab `BROWSER`
const TASKS: [Task; 5] = [
    Task { about: "Links und Webseiten", schemes: &["http", "https"], endings: &[".html", ".htm"] },
    Task { about: "Adressen und Nachrichten", schemes: &["mailto"], endings: &[] },
    Task { about: "PNG, JPEG und weitere", schemes: &[], endings: &[".png", ".jpg", ".jpeg", ".jfif", ".gif", ".bmp", ".webp", ".tif", ".tiff", ".heic", ".avif"] },
    Task { about: "TXT, LOG und weitere", schemes: &[], endings: &[".txt", ".log", ".md", ".ini", ".cfg", ".conf", ".nfo"] },
    Task { about: "Lieder und Filme", schemes: &[], endings: &[".mp3", ".wav", ".flac", ".ogg", ".opus", ".m4a", ".aac", ".wma", ".mp4", ".mkv", ".avi", ".mov", ".webm", ".wmv", ".m4v", ".mpg", ".mpeg"] },
];
/// Ein bekannter Browser: Name, Seite des Herstellers, Programm, ein Teil seines Pfads, der es von anderen unterscheidet, und
/// der Ordner, in den er sich installiert
struct Browser {
    name: &'static str,
    site: &'static str,
    program: &'static str,
    part: &'static str,
    folder: &'static str,
    /// `None`: NyuOS kann es noch nicht selbst laden.
    source: Option<Source>,
}
const BROWSERS: [Browser; 6] = [
    Browser { name: "Firefox", site: "mozilla.org", program: "firefox.exe", part: r"\", folder: "Mozilla Firefox",
        source: Some(Source { hosts: &["download.mozilla.org", "download-installer.cdn.mozilla.net"], path: "/?product=firefox-latest-ssl&os=win64&lang=de",
        maker: "Mozilla Corporation", arguments: "/S", needs: Needs::OfPackage(1450) }) },
    Browser { name: "Chrome", site: "google.com", program: "chrome.exe", part: r"\google\chrome\", folder: r"Google\Chrome\Application",
        source: Some(Source { hosts: &["dl.google.com"], path: "/chrome/install/ChromeStandaloneSetup64.exe", maker: "Google LLC",
        // Ohne Kennung richtet das Setup nur den Updater ein.
        arguments: "/silent /install \"appguid={8A69D345-D564-463C-AFF1-A69D9E530F96}&usagestats=0&appname=Chrome&needsadmin=true\"", needs: Needs::OfPackage(2380) }) },
    Browser { name: "Edge", site: "microsoft.com", program: "msedge.exe", part: r"\edge\", folder: r"Microsoft\Edge\Application",
        source: Some(Source { hosts: &["go.microsoft.com", "c2rsetup.officeapps.live.com"], path: "/fwlink/?linkid=2108834&Channel=Stable&language=de",
        maker: "Microsoft Corporation", arguments: "/silent /install", needs: Needs::Loads(10600) }) },
    Browser { name: "Brave", site: "brave.com", program: "brave.exe", part: r"\brave-browser\", folder: r"BraveSoftware\Brave-Browser\Application",
        source: Some(Source { hosts: &["github.com", "release-assets.githubusercontent.com"],
        path: "/brave/brave-browser/releases/latest/download/BraveBrowserStandaloneSetup.exe", maker: "Brave Software, Inc.", arguments: "/silent /install", needs: Needs::OfPackage(3150) }) },
    Browser { name: "Opera", site: "opera.com", program: "opera.exe", part: r"\opera\", folder: "Opera",
        source: Some(Source { hosts: &["net.geo.opera.com"], path: "/opera/stable/windows", maker: "Opera Norway AS", arguments: "--silent", needs: Needs::Loads(3400) }) },
    Browser { name: "Vivaldi", site: "vivaldi.com", program: "vivaldi.exe", part: r"\", folder: r"Vivaldi\Application",
        source: Some(Source { hosts: &["downloads.vivaldi.com"], path: "/stable/Vivaldi.x64.exe", maker: "Vivaldi Technologies AS", arguments: "--vivaldi-silent --system-level --do-not-launch-chrome", needs: Needs::OfPackage(1920) }) },
];
/// Ordner, in die sich Browser installieren, für alle oder nur für einen Benutzer
const HOMES: [(&str, &str); 5] = [("ProgramFiles", ""), ("SystemDrive", r"\Programme"), ("ProgramFiles(x86)", ""), ("LOCALAPPDATA", ""), ("LOCALAPPDATA", r"\Programs")];

/// Was schiefgehen kann, die Stelle steht in `News::Failed`
const WHY: [&str; 10] = ["NyuOS kann dieses Programm noch nicht selbst herunterladen.", "Nach dem Installieren war es nicht zu finden.", "Dafür ist gerade kein Platz im Arbeitsspeicher.",
    "Es kam keine Verbindung zum Hersteller zustande.", "Die Verbindung zum Hersteller war nicht sicher, deshalb wurde nichts geladen.", "Der Hersteller bietet es gerade nicht an.",
    "Der Datenträger ist voll oder nicht beschreibbar.", "Die geladene Datei war nicht vom Hersteller. Sie wurde gelöscht und nicht gestartet.", "Das Installationsprogramm ließ sich nicht starten.", "Es braucht zum Installieren Administratorrechte."];
const NOT_YET: u32 = 0;
const NOT_FOUND: u32 = 1;
const NO_ROOM: u32 = 2;
fn reason(trouble: Trouble) -> u32 {
    match trouble {
        Trouble::Connection | Trouble::Stopped => 3,
        Trouble::Unsafe => 4,
        Trouble::Missing => 5,
        Trouble::Disk => 6,
        Trouble::Forged => 7,
        Trouble::Refused => 8,
        Trouble::Denied => 9,
    }
}
/// So fein fährt der Balken.
const FINE: i32 = 64;
/// Neues vom Thread, der lädt: Nummer des Anlaufs und `News::code`
pub const HEARD: u32 = 0x8010;
/// Der Anlauf, der noch zählt. Daran merkt der Thread, dass er aufhören soll.
static ROUND: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    /// Eintrag der Liste
    Pick(usize),
    Other,
    Stop,
}
/// Was in der Liste einer Aufgabe steht
struct Entry {
    name: String,
    about: String,
    /// Leer = nicht installiert
    program: Vec<u16>,
    browser: Option<usize>,
}
#[derive(Default)]
pub struct Page {
    /// Was je Aufgabe gilt: Name und Programm. Ohne Programm sind es mehrere verschiedene.
    now: Vec<Option<(String, Vec<u16>)>>,
    entries: Vec<Entry>,
    getting: Getting,
    /// Womit das letzte Installationsprogramm aufgehört hat, wenn es ein Fehler war
    ended: u32,
    /// So weit steht der Balken gerade, in Teilen von `FINE` je Prozent. Er fährt dem Stand hinterher.
    shown: i32,
    /// Symbole installierter Programme in einer Größe, 0 = es hat keins
    icons: RefCell<Vec<(Vec<u16>, i32, u64)>>,
}

/// Gehört die Seite zu einer Aufgabe? Dann die Stelle in `TASKS`
fn task(page: usize) -> Option<usize> {
    page.checked_sub(BROWSER).filter(|&at| at < TASKS.len())
}
fn text(text: &[u16]) -> String {
    String::from_utf16_lossy(text)
}
fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
fn brand(program: &[u16]) -> Option<usize> {
    let path = text(program).to_lowercase();
    BROWSERS.iter().position(|one| path.rsplit('\\').next() == Some(one.program) && path.contains(one.part))
}
/// Wo ein bekannter Browser liegt: angemeldet, unter `App Paths` oder im üblichen Ordner
unsafe fn find(which: usize) -> Option<Vec<u16>> {
    let browser = &BROWSERS[which];
    let is_it = |program: &Vec<u16>| brand(program) == Some(which);
    if let Some(one) = assoc::registered(Target::Scheme(&units("https"))).into_iter().find(|one| is_it(&one.program)) {
        return Some(one.program);
    }
    let usual = HOMES.iter().filter_map(|(variable, more)| {
        let mut home = [0u16; 300];
        let length = GetEnvironmentVariableW(wide(variable).as_ptr(), home.as_mut_ptr(), 300) as usize;
        (1..300).contains(&length).then(|| [&home[..length], &units(&format!(r"{more}\{}\{}", browser.folder, browser.program))].concat())
    });
    assoc::app_path(browser.program).filter(is_it).into_iter().chain(usual).find(|path| assoc::is_there(path))
}
/// So heißt das Programm bei uns.
pub fn shown(one: &Application) -> String {
    brand(&one.program).map_or_else(|| text(&one.name), |at| BROWSERS[at].name.into())
}
unsafe fn now(task: &Task) -> Option<(String, Vec<u16>)> {
    let current = |name: &&str| {
        let units = units(name);
        assoc::current(if name.starts_with('.') { Target::File(&units) } else { Target::Scheme(&units) })
    };
    // Ein Browser ist, was Links öffnet. Ob Dateien woanders hingehören, steht unter „Nach Dateiart“.
    let mut all = if task.schemes.is_empty() { task.endings } else { task.schemes }.iter().filter_map(current);
    let first = all.next()?;
    if !all.all(|one| assoc::same(&one.program, &first.program)) {
        return Some(("Verschiedene".into(), Vec::new()));
    }
    Some((shown(&first), first.program))
}
unsafe fn entries(task: &Task, now: &Option<(String, Vec<u16>)>) -> Vec<Entry> {
    let mut all: Vec<Entry> = if task.schemes.contains(&"http") {
        BROWSERS.iter().enumerate().map(|(at, one)| Entry { name: one.name.into(), about: one.site.into(), program: find(at).unwrap_or_default(), browser: Some(at) }).collect()
    } else {
        Vec::new()
    };
    let mut add = |name: String, program: Vec<u16>| {
        if !program.is_empty() && !all.iter().any(|one| assoc::same(&one.program, &program)) {
            all.push(Entry { name, about: text(&program), program, browser: None });
        }
    };
    let own = task.schemes.iter().map(|name| assoc::registered(Target::Scheme(&units(name))))
        .chain(task.endings.iter().filter(|_| task.schemes.is_empty()).map(|name| assoc::registered(Target::File(&units(name)))));
    // Browser melden sich auch für Bilder, Filme und Texte an. Wer dafür einen will, nimmt ihn unter „Anderes Programm“.
    let browsers = if task.schemes.is_empty() { assoc::registered(Target::Scheme(&units("https"))) } else { Vec::new() };
    let fits_here = |one: &Application| !task.schemes.is_empty() || brand(&one.program).is_none() && !browsers.iter().any(|browser| assoc::same(&browser.program, &one.program));
    for one in own.flatten().filter(fits_here) {
        add(text(&one.name), one.program);
    }
    if task.schemes.is_empty() {
        for one in assoc::applications().into_iter().filter(fits_here) {
            if task.endings.iter().any(|ending| assoc::fits(&one.class, &units(ending))) {
                add(text(&one.name), one.program);
            }
        }
    }
    if let Some((name, program)) = now {
        add(name.clone(), program.clone());
    }
    all
}
/// Ab jetzt öffnet dieses Programm alles, was zu der Aufgabe gehört und was es kann.
unsafe fn choose(task: &Task, program: &[u16]) -> bool {
    let Some(general) = assoc::add_application(program) else { return false };
    let own = |target: Target| assoc::registered(target).into_iter().find(|one: &Application| assoc::same(&one.program, program)).map(|one| one.class);
    let mut some = false;
    for name in task.schemes {
        let name = units(name);
        if !assoc::choose_scheme(&name, &own(Target::Scheme(&name)).unwrap_or_else(|| general.class.clone())) {
            return false;
        }
        some = true;
    }
    for ending in task.endings {
        let ending = units(ending);
        let Some(class) = own(Target::File(&ending)).or_else(|| assoc::fits(&general.class, &ending).then(|| general.class.clone())) else { continue };
        if !assoc::choose(&ending, Some(&class)) {
            return false;
        }
        some = true;
    }
    some
}
/// Lädt und installiert nebenher.
unsafe extern "system" fn work(argument: u64) -> u32 {
    let (window, round, which) = *Box::from_raw(argument as *mut (u64, u32, usize));
    let tell = |news: News| {
        PostMessageW(window, HEARD, round.into(), news.code());
        ROUND.load(Relaxed) == round
    };
    let done = BROWSERS[which].source.as_ref().ok_or(NOT_YET).and_then(|source| load::get(source, &tell).map_err(reason));
    tell(done.map_or_else(News::Failed, |code| if code == 0 { News::Done } else { News::Ended(code) }));
    0
}

impl Page {
    /// Sieht nach, was gerade gilt und was es gibt.
    pub unsafe fn refresh(&mut self, page: usize) {
        self.now = TASKS.iter().map(|task| now(task)).collect();
        self.entries = task(page).map_or_else(Vec::new, |at| entries(&TASKS[at], &self.now[at]));
    }
    /// Seitenwechsel: Ein alter Fehler ist dann keine Nachricht mehr.
    pub fn leave(&mut self) {
        if self.getting.failed().is_some() {
            self.getting.stop();
        }
    }
    unsafe fn set(&mut self, page: usize, program: &[u16]) -> Result<(), &'static str> {
        let done = task(page).is_some_and(|at| choose(&TASKS[at], program));
        self.refresh(page);
        if done { Ok(()) } else { Err("Dieses Programm lässt sich dafür nicht verwenden.") }
    }
    /// Ein Schritt des Balkens. Liefert, ob er noch unterwegs ist, und was neu zu zeichnen ist.
    pub fn advance(&mut self, client: &Rect, scroll: i32) -> (bool, Option<Rect>) {
        let Some((which, _)) = self.getting.running() else {
            self.shown = 0;
            return (false, None);
        };
        let (old, goal) = (self.shown, self.getting.whole(BROWSERS[which].source.as_ref().map_or(0, |source| source.needs.loading())) as i32 * FINE);
        // Erst schnell, dann sanft
        let new = if goal > old { old + ((goal - old) / 16).max(1) } else { goal };
        self.shown = new;
        let list = self.cards(client, scroll)[0];
        (new != goal, (new != old).then(|| Rect::sized(list.left, list.top + ROW * which as i32, list.width(), ROW)))
    }
    fn stop(&mut self) {
        ROUND.store(self.getting.stop(), Relaxed);
    }
    /// Geht etwas schief, kommt der Satz zurück, der das dem Benutzer sagt.
    pub unsafe fn heard(&mut self, page: usize, round: u32, news: News) -> Result<(), String> {
        let running = self.getting.running().is_some();
        let Some(which) = self.getting.hear(round, news) else {
            self.ended = 0;
            return if running && self.getting.failed().is_some() { Err(self.hint()) } else { Ok(()) };
        };
        self.ended = if let News::Ended(code) = news { code } else { 0 };
        match find(which) {
            Some(program) => {
                let done = choose(&TASKS[0], &program);
                self.refresh(page);
                if done { Ok(()) } else { Err("Der Browser ist installiert, ließ sich aber nicht als Standard eintragen.".into()) }
            }
            None => {
                let round = self.getting.start(which);
                ROUND.store(round, Relaxed);
                self.getting.hear(round, News::Failed(NOT_FOUND));
                Err(self.hint())
            }
        }
    }
    /// Was im Kreis links gewählt ist: solange geladen wird, das Neue
    fn is_chosen(&self, page: usize, at: usize) -> bool {
        let entry = &self.entries[at];
        if let Some((which, _)) = self.getting.running().filter(|_| page == BROWSER) {
            return entry.browser == Some(which);
        }
        let now = task(page).and_then(|at| self.now[at].as_ref());
        !entry.program.is_empty() && now.is_some_and(|now| assoc::same(&now.1, &entry.program))
    }
    /// Der Fehlercode zu dem, was zuletzt nicht ging, 0 = keiner
    pub fn code(&self) -> u32 {
        if self.getting.failed().is_some_and(|(_, why)| why == NOT_FOUND) { self.ended } else { 0 }
    }
    /// Was unter der Browserwahl steht
    fn hint(&self) -> String {
        let keeps = match self.now.first() {
            Some(Some((name, program))) if !program.is_empty() => Some(name),
            _ => None,
        };
        if let Some((which, why)) = self.getting.failed() {
            let rest = keeps.map_or("Es bleibt alles, wie es war.".into(), |name| format!("Deine Links öffnet weiter {name}."));
            let why = match self.ended {
                code if code != 0 && why == NOT_FOUND => "Das Installationsprogramm hat mit einem Fehler aufgehört.",
                _ => WHY[(why as usize).min(WHY.len() - 1)],
            };
            return format!("{} ist noch nicht installiert. {why} {rest}", BROWSERS[which].name);
        }
        let first = "Wählst du ein Programm, das noch fehlt, lädt NyuOS es automatisch von der offiziellen Seite des Herstellers herunter und installiert es.";
        match (self.getting.running(), keeps) {
            (Some((which, _)), Some(name)) => format!("{first} Bis {} fertig ist, öffnet {name} deine Links.", BROWSERS[which].name),
            _ => first.into(),
        }
    }
}

fn whole(client: &Rect, top: i32, height: i32) -> Rect {
    Rect::sized(side(client) + EDGE, top, client.right - side(client) - 2 * EDGE, height)
}
impl Page {
    /// Karte mit den Programmen und die für ein anderes. Ohne Programme steht in der ersten nur das.
    fn cards(&self, client: &Rect, scroll: i32) -> [Rect; 2] {
        let list = whole(client, HEAD - scroll, ROW * self.entries.len().max(1) as i32);
        [list, whole(client, list.bottom + 14, ROW)]
    }
    fn hint_area(&self, client: &Rect, scroll: i32) -> Rect {
        let other = self.cards(client, scroll)[1];
        let area = Rect { left: other.left + 32, top: other.bottom + 14, right: other.right - 4, bottom: 0 };
        Rect { bottom: area.top + 20 * (NORMAL.width(&self.hint(), 14) / area.width().max(1) + 2), ..area }
    }
    pub fn bottom(&self, page: usize, client: &Rect, scroll: i32) -> i32 {
        match page {
            KINDS => whole(client, HEAD - scroll, 0).top + ROW * (TASKS.len() as i32 + 2) + 14,
            BROWSER => self.hint_area(client, scroll).bottom,
            _ => self.cards(client, scroll)[1].bottom,
        }
    }
    pub fn items(&self, page: usize, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        if page == KINDS {
            // Zuletzt „Nach Dateiart“ und die Websuche in einer eigenen Karte
            let row = |at: usize| whole(client, HEAD - scroll + ROW * at as i32 + if at >= TASKS.len() { 14 } else { 0 }, ROW);
            return (0..=TASKS.len()).map(|at| BROWSER + at).chain([WEB]).enumerate().map(|(at, page)| (row(at), Action::Page(page))).collect();
        }
        let [list, other] = self.cards(client, scroll);
        let row = |at: usize| Rect { top: list.top + ROW * at as i32, bottom: list.top + ROW * (at as i32 + 1), ..list };
        let mut items = Vec::new();
        // Der Knopf liegt in der Zeile und kommt deshalb zuerst.
        if let (BROWSER, Some((which, News::Percent(_)))) = (page, self.getting.running()) {
            items.push((Rect::sized(list.right - TILE_GAP - 97, row(which).top + 11, 97, 32), Action::Default(Do::Stop)));
        }
        items.extend((0..self.entries.len()).map(|at| (row(at), Action::Default(Do::Pick(at)))));
        items.push((other, Action::Default(Do::Other)));
        items
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect) {
        let items = self.items(app.page, client, app.scroll);
        if app.page == KINDS {
            card(dc, &items[0].0.join(&items[TASKS.len() - 1].0));
            card(dc, &items[TASKS.len()].0.join(&items[TASKS.len() + 1].0));
            for (at, (area, action)) in items.into_iter().enumerate() {
                way(app, dc, &area, action, at % TASKS.len() == 0);
                if action == Action::Page(WEB) {
                    let room = web::width();
                    write(dc, GetStockObject(17), Rect::sized(area.right - TILE_GAP - 32 - room, area.top, room, ROW), INK, &web::about(), LINE | 2);
                    label(dc, &area, name(WEB), "Im Startmenü und womit", room + 40);
                    continue;
                }
                let Some(task) = TASKS.get(at) else {
                    label(dc, &area, name(ENDINGS), "Für jede Endung einzeln", 28);
                    continue;
                };
                let now = self.now.get(at).and_then(Option::as_ref);
                let shown = now.map_or("Nichts gewählt", |now| &now.0);
                let room = NORMAL.width(shown, 14).min(area.width() / 2 - 40) + 2;
                let place = Rect::sized(area.right - TILE_GAP - 32 - room, area.top, room, ROW);
                write(dc, GetStockObject(17), place, if now.is_some() { INK } else { MUTED }, shown, LINE | 2);
                let mut room = room + 40;
                if let Some(which) = now.and_then(|now| brand(&now.1)) {
                    let program = now.map_or(&[][..], |now| &now.1);
                    self.logo(app, dc, &Rect::sized(place.left - 30, area.top + 16, 22, 22), Some(which), program, shown);
                    room += 30;
                }
                label(dc, &area, name(BROWSER + at), task.about, room);
            }
            return;
        }
        let [list, other] = self.cards(client, app.scroll);
        card(dc, &list);
        card(dc, &other);
        if self.entries.is_empty() {
            write(dc, GetStockObject(17), Rect { left: list.left + TILE_GAP, ..list }, MUTED, "Noch ist kein Programm dafür installiert.", LINE);
        }
        for (area, action) in items {
            match action {
                Action::Default(Do::Pick(at)) => self.paint_entry(app, dc, &area, action, at),
                Action::Default(Do::Other) => {
                    way(app, dc, &area, action, true);
                    label(dc, &area, "Anderes Programm", "Eins von diesem Rechner auswählen", 28);
                }
                _ => {}
            }
        }
        if app.page == BROWSER {
            let area = self.hint_area(client, app.scroll);
            face::icon(dc, &Rect::sized(area.left - 30, area.top, 20, 20), sign::INFO, MUTED, CANVAS);
            // DT_WORDBREAK
            write(dc, GetStockObject(17), area, MUTED, &self.hint(), 0x10);
        }
    }
    /// Das Symbol aus dem Programm selbst. Fehlt ein Browser noch, liegt es im System (`browserzeichen.py`), und ohne das ist es eine Weltkugel, sonst der erste Buchstabe.
    unsafe fn logo(&self, app: &App, dc: u64, area: &Rect, browser: Option<usize>, program: &[u16], name: &str) {
        let side = wallpaper::scale().size(area.width());
        let icon = match browser {
            _ if !program.is_empty() => self.icon(program, side),
            Some(which) => self.icon(&units(&format!(r"C:\Windows\Symbole\{}.ico", BROWSERS[which].program.trim_end_matches(".exe"))), side),
            None => 0,
        };
        if icon != 0 {
            DrawIconEx(dc, area.left, area.top, icon, area.width(), area.height(), 0, 0, 3);
        } else if browser.is_some() {
            round(dc, area, if side > 30 { 10 } else { 6 }, color(ELEVATED), color(ELEVATED));
            face::icon(dc, &area.grown(-area.width() / 5), sign::GLOBE, MUTED, ELEVATED);
        } else {
            letter(app, dc, area, 10, CONTROL, name);
        }
    }
    unsafe fn icon(&self, program: &[u16], side: i32) -> u64 {
        let mut icons = self.icons.borrow_mut();
        if let Some(known) = icons.iter().find(|known| known.0 == program && known.1 == side) {
            return known.2;
        }
        let (path, mut icon): (Vec<u16>, nt::Word) = (program.iter().copied().chain([0]).collect(), 0);
        if PrivateExtractIconsW(path.as_ptr(), 0, side, side, &mut icon, null_mut(), 1, 0) != 1 {
            icon = 0;
        }
        icons.push((program.to_vec(), side, client::sign(icon)));
        client::sign(icon)
    }
    unsafe fn paint_entry(&self, app: &App, dc: u64, area: &Rect, action: Action, at: usize) {
        let (entry, normal) = (&self.entries[at], GetStockObject(17));
        if at > 0 {
            line(dc, area);
        }
        // Der Kreis steht hier links.
        app.radio(dc, &Rect { right: area.left + 2 * TILE_GAP + 20, ..*area }, action, self.is_chosen(app.page, at));
        let tile = Rect::sized(area.left + TILE_GAP + 32, area.top + 9, 36, 36);
        self.logo(app, dc, &tile, entry.browser, &entry.program, &entry.name);
        let mut about = &*entry.about;
        let (right, narrow) = (area.right - TILE_GAP, area.width() < 480);
        let state = |strokes, ink: u32, text: &str| {
            let width = NORMAL.width(text, 14) + 2;
            write(dc, normal, Rect { left: right - width, right, ..*area }, MUTED, text, LINE | 2);
            face::icon(dc, &Rect::sized(right - width - 25, area.top + 18, 18, 18), strokes, ink, SURFACE);
            width + 34
        };
        let room = match self.getting.running().filter(|now| app.page == BROWSER && entry.browser == Some(now.0)) {
            Some((_, news)) => {
                // Was schon installiert wird, lässt sich nicht mehr abbrechen.
                let mut right = right;
                if let News::Percent(_) = news {
                    let button = Rect::sized(right - 97, area.top + 11, 97, 32);
                    app.button(dc, &button, Action::Default(Do::Stop), "Abbrechen");
                    right = button.left - 12;
                }
                let shown = self.shown;
                write(dc, normal, Rect { left: right - 48, right, ..*area }, MUTED, &format!("{} %", shown / FINE), LINE | 2);
                let mut room = area.right - TILE_GAP - right + 60;
                if !narrow {
                    let bar = Rect::sized(right - 48 - 122, area.top + 23, 110, 8);
                    pill(dc, &bar, color(BORDER));
                    // Unter 8 Punkten wäre es kein Balken mit runden Enden mehr.
                    pill(dc, &Rect { right: bar.left + (110 * shown / (100 * FINE)).max(8), ..bar }, color(page_color(STORAGE)));
                    room += 122;
                }
                about = if let News::Percent(_) = news { "Wird geladen …" } else { "Wird installiert …" };
                room
            }
            None if app.page != BROWSER => 0,
            None if entry.program.is_empty() => state(sign::LOAD, MUTED, "Nicht installiert"),
            None => state(sign::CHECK, page_color(NETWORK), "Installiert"),
        };
        label(dc, &Rect { left: tile.right - TILE_GAP + 12, ..*area }, &entry.name, about, room);
    }
}
/// Farbiges Feld mit dem ersten Buchstaben
unsafe fn letter(app: &App, dc: u64, area: &Rect, radius: i32, back: u32, name: &str) {
    let back = color(tint().map_or(back, grafik::readable));
    round(dc, area, radius, back, back);
    let first: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    write(dc, app.letters[usize::from(area.width() > 30)], *area, WHITE, &first, LINE | 1);
}

pub unsafe fn act(window: u64, what: Do) {
    let Some(app) = app(window) else { return };
    let page = app.page;
    let result = match what {
        Do::Stop => {
            app.defaults.stop();
            app.focus = Action::Back;
            Ok(())
        }
        Do::Pick(at) => {
            let Some(entry) = app.defaults.entries.get(at) else { return };
            let (program, browser) = (entry.program.clone(), entry.browser);
            match browser.filter(|_| program.is_empty() || !assoc::is_there(&program)) {
                Some(which) if app.defaults.getting.running().is_some_and(|now| now.0 == which) => Ok(()),
                Some(which) => {
                    let round = app.defaults.getting.start(which);
                    app.defaults.shown = 0;
                    ROUND.store(round, Relaxed);
                    if !disk::thread(work, (window, round, which)) {
                        app.defaults.getting.hear(round, News::Failed(NO_ROOM));
                    }
                    Ok(())
                }
                None => {
                    app.defaults.stop();
                    app.defaults.set(page, &program)
                }
            }
        }
        Do::Other => match pick_program(window) {
            Some(program) => {
                // Während der Dialog offen war, kann alles anders geworden sein.
                let Some(app) = self::app(window) else { return };
                app.defaults.stop();
                app.defaults.set(page, &units(&program))
            }
            None => Ok(()),
        },
    };
    settle(window);
    complain(window, result);
}
/// Die Liste kann jetzt kürzer oder länger sein.
pub unsafe fn settle(window: u64) {
    let Some(app) = app(window) else { return };
    if !app.items(&size(window)).iter().any(|item| item.1 == app.focus) {
        app.focus = app.home();
    }
    scroll(window, 0);
    repaint(window);
}
/// `None`, wenn nichts gewählt wurde. Dass es kein Programm ist, sagt sonst der Aufrufer.
unsafe fn pick_program(window: u64) -> Option<String> {
    let picked = pick::choose(window, "Programm auswählen")?;
    Some(if picked.to_lowercase().ends_with(".exe") { picked } else { String::new() })
}
