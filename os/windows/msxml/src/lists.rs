// SPDX-License-Identifier: GPL-2.0-or-later
//! Listen von Knoten (`IXMLDOMNodeList`, `IXMLDOMSelection`) und die Attribute eines Elements (`IXMLDOMNamedNodeMap`)
use crate::{faces::*, methods, node, values::*};
use alloc::{boxed::Box, string::String, vec::Vec};
use client::Mutex;
use com::{drop_count, guid, refuse, Guid, Table, FAILED, NO, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};
use dom::{path::Query, Id, Kind};

const SELECTION: Guid = guid(0xaa63_4fc7, 0x5888, 0x44a7, [0xa2, 0x57, 0x3a, 0x47, 0x15, 0x0d, 0x3a, 0x0e]);

pub enum What {
    Children,
    Tags(String),
    Query(Query),
    Attributes,
}
/// Was zuletzt gefunden wurde, und in welchem Baum mit welchem Stand. Der Baum gehört so lange mit uns.
struct Found {
    version: (u32, u32),
    nodes: Vec<Id>,
}
#[repr(C)]
pub struct List {
    table: *const (),
    count: AtomicU32,
    /// Darin wird gesucht.
    face: *mut Face,
    what: What,
    /// Suchergebnisse von MSXML 6 bleiben, wie sie waren.
    fixed: bool,
    cursor: AtomicUsize,
    /// Erst nach `WORLD` sperren.
    found: Mutex<Option<Found>>,
}
unsafe fn create(table: *const (), face: *mut Face, what: What, result: *mut usize) -> Result<u32, u32> {
    let result = need(result)?;
    hold(face);
    let fixed = {
        let mut world = WORLD.lock();
        let owner = world.place(face).owner;
        world.owner(owner).new && matches!(what, What::Tags(_) | What::Query(_))
    };
    let list = Box::into_raw(Box::new(List { table, count: AtomicU32::new(1), face, what, fixed, cursor: AtomicUsize::new(0), found: Mutex::new(None) }));
    if fixed {
        with(list, |_, _| ());
    }
    result.write(list as usize);
    Ok(OK)
}
pub unsafe fn give(face: *mut Face, what: What, result: *mut usize) -> Result<u32, u32> {
    create((&raw const LIST).cast(), face, what, result)
}
pub unsafe fn give_map(face: *mut Face, result: *mut usize) -> Result<u32, u32> {
    create((&raw const MAP).cast(), face, What::Attributes, result)
}
/// Liest eine Abfrage so, wie das Dokument es eingestellt hat.
pub unsafe fn query(face: *mut Face, text: &str) -> Result<Query, u32> {
    let (language, spaces) = {
        let mut world = WORLD.lock();
        let owner = world.place(face).owner;
        let owner = world.owner(owner);
        (owner.language, owner.spaces.clone())
    };
    Query::new(text, language, &spaces).map_err(|_| FAILED)
}
/// Bringt das Ergebnis auf den neuesten Stand und gibt es weiter.
unsafe fn with<R>(this: *mut List, work: impl FnOnce(&mut World, &Found) -> R) -> R {
    let list = &*this;
    let mut world = WORLD.lock();
    let mut found = list.found.lock();
    let place = world.place(list.face);
    if !found.as_ref().is_some_and(|found| list.fixed || found.version == world.version(place)) {
        if matches!(list.what, What::Children) && world.dom(place).kind(place.id) == Kind::Attribute && world.dom(place).children(place.id).is_empty() {
            world.change(place).unfold(place.id);
        }
        // MSXML 6 findet Namen ohne Vorsilbe nur außerhalb von Namensräumen.
        let new = world.owner(place.owner).new;
        let dom = world.dom(place);
        let nodes = match &list.what {
            What::Children => dom.children(place.id).to_vec(),
            What::Attributes => dom.attributes(place.id).to_vec(),
            What::Tags(name) => dom.below(place.id).filter(|&id| dom.kind(id) == Kind::Element && (name == "*" || dom.name(id) == name && (!new || name.contains(':') || dom.space(id).is_empty()))).collect(),
            What::Query(query) => query.nodes(dom, place.id),
        };
        let version = world.version(place);
        world.use_tree(place.tree);
        if let Some(old) = found.replace(Found { version, nodes }) {
            world.leave_tree(old.version.0);
        }
    }
    work(&mut world, found.as_ref().expect("gerade gesetzt"))
}
unsafe fn give_at(this: *mut List, at: usize, result: *mut usize) -> Result<u32, u32> {
    with(this, |world, found| {
        let owner = world.place((*this).face).owner;
        let place = found.nodes.get(at).and_then(|&id| {
            if let Some(face) = world.known(found.version.0, id) {
                return Some(world.place(face));
            }
            // Umgezogene Knoten gehören inzwischen zu einem anderen Dokument.
            let (tree, id) = world.follow(found.version.0, id)?;
            let owner = if tree == found.version.0 { owner } else { world.owner_of(tree)? };
            Some(Place { owner, tree, id })
        });
        give_face(world, place, result)
    })
}

