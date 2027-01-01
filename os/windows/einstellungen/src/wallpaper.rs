// SPDX-License-Identifier: GPL-2.0-or-later
//! Hintergrundbild: gezeichnete, mitgelieferte und eigene. Der Kernel bekommt fertige Punkte, Bilddateien liest er nie.
use crate::store;
use crate::fetch::{fetch, Preview};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use client::{kernel32::*, Found, NO_HANDLE};
use grafik::{jpeg, png, png::Picture, Canvas, Color, Scale, Surface, RINGS};
use gui::{wide, NyuPercent, PostMessageW};
use nt::option::{SHADE_KEEPS_PICTURE, WALLPAPER_EVENING, WALLPAPER_PAIR, WALLPAPER_SCENE, WALLPAPER_SCENE_AT};
use nt::window::{mode_other, INFO_WORDS, MODE_KEEP, MODE_OUTPUT, MODE_PLACE, MODE_WORDS, MOST_SCREENS, SCREEN_WORDS, TINTED};

nt::calls!(#[link(name = "ntdll", kind = "raw-dylib")]);
const KEY: &str = r"Software\NyuOS\Darstellung";
const VALUE: &str = "Hintergrund";
/// Das Bild für den Abend. Leer oder nicht da: Ein Ring nimmt seine Nachtfassung, alles andere wird nur dunkler.
const EVENING: &str = "HintergrundAbends";
const FOLDER: &str = r"C:\Windows\Bilder";
/// Eigene Bilder in diesem Ordner des Benutzers stehen mit zur Auswahl.
const OWN: &str = "Wallpaper";
const ENDINGS: [&str; 5] = ["png", "jpg", "jpeg", "jfif", "jpe"];
/// Gewünschte Größe in Prozent, 0 = wie empfohlen
const SIZE: &str = "Skalierung";
const COLOR: &str = "Farbe";
const TINT: &str = "Einfaerben";
const FROM_PICTURE: &str = "FarbeAusBild";
/// Zur Auswahl, die erste gilt beim ersten Einschalten.
pub const SWATCHES: [u32; 8] = [0xe8628f, 0xd9534f, 0xe58a2b, 0x1f9d76, 0x1597a5, 0x2f8fe0, 0x8a5ce6, 0x5f5d66];
pub const UNREADABLE: &str = "Dieses Bild lässt sich nicht lesen. Es muss eine PNG- oder JPEG-Datei mit höchstens 8192 Punkten je Seite sein.";
/// Größere Bilder liest es nicht.
const MOST_SIDE: u32 = 8192;
pub const MOST_BYTES: u64 = 256 << 20;

/// Was in der Registry steht: der Schlüssel eines gezeichneten oder der Pfad eines Bilds
pub fn chosen() -> String {
    store::text(KEY, VALUE).unwrap_or_else(|| RINGS[0].key.into())
}
/// Das eigene Bild für den Abend
pub fn evening() -> Option<String> {
    store::text(KEY, EVENING).filter(|key| !key.is_empty())
}
/// Was für den Abend gewählt ist, oder was von selbst dazugehört
pub fn evening_choice(choice: &str) -> Option<String> {
    evening().or_else(|| grafik::evening(choice).map(|ring| ring.key.into()))
}
/// Wohin dieses Bild übergeht, wenn es dunkel wird
pub fn evening_of(choice: &str) -> Option<String> {
    let night = |key: &str| Series::of(key).map(|series| series.at(0));
    night(choice).or_else(|| evening_choice(choice).map(|key| night(&key).unwrap_or(key)))
}
/// Fünf Bilder vom selben Ort, die mit der Sonne wandern. Sie liegen zusammen in einem Ordner, der so heißt wie der Ort. Gewählt ist immer `tag`.
pub struct Series<'a> {
    folder: &'a str,
    ending: &'a str,
}
/// In dieser Reihenfolge zählt `nt::sun::scene`.
const SCENES: [&str; nt::sun::SCENES] = ["nacht", "morgen", "tag", "abend", "daemmerung"];
impl<'a> Series<'a> {
    pub fn of(key: &'a str) -> Option<Self> {
        let (folder, file) = key.rsplit_once('\\')?;
        let (name, ending) = file.rsplit_once('.')?;
        let series = Series { folder, ending };
        let is_there = |at: usize| unsafe { GetFileAttributesW(wide(&series.at(at)).as_ptr()) } & 0x10 == 0;
        (name.eq_ignore_ascii_case(SCENES[2]) && (0..SCENES.len()).all(is_there)).then_some(series)
    }
    pub fn at(&self, scene: usize) -> String {
        format!(r"{}\{}.{}", self.folder, SCENES[scene], self.ending)
    }
    /// Where the five would be in this folder
    pub fn paths(folder: &str, ending: &str) -> [String; nt::sun::SCENES] {
        core::array::from_fn(|scene| Series { folder, ending }.at(scene))
    }
    fn name(&self) -> String {
        self.folder.rsplit('\\').next().unwrap_or(self.folder).into()
    }
}
/// Von wem die mitgelieferten Aufnahmen sind, und seine Webseite
pub const AUTHOR: [&str; 2] = ["Lorin Vinzenz", "https://minifyx.de"];
pub fn has_author(key: &str) -> bool {
    const SHIPPED: &str = r"C:\Windows\Bilder\";
    key.get(..SHIPPED.len()).is_some_and(|start| start.eq_ignore_ascii_case(SHIPPED)) && Series::of(key).is_some()
}
/// Welche beiden jetzt dran sind und wie viel vom zweiten zu sehen ist
pub fn scene() -> (usize, usize, u32) {
    if screen()[27] & SHADE_KEEPS_PICTURE != 0 {
        return (nt::sun::NOON as usize, nt::sun::NOON as usize, 0);
    }
    let (place, now) = unsafe { crate::clock::here() };
    let (from, to, share) = nt::sun::scene(place, now);
    (from as usize, to as usize, share)
}
/// Der Schreibtisch braucht die nächsten beiden. Wandert der Hintergrund gar nicht, ist nichts zu tun.
pub fn follow_sun() -> bool {
    let chosen = chosen();
    Series::of(&chosen).is_none() || show(&chosen).is_ok()
}
/// Nimmt dieses Bild für den Abend, `None` für keins.
pub fn choose_evening(choice: Option<&str>) -> Result<(), &'static str> {
    let old = evening().unwrap_or_default();
    if !store::set_text(KEY, EVENING, choice.unwrap_or("")) {
        return Err("Das ließ sich nicht merken.");
    }
    show(&chosen()).inspect_err(|_| {
        store::set_text(KEY, EVENING, &old);
    })
}
fn number(name: &str) -> Option<u32> {
    store::number(KEY, name)
}
fn store_number(name: &str, value: u32) -> bool {
    store::set_number(KEY, name, value)
}

