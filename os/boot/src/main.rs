// SPDX-License-Identifier: GPL-2.0-or-later
//! UEFI-Startprogramm: lädt den eingebetteten Kernel und übergibt ihm die Kontrolle.
#![no_std]
#![no_main]

use bootinfo::{BootInfo, BootTime, Framebuffer, DISK_PART, MAGIC, MAP_BYTES};
use core::{arch::asm, ffi::c_void, mem::transmute, ptr};

/// Der Kernel als ELF-Datei. `run.py` baut ihn vorher und setzt den Pfad.
static KERNEL: &[u8] = include_bytes!(env!("KERNEL_ELF"));

type Status = usize;
type Handle = *mut c_void;

#[repr(C)]
struct SystemTable {
    header: [u8; 24],
    vendor: *const u16,
    revision: u32,
    con_in_handle: Handle,
    con_in: *mut TextInput,
    con_out_handle: Handle,
    con_out: *mut TextOutput,
    std_err_handle: Handle,
    std_err: *mut c_void,
    runtime: *mut RuntimeServices,
    boot: *mut BootServices,
    table_count: usize,
    tables: *const ConfigurationTable,
}

#[repr(C)]
struct ConfigurationTable {
    guid: Guid,
    address: u64,
}

#[repr(C)]
struct RuntimeServices {
    header: [u8; 24],
    get_time: extern "efiapi" fn(*mut Time, *mut c_void) -> Status,
}
#[repr(C)]
#[derive(Default)]
struct Time {
    year: u16,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
    pad1: u8,
    nanosecond: u32,
    zone: i16,
    daylight: u8,
    pad2: u8,
}

#[repr(C)]
struct TextInput {
    reset: usize,
    /// Taste und Zeichen. Wartet nicht.
    read: extern "efiapi" fn(*mut TextInput, *mut [u16; 2]) -> Status,
}
#[repr(C)]
struct TextOutput {
    reset: usize,
    output_string: extern "efiapi" fn(*mut TextOutput, *const u16) -> Status,
}

/// Die Tabelle besteht nach dem Kopf nur aus Zeigern, Reihenfolge laut UEFI-Spezifikation.
#[repr(C)]
struct BootServices {
    header: [u8; 24],
    calls: [usize; 38],
}
const ALLOCATE_PAGES: usize = 2;
const GET_MEMORY_MAP: usize = 4;
const HANDLE_PROTOCOL: usize = 16;
const EXIT_BOOT_SERVICES: usize = 26;
const LOCATE_PROTOCOL: usize = 37;

type AllocatePages = extern "efiapi" fn(u32, u32, usize, *mut u64) -> Status;
type GetMemoryMap =
    extern "efiapi" fn(*mut usize, *mut u8, *mut usize, *mut usize, *mut u32) -> Status;
type ExitBootServices = extern "efiapi" fn(Handle, usize) -> Status;
type LocateProtocol = extern "efiapi" fn(*const Guid, *mut c_void, *mut *mut c_void) -> Status;

type HandleProtocol = extern "efiapi" fn(Handle, *const Guid, *mut *mut c_void) -> Status;

#[repr(C)]
#[derive(PartialEq)]
struct Guid(u32, u16, u16, [u8; 8]);
static GOP_GUID: Guid =
    Guid(0x9042a9de, 0x23dc, 0x4a38, [0x96, 0xfb, 0x7a, 0xde, 0xd0, 0x80, 0x51, 0x6a]);

/// Beschreibung des angeschlossenen Bildschirms (EFI_EDID_ACTIVE_PROTOCOL)
static EDID_GUID: Guid =
    Guid(0xbd8c1056, 0x9f36, 0x44ec, [0x92, 0xa8, 0xa6, 0x33, 0x7f, 0x81, 0x79, 0x86]);

static ACPI_GUID: Guid =
    Guid(0x8868e871, 0xe4f1, 0x11d3, [0xbc, 0x22, 0x00, 0x80, 0xc7, 0x3c, 0x88, 0x81]);

/// Die neuere Fassung mit 64-Bit-Adresse geht vor.
static SMBIOS_GUIDS: [Guid; 2] = [
    Guid(0xf2fd1544, 0x9794, 0x4a2c, [0x99, 0x2e, 0xe5, 0xbb, 0xcf, 0x20, 0xe3, 0x94]),
    Guid(0xeb9d2d31, 0x2d88, 0x11d3, [0x9a, 0x16, 0x00, 0x90, 0x27, 0x3f, 0xc1, 0x4d]),
];

