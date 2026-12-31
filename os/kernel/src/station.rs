// SPDX-License-Identifier: GPL-2.0-or-later
//! Fensterstationen und Desktops wie bei Windows. Browser stecken ihre Hilfsprozesse in eigene, damit deren Fenster mit
//! denen des Benutzers nichts zu tun haben.
//!
//! Jeder Benutzer hat eine erste Station, und nur deren erster Desktop ist je zu sehen. Fenster auf den anderen gibt es,
//! aber sie bekommen keine Eingaben, und umgeschaltet wird nicht. Alle leben, solange jemand sie benutzt.
use crate::{
    scheduler::Mutex,
    security::{Descriptor, Maker, Sid, Token},
    services,
};
use nt::Status;
use alloc::{format, string::String, sync::{Arc, Weak}, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

const FIRST_STATION: &str = "WinSta0";
const FIRST_DESK: &str = "Default";
/// Je Benutzer, und Desktops je Station
const MOST_STATIONS: usize = 32;
const MOST_DESKS: usize = 256;

/// Wer herankommt, und wie hoch man dafür mindestens stehen muss, um etwas zu ändern. Die ersten gehören allen Programmen
/// des Benutzers, ändern darf dort aber keines, das eingesperrt ist.
struct Guard(Option<(Maker, AtomicU32)>);
impl Guard {
    fn new(token: &Token) -> Self {
        let maker = Maker::of(token);
        let level = AtomicU32::new(maker.level());
        Guard(Some((maker, level)))
    }
    /// Für Programme, die danach fragen. `all`: alle Rechte bei dieser Art
    fn rights(&self, seat: u32, all: u32) -> Descriptor {
        match &self.0 {
            None => Descriptor::mixed(Sid::account(seat), [(0, all, Sid::account(seat)), (0, all, Sid::system())]),
            Some((maker, level)) => maker.rights_to(all).at_level(level.load(Relaxed)),
        }
    }
    /// Browser senken die Stufe, damit ihre eingesperrten Hilfsprozesse auf dem eigenen Desktop Fenster öffnen dürfen.
    /// Über die eigene hinaus geht es nicht, und an den ersten ändert niemand etwas.
    fn set_level(&self, level: u32, token: &Token) -> Result<(), Status> {
        let (_, own) = self.0.as_ref().ok_or(Status::ACCESS_DENIED)?;
        if level > token.level() {
            return Err(Status::INVALID_LABEL);
        }
        own.store(level, Relaxed);
        Ok(())
    }
    /// `None` = gar nicht, sonst ob er etwas ändern darf
    fn admits(&self, token: &Token) -> Option<bool> {
        match &self.0 {
            None => Some(!token.is_confined()),
            Some((maker, level)) => maker.admits(token).then(|| token.level() >= level.load(Relaxed)),
        }
    }
}

pub struct Station {
    pub name: String,
    seat: u32,
    guard: Guard,
    desks: Mutex<Vec<Weak<Desk>>>,
}
pub struct Desk {
    pub id: u32,
    pub name: String,
    pub station: Arc<Station>,
    guard: Guard,
}
static STATIONS: Mutex<Vec<Weak<Station>>> = Mutex::new(Vec::new());

/// Groß und klein zählt nicht.
fn is_named(name: &str, wanted: &str) -> bool {
    name.chars().flat_map(char::to_lowercase).eq(wanted.chars().flat_map(char::to_lowercase))
}
fn check_name(name: &str) -> Result<(), Status> {
    if name.contains('\\') { Err(Status::OBJECT_PATH_SYNTAX_BAD) } else { Ok(()) }
}

impl Station {
    /// Die erste, nur dort sind Zwischenablage und Bildschirm.
    pub fn is_first(&self) -> bool {
        self.guard.0.is_none()
    }
    pub fn admits(&self, token: &Token) -> Option<bool> {
        self.guard.admits(token)
    }
    pub fn rights(&self) -> Descriptor {
        self.guard.rights(self.seat, 0xf_037f)
    }
    pub fn set_level(&self, level: u32, token: &Token) -> Result<(), Status> {
        self.guard.set_level(level, token)
    }
    fn find(&self, name: &str) -> Option<Arc<Desk>> {
        self.desks.lock().iter().filter_map(Weak::upgrade).find(|desk| is_named(&desk.name, name))
    }
    pub fn names(&self) -> Vec<String> {
        let desks: Vec<_> = self.desks.lock().iter().filter_map(Weak::upgrade).collect();
        desks.iter().map(|desk| desk.name.clone()).collect()
    }
    /// Legt einen an oder liefert den, der schon so heißt. Dazu, ob es ihn schon gab.
    fn add(self: &Arc<Self>, name: &str, guard: Guard) -> Result<(Arc<Desk>, bool), Status> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let mut desks = self.desks.lock();
        desks.retain(|desk| desk.strong_count() != 0);
        if let Some(desk) = desks.iter().filter_map(Weak::upgrade).find(|desk| is_named(&desk.name, name)) {
            return Ok((desk, true));
        }
        if desks.len() >= MOST_DESKS || desks.try_reserve(1).is_err() {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        let desk = Arc::new(Desk { id: NEXT.fetch_add(1, Relaxed), name: name.into(), station: self.clone(), guard });
        desks.push(Arc::downgrade(&desk));
        Ok((desk, false))
    }
}
impl Desk {
    /// Der, den der Benutzer sieht, wenn er sich angemeldet hat
    pub fn is_first(&self) -> bool {
        self.guard.0.is_none()
    }
    pub fn admits(&self, token: &Token) -> Option<bool> {
        self.guard.admits(token)
    }
    pub fn rights(&self) -> Descriptor {
        self.guard.rights(self.station.seat, 0xf_01ff)
    }
    pub fn set_level(&self, level: u32, token: &Token) -> Result<(), Status> {
        self.guard.set_level(level, token)
    }
}

fn add_station(seat: u32, name: &str, guard: Guard) -> Result<(Arc<Station>, bool), Status> {
    let mut stations = STATIONS.lock();
    stations.retain(|station| station.strong_count() != 0);
    let own = || stations.iter().filter_map(Weak::upgrade).filter(|station| station.seat == seat);
    if let Some(station) = own().find(|station| is_named(&station.name, name)) {
        return Ok((station, true));
    }
    if guard.0.is_some() && own().count() >= MOST_STATIONS || stations.try_reserve(1).is_err() {
        return Err(Status::INSUFFICIENT_RESOURCES);
    }
    let station = Arc::new(Station { name: name.into(), seat, guard, desks: Mutex::new(Vec::new()) });
    stations.push(Arc::downgrade(&station));
    Ok((station, false))
}
/// Der gewöhnliche Desktop dieses Benutzers
pub fn first(seat: u32) -> Result<Arc<Desk>, Status> {
    let name = if seat == services::SEAT { "Service-0x0-3e7$" } else { FIRST_STATION };
    Ok(add_station(seat, name, Guard(None))?.0.add(FIRST_DESK, Guard(None))?.0)
}

pub fn find_station(seat: u32, name: &str, token: &Token) -> Result<(Arc<Station>, bool), Status> {
    check_name(name)?;
    let station = {
        let stations = STATIONS.lock();
        let mut own = stations.iter().filter_map(Weak::upgrade).filter(|station| station.seat == seat);
        own.find(|station| is_named(&station.name, name))
    };
    let station = station.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
    let may_change = station.admits(token).ok_or(Status::ACCESS_DENIED)?;
    Ok((station, may_change))
}
/// Einen Namen aussuchen dürfen nur Administratoren. Ohne kommt immer dieselbe für diesen Benutzer und diese Rechte.
pub fn open_or_create_station(seat: u32, name: Option<&str>, token: &Token) -> Result<(Arc<Station>, bool), Status> {
    if token.is_confined() || name.is_some() && !token.is_admin() {
        return Err(Status::ACCESS_DENIED);
    }
    let own = format!("Service-0x{:x}-{seat:x}$", u32::from(token.is_admin()));
    let name = name.unwrap_or(&own);
    check_name(name)?;
    let (station, _) = add_station(seat, name, Guard::new(token))?;
    let may_change = station.admits(token).ok_or(Status::ACCESS_DENIED)?;
    Ok((station, may_change))
}
pub fn find_desk(station: &Station, name: &str, token: &Token) -> Result<(Arc<Desk>, bool), Status> {
    check_name(name)?;
    let desk = station.find(name).ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
    let may_change = desk.admits(token).ok_or(Status::ACCESS_DENIED)?;
    Ok((desk, may_change))
}
pub fn open_or_create_desk(station: &Arc<Station>, name: &str, token: &Token) -> Result<(Arc<Desk>, bool), Status> {
    check_name(name)?;
    let (desk, _) = station.add(name, Guard::new(token))?;
    let may_change = desk.admits(token).ok_or(Status::ACCESS_DENIED)?;
    Ok((desk, may_change))
}
/// `Desktop` in der eigenen Station oder `Station\Desktop`, so nennt ihn, wer ein Programm dort startet.
pub fn by_path(own: &Arc<Station>, seat: u32, path: &str, token: &Token) -> Result<Arc<Desk>, Status> {
    let (station, name) = match path.split_once('\\') {
        Some((station, name)) => (find_station(seat, station, token)?.0, name),
        None => (own.clone(), path),
    };
    Ok(find_desk(&station, name, token)?.0)
}
/// Namen aller Stationen dieses Benutzers, an die er herankommt
pub fn names(seat: u32, token: &Token) -> Vec<String> {
    let all: Vec<_> = STATIONS.lock().iter().filter_map(Weak::upgrade).collect();
    all.iter().filter(|station| station.seat == seat && station.admits(token).is_some()).map(|station| station.name.clone()).collect()
}

/// Wo ein Prozess gerade ist. Ein Handle 0 gibt es noch nicht, es entsteht erst, wenn das Programm danach fragt.
pub struct Place {
    pub station: Arc<Station>,
    pub station_handle: u64,
    /// Darf er dort Desktops anlegen?
    pub may_create: bool,
    pub desk: Arc<Desk>,
    pub desk_handle: u64,
}
impl Place {
    pub fn new(desk: Arc<Desk>, token: &Token) -> Self {
        Place { station: desk.station.clone(), station_handle: 0, may_create: desk.station.admits(token) == Some(true), desk, desk_handle: 0 }
    }
}
/// Ein Desktop, den sich ein Thread selbst ausgesucht hat
#[derive(Clone)]
pub struct Chosen {
    pub desk: Arc<Desk>,
    pub handle: u64,
    /// Darf er dort Fenster öffnen?
    pub may_open: bool,
}
