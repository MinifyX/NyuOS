// SPDX-License-Identifier: GPL-2.0-or-later
//! `iphlpapi`: Karten, Adressen und Wege, ohne Karte und am kleinen Netz aus `gegennetz.py`
use crate::say;
use alloc::{format, vec, vec::Vec};
use base::text::slice;
use core::{net::IpAddr, ptr::{null, null_mut}};

#[bridge::import]
#[link(name = "iphlpapi", kind = "raw-dylib")]
extern "system" {
    fn GetAdaptersAddresses(family: u32, flags: u32, reserved: u64, target: *mut u8, size: *mut u32) -> u32;
    fn GetAdaptersInfo(target: *mut u8, size: *mut u32) -> u32;
    fn GetPerAdapterInfo(index: u32, target: *mut u8, size: *mut u32) -> u32;
    fn GetNetworkParams(target: *mut u8, size: *mut u32) -> u32;
    fn GetNumberOfInterfaces(target: *mut u32) -> u32;
    fn GetIpAddrTable(target: *mut u8, size: *mut u32, sorted: i32) -> u32;
    fn GetIpForwardTable(target: *mut u8, size: *mut u32, sorted: i32) -> u32;
    fn GetIfTable(target: *mut u8, size: *mut u32, sorted: i32) -> u32;
    fn GetIfTable2(target: *mut *mut u8) -> u32;
    fn FreeMibTable(memory: *mut u8);
    fn GetIfEntry(target: *mut u8) -> u32;
    fn GetIfEntry2(target: *mut u8) -> u32;
    fn GetBestInterface(to: u32, target: *mut u32) -> u32;
    fn GetBestInterfaceEx(to: *const [u8; 16], target: *mut u32) -> u32;
    fn GetBestRoute(to: u32, from: u32, target: *mut [u32; 14]) -> u32;
    fn GetBestRoute2(luid: *const nt::Full, index: u32, from: *const u8, to: *const [u8; 16], sort: u32, target: *mut u8, source: *mut [u8; 28]) -> u32;
    fn ConvertInterfaceIndexToLuid(index: u32, target: *mut nt::Full) -> u32;
    fn ConvertInterfaceLuidToIndex(luid: *const nt::Full, target: *mut u32) -> u32;
    fn ConvertInterfaceLuidToGuid(luid: *const nt::Full, target: *mut [u8; 16]) -> u32;
    fn ConvertInterfaceGuidToLuid(guid: *const [u8; 16], target: *mut nt::Full) -> u32;
    fn ConvertInterfaceLuidToNameW(luid: *const nt::Full, target: *mut u16, room: usize) -> u32;
    fn ConvertInterfaceNameToLuidW(name: *const u16, target: *mut nt::Full) -> u32;
    fn ConvertLengthToIpv4Mask(length: u32, target: *mut u32) -> u32;
    fn ConvertIpv4MaskToLength(mask: u32, target: *mut u8) -> u32;
    fn if_nametoindex(name: *const u8) -> u32;
    fn if_indextoname(index: u32, target: *mut u8) -> *const u8;
    fn GetExtendedTcpTable(target: *mut u8, size: *mut u32, sorted: i32, family: u32, class: u32, reserved: u32) -> u32;
    fn IcmpCreateFile() -> u64;
}
#[bridge::import]
#[link(name = "sensapi", kind = "raw-dylib")]
extern "system" {
    fn IsNetworkAlive(kind: *mut u32) -> i32;
}

