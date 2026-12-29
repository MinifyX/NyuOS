// SPDX-License-Identifier: GPL-2.0-or-later
//! USB: findet angeschlossene Geräte, auch hinter Verteilern, und bedient Tastaturen und Mäuse.
//!
//! Alles Langsame macht ein eigener Thread. Der Interrupt sammelt nur ein, was der Controller
//! gemeldet hat. Geräte sind nicht vertrauenswürdig, ihre Beschreibungen werden überall geprüft.
mod hid;
mod xhci;

use crate::{interrupts::USB, keyboard, layouts, memory::{frames, pointer, PAGE}, mouse, pci, println,
    scheduler::{self, Event, INTERACTIVE}, sync::SpinLock, time::{self, MILLISECOND, SECOND}};
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use nt::device::{GEAR_KEYBOARD, GEAR_MOUSE};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering::{AcqRel, Relaxed}};
use xhci::{Controller, Device, Endpoint, Fail, Pipe, Place, CONNECTED, HIGH_SPEED, SUPER_SPEED};

/// Es gibt etwas zu tun: ein Anschluss hat sich geändert oder ein Gerät etwas gemeldet.
static WORK: Event = Event::new(false);
/// Ein Controller kann keine Interrupts schicken.
static POLL: AtomicBool = AtomicBool::new(false);
static CONTROLLERS: SpinLock<[Option<&'static Controller>; 8]> = SpinLock::new([None; 8]);
/// Beim Start gefundene Geräte sind schon eingerichtet.
static READY: Event = Event::new(true);
static STARTED: AtomicBool = AtomicBool::new(false);
/// Tastaturen und Mäuse
static FOUND: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

/// So viele Verteiler dürfen hintereinander hängen.
const MAX_DEPTH: u8 = 5;
/// Eine gehaltene Taste wiederholt sich zuerst nach dieser Zeit, dann in diesem Abstand.
const REPEAT_FIRST: u64 = 500 * MILLISECOND;
const REPEAT_NEXT: u64 = 33 * MILLISECOND;

/// Sucht alle Controller und wartet kurz, bis die angeschlossenen Geräte bereit sind.
pub fn start() {
    let devices: Vec<_> = pci::devices().filter(|(device, _)| device.read(8) >> 8 == 0x0c_0330).collect();
    if devices.is_empty() {
        return;
    }
    let mut count = 0;
    for (device, id) in devices.into_iter().take(8) {
        match Controller::start(device, USB) {
            Ok(controller) => {
                let controller: &'static Controller = Box::leak(Box::new(controller));
                CONTROLLERS.lock()[count] = Some(controller);
                device.claim();
                count += 1;
            }
            Err(reason) => println!("USB-Controller {:04x}:{:04x} {reason}", id & 0xffff, id >> 16),
        }
    }
    if count == 0 {
        return;
    }
    scheduler::spawn("USB", INTERACTIVE, run).expect("Speicher voll");
    READY.wait(time::now() + 10 * SECOND);
    println!("USB: {count} Controller, {} Tastaturen, {} Mäuse", FOUND[0].load(Relaxed), FOUND[1].load(Relaxed));
    STARTED.store(true, Relaxed);
}

fn controllers() -> impl Iterator<Item = &'static Controller> {
    let all = *CONTROLLERS.lock();
    all.into_iter().flatten()
}

/// Aus der Interrupt-Routine
pub fn interrupt() {
    controllers().for_each(Controller::collect);
    scheduler::tick();
}

/// Seite, in die ein Gerät seine Meldungen schreibt
struct Buffer(u64);
struct Listener {
    pipe: Arc<Pipe>,
    /// Größe einer Meldung
    length: usize,
    buffer: Buffer,
    failures: u8,
    kind: Kind,
}
enum Kind {
    /// Zuletzt gedrückt, und Hersteller und Modell für `layouts`
    Keyboard([u8; 8], u32),
    /// Aufbau, gedrückte Knöpfe und gedrückte Tasten aus `hid::VOLUME`. Ohne Zeiger ist es der zweite Teil einer Tastatur, nur mit solchen Tasten.
    Mouse(hid::Layout, u8, u8),
    Hub(u8),
}

