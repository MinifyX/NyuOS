// SPDX-License-Identifier: GPL-2.0-or-later
//! Unterseite „Websuche“: ob das Startmenü sie anbietet und mit welcher Suchmaschine. Mit `/suche` erfährt der Kernel, was hier gilt, welcher
//! Browser sie öffnet und welche Einstellungen es gibt. Die Registry und die Browser kennt er selbst nicht.
use crate::{look::{ROW, TITLE}, taskbar::{knob, line}, *};
use assoc::Target;
use grafik::NORMAL;

/// Hier merkt sich auch das Startmenü selbst, was angeheftet ist.
const KEY: &str = r"Software\NyuOS\Startmenü";
const ON: &str = "Websuche";
const ENGINE: &str = "Suchmaschine";
/// Name und Adresse, `%s` steht für das Gesuchte.
const ENGINES: [(&str, &str); 5] = [("DuckDuckGo", "https://duckduckgo.com/?q=%s"), ("Ecosia", "https://www.ecosia.org/search?q=%s"),
    ("Startpage", "https://www.startpage.com/do/search?query=%s"), ("Google", "https://www.google.com/search?q=%s"), ("Bing", "https://www.bing.com/search?q=%s")];
const LONGEST: usize = 300;
const FIELD: u64 = 7;
const WRONG: &str = "Die Adresse muss mit https:// anfangen. Wo der gesuchte Text hingehört, steht %s.";
const FAILED: &str = "Die Auswahl ließ sich nicht speichern.";

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Toggle,
    Engine(usize),
    /// Die eigene Adresse übernehmen
    Take,
}
pub struct Page {
    field: u64,
    /// „Eigene Adresse“ ist angeklickt, aber noch keine übernommen.
    own: bool,
}
fn is_on() -> bool {
    store::number(KEY, ON) != Some(0)
}
/// Eine eigene Adresse, die auch der Kernel annimmt
fn check(address: &str) -> bool {
    let rest = address.strip_prefix("https://").or_else(|| address.strip_prefix("http://"));
    let host = rest.map_or("", |rest| rest.split(['/', '?', '#']).next().unwrap_or(""));
    !host.is_empty() && !host.contains('%') && address.len() <= LONGEST && address.matches("%s").count() == 1
        && address.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}'))
}
/// Name, Adresse und die Stelle in `ENGINES`, bei einer eigenen steht statt des Namens der Rechner
fn engine() -> (String, String, Option<usize>) {
    let chosen = store::text(KEY, ENGINE).unwrap_or_default();
    if check(&chosen) {
        let host = chosen.split('/').nth(2).unwrap_or("").split('?').next().unwrap_or("");
        return (host.into(), chosen, None);
    }
    let at = ENGINES.iter().position(|one| one.0 == chosen).unwrap_or(0);
    (ENGINES[at].0.into(), ENGINES[at].1.into(), Some(at))
}
/// Kurz, was gilt
pub fn about() -> String {
    if is_on() { engine().0 } else { "Aus".into() }
}