pub fn read_file(path: &str) -> Option<Vec<u8>> {
    unsafe {
        let file = CreateFileW(wide(path).as_ptr(), 0x8000_0000, 1, 0, 3, 0, 0);
        if file == NO_HANDLE {
            return None;
        }
        let (mut size, mut count, mut bytes) = (0, 0, Vec::new());
        let fits = GetFileSizeEx(file, &mut size) != 0 && size <= MOST_BYTES && bytes.try_reserve_exact(size as usize).is_ok();
        let read = fits && {
            bytes.resize(size as usize, 0);
            ReadFile(file, bytes.as_mut_ptr(), size as u32, &mut count, 0) != 0 && u64::from(count) == size
        };
        CloseHandle(file);
        read.then_some(bytes)
    }
}
/// In dieser Größe. `None`, wenn es kein lesbares Bild ist
pub fn picture(choice: &str, width: i32, height: i32) -> Option<Vec<Color>> {
    if let Some(ring) = RINGS.iter().find(|ring| ring.key == choice) {
        let mut image = Surface::new(width, height, 0)?;
        grafik::wallpaper(&mut Canvas::new(&mut image), width, height, ring);
        return Some((0..height).flat_map(|y| image.read(y)).copied().collect());
    }
    // Es zählt der Inhalt, nicht die Endung.
    let bytes = read_file(choice)?;
    let found = if jpeg::is_jpeg(&bytes) { jpeg::read_up_to(&bytes, MOST_SIDE) } else { png::read_up_to(&bytes, MOST_SIDE) }?;
    drop(bytes);
    Some(grafik::cover(&found, width, height))
}
pub fn screen() -> [u32; INFO_WORDS] {
    let mut info = [0; INFO_WORDS];
    unsafe { NtUserGetDesktopInfo(&mut info) };
    info
}
/// So fein wie der Bildschirm, auf dem die Einstellungen liegen
pub fn scale() -> Scale {
    Scale::new(unsafe { NyuPercent(0) })
}
/// Wendet an, was der Benutzer gewählt hat. Passt es nicht zu diesem Bildschirm, bleibt es beim Vorschlag.
pub fn apply_scale() {
    let _ = crate::inches::restore();
}
/// Größe des Hauptbildschirms, wenn der Benutzer selbst eine gewählt hat
pub fn own_scale() -> Option<u32> {
    number(SIZE).filter(|&percent| percent != 0)
}
/// Die gewählte, sonst die empfohlene
pub fn wanted_scale() -> i32 {
    own_scale().unwrap_or(screen()[18]) as i32
}
/// Breite und Höhe, vom Benutzer gewählt, sonst fehlen sie.
const MODE: [&str; 2] = ["Breite", "Hoehe"];
/// Dasselbe für die weiteren Bildschirme, dahinter steht die Nummer des Ausgangs, von 2 an.
const OTHER: [&str; 3] = ["Breite", "Hoehe", "Lage"];
/// Stellt die gewählte Auflösung ein. Das kommt zuerst, denn Größe und Bilder richten sich danach.
pub fn apply_mode() {
    let [width, height] = MODE.map(|name| number(name).unwrap_or(0));
    unsafe { NyuSetMode(width, height, MODE_KEEP) };
    for output in 1..MOST_SCREENS {
        let [width, height, side] = OTHER.map(|name| number(&format!("{name}{}", output + 1)).unwrap_or(0));
        let output = output as u32;
        unsafe {
            NyuSetMode(side, output, MODE_PLACE);
            NyuSetMode(width, height, MODE_KEEP | output << MODE_OUTPUT);
        }
    }
}
/// Stellt eine Auflösung ein und merkt sie sich. Beides 0 = die von Haus aus, beides 1 = folgt dem Bildschirm
pub fn set_mode([width, height]: [u32; 2]) -> bool {
    unsafe { NyuSetMode(width, height, MODE_KEEP) == nt::Status::SUCCESS && remember_mode() }
}
pub fn remember_mode() -> bool {
    let mut state = [0; MODE_WORDS];
    unsafe { NyuQueryMode(&mut state) };
    let wish = [state[5], state[6]];
    // Wer nie etwas gewählt hat, braucht keinen Eintrag.
    let keep = |name: &str, value: u32| number(name).unwrap_or(0) == value || store_number(name, value);
    let others = (1..MOST_SCREENS).all(|output| OTHER.iter().zip(&state[mode_other(output) + 2..]).all(|(name, &value)| keep(&format!("{name}{}", output + 1), value)));
    MODE.into_iter().zip(wish).all(|(name, value)| keep(name, value)) && others
}
/// Farbe zum Einfärben, und ob es an ist. Von sich aus ist es aus.
pub fn tint() -> (u32, bool) {
    (number(COLOR).map_or(SWATCHES[0], |color| color & 0xff_ffff), number(TINT) == Some(1))
}
pub fn set_tint(color: u32, on: bool) -> Result<(), &'static str> {
    if unsafe { NyuSetTint(if on { TINTED | color } else { 0 }) } != nt::Status::SUCCESS {
        return Err("Die Farbe lässt sich gerade nicht ändern.");
    }
    if store_number(COLOR, color) && store_number(TINT, on.into()) { Ok(()) } else { Err("Die Farbe gilt, ließ sich aber nicht merken. Nach einem Neustart ist wieder die alte da.") }
}
/// Kommt die Farbe aus dem Hintergrundbild?
pub fn is_from_picture() -> bool {
    number(FROM_PICTURE) == Some(1)
}
/// Nimmt sie von jetzt an daher oder lässt sie so, wie sie gerade ist.
pub fn from_picture(on: bool) -> Result<(), &'static str> {
    if is_from_picture() != on && !store_number(FROM_PICTURE, on.into()) {
        return Err("Das ließ sich nicht merken.");
    }
    if on { take_color() } else { Ok(()) }
}
fn take_color() -> Result<(), &'static str> {
    // Dafür reicht es klein.
    let color = grafik::liveliest(&picture(&chosen(), 320, 180).ok_or(UNREADABLE)?);
    // Ohne eine kräftige Farbe im Bild bleibt es bei Grau.
    set_tint(color.unwrap_or(SWATCHES[SWATCHES.len() - 1]), true)
}
pub fn apply_tint() {
    if let (color, true) = tint() {
        unsafe { NyuSetTint(TINTED | color) };
    }
}
/// Nächste Stufe, die auf den Bildschirm passt
pub fn step(info: &[u32; INFO_WORDS], up: bool) -> Option<i32> {
    let now = info[7] as i32;
    let mut steps = crate::inches::steps(&crate::inches::monitors(), 0).into_iter();
    if up { steps.find(|&percent| percent > now) } else { steps.rfind(|&percent| percent < now) }
}
pub fn resize(up: bool) -> Result<(), &'static str> {
    step(&screen(), up).map_or(Ok(()), |percent| set_scale(percent as u32))
}
/// Stellt die Größe ein und merkt sie sich. 0 nimmt die empfohlene.
pub fn set_scale(percent: u32) -> Result<(), &'static str> {
    match unsafe { NyuSetScale(percent) } {
        nt::Status::SUCCESS => {}
        nt::Status::NO_MEMORY => return Err("Dafür reicht der Speicher nicht."),
        _ => return Err("Die Größe lässt sich gerade nicht ändern."),
    }
    let kept = store_number(SIZE, if percent == screen()[18] { 0 } else { percent });
    crate::inches::apply()?;
    if kept { Ok(()) } else { Err("Die Größe gilt, ließ sich aber nicht merken. Nach einem Neustart ist wieder die alte da.") }
}
/// Legt es hinter alle Fenster.
pub fn show(choice: &str) -> Result<(), &'static str> {
    let mut list = [[0; SCREEN_WORDS]; MOST_SCREENS];
    unsafe { NyuQueryScreens(&mut list) };
    // Für jede Größe einmal, der Kernel legt es auf alle Bildschirme, die so groß sind.
    let mut sizes: Vec<(i32, i32)> = list.iter().map(|entry| (entry[8], entry[9])).filter(|size| size.0 > 0).collect();
    sizes.sort();
    sizes.dedup();
    let mut shown = Err("Das Hintergrundbild lässt sich gerade nicht ändern.");
    let series = Series::of(choice).map(|series| (series, scene()));
    for (width, height) in sizes {
        if let Some((series, (from, to, _))) = &series {
            // Beide kommen auf einmal an, der Kernel wartet auf das zweite.
            let pair = from != to && show_sized(&series.at(*to), width, height, WALLPAPER_EVENING | WALLPAPER_SCENE, [*from, *to]).is_ok();
            shown = show_sized(&series.at(*from), width, height, WALLPAPER_SCENE | if pair { WALLPAPER_PAIR } else { 0 }, [*from, if pair { *to } else { *from }]);
            if shown.is_err() {
                break;
            }
            continue;
        }
        // Fehlt das Bild für den Abend oder reicht der Speicher nicht, geht es auch ohne.
        let pair = evening_of(choice).is_some_and(|evening| show_sized(&evening, width, height, WALLPAPER_EVENING, [0; 2]).is_ok());
        shown = show_sized(choice, width, height, if pair { WALLPAPER_PAIR } else { 0 }, [0; 2]);
        if shown.is_err() {
            break;
        }
    }
    shown
}
fn show_sized(choice: &str, width: i32, height: i32, kind: u32, scene: [usize; 2]) -> Result<(), &'static str> {
    let pixels = picture(choice, width, height).ok_or(UNREADABLE)?;
    match unsafe { NyuSetWallpaper(pixels.as_ptr(), width as u32 | kind, height as u32 | ((scene[0] | scene[1] << 4) as u32) << WALLPAPER_SCENE_AT) } {
        nt::Status::SUCCESS => Ok(()),
        nt::Status::NO_MEMORY => Err("Für das Bild reicht der Speicher nicht."),
        _ => Err("Das Hintergrundbild lässt sich gerade nicht ändern."),
    }
}
/// Zeigt es und merkt es sich für den nächsten Start.
pub fn choose(choice: &str) -> Result<(), &'static str> {
    show(choice)?;
    let kept = store::set_text(KEY, VALUE, choice);
    crate::lock::follow();
    if kept && is_from_picture() && tint().1 {
        take_color()?;
    }
    if kept { Ok(()) } else { Err("Das Bild ist da, ließ sich aber nicht merken. Nach einem Neustart ist wieder das alte zu sehen.") }
}

