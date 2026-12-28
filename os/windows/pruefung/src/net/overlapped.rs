// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufträge, die weiterlaufen, während das Programm etwas anderes macht: mit Ereignis, Port und Rückruf
use super::*;

type Routine = unsafe extern "system" fn(u32, u32, *const Overlapped, u32);
#[bridge::import]
#[link(name = "ws2_32", kind = "raw-dylib")]
extern "system" {
    fn WSASendTo(s: u64, buffers: *const Part, number: u32, sent: *mut u32, flags: u32, to: *const Address, length: i32, overlapped: *mut Overlapped,
        routine: Option<Routine>) -> i32;
    fn WSARecvFrom(s: u64, buffers: *const Part, number: u32, got: *mut u32, flags: *mut u32, from: *mut Address, length: *mut i32,
        overlapped: *mut Overlapped, routine: Option<Routine>) -> i32;
    fn WSAGetOverlappedResult(s: u64, overlapped: *const Overlapped, count: *mut u32, wait: i32, flags: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "mswsock", kind = "raw-dylib")]
extern "system" {
    fn GetAcceptExSockaddrs(data: *const u8, room: u32, local: u32, peer: u32, local_address: *mut *const Address, local_length: *mut i32,
        peer_address: *mut *const Address, peer_length: *mut i32);
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetOverlappedResult(file: u64, overlapped: *const Overlapped, count: *mut u32, wait: i32) -> i32;
    pub fn GetQueuedCompletionStatusEx(port: u64, entries: *mut [nt::Word; 4], room: u32, count: *mut u32, milliseconds: u32, alertable: i32) -> i32;
    pub fn SetFileCompletionNotificationModes(file: u64, modes: u8) -> i32;
    fn CancelIo(file: u64) -> i32;
    pub fn CancelIoEx(file: u64, overlapped: *const Overlapped) -> i32;
    pub fn SleepEx(milliseconds: u32, alertable: i32) -> u32;
}

/// Ein Auftrag. 997 heißt: läuft noch.
unsafe fn receive(s: u64, parts: &[Part], overlapped: *mut Overlapped, routine: Option<Routine>) -> u32 {
    let (mut got, mut flags) = (77, 0);
    let result = WSARecvFrom(s, parts.as_ptr(), parts.len() as u32, &mut got, &mut flags, null_mut(), null_mut(), overlapped, routine);
    if result == 0 { 1000 + got } else { WSAGetLastError() }
}
unsafe fn transmit(s: u64, bytes: &[u8], overlapped: *mut Overlapped) -> u32 {
    let mut sent = 77;
    let result = WSASendTo(s, &Part(bytes.len() as u32, bytes.as_ptr()), 1, &mut sent, 0, null(), 0, overlapped, None);
    if result == 0 { 1000 + sent } else { WSAGetLastError() }
}
pub unsafe fn result(s: u64, overlapped: *const Overlapped, wait: i32) -> Result<u32, u32> {
    let (mut count, mut flags) = (0, 0);
    if WSAGetOverlappedResult(s, overlapped, &mut count, wait, &mut flags) == 1 { Ok(count) } else { Err(WSAGetLastError()) }
}
/// Erfolg, Bytes, Schlüssel, Auftrag und Fehler
pub unsafe fn next(port: u64, wait: u32) -> (i32, u32, u64, u64, u32) {
    let (mut bytes, mut key, mut overlapped) = (0, 0, 0);
    let result = GetQueuedCompletionStatus(port, &mut bytes, &mut key, &mut overlapped, wait);
    (result, bytes, key, overlapped, if result == 0 { GetLastError() } else { 0 })
}
const RUNNING: u32 = 997;

