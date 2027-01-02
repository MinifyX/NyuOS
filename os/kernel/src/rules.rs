// SPDX-License-Identifier: GPL-2.0-or-later
//! Schutzregeln je Prozess (Mitigation Policies). Ein Programm schränkt damit sich selbst oder beim Start ein anderes ein, zum
//! Beispiel: kein neuer Code mehr, keine Fenster, keine eigenen Programme. Regeln kommen nur dazu, zurücknehmen lässt sich keine.
use crate::{cores, cpu};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use nt::{number::*, *};

/// Kein neuer ausführbarer Speicher, außer durch Laden von Dateien
pub const CODE: u32 = 1;
/// Ein falsches Handle ist eine Ausnahme, kein bloßer Fehler.
pub const HANDLES: u32 = 1 << 1;
/// Nichts, was mit Fenstern, Bildschirm oder Zwischenablage zu tun hat
pub const WINDOWS: u32 = 1 << 2;
/// Keine alten Erweiterungen, die sich in fremde Programme hängen. Die gibt es hier ohnehin nicht.
const HOOKS: u32 = 1 << 3;
/// Bibliotheken nur aus dem System
pub const SYSTEM_ONLY: u32 = 1 << 4;
/// Keine mitgebrachten Schriften. Auch die kann bisher niemand laden.
const FONTS: u32 = 1 << 5;
/// Bibliotheken nicht aus dem Netz. Das gibt es noch nicht.
const REMOTE: u32 = 1 << 6;
/// Bibliotheken nicht aus Dateien, die ein Programm im Container abgelegt haben könnte
pub const LOW: u32 = 1 << 7;
/// Bibliotheken zuerst im System suchen. Darum kümmert sich die `ntdll`.
const SYSTEM_FIRST: u32 = 1 << 8;
/// Keine weiteren Programme starten
pub const CHILDREN: u32 = 1 << 9;
/// Zufällige Adressen auch für Programme, die das nicht verlangen, und gar nicht starten, wenn es nicht geht
const RELOCATE: u32 = 1 << 10;
pub const RELOCATABLE: u32 = 1 << 11;
/// Bei `NtFsControlFile` nur noch, was Pipes zum Verbinden und Nachsehen brauchen, siehe [`is_harmless_order`]
pub const CONTROL: u32 = 1 << 12;
/// Nicht an älteren Schreibzugriffen vorbei lesen, siehe `cpu::confine`
pub const STORES: u32 = 1 << 13;
/// Single threads may take themselves out of [`CODE`], see `Thread::may_make_code`.
pub const CODE_BY_THREAD: u32 = 1 << 14;
/// Keine Regel: Er hat Fenster und Ähnliches schon benutzt.
const USED: u32 = 1 << 31;
/// Das gilt auch für alles, was so ein Programm startet.
const INHERITED: u32 = WINDOWS | REMOTE | LOW | SYSTEM_FIRST;

/// Je Regel und Wert aus vier Bits, was beim Start erlaubt ist: Bit 1 = an, Bit 2 = aus, Bit 3 = die dritte Möglichkeit.
/// Was es nicht gibt, lässt sich nur ausschalten.
const VALUES: [[u8; 16]; 2] = [
    [0, 0, 0b1110, 0b110, 0b110, 0b110, 0b110, 0b110, 0b110, 0b1110, 0b100, 0b110, 0b110, 0b110, 0b110, 0b110],
    // Sprungvorhersage und Kern nicht zu teilen und SSBD geht nicht auf jeder CPU, siehe `is_possible`. Schattenstapel nutzt der Kernel nicht,
    // dann hat die Regel wie auf älteren CPUs unter Windows keine Wirkung.
    [0, 0b100, 0b100, 0b100, 0b110, 0b100, 0b110, 0b1110, 0b1110, 0b100, 0b100, 0b100, 0b110, 0b110, 0b110, 0],
];

