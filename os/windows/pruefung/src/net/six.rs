// SPDX-License-Identifier: GPL-2.0-or-later
//! Dasselbe über IPv6, dazu Anschlüsse für beide Arten zusammen und die Namen
use super::{overlapped::result, *};

type Place = [u8; 28];
const LOCAL6: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
const NET: [u8; 8] = [0x20, 1, 0x0d, 0xb8, 0, 1, 0, 0];
const SERVER: [u8; 16] = [0x20, 1, 0x0d, 0xb8, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0];
const FAMILY: i32 = 23;
const LEVEL: i32 = 41;
const ONLY: i32 = 27;
const RUNNING: u32 = 997;

fn place(ip: [u8; 16], port: u16) -> Place {
    let mut place = [0; 28];
    place[0] = FAMILY as u8;
    place[2..4].copy_from_slice(&port.to_be_bytes());
    place[8..24].copy_from_slice(&ip);
    place
}
fn mapped([a, b, c, d]: [u8; 4]) -> [u8; 16] {
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, a, b, c, d]
}
fn port(place: &Place) -> u16 {
    u16::from_be_bytes([place[2], place[3]])
}
/// Der eigene Name eines Anschlusses, dahinter darf nichts stehen.
unsafe fn own(s: u64) -> Place {
    let (mut buffer, mut length) = ([0xa5u8; 40], 40);
    works!(getsockname(s, buffer.as_mut_ptr().cast(), &mut length));
    assert!(length == 28 && buffer[28..] == [0xa5; 12]);
    buffer[..28].try_into().unwrap()
}
unsafe fn open(both: bool) -> u64 {
    let s = works!(socket(FAMILY, 1, 6));
    let (mut only, mut length) = (9, 4);
    works!(getsockopt(s, LEVEL, ONLY, &mut only, &mut length));
    assert!(only == 1);
    if both {
        works!(setsockopt(s, LEVEL, ONLY, &0, 4));
        works!(getsockopt(s, LEVEL, ONLY, &mut only, &mut length));
        assert!(only == 0);
    }
    s
}
unsafe fn listener(ip: [u8; 16], both: bool) -> (u64, Place) {
    let server = open(both);
    works!(bind(server, place(ip, 0).as_ptr().cast(), 28));
    works!(listen(server, 5));
    (server, own(server))
}
/// Nimmt an und liefert auch, wer da ist.
unsafe fn taken(server: u64) -> (u64, Place) {
    let (mut from, mut length) = ([0; 28], 28);
    let s = works!(accept(server, from.as_mut_ptr().cast(), &mut length));
    assert!(length == 28);
    (s, from)
}
unsafe fn talk(a: u64, b: u64) {
    let mut buffer = [0u8; 8];
    works!(send(a, c"hallo".as_ptr().cast(), 5, 0));
    assert!(recv(b, buffer.as_mut_ptr(), 8, 0) == 5 && &buffer[..5] == b"hallo");
}

