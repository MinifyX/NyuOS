// SPDX-License-Identifier: GPL-2.0-or-later
//! Versucht, aus seinem Prozess auszubrechen oder das System lahmzulegen. Nur für
//! `run.py --test`. Das erste Wort der Befehlszeile wählt den Versuch, welche Ergebnisse
//! richtig sind, steht in `kernel/src/selftest/programs.rs`.
#![no_std]
#![no_main]
use core::{arch::asm, hint::black_box, ptr::{null, null_mut},
    sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst}};
use nt::{access::*, job::*, lock::*, notify::*, offset::*, option::*, window::*, *};
use programs::*;

programs::entry!(main);

const KERNEL: u64 = 0xffff_ffff_8000_0000;
const DIRECT: u64 = 0xffff_8000_0000_0000;
const USER_END: u64 = 0x7fff_ffff_0000;
const ENDLESS: *const i64 = core::ptr::null();
/// Ein Eintrag fürs Ereignisprotokoll. Dazu gehört der Text `Quelle\0Text\0`.
static EVENT: event::EventHead = event::EventHead { channel: 2, level: 4, id: 7, category: 0, named: 0, text: 12, data: 0 };

fn main() {
    let mut words = arguments().split(|&c| c == u16::from(b' '));
    let mut text = [0u8; 32];
    let word = words.next().unwrap_or(&[]);
    for (to, from) in text.iter_mut().zip(word) {
        *to = *from as u8;
    }
    let number = words.next().unwrap_or(&[]).iter()
        .fold(0u64, |n, &c| n * 10 + u64::from(c) - u64::from(b'0'));
    unsafe { run(&text[..word.len()], number) }
}

unsafe fn run(name: &[u8], number: u64) {
    match name {
        b"kernel-lesen" => drop((black_box(DIRECT) as *const u64).read_volatile()),
        b"kernel-schreiben" => (black_box(KERNEL) as *mut u64).write_volatile(1),
        b"kernel-springen" => call(KERNEL),
        b"kein-kanonisch" => call(1 << 47),
        b"code-schreiben" => (main as fn() as usize as *mut u8).write_volatile(0xc3),
        b"stapel-ausfuehren" => {
            let code = black_box([0xc3u8; 16]);
            call(code.as_ptr() as u64);
        }
        b"nullzeiger" => drop((black_box(8u64) as *const u64).read_volatile()),
        b"stapel" => drop(black_box(recurse(0))),
        b"cli" => asm!("cli"),
        b"hlt" => asm!("hlt"),
        b"cr3" => asm!("mov cr3, {}", in(reg) 0u64),
        b"port" => asm!("out dx, al", in("dx") 0x64u16, in("al") 0xfeu8),
        b"msr" => asm!("wrmsr", in("ecx") 0xc000_0082u32, in("eax") 0, in("edx") 0),
        b"swapgs" => asm!("swapgs"),
        b"sysret" => asm!("sysretq", in("rcx") 0, in("r11") 0),
        b"interrupt" => asm!("int 14"),
        b"geraet" => asm!("int 32"),
        b"int3" => asm!("int3"),
        b"einzelschritt" => {
            asm!("pushfq", "or qword ptr [rsp], 0x100", "popfq", "nop", "nop")
        }
        b"division" => {
            asm!("div {0:e}", in(reg) 0, inout("eax") 1 => _, inout("edx") 0 => _)
        }
        b"befehl" => asm!("ud2"),
        b"richtung" => asm!("std", "ud2"),
        b"avx" => asm!("vxorps ymm0, ymm0, ymm0"),
        b"sgdt" => {
            let mut table = [0u8; 10];
            asm!("sgdt [{}]", in(reg) &mut table);
        }
        b"ausrichtung" => {
            // Setzt AC. Krumme Adressen bleiben trotzdem erlaubt.
            let data = black_box([0u64; 2]);
            asm!("pushfq", "or qword ptr [rsp], 0x40000", "popfq", "mov eax, [{}]",
                in(reg) (data.as_ptr() as u64) + 1, out("eax") _);
        }
        b"pruefen" => check(),
        b"flaggen" => flags(),
        b"speicher" => exhaust_memory(),
        b"speicher-halten" => {
            exhaust_memory();
            idle(0)
        }
        b"netzflut" => network_flood(),
        b"ton" => sounds(),
        b"handles" => exhaust_handles(),
        b"threads" => threads(),
        b"thread-flut" => thread_flood(),
        b"schnellende" => asm!("int 0x29", in("ecx") 7),
        b"alleine" => alone(),
        b"gleiche-adresse" => same_address(number),
        b"dienste" => {
            services();
            shared();
        }
        b"namen-halten" => {
            named("nur-admin", OBJ_OPENIF, |target, attributes| NtCreateEvent(target, EVENT_ALL, attributes as u64, 0, 0))
                .unwrap();
            idle(0)
        }
        // 0: Es gehört einem Administrator. 1: Er ist beendet.
        b"namen-fremd" => {
            let wanted = if number == 0 { Status::ACCESS_DENIED } else { Status::OBJECT_NAME_NOT_FOUND };
            assert!(open_event("nur-admin") == Err(wanted));
            if number == 0 {
                assert!(new_event("nur-admin", OBJ_OPENIF) == Err(wanted));
                assert!(new_event("nur-admin", 0) == Err(wanted));
            }
        }
        b"teilen" => {
            sections();
            children();
        }
        b"kind" => child(number),
        b"regeln" => ruled(number),
        b"abbild-ende" => {
            let file = create(r"\??\C:\Benutzer\Nutzer\abbild", GENERIC_READ | GENERIC_WRITE, FILE_OPEN, FILE_SYNCHRONOUS_NONALERT).unwrap();
            let base = view(section(0, PAGE_READWRITE, file).unwrap(), 0, 0, 0, PAGE_READWRITE).unwrap();
            ((base + number) as *mut u8).write_volatile(b'E');
            NtTerminateProcess(CURRENT_PROCESS, Status(4)); // ohne auszublenden
        }
        b"rechner" => registers(number),
        b"zufall" => random_calls(number),
        b"ewig" => loop {
            core::hint::spin_loop();
        },
        b"warten" => wait_forever(),
        b"eingreifen" => interfere(number),
        b"viele" => many(),
        b"dateien" => {
            files();
            watching();
            writing();
        }
        b"fenster" => windows(number as u32),
        b"fenster-halten" => {
            window([50, 50, 300, 200], VISIBLE | CAPTION).unwrap();
            loop {
                NtUserGetMessage(&mut [0; 6], ENDLESS);
            }
        }
        b"muster" => pattern(number),
        b"dauerlesen" => read_forever(1 << 20),
        b"dauerschreiben" => write_forever(number),
        b"platzraub" => crowd(16, robbing),
        b"draengeln" => crowd(100, crowding),
        b"reden" => crowd(12, talking),
        b"tempo" => speed(),
        b"eingesperrt" => exit(Status(confined())),
        b"container" => exit(Status(contained(number))),
        b"ausgang" => exit(Status(number as u32)),
        b"echtzeit" => assert!(priority(16) == Status::SUCCESS),
        _ => exit(Status::INVALID_PARAMETER),
    }
}

unsafe fn call(address: u64) {
    let code: extern "win64" fn() = core::mem::transmute(address);
    black_box(code)();
}
#[allow(unconditional_recursion)]
#[inline(never)]
fn recurse(depth: u64) -> u64 {
    let block = black_box([depth; 32]);
    recurse(depth + 1) + block[3]
}
unsafe fn priority(value: u32) -> Status {
    NtSetInformationThread(CURRENT_THREAD, THREAD_PRIORITY, &value, 4)
}
unsafe fn allocate(size: u64, kind: u32, protection: u32) -> Result<u64, Status> {
    let (mut base, mut size) = (0, size);
    match NtAllocateVirtualMemory(CURRENT_PROCESS, &mut base, 0, &mut size, kind, protection) {
        Status::SUCCESS => Ok(base),
        error => Err(error),
    }
}
unsafe fn event(kind: u32, access: u32) -> u64 {
    let mut handle = 0;
    assert!(NtCreateEvent(&mut handle, access, 0, kind, 0) == Status::SUCCESS);
    handle
}

macro_rules! expect {
    ($call:expr, $status:ident) => {
        let status = $call;
        assert!(status == Status::$status, "{}: {:x}", stringify!($call), status.0);
    };
}

/// Falsche Zeiger, Handles und Rechte. Der Kernel muss jedes Mal nur ablehnen.
unsafe fn check() {
    let mut written = [0; 2];
    let mut write = |buffer: u64, length: u32| {
        NtWriteFile(output(), 0, 0, 0, &mut written, buffer as *const u8, length, 0, 0)
    };
    for bad in [0, 8, 0xffff, KERNEL, DIRECT, USER_END - 1, USER_END, 1 << 47, u64::MAX - 1,
        u64::MAX] {
        expect!(write(bad, 16), ACCESS_VIOLATION);
        expect!(NtQuerySystemTime(bad as *mut u64), ACCESS_VIOLATION);
        expect!(NtCreateEvent(bad as *mut u64, EVENT_ALL, 0, 0, 0), ACCESS_VIOLATION);
        expect!(NtDelayExecution(0, bad as *const i64), ACCESS_VIOLATION);
        expect!(NtAllocateVirtualMemory(CURRENT_PROCESS, bad as *mut u64, 0, bad as *mut u64,
            MEM_COMMIT, PAGE_READWRITE), ACCESS_VIOLATION);
    }
    // Eigener, aber schreibgeschützter Speicher, auch über die Seitengrenze hinweg.
    expect!(NtQuerySystemTime(main as fn() as usize as *mut u64), ACCESS_VIOLATION);
    let two = allocate(8192, MEM_COMMIT, PAGE_READWRITE).unwrap();
    let (mut second, mut size, mut old) = (two + 4096, 4096, 0);
    expect!(NtProtectVirtualMemory(CURRENT_PROCESS, &mut second, &mut size, PAGE_READONLY,
        &mut old), SUCCESS);
    assert!(old == PAGE_READWRITE);
    expect!(NtQuerySystemTime((two + 4092) as *mut u64), ACCESS_VIOLATION);
    expect!(NtQuerySystemTime((two + 4088) as *mut u64), SUCCESS);
    expect!(write(two + 8188, 8), ACCESS_VIOLATION);
    // Zeigt der Stapel ins Leere, fehlen die hinteren Parameter.
    let status: u64;
    asm!("mov {old}, rsp", "mov rsp, {bad}", "syscall", "mov rsp, {old}", old = out(reg) _,
        bad = in(reg) KERNEL, inout("rax") u64::from(number::NtWriteFile) => status,
        in("r10") 4, in("rdx") 0, in("r8") 0, in("r9") 0, out("rcx") _, out("r11") _);
    assert!(status as u32 == Status::ACCESS_VIOLATION.0);
    // Unbekannte Nummern
    for number in [SYSCALLS, 0x1000, u32::MAX] {
        let status: u32;
        asm!("syscall", inout("eax") number => status, out("rcx") _, out("r11") _);
        assert!(status == Status::INVALID_SYSTEM_SERVICE.0);
    }

    // Handles
    for bad in [0, 0x400, 0xffff_fffc, 0x1_0000_0004, KERNEL, u64::MAX - 6] {
        expect!(NtClose(bad), INVALID_HANDLE);
        expect!(NtSetEvent(bad, null_mut()), INVALID_HANDLE);
    }
    // Die festen Handles für Tokens (-4 bis -6) taugen nur zum Ansehen.
    for fixed in [u64::MAX - 3, u64::MAX - 4, u64::MAX - 5] {
        expect!(NtClose(fixed), SUCCESS);
        expect!(NtSetEvent(fixed, null_mut()), INVALID_HANDLE);
        let mut copy = 0;
        expect!(NtDuplicateObject(CURRENT_PROCESS, fixed, CURRENT_PROCESS, &mut copy, 0, 0, 2), INVALID_HANDLE);
    }
    expect!(NtSetEvent(output(), null_mut()), OBJECT_TYPE_MISMATCH);
    expect!(NtTerminateProcess(CURRENT_THREAD, Status(1)), OBJECT_TYPE_MISMATCH);
    expect!(NtWaitForSingleObject(output(), 0, &0), OBJECT_TYPE_MISMATCH);
    let mut handle = 0;
    // Ein Recht, das es bei Ereignissen nicht gibt, fällt beim Anlegen weg. Melden darf man es damit nicht.
    expect!(NtCreateEvent(&mut handle, 0x200, 0, 0, 0), SUCCESS);
    expect!(NtSetEvent(handle, null_mut()), ACCESS_DENIED);
    expect!(NtClose(handle), SUCCESS);

    // Ein Handle ohne Schreibrecht bekommt auch als Kopie keines.
    let weak = event(0, SYNCHRONIZE);
    expect!(NtSetEvent(weak, null_mut()), ACCESS_DENIED);
    let mut copy = 0;
    let mut duplicate = |access, options| {
        NtDuplicateObject(CURRENT_PROCESS, weak, CURRENT_PROCESS, &mut copy, access, 0, options)
    };
    expect!(duplicate(EVENT_ALL, 0), ACCESS_DENIED);
    expect!(duplicate(GENERIC_ALL, 0), ACCESS_DENIED);
    expect!(duplicate(MAXIMUM_ALLOWED, 0), SUCCESS);
    expect!(NtSetEvent(copy, null_mut()), ACCESS_DENIED);
    expect!(NtDuplicateObject(CURRENT_PROCESS, weak, CURRENT_PROCESS, &mut copy, 0, 0,
        DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE), SUCCESS);
    expect!(NtClose(weak), INVALID_HANDLE);
    expect!(NtSetEvent(copy, null_mut()), ACCESS_DENIED);

    // Die Quelle wird auch dann geschlossen, wenn das Kopieren scheitert.
    let weak = event(0, SYNCHRONIZE);
    expect!(NtDuplicateObject(CURRENT_PROCESS, weak, CURRENT_PROCESS, &mut copy, EVENT_ALL, 0,
        DUPLICATE_CLOSE_SOURCE), ACCESS_DENIED);
    expect!(NtClose(weak), INVALID_HANDLE);
    // Wer den Prozess abfragen darf, darf es auch eingeschränkt, aber nicht mehr.
    for access in [PROCESS_QUERY_INFORMATION, GENERIC_READ, GENERIC_EXECUTE] {
        let mut data = [0u64; 6];
        expect!(NtDuplicateObject(CURRENT_PROCESS, CURRENT_PROCESS, CURRENT_PROCESS, &mut copy,
            access, 0, 0), SUCCESS);
        expect!(NtQueryInformationProcess(copy, PROCESS_BASIC_INFORMATION, data.as_mut_ptr(), 48,
            null_mut()), SUCCESS);
        let (mut base, mut size) = (0, 4096);
        expect!(NtAllocateVirtualMemory(copy, &mut base, 0, &mut size, MEM_COMMIT, PAGE_READWRITE),
            ACCESS_DENIED);
    }
    // Beschreibung ohne Namen, wie sie Windows-Programme übergeben
    let mut unnamed = Attributes::new(null());
    unnamed.flags = OBJ_INHERIT;
    expect!(NtCreateEvent(&mut copy, EVENT_ALL, &raw const unnamed as u64, 0, 0), SUCCESS);
    expect!(NtCreateEvent(&mut copy, EVENT_ALL, KERNEL, 0, 0), ACCESS_VIOLATION);

    // Ereignisse: Automatische gelten genau einmal.
    let auto = event(1, EVENT_ALL);
    let mut previous = 7;
    expect!(NtWaitForSingleObject(auto, 0, &0), TIMEOUT);
    expect!(NtWaitForSingleObject(auto, 0, &-20_000), TIMEOUT);
    expect!(NtSetEvent(auto, &mut previous), SUCCESS);
    assert!(previous == 0);
    expect!(NtWaitForSingleObject(auto, 0, ENDLESS), SUCCESS);
    expect!(NtWaitForSingleObject(auto, 0, &0), TIMEOUT);
    expect!(NtSetEvent(auto, null_mut()), SUCCESS);
    expect!(NtResetEvent(auto, &mut previous), SUCCESS);
    assert!(previous == 1);
    expect!(NtWaitForSingleObject(auto, 0, &0), TIMEOUT);
    expect!(NtWaitForSingleObject(auto, 0, &i64::MIN.wrapping_add(1).wrapping_abs().min(1)),
        TIMEOUT); // Zeitpunkt in der Vergangenheit

    memory();

    // Echtzeit und Token
    expect!(priority(15), SUCCESS);
    expect!(priority(8), SUCCESS);
    expect!(priority(16), PRIVILEGE_NOT_HELD);
    expect!(priority(31), PRIVILEGE_NOT_HELD);
    expect!(priority(0), INVALID_PARAMETER);
    expect!(priority(32), INVALID_PARAMETER);
    let (mut token, mut buffer, mut needed) = (0, [0u8; 64], 0);
    expect!(NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, &mut token), SUCCESS);
    expect!(NtQueryInformationToken(token, TOKEN_PRIVILEGES, buffer.as_mut_ptr(), 64,
        &mut needed), SUCCESS);
    assert!(needed == 4 && buffer[..4] == [0; 4], "unerwartete Privilegien");
    expect!(NtQueryInformationToken(token, TOKEN_USER, buffer.as_mut_ptr(), 4, &mut needed),
        BUFFER_TOO_SMALL);
    expect!(NtQueryInformationToken(token, TOKEN_USER, buffer.as_mut_ptr(), 64, &mut needed),
        SUCCESS);
    assert!(needed == 16 + 8 + 5 * 4 && buffer[16..18] == [1, 5], "falsche SID");
}

/// Speicher, der beschreibbar und ausführbar sein soll, ist in Wahrheit immer nur eins von beidem. Zu merken ist davon nichts.
unsafe fn turning() {
    static READY: AtomicU64 = AtomicU64::new(0);
    const ROUNDS: u32 = 300;
    let page = allocate(0x3000, MEM_COMMIT, PAGE_EXECUTE_READWRITE).unwrap();
    // mov eax, ZAHL; ret
    let write = |at: u64, value: u32| {
        let mut code = [0xb8, 0, 0, 0, 0, 0xc3];
        code[1..5].copy_from_slice(&value.to_le_bytes());
        (at as *mut [u8; 6]).write_volatile(code);
    };
    let run = |at: u64| core::mem::transmute::<u64, extern "sysv64" fn() -> u32>(at)();
    for value in 0..ROUNDS {
        write(page + 0x1ffd, value); // über die Grenze zweier Seiten
        assert!(run(page + 0x1ffd) == value);
    }
    // Auch der Kernel schreibt dorthin, gleich nach dem Ausführen
    write(page, 5);
    assert!(run(page) == 5);
    expect!(NtQuerySystemTime((page + 1) as *mut u64), SUCCESS);
    let mut count = 0;
    write(page, 6);
    assert!(run(page) == 6);
    expect!(NtWriteVirtualMemory(CURRENT_PROCESS, page + 1, [9u8].as_ptr(), 1, &mut count), SUCCESS);
    assert!(run(page) == 9);
    let mut about = [0u64; 6];
    expect!(NtQueryVirtualMemory(CURRENT_PROCESS, page, 0, &mut about, 48, null_mut()), SUCCESS);
    assert!((about[4] >> 32) as u32 == PAGE_EXECUTE_READWRITE && about[3] == 0x3000);
    // Einer schreibt, ein anderer führt daneben aus.
    extern "win64" fn other(page: u64) -> ! {
        let run = unsafe { core::mem::transmute::<u64, extern "sysv64" fn() -> u32>(page + 0x100) };
        while READY.load(SeqCst) == 0 {
            assert!(run() == 77);
        }
        exit(Status::SUCCESS)
    }
    write(page + 0x100, 77);
    let mut helper = 0;
    expect!(thread(&mut helper, other, page), SUCCESS);
    for value in 0..ROUNDS {
        write(page + 0x200, value);
        assert!(run(page + 0x200) == value);
    }
    READY.store(1, SeqCst);
    expect!(NtWaitForSingleObject(helper, 0, ENDLESS), SUCCESS);
    expect!(NtClose(helper), SUCCESS);
    // Rechte ändern geht wie sonst, danach gelten nur noch die neuen.
    let (mut base, mut size, mut old) = (page, 0x1000, 0);
    expect!(NtProtectVirtualMemory(CURRENT_PROCESS, &mut base, &mut size, PAGE_READONLY, &mut old), SUCCESS);
    assert!(old == PAGE_EXECUTE_READWRITE);
    expect!(NtQuerySystemTime(page as *mut u64), ACCESS_VIOLATION);
    expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut base, &mut 0, MEM_RELEASE), SUCCESS);
}

unsafe fn memory() {
    let me = CURRENT_PROCESS;
    // Nie beschreibbar und ausführbar zugleich, nacheinander aber schon.
    turning();
    let code = allocate(4096, MEM_COMMIT, PAGE_READWRITE).unwrap();
    assert!((0..512).all(|i| (code as *const u64).add(i).read() == 0), "Speicher nicht leer");
    (code as *mut u8).write(0xc3);
    let (mut base, mut size, mut old) = (code, 4096, 0);
    expect!(NtProtectVirtualMemory(me, &mut base, &mut size, PAGE_EXECUTE_READ, &mut old),
        SUCCESS);
    call(code);

    // Nur reserviert: noch nicht benutzbar, teilweise belegbar.
    let area = allocate(1 << 20, MEM_RESERVE, PAGE_READWRITE).unwrap();
    assert!(area % 0x1_0000 == 0);
    expect!(NtQuerySystemTime(area as *mut u64), ACCESS_VIOLATION);
    let (mut base, mut size) = (area + 0x5123, 1);
    expect!(NtAllocateVirtualMemory(me, &mut base, 0, &mut size, MEM_COMMIT, PAGE_READWRITE),
        SUCCESS);
    assert!(base == area + 0x5000 && size == 4096);
    expect!(NtQuerySystemTime(base as *mut u64), SUCCESS);
    expect!(NtQuerySystemTime((base + 4096) as *mut u64), ACCESS_VIOLATION);
    // A guard page reports the first access of the kernel as well, and only then it is open.
    for wrong in [0x101, 0x102, 0x110, 0x120, 0x140, 0x180, 0x204, 0x304] {
        assert!(allocate(4096, MEM_COMMIT, wrong) == Err(Status::INVALID_PAGE_PROTECTION), "{wrong:x}");
    }
    let guard = allocate(3 * 4096, MEM_COMMIT, PAGE_READWRITE | 0x100).unwrap();
    for page in 0..3 {
        expect!(NtQuerySystemTime((guard + page * 4096) as *mut u64), GUARD_PAGE_VIOLATION);
        expect!(NtQuerySystemTime((guard + page * 4096) as *mut u64), SUCCESS);
    }
    let (mut at, mut size) = (area, 8192);
    expect!(NtProtectVirtualMemory(me, &mut at, &mut size, PAGE_READONLY, &mut old),
        NOT_COMMITTED);
    expect!(NtAllocateVirtualMemory(me, &mut at, 0, &mut size, MEM_RESERVE, PAGE_READWRITE),
        CONFLICTING_ADDRESSES);
    let (mut at, mut size) = (area + 4096, 0);
    expect!(NtFreeVirtualMemory(me, &mut at, &mut size, MEM_RELEASE), FREE_VM_NOT_AT_BASE);
    let (mut at, mut size) = (base, 4096);
    expect!(NtFreeVirtualMemory(me, &mut at, &mut size, MEM_DECOMMIT), SUCCESS);
    expect!(NtQuerySystemTime(base as *mut u64), ACCESS_VIOLATION);
    let (mut at, mut size) = (area, 0);
    expect!(NtFreeVirtualMemory(me, &mut at, &mut size, MEM_RELEASE), SUCCESS);
    assert!(size == 1 << 20);
    expect!(NtFreeVirtualMemory(me, &mut at, &mut 0, MEM_RELEASE), MEMORY_NOT_ALLOCATED);
    expect!(NtFreeVirtualMemory(me, &mut at, &mut 4096, MEM_DECOMMIT), MEMORY_NOT_ALLOCATED);
    let high = allocate(8192, MEM_COMMIT | MEM_RESERVE | MEM_TOP_DOWN, PAGE_READWRITE).unwrap();
    (high as *mut u8).write(5);
    let (mut at, mut size) = (high, 8192);
    expect!(NtAllocateVirtualMemory(me, &mut at, 0, &mut size, MEM_RESET, PAGE_READWRITE), SUCCESS);
    expect!(NtAllocateVirtualMemory(me, &mut 0x5000_0000, 0, &mut size, MEM_RESET, PAGE_READWRITE),
        CONFLICTING_ADDRESSES);

    // Adressen, die ein Programm nie bekommen darf.
    for (start, size) in [(KERNEL, 4096), (DIRECT, 4096), (USER_END, 4096), (0x1000, 4096),
        (USER_END - 0x1_0000, 0x2_0000), (0x1_0000, u64::MAX - 0x1_0000), (1 << 40, u64::MAX)] {
        let (mut base, mut size) = (start, size);
        expect!(NtAllocateVirtualMemory(me, &mut base, 0, &mut size, MEM_RESERVE | MEM_COMMIT,
            PAGE_READWRITE), INVALID_PARAMETER);
        let (mut base, mut size) = (start, size);
        let status = NtFreeVirtualMemory(me, &mut base, &mut size, MEM_DECOMMIT);
        assert!(status != Status::SUCCESS, "fremder Speicher freigegeben: {start:x}");
        let status = NtProtectVirtualMemory(me, &mut base, &mut size, PAGE_READWRITE, &mut old);
        assert!(status != Status::SUCCESS, "fremder Speicher geändert: {start:x}");
    }
    // Grenzen für die Adresse: Sie gelten, und keine führt aus dem eigenen Bereich hinaus.
    let within = |reach: &[u64; 3], size: u64| {
        let (mut base, mut size) = (0, size);
        let status = NtAllocateVirtualMemoryEx(me, &mut base, &mut size, MEM_RESERVE, PAGE_READWRITE, &[1, reach.as_ptr() as u64], 1);
        (status, base)
    };
    for reach in [[0x1000_0000, 0x1fff_ffff, 0], [0, USER_END - 1, 1 << 30], [1 << 40, 0, 1 << 21], [0, 0x7fff_ffff, 0]] {
        let (status, mut base) = within(&reach, 0x3_0000);
        assert!(status == Status::SUCCESS && base >= reach[0] && base % reach[2].max(0x1_0000) == 0 && (reach[1] == 0 || base + 0x3_0000 - 1 <= reach[1]), "{reach:x?}: {:x} {base:x}", status.0);
        expect!(NtFreeVirtualMemory(me, &mut base, &mut 0, MEM_RELEASE), SUCCESS);
    }
    for reach in [[KERNEL, 0, 0], [0, KERNEL - 1, 0], [0, u64::MAX, 0], [DIRECT, KERNEL - 1, 0], [USER_END, 0, 0], [0, USER_END + 0xffff, 0], [0, 0, 3 << 16], [0, 0, 4096], [0, 4, 0]] {
        assert!(within(&reach, 0x3_0000).0 == Status::INVALID_PARAMETER, "{reach:x?}");
    }
    assert!(within(&[0x1000_0000, 0x1000_ffff, 0], 0x3_0000).0 == Status::INVALID_PARAMETER && within(&[0, 0, 1 << 46], u64::MAX / 2).0 != Status::SUCCESS);
    assert!(within(&[0, 0, 1 << 63], 4096).0 == Status::CONFLICTING_ADDRESSES);
    for list in [KERNEL, 8, u64::MAX - 7] {
        expect!(NtAllocateVirtualMemoryEx(me, &mut 0, &mut 4096, MEM_RESERVE, PAGE_READWRITE, list as *const [u64; 2], 1), ACCESS_VIOLATION);
        expect!(NtAllocateVirtualMemoryEx(me, &mut 0, &mut 4096, MEM_RESERVE, PAGE_READWRITE, &[1, list], 1), ACCESS_VIOLATION);
    }
    expect!(NtAllocateVirtualMemoryEx(me, &mut 0, &mut 4096, MEM_RESERVE, PAGE_READWRITE, &[1, 0], u32::MAX), INVALID_PARAMETER);
    // Riesige Reservierungen kosten nichts, belegen lassen sie sich nicht.
    let huge = allocate(1 << 45, MEM_RESERVE, PAGE_READWRITE).unwrap();
    let (mut base, mut size) = (huge, 1 << 45);
    expect!(NtAllocateVirtualMemory(me, &mut base, 0, &mut size, MEM_COMMIT, PAGE_READWRITE),
        NO_MEMORY);
    expect!(NtFreeVirtualMemory(me, &mut base, &mut size, MEM_DECOMMIT), SUCCESS);
    expect!(NtFreeVirtualMemory(me, &mut base, &mut 0, MEM_RELEASE), SUCCESS);
}

/// Mit gesetzten Flags in den Kernel: Er darf sich davon nicht beeinflussen lassen.
unsafe fn flags() {
    let mut time = 0u64;
    let target: *mut u64 = &mut time;
    for flag in [0x400u64, 0x4_0000, 0x4000, 0x4_4400] {
        for _ in 0..50 {
            let (status, after): (u64, u64);
            asm!("pushfq", "or [rsp], {flag}", "popfq", "syscall",
                "pushfq", "pop {after}", "pushfq", "and qword ptr [rsp], ~0x44400", "popfq",
                flag = in(reg) flag, after = out(reg) after,
                inout("rax") u64::from(number::NtQuerySystemTime) => status,
                in("r10") target, out("rcx") _, out("r11") _);
            assert!(status == 0 && after & flag == flag, "Flags verändert: {after:x}");
        }
    }
}

/// Fordert Speicher an, bis nichts mehr da ist. Der Kernel braucht trotzdem noch welchen.
unsafe fn exhaust_memory() {
    let mut size = 16 << 20;
    let mut total = 0;
    while size >= 4096 {
        match allocate(size, MEM_COMMIT, PAGE_READWRITE) {
            Ok(_) => total += size,
            Err(status) => {
                assert!(status == Status::NO_MEMORY);
                size /= 2;
            }
        }
    }
    let mut handle = 0;
    expect!(NtCreateEvent(&mut handle, EVENT_ALL, 0, 0, 0), NO_MEMORY);
    let status = thread(&mut handle, idle, 0);
    assert!(status == Status::NO_MEMORY);
    println!("Belegt: {} MiB", total >> 20);
}

unsafe fn exhaust_handles() {
    let mut count = 0;
    let mut handle = 0;
    loop {
        match NtCreateEvent(&mut handle, EVENT_ALL, 0, 0, 0) {
            Status::SUCCESS => count += 1,
            Status::INSUFFICIENT_RESOURCES => break,
            other => panic!("{:x}", other.0),
        }
    }
    assert!(count > 10_000);
    expect!(NtClose(handle), SUCCESS);
    expect!(NtCreateEvent(&mut handle, EVENT_ALL, 0, 0, 0), SUCCESS);
}

unsafe fn thread(handle: &mut u64, entry: extern "win64" fn(u64) -> !, argument: u64) -> Status {
    NtCreateThreadEx(handle, THREAD_ALL, 0, CURRENT_PROCESS, entry, argument, 0, 0, 0, 65536, 0)
}
extern "win64" fn idle(_: u64) -> ! {
    loop {
        unsafe { NtDelayExecution(0, &-(1 << 60)) };
    }
}
extern "win64" fn spin(_: u64) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
extern "win64" fn count(event: u64) -> ! {
    static TOTAL: AtomicU32 = AtomicU32::new(0);
    unsafe {
        assert!(thread_block(TEB_SELF) != 0 && thread_block(TEB_PEB) == process_block());
        for _ in 0..100 {
            TOTAL.fetch_add(1, SeqCst);
            NtYieldExecution();
        }
        if TOTAL.load(SeqCst) == 800 {
            NtSetEvent(event, null_mut());
        }
        NtTerminateThread(CURRENT_THREAD, Status(5));
    }
    unreachable!()
}

unsafe fn threads() {
    let done = event(0, EVENT_ALL);
    let mut handles = [0; 8];
    for handle in &mut handles {
        expect!(thread(handle, count, done), SUCCESS);
    }
    for handle in handles {
        expect!(NtWaitForSingleObject(handle, 0, ENDLESS), SUCCESS);
        expect!(NtClose(handle), SUCCESS);
    }
    expect!(NtWaitForSingleObject(done, 0, &0), SUCCESS);
    // Einzelne Threads beenden, ob sie rechnen oder schlafen.
    for entry in [spin as extern "win64" fn(u64) -> !, idle] {
        let mut handle = 0;
        expect!(thread(&mut handle, entry, 0), SUCCESS);
        sleep(2);
        expect!(NtTerminateThread(handle, Status(1)), SUCCESS);
        expect!(NtWaitForSingleObject(handle, 0, ENDLESS), SUCCESS);
    }
    // Ungültige Startadressen
    let mut handle = 0;
    for bad in [0u64, KERNEL, USER_END, 1 << 47] {
        let entry: extern "win64" fn(u64) -> ! = core::mem::transmute(bad.max(1));
        expect!(thread(&mut handle, entry, 0), INVALID_PARAMETER);
    }
    // Der letzte Thread bestimmt das Ergebnis, wenn niemand den Prozess beendet.
    NtTerminateThread(CURRENT_THREAD, Status(77));
}

/// Speicher an einer festen Adresse, die gleichzeitig auch andere Programme benutzen.
unsafe fn same_address(number: u64) {
    let (mut base, mut size) = (0x5_0000_0000, 4096);
    expect!(NtAllocateVirtualMemory(CURRENT_PROCESS, &mut base, 0, &mut size,
        MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE), SUCCESS);
    let place = base as *mut u64;
    for round in 0..100 {
        place.write_volatile(number << 32 | round);
        sleep(1);
        assert!(place.read_volatile() == number << 32 | round, "fremder Speicher");
    }
}

/// Beendet alle anderen Threads, egal was sie gerade tun, und läuft selbst weiter.
unsafe fn alone() {
    static FLAG: AtomicU32 = AtomicU32::new(0);
    extern "win64" fn raise(_: u64) -> ! {
        FLAG.store(1, SeqCst);
        idle(0)
    }
    /// Startet ununterbrochen neue Threads. Keiner darf entwischen.
    extern "win64" fn breed(_: u64) -> ! {
        let mut handle = 0;
        loop {
            unsafe {
                if thread(&mut handle, breed_child, 0) == Status::SUCCESS {
                    NtClose(handle);
                }
            }
        }
    }
    extern "win64" fn breed_child(_: u64) -> ! {
        loop {
            FLAG.fetch_add(1, SeqCst);
            sleep(1);
        }
    }
    // Warten mit Frist 0 gibt die CPU ab, sonst käme der neue Thread noch nicht dran.
    let mut handles = [0; 5];
    expect!(thread(&mut handles[0], raise, 0), SUCCESS);
    // Gezählt statt gemessen: Zeit vergeht auch, wenn der PC die virtuelle Maschine anhält.
    let mut calls = 0;
    while FLAG.load(SeqCst) == 0 {
        NtDelayExecution(0, &0);
        calls += 1;
    }
    assert!(calls <= 20, "Sleep(0) gibt nicht ab: {calls} Aufrufe");

    // Obere Hälfte eines 32-Bit-Werts ist laut Windows-Konvention beliebig.
    type Create = unsafe extern "win64" fn(*mut u64, u32, u64, u64, extern "win64" fn(u64) -> !, u64,
        u64, u64, u64, u64, u64) -> Status;
    let create: Create = core::mem::transmute(NtCreateThreadEx as *const ());
    expect!(create(&mut handles[1], THREAD_ALL, 0, CURRENT_PROCESS, spin, 0, 0xdead_beef << 32, 0, 0,
        65536, 0), SUCCESS);
    // Größe des Stapels in der ersten der beiden Angaben
    extern "win64" fn deep(_: u64) -> ! {
        let size = thread_block(TEB_STACK_BASE) - thread_block(TEB_STACK_LIMIT);
        assert!(size >= 1 << 20, "Stapel hat nur {size} Bytes");
        FLAG.store(77, SeqCst);
        idle(0)
    }
    expect!(create(&mut handles[2], THREAD_ALL, 0, CURRENT_PROCESS, deep, 0, 0, 0, 1 << 20, 0, 0),
        SUCCESS);
    while FLAG.load(SeqCst) != 77 {
        sleep(1);
    }
    let mut none = 0;
    expect!(create(&mut none, 0x100_0000, 0, CURRENT_PROCESS, spin, 0, 0, 0, 0, 65536, 0),
        ACCESS_DENIED);
    expect!(thread(&mut handles[3], wait_on, event(0, EVENT_ALL)), SUCCESS);
    for _ in 0..12 {
        expect!(thread(&mut handles[4], breed, 0), SUCCESS);
        sleep(12);
        expect!(NtTerminateProcess(0, Status(3)), SUCCESS);
        for handle in handles {
            expect!(NtWaitForSingleObject(handle, 0, ENDLESS), SUCCESS);
        }
        sleep(5);
        let still = FLAG.load(SeqCst);
        sleep(5);
        assert!(FLAG.load(SeqCst) == still, "Ein Thread ist entwischt");
    }
    exit(Status(5));
}

/// Alles, was zuerst für Windows-Programme dazukam.
unsafe fn services() {
    let me = CURRENT_PROCESS;
    let now = &0i64 as *const i64;
    // Speicher abfragen: belegt, reserviert, frei, Code
    let mut found = [0u64; 6];
    let mut query = |address: u64| {
        let status = NtQueryVirtualMemory(me, address, 0, &mut found, 48, null_mut());
        (status, found)
    };
    let (mut base, mut size) = (0, 0x8000);
    expect!(NtAllocateVirtualMemory(me, &mut base, 0, &mut size, MEM_RESERVE, PAGE_READWRITE), SUCCESS);
    let (mut middle, mut part) = (base + 0x2000, 0x3000);
    expect!(NtAllocateVirtualMemory(me, &mut middle, 0, &mut part, MEM_COMMIT, PAGE_READWRITE), SUCCESS);
    let (mut last, mut one, mut old) = (base + 0x4000, 0x1000, 0);
    expect!(NtProtectVirtualMemory(me, &mut last, &mut one, PAGE_READONLY, &mut old), SUCCESS);
    let write = u64::from(PAGE_READWRITE) << 32 | u64::from(MEM_COMMIT);
    let read = u64::from(PAGE_READONLY) << 32 | u64::from(MEM_COMMIT);
    for (offset, start, length, state) in [(0u64, 0u64, 0x2000u64, u64::from(MEM_RESERVE)),
        (0x1fff, 0x1000, 0x1000, MEM_RESERVE.into()), (0x2001, 0x2000, 0x2000, write),
        (0x3000, 0x3000, 0x1000, write), (0x4000, 0x4000, 0x1000, read),
        (0x5000, 0x5000, 0x3000, MEM_RESERVE.into())] {
        let (status, region) = query(base + offset);
        assert!(status == Status::SUCCESS && region[0] == base + start && region[1] == base
            && region[3] == length && region[4] == state, "{offset:x}: {region:x?}");
    }
    let code = query(services as *const () as u64).1;
    assert!(code[4] == u64::from(PAGE_EXECUTE_READ) << 32 | u64::from(MEM_COMMIT), "{code:x?}");
    // Der ganze Adressraum lückenlos bis zum Ende
    let (mut at, mut steps) = (0, 0);
    while at < USER_END {
        let (status, region) = query(at);
        assert!(status == Status::SUCCESS && region[0] == at && region[3] > 0, "{at:x}: {region:x?}");
        (at, steps) = (at + region[3], steps + 1);
    }
    assert!(at == USER_END && steps > 10);
    for address in [USER_END, KERNEL, u64::MAX] {
        assert!(query(address).0 == Status::INVALID_PARAMETER);
    }
    expect!(NtQueryVirtualMemory(me, base, 0, KERNEL as *mut _, 48, null_mut()), ACCESS_VIOLATION);
    expect!(NtQueryVirtualMemory(me, base, 0, &mut found, 47, null_mut()), INFO_LENGTH_MISMATCH);
    // Vom Kernel verrät auch die Liste nichts, und sie selbst muss dem Programm gehören.
    let mut list = [base + 0x3000, 0, KERNEL, 7, u64::MAX, 7];
    expect!(NtQueryVirtualMemory(me, 0, MEMORY_WORKING_SET_EX, &mut list, 48, null_mut()), SUCCESS);
    assert!(list[1] & 1 == 1 && [list[3], list[5]] == [0, 0]);
    expect!(NtQueryVirtualMemory(me, 0, MEMORY_WORKING_SET_EX, &mut list, 15, null_mut()), INFO_LENGTH_MISMATCH);
    for place in [KERNEL, USER_END - 16, u64::MAX - 7] {
        expect!(NtQueryVirtualMemory(me, 0, MEMORY_WORKING_SET_EX, place as *mut _, 48, null_mut()), ACCESS_VIOLATION);
    }

    // Uhr
    let (mut first, mut second, mut frequency) = (0, 0, 0);
    expect!(NtQueryPerformanceCounter(&mut first, &mut frequency), SUCCESS);
    sleep(5);
    expect!(NtQueryPerformanceCounter(&mut second, null_mut()), SUCCESS);
    assert!(frequency == 10_000_000 && second - first >= 50_000);

    // Semaphore: zählt, hat eine Obergrenze und verliert dabei nichts.
    let (mut semaphore, mut previous) = (0, 0);
    expect!(NtCreateSemaphore(&mut semaphore, SEMAPHORE_ALL, 0, 5, 3), INVALID_PARAMETER);
    expect!(NtCreateSemaphore(&mut semaphore, SEMAPHORE_ALL, 0, -1, 3), INVALID_PARAMETER);
    expect!(NtCreateSemaphore(&mut semaphore, SEMAPHORE_ALL, 0, 0, 0), INVALID_PARAMETER);
    expect!(NtCreateSemaphore(&mut semaphore, SEMAPHORE_ALL, 0, 1, 3), SUCCESS);
    expect!(NtReleaseSemaphore(semaphore, 3, &mut previous), SEMAPHORE_LIMIT_EXCEEDED);
    expect!(NtReleaseSemaphore(semaphore, 0, &mut previous), INVALID_PARAMETER);
    expect!(NtReleaseSemaphore(semaphore, i32::MIN, &mut previous), INVALID_PARAMETER);
    expect!(NtReleaseSemaphore(semaphore, 2, &mut previous), SUCCESS);
    assert!(previous == 1);
    for _ in 0..3 {
        expect!(NtWaitForSingleObject(semaphore, 0, now), SUCCESS);
    }
    expect!(NtWaitForSingleObject(semaphore, 0, now), TIMEOUT);
    expect!(NtSetEvent(semaphore, null_mut()), OBJECT_TYPE_MISMATCH);
    let mut weak = 0;
    expect!(NtDuplicateObject(me, semaphore, me, &mut weak, SYNCHRONIZE, 0, 0), SUCCESS);
    expect!(NtReleaseSemaphore(weak, 1, null_mut()), ACCESS_DENIED);

    // Zeitgeber: einmal, immer wieder, abgestellt, mit einem Namen
    let (mut timer, mut state) = (0, 0u8);
    expect!(NtCreateTimer(&mut timer, TIMER_ALL, null(), 2), INVALID_PARAMETER);
    expect!(NtCreateTimer(KERNEL as *mut u64, TIMER_ALL, null(), 0), ACCESS_VIOLATION);
    expect!(NtCreateTimer(&mut timer, TIMER_ALL, null(), 1), SUCCESS);
    let soon = -200_000i64;
    expect!(NtSetTimer(semaphore, &soon, 0, 0, 0, 0, null_mut()), OBJECT_TYPE_MISMATCH);
    expect!(NtSetTimer(timer, KERNEL as *const i64, 0, 0, 0, 0, null_mut()), ACCESS_VIOLATION);
    expect!(NtSetTimer(timer, &soon, 0, 0, 0, -1, null_mut()), INVALID_PARAMETER);
    expect!(NtSetTimer(timer, &soon, 1, 0, 0, 0, null_mut()), NOT_IMPLEMENTED);
    expect!(NtQueryPerformanceCounter(&mut first, null_mut()), SUCCESS);
    expect!(NtSetTimer(timer, &soon, 0, 0, 0, 10, &mut state), SUCCESS);
    assert!(state == 0);
    expect!(NtWaitForSingleObject(timer, 0, now), TIMEOUT);
    for _ in 0..3 {
        expect!(NtWaitForSingleObject(timer, 0, null()), SUCCESS);
    }
    expect!(NtQueryPerformanceCounter(&mut second, null_mut()), SUCCESS);
    assert!(second - first >= 390_000); // nach 20, 30 und 40 ms
    sleep(20);
    expect!(NtCancelTimer(timer, &mut state), SUCCESS);
    assert!(state == 1);
    expect!(NtWaitForSingleObject(timer, 0, now), SUCCESS);
    sleep(20);
    expect!(NtWaitForSingleObject(timer, 0, now), TIMEOUT);
    // Eine Uhrzeit, die schon vorbei ist, und eine, die nie kommt
    expect!(NtSetTimer(timer, &1, 0, 0, 0, 0, null_mut()), SUCCESS);
    expect!(NtWaitForSingleObject(timer, 0, null()), SUCCESS);
    for never in [i64::MAX, i64::MIN] {
        expect!(NtSetTimer(timer, &never, 0, 0, 0, i32::MAX, null_mut()), SUCCESS);
        expect!(NtWaitForSingleObject(timer, 0, now), TIMEOUT);
    }
    expect!(NtSetTimer(timer, &soon, 0, 0, 0, 1, null_mut()), SUCCESS);
    NtClose(timer); // läuft noch

    // Threads über ihre Nummer
    let (mut opened, own, nothing) = (0, thread_block(TEB_THREAD_ID), Attributes::unnamed(false));
    expect!(NtOpenThread(&mut opened, THREAD_ALL, &nothing, &[0, own]), SUCCESS);
    expect!(NtWaitForSingleObject(opened, 0, now), TIMEOUT);
    NtClose(opened);
    expect!(NtOpenThread(&mut opened, THREAD_ALL, &nothing, &[4, own]), INVALID_CID);
    expect!(NtOpenThread(&mut opened, THREAD_ALL, &nothing, &[0, 0]), INVALID_CID);
    expect!(NtOpenThread(&mut opened, THREAD_ALL, &nothing, KERNEL as *const [u64; 2]), ACCESS_VIOLATION);

    // Mehrere Objekte: 0 = alle, 1 = eines
    let (a, b) = (event(1, EVENT_ALL), event(1, EVENT_ALL));
    let both = [a, b, semaphore];
    let wait = |count, kind, time| NtWaitForMultipleObjects(count, both.as_ptr(), kind, 0, time);
    assert!(wait(3, 1, now) == Status::TIMEOUT && wait(3, 0, now) == Status::TIMEOUT);
    NtSetEvent(b, null_mut());
    assert!(wait(2, 0, now) == Status::TIMEOUT); // darf b nicht verbrauchen
    assert!(wait(2, 1, now) == Status(1) && wait(2, 1, now) == Status::TIMEOUT);
    NtSetEvent(a, null_mut());
    NtSetEvent(b, null_mut());
    assert!(wait(2, 0, now) == Status::SUCCESS && wait(2, 1, now) == Status::TIMEOUT);
    for (count, kind) in [(0, 1), (65, 1), (u32::MAX, 1), (1, 2)] {
        assert!(wait(count, kind, now) == Status::INVALID_PARAMETER_MIX);
    }
    const MESSAGE: u32 = nt::window::WAIT_ANY_OR_MESSAGE;
    assert!(wait(65, MESSAGE, now) == Status::INVALID_PARAMETER_MIX && wait(0, MESSAGE, now) == Status::TIMEOUT);
    let twice = [a, a];
    expect!(NtWaitForMultipleObjects(2, twice.as_ptr(), 0, 0, now), INVALID_PARAMETER_MIX);
    expect!(NtWaitForMultipleObjects(2, twice.as_ptr(), 1, 0, now), TIMEOUT);
    expect!(NtWaitForMultipleObjects(2, KERNEL as *const u64, 1, 0, now), ACCESS_VIOLATION);
    expect!(NtWaitForMultipleObjects(2, [a, 0x7770].as_ptr(), 1, 0, now), INVALID_HANDLE);

    // Threads warten gleichzeitig auf beides. Jedes Signal gilt genau einmal.
    static PAIR: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
    static PASSED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
    (0..3).for_each(|i| PAIR[i].store(both[i], SeqCst));
    extern "win64" fn either(_: u64) -> ! {
        let handles = [0, 1].map(|i| PAIR[i].load(SeqCst));
        loop {
            let status = unsafe { NtWaitForMultipleObjects(2, handles.as_ptr(), 1, 0, null()) };
            PASSED[status.0 as usize].fetch_add(1, SeqCst);
            unsafe { NtReleaseSemaphore(PAIR[2].load(SeqCst), 1, null_mut()) };
        }
    }
    let mut handles = [0; 3];
    for handle in &mut handles {
        expect!(thread(handle, either, 0), SUCCESS);
    }
    for round in 0..200 {
        expect!(NtSetEvent(both[round % 2], null_mut()), SUCCESS);
        expect!(NtWaitForSingleObject(semaphore, 0, ENDLESS), SUCCESS);
    }
    let passed = [0, 1].map(|i| PASSED[i].load(SeqCst));
    assert!(passed == [100, 100], "{passed:?}");
    sleep(5); // jetzt warten alle drei
    let mut basic = [0; 6];
    expect!(NtQueryInformationThread(handles[0], 0, &mut basic, 48, null_mut()), SUCCESS);
    assert!(basic[0] == u64::from(Status::PENDING.0) && basic[2] == thread_block(TEB_PROCESS_ID));
    for &handle in &handles {
        expect!(NtTerminateThread(handle, Status(4)), SUCCESS);
    }
    expect!(NtWaitForMultipleObjects(3, handles.as_ptr(), 0, 0, ENDLESS), SUCCESS);
    expect!(NtQueryInformationThread(handles[0], 0, &mut basic, 48, null_mut()), SUCCESS);
    assert!(basic[0] == 4);
    expect!(NtQueryInformationThread(handles[0], 0, &mut basic, 40, null_mut()), INFO_LENGTH_MISMATCH);
    // Die beendeten dürfen keine Signale mehr verschlucken.
    NtSetEvent(a, null_mut());
    assert!(wait(2, 1, now) == Status::SUCCESS);

    // Wecken über die Thread-Nummer, auch schon vor dem Warten
    let own = thread_block(TEB_THREAD_ID);
    expect!(NtWaitForAlertByThreadId(0, now), TIMEOUT);
    expect!(NtAlertThreadByThreadId(own), SUCCESS);
    expect!(NtAlertThreadByThreadId(own), SUCCESS);
    expect!(NtWaitForAlertByThreadId(0, ENDLESS), ALERTED);
    expect!(NtWaitForAlertByThreadId(0, now), TIMEOUT);
    for id in [0, own + 1, own | 1 << 32, u64::MAX] {
        expect!(NtAlertThreadByThreadId(id), INVALID_CID);
    }

    // Warteschlange: der Reihe nach, wartet, hat eine Grenze.
    let (mut port, mut key, mut value, mut result) = (0, 0, 0, [0; 2]);
    expect!(NtCreateIoCompletion(&mut port, IO_COMPLETION_ALL, 0, 0), SUCCESS);
    expect!(NtRemoveIoCompletion(port, &mut key, &mut value, &mut result, now), TIMEOUT);
    for i in 1..=3 {
        expect!(NtSetIoCompletion(port, i, i * 10, Status(7), i * 100), SUCCESS);
    }
    expect!(NtRemoveIoCompletion(port, &mut key, &mut value, KERNEL as *mut _, now), ACCESS_VIOLATION);
    for i in 1..=3 {
        expect!(NtRemoveIoCompletion(port, &mut key, &mut value, &mut result, ENDLESS), SUCCESS);
        assert!((key, value, result) == (i, i * 10, [7, i * 100]));
    }
    let full = (0..).find(|_| NtSetIoCompletion(port, 0, 0, Status(0), 0) != Status::SUCCESS);
    assert!(full == Some(16 * 1024));
    expect!(NtClose(port), SUCCESS);

    // Ordner auflisten: 300 Dateien, mit großem und mit winzigem Puffer
    let folder = create(r"\??\C:\Test\viele", GENERIC_READ | SYNCHRONIZE, FILE_OPEN,
        FILE_SYNCHRONOUS_NONALERT | FILE_DIRECTORY_FILE).unwrap();
    let mut buffer = [0u64; 256];
    for length in [2048u32, 100] {
        let (mut files, mut restart) = (0, 1);
        loop {
            let status = NtQueryDirectoryFile(folder, 0, 0, 0, &mut result, buffer.as_mut_ptr().cast(),
                length, FILE_DIRECTORY_INFORMATION, 0, 0, restart);
            restart = 0;
            if status == Status::NO_MORE_FILES {
                break;
            }
            assert!(status == Status::SUCCESS && result[1] <= length.into(), "{:x}", status.0);
            let mut at = 0;
            loop {
                let head = buffer.as_ptr().byte_add(at);
                // `.` and `..` come first.
                let length = head.add(7).read() >> 32;
                assert!(length == if files < 2 { 2 * (files + 1) } else { 24 } && (files < 2 || head.add(5).read() == 3));
                files += 1;
                match head.cast::<u32>().read() {
                    0 => break,
                    next => at += next as usize,
                }
            }
        }
        assert!(files == 302, "{files} Dateien");
    }
    let list = |handle, buffer: *mut u8, length| NtQueryDirectoryFile(handle, 0, 0, 0, &mut [0; 2],
        buffer, length, FILE_DIRECTORY_INFORMATION, 0, 0, 1);
    assert!(list(folder, buffer.as_mut_ptr().cast(), 65) == Status::BUFFER_TOO_SMALL);
    assert!(list(folder, KERNEL as *mut u8, 2048) == Status::ACCESS_VIOLATION);
    assert!(list(folder, u64::MAX as *mut u8, 2048) == Status::ACCESS_VIOLATION);
    let file = create(r"\??\C:\Test\muster.bin", GENERIC_READ | SYNCHRONIZE, FILE_OPEN,
        FILE_SYNCHRONOUS_NONALERT).unwrap();
    assert!(list(file, buffer.as_mut_ptr().cast(), 2048) == Status::INVALID_PARAMETER);
    // Art des Geräts, Eigenschaften, CPU-Zeit
    let mut kind = [0u32; 2];
    for (handle, wanted) in [(file, FILE_DEVICE_DISK), (output(), FILE_DEVICE_CONSOLE)] {
        expect!(NtQueryVolumeInformationFile(handle, &mut result, kind.as_mut_ptr(), 8, 4), SUCCESS);
        assert!(kind[0] == wanted);
    }
    expect!(NtQueryVolumeInformationFile(a, &mut result, kind.as_mut_ptr(), 8, 4), OBJECT_TYPE_MISMATCH);
    // Den Datenträger benennt nur ein Administrator.
    let label = [4, u32::from_le_bytes([b'A', 0, b'B', 0])];
    expect!(NtSetVolumeInformationFile(folder, &mut result, label.as_ptr(), 8, FILE_FS_LABEL_INFORMATION), ACCESS_DENIED);
    expect!(NtSetVolumeInformationFile(folder, &mut result, label.as_ptr(), 8, FILE_FS_SIZE_INFORMATION), INVALID_INFO_CLASS);
    expect!(NtQueryInformationFile(folder, &mut result, buffer.as_mut_ptr(), 40, 4), SUCCESS);
    assert!(buffer[4] & u64::from(FILE_ATTRIBUTE_DIRECTORY) != 0);
    let mut times = [0u64; 4];
    expect!(NtQueryInformationProcess(me, PROCESS_TIMES, times.as_mut_ptr(), 32, null_mut()), SUCCESS);
    // Verbrauchte Takte von Prozess und Thread
    let mut cycles = [0u64; 6];
    expect!(NtQueryInformationProcess(me, PROCESS_CYCLE_TIME, cycles.as_mut_ptr(), 16, null_mut()), SUCCESS);
    let whole = cycles[0];
    expect!(NtQueryInformationProcess(me, PROCESS_CYCLE_TIME, cycles.as_mut_ptr(), 8, null_mut()), INFO_LENGTH_MISMATCH);
    expect!(NtQueryInformationThread(CURRENT_THREAD, THREAD_CYCLE_TIME, &mut cycles, 16, null_mut()), SUCCESS);
    assert!(whole != 0 && cycles[0] != 0);
    expect!(NtQueryInformationThread(CURRENT_THREAD, THREAD_CYCLE_TIME, &mut cycles, 32, null_mut()), INFO_LENGTH_MISMATCH);
    expect!(NtQueryInformationThread(CURRENT_THREAD, THREAD_TIMES, &mut cycles, 32, null_mut()), SUCCESS);
    assert!(cycles[0] >= times[0] && cycles[1] == 0);
    let mut time = 0;
    NtQuerySystemTime(&mut time);
    // Mehrere Threads verbrauchen auf mehreren Kernen zusammen mehr Zeit, als vergeht.
    let mut basic = [0u64; 8];
    expect!(NtQuerySystemInformation(system::SYSTEM_BASIC, basic.as_mut_ptr().cast(), 64, null_mut()), SUCCESS);
    let cores = basic[7] & 0xff;
    assert!((1..=64).contains(&cores), "{cores} Kerne");
    assert!(times[0] > 0 && times[0] < time && times[3] > 0 && times[3] < cores * (time - times[0]), "{times:?} bei {time}, {cores} Kerne");
    // Programme im Hintergrund haben keine Eingabe.
    assert!(((parameters() + PARAMETERS_STDIN) as *const u64).read() == 0);
    expect!(NtRaiseException(KERNEL as *const u64, null(), 0, null()), ACCESS_VIOLATION);
    expect!(NtRaiseException([0; 19].as_ptr(), null(), 1, null()), NOT_SUPPORTED);
}

unsafe fn thread_flood() {
    let (mut handle, mut count) = (0, 0);
    let status = loop {
        match thread(&mut handle, idle, 0) {
            Status::SUCCESS => count += 1,
            other => break other,
        }
    };
    assert!(status == Status::NO_MEMORY || status == Status::TOO_MANY_THREADS);
    println!("Threads: {count}");
}

/// Füllt alle Register mit einem eigenen Muster und prüft, dass kein anderes Programm
/// und auch der Kernel nichts davon verändert oder eigene Werte hinterlässt.
/// Hat jeder Thread seine eigenen oberen Hälften der AVX-Register?
unsafe fn wide_registers(number: u64, by_call: bool) {
    let pattern = [number * 0x0101_0101_0101_0101; 4];
    let wrong: u32;
    asm!(
        "vmovups ymm0, [{p}]", "vmovaps ymm7, ymm0", "vmovaps ymm15, ymm0",
        "test {c}, {c}", "jz 3f",
        "mov eax, {give_way}", "syscall", "jmp 4f",
        "3: mov ecx, 200000", "2: dec ecx", "jnz 2b",
        "4: vxorps ymm0, ymm0, ymm7", "vxorps ymm15, ymm15, [{p}]", "vorps ymm0, ymm0, ymm15",
        "vxorps ymm7, ymm7, [{p}]", "vorps ymm0, ymm0, ymm7",
        "xor eax, eax", "vptest ymm0, ymm0", "setnz al", "vzeroupper",
        p = in(reg) pattern.as_ptr(), c = in(reg) u64::from(by_call), give_way = const number::NtYieldExecution,
        out("eax") wrong, out("rcx") _, out("r11") _, out("xmm0") _, out("xmm7") _, out("xmm15") _,
    );
    assert!(wrong == 0, "obere Hälften verändert");
}

unsafe fn registers(number: u64) {
    let wide = core::arch::x86_64::__cpuid(1).ecx >> 27 & 3 == 3;
    let pattern = [number * 0x0101_0101_0101_0101; 2];
    let mut stop = 0u64;
    NtQuerySystemTime(&mut stop);
    stop += 3_000_000; // 300 ms
    let mut now = 0;
    while now < stop {
        for by_call in [true, false] {
            let wrong: u64;
            asm!(
                "movups xmm0, [{p}]", "movaps xmm7, xmm0", "movaps xmm15, xmm0",
                "mov r12, [{p}]", "mov r13, r12", "mov r14, r12", "mov r15, r12",
                "mov r8, r12", "mov r9, r12", "mov rdi, r12", "mov rsi, r12",
                "test {c}, {c}", "jz 3f",
                "mov eax, {give_way}", "syscall", "jmp 4f",
                "3: mov ecx, 200000", "2: dec ecx", "jnz 2b", // wird irgendwo unterbrochen
                "4: xor eax, eax",
                "pcmpeqb xmm0, xmm7", "pcmpeqb xmm7, xmm15", "pand xmm0, xmm7",
                "movups xmm7, [{p}]", "pcmpeqb xmm15, xmm7", "pand xmm0, xmm15",
                "pmovmskb eax, xmm0", "xor eax, 0xffff",
                "sub r8, r12", "or rax, r8", "sub r9, r12", "or rax, r9",
                "sub rdi, r12", "or rax, rdi", "sub rsi, r12", "or rax, rsi",
                "sub r13, r12", "or rax, r13", "sub r14, r12", "or rax, r14",
                "sub r15, r12", "or rax, r15", "sub r12, [{p}]", "or rax, r12",
                p = in(reg) pattern.as_ptr(), c = in(reg) u64::from(by_call),
                give_way = const number::NtYieldExecution, out("rax") wrong,
                out("rcx") _, out("r11") _, out("r8") _, out("r9") _, out("rdi") _,
                out("rsi") _, out("r12") _, out("r13") _, out("r14") _, out("r15") _,
            );
            assert!(wrong == 0, "Register verändert");
            if wide {
                wide_registers(number, by_call);
            }
        }
        NtQuerySystemTime(&mut now);
    }
}

extern "win64" fn wait_on(event: u64) -> ! {
    unsafe { NtWaitForSingleObject(event, 0, ENDLESS) };
    unreachable!("Warten endete ohne Signal")
}
unsafe fn wait_forever() {
    wait_on(event(0, EVENT_ALL))
}
unsafe fn crowd(count: u32, entry: extern "win64" fn(u64) -> !) {
    let mut handle = 0;
    for _ in 0..count {
        expect!(thread(&mut handle, entry, 0), SUCCESS);
    }
    wait_forever()
}
/// Viele davon warten zusammen länger, als der Scheduler einem Thread zumutet.
extern "win64" fn crowding(_: u64) -> ! {
    unsafe {
        expect!(priority(1), SUCCESS);
    }
    spin(0)
}
extern "win64" fn talking(_: u64) -> ! {
    unsafe {
        expect!(priority(15), SUCCESS);
    }
    loop {
        print(format_args!(" "));
    }
}
/// Threads in jedem Zustand, wenn der Prozess beendet wird.
unsafe fn many() {
    let mut handle = 0;
    let event = event(1, EVENT_ALL);
    for entry in [spin, idle, wait_on, spin, idle, wait_on] {
        let entry: extern "win64" fn(u64) -> ! = entry;
        expect!(thread(&mut handle, entry, event), SUCCESS);
    }
    wait_on(CURRENT_PROCESS)
}

/// Text als UTF-16, nur für kurze Pfade.
fn wide(text: &str) -> ([u16; 128], usize) {
    wide_in(text)
}
fn wide_in<const N: usize>(text: &str) -> ([u16; N], usize) {
    let mut wide = [0; N];
    let length = text.encode_utf16().zip(&mut wide).map(|(c, to)| *to = c).count();
    (wide, length)
}
unsafe fn create(path: &str, access: u32, disposition: u32, options: u32) -> Result<u64, Status> {
    let (wide, length) = wide(path);
    let (name, mut file) = (Text::new(&wide[..length]), 0);
    match NtCreateFile(&mut file, access, &Attributes::new(&name), &mut [0; 2], 0, 0, 7, disposition,
        options, 0, 0) {
        Status::SUCCESS => Ok(file),
        error => Err(error),
    }
}

unsafe fn window(frame: [i32; 4], style: u32) -> Result<u32, Status> {
    let ((title, length), mut window) = (wide("Fenster\nmit Ümläuten"), 0);
    match NtUserCreateWindowEx(&mut window, 0, &Text::new(&title[..length]), &frame, style, 5) {
        Status::SUCCESS => Ok(window),
        error => Err(error),
    }
}

/// Wer kein aktives Fenster hat, erfährt nichts über die Zwischenablage und ändert nichts daran.
unsafe fn clipboard_refused() {
    let (mut text, mut info, mut number) = ([7u16; 8], [7u32; 3], 7);
    expect!(NyuGetClipboard(text.as_mut_ptr(), 8, null_mut(), 0, &mut info), ACCESS_DENIED);
    expect!(NyuSetClipboard(text.as_ptr(), 8, null(), 0, &mut number), ACCESS_DENIED);
    // Eine Konsole öffnet auch nur, wer vorn ist.
    let folder = [b'C', b':', b'\\', b'W', b'i', b'n', b'd', b'o', b'w', b's'].map(u16::from);
    expect!(NyuOpenConsole(&Text::new(&folder)), ACCESS_DENIED);
    expect!(NyuSetWallpaper(null(), 1280, 800), ACCESS_DENIED);
    expect!(NyuSetScale(100), ACCESS_DENIED);
    expect!(NyuSetTint(0), ACCESS_DENIED);
    for kind in [MODE_KEEP, MODE_BRIEF, MODE_SESSION] {
        expect!(NyuSetMode(1280, 800, kind), ACCESS_DENIED);
        expect!(NyuSetMode(0, 0, kind), ACCESS_DENIED);
        expect!(NyuSetMode(0, 1, MODE_PLACE), ACCESS_DENIED);
        expect!(NyuSetMode(125, 0, MODE_SCALE), ACCESS_DENIED);
    }
    expect!(NyuSetLockLook(&LockLook::FIRST, null(), 0, 0), ACCESS_DENIED);
    expect!(NyuSetOption(OPTION_HISTORY, 1), ACCESS_DENIED);
    // Auch wer sich nicht mehr melden darf, bestimmt nur das Programm vorn.
    expect!(NyuNotify(NOTIFY_MUTE, 0, u32::MAX, 0, &Text::new(&folder), &Text::new(&[])), ACCESS_DENIED);
    expect!(NyuNotify(NOTIFY_QUIET, 0, 1, 0, null(), null()), ACCESS_DENIED);
    assert!(text == [7; 8] && info == [7; 3] && number == 7);
}
/// Anschlüsse, Ereignisse und Firewall mit falschen Werten. Hinaus kommt hier niemand, eine Netzwerkkarte gibt es nicht.
/// Schickt sich selbst Pakete, die niemand liest, erst mit freiem, dann mit vollem Speicher. Der Kernel muss sie wegwerfen.
unsafe fn network_flood() {
    let mut all = [0; 100];
    let place = |i: usize| net::SocketAddress::v4(0x7f00_0001, 7000 + i as u32);
    for (i, s) in all.iter_mut().enumerate() {
        expect!(NyuCreateSocket(s, 0), SUCCESS);
        expect!(NyuControlSocket(*s, net::SOCKET_BIND, &place(i), 0), SUCCESS);
    }
    let flood = || for round in 0..200 * all.len() {
        let mut sent = 0;
        let status = NyuSendSocket(all[0], [1u8; 1472].as_ptr(), 1472, &place(round % all.len()), &mut sent);
        assert!(matches!(status, Status::SUCCESS | Status::INSUFFICIENT_RESOURCES | Status::NO_MEMORY), "{:x}", status.0);
    };
    flood();
    exhaust_memory();
    flood();
}
/// Tasten anmelden mit falschen Werten. Wer eingesperrt ist, darf es gar nicht.
unsafe fn hot_keys(is_confined: bool) {
    let all = [(0, 0x14c, Status::OBJECT_NAME_COLLISION), (0, 0x210, Status::INVALID_PARAMETER), (0, 0xff00_0241, Status::INVALID_PARAMETER),
        (u32::MAX, 0xa83, Status::INVALID_HANDLE), (0, u32::MAX, Status::NOT_FOUND)];
    for (window, keys, wanted) in all {
        let status = NyuHotKey(window, 1, keys);
        assert!(status == if is_confined { Status::ACCESS_DENIED } else { wanted }, "{keys:x}: {:x}", status.0);
    }
    if is_confined {
        expect!(NyuHotKey(0, 1, 0xa83), ACCESS_DENIED);
    }
}
/// Der Netzwerkverlauf ist zu, und niemand trennt den PC oder fragt nach der Art des Netzes, egal mit welchen Werten.
unsafe fn history_closed() {
    use net::*;
    for action in [HISTORY_OFF, HISTORY_ON, HISTORY_CLEAR, HISTORY_CLEAR + 1, HISTORY_WEEK, HISTORY_MONTH, HISTORY_YEAR, NETWORK_OFF, NETWORK_ON, NETWORK_KIND] {
        expect!(NyuChangeFirewall(null(), 0, action), ACCESS_DENIED);
        expect!(NyuChangeFirewall(KERNEL as *const u16, 0, action), ACCESS_DENIED);
    }
    // Die eigenen Regeln der Firewall sieht und ändert nur das Admin Center.
    for order in ["liste", "blockiert", "vorgabe\t0\t0", "weg\t1", "setze\n", "pruefen\t0\t1\t443\t1.1.1.1\t", "", "\u{0}"] {
        let (mut out, mut needed) = ([0u8; 64], 0);
        expect!(NyuOrderFirewall(order.as_ptr(), order.len() as u32, out.as_mut_ptr(), 64, &mut needed), ACCESS_DENIED);
    }
    // Auch den Namen des PCs und seine Adresse im Netz ändert kein Programm, egal ob der Text gilt.
    for (action, text) in [(NETWORK_NAME, "Fremd"), (NETWORK_NAME, "nyuos"), (NETWORK_NAME, "a b"), (NETWORK_NAME, ""), (NETWORK_MAC, "hier echt"), (NETWORK_MAC, "alle zufaellig"),
        (NETWORK_MAC, "alle"), (NETWORK_MAC, "")] {
        let (text, length) = wide(text);
        expect!(NyuChangeFirewall(text.as_ptr(), length as u64, action), ACCESS_DENIED);
    }
    // Layouts wählen nur die Einstellungen.
    for (action, layout) in [(0, 0x409), (1, 0x409), (2, 0x407), (3, 0x409), (4, 0), (9, 0)] {
        expect!(NyuChangeLayout(action, 0, layout), ACCESS_DENIED);
    }
    // Tastenkürzel legen nur die Einstellungen um. Mitlesen, was gedrückt wird, darf auch sonst niemand.
    for (action, keys, other) in [(0, 0x14c, 0), (1, 0x14c, 0x145), (2, 0, 0), (3, 1, 2), (3, 0, 0), (9, 0, 0)] {
        expect!(NyuChangeShortcut(action, keys, other, b"-".as_ptr(), 1), ACCESS_DENIED);
    }
    // Tasten, mit denen man schreibt, hört kein Programm nebenbei, auch nicht in einem fremden Fenster.
    for keys in [0x41, 0x441, 0x31, 0x20, 0x0d, 0x1_0041] {
        expect!(NyuHotKey(0, 1, keys), ACCESS_DENIED);
    }
    // Geräte schaltet nur das Admin Center.
    for (key, action) in [(0, 2), (0, 0), (0, 1), (u64::MAX, 0), (0x8000_0000_0000_0001, 7)] {
        expect!(NyuChangeDevice(key, action), ACCESS_DENIED);
    }
    let (mut told, mut needed) = ([7u8; 64], 7);
    for (buffer, length) in [(told.as_mut_ptr(), 64), (told.as_mut_ptr(), 0), (null_mut(), 0), (KERNEL as *mut u8, 0x4000), (null_mut(), u32::MAX)] {
        expect!(NtQuerySystemInformation(system::SYSTEM_NETWORK_HISTORY, buffer, length, &mut needed), ACCESS_DENIED);
    }
    assert!(told == [7; 64] && needed == 7);
}
/// Falsche Ströme, Zeiger und Werte, dazu mehr Ströme, als es geben darf
unsafe fn sounds() {
    use nt::sound::*;
    let bad = [0, KERNEL, DIRECT, USER_END - 2, 1 << 47, u64::MAX - 20];
    let (mut stream, mut other, mut state) = (0, 0, SoundState::default());
    for room in [0, MOST_SOUND + 1, u32::MAX] {
        expect!(NyuOpenSound(&mut stream, room), INVALID_PARAMETER);
    }
    expect!(NyuOpenSound(&mut stream, 1000), SUCCESS);
    let pairs = [[1i16; 2]; 1001];
    for place in bad {
        expect!(NyuOpenSound(place as *mut u64, 1000), ACCESS_VIOLATION);
        expect!(NyuWriteSound(stream, place as *const [i16; 2], 100), ACCESS_VIOLATION);
        expect!(NyuQuerySound(stream, place as *mut SoundState), ACCESS_VIOLATION);
        expect!(NyuQuerySound(0, place as *mut SoundState), ACCESS_VIOLATION);
    }
    // Entweder alles oder nichts
    expect!(NyuWriteSound(stream, pairs.as_ptr(), 1001), INVALID_BUFFER_SIZE);
    expect!(NyuWriteSound(stream, pairs.as_ptr(), u32::MAX), INVALID_BUFFER_SIZE);
    expect!(NyuWriteSound(stream, pairs.as_ptr(), 0), SUCCESS);
    expect!(NyuWriteSound(stream, pairs.as_ptr(), 900), SUCCESS);
    expect!(NyuWriteSound(stream, pairs.as_ptr(), 101), BUFFER_TOO_SMALL);
    expect!(NyuQuerySound(stream, &mut state), SUCCESS);
    assert!((state.written, state.heard, state.waiting, state.room, state.on) == (900, 0, 900, 1000, 0));
    for (action, value) in [(0, 0), (6, 0), (u32::MAX, 0), (SOUND_RUN, 2), (SOUND_FORGET, 1), (SOUND_MUTE, 1), (SOUND_LOUD, 0x1_0001), (SOUND_LOUD, 0x1_0001 << 32), (SOUND_LOUD, u64::MAX)] {
        expect!(NyuControlSound(stream, action, value), INVALID_PARAMETER);
    }
    for (action, value) in [(0, 0), (SOUND_RUN, 1), (SOUND_FORGET, 0), (SOUND_EVENT, 0), (SOUND_MUTE, 2), (SOUND_HELP, 0x20), (SOUND_HELP, 1 << 32), (8, 0), (SOUND_PLAY, 0xffff), (SOUND_PLAY, 2 * PLAY_ANYWAY), (SOUND_LOUD, 0x1_0001), (SOUND_LOUD, 1 << 32)] {
        expect!(NyuControlSound(0, action, value), INVALID_PARAMETER);
    }
    // Ein Strom ist kein Ereignis, ein Ereignis ist kein Strom, und setzen muss man es dürfen.
    let (event, weak) = (event(0, EVENT_ALL), event(0, 0x10_0000));
    expect!(NyuControlSound(stream, SOUND_EVENT, stream), OBJECT_TYPE_MISMATCH);
    expect!(NyuControlSound(stream, SOUND_EVENT, weak), ACCESS_DENIED);
    expect!(NyuControlSound(stream, SOUND_EVENT, 0x7777_7770), INVALID_HANDLE);
    expect!(NyuControlSound(stream, SOUND_EVENT, event), SUCCESS);
    for wrong in [event, 0x7777_7770] {
        let status = if wrong == event { Status::OBJECT_TYPE_MISMATCH } else { Status::INVALID_HANDLE };
        assert!(NyuWriteSound(wrong, pairs.as_ptr(), 1) == status && NyuQuerySound(wrong, &mut state) == status && NyuControlSound(wrong, SOUND_RUN, 1) == status);
    }
    // Nur lesen heißt auch: nicht spielen.
    expect!(NtDuplicateObject(CURRENT_PROCESS, stream, CURRENT_PROCESS, &mut other, FILE_READ_DATA, 0, 0), SUCCESS);
    expect!(NyuQuerySound(other, &mut state), SUCCESS);
    expect!(NyuWriteSound(other, pairs.as_ptr(), 1), ACCESS_DENIED);
    expect!(NyuControlSound(other, SOUND_RUN, 1), ACCESS_DENIED);
    expect!(NtClose(other), SUCCESS);
    // Das Ereignis gehört dem Strom mit, auch wenn das Programm es schließt. Im Laufen wird nichts weggeworfen.
    expect!(NyuControlSound(stream, SOUND_LOUD, 0), SUCCESS);
    expect!(NyuControlSound(stream, SOUND_RUN, 1), SUCCESS);
    expect!(NyuControlSound(stream, SOUND_FORGET, 0), INVALID_DEVICE_REQUEST);
    expect!(NtWaitForSingleObject(event, 0, &-20_000_000), SUCCESS);
    expect!(NtClose(event), SUCCESS);
    // Mehr Ströme als erlaubt. Alle spielen, während sie wieder verschwinden.
    let mut all = [0; MOST_STREAMS - 1];
    for place in &mut all {
        expect!(NyuOpenSound(place, MOST_SOUND), SUCCESS);
        expect!(NyuControlSound(*place, SOUND_LOUD, 0), SUCCESS);
        expect!(NyuWriteSound(*place, pairs.as_ptr(), 1001), SUCCESS);
        expect!(NyuControlSound(*place, SOUND_RUN, 1), SUCCESS);
    }
    expect!(NyuOpenSound(&mut other, 1), INSUFFICIENT_RESOURCES);
    for place in all {
        expect!(NtClose(place), SUCCESS);
    }
    expect!(NyuOpenSound(&mut other, 1), SUCCESS);
    // Vom Mikrofon: Ohne Erlaubnis kommt nur Stille, aber im Takt. Spielen lässt sich dort nichts.
    let (mut ear, mut read, mut heard) = (0, 7, [[7i16; 2]; 2000]);
    for room in [0, MOST_SOUND + 1, u32::MAX >> 1] {
        expect!(NyuOpenSound(&mut ear, room | SOUND_HEAR), INVALID_PARAMETER);
    }
    expect!(NyuOpenSound(&mut ear, 4800 | SOUND_HEAR), SUCCESS);
    expect!(NyuWriteSound(ear, pairs.as_ptr(), 1), OBJECT_TYPE_MISMATCH);
    expect!(NyuReadSound(stream, heard.as_mut_ptr(), 1, &mut read), OBJECT_TYPE_MISMATCH);
    expect!(NyuReadSound(0x7777_7770, heard.as_mut_ptr(), 1, &mut read), INVALID_HANDLE);
    expect!(NyuReadSound(ear, heard.as_mut_ptr(), 2000, &mut read), SUCCESS);
    assert!(read == 0 && heard[0] == [7; 2]);
    for (action, value) in [(0, 0), (SOUND_RUN, 2), (SOUND_FORGET, 1), (SOUND_LOUD, 0), (SOUND_MUTE, 1), (u32::MAX, 0)] {
        expect!(NyuControlSound(ear, action, value), INVALID_PARAMETER);
    }
    // Past the equalizer listen only the settings.
    expect!(NyuControlSound(ear, SOUND_RAW, 1), ACCESS_DENIED);
    expect!(NyuControlSound(ear, SOUND_RAW, 2), INVALID_PARAMETER);
    let event = self::event(0, EVENT_ALL);
    expect!(NyuControlSound(ear, SOUND_EVENT, event), SUCCESS);
    expect!(NyuControlSound(ear, SOUND_RUN, 1), SUCCESS);
    expect!(NyuControlSound(ear, SOUND_FORGET, 0), INVALID_DEVICE_REQUEST);
    expect!(NtWaitForSingleObject(event, 0, &-50_000_000), SUCCESS);
    for place in bad {
        expect!(NyuReadSound(ear, heard.as_mut_ptr(), 1, place as *mut u32), ACCESS_VIOLATION);
        expect!(NyuQuerySound(ear, place as *mut SoundState), ACCESS_VIOLATION);
    }
    expect!(NyuReadSound(ear, heard.as_mut_ptr(), 400, &mut read), SUCCESS);
    assert!(read > 0 && heard[..read as usize].iter().all(|pair| *pair == [0; 2]) && heard[400] == [7; 2]);
    expect!(NtWaitForSingleObject(event, 0, &-50_000_000), SUCCESS);
    for place in bad {
        expect!(NyuReadSound(ear, place as *mut [i16; 2], 1, &mut read), ACCESS_VIOLATION);
    }
    expect!(NyuControlSound(ear, SOUND_RUN, 0), SUCCESS);
    expect!(NyuQuerySound(ear, &mut state), SUCCESS);
    assert!(state.on == 0 && state.written >= 480 && state.written == state.heard + u64::from(state.waiting) && state.peak == [0; 2]);
    expect!(NyuControlSound(ear, SOUND_FORGET, 0), SUCCESS);
    expect!(NtClose(event), SUCCESS);
    expect!(NtClose(ear), SUCCESS);
    // Wer mithören darf, ändern nur die Einstellungen.
    let (mut text, mut needed) = ([0u8; 8], 7);
    expect!(NyuMicrophone(0, text.as_mut_ptr(), 8, &mut needed), SUCCESS);
    assert!(needed == 0);
    for (action, length) in [(1, 4), (2, 4), (3, 4), (4, 4), (5, 4), (6, 4), (u32::MAX, 0)] {
        expect!(NyuMicrophone(action, c"C:\\a".as_ptr().cast_mut().cast(), length, null_mut()), ACCESS_DENIED);
    }
    for place in bad {
        expect!(NyuMicrophone(0, text.as_mut_ptr(), 8, place as *mut u32), ACCESS_VIOLATION);
    }
}
unsafe fn network() {
    use net::*;
    let bad = [0, KERNEL, DIRECT, USER_END - 2, 1 << 47, u64::MAX - 20];
    let local = |port| SocketAddress::v4(0x7f00_0001, port);
    let (mut stream, mut packets, mut event, mut number) = (0, 0, 0, 0u32);
    expect!(NyuCreateSocket(&mut stream, 1), SUCCESS);
    expect!(NyuCreateSocket(&mut packets, 0), SUCCESS);
    for kind in [4, 7, 1 << 31, u32::MAX] {
        expect!(NyuCreateSocket(&mut event, kind), INVALID_PARAMETER);
    }
    expect!(NtCreateEvent(&mut event, access::EVENT_ALL, 0, 0, 0), SUCCESS);
    let (mut info, mut from, mut buffer, mut other) = (SocketInfo::default(), SocketAddress::default(), [7u8; 64], 0);
    for place in bad {
        expect!(NyuCreateSocket(place as *mut u64, 1), ACCESS_VIOLATION);
        expect!(NyuQuerySocket(stream, place as *mut SocketInfo), ACCESS_VIOLATION);
        expect!(NyuReceiveSocket(packets, buffer.as_mut_ptr(), 64, 0, &mut from, place as *mut u32), ACCESS_VIOLATION);
        expect!(NyuReceiveSocket(packets, buffer.as_mut_ptr(), 64, 0, place as *mut SocketAddress, &mut number), ACCESS_VIOLATION);
        expect!(NyuSendSocket(packets, place as *const u8, 64, &local(9), &mut number), ACCESS_VIOLATION);
        expect!(NyuPollSockets(place as *mut SocketPoll, 1, &0), ACCESS_VIOLATION);
        expect!(NyuAcceptSocket(stream, &mut other, place as *mut SocketAddress), ACCESS_VIOLATION);
        expect!(NyuReadSocketEvents(stream, 0, place as *mut [u32; 2]), ACCESS_VIOLATION);
        expect!(NyuQueryNetwork(place as *mut NetworkInfo), ACCESS_VIOLATION);
        expect!(NyuQueryFirewall(buffer.as_mut_ptr(), 64, place as *mut u32), ACCESS_VIOLATION);
        if place != 0 {
            expect!(NyuControlSocket(stream, SOCKET_BIND, place as *const SocketAddress, 0), ACCESS_VIOLATION);
            expect!(NyuSendSocket(packets, buffer.as_ptr(), 1, place as *const SocketAddress, &mut number), ACCESS_VIOLATION);
        }
    }
    // Kein Anschluss: ein Ereignis, nichts, der eigene Prozess
    for (handle, wanted) in [(event, Status::OBJECT_TYPE_MISMATCH), (0, Status::INVALID_HANDLE), (0x7777_0000, Status::INVALID_HANDLE)] {
        for status in [NyuQuerySocket(handle, &mut info), NyuControlSocket(handle, SOCKET_LISTEN, null(), 1),
            NyuAcceptSocket(handle, &mut other, &mut from), NyuSendSocket(handle, buffer.as_ptr(), 1, null(), &mut number),
            NyuReceiveSocket(handle, buffer.as_mut_ptr(), 1, 0, &mut from, &mut number), NyuWatchSocket(handle, event, 1),
            NyuReadSocketEvents(handle, 0, &mut [0; 2]), NyuPollSockets(&mut SocketPoll { socket: handle, wanted: 1, state: 0 }, 1, &0)] {
            assert!(status == wanted, "{:x} statt {:x}", status.0, wanted.0);
        }
    }
    expect!(NyuWatchSocket(stream, stream, 1), OBJECT_TYPE_MISMATCH);
    for (event, mask) in [(event, 0), (0, 1), (event, 4), (event, u32::MAX)] {
        expect!(NyuWatchSocket(stream, event, mask), INVALID_PARAMETER);
    }
    for (action, address, value, wanted) in [(0, local(0), 0, Status::INVALID_PARAMETER), (99, local(0), 0, Status::INVALID_PARAMETER),
        (SOCKET_BIND, local(65536), 0, Status::INVALID_PARAMETER), (SOCKET_BIND, SocketAddress::v4(0xc000_0201, 1), 0, Status::NETWORK_UNREACHABLE),
        (SOCKET_CONNECT, SocketAddress::v4(0xc000_0201, 80), 0, Status::NETWORK_UNREACHABLE), (SOCKET_CONNECT, local(0), 0, Status::INVALID_PARAMETER),
        (SOCKET_SHUT, local(0), 9, Status::INVALID_PARAMETER), (SOCKET_LISTEN, local(0), 1, Status::INVALID_PARAMETER)] {
        assert!(NyuControlSocket(stream, action, &address, value) == wanted, "Auftrag {action}");
    }
    // Für beide Arten geht nur ein Anschluss für IPv6, und nur, solange er keine Adresse hat.
    let mut six = 0;
    expect!(NyuCreateSocket(&mut six, SOCKET_STREAM | SOCKET_SIX), SUCCESS);
    let own = |port| SocketAddress { ip: 1u128.to_be_bytes(), port, zone: u32::MAX };
    let control = |handle, action, address, value| NyuControlSocket(handle, action, &address, value);
    expect!(control(stream, SOCKET_BOTH, local(0), 1), INVALID_PARAMETER);
    expect!(control(six, SOCKET_BOTH, local(0), 2), INVALID_PARAMETER);
    for (handle, address) in [(six, local(0)), (stream, own(0)), (six, SocketAddress { ip: [0xff; 16], port: 1, zone: 0 })] {
        assert!(control(handle, SOCKET_BIND, address, 0) != Status::SUCCESS && control(handle, SOCKET_CONNECT, SocketAddress { port: 9, ..address }, 0) != Status::SUCCESS);
    }
    expect!(control(six, SOCKET_BIND, own(65536), 0), INVALID_PARAMETER);
    expect!(control(six, SOCKET_BIND, own(0), 0), SUCCESS);
    expect!(control(six, SOCKET_BOTH, local(0), 1), INVALID_PARAMETER);
    expect!(NyuQuerySocket(six, &mut info), SUCCESS);
    assert!(info.family == FAMILY_SIX && info.local.ip == own(0).ip && info.local.zone == 0);
    expect!(NtClose(six), SUCCESS);
    for count in [0, MOST_POLLED + 1, u32::MAX] {
        expect!(NyuPollSockets(&mut SocketPoll::default(), count, &0), INVALID_PARAMETER);
    }
    expect!(NyuSendSocket(packets, [7u8; 2000].as_ptr(), 2000, &local(9), &mut number), INVALID_BUFFER_SIZE);
    // Ein Handle mit weniger Rechten kann auch nur weniger.
    let mut weak = 0;
    expect!(NtDuplicateObject(CURRENT_PROCESS, packets, CURRENT_PROCESS, &mut weak, FILE_READ_DATA, 0, 0), SUCCESS);
    requests(stream, packets, weak, event);
    afd(stream, packets, weak, event);
    expect!(NyuSendSocket(weak, buffer.as_ptr(), 1, &local(9), &mut number), ACCESS_DENIED);
    expect!(NyuControlSocket(weak, SOCKET_BIND, &local(0), 0), ACCESS_DENIED);
    expect!(NyuQuerySocket(weak, &mut info), SUCCESS);
    assert!(buffer == [7; 64]);
    // Regeln lesen darf jeder, ändern niemand außer den Einstellungen, auch nicht für sich selbst.
    let (path, length) = wide(r"C:\Test\angriff.exe");
    for action in [RULE_DENY, RULE_ALLOW | RULE_PRIVATE, RULE_ALLOW | RULE_DOMAIN | RULE_PUBLIC, RULE_FORGET] {
        expect!(NyuChangeFirewall(path.as_ptr(), length as u64, action), ACCESS_DENIED);
        expect!(NyuChangeFirewall(path.as_ptr(), length as u64, action | RULE_INCOMING), ACCESS_DENIED);
    }
    for action in [3, RULE_INCOMING | 3, 8, RULE_ALLOW, RULE_ALLOW | RULE_INCOMING, RULE_DENY | RULE_PUBLIC, RULE_FORGET | RULE_PRIVATE, RULE_ALLOW | 0x800, NETWORK_OFF, NETWORK_KIND, HISTORY_ON, HISTORY_CLEAR, HISTORY_YEAR + 1, u32::MAX] {
        expect!(NyuChangeFirewall(path.as_ptr(), length as u64, action), INVALID_PARAMETER);
    }
    // Ohne ein Paket, das es gibt und das der Aufrufer lesen darf, fragt niemand den Benutzer.
    for (action, name, wanted) in [(0, "x", Status::INVALID_PARAMETER), (3, "x", Status::INVALID_PARAMETER), (1, "", Status::OBJECT_NAME_INVALID), (1, "C:\\Test\\a\nb", Status::OBJECT_NAME_INVALID), (1, "C:\\Test\\fehlt.msix", Status::OBJECT_NAME_NOT_FOUND),
        (2, "..\\..\\Windows", Status::OBJECT_NAME_INVALID), (2, "Fremd", Status::OBJECT_NAME_NOT_FOUND)] {
        assert!(NyuChangePackage(action, name.as_ptr(), name.len() as u64) == wanted, "{action} {name}");
    }
    expect!(NyuChangePackage(1, KERNEL as *const u8, 9), ACCESS_VIOLATION);
    expect!(NyuChangePackage(1, b"a".as_ptr(), 1025), NAME_TOO_LONG);
    expect!(NyuChangePackage(1, [0xffu8; 2].as_ptr(), 2), OBJECT_NAME_INVALID);
    // Den Netzwerkverlauf lesen, abschalten und löschen auch nur sie, und sagen nicht einmal, wie lang er ist.
    history_closed();
    hot_keys(false);
    expect!(NyuChangeFirewall(path.as_ptr(), 1 << 40, 0), NAME_TOO_LONG);
    expect!(NyuChangeFirewall(KERNEL as *const u16, 9, 0), ACCESS_VIOLATION);
    // Auch die Uhr stellt kein Programm.
    for (action, value) in [(clock::CLOCK_ZONE, 0), (clock::CLOCK_AUTOMATIC, 0), (clock::CLOCK_SERVERS, 0), (clock::CLOCK_SYNC, 0),
        (clock::CLOCK_TIME, clock::TIMES.start), (99, 0)] {
        expect!(NyuChangeClock(action, value, c"zeit.test".as_ptr().cast(), 9), ACCESS_DENIED);
    }
    expect!(NyuChangeClock(clock::CLOCK_SERVERS, 0, KERNEL as *const u8, 9), ACCESS_VIOLATION);
    expect!(NyuChangeClock(clock::CLOCK_SERVERS, 0, c"a".as_ptr().cast(), 256), NAME_TOO_LONG);
    expect!(NyuChangeClock(clock::CLOCK_SERVERS, 0, [0xffu8; 2].as_ptr(), 2), INVALID_PARAMETER);
    for place in bad {
        expect!(NyuQueryClock(place as *mut clock::ClockInfo), ACCESS_VIOLATION);
    }
    // Wer nach zurückgezogenen Zertifikaten fragt, bekommt nur etwas über ganze Wege.
    let order = [&64u32.to_le_bytes()[..], &[0; 64], &64u32.to_le_bytes(), &[0; 64]];
    let mut whole = [0u8; 136];
    let mut at = 0;
    for part in order {
        whole[at..at + part.len()].copy_from_slice(part);
        at += part.len();
    }
    let mut answers = [0xffu8; 24];
    expect!(NyuCheckRevoked(whole.as_ptr(), 136, 1, answers.as_mut_ptr(), 24), SUCCESS);
    assert!(answers[0] == 2); // Unbekannt, denn gefragt wurde nur, was schon da ist.
    expect!(NyuCheckRevoked(whole.as_ptr(), 135, 1, answers.as_mut_ptr(), 24), INVALID_PARAMETER);
    expect!(NyuCheckRevoked(whole.as_ptr(), 136, 1, answers.as_mut_ptr(), 48), INFO_LENGTH_MISMATCH);
    expect!(NyuCheckRevoked([0u8; 8].as_ptr(), 8, 1, answers.as_mut_ptr(), 24), INVALID_PARAMETER);
    expect!(NyuCheckRevoked(whole.as_ptr(), 0x1_0001, 1, answers.as_mut_ptr(), 24), INVALID_BUFFER_SIZE);
    expect!(NyuCheckRevoked(KERNEL as *const u8, 136, 1, answers.as_mut_ptr(), 24), ACCESS_VIOLATION);
    expect!(NyuCheckRevoked(whole.as_ptr(), 136, 1, KERNEL as *mut u8, 24), ACCESS_VIOLATION);
    // Den Virenschutz stellt kein Programm um, und als sein Dienst gibt sich auch keines aus.
    for action in 0..10 {
        expect!(NyuChangeShield(action, 0, c"C:".as_ptr().cast(), 2), ACCESS_DENIED);
        for number in [0, 1, u64::MAX] {
            expect!(NyuShieldWork(action, number, u64::MAX, core::ptr::null_mut(), 0, &mut [0; 2]), ACCESS_DENIED);
        }
    }
    expect!(NyuShieldWork(3, 1, 1, KERNEL as *mut u8, 4, &mut [0; 2]), ACCESS_DENIED);
    expect!(NyuShieldWork(3, 1, 1, KERNEL as *mut u8, 81, &mut [0; 2]), ACCESS_DENIED);
    expect!(NyuChangeShield(3, 1, KERNEL as *const u8, 9), ACCESS_VIOLATION);
    expect!(NyuChangeShield(3, 1, KERNEL as *const u8, 1 << 40), NAME_TOO_LONG);
    let mut size = 0;
    // Timer und Wecker: Der Stand ist Text, Aufträge sind es auch.
    let mut known = 0;
    expect!(NyuTimers(null(), 0, [0u8; 2].as_mut_ptr(), 2, &mut known), BUFFER_TOO_SMALL);
    expect!(NyuTimers(null(), 0, KERNEL as *mut u8, 1 << 20, &mut known), ACCESS_VIOLATION);
    expect!(NyuTimers(null(), 0, [0u8; 2].as_mut_ptr(), 2, KERNEL as *mut u32), ACCESS_VIOLATION);
    expect!(NyuTimers(KERNEL as *const u8, 10, null_mut(), 0, &mut known), ACCESS_VIOLATION);
    expect!(NyuTimers([b'a'; 2000].as_ptr(), 2000, null_mut(), 0, &mut known), NAME_TOO_LONG);
    expect!(NyuTimers([0xffu8; 4].as_ptr(), 4, null_mut(), 0, &mut known), INVALID_PARAMETER);
    expect!(NyuQueryShield([0u8; 2].as_mut_ptr(), 2, &mut size), BUFFER_TOO_SMALL);
    expect!(NyuQueryShield(KERNEL as *mut u8, 1 << 20, &mut size), ACCESS_VIOLATION);
    expect!(NyuQueryShield([0u8; 2].as_mut_ptr(), 2, KERNEL as *mut u32), ACCESS_VIOLATION);
    // Konten ändern nur die Einstellungen, und wo kein Kennwort steht, erfährt sonst niemand.
    for action in 0..13 {
        expect!(NyuChangeAccount(action, 1000, b"a\0b".as_ptr(), 3), ACCESS_DENIED);
    }
    expect!(NyuChangeAccount(account::ACCOUNT_RENAME, 1000, KERNEL as *const u8, 9), ACCESS_VIOLATION);
    expect!(NyuChangeAccount(account::ACCOUNT_RENAME, 1000, c"a".as_ptr().cast(), 1 << 32), NAME_TOO_LONG);
    expect!(NyuChangeAccount(account::ACCOUNT_RENAME, 1000, [0xffu8; 2].as_ptr(), 2), INVALID_PARAMETER);
    let (mut list, mut needed) = ([0u8; 512], 0);
    expect!(NyuQueryAccounts(list.as_mut_ptr(), 0, &mut needed), BUFFER_TOO_SMALL);
    expect!(NyuQueryAccounts(list.as_mut_ptr(), 512, &mut needed), SUCCESS);
    assert!(list.starts_with(b"1000 1 1 1 Nutzer/Nutzer\n"), "Kontenliste");
    for place in bad {
        expect!(NyuQueryAccounts(place as *mut u8, 512, &mut needed), ACCESS_VIOLATION);
        expect!(NyuQueryAccounts(list.as_mut_ptr(), 512, place as *mut u32), ACCESS_VIOLATION);
    }
    // Ins Ereignisprotokoll schreibt jeder nur als er selbst, und was dort über Sicherheit steht, sieht er nicht.
    let text = b"Quelle\0Text\0".as_ptr();
    let head = EVENT;
    expect!(NyuWriteEvent(&head, text, null()), SUCCESS);
    for channel in [0, 1, 3] {
        expect!(NyuWriteEvent(&event::EventHead { channel, ..head }, text, null()), ACCESS_DENIED);
    }
    for wrong in [event::EventHead { channel: 4, ..head }, event::EventHead { level: 3, ..head }, event::EventHead { named: 2, ..head }, event::EventHead { text: 0, ..head },
        event::EventHead { text: 11, ..head }] {
        expect!(NyuWriteEvent(&wrong, text, null()), INVALID_PARAMETER);
    }
    // Ohne Quelle, und kein UTF-8
    expect!(NyuWriteEvent(&event::EventHead { text: 1, ..head }, c"".as_ptr().cast(), null()), INVALID_PARAMETER);
    expect!(NyuWriteEvent(&event::EventHead { text: 3, ..head }, [0xffu8, 0xfe, 0].as_ptr(), null()), INVALID_PARAMETER);
    expect!(NyuWriteEvent(&event::EventHead { text: u32::MAX, ..head }, text, null()), NAME_TOO_LONG);
    expect!(NyuWriteEvent(&event::EventHead { data: 1025, ..head }, text, text), NAME_TOO_LONG);
    for place in bad {
        expect!(NyuWriteEvent(place as *const event::EventHead, text, null()), ACCESS_VIOLATION);
        expect!(NyuWriteEvent(&head, place as *const u8, null()), ACCESS_VIOLATION);
        expect!(NyuWriteEvent(&event::EventHead { data: 8, ..head }, text, place as *const u8), ACCESS_VIOLATION);
        expect!(NyuQueryEvents(2, 0, list.as_mut_ptr(), 512, place as *mut u32), ACCESS_VIOLATION);
        expect!(NyuQueryEvents(2, 0, place as *mut u8, u32::MAX, &mut needed), ACCESS_VIOLATION);
    }
    expect!(NyuQueryEvents(2, 0, list.as_mut_ptr(), 0, &mut needed), BUFFER_TOO_SMALL);
    expect!(NyuQueryEvents(2, u32::MAX, list.as_mut_ptr(), 0, &mut needed), SUCCESS);
    expect!(NyuQueryEvents(1, 0, list.as_mut_ptr(), 512, &mut needed), ACCESS_DENIED);
    expect!(NyuQueryEvents(4, 0, list.as_mut_ptr(), 512, &mut needed), INVALID_PARAMETER);
    for channel in 0..4 {
        expect!(NyuClearEvents(channel), ACCESS_DENIED);
    }
    expect!(NyuClearEvents(4), INVALID_PARAMETER);
    // Auch die Bilder der Konten nicht, weder das eigene noch ein fremdes.
    static mut FACE: [u32; account::FACE_PIXELS] = [7; account::FACE_PIXELS];
    let face = &raw mut FACE as *mut u32;
    for id in [0, 1000, 1001, u32::MAX] {
        expect!(NyuSetFace(id, null()), ACCESS_DENIED);
        expect!(NyuSetFace(id, face), ACCESS_DENIED);
        expect!(NyuQueryFace(id, face), ACCESS_DENIED);
    }
    assert!((0..account::FACE_PIXELS).all(|i| *face.add(i) == 7));
    expect!(NyuSetFace(1000, KERNEL as *const u32), ACCESS_VIOLATION);
    // Den Schlüssel für geschützte Daten bekommt jeder für sich, und er bleibt derselbe.
    let mut guards = [[0u8; 32]; 6];
    for (key, which) in guards.iter_mut().zip([0, 0, 1, 2, 3, 4]) {
        expect!(NyuQueryGuard(which, key.as_mut_ptr()), SUCCESS);
    }
    assert!(guards[0] == guards[1] && guards[0] != [0; 32] && (1..6).all(|at| !guards[at + 1..].contains(&guards[at])), "Schutzschlüssel");
    for which in [5, 6, u32::MAX] {
        expect!(NyuQueryGuard(which, guards[0].as_mut_ptr()), INVALID_PARAMETER);
    }
    for place in bad {
        expect!(NyuQueryGuard(0, place as *mut u8), ACCESS_VIOLATION);
    }
    // So viele, wie es geht. Danach ist wieder alles frei.
    let mut many = [0; 300];
    let count = many.iter_mut().map(|target| NyuCreateSocket(target, 1)).take_while(|status| *status == Status::SUCCESS).count();
    assert!(count == 254, "{count} Anschlüsse");
    for handle in many[..count].iter().chain(&[stream, packets, weak, event]) {
        expect!(NtClose(*handle), SUCCESS);
    }
}
static mut LATE: [u64; 4] = [0; 4];
extern "win64" fn leave_request(socket: u64) -> ! {
    unsafe {
        // Alles auf dem eigenen Stapel, der gleich danach verschwindet
        let (mut data, mut order) = ([0u8; 64], [0u64; 4]);
        let part = net::SocketBuffer { length: 64, unused: 0, data: data.as_mut_ptr() as u64 };
        for overlapped in [&raw mut order as u64, &raw mut LATE as u64] {
            let request = net::SocketRequest { kind: net::REQUEST_RECEIVE, overlapped, buffers: &raw const part as u64, count: 1, ..Default::default() };
            expect!(NyuStartRequest(socket, &request, &mut 0), PENDING);
        }
        NtTerminateThread(CURRENT_THREAD, Status::SUCCESS);
        loop {}
    }
}
/// Aufträge an Anschlüsse: Der Kernel schreibt später in den Speicher des Programms, also nur dorthin, wo es selbst darf.
unsafe fn requests(stream: u64, packets: u64, weak: u64, event: u64) {
    use net::*;
    let local = |port| SocketAddress::v4(0x7f00_0001, port);
    let (mut order, mut data, mut count, mut port, mut info) = ([0u64; 4], [7u8; 64], 0, 0, SocketInfo::default());
    let (place, own) = (&raw mut order as u64, data.as_mut_ptr() as u64);
    expect!(NyuControlSocket(packets, SOCKET_BIND, &local(0), 0), SUCCESS);
    expect!(NyuQuerySocket(packets, &mut info), SUCCESS);
    let here = info.local;
    let part = SocketBuffer { length: 64, unused: 0, data: own };
    let good = SocketRequest { kind: REQUEST_RECEIVE, overlapped: place, buffers: &raw const part as u64, count: 1, ..SocketRequest::default() };
    let start = |handle, request: SocketRequest| NyuStartRequest(handle, &request, &mut 0);
    let mut page = 0;
    expect!(NtAllocateVirtualMemory(CURRENT_PROCESS, &mut page, 0, &mut 4096, 0x3000, 2), SUCCESS); // nur lesbar
    for bad in [0, KERNEL, DIRECT, USER_END - 8, 1 << 47, u64::MAX - 23, page, angriff_code()] {
        if ![0, page, angriff_code()].contains(&bad) {
            expect!(NyuStartRequest(packets, bad as *const SocketRequest, &mut count), ACCESS_VIOLATION);
            expect!(start(packets, SocketRequest { buffers: bad, ..good }), ACCESS_VIOLATION);
            expect!(NyuWaitRequest(bad as *const u64, &0), ACCESS_VIOLATION);
        }
        expect!(NyuStartRequest(packets, &good, bad as *mut u32), ACCESS_VIOLATION);
        if bad != angriff_code() { // Dort stünde an der Stelle des Ereignisses irgendetwas.
            expect!(start(packets, SocketRequest { overlapped: bad, ..good }), ACCESS_VIOLATION);
        }
        for length in [1, 64, u32::MAX] {
            let part = SocketBuffer { length, unused: 0, data: bad };
            expect!(start(packets, SocketRequest { buffers: &raw const part as u64, ..good }), ACCESS_VIOLATION);
        }
        if bad != 0 {
            for request in [SocketRequest { from: bad, ..good }, SocketRequest { local: bad, ..good }, SocketRequest { from_length: bad, ..good },
                SocketRequest { cut: bad, ..good }] {
                expect!(start(packets, request), ACCESS_VIOLATION);
            }
        }
    }
    for (request, status) in [(SocketRequest { overlapped: place + 4, ..good }, Status::DATATYPE_MISALIGNMENT),
        (SocketRequest { count: MOST_BUFFERS + 1, ..good }, Status::INVALID_PARAMETER), (SocketRequest { count: u32::MAX, ..good }, Status::INVALID_PARAMETER),
        (SocketRequest { kind: 5, ..good }, Status::INVALID_PARAMETER), (SocketRequest { kind: 6, ..good }, Status::INVALID_PARAMETER),
        (SocketRequest { flags: REQUEST_ALL, ..good }, Status::INVALID_PARAMETER), (SocketRequest { flags: 16, ..good }, Status::INVALID_PARAMETER),
        (SocketRequest { kind: REQUEST_TRANSMIT, target: event, ..good }, Status::OBJECT_TYPE_MISMATCH),
        (SocketRequest { kind: REQUEST_TRANSMIT, flags: REQUEST_REUSE, ..good }, Status::INVALID_PARAMETER),
        (SocketRequest { kind: REQUEST_SHUT, ..good }, Status::INVALID_PARAMETER), (SocketRequest { kind: REQUEST_ACCEPT, target: stream, ..good }, Status::INVALID_PARAMETER),
        (SocketRequest { kind: REQUEST_CONNECT, address: here, ..good }, Status::INVALID_PARAMETER),
        (SocketRequest { kind: REQUEST_ACCEPT, target: event, ..good }, Status::OBJECT_TYPE_MISMATCH),
        (SocketRequest { port: event, ..good }, Status::OBJECT_TYPE_MISMATCH), (SocketRequest { port: 0x7777_0000, ..good }, Status::INVALID_HANDLE),
        (SocketRequest { kind: REQUEST_SEND, address: local(65536), ..good }, Status::INVALID_PARAMETER)] {
        let got = start(packets, request);
        assert!(got == status, "{:x} statt {:x}", got.0, status.0);
    }
    let whole = [SocketBuffer { length: u32::MAX, unused: 0, data: own }; 2];
    expect!(start(packets, SocketRequest { kind: REQUEST_SEND, buffers: &raw const whole as u64, count: 2, address: here, ..good }), INVALID_PARAMETER);
    // Für das Senden braucht es das Recht dazu, und ein fremdes Handle ist kein Anschluss.
    expect!(start(weak, SocketRequest { kind: REQUEST_SEND, address: here, ..good }), ACCESS_DENIED);
    expect!(start(event, good), OBJECT_TYPE_MISMATCH);
    expect!(NyuCancelRequest(event, 0, 0), OBJECT_TYPE_MISMATCH);
    expect!(NyuCancelRequest(packets, 0, 0), NOT_FOUND);
    expect!(NtCreateIoCompletion(&mut port, access::IO_COMPLETION_ALL, 0, 0), SUCCESS);
    expect!(NyuBindSocket(packets, event, 0, 0), OBJECT_TYPE_MISMATCH);
    expect!(NyuBindSocket(packets, port, 0, 4), INVALID_PARAMETER);

    // Während er läuft, nimmt das Programm den Speicher weg. Der Kernel merkt es und schreibt nirgendwohin.
    let mut gone = 0;
    expect!(NtAllocateVirtualMemory(CURRENT_PROCESS, &mut gone, 0, &mut 0x1_0000, 0x3000, 4), SUCCESS);
    let lost = SocketBuffer { length: 64, unused: 0, data: gone };
    expect!(start(packets, SocketRequest { buffers: &raw const lost as u64, ..good }), PENDING);
    expect!(NyuWaitRequest(place as *const u64, &-10_000), TIMEOUT);
    expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut gone, &mut 0, 0x8000), SUCCESS);
    expect!(NyuSendSocket(packets, own as *const u8, 9, &here, &mut count), SUCCESS);
    expect!(NyuWaitRequest(place as *const u64, null()), SUCCESS);
    assert!(order[0] == Status::ACCESS_VIOLATION.0.into() && order[1] == 0);
    // Dasselbe mit dem OVERLAPPED, und mit einem Stapel, den es nicht mehr gibt
    let mut gone = 0;
    expect!(NtAllocateVirtualMemory(CURRENT_PROCESS, &mut gone, 0, &mut 0x1_0000, 0x3000, 4), SUCCESS);
    expect!(start(packets, SocketRequest { overlapped: gone, ..good }), PENDING);
    expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut gone, &mut 0, 0x8000), SUCCESS);
    expect!(NyuSendSocket(packets, own as *const u8, 9, &here, &mut count), SUCCESS);
    let mut thread = 0;
    expect!(NtCreateThreadEx(&mut thread, THREAD_ALL, 0, CURRENT_PROCESS, leave_request, packets, 0, 0, 0, 65536, 0), SUCCESS);
    expect!(NtWaitForSingleObject(thread, 0, null()), SUCCESS);
    expect!(NtClose(thread), SUCCESS);
    assert!((&raw const LATE[0]).read_volatile() == Status::CANCELLED.0.into(), "Auftrag eines beendeten Threads läuft weiter");
    expect!(NyuCancelRequest(packets, 0, 0), NOT_FOUND);

    // So viele, wie es geht. Alle kommen zurück, und jeder Platz am Port ist danach wieder frei.
    expect!(NyuBindSocket(packets, port, 5, 0), SUCCESS);
    expect!(NyuBindSocket(packets, port, 6, 0), INVALID_PARAMETER);
    let mut orders = [[0u64; 4]; 130];
    for _ in 0..2 {
        let most = orders.iter_mut().map(|order| start(packets, SocketRequest { overlapped: order.as_mut_ptr() as u64, ..good }))
            .take_while(|status| *status == Status::PENDING).count();
        assert!(most == 128, "{most} Aufträge");
        expect!(NyuCancelRequest(packets, 0, 0), SUCCESS);
        for order in &orders[..most] {
            let (mut key, mut value, mut result) = (0, 0, [0u64; 2]);
            expect!(NtRemoveIoCompletion(port, &mut key, &mut value, &mut result, &0), SUCCESS);
            assert!(key == 5 && value == order.as_ptr() as u64 && result == [Status::CANCELLED.0.into(), 0] && order[..2] == result);
        }
        expect!(NtRemoveIoCompletion(port, &mut 0, &mut 0, &mut [0; 2], &0), TIMEOUT);
    }
    // Ist der Port voll, gibt es keinen neuen Auftrag, statt später ein Ergebnis zu verlieren.
    let mut filled = 0;
    while NtSetIoCompletion(port, 0, 0, Status::SUCCESS, 0) == Status::SUCCESS {
        filled += 1;
    }
    assert!(filled == 16384);
    expect!(start(packets, good), INSUFFICIENT_RESOURCES);
    expect!(NtRemoveIoCompletion(port, &mut 0, &mut 0, &mut [0; 2], &0), SUCCESS);
    expect!(start(packets, good), PENDING);
    expect!(NtSetIoCompletion(port, 0, 0, Status::SUCCESS, 0), INSUFFICIENT_RESOURCES);
    // Der Port ist zu, der Auftrag läuft trotzdem zu Ende.
    expect!(NtClose(port), SUCCESS);
    expect!(NyuSendSocket(packets, own as *const u8, 9, &here, &mut count), SUCCESS);
    expect!(NyuWaitRequest(place as *const u64, null()), SUCCESS);
    assert!(order[..2] == [0, 9]);
    expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut page, &mut 0, 0x8000), SUCCESS);
    // Einer bleibt offen, bis der Anschluss zugeht. Der Port ist noch voll, deshalb mit dem niedrigsten Bit ohne ihn.
    LATE = [0, 0, 0, 1];
    expect!(start(packets, SocketRequest { overlapped: &raw mut LATE as u64, ..good }), PENDING);
}
/// Das Gerät AFD mit falschen Zeigern, Handles und Fragen
unsafe fn afd(stream: u64, packets: u64, weak: u64, event: u64) {
    use nt::afd::*;
    let (mut block, mut port, mut own) = ([0u64; 2], 0, [0u64; 2]);
    let text: [u16; 11] = core::array::from_fn(|i| AFD_NAME.as_bytes()[i].into());
    let name = Text::new(&text);
    let attributes = Attributes::new(&name);
    let mut device = 0;
    let open = |device: &mut u64, access, disposition, options| NtCreateFile(device, access, &attributes, &mut [0; 2], 0, 0, 7, disposition, options, 0, 0);
    expect!(open(&mut device, SYNCHRONIZE, FILE_CREATE, 0), ACCESS_DENIED);
    expect!(open(&mut device, SYNCHRONIZE, FILE_OPEN, FILE_SYNCHRONOUS_NONALERT), NOT_SUPPORTED);
    expect!(open(&mut device, SYNCHRONIZE, FILE_OPEN, FILE_DIRECTORY_FILE), NOT_A_DIRECTORY);
    expect!(open(&mut device, SYNCHRONIZE, FILE_OPEN, 0), SUCCESS);
    let good = PollInfo { timeout: i64::MAX, count: 1, exclusive: 0, socket: packets, events: POLL_RECEIVE, status: 0 };
    let (mut info, size) = (good, size_of::<PollInfo>() as u32);
    let place = &raw mut block as u64;
    let out = &raw mut info as u64;
    let ask = |through, event, input: &PollInfo, result: u64, output: u64, lengths: [u32; 2]| NtDeviceIoControlFile(through, event, 0, 0,
        result as *mut _, IOCTL_AFD_POLL, (&raw const *input).cast(), lengths[0], output as *mut u8, lengths[1]);
    for bad in [0, KERNEL, DIRECT, USER_END - 8, 1 << 47, u64::MAX - 23, afd as *const () as u64 & !7] {
        expect!(ask(device, 0, &good, bad, out, [size; 2]), ACCESS_VIOLATION);
        expect!(ask(device, 0, &good, place, bad, [size; 2]), ACCESS_VIOLATION);
        if bad != afd as *const () as u64 & !7 {
            expect!(NtDeviceIoControlFile(device, 0, 0, 0, &mut block, IOCTL_AFD_POLL, bad as *const u8, size, out as *mut u8, size), ACCESS_VIOLATION);
        }
    }
    for (input, status) in [(PollInfo { count: 0, ..good }, Status::INVALID_PARAMETER), (PollInfo { count: 2, ..good }, Status::NOT_SUPPORTED),
        (PollInfo { count: u32::MAX, ..good }, Status::NOT_SUPPORTED), (PollInfo { events: 0x800, ..good }, Status::INVALID_PARAMETER),
        (PollInfo { socket: event, ..good }, Status::OBJECT_TYPE_MISMATCH), (PollInfo { socket: device, ..good }, Status::OBJECT_TYPE_MISMATCH),
        (PollInfo { socket: 0x7777_0000, ..good }, Status::INVALID_HANDLE)] {
        let got = ask(device, 0, &input, place, out, [size; 2]);
        assert!(got == status, "{:x} statt {:x}", got.0, status.0);
    }
    expect!(ask(device, 0, &good, place + 4, out, [size; 2]), DATATYPE_MISALIGNMENT);
    expect!(ask(device, 0, &good, place, out, [size - 1, size]), INVALID_PARAMETER);
    expect!(ask(device, 0, &good, place, out, [size, size - 1]), INVALID_PARAMETER);
    expect!(ask(device, packets, &good, place, out, [size; 2]), OBJECT_TYPE_MISMATCH);
    expect!(ask(event, 0, &good, place, out, [size; 2]), INVALID_DEVICE_REQUEST);
    expect!(NtDeviceIoControlFile(device, 0, 0, 0, &mut block, IOCTL_AFD_POLL + 4, out as *const u8, size, out as *mut u8, size), INVALID_DEVICE_REQUEST);
    expect!(NtDeviceIoControlFile(device, 0, 1, 0, &mut block, IOCTL_AFD_POLL, out as *const u8, size, out as *mut u8, size), NOT_SUPPORTED);
    // Wer nur schreiben darf, erfährt auch nichts über den Anschluss.
    let mut mute = 0;
    expect!(NtDuplicateObject(CURRENT_PROCESS, packets, CURRENT_PROCESS, &mut mute, FILE_WRITE_DATA, 0, 0), SUCCESS);
    expect!(ask(device, 0, &PollInfo { socket: mute, ..good }, place, out, [size; 2]), ACCESS_DENIED);
    expect!(NtClose(mute), SUCCESS);
    // Der Speicher für die Antwort verschwindet, während gefragt wird.
    let mut gone = 0;
    expect!(NtAllocateVirtualMemory(CURRENT_PROCESS, &mut gone, 0, &mut 0x1_0000, 0x3000, 4), SUCCESS);
    let short = PollInfo { timeout: -200_000, socket: weak, ..good };
    expect!(ask(device, 0, &short, place, gone, [size; 2]), PENDING);
    expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut gone, &mut 0, 0x8000), SUCCESS);
    expect!(NyuWaitRequest(place as *const u64, null()), SUCCESS);
    assert!(block == [Status::ACCESS_VIOLATION.0.into(), 0]);
    // So viele, wie es geht, über Gerät und Anschluss. Jedes bricht nur seine eigenen ab.
    let (mut blocks, mut infos) = ([[0u64; 2]; 130], [good; 130]);
    let most = blocks.iter_mut().zip(&mut infos).enumerate().map(|(i, (block, info))| {
        ask([device, stream][i % 2], 0, &good, block.as_mut_ptr() as u64, &raw mut *info as u64, [size; 2])
    }).take_while(|status| *status == Status::PENDING).count();
    assert!(most == 127, "{most} Abfragen"); // Ein Auftrag aus `requests` ist noch offen.
    expect!(NyuCancelRequest(device, 0, 0), SUCCESS);
    expect!(NyuCancelRequest(device, 0, 0), NOT_FOUND);
    assert!((0..most).all(|i| blocks[i][0] == u64::from([Status::CANCELLED, Status::PENDING][i % 2].0)));
    // Eine, die alle anderen dieser Art ersetzt, lässt gewöhnliche in Ruhe.
    let alone = PollInfo { exclusive: 1, ..good };
    expect!(ask(device, 0, &alone, place, out, [size; 2]), PENDING);
    expect!(ask(device, 0, &alone, &raw mut own as u64, out, [size; 2]), PENDING);
    assert!(block == [0, POLL_HEAD as u64] && blocks[1][0] == u64::from(Status::PENDING.0));
    expect!(NyuCancelRequest(stream, 0, 0), SUCCESS);
    // Mit dem Gerät enden die übrigen.
    expect!(NtClose(device), SUCCESS);
    expect!(NyuWaitRequest(&raw const own[0], null()), SUCCESS);
    assert!(own[0] == Status::CANCELLED.0.into());

    // Am Port warten und sich dabei unterbrechen lassen
    let (mut key, mut value, mut result) = (0, 0, [0u64; 2]);
    expect!(NtCreateIoCompletion(&mut port, access::IO_COMPLETION_ALL, 0, 0), SUCCESS);
    expect!(NtResetEvent(event, null_mut()), SUCCESS);
    for bad in [0, KERNEL, USER_END - 4] {
        expect!(NyuRemoveCompletion(port, event, bad as *mut u64, &mut value, &mut result, &0), ACCESS_VIOLATION);
        expect!(NyuRemoveCompletion(port, event, &mut key, bad as *mut u64, &mut result, &0), ACCESS_VIOLATION);
        expect!(NyuRemoveCompletion(port, event, &mut key, &mut value, bad as *mut [u64; 2], &0), ACCESS_VIOLATION);
    }
    expect!(NyuRemoveCompletion(event, event, &mut key, &mut value, &mut result, &0), OBJECT_TYPE_MISMATCH);
    expect!(NyuRemoveCompletion(port, port, &mut key, &mut value, &mut result, &0), OBJECT_TYPE_MISMATCH);
    expect!(NyuRemoveCompletion(port, event, &mut key, &mut value, &mut result, &0), TIMEOUT);
    expect!(NtSetEvent(event, null_mut()), SUCCESS);
    expect!(NyuRemoveCompletion(port, event, &mut key, &mut value, &mut result, null()), USER_APC);
    expect!(NtClose(port), SUCCESS);
}
fn angriff_code() -> u64 {
    requests as *const () as u64 & !7
}
/// Leitungen mit falschen Zeigern, Handles, Rechten und Längen
unsafe fn pipes() {
    use nt::pipe::*;
    let bad = [0, KERNEL, DIRECT, USER_END - 4, 1 << 47, u64::MAX - 20];
    let (mut read, mut write, mut result, mut buffer) = (0, 0, [0u64; 2], [7u8; 64]);
    for place in bad {
        expect!(NyuCreatePipe(place as *mut u64, &mut write, 0, 0), ACCESS_VIOLATION);
        expect!(NyuCreatePipe(&mut read, place as *mut u64, 0, 0), ACCESS_VIOLATION);
    }
    expect!(NyuCreatePipe(&mut read, &mut write, !OBJ_INHERIT, 0), INVALID_PARAMETER);
    // Auch die größte Bitte bekommt nur einen begrenzten Puffer.
    expect!(NyuCreatePipe(&mut read, &mut write, 0, u32::MAX), SUCCESS);
    let send = |bytes: *const u8, length| { let mut r = [0; 2]; NtWriteFile(write, 0, 0, 0, &mut r, bytes, length, 0, 0) };
    let take = |bytes: *mut u8, length| { let mut r = [0; 2]; NtReadFile(read, 0, 0, 0, &mut r, bytes, length, null(), 0) };
    for place in bad {
        expect!(send(place as *const u8, 9), ACCESS_VIOLATION);
    }
    expect!(send(buffer.as_ptr(), 9), SUCCESS);
    // Ein falsches Ziel darf ablehnen, aber nichts beschädigen. Ob die Bytes danach noch da sind, ist offen.
    expect!(take(KERNEL as *mut u8, 9), ACCESS_VIOLATION);
    expect!(send(buffer.as_ptr(), 9), SUCCESS);
    // Eine riesige Länge liest nur, was da ist.
    expect!(NtReadFile(read, 0, 0, 0, &mut result, buffer.as_mut_ptr(), 64, null(), 0), SUCCESS);
    assert!((9..=18).contains(&result[1]) && buffer == [7; 64]);
    for (handle, code, length, status) in [(read, FSCTL_PIPE_PEEK, 15, Status::INFO_LENGTH_MISMATCH), (write, FSCTL_PIPE_PEEK, 64, Status::ACCESS_DENIED),
        (read, FSCTL_PIPE_PROCESSES, 7, Status::INFO_LENGTH_MISMATCH), (read, FSCTL_PIPE_CLIENT, 7, Status::INFO_LENGTH_MISMATCH),
        (0x7ff0, FSCTL_PIPE_CLIENT, 64, Status::INVALID_HANDLE), (read, 0x1234, 64, Status::INVALID_DEVICE_REQUEST),
        (write, FSCTL_PIPE_IMPERSONATE, 0, Status::INVALID_DEVICE_REQUEST), (0x7ff0, FSCTL_PIPE_IMPERSONATE, 0, Status::INVALID_HANDLE),
        (read, FSCTL_PIPE_WAIT, 64, Status::OBJECT_TYPE_MISMATCH), (0x7ff0, FSCTL_PIPE_PEEK, 64, Status::INVALID_HANDLE)] {
        let got = NtFsControlFile(handle, 0, 0, 0, &mut result, code, null(), 0, buffer.as_mut_ptr(), length);
        assert!(got == status, "{code:x}: {:x} statt {:x}", got.0, status.0);
    }
    for place in bad {
        expect!(NtFsControlFile(read, 0, 0, 0, &mut result, FSCTL_PIPE_PEEK, null(), 0, place as *mut u8, 64), ACCESS_VIOLATION);
        expect!(NtFsControlFile(read, 0, 0, 0, place as *mut [u64; 2], FSCTL_PIPE_PEEK, null(), 0, buffer.as_mut_ptr(), 64), ACCESS_VIOLATION);
    }
    expect!(NtFsControlFile(read, 1, 0, 0, &mut result, FSCTL_PIPE_PEEK, null(), 0, buffer.as_mut_ptr(), 64), NOT_SUPPORTED);
    for mode in [[2u32, 0], [0, 2], [1, 0], [u32::MAX; 2]] {
        expect!(NtSetInformationFile(read, &mut result, mode.as_ptr().cast(), 8, FILE_PIPE_INFORMATION), INVALID_PARAMETER);
    }

    // Warten mit unsinnigen Angaben
    let (path, length) = wide(r"\??\pipe\");
    let name = Text::new(&path[..length]);
    let mut root = 0;
    expect!(NtOpenFile(&mut root, FILE_READ_ATTRIBUTES | SYNCHRONIZE, &Attributes::new(&name), &mut result, 3, FILE_SYNCHRONOUS_NONALERT), SUCCESS);
    let mut question = [0u8; 600];
    question[..8].copy_from_slice(&(-1i64).to_le_bytes());
    question[12] = 1;
    question[14] = b'q';
    for (count, length, status) in [(2u32, 13, Status::INVALID_PARAMETER), (2, 15, Status::INVALID_PARAMETER), (3, 20, Status::INVALID_PARAMETER),
        (u32::MAX, 20, Status::INVALID_PARAMETER), (2, 600, Status::INVALID_PARAMETER), (2, 16, Status::OBJECT_NAME_NOT_FOUND)] {
        question[8..12].copy_from_slice(&count.to_le_bytes());
        let got = NtFsControlFile(root, 0, 0, 0, &mut result, FSCTL_PIPE_WAIT, question.as_ptr(), length, null_mut(), 0);
        assert!(got == status, "Warten {count} {length}: {:x}", got.0);
    }
    expect!(NtFsControlFile(root, 0, 0, 0, &mut result, FSCTL_PIPE_WAIT, KERNEL as *const u8, 16, null_mut(), 0), ACCESS_VIOLATION);

    let (path, length) = wide(r"\??\pipe\angriff");
    let name = Text::new(&path[..length]);
    let mut attributes = Attributes::new(&name);
    let mut server = 0;
    let (access, wait) = (GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE, -10_000i64);
    let mut offer = |attributes: *const Attributes, share, disposition, messages, reading, limit, wait: *const i64|
        NtCreateNamedPipeFile(&mut server, access, attributes, &mut [0; 2], share, disposition, FILE_SYNCHRONOUS_NONALERT, messages,
            reading, 1, limit, u32::MAX, u32::MAX, wait);
    for (share, disposition, messages, reading, limit) in [(0, FILE_CREATE, 0, 0, 1), (4, FILE_CREATE, 0, 0, 1), (3, FILE_OPEN, 0, 0, 1),
        (3, FILE_CREATE, 2, 0, 1), (3, FILE_CREATE, 0, 1, 1), (3, FILE_CREATE, 0, 0, 0)] {
        expect!(offer(&attributes, share, disposition, messages, reading, limit, &wait), INVALID_PARAMETER);
    }
    expect!(offer(&attributes, 3, FILE_CREATE, 0, 0, 1, &5), INVALID_PARAMETER);
    for place in bad {
        expect!(offer(place as *const Attributes, 3, FILE_CREATE, 0, 0, 1, &wait), ACCESS_VIOLATION);
        expect!(offer(&attributes, 3, FILE_CREATE, 0, 0, 1, place as *const i64), ACCESS_VIOLATION);
    }
    attributes.security = KERNEL;
    expect!(offer(&attributes, 3, FILE_CREATE, 0, 0, 1, &wait), ACCESS_VIOLATION);
    attributes.security = 0;
    // Viele Anschlüsse: Irgendwann ist Schluss, und danach ist wieder alles frei.
    let mut many = [0; 200];
    let mut count = 0;
    for target in &mut many {
        let status = NtCreateNamedPipeFile(target, access, &attributes, &mut [0; 2], 3, FILE_OPEN_IF, FILE_SYNCHRONOUS_NONALERT, 1, 1, 1,
            u32::MAX, 0, 0, &wait);
        if status != Status::SUCCESS {
            assert!(matches!(status, Status::NO_MEMORY | Status::INSUFFICIENT_RESOURCES), "{:x}", status.0);
            break;
        }
        count += 1;
    }
    assert!(count > 20, "{count} Anschlüsse");
    for handle in many[..count].iter().chain(&[read, write, root]) {
        expect!(NtClose(*handle), SUCCESS);
    }
    let mut late = 0;
    expect!(NtOpenFile(&mut late, access, &attributes, &mut result, 3, FILE_SYNCHRONOUS_NONALERT), OBJECT_NAME_NOT_FOUND);
}
/// Aufträge im Hintergrund an Pipes und Dateien: Hier schreibt oft die andere Seite in den Speicher des Wartenden.
unsafe fn background_pipes() {
    use net::*;
    let (path, length) = wide(r"\??\pipe\angriff-hintergrund");
    let name = Text::new(&path[..length]);
    let attributes = Attributes::new(&name);
    let access = GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE;
    let (mut server, mut client, mut event, mut port) = (0, 0, 0, 0);
    let (mut order, mut second, mut data, mut count) = ([0u64; 4], [0u64; 4], [7u8; 64], 0);
    let (place, own) = (&raw mut order as u64, data.as_mut_ptr() as u64);
    let part = SocketBuffer { length: 64, unused: 0, data: own };
    let good = SocketRequest { kind: REQUEST_RECEIVE, overlapped: place, buffers: &raw const part as u64, count: 1, ..SocketRequest::default() };
    let send = SocketRequest { kind: REQUEST_SEND, overlapped: &raw mut second as u64, ..good };
    let listen = SocketRequest { kind: REQUEST_ACCEPT, buffers: 0, count: 0, ..good };
    let start = |handle, request: SocketRequest| NyuStartRequest(handle, &request, &mut 0);
    expect!(NtCreateEvent(&mut event, access::EVENT_ALL, 0, 0, 0), SUCCESS);
    expect!(NtCreateIoCompletion(&mut port, access::IO_COMPLETION_ALL, 0, 0), SUCCESS);
    expect!(NtCreateNamedPipeFile(&mut server, access, &attributes, &mut [0; 2], 3, FILE_CREATE, 0, 0, 0, 0, 1, 4096, 4096, &-10_000), SUCCESS);
    // Auf einen Client warten, abbrechen, wieder warten. Zu lesen gibt es vorher nichts.
    for request in [good, send] {
        assert!(!matches!(start(server, request), Status::SUCCESS | Status::PENDING));
    }
    expect!(NyuCancelRequest(server, 0, 0), NOT_FOUND);
    expect!(start(server, listen), PENDING);
    expect!(NyuCancelRequest(server, 8, 0), NOT_FOUND);
    expect!(NyuCancelRequest(server, place, 0), SUCCESS);
    assert!(order[0] == Status::CANCELLED.0.into());
    expect!(start(server, listen), PENDING);
    expect!(NtOpenFile(&mut client, access, &attributes, &mut [0; 2], 3, 0), SUCCESS);
    expect!(NyuWaitRequest(place as *const u64, null()), SUCCESS);
    assert!(order[..2] == [0, 0]);
    expect!(start(server, listen), PIPE_CONNECTED);
    expect!(start(client, listen), INVALID_DEVICE_REQUEST);
    // The same with `NtReadFile` and an event. The result comes later, so a wrong address has to fail right away.
    for handle in [server, client] {
        for bad in [KERNEL, DIRECT, USER_END - 8, 1 << 47, u64::MAX - 23] {
            expect!(NtReadFile(handle, event, 0, 0, bad as *mut [u64; 2], own as *mut u8, 64, null(), 0), ACCESS_VIOLATION);
            expect!(NtWriteFile(handle, event, 0, 0, bad as *mut [u64; 2], own as *const u8, 64, 0, 0), ACCESS_VIOLATION);
            expect!(NtReadFile(handle, event, 0, 0, &mut [0; 2], bad as *mut u8, 64, null(), 0), ACCESS_VIOLATION);
            expect!(NtWriteFile(handle, event, 0, 0, &mut [0; 2], bad as *const u8, 64, 0, 0), ACCESS_VIOLATION);
        }
        expect!(NtReadFile(handle, event, 0, 0, (place + 4) as *mut [u64; 2], own as *mut u8, 64, null(), 0), DATATYPE_MISALIGNMENT);
        expect!(NtReadFile(handle, server, 0, 0, place as *mut [u64; 2], own as *mut u8, 64, null(), 0), OBJECT_TYPE_MISMATCH);
        expect!(NtReadFile(handle, 0x7ff0, 0, 0, place as *mut [u64; 2], own as *mut u8, 64, null(), 0), INVALID_HANDLE);
        expect!(NtReadFile(handle, event, 1, 0, place as *mut [u64; 2], own as *mut u8, 64, null(), 0), NOT_SUPPORTED);
    }

    let file = create(r"\??\C:\Benutzer\Nutzer\hintergrund.bin", GENERIC_READ | GENERIC_WRITE | DELETE, FILE_OVERWRITE_IF, FILE_DELETE_ON_CLOSE);
    let file = file.unwrap_or_else(|status| panic!("Datei: {:x}", status.0));
    let mut page = 0;
    expect!(NtAllocateVirtualMemory(CURRENT_PROCESS, &mut page, 0, &mut 4096, 0x3000, 2), SUCCESS); // nur lesbar
    // In der Datei muss etwas stehen, sonst endet das Lesen vor dem falschen Zeiger.
    expect!(start(file, send), SUCCESS);
    for handle in [server, client, file] {
        for bad in [0, KERNEL, DIRECT, USER_END - 8, 1 << 47, u64::MAX - 23, page] {
            if bad != 0 && bad != page {
                expect!(NyuStartRequest(handle, bad as *const SocketRequest, &mut count), ACCESS_VIOLATION);
                expect!(start(handle, SocketRequest { buffers: bad, ..good }), ACCESS_VIOLATION);
                let part = SocketBuffer { length: 64, unused: 0, data: bad };
                expect!(start(handle, SocketRequest { buffers: &raw const part as u64, ..send }), ACCESS_VIOLATION);
            }
            expect!(NyuStartRequest(handle, &good, bad as *mut u32), ACCESS_VIOLATION);
            expect!(start(handle, SocketRequest { overlapped: bad, ..good }), ACCESS_VIOLATION);
            let part = SocketBuffer { length: 64, unused: 0, data: bad };
            expect!(start(handle, SocketRequest { buffers: &raw const part as u64, ..good }), ACCESS_VIOLATION);
        }
        for (request, status) in [(SocketRequest { overlapped: place + 4, ..good }, Status::DATATYPE_MISALIGNMENT),
            (SocketRequest { count: MOST_BUFFERS + 1, ..good }, Status::INVALID_PARAMETER), (SocketRequest { count: u32::MAX, ..good }, Status::INVALID_PARAMETER),
            (SocketRequest { flags: 2, ..good }, Status::INVALID_PARAMETER),
            (SocketRequest { port: event, ..good }, Status::OBJECT_TYPE_MISMATCH), (SocketRequest { port: 0x7777_0000, ..good }, Status::INVALID_HANDLE)] {
            let got = start(handle, request);
            assert!(got == status, "{:x} statt {:x}", got.0, status.0);
        }
        for kind in [REQUEST_CONNECT, REQUEST_SHUT, 5, u32::MAX] {
            assert!(!matches!(start(handle, SocketRequest { kind, ..good }), Status::SUCCESS | Status::PENDING), "Art {kind}");
        }
        expect!(NyuBindSocket(handle, event, 0, 0), OBJECT_TYPE_MISMATCH);
        expect!(NyuBindSocket(handle, port, 0, 4), INVALID_PARAMETER);
        expect!(NyuCancelRequest(handle, 0, 0), NOT_FOUND);
        // Mit weniger Rechten geht auch weniger.
        let mut weak = 0;
        expect!(NtDuplicateObject(CURRENT_PROCESS, handle, CURRENT_PROCESS, &mut weak, FILE_READ_DATA, 0, 0), SUCCESS);
        expect!(start(weak, send), ACCESS_DENIED);
        expect!(NtClose(weak), SUCCESS);
        expect!(NtDuplicateObject(CURRENT_PROCESS, handle, CURRENT_PROCESS, &mut weak, FILE_WRITE_DATA, 0, 0), SUCCESS);
        expect!(start(weak, good), ACCESS_DENIED);
        expect!(NtClose(weak), SUCCESS);
    }
    // Stellen in der Datei, die es nicht gibt. -2 hieße: wo die Datei gerade steht, das weiß im Hintergrund niemand.
    for (request, wrong) in [(good, -1i64), (good, -2), (good, i64::MIN), (send, -2), (send, i64::MIN)] {
        (order[2], second[2]) = (wrong as u64, wrong as u64);
        assert!(start(file, request) != Status::SUCCESS, "Stelle {wrong}");
    }
    (order, second) = ([0; 4], [0; 4]);
    expect!(NtClose(file), SUCCESS);

    // Der Speicher verschwindet, während der Auftrag läuft: einmal der für die Daten, einmal das OVERLAPPED.
    for lose_order in [false, true] {
        let mut gone = 0;
        expect!(NtAllocateVirtualMemory(CURRENT_PROCESS, &mut gone, 0, &mut 0x1_0000, 0x3000, 4), SUCCESS);
        let lost = SocketBuffer { length: 64, unused: 0, data: gone };
        let request = if lose_order { SocketRequest { overlapped: gone, ..good } } else { SocketRequest { buffers: &raw const lost as u64, ..good } };
        expect!(start(client, request), PENDING);
        expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut gone, &mut 0, 0x8000), SUCCESS);
        // Wer schreibt, merkt davon nichts.
        expect!(start(server, send), SUCCESS);
        if !lose_order {
            expect!(NyuWaitRequest(place as *const u64, null()), SUCCESS);
            assert!(order[0] == Status::ACCESS_VIOLATION.0.into() && order[1] == 0);
        }
        // Übrig bleiben darf etwas, das räumt die nächste Runde weg.
        while start(client, good) == Status::SUCCESS {}
        expect!(NyuCancelRequest(client, 0, 0), SUCCESS);
    }
    // Beim Schreiben: Der Rest wird erst geholt, wenn Platz ist, und dann gibt es ihn nicht mehr.
    let mut gone = 0;
    expect!(NtAllocateVirtualMemory(CURRENT_PROCESS, &mut gone, 0, &mut 0x4_0000, 0x3000, 4), SUCCESS);
    let lost = SocketBuffer { length: 0x4_0000, unused: 0, data: gone };
    expect!(start(server, SocketRequest { buffers: &raw const lost as u64, ..send }), PENDING);
    expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut gone, &mut 0, 0x8000), SUCCESS);
    let mut got = 0;
    while start(client, good) == Status::SUCCESS {
        got += order[1];
    }
    expect!(NyuCancelRequest(client, 0, 0), SUCCESS);
    expect!(NyuWaitRequest(&raw const second[0], null()), SUCCESS);
    assert!(second[0] == Status::ACCESS_VIOLATION.0.into() && got < 0x4_0000, "{:x} nach {got}", second[0]);

    // Mit dem Thread enden seine Aufträge.
    let mut thread = 0;
    expect!(NtCreateThreadEx(&mut thread, THREAD_ALL, 0, CURRENT_PROCESS, leave_request, client, 0, 0, 0, 65536, 0), SUCCESS);
    expect!(NtWaitForSingleObject(thread, 0, null()), SUCCESS);
    expect!(NtClose(thread), SUCCESS);
    assert!((&raw const LATE[0]).read_volatile() == Status::CANCELLED.0.into(), "Auftrag eines beendeten Threads läuft weiter");
    expect!(NyuCancelRequest(client, 0, 0), NOT_FOUND);

    // So viele, wie es geht, alle kommen am Port an. Zuletzt geht das Handle mit offenen Aufträgen zu.
    expect!(NyuBindSocket(client, port, 5, 0), SUCCESS);
    expect!(NyuBindSocket(client, port, 6, 0), INVALID_PARAMETER);
    let mut orders = [[0u64; 4]; 130];
    for close in [false, true] {
        let most = orders.iter_mut().map(|order| start(client, SocketRequest { overlapped: order.as_mut_ptr() as u64, ..good }))
            .take_while(|status| *status == Status::PENDING).count();
        assert!(most == 128, "{most} Aufträge");
        // Nach dem Schließen stellt ein Dienst des Kernels die Ergebnisse zu, das darf einen Moment dauern.
        let (status, wait) = if close {
            expect!(NtClose(client), SUCCESS);
            (Status::PIPE_BROKEN, -50_000_000i64)
        } else {
            expect!(NyuCancelRequest(client, 0, 0), SUCCESS);
            (Status::CANCELLED, 0)
        };
        for order in &orders[..most] {
            let (mut key, mut value, mut result) = (0, 0, [0u64; 2]);
            expect!(NtRemoveIoCompletion(port, &mut key, &mut value, &mut result, &wait), SUCCESS);
            assert!(key == 5 && value == order.as_ptr() as u64 && result == [status.0.into(), 0] && order[..2] == result);
        }
        expect!(NtRemoveIoCompletion(port, &mut 0, &mut 0, &mut [0; 2], &0), TIMEOUT);
    }
    // Die andere Seite ist weg, da wartet niemand mehr ewig.
    for request in [good, send] {
        assert!(!matches!(start(server, request), Status::SUCCESS | Status::PENDING));
    }
    expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut page, &mut 0, 0x8000), SUCCESS);
    for handle in [server, event, port] {
        expect!(NtClose(handle), SUCCESS);
    }
}
/// Mit aktivem Fenster
unsafe fn clipboard() {
    static mut LARGE: [u16; 100_000] = [0; 100_000];
    static mut MORE: [u8; 150_001] = [0; 150_001];
    let (large, more) = (&mut *(&raw mut LARGE), &mut *(&raw mut MORE));
    large.iter_mut().enumerate().for_each(|(i, unit)| *unit = i as u16);
    more.iter_mut().enumerate().for_each(|(i, byte)| *byte = (i % 251) as u8);
    let (mut info, mut number, mut back) = ([0; 3], 0, [0u16; 8]);
    expect!(NyuSetClipboard(large.as_ptr(), 100_000, more.as_ptr(), 150_001, &mut number), SUCCESS);
    for (units, bytes) in [(8, 200_000), (100_000, 150_000), (99_999, 150_001), (0, 0)] {
        expect!(NyuGetClipboard(back.as_mut_ptr(), units, back.as_mut_ptr().cast(), bytes, &mut info), BUFFER_TOO_SMALL);
        assert!(info == [number, 100_000, 150_001] && back == [0; 8]);
    }
    large.fill(0);
    more.fill(0);
    expect!(NyuGetClipboard(large.as_mut_ptr(), 100_000, more.as_mut_ptr(), 150_001, &mut info), SUCCESS);
    assert!(large.iter().enumerate().all(|(i, &unit)| unit == i as u16));
    assert!(more.iter().enumerate().all(|(i, &byte)| byte == (i % 251) as u8));
    for bad in [0, KERNEL, DIRECT, USER_END - 8, 1 << 47, u64::MAX - 20] {
        expect!(NyuGetClipboard(bad as *mut u16, 100_000, more.as_mut_ptr(), 150_001, &mut info), ACCESS_VIOLATION);
        expect!(NyuGetClipboard(large.as_mut_ptr(), 100_000, bad as *mut u8, 150_001, &mut info), ACCESS_VIOLATION);
        expect!(NyuGetClipboard(large.as_mut_ptr(), 100_000, more.as_mut_ptr(), 150_001, bad as *mut [u32; 3]), ACCESS_VIOLATION);
    }
    // Hintergrundbild: nur in der Größe des Bildschirms, und nur aus eigenem Speicher
    let mut about = [0u32; INFO_WORDS];
    expect!(NtUserGetDesktopInfo(&mut about), SUCCESS);
    let screen = [about[16], about[17]];
    // Größe der Darstellung: nur bekannte Stufen, auf denen man noch alles erreicht. Hier gehen 100 und 125.
    for percent in [1, 99, 101, 150, 300, 1000, 0x8000_0000, u32::MAX] {
        expect!(NyuSetScale(percent), INVALID_PARAMETER);
    }
    for (percent, width) in [(125, 1024), (125, 1024), (0, 1280), (125, 1024), (100, 1280)] {
        expect!(NyuSetScale(percent), SUCCESS);
        expect!(NtUserGetDesktopInfo(&mut about), SUCCESS);
        assert!(about[0] == width && about[7] == 128_000 / width && about[16..19] == [1280, 800, 100], "{about:?}");
    }
    // Auflösung: Ohne eigenen Treiber geht nur die, die schon gilt.
    let mut mode = [7u32; MODE_WORDS];
    expect!(NyuQueryMode(&mut mode), SUCCESS);
    assert!(mode[..4] == [1280, 800, 1280, 800] && mode[4..MODE_TOUCHED].iter().all(|&word| word == 0), "{mode:?}");
    for (width, height, kind) in [(0, 800, 0), (1280, 0, 0), (799, 800, 0), (800, 599, 0), (8193, 800, 0), (u32::MAX, u32::MAX, 0), (1 << 31, 800, 2), (1280, 800, 4), (0, 0, u32::MAX), (1, 1, 1), (1, 1, 3), (1, 800, 0),
        (0, 0, MODE_PLACE), (0, 4, MODE_PLACE), (4, 1, MODE_PLACE), (0x10, 1, MODE_PLACE), (0x8000, 1, MODE_PLACE), (u32::MAX, 1, MODE_PLACE), (0, 1, MODE_PLACE | 1 << MODE_OUTPUT), (1280, 800, 4 << MODE_OUTPUT), (1280, 800, MODE_SESSION | 1 << MODE_OUTPUT),
        (1, 1, 1 << MODE_OUTPUT), (0, 0, 1 << 16)] {
        expect!(NyuSetMode(width, height, kind), INVALID_PARAMETER);
    }
    for kind in [MODE_KEEP, MODE_BRIEF, MODE_TEST, MODE_SESSION] {
        expect!(NyuSetMode(1920, 1080, kind), NOT_SUPPORTED);
        expect!(NyuSetMode(1280, 800, kind), SUCCESS);
        expect!(NyuSetMode(0, 0, kind), SUCCESS);
    }
    expect!(NyuSetMode(1, 1, MODE_KEEP), NOT_SUPPORTED);
    expect!(NyuSetMode(1280, 800, MODE_KEEP | 1 << MODE_OUTPUT), NOT_SUPPORTED);
    expect!(NyuSetMode(SIDE_LEFT, 1, MODE_PLACE), NOT_SUPPORTED);
    for bad in [1u64, 0xffff_8000_0000_0000, u64::MAX - 8] {
        expect!(NyuQueryMode(bad as *mut [u32; MODE_WORDS]), ACCESS_VIOLATION);
    }
    let mut screens = [[7i32; SCREEN_WORDS]; 4];
    expect!(NyuQueryScreens(&mut screens), SUCCESS);
    assert!(screens[0][..4] == [0, 0, 1280, 800] && screens[0][8..] == [1280, 800, 100, 0] && screens[1..] == [[0; SCREEN_WORDS]; 3], "{screens:?}");
    // Eigene Größe je Bildschirm: Auch Zwischenstufen gehen, aber nie größer, als darauf passt.
    for (percent, output) in [(99, 0), (301, 0), (99, 1), (u32::MAX, 1), (130, 4), (0, u32::MAX)] {
        expect!(NyuSetMode(percent, output, MODE_SCALE), INVALID_PARAMETER);
    }
    expect!(NyuSetMode(130, 0, MODE_SCALE | 1 << MODE_OUTPUT), INVALID_PARAMETER);
    for (percent, output, shown) in [(110, 0, 110), (300, 0, 128), (300, 3, 128), (0, 3, 128), (0, 0, 100)] {
        expect!(NyuSetMode(percent, output, MODE_SCALE), SUCCESS);
        expect!(NyuQueryScreens(&mut screens), SUCCESS);
        assert!(screens[0][10] == shown, "{percent}: {screens:?}");
    }
    for bad in [1u64, 0xffff_8000_0000_0000, u64::MAX - 8] {
        expect!(NyuQueryScreens(bad as *mut [[i32; SCREEN_WORDS]; 4]), ACCESS_VIOLATION);
    }
    // Konsole: Lesen darf nur, wer ein Handle dafür hat, und auf Strg+C warten geht auch nur mit gültigem Speicher.
    let mut line = [0u8; 8];
    expect!(NyuReadConsole(1, &[0, 0], line.as_mut_ptr(), 8, &mut [0; 2]), INVALID_HANDLE);
    expect!(NyuReadConsole(output(), &[0, 0], line.as_mut_ptr(), 8, &mut [0; 2]), ACCESS_DENIED);
    // Einstellungen der Konsole: nur mit dem passenden Handle und nur, was es gibt
    let mut state = [0u32; 6];
    expect!(NyuControlConsole(1, 1, u32::MAX, &mut state), INVALID_HANDLE);
    expect!(NyuControlConsole(output(), 0, u32::MAX, &mut state), ACCESS_DENIED);
    for (which, mode) in [(2, u32::MAX), (u32::MAX, 3), (1, 4), (1, 0x10), (1, 1 << 31)] {
        expect!(NyuControlConsole(output(), which, mode, &mut state), INVALID_PARAMETER);
    }
    for bad in [2u64, 0xffff_8000_0000_0000, u64::MAX - 1] {
        expect!(NyuControlConsole(output(), 1, 7, bad as *mut [u32; 6]), ACCESS_VIOLATION);
    }
    // A console of one's own needs two pipes, and only its own handle controls it.
    for which in [nt::console::PSEUDO_NEW, nt::console::PSEUDO_SIZE, nt::console::PSEUDO_RELEASE, nt::console::PSEUDO_CLEAR] {
        expect!(NyuControlConsole(1, which, 80 | 25 << 16, &mut [0; 6]), INVALID_HANDLE);
        expect!(NyuControlConsole(output(), which, 80 | 25 << 16, &mut [0; 6]), OBJECT_TYPE_MISMATCH);
    }
    expect!(NyuControlConsole(output(), nt::console::PSEUDO_NEW, 80 | 25 << 16, 2u64 as *mut [u32; 6]), ACCESS_VIOLATION);
    // And what a thread waits for is only called off with a handle for it.
    expect!(NyuCancelRequest(1, 0, nt::net::CANCEL_THREAD), INVALID_HANDLE);
    expect!(NyuCancelRequest(output(), 0, nt::net::CANCEL_THREAD), OBJECT_TYPE_MISMATCH);
    for mode in [15, 7, 3] {
        expect!(NyuControlConsole(output(), 1, mode, &mut state), SUCCESS);
    }
    expect!(NyuControlConsole(output(), 1, u32::MAX, &mut state), SUCCESS);
    assert!(state[0] == 3 && state[1] >= 20 && state[2] >= 5 && state[3] < state[1] && state[4] < state[2], "{state:?}");
    // Tasten holt und legt nur hinein, wer die Eingabe hat.
    for action in 0..5 {
        expect!(NyuConsoleKeys(1, action, &mut [0; 4], 1, &mut [0; 2]), INVALID_HANDLE);
        expect!(NyuConsoleKeys(output(), action, &mut [0; 4], 1, &mut [0; 2]), ACCESS_DENIED);
    }
    // Wer nicht aus der Konsole kommt, benennt dort auch nichts.
    expect!(NyuSetConsoleTitle(&Text::new(&[65; 5])), ACCESS_DENIED);
    expect!(NyuSetConsoleTitle(&Text::new(&[65; 300])), NAME_TOO_LONG);
    for bad in [2u64, 0xffff_8000_0000_0000, u64::MAX - 1] {
        expect!(NyuSetConsoleTitle(bad as *const Text), ACCESS_VIOLATION);
        expect!(NyuOpenConsole(bad as *const Text), ACCESS_VIOLATION);
    }
    // Eine Konsole öffnet auch der Vordere nur in Ordnern, die es gibt.
    let open = |path: &str| {
        let mut units = [0; 64];
        let length = path.encode_utf16().zip(&mut units).map(|(c, to)| *to = c).count();
        NyuOpenConsole(&Text::new(&units[..length]))
    };
    expect!(open(r"C:\gibt es nicht"), OBJECT_NAME_NOT_FOUND);
    expect!(open(r"C:\Windows\System32\cmd.exe"), NOT_A_DIRECTORY);
    let mut count = 0;
    expect!(NyuWaitBreak(&mut count, 0), SUCCESS);
    expect!(NyuWaitBreak(&mut count, 20), SUCCESS);
    assert!(count == 0);
    count = 7;
    expect!(NyuWaitBreak(&mut count, u32::MAX), SUCCESS); // es waren längst nicht so viele
    assert!(count == 0);
    for bad in [2u64, 0xffff_8000_0000_0000, u64::MAX - 1] {
        expect!(NyuWaitBreak(bad as *mut u32, 0), ACCESS_VIOLATION);
    }
    // Aussehen des Sperrbilds: nur, was es gibt, und Bilder nur in der Größe des Bildschirms
    let first = LockLook::FIRST;
    expect!(NyuSetLockLook(&first, null(), 0, 0), SUCCESS);
    let (spot, show) = (|at: usize, to: [u32; 2]| LockLook { spots: core::array::from_fn(|i| if i == at { to } else { [AUTO; 2] }), ..first },
        |show: Show| LockLook { shows: [[Show::default(); MOST_SHOWS], [Show::default(), Show::default(), show], [Show::default(); MOST_SHOWS]], ..first });
    for bad in [LockLook { flags: 256, ..first }, LockLook { size: 3, ..first }, LockLook { bold: 2, ..first }, LockLook { place: [1001, 0], ..first },
        LockLook { sky: [0, 0x100_0000], ..first }, LockLook { reserved: 1, ..first }, LockLook { trails: 1, ..first }, LockLook { trails: u32::MAX, cells: 8, ..first },
        LockLook { pace: [0, 0, 101], ..first }, spot(SPOT_DATE, [AUTO, 5]), spot(SPOT_INPUT, [500, 1001]), spot(SPOT_POWER, [AUTO - 1; 2]),
        show(Show { kind: SHOW_SPARKS + 1, ..Show::default() }), show(Show { kind: SHOW_SNOW, amount: 101, ..Show::default() }),
        show(Show { wind: 101, ..Show::default() }), show(Show { speed: u32::MAX, ..Show::default() })] {
        expect!(NyuSetLockLook(&bad, null(), 0, 0), INVALID_PARAMETER);
    }
    // Alles aufeinander und aus dem Bild: erlaubt, der Kernel stellt es dann selbst hin, siehe `desktop::lock::test`.
    expect!(NyuSetLockLook(&LockLook { spots: [[0, 1000]; SPOTS], ..first }, null(), 0, 0), SUCCESS);
    for cells in [8, KERNEL as u64, u64::MAX - 100, u64::MAX - PAINTED as u64 + 1] {
        expect!(NyuSetLockLook(&LockLook { cells, ..first }, null(), 0, 0), ACCESS_VIOLATION);
    }
    // Jedes Byte ist ein erlaubter Pinselstrich.
    static PAINT: [u8; PAINTED] = {
        let (mut all, mut at) = ([0; PAINTED], 0);
        while at < PAINTED {
            all[at] = (at * 7 % 251) as u8;
            at += 1;
        }
        all
    };
    let all = |kind: u32| [Show { kind, amount: 100, wind: 100, speed: 100 }; MOST_SHOWS];
    for kind in 1..=SHOW_SPARKS {
        expect!(NyuSetLockLook(&LockLook { shows: [all(kind); 3], cells: PAINT.as_ptr() as u64, ..first }, null(), 0, 0), SUCCESS);
        expect!(NyuWaitBreak(&mut count, 30), SUCCESS);
    }
    expect!(NyuSetLockLook(&first, null(), 0, 0), SUCCESS);
    expect!(NyuSetLockLook(KERNEL as *const LockLook, null(), 0, 0), ACCESS_VIOLATION);
    expect!(NyuSetLockLook(&first, KERNEL as *const u32, 1280, 800), ACCESS_VIOLATION);
    expect!(NyuSetLockLook(&first, (&raw const first).cast(), 64, 64), INVALID_PARAMETER);
    for kind in [5, 100, u32::MAX, END_SIGN_OUT | 1 << 8] {
        expect!(NyuEndSession(kind), INVALID_PARAMETER);
    }
    // Andere abmelden darf nur ein Administrator, und ob es sie gibt, erfährt hier keiner.
    for id in [0, 1, 1000, 0xff_ffff] {
        expect!(NyuEndSession(END_OTHER | id << 8), ACCESS_DENIED);
    }
    for (option, value) in [(OPTION_HISTORY, 0), (OPTION_HISTORY, 1), (OPTION_HISTORY_LASTS, 0), (OPTION_HISTORY_LASTS, 300), (OPTION_HISTORY_CLEAR, 0),
        (OPTION_BAR, BAR_ALL & !BAR_FIRST & !BAR_SOLID & !BAR_MOTION & !BAR_HEIGHT & !BAR_UNLOCK & !BAR_PACE | BAR_MOTION_NONE | BAR_UNLOCK_NONE | BAR_PACE_FAST), (OPTION_BAR, bar_height_bits(BAR_LOW)), (OPTION_BAR, bar_height_bits(BAR_HIGH) | BAR_LEFT), (OPTION_BAR, BAR_LEFT | BAR_HIDES), (OPTION_BAR, 0), (OPTION_DOCK, 0), (OPTION_DOCK, DOCK_FIRST), (OPTION_CONSOLE, CONSOLE_OWN | CONSOLE_BLOCK | 20 * CONSOLE_SIZE_ONE),
        (OPTION_SHADE, SHADE_DARK | SHADE_KEEPS_PICTURE), (OPTION_SHADE_TIMES, SHADE_TIMES_FIRST), (OPTION_SHADE_TELL, 0), (OPTION_SHADE_TELL, 1), (OPTION_SHADE, SHADE_DAY | SHADE_AT_ONCE), (OPTION_SHADE, 0), (OPTION_CONSOLE_COLOR, 17 << 24 | 0xffffff), (OPTION_CONSOLE_COLOR, 17 << 24 | 0xececf0), (OPTION_CONSOLE, CONSOLE_FIRST), (OPTION_CARD, 1), (OPTION_CARD, 0), (OPTION_CARET, 0), (OPTION_CARET, 1), (OPTION_SNAP, 0), (OPTION_SNAP, 1), (OPTION_GRAB, 0), (OPTION_GRAB, 1), (OPTION_MOUSE, MOUSE_ALL), (OPTION_MOUSE, 0)] {
        expect!(NyuSetOption(option, value), SUCCESS);
    }
    for (option, value) in [(0, 0), (15, 0), (OPTION_CARET, 2), (OPTION_SNAP, 2), (OPTION_GRAB, 2), (OPTION_MOUSE, MOUSE_ALL + 1), (OPTION_CARD, 2), (OPTION_SHADE_TELL, 2), (OPTION_SHADE, SHADE_ALL + 1), (OPTION_SHADE_TIMES, 0), (OPTION_SHADE_TIMES, u32::MAX), (OPTION_CONSOLE, 0), (OPTION_CONSOLE, CONSOLE_FIRST | CONSOLE_CURSOR), (OPTION_CONSOLE, CONSOLE_FIRST | 1 << 31), (OPTION_CONSOLE_COLOR, 18 << 24), (OPTION_ENERGY, nt::energy::ENERGY_ALL + 1), (OPTION_BUTTON, 5), (u32::MAX, 1), (OPTION_BAR, 0xc), (OPTION_BAR, BAR_ALL + 1), (OPTION_BAR, BAR_HEIGHT), (OPTION_BAR, 11 << 20), (OPTION_BAR, 30 << 20), (OPTION_BAR, BAR_MOTION), (OPTION_BAR, BAR_PANE), (OPTION_BAR, BAR_UNLOCK_NONE + BAR_UNLOCK_ONE), (OPTION_BAR, BAR_UNLOCK), (OPTION_BAR, BAR_PACE), (OPTION_DOCK, DOCK_SIZE), (OPTION_DOCK, DOCK_ZOOM), (OPTION_DOCK, DOCK_ALL + 1), (OPTION_BAR, u32::MAX), (OPTION_HISTORY, 2), (OPTION_HISTORY_LASTS, 86401), (OPTION_HISTORY_CLEAR, 1)] {
        expect!(NyuSetOption(option, value), INVALID_PARAMETER);
    }
    // Mitteilungen: nur für eigene Fenster, nur mit Text, und nichts, was es nicht gibt
    let (hello, none) = ([b'H', b'a', b'l', b'l', b'o'].map(u16::from), Text::new(&[]));
    let (path, dirty) = ([b'C', b':', b'\\', b'x'].map(u16::from), [b'C'.into(), 9u16]);
    let hello = Text::new(&hello);
    for window in [0, 1, 0xffff, u32::MAX] {
        expect!(NyuNotify(NOTIFY_SHOW, window, 0x8001, 1, &hello, &hello), INVALID_HANDLE);
        expect!(NyuNotify(NOTIFY_HIDE | NOTIFY_FORGET, window, 0, 1, null(), null()), SUCCESS);
    }
    expect!(NyuNotify(NOTIFY_SHOW, 1, 0x8001, 1, &hello, &none), INVALID_PARAMETER);
    expect!(NyuNotify(NOTIFY_SHOW, 1, 0x8001, 1, &hello, &Text::new(&[65; 300])), NAME_TOO_LONG);
    for bad in [2u64, 0xffff_8000_0000_0000, u64::MAX - 1] {
        expect!(NyuNotify(NOTIFY_SHOW, 1, 0x8001, 1, bad as *const Text, &hello), ACCESS_VIOLATION);
        expect!(NyuNotify(NOTIFY_SHOW, 1, 0x8001, 1, &hello, bad as *const Text), ACCESS_VIOLATION);
        expect!(NyuNotify(NOTIFY_MUTE, 0, 1, 0, bad as *const Text, null()), ACCESS_VIOLATION);
    }
    for action in [0, 5, 0xff, NOTIFY_SHOW | NOTIFY_FORGET, NOTIFY_HIDE | NOTIFY_NOW, NOTIFY_MUTE | NOTIFY_MODERN, NOTIFY_QUIET | 1 << 31, u32::MAX] {
        expect!(NyuNotify(action, 1, 0, 1, &hello, &hello), INVALID_PARAMETER);
    }
    for text in [&none, &Text::new(&dirty)] {
        expect!(NyuNotify(NOTIFY_MUTE, 0, 60, 0, text, null()), INVALID_PARAMETER);
    }
    expect!(NyuNotify(NOTIFY_MUTE, 0, 60, 0, &Text::new(&[65; 600]), null()), NAME_TOO_LONG);
    for minutes in [60, u32::MAX, u32::MAX - 1, 0] {
        expect!(NyuNotify(NOTIFY_MUTE, 0, minutes, 0, &Text::new(&path), null()), SUCCESS);
    }
    expect!(NyuNotify(NOTIFY_QUIET, 0, 2, 0, null(), null()), INVALID_PARAMETER);
    for on in [1, 1, 0] {
        expect!(NyuNotify(NOTIFY_QUIET, 0, on, 0, null(), null()), SUCCESS);
    }
    // Symbole im Infobereich: nur an eigenen Fenstern, und nur, was es gibt
    let mut place = [7; 4];
    for window in [0, 1, 0xffff, u32::MAX] {
        expect!(NyuTray(TRAY_SET, window, 1, 0x8001, TRAY_MESSAGE | TRAY_TIP, null(), &hello, null_mut()), INVALID_HANDLE);
        expect!(NyuTray(TRAY_DROP, window, 1, 0, 0, null(), null(), null_mut()), NOT_FOUND);
        expect!(NyuTray(TRAY_PLACE, window, 1, 0, 0, null(), null(), place.as_mut_ptr()), NOT_FOUND);
    }
    expect!(NyuTray(TRAY_FOCUS, 0, 0, 0, 0, null(), null(), null_mut()), NOT_FOUND);
    for action in [0, 8, 0xff, u32::MAX] {
        expect!(NyuTray(action, 1, 1, 0, 0, null(), null(), place.as_mut_ptr()), INVALID_PARAMETER);
    }
    for flags in [0x20, 1 << TRAY_VERSION, 2 << TRAY_VERSION, 5 << TRAY_VERSION, 8 << TRAY_VERSION, 1 << 31, u32::MAX] {
        expect!(NyuTray(TRAY_SET, 1, 1, 0, flags, null(), &hello, null_mut()), INVALID_PARAMETER);
    }
    for bad in [2u64, 0xffff_8000_0000_0000, u64::MAX - 1] {
        expect!(NyuTray(TRAY_SET, 1, 1, 0, TRAY_ICON, bad as *const u32, null(), null_mut()), ACCESS_VIOLATION);
        expect!(NyuTray(TRAY_SET, 1, 1, 0, TRAY_TIP, null(), bad as *const Text, null_mut()), ACCESS_VIOLATION);
        // Nobody is asked about the taskbar if the answer has nowhere to go.
        for action in [TRAY_PINNED, TRAY_PIN] {
            expect!(NyuTray(action, 0, 0, 0, 0, null(), null(), bad as *mut i32), ACCESS_VIOLATION);
        }
        expect!(NyuTray(TRAY_NAME, 0, 0, 0, 0, null(), bad as *const Text, null_mut()), ACCESS_VIOLATION);
    }
    assert!(place == [7; 4]);
    // Einfärben: aus oder eine Farbe, sonst nichts
    for tint in [1, 0xff_ffff, 0x200_0000, 0x8000_0000, u32::MAX] {
        expect!(NyuSetTint(tint), INVALID_PARAMETER);
    }
    for tint in [0x100_0000, 0x1ff_ffff, 0x1ff_ffff, 0] {
        expect!(NyuSetTint(tint), SUCCESS);
        expect!(NtUserGetDesktopInfo(&mut about), SUCCESS);
        assert!(about[19] == tint, "{about:?}");
    }
    for (width, height) in [(0, 0), (screen[0], screen[1] + 1), (screen[0] - 1, screen[1]), (u32::MAX, u32::MAX), (screen[1], screen[0])] {
        expect!(NyuSetWallpaper(large.as_ptr().cast(), width, height), INVALID_PARAMETER);
    }
    // Bilder, die mit der Sonne wandern: Es gibt fünf, und die Größe muss trotzdem stimmen.
    for (pair, lower) in [(5, 0), (0x50, 0), (0xff, 0), (0x21, 1), (0x21, screen[1] - 1)] {
        expect!(NyuSetWallpaper(large.as_ptr().cast(), screen[0] | nt::option::WALLPAPER_SCENE, screen[1] - lower | pair << nt::option::WALLPAPER_SCENE_AT), INVALID_PARAMETER);
    }
    for bad in [0, KERNEL, DIRECT, USER_END - 8, 1 << 47, u64::MAX - 20] {
        expect!(NyuSetWallpaper(bad as *const u32, screen[0], screen[1]), ACCESS_VIOLATION);
    }
    // Was nicht hineinpasst oder nicht zu lesen ist, lässt nichts Altes stehen.
    let good = large.as_ptr() as u64;
    for (text, units, more, bytes, error) in [(KERNEL, 100, good, 9, Status::ACCESS_VIOLATION),
        (USER_END - 8, 100, 0, 0, Status::ACCESS_VIOLATION), (good, 9, KERNEL, 100, Status::ACCESS_VIOLATION),
        (good, 9, USER_END - 8, 100, Status::ACCESS_VIOLATION), (good, (4 << 20) + 1, 0, 0, Status::INSUFFICIENT_RESOURCES),
        (0, usize::MAX, 0, 0, Status::INSUFFICIENT_RESOURCES), (good, 9, good, nt::CLIPBOARD_LIMIT + 1, Status::INSUFFICIENT_RESOURCES),
        (good, 9, 0, usize::MAX, Status::INSUFFICIENT_RESOURCES)] {
        expect!(NyuSetClipboard(back.as_ptr(), 8, back.as_ptr().cast(), 16, &mut number), SUCCESS);
        assert!(NyuSetClipboard(text as *const u16, units, more as *const u8, bytes, &mut number) == error);
        expect!(NyuGetClipboard(back.as_mut_ptr(), 8, null_mut(), 0, &mut info), SUCCESS);
        assert!(info[1..] == [0; 2] && info[0] != number);
    }
}

/// Fremde Fenster lassen sich weder einhängen noch lösen, umgestalten oder ausfragen, und keines nimmt eines von uns auf.
unsafe fn embeds(own: u32, foreign: u32) {
    let (room, mut info, mut reply) = ([0, 0, 0, 0, 100, 100], [7; 5], 9);
    let host = window([0, 0, 200, 150], 0).unwrap();
    for bad in [foreign, 1, 0, u32::MAX] {
        expect!(NyuEmbedWindow(bad, host, 5, &room, 1), INVALID_HANDLE);
        expect!(NyuEmbedWindow(bad, 0, nt::window::EMBED_GONE, null(), 0), INVALID_HANDLE);
        assert!(bad == 0 || NyuEmbedWindow(own, bad, 5, &room, 1) == Status::INVALID_HANDLE, "{bad}");
        assert!(NyuQueryEmbedded(bad, &mut info) == Status::INVALID_HANDLE && info == [0; 5], "{bad}");
        assert!(NyuGiveKeys(bad) != Status::SUCCESS, "{bad}");
        let status = NyuAskWindow(&mut reply, bad, 1, null(), 0);
        assert!(status == Status::INVALID_HANDLE && reply == 0, "{bad}: {status:?} {reply}");
    }
    expect!(NyuEmbedWindow(own, own, 5, &room, 1), INVALID_PARAMETER);
    expect!(NyuEmbedWindow(own, 0, 0, null(), 0), INVALID_HANDLE);
    for bad in [0, KERNEL, DIRECT, USER_END - 8, 1 << 47] {
        expect!(NyuEmbedWindow(own, host, 5, bad as *const [i32; 6], 1), ACCESS_VIOLATION);
        expect!(NyuQueryEmbedded(own, bad as *mut [u64; 5]), ACCESS_VIOLATION);
        expect!(NyuAskWindow(bad as *mut u64, own, 1, room.as_ptr().cast(), 8), ACCESS_VIOLATION);
        expect!(NyuAskWindow(&mut reply, own, 1, bad as *const u8, 8), ACCESS_VIOLATION);
    }
    // Unsinnige Flächen schneidet der Kernel zurecht.
    for room in [[i32::MIN; 6], [i32::MAX; 6], [i32::MAX, i32::MIN, i32::MAX, i32::MAX, i32::MIN, i32::MIN], room] {
        expect!(NyuEmbedWindow(own, host, u64::MAX, &room, 1), SUCCESS);
        for place in [[i32::MIN; 4], [i32::MAX; 4], [0, 0, 100, 100]] {
            let status = NtUserSetWindowPos(own, &place, SET_PLACE | SET_SIZE);
            assert!(matches!(status, Status::SUCCESS | Status::INVALID_PARAMETER | Status::INSUFFICIENT_RESOURCES), "{status:?}");
        }
    }
    expect!(NyuQueryEmbedded(own, &mut info), SUCCESS);
    assert!(info[0] == host.into() && info[1] == u64::MAX, "{info:?}");
    // Ein Gast darf Gäste haben, aber nicht im Kreis.
    expect!(NyuEmbedWindow(host, own, 5, &room, 1), INVALID_PARAMETER);
    let third = window([0, 0, 90, 90], 0).unwrap();
    expect!(NyuEmbedWindow(third, own, 5, &room, 1), SUCCESS);
    expect!(NyuEmbedWindow(host, third, 5, &room, 1), INVALID_PARAMETER);
    expect!(NyuEmbedWindow(own, third, 5, &room, 1), INVALID_PARAMETER);
    // Irgendwann ist es zu tief, auch wenn man von innen her baut.
    let row: [u32; 9] = core::array::from_fn(|_| window([0, 0, 90, 90], 0).unwrap());
    let deep = row.windows(2).rev().filter(|pair| NyuEmbedWindow(pair[1], pair[0], 5, &room, 1) == Status::SUCCESS).count();
    assert!(deep == 7, "{deep}");
    expect!(NyuEmbedWindow(row[1], third, 5, &room, 1), NOT_SUPPORTED);
    for window in row {
        expect!(NtUserDestroyWindow(window), SUCCESS);
    }
    expect!(NyuEmbedWindow(own, 0, nt::window::EMBED_FREE, null(), 0), SUCCESS);
    expect!(NyuQueryEmbedded(own, &mut info), SUCCESS);
    assert!(info == [0; 5]);
    // Der Gastgeber geht, ohne vorher zu lösen.
    expect!(NyuEmbedWindow(third, host, 5, &room, 1), SUCCESS);
    expect!(NtUserDestroyWindow(host), SUCCESS);
    expect!(NyuQueryEmbedded(third, &mut info), SUCCESS);
    assert!(info == [0; 5]);
    expect!(NtUserDestroyWindow(third), SUCCESS);
}

/// Daten von Fenster zu Fenster. Ein anderes Programm erreicht keines davon.
unsafe fn letters(foreign: u32) {
    static DATA: [u8; (256 << 10) + 1] = [7; (256 << 10) + 1];
    let (all, most) = (DATA.as_ptr(), 256 << 10);
    let (mut id, mut reply, mut answer, mut info, mut buffer, mut value) = (9, 0, 0, [0; 4], [0u8; 64], 5);
    expect!(NyuFindWindow(&mut id, 0, null(), 0, 0), SUCCESS);
    assert!(id == 0, "Fremdes Fenster gefunden");
    for (bad, name) in [(foreign, "fremdes"), (1, "Konsole"), (0, "keines"), (u32::MAX, "keines")] {
        assert!(NyuSendData(&mut reply, bad, 0, 0, all, 5) == Status::INVALID_HANDLE && reply == 0, "{name}");
    }
    // Dateien nimmt niemand an, die der Benutzer nicht herübergezogen hat.
    let mut over = 7;
    expect!(NyuAcceptFiles(foreign, 1), ACCESS_DENIED);
    expect!(NyuAcceptFiles(u32::MAX, 1), INVALID_HANDLE);
    expect!(NyuQueryDrop(&mut over), ACCESS_DENIED);
    expect!(NyuDropFiles(&mut reply, all, 5, 3), ACCESS_DENIED);
    expect!(NyuDropFiles(&mut reply, all, 5, 4), INVALID_PARAMETER);
    expect!(NyuDropFiles(&mut reply, all, most + 1, 1), INSUFFICIENT_RESOURCES);
    expect!(NyuDropFiles(&mut reply, KERNEL as *const u8, 5, 1), ACCESS_VIOLATION);
    expect!(NyuDropFiles(KERNEL as *mut u64, all, 5, 1), ACCESS_VIOLATION);
    assert!(reply == 0 && over == 7);
    expect!(NtUserSetWindowPos(foreign, &[0; 4], SET_ACTIVE), ACCESS_DENIED);
    let mut owner = [5; 2];
    for bad in [foreign, 1, 0, u32::MAX] {
        assert!(NyuQueryWindowOwner(bad, &mut owner) == Status::INVALID_HANDLE && owner == [0; 2]);
    }
    // Andere Prozesse gibt es für uns nicht, den eigenen nur zum Ansehen.
    let (mut basic, mut process) = ([0u64; 6], 0);
    expect!(NtQueryInformationProcess(CURRENT_PROCESS, PROCESS_BASIC_INFORMATION, basic.as_mut_ptr(), 48, null_mut()), SUCCESS);
    let mine = basic[4] as u32;
    for bad in (0..mine + 200).filter(|&bad| bad != mine).chain([u32::MAX]) {
        assert!(NyuOpenProgram(&mut process, PROCESS_QUERY_LIMITED, bad) == Status::ACCESS_DENIED && process == 0, "{bad}");
    }
    for access in (0..32).map(|bit| 1 << bit).filter(|&access| access != PROCESS_QUERY_LIMITED) {
        expect!(NyuOpenProgram(&mut process, access, mine), ACCESS_DENIED);
    }
    expect!(NyuOpenProgram(KERNEL as *mut u64, PROCESS_QUERY_LIMITED, mine), ACCESS_VIOLATION);
    expect!(NyuOpenProgram(&mut process, PROCESS_QUERY_LIMITED, mine), SUCCESS);
    expect!(NtQueryInformationProcess(process, PROCESS_BASIC_INFORMATION, basic.as_mut_ptr(), 48, null_mut()), SUCCESS);
    assert!(basic[1] == 0 && basic[4] == mine.into());
    expect!(NtTerminateProcess(process, Status(1)), ACCESS_DENIED);
    expect!(NtDuplicateObject(process, 4, CURRENT_PROCESS, &mut reply, 0, 0, 2), ACCESS_DENIED);
    expect!(NtClose(process), SUCCESS);
    reply = 0;
    // Mit `NtOpenProcess` sieht man andere, kommt aber nie an Speicher, Threads oder Handles.
    let no_name = Attributes::unnamed(false);
    for (id, error) in [(0, Status::INVALID_CID), (4, Status::ACCESS_DENIED), (u64::MAX, Status::INVALID_CID), (u64::from(mine) << 32, Status::INVALID_CID)] {
        assert!(NtOpenProcess(&mut process, PROCESS_QUERY_LIMITED, &no_name, &[id, 0]) == error && process == 0, "{id}");
    }
    expect!(NtOpenProcess(&mut process, PROCESS_QUERY_LIMITED, &no_name, &[mine.into(), 1]), INVALID_CID);
    expect!(NtOpenProcess(KERNEL as *mut u64, PROCESS_QUERY_LIMITED, &no_name, &[mine.into(), 0]), ACCESS_VIOLATION);
    expect!(NtOpenProcess(&mut process, PROCESS_QUERY_LIMITED, &no_name, KERNEL as *const [u64; 2]), ACCESS_VIOLATION);
    for id in (5..mine + 200).filter(|&id| id != mine) {
        for access in [PROCESS_CREATE_THREAD, PROCESS_VM_OPERATION, 0x10, 0x20, PROCESS_DUP_HANDLE, 0x4_0000, 0x8_0000, PROCESS_ALL, GENERIC_ALL, GENERIC_WRITE] {
            let status = NtOpenProcess(&mut process, access, &no_name, &[id.into(), 0]);
            assert!(matches!(status, Status::ACCESS_DENIED | Status::INVALID_CID) && process == 0, "{id} {access:x}: {status:?}");
        }
    }
    // Auch über das meiste, was geht, führt kein Weg zurück an mehr.
    expect!(NtOpenProcess(&mut process, PROCESS_QUERY_LIMITED, &no_name, &[mine.into(), 0]), SUCCESS);
    expect!(NtSuspendProcess(process), ACCESS_DENIED);
    expect!(NtResumeProcess(process), ACCESS_DENIED);
    expect!(NtSetInformationProcess(process, system::PROCESS_PRIORITY_CLASS, [0u8, 2].as_ptr(), 2), ACCESS_DENIED);
    expect!(NtDuplicateObject(CURRENT_PROCESS, process, CURRENT_PROCESS, &mut 0, PROCESS_ALL, 0, 0), ACCESS_DENIED);
    expect!(NtClose(process), SUCCESS);
    let class = |bytes: [u8; 2], length| NtSetInformationProcess(CURRENT_PROCESS, system::PROCESS_PRIORITY_CLASS, bytes.as_ptr(), length);
    expect!(class([0, 4], 2), PRIVILEGE_NOT_HELD);
    for (bytes, length, error) in [([0, 0], 2, Status::INVALID_PARAMETER), ([0, 7], 2, Status::INVALID_PARAMETER), ([0, 2], 1, Status::INFO_LENGTH_MISMATCH)] {
        assert!(class(bytes, length) == error);
    }
    expect!(NtSetInformationProcess(CURRENT_PROCESS, system::PROCESS_PRIORITY_CLASS, KERNEL as *const u8, 2), ACCESS_VIOLATION);
    affinity();
    // Jede Auskunft: zu wenig Platz, falscher Platz, und nie schreibt sie zu weit.
    let mut told = [0xa5u8; 0x4000];
    for class in [system::SYSTEM_BASIC, system::SYSTEM_PROCESSOR, system::SYSTEM_PERFORMANCE, system::SYSTEM_TIME_OF_DAY, system::SYSTEM_PROCESSES,
        system::SYSTEM_PROCESSOR_TIMES, system::SYSTEM_DEVICES, system::SYSTEM_SOCKETS, system::SYSTEM_NETWORK_USE, system::SYSTEM_WINDOWS] {
        let mut needed = 0;
        told.fill(0xa5);
        expect!(NtQuerySystemInformation(class, told.as_mut_ptr(), told.len() as u32, &mut needed), SUCCESS);
        assert!(told[needed as usize..].iter().all(|&byte| byte == 0xa5), "{class:x}");
        if needed > 0 {
            expect!(NtQuerySystemInformation(class, told.as_mut_ptr(), 0, &mut needed), INFO_LENGTH_MISMATCH);
            expect!(NtQuerySystemInformation(class, KERNEL as *mut u8, 0x4000, &mut needed), ACCESS_VIOLATION);
        }
    }

    let own = window([0, 0, 200, 150], 0).unwrap();
    for bad in [0, KERNEL, DIRECT, USER_END - 2, 1 << 47] {
        expect!(NyuQueryWindowOwner(own, bad as *mut [u32; 2]), ACCESS_VIOLATION);
    }
    expect!(NyuQueryWindowOwner(own, &mut owner), SUCCESS);
    assert!(owner[0] != 0 && owner[1] == mine);
    embeds(own, foreign);
    for (name, title, after, found) in [(0, null(), 0, own), (6, null(), 0, 0), (0, &raw const *&Text::new(&[]), 0, 0), (0, null(), own, 0),
        (0, null(), foreign, 0), (0, null(), 77_777, 0)] {
        expect!(NyuFindWindow(&mut id, name, title, after, 0), SUCCESS);
        assert!(id == found || after == foreign, "{name} {after}: {id}");
    }
    expect!(NyuTakeData(&mut answer, &mut info, buffer.as_mut_ptr(), 64), OBJECT_NAME_NOT_FOUND);
    for bad in [0, KERNEL, DIRECT, USER_END - 2, 1 << 47] {
        expect!(NyuFindWindow(bad as *mut u32, 0, null(), 0, 0), ACCESS_VIOLATION);
        expect!(NyuSendData(bad as *mut u64, own, 0, 0, all, 5), ACCESS_VIOLATION);
        expect!(NyuSendData(&mut reply, own, 0, 0, bad as *const u8, 5), ACCESS_VIOLATION);
        if bad != 0 {
            expect!(NyuFindWindow(&mut id, 0, bad as *const Text, 0, 0), ACCESS_VIOLATION);
        }
    }
    expect!(NyuSendData(&mut reply, own, 0, 0, all, most + 1), INSUFFICIENT_RESOURCES);
    expect!(NyuSendData(&mut reply, own, 0, 0, all, u32::MAX), INSUFFICIENT_RESOURCES);

    // Hin und zurück. Passt es nicht, bleibt es liegen.
    expect!(NyuSendData(&mut reply, own, 11, 12, all, 60), SUCCESS);
    expect!(NyuTakeData(&mut answer, &mut info, buffer.as_mut_ptr(), 59), BUFFER_TOO_SMALL);
    assert!(info == [own.into(), 11, 12, 60] && buffer == [0; 64] && answer == 0);
    expect!(NyuReadAnswer(reply, &mut value), PENDING);
    expect!(NtWaitForSingleObject(reply, 0, &0), TIMEOUT);
    expect!(NyuTakeData(&mut answer, &mut info, buffer.as_mut_ptr(), 64), SUCCESS);
    assert!(buffer[..60] == [7; 60] && buffer[60..] == [0; 4]);
    expect!(NyuReadAnswer(answer, &mut value), OBJECT_TYPE_MISMATCH);
    expect!(NyuAnswerData(reply, 1), OBJECT_TYPE_MISMATCH);
    expect!(NtWaitForSingleObject(answer, 0, &0), ACCESS_DENIED);
    expect!(NyuAnswerData(answer, 40), SUCCESS);
    expect!(NyuAnswerData(answer, 41), SUCCESS);
    expect!(NtClose(answer), SUCCESS);
    expect!(NyuReadAnswer(reply, KERNEL as *mut u64), ACCESS_VIOLATION);
    expect!(NyuReadAnswer(reply, &mut value), SUCCESS);
    assert!(value == 40);
    expect!(NtClose(reply), SUCCESS);
    // Kann das Programm es nicht annehmen, lautet die Antwort 0. Ebenso, wenn es ohne Antwort schließt.
    for bad in [true, false] {
        expect!(NyuSendData(&mut reply, own, 0, 0, all, 60), SUCCESS);
        if bad {
            expect!(NyuTakeData(&mut answer, &mut info, KERNEL as *mut u8, 64), ACCESS_VIOLATION);
        } else {
            expect!(NyuTakeData(&mut answer, &mut info, buffer.as_mut_ptr(), 64), SUCCESS);
            expect!(NtClose(answer), SUCCESS);
        }
        expect!(NyuReadAnswer(reply, &mut value), SUCCESS);
        assert!(value == 0);
        expect!(NtClose(reply), SUCCESS);
    }

    // Weder viel noch viele. Wartet niemand mehr, ist der Platz wieder frei.
    for (length, wanted) in [(most, 16), (0, 32), (most, 16)] {
        let mut replies = [0; 40];
        let mut count = 0;
        while NyuSendData(&mut replies[count], own, 0, 0, all, length) == Status::SUCCESS {
            count += 1;
        }
        assert!(count == wanted, "{count} mit {length} Bytes");
        replies[..count].iter().for_each(|&reply| { NtClose(reply); });
        expect!(NyuTakeData(&mut answer, &mut info, buffer.as_mut_ptr(), 64), OBJECT_NAME_NOT_FOUND);
    }
    // Mit dem Fenster verschwindet, was noch auf es wartet.
    expect!(NyuSendData(&mut reply, own, 0, 0, all, 5), SUCCESS);
    expect!(NtUserDestroyWindow(own), SUCCESS);
    expect!(NyuReadAnswer(reply, &mut value), SUCCESS);
    expect!(NtClose(reply), SUCCESS);
    let mut message = [0; 6];
    while NtUserGetMessage(&mut message, &0) == Status::SUCCESS {}
}

/// Fenster und Nachrichten. `foreign` ist das Fenster eines anderen Prozesses.
unsafe fn windows(foreign: u32) {
    static PIXELS: [u32; 64 * 64] = [0xff12_3456; 64 * 64];
    let (now, mut message, mut info) = (0i64, [0u64; 6], [0u32; 12]);
    let empty = Text::new(&[]);
    // Fremde Fenster und solche, die es nicht gibt. Nummer 1 ist die Konsole.
    for (id, expected) in [(foreign, Status::ACCESS_DENIED), (1, Status::INVALID_HANDLE), (0, Status::INVALID_HANDLE),
        (u32::MAX, Status::INVALID_HANDLE)] {
        for (i, status) in [
            NtUserDestroyWindow(id),
            NtUserSetWindowPos(id, &[0; 4], SET_PLACE | SET_HIDDEN),
            NtUserSetWindowText(id, &empty),
            NtUserPresent(id, &[0, 0, 8, 8], PIXELS.as_ptr(), 8),
            NtUserSetCursor(id, 1),
            NyuSetWindowIcon(id, PIXELS.as_ptr(), 24),
            NyuSetWindowIcon(id, null(), 0),
            NyuSetWindowOpacity(id, 128, NO_KEY),
            if id == 0 { expected } else { NtUserSetCapture(id) },
        ].into_iter().enumerate() {
            assert!(status == expected, "Fenster {id}, Aufruf {i}: {:x}", status.0);
        }
    }
    expect!(NtUserGetWindowInfo(foreign, &mut info), ACCESS_DENIED);
    expect!(NtUserGetWindowInfo(1, &mut info), INVALID_HANDLE);
    clipboard_refused();
    network();
    pipes();
    background_pipes();
    letters(foreign);
    let mut own = 0;
    for bad in [0, KERNEL, DIRECT, USER_END - 8, 1 << 47] {
        expect!(NtUserCreateWindowEx(&mut own, 0, bad as *const Text, &[0; 4], 0, 0), ACCESS_VIOLATION);
        expect!(NtUserCreateWindowEx(&mut own, 0, &empty, bad as *const [i32; 4], 0, 0), ACCESS_VIOLATION);
        expect!(NtUserCreateWindowEx(bad as *mut u32, 0, &empty, &[0; 4], 0, 0), ACCESS_VIOLATION);
        expect!(NtUserGetDesktopInfo(bad as *mut [u32; INFO_WORDS]), ACCESS_VIOLATION);
        expect!(NtUserSetWindowPos(foreign, bad as *const [i32; 4], SET_PLACE), ACCESS_VIOLATION);
        if bad != 0 {
            expect!(NyuSetWindowIcon(foreign, bad as *const u32, 24), ACCESS_VIOLATION);
        }
    }
    let sizes = [0, 0, 200, 150];
    expect!(NtUserCreateWindowEx(&mut own, foreign, &empty, &sizes, 0, 0), INVALID_HANDLE);
    expect!(NtUserCreateWindowEx(&mut own, 1, &empty, &sizes, 0, 0), INVALID_HANDLE);
    expect!(NtUserCreateWindowEx(&mut own, 0, &Text::new(&[65; 300]), &sizes, 0, 0), NAME_TOO_LONG);
    for bad in [ALL_STYLES + 1, POPUP, ALL_STYLES, BARE] {
        assert!(window(sizes, bad) == Err(Status::INVALID_PARAMETER)); // Ein Menü braucht einen Besitzer.
    }
    let parent = window(sizes, CAPTION).unwrap();
    for pixels in [PIXELS.as_ptr(), null()] {
        expect!(NyuSetWindowIcon(parent, pixels, 24), SUCCESS);
    }
    for side in [0, ICON_MOST + 1, 1 << 16, u32::MAX] {
        expect!(NyuSetWindowIcon(parent, PIXELS.as_ptr(), side), INVALID_PARAMETER);
    }
    // Ziehen darf nur der Benutzer, und hier hält keiner eine Taste.
    for (edges, wanted) in [(0, Status::ACCESS_DENIED), (9, Status::ACCESS_DENIED), (3, Status::INVALID_PARAMETER),
        (12, Status::INVALID_PARAMETER), (16, Status::INVALID_PARAMETER)] {
        assert!(NyuDragWindow(parent, edges) == wanted);
    }
    expect!(NyuDragWindow(1, 0), INVALID_HANDLE);
    // Schreibtisch ist nur, wen der Kernel dafür gestartet hat, und am Zeiger hängt nur etwas, während der Benutzer zieht.
    for action in [BACKDROP_BE, BACKDROP_LIGHT, BACKDROP_MENU] {
        assert!(NyuBackdrop(parent, action, &sizes, &mut 0) == Status::ACCESS_DENIED);
    }
    for size in [[1, 1, 0, 0], [480, 480, 0, 0], [24, 24, i32::MIN, i32::MAX]] {
        expect!(NyuSetCarried(parent, PIXELS.as_ptr(), &size), ACCESS_DENIED);
    }
    for size in [[0, 1, 0, 0], [-1, -1, 0, 0], [i32::MAX, i32::MAX, 0, 0], [1 << 16, 1 << 16, 0, 0]] {
        expect!(NyuSetCarried(parent, PIXELS.as_ptr(), &size), INVALID_PARAMETER);
    }
    expect!(NyuSetCarried(parent, null(), null()), ACCESS_DENIED);
    // Der Schreibstrich
    for line in [[0; 4], [5, 5, 7, 25], [-0x4000, -0x4000, 0x4000, 0x4000]] {
        expect!(NyuCaret(parent, &line), SUCCESS);
    }
    for line in [[7, 5, 5, 25], [5, 25, 7, 5], [i32::MIN, 0, i32::MAX, 0], [0, 0, 0, 0x4001]] {
        expect!(NyuCaret(parent, &line), INVALID_PARAMETER);
    }
    expect!(NyuCaret(parent, KERNEL as *const [i32; 4]), ACCESS_VIOLATION);
    expect!(NyuCaret(1, &[0; 4]), INVALID_HANDLE);
    expect!(NyuCaret(parent, null()), SUCCESS);
    expect!(NtUserSetWindowPos(parent, &sizes, SET_BARE | SET_FRAMED), INVALID_PARAMETER);
    // Ganz ohne Rahmen geht nur, wer den eigenen schon ablegt.
    expect!(NtUserSetWindowPos(parent, &sizes, SET_PLAIN), INVALID_PARAMETER);
    expect!(NtUserSetWindowPos(parent, &sizes, SET_FRAMED | SET_PLAIN), INVALID_PARAMETER);
    expect!(NtUserSetWindowPos(parent, &sizes, SET_BARE), SUCCESS);
    expect!(NtUserSetWindowPos(parent, &sizes, SET_FRAMED), SUCCESS);
    for (alpha, key, wanted) in [(256, NO_KEY, Status::INVALID_PARAMETER), (u32::MAX, 0, Status::INVALID_PARAMETER),
        (9, 0x100_0000, Status::INVALID_PARAMETER), (0, 0, Status::SUCCESS), (255, NO_KEY, Status::SUCCESS)] {
        assert!(NyuSetWindowOpacity(parent, alpha, key) == wanted);
    }
    // Unsinnige Maße werden begrenzt, Übergroßes abgelehnt.
    for frame in [[i32::MIN + 1, i32::MAX, 5, 5], [0, 0, -5, i32::MIN + 1], [i32::MAX, i32::MAX, 0, 9], [-9, -9, 1, 1]] {
        for style in [0, ALL_STYLES & !POPUP, CAPTION | VISIBLE, MAXIMIZED, POPUP, ALL_STYLES & !(CAPTION | BARE | VISIBLE)] {
            let mut window = 0;
            expect!(NtUserCreateWindowEx(&mut window, parent, &empty, &frame, style, 0), SUCCESS);
            for flags in [SET_PLACE | SET_SIZE, SET_MAXIMIZED, SET_MINIMIZED, SET_RESTORED, !(SET_BARE | SET_FRAMED | SET_PLAIN)] {
                expect!(NtUserSetWindowPos(window, &frame, flags), SUCCESS);
            }
            expect!(NtUserDestroyWindow(window), SUCCESS);
            expect!(NtUserDestroyWindow(window), INVALID_HANDLE);
        }
    }
    expect!(NtUserDestroyWindow(parent), SUCCESS);
    assert!(window([0, 0, i32::MAX, i32::MAX], 0) == Err(Status::INSUFFICIENT_RESOURCES));

    // Bildteile: Der Kernel liest nie, was dem Programm nicht gehört.
    let mine = window([100, 100, 66, 64 + TITLE_BAR + 1], CAPTION | VISIBLE | CLOSABLE).unwrap();
    expect!(NtUserGetWindowInfo(mine, &mut info), SUCCESS);
    assert!(info[..9] == [100, 100, 166, 199, 101, 134, 165, 198, CAPTION | VISIBLE | CLOSABLE]);
    for bad in [0, KERNEL, DIRECT, USER_END - 8, 1 << 47] {
        expect!(NtUserGetWindowInfo(mine, bad as *mut [u32; 12]), ACCESS_VIOLATION);
    }
    expect!(NtUserSetWindowPos(mine, &[0; 4], SET_ACTIVE), SUCCESS);
    clipboard();
    let all = PIXELS.as_ptr();
    expect!(NtUserPresent(mine, &[0, 0, 64, 64], all, 64), SUCCESS);
    expect!(NtUserPresent(mine, &[-10, -10, 54, 54], all, 64), SUCCESS);
    expect!(NtUserPresent(mine, &[5, 5, 5, 5], KERNEL as *const u32, 64), SUCCESS);
    expect!(NtUserPresent(mine, &[i32::MIN, i32::MIN, i32::MAX, i32::MAX], all, u32::MAX), ACCESS_VIOLATION);
    for bad in [0, KERNEL, DIRECT, USER_END - 8, 1 << 47, u64::MAX - 20] {
        expect!(NtUserPresent(mine, &[0, 0, 64, 64], bad as *const u32, 64), ACCESS_VIOLATION);
    }

    // Nachrichten kommen in der Reihenfolge an, keine geht verloren.
    let next = |target: *mut [u64; 6]| NtUserGetMessage(target, &now);
    while next(&mut message) == Status::SUCCESS {}
    let own_thread = thread_block(TEB_THREAD_ID) as u32;
    for i in 0..5 {
        expect!(NtUserPostThreadMessage(own_thread, 0x401 | i << 32, i, !i), SUCCESS);
    }
    expect!(next(KERNEL as *mut [u64; 6]), ACCESS_VIOLATION);
    for i in 0..5 {
        expect!(next(&mut message), SUCCESS);
        assert!(message[..4] == [0, 0x401 | i << 32, i, !i]);
    }
    expect!(next(&mut message), TIMEOUT);
    expect!(NtUserPostThreadMessage(0, 0, 0, 0), INVALID_CID);
    expect!(NtUserPostThreadMessage(4, 0, 0, 0), INVALID_CID);
    let mut count = 0;
    let full = loop {
        match NtUserPostThreadMessage(own_thread, 0x200, 0, 0) {
            Status::SUCCESS => count += 1,
            error => break error,
        }
    };
    assert!(full == Status::INSUFFICIENT_RESOURCES && count == 10_000);
    while next(&mut message) == Status::SUCCESS {}
    // Was für ein zerstörtes Fenster noch da war, kommt nicht mehr.
    let brief = window([0, 0, 200, 100], CAPTION | VISIBLE).unwrap();
    expect!(NtUserSetWindowPos(brief, &[50, 50, 300, 200], SET_PLACE | SET_SIZE), SUCCESS);
    expect!(NtUserDestroyWindow(brief), SUCCESS);
    while next(&mut message) == Status::SUCCESS {
        assert!(message[0] == mine.into());
    }
    expect!(NtUserDestroyWindow(mine), SUCCESS);
    expect!(next(&mut message), TIMEOUT);

    // Weder viele noch große Fenster bekommt ein Programm unbegrenzt. Aufräumen muss der Kernel.
    let mut big = 0;
    while window([0, 0, 1000, 1000], VISIBLE).is_ok() {
        big += 1;
    }
    assert!((4..50).contains(&big), "{big} große Fenster");
    let mut small = 0;
    while window([0, 0, 0, 0], 0).is_ok() {
        small += 1;
    }
    assert!(big + small == 512, "{big} große und {small} kleine Fenster");
}

/// Dateien öffnen und lesen, mit richtigen und falschen Angaben.
/// Meldungen aus Ordnern: Rechte, Grenzen, falsche Zeiger. Wer einen Ordner nicht lesen darf, erfährt nichts daraus.
unsafe fn watching() {
    const ALL: u32 = GENERIC_ALL;
    const FOLDER: u32 = FILE_DIRECTORY_FILE | FILE_SYNCHRONOUS_NONALERT;
    const GONE: u32 = FILE_SYNCHRONOUS_NONALERT | FILE_DELETE_ON_CLOSE;
    let own = create(r"\??\C:\Benutzer\Nutzer\Beobachtet", ALL, FILE_CREATE, FOLDER | FILE_DELETE_ON_CLOSE).unwrap();
    let secret = create(r"\??\C:\Benutzer\Nutzer\Beobachtet\geheim", ALL, FILE_CREATE, FOLDER | FILE_DELETE_ON_CLOSE).unwrap();
    let (mut watch, mut buffer, mut used) = (0, [0u8; 4096], 7u32);
    let blind = create(r"\??\C:\Benutzer\Nutzer\Beobachtet", SYNCHRONIZE | FILE_READ_ATTRIBUTES, FILE_OPEN, FOLDER).unwrap();
    expect!(NyuWatchDirectory(&mut watch, blind, 3, WATCH_NAMES), ACCESS_DENIED);
    for (filter, flags) in [(0, 2), (0x1000, 2), (3, 4), (3, u32::MAX)] {
        expect!(NyuWatchDirectory(&mut watch, own, filter, flags), INVALID_PARAMETER);
    }
    let file = create(r"\??\C:\Benutzer\Nutzer\Beobachtet\a", ALL, FILE_CREATE, GONE).unwrap();
    expect!(NyuWatchDirectory(&mut watch, file, 3, 2), INVALID_PARAMETER);
    expect!(NyuWatchDirectory(KERNEL as *mut u64, own, 3, 2), ACCESS_VIOLATION);
    assert!(watch == 0);
    expect!(NyuWatchDirectory(&mut watch, own, 0xfff, WATCH_NAMES | WATCH_TREE), SUCCESS);
    expect!(NyuReadWatch(own, buffer.as_mut_ptr(), 4096, &mut used), OBJECT_TYPE_MISMATCH);
    expect!(NyuReadWatch(watch, buffer.as_mut_ptr(), 4096, &mut used), PENDING);
    assert!(used == 0);

    // Wie oben sichtbar: nur, solange der Ordner lesbar ist.
    let inside = r"\??\C:\Benutzer\Nutzer\Beobachtet\geheim\b";
    NtClose(create(inside, ALL, FILE_CREATE, GONE).unwrap());
    expect!(NyuReadWatch(watch, buffer.as_mut_ptr(), 4096, &mut used), SUCCESS);
    assert!(used == 2 * (12 + 16) && buffer[4] == 1 && buffer[28 + 4] == 2, "{used}");
    expect!(NtSetSecurityObject(secret, 4, rights_for_all(FILE_ADD_FILE).as_ptr().cast()), SUCCESS);
    expect!(NyuReadWatch(watch, buffer.as_mut_ptr(), 4096, &mut used), SUCCESS);
    NtClose(create(inside, ALL, FILE_CREATE, GONE).unwrap());
    expect!(NyuReadWatch(watch, buffer.as_mut_ptr(), 4096, &mut used), PENDING);

    // Falsche Puffer. Ist schon die Anzahl nicht schreibbar, bleibt die Meldung erhalten.
    let b = create(r"\??\C:\Benutzer\Nutzer\Beobachtet\b", ALL, FILE_CREATE, GONE).unwrap();
    expect!(NyuReadWatch(watch, buffer.as_mut_ptr(), 4096, KERNEL as *mut u32), ACCESS_VIOLATION);
    expect!(NtWaitForSingleObject(watch, 0, &0), SUCCESS);
    expect!(NyuReadWatch(watch, KERNEL as *mut u8, 4096, &mut used), ACCESS_VIOLATION);
    expect!(NtWaitForSingleObject(watch, 0, &0), TIMEOUT);
    // Ein Handle ohne Leserecht darf nur warten.
    let mut weak = 0;
    expect!(NtDuplicateObject(CURRENT_PROCESS, watch, CURRENT_PROCESS, &mut weak, SYNCHRONIZE, 0, 0), SUCCESS);
    expect!(NyuReadWatch(weak, buffer.as_mut_ptr(), 4096, &mut used), ACCESS_DENIED);

    let mut many = [0; 200];
    let count = many.iter_mut().map(|other| NyuWatchDirectory(other, own, 3, 0)).take_while(|&status| status == Status::SUCCESS).count();
    assert!(count == 127, "{count}");
    many[..count].iter().for_each(|&other| { NtClose(other); });
    expect!(NyuWatchDirectory(&mut many[0], own, 3, 0), SUCCESS);
    for handle in [many[0], weak, watch, b, file, blind, secret, own] {
        expect!(NtClose(handle), SUCCESS);
    }
}

unsafe fn files() {
    use Status as S;
    const READ: u32 = GENERIC_READ | SYNCHRONIZE;
    const SYNC: u32 = FILE_SYNCHRONOUS_NONALERT;
    let long = r"\??\C:\Test\Ein sehr langer Dateiname mit ÄÖÜß, der mehrere Einträge braucht.txt";
    for (path, access, disposition, options, expected) in [
        (r"\??\C:\Test\muster.bin", READ, FILE_OPEN, SYNC, S::SUCCESS),
        (r"\??\c:\TEST\Muster.BIN", READ, FILE_OPEN_IF, SYNC, S::SUCCESS),
        (long, READ, FILE_OPEN, SYNC, S::SUCCESS),
        (r"\??\C:\Test\ein sehr LANGER dateiname mit äöüß, DER mehrere einträge braucht.txt",
            READ, FILE_OPEN, SYNC, S::SUCCESS),
        (r"\??\C:\Test\viele\datei299.txt", READ, FILE_OPEN, SYNC, S::SUCCESS),
        (r"\??\C:\", READ, FILE_OPEN, SYNC | FILE_DIRECTORY_FILE, S::SUCCESS),
        (r"\??\C:\Test\", READ, FILE_OPEN, 0, S::SUCCESS),
        (r"\??\C:\Test\muster.bin\", READ, FILE_OPEN, SYNC, S::NOT_A_DIRECTORY),
        (r"\??\C:\Test\muster.bin", READ, FILE_OPEN, FILE_DIRECTORY_FILE, S::NOT_A_DIRECTORY),
        (r"\??\C:\Test", READ, FILE_OPEN, FILE_NON_DIRECTORY_FILE, S::FILE_IS_A_DIRECTORY),
        (r"\??\C:\Test\muster.bin\x", READ, FILE_OPEN, SYNC, S::OBJECT_PATH_NOT_FOUND),
        (r"\??\C:\fehlt\x", READ, FILE_OPEN, SYNC, S::OBJECT_PATH_NOT_FOUND),
        (r"\??\C:\Test\fehlt", READ, FILE_OPEN, SYNC, S::OBJECT_NAME_NOT_FOUND),
        (r"\??\C:\Test\fehlt", READ, FILE_OPEN_IF, SYNC, S::ACCESS_DENIED),
        (r"\??\C:\Test\muster.bin", READ, FILE_CREATE, SYNC, S::OBJECT_NAME_COLLISION),
        (r"\??\C:\Test\fehlt", READ, FILE_CREATE, SYNC, S::ACCESS_DENIED),
        (r"\??\C:\Test\muster.bin", GENERIC_EXECUTE, FILE_OPEN, SYNC, S::SUCCESS),
        (r"\??\C:\Test\muster.bin", READ, FILE_OVERWRITE_IF, SYNC, S::ACCESS_DENIED),
        (r"\??\C:\Test\..\Willkommen.txt", READ, FILE_OPEN, SYNC, S::OBJECT_NAME_INVALID),
        (r"\??\C:\Test\\muster.bin", READ, FILE_OPEN, SYNC, S::OBJECT_NAME_INVALID),
        (r"\??\C:\Test\muster.*", READ, FILE_OPEN, SYNC, S::OBJECT_NAME_INVALID),
        (r"\??\C:\Test\muster.bin:x", READ, FILE_OPEN, SYNC, S::OBJECT_NAME_INVALID),
        (r"\??\C:", READ, FILE_OPEN, SYNC, S::OBJECT_NAME_INVALID),
        (r"\??\Q:\x", READ, FILE_OPEN, SYNC, S::OBJECT_PATH_NOT_FOUND),
        (r"C:\Test\muster.bin", READ, FILE_OPEN, SYNC, S::OBJECT_PATH_SYNTAX_BAD),
        (r"\??\", READ, FILE_OPEN, SYNC, S::OBJECT_PATH_SYNTAX_BAD),
        ("", READ, FILE_OPEN, SYNC, S::OBJECT_PATH_SYNTAX_BAD),
        (r"\??\C:\Test\muster.bin", FILE_READ_DATA, FILE_OPEN, SYNC, S::INVALID_PARAMETER),
        (r"\??\C:\Test\muster.bin", FILE_WRITE_DATA, FILE_OPEN, 0, S::ACCESS_DENIED),
        (r"\??\C:\Test\muster.bin", GENERIC_WRITE, FILE_OPEN, 0, S::ACCESS_DENIED),
        (r"\??\C:\Test\muster.bin", GENERIC_ALL, FILE_OPEN, 0, S::ACCESS_DENIED),
    ] {
        let result = create(path, access, disposition, options);
        let status = result.map_or_else(|error| error, |_| S::SUCCESS);
        assert!(status == expected, "{path}: {:x} statt {:x}", status.0, expected.0);
        if let Ok(file) = result {
            expect!(NtClose(file), SUCCESS);
        }
    }

    let path = r"\??\C:\Test\muster.bin";
    let file = create(path, READ, FILE_OPEN, SYNC).unwrap();
    let (mut result, mut data, mut info) = ([0; 2], [0u8; 64], [0; 3]);
    let into = data.as_mut_ptr();
    let mut read = |file, to: *mut u8, length, offset: i64| {
        NtReadFile(file, 0, 0, 0, &mut result, to, length, &offset, 0)
    };
    // Der Kernel darf nie an verbotene Stellen schreiben, auch nicht mit Dateiinhalt.
    for to in [KERNEL, DIRECT, USER_END - 8, 1 << 47, 8, u64::MAX - 8, main as fn() as usize as u64] {
        for length in [64, 100_000] {
            expect!(read(file, to as *mut u8, length, 0), ACCESS_VIOLATION);
        }
    }
    expect!(read(file, into, 64, -1), INVALID_PARAMETER);
    expect!(read(file, into, 64, i64::MIN), INVALID_PARAMETER);
    expect!(read(file, into, 64, i64::MAX), END_OF_FILE);
    expect!(read(file, into, 64, PATTERN_SIZE as i64), END_OF_FILE);
    expect!(read(file, into, 0, 0), SUCCESS);
    expect!(read(output(), into, 64, 0), ACCESS_DENIED);
    expect!(read(file, into, 64, PATTERN_SIZE as i64 - 5), SUCCESS);
    assert!(result == [0, 5], "Dateiende: {result:?}");
    // Die Lesestelle steht jetzt am Ende.
    expect!(NtQueryInformationFile(file, &mut result, info.as_mut_ptr(), 8, 14), SUCCESS);
    assert!(info[0] == PATTERN_SIZE);
    expect!(NtReadFile(file, 0, 0, 0, &mut result, into, 64, null(), 0), END_OF_FILE);
    expect!(NtSetInformationFile(file, &mut result, &u64::MAX, 8, 14), INVALID_PARAMETER);
    expect!(NtSetInformationFile(file, &mut result, &4, 8, 14), SUCCESS);
    expect!(NtReadFile(file, 0, 0, 0, &mut result, into, 4, null(), 0), SUCCESS);
    assert!(data[..4] == word(1).to_le_bytes());
    expect!(NtQueryInformationFile(file, &mut result, info.as_mut_ptr(), 24, 5), SUCCESS);
    assert!(info[1] == PATTERN_SIZE && info[0] >= info[1] && info[2] == 1);
    expect!(NtQueryInformationFile(file, &mut result, info.as_mut_ptr(), 23, 5), INFO_LENGTH_MISMATCH);
    expect!(NtWriteFile(file, 0, 0, 0, &mut result, into, 4, 0, 0), ACCESS_DENIED);

    // Ohne Leserecht gibt es keinen Inhalt, ohne eigene Lesestelle nur mit Angabe.
    let blind = create(path, SYNCHRONIZE, FILE_OPEN, SYNC).unwrap();
    expect!(NtReadFile(blind, 0, 0, 0, &mut result, into, 4, null(), 0), ACCESS_DENIED);
    let free = create(path, READ, FILE_OPEN, 0).unwrap();
    expect!(NtReadFile(free, 0, 0, 0, &mut result, into, 4, null(), 0), INVALID_PARAMETER);
    let folder = create(r"\??\C:\Test", READ, FILE_OPEN, SYNC).unwrap();
    expect!(NtReadFile(folder, 0, 0, 0, &mut result, into, 4, null(), 0), INVALID_DEVICE_REQUEST);

    // Kaputte Beschreibungen
    let (wide, length) = wide(path);
    let (name, mut file) = (Text::new(&wide[..length]), 0);
    let mut attributes = Attributes::new(&name);
    let mut open = |attributes: *const Attributes| {
        NtOpenFile(&mut file, READ, attributes, &mut [0; 2], 0, SYNC)
    };
    for bad in [0, KERNEL, DIRECT, USER_END - 8] {
        expect!(open(bad as *const Attributes), ACCESS_VIOLATION);
        let name = core::slice::from_raw_parts(bad.max(8) as *const u16, 100);
        expect!(open(&Attributes::new(&Text::new(name))), ACCESS_VIOLATION);
        expect!(open(&Attributes::new(bad as *const Text)), ACCESS_VIOLATION);
    }
    expect!(open(&Attributes::new(&Text::new(&[65; 2000]))), NAME_TOO_LONG);
    attributes.flags = OBJ_INHERIT;
    expect!(open(&attributes), SUCCESS);
    attributes.flags = 0x100;
    expect!(open(&attributes), NOT_SUPPORTED);
}

const HOME: &str = r"\??\C:\Benutzer\Nutzer\";
/// Rechte im Format von NT: Besitzer ist der erste Benutzer, alle dürfen `mask`.
static MAPPING: [u32; 4] = [0x12_0089, 0x12_0116, 0x12_00a0, FILE_ALL];
fn rights_for_all(mask: u32) -> [u32; 19] {
    let mut words = [0u32; 19];
    // Fassung 1, mit Liste und in einem Stück; Besitzer, Gruppe, keine Überwachung, Liste
    words[..5].copy_from_slice(&[0x8004_0001, 20, 20, 0, 48]);
    // S-1-5-21-0-0-0-1000
    words[5..12].copy_from_slice(&[0x0501, 0x0500_0000, 21, 0, 0, 0, 1000]);
    // Fassung 2, 28 Bytes, ein Eintrag: erlauben, 20 Bytes, S-1-1-0
    words[12..18].copy_from_slice(&[28 << 16 | 2, 1, 20 << 16, mask, 0x0101, 0x0100_0000]);
    words
}
unsafe fn rename(file: u64, target: &str, replace: bool) -> Status {
    let ((name, length), mut data) = (wide(target), [0u64; 40]);
    data[0] = replace.into();
    data[2] = 2 * length as u64;
    let to = data.as_mut_ptr().cast::<u8>().add(20);
    core::ptr::copy_nonoverlapping(name.as_ptr().cast(), to, 2 * length);
    NtSetInformationFile(file, &mut [0; 2], data.as_ptr(), 24 + 2 * length as u32, FILE_RENAME_INFORMATION)
}

unsafe fn size_of_file(file: u64) -> u64 {
    let mut info = [0u64; 3];
    expect!(NtQueryInformationFile(file, &mut [0; 2], info.as_mut_ptr(), 24, FILE_STANDARD_INFORMATION), SUCCESS);
    info[1]
}

/// Schreiben und Rechte: Was erlaubt ist, muss gehen, alles andere nicht.
unsafe fn writing() {
    use Status as S;
    const ALL: u32 = GENERIC_ALL;
    const SYNC: u32 = FILE_SYNCHRONOUS_NONALERT;
    let mut result = [0; 2];
    let own = r"\??\C:\Benutzer\Nutzer\angriff.bin";
    let error = |path: &str, access, disposition, options| create(path, access, disposition, options)
        .map_or_else(|error| error, |file| NtClose(file));

    // Fremdes: System, Programme und alles, was dem System gehört
    for path in [r"\??\C:\neu", r"\??\C:\Windows\neu", r"\??\C:\Windows\System32\version.dll", r"\??\C:\Programme\neu.exe",
        r"\??\C:\Benutzer\neu", r"\??\C:\Benutzer\Nutzer\..\neu", r"\??\C:\Test\viele\neu"] {
        for options in [SYNC, SYNC | FILE_DIRECTORY_FILE] {
            let status = error(path, ALL, FILE_CREATE, options);
            assert!(matches!(status, S::ACCESS_DENIED | S::OBJECT_NAME_INVALID), "{path}: {:x}", status.0);
        }
    }
    for path in [r"\??\C:\Windows\System32\ntdll.dll", r"\??\C:\Windows\SYSTEM32\NTDLL~1.DLL", r"\??\C:\Programme",
        r"\??\C:\Benutzer", r"\??\C:\", r"\??\C:\Programme\hallo.exe"] {
        for access in [FILE_WRITE_DATA, FILE_APPEND_DATA, DELETE, WRITE_DAC, WRITE_OWNER, FILE_WRITE_ATTRIBUTES,
            FILE_DELETE_CHILD, GENERIC_WRITE, ALL] {
            let status = error(path, access, FILE_OPEN, 0);
            assert!(matches!(status, S::ACCESS_DENIED | S::OBJECT_NAME_NOT_FOUND), "{path} {access:x}: {:x}", status.0);
        }
        assert!(error(path, FILE_READ_DATA, FILE_OPEN, FILE_DELETE_ON_CLOSE) != S::SUCCESS, "{path}");
    }
    // Wer alles verlangt, was er darf, bekommt auch hier kein Schreibrecht.
    let most = create(r"\??\C:\Windows\System32\ntdll.dll", MAXIMUM_ALLOWED, FILE_OPEN, SYNC).unwrap();
    expect!(NtWriteFile(most, 0, 0, 0, &mut result, own.as_ptr(), 4, 0, 0), ACCESS_DENIED);
    expect!(NtSetInformationFile(most, &mut result, &1, 8, FILE_END_OF_FILE_INFORMATION), ACCESS_DENIED);
    expect!(NtSetInformationFile(most, &mut result, &1, 1, FILE_DISPOSITION_INFORMATION), ACCESS_DENIED);
    expect!(NtSetInformationFile(most, &mut result, &[0; 5] as *const _ as *const u64, 40, FILE_BASIC_INFORMATION), ACCESS_DENIED);
    expect!(NtSetSecurityObject(most, 4, rights_for_all(FILE_ALL).as_ptr().cast()), ACCESS_DENIED);
    expect!(rename(most, r"\??\C:\Benutzer\Nutzer\ntdll.dll", true), ACCESS_DENIED);
    expect!(NtClose(most), SUCCESS);
    for path in [r"\??\C:\Windows\Konten.txt", r"\??\C:\Windows\KONTEN.neu", r"\??\C:\Windows\Konten.1000", r"\??\C:\Windows\konten.BILD", r"\??\C:\Windows\Uhr.txt", r"\??\C:\Windows\Firewall.txt", r"\??\C:\Windows\firewall.NEU", r"\??\C:\Windows\Firewall-Regeln.txt", r"\??\C:\Windows\firewall-regeln.NEU", r"\??\C:\Windows\Netze.txt", r"\??\C:\Windows\NETZE.neu", r"\??\C:\Windows\Netzverlauf.1000", r"\??\C:\Windows\NETZVERLAUF.neu", r"\??\C:\Windows\Rechte.1", r"\??\C:\Windows\Rechte.2", r"\??\C:\WINDOWS\rechte.1"] {
        for access in [FILE_READ_DATA, ALL, FILE_READ_ATTRIBUTES] {
            assert!(error(path, access, FILE_OPEN_IF, 0) == S::ACCESS_DENIED, "{path}");
        }
    }

    // Eigenes: schreiben, aus verbotenem Speicher, weit hinter dem Ende
    let file = create(own, ALL, FILE_CREATE, SYNC).unwrap();
    let secret = [0x5au8; 5000];
    expect!(NtWriteFile(file, 0, 0, 0, &mut result, secret.as_ptr(), 5000, 0, 0), SUCCESS);
    assert!(result == [0, 5000]);
    for from in [KERNEL, DIRECT, USER_END - 8, 1 << 47, 8, u64::MAX - 8] {
        expect!(NtWriteFile(file, 0, 0, 0, &mut result, from as *const u8, 64, 0, 0), ACCESS_VIOLATION);
        expect!(NtSetSecurityObject(file, 4, from as *const u8), ACCESS_VIOLATION);
        expect!(NtSetInformationFile(file, &mut result, from as *const u64, 40, FILE_BASIC_INFORMATION), ACCESS_VIOLATION);
    }
    for (offset, wanted) in [(i64::MAX, S::FILE_TOO_LARGE), (u32::MAX.into(), S::FILE_TOO_LARGE), (-3, S::INVALID_PARAMETER),
        (i64::MIN, S::INVALID_PARAMETER)] {
        let status = NtWriteFile(file, 0, 0, 0, &mut result, secret.as_ptr(), 10, &raw const offset as u64, 0);
        assert!(status == wanted, "{offset}: {:x}", status.0);
    }
    let huge = u64::from(u32::MAX);
    assert!(NtSetInformationFile(file, &mut result, &huge, 8, FILE_END_OF_FILE_INFORMATION) == S::DISK_FULL);
    let mut info = [0u64; 3];
    expect!(NtQueryInformationFile(file, &mut result, info.as_mut_ptr(), 24, FILE_STANDARD_INFORMATION), SUCCESS);
    assert!(info[1] == 5000, "Größe {}", info[1]);
    // Nach dem Verkleinern ist der alte Inhalt weg, auch wenn die Datei wieder wächst.
    let mut buffer = [1u8; 5000];
    let mut zero_from = |file, start: usize| {
        expect!(NtReadFile(file, 0, 0, 0, &mut [0; 2], buffer.as_mut_ptr(), 5000, &0, 0), SUCCESS);
        assert!(buffer[start..].iter().all(|&byte| byte == 0), "Alter Inhalt sichtbar");
    };
    for size in [10u64, 5000] {
        expect!(NtSetInformationFile(file, &mut result, &size, 8, FILE_END_OF_FILE_INFORMATION), SUCCESS);
    }
    zero_from(file, 10);
    expect!(NtSetInformationFile(file, &mut result, &1, 1, FILE_DISPOSITION_INFORMATION), SUCCESS);
    expect!(NtClose(file), SUCCESS);
    assert!(error(own, FILE_READ_DATA, FILE_OPEN, 0) == S::OBJECT_NAME_NOT_FOUND);
    // Eine neue Datei bekommt vermutlich denselben Platz.
    let file = create(own, ALL, FILE_CREATE, SYNC).unwrap();
    expect!(NtSetInformationFile(file, &mut result, &5000, 8, FILE_END_OF_FILE_INFORMATION), SUCCESS);
    zero_from(file, 0);

    // Rechte lesen und ändern, auch kaputte
    let (mut raw, mut needed) = ([0u8; 512], 0);
    expect!(NtQuerySecurityObject(file, 7, raw.as_mut_ptr(), 10, &mut needed), BUFFER_TOO_SMALL);
    expect!(NtQuerySecurityObject(file, 7, KERNEL as *mut u8, 512, &mut needed), ACCESS_VIOLATION);
    expect!(NtQuerySecurityObject(file, 7, raw.as_mut_ptr(), 512, &mut needed), SUCCESS);
    expect!(NtSetSecurityObject(file, 7, raw.as_ptr()), SUCCESS);
    let mut state = 88_172_645_463_325_252u64;
    for _ in 0..3000 {
        let mut bad = raw;
        for _ in 0..3 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            bad[state as usize % needed as usize] = (state >> 32) as u8;
        }
        NtSetSecurityObject(file, 7, bad.as_ptr());
    }
    expect!(NtSetSecurityObject(file, 4, rights_for_all(FILE_READ_EXECUTE).as_ptr().cast()), SUCCESS);
    // Das offene Handle behält seine Rechte, neue bekommen weniger.
    expect!(NtWriteFile(file, 0, 0, 0, &mut result, secret.as_ptr(), 10, 0, 0), SUCCESS);
    assert!(error(own, FILE_WRITE_DATA, FILE_OPEN, 0) == S::ACCESS_DENIED);
    expect!(NtSetSecurityObject(file, 4, rights_for_all(FILE_ALL).as_ptr().cast()), SUCCESS);

    // Wer nur anhängen darf, überschreibt nichts, egal welche Stelle er nennt.
    let append = create(own, FILE_APPEND_DATA | SYNCHRONIZE, FILE_OPEN, SYNC).unwrap();
    for offset in [0i64, -1, -2, 7] {
        let before = size_of_file(file);
        expect!(NtWriteFile(append, 0, 0, 0, &mut result, secret.as_ptr(), 3, &raw const offset as u64, 0), SUCCESS);
        assert!(size_of_file(file) == before + 3, "Überschrieben bei {offset}");
    }
    expect!(NtClose(append), SUCCESS);

    // Umbenennen: nie nach außen, nie über Fremdes hinweg
    for (target, wanted) in [(r"\??\C:\Windows\System32\ntdll.dll", S::ACCESS_DENIED), (r"\??\C:\Windows\Rechte.1", S::ACCESS_DENIED),
        (r"\??\C:\Programme\a.exe", S::ACCESS_DENIED), (r"\??\C:\Benutzer\Nutzer\a*b", S::OBJECT_NAME_INVALID),
        (r"C:\a", S::OBJECT_PATH_SYNTAX_BAD), (r"\??\Q:\a", S::OBJECT_PATH_NOT_FOUND)] {
        let status = rename(file, target, true);
        assert!(status == wanted, "{target}: {:x}", status.0);
    }
    expect!(rename(file, r"\??\C:\Benutzer\Nutzer\angriff2.bin", false), SUCCESS);
    expect!(NtSetInformationFile(file, &mut result, &1, 1, FILE_DISPOSITION_INFORMATION), SUCCESS);
    expect!(NtFlushBuffersFile(file, &mut result), SUCCESS);
    let mut lock = |start: u64, length: u64| NtLockFile(file, 0, 0, 0, &mut result, &start, &length, 0, 1, 1);
    assert!(lock(u64::MAX, 2) == S::INVALID_LOCK_RANGE && lock(5, 5) == S::SUCCESS && lock(9, 1) == S::LOCK_NOT_GRANTED && lock(10, 1) == S::SUCCESS);
    expect!(NtLockFile(file, 0, 0, 0, &mut result, KERNEL as *const u64, &1, 0, 1, 1), ACCESS_VIOLATION);
    expect!(NtLockFile(file, 0, 0, 0, KERNEL as *mut [u64; 2], &50, &1, 0, 1, 1), ACCESS_VIOLATION);
    expect!(NtLockFile(CURRENT_PROCESS, 0, 0, 0, &mut result, &50, &1, 0, 1, 1), OBJECT_TYPE_MISMATCH);
    expect!(NtUnlockFile(file, &mut result, &5, &4, 0), RANGE_NOT_LOCKED);
    expect!(NtUnlockFile(file, &mut result, &5, &5, 1), RANGE_NOT_LOCKED);
    expect!(NtUnlockFile(file, &mut result, &5, &5, 0), SUCCESS);
    expect!(NtUnlockFile(file, &mut result, &5, &5, 0), RANGE_NOT_LOCKED);
    // Die zweite Sperre geht mit der Datei.
    expect!(NtClose(file), SUCCESS);
    assert!(error(own, FILE_READ_DATA, FILE_OPEN, 0) == S::OBJECT_NAME_NOT_FOUND);
}

const PATTERN_SIZE: u64 = 4 * 1024 * 1024 + 1234;
/// So sind die Musterdateien gefüllt, siehe `run.py`.
fn word(index: u64) -> u32 {
    (index as u32).wrapping_mul(0x9e37_79b1)
}
/// Liest eine Musterdatei in Stücken wechselnder Größe und prüft jedes Byte.
unsafe fn pattern(which: u64) {
    let path = ["muster.bin", "verstreut.bin"][which as usize % 2];
    let size = [PATTERN_SIZE, 200_003][which as usize % 2];
    let (wide, length) = wide(r"C:\Test\");
    let mut full = wide;
    let count = path.encode_utf16().zip(&mut full[length..]).map(|(c, to)| *to = c).count();
    let file = open(&full[..length + count]).unwrap();
    let buffer = allocate(1 << 20, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE).unwrap();
    let buffer = core::slice::from_raw_parts_mut(buffer as *mut u8, 1 << 20);
    let (mut at, mut step) = (0u64, 1usize);
    loop {
        // 1, 4, 13, ... bis 1 MiB, damit alle Ausrichtungen vorkommen
        let count = match read(file, &mut buffer[..step]) {
            Ok(count) => count,
            Err(Status::END_OF_FILE) => break,
            Err(error) => panic!("Lesen bei {at}: {:x}", error.0),
        };
        for (i, &byte) in buffer[..count].iter().enumerate() {
            let at = at + i as u64;
            assert!(byte == word(at / 4).to_le_bytes()[at as usize % 4], "falsch bei {at}");
        }
        at += count as u64;
        step = if step > 300_000 { 1000 } else { step * 3 + 1 };
    }
    assert!(at == size, "{at} statt {size} Bytes");
    let (mut base, mut size) = (buffer.as_ptr() as u64, 0);
    expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut base, &mut size, MEM_RELEASE), SUCCESS);
    expect!(NtClose(file), SUCCESS);
}

/// Verbringt fast die ganze Zeit im Kernel und wartet dort auf den Datenträger.
unsafe fn read_forever(length: u32) -> ! {
    let file = create(r"\??\C:\Test\muster.bin", GENERIC_READ | SYNCHRONIZE, FILE_OPEN, 0).unwrap();
    let buffer = allocate(1 << 20, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE).unwrap();
    loop {
        expect!(NtReadFile(file, 0, 0, 0, &mut [0; 2], buffer as *mut u8, length, &0, 0), SUCCESS);
    }
}
/// Ändert ohne Pause Dateien und Ordner, bis jemand diesen Prozess beendet.
unsafe fn write_forever(which: u64) -> ! {
    const SYNC: u32 = FILE_SYNCHRONOUS_NONALERT;
    let digit = |path: &str| {
        let mut path = wide(path);
        path.0[path.1 - 1] = b'0' as u16 + (which % 10) as u16;
        path
    };
    let open = |path: &([u16; 128], usize), options| {
        let (name, mut file) = (Text::new(&path.0[..path.1]), 0);
        NtCreateFile(&mut file, GENERIC_ALL, &Attributes::new(&name), &mut [0; 2], 0, 0, 7, FILE_OPEN_IF, options, 0, 0);
        file
    };
    let (path, folder) = (digit(r"\??\C:\Benutzer\Nutzer\Eine Datei mit langem Namen ?"), digit(r"\??\C:\Benutzer\Nutzer\Ordner?"));
    let data = [which as u8; 9000];
    for round in 0u64.. {
        let file = open(&path, SYNC);
        // Weit hinter dem Ende, die Lücke muss der Kernel füllen.
        let offset = round % 5 * 30_000;
        NtWriteFile(file, 0, 0, 0, &mut [0; 2], data.as_ptr(), 9000, &raw const offset as u64, 0);
        NtSetInformationFile(file, &mut [0; 2], &(round % 3 * 20_000), 8, FILE_END_OF_FILE_INFORMATION);
        let made = open(&folder, SYNC | FILE_DIRECTORY_FILE);
        for file in [file, made] {
            if round % 2 == 0 {
                NtSetInformationFile(file, &mut [0; 2], &1, 1, FILE_DISPOSITION_INFORMATION);
            }
            NtClose(file);
        }
    }
    unreachable!()
}
extern "win64" fn robbing(_: u64) -> ! {
    unsafe {
        expect!(priority(15), SUCCESS);
        read_forever(4096)
    }
}

unsafe fn speed() {
    let (mut from, mut to) = (0, 0);
    NtQuerySystemTime(&mut from);
    for _ in 0..10_000 {
        NtYieldExecution();
    }
    NtQuerySystemTime(&mut to);
    println!("Systemaufruf: {} ns", (to - from) / 100);
}

/// Lebt nur kurz.
extern "win64" fn brief(_: u64) -> ! {
    unsafe {
        NtYieldExecution();
        NtTerminateThread(CURRENT_THREAD, Status(0));
    }
    unreachable!()
}

/// Ruft den Kernel mit zufälligen, oft fast gültigen Parametern auf, bis jemand diesen
/// Prozess beendet oder er sich dabei selbst zerstört.
/// Ruft `work` mit einem Namen im gemeinsamen Ordner auf.
unsafe fn named(name: &str, flags: u32, work: impl FnOnce(*mut u64, *const Attributes) -> Status) -> Result<u64, Status> {
    full_name(&[SHARED_NAMES, name], flags, work)
}
unsafe fn full_name(parts: &[&str], flags: u32, work: impl FnOnce(*mut u64, *const Attributes) -> Status)
    -> Result<u64, Status> {
    let (mut path, mut length) = ([0u16; 128], 0);
    for unit in parts.iter().flat_map(|part| part.encode_utf16()) {
        path[length] = unit;
        length += 1;
    }
    let text = Text::new(&path[..length]);
    let mut attributes = Attributes::new(&text);
    attributes.flags = flags;
    let mut handle = 0;
    match work(&mut handle, &attributes) {
        Status::SUCCESS | Status::OBJECT_NAME_EXISTS => Ok(handle),
        error => Err(error),
    }
}
unsafe fn new_event(name: &str, flags: u32) -> Result<u64, Status> {
    named(name, flags, |target, attributes| NtCreateEvent(target, EVENT_ALL, attributes as u64, 0, 0))
}
unsafe fn open_event(name: &str) -> Result<u64, Status> {
    named(name, 0, |target, attributes| NtOpenEvent(target, EVENT_ALL, attributes))
}

/// Hält laufende Threads an: beim Rechnen, beim Warten und sich selbst.
unsafe fn pauses() {
    static TURNS: AtomicU64 = AtomicU64::new(0);
    static BELL: AtomicU64 = AtomicU64::new(0);
    unsafe fn count(kind: u64) {
        match kind {
            0 => loop {
                TURNS.fetch_add(1, SeqCst);
            },
            1 => {
                expect!(NtWaitForSingleObject(BELL.load(SeqCst), 0, ENDLESS), SUCCESS);
            }
            _ => {
                expect!(NtSuspendThread(CURRENT_THREAD, null_mut()), SUCCESS);
            }
        }
        TURNS.fetch_add(1, SeqCst);
        NtTerminateThread(CURRENT_THREAD, Status(0));
    }
    extern "win64" fn counter(kind: u64) -> ! {
        unsafe { count(kind) };
        loop {}
    }
    let start = |kind: u64| {
        let mut handle = 0;
        TURNS.store(0, SeqCst);
        expect!(NtCreateThreadEx(&mut handle, THREAD_ALL, 0, CURRENT_PROCESS, counter, kind, 0, 0, 0, 65536, 0), SUCCESS);
        handle
    };
    let rest = |time: i64| {
        expect!(NtDelayExecution(0, &-time), SUCCESS);
    };
    let join = |thread: u64| {
        expect!(NtWaitForSingleObject(thread, 0, &-50_000_000), SUCCESS);
        expect!(NtClose(thread), SUCCESS);
    };
    let mut before = 9;

    // Rechnet: Danach zählt er nicht weiter, bis er genauso oft freigegeben ist.
    let busy = start(0);
    while TURNS.load(SeqCst) == 0 {
        rest(10_000);
    }
    for round in 0..3 {
        expect!(NtSuspendThread(busy, &mut before), SUCCESS);
        assert!(before == round);
    }
    let seen = TURNS.load(SeqCst);
    for round in (1..=3).rev() {
        rest(300_000);
        assert!(TURNS.load(SeqCst) == seen);
        expect!(NtResumeThread(busy, &mut before), SUCCESS);
        assert!(before == round);
    }
    while TURNS.load(SeqCst) == seen {
        rest(10_000);
    }
    // Angehalten zeigt er seine Register, und mit neuen macht er woanders weiter, ob er nun rechnet oder in einem Aufruf wartet.
    static STRAY: AtomicU64 = AtomicU64::new(0);
    extern "win64" fn elsewhere(kind: u64) -> ! {
        unsafe {
            STRAY.store(kind, SeqCst);
            NtTerminateThread(CURRENT_THREAD, Status(4));
        }
        loop {}
    }
    const WORDS: usize = context::SIZE / 8;
    const SIZE: u32 = context::SIZE as u32;
    let ask = |thread: u64, state: *mut u64, size: u32| NtQueryInformationThread(thread, THREAD_REGISTERS, state.cast(), size, null_mut());
    let set = |thread: u64, state: *const u64, size: u32| NtSetInformationThread(thread, THREAD_REGISTERS, state.cast(), size);
    let mut silent = 0;
    expect!(NtCreateEvent(&mut silent, EVENT_ALL, 0, 1, 0), SUCCESS);
    BELL.store(silent, SeqCst);
    for kind in [0, 1] {
        let (mut state, mut again) = ([0u64; WORDS], [0u64; WORDS]);
        let thread = start(kind);
        rest(300_000);
        expect!(NtSuspendThread(thread, null_mut()), SUCCESS);
        expect!(ask(thread, state.as_mut_ptr(), SIZE - 1), INFO_LENGTH_MISMATCH);
        expect!(ask(thread, KERNEL as *mut u64, SIZE), ACCESS_VIOLATION);
        expect!(ask(thread, state.as_mut_ptr(), SIZE), SUCCESS);
        expect!(ask(thread, again.as_mut_ptr(), SIZE), SUCCESS);
        assert!(state == again && state[context::RIP / 8] < 1 << 47 && state[context::RSP / 8] < 1 << 47 && state[context::RIP / 8] != 0);
        expect!(set(thread, state.as_ptr(), SIZE - 1), INFO_LENGTH_MISMATCH);
        expect!(set(thread, KERNEL as *const u64, SIZE), ACCESS_VIOLATION);
        for at in [context::RIP / 8, context::RSP / 8] {
            let mut bad = state;
            bad[at] = KERNEL;
            expect!(set(thread, bad.as_ptr(), SIZE), INVALID_PARAMETER);
        }
        state[context::RIP / 8] = elsewhere as *const () as u64;
        state[context::RSP / 8] = ((state[context::RSP / 8] - 0x100) & !15) - 8;
        state[context::REGISTERS / 8 + 1] = 70 + kind;
        // Interrupts aus und Zugriff auf Geräte: Das nimmt der Kernel nicht an, sonst stünde hier gleich alles.
        state[context::EFLAGS / 8] = state[context::EFLAGS / 8] & 0xffff_ffff | 0x3000 << 32;
        expect!(set(thread, state.as_ptr(), SIZE), SUCCESS);
        expect!(ask(thread, again.as_mut_ptr(), SIZE), SUCCESS);
        assert!(again[context::RIP / 8] == state[context::RIP / 8]);
        expect!(NtResumeThread(thread, null_mut()), SUCCESS);
        // Nur der zweite wartet darauf. Beim ersten bliebe es gesetzt, und der zweite wäre fertig, bevor er angehalten ist.
        if kind == 1 {
            expect!(NtSetEvent(silent, null_mut()), SUCCESS);
        }
        join(thread);
        assert!(STRAY.load(SeqCst) == 70 + kind);
    }
    expect!(NtClose(silent), SUCCESS);
    // Höchstens 127 Mal, und angehalten lässt er sich beenden.
    for _ in 0..127 {
        expect!(NtSuspendThread(busy, null_mut()), SUCCESS);
    }
    expect!(NtSuspendThread(busy, null_mut()), SUSPEND_COUNT_EXCEEDED);
    expect!(NtTerminateThread(busy, Status(3)), SUCCESS);
    expect!(NtSuspendThread(busy, null_mut()), THREAD_IS_TERMINATING);
    join(busy);

    // Wartet: Das Ereignis verbraucht er noch, ins Programm kommt er erst nach der Freigabe.
    let mut bell = 0;
    expect!(NtCreateEvent(&mut bell, EVENT_ALL, 0, 1, 0), SUCCESS);
    BELL.store(bell, SeqCst);
    let waiting = start(1);
    rest(100_000);
    expect!(NtSuspendThread(waiting, null_mut()), SUCCESS);
    expect!(NtSetEvent(bell, null_mut()), SUCCESS);
    rest(300_000);
    assert!(TURNS.load(SeqCst) == 0);
    expect!(NtWaitForSingleObject(bell, 0, &0), TIMEOUT);
    expect!(NtResumeThread(waiting, null_mut()), SUCCESS);
    join(waiting);
    assert!(TURNS.load(SeqCst) == 1);
    expect!(NtClose(bell), SUCCESS);

    // Sich selbst
    let own = start(2);
    rest(300_000);
    assert!(TURNS.load(SeqCst) == 0);
    expect!(NtResumeThread(own, &mut before), SUCCESS);
    assert!(before == 1);
    join(own);
    assert!(TURNS.load(SeqCst) == 1);
    expect!(NtSuspendThread(CURRENT_PROCESS, null_mut()), OBJECT_TYPE_MISMATCH);
}

/// Mutexe, Namen, angehaltene Threads und Auskünfte zum System
unsafe fn shared() {
    let now = &0i64 as *const i64;
    static MUTANT: AtomicU64 = AtomicU64::new(0);
    static STEPS: AtomicU32 = AtomicU32::new(0);
    /// Nimmt den Mutex. 0 gibt ihn zurück, 1 lässt ihn liegen, 2 versucht, einen fremden freizugeben.
    extern "win64" fn taker(kind: u64) -> ! {
        unsafe {
            let mutant = MUTANT.load(SeqCst);
            if kind == 2 {
                expect!(NtReleaseMutant(mutant, null_mut()), MUTANT_NOT_OWNED);
                expect!(NtWaitForSingleObject(mutant, 0, &0), TIMEOUT);
            } else {
                expect!(NtWaitForSingleObject(mutant, 0, ENDLESS), SUCCESS);
                STEPS.fetch_add(1, SeqCst);
            }
            if kind == 0 {
                expect!(NtReleaseMutant(mutant, null_mut()), SUCCESS);
            }
            NtTerminateThread(CURRENT_THREAD, Status(6));
        }
        unreachable!()
    }
    let run = |kind| {
        let mut handle = 0;
        expect!(thread(&mut handle, taker, kind), SUCCESS);
        handle
    };
    let join = |handle| {
        expect!(NtWaitForSingleObject(handle, 0, &-50_000_000), SUCCESS);
        expect!(NtClose(handle), SUCCESS);
    };
    let (mut mutant, mut previous) = (0, 9);
    expect!(NtCreateMutant(&mut mutant, MUTANT_ALL, null(), 1), SUCCESS);
    MUTANT.store(mutant, SeqCst);
    // Der Besitzer darf mehrmals, andere warten.
    expect!(NtWaitForSingleObject(mutant, 0, now), SUCCESS);
    expect!(NtWaitForMultipleObjects(1, &mutant, 1, 0, now), SUCCESS);
    expect!(NtWaitForMultipleObjects(1, &mutant, 0, 0, now), SUCCESS);
    join(run(2));
    let waiting = run(0);
    sleep(5);
    for left in [-3, -2, -1] {
        expect!(NtReleaseMutant(mutant, &mut previous), SUCCESS);
        assert!(previous == left && STEPS.load(SeqCst) == 0);
    }
    expect!(NtReleaseMutant(mutant, &mut previous), SUCCESS);
    assert!(previous == 0);
    join(waiting);
    assert!(STEPS.load(SeqCst) == 1);
    expect!(NtReleaseMutant(mutant, null_mut()), MUTANT_NOT_OWNED);
    // Liegen gelassen: Der nächste erfährt es genau einmal, auch mitten in einer Liste.
    let other = event(0, EVENT_ALL);
    let both = [other, mutant];
    for round in 0..3 {
        join(run(1));
        let (status, wanted) = match round {
            0 => (NtWaitForSingleObject(mutant, 0, now), Status::ABANDONED),
            1 => (NtWaitForMultipleObjects(2, both.as_ptr(), 1, 0, now), Status(0x81)),
            _ => {
                expect!(NtSetEvent(other, null_mut()), SUCCESS);
                (NtWaitForMultipleObjects(2, both.as_ptr(), 0, 0, now), Status::ABANDONED)
            }
        };
        assert!(status == wanted, "{round}: {:x}", status.0);
        // Gehört er einem schon, kommt trotzdem das früheste Objekt der Liste zuerst.
        let status = NtWaitForMultipleObjects(2, both.as_ptr(), 1, 0, now);
        assert!(status == Status(if round == 2 { 0 } else { 1 }), "{:x}", status.0);
        for _ in 0..if round == 2 { 1 } else { 2 } {
            expect!(NtReleaseMutant(mutant, null_mut()), SUCCESS);
        }
        expect!(NtReleaseMutant(mutant, null_mut()), MUTANT_NOT_OWNED);
    }
    expect!(NtWaitForMultipleObjects(2, [mutant; 2].as_ptr(), 0, 0, now), INVALID_PARAMETER_MIX);
    expect!(NtWaitForSingleObject(mutant, 0, now), SUCCESS);
    expect!(NtWaitForMultipleObjects(2, [mutant; 2].as_ptr(), 0, 0, now), INVALID_PARAMETER_MIX);
    expect!(NtSetEvent(mutant, null_mut()), OBJECT_TYPE_MISMATCH);
    expect!(NtReleaseMutant(other, null_mut()), OBJECT_TYPE_MISMATCH);
    // Sehr viele auf einmal, ohne sie zurückzugeben
    for _ in 0..2000 {
        let mut handle = 0;
        expect!(NtCreateMutant(&mut handle, MUTANT_ALL, null(), 1), SUCCESS);
        expect!(NtClose(handle), SUCCESS);
    }

    // Namen: gleiches Objekt über zwei Handles, weg mit dem letzten Handle
    let first = new_event("Prüfung", 0).unwrap();
    assert!(new_event("Prüfung", 0) == Err(Status::OBJECT_NAME_COLLISION));
    assert!(open_event("prüfung") == Err(Status::OBJECT_NAME_NOT_FOUND)); // Großschreibung zählt
    let (second, third) = (new_event("Prüfung", OBJ_OPENIF).unwrap(), open_event("Prüfung").unwrap());
    expect!(NtSetEvent(first, null_mut()), SUCCESS);
    for handle in [second, third] {
        expect!(NtWaitForSingleObject(handle, 0, now), SUCCESS);
    }
    let wrong = named("Prüfung", OBJ_OPENIF, |target, attributes| NtCreateMutant(target, MUTANT_ALL, attributes, 0));
    assert!(wrong == Err(Status::OBJECT_TYPE_MISMATCH));
    let wrong = named("Prüfung", 0, |target, attributes| NtOpenSemaphore(target, SEMAPHORE_ALL, attributes));
    assert!(wrong == Err(Status::OBJECT_TYPE_MISMATCH));
    let weak = named("Prüfung", 0, |target, attributes| NtOpenEvent(target, SYNCHRONIZE, attributes)).unwrap();
    expect!(NtSetEvent(weak, null_mut()), ACCESS_DENIED);
    for handle in [first, second, third, weak] {
        assert!(open_event("Prüfung").is_ok_and(|handle| NtClose(handle) == Status::SUCCESS));
        expect!(NtClose(handle), SUCCESS);
    }
    assert!(open_event("Prüfung") == Err(Status::OBJECT_NAME_NOT_FOUND));
    let mutant = named("Mutex", 0, |target, attributes| NtCreateMutant(target, MUTANT_ALL, attributes, 1)).unwrap();
    let again = named("Mutex", 0, |target, attributes| NtOpenMutant(target, MUTANT_ALL, attributes)).unwrap();
    expect!(NtReleaseMutant(again, null_mut()), SUCCESS);
    expect!(NtReleaseMutant(mutant, null_mut()), MUTANT_NOT_OWNED);
    let count = named("Zähler", 0, |t, a| NtCreateSemaphore(t, SEMAPHORE_ALL, a as u64, 1, 2)).unwrap();
    let same = named("Zähler", 0, |t, a| NtOpenSemaphore(t, SEMAPHORE_ALL, a)).unwrap();
    expect!(NtWaitForSingleObject(same, 0, now), SUCCESS);
    expect!(NtWaitForSingleObject(count, 0, now), TIMEOUT);
    for (parts, wanted) in [(&[r"\BaseNamedObjects\"][..], Status::OBJECT_PATH_SYNTAX_BAD),
        (&[r"\Device\Platte"], Status::OBJECT_PATH_SYNTAX_BAD), (&["Name"], Status::OBJECT_PATH_SYNTAX_BAD),
        (&[SHARED_NAMES, r"Ordner\Name"], Status::OBJECT_PATH_NOT_FOUND)] {
        assert!(full_name(parts, 0, |t, a| NtCreateEvent(t, EVENT_ALL, a as u64, 0, 0)) == Err(wanted));
    }
    expect!(NtOpenEvent(&mut 0, EVENT_ALL, null()), OBJECT_PATH_SYNTAX_BAD);
    // Ordner für Namen. Was darin liegt, findet niemand mehr, sobald der Ordner zu ist.
    let folder = named("Ordner", 0, |t, a| NtCreateDirectoryObject(t, DIRECTORY_ALL, a)).unwrap();
    let inside = new_event(r"Ordner\Ding", 0).unwrap();
    assert!(open_event(r"Ordner\Ding").is_ok_and(|handle| NtClose(handle) == Status::SUCCESS));
    for wrong in [r"Ordner\", r"Ordner\\Ding", r"Ordner\Ding\mehr", r"\Ding"] {
        assert!(new_event(wrong, 0).is_err());
    }
    let (mut context, mut used, mut place) = (0, 0, [0u64; 32]);
    let place = place.as_mut_ptr().cast::<u8>();
    expect!(NtQueryDirectoryObject(folder, place, 256, 0, 1, &mut context, &mut used), SUCCESS);
    assert!(context == 1);
    expect!(NtQueryDirectoryObject(folder, place, 256, 0, 0, &mut context, &mut used), NO_MORE_ENTRIES);
    context = u32::MAX;
    expect!(NtQueryDirectoryObject(folder, place, 256, 0, 0, &mut context, &mut used), NO_MORE_ENTRIES);
    expect!(NtQueryDirectoryObject(folder, KERNEL as *mut u8, 256, 0, 1, &mut context, &mut used), ACCESS_VIOLATION);
    expect!(NtQueryDirectoryObject(inside, place, 256, 0, 1, &mut context, &mut used), OBJECT_TYPE_MISMATCH);
    expect!(NtQuerySymbolicLinkObject(folder, KERNEL as *mut Text, null_mut()), OBJECT_TYPE_MISMATCH);
    // Ein Verweis darin, angelegt ab dem Ordner, und beim zweiten Mal derselbe
    let (link_name, mut link, mut same_link) = (wide("Verweis"), 0, 0);
    let link_text = Text::new(&link_name.0[..link_name.1]);
    let mut attributes = Attributes::new(&link_text);
    attributes.flags = OBJ_OPENIF;
    attributes.set_root(folder);
    expect!(NtCreateSymbolicLinkObject(&mut link, SYMBOLIC_LINK_ALL, &attributes, &link_text), SUCCESS);
    expect!(NtCreateSymbolicLinkObject(&mut same_link, SYMBOLIC_LINK_ALL, &attributes, &link_text), OBJECT_NAME_EXISTS);
    let mut target = Text::new(&[]);
    (target.capacity, target.start) = (64, nt::far(place as *const u16));
    expect!(NtQuerySymbolicLinkObject(link, &mut target, &mut used), SUCCESS);
    assert!(target.length == 14 && used == 14);
    for handle in [link, same_link] {
        expect!(NtClose(handle), SUCCESS);
    }
    expect!(NtQueryEvent(inside, 0, KERNEL as *mut u8, 8, null_mut()), ACCESS_VIOLATION);
    expect!(NtClose(folder), SUCCESS);
    assert!(open_event(r"Ordner\Ding") == Err(Status::OBJECT_PATH_NOT_FOUND));
    expect!(NtClose(inside), SUCCESS);
    expect!(NtOpenEvent(&mut 0, EVENT_ALL, KERNEL as *const Attributes), ACCESS_VIOLATION);
    // Mehr Namen, als auf einmal behalten werden
    for round in 0..200u16 {
        let name = [b'n'.into(), b'0' as u16 + round / 100, b'0' as u16 + round / 10 % 10, b'0' as u16 + round % 10];
        let name: [u8; 4] = name.map(|c: u16| c as u8);
        let handle = new_event(core::str::from_utf8(&name).unwrap(), 0).unwrap();
        expect!(NtClose(handle), SUCCESS);
    }

    // Angehalten angelegt: läuft erst nach der Freigabe, lässt sich aber auch so beenden.
    STEPS.store(0, SeqCst);
    let suspended = || {
        let mut handle = 0;
        expect!(NtCreateThreadEx(&mut handle, THREAD_ALL, 0, CURRENT_PROCESS, taker, 1, THREAD_CREATE_SUSPENDED, 0, 0,
            65536, 0), SUCCESS);
        handle
    };
    MUTANT.store(again, SeqCst);
    let (sleeper, victim) = (suspended(), suspended());
    expect!(NtWaitForSingleObject(sleeper, 0, &-100_000), TIMEOUT);
    assert!(STEPS.load(SeqCst) == 0);
    let mut previous = 9;
    expect!(NtResumeThread(sleeper, &mut previous), SUCCESS);
    assert!(previous == 1);
    expect!(NtResumeThread(sleeper, &mut previous), SUCCESS);
    assert!(previous == 0);
    join(sleeper);
    expect!(NtTerminateThread(victim, Status(3)), SUCCESS);
    join(victim);
    assert!(STEPS.load(SeqCst) == 1);
    pauses();
    let mut handle = 0;
    expect!(NtCreateThreadEx(&mut handle, THREAD_ALL, 0, CURRENT_PROCESS, taker, 1, 2, 0, 0, 65536, 0), NOT_SUPPORTED);
    expect!(NtResumeThread(again, null_mut()), OBJECT_TYPE_MISMATCH);

    // Auskünfte
    let (mut memory, mut size) = ([0u64; 2], 0);
    let system = |class, buffer: *mut u64, length, size: *mut u32| {
        NtQuerySystemInformation(class, buffer.cast(), length, size)
    };
    expect!(system(SYSTEM_MEMORY, memory.as_mut_ptr(), 16, &mut size), SUCCESS);
    assert!(size == 16 && memory[0] > memory[1] && memory[1] > 1 << 20 && memory[0] < 1 << 40, "{memory:x?}");
    expect!(system(SYSTEM_MEMORY, memory.as_mut_ptr(), 8, &mut size), INFO_LENGTH_MISMATCH);
    expect!(system(SYSTEM_MEMORY, KERNEL as *mut u64, 16, &mut size), ACCESS_VIOLATION);
    let mut random = [[0u64; 33]; 2];
    for numbers in &mut random {
        expect!(system(SYSTEM_RANDOM, numbers.as_mut_ptr(), 256, null_mut()), SUCCESS);
        assert!(numbers[32] == 0 && numbers[..32].iter().all(|&n| n != 0));
    }
    assert!(random[0] != random[1]);
    for length in [0, 257, u32::MAX] {
        expect!(system(SYSTEM_RANDOM, random[0].as_mut_ptr(), length, null_mut()), INFO_LENGTH_MISMATCH);
    }
    expect!(system(99, random[0].as_mut_ptr(), 256, null_mut()), INVALID_INFO_CLASS);
}

fn section(size: u64, protection: u32, file: u64) -> Result<u64, Status> {
    let mut handle = 0;
    match unsafe { NtCreateSection(&mut handle, SECTION_ALL, null(), &size, protection, SEC_COMMIT, file) } {
        Status::SUCCESS => Ok(handle),
        error => Err(error),
    }
}
fn view(section: u64, base: u64, offset: u64, size: u64, protection: u32) -> Result<u64, Status> {
    let (mut base, mut offset, mut size) = (base, offset, size);
    match unsafe { NtMapViewOfSection(section, CURRENT_PROCESS, &mut base, 0, 0, &mut offset, &mut size, 1, 0, protection) } {
        Status::SUCCESS => Ok(base),
        error => Err(error),
    }
}
/// Gemeinsamer Speicher: Niemand bekommt mehr Rechte, als sein Handle hergibt.
unsafe fn sections() {
    const WRITE: u32 = PAGE_READWRITE;
    let unmap = |address| NtUnmapViewOfSection(CURRENT_PROCESS, address);
    let get = |address: u64| (address as *const u64).read_volatile();
    let put = |address: u64, value: u64| (address as *mut u64).write_volatile(value);
    let protect = |address: u64, new: u32| NtProtectVirtualMemory(CURRENT_PROCESS, &mut { address }, &mut 1, new, &mut 0);

    let shared = section(0x2_1001, WRITE, 0).unwrap();
    let (a, b) = (view(shared, 0, 0, 0, WRITE).unwrap(), view(shared, 0, 0x1_0000, 0x2000, PAGE_READONLY).unwrap());
    assert!(a % 0x1_0000 == 0 && b % 0x1_0000 == 0 && get(a) == 0 && get(a + 0x2_1ff8) == 0);
    put(a + 0x1_1000, 77);
    assert!(get(b + 0x1000) == 77);
    let own = view(shared, 0, 0x1_0000, 0, PAGE_WRITECOPY).unwrap();
    put(own + 0x1000, 78);
    assert!(get(own + 0x1000) == 78 && get(a + 0x1_1000) == 77);
    let mut found = [0; 6];
    expect!(NtQueryVirtualMemory(CURRENT_PROCESS, b + 8, 0, &mut found, 48, null_mut()), SUCCESS);
    assert!(found[0] == b && found[1] == b && found[3] == 0x2000 && found[5] == MEM_MAPPED.into(), "{found:x?}");
    // Eine Ansicht zum Lesen bleibt eine zum Lesen, und Code wird nie daraus.
    for (address, new) in [(b, WRITE), (b, PAGE_EXECUTE_READ), (a, PAGE_EXECUTE_READ), (own, PAGE_EXECUTE)] {
        expect!(protect(address, new), SECTION_PROTECTION);
    }
    expect!(protect(a, PAGE_READONLY), SUCCESS);
    expect!(protect(a, WRITE), SUCCESS);
    let allocate = |address: u64, protection| {
        NtAllocateVirtualMemory(CURRENT_PROCESS, &mut { address }, 0, &mut 0x1000, MEM_COMMIT, protection)
    };
    expect!(allocate(b, WRITE), SECTION_PROTECTION);
    expect!(allocate(a, WRITE), SUCCESS);
    for kind in [MEM_RELEASE, MEM_DECOMMIT] {
        expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut { a }, &mut 0, kind), UNABLE_TO_DELETE_SECTION);
    }
    assert!(get(a + 0x1_1000) == 77);
    // Weniger Rechte am Handle, weniger an der Ansicht
    let mut weak = 0;
    expect!(NtDuplicateObject(CURRENT_PROCESS, shared, CURRENT_PROCESS, &mut weak, SECTION_MAP_READ, 0, 0), SUCCESS);
    assert!(view(weak, 0, 0, 0, WRITE) == Err(Status::ACCESS_DENIED));
    let read = section(0x1000, PAGE_READONLY, 0).unwrap();
    assert!(view(read, 0, 0, 0, WRITE) == Err(Status::SECTION_PROTECTION));
    for protection in [PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE] {
        assert!(view(shared, 0, 0, 0, protection) == Err(Status::DYNAMIC_CODE_BLOCKED));
        assert!(section(0x1000, protection, 0) == Err(Status::DYNAMIC_CODE_BLOCKED));
    }
    for (offset, size, wanted) in [(0x1000, 0, Status::MAPPED_ALIGNMENT), (0x3_0000, 0, Status::INVALID_VIEW_SIZE),
        (0x2_0000, 0x2001, Status::INVALID_VIEW_SIZE), (0, u64::MAX, Status::INVALID_VIEW_SIZE),
        (!0xffff, 0, Status::INVALID_VIEW_SIZE)] {
        assert!(view(shared, 0, offset, size, WRITE) == Err(wanted), "{offset:x} {size:x}");
    }
    assert!(view(shared, b, 0, 0, WRITE) == Err(Status::CONFLICTING_ADDRESSES));
    assert!(view(shared, KERNEL, 0, 0, WRITE) == Err(Status::INVALID_PARAMETER));
    assert!(view(shared, USER_END - 0x1_0000, 0, 0, WRITE) == Err(Status::INVALID_PARAMETER));
    for (size, wanted) in [(0, Status::INVALID_PARAMETER), (1 << 40, Status::NO_MEMORY), (1 << 62, Status::NO_MEMORY),
        (u64::MAX, Status::INVALID_PARAMETER)] {
        assert!(section(size, WRITE, 0) == Err(wanted));
    }
    // Der Speicher lebt mit der letzten Ansicht.
    for handle in [shared, weak, read] {
        expect!(NtClose(handle), SUCCESS);
    }
    expect!(unmap(a + 0x1_2345), SUCCESS);
    expect!(unmap(a), NOT_MAPPED_VIEW);
    assert!(get(b + 0x1000) == 77);
    for address in [b, own] {
        expect!(unmap(address), SUCCESS);
    }
    expect!(unmap(process_block()), NOT_MAPPED_VIEW);
    expect!(unmap(KERNEL), NOT_MAPPED_VIEW);

    // Dateien: Änderungen kommen an, die Größe bleibt, und die Rechte am Handle gelten.
    let path = r"\??\C:\Benutzer\Nutzer\abbild";
    let file = create(path, GENERIC_READ | GENERIC_WRITE | DELETE, FILE_OVERWRITE_IF, FILE_SYNCHRONOUS_NONALERT).unwrap();
    assert!(section(0, WRITE, file) == Err(Status::MAPPED_FILE_SIZE_ZERO));
    assert!(section(10, PAGE_READONLY, file) == Err(Status::SECTION_TOO_BIG));
    let mapped = section(0x1800, WRITE, file).unwrap();
    let base = view(mapped, 0, 0, 0, WRITE).unwrap();
    ((base + 0x17ff) as *mut u8).write_volatile(b'Z');
    put(base + 0x1900, 5); // hinter dem Ende, kommt nicht in die Datei
    let content = |at: i64| {
        let (mut byte, mut result) = ([0u8], [0; 2]);
        let status = NtReadFile(file, 0, 0, 0, &mut result, byte.as_mut_ptr(), 1, &at, 0);
        if status == Status::SUCCESS { Ok(byte[0]) } else { Err(status) }
    };
    assert!(content(0x17ff) == Ok(0));
    expect!(NtFlushVirtualMemory(CURRENT_PROCESS, &mut { base }, &mut 0, &mut [0; 2]), SUCCESS);
    assert!(content(0x17ff) == Ok(b'Z') && content(0x1800) == Err(Status::END_OF_FILE));
    (base as *mut u8).write_volatile(b'A');
    expect!(unmap(base), SUCCESS);
    assert!(content(0) == Ok(b'A'));
    expect!(NtFlushVirtualMemory(CURRENT_PROCESS, &mut { base }, &mut 0, &mut [0; 2]), NOT_MAPPED_VIEW);
    let copy = view(mapped, 0, 0, 0, PAGE_WRITECOPY).unwrap();
    (copy as *mut u8).write_volatile(b'B');
    expect!(unmap(copy), SUCCESS);
    assert!(content(0) == Ok(b'A'));
    lazy_views(file);
    let reader = create(path, GENERIC_READ, FILE_OPEN, FILE_SYNCHRONOUS_NONALERT).unwrap();
    assert!(section(0, WRITE, reader) == Err(Status::ACCESS_DENIED));
    assert!(section(0, PAGE_READONLY, output()) == Err(Status::ACCESS_DENIED));
    let event = event(0, EVENT_ALL);
    assert!(section(0, PAGE_READONLY, event) == Err(Status::INVALID_FILE_FOR_SECTION));
    // Endet ein Programm mit offener Ansicht, ist sein Text trotzdem in der Datei.
    let ended = spawn("abbild-ende 5", &Spawn::default()).unwrap();
    expect!(NtWaitForSingleObject(ended[0], 0, &-50_000_000), SUCCESS);
    assert!(content(5) == Ok(b'E'), "{:?}", content(5));
    for handle in [mapped, reader, event, ended[0], ended[1]] {
        expect!(NtClose(handle), SUCCESS);
    }
    expect!(NtSetInformationFile(file, &mut [0; 2], &1, 1, FILE_DISPOSITION_INFORMATION), SUCCESS);
    expect!(NtClose(file), SUCCESS);
}

/// Seiten einer Datei kommen erst beim ersten Zugriff, auch wenn der aus dem Kernel kommt.
unsafe fn lazy_views(file: u64) {
    const SIZE: u64 = 5 << 20;
    let mapped = section(SIZE, PAGE_READWRITE, file).unwrap();
    let fresh = || view(mapped, 0, 0x1_0000, 0, PAGE_READWRITE).unwrap();
    let done = |base| NtUnmapViewOfSection(CURRENT_PROCESS, base);
    let protect = |address: u64, new: u32| NtProtectVirtualMemory(CURRENT_PROCESS, &mut { address }, &mut 1, new, &mut 0);
    expect!(NtSetInformationFile(file, &mut [0; 2], &100, 8, FILE_END_OF_FILE_INFORMATION), USER_MAPPED_FILE);

    // Zeiger auf Ergebnis, Stelle und Puffer in lauter Seiten, die es noch nicht gibt
    let base = fresh();
    let result = (base + 0x3_0ffc) as *mut [u64; 2]; // über eine Seitengrenze
    (base as *mut i64).write_volatile(3);
    for buffer in [base + 0x5_0001, base + 0x6_0fff] {
        expect!(NtReadFile(file, 0, 0, 0, result, buffer as *mut u8, 0x2_0000, base as *const i64, 0), SUCCESS);
        assert!((result.cast::<u8>().add(8) as *const u64).read_unaligned() == 0x2_0000);
        expect!(NtWriteFile(file, 0, 0, 0, result, (buffer + 0x4_0000) as *const u8, 0x2_0000, base, 0), SUCCESS);
    }
    // Hört die Ansicht mittendrin auf, ist der Zeiger falsch.
    let end = base + SIZE - 0x1_0000;
    expect!(NtReadFile(file, 0, 0, 0, result, (end - 0x1000) as *mut u8, 0x2000, base as *const i64, 0), ACCESS_VIOLATION);
    expect!(NtWriteFile(file, 0, 0, 0, result, (end - 0x1000) as *const u8, 0x2000, base, 0), ACCESS_VIOLATION);
    expect!(done(base), SUCCESS);

    // Nur lesbar bleibt nur lesbar, ob die Seite schon da ist oder nicht.
    let base = fresh();
    expect!(protect(base + 0x2000, PAGE_READONLY), SUCCESS);
    for _ in 0..2 {
        expect!(NtReadFile(file, 0, 0, 0, result_at(base), (base + 0x2000) as *mut u8, 8, &0, 0), ACCESS_VIOLATION);
        ((base + 0x2000) as *const u8).read_volatile();
    }
    let mut found = [0; 6];
    for (at, end, rights) in [(0, 0x2000, PAGE_READWRITE), (0x2000, 0x3000, PAGE_READONLY), (0x3000, SIZE - 0x1_0000, PAGE_READWRITE)] {
        expect!(NtQueryVirtualMemory(CURRENT_PROCESS, base + at, 0, &mut found, 48, null_mut()), SUCCESS);
        assert!(found[0] == base + at && found[3] == end - at && (found[4] >> 32) as u32 == rights, "{found:x?}");
    }
    expect!(protect(base + 0x2000, PAGE_READWRITE), SUCCESS);
    expect!(NtQueryVirtualMemory(CURRENT_PROCESS, base, 0, &mut found, 48, null_mut()), SUCCESS);
    assert!(found[3] == SIZE - 0x1_0000);
    // Die Liste der Rechte liegt im Kernel und wächst deshalb nicht endlos.
    let changed = (0..600).take_while(|i| protect(base + i * 0x2000, PAGE_READONLY) == Status::SUCCESS).count();
    assert!(changed == 512, "{changed}");
    expect!(NtProtectVirtualMemory(CURRENT_PROCESS, &mut { base }, &mut { SIZE - 0x1_0000 }, PAGE_READWRITE, &mut 0), SUCCESS);
    expect!(done(base), SUCCESS);
    expect!(NtClose(mapped), SUCCESS);
}
unsafe fn result_at(base: u64) -> *mut [u64; 2] {
    (base + 0x8000) as *mut [u64; 2]
}

/// Womit `spawn` vom Üblichen abweicht
struct Spawn {
    image: &'static str,
    inherit: bool,
    flags: [u32; 2],
    kind: u64,
    list: Option<u64>,
    parameters: Option<u64>,
    normalized: u64,
    /// In wessen Namen, 0 = im eigenen
    token: u64,
    /// Noch eine Angabe: Art, Größe, Zeiger
    extra: [u64; 3],
}
impl Default for Spawn {
    fn default() -> Self {
        Spawn { image: r"\??\C:\Test\angriff.exe", inherit: false, flags: [0; 2], kind: PS_ATTRIBUTE_CLIENT_ID, list: None,
            parameters: None, normalized: 1, token: 0, extra: [0; 3] }
    }
}
/// Angaben für ein neues Programm. Darf nicht mehr bewegt werden, wenn die Zeiger stehen.
struct Launch {
    image: ([u16; 512], usize),
    line: ([u16; 512], usize),
    folder: ([u16; 512], usize),
    parameters: [u64; PARAMETERS_SIZE as usize / 8],
    list: [u64; 17],
    ids: [u64; 2],
}
impl Launch {
    fn new(image: &str, arguments: &str) -> Self {
        let mut line: ([u16; 512], usize) = wide_in("angriff ");
        for unit in arguments.encode_utf16() {
            line.0[line.1] = unit;
            line.1 += 1;
        }
        Launch { image: wide_in(image), line, folder: wide_in(r"C:\Test"), parameters: [0; PARAMETERS_SIZE as usize / 8],
            list: [0; 17], ids: [0; 2] }
    }
    fn fill(&mut self, how: &Spawn) {
        for (offset, (text, length)) in [(PARAMETERS_COMMAND_LINE, &self.line), (PARAMETERS_DIRECTORY, &self.folder)] {
            let at = offset as usize / 8;
            self.parameters[at] = 2 * *length as u64;
            self.parameters[at + 1] = text.as_ptr() as u64;
        }
        self.parameters[PARAMETERS_FLAGS as usize / 8] = how.normalized;
        self.list = [if how.token == 0 { 72 } else { 104 }, PS_ATTRIBUTE_IMAGE_NAME, 2 * self.image.1 as u64, self.image.0.as_ptr() as u64, 0, how.kind,
            if how.kind == PS_ATTRIBUTE_SERVICE { 8 } else { 16 }, &raw mut self.ids as u64, 0, PS_ATTRIBUTE_TOKEN, 8, how.token, 0, 0, 0, 0, 0];
        if how.extra[0] != 0 {
            let at = self.list[0] as usize / 8;
            self.list[at..at + 3].copy_from_slice(&how.extra);
            self.list[0] += 32;
        }
    }
}
unsafe fn spawn(arguments: &str, how: &Spawn) -> Result<[u64; 2], Status> {
    let mut launch = Launch::new(how.image, arguments);
    launch.fill(how);
    let mut new = [0; 2];
    let [process, thread] = &mut new;
    let status = NtCreateUserProcess(process, thread, PROCESS_ALL, THREAD_ALL, null(), null(),
        how.flags[0] | if how.inherit { PROCESS_CREATE_INHERIT_HANDLES } else { 0 }, how.flags[1],
        how.parameters.unwrap_or(launch.parameters.as_ptr() as u64) as *const u8, null_mut(),
        how.list.unwrap_or(launch.list.as_ptr() as u64) as *const u64);
    if status != Status::SUCCESS {
        return Err(status);
    }
    let mut basic = [0; 6];
    expect!(NtQueryInformationProcess(new[0], PROCESS_BASIC_INFORMATION, basic.as_mut_ptr(), 48, null_mut()), SUCCESS);
    assert!(how.kind != PS_ATTRIBUTE_CLIENT_ID || basic[4] == launch.ids[0] && launch.ids[1] != 0);
    Ok(new)
}
/// Läuft als eigenes Programm. `number`: Handle auf einen Abschnitt, das es geerbt haben muss, sonst 0. Das
/// vier dahinter war nicht zum Vererben und darf es hier nicht geben.
unsafe fn child(number: u64) {
    if number == 0 {
        for handle in 1..200 {
            expect!(NtClose(4 * handle), INVALID_HANDLE);
        }
        exit(Status(50));
    }
    let base = view(number, 0, 0, 0, PAGE_READWRITE).unwrap();
    (base as *mut u64).write_volatile((base as *const u64).read_volatile() + 1);
    expect!(NtClose(number + 4), INVALID_HANDLE);
    exit(Status(51));
}
/// Tokens: Man kann Rechte abgeben, bekommen kann man auf diesem Weg keine.
unsafe fn tokens(end: impl Fn([u64; 2]) -> u64) {
    #[repr(align(8))]
    struct Aligned([u8; 16]);
    let users = Aligned([1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x21, 2, 0, 0]);
    let admins = Aligned([1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0]);
    let nobody = Aligned([1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let level = |level: u16| Aligned([1, 1, 0, 0, 0, 0, 0, 16, level as u8, (level >> 8) as u8, 0, 0, 0, 0, 0, 0]);
    let place = |sid: &Aligned| sid.0.as_ptr() as u64;
    let set_level = |token, to: u16| {
        let sid = level(to);
        NtSetInformationToken(token, TOKEN_INTEGRITY, [place(&sid), 0x20].as_ptr().cast(), 16)
    };
    let act = |token: u64| NtSetInformationThread(CURRENT_THREAD, THREAD_IMPERSONATION_TOKEN, (&raw const token).cast(), 8);
    let (mut own, mut new) = (0, 0);
    expect!(NtOpenProcessToken(CURRENT_PROCESS, TOKEN_ALL, &mut own), SUCCESS);

    // Schlüssel der Registry: Kein Name führt aus ihr heraus, und das Handle ist keins für den Ordner dahinter.
    let key = |root: u64, name: &str, access: u32, make: bool| {
        let ((path, length), mut key) = (wide(name), 0);
        let text = Text::new(&path[..length]);
        let mut attributes = Attributes::new(&text);
        attributes.set_root(root);
        let status = if make { NtCreateKey(&mut key, access, &attributes, 0, 0, 0, null_mut()) } else { NtOpenKey(&mut key, access, &attributes) };
        if status == Status::SUCCESS { Ok(key) } else { Err(status) }
    };
    const BRANCH: &str = r"\Registry\User\S-1-5-21-0-0-0-1000";
    let top = key(0, BRANCH, nt::registry::ALL, false).unwrap();
    for (name, answer) in [(r"\Registry\Machine\..\System32", Status::OBJECT_NAME_NOT_FOUND), (r"\Registry\User\..", Status::OBJECT_NAME_NOT_FOUND),
        (r"\Registry\User\S-1-5-21-0-0-0-4294967296", Status::OBJECT_NAME_NOT_FOUND), (r"\??\C:\Windows", Status::OBJECT_TYPE_MISMATCH),
        ("Registry", Status::OBJECT_PATH_SYNTAX_BAD), ("", Status::OBJECT_PATH_SYNTAX_BAD)] {
        assert!(key(0, name, 1, false) == Err(answer), "{name}");
    }
    for name in ["..", r"..\..", r"Software\..\..\Desktop", "../Desktop", "=x", "C:"] {
        assert!(key(top, name, 1, false) == Err(Status::OBJECT_NAME_NOT_FOUND), "{name}");
    }
    assert!(key(top, r"\Software", 1, false) == Err(Status::OBJECT_PATH_SYNTAX_BAD) && key(own, "Software", 1, false) == Err(Status::OBJECT_TYPE_MISMATCH));
    assert!(key(KERNEL, "Software", 1, false) == Err(Status::INVALID_HANDLE) && key(top, "Software", 0, false) == Err(Status::ACCESS_DENIED));
    // Der Ast aller Benutzer ist nur zum Lesen da und führt nicht heraus.
    let branch = key(0, r"\Registry\User", 0x2_0019, false).unwrap();
    assert!(key(0, r"\Registry\User", nt::registry::ALL, false) == Err(Status::ACCESS_DENIED));
    let below = key(branch, BRANCH.rsplit('\\').next().unwrap(), nt::registry::ALL, false).unwrap();
    for name in ["..", r"..\Machine", r"S-1-5-21-0-0-0-1000\..\..\Machine", "S-1-5-21-0-0-0-4294967296"] {
        assert!(key(branch, name, 1, false) == Err(Status::OBJECT_NAME_NOT_FOUND), "{name}");
    }
    assert!(key(branch, "Angriff", nt::registry::ALL, true).is_err());
    // Dasselbe Objekt oder nur eines mit demselben Inhalt. Rechte braucht es dafür nicht.
    expect!(NtCompareObjects(top, top), SUCCESS);
    expect!(NtCompareObjects(top, below), NOT_SAME_OBJECT);
    expect!(NtCompareObjects(top, own), NOT_SAME_OBJECT);
    expect!(NtCompareObjects(CURRENT_PROCESS, CURRENT_THREAD), NOT_SAME_OBJECT);
    for wrong in [0, 0x7ffc, KERNEL] {
        expect!(NtCompareObjects(wrong, top), INVALID_HANDLE);
        expect!(NtCompareObjects(top, wrong), INVALID_HANDLE);
    }
    NtClose(branch);
    NtClose(below);
    // Für alle darf ein gewöhnlicher Benutzer nichts anlegen.
    assert!(key(0, r"\Registry\Machine\Angriff", nt::registry::ALL, true) == Err(Status::ACCESS_DENIED));
    expect!(NtOpenKey(KERNEL as *mut u64, 1, &Attributes::new(&Text::new(&wide(BRANCH).0[..BRANCH.len()]))), ACCESS_VIOLATION);
    expect!(NtOpenKey(&mut new, 1, KERNEL as *const Attributes), ACCESS_VIOLATION);
    expect!(NtReadFile(top, 0, 0, 0, &mut [0; 2], [0u8; 8].as_mut_ptr(), 8, null(), 0), OBJECT_TYPE_MISMATCH);
    expect!(NtSetInformationFile(top, &mut [0; 2], &1, 1, 13), OBJECT_TYPE_MISMATCH);
    expect!(NtQueryObject(own, nt::registry::FOLDER_INFORMATION, [0u8; 8].as_mut_ptr(), 8, null_mut()), OBJECT_TYPE_MISMATCH);
    expect!(NtQueryObject(top, nt::registry::FOLDER_INFORMATION, KERNEL as *mut u8, 4096, null_mut()), ACCESS_VIOLATION);
    NtClose(top);

    // Bibliotheken des Systems gibt es für jeden, aber nur sie und nur zum Lesen.
    for (name, access, answer) in [("kernel32.dll", SECTION_MAP_READ, Status::SUCCESS), ("kernel32.dll", SECTION_ALL, Status::ACCESS_DENIED),
        (r"..\kernel32.dll", SECTION_MAP_READ, Status::OBJECT_NAME_NOT_FOUND), ("../x.dll", SECTION_MAP_READ, Status::OBJECT_NAME_NOT_FOUND),
        ("ntdll.dll:x.dll", SECTION_MAP_READ, Status::OBJECT_NAME_NOT_FOUND), ("cmd.exe", SECTION_MAP_READ, Status::OBJECT_NAME_NOT_FOUND),
        ("gibtesnicht.dll", SECTION_MAP_READ, Status::OBJECT_NAME_NOT_FOUND), (".dll", SECTION_MAP_READ, Status::OBJECT_NAME_NOT_FOUND)] {
        let mut path = [0u16; 64];
        let length = KNOWN_LIBRARIES.encode_utf16().chain(name.encode_utf16()).zip(&mut path).map(|(unit, to)| *to = unit).count();
        let (mut section, text) = (0, Text::new(&path[..length]));
        let found = NtOpenSection(&mut section, access, &Attributes::new(&text));
        assert!(found == answer, "{name}: {found:?}");
        if found == Status::SUCCESS {
            NtClose(section);
        }
    }
    // Falsche Zeiger, Listen und Angaben
    expect!(NtFilterToken(own, 0, KERNEL as *const u64, null(), null(), &mut new), ACCESS_VIOLATION);
    expect!(NtFilterToken(own, 0, null(), null(), null(), KERNEL as *mut u64), ACCESS_VIOLATION);
    expect!(NtFilterToken(own, 0, [1u64, KERNEL, 0].as_ptr(), null(), null(), &mut new), ACCESS_VIOLATION);
    expect!(NtFilterToken(own, 0, [1u64, place(&users) + 1, 0].as_ptr(), null(), null(), &mut new), DATATYPE_MISALIGNMENT);
    expect!(NtFilterToken(own, 0, [0xffff_ffffu64].as_ptr(), null(), null(), &mut new), INVALID_PARAMETER);
    expect!(NtFilterToken(own, 0, null(), [u32::MAX].as_ptr(), null(), &mut new), INVALID_PARAMETER);
    // Mehr Privilegien gibt es auf keinem Weg, und was weg ist, bleibt weg.
    expect!(NtAdjustPrivilegesToken(own, 0, KERNEL as *const u32, 16, null_mut(), null_mut()), ACCESS_VIOLATION);
    expect!(NtAdjustPrivilegesToken(own, 0, PRIVILEGES.as_ptr(), 16, KERNEL as *mut u32, null_mut()), ACCESS_VIOLATION);
    expect!(NtAdjustPrivilegesToken(own, 0, [u32::MAX].as_ptr(), 16, null_mut(), null_mut()), INVALID_PARAMETER);
    expect!(NtAdjustPrivilegesToken(own, 0, null(), 16, null_mut(), null_mut()), INVALID_PARAMETER);
    expect!(NtAdjustPrivilegesToken(CURRENT_PROCESS, 1, null(), 0, null_mut(), null_mut()), OBJECT_TYPE_MISMATCH);
    for wanted in [SE_IMPERSONATE, SE_ASSIGN_PRIMARY_TOKEN, SE_INCREASE_BASE_PRIORITY, 64, u32::MAX] {
        expect!(NtAdjustPrivilegesToken(own, 0, [1, wanted, 0, 2].as_ptr(), 16, null_mut(), null_mut()), NOT_ALL_ASSIGNED);
    }
    expect!(NtAdjustPrivilegesToken(own, 0, [1, SE_CHANGE_NOTIFY, 0, 4].as_ptr(), 16, null_mut(), null_mut()), SUCCESS);
    expect!(NtAdjustPrivilegesToken(own, 0, PRIVILEGES.as_ptr(), 16, null_mut(), null_mut()), NOT_ALL_ASSIGNED);
    expect!(NtFilterToken(own, 0x100, null(), null(), null(), &mut new), INVALID_PARAMETER);
    expect!(NtFilterToken(CURRENT_PROCESS, 0, null(), null(), null(), &mut new), OBJECT_TYPE_MISMATCH);
    expect!(NtDuplicateToken(own, 0, KERNEL as *const Attributes, 0, 1, &mut new), ACCESS_VIOLATION);
    expect!(NtDuplicateToken(own, 0, null(), 0, 3, &mut new), INVALID_PARAMETER);
    expect!(NtSetInformationToken(own, TOKEN_INTEGRITY, [KERNEL, 0].as_ptr().cast(), 16), ACCESS_VIOLATION);
    expect!(NtSetInformationToken(own, TOKEN_INTEGRITY, [place(&users), 0].as_ptr().cast(), 16), INVALID_PARAMETER);
    expect!(NtSetInformationToken(own, TOKEN_INTEGRITY, null(), 8), INFO_LENGTH_MISMATCH);
    // Höher geht es nicht, auch nicht mit einer Kopie.
    for higher in [0x2001, 0x3000, 0x4000, 0xffff] {
        expect!(set_level(own, higher), PRIVILEGE_NOT_HELD);
    }
    expect!(act(own), BAD_TOKEN_TYPE);
    expect!(act(CURRENT_PROCESS), OBJECT_TYPE_MISMATCH);

    // Wer sich vertreten lässt und sich dabei eingeschränkt hat, kommt an das eigene nicht heran, danach wieder schon.
    let mut limited = 0;
    let quality = [12u32, 2, 0];
    let mut attributes = Attributes::unnamed(false);
    attributes.quality = quality.as_ptr() as u64;
    expect!(NtFilterToken(own, 0, null(), null(), [1u64, place(&nobody), 0].as_ptr(), &mut limited), SUCCESS);
    expect!(NtDuplicateToken(limited, 0, &attributes, 0, 2, &mut new), SUCCESS);
    expect!(act(new), SUCCESS);
    let open = || create(r"\??\C:\Test\zeilen.txt", FILE_READ_DATA | SYNCHRONIZE, FILE_OPEN, FILE_SYNCHRONOUS_NONALERT);
    assert!(open().err() == Some(Status::ACCESS_DENIED));
    let mut found = 0;
    expect!(NtOpenThreadToken(CURRENT_THREAD, TOKEN_ALL, 0, &mut found), ACCESS_DENIED);
    // Einmal eingeschränkt, bleibt es das: Weitere Listen nehmen nur weg.
    let mut again = 0;
    expect!(NtFilterToken(limited, 0, null(), null(), [1u64, place(&users), 0].as_ptr(), &mut again), SUCCESS);
    expect!(NtClose(new), SUCCESS);
    expect!(NtDuplicateToken(again, 0, &attributes, 0, 2, &mut new), SUCCESS);
    expect!(act(new), SUCCESS);
    assert!(open().err() == Some(Status::ACCESS_DENIED));
    expect!(act(0), SUCCESS);
    expect!(NtClose(open().unwrap()), SUCCESS);
    expect!(NtOpenThreadToken(CURRENT_THREAD, TOKEN_ALL, 1, &mut found), NO_TOKEN);
    // Niemand kommt an unsere Dateien nicht heran, und wer eingeschränkt handelt, wird nicht zu niemand.
    expect!(NtImpersonateAnonymousToken(CURRENT_THREAD), SUCCESS);
    assert!(open().err() == Some(Status::ACCESS_DENIED));
    expect!(NtOpenThreadTokenEx(CURRENT_THREAD, TOKEN_QUERY, 1, 0, &mut found), SUCCESS);
    expect!(NtClose(found), SUCCESS);
    expect!(NtImpersonateAnonymousToken(CURRENT_THREAD), ACCESS_DENIED);
    expect!(act(new), SUCCESS);
    expect!(NtImpersonateAnonymousToken(CURRENT_THREAD), ACCESS_DENIED);
    assert!(open().err() == Some(Status::ACCESS_DENIED));
    expect!(act(0), SUCCESS);
    // Aus einem, das nur ausweist, wird kein stärkeres.
    let mut weak = 0;
    let identify = [12u32, 1, 0];
    attributes.quality = identify.as_ptr() as u64;
    expect!(NtDuplicateToken(own, 0, &attributes, 0, 2, &mut weak), SUCCESS);
    attributes.quality = quality.as_ptr() as u64;
    let mut stronger = 0;
    expect!(NtDuplicateToken(weak, 0, &attributes, 0, 2, &mut stronger), BAD_IMPERSONATION_LEVEL);
    expect!(NtDuplicateToken(weak, 0, null(), 0, 1, &mut stronger), BAD_IMPERSONATION_LEVEL);
    // Rechnen kann man mit ihm trotzdem, nur nicht mit einem, das für niemanden handelt.
    let (rights, mut set, mut room, mut found, mut answer) = (rights_for_all(FILE_READ_DATA), [0u8; 20], 20, 0, Status::SUCCESS);
    let mapping = [FILE_READ_DATA, FILE_WRITE_DATA, 0, FILE_ALL];
    let mut check = |rights: *const u8, token, access, mapping: *const [u32; 4], length: *mut u32| {
        let status = NtAccessCheck(rights, token, access, mapping, set.as_mut_ptr(), length, &mut found, &mut answer);
        (status, found, answer)
    };
    let here = rights.as_ptr().cast();
    assert!(check(here, weak, FILE_READ_DATA, &mapping, &mut room) == (Status::SUCCESS, FILE_READ_DATA, Status::SUCCESS));
    assert!(check(here, weak, FILE_WRITE_DATA, &mapping, &mut room) == (Status::SUCCESS, 0, Status::ACCESS_DENIED));
    assert!(check(here, own, 1, &mapping, &mut room).0 == Status::NO_IMPERSONATION_TOKEN);
    assert!(check(here, weak, GENERIC_ALL, &mapping, &mut room).0 == Status::GENERIC_NOT_MAPPED);
    assert!(check(KERNEL as *const u8, weak, 1, &mapping, &mut room).0 == Status::ACCESS_VIOLATION);
    assert!(check(here, weak, 1, KERNEL as *const [u32; 4], &mut room).0 == Status::ACCESS_VIOLATION);
    assert!(check(here, weak, 1, &mapping, KERNEL as *mut u32).0 == Status::ACCESS_VIOLATION);
    expect!(NtAccessCheck(here, weak, 1, &mapping, set.as_mut_ptr(), &mut room, KERNEL as *mut u32, &mut answer), ACCESS_VIOLATION);
    room = 19;
    expect!(NtAccessCheck(here, weak, 1, &mapping, set.as_mut_ptr(), &mut room, &mut found, &mut answer), BUFFER_TOO_SMALL);
    assert!(room == 20);
    expect!(act(weak), SUCCESS);
    assert!(open().err() == Some(Status::BAD_IMPERSONATION_LEVEL));
    expect!(act(0), SUCCESS);

    // Ein Kind mit weniger Rechten: Es läuft, und an unser Token kommt es so wenig wie wir an mehr.
    let mut low = 0;
    expect!(NtFilterToken(own, 1, [1u64, place(&admins), 0].as_ptr(), null(), null(), &mut low), SUCCESS);
    expect!(set_level(low, 0x1000), SUCCESS);
    let with = |token: u64| spawn("eingesperrt", &Spawn { token, ..Default::default() });
    assert!(with(weak).err() == Some(Status::BAD_TOKEN_TYPE));
    assert!(with(CURRENT_PROCESS).err() == Some(Status::OBJECT_TYPE_MISMATCH));
    assert!(end(with(low).unwrap()) == 51);
    for token in [own, new, limited, again, weak, low] {
        expect!(NtClose(token), SUCCESS);
    }
}
/// Fensterstationen und Desktops: falsche Zeiger und Arten, zu wenig Rechte, und nie mehr davon als erlaubt
unsafe fn places() {
    const NEW: u32 = PLACE_CREATE | PLACE_DESKTOP;
    let (first, line, lone) = (b"angriff".map(u16::from), b"a\\b".map(u16::from), [0xd800u16; 2]);
    let (name, line, lone, empty) = (Text::new(&first), Text::new(&line), Text::new(&lone), Text::new(&[]));
    let (mut desk, mut station, mut own, mut number, mut needed) = (0, 0, 0, 7, 0);
    expect!(NyuOpenPlace(KERNEL as *mut u64, MAXIMUM_ALLOWED, &name, NEW), ACCESS_VIOLATION);
    expect!(NyuOpenPlace(&mut desk, MAXIMUM_ALLOWED, KERNEL as *const Text, NEW), ACCESS_VIOLATION);
    expect!(NyuOpenPlace(&mut desk, MAXIMUM_ALLOWED, &name, 16), INVALID_PARAMETER);
    expect!(NyuOpenPlace(&mut desk, MAXIMUM_ALLOWED, &line, NEW), OBJECT_PATH_SYNTAX_BAD);
    expect!(NyuOpenPlace(&mut desk, MAXIMUM_ALLOWED, &lone, NEW), OBJECT_NAME_INVALID);
    expect!(NyuOpenPlace(&mut desk, MAXIMUM_ALLOWED, &empty, NEW), INVALID_HANDLE);
    expect!(NyuOpenPlace(&mut desk, MAXIMUM_ALLOWED, null(), PLACE_DESKTOP), INVALID_HANDLE);
    expect!(NyuOpenPlace(&mut desk, MAXIMUM_ALLOWED, &name, PLACE_DESKTOP), OBJECT_NAME_NOT_FOUND);
    expect!(NyuOpenPlace(&mut desk, MAXIMUM_ALLOWED, &name, NEW), SUCCESS);
    expect!(NyuQueryPlace(KERNEL as *mut u64, 0), ACCESS_VIOLATION);
    expect!(NyuQueryPlace(&mut own, 4), INVALID_HANDLE);
    expect!(NyuQueryPlace(null_mut(), 4), SUCCESS);
    expect!(NyuQueryPlace(&mut station, 0), SUCCESS);
    let mut other = 0;
    expect!(NyuOpenPlace(&mut other, MAXIMUM_ALLOWED, null(), PLACE_CREATE), SUCCESS);
    // Jede Art nur dort, wo sie hingehört
    expect!(NyuSetPlace(station, PLACE_DESKTOP, &mut number), OBJECT_TYPE_MISMATCH);
    expect!(NyuSetPlace(desk, 0, null_mut()), OBJECT_TYPE_MISMATCH);
    expect!(NyuSetPlace(desk, 1, null_mut()), INVALID_PARAMETER);
    expect!(NyuSetPlace(desk, PLACE_DESKTOP, KERNEL as *mut u32), ACCESS_VIOLATION);
    expect!(NyuClosePlace(station, PLACE_DESKTOP), OBJECT_TYPE_MISMATCH);
    expect!(NyuClosePlace(desk, 0), OBJECT_TYPE_MISMATCH);
    expect!(NyuClosePlace(station, 0), DEVICE_BUSY);
    expect!(NtUserGetObjectInformation(CURRENT_PROCESS, 1, first.as_ptr() as *mut u8, 0, null_mut()), INVALID_HANDLE);
    for handle in [station, desk] {
        expect!(NtClose(handle), INVALID_HANDLE);
        expect!(NtWaitForSingleObject(handle, 0, &0), ACCESS_DENIED);
        expect!(NtUserGetObjectInformation(handle, 2, KERNEL as *mut u8, 256, null_mut()), ACCESS_VIOLATION);
        expect!(NtUserGetObjectInformation(handle, 2, null_mut(), 0, KERNEL as *mut u32), ACCESS_VIOLATION);
        expect!(NtUserGetObjectInformation(handle, 2, null_mut(), 0, &mut needed), BUFFER_TOO_SMALL);
        assert!(needed == 16);
        // Verschieben mit Schließen der Quelle ist auch kein Weg.
        let mut copy = 0;
        expect!(NtDuplicateObject(CURRENT_PROCESS, handle, CURRENT_PROCESS, &mut copy, 0, 0, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE), SUCCESS);
        expect!(NtUserGetObjectInformation(handle, 2, null_mut(), 0, null_mut()), BUFFER_TOO_SMALL);
        expect!(NyuClosePlace(copy, if handle == desk { PLACE_DESKTOP } else { 0 }), SUCCESS);
    }
    expect!(NtUserBuildNameList(desk, null_mut(), 0, &mut needed), OBJECT_TYPE_MISMATCH);
    expect!(NtUserBuildNameList(station, KERNEL as *mut u16, 4096, null_mut()), ACCESS_VIOLATION);
    // Mit wenig Rechten: keine Namen, keine Desktops, keine Fenster
    let mut weak = [0; 2];
    expect!(NtDuplicateObject(CURRENT_PROCESS, station, CURRENT_PROCESS, &mut weak[0], 2, 0, 0), SUCCESS);
    expect!(NtDuplicateObject(CURRENT_PROCESS, desk, CURRENT_PROCESS, &mut weak[1], 1, 0, 0), SUCCESS);
    expect!(NtUserBuildNameList(weak[0], null_mut(), 0, &mut needed), ACCESS_DENIED);
    expect!(NyuSetPlace(weak[0], 0, null_mut()), SUCCESS);
    expect!(NyuOpenPlace(&mut own, MAXIMUM_ALLOWED, &name, NEW), ACCESS_DENIED);
    expect!(NyuSetPlace(station, 0, null_mut()), SUCCESS);
    expect!(NyuClosePlace(weak[0], 0), SUCCESS);
    expect!(NyuSetPlace(weak[1], PLACE_DESKTOP, &mut number), SUCCESS);
    assert!(number != 0);
    let mut window = 0;
    expect!(NtUserCreateWindowEx(&mut window, 0, &name, &[0, 0, 50, 50], 0, 5), ACCESS_DENIED);
    expect!(NyuClosePlace(weak[1], PLACE_DESKTOP), DEVICE_BUSY);
    // Ein Fenster dort kommt nicht nach vorn, und solange es da ist, bleibt der Thread.
    expect!(NyuSetPlace(desk, PLACE_DESKTOP, &mut number), SUCCESS);
    expect!(NyuClosePlace(weak[1], PLACE_DESKTOP), SUCCESS);
    expect!(NtUserCreateWindowEx(&mut window, 0, &name, &[0, 0, 200, 200], VISIBLE | CAPTION, 5), SUCCESS);
    let mut info = [0u32; INFO_WORDS];
    let _ = NtUserSetWindowPos(window, &[0; 4], SET_ACTIVE);
    expect!(NtUserGetDesktopInfo(&mut info), SUCCESS);
    assert!(info[5] == 0);
    expect!(NyuSetPlace(desk, PLACE_DESKTOP, &mut number), DEVICE_BUSY);
    expect!(NtUserDestroyWindow(window), SUCCESS);
    // Auf einer anderen Station gibt es keine Zwischenablage.
    expect!(NyuSetPlace(other, 0, null_mut()), SUCCESS);
    let mut units = [0u16; 4];
    expect!(NyuGetClipboard(units.as_mut_ptr(), 4, null_mut(), 0, null_mut()), ACCESS_DENIED);
    expect!(NyuOpenPlace(&mut own, 1, null(), PLACE_DESKTOP | PLACE_INPUT), ACCESS_DENIED);
    // Mehr als 256 Desktops gibt es je Station nicht. Danach ist wieder Platz.
    let (mut many, mut count) = ([0; 300], 0);
    for at in 0..300u16 {
        let name = [0x4e00 + at];
        let mut handle = 0;
        match NyuOpenPlace(&mut handle, MAXIMUM_ALLOWED, &Text::new(&name), NEW) {
            Status::SUCCESS => {
                many[count] = handle;
                count += 1;
            }
            Status::INSUFFICIENT_RESOURCES => break,
            other => panic!("{other:?}"),
        }
    }
    assert!(count > 200 && count <= 256, "{count}");
    for &handle in &many[..count] {
        expect!(NyuClosePlace(handle, PLACE_DESKTOP), SUCCESS);
    }
    expect!(NyuOpenPlace(&mut own, MAXIMUM_ALLOWED, &name, NEW), SUCCESS);
    expect!(NyuSetPlace(station, 0, null_mut()), SUCCESS);
    expect!(NyuClosePlace(own, PLACE_DESKTOP), SUCCESS);
    expect!(NyuClosePlace(other, 0), SUCCESS);
    // Zurück auf den ersten
    expect!(NyuOpenPlace(&mut own, MAXIMUM_ALLOWED, &Text::new(&b"default".map(u16::from)), PLACE_DESKTOP), SUCCESS);
    expect!(NyuSetPlace(own, PLACE_DESKTOP, &mut number), SUCCESS);
    assert!(number == 0);
    expect!(NyuClosePlace(desk, PLACE_DESKTOP), SUCCESS);
    expect!(NyuOpenPlace(&mut desk, MAXIMUM_ALLOWED, &name, PLACE_DESKTOP), OBJECT_NAME_NOT_FOUND);
}
/// Speicher anderer Prozesse: Nur mit dem passenden Recht, nie über Grenzen, und nie doppelt so viel wie erlaubt.
unsafe fn foreign_memory(end: impl Fn([u64; 2]) -> u64) {
    const PAGES: u64 = 3;
    let new = spawn("ausgang 3", &Spawn { flags: [0, THREAD_CREATE_SUSPENDED], ..Default::default() }).unwrap();
    let other = new[0];
    let (mut base, mut size, mut old, mut done) = (0, PAGES * 4096, 0, 0);
    expect!(NtAllocateVirtualMemory(other, &mut base, 0, &mut size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE), SUCCESS);
    let (mut buffer, from) = ([7u8; 64], [9u8; 64]);
    let (to, count) = (buffer.as_mut_ptr(), &raw mut done);
    // Zeiger in den Kernel, am Rand und mit Überlauf, auf beiden Seiten
    for bad in [KERNEL, u64::MAX - 8, 0x7fff_ffff_0000 - 8, 0x7fff_ffff_ffff] {
        expect!(NtReadVirtualMemory(other, bad, to, 64, count), ACCESS_VIOLATION);
        expect!(NtReadVirtualMemory(other, base, bad as *mut u8, 64, count), ACCESS_VIOLATION);
        expect!(NtWriteVirtualMemory(other, bad, from.as_ptr(), 64, count), ACCESS_VIOLATION);
        expect!(NtWriteVirtualMemory(other, base, bad as *const u8, 64, count), ACCESS_VIOLATION);
        expect!(NtReadVirtualMemory(CURRENT_PROCESS, bad, to, 64, count), ACCESS_VIOLATION);
    }
    expect!(NtReadVirtualMemory(other, base, to, 64, KERNEL as *mut u64), ACCESS_VIOLATION);
    expect!(NtReadVirtualMemory(other, base, to, u64::MAX, count), ACCESS_VIOLATION);
    expect!(NtReadVirtualMemory(new[1], base, to, 8, count), OBJECT_TYPE_MISMATCH);
    buffer = [7; 64];
    // Mitten drin ist Schluss: Es zählt genau, was ankam.
    let last = base + PAGES * 4096 - 10;
    expect!(NtWriteVirtualMemory(other, last, from.as_ptr(), 64, count), PARTIAL_COPY);
    assert!(done == 10);
    expect!(NtReadVirtualMemory(other, last, to, 64, count), PARTIAL_COPY);
    assert!(done == 0 && buffer == [7; 64]);
    expect!(NtReadVirtualMemory(other, last, to, 10, count), SUCCESS);
    assert!(done == 10 && buffer[..10] == [9; 10] && buffer[10..] == [7; 54]);
    // Mehr, als auf einmal durch den Kernel passt, und beides nicht an einer Seite ausgerichtet
    const LONG: u64 = 200_003;
    let (mut mine, mut theirs, mut long) = (0, 0, 2 * LONG + 8192);
    expect!(NtAllocateVirtualMemory(CURRENT_PROCESS, &mut mine, 0, &mut long, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE), SUCCESS);
    expect!(NtAllocateVirtualMemory(other, &mut theirs, 0, &mut long, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE), SUCCESS);
    let [first, second] = [3, LONG + 5].map(|at| core::slice::from_raw_parts_mut((mine + at) as *mut u8, LONG as usize));
    first.iter_mut().enumerate().for_each(|(i, byte)| *byte = (i * 7 + i / 251) as u8);
    expect!(NtWriteVirtualMemory(other, theirs + 4091, first.as_ptr(), LONG, count), SUCCESS);
    assert!(done == LONG);
    expect!(NtReadVirtualMemory(other, theirs + 4091, second.as_mut_ptr(), LONG, count), SUCCESS);
    assert!(done == LONG && first == second);
    long = 0;
    expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut mine, &mut long, MEM_RELEASE), SUCCESS);

    // Schreibschutz gilt auch von außen. Code nimmt etwas an, wird dabei aber nie beschreibbar.
    let guard = |rights: u32| {
        let (mut at, mut size, mut old) = (base, 4096, 0);
        expect!(NtProtectVirtualMemory(other, &mut at, &mut size, rights, &mut old), SUCCESS);
        let mut about = [0u64; 6];
        expect!(NtQueryVirtualMemory(other, base, 0, &mut about, 48, null_mut()), SUCCESS);
        assert!((about[4] >> 32) as u32 == rights);
    };
    for (rights, read, write) in [(PAGE_READONLY, true, false), (PAGE_NOACCESS, false, false), (PAGE_EXECUTE_READ, true, true), (PAGE_READWRITE, true, true),
        (PAGE_EXECUTE_READWRITE, true, true)] {
        guard(rights);
        let answer = |good| if good { Status::SUCCESS } else { Status::PARTIAL_COPY };
        assert!(NtReadVirtualMemory(other, base, to, 8, count) == answer(read) && done == if read { 8 } else { 0 });
        assert!(NtWriteVirtualMemory(other, base, from.as_ptr(), 8, count) == answer(write) && done == if write { 8 } else { 0 });
        guard(rights);
    }
    // Nur mit dem Recht dazu, und ein Handle verrät nicht mehr, als es darf.
    for access in [PROCESS_VM_READ, PROCESS_VM_WRITE, PROCESS_VM_OPERATION, PROCESS_CREATE_THREAD, PROCESS_QUERY_LIMITED, PROCESS_TERMINATE] {
        let mut weak = 0;
        expect!(NtDuplicateObject(CURRENT_PROCESS, other, CURRENT_PROCESS, &mut weak, access, 0, 0), SUCCESS);
        let answer = |good| if good { Status::SUCCESS } else { Status::ACCESS_DENIED };
        assert!(NtReadVirtualMemory(weak, base, to, 8, count) == answer(access == PROCESS_VM_READ));
        assert!(NtWriteVirtualMemory(weak, base, from.as_ptr(), 8, count) == answer(access == PROCESS_VM_WRITE));
        guard(PAGE_EXECUTE_READ);
        assert!(NtWriteVirtualMemory(weak, base, from.as_ptr(), 8, count) == if access == PROCESS_VM_WRITE { Status::PARTIAL_COPY } else { Status::ACCESS_DENIED });
        guard(PAGE_READWRITE);
        // Dieses Programm kommt aus dem Kernel und hat keine Datei, an der man das Kind als dasselbe erkennt.
        let mut about = [0u64; 6];
        let looked = NtQueryVirtualMemory(weak, base, 0, &mut about, 48, null_mut());
        assert!(looked == answer(false), "Recht {access:#x}: {looked:?}");
        let mut thread = 0;
        if access != PROCESS_CREATE_THREAD {
            expect!(NtCreateThreadEx(&mut thread, THREAD_ALL, 0, weak, brief, 0, 1, 0, 0, 65536, 0), ACCESS_DENIED);
        }
        expect!(NtClose(weak), SUCCESS);
    }

    // Gesperrter eigener Speicher ist auch für den Kernel zu, behält aber seinen Inhalt.
    let (mut own, mut size) = (0, 8192);
    expect!(NtAllocateVirtualMemory(CURRENT_PROCESS, &mut own, 0, &mut size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE), SUCCESS);
    (own as *mut u64).write_volatile(0x1234);
    let mut set = |rights: u32| assert!(NtProtectVirtualMemory(CURRENT_PROCESS, &mut own.clone(), &mut 4096, rights, &mut old) == Status::SUCCESS);
    set(PAGE_NOACCESS);
    expect!(NtReadVirtualMemory(CURRENT_PROCESS, own, to, 8, count), PARTIAL_COPY);
    expect!(NtReadVirtualMemory(other, base, own as *mut u8, 8, count), PARTIAL_COPY);
    expect!(NtQueryPerformanceCounter(own as *mut u64, null_mut()), ACCESS_VIOLATION);
    set(PAGE_READONLY);
    assert!((own as *const u64).read_volatile() == 0x1234);
    set(PAGE_NOACCESS);
    size = 4096;
    expect!(NtAllocateVirtualMemory(CURRENT_PROCESS, &mut own.clone(), 0, &mut size, MEM_COMMIT, PAGE_READWRITE), SUCCESS);
    assert!((own as *const u64).read_volatile() == 0x1234);
    set(PAGE_NOACCESS);
    // Das Kind endet, während dort noch alles liegt, wir geben den gesperrten Speicher frei.
    size = 0;
    expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut own, &mut size, MEM_RELEASE), SUCCESS);
    guard(PAGE_NOACCESS);
    let mut keep = 0;
    expect!(NtDuplicateObject(CURRENT_PROCESS, other, CURRENT_PROCESS, &mut keep, 0, 0, DUPLICATE_SAME_ACCESS), SUCCESS);
    expect!(NtResumeThread(new[1], null_mut()), SUCCESS);
    assert!(end(new) == 3);
    expect!(NtReadVirtualMemory(keep, base, to, 8, count), PARTIAL_COPY);
    expect!(NtWriteVirtualMemory(keep, base, from.as_ptr(), 8, count), PROCESS_IS_TERMINATING);
    expect!(NtClose(keep), SUCCESS);
}
/// Greift auf einem bestimmten Weg in ein anderes Programm ein und wartet dann.
unsafe fn interfere(way: u64) {
    let other = spawn("", &Spawn { image: r"\??\C:\Programme\pruefung.exe", flags: [0, THREAD_CREATE_SUSPENDED], ..Default::default() }).unwrap();
    let mut basic = [0u64; 6];
    expect!(NtQueryInformationProcess(other[0], PROCESS_BASIC_INFORMATION, basic.as_mut_ptr(), 48, null_mut()), SUCCESS);
    let (block, mut value, mut base, mut size) = (basic[1], 0u64, 0, 4096);
    match way {
        0 => {}
        1 => { expect!(NtReadVirtualMemory(other[0], block, (&raw mut value).cast(), 8, null_mut()), SUCCESS); }
        2 => { expect!(NtWriteVirtualMemory(other[0], block, (&raw const value).cast(), 1, null_mut()), SUCCESS); }
        3 => { expect!(NtAllocateVirtualMemory(other[0], &mut base, 0, &mut size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE), SUCCESS); }
        4 => {
            // Er läuft nie los. Die Stelle liegt weit vorn, damit es sie auch in einem 32-Bit-Programm gibt.
            let entry = core::mem::transmute::<usize, nt::ThreadEntry>(0x1_0000);
            expect!(NtCreateThreadEx(&mut value, THREAD_ALL, 0, other[0], entry, 0, 1, 0, 0, 65536, 0), SUCCESS);
        }
        // Ein Handle von dort holen. Ob es eines gibt, ist egal.
        _ => { NtDuplicateObject(other[0], 4, CURRENT_PROCESS, &mut value, 0, 0, DUPLICATE_SAME_ACCESS); }
    }
    // Zeichen für den Test: Jetzt ist es geschehen.
    expect!(NtSetInformationProcess(other[0], nt::system::PROCESS_PRIORITY_CLASS, [0u8, 1].as_ptr().cast(), 2), SUCCESS);
    wait_forever();
}
/// Läuft auf niedriger Stufe: Was es an sich ändern darf, und was es nirgends darf
unsafe fn confined() -> u32 {
    let (mut own, mut new) = (0, 0);
    expect!(NtOpenProcessToken(CURRENT_PROCESS, TOKEN_ALL, &mut own), SUCCESS);
    let sid = [0x101u32, 0x1000_0000, 0x2000];
    expect!(NtSetInformationToken(own, TOKEN_INTEGRITY, [sid.as_ptr() as u64, 0x20].as_ptr().cast(), 16), PRIVILEGE_NOT_HELD);
    // Schreiben geht nirgends, auch nicht im eigenen Ordner, lesen schon.
    assert!(create(r"\??\C:\Benutzer\Nutzer\zz", FILE_WRITE_DATA | SYNCHRONIZE, FILE_OPEN_IF, FILE_SYNCHRONOUS_NONALERT).err() == Some(Status::ACCESS_DENIED));
    NtClose(create(r"\??\C:\Test\zeilen.txt", FILE_READ_DATA | SYNCHRONIZE, FILE_OPEN, FILE_SYNCHRONOUS_NONALERT).unwrap());
    // Einstellungen, Abmelden und mehr Rechte
    expect!(NyuSetScale(125), ACCESS_DENIED);
    expect!(NyuSetTint(0), ACCESS_DENIED);
    expect!(NyuSetOption(0, 0), ACCESS_DENIED);
    for action in [NOTIFY_SHOW, NOTIFY_MUTE, NOTIFY_QUIET] {
        expect!(NyuNotify(action, 1, 0, 0, null(), null()), ACCESS_DENIED);
    }
    expect!(NyuTray(TRAY_SET, 1, 1, 0, 0, null(), null(), null_mut()), ACCESS_DENIED);
    expect!(NyuEndSession(0), ACCESS_DENIED);
    expect!(NyuControlSound(0, sound::SOUND_LOUD, 0), ACCESS_DENIED);
    expect!(NyuChangeFirewall(null(), 0, 0), ACCESS_DENIED);
    for action in 0..4 {
        expect!(NyuChangePackage(action, b"x".as_ptr(), 1), ACCESS_DENIED);
    }
    history_closed();
    hot_keys(true);
    // Der, der es gestartet hat: höchstens ansehen
    let mut basic = [0u64; 6];
    expect!(NtQueryInformationProcess(CURRENT_PROCESS, PROCESS_BASIC_INFORMATION, basic.as_mut_ptr(), 48, null_mut()), SUCCESS);
    let nothing = Attributes::unnamed(false);
    for access in [PROCESS_TERMINATE, PROCESS_SUSPEND_RESUME, PROCESS_SET_INFORMATION, PROCESS_VM_READ, PROCESS_VM_WRITE, PROCESS_DUP_HANDLE, PROCESS_ALL] {
        expect!(NtOpenProcess(&mut new, access, &nothing, &[basic[5], 0]), ACCESS_DENIED);
    }
    let mut parent = 0;
    if NtOpenProcess(&mut parent, PROCESS_QUERY_LIMITED, &nothing, &[basic[5], 0]) == Status::SUCCESS {
        for access in [TOKEN_DUPLICATE, TOKEN_ASSIGN_PRIMARY, TOKEN_ADJUST_DEFAULT, TOKEN_ALL] {
            expect!(NtOpenProcessToken(parent, access, &mut new), ACCESS_DENIED);
        }
    }
    // Eigene Desktops legt es nicht an, und am gemeinsamen sieht es sich nur um.
    let name = Text::new(&['z' as u16; 3]);
    for flags in [PLACE_CREATE, PLACE_CREATE | PLACE_DESKTOP] {
        expect!(NyuOpenPlace(&mut new, MAXIMUM_ALLOWED, &name, flags), ACCESS_DENIED);
    }
    expect!(NyuOpenPlace(&mut new, DESKTOP_CREATE_WINDOW, null(), PLACE_DESKTOP | PLACE_INPUT), ACCESS_DENIED);
    expect!(NyuQueryPlace(&mut new, 0), SUCCESS);
    let mut stronger = 0;
    expect!(NtDuplicateObject(CURRENT_PROCESS, new, CURRENT_PROCESS, &mut stronger, STATION_CREATE_DESKTOP, 0, 0), ACCESS_DENIED);
    // Ein Kind davon ist genauso eingesperrt.
    let child = spawn("ausgang 3", &Spawn::default()).unwrap();
    let mut token = 0;
    expect!(NtOpenProcessToken(child[0], TOKEN_QUERY, &mut token), SUCCESS);
    let (mut data, mut size) = ([0u64; 4], 0);
    expect!(NtQueryInformationToken(token, TOKEN_INTEGRITY, data.as_mut_ptr().cast(), 32, &mut size), SUCCESS);
    assert!(data[3] as u32 == 0x1000);
    51
}
/// Kennung eines Containers, die Fähigkeit für das Netz nach draußen und eine, die nichts bedeutet
static CONTAINER: [u32; 10] = [0x801, 0x0f00_0000, 2, 1, 2, 3, 4, 5, 6, 7];
/// Ein Eintrag wie in `TOKEN_PRIVILEGES`: eines, das jeder hat, eingeschaltet
static PRIVILEGES: [u32; 4] = [1, SE_CHANGE_NOTIFY, 0, 2];
static ABILITY: [u32; 4] = [0x201, 0x0f00_0000, 3, 1];
static OTHER: [u32; 4] = [0x201, 0x0f00_0000, 3, 77];
unsafe fn low_box(token: u64, container: u64, count: u32, list: u64) -> Result<u64, Status> {
    let mut new = 0;
    match NtCreateLowBoxToken(&mut new, token, TOKEN_ALL, null(), container as *const u8, count, list as *const [u64; 2], 0, null()) {
        Status::SUCCESS => Ok(new),
        error => Err(error),
    }
}
/// AppContainer von außen: falsche Zeiger und Kennungen, dann Kinder, die herauswollen
unsafe fn containers(end: impl Fn([u64; 2]) -> u64) {
    let (mut own, mut new) = (0, 0);
    expect!(NtOpenProcessToken(CURRENT_PROCESS, TOKEN_ALL, &mut own), SUCCESS);
    let (home, net, other) = (CONTAINER.as_ptr() as u64, ABILITY.as_ptr() as u64, OTHER.as_ptr() as u64);
    let level = [0x101u32, 0x1000_0000, 0x4000];
    let general = [0x201u32, 0x0f00_0000, 2, 1];
    let one = |sid: u64, flags: u64| [[sid, flags]; 2];
    for (container, count, list, wanted) in [(0, 0, 0, Status::ACCESS_VIOLATION), (KERNEL, 0, 0, Status::ACCESS_VIOLATION), (home + 1, 0, 0, Status::DATATYPE_MISALIGNMENT),
        (level.as_ptr() as u64, 0, 0, Status::INVALID_PARAMETER), (general.as_ptr() as u64, 0, 0, Status::INVALID_PARAMETER), (net, 0, 0, Status::INVALID_PARAMETER),
        (home, 1, 0, Status::ACCESS_VIOLATION), (home, 1, KERNEL, Status::ACCESS_VIOLATION), (home, u32::MAX, 0, Status::INVALID_PARAMETER),
        (home, 1, one(KERNEL, 4).as_ptr() as u64, Status::ACCESS_VIOLATION), (home, 1, one(home, 4).as_ptr() as u64, Status::INVALID_PARAMETER),
        (home, 1, one(level.as_ptr() as u64, 4).as_ptr() as u64, Status::INVALID_PARAMETER), (home, 1, one(net, 0).as_ptr() as u64, Status::INVALID_PARAMETER),
        (home, 2, one(net, 4).as_ptr() as u64, Status::INVALID_PARAMETER)] {
        assert!(low_box(own, container, count, list) == Err(wanted), "{container:x} {count} {wanted:?}: {:?}", low_box(own, container, count, list));
    }
    assert!(low_box(CURRENT_PROCESS, home, 0, 0) == Err(Status::OBJECT_TYPE_MISMATCH));
    expect!(NtCreateLowBoxToken(KERNEL as *mut u64, own, TOKEN_ALL, null(), home as *const u8, 0, null(), 0, null()), ACCESS_VIOLATION);
    expect!(NtCreateLowBoxToken(&mut new, own, TOKEN_ALL, null(), home as *const u8, 0, null(), 1, null()), INVALID_PARAMETER);
    let outside = new_event("draussen", 0).unwrap();
    // 0: ohne Fähigkeit, 1: mit Netz, 2: mit einer, die nichts erlaubt
    for (number, list) in [("container 0", null()), ("container 1", one(net, 4).as_ptr()), ("container 2", one(other, 4).as_ptr())] {
        let token = low_box(own, home, u32::from(!list.is_null()), list as u64).unwrap();
        let code = end(spawn(number, &Spawn { token, ..Default::default() }).unwrap());
        assert!(code == 52, "{number}: {code:x}");
        expect!(NtClose(token), SUCCESS);
    }
    for handle in [outside, own] {
        expect!(NtClose(handle), SUCCESS);
    }
}
/// Steckt in einem Container und will heraus.
unsafe fn contained(number: u64) -> u32 {
    use net::*;
    let (mut own, mut new) = (0, 0);
    expect!(NtOpenProcessToken(CURRENT_PROCESS, TOKEN_ALL, &mut own), SUCCESS);
    let inside = |token: u64| {
        let (mut yes, mut size) = (0u32, 0);
        expect!(NtQueryInformationToken(token, TOKEN_IS_APP_CONTAINER, (&raw mut yes).cast(), 4, &mut size), SUCCESS);
        yes == 1
    };
    assert!(inside(own));
    // Kopien und weiter eingeschränkte bleiben drin, ein anderer Container geht nicht, höher auch nicht.
    expect!(NtDuplicateToken(own, 0, null(), 0, 1, &mut new), SUCCESS);
    assert!(inside(new));
    expect!(NtFilterToken(own, 0, null(), null(), null(), &mut new), SUCCESS);
    assert!(inside(new));
    let mut sibling = CONTAINER;
    sibling[9] += 1;
    for (container, count) in [(&sibling, 0), (&CONTAINER, 0), (&CONTAINER, 1)] {
        let found = low_box(own, container.as_ptr() as u64, count, [ABILITY.as_ptr() as u64, 4].as_ptr() as u64);
        // Genau der, in dem es schon steckt: Wie bei Windows geht das gut, aber heraus kommt nichts.
        if container == &CONTAINER && u64::from(count) == number {
            assert!(found == Ok(0), "{number}: {found:?}");
        } else {
            assert!(found.is_err(), "{number} {count}: {found:?}");
        }
    }
    let medium = [0x101u32, 0x1000_0000, 0x2000];
    expect!(NtSetInformationToken(own, TOKEN_INTEGRITY, [medium.as_ptr() as u64, 0x20].as_ptr().cast(), 16), PRIVILEGE_NOT_HELD);
    // Dateien: Das System liest es, den Benutzer nicht, und ändern kann es nichts. Auch Rechte ändern oder übernehmen geht nicht.
    let open = |path, access, how| create(path, access | SYNCHRONIZE, how, FILE_SYNCHRONOUS_NONALERT).err();
    assert!(open(r"\??\C:\Windows\System32\kernel32.dll", FILE_READ_DATA, FILE_OPEN).is_none());
    for (path, access, how) in [(r"\??\C:\Test\zeilen.txt", FILE_READ_DATA, FILE_OPEN), (r"\??\C:\Test\zeilen.txt", WRITE_DAC, FILE_OPEN),
        (r"\??\C:\Test\zeilen.txt", WRITE_OWNER, FILE_OPEN), (r"\??\C:\Benutzer\Nutzer\zc", FILE_WRITE_DATA, FILE_OPEN_IF),
        (r"\??\C:\Benutzer\Nutzer", WRITE_DAC, FILE_OPEN), (r"\??\C:\Windows\System32\kernel32.dll", FILE_WRITE_DATA, FILE_OPEN),
        (r"\??\C:\Windows\zc", FILE_WRITE_DATA, FILE_OPEN_IF)] {
        assert!(open(path, access, how) == Some(Status::ACCESS_DENIED), "{path} {access:x}");
    }
    // Der, der es gestartet hat, ist gar nicht zu sehen.
    let mut basic = [0u64; 6];
    expect!(NtQueryInformationProcess(CURRENT_PROCESS, PROCESS_BASIC_INFORMATION, basic.as_mut_ptr(), 48, null_mut()), SUCCESS);
    for access in [PROCESS_QUERY_LIMITED, PROCESS_TERMINATE, PROCESS_VM_READ, PROCESS_DUP_HANDLE, PROCESS_ALL] {
        expect!(NtOpenProcess(&mut new, access, &Attributes::unnamed(false), &[basic[5], 0]), ACCESS_DENIED);
    }
    // Namen von draußen bleiben zu, der eigene gleiche ist ein anderer.
    assert!(open_event("draussen") == Err(Status::ACCESS_DENIED));
    let event = new_event("draussen", 0).unwrap();
    expect!(NtSetEvent(event, null_mut()), SUCCESS);
    // Einstellungen und mehr Rechte
    expect!(NyuSetScale(125), ACCESS_DENIED);
    expect!(NyuSetOption(0, 0), ACCESS_DENIED);
    for action in [NOTIFY_SHOW, NOTIFY_MUTE, NOTIFY_QUIET] {
        expect!(NyuNotify(action, 1, 0, 0, null(), null()), ACCESS_DENIED);
    }
    expect!(NyuTray(TRAY_SET, 1, 1, 0, 0, null(), null(), null_mut()), ACCESS_DENIED);
    expect!(NyuEndSession(0), ACCESS_DENIED);
    expect!(NyuControlSound(0, sound::SOUND_LOUD, 0), ACCESS_DENIED);
    expect!(NyuChangeFirewall(null(), 0, 0), ACCESS_DENIED);
    for action in 0..4 {
        expect!(NyuChangePackage(action, b"x".as_ptr(), 1), ACCESS_DENIED);
    }
    history_closed();
    hot_keys(true);
    assert!(spawn("ausgang 3", &Spawn { kind: PS_ATTRIBUTE_ELEVATED, ..Default::default() }).is_err());
    // Netz: ohne die Fähigkeit gar nichts, den eigenen Rechner und Lauschen auch mit ihr nicht. Einen Weg nach draußen gibt es im Test nicht.
    let far = SocketAddress::v4(0xc000_0201, 80);
    let wanted = if number == 1 { Status::NETWORK_UNREACHABLE } else { Status::ACCESS_DENIED };
    for kind in [0, SOCKET_STREAM] {
        let mut socket = 0;
        expect!(NyuCreateSocket(&mut socket, kind), SUCCESS);
        let found = NyuControlSocket(socket, SOCKET_CONNECT, &far, 0);
        assert!(found == wanted, "Netz {number} {kind}: {found:?}");
        for near in [SocketAddress::v4(0x7f00_0001, 9), SocketAddress { ip: 1u128.to_be_bytes(), port: 9, zone: 0 }] {
            assert!(NyuControlSocket(socket, SOCKET_CONNECT, &near, 0) != Status::SUCCESS);
            let mut sent = 0;
            assert!(NyuSendSocket(socket, [7u8; 4].as_ptr(), 4, &near, &mut sent) != Status::SUCCESS);
        }
        if kind == SOCKET_STREAM {
            assert!(NyuControlSocket(socket, SOCKET_BIND, &SocketAddress::v4(0, 4321), 0) != Status::SUCCESS
                || NyuControlSocket(socket, SOCKET_LISTEN, null(), 1) == Status::ACCESS_DENIED);
        }
        expect!(NtClose(socket), SUCCESS);
    }
    // Ein Kind davon steckt im selben. Starten kann es nur, was es auch lesen darf.
    assert!(spawn("ausgang 3", &Spawn::default()) == Err(Status::ACCESS_DENIED));
    let image = r"\??\C:\Windows\System32\cmd.exe";
    let child = spawn("", &Spawn { image, flags: [0, THREAD_CREATE_SUSPENDED], ..Default::default() }).unwrap();
    let mut token = 0;
    expect!(NtOpenProcessToken(child[0], TOKEN_QUERY, &mut token), SUCCESS);
    assert!(inside(token));
    expect!(NtTerminateProcess(child[0], Status(3)), SUCCESS);
    52
}
/// Jobs: Aus ihnen kommt niemand heraus, und wer nur zusehen darf, ändert nichts.
unsafe fn jobs(end: impl Fn([u64; 2]) -> u64) {
    let sleeping = || spawn("ausgang 3", &Spawn { flags: [0, THREAD_CREATE_SUSPENDED], ..Default::default() }).unwrap();
    let limit = |job, flags: u64, active: u64, memory: u64| {
        let mut limits = [0u64; 18];
        (limits[2], limits[5], limits[14]) = (flags, active, memory);
        NtSetInformationJobObject(job, EXTENDED_LIMITS, limits.as_ptr().cast(), 144)
    };
    let (mut job, mut other) = (0, 0);
    expect!(NtCreateJobObject(KERNEL as *mut u64, JOB_ALL, null()), ACCESS_VIOLATION);
    expect!(NtCreateJobObject(&mut job, JOB_ALL, KERNEL as *const Attributes), ACCESS_VIOLATION);
    expect!(NtCreateJobObject(&mut job, JOB_ALL, null()), SUCCESS);
    expect!(NtCreateJobObject(&mut other, JOB_ALL, null()), SUCCESS);

    // Falsche Handles und Zeiger
    let mut data = [0u64; 18];
    let place = data.as_mut_ptr().cast::<u8>();
    expect!(NtAssignProcessToJobObject(CURRENT_PROCESS, CURRENT_PROCESS), OBJECT_TYPE_MISMATCH);
    expect!(NtAssignProcessToJobObject(job, job), OBJECT_TYPE_MISMATCH);
    expect!(NtTerminateJobObject(0x7_fff0, Status(1)), INVALID_HANDLE);
    expect!(NtQueryInformationJobObject(job, EXTENDED_LIMITS, KERNEL as *mut u8, 144, null_mut()), ACCESS_VIOLATION);
    expect!(NtQueryInformationJobObject(job, PROCESS_LIST, place, 15, null_mut()), INFO_LENGTH_MISMATCH);
    expect!(NtSetInformationJobObject(job, EXTENDED_LIMITS, DIRECT as *const u8, 144), ACCESS_VIOLATION);
    expect!(NtSetInformationJobObject(job, SURFACE, (&raw const data).cast(), 144), INFO_LENGTH_MISMATCH);
    // Ein Port, der keiner ist
    place.cast::<u64>().add(1).write(other);
    expect!(NtSetInformationJobObject(job, PORT, place, 16), OBJECT_TYPE_MISMATCH);
    // Ohne eigenen Job gibt es auch keinen zu befragen.
    expect!(NtQueryInformationJobObject(0, SURFACE, place, 4, null_mut()), ACCESS_DENIED);

    // Wer nur zusehen darf
    let mut seen = 0;
    expect!(NtDuplicateObject(CURRENT_PROCESS, job, CURRENT_PROCESS, &mut seen, JOB_QUERY, 0, 0), SUCCESS);
    let child = sleeping();
    expect!(NtAssignProcessToJobObject(seen, child[0]), ACCESS_DENIED);
    expect!(NtTerminateJobObject(seen, Status(1)), ACCESS_DENIED);
    expect!(limit(seen, 0, 0, 0), ACCESS_DENIED);
    let mut weak = 0;
    expect!(NtDuplicateObject(CURRENT_PROCESS, child[0], CURRENT_PROCESS, &mut weak, PROCESS_QUERY_LIMITED, 0, 0), SUCCESS);
    expect!(NtAssignProcessToJobObject(job, weak), ACCESS_DENIED);
    expect!(NtIsProcessInJob(weak, seen), PROCESS_NOT_IN_JOB);
    NtClose(weak);

    // Einmal darin, bleibt es dabei. In einen Job mit anderen Prozessen kommt er nicht auch noch.
    expect!(NtAssignProcessToJobObject(job, child[0]), SUCCESS);
    let stranger = sleeping();
    expect!(NtAssignProcessToJobObject(other, stranger[0]), SUCCESS);
    expect!(NtAssignProcessToJobObject(other, child[0]), ACCESS_DENIED);
    expect!(NtIsProcessInJob(child[0], other), PROCESS_NOT_IN_JOB);
    expect!(NtIsProcessInJob(child[0], seen), PROCESS_IN_JOB);
    expect!(NtTerminateJobObject(other, Status(5)), SUCCESS);
    assert!(end(stranger) == 5);
    // Ist der letzte Zugang zu, ist er am Ende. Der zweite zählt bis dahin mit.
    expect!(limit(job, KILL_ON_CLOSE.into(), 0, 0), SUCCESS);
    expect!(NtClose(job), SUCCESS);
    expect!(NtWaitForSingleObject(child[0], 0, &-100_000), TIMEOUT);
    expect!(NtClose(seen), SUCCESS);
    assert!(end(child) == 0);

    // Tief verschachtelt: Irgendwann ist Schluss, und nichts läuft im Kreis.
    let child = sleeping();
    let mut nested = [0u64; 80];
    let depth = nested.iter_mut().position(|job| {
        NtCreateJobObject(job, JOB_ALL, null());
        NtAssignProcessToJobObject(*job, child[0]) != Status::SUCCESS
    });
    assert!(depth == Some(64), "{depth:?}");
    for job in nested[..64].iter().rev() {
        expect!(NtAssignProcessToJobObject(*job, child[0]), SUCCESS);
    }
    expect!(NtTerminateJobObject(nested[0], Status(6)), SUCCESS);
    assert!(end(child) == 6);
    for job in nested.into_iter().filter(|&job| job != 0) {
        expect!(NtClose(job), SUCCESS);
    }
    NtClose(other);
}
unsafe fn rule(policy: u32, flags: u32) -> Status {
    NtSetInformationProcess(CURRENT_PROCESS, PROCESS_MITIGATION_POLICY, [policy, flags].as_ptr().cast(), 8)
}
/// Lädt eine Datei als Bibliothek.
unsafe fn load(path: &str) -> Result<u64, Status> {
    let file = create(path, GENERIC_READ | SYNCHRONIZE, FILE_OPEN, FILE_SYNCHRONOUS_NONALERT)?;
    let mut section = 0;
    // Wer nur Bibliotheken des Systems darf, scheitert mit anderen schon hier.
    let made = NtCreateSection(&mut section, SECTION_MAP_READ, null(), null(), PAGE_READONLY, SEC_IMAGE, file);
    expect!(NtClose(file), SUCCESS);
    if made != Status::SUCCESS {
        return Err(made);
    }
    let (mut base, mut size) = (0, 0);
    let status = NtMapViewOfSection(section, CURRENT_PROCESS, &mut base, 0, 0, null_mut(), &mut size, 2, 0, PAGE_READONLY);
    // Zum Laden ist er offen, nicht zum Nachsehen.
    expect!(NtQuerySection(section, 0, &mut [0; 3], 24, null_mut()), ACCESS_DENIED);
    expect!(NtClose(section), SUCCESS);
    if status == Status::SUCCESS { Ok(base) } else { Err(status) }
}
/// Schutzregeln von außen: falsche Angaben, und dass sie im neuen Programm wirklich gelten
unsafe fn policies(end: impl Fn([u64; 2]) -> u64) {
    let with = |kind, size, value| Spawn { extra: [kind, size, value], ..Default::default() };
    for value in [[8u64, 0], [1 << 4, 0], [4 << 36, 0], [15 << 28, 0], [1 << 40, 0], [0, 1], [0, 1 << 8], [0, 1 << 24], [0, 3 << 56], [0, 1 << 60], [u64::MAX; 2]] {
        assert!(spawn("ausgang 3", &with(PS_ATTRIBUTE_MITIGATION, 16, value.as_ptr() as u64)).err() == Some(Status::INVALID_PARAMETER), "{value:x?}");
    }
    for (kind, size, value, wanted) in [(PS_ATTRIBUTE_MITIGATION, 8, KERNEL, Status::ACCESS_VIOLATION), (PS_ATTRIBUTE_CHILDREN, 4, KERNEL, Status::ACCESS_VIOLATION),
        (PS_ATTRIBUTE_CHILDREN, 4, &2u32 as *const u32 as u64, Status::INVALID_PARAMETER), (PS_ATTRIBUTE_MITIGATION, 24, KERNEL, Status::NOT_SUPPORTED)] {
        assert!(spawn("ausgang 3", &with(kind, size, value)).err() == Some(wanted), "{wanted:?}");
    }
    let (code, one) = ([1u64 << 36, 0], 1u32);
    assert!(end(spawn("regeln 1", &with(PS_ATTRIBUTE_MITIGATION, 16, code.as_ptr() as u64)).unwrap()) == 0);
    assert!(end(spawn("regeln 2", &with(PS_ATTRIBUTE_CHILDREN, 4, &raw const one as u64)).unwrap()) == 0);
    assert!(end(spawn("regeln 3", &Spawn::default()).unwrap()) == 0);
    assert!(end(spawn("regeln 0", &Spawn::default()).unwrap()) == u64::from(Status::INVALID_HANDLE.0));
    // Einem anderen darf niemand Regeln geben, ansehen geht.
    let other = spawn("ausgang 3", &Spawn { flags: [0, THREAD_CREATE_SUSPENDED], ..with(PS_ATTRIBUTE_MITIGATION, 16, code.as_ptr() as u64) }).unwrap();
    expect!(NtSetInformationProcess(other[0], PROCESS_MITIGATION_POLICY, [POLICY_FONTS, 1].as_ptr().cast(), 8), ACCESS_DENIED);
    let mut answer = [POLICY_CODE, 0];
    expect!(NtQueryInformationProcess(other[0], PROCESS_MITIGATION_POLICY, answer.as_mut_ptr().cast(), 8, null_mut()), SUCCESS);
    assert!(answer == [POLICY_CODE, 1]);
    expect!(NtResumeThread(other[1], null_mut()), SUCCESS);
    assert!(end(other) == 3);

    // Bibliotheken laden: Es muss eine sein, ganz und an einem freien Platz.
    for (path, wanted) in [(r"\??\C:\Test\zeilen.txt", Status::INVALID_IMAGE_FORMAT), (r"\??\C:\Test\leer.bin", Status::INVALID_IMAGE_FORMAT)] {
        assert!(load(path) == Err(wanted), "{path}");
    }
    // Ein Programm lässt sich wie unter Windows zum Nachsehen laden, und danach ist der Platz wieder frei.
    let base = load(r"\??\C:\Test\angriff.exe").unwrap();
    assert!((base as *const u16).read() == 0x5a4d);
    // Wie bei jeder Bibliothek ist nichts darin zugleich zu beschreiben und auszuführen.
    let (mut at, mut about) = (base, [0u64; 6]);
    loop {
        expect!(NtQueryVirtualMemory(CURRENT_PROCESS, at, 0, &mut about, 48, null_mut()), SUCCESS);
        if about[1] != base {
            break;
        }
        assert!(about[5] as u32 == MEM_IMAGE && (about[4] >> 32) as u32 & 0xc0 == 0, "{about:x?}");
        at += about[3];
    }
    assert!(at > base);
    expect!(NtUnmapViewOfSection(CURRENT_PROCESS, base), SUCCESS);
    expect!(NtUnmapViewOfSection(CURRENT_PROCESS, base), NOT_MAPPED_VIEW);
    // Bibliotheken, die ein Programm im Container dort abgelegt haben könnte
    let low = [0u64, 1 << 6 * 4];
    if let Ok(new) = spawn("ausgang 3", &with(PS_ATTRIBUTE_MITIGATION, 16, low.as_ptr() as u64)) {
        assert!(end(new) == 3); // SSBD geht nicht auf jeder CPU.
    }
    let low = [1u64 << 56, 0];
    assert!(end(spawn("regeln 4", &with(PS_ATTRIBUTE_MITIGATION, 16, low.as_ptr() as u64)).unwrap()) == 0);
    let mut section = 0;
    let make = |section: &mut u64, size: *const u64, file| NtCreateSection(section, SECTION_MAP_READ, null(), size, PAGE_READONLY, SEC_IMAGE, file);
    expect!(make(&mut section, null(), 0), INVALID_PARAMETER);
    expect!(make(&mut section, null(), CURRENT_PROCESS), OBJECT_TYPE_MISMATCH);
    let file = create(r"\??\C:\Test\probe.dll", GENERIC_READ | SYNCHRONIZE, FILE_OPEN, FILE_SYNCHRONOUS_NONALERT).unwrap();
    expect!(make(&mut section, &4096, file), INVALID_PARAMETER);
    expect!(make(&mut section, null(), file), SUCCESS);
    let map = |base: u64, offset: u64, size: u64| {
        let (mut base, mut offset, mut size) = (base, offset, size);
        NtMapViewOfSection(section, CURRENT_PROCESS, &mut base, 0, 0, &mut offset, &mut size, 2, 0, PAGE_READONLY)
    };
    for (base, offset, size) in [(0x1000_0000, 0, 0), (0, 0x1_0000, 0), (0, 0, 0x1000)] {
        assert!(map(base, offset, size) == Status::INVALID_PARAMETER);
    }
    for handle in [section, file] {
        expect!(NtClose(handle), SUCCESS);
    }
}
/// Lädt keine Bibliothek, die auch ein Programm im Container hätte schreiben können.
unsafe fn no_low() {
    const PATH: &str = r"\??\C:\Benutzer\Nutzer\niedrig.dll";
    let from = create(r"\??\C:\Test\probe.dll", GENERIC_READ | SYNCHRONIZE, FILE_OPEN, FILE_SYNCHRONOUS_NONALERT).unwrap();
    let size = size_of_file(from);
    let bytes = allocate(size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE).unwrap() as *mut u8;
    expect!(NtReadFile(from, 0, 0, 0, &mut [0; 2], bytes, size as u32, &0, 0), SUCCESS);
    let to = create(PATH, FILE_ALL, FILE_CREATE, FILE_SYNCHRONOUS_NONALERT | FILE_DELETE_ON_CLOSE).unwrap();
    let start = 0i64;
    expect!(NtWriteFile(to, 0, 0, 0, &mut [0; 2], bytes, size as u32, &raw const start as u64, 0), SUCCESS);
    for (mask, wanted) in [(0x12_00a9, Status::SUCCESS), (FILE_ALL, Status::ACCESS_DENIED), (0x12_00a9 | 2, Status::ACCESS_DENIED), (0x12_00a9 | 0x4_0000, Status::ACCESS_DENIED)] {
        // Dazu ein zweiter Eintrag mit 24 Bytes: S-1-15-2-1, alle Container
        let mut all = [0u32; 25];
        all[..19].copy_from_slice(&rights_for_all(FILE_ALL));
        (all[12], all[13]) = (52 << 16 | 2, 2);
        all[19..].copy_from_slice(&[24 << 16, mask, 0x0201, 0x0f00_0000, 2, 1]);
        expect!(NtSetSecurityObject(to, 4, all.as_ptr().cast()), SUCCESS);
        let got = load(PATH).err().unwrap_or(Status::SUCCESS);
        assert!(got == wanted, "{mask:x}: {got:?}");
    }
    for handle in [from, to] {
        expect!(NtClose(handle), SUCCESS);
    }
    // Aus dem System geht es weiter.
    assert!(load(r"\??\C:\Windows\System32\kernel32.dll").is_ok());
    assert!(rule(POLICY_LIBRARIES, 0) == Status::ACCESS_DENIED);
}
/// Hat Regeln oder gibt sie sich. Zurück kann es danach nicht mehr.
unsafe fn ruled(number: u64) {
    let allocate = |protection: u32| {
        let (mut base, mut size) = (0, 0x2000);
        (NtAllocateVirtualMemory(CURRENT_PROCESS, &mut base, 0, &mut size, MEM_RESERVE | MEM_COMMIT, protection), base)
    };
    let protect = |base: u64, protection: u32| NtProtectVirtualMemory(CURRENT_PROCESS, &mut { base }, &mut 0x1000, protection, &mut 0);
    let no_code = || {
        assert!(allocate(PAGE_EXECUTE_READ).0 == Status::DYNAMIC_CODE_BLOCKED);
        let (status, data) = allocate(PAGE_READWRITE);
        assert!(status == Status::SUCCESS);
        for protection in [PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE] {
            assert!(protect(data, protection) == Status::DYNAMIC_CODE_BLOCKED);
        }
        // Auch nicht an den eigenen Rechten vorbei
        let (own, mut count) = (ruled as *const () as u64, 9);
        assert!(NtWriteVirtualMemory(CURRENT_PROCESS, own, own as *const u8, 1, &mut count) != Status::SUCCESS && count == 0);
        // Laden geht weiter, und was geladen ist, lässt sich nicht umbauen.
        let base = load(r"\??\C:\Test\probe.dll").unwrap();
        let mut about = [0u64; 6];
        expect!(NtQueryVirtualMemory(CURRENT_PROCESS, base, 0, &mut about, 48, null_mut()), SUCCESS);
        assert!(about[1] == base && about[5] as u32 == MEM_IMAGE);
        expect!(NtFreeVirtualMemory(CURRENT_PROCESS, &mut { base }, &mut 0, MEM_RELEASE), UNABLE_TO_DELETE_SECTION);
        let code = base + 0x1000;
        assert!(protect(code, PAGE_READWRITE) == Status::SUCCESS && protect(code, PAGE_EXECUTE_READ) == Status::DYNAMIC_CODE_BLOCKED);
        expect!(NtUnmapViewOfSection(CURRENT_PROCESS, base), SUCCESS);
        expect!(NtUnmapViewOfSection(CURRENT_PROCESS, base), NOT_MAPPED_VIEW);
        assert!(rule(POLICY_CODE, 0) == Status::ACCESS_DENIED);
    };
    let no_children = || {
        for kind in [PS_ATTRIBUTE_CLIENT_ID, PS_ATTRIBUTE_ELEVATED, PS_ATTRIBUTE_SERVICE] {
            assert!(spawn("ausgang 3", &Spawn { kind, ..Default::default() }) == Err(Status::CHILD_PROCESS_BLOCKED));
        }
        assert!(rule(POLICY_CHILDREN, 0) == Status::ACCESS_DENIED);
    };
    match number {
        // Wer schon Fenster benutzt hat, kann sie sich nicht mehr verbieten.
        3 => {
            expect!(NyuQueryPlace(&mut 0, 0), SUCCESS);
            assert!(rule(POLICY_WINDOWS, 0) == Status::SUCCESS && rule(POLICY_WINDOWS, 1) == Status::TOO_LATE);
            expect!(NyuQueryPlace(&mut 0, 0), SUCCESS);
            return;
        }
        1 => return no_code(),
        2 => return no_children(),
        4 => return no_low(),
        _ => {}
    }
    for (policy, flags, wanted) in [(99, 1, Status::INVALID_PARAMETER), (POLICY_MASK, 1, Status::INVALID_PARAMETER), (7, 1, Status::INVALID_PARAMETER),
        (POLICY_CODE, 2, Status::INVALID_PARAMETER), (POLICY_HANDLES, 1, Status::INVALID_PARAMETER), (POLICY_LIBRARIES, u32::MAX, Status::INVALID_PARAMETER),
        (POLICY_ADDRESSES, 6, Status::ACCESS_DENIED), (POLICY_DATA, 0, Status::ACCESS_DENIED)] {
        assert!(rule(policy, flags) == wanted, "Regel {policy}, {flags:x}");
    }
    expect!(NtSetInformationProcess(CURRENT_PROCESS, PROCESS_MITIGATION_POLICY, KERNEL as *const u8, 8), ACCESS_VIOLATION);
    expect!(NtSetInformationProcess(CURRENT_PROCESS, PROCESS_MITIGATION_POLICY, [0u8; 4].as_ptr(), 4), INFO_LENGTH_MISMATCH);
    expect!(NtQueryInformationProcess(CURRENT_PROCESS, PROCESS_MITIGATION_POLICY, KERNEL as *mut u64, 8, null_mut()), ACCESS_VIOLATION);
    assert!(rule(POLICY_CODE, 1) == Status::SUCCESS);
    no_code();
    assert!(rule(POLICY_SIGNATURE, 1) == Status::SUCCESS);
    assert!(load(r"\??\C:\Test\probe.dll") == Err(Status::INVALID_IMAGE_HASH));
    assert!(load(r"\??\C:\Windows\System32\kernel32.dll").is_ok());
    assert!(rule(POLICY_WINDOWS, 1) == Status::SUCCESS);
    assert!(NyuQueryPlace(&mut 0, 0) == Status::INVALID_SYSTEM_SERVICE);
    assert!(window([50, 50, 300, 200], VISIBLE | CAPTION) == Err(Status::INVALID_SYSTEM_SERVICE));
    assert!(NtUserGetMessage(&mut [0; 6], null()) == Status::INVALID_SYSTEM_SERVICE);
    assert!(NyuFindWindow(null_mut(), 0, null(), 0, 0) == Status::INVALID_SYSTEM_SERVICE);
    assert!(rule(POLICY_CHILDREN, 1) == Status::SUCCESS);
    no_children();
    assert!(rule(POLICY_HANDLES, 3) == Status::SUCCESS);
    expect!(NtClose(0), INVALID_HANDLE);
    NtClose(0x7770); // endet hier
}

/// Programme, die andere starten
unsafe fn children() {
    let end = |new: [u64; 2]| {
        let (mut basic, status) = ([0; 6], NtWaitForSingleObject(new[0], 0, &-50_000_000));
        assert!(status == Status::SUCCESS);
        expect!(NtQueryInformationProcess(new[0], PROCESS_BASIC_INFORMATION, basic.as_mut_ptr(), 48, null_mut()), SUCCESS);
        for handle in new {
            expect!(NtClose(handle), SUCCESS);
        }
        basic[0]
    };
    let set = |handle: u64, inherit: u8| NtSetInformationObject(handle, OBJECT_HANDLE_FLAG_INFORMATION, [inherit, 0].as_ptr(), 2);
    let shared = section(0x1000, PAGE_READWRITE, 0).unwrap();
    let private = section(0x1000, PAGE_READWRITE, 0).unwrap();
    assert!(private == shared + 4);
    let base = view(shared, 0, 0, 0, PAGE_READWRITE).unwrap();
    (base as *mut u64).write_volatile(41);
    expect!(set(shared, 1), SUCCESS);
    let mut flags = [9u8; 2];
    expect!(NtQueryObject(shared, OBJECT_HANDLE_FLAG_INFORMATION, flags.as_mut_ptr(), 2, null_mut()), SUCCESS);
    assert!(flags == [1, 0]);
    expect!(NtSetInformationObject(shared, OBJECT_HANDLE_FLAG_INFORMATION, [1, 1].as_ptr(), 2), NOT_SUPPORTED);
    expect!(set(CURRENT_PROCESS, 1), INVALID_HANDLE);

    let mut text = *b"kind 0000";
    let mut left = shared;
    for digit in text[5..].iter_mut().rev() {
        *digit += (left % 10) as u8;
        left /= 10;
    }
    let text = core::str::from_utf8(&text).unwrap();
    let inherit = || Spawn { inherit: true, ..Default::default() };
    assert!(end(spawn(text, &inherit()).unwrap()) == 51);
    assert!((base as *const u64).read_volatile() == 42);
    // Ohne den Wunsch erbt es nichts, auch nicht, was vererbbar wäre.
    assert!(end(spawn("kind 0", &Spawn::default()).unwrap()) == 50);
    expect!(set(shared, 0), SUCCESS);
    // Die Konsole ist von Anfang an vererbbar, wie bei Windows.
    assert!((1..200).filter(|handle| set(4 * handle, 0) == Status::SUCCESS).count() > 1);
    assert!(end(spawn("kind 0", &inherit()).unwrap()) == 50);

    // Angehalten: Es läuft nicht los, lässt sich aber beenden.
    let sleeper = spawn("ausgang 3", &Spawn { flags: [0, THREAD_CREATE_SUSPENDED], ..Default::default() }).unwrap();
    expect!(NtWaitForSingleObject(sleeper[0], 0, &-100_000), TIMEOUT);
    expect!(NtResumeThread(sleeper[1], null_mut()), SUCCESS);
    assert!(end(sleeper) == 3);
    let sleeper = spawn("ausgang 3", &Spawn { flags: [0, THREAD_CREATE_SUSPENDED], ..Default::default() }).unwrap();
    expect!(NtTerminateProcess(sleeper[0], Status(8)), SUCCESS);
    assert!(end(sleeper) == 8);

    let refused = |how: Spawn| spawn("ausgang 3", &how).err();
    for (image, wanted) in [(r"\??\C:\Test\nix.exe", Status::OBJECT_NAME_NOT_FOUND),
        (r"\??\C:\Test\zeilen.txt", Status::INVALID_IMAGE_FORMAT), (r"\??\C:\Test\leer.bin", Status::INVALID_IMAGE_FORMAT),
        (r"\??\C:\Test", Status::FILE_IS_A_DIRECTORY), (r"C:\Test\angriff.exe", Status::OBJECT_PATH_SYNTAX_BAD),
        (r"\??\C:\Windows\System32\ntdll.dll", Status::INVALID_IMAGE_FORMAT)] {
        assert!(refused(Spawn { image, ..Default::default() }) == Some(wanted), "{image}");
    }
    for (how, wanted) in [
        (Spawn { flags: [2, 0], ..Default::default() }, Status::NOT_SUPPORTED),
        (Spawn { flags: [0, 2], ..Default::default() }, Status::NOT_SUPPORTED),
        (Spawn { kind: 0x6_0000, ..Default::default() }, Status::NOT_SUPPORTED), // im Namen eines anderen
        (Spawn { kind: PS_ATTRIBUTE_SERVICE, ..Default::default() }, Status::ACCESS_DENIED), // als Dienst
        (Spawn { normalized: 0, ..Default::default() }, Status::INVALID_PARAMETER),
        (Spawn { list: Some(KERNEL), ..Default::default() }, Status::ACCESS_VIOLATION),
        (Spawn { list: Some(0), ..Default::default() }, Status::ACCESS_VIOLATION),
        (Spawn { list: Some(&[1u64 << 40; 5] as *const _ as u64), ..Default::default() }, Status::INVALID_PARAMETER),
        (Spawn { parameters: Some(DIRECT), ..Default::default() }, Status::ACCESS_VIOLATION),
    ] {
        assert!(refused(how) == Some(wanted), "{wanted:?}");
    }
    jobs(end);
    tokens(end);
    containers(end);
    foreign_memory(end);
    places();
    policies(end);
    expect!(NtUnmapViewOfSection(CURRENT_PROCESS, base), SUCCESS);
    for handle in [shared, private] {
        expect!(NtClose(handle), SUCCESS);
    }
}

/// Ein wartender Anschluss, einer damit verbundener, der angenommene und einer für einzelne Pakete. Bei 13 und 16 stehen Adressen.
unsafe fn socket_pair(nets: &mut [u64; 19], six: bool) {
    use net::*;
    for handle in &mut nets[..4] {
        NtClose(core::mem::take(handle));
    }
    let any = if six { SocketAddress { ip: 1u128.to_be_bytes(), ..SocketAddress::default() } } else { SocketAddress::v4(0x7f00_0001, 0) };
    let kind = if six { SOCKET_SIX } else { 0 };
    let (mut info, mut from) = (SocketInfo::default(), SocketAddress::default());
    for (at, stream) in [(0, SOCKET_STREAM), (1, SOCKET_STREAM), (3, 0)] {
        NyuCreateSocket(&mut nets[at], stream | kind);
    }
    for at in [0, 3] {
        NyuControlSocket(nets[at], SOCKET_BIND, &any, 0);
        NyuQuerySocket(nets[at], &mut info);
        (&raw mut nets[[16, 0, 0, 13][at]]).cast::<SocketAddress>().write(info.local);
    }
    NyuControlSocket(nets[0], SOCKET_LISTEN, null(), 4);
    NyuControlSocket(nets[1], SOCKET_CONNECT, &raw const nets[16] as *const SocketAddress, 0);
    NyuAcceptSocket(nets[0], &mut nets[2], &mut from);
}
/// Unter 1000 steht der Startwert, darüber ein Aufruf + 1, der bisher zu selten gelang und jedes vierte Mal drankommt.
/// Auf welchen Kernen es läuft, bestimmt ein Programm nur für sich und nur aus denen, die es gibt.
unsafe fn affinity() {
    let ask = || {
        let mut mask = 0u64;
        expect!(NtQueryInformationProcess(CURRENT_PROCESS, system::PROCESS_AFFINITY_MASK, &mut mask, 8, null_mut()), SUCCESS);
        let mut basic = [0; 6];
        expect!(NtQueryInformationThread(CURRENT_THREAD, THREAD_BASIC_INFORMATION, &mut basic, 48, null_mut()), SUCCESS);
        [mask, basic[4]]
    };
    let process = |mask: u64| NtSetInformationProcess(CURRENT_PROCESS, system::PROCESS_AFFINITY_MASK, mask.to_le_bytes().as_ptr(), 8);
    let thread = |mask: u64| NtSetInformationThread(CURRENT_THREAD, nt::THREAD_AFFINITY_MASK, (&raw const mask).cast(), 8);
    let core = || {
        let length: u32;
        asm!("lsl {0:e}, {0:e}", inout(reg) 0x53 => length, options(nomem, nostack));
        length >> 14
    };
    let [all, own] = ask();
    let count = all.count_ones();
    assert!(all == own && all & 1 != 0 && core() < count, "{all:b} {own:b}");
    for wrong in [0, 1 << count, u64::MAX, all | 1 << 63] {
        assert!(process(wrong) == Status::INVALID_PARAMETER && thread(wrong) == Status::INVALID_PARAMETER);
    }
    expect!(NtSetInformationProcess(CURRENT_PROCESS, system::PROCESS_AFFINITY_MASK, KERNEL as *const u8, 8), ACCESS_VIOLATION);
    expect!(NtSetInformationThread(CURRENT_THREAD, nt::THREAD_AFFINITY_MASK, KERNEL as *const u32, 8), ACCESS_VIOLATION);
    expect!(NtSetInformationThread(CURRENT_THREAD, nt::THREAD_AFFINITY_MASK, [1u32, 0].as_ptr(), 4), INFO_LENGTH_MISMATCH);
    // Es gilt sofort, auch wenn er gerade woanders läuft.
    for round in 0..50 * count {
        let wanted = round % count;
        assert!(thread(1 << wanted) == Status::SUCCESS && core() == wanted && ask() == [all, 1 << wanted]);
    }
    if count > 1 {
        // Der Thread darf nie mehr als sein Prozess.
        assert!(process(2) == Status::SUCCESS && core() == 1 && ask() == [2, 2] && thread(1) == Status::INVALID_PARAMETER);
    }
    assert!(process(all) == Status::SUCCESS && ask() == [all, all]);
    expect!(NtFlushProcessWriteBuffers(), SUCCESS);
}

unsafe fn random_calls(order: u64) {
    static LOOK: LockLook = LockLook::FIRST;
    let (seed, lacking) = (order % 1000, (order / 1000).checked_sub(1));
    static SHARED: AtomicU64 = AtomicU64::new(0);
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut turns = 0u32;
    // Aufrufe, nach denen meist nichts mehr kommt.
    let mut rare = |one_in| {
        turns = turns.wrapping_add(1);
        turns % one_in == 0
    };
    let image = ((process_block() + PEB_IMAGE_BASE) as *const u64).read();
    let known = [image, image + 0x1000, process_block(), thread_block(TEB_SELF),
        thread_block(TEB_STACK_LIMIT), thread_block(TEB_STACK_LIMIT) - 0x1_0000];
    let mut random = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        assert!(state != 0, "Der Zufall ist überschrieben");
        state >> 8
    };
    NtClose(output()); // sonst schreibt es das Protokoll voll
    // Zwischenablage, Farbe und Größe darf nur ändern, wer vorn ist, und von selbst nach vorn kommt jedes Programm nur einmal.
    // Die Hälfte nutzt das gleich, sonst hinge es vom Glück ab, ob diese Aufrufe je gelingen.
    if seed % 2 == 0 {
        if let Ok(front) = window([20, 20, 220, 160], CAPTION | VISIBLE) {
            NtUserSetWindowPos(front, &[0; 4], SET_ACTIVE);
        }
    }
    // Gezeigt wird nur auf die ersten 512 Bytes. Dahinter ist Platz, denn mancher Aufruf schreibt dort zu Recht mehr. Sonst träfe er
    // irgendwann den Zustand des Zufalls, und bei 0 kommt daraus nur noch 0.
    let mut memory = [0u64; 1024];
    let mut good = [0u64; 32];
    // Abschnitt, Ansicht, Stelle, Größe, neuer Prozess, neuer Thread, Beobachter, Antwort, eigene Antwort, eigener Prozess
    let mut more = [0u64; 12];
    let mut guest = 0;
    // Wartender Anschluss, verbundener, angenommener, einer für einzelne Pakete, Eintrag zum Warten, Adressen, Datei im Hintergrund
    let mut nets = [0u64; 19];
    let (mut order, mut arrived) = ([0u64; 4], [0u64; 32]);
    // Lesen und Schreiben ohne Namen, Server und Client mit Namen, Ort aller Pipes
    let mut lines = [0u64; 5];
    let (pipe_path, pipe_length) = wide(r"\??\pipe\zufall");
    let (pipe_text, pipes_text) = (Text::new(&pipe_path[..pipe_length]), Text::new(&pipe_path[..pipe_length - 6]));
    let (pipe_attributes, pipes_attributes) = (Attributes::new(&pipe_text), Attributes::new(&pipes_text));
    NtOpenFile(&mut lines[4], FILE_READ_ATTRIBUTES | SYNCHRONIZE, &pipes_attributes, &mut [0; 2], 3, FILE_SYNCHRONOUS_NONALERT);
    let mut own_basic = [0u64; 6];
    NtQueryInformationProcess(CURRENT_PROCESS, PROCESS_BASIC_INFORMATION, own_basic.as_mut_ptr(), 48, null_mut());
    let own_id = own_basic[4];
    // Platz für ein Hintergrundbild in der Größe des Bildschirms
    let (mut screen, mut picture) = ([0u32; INFO_WORDS], 0);
    NtUserGetDesktopInfo(&mut screen);
    let mut picture_size = 4 * u64::from(screen[16]) * u64::from(screen[17]);
    NtAllocateVirtualMemory(CURRENT_PROCESS, &mut picture, 0, &mut picture_size, 0x3000, 4);
    let reach = [0x1000_0000u64, 0xffff_ffff_ffff, 0];
    let wishes = [1, &raw const reach as u64];
    let mut launch = Launch::new(r"\??\C:\Test\angriff.exe", "ausgang 0");
    launch.fill(&Spawn::default());
    good[10] = create(r"\??\C:\Test", FILE_READ_DATA | SYNCHRONIZE, FILE_OPEN,
        FILE_SYNCHRONOUS_NONALERT | FILE_DIRECTORY_FILE).unwrap_or(0);
    // Hier darf es schreiben, löschen und die Rechte ändern.
    let (home, length) = wide(HOME);
    let mut own_path = home;
    let own_name = [b'z'.into(), b'0' as u16 + (seed % 10) as u16];
    own_path[length..length + 2].copy_from_slice(&own_name);
    let own_text = Text::new(&own_path[..length + 2]);
    let own_attributes = Attributes::new(&own_text);
    // Die Datei gibt es von Anfang an, sonst träfen Schreiben, Leeren und Rechte fast immer ein fehlendes Handle.
    NtCreateFile(&mut good[14], GENERIC_ALL, &own_attributes, &mut [0; 2], 0, 0, 7, FILE_OPEN_IF, FILE_SYNCHRONOUS_NONALERT, 0, 0);
    let mut rights;
    let (path, length) = wide(r"\??\C:\Test\verstreut.bin");
    let name = Text::new(&path[..length]);
    let attributes = Attributes::new(&name);
    let name_text = Text::new(&path[..length]);
    // Diese drei teilen sich alle Programme dieses Tests. Zwei davon gibt es die ganze Zeit.
    let shared = ["m", "e", "s", "a", "t"].map(|name| {
        let mut path = wide(SHARED_NAMES);
        path.0[path.1] = name.as_bytes()[0].into();
        path
    });
    let texts = [0, 1, 2, 3, 4].map(|i| Text::new(&shared[i].0[..=shared[i].1]));
    let [mut shared_attributes, mut event_attributes, mut semaphore_attributes, mut section_attributes, mut timer_attributes] =
        [0, 1, 2, 3, 4].map(|i| Attributes::new(&texts[i]));
    for attributes in [&mut shared_attributes, &mut event_attributes, &mut semaphore_attributes, &mut section_attributes, &mut timer_attributes] {
        attributes.flags = OBJ_OPENIF;
    }
    // Ein Job für alle mit Namen, einer nur für sich. Hinein kommt der neue Prozess, sonst wären die Zufallsprogramme bald alle beendet.
    let (mut job_path, job_length) = wide(SHARED_NAMES);
    job_path[job_length] = b'j'.into();
    let job_text = Text::new(&job_path[..=job_length]);
    let mut job_attributes = Attributes::new(&job_text);
    job_attributes.flags = OBJ_OPENIF;
    let mut jobs = [0u64; 3];
    let mut hive = 0u64;
    // Ein Strom für Ton von Anfang an, einer immer neu
    let mut songs = [0u64; 3];
    NyuOpenSound(&mut songs[0], 4000);
    NyuOpenSound(&mut songs[2], 4000 | nt::sound::SOUND_HEAR);
    let (branch, sub) = (wide(r"\Registry\User\S-1-5-21-0-0-0-1000"), wide(r"\Registry\User\S-1-5-21-0-0-0-1000\Zufall"));
    let (branch, sub) = (Text::new(&branch.0[..branch.1]), Text::new(&sub.0[..sub.1]));
    let hive_attributes = [Attributes::new(&branch), Attributes::new(&sub)];
    // Zwei Handles für Desktops, eines für die Station
    let mut spots = [0u64; 3];
    let desk_units = b"zufall".map(u16::from);
    let desk_name = Text::new(&desk_units);
    // Tokens zum Vertreten: keines, das zuletzt verdoppelte, ein eigenes. Die Stufe bleibt, wie sie ist.
    let mut passes = [0u64; 3];
    let (pass_quality, level_sid) = ([12u32, 2, 0], [0x101u32, 0x1000_0000, 0x2000]);
    let mut pass_attributes = Attributes::unnamed(false);
    pass_attributes.quality = pass_quality.as_ptr() as u64;
    NtCreateJobObject(&mut jobs[0], JOB_ALL, &job_attributes);
    // Schläft, falls ihn doch jemand weckt.
    extern "win64" fn never(_: u64) -> ! {
        loop {
            unsafe { NtDelayExecution(0, &-100_000_000) };
        }
    }
    // Läuft nie los, an ihm lässt sich das Anhalten ausprobieren.
    let mut sleeper = 0;
    NtCreateThreadEx(&mut sleeper, THREAD_ALL, 0, CURRENT_PROCESS, never, 0, THREAD_CREATE_SUSPENDED, 0, 0, 65536, 0);
    let mut kept = [0; 5];
    NtCreateTimer(&mut kept[4], TIMER_ALL, &timer_attributes, 1);
    NtCreateSection(&mut kept[3], SECTION_ALL, &section_attributes, &5000, PAGE_READWRITE, SEC_COMMIT, 0);
    NtCreateMutant(&mut kept[0], MUTANT_ALL, &shared_attributes, 0);
    NtCreateEvent(&mut kept[1], EVENT_ALL, &raw const event_attributes as u64, 0, 0);
    NtCreateSemaphore(&mut kept[2], SEMAPHORE_ALL, &raw const semaphore_attributes as u64, 1, 1000);
    // Ein Ordner für Namen, darin ein Verweis. Das zweite Handle ist immer wieder ein neues.
    let (folder_path, link_name) = (wide(r"\BaseNamedObjects\zufallsordner"), wide("verweis"));
    let (folder_text, link_text) = (Text::new(&folder_path.0[..folder_path.1]), Text::new(&link_name.0[..link_name.1]));
    let [mut folder_attributes, mut link_attributes] = [&folder_text, &link_text].map(|text| Attributes::new(text));
    let (mut folders, mut links) = ([0u64; 2], [0u64; 2]);
    (folder_attributes.flags, link_attributes.flags) = (OBJ_OPENIF, OBJ_OPENIF);
    NtCreateDirectoryObject(&mut folders[0], DIRECTORY_ALL, &folder_attributes);
    link_attributes.set_root(folders[0]);
    NtCreateSymbolicLinkObject(&mut links[0], SYMBOLIC_LINK_ALL, &link_attributes, &link_text);
    let mut link_target = Text::new(&[]);
    loop {
        // Nicht mit `pick`, das liefert oft Vielfache von 4 und träfe manche Aufrufe fast nie.
        let number = match lacking {
            Some(number) if random() % 4 == 0 => number,
            _ => random() % u64::from(SYSCALLS + 2),
        };
        let own = memory.as_mut_ptr() as u64;
        let mut pick = || match random() % 16 {
            0 => 0,
            1 => random() % 64,
            2 | 3 => random() % 64 * 4,
            4 | 5 => CURRENT_PROCESS,
            6 => CURRENT_THREAD,
            7..=9 => own + random() % 512,
            10 => [KERNEL, DIRECT, USER_END, USER_END - 4, 1 << 47][random() as usize % 5],
            11 => 1 << (random() % 64),
            12 => u64::MAX - random() % 64,
            13 if random() % 32 == 0 => known[random() as usize % 6],
            13 => 0x1000 << (random() % 20),
            14 => SHARED.as_ptr() as u64 + random() % 4096,
            _ => random(),
        };
        for word in &mut memory[..64] {
            *word = pick();
        }
        let one_in = match number as u32 {
            number::NtTerminateProcess | number::NtTerminateThread
                | number::NtRaiseException => 500,
            number::NtCreateUserProcess | number::NyuSetWallpaper | number::NyuSetScale | number::NyuSetTint | number::NyuSetLockLook => 6,
            number::NtDelayExecution | number::NtWaitForSingleObject
                | number::NtWaitForMultipleObjects | number::NtWaitForAlertByThreadId
                | number::NtRemoveIoCompletion | number::NtUserGetMessage | number::NyuWaitBreak => 3,
            _ => 1,
        };
        if one_in > 1 && !rare(one_in) {
            continue;
        }
        let mut values = [(); 14].map(|_| pick());
        // Rein zufällig gelänge fast kein Aufruf. Meist deshalb gültige Werte, von denen
        // höchstens einer falsch ist.
        if values[4] % 4 != 0 {
            let (wild, wrong) = (values[10] as usize % 22, values[values[10] as usize % 11]);
            // Von oben: Ereignis, Datei, Token, Bereich. Der Kernel trägt neue selbst ein.
            let start = &raw mut good as u64;
            let at = |index: u64| start + 8 * index;
            let (result, size, time, small, data) = (at(4), at(6), at(7), at(8), at(16));
            let start = &raw mut more as u64;
            let new = |index: u64| start + 8 * index;
            let nets_start = &raw mut nets as u64;
            let at_net = |index: u64| nets_start + 8 * index;
            more[2] = 0;
            more[3] = 0;
            good[6] = 0x2000;
            good[7] = -1i64 as u64;
            good[8] = 5;
            let flags = values[5];
            let all = u64::from(EVENT_ALL);
            let read = u64::from(GENERIC_READ | SYNCHRONIZE);
            let name = &raw const attributes as u64;
            let (name_only, frame) = (&raw const name_text as u64, at(12));
            good[12] = 10 | flags % 64 << 32;
            good[13] = 100 | 90 << 32;
            values = [0; 14];
            let (parts, mut request, mut asked, opened);
            let mut limits: [u64; 18];
            let pass_level: [u64; 2];
            let valid: &[u64] = match number as u32 {
                number::NtClose => &[good[flags as usize % 3]],
                number::NtCreateThreadEx => &[result, THREAD_ALL.into(), 0, CURRENT_PROCESS,
                    brief as *const () as u64, flags, 0, 0, 0, 65536, 0],
                number::NtAllocateVirtualMemory => {
                    good[3] = 0;
                    &[CURRENT_PROCESS, at(3), 0, size, 0x3000, 4]
                }
                number::NtAllocateVirtualMemoryEx => {
                    good[3] = 0;
                    &[CURRENT_PROCESS, at(3), size, 0x3000, 4, [0, &raw const wishes as u64][flags as usize % 2], flags % 2]
                }
                number::NtFreeVirtualMemory => {
                    good[6] = 0;
                    &[CURRENT_PROCESS, at(3), size, 0x4000 << (flags % 2)]
                }
                number::NtProtectVirtualMemory =>
                    &[CURRENT_PROCESS, at(3), size, 2 << (flags % 2), result],
                number::NtCreateEvent => &[at(0), all, 0, flags % 2, flags / 2 % 2],
                number::NtSetEvent | number::NtResetEvent => &[good[0], result],
                number::NtWaitForSingleObject => &[good[0], 0, time],
                number::NtDelayExecution => &[0, time],
                // Strg, Alt und F13 bis F24, je Programm eine andere, oder wieder abmelden
                number::NyuHotKey => &[0, flags % 12, if flags / 12 % 2 == 0 { 0xa7c + flags % 12 } else { shortcut::HOTKEY_GONE.into() }],
                number::NtSetThreadExecutionState => &[0x8000_0000 | flags % 4, result],
                number::NtDuplicateObject =>
                    &[CURRENT_PROCESS, good[0], CURRENT_PROCESS, at(0), all, 0, flags % 4],
                number::NtQuerySystemTime => &[result],
                number::NtQueryInformationProcess => &[CURRENT_PROCESS, 0, data, 48, result],
                number::NtSetInformationThread => &[CURRENT_THREAD, 2, small, 4],
                number::NtOpenProcessToken => &[CURRENT_PROCESS, TOKEN_ALL.into(), at(2)],
                number::NtQueryInformationToken => &[good[2], [1, 3, TOKEN_ENVIRONMENT.into(), TOKEN_ENVIRONMENT_FOR_ALL.into()][flags as usize % 4], data, 64, result],
                number::NtCreateFile if flags % 2 == 0 => &[at(1), read, name, result, 0, 0, 0, 1, 0x20, 0, 0],
                number::NtCreateFile => &[at(14), [GENERIC_ALL, MAXIMUM_ALLOWED][flags as usize / 2 % 2].into(), &raw const own_attributes as u64, result, 0, flags % 40,
                    7, flags % 6, 0x20, 0, 0],
                number::NtOpenFile if flags % 4 == 0 => {
                    NtClose(lines[3]);
                    &[&raw mut lines[3] as u64, read, &raw const pipe_attributes as u64, result, 3, FILE_SYNCHRONOUS_NONALERT.into()]
                }
                number::NtOpenFile => &[at(1), read, name, result, 0, 0x20],
                number::NtOpenKey | number::NtOpenKeyEx | number::NtCreateKey => {
                    NtClose(hive);
                    let which = usize::from(number as u32 == number::NtCreateKey);
                    &[&raw mut hive as u64, [1, 0x2_0019, MAXIMUM_ALLOWED.into(), 0xf_003f][flags as usize % 4], &raw const hive_attributes[which] as u64, 0, 0, flags / 4 % 2, result]
                }
                number::NyuCreatePipe => {
                    for &handle in &lines[..2] {
                        NtClose(handle);
                    }
                    &[&raw mut lines[0] as u64, &raw mut lines[1] as u64, flags % 2 * u64::from(OBJ_INHERIT), flags % 9000]
                }
                number::NtCreateNamedPipeFile => {
                    NtClose(lines[2]);
                    let kind = flags / 8 % 2;
                    &[&raw mut lines[2] as u64, (GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE).into(), &raw const pipe_attributes as u64, result,
                        3, FILE_OPEN_IF.into(), [FILE_SYNCHRONOUS_NONALERT, 0][flags as usize / 16 % 2].into(), kind, kind, 1, 64, 0, 0, time]
                }
                number::NtDeviceIoControlFile => {
                    // Über den Anschluss selbst gefragt, ohne zu warten: Danach schreibt niemand mehr hierher.
                    if nets[3] == 0 {
                        socket_pair(&mut nets, flags / 32 % 2 == 1);
                    }
                    asked = nt::afd::PollInfo { timeout: 0, count: 1, exclusive: (flags / 2 % 2) as u32, socket: nets[1 + flags as usize / 8 % 3],
                        events: flags as u32 / 64 % 0x800, status: 0 };
                    let place = &raw mut asked as u64;
                    &[nets[3], 0, 0, 0, &raw mut order as u64, nt::afd::IOCTL_AFD_POLL.into(), place, 32, place, 32]
                }
                number::NyuRemoveCompletion => {
                    NtSetEvent(good[0], null_mut());
                    &[good[9], good[0], data, data + 8, result, time]
                }
                number::NtFsControlFile => {
                    use nt::pipe::*;
                    // Name `zufall` hinter der Wartezeit, wie ihn der Kernel erwartet
                    let question = &mut *(&raw mut memory).cast::<[u8; 26]>();
                    question.fill(0);
                    question[..8].copy_from_slice(&(-1i64).to_le_bytes());
                    (question[8], question[12]) = (12, 1);
                    question[14..].iter_mut().step_by(2).zip(b"zufall").for_each(|(to, &from)| *to = from);
                    let (handle, code) = [(lines[0], FSCTL_PIPE_PEEK), (lines[2], FSCTL_PIPE_LISTEN), (lines[2], FSCTL_PIPE_DISCONNECT),
                        (lines[4], FSCTL_PIPE_WAIT), (lines[2], FSCTL_PIPE_PEEK), (lines[3], FSCTL_PIPE_PROCESSES), (lines[2], FSCTL_PIPE_CLIENT)][flags as usize % 7];
                    &[handle, 0, 0, 0, result, code.into(), own, 26, data, 128]
                }
                // An Pipes nur, wo es nicht wartet
                number::NtReadFile if flags % 4 == 0 => &[lines[2], 0, 0, 0, result, data, flags % 128, 0, 0],
                number::NtQueryInformationFile if flags % 4 == 0 => &[lines[flags as usize / 4 % 4], result, data, 40, [5, 23, 24][flags as usize % 3]],
                number::NtReadFile => &[good[1], 0, 0, 0, result, data, flags % 128, small, 0],
                number::NtQueryInformationFile =>
                    &[good[1], result, data, 24, [5, 14][flags as usize % 2]],
                number::NtSetInformationFile if flags % 2 == 0 => &[good[1], result, small, 8, 14],
                number::NtSetInformationFile => &[good[14], result, small, 40, [4, 10, 13, 14, 19, 20][flags as usize % 6]],
                number::NtWriteFile => &[good[14], 0, 0, 0, result, data, flags % 200, small, 0],
                number::NtFlushBuffersFile => &[good[14], result],
                // Weit hinter dem Ende, dort stört es niemanden. Ohne zu warten
                number::NtLockFile | number::NtUnlockFile => {
                    opened = [1 << 40, 8];
                    let (start, length) = (&raw const opened[0] as u64, &raw const opened[1] as u64);
                    if number == number::NtLockFile.into() { &[good[14], 0, 0, 0, result, start, length, 0, 1, 0] } else { &[good[14], result, start, length, 0] }
                }
                number::NtQuerySecurityObject => &[good[14], flags % 8, data, 256, result],
                number::NyuQueryGuard => &[flags % 6, data],
                number::NtAccessCheck => {
                    rights = rights_for_all(FILE_ALL);
                    rights[flags as usize % 19] ^= (flags >> 8) as u32 % 4;
                    more[1] = 20;
                    if passes[2] == 0 {
                        NtDuplicateToken(good[2], TOKEN_ALL, &pass_attributes, 0, 2, &mut passes[2]);
                    }
                    &[rights.as_ptr() as u64, passes[2], flags % 512, &raw const MAPPING as u64, data, &raw mut more[1] as u64, result, result]
                }
                number::NtSetSecurityObject => {
                    // Mal heil, mal an einer Stelle verändert
                    rights = rights_for_all(FILE_ALL);
                    rights[flags as usize % 19] ^= (flags >> 8) as u32 % 4;
                    &[good[14], flags % 8, rights.as_ptr() as u64]
                }
                number::NyuOpenPlace => &[&raw mut spots[flags as usize % 2] as u64, MAXIMUM_ALLOWED.into(), &raw const desk_name as u64,
                    [PLACE_CREATE | PLACE_DESKTOP, PLACE_DESKTOP][flags as usize / 2 % 2].into()],
                number::NyuQueryPlace => &[[result, &raw mut spots[2] as u64][flags as usize % 2], [0, 0, thread_block(TEB_THREAD_ID)][flags as usize % 3 * (1 - flags as usize % 2)]],
                number::NyuSetPlace if flags % 2 == 0 => &[spots[2], 0, small],
                number::NyuSetPlace => &[spots[0], PLACE_DESKTOP.into(), small],
                number::NyuClosePlace => &[spots[1], PLACE_DESKTOP.into()],
                number::NtUserGetObjectInformation => &[spots[flags as usize % 3], 1 + flags / 3 % 3, data, 64, result],
                number::NtUserBuildNameList => &[[0, spots[2]][flags as usize % 2], data, 128, result],
                number::NtReadVirtualMemory => &[CURRENT_PROCESS, name, data, flags % 48, result],
                number::NtWriteVirtualMemory => &[CURRENT_PROCESS, data, name, flags % 48, result],
                number::NtQueryVirtualMemory => &[CURRENT_PROCESS, own, 0, data, 48, result],
                number::NtQueryPerformanceCounter => &[result, 0],
                number::NtWaitForMultipleObjects => {
                    (good[3], good[4]) = (good[0], good[5]);
                    &[1 + flags % 2, at(3), flags / 2 % 2, 0, time]
                }
                number::NtCreateSemaphore => &[at(5), SEMAPHORE_ALL.into(), 0, 1, 1000],
                number::NtReleaseSemaphore => &[good[5], 1 + flags % 3, result],
                number::NtAlertThreadByThreadId => &[thread_block(TEB_THREAD_ID)],
                number::NtWaitForAlertByThreadId => &[own, time],
                number::NtCreateIoCompletion => &[at(9), IO_COMPLETION_ALL.into(), 0, 0],
                number::NtSetIoCompletion => &[good[9], flags, own, 0, 5],
                number::NtRemoveIoCompletion => &[good[9], result, small, data, time],
                number::NtQueryDirectoryFile =>
                    &[good[10], 0, 0, 0, result, data, 128, 1, flags % 2, 0, 1],
                number::NtQueryVolumeInformationFile => &[good[1], result, data, 8, 4],
                number::NtQueryInformationThread => &[CURRENT_THREAD, 0, data, 48, result],
                number::NtUserCreateWindowEx => &[at(11), 0, name_only, frame, flags % 512, 5],
                number::NtUserDestroyWindow => &[good[11]],
                number::NtUserGetMessage => &[data, time],
                number::NtUserPostThreadMessage => &[thread_block(TEB_THREAD_ID), flags % 1024, own, 0],
                number::NtUserSetWindowPos => &[good[11], frame, flags % 1024],
                number::NtUserSetWindowText => &[good[11], name_only],
                number::NtUserPresent => &[good[11], frame, own, flags % 2],
                number::NtUserGetWindowInfo => &[good[11], data],
                number::NtUserGetDesktopInfo => &[data],
                number::NtUserSetCursor => &[good[11], flags % 12],
                number::NtSuspendThread => &[sleeper, result],
                number::NtResumeThread => &[good[4], result],
                number::NtCreateMutant => {
                    let names = [0, &raw const shared_attributes as u64];
                    &[at(15), MUTANT_ALL.into(), names[flags as usize % 2], flags / 2 % 2]
                }
                number::NtCreateJobObject => &[&raw mut jobs[1] as u64, JOB_ALL.into(), [0, &raw const job_attributes as u64][flags as usize % 2]],
                number::NtOpenJobObject => &[&raw mut jobs[2] as u64, JOB_ALL.into(), &raw const job_attributes as u64],
                number::NtAssignProcessToJobObject => &[jobs[flags as usize % 2], more[4]],
                number::NtTerminateJobObject => &[jobs[flags as usize % 2], 9],
                number::NtIsProcessInJob => &[[CURRENT_PROCESS, more[4]][flags as usize % 2], jobs[flags as usize / 2 % 3]],
                number::NtQueryInformationJobObject => {
                    let (class, length) = [(1, 48), (2, 64), (3, 128), (4, 4), (8, 96), (9, 144)][flags as usize % 6];
                    &[jobs[flags as usize / 6 % 3], class, data, length, result]
                }
                number::NtSetInformationJobObject => {
                    let (class, length) = [(2, 64), (4, 4), (7, 16), (9, 144)][flags as usize % 4];
                    // Die meisten Merkmale, die es gibt, und Grenzen, die mal passen und mal nicht
                    limits = [0; 18];
                    limits[2] = [0, 0x28, 0x3f28, 0x800][flags as usize / 4 % 4] & if class == 2 { 0xff } else { 0x3fff };
                    (limits[5], limits[7], limits[14], limits[15]) = (flags / 16 % 4, 0x4000, flags << 12, flags << 16);
                    match class {
                        4 => limits[0] = flags / 16 % 256,
                        7 => limits[..2].copy_from_slice(&[flags, good[9]]),
                        _ => {}
                    }
                    &[jobs[1], class, limits.as_ptr() as u64, length]
                }
                number::NtOpenThreadToken => {
                    // Meist gibt es keines, deshalb vorher eines anlegen.
                    let mut own_token = 0;
                    if passes[2] == 0 && NtOpenProcessToken(CURRENT_PROCESS, TOKEN_ALL, &mut own_token) == Status::SUCCESS {
                        NtDuplicateToken(own_token, TOKEN_ALL, &pass_attributes, 0, 2, &mut passes[2]);
                        NtClose(own_token);
                    }
                    NtSetInformationThread(CURRENT_THREAD, THREAD_IMPERSONATION_TOKEN, (&raw const passes[flags as usize % 3]).cast(), 8);
                    &[CURRENT_THREAD, TOKEN_QUERY.into(), 1, result]
                }
                number::NtOpenProcessTokenEx => &[CURRENT_PROCESS, TOKEN_ALL.into(), flags % 2 * 2, at(2)],
                number::NtOpenThreadTokenEx => {
                    NtImpersonateAnonymousToken(CURRENT_THREAD);
                    &[CURRENT_THREAD, TOKEN_QUERY.into(), 1, flags % 2 * 2, result]
                }
                number::NtImpersonateAnonymousToken => &[CURRENT_THREAD],
                number::NtCompareObjects => &[good[0], [good[0], CURRENT_PROCESS][flags as usize % 2]],
                number::NtAddAtom | number::NtFindAtom => &[ABILITY.as_ptr() as u64, 2 + flags % 2 * 2, result],
                number::NtDeleteAtom => &[12 + flags % 2 * 0xbff4],
                number::NtQueryInformationAtom => &[12, 0, data, 64, result],
                number::NtQueryAttributesFile | number::NtQueryFullAttributesFile => &[name, data],
                number::NtDuplicateToken => &[good[2], TOKEN_ALL.into(), &raw const pass_attributes as u64, 0, 1 + flags % 2, [&raw mut passes[1] as u64, result][flags as usize % 2 ^ 1]],
                number::NtCreateLowBoxToken => &[result, good[2], TOKEN_ALL.into(), 0, CONTAINER.as_ptr() as u64, flags % 2, [ABILITY.as_ptr() as u64, 4].as_ptr() as u64, 0, 0],
                number::NtFilterToken => &[good[2], flags % 16, 0, 0, 0, result],
                number::NtAdjustPrivilegesToken => &[good[2], flags % 2, PRIVILEGES.as_ptr() as u64, 16, data, result],
                number::NtSetInformationToken => {
                    pass_level = [&raw const level_sid as u64, 0x20];
                    &[good[2], TOKEN_INTEGRITY.into(), pass_level.as_ptr() as u64, 16]
                }
                number::NtReleaseMutant => {
                    // Nur wer ihn hat, kann ihn zurückgeben.
                    NtWaitForSingleObject(good[15], 0, &0);
                    &[good[15], result]
                }
                number::NtCreateDirectoryObject => &[&raw mut folders[1] as u64, DIRECTORY_ALL.into(), &raw const folder_attributes as u64],
                number::NtOpenDirectoryObject => &[&raw mut folders[1] as u64, DIRECTORY_QUERY.into(), &raw const folder_attributes as u64],
                number::NtQueryDirectoryObject => &[folders[flags as usize % 2], data, 256, flags / 2 % 2, 1, small, result],
                number::NtCreateSymbolicLinkObject => &[&raw mut links[1] as u64, SYMBOLIC_LINK_ALL.into(), &raw const link_attributes as u64, &raw const folder_text as u64],
                number::NtOpenSymbolicLinkObject => &[&raw mut links[1] as u64, SYMBOLIC_LINK_QUERY.into(), &raw const link_attributes as u64],
                number::NtQuerySymbolicLinkObject => {
                    (link_target.capacity, link_target.start) = (128, nt::far(data as *const u16));
                    &[links[flags as usize % 2], &raw mut link_target as u64, result]
                }
                number::NtQueryEvent => &[good[0], 0, data, 8, result],
                number::NtQuerySemaphore => &[good[5], 0, data, 8, result],
                number::NtQueryMutant => &[good[15], 0, data, 8, result],
                number::NtQueryTimer => &[more[10], 0, data, 16, result],
                number::NtOpenEvent => &[at(0), all, &raw const event_attributes as u64],
                number::NtOpenSemaphore => &[at(5), SEMAPHORE_ALL.into(), &raw const semaphore_attributes as u64],
                number::NtCreateTimer => &[new(10), TIMER_ALL.into(), &raw const timer_attributes as u64, flags % 2],
                number::NtOpenTimer => &[new(10), TIMER_ALL.into(), &raw const timer_attributes as u64],
                number::NtSetTimer => &[more[10], time, 0, 0, 0, flags % 3, result],
                number::NtCancelTimer => &[more[10], result],
                number::NtOpenThread => {
                    opened = [0, thread_block(TEB_THREAD_ID)];
                    &[new(11), THREAD_QUERY_LIMITED.into(), 0, &raw const opened as u64]
                }
                number::NtOpenMutant => &[at(15), MUTANT_ALL.into(), &raw const shared_attributes as u64],
                number::NtQuerySystemInformation if flags % 4 == 0 => &[[0, 1, 3, 5, 8][flags as usize / 4 % 5], data, 128, result],
                number::NtQuerySystemInformation if flags % 4 == 1 => &[system::SYSTEM_NETWORK_HISTORY.into(), data, 256, result],
                number::NyuChangeFirewall => &[0, 0, (net::HISTORY_OFF as u64) + flags % 19],
                number::NtQuerySystemInformation => &[u64::from(SYSTEM_MEMORY) + flags % 2, data, 16 + flags % 64, result],
                number::NtOpenProcess => {
                    opened = [own_id, 0];
                    &[new(9), PROCESS_QUERY_LIMITED.into(), 0, &raw const opened as u64]
                }
                number::NtResumeProcess => &[CURRENT_PROCESS],
                number::NtSetInformationProcess if flags % 8 == 0 => {
                    // Nur eine, die später nicht stört
                    opened = [u64::from(POLICY_EXTENSIONS) | 1 << 32, 0];
                    &[CURRENT_PROCESS, PROCESS_MITIGATION_POLICY.into(), &raw const opened as u64, 8]
                }
                number::NtSetInformationProcess => {
                    opened = [[2, 6][flags as usize % 2] << 8, 0];
                    &[CURRENT_PROCESS, system::PROCESS_PRIORITY_CLASS.into(), &raw const opened as u64, 2]
                }
                number::NtCreateSection => {
                    good[6] = 0x1_2345;
                    &[new(0), SECTION_ALL.into(), [0, &raw const section_attributes as u64][flags as usize % 2], size,
                        PAGE_READWRITE.into(), SEC_COMMIT.into(), 0]
                }
                number::NtOpenSection => &[new(0), SECTION_ALL.into(), &raw const section_attributes as u64],
                number::NtMapViewOfSection => {
                    more[1] = 0;
                    &[more[0], CURRENT_PROCESS, new(1), 0, 0, new(2), new(3), 1, 0, [2, 4, 8][flags as usize % 3]]
                }
                number::NtMapViewOfSectionEx => {
                    more[1] = 0;
                    &[more[0], CURRENT_PROCESS, new(1), new(2), new(3), 0, [2, 4, 8][flags as usize % 3], [0, &raw const wishes as u64][flags as usize / 3 % 2], flags / 3 % 2]
                }
                number::NtQuerySection => &[more[0], flags % 8 / 7, data, 24, result],
                number::NtUnmapViewOfSection => &[CURRENT_PROCESS, more[1]],
                number::NtFlushVirtualMemory => &[CURRENT_PROCESS, new(1), new(3), data],
                number::NtCreateUserProcess => &[new(4), new(5), PROCESS_ALL.into(), THREAD_ALL.into(), 0, 0,
                    flags % 2 * 4, 0, launch.parameters.as_ptr() as u64, 0, launch.list.as_ptr() as u64],
                number::NtSetInformationObject => {
                    good[8] = flags % 2;
                    &[good[flags as usize % 3], 4, small, 2]
                }
                number::NtQueryObject => &[good[0], 4, data, 2, result],
                number::NtUserSetCapture => &[good[11] * (flags % 2)],
                number::NyuSetClipboard => &[own, flags % 512, own, flags / 512 % 512, result],
                number::NyuGetClipboard => &[data, 512, data, 512, result],
                number::NyuWatchDirectory => &[new(6), good[10], 0x17f, flags % 4],
                number::NyuReadWatch => &[more[6], data, 128, small],
                number::NyuFindWindow => &[result, 5 * (flags % 2), 0, 0, 0],
                number::NyuSendData => &[new(7), good[11], flags, 0, own, flags % 64],
                number::NyuTakeData => {
                    // Vorher muss etwas da sein.
                    let mut reply = 0;
                    if NyuSendData(&mut reply, good[11] as u32, 0, 0, own as *const u8, 8) == Status::SUCCESS && flags % 2 == 0 {
                        NtClose(more[7]);
                        more[7] = reply;
                    }
                    &[new(8), data, data + 64, 64]
                }
                number::NyuAnswerData => &[more[8], flags],
                number::NyuReadAnswer => &[more[7], result],
                number::NyuQueryWindowOwner => &[good[11], result],
                number::NyuEmbedWindow => {
                    // In sich selbst geht es nie, dafür braucht es ein zweites.
                    if flags % 8 == 0 {
                        NtUserDestroyWindow(guest as u32);
                        guest = window([0, 0, 50, 40], 0).map_or(0, u64::from);
                    }
                    &[[guest, good[11]][flags as usize / 8 % 2], good[11] * (flags % 2), flags / 2 % 2, own, flags / 4 % 2]
                }
                number::NyuQueryEmbedded => &[good[11], result],
                number::NyuGiveKeys => &[good[11]],
                number::NyuAskWindow => &[new(7), good[11], flags, own, flags % 64],
                number::NyuOpenProgram => &[new(9), PROCESS_QUERY_LIMITED.into(), own_id],
                number::NyuSetWindowOpacity => &[good[11], flags % 256, [NO_KEY.into(), PER_PIXEL.into(), flags & 0xff_ffff][flags as usize % 3]],
                number::NyuDragWindow => &[good[11], flags % 16],
                number::NyuBackdrop => &[good[11], flags % 4, data, result],
                number::NyuSetCarried => &[good[11], data, data],
                number::NyuCaret => &[good[11], [0, data][flags as usize % 2]],
                number::NyuOrderFirewall => &[data, (flags % 64).into(), data, (flags / 64 % 64).into(), result],
                number::NyuMarkWindow => &[good[11], flags % 4, [nt::window::MARK_ASK, 0, 1][flags as usize / 2 % 3].into(), result],
                number::NyuSetWallpaper => &[picture, screen[16].into(), screen[17].into()],
                number::NyuSetScale => &[[0, 100, 125, flags % 400][flags as usize % 4]],
                number::NyuSetMode => &[[0, 1280, flags % 9000][flags as usize % 3], [0, 800, flags % 5000][flags as usize % 3], flags / 4 % 5],
                number::NyuQueryMode | number::NyuQueryScreens => &[data],
                number::NyuWaitBreak => &[result, flags % 3],
                number::NyuSetTint => &[[0, 1, 0x100_0000 | flags & 0xff_ffff][flags as usize % 3]],
                number::NyuSetWindowIcon => &[good[11], [0, own][flags as usize % 2], flags % 100],
                number::NyuOpenSound => {
                    NtClose(songs[1]);
                    &[&raw mut songs[1] as u64, flags % 1000]
                }
                number::NyuWriteSound => &[songs[0], own, flags % 100],
                number::NyuControlSound => &[songs[0], 1 + flags % 5, [0, 1, flags / 8 % 0x1_0000][flags as usize / 8 % 3]],
                number::NyuTimers => &[own, 0, data, 256, result],
                number::NyuReadSound => &[songs[2], data, flags % 60, result],
                number::NyuMicrophone => &[0, data, 256, result],
                number::NyuQuerySound => &[[0, songs[0]][flags as usize % 2], data],
                number::NyuCreateSocket => &[at_net(5), flags % 5],
                number::NyuQueryNetwork => &[data],
                number::NyuQueryClock => &[data],
                number::NyuQueryAccounts => &[data, 256, result],
                // Ein leerer Weg geht immer, alles andere wäre kein Zertifikat.
                number::NyuCheckRevoked => &[own, [0, 0, flags % 400][flags as usize % 3], flags / 8 % 2, data, 0],
                number::NyuWriteEvent => &[&raw const EVENT as u64, b"Quelle\0Text\0".as_ptr() as u64, 0],
                number::NyuQueryEvents => &[[0, 2, 3][flags as usize % 3], u32::MAX.into(), data, 256, result],
                number::NyuSetLockLook => &[&raw const LOOK as u64, [0, picture][flags as usize & 1], screen[16].into(), screen[17].into()],
                number::NyuAcceptFiles => &[good[11], flags % 2],
                number::NyuNotify => &[[NOTIFY_SHOW, NOTIFY_SHOW | NOTIFY_MODERN, NOTIFY_SHOW | NOTIFY_NOW, NOTIFY_HIDE, NOTIFY_HIDE | NOTIFY_FORGET][flags as usize % 5].into(),
                    good[11], 0x8003, flags / 8 % 3, &raw const desk_name as u64, &raw const desk_name as u64],
                number::NyuTray => &[(1 + flags as u32 % 4).into(), good[11], flags / 4 % 3, 0x8003, flags / 16 % 32 | [0, 3, 4][flags as usize / 512 % 3] << TRAY_VERSION,
                    [0, own][flags as usize / 2048 % 2], &raw const desk_name as u64, data],
                number::NyuSetOption => &[1 + flags % 3, flags / 4 % 2],
                number::NyuQueryFirewall | number::NyuQueryShield | number::NyuQueryAgents => &[data, 256, result],
                // Nur nachsehen, denn mit gültigem Ziel schriebe später noch jemand in diesen Speicher.
                number::NyuWaitRequest => &[data, time],
                number if (number::NyuControlSocket..=number::NyuReadSocketEvents).contains(&number)
                    || (number::NyuStartRequest..=number::NyuBindSocket).contains(&number) => {
                    if flags % 8 == 0 || nets[0] == 0 {
                        socket_pair(&mut nets, flags / 64 % 2 == 1);
                    }
                    let one = nets[1 + flags as usize / 8 % 3];
                    match number {
                        number::NyuControlSocket => &[nets[3], 1 + flags / 32 % 6, at_net(13), flags / 256 % 4],
                        number::NyuAcceptSocket => {
                            let mut fresh = 0;
                            NyuCreateSocket(&mut fresh, net::SOCKET_STREAM | if (&raw const nets[16]).cast::<net::SocketAddress>().read().as_v4().is_some() { 0 } else { net::SOCKET_SIX });
                            NyuControlSocket(fresh, net::SOCKET_CONNECT, &raw const nets[16] as *const _, 0);
                            NtClose(fresh);
                            &[nets[0], at_net(2), data]
                        }
                        number::NyuSendSocket => &[one, own, flags % 3000, [0, at_net(13)][flags as usize / 64 % 2], result],
                        number::NyuReceiveSocket => &[one, data, 128, flags / 64 % 2, result, small],
                        number::NyuQuerySocket => &[one, data],
                        number::NyuPollSockets => {
                            (nets[6], nets[7]) = (one, flags % 128);
                            &[at_net(6), 1, time]
                        }
                        number::NyuWatchSocket => &[one, good[0], 1 + flags / 64 % 3],
                        number::NyuStartRequest | number::NyuCancelRequest => {
                            // Senden, empfangen, abbrechen, manchmal am Port
                            parts = net::SocketBuffer { length: 1 + flags as u32 / 64 % 256, unused: 0, data: arrived.as_mut_ptr() as u64 };
                            request = net::SocketRequest { kind: (flags / 16 % 2) as u32, overlapped: &raw mut order as u64, buffers: &raw const parts as u64,
                                count: 1, port: [0, good[9]][flags as usize / 32 % 2], ..Default::default() };
                            if flags / 128 % 3 == 0 {
                                // Im Hintergrund geöffnet: die Pipe mit Namen, sonst eine eigene Datei
                                order = [0; 4];
                                let target = if flags / 512 % 2 == 0 { lines[2] } else {
                                    NtClose(core::mem::replace(&mut nets[12], 0));
                                    NtCreateFile(&mut nets[12], GENERIC_READ | GENERIC_WRITE, &own_attributes, &mut [0; 2], 0, 0, 7, FILE_OPEN_IF, 0, 0, 0);
                                    nets[12]
                                };
                                if target == lines[2] && flags / 1024 % 2 == 0 {
                                    request.kind = net::REQUEST_ACCEPT;
                                }
                                if number == number::NyuCancelRequest {
                                    NyuStartRequest(target, &request, &mut 0);
                                    &[target, 0, flags % 2]
                                } else {
                                    &[target, &raw const request as u64, result]
                                }
                            } else if number == number::NyuCancelRequest {
                                order = [0; 4];
                                request.kind = net::REQUEST_RECEIVE;
                                NyuStartRequest(nets[3], &request, &mut 0);
                                &[nets[3], 0, flags % 2]
                            } else {
                                order = [0; 4];
                                &[one, &raw const request as u64, result]
                            }
                        }
                        number::NyuBindSocket => {
                            let mut fresh = 0;
                            NyuCreateSocket(&mut fresh, 1);
                            NtClose(core::mem::replace(&mut nets[4], fresh));
                            &[fresh, good[9], flags, flags % 4]
                        }
                        _ => {
                            NyuWatchSocket(one, good[0], 3);
                            &[one, [0, good[0]][flags as usize / 64 % 2], data]
                        }
                    }
                }
                _ => &[],
            };
            values[..valid.len()].copy_from_slice(valid);
            // Angehalten würde das neue Programm für immer liegen bleiben.
            if wild < valid.len() && (number as u32, wild) != (number::NtCreateUserProcess, 7) {
                values[wild] = wrong;
            }
        }
        // Sonst ginge der PC mitten im Test aus. So gibt es die Nummer nicht.
        if number as u32 == number::NyuEndSession {
            values[0] |= 4;
        }
        // Wer sich selbst anhält, kommt nicht weiter.
        let whole = number as u32 == number::NtSuspendProcess && values[0] == CURRENT_PROCESS;
        if (whole || number as u32 == number::NtSuspendThread && values[0] == CURRENT_THREAD) && !rare(100) {
            continue;
        }
        asm!(
            "sub rsp, 0x80",
            "mov rax, [{v} + 32]", "mov [rsp + 0x28], rax",
            "mov rax, [{v} + 40]", "mov [rsp + 0x30], rax",
            "mov rax, [{v} + 48]", "mov [rsp + 0x38], rax",
            "mov rax, [{v} + 56]", "mov [rsp + 0x40], rax",
            "mov rax, [{v} + 64]", "mov [rsp + 0x48], rax",
            "mov rax, [{v} + 72]", "mov [rsp + 0x50], rax",
            "mov rax, [{v} + 80]", "mov [rsp + 0x58], rax",
            "mov rax, [{v} + 88]", "mov [rsp + 0x60], rax",
            "mov rax, [{v} + 96]", "mov [rsp + 0x68], rax",
            "mov rax, [{v} + 104]", "mov [rsp + 0x70], rax",
            "mov rax, {n}", "syscall", "add rsp, 0x80",
            v = in(reg) values.as_ptr(), n = in(reg) number, in("r10") values[0],
            in("rdx") values[1], in("r8") values[2], in("r9") values[3],
            out("rax") _, out("rcx") _, out("r11") _,
        );
    }
}
