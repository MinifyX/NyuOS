// SPDX-License-Identifier: GPL-2.0-or-later
//! Grafikkarte der VM (virtio-gpu, Virtual I/O Device 1.x, Abschnitt „GPU Device“).
//!
//! Das Bild liegt im eigenen Speicher, die Karte holt sich die geänderten Teile selbst ab. Beim Start zeigt sie, was die
//! Firmware eingerichtet hat. Erst mit `adopt` gehört der Bildschirm dem Treiber, nach `leave` wieder der Firmware.
//! Dem, was die Karte antwortet, glaubt er nichts ungeprüft.
use super::{Available, Common, Descriptor, Transport, Used, DEVICE_WRITES, NEXT};
use crate::{interrupts::GRAPHICS, memory::{frames, pointer, PAGE}, pci, scheduler::{self, Event}, sync::SpinLock, time::{self, MILLISECOND, SECOND}};
use alloc::vec::Vec;
use core::sync::atomic::{fence, AtomicPtr, AtomicU32, Ordering};
use grafik::{Rect, Surface};
use nt::Status;

#[cfg(feature = "selftest")]
pub mod test;
pub mod three;
pub mod virgl;

const RING: usize = 64;
/// Gleichzeitige Aufträge, je zwei Einträge für Frage und Antwort. Der letzte Platz ist für große, auf die jemand wartet.
const SLOTS: usize = 32;
const BIG: usize = SLOTS - 1;
/// Davor liegen die für Zeichenbefehle, jeder mit eigenem Speicher. Ohne 3D bleiben sie leer.
const STREAMS: usize = 4;
const FIRST_STREAM: usize = BIG - STREAMS;
/// Darunter liegen die kleinen.
const SMALL: u32 = (1 << FIRST_STREAM) - 1;
/// So viele kleine Aufträge sind höchstens unterwegs. Kommt die Karte nicht nach, sammelt sich Neues in `waiting`, statt
/// dass Bilder Schlange stehen und die Maus hinterherhinkt.
const BUSY: u32 = 4;
/// Platz je kleinem Auftrag samt Antwort
const STEP: usize = 128;
const REPLY: usize = 96;
const HEAD: usize = 24;
/// So viele Stücke darf ein Bild haben.
const MOST_PIECES: usize = 250;
/// So viele Bildschirme bedienen wir. Die Karte könnte 16.
pub use nt::window::MOST_SCREENS;
/// Größte Seitenlänge, damit nichts überläuft
pub const MOST_SIDE: u32 = 8192;

const GET_DISPLAY_INFO: u32 = 0x100;
const CREATE: u32 = 0x101;
const UNREF: u32 = 0x102;
const SET_SCANOUT: u32 = 0x103;
const FLUSH: u32 = 0x104;
const TRANSFER: u32 = 0x105;
const ATTACH: u32 = 0x106;
const GET_EDID: u32 = 0x10a;
const DONE: u32 = 0x1100;
const DISPLAY_INFO: u32 = 0x1101;
const EDID: u32 = 0x1104;
/// Merkmal: Die Karte gibt weiter, wie sich die Bildschirme beschreiben.
const HAS_EDID: u32 = 1 << 1;
/// Merkmal: Die Karte nimmt Zeichenbefehle von virgl an.
const HAS_3D: u32 = 1 << 0;
/// Blau, Grün, Rot, ungenutzt, also 0xRRGGBB als Zahl
pub const FORMAT: u32 = 2;
/// Dasselbe mit Deckkraft, für Flächen aus `sheet`
pub const CLEAR: u32 = 1;

#[repr(C)]
struct Shared {
    descriptors: [Descriptor; RING],
    available: Available<RING>,
    used: Used<RING>,
}
const _: () = assert!(size_of::<Shared>() <= PAGE as usize && SLOTS * STEP <= PAGE as usize && HEAD + 8 + 16 * MOST_PIECES <= PAGE as usize);

