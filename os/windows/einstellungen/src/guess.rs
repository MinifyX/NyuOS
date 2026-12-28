// SPDX-License-Identifier: GPL-2.0-or-later
//! Errät das Layout einer Tastatur: Welches Zeichen soll jemand suchen, und was bleibt übrig, wenn er die Taste gedrückt hat? Die Fragen
//! ergeben sich aus den Tabellen, ein neues Layout braucht hier nichts.
use alloc::vec::Vec;
use nt::keyboard::{alone, character, Layout, Shift, LAYOUTS};

/// Die Taste neben links Umschalt fehlt vielen Tastaturen, danach wird nicht gefragt.
const EXTRA: u8 = 0x56;

/// Tasten, auf denen ein Zeichen steht
pub fn keys() -> impl Iterator<Item = u8> {
    (0x02..=0x0d).chain(0x10..=0x1b).chain(0x1e..=0x29).chain(0x2b..=0x35).chain([EXTRA])
}
/// Was unten auf der Taste steht, mit `shift` oben. Buchstaben stehen groß da, und nur einmal. Schreibt die Umschalttaste etwas anderes,
/// bleiben sie klein, etwa é auf der 2 in Frankreich.
pub fn printed(layout: &Layout, scan: u8, shift: bool) -> Option<char> {
    let read = |shift| character(layout, scan, false, Shift { shift, ..Shift::default() }).map(|c| alone(c).unwrap_or(c));
    let (c, upper) = (read(false)?, read(true));
    let one = upper.filter(|&upper| c.is_alphabetic() && c.to_uppercase().eq([upper])).unwrap_or(c);
    if shift { upper.filter(|&upper| upper != one) } else { Some(one) }
}
/// Leicht zu verwechseln oder kaum zu erkennen. Danach wird nur gefragt, wenn sonst nichts mehr hilft.
const TRICKY: &str = "´`'‚¨^~˝˙˛¸°ˇ˘·,.|¦";

/// Wo welches Zeichen steht
struct Board<'a> {
    layout: &'a Layout,
    /// Zeichen und Taste, geordnet. Dabei ist auch, was rechts unten für AltGr steht, aber keine Buchstaben, die druckt kaum jemand auf.
    keys: Vec<(char, u8)>,
}
impl<'a> Board<'a> {
    fn new(layout: &'a Layout) -> Self {
        let mut all: Vec<(char, u8)> = keys().flat_map(|scan| [false, true].into_iter().filter_map(move |shift| Some((printed(layout, scan, shift)?, scan)))).collect();
        all.extend(layout.alt_gr.iter().filter(|one| one.1 != '\0' && alone(one.1).is_none() && !one.1.is_alphabetic()).map(|one| (one.1, one.0)));
        all.sort_unstable();
        all.dedup();
        Board { layout, keys: all }
    }
    /// Die Taste mit diesem Zeichen, `None`: gibt es nicht. `Err`: Es steht zweimal da oder auf der Taste, die vielen fehlt, dann verrät
    /// es nichts.
    fn key(&self, c: char) -> Result<Option<u8>, ()> {
        let from = self.keys.partition_point(|one| one.0 < c);
        let mut found = self.keys[from..].iter().take_while(|one| one.0 == c).map(|one| one.1);
        match (found.next(), found.next()) {
            (_, Some(_)) | (Some(EXTRA), _) => Err(()),
            (key, None) => Ok(key),
        }
    }
}
fn boards<'a>(left: &[&'a Layout]) -> Vec<Board<'a>> {
    left.iter().map(|layout| Board::new(layout)).collect()
}
/// Das Zeichen, das im Schnitt am meisten aussortiert
fn best(left: &[&Board]) -> Option<char> {
    let mut signs: Vec<char> = left.iter().flat_map(|board| board.keys.iter().map(|one| one.0)).collect();
    signs.sort_unstable();
    signs.dedup();
    let rate = |c: char| {
        let mut places = left.iter().map(|board| board.key(c)).collect::<Result<Vec<_>, ()>>().ok()?;
        places.sort_unstable();
        let missing = places.iter().filter(|key| key.is_none()).count();
        let groups = places.chunk_by(|one, two| one == two).map(|group| group.len());
        let (count, squares) = groups.fold((0, 0), |(count, squares), many| (count + 1, squares + many * many));
        // Zuerst ein Buchstabe, das versteht jeder. Eine Taste zu suchen, die es nicht gibt, dauert am längsten.
        let first = left.len() == LAYOUTS.len() && !c.is_ascii_uppercase();
        (count > 1).then_some((first, TRICKY.contains(c), squares * 10 + missing * 10, !c.is_ascii_uppercase(), c))
    };
    signs.into_iter().filter_map(rate).min().map(|one| one.4)
}
/// Wonach als Nächstes gefragt wird. `None`: Mehr lässt sich nicht unterscheiden.
pub fn question(left: &[&Layout]) -> Option<char> {
    best(&boards(left).iter().collect::<Vec<_>>())
}
/// Was nach dieser Antwort noch passt. `None`: Diese Taste gibt es nicht.
pub fn answer<'a>(left: &[&'a Layout], c: char, scan: Option<u8>) -> Vec<&'a Layout> {
    boards(left).iter().filter(|board| board.key(c) == Ok(scan)).map(|board| board.layout).collect()
}
/// So viele Fragen kommen höchstens noch.
pub fn remaining(left: &[&Layout]) -> usize {
    most(&boards(left).iter().collect::<Vec<_>>())
}
fn most(left: &[&Board]) -> usize {
    let Some(c) = best(left) else { return 0 };
    let mut places: Vec<_> = left.iter().map(|board| board.key(c)).collect();
    places.sort_unstable();
    places.dedup();
    1 + places.into_iter().map(|key| most(&left.iter().copied().filter(|board| board.key(c) == key).collect::<Vec<_>>())).max().unwrap_or(0)
}
