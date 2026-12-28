// SPDX-License-Identifier: GPL-2.0-or-later
//! Meldungen, wenn sich in einem Ordner etwas ändert.
//!
//! Gemeldet wird nur, was der Beobachter auch durch Auflisten sähe: Liegt etwas in einem Unterordner, den er nicht
//! lesen darf, erfährt er davon nichts.
use super::{file::File, tree::Node};
use crate::{scheduler::{Event, Mutex}, security::Token};
use alloc::{collections::VecDeque, sync::Arc, vec::Vec};
use nt::{access::*, Status, *};

/// So viel wartet höchstens auf Abholung. Kommt mehr, muss das Programm den Ordner neu auflisten, das sagen wir ihm.
const MAX_CHANGES: usize = 256;
const MAX_UNITS: usize = 8192;
/// So viele Beobachter gibt es höchstens je Programm und zusammen, denn jede Änderung geht alle durch.
const MAX_OWN: usize = 128;
const MAX_ALL: usize = 2048;

pub struct Watch {
    node: Arc<Node>,
    process: u32,
    who: Arc<Token>,
    /// Welche Arten von Änderungen, `FILE_NOTIFY_CHANGE_*`
    filter: u32,
    /// `WATCH_TREE`, `WATCH_NAMES`
    flags: u32,
    /// Gesetzt, solange es etwas abzuholen gibt
    pub event: Event,
    state: Mutex<State>,
}
#[derive(Default)]
struct State {
    changes: VecDeque<(u32, Vec<u16>)>,
    units: usize,
    /// Es waren zu viele.
    lost: bool,
    /// Den Ordner gibt es nicht mehr.
    gone: bool,
    /// Ohne Namen: schon gemeldet, und ob seitdem noch etwas kam
    told: bool,
    again: bool,
}

impl Watch {
    fn add(&self, action: u32, name: Vec<u16>) {
        let mut state = self.state.lock();
        if self.flags & WATCH_NAMES == 0 {
            state.again = state.told;
            state.told = true;
        } else if state.lost || state.changes.back().is_some_and(|last| last.0 == action && last.1 == name) {
            return; // steht schon da
        } else if state.changes.len() >= MAX_CHANGES || state.units + name.len() > MAX_UNITS {
            state.changes = VecDeque::new();
            (state.units, state.lost) = (0, true);
        } else {
            state.units += name.len();
            state.changes.push_back((action, name));
        }
        self.event.signal();
    }
    fn end(&self) {
        self.state.lock().gone = true;
        self.event.signal();
    }

    /// Mit Namen: so viele Änderungen als FILE_NOTIFY_INFORMATION, wie in `length` Bytes passen, `PENDING`, wenn es
    /// keine gibt. Ohne Namen beginnt das Warten von vorn.
    pub fn take(&self, length: usize) -> Result<(Status, Vec<u8>), Status> {
        let mut state = self.state.lock();
        let state = &mut *state;
        if self.flags & WATCH_NAMES == 0 {
            if state.gone {
                return Err(Status::DELETE_PENDING);
            }
            state.told = core::mem::take(&mut state.again);
            if !state.told {
                self.event.reset();
            }
            return Ok((Status::SUCCESS, Vec::new()));
        }
        let (mut bytes, mut last) = (Vec::new(), None);
        while let Some((action, name)) = state.changes.front() {
            let at = bytes.len().next_multiple_of(4);
            let end = at + 12 + 2 * name.len();
            if end > length {
                state.lost = last.is_none();
                break;
            }
            bytes.resize(at, 0);
            if let Some(last) = last {
                bytes[last..last + 4].copy_from_slice(&((at - last) as u32).to_le_bytes());
            }
            last = Some(at);
            for word in [0, *action, 2 * name.len() as u32] {
                bytes.extend(word.to_le_bytes());
            }
            bytes.extend(name.iter().flat_map(|unit| unit.to_le_bytes()));
            state.units -= name.len();
            state.changes.pop_front();
        }
        let lost = core::mem::take(&mut state.lost);
        if lost {
            state.changes = VecDeque::new();
            state.units = 0;
        }
        if state.changes.is_empty() && !state.gone {
            self.event.reset();
        }
        match () {
            _ if lost => Ok((Status::NOTIFY_ENUM_DIR, Vec::new())),
            _ if last.is_some() => Ok((Status::SUCCESS, bytes)),
            _ if state.gone => Err(Status::DELETE_PENDING),
            _ => Ok((Status::PENDING, Vec::new())),
        }
    }
}

