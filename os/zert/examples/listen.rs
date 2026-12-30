// SPDX-License-Identifier: GPL-2.0-or-later
//! Prüft die Listen von Microsoft und schreibt daraus `aussteller.bin` und `gesperrt.bin`: listen AUTHROOT.STL DISALLOWEDCERT.STL ORDNER-MIT-CRT ZIEL
use std::{env, fs, path::Path, time::{SystemTime, UNIX_EPOCH}};
use zert::lists::{authorities, blocked, ANCHOR};

fn main() {
    let all: Vec<String> = env::args().skip(1).collect();
    let [roots, bad, folder, target] = &all[..] else { panic!("vier Angaben") };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let certificates: Vec<Vec<u8>> = fs::read_dir(folder).unwrap().map(|file| fs::read(file.unwrap().path()).unwrap()).collect();
    let more: Vec<&[u8]> = certificates.iter().map(|one| &one[..]).collect();
    let roots = authorities(&fs::read(roots).unwrap(), &[], &more, ANCHOR, now).expect("Liste der Aussteller gilt nicht");
    let bad = blocked(&fs::read(bad).unwrap(), &[], ANCHOR, now).expect("Sperrliste gilt nicht");
    fs::write(Path::new(target).join("aussteller.bin"), &roots).unwrap();
    fs::write(Path::new(target).join("gesperrt.bin"), &bad).unwrap();
    println!("{} und {} Bytes", roots.len(), bad.len());
}
