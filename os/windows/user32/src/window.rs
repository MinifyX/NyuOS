// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster anlegen, verschieben, zeigen und zerstören
use crate::{class::Name, embedded::{self, home}, message::*, position::*, *};
use nt::{window as kernel, Text};

pub const MAX_EXTRA: usize = 4096;

pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_MINIMIZE: u32 = 0x2000_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_DISABLED: u32 = 0x0800_0000;
pub const WS_MAXIMIZE: u32 = 0x0100_0000;
pub const WS_CAPTION: u32 = 0x00c0_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_BORDER: u32 = 0x0080_0000;
pub const WS_VSCROLL: u32 = 0x0020_0000;
pub const WS_HSCROLL: u32 = 0x0010_0000;
pub const WS_EX_CLIENTEDGE: u32 = 0x200;
pub const WS_EX_LAYERED: u32 = 0x8_0000;
const CS_SAVEBITS: u32 = 0x800;
/// Das Fenster hat kein eigenes Bild, bei Windows zeichnet dann DirectComposition.
pub const WS_EX_NOREDIRECTIONBITMAP: u32 = 0x20_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
/// Äußere Fenster haben es bei Windows immer.
const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_TABSTOP: u32 = 0x0001_0000;
pub const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
const DEFAULT: i32 = i32::MIN;
/// Als Elternfenster: nur für Nachrichten, nie sichtbar
pub const MESSAGE_ONLY: u64 = -3i64 as u64;

pub struct Window {
    /// Größe und Stelle hat es noch nicht erfahren, das kommt erst beim ersten Anzeigen.
    needs_size: bool,
    /// Nummer im Kernel, 0 bei Kindfenstern
    pub kernel: u32,
    /// Bei Kindfenstern das umgebende Fenster, sonst der Besitzer
    pub parent: u64,
    pub thread: u32,
    pub class: Arc<Class>,
    pub proc: Proc,
    pub ansi: bool,
    pub style: u32,
    pub ex_style: u32,
    /// Dateien, die der Benutzer herüberzieht, bekommt `ole32`.
    pub takes_files: bool,
    /// Durchsichtige Farbe, Deckkraft und welches davon gilt, wie in `SetLayeredWindowAttributes`
    pub layer: Option<(u32, u8, u32)>,
    /// Stattdessen legt das Programm fertige Bilder vor (`UpdateLayeredWindow`), WM_PAINT zeigt dann nichts.
    pub picture: Option<layered::Picture>,
    /// Ganz aus Glas (`DwmExtendFrameIntoClientArea`): Was WM_PAINT zeichnet, bringt je Punkt seine Deckkraft mit.
    pub glass: bool,
    /// Zeichnet das Programm Titelleiste und Rand selbst? `None`: Es gibt nie welche.
    pub bare: Option<u32>,
    /// Selbst gezeichneter Knopf, auf dem die Maustaste gedrückt wurde
    pub pressed: i64,
    /// Bei Kindfenstern im Inhalt des Elternfensters, sonst mit Rahmen auf dem Bildschirm
    pub frame: Rect,
    /// Lage, wenn es weder klein noch vergrößert ist
    pub normal: Rect,
    /// Inhalt, im selben Bezug wie `frame`
    pub client: Rect,
    /// Was der Kernel dem Programm lässt, mit Menüleiste und Bildlaufleisten, nur bei äußeren Fenstern
    pub surface: Rect,
    /// Hat einen Rahmen von uns, und er muss neu gezeichnet werden.
    pub framed: bool,
    pub frame_dirty: bool,
    pub bars: [frame::Bar; 2],
    /// Leisten, die eine Liste zeigen darf, sobald sie nötig sind
    pub bars_wanted: [bool; 2],
    /// Teil des Rahmens unter der Maus
    pub hot: i64,
    pub menu: u64,
    pub system_menu: u64,
    /// Kleines und großes Symbol
    pub icons: [u64; 2],
    /// Mit `SetProp` angehängte Werte
    pub properties: Vec<(class::Name, u64)>,
    pub list: Option<alloc::boxed::Box<list::List>>,
    pub combo: Option<alloc::boxed::Box<combo::Combo>>,
    pub dialog: Option<dialog::Dialog>,
    /// Text und Auswahl eines Eingabefelds vor der letzten Änderung
    pub undo: Option<(Vec<u16>, usize, usize)>,
    /// Was ein leeres Eingabefeld blass zeigt, und ob auch noch mit dem Fokus
    pub cue: (Vec<u16>, bool),
    /// Mit `SetWindowRgn` zugeschnitten: nur diese Teile gehören dazu, von der Ecke des Rahmens aus.
    pub shape: Option<Vec<Rect>>,
    pub text: Vec<u16>,
    /// Nummer eines Steuerelements
    pub number: u64,
    pub user: i64,
    pub extra: Vec<u8>,
    pub instance: u64,
    /// Von vorn nach hinten, in dieser Reihenfolge wandert auch der Fokus.
    pub children: Vec<u64>,
    pub told: position::Told,
    /// Bei einem äußeren Fenster, das in ein anderes eingehängt ist: das Elternfenster, sonst 0, und dessen Ecke auf dem Bildschirm
    pub home: u64,
    pub corner: (i32, i32),
    /// Welche Darstellungsgröße der Thread kannte, als es entstand
    pub aware: i64,
    /// So fein zeichnet der Bildschirm, auf dem es liegt, in Prozent.
    pub percent: i32,
    /// Größe des Bilds und seine Prozent
    pub painted: (Rect, i32),
    /// Bild des Inhalts, nur bei äußeren Fenstern
    pub bitmap: u64,
    /// Muss neu gezeichnet werden
    pub update: Rect,
    /// DC, in den es statt auf den Bildschirm zeichnen soll
    pub printing: u64,
    pub erase: bool,
    /// Schon gezeichnet, aber noch nicht auf dem Bildschirm, nur bei äußeren Fenstern. In echten Punkten
    pub dirty: Rect,
    /// Will wissen, wann die Maus es verlässt.
    pub track: bool,
    /// Hatte zuletzt den Fokus, solange das äußere Fenster nicht aktiv ist
    pub focus: u64,
    pub data: Data,
}
/// Zustand der eingebauten Steuerelemente
#[derive(Clone, Copy, Default)]
pub struct Data {
    pub font: u64,
    pub checked: u64,
    /// Seit wann sich der Haken schreibt. 0: Er steht schon da.
    pub since: u64,
    /// Der Benutzer klickt gerade und will Bewegungen sehen.
    pub writes: bool,
    pub pressed: bool,
    pub hover: bool,
    /// Eingabefeld: Schreibstelle und anderes Ende der Auswahl
    pub caret: usize,
    pub anchor: usize,
    pub scroll: (i32, i32),
    pub limit: usize,
    pub modified: bool,
    /// Zuletzt wurde getippt, alles davon macht ein Schritt rückgängig.
    pub typing: bool,
    /// Auswahlfeld, zu dem das Eingabefeld gehört
    pub combo: u64,
    /// Symbol oder Bild eines Texts oder Knopfs
    pub image: u64,
    /// Schildchen am Knopf: Danach fragt das System nach Administratorrechten.
    pub shield: bool,
}
impl Window {
    pub fn has(&self, style: u32) -> bool {
        self.style & style == style
    }
    pub fn is_child(&self) -> bool {
        self.kernel == 0
    }
    /// Woran der Kernel erkennt, was durchscheint: Glas und zugeschnittene Fenster haben je Punkt eine eigene Deckkraft.
    pub fn depth(&self) -> u32 {
        if self.glass || self.shape.is_some() { kernel::PER_PIXEL } else { kernel::NO_KEY }
    }
    /// Liegt eine Stelle auf dem Fenster? Gezählt wie `frame`.
    pub fn covers(&self, x: i32, y: i32) -> bool {
        self.frame.contains(x, y) && self.shape.as_ref().is_none_or(|shape| shape.iter().any(|r| r.contains(x - self.frame.left, y - self.frame.top)))
    }
    pub fn size(&self) -> Rect {
        Rect::new(0, 0, self.client.width(), self.client.height())
    }
}