impl super::Tree {
    /// `name` in `parent` hat sich geändert, `kind` sagt, wie.
    pub(super) fn notify(&mut self, parent: &Arc<Node>, name: &[u16], action: u32, kind: u32) {
        if self.watches.is_empty() {
            return;
        }
        self.watches.retain(|watch| {
            let Some(watch) = watch.upgrade() else { return false };
            if watch.filter & kind == 0 {
                return true;
            }
            let (mut path, mut at) = (Vec::from([name.to_vec()]), parent.clone());
            while !Arc::ptr_eq(&at, &watch.node) {
                if watch.flags & WATCH_TREE == 0 {
                    return true;
                }
                let Some(above) = at.parent() else { return true };
                path.push(at.name());
                at = above;
            }
            if path.len() == 1 || parent.allowed(&watch.who) & FILE_READ_DATA != 0 {
                path.reverse();
                watch.add(action, path.join(&u16::from(b'\\')));
            }
            true
        });
    }
    /// Wie `notify` für etwas, das schon da ist und seinen Namen behält.
    pub(super) fn notify_node(&mut self, node: &Arc<Node>, action: u32, kind: u32) {
        if let Some(parent) = node.parent().filter(|_| !self.watches.is_empty() && !node.private) {
            self.notify(&parent, &node.name(), action, kind);
        }
    }
    /// Anlegen, Löschen, Umbenennen von Dateien und von Ordnern lässt sich getrennt beobachten.
    pub(super) fn notify_removed(&mut self, node: &Arc<Node>) {
        self.notify_node(node, FILE_ACTION_REMOVED, name_kind(node));
        for watch in self.watches.iter().filter_map(|watch| watch.upgrade()) {
            if Arc::ptr_eq(&watch.node, node) {
                watch.end();
            }
        }
    }
}
pub(super) fn name_kind(node: &Node) -> u32 {
    if node.directory { FILE_NOTIFY_CHANGE_DIR_NAME } else { FILE_NOTIFY_CHANGE_FILE_NAME }
}

impl File {
    /// Beobachtet diesen Ordner. Wer das darf, hat der Aufrufer geprüft.
    pub fn watch(&self, process: u32, who: Arc<Token>, filter: u32, flags: u32) -> Result<Arc<Watch>, Status> {
        if !self.node.directory || filter == 0 || filter & !FILE_NOTIFY_VALID_MASK != 0
            || flags & !(WATCH_TREE | WATCH_NAMES) != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut tree = self.volume.tree.lock();
        if self.node.pending_delete() {
            return Err(Status::DELETE_PENDING);
        }
        tree.watches.retain(|watch| watch.strong_count() > 0);
        let own = tree.watches.iter().filter_map(|watch| watch.upgrade()).filter(|watch| watch.process == process).count();
        if own >= MAX_OWN || tree.watches.len() >= MAX_ALL {
            return Err(Status::INSUFFICIENT_RESOURCES);
        }
        let watch = Arc::new(Watch { node: self.node.clone(), process, who, filter, flags, event: Event::new(true),
            state: Mutex::new(State::default()) });
        tree.watches.push(Arc::downgrade(&watch));
        Ok(watch)
    }
    /// Der Inhalt hat sich geändert.
    pub(super) fn notify_content(&self) {
        self.volume.tree.lock().notify_node(&self.node, FILE_ACTION_MODIFIED,
            FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE);
    }
}
