// SPDX-License-Identifier: GPL-2.0-or-later
//! 32-Bit-Programme aus Sicht des Kernels. Sie entstehen hier Byte für Byte, einen Übersetzer dafür braucht es nicht.
#![allow(bad_asm_style)]
use super::soon;
use crate::{fat, memory::space::Space, pe, println, process::{new_session, Launch, Process}, security::Token};
use alloc::{sync::Arc, vec::Vec};
use core::arch::global_asm;
use nt::Status;

// Alles hier läuft an jeder Adresse. `gate` macht einen Systemaufruf: Nummer in eax, in esi die Adresse der Werte mit je
// 64 Bit. Dafür wechselt es kurz in den 64-Bit-Modus, einen eigenen Weg für 32 Bit hat der Kernel nicht.
global_asm!(
    r#"
    .section .rodata.thirty_two, "a"
    .balign 16
    .global code_32, code_32_end
    code_32:
    .code32
    /* Zählt den Abstand zweier Stellen dazu. Die Schreibweise von Intel kann das hier nicht. */
    .macro SHIFT register to from
        .att_syntax prefix
        addl $(\to - \from), %\register
        .intel_syntax noprefix
    .endm
    gate:
        push ebp
        push ebx
        push edi
        mov ebp, esp
        and esp, -16
        sub esp, 0x70
        call gate_here
    gate_here:
        pop ecx
        mov ebx, ecx
        SHIFT ebx gate_back gate_here
        SHIFT ecx gate_64 gate_here
        push 0x33
        push ecx
        retf
    .code64
    gate_64:
        mov esp, esp
        mov esi, esi
        .irp i, 4,5,6,7,8,9,10
        mov rcx, [rsi + 8 * \i]
        mov [rsp + 0x28 + 8 * (\i - 4)], rcx
        .endr
        mov r10, [rsi]
        mov rdx, [rsi + 8]
        mov r8, [rsi + 16]
        mov r9, [rsi + 24]
        syscall
        sub rsp, 8
        mov [rsp], ebx
        mov dword ptr [rsp + 4], 0x23
        retf
    .code32
    gate_back:
        mov esp, ebp
        pop edi
        pop ebx
        pop ebp
        ret

    /* Beendet das Programm mit eax. */
    leave_32:
        sub esp, 88
        mov dword ptr [esp], -1
        mov dword ptr [esp + 4], -1
        mov [esp + 8], eax
        mov dword ptr [esp + 12], 0
        mov esi, esp
        mov eax, 1
        call gate
        ud2

    .macro CHECK condition number
        mov eax, \number
        \condition 66f
        jmp leave_32
    66:
    .endm
    .macro PROGRAM name
        .global \name
        \name:
    .endm

    PROGRAM p32_rechnen
        mov ax, cs
        cmp ax, 0x23
        CHECK je 1
        mov ebx, [esp + 4]
        cmp ebx, fs:[0x30]
        CHECK je 2
        mov ecx, fs:[0x18]
        cmp ecx, [ecx + 0x18]
        CHECK je 3
        call base_here
    base_here:
        pop edi
        SHIFT edi code_32 base_here
        lea eax, [edi - 0x1000]
        cmp [ebx + 8], eax
        CHECK je 4
        /* Mit 64 Bit wäre das nur ein Vorsatz. */
        mov eax, 7
        .byte 0x40
        cmp eax, 8
        CHECK je 5
        mov edx, [ebx + 0x10]
        mov edx, [edx + 0x44]
        cmp word ptr [edx], 'z'
        CHECK je 6
        cmp esp, fs:[4]
        CHECK jb 7
        cmp esp, fs:[8]
        CHECK ja 7
        /* Diese Zahl hat der Lader angepasst. */
        mov eax, edi
        SHIFT eax moved_32 code_32
        cmp [eax], edi
        CHECK je 8
        mov ebx, fs:[0x24]
        mov edi, 300
    rounds:
        sub esp, 88
        mov esi, esp
        mov eax, 13
        call gate
        add esp, 88
        cmp ebx, fs:[0x24]
        CHECK je 9
        mov ax, 0x53
        mov fs, ax
        cmp ebx, fs:[0x24]
        CHECK je 10
        dec edi
        jnz rounds
        mov eax, 1234
        jmp leave_32
        .global moved_32
        .balign 4
    moved_32:
        .long 0x401000

    PROGRAM p32_syscall
        mov eax, 1
        syscall
        jmp p32_syscall
    PROGRAM p32_sysenter
        mov ecx, esp
        sysenter
        jmp p32_sysenter
    PROGRAM p32_int2e
        int 0x2e
    PROGRAM p32_int80
        int 0x80
    PROGRAM p32_null
        mov eax, [16]
    PROGRAM p32_stapel
        push eax
        jmp p32_stapel
    PROGRAM p32_int3
        int3
    PROGRAM p32_division
        xor ecx, ecx
        div ecx
    PROGRAM p32_hlt
        hlt
    PROGRAM p32_daten
        call data_here
    data_here:
        pop eax
        SHIFT eax code_32 data_here
        add eax, 0x1000
        jmp eax
    /* Nur ein Sprung in den Kernelcode, mit und ohne Vorwand */
    PROGRAM p32_kern
        push 0x10
        push 0x1000
        retf
    /* Der Fehler passiert im 64-Bit-Modus. */
    PROGRAM p32_lang
        call lang_here
    lang_here:
        pop ecx
        SHIFT ecx lang_64 lang_here
        push 0x33
        push ecx
        retf
    .code64
    lang_64:
        mov rax, 0xffff800000000000
        mov rax, [rax]
    .code32
    /* Kaputte Segmente und seltsame Flags stören nur es selbst. */
    PROGRAM p32_flaggen
        xor eax, eax
        mov ds, ax
        mov es, ax
        mov gs, ax
        mov fs, ax
        pushfd
        or dword ptr [esp], 0x44400
        popfd
        mov ecx, 20000000
    turning:
        dec ecx
        jnz turning
        mov eax, 55
        jmp leave_32

    /* Wie oft gibt es 1 GiB am Stück? */
    PROGRAM p32_speicher
        xor edi, edi
    another:
        sub esp, 104
        mov dword ptr [esp + 88], 0
        mov dword ptr [esp + 92], 0
        mov dword ptr [esp + 96], 0x40000000
        mov dword ptr [esp + 100], 0
        mov dword ptr [esp], -1
        mov dword ptr [esp + 4], -1
        lea eax, [esp + 88]
        mov [esp + 8], eax
        mov dword ptr [esp + 12], 0
        mov dword ptr [esp + 16], 0
        mov dword ptr [esp + 20], 0
        lea eax, [esp + 96]
        mov [esp + 24], eax
        mov dword ptr [esp + 28], 0
        mov dword ptr [esp + 32], 0x2000
        mov dword ptr [esp + 36], 0
        mov dword ptr [esp + 40], 4
        mov dword ptr [esp + 44], 0
        mov esi, esp
        mov eax, 5
        call gate
        test eax, eax
        jnz enough
        cmp dword ptr [esp + 92], 0
        CHECK je 100
        inc edi
        cmp edi, 5
        jb another
    enough:
        mov eax, edi
        jmp leave_32

    /* Ein Thread mit einem Einstieg über 4 GiB, danach ein richtiger */
    PROGRAM p32_thread
        mov ebx, 1
    start_one:
        sub esp, 96
        mov edi, esp
        mov ecx, 24
        xor eax, eax
        rep stosd
        lea eax, [esp + 88]
        mov [esp], eax
        mov dword ptr [esp + 8], 0x1fffff
        mov dword ptr [esp + 24], -1
        mov dword ptr [esp + 28], -1
        call thread_here
    thread_here:
        pop eax
        SHIFT eax second thread_here
        mov [esp + 32], eax
        mov [esp + 36], ebx
        mov dword ptr [esp + 40], 5
        mov esi, esp
        mov eax, 3
        call gate
        test ebx, ebx
        jz sleeping
        cmp eax, 0xc000000d
        CHECK je 101
        xor ebx, ebx
        jmp start_one
    sleeping:
        test eax, eax
        CHECK jz 102
    waiting:
        sub esp, 88
        mov esi, esp
        mov eax, 13
        call gate
        add esp, 88
        jmp waiting
    second:
        cmp dword ptr [esp + 4], 5
        CHECK je 103
        mov ecx, fs:[0x18]
        cmp ecx, [ecx + 0x18]
        CHECK je 104
        mov eax, 77
        jmp leave_32

    /* Die nachgestellte `ntdll`: startet das Programm und prüft, was sie über seinen Fehler erfährt. */
    PROGRAM p32_bibliothek
        cmp dword ptr [esp + 12], 1
        je failed
        push [esp + 8]
        call [esp + 8]
    failed:
        mov ebx, [esp + 4]
        mov edi, [esp + 8]
        cmp dword ptr [ebx], 0xc0000005
        CHECK je 110
        cmp dword ptr [ebx + 16], 2
        CHECK je 111
        cmp dword ptr [ebx + 20], 1
        CHECK je 112
        cmp dword ptr [ebx + 24], 0x18
        CHECK je 113
        mov eax, [ebx + 12]
        cmp eax, [edi + 0xb8]
        CHECK je 114
        cmp dword ptr [edi + 0xb0], 0x11223344
        CHECK je 115
        cmp dword ptr [edi + 0xa4], 0x55667788
        CHECK je 116
        cmp dword ptr [edi + 0xbc], 0x23
        CHECK je 117
        cmp word ptr [edi + 0x1c + 8], 0x3fff
        CHECK je 118
        cmp dword ptr [edi + 0x1c + 32], 0x80000000
        CHECK je 119
        cmp word ptr [edi + 0x1c + 36], 0x3fff
        CHECK je 120
        /* Weiter hinter dem Befehl, mit den alten Registern */
        cmp dword ptr [edi + 0xac], 0x10
        CHECK je 121
        test esp, 15
        CHECK jz 122
        mov eax, 88
        jmp leave_32
    PROGRAM p32_fehler
        mov eax, 0x11223344
        mov ebx, 0x55667788
        mov ecx, 0x10
        fld1
        mov [ecx + 8], eax
    code_32_end:
    .code64
    .text
    "#
);
extern "C" {
    static code_32: u8;
    static code_32_end: u8;
    static moved_32: u8;
}
macro_rules! programs {
    ($($name:ident)*) => { extern "C" { $(static $name: u8;)* } };
}
programs! { p32_rechnen p32_syscall p32_sysenter p32_int2e p32_int80 p32_null p32_stapel p32_int3 p32_division p32_hlt p32_daten p32_kern
    p32_lang p32_flaggen p32_speicher p32_thread p32_bibliothek p32_fehler }

