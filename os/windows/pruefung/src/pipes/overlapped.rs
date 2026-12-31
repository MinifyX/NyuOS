// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufträge im Hintergrund an Leitungen und Dateien
use super::*;

type Routine = unsafe extern "system" fn(u32, u32, *mut Overlapped);
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetOverlappedResult(file: u64, overlapped: *const Overlapped, count: *mut u32, wait: i32) -> i32;
    fn CancelIo(file: u64) -> i32;
    fn CancelIoEx(file: u64, overlapped: *const Overlapped) -> i32;
    fn SleepEx(milliseconds: u32, alertable: i32) -> u32;
    fn ReadFileEx(file: u64, buffer: *mut u8, length: u32, overlapped: *mut Overlapped, routine: Option<Routine>) -> i32;
    fn WriteFileEx(file: u64, buffer: *const u8, length: u32, overlapped: *mut Overlapped, routine: Option<Routine>) -> i32;
}
const BACKGROUND: u32 = 0x4000_0000;
/// 0 heißt: gleich fertig, 997: läuft noch.
const RUNNING: u32 = 997;

unsafe fn receive(file: u64, buffer: &mut [u8], order: &mut Overlapped) -> u32 {
    let worked = ReadFile(file, buffer.as_mut_ptr(), buffer.len() as u32, null_mut(), &raw mut *order as u64);
    if worked == 1 { 0 } else { GetLastError() }
}
unsafe fn transmit(file: u64, bytes: &[u8], order: &mut Overlapped) -> u32 {
    let worked = WriteFile(file, bytes.as_ptr(), bytes.len() as u32, null_mut(), &raw mut *order as u64);
    if worked == 1 { 0 } else { GetLastError() }
}
unsafe fn result(file: u64, order: &Overlapped, wait: i32) -> Result<u32, u32> {
    let mut count = 0;
    if GetOverlappedResult(file, order, &mut count, wait) == 1 { Ok(count) } else { Err(GetLastError()) }
}
/// Fehler, Bytes, Schlüssel und Auftrag
unsafe fn next(port: u64, wait: u32) -> (u32, u32, u64, u64) {
    let (mut bytes, mut key, mut order) = (0, 0, 0);
    let worked = GetQueuedCompletionStatus(port, &mut bytes, &mut key, &mut order, wait);
    (if worked == 1 { 0 } else { GetLastError() }, bytes, key, order)
}
fn place(order: &Overlapped) -> u64 {
    &raw const *order as u64
}
unsafe fn both(mode: u32) -> [u64; 2] {
    let server = offer(3 | BACKGROUND, mode, 1);
    let client = CreateFileW(wide(NAME).as_ptr(), READ | WRITE, 0, 0, 3, BACKGROUND, 0);
    assert!(server != INVALID && client != INVALID, "{}", GetLastError());
    [server, client]
}

pub unsafe fn run() {
    with_events();
    with_port();
    with_messages();
    with_routines();
    crowd();
    files();
    say!("Aufträge im Hintergrund stimmen.");
}

