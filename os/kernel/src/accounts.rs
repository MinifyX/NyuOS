// SPDX-License-Identifier: GPL-2.0-or-later
//! Wer es auf diesem Rechner gibt und wer gerade angemeldet ist. Gerechnet wird in der Kiste `konten`.
//!
//! Die Datei gehört allein dem Kernel, kein Programm kann sie öffnen. Ein Kennwort verlässt ihn nie.
//! Daneben liegt für jedes Konto mit eigenem Bild eine Datei mit fertigen Punkten. Bilddateien liest der Kernel nicht.
use crate::{events::{self, kind}, fat, firewall, history, println, process::Process, random, rights, services, scheduler::Mutex, security::{self, Sid, Token}, time};
use alloc::{collections::BTreeMap, format, string::String, sync::Arc, vec::Vec};
use grafik::{png::Picture, Color};
use konten::{pin::Pin, scrypt::{hmac, Work}, Account, Accounts, Brake, Error, Key, Pad, Secret, View};
use nt::{account::*, Status};

const PLACE: &str = r"C:\Windows\Konten.txt";
const PLACE_NEW: &str = r"C:\Windows\Konten.neu";
/// Solange darin `SETUP_OPEN` steht, kommt nach dem Hochfahren die Ersteinrichtung. In den Ordner schreiben nur Administratoren.
const SETUP: &str = r"C:\Windows\Einrichtung.txt";
const SETUP_NEW: &str = r"C:\Windows\Einrichtung.neu";
const SETUP_OPEN: &[u8] = b"offen";
const FACE_NEW: &str = r"C:\Windows\Konten.bild";
/// So viele Bilder in der Größe, in der sie gezeichnet werden, bleiben liegen.
const MOST_SMALL: usize = 16;

/// `None`, solange sie sich nicht lesen ließen. Dann wird nichts überschrieben.
static ACCOUNTS: Mutex<Option<Accounts>> = Mutex::new(None);
static BRAKES: Mutex<BTreeMap<u32, Brake>> = Mutex::new(BTreeMap::new());
static FACES: Mutex<BTreeMap<u32, Picture>> = Mutex::new(BTreeMap::new());
/// Verkleinerte Bilder: Konto, Seite in echten Punkten, Punkte
static SMALL: Mutex<Vec<(u32, i32, Arc<Vec<Color>>)>> = Mutex::new(Vec::new());
/// Offene Schutzschlüssel: von allen, deren Kennwort seit dem Start stimmte
static KEYS: Mutex<BTreeMap<u32, Key>> = Mutex::new(BTreeMap::new());
/// Die von abgemeldeten Konten mit PIN, bis zum Ausschalten. Kein Programm kommt daran, sie öffnen nur `check` den Weg mit der PIN.
/// Gesperrt wird immer erst `KEYS`.
static ASIDE: Mutex<BTreeMap<u32, Key>> = Mutex::new(BTreeMap::new());
static SIGNED_IN: Mutex<Option<Arc<User>>> = Mutex::new(None);

/// Der angemeldete Benutzer
#[derive(Clone)]
pub struct User {
    pub id: u32,
    pub name: String,
    pub admin: bool,
    /// Name seines Ordners unter `C:\Benutzer`
    folder: String,
}
impl User {
    fn new(account: &Account) -> Self {
        User { id: account.id, name: account.name.clone(), admin: account.admin, folder: account.folder.clone() }
    }
    pub fn home(&self) -> String {
        format!(r"C:\Benutzer\{}", self.folder)
    }
    /// Für alles, was er startet. Mehr Rechte gibt es nur einzeln.
    pub fn token(&self) -> Token {
        Token::of(Sid::account(self.id))
    }
}

/// Was zu NyuOS gehört und bis auf Weiteres auch jedes neue Programm
const PROGRAMS: &str = "C:\\Programme";
/// Wohin neue Programme kommen. Wie bei Windows steht das in der Registry, dort ändern es nur Administratoren.
pub fn programs() -> String {
    let moved = crate::fat::text_value(r"C:\Windows\Registry\Software\Microsoft\Windows\CurrentVersion\=ProgramFilesDir", None);
    let is_full = |path: &String| matches!(path.as_bytes(), [letter, b':', b'\\', _, ..] if letter.is_ascii_alphabetic()) && path.len() < 200 && !path.contains(char::is_control);
    moved.filter(is_full).unwrap_or_else(|| PROGRAMS.into())
}
/// Alle Ordner, in denen Programme liegen. Auf den anderen Laufwerken darf jeder etwas ablegen, dort zählt nur einer, den ein Administrator angelegt hat.
pub fn all_programs() -> Vec<String> {
    let drives = crate::fat::drives();
    let others = (b'D'..=b'Z').filter(|letter| drives & 1 << (letter - b'A') != 0).map(|letter| format!("{}:\\Programme", char::from(letter)));
    let ours = |folder: &String| crate::fat::owner(folder).is_some_and(|owner| owner == Sid::admins() || owner == Sid::system());
    core::iter::once(PROGRAMS.into()).chain(others.filter(ours)).collect()
}