unsafe fn streams() {
    let (server, there) = listener(LOCAL6, false);
    let client = open(false);
    let four = works!(socket(2, 1, 6));
    // Zu kurz, falsche Art, eine Karte, die es nicht gibt
    fails!(connect(client, there.as_ptr().cast(), 16), 10014);
    fails!(connect(client, &address(LOCAL, port(&there)), 28), 10047);
    fails!(connect(four, there.as_ptr().cast(), 28), 10047);
    let mut link = place([0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], 80);
    link[24] = 7;
    fails!(connect(client, link.as_ptr().cast(), 28), 10049);
    fails!(connect(client, place([0; 16], 80).as_ptr().cast(), 28), 10049);
    // Ohne Karte und nur für IPv6 geht es weder ins Netz noch zu IPv4.
    for ip in [SERVER, mapped(LOCAL)] {
        assert!(connect(client, place(ip, port(&there)).as_ptr().cast(), 28) == -1);
    }
    fails!(connect(four, &address(LOCAL, port(&there)), 16), 10061); // Derselbe Port, aber nicht dieselbe Tür
    works!(connect(client, there.as_ptr().cast(), 28));
    let mut small = [0u8; 16];
    fails!(getsockname(client, &mut small, &mut 16), 10014);
    let (other, from) = taken(server);
    assert!(from == own(client) && from[8..24] == LOCAL6 && own(other) == there && small == [0; 16]);
    talk(client, other);
    talk(other, client);
    fails!(setsockopt(client, LEVEL, ONLY, &0, 4), 10022); // Zu spät
    fails!(setsockopt(four, LEVEL, ONLY, &0, 4), 10042);
    for s in [server, client, four, other] {
        works!(closesocket(s));
    }
    // Beides an einem Anschluss: Wer über IPv4 kommt, steht als ::ffff:a.b.c.d da.
    let (server, there) = listener([0; 16], true);
    let (four, six, both) = (works!(socket(2, 1, 6)), open(false), open(true));
    works!(connect(four, &address(LOCAL, port(&there)), 16));
    let (first, from) = taken(server);
    assert!(from[8..24] == mapped(LOCAL) && own(first)[8..24] == mapped(LOCAL));
    works!(connect(six, place(LOCAL6, port(&there)).as_ptr().cast(), 28));
    let (second, from) = taken(server);
    assert!(from == own(six));
    works!(connect(both, place(mapped(LOCAL), port(&there)).as_ptr().cast(), 28));
    let (third, _) = taken(server);
    for (a, b) in [(four, first), (six, second), (both, third)] {
        talk(a, b);
        talk(b, a);
        works!(closesocket(a));
        works!(closesocket(b));
    }
    works!(closesocket(server));
}
unsafe fn datagrams() {
    let [a, b, four] = [works!(socket(FAMILY, 2, 17)), works!(socket(FAMILY, 2, 17)), works!(socket(2, 2, 17))];
    works!(setsockopt(b, LEVEL, ONLY, &0, 4));
    works!(bind(a, place(LOCAL6, 0).as_ptr().cast(), 28));
    works!(bind(b, place([0; 16], 0).as_ptr().cast(), 28));
    works!(bind(four, &address(LOCAL, 0), 16));
    let (there, mut buffer, mut from) = (own(b), [0u8; 8], [0u8; 28]);
    works!(sendto(a, c"sechs".as_ptr().cast(), 5, 0, place(LOCAL6, port(&there)).as_ptr().cast(), 28));
    fails!(recvfrom(b, buffer.as_mut_ptr(), 8, 0, from.as_mut_ptr().cast(), &mut 16), 10014);
    assert!(recvfrom(b, buffer.as_mut_ptr(), 8, 0, from.as_mut_ptr().cast(), &mut 28) == 5 && from == own(a));
    works!(sendto(four, c"vier".as_ptr().cast(), 4, 0, &address(LOCAL, port(&there)), 16));
    assert!(recvfrom(b, buffer.as_mut_ptr(), 8, 0, from.as_mut_ptr().cast(), &mut 28) == 4 && from[8..24] == mapped(LOCAL));
    works!(sendto(b, c"zu".as_ptr().cast(), 2, 0, from.as_ptr().cast(), 28));
    assert!(recv(four, buffer.as_mut_ptr(), 8, 0) == 2);
    let (mut largest, mut length) = (0, 4);
    works!(getsockopt(a, 0xffff, 0x2003, &mut largest, &mut length));
    assert!(largest == 1452);
    for s in [a, b, four] {
        works!(closesocket(s));
    }
}
/// Dieselben Aufträge im Hintergrund, der Kernel schreibt die längeren Adressen selbst.
unsafe fn requests() {
    type Connect = unsafe extern "system" fn(nt::Word, *const u8, i32, *const u8, u32, *mut u32, *mut Overlapped) -> i32;
    let id = 0xb907_a225_f3dd_6046_8ee9_76e5_8c74_063eu128.to_be_bytes();
    let (server, there) = listener(LOCAL6, false);
    let (client, target) = (open(false), open(false));
    let mut function = 0;
    works!(WSAIoctl(client, 0xc800_0006, id.as_ptr(), 16, &mut function, size_of::<nt::Word>() as u32, &mut 0, 0, 0));
    let begin = core::mem::transmute::<usize, Connect>(function as usize);
    let (mut buffer, mut taking, mut calling) = ([0xa5u8; 10 + 2 * 44 + 8], ORDER, ORDER);
    for (room, wanted) in [(43, 10022), (44, RUNNING)] {
        assert!(AcceptEx(server, target, buffer.as_mut_ptr(), 10, room, room, &mut 0, &raw mut taking as u64) == 0 && WSAGetLastError() == wanted);
    }
    works!(bind(client, place([0; 16], 0).as_ptr().cast(), 28));
    let done = begin(client as nt::Word, there.as_ptr(), 28, c"hallo".as_ptr().cast(), 5, null_mut(), &mut calling);
    assert!((done == 1 || WSAGetLastError() == RUNNING) && result(client, &calling, 1) == Ok(5));
    assert!(result(server, &taking, 1) == Ok(5) && &buffer[..5] == b"hallo");
    assert!(buffer[10..38] == there && buffer[54..82] == own_after(client) && buffer[98..] == [0xa5; 8]);
    for s in [server, client, target] {
        works!(closesocket(s));
    }
}
/// Nach `ConnectEx` gilt der Name erst, wenn das Programm es sagt.
unsafe fn own_after(s: u64) -> Place {
    works!(setsockopt(s, 0xffff, 0x7010, null(), 0));
    own(s)
}

