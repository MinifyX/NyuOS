// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeit von Zeitservern holen (RFC 5905, nur als Client).
//!
//! Die Antworten sind nicht unterschrieben. Wer auf der Leitung sitzt, kann sie fälschen, das ändert erst die Kiste `nts`. Alle anderen
//! scheitern an einer zufälligen Nummer mit 64 Bits, die in der Antwort stehen muss.
use crate::wire::u32_at;
use alloc::vec::Vec;

pub const PORT: u16 = 123;
pub const SIZE: usize = 48;
/// Sekunden von 1601 bis 1900, der Zählung von NTP
const TO_1900: u64 = 9_435_484_800;
/// Die Sekunden laufen 2036 über. Was vor 2020 läge, gehört in die Runde danach. Das reicht bis 2156.
const PIVOT: u32 = 3_786_825_600;
const SECOND: i64 = 10_000_000;
/// Länger darf eine Antwort nicht unterwegs sein, sonst ist sie zu ungenau.
const MOST_DELAY: i64 = 2 * SECOND;
/// So weit dürfen zwei gute Server auseinanderliegen, dazu kommt die halbe Laufzeit.
const APART: i64 = SECOND / 8;

/// Die Frage verrät nichts über uns, auch nicht unsere Uhrzeit. An ihrer Stelle steht die zufällige Nummer.
pub fn question(number: u64) -> [u8; SIZE] {
    let mut out = [0; SIZE];
    out[0] = 4 << 3 | 3;
    out[40..].copy_from_slice(&number.to_be_bytes());
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Wann die Frage ankam und die Antwort abging, in 100 Nanosekunden seit 1601
    Time(u64, u64),
    /// Der Server hat selbst keine gute Zeit.
    Unsure,
    /// Er möchte seltener oder gar nicht gefragt werden.
    Refused,
}
fn time_at(bytes: &[u8], at: usize) -> Option<u64> {
    let (seconds, part) = (u32_at(bytes, at)?, u64::from(u32_at(bytes, at + 4)?));
    let round = if seconds < PIVOT { 1 << 32 } else { 0 };
    Some((TO_1900 + round + u64::from(seconds)) * SECOND as u64 + (part * SECOND as u64 >> 32))
}
/// `None`: Das ist keine Antwort auf diese Frage, also weiter warten.
pub fn answer(number: u64, bytes: &[u8]) -> Option<Answer> {
    if bytes.len() < SIZE || bytes[24..32] != number.to_be_bytes() || bytes[0] & 7 != 4 || !matches!(bytes[0] >> 3 & 7, 3 | 4) {
        return None;
    }
    let short = |at| u32_at(bytes, at).unwrap_or(u32::MAX); // Sekunden mit 16 Bits dahinter
    Some(match bytes[1] {
        0 => Answer::Refused,
        // Schaltsekunde 3 heißt „nicht gestellt“. Der zweite Teil sagt, wie weit er höchstens danebenliegt.
        1..=15 if bytes[0] >> 6 != 3 && (short(4) / 2).saturating_add(short(8)) < 1 << 16 && bytes[40..48] != [0; 8] => {
            let (received, sent) = (time_at(bytes, 32)?, time_at(bytes, 40)?);
            if sent < received { Answer::Unsure } else { Answer::Time(received, sent) }
        }
        _ => Answer::Unsure,
    })
}

/// Eine Messung: So viel geht die eigene Uhr nach, und so lange waren Frage und Antwort zusammen unterwegs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub behind: i64,
    pub delay: i64,
}
/// `asked` und `heard` nach der eigenen Uhr, die beiden anderen nach der des Servers
pub fn sample(asked: u64, received: u64, sent: u64, heard: u64) -> Option<Sample> {
    let minus = |a: u64, b: u64| (a as i64).checked_sub(b as i64);
    let delay = minus(heard, asked)?.checked_sub(minus(sent, received)?)?;
    let behind = (minus(received, asked)? / 2).checked_add(minus(sent, heard)? / 2)?;
    // Etwas unter null geht, weil die Uhren verschieden schnell laufen.
    (-SECOND / 100..=MOST_DELAY).contains(&delay).then_some(Sample { behind, delay: delay.max(0) })
}
/// Worauf sich mehr als die Hälfte der Server einigt. Davon gilt die Messung mit dem kürzesten Weg.
pub fn agree(samples: &[Sample]) -> Option<Sample> {
    let near = |a: &Sample, b: &Sample| a.behind.abs_diff(b.behind) <= (APART + (a.delay + b.delay) / 2) as u64;
    let groups = samples.iter().map(|one| samples.iter().filter(|other| near(one, other)).copied().collect::<Vec<_>>());
    groups.max_by_key(Vec::len).filter(|group| 2 * group.len() > samples.len())?.into_iter().min_by_key(|sample| sample.delay)
}

/// Was über die eigene Uhr schon feststeht. Danach richtet sich, was Antworten ohne Unterschrift noch dürfen: Wer nur NTS blockiert,
/// könnte sonst jede Zeit unterschieben und damit abgelaufene Zertifikate wieder gültig machen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trust {
    /// Mit diesen Servern ging es schon einmal gesichert, auch vor dem letzten Start.
    pub worked: bool,
    /// Seit dem Start ging es schon einmal gesichert.
    pub sure: bool,
    /// Letzte gesicherte Zeit, 0 = noch keine
    pub floor: u64,
    /// So weit haben Antworten ohne Unterschrift die Uhr seitdem schon verstellt.
    pub moved: i64,
}
impl Trust {
    /// Die Hardware-Uhr geht über Wochen kaum eine Minute falsch, die laufende in sechs Stunden keine zwei Sekunden.
    const AT_START: i64 = 300 * SECOND;
    const LATER: i64 = 2 * SECOND;
    /// Liegt diese Zeit vor der letzten gesicherten? Dann ist sie sicher falsch.
    pub fn is_past(&self, time: u64) -> bool {
        time < self.floor
    }
    /// Darf eine Antwort ohne Unterschrift die Uhr so weit verstellen? `by_hand`: Der Benutzer hat gerade selbst darum gebeten.
    pub fn allows(&self, now: u64, behind: i64, by_hand: bool) -> bool {
        if self.is_past(now.saturating_add_signed(behind)) {
            return false;
        }
        // Steht die eigene Uhr davor, war die Batterie leer. Besser als das ist jede Zeit danach.
        !self.worked || by_hand || self.is_past(now)
            || self.moved.saturating_add(behind).unsigned_abs() <= if self.sure { Self::LATER } else { Self::AT_START } as u64
    }
    /// Die Uhr wurde um so viel verstellt und zeigt jetzt `now`.
    pub fn corrected(&mut self, now: u64, behind: i64, secured: bool) {
        if secured {
            *self = Trust { worked: true, sure: true, floor: now, moved: 0 };
        } else if !self.is_past(now.saturating_add_signed(behind.saturating_neg())) {
            self.moved = self.moved.saturating_add(behind);
        }
    }
}

/// Namen von Zeitservern, mit Leerzeichen getrennt: höchstens vier, und jeder muss einer sein können.
pub fn servers(text: &str) -> Option<Vec<&str>> {
    let names: Vec<&str> = text.split(' ').collect();
    let fine = |name: &&str| crate::dns::question(0, name, false).is_some() && !name.ends_with('.');
    (names.len() <= 4 && text.len() <= 255 && names.iter().all(fine)).then_some(names)
}
