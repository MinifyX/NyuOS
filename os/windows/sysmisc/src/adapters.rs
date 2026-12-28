// SPDX-License-Identifier: GPL-2.0-or-later
//! `iphlpapi`: welche Netzwerkkarten es gibt, ihre Adressen, der Weg ins Netz und die Nameserver. Alles stammt aus
//! `NyuQueryNetwork`. Was der Kernel nicht verrät, steht hier auch nicht: Gezählt werden nur die Bytes, die Geschwindigkeit gilt
//! als unbekannt. `ping` und Änderungen an der Karte gibt es nicht.
//!
//! Die Funktionen liefern ihren Fehler als Ergebnis, nicht über `GetLastError`.
use alloc::{format, string::String, vec, vec::Vec};
use base::text;
use client::{ntdll::{NtQuerySystemInformation, NyuQueryNetwork}, set_last_error};
use core::ptr::null_mut;
use nt::{net::NetworkInfo, system::{DeviceUsage, SYSTEM_DEVICES}, Status};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetProcessHeap() -> u64;
    fn HeapAlloc(heap: u64, flags: u32, size: usize) -> *mut u8;
    fn HeapFree(heap: u64, flags: u32, memory: *mut u8) -> i32;
}

const OK: u32 = 0;
const FILE_NOT_FOUND: u32 = 2;
const NOT_ENOUGH_MEMORY: u32 = 8;
const NOT_SUPPORTED: u32 = 50;
const INVALID_PARAMETER: u32 = 87;
const BUFFER_OVERFLOW: u32 = 111;
const INSUFFICIENT_BUFFER: u32 = 122;
const NO_DATA: u32 = 232;
const UNREACHABLE: u32 = 1231;

const INTERNET: u32 = 2;
const INTERNET6: u32 = 23;
const LOCAL: u32 = 0x7f00_0001;
const LOCAL6: u128 = 1;
/// IPv4 als `::ffff:a.b.c.d`, so schreibt sie auch der Kernel.
const V4: u128 = 0xffff << 32;
const LOOPBACK: u32 = 1;
const CARD: u32 = 2;
const MTU: u32 = 1500;
/// So nennt sich der Rechner auch bei `gethostname`.
const HOST: &[u8] = b"nyuos";

