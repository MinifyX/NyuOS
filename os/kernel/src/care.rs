// SPDX-License-Identifier: GPL-2.0-or-later
//! Sieht fürs Wohlbefinden nach, was vorn ist und ob noch jemand tippt oder nur scrollt. Gerechnet wird in `uhrwerk::care`, gefragt in
//! `desktop::care`. Ist alles aus, sieht niemand nach. Ein Tag steht in der Registry des Benutzers, sonst nirgends.
use crate::{alarm, desktop, sync::SpinLock, time};
use alloc::{string::{String, ToString}, vec::Vec};
use uhrwerk::care::{browser, Ask, Day, Level, Seen, Watcher};

/// So oft wird nachgesehen, in Millisekunden.
pub const LOOKS: u64 = 5_000;
/// So oft wird ein laufender Tag gespeichert.
const SAVES: u64 = 60 * time::SECOND;

struct Book {
    owner: u32,
    watcher: Watcher,
    /// Beim letzten Blick war etwas eingeschaltet.
    on: bool,
    /// Gestern, wenn das noch nicht gespeichert ist
    done: Option<(u64, Day)>,
    unsaved: bool,
    saved: u64,
}
static BOOK: SpinLock<Option<Book>> = SpinLock::new(None);

/// Ab jetzt gehört der Tag diesem Benutzer.
pub fn load(user: u32, date: u64, lines: &[String]) {
    let watcher = Watcher::new(date, Day::read(lines.iter().map(String::as_str)));
    *BOOK.lock() = Some(Book { owner: user, watcher, on: false, done: None, unsaved: false, saved: time::now() });
}
/// Ein Blick auf den Schreibtisch. Liefert, wann der nächste fällig ist, und nichts, wenn alles aus ist.
pub fn look() -> Option<u64> {
    let (owner, care, [focus, shut]) = alarm::care()?;
    let on = care.is_on() || shut;
    if !on && !BOOK.lock().as_ref().is_some_and(|book| book.on) {
        return None;
    }
    let shown = if desktop::lock::is_open() { desktop::shown_programs() } else { Default::default() };
    // Steht schon eine Karte da, kommt keine zweite, auch nicht zu etwas anderem.
    let busy = !desktop::care::is_free();
    let wall = alarm::wall();
    let when = |at: u64| wall.saturating_sub(time::now().saturating_sub(at) / time::SECOND);
    let (ask, parts) = {
        let mut book = BOOK.lock();
        let book = book.as_mut().filter(|book| book.owner == owner)?;
        let waits = book.watcher.waits;
        book.watcher.waits |= busy;
        let front = shown.front.map(|at| &shown.open[at]);
        let seen = Seen { wall, touched: when(shown.touched), typed: when(shown.typed), scrolled: when(shown.scrolled), front, title: &shown.title, focus, shut };
        let (ask, done) = book.watcher.see(&care, &seen);
        if busy {
            book.watcher.waits = waits;
        }
        book.unsaved |= on || done.is_some();
        book.done = done.or(book.done.take());
        book.on = on;
        let parts = match &ask {
            Some(Ask::Remind { place, .. } | Ask::Aside { place, .. }) => parts(&book.watcher.day, place),
            _ => Vec::new(),
        };
        (ask, parts)
    };
    if let Some(ask) = ask {
        if !desktop::care::show(ask, parts, care.left(wall), false) {
            free();
        }
    }
    on.then_some(LOOKS)
}
/// In welchen Browsern diese Seite heute offen war, die längste zuerst
fn parts(day: &Day, name: &str) -> Vec<String> {
    let Some(place) = day.places.iter().find(|place| place.path.is_empty() && place.name == name) else { return Vec::new() };
    let mut parts: Vec<_> = place.parts.iter().filter(|part| part.1 >= 60).collect();
    parts.sort_by_key(|part| core::cmp::Reverse(part.1));
    parts.into_iter().map(|part| part.0.clone()).collect()
}
/// Es gab keinen Platz für die Karte. Beim nächsten Blick wird wieder gefragt.
fn free() {
    BOOK.lock().iter_mut().for_each(|book| book.watcher.waits = false);
}
/// Jemand hat geantwortet: Für diesen Ort ist so viele Sekunden Ruhe.
pub fn rest(place: &str, long: u64) {
    let wall = alarm::wall();
    BOOK.lock().iter_mut().for_each(|book| book.watcher.rest(place, wall, long));
}
/// Dieses Video ist Freizeit, auch wenn es sich niemand merken soll.
pub fn is_leisure(title: &str) {
    BOOK.lock().iter_mut().for_each(|book| book.watcher.is_leisure(title));
}
/// So viele Minuten war dieser Ort heute schon vorn.
pub fn minutes(name: &str) -> u32 {
    BOOK.lock().as_ref().and_then(|book| book.watcher.day.places.iter().find(|place| place.name == name).map(|place| place.total() / 60)).unwrap_or(0)
}
/// Zeigt eine Karte, wie sie aussehen würde.
pub fn example() {
    let Some((_, care, _)) = alarm::care() else { return };
    let (place, parts) = ("Instagram".to_string(), ["Firefox", "Chrome"].map(String::from).into());
    let ask = if care.level == Level::Strict { Ask::Aside { place, minutes: 12, endless: true, video: false, focus: false } } else { Ask::Remind { place, minutes: 12, endless: true } };
    desktop::care::show(ask, parts, care.left(alarm::wall()), true);
}
/// Löscht den laufenden Tag. Die früheren löscht das Programm selbst.
pub fn forget(user: u32) {
    if let Some(book) = BOOK.lock().as_mut().filter(|book| book.owner == user) {
        (book.watcher, book.done, book.unsaved) = (Watcher::new(book.watcher.date, Day::default()), None, false);
    }
}
/// Welche Tage zu speichern sind. `now`: auch, wenn es erst kurz her ist, etwa vor dem Ausschalten.
pub fn unsaved(user: u32, now: bool) -> Vec<(u64, Vec<String>)> {
    let mut book = BOOK.lock();
    let Some(book) = book.as_mut().filter(|book| book.owner == user && book.unsaved) else { return Vec::new() };
    if !now && book.done.is_none() && time::now() < book.saved + SAVES {
        return Vec::new();
    }
    (book.unsaved, book.saved) = (false, time::now());
    let today = (book.watcher.date, book.watcher.day.write());
    book.done.take().map(|(date, day)| (date, day.write())).into_iter().chain([today]).collect()
}
/// Ist dieses Programm ein Browser? Nur dort gibt es Seiten.
pub fn is_browser(path: &str) -> bool {
    browser(path).is_some()
}

/// Ab Werk sieht niemand nach. Eingeschaltet zählt es, und beim Ausschalten ist nach einem letzten Blick Schluss.
#[cfg(feature = "selftest")]
pub fn test(user: u32) {
    use crate::{scheduler, time::MILLISECOND};
    let before = BOOK.lock().take();
    load(user, 1, &[]);
    assert!(look().is_none() && unsaved(user, true).is_empty());
    alarm::obey(user, "wohl\thinweis\t0").unwrap();
    assert!(look() == Some(LOOKS));
    scheduler::sleep_until(time::now() + 1200 * MILLISECOND);
    assert!(look() == Some(LOOKS) && unsaved(user, true).last().is_some_and(|day| day.1.iter().any(|line| line.starts_with("H\t"))));
    alarm::obey(user, "wohl\tleeren").unwrap();
    assert!(unsaved(user, true).is_empty() && minutes("Instagram") == 0);
    alarm::obey(user, "wohl\thinweis\t0").unwrap();
    assert!(look().is_none() && look().is_none());
    *BOOK.lock() = before;
}