/// Was für den ganzen PC gilt, das ändern nur Administratoren, und was sich jeder für sich einstellt
const FOR_ALL: &str = r"C:\Windows\Registry\System\CurrentControlSet\Control\Session Manager\Environment";
/// Umgebung eines Programms, das für den Besitzer dieser Kennung läuft. Ohne `own` fehlt, was er sich selbst eingestellt hat.
pub fn environment(who: &Token, own: bool) -> String {
    let base = base_environment(who);
    let all = fat::text_values(FOR_ALL, None);
    // Ein Programm mit Administratorrechten nimmt nichts, was jedes andere Programm dieses Benutzers dorthin schreiben kann. Sonst
    // fände es unter bekanntem Namen etwas Fremdes.
    let own = if !own || who.is_admin() || who.agent().is_some() { None } else { who.user.account_id().and_then(find) };
    let own = own.map(|user| fat::text_values(&format!(r"{}\Registry\Environment", user.home()), Some(who))).unwrap_or_default();
    merged(&base, &[all, own])
}
/// Setzt eigene Variablen dazu. Was NyuOS selbst festlegt, bleibt, nur die Suchpfade wachsen und `TEMP` darf woanders liegen.
fn merged(base: &str, more: &[Vec<(String, String)>]) -> String {
    const CHANGES: [&str; 3] = ["PATHEXT", "TEMP", "TMP"];
    /// So viele Zeichen sind es höchstens, der Kernel nimmt nicht mehr als 512 KiB.
    const MOST: usize = 128 * 1024;
    let mut lines: Vec<(String, String)> = base.split('\0').filter_map(|line| line.split_once('=')).map(|(name, value)| (name.into(), value.into())).collect();
    let fixed: Vec<String> = lines.iter().map(|line| line.0.clone()).filter(|name| !CHANGES.iter().any(|one| one.eq_ignore_ascii_case(name))).collect();
    let is = |one: &str, other: &str| one.eq_ignore_ascii_case(other);
    let mut size = base.len();
    for (name, value) in more.iter().flatten() {
        size += name.len() + value.len() + 2;
        if size > MOST || name.is_empty() || name.contains(|c: char| c == '=' || c.is_control()) || value.contains('\0') {
            continue;
        }
        let value = filled(value, &lines);
        if is(name, "Path") {
            let Some(path) = lines.iter_mut().find(|line| is(&line.0, "Path")) else { continue };
            for folder in value.split(';').map(str::trim).filter(|folder| !folder.is_empty()) {
                let bare = |folder: &str| String::from(folder.trim_end_matches('\\'));
                if !path.1.split(';').any(|old| is(&bare(old), &bare(folder))) {
                    path.1 = format!("{};{folder}", path.1);
                }
            }
        } else if !fixed.iter().any(|one| is(one, name)) {
            match lines.iter_mut().find(|line| is(&line.0, name)) {
                Some(line) => line.1 = value,
                None => lines.push((name.clone(), value)),
            }
        }
    }
    lines.iter().map(|(name, value)| format!("{name}={value}\0")).chain([String::from("\0")]).collect()
}
/// Setzt `%NAME%` ein, soweit es ihn schon gibt.
fn filled(text: &str, lines: &[(String, String)]) -> String {
    let (mut done, mut rest) = (String::new(), text);
    while let Some((before, after)) = rest.split_once('%') {
        done += before;
        let known = after.split_once('%').and_then(|(name, more)| Some((&lines.iter().find(|line| !name.is_empty() && line.0.eq_ignore_ascii_case(name))?.1, more)));
        match known {
            Some((value, more)) => {
                done += value;
                rest = more;
            }
            None => {
                done.push('%');
                rest = after;
            }
        }
    }
    done + rest
}
fn base_environment(who: &Token) -> String {
    let mut text = String::from("ComSpec=C:\\Windows\\System32\\cmd.exe\0OS=Windows_NT\0Path=C:\\Windows\\System32;C:\\Programme;C:\\Programme\\WindowsApps\\Namen\0PATHEXT=.COM;.EXE;.BAT;.CMD\0\
        PROCESSOR_ARCHITECTURE=AMD64\0SystemDrive=C:\0SystemRoot=C:\\Windows\0HOMEDRIVE=C:\0windir=C:\\Windows\0\
        ProgramData=C:\\ProgramData\0ALLUSERSPROFILE=C:\\ProgramData\0");
    text += &format!("COMPUTERNAME={}\0NUMBER_OF_PROCESSORS={}\0", crate::computer::short(), crate::interrupts::core_count());
    // Für Programme mit 32 und mit 64 Bit ist es derselbe Ordner.
    let programs = programs();
    for key in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        text += &format!("{key}={programs}\0");
    }
    for key in ["CommonProgramFiles", "CommonProgramFiles(x86)", "CommonProgramW6432"] {
        text += &format!("{key}=C:\\Programme\\Common Files\0");
    }
    let variables = services::account_of(who).map(services::variables).unwrap_or_else(|| match who.agent() {
        Some(agent) => user_variables(&User { folder: agent.folder.clone(), ..User::clone(&find(agent.user).unwrap_or_else(current)) }),
        None => user_variables(&who.user.account_id().and_then(find).unwrap_or_else(current)),
    });
    for (key, value) in variables {
        text += &format!("{key}={value}\0");
    }
    // Mit Administratorrechten startet die Eingabezeile Programme aus dem aktuellen Ordner nur, wenn man ihn mitnennt.
    // Dorthin kann oft jedes Programm schreiben und sich so unter bekanntem Namen Rechte holen.
    if who.is_admin() {
        text += "NoDefaultCurrentDirectoryInExePath=1\0";
    }
    text.push('\0');
    text
}
fn user_variables(User { name, folder, .. }: &User) -> [(&'static str, String); 7] {
    [("USERNAME", name.clone()), ("USERPROFILE", format!(r"C:\Benutzer\{folder}")), ("HOMEPATH", format!(r"\Benutzer\{folder}")),
        ("APPDATA", format!(r"C:\Benutzer\{folder}\AppData\Roaming")), ("LOCALAPPDATA", format!(r"C:\Benutzer\{folder}\AppData\Local")),
        ("TEMP", format!(r"C:\Benutzer\{folder}\AppData\Local\Temp")), ("TMP", format!(r"C:\Benutzer\{folder}\AppData\Local\Temp"))]
}

/// Für eine geplante Aufgabe. Ohne Anmeldung gibt es niemanden, für den sie laufen könnte, und mehr Rechte bekommen nur Administratoren.
pub fn task_token(id: u32, elevated: bool) -> Result<Token, Status> {
    let user = find(id).filter(|_| crate::shell::is_here(id)).ok_or(Status::NO_SUCH_USER)?;
    if elevated && !user.admin {
        return Err(Status::ACCESS_DENIED);
    }
    Ok(if elevated { user.token().elevated() } else { user.token() })
}

pub fn find(id: u32) -> Option<Arc<User>> {
    ACCOUNTS.lock().as_ref()?.by_id(id).map(|account| Arc::new(User::new(account)))
}
/// Antwort auf `TOKEN_ELEVATION_TYPE`. WebView2 öffnet ohne sie keine Webansicht.
pub fn elevation_type(token: &Token) -> u32 {
    match token.user.account_id().and_then(find) {
        Some(user) if user.admin => if token.contains(&Sid::admins()) { 2 } else { 3 },
        _ => 1,
    }
}
/// Kennung und Ordner jedes Benutzers
pub fn homes() -> Vec<(Sid, String)> {
    ACCOUNTS.lock().as_ref().map_or_else(Vec::new, |accounts| accounts.all().iter().map(|account| (Sid::account(account.id), User::new(account).home())).collect())
}
pub fn name_of(id: u32) -> Option<String> {
    Some(ACCOUNTS.lock().as_ref()?.by_id(id)?.name.clone())
}
/// Ist die Kontendatei kaputt, arbeitet hier jemand ohne besondere Rechte. So kommt niemand durch Beschädigen zu mehr.
pub fn current() -> Arc<User> {
    let user = SIGNED_IN.lock().clone();
    user.unwrap_or_else(|| Arc::new(User { id: konten::FIRST, name: "Nutzer".into(), admin: false, folder: "Nutzer".into() }))
}

/// Läuft, sobald der Datenträger da ist und bevor das erste Programm startet.
pub fn init() {
    let read = fat::open(&PLACE.encode_utf16().collect::<Vec<_>>()).and_then(|file| file.load());
    let accounts = match read {
        Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) => {
            // Noch nie benutzt. Das erste Konto ist Administrator und hat kein Kennwort, bis jemand eins setzt.
            let mut accounts = Accounts::default();
            // Vor den Konten: Geht dazwischen der Strom weg, fehlen beide oder nur die Konten, und die Einrichtung kommt trotzdem.
            if fat::open(&SETUP.encode_utf16().collect::<Vec<_>>()).is_err() {
                if let Err(status) = fat::replace(SETUP, SETUP_NEW, SETUP_OPEN) {
                    println!("Einrichtung nicht vorgemerkt: {}", status.text());
                }
            }
            if accounts.add("Nutzer", true, None).is_ok() {
                if let Err(status) = save(&accounts) {
                    println!("Konten nicht gespeichert: {}", status.text());
                }
            }
            Some(accounts)
        }
        Err(status) => {
            println!("Konten nicht lesbar: {}", status.text());
            None
        }
        Ok(text) => {
            let accounts = core::str::from_utf8(&text).ok().and_then(Accounts::read).filter(|accounts| !accounts.all().is_empty());
            if accounts.is_none() {
                println!("Die Datei mit den Konten ist beschädigt.");
            }
            accounts
        }
    };
    let list: Vec<(String, u32)> = accounts.iter().flat_map(Accounts::all).map(|account| (account.folder.clone(), account.id)).collect();
    for (folder, id) in &list {
        if let Err(status) = fat::make_home(folder, &Sid::account(*id)) {
            println!("Ordner von {folder} fehlt: {}", status.text());
        }
    }
    for (_, id) in &list {
        let file = fat::open(&face_place(*id).encode_utf16().collect::<Vec<_>>()).and_then(|file| file.load());
        match file {
            Ok(bytes) if bytes.len() == 4 * FACE_PIXELS => keep_face(*id, bytes.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], p[3]])).collect()),
            Ok(_) => println!("Das Bild eines Kontos ist beschädigt."),
            Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) => {}
            Err(status) => println!("Bild eines Kontos nicht lesbar: {}", status.text()),
        }
    }
    // Von diesem kommen Hintergrund und Größe des Anmeldebilds. Hinein kommt er erst mit seinem Kennwort, siehe `asks`.
    let first = accounts.as_ref().and_then(Accounts::latest).map(|account| Arc::new(User::new(account)));
    *ACCOUNTS.lock() = accounts;
    *SIGNED_IN.lock() = first;
}
/// Wurde dieser PC noch nie eingerichtet? Wer von einer älteren Fassung kommt, hat die Datei nicht und wird nicht gefragt.
pub fn wants_setup() -> bool {
    fat::open(&SETUP.encode_utf16().collect::<Vec<_>>()).and_then(|file| file.load()).is_ok_and(|text| text == SETUP_OPEN)
}
fn face_place(id: u32) -> String {
    format!(r"C:\Windows\Konten.{id}")
}
fn keep_face(id: u32, mut pixels: Vec<Color>) {
    pixels.iter_mut().for_each(|pixel| *pixel |= 0xff00_0000);
    FACES.lock().insert(id, Picture { width: FACE_SIDE as i32, height: FACE_SIDE as i32, pixels });
    SMALL.lock().retain(|small| small.0 != id);
}
/// Ein einfarbiges Bild für Tests, nur im Speicher
#[cfg(feature = "selftest")]
pub fn pretend_face(id: u32, color: Option<Color>) {
    match color {
        Some(color) => keep_face(id, alloc::vec![color; FACE_PIXELS]),
        None => {
            FACES.lock().remove(&id);
            SMALL.lock().retain(|small| small.0 != id);
        }
    }
}
/// Das Bild eines Kontos mit `side` echten Punkten je Seite. `None`: Es hat keins.
pub fn face(id: u32, side: i32) -> Option<Arc<Vec<Color>>> {
    let faces = FACES.lock();
    let face = faces.get(&id).filter(|_| (1..=1024).contains(&side))?;
    let mut small = SMALL.lock();
    if let Some(found) = small.iter().find(|small| (small.0, small.1) == (id, side)) {
        return Some(found.2.clone());
    }
    let new = Arc::new(grafik::cover(face, side, side));
    if small.len() >= MOST_SMALL {
        small.remove(0);
    }
    small.push((id, side, new.clone()));
    Some(new)
}
/// Siehe `NyuQueryFace`.
pub fn read_face(caller: &Process, id: u32) -> Result<Vec<Color>, Status> {
    if !firewall::is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    FACES.lock().get(&id).map(|face| face.pixels.iter().map(|pixel| pixel & 0xff_ffff).collect()).ok_or(Status::OBJECT_NAME_NOT_FOUND)
}
/// Siehe `NyuSetFace`. Das eigene Bild ändert jeder selbst, jedes andere bestätigt ein Administrator.
pub fn change_face(caller: &Process, id: u32, pixels: Option<Vec<Color>>) -> Result<(), Status> {
    if !firewall::is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    let name = name_of(id).ok_or(Status::NO_SUCH_USER)?;
    if caller.token.user != Sid::account(id) {
        rights::for_change(caller, format!("Bild von „{name}“ {}", if pixels.is_some() { "ändern" } else { "entfernen" }))?;
    }
    set_face(id, pixels)
}
fn set_face(id: u32, pixels: Option<Vec<Color>>) -> Result<(), Status> {
    match pixels {
        Some(pixels) => {
            let bytes: Vec<u8> = pixels.iter().flat_map(|pixel| (pixel & 0xff_ffff).to_le_bytes()).collect();
            fat::replace(&face_place(id), FACE_NEW, &bytes)?;
            // Solange die Karte offen war, kann jemand das Konto entfernt haben. Die Nummer kommt nie wieder.
            if name_of(id).is_none() {
                fat::discard(&face_place(id))?;
                return Err(Status::NO_SUCH_USER);
            }
            keep_face(id, pixels);
        }
        None => {
            fat::discard(&face_place(id))?;
            FACES.lock().remove(&id);
            SMALL.lock().retain(|small| small.0 != id);
        }
    }
    Ok(())
}
/// Womit sich jemand ausweist. Finger, Gesicht, Schlüssel und Handy kommen später dazu.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    Pin,
    Password,
}
/// Einer für das Anmeldebild oder eine Karte
#[derive(Clone, Default)]
pub struct Person {
    pub id: u32,
    pub name: String,
    /// Hat ein Kennwort
    pub secret: bool,
    pub last: bool,
    /// Hat eine PIN, und ob sie schon gilt: nach dem Einschalten erst nach dem Kennwort
    pub pin: Option<bool>,
    /// So viele Ziffern hat sie, und mit der letzten geht es ohne Eingabetaste weiter.
    pub digits: Option<usize>,
}
impl Person {
    fn new(account: &Account, last: Option<u32>, keys: &BTreeMap<u32, Key>) -> Self {
        let key = keys.get(&account.id).copied().or_else(|| ASIDE.lock().get(&account.id).copied());
        let shape = account.pin.as_ref().zip(key).map(|(pin, key)| pin.shape(&key));
        Person { id: account.id, name: account.name.clone(), secret: account.secret.is_some(), last: last == Some(account.id), pin: account.pin.as_ref().map(|_| key.is_some()),
            digits: shape.filter(|shape| shape.1 && !account.enter).map(|shape| shape.0) }
    }
    /// Was gerade geht, das Bequemste zuerst
    pub fn ways(&self) -> impl Iterator<Item = Way> {
        [(self.pin == Some(true), Way::Pin), (self.secret, Way::Password)].into_iter().filter(|way| way.0).map(|way| way.1)
    }
}
pub fn people() -> Vec<Person> {
    let keys = KEYS.lock();
    let accounts = ACCOUNTS.lock();
    let Some(accounts) = accounts.as_ref() else {
        // Die Datei ist kaputt. Ohne besondere Rechte darf trotzdem jemand hinein, siehe `current`.
        return Vec::new();
    };
    let last = accounts.latest().map(|account| account.id);
    accounts.all().iter().map(|account| Person::new(account, last, &keys)).collect()
}
fn view() -> View {
    ACCOUNTS.lock().as_ref().map_or(View::All, |accounts| accounts.view)
}
pub fn names_hidden() -> bool {
    view() == View::Names
}
pub fn shows_all() -> bool {
    view() == View::All
}
pub fn by_name(name: &str) -> Option<u32> {
    ACCOUNTS.lock().as_ref()?.by_name(name.trim()).map(|account| account.id)
}
/// Wer für jemand anderen Administratorrechte bestätigen kann
pub fn admins() -> Vec<Person> {
    let keys = KEYS.lock();
    ACCOUNTS.lock().iter().flat_map(Accounts::all).filter(|account| account.admin).map(|account| Person::new(account, None, &keys)).collect()
}
pub fn person(id: u32) -> Option<Person> {
    let keys = KEYS.lock();
    ACCOUNTS.lock().as_ref()?.by_id(id).map(|account| Person::new(account, None, &keys))
}
/// Siehe `ACCOUNT_PROVING`.
pub fn proves() -> bool {
    ACCOUNTS.lock().as_ref().is_some_and(|accounts| accounts.proving)
}
/// Rechte für ein Programm, das alles darf. Wer inzwischen kein Administrator mehr ist, hat keine zu vergeben.
pub fn admin_token(id: u32) -> Result<Token, Status> {
    find(id).filter(|user| user.admin).map(|user| user.token().elevated()).ok_or(Status::ACCESS_DENIED)
}
/// Siehe `ACCOUNT_TYPING`.
pub fn types_yes() -> bool {
    ACCOUNTS.lock().as_ref().is_none_or(|accounts| accounts.typing)
}
/// Muss sich nach dem Einschalten jemand anmelden? Einer allein ohne Kennwort nicht.
pub fn asks() -> bool {
    ACCOUNTS.lock().as_ref().is_some_and(|accounts| accounts.all().len() > 1 || accounts.all().iter().any(|account| account.secret.is_some()))
}
/// Das Kennwort stimmte.
pub fn sign_in(id: u32) {
    if let Err(status) = update(|accounts| {
        accounts.last = id;
        Ok(())
    }) {
        // Anmelden geht trotzdem, beim nächsten Mal steht nur ein anderer zuerst da.
        println!("Anmeldung nicht vermerkt: {}", status.text());
    }
    *SIGNED_IN.lock() = find(id);
}