struct Adapter {
    index: u32,
    /// IF_TYPE_ETHERNET_CSMACD oder IF_TYPE_SOFTWARE_LOOPBACK
    kind: u32,
    alias: &'static str,
    description: &'static str,
    name: &'static str,
    mac: Vec<u8>,
    /// 0, solange es keine gibt
    ip: u32,
    mask: u32,
    /// Adressen für IPv6, zuerst die nur für das eigene Netz
    six: Vec<u128>,
}
impl Adapter {
    fn luid(&self) -> u64 {
        u64::from(self.kind) << 48
    }
    /// Bleibt bei derselben Karte immer gleich.
    fn guid(&self) -> [u8; 16] {
        let mut guid = *b"\x4f\x75\x79\x4e\0\x53\0\0\0\0\0\0\0\0\0\x01";
        guid[10..10 + self.mac.len()].copy_from_slice(&self.mac);
        guid
    }
    fn guid_text(&self) -> String {
        let end: String = self.guid()[10..].iter().map(|byte| format!("{byte:02X}")).collect();
        format!("{{4E79754F-5300-0000-0000-{end}}}")
    }
    /// IfOperStatusUp oder IfOperStatusDown: Ohne Adresse kommt nichts durch.
    fn state(&self) -> u32 {
        if self.is_up() { 1 } else { 2 }
    }
    fn is_up(&self) -> bool {
        self.ip != 0 || self.six.iter().any(|&ip| !is_link(ip))
    }
    fn prefix(&self) -> u32 {
        self.mask.count_ones()
    }
}
fn network() -> Result<NetworkInfo, u32> {
    let mut info = NetworkInfo::default();
    let status = unsafe { NyuQueryNetwork(&mut info) };
    if status == Status::SUCCESS { Ok(info) } else { Err(1222) } // ERROR_NO_NETWORK
}
fn adapters(info: &NetworkInfo) -> Vec<Adapter> {
    let mut all = vec![Adapter { index: LOOPBACK, kind: 24, alias: "Loopback", description: "Dieser Rechner", name: "loopback_0",
        mac: Vec::new(), ip: LOCAL, mask: 0xff00_0000, six: vec![LOCAL6] }];
    if info.card != 0 {
        all.push(Adapter { index: CARD, kind: 6, alias: "Ethernet", description: "Netzwerkkarte", name: "ethernet_0",
            mac: info.mac[..6].to_vec(), ip: info.ip, mask: info.mask,
            six: core::iter::once(info.link).chain(info.addresses).map(u128::from_be_bytes).filter(|&ip| ip != 0).collect() });
    }
    all
}
fn find(wanted: impl Fn(&Adapter) -> bool) -> Result<Adapter, u32> {
    adapters(&network()?).into_iter().find(wanted).ok_or(INVALID_PARAMETER)
}
fn v4(ip: u32) -> u128 {
    V4 | u128::from(ip)
}
fn as_v4(ip: u128) -> Option<u32> {
    (ip >> 32 == V4 >> 32).then_some(ip as u32)
}
fn is_link(ip: u128) -> bool {
    ip >> 118 == 0xfe80 >> 6
}
/// Nur für Netze ohne Internet
fn is_private(ip: u128) -> bool {
    ip >> 121 == 0xfc >> 1
}
/// Beide Arten
fn way_any(info: &NetworkInfo, to: u128) -> Result<(u32, u128, u128), u32> {
    if let Some(to) = as_v4(to) {
        return way(info, to).map(|(index, own, next)| (index, v4(own), v4(next)));
    }
    let own: Vec<u128> = info.addresses.map(u128::from_be_bytes).into_iter().filter(|&ip| ip != 0).collect();
    let (link, gateway) = (u128::from_be_bytes(info.link), u128::from_be_bytes(info.gateway6));
    if to == LOCAL6 || to != 0 && (to == link || own.contains(&to)) {
        return Ok((LOOPBACK, to, to));
    }
    if to >> 112 == 0 || to >> 120 == 0xff {
        return Err(UNREACHABLE);
    }
    if is_link(to) {
        return if link != 0 { Ok((CARD, link, to)) } else { Err(UNREACHABLE) };
    }
    if let Some(&own) = own.iter().find(|&own| own >> 64 == to >> 64) {
        return Ok((CARD, own, to));
    }
    let own = own.into_iter().filter(|&own| is_private(to) || !is_private(own)).max_by_key(|&own| is_private(own) == is_private(to));
    own.filter(|_| gateway != 0).map(|own| (CARD, own, gateway)).ok_or(UNREACHABLE)
}
/// Eigener Weg zu diesem Ziel: Karte, Absender und nächster Halt. So entscheidet auch der Kernel.
fn way(info: &NetworkInfo, to: u32) -> Result<(u32, u32, u32), u32> {
    if to >> 24 == 127 {
        return Ok((LOOPBACK, LOCAL, LOCAL));
    }
    if info.ip != 0 && to == info.ip {
        return Ok((LOOPBACK, to, to));
    }
    match to & info.mask == info.ip & info.mask {
        _ if info.ip == 0 => Err(UNREACHABLE),
        true => Ok((CARD, info.ip, to)),
        false if info.gateway != 0 => Ok((CARD, info.ip, info.gateway)),
        false => Err(UNREACHABLE),
    }
}
pub fn answer(result: Result<(), u32>) -> u32 {
    result.err().unwrap_or(OK)
}
pub fn given<T>(pointer: *mut T) -> Result<*mut T, u32> {
    if pointer.is_null() { Err(INVALID_PARAMETER) } else { Ok(pointer) }
}

