// SPDX-License-Identifier: GPL-2.0-or-later
//! Nimmt für die Tests eine Sitzung mit einem Server auf diesem PC auf, siehe `pruef/aufnehmen.py`. Der Zufall ist hier keiner.
//! aufnehmen WURZEL.der ANSCHLUSS SEKUNDEN ALT(0|1) AUS.bin
use std::{io::{Read, Write}, net::TcpStream, sync::Arc, time::Duration};

#[path = "../src/fake.rs"]
mod fake;
fn main() {
    let words: Vec<String> = std::env::args().collect();
    let root = std::fs::read(&words[1]).unwrap();
    let root = [&(root.len() as u32).to_le_bytes()[..], &root].concat();
    let setup = tls::Setup { random: fake::random, roots: Arc::new(tls::Roots::new(root.clone())), now: words[3].parse().unwrap(), versions: if words[4] == "1" { tls::V10 } else { tls::V12 }..=tls::V13, forgive: Vec::new(), protocols: vec![b"http/1.1".to_vec()] };
    let mut client = tls::Client::new("example.test", setup).unwrap();
    let mut line = TcpStream::connect(format!("127.0.0.1:{}", words[2])).unwrap();
    line.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    let (mut server, mut sent, mut asked, mut buffer) = (Vec::new(), Vec::new(), false, [0; 4096]);
    while !client.is_closed() {
        if client.is_open() && !asked {
            asked = true;
            client.write(fake::REQUEST).unwrap();
        }
        let out = std::mem::take(client.outgoing());
        line.write_all(&out).unwrap();
        sent.extend(out);
        let count = line.read(&mut buffer).unwrap_or(0);
        if count == 0 {
            break;
        }
        server.extend(&buffer[..count]);
        if let Err(fault) = client.feed(&buffer[..count]) { panic!("{fault:?} offen={} {:x?}", client.is_open(), &buffer[..count.min(80)]); }
    }
    let mut file = Vec::new();
    let plain = std::mem::take(client.incoming());
    let end = vec![u8::from(client.is_closed())];
    for part in [&end, &root, &server, &sent, &plain] {
        file.extend((part.len() as u32).to_le_bytes());
        file.extend(part);
    }
    std::fs::write(&words[5], file).unwrap();
    println!("{:?} {} {}", client.details(), client.is_closed(), String::from_utf8_lossy(&plain[..plain.len().min(20)]));
}