/// Bild im eigenen Speicher, in Stücken aus ganzen Zeilen
pub struct Image {
    id: u32,
    width: i32,
    height: i32,
    /// Zeilen je Stück, und ihre Größe als Zweierpotenz von Seiten
    rows: i32,
    order: usize,
    pieces: Vec<u64>,
}
impl Image {
    fn new(id: u32, width: i32, height: i32) -> Option<Self> {
        let line = width as usize * 4;
        // Passt alles in ein kleines Stück, reicht das. Sonst sind große schneller, bei zerstückeltem Speicher tun es auch kleine.
        let small = [4, 6].into_iter().filter(|&order| line * height as usize <= (PAGE as usize) << order);
        small.chain([8, 6, 4]).find_map(|order| {
            let rows = ((PAGE as usize) << order) / line;
            let count = (height as usize).div_ceil(rows.max(1));
            if rows == 0 || count > MOST_PIECES {
                return None;
            }
            let mut image = Image { id, width, height, rows: rows as i32, order, pieces: Vec::new() };
            image.pieces.try_reserve_exact(count).ok()?;
            for _ in 0..count {
                image.pieces.push(frames::allocate(order)?);
            }
            Some(image)
        })
    }
    /// `left` ist die Spalte, ab der dieses Bild in `from` liegt.
    fn write(&self, from: &Surface, area: &Rect, (left, top): (i32, i32)) {
        for y in area.top..area.bottom {
            let row = from.span(y + top, area.left + left, area.right + left);
            let start = ((y % self.rows) * self.width + area.left) as usize;
            let piece = pointer(self.pieces[(y / self.rows) as usize]).cast::<u32>();
            unsafe { piece.add(start).copy_from_nonoverlapping(row.as_ptr(), row.len()) };
        }
    }
}
impl Drop for Image {
    fn drop(&mut self) {
        self.pieces.iter().for_each(|&piece| unsafe { frames::free(piece, self.order) });
    }
}

/// Was an einem Ausgang zu sehen ist
#[derive(Clone, Copy, Default)]
struct Output {
    /// Nummer, Breite und Höhe des Bilds, das zu sehen ist oder gleich zu sehen sein soll
    current: (u32, i32, i32),
    /// Es ist noch nicht zu sehen.
    fresh: bool,
    /// Noch nicht abgeschickt
    waiting: Rect,
}
struct Inner {
    /// Ein Bit pro freiem Platz
    free: u32,
    seen: u16,
    next: u32,
    outputs: [Output; MOST_SCREENS],
    /// Dieser Ausgang ist als Nächstes dran, damit jeder drankommt.
    turn: usize,
    /// Seit wann die Karte etwas zu tun hat, und wie lange das davor zusammen war (ns)
    since: u64,
    busy: u64,
    /// Nummer des Zauns, auf den jeder Platz für Zeichenbefehle wartet, 0 = keiner
    fences: [u64; STREAMS],
    last_fence: u64,
}
pub struct Gpu {
    shared: *mut Shared,
    small: u64,
    big: u64,
    answer: u64,
    notify: *mut u16,
    config: *mut u32,
    inner: SpinLock<Inner>,
    images: scheduler::Mutex<[Option<Image>; MOST_SCREENS]>,
    describes: bool,
    /// Nur mit einer Karte, die 3D kann
    three: Option<three::Three>,
    done: Event,
    /// Nur einer stellt um.
    turn: scheduler::Mutex<()>,
}
unsafe impl Send for Gpu {}
unsafe impl Sync for Gpu {}

static ACTIVE: AtomicPtr<Gpu> = AtomicPtr::new(core::ptr::null_mut());
static COMMON: AtomicPtr<Common> = AtomicPtr::new(core::ptr::null_mut());
/// Die Karte meldet einen anderen Bildschirm.
pub static CHANGED: Event = Event::new(false);
/// So viele Aufträge, auf die niemand wartet, hat sie abgelehnt.
pub static REFUSED: AtomicU32 = AtomicU32::new(0);

