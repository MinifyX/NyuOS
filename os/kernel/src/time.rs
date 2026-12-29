// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeit. Es gibt zwei getrennte Uhren:
//!
//! - `now()` läuft seit dem Start gleichmäßig vorwärts und springt nie. Für alles,
//!   was Dauer misst oder wartet.
//! - `SystemTime` ist Datum und Uhrzeit, immer UTC, außer hinter `local`. Darf korrigiert werden. Zählung wie
//!   Windows in 100-Nanosekunden-Schritten seit 1601, Unix-Zeit wird nur umgerechnet.
//!
//! Es gibt keinen festen Takt: Der Zeitgeber wird immer genau auf das nächste Ereignis
//! gestellt. Ohne Arbeit schläft die CPU.
use crate::{apic, port, sync::SpinLock};
use bootinfo::BootTime;
use nt::zone::{Zone, DEFAULT, PLACES};
use core::{arch::x86_64::{_mm_lfence, _rdtsc}, fmt,
    sync::atomic::{AtomicU64, AtomicUsize, Ordering}};

pub const MILLISECOND: u64 = 1_000_000;
pub const SECOND: u64 = 1_000_000_000;

const ACPI_HERTZ: u64 = 3_579_545;
const ACPI_MASK: u32 = 0xff_ffff;

static START: AtomicU64 = AtomicU64::new(0);
/// Nanosekunden pro CPU-Takt, mal 2^32.
static SCALE: AtomicU64 = AtomicU64::new(0);
static TIMER_HERTZ: AtomicU64 = AtomicU64::new(0);
/// Stelle der eingestellten Zeitzone in `PLACES`
static ZONE: AtomicUsize = AtomicUsize::new(DEFAULT);
static CLOCK: SpinLock<Clock> = SpinLock::new(Clock { offset: 0, late: 0, since: 0 });
/// Was die Hardware-Uhr beim Start zeigte, und wie viele Nanosekunden vor `now() == 0` das war
static BOOT: SpinLock<Option<(BootTime, u64)>> = SpinLock::new(None);

/// Rechnet `now()` in `SystemTime` um. Kleine Fehler holt sie nach und nach auf, statt zu springen.
struct Clock {
    /// `SystemTime` zum Zeitpunkt `now() == 0`
    offset: u64,
    /// So viel ging sie bei `since` nach.
    late: i64,
    since: u64,
}
/// So viel von der vergangenen Zeit darf eine Korrektur ausmachen: 0,5 ms je Sekunde. Rückwärts läuft die Uhr so nie.
const SLOW: u64 = 2000;
/// Darüber springt sie, sonst dauerte es Stunden. In 100 Nanosekunden
const JUMP: u64 = TICKS_PER_SECOND / 2;
impl Clock {
    /// Schon aufgeholt
    fn caught_up(&self, now: u64) -> i64 {
        let most = (now.saturating_sub(self.since) / 100 / SLOW).min(JUMP) as i64;
        self.late.clamp(-most, most)
    }
    /// `at_once`: springt auch bei kleinen Fehlern. `true`, wenn sie sprang
    fn correct(&mut self, behind: i64, now: u64, at_once: bool) -> bool {
        self.offset = self.offset.saturating_add_signed(self.caught_up(now));
        (self.late, self.since) = (behind, now);
        let jumps = at_once || behind.unsigned_abs() > JUMP;
        if jumps {
            self.offset = self.offset.saturating_add_signed(behind);
            self.late = 0;
        }
        jumps
    }
}
/// Stellt die Uhr um so viel vor, in 100 Nanosekunden. `true`, wenn sie dabei sprang, statt langsam nachzuziehen. Mit `at_once` springt sie
/// immer: Wer von Hand abgleicht, will die richtige Zeit jetzt und nicht in zehn Minuten.
pub fn correct(behind: i64, at_once: bool) -> bool {
    let jumps = CLOCK.lock().correct(behind, now(), at_once);
    crate::timer::look_again();
    jumps
}
pub fn zone() -> Zone {
    PLACES[ZONE.load(Ordering::Relaxed)].zone()
}
/// Stelle in `PLACES`
pub fn place() -> usize {
    ZONE.load(Ordering::Relaxed)
}
pub fn set_zone(at: usize) {
    ZONE.store(at.min(PLACES.len() - 1), Ordering::Relaxed);
}
/// Deutet die Hardware-Uhr neu. Beim Start war die eingestellte Zeitzone noch nicht bekannt.
pub fn read_again() {
    if let Some((boot, before)) = *BOOT.lock() {
        *CLOCK.lock() = Clock { offset: SystemTime::from_date(&boot).0 + before / 100, late: 0, since: 0 };
    }
}

