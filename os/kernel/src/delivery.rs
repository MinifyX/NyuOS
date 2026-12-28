// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie das Ergebnis eines Auftrags im Hintergrund (überlappte Ein- und Ausgabe) ans Programm kommt: erst in seinen
//! Speicher, dann über das Ereignis und den Port. Anschlüsse, Leitungen und Dateien benutzen dasselbe.
use crate::{memory::space::Space, object::{Completion, Slot}, process::Process, scheduler::{Event, Mutex}};
use alloc::{sync::Arc, vec::Vec};
use nt::{net::{SocketBuffer, SKIP_EVENT, SKIP_PORT_ON_SUCCESS}, Status};

/// So viel wird höchstens am Stück zwischen Kernel und Programm bewegt.
pub const PIECE: usize = 64 * 1024;
pub const MOST_PER_PLACE: usize = 128;
const MOST_PER_PROCESS: usize = 2048;
const MOST: usize = 8192;
/// Die letzten Plätze bekommt nur, wer selbst erst wenige hat.
const SPARE: usize = 1024;
const FEW: usize = 64;

/// Threads in `wait`: Prozess und OVERLAPPED
static WAITERS: Mutex<Vec<(u32, u64, Arc<Event>)>> = Mutex::new(Vec::new());

/// Darf ein Prozess mit `own` offenen Aufträgen bei insgesamt `total` noch einen stellen?
pub fn admits(own: usize, total: usize) -> bool {
    own < MOST_PER_PROCESS && total < MOST && (own < FEW || total < MOST - SPARE)
}

/// Wohin das Ergebnis geht
pub struct Delivery {
    pub process: Arc<Process>,
    pub thread: u32,
    pub overlapped: u64,
    /// Womit sich das Ergebnis am Port meldet, meistens auch `overlapped`
    pub context: u64,
    pub event: Option<Arc<Event>>,
    pub port: Option<(Slot, u64)>,
    /// Gehört er zu einem Port, überlebt er den Thread, der ihn gestellt hat.
    pub lasting: bool,
    /// Klappt er sofort, kommt nichts an den Port.
    pub skip: bool,
}
impl Delivery {
    /// `fill` legt die Daten ab. `immediate`: Der Aufrufer erfährt das Ergebnis selbst.
    pub fn finish(self, mut status: Status, mut count: u64, immediate: bool, fill: impl FnOnce(&mut Space) -> Result<(), Status>) {
        if let Some(space) = self.process.space.lock().as_mut() {
            if let Err(error) = fill(space) {
                (status, count) = (error, 0);
            }
            // Zuletzt der Status, danach darf das Programm den Speicher wieder benutzen.
            let _ = match self.process.block_32 {
                Some(_) => space.put(self.overlapped + 4, &(count as u32).to_le_bytes()).and_then(|()| space.publish_32(self.overlapped, status.0)),
                None => space.put(self.overlapped + 8, &count.to_le_bytes()).and_then(|()| space.publish(self.overlapped, status.0.into())),
            };
        }
        WAITERS.lock().iter().filter(|(process, overlapped, _)| (*process, *overlapped) == (self.process.id, self.overlapped))
            .for_each(|(_, _, event)| event.set());
        if immediate && status.0 >> 30 == 3 {
            return; // Das meldet der Aufruf selbst, sonst niemand.
        }
        if let Some(event) = &self.event {
            event.set();
        }
        if let Some((slot, key)) = self.port {
            if !(immediate && self.skip && status == Status::SUCCESS) {
                slot.fill([key, self.context, status.0.into(), count]);
            }
        }
    }
}

/// Der Port, an dem die Ergebnisse eines Handles ankommen
#[derive(Default)]
pub struct Binding {
    port: Option<(Arc<Completion>, u64)>,
    mode: u32,
}
impl Binding {
    pub fn bind(&mut self, port: Option<Arc<Completion>>, key: u64, mode: u32) -> Result<(), Status> {
        if mode & !(SKIP_PORT_ON_SUCCESS | SKIP_EVENT) != 0 || port.is_some() && self.port.is_some() {
            return Err(Status::INVALID_PARAMETER);
        }
        if let Some(port) = port {
            self.port = Some((port, key));
        }
        self.mode |= mode;
        Ok(())
    }
    /// Für `slot`, ohne dabei eine Sperre zu halten
    pub fn target(&self) -> Target {
        Target { port: self.port.clone(), mode: self.mode }
    }
}
pub struct Target {
    port: Option<(Arc<Completion>, u64)>,
    mode: u32,
}
impl Target {
    /// Platz am Port, `lasting` und `skip`. `quiet`: Dieses eine Ergebnis soll nicht an den Port.
    pub fn slot(self, quiet: bool) -> Result<(Option<(Slot, u64)>, bool, bool), Status> {
        let lasting = self.port.is_some();
        let port = self.port.filter(|_| !quiet).map(|(port, key)| Ok((Slot::new(port)?, key))).transpose()?;
        Ok((port, lasting, self.mode & SKIP_PORT_ON_SUCCESS != 0))
    }
}

/// Teilt `length` Bytes ab `skip` auf die Puffer auf.
pub fn pieces(buffers: &[SocketBuffer], mut skip: u64, length: usize,
    mut work: impl FnMut(u64, core::ops::Range<usize>) -> Result<(), Status>) -> Result<(), Status> {
    let mut done = 0;
    for buffer in buffers {
        let size = u64::from(buffer.length);
        if skip >= size {
            skip -= size;
            continue;
        }
        let count = ((size - skip) as usize).min(length - done);
        if count > 0 {
            work(buffer.data.checked_add(skip).ok_or(Status::ACCESS_VIOLATION)?, done..done + count)?;
        }
        done += count;
        skip = 0;
    }
    Ok(())
}
pub fn space(length: usize) -> Result<Vec<u8>, Status> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(length).map_err(|_| Status::NO_MEMORY)?;
    bytes.resize(length, 0);
    Ok(bytes)
}
pub fn load(process: &Process, buffers: &[SocketBuffer], skip: u64, length: usize) -> Result<Vec<u8>, Status> {
    let mut bytes = space(length)?;
    let mut space = process.space.lock();
    let space = space.as_mut().ok_or(Status::PROCESS_IS_TERMINATING)?;
    pieces(buffers, skip, length, |address, range| space.get(address, &mut bytes[range]))?;
    Ok(bytes)
}
pub fn copy(buffers: &[SocketBuffer]) -> Result<Vec<SocketBuffer>, Status> {
    let mut copy = Vec::new();
    copy.try_reserve_exact(buffers.len()).map_err(|_| Status::NO_MEMORY)?;
    copy.extend_from_slice(buffers);
    Ok(copy)
}

/// Wartet, bis `is_ready` zutrifft. Nachgesehen wird nach jedem Ergebnis für dieses OVERLAPPED.
pub fn wait(process: u32, overlapped: u64, deadline: u64, mut is_ready: impl FnMut() -> Result<bool, Status>) -> Result<bool, Status> {
    let event = Arc::new(Event::new(false));
    {
        let mut waiters = WAITERS.lock();
        waiters.try_reserve(1).map_err(|_| Status::NO_MEMORY)?;
        waiters.push((process, overlapped, event.clone()));
    }
    let result = loop {
        match is_ready() {
            Ok(false) if event.wait_program(deadline) => {}
            result => break result,
        }
    };
    WAITERS.lock().retain(|(_, _, other)| !Arc::ptr_eq(other, &event));
    result
}