unsafe fn with_events() {
    let [a, b] = pair();
    let event = WSACreateEvent();
    let mut order = order_with(event);
    let mut data = [0u8; 8];
    let (first, rest) = data.split_at_mut(2);
    let parts = [Part(2, first.as_mut_ptr()), Part(6, rest.as_mut_ptr())];
    SetEvent(event); // Der Auftrag setzt es selbst zurück.
    assert!(receive(b, &parts, &mut order, None) == RUNNING && result(b, &order, 0) == Err(996));
    let mut count = 0;
    assert!(GetOverlappedResult(b, &order, &mut count, 0) == 0 && GetLastError() == 996 && WaitForSingleObject(event, 20) == 258);
    works!(send(a, c"hallo".as_ptr().cast(), 5, 0));
    assert!(WaitForSingleObject(event, 5000) == 0 && result(b, &order, 0) == Ok(5) && &data[..5] == b"hallo");
    // Ist schon etwas da, geht es sofort.
    works!(send(a, c"xy".as_ptr().cast(), 2, 0));
    ResetEvent(event);
    assert!(receive(b, &[Part(8, data.as_mut_ptr())], &mut order, None) == 1002 && &data[..2] == b"xy" && WaitForSingleObject(event, 0) == 0);
    // Mehrere in der Schlange bekommen ihre Daten der Reihe nach, und wer ohne Ereignis wartet, wacht trotzdem auf.
    let (mut orders, mut pieces) = ([ORDER; 5], [[0u8; 3]; 5]);
    for i in 0..5 {
        assert!(receive(b, &[Part(3, pieces[i].as_mut_ptr())], &mut orders[i], None) == RUNNING);
    }
    let thread = CreateThread(0, 0, sender, a, 0, null_mut());
    for (i, order) in orders.iter().enumerate() {
        assert!(GetOverlappedResult(b, order, &mut count, 1) == 1 && count == 3 && pieces[i] == [b'a' + i as u8; 3]);
    }
    assert!(result_of(thread) == 0);
    // Ohne Platz wartet er nur, bis etwas da ist.
    let mut order = ORDER;
    assert!(receive(b, &[Part(0, null())], &mut order, None) == RUNNING);
    works!(send(a, c"da".as_ptr().cast(), 2, 0));
    assert!(result(b, &order, 1) == Ok(0) && recv(b, data.as_mut_ptr(), 8, 0) == 2);

    // Viel auf einmal: Der Kernel holt es Stück für Stück, und wer danach abschaltet, verliert nichts.
    let all: Vec<u8> = (0..3_000_000).map(pattern).collect();
    let mut order = ORDER;
    assert!(transmit(a, &all, &mut order) == RUNNING);
    works!(shutdown(a, 1));
    assert!(read_all(b) == all.len() && result(a, &order, 1) == Ok(all.len() as u32));
    assert!(transmit(a, &all[..1], &mut order) == 10058 && order[0] as u32 != 0x103);
    // Das Ende ist ein Ergebnis mit 0 Bytes, eine harte Trennung ein Fehler.
    works!(closesocket(a));
    assert!(receive(b, &[Part(8, data.as_mut_ptr())], &mut order, None) == 1000);
    works!(closesocket(b));
    let [a, b] = pair();
    assert!(receive(a, &[Part(8, data.as_mut_ptr())], &mut order, None) == RUNNING);
    works!(send(a, c"x".as_ptr().cast(), 1, 0));
    Sleep(20);
    works!(closesocket(b)); // ungelesen
    assert!(result(a, &order, 1) == Err(10054) && GetOverlappedResult(a, &order, &mut count, 1) == 0 && GetLastError() == 64);
    works!(closesocket(a));
    // Unsinnige Zeiger fallen sofort auf.
    let [a, b] = pair();
    assert!(receive(a, &[Part(8, 16 as *const u8)], &mut order, None) == 10014);
    assert!(receive(a, &[Part(8, c"nur lesbar".as_ptr().cast())], &mut order, None) == 10014);
    assert!(receive(a, &[Part(8, data.as_mut_ptr())], 8 as *mut Overlapped, None) == 10014);
    order[EVENT] = 0x7777_0000;
    assert!(receive(a, &[Part(8, data.as_mut_ptr())], &mut order, None) == 10038);
    works!(closesocket(a));
    works!(closesocket(b));
    WSACloseEvent(event);
}
#[bridge::callback]
unsafe extern "system" fn sender(s: u64) -> u32 {
    Sleep(30);
    for letter in b'a'..b'f' {
        works!(send(s, [letter; 3].as_ptr(), 3, 0));
    }
    0
}