/// Stellt die Hardware-Uhr nach der eigenen, so wie die Firmware sie versteht.
pub fn write_hardware() {
    let minutes = BOOT.lock().and_then(|(boot, _)| firmware_zone(&boot));
    let time = SystemTime::now();
    let wall = minutes.map_or_else(|| time.local(), |minutes| SystemTime(time.0.saturating_add_signed(-i64::from(minutes) * 60 * TICKS_PER_SECOND as i64)));
    write_rtc(wall.parts());
}
static RTC: SpinLock<()> = SpinLock::new(());
unsafe fn rtc(register: u8) -> u8 {
    port::write8(0x70, register);
    port::read8(0x71)
}
unsafe fn set_rtc(register: u8, value: u8) {
    port::write8(0x70, register);
    port::write8(0x71, value);
}
/// Uhrenbaustein im PC. Das Jahrhundert steht woanders und bleibt, wie es ist.
pub fn write_rtc([year, month, day, hour, minute, second]: [u32; 6]) {
    const STOP: u8 = 0x80;
    const BINARY: u8 = 4;
    const WHOLE_DAY: u8 = 2;
    let _lock = RTC.lock();
    unsafe {
        let mode = rtc(0xb);
        let code = |value: u32| if mode & BINARY != 0 { value as u8 } else { (value / 10 << 4 | value % 10) as u8 };
        let hour = if mode & WHOLE_DAY != 0 { code(hour) } else { code((hour + 11) % 12 + 1) | if hour >= 12 { 0x80 } else { 0 } };
        set_rtc(0xb, mode | STOP);
        for (register, value) in [(0, code(second)), (2, code(minute)), (4, hour), (7, code(day)), (8, code(month)), (9, code(year % 100))] {
            set_rtc(register, value);
        }
        set_rtc(0xb, mode & !STOP);
    }
}
/// Minuten, die laut Firmware bis UTC fehlen. Manche nennt ungefragt 0, das zählt deshalb nicht.
fn firmware_zone(boot: &BootTime) -> Option<i16> {
    (boot.zone != 0 && (-1440..=1440).contains(&boot.zone)).then_some(boot.zone)
}

fn cycles() -> u64 {
    unsafe {
        _mm_lfence();
        _rdtsc()
    }
}

/// Eicht CPU-Takt und Zeitgeber am ACPI-Zeitgeber, dessen Frequenz fest ist.
///
/// # Safety
/// `timer_port` muss aus der ACPI-Tabelle stammen, `apic` muss bereit sein.
pub unsafe fn init(timer_port: u16, boot: &BootTime) {
    let acpi = || port::read32(timer_port) & ACPI_MASK;
    // Die Firmware kann jede Messung kurz unterbrechen. Die mittlere von dreien stimmt auch
    // dann, wenn es eine davon trifft.
    let works = timer_port != 0 && {
        let from = acpi();
        (0..100_000).any(|_| acpi() != from)
    };
    let mut measured = [(); 3].map(|_| {
        if !works {
            return without_acpi();
        }
        apic::start_timer(u32::MAX);
        let (from, cycles_from, count_from) = (acpi(), cycles(), apic::timer_count());
        let (mut passed, mut tries) = (0, 0);
        while passed < (ACPI_HERTZ / 20) as u32 {
            passed = acpi().wrapping_sub(from) & ACPI_MASK;
            // Jeder Zugriff dauert etwa 1 us, das sind Sekunden statt 50 ms.
            tries += 1;
            assert!(tries < 3_000_000, "ACPI-Zeitgeber steht still");
        }
        let (cycles_to, count_to) = (cycles(), apic::timer_count());
        let hertz = |ticks: u64| (ticks as u128 * ACPI_HERTZ as u128 / passed as u128) as u64;
        (hertz(cycles_to - cycles_from), hertz(u64::from(count_from - count_to)))
    });
    apic::start_timer(0);
    let cycles_to = cycles();
    measured.sort_unstable();
    let cpu = measured[1].0;
    measured.sort_unstable_by_key(|m| m.1);
    let timer = measured[1].1;
    assert!(cpu > 1_000_000 && timer > 1_000, "Zeitgeber lässt sich nicht eichen");
    SCALE.store((u128::from(SECOND) << 32).div_ceil(cpu.into()) as u64, Ordering::Relaxed);
    TIMER_HERTZ.store(timer, Ordering::Relaxed);
    START.store(cycles_to, Ordering::Relaxed);

    *BOOT.lock() = Some((*boot, scale(cycles_to.saturating_sub(boot.cycles))));
    read_again();
}

