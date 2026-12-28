// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Client gegen den kleinen Server aus `server.rs`, dazu Unsinn in allen Größen
use crate::{keys::*, known::{self, Verdict}, server::{Node, Rules, Server}, sftp::*, transport::{code, Cipher, Way, CIPHERS, KEX}, wire::*, *};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

const ED: &str = include_str!("../pruef/ed25519");
const EC: &str = include_str!("../pruef/ecdsa");
const RS: &str = include_str!("../pruef/rsa");
const ED_CTR: &str = include_str!("../pruef/ed25519-ctr");
const EC_GCM: &str = include_str!("../pruef/ecdsa-gcm");
const RS_CTR: &str = include_str!("../pruef/rsa-ctr");

fn chance(out: &mut [u8]) {
    static STATE: AtomicU64 = AtomicU64::new(1);
    for byte in out {
        let mut x = STATE.fetch_add(0x9e3779b97f4a7c15, Relaxed);
        x = (x ^ x >> 30).wrapping_mul(0xbf58476d1ce4e5b9);
        *byte = (x ^ x >> 27) as u8;
    }
}
fn below(limit: usize) -> usize {
    let mut bytes = [0; 8];
    chance(&mut bytes);
    u64::from_le_bytes(bytes) as usize % limit
}

struct Pair {
    client: Client,
    server: Server,
    /// So viele Bytes kommen höchstens auf einmal an.
    most: usize,
    output: Vec<u8>,
    /// Der Kanal ist zu.
    over: bool,
}
impl Pair {
    fn new(rules: Rules, host: &str) -> Self {
        Pair { client: Client::new(chance, "mia", &[]), server: Server::new(chance, rules, host), most: usize::MAX, output: vec![], over: false }
    }
    /// Bis zum nächsten Ereignis. `None`: Alle warten.
    fn next(&mut self) -> Result<Option<Event>> {
        loop {
            if let Some(event) = self.client.next()? {
                return Ok(Some(event));
            }
            let out = std::mem::take(self.client.outgoing());
            self.server.feed(&out);
            let count = self.server.outgoing.len().min(1 + below(self.most.min(1 << 30)));
            let bytes: Vec<u8> = self.server.outgoing.drain(..count).collect();
            if out.is_empty() && bytes.is_empty() {
                return Ok(None);
            }
            self.client.feed(&bytes);
        }
    }
    fn event(&mut self) -> Event {
        self.next().unwrap().expect("ein Ereignis")
    }
    fn enter(&mut self) {
        let host = self.server.host.public.clone();
        assert_eq!(self.event(), Event::HostKey(host));
        assert_eq!(self.next(), Ok(None));
        self.client.trust();
        assert_eq!(self.event(), Event::Ready);
        self.client.ask_methods();
        assert_eq!(self.event(), Event::Banner("Willkommen[31m, das ist nur ein Test\n".into()));
        assert!(matches!(self.event(), Event::Refused { partly: false, methods } if methods == ["publickey", "password", "keyboard-interactive"]));
    }
    fn open(&mut self) {
        self.enter();
        self.client.try_password(b"geheim");
        assert_eq!(self.event(), Event::LoggedIn);
        self.client.open();
        assert_eq!(self.event(), Event::Opened);
    }
    /// Alles bis zum Ende: Ausgabe, Fehlerausgabe, Exitcode
    fn rest(&mut self) -> (Vec<u8>, Vec<u8>, Option<u32>) {
        let (mut errors, mut code) = (vec![], None);
        loop {
            match self.event() {
                Event::Output(bytes) => {
                    self.client.taken(bytes.len());
                    self.output.extend(bytes);
                }
                Event::Errors(bytes) => {
                    self.client.taken(bytes.len());
                    errors.extend(bytes);
                }
                Event::ExitCode(value) => code = Some(value),
                Event::Closed => return (std::mem::take(&mut self.output), errors, code),
                Event::Answer(good) => assert!(good),
                Event::End => {}
                other => panic!("{other:?}"),
            }
        }
    }
}
fn all_rules() -> Vec<Rules> {
    let mut all = vec![];
    for kex in KEX {
        for strict in [true, false] {
            all.push(Rules { kex: kex.into(), strict, ..Rules::default() });
        }
    }
    for ciphers in CIPHERS {
        for macs in ["hmac-sha2-256", "hmac-sha2-256-etm@openssh.com"] {
            all.push(Rules { ciphers: ciphers.into(), macs: macs.into(), renew: Some(7), ..Rules::default() });
        }
    }
    all.push(Rules { before: "Guten Tag\r\nHinweis\n".into(), window: 5000, packet: 100, ..Rules::default() });
    all
}

