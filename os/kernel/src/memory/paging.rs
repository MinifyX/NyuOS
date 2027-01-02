// SPDX-License-Identifier: GPL-2.0-or-later
//! Seitentabellen: welche Adresse auf welchen Speicher zeigt und was dort erlaubt ist.
use super::{frames, pointer, space::Roots, stacks, tlb::{self, Removed}, Early, Region, LARGE_PAGE, PAGE};
use crate::{cpu, random, sync::SpinLock};
use bootinfo::Framebuffer;
use core::{arch::asm, ptr::addr_of, sync::atomic::{AtomicU64, Ordering::{Relaxed, SeqCst}}};
use nt::Status;

const PRESENT: u64 = 1;
/// Von der CPU ignoriert: Seite kam gerade erst dazu.
const NEW: u64 = 1 << 9;
/// Ebenso ignoriert: Die Seite gehört einem Abschnitt und wird hier nie freigegeben.
const SHARED: u64 = 1 << 10;
/// Belegt, aber für das Programm gesperrt. Nur ohne `PRESENT`, für die CPU ist die Seite dann nicht da.
const HELD: u64 = 1 << 11;
const TAKEN: u64 = PRESENT | HELD;
/// Soll beschreibbar und ausführbar sein. In Wahrheit ist die Seite immer nur eins davon, siehe `turn`.
const BOTH: u64 = 1 << 52;
/// Only with `HELD`: The first access is reported and opens the page, see `Thread::warn`.
const WARNS: u64 = 1 << 53;
/// Setzt die CPU bei jedem Zugriff.
const ACCESSED: u64 = 1 << 5;
/// Setzt die CPU beim Schreiben.
const DIRTY: u64 = 1 << 6;
const WRITABLE: u64 = 1 << 1;
const USER: u64 = 1 << 2;
const WRITE_COMBINING: u64 = 1 << 3; // PAT-Eintrag 1, siehe `init`
const UNCACHED: u64 = 3 << 3; // PAT-Eintrag 3
const LARGE: u64 = 1 << 7;
const GLOBAL: u64 = 1 << 8;
const NO_EXECUTE: u64 = 1 << 63;
const ADDRESS: u64 = 0x000f_ffff_ffff_f000;
/// So viele der 512 obersten Einträge gehören Programmen, der Rest dem Kernel.
const USER_ENTRIES: usize = 256;

/// Bildschirm, Geräteregister und Firmware-Tabellen.
pub(super) const DEVICES: u64 = 0xffff_c000_0000_0000;

extern "C" {
    static kernel_start: u8;
    static stack_top: u8;
}

/// Sucht den Eintrag für `address`. `level` 1 = 4-KiB-Seite, 2 = 2-MiB-Seite.
/// Fehlende Zwischentabellen werden nur angelegt, wenn `new_table` angegeben ist.
unsafe fn entry(root: u64, address: u64, level: u32,
    mut new_table: Option<&mut dyn FnMut() -> Option<u64>>) -> Option<*mut u64> {
    // Was ein Programm darf, entscheidet die unterste Tabelle. In der oberen Hälfte
    // sperren schon die Zwischentabellen.
    let user = if address >> 47 == 0 { USER } else { 0 };
    let slot = |table: u64, level: u32| {
        pointer(table).cast::<u64>().add((address >> (12 + 9 * (level - 1)) & 511) as usize)
    };
    let mut table = root;
    for current in (level + 1..=4).rev() {
        let entry = slot(table, current);
        if *entry & PRESENT == 0 {
            *entry = new_table.as_mut()?()? | PRESENT | WRITABLE | user;
        }
        assert!(*entry & LARGE == 0, "Seite ist schon als grosse Seite vergeben");
        table = *entry & ADDRESS;
    }
    Some(slot(table, level))
}