const GUARD: u8 = 0xa5;
/// Fragt erst nach der Größe. Ein Byte zu wenig darf nichts verändern, und dahinter schreibt niemand.
/// So heißt der PC in den Angaben zum Netz.
pub unsafe fn host() -> alloc::string::String {
    let bytes = fetch(111, |target, size| GetNetworkParams(target, size));
    alloc::string::String::from_utf8_lossy(slice(&bytes[0])).into()
}
unsafe fn fetch(small: u32, call: impl Fn(*mut u8, *mut u32) -> u32) -> Vec<u8> {
    let mut size = 0;
    assert!(call(null_mut(), null_mut()) == 87);
    assert!(call(null_mut(), &mut size) == small && size > 0);
    let mut buffer = vec![GUARD; size as usize + 64];
    let mut less = size - 1;
    assert!(call(buffer.as_mut_ptr(), &mut less) == small && less == size && buffer.iter().all(|&byte| byte == GUARD));
    assert!(call(buffer.as_mut_ptr(), &mut size) == 0 && size == less);
    assert!(buffer.split_off(size as usize).iter().all(|&byte| byte == GUARD), "Hinter das Ende geschrieben");
    buffer
}
fn number(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}
fn ip(bytes: &[u8], at: usize) -> [u8; 4] {
    bytes[at..at + 4].try_into().unwrap()
}
unsafe fn pointer(at: *const u8) -> *const u8 {
    at.cast::<*const u8>().read_unaligned()
}
/// Die Adressen einer verketteten Liste, deren Zeiger bei `at` steht
unsafe fn listed(at: *const u8, inside: &[u8]) -> Vec<IpAddr> {
    let (mut all, mut next) = (Vec::new(), pointer(at));
    while !next.is_null() {
        let address = pointer(next.add(16));
        assert!(inside.as_ptr_range().contains(&next) && inside.as_ptr_range().contains(&address), "Zeiger nach außen");
        all.push(match (address.cast::<u16>().read_unaligned(), next.add(24).cast::<u32>().read_unaligned()) {
            (2, 16) => address.add(4).cast::<[u8; 4]>().read().into(),
            (23, 28) => address.add(8).cast::<[u8; 16]>().read().into(),
            other => panic!("Adresse {other:?}"),
        });
        next = pointer(next.add(8));
    }
    all
}
fn place(ip: [u8; 4]) -> [u8; 16] {
    let mut address = [0; 16];
    address[0] = 2;
    address[4..8].copy_from_slice(&ip);
    address
}

fn place6(ip: IpAddr) -> [u8; 28] {
    let IpAddr::V6(ip) = ip else { panic!() };
    let mut address = [0; 28];
    address[0] = 23;
    address[8..24].copy_from_slice(&ip.octets());
    address
}

const HERE: [u8; 4] = [127, 0, 0, 1];
const OWN: [u8; 4] = [192, 0, 2, 50];
const ROUTER: [u8; 4] = [192, 0, 2, 1];
/// Der eigene Nameserver neben dem Router, siehe `gegennetz.py`
const OWN_NAMES: [u8; 4] = [10, 0, 0, 53];
const NEAR: [u8; 4] = [192, 0, 2, 9];
const FAR: [u8; 4] = [192, 0, 2, 200];

/// Dieselbe Karte, später noch einmal gefragt: Nur die Zähler für empfangene und gesendete Bytes dürfen weiter sein, denn Pakete kommen
/// jederzeit an.
fn later(before: &[u8], after: &[u8], counters: [usize; 2], size: usize) {
    let mut wanted = before.to_vec();
    for at in counters {
        let value = |bytes: &[u8]| bytes[at..at + size].iter().rev().fold(0u64, |all, &byte| all << 8 | u64::from(byte));
        assert!(value(after) >= value(before), "Zähler bei {at}: erst {}, dann {}", value(before), value(after));
        wanted[at..at + size].copy_from_slice(&after[at..at + size]);
    }
    assert!(wanted == after);
}

