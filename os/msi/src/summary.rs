// SPDX-License-Identifier: GPL-2.0-or-later
//! Angaben über das Paket: Titel, Hersteller, Plattform und Sprachen, Paketnummer. Sie stehen in einem Strom, wie ihn auch alte Office-Dateien haben.
use crate::{code, pages, Database, Fault, Result};
use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};

pub const STREAM: &str = "\u{5}SummaryInformation";
const FORMAT: [u8; 16] = [0xe0, 0x85, 0x9f, 0xf2, 0xf9, 0x4f, 0x68, 0x10, 0xab, 0x91, 0x08, 0x00, 0x2b, 0x27, 0xb3, 0xd9];
pub const PAGE: u32 = 1;
pub const TITLE: u32 = 2;
/// Plattform und Sprachen, etwa `x64;1031`
pub const TEMPLATE: u32 = 7;
pub const PACKAGE_CODE: u32 = 9;
/// Verlangte Fassung des Installers
pub const PAGE_COUNT: u32 = 14;
/// Kurze Namen, gepackt, ohne Administratorrechte
pub const WORD_COUNT: u32 = 15;

#[derive(Clone, PartialEq, Debug)]
pub enum Property {
    Short(i16),
    Int(i32),
    Text(String),
    /// Als FILETIME
    Time(u64),
}
#[derive(Clone, Default, Debug)]
pub struct Summary(BTreeMap<u32, Property>);

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
/// Welche Art gehört zu welcher Angabe?
pub fn kind(id: u32) -> Option<u32> {
    Some(match id {
        PAGE => 2,
        TITLE..=PACKAGE_CODE | 18 => 30,
        10..=13 => 64,
        PAGE_COUNT..=16 | 19 => 3,
        _ => return None,
    })
}
impl Summary {
    pub fn of(database: &Database) -> Summary {
        database.stream(STREAM).map_or_else(Summary::default, |data| Summary::read(&data).unwrap_or_default())
    }
    pub fn read(data: &[u8]) -> Option<Summary> {
        if data.get(..2)? != [0xfe, 0xff] {
            return None;
        }
        let start = u32_at(data, 44)? as usize;
        let section = data.get(start..)?;
        let (mut raw, mut page) = (Vec::new(), 1252);
        for at in 0..(u32_at(section, 4)? as usize).min(section.len() / 8) {
            let (Some(id), Some(place)) = (u32_at(section, 8 + at * 8), u32_at(section, 12 + at * 8)) else { break };
            let place = place as usize;
            let (Some(kind), Some(value)) = (u32_at(section, place), u32_at(section, place.saturating_add(4))) else { continue };
            if id == PAGE && kind & 0xffff == 2 {
                page = u32::from(value as u16);
            }
            raw.push((id, kind & 0xffff, value, place + 8));
        }
        let mut all = BTreeMap::new();
        for (id, kind, value, rest) in raw {
            let property = match kind {
                2 => Property::Short(value as i16),
                3 => Property::Int(value as i32),
                30 => {
                    let Some(bytes) = section.get(rest..).map(|bytes| &bytes[..bytes.len().min(value as usize)]) else { continue };
                    Property::Text(pages::read(page, bytes.split(|&byte| byte == 0).next().unwrap_or_default()))
                }
                64 => Property::Time(u64::from(value) | u64::from(u32_at(section, rest).unwrap_or(0)) << 32),
                _ => continue,
            };
            all.insert(id, property);
        }
        Some(Summary(all))
    }
    pub fn write(&self) -> Vec<u8> {
        let page = match self.0.get(&PAGE) {
            Some(Property::Short(page)) => u32::from(*page as u16),
            _ => 1252,
        };
        let (mut list, mut values) = (Vec::new(), Vec::new());
        let start = 8 + 8 * self.0.len();
        for (id, property) in &self.0 {
            list.extend(id.to_le_bytes());
            list.extend(((start + values.len()) as u32).to_le_bytes());
            match property {
                Property::Short(value) => {
                    values.extend(2u32.to_le_bytes());
                    values.extend(i32::from(*value).to_le_bytes());
                }
                Property::Int(value) => {
                    values.extend(3u32.to_le_bytes());
                    values.extend(value.to_le_bytes());
                }
                Property::Text(text) => {
                    let bytes = pages::write(page, text);
                    values.extend(30u32.to_le_bytes());
                    values.extend((bytes.len() as u32 + 1).to_le_bytes());
                    values.extend(bytes);
                    values.push(0);
                    values.resize(values.len().next_multiple_of(4), 0);
                }
                Property::Time(time) => {
                    values.extend(64u32.to_le_bytes());
                    values.extend(time.to_le_bytes());
                }
            }
        }
        // Kennung, Fassung 0, Windows, keine Klasse, ein Abschnitt
        let mut out = Vec::from([0xfe, 0xff, 0, 0, 10, 0, 2, 0]);
        out.extend([0; 16]);
        out.extend(1u32.to_le_bytes());
        out.extend(FORMAT);
        out.extend(48u32.to_le_bytes());
        out.extend(((start + values.len()) as u32).to_le_bytes());
        out.extend((self.0.len() as u32).to_le_bytes());
        out.extend(list);
        out.extend(values);
        out
    }
    pub fn save(&self, database: &mut Database) -> Result<()> {
        database.set_stream(STREAM, Some(Rc::new(self.write())))
    }
    pub fn get(&self, id: u32) -> Option<&Property> {
        self.0.get(&id)
    }
    pub fn count(&self) -> usize {
        self.0.len()
    }
    pub fn set(&mut self, id: u32, property: Option<Property>) -> Result<()> {
        let kind = kind(id).ok_or(Fault::plain(code::DATATYPE_MISMATCH))?;
        match property {
            None => drop(self.0.remove(&id)),
            Some(property) => {
                let property = match (property, kind) {
                    (Property::Int(value), 2) => Property::Short(value as i16),
                    (property @ Property::Int(_), 3) | (property @ Property::Text(_), 30) | (property @ Property::Time(_), 64) => property,
                    _ => return Err(Fault::plain(code::DATATYPE_MISMATCH)),
                };
                self.0.insert(id, property);
            }
        }
        Ok(())
    }
    pub fn text(&self, id: u32) -> &str {
        if let Some(Property::Text(text)) = self.get(id) { text } else { "" }
    }
    pub fn int(&self, id: u32) -> i32 {
        match self.get(id) {
            Some(Property::Int(value)) => *value,
            Some(Property::Short(value)) => (*value).into(),
            _ => 0,
        }
    }
}