/// Eines zur Auswahl
pub struct Choice {
    pub key: String,
    pub name: String,
    /// Zeit der letzten Änderung und Größe der Datei. Ist beides gleich, ist es noch dasselbe Bild.
    pub stamp: (u64, u64),
    /// Seit wann es da ist. Eine Kopie behält die Zeit der Änderung, neu ist sie trotzdem.
    since: u64,
    /// Nicht von NyuOS
    pub own: bool,
    /// Liegt im eigenen Ordner und lässt sich umbenennen.
    pub movable: bool,
}
/// Der Ordner für eigene Hintergründe, wenn es ihn gibt
pub fn own_folder() -> Option<String> {
    own_path().filter(|path| {
        let attributes = unsafe { GetFileAttributesW(wide(path).as_ptr()) };
        attributes != u32::MAX && attributes & 0x10 != 0
    })
}
/// Legt ihn an, wenn ihn jemand gelöscht hat.
pub fn make_own_folder() -> Option<String> {
    unsafe { CreateDirectoryW(wide(&own_path()?).as_ptr(), 0) };
    own_folder()
}
fn own_path() -> Option<String> {
    let mut home = [0u16; 300];
    let length = unsafe { GetEnvironmentVariableW(wide("USERPROFILE").as_ptr(), home.as_mut_ptr(), 300) } as usize;
    (length > 0).then(|| Some(format!(r"{}\{OWN}", String::from_utf16_lossy(home.get(..length)?))))?
}
/// Nach der Endung, ob es sich lesen lässt, zeigt erst die Vorschau.
pub fn is_picture(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, ending)| ENDINGS.iter().any(|one| ending.eq_ignore_ascii_case(one)))
}
/// Eine Datei heißt jetzt anders. Ist sie das Hintergrundbild, gilt das beim nächsten Start auch.
pub fn moved(old: &str, new: &str) -> bool {
    let follow = |now: bool, name: &str| !now || store::set_text(KEY, name, new);
    follow(chosen().eq_ignore_ascii_case(old), VALUE) && follow(evening().is_some_and(|key| key.eq_ignore_ascii_case(old)), EVENING)
}
/// So heißt ein Bild in der Auswahl.
pub fn name(key: &str) -> String {
    RINGS.iter().find(|ring| ring.key == key).map(|ring| ring.name.into()).or_else(|| Series::of(key).map(|series| series.name()))
        .unwrap_or_else(|| title(key.rsplit('\\').next().unwrap_or(key)))
}
/// Bilder in einem Ordner. Angesehen wird nur der Name, lesen muss sie erst die Vorschau.
fn pictures(folder: &str, own: bool) -> Vec<Choice> {
    pictures_like(&format!(r"{folder}\*"), own)
}
fn pictures_like(pattern: &str, own: bool) -> Vec<Choice> {
    let folder = pattern.rsplit_once('\\').map_or("", |parts| parts.0);
    let mut found = Vec::new();
    unsafe {
        let mut data = Found::EMPTY;
        let search = FindFirstFileW(wide(pattern).as_ptr(), &mut data);
        while search != NO_HANDLE {
            let file = String::from_utf16_lossy(data.name());
            // Ein Ordner mit fünf Bildern vom selben Ort zählt als eines.
            if data.attributes & 0x12 == 0x10 && file != "." && file != ".." {
                let day = ["jpg", "png"].map(|ending| format!(r"{folder}\{file}\{}.{ending}", SCENES[2])).into_iter().find(|key| Series::of(key).is_some());
                if let Some(mut choice) = day.and_then(|key| pictures_like(&key, own).pop()) {
                    (choice.name, choice.movable) = (file.clone(), false);
                    found.push(choice);
                }
            }
            // Ordner und Verstecktes nicht
            if data.attributes & 0x12 == 0 && is_picture(&file) {
                let long = |low: u32, high: u32| u64::from(high) << 32 | u64::from(low);
                let changed = long(data.times[4], data.times[5]);
                found.push(Choice { key: format!(r"{folder}\{file}"), name: title(&file), stamp: (changed, long(data.size_low, data.size_high)),
                    since: changed.max(long(data.times[0], data.times[1])), own, movable: own });
            }
            if FindNextFileW(search, &mut data) == 0 {
                FindClose(search);
                break;
            }
        }
    }
    found
}
/// Alle zur Auswahl: eigene, die neuesten zuerst, dann die von NyuOS. `wanted` ist immer dabei, auch wenn es woanders liegt.
pub fn all(wanted: &[&str]) -> Vec<Choice> {
    let mut found = own_folder().map(|folder| pictures(&folder, true)).unwrap_or_default();
    found.sort_by(|a, b| b.since.cmp(&a.since).then_with(|| a.name.cmp(&b.name)));
    let own = found.len();
    let plain = |key: &str, own: bool| Choice { key: key.into(), name: name(key), stamp: (0, 0), since: 0, own, movable: false };
    let [light, dark, pink, night, berry] = &RINGS;
    found.extend([light, dark].map(|ring| plain(ring.key, false)));
    found.extend(pictures(FOLDER, false));
    found.extend([night, pink, berry].map(|ring| plain(ring.key, false)));
    for key in wanted {
        if !key.is_empty() && !found.iter().any(|one| one.key.eq_ignore_ascii_case(key)) {
            found.insert(own, plain(key, true));
        }
    }
    found
}
fn title(file: &str) -> String {
    file.rsplit_once('.').map_or(file, |(name, _)| name).into()
}

