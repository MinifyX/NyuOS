// SPDX-License-Identifier: GPL-2.0-or-later
//! Tabs der Konsole in ihrer Titelleiste, wie beim Windows Terminal. Die Leiste zeichnet `grafik::tabs`, die Eingabe steht in `input`.
use super::{terminal::Terminal, *};
use crate::input::Tab;
use grafik::{sign::{sign, Stroke}, tabs, Canvas, Color};

/// Farbe des Rands um das dunkle Fenster
pub const EDGE: Color = 0x3a3842;
const MOST: usize = 16;
const BUTTONS: &[Button] = &[Button::Close, Button::Maximize, Button::Minimize];
/// Erst ab hier zieht die Maus einen Tab.
const SURE: i32 = 5;
const ICON: &[Stroke] = &[Stroke::Line(&[(50, 75), (79, 100), (50, 125)]), Stroke::Line(&[(100, 133), (146, 133)])];
const _: () = assert!(TAB_BAR == tabs::HEIGHT);

/// Neue Tabs, die noch niemand bedient. Einen Thread starten geht nicht, solange der Schreibtisch gesperrt ist.
static NEW: Mutex<Vec<Arc<Tab>>> = Mutex::new(Vec::new());

#[derive(Default)]
pub struct Console {
    pub window: u32,
    /// Von links nach rechts
    pub terminals: Vec<Terminal>,
    pub at: usize,
    pub scroll: i32,
    /// Meldungen des Systems und von Programmen ohne Tab. Zu sehen sind sie erst, wenn jemand danach fragt.
    pub log: String,
}
/// So viel davon bleibt.
const MOST_LOG: usize = 64 * 1024;
impl Console {
    pub fn front(&mut self) -> Option<&mut Terminal> {
        self.terminals.get_mut(self.at)
    }
    /// Dieser Tab. Ist er schon zu, gibt es ihn nicht mehr, und wer in keinem läuft, hat auch keinen.
    pub fn of(&mut self, tab: Option<u32>) -> Option<&mut Terminal> {
        self.terminals.iter_mut().find(|terminal| Some(terminal.tab.number) == tab)
    }
    /// Merkt sich, was das System meldet. Vom Ältesten fällt weg, was nicht mehr hineinpasst.
    pub fn note(&mut self, text: &str) {
        self.log.push_str(text);
        if self.log.len() > MOST_LOG {
            let from = self.log.len() - MOST_LOG / 2;
            let start = self.log.as_bytes()[from..].iter().position(|&b| b == b'\n').map_or(self.log.len(), |at| from + at + 1);
            self.log.drain(..start);
        }
    }
}
/// Was auf dem Tab steht
fn label(terminal: &Terminal) -> String {
    let title = [&terminal.name, &terminal.title].into_iter().find(|title| !title.trim().is_empty()).map_or("Konsole", |title| title);
    // Was davor steht, kann das Programm darin nicht ändern.
    if terminal.tab.agent.load(Relaxed) != 0 { alloc::format!("KI-Agent: {title}") } else if terminal.tab.admin.load(Relaxed) { alloc::format!("Administrator: {title}") } else { title.into() }
}

impl Desktop {
    pub fn strip(&self, width: i32) -> tabs::Strip {
        tabs::Strip::new(width, self.console.terminals.len(), self.console.at, self.console.scroll, true, BUTTONS)
    }
    pub fn hit_strip(&self, window: &Window, x: i32, y: i32) -> Option<Strip> {
        if !window.has(TABS) {
            return None;
        }
        self.strip(window.frame.width()).hit(x - window.frame.left, y - window.frame.top)
    }
    pub fn console_frame(&self) -> Rect {
        self.find(self.console.window).map_or(Rect::default(), |window| window.frame)
    }
    /// Vor dem Titel eines Servers steht immer „Konsole“. So gibt er sich nicht für ein anderes Fenster aus.
    pub fn name_console(&mut self) {
        let id = self.console.window;
        let title = match self.console.front() {
            Some(terminal) if !terminal.name.is_empty() => alloc::format!("Konsole – {}", terminal.name),
            _ => "Konsole".into(),
        };
        self.damage_title(id);
        if let Some(window) = self.window(id).filter(|window| window.title != title) {
            window.title = title;
            self.damage_taskbar();
        }
    }