pub fn active() -> Option<&'static Gpu> {
    unsafe { ACTIVE.load(Ordering::Acquire).as_ref() }
}
/// Sucht die Karte und nimmt sie in Betrieb. Am Bild ändert das noch nichts.
pub fn init() -> Option<&'static Gpu> {
    let (device, _) = pci::devices().find(|&(_, id)| id == 0x1050_1af4)?;
    let transport = Transport::open(device, GRAPHICS, HAS_EDID | HAS_3D, 16)?;
    let [page, small, big, answer] = [(); 4].map(|()| frames::allocate(0));
    let (page, small, big, answer) = (page?, small?, big?, answer?);
    let parts = [core::mem::offset_of!(Shared, descriptors), core::mem::offset_of!(Shared, available), core::mem::offset_of!(Shared, used)];
    let notify = transport.queue(0, RING, parts.map(|offset| page + offset as u64))?;
    write!((*transport.common).config_vector, 0);
    transport.ready();
    let inner = Inner { free: u32::MAX, seen: 0, next: 0, outputs: [Output::default(); MOST_SCREENS], turn: 0, since: 0, busy: 0, fences: [0; STREAMS], last_fence: 0 };
    let gpu = Gpu { shared: pointer(page).cast(), small, big, answer, notify, config: transport.config.cast(), inner: SpinLock::new(inner), images: scheduler::Mutex::new([const { None }; MOST_SCREENS]),
        describes: transport.features & HAS_EDID != 0, three: if transport.features & HAS_3D != 0 { three::Three::new() } else { None }, done: Event::new(false), turn: scheduler::Mutex::new(()) };
    let gpu = alloc::boxed::Box::leak(alloc::boxed::Box::new(gpu));
    COMMON.store(transport.common, Ordering::Release);
    ACTIVE.store(gpu, Ordering::Release);
    device.claim();
    Some(gpu)
}
/// Gibt den Bildschirm der Firmware zurück, für den Fehlerbildschirm. Nimmt keine Sperren und wartet auf nichts.
pub fn leave() {
    ACTIVE.store(core::ptr::null_mut(), Ordering::Release);
    let common = COMMON.swap(core::ptr::null_mut(), Ordering::AcqRel);
    if !common.is_null() {
        write!((*common).status, 0);
    }
}
pub fn interrupt() {
    let Some(gpu) = active() else { return };
    // Bit 0: ein anderer Bildschirm
    if read!(*gpu.config) & 1 != 0 {
        write!(*gpu.config.add(1), 1);
        CHANGED.set();
    }
    let mut inner = gpu.inner.lock();
    gpu.collect(&mut inner);
    gpu.push(&mut inner);
    drop(inner);
    scheduler::tick();
}

/// Baut einen Auftrag: Art, Kopf, dann die Werte.
fn words<const N: usize>(kind: u32, values: [u32; N]) -> impl Iterator<Item = u32> {
    [kind, 0, 0, 0, 0, 0].into_iter().chain(values)
}
fn rect(area: &Rect) -> [u32; 4] {
    [area.left, area.top, area.width(), area.height()].map(|value| value as u32)
}

