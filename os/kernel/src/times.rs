// SPDX-License-Identifier: GPL-2.0-or-later
//! Sieht für die Zeiterfassung nach, welches Programm vorn ist und welche nur offen sind. Gezählt wird in `uhrwerk::times`, und nur,
//! wenn der Benutzer es in der „Uhr“ eingeschaltet hat. Ein Tag steht in dessen Registry, sonst nirgends, siehe `shell::memory`.
use crate::{alarm, desktop, sync::SpinLock, time};
use alloc::{string::String, vec::Vec};
use uhrwerk::times::{Day, Seen, Tracker};

/// So oft wird nachgesehen, in Millisekunden.
pub const LOOKS: u64 = 5_000;
/// So oft wird ein laufender Tag gespeichert.
const SAVES: u64 = 60 * time::SECOND;

struct Book {
    owner: Option<u32>,
    tracker: Tracker,
    /// Gestern, wenn das noch nicht gespeichert ist
    done: Option<(u64, Day)>,
    unsaved: bool,
    saved: u64,
}
static BOOK: SpinLock<Option<Book>> = SpinLock::new(None);

/// Ab jetzt gehört der Tag diesem Benutzer.
pub fn load(user: u32, date: u64, lines: &[String]) {
    let tracker = Tracker::new(date, Day::read(lines.iter().map(String::as_str)));
    *BOOK.lock() = Some(Book { owner: Some(user), tracker, done: None, unsaved: false, saved: time::now() });
}
/// Ein Blick auf den Schreibtisch. Liefert, wann der nächste fällig ist, und nichts, wenn niemand zählen will.
pub fn look() -> Option<u64> {
    let (owner, rules) = alarm::rules()?;
    // Gesperrt oder abgemeldet ist nichts vorn und nichts offen.
    let desktop::Shown { open, front, title, touched, .. } = if desktop::lock::is_open() { desktop::shown_programs() } else { Default::default() };
    let wall = alarm::wall();
    let idle = time::now().saturating_sub(touched) / time::SECOND;
    let mut book = BOOK.lock();
    let book = book.as_mut().filter(|book| book.owner == Some(owner))?;
    let (blocks, total) = (book.tracker.day.blocks.len(), book.tracker.day.total());
    let done = book.tracker.see(&rules, &Seen { wall, touched: wall.saturating_sub(idle), front, title: &title, open: &open });
    book.unsaved |= done.is_some() || rules.on && !open.is_empty() || (blocks, total) != (book.tracker.day.blocks.len(), book.tracker.day.total());
    book.done = done.or(book.done.take());
    rules.on.then_some(LOOKS)
}
/// Löscht den laufenden Tag. Die früheren löscht die „Uhr“ selbst.
pub fn forget(user: u32) {
    if let Some(book) = BOOK.lock().as_mut().filter(|book| book.owner == Some(user)) {
        (book.tracker, book.done, book.unsaved) = (Tracker::new(book.tracker.date, Day::default()), None, false);
    }
}
/// Welche Tage zu speichern sind. `now`: auch, wenn es erst kurz her ist, etwa vor dem Ausschalten.
pub fn unsaved(user: u32, now: bool) -> Vec<(u64, Vec<String>)> {
    let mut book = BOOK.lock();
    let Some(book) = book.as_mut().filter(|book| book.owner == Some(user) && book.unsaved) else { return Vec::new() };
    if !now && book.done.is_none() && time::now() < book.saved + SAVES {
        return Vec::new();
    }
    (book.unsaved, book.saved) = (false, time::now());
    let today = (book.tracker.date, book.tracker.day.write());
    book.done.take().map(|(date, day)| (date, day.write())).into_iter().chain([today]).collect()
}

/// Ein Fenster ist vorn, und es wird gezählt.
#[cfg(feature = "selftest")]
pub fn test(user: u32) {
    use crate::{scheduler, time::MILLISECOND};
    let before = BOOK.lock().take();
    load(user, 1, &[]);
    assert!(look().is_none() && unsaved(user, true).is_empty());
    alarm::obey(user, "zeiten\tan").unwrap();
    assert!(look() == Some(LOOKS));
    scheduler::sleep_until(time::now() + 1200 * MILLISECOND);
    look();
    let open = desktop::shown_programs().open;
    let days = unsaved(user, true);
    // Ist gerade kein Programm offen, gibt es auch nichts zu zählen.
    assert!(open.is_empty() || desktop::lock::is_open() && days.last().is_some_and(|day| day.1.iter().any(|line| line.starts_with("P\t"))), "{days:?}");
    forget(user);
    alarm::obey(user, "zeiten\taus").unwrap();
    assert!(look().is_none());
    *BOOK.lock() = before;
}