/// Baut die eigenen Tabellen und schaltet um. Erreichbar sind danach nur noch:
/// der Kernel mit den Rechten aus linker.ld, freier Speicher und der Bildschirm.
/// Der Speicher unter dem Kernel ist bewusst nicht ab `direct_map` eingeblendet, sonst gäbe es
/// einen zweiten, beschreibbaren Weg zu seinem Code.
pub(super) unsafe fn init(early: &mut Early, regions: &[Region], fb: &Framebuffer,
    direct_map: u64) -> u64 {
    let old: u64;
    asm!("mov {}, cr3", out(reg) old, options(nomem, nostack));
    let root = early.take(1);

    let mut address = addr_of!(kernel_start) as u64;
    while address < addr_of!(stack_top) as u64 {
        let value = entry(old & ADDRESS, address, 1, None).map_or(0, |e| *e);
        if value & PRESENT != 0 {
            *entry(root, address, 1, Some(&mut || Some(early.take(1)))).unwrap() = value | GLOBAL;
        }
        address += PAGE;
    }

    for region in regions {
        let mut at = region.start;
        while at < region.end {
            let large = at % LARGE_PAGE == 0 && region.end - at >= LARGE_PAGE;
            let (level, size, kind) = if large { (2, LARGE_PAGE, LARGE) } else { (1, PAGE, 0) };
            *entry(root, direct_map + at, level, Some(&mut || Some(early.take(1)))).unwrap() =
                at | PRESENT | WRITABLE | NO_EXECUTE | GLOBAL | kind;
            at += size;
        }
    }

    let devices = DEVICES + random::below(1 << 24) * PAGE;
    let start = fb.base & !(PAGE - 1);
    let end = fb.base + u64::from(fb.stride) * u64::from(fb.height) * 4;
    let mut at = start;
    while fb.base != 0 && at < end {
        *entry(root, devices + (at - start), 1, Some(&mut || Some(early.take(1)))).unwrap() =
            at | PRESENT | WRITABLE | NO_EXECUTE | GLOBAL | WRITE_COMBINING;
        at += PAGE;
    }

    // Alle Adressräume teilen sich die Tabellen der oberen Hälfte. Ihre obersten Einträge
    // werden beim Anlegen kopiert und müssen deshalb jetzt schon vollständig sein.
    for address in [devices, stacks::BASE] {
        entry(root, address, 3, Some(&mut || Some(early.take(1)))).unwrap();
    }

    set_kinds();
    asm!(
        // Globale Seiten kurz abschalten, sonst überleben alte UEFI-Einträge den Wechsel.
        "mov rax, cr4",
        "and rax, ~0x80",
        "mov cr4, rax",
        "mov cr3, {root}",
        "or rax, 0x80",
        "mov cr4, rax",
        root = in(reg) root,
        out("rax") _,
        options(nostack)
    );
    KERNEL_ROOT.store(root, Relaxed);
    *NEXT_DEVICE.lock() = devices + (at - start);
    if fb.base == 0 { 0 } else { devices + (fb.base - start) }
}

/// Was die Einträge für die Art eines Speichers bedeuten, muss auf allen Kernen gleich sein.
unsafe fn set_kinds() {
    // Eintrag 1 auf „Schreibzugriffe zusammenfassen“: viel schneller beim Zeichnen.
    crate::port::write_msr(0x277, 0x0007_0406_0007_0106);
}
/// Schaltet einen weiteren Kern auf die Tabellen des Kernels um.
///
/// # Safety
/// Einmal auf jedem weiteren Kern, bevor er etwas anderes tut.
pub unsafe fn init_core() {
    set_kinds();
    asm!("mov cr3, {}", in(reg) root(), options(nostack));
}

/// Tabelle ohne Programm.
static KERNEL_ROOT: AtomicU64 = AtomicU64::new(0);
static NEXT_DEVICE: SpinLock<u64> = SpinLock::new(DEVICES);

pub enum Access {
    /// Normaler Speicher, nur lesbar.
    Read,
    /// Normaler Speicher, den das Startprogramm für den Kernel gefüllt hat
    Write,
    /// Geräteregister, ohne Zwischenspeicher.
    Device,
}