impl Gpu {
    fn collect(&self, inner: &mut Inner) {
        let idle = inner.free == u32::MAX;
        let used = unsafe { &(*self.shared).used };
        let index = used.index.load(Ordering::Acquire);
        for _ in 0..SLOTS {
            if inner.seen == index {
                break;
            }
            let first = read!(used.ring[usize::from(inner.seen) % RING][0]) as usize;
            inner.seen = inner.seen.wrapping_add(1);
            let slot = first / 2;
            if first % 2 != 0 || slot >= SLOTS || inner.free & 1 << slot != 0 {
                continue;
            }
            inner.free |= 1 << slot;
            if slot == BIG {
                self.done.set();
            } else if slot >= FIRST_STREAM {
                self.collect_stream(inner, slot);
            } else if unsafe { pointer(self.small + (slot * STEP + REPLY) as u64).cast::<u32>().read_volatile() } != DONE {
                REFUSED.fetch_add(1, Ordering::Relaxed);
            }
        }
        if !idle && inner.free == u32::MAX {
            inner.busy += time::now().saturating_sub(inner.since);
        }
    }
    /// Übergibt der Karte einen Auftrag, der schon an `address` steht.
    fn give(&self, inner: &mut Inner, slot: usize, (address, length): (u64, usize), (answer, room): (u64, usize)) {
        let shared = self.shared;
        if inner.free == u32::MAX {
            inner.since = time::now();
        }
        inner.free &= !(1 << slot);
        write!((*shared).descriptors[2 * slot], Descriptor { address, length: length as u32, flags: NEXT, next: 2 * slot as u16 + 1 });
        write!((*shared).descriptors[2 * slot + 1], Descriptor { address: answer, length: room as u32, flags: DEVICE_WRITES, next: 0 });
        let index = unsafe { &(*shared).available.index };
        let at = index.load(Ordering::Relaxed);
        write!((*shared).available.ring[usize::from(at) % RING], 2 * slot as u16);
        index.store(at.wrapping_add(1), Ordering::Release);
    }
    fn announce(&self) {
        fence(Ordering::SeqCst);
        unsafe { self.notify.write_volatile(0) };
    }
    /// Ein kleiner Auftrag, auf den niemand wartet
    fn send(&self, inner: &mut Inner, values: impl Iterator<Item = u32>) {
        let slot = (inner.free & SMALL).trailing_zeros() as usize;
        if slot >= FIRST_STREAM {
            return;
        }
        let address = self.small + (slot * STEP) as u64;
        let mut length = 0;
        for value in values.take(REPLY / 4) {
            unsafe { pointer(address + length as u64).cast::<u32>().write_volatile(value) };
            length += 4;
        }
        self.give(inner, slot, (address, length), (address + REPLY as u64, HEAD));
    }
    /// Schickt, was sich geändert hat, falls die Karte schon wieder Platz hat.
    fn push(&self, inner: &mut Inner) {
        for at in inner.turn..inner.turn + MOST_SCREENS {
            self.push_one(inner, at % MOST_SCREENS);
        }
    }
    fn push_one(&self, inner: &mut Inner, at: usize) {
        let Output { current: (id, width, height), fresh, waiting: area } = inner.outputs[at];
        let running = (!inner.free & SMALL).count_ones();
        if id == 0 || area.is_empty() || running + 3 > BUSY {
            return;
        }
        (inner.outputs[at].waiting, inner.outputs[at].fresh, inner.turn) = (Rect::default(), false, (at + 1) % MOST_SCREENS);
        let [x, y, w, h] = rect(&area);
        let start = (u64::from(y) * width as u64 + u64::from(x)) * 4;
        self.send(inner, words(TRANSFER, [x, y, w, h, start as u32, (start >> 32) as u32, id, 0]));
        // Gezeigt wird es erst, wenn etwas darauf ist.
        if fresh {
            self.send(inner, words(SET_SCANOUT, [0, 0, width as u32, height as u32, at as u32, id]));
        }
        self.send(inner, words(FLUSH, [x, y, w, h, id, 0]));
        self.announce();
    }
    /// Bringt einen Teil des Bilds auf diesen Bildschirm, der darin ab Spalte `left` liegt. Passt die Größe gerade nicht, geschieht nichts.
    pub fn show(&self, output: usize, from: &Surface, area: &Rect, corner: (i32, i32)) {
        let images = self.images.lock();
        let Some(image) = &images[output] else { return };
        let area = area.meet(&from.bounds()).moved(-corner.0, -corner.1).meet(&Rect::new(0, 0, image.width, image.height));
        if area.is_empty() {
            return;
        }
        image.write(from, &area, corner);
        let mut inner = self.inner.lock();
        let waiting = &mut inner.outputs[output].waiting;
        *waiting = if waiting.is_empty() { area } else { waiting.join(&area) };
    }
    /// Schickt alles, was `show` hingelegt hat, als ein Bild.
    pub fn present(&self) {
        let mut inner = self.inner.lock();
        self.collect(&mut inner);
        self.push(&mut inner);
    }