unsafe extern "system" fn list_find(this: *mut List, kind: *const Guid, result: *mut usize) -> u32 {
    if kind.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    let list = &*this;
    let own = if matches!(list.what, What::Attributes) { interface(0x83) } else { interface(0x82) };
    let known = [UNKNOWN, DISPATCH, own].contains(&*kind) || matches!(list.what, What::Query(_)) && *kind == SELECTION;
    result.write(if known { this as usize } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    list_hold(this);
    OK
}
unsafe extern "system" fn list_hold(this: *mut List) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn list_release(this: *mut List) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        let list = Box::from_raw(this);
        if let Some(found) = list.found.lock().take() {
            WORLD.lock().leave_tree(found.version.0);
        }
        release(list.face);
    }
    left
}
methods! {
    fn item(this: List, at: i32, result: *mut usize) {
        give_at(this, usize::try_from(at).unwrap_or(usize::MAX), result)
    }
    fn length(this: List, result: *mut i32) {
        tell(with(this, |_, found| found.nodes.len()) as i32, result)
    }
    fn next(this: List, result: *mut usize) {
        let list = &*this;
        let answer = give_at(this, list.cursor.load(SeqCst), result)?;
        if answer == OK {
            list.cursor.fetch_add(1, SeqCst);
        }
        Ok(answer)
    }
    fn peek(this: List, result: *mut usize) {
        give_at(this, (*this).cursor.load(SeqCst), result)
    }
    fn reset(this: List) {
        (*this).cursor.store(0, SeqCst);
        Ok(OK)
    }
    fn context(this: List, result: *mut usize) {
        tell((*this).face as usize, result)?;
        hold((*this).face);
        Ok(OK)
    }
    /// Nimmt alle gefundenen Knoten aus dem Dokument. Danach ist die Liste leer.
    fn remove_all(this: List) {
        with(this, |world, found| for &id in &found.nodes {
            if let Some((tree, id)) = world.follow(found.version.0, id) {
                world.change(Place { owner: 0, tree, id }).detach(id);
            }
        });
        if let Some(found) = (*this).found.lock().as_mut() {
            found.nodes.clear();
        }
        Ok(OK)
    }

    // ---- Attribute
    fn named(this: List, name: *const u16, result: *mut usize) {
        Ok(node::get_attribute_node((*this).face, name, result))
    }
    fn set_named(this: List, attribute: usize, result: *mut usize) {
        node::set_attribute_node((*this).face, attribute, core::ptr::null_mut::<usize>()).ok()?;
        if !result.is_null() {
            result.write(attribute);
            hold(ours(attribute)?);
        }
        Ok(OK)
    }
    fn remove_named(this: List, name: *const u16, result: *mut usize) {
        let name = text(name);
        remove(this, result, |dom, id| dom.find_attribute(id, &name))
    }
    fn qualified(this: List, name: *const u16, space: *const u16, result: *mut usize) {
        let (name, space) = (text(name), text(space));
        let mut world = WORLD.lock();
        let place = world.place((*this).face);
        // `xmlns` selbst ist so nicht zu finden, Vorsilben nur in MSXML 6.
        let hidden = space == dom::XMLNS && (name == "xmlns" || !world.owner(place.owner).new);
        let found = world.dom(place).find_qualified(place.id, &name, &space).filter(|_| !hidden).map(|id| Place { id, ..place });
        give_face(&mut world, found, result)
    }
    fn remove_qualified(this: List, name: *const u16, space: *const u16, result: *mut usize) {
        let (name, space) = (text(name), text(space));
        remove(this, result, |dom, id| dom.find_qualified(id, &name, &space))
    }
}
trait Checked {
    fn ok(self) -> Result<u32, u32>;
}
impl Checked for u32 {
    fn ok(self) -> Result<u32, u32> {
        if (self as i32) < 0 { Err(self) } else { Ok(self) }
    }
}
unsafe fn remove(this: *mut List, result: *mut usize, which: impl FnOnce(&dom::Dom, Id) -> Option<Id>) -> Result<u32, u32> {
    let mut world = WORLD.lock();
    let place = world.place((*this).face);
    let Some(id) = which(world.dom(place), place.id) else {
        if !result.is_null() {
            result.write(0);
        }
        return Ok(NO);
    };
    world.change(place).detach(id);
    if result.is_null() { Ok(OK) } else { give_face(&mut world, Some(Place { id, ..place }), result) }
}

static LIST: Table<23> = Table([list_find as *const (), list_hold as *const (), list_release as *const (), no_types as *const (), refuse::<4> as *const (), refuse::<6> as *const (), refuse::<9> as *const (),
    item as *const (), length as *const (), next as *const (), reset as *const (), refuse::<2> as *const (),
    // Ab hier nur bei Suchergebnissen
    refuse::<2> as *const (), refuse::<2> as *const (), context as *const (), refuse::<2> as *const (), peek as *const (), refuse::<3> as *const (), refuse::<2> as *const (), remove_all as *const (),
    refuse::<2> as *const (), refuse::<3> as *const (), node::TRANSFORM_TO]);
static MAP: Table<17> = Table([list_find as *const (), list_hold as *const (), list_release as *const (), no_types as *const (), refuse::<4> as *const (), refuse::<6> as *const (), refuse::<9> as *const (),
    named as *const (), set_named as *const (), remove_named as *const (), item as *const (), length as *const (), qualified as *const (), remove_qualified as *const (), next as *const (),
    reset as *const (), refuse::<2> as *const ()]);