/// Merkmale für den Kernel. `owned`: Es gehört einem anderen Fenster. Nur so eines darf über allen liegen, sonst ist es ein gewöhnliches ohne Rahmen.
/// WS_EX_WINDOWEDGE belongs to the system: windows with a frame have it, others do not, whatever the program says.
fn with_edge(style: u32, ex_style: u32) -> u32 {
    const MODAL_FRAME: u32 = 1;
    const EDGE: u32 = 0x100;
    const STATIC_EDGE: u32 = 0x2_0000;
    const FRAMES: u32 = 0x40_0000 | 0x4_0000; // WS_DLGFRAME, WS_THICKFRAME
    let has = ex_style & MODAL_FRAME != 0 || ex_style & STATIC_EDGE == 0 && style & FRAMES != 0;
    if has { ex_style | EDGE } else { ex_style & !EDGE }
}
fn frame_style(style: u32, ex_style: u32, brief: bool, owned: bool) -> u32 {
    let mut frame = 0;
    if owned && (brief || ex_style & WS_EX_NOACTIVATE != 0) && style & WS_POPUP != 0 && style & WS_CAPTION == 0 {
        return kernel::POPUP;
    }
    // Ohne WS_POPUP und WS_CHILD gibt es immer eine Titelleiste.
    if style & WS_CAPTION == WS_CAPTION || style & (WS_POPUP | WS_CHILD) == 0 {
        frame |= kernel::CAPTION;
        for (from, to) in [(WS_SYSMENU, kernel::CLOSABLE), (WS_MINIMIZEBOX, kernel::MINIMIZABLE),
            (WS_MAXIMIZEBOX, kernel::MAXIMIZABLE)] {
            // Alle Knöpfe hängen am Systemmenü.
            if style & from != 0 && style & WS_SYSMENU != 0 {
                frame |= to;
            }
        }
        if style & WS_THICKFRAME != 0 {
            frame |= kernel::RESIZABLE;
        }
    }
    if style & WS_DISABLED != 0 {
        frame |= kernel::DISABLED;
    }
    frame
}

/// Bekommt es nie die Tastatur? Nach vorn kommt dann höchstens sein Besitzer.
fn is_popup(window: &Window) -> bool {
    !window.is_child() && frame_style(window.style, window.ex_style, window.class.style & CS_SAVEBITS != 0, window.parent != 0) == kernel::POPUP
}
/// Ein Klick auf ein Fenster, das nicht vorn ist: Holt es nach vorn und liefert, ob der Klick auch ankommt. `target` ist das innerste
/// Fenster unter der Maus. Das Programm darf beides ablehnen, damit etwa ein Aufklappfenster dem Fenster darunter nicht die Tastatur nimmt.
pub unsafe fn click_activates(root: u64, target: u64, hit: i64, message: u32) -> bool {
    let front = GetForegroundWindow();
    let (owner, hosted) = match state().windows.get(&root) {
        Some(window) if is_popup(window) => (window.parent, 0),
        Some(window) if window.home != 0 => (root, window.kernel),
        _ => (root, 0),
    };
    if root == front || hosted != 0 && home(root).is_some_and(|home| home.root == front) {
        return true;
    }
    let answer = message::send(target, WM_MOUSEACTIVATE, root, hit & 0xffff | i64::from(message) << 16);
    let wanted = !matches!(answer, 3 | 4); // MA_NOACTIVATE, auch mit AndEat
    if wanted && owner != front && state().windows.contains_key(&root) {
        if hosted != 0 {
            // Nach vorn kommt sein Gastgeber.
            NtUserSetWindowPos(hosted, &[0; 4], kernel::SET_ACTIVE);
        } else {
            SetForegroundWindow(root);
        }
        message::activations();
    }
    !matches!(answer, 2 | 4)
}

impl State {
    /// Äußeres Fenster und die Ecke von `window` in dessen Bild
    pub fn root(&self, window: u64) -> Option<(u64, (i32, i32))> {
        let (mut handle, mut corner) = (window, (0, 0));
        loop {
            let window = self.windows.get(&handle)?;
            if !window.is_child() {
                let shift = (window.client.left - window.surface.left, window.client.top - window.surface.top);
                return Some((handle, (corner.0 + shift.0, corner.1 + shift.1)));
            }
            corner = (corner.0 + window.client.left, corner.1 + window.client.top);
            handle = window.parent;
        }
    }
    /// Ecke des Inhalts auf dem Bildschirm
    pub fn on_screen(&self, window: u64) -> Option<(i32, i32)> {
        let (root, corner) = self.root(window)?;
        let client = self.windows[&root].surface;
        Some((client.left + corner.0, client.top + corner.1))
    }
    pub fn is_visible(&self, mut handle: u64) -> bool {
        while let Some(window) = self.windows.get(&handle) {
            if !window.has(WS_VISIBLE) {
                return false;
            }
            if !window.is_child() {
                return true;
            }
            handle = window.parent;
        }
        false
    }
    /// Alle eigenen Fenster gleich darunter
    fn below(&self, handle: u64) -> Vec<u64> {
        self.windows.get(&handle).into_iter().flat_map(|window| window.children.iter().copied()).chain(self.lodgers(handle)).collect()
    }
    /// Ist `inner` dasselbe Fenster oder liegt es darin?
    pub fn contains(&self, outer: u64, mut inner: u64) -> bool {
        while inner != outer {
            match self.windows.get(&inner) {
                Some(window) if window.is_child() => inner = window.parent,
                _ => return false,
            }
        }
        true
    }
    /// Fragt den Kernel nach Lage und Zustand eines äußeren Fensters.
    pub fn refresh(&mut self, handle: u64) {
        let Some(window) = self.windows.get_mut(&handle) else { return };
        let mut info = [0u32; 12];
        if unsafe { NtUserGetWindowInfo(window.kernel, &mut info) } != Status::SUCCESS {
            return;
        }
        let side = |i: usize| info[i] as i32;
        window.percent = side(11);
        (window.home, window.corner) = home(handle).map_or((0, (0, 0)), |home| (home.parent, home.corner));
        window.frame = Rect::new(side(0), side(1), side(2), side(3));
        let client = Rect::new(side(4), side(5), side(6), side(7));
        let surface = Rect { right: client.right.max(client.left), bottom: client.bottom.max(client.top), ..client };
        let changed = core::mem::replace(&mut window.surface, surface) != surface;
        let set = |flag: u32, style: u32| if info[8] & flag != 0 { style } else { 0 };
        window.style = window.style & !(WS_VISIBLE | WS_MINIMIZE | WS_MAXIMIZE) | set(kernel::VISIBLE, WS_VISIBLE)
            | set(kernel::MINIMIZED, WS_MINIMIZE) | set(kernel::MAXIMIZED, WS_MAXIMIZE);
        if window.style & (WS_MINIMIZE | WS_MAXIMIZE) == 0 {
            window.normal = window.frame;
        }
        if changed {
            self.arrange(handle);
        }
    }
}

/// CREATESTRUCT für beide Zeichenarten
#[repr(C)]
pub struct Create<T> {
    pub parameter: nt::Word,
    instance: nt::Word,
    menu: nt::Word,
    parent: nt::Word,
    /// Höhe, Breite, y, x
    place: [i32; 4],
    style: i32,
    pub name: *const T,
    pub class: *const T,
    ex_style: u32,
}
impl<T> Create<T> {
    pub fn with<U>(&self, name: *const U, class: *const U) -> Create<U> {
        Create { parameter: self.parameter, instance: self.instance, menu: self.menu, parent: self.parent,
            place: self.place, style: self.style, name, class, ex_style: self.ex_style }
    }
}

