// SPDX-License-Identifier: GPL-2.0-or-later
//! Nur zum Prüfen auf dem PC: holt eine Seite über HTTPS und sagt, womit.
//! holen WURZELN.pem [--alt] [--bei=ADRESSE] NAME[:PORT] [PFAD]
use std::{io::{Read, Write}, net::TcpStream, sync::Arc, time::{Duration, SystemTime}};

fn random(out: &mut [u8]) {
    #[link(name = "advapi32")]
    extern "system" {
        fn SystemFunction036(buffer: *mut u8, length: u32) -> u8;
    }
    assert!(unsafe { SystemFunction036(out.as_mut_ptr(), out.len() as u32) } != 0);
}
/// PEM zu dem, was [`tls::Roots`] liest
fn roots(text: &str) -> Vec<u8> {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut all = Vec::new();
    for part in text.split("-----BEGIN CERTIFICATE-----").skip(1) {
        let (mut bits, mut count, mut one) = (0u32, 0, Vec::new());
        for c in part.split("-----END").next().unwrap().bytes().filter_map(|c| LETTERS.iter().position(|&l| l == c)) {
            (bits, count) = (bits << 6 | c as u32, count + 6);
            if count >= 8 {
                count -= 8;
                one.push((bits >> count) as u8);
            }
        }
        all.extend((one.len() as u32).to_le_bytes());
        all.extend(one);
    }
    all
}
fn get(words: &[String]) -> Result<String, String> {
    let roots = tls::Roots::new(roots(&std::fs::read_to_string(&words[0]).unwrap()));
    let old = words.iter().any(|word| word == "--alt");
    let at = words.iter().find_map(|word| word.strip_prefix("--bei="));
    let mut names = words[1..].iter().filter(|word| !word.starts_with("--"));
    let target = names.next().unwrap();
    let (host, port) = target.rsplit_once(':').unwrap_or((target, "443"));
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    let setup = tls::Setup { random, roots: Arc::new(roots), now, versions: if old { tls::V10 } else { tls::V12 }..=tls::V13, forgive: Vec::new(), protocols: vec![b"http/1.1".to_vec()] };
    let mut client = tls::Client::new(host, setup).map_err(|fault| format!("{fault:?}"))?;
    let mut line = TcpStream::connect(format!("{}:{port}", at.unwrap_or(host))).map_err(|error| format!("{error}"))?;
    line.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let (mut buffer, mut asked, mut page) = (vec![0; 1 << 16], false, Vec::new());
    loop {
        if client.is_open() && !asked {
            asked = true;
            let text = format!("GET {} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n", names.next().map_or("/", |path| path));
            client.write(text.as_bytes()).unwrap();
        }
        let out = std::mem::take(client.outgoing());
        let sent = line.write_all(&out);
        if client.is_closed() {
            break;
        }
        sent.map_err(|error| format!("{error}"))?;
        let count = line.read(&mut buffer).map_err(|error| format!("{error}"))?;
        if count == 0 {
            if !page.is_empty() {
                break; // Viele Server verabschieden sich nicht.
            }
            client.end().map_err(|fault| format!("{fault:?}"))?;
            break;
        }
        let result = client.feed(&buffer[..count]);
        page.append(client.incoming());
        if let Err(fault) = result {
            let _ = line.write_all(client.outgoing());
            return Err(format!("{fault:?}: {fault}"));
        }
    }
    let (version, name) = client.details();
    let first = String::from_utf8_lossy(&page).lines().next().unwrap_or_default().to_string();
    Ok(format!("1.{} {name}, {} Bytes, {first}", version - 0x301, page.len()))
}
fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    match get(&words) {
        Ok(text) => println!("gut    {text}"),
        Err(text) => {
            println!("FEHLER {text}");
            std::process::exit(1);
        }
    }
}