fn save(accounts: &Accounts) -> Result<(), Status> {
    fat::replace(PLACE, PLACE_NEW, accounts.write().as_bytes())
}
fn status(error: Error) -> Status {
    match error {
        Error::BadName => Status::INVALID_ACCOUNT_NAME,
        Error::Taken => Status::USER_EXISTS,
        Error::Unknown => Status::NO_SUCH_USER,
        Error::LastAdmin => Status::LAST_ADMIN,
        Error::TooMany => Status::INSUFFICIENT_RESOURCES,
        Error::BadPassword => Status::PASSWORD_RESTRICTION,
        Error::ShortPin => Status::PWD_TOO_SHORT,
        Error::EasyPin => Status::ILL_FORMED_PASSWORD,
        Error::Memory => Status::NO_MEMORY,
    }
}
/// Ändert die Konten ganz oder gar nicht.
fn update<T>(work: impl FnOnce(&mut Accounts) -> Result<T, Error>) -> Result<T, Status> {
    let mut accounts = ACCOUNTS.lock();
    let accounts = accounts.as_mut().ok_or(Status::IO_DEVICE_ERROR)?;
    let mut new = accounts.clone();
    let result = work(&mut new).map_err(status)?;
    save(&new)?;
    *accounts = new;
    let mut signed_in = SIGNED_IN.lock();
    if let Some(account) = signed_in.as_ref().and_then(|user| accounts.by_id(user.id)) {
        *signed_in = Some(Arc::new(User::new(account)));
    }
    Ok(result)
}

