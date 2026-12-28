// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein XML-Dokument so, wie MSXML es sieht: Auch Attribute sind Knoten, jeder kennt seinen Namensraum, und weggelassener Leerraum
//! hinterlässt eine Spur. `path` sucht darin mit XPath oder mit den älteren Mustern von MSXML 3.
//!
//! Nichts hier ruft sich je nach Tiefe des Dokuments selbst auf.
#![cfg_attr(not(test), no_std)]
extern crate alloc;
use alloc::{collections::BTreeMap, string::String, vec, vec::Vec};
use core::cell::Cell;
use xml::{split, Attribute, Build, Error, Options};

pub mod base64;
pub mod path;
mod write;
pub use write::Style;

/// Nummer eines Knotens. 0 ist das Dokument selbst.
pub type Id = u32;
pub const DOCUMENT: Id = 0;
pub const XML: &str = "http://www.w3.org/XML/1998/namespace";
pub const XMLNS: &str = "http://www.w3.org/2000/xmlns/";

/// Die Zahlen sind die von `DOMNodeType`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Kind {
    Element = 1,
    Attribute = 2,
    Text = 3,
    Data = 4,
    Reference = 5,
    Instruction = 7,
    Comment = 8,
    Document = 9,
    Fragment = 11,
}
#[derive(Clone, Debug)]
struct Node {
    kind: Kind,
    name: String,
    value: String,
    /// Nummer in `spaces`
    space: u32,
    parent: Option<Id>,
    /// Platz bei den Geschwistern. Nur ein Hinweis, siehe `position`.
    place: Cell<u32>,
    children: Vec<Id>,
    attributes: Vec<Id>,
    /// Hier stand Leerraum: gleich nach dem Anfang, oder nach dem Knoten
    start: bool,
    after: bool,
    /// `<a></a>` statt `<a/>`. Bei einem Attribut: Sein Wert wurde gesetzt, ist also auch leer ein Kind.
    own_end: bool,
}
#[derive(Clone, Debug)]
pub struct Dom {
    nodes: Vec<Node>,
    spaces: Vec<String>,
    known: BTreeMap<String, u32>,
}
/// Warum sich ein Knoten nicht einhängen lässt
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Refusal {
    /// Diese Art gehört dort nicht hin.
    Kind,
    Circle,
    SecondRoot,
    /// Der Knoten, vor den es soll, ist kein Kind davon.
    NotChild,
}
impl Default for Dom {
    fn default() -> Self {
        Self::new()
    }
}
impl Dom {
    pub fn new() -> Self {
        let mut dom = Dom { nodes: Vec::new(), spaces: vec![String::new()], known: BTreeMap::from([(String::new(), 0)]) };
        dom.create(Kind::Document, "", "", "");
        dom
    }
    pub fn read(text: &str, options: &Options) -> Result<Self, Error> {
        let mut growing = Growing { dom: Self::new(), open: vec![DOCUMENT], last: None };
        xml::read(text, options, &mut growing)?;
        Ok(growing.dom)
    }
    /// Legt einen Knoten an, der noch nirgends hängt.
    pub fn create(&mut self, kind: Kind, name: &str, space: &str, value: &str) -> Id {
        let space = self.space_number(space);
        self.nodes.push(Node { kind, name: name.into(), value: value.into(), space, parent: None, place: Cell::new(0), children: Vec::new(), attributes: Vec::new(), start: false, after: false,
            own_end: false });
        let id = self.nodes.len() as Id - 1;
        if kind == Kind::Instruction && name == "xml" {
            self.declare(id, value);
        }
        id
    }
    fn space_number(&mut self, space: &str) -> u32 {
        if let Some(&number) = self.known.get(space) {
            return number;
        }
        let number = self.spaces.len() as u32;
        self.spaces.push(space.into());
        self.known.insert(space.into(), number);
        number
    }
    /// Die Angaben der ersten Zeile sind Attribute.
    fn declare(&mut self, id: Id, content: &str) {
        self.nodes[id as usize].value.clear();
        for old in core::mem::take(&mut self.nodes[id as usize].attributes) {
            self.nodes[old as usize].parent = None;
        }
        let mut rest = content;
        while let Some((name, after)) = rest.split_once('=') {
            let after = after.trim_start();
            let Some(quote) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else { break };
            let Some((value, after)) = after[1..].split_once(quote) else { break };
            self.set_attribute(id, name.trim(), "", value);
            rest = after;
        }
    }
    fn node(&self, id: Id) -> &Node {
        &self.nodes[id as usize]
    }
    fn node_mut(&mut self, id: Id) -> &mut Node {
        &mut self.nodes[id as usize]
    }
    pub fn kind(&self, id: Id) -> Kind {
        self.node(id).kind
    }
    /// Name mit Vorsilbe, leer bei Text, Kommentaren und dem Dokument
    pub fn name(&self, id: Id) -> &str {
        &self.node(id).name
    }
    pub fn local(&self, id: Id) -> &str {
        split(self.name(id)).1
    }
    pub fn space(&self, id: Id) -> &str {
        &self.spaces[self.node(id).space as usize]
    }
    pub fn parent(&self, id: Id) -> Option<Id> {
        self.node(id).parent
    }
    pub fn children(&self, id: Id) -> &[Id] {
        &self.node(id).children
    }
    pub fn attributes(&self, id: Id) -> &[Id] {
        &self.node(id).attributes
    }
    pub fn root(&self) -> Option<Id> {
        self.children(DOCUMENT).iter().copied().find(|&id| self.kind(id) == Kind::Element)
    }
    /// Der oberste Knoten über diesem
    pub fn top(&self, id: Id) -> Id {
        core::iter::successors(Some(id), |&at| self.parent(at)).last().unwrap_or(id)
    }
    /// Der wievielte bei seinen Geschwistern
    pub fn position(&self, id: Id) -> Option<usize> {
        let siblings = self.children(self.parent(id)?);
        let place = &self.node(id).place;
        for at in [place.get() as usize, 0, siblings.len().saturating_sub(1)] {
            if siblings.get(at) == Some(&id) {
                return Some(at);
            }
        }
        siblings.iter().enumerate().for_each(|(at, &sibling)| self.node(sibling).place.set(at as u32));
        (siblings.get(place.get() as usize) == Some(&id)).then_some(place.get() as usize)
    }
    /// Alles unter `top` in der Reihenfolge des Dokuments, ohne `top` und ohne Attribute
    pub fn below(&self, top: Id) -> impl Iterator<Item = Id> + '_ {
        let mut open: Vec<Id> = self.children(top).iter().rev().copied().collect();
        core::iter::from_fn(move || {
            let id = open.pop()?;
            open.extend(self.children(id).iter().rev());
            Some(id)
        })
    }

    /// Der gespeicherte Inhalt: bei Attributen, Text, Kommentaren und Anweisungen
    pub fn value(&self, id: Id) -> String {
        let node = self.node(id);
        match node.kind {
            Kind::Attribute if !node.children.is_empty() => node.children.iter().map(|&child| self.node(child).value.as_str()).collect(),
            Kind::Instruction if node.name == "xml" => {
                let parts: Vec<String> = node.attributes.iter().map(|&id| alloc::format!("{}=\"{}\"", self.name(id), self.value(id))).collect();
                parts.join(" ")
            }
            _ => node.value.clone(),
        }
    }
    pub fn set_value(&mut self, id: Id, value: &str) {
        self.empty(id);
        if self.kind(id) == Kind::Instruction && self.name(id) == "xml" {
            self.declare(id, value);
        } else {
            let node = self.node_mut(id);
            node.value = value.into();
            node.own_end |= node.kind == Kind::Attribute;
        }
    }
    fn empty(&mut self, id: Id) {
        for child in core::mem::take(&mut self.node_mut(id).children) {
            self.node_mut(child).parent = None;
        }
        self.node_mut(id).start = false;
    }
    /// Ersetzt den ganzen Inhalt durch Text.
    pub fn set_text(&mut self, id: Id, text: &str) {
        if self.kind(id) != Kind::Element {
            return self.set_value(id, text);
        }
        self.empty(id);
        let text = self.create(Kind::Text, "", "", text);
        _ = self.insert(id, text, None);
    }
    /// Steht etwas darin? Ein Attribut ohne Wert ist leer, eins mit gesetztem leeren Wert nicht.
    pub fn has_content(&self, id: Id) -> bool {
        let node = self.node(id);
        !node.children.is_empty() || node.kind == Kind::Attribute && (node.own_end || !node.value.is_empty())
    }
    /// Kinder eines Attributs: Sein Wert wird erst zu einem eigenen Knoten, wenn ihn jemand als solchen haben will.
    pub fn unfold(&mut self, id: Id) {
        if self.kind(id) == Kind::Attribute && self.children(id).is_empty() && self.has_content(id) {
            self.node_mut(id).own_end = false;
            let value = core::mem::take(&mut self.node_mut(id).value);
            let text = self.create(Kind::Text, "", "", &value);
            self.node_mut(text).parent = Some(id);
            self.node_mut(id).children.push(text);
        }
    }
    /// Der Text darin, für XPath. Weggelassener Leerraum zählt als ein Leerzeichen.
    pub fn string(&self, id: Id) -> String {
        if !matches!(self.kind(id), Kind::Element | Kind::Document | Kind::Fragment) {
            return self.value(id);
        }
        enum Step {
            Open(Id),
            Close(Id),
        }
        let mut all = String::new();
        let mut open = vec![Step::Open(id)];
        while let Some(step) = open.pop() {
            match step {
                Step::Close(at) => {
                    if self.node(at).after && at != id {
                        all.push(' ');
                    }
                }
                Step::Open(at) => {
                    let node = self.node(at);
                    if matches!(node.kind, Kind::Text | Kind::Data) {
                        all.push_str(&node.value);
                    }
                    if node.start {
                        all.push(' ');
                    }
                    open.push(Step::Close(at));
                    open.extend(node.children.iter().rev().map(|&child| Step::Open(child)));
                }
            }
        }
        all
    }
    /// Der Text für `text`: ohne Leerraum am Rand, außer jemand will ihn behalten
    pub fn text(&self, id: Id, keep: bool) -> String {
        let all = self.string(id);
        if keep || matches!(self.kind(id), Kind::Comment | Kind::Instruction) || self.keeps_space(id) {
            return all;
        }
        all.trim_matches([' ', '\t', '\r', '\n']).into()
    }
    fn keeps_space(&self, id: Id) -> bool {
        core::iter::successors(Some(id), |&at| self.parent(at)).find_map(|at| self.find_attribute(at, "xml:space")).is_some_and(|found| self.value(found) == "preserve")
    }

    pub fn find_attribute(&self, id: Id, name: &str) -> Option<Id> {
        self.attributes(id).iter().copied().find(|&attribute| self.name(attribute) == name)
    }
    pub fn find_qualified(&self, id: Id, local: &str, space: &str) -> Option<Id> {
        self.attributes(id).iter().copied().find(|&attribute| self.local(attribute) == local && self.space(attribute) == space)
    }
    /// Setzt ein Attribut. Gibt es den Namen schon, behält es Platz und Namensraum.
    pub fn set_attribute(&mut self, id: Id, name: &str, space: &str, value: &str) -> Id {
        if let Some(old) = self.find_attribute(id, name) {
            self.set_value(old, value);
            return old;
        }
        let new = self.create(Kind::Attribute, name, space, value);
        self.node_mut(new).parent = Some(id);
        self.node_mut(new).own_end = true;
        self.node_mut(id).attributes.push(new);
        new
    }
    /// Hängt ein freies Attribut hinten an und liefert das, das es ersetzt.
    pub fn attach(&mut self, id: Id, attribute: Id) -> Option<Id> {
        let old = self.find_attribute(id, self.name(attribute));
        if let Some(old) = old {
            self.detach(old);
        }
        self.node_mut(id).attributes.push(attribute);
        self.node_mut(attribute).parent = Some(id);
        old
    }

    /// Hängt `id` vor `before` oder ans Ende, bei einem Bruchstück dessen Kinder.
    pub fn insert(&mut self, parent: Id, id: Id, before: Option<Id>) -> Result<(), Refusal> {
        self.may_insert(parent, id)?;
        if before == Some(id) {
            return Ok(());
        }
        if before.is_some_and(|before| self.parent(before) != Some(parent) || self.kind(before) == Kind::Attribute) {
            return Err(Refusal::NotChild);
        }
        let new = if self.kind(id) == Kind::Fragment { core::mem::take(&mut self.node_mut(id).children) } else { vec![id] };
        if new != [id] {
            self.node_mut(id).start = false;
        } else {
            self.detach(id);
        }
        let at = before.and_then(|before| self.position(before)).unwrap_or(self.children(parent).len());
        for (step, &child) in new.iter().enumerate() {
            let child = self.node_mut(child);
            child.parent = Some(parent);
            child.place.set((at + step) as u32);
        }
        let parent = self.node_mut(parent);
        parent.children.splice(at..at, new);
        parent.own_end = false;
        Ok(())
    }
    /// Darf `id` unter `parent`? `id` hängt noch, wo es hängt.
    pub fn may_insert(&self, parent: Id, id: Id) -> Result<(), Refusal> {
        let kind = self.kind(id);
        let allowed = match self.kind(parent) {
            Kind::Document => matches!(kind, Kind::Element | Kind::Comment | Kind::Instruction | Kind::Fragment),
            Kind::Element | Kind::Fragment => !matches!(kind, Kind::Document | Kind::Attribute),
            Kind::Attribute => matches!(kind, Kind::Text | Kind::Reference),
            _ => false,
        };
        if !allowed {
            return Err(Refusal::Kind);
        }
        // Ein Kreis braucht etwas unter `id`. Neue Knoten sparen sich so den Weg nach oben.
        if parent == id || !self.children(id).is_empty() && core::iter::successors(Some(parent), |&at| self.parent(at)).any(|at| at == id) {
            return Err(Refusal::Circle);
        }
        if parent == DOCUMENT {
            let new = match kind {
                Kind::Fragment if self.children(id).iter().any(|&child| self.may_insert(parent, child) == Err(Refusal::Kind)) => return Err(Refusal::Kind),
                Kind::Fragment => self.children(id).iter().filter(|&&child| self.kind(child) == Kind::Element).count(),
                _ => usize::from(kind == Kind::Element),
            };
            if new > 0 && new + usize::from(self.root().is_some_and(|root| root != id)) > 1 {
                return Err(Refusal::SecondRoot);
            }
        }
        Ok(())
    }
    /// Nimmt den Knoten samt allem darunter heraus. Er bleibt benutzbar.
    pub fn detach(&mut self, id: Id) {
        let place = self.position(id);
        let Some(parent) = self.node_mut(id).parent.take() else { return };
        if self.kind(id) == Kind::Attribute {
            self.node_mut(parent).attributes.retain(|&other| other != id);
        } else if let Some(at) = place {
            self.node_mut(parent).children.remove(at);
        }
    }
    /// Kopiert einen Knoten, auf Wunsch mit allem darunter. Attribute kommen immer mit. Liefert zu jedem alten den neuen, zuerst `id`.
    pub fn copy_from(&mut self, from: &Dom, id: Id, deep: bool) -> Vec<(Id, Id)> {
        let mut pairs: Vec<(Id, Id)> = Vec::new();
        let mut open = vec![(id, None, false)];
        while let Some((old, parent, attribute)) = open.pop() {
            let source = from.node(old);
            let space = self.space_number(&from.spaces[source.space as usize]);
            let new = self.nodes.len() as Id;
            // Ohne die Kinder ist auch der Leerraum dazwischen weg.
            let whole = deep || source.kind == Kind::Attribute;
            self.nodes.push(Node { space, parent, children: Vec::new(), attributes: Vec::new(), place: Cell::new(source.place.get()), after: source.after && !pairs.is_empty(),
                start: source.start && whole, name: source.name.clone(), value: source.value.clone(), ..*source });
            if let Some(parent) = parent {
                let parent: &mut Node = self.node_mut(parent);
                if attribute { parent.attributes.push(new) } else { parent.children.push(new) }
            }
            pairs.push((old, new));
            if whole {
                open.extend(source.children.iter().rev().map(|&child| (child, Some(new), false)));
            }
            open.extend(source.attributes.iter().rev().map(|&attribute| (attribute, Some(new), true)));
        }
        pairs
    }
    pub fn copy(&mut self, id: Id, deep: bool) -> Id {
        // Nur der Teil, der gebraucht wird, sonst kostete jede kleine Kopie so viel wie das ganze Dokument.
        let mut part = Dom::new();
        let middle = part.copy_from(self, id, deep)[0].1;
        self.copy_from(&part, middle, true)[0].1
    }
    /// Fasst Texte nebeneinander zusammen und nimmt leere heraus.
    pub fn normalize(&mut self, top: Id) {
        let all: Vec<Id> = core::iter::once(top).chain(self.below(top)).filter(|&id| !self.children(id).is_empty()).collect();
        for id in all {
            let mut kept: Vec<Id> = Vec::new();
            for child in core::mem::take(&mut self.node_mut(id).children) {
                let last = kept.last().copied().filter(|&last| self.kind(last) == Kind::Text && !self.node(last).after);
                if self.kind(child) == Kind::Text && (last.is_some() || self.node(child).value.is_empty()) {
                    let node = self.node_mut(child);
                    node.parent = None;
                    let (value, after) = (core::mem::take(&mut node.value), node.after);
                    if let Some(last) = last.map(|last| self.node_mut(last)) {
                        last.value.push_str(&value);
                        last.after = after;
                    }
                } else {
                    kept.push(child);
                }
            }
            self.node_mut(id).children = kept;
        }
    }
}