    /// Alle Tabs so groß wie das Fenster, auch die, die gerade niemand sieht
    pub fn fit_console(&mut self) {
        let Some(client) = self.find(self.console.window).map(Window::client) else { return };
        self.console.terminals.iter_mut().for_each(|terminal| terminal.resize((client.width(), client.height())));
        self.console.scroll = self.strip(self.console_frame().width()).revealed();
    }
    pub fn show_tab(&mut self, at: usize) {
        self.console.at = at;
        let Some(terminal) = self.console.front() else { return };
        terminal.redraw();
        input::set_front(&terminal.tab);
        self.console.scroll = self.strip(self.console_frame().width()).revealed();
        self.name_console();
        self.look();
    }
    /// `typed` steht schon in der Zeile.
    pub fn new_tab(&mut self, admin: bool, typed: &str) {
        let Some(window) = self.find(self.console.window).filter(|_| self.console.terminals.len() < MOST) else { return };
        let (client, tab) = (window.client(), Tab::new(admin));
        tab.type_text(typed);
        tab.open();
        let mut new = NEW.lock();
        new.retain(|tab| !tab.is_closed());
        new.push(tab.clone());
        drop(new);
        self.console.terminals.push(Terminal::new((client.width(), client.height()), tab));
        self.show_tab(self.console.terminals.len() - 1);
    }
    /// Öffnet die Konsole und führt dort `line` aus, leer nichts.
    pub fn run_line(&mut self, admin: bool, line: &str) {
        let line = if line.is_empty() { String::new() } else { alloc::format!("{line}\n") };
        let unused = self.console.terminals.len() == 1 && self.console.front().is_some_and(|terminal| terminal.tab.shell() == 0);
        if admin || !unused && !line.is_empty() {
            self.new_tab(admin, &line);
        } else if let Some(terminal) = self.console.front() {
            terminal.tab.type_text(&line);
        }
        self.show_console();
    }
    /// Zeigt in einem Tab, was das System gemeldet hat.
    pub fn show_log(&mut self) {
        let unused = self.console.terminals.len() == 1 && self.console.front().is_some_and(|terminal| terminal.tab.shell() == 0);
        let before = self.console.terminals.len();
        if !unused {
            self.new_tab(false, "");
        }
        if unused || self.console.terminals.len() > before {
            let log = core::mem::take(&mut self.console.log);
            if let Some(terminal) = self.console.front() {
                terminal.write(&log);
            }
            self.console.log = log;
        }
        self.show_console();
    }
    /// Neuer Tab in diesem Ordner. Ist die Konsole noch unberührt, reicht der, den es schon gibt.
    fn open_in(&mut self, folder: String, agent: u32) -> bool {
        let unused = self.console.terminals.len() == 1 && self.console.front().is_some_and(|terminal| terminal.tab.shell() == 0);
        if !unused {
            let before = self.console.terminals.len();
            self.new_tab(false, "");
            if self.console.terminals.len() == before {
                return false;
            }
        }
        // Bedient wird er erst, wenn der Schreibtisch nicht mehr gesperrt ist.
        if let Some(terminal) = self.console.front() {
            *terminal.tab.folder.lock() = folder;
            terminal.tab.agent.store(agent, Relaxed);
            if agent != 0 {
                terminal.tab.open();
            }
        }
        self.show_console();
        true
    }
    /// Beendet, was darin läuft. Der letzte Tab bleibt, mit ihm geht nur das Fenster zu.
    pub fn close_tab(&mut self, at: usize) {
        if at >= self.console.terminals.len() {
            return;
        }
        if self.console.terminals.len() == 1 {
            return self.close(self.console.window);
        }
        self.console.terminals.remove(at).tab.close();
        let front = self.console.at;
        self.show_tab(if front > at { front - 1 } else { front.min(self.console.terminals.len() - 1) });
    }
    pub fn scroll_tabs(&mut self, by: i32) {
        self.scroll_to(self.console.scroll + by * 60);
    }
    fn scroll_to(&mut self, to: i32) {
        self.console.scroll = to;
        self.console.scroll = self.strip(self.console_frame().width()).scroll;
        self.damage_title(self.console.window);
        self.look();
    }