/// Alle Adressen in der Reihenfolge, in der ein Programm sie versucht
unsafe fn look_up(name: &str, family: i32, flags: i32) -> Result<Vec<Vec<u8>>, u32> {
    let name: Vec<u8> = name.bytes().chain([0]).collect();
    let hints = Info { head: [flags, family, 1, 6], length: 0, name: null(), address: null(), next: null_mut() };
    let mut list = null_mut();
    match getaddrinfo(name.as_ptr(), c"7".as_ptr().cast(), &hints, &mut list) {
        0 => {}
        error => return Err(error),
    }
    let (mut all, mut at) = (Vec::new(), list);
    while let Some(info) = at.as_ref() {
        let bytes = core::slice::from_raw_parts(info.address.cast::<u8>(), info.length);
        assert!(info.length == if info.head[1] == FAMILY { 28 } else { 16 } && i32::from(bytes[0]) == info.head[1] && bytes[2..4] == [0, 7]);
        all.push(bytes.to_vec());
        at = info.next;
    }
    freeaddrinfo(list);
    Ok(all)
}
fn six(ip: [u8; 16]) -> Vec<u8> {
    place(ip, 7).to_vec()
}
fn four(ip: [u8; 4]) -> Vec<u8> {
    address(ip, 7).to_vec()
}
unsafe fn names() {
    assert!(look_up("localhost", 0, 0) == Ok(vec![six(LOCAL6), four(LOCAL)]));
    assert!(look_up("localhost", FAMILY, 0) == Ok(vec![six(LOCAL6)]) && look_up("localhost", 2, 0) == Ok(vec![four(LOCAL)]));
    assert!(look_up("2001:db8:2::200", 0, 4) == Ok(vec![six(SERVER)]) && look_up("2001:db8:2::200", 2, 4) == Err(11001));
    assert!(look_up("192.0.2.7", FAMILY, 0) == Err(11001) && look_up("192.0.2.7", FAMILY, 0x800) == Ok(vec![six(mapped([192, 0, 2, 7]))]));
    assert!(look_up("2001:db8:::1", 0, 4) == Err(11001) && look_up("", 7, 0) == Err(10047));

    let (mut ip, mut text) = ([0u8; 16], [0u8; 46]);
    assert!(inet_pton(FAMILY, c"2001:DB8:2::200".as_ptr().cast(), ip.as_mut_ptr().cast()) == 1 && ip == SERVER);
    for bad in [c"2001:db8", c"1::2::3", c"[::1]", c"::1 ", c"::1%2", c"", c"192.0.2.1"] {
        assert!(inet_pton(FAMILY, bad.as_ptr().cast(), ip.as_mut_ptr().cast()) == 0 && ip == SERVER);
    }
    for (ip, wanted) in [(SERVER, &b"2001:db8:2::200"[..]), (LOCAL6, b"::1"), ([0; 16], b"::"), (mapped([192, 0, 2, 7]), b"::ffff:192.0.2.7")] {
        assert!(!inet_ntop(FAMILY, ip.as_ptr().cast(), text.as_mut_ptr(), 46).is_null() && base::text::slice(text.as_ptr()) == wanted);
    }
    assert!(inet_ntop(FAMILY, SERVER.as_ptr().cast(), text.as_mut_ptr(), 15).is_null());

    let mut there = [0u8; 28];
    let mut read = |text: &core::ffi::CStr, mut length| WSAStringToAddressA(text.as_ptr().cast(), FAMILY, 0, there.as_mut_ptr().cast(), &mut length);
    assert!(read(c"[2001:db8:2::200]:80", 28) == 0 && read(c"[::1", 28) == -1 && read(c"[::1]80", 28) == -1 && read(c"[::1]:99999", 28) == -1);
    assert!(read(c"fe80::1%9", 28) == -1 && read(c"::1", 16) == -1 && WSAGetLastError() == 10014);
    assert!(there == place(SERVER, 80));
    let mut length = 28;
    works!(WSAStringToAddressA(c"fe80::1%2".as_ptr().cast(), FAMILY, 0, there.as_mut_ptr().cast(), &mut length));
    assert!(there[24] == 2 && there[8..10] == [0xfe, 0x80]);
    let (mut host, mut port) = ([0u8; 64], [0u8; 32]);
    assert!(getnameinfo(there.as_ptr().cast(), 28, host.as_mut_ptr(), 64, port.as_mut_ptr(), 32, 2) == 0 && base::text::slice(host.as_ptr()) == b"fe80::1%2");
    assert!(getnameinfo(place(SERVER, 22).as_ptr().cast(), 28, host.as_mut_ptr(), 64, port.as_mut_ptr(), 32, 0) == 0);
    assert!(base::text::slice(host.as_ptr()) == b"2001:db8:2::200" && base::text::slice(port.as_ptr()) == b"ssh");
}
pub unsafe fn run() {
    streams();
    datagrams();
    requests();
    names();
    say!("IPv6: OK");
}