/// Stimmt das Kennwort oder die PIN? Nach mehreren Fehlern muss man warten (`ACCOUNT_LOCKED_OUT`), auch mit der richtigen Antwort.
/// Beide bremst dieselbe Bremse, sonst hätte man mit einer PIN doppelt so viele Versuche. `NO_SUCH_LOGON_SESSION`: Die PIN gilt noch nicht.
pub fn check(id: u32, way: Way, password: &str) -> Result<(), Status> {
    let (secret, pin) = {
        let accounts = ACCOUNTS.lock();
        let account = accounts.as_ref().ok_or(Status::IO_DEVICE_ERROR)?.by_id(id).ok_or(Status::NO_SUCH_USER)?;
        (account.secret.clone(), account.pin.clone())
    };
    let pin = match way {
        Way::Password => None,
        Way::Pin => {
            let key = KEYS.lock().get(&id).copied().or_else(|| ASIDE.lock().get(&id).copied());
            Some(pin.zip(key).ok_or(Status::NO_SUCH_LOGON_SESSION)?)
        }
    };
    let now = || time::now() / 1_000_000;
    {
        // Zählt vorher. Sonst ließen sich viele Versuche gleichzeitig an der Bremse vorbei stellen.
        let mut brakes = BRAKES.lock();
        let brake = brakes.entry(id).or_default();
        if brake.wait(now()) > 0 {
            return Err(Status::ACCOUNT_LOCKED_OUT);
        }
        brake.wrong(now());
    }
    if let Some((pin, key)) = pin {
        if !pin.fits(password, &key).map_err(status)? {
            return Err(Status::WRONG_PASSWORD);
        }
        // Inzwischen kann das Konto abgemeldet oder die PIN entfernt sein.
        if person(id).and_then(|person| person.pin) != Some(true) {
            return Err(Status::NO_SUCH_LOGON_SESSION);
        }
        if let Some(brake) = BRAKES.lock().get_mut(&id) {
            brake.right();
        }
        // War das Konto abgemeldet, kommen seine Programme jetzt wieder an ihre Daten.
        let mut keys = KEYS.lock();
        if let Some(key) = ASIDE.lock().remove(&id) {
            keys.entry(id).or_insert(key);
        }
        return Ok(());
    }
    let pad = match &secret {
        Some(secret) => Some(secret.open(password).map_err(status)?.ok_or(Status::WRONG_PASSWORD)?),
        None if password.is_empty() => None,
        None => return Err(Status::WRONG_PASSWORD),
    };
    if let Some(brake) = BRAKES.lock().get_mut(&id) {
        brake.right();
    }
    if let Err(status) = unlock(id, pad.as_ref()) {
        // Anmelden geht trotzdem, nur Daten schützen nicht.
        println!("Schutzschlüssel fehlt: {}", status.text());
    }
    Ok(())
}
/// Öffnet den Schutzschlüssel eines Kontos oder legt den ersten an. Ohne Kennwort liegt er offen da.
fn unlock(id: u32, pad: Option<&Pad>) -> Result<Key, Status> {
    let mut keys = KEYS.lock();
    if let Some(key) = keys.get(&id) {
        return Ok(*key);
    }
    let account = ACCOUNTS.lock().as_ref().and_then(|accounts| accounts.by_id(id).cloned()).ok_or(Status::NO_SUCH_USER)?;
    if account.secret.is_some() != pad.is_some() {
        return Err(Status::NO_SUCH_LOGON_SESSION);
    }
    let key = match account.key(pad) {
        Some(key) => key,
        None => {
            // Erst speichern: Was mit einem verlorenen Schlüssel geschützt ist, bekommt niemand zurück.
            let key = new_key();
            update(|accounts| accounts.set_key(id, &key, pad))?;
            key
        }
    };
    keys.insert(id, key);
    ASIDE.lock().remove(&id);
    Ok(key)
}
/// Setzt oder entfernt die PIN eines Kontos, das angemeldet ist.
pub fn set_pin(id: u32, pin: Option<&str>) -> Result<(), Status> {
    let pin = match pin {
        Some(pin) => {
            let key = KEYS.lock().get(&id).copied().ok_or(Status::NO_SUCH_LOGON_SESSION)?;
            Some(Pin::new(pin, new_salt(), work(), &key).map_err(status)?)
        }
        None => None,
    };
    if pin.is_none() {
        ASIDE.lock().remove(&id);
    }
    update(|accounts| accounts.set_pin(id, pin))
}
fn set_password(id: u32, new: &str) -> Result<(), Status> {
    let secret = new_secret(new)?;
    // Setzt es jemand anderes neu und das Konto war seit dem Start nicht da, kommt niemand mehr an den alten Schlüssel. So ist es auch bei Windows.
    let key = unlock(id, None).ok();
    if key.is_none() {
        ASIDE.lock().remove(&id);
    }
    update(|accounts| accounts.set_secret(id, secret, time::SystemTime::now().0, key.as_ref()))
}
fn new_key() -> Key {
    let words: [u64; 4] = core::array::from_fn(|_| random::next());
    core::array::from_fn(|at| words[at / 8].to_le_bytes()[at % 8])
}
/// Dieses Konto ist abgemeldet. Bis zum nächsten Mal öffnen nur sein Kennwort oder seine PIN den Schlüssel.
pub fn forget_key(id: u32) {
    let mut keys = KEYS.lock();
    let has_pin = ACCOUNTS.lock().as_ref().is_some_and(|accounts| accounts.by_id(id).is_some_and(|account| account.pin.is_some()));
    if let Some(key) = keys.remove(&id).filter(|_| has_pin) {
        ASIDE.lock().insert(id, key);
    }
}
/// Wie nach dem Ausschalten
#[cfg(feature = "selftest")]
fn forget_all_keys() {
    KEYS.lock().clear();
    ASIDE.lock().clear();
}
/// Siehe `NyuQueryGuard`
pub fn guard_of(who: &Token, which: u32, process: u32) -> Result<Key, Status> {
    static BOOT: Mutex<Option<Key>> = Mutex::new(None);
    match which {
        GUARD_USER | GUARD_MACHINE => return guard(who, which == GUARD_MACHINE),
        GUARD_PROCESS | GUARD_EVERYONE | GUARD_LOGON => {}
        _ => return Err(Status::INVALID_PARAMETER),
    }
    let boot = *BOOT.lock().get_or_insert_with(new_key);
    let process = if which == GUARD_PROCESS { process.to_le_bytes() } else { [0; 4] };
    let (user, container) = if which == GUARD_LOGON { names(who) } else { (&[][..], &[][..]) };
    Ok(hmac(&boot, &[&[which as u8], &process, &[user.len() as u8], user, container]))
}
fn names(who: &Token) -> (&[u8], &[u8]) {
    (who.user.bytes(), who.container.as_ref().map_or(&[], |container| container.sid.bytes()))
}
/// Den eigentlichen Schlüssel bekommt niemand, nur einen, der daraus folgt.
fn guard(who: &Token, machine: bool) -> Result<Key, Status> {
    if who.is_restricted() {
        return Err(Status::ACCESS_DENIED);
    }
    let account = who.user.account_id().filter(|_| !machine);
    let base = match account {
        Some(id) => unlock(id, None)?,
        None => machine_key()?,
    };
    let level: &[u8] = if who.container.is_none() && who.level() < security::MEDIUM { b"niedrig" } else { b"" };
    let (user, container) = names(who);
    let user = if machine { &[] } else { user };
    // Die Längen davor, damit nicht zwei verschiedene Angaben dasselbe ergeben.
    let sizes = [user.len() as u8, container.len() as u8];
    Ok(hmac(&base, &[b"NyuOS Schutz 1", &sizes, user, container, level]))
}
fn machine_key() -> Result<Key, Status> {
    static MAKING: Mutex<()> = Mutex::new(());
    let _one = MAKING.lock();
    if let Some(key) = ACCOUNTS.lock().as_ref().ok_or(Status::IO_DEVICE_ERROR)?.machine {
        return Ok(key);
    }
    let key = new_key();
    update(|accounts| {
        accounts.machine = Some(key);
        Ok(())
    })?;
    Ok(key)
}
/// Diesen Namen gibt es nicht. Es dauert so lange wie sonst, sonst ließe sich ausprobieren, welche es gibt.
pub fn check_nobody(password: &str) -> Result<(), Status> {
    if password.is_empty() {
        return Err(Status::NO_SUCH_USER);
    }
    let _ = new_secret(password);
    Err(Status::NO_SUCH_USER)
}
fn new_secret(password: &str) -> Result<Option<(Secret, Pad)>, Status> {
    if password.is_empty() {
        return Ok(None);
    }
    Secret::new(password, new_salt(), work()).map(Some).map_err(status)
}
fn new_salt() -> [u8; 16] {
    let words: [u64; 2] = core::array::from_fn(|_| random::next());
    core::array::from_fn(|at| words[at / 8].to_le_bytes()[at % 8])
}
pub fn add(name: &str, admin: bool, password: &str) -> Result<u32, Status> {
    let secret = new_secret(password)?;
    konten::check_name(name).map_err(status)?;
    // Ein alter Ordner gehört vielleicht noch jemandem.
    if fat::open(&format!(r"C:\Benutzer\{name}").encode_utf16().collect::<Vec<_>>()).is_ok() {
        return Err(Status::USER_EXISTS);
    }
    let id = update(|accounts| {
        let id = accounts.add(name, admin, None)?;
        accounts.set_secret(id, secret, time::SystemTime::now().0, None)?;
        Ok(id)
    })?;
    if let Err(status) = fat::make_home(name, &Sid::account(id)) {
        let _ = update(|accounts| accounts.remove(id));
        return Err(status);
    }
    Ok(id)
}