/// Handle des Schreibtischs. So niedrig ist kein anderes.
pub const DESKTOP: u64 = 4;

pub struct New {
    pub ex_style: u32,
    pub class: Name,
    pub text: Vec<u16>,
    pub style: u32,
    pub place: [i32; 4],
    pub parent: u64,
    pub menu: u64,
    pub instance: u64,
    pub parameter: u64,
}

pub unsafe fn create(new: New) -> u64 {
    let New { ex_style, class, text, style, place, parent, menu, instance, parameter } = new;
    let Some(class) = class::known(&class) else { return fail(ERROR_NO_CLASS) as u64 };
    let class_menu = if menu == 0 && style & (WS_CHILD | WS_POPUP) != WS_CHILD { menu::load(class.instance, &class.menu) } else { 0 };
    let (handle, class) = {
        let mut state = state();
        let message_only = parent == MESSAGE_ONLY;
        let child = style & (WS_CHILD | WS_POPUP) == WS_CHILD;
        // Der Schreibtisch als Besitzer heißt: keiner. Chrome gibt ihn immer an.
        let mut owner = if message_only || !child && parent == DESKTOP { 0 } else { parent };
        if child && owner == 0 {
            return fail(ERROR_NO_PARENT) as u64;
        }
        if owner != 0 && !state.windows.contains_key(&owner) {
            return fail(ERROR_INVALID_WINDOW) as u64;
        }
        if owner != 0 && !child {
            owner = state.root(owner).map_or(0, |(root, _)| root);
        }
        // Ohne gemeinsames Bild mit dem Elternfenster führt der Kernel es als eigenes. Browser geben so eines an einen anderen Prozess weiter.
        let apart = child && ex_style & WS_EX_NOREDIRECTIONBITMAP != 0;
        let place = if apart { place.map(|value| if value == DEFAULT { 0 } else { value }) } else { place };
        let [x, y, width, height] = place;
        let mut window = Window { needs_size: style & (WS_CHILD | WS_POPUP) == 0, kernel: 0, parent: if apart { 0 } else { owner }, thread: thread(), proc: class.proc, ansi: class.ansi,
            class: class.clone(), style: style & !(WS_VISIBLE | WS_MINIMIZE | WS_MAXIMIZE), ex_style, takes_files: false, layer: None, picture: None, glass: false, bare: None, pressed: 0,
            frame: Rect::default(), normal: Rect::default(), client: Rect::default(), text, number: menu, user: 0,
            extra: alloc::vec![0; class.extra], instance, children: Vec::new(), told: Told::default(), home: 0, corner: (0, 0), aware: system::GetThreadDpiAwarenessContext(), percent: 100, painted: (Rect::default(), 0), bitmap: 0,
            surface: Rect::default(), framed: false, frame_dirty: false, bars: [frame::Bar::NEW; 2],
            bars_wanted: [false; 2], undo: None, cue: (Vec::new(), false), shape: None, dialog: None, hot: 0, menu: 0,
            system_menu: 0, icons: [0; 2], properties: Vec::new(), list: None, combo: None, update: Rect::default(),
            erase: false, printing: 0, dirty: Rect::default(), track: false, focus: 0, data: Data { limit: 30_000, ..Data::default() } };
        let handle;
        if child && !apart || message_only {
            let or_zero = |value: i32| if value == DEFAULT { 0 } else { value.clamp(-32000, 32000) };
            window.frame = Rect::sized(or_zero(x), or_zero(y), or_zero(width).max(0), or_zero(height).max(0));
            if message_only {
                // Der Kernel kennt es nur, damit andere Prozesse desselben Programms es finden und ihm etwas schicken können.
                let mut id = 0;
                let title = Text::new(&window.text[..window.text.len().min(250)]);
                if done(NtUserCreateWindowEx(&mut id, 0, &title, &[0; 4], 0, class.number() & !1)) == 0 {
                    return 0;
                }
                handle = u64::from(id) << 4;
            } else {
                if state.next_child == 0 {
                    // Jeder Prozess zählt woanders los. So verwechselt niemand das Elternfenster eines eingehängten mit einem eigenen.
                    state.next_child = (base::thread_block(nt::offset::TEB_PROCESS_ID) as u32 & 0xfff) << 15;
                }
                state.next_child += 1;
                handle = u64::from(state.next_child) << 4 | 8;
            }
            if let Some(parent) = state.windows.get_mut(&owner).filter(|_| child) {
                parent.children.push(handle);
            }
        } else {
            let above = if apart { 0 } else { state.windows.get(&owner).map_or(0, |window| window.kernel) };
            let title = Text::new(&window.text[..window.text.len().min(250)]);
            let mut frame = [x, y, width, height].map(|v| if v == DEFAULT { kernel::AUTOMATIC } else { v.max(-32000) });
            if x == DEFAULT {
                frame[1] = kernel::AUTOMATIC; // steht in der Doku: Dann zählt y nicht.
            }
            // Ohne WS_POPUP gehört immer eine Titelleiste dazu, auch wenn das Programm keine nennt.
            if style & WS_POPUP == 0 && !apart {
                window.style |= WS_CAPTION;
            }
            if !apart {
                window.style |= WS_CLIPSIBLINGS;
            }
            // Für kurze Zeit gedachte Fenster wie Hinweise bekommen nie die Tastatur.
            let brief = class.style & CS_SAVEBITS != 0;
            let mut id = 0;
            let kind = frame_style(style, ex_style, brief, above != 0);
            window.bare = (kind & kernel::CAPTION != 0).then_some(kernel::SET_FRAMED);
            if done(NtUserCreateWindowEx(&mut id, above, &title, &frame, kind, class.number())) == 0 {
                return 0;
            }
            handle = u64::from(id) << 4;
            window.kernel = id;
            // Bei äußeren Fenstern ist es ein Menü, sonst eine Nummer.
            window.menu = if apart { 0 } else if menu != 0 { menu } else { class_menu };
            if !apart {
                window.number = 0;
            }
        }
        window.ex_style = with_edge(window.style, window.ex_style);
        state.windows.insert(handle, window);
        if apart {
            let status = state.lodge(handle, owner);
            if status != Status::SUCCESS {
                state.windows.remove(&handle);
                NtUserDestroyWindow((handle >> 4) as u32);
                return done(status) as u64;
            }
        }
        state.arrange(handle);
        state.refresh_and_resize(handle);
        (handle, class)
    };
    image::show_icon(handle);
    marks::created(handle);
    if ex_style & 0x10 != 0 {
        files::changed(handle);
    }
    let place = || state().windows.get(&handle).map(|window| (window.frame, window.client));
    let Some((frame, _)) = place() else { return 0 };
    let name = zero(state().windows.get(&handle).map_or(Vec::new(), |window| window.text.clone()));
    let class_name = zero(class.name.clone());
    let create = Create { parameter: parameter as nt::Word, instance: instance as nt::Word, menu: menu as nt::Word, parent: parent as nt::Word,
        place: [frame.height(), frame.width(), frame.top, frame.left], style: style as i32, name: name.as_ptr(),
        class: class_name.as_ptr(), ex_style };
    let at = &raw const create as i64;
    let made = send(handle, WM_NCCREATE, 0, at) != 0 && {
        if frame::ask(handle, true) {
            state().refresh_and_resize(handle);
        }
        send(handle, WM_CREATE, 0, at) != -1
    };
    if !made {
        destroy(handle);
        return 0;
    }
    let Some((_, client)) = place() else { return 0 };
    if let Some(window) = state().windows.get_mut(&handle) {
        window.knows();
    }
    if style & (WS_CHILD | WS_POPUP) != 0 {
        send(handle, WM_SIZE, 0, pack(client.width(), client.height()));
        send(handle, WM_MOVE, 0, pack(client.left, client.top));
    }
    if style & WS_VISIBLE != 0 {
        let command = if style & WS_MAXIMIZE != 0 { 3 } else if style & WS_MINIMIZE != 0 { 2 } else { 5 };
        ShowWindow(handle, command);
    }
    if state().windows.contains_key(&handle) { handle } else { 0 }
}