/// Neue PCs schalten den ACPI-Zeitgeber manchmal ab. Dafür nennt die CPU ihren Takt selbst.
fn without_acpi() -> (u64, u64) {
    use core::arch::x86_64::__cpuid;
    let last = __cpuid(0).eax;
    let exact = if last >= 0x15 { __cpuid(0x15) } else { __cpuid(0) };
    let cpu = if last >= 0x15 && exact.eax != 0 && exact.ebx != 0 && exact.ecx != 0 {
        u64::from(exact.ecx) * u64::from(exact.ebx) / u64::from(exact.eax)
    } else if last >= 0x16 {
        u64::from(__cpuid(0x16).eax & 0xffff) * 1_000_000
    } else {
        0
    };
    assert!(cpu > 0, "ACPI-Zeitgeber steht still");
    apic::start_timer(u32::MAX);
    let (from, count) = (cycles(), apic::timer_count());
    while cycles() - from < cpu / 20 {}
    let (passed, count) = (cycles() - from, count - apic::timer_count());
    (cpu, (u128::from(count) * u128::from(cpu) / u128::from(passed)) as u64)
}

fn scale(cycles: u64) -> u64 {
    (cycles as u128 * SCALE.load(Ordering::Relaxed) as u128 >> 32) as u64
}

/// So viele Takte dauern `time` Nanosekunden.
pub fn to_cycles(time: u64) -> u64 {
    (u128::from(time) << 32).checked_div(SCALE.load(Ordering::Relaxed).into()).unwrap_or(0) as u64
}

/// Nanosekunden seit dem Start.
pub fn now() -> u64 {
    scale(cycles().saturating_sub(START.load(Ordering::Relaxed)))
}

/// Stellt den Zeitgeber auf einen Zeitpunkt, `u64::MAX` = gar nicht. Er kann bei
/// langen Zeiten früher wecken, der Aufrufer stellt ihn dann einfach neu.
pub fn set_alarm(deadline: u64) {
    if deadline == u64::MAX {
        return apic::start_timer(0);
    }
    // Aufrunden, sonst weckt er knapp zu früh und muss gleich noch einmal gestellt werden.
    let ticks = (deadline.saturating_sub(now()) as u128
        * TIMER_HERTZ.load(Ordering::Relaxed) as u128).div_ceil(SECOND as u128);
    apic::start_timer(ticks.clamp(1, u32::MAX.into()) as u32);
}

#[derive(Clone, Copy)]
pub struct SystemTime(pub u64);

const TICKS_PER_SECOND: u64 = 10_000_000;
/// Tage vom 1.3.0000 bis zum 1.1.1601.
const DAYS_TO_1601: u64 = 584_694;

impl SystemTime {
    pub fn now() -> Self {
        let clock = CLOCK.lock();
        let now = now();
        SystemTime((clock.offset + now / 100).saturating_add_signed(clock.caught_up(now)))
    }

    /// Dieselbe Zeit, wie sie eine Uhr an der Wand zeigt. Nur zum Anzeigen.
    pub fn local(self) -> Self {
        SystemTime(zone().to_local(self.0))
    }

    /// Wie Windows nehmen wir an, dass die Hardware-Uhr Ortszeit zeigt, außer die Firmware nennt eine Zeitzone.
    pub fn from_date(t: &BootTime) -> Self {
        let SystemTime(ticks) = Self::from_parts([t.year.into(), t.month.into(), t.day.into(), t.hour.into(),
            t.minute.into(), t.second.into()]);
        let seconds = ticks / TICKS_PER_SECOND;
        let seconds = if let Some(minutes) = firmware_zone(t) {
            seconds.saturating_add_signed(i64::from(minutes) * 60)
        } else {
            zone().to_utc(seconds * TICKS_PER_SECOND) / TICKS_PER_SECOND
        };
        SystemTime(seconds * TICKS_PER_SECOND + u64::from(t.nanosecond) / 100)
    }

