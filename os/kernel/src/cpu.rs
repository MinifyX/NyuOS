// SPDX-License-Identifier: GPL-2.0-or-later
//! Schutzfunktionen der CPU und Umgehung bekannter CPU-Fehler.
//!
//! | Gefahr | Schutz |
//! |---|---|
//! | Kernel führt Programmcode aus | SMEP |
//! | Kernel greift versehentlich auf Programmspeicher zu | SMAP |
//! | Programm erfährt Kernel-Adressen über SGDT und Co. | UMIP |
//! | Meltdown | eigene Seitentabellen für Programme, siehe `memory::space` |
//! | Spectre v2 | IBRS, dazu IBPB beim Wechsel zwischen Prozessen |
//! | Retbleed und SRSO (AMD Zen 1 bis 4) | IBPB bei jedem Eintritt in den Kernel, dazu der Rücksprungstapel gefüllt |
//! | Speculative Store Bypass (Spectre v4) | SSBD, solange ein eingesperrtes Programm läuft, siehe `confine` |
//! | Reste in CPU-Puffern (MDS) | `verw` vor jeder Rückkehr ins Programm |
//! | Reste in breiten Registern (Downfall, Zenbleed) | Microcode bei Intel, ein Schalter bei Zen 2 |
//!
//! Teilen sich zwei Threads einen Kern, sehen sie auf manchen CPUs die Puffer des anderen. Dort nutzt `cores` nur einen davon.
//!
//! Noch offen: SSBD fehlt auf AMD vor Zen 2, wo es nur ein nicht dokumentiertes Bit gibt.
use crate::{interrupts::{self, FORGET_ON_ENTRY, IBRS_ON_ENTRY, SMAP}, port::{read_msr, write_msr}, println};
use core::{arch::{asm, x86_64::{__cpuid, __cpuid_count}},
    sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering::Relaxed}};

const EFER: u32 = 0xc000_0080;
const SPEC_CTRL: u32 = 0x48;
const PRED_CMD: u32 = 0x49;
const ARCH_CAPABILITIES: u32 = 0x10a;
/// AMD: Bit 1 lässt `lfence` die Spekulation anhalten.
const DECODE_CONFIG: u32 = 0xc001_1029;
const IBRS: u64 = 1;
const STIBP: u64 = 2;
const SSBD: u8 = 4;

static ISOLATE_KERNEL: AtomicBool = AtomicBool::new(false);
static PREDICTOR_BARRIER: AtomicBool = AtomicBool::new(false);
/// IBPB lässt den Rücksprungstapel stehen, wie auf AMD vor Zen 5.
static RETURNS_STAY: AtomicBool = AtomicBool::new(false);
static SIBLINGS_LEAK: AtomicBool = AtomicBool::new(true);
static SIBLINGS_TEACH: AtomicBool = AtomicBool::new(false);
/// Was `init` herausgefunden hat und auf jedem Kern gleich eingestellt sein muss
static CONTROL: AtomicU64 = AtomicU64::new(0);
static FEATURES: AtomicU64 = AtomicU64::new(0);
static SPECULATION: AtomicU64 = AtomicU64::new(NOTHING);
const NOTHING: u64 = u64::MAX;
/// Was in Programmen gilt, ohne SSBD
static OUTSIDE: AtomicU8 = AtomicU8::new(0);
/// Die CPU hat SSBD.
static STORES: AtomicBool = AtomicBool::new(false);
/// Sie liest gar nicht erst an älteren Schreibzugriffen vorbei.
static STORES_SAFE: AtomicBool = AtomicBool::new(false);
static SERIALIZE: AtomicBool = AtomicBool::new(false);
/// Zen 2 zeigt mit `vzeroupper` sonst Register anderer Programme (Zenbleed). Dieses Bit verhindert es auch ohne neuen Microcode.
static ZENBLEED: AtomicBool = AtomicBool::new(false);
/// Programme dürfen AVX benutzen, `FloatState` sichert dann auch die oberen Hälften der Register.
static WIDE: AtomicBool = AtomicBool::new(false);