impl State {
    /// Fragt den Kernel und passt das Bild an.
    pub fn refresh_and_resize(&mut self, handle: u64) {
        self.refresh(handle);
        let Some(window) = self.windows.get_mut(&handle).filter(|window| !window.is_child()) else { return };
        // Wer selbst für seinen Inhalt sorgt, braucht hier kein Bild.
        let size = if window.ex_style & WS_EX_NOREDIRECTIONBITMAP != 0 { Rect::new(0, 0, 1, 1) } else { Rect::new(0, 0, window.surface.width(), window.surface.height()) };
        let old = core::mem::replace(&mut window.painted, (size, window.percent));
        if window.bitmap == 0 {
            window.bitmap = unsafe { gdi::NyuCreateWindowBitmap(size.right, size.bottom, window.percent) };
        } else if window.painted != old {
            unsafe { gdi::NyuResizeWindowBitmap(window.bitmap, size.right, size.bottom, window.percent) };
        }
    }
}

/// Nummer aus den Ressourcen als Text, so finden sie auch Bilder und Symbole wieder.
pub fn number_text(number: u64) -> Vec<u16> {
    if number == 0 { Vec::new() } else { encode(&alloc::format!("#{number}")) }
}
#[bridge::export]
pub unsafe extern "system" fn CreateWindowExW(ex_style: u32, class: *const u16, text: *const u16, style: u32, x: i32,
    y: i32, width: i32, height: i32, parent: u64, menu: u64, instance: u64, parameter: u64) -> u64 {
    // Ein Text kann auch eine Nummer aus den Ressourcen sein.
    let text = if (text as u64) < 0x10000 { number_text(text as u64) } else { slice(text).to_vec() };
    create(New { ex_style, class: Name::wide(class), text, style, place: [x, y, width, height], parent, menu, instance,
        parameter })
}
#[bridge::export]
pub unsafe extern "system" fn CreateWindowExA(ex_style: u32, class: *const u8, text: *const u8, style: u32, x: i32,
    y: i32, width: i32, height: i32, parent: u64, menu: u64, instance: u64, parameter: u64) -> u64 {
    let text = if (text as u64) < 0x10000 { number_text(text as u64) } else { wide(text) };
    create(New { ex_style, class: Name::ansi(class), text, style, place: [x, y, width, height], parent, menu, instance,
        parameter })
}

pub unsafe fn destroy(handle: u64) {
    // Fenster, die diesem gehören, gehen mit.
    let owned: Vec<u64> = state().windows.iter().filter(|(_, window)| !window.is_child() && window.parent == handle)
        .map(|(&handle, _)| handle).collect();
    owned.into_iter().for_each(|window| destroy(window));
    announce(handle);
    remove(handle);
}
unsafe fn announce(handle: u64) {
    send(handle, WM_DESTROY, 0, 0);
    let children = state().below(handle);
    children.into_iter().for_each(|child| announce(child));
}
unsafe fn remove(handle: u64) {
    let children = state().below(handle);
    children.into_iter().for_each(|child| remove(child));
    send(handle, WM_NCDESTROY, 0, 0);
    let mut state = state();
    state.dismiss(handle);
    let Some(window) = state.windows.remove(&handle) else { return };
    if let Some(parent) = state.windows.get_mut(&window.parent) {
        parent.children.retain(|&child| child != handle);
        if window.is_child() && window.has(WS_VISIBLE) {
            parent.update = parent.update.join(&window.frame).meet(&parent.size());
            parent.erase = true;
        }
    }
    if state.capture == handle {
        state.capture = 0;
    }
    state.contexts.retain(|context| {
        if context.window == handle {
            gdi::DeleteDC(context.dc);
        }
        context.window != handle
    });
    state.threads.values_mut().for_each(|queue| queue.forget(handle));
    if window.kernel != 0 {
        NtUserDestroyWindow(window.kernel);
        gdi::DeleteObject(window.bitmap);
        state.destroy_menu(window.menu);
        state.destroy_menu(window.system_menu);
    } else if handle & 8 == 0 {
        NtUserDestroyWindow((handle >> 4) as u32); // nur für Nachrichten
    }
}
#[bridge::export]
pub unsafe extern "system" fn DestroyWindow(handle: u64) -> i32 {
    let owner = state().windows.get(&handle).map(|window| window.thread);
    match owner {
        None => return embedded::refuse(handle),
        Some(owner) if owner != thread() => return fail(ERROR_ACCESS_DENIED),
        _ => {}
    }
    destroy(handle);
    1
}

/// Ändert Lage und Größe eines Kindfensters und lässt neu zeichnen, was sich ändert.
fn place_child(handle: u64, frame: Rect) {
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return };
    let old = core::mem::replace(&mut window.frame, frame);
    state.arrange(handle);
    if old != frame && state.is_visible(handle) {
        let parent = state.windows[&handle].parent;
        state.invalidate(parent, &old, true);
        state.invalidate_tree(handle);
    }
}
/// Zeigt oder versteckt ein Kindfenster.
fn show_child(handle: u64, show: bool) {
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle).filter(|window| window.has(WS_VISIBLE) != show) else { return };
    window.style ^= WS_VISIBLE;
    let (parent, frame) = (window.parent, window.frame);
    if show {
        state.invalidate_tree(handle);
    } else {
        state.invalidate(parent, &frame, true);
    }
    state.guide();
}