/// Alle Konten, siehe `nt::account`. Wo kein Kennwort steht, geht nur die Einstellungen etwas an.
pub fn list(caller: &Process) -> String {
    // Ein KI-Agent kennt nur den, für den er arbeitet, und dessen Ordner ist für ihn sein eigener.
    if let Some(agent) = caller.token.agent() {
        return find(agent.user).map_or_else(String::new, |user| format!("{} 0 1 1 {}/{}\n", user.id, user.name, agent.folder));
    }
    let all = firewall::is_settings(caller);
    let own = SIGNED_IN.lock().as_ref().map(|user| user.id);
    // Vor den Konten, wie überall
    let key = own.and_then(|id| KEYS.lock().get(&id).copied());
    let accounts = ACCOUNTS.lock();
    let mut text: String = accounts.iter().flat_map(Accounts::all).map(|account| format!("{} {} {} {} {}/{}\n", account.id, u8::from(account.admin),
        u8::from(account.secret.is_some() || !all), u8::from(own == Some(account.id)), account.name, account.folder)).collect();
    if let Some(accounts) = accounts.as_ref().filter(|_| all) {
        for account in accounts.all().iter().filter(|account| account.since != 0) {
            let [year, month, day, ..] = time::SystemTime(account.since).local().parts();
            text += &format!("Kennwort {} {day:02}.{month:02}.{year}\n", account.id);
        }
        text += &format!("Anmeldebild {}\nEintippen {}\nBestätigen {}\n", accounts.view as u32, u32::from(accounts.typing), u32::from(accounts.proving));
        // Wie lang sie ist, erfährt nur, wem sie gehört.
        if let Some((id, pin, key)) = own.and_then(|id| Some((id, accounts.by_id(id)?.pin.as_ref()?, key?))) {
            let (count, digits) = pin.shape(&key);
            let enter = accounts.by_id(id).is_some_and(|account| account.enter);
            text += &format!("PIN {id} {count} {} {}\n", u32::from(digits), u32::from(enter));
        }
    }
    text
}

