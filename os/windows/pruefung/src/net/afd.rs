// SPDX-License-Identifier: GPL-2.0-or-later
//! `AFD` direkt gefragt, einmal so wie mio und wepoll (eigenes Gerät) und einmal so wie libuv (über einen eigenen Anschluss),
//! dazu die selteneren Aufträge im Hintergrund.
use super::{overlapped::*, *};
use nt::{afd::*, Status};

type Block = [nt::Word; 2];
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtCreateFile(file: *mut u64, access: u32, attributes: *const [nt::Word; 6], result: *mut Block, size: u64, file_attributes: u32, share: u32,
        disposition: u32, options: u32, extended: u64, length: u32) -> Status;
    fn NtDeviceIoControlFile(file: u64, event: u64, routine: u64, context: u64, result: *mut Block, code: u32, input: *const PollInfo, input_length: u32,
        output: *mut PollInfo, output_length: u32) -> Status;
    fn NtCancelIoFileEx(file: u64, result: *const Block, own: *mut Block) -> Status;
}
#[bridge::import]
#[link(name = "ws2_32", kind = "raw-dylib")]
extern "system" {
    fn WSASocketW(family: i32, kind: i32, protocol: i32, info: *const Protocol, group: u32, flags: u32) -> u64;
    fn WSAEnumProtocolsW(wanted: *const i32, target: *mut Protocol, length: *mut u32) -> i32;
    fn WSARecv(s: u64, buffers: *const Part, number: u32, got: *mut u32, flags: *mut u32, overlapped: *mut Overlapped, routine: u64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCurrentThread() -> u64;
    fn QueueUserAPC(routine: unsafe extern "system" fn(nt::Word), thread: u64, value: u64) -> u32;
}
type Protocol = [u32; 157]; // WSAPROTOCOL_INFOW
const FOREVER: i64 = i64::MAX;
const SIZE: u32 = if WORD == 8 { size_of::<PollInfo>() } else { POLL_LENGTH_32 } as u32;
const RUNNING: u32 = 997;

unsafe fn device(name: &str, options: u32) -> Result<u64, Status> {
    let name = wide(name);
    let length = 2 * (name.len() as u64 - 1);
    let text = [(length | length << 16) as nt::Word, name.as_ptr() as nt::Word];
    let attributes = [size_of::<[nt::Word; 6]>() as nt::Word, 0, text.as_ptr() as nt::Word, 0, 0, 0];
    let mut file = 0;
    match NtCreateFile(&mut file, 0x10_0000, &attributes, &mut [0; 2], 0, 0, 3, 1, options, 0, 0) {
        Status::SUCCESS => Ok(file),
        status => Err(status),
    }
}
/// Eine Abfrage und ihr Speicher, so wie mio sie hält
struct Question {
    block: Block,
    info: PollInfo,
}
impl Question {
    fn new(socket: u64, events: u32) -> Self {
        Question { block: [0; 2], info: PollInfo { timeout: FOREVER, count: 1, exclusive: 0, socket: socket as nt::Word, events, status: 0 } }
    }
    /// Meldet sich am Port mit `key`, nicht mit der Adresse des Blocks.
    unsafe fn ask(&mut self, through: u64, event: u64, key: u64) -> Status {
        let info = &raw mut self.info;
        NtDeviceIoControlFile(through, event, 0, key, &mut self.block, IOCTL_AFD_POLL, info, SIZE, info, SIZE)
    }
    /// Status, Anzahl der Anschlüsse und Ereignisse
    fn answer(&self) -> (Status, u32, u32) {
        (Status(self.block[0] as u32), self.info.count, self.info.events)
    }
}
const LIKE_MIO: u32 = POLL_RECEIVE | POLL_ACCEPT | POLL_DISCONNECT | POLL_ABORT | POLL_CONNECT_FAIL | POLL_LOCAL_CLOSE;
const DONE: Status = Status::SUCCESS;

unsafe fn with_device() {
    assert!(device("\\Device\\Afdx", 0) == Err(Status::OBJECT_PATH_SYNTAX_BAD) && device("\\Device\\Afd\\Nyu", 0x20) == Err(Status::NOT_SUPPORTED));
    let afd = device("\\Device\\Afd\\Nyu", 0).unwrap();
    let port = CreateIoCompletionPort(afd, 0, 40, 0);
    assert!(port != 0 && SetFileCompletionNotificationModes(afd, 2) == 1);
    let (server, place) = listener();
    let client = works!(socket(2, 1, 6));
    let mut question = Question::new(server, LIKE_MIO);
    assert!(question.ask(afd, 0, 77) == Status::PENDING && question.block[0] as u32 == 0x103 && next(port, 20).4 == 258);
    works!(connect(client, &place, 16));
    assert!(next(port, 5000) == (1, SIZE, 40, 77, 0) && question.answer() == (DONE, 1, POLL_ACCEPT));
    let other = works!(accept(server, null_mut(), null_mut()));
    // Schreiben geht sofort, gemeldet wird es trotzdem auch am Port.
    let mut question = Question::new(client, LIKE_MIO | POLL_SEND);
    assert!(question.ask(afd, 0, 78) == DONE && question.answer() == (DONE, 1, POLL_SEND) && next(port, 0) == (1, SIZE, 40, 78, 0));
    let mut question = Question::new(client, LIKE_MIO);
    assert!(question.ask(afd, 0, 79) == Status::PENDING);
    works!(send(other, c"abc".as_ptr().cast(), 3, 0));
    assert!(next(port, 5000).3 == 79 && question.answer() == (DONE, 1, POLL_RECEIVE));
    // Es bleibt so, bis gelesen ist. Dann kommt das Ende.
    works!(shutdown(other, 1));
    let mut question = Question::new(client, LIKE_MIO);
    assert!(question.ask(afd, 0, 80) == DONE && question.answer().2 & POLL_RECEIVE != 0 && next(port, 0).3 == 80);
    assert!(recv(client, [0u8; 8].as_mut_ptr(), 8, 0) == 3);
    let mut question = Question::new(client, LIKE_MIO);
    let status = question.ask(afd, 0, 81);
    assert!(matches!(status, DONE | Status::PENDING) && next(port, 5000).3 == 81 && question.answer() == (DONE, 1, POLL_DISCONNECT));

    // Abbrechen über die Adresse des Blocks, genau einmal
    let [mut first, mut second] = [0; 2].map(|_| Question::new(server, LIKE_MIO));
    assert!(first.ask(afd, 0, 1) == Status::PENDING && second.ask(afd, 0, 2) == Status::PENDING);
    let mut own = [9; 2];
    assert!(NtCancelIoFileEx(afd, &first.block, &mut own) == DONE && own[0] == 0);
    assert!(next(port, 5000) == (0, 0, 40, 1, 995) && first.block[0] as u32 == Status::CANCELLED.0);
    assert!(NtCancelIoFileEx(afd, &first.block, &mut own) == Status::NOT_FOUND && next(port, 0).4 == 258);
    // Der gefragte Anschluss geht zu.
    works!(closesocket(server));
    assert!(next(port, 5000).3 == 2 && second.answer() == (DONE, 1, POLL_LOCAL_CLOSE));
    assert!(Question::new(server, LIKE_MIO).ask(afd, 0, 3) == Status::INVALID_HANDLE);
    // Niemand da, und der Grund steht dabei.
    let lonely = works!(socket(2, 1, 6));
    works!(ioctlsocket(lonely, NON_BLOCKING, &mut 1));
    fails!(connect(lonely, &place, 16), 10035);
    let mut question = Question::new(lonely, LIKE_MIO | POLL_SEND);
    question.ask(afd, 0, 4);
    assert!(next(port, 5000).3 == 4 && question.answer() == (DONE, 1, POLL_CONNECT_FAIL) && question.info.status == Status::CONNECTION_REFUSED.0);

    // Mit Frist, ohne Wartezeit und mit Ereignis statt Port
    let mut question = Question::new(other, POLL_RECEIVE);
    question.info.timeout = -200_000;
    assert!(question.ask(afd, 0, 5) == Status::PENDING && next(port, 5000) == (1, POLL_HEAD as u32, 40, 5, 0));
    assert!((question.block[0] as u32, question.info.count) == (Status::TIMEOUT.0, 0)); // Dahinter bleibt alles, wie es war.
    let event = WSACreateEvent();
    let mut question = Question::new(other, POLL_RECEIVE);
    assert!(question.ask(afd, event, 0) == Status::PENDING && WaitForSingleObject(event, 20) == 258);
    works!(send(client, c"x".as_ptr().cast(), 1, 0));
    assert!(WaitForSingleObject(event, 5000) == 0 && question.answer() == (DONE, 1, POLL_RECEIVE) && next(port, 0).4 == 258);
    // Geht das Gerät zu, sind auch seine Abfragen zu Ende.
    let mut question = Question::new(client, POLL_RECEIVE);
    assert!(question.ask(afd, event, 0) == Status::PENDING);
    CloseHandle(afd);
    assert!(WaitForSingleObject(event, 5000) == 0 && question.block[0] as u32 == Status::CANCELLED.0);
    for s in [client, other, lonely] {
        works!(closesocket(s));
    }
    WSACloseEvent(event);
    CloseHandle(port);
}

/// Windows selbst nennt diese Kennung für IPv4 ohne Zwischenschicht, libuv prüft genau sie.
const PROVIDER: [u32; 4] = [0xe70f_1aa0, 0x11cf_ab8b, 0x8000_a38c, 0x92a1_485f];
/// Und diese für IPv6
const PROVIDER_6: [u32; 4] = [0xf9ea_b0c0, 0x11d0_26d4, 0xaa00_bfbb, 0xe434_6c00];
unsafe fn like_libuv() {
    let [a, b] = pair();
    let (mut base, mut got) = (0, 0);
    works!(WSAIoctl(b, 0x4800_0022, null(), 0, &mut base, WORD as u32, &mut got, 0, 0));
    assert!(base == b && got as usize == WORD);
    fails!(WSAIoctl(b, 0x4800_0022, null(), 0, &mut base, WORD as u32 - 4, &mut got, 0, 0), 10014);
    let (mut info, mut length) = ([0; 157], 628);
    works!(getsockopt(b, 0xffff, 0x2005, info.as_mut_ptr(), &mut length));
    assert!(length == 628 && info[5..9] == PROVIDER && info[19] == 2 && info[22..24] == [1, 6]);
    let mut short = 100;
    fails!(getsockopt(b, 0xffff, 0x2005, info.as_mut_ptr(), &mut short), 10014);
    let mut all = [[0u32; 157]; 4];
    let mut room = 0;
    fails!(WSAEnumProtocolsW(null(), null_mut(), &mut room), 10055);
    assert!(room == 4 * 628 && WSAEnumProtocolsW(null(), all.as_mut_ptr(), &mut room) == 4 && all[0] == info && all[1][22..24] == [2, 17]);
    assert!(all[2][5..9] == PROVIDER_6 && all[2][19..24] == [23, 28, 28, 1, 6] && all[3][5..9] == PROVIDER_6 && all[3][22..24] == [2, 17]);
    assert!(WSAEnumProtocolsW([17, 0].as_ptr(), all.as_mut_ptr(), &mut room) == 2 && all[0][23] == 17 && all[1][19] == 23);
    let six = works!(socket(23, 1, 6));
    works!(getsockopt(six, 0xffff, 0x2005, info.as_mut_ptr(), &mut length));
    assert!(info[5..9] == PROVIDER_6 && info[19] == 23);
    works!(closesocket(six));

    let peer = works!(WSASocketW(-1, -1, -1, &info, 0, 0x81));
    let mut foreign = info;
    foreign[5] ^= 1;
    assert!(WSASocketW(-1, -1, -1, &foreign, 0, 0x81) == NOTHING && WSAGetLastError() == 10022);
    let port = CreateIoCompletionPort(peer, 0, peer, 0);
    let mut order: Overlapped = ORDER;
    let place = &raw mut order;
    let mut poll = PollInfo { timeout: FOREVER, count: 1, exclusive: 1, socket: b as nt::Word, events: POLL_RECEIVE | POLL_DISCONNECT | POLL_ACCEPT | POLL_ABORT, status: 0 };
    let ask = |poll: &mut PollInfo, order: *mut Overlapped| NtDeviceIoControlFile(peer, 0, 0, order as u64, order.cast(), IOCTL_AFD_POLL, poll, SIZE, poll, SIZE);
    assert!(ask(&mut poll, place) == Status::PENDING);
    // Die zweite ersetzt die erste, die sich ohne Ereignis meldet.
    let (mut newer, mut second) = (PollInfo { events: poll.events | POLL_SEND, ..poll }, ORDER);
    assert!(ask(&mut newer, &mut second) == DONE && newer.events == POLL_SEND && newer.count == 1);
    let mut both = [next(port, 5000), next(port, 5000)].map(|entry| (entry.0, entry.1, entry.3));
    both.sort_by_key(|entry| entry.1);
    assert!(both == [(1, POLL_HEAD as u32, place as u64), (1, SIZE, &raw const second as u64)] && poll.count == 0);
    (poll.count, poll.events) = (1, POLL_RECEIVE | POLL_DISCONNECT);
    assert!(ask(&mut poll, place) == Status::PENDING);
    works!(send(a, c"x".as_ptr().cast(), 1, 0));
    assert!(next(port, 5000).3 == place as u64 && poll.events == POLL_RECEIVE);
    // Abbrechen geht über den eigenen Anschluss, auch wenn der gefragte schon zu ist.
    (poll.events, poll.socket) = (POLL_RECEIVE, a as nt::Word);
    assert!(ask(&mut poll, place) == Status::PENDING && CancelIoEx(peer, place) == 1 && next(port, 5000).4 == 995);
    // Hart getrennt
    poll.events = POLL_RECEIVE | POLL_ABORT;
    assert!(ask(&mut poll, place) == Status::PENDING);
    works!(closesocket(b)); // ungelesen
    assert!(next(port, 5000).3 == place as u64 && poll.events == POLL_ABORT);
    works!(closesocket(a));
    works!(closesocket(peer));
    CloseHandle(port);
}

/// Alles abwarten, Stück für Stück in zwei Puffer
unsafe fn whole() {
    let [a, b] = pair();
    let total = 200_000;
    let all: Vec<u8> = (0..total).map(pattern).collect();
    let mut into = vec![0u8; total];
    let (first, rest) = into.split_at_mut(70_001);
    let parts = [Part(first.len() as u32, first.as_mut_ptr()), Part(rest.len() as u32, rest.as_mut_ptr())];
    let mut order = ORDER;
    let start = |parts: &[Part], order: &mut Overlapped, mut flags: u32| {
        let mut got = 77;
        if WSARecv(b, parts.as_ptr(), parts.len() as u32, &mut got, &mut flags, order, 0) == 0 { 1000 + got } else { WSAGetLastError() }
    };
    assert!(start(&parts, &mut order, 8 | 2) == 10045);
    assert!(start(&parts, &mut order, 8) == RUNNING);
    works!(send(a, all.as_ptr(), 1000, 0));
    Sleep(20);
    assert!(result(b, &order, 0) == Err(996));
    let mut at = 1000;
    while at < total {
        at += works!(send(a, all[at..].as_ptr(), (total - at).min(33_333) as i32, 0)) as usize;
    }
    assert!(result(b, &order, 1) == Ok(total as u32) && into == all);
    // Liegt schon alles da, ist es gleich fertig, sonst endet es mit der Verbindung oder einem Abbruch.
    works!(send(a, c"abcdef".as_ptr().cast(), 6, 0));
    let mut small = [0u8; 4];
    let part = [Part(4, small.as_mut_ptr())];
    assert!(start(&part, &mut order, 8) == 1004 && &small == b"abcd");
    assert!(start(&part, &mut order, 8) == RUNNING);
    Sleep(20);
    works!(shutdown(a, 1));
    assert!(result(b, &order, 1) == Ok(2) && &small[..2] == b"ef");
    works!(closesocket(a));
    works!(closesocket(b));
}

type Disconnect = unsafe extern "system" fn(nt::Word, *mut Overlapped, u32, u32) -> i32;
type Connect = unsafe extern "system" fn(nt::Word, *const Address, i32, *const u8, u32, *mut u32, *mut Overlapped) -> i32;
/// Eine Datei im Hintergrund schicken, und danach denselben Anschluss für die nächste Verbindung nehmen
unsafe fn files_and_reuse() {
    const SIZE: usize = 300_000;
    let all: Vec<u8> = (0..SIZE).map(pattern).collect();
    let file = CreateFileA(c"C:\\Benutzer\\Nutzer\\hinten.bin".as_ptr().cast(), 0xc000_0000, 3, 0, 2, 0x400_0000, 0);
    let mut count = 0;
    // Vorn stehen 100 Bytes, die nicht mit sollen.
    assert!(file != NOTHING && WriteFile(file, [9u8; 100].as_ptr(), 100, &mut count, 0) == 1);
    assert!(WriteFile(file, all[2..].as_ptr(), SIZE as u32 - 4, &mut count, 0) == 1);
    let around = Around(all.as_ptr(), 2, all[SIZE - 2..].as_ptr(), 2);
    let (server, place) = listener();
    let [client, target] = [0; 2].map(|_| works!(socket(2, 1, 6)));
    works!(bind(client, &address([0; 4], 0), 16));
    let connect: Connect = function(client, [0xb9, 0x07, 0xa2, 0x25, 0xf3, 0xdd, 0x60, 0x46], [0x8e, 0xe9, 0x76, 0xe5, 0x8c, 0x74, 0x06, 0x3e]);
    let disconnect: Disconnect = function(client, [0x11, 0x2e, 0xda, 0x7f, 0x30, 0x86, 0x6f, 0x43], [0xa0, 0x31, 0xf5, 0x36, 0xa6, 0xee, 0xc1, 0x57]);
    let (mut taking, mut calling, mut sending) = (ORDER, ORDER, order_at(100));
    let mut room = [0u8; 64];
    // Jede Runde zu einem anderen Server, denn dieselbe Verbindung läuft erst noch aus.
    let mut servers = vec![(server, place)];
    for round in 0..3 {
        let (server, place) = servers[round];
        assert!(AcceptEx(server, target, room.as_mut_ptr(), 0, 32, 32, &mut 0, &raw mut taking as u64) == 0 && WSAGetLastError() == RUNNING, "Runde {round}");
        assert!(connect(client as nt::Word, &place, 16, null(), 0, null_mut(), &mut calling) == 1 || WSAGetLastError() == RUNNING, "Runde {round}: {}", WSAGetLastError());
        assert!(result(client, &calling, 1) == Ok(0) && result(server, &taking, 1) == Ok(0));
        let thread = CreateThread(0, 0, reader, client, 0, null_mut());
        // Schicken, trennen und den Anschluss freimachen, in einem Auftrag
        assert!(TransmitFile(target, file, 0, 0, &raw mut sending as u64, &around, 3) == 1 || WSAGetLastError() == RUNNING);
        assert!(result(target, &sending, 1) == Ok(SIZE as u32) && super::result_of(thread) == SIZE as u32);
        assert!(send(target, room.as_ptr(), 1, 0) == -1 && WSAGetLastError() == 10057);
        if round == 1 {
            assert!(disconnect(client as nt::Word, null_mut(), 2, 0) == 1, "Fehler {}", WSAGetLastError());
        } else {
            assert!((disconnect(client as nt::Word, &mut calling, 2, 0) == 1 || WSAGetLastError() == RUNNING) && result(client, &calling, 1) == Ok(0));
        }
        servers.push(listener());
    }
    // Zweimal trennen geht nicht, und die Datei darf unterwegs nicht verschwinden.
    assert!(disconnect(client as nt::Word, null_mut(), 2, 0) == 0 && WSAGetLastError() == 10057);
    let [a, b] = pair();
    let thread = CreateThread(0, 0, reader, b, 0, null_mut());
    assert!(TransmitFile(a, file, 0, 0, &raw mut sending as u64, &around, 1) == 1 || WSAGetLastError() == RUNNING);
    CloseHandle(file);
    assert!(result(a, &sending, 1) == Ok(SIZE as u32) && super::result_of(thread) == SIZE as u32);
    for s in servers.into_iter().map(|(server, _)| server).chain([client, target, a, b]) {
        works!(closesocket(s));
    }
}

type Receive = unsafe extern "system" fn(nt::Word, *mut Message, *mut u32, *mut Overlapped, nt::Word) -> i32;
unsafe fn messages() {
    let [a, b] = [0; 2].map(|_| works!(socket(2, 2, 17)));
    let mut place = address(LOCAL, 0);
    works!(bind(a, &place, 16));
    works!(getsockname(a, &mut place, &mut 16));
    let receive: Receive = function(a, [0xc8, 0xd7, 0x89, 0xf6, 0x1f, 0x6f, 0x6b, 0x43], [0x8a, 0x53, 0xe5, 0x4f, 0xe3, 0x51, 0xc3, 0x22]);
    let (mut from, mut data, mut order) = ([0; 16], [0u8; 4], ORDER);
    let part = Part(4, data.as_mut_ptr());
    for (text, wanted, cut) in [(c"abcdef", Err(10040), 0x100), (c"abc", Ok(3), 0)] {
        let mut message = Message(&mut from, 16, &part, 1, Part(5, null()), 0);
        assert!(receive(a as nt::Word, &mut message, null_mut(), &mut order, 0) == -1 && WSAGetLastError() == RUNNING);
        works!(sendto(b, text.as_ptr().cast(), text.count_bytes() as i32, 0, &place, 16));
        assert!(result(a, &order, 1) == wanted && message.5 == cut && message.4.0 == 0 && message.1 == 16 && from[4..8] == LOCAL && &data[..3] == b"abc");
    }
    works!(closesocket(a));
    works!(closesocket(b));
}

static CALLED: AtomicU32 = AtomicU32::new(0);
#[bridge::callback]
unsafe extern "system" fn called(value: u64) {
    CALLED.fetch_add(value as u32, SeqCst);
}
/// Am Port warten und dabei Rückrufe annehmen
unsafe fn port_and_routines() {
    let port = CreateIoCompletionPort(NOTHING, 0, 0, 0);
    let (mut entries, mut count) = ([[0 as nt::Word; 4]; 2], 9);
    let mut wait = |time| (GetQueuedCompletionStatusEx(port, entries.as_mut_ptr(), 2, &mut count, time, 1), GetLastError(), count);
    assert!(wait(10) == (0, 258, 0));
    assert!(QueueUserAPC(called, GetCurrentThread(), 5) == 1 && CALLED.load(SeqCst) == 0);
    assert!(wait(5000) == (0, 0xc0, 0) && CALLED.load(SeqCst) == 5);
    // Was schon am Port liegt, geht vor.
    assert!(PostQueuedCompletionStatus(port, 3, 4, 0) == 1 && QueueUserAPC(called, GetCurrentThread(), 1) == 1);
    let (result, _, count) = wait(5000);
    assert!(result == 1 && count == 1 && CALLED.load(SeqCst) == 5 && SleepEx(0, 1) == 0xc0 && CALLED.load(SeqCst) == 6);
    CloseHandle(port);
}

pub unsafe fn run() {
    with_device();
    like_libuv();
    whole();
    files_and_reuse();
    messages();
    port_and_routines();
    say!("AFD: OK");
}