static RNG_GUID: Guid =
    Guid(0x3152bca5, 0xeade, 0x433d, [0x86, 0x2e, 0xc0, 0x1c, 0xdc, 0x29, 0x1f, 0x44]);

static IMAGE_GUID: Guid =
    Guid(0x5b1b31a1, 0x9562, 0x11d2, [0x8e, 0x3f, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b]);
static FILES_GUID: Guid =
    Guid(0x964e5b22, 0x6459, 0x11d2, [0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69, 0x72, 0x3b]);

/// Woher dieses Startprogramm geladen wurde
#[repr(C)]
struct LoadedImage {
    start: [usize; 3],
    device: Handle,
}
#[repr(C)]
struct FileSystem {
    revision: u64,
    open: extern "efiapi" fn(*mut FileSystem, *mut *mut File) -> Status,
}
#[repr(C)]
struct File {
    revision: u64,
    open: extern "efiapi" fn(*mut File, *mut *mut File, *const u16, u64, u64) -> Status,
    close: extern "efiapi" fn(*mut File) -> Status,
    delete: usize,
    read: extern "efiapi" fn(*mut File, *mut usize, *mut u8) -> Status,
    write: usize,
    position: extern "efiapi" fn(*mut File, *mut u64) -> Status,
    seek: extern "efiapi" fn(*mut File, u64) -> Status,
}

#[repr(C)]
struct RandomProtocol {
    info: usize,
    get: extern "efiapi" fn(*const RandomProtocol, *const Guid, usize, *mut u8) -> Status,
}

#[repr(C)]
struct GraphicsOutput {
    query: extern "efiapi" fn(*mut GraphicsOutput, u32, *mut usize, *mut *const GraphicsInfo) -> Status,
    set: extern "efiapi" fn(*mut GraphicsOutput, u32) -> Status,
    draw: usize,
    mode: *const GraphicsMode,
}
#[repr(C)]
struct GraphicsMode {
    max_mode: u32,
    mode: u32,
    info: *const GraphicsInfo,
    info_size: usize,
    base: u64,
    size: usize,
}
#[repr(C)]
struct GraphicsInfo {
    version: u32,
    width: u32,
    height: u32,
    format: u32,
    masks: [u32; 4],
    stride: u32,
}

#[repr(C, align(16))]
struct MapBuffer([u8; MAP_BYTES]);
static mut MAP: MapBuffer = MapBuffer([0; MAP_BYTES]);
static mut INFO: Option<BootInfo> = None;
static mut CON_OUT: *mut TextOutput = ptr::null_mut();

/// Wurde beim Einschalten T gedrückt? Dann zeigt der Kernel seine Meldungen.
unsafe fn wants_text(keys: *mut TextInput) -> bool {
    let mut key = [0; 2];
    // Mehr Tasten merkt sich kaum eine Firmware, und eine fehlerhafte darf hier nicht endlos liefern.
    !keys.is_null() && (0..64).map_while(|_| (((*keys).read)(keys, &mut key) == 0).then_some(key[1]))
        .any(|c| c == u16::from(b't') || c == u16::from(b'T'))
}