/// Nur die Einstellungen ändern Konten. Das eigene Kennwort und den eigenen Namen ändert jeder selbst. Alles andere bestätigt ein
/// Administrator, und zwar erst, wenn feststeht, dass es auch geht.
pub fn change(caller: &Process, action: u32, id: u32, text: &str) -> Result<(), Status> {
    if !firewall::is_settings(caller) {
        return Err(Status::ACCESS_DENIED);
    }
    let own = caller.token.user == Sid::account(id);
    let ask = |what: String| rights::for_change(caller, what);
    // Probiert es an einer Kopie aus.
    let try_out = |work: &dyn Fn(&mut Accounts) -> Result<(), Error>| {
        let mut copy = ACCOUNTS.lock().as_ref().ok_or(Status::IO_DEVICE_ERROR)?.clone();
        work(&mut copy).map_err(status)
    };
    let name = || name_of(id).ok_or(Status::NO_SUCH_USER);
    let log = |id, texts| events::add(events::SECURITY, events::AUDIT_SUCCESS, id, Some(&caller.token), texts);
    match action {
        ACCOUNT_ADD | ACCOUNT_ADD_ADMIN => {
            let (name, password) = text.split_once('\0').ok_or(Status::INVALID_PARAMETER)?;
            let admin = action == ACCOUNT_ADD_ADMIN;
            try_out(&|accounts| accounts.add(name, admin, None).map(drop))?;
            ask(format!("Konto „{name}“ anlegen{}", if admin { ", als Administrator" } else { "" }))?;
            add(name, admin, password)?;
            log(kind::ACCOUNT_ADDED, alloc::vec![name.into()]);
            Ok(())
        }
        ACCOUNT_RENAME => {
            try_out(&|accounts| accounts.rename(id, text))?;
            let old = name()?;
            if !own {
                ask(format!("Konto „{old}“ in „{text}“ umbenennen"))?;
            }
            update(|accounts| accounts.rename(id, text))?;
            log(kind::ACCOUNT_RENAMED, alloc::vec![old, text.into()]);
            Ok(())
        }
        ACCOUNT_SET_ADMIN | ACCOUNT_SET_USER => {
            let admin = action == ACCOUNT_SET_ADMIN;
            try_out(&|accounts| accounts.set_admin(id, admin))?;
            ask(if admin { format!("„{}“ zum Administrator machen", name()?) } else { format!("„{}“ die Administratorrechte nehmen", name()?) })?;
            update(|accounts| accounts.set_admin(id, admin))?;
            log(if admin { kind::ACCOUNT_ADMIN } else { kind::ACCOUNT_USER }, alloc::vec![name()?]);
            Ok(())
        }
        ACCOUNT_PASSWORD => {
            let (old, new) = text.split_once('\0').ok_or(Status::INVALID_PARAMETER)?;
            // Wer an einem offenen Rechner sitzt, kennt das alte noch lange nicht.
            if own { check(id, Way::Password, old)? } else { ask(format!("Kennwort von „{}“ {}", name()?, if new.is_empty() { "entfernen" } else { "neu setzen" }))? }
            set_password(id, new)?;
            // Wer es jemand anderem neu setzt, lässt keinen Weg offen, den nur der kennt.
            if !own && person(id).is_some_and(|person| person.pin.is_some()) {
                set_pin(id, None)?;
            }
            log(kind::ACCOUNT_PASSWORD, alloc::vec![name()?]);
            Ok(())
        }
        ACCOUNT_VIEW => {
            let view = View::from(id).ok_or(Status::INVALID_PARAMETER)?;
            ask(String::from(match view {
                View::All => "Beim Anmelden alle Benutzer zeigen",
                View::Last => "Beim Anmelden nur den letzten Benutzer zeigen",
                View::Names => "Beim Anmelden keine Namen zeigen",
            }))?;
            update(|accounts| {
                accounts.view = view;
                Ok(())
            })
        }
        ACCOUNT_TYPING => {
            if id > 1 {
                return Err(Status::INVALID_PARAMETER);
            }
            if id == 0 {
                ask("Unbekannten Programmen Administratorrechte geben, ohne „Ja“ einzutippen".into())?;
            }
            update(|accounts| {
                accounts.typing = id != 0;
                Ok(())
            })
        }
        ACCOUNT_PROVING => {
            if id > 1 {
                return Err(Status::INVALID_PARAMETER);
            }
            ask(String::from(if id == 0 { "Administratorrechte mit einem Klick geben, ohne PIN oder Kennwort" } else { "Vor Administratorrechten nach PIN oder Kennwort fragen" }))?;
            update(|accounts| {
                accounts.proving = id != 0;
                Ok(())
            })
        }
        ACCOUNT_ENTER => {
            let enter = match text {
                "0" => false,
                "1" => true,
                _ => return Err(Status::INVALID_PARAMETER),
            };
            if !own {
                return Err(Status::ACCESS_DENIED);
            }
            update(|accounts| accounts.set_enter(id, enter))
        }
        // Die neue PIN tippt niemand in ein Programm, nur auf eine Karte des Kernels.
        ACCOUNT_PIN | ACCOUNT_PIN_REMOVE => {
            if !own {
                return Err(Status::ACCESS_DENIED);
            }
            let person = person(id).ok_or(Status::NO_SUCH_USER)?;
            if !person.secret {
                return Err(Status::PASSWORD_RESTRICTION);
            }
            if action == ACCOUNT_PIN {
                rights::choose_pin(caller, person)?;
            } else {
                rights::for_own(caller, person, "PIN entfernen?", "Danach meldest du dich nur noch mit dem Kennwort an.")?;
                set_pin(id, None)?;
            }
            log(kind::ACCOUNT_PIN, alloc::vec![name()?]);
            Ok(())
        }
        ACCOUNT_REMOVE => {
            if current().id == id {
                return Err(Status::ACCESS_DENIED);
            }
            try_out(&|accounts| accounts.remove(id).map(drop))?;
            let old = name()?;
            ask(format!("Konto „{old}“ entfernen. Die Dateien bleiben liegen."))?;
            update(|accounts| accounts.remove(id))?;
            log(kind::ACCOUNT_REMOVED, alloc::vec![old]);
            forget_key(id);
            crate::desktop::shortcuts::forget(id);
            if let Err(status) = history::forget(id) {
                println!("Netzwerkverlauf eines entfernten Kontos liegt noch da: {}", status.text());
            }
            if let Err(status) = set_face(id, None) {
                println!("Bild eines entfernten Kontos liegt noch da: {}", status.text());
            }
            Ok(())
        }
        _ => Err(Status::INVALID_PARAMETER),
    }
}