unsafe fn with_port() {
    let [a, b] = pair();
    let port = CreateIoCompletionPort(b, 0, 7, 0);
    assert!(port != 0 && CreateIoCompletionPort(a, port, 8, 0) == port);
    assert!(CreateIoCompletionPort(a, port, 9, 0) == 0 && GetLastError() == 87); // geht nur einmal
    let file = CreateFileA(c"C:\\Benutzer\\Nutzer\\port.bin".as_ptr().cast(), 0xc000_0000, 3, 0, 2, 0x400_0000, 0);
    assert!(CreateIoCompletionPort(file, port, 9, 0) == 0 && GetLastError() == 87); // nicht im Hintergrund geöffnet
    CloseHandle(file);
    let (mut data, mut order, mut other) = ([0u8; 8], ORDER, ORDER);
    let place = &raw const order as u64;
    let whole = [Part(8, data.as_mut_ptr())];
    assert!(receive(b, &whole, &mut order, None) == RUNNING && next(port, 0) == (0, 0, 0, 0, 258));
    // Auch was sofort klappt, kommt an den Port.
    assert!(transmit(a, b"abc", &mut other) == 1003);
    let mut both = [next(port, 5000), next(port, 5000)];
    both.sort_by_key(|entry| entry.2);
    assert!(both == [(1, 3, 7, place, 0), (1, 3, 8, &raw const other as u64, 0)] && &data[..3] == b"abc");
    // Mit gesetztem niedrigsten Bit nicht, da zählt nur das Ereignis.
    let event = WSACreateEvent();
    other = order_with(event | 1);
    assert!(transmit(a, b"de", &mut other) == 1002 && WaitForSingleObject(event, 0) == 0 && next(port, 0).4 == 258);
    // Und auf Wunsch gar nicht, wenn es sofort klappt.
    assert!(SetFileCompletionNotificationModes(b, 3) == 1 && receive(b, &whole, &mut order, None) == 1002 && next(port, 0).4 == 258);
    assert!(receive(b, &whole, &mut order, None) == RUNNING);
    works!(send(a, c"f".as_ptr().cast(), 1, 0));
    assert!(next(port, 5000) == (1, 1, 7, place, 0));
    // Mehrere auf einmal abholen
    let mut orders = [ORDER; 6];
    for order in &mut orders {
        assert!(transmit(a, b"x", order) == 1001);
    }
    let (mut entries, mut count) = ([[0 as nt::Word; 4]; 4], 0);
    for (at, wanted) in [(0, 4), (4, 2)] {
        assert!(GetQueuedCompletionStatusEx(port, entries.as_mut_ptr(), 4, &mut count, 5000, 0) == 1 && count == wanted);
        for i in 0..count as usize {
            assert!(entries[i][0] == 8 && entries[i][1] == &raw const orders[at + i] as nt::Word && entries[i][3] as u32 == 1);
        }
    }
    assert!(GetQueuedCompletionStatusEx(port, entries.as_mut_ptr(), 4, &mut count, 0, 0) == 0 && GetLastError() == 258 && count == 0);
    assert!(recv(b, data.as_mut_ptr(), 6, 8) == 6);

    // Abbrechen: einen, alle, durch Schließen
    let [c, d] = pair();
    assert!(CreateIoCompletionPort(c, port, 5, 0) == port);
    let mut orders = [ORDER; 3];
    let mut pieces = [[0u8; 4]; 3];
    for i in 0..3 {
        assert!(receive(c, &[Part(4, pieces[i].as_mut_ptr())], &mut orders[i], None) == RUNNING);
    }
    assert!(CancelIoEx(c, &other) == 0 && GetLastError() == 1168);
    assert!(CancelIoEx(c, &orders[1]) == 1 && result(c, &orders[1], 1) == Err(995));
    assert!(next(port, 5000) == (0, 0, 5, &raw const orders[1] as u64, 995));
    works!(send(d, c"eins".as_ptr().cast(), 4, 0));
    assert!(next(port, 5000).3 == &raw const orders[0] as u64 && &pieces[0] == b"eins");
    assert!(CancelIo(c) == 1 && next(port, 5000) == (0, 0, 5, &raw const orders[2] as u64, 995));
    assert!(receive(c, &[Part(4, pieces[0].as_mut_ptr())], &mut orders[0], None) == RUNNING);
    works!(closesocket(c));
    assert!(next(port, 5000) == (0, 0, 5, &raw const orders[0] as u64, 995));
    // Mit dem Thread enden seine Aufträge, außer sie gehören zu einem Port.
    let [e, f] = pair();
    for (s, port) in [(e, 0), (f, port)] {
        if port != 0 {
            assert!(CreateIoCompletionPort(s, port, 6, 0) == port);
        }
        LEFT = ORDER;
        assert!(result_of(CreateThread(0, 0, leaver, s, 0, null_mut())) == RUNNING);
        let ended = (&raw const LEFT[0]).read_volatile() as u32;
        assert!(ended == if port == 0 { 0xc000_0120 } else { 0x103 }, "Status {ended:x}");
    }
    for s in [a, b, d, e, f] {
        works!(closesocket(s));
    }
    assert!(next(port, 5000).2 == 6);
    WSACloseEvent(event);
    CloseHandle(port);
}
static mut LEFT: Overlapped = ORDER;
static mut LEFT_DATA: [u8; 4] = [0; 4];
#[bridge::callback]
unsafe extern "system" fn leaver(s: u64) -> u32 {
    receive(s, &[Part(4, (&raw mut LEFT_DATA).cast())], &raw mut LEFT, None)
}

