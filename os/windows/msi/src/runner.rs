// SPDX-License-Identifier: GPL-2.0-or-later
//! Was `msiexec` tut: den Auftrag lesen, wenn nötig nach Rechten fragen und ihn ausführen.
//!
//! Gefragt wird mit der gewöhnlichen Karte von NyuOS. Der Prozess, der danach alles darf, bekommt seinen Auftrag ausgeschrieben auf der
//! Befehlszeile, und die steht auf der Karte. Das Paket liegt oft dort, wo jedes Programm schreiben darf. Deshalb nennt der Auftrag auch die
//! Prüfsumme, und gearbeitet wird mit einer Kopie in einem Ordner, in den nur Administratoren schreiben.
use crate::{database, files::{self, wide}, host, machine::{self, Machine}, window::{Progress, Windows}};
use alloc::{boxed::Box, format, rc::Rc, string::String, vec, vec::Vec};
use client::{kernel32::CloseHandle, last_error};
use core::ptr::null;
use krypto::hash::Sha256;
use msikern::{code, install::{order::{Level, Order, What}, products::Product, Session}, summary::{self, Summary}, Mode, View};
use nt::Word;
use verbund::Source;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateMutexW(security: u64, owned: i32, name: *const u16) -> u64;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn ReleaseMutex(mutex: u64) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteExW(order: *mut Execute) -> i32;
}
/// SHELLEXECUTEINFOW
#[repr(C)]
struct Execute {
    size: u32,
    mask: u32,
    owner: Word,
    verb: *const u16,
    file: *const u16,
    parameters: *const u16,
    folder: *const u16,
    show: i32,
    result: Word,
    list: Word,
    class: Word,
    class_key: Word,
    hot_key: u32,
    icon: Word,
    process: Word,
}
const LOG_FAILURE: u32 = 1622;
const HELP: &str = "msiexec /i Paket.msi [/qn] [NAME=\"Wert\"]\n\n/i  Installieren oder ändern\n/x  Entfernen, mit Paket oder Kennung\n/f  Reparieren\n/a  Nur auspacken nach TARGETDIR\n\
    /t  Transformationen (.mst)\n/qn  Nichts anzeigen, /qb nur das Nötigste\n/l*v Datei  Protokoll schreiben";

