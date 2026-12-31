// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Aufpasser: Er läuft ohne Fenster und startet Automationen, wenn eine Datei, ein Datenträger oder ein Programm dazukommt. Es gibt ihn nur, solange
//! ihn eine braucht.
use crate::{real::{self, Order}, store::Store, sys::{self, Turn}};
use ablauf::{kind::{Kind, ENDS}, place::{ending, join, split}, run::{fits, Begin}, watch::{Pace, Seen}, Bag, Flow};
use alloc::{boxed::Box, collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use client::{kernel32::*, Mutex};
use core::sync::atomic::AtomicBool;
use gui::wide;

pub const NAME: &str = "|aufpasser";
const PAUSE: u32 = 2000;
static NEVER: AtomicBool = AtomicBool::new(false);

/// Was der Aufpasser mit dem Faden teilt, der die Automation ausführt
struct Shared {
    file: String,
    /// Womit sie als Nächstes beginnt. Mehrere Dateien zugleich sind ein Lauf.
    open: Mutex<(Vec<Bag>, bool)>,
    made: Mutex<Vec<String>>,
}
struct Watched {
    flow: Flow,
    shared: Arc<Shared>,
    seen: Seen,
    /// Meldet, wenn sich im Ordner etwas tut. Ohne sie wird jedes Mal nachgesehen.
    change: Option<u64>,
    pace: Pace,
    /// Löst sich nur noch selbst aus und wartet, bis jemand sie ändert.
    held: bool,
    ran: bool,
    began: bool,
}
impl Drop for Watched {
    fn drop(&mut self) {
        if let Some(change) = self.change {
            unsafe { sys::FindCloseChangeNotification(change) };
        }
    }
}
#[bridge::callback]
unsafe extern "system" fn work(own: u64) -> u32 {
    let shared = *Box::from_raw(own as *mut Arc<Shared>);
    let store = Store::new();
    loop {
        let bags = {
            let mut open = shared.open.lock();
            if open.0.is_empty() {
                open.1 = false;
                return 0;
            }
            core::mem::take(&mut open.0)
        };
        // Vielleicht ist sie inzwischen aus oder anders.
        let Some(auto) = store.one(&shared.file).filter(|auto| auto.is_ready()) else { continue };
        let Some(start) = auto.flow.start().map(|start| start.id) else { continue };
        let begin = Begin::Again(bags.into_iter().map(|bag| (start, bag)).collect());
        let done = real::carry_out(&store, Order { file: &auto.file, flow: &auto.flow, begin: Some(begin), dry: false, window: 0 }, &NEVER, &|_| {});
        shared.made.lock().extend(done.made);
    }
}
impl Watched {
    unsafe fn new(file: String, flow: Flow) -> Self {
        let start = flow.start();
        let folder = start.filter(|start| start.kind == Kind::File).map(|start| start.get("Ordner"));
        // FILE_NOTIFY_CHANGE_FILE_NAME, _SIZE, _LAST_WRITE
        let change = folder.map(|folder| sys::FindFirstChangeNotificationW(wide(folder).as_ptr(), 0, 1 | 8 | 0x10)).filter(|&change| change != u64::MAX);
        Watched { shared: Arc::new(Shared { file, open: Mutex::new((Vec::new(), false)), made: Mutex::new(Vec::new()) }), flow, seen: Seen::default(), change, pace: Pace::default(), held: false, ran: false, began: false }
    }
    unsafe fn starts(&mut self, bags: Vec<Bag>) {
        if bags.is_empty() || self.held {
            return;
        }
        if self.pace.starts(sys::now()) {
            self.held = true;
            let mut world = real::teller(&self.flow.name);
            _ = world.notify("Angehalten: Sie löst sich immer wieder selbst aus. Ändere sie, dann läuft sie weiter.", false);
            return;
        }
        let mut open = self.shared.open.lock();
        open.0.extend(bags);
        if !open.1 {
            let own = Box::into_raw(Box::new(self.shared.clone()));
            let thread = sys::CreateThread(0, 0, work, own as u64, 0, 0);
            open.1 = thread != 0;
            if thread == 0 { drop(Box::from_raw(own)) } else { CloseHandle(thread); }
        }
    }
    /// Neue Dateien in ihrem Ordner
    unsafe fn look(&mut self) -> Vec<Bag> {
        let Some(start) = self.flow.start() else { return Vec::new() };
        let (folder, sort) = (String::from(start.get("Ordner")), String::from(start.get("Art")));
        let changed = match self.change {
            Some(change) => sys::WaitForSingleObject(change, 0) == 0 && sys::FindNextChangeNotification(change) != 0,
            None => true,
        };
        for path in core::mem::take(&mut *self.shared.made.lock()) {
            let (home, name) = split(&path);
            if ablauf::place::is_same(home, &folder) {
                self.seen.skip(name);
            }
        }
        if !changed && !self.seen.is_waiting() && self.began {
            return Vec::new();
        }
        // Solange sie läuft, legt sie vielleicht selbst etwas hierher.
        if self.shared.open.lock().1 {
            self.began = false;
            return Vec::new();
        }
        let Ok(list) = sys::list(&folder) else { return Vec::new() };
        self.began = true;
        let now: Vec<(String, u64, u64)> = list.iter().filter(|one| !one.1.is_folder()).map(|(name, found)| (name.clone(), sys::size(found), found.written())).collect();
        self.seen.look(&now, |name| sys::is_free(&join(&folder, name))).into_iter().filter(|name| fits(&Bag::default().with("Endung", ending(name)), &sort)).filter_map(|name| real::found_file(&join(&folder, &name))).collect()
    }
}
pub unsafe fn run() -> u32 {
    let Some(_turn) = Turn::try_take(NAME) else { return 0 };
    let mut store = Store::new();
    let mut all: BTreeMap<String, Watched> = BTreeMap::new();
    // Welche Datenträger schon da waren, sobald jemand auf neue wartet
    let (mut drives, mut first) = (None::<Vec<char>>, true);
    loop {
        if first || store.is_old() {
            first = false;
            let mut fresh: BTreeMap<String, Flow> = store.read().0.into_iter().filter(|auto| auto.is_ready() && auto.flow.start().is_some_and(|start| start.kind.is_watched())).map(|auto| (auto.file, auto.flow)).collect();
            all.retain(|file, own| fresh.get(file) == Some(&own.flow));
            fresh.retain(|file, _| !all.contains_key(file));
            for (file, flow) in fresh {
                all.insert(file.clone(), Watched::new(file, flow));
            }
            if all.is_empty() {
                return 0;
            }
        }
        let now = all.values().any(|own| own.flow.start().is_some_and(|start| start.kind == Kind::Drive)).then(|| sys::drives());
        let new: Vec<char> = match (&now, &drives) {
            (Some(now), Some(old)) => now.iter().filter(|letter| !old.contains(letter)).copied().collect(),
            _ => Vec::new(),
        };
        drives = now;
        let programs: Vec<(String, String)> = all.iter().filter_map(|(file, own)| own.flow.start().filter(|start| start.kind == Kind::Program).map(|start| (file.clone(), start.get("Programm").into()))).collect();
        let running = if programs.is_empty() { Vec::new() } else { sys::running(&programs.iter().map(|one| one.1.clone()).collect::<Vec<_>>()) };
        for ((file, program), runs) in programs.iter().zip(running) {
            let Some(own) = all.get_mut(file) else { continue };
            let wanted = own.flow.start().is_some_and(|start| (start.get("Wann") == ENDS) != runs);
            let changed = own.began && own.ran != runs;
            (own.began, own.ran) = (true, runs);
            if changed && wanted {
                own.starts(Vec::from([Bag::default().with("Programm", program)]));
            }
        }
        for own in all.values_mut() {
            match own.flow.start().map(|start| start.kind) {
                Some(Kind::File) => {
                    let bags = own.look();
                    own.starts(bags);
                }
                Some(Kind::Drive) => own.starts(new.iter().map(|letter| real::drive(*letter)).collect()),
                _ => {}
            }
        }
        Sleep(PAUSE);
    }
}