/// Ein angeschlossenes Gerät, wie es der Geräte-Manager zeigt
#[derive(Clone, Copy)]
pub struct Seen {
    pub key: u64,
    pub port: u8,
    /// Art wie im Gerät oder in seinem ersten Teil: Klasse, Unterklasse, Protokoll
    pub class: u32,
    /// `GEAR_KEYBOARD` und `GEAR_MOUSE`
    pub flags: u32,
    pub answers: bool,
}
static SEEN: SpinLock<Vec<Seen>> = SpinLock::new(Vec::new());
/// Der Geräte-Manager will, dass Geräte ohne Antwort noch einmal gefragt werden.
static SEARCH: AtomicBool = AtomicBool::new(false);
pub fn seen() -> Vec<Seen> {
    SEEN.lock().clone()
}
pub fn search() {
    SEARCH.store(true, Relaxed);
    WORK.signal();
}
/// Kennung aus Controller, Weg über die Verteiler, Anschluss, Hersteller und Modell. Das oberste Bit unterscheidet sie von PCI.
fn key(controller: &'static Controller, root: u8, route: u32, id: u32) -> u64 {
    let number = controllers().position(|one| core::ptr::eq(one, controller)).unwrap_or(0) as u64;
    1 << 63 | number << 60 | u64::from(root) << 52 | u64::from(route & 0xf_ffff) << 32 | u64::from(id)
}

struct Node {
    /// Unter dieser Kennung steht es in `SEEN`.
    key: u64,
    /// Anschluss am Verteiler oder Controller
    port: u8,
    /// `None`: Es antwortet nicht. So wird es nicht dauernd neu versucht.
    device: Option<Arc<Device>>,
    listeners: Vec<Listener>,
    children: Vec<Node>,
}
impl Drop for Node {
    fn drop(&mut self) {
        // Zuerst alles dahinter, das ist mit weg.
        self.children.clear();
        SEEN.lock().retain(|seen| seen.key != self.key);
        let Some(device) = self.device.take() else { return };
        told("DeviceDisconnect");
        device.gone.store(true, Relaxed);
        for listener in &self.listeners {
            match &listener.kind {
                Kind::Keyboard(held, board) => {
                    hid::compare(held, &[0; 8], |scan, down| keyboard::add(*board, scan, down));
                    FOUND[0].fetch_sub(1, Relaxed);
                    KEYBOARD_GONE.store(true, Relaxed);
                }
                Kind::Mouse(layout, buttons, volume) => {
                    if *volume != 0 {
                        volume_keys(&mut volume.clone(), 0, &mut None);
                        // Sonst wiederholte sich die Taste ohne Tastatur weiter.
                        KEYBOARD_GONE.store(true, Relaxed);
                    }
                    if *buttons != 0 {
                        mouse::add(mouse::Event { motion: mouse::Motion::By(0, 0), buttons: 0, wheel: 0 });
                    }
                    if layout.has_pointer() {
                        FOUND[1].fetch_sub(1, Relaxed);
                    }
                }
                Kind::Hub(_) => {}
            }
        }
        keyboard::INPUT.signal();
        let buffers: Vec<u64> = self.listeners.drain(..).map(|listener| listener.buffer.0).collect();
        // Danach kennt der Controller das Gerät nicht mehr und schreibt nichts mehr. Hat es noch jemand, könnte er es
        // noch tun, dann bleiben die Puffer lieber belegt.
        let controller = device.controller;
        let gone = Arc::into_inner(device).map(drop).is_some();
        if gone && !controller.is_dead() {
            buffers.into_iter().for_each(|page| unsafe { frames::free(page, 0) });
        }
    }
}

/// Eine Tastatur ist weg, vielleicht mit gedrückter Taste.
static KEYBOARD_GONE: AtomicBool = AtomicBool::new(false);
/// Gehaltene Taste und wann sie sich wiederholt
type Repeat = Option<(u32, u16, u64)>;