static CALLS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
unsafe extern "system" fn arrived(error: u32, bytes: u32, _order: *const Overlapped, _flags: u32) {
    CALLS[0].fetch_add(1, SeqCst);
    CALLS[1].store(error, SeqCst);
    CALLS[2].store(bytes, SeqCst);
}
unsafe fn with_routines() {
    const CALLED: u32 = 0xc0;
    let calls = || [0, 1, 2].map(|i| CALLS[i].load(SeqCst));
    let [a, b] = pair();
    let (mut data, mut order) = ([0u8; 8], order_with(0x1234)); // Das Ereignis zählt dann nicht.
    let whole = [Part(8, data.as_mut_ptr())];
    assert!(receive(b, &whole, &mut order, Some(arrived)) == RUNNING);
    works!(send(a, c"abc".as_ptr().cast(), 3, 0));
    Sleep(30);
    assert!(calls()[0] == 0, "Rückruf, obwohl der Thread nicht darauf wartet");
    assert!(SleepEx(5000, 1) == CALLED && calls() == [1, 0, 3] && &data[..3] == b"abc");
    works!(send(a, c"de".as_ptr().cast(), 2, 0));
    assert!(receive(b, &whole, &mut order, Some(arrived)) == 1002 && SleepEx(5000, 1) == CALLED && calls() == [2, 0, 2]);
    assert!(receive(b, &whole, &mut order, Some(arrived)) == RUNNING);
    works!(closesocket(b));
    assert!(SleepEx(5000, 1) == CALLED && calls() == [3, 995, 0]);
    works!(closesocket(a));
}