    pub fn press_strip(&mut self, strip: Strip) {
        if let Strip::Tab(at) = strip {
            self.show_tab(at);
        }
        self.drag = Some(Drag::Strip(strip, self.pointer.0, false));
        self.damage_title(self.console.window);
    }
    pub fn drag_strip(&mut self, strip: Strip, from: i32, moves: bool) {
        let x = self.pointer.0;
        if !matches!(strip, Strip::Tab(_)) || !moves && (x - from).abs() < SURE {
            return;
        }
        self.drag = Some(Drag::Strip(strip, from, true));
        let frame = self.console_frame();
        let to = self.strip(frame.width()).slot(x - frame.left);
        if to != self.console.at && to < self.console.terminals.len() {
            let terminal = self.console.terminals.remove(self.console.at);
            self.console.terminals.insert(to, terminal);
            self.console.at = to;
            self.damage_title(self.console.window);
        }
    }
    pub fn release_strip(&mut self, strip: Strip) {
        if self.under != Hit::Window(self.console.window, Part::Strip(strip)) {
            return;
        }
        let frame = self.console_frame();
        let place = self.strip(frame.width());
        match strip {
            Strip::Close(at) => self.close_tab(at),
            Strip::New => self.new_tab(false, ""),
            Strip::Menu => self.tab_menu(place.menu().moved(frame.left, frame.top)),
            Strip::Back | Strip::Forward => self.scroll_to(place.page(strip == Strip::Forward)),
            Strip::Tab(_) | Strip::Button(_) => {}
        }
    }
    /// Tasten für die Tabs selbst, dieselben wie beim Windows Terminal. `true`, wenn es eine war.
    pub fn tab_key(&mut self, key: &Key, keyboard: &Keyboard, repeated: bool) -> bool {
        let (Some(act), count) = (self.shortcut_of(key, keyboard), self.console.terminals.len()) else { return false };
        let turns = matches!(act, Act::NextTab | Act::LastTab);
        // Mit nur einem Tab gehört Strg+Tab dem Programm darin.
        if !(turns && count > 1 || matches!(act, Act::NewTab | Act::CloseTab)) {
            return false;
        }
        if key.down && (!repeated || turns) {
            match act {
                Act::NewTab => self.new_tab(false, ""),
                Act::CloseTab => self.close_tab(self.console.at),
                Act::NextTab => self.show_tab((self.console.at + 1) % count),
                Act::LastTab => self.show_tab((self.console.at + count - 1) % count),
                _ => {}
            }
        }
        true
    }