unsafe fn with_events() {
    let event = CreateEventA(0, 1, 1, null());
    let (server, mut order) = (offer(3 | BACKGROUND, 0, 1), order_with(event));
    assert!(server != INVALID);
    fails!(ConnectNamedPipe(server, place(&order)), 997);
    assert!(result(server, &order, 0) == Err(996) && WaitForSingleObject(event, 20) == 258);
    let client = CreateFileW(wide(NAME).as_ptr(), READ | WRITE, 0, 0, 3, BACKGROUND, 0);
    assert!(client != INVALID && WaitForSingleObject(event, 5000) == 0 && result(server, &order, 1) == Ok(0));
    fails!(ConnectNamedPipe(server, place(&order)), 535);

    // Erst lesen, dann schreiben
    let (mut data, mut sending) = ([0u8; 8], ORDER);
    assert!(receive(server, &mut data, &mut order) == RUNNING && WaitForSingleObject(event, 20) == 258);
    assert!(transmit(client, b"abc", &mut sending) == 0 && result(client, &sending, 0) == Ok(3));
    assert!(WaitForSingleObject(event, 5000) == 0 && result(server, &order, 1) == Ok(3) && &data[..3] == b"abc");
    // Erst schreiben, dann lesen
    assert!(transmit(client, b"defg", &mut sending) == 0);
    assert!(receive(server, &mut data, &mut order) == 0 && result(server, &order, 0) == Ok(4) && &data[..4] == b"defg");
    // In beide Richtungen zugleich, das eine hält das andere nicht auf.
    assert!(receive(server, &mut data, &mut order) == RUNNING);
    let (mut other, mut waiting) = ([0u8; 8], ORDER);
    assert!(receive(client, &mut other, &mut waiting) == RUNNING);
    assert!(transmit(server, b"hin", &mut sending) == 0 && result(client, &waiting, 1) == Ok(3) && &other[..3] == b"hin");
    assert!(transmit(client, b"her", &mut sending) == 0 && result(server, &order, 1) == Ok(3) && &data[..3] == b"her");
    // Mehrere Aufträge kommen der Reihe nach dran.
    let (mut parts, mut orders) = ([[0u8; 3]; 4], [ORDER; 4]);
    for (part, order) in parts.iter_mut().zip(&mut orders) {
        assert!(receive(server, part, order) == RUNNING);
    }
    assert!(transmit(client, b"aaabbbcccddd", &mut sending) == 0);
    for (i, order) in orders.iter().enumerate() {
        assert!(result(server, order, 1) == Ok(3) && parts[i] == [b'a' + i as u8; 3]);
    }

    // Abbrechen: nur den einen, dann alle
    assert!(receive(server, &mut data, &mut order) == RUNNING && receive(server, &mut other, &mut orders[0]) == RUNNING);
    fails!(CancelIoEx(server, &orders[1]), 1168);
    assert!(CancelIoEx(server, &order) == 1 && result(server, &order, 1) == Err(995) && result(server, &orders[0], 0) == Err(996));
    assert!(CancelIo(server) == 1 && result(server, &orders[0], 1) == Err(995));
    fails!(CancelIoEx(server, null()), 1168);

    // Die Gegenseite geht.
    assert!(receive(server, &mut data, &mut order) == RUNNING);
    close(&[client]);
    assert!(result(server, &order, 1) == Err(109));
    // Trennen, und derselbe Anschluss nimmt den Nächsten an.
    assert!(DisconnectNamedPipe(server) == 1);
    fails!(ConnectNamedPipe(server, place(&order)), 997);
    let client = open(READ | WRITE);
    assert!(client != INVALID && result(server, &order, 1) == Ok(0));
    // Diese Seite ist gewöhnlich geöffnet: Mit OVERLAPPED ist der Aufruf bei der Rückkehr fertig.
    assert!(put(server, b"warten") == 1);
    assert!(receive(client, &mut data, &mut sending) == 0 && result(client, &sending, 0) == Ok(6) && &data[..6] == b"warten");
    close(&[client, server, event]);
}

unsafe fn with_port() {
    let [server, client] = both(0);
    let port = CreateIoCompletionPort(server, 0, 7, 0);
    assert!(port != 0 && CreateIoCompletionPort(client, port, 8, 0) == port);
    fails!(CreateIoCompletionPort(client, port, 9, 0), 87);
    let (mut data, mut reading, mut sending) = ([0u8; 8], ORDER, ORDER);
    assert!(receive(server, &mut data, &mut reading) == RUNNING && next(port, 0) == (258, 0, 0, 0));
    // Auch was sofort fertig ist, meldet sich am Port.
    assert!(transmit(client, b"abc", &mut sending) == 0);
    let mut both_done = [next(port, 5000), next(port, 5000)];
    both_done.sort_by_key(|done| done.2);
    assert!(both_done == [(0, 3, 7, place(&reading)), (0, 3, 8, place(&sending))], "{both_done:?}");
    // Viel mehr, als in den Puffer passt
    let large: Vec<u8> = (0..300_000u32).map(|i| (i * 7 >> 3) as u8).collect();
    assert!(transmit(client, &large, &mut sending) == RUNNING && next(port, 0).0 == 258);
    let (mut arrived, mut room) = (Vec::<u8>::new(), vec![0u8; 50_000]);
    let mut finished = false;
    while arrived.len() < large.len() {
        receive(server, &mut room, &mut reading);
        loop {
            let (error, bytes, key, order) = next(port, 5000);
            assert!(error == 0, "{error}");
            if key == 7 {
                assert!(order == place(&reading) && bytes > 0);
                arrived.extend(&room[..bytes as usize]);
                break;
            }
            assert!(!finished && (key, order, bytes) == (8, place(&sending), 300_000));
            finished = true;
        }
    }
    assert!(arrived == large && (finished || next(port, 5000) == (0, 300_000, 8, place(&sending))));
    // Mit gesetztem untersten Bit im Ereignis bleibt der Port still.
    let event = CreateEventA(0, 1, 0, null());
    let mut quiet = order_with(event | 1);
    assert!(transmit(client, b"still", &mut quiet) == 0 && WaitForSingleObject(event, 5000) == 0 && next(port, 20).0 == 258);
    assert!(receive(server, &mut data, &mut reading) == 0 && next(port, 5000) == (0, 5, 7, place(&reading)));
    // Abgebrochen, und beim Schließen des eigenen Handles
    assert!(receive(server, &mut data, &mut reading) == RUNNING && CancelIoEx(server, null()) == 1);
    assert!(next(port, 5000) == (995, 0, 7, place(&reading)));
    assert!(receive(client, &mut data, &mut reading) == RUNNING);
    close(&[client]);
    let (error, _, key, order) = next(port, 5000);
    assert!(error != 0 && (key, order) == (8, place(&reading)), "{error}");
    close(&[server, port, event]);
}