/// So lange rechnet ein neues Kennwort oder eine neue PIN.
#[cfg(not(feature = "selftest"))]
fn work() -> Work {
    Work::USUAL
}
/// Im Selbsttest ist ab `QUICK` alles schnell gerechnet, sonst dauern seine vielen Kennwörter und PINs ohne KVM zu lange.
#[cfg(feature = "selftest")]
fn work() -> Work {
    if QUICK.load(core::sync::atomic::Ordering::Relaxed) { Work { cost: 10, lanes: 1 } } else { Work::USUAL }
}
#[cfg(feature = "selftest")]
static QUICK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "selftest")]
pub fn test() {
    let quick = |on| QUICK.store(on, core::sync::atomic::Ordering::Relaxed);
    let stored = || String::from_utf8(fat::open(&PLACE.encode_utf16().collect::<Vec<_>>()).and_then(|file| file.load()).unwrap()).unwrap();
    let user = current();
    assert!(user.id == 1000 && user.admin && user.home() == r"C:\Benutzer\Nutzer" && !user.token().is_admin());
    assert!(check(1000, Way::Password, "") == Ok(()) && check(999, Way::Password, "") == Err(Status::NO_SUCH_USER));
    let start = time::now();
    let id = add("Mia", false, "geheim").unwrap();
    let took = (time::now() - start) / 1_000_000;
    assert!(add("MIA", false, "") == Err(Status::USER_EXISTS) && add("a/b", false, "") == Err(Status::INVALID_ACCOUNT_NAME));
    // Ihr Ordner gehört nur ihr.
    let open = |path: &str, who: &Token| fat::open_as(&path.encode_utf16().collect::<Vec<_>>(), Some(who), &fat::Request::reading()).map(drop);
    let (mia, home) = (find(id).unwrap().token(), r"C:\Benutzer\Mia\Dokumente");
    assert!(open(home, &mia).is_ok() && open(home, &user.token()) == Err(Status::ACCESS_DENIED) && open(home, &Token::admin()).is_ok());
    assert!(open(r"C:\Benutzer\Nutzer", &mia) == Err(Status::ACCESS_DENIED) && open(PLACE, &Token::system()).is_err(), "Konten sind lesbar");
    assert!(format!("{}", Sid::account(id)) == "Mia" && environment(&mia, true).contains("USERPROFILE=C:\\Benutzer\\Mia\0"));
    assert!([&user.token(), &user.token().elevated(), &mia, &Token::system()].map(elevation_type) == [3, 2, 1, 1], "Art der Erhöhung falsch");
    // Git Bash leaves pseudo consoles alone
    assert!(fat::number_value(r"C:\Benutzer\Mia\Registry\Console\=ForceV2") == Some(0));
    // Eigene Variablen: Der ganze PC zuerst, dann der Benutzer. Mit allen Rechten zählt nur, was ein Administrator bestimmt hat.
    let line = |name: &str, value: &str| (String::from(name), String::from(value));
    let more = [Vec::from([line("Path", r"%SystemRoot%\System32\;C:\Werkzeug"), line("SPRACHE", "de")]), Vec::from([line("path", r"%USERPROFILE%\bin;c:\werkzeug\"), line("sprache", "en"),
        line("SystemRoot", r"D:\Falle"), line("TEMP", r"D:\Temp"), line("Halb", "50% von %NICHTS%"), line("a=b", "x"), line("", "x")])];
    let text = merged("SystemRoot=C:\\Windows\0Path=C:\\Windows\\System32\0TEMP=C:\\T\0USERPROFILE=C:\\B\0\0", &more);
    assert!(text == "SystemRoot=C:\\Windows\0Path=C:\\Windows\\System32;C:\\Werkzeug;C:\\B\\bin\0TEMP=D:\\Temp\0USERPROFILE=C:\\B\0SPRACHE=en\0Halb=50% von %NICHTS%\0\0", "{text:?}");
    let own = r"\Benutzer\Mia\Registry\Environment";
    fat::set_text_value(own, "NYU_PROBE", r"%APPDATA%\x").unwrap();
    assert!(environment(&mia, true).contains("\0NYU_PROBE=C:\\Benutzer\\Mia\\AppData\\Roaming\\x\0"));
    assert!(![&user.token(), &find(id).unwrap().token().elevated(), &Token::system()].iter().any(|token| environment(token, true).contains("NYU_PROBE")), "Fremde Variablen");
    assert!(!environment(&mia, false).contains("NYU_PROBE") && environment(&mia, false).contains("USERPROFILE=C:\\Benutzer\\Mia\0"));
    // Kennwort, und was nach dem Neustart gilt
    assert!(check(id, Way::Password, "geheim") == Ok(()));
    let text = stored();
    assert!(!text.contains("geheim") && text.contains(" scrypt:15:3:") && Accounts::read(&text).unwrap().all().len() == 2);
    assert!(update(|accounts| accounts.set_admin(1000, false)) == Err(Status::LAST_ADMIN));
    assert!(asks() && by_name("mia") == Some(id) && check_nobody("x") == Err(Status::NO_SUCH_USER));
    sign_in(id);
    assert!(current().id == id && people().iter().all(|person| person.last == (person.id == id) && person.secret == (person.id == id)));
    sign_in(1000);
    // Geschützte Daten: Jeder hat seinen Schlüssel, und nach dem Abmelden öffnet ihn nur das Kennwort.
    let key = guard(&mia, false).unwrap();
    let others = [guard(&user.token(), false), guard(&mia, true), guard(&mia.clone().at(security::LOW), false)];
    assert!(others.iter().all(|other| other.is_ok_and(|other| other != key)) && guard(&user.token(), true) == others[1], "Schutzschlüssel nicht getrennt");
    assert!(guard(&Token::system(), false) != others[1] && guard(&mia.clone().elevated(), false) == Ok(key));
    let boxed = |name: u32| guard(&mia.contained(security::Container::new(Sid::new(15, &[2, name, 2, 3, 4, 5, 6, 7]), Vec::new()).unwrap()).unwrap(), false);
    assert!(boxed(1).is_ok() && boxed(1) != boxed(2) && boxed(1) != Ok(key));
    assert!(guard(&mia.restricted(&[mia.user.clone()], 0, Vec::new(), false), false) == Err(Status::ACCESS_DENIED));
    forget_key(id);
    assert!(guard(&mia, false) == Err(Status::NO_SUCH_LOGON_SESSION) && check(id, Way::Password, "falsch").is_err() && guard(&mia, false).is_err());
    init(); // wie nach einem Neustart
    assert!(check(id, Way::Password, "geheim") == Ok(()) && guard(&mia, false) == Ok(key), "Schutzschlüssel nach dem Neustart anders");
    set_password(id, "neu").unwrap();
    forget_key(id);
    assert!(check(id, Way::Password, "geheim").is_err() && check(id, Way::Password, "neu") == Ok(()) && guard(&mia, false) == Ok(key), "Neues Kennwort, anderer Schutzschlüssel");
    // Setzt es jemand anderes, während das Konto nicht da ist, sind die Daten verloren.
    forget_key(id);
    set_password(id, "geheim").unwrap();
    assert!(check(id, Way::Password, "geheim") == Ok(()) && guard(&mia, false).is_ok_and(|new| new != key));
    // PIN: erst nach dem Kennwort, dieselbe Bremse, und wer das Kennwort eines anderen neu setzt, nimmt sie mit weg.
    assert!(set_pin(1000, Some("482913")) == Err(Status::PASSWORD_RESTRICTION) && check(id, Way::Pin, "482913") == Err(Status::NO_SUCH_LOGON_SESSION));
    assert!(set_pin(id, Some("482")) == Err(Status::PWD_TOO_SHORT) && set_pin(id, Some("123456")) == Err(Status::ILL_FORMED_PASSWORD));
    set_pin(id, Some("730264")).unwrap();
    assert!(stored().contains(&format!("PIN {id} 15:3:")) && !stored().contains("730264"));
    quick(true);
    set_password(id, "geheim").unwrap();
    set_pin(id, Some("482913")).unwrap();
    assert!(check(id, Way::Pin, "482913") == Ok(()) && check(id, Way::Pin, "482914") == Err(Status::WRONG_PASSWORD) && check(id, Way::Pin, "geheim").is_err() && check(id, Way::Password, "482913").is_err());
    assert!(check(id, Way::Password, "geheim") == Ok(()) && person(id).unwrap().ways().eq([Way::Pin, Way::Password]));
    // Nach dem Abmelden gilt sie weiter, an die Daten kommt bis dahin niemand.
    assert!(person(id).unwrap().digits == Some(6));
    let key = guard(&mia, false).unwrap();
    forget_key(id);
    assert!(guard(&mia, false).is_err() && set_pin(id, Some("730264")).is_err() && person(id).unwrap().ways().eq([Way::Pin, Way::Password]), "Schlüssel nach dem Abmelden noch da");
    assert!(check(id, Way::Pin, "482914") == Err(Status::WRONG_PASSWORD) && guard(&mia, false).is_err());
    assert!(check(id, Way::Pin, "482913") == Ok(()) && guard(&mia, false) == Ok(key), "PIN nach dem Abmelden");
    update(|accounts| accounts.set_enter(id, true)).unwrap();
    assert!(person(id).unwrap().digits.is_none());
    update(|accounts| accounts.set_enter(id, false)).unwrap();
    // Nach dem Einschalten
    forget_all_keys();
    init();
    assert!(check(id, Way::Pin, "482913") == Err(Status::NO_SUCH_LOGON_SESSION) && set_pin(id, Some("730264")) == Err(Status::NO_SUCH_LOGON_SESSION), "PIN gilt vor dem Kennwort");
    assert!(people().iter().any(|person| person.id == id && person.pin == Some(false) && person.ways().eq([Way::Password])));
    assert!(check(id, Way::Password, "geheim") == Ok(()) && check(id, Way::Pin, "482913") == Ok(()), "PIN nach dem Neustart weg");
    set_password(id, "anders").unwrap();
    assert!(check(id, Way::Pin, "482913") == Ok(()), "Das eigene neue Kennwort nimmt die PIN mit");
    set_password(id, "geheim").unwrap();
    // Für den Arbeitsspeicher
    let memory = |who: &Token, which, process| guard_of(who, which, process).unwrap();
    assert!(memory(&mia, GUARD_PROCESS, 8) == memory(&mia, GUARD_PROCESS, 8) && memory(&mia, GUARD_PROCESS, 8) != memory(&mia, GUARD_PROCESS, 12));
    assert!(memory(&mia, GUARD_EVERYONE, 8) == memory(&user.token(), GUARD_EVERYONE, 12) && memory(&mia, GUARD_EVERYONE, 8) != memory(&mia, GUARD_LOGON, 8));
    assert!(memory(&mia, GUARD_LOGON, 8) == memory(&mia, GUARD_LOGON, 12) && memory(&mia, GUARD_LOGON, 8) != memory(&user.token(), GUARD_LOGON, 8));
    assert!(guard_of(&mia, 5, 8) == Err(Status::INVALID_PARAMETER));
    // Durchprobieren bremst, auch für das richtige Kennwort.
    BRAKES.lock().entry(id).or_default().right();
    (0..4).for_each(|_| BRAKES.lock().get_mut(&id).unwrap().wrong(0));
    assert!(check(id, Way::Password, "falsch") == Err(Status::WRONG_PASSWORD));
    {
        let mut brakes = BRAKES.lock();
        let brake = brakes.get_mut(&id).unwrap();
        assert!(brake.wait(0) >= 5000, "Der fünfte Fehler bremst nicht");
        // Auf einem ausgelasteten PC rechnet das Kennwort länger als diese 5 Sekunden. Weitere Fehler verlängern sie.
        (0..4).for_each(|_| brake.wrong(time::now() / 1_000_000));
    }
    assert!(check(id, Way::Password, "geheim") == Err(Status::ACCOUNT_LOCKED_OUT));
    assert!(check(id, Way::Pin, "482913") == Err(Status::ACCOUNT_LOCKED_OUT), "An der Bremse vorbei mit der PIN");
    assert!(check(1000, Way::Password, "") == Ok(()), "Andere sind nicht gebremst");
    // Ihr Bild: Es überlebt den Neustart, kein Programm kommt an die Datei, und was kaputt ist, zählt nicht.
    let image: Vec<Color> = (0..FACE_PIXELS as u32).map(|i| i * 77 | 0x5500_0000).collect();
    assert!(face(id, 76).is_none() && set_face(id, None) == Ok(()));
    set_face(id, Some(image.clone())).unwrap();
    assert!(face(id, FACE_SIDE as i32).unwrap().iter().zip(&image).all(|(a, b)| *a == b & 0xff_ffff) && face(id, 76).unwrap().len() == 76 * 76);
    assert!((60..90).all(|side| face(id, side).is_some()) && SMALL.lock().len() <= MOST_SMALL && face(1000, 76).is_none());
    for who in [&mia, &Token::admin(), &Token::system()] {
        assert!([face_place(id), face_place(77), FACE_NEW.into()].iter().all(|place| open(place, who).is_err()), "Bild lässt sich öffnen");
    }
    FACES.lock().clear();
    SMALL.lock().clear();
    init();
    assert!(face(id, FACE_SIDE as i32).unwrap()[..] == image.iter().map(|p| p & 0xff_ffff).collect::<Vec<_>>());
    fat::replace(&face_place(id), FACE_NEW, &[1; 100]).unwrap();
    FACES.lock().clear();
    SMALL.lock().clear();
    init();
    assert!(face(id, 76).is_none(), "Beschädigtes Bild genommen");
    set_face(id, None).unwrap();
    assert!(fat::open(&face_place(id).encode_utf16().collect::<Vec<_>>()).is_err());
    update(|accounts| accounts.remove(id)).unwrap();
    assert!(set_face(id, Some(image)) == Err(Status::NO_SUCH_USER) && face(id, 76).is_none());
    assert!(name_of(id).is_none() && add("Mia", false, "") == Err(Status::USER_EXISTS), "Der alte Ordner ist noch da");
    quick(false);
    println!("Konten: OK, ein Kennwort dauert {took} ms");
}