#[no_mangle]
extern "efiapi" fn efi_main(image: Handle, table: *mut SystemTable) -> Status {
    unsafe {
        CON_OUT = (*table).con_out;
        let calls = &(*(*table).boot).calls;
        let mut random = Random::new(transmute::<usize, LocateProtocol>(calls[LOCATE_PROTOCOL]));
        let kernel =
            load_kernel(transmute::<usize, AllocatePages>(calls[ALLOCATE_PAGES]), random.next());
        let mut seed = [(); 4].map(|_| random.next());
        let (disk, disk_size) = load_disk(image, calls);
        let framebuffer =
            find_framebuffer(transmute::<usize, LocateProtocol>(calls[LOCATE_PROTOCOL]));
        let place = |guid: &Guid| (0..(*table).table_count)
            .map(|i| &*(*table).tables.add(i))
            .find(|t| t.guid == *guid)
            .map_or(0, |t| t.address);
        let acpi = place(&ACPI_GUID);
        let smbios = SMBIOS_GUIDS.iter().map(place).find(|&address| address != 0).unwrap_or(0);
        let edid = screen_data(transmute::<usize, LocateProtocol>(calls[LOCATE_PROTOCOL])).copied().unwrap_or([0; 128]);
        let time = read_clock(&*(*table).runtime);
        let show_text = wants_text((*table).con_in).into();
        let get_map: GetMemoryMap = transmute(calls[GET_MEMORY_MAP]);
        let exit: ExitBootServices = transmute(calls[EXIT_BOOT_SERVICES]);

        let map = ptr::addr_of_mut!(MAP) as *mut u8;
        // Die Karte kann sich zwischen den beiden Aufrufen ändern, dann schlägt
        // ExitBootServices fehl und braucht eine frische Karte.
        for _ in 0..8 {
            let (mut size, mut key, mut desc, mut version) = (MAP_BYTES, 0, 0, 0);
            if get_map(&mut size, map, &mut key, &mut desc, &mut version) != 0 {
                fail("Speicherkarte nicht lesbar");
            }
            if exit(image, key) == 0 {
                let info = ptr::addr_of_mut!(INFO);
                *info = Some(BootInfo {
                    magic: MAGIC,
                    framebuffer,
                    memory_map: map as u64,
                    memory_map_size: size as u64,
                    descriptor_size: desc as u64,
                    acpi,
                    smbios,
                    edid,
                    time,
                    disk,
                    disk_size,
                    show_text,
                    seed,
                });
                ptr::write_volatile(&mut seed, [0; 4]);
                enable_page_protection();
                asm!("mov cr3, {}", in(reg) kernel.page_table, options(nostack));
                let start: extern "sysv64" fn(*const BootInfo) -> ! = transmute(kernel.entry);
                start((*info).as_ref().unwrap());
            }
        }
        fail("ExitBootServices fehlgeschlagen")
    }
}

fn read<const N: usize>(offset: usize) -> [u8; N] {
    match KERNEL.get(offset..offset + N) {
        Some(bytes) => bytes.try_into().unwrap(),
        None => fail("Kernel-Datei abgeschnitten"),
    }
}
fn u16_at(offset: usize) -> usize {
    u16::from_le_bytes(read(offset)) as usize
}
fn u32_at(offset: usize) -> u32 {
    u32::from_le_bytes(read(offset))
}
fn u64_at(offset: usize) -> usize {
    u64::from_le_bytes(read(offset)) as usize
}

/// Ab hier liegt der Kernel im virtuellen Speicher (siehe `kernel/linker.ld`).
const KERNEL_BASE: usize = 0xffff_ffff_8000_0000;
const PAGE: usize = 4096;
const PRESENT: u64 = 1;
const WRITABLE: u64 = 1 << 1;
const NO_EXECUTE: u64 = 1 << 63;

struct LoadedKernel {
    entry: usize,
    page_table: u64,
}

/// So viel Adressraum steht dem Kernel samt Verschiebung zur Verfügung (1 GiB).
const KERNEL_SPACE: usize = 512 * 512;

/// Zufall aus CPU und Firmware. Ohne beides bleibt nur das Schwanken des Taktzählers,
/// das erschwert das Erraten, verhindert es aber nicht sicher.
struct Random {
    pool: u64,
    hardware: bool,
    firmware: Option<&'static RandomProtocol>,
}
impl Random {
    unsafe fn new(locate: LocateProtocol) -> Self {
        let mut found = ptr::null_mut();
        let firmware = locate(&RNG_GUID, ptr::null_mut(), &mut found) == 0 && !found.is_null();
        Random {
            pool: 0,
            hardware: core::arch::x86_64::__cpuid(1).ecx & (1 << 30) != 0,
            firmware: firmware.then(|| &*(found as *const RandomProtocol)),
        }
    }