#[derive(Clone, Copy, Default)]
struct Look {
    library: bool,
    /// Braucht die `ntdll`
    normal: bool,
    /// Kommt mit Adressen ab 2 GiB zurecht
    large: bool,
    /// Darf nicht verschoben werden
    fixed: bool,
}
const BASE: u32 = 0x40_0000;
const OPTIONAL: usize = 0x40 + 24;
const DIRECTORIES: usize = OPTIONAL + 96;
const SECTIONS: usize = OPTIONAL + 224;
const TABLE: usize = 0x1600;

/// Baut eine PE-Datei mit dem Einstieg an `entry`.
fn image(entry: *const u8, look: Look) -> Vec<u8> {
    let begin = &raw const code_32 as usize;
    let code = unsafe { core::slice::from_raw_parts(&raw const code_32, &raw const code_32_end as usize - begin) };
    assert!(code.len() <= 0x1000);
    let mut file = alloc::vec![0u8; 0x1800];
    let mut put = |at: usize, bytes: &[u8]| file[at..at + bytes.len()].copy_from_slice(bytes);
    let numbers = |values: &[u32]| values.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>();
    put(0, b"MZ");
    put(0x3c, &[0x40]);
    put(0x40, b"PE\0\0\x4c\x01\x03\0");
    let traits = 0x102 | u32::from(look.library) << 13 | u32::from(look.large) << 5 | u32::from(look.fixed);
    put(0x40 + 20, &numbers(&[224 | traits << 16]));
    put(OPTIONAL, &[0x0b, 1]);
    put(OPTIONAL + 16, &numbers(&[0x1000 + (entry as usize - begin) as u32]));
    // Wunschadresse, Ausrichtung im Speicher und in der Datei
    put(OPTIONAL + 28, &numbers(&[BASE, 0x1000, 0x200]));
    put(OPTIONAL + 56, &numbers(&[0x4000, 0x400]));
    put(OPTIONAL + 68, &[if look.normal { 3 } else { 1 }]);
    put(OPTIONAL + 72, &numbers(&[0x2_0000]));
    put(OPTIONAL + 92, &numbers(&[16]));
    if !look.fixed {
        put(DIRECTORIES + 5 * 8, &numbers(&[0x3000, 12]));
    }
    for (i, [size, place, length, raw, flags]) in [[0x1000, 0x1000, 0x1000, 0x400, 0x6000_0020], [0x1000, 0x2000, 0x200, 0x1400, 0xc000_0040],
        [0x1000, 0x3000, 0x200, TABLE as u32, 0x4200_0040]].into_iter().enumerate() {
        put(SECTIONS + 40 * i + 8, &numbers(&[size, place, length, raw]));
        put(SECTIONS + 40 * i + 36, &numbers(&[flags]));
    }
    put(0x400, code);
    put(0x1400, &[0xc3; 16]);
    put(TABLE, &numbers(&[0x1000, 12, 0x3000 | (&raw const moved_32 as usize - begin) as u32]));
    file
}
fn start(entry: *const u8, look: Look) -> Result<Arc<Process>, Status> {
    let file = image(entry, look);
    Process::launch(Launch { name: "zweiunddreissig", path: r"C:\Programme\zweiunddreissig.exe", file: &&file[..], arguments: "",
        directory: r"C:\Benutzer\Nutzer", token: Arc::new(Token::user()), tab: None, session: new_session(), ends: [None, None, None], chosen: false, starter: None })
}
fn expect(what: &str, process: Arc<Process>, wanted: &[Status]) {
    assert!(process.finished.wait(soon(20_000)), "32 Bit, {what}: hängt");
    let status = process.status();
    assert!(wanted.contains(&status), "32 Bit, {what}: 0x{:x} statt 0x{:x}", status.0, wanted[0].0);
}

