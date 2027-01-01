// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeit, Stand, Töne und Dateien, unter NyuOS und unter Windows. Was es nur unter NyuOS gibt, wird erst beim Start gesucht.
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use base::text::slice;
use client::{kernel32::*, Started, Startup};
use core::ptr::{null, null_mut};
use grafik::Rect;
use gui::*;
use nt::{clock::ClockInfo, sounds, zone::PLACES};
use uhrwerk::{care, times::Day, Clock, Run};
use zifferblatt::state::State;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemTimeAsFileTime(time: *mut u64);
    fn QueryPerformanceCounter(count: *mut u64) -> i32;
    fn QueryPerformanceFrequency(count: *mut u64) -> i32;
    fn GlobalAlloc(flags: u32, size: usize) -> u64;
    fn GlobalFree(block: u64) -> u64;
    fn GlobalLock(block: u64) -> *mut u16;
    fn GlobalUnlock(block: u64) -> i32;
    fn WaitForSingleObject(handle: u64, wait: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "winmm", kind = "raw-dylib")]
extern "system" {
    fn PlaySoundW(name: *const u16, module: u64, flags: u32) -> i32;
    fn waveInOpen(result: *mut nt::Word, device: u32, format: *const u16, target: u64, instance: u64, flags: u32) -> u32;
    fn waveInPrepareHeader(handle: u64, header: *mut Header, size: u32) -> u32;
    fn waveInUnprepareHeader(handle: u64, header: *mut Header, size: u32) -> u32;
    fn waveInAddBuffer(handle: u64, header: *mut Header, size: u32) -> u32;
    fn waveInStart(handle: u64) -> u32;
    fn waveInReset(handle: u64) -> u32;
    fn waveInClose(handle: u64) -> u32;
}
/// WAVEHDR
#[repr(C)]
struct Header {
    data: *mut [i16; 2],
    length: u32,
    recorded: u32,
    user: nt::Word,
    flags: u32,
    loops: u32,
    next: nt::Word,
    reserved: nt::Word,
}
/// Nimmt vom Mikrofon auf, in Stücken von 20 ms, die im Kreis herum gefüllt werden. Zusammen reichen sie eine halbe Sekunde.
pub struct Recorder {
    handle: u64,
    headers: Vec<Header>,
    _room: Vec<[i16; 2]>,
    next: usize,
}
const SIZE: u32 = size_of::<Header>() as u32;
impl Recorder {
    pub unsafe fn start() -> Option<Recorder> {
        const PIECE: usize = 960;
        const PIECES: usize = 25;
        // WAVEFORMATEX: zwei Kanäle, 48000 Hertz, 16 Bit
        let format: [u16; 9] = [1, 2, 48_000, 0, (192_000 & 0xffff) as u16, (192_000 >> 16) as u16, 4, 16, 0];
        let mut handle = 0;
        if waveInOpen(&mut handle, u32::MAX, format.as_ptr(), 0, 0, 0) != 0 {
            return None;
        }
        let mut room = vec![[0; 2]; PIECE * PIECES];
        let headers = (0..PIECES).map(|at| Header { data: room.as_mut_ptr().add(at * PIECE), length: 4 * PIECE as u32, recorded: 0, user: 0, flags: 0, loops: 0, next: 0, reserved: 0 }).collect();
        let mut new = Recorder { handle: client::sign(handle), headers, _room: room, next: 0 };
        let ready = new.headers.iter_mut().all(|header| waveInPrepareHeader(new.handle, header, SIZE) == 0 && waveInAddBuffer(new.handle, header, SIZE) == 0);
        (ready && waveInStart(new.handle) == 0).then_some(new)
    }
    /// Was seit dem letzten Mal ankam
    pub unsafe fn more(&mut self) -> Vec<[i16; 2]> {
        let mut all = Vec::new();
        for _ in 0..self.headers.len() {
            let header = &mut self.headers[self.next];
            // WHDR_DONE
            if (&raw const header.flags).read_volatile() & 1 == 0 {
                break;
            }
            all.extend_from_slice(core::slice::from_raw_parts(header.data, header.recorded as usize / 4));
            waveInAddBuffer(self.handle, header, SIZE);
            self.next = (self.next + 1) % self.headers.len();
        }
        all
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        unsafe {
            waveInReset(self.handle);
            for header in &mut self.headers {
                waveInUnprepareHeader(self.handle, header, SIZE);
            }
            waveInClose(self.handle);
        }
    }
}
#[bridge::import]
#[link(name = "comdlg32", kind = "raw-dylib")]
extern "system" {
    fn GetOpenFileNameW(request: *mut Request) -> i32;
    fn GetSaveFileNameW(request: *mut Request) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegOpenKeyExW(parent: u64, name: *const u16, options: u32, access: u32, result: *mut nt::Word) -> u32;
    fn RegEnumValueW(key: u64, index: u32, name: *mut u16, size: *mut u32, reserved: u64, kind: *mut u32, data: *mut u8, data_size: *mut u32) -> u32;
    fn RegDeleteValueW(key: u64, name: *const u16) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn PrivateExtractIconsW(file: *const u16, index: i32, width: i32, height: i32, icons: *mut nt::Word, numbers: *mut u32, count: u32, flags: u32) -> u32;
    fn DrawIconEx(dc: u64, x: i32, y: i32, icon: u64, width: i32, height: i32, step: u32, brush: u64, flags: u32) -> i32;
    fn DestroyIcon(icon: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn GdiFlush() -> i32;
    fn CreateDIBSection(dc: u64, info: *const [u32; 10], usage: u32, bits: *mut nt::Word, section: u64, offset: u32) -> u64;
}
/// OPENFILENAMEW
#[repr(C)]
struct Request {
    size: u32,
    owner: u64,
    instance: u64,
    filter: *const u16,
    custom: u64,
    custom_size: u32,
    filter_index: u32,
    file: *mut u16,
    file_size: u32,
    title: [u64; 2],
    folder: *const u16,
    caption: *const u16,
    flags: u32,
    offsets: u32,
    ending: *const u16,
    rest: [u64; 5],
}
const _: () = assert!(size_of::<Request>() == 152);
pub const CITIES: &str = "Orte.txt";
const CLOCK: &str = "Uhr.txt";
/// So oft wird nachgesehen, ob sich beim Kernel etwas geändert hat, in Millisekunden.
const FRESH: u64 = 200;

type Timers = unsafe extern "system" fn(*const u8, u32, *mut u8, u32, *mut u32) -> i32;
type Draw = unsafe extern "system" fn(u64, *const Rect, *const u32, i32, i32);
/// Wer zählt und wer zeichnet: NyuOS oder dieses Programm
pub struct Host {
    timers: Option<Timers>,
    draw: Option<Draw>,
    percent: Option<unsafe extern "system" fn(u64) -> i32>,
    /// Unter Windows misst das Fenster in echten Punkten, dann ist es entsprechend größer.
    dots: i32,
    looked: u64,
    /// Zeit des Kernels minus die eigene
    ahead: i64,
    rings: bool,
}
unsafe fn find(module: &str, name: &core::ffi::CStr) -> u64 {
    let module = GetModuleHandleW(wide(module).as_ptr());
    GetProcAddress(module, name.as_ptr().cast())
}
/// Holt eine Funktion, die es nur auf manchen Systemen gibt. `T` ist ihr Typ.
unsafe fn optional<T: Copy>(module: &str, name: &core::ffi::CStr) -> Option<T> {
    let place = find(module, name) as usize;
    (place != 0).then(|| core::mem::transmute_copy::<usize, T>(&place))
}
unsafe fn tick() -> u64 {
    let (mut count, mut each) = (0, 0);
    QueryPerformanceCounter(&mut count);
    QueryPerformanceFrequency(&mut each);
    (u128::from(count) * 1000 / u128::from(each.max(1))) as u64
}
unsafe fn utc() -> u64 {
    let mut time = 0;
    GetSystemTimeAsFileTime(&mut time);
    time
}
/// In welcher Zeitzone dieser PC steht
unsafe fn home() -> usize {
    if let Some(query) = optional::<unsafe extern "system" fn(*mut ClockInfo) -> i32>("ntdll.dll", c"NyuQueryClock") {
        let mut info: ClockInfo = core::mem::zeroed();
        if query(&mut info) >= 0 {
            return (info.zone as usize).min(PLACES.len() - 1);
        }
    }
    let (mut name, mut size) = ([0u16; 128], 256u32);
    // HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ
    let failed = RegGetValueW(0x8000_0002, wide(r"SYSTEM\CurrentControlSet\Control\TimeZoneInformation").as_ptr(), wide("TimeZoneKeyName").as_ptr(), 2,
        null_mut(), name.as_mut_ptr().cast(), &mut size);
    let name = String::from_utf16_lossy(slice(name.as_ptr()));
    let berlin = PLACES.iter().position(|place| place.key == "Europe/Berlin").unwrap_or(0);
    PLACES.iter().position(|place| failed == 0 && place.windows == name).unwrap_or(berlin)
}
impl Host {
    pub unsafe fn new() -> Self {
        let mut dots = 100;
        if optional::<Timers>("ntdll.dll", c"NyuTimers").is_none() {
            // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
            if let Some(aware) = optional::<unsafe extern "system" fn(i64) -> i32>("user32.dll", c"SetProcessDpiAwarenessContext") {
                aware(-4);
            }
            if let Some(system) = optional::<unsafe extern "system" fn() -> u32>("user32.dll", c"GetDpiForSystem") {
                dots = system() as i32 * 100 / 96;
            }
        }
        Host { timers: optional("ntdll.dll", c"NyuTimers"), draw: optional("user32.dll", c"NyuDrawPixels").or(optional("gdi32.dll", c"NyuDrawPixels")),
            percent: optional("gdi32.dll", c"NyuPercent").or(optional("user32.dll", c"NyuPercent")), dots, looked: 0, ahead: 0, rings: false }
    }
    pub fn is_nyu(&self) -> bool {
        self.timers.is_some()
    }
    pub fn window_percent(&self) -> i32 {
        self.dots.clamp(100, 300)
    }
    /// So viele echte Punkte sind hundert des Fensters.
    pub unsafe fn percent(&self, dc: u64) -> i32 {
        match (self.percent, self.draw) {
            (Some(percent), Some(_)) => percent(dc).clamp(50, 400),
            _ => 100,
        }
    }
    pub unsafe fn draw(&self, dc: u64, area: &Rect, pixels: &[u32], width: i32, height: i32) -> bool {
        self.draw.map(|draw| draw(dc, area, pixels.as_ptr(), width, height)).is_some()
    }
    pub unsafe fn state(&self) -> State {
        let (utc, home) = (utc(), home());
        let mut state = State::new(0, PLACES[home].zone().to_local(utc) / 10_000_000, utc, tick(), home);
        state.towns = read_file(TOWNS).or_else(|| read_file(&beside("Orte.txt"))).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
        if let Some(text) = read_file(&place(CITIES)) {
            state.read(&String::from_utf8_lossy(&text));
        }
        let mut fresh = Host { rings: false, ..*self };
        state.helps = fresh.is_nyu();
        if fresh.timers.is_none() {
            state.now = utc / 10_000;
            let clock = read_file(&place(CLOCK)).map_or(Clock::NEW, |text| Clock::read(&String::from_utf8_lossy(&text)));
            state.load(clock);
        } else {
            fresh.look(&mut state, true);
        }
        state
    }
    /// Stellt die Zeit neu und holt von Zeit zu Zeit den Stand.
    pub unsafe fn look(&mut self, state: &mut State, whole: bool) {
        let (tick, utc) = (tick(), utc());
        if whole {
            state.home = home();
        }
        let wall = PLACES[state.home].zone().to_local(utc) / 10_000_000;
        let Some(timers) = self.timers else {
            // Ohne Kernel laufen die Timer nach der Uhrzeit, so stimmen sie auch nach einem Neustart.
            return state.set_time(utc / 10_000, wall, utc, tick);
        };
        if whole || tick >= self.looked + FRESH {
            self.looked = tick;
            if let Some(text) = list(timers) {
                let (head, rest) = text.split_once('\n').unwrap_or((&text, ""));
                if let Some(now) = head.split('\t').nth(1).and_then(|now| now.parse::<i64>().ok()) {
                    let ahead = now - tick as i64;
                    // Der Aufruf selbst dauert unterschiedlich lange, davon soll nichts wackeln.
                    if (ahead - self.ahead).abs() > 20 {
                        self.ahead = ahead;
                    }
                }
                state.set_time((tick as i64 + self.ahead).max(0) as u64, wall, utc, tick);
                return state.load(Clock::read(rest));
            }
        }
        state.set_time((tick as i64 + self.ahead).max(0) as u64, wall, utc, tick);
    }
    /// Gibt einen Auftrag weiter. In `state` ist er schon ausgeführt.
    pub unsafe fn order(&mut self, state: &mut State, order: &str) {
        let Some(timers) = self.timers else {
            write_file(&place(CLOCK), state.clock.write().as_bytes());
            return;
        };
        let mut id = 0;
        if timers(order.as_ptr(), order.len() as u32, null_mut(), 0, &mut id) < 0 {
            state.exported("Das ging gerade nicht");
        }
        self.look(state, true);
    }
    /// Unter Windows klingelt dieses Programm selbst. Liefert, ob gerade etwas angefangen hat.
    pub unsafe fn rings(&mut self, state: &mut State) -> bool {
        if self.timers.is_some() {
            return false;
        }
        let new = state.clock.tick(state.now, state.wall);
        // Eine Runde oder eine Pause ist um. Dafür springt nichts nach vorn, es ist nur kurz zu hören.
        let turned = state.clock.focus.tick(state.now, state.wall);
        if turned && !self.rings {
            play("Fertig", false);
        }
        if turned || !new.is_empty() {
            write_file(&place(CLOCK), state.clock.write().as_bytes());
        }
        let alarm = state.clock.alarms.iter().find(|alarm| alarm.rings.is_some());
        let over = state.clock.timers.iter().any(|timer| matches!(timer.run, Run::Over(_)));
        let should = alarm.is_some() || over;
        if should && (!self.rings || !new.is_empty()) {
            play(&alarm.map_or("Fertig".to_string(), |alarm| if alarm.sound.is_empty() { "Notification.Looping.Alarm".into() } else { alarm.sound.clone() }), true);
        } else if self.rings && !should {
            play("", false);
        }
        self.rings = should;
        !new.is_empty()
    }
}
const TOWNS: &str = r"C:\Windows\Orte.txt";
unsafe fn list(timers: Timers) -> Option<String> {
    let (mut buffer, mut length) = (vec![0u8; 4096], 0u32);
    for _ in 0..3 {
        let status = timers(null(), 0, buffer.as_mut_ptr(), buffer.len() as u32, &mut length);
        if status >= 0 {
            buffer.truncate(length as usize);
            return String::from_utf8(buffer).ok();
        }
        if length as usize <= buffer.len() {
            return None;
        }
        buffer.resize(length as usize + 256, 0);
    }
    None
}
/// Stufe wie in `grafik::shade`. Unter Windows gibt es nur hell und dunkel, und die eigenen Funktionen von NyuOS fehlen dort.
pub unsafe fn shade() -> u32 {
    if let (Some(join), Some(own)) = (optional::<unsafe extern "system" fn()>("user32.dll", c"NyuUseShade"), optional::<unsafe extern "system" fn() -> u32>("user32.dll", c"NyuShade")) {
        join();
        return own();
    }
    let (mut light, mut size) = (1u32, 4u32);
    // HKEY_CURRENT_USER, RRF_RT_REG_DWORD
    let failed = RegGetValueW(0x8000_0001, wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(), wide("AppsUseLightTheme").as_ptr(), 0x10,
        null_mut(), (&raw mut light).cast(), &mut size);
    if failed == 0 && light == 0 { grafik::shade::DARK } else { 0 }
}
/// Die Farbe des Benutzers, wenn er eine gewählt hat. Windows merkt sie sich mit Rot ganz hinten.
pub unsafe fn tint() -> Option<u32> {
    if let Some(own) = optional::<unsafe extern "system" fn() -> u32>("user32.dll", c"NyuTint") {
        return Some(own()).filter(|&tint| tint != 0).map(|tint| tint & 0xff_ffff);
    }
    let (mut color, mut size) = (0u32, 4u32);
    let failed = RegGetValueW(0x8000_0001, wide(r"Software\Microsoft\Windows\DWM").as_ptr(), wide("AccentColor").as_ptr(), 0x10, null_mut(), (&raw mut color).cast(), &mut size);
    (failed == 0).then(|| color.swap_bytes() >> 8)
}
/// Spielt einen Ton, leer ist Stille. `on` = immer wieder
pub unsafe fn play(sound: &str, on: bool) {
    PlaySoundW(null(), 0, 0);
    if sound.is_empty() {
        return;
    }
    let looped = if on { 8 } else { 0 };
    let file = match sounds::FILES.iter().find(|file| file.0 == sound) {
        Some(file) => format!(r"{}\{}.wav", sounds::MEDIA, file.1),
        None => sound.into(),
    };
    // SND_FILENAME, SND_ASYNC, SND_NODEFAULT. Gibt es ihn nicht, dann so, wie Windows ihn nennt (SND_ALIAS).
    if PlaySoundW(wide(&file).as_ptr(), 0, 0x2_0003 | looped) == 0 {
        PlaySoundW(wide(if sound == "Fertig" { "Notification.Looping.Alarm" } else { sound }).as_ptr(), 0, 0x1_0001 | looped);
    }
}

/// Spielt eine WAV-Datei aus dem Speicher: SND_MEMORY, SND_ASYNC, SND_NODEFAULT
pub unsafe fn play_bytes(bytes: &[u8]) {
    PlaySoundW(bytes.as_ptr().cast(), 0, 7);
}
/// Legt den fertigen Klang zu den eigenen. Heißt schon einer so, bekommt er eine Nummer, denn den alten benutzt vielleicht noch ein Anlass.
pub unsafe fn keep_sound(bytes: &[u8], name: &str) -> Option<String> {
    let folder = format!(r"{}\NyuOS\Klänge", variable("APPDATA"));
    let path = (1..1000).map(|number| if number == 1 { format!(r"{folder}\{name}.wav") } else { format!(r"{folder}\{name} {number}.wav") })
        .find(|path| read_whole(path, 1 << 28).is_none_or(|old| old == bytes))?;
    write_file(&path, bytes).then_some(path)
}
/// Trägt ihn für diese Anlässe ein. Das macht „Einstellungen“ ohne sein Fenster, und ein offenes zeigt es gleich.
pub unsafe fn use_sound(path: &str, events: &[usize]) -> bool {
    let keys: Vec<&str> = events.iter().filter_map(|&at| sounds::EVENTS.get(at)).map(|event| event.key).collect();
    let program = beside("Einstellungen.exe");
    let mut line = wide(&format!("\"{program}\" /klang {} {path}", keys.join(",")));
    let mut made = Started::default();
    if CreateProcessW(wide(&program).as_ptr(), line.as_mut_ptr(), 0, 0, 0, 0, 0, null(), &Startup::EMPTY, &mut made) == 0 {
        return false;
    }
    let mut code = 1;
    let good = WaitForSingleObject(made.process as u64, 10_000) == 0 && GetExitCodeProcess(made.process as u64, &mut code) != 0 && code == 0;
    CloseHandle(made.process as u64);
    CloseHandle(made.thread as u64);
    good
}

unsafe fn variable(name: &str) -> String {
    let mut text = [0u16; 512];
    let length = GetEnvironmentVariableW(wide(name).as_ptr(), text.as_mut_ptr(), 512) as usize;
    String::from_utf16_lossy(&text[..if length < 512 { length } else { 0 }])
}
/// Eigene Dateien dieses Programms
pub unsafe fn place(name: &str) -> String {
    format!(r"{}\NyuOS\Uhr\{name}", variable("LOCALAPPDATA"))
}
unsafe fn beside(name: &str) -> String {
    let mut path = [0u16; 512];
    GetModuleFileNameW(0, path.as_mut_ptr(), 511);
    let path = String::from_utf16_lossy(slice(path.as_ptr()));
    format!(r"{}\{name}", path.rsplit_once('\\').map_or("", |parts| parts.0))
}
unsafe fn read_file(path: &str) -> Option<Vec<u8>> {
    // Größer ist keine der eigenen Dateien, das wäre dann etwas anderes.
    read_whole(path, 1 << 24)
}
pub unsafe fn read_whole(path: &str, most: u64) -> Option<Vec<u8>> {
    let file = CreateFileW(wide(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == u64::MAX {
        return None;
    }
    let mut size = 0u64;
    let mut data = Vec::new();
    let mut good = GetFileSizeEx(file, (&raw mut size).cast()) != 0 && size < most && data.try_reserve_exact(size as usize).is_ok();
    if good {
        data.resize(size as usize, 0u8);
        let mut count = 0;
        good = ReadFile(file, data.as_mut_ptr(), size as u32, &mut count, 0) != 0 && count == size as u32;
    }
    CloseHandle(file);
    good.then_some(data)
}
/// Schreibt erst daneben und tauscht dann, so bleibt nie eine halbe Datei zurück.
pub unsafe fn write_file(path: &str, data: &[u8]) -> bool {
    for (at, _) in path.match_indices('\\').skip(1) {
        CreateDirectoryW(wide(&path[..at]).as_ptr(), 0);
    }
    let spare = wide(&format!("{path}.neu"));
    let file = CreateFileW(spare.as_ptr(), 0x4000_0000, 0, 0, 2, 0x80, 0);
    if file == u64::MAX {
        return false;
    }
    let mut count = 0;
    let good = WriteFile(file, data.as_ptr(), data.len() as u32, &mut count, 0) != 0 && count as usize == data.len();
    CloseHandle(file);
    // MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH
    good && MoveFileExW(spare.as_ptr(), wide(path).as_ptr(), 9) != 0
}
/// Fragt nach einer Datei, mit `ending` nach einer neuen.
pub unsafe fn ask_file(window: u64, caption: &str, filter: &str, name: &str, ending: Option<&str>) -> Option<String> {
    let mut file = [0u16; 1024];
    file.iter_mut().zip(name.encode_utf16()).for_each(|(to, from)| *to = from);
    let folder = wide(&format!(r"{}\{}", variable("USERPROFILE"), if ending.is_some() { "Documents" } else { "Music" }));
    let (filter, caption, extra) = (wide(filter), wide(caption), wide(ending.unwrap_or("")));
    // OFN_PATHMUSTEXIST, OFN_HIDEREADONLY, dazu OFN_OVERWRITEPROMPT oder OFN_FILEMUSTEXIST
    let flags = 0x804 | if ending.is_some() { 2 } else { 0x1000 };
    let mut request = Request { size: size_of::<Request>() as u32, owner: window, instance: 0, filter: filter.as_ptr(), custom: 0, custom_size: 0, filter_index: 1,
        file: file.as_mut_ptr(), file_size: 1024, title: [0; 2], folder: folder.as_ptr(), caption: caption.as_ptr(), flags, offsets: 0, ending: extra.as_ptr(), rest: [0; 5] };
    let good = if ending.is_some() { GetSaveFileNameW(&mut request) } else { GetOpenFileNameW(&mut request) };
    (good != 0).then(|| String::from_utf16_lossy(slice(file.as_ptr())))
}
const USER: u64 = 0xffff_ffff_8000_0001;
/// Hier legt der Kernel jeden Tag der Zeiterfassung und des Wohlbefindens ab, dahinter steht sein Datum, siehe `shell::memory`.
const TIMES: &str = r"Software\NyuOS\Uhr";
const TIMES_VALUE: &str = "Zeiten ";
const CARE_VALUE: &str = "Wohl ";

unsafe fn read_day(kind: &str, date: u64) -> Option<Vec<String>> {
    let (key, name, mut size) = (wide(TIMES), wide(&format!("{kind}{date}")), 0);
    // RRF_RT_REG_MULTI_SZ
    let get = |data: *mut u8, size: &mut u32| RegGetValueW(USER, key.as_ptr(), name.as_ptr(), 0x20, null_mut(), data, size);
    if get(null_mut(), &mut size) != 0 {
        return None;
    }
    // Zwischen den beiden Fragen kann etwas dazukommen.
    let mut text = vec![0u16; size as usize / 2 + 1024];
    size = 2 * text.len() as u32;
    if get(text.as_mut_ptr().cast(), &mut size) != 0 {
        return None;
    }
    Some(text[..size as usize / 2].split(|&unit| unit == 0).filter(|line| !line.is_empty()).map(String::from_utf16_lossy).collect())
}
/// Die Tage von hier bis da, an denen etwas gezählt wurde
pub unsafe fn days(first: u64, last: u64) -> Vec<(u64, Day)> {
    (first..=last).filter_map(|date| Some((date, Day::read(read_day(TIMES_VALUE, date)?.iter().map(String::as_str))))).collect()
}
/// Dasselbe für „Wohlbefinden“
pub unsafe fn care_days(first: u64, last: u64) -> Vec<(u64, care::Day)> {
    (first..=last).filter_map(|date| Some((date, care::Day::read(read_day(CARE_VALUE, date)?.iter().map(String::as_str))))).collect()
}
/// Löscht alle Tage dieses Programms. Den laufenden vergisst der Kernel.
pub unsafe fn forget_days() -> bool {
    let mut key = 0;
    // KEY_QUERY_VALUE, KEY_SET_VALUE
    if RegOpenKeyExW(USER, wide(TIMES).as_ptr(), 0, 3, &mut key) != 0 {
        return true;
    }
    let key = key as u64;
    let mut names = Vec::new();
    for index in 0.. {
        let (mut name, mut length) = ([0u16; 256], 256);
        if RegEnumValueW(key, index, name.as_mut_ptr(), &mut length, 0, null_mut(), null_mut(), null_mut()) != 0 {
            break;
        }
        names.push(String::from_utf16_lossy(&name[..(length as usize).min(256)]));
    }
    let good = names.iter().filter(|name| name.starts_with(if crate::CARE { CARE_VALUE } else { TIMES_VALUE })).all(|name| RegDeleteValueW(key, wide(name).as_ptr()) == 0);
    RegCloseKey(key);
    good
}
/// Das Symbol eines Programms. Einmal auf Schwarz und einmal auf Weiß gemalt, ergibt der Unterschied, wie stark jeder Punkt deckt.
/// So ist es gleich, ob das System die Deckkraft selbst mitschreibt.
pub unsafe fn icon(path: &str) -> Vec<u32> {
    const SIDE: i32 = zifferblatt::book::PICTURE;
    let mut icon = 0;
    if path.is_empty() || PrivateExtractIconsW(wide(path).as_ptr(), 0, SIDE, SIDE, &mut icon, null_mut(), 1, 0) != 1 || icon == 0 {
        return Vec::new();
    }
    let (icon, dc) = (icon as u64, CreateCompatibleDC(0));
    let info = [40, SIDE as u32, -SIDE as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
    let mut bits = 0;
    let bitmap = CreateDIBSection(dc, &info, 0, &mut bits, 0, 0);
    let mut pictures = [0, 0xff_ffff].map(|_| Vec::new());
    if bitmap != 0 && bits != 0 {
        let old = SelectObject(dc, bitmap);
        let pixels = core::slice::from_raw_parts_mut(bits as usize as *mut u32, (SIDE * SIDE) as usize);
        for (picture, ground) in pictures.iter_mut().zip([0, 0xff_ffff]) {
            pixels.fill(ground);
            DrawIconEx(dc, 0, 0, icon, SIDE, SIDE, 0, 0, 3);
            GdiFlush();
            *picture = pixels.to_vec();
        }
        SelectObject(dc, old);
    }
    if bitmap != 0 {
        DeleteObject(bitmap);
    }
    DeleteDC(dc);
    DestroyIcon(icon);
    let [black, white] = pictures;
    black.iter().zip(&white).map(|(black, white)| {
        let part = |pixel: &u32, shift: u32| pixel >> shift & 255;
        let gone = (part(white, 8).saturating_sub(part(black, 8))).min(255);
        let cover = 255 - gone;
        if cover == 0 { 0 } else { [16, 8, 0].iter().fold(cover, |all, &shift| all << 8 | (part(black, shift) * 255 / cover).min(255)) }
    }).collect()
}
pub unsafe fn copy(window: u64, text: &str) -> bool {
    let text = wide(text);
    if OpenClipboard(window) == 0 {
        return false;
    }
    EmptyClipboard();
    // GMEM_MOVEABLE, CF_UNICODETEXT
    let block = GlobalAlloc(2, text.len() * 2);
    let to = GlobalLock(block);
    let mut good = !to.is_null();
    if good {
        to.copy_from_nonoverlapping(text.as_ptr(), text.len());
        GlobalUnlock(block);
        good = SetClipboardData(13, block) != 0;
    }
    if !good && block != 0 {
        GlobalFree(block);
    }
    CloseClipboard();
    good
}
pub unsafe fn paste(window: u64) -> String {
    let mut found = String::new();
    if OpenClipboard(window) == 0 {
        return found;
    }
    let block = GetClipboardData(13);
    let text = if block != 0 { GlobalLock(block) } else { null_mut() };
    if !text.is_null() {
        found = String::from_utf16_lossy(slice(text));
        GlobalUnlock(block);
    }
    CloseClipboard();
    found
}