/// Blendet physischen Speicher dauerhaft ein. Ausführbar ist er nie.
///
/// # Safety
/// `address` muss von der Firmware stammen und darf kein Speicher des Kernels sein.
pub unsafe fn map(address: u64, length: u64, access: Access) -> *mut u8 {
    let flags = match access {
        Access::Read => 0,
        Access::Write => WRITABLE,
        Access::Device => WRITABLE | UNCACHED,
    };
    let (start, end) = (address & !(PAGE - 1), address + length);
    map_pages((start..end).step_by(PAGE as usize), flags).add((address - start) as usize)
}
/// Blendet Stücke zu je `size` Byte hintereinander ein, zusammen `length` Byte. Alle beginnen auf einer Seite.
///
/// # Safety
/// Wie bei `map`
pub unsafe fn map_parts(parts: &[u64], size: u64, length: u64) -> *mut u8 {
    map_pages((0..length).step_by(PAGE as usize).map(|at| parts[(at / size) as usize] + at % size), WRITABLE)
}
unsafe fn map_pages(pages: impl Iterator<Item = u64>, flags: u64) -> *mut u8 {
    let mut next = NEXT_DEVICE.lock();
    let base = *next;
    for page in pages {
        let mut table = || frames::allocate(0);
        *entry(root(), *next, 1, Some(&mut table)).expect("Speicher voll") = page | PRESENT | NO_EXECUTE | GLOBAL | flags;
        *next += PAGE;
    }
    base as *mut u8
}

/// Blendet eine Seite eines Thread-Stapels ein. `false` bei Speichermangel.
///
/// # Safety
/// `address` muss frei sein, `page` darf niemand sonst benutzen.
pub unsafe fn map_stack_page(address: u64, page: u64) -> bool {
    let _lock = NEXT_DEVICE.lock(); // schützt alle Änderungen an den Tabellen
    let mut table = || frames::allocate(0);
    let Some(entry) = entry(root(), address, 1, Some(&mut table)) else { return false };
    assert!(*entry & PRESENT == 0, "Adresse ist schon vergeben");
    *entry = page | PRESENT | WRITABLE | NO_EXECUTE | GLOBAL;
    true
}

/// Blendet aufeinanderfolgende Seiten des Kernels aus und gibt ihren Speicher frei. Lücken dürfen sein.
///
/// # Safety
/// Niemand darf die Adressen danach noch benutzen.
pub unsafe fn unmap(start: u64, count: u64) {
    let mut removed = Removed::new(Roots { kernel: 0, user: 0 });
    let _lock = NEXT_DEVICE.lock();
    for address in (start..start + count * PAGE).step_by(PAGE as usize) {
        let old = entry(root(), address, 1, None).map_or(0, |entry| swap(entry, 0));
        if old & PRESENT != 0 {
            removed.touch(address);
            removed.free(old & ADDRESS);
        }
    }
}
/// Blendet Speicher für den Einstieg eines weiteren Kerns ein. Er ist auch zu sehen, während ein Programm läuft.
///
/// # Safety
/// Wie `map_stack_page`. Die Adresse liegt im selben obersten Eintrag wie der Kernel.
pub unsafe fn map_entry_page(address: u64, page: u64) -> bool {
    let small = ENTRY_TABLES.load(Relaxed);
    let _lock = NEXT_DEVICE.lock();
    [root(), small].into_iter().filter(|&root| root != 0).all(|root| {
        let mut table = || frames::allocate(0);
        entry(root, address, 1, Some(&mut table)).map(|entry| *entry = page | PRESENT | WRITABLE | NO_EXECUTE | GLOBAL).is_some()
    })
}

/// Die CPU merkt sich in denselben Einträgen, was benutzt und verändert wurde, auch von anderen Kernen aus. Deshalb gehen
/// Änderungen nur am Stück. Liefert, was vorher dort stand.
unsafe fn swap(entry: *mut u64, value: u64) -> u64 {
    AtomicU64::from_ptr(entry).swap(value, SeqCst)
}
unsafe fn change(entry: *mut u64, new: impl Fn(u64) -> u64) -> u64 {
    let (Ok(old) | Err(old)) = AtomicU64::from_ptr(entry).try_update(SeqCst, SeqCst, |old| Some(new(old)));
    old
}

