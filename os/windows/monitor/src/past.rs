// SPDX-License-Identifier: GPL-2.0-or-later
//! Verlauf der letzten 15 Minuten: sammeln, aufheben und einen Zeitpunkt darin wählen. Der Platz ist fest begrenzt, je Eintrag
//! unter 1 KB, auch bei 64 Kernen und sehr vielen Programmen.
//!
//! Kennt nur Zahlen und ist deshalb auf jedem Rechner prüfbar: `rustc --edition 2021 --test past.rs && ./past`
#[cfg(test)]
extern crate alloc;
use alloc::{boxed::Box, collections::{BTreeMap, VecDeque}, vec::Vec};

/// Ein Eintrag je fünf Sekunden, also 15 Minuten
pub const PAST: usize = 180;
const STEP: u64 = 5000;
/// So viele Programme stehen je Wert dabei.
const TOP: usize = 5;
/// Hier wurde nicht gemessen.
pub const NOTHING: u64 = u64::MAX;
/// So viele Einträge dürfen am Stück fehlen, ohne dass eine Lücke entsteht. Eine verspätete Messung gilt für die ganze Zeit seit
/// der letzten, erst eine Pause ist eine Lücke.
const LATE: u64 = 2;

/// Plätze in `Past::values`. Auslastung in Tausendsteln, Speicher in Bytes, der Rest in Bytes je Sekunde
pub const CPU: usize = 0;
pub const KERNEL: usize = 1;
pub const MEMORY: usize = 2;
pub const CARD: usize = 3;
pub const CARD_MEMORY: usize = 4;
pub const READ: usize = 5;
pub const WRITTEN: usize = 6;
pub const DISK_BUSY: usize = 7;
pub const RECEIVED: usize = 8;
pub const SENT: usize = 9;
pub type Values = [u64; 10];
/// Was ein Programm davon braucht: CPU, Speicher, Datenträger, Netzwerk. Dieselben Plätze hat `Past::top`.
pub type Shares = [u64; 4];