#[test]
fn everything_fits() {
    for host in [ED, EC, RS] {
        for rules in all_rules() {
            for most in [7, usize::MAX] {
                let text = format!("{} {} {}", rules.kex, rules.ciphers, rules.macs);
                let mut pair = Pair::new(rules.clone(), host);
                pair.most = most;
                pair.open();
                pair.client.command("fehler 200");
                assert_eq!(pair.rest(), (b"auf Ausgabe\n".to_vec(), b"auf Fehlerausgabe\n".to_vec(), Some(200)), "{text}");
            }
        }
    }
}
/// Viel in beide Richtungen, mitten darin neue Schlüssel von beiden Seiten
#[test]
fn much_data() {
    for ciphers in CIPHERS {
        let mut pair = Pair::new(Rules { ciphers: ciphers.into(), renew: Some(50), ..Rules::default() }, ED);
        pair.open();
        pair.client.command("gross 7000000");
        pair.client.renew_now();
        let (bytes, _, code) = pair.rest();
        assert!(code == Some(0) && bytes.len() == 7_000_000 && bytes.iter().enumerate().all(|(i, &byte)| byte == (i ^ i >> 8 ^ i >> 16) as u8));
        assert_eq!(pair.server.renewed, 2);
        let mut pair = Pair::new(Rules { ciphers: ciphers.into(), renew: Some(50), ..Rules::default() }, ED);
        pair.open();
        pair.client.command("eingabe");
        assert_eq!(pair.event(), Event::Answer(true));
        let mut data = vec![0; 5_000_000];
        chance(&mut data);
        let mut at = 0;
        while at < data.len() {
            let count = pair.client.write(&data[at..]);
            at += count;
            if count == 0 {
                assert_eq!(pair.next(), Ok(None));
            }
            if at / 1_000_000 != (at - count) / 1_000_000 && pair.next() == Ok(None) {
                pair.client.renew_now();
            }
        }
        pair.client.write_end();
        let hash = base64(&<krypto::hash::Sha256 as krypto::hash::Hash>::of(&[&data]));
        assert_eq!(String::from_utf8(pair.rest().0).unwrap(), format!("5000000 {hash}\n"));
        assert!(pair.server.renewed > 5, "{}", pair.server.renewed);
    }
}
#[test]
fn renewal_by_time() {
    let mut pair = Pair::new(Rules::default(), ED);
    pair.open();
    pair.client.shell();
    for now in [0, 3_599_999, 3_600_000, 3_600_001, 7_000_000] {
        pair.client.tick(now);
        while pair.next().unwrap().is_some() {}
    }
    assert_eq!(pair.server.renewed, 2);
}
#[test]
fn passwords() {
    let mut pair = Pair::new(Rules { both: true, ..Rules::default() }, ED);
    pair.enter();
    pair.client.try_password(b"falsch");
    assert!(matches!(pair.event(), Event::Refused { partly: false, .. }));
    // Das Paket ist gleich groß, egal wie lang das Kennwort ist.
    let sizes: Vec<usize> = [&b""[..], b"x", b"geheim", &[b'x'; 100]].into_iter().map(|password| {
        pair.client.try_password(password);
        let size = pair.client.outgoing().len();
        while !matches!(pair.event(), Event::Refused { .. }) {}
        size
    }).collect();
    assert!(sizes.iter().all(|size| *size == sizes[0]), "{sizes:?}");
    pair.client.try_keyboard();
    let Event::Questions { title, text, prompts } = pair.event() else { panic!() };
    assert_eq!((&title[..], &text[..], prompts.len(), prompts[0].visible, prompts[1].visible), ("Anmeldung", "Zwei Fragen", 2, false, true));
    pair.client.answer(&[krypto::Secret::new(b"geheim"), krypto::Secret::new(b"42")]);
    assert_eq!(pair.event(), Event::LoggedIn);
}
#[test]
fn keys_open_doors() {
    for (text, password) in [(ED, ""), (EC, ""), (RS, ""), (ED_CTR, "Kennwört"), (EC_GCM, "Kennwört"), (RS_CTR, "Kennwört")] {
        let file = KeyFile::read(text).unwrap();
        assert_eq!(file.is_locked(), !password.is_empty());
        if file.is_locked() {
            for wrong in ["", "x", "Kennwort"] {
                assert_eq!(file.open(wrong.as_bytes()).err(), Some(KeyError::Password));
            }
        }
        let key = file.open(password.as_bytes()).unwrap();
        for both in [false, true] {
            let mut pair = Pair::new(Rules { key: Some(key.public.clone()), both, ..Rules::default() }, ED);
            pair.enter();
            pair.client.offer_key(&KeyFile::read(if text == ED { EC } else { ED }).unwrap().public);
            assert!(matches!(pair.event(), Event::Refused { .. }));
            pair.client.offer_key(&key.public);
            assert_eq!(pair.event(), Event::KeyWelcome);
            assert!(pair.client.try_key(&key));
            assert_eq!(matches!(pair.event(), Event::Refused { partly: true, .. }), both);
        }
    }
    // Umwandeln hilft, also steht das in der Meldung.
    assert!(matches!(KeyFile::read("-----BEGIN RSA PRIVATE KEY-----\n"), Err(KeyError::Unknown(text)) if text.contains("ssh-keygen")));
    assert!(matches!(KeyFile::read("ssh-ed25519 AAAA"), Err(KeyError::Unknown(text)) if text.contains(".pub")));
}
#[test]
fn terminal() {
    let mut pair = Pair::new(Rules::default(), ED);
    pair.open();
    pair.client.pty("xterm-256color", (104, 30));
    pair.client.shell();
    assert_eq!([pair.event(), pair.event()], [Event::Answer(true), Event::Answer(true)]);
    assert_eq!(pair.server.pty, Some(("xterm-256color".into(), 104, 30)));
    pair.client.resize((80, 25));
    pair.client.write(b"ab\x03\x04");
    let (text, _, code) = pair.rest();
    assert_eq!((String::from_utf8(text).unwrap(), code), ("Hallo\r\n$ [80 x 25]ab^C\r\n$ ".into(), Some(7)));
}