    /// Bringt Teile des Bilds hin, jeden für sich: `own` liegt in `from`, `drawn` hat die Karte schon selbst gezeichnet. Was sonst noch im
    /// eigenen Speicher des Bilds steht, darf veraltet sein. Beide zählen wie `from`.
    pub fn show_parts(&self, output: usize, from: &Surface, own: &[Rect], drawn: &[Rect], corner: (i32, i32)) {
        let images = self.images.lock();
        let Some(image) = &images[output] else { return };
        let here = |area: &Rect| area.moved(-corner.0, -corner.1).meet(&Rect::new(0, 0, image.width, image.height));
        let whole = own.iter().chain(drawn).fold(Rect::default(), |all, area| all.join(&here(area)));
        if whole.is_empty() {
            return;
        }
        // Erst muss das vorige Bild ganz dort sein, sonst stünden sie Schlange.
        let limit = time::now() + SECOND / 4;
        while !self.is_quiet(output) && time::now() < limit {
            scheduler::sleep_until(time::now() + MILLISECOND / 4);
        }
        own.iter().map(here).filter(|area| !area.is_empty()).for_each(|area| image.write(from, &area, corner));
        let mut inner = self.inner.lock();
        if inner.outputs[output].fresh {
            let waiting = &mut inner.outputs[output].waiting;
            *waiting = waiting.join(&whole);
            return self.push(&mut inner);
        }
        let mut left = own.iter().map(here).filter(|area| !area.is_empty()).peekable();
        while let Some(area) = left.next() {
            let [x, y, w, h] = rect(&area);
            let start = (u64::from(y) * image.width as u64 + u64::from(x)) * 4;
            self.send(&mut inner, words(TRANSFER, [x, y, w, h, start as u32, (start >> 32) as u32, image.id, 0]));
            // Einer muss für das Zeigen frei bleiben.
            while left.peek().is_some() && (inner.free & SMALL).count_ones() < 2 && time::now() < limit {
                self.announce();
                drop(inner);
                scheduler::sleep_until(time::now() + MILLISECOND / 4);
                inner = self.inner.lock();
                self.collect(&mut inner);
            }
        }
        let [x, y, w, h] = rect(&whole);
        self.send(&mut inner, words(FLUSH, [x, y, w, h, image.id, 0]));
        self.announce();
    }
    /// Hat die Karte alles Kleine erledigt, und wartet für diesen Bildschirm nichts mehr?
    fn is_quiet(&self, output: usize) -> bool {
        let mut inner = self.inner.lock();
        self.collect(&mut inner);
        self.push(&mut inner);
        inner.free & SMALL == SMALL && inner.outputs[output].waiting.is_empty()
    }