fn root() -> u64 {
    KERNEL_ROOT.load(Relaxed)
}

/// Adressraum ohne Programm.
pub fn kernel_roots() -> Roots {
    Roots { kernel: root(), user: 0 }
}

/// Physische Adresse, auf die eine 4-KiB-Seite zeigt.
pub fn translate(root: u64, address: u64) -> Option<u64> {
    unsafe {
        let value = *entry(root, address, 1, None)?;
        (value & PRESENT != 0).then_some(value & ADDRESS)
    }
}

/// Wie `translate`, aber nur, wenn das Programm selbst so zugreifen dürfte. Beim Schreiben gilt die Seite danach als
/// verändert, sonst käme der neue Inhalt einer eingeblendeten Datei nie auf den Datenträger.
pub fn reach(root: u64, address: u64, write: bool) -> Option<u64> {
    let needed = PRESENT | USER | if write { WRITABLE } else { 0 };
    unsafe {
        // Die CPU ändert dieselben Merker, deshalb nur am Stück.
        let entry = AtomicU64::from_ptr(entry(root, address, 1, None)?);
        if write {
            turn(root, address, true);
        }
        let value = entry.load(Relaxed);
        if value & needed != needed {
            return None;
        }
        if write {
            entry.fetch_or(DIRTY | ACCESSED, Relaxed);
        }
        Some(value & ADDRESS)
    }
}

/// Schaltet eine Seite mit `Rights::Both` um, je nachdem, was das Programm gerade will: `write` oder ausführen. Liefert, ob es so eine
/// ist. Auf allen Kernen gilt zu jedem Zeitpunkt höchstens eins von beidem.
///
/// # Safety
/// Adresse in der unteren Hälfte, der Aufrufer sperrt den Adressraum.
pub unsafe fn turn(root: u64, address: u64, write: bool) -> bool {
    let Some(entry) = entry(root, address, 1, None).filter(|entry| **entry & BOTH != 0) else { return false };
    let wanted = if write { WRITABLE | NO_EXECUTE } else { 0 };
    let old = change(entry, |old| old & !(WRITABLE | NO_EXECUTE) | wanted);
    // Sonst war ein anderer Thread schneller.
    if old & (WRITABLE | NO_EXECUTE) != wanted && old & ACCESSED != 0 {
        let page = address & !(PAGE - 1);
        tlb::shoot(root, page, page + PAGE);
    }
    true
}

/// Was ein Programm mit einer Seite darf
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rights {
    Read,
    Write,
    Execute,
    /// Beides, aber nie zugleich: Der Kernel schaltet beim Schreiben und beim Ausführen um, siehe `turn`. Nur für eigenen Speicher.
    Both,
    /// Belegt, aber jeder Zugriff scheitert. Nur für eigenen Speicher, nicht für Ansichten.
    Nothing,
    /// The first access is reported, after that it is like `Write`. Only for own memory
    Guard,
}
impl Rights {
    fn flags(self) -> u64 {
        match self {
            Rights::Read => PRESENT | USER | NO_EXECUTE,
            Rights::Write => PRESENT | USER | WRITABLE | NO_EXECUTE,
            Rights::Execute => PRESENT | USER,
            Rights::Both => Rights::Write.flags() | BOTH,
            Rights::Nothing => HELD | NO_EXECUTE,
            Rights::Guard => HELD | WARNS | NO_EXECUTE,
        }
    }
    fn of(entry: u64) -> Self {
        if entry & PRESENT == 0 {
            return if entry & WARNS != 0 { Rights::Guard } else { Rights::Nothing };
        }
        if entry & BOTH != 0 {
            return Rights::Both;
        }
        match (entry & WRITABLE != 0, entry & NO_EXECUTE != 0) {
            (true, _) => Rights::Write,
            (_, true) => Rights::Read,
            _ => Rights::Execute,
        }
    }
}