struct Pipe(Pair);
#[derive(Debug, PartialEq)]
struct Lost(Error);
impl From<Error> for Lost {
    fn from(error: Error) -> Self {
        Lost(error)
    }
}
impl Link for Pipe {
    type Error = Lost;
    fn send(&mut self, mut bytes: &[u8]) -> std::result::Result<(), Lost> {
        while !bytes.is_empty() {
            let count = self.0.client.write(bytes);
            bytes = &bytes[count..];
            if count == 0 {
                match self.0.next()? {
                    Some(Event::Output(bytes)) => self.0.output.extend(bytes),
                    None => {}
                    other => panic!("{other:?}"),
                }
            }
        }
        Ok(())
    }
    fn receive(&mut self) -> std::result::Result<Vec<u8>, Lost> {
        if self.0.output.is_empty() && !self.0.over {
            match self.0.next()? {
                Some(Event::Output(bytes)) => self.0.output.extend(bytes),
                Some(Event::End | Event::ExitCode(_) | Event::Closed) | None => self.0.over = true,
                other => panic!("{other:?}"),
            }
        }
        self.0.client.taken(self.0.output.len());
        Ok(std::mem::take(&mut self.0.output))
    }
}
fn files(rules: Rules) -> Sftp<Pipe> {
    let mut pair = Pair::new(rules, ED);
    pair.open();
    pair.client.subsystem("sftp");
    assert_eq!(pair.event(), Event::Answer(true));
    Sftp::start(Pipe(pair)).unwrap()
}
#[test]
fn both_directions() {
    for rules in [Rules::default(), Rules { piece: 1000, ..Rules::default() }, Rules { packet: 777, window: 9999, renew: Some(100), ..Rules::default() }] {
        let mut sftp = files(rules);
        sftp.make_folder(b"Ordner").unwrap();
        assert!(matches!(sftp.make_folder(b"Ordner"), Err(Trouble::Refused(4, _))));
        for size in [0, 1, 32767, 32768, 32769, 300_001] {
            let mut data = vec![0; size];
            chance(&mut data);
            let name = format!("Ordner/Größe {size}");
            let handle = sftp.create(name.as_bytes()).unwrap();
            let mut at = 0;
            sftp.upload(&handle, |buffer| {
                // Auch halbe Stücke kommen vor.
                let count = buffer.len().min(data.len() - at).min(1 + below(40000));
                buffer[..count].copy_from_slice(&data[at..at + count]);
                at += count;
                Ok(count)
            }).unwrap();
            sftp.set_times(&handle, [1, 2]).unwrap();
            sftp.close(&handle).unwrap();
            assert_eq!(sftp.link.0.server.files[&name], Node::File(data.clone()));
            assert_eq!(sftp.attributes(&name).unwrap().unwrap().size, Some(size as u64));
            let (handle, mut got) = (sftp.open(name.as_bytes()).unwrap(), vec![]);
            sftp.download(&handle, |bytes| {
                got.extend_from_slice(bytes);
                Ok(())
            }).unwrap();
            assert!(got == data);
            // Bricht einer mittendrin ab, geht es danach trotzdem weiter.
            if size > 40000 {
                let mut left = 1;
                let stopped = sftp.download(&handle, |_| if left == 0 { Err(112) } else { left -= 1; Ok(()) });
                assert_eq!(stopped, Err(Trouble::Local(112)));
                let mut left = 2;
                assert_eq!(sftp.upload(&handle, |buffer| if left == 0 { Err(5) } else { left -= 1; Ok(buffer.len()) }), Err(Trouble::Local(5)));
                sftp.link.0.server.files.insert(name, Node::File(data));
            }
            sftp.close(&handle).unwrap();
        }
        let names: Vec<_> = sftp.list(b"Ordner").unwrap().into_iter().map(|entry| (String::from_utf8(entry.name).unwrap(), entry.attributes.is_file())).collect();
        assert!(names.len() == 6 && names.iter().all(|(name, file)| name.starts_with("Größe") && *file));
        assert!(sftp.attributes("Ordner").unwrap().unwrap().is_folder() && sftp.attributes("nichts").unwrap().is_none());
        assert!(matches!(sftp.open(b"nichts"), Err(Trouble::Refused(NO_SUCH_FILE, _))) && matches!(sftp.list(b"nichts"), Err(Trouble::Refused(NO_SUCH_FILE, _))));
    }
}
#[test]
fn names_from_the_server() {
    for good in ["a", "Größe.txt", ".bashrc", "a b", "..a", "a..b", "COM", "COM10", "Console", "日本"] {
        assert_eq!(safe_name(good.as_bytes()), Some(good));
    }
    for bad in ["", ".", "..", "../x", "a/b", "a\\b", "..\\x", "C:", "a:b", "x.", "x ", "a\0", "a\nb", "CON", "con.txt", "nul", "Com1.x", "lpt9", "COM¹", "aux .txt", "a*", "a?", "a|b", "\"", &"x".repeat(256)] {
        assert_eq!(safe_name(bad.as_bytes()), None, "{bad:?}");
    }
    assert_eq!(safe_name(&[0xff]), None);
}