    /// Jahr, Monat, Tag, Stunde, Minute, Sekunde. Zu kleine und zu große Werte werden angepasst.
    pub fn from_parts([year, month, day, hour, minute, second]: [u32; 6]) -> Self {
        // Das Jahr beginnt hier im März, dann steht der Schalttag am Ende.
        let (year, month) = (u64::from(year.clamp(1601, 9999)), u64::from(month.clamp(1, 12)));
        let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
        let days = y * 365 + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5
            + u64::from(day.clamp(1, 31)) - 1;
        let seconds = (days - DAYS_TO_1601) * 86_400
            + u64::from(hour.min(23)) * 3600 + u64::from(minute.min(59)) * 60 + u64::from(second.min(59));
        SystemTime(seconds * TICKS_PER_SECOND)
    }

    /// Umkehrung von `from_parts`
    pub fn parts(self) -> [u32; 6] {
        let seconds = self.0 / TICKS_PER_SECOND;
        let days = seconds / 86_400 + DAYS_TO_1601;
        let (era, day) = (days / 146_097, days % 146_097);
        let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let m = (5 * day + 2) / 153;
        let month = if m < 10 { m + 3 } else { m - 9 };
        let year = era * 400 + year + u64::from(month <= 2);
        [year, month, day - (153 * m + 2) / 5 + 1, seconds / 3600 % 24, seconds / 60 % 60, seconds % 60]
            .map(|part| part as u32)
    }
}

impl fmt::Display for SystemTime {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [year, month, day, hour, minute, second] = self.parts();
        write!(f, "{day:02}.{month:02}.{year} {hour:02}:{minute:02}:{second:02}")
    }
}

#[cfg(feature = "selftest")]
pub fn test() {
    // Kleines wird aufgeholt, ohne je rückwärts zu laufen, Großes springt.
    for behind in [3_000_000i64, -3_000_000, 4_000_000_000, -4_000_000_000] {
        let start = 134_200_000_000_000_000;
        let mut clock = Clock { offset: start, late: 0, since: 0 };
        let read = |clock: &Clock, now: u64| (clock.offset + now / 100).saturating_add_signed(clock.caught_up(now));
        clock.correct(behind, SECOND, false);
        let mut last = read(&clock, SECOND);
        let jumps = behind.unsigned_abs() > JUMP;
        assert!((last == start + TICKS_PER_SECOND) != jumps, "Uhr springt falsch");
        for second in 2..=2 * SLOW {
            let time = read(&clock, second * SECOND);
            assert!(time > last, "Uhr läuft rückwärts");
            last = time;
        }
        assert!(last == (start + 2 * SLOW * TICKS_PER_SECOND).saturating_add_signed(behind), "Uhr holt nicht auf: {behind}");
        // Eine neue Korrektur mittendrin nimmt mit, was schon aufgeholt ist.
        clock.correct(1000, 4 * SLOW * SECOND, false);
        clock.correct(0, 5 * SLOW * SECOND, false);
        assert!(read(&clock, 5 * SLOW * SECOND) == (start + 5 * SLOW * TICKS_PER_SECOND).saturating_add_signed(behind + 1000));
        // Von Hand stimmt sie sofort, auch wenn gerade noch etwas aufgeholt wird.
        clock.correct(behind, 5 * SLOW * SECOND, false);
        let before = read(&clock, 5 * SLOW * SECOND + SECOND);
        assert!(clock.correct(7000, 5 * SLOW * SECOND + SECOND, true));
        assert!(read(&clock, 5 * SLOW * SECOND + SECOND) == before + 7000 && clock.caught_up(9 * SLOW * SECOND) == 0, "Von Hand stimmt die Uhr nicht sofort");
    }
    // Hardware-Uhr stellen und wieder lesen
    let old = unsafe { rtc(0xb) };
    for hour in [0, 11, 12, 23] {
        write_rtc([2031, 12, 29, hour, 58, 7]);
        let read = [9, 8, 7, 4, 2].map(|register| unsafe { rtc(register) });
        assert!(old & 6 != 2 || read == [0x31, 0x12, 0x29, (hour / 10 << 4 | hour % 10) as u8, 0x58], "Hardware-Uhr: {read:x?}");
    }
    assert!(unsafe { rtc(0xb) } == old, "Hardware-Uhr verstellt");
    write_hardware();
}