    fn mix(&mut self, value: u64) {
        let mut x = (self.pool ^ value).wrapping_add(0x9e37_79b9_7f4a_7c15);
        x = (x ^ x >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ x >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        self.pool = x ^ x >> 31;
    }

    fn next(&mut self) -> u64 {
        for _ in 0..64 {
            core::arch::x86_64::__cpuid(0); // dauert unterschiedlich lange
            self.mix(unsafe { core::arch::x86_64::_rdtsc() });
        }
        // Unabhängige Quellen dazu. Wer einen Wert erfährt, kennt so nicht die nächsten.
        let mut value = self.pool;
        if self.hardware {
            for _ in 0..10 {
                let (random, valid): (u64, u8);
                unsafe {
                    asm!("rdrand {}", "setc {}", out(reg) random, out(reg_byte) valid,
                        options(nomem, nostack))
                };
                if valid != 0 {
                    value ^= random;
                    break;
                }
            }
        }
        if let Some(firmware) = self.firmware {
            let mut bytes = [0u8; 8];
            if (firmware.get)(firmware, ptr::null(), bytes.len(), bytes.as_mut_ptr()) == 0 {
                value ^= u64::from_le_bytes(bytes);
            }
        }
        value
    }
}

/// Passt die Adressen im geladenen Kernel an die Verschiebung an.
unsafe fn relocate(memory: u64, size: usize, dynamic: usize, slide: usize) {
    let (mut table, mut bytes) = (0, 0);
    for entry in (dynamic..).step_by(16) {
        match (u64_at(entry), u64_at(entry + 8)) {
            (0, _) => break,
            (7, value) => table = value,  // DT_RELA
            (8, value) => bytes = value,  // DT_RELASZ
            _ => {}
        }
    }
    let inside = |address: usize| match address.checked_sub(KERNEL_BASE) {
        Some(offset) if offset <= size - 8 => (memory as usize + offset) as *mut u64,
        _ => fail("Kernel hat eine ungueltige Verschiebung"),
    };
    for entry in (table..table + bytes).step_by(24) {
        let [target, kind, value] = [0, 8, 16].map(|field| inside(entry + field).read_unaligned());
        if kind != 8 {
            fail("Kernel hat eine unbekannte Verschiebung"); // nur R_X86_64_RELATIVE
        }
        inside(target as usize).write_unaligned(value + slide as u64);
    }
}

/// Lädt den Kernel an eine beliebige freie Stelle und baut Seitentabellen, die ihn
/// zufällig verschoben oberhalb von `KERNEL_BASE` einblenden. Die 1:1-Abbildung von
/// UEFI bleibt daneben bestehen.
unsafe fn load_kernel(allocate: AllocatePages, random: u64) -> LoadedKernel {
    if read(0) != *b"\x7fELF" || u16_at(18) != 62 {
        fail("Kernel ist keine x86-64-ELF-Datei");
    }
    let (table, entry_size, count) = (u64_at(32), u16_at(54), u16_at(56));
    let segments = || {
        (0..count)
            .map(move |i| table + i * entry_size)
            .filter(|&h| u32_at(h) == 1 && u64_at(h + 40) > 0)
    };
    let end = segments().map(|h| u64_at(h + 16) + u64_at(h + 40)).max().unwrap_or(0);
    if end <= KERNEL_BASE || segments().any(|h| u64_at(h + 16) < KERNEL_BASE) {
        fail("Kernel hat eine falsche Ladeadresse");
    }
    let pages = (end - KERNEL_BASE).div_ceil(PAGE);
    if pages >= KERNEL_SPACE {
        fail("Kernel ist zu gross");
    }
    let shift = (random % (KERNEL_SPACE - pages) as u64) as usize; // in Seiten
    let first_table = shift / 512;
    let tables = (shift + pages).div_ceil(512) - first_table;

    // Kernel, danach drei obere Tabellen und die nötigen untersten Tabellen.
    let total = pages + 3 + tables;
    let mut address = 0;
    // Typ 0 = beliebige Stelle, Speicherart 2 = Daten des Startprogramms.
    if allocate(0, 2, total, &mut address) != 0 {
        fail("Zu wenig Speicher fuer den Kernel");
    }
    ptr::write_bytes(address as *mut u8, 0, total * PAGE);
    for h in segments() {
        let (offset, target, size) = (u64_at(h + 8), u64_at(h + 16), u64_at(h + 32));
        let Some(data) = KERNEL.get(offset..offset + size) else {
            fail("Kernel-Datei abgeschnitten")
        };
        let target = address as usize + (target - KERNEL_BASE);
        ptr::copy_nonoverlapping(data.as_ptr(), target as *mut u8, size);
    }
    let Some(dynamic) = (0..count).map(|i| table + i * entry_size).find(|&h| u32_at(h) == 2) else {
        fail("Kernel laesst sich nicht verschieben")
    };
    relocate(address, pages * PAGE, u64_at(dynamic + 8), shift * PAGE);

    if core::arch::x86_64::__cpuid(0x8000_0001).edx & (1 << 20) == 0 {
        fail("CPU kann Daten nicht vor Ausfuehrung schuetzen (NX)");
    }
    let (cr3, cr4): (u64, u64);
    asm!("mov {}, cr3", "mov {}, cr4", out(reg) cr3, out(reg) cr4, options(nomem, nostack));
    if cr4 & (1 << 12) != 0 {
        fail("Fuenfstufige Seitentabellen werden noch nicht unterstuetzt");
    }
    let page = |index: usize| address + ((pages + index) * PAGE) as u64;
    let (level4, level3, level2) = (page(0), page(1), page(2));
    ptr::copy_nonoverlapping((cr3 & 0x000f_ffff_ffff_f000) as *const u64, level4 as *mut u64, 512);
    let set = |table: u64, index: usize, value: u64| (table as *mut u64).add(index).write(value);
    set(level4, 511, level3 | PRESENT | WRITABLE);
    set(level3, 510, level2 | PRESENT | WRITABLE);
    for i in 0..tables {
        set(level2, first_table + i, page(3 + i) | PRESENT | WRITABLE);
    }
    // Nur echte Kernel-Teile einblenden. Lücken bleiben leer, darunter die
    // Schutzseite vor dem Stapel.
    for h in segments() {
        let (executable, writable) = (u32_at(h + 4) & 1 != 0, u32_at(h + 4) & 2 != 0);
        if executable && writable {
            fail("Kernel-Teil ist beschreibbar und ausfuehrbar");
        }
        let start = u64_at(h + 16) - KERNEL_BASE;
        if start % PAGE != 0 {
            fail("Kernel-Teil beginnt nicht am Seitenanfang");
        }
        let mut flags = PRESENT;
        if writable {
            flags |= WRITABLE;
        }
        if !executable {
            flags |= NO_EXECUTE;
        }
        for i in start / PAGE..(start + u64_at(h + 40)).div_ceil(PAGE) {
            let at = shift + i;
            set(page(3 + at / 512 - first_table), at % 512, (address + (i * PAGE) as u64) | flags);
        }
    }
    LoadedKernel { entry: u64_at(24) + shift * PAGE, page_table: level4 }
}

/// Schaltet ein, dass „nicht ausführbar“ und „nur lesbar“ auch für den Kernel gelten.
unsafe fn enable_page_protection() {
    asm!(
        "cli",
        "mov ecx, 0xc0000080", // EFER
        "rdmsr",
        "or eax, 0x800", // NXE
        "wrmsr",
        "mov rax, cr0",
        "or rax, 0x10000", // WP
        "mov cr0, rax",
        out("rax") _, out("rcx") _, out("rdx") _,
        options(nostack)
    );
}

fn read_clock(runtime: &RuntimeServices) -> BootTime {
    let mut time = Time::default();
    if (runtime.get_time)(&mut time, ptr::null_mut()) != 0 {
        time = Time { year: 1970, month: 1, day: 1, ..Time::default() };
    }
    BootTime {
        year: time.year,
        month: time.month,
        day: time.day,
        hour: time.hour,
        minute: time.minute,
        second: time.second,
        nanosecond: time.nanosecond,
        zone: time.zone,
        cycles: unsafe { core::arch::x86_64::_rdtsc() },
    }
}

/// Lädt das Laufwerk C:, wenn es auf dem Startmedium als Datei liegt. Nach dem Start käme der Kernel
/// nicht mehr daran: Ventoy zum Beispiel spielt die ISO nur der Firmware vor.
unsafe fn load_disk(image: Handle, calls: &[usize; 38]) -> (u64, u64) {
    let protocol: HandleProtocol = transmute(calls[HANDLE_PROTOCOL]);
    let allocate: AllocatePages = transmute(calls[ALLOCATE_PAGES]);
    let mut loaded = ptr::null_mut();
    let own = protocol(image, &IMAGE_GUID, &mut loaded) == 0 && !loaded.is_null();
    let own = own.then(|| (*(loaded as *const LoadedImage)).device);
    // Nur dort, wo auch dieses Programm lag. Sonst könnte ein fremder USB-Stick sein eigenes Laufwerk unterschieben.
    let Some(file) = own.and_then(|handle| open_disk(protocol, handle)) else {
        return (0, 0);
    };
    let mut length = 0;
    let known = ((*file).seek)(file, u64::MAX) == 0 && ((*file).position)(file, &mut length) == 0
        && ((*file).seek)(file, 0) == 0;
    let mut head = [0u8; 512];
    if !known || length < 512 || !read_file(file, head.as_mut_ptr(), head.len()) {
        fail("Laufwerk nicht lesbar");
    }
    // In der Datei fehlt der leere Platz am Ende. Wie gross es wirklich ist, steht am Anfang.
    let sectors = u32::from_le_bytes([head[32], head[33], head[34], head[35]]);
    let size = u64::from(sectors) * 512;
    if size < length || size > 4 << 30 {
        fail("Laufwerk ist beschaedigt");
    }
    print("NyuOS wird geladen\r\n");
    let room = |bytes: u64| {
        let mut address = 0;
        if allocate(0, 2, bytes.div_ceil(PAGE as u64) as usize, &mut address) != 0 {
            fail("Zu wenig Speicher fuer das Laufwerk");
        }
        address
    };
    // Am Stück ist oft nicht genug frei, die Firmware liegt mittendrin. Manche verschluckt sich auch an großen Stücken.
    let list = room(size.div_ceil(DISK_PART) * 8);
    ((*file).seek)(file, 0);
    for (i, at) in (0..size).step_by(DISK_PART as usize).enumerate() {
        let long = (size - at).min(DISK_PART);
        let (part, known) = (room(long), length.saturating_sub(at).min(long));
        if !read_file(file, part as *mut u8, known as usize) {
            fail("Laufwerk nicht lesbar");
        }
        ptr::write_bytes((part + known) as *mut u8, 0, (long - known) as usize);
        *(list as *mut u64).add(i) = part;
    }
    ((*file).close)(file);
    (list, size)
}
unsafe fn open_disk(protocol: HandleProtocol, handle: Handle) -> Option<*mut File> {
    let (mut system, mut root, mut file) = (ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
    if protocol(handle, &FILES_GUID, &mut system) != 0 {
        return None;
    }
    let system = system as *mut FileSystem;
    if ((*system).open)(system, &mut root) != 0 {
        return None;
    }
    let name = b"\\NYUOS\\C.IMG\0".map(u16::from);
    let found = ((*root).open)(root, &mut file, name.as_ptr(), 1, 0) == 0;
    ((*root).close)(root);
    found.then_some(file)
}
unsafe fn read_file(file: *mut File, target: *mut u8, length: usize) -> bool {
    let mut done = 0;
    while done < length {
        let mut count = length - done;
        if ((*file).read)(file, &mut count, target.add(done)) != 0 || count == 0 {
            return false;
        }
        done += count;
    }
    true
}

/// Full HD, größer nehmen wir es nicht, wenn der Bildschirm nicht sagt, was er kann.
const FALLBACK: (u32, u32) = (1920, 1080);

/// Stellt die Auflösung ein, die der Bildschirm von Haus aus hat. Firmware und Startmenüs lassen gern eine viel
/// kleinere stehen, zum Beispiel 800 x 600.
unsafe fn choose_mode(output: *mut GraphicsOutput, locate: LocateProtocol) {
    let mode = &*(*output).mode;
    let current = ((*mode.info).width, (*mode.info).height);
    let native = native_size(locate).map(|found| found.0);
    // Ohne Angabe des Bildschirms ändern wir nur, was sicher nicht passt.
    if native == Some(current) || native.is_none() && current.0 > 1024 {
        return;
    }
    let shape = native.unwrap_or((0, 0));
    let mut best = None;
    for number in 0..mode.max_mode {
        let (mut size, mut info) = (0, ptr::null());
        if ((*output).query)(output, number, &mut size, &mut info) != 0 || info.is_null() {
            continue;
        }
        let info = &*info;
        let size = (info.width, info.height);
        let exact = Some(size) == native;
        let most = native.unwrap_or(FALLBACK);
        if info.format > 1 || !exact && (size.0 < 1024 || size.0 > most.0 || size.1 > most.1) {
            continue;
        }
        let same = u64::from(size.0 * shape.1).abs_diff(u64::from(size.1 * shape.0)) < u64::from(shape.1) * 16;
        let value = (exact, same, size.0 * size.1);
        if best.is_none_or(|(old, _)| value > old) {
            best = Some((value, number));
        }
    }
    if let Some((_, number)) = best {
        let old = mode.mode;
        if number != old && ((*output).set)(output, number) != 0 {
            ((*output).set)(output, old);
        }
    }
}

/// Was der Bildschirm selbst mitschickt (EDID)
unsafe fn screen_data<'a>(locate: LocateProtocol) -> Option<&'a [u8; 128]> {
    #[repr(C)]
    struct Description {
        size: u32,
        bytes: *const u8,
    }
    let mut found = ptr::null_mut();
    if locate(&EDID_GUID, ptr::null_mut(), &mut found) != 0 || found.is_null() {
        return None;
    }
    let description = &*(found as *const Description);
    if description.size < 128 || description.bytes.is_null() {
        return None;
    }
    let bytes = &*description.bytes.cast::<[u8; 128]>();
    let valid = bytes[..8] == [0, 255, 255, 255, 255, 255, 255, 0] && bytes.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)) == 0;
    valid.then_some(bytes)
}
/// Breite und Höhe laut diesen Daten, dazu die Breite in Millimetern oder 0
unsafe fn native_size(locate: LocateProtocol) -> Option<((u32, u32), u32)> {
    if let Some(found) = wished_size() {
        return Some(found);
    }
    let bytes = screen_data(locate)?;
    // Die erste genaue Beschreibung ist die bevorzugte. Ohne Takt ist es keine.
    let timing = &bytes[54..72];
    let size = |low: u8, high: u8| u32::from(low) | u32::from(high & 0xf0) << 4;
    let (width, height) = (size(timing[2], timing[4]), size(timing[5], timing[7]));
    // Projektoren kennen ihre Größe nicht, und manche Bildschirme schreiben nur ihr Seitenverhältnis hin.
    let wide = match size(timing[12], timing[14]) {
        millimeters if millimeters > 160 => millimeters,
        _ if bytes[22] > 9 => u32::from(bytes[21]) * 10,
        _ => 0,
    };
    (timing[..2] != [0, 0] && width >= 640 && height >= 480).then_some(((width, height), wide))
}

