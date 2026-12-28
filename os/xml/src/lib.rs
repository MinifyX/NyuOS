// SPDX-License-Identifier: GPL-2.0-or-later
//! XML lesen, ändern und schreiben (W3C, XML 1.0, fünfte Ausgabe). Grundlage der Aufgabenplanung und von MSXML.
//!
//! Dateien können von überall kommen. Eigene Entitäten und Dokumenttypen gibt es deshalb nicht: Mit ihnen wird aus wenigen Zeilen
//! beliebig viel Text. Nichts hier ruft sich selbst auf, auch sehr tief verschachtelte Dateien kosten keinen Stapel.
#![cfg_attr(not(test), no_std)]
extern crate alloc;
use alloc::{string::String, vec, vec::Vec};

mod read;
mod write;
pub use read::{decode, parse, read, Attribute, Build, Error, Options, Problem};

/// Nummer eines Knotens. 0 ist das Dokument selbst.
pub type Id = usize;
pub const DOCUMENT: Id = 0;

#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    Document,
    Element { name: String, attributes: Vec<(String, String)> },
    Text(String),
    /// Text, in dem `<` und `&` nichts bedeuten
    Data(String),
    Comment(String),
    /// `<?ziel inhalt?>`, auch die erste Zeile mit Fassung und Zeichensatz
    Instruction { target: String, content: String },
}
#[derive(Clone, Debug)]
struct Node {
    kind: Kind,
    parent: Option<Id>,
    children: Vec<Id>,
}
/// Ein Baum. Entfernte Knoten behalten ihre Nummer, damit niemand aus Versehen einen anderen trifft.
#[derive(Clone, Debug)]
pub struct Tree {
    nodes: Vec<Node>,
}
impl Default for Tree {
    fn default() -> Self {
        Self::new()
    }
}
impl Tree {
    pub fn new() -> Self {
        Tree { nodes: vec![Node { kind: Kind::Document, parent: None, children: Vec::new() }] }
    }
    /// Legt einen Knoten an, der noch nirgends hängt.
    pub fn create(&mut self, kind: Kind) -> Id {
        self.nodes.push(Node { kind, parent: None, children: Vec::new() });
        self.nodes.len() - 1
    }
    pub fn element(&mut self, name: &str) -> Id {
        self.create(Kind::Element { name: name.into(), attributes: Vec::new() })
    }
    pub fn kind(&self, id: Id) -> &Kind {
        &self.nodes[id].kind
    }
    pub fn kind_mut(&mut self, id: Id) -> &mut Kind {
        &mut self.nodes[id].kind
    }
    pub fn parent(&self, id: Id) -> Option<Id> {
        self.nodes[id].parent
    }
    pub fn children(&self, id: Id) -> &[Id] {
        &self.nodes[id].children
    }
    /// Name mit Vorsilbe, leer bei allem außer Elementen und Anweisungen
    pub fn name(&self, id: Id) -> &str {
        match self.kind(id) {
            Kind::Element { name, .. } => name,
            Kind::Instruction { target, .. } => target,
            _ => "",
        }
    }
    /// Name ohne Vorsilbe
    pub fn local(&self, id: Id) -> &str {
        split(self.name(id)).1
    }
    pub fn is_element(&self, id: Id) -> bool {
        matches!(self.kind(id), Kind::Element { .. })
    }
    /// Das äußerste Element
    pub fn root(&self) -> Option<Id> {
        self.elements(DOCUMENT).next()
    }
    pub fn elements(&self, of: Id) -> impl Iterator<Item = Id> + '_ {
        self.children(of).iter().copied().filter(|&id| self.is_element(id))
    }
    /// Das erste Kind mit diesem Namen, ohne auf die Vorsilbe zu achten
    pub fn child(&self, of: Id, name: &str) -> Option<Id> {
        self.elements(of).find(|&id| self.local(id) == name)
    }

    /// Hängt `id` vor `before` oder ans Ende. `false`, wenn daraus ein Kreis würde oder `before` nicht hierher gehört.
    pub fn insert(&mut self, parent: Id, id: Id, before: Option<Id>) -> bool {
        // Ein Kreis braucht etwas unter `id`. Neue Knoten sparen sich so den Weg nach oben, der bei tiefen Dateien lang ist.
        let circle = parent == id || !self.children(id).is_empty() && self.is_inside(parent, id);
        if id == DOCUMENT || before == Some(id) || !matches!(self.kind(parent), Kind::Document | Kind::Element { .. }) || circle
            || before.is_some_and(|before| self.parent(before) != Some(parent)) {
            return false;
        }
        self.detach(id);
        let children = &mut self.nodes[parent].children;
        let at = before.and_then(|before| children.iter().position(|&child| child == before)).unwrap_or(children.len());
        children.insert(at, id);
        self.nodes[id].parent = Some(parent);
        true
    }
    pub fn append(&mut self, parent: Id, id: Id) -> bool {
        self.insert(parent, id, None)
    }
    /// Nimmt den Knoten samt allem darunter aus dem Baum. Er bleibt benutzbar.
    pub fn detach(&mut self, id: Id) {
        if let Some(parent) = self.nodes[id].parent.take() {
            self.nodes[parent].children.retain(|&child| child != id);
        }
    }
    /// Ist `id` der Knoten `top` oder liegt er darunter?
    pub fn is_inside(&self, id: Id, top: Id) -> bool {
        core::iter::successors(Some(id), |&at| self.parent(at)).any(|at| at == top)
    }
    /// Alles unter `top` in der Reihenfolge des Dokuments, ohne `top` selbst
    pub fn below(&self, top: Id) -> Below<'_> {
        Below { tree: self, open: self.children(top).iter().rev().copied().collect() }
    }

    pub fn attributes(&self, id: Id) -> &[(String, String)] {
        match self.kind(id) {
            Kind::Element { attributes, .. } => attributes,
            _ => &[],
        }
    }
    pub fn attribute(&self, id: Id, name: &str) -> Option<&str> {
        self.attributes(id).iter().find(|attribute| attribute.0 == name).map(|attribute| &*attribute.1)
    }
    pub fn set_attribute(&mut self, id: Id, name: &str, value: &str) {
        if let Kind::Element { attributes, .. } = self.kind_mut(id) {
            match attributes.iter_mut().find(|attribute| attribute.0 == name) {
                Some(attribute) => attribute.1 = value.into(),
                None => attributes.push((name.into(), value.into())),
            }
        }
    }
    pub fn remove_attribute(&mut self, id: Id, name: &str) -> bool {
        let Kind::Element { attributes, .. } = self.kind_mut(id) else { return false };
        let before = attributes.len();
        attributes.retain(|attribute| attribute.0 != name);
        attributes.len() != before
    }

    /// Der Text hier und in allem darunter
    pub fn text(&self, id: Id) -> String {
        if let Kind::Text(text) | Kind::Data(text) | Kind::Comment(text) | Kind::Instruction { content: text, .. } = self.kind(id) {
            return text.clone();
        }
        self.below(id).fold(String::new(), |mut all, id| {
            if let Kind::Text(text) | Kind::Data(text) = self.kind(id) {
                all.push_str(text);
            }
            all
        })
    }
    /// Ersetzt den ganzen Inhalt eines Elements durch Text.
    pub fn set_text(&mut self, id: Id, new: &str) {
        match self.kind_mut(id) {
            Kind::Text(text) | Kind::Data(text) | Kind::Comment(text) | Kind::Instruction { content: text, .. } => *text = new.into(),
            Kind::Document => {}
            Kind::Element { .. } => {
                for child in core::mem::take(&mut self.nodes[id].children) {
                    self.nodes[child].parent = None;
                }
                if !new.is_empty() {
                    let text = self.create(Kind::Text(new.into()));
                    self.append(id, text);
                }
            }
        }
    }
    /// Der Namensraum zu einer Vorsilbe an dieser Stelle. Leer ist der ohne Vorsilbe.
    pub fn space(&self, at: Id, prefix: &str) -> Option<&str> {
        if prefix == "xml" {
            return Some("http://www.w3.org/XML/1998/namespace");
        }
        core::iter::successors(Some(at), |&at| self.parent(at)).find_map(|at| self.attributes(at).iter().find_map(|(name, value)| {
            let declared = if name == "xmlns" { Some("") } else { name.strip_prefix("xmlns:") };
            (declared == Some(prefix)).then_some(&**value)
        })).filter(|space| !space.is_empty())
    }
    /// Kopiert einen Knoten, auf Wunsch mit allem darunter. Die Kopie hängt noch nirgends. `from` darf ein anderer Baum sein.
    pub fn copy_from(&mut self, from: &Tree, id: Id, deep: bool) -> Id {
        let top = self.create(from.kind(id).clone());
        let mut open = vec![(id, top)];
        while let Some((old, new)) = open.pop().filter(|_| deep) {
            for &child in from.children(old) {
                let copy = self.create(from.kind(child).clone());
                self.nodes[copy].parent = Some(new);
                self.nodes[new].children.push(copy);
                open.push((child, copy));
            }
        }
        top
    }
    pub fn copy(&mut self, id: Id, deep: bool) -> Id {
        let old = self.clone();
        self.copy_from(&old, id, deep)
    }
}
pub struct Below<'a> {
    tree: &'a Tree,
    open: Vec<Id>,
}
impl Iterator for Below<'_> {
    type Item = Id;
    fn next(&mut self) -> Option<Id> {
        let id = self.open.pop()?;
        self.open.extend(self.tree.children(id).iter().rev());
        Some(id)
    }
}
/// Vorsilbe und Rest eines Namens
pub fn split(name: &str) -> (&str, &str) {
    name.split_once(':').unwrap_or(("", name))
}

fn begins_name(c: char) -> bool {
    matches!(c, ':' | '_' | 'A'..='Z' | 'a'..='z' | '\u{c0}'..='\u{d6}' | '\u{d8}'..='\u{f6}' | '\u{f8}'..='\u{2ff}' | '\u{370}'..='\u{37d}'
        | '\u{37f}'..='\u{1fff}' | '\u{200c}' | '\u{200d}' | '\u{2070}'..='\u{218f}' | '\u{2c00}'..='\u{2fef}' | '\u{3001}'..='\u{d7ff}'
        | '\u{f900}'..='\u{fdcf}' | '\u{fdf0}'..='\u{fffd}' | '\u{10000}'..='\u{effff}')
}
fn in_name(c: char) -> bool {
    begins_name(c) || matches!(c, '-' | '.' | '0'..='9' | '\u{b7}' | '\u{300}'..='\u{36f}' | '\u{203f}' | '\u{2040}')
}
pub fn is_name(name: &str) -> bool {
    name.starts_with(begins_name) && name.chars().all(in_name)
}
/// Zeichen, die in XML vorkommen dürfen
pub fn is_character(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..)
}

#[cfg(test)]
mod test;