unsafe fn with_messages() {
    let [server, client] = both(MESSAGES);
    let (mut small, mut order, mut sending) = ([0u8; 3], ORDER, ORDER);
    // Zu klein: Der Rest der Nachricht bleibt liegen.
    assert!(receive(server, &mut small, &mut order) == RUNNING && transmit(client, b"abcde", &mut sending) == 0);
    assert!(result(server, &order, 1) == Err(234) && order[1] == 3 && &small == b"abc");
    assert!(receive(server, &mut small, &mut order) == 0 && result(server, &order, 1) == Ok(2) && &small[..2] == b"de");
    assert!(transmit(client, b"vier", &mut sending) == 0 && receive(server, &mut small, &mut order) == 234);
    assert!(receive(server, &mut small, &mut order) == 0 && order[1] == 1);
    // Eine leere Nachricht ist auch eine.
    assert!(receive(server, &mut small, &mut order) == RUNNING && transmit(client, b"", &mut sending) == 0);
    assert!(result(server, &order, 1) == Ok(0));
    close(&[server, client]);
}

static CALLS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
unsafe extern "system" fn arrived(error: u32, bytes: u32, _order: *mut Overlapped) {
    CALLS[0].fetch_add(1, SeqCst);
    CALLS[1].store(error, SeqCst);
    CALLS[2].store(bytes, SeqCst);
}
unsafe fn with_routines() {
    const CALLED: u32 = 0xc0;
    let calls = || [0, 1, 2].map(|i| CALLS[i].load(SeqCst));
    let [server, client] = both(0);
    // Das Ereignisfeld gehört hier dem Programm.
    let (mut data, mut order, mut sending) = ([0u8; 8], order_with(0x1234), order_with(0x5678));
    assert!(ReadFileEx(server, data.as_mut_ptr(), 8, &mut order, Some(arrived)) == 1);
    assert!(SleepEx(20, 1) == 0 && calls() == [0; 3]);
    assert!(put(client, b"abc") == 1 && SleepEx(5000, 1) == CALLED && calls() == [1, 0, 3] && &data[..3] == b"abc");
    assert!(WriteFileEx(client, b"zwei".as_ptr(), 4, &mut sending, Some(arrived)) == 1);
    assert!(SleepEx(5000, 1) == CALLED && calls() == [2, 0, 4] && order[EVENT] == 0x1234 && sending[EVENT] == 0x5678);
    assert!(get(server, 8).unwrap() == b"zwei");
    assert!(ReadFileEx(server, data.as_mut_ptr(), 8, &mut order, Some(arrived)) == 1 && CancelIo(server) == 1);
    assert!(SleepEx(5000, 1) == CALLED && calls() == [3, 995, 0]);
    close(&[client]);
    fails!(ReadFileEx(server, data.as_mut_ptr(), 8, &mut order, Some(arrived)), 109);
    assert!(SleepEx(20, 1) == 0 && calls()[0] == 3);
    close(&[server]);
}