/// Die Firmware von QEMU sagt nicht, was für einen Bildschirm die VM hat. `run.py` nennt ihn über `fw_cfg`:
/// Breite, Höhe und Breite in Millimetern, je vier Bytes. Auf echten Rechnern fragt niemand danach.
unsafe fn wished_size() -> Option<((u32, u32), u32)> {
    use core::arch::{asm, x86_64::__cpuid};
    if __cpuid(1).ecx >> 31 == 0 {
        return None;
    }
    let select = |key: u16| asm!("out dx, ax", in("dx") 0x510u16, in("ax") key, options(nomem, nostack));
    let byte = || {
        let value: u8;
        asm!("in al, dx", in("dx") 0x511u16, out("al") value, options(nomem, nostack));
        value
    };
    let number = || u32::from_be_bytes([byte(), byte(), byte(), byte()]);
    select(0);
    if [byte(), byte(), byte(), byte()] != *b"QEMU" {
        return None;
    }
    select(0x19);
    for _ in 0..number().min(1024) {
        let (size, key) = (number(), number() >> 16);
        let name: [u8; 56] = core::array::from_fn(|_| byte());
        if size == 12 && name.starts_with(b"opt/os/bildschirm\0") {
            select(key as u16);
            let [width, height, wide] = [number(), number(), number()];
            return (width >= 640 && height >= 480 && wide <= 10_000).then_some(((width, height), wide));
        }
    }
    None
}