/// `card`: Es gibt eine Karte, und sie hat ihre Adresse schon.
pub unsafe fn run(card: bool) {
    let count = 1 + usize::from(card);
    let mut info = nt::net::NetworkInfo::default();
    client::ntdll::NyuQueryNetwork(&mut info);
    let [link, own6, gateway6, names6] = [info.link, info.addresses[0], info.gateway6, info.names6[0]].map(IpAddr::from);
    let net = |ip: IpAddr| match ip {
        IpAddr::V6(ip) => IpAddr::from((ip.to_bits() >> 64 << 64).to_be_bytes()),
        ip => ip,
    };
    let four = |all: &[[u8; 4]]| all.iter().map(|&ip| IpAddr::from(ip)).collect::<Vec<_>>();
    let local6 = IpAddr::from(1u128.to_be_bytes());
    let bytes = fetch(111, |target, size| GetAdaptersAddresses(0, 0x90, 0, target, size));
    let (mut at, mut seen) = (bytes.as_ptr(), 0);
    while !at.is_null() {
        seen += 1;
        assert!(at.cast::<[u32; 2]>().read_unaligned() == [448, seen]);
        let is_card = seen == 2;
        assert!(listed(at.add(24), &bytes) == if is_card { vec![OWN.into(), link, own6] } else { vec![HERE.into(), local6] });
        assert!(*pointer(at.add(24)).add(56) == if is_card { 25 } else { 8 });
        assert!(listed(at.add(48), &bytes) == if is_card { vec![ROUTER.into(), OWN_NAMES.into(), names6] } else { vec![] });
        assert!(listed(at.add(208), &bytes) == if is_card { vec![ROUTER.into(), gateway6] } else { vec![] });
        let prefixes = listed(at.add(176), &bytes);
        let more = if is_card { vec![net(link), link, net(own6), own6] } else { vec![local6] };
        assert!(prefixes == [four(&if is_card { [[192, 0, 2, 0], OWN, [192, 0, 2, 127]] } else { [[127, 0, 0, 0], HERE, [127, 255, 255, 255]] }), more].concat());
        assert!(at.add(88).cast::<u32>().read_unaligned() == if is_card { 6 } else { 0 });
        assert!(at.add(100).cast::<[u32; 2]>().read_unaligned() == [if is_card { 6 } else { 24 }, 1]);
        assert!(slice(pointer(at.add(16))).len() == 38 && *slice(pointer(at.add(72)).cast::<u16>()).first().unwrap() > 64);
        at = pointer(at.add(8));
    }
    assert!(seen as usize == count);
    // Ohne Extras keine Extras, und was es nicht gibt, ist auch kein Erfolg.
    let bytes = fetch(111, |target, size| GetAdaptersAddresses(2, 0x2f, 0, target, size));
    for at in [24, 48, 72, 176, 208] {
        assert!(pointer(bytes.as_ptr().add(at)).is_null());
    }
    let bytes = fetch(111, |target, size| GetAdaptersAddresses(23, 0x90, 0, target, size));
    let first = bytes.as_ptr();
    assert!(listed(first.add(24), &bytes) == [local6] && first.add(108).cast::<u32>().read_unaligned() == 1);
    if card {
        let second = pointer(first.add(8));
        assert!(listed(second.add(24), &bytes) == [link, own6] && listed(second.add(208), &bytes) == [gateway6] && second.add(108).cast::<u32>().read_unaligned() == 2);
    }
    assert!(GetAdaptersAddresses(7, 0, 0, null_mut(), &mut 0) == 87);

    if card {
        let bytes = fetch(111, |target, size| GetAdaptersInfo(target, size));
        assert!(bytes.len() == 704 && number(&bytes, 416) == 2 && number(&bytes, 404) == 6);
        assert!(slice(&bytes[448]) == b"192.0.2.50" && slice(&bytes[464]) == b"255.255.255.128" && slice(&bytes[496]) == b"192.0.2.1");
    } else {
        assert!(GetAdaptersInfo(null_mut(), &mut 0) == 232);
    }
    let bytes = fetch(111, |target, size| GetPerAdapterInfo(count as u32, target, size));
    assert!(slice(&bytes[24]) == if card { &b"192.0.2.1"[..] } else { b"0.0.0.0" });
    assert!(GetPerAdapterInfo(9, null_mut(), &mut 0) == 87);
    let bytes = fetch(111, |target, size| GetNetworkParams(target, size));
    assert!(slice(&bytes[0]) == b"nyuos" && slice(&bytes[280]) == if card { &b"192.0.2.1"[..] } else { b"0.0.0.0" });
    let mut number_of = 0;
    assert!(GetNumberOfInterfaces(&mut number_of) == 0 && number_of as usize == count && GetNumberOfInterfaces(null_mut()) == 87);

    let bytes = fetch(122, |target, size| GetIpAddrTable(target, size, 1));
    assert!(bytes.len() == 4 + 24 * count && number(&bytes, 0) as usize == count && ip(&bytes, 4) == HERE && number(&bytes, 8) == 1);
    if card {
        assert!(ip(&bytes, 28) == OWN && number(&bytes, 32) == 2 && ip(&bytes, 36) == [255, 255, 255, 128]);
    }
    let bytes = fetch(122, |target, size| GetIpForwardTable(target, size, 1));
    let routes: Vec<_> = bytes[4..].chunks(56).map(|row| (ip(row, 0), ip(row, 4), ip(row, 12), number(row, 16))).collect();
    let (local, all) = (([127, 0, 0, 0], [255, 0, 0, 0], HERE, 1), [255; 4]);
    assert!(routes == if card { vec![([0; 4], [0; 4], ROUTER, 2), local, ([192, 0, 2, 0], [255, 255, 255, 128], OWN, 2), (OWN, all, OWN, 1)] }
        else { vec![local] });

    // Eine Zeile je Karte, alt und neu
    let bytes = fetch(122, |target, size| GetIfTable(target, size, 0));
    assert!(bytes.len() == 4 + 860 * count && number(&bytes, 4 + 512) == 1);
    let mut old = vec![GUARD; 860 + 8];
    old[512..516].copy_from_slice(&1u32.to_le_bytes());
    assert!(GetIfEntry(old.as_mut_ptr()) == 0 && old[860..] == [GUARD; 8]);
    later(&bytes[4..864], &old[..860], [552, 576], 4);
    old[512] = 9;
    assert!(GetIfEntry(old.as_mut_ptr()) == 87 && GetIfEntry(null_mut()) == 87);
    let mut table = null_mut();
    assert!(GetIfTable2(&mut table) == 0 && table.cast::<u32>().read() as usize == count && GetIfTable2(null_mut()) == 87);
    let mut new = vec![0; 1352 + 8];
    assert!(GetIfEntry2(new.as_mut_ptr()) == 87);
    new[8] = count as u8;
    assert!(GetIfEntry2(new.as_mut_ptr()) == 0);
    assert!(new[1352..] == [0; 8]);
    later(core::slice::from_raw_parts(table.add(8 + 1352 * (count - 1)), 1352), &new[..1352], [1208, 1280], 8);
    FreeMibTable(table);
    FreeMibTable(null_mut());

    // Wege
    let mut at = 7;
    assert!(GetBestInterface(u32::from_ne_bytes([127, 9, 9, 9]), &mut at) == 0 && at == 1);
    assert!(GetBestInterfaceEx(&place(FAR), &mut at) == if card { 0 } else { 1231 } && at == count as u32);
    assert!(GetBestInterfaceEx(null(), &mut at) == 87 && GetBestInterfaceEx(&[23; 16], &mut at) == 50 && GetBestInterface(1, null_mut()) == 87);
    let (mut row, mut full, mut source) = ([0; 14], [GUARD; 112], [GUARD; 28]);
    for (to, next) in [(FAR, ROUTER), (NEAR, OWN), (OWN, OWN)] {
        let result = GetBestRoute(u32::from_ne_bytes(to), 0, &mut row);
        assert!(result == if card { 0 } else { 1231 } && (!card || row[3].to_ne_bytes() == next));
        let result = GetBestRoute2(null(), 0, null(), &place(to), 0, full.as_mut_ptr(), &mut source);
        assert!(result == if card { 0 } else { 1231 } && (!card || ip(&source, 4) == OWN) && full[104..] == [GUARD; 8]);
        if card {
            assert!(number(&full, 8) == if to == OWN { 1 } else { 2 } && full[40] == if to == FAR { 0 } else if to == NEAR { 25 } else { 32 });
        }
    }
    assert!(GetBestRoute2(null(), 2, null(), &place(HERE), 0, full.as_mut_ptr(), &mut source) == 1231);

    // Dasselbe über IPv6: weit weg, im selben Netz, wir selbst
    let far6 = IpAddr::from(((0x2001_0db8_0002u128 << 80) | 7).to_be_bytes());
    let near6 = IpAddr::from([&info.addresses[0][..8], &[0, 0, 0, 0, 0, 0, 0, 9]].concat().try_into().map(|ip: [u8; 16]| ip).unwrap());
    for (to, next, wanted) in [(far6, gateway6, 2), (near6, near6, 2), (own6, own6, 1)].into_iter().filter(|_| card) {
        let to = place6(to);
        assert!(GetBestInterfaceEx(to.as_ptr().cast(), &mut at) == 0 && at == wanted);
        assert!(GetBestRoute2(null(), 0, null(), to.as_ptr().cast(), 0, full.as_mut_ptr(), &mut source) == 0 && source[..24] == place6(own6)[..24]);
        assert!(number(&full, 8) == wanted && full[40] == if next == gateway6 { 0 } else { 128 - 64 * (wanted - 1) as u8 });
        assert!(full[52..68] == if next == gateway6 { place6(gateway6)[8..24].to_vec() } else { vec![0; 16] });
    }
    assert!(GetBestInterfaceEx(place6(local6).as_ptr().cast(), &mut at) == 0 && at == 1);
    if !card {
        assert!(GetBestInterfaceEx(place6(far6).as_ptr().cast(), &mut at) == 1231);
    }

    // Nummern und Namen, hin und zurück
    for index in 1..=count as u32 {
        let (mut luid, mut back, mut guid, mut name, mut text) = (0, 0, [0; 16], [0u16; 32], [0u8; 256]);
        assert!(ConvertInterfaceIndexToLuid(index, &mut luid) == 0 && ConvertInterfaceLuidToIndex(&luid, &mut back) == 0 && back == index);
        assert!(ConvertInterfaceLuidToGuid(&luid, &mut guid) == 0);
        let mut again = 0;
        assert!(ConvertInterfaceGuidToLuid(&guid, &mut again) == 0 && again == luid);
        assert!(ConvertInterfaceLuidToNameW(&luid, name.as_mut_ptr(), 10) == 8 && name == [0; 32]);
        assert!(ConvertInterfaceLuidToNameW(&luid, name.as_mut_ptr(), 11) == 0);
        assert!(ConvertInterfaceNameToLuidW(name.as_ptr(), &mut again) == 0 && again == luid);
        assert!(!if_indextoname(index, text.as_mut_ptr()).is_null() && if_nametoindex(text.as_ptr()) == index);
        assert!(slice(text.as_ptr()) == format!("{}_0", if index == 1 { "loopback" } else { "ethernet" }).as_bytes());
    }
    let (mut luid, mut mask, mut length) = (0, 0, 0);
    assert!(ConvertInterfaceIndexToLuid(9, &mut luid) == 87 && ConvertInterfaceLuidToIndex(null(), &mut at) == 87);
    assert!(if_nametoindex(c"gibtsnicht_0".as_ptr().cast()) == 0 && if_nametoindex(null()) == 0 && if_indextoname(9, null_mut()).is_null()
        && if_indextoname(1, null_mut()).is_null());
    for (bits, wanted) in [(0, [0; 4]), (25, [255, 255, 255, 128]), (32, [255; 4])] {
        assert!(ConvertLengthToIpv4Mask(bits, &mut mask) == 0 && mask.to_ne_bytes() == wanted);
        assert!(ConvertIpv4MaskToLength(mask, &mut length) == 0 && u32::from(length) == bits);
    }
    assert!(ConvertLengthToIpv4Mask(33, &mut mask) == 87 && ConvertIpv4MaskToLength(u32::from_ne_bytes([255, 0, 255, 0]), &mut length) == 87);

    // `ping` fehlt noch.
    assert!(GetExtendedTcpTable(null_mut(), &mut 0, 0, 2, 5, 0) == 122 && IcmpCreateFile() == u64::MAX);
    let mut kind = 9;
    assert!(IsNetworkAlive(&mut kind) == card.into() && kind == card.into());
    say!("Netzwerkkarten: OK");
}
