// SPDX-License-Identifier: GPL-2.0-or-later
//! Der kleine Server zum Ausprobieren von Hand und in der VM, nur auf 127.0.0.1.
//! `testserver PORT [ed25519|ecdsa|rsa]`, Kennwort `geheim`, Schlüssel aus `pruef/ed25519-ctr`
use ssh::{keys::KeyFile, server::{Rules, Server}};
use std::{collections::hash_map::RandomState, env, hash::{BuildHasher, Hasher}, io::{Read, Write}, net::{TcpListener, TcpStream}, sync::{Arc, Mutex}, thread};

/// Reicht für einen Testserver.
fn random(out: &mut [u8]) {
    for part in out.chunks_mut(8) {
        part.copy_from_slice(&RandomState::new().build_hasher().finish().to_le_bytes()[..part.len()]);
    }
}
fn main() {
    let mut words = env::args().skip(1);
    let port: u16 = words.next().and_then(|port| port.parse().ok()).expect("testserver PORT [ed25519|ecdsa|rsa]");
    let host = match words.next().as_deref() {
        Some("ecdsa") => include_str!("../pruef/ecdsa"),
        Some("rsa") => include_str!("../pruef/rsa"),
        _ => include_str!("../pruef/ed25519"),
    };
    let key = KeyFile::read(include_str!("../pruef/ed25519-ctr")).ok().map(|file| file.public);
    let files = Arc::new(Mutex::new(Server::new(random, Rules::default(), host).files));
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("Port frei?");
    println!("bereit auf 127.0.0.1:{port}");
    for stream in listener.incoming().flatten() {
        let mut server = Server::new(random, Rules { key: key.clone(), ..Rules::default() }, host);
        let files = files.clone();
        thread::spawn(move || {
            server.files = files.lock().unwrap().clone();
            let _ = serve(stream, &mut server);
            println!("{} fertig", server.user);
            *files.lock().unwrap() = server.files;
        });
    }
}
fn serve(mut stream: TcpStream, server: &mut Server) -> std::io::Result<()> {
    let mut buffer = vec![0; 1 << 16];
    loop {
        stream.write_all(&std::mem::take(&mut server.outgoing))?;
        if server.closed {
            return Ok(());
        }
        match stream.read(&mut buffer)? {
            0 => return Ok(()),
            count => server.feed(&buffer[..count]),
        }
    }
}