#[bridge::export]
pub unsafe extern "system" fn SetWindowPos(handle: u64, after: u64, x: i32, y: i32, width: i32, height: i32,
    flags: u32) -> i32 {
    if outside(handle).is_some() {
        return embedded::set_position(handle, after, [x, y, width, height], flags);
    }
    if !state().windows.contains_key(&handle) {
        return fail(ERROR_INVALID_WINDOW);
    }
    // Das Programm darf alles noch ändern.
    let Some(Place { after, area: [x, y, width, height], flags, .. }) = before(handle, after, [x, y, width, height], flags) else { return 1 };
    let after = client::sign(after);
    let (child, id, old, style, dialog, hosted) = match state().windows.get(&handle) {
        Some(window) => (window.is_child(), window.kernel, window.frame, window.style, window.dialog.is_some() && window.parent != 0, window.home != 0),
        None => return 1,
    };
    let shown = style & WS_VISIBLE != 0;
    let (show, hide) = (flags & SWP_SHOWWINDOW != 0, flags & SWP_HIDEWINDOW != 0);
    // Gemeldet wird nur, was sich wirklich ändert.
    let told = flags & !(SWP_SHOWWINDOW | SWP_HIDEWINDOW) | if show && !shown { SWP_SHOWWINDOW } else { 0 } | if hide && shown { SWP_HIDEWINDOW } else { 0 };
    if child {
        let (left, top) = if flags & SWP_NOMOVE != 0 { (old.left, old.top) } else { (x, y) };
        let (width, height) = if flags & SWP_NOSIZE != 0 { (old.width(), old.height()) } else { (width, height) };
        let limit = |value: i32| value.clamp(-32000, 32000);
        place_child(handle, Rect::sized(limit(left), limit(top), limit(width).max(0), limit(height).max(0)));
        if flags & SWP_NOZORDER == 0 {
            let mut state = state();
            let parent = state.windows.get(&handle).map_or(0, |window| window.parent);
            if let Some(parent) = state.windows.get_mut(&parent) {
                parent.children.retain(|&other| other != handle);
                let at = match after {
                    1 => parent.children.len(),
                    _ => parent.children.iter().position(|&other| other == after).map_or(0, |at| at + 1),
                };
                parent.children.insert(at, handle);
            }
            state.invalidate_tree(handle);
        }
        if flags & SWP_FRAMECHANGED != 0 {
            frame::relayout(handle);
        }
        if show || hide {
            show_child(handle, show);
        }
        position::after(handle, after, told);
        return 1;
    }
    let (mut x, mut y) = (x, y);
    if dialog && flags & SWP_NOMOVE == 0 {
        // Programme rücken Dialoge selbst mittig über ihr Fenster. Unsere sind durch die größere Schrift breiter und
        // ragten dabei aus dem Bild. Wer ganz draußen landen soll, bleibt es.
        let size = if flags & SWP_NOSIZE != 0 { old } else { Rect::sized(0, 0, width, height) };
        let frame = Rect::sized(x, y, size.width(), size.height());
        let work = system::work_near(&frame);
        if frame.width() <= work.width() && frame.height() <= work.height() && !frame.meet(&work).is_empty() {
            (x, y) = (x.clamp(work.left, work.right - frame.width()), y.clamp(work.top, work.bottom - frame.height()));
        }
    }
    let mut change = 0;
    for (without, flag) in [(SWP_NOMOVE, kernel::SET_PLACE), (SWP_NOSIZE, kernel::SET_SIZE)] {
        change |= if flags & without == 0 { flag } else { 0 };
    }
    change |= if show { kernel::SET_SHOWN } else { 0 };
    change |= if hide { kernel::SET_HIDDEN } else { 0 };
    if flags & SWP_FRAMECHANGED != 0 {
        change |= if style & WS_DISABLED != 0 { kernel::SET_DISABLED } else { kernel::SET_ENABLED };
    }
    // Nach vorn holen, außer jemand will es ausdrücklich nicht oder dahinter
    if flags & (SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW) == 0 && after != 1 && !hosted {
        change |= kernel::SET_ACTIVE;
    }
    if flags & SWP_NOZORDER == 0 {
        marks::place(handle, after);
    }
    let result = done(NtUserSetWindowPos(id, &[x, y, width, height], change));
    if flags & SWP_FRAMECHANGED != 0 {
        frame::ask(handle, false);
    }
    settle(handle);
    if flags & SWP_FRAMECHANGED != 0 {
        frame::relayout(handle);
    }
    position::after(handle, after, told);
    if show && !shown {
        revealed(handle);
    }
    result
}
#[bridge::export]
pub unsafe extern "system" fn MoveWindow(handle: u64, x: i32, y: i32, width: i32, height: i32, _repaint: i32) -> i32 {
    SetWindowPos(handle, 0, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE)
}
#[bridge::export]
pub unsafe extern "system" fn ShowWindow(handle: u64, command: i32) -> i32 {
    if outside(handle).is_some() {
        return embedded::show(handle, command);
    }
    let (style, id, hosted) = match state().windows.get(&handle) {
        Some(window) => (window.style, window.kernel, window.home != 0),
        None => return fail(ERROR_INVALID_WINDOW),
    };
    let (shown, show) = (style & WS_VISIBLE != 0, command != 0);
    // Bei 8 sagt Windows es auch dann, wenn es schon zu sehen ist.
    let tells = shown != show || command == 8;
    if tells {
        send(handle, WM_SHOWWINDOW, show.into(), 0);
    }
    let turn = if show { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
    if id == 0 {
        let flags = SWP_NOSIZE | SWP_NOMOVE | BY_ITSELF | turn;
        if tells && before(handle, 0, [0; 4], flags).is_some() && shown != show {
            show_child(handle, show);
            position::after(handle, 0, flags);
        }
        return shown.into();
    }
    let change = match command {
        0 => kernel::SET_HIDDEN,
        1 | 9 | 10 => kernel::SET_RESTORED | kernel::SET_SHOWN | kernel::SET_ACTIVE,
        3 => kernel::SET_MAXIMIZED | kernel::SET_SHOWN | kernel::SET_ACTIVE,
        2 | 6 | 7 | 11 => kernel::SET_MINIMIZED,
        4 | 8 => kernel::SET_SHOWN,
        _ => kernel::SET_SHOWN | kernel::SET_ACTIVE,
    } & if hosted { !kernel::SET_ACTIVE } else { u32::MAX };
    let flags = if shown != show { turn } else { 0 } | match command {
        _ if hosted => BY_ITSELF,
        0 | 4 => BY_ITSELF,
        8 | 7 => SWP_NOACTIVATE,
        _ => 0,
    };
    let (large, small) = (style & WS_MAXIMIZE != 0, style & WS_MINIMIZE != 0);
    let turns = match command {
        3 => !large,
        2 | 6 | 7 | 11 => !small,
        1 | 9 | 10 => large || small,
        _ => false,
    };
    if turns {
        let area = state().windows.get(&handle).map_or([0; 4], |window| {
            let area = match command {
                3 => system::work_near(&window.frame),
                2 | 6 | 7 | 11 => Rect::sized(-32000, -32000, 160, 28),
                _ => window.normal,
            };
            [area.left, area.top, area.width(), area.height()]
        });
        before(handle, 0, area, flags | SWP_STATECHANGED | SWP_FRAMECHANGED);
    } else if tells {
        before(handle, 0, [0; 4], flags | turn | SWP_NOSIZE | SWP_NOMOVE);
    }
    NtUserSetWindowPos(id, &[0; 4], change);
    settle(handle);
    position::after(handle, 0, flags);
    if show && !shown {
        revealed(handle);
    }
    // Größe und Lage vom Anlegen meldet erst das erste ShowWindow, das etwas tut. SetWindowPos lässt sie stehen.
    if !show && !shown {
        return 0;
    }
    let first = state().windows.get_mut(&handle).filter(|window| window.needs_size).map(|window| {
        window.needs_size = false;
        (window.client.moved(-window.corner.0, -window.corner.1), if window.has(WS_MINIMIZE) { 1 } else if window.has(WS_MAXIMIZE) { 2 } else { 0 })
    });
    if let Some((client, kind)) = first {
        send(handle, WM_SIZE, kind, pack(client.width(), client.height()));
        send(handle, WM_MOVE, 0, pack(client.left, client.top));
    }
    shown.into()
}
/// Nach dem Zeigen eines äußeren Fensters alles zeichnen
unsafe fn revealed(handle: u64) {
    state().invalidate_tree(handle);
    layered::shown(handle);
}
#[bridge::export]
pub unsafe extern "system" fn ShowWindowAsync(handle: u64, command: i32) -> i32 {
    ShowWindow(handle, command)
}
#[bridge::export]
pub unsafe extern "system" fn CloseWindow(handle: u64) -> i32 {
    ShowWindow(handle, 6);
    1
}
/// Holt ein verkleinertes Fenster zurück.
#[bridge::export]
pub unsafe extern "system" fn OpenIcon(handle: u64) -> i32 {
    if !crate::state().windows.contains_key(&handle) {
        return fail(ERROR_INVALID_WINDOW);
    }
    ShowWindow(handle, 9);
    1
}

#[bridge::export]
pub unsafe extern "system" fn EnableWindow(handle: u64, on: i32) -> i32 {
    let (before, id) = {
        let mut state = state();
        let Some(window) = state.windows.get_mut(&handle) else { return fail(ERROR_INVALID_WINDOW) };
        let before = window.has(WS_DISABLED);
        window.style = window.style & !WS_DISABLED | if on == 0 { WS_DISABLED } else { 0 };
        (before, window.kernel)
    };
    if before == (on != 0) {
        if id != 0 {
            NtUserSetWindowPos(id, &[0; 4], if on != 0 { kernel::SET_ENABLED } else { kernel::SET_DISABLED });
        }
        if on == 0 && input::GetFocus() == handle {
            input::SetFocus(0);
        }
        send(handle, WM_ENABLE, u64::from(on != 0), 0);
        let mut state = state();
        if id == 0 && state.is_visible(handle) {
            state.invalidate_tree(handle);
        }
    }
    before.into()
}

fn long(handle: u64, index: i32) -> i64 {
    if outside(handle).is_some() {
        return embedded::long(handle, index);
    }
    let state = state();
    let Some(window) = state.windows.get(&handle) else { return fail(ERROR_INVALID_WINDOW).into() };
    match index {
        -4 => window.proc as usize as i64,
        -6 => window.instance as i64,
        -8 => window.parent as i64,
        -12 => window.number as i64,
        -16 => i64::from(window.style as i32),
        -20 => i64::from(window.ex_style as i32),
        -21 => window.user,
        0.. if index as usize + 8 <= window.extra.len() =>
            i64::from_le_bytes(window.extra[index as usize..index as usize + 8].try_into().unwrap()),
        0.. if index as usize + 4 <= window.extra.len() =>
            i32::from_le_bytes(window.extra[index as usize..index as usize + 4].try_into().unwrap()).into(),
        _ => fail(ERROR_INVALID_PARAMETER).into(),
    }
}
/// `size` ist 4 oder 8 Bytes.
fn set_long(handle: u64, index: i32, value: i64, size: usize, ansi: bool) -> i64 {
    if outside(handle).is_some() {
        return embedded::set_long(handle, index, value);
    }
    if !matches!(index, -16 | -20) || !state().windows.contains_key(&handle) {
        return store_long(handle, index, value, size, ansi);
    }
    // Bei Stilen hört das Fenster vorher und nachher davon (STYLESTRUCT: alt und neu) und darf den neuen ändern.
    let mut styles = [long(handle, index) as u32, value as u32];
    unsafe { send_from(handle, WM_STYLECHANGING, index as u64, styles.as_mut_ptr() as i64, false) };
    if index == -16 && state().windows.get(&handle).is_some_and(|window| window.kernel != 0 && window.home == 0) {
        styles[1] |= WS_CLIPSIBLINGS;
    }
    let old = store_long(handle, index, styles[1].into(), size, ansi);
    unsafe { send_from(handle, WM_STYLECHANGED, index as u64, styles.as_mut_ptr() as i64, false) };
    if index == -20 && (old as u32 ^ styles[1]) & 0x10 != 0 {
        files::changed(handle);
    }
    old
}
fn store_long(handle: u64, index: i32, value: i64, size: usize, ansi: bool) -> i64 {
    let old = long(handle, index);
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return 0 };
    let mut redraw = false;
    match index {
        -4 if value != 0 => {
            window.proc = unsafe { core::mem::transmute::<usize, Proc>(value as usize) };
            window.ansi = ansi;
        }
        -6 => window.instance = value as u64,
        -12 => window.number = value as u64,
        -16 => {
            // Sichtbarkeit ändert nur `ShowWindow`.
            window.style = value as u32 & !WS_VISIBLE | window.style & WS_VISIBLE;
            window.ex_style = with_edge(window.style, window.ex_style);
        }
        -20 => {
            // Ob es vorn bleibt, ändert nur `SetWindowPos`.
            let kept = if window.is_child() { 0 } else { marks::WS_EX_TOPMOST };
            window.ex_style = with_edge(window.style, value as u32 & !kept | window.ex_style & kept);
            if window.ex_style & WS_EX_LAYERED == 0 && (window.layer.take().is_some() | window.picture.take().is_some()) {
                unsafe { NyuSetWindowOpacity(window.kernel, 255, window.depth()) };
                redraw = true;
            }
        }
        -21 => window.user = value,
        0.. => {
            if let Some(place) = window.extra.get_mut(index as usize..index as usize + size) {
                place.copy_from_slice(&value.to_le_bytes()[..size]);
            }
        }
        _ => {}
    }
    if redraw {
        state.invalidate_tree(handle);
    }
    old
}
#[bridge::export]
pub extern "system" fn GetWindowLongPtrW(window: u64, index: i32) -> i64 {
    // Mit 32 Bit ist hier auch ein Zeiger nur 4 Bytes lang, dahinter liegt schon der nächste Wert.
    if index >= 0 && cfg!(target_pointer_width = "32") { GetWindowLongW(window, index).into() } else { long(window, index) }
}
#[bridge::export]
pub extern "system" fn GetWindowLongPtrA(window: u64, index: i32) -> i64 {
    long(window, index)
}
#[bridge::export]
pub extern "system" fn GetWindowLongW(window: u64, index: i32) -> i32 {
    long(window, index) as i32
}
#[bridge::export]
pub extern "system" fn GetWindowLongA(window: u64, index: i32) -> i32 {
    long(window, index) as i32
}
#[bridge::export]
pub extern "system" fn SetWindowLongPtrW(window: u64, index: i32, value: i64) -> i64 {
    set_long(window, index, value, size_of::<usize>(), false)
}
#[bridge::export]
pub extern "system" fn SetWindowLongPtrA(window: u64, index: i32, value: i64) -> i64 {
    set_long(window, index, value, size_of::<usize>(), true)
}
#[bridge::export]
pub extern "system" fn SetWindowLongW(window: u64, index: i32, value: i32) -> i32 {
    set_long(window, index, value.into(), 4, false) as i32
}
#[bridge::export]
pub extern "system" fn SetWindowLongA(window: u64, index: i32, value: i32) -> i32 {
    set_long(window, index, value.into(), 4, true) as i32
}