/// Baut Strukturen, die aufeinander zeigen, erst an einer eigenen Stelle. Die Zeiger stimmen erst nach `hand_over`.
#[derive(Default)]
pub struct Block {
    pub bytes: Vec<u8>,
    pub links: Vec<(usize, usize)>,
}
impl Block {
    fn add(&mut self, size: usize) -> usize {
        let at = self.bytes.len().next_multiple_of(8);
        self.bytes.resize(at + size, 0);
        at
    }
    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.bytes[at..at + bytes.len()].copy_from_slice(bytes);
    }
    fn number(&mut self, at: usize, value: u32) {
        self.put(at, &value.to_le_bytes());
    }
    fn long(&mut self, at: usize, value: u64) {
        self.put(at, &value.to_le_bytes());
    }
    fn text(&mut self, at: usize, text: &str) {
        for (i, letter) in text.encode_utf16().enumerate() {
            self.put(at + 2 * i, &letter.to_le_bytes());
        }
    }
    fn link(&mut self, at: usize, to: usize) {
        self.links.push((at, to));
    }
    fn wide(&mut self, from: usize, text: &str) {
        let at = self.add(2 * text.encode_utf16().count() + 2);
        self.text(at, text);
        self.link(from, at);
    }
    /// SOCKET_ADDRESS bei `from`, die Adresse dahinter
    fn address(&mut self, from: usize, ip: u128) {
        let (name, length) = socket_address(ip);
        let at = self.add(length);
        self.put(at, &name[..length]);
        self.link(from, at);
        self.number(from + 8, length as u32);
    }
    /// Hängt ein Glied an eine Liste, deren Zeiger bei `from` steht. Länge vorn, der Zeiger auf das nächste bei 8.
    fn chain(&mut self, from: &mut usize, size: usize) -> usize {
        let at = self.add(size);
        self.number(at, size as u32);
        self.link(*from, at);
        *from = at + 8;
        at
    }
    /// IP_ADDR_STRING: Zeiger auf den nächsten, Adresse, Maske
    fn address_text(&mut self, at: usize, ip: u32, mask: u32) {
        self.put(at + 8, dotted(ip).as_bytes());
        self.put(at + 24, dotted(mask).as_bytes());
    }
    /// Trägt weitere Adressen hinter der ersten ein, die ihren Platz schon hat.
    fn address_texts(&mut self, first: usize, all: &[u32]) {
        let mut last = first;
        for (i, &ip) in all.iter().enumerate() {
            if i > 0 {
                let at = self.add(48);
                self.link(last, at);
                last = at;
            }
            self.put(last + 8, dotted(ip).as_bytes());
        }
        if all.is_empty() {
            self.put(first + 8, b"0.0.0.0");
        }
    }
    /// Passt es nicht, steht in `size`, wie viel es braucht.
    pub unsafe fn hand_over(mut self, target: *mut u8, size: *mut u32, small: u32) -> Result<(), u32> {
        let room = given(size)?.read_unaligned() as usize;
        size.write_unaligned(self.bytes.len() as u32);
        if target.is_null() || room < self.bytes.len() {
            return Err(small);
        }
        for (at, to) in core::mem::take(&mut self.links) {
            self.long(at, target as u64 + to as u64);
        }
        core::ptr::copy_nonoverlapping(self.bytes.as_ptr(), target, self.bytes.len());
        Ok(())
    }
}
fn dotted(ip: u32) -> String {
    let [a, b, c, d] = ip.to_be_bytes();
    format!("{a}.{b}.{c}.{d}")
}
/// SOCKADDR_IN oder SOCKADDR_IN6 und die Länge
fn socket_address(ip: u128) -> ([u8; 28], usize) {
    let mut address = [0; 28];
    if let Some(ip) = as_v4(ip) {
        address[0] = INTERNET as u8;
        address[4..8].copy_from_slice(&ip.to_be_bytes());
        return (address, 16);
    }
    address[0] = INTERNET6 as u8;
    address[8..24].copy_from_slice(&ip.to_be_bytes());
    address[24] = if is_link(ip) { CARD as u8 } else { 0 };
    (address, 28)
}
unsafe fn read_address(address: *const u8) -> Result<u128, u32> {
    given(address.cast_mut())?;
    match u32::from(address.cast::<u16>().read_unaligned()) {
        INTERNET => Ok(v4(u32::from_be(address.add(4).cast::<u32>().read_unaligned()))),
        INTERNET6 => Ok(u128::from_be_bytes(address.add(8).cast::<[u8; 16]>().read())),
        _ => Err(NOT_SUPPORTED),
    }
}
fn names(info: &NetworkInfo) -> Vec<u32> {
    info.names.into_iter().filter(|&name| name != 0).collect()
}

// Alles über die Karten

