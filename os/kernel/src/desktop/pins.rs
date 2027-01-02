// SPDX-License-Identifier: GPL-2.0-or-later
//! Programs pinned to the taskbar: what stands in the row, dragging them into another order, and what programs may know and ask about it.
//!
//! `start::memory` keeps the list. In the plain bar every window has its own place, in the dock a program has one for all of them. So the
//! windows of a pinned program stand where it is pinned, and everything else follows behind.
use super::{notice::{Notice, Part}, rights::{Card, WINDOW}, start::memory::Pin, *};
use crate::{accounts, process::Process, rights};
use grafik::motion::{Curve, WHOLE};
use alloc::format;
#[cfg(feature = "selftest")]
use nt::option::*;

/// How long an icon takes to its new place, or to grow into the row and out of it
const MOVE: u64 = 400 * MILLISECOND;
const WAY: Curve = Curve([160, 1000, 300, 1000]);
/// The pointer has to go this far before a click becomes a drag.
const FAR: i32 = 6;
/// Programs that named themselves, see `name`
const MOST_NAMES: usize = 64;
const LONGEST_NAME: usize = 128;

/// What stands in one place of the plain bar
#[derive(Clone, PartialEq, Debug)]
pub enum Item {
    Window(u32),
    /// Pinned and without a window. Empty is the console.
    Pinned(String),
    /// Not to be clicked: still starting, or just unpinned
    Passing(String),
}
#[derive(Clone, PartialEq, Debug)]
enum Who {
    Window(u32),
    Program(String),
}
/// Where something stands when nothing moves, along the bar in 1/256 points
struct Span {
    who: Who,
    path: String,
    from: i32,
    to: i32,
}
impl Span {
    fn middle(&self) -> i32 {
        (self.from + self.to) / 2
    }
}
/// The mouse holds a pinned program.
struct Hold {
    path: String,
    hit: Hit,
    start: (i32, i32),
    /// Screen whose taskbar it is
    at: usize,
    /// From its middle to the pointer, and where its middle is now. Both in 1/256 points
    grip: i32,
    place: i32,
    moves: bool,
}
struct Glide {
    who: Who,
    from: i32,
    now: i32,
    since: u64,
}
/// A program without windows that was just pinned or unpinned
struct Change {
    path: String,
    /// Its place among the pinned ones
    at: usize,
    on: bool,
    since: u64,
    /// So much of its place it has, up to 256
    part: i32,
}
#[derive(Default)]
pub struct Pins {
    /// Their files are not there, maybe only until a drive is plugged in again. So they stay in the list.
    gone: Vec<String>,
    hold: Option<Hold>,
    glides: Vec<Glide>,
    changes: Vec<Change>,
    /// Path and AppUserModelID
    names: Vec<(String, String)>,
    /// What was unpinned last, and where it stood in the list
    undo: Option<(usize, Pin)>,
}