extern "C" {
    static entry_text_start: u8;
    static entry_text_end: u8;
    static entry_data_start: u8;
    static entry_data_end: u8;
}
/// Oberster Eintrag der Programm-Tabellen mit Meltdown-Schutz. Führt nur zum Einstieg.
static ENTRY_ONLY: AtomicU64 = AtomicU64::new(0);
/// Die Tabelle dazu, in der nichts anderes steht
static ENTRY_TABLES: AtomicU64 = AtomicU64::new(0);

/// Bereitet Adressräume vor. Nach `cpu::init` aufrufen.
pub fn init_isolation() {
    if !cpu::isolate_kernel() {
        return;
    }
    let mut table = || frames::allocate(0);
    let small = table().expect("Speicher voll");
    unsafe {
        for (start, end) in [(addr_of!(entry_text_start), addr_of!(entry_text_end)),
            (addr_of!(entry_data_start), addr_of!(entry_data_end))] {
            for address in (start as u64..end as u64).step_by(PAGE as usize) {
                let value = *entry(root(), address, 1, None).unwrap();
                *entry(small, address, 1, Some(&mut table)).expect("Speicher voll") = value;
            }
        }
        ENTRY_ONLY.store(*pointer(small).cast::<u64>().add(511), Relaxed);
        ENTRY_TABLES.store(small, Relaxed);
    }
}

pub fn new_roots() -> Option<Roots> {
    let kernel = frames::allocate_user()?;
    let mut user = 0;
    unsafe {
        let from = pointer(root()).cast::<u64>().add(USER_ENTRIES);
        let to = pointer(kernel).cast::<u64>().add(USER_ENTRIES);
        core::ptr::copy_nonoverlapping(from, to, 512 - USER_ENTRIES);
        if cpu::isolate_kernel() {
            let Some(page) = frames::allocate_user() else {
                frames::free(kernel, 0);
                return None;
            };
            user = page;
            *pointer(user).cast::<u64>().add(511) = ENTRY_ONLY.load(Relaxed);
        }
    }
    Some(Roots { kernel, user })
}

/// Gibt allen Speicher der unteren Hälfte und die Tabellen selbst frei.
///
/// # Safety
/// Die Tabellen dürfen auf keiner CPU mehr aktiv sein.
pub unsafe fn free_roots(roots: Roots) {
    unsafe fn free(table: u64, level: u32, entries: usize) {
        for i in 0..entries {
            let entry = *pointer(table).cast::<u64>().add(i);
            if entry & TAKEN != 0 {
                if level > 1 {
                    free(entry & ADDRESS, level - 1, 512);
                } else if entry & SHARED == 0 {
                    frames::free(entry & ADDRESS, 0);
                }
            }
        }
        frames::free(table, 0);
    }
    // Ein Thread des Kernels kann sie anderswo noch behalten haben.
    tlb::shoot(roots.kernel, 0, 1 << 47);
    free(roots.kernel, 4, USER_ENTRIES);
    if roots.user != 0 {
        // Verweist nur auf dieselben Tabellen, die gerade freigegeben wurden.
        frames::free(roots.user, 0);
    }
}

/// Belegt einen Bereich mit geleertem Speicher. Schon belegte Seiten behalten ihren Inhalt
/// und bekommen die neuen Rechte. Reicht der Speicher nicht, bleibt alles wie vorher.
///
/// # Safety
/// Bereich in der unteren Hälfte, der Aufrufer sperrt den Adressraum.
pub unsafe fn commit_user(roots: Roots, start: u64, end: u64, rights: Rights)
    -> Result<usize, Status> {
    let mut present = 0;
    each_page(roots.kernel, 4, 0, start, end, &mut |_, _| present += 1);
    if (end - start) / PAGE - present > frames::user_pages() as u64 {
        return Err(Status::NO_MEMORY);
    }
    let added = (start..end).step_by(PAGE as usize)
        .try_for_each(|address| add_user(roots, address, rights, None));
    if added.is_err() {
        unmap_only(roots, start, end, NEW);
        return added.map(|_| 0);
    }
    protect_present(roots.kernel, start, end, rights); // löscht auch die Markierung `NEW`
    Ok(((end - start) / PAGE - present) as usize)
}

