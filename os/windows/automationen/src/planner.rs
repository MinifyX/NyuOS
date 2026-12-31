// SPDX-License-Identifier: GPL-2.0-or-later
//! Trägt die Automationen in die Aufgabenplanung ein. Sie antwortet manchmal erst nach einer Weile, darum geschieht das nebenher.
use crate::{guard, plan, sys::{self, Turn}};
use ablauf::plan::{folder, path, task, watcher, watcher_path};
use ablaufblatt::Auto;
use alloc::{boxed::Box, collections::BTreeMap, format, string::{String, ToString}, sync::Arc, vec::Vec};
use client::{kernel32::*, Mutex};
use core::ptr::null;

const UNREACHABLE: u32 = 0x8007_06ba;
/// Was in der Aufgabenplanung stehen soll: Pfad, woran eine Änderung zu erkennen ist, und die Beschreibung
#[derive(Clone, Default)]
struct Wanted {
    tasks: Vec<(String, String, String)>,
    watches: bool,
}
struct Inner {
    wanted: Mutex<Option<Wanted>>,
    said: Mutex<Option<String>>,
    wake: u64,
    /// Gesetzt, wenn nichts mehr zu tun ist
    idle: u64,
    user: String,
    /// Kennung des Kontos, `S-1-5-…`
    owner: Option<String>,
}
pub struct Planner {
    inner: Arc<Inner>,
    last: Option<Vec<(String, String)>>,
    /// Wann zuletzt nachgesehen wurde, ob der Aufpasser noch da ist
    looked: u64,
}
fn set(path: &str, text: &str) -> Result<(), u32> {
    // TASK_CREATE_OR_UPDATE
    plan::ask(plan::to(plan::SET, path).text(&text.encode_utf16().collect::<Vec<u16>>()).number(6)).map(drop)
}
/// `known`: was dieses Fenster schon eingetragen hat
unsafe fn carry_out(Inner { user, owner, .. }: &Inner, wanted: &Wanted, known: &mut BTreeMap<String, String>) -> Result<(), u32> {
    let there = match plan::list(&folder(user), true) {
        Ok([_, tasks]) => tasks,
        Err(UNREACHABLE) => return Err(UNREACHABLE),
        // Den Ordner gibt es erst mit der ersten Aufgabe.
        Err(_) => Vec::new(),
    };
    let is_there = |path: &str| there.iter().any(|other| other.eq_ignore_ascii_case(path));
    let guard = watcher_path(user);
    let mut result = Ok(());
    for old in there.iter().filter(|old| !(wanted.watches && old.eq_ignore_ascii_case(&guard)) && !wanted.tasks.iter().any(|new| new.0.eq_ignore_ascii_case(old))) {
        known.remove(old);
        result = result.and(plan::ask(plan::to(plan::DELETE, old)).map(drop));
    }
    for (path, key, text) in &wanted.tasks {
        // Was schon dort steht und hier niemand geändert hat, bleibt.
        if !is_there(path) || known.get(path).is_some_and(|old| old != key) {
            result = result.and(set(path, text));
        }
        known.insert(path.clone(), key.clone());
    }
    if wanted.watches {
        if !is_there(&guard) {
            result = result.and(watcher(&sys::own_path(), owner.as_deref()).map_or(Err(1), |text| set(&guard, &text)));
        }
        if !Turn::is_taken(guard::NAME) {
            result = result.and(plan::ask(plan::to(plan::RUN, &guard).text(&[]).number(1)).map(drop));
        }
    }
    result
}
#[bridge::callback]
unsafe extern "system" fn run(own: u64) -> u32 {
    let inner = *Box::from_raw(own as *mut Arc<Inner>);
    let mut known = BTreeMap::new();
    loop {
        let wanted = {
            let mut open = inner.wanted.lock();
            if open.is_none() {
                sys::SetEvent(inner.idle);
            }
            open.take()
        };
        let Some(wanted) = wanted else {
            sys::WaitForSingleObject(inner.wake, u32::MAX);
            continue;
        };
        if let Err(code) = carry_out(&inner, &wanted, &mut known) {
            *inner.said.lock() = Some(if code == UNREACHABLE { "Die Aufgabenplanung antwortet nicht. Von selbst läuft gerade nichts.".into() } else { format!("Das ließ sich nicht einplanen. Fehler 0x{code:08x}") });
        }
    }
}
impl Planner {
    pub unsafe fn start() -> Self {
        let inner = Arc::new(Inner { wanted: Mutex::new(None), said: Mutex::new(None), wake: sys::CreateEventW(0, 0, 0, null()), idle: sys::CreateEventW(0, 1, 0, null()), user: rahmen::variable("USERNAME"), owner: sys::own_sid() });
        let own = Box::into_raw(Box::new(inner.clone()));
        let thread = sys::CreateThread(0, 0, run, own as u64, 0, 0);
        if thread == 0 { drop(Box::from_raw(own)) } else { CloseHandle(thread); }
        Planner { inner, last: None, looked: 0 }
    }
    /// Trägt ein, was sich seit dem letzten Mal geändert hat.
    pub unsafe fn tell(&mut self, autos: &[Auto], now: i64) {
        let ready = || autos.iter().filter(|auto| auto.is_ready());
        let user = &self.inner.user;
        let watches = ready().any(|auto| auto.flow.start().is_some_and(|start| start.kind.is_watched()));
        let program = sys::own_path();
        let tasks: Vec<(String, String, String)> = ready().filter_map(|auto| {
            let start = auto.flow.start()?;
            Some((path(user, &auto.file), format!("{:?} {:?}", start.kind, start.values), task(&auto.flow, &auto.file, &program, self.inner.owner.as_deref(), now)?))
        }).collect();
        let mut brief: Vec<(String, String)> = tasks.iter().map(|one| (one.0.clone(), one.1.clone())).collect();
        if watches {
            brief.push((watcher_path(user), String::new()));
        }
        // Der Aufpasser kann abgestürzt sein.
        let tick = GetTickCount64();
        let gone = watches && tick > self.looked + 20_000 && {
            self.looked = tick;
            !Turn::is_taken(guard::NAME)
        };
        if self.last.as_ref() == Some(&brief) && !gone {
            return;
        }
        self.last = Some(brief);
        let mut open = self.inner.wanted.lock();
        sys::ResetEvent(self.inner.idle);
        *open = Some(Wanted { tasks, watches });
        drop(open);
        sys::SetEvent(self.inner.wake);
    }
    /// Das Fenster geht zu: Was noch einzutragen ist, wird es vorher.
    pub unsafe fn finish(&mut self, autos: &[Auto], now: i64) {
        self.tell(autos, now);
        sys::WaitForSingleObject(self.inner.idle, 5000);
    }
    pub fn said(&self) -> Option<String> {
        self.inner.said.lock().take().map(|text| text.to_string())
    }
}
