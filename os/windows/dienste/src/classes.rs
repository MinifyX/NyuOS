// SPDX-License-Identifier: GPL-2.0-or-later
//! Vermittlung für COM: Welches Programm bietet gerade welche Klasse an? Mehr als seinen Namen gibt es hier nicht, reden müssen beide selbst.
//!
//! Sehen kann ein Angebot nur, wer dasselbe Konto und dieselben Rechte hat. Sonst bekäme ein Programm mit Administratorrechten ein Objekt
//! untergeschoben, das jeder andere angemeldet haben könnte. Dienste bieten ihre Klassen zusätzlich Administratoren an, die dafür den Dienst nennen.
use crate::{good, tasks::Caller, wire::*, world::{ACCESS_DENIED, WORLD}, Answer};
use alloc::vec::Vec;

struct Offer {
    connection: u32,
    process: u32,
    caller: Caller,
    class: [u8; 16],
    station: Vec<u16>,
}
static OFFERS: client::Mutex<Vec<Offer>> = client::Mutex::new(Vec::new());
/// So viele darf es insgesamt und je Verbindung geben.
const MOST: usize = 16384;
const MOST_EACH: usize = 1024;
const TOO_MANY: u32 = 1450;
const NOT_REGISTERED: u32 = 1168;
const LONGEST_NAME: usize = 200;

/// `None`: Das war keine richtige Nachricht.
pub fn answer(kind: u32, from: &mut Reader, caller: Caller, process: u32, connection: u32) -> Option<Answer> {
    // Rang 0 ohne Konto ist ein Eingesperrter.
    if caller.rank == 0 && caller.account == 0 {
        return Some(Err(ACCESS_DENIED));
    }
    if kind == CLASS_FIND_IN_SERVICE {
        let (class, name) = (from.guid()?, from.text()?);
        if caller.rank == 0 {
            return Some(Err(ACCESS_DENIED));
        }
        let host = match WORLD.lock().find(&name) {
            Ok(service) => service.host,
            Err(error) => return Some(Err(error)),
        };
        let offers = OFFERS.lock();
        let found = offers.iter().find(|offer| offer.class == class && Some(offer.process) == host);
        return Some(found.map(|offer| good().number(offer.process).text(&offer.station)).ok_or(NOT_REGISTERED));
    }
    let mut offers = OFFERS.lock();
    Some(match kind {
        CLASS_WHO => Ok(good().number(caller.rank).number(caller.account)),
        CLASS_OFFER => {
            let (class, station) = (from.guid()?, from.text()?);
            if station.is_empty() || station.len() > LONGEST_NAME {
                return None;
            }
            if offers.len() >= MOST || offers.iter().filter(|offer| offer.connection == connection).count() >= MOST_EACH {
                Err(TOO_MANY)
            } else {
                offers.push(Offer { connection, process, caller, class, station });
                Ok(good())
            }
        }
        CLASS_WITHDRAW => {
            let class = from.guid()?;
            // Zweimal angeboten heißt auch zweimal zurückgezogen.
            if let Some(at) = offers.iter().position(|offer| offer.connection == connection && offer.class == class) {
                offers.remove(at);
            }
            Ok(good())
        }
        CLASS_FIND => {
            let class = from.guid()?;
            let found = offers.iter().find(|offer| offer.class == class && offer.caller.rank == caller.rank && offer.caller.account == caller.account);
            found.map(|offer| good().number(offer.process).text(&offer.station)).ok_or(NOT_REGISTERED)
        }
        _ => return None,
    })
}
pub fn forget(connection: u32) {
    OFFERS.lock().retain(|offer| offer.connection != connection);
}