fn run() {
    let mut trees: Vec<(&'static Controller, Vec<Node>)> = controllers().map(|c| (c, Vec::new())).collect();
    let mut repeat: Repeat = None;
    // Zeit für die Geräte, sich nach dem Einschalten zu melden
    scheduler::sleep_until(time::now() + 200 * MILLISECOND);
    let mut settled = 0;
    loop {
        let search = SEARCH.swap(false, Relaxed);
        for (controller, nodes) in &mut trees {
            controller.collect();
            if controller.is_dead() {
                nodes.clear();
                continue;
            }
            if search {
                nodes.retain_mut(ask_again);
            }
            if controller.changed.swap(false, AcqRel) || search {
                scan_roots(controller, nodes);
                settled = 0;
            }
            nodes.iter_mut().for_each(|node| listen(node, &mut repeat));
        }
        settled = (settled + 1).min(5);
        if settled == 4 {
            READY.signal();
        }
        if KEYBOARD_GONE.swap(false, Relaxed) {
            repeat = None;
        }
        let now = time::now();
        if let Some((board, scan, at)) = repeat.filter(|&(.., at)| at <= now) {
            keyboard::add(board, scan, true);
            keyboard::INPUT.signal();
            repeat = Some((board, scan, at.max(now - REPEAT_NEXT) + REPEAT_NEXT));
        }
        let pause = match (POLL.load(Relaxed), settled < 4) {
            (true, _) => 8 * MILLISECOND,
            (_, true) => 100 * MILLISECOND,
            _ => SECOND, // falls ein Interrupt verloren geht
        };
        WORK.wait(repeat.map_or(now + pause, |(.., at)| at.min(now + pause)));
    }
}

/// Vergisst alles, was nicht geantwortet hat, und sieht an den Verteilern noch einmal nach.
fn ask_again(node: &mut Node) -> bool {
    let Some(device) = node.device.clone() else { return false };
    node.children.retain_mut(ask_again);
    let ports = node.listeners.iter().find_map(|listener| if let Kind::Hub(ports) = listener.kind { Some(ports) } else { None });
    if let Some(ports) = ports.filter(|_| device.place.depth < MAX_DEPTH) {
        scan_hub(node, &device, ports);
    }
    true
}
fn scan_roots(controller: &'static Controller, nodes: &mut Vec<Node>) {
    for port in 1..=controller.ports {
        let state = controller.take_changes(port);
        let connected = state & CONNECTED != 0;
        // Bit 17: Es wurde zwischendurch gewechselt.
        if !connected || state & 1 << 17 != 0 {
            nodes.retain(|node| node.port != port);
        }
        if !connected || nodes.iter().any(|node| node.port == port) {
            continue;
        }
        scheduler::sleep_until(time::now() + 100 * MILLISECOND); // Stecker wackelt noch
        let mut made = None;
        for again in 0..3 {
            let Some(speed) = controller.reset_port(port, again > 0) else {
                if controller.port(port) & CONNECTED == 0 {
                    break;
                }
                continue;
            };
            let place = Place { root: port, route: 0, depth: 0, speed, translator: None };
            made = attach(controller, place, port).ok();
            if made.is_some() {
                break;
            }
        }
        if controller.port(port) & CONNECTED != 0 {
            nodes.push(made.unwrap_or_else(|| silent(key(controller, port, 0, 0), port)));
        }
    }
}
/// Beim Hochfahren bleibt es still, da steckt ja alles schon.
fn told(event: &str) {
    if STARTED.load(Relaxed) {
        crate::sound::events::play(crate::services::SEAT, nt::sounds::number(event));
    }
}
fn silent(key: u64, port: u8) -> Node {
    told("DeviceFail");
    if !STARTED.load(Relaxed) {
        println!("USB: Gerät an Anschluss {port} antwortet nicht");
    }
    SEEN.lock().push(Seen { key, port, class: 0, flags: 0, answers: false });
    Node { key, port, device: None, listeners: Vec::new(), children: Vec::new() }
}

/// Ein Teil eines Geräts, zum Beispiel die Maus an einem Funkempfänger für beides
struct Interface {
    number: u8,
    /// Art, Unterart und Protokoll
    class: [u8; 3],
    /// Länge der Beschreibung seiner Meldungen
    report: u16,
    /// Für welches Land eine Tastatur ist (`bCountryCode`), meist 0
    country: u8,
    endpoints: Vec<Endpoint>,
}

/// Zerlegt die Beschreibung eines Geräts. Andere Betriebsarten (`alternate setting`) entfallen.
fn parse(mut data: &[u8]) -> Vec<Interface> {
    let (mut interfaces, mut skip): (Vec<Interface>, _) = (Vec::new(), true);
    while let [length, kind, ..] = *data {
        let length = usize::from(length);
        if length < 2 || length > data.len() {
            break;
        }
        let entry = &data[..length];
        data = &data[length..];
        match (kind, interfaces.last_mut()) {
            (4, _) if length >= 9 => {
                skip = entry[3] != 0 || interfaces.len() >= 32;
                if !skip {
                    interfaces.push(Interface { number: entry[2], class: [entry[5], entry[6], entry[7]], report: 0, country: 0,
                        endpoints: Vec::new() });
                }
            }
            (0x21, Some(interface)) if length >= 9 && !skip && entry[6] == 0x22 => {
                interface.report = u16::from_le_bytes([entry[7], entry[8]]);
                interface.country = entry[4];
            }
            (5, Some(interface)) if length >= 7 && !skip && interface.endpoints.len() < 30 => {
                interface.endpoints.push(Endpoint { address: entry[2], kind: entry[3] & 3,
                    packet: u16::from_le_bytes([entry[4], entry[5]]), burst: 0, interval: entry[6] });
            }
            (0x30, Some(interface)) if length >= 6 && !skip => {
                interface.endpoints.iter_mut().last().into_iter().for_each(|e| e.burst = entry[2]);
            }
            _ => {}
        }
    }
    interfaces
}

/// Richtet ein Gerät ein, das gerade zurückgesetzt wurde.
fn attach(controller: &'static Controller, place: Place, port: u8) -> Result<Node, Fail> {
    let device = Arc::new(Device::new(controller, place)?);
    let mut about = [0; 18];
    if device.get(0x80, 6, 0x100, 0, &mut about)? < 18 {
        return Err(Fail::Broken);
    }
    let mut head = [0; 9];
    if device.get(0x80, 6, 0x200, 0, &mut head)? < 9 {
        return Err(Fail::Broken);
    }
    let total = usize::from(u16::from_le_bytes([head[2], head[3]])).clamp(9, PAGE as usize);
    let mut all = alloc::vec![0; total];
    let count = device.get(0x80, 6, 0x200, 0, &mut all)?;
    let interfaces = parse(&all[..count]);
    let id = u32::from_le_bytes([about[8], about[9], about[10], about[11]]);
    let key = key(controller, place.root, place.route, id);
    let mut node = Node { key, port, device: Some(device.clone()), listeners: Vec::new(), children: Vec::new() };
    let result = if about[4] == 9 {
        attach_hub(&mut node, &device, &interfaces, head[5], about[6])
    } else {
        attach_input(&mut node, &device, &interfaces, head[5])
    };
    if !STARTED.load(Relaxed) {
        let kinds = node.listeners.iter().map(|listener| match listener.kind {
            Kind::Keyboard(..) => "Tastatur",
            Kind::Mouse(ref layout, ..) if !layout.has_pointer() => "Sondertasten",
            Kind::Mouse(..) => "Maus",
            Kind::Hub(_) => "Verteiler",
        });
        let kinds = kinds.collect::<Vec<_>>().join(", ");
        println!("USB: {:02x}{:02x}:{:02x}{:02x} {}", about[9], about[8], about[11], about[10],
            if kinds.is_empty() { "wird nicht benutzt" } else { &kinds });
    }
    if result.is_ok() {
        told("DeviceConnect");
        let class = Some([about[4], about[5], about[6]]).filter(|class| class[0] != 0).or(interfaces.first().map(|one| one.class)).unwrap_or_default();
        let flags = node.listeners.iter().fold(0, |all, listener| all | match listener.kind {
            Kind::Keyboard(..) => GEAR_KEYBOARD,
            Kind::Mouse(ref layout, ..) if layout.has_pointer() => GEAR_MOUSE,
            _ => 0,
        });
        SEEN.lock().push(Seen { key, port, class: u32::from_be_bytes([0, class[0], class[1], class[2]]), flags, answers: true });
        if flags & GEAR_KEYBOARD != 0 {
            let country = interfaces.iter().find(|one| one.class == [3, 1, 1]).map_or(0, |one| one.country);
            layouts::plugged(key as u32, country, STARTED.load(Relaxed));
        }
    }
    // Zuerst, sonst gäbe der Knoten bei einem Fehler Puffer frei, in die das Gerät noch schreiben darf.
    drop(device);
    result.map(|()| node)
}

fn attach_input(node: &mut Node, device: &Device, interfaces: &[Interface], config: u8) -> Result<(), Fail> {
    let mut found = Vec::new();
    for interface in interfaces.iter().filter(|interface| interface.class[0] == 3) {
        let input = interface.endpoints.iter().find(|e| e.kind == 3 && e.is_in());
        let Some(&endpoint) = input else { continue };
        if interface.class[1..] == [1, 1] || interface.report > 0 {
            found.push((interface, endpoint));
        }
    }
    if found.is_empty() {
        return Ok(());
    }
    let pipes = device.configure(&found.iter().map(|f| f.1).collect::<Vec<_>>(), None)?;
    device.set(0, 9, config.into(), 0)?;
    for ((interface, endpoint), pipe) in found.into_iter().zip(pipes) {
        let number = u16::from(interface.number);
        let protocol = |value| device.set(0x21, 0x0b, value, number);
        let kind = if interface.class[1..] == [1, 1] {
            match protocol(0) {
                Err(Fail::Refused) => continue, // die anderen Teile können trotzdem gehen
                other => other?,
            };
            let _ = device.set(0x21, 0x0a, 0, number); // nur Änderungen melden
            Kind::Keyboard([0; 8], node.key as u32)
        } else {
            let mut report = alloc::vec![0; usize::from(interface.report).min(PAGE as usize)];
            let count = device.get(0x81, 6, 0x2200, number, &mut report).unwrap_or(0);
            let simple = interface.class[1] == 1;
            match hid::Layout::parse(&report[..count]) {
                Some(layout) => {
                    if simple {
                        let _ = protocol(1);
                    }
                    Kind::Mouse(layout, 0, 0)
                }
                None if simple && interface.class[2] == 2 && protocol(0).is_ok() =>
                    Kind::Mouse(hid::Layout::simple(), 0, 0),
                None => continue,
            }
        };
        match &kind {
            Kind::Mouse(layout, ..) if !layout.has_pointer() => {}
            _ => drop(FOUND[usize::from(matches!(kind, Kind::Mouse(..)))].fetch_add(1, Relaxed)),
        }
        add_listener(node, device, pipe, &endpoint, kind)?;
    }
    Ok(())
}
fn add_listener(node: &mut Node, device: &Device, pipe: Arc<Pipe>, endpoint: &Endpoint, kind: Kind)
    -> Result<(), Fail> {
    let buffer = Buffer(frames::allocate(0).ok_or(Fail::Broken)?);
    let length = usize::from(endpoint.packet & 0x7ff).clamp(1, 1024);
    device.listen(&pipe, buffer.0, length);
    node.listeners.push(Listener { pipe, length, buffer, failures: 0, kind });
    Ok(())
}

fn attach_hub(node: &mut Node, device: &Device, interfaces: &[Interface], config: u8, protocol: u8)
    -> Result<(), Fail> {
    let fast = device.place.speed >= SUPER_SPEED;
    let mut about = [0; 8];
    if device.get(0xa0, 6, if fast { 0x2a00 } else { 0x2900 }, 0, &mut about)? < 7 {
        return Err(Fail::Broken);
    }
    let (ports, think) = (about[2].min(15), about[3] >> 5 & 3);
    let endpoint = *interfaces.iter().flat_map(|i| &i.endpoints).find(|e| e.kind == 3 && e.is_in())
        .ok_or(Fail::Broken)?;
    let _ = protocol; // mehrere Übersetzer pro Verteiler nutzen wir nicht
    let pipe = device.configure(&[endpoint], Some((ports, think)))?.pop().ok_or(Fail::Broken)?;
    device.set(0, 9, config.into(), 0)?;
    if fast {
        device.set(0x20, 12, device.place.depth.into(), 0)?;
    }
    for port in 1..=ports {
        device.set(0x23, 3, 8, port.into())?; // Strom an
    }
    scheduler::sleep_until(time::now() + (u64::from(about[5]) * 2 + 100) * MILLISECOND);
    add_listener(node, device, pipe, &endpoint, Kind::Hub(ports))?;
    if device.place.depth < MAX_DEPTH {
        scan_hub(node, device, ports);
    }
    Ok(())
}

/// Zustand und Änderungen eines Anschlusses am Verteiler
fn hub_port(device: &Device, port: u8) -> Result<[u16; 2], Fail> {
    let mut state = [0; 4];
    if device.get(0xa3, 0, 0, port.into(), &mut state)? < 4 {
        return Err(Fail::Broken);
    }
    let changes = u16::from_le_bytes([state[2], state[3]]);
    // Meldungen löschen, sonst kommen sie immer wieder.
    let fast = device.place.speed >= SUPER_SPEED;
    for (bit, feature) in [(0, 16), (1, 17), (2, 18), (3, 19), (4, 20), (5, 29), (6, 25), (7, 26)] {
        if changes & 1 << bit != 0 && (fast || bit < 5) {
            device.set(0x23, 1, feature, port.into())?;
        }
    }
    Ok([u16::from_le_bytes([state[0], state[1]]), changes])
}

fn scan_hub(node: &mut Node, device: &Device, ports: u8) {
    for port in 1..=ports {
        let Ok([state, changes]) = hub_port(device, port) else { continue };
        let connected = state & 1 != 0;
        if !connected || changes & 1 != 0 {
            node.children.retain(|child| child.port != port);
        }
        if !connected || node.children.iter().any(|child| child.port == port) {
            continue;
        }
        scheduler::sleep_until(time::now() + 100 * MILLISECOND);
        let made = (0..3).find_map(|_| attach_behind(device, port).ok());
        if hub_port(device, port).is_ok_and(|[state, _]| state & 1 != 0) {
            let route = device.place.route | u32::from(port) << (4 * device.place.depth);
            node.children.push(made.unwrap_or_else(|| silent(key(device.controller, device.place.root, route, 0), port)));
        }
    }
}
fn attach_behind(hub: &Device, port: u8) -> Result<Node, Fail> {
    hub.set(0x23, 3, 4, port.into())?; // zurücksetzen
    let deadline = time::now() + 800 * MILLISECOND;
    let state = loop {
        scheduler::sleep_until(time::now() + 10 * MILLISECOND);
        let [state, changes] = hub_port(hub, port)?;
        if changes & 1 << 4 != 0 || state & 0b10010 == 0b10 {
            break state;
        }
        if time::now() > deadline {
            return Err(Fail::Timeout);
        }
    };
    scheduler::sleep_until(time::now() + 20 * MILLISECOND);
    if state & 0b11 != 0b11 {
        return Err(Fail::Broken);
    }
    let speed = match hub.place.speed {
        speed @ SUPER_SPEED.. => speed,
        _ if state & 1 << 9 != 0 => xhci::LOW_SPEED,
        _ if state & 1 << 10 != 0 => HIGH_SPEED,
        _ => xhci::FULL_SPEED,
    };
    let translator = match hub.place.speed {
        HIGH_SPEED if speed < HIGH_SPEED => Some((hub.slot, port)),
        _ => hub.place.translator,
    };
    let place = Place { root: hub.place.root, route: hub.place.route | u32::from(port) << (4 * hub.place.depth),
        depth: hub.place.depth + 1, speed, translator };
    attach(hub.controller, place, port)
}

/// Verarbeitet, was ein Gerät und alles dahinter gemeldet hat.
fn listen(node: &mut Node, repeat: &mut Repeat) {
    let Some(device) = node.device.clone() else { return };
    let mut rescan = None;
    let muted = crate::devices::is_muted(node.key);
    for listener in &mut node.listeners {
        let Some(result) = device.heard(&listener.pipe) else { continue };
        match result {
            Ok(missing) => {
                listener.failures = 0;
                let mut bytes = [0; 1024];
                let count = listener.length.saturating_sub(missing as usize);
                unsafe { bytes.as_mut_ptr().copy_from_nonoverlapping(pointer(listener.buffer.0), count) };
                if muted {
                    quiet(&mut listener.kind, repeat);
                } else {
                    rescan = rescan.or(report(&mut listener.kind, &bytes[..count], repeat));
                }
            }
            Err(fail) => {
                listener.failures += 1;
                if fail == Fail::Refused {
                    let _ = device.unblock(&listener.pipe);
                }
                if listener.failures > 5 {
                    continue; // Meistens ist es gerade abgezogen worden.
                }
            }
        }
        device.listen(&listener.pipe, listener.buffer.0, listener.length);
    }
    if let Some(ports) = rescan.filter(|_| device.place.depth < MAX_DEPTH) {
        scan_hub(node, &device, ports);
    }
    node.children.iter_mut().for_each(|child| listen(child, repeat));
}

/// Das Gerät ist ausgeschaltet. Was gerade noch gedrückt ist, wird losgelassen.
fn quiet(kind: &mut Kind, repeat: &mut Repeat) {
    match kind {
        Kind::Keyboard(held, _) if *held != [0; 8] => drop(report(kind, &[0; 8], repeat)),
        Kind::Mouse(_, buttons, volume) if *buttons | *volume != 0 => {
            volume_keys(volume, 0, repeat);
            *buttons = 0;
            mouse::add(mouse::Event { motion: mouse::Motion::By(0, 0), buttons: 0, wheel: 0 });
            keyboard::INPUT.signal();
        }
        _ => {}
    }
}
/// Meldet, welche Tasten für die Lautstärke jetzt anders stehen. Lauter und leiser wiederholen sich.
fn volume_keys(held: &mut u8, new: u8, repeat: &mut Repeat) {
    for (at, scan) in hid::VOLUME.into_iter().enumerate().filter(|(at, _)| (*held ^ new) >> at & 1 != 0) {
        let down = new >> at & 1 != 0;
        keyboard::add(0, scan, down);
        if down && at > 0 {
            *repeat = Some((0, scan, time::now() + REPEAT_FIRST));
        } else if repeat.is_some_and(|(_, held, _)| held == scan) {
            *repeat = None;
        }
    }
    *held = new;
}
/// Eine Meldung. Bei Verteilern kommt die Zahl ihrer Anschlüsse zurück.
fn report(kind: &mut Kind, bytes: &[u8], repeat: &mut Repeat) -> Option<u8> {
    match kind {
        Kind::Keyboard(held, board) => {
            // Zu viele Tasten auf einmal meldet sie als lauter Einsen.
            let new: [u8; 8] = bytes.get(..8)?.try_into().ok()?;
            if new[2] == 1 {
                return None;
            }
            hid::compare(held, &new, |scan, down| {
                keyboard::add(*board, scan, down);
                let modifier = matches!(scan as u8, 0x1d | 0x2a | 0x36 | 0x38 | 0x5b | 0x5c | 0x3a);
                if down && !modifier {
                    *repeat = Some((*board, scan, time::now() + REPEAT_FIRST));
                    layouts::typed(*board);
                } else if repeat.is_some_and(|(_, held, _)| held == scan) {
                    *repeat = None;
                }
            });
            *held = new;
        }
        Kind::Mouse(layout, buttons, volume) => {
            if let Some(new) = layout.read_volume(bytes) {
                volume_keys(volume, new, repeat);
            }
            layout.read(bytes, buttons).into_iter().for_each(mouse::add);
        }
        Kind::Hub(ports) => return Some(*ports),
    }
    keyboard::INPUT.signal();
    None
}

#[cfg(feature = "selftest")]
pub fn test() {
    hid::test();
    // Zwei Teile, der zweite mit einer weiteren Betriebsart, danach abgeschnitten
    let data = [9, 2, 59, 0, 2, 1, 0, 0xa0, 50, 9, 4, 0, 0, 1, 3, 1, 1, 0, 9, 0x21, 0x11, 1, 33, 1, 0x22, 63, 0,
        7, 5, 0x81, 3, 8, 0, 10, 9, 4, 1, 0, 1, 8, 6, 0x50, 0, 7, 5, 2, 2, 0, 4, 0, 6, 0x30, 15, 0, 0, 0,
        9, 4, 1, 1, 1, 8, 6, 0x62, 0, 7, 5, 3, 2, 0, 4, 0, 9, 4];
    let found = parse(&data);
    assert!(found.len() == 2 && found[0].class == [3, 1, 1] && found[0].report == 63 && found[0].country == 33);
    assert!(found[0].endpoints == [Endpoint { address: 0x81, kind: 3, packet: 8, burst: 0, interval: 10 }]);
    assert!(found[1].endpoints == [Endpoint { address: 2, kind: 2, packet: 1024, burst: 15, interval: 0 }]);
    (0..data.len()).for_each(|length| drop(parse(&data[..length])));
}