/// Was die CPU mit `xsave` sichert: Gleitkomma, SSE und AVX. AVX-512 fehlt noch.
pub const WIDE_PARTS: u64 = 7;
/// Hier steht in `FloatState`, welche Teile belegt sind, dahinter kommen die oberen Hälften.
pub const WIDE_AT: usize = 512;
/// Gleitkomma-, SSE- und AVX-Register im Format von `xsave`, vorn dasselbe wie bei `fxsave`. Der Kernel benutzt sie nicht,
/// sie gehören immer dem zuletzt gelaufenen Programm.
#[repr(C, align(64))]
pub struct FloatState(pub [u8; WIDE_AT + nt::WIDE_SIZE]);
impl FloatState {
    /// Grundzustand wie unter Windows.
    pub fn new() -> Self {
        let mut state = [0; WIDE_AT + nt::WIDE_SIZE];
        state[..2].copy_from_slice(&0x027fu16.to_le_bytes());
        state[24..28].copy_from_slice(&0x1f80u32.to_le_bytes());
        state[WIDE_AT] = 3; // Die beiden stehen da, der Rest ist null.
        FloatState(state)
    }
    pub fn save(&mut self) {
        unsafe {
            if has_wide() {
                asm!("xsave64 [{}]", in(reg) self, in("eax") WIDE_PARTS as u32, in("edx") 0, options(nostack));
            } else {
                asm!("fxsave64 [{}]", in(reg) self, options(nostack));
            }
        }
    }
    /// Setzt Gleitkomma- und SSE-Register aus fremder Hand ein. Unbekannte Bits in MXCSR lösten beim Laden eine Ausnahme aus.
    pub fn replace(&mut self, new: &[u8]) {
        self.0[..new.len()].copy_from_slice(new);
        let control = u32::from_le_bytes(new[24..28].try_into().unwrap()) & 0xffbf;
        self.0[24..28].copy_from_slice(&control.to_le_bytes());
        self.0[28..32].fill(0);
        self.0[WIDE_AT] |= 3;
    }
    pub fn load(&self) {
        // `fninit` löscht auch die Fehleradressen, die manche AMD-CPUs sonst stehen
        // lassen. Ein Programm könnte daran ein anderes ausspähen.
        unsafe {
            if has_wide() {
                asm!("fninit", "xrstor64 [{}]", in(reg) self, in("eax") WIDE_PARTS as u32, in("edx") 0, options(nostack));
            } else {
                asm!("fninit", "fxrstor64 [{}]", in(reg) self, options(nostack));
            }
        }
    }
}
pub fn has_wide() -> bool {
    WIDE.load(Relaxed)
}

/// Muss der Kernel aus den Seitentabellen laufender Programme verschwinden?
pub fn isolate_kernel() -> bool {
    ISOLATE_KERNEL.load(Relaxed)
}

