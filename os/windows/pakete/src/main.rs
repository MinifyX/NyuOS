// SPDX-License-Identifier: GPL-2.0-or-later
//! `paketdienst.exe` sieht sich Pakete an, installiert und entfernt Pakete (MSIX) für den Kernel, siehe dort `packages`. Archive und Zertifikate liest so nie der Kernel selbst.
//!
//! Nur der Kernel startet es, und zwar im Namen des Systems: Niemand sonst darf in den Ordner der Pakete schreiben. Ins Netz darf es nicht. Aus
//! einem Paket führt es nichts aus. Der Auftrag kommt über die Eingabe, heraus kommt `+` mit dem Ergebnis oder `-` mit dem Grund.
#![no_std]
#![no_main]
extern crate alloc;

use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use client::{kernel32::*, last_error, Found, NO_HANDLE};
use ordner::{names, zip::Source, Path};
use paket::{install::{self, Refusal, Store, System}, Version};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn GetStdHandle(which: u32) -> u64;
    fn FlushFileBuffers(file: u64) -> i32;
}
const FOLDER: &str = r"C:\Programme\WindowsApps";
const GENERIC_READ: u32 = 1 << 31;
const GENERIC_WRITE: u32 = 1 << 30;

fn done(result: i32) -> Result<(), u32> {
    if result != 0 { Ok(()) } else { Err(last_error()) }
}
struct Handle(u64);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
impl Handle {
    fn open(path: &[u16], access: u32, share: u32, disposition: u32) -> Result<Self, u32> {
        let handle = unsafe { CreateFileW(path.as_ptr(), access, share, 0, disposition, 0, 0) };
        if handle == NO_HANDLE { Err(last_error()) } else { Ok(Handle(handle)) }
    }
    fn size(&self) -> Result<u64, u32> {
        let mut size = nt::Full::default();
        done(unsafe { GetFileSizeEx(self.0, &mut size) })?;
        Ok(size.into())
    }
    fn read(&self, at: u64, mut target: &mut [u8]) -> Result<(), u32> {
        const END_OF_FILE: u32 = 38;
        const MOST: usize = 1 << 20;
        let mut at = at;
        while !target.is_empty() {
            let overlapped = client::Overlapped { offset: [at as u32, (at >> 32) as u32], ..Default::default() };
            let mut count = 0;
            done(unsafe { ReadFile(self.0, target.as_mut_ptr(), target.len().min(MOST) as u32, &mut count, &raw const overlapped as u64) })?;
            if count == 0 {
                return Err(END_OF_FILE);
            }
            at += u64::from(count);
            target = &mut target[count as usize..];
        }
        Ok(())
    }
    fn write(&self, mut data: &[u8]) -> Result<(), u32> {
        while !data.is_empty() {
            let mut count = 0;
            done(unsafe { WriteFile(self.0, data.as_ptr(), data.len() as u32, &mut count, 0) })?;
            data = &data[count as usize..];
        }
        Ok(())
    }
}
/// Das Paket. Niemand schreibt hinein, solange es offen ist.
struct Archive(Handle, u64);
impl Source for Archive {
    fn size(&self) -> u64 {
        self.1
    }
    fn read(&mut self, at: u64, target: &mut [u8]) -> Result<(), u32> {
        self.0.read(at, target)
    }
}
struct Folder;
/// Vollständig, mit einer 0 am Ende
fn whole(path: &[u16]) -> Path {
    let top = names::units(FOLDER);
    let mut all = if path.is_empty() { top } else { names::join(&top, path) };
    all.push(0);
    all
}
impl Store for Folder {
    type File = Handle;
    fn list(&mut self, folder: &[u16]) -> Result<Vec<(Path, bool)>, u32> {
        const NO_MORE_FILES: u32 = 18;
        let mut pattern = whole(folder);
        pattern.pop();
        pattern.extend(r"\*".encode_utf16().chain([0]));
        let (mut all, mut found) = (Vec::new(), Found::EMPTY);
        let search = unsafe { FindFirstFileW(pattern.as_ptr(), &mut found) };
        if search == NO_HANDLE {
            return Err(last_error());
        }
        let result = loop {
            if !matches!(found.name(), [46] | [46, 46]) {
                all.push((found.name().to_vec(), found.is_folder()));
            }
            if let Err(code) = done(unsafe { FindNextFileW(search, &mut found) }) {
                break if code == NO_MORE_FILES { Ok(all) } else { Err(code) };
            }
        };
        unsafe { FindClose(search) };
        result
    }
    fn read(&mut self, file: &[u16]) -> Result<Vec<u8>, u32> {
        let file = Handle::open(&whole(file), GENERIC_READ, 1, 3)?;
        let mut data = vec![0; file.size()? as usize];
        file.read(0, &mut data)?;
        Ok(data)
    }
    fn make_folder(&mut self, folder: &[u16]) -> Result<(), u32> {
        done(unsafe { CreateDirectoryW(whole(folder).as_ptr(), 0) })
    }
    fn create(&mut self, file: &[u16]) -> Result<Handle, u32> {
        Handle::open(&whole(file), GENERIC_WRITE, 0, 1)
    }
    fn write(&mut self, file: &mut Handle, data: &[u8]) -> Result<(), u32> {
        file.write(data)
    }
    fn close(&mut self, file: Handle) -> Result<(), u32> {
        done(unsafe { FlushFileBuffers(file.0) })
    }
    fn remove(&mut self, path: &[u16], is_folder: bool) -> Result<(), u32> {
        let path = whole(path);
        done(unsafe { if is_folder { RemoveDirectoryW(path.as_ptr()) } else { DeleteFileW(path.as_ptr()) } })
    }
}
fn version() -> Version {
    // OSVERSIONINFOW: Größe, drei Zahlen, Plattform, Text
    let mut info = [0u32; 5 + 64];
    info[0] = size_of_val(&info) as u32;
    unsafe { client::ntdll::RtlGetVersion(info.as_mut_ptr()) };
    Version([info[1] as u16, info[2] as u16, info[3] as u16, 0])
}
fn with_file<T>(path: &str, work: impl FnOnce(&mut Archive, System) -> Result<T, Refusal>) -> Result<T, Refusal> {
    let file = Handle::open(&secure::wide(path), GENERIC_READ, 1, 3)?;
    let size = file.size()?;
    let roots = zert::Roots::new(secure::general_roots()).with_programs(&secure::program_roots()).with_stamps(secure::stamp_roots());
    let mut is_revoked = |signer: &zert::Examined| signer.is_revoked(zert::revoked::worst(&secure::revoked(&signer.path, false)));
    work(&mut Archive(file, size), System { roots: &roots, now: secure::now(), version: version(), is_revoked: &mut is_revoked })
}
/// Leer heißt, dass jedes recht ist. Alles andere muss passen, auch Unsinn.
fn seal(text: &str) -> Option<[u8; 32]> {
    let mut all = [0; 32];
    for (byte, two) in all.iter_mut().zip(text.as_bytes().chunks(2)) {
        *byte = core::str::from_utf8(two).ok().and_then(|two| u8::from_str_radix(two, 16).ok()).unwrap_or(0);
    }
    (!text.is_empty()).then_some(all)
}
/// Kantenlänge und Punkte des ersten Bilds, das sich lesen lässt und quadratisch ist
fn picture(all: &[Vec<u8>]) -> (i32, Vec<u32>) {
    /// Die Karte zeigt 48 Punkte, bei dreifacher Größe so viele.
    const MOST: i32 = 144;
    let found = all.iter().filter_map(|bytes| grafik::png::read_up_to(bytes, 2048)).find(|one| one.width == one.height && one.width > 0);
    match found {
        Some(one) if one.width > MOST => (MOST, grafik::icon::scaled(one.width, one.height, &one.pixels, MOST)),
        Some(one) => (one.width, one.pixels),
        None => (0, Vec::new()),
    }
}
/// Alles für die Karte: neun Zeilen, dann eine 0 und die Punkte des Bilds. Der Kernel liest es in `packages::Look`.
fn look(path: &str) -> Result<Vec<u8>, Refusal> {
    let found = with_file(path, |file, system| install::look_at(&mut Folder, file, system))?;
    // Was aus dem Paket kommt, darf die Zeilen nicht verschieben und die Antwort nicht sprengen.
    let line = |text: &str| text.chars().take(200).map(|c| if c.is_control() { ' ' } else { c }).collect::<String>();
    let seal: String = found.seal.iter().map(|byte| format!("{byte:02x}")).collect();
    let others: Vec<String> = found.others.iter().take(100).map(|name| line(name)).collect();
    let (side, pixels) = picture(&found.pictures);
    let text = [seal, line(&found.title), found.version.to_string(), found.size.to_string(), line(&found.company), line(&found.issuer), found.rights, others.join("\t"), side.to_string()].join("\n");
    let mut answer = text.into_bytes();
    answer.push(0);
    answer.extend(pixels.iter().flat_map(|pixel| pixel.to_le_bytes()));
    Ok(answer)
}
fn work(order: &str) -> Result<Vec<u8>, Refusal> {
    match order.split_once('\n') {
        Some(("ansehen", path)) => look(path),
        Some(("installieren", rest)) => {
            let (wanted, path) = rest.split_once('\n').unwrap_or_default();
            with_file(path, |file, system| install::install(&mut Folder, file, seal(wanted), system)).map(String::into_bytes)
        }
        Some(("entfernen", full)) => install::remove(&mut Folder, full).map(|()| full.into()),
        _ => install::clean(&mut Folder).map(|()| Vec::new()).map_err(Refusal::Disk),
    }
}
/// Alles, was der Kernel schickt
unsafe fn input() -> Option<String> {
    let (mut text, mut part, mut count) = (Vec::new(), [0; 512], 0);
    while ReadFile(GetStdHandle(-10i32 as u32), part.as_mut_ptr(), part.len() as u32, &mut count, 0) != 0 && count != 0 {
        text.extend_from_slice(&part[..count as usize]);
    }
    String::from_utf8(text).ok()
}

#[no_mangle]
unsafe extern "C" fn start() -> ! {
    let Some(order) = input() else { ExitProcess(1) };
    let (sign, answer) = match work(&order) {
        Ok(answer) => (b'+', answer),
        Err(refusal) => (b'-', refusal.to_string().into_bytes()),
    };
    let answer = [&[sign][..], &answer].concat();
    let mut count = 0;
    WriteFile(GetStdHandle(-11i32 as u32), answer.as_ptr(), answer.len() as u32, &mut count, 0);
    ExitProcess(0)
}