const ROUNDS: u32 = 500;
#[bridge::callback]
unsafe extern "system" fn sender(pipe: u64) -> u32 {
    (0..ROUNDS).all(|i| put(pipe, &i.to_le_bytes()) == 1).into()
}
/// Vier Leitungen an einem Port, geschrieben wird in eigenen Threads.
unsafe fn crowd() {
    let port = CreateIoCompletionPort(INVALID, 0, 0, 0);
    let (mut orders, mut rooms, mut expected) = ([ORDER; 4], [[0u8; 4]; 4], [0u32; 4]);
    let (mut servers, mut clients) = ([0; 4], [0; 4]);
    for i in 0..4 {
        servers[i] = offer(3 | BACKGROUND, 0, 4);
        clients[i] = CreateFileW(wide(NAME).as_ptr(), READ | WRITE, 0, 0, 3, BACKGROUND, 0);
        assert!(clients[i] != INVALID && CreateIoCompletionPort(servers[i], port, i as u64, 0) == port);
        assert!(receive(servers[i], &mut rooms[i], &mut orders[i]) == RUNNING);
    }
    let threads = clients.map(|client| thread(sender, client));
    for _ in 0..4 * ROUNDS {
        let (error, bytes, key, order) = next(port, 10_000);
        let i = key as usize;
        assert!((error, bytes, order) == (0, 4, place(&orders[i])), "{error}, {bytes} Bytes");
        assert!(rooms[i] == expected[i].to_le_bytes(), "{:?} statt {}", rooms[i], expected[i]);
        expected[i] += 1;
        assert!(matches!(receive(servers[i], &mut rooms[i], &mut orders[i]), 0 | RUNNING));
    }
    assert!(expected == [ROUNDS; 4] && threads.into_iter().all(|thread| finished(thread)));
    close(&servers);
    close(&clients);
    close(&[port]);
}

unsafe fn files() {
    let name = wide(r"C:\Benutzer\Nutzer\hintergrund.bin");
    let file = CreateFileW(name.as_ptr(), READ | WRITE, 0, 0, 2, BACKGROUND | 0x400_0000, 0); // löscht sich beim Schließen
    let port = CreateIoCompletionPort(file, 0, 3, 0);
    assert!(file != INVALID && port != 0);
    let (mut data, mut order) = ([0u8; 8], order_at(100));
    // Ob Windows gleich fertig wird oder nicht, ist offen. Am Port meldet es sich immer.
    assert!(matches!(transmit(file, b"hundert", &mut order), 0 | RUNNING) && next(port, 5000) == (0, 7, 3, place(&order)));
    order[2] = 98;
    assert!(matches!(receive(file, &mut data, &mut order), 0 | RUNNING) && next(port, 5000) == (0, 8, 3, place(&order)));
    assert!(&data == b"\0\0hundert"[..8].as_ref() && result(file, &order, 1) == Ok(8));
    order[2] = 107;
    // Vom Ende der Datei erfährt man bei Windows immer erst danach, auch am Port.
    assert!(receive(file, &mut data, &mut order) == RUNNING && next(port, 5000) == (38, 0, 3, place(&order)) && result(file, &order, 1) == Err(38));
    // Ohne OVERLAPPED fehlt die Stelle.
    fails!(ReadFile(file, data.as_mut_ptr(), 8, &mut 0, 0), 87);
    fails!(WriteFile(file, data.as_ptr(), 8, &mut 0, 0), 87);
    let mut size = 0;
    assert!(SetFilePointerEx(file, 50, null_mut(), 0) == 1 && SetEndOfFile(file) == 1 && GetFileSizeEx(file, &mut size) == 1 && size == 50);
    close(&[file, port]);

    let file = CreateFileW(name.as_ptr(), READ | WRITE, 0, 0, 2, BACKGROUND | 0x400_0000, 0);
    let (event, before) = (CreateEventA(0, 1, 0, null()), CALLS[0].load(SeqCst));
    order = order_with(event);
    assert!(matches!(transmit(file, b"Datei", &mut order), 0 | RUNNING) && result(file, &order, 1) == Ok(5) && WaitForSingleObject(event, 0) == 0);
    order = ORDER;
    assert!(ReadFileEx(file, data.as_mut_ptr(), 8, &mut order, Some(arrived)) == 1 && SleepEx(5000, 1) == 0xc0);
    assert!(&data[..5] == b"Datei" && [0, 1, 2].map(|i| CALLS[i].load(SeqCst)) == [before + 1, 0, 5]);
    close(&[file, event]);
}