    /// Stellt einen Auftrag und wartet auf die Antwort. Liefert deren Art. Die ersten Wörter der Antwort stehen in `answer`.
    fn ask(&self, values: impl Iterator<Item = u32>) -> Result<u32, Status> {
        let mut length = 0;
        for value in values {
            if length + 4 > PAGE as usize {
                return Err(Status::INVALID_PARAMETER);
            }
            unsafe { pointer(self.big + length as u64).cast::<u32>().write_volatile(value) };
            length += 4;
        }
        unsafe { pointer(self.answer).write_bytes(0, PAGE as usize) };
        // Eine verspätete Antwort auf einen früheren Auftrag zählt nicht.
        self.done.reset();
        {
            let mut inner = self.inner.lock();
            // Auf einen früheren wartet niemand mehr, aber die Karte hat ihn noch.
            if inner.free & 1 << BIG == 0 {
                return Err(Status::IO_DEVICE_ERROR);
            }
            self.give(&mut inner, BIG, (self.big, length), (self.answer, PAGE as usize));
            self.announce();
        }
        if !self.done.wait(time::now() + 2 * SECOND) {
            // Vielleicht ging nur der Interrupt verloren.
            let mut inner = self.inner.lock();
            self.collect(&mut inner);
            if inner.free & 1 << BIG == 0 {
                return Err(Status::IO_TIMEOUT);
            }
        }
        fence(Ordering::Acquire);
        Ok(unsafe { pointer(self.answer).cast::<u32>().read_volatile() })
    }
    fn order(&self, values: impl Iterator<Item = u32>) -> Result<(), Status> {
        if self.ask(values)? == DONE { Ok(()) } else { Err(Status::IO_DEVICE_ERROR) }
    }
    /// Wie lange sie seit dem Start mindestens einen Auftrag hatte (ns), und wie viele Bytes die gezeigten Bilder belegen
    pub fn usage(&self) -> [u64; 2] {
        let inner = self.inner.lock();
        let busy = inner.busy + if inner.free == u32::MAX { 0 } else { time::now().saturating_sub(inner.since) };
        [busy, inner.outputs.iter().map(|output| output.current.1 as u64 * output.current.2 as u64 * 4).sum()]
    }
    /// Wie sich jeder Bildschirm selbst beschreibt, davon der erste Teil: Hersteller, Modell, Maße. Ohne Antwort bleibt es leer.
    pub fn describe(&self) -> [[u8; 128]; MOST_SCREENS] {
        let mut all = [[0; 128]; MOST_SCREENS];
        let _turn = self.turn.lock();
        for (output, edid) in all.iter_mut().enumerate().filter(|_| self.describes) {
            // Hinter dem Kopf stehen die Länge und eine leere Zahl.
            if self.ask(words(GET_EDID, [output as u32, 0])) == Ok(EDID) && unsafe { pointer(self.answer + HEAD as u64).cast::<u32>().read_volatile() } >= 128 {
                *edid = unsafe { pointer(self.answer + HEAD as u64 + 8).cast::<[u8; 128]>().read_volatile() };
            }
        }
        all
    }
    /// Größe, die jeder Bildschirm gerade am liebsten hätte. (0, 0) = nichts angeschlossen. Der erste ist immer da.
    pub fn preferred(&self) -> Option<[(i32, i32); MOST_SCREENS]> {
        let _turn = self.turn.lock();
        if self.ask(words(GET_DISPLAY_INFO, [])).ok()? != DISPLAY_INFO {
            return None;
        }
        // Je Ausgang Lage, Größe, ob er an ist, und Schalter
        let mut sizes = [(0, 0); MOST_SCREENS];
        for (output, size) in sizes.iter_mut().enumerate() {
            let [width, height, on] = [2, 3, 4].map(|at| unsafe { pointer(self.answer + (HEAD + 24 * output + 4 * at) as u64).cast::<u32>().read_volatile() });
            let side = 320..=MOST_SIDE;
            if on != 0 && side.contains(&width) && side.contains(&height) {
                *size = (width as i32, height as i32);
            }
        }
        (sizes[0].0 != 0).then_some(sizes)
    }
    /// Legt ein Bild dieser Größe an. Zu sehen ist es erst nach `adopt`.
    pub fn prepare(&self, width: i32, height: i32) -> Result<Image, Status> {
        if self.is_3d() {
            return self.screen(width, height);
        }
        self.make(width, height, |id| words(CREATE, [id, FORMAT, width as u32, height as u32]))
    }
    /// Legt eine Fläche an, `create` nennt den Auftrag dafür, und gibt ihr eigenen Speicher.
    fn make<T: Iterator<Item = u32>>(&self, width: i32, height: i32, create: impl FnOnce(u32) -> T) -> Result<Image, Status> {
        if width <= 0 || height <= 0 || width as u32 > MOST_SIDE || height as u32 > MOST_SIDE {
            return Err(Status::INVALID_PARAMETER);
        }
        let _turn = self.turn.lock();
        let id = {
            let mut inner = self.inner.lock();
            inner.next = inner.next.wrapping_add(1).max(1);
            inner.next
        };
        let image = Image::new(id, width, height).ok_or(Status::NO_MEMORY)?;
        for &piece in &image.pieces {
            unsafe { pointer(piece).write_bytes(0, (PAGE as usize) << image.order) };
        }
        self.order(create(id))?;
        let length = |at: usize| (image.rows.min(height - at as i32 * image.rows) * width * 4) as u32;
        let pieces = image.pieces.iter().enumerate().flat_map(|(at, &piece)| [piece as u32, (piece >> 32) as u32, length(at), 0]);
        match self.order(words(ATTACH, [id, image.pieces.len() as u32]).chain(pieces)) {
            Ok(()) => Ok(image),
            Err(status) => {
                self.unref(image);
                Err(status)
            }
        }
    }
    /// Ab jetzt zeichnet `show` in dieses Bild, und mit dem ersten `present` ist es zu sehen. Das alte gehört danach in `release`.
    pub fn adopt(&self, output: usize, image: Image) -> Option<Image> {
        let mut images = self.images.lock();
        self.inner.lock().outputs[output] = Output { current: (image.id, image.width, image.height), fresh: true, waiting: Rect::default() };
        images[output].replace(image)
    }
    /// Dieser Bildschirm ist weg. Auch das alte Bild gehört danach in `release`.
    pub fn abandon(&self, output: usize) -> Option<Image> {
        let mut images = self.images.lock();
        self.inner.lock().outputs[output] = Output::default();
        images[output].take()
    }
    /// Schaltet alle Bildschirme ab, sobald das letzte Bild angekommen ist. Mit dem nächsten Bild gehen sie wieder an, nicht vorher.
    /// Was die Karte ablehnt, zeigt dieses letzte Bild weiter.
    pub fn sleep(&self) {
        let limit = time::now() + 2 * SECOND;
        while self.inner.lock().outputs.iter().any(|output| !output.waiting.is_empty()) && time::now() < limit {
            scheduler::sleep_until(time::now() + MILLISECOND);
        }
        for output in 0..MOST_SCREENS {
            if self.inner.lock().outputs[output].current.0 != 0 && self.darken(output) {
                self.inner.lock().outputs[output].fresh = true;
            }
        }
    }
    /// Schaltet ihn dunkel. Hat es geklappt?
    pub fn darken(&self, output: usize) -> bool {
        let _turn = self.turn.lock();
        // Lehnt die Karte ab, bleibt dort das alte Bild stehen, bis es freigegeben ist.
        self.order(words(SET_SCANOUT, [0, 0, 0, 0, output as u32, 0])).is_ok()
    }
    /// Gibt ein Bild frei, sobald es nicht mehr zu sehen ist.
    pub fn release(&self, image: Image) {
        let limit = time::now() + 2 * SECOND;
        while self.inner.lock().outputs.iter().any(|output| output.fresh) && time::now() < limit {
            scheduler::sleep_until(time::now() + MILLISECOND);
        }
        let _turn = self.turn.lock();
        self.unref(image);
    }
    /// Der Speicher eines Bilds ist erst frei, wenn die Karte bestätigt, dass sie ihn nicht mehr benutzt.
    fn unref(&self, image: Image) {
        if self.order(words(UNREF, [image.id, 0])).is_err() {
            core::mem::forget(image);
        }
    }
}