/// Wie viele Seiten in diesem Bereich schon da sind.
///
/// # Safety
/// Bereich in der unteren Hälfte, der Aufrufer sperrt den Adressraum.
pub unsafe fn count_user(roots: Roots, start: u64, end: u64) -> u64 {
    let mut present = 0;
    each_page(roots.kernel, 4, 0, start, end, &mut |_, _| present += 1);
    present
}

/// Blendet eine Seite ein, die einem Abschnitt gehört.
///
/// # Safety
/// Die Adresse liegt in der unteren Hälfte und ist frei, der Aufrufer sperrt den Adressraum. Die Seite
/// muss länger leben als diese Einblendung.
pub unsafe fn map_shared(roots: Roots, address: u64, page: u64, rights: Rights) -> Result<(), Status> {
    add_user(roots, address, rights, Some(page))
}

/// Dasselbe mit einer neuen Seite, die ab jetzt dem Programm gehört.
///
/// # Safety
/// Wie `map_shared`, aber `page` gehört danach diesem Adressraum.
pub unsafe fn map_own(roots: Roots, address: u64, page: u64, rights: Rights) -> Result<(), Status> {
    add_user(roots, address, rights, Some(page))?;
    if let Some(entry) = entry(roots.kernel, address, 1, None) {
        change(entry, |old| old & !SHARED);
    }
    Ok(())
}
/// `None`, wenn hier nichts belegt ist
pub fn rights_at(root: u64, address: u64) -> Option<Rights> {
    let value = unsafe { *entry(root, address, 1, None)? };
    (value & TAKEN != 0).then(|| Rights::of(value))
}

/// Seiten eines Abschnitts, in die seit dem letzten Mal geschrieben wurde. Meldet `save` einen Fehler,
/// gelten sie weiter als geändert.
///
/// # Safety
/// Bereich in der unteren Hälfte, der Aufrufer sperrt den Adressraum.
pub unsafe fn take_dirty(root: u64, start: u64, end: u64, save: &mut dyn FnMut(u64) -> Result<(), Status>)
    -> Result<(), Status> {
    let mut result = Ok(());
    each_page(root, 4, 0, start, end, &mut |address, entry| {
        if *entry & SHARED == 0 || *entry & DIRTY == 0 || result.is_err() {
            return;
        }
        // Vor dem Lesen löschen, sonst ginge ein gleichzeitiger Schreibzugriff unter.
        change(entry, |old| old & !DIRTY);
        tlb::shoot(root, address, address + PAGE);
        result = save(address).inspect_err(|_| { change(entry, |old| old | DIRTY); });
    });
    result
}

/// Belegt eine Seite, falls sie es noch nicht ist, mit neuem Speicher oder mit `shared`.
unsafe fn add_user(roots: Roots, address: u64, rights: Rights, shared: Option<u64>) -> Result<(), Status> {
    let mut table = || frames::allocate_user();
    let small = entry(roots.kernel, address, 1, Some(&mut table)).ok_or(Status::NO_MEMORY)?;
    if roots.user != 0 {
        let index = (address >> 39 & 511) as usize;
        let top = pointer(roots.kernel).cast::<u64>().add(index);
        let seen = pointer(roots.user).cast::<u64>().add(index);
        // Nur einmal: Die CPU vermerkt in beiden, ob sie sie benutzt hat, und das darf nicht verloren gehen.
        if *seen & TAKEN == 0 {
            swap(seen, *top & !NO_EXECUTE);
            // Ersetzt SMEP auf CPUs, die es nicht haben.
            change(top, |old| old | NO_EXECUTE);
        }
    }
    if *small & TAKEN == 0 {
        *small = rights.flags() | match shared {
            Some(page) => page | SHARED,
            None => frames::allocate_user().ok_or(Status::NO_MEMORY)? | NEW,
        };
    }
    Ok(())
}