/// Setzt den Text, wie es `DefWindowProc` tut.
pub fn set_text(handle: u64, text: Vec<u16>) {
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return };
    window.text = text;
    if window.kernel != 0 {
        unsafe { NtUserSetWindowText(window.kernel, &Text::new(&window.text[..window.text.len().min(250)])) };
    }
}
#[bridge::export]
pub unsafe extern "system" fn SetWindowTextW(window: u64, text: *const u16) -> i32 {
    send_from(window, WM_SETTEXT, 0, text as i64, false) as i32
}
#[bridge::export]
pub unsafe extern "system" fn SetWindowTextA(window: u64, text: *const u8) -> i32 {
    send_from(window, WM_SETTEXT, 0, text as i64, true) as i32
}
#[bridge::export]
pub unsafe extern "system" fn GetWindowTextW(window: u64, buffer: *mut u16, size: i32) -> i32 {
    send_from(window, WM_GETTEXT, size.max(0) as u64, buffer as i64, false) as i32
}
#[bridge::export]
pub unsafe extern "system" fn GetWindowTextA(window: u64, buffer: *mut u8, size: i32) -> i32 {
    send_from(window, WM_GETTEXT, size.max(0) as u64, buffer as i64, true) as i32
}
#[bridge::export]
pub unsafe extern "system" fn GetWindowTextLengthW(window: u64) -> i32 {
    send_from(window, WM_GETTEXTLENGTH, 0, 0, false) as i32
}
#[bridge::export]
pub unsafe extern "system" fn GetWindowTextLengthA(window: u64) -> i32 {
    send_from(window, WM_GETTEXTLENGTH, 0, 0, true) as i32
}