impl Desktop {
    /// Pinned programs that show in this kind of taskbar
    fn pinned(&self) -> impl Iterator<Item = &str> {
        let dock = self.has_dock();
        self.start.memory.bar.iter().filter(move |pin| dock || !pin.docked).map(|pin| pin.path.as_str())
            .filter(|path| !self.row.pins.gone.iter().any(|gone| gone.eq_ignore_ascii_case(path)))
    }
    pub fn has_pins(&self) -> bool {
        self.pinned().next().is_some()
    }
    pub fn is_pinned(&self, path: &str) -> bool {
        self.pinned().any(|own| own.eq_ignore_ascii_case(path))
    }
    /// Pinned programs with those that are just leaving, how much of its place each has, and whether it is still pinned
    pub fn pinned_row(&self) -> Vec<(String, i32, bool)> {
        let changes = &self.row.pins.changes;
        let part = |path: &str| changes.iter().find(|one| one.on && one.path.eq_ignore_ascii_case(path)).map_or(256, |one| one.part);
        let mut row: Vec<_> = self.pinned().map(|path| (path.into(), part(path), true)).collect();
        for one in changes.iter().filter(|one| !one.on) {
            row.insert(one.at.min(row.len()), (one.path.clone(), one.part, false));
        }
        row
    }
    /// The row of the plain bar: each place and how much of it there is, up to 256
    pub fn bar_items(&self) -> Vec<(Item, i32)> {
        let mut windows: Vec<(u32, String)> = self.listed().into_iter().map(|id| (id, self.find(id).map(dock::path_of).unwrap_or_default())).collect();
        let mut items = Vec::new();
        for (path, part, stays) in self.pinned_row() {
            let before = items.len();
            if stays {
                windows.retain(|(id, own)| {
                    let here = own.eq_ignore_ascii_case(&path);
                    if here {
                        items.push((Item::Window(*id), 256));
                    }
                    !here
                });
            }
            if items.len() == before {
                items.push((if stays { Item::Pinned(path) } else { Item::Passing(path) }, part));
            }
        }
        items.extend(windows.into_iter().map(|(id, _)| (Item::Window(id), 256)));
        // A pinned program without a window hops where it stands.
        let new: Vec<_> = self.launching().filter(|(path, _)| !items.iter().any(|item| matches!(&item.0, Item::Pinned(own) if own.eq_ignore_ascii_case(path))))
            .map(|(path, part)| (Item::Passing(path.into()), part)).collect();
        items.extend(new);
        items
    }
    /// Path of a program in the taskbar
    fn path_at(&self, hit: Hit) -> Option<String> {
        match hit {
            Hit::Taskbar(id) => self.find(id).map(dock::path_of),
            Hit::Dock(i) if self.has_dock() => self.dock_program(i.into()),
            Hit::Dock(i) => match self.bar_items().into_iter().nth(i.into())?.0 {
                Item::Pinned(path) => Some(path),
                _ => None,
            },
            _ => None,
        }
    }
    /// Path and whether it is pinned
    pub fn slot_program(&self, hit: Hit) -> Option<(String, bool)> {
        let path = self.path_at(hit)?;
        let pinned = self.is_pinned(&path);
        Some((path, pinned))
    }
    /// What the n-th program in the taskbar is, for the shortcuts with a digit
    pub fn nth_slot(&self, at: usize) -> Option<Hit> {
        if self.has_dock() {
            return self.dock_programs().nth(at);
        }
        let hits = self.bar_items().into_iter().enumerate().filter_map(|(i, (item, _))| match item {
            Item::Window(id) => Some(Hit::Taskbar(id)),
            Item::Pinned(_) => Some(Hit::Dock(i as u8)),
            Item::Passing(_) => None,
        });
        { hits }.nth(at)
    }
    /// Where the middle of something without a window is, along the bar
    pub fn slot_middle(&self, hit: Hit) -> Option<i32> {
        let path = self.path_at(hit)?;
        self.spans(self.dock.here).into_iter().find(|span| span.path.eq_ignore_ascii_case(&path)).map(|span| span.middle() / 256)
    }
    fn spans(&self, at: usize) -> Vec<Span> {
        if self.has_dock() {
            return self.dock_spans(at).into_iter().map(|(path, from, to)| Span { who: Who::Program(path.clone()), path, from, to }).collect();
        }
        self.cells_on(at).1.into_iter().map(|(item, area)| {
            let (from, to) = self.ends(&area);
            let (who, path) = match item {
                Item::Window(id) => (Who::Window(id), self.find(id).map(dock::path_of).unwrap_or_default()),
                Item::Pinned(path) | Item::Passing(path) => (Who::Program(path.clone()), path),
            };
            Span { who, path, from: from * 256, to: to * 256 }
        }).collect()
    }
    /// The pinned ones, each with all its windows
    fn groups(&self, at: usize) -> Vec<Span> {
        let spans = self.spans(at);
        self.pinned().filter_map(|path| {
            let own = || spans.iter().filter(|span| span.path.eq_ignore_ascii_case(path));
            Some(Span { who: Who::Program(path.into()), path: path.into(), from: own().map(|span| span.from).min()?, to: own().map(|span| span.to).max()? })
        }).collect()
    }
    fn held_pin(&self) -> Option<&Hold> {
        self.row.pins.hold.as_ref().filter(|hold| hold.moves && matches!(self.drag, Some(Drag::Pin)))
    }
    /// Is an icon being dragged? Then nothing else lights up under the pointer.
    pub fn moves_pin(&self) -> bool {
        self.held_pin().is_some()
    }
    /// How far everything is from its place right now, in 1/256 points
    pub fn shifts(&self) -> Shifts<'_> {
        let held = self.held_pin().and_then(|hold| {
            let own = self.groups(hold.at).into_iter().find(|span| span.path.eq_ignore_ascii_case(&hold.path))?;
            Some((hold.path.as_str(), hold.place - own.middle()))
        });
        Shifts { held, glides: &self.row.pins.glides }
    }
    /// Changes the order. Whatever stands somewhere else afterwards glides there.
    fn reorder(&mut self, work: impl FnOnce(&mut Self)) {
        let here = self.dock.here;
        self.damage_taskbar();
        let before = self.spans(here);
        work(self);
        if self.is_calm() || self.lock.is_some() {
            self.row.pins.glides.clear();
            self.row.pins.changes.clear();
        } else {
            for span in self.spans(here) {
                let Some(old) = before.iter().find(|old| old.who == span.who).filter(|old| old.middle() != span.middle()) else { continue };
                let glides = &mut self.row.pins.glides;
                let now = glides.iter().position(|glide| glide.who == span.who).map_or(0, |at| glides.swap_remove(at).now);
                let from = old.middle() + now - span.middle();
                glides.push(Glide { who: span.who, from, now: from, since: time::now() });
            }
        }
        self.damage_taskbar();
        self.look();
    }
    /// Pins a program to the taskbar or takes it away.
    pub fn pin_bar(&mut self, path: &str, on: bool) {
        if self.is_pinned(path) == on {
            return;
        }
        let same = |own: &str| own.eq_ignore_ascii_case(path);
        let open = self.listed().into_iter().any(|id| self.find(id).is_some_and(|window| same(&dock::path_of(window)))) || self.launching().any(|one| same(one.0));
        let old = self.start.memory.bar.iter().position(|pin| same(&pin.path)).map(|at| (at, self.start.memory.bar[at].clone()));
        let place = self.pinned().position(same);
        self.reorder(|own| {
            own.change_memory(|memory| memory.pin_bar(path, on));
            let at = own.pinned().position(same).or(place).unwrap_or(0);
            let changes = &mut own.row.pins.changes;
            changes.retain(|one| !same(&one.path));
            if !open {
                changes.push(Change { path: path.into(), at, on, since: time::now(), part: if on { 0 } else { 256 } });
            }
        });
        if on {
            self.row.pins.undo = None;
            self.drop_pills(Notice::unpins, news::Event::Late, false);
        } else {
            self.row.pins.undo = old;
            self.tell_unpinned(self.start.name_of(path), open);
        }
    }
    /// Someone answered the notice that a program is no longer pinned.
    pub fn answer_unpinned(&mut self, part: Part) {
        let Some((at, pin)) = self.row.pins.undo.take().filter(|_| part == Part::Yes) else { return };
        self.reorder(|own| {
            own.row.pins.changes.clear();
            own.change_memory(|memory| if !memory.bar.iter().any(|other| other.path.eq_ignore_ascii_case(&pin.path)) {
                memory.bar.insert(at.min(memory.bar.len()), pin);
            });
        });
    }

    /// A press on a program. A pinned one waits for the release, because it could be dragged.
    pub fn press_program(&mut self, hit: Hit) {
        let at = self.screen_at(self.pointer).unwrap_or(0);
        let along = self.along(self.pointer) * 256 + 128;
        let held = self.slot_program(hit).filter(|own| own.1).and_then(|(path, _)| {
            // In the dock a minimized window can stand apart from its program.
            let near = self.dock_grip() * 256;
            let own = self.groups(at).into_iter().find(|span| span.path.eq_ignore_ascii_case(&path) && (span.from - near..span.to + near).contains(&along))?;
            let half = (own.to - own.from) / 2;
            let grip = (along - own.middle()).clamp(-half, half);
            Some(Hold { path, hit, start: self.pointer, at, grip, place: own.middle(), moves: false })
        });
        match held {
            Some(hold) => {
                self.row.pins.hold = Some(hold);
                self.drag = Some(Drag::Pin);
            }
            None => self.use_slot(hit),
        }
    }
    /// What a click does
    pub fn use_slot(&mut self, hit: Hit) {
        match (hit, self.path_at(hit)) {
            (Hit::Taskbar(id), _) => self.press_slot(id),
            (_, Some(path)) if path.is_empty() => self.show_console(),
            (_, Some(path)) => start::choose_path(path),
            (Hit::Dock(i), None) if self.has_dock() => self.press_dock(i),
            _ => {}
        }
    }
    pub fn drag_pin(&mut self) {
        let (x, y) = self.pointer;
        let along = self.along(self.pointer) * 256 + 128;
        let Some(hold) = &mut self.row.pins.hold else { return };
        if !hold.moves && (x - hold.start.0).abs().max((y - hold.start.1).abs()) < FAR {
            return;
        }
        hold.moves = true;
        let (at, path, wanted) = (hold.at, hold.path.clone(), along - hold.grip);
        self.damage_label();
        // One step per neighbor it passes, a quick movement passes several.
        for _ in 0..start::memory::MOST_PINS {
            let groups = self.groups(at);
            let Some(i) = groups.iter().position(|span| span.path.eq_ignore_ascii_case(&path)) else { break };
            let half = (groups[i].to - groups[i].from) / 2;
            let (first, last) = (groups[0].from + half, groups[groups.len() - 1].to - half);
            let place = wanted.min(last).max(first);
            if let Some(hold) = &mut self.row.pins.hold {
                hold.place = place;
            }
            // Its edge has to pass the middle of the other one.
            let next = groups.get(i + 1).filter(|next| place + half > next.middle());
            let Some(other) = next.or_else(|| i.checked_sub(1).map(|i| &groups[i]).filter(|before| place - half < before.middle())) else { break };
            let other = other.path.clone();
            self.reorder(|own| own.start.memory.move_pin(&path, &other));
        }
        self.damage_taskbar();
        self.look();
    }
    /// The mouse lets go. A dragged icon glides to its place, without a drag it was a click.
    pub fn release_pin(&mut self) {
        let Some(hit) = self.drop_pin() else { return };
        if self.under == hit {
            self.use_slot(hit);
        }
    }
    /// Lets go without a click. Returns what was pressed if it was not dragged.
    pub fn drop_pin(&mut self) -> Option<Hit> {
        let hold = self.row.pins.hold.take()?;
        if !hold.moves {
            return Some(hold.hit);
        }
        let calm = self.is_calm();
        for span in self.spans(hold.at).into_iter().filter(|span| span.path.eq_ignore_ascii_case(&hold.path)) {
            self.row.pins.glides.retain(|glide| glide.who != span.who);
        }
        let own = self.groups(hold.at).into_iter().find(|span| span.path.eq_ignore_ascii_case(&hold.path));
        if let Some(from) = own.map(|own| hold.place - own.middle()).filter(|&from| from != 0 && !calm) {
            for span in self.spans(hold.at).into_iter().filter(|span| span.path.eq_ignore_ascii_case(&hold.path)) {
                self.row.pins.glides.push(Glide { who: span.who, from, now: from, since: time::now() });
            }
        }
        // The order is already right, now it gets saved.
        self.change_memory(|_| {});
        self.damage_taskbar();
        self.look();
        None
    }
    /// Moves everything on. Returns when the next picture is due.
    pub fn animate_pins(&mut self) -> Option<u64> {
        self.animate_pins_at(time::now())
    }
    fn animate_pins_at(&mut self, now: u64) -> Option<u64> {
        // Something else took the mouse away, a question for example.
        if self.row.pins.hold.is_some() && !matches!(self.drag, Some(Drag::Pin)) {
            self.drop_pin();
        }
        if self.row.pins.glides.is_empty() && self.row.pins.changes.is_empty() {
            return None;
        }
        self.damage_taskbar();
        let way = |since: u64| WAY.at((now.saturating_sub(since).min(MOVE) * WHOLE as u64 / MOVE) as i32);
        let pins = &mut self.row.pins;
        pins.glides.retain_mut(|glide| {
            glide.now = (i64::from(glide.from) * i64::from(WHOLE - way(glide.since)) / i64::from(WHOLE)) as i32;
            now < glide.since + MOVE
        });
        pins.changes.retain_mut(|one| {
            let part = (way(one.since) / (WHOLE / 256)).clamp(0, 256);
            one.part = if one.on { part } else { 256 - part };
            now < one.since + MOVE
        });
        self.damage_taskbar();
        self.look();
        Some(time::now() + SECOND / 120)
    }
    pub fn settle_pins(&mut self) {
        if !self.row.pins.glides.is_empty() || !self.row.pins.changes.is_empty() {
            self.damage_taskbar();
            self.row.pins.glides.clear();
            self.row.pins.changes.clear();
            self.damage_taskbar();
        }
    }
}
/// See `Desktop::shifts`
pub struct Shifts<'a> {
    held: Option<(&'a str, i32)>,
    glides: &'a [Glide],
}
impl Shifts<'_> {
    pub fn is_held(&self, path: &str) -> bool {
        self.held.is_some_and(|held| held.0.eq_ignore_ascii_case(path))
    }
    fn of(&self, path: &str, who: impl Fn(&Who) -> bool) -> i32 {
        match self.held {
            Some((held, shift)) if held.eq_ignore_ascii_case(path) => shift,
            _ => self.glides.iter().find(|glide| who(&glide.who)).map_or(0, |glide| glide.now),
        }
    }
    pub fn of_window(&self, id: u32, path: &str) -> i32 {
        self.of(path, |who| *who == Who::Window(id))
    }
    pub fn of_program(&self, path: &str) -> i32 {
        self.of(path, |who| matches!(who, Who::Program(own) if own.eq_ignore_ascii_case(path)))
    }
}