pub unsafe fn denied() {
    let s = open(false);
    fails!(connect(s, place(SERVER, 7).as_ptr().cast(), 28), 10013);
    works!(closesocket(s));
}
/// Der Stand, den auch ein falscher Router nicht ändern darf
pub fn check(info: &nt::net::NetworkInfo) {
    let gateway = [0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
    let mut names = [0; 16];
    names[..8].copy_from_slice(&NET);
    names[15] = 1;
    assert!(info.link[..8] == [0xfe, 0x80, 0, 0, 0, 0, 0, 0] && info.link[8..] != [0; 8] && info.gateway6 == gateway && info.names6 == [names, [0; 16]]);
    assert!(info.addresses[0][..8] == NET && info.addresses[0][8..] != info.link[8..] && info.addresses[1..] == [[0; 16]; 3]);
}
pub unsafe fn outside() {
    // `sechs.test` kennt nur der Nameserver über IPv6, `example.com` hat keine solche Adresse.
    let begun = GetTickCount64();
    for (name, family, flags, wanted) in [("server.test", 0, 0, Ok(vec![six(SERVER), four([192, 0, 2, 200])])), ("sechs.test", 0, 0, Ok(vec![six(SERVER)])),
        ("example.com", FAMILY, 0, Err(11004)), ("example.com", FAMILY, 0x800, Ok(vec![six(mapped([192, 0, 2, 200]))]))] {
        let found = look_up(name, family, flags);
        assert!(found == wanted, "{name}: {found:?} nach {} ms", GetTickCount64() - begun);
    }
    let refused = open(false);
    fails!(connect(refused, place(SERVER, 9).as_ptr().cast(), 28), 10061);
    works!(closesocket(refused));
    let all: Vec<u8> = (0..60_000).map(pattern).collect();
    for (s, there, count) in [(open(false), SERVER, all.len()), (open(true), mapped([192, 0, 2, 200]), 100)] {
        works!(connect(s, place(there, 7).as_ptr().cast(), 28));
        LEFT.fetch_add(1, SeqCst);
        let thread = CreateThread(0, 0, echo_reader, s, 0, null_mut());
        assert!(send(s, all.as_ptr(), count as i32, 0) == count as i32);
        works!(shutdown(s, 1));
        let mut read = 0;
        assert!(WaitForSingleObject(thread, 30_000) == 0 && GetExitCodeThread(thread, &mut read) != 0 && read as usize == count);
        works!(closesocket(s));
    }
}
/// Wartet auf denselben Ports wie die für IPv4.
/// Nur ein Server, Port 4000
pub unsafe fn server() -> u64 {
    let server = open(false);
    works!(bind(server, place([0; 16], 4000).as_ptr().cast(), 28));
    works!(listen(server, 9));
    server
}
pub unsafe fn waiting() -> [u64; 2] {
    let (server, packets) = (open(false), works!(socket(FAMILY, 2, 17)));
    works!(bind(server, place([0; 16], 4000).as_ptr().cast(), 28));
    works!(listen(server, 9));
    works!(bind(packets, place([0; 16], 4001).as_ptr().cast(), 28));
    [server, packets]
}