/// Ruft `work` für jede belegte Seite auf. Überspringt leere Tabellen, damit riesige
/// ungenutzte Bereiche keine Zeit kosten.
unsafe fn each_page(table: u64, level: u32, base: u64, start: u64, end: u64,
    work: &mut dyn FnMut(u64, *mut u64)) {
    let size = 1u64 << (12 + 9 * (level - 1));
    let first = start.saturating_sub(base) / size;
    let last = (end - base).div_ceil(size).min(512);
    for i in first..last {
        let entry = pointer(table).cast::<u64>().add(i as usize);
        if *entry & TAKEN == 0 {
            continue;
        }
        let at = base + i * size;
        if level > 1 {
            each_page(*entry & ADDRESS, level - 1, at, start, end, work);
        } else {
            work(at, entry);
        }
    }
}

/// # Safety
/// Bereich in der unteren Hälfte, der Aufrufer sperrt den Adressraum.
pub unsafe fn unmap_user(roots: Roots, start: u64, end: u64) -> [usize; 2] {
    unmap_only(roots, start, end, TAKEN)
}

/// Gibt nur Seiten frei, bei denen das Bit `only` gesetzt ist. Liefert, wie viele eigene und wie viele geteilte es waren.
unsafe fn unmap_only(roots: Roots, start: u64, end: u64, only: u64) -> [usize; 2] {
    let (mut count, mut removed) = ([0; 2], Removed::new(roots));
    each_page(roots.kernel, 4, 0, start, end, &mut |address, entry| {
        if *entry & only == 0 {
            return;
        }
        let old = swap(entry, 0);
        if old & ACCESSED != 0 {
            removed.touch(address);
        }
        count[usize::from(old & SHARED != 0)] += 1;
        if old & SHARED == 0 {
            removed.free(old & ADDRESS);
        }
    });
    prune(&mut removed, roots, roots.kernel, 4, 0, start, end);
    count
}

/// Gibt leer gewordene Tabellen zurück. Sonst könnte ein Programm mit weit verstreuten
/// Seiten Speicher belegen, der ihm nirgends angerechnet wird. Liefert, ob `table` leer ist.
unsafe fn prune(removed: &mut Removed, roots: Roots, table: u64, level: u32, base: u64, start: u64, end: u64) -> bool {
    let entries = pointer(table).cast::<u64>();
    if level > 1 {
        let size = 1u64 << (12 + 9 * (level - 1));
        let last = (end - base).div_ceil(size).min(512);
        for i in start.saturating_sub(base) / size..last {
            let entry = entries.add(i as usize);
            let (below, at) = (*entry & ADDRESS, base + i * size);
            if *entry & TAKEN != 0 && prune(removed, roots, below, level - 1, at, start, end) {
                swap(entry, 0);
                if level == 4 && roots.user != 0 {
                    swap(pointer(roots.user).cast::<u64>().add(i as usize), 0);
                }
                // Auch Zwischentabellen merkt sich ein Kern. Eine Adresse darin genügt. Auf das Merkmal „benutzt“ ist hier kein
                // Verlass: Käme die Tabelle zu früh in andere Hände, bestimmte ein Programm selbst, welchen Speicher es sieht.
                removed.touch(at);
                removed.free(below);
            }
        }
    }
    level < 4 && (0..512).all(|i| *entries.add(i) & TAKEN == 0)
}

/// Liefert die bisherigen Rechte der ersten Seite, `None` falls nicht alles belegt ist.
///
/// # Safety
/// Bereich in der unteren Hälfte, der Aufrufer sperrt den Adressraum.
pub unsafe fn protect_user(root: u64, start: u64, end: u64, rights: Rights) -> Option<Rights> {
    let (mut count, mut old) = (0, None);
    each_page(root, 4, 0, start, end, &mut |_, entry| {
        count += 1;
        old.get_or_insert(Rights::of(*entry));
    });
    if count != (end - start) / PAGE {
        return None;
    }
    protect_present(root, start, end, rights);
    old
}
/// Ändert die Rechte der Seiten, die da sind.
///
/// # Safety
/// Bereich in der unteren Hälfte, der Aufrufer sperrt den Adressraum.
pub unsafe fn protect_present(root: u64, start: u64, end: u64, rights: Rights) {
    let mut removed = Removed::new(Roots { kernel: root, user: 0 });
    each_page(root, 4, 0, start, end, &mut |address, entry| {
        // Was noch niemand benutzt hat, hat sich auch kein Kern gemerkt.
        if change(entry, |old| old & (ADDRESS | SHARED | DIRTY) | rights.flags()) & ACCESSED != 0 {
            removed.touch(address);
        }
    });
}