    pub fn tabs_into(&self, canvas: &mut Canvas, cache: &mut TextCache, window: &Window, active: bool) {
        let frame = window.frame;
        let hot = match self.under {
            Hit::Window(id, Part::Button(button)) if id == window.id => Some(Strip::Button(button)),
            Hit::Window(id, Part::Strip(strip)) if id == window.id => Some(strip),
            _ => None,
        };
        let pressed = match self.drag {
            Some(Drag::Press(id, button)) if id == window.id => Some(Strip::Button(button)),
            Some(Drag::Strip(strip, ..)) => Some(strip),
            _ => None,
        };
        // Solange etwas anderes gedrückt ist, leuchtet nichts auf.
        let hot = hot.filter(|_| self.drag.is_none() || pressed == hot);
        let (front, ink) = (scheme::color(scheme::BACK), scheme::color(scheme::INK));
        let colors = tabs::Colors { front, text: [ink, grafik::mix(front, ink, 175)], ..tabs::DARK };
        let state = tabs::State { colors, active, maximized: window.has(MAXIMIZED), hot, pressed: pressed.is_some() };
        let titles: Vec<String> = self.console.terminals.iter().map(|terminal| notice::plain(&label(terminal))).collect();
        let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
        let bar = Rect { bottom: frame.top + TAB_BAR, ..frame };
        tabs::draw(&mut canvas.part(&bar), cache, &self.strip(frame.width()), &state, &titles, &mut |canvas, _, x, y| {
            canvas.rounded(&Rect::sized(x, y, 18, 18), 4, TERMINAL);
            sign(canvas, ICON, x, y, 18, TERMINAL_INK);
        });
        if window.has(MAXIMIZED) {
            return;
        }
        for edge in [Rect { right: frame.left + 1, ..frame }, Rect { left: frame.right - 1, ..frame }, Rect { bottom: frame.top + 1, ..frame }, Rect { top: frame.bottom - 1, ..frame }] {
            canvas.fill(&edge, EDGE);
        }
    }
}

/// Drückt Strg und diese Taste, mit oder ohne Umschalttaste.
#[cfg(feature = "selftest")]
pub fn press_tab_key(code: u8, shift: bool) {
    let mut keyboard = Keyboard::control();
    keyboard.shift[0] = shift;
    assert!(with(|desktop| desktop.tab_key(&Key { code, scan: 0, extended: false, down: true, c: None, dead: None }, &keyboard, false)) == Some(true));
}
#[cfg(feature = "selftest")]
pub fn open_admin_tab() {
    with(|desktop| desktop.new_tab(true, ""));
}
/// Siehe `NyuOpenConsole`.
pub fn open_console(process: u32, folder: String) -> Result<(), Status> {
    if !is_active(process) && !crate::shell::draws_desktop(process) {
        return Err(Status::ACCESS_DENIED);
    }
    if with(|desktop| desktop.open_in(folder, 0)).ok_or(Status::NOT_SUPPORTED)? { Ok(()) } else { Err(Status::INSUFFICIENT_RESOURCES) }
}
/// Der Kernel öffnet einen Tab, in dem dieser KI-Agent läuft. `name` steht darauf, bis das Programm selbst einen Titel setzt.
pub fn open_agent(agent: u32, name: String) -> Result<(), Status> {
    let opened = with(|desktop| {
        let opened = desktop.open_in(String::new(), agent);
        if let Some(terminal) = desktop.console.front().filter(|_| opened) {
            terminal.title = name;
        }
        opened
    });
    if opened.ok_or(Status::NOT_SUPPORTED)? { Ok(()) } else { Err(Status::INSUFFICIENT_RESOURCES) }
}
/// Fängt an, neue Tabs zu bedienen, sobald das System so weit ist.
pub fn serve_new() {
    if !input::is_serving() {
        return;
    }
    let new = core::mem::take(&mut *NEW.lock());
    for tab in new {
        if !input::start(&tab) {
            close_tab(tab.number);
        }
    }
}
/// Schließt ihn wie ein Klick auf sein Kreuz.
pub fn close_tab(tab: u32) {
    with(|desktop| if let Some(at) = desktop.console.terminals.iter().position(|terminal| terminal.tab.number == tab) {
        desktop.close_tab(at);
    });
}
pub fn name_tab(tab: u32, title: String) {
    with(|desktop| if let Some(terminal) = desktop.console.of(Some(tab)) {
        terminal.title = title;
        desktop.name_console();
    });
}
/// Jemand anderes sitzt jetzt hier. Alles in der Konsole endet, und der Nächste bekommt einen leeren Tab.
pub fn empty_console() {
    with(|desktop| {
        while desktop.console.terminals.len() > 1 {
            desktop.close_tab(usize::from(desktop.console.at == 0));
        }
        if let Some(terminal) = desktop.console.front() {
            (terminal.title, terminal.name) = Default::default();
        }
        desktop.name_console();
    });
    input::front().empty();
}