struct Growing {
    dom: Dom,
    open: Vec<Id>,
    /// Zuletzt fertig geworden, `None` gleich nach einem Anfang
    last: Option<Id>,
}
impl Growing {
    fn add(&mut self, kind: Kind, name: &str, space: &str, value: &str) -> Id {
        let new = self.dom.create(kind, name, space, value);
        let parent = self.open[self.open.len() - 1];
        self.dom.node_mut(new).parent = Some(parent);
        self.dom.node(new).place.set(self.dom.children(parent).len() as u32);
        self.dom.node_mut(parent).children.push(new);
        self.last = Some(new);
        new
    }
}
impl Build for Growing {
    fn open(&mut self, name: &str, space: &str, attributes: Vec<Attribute>) {
        let new = self.add(Kind::Element, name, space, "");
        for attribute in attributes {
            let space = attribute.space.as_deref().unwrap_or(if attribute.name == "xmlns" || attribute.name.starts_with("xmlns:") { XMLNS } else { "" });
            // Doppelte gibt es nicht, das hat der Leser geprüft.
            let id = self.dom.create(Kind::Attribute, attribute.name, space, &attribute.value);
            self.dom.node_mut(id).parent = Some(new);
            self.dom.node_mut(new).attributes.push(id);
        }
        self.open.push(new);
        self.last = None;
    }
    fn close(&mut self, own: bool) {
        self.last = self.open.pop();
        if let Some(id) = self.last {
            let node = self.dom.node_mut(id);
            node.own_end = own && node.children.is_empty();
        }
    }
    fn text(&mut self, text: String) {
        self.add(Kind::Text, "", "", &text);
    }
    fn data(&mut self, text: String) {
        self.add(Kind::Data, "", "", &text);
    }
    fn comment(&mut self, text: String) {
        self.add(Kind::Comment, "", "", &text);
    }
    fn instruction(&mut self, target: &str, content: String) {
        self.add(Kind::Instruction, target, "", &content);
    }
    fn gap(&mut self) {
        match self.last {
            Some(id) => self.dom.node_mut(id).after = true,
            None => {
                let parent = self.open[self.open.len() - 1];
                self.dom.node_mut(parent).start = true;
            }
        }
    }
}

#[cfg(test)]
mod test;