#[bridge::export]
pub unsafe extern "system" fn GetAdaptersAddresses(family: u32, flags: u32, _reserved: u64, target: *mut u8, size: *mut u32) -> u32 {
    answer((|| {
        given(size)?;
        match family {
            0 | INTERNET | INTERNET6 => {}
            _ => return Err(INVALID_PARAMETER),
        }
        let (four, six) = (family != INTERNET6, family != INTERNET);
        let info = network()?;
        let (mut block, mut before) = (Block::default(), None);
        for adapter in adapters(&info) {
            let card = adapter.index == CARD;
            // IP_ADAPTER_ADDRESSES_LH
            let at = block.add(448);
            if let Some(before) = before.replace(at) {
                block.link(before + 8, at);
            }
            block.number(at, 448);
            block.number(at + 4, adapter.index);
            let name = adapter.guid_text();
            let text = block.add(name.len() + 1);
            block.put(text, name.as_bytes());
            block.link(at + 16, text);
            block.wide(at + 56, "");
            block.wide(at + 64, adapter.description);
            if flags & 0x20 == 0 {
                block.wide(at + 72, adapter.alias);
            }
            block.put(at + 80, &adapter.mac);
            block.number(at + 88, adapter.mac.len() as u32);
            block.number(at + 92, if card && info.own == 0 { 0x194 } else { 0x190 }); // IPv4 und IPv6, kein Multicast, die Karte mit DHCP
            block.number(at + 96, MTU);
            block.number(at + 100, adapter.kind);
            block.number(at + 104, adapter.state());
            block.number(at + 108, adapter.index);
            // Zählt für diese Karte und für das eigene Netz.
            block.number(at + 116, adapter.index);
            block.number(at + 120, adapter.index);
            block.long(at + 184, u64::MAX); // Geschwindigkeit unbekannt
            block.long(at + 192, u64::MAX);
            block.number(at + 216, 25 + 50 * u32::from(!card));
            block.number(at + 220, 25 + 50 * u32::from(!card));
            block.long(at + 224, adapter.luid());
            block.number(at + 248, 1);
            block.number(at + 268, 1); // immer verbunden, wenn das Kabel steckt
            // Adresse, Länge des Netzes, woher der vordere und der hintere Teil kommen: eingetragen, bekannt, DHCP, Router, Zufall
            let mut own_all = Vec::new();
            if four && adapter.ip != 0 {
                let origin = if !card { 2 } else if info.own != 0 { 1 } else { 3 };
                own_all.push((v4(adapter.ip), adapter.prefix(), origin, origin));
            }
            if six {
                own_all.extend(adapter.six.iter().map(|&ip| match ip {
                    LOCAL6 => (ip, 128, 2, 2),
                    _ => (ip, 64, if is_link(ip) { 2 } else { 4 }, 5),
                }));
            }
            let mut place = at + 24;
            for &(ip, prefix, front, back) in own_all.iter().filter(|_| flags & 1 == 0) {
                let own = block.chain(&mut place, 64);
                block.address(own + 16, ip);
                block.number(own + 32, front);
                block.number(own + 36, back);
                block.number(own + 40, 4); // geprüft und bevorzugt
                block.number(own + 44, u32::MAX);
                block.number(own + 48, u32::MAX);
                block.number(own + 52, u32::MAX);
                block.put(own + 56, &[prefix as u8]);
            }
            if card && flags & 8 == 0 {
                let mut place = at + 48;
                let names6 = info.names6.map(u128::from_be_bytes).into_iter().filter(|&ip| six && ip != 0);
                for ip in names(&info).into_iter().filter(|_| four).map(v4).chain(names6) {
                    let server = block.chain(&mut place, 32);
                    block.address(server + 16, ip);
                }
            }
            if flags & 0x10 != 0 {
                let mut place = at + 176;
                let mut prefixes = Vec::new();
                if four && adapter.ip != 0 {
                    prefixes.extend([(v4(adapter.ip & adapter.mask), adapter.prefix()), (v4(adapter.ip), 32), (v4(adapter.ip | !adapter.mask), 32)]);
                }
                for &(ip, length, ..) in own_all.iter().filter(|own| as_v4(own.0).is_none()) {
                    prefixes.push((ip >> (128 - length) << (128 - length), length));
                    if length < 128 {
                        prefixes.push((ip, 128));
                    }
                }
                for (ip, length) in prefixes {
                    let prefix = block.chain(&mut place, 40);
                    block.address(prefix + 16, ip);
                    block.number(prefix + 32, length);
                }
            }
            if card && flags & 0x80 != 0 {
                let mut place = at + 208;
                let gateways = [(four && info.gateway != 0, v4(info.gateway)), (six && info.gateway6 != [0; 16], u128::from_be_bytes(info.gateway6))];
                for (_, ip) in gateways.into_iter().filter(|(is_there, _)| *is_there) {
                    let gateway = block.chain(&mut place, 32);
                    block.address(gateway + 16, ip);
                }
            }
        }
        block.hand_over(target, size, BUFFER_OVERFLOW)
    })())
}
/// Die ältere Fassung, ohne den Rechner selbst
#[bridge::export]
pub unsafe extern "system" fn GetAdaptersInfo(target: *mut u8, size: *mut u32) -> u32 {
    answer((|| {
        given(size)?;
        let info = network()?;
        let card = adapters(&info).into_iter().find(|adapter| adapter.index == CARD).ok_or(NO_DATA)?;
        // IP_ADAPTER_INFO
        let mut block = Block::default();
        let at = block.add(704);
        block.number(at + 8, card.index);
        block.put(at + 12, card.guid_text().as_bytes());
        block.put(at + 272, card.description.as_bytes());
        block.number(at + 404, card.mac.len() as u32);
        block.put(at + 408, &card.mac);
        block.number(at + 416, card.index);
        block.number(at + 420, card.kind);
        block.number(at + 424, u32::from(info.own == 0)); // DHCP
        block.address_text(at + 440, card.ip, card.mask);
        block.address_text(at + 488, info.gateway, if info.gateway != 0 { u32::MAX } else { 0 });
        // Welcher Server die Adresse vergab, sagt der Kernel nicht, WINS gibt es nicht.
        for list in [536, 592, 640] {
            block.address_text(at + list, 0, 0);
        }
        block.hand_over(target, size, BUFFER_OVERFLOW)
    })())
}
#[bridge::export]
pub unsafe extern "system" fn GetPerAdapterInfo(index: u32, target: *mut u8, size: *mut u32) -> u32 {
    answer((|| {
        given(size)?;
        find(|adapter| adapter.index == index)?;
        let mut block = Block::default();
        let at = block.add(64);
        block.address_texts(at + 16, &if index == CARD { names(&network()?) } else { Vec::new() });
        block.hand_over(target, size, BUFFER_OVERFLOW)
    })())
}
/// Name des Rechners und Nameserver
#[bridge::export]
pub unsafe extern "system" fn GetNetworkParams(target: *mut u8, size: *mut u32) -> u32 {
    answer((|| {
        given(size)?;
        // FIXED_INFO
        let mut block = Block::default();
        let at = block.add(600);
        block.put(at, HOST);
        block.address_texts(at + 272, &names(&network()?));
        block.number(at + 320, 1); // Namen nur über DNS
        block.number(at + 592, 1);
        block.hand_over(target, size, BUFFER_OVERFLOW)
    })())
}
#[bridge::export]
pub unsafe extern "system" fn GetNumberOfInterfaces(target: *mut u32) -> u32 {
    answer((|| {
        let count = adapters(&network()?).len() as u32;
        given(target)?.write_unaligned(count);
        Ok(())
    })())
}