/// Kurze Fragen an ein Fenster, bei einem unbekannten kommt 0 oder nichts.
macro_rules! ask {
    ($($name:ident -> $result:ty, |$state:ident, $handle:ident, $window:ident| $work:expr;)*) => { $(
        #[bridge::export]
        pub extern "system" fn $name($handle: u64) -> $result {
            let $state = state();
            let Some($window) = $state.windows.get(&$handle) else { return fail(ERROR_INVALID_WINDOW) as $result };
            $work
        }
    )* };
}
/// Lage außen und innen, Zustand und Prozent eines Fensters, das ein anderer Prozess desselben Programms hat
pub fn elsewhere(handle: u64) -> Option<(Rect, Rect, u32, i32)> {
    let (id, mut info) = (message::outside(handle)?, [0u32; 12]);
    if unsafe { NtUserGetWindowInfo(id, &mut info) } != Status::SUCCESS {
        return None;
    }
    let side = |i: usize| Rect::new(info[i] as i32, info[i + 1] as i32, info[i + 2] as i32, info[i + 3] as i32);
    Some((side(0), side(4), info[8], info[11] as i32))
}
/// Ist um ein eingehängtes Fenster herum alles zu sehen?
fn is_open(handle: u64) -> bool {
    home(handle).is_none_or(|home| home.open)
}
macro_rules! state_of {
    ($($name:ident: $flag:expr, |$state:ident, $handle:ident, $window:ident| $work:expr;)*) => { $(
        #[bridge::export]
        pub extern "system" fn $name($handle: u64) -> i32 {
            if let Some((_, _, style, _)) = elsewhere($handle) {
                return (style & $flag != 0 && ($flag != kernel::VISIBLE || is_open($handle))).into();
            }
            let $state = state();
            let Some($window) = $state.windows.get(&$handle) else { return fail(ERROR_INVALID_WINDOW) };
            $work.into()
        }
    )* };
}
state_of! {
    IsWindowVisible: kernel::VISIBLE, |state, handle, _window| state.is_visible(handle) && state.root(handle).is_some_and(|(root, _)| state.windows[&root].home == 0 || is_open(root));
    IsIconic: kernel::MINIMIZED, |state, handle, window| window.has(WS_MINIMIZE);
    IsZoomed: kernel::MAXIMIZED, |state, handle, window| window.has(WS_MAXIMIZE);
}
ask! {
    IsWindowEnabled -> i32, |_state, handle, window| i32::from(!window.has(WS_DISABLED));
    IsWindowUnicode -> i32, |_state, handle, window| i32::from(!window.ansi);
    GetDlgCtrlID -> i32, |_state, handle, window| window.number as i32;
    GetWindowThreadProcessIdOnly -> u32, |_state, handle, window| window.thread;
}
#[bridge::export]
pub extern "system" fn GetParent(handle: u64) -> u64 {
    let own = state().windows.get(&handle).map(|window| (window.style, window.parent, window.kernel != 0));
    match own {
        Some((style, parent, false)) => return if style & (WS_CHILD | WS_POPUP) != 0 { parent } else { 0 },
        Some((style, parent, true)) if style & WS_CHILD == 0 => return if style & WS_POPUP != 0 { parent } else { 0 },
        _ => {}
    }
    // Ein äußeres als Kind liegt in einem anderen Fenster oder, noch nicht eingehängt, auf dem Schreibtisch.
    let style = own.map_or_else(|| long(handle, -16) as u32, |own| own.0);
    home(handle).map_or(if style & WS_CHILD != 0 { DESKTOP } else { 0 }, |home| home.parent)
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetModuleFileNameW(module: u64, buffer: *mut u16, size: u32) -> u32;
}
/// Which program or library made this window. Like on Windows only for windows of this process.
#[bridge::export]
pub unsafe extern "system" fn GetWindowModuleFileNameW(window: u64, buffer: *mut u16, size: u32) -> u32 {
    if outside(window).is_some() {
        return fail(ERROR_INVALID_WINDOW) as u32;
    }
    let instance = state().windows.get(&window).map(|window| window.instance);
    instance.map_or_else(|| fail(ERROR_INVALID_WINDOW) as u32, |instance| GetModuleFileNameW(instance, buffer, size))
}
#[bridge::export]
pub unsafe extern "system" fn IsWindow(window: u64) -> i32 {
    (window == DESKTOP || GetWindowThreadProcessId(window, core::ptr::null_mut()) != 0).into()
}
#[bridge::export]
pub unsafe extern "system" fn GetWindowThreadProcessId(window: u64, process: *mut u32) -> u32 {
    if let Some(id) = message::outside(window) {
        let mut owner = [0; 2];
        if NyuQueryWindowOwner(id, &mut owner) != Status::SUCCESS {
            return fail(ERROR_INVALID_WINDOW) as u32;
        }
        if !process.is_null() {
            process.write(owner[1]);
        }
        return owner[0];
    }
    let thread = GetWindowThreadProcessIdOnly(window);
    if thread != 0 && !process.is_null() {
        process.write(base::thread_block(nt::offset::TEB_PROCESS_ID) as u32);
    }
    thread
}
#[bridge::export]
pub extern "system" fn IsChild(parent: u64, window: u64) -> i32 {
    let mut next = window;
    while next != parent && next != 0 {
        if home(next).is_some_and(|home| home.root == parent) {
            return 1;
        }
        next = embedded::above(next);
    }
    (parent != window && next == parent && parent != 0).into()
}
#[bridge::export]
pub extern "system" fn GetAncestor(window: u64, kind: u32) -> u64 {
    if outside(window).is_some() {
        return match home(window) {
            Some(home) => if kind == 1 { home.parent } else { home.root },
            None if unsafe { IsWindow(window) } == 0 => 0,
            None => if kind == 1 { DESKTOP } else { window },
        };
    }
    // Ist sein äußeres selbst eingehängt, geht es beim Gastgeber weiter.
    let outermost = |window: u64| {
        let (root, hosted) = {
            let state = state();
            let (root, _) = state.root(window)?;
            (root, state.windows[&root].home != 0 || state.windows[&root].has(WS_CHILD))
        };
        Some(if hosted { home(root).map_or(root, |home| home.root) } else { root })
    };
    match kind {
        1 => match state().windows.get(&window).map(|window| (window.is_child(), window.parent)) {
            Some((true, parent)) => parent,
            Some(_) => home(window).map_or(DESKTOP, |home| home.parent),
            None => 0,
        },
        3 => {
            let (mut last, mut next) = (0, window);
            // Besitzer sind immer älter als ihre Fenster, im Kreis geht es hier also nicht.
            while let Some(root) = outermost(next) {
                last = root;
                next = state().windows.get(&root).map_or(0, |window| window.parent);
            }
            last
        }
        _ => outermost(window).unwrap_or(0),
    }
}
/// 0 erstes, 1 letztes, 2 nächstes, 3 voriges Geschwister, 4 Besitzer, 5 erstes Kind
#[bridge::export]
pub extern "system" fn GetWindow(handle: u64, kind: u32) -> u64 {
    let state = state();
    let Some(window) = state.windows.get(&handle) else { return fail(ERROR_INVALID_WINDOW) as u64 };
    let empty = Vec::new();
    let siblings = state.windows.get(&window.parent).filter(|_| window.is_child())
        .map_or(&empty, |parent| &parent.children);
    let at = siblings.iter().position(|&other| other == handle).unwrap_or(0);
    let found = match kind {
        0 => siblings.first(),
        1 => siblings.last(),
        2 => siblings.get(at + 1),
        3 => at.checked_sub(1).and_then(|at| siblings.get(at)),
        4 => return if window.is_child() { 0 } else { window.parent },
        5 => return state.inside(handle).first().copied().unwrap_or(0),
        _ => None,
    };
    found.copied().unwrap_or(0)
}
#[bridge::export]
pub extern "system" fn GetTopWindow(window: u64) -> u64 {
    GetWindow(window, 5)
}
#[bridge::export]
pub unsafe extern "system" fn SetParent(handle: u64, parent: u64) -> u64 {
    let own = state().windows.get(&handle).map(|window| window.kernel != 0);
    if own.unwrap_or_else(|| outside(handle).is_some()) {
        return embedded::attach(handle, parent);
    }
    let mut state = state();
    let valid = state.windows.get(&handle).is_some_and(Window::is_child) && state.windows.contains_key(&parent)
        && !state.contains(handle, parent);
    if !valid {
        return fail(ERROR_INVALID_PARAMETER) as u64;
    }
    let (old, frame) = (state.windows[&handle].parent, state.windows[&handle].frame);
    if let Some(old) = state.windows.get_mut(&old) {
        old.children.retain(|&child| child != handle);
    }
    state.invalidate(old, &frame, true);
    state.windows.get_mut(&parent).unwrap().children.insert(0, handle);
    state.windows.get_mut(&handle).unwrap().parent = parent;
    state.invalidate_tree(handle);
    state.guide();
    old
}
#[bridge::export]
pub unsafe extern "system" fn EnumChildWindows(parent: u64, work: unsafe extern "system" fn(nt::Word, nt::SignedWord) -> i32,
    parameter: i64) -> i32 {
    let mut all = state().inside(parent);
    all.reverse();
    while let Some(window) = all.pop() {
        if work(window as nt::Word, parameter as nt::SignedWord) == 0 {
            return 0;
        }
        all.extend(state().inside(window).into_iter().rev());
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetClientRect(window: u64, rect: *mut Rect) -> i32 {
    if let Some((_, client, ..)) = elsewhere(window) {
        rect.write(Rect::sized(0, 0, client.width().max(0), client.height().max(0)));
        return 1;
    }
    let state = state();
    let Some(window) = state.windows.get(&window) else { return fail(ERROR_INVALID_WINDOW) };
    rect.write(window.size());
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetWindowRect(handle: u64, rect: *mut Rect) -> i32 {
    if handle == GetDesktopWindow() {
        rect.write(Rect::new(0, 0, system::GetSystemMetrics(0), system::GetSystemMetrics(1)));
        return 1;
    }
    if let Some((frame, ..)) = elsewhere(handle) {
        rect.write(frame);
        return 1;
    }
    let state = state();
    let Some(window) = state.windows.get(&handle) else { return fail(ERROR_INVALID_WINDOW) };
    rect.write(if window.is_child() {
        let (x, y) = state.on_screen(handle).unwrap_or((0, 0));
        Rect::sized(x, y, window.frame.width(), window.frame.height())
    } else {
        window.frame
    });
    1
}
/// WINDOWINFO: Größe, Rahmen, Inhalt (beides auf dem Bildschirm), Stile, vorn, Breite der Ränder, Klasse
#[bridge::export]
pub unsafe extern "system" fn GetWindowInfo(handle: u64, info: *mut u32) -> i32 {
    let (mut frame, mut client, mut corner) = (Rect::default(), Rect::default(), [0i32; 2]);
    if GetWindowRect(handle, &mut frame) == 0 || GetClientRect(handle, &mut client) == 0 {
        return 0;
    }
    crate::input::ClientToScreen(handle, corner.as_mut_ptr().cast());
    let inside = Rect::sized(corner[0], corner[1], client.width(), client.height());
    let style = GetWindowLongW(handle, -16) as u32;
    // Ein dünner Rand um den Inhalt, oder links und oben der ganze Rahmen
    let side = (inside.left - frame.left).max(0) as u32;
    info.add(1).cast::<[Rect; 2]>().write_unaligned([frame, inside]);
    info.add(9).cast::<[u32; 5]>().write_unaligned([style, GetWindowLongW(handle, -20) as u32, (GetForegroundWindow() == handle).into(), side, side]);
    info.add(14).cast::<[u16; 2]>().write_unaligned([crate::class::GetClassLongW(handle, -32) as u16, 0x500]);
    1
}
/// Der Titel, ohne das Programm zu fragen, dem das Fenster gehört
#[bridge::export]
pub unsafe extern "system" fn InternalGetWindowText(window: u64, buffer: *mut u16, size: i32) -> i32 {
    DefWindowProcW(window, WM_GETTEXT, size.max(0) as u64, buffer as i64) as i32
}
/// Gibt es bei uns nicht als Fenster.
#[bridge::export]
pub extern "system" fn GetDesktopWindow() -> u64 {
    DESKTOP
}
#[bridge::export]
pub unsafe extern "system" fn AdjustWindowRectEx(rect: *mut Rect, style: u32, menu: i32, ex_style: u32) -> i32 {
    let [left, mut top, right, bottom] = kernel::borders(frame_style(style, ex_style, false, true));
    top += if menu != 0 { menu::BAR_HEIGHT } else { 0 };
    let r = &mut *rect;
    *r = Rect::new(r.left - left, r.top - top, r.right + right, r.bottom + bottom);
    1
}
/// Der Rahmen für eine andere Dichte als 96. Unsere Fenster haben für Programme immer 96, die feine Größe setzt der Kernel.
#[bridge::export]
pub unsafe extern "system" fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex_style: u32, density: u32) -> i32 {
    let mut frame = Rect::new(0, 0, 0, 0);
    if density == 0 || AdjustWindowRectEx(&mut frame, style, menu, ex_style) == 0 {
        return 0;
    }
    let scaled = |value: i32| ((i64::from(value.abs()) * i64::from(density) + 48) / 96) as i32;
    let r = &mut *rect;
    *r = Rect::new(r.left - scaled(frame.left), r.top - scaled(frame.top), r.right + scaled(frame.right), r.bottom + scaled(frame.bottom));
    1
}
#[bridge::export]
pub unsafe extern "system" fn AdjustWindowRect(rect: *mut Rect, style: u32, menu: i32) -> i32 {
    AdjustWindowRectEx(rect, style, menu, 0)
}
#[bridge::export]
pub unsafe extern "system" fn BringWindowToTop(window: u64) -> i32 {
    // Das eigene, schon laufende Programm darf statt diesem hier nach vorn.
    if let Some(id) = message::outside(window) {
        return done(NtUserSetWindowPos(id, &[0; 4], kernel::SET_ACTIVE));
    }
    SetWindowPos(window, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE)
}
#[bridge::export]
pub unsafe extern "system" fn SetForegroundWindow(window: u64) -> i32 {
    // Auch ein verstecktes bekommt danach die Tasten.
    let unseen = state().windows.get(&window).filter(|own| !own.is_child() && !own.has(WS_VISIBLE)).map(|own| own.kernel);
    if let Some(id) = unseen {
        return done(NtUserSetWindowPos(id, &[0; 4], kernel::SET_ACTIVE | kernel::SET_UNSEEN));
    }
    BringWindowToTop(window)
}
/// Wer nach vorn darf, entscheidet der Kernel. Weitergeben kann man das nicht extra: Ein gestartetes Programm darf es ohnehin.
/// Wie unter Windows gelingt es für jeden Prozess, den es gibt, und für alle auf einmal (-1).
#[bridge::export]
pub unsafe extern "system" fn AllowSetForegroundWindow(process: u32) -> i32 {
    if process == u32::MAX {
        return 1;
    }
    let handle = client::kernel32::OpenProcess(0x1000, 0, process);
    if handle != 0 {
        client::kernel32::CloseHandle(handle);
    }
    (handle != 0).into()
}
#[bridge::export]
pub unsafe extern "system" fn SetActiveWindow(window: u64) -> u64 {
    let old = GetActiveWindow();
    if BringWindowToTop(window) != 0 { old } else { 0 }
}
#[bridge::export]
pub extern "system" fn GetActiveWindow() -> u64 {
    state().queue().active
}
/// Fremde Fenster sieht ein Programm nicht, dann kommt 0.
#[bridge::export]
pub unsafe extern "system" fn GetForegroundWindow() -> u64 {
    u64::from(system::desktop()[5]) << 4
}