#[test]
fn known_hosts() {
    let key = |text: &str| KeyFile::read(text).unwrap().public;
    let (ed, ec) = (key(ED), key(EC));
    let other = key(ED_CTR);
    let place = known::place("NyuOS.test", 2222);
    assert_eq!((&place[..], &known::place("A.test", 22)[..]), ("[nyuos.test]:2222", "a.test"));
    let line = known::entry(&place, &ed);
    let check = |text: &str, key: &Public| known::check(text, &place, key);
    assert_eq!(check("", &ed), Verdict::New);
    assert_eq!(check(&line, &ed), Verdict::Known);
    assert_eq!(check(&format!("# Hinweis\n\n{line}"), &other), Verdict::Changed(3));
    assert_eq!(check(&line, &ec), Verdict::OtherKind(1));
    assert_eq!(known::check(&line, "nyuos.test", &ed), Verdict::New);
    assert_eq!(check(&format!("{line}{}", known::entry(&place, &other)), &other), Verdict::Known);
    assert_eq!(check(&format!("{line}@revoked * {}", line.split_once(' ').unwrap().1), &ed), Verdict::Revoked(2));
    assert_eq!(check(&format!("@cert-authority * {}", line.split_once(' ').unwrap().1), &ed), Verdict::New);
    assert_eq!(known::kinds(&format!("{line}kaputt\n{place} ssh-ed25519 !!!\n"), &place), [ED25519]);
    // Von `ssh-keygen -H` gehasht
    let hashed = include_str!("../pruef/gehasht");
    assert_eq!(known::check(hashed, "nyuos.test", &ed), Verdict::Known);
    assert_eq!(check(hashed, &ed), Verdict::Known);
    assert_eq!(known::check(hashed, "anders.test", &ed), Verdict::New);
    // Was schon bekannt ist, wird zuerst verlangt.
    let mut client = Client::new(chance, "mia", &[P256]);
    let offer = String::from_utf8_lossy(client.outgoing()).into_owned();
    assert!(offer.find("ecdsa-sha2-nistp256").unwrap() < offer.find("ssh-ed25519").unwrap());
}