/// Tabelle mit der Anzahl vorn
fn table(rows: Vec<Vec<u32>>) -> Block {
    let numbers = core::iter::once(rows.len() as u32).chain(rows.into_iter().flatten());
    Block { bytes: numbers.flat_map(u32::to_le_bytes).collect(), links: Vec::new() }
}
/// Diese Tabellen sind immer sortiert, auch wenn das Programm es nicht verlangt.
#[bridge::export]
pub unsafe extern "system" fn GetIpAddrTable(target: *mut u8, size: *mut u32, _sorted: i32) -> u32 {
    answer((|| {
        given(size)?;
        let mut all = adapters(&network()?);
        all.retain(|adapter| adapter.ip != 0);
        all.sort_by_key(|adapter| adapter.ip);
        // MIB_IPADDRROW, hinten Merkmale: erste Adresse, vom Router
        let rows = all.iter().map(|adapter| vec![adapter.ip.to_be(), adapter.index, adapter.mask.to_be(), 1, 65535,
            if adapter.index == CARD { 5 << 16 } else { 1 << 16 }]);
        table(rows.collect()).hand_over(target, size, INSUFFICIENT_BUFFER)
    })())
}
/// MIB_IPFORWARDROW
fn route(to: u32, mask: u32, next: u32, index: u32, kind: u32) -> Vec<u32> {
    let metric = if index == CARD { 25 } else { 75 };
    let mut row = vec![to.to_be(), mask.to_be(), 0, next.to_be(), index, kind, 3, 0, 0, metric];
    row.extend([u32::MAX; 4]);
    row
}
const DIRECT: u32 = 3;
const INDIRECT: u32 = 4;
#[bridge::export]
pub unsafe extern "system" fn GetIpForwardTable(target: *mut u8, size: *mut u32, _sorted: i32) -> u32 {
    answer((|| {
        given(size)?;
        let info = network()?;
        let mut all = vec![(LOCAL & 0xff00_0000, 0xff00_0000, LOCAL, LOOPBACK, DIRECT)];
        if info.ip != 0 {
            all.push((info.ip & info.mask, info.mask, info.ip, CARD, DIRECT));
            all.push((info.ip, u32::MAX, info.ip, LOOPBACK, DIRECT));
            if info.gateway != 0 {
                all.push((0, 0, info.gateway, CARD, INDIRECT));
            }
        }
        all.sort();
        let rows = all.into_iter().map(|(to, mask, next, index, kind)| route(to, mask, next, index, kind));
        table(rows.collect()).hand_over(target, size, INSUFFICIENT_BUFFER)
    })())
}

// Der Weg zu einem Ziel