pub fn run() {
    use Status as S;
    let plain = Look::default();
    let go = |what: &str, entry: *const u8, look: Look, wanted: &[Status]| {
        let process = start(entry, look).unwrap_or_else(|status| panic!("32 Bit, {what} startet nicht: 0x{:x}", status.0));
        expect(what, process, wanted);
    };
    for look in [plain, Look { fixed: true, ..plain }, Look { large: true, ..plain }] {
        go("rechnen", &raw const p32_rechnen, look, &[S(1234)]);
    }
    // Mehrere abwechselnd: Jedes muss seinen eigenen TEB behalten, auch neben 64-Bit-Programmen.
    let others: Vec<_> = (1..=2).map(|i| super::programs::start(&alloc::format!("rechner {i}"))).collect();
    let all: Vec<_> = (0..4).map(|_| start(&raw const p32_rechnen, plain).ok().unwrap()).collect();
    all.into_iter().for_each(|process| expect("rechnen, vier zugleich", process, &[S(1234)]));
    others.into_iter().for_each(|process| expect("daneben", process, &[S::SUCCESS]));

    for (what, entry, wanted) in [
        ("syscall", &raw const p32_syscall, &[S::ILLEGAL_INSTRUCTION][..]),
        // Je nach Hersteller der CPU
        ("sysenter", &raw const p32_sysenter, &[S::ACCESS_VIOLATION, S::ILLEGAL_INSTRUCTION]),
        ("int 2e", &raw const p32_int2e, &[S::ACCESS_VIOLATION]),
        ("int 80", &raw const p32_int80, &[S::ACCESS_VIOLATION]),
        ("Nullzeiger", &raw const p32_null, &[S::ACCESS_VIOLATION]),
        ("Stapel", &raw const p32_stapel, &[S::STACK_OVERFLOW]),
        ("Haltepunkt", &raw const p32_int3, &[S::BREAKPOINT]),
        ("Division", &raw const p32_division, &[S::INTEGER_DIVIDE_BY_ZERO]),
        ("hlt", &raw const p32_hlt, &[S::PRIVILEGED_INSTRUCTION]),
        ("Daten ausführen", &raw const p32_daten, &[S::ACCESS_VIOLATION]),
        ("Kernelcode", &raw const p32_kern, &[S::ACCESS_VIOLATION]),
        ("Fehler mit 64 Bit", &raw const p32_lang, &[S::ACCESS_VIOLATION]),
        ("Flaggen", &raw const p32_flaggen, &[S(55)]),
        ("Speicher", &raw const p32_speicher, &[S(1)]),
        ("Thread", &raw const p32_thread, &[S(77)]),
    ] {
        go(what, entry, plain, wanted);
    }
    // Programme und Stapel liegen knapp unter 2 GiB. In jeder Hälfte bleibt so 1 GiB am Stück.
    go("Speicher bis 2 GiB", &raw const p32_speicher, plain, &[S(1)]);
    go("Speicher bis 4 GiB", &raw const p32_speicher, Look { large: true, ..plain }, &[S(2), S(3)]);

    // Ohne die 32-Bit-Bibliotheken läuft ein gewöhnliches Programm nicht. Die echte liegt so lange woanders.
    let normal = Look { normal: true, ..plain };
    let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let (place, aside) = (wide(r"C:\Windows\SysWOW64\ntdll.dll"), wide(r"C:\Windows\SysWOW64\ntdll.alt"));
    let request = fat::Request { access: nt::access::DELETE | nt::access::SYNCHRONIZE, ..fat::Request::reading() };
    let (real, ..) = fat::open_as(&place, None, &request).unwrap();
    real.rename(&aside[2..], false, None).unwrap();
    assert!(start(&raw const p32_fehler, normal).err() == Some(S::INVALID_IMAGE_FORMAT));
    let library = image(&raw const p32_bibliothek, Look { library: true, ..plain });
    fat::replace(r"C:\Windows\SysWOW64\ntdll.dll", r"C:\Windows\SysWOW64\neu.dll", &library).unwrap();
    go("Ausnahme", &raw const p32_fehler, normal, &[S(88)]);
    real.rename(&place[2..], true, None).unwrap();

    files();
    println!("Test 32 Bit: OK");
}

