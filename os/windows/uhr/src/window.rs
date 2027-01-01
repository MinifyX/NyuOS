// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Fenster von „Uhr“ und von „Wohlbefinden“. Was zu sehen ist und was ein Klick bewirkt, steht in `zifferblatt`. Unter NyuOS zählt der Kernel,
//! dort klingelt es auch, wenn dieses Fenster zu ist. Unter Windows gibt es seinen Aufruf nicht, dann zählt das Programm selbst, solange es läuft.
use crate::{system::*, CARE, CLASS, NAME, SOUND};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use client::kernel32::*;
use core::ptr::null;
use grafik::{Point, Rect, Surface, TextCache};
use gui::{high, low, wide, *};
use zifferblatt::{book::Picture, care::Do, state::{Act, Export, Job, Page, State}, view};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetMessageW(message: *mut [u64; 6], window: u64, from: u32, to: u32) -> i32;
    fn TranslateMessage(message: *const [u64; 6]) -> i32;
    fn DispatchMessageW(message: *const [u64; 6]) -> i64;
    fn PostQuitMessage(code: i32);
    fn FindWindowW(class: *const u16, title: *const u16) -> u64;
    fn SetForegroundWindow(window: u64) -> i32;
    fn IsZoomed(window: u64) -> i32;
    fn IsIconic(window: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn SetDIBitsToDevice(dc: u64, x: i32, y: i32, width: u32, height: u32, from_x: i32, from_y: i32, start: u32, lines: u32, bits: *const u32,
        info: *const [u32; 10], usage: u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCommandLineW() -> *const u16;
    fn ExitProcess(code: u32) -> !;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn DragAcceptFiles(window: u64, accept: i32);
    fn DragQueryFileW(drop: u64, index: u32, target: *mut u16, size: u32) -> u32;
    fn DragFinish(drop: u64);
}
const TICK: u64 = 1;
/// Breite des Rands zum Ziehen unter Windows. Unter NyuOS macht das der Schreibtisch.
const EDGE: i32 = 7;

struct App {
    state: State,
    host: Host,
    cache: TextCache,
    surface: Surface,
    frame: Vec<u32>,
    /// Der Klang, der gerade aus dem Speicher spielt. Er muss so lange liegen bleiben.
    heard: Vec<u8>,
    recorder: Option<Recorder>,
    /// Meldet Windows, wenn die Maus das Fenster verlässt.
    tracking: bool,
}
unsafe fn app<'a>(window: u64) -> Option<&'a mut App> {
    (GetWindowLongPtrW(window, -21) as *mut App).as_mut()
}
unsafe fn tell(window: u64, text: &str) {
    MessageBoxW(window, wide(text).as_ptr(), wide(NAME).as_ptr(), 0x30);
}
impl App {
    /// Stelle im Fenster in echte Punkte
    unsafe fn point(&self, window: u64, x: i32, y: i32) -> (i32, i32) {
        let (client, real) = (size(window), self.state.size);
        (x * real.0.max(1) / client.right.max(1), y * real.1.max(1) / client.bottom.max(1))
    }
    /// Erledigt, was die Ansicht verlangt hat.
    unsafe fn run(&mut self, window: u64) {
        for job in core::mem::take(&mut self.state.jobs) {
            match job {
                Job::Order(order) => self.host.order(&mut self.state, &order),
                Job::Save => if !write_file(&place(CITIES), self.state.write().as_bytes()) {
                    self.state.exported("Die Orte ließen sich nicht speichern");
                },
                Job::Play(sound) => play(&sound, false),
                Job::OwnTone => if let Some(path) = ask_file(window, "Ton für den Wecker", "Klänge (*.wav)\0*.wav\0", "", None) {
                    self.state.own_tone(&path);
                    // Er wird gleich mitgeschickt.
                    self.run(window);
                },
                Job::Days(first, last) => {
                    self.state.give_days(days(first, last));
                    // Fehlen noch Symbole, holt er sie gleich.
                    self.run(window);
                }
                Job::CareDays(first, last) => {
                    self.state.give_care(care_days(first, last));
                    self.run(window);
                }
                Job::Pictures(paths) => for path in paths {
                    let pixels = icon(&path);
                    self.state.book.pictures.push(Picture::new(path, pixels));
                },
                Job::OwnProgram => if let Some(path) = ask_file(window, "Programm auswählen", "Programme (*.exe)\0*.exe\0", "", None) {
                    self.state.own_program(&path);
                    self.run(window);
                },
                Job::Forget => self.state.exported(if forget_days() { "Alles gelöscht" } else { "Einige Tage ließen sich nicht löschen" }),
                Job::OpenSound => if let Some(path) = ask_file(window, "Aufnahme auswählen", "Aufnahmen (*.wav; *.flac)\0*.wav;*.flac\0", "", None) {
                    self.take(&path);
                },
                Job::Record(on) => {
                    self.recorder = if on { Recorder::start() } else { None };
                    if on && self.recorder.is_none() {
                        self.state.more_sound(None);
                    }
                }
                Job::PlaySound(bytes) => {
                    // Erst anhalten, sonst läse er noch aus dem alten Speicher.
                    play("", false);
                    self.heard = bytes;
                    play_bytes(&self.heard);
                }
                Job::KeepSound(bytes, name, events) => {
                    let path = keep_sound(&bytes, &name).filter(|path| use_sound(path, &events));
                    self.state.sound_kept(path);
                }
                Job::Leave => _ = PostMessageW(window, 0x10, 0, 0),
                Job::Export(Export::Copy, bytes, _) => {
                    let good = copy(window, &String::from_utf8_lossy(&bytes));
                    self.state.exported(if good { "Kopiert" } else { "Das ging nicht" });
                }
                Job::Export(kind, bytes, name) => {
                    let (filter, ending) = match kind {
                        Export::Excel => ("Excel-Tabelle (*.xlsx)\0*.xlsx\0", "xlsx"),
                        Export::Pdf => ("PDF (*.pdf)\0*.pdf\0", "pdf"),
                        Export::Json => ("JSON (*.json)\0*.json\0", "json"),
                        _ => ("CSV (*.csv)\0*.csv\0", "csv"),
                    };
                    if let Some(path) = ask_file(window, "Speichern unter", filter, &format!("{name}.{ending}"), Some(ending)) {
                        self.state.exported(if write_file(&path, &bytes) { "Gespeichert" } else { "Das ging nicht" });
                    }
                }
            }
        }
    }
    unsafe fn paint(&mut self, window: u64) {
        let mut paint = Paint::default();
        let dc = BeginPaint(window, &mut paint);
        let shade = shade();
        (self.state.dark, self.state.tint) = (shade >= grafik::shade::TURN, tint());
        let client = size(window);
        let percent = self.host.percent(dc);
        let (width, height) = (client.right * percent / 100, client.bottom * percent / 100);
        if self.surface.bounds() != Rect::new(0, 0, width, height) {
            self.surface = Surface::new(width, height, 0xffffff).unwrap_or_default();
        }
        if width > 0 && height > 0 && !self.surface.bounds().is_empty() {
            view::draw(&mut self.state, &mut self.surface, &mut self.cache);
            self.frame.clear();
            (0..height).for_each(|y| self.frame.extend(self.surface.read(y).iter().map(|pixel| pixel | 0xff00_0000)));
            // Die Farben der Uhr sind fest. Solange sie hell ist, wird sie mit dem Abend als Ganzes dunkler.
            if !self.state.dark && self.frame.first().is_some_and(|pixel| pixel >> 8 & 255 >= 128) {
                grafik::shade::darken(&mut self.frame, grafik::shade::glare(shade));
                self.frame.iter_mut().for_each(|pixel| *pixel |= 0xff00_0000);
            }
            if !self.host.draw(dc, &client, &self.frame, width, height) {
                // BITMAPINFOHEADER, die Höhe negativ: von oben nach unten
                let info = [40, width as u32, -height as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
                SetDIBitsToDevice(dc.into(), 0, 0, width as u32, height as u32, 0, 0, 0, height as u32, self.frame.as_ptr(), &info, 0);
            }
        }
        EndPaint(window, &paint);
        self.wait(window);
    }
    unsafe fn wait(&self, window: u64) {
        // Klein in der Taskleiste gibt es nichts zu zeichnen.
        SetTimer(window, TICK, if IsIconic(window) != 0 { 500 } else { self.state.next() }, 0);
    }
    /// Nimmt diese Datei als Aufnahme.
    unsafe fn take(&mut self, path: &str) {
        let bytes = read_whole(path, 200 << 20);
        self.state.give_sound(path.rsplit('\\').next().unwrap_or(path), bytes.as_deref());
    }
    /// Zeigt eine bestimmte Seite, so wie sie hinter dem Namen des Programms steht.
    fn show(&mut self, wanted: &str) {
        if SOUND {
            return self.state.open_sound(wanted.trim());
        }
        let wanted = wanted.trim().trim_start_matches('/');
        if CARE {
            if let Some(page) = ["uebersicht", "scrollen", "fokuszeiten", "gut"].iter().position(|name| *name == wanted) {
                self.state.act(Act::Care(Do::Page(page as _)));
            }
            return;
        }
        let page = match wanted {
            "timer" => Page::Timer,
            "neu" => Page::New,
            "wecker" => Page::Alarm,
            "stoppuhr" => Page::Watch,
            "welt" => Page::World,
            "fokus" => Page::Focus,
            "zeiten" => Page::Times,
            _ => return,
        };
        self.state.act(if page == Page::New { Act::New } else { Act::Tab(page) });
    }
}
/// Was von der Fläche Titelleiste ist und was ein Knopf. Den Rest macht das System wie bei jedem Fenster.
unsafe fn border(window: u64, x: i32, y: i32) -> i64 {
    let mut point = Point { x, y };
    ScreenToClient(window, &mut point);
    let (client, Some(app)) = (size(window), app(window)) else { return 1 };
    if !app.host.is_nyu() && IsZoomed(window) == 0 {
        let across = if point.x < EDGE { 1 } else if point.x >= client.right - EDGE { 2 } else { 0 };
        let code = match (point.y < EDGE, point.y >= client.bottom - EDGE, across) {
            (true, _, across) => 12 + across,
            (_, true, across) => 15 + across,
            (_, _, 0) => 0,
            (_, _, across) => 9 + across,
        };
        if code != 0 {
            return code;
        }
    }
    let (x, y) = app.point(window, point.x, point.y);
    match app.state.at(x, y) {
        Some(Act::Minimize) => 8,
        Some(Act::Maximize) => 9,
        Some(Act::Close) => 20,
        None | Some(Act::Column(_)) if app.state.place(x, y).1 < 62 => 2,
        _ => 1,
    }
}

#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let Some(app) = app(window) else {
        return match message {
            0x83 if first != 0 => 0,
            _ => DefWindowProcW(window, message, first, second),
        };
    };
    match message {
        // WM_DESTROY
        2 => {
            play("", false);
            PostQuitMessage(0);
            return 0;
        }
        // WM_SIZE, 1 = verkleinert
        5 => {
            app.wait(window);
            if first == 1 {
                return 0;
            }
        }
        // WM_ACTIVATE
        6 => {
            app.state.active = first & 0xffff != 0;
            InvalidateRect(window, null(), 0);
            return DefWindowProcW(window, message, first, second);
        }
        // WM_PAINT und WM_ERASEBKGND
        0xf => {
            app.host.look(&mut app.state, false);
            app.paint(window);
            return 0;
        }
        0x14 => return 1,
        // WM_SETTINGCHANGE und WM_TIMECHANGE: gezeichnet wird unten.
        0x1a | 0x1e => app.host.look(&mut app.state, true),
        // WM_GETMINMAXINFO
        0x24 => {
            let smallest = (second as *mut i32).add(6);
            let percent = app.host.window_percent();
            smallest.write(620 * percent / 100);
            smallest.add(1).write(430 * percent / 100);
            return 0;
        }
        // WM_COPYDATA: Noch einmal gestartet, mit einer Seite
        0x4a => {
            let data = second as *const u64;
            let (length, from) = ((data.add(1).read() as u32) as usize, data.add(2).read() as *const u8);
            if length > 64 || from.is_null() {
                return 0;
            }
            app.show(&String::from_utf8_lossy(core::slice::from_raw_parts(from, length)));
        }
        // WM_DROPFILES, nur die erste zählt
        0x233 => {
            let mut name = alloc::vec![0u16; DragQueryFileW(first, 0, core::ptr::null_mut(), 0) as usize + 1];
            let length = DragQueryFileW(first, 0, name.as_mut_ptr(), name.len() as u32) as usize;
            DragFinish(first);
            app.take(&String::from_utf16_lossy(&name[..length.min(name.len())]));
            SetForegroundWindow(window);
        }
        // WM_NCCALCSIZE: Der Inhalt reicht über die Titelleiste.
        0x83 => {
            if first != 0 && !app.host.is_nyu() && IsZoomed(window) != 0 {
                // Windows schiebt den Rand großer Fenster aus dem Bild.
                let (area, rim) = (&mut *(second as *mut Rect), GetSystemMetrics(32) + GetSystemMetrics(92));
                *area = area.grown(-rim);
            }
            return 0;
        }
        0x84 => return border(window, low(second), high(second)),
        // WM_NCMOUSEMOVE, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCLBUTTONDBLCLK
        0xa0..=0xa3 => {
            let hot = [(8, Act::Minimize), (9, Act::Maximize), (20, Act::Close)].into_iter().find(|one| one.0 == first).map(|one| one.1);
            if app.state.hot != hot {
                app.state.hot = hot;
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 0x12, window, time: 0 });
                InvalidateRect(window, null(), 0);
            }
            if !app.host.is_nyu() && matches!(first, 8 | 9 | 20) && message != 0xa0 {
                // Windows malte sonst seine eigenen Knöpfe darüber. SC_MINIMIZE, SC_MAXIMIZE oder SC_RESTORE, WM_CLOSE
                if message == 0xa2 {
                    let what = match first {
                        8 => 0xf020,
                        9 if IsZoomed(window) != 0 => 0xf120,
                        9 => 0xf030,
                        _ => 0xf060,
                    };
                    PostMessageW(window, 0x112, what, 0);
                }
                return 0;
            }
            return DefWindowProcW(window, message, first, second);
        }
        // WM_NCMOUSELEAVE und WM_MOUSELEAVE
        0x2a2 | 0x2a3 => {
            if message == 0x2a3 {
                app.tracking = false;
            }
            if app.state.down.is_none() {
                app.state.hot = None;
            }
        }
        // WM_KEYDOWN
        0x100 => {
            let (ctrl, shift) = (GetKeyState(0x11) < 0, GetKeyState(0x10) < 0);
            app.host.look(&mut app.state, false);
            if ctrl && first == u64::from(b'V') && app.state.typing.is_some() {
                paste(window).chars().take(60).for_each(|c| app.state.letter(c));
            } else if !app.state.key(first as u32, ctrl, shift) {
                return DefWindowProcW(window, message, first, second);
            }
        }
        // WM_CHAR
        0x102 => if let Some(c) = char::from_u32(first as u32).filter(|c| !c.is_control()) {
            app.state.letter(c);
        },
        // WM_TIMER
        0x113 => {
            app.host.look(&mut app.state, false);
            if let Some(recorder) = &mut app.recorder {
                app.state.more_sound(Some(&recorder.more()));
            }
            if app.host.rings(&mut app.state) {
                ShowWindow(window, 9);
                SetForegroundWindow(window);
            }
            if IsIconic(window) != 0 {
                return 0;
            }
        }
        // WM_MOUSEMOVE
        0x200 => {
            if !core::mem::replace(&mut app.tracking, true) {
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window, time: 0 });
            }
            let (x, y) = app.point(window, low(second), high(second));
            if !app.state.hover(x, y) {
                return 0;
            }
        }
        // WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK
        0x201 | 0x203 => {
            SetCapture(window);
            app.host.look(&mut app.state, false);
            let (x, y) = app.point(window, low(second), high(second));
            app.state.press(x, y);
        }
        0x202 => {
            ReleaseCapture();
            app.host.look(&mut app.state, false);
            let (x, y) = app.point(window, low(second), high(second));
            app.state.release(x, y);
            app.state.hover(x, y);
        }
        // WM_MOUSEWHEEL, die Stelle gilt für den Bildschirm
        0x20a => {
            let mut at = Point { x: low(second), y: high(second) };
            ScreenToClient(window, &mut at);
            let (x, y) = app.point(window, at.x, at.y);
            app.state.wheel(high(first as i64), x, y);
        }
        _ => return DefWindowProcW(window, message, first, second),
    }
    app.run(window);
    InvalidateRect(window, null(), 0);
    0
}
/// Was hinter dem Namen des Programms steht
unsafe fn rest_of_line() -> String {
    let line = String::from_utf16_lossy(base::text::slice(GetCommandLineW()));
    match line.strip_prefix('"') {
        Some(rest) => rest.split_once('"').map_or("", |parts| parts.1).trim().into(),
        None => line.split_once(' ').map_or("", |parts| parts.1).trim().into(),
    }
}
unsafe fn open(wanted: &str) -> u32 {
    let (class, name) = (wide(CLASS), wide(NAME));
    let other = FindWindowW(class.as_ptr(), null());
    if other != 0 {
        ShowWindow(other, if IsIconic(other) != 0 { 9 } else { 5 });
        SetForegroundWindow(other);
        let data = [0u64, wanted.len() as u64, wanted.as_ptr() as u64];
        if !wanted.is_empty() {
            SendMessageW(other, 0x4a, 0, &raw const data as i64);
        }
        return 0;
    }
    let host = Host::new();
    let module = GetModuleHandleW(null());
    let icon = |side: i32| LoadImageW(module, 1 as *const u16, 1, side, side, 0);
    let new = Class { size: size_of::<Class>() as u32, style: 0, proc, class_extra: 0, window_extra: 0, instance: module, icon: icon(32),
        cursor: LoadCursorW(0, 32512 as *const u16), background: 0, menu: null(), name: class.as_ptr(), small_icon: icon(16) };
    RegisterClassExW(&new);
    let mut area = Rect::default();
    SystemParametersInfoW(0x30, 0, &mut area, 0);
    let percent = host.window_percent();
    // Es füllt nie mehr als den Platz, behält dabei aber seine Form.
    let part = (1000 * percent / 100).min((area.width() - 24) * 1000 / zifferblatt::WIDTH).min((area.height() - 24) * 1000 / zifferblatt::HEIGHT);
    let (width, height) = (zifferblatt::WIDTH * part / 1000, zifferblatt::HEIGHT * part / 1000);
    let (x, y) = (area.left + (area.width() - width) / 2, area.top + (area.height() - height) / 2);
    // WS_OVERLAPPEDWINDOW
    let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), 0xcf_0000, x, y, width, height, 0, 0, module, 0);
    if window == 0 {
        tell(0, "Das Fenster ließ sich nicht öffnen.");
        return 1;
    }
    let mut state = host.state();
    if CARE {
        state.open_care();
    }
    let app = Box::into_raw(Box::new(App { state, host, cache: TextCache::new(), surface: Surface::default(), frame: Vec::new(), heard: Vec::new(), recorder: None, tracking: false }));
    SetWindowLongPtrW(window, -21, app as i64);
    (*app).show(wanted);
    (*app).run(window);
    if SOUND {
        DragAcceptFiles(window, 1);
    }
    // SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_FRAMECHANGED: Erst jetzt gilt der eigene Rand.
    SetWindowPos(window, 0, 0, 0, 0, 0, 0x27);
    ShowWindow(window, 5);
    let mut message = [0; 6];
    while GetMessageW(&mut message, 0, 0, 0) > 0 {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn start(_peb: u64) -> u32 {
    let line = rest_of_line();
    ExitProcess(open(&line))
}