/// `force` schaltet alle Umgehungen ein, auch wenn die CPU sie nicht braucht (Tests).
///
/// # Safety
/// Nur einmal beim Start aufrufen, nach `memory::init`.
pub unsafe fn init(force: bool) {
    let (basic, extended) = (__cpuid(0), __cpuid(0x8000_0000).eax);
    let seven = if basic.eax >= 7 {
        let leaf = __cpuid_count(7, 0);
        [leaf.ebx, leaf.ecx, leaf.edx]
    } else {
        [0; 3]
    };
    let has = |register: usize, bit: u32| seven[register] & 1 << bit != 0;
    let amd_speculation = if extended >= 0x8000_0008 { __cpuid(0x8000_0008).ebx } else { 0 };
    let automatic = extended >= 0x8000_0021 && __cpuid(0x8000_0021).eax & 1 << 8 != 0;
    let capabilities = if has(2, 29) { read_msr(ARCH_CAPABILITIES) } else { 0 };

    // „AuthenticAMD“ und „HygonGenuine“ sind nachweislich nicht betroffen.
    let immune = matches!(basic.ebx, 0x6874_7541 | 0x6f67_7948) || capabilities & 1 != 0;
    let isolate = !immune || force;
    ISOLATE_KERNEL.store(isolate, Relaxed);

    let ibrs = has(2, 26) || amd_speculation & 1 << 14 != 0;
    let stibp = has(2, 27) || amd_speculation & 1 << 15 != 0;
    PREDICTOR_BARRIER.store(has(2, 26) || amd_speculation & 1 << 12 != 0 || force, Relaxed);
    // Eine VM stellt das Register womöglich nicht bereit, dort ist es Sache des Wirts.
    // Nur, was die CPU selbst meldet. Ein unbekanntes Bit in SPEC_CTRL löst eine Ausnahme aus.
    STORES.store(has(2, 31) || amd_speculation & 1 << 24 != 0, Relaxed);
    STORES_SAFE.store(capabilities & 1 << 4 != 0 || amd_speculation & 1 << 26 != 0, Relaxed);
    let version = __cpuid(1);
    let family = (version.eax >> 8 & 15) + (version.eax >> 20 & 255);
    let in_vm = version.ecx & 1 << 31 != 0;
    let serializing = extended >= 0x8000_0021 && __cpuid(0x8000_0021).eax & 1 << 2 != 0;
    let amd = matches!(basic.ebx, 0x6874_7541 | 0x6f67_7948);
    SERIALIZE.store(amd && family >= 0x10 && family != 0x11 && !serializing && !in_vm, Relaxed);
    // Auf Zen 1 bis 4 lernen auch Rücksprünge des Kernels von Programmen. IBRS hilft dort nicht, also vergisst die CPU bei jedem Eintritt
    // alles. Das kostet spürbar Tempo. Neuere melden, dass sie nicht betroffen sind (SRSO_NO oder SRSO_USER_KERNEL_NO).
    let more = if extended >= 0x8000_0021 { __cpuid(0x8000_0021).eax } else { 0 };
    let returns = amd && (0x15..=0x1a).contains(&family) && more & 3 << 29 == 0;
    RETURNS_STAY.store(amd && amd_speculation & 1 << 30 == 0 || force, Relaxed);
    if PREDICTOR_BARRIER.load(Relaxed) && (returns || force) {
        FORGET_ON_ENTRY.store(if RETURNS_STAY.load(Relaxed) { 2 } else { 1 }, Relaxed);
    }
    if amd {
        println!("AMD, Familie {family:X}h. Schutz gegen Retbleed und SRSO: {}", match FORGET_ON_ENTRY.load(Relaxed) {
            0 if returns => "fehlt",
            0 => "nicht nötig",
            _ => "an",
        });
    }
    // Ab Zen 3 leert IBPB dafür erst mit neuem Microcode genug. In einer VM ist das Sache des Wirts.
    if returns && !in_vm && (!PREDICTOR_BARRIER.load(Relaxed) || family == 0x19 && more & 1 << 28 == 0) {
        println!("Hinweis: CPU meldet keinen vollen Schutz gegen SRSO, Firmware aktualisieren");
    }
    // Meltdown und Reste in Puffern (MDS). Bit 5 sagt, dass die CPU dafür nicht anfällig ist.
    // Mit Transaktionen (TSX) kommt ein zweiter Weg dazu (TAA), dafür steht Bit 8.
    let buffers = capabilities & 1 << 5 == 0 || has(0, 11) && capabilities & 1 << 8 == 0;
    SIBLINGS_LEAK.store(!amd && buffers, Relaxed);
    SIBLINGS_TEACH.store(!(stibp || automatic || capabilities & 2 != 0), Relaxed);
    if !(automatic || ibrs) || !PREDICTOR_BARRIER.load(Relaxed) {
        println!("Hinweis: CPU ohne Schutz gegen Spectre v2, Firmware aktualisieren");
    }
    let mut efer = read_msr(EFER) | 1; // Systemaufrufe über `syscall`
    let always = if stibp { STIBP } else { 0 };
    if automatic {
        efer |= 1 << 21;
        if stibp {
            SPECULATION.store(always, Relaxed);
        }
    } else if capabilities & 2 != 0 {
        SPECULATION.store(IBRS | always, Relaxed); // neuere CPUs: einmal einschalten genügt
    } else if ibrs || force {
        IBRS_ON_ENTRY.store(true, Relaxed);
        SPECULATION.store(IBRS, Relaxed);
        // Im Programm lernt der zweite Thread desselben Kerns so auch nicht mit.
        OUTSIDE.store(always as u8, Relaxed);
    }
    if !IBRS_ON_ENTRY.load(Relaxed) {
        OUTSIDE.store(match SPECULATION.load(Relaxed) { NOTHING => 0, value => value as u8 }, Relaxed);
    }
    FEATURES.store(efer, Relaxed);

    // XSAVE und AVX, und die oberen Hälften liegen da, wo `FloatState` sie erwartet. AVX-512 bleibt aus.
    let wide = version.ecx >> 26 & 1 != 0 && version.ecx >> 28 & 1 != 0 && basic.eax >= 13 && {
        let (all, upper) = (__cpuid_count(13, 0), __cpuid_count(13, 2));
        u64::from(all.eax) & WIDE_PARTS == WIDE_PARTS && upper.ebx as usize == WIDE_AT + 64 && upper.eax == 256
    };
    WIDE.store(wide, Relaxed);
    let model = version.eax >> 4 & 15 | version.eax >> 12 & 0xf0;
    ZENBLEED.store(amd && family == 0x17 && matches!(model, 0x30..=0x4f | 0x60..=0x7f | 0x90..=0xaf) && !in_vm, Relaxed);
    // Downfall: Auf diesen CPUs von Intel liest `gather` ohne neuen Microcode fremde Register mit. Bit 25 heißt, er ist da.
    let gathers = !amd && family == 6 && matches!(model, 0x4e | 0x55 | 0x5e | 0x6a | 0x6c | 0x7e | 0x8c | 0x8d | 0x8e | 0x9e | 0xa5 | 0xa6 | 0xa7);
    if wide && gathers && !in_vm && capabilities & 3 << 25 == 0 {
        println!("Hinweis: CPU ohne Schutz gegen Downfall, Firmware aktualisieren");
    }

    // Ausdrücklich alles festlegen, was die Firmware hinterlassen haben könnte. Aus ist damit auch RDPMC.
    let mut cr4: u64 = 1 << 5 | 1 << 6 | 1 << 9 | 1 << 10; // PAE, MCE, FXSAVE, SSE-Ausnahmen
    if !isolate {
        cr4 |= 1 << 7; // globale Seiten: Sonst blieben Kernel-Adressen im Puffer
    }
    if wide {
        cr4 |= 1 << 18; // XSAVE
    }
    for (register, bit, flag) in [(1, 2, 11u64), (0, 7, 20), (0, 20, 21)] {
        if has(register, bit) {
            cr4 |= 1 << flag; // UMIP, SMEP, SMAP
        }
    }
    SMAP.store(has(0, 20), Relaxed);
    CONTROL.store(cr4, Relaxed);
    init_core();
}

