// SPDX-License-Identifier: GPL-2.0-or-later
//! Vorlagen zum Anpassen
use crate::{flow::{Flow, Link, Node}, kind::{Kind, BY_SORT, AS_BEFORE, NEWER, IS, YES}};
use alloc::{format, vec::Vec};

/// Ordner des Benutzers, aus denen die Vorlagen schöpfen
pub struct Folders<'a> {
    pub downloads: &'a str,
    pub documents: &'a str,
}
/// Name und was sie tut
pub const SAMPLES: [(&str, &str); 3] = [("Downloads sortieren", "Altes in den Papierkorb, Neues nach Art"), ("USB-Stick sichern", "Kopiert Neues in deinen Ordner"), ("Webseite beobachten", "Meldet sich, wenn sich etwas ändert")];
const STEP: i32 = 308;

pub fn sample(at: usize, folders: &Folders) -> Flow {
    let mut flow = Flow::new(SAMPLES[at].0);
    let node = |id: u32, kind: Kind, column: i32, y: i32| Node::new(id, kind, 42 + column * STEP, y);
    let mut links: Vec<(u32, u8, u32)> = [(1, 0, 2)].into();
    match at {
        0 => {
            flow.nodes.extend([node(1, Kind::Clock, 0, 210), node(2, Kind::Each, 1, 210).with("Ordner", folders.downloads), node(3, Kind::If, 2, 210).with("Prüfen", "Alter").with("Wert", "30 Tage"),
                node(4, Kind::Bin, 3, 112), Node { name: "Einsortieren".into(), ..node(5, Kind::Move, 3, 308).with("Ziel", folders.downloads).with("Unterordner", BY_SORT) }]);
            links.extend([(2, 0, 3), (3, 0, 4), (3, 1, 5)]);
        }
        1 => {
            flow.nodes.extend([node(1, Kind::Drive, 0, 210), node(2, Kind::Each, 1, 210).with("Ordner", "{Laufwerk}").with("Mit Unterordnern", YES),
                node(3, Kind::Copy, 2, 112).with("Ziel", &format!("{}\\USB-Sicherung", folders.documents)).with("Unterordner", AS_BEFORE).with("Gibt es schon", NEWER),
                node(4, Kind::Notify, 2, 308).with("Text", "Der USB-Stick ist gesichert, {Anzahl} Dateien.")]);
            links.extend([(2, 0, 3), (2, 1, 4)]);
        }
        _ => {
            flow.nodes.extend([node(1, Kind::Clock, 0, 210).with("Wann", crate::kind::HOURLY), node(2, Kind::Web, 1, 210), node(3, Kind::If, 2, 210).with("Prüfen", "Geändert").with("Vergleich", IS).with("Wert", YES),
                node(4, Kind::Notify, 3, 112).with("Text", "Auf der Webseite hat sich etwas geändert.")]);
            links.extend([(2, 0, 3), (3, 0, 4)]);
        }
    }
    flow.links = links.into_iter().map(|(from, port, to)| Link { from, port, to }).collect();
    flow
}
