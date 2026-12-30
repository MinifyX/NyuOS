// SPDX-License-Identifier: GPL-2.0-or-later
//! Wer hat ein Programm unterschrieben? Das Prüfen selbst macht `zert`, hier wird die Datei stückweise dafür gelesen.
use crate::{desktop::notice::plain, fat, pe::{self, Source}, resource, revocation, time::{SystemTime, SECOND}};
use alloc::{string::String, vec::Vec};
use krypto::hash::{Hash, Sha256, Sha384, Sha512};
use zert::{revoked::{worst, State}, Fault, Kind, Layout, Roots};

const ROOTS: &str = r"C:\Windows\Stammzertifikate.bin";
/// Nur für Programme
const PROGRAM_ROOTS: &str = r"C:\Windows\Programmzertifikate.bin";
/// Nur für Zeitstempel
const STAMP_ROOTS: &str = r"C:\Windows\Zeitstempelzertifikate.bin";
/// Größere prüfen wir nicht, das dauerte zu lange.
const LARGEST: u64 = 2 << 30;
/// Von 1601 bis 1970
const SECONDS_TO_1970: u64 = 11_644_473_600;

/// Der bestätigte Name, oder warum es keinen gibt
pub fn signer(file: &dyn Source) -> Result<String, &'static str> {
    if !resource::is_signed(file) {
        return Err("Niemand hat dieses Programm unterschrieben.");
    }
    check(file).map(|name| plain(&name)).map_err(|fault| match fault {
        Fault::Unknown => "NyuOS kennt niemanden, der den Hersteller dieses Programms bestätigt.",
        Fault::Expired | Fault::Early => "Die Unterschrift dieses Programms gilt nicht mehr oder noch nicht.",
        Fault::Purpose | Fault::Forbidden | Fault::Name => "Die Unterschrift dieses Programms ist nicht für Programme gedacht.",
        Fault::Revoked => "Der Aussteller hat das Zertifikat zurückgezogen, mit dem dieses Programm unterschrieben ist. Vielleicht wurde es gestohlen.",
        Fault::Broken => "Die Unterschrift dieses Programms passt nicht dazu. Vielleicht hat es jemand verändert.",
    })
}
fn check(file: &dyn Source) -> Result<String, Fault> {
    let head = pe::head(file).map_err(|_| Fault::Broken)?;
    let size = usize::try_from(file.size()).ok().filter(|_| file.size() <= LARGEST).ok_or(Fault::Broken)?;
    let layout = Layout::read(&head, size).ok_or(Fault::Broken)?;
    let mut table = Vec::new();
    table.try_reserve_exact(layout.signature.len()).map_err(|_| Fault::Broken)?;
    file.read(layout.signature.start as u64, layout.signature.len() as u64, &mut |bytes| {
        table.extend_from_slice(bytes);
        Ok(())
    }).map_err(|_| Fault::Broken)?;
    let load = |name: &str| fat::open(&name.encode_utf16().collect::<Vec<_>>()).and_then(|file| file.load());
    let roots = Roots::new(load(ROOTS).map_err(|_| Fault::Unknown)?).with_programs(&load(PROGRAM_ROOTS).unwrap_or_default())
        .with_stamps(load(STAMP_ROOTS).unwrap_or_default());
    let now = (SystemTime::now().0 / 10_000_000).saturating_sub(SECONDS_TO_1970);
    let mut digest = |kind| match kind {
        Kind::Sha256 => sum::<Sha256>(file, &layout),
        Kind::Sha384 => sum::<Sha384>(file, &layout),
        Kind::Sha512 => sum::<Sha512>(file, &layout),
        Kind::Sha1 | Kind::Md5Sha1 => None,
    };
    zert::signer_of(&table, &mut digest, &roots, now, &mut revoked)
}
/// Ohne Antwort bleibt es beim Namen: Den bestätigt der Aussteller ja, und ohne Netz wäre sonst jedes Programm verdächtig.
fn revoked(path: &[Vec<u8>]) -> State {
    let is_listed = path.iter().rev().skip(1).any(|raw| zert::Certificate::read(raw).is_ok_and(|one| one.is_listed()));
    if !is_listed {
        return State::Unnamed;
    }
    let path: Vec<&[u8]> = path.iter().map(|one| &one[..]).collect();
    let states: Vec<_> = revocation::check(None, &path, 4 * SECOND).iter().map(|answer| answer.state).collect();
    worst(&states)
}
fn sum<H: Hash>(file: &dyn Source, layout: &Layout) -> Option<Vec<u8>> {
    let mut hash = H::default();
    for part in &layout.parts {
        file.read(part.start as u64, part.len() as u64, &mut |bytes| {
            hash.add(bytes);
            Ok(())
        }).ok()?;
    }
    Some(hash.finish().as_ref().to_vec())
}

/// Sobald ein Programm im Netz nach zurückgezogenen Zertifikaten gefragt hat, tut es auch der Kernel.
#[cfg(feature = "selftest")]
pub fn test_revoked() {
    while !revocation::has_asked() {
        crate::scheduler::sleep_until(crate::time::now() + SECOND);
    }
    for (file, is_good) in [("gut", true), ("gesperrt", false), ("vorher", true), ("nachher", false)] {
        let found = signer(&crate::selftest::disk::open(&alloc::format!(r"C:\Test\widerruf-{file}.exe")).unwrap());
        assert!(if is_good { found.as_deref() == Ok("Beispiel GmbH") } else { found.as_ref().is_err_and(|text| text.contains("zurückgezogen")) }, "{file}: {found:?}");
    }
    crate::println!("Unterschriften im Netz: OK");
}
#[cfg(feature = "selftest")]
pub fn test() {
    let name = |name: &str| signer(&crate::selftest::disk::open(name).unwrap());
    assert!(name(r"C:\Test\unterschrieben.exe").as_deref() == Ok("Beispiel GmbH"), "{:?}", name(r"C:\Test\unterschrieben.exe"));
    for (file, wanted) in [("veraendert", "passt nicht"), ("abgelaufen", "gilt nicht mehr"), ("fremd", "nicht für Programme"), ("verlangt", "Niemand hat")] {
        let found = name(&alloc::format!(r"C:\Test\{file}.exe"));
        assert!(found.as_ref().is_err_and(|text| text.contains(wanted)), "{file}: {found:?}");
    }
}