/// Verrät ein Thread auf dieser CPU etwas an den, mit dem er sich einen Kern teilt?
pub fn siblings_leak() -> bool {
    SIBLINGS_LEAK.load(Relaxed)
}

/// Kann ein Thread die Sprungvorhersage dessen beeinflussen, mit dem er sich einen Kern teilt?
pub fn siblings_teach() -> bool {
    SIBLINGS_TEACH.load(Relaxed)
}

/// # Safety
/// Einmal auf jedem Kern, nach `init` auf dem ersten.
pub unsafe fn init_core() {
    let decode = u64::from(SERIALIZE.load(Relaxed)) << 1 | u64::from(ZENBLEED.load(Relaxed)) << 9;
    if decode != 0 {
        write_msr(DECODE_CONFIG, read_msr(DECODE_CONFIG) | decode);
    }
    let speculation = SPECULATION.load(Relaxed);
    if speculation != NOTHING {
        write_msr(SPEC_CTRL, speculation);
    }
    write_msr(EFER, FEATURES.load(Relaxed));
    let cr4 = CONTROL.load(Relaxed);
    asm!("mov dr7, {}", in(reg) 0x400u64, options(nostack)); // keine Haltepunkte
    let mut cr0: u64;
    asm!("mov cr4, {}", "mov {}, cr0", in(reg) cr4, out(reg) cr0, options(nostack));
    cr0 |= 1 << 1 | 1 << 5 | 1 << 16; // MP, NE, Schreibschutz
    // Gleitkommaeinheit nie abschalten, keine Fehler bei krummen Adressen.
    cr0 &= !(1 << 2 | 1 << 3 | 1 << 18);
    asm!("mov cr0, {}", in(reg) cr0, options(nostack));
    if has_wide() {
        asm!("xsetbv", in("ecx") 0, in("eax") WIDE_PARTS as u32, in("edx") 0, options(nostack));
    }
    interrupts::enable_syscalls();
}

