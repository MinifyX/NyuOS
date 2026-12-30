// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie weit ein Programm ist, das gerade geladen und installiert wird. Was bis dahin gilt, bleibt, bis es wirklich da ist.
//!
//! Kennt keine Fenster und ist deshalb auf jedem Rechner prüfbar: `rustc --edition 2021 --test getting.rs && ./getting`

/// Was der Thread meldet, der lädt. Bei einem Fehler steht dabei, welcher.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum News {
    Percent(u32),
    /// So viel davon ist ungefähr geschafft, ein Installer verrät es nicht.
    Installing(u32),
    Done,
    Failed(u32),
    /// Der Installer ist fertig, meldet aber diesen Fehler. Ob das Programm trotzdem da ist, sieht man erst danach.
    Ended(u32),
}
/// Ab hier stehen die Fehler von Installern.
const CODES: i64 = 1000;
impl News {
    /// Passt so in eine Nachricht an das Fenster.
    pub fn code(self) -> i64 {
        match self {
            News::Percent(percent) => percent.min(100).into(),
            News::Installing(percent) => 101 + i64::from(percent.min(100)),
            News::Done => 202,
            News::Failed(why) => 203 + i64::from(why),
            News::Ended(code) => CODES + i64::from(code),
        }
    }
    pub fn from(code: i64) -> News {
        match code {
            0..=100 => News::Percent(code as u32),
            101..=201 => News::Installing(code as u32 - 101),
            202 => News::Done,
            CODES.. => News::Ended((code - CODES) as u32),
            _ => News::Failed((code - 203) as u32),
        }
    }
}
/// Wie viel ein Installer geschafft hat, geschätzt daran, was er auf die Platte geschrieben hat. `expected` kommt aus der Größe des Pakets.
/// Schreibt er mehr als gedacht, geht es immer langsamer weiter, ganz voll wird es erst am Ende.
pub fn installed(written: u64, expected: u64) -> u32 {
    let expected = expected.max(1);
    (if written <= expected { written * 85 / expected } else { 97 - 12 * expected / written }) as u32
}
#[derive(Default)]
pub struct Getting {
    /// Jeder Anlauf hat eine Nummer. Was von einem früheren noch ankommt, zählt nicht.
    round: u32,
    now: Option<(usize, News)>,
}
impl Getting {
    /// Beginnt mit diesem Programm, ein anderes wird dafür abgebrochen. Liefert die Nummer des Anlaufs.
    pub fn start(&mut self, which: usize) -> u32 {
        self.round += 1;
        self.now = Some((which, News::Percent(0)));
        self.round
    }
    pub fn stop(&mut self) -> u32 {
        self.round += 1;
        self.now = None;
        self.round
    }
    /// Liefert das Programm, sobald es fertig ist.
    pub fn hear(&mut self, round: u32, news: News) -> Option<usize> {
        let (which, _) = self.running().filter(|_| round == self.round)?;
        let ready = matches!(news, News::Done | News::Ended(_));
        self.now = (!ready).then_some((which, news));
        ready.then_some(which)
    }
    /// Was gerade lädt oder installiert wird
    pub fn running(&self) -> Option<(usize, News)> {
        self.now.filter(|now| !matches!(now.1, News::Failed(_)))
    }
    /// Laden und Installieren zusammen, von 0 bis 100. Laden dauert meistens länger.
    pub fn whole(&self) -> u32 {
        match self.now {
            Some((_, News::Percent(percent))) => percent * 6 / 10,
            Some((_, News::Installing(percent))) => 60 + percent * 4 / 10,
            _ => 0,
        }
    }
    /// Was zuletzt nicht ging und warum
    pub fn failed(&self) -> Option<(usize, u32)> {
        if let Some((which, News::Failed(why))) = self.now { Some((which, why)) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_the_way() {
        let mut getting = Getting::default();
        let round = getting.start(3);
        assert_eq!(getting.hear(round, News::Percent(43)), None);
        assert_eq!(getting.running(), Some((3, News::Percent(43))));
        assert_eq!(getting.hear(round, News::Installing(0)), None);
        assert_eq!(getting.whole(), 60);
        assert_eq!(getting.hear(round, News::Done), Some(3));
        assert_eq!((getting.running(), getting.failed()), (None, None));
        assert_eq!(getting.hear(round, News::Done), None);
        let round = getting.start(1);
        assert_eq!(getting.hear(round, News::Ended(0xc000_0139)), Some(1));
        assert_eq!((getting.running(), getting.failed()), (None, None));
    }
    #[test]
    fn late_news_do_not_count() {
        let mut getting = Getting::default();
        let first = getting.start(1);
        getting.stop();
        assert_eq!(getting.hear(first, News::Done), None);
        let second = getting.start(2);
        assert_eq!(getting.hear(first, News::Done), None);
        assert_eq!(getting.running(), Some((2, News::Percent(0))));
        getting.hear(second, News::Failed(1));
        assert_eq!((getting.running(), getting.failed()), (None, Some((2, 1))));
        assert_eq!(getting.hear(second, News::Done), None);
        getting.start(2);
        assert_eq!(getting.failed(), None);
    }
    #[test]
    fn installing_only_grows() {
        let steps: Vec<u32> = (0..400).map(|step| installed(step << 20, 100 << 20)).collect();
        assert!(steps.windows(2).all(|pair| pair[0] <= pair[1]) && steps[0] == 0 && steps[100] == 85 && steps[399] < 97);
        assert_eq!(installed(5, 0), 95);
    }
    #[test]
    fn codes() {
        for news in [News::Percent(0), News::Percent(100), News::Installing(0), News::Installing(100), News::Done, News::Failed(0), News::Failed(7), News::Ended(1), News::Ended(u32::MAX)] {
            assert_eq!(News::from(news.code()), news);
        }
    }
}