pub unsafe fn function<T: Copy>(s: u64, low: [u8; 8], high: [u8; 8]) -> T {
    let (mut target, mut got) = (0, 0);
    works!(WSAIoctl(s, 0xc800_0006, [low, high].as_ptr().cast(), 16, &mut target, WORD as u32, &mut got, 0, 0));
    assert!(target != 0 && got as usize == WORD && size_of::<T>() == WORD);
    core::mem::transmute_copy(&target)
}
type Connect = unsafe extern "system" fn(nt::Word, *const Address, i32, *const u8, u32, *mut u32, *mut Overlapped) -> i32;
type Disconnect = unsafe extern "system" fn(nt::Word, *mut Overlapped, u32, u32) -> i32;
/// So arbeiten Server: Der Anschluss für die nächste Verbindung liegt schon bereit.
unsafe fn ready_sockets() {
    let (server, place) = listener();
    let [client, target] = [0; 2].map(|_| works!(socket(2, 1, 6)));
    let connect: Connect = function(client, [0xb9, 0x07, 0xa2, 0x25, 0xf3, 0xdd, 0x60, 0x46], [0x8e, 0xe9, 0x76, 0xe5, 0x8c, 0x74, 0x06, 0x3e]);
    let disconnect: Disconnect = function(client, [0x11, 0x2e, 0xda, 0x7f, 0x30, 0x86, 0x6f, 0x43], [0xa0, 0x31, 0xf5, 0x36, 0xa6, 0xee, 0xc1, 0x57]);
    const TAIL: [u8; 8] = [0x95, 0xca, 0, 0x80, 0x5f, 0x48, 0xa1, 0x92];
    let accept_ex: usize = function(server, [0xf1, 0x7d, 0x36, 0xb5, 0xac, 0xcb, 0xcf, 0x11], TAIL);
    let addresses: usize = function(server, [0xf2, 0x7d, 0x36, 0xb5, 0xac, 0xcb, 0xcf, 0x11], TAIL);
    assert!(accept_ex != addresses);

    let mut buffer = [0u8; 10 + 64];
    let (mut taking, mut calling, mut count) = (ORDER, ORDER, 0);
    let mut accept = |target, room, order: &mut Overlapped| {
        let done = AcceptEx(server, target, buffer.as_mut_ptr(), room, 32, 32, &mut count, order as *mut _ as u64);
        if done == 1 { 0 } else { WSAGetLastError() }
    };
    assert!(accept(client, 10, &mut taking) == RUNNING && CancelIoEx(server, &taking) == 1 && result(server, &taking, 1) == Err(995));
    assert!(accept(server, 10, &mut taking) == 10022);
    assert!(accept(target, 10, &mut taking) == RUNNING);
    // Ohne eigenen Port geht es nicht, das verlangt auch Windows.
    let begin = |order: *mut Overlapped| if connect(client as nt::Word, &place, 16, c"hallo".as_ptr().cast(), 5, null_mut(), order) == 1 { 0 } else { WSAGetLastError() };
    assert!(begin(&mut calling) == 10022);
    works!(bind(client, &address([0; 4], 0), 16));
    assert!(matches!(begin(&mut calling), 0 | RUNNING) && result(client, &calling, 1) == Ok(5));
    works!(setsockopt(client, 0xffff, 0x7010, null(), 0));
    // Der Auftrag endet erst mit den ersten Daten, dahinter stehen beide Adressen.
    assert!(result(server, &taking, 1) == Ok(5) && &buffer[..5] == b"hallo");
    let (mut own, mut peer, mut lengths) = (null(), null(), [0; 2]);
    GetAcceptExSockaddrs(buffer.as_ptr(), 10, 32, 32, &mut own, &mut lengths[0], &mut peer, &mut lengths[1]);
    let mut name = [0; 16];
    works!(getsockname(client, &mut name, &mut 16));
    assert!(lengths == [16; 2] && *own == place && *peer == name);
    works!(setsockopt(target, 0xffff, 0x700b, (&raw const server).cast(), size_of::<nt::Word>() as i32));
    works!(getpeername(target, &mut name, &mut 16));
    assert!(name == *peer);
    works!(send(target, c"zurück".as_ptr().cast(), 7, 0));
    assert!(recv(client, buffer.as_mut_ptr(), 16, 0) == 7);
    let mut last = ORDER;
    assert!(disconnect(client as nt::Word, &mut last, 1, 0) == 0 && WSAGetLastError() == 10022);
    assert!((disconnect(client as nt::Word, &mut last, 0, 0) == 1 || WSAGetLastError() == RUNNING) && result(client, &last, 1) == Ok(0));
    assert!(recv(target, buffer.as_mut_ptr(), 16, 0) == 0);

    // Ohne Platz für Daten reicht die Verbindung. Schließt der bereitgelegte Anschluss, ist der Auftrag zu Ende.
    let [first, second] = [0; 2].map(|_| works!(socket(2, 1, 6)));
    let mut orders = [ORDER; 2];
    let mut accept = |target, order: &mut Overlapped| {
        AcceptEx(server, target, buffer.as_mut_ptr(), 0, 32, 32, &mut 0, order as *mut _ as u64) == 0 && WSAGetLastError() == RUNNING
    };
    assert!(accept(first, &mut orders[0]) && accept(second, &mut orders[1]));
    works!(closesocket(first));
    assert!(result(server, &orders[0], 1) == Err(995));
    let caller = works!(socket(2, 1, 6));
    works!(super::connect(caller, &place, 16));
    assert!(result(server, &orders[1], 1) == Ok(0) && send(caller, c"x".as_ptr().cast(), 1, 0) == 1 && recv(second, buffer.as_mut_ptr(), 1, 0) == 1);
    // Niemand da
    works!(closesocket(server));
    let lonely = works!(socket(2, 1, 6));
    works!(bind(lonely, &address([0; 4], 0), 16));
    assert!(connect(lonely as nt::Word, &place, 16, null(), 0, null_mut(), &mut calling) == 0 && WSAGetLastError() == RUNNING);
    assert!(result(lonely, &calling, 1) == Err(10061) && GetOverlappedResult(lonely, &calling, &mut 0, 1) == 0 && GetLastError() == 1225);
    for s in [client, target, second, caller, lonely] {
        works!(closesocket(s));
    }
}
unsafe fn packets() {
    let [a, b] = [0; 2].map(|_| works!(socket(2, 2, 17)));
    let (mut data, mut order, mut flags, mut from, mut length) = ([0u8; 4], ORDER, 0, [0; 16], 16);
    let whole = Part(4, data.as_mut_ptr());
    assert!(receive(a, &[Part(4, data.as_mut_ptr())], &mut order, None) == 10022); // noch kein Port
    let mut place = address(LOCAL, 0);
    works!(bind(a, &place, 16));
    works!(getsockname(a, &mut place, &mut 16));
    for (text, wanted) in [(c"abc", Ok(3)), (c"abcdef", Err(10040))] {
        assert!(WSARecvFrom(a, &whole, 1, null_mut(), &mut flags, &mut from, &mut length, &mut order, None) == -1 && WSAGetLastError() == RUNNING);
        let (mut sending, bytes) = (ORDER, text.to_bytes());
        works!(WSASendTo(b, &Part(bytes.len() as u32, bytes.as_ptr()), 1, null_mut(), 0, &place, 16, &mut sending, None));
        assert!(result(a, &order, 1) == wanted && result(b, &sending, 0) == Ok(bytes.len() as u32));
        assert!(data[..3] == bytes[..3] && from[4..8] == LOCAL && port_of(&from) != 0);
    }
    assert!(&data == b"abcd");
    works!(closesocket(a));
    works!(closesocket(b));
}