#[derive(Clone, Copy, PartialEq)]
pub enum Evict {
    /// Nur Seiten, die seit dem letzten Mal niemand benutzt hat
    Unused,
    /// Auch benutzte
    Any,
    /// Alle, selbst wenn `give` scheitert
    All,
}
/// Blendet Seiten eines Abschnitts aus und reicht jede an `give` weiter, mit der Angabe, ob in sie geschrieben wurde.
/// Scheitert `give`, bleibt sie eingeblendet. Liefert, wie viele es waren.
///
/// # Safety
/// Bereich in der unteren Hälfte, der Aufrufer sperrt den Adressraum.
pub unsafe fn evict(roots: Roots, start: u64, end: u64, how: Evict, give: &mut dyn FnMut(u64, bool) -> Result<(), Status>)
    -> usize {
    let mut count = 0;
    let mut aged = Removed::new(roots);
    each_page(roots.kernel, 4, 0, start, end, &mut |address, entry| {
        if *entry & SHARED == 0 {
            return;
        }
        if how == Evict::Unused && *entry & ACCESSED != 0 {
            // Kein Kern darf sie noch im Puffer haben, sonst hieße „unbenutzt“ später nicht, dass sie dort fehlt.
            change(entry, |old| old & !ACCESSED);
            return aged.touch(address);
        }
        // Erst ausblenden, sonst ginge ein gleichzeitiger Schreibzugriff unter.
        let old = swap(entry, 0);
        if old & ACCESSED != 0 {
            tlb::shoot(roots.kernel, address, address + PAGE);
        }
        if give(address, old & DIRTY != 0).is_err() && how != Evict::All {
            *entry = old;
        } else {
            count += 1;
        }
    });
    prune(&mut aged, roots, roots.kernel, 4, 0, start, end);
    count
}

/// Prüft, dass in einer Programm-Tabelle vom Kernel nur der Einstieg zu sehen ist.
#[cfg(feature = "selftest")]
pub fn visible_kernel_pages(roots: Roots) -> (u64, u64) {
    let mut count = 0;
    let expected = unsafe {
        let top = pointer(roots.user).cast::<u64>();
        for i in USER_ENTRIES..512 {
            if *top.add(i) & PRESENT != 0 {
                each_page(*top.add(i) & ADDRESS, 3, 0, 0, 1 << 39, &mut |_, _| count += 1);
            }
        }
        addr_of!(entry_text_end) as u64 - addr_of!(entry_text_start) as u64
            + addr_of!(entry_data_end) as u64 - addr_of!(entry_data_start) as u64
            + crate::cores::entry_bytes()
    };
    (count, expected / PAGE)
}

/// Wie weit reichen ab `start` dieselben Rechte? `None` = nicht belegt.
///
/// # Safety
/// Bereich in der unteren Hälfte, der Aufrufer sperrt den Adressraum.
pub unsafe fn uniform(root: u64, start: u64, end: u64) -> (Option<Rights>, u64) {
    let (mut rights, mut at, mut done) = (None, start, false);
    each_page(root, 4, 0, start, end, &mut |address, entry| {
        if done {
            return;
        }
        let here = Rights::of(*entry);
        if address == start {
            rights = Some(here);
        }
        if rights.is_none() {
            (at, done) = (address, true); // erste belegte Seite
        } else if address == at && rights == Some(here) {
            at += PAGE;
        } else {
            done = true;
        }
    });
    if rights.is_none() && !done {
        at = end;
    }
    (rights, at)
}
