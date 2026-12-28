// SPDX-License-Identifier: GPL-2.0-or-later
//! Alle Dokumente des Programms und die COM-Objekte, die auf ihre Knoten zeigen. Zu einem Knoten gibt es immer höchstens eines,
//! deshalb lassen sich zwei Zeiger einfach vergleichen.
//!
//! Alles steht unter einer Sperre. Solange sie gehalten wird, ruft hier niemand fremden Code auf.
use crate::{document, node};
use alloc::{boxed::Box, collections::BTreeMap, string::String, vec::Vec};
use client::Mutex;
use com::{guid, Guid, INVALID, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use core::{
    cell::Cell,
    ptr::addr_eq,
    sync::atomic::{AtomicU32, Ordering::SeqCst},
};
use dom::{path::Language, Dom, Id, Kind, Style, DOCUMENT};

pub const DISPATCH: Guid = guid(0x2_0400, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
/// Fast alle Kennungen unterscheiden sich nur in diesem Byte.
pub const fn interface(number: u32) -> Guid {
    guid(0x2933_bf00 | number, 0x7b36, 0x11d2, [0xb2, 0x0e, 0, 0xc0, 0x4f, 0x98, 0x3e, 0x60])
}
const NODE: Guid = interface(0x80);
const CHARACTERS: Guid = interface(0x84);
const FRAGMENT: Guid = guid(0x3efa_a413, 0x272f, 0x11d2, [0x83, 0x6f, 0, 0, 0xf8, 0x7a, 0x77, 0x82]);

pub static WORLD: Mutex<World> = Mutex::new(World { trees: BTreeMap::new(), owners: BTreeMap::new(), last: 0 });

#[derive(Default)]
pub struct World {
    trees: BTreeMap<u32, Tree>,
    owners: BTreeMap<u32, Owner>,
    last: u32,
}
/// Ein Baum lebt, solange er der Inhalt eines Dokuments ist oder jemand auf einen Knoten darin zeigt.
struct Tree {
    dom: Dom,
    users: usize,
    /// Zählt bei jeder Änderung hoch.
    version: u32,
    faces: BTreeMap<Id, usize>,
    /// Wohin Knoten in andere Dokumente gewandert sind
    moved: BTreeMap<Id, (u32, Id)>,
}
/// Was zu einem Dokument gehört, unabhängig vom Inhalt
pub struct Owner {
    pub new: bool,
    tree: u32,
    users: usize,
    face: usize,
    pub asynchronous: bool,
    pub validate: bool,
    pub resolve: bool,
    pub keep: bool,
    pub language: Language,
    pub spaces: Vec<(String, String)>,
    pub spaces_text: String,
    pub properties: Vec<(&'static str, document::Setting)>,
    pub fault: document::Fault,
    pub address: String,
}
/// Wo ein Knoten liegt
#[derive(Clone, Copy, PartialEq)]
pub struct Place {
    pub owner: u32,
    pub tree: u32,
    pub id: Id,
}
#[repr(C)]
pub struct Face {
    table: *const (),
    count: AtomicU32,
    /// Nur unter der Sperre. Beim Dokument selbst gilt der Baum aus `Owner`.
    place: Cell<Place>,
}

impl World {
    fn next(&mut self) -> u32 {
        // Nach vier Milliarden Dokumenten von vorn, noch belegte überspringen
        loop {
            self.last = self.last.wrapping_add(1).max(1);
            if !self.trees.contains_key(&self.last) && !self.owners.contains_key(&self.last) {
                return self.last;
            }
        }
    }
    fn add_tree(&mut self, dom: Dom) -> u32 {
        let key = self.next();
        self.trees.insert(key, Tree { dom, users: 1, version: 0, faces: BTreeMap::new(), moved: BTreeMap::new() });
        key
    }
    fn tree(&self, key: u32) -> &Tree {
        &self.trees[&key]
    }
    fn tree_mut(&mut self, key: u32) -> &mut Tree {
        self.trees.get_mut(&key).expect("Baum fehlt")
    }
    pub fn use_tree(&mut self, key: u32) {
        self.tree_mut(key).users += 1;
    }
    pub fn leave_tree(&mut self, key: u32) {
        let tree = self.tree_mut(key);
        tree.users -= 1;
        if tree.users == 0 {
            self.trees.remove(&key);
        }
    }
    fn leave_owner(&mut self, key: u32) {
        let owner = self.owner(key);
        owner.users -= 1;
        if owner.users == 0 {
            let tree = owner.tree;
            self.owners.remove(&key);
            self.leave_tree(tree);
        }
    }
    pub fn owner(&mut self, key: u32) -> &mut Owner {
        self.owners.get_mut(&key).expect("Dokument fehlt")
    }
    pub fn dom(&self, place: Place) -> &Dom {
        &self.tree(place.tree).dom
    }
    /// Zum Ändern
    pub fn change(&mut self, place: Place) -> &mut Dom {
        let tree = self.tree_mut(place.tree);
        tree.version = tree.version.wrapping_add(1);
        &mut tree.dom
    }
    pub fn version(&self, place: Place) -> (u32, u32) {
        (place.tree, self.tree(place.tree).version)
    }
    pub fn style(&mut self, place: Place) -> Style {
        let owner = self.owner(place.owner);
        Style { new: owner.new, keep: owner.keep, file: false, knows: |_| true }
    }
    /// Neues leeres Dokument samt Objekt
    pub fn document(&mut self, new: bool) -> *mut Face {
        let tree = self.add_tree(Dom::new());
        let key = self.next();
        let (language, properties) = document::defaults(new);
        self.owners.insert(key, Owner { new, tree, users: 0, face: 0, asynchronous: true, validate: true, resolve: !new, keep: false, language, spaces: Vec::new(), spaces_text: String::new(),
            properties, fault: document::Fault::default(), address: String::new() });
        self.face(Place { owner: key, tree, id: DOCUMENT })
    }
    /// Kopie des Dokuments mit denselben Einstellungen und einem anderen Inhalt
    pub fn document_like(&mut self, from: u32, dom: Dom) -> *mut Face {
        let like = self.owner(from);
        let (new, keep, language) = (like.new, like.keep, like.language);
        let (spaces, spaces_text, properties) = (like.spaces.clone(), like.spaces_text.clone(), like.properties.clone());
        let (asynchronous, validate, resolve) = (like.asynchronous, like.validate, like.resolve);
        let face = self.document(new);
        let place = self.place(face);
        *self.change(place) = dom;
        let owner = self.owner(place.owner);
        *owner = Owner { keep, language, spaces, spaces_text, properties, asynchronous, validate, resolve, fault: document::Fault::default(), address: String::new(), ..*owner };
        face
    }
    /// Neuer Inhalt. Wer noch auf alte Knoten zeigt, behält den alten Baum.
    pub fn replace(&mut self, owner: u32, dom: Dom) {
        let new = self.add_tree(dom);
        let old = core::mem::replace(&mut self.owner(owner).tree, new);
        self.leave_tree(old);
    }
    pub fn current(&mut self, owner: u32) -> Place {
        Place { owner, tree: self.owner(owner).tree, id: DOCUMENT }
    }
    pub fn place(&mut self, face: *const Face) -> Place {
        // Sicher: Wer ein Objekt hereinreicht, hält es auch.
        let place = unsafe { (*face).place.get() };
        if place.id == DOCUMENT { self.current(place.owner) } else { place }
    }
    /// Objekt für einen Knoten, gehört danach dem Aufrufer.
    pub fn face(&mut self, place: Place) -> *mut Face {
        let known = if place.id == DOCUMENT { self.owner(place.owner).face } else { self.tree(place.tree).faces.get(&place.id).copied().unwrap_or(0) };
        if known != 0 {
            let face = known as *mut Face;
            unsafe { (*face).count.fetch_add(1, SeqCst) };
            return face;
        }
        let table = table(self.dom(place).kind(place.id));
        let face = Box::into_raw(Box::new(Face { table, count: AtomicU32::new(1), place: Cell::new(place) }));
        self.owner(place.owner).users += 1;
        if place.id == DOCUMENT {
            self.owner(place.owner).face = face as usize;
        } else {
            self.use_tree(place.tree);
            self.tree_mut(place.tree).faces.insert(place.id, face as usize);
        }
        face
    }
    /// Wohin ein gemerkter Knoten inzwischen gehört. Der Baum muss noch leben. `None`: Es gibt ihn nicht mehr.
    pub fn follow(&self, mut tree: u32, mut id: Id) -> Option<(u32, Id)> {
        while let Some(&(next, new)) = self.trees.get(&tree)?.moved.get(&id) {
            (tree, id) = (next, new);
        }
        self.trees.contains_key(&tree).then_some((tree, id))
    }
    /// Das Objekt eines Knotens, wenn es eins gibt. Die Bindung gehört nicht dem Aufrufer.
    pub fn known(&self, tree: u32, id: Id) -> Option<*mut Face> {
        self.trees.get(&tree)?.faces.get(&id).map(|&face| face as *mut Face)
    }
    /// Zu welchem Dokument ein Baum gehört
    pub fn owner_of(&self, tree: u32) -> Option<u32> {
        let holder = self.trees.get(&tree)?.faces.values().next().map(|&face| unsafe { (*(face as *const Face)).place.get().owner });
        holder.or_else(|| self.owners.iter().find(|(_, owner)| owner.tree == tree).map(|(&key, _)| key))
    }
    /// Holt einen Knoten samt allem darunter in den Baum von `to`. Objekte, die darauf zeigen, zeigen danach auf die neue Stelle.
    pub fn adopt(&mut self, from: Place, to: Place) -> Place {
        if from.tree == to.tree {
            return from;
        }
        let Some(mut old) = self.trees.remove(&from.tree) else { return from };
        let new = self.tree_mut(to.tree);
        let pairs = new.dom.copy_from(&old.dom, from.id, true);
        new.version = new.version.wrapping_add(1);
        let mut left = 0;
        for &(before, after) in &pairs {
            old.moved.insert(before, (to.tree, after));
            if let Some(face) = old.faces.remove(&before) {
                new.faces.insert(after, face);
                new.users += 1;
                left += 1;
                unsafe { (*(face as *const Face)).place.set(Place { id: after, ..to }) };
            }
        }
        old.dom.detach(from.id);
        old.version = old.version.wrapping_add(1);
        old.users -= left;
        if old.users > 0 {
            self.trees.insert(from.tree, old);
        }
        self.owner(to.owner).users += left;
        self.owner(from.owner).users -= left;
        // Ohne Objekte bleibt niemand übrig, der das Dokument freigeben könnte.
        self.owner(from.owner).users += 1;
        self.leave_owner(from.owner);
        Place { id: pairs[0].1, ..to }
    }
}

fn table(kind: Kind) -> *const () {
    match kind {
        Kind::Document => (&raw const document::TABLE).cast(),
        Kind::Element => (&raw const node::ELEMENT).cast(),
        Kind::Attribute => (&raw const node::ATTRIBUTE).cast(),
        Kind::Text | Kind::Data => (&raw const node::TEXT).cast(),
        Kind::Comment => (&raw const node::COMMENT).cast(),
        Kind::Instruction => (&raw const node::INSTRUCTION).cast(),
        Kind::Fragment | Kind::Reference => (&raw const node::PLAIN).cast(),
    }
}
fn interfaces(kind: Kind) -> &'static [Guid] {
    match kind {
        Kind::Document => const { &[interface(0x81), interface(0x95), interface(0x96)] },
        Kind::Element => const { &[interface(0x86)] },
        Kind::Attribute => const { &[interface(0x85)] },
        Kind::Text => const { &[CHARACTERS, interface(0x87)] },
        Kind::Data => const { &[CHARACTERS, interface(0x87), interface(0x8a)] },
        Kind::Comment => const { &[CHARACTERS, interface(0x88)] },
        Kind::Instruction => const { &[interface(0x89)] },
        Kind::Fragment => const { &[FRAGMENT] },
        Kind::Reference => const { &[interface(0x8e)] },
    }
}
/// Einer unserer Knoten, an der Tabelle erkannt
pub unsafe fn ours(object: usize) -> Result<*mut Face, u32> {
    if object == 0 {
        return Err(INVALID);
    }
    let found = (object as *const *const ()).read();
    let all = [Kind::Document, Kind::Element, Kind::Attribute, Kind::Text, Kind::Comment, Kind::Instruction, Kind::Fragment];
    if all.into_iter().any(|kind| addr_eq(table(kind), found)) { Ok(object as *mut Face) } else { Err(INVALID) }
}

pub unsafe extern "system" fn find(this: *mut Face, kind: *const Guid, result: *mut usize) -> u32 {
    if kind.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    let mut known = [UNKNOWN, DISPATCH, NODE].contains(&*kind);
    if !known {
        let mut world = WORLD.lock();
        let place = world.place(this);
        known = interfaces(world.dom(place).kind(place.id)).contains(&*kind);
        // `IXMLDOMDocument3` kam erst mit MSXML 4.
        known &= *kind != interface(0x96) || world.owner(place.owner).new;
    }
    result.write(if known { this as usize } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    hold(this);
    OK
}
pub unsafe extern "system" fn hold(this: *mut Face) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
pub unsafe extern "system" fn release(this: *mut Face) -> u32 {
    // Die letzte Bindung geht nur unter der Sperre, sonst fände gerade jemand das Objekt eines Knotens und bekäme ein freigegebenes.
    if let Ok(old) = (*this).count.try_update(SeqCst, SeqCst, |count| (count > 1).then(|| count - 1)) {
        return old - 1;
    }
    let mut world = WORLD.lock();
    let left = (*this).count.fetch_sub(1, SeqCst) - 1;
    if left == 0 {
        let place = (*this).place.get();
        if place.id == DOCUMENT {
            world.owner(place.owner).face = 0;
        } else {
            world.tree_mut(place.tree).faces.remove(&place.id);
            world.leave_tree(place.tree);
        }
        world.leave_owner(place.owner);
        drop(Box::from_raw(this));
    }
    left
}
/// `GetTypeInfoCount`: Eine Beschreibung der Schnittstellen gibt es nicht.
pub unsafe extern "system" fn no_types(_this: usize, count: *mut u32) -> u32 {
    if count.is_null() {
        return NULL_POINTER;
    }
    count.write(0);
    OK
}
/// Schreibt das Objekt zu einem Knoten in `result`, sonst null und `S_FALSE`.
pub unsafe fn give_face(world: &mut World, place: Option<Place>, result: *mut usize) -> Result<u32, u32> {
    if result.is_null() {
        return Err(INVALID);
    }
    result.write(place.map_or(0, |place| world.face(place) as usize));
    Ok(if place.is_some() { OK } else { com::NO })
}