unsafe fn best(to: Result<u128, u32>, target: *mut u32) -> u32 {
    answer((|| {
        given(target)?.write_unaligned(way_any(&network()?, to?)?.0);
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn GetBestInterface(to: u32, target: *mut u32) -> u32 {
    best(Ok(v4(u32::from_be(to))), target)
}
#[bridge::export]
pub unsafe extern "system" fn GetBestInterfaceEx(to: *const u8, target: *mut u32) -> u32 {
    best(read_address(to), target)
}
#[bridge::export]
pub unsafe extern "system" fn GetBestRoute(to: u32, _from: u32, target: *mut u8) -> u32 {
    answer((|| {
        given(target)?;
        let (info, to) = (network()?, u32::from_be(to));
        let (index, own, next) = way(&info, to)?;
        let row = match index {
            LOOPBACK if to >> 24 == 127 => route(LOCAL & 0xff00_0000, 0xff00_0000, own, index, DIRECT),
            LOOPBACK => route(to, u32::MAX, own, index, DIRECT),
            _ if next == to => route(info.ip & info.mask, info.mask, own, index, DIRECT),
            _ => route(0, 0, next, index, INDIRECT),
        };
        let bytes: Vec<u8> = row.into_iter().flat_map(u32::to_le_bytes).collect();
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        Ok(())
    })())
}
/// Dasselbe mit der eigenen Adresse für diesen Weg. Eine bestimmte Karte darf man vorgeben, sie muss dann stimmen.
#[bridge::export]
pub unsafe extern "system" fn GetBestRoute2(luid: *const nt::Full, index: u32, _from: *const u8, to: *const u8, _sort: u32, target: *mut u8,
    source: *mut u8) -> u32 {
    answer((|| {
        given(target)?;
        given(source)?;
        let (info, to) = (network()?, read_address(to)?);
        let (at, own, next) = way_any(&info, to)?;
        let adapter = find(|adapter| adapter.index == at)?;
        if index != 0 && index != at || !luid.is_null() && !matches!(luid.read_unaligned(), 0) && luid.read_unaligned() != adapter.luid() {
            return Err(UNREACHABLE);
        }
        // MIB_IPFORWARD_ROW2
        let mut block = Block::default();
        let row = block.add(104);
        let (net, length) = match at {
            _ if as_v4(to).is_none() => match at {
                CARD if next != to => (0, 0),
                CARD => (to >> 64 << 64, 64),
                _ => (to, 128),
            },
            CARD if next != to => (V4, 0),
            _ if to == v4(info.ip) => (to, 32),
            _ => (v4(adapter.ip & adapter.mask), adapter.prefix()),
        };
        block.long(row, adapter.luid());
        block.number(row + 8, at);
        block.put(row + 12, &socket_address(net).0);
        block.put(row + 40, &[length as u8]);
        block.put(row + 44, &socket_address(if next != to { next } else if as_v4(to).is_some() { V4 } else { 0 }).0);
        block.number(row + 76, u32::MAX);
        block.number(row + 80, u32::MAX);
        block.number(row + 88, 3);
        block.put(row + 92, &[u8::from(at == LOOPBACK), 0, 0, 1]);
        core::ptr::copy_nonoverlapping(block.bytes.as_ptr(), target, 104);
        core::ptr::copy_nonoverlapping(socket_address(own).0.as_ptr(), source, 28); // SOCKADDR_INET
        Ok(())
    })())
}

// Eine Zeile je Karte

/// Bytes, die über diese Karte kamen und gingen. Was der Rechner sich selbst schickt, zählt niemand.
fn moved(adapter: &Adapter) -> [u64; 2] {
    let mut usage = DeviceUsage::default();
    if adapter.index == CARD {
        unsafe { NtQuerySystemInformation(SYSTEM_DEVICES, (&raw mut usage).cast(), size_of_val(&usage) as u32, null_mut()) };
    }
    [usage.received, usage.sent]
}
/// MIB_IFROW
fn old_row(adapter: &Adapter) -> Block {
    let mut block = Block::default();
    let at = block.add(860);
    block.text(at, &format!("\\DEVICE\\TCPIP_{}", adapter.guid_text()));
    block.number(at + 512, adapter.index);
    block.number(at + 516, adapter.kind);
    block.number(at + 520, MTU);
    block.number(at + 524, u32::MAX);
    block.number(at + 528, adapter.mac.len() as u32);
    block.put(at + 532, &adapter.mac);
    block.number(at + 540, 1);
    block.number(at + 544, if adapter.is_up() { 5 } else { 2 }); // in Betrieb oder getrennt
    let [received, sent] = moved(adapter);
    block.number(at + 552, received as u32);
    block.number(at + 576, sent as u32);
    block.number(at + 600, adapter.description.len() as u32);
    block.put(at + 604, adapter.description.as_bytes());
    block
}
/// MIB_IF_ROW2
const ROW: usize = 1352;
fn row(adapter: &Adapter) -> Block {
    let mut block = Block::default();
    let (at, card) = (block.add(ROW), adapter.index == CARD);
    block.long(at, adapter.luid());
    block.number(at + 8, adapter.index);
    block.put(at + 12, &adapter.guid());
    block.text(at + 28, adapter.alias);
    block.text(at + 542, adapter.description);
    block.number(at + 1056, adapter.mac.len() as u32);
    block.put(at + 1060, &adapter.mac);
    block.put(at + 1092, &adapter.mac);
    block.number(at + 1124, MTU);
    block.number(at + 1128, adapter.kind);
    block.number(at + 1136, if card { 0 } else { 17 });
    block.number(at + 1140, if card { 14 } else { 0 });
    block.number(at + 1144, if card { 2 } else { 1 });
    block.put(at + 1152, &[if card { 5 } else { 0 }]); // echte Karte mit Buchse
    block.number(at + 1156, adapter.state());
    block.number(at + 1160, 1);
    block.number(at + 1164, u32::from(adapter.is_up())); // verbunden oder unbekannt
    block.number(at + 1184, 1);
    block.long(at + 1192, u64::MAX);
    block.long(at + 1200, u64::MAX);
    let [received, sent] = moved(adapter);
    block.long(at + 1208, received);
    block.long(at + 1280, sent);
    block
}
unsafe fn copy_row(found: Result<Adapter, u32>, target: *mut u8, build: fn(&Adapter) -> Block) -> u32 {
    answer(found.map(|adapter| {
        let block = build(&adapter);
        core::ptr::copy_nonoverlapping(block.bytes.as_ptr(), target, block.bytes.len());
    }))
}
#[bridge::export]
pub unsafe extern "system" fn GetIfEntry(target: *mut u8) -> u32 {
    if target.is_null() {
        return INVALID_PARAMETER;
    }
    let index = target.add(512).cast::<u32>().read_unaligned();
    copy_row(find(|adapter| adapter.index == index), target, old_row)
}
#[bridge::export]
pub unsafe extern "system" fn GetIfEntry2(target: *mut u8) -> u32 {
    if target.is_null() {
        return INVALID_PARAMETER;
    }
    let (luid, index) = (target.cast::<u64>().read_unaligned(), target.add(8).cast::<u32>().read_unaligned());
    if luid == 0 && index == 0 {
        return INVALID_PARAMETER;
    }
    let found = find(|adapter| if luid != 0 { adapter.luid() == luid } else { adapter.index == index });
    copy_row(found.map_err(|_| FILE_NOT_FOUND), target, row)
}
#[bridge::export]
pub unsafe extern "system" fn GetIfTable(target: *mut u8, size: *mut u32, _sorted: i32) -> u32 {
    answer((|| {
        given(size)?;
        let all = adapters(&network()?);
        let mut block = table(Vec::new());
        block.number(0, all.len() as u32);
        all.iter().for_each(|adapter| block.bytes.extend(old_row(adapter).bytes));
        block.hand_over(target, size, INSUFFICIENT_BUFFER)
    })())
}
/// Den Speicher gibt das Programm mit `FreeMibTable` zurück.
#[bridge::export]
pub unsafe extern "system" fn GetIfTable2(target: *mut *mut u8) -> u32 {
    answer((|| {
        given(target)?.write_unaligned(null_mut());
        let all = adapters(&network()?);
        let mut bytes = (all.len() as u64).to_le_bytes().to_vec();
        all.iter().for_each(|adapter| bytes.extend(row(adapter).bytes));
        let memory = HeapAlloc(GetProcessHeap(), 0, bytes.len());
        if memory.is_null() {
            return Err(NOT_ENOUGH_MEMORY);
        }
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), memory, bytes.len());
        target.write_unaligned(memory);
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn GetIfTable2Ex(level: u32, target: *mut *mut u8) -> u32 {
    if level > 2 { INVALID_PARAMETER } else { GetIfTable2(target) }
}
#[bridge::export]
pub unsafe extern "system" fn FreeMibTable(memory: *mut u8) {
    if !memory.is_null() {
        HeapFree(GetProcessHeap(), 0, memory);
    }
}

// Nummern, Namen und Kennungen derselben Karte

unsafe fn convert<T>(target: *mut T, value: impl Fn(&Adapter) -> T, wanted: impl Fn(&Adapter) -> bool) -> u32 {
    answer((|| {
        given(target)?.write_unaligned(value(&find(wanted)?));
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn ConvertInterfaceIndexToLuid(index: u32, target: *mut nt::Full) -> u32 {
    convert(target, Adapter::luid, |adapter| adapter.index == index)
}
#[bridge::export]
pub unsafe extern "system" fn ConvertInterfaceLuidToIndex(luid: *const nt::Full, target: *mut u32) -> u32 {
    if luid.is_null() { INVALID_PARAMETER } else { convert(target, |adapter| adapter.index, |adapter| adapter.luid() == luid.read_unaligned()) }
}
#[bridge::export]
pub unsafe extern "system" fn ConvertInterfaceLuidToGuid(luid: *const nt::Full, target: *mut [u8; 16]) -> u32 {
    if luid.is_null() { INVALID_PARAMETER } else { convert(target, Adapter::guid, |adapter| adapter.luid() == luid.read_unaligned()) }
}
#[bridge::export]
pub unsafe extern "system" fn ConvertInterfaceGuidToLuid(guid: *const [u8; 16], target: *mut nt::Full) -> u32 {
    if guid.is_null() { INVALID_PARAMETER } else { convert(target, Adapter::luid, |adapter| adapter.guid() == guid.read_unaligned()) }
}
unsafe fn text_to_luid(text: Option<String>, target: *mut u64, what: fn(&Adapter) -> &str) -> u32 {
    let Some(text) = text else { return INVALID_PARAMETER };
    convert(target, Adapter::luid, |adapter| what(adapter).eq_ignore_ascii_case(&text))
}
unsafe fn narrow(text: *const u8) -> Option<String> {
    (!text.is_null()).then(|| String::from_utf8_lossy(text::slice(text)).into_owned())
}
unsafe fn wide(text: *const u16) -> Option<String> {
    (!text.is_null()).then(|| String::from_utf16_lossy(text::slice(text)))
}
#[bridge::export]
pub unsafe extern "system" fn ConvertInterfaceNameToLuidA(name: *const u8, target: *mut nt::Full) -> u32 {
    text_to_luid(narrow(name), target, |adapter| adapter.name)
}
#[bridge::export]
pub unsafe extern "system" fn ConvertInterfaceNameToLuidW(name: *const u16, target: *mut nt::Full) -> u32 {
    text_to_luid(wide(name), target, |adapter| adapter.name)
}
#[bridge::export]
pub unsafe extern "system" fn ConvertInterfaceAliasToLuid(alias: *const u16, target: *mut nt::Full) -> u32 {
    text_to_luid(wide(alias), target, |adapter| adapter.alias)
}
unsafe fn luid_to_text<T: TryFrom<u16> + Default>(luid: *const u64, target: *mut T, room: usize, what: fn(&Adapter) -> &'static str) -> u32 {
    answer((|| {
        given(target)?;
        given(luid.cast_mut())?;
        let text = what(&find(|adapter| adapter.luid() == luid.read_unaligned())?);
        if text.len() >= room {
            return Err(NOT_ENOUGH_MEMORY);
        }
        // Alle diese Namen sind reines ASCII.
        for (i, letter) in text.encode_utf16().chain([0]).enumerate() {
            target.add(i).write_unaligned(T::try_from(letter).unwrap_or_default());
        }
        Ok(())
    })())
}
#[bridge::export]
pub unsafe extern "system" fn ConvertInterfaceLuidToNameA(luid: *const nt::Full, target: *mut u8, room: usize) -> u32 {
    luid_to_text(luid, target, room, |adapter| adapter.name)
}
#[bridge::export]
pub unsafe extern "system" fn ConvertInterfaceLuidToNameW(luid: *const nt::Full, target: *mut u16, room: usize) -> u32 {
    luid_to_text(luid, target, room, |adapter| adapter.name)
}
#[bridge::export]
pub unsafe extern "system" fn ConvertInterfaceLuidToAlias(luid: *const nt::Full, target: *mut u16, room: usize) -> u32 {
    luid_to_text(luid, target, room, |adapter| adapter.alias)
}
/// 0, wenn es sie nicht gibt
#[bridge::export]
pub unsafe extern "system" fn if_nametoindex(name: *const u8) -> u32 {
    narrow(name).and_then(|name| find(|adapter| adapter.name.eq_ignore_ascii_case(&name)).ok()).map_or(0, |adapter| adapter.index)
}
/// `target` hat laut Vorgabe Platz für 256 Zeichen.
#[bridge::export]
pub unsafe extern "system" fn if_indextoname(index: u32, target: *mut u8) -> *mut u8 {
    match find(|adapter| adapter.index == index) {
        Ok(adapter) if ConvertInterfaceLuidToNameA(&adapter.luid(), target, 256) == OK => target,
        _ => null_mut(),
    }
}
#[bridge::export]
pub unsafe extern "system" fn ConvertLengthToIpv4Mask(length: u32, target: *mut u32) -> u32 {
    if target.is_null() || length > 32 {
        return INVALID_PARAMETER;
    }
    target.write_unaligned(u32::MAX.checked_shl(32 - length).unwrap_or(0).to_be());
    OK
}
#[bridge::export]
pub unsafe extern "system" fn ConvertIpv4MaskToLength(mask: u32, target: *mut u8) -> u32 {
    let mask = u32::from_be(mask);
    if target.is_null() || mask.leading_ones() != mask.count_ones() {
        return INVALID_PARAMETER;
    }
    target.write(mask.count_ones() as u8);
    OK
}

/// `sensapi`: Gibt es überhaupt ein Netz?
#[bridge::export]
pub unsafe extern "system" fn IsNetworkAlive(kind: *mut u32) -> i32 {
    let alive = network().is_ok_and(|info| info.ip != 0 || info.addresses[0] != [0; 16]);
    if !kind.is_null() {
        kind.write_unaligned(alive.into()); // lokales Netz
    }
    set_last_error(0);
    alive.into()
}
