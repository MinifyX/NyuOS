// SPDX-License-Identifier: GPL-2.0-or-later
//! Uhr stellen, Zeitzone und Zeitabgleich: `NyuQueryClock` und `NyuChangeClock`

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ClockInfo {
    /// Stelle in `zone::PLACES`
    pub zone: u32,
    /// 1, wenn sich die Uhr selbst nach Zeitservern stellt
    pub automatic: u32,
    /// Letzter gelungener Abgleich, 0 = seit dem Start noch keiner
    pub last: u64,
    /// So viel ging die Uhr dabei nach, in 100 Nanosekunden
    pub corrected: i64,
    /// `SYNC_…`
    pub state: u32,
    /// Länge von `servers`
    pub length: u32,
    /// 1, wenn die Antworten beim letzten Abgleich unterschrieben waren (NTS)
    pub secured: u32,
    pub reserved: u32,
    /// Namen der Zeitserver, mit Leerzeichen getrennt
    pub servers: [u8; 256],
}
impl Default for ClockInfo {
    fn default() -> Self {
        ClockInfo { zone: 0, automatic: 0, last: 0, corrected: 0, state: 0, length: 0, secured: 0, reserved: 0, servers: [0; 256] }
    }
}
/// Noch nicht versucht
pub const SYNC_NEVER: u32 = 0;
pub const SYNC_RUNNING: u32 = 1;
pub const SYNC_DONE: u32 = 2;
/// Beim letzten Versuch hat niemand brauchbar geantwortet, oder die Server waren sich nicht einig.
pub const SYNC_FAILED: u32 = 3;
pub const SYNC_NO_NETWORK: u32 = 4;

/// Für `NyuChangeClock`. `value` ist die Stelle in `zone::PLACES`.
pub const CLOCK_ZONE: u32 = 0;
/// `value` 1 = an, 0 = aus
pub const CLOCK_AUTOMATIC: u32 = 1;
/// Der Text nennt die Zeitserver.
pub const CLOCK_SERVERS: u32 = 2;
/// Jetzt gleich abgleichen
pub const CLOCK_SYNC: u32 = 3;
/// `value` ist die neue Zeit in UTC. Geht nur ohne automatischen Abgleich.
pub const CLOCK_TIME: u32 = 4;

/// Etwas anderes stellt niemand ein: 1.1.2026 bis 31.12.2099. Davor gab es dieses System nicht, und die Hardware-Uhr merkt sich
/// vom Jahr nur zwei Stellen.
pub const TIMES: core::ops::Range<u64> = 134_116_992_000_000_000..157_469_184_000_000_000;

/// Zur Auswahl. Die PTB ist voreingestellt, sie macht in Deutschland die gesetzliche Zeit.
pub static SERVERS: [(&str, &str); 3] = [
    ("PTB Braunschweig", "ptbtime1.ptb.de ptbtime2.ptb.de ptbtime3.ptb.de ptbtime4.ptb.de"),
    ("NTP Pool", "0.de.pool.ntp.org 1.de.pool.ntp.org 2.de.pool.ntp.org 3.de.pool.ntp.org"),
    ("Cloudflare", "time.cloudflare.com"),
];