/// Ein kleiner Server mit einem Port und vier Threads. Jede Verbindung schickt alles zurück.
struct Worker {
    order: Overlapped,
    data: [u8; 700],
    /// Gerade am Senden, und wie viel
    sending: u32,
}
#[bridge::callback]
unsafe extern "system" fn echo(port: u64) -> u32 {
    let mut served = 0;
    loop {
        let (success, bytes, s, place, error) = next(port, 20_000);
        assert!(place != 0 || success == 1, "Der Server wartet vergeblich: {error}");
        if place == 0 {
            return served;
        }
        let worker = &mut *(place as *mut Worker);
        if success == 0 || bytes == 0 {
            works!(closesocket(s));
            continue;
        }
        served += 1;
        worker.sending = if worker.sending == 0 { bytes } else { 0 };
        let done = if worker.sending != 0 {
            transmit(s, &worker.data[..bytes as usize], &mut worker.order)
        } else {
            receive(s, &[Part(700, worker.data.as_mut_ptr())], &mut worker.order, None)
        };
        assert!(done >= RUNNING && done != 10038, "Fehler {done}");
    }
}
unsafe fn small_server() {
    let port = CreateIoCompletionPort(NOTHING, 0, 0, 0);
    let threads = [0; 4].map(|_| CreateThread(0, 0, echo, port, 0, null_mut()));
    let mut workers: Vec<Worker> = (0..8).map(|_| Worker { order: ORDER, data: [0; 700], sending: 0 }).collect();
    let mut clients = Vec::new();
    for worker in &mut workers {
        let [client, s] = pair();
        assert!(CreateIoCompletionPort(s, port, s, 0) == port);
        assert!(receive(s, &[Part(700, worker.data.as_mut_ptr())], &mut worker.order, None) == RUNNING);
        clients.push(client);
    }
    let all: Vec<u8> = (0..20_000).map(pattern).collect();
    let mut back = vec![0u8; all.len()];
    for round in 0..3 {
        for &client in &clients {
            assert!(send(client, all.as_ptr(), all.len() as i32, 0) == all.len() as i32);
        }
        for &client in &clients {
            back.fill(0);
            assert!(recv(client, back.as_mut_ptr(), back.len() as i32, 8) == back.len() as i32 && back == all, "Runde {round}");
        }
    }
    for client in clients {
        works!(shutdown(client, 1));
        assert!(recv(client, back.as_mut_ptr(), 1, 0) == 0);
        works!(closesocket(client));
    }
    threads.iter().for_each(|_| assert!(PostQueuedCompletionStatus(port, 0, 0, 0) == 1));
    let served: u32 = threads.into_iter().map(|thread| result_of(thread)).sum();
    assert!(served > 1000, "Nur {served}");
    CloseHandle(port);
}

pub unsafe fn run() {
    with_events();
    with_port();
    with_routines();
    ready_sockets();
    packets();
    small_server();
    say!("Aufträge: OK");
}