pub struct Rules(AtomicU32);
impl Rules {
    pub fn has(&self, rule: u32) -> bool {
        self.0.load(Relaxed) & rule != 0
    }
    pub fn new(rules: u32) -> Self {
        Rules(AtomicU32::new(rules))
    }
    /// Für ein neues Programm. `wanted` und `children` sind die Werte von PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY und
    /// PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY.
    pub fn for_child(&self, wanted: [u64; 2], children: u32) -> Result<u32, Status> {
        let value = |word: usize, at: usize| (wanted[word] >> (4 * at)) as usize & 15;
        // Ganz vorn: Daten sind nie ausführbar, und Ausnahmen lassen sich nicht umbiegen. Das gilt immer.
        let known = |word: usize, at: usize| word == 0 && at == 0 && value(0, 0) < 8
            || value(word, at) == 0 || value(word, at) < 4 && VALUES[word][at] >> value(word, at) & 1 != 0;
        // Sprungvorhersage und Kern gehören ihm ohne weiteres Zutun allein, sofern sich nicht zwei einen Kern teilen.
        let is_possible = !cores::are_shared() || value(1, 14) != 1 && (value(1, 4) != 1 || !cpu::siblings_teach());
        let is_possible = is_possible && (value(1, 6) != 1 || cpu::can_confine());
        if !is_possible || children > 1 || !(0..32).all(|at| known(at / 16, at % 16)) {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut rules = self.0.load(Relaxed) & INHERITED | if children == 1 { CHILDREN } else { 0 };
        for (at, rule) in [(2, RELOCATE), (6, HANDLES), (7, WINDOWS), (8, HOOKS), (9, CODE), (11, SYSTEM_ONLY), (12, FONTS), (13, REMOTE), (14, LOW),
            (15, SYSTEM_FIRST)] {
            // Die dritte Möglichkeit erlaubt bei Windows noch Ausnahmen. Hier gilt die Regel dann ganz, nur für neuen Code gibt es sie auch.
            if matches!(value(0, at), 1 | 3) {
                rules |= rule;
            }
        }
        if value(0, 9) == 3 {
            rules |= CODE_BY_THREAD;
        }
        if value(0, 2) == 3 {
            rules |= RELOCATABLE;
        }
        if value(1, 6) == 1 {
            rules |= STORES;
        }
        if value(1, 14) == 1 {
            rules |= CONTROL;
        }
        Ok(rules)
    }
    /// Welche Bits einer Regel für was stehen. Was sich nicht setzen lässt, fehlt.
    fn bits(policy: u32) -> Option<&'static [u32]> {
        Some(match policy {
            POLICY_CODE => &[CODE, CODE_BY_THREAD],
            POLICY_HANDLES => &[HANDLES, HANDLES],
            POLICY_WINDOWS => &[WINDOWS],
            POLICY_EXTENSIONS => &[HOOKS],
            POLICY_SIGNATURE => &[SYSTEM_ONLY],
            POLICY_FONTS => &[FONTS],
            POLICY_LIBRARIES => &[REMOTE, LOW, SYSTEM_FIRST],
            POLICY_CHILDREN => &[CHILDREN],
            _ => return None,
        })
    }
    pub fn get(&self, policy: u32) -> Option<u32> {
        let has = |rule, bits| if self.has(rule) { bits } else { 0 };
        Some(match policy {
            POLICY_DATA => 3,
            POLICY_ADDRESSES => 5 | has(RELOCATE, 2) | has(RELOCATABLE, 8),
            // „Nur Microsoft“ und „bewusst so gewählt“
            POLICY_SIGNATURE => has(SYSTEM_ONLY, 5),
            _ => Self::bits(policy)?.iter().enumerate().map(|(at, &rule)| has(rule, 1 << at)).sum(),
        })
    }
    pub fn set(&self, policy: u32, flags: u32) -> Result<(), Status> {
        if matches!(policy, POLICY_DATA | POLICY_ADDRESSES) {
            return Err(Status::ACCESS_DENIED); // nur beim Start
        }
        let bits = Self::bits(policy).ok_or(Status::INVALID_PARAMETER)?;
        if flags >> bits.len() != 0 || policy == POLICY_HANDLES && !matches!(flags, 0 | 3) {
            return Err(Status::INVALID_PARAMETER);
        }
        // The exception alone means nothing. It can go again, but where the rule already holds without it, it cannot come.
        if policy == POLICY_CODE {
            if flags == 2 {
                return Err(Status::INVALID_PARAMETER);
            }
            let wanted = [0, CODE, 0, CODE | CODE_BY_THREAD][flags as usize];
            let fits = |old: u32| old & CODE == 0 || wanted & CODE != 0 && wanted & !old & CODE_BY_THREAD == 0;
            return self.0.try_update(Relaxed, Relaxed, |old| fits(old).then_some(old & !CODE_BY_THREAD | wanted)).map(|_| ()).map_err(|_| Status::ACCESS_DENIED);
        }
        let wanted = bits.iter().enumerate().filter(|(at, _)| flags >> at & 1 != 0).fold(0, |all, (_, &rule)| all | rule);
        if bits.iter().any(|&rule| self.has(rule) && wanted & rule == 0) {
            return Err(Status::ACCESS_DENIED);
        }
        // Was er dort schon hat, ließe sich ihm nicht mehr nehmen.
        self.0.try_update(Relaxed, Relaxed, |old| (wanted & !old & WINDOWS == 0 || old & USED == 0).then_some(old | wanted))
            .map(|_| ()).map_err(|_| Status::TOO_LATE)
    }
    /// Darf er diesen Aufruf noch benutzen?
    pub fn allows(&self, number: u32) -> bool {
        if is_window_call(number) {
            return self.has(USED) || self.0.try_update(Relaxed, Relaxed, |old| (old & WINDOWS == 0).then_some(old | USED)).is_ok();
        }
        true
    }
}

/// Welche Aufträge an `NtFsControlFile` auch mit der Regel [`CONTROL`] noch gehen. Die Liste ist an Windows gemessen, dazu
/// kommen die eigenen Nummern für die Frage, wer am anderen Ende sitzt.
pub fn is_harmless_order(code: u32) -> bool {
    use nt::pipe::*;
    matches!(code, 0x9_0028 | FSCTL_PIPE_DISCONNECT | FSCTL_PIPE_LISTEN | FSCTL_PIPE_WAIT | FSCTL_PIPE_IMPERSONATE | 0x11_0028 | 0x11_0030
        | 0x11_0038 | 0x11_2ffc | 0x11_3000 | FSCTL_PIPE_PEEK | FSCTL_PIPE_TRANSCEIVE | FSCTL_PIPE_PROCESSES | FSCTL_PIPE_CLIENT)
}

#[allow(non_upper_case_globals)]
/// Alles, wofür unter Windows `win32k` zuständig ist
fn is_window_call(number: u32) -> bool {
    matches!(number, NtUserCreateWindowEx..=NtUserSetCapture | NyuSetClipboard..=NyuSetWindowIcon | NyuFindWindow..=NyuQueryWindowOwner
        | NyuSetWindowOpacity | NyuSetWallpaper | NyuDragWindow..=NyuSetTint | NyuSetLockLook..=NyuSetOption | NyuAcceptFiles..=NyuQueryScreens
        | NyuOpenPlace..=NtUserBuildNameList | NyuBackdrop | NyuSetCarried | NyuNotify | NyuTray | NyuCaret | NyuCapture | NyuMarkWindow | NyuEmbedWindow..=NyuAskWindow)
}