/// Der Einstieg für `msiexec.exe`. `line` sind die Angaben ohne den Namen des Programms.
#[bridge::export]
pub unsafe extern "system" fn NyuInstaller(line: *const u16) -> u32 {
    let line = String::from_utf16_lossy(base::text::slice(line));
    let line = line.trim();
    if let Some(pipes) = line.strip_prefix("/nyu-aktion ") {
        return host::serve(pipes);
    }
    // Installiert wird immer mit 64 Bit, sonst lägen System32 und die Registry woanders.
    if size_of::<Word>() == 4 {
        return machine::start(&format!("\"{}\" {line}", host::program(false)), "", false).map_or(code::INSTALL_SERVICE_FAILURE, machine::wait);
    }
    match Order::read(line) {
        Ok(order) if order.what != What::Help => run(order),
        Err(code) if code != code::INVALID_COMMAND_LINE => code,
        _ => {
            Machine::new(Level::Full, true).show(HELP, 0x40);
            code::INVALID_COMMAND_LINE
        }
    }
}
fn run(mut order: Order) -> u32 {
    if !order.is_product() {
        order.target = files::full(&order.target);
    }
    if let Some((path, _)) = &mut order.log {
        *path = files::full(path);
    }
    if let Some(list) = order.properties.iter_mut().find(|one| one.0 == "TRANSFORMS") {
        // Der andere Prozess beginnt in einem anderen Ordner.
        let parts: Vec<String> = list.1.split(';').map(|name| if name.starts_with([':', '@', '|']) || name.is_empty() { name.into() } else { files::full(name) }).collect();
        list.1 = parts.join(";");
    }
    if order.level == Level::Full && order.asks && order.sum.is_none() && matches!(order.what, What::Install | What::Admin) {
        if let Some(code) = dialogs(&order) {
            return code;
        }
    }
    execute(order)
}
/// Zeigt die Dialoge des Pakets, wenn es welche hat. Sie laufen mit den Rechten des Benutzers, erst zum Installieren fragt die Karte.
fn dialogs(order: &Order) -> Option<u32> {
    // Was hier ausgewählt wird, soll auch das Paket sein, das danach drankommt.
    let _package = if order.is_product() { None } else { files::File::open(&order.target, files::READ, files::OPEN).ok() };
    let mut machine = Machine::new(order.level, order.asks);
    machine.title = order.target.rsplit('\\').next().unwrap_or("").into();
    let mut session = match session(order, Rc::new(machine), &order.target) {
        Ok(session) if session.has_dialogs() => session,
        Ok(_) => return None,
        Err(code) => return Some(fail(order, code)),
    };
    let order = order.clone();
    let screen = Windows::new(Box::new(move |properties| {
        let mut order = order.clone();
        properties.iter().for_each(|(name, value)| order.set(name, value));
        // Wie es ausging, sagt der letzte Dialog.
        (order.level, order.tells) = (Level::Basic, false);
        execute(order)
    }));
    Some(session.talk(screen))
}
fn execute(mut order: Order) -> u32 {
    if machine::is_admin() {
        return work(&order);
    }
    match needs_admin(&order) {
        Ok(true) if order.level == Level::Silent => refuse(&order),
        Ok(true) => elevated(&mut order),
        Ok(false) => work(&order),
        Err(code) => fail(&order, code),
    }
}
/// Ohne Anzeige fragt niemand, dann bleibt nur die Absage.
fn refuse(order: &Order) -> u32 {
    let mut machine = Machine::new(order.level, order.asks);
    if let Some((path, adds)) = &order.log {
        if machine.write_log(path, *adds).is_ok() {
            use msikern::install::world::World;
            machine.log("Fehler 1925. Dafür fehlen Administratorrechte.");
        }
    }
    code::INSTALL_FAILURE
}
/// Sagt, woran es lag, bevor es überhaupt losging.
fn fail(order: &Order, code: u32) -> u32 {
    let text = match code {
        code::UNKNOWN_PRODUCT => "Dieses Programm ist nicht installiert.",
        code::INSTALL_ALREADY_RUNNING => "Gerade läuft schon eine andere Installation. Versuch es danach noch einmal.",
        code::INSTALL_PACKAGE_OPEN_FAILED => "Das Paket ließ sich nicht öffnen.",
        code::INSTALL_PACKAGE_INVALID => "Das ist kein gültiges Installationspaket, oder es ist beschädigt.",
        code::INSTALL_PLATFORM_UNSUPPORTED => "Dieses Paket ist für einen anderen Prozessor.",
        code::PRODUCT_VERSION => "Eine andere Fassung davon ist schon installiert. Entferne sie zuerst.",
        code::INSTALL_TRANSFORM_FAILURE => "Eine Transformation passt nicht zu diesem Paket.",
        LOG_FAILURE => "Das Protokoll ließ sich dort nicht anlegen.",
        _ => "Die Installation ist gescheitert. Am PC ist alles wie vorher.",
    };
    if order.level > Level::Silent && order.asks {
        Machine::new(order.level, true).show(text, 0x10);
    }
    code
}
fn open(path: &str) -> Result<msikern::Database, u32> {
    if files::File::open(path, files::READ, files::OPEN).is_err() {
        return Err(code::INSTALL_PACKAGE_OPEN_FAILED);
    }
    database::open(path, Mode::Read).map_err(|_| code::INSTALL_PACKAGE_INVALID)
}
/// Der Auftrag als geöffnetes Paket. `copy` ist die Datei, aus der gelesen wird.
fn session(order: &Order, machine: Rc<Machine>, copy: &str) -> Result<Session, u32> {
    let line = order.start();
    let installed = |product: &Product| Session::installed(machine.clone(), product, &line).map_err(|stop| stop.code());
    if order.is_product() {
        return installed(&Product::find(&*machine, &order.target).ok_or(code::UNKNOWN_PRODUCT)?);
    }
    let mut database = open(copy)?;
    let rows = View::all(&mut database, "SELECT `Value` FROM `Property` WHERE `Property`='ProductCode'", &[]).map_err(|_| code::INSTALL_PACKAGE_INVALID)?;
    let own = rows.first().map(|row| row.text(1)).unwrap_or_default();
    let list = order.properties.iter().find(|one| one.0 == "TRANSFORMS").map_or("", |one| &one.1);
    let found = Product::find(&*machine, &own);
    let modes = order.properties.iter().find(|one| one.0 == "REINSTALLMODE").map(|one| one.1.to_lowercase());
    let renews = modes.is_some_and(|modes| modes.contains('v')) || matches!(&order.what, What::Repair(modes) if modes.contains('v'));
    match (&order.what, found) {
        (What::Admin, _) => {}
        // Was nicht da ist, geht auch nicht weg.
        (What::Install, None) if !order.properties.iter().any(|one| one.0 == "REMOVE" && one.1.eq_ignore_ascii_case("ALL")) => {}
        (_, None) => return Err(code::UNKNOWN_PRODUCT),
        (What::Remove, Some(product)) => return installed(&product),
        (_, Some(product)) => if !renews {
            let same = product.info(&*machine, "PackageCode").is_some_and(|code| code.eq_ignore_ascii_case(Summary::of(&database).text(summary::PACKAGE_CODE)));
            return if same { installed(&product) } else { Err(code::PRODUCT_VERSION) };
        },
    }
    let transforms = msikern::install::transform(&*machine, &mut database, list, &order.target).map_err(|stop| stop.code())?;
    let mut session = Session::new(machine, database, &order.target, copy, &line).map_err(|stop| stop.code())?;
    session.set_transforms(transforms);
    Ok(session)
}
fn needs_admin(order: &Order) -> Result<bool, u32> {
    session(order, Rc::new(Machine::new(Level::Silent, false)), &order.target).map(|session| session.needs_admin())
}
/// SHA-256 einer Datei, dabei kopiert, wenn `target` da ist
fn sum(source: &files::File, target: Option<&files::File>) -> Option<String> {
    let (mut hash, mut at, mut part) = (Sha256::default(), 0, vec![0u8; 1 << 18]);
    loop {
        let count = source.read(at, &mut part).ok()?;
        if count == 0 {
            break;
        }
        hash.add(&part[..count]);
        if let Some(target) = target {
            target.write(at, &part[..count]).ok()?;
        }
        at += count as u64;
    }
    Some(hash.finish().iter().map(|byte| format!("{byte:02x}")).collect())
}
/// Dasselbe noch einmal mit Administratorrechten, nachdem der Benutzer zugestimmt hat
fn elevated(order: &mut Order) -> u32 {
    const KEEP_PROCESS: u32 = 0x40;
    const SILENT: u32 = 0x400;
    const REFUSED: u32 = 1223;
    // Bis der andere fertig ist, ändert auch niemand mehr etwas daran.
    let package = if order.is_product() { None } else { files::File::open(&order.target, files::READ, files::OPEN).ok() };
    order.sum = Some(match &package {
        Some(file) => match sum(file, None) {
            Some(sum) => sum,
            None => return fail(order, code::INSTALL_PACKAGE_OPEN_FAILED),
        },
        None => "0".into(),
    });
    let (verb, file, line) = (wide("runas"), wide(host::program(false)), wide(&order.line()));
    let mut ask = Execute { size: size_of::<Execute>() as u32, mask: KEEP_PROCESS | SILENT, owner: 0, verb: verb.as_ptr(), file: file.as_ptr(), parameters: line.as_ptr(), folder: null(), show: 1, result: 0, list: 0, class: 0,
        class_key: 0, hot_key: 0, icon: 0, process: 0 };
    if unsafe { ShellExecuteExW(&mut ask) } == 0 || ask.process == 0 {
        return if last_error() == REFUSED { code::USER_EXIT } else { fail(order, code::INSTALL_FAILURE) };
    }
    machine::wait(ask.process.into())
}
/// Hält fest, dass gerade installiert wird. Eine zweite Installation wartet nicht, sie endet sofort.
struct Turn(u64);
impl Turn {
    fn take() -> Option<Turn> {
        const TIMEOUT: u32 = 258;
        unsafe {
            let mutex = CreateMutexW(0, 0, wide(r"Global\_MSIExecute").as_ptr());
            if mutex == 0 {
                return None;
            }
            if WaitForSingleObject(mutex, 0) == TIMEOUT {
                CloseHandle(mutex);
                return None;
            }
            Some(Turn(mutex))
        }
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}
fn work(order: &Order) -> u32 {
    let mut machine = Machine::new(order.level, order.asks);
    if let Some((path, adds)) = &order.log {
        if machine.write_log(path, *adds).is_err() {
            return fail(order, LOG_FAILURE);
        }
    }
    let Some(turn) = Turn::take() else { return fail(order, code::INSTALL_ALREADY_RUNNING) };
    use msikern::install::world::World;
    let folder = if order.is_product() { None } else { machine.work_folder() };
    let copy = match &folder {
        None => order.target.clone(),
        Some(folder) => match copied(order, folder) {
            Ok(copy) => copy,
            Err(code) => return fail(order, code),
        },
    };
    let code = carry_out(order, machine, &copy, turn);
    if folder.is_some() {
        unsafe { client::kernel32::DeleteFileW(wide(&copy).as_ptr()) };
    }
    code
}
fn copied(order: &Order, folder: &str) -> Result<String, u32> {
    let source = files::File::open(&order.target, files::READ, files::OPEN).map_err(|_| code::INSTALL_PACKAGE_OPEN_FAILED)?;
    let copy = machine::fresh(folder);
    const NEW: u32 = 1;
    let target = files::File::open(&copy, files::READ | files::WRITE, NEW).map_err(|_| code::INSTALL_FAILURE)?;
    let own = sum(&source, Some(&target));
    drop(target);
    // Es zählt das Paket, dem der Benutzer zugestimmt hat.
    if own.is_none() || order.sum.is_some() && order.sum != own {
        unsafe { client::kernel32::DeleteFileW(wide(&copy).as_ptr()) };
        return Err(if own.is_none() { code::INSTALL_FAILURE } else { code::INSTALL_PACKAGE_INVALID });
    }
    Ok(copy)
}
fn carry_out(order: &Order, mut machine: Machine, copy: &str, turn: Turn) -> u32 {
    const YES_NO: u32 = 0x24;
    const YES: i32 = 6;
    machine.title = order.target.rsplit('\\').next().unwrap_or("").into();
    let machine = Rc::new(machine);
    let mut session = match session(order, machine.clone(), copy) {
        Ok(session) => session,
        Err(code) => return fail(order, code),
    };
    let (name, maker) = (session.get("ProductName"), session.get("Manufacturer"));
    let removes = session.get("REMOVE") == "ALL";
    // Wer schon auf der Karte zugestimmt hat, wird nicht noch einmal gefragt.
    if order.level == Level::Full && order.asks && order.sum.is_none() {
        let from = if maker.is_empty() || removes { String::new() } else { format!(" von {maker}") };
        let what = match (&order.what, removes) {
            (_, true) => "entfernen",
            (What::Admin, _) => "auspacken",
            (What::Repair(_), _) => "reparieren",
            _ => "installieren",
        };
        if machine.show(&format!("„{name}“{from} {what}?"), YES_NO) != YES {
            return code::USER_EXIT;
        }
    }
    if order.level > Level::Silent {
        let does = if removes { "Wird entfernt" } else if order.what == What::Admin { "Wird ausgepackt" } else { "Wird installiert" };
        *machine.progress.borrow_mut() = Some(Progress::new(&name, does, order.asks || order.level == Level::Basic));
    }
    let code = session.install();
    drop(session);
    // Die Meldung am Ende hält keine andere Installation mehr auf.
    drop(turn);
    machine.progress.take();
    let done = matches!(code, code::SUCCESS | code::SUCCESS_REBOOT_REQUIRED);
    if !done && code != code::USER_EXIT && !machine.told.get() {
        return fail(order, code);
    }
    if done && order.tells && order.level > Level::Silent {
        let restart = if code == code::SUCCESS { "" } else { " Starte den PC neu, damit alles wirkt." };
        machine.show(&format!("„{name}“ ist {}.{restart}", if removes { "entfernt" } else { "installiert" }), 0x40);
    }
    code
}