/// Eine Vorschau ist fertig (`Small`).
pub const READY: u32 = 0x8005;
pub struct Small {
    pub key: String,
    pub stamp: (u64, u64),
    pub size: (i32, i32),
    /// Leer, wenn sich das Bild nicht lesen lässt
    pub pixels: Vec<Color>,
}
/// Rechnet eine Vorschau nebenher, das Ergebnis kommt als `READY`. Lesen muss die Datei ein eigener Prozess, denn sie kann von überall
/// kommen. So schadet auch ein kaputtes oder riesiges Bild den Einstellungen nicht. `false`: Dafür ist gerade kein Platz.
pub unsafe fn ask_small(window: u64, key: &str, stamp: (u64, u64), size: (i32, i32)) -> bool {
    unsafe extern "system" fn work(argument: u64) -> u32 {
        let (window, mut small) = *Box::from_raw(argument as *mut (u64, Small));
        let (width, height) = small.size;
        let path: Vec<u16> = small.key.encode_utf16().collect();
        // Größer als gebraucht, denn das Bild muss auch hochkant das ganze Feld füllen.
        let found = fetch(&wide(crate::disk::MANAGER), &path, (2 * width.max(height)).min(1024) as u32);
        if let Some(Preview::Picture { mut pixels, width: across, height: down, real }) = found {
            if real.0.max(real.1) <= MOST_SIDE {
                pixels.iter_mut().for_each(|pixel| *pixel |= 0xff00_0000);
                small.pixels = grafik::cover(&Picture { width: across, height: down, pixels }, width, height);
            }
        }
        let small = Box::into_raw(Box::new(small));
        if PostMessageW(window, READY, 0, small as i64) == 0 {
            drop(Box::from_raw(small));
        }
        0
    }
    crate::disk::thread(work, (window, Small { key: key.into(), stamp, size, pixels: Vec::new() }))
}

/// Setzt die Grafikkarte die Fenster zusammen? Ab Werk nicht, siehe `docs/Kernel-Grafikkarte.md`.
pub fn apply_card() {
    if let Some(on) = store::number(r"Software\NyuOS\Bildschirm", "Grafikkarte") {
        unsafe { NyuSetOption(nt::option::OPTION_CARD, on) };
    }
}
