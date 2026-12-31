// SPDX-License-Identifier: GPL-2.0-or-later
//! Bis zu drei Kurven. Gerechnet wird in kleinen Portionen: erst grob, dann immer feiner, und was schon da ist, bleibt beim Verschieben.
use alloc::{collections::BTreeMap, string::{String, ToString}, vec::Vec};
use blatt::Entry;
use grafik::Rect;
use rechenwerk::{show::{number, pasted}, sums::solve, Ratio, Trouble, World};

/// Punkte auf dem Bildschirm zwischen zwei Rechnungen
const STEP: i32 = 2;
/// So viele Rechnungen auf einmal
const BATCH: usize = 150;
/// Hundertstel, um die ein Ruck am Rad vergrößert
const ZOOM: i64 = 118;
/// Weiter lohnt es nicht zu zeichnen.
const FAR: i64 = 1 << 30;

#[derive(Default)]
struct Curve {
    /// So, wie `solve` es liest, leer ohne Funktion
    text: String,
    /// Höhe über der Achse in 1/256 Punkt
    points: BTreeMap<i32, Option<i64>>,
}
pub struct Graph {
    pub entries: [Entry; 3],
    curves: [Curve; 3],
    /// Wo der Nullpunkt liegt, von der Mitte aus
    pub origin: (i32, i32),
    /// Eine Einheit in 1/256 Punkt
    zoom: i64,
    pub done: bool,
}
impl Default for Graph {
    fn default() -> Self {
        let mut graph = Graph { entries: ["x²-2", "2sin(x)", "0,5x+1"].map(Entry::new), curves: Default::default(), origin: (0, 0), zoom: 46 * 256, done: false };
        graph.changed();
        graph
    }
}
/// Eine Funktion von x. Gewinkelt wird im Bogenmaß, wie bei Kurven üblich.
fn value(text: &str, x: Ratio) -> Result<Ratio, Trouble> {
    solve(text, World { radians: true, names: &[('x', x)], start: None, coarse: true })
}
/// `None`, wenn dort keine Funktion steht
fn readable(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text.strip_prefix("y").map_or(text, |rest| rest.trim_start().strip_prefix('=').unwrap_or(text));
    // `pasted` macht aus x ein Malzeichen, hier ist es die Unbekannte.
    let mut out = String::new();
    for (at, part) in text.split(['x', 'X']).enumerate() {
        if at > 0 {
            out.push('x');
        }
        if !part.trim().is_empty() {
            out += &pasted(part)?;
        }
    }
    let good = |x: i64| matches!(value(&out, Ratio::of(x, 7).ok()?), Ok(_) | Err(Trouble::Never | Trouble::Zero | Trouble::Large)).then_some(());
    good(3).and(good(-5)).filter(|_| !out.is_empty())?;
    Some(out)
}
impl Graph {
    /// Liest die Felder neu. Unveränderte Kurven behalten ihre Punkte.
    pub fn changed(&mut self) {
        for (entry, curve) in self.entries.iter().zip(&mut self.curves) {
            let new = readable(&entry.text).unwrap_or_default();
            if new != curve.text {
                *curve = Curve { text: new, points: BTreeMap::new() };
                self.done = false;
            }
        }
    }
    pub fn is_wrong(&self, at: usize) -> bool {
        self.curves[at].text.is_empty() && !self.entries[at].text.trim().is_empty()
    }
    /// Vergrößert um die Stelle `x`, `y` von der Mitte aus.
    pub fn wheel(&mut self, delta: i32, x: i32, y: i32) {
        let new = (if delta > 0 { self.zoom * ZOOM / 100 } else { self.zoom * 100 / ZOOM }).clamp(256, 40_000 * 256);
        let turn = |origin: i32, at: i32| (i64::from(at) - i64::from(at - origin) * new / self.zoom).clamp(-1_000_000, 1_000_000) as i32;
        self.origin = (turn(self.origin.0, x), turn(self.origin.1, y));
        self.zoom = new;
        self.curves.iter_mut().for_each(|curve| curve.points.clear());
        self.done = false;
    }
    pub fn move_by(&mut self, x: i32, y: i32) {
        self.origin = ((self.origin.0 + x).clamp(-1_000_000, 1_000_000), (self.origin.1 + y).clamp(-1_000_000, 1_000_000));
        self.done = false;
    }
    fn at(&self, x: i32) -> Option<Ratio> {
        Ratio::of(i64::from(x) * 256, self.zoom).ok()
    }
    fn first(&self, width: i32) -> i32 {
        (-width / 2 - self.origin.0).div_euclid(STEP) - 1
    }
    /// Rechnet die nächsten Punkte aus.
    pub fn work(&mut self, width: i32) {
        let (first, last) = (self.first(width), self.first(width) + width / STEP + 3);
        let mut left = BATCH;
        for every in [16, 4, 1] {
            for curve in 0..3 {
                if self.curves[curve].text.is_empty() {
                    continue;
                }
                for at in first.div_euclid(every)..=last.div_euclid(every) + 1 {
                    let at = at * every;
                    if self.curves[curve].points.contains_key(&at) {
                        continue;
                    }
                    if left == 0 {
                        return;
                    }
                    left -= 1;
                    let high = self.at(at * STEP).and_then(|x| value(&self.curves[curve].text, x).ok()).map(|y| y.mul(&Ratio::from(self.zoom)).ok().and_then(|y| y.near()).unwrap_or(if y.is_minus() { -FAR } else { FAR }).clamp(-FAR, FAR));
                    self.curves[curve].points.insert(at, high);
                }
            }
        }
        self.done = true;
    }
    /// Kurve als Linienzug von der Ecke der Fläche aus, in 1/256 Punkt. Springt sie, etwa beim Tangens, ist dort eine Lücke.
    pub fn line(&self, at: usize, area: &Rect) -> Vec<Option<(i64, i64)>> {
        let (first, last) = (self.first(area.width()), self.first(area.width()) + area.width() / STEP + 3);
        let high = i64::from(area.height()) * 256;
        let middle = (i64::from(area.width() / 2 + self.origin.0) * 256, i64::from(area.height() / 2 + self.origin.1) * 256);
        let mut out = Vec::new();
        let mut before: Option<i64> = None;
        for (&x, &y) in self.curves[at].points.range(first - 16..=last + 16) {
            let new = y.map(|y| middle.1 - y);
            let jumps = matches!((before, new), (Some(a), Some(b)) if (a - b).abs() > high * 3 / 2 && (a < 0) != (b < 0));
            if jumps {
                out.push(None);
            }
            out.push(new.map(|y| (middle.0 + i64::from(x * STEP) * 256, y.clamp(-4 * high, 5 * high))));
            before = new;
        }
        out
    }
    /// Abstand der Linien: 1, 2 oder 5 mal eine Zehnerpotenz
    fn step(&self) -> Ratio {
        let ten = |power: i32| if power < 0 { Ratio::of(1, 10i64.pow(-power as u32)) } else { Ratio::of(10i64.pow(power as u32), 1) };
        (-5..6).flat_map(|power| [1, 2, 5].map(|one| (one, power))).filter_map(|(one, power)| ten(power).ok()?.mul(&Ratio::from(one)).ok())
            .find(|step| step.mul(&Ratio::from(self.zoom)).ok().and_then(|wide| wide.near()).is_some_and(|wide| wide >= 50 * 256)).unwrap_or(Ratio::from(1_000_000))
    }
    /// Linien von `-half` bis `half` um die Mitte: Stelle und Beschriftung, die Achse selbst ohne
    pub fn lines(&self, half: i32, down: bool) -> Vec<(i32, String)> {
        let step = self.step();
        let origin = if down { self.origin.1 } else { self.origin.0 };
        let Some(wide) = step.mul(&Ratio::from(self.zoom)).ok().and_then(|wide| wide.near()) else { return Vec::new() };
        let from = i64::from(-half - origin) * 256 / wide - 1;
        let to = i64::from(half - origin) * 256 / wide + 1;
        (from..=to).map(|at| {
            let value = step.mul(&Ratio::from(if down { -at } else { at })).unwrap_or(Ratio::from(0));
            (origin + (at * wide / 256) as i32, if at == 0 { String::new() } else { number(&value, 7) })
        }).filter(|one| one.0.abs() <= half).collect()
    }
    /// x und y der ersten Kurve unter der Stelle `x` von der Mitte aus
    pub fn read(&self, x: i32) -> Option<(String, String)> {
        let at = self.at(x - self.origin.0)?;
        let y = value(&self.curves.iter().find(|curve| !curve.text.is_empty())?.text, at.clone());
        let short = |value: &Ratio| number(&value.rounded(if self.zoom > 2000 * 256 { 5 } else { 2 }), 9);
        Some((short(&at), y.map_or("nicht da".to_string(), |y| short(&y))))
    }
}