/// Programme für .NET: Wer für jeden Prozessor gebaut ist, läuft mit 64 Bit und findet dann auch so einen Kopf vor.
fn dot_net() {
    use Status as S;
    const HEADER: u32 = 0x2100;
    const NEW_SECTIONS: usize = SECTIONS + 16;
    let built = |version: u32, flags: u32, fixed: bool| {
        let mut file = image(&raw const p32_rechnen, Look { fixed, normal: true, ..Look::default() });
        let mut put = |at: usize, value: u32| file[at..at + 4].copy_from_slice(&value.to_le_bytes());
        put(DIRECTORIES + 14 * 8, HEADER);
        put(DIRECTORIES + 14 * 8 + 4, 72);
        let at = (HEADER - 0x2000) as usize + 0x1400;
        put(at, 72);
        put(at + 4, version);
        put(at + 16, flags);
        file
    };
    const NOW: u32 = 5 << 16 | 2;
    // Fassung, Merkmale, dann ob es mit 32 Bit läuft
    for (what, version, flags, fixed, is_32) in [("AnyCPU", NOW, 1, false, false), ("AnyCPU ohne Relokationen", NOW, 1, true, false), ("lieber 32 Bit", NOW, 0x2_0003, false, true),
        ("nur 32 Bit", NOW, 3, false, true), ("mit echtem Code", NOW, 0, false, true), ("alt", 2, 1, false, true)] {
        let mut space = Space::new().unwrap();
        let file = built(version, flags, fixed);
        let Ok(loaded) = pe::load(&&file[..], &mut space, pe::Kind::Program { fixed: true, base: None, clear: None }) else { panic!(".NET, {what}: lädt nicht") };
        assert!(loaded.is_32 == is_32, ".NET, {what}: 32 Bit {}", loaded.is_32);
        let mut head = [0u8; 0x400];
        space.read(loaded.base, &mut head).unwrap();
        let word = |at: usize| u16::from_le_bytes([head[at], head[at + 1]]);
        let (magic, size) = if is_32 { (0x10b, 224) } else { (0x20b, 240) };
        // Der Prozessor bleibt stehen, die Abschnitte rücken nach.
        assert!((word(OPTIONAL), word(0x40 + 20), word(0x44)) == (magic, size, 0x14c), ".NET, {what}: Kopf");
        if !is_32 {
            let at = |at: usize| u64::from_le_bytes(head[at..at + 8].try_into().unwrap());
            assert!(at(OPTIONAL + 24) == loaded.base && at(OPTIONAL + 72) == 0x2_0000, ".NET, {what}: Adressen");
            assert!(at(OPTIONAL + 112 + 14 * 8) == u64::from(HEADER) | 72 << 32, ".NET, {what}: Verzeichnis");
            assert!(head[NEW_SECTIONS..NEW_SECTIONS + 120] == file[SECTIONS..SECTIONS + 120], ".NET, {what}: Abschnitte");
        }
    }
    // Ein Kopf am Rand der Datei zählt nicht.
    let load = |file: &[u8]| pe::load(&file, &mut Space::new().unwrap(), pe::Kind::Program { fixed: true, base: None, clear: None }).map_or_else(|status| status, |_| S::SUCCESS);
    let good = built(NOW, 1, false);
    for place in [0, 0xfff, 0x21c0, 0x2ff0, 0x3fff, 0x7fff_fff0, 0xffff_fff0u32] {
        let mut file = good.clone();
        file[DIRECTORIES + 14 * 8..][..4].copy_from_slice(&place.to_le_bytes());
        assert!(load(&file) == S::INVALID_IMAGE_FORMAT, ".NET bei 0x{place:x}");
    }
    let mut file = good.clone();
    for i in (0..SECTIONS + 120).chain(0x1500..0x1548) {
        for value in [0, 0x7f, 0xff, good[i] ^ 0x80] {
            file[i] = value;
            let _ = load(&file);
        }
        file[i] = good[i];
    }
}
/// Kaputte Dateien und solche, die nicht zusammenpassen
fn files() {
    use Status as S;
    let good = image(&raw const p32_rechnen, Look::default());
    let load = |file: &[u8]| pe::load(&file, &mut Space::new().unwrap(), pe::Kind::Program { fixed: true, base: None, clear: None }).map(|image| image.base);
    let bases: Vec<_> = (0..8).map(|_| load(&good).ok().unwrap()).collect();
    assert!(bases.iter().all(|&base| base < 0x7ffe_0000) && bases.iter().any(|&base| base != bases[0]), "{bases:x?}");
    for (what, at, value, wanted) in [
        ("Prozessor", 0x44, 0x3_8664, S::INVALID_IMAGE_FORMAT),
        ("Art", OPTIONAL, 0x20b, S::INVALID_IMAGE_FORMAT),
        ("Größe", OPTIONAL + 56, 0, S::INVALID_IMAGE_FORMAT),
        ("Importe", DIRECTORIES + 8 + 4, 40, S::DLL_NOT_FOUND),
        (".NET", DIRECTORIES + 14 * 8 + 4, 40, S::NOT_SUPPORTED),
        ("Code beschreibbar", SECTIONS + 36, 0xe000_0020, S::SUCCESS),
        ("Block zu lang", TABLE + 4, 14, S::INVALID_IMAGE_FORMAT),
        ("Ziel außerhalb", TABLE, 0x7fff_f000, S::INVALID_IMAGE_FORMAT),
        ("Relokation mit 64 Bit", TABLE + 8, 0xa000, S::INVALID_IMAGE_FORMAT),
        ("Ziel über das Ende", TABLE + 8, 0x3000, S::SUCCESS),
    ] {
        let mut file = good.clone();
        file[at..at + 4].copy_from_slice(&u32::to_le_bytes(value));
        let status = load(&file).map_or_else(|status| status, |_| S::SUCCESS);
        assert!(status == wanted, "32 Bit, {what}: 0x{:x} statt 0x{:x}", status.0, wanted.0);
    }
    dot_net();
    // Eine 32-Bit-Bibliothek kommt nie in ein 64-Bit-Programm.
    let library = image(&raw const p32_bibliothek, Look { library: true, ..Look::default() });
    assert!(pe::load(&&library[..], &mut Space::new().unwrap(), pe::Kind::First { entry: None }).err() == Some(S::INVALID_IMAGE_FORMAT));
    // Zufällige Schäden: Das Ergebnis ist egal, der Kernel darf nur nicht stolpern.
    (0..good.len()).step_by(37).for_each(|length| { let _ = load(&good[..length]); });
    let mut file = good.clone();
    for i in (0..SECTIONS + 120).chain(TABLE..TABLE + 16) {
        for value in [0, 0x7f, 0xff, good[i] ^ 0x80] {
            file[i] = value;
            let _ = load(&file);
        }
        file[i] = good[i];
    }
}