/// What `shell::pins` needs: all pinned programs, those that show, and how programs named themselves
pub struct State {
    pub all: Vec<String>,
    pub shown: Vec<String>,
    pub names: Vec<(String, String)>,
}
/// `None`: Someone else sits here now, or their list is not loaded yet.
pub fn state(user: u32) -> Option<State> {
    with(|desktop| (desktop.start.owner == Some(user)).then(|| {
        let (dock, memory) = (desktop.has_dock(), &desktop.start.memory);
        State { all: memory.bar.iter().map(|pin| pin.path.clone()).collect(), shown: memory.bar.iter().filter(|pin| dock || !pin.docked).map(|pin| pin.path.clone()).collect(), names: desktop.row.pins.names.clone() }
    })).flatten()
}
pub fn set_gone(user: u32, gone: Vec<String>) {
    with(|desktop| if desktop.start.owner == Some(user) && desktop.row.pins.gone != gone {
        desktop.damage_taskbar();
        desktop.row.pins.gone = gone;
        desktop.damage_taskbar();
        desktop.look();
    });
}
fn path_of(process: &Process) -> String {
    let path = String::from_utf16_lossy(&process.program.path);
    path.strip_prefix(r"\??\").map(String::from).unwrap_or(path)
}
/// A program says which AppUserModelID it has. It belongs into its shortcut in the folder of the pinned ones.
pub fn name(process: &Process, name: String) -> Result<(), Status> {
    if process.token.is_confined() {
        return Err(Status::ACCESS_DENIED);
    }
    if name.is_empty() || name.chars().count() > LONGEST_NAME {
        return Err(Status::INVALID_PARAMETER);
    }
    let path = path_of(process);
    with(|desktop| {
        let (pinned, names) = (desktop.is_pinned(&path), &mut desktop.row.pins.names);
        if names.iter().any(|own| own.0.eq_ignore_ascii_case(&path) && own.1 == name) {
            return;
        }
        names.retain(|own| !own.0.eq_ignore_ascii_case(&path));
        names.truncate(MOST_NAMES - 1);
        names.insert(0, (path, name));
        if pinned {
            start::WANTED.signal();
        }
    });
    Ok(())
}
/// Is this program pinned, and may it ask for that? After a no it may not.
pub fn look_up(process: &Process) -> [bool; 2] {
    let path = path_of(process);
    let confined = process.token.is_confined();
    with(|desktop| {
        let (pinned, memory) = (desktop.is_pinned(&path), &desktop.start.memory);
        let refused = memory.never.iter().any(|own| own.eq_ignore_ascii_case(&path));
        let room = memory.bar.len() < start::memory::MOST_PINS;
        [pinned, !confined && !desktop.is_away(&process.program) && (pinned || !refused && room)]
    }).unwrap_or_default()
}
fn card(name: String, path: String) -> Card {
    Card { question: "An die Leiste anheften?".into(), about: format!("{name} möchte dort bleiben, auch wenn es zu ist. Lösen kannst du es jederzeit mit einem Rechtsklick.").into(), name, kind: "Programm".into(), sign: WINDOW,
        rows: alloc::vec![("Datei", path)], buttons: Some(["Nicht anheften", "Anheften"]), wished: true, ..Card::default() }
}
/// A program wants to be pinned. Only the user decides that, and a no counts for good.
pub fn ask(process: &Process) -> Result<bool, Status> {
    let path = path_of(process);
    let [pinned, allowed] = look_up(process);
    if pinned || !allowed {
        return Ok(pinned);
    }
    // Who is not in front has no business asking.
    let front = with(|desktop| {
        let front = desktop.find(desktop.active).is_some_and(|window| window.process() == Some(process.id) || dock::path_of(window).eq_ignore_ascii_case(&path));
        (front && desktop.lock.is_none()).then(|| desktop.start.name_of(&path))
    }).flatten();
    let Some(name) = front else { return Ok(false) };
    let Some(yes) = rights::ask_pin(process, card(name, path.clone()))? else { return Ok(false) };
    let user = with(|desktop| {
        if yes { desktop.pin_bar(&path, true) } else { desktop.change_memory(|memory| memory.refuse(&path)) }
        desktop.start.owner
    }).flatten();
    // Programs look into the folder right after this.
    if let Some(user) = user.filter(|_| yes).and_then(accounts::find) {
        crate::shell::pins::keep(&user, &alloc::sync::Arc::new(user.token()));
    }
    Ok(look_up(process)[0])
}

/// Pins only these in the plain bar. What it returns puts everything back.
#[cfg(feature = "selftest")]
pub fn prepare(paths: &[&str]) -> impl FnOnce() {
    let old = with(|d| core::mem::replace(&mut d.start.memory.bar, paths.iter().map(|path| Pin { path: (*path).into(), docked: false }).collect())).unwrap();
    move || {
        with(|d| (d.start.memory.bar, d.row.pins.names) = (old, Vec::new()));
    }
}
#[cfg(feature = "selftest")]
pub fn prepare_name(path: &str, name: &str) {
    with(|d| d.row.pins.names = alloc::vec![(path.into(), name.into())]);
}

/// Pinning, dragging and leaving in the plain bar and the dock, and what stays behind in the picture
#[cfg(feature = "selftest")]
pub fn test() {
    const ONE: &str = r"C:\Programme\Probe\eins.exe";
    const TWO: &str = r"C:\Programme\Probe\zwei.exe";
    const THREE: &str = r"C:\Programme\Probe\drei.exe";
    let begun = time::now();
    let run = |d: &mut Desktop, name: &str| {
        assert!(d.animate_pins_at(time::now() + MOVE / 5).is_some(), "{name}: nothing moves");
        d.paint();
        assert_eq!(d.stale(&d.all()), None, "{name}: on the way");
        d.animate_pins_at(time::now() + MOVE + SECOND);
        assert!(d.animate_pins_at(time::now()).is_none(), "{name}: does not end");
        d.paint();
        assert_eq!(d.stale(&d.all()), None, "{name}: done");
    };
    let go = |d: &mut Desktop, (x, y): (i32, i32), buttons: u8| d.mouse(mouse::Event { motion: Motion::By(x - d.pointer.0, y - d.pointer.1), buttons, wheel: 0 });
    let order = |d: &Desktop| d.pinned().map(|path| path.rsplit('\\').next().unwrap().trim_end_matches(".exe").into()).collect::<Vec<String>>().join(" ");
    // Middle of an icon on the screen
    let place = |d: &Desktop, path: &str| {
        let (middle, bar) = (d.groups(0).into_iter().find(|span| span.path == path).unwrap().middle() / 256, d.bar_on(0));
        if d.dock.look.is_upright() { ((bar.left + bar.right) / 2, middle) } else { (middle, (bar.top + bar.bottom) / 2) }
    };
    with(|d| {
        let (old, set, pointer, memory) = (d.dock.look, d.row.set, d.pointer, d.start.memory.clone());
        let (screen, factory) = (d.bounds, start::memory::Memory::default().bar);
        for style in [0, BAR_TOP, BAR_LEFT, BAR_RIGHT, BAR_DOCK, BAR_DOCK | BAR_LEFT] {
            let name = format!("{style:#x}");
            d.set_bar(bar::Look(style));
            d.set_dock(dock::Set(DOCK_FIRST & !DOCK_ZOOMS));
            d.forget_launches();
            d.start.memory.bar = factory.clone();
            go(d, (screen.right / 2, screen.bottom / 2), 0);
            d.paint();
            let (count, windows) = (d.pinned().count(), d.slots().1.len());
            assert!(count == if d.has_dock() { 4 } else { 0 }, "{name}: {count}");
            for path in [ONE, TWO, THREE] {
                d.pin_bar(path, true);
                run(d, &name);
            }
            assert!(d.pinned().count() == count + 3 && order(d).ends_with("eins zwei drei") && start::WANTED.wait(0), "{name}: {}", order(d));
            start::WANTED.signal();
            assert!(d.slots().1.len() == windows, "{name}: without a window there is none");
            // A click starts it, but only after letting go.
            let two = place(d, TWO);
            go(d, two, 0);
            assert!(matches!(d.under, Hit::Dock(_)) && d.slot_program(d.under) == Some((TWO.into(), true)), "{name}: {:?}", d.under);
            go(d, two, 1);
            assert!(start::next_chosen().is_none(), "{name}");
            go(d, two, 0);
            assert!(start::next_chosen().as_deref() == Some(TWO) && start::next_chosen().is_none(), "{name}");
            d.forget_launches();
            // The third one moves in front of the first one, and nothing starts.
            let (from, to) = (place(d, THREE), place(d, ONE));
            go(d, from, 1);
            go(d, ((from.0 + to.0) / 2, (from.1 + to.1) / 2), 1);
            assert!(d.moves_pin(), "{name}");
            run(d, &name);
            go(d, to, 1);
            go(d, to, 0);
            run(d, &name);
            assert!(order(d).ends_with("drei eins zwei") && start::next_chosen().is_none() && !d.moves_pin(), "{name}: {}", order(d));
            // Its window stands where it is pinned, and the other one behind.
            let window = d.add(None, 0, "Konsole".into(), Rect::sized(300, 200, 300, 200), VISIBLE | CAPTION).unwrap();
            d.pin_bar("", true);
            if !d.has_dock() {
                let items = d.bar_items();
                assert!(items.iter().position(|one| one.0 == Item::Window(window)).is_some_and(|at| at >= 3 && items[..3].iter().all(|one| matches!(one.0, Item::Pinned(_)))), "{name}: {items:?}");
                // Unpinned while it is open it stays.
                let before = d.slots().1.len();
                d.pin_bar("", false);
                assert!(d.slots().1.len() == before && !d.is_pinned(""), "{name}");
            }
            d.settle_pins();
            d.remove(window);
            d.paint();
            // A right click unpins it, and the notice brings it back to the same place.
            go(d, place(d, ONE), 0);
            go(d, d.pointer, 2);
            go(d, d.pointer, 0);
            assert!(d.popup.is_some(), "{name}: no menu");
            d.paint();
            assert_eq!(d.stale(&screen), None, "{name}: menu");
            let row = d.popup_place(popup::Spot::Row(1));
            go(d, row, 0);
            go(d, row, 1);
            go(d, row, 0);
            assert!(!d.is_pinned(ONE), "{name}");
            run(d, &name);
            d.answer_unpinned(Part::Yes);
            d.settle_pins();
            assert!(order(d).contains("drei eins zwei"), "{name}: {}", order(d));
            // What is gone does not show, but it is not forgotten.
            d.row.pins.gone = alloc::vec![ONE.into()];
            assert!(order(d).contains("drei zwei") && d.start.memory.bar.iter().any(|pin| pin.path == ONE), "{name}");
            d.row.pins.gone.clear();
            d.clear_pills();
        }
        // Without motion it is there at once.
        d.set_bar(bar::Look(BAR_CALM));
        d.pin_bar(ONE, false);
        assert!(d.animate_pins().is_none() && !d.is_pinned(ONE));
        d.clear_pills();
        d.set_bar(old);
        d.set_dock(set);
        (d.start.memory, d.pointer) = (memory, pointer);
        d.damage(d.all());
        d.look();
    }).unwrap();
    crate::println!("Test Anheften: OK ({} ms)", (time::now() - begun) / MILLISECOND);
}