/// Durchschnitt über fünf Sekunden
pub struct Past {
    /// Nummer dieser fünf Sekunden seit dem Start des PCs
    pub slot: u64,
    pub values: Values,
    /// Auslastung je Kern
    pub cores: Box<[u16]>,
    /// Die Programme mit dem größten Anteil, das größte zuerst
    pub top: [Box<[(u64, u64)]>; 4],
}
/// Was in den laufenden fünf Sekunden zusammenkommt, jeder Wert mal der Zeit, für die er gilt
#[derive(Default)]
struct Gathered {
    slot: u64,
    time: u64,
    values: Values,
    cores: Vec<u64>,
    programs: BTreeMap<u64, Shares>,
}
#[derive(Default)]
pub struct History {
    all: VecDeque<Past>,
    gathered: Gathered,
}
impl History {
    /// Nimmt eine Messung auf. `clock` und `lasted`, die Zeit seit der letzten, sind in ms. Sagt, ob ein Eintrag fertig wurde.
    pub fn add(&mut self, clock: u64, lasted: u64, values: Values, cores: impl Iterator<Item = u32>, programs: impl Iterator<Item = (u64, Shares)>) -> bool {
        let slot = clock / STEP;
        let done = self.gathered.time > 0 && self.gathered.slot != slot;
        if done {
            let ready = core::mem::take(&mut self.gathered).finish();
            while self.all.front().is_some_and(|first| first.slot + PAST as u64 <= ready.slot) {
                self.all.pop_front();
            }
            self.all.push_back(ready);
        }
        let now = &mut self.gathered;
        let lasted = lasted.clamp(1, STEP);
        now.slot = slot;
        now.time += lasted;
        now.values.iter_mut().zip(values).for_each(|(sum, value)| *sum += value * lasted);
        for (at, value) in cores.enumerate() {
            if at == now.cores.len() {
                now.cores.push(0);
            }
            now.cores[at] += u64::from(value) * lasted;
        }
        for (key, shares) in programs {
            now.programs.entry(key).or_default().iter_mut().zip(shares).for_each(|(sum, share)| *sum += share * lasted);
        }
        done
    }
    pub fn last(&self) -> Option<&Past> {
        self.all.back()
    }
    /// Der Eintrag, der dieser Zeit am nächsten ist. Ohne Zeit ist es der neueste.
    pub fn at(&self, slot: Option<u64>) -> Option<&Past> {
        match slot {
            None => self.last(),
            Some(slot) => self.all.iter().min_by_key(|past| past.slot.abs_diff(slot)),
        }
    }
    /// Die Zeit so viele Einträge vor dem Ende der Zeitachse. Am Ende selbst gilt immer das Neueste, also `None`.
    pub fn pick(&self, from_end: usize) -> Option<u64> {
        let last = self.last()?.slot;
        Some(self.at(Some(last.saturating_sub(from_end as u64)))?.slot).filter(|&slot| slot != last)
    }
    /// Einen Eintrag früher oder später
    pub fn step(&self, slot: Option<u64>, later: bool) -> Option<u64> {
        let now = self.at(slot)?.slot;
        let at = self.all.iter().position(|past| past.slot == now)?;
        let next = if later { at + 1 } else { at.saturating_sub(1) };
        self.all.get(next).filter(|_| next + 1 < self.all.len()).map(|past| past.slot)
    }
    /// So viele Einträge der Zeitachse liegt er zurück.
    pub fn back(&self, past: &Past) -> usize {
        self.last().map_or(0, |last| (last.slot - past.slot) as usize)
    }
    pub fn seconds_ago(&self, past: &Past) -> u64 {
        self.back(past) as u64 * STEP / 1000
    }
    /// Eine Kurve: ein Wert je Platz der Zeitachse, der letzte ist der neueste. Wo nichts gemessen wurde, steht `NOTHING`.
    pub fn line(&self, value: impl Fn(&Past) -> u64) -> Vec<u64> {
        let mut line = Vec::with_capacity(PAST);
        let mut next = self.all.front().map_or(0, |first| first.slot);
        for past in &self.all {
            let (value, missing) = (value(past), past.slot - next);
            line.extend((0..missing).map(|_| if missing > LATE { NOTHING } else { value }));
            line.push(value);
            next = past.slot + 1;
        }
        line
    }
    /// Alle Kerne ab 0, die mit der meisten Arbeit in der ganzen Zeit zuerst
    pub fn busiest(&self, count: usize) -> Vec<usize> {
        let mut all: Vec<usize> = (0..count).collect();
        all.sort_by_cached_key(|&at| core::cmp::Reverse(self.all.iter().map(|past| u64::from(past.core(at))).sum::<u64>()));
        all
    }
    /// Kommt dieses Programm irgendwo vor?
    pub fn mentions(&self, key: u64) -> bool {
        self.all.iter().any(|past| past.top.iter().any(|top| top.iter().any(|one| one.0 == key)))
    }
}
impl Past {
    pub fn core(&self, at: usize) -> u32 {
        self.cores.get(at).copied().unwrap_or(0).into()
    }
}
impl Gathered {
    fn finish(self) -> Past {
        let average = |sum: u64| sum / self.time;
        let top = core::array::from_fn(|which| {
            let mut all: Vec<(u64, u64)> = self.programs.iter().map(|(&key, shares)| (key, average(shares[which]))).filter(|one| one.1 > 0).collect();
            all.sort_by_key(|one| core::cmp::Reverse(one.1));
            // Auch der Platz der übrigen wird wieder frei.
            all.truncate(TOP);
            all.into_boxed_slice()
        });
        Past { slot: self.slot, values: self.values.map(average), cores: self.cores.iter().map(|&sum| average(sum) as u16).collect(), top }
    }
}
/// Obergrenze einer Kurve ohne 100 %: die nächste runde Zahl über dem höchsten Wert, mindestens `least`. In solchen Stufen
/// bleibt sie ruhig, statt mit jedem Wert zu wandern.
pub fn limit(values: &[u64], least: u64) -> u64 {
    let most = values.iter().copied().filter(|&value| value != NOTHING).max().unwrap_or(0);
    let below = [100, 200, 500].map(|kilobytes| kilobytes << 10).into_iter();
    let above = (0..6).flat_map(|zeros| [1, 2, 5].map(|digit| digit * 10u64.pow(zeros) << 20));
    below.chain(above).find(|&step| step >= most && step >= least).unwrap_or(most)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn values(cpu: u64) -> Values {
        let mut all = Values::default();
        all[CPU] = cpu;
        all
    }
    /// Je Sekunde eine Messung mit diesem Wert, `from` bis `to` in Sekunden
    fn measure(history: &mut History, from: u64, to: u64, cpu: impl Fn(u64) -> u64) {
        for second in from..to {
            history.add(second * 1000, 1000, values(cpu(second)), [cpu(second) as u32].into_iter(), [(7, [cpu(second), 0, 0, 0])].into_iter());
        }
    }
    #[test]
    fn averages_five_seconds() {
        let mut history = History::default();
        assert!(history.at(None).is_none() && history.pick(3).is_none() && history.step(None, false).is_none() && history.line(|_| 1).is_empty());
        measure(&mut history, 100, 105, |second| (second - 100) * 100);
        assert!(history.last().is_none());
        assert!(history.add(105_000, 1000, values(0), [].into_iter(), [].into_iter()));
        let past = history.last().unwrap();
        assert_eq!((past.slot, past.values[CPU], past.core(0), past.core(9), &*past.top[0], past.top[1].len()), (20, 200, 200, 0, &[(7, 200)][..], 0));
    }
    #[test]
    fn long_measurements_weigh_more() {
        let mut history = History::default();
        history.add(1000, 1000, values(1000), [].into_iter(), [].into_iter());
        history.add(4000, 3000, values(200), [].into_iter(), [].into_iter());
        // Kurz nach dem Beenden eines Programms wird sofort noch einmal gemessen.
        history.add(4010, 10, values(1000), [].into_iter(), [].into_iter());
        history.add(5000, 990, values(0), [].into_iter(), [].into_iter());
        assert_eq!(history.last().unwrap().values[CPU], (1000 * 1000 + 3000 * 200 + 10 * 1000) / 4010);
    }
    #[test]
    fn stays_small() {
        let mut history = History::default();
        for slot in 0..1000 {
            history.add(slot * STEP, STEP, [5; 10], (0..64).map(|core| core * 10), (0..3000).map(|key| (key, [key, 3000 - key, 0, 1])));
        }
        assert_eq!(history.all.len(), PAST);
        for past in &history.all {
            let size = size_of::<Past>() + 2 * past.cores.len() + past.top.iter().map(|top| 16 * top.len()).sum::<usize>();
            assert!(size < 1024, "{size}");
            assert_eq!(past.top.each_ref().map(|top| top.len()), [5, 5, 0, 5]);
            assert_eq!((past.top[0][0], past.top[1][0], past.core(63)), ((2999, 2999), (0, 3000), 630));
        }
        assert_eq!(history.line(|past| past.slot), (999 - 180..999).collect::<Vec<_>>());
        assert_eq!(history.busiest(64)[..2], [63, 62]);
        assert!(history.mentions(2999) && !history.mentions(1500));
    }
    #[test]
    fn chosen_time_stays_while_the_axis_moves() {
        let mut history = History::default();
        measure(&mut history, 0, 901, |second| second);
        assert_eq!((history.last().unwrap().slot, history.all.len()), (179, 180));
        let chosen = history.pick(60);
        assert_eq!((chosen, history.pick(0), history.pick(179), history.pick(5000)), (Some(119), None, Some(0), Some(0)));
        assert_eq!(history.seconds_ago(history.at(chosen).unwrap()), 300);
        measure(&mut history, 901, 1201, |second| second);
        assert_eq!((history.at(chosen).unwrap().slot, history.seconds_ago(history.at(chosen).unwrap())), (119, 600));
        // Fällt sie links heraus, bleibt der älteste Eintrag.
        measure(&mut history, 1201, 2401, |second| second);
        assert_eq!(history.at(chosen).unwrap().slot, 479 - 179);
        assert_eq!(history.step(chosen, true), Some(301));
        assert_eq!((history.step(chosen, false), history.step(Some(478), true), history.step(None, false), history.step(None, true)), (Some(300), None, Some(478), None));
    }
    #[test]
    fn a_pause_is_a_gap_and_a_late_value_is_not() {
        let mut history = History::default();
        for (seconds, lasted, cpu) in [(0, 1, 10), (5, 5, 20), (20, 15, 30), (60, 40, 40), (65, 5, 50), (70, 5, 60)] {
            history.add(seconds * 1000, lasted * 1000, values(cpu), [].into_iter(), [].into_iter());
        }
        let line = history.line(|past| past.values[CPU]);
        assert_eq!(line, [10, 20, 30, 30, 30, NOTHING, NOTHING, NOTHING, NOTHING, NOTHING, NOTHING, NOTHING, 40, 50]);
        // In der Lücke gibt es nichts zu wählen, es gilt der nächste Nachbar.
        assert_eq!((history.pick(8), history.pick(3), history.step(Some(4), true)), (Some(4), Some(12), Some(12)));
        // Nach einer Pause, die länger als die Zeitachse ist, fängt alles neu an.
        measure(&mut history, 2000, 2011, |_| 1);
        assert_eq!(history.line(|_| 1).len(), 2);
    }
    #[test]
    fn scale_moves_in_calm_steps() {
        const MB: u64 = 1 << 20;
        assert_eq!([0, 99 << 10, 101 << 10, 600 << 10, MB, 118 * MB, 3000 * MB].map(|most| limit(&[3, most, NOTHING], 0)),
            [100 << 10, 100 << 10, 200 << 10, MB, MB, 200 * MB, 5000 * MB]);
        assert_eq!((limit(&[], MB), limit(&[5 * MB, 5 * MB + 1], MB)), (MB, 10 * MB));
    }
}