unsafe fn find_framebuffer(locate: LocateProtocol) -> Framebuffer {
    let none = Framebuffer { base: 0, width: 0, height: 0, stride: 0, bgr: 0, dpi: 0 };
    let mut found = ptr::null_mut();
    if locate(&GOP_GUID, ptr::null_mut(), &mut found) != 0 {
        return none;
    }
    let output = found as *mut GraphicsOutput;
    choose_mode(output, locate);
    let mode = &*(*output).mode;
    let info = &*mode.info;
    if info.format > 1 {
        return none;
    }
    Framebuffer {
        base: mode.base,
        width: info.width,
        height: info.height,
        stride: info.stride,
        bgr: info.format,
        dpi: native_size(locate).filter(|found| found.1 > 0).map_or(0, |(_, wide)| info.width * 254 / (wide * 10)),
    }
}

fn fail(message: &str) -> ! {
    print("Startfehler: ");
    print(message);
    loop {
        core::hint::spin_loop();
    }
}

/// Höchstens bis `ExitBootServices` erlaubt.
fn print(message: &str) {
    unsafe {
        let out = CON_OUT;
        if !out.is_null() {
            for c in message.chars() {
                let text = [c as u16, 0];
                ((*out).output_string)(out, text.as_ptr());
            }
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    fail("unerwarteter Fehler im Startprogramm")
}