/// Beim Wechsel zu einem anderen Prozess: Er darf unsere Sprungvorhersage nicht
/// beeinflussen und nicht aus der des vorigen lernen.
pub fn forget_predictions() {
    if PREDICTOR_BARRIER.load(Relaxed) {
        unsafe { write_msr(PRED_CMD, 1) };
    }
    if RETURNS_STAY.load(Relaxed) {
        unsafe { interrupts::fill_return_stack() };
    }
}

/// Vor dem Wechsel zu einem Programm. Ein eingesperrtes darf nicht an älteren Schreibzugriffen vorbei lesen: Daran sieht zum Beispiel ein
/// Skript im Browser Daten, die sein Motor vor ihm schützt. Alle übrigen verlören nur Tempo, deshalb gilt es wie bei Linux und Windows nicht für sie.
pub fn confine(core: &interrupts::Core, confined: bool) {
    let value = OUTSIDE.load(Relaxed) | if confined && needs_stores() { SSBD } else { 0 };
    // Sonst stellt es jeder Weg ins Programm selbst ein, weil im Kernel etwas anderes gilt.
    if core.speculation.swap(value, Relaxed) != value && !IBRS_ON_ENTRY.load(Relaxed) {
        unsafe { write_msr(SPEC_CTRL, value.into()) };
    }
}
fn needs_stores() -> bool {
    STORES.load(Relaxed) && !STORES_SAFE.load(Relaxed)
}
/// Kann ein Programm verlangen, dass es so läuft?
pub fn can_confine() -> bool {
    STORES.load(Relaxed) || STORES_SAFE.load(Relaxed)
}
/// Prüft an der CPU selbst, dass `confine` ankommt. `None`: Sie kann es nicht oder braucht es nicht.
#[cfg(feature = "selftest")]
pub fn test() -> Option<()> {
    if !needs_stores() || IBRS_ON_ENTRY.load(Relaxed) {
        return None;
    }
    static ALONE: crate::sync::SpinLock<()> = crate::sync::SpinLock::new(());
    {
        let _still = ALONE.lock(); // Solange kommt hier kein anderer Thread dran.
        let core = interrupts::core(interrupts::this_core());
        let before = core.speculation.load(Relaxed);
        for (confined, wanted) in [(true, SSBD), (false, 0), (true, SSBD)] {
            confine(core, confined);
            assert!(unsafe { read_msr(SPEC_CTRL) } as u8 == OUTSIDE.load(Relaxed) | wanted, "SSBD kommt nicht an");
        }
        confine(core, before & SSBD != 0);
    }
    Some(())
}

/// Hält die spekulative Ausführung nach einer Prüfung an (Spectre v1).
pub fn barrier() {
    unsafe { core::arch::x86_64::_mm_lfence() };
}
