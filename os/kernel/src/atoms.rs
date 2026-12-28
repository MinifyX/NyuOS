// SPDX-License-Identifier: GPL-2.0-or-later
//! Gemeinsame Atome. Jeder Benutzer hat seine eigene Tabelle, so sieht niemand, was andere eintragen.
use crate::{scheduler::Mutex, security::{Sid, Token}};
use alloc::vec::Vec;
use nt::Status;

#[path = "../../nt/atoms.rs"]
mod table;
use table::Table;
pub use table::LONGEST;

/// Je Benutzer. Zusammen mit der Länge höchstens rund 2 MiB, die sein Speicher nicht mitzählt.
const LIMIT: usize = 4096;
/// Leere Tabellen fallen weg, mehr Benutzer zugleich gibt es nicht.
const USERS: usize = 16;
static TABLES: Mutex<Vec<(Sid, Table)>> = Mutex::new(Vec::new());

fn upper(unit: u16) -> u16 {
    crate::fat::name::upper(unit)
}
/// Eingesperrte Programme sollen über Atome keine Nachrichten hinausreichen.
fn allowed(token: &Token) -> Result<(), Status> {
    if token.is_confined() { Err(Status::ACCESS_DENIED) } else { Ok(()) }
}
pub fn add(token: &Token, name: &[u16]) -> Result<u16, Status> {
    allowed(token)?;
    let mut tables = TABLES.lock();
    let at = match tables.iter().position(|(user, _)| *user == token.user) {
        Some(at) => at,
        None => {
            tables.retain(|(_, table)| !table.is_empty());
            if tables.len() >= USERS {
                return Err(Status::NO_MEMORY);
            }
            tables.push((token.user.clone(), Table::new(LIMIT, upper)));
            tables.len() - 1
        }
    };
    tables[at].1.add(name)
}
pub fn find(token: &Token, name: &[u16]) -> Result<u16, Status> {
    with(token, |table| table.find(name))
}
pub fn remove(token: &Token, atom: u16) -> Result<(), Status> {
    with(token, |table| table.remove(atom))
}
pub fn get(token: &Token, atom: u16) -> Result<(u16, bool, Vec<u16>), Status> {
    with(token, |table| table.get(atom))
}
fn with<T>(token: &Token, act: impl FnOnce(&mut Table) -> Result<T, Status>) -> Result<T, Status> {
    allowed(token)?;
    let mut tables = TABLES.lock();
    match tables.iter_mut().find(|(user, _)| *user == token.user) {
        Some((_, table)) => act(table),
        // Zahlen und falsche Namen beantwortet auch eine leere.
        None => act(&mut Table::new(0, upper)),
    }
}
