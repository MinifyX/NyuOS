// SPDX-License-Identifier: GPL-2.0-or-later
//! Gegen `gegensmb.py`, einen Server, der alles selbst rechnet. Er läuft dabei nur auf 127.0.0.1.
use super::*;
use std::{io::{BufRead, BufReader, Read, Write}, net::TcpStream, process::{Child, Command as Program, Stdio}, time::Duration};

struct Server {
    program: Child,
    port: u16,
}
impl Server {
    fn start(dialect: u16, cipher: u8, lie: &str) -> Self {
        let place = concat!(env!("CARGO_MANIFEST_DIR"), "/../gegensmb.py");
        let mut program = Program::new("python").args(["-X", "utf8", place, &format!("{dialect:x}"), &cipher.to_string(), lie]).stdout(Stdio::piped()).spawn().expect("Python fehlt");
        let mut line = String::new();
        BufReader::new(program.stdout.take().unwrap()).read_line(&mut line).unwrap();
        Server { program, port: line.trim().parse().unwrap() }
    }
    fn try_as(&self, user: &str, password: &str) -> Result<Client<Line>, Error> {
        let line = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        line.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        // Zufall braucht hier niemand, nur Verschiedenes.
        let mut state = 7u8;
        let mut random = |bytes: &mut [u8]| bytes.iter_mut().for_each(|byte| {
            state = state.wrapping_mul(29).wrapping_add(13);
            *byte = state;
        });
        Client::connect(Line(line), "nas", &Login { user, domain: "", password }, 133_000_000_000_000_000, &mut random)
    }
    fn connect(&self) -> Result<Client<Line>, Error> {
        self.try_as("Nutzer", "Käsekuchen 7")
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}
struct Line(TcpStream);
impl Wire for Line {
    fn send(&mut self, bytes: &[u8]) -> bool {
        self.0.write_all(bytes).is_ok()
    }
    fn receive(&mut self, into: &mut [u8]) -> bool {
        self.0.read_exact(into).is_ok()
    }
}
fn path(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
const ALL: u32 = 0x1f_01ff;
const LOOK: Open = Open { access: 0x12_0089, attributes: 0, share: 7, disposition: 1, options: 0 };
const NEW: Open = Open { access: ALL, attributes: 0, share: 7, disposition: 2, options: 0x40 };
const FOLDER: Open = Open { options: 1, ..LOOK };

fn use_files(client: &mut Client<Line>) {
    let tree = client.tree("Daten").unwrap();
    assert_eq!(client.tree("DATEN"), Ok(tree));
    assert_eq!(client.tree("Fehlt"), Err(Error::Status(0xc000_00cc)));
    // Lesen, auch Großes in Stücken
    let opened = client.open(tree, &path("liesmich.TXT"), &LOOK).unwrap();
    assert_eq!((opened.action, opened.info.size, opened.info.attributes), (1, 13, 0x20));
    assert_eq!(client.read(opened.file, 0, 1000).unwrap(), b"Hallo vom NAS");
    assert_eq!(client.read(opened.file, 13, 1000).unwrap(), b"");
    assert!(client.write(opened.file, 0, b"x").is_err() && opened.info.times[2] > 130_000_000_000_000_000);
    client.close(opened.file).unwrap();
    assert!(client.read(opened.file, 0, 1).is_err());
    let song = client.open(tree, &path(r"Musik\Lied.bin"), &LOOK).unwrap();
    let mut whole = Vec::new();
    loop {
        let next = client.read(song.file, whole.len() as u64, 1 << 24).unwrap();
        if next.is_empty() { break }
        whole.extend(next);
    }
    assert!(whole.len() == 200_000 && whole.iter().enumerate().all(|(i, &byte)| byte as usize == i * i % 251));
    client.close(song.file).unwrap();
    // Schreiben
    let new = client.open(tree, &path("Neu ü.txt"), &NEW).unwrap();
    assert_eq!(new.action, 2);
    let text: Vec<u8> = (0..300_000u32).map(|i| (i % 253) as u8).collect();
    let mut done = 0;
    while done < text.len() {
        done += client.write(new.file, done as u64, &text[done..]).unwrap() as usize;
    }
    client.flush(new.file).unwrap();
    assert_eq!(client.info(new.file).unwrap().size, 300_000);
    client.set_size(new.file, 5).unwrap();
    assert_eq!(client.read(new.file, 0, 100).unwrap(), &text[..5]);
    client.change(new.file, [0, 0, 5_000_000_000, 0], 3).unwrap();
    let info = client.info(new.file).unwrap();
    assert!(info.times[2] == 5_000_000_000 && info.attributes == 3 && info.times[0] == new.info.times[0]);
    assert_eq!(client.open(tree, &path("neu Ü.txt"), &Open { share: 0, ..LOOK }).err(), Some(Error::Status(0xc000_0043)));
    // Sperren gelten gegen andere.
    let other = client.open(tree, &path("Neu ü.txt"), &LOOK).unwrap();
    client.lock(new.file, 1, 2, Some(true)).unwrap();
    assert_eq!(client.lock(other.file, 2, 5, Some(false)), Err(Error::Status(0xc000_0055)));
    client.lock(new.file, 1, 2, None).unwrap();
    client.lock(other.file, 2, 5, Some(false)).unwrap();
    client.close(other.file).unwrap();
    // Umbenennen, verschieben, löschen
    client.rename(new.file, &path(r"Musik\Alt.txt"), false).unwrap();
    client.close(new.file).unwrap();
    assert_eq!(client.open(tree, &path("Neu ü.txt"), &LOOK).err(), Some(Error::Status(0xc000_0034)));
    let old = client.open(tree, &path(r"Musik\Alt.txt"), &Open { access: ALL, ..LOOK }).unwrap();
    assert_eq!(client.rename(old.file, &path("Liesmich.txt"), false), Err(Error::Status(0xc000_0035)));
    client.set_delete(old.file, true).unwrap();
    client.close(old.file).unwrap();
    assert!(client.open(tree, &path(r"Musik\Alt.txt"), &LOOK).is_err());
    // Ordner
    let many = client.open(tree, &path("Viele"), &FOLDER).unwrap();
    for _ in 0..2 {
        let (mut names, mut first) = (Vec::new(), true);
        loop {
            let found = client.list(many.file, core::mem::take(&mut first)).unwrap();
            if found.is_empty() { break }
            names.extend(found.into_iter().map(|found| String::from_utf16(&found.name).unwrap()));
        }
        assert!(names.len() == 702 && names[..2] == [".", ".."] && names[701].starts_with("Datei 699"));
    }
    assert_eq!(client.space(many.file).unwrap(), (1 << 20, 1 << 18, 8, 512));
    assert_eq!(client.label(many.file).unwrap(), (0x1234_abcd, path("Platte im Keller")));
    client.close(many.file).unwrap();
    let shares = client.shares().unwrap();
    let names: Vec<_> = shares.iter().map(|share| (&share.name[..], &share.about[..], share.kind)).collect();
    assert_eq!(names, [("Daten", "Fotos und mehr", 0), ("Archiv", "", 0), ("Gäste", "", 0), ("Geheim$", "", 0), ("IPC$", "", 0x8000_0003)]);
    client.leave("daten").unwrap();
    assert!(client.open(tree, &[], &FOLDER).is_err());
    client.logoff().unwrap();
}
#[test]
fn every_dialect() {
    for (dialect, cipher, sealed) in [(0x210, 0, false), (0x300, 0, false), (0x300, 1, true), (0x302, 1, true), (0x311, 0, false), (0x311, 1, true), (0x311, 2, true), (0x311, 3, true), (0x311, 4, true)] {
        let server = Server::start(dialect, cipher, "");
        let mut client = server.connect().unwrap_or_else(|error| panic!("{dialect:x} mit {cipher}: {error:?}"));
        assert_eq!((client.dialect(), client.is_sealed()), (dialect, sealed));
        use_files(&mut client);
    }
}
#[test]
fn wrong_people() {
    let server = Server::start(0x311, 2, "");
    for (user, password) in [("Nutzer", "käsekuchen 7"), ("Nutzer", ""), ("Maxi", "Käsekuchen 7")] {
        assert_eq!(server.try_as(user, password).err(), Some(Error::Status(0xc000_006d)));
    }
    server.connect().unwrap();
}
/// Ein Server, der lügt, und jemand, der unterwegs etwas verändert
#[test]
fn liars() {
    assert_eq!(Server::start(0x202, 0, "").connect().err(), Some(Error::Old));
    for dialect in [0x210, 0x300, 0x311] {
        assert_eq!(Server::start(dialect, 0, "gast").connect().err(), Some(Error::Guest), "{dialect:x}");
        assert_eq!(Server::start(dialect, 0, "falscher Schlüssel").connect().err(), Some(Error::Forged), "{dialect:x}");
        let server = Server::start(dialect, 0, "stumm");
        let broken = server.connect().and_then(|mut client| client.tree("Daten"));
        assert_eq!(broken, Err(Error::Lost), "{dialect:x}");
    }
    assert_eq!(Server::start(0x300, 1, "herabgestuft").connect().err(), Some(Error::Forged));
    for (dialect, cipher) in [(0x210, 0), (0x302, 1), (0x311, 0), (0x311, 1), (0x311, 2)] {
        let server = Server::start(dialect, cipher, "verändert");
        let broken = server.connect().and_then(|mut client| client.tree("Daten"));
        assert_eq!(broken, Err(Error::Forged), "{dialect:x} mit {cipher}");
    }
}
/// Ein Name mit Schrägstrichen käme sonst beim Kopieren aus dem Ordner heraus.
#[test]
fn bad_names() {
    let server = Server::start(0x311, 2, "böser Name");
    let mut client = server.connect().unwrap();
    assert_eq!([client.can_write("Archiv"), client.can_write("Gäste")], [Ok(true), Ok(false)]);
    let tree = client.tree("Archiv").unwrap();
    let root = client.open(tree, &[], &FOLDER).unwrap();
    let names: Vec<_> = client.list(root.file, true).unwrap().into_iter().map(|found| String::from_utf16(&found.name).unwrap()).collect();
    assert_eq!(names, [".", ".."]);
}