/// Was der Server falsch machen kann. Nichts davon darf durchgehen.
#[test]
fn wrong_servers() {
    // Nichts gemeinsam, auch nichts Veraltetes
    for (rules, what) in [(Rules { kex: "diffie-hellman-group14-sha1".into(), ..Rules::default() }, "den Schlüsselaustausch"),
        (Rules { ciphers: "aes128-cbc,3des-cbc,aes192-ctr".into(), ..Rules::default() }, "die Verschlüsselung"),
        (Rules { ciphers: "aes128-ctr".into(), macs: "hmac-sha1".into(), ..Rules::default() }, "die Prüfsumme")] {
        assert!(matches!(Pair::new(rules, ED).next(), Err(Error::NoMatch(found, _)) if found == what));
    }
    // Terrapin: Vor den neuen Schlüsseln schmuggelt jemand ein Paket hinein.
    for strict in [true, false] {
        let mut pair = Pair::new(Rules { strict, ..Rules::default() }, ED);
        pair.server.outgoing.clear();
        pair.server.outgoing.extend(b"SSH-2.0-Testserver\r\n");
        pair.server.write.number = 0;
        pair.server.send(&[code::IGNORE, 0, 0, 0, 0]);
        pair.server.offer();
        let result = pair.next();
        assert_eq!(result.is_err(), strict, "{result:?}");
        // Dasselbe nach der Liste
        let mut pair = Pair::new(Rules { strict, ..Rules::default() }, ED);
        pair.server.send(&[code::IGNORE, 0, 0, 0, 0]);
        assert_eq!(pair.next().is_err(), strict);
    }
    // Vor der Verschlüsselung darf der Server nichts weiter sagen.
    for packet in [&[code::EXT_INFO, 0, 0, 0, 0][..], &[6, 0, 0, 0, 0], &[52], &[code::NEWKEYS], &[90, 0, 0, 0, 0], &[code::ECDH_REPLY, 0]] {
        for strict in [true, false] {
            let mut pair = Pair::new(Rules { strict, ..Rules::default() }, ED);
            pair.server.send(packet);
            let mut result = pair.next();
            if matches!(result, Ok(Some(Event::HostKey(_)))) {
                pair.client.trust();
                result = pair.next();
            }
            assert!(result.is_err() || packet[0] == 6 && !strict, "{packet:?} {result:?}");
        }
    }
    // Anderer Schlüssel beim zweiten Austausch
    let mut pair = Pair::new(Rules::default(), ED);
    pair.open();
    pair.server.host = KeyFile::read(ED_CTR).unwrap().open("Kennwört".as_bytes()).unwrap();
    pair.client.renew_now();
    assert_eq!(pair.next(), Err(Error::OtherKey));
    // Der Server zeigt einen Schlüssel, den er nicht hat.
    let mut pair = Pair::new(Rules::default(), ED);
    pair.server.host.public = KeyFile::read(ED_CTR).unwrap().public;
    assert_eq!(pair.next(), Err(Error::WrongSignature));
    // Angemeldet, ohne dass jemand gefragt hat
    let mut pair = Pair::new(Rules::default(), ED);
    assert!(matches!(pair.event(), Event::HostKey(_)));
    pair.client.trust();
    assert_eq!(pair.event(), Event::Ready);
    pair.server.send(&[52]);
    assert!(pair.next().is_err());
    // Mehr Daten, als ins Fenster passen, und Nachrichten für fremde Kanäle
    let mut pair = Pair::new(Rules::default(), ED);
    pair.open();
    let mut packet = vec![94, 0, 0, 0, 0];
    packet.string(&[0; 32768]);
    let result = (0..100).find_map(|_| {
        pair.server.send(&packet);
        pair.next().err()
    });
    assert_eq!(result, Some(Error::Broken("mehr Daten als erlaubt")));
    for packet in [&[94, 0, 0, 0, 1, 0, 0, 0, 0][..], &[93, 0, 0, 0, 0, 255, 255, 255, 255], &[99, 0, 0, 0, 0], &[91, 0, 0, 0, 0], &[200], &[94, 0, 0, 0, 0, 255, 255, 255, 255]] {
        let mut pair = Pair::new(Rules::default(), ED);
        pair.open();
        pair.server.send(packet);
        assert!(pair.next().is_err(), "{packet:?}");
    }
    // Weiterleitungen lehnt der Client ab, die Sitzung geht weiter.
    let mut pair = Pair::new(Rules::default(), ED);
    pair.open();
    let mut packet = vec![90];
    packet.string(b"auth-agent@openssh.com");
    [9, 1000, 1000].into_iter().for_each(|number| packet.number(number));
    pair.server.send(&packet);
    pair.client.command("echo weiter");
    assert_eq!(pair.rest().0, b"weiter\n");
}
/// Ein umgedrehtes Bit fällt überall auf, sobald verschlüsselt wird. Davor ändert es die Prüfsumme über den Austausch.
#[test]
fn flipped_bits() {
    for ciphers in CIPHERS {
        for macs in ["hmac-sha2-256", "hmac-sha2-256-etm@openssh.com"] {
            for _ in 0..150 {
                let mut pair = Pair::new(Rules { ciphers: ciphers.into(), macs: macs.into(), ..Rules::default() }, ED);
                pair.open();
                pair.client.command("gross 3000");
                let out = std::mem::take(pair.client.outgoing());
                pair.server.feed(&out);
                let mut bytes = std::mem::take(&mut pair.server.outgoing);
                let at = below(bytes.len());
                bytes[at] ^= 1 << below(8);
                pair.client.feed(&bytes);
                // Eine zu große Länge wartet auf mehr. Es kommt aber nie etwas Falsches heraus.
                let mut got = vec![];
                let error = loop {
                    match pair.client.next() {
                        Ok(Some(Event::Output(bytes))) => got.extend(bytes),
                        Ok(Some(_)) => {}
                        Ok(None) => break None,
                        Err(error) => break Some(error),
                    }
                };
                assert!(got.iter().enumerate().all(|(i, &byte)| byte == (i ^ i >> 8 ^ i >> 16) as u8));
                if error.is_none() {
                    pair.client.feed(&[0; 300_000]);
                    assert!(pair.client.next().is_err());
                }
            }
        }
    }
    let mut caught = 0;
    for _ in 0..300 {
        let mut pair = Pair::new(Rules::default(), ED);
        let out = std::mem::take(pair.client.outgoing());
        pair.server.feed(&out);
        let count = pair.server.outgoing.len();
        pair.server.outgoing[below(count)] ^= 1 << below(8);
        caught += u32::from(!matches!(pair.next(), Ok(Some(Event::HostKey(_)))));
    }
    // Nur das Auffüllen am Ende der Pakete ist noch nicht geschützt.
    assert!(caught > 270, "{caught}");
}
/// Unsinn an jeder Stelle: Es darf nichts abstürzen und nichts hängen.
#[test]
fn nonsense() {
    let noise = |most: usize| {
        let mut bytes = vec![0; below(most) + 1];
        chance(&mut bytes);
        bytes
    };
    for i in 0..3000 {
        let mut client = Client::new(chance, "mia", &[]);
        let mut bytes = if i % 2 == 0 { b"SSH-2.0-x\r\n".to_vec() } else { vec![] };
        if i % 4 == 0 {
            // Ein Paket mit richtiger Länge und Unsinn darin
            let mut way = Way::START;
            assert!(matches!(way.cipher, Cipher::None));
            for _ in 0..3 {
                let mut inside = noise(300);
                inside[0] = [1, 2, 3, 4, 7, 20, 21, 31, 60][below(9)];
                way.seal(&inside, &mut bytes, chance);
            }
        }
        bytes.extend(noise(3000));
        client.feed(&bytes);
        while let Ok(Some(_)) = client.next() {}
    }
    // Nach dem Anmelden: echte Nachrichten, irgendwo verändert, gekürzt oder ganz erfunden
    let mut samples: Vec<Vec<u8>> = vec![vec![94, 0, 0, 0, 0, 0, 0, 0, 2, 1, 2], vec![95, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 9], vec![93, 0, 0, 0, 0, 0, 0, 1, 0], vec![96, 0, 0, 0, 0],
        vec![97, 0, 0, 0, 0], vec![82], vec![80, 0, 0, 0, 1, 65, 1], vec![7, 0, 0, 0, 1, 0, 0, 0, 1, 65, 0, 0, 0, 1, 66]];
    for name in ["exit-status", "exit-signal", "was"] {
        let mut out = vec![98, 0, 0, 0, 0];
        out.string(name.as_bytes());
        out.raw(&[1, 0, 0, 0, 4, 1, 2, 3, 4]);
        samples.push(out);
    }
    for _ in 0..1500 {
        let mut pair = Pair::new(Rules::default(), ED);
        if below(2) == 0 { pair.open() } else { pair.enter() }
        for _ in 0..below(8) + 1 {
            let mut packet = samples[below(samples.len())].clone();
            match below(4) {
                0 => packet = noise(200),
                1 => packet.truncate(below(packet.len()) + 1),
                2 => {
                    let at = below(packet.len());
                    packet[at] = noise(1)[0];
                }
                _ => {}
            }
            pair.server.send(&packet);
        }
        let out = std::mem::take(&mut pair.server.outgoing);
        pair.client.feed(&out);
        while let Ok(Some(_)) = pair.client.next() {}
        assert!(pair.client.outgoing().len() < 1 << 20);
    }
    // Schlüsseldateien, `known_hosts` und Texte
    let blob = from_base64(ED_CTR.split("KEY-----").nth(1).unwrap().split("-----END").next().unwrap().trim()).unwrap();
    for _ in 0..20_000 {
        let mut bytes = blob.to_vec();
        for _ in 0..below(4) + 1 {
            let at = below(bytes.len());
            bytes[at] = noise(1)[0];
        }
        bytes.truncate(if below(3) == 0 { below(bytes.len()) } else { bytes.len() });
        let _ = KeyFile::read(&format!("-----BEGIN OPENSSH PRIVATE KEY-----\n{}\n-----END OPENSSH PRIVATE KEY-----", padded_base64(&bytes)));
        let _ = Public::read(&noise(100));
        let line: String = noise(100).into_iter().map(|byte| ['|', '1', ' ', '@', '*', '!', ',', '\n', 'a', '=', 'ä'][byte as usize % 11]).collect();
        let _ = known::check(&line, "a", &KeyFile::read(ED).unwrap().public);
        clean(&noise(100));
    }
    assert_eq!(clean("a\u{1b}[2J\u{202e}b\r\n\tü".as_bytes()), "a[2Jb\n\tü");
}
/// Antworten auf SFTP: erfunden, verändert, gekürzt
#[test]
fn nonsense_from_sftp() {
    struct Liar(Vec<Vec<u8>>, u32);
    impl Link for Liar {
        type Error = Lost;
        fn send(&mut self, bytes: &[u8]) -> std::result::Result<(), Lost> {
            self.1 = u32::from_be_bytes(bytes[5..9].try_into().unwrap());
            Ok(())
        }
        fn receive(&mut self) -> std::result::Result<Vec<u8>, Lost> {
            let mut answer = self.0.pop().unwrap_or_default();
            // Meistens stimmt die Nummer, sonst käme der Unsinn nie weit.
            if answer.len() > 9 && below(8) > 0 {
                answer[5..9].copy_from_slice(&self.1.to_be_bytes());
            }
            Ok(answer)
        }
    }
    for _ in 0..30_000 {
        let mut answers: Vec<Vec<u8>> = (0..below(10)).map(|_| {
            let mut out = vec![0, 0, 0, 0, [101, 102, 103, 104, 105][below(5)]];
            out.number(1);
            (0..below(12)).for_each(|_| match below(3) {
                0 => out.number(below(3) as u32),
                1 => out.string(b"abc"),
                _ => out.number(u32::MAX >> below(32)),
            });
            let length = out.len() as u32 - if below(20) == 0 { below(5) as u32 } else { 4 };
            out[..4].copy_from_slice(&length.to_be_bytes());
            out
        }).collect();
        answers.push(vec![0, 0, 0, 5, 2, 0, 0, 0, 3]);
        let Ok(mut sftp) = Sftp::start(Liar(answers, 0)) else { panic!() };
        match below(4) {
            0 => drop(sftp.list(b"x")),
            1 => drop(sftp.attributes("x")),
            2 => drop(sftp.download(b"x", |bytes| if bytes.len() > 32768 { panic!() } else { Ok(()) })),
            _ => drop(sftp.upload(b"x", |buffer| Ok(below(buffer.len())))),
        }
    }
}
#[test]
fn numbers() {
    for (bytes, wanted) in [(&[][..], &[0, 0, 0, 0][..]), (&[0, 0], &[0, 0, 0, 0]), (&[0, 1], &[0, 0, 0, 1, 1]), (&[128], &[0, 0, 0, 2, 0, 128])] {
        let mut out = vec![];
        out.big(bytes);
        assert_eq!(out, wanted);
    }
    for wrong in [&[0, 0, 0, 1, 128][..], &[0, 0, 0, 1, 0], &[0, 0, 0, 2, 0, 1], &[0, 0, 0, 2, 1]] {
        assert!(Reader(wrong).big().is_err());
    }
    for length in 0..50 {
        let mut bytes = vec![0; length];
        chance(&mut bytes);
        assert!(from_base64(&base64(&bytes)).unwrap()[..] == bytes && from_base64(&padded_base64(&bytes)).unwrap()[..] == bytes);
    }
    assert!(from_base64("A").is_none() && from_base64("AB").is_none() && from_base64("A-==").is_none());
}