impl Page {
    pub unsafe fn new(window: u64) -> Self {
        // WS_CHILD, WS_CLIPSIBLINGS, ES_AUTOHSCROLL
        let field = CreateWindowExW(0x200, wide("EDIT").as_ptr(), null(), 0x4401_0080, 0, 0, 10, 10, window, FIELD, 0, 0);
        SendMessageW(field, 0x30, GetStockObject(17), 0);
        SendMessageW(field, 0xc5, LONGEST as u64, 0);
        SendMessageW(field, 0x1501, 1, wide("https://example.com/?q=%s").as_ptr() as i64);
        Page { field, own: false }
    }
    pub fn open(&mut self) {
        let (_, address, at) = engine();
        self.own = at.is_none();
        unsafe { SetWindowTextW(self.field, wide(if self.own { &address } else { "" }).as_ptr()) };
    }
    pub fn is_field(&self, field: u64) -> bool {
        field == self.field
    }
    /// Karte mit dem Schalter und die mit den Suchmaschinen
    fn cards(&self, client: &Rect, scroll: i32) -> [Rect; 2] {
        let switch = Rect::sized(side(client) + EDGE, HEAD - scroll, client.right - side(client) - 2 * EDGE, RULE);
        let rows = ENGINES.len() as i32 + 1 + i32::from(self.own);
        [switch, Rect { top: switch.bottom + 22 + TITLE, bottom: switch.bottom + 22 + TITLE + ROW * rows, ..switch }]
    }
    fn row(list: &Rect, at: usize) -> Rect {
        Rect { top: list.top + ROW * at as i32, bottom: list.top + ROW * (at as i32 + 1), ..*list }
    }
    pub fn bottom(&self, client: &Rect, scroll: i32) -> i32 {
        self.cards(client, scroll)[usize::from(is_on())].bottom
    }
    pub fn items(&self, client: &Rect, scroll: i32) -> Vec<(Rect, Action)> {
        let [switch, list] = self.cards(client, scroll);
        let mut items = vec![(knob(&switch), Action::Web(Do::Toggle))];
        if is_on() {
            items.extend((0..=ENGINES.len()).map(|at| (Page::row(&list, at), Action::Web(Do::Engine(at)))));
            if self.own {
                let row = Page::row(&list, ENGINES.len() + 1);
                items.push((Rect::sized(row.right - TILE_GAP - 120, row.top + 11, 120, 32), Action::Web(Do::Take)));
            }
        }
        items
    }
    /// Schiebt das Eingabefeld an seinen Platz oder versteckt es.
    pub unsafe fn arrange(&self, client: &Rect, scroll: i32, shown: bool) {
        let row = Page::row(&self.cards(client, scroll)[1], ENGINES.len() + 1);
        let seen = shown && self.own && is_on() && row.top >= HEAD - 20;
        SetWindowPos(self.field, 0, row.left + TILE_GAP + 32, row.top + 11, row.width() - 2 * TILE_GAP - 32 - 132, 32, if seen { 0x54 } else { 0x94 });
    }
    pub unsafe fn paint(&self, app: &App, dc: u64, client: &Rect, section: u64) {
        let [switch, list] = self.cards(client, app.scroll);
        card(dc, &switch);
        label(dc, &switch, "Im Startmenü anbieten", "Was du dort tippst, geht erst mit dem Klick an die Suchmaschine", 60);
        if is_on() {
            write(dc, section, Rect { top: list.top - TITLE, bottom: list.top - 6, ..list }, INK, "Suchmaschine", LINE);
            card(dc, &list);
        }
        let chosen = if self.own { ENGINES.len() } else { engine().2.unwrap_or(ENGINES.len()) };
        for (area, action) in self.items(client, app.scroll) {
            match action {
                Action::Web(Do::Toggle) => app.switch(dc, &area, action, is_on()),
                Action::Web(Do::Engine(at)) => {
                    if at > 0 {
                        line(dc, &area);
                    }
                    // Der Kreis steht hier links.
                    app.radio(dc, &Rect { right: area.left + 2 * TILE_GAP + 20, ..area }, action, at == chosen);
                    let name = ENGINES.get(at).map_or("Eigene Adresse …", |one| one.0);
                    write(dc, GetStockObject(17), Rect { left: area.left + TILE_GAP + 32, ..area }, INK, name, LINE);
                }
                _ => app.button(dc, &area, action, "Übernehmen"),
            }
        }
    }
    pub unsafe fn act(&mut self, what: Do) -> Result<(), &'static str> {
        let done = match what {
            Do::Toggle => store::set_number(KEY, ON, u32::from(!is_on())),
            Do::Engine(at) => match ENGINES.get(at) {
                Some(one) => {
                    self.own = false;
                    store::set_text(KEY, ENGINE, one.0)
                }
                // Gilt erst, wenn eine Adresse dasteht.
                None => {
                    self.own = true;
                    SetFocus(self.field);
                    true
                }
            },
            Do::Take => {
                let address = String::from_utf16_lossy(&window_text(self.field));
                let address = address.trim();
                if !check(address) {
                    return Err(WRONG);
                }
                store::set_text(KEY, ENGINE, address)
            }
        };
        if done { Ok(()) } else { Err(FAILED) }
    }
}
/// Breite des Texts, der auf „Standardprogramme“ rechts steht
pub fn width() -> i32 {
    NORMAL.width(&about(), 14) + 2
}

/// Was in den Bereichen steht, für die Vorschau im Startmenü
const AREAS: [&str; PAGES.len()] = ["Hintergrund, Farben, Größe, Taskleiste und Startmenü", "Auflösung, Größe und Anordnung der Bildschirme", "Klänge des Systems, Kanäle und was bei Gesprächen und Spielen am Ton geändert wird", "Angeschlossene Tastaturen und ihr Layout", "Name, Bild, PIN und Kennwort, und wer sich noch anmelden kann",
    "Wie viel Platz frei ist und was ihn belegt", "Verbindung, Adresse und was Programme im Netzwerk dürfen", "Uhrzeit, Zeitzone und Abgleich",
    "Akku, Bildschirm und Standby, und was die Ein/Aus-Taste tut", "Hilfen beim Sehen, Tippen und Hören", "Womit sich Links und Dateien öffnen",
    "Virenschutz, KI-Agenten, Administratorrechte und die Zwischenablage", "Dieser PC und seine Version"];
/// Schreibt in die Ausgabe, je Zeile etwas: der Browser für Links, die Suchmaschine mit ihrer Adresse, und jede Einstellung mit dem Bereich, in
/// dem sie steht, was es dort gibt, anderen Wörtern dafür und ihrer Seite. So liest es `shell::facts`.
pub unsafe fn tell() -> u32 {
    let scheme: Vec<u16> = "https".encode_utf16().collect();
    let mut all = String::new();
    if let Some(browser) = assoc::current(Target::Scheme(&scheme)) {
        all += &format!("B\t{}\n", defaults::shown(&browser));
    }
    if is_on() {
        let (name, address, _) = engine();
        all += &format!("E\t{name}\t{address}\n");
    }
    for (title, words, page) in search::TOPICS {
        let place = if page < SUB || name(page) == title { name(owner(page)).into() } else { format!("{} › {}", name(owner(page)), name(page)) };
        all += &format!("T\t{title}\t{place}\t{}\t{words}\t{page}\t{}\t{:x}\n", AREAS[owner(page)], owner(page), PAGES[owner(page)].1);
    }
    for (at, (title, words, about, color, _)) in search::CENTER.iter().enumerate() {
        all += &format!("T\t{title}\tAdmin Center\t{about}\t{words}\t{}\t{}\t{color:x}\n", search::CENTER_PAGES + at, PAGES.len());
    }
    let (mut rest, mut count) = (all.as_bytes(), 0);
    while !rest.is_empty() {
        if WriteFile(GetStdHandle(-11i32 as u32), rest.as_ptr(), rest.len().min(1 << 14) as u32, &mut count, 0) == 0 || count == 0 {
            return 1;
        }
        rest = &rest[count as usize..];
    }
    0
}
