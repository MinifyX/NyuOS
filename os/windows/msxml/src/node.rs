// SPDX-License-Identifier: GPL-2.0-or-later
//! `IXMLDOMNode` und was davon abstammt: Elemente, Attribute, Texte, Kommentare, Anweisungen
use crate::{faces::*, lists, values::*};
use alloc::{string::String, vec::Vec};
use com::{refuse, Table, FAILED, INVALID, NO, OK};
use dom::{base64, path::Language, Id, Kind, Refusal, DOCUMENT, XMLNS};

pub const DATA_TYPES: &str = "urn:schemas-microsoft-com:datatypes";
const TYPES: &[&str] = &["bin.base64", "bin.hex", "boolean", "char", "date", "dateTime", "dateTime.tz", "fixed.14.4", "float", "i1", "i2", "i4", "i8", "int", "number", "r4", "r8", "string", "time", "time.tz",
    "ui1", "ui2", "ui4", "ui8", "uri", "uuid"];

/// `DISP_E_OVERFLOW`
const OVERFLOW: u32 = 0x8002_000a;

/// Methode, deren Rumpf ein `Result` liefert
#[macro_export]
macro_rules! methods {
    ($($(#[$note:meta])* fn $name:ident($this:ident: $kind:ty $(, $value:ident: $type:ty)*) $body:block)*) => {
        $($(#[$note])* pub unsafe extern "system" fn $name($this: *mut $kind $(, $value: $type)*) -> u32 {
            let work = || -> Result<u32, u32> { $body };
            work().unwrap_or_else(|error| error)
        })*
    };
}

/// Falsche Knotenart: MSXML 3 nennt das anders als MSXML 6.
fn wrong_kind(new: bool) -> u32 {
    if new { INVALID } else { FAILED }
}
fn from_refusal(refusal: Refusal, new: bool) -> u32 {
    match refusal {
        Refusal::Kind => wrong_kind(new),
        Refusal::Circle | Refusal::SecondRoot => FAILED,
        Refusal::NotChild => INVALID,
    }
}
/// Ein Name, höchstens mit einer Vorsilbe
pub fn check_name(name: &str) -> Result<(), u32> {
    let good = |part: &str| xml::is_name(part) && !part.contains(':');
    let fine = match name.split_once(':') {
        Some((prefix, local)) => good(prefix) && good(local),
        None => good(name),
    };
    if fine { Ok(()) } else { Err(FAILED) }
}
fn name(world: &World, place: Place) -> &str {
    let dom = world.dom(place);
    match dom.kind(place.id) {
        Kind::Text => "#text",
        Kind::Data => "#cdata-section",
        Kind::Comment => "#comment",
        Kind::Document => "#document",
        Kind::Fragment => "#document-fragment",
        _ => dom.name(place.id),
    }
}
fn has_value(kind: Kind) -> bool {
    matches!(kind, Kind::Attribute | Kind::Text | Kind::Data | Kind::Comment | Kind::Instruction)
}
fn sibling(world: &World, place: Place, step: isize) -> Option<Place> {
    let dom = world.dom(place);
    let parent = dom.parent(place.id).filter(|_| dom.kind(place.id) != Kind::Attribute)?;
    let at = dom.position(place.id)?.checked_add_signed(step)?;
    dom.children(parent).get(at).map(|&id| Place { id, ..place })
}
/// Hängt `child` unter `parent`, vor `before` oder ans Ende. Ein Knoten aus einem anderen Baum zieht dabei um.
pub unsafe fn insert(world: &mut World, parent: Place, child: Place, before: Option<Id>) -> Result<Place, u32> {
    let new = world.owner(parent.owner).new;
    let fail = |refusal| from_refusal(refusal, new);
    if world.dom(parent).kind(parent.id) == Kind::Attribute {
        world.change(parent).unfold(parent.id);
    }
    if child.tree != parent.tree {
        // Erst prüfen, dann umziehen: Bei einem Fehler bleibt der Knoten, wo er ist. Gefragt wird mit einem Stellvertreter.
        let from = world.dom(child);
        let kind = from.kind(child.id);
        let kinds: Vec<Kind> = if kind == Kind::Fragment { from.children(child.id).iter().map(|&id| from.kind(id)).collect() } else { [kind].into() };
        let dom = world.change(parent);
        for kind in kinds {
            let like = dom.create(kind, "", "", "");
            dom.may_insert(parent.id, like).map_err(fail)?;
        }
        if before.is_some_and(|before| dom.parent(before) != Some(parent.id)) {
            return Err(INVALID);
        }
    }
    let child = world.adopt(child, parent);
    world.change(parent).insert(parent.id, child.id, before).map_err(fail)?;
    Ok(child)
}
/// Ein Kind aus einem VARIANT: `None`, wenn keins genannt ist
unsafe fn reference(world: &mut World, parent: Place, before: Variant) -> Result<Option<Id>, u32> {
    let before = before.direct();
    let Some(object) = before.object() else { return if before.is_nothing() || matches!(before.kind, 9 | 13) { Ok(None) } else { Err(INVALID) } };
    let place = world.place(ours(object)?);
    if place.tree == parent.tree { Ok(Some(place.id)) } else { Err(INVALID) }
}
/// Name des Datentyps an einem Element
fn data_type(world: &World, place: Place) -> Option<&'static str> {
    let dom = world.dom(place);
    if dom.kind(place.id) != Kind::Element {
        return None;
    }
    let kind = dom.value(dom.find_qualified(place.id, "dt", DATA_TYPES)?);
    // So nennt MSXML 6 alles, was es nicht kennt.
    Some(TYPES.iter().copied().find(|known| known.eq_ignore_ascii_case(&kind)).unwrap_or("?user-defined?"))
}
/// Der Inhalt als Wert dieses Typs
unsafe fn convert(kind: Option<&str>, value: &str) -> Result<Variant, u32> {
    let short = value.trim();
    Ok(match kind {
        Some("bin.base64") => Variant::from_bytes(&base64::decode(value).ok_or(FAILED)?)?,
        Some("bin.hex") => Variant::from_bytes(&base64::from_hex(value).ok_or(FAILED)?)?,
        Some("int" | "i4") if short.is_empty() => Variant::NULL,
        Some("int" | "i4") => Variant::number(short.parse::<i32>().map_err(|error| match error.kind() {
            core::num::IntErrorKind::PosOverflow | core::num::IntErrorKind::NegOverflow => OVERFLOW,
            _ => FAILED,
        })?),
        Some("boolean") => match short {
            "1" => Variant::truth(true),
            "0" => Variant::truth(false),
            _ => return Err(FAILED),
        },
        Some("number") if !is_number(short) => return Err(FAILED),
        Some("uuid") if !is_uuid(short) => return Err(FAILED),
        None | Some("string" | "number" | "uri" | "uuid" | "?user-defined?") => Variant::from_text(value)?,
        // Zeiten und Kommazahlen: noch nicht, lieber ehrlich ablehnen als Text statt einer Zahl liefern
        _ => return Err(com::NOT_IMPLEMENTED),
    })
}
fn is_number(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    digits.bytes().any(|byte| byte.is_ascii_digit()) && digits.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.') && digits.matches('.').count() < 2
}
fn is_uuid(text: &str) -> bool {
    text.len() == 36 && text.bytes().enumerate().all(|(at, byte)| if matches!(at, 8 | 13 | 18 | 23) { byte == b'-' } else { byte.is_ascii_hexdigit() })
}
/// Bei MSXML 3 besteht `xmlns` nur aus der Vorsilbe.
fn is_old_xmlns(world: &mut World, place: Place) -> bool {
    !world.owner(place.owner).new && world.dom(place).kind(place.id) == Kind::Attribute && world.dom(place).name(place.id) == "xmlns"
}
fn text_of(world: &mut World, place: Place) -> String {
    let keep = world.owner(place.owner).keep;
    world.dom(place).text(place.id, keep)
}

methods! {
    fn node_name(this: Face, result: *mut *mut u16) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        give(name(&world, place), result)
    }
    fn value(this: Face, result: *mut Variant) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        let dom = world.dom(place);
        if !has_value(dom.kind(place.id)) {
            tell(Variant::NULL, result)?;
            return Ok(NO);
        }
        let result = need(result)?;
        tell(Variant::from_text(&dom.value(place.id))?, result)
    }
    fn set_value(this: Face, value: Variant) {
        let value = value.text()?;
        let mut world = WORLD.lock();
        let place = world.place(this);
        if !has_value(world.dom(place).kind(place.id)) {
            return Err(wrong_kind(world.owner(place.owner).new));
        }
        world.change(place).set_value(place.id, &value);
        Ok(OK)
    }
    fn kind(this: Face, result: *mut i32) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        tell(world.dom(place).kind(place.id) as i32, result)
    }
    fn parent(this: Face, result: *mut usize) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        let dom = world.dom(place);
        let parent = dom.parent(place.id).filter(|_| dom.kind(place.id) != Kind::Attribute);
        give_face(&mut world, parent.map(|id| Place { id, ..place }), result)
    }
    fn children(this: Face, result: *mut usize) {
        lists::give(this, lists::What::Children, result)
    }
    fn first(this: Face, result: *mut usize) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        world.change(place).unfold(place.id);
        let found = world.dom(place).children(place.id).first().map(|&id| Place { id, ..place });
        give_face(&mut world, found, result)
    }
    fn last(this: Face, result: *mut usize) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        world.change(place).unfold(place.id);
        let found = world.dom(place).children(place.id).last().map(|&id| Place { id, ..place });
        give_face(&mut world, found, result)
    }
    fn previous(this: Face, result: *mut usize) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        let found = sibling(&world, place, -1);
        give_face(&mut world, found, result)
    }
    fn next(this: Face, result: *mut usize) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        let found = sibling(&world, place, 1);
        give_face(&mut world, found, result)
    }
    fn attributes(this: Face, result: *mut usize) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        let dom = world.dom(place);
        let has = dom.kind(place.id) == Kind::Element || dom.kind(place.id) == Kind::Instruction && dom.name(place.id) == "xml";
        drop(world);
        if !has {
            tell(0, result)?;
            return Ok(NO);
        }
        lists::give_map(this, result)
    }
    fn insert_before(this: Face, child: usize, before: Variant, result: *mut usize) {
        let mut world = WORLD.lock();
        let (parent, child) = (world.place(this), world.place(ours(child)?));
        let before = reference(&mut world, parent, before)?;
        let child = insert(&mut world, parent, child, before)?;
        if result.is_null() { Ok(OK) } else { give_face(&mut world, Some(child), result) }
    }
    fn replace_child(this: Face, new: usize, old: usize, result: *mut usize) {
        let mut world = WORLD.lock();
        let (parent, new, old) = (world.place(this), world.place(ours(new)?), world.place(ours(old)?));
        if old.tree != parent.tree || world.dom(parent).parent(old.id) != Some(parent.id) || world.dom(old).kind(old.id) == Kind::Attribute {
            return Err(INVALID);
        }
        if new != old {
            let mut next = sibling(&world, old, 1);
            if next == Some(new) {
                next = sibling(&world, new, 1);
            }
            let next = next.map(|next| next.id);
            // Das alte muss vorher weg, sonst stünden kurz zwei Wurzeln da.
            world.change(parent).detach(old.id);
            if let Err(error) = insert(&mut world, parent, new, next) {
                _ = world.change(parent).insert(parent.id, old.id, next);
                return Err(error);
            }
        }
        if result.is_null() { Ok(OK) } else { give_face(&mut world, Some(old), result) }
    }
    fn remove_child(this: Face, child: usize, result: *mut usize) {
        let mut world = WORLD.lock();
        let (parent, child) = (world.place(this), world.place(ours(child)?));
        if child.tree != parent.tree || world.dom(parent).parent(child.id) != Some(parent.id) || world.dom(child).kind(child.id) == Kind::Attribute {
            return Err(INVALID);
        }
        world.change(parent).detach(child.id);
        if result.is_null() { Ok(OK) } else { give_face(&mut world, Some(child), result) }
    }
    fn append(this: Face, child: usize, result: *mut usize) {
        Ok(insert_before(this, child, Variant::EMPTY, result))
    }
    fn has_children(this: Face, result: *mut i16) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        let dom = world.dom(place);
        let has = dom.has_content(place.id);
        tell_truth(has, result)?;
        Ok(if has { OK } else { NO })
    }
    fn owner(this: Face, result: *mut usize) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        let found = (place.id != DOCUMENT).then(|| world.current(place.owner));
        give_face(&mut world, found, result)
    }
    fn clone_node(this: Face, deep: i16, result: *mut usize) {
        let result = need(result)?;
        let mut world = WORLD.lock();
        let place = world.place(this);
        if place.id == DOCUMENT {
            let dom = if deep != 0 { world.dom(place).clone() } else { dom::Dom::new() };
            result.write(world.document_like(place.owner, dom) as usize);
            return Ok(OK);
        }
        let id = world.change(place).copy(place.id, deep != 0);
        give_face(&mut world, Some(Place { id, ..place }), result)
    }
    fn kind_text(this: Face, result: *mut *mut u16) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        give(world.dom(place).kind(place.id).text(), result)
    }
    fn text(this: Face, result: *mut *mut u16) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        give(&text_of(&mut world, place), result)
    }
    fn set_text(this: Face, value: *const u16) {
        let value = crate::values::text(value);
        let mut world = WORLD.lock();
        let place = world.place(this);
        if matches!(world.dom(place).kind(place.id), Kind::Document | Kind::Reference) {
            return Err(wrong_kind(world.owner(place.owner).new));
        }
        world.change(place).set_text(place.id, &value);
        Ok(OK)
    }
    fn specified(_this: Face, result: *mut i16) {
        tell_truth(true, result)
    }
    fn definition(_this: Face, result: *mut usize) {
        tell(0, result).map(|_| NO)
    }
    fn typed(this: Face, result: *mut Variant) {
        let result = need(result)?;
        result.write(Variant::EMPTY);
        let mut world = WORLD.lock();
        let place = world.place(this);
        let kind = data_type(&world, place);
        let trim = world.owner(place.owner).new && kind.is_some() || world.dom(place).kind(place.id) != Kind::Element;
        let value = if trim { text_of(&mut world, place) } else { world.dom(place).string(place.id) };
        drop(world);
        tell(convert(kind, &value)?, result)
    }
    fn set_typed(this: Face, value: Variant) {
        let bytes = value.bytes();
        let (kind, new) = {
            let mut world = WORLD.lock();
            let place = world.place(this);
            (data_type(&world, place), world.owner(place.owner).new)
        };
        let text = match (kind, bytes) {
            (Some("bin.base64"), Some(bytes)) => base64::encode(&bytes),
            (Some("bin.hex"), Some(bytes)) => base64::to_hex(&bytes),
            (Some("boolean"), None) => (if value.is_true().ok_or(FAILED)? { "1" } else { "0" }).into(),
            // MSXML 3 nimmt hier auch Null.
            (_, None) if value.direct().kind == 1 && !new => String::new(),
            (_, None) => value.text()?,
            _ => return Err(FAILED),
        };
        let mut world = WORLD.lock();
        let place = world.place(this);
        if world.dom(place).kind(place.id) == Kind::Document {
            return Err(wrong_kind(world.owner(place.owner).new));
        }
        world.change(place).set_text(place.id, &text);
        Ok(OK)
    }
    fn get_data_type(this: Face, result: *mut Variant) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        let result = need(result)?;
        match data_type(&world, place) {
            Some(kind) => tell(Variant::from_text(kind)?, result),
            None => tell(Variant::NULL, result).map(|_| NO),
        }
    }
    fn set_data_type(this: Face, kind: *const u16) {
        let kind = crate::values::text(kind);
        let mut world = WORLD.lock();
        let place = world.place(this);
        let new = world.owner(place.owner).new;
        if world.dom(place).kind(place.id) != Kind::Element {
            return Err(wrong_kind(new));
        }
        if !new {
            // MSXML 3 prüft gleich, ob der Inhalt dazu passt.
            let known = TYPES.iter().copied().find(|known| known.eq_ignore_ascii_case(&kind)).ok_or(FAILED)?;
            match convert(Some(known), &world.dom(place).string(place.id)) {
                Err(com::NOT_IMPLEMENTED) => {}
                value => value?.free(),
            }
        }
        let dom = world.change(place);
        match dom.find_qualified(place.id, "dt", DATA_TYPES) {
            Some(old) => dom.set_value(old, &kind),
            None => _ = dom.set_attribute(place.id, "dt:dt", DATA_TYPES, &kind),
        }
        Ok(OK)
    }
    fn write(this: Face, result: *mut *mut u16) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        let style = world.style(place);
        give(&world.dom(place).write(place.id, style), result)
    }
    fn select(this: Face, query: *const u16, result: *mut usize) {
        let query = lists::query(this, &crate::values::text(query))?;
        lists::give(this, lists::What::Query(query), result)
    }
    fn select_one(this: Face, query: *const u16, result: *mut usize) {
        tell(0, result)?;
        let query = lists::query(this, &crate::values::text(query))?;
        let mut world = WORLD.lock();
        let place = world.place(this);
        let found = query.nodes(world.dom(place), place.id).first().map(|&id| Place { id, ..place });
        give_face(&mut world, found, result)
    }
    fn parsed(_this: Face, result: *mut i16) {
        tell_truth(true, result)
    }
    fn space(this: Face, result: *mut *mut u16) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        let new = world.owner(place.owner).new;
        match world.dom(place).space(place.id) {
            // Für MSXML 3 haben Angaben zu Namensräumen einen leeren.
            XMLNS if !new => give("", result),
            space => give_some(Some(space).filter(|space| !space.is_empty()), result),
        }
    }
    fn prefix(this: Face, result: *mut *mut u16) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        if is_old_xmlns(&mut world, place) {
            return give("xmlns", result);
        }
        give_some(Some(xml::split(world.dom(place).name(place.id)).0).filter(|prefix| !prefix.is_empty()), result)
    }
    fn local(this: Face, result: *mut *mut u16) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        if is_old_xmlns(&mut world, place) {
            return give("", result);
        }
        give_some(Some(world.dom(place).local(place.id)).filter(|name| !name.is_empty()), result)
    }

    // ---- Elemente
    fn get_attribute(this: Face, name: *const u16, result: *mut Variant) {
        let name = crate::values::text(name);
        let result = need(result)?;
        result.write(Variant::NULL);
        check_name(&name)?;
        let mut world = WORLD.lock();
        let place = world.place(this);
        let dom = world.dom(place);
        match dom.find_attribute(place.id, &name) {
            Some(id) => tell(Variant::from_text(&dom.value(id))?, result),
            None => tell(Variant::NULL, result).map(|_| NO),
        }
    }
    fn set_attribute(this: Face, name: *const u16, value: Variant) {
        let (name, value) = (crate::values::text(name), value.text()?);
        check_name(&name)?;
        let mut world = WORLD.lock();
        let place = world.place(this);
        let space = if name == "xmlns" || name.starts_with("xmlns:") { XMLNS } else { "" };
        world.change(place).set_attribute(place.id, &name, space, &value);
        Ok(OK)
    }
    fn remove_attribute(this: Face, name: *const u16) {
        let name = crate::values::text(name);
        let mut world = WORLD.lock();
        let place = world.place(this);
        let Some(id) = world.dom(place).find_attribute(place.id, &name) else { return Ok(NO) };
        world.change(place).detach(id);
        Ok(OK)
    }
    fn get_attribute_node(this: Face, name: *const u16, result: *mut usize) {
        let name = crate::values::text(name);
        let mut world = WORLD.lock();
        let place = world.place(this);
        let found = world.dom(place).find_attribute(place.id, &name).map(|id| Place { id, ..place });
        give_face(&mut world, found, result)
    }
    /// Liefert das Attribut, das vorher so hieß.
    fn set_attribute_node(this: Face, attribute: usize, result: *mut usize) {
        let mut world = WORLD.lock();
        let (place, attribute) = (world.place(this), world.place(ours(attribute)?));
        let from = world.dom(attribute);
        if from.kind(attribute.id) != Kind::Attribute {
            return Err(INVALID);
        }
        if from.parent(attribute.id).is_some() {
            return Err(FAILED);
        }
        let attribute = world.adopt(attribute, place);
        let old = world.change(place).attach(place.id, attribute.id);
        if result.is_null() { Ok(OK) } else { give_face(&mut world, old.map(|id| Place { id, ..place }), result).map(|_| OK) }
    }
    fn remove_attribute_node(this: Face, attribute: usize, result: *mut usize) {
        let mut world = WORLD.lock();
        let (place, attribute) = (world.place(this), world.place(ours(attribute)?));
        if attribute.tree != place.tree || !world.dom(place).attributes(place.id).contains(&attribute.id) {
            return Err(INVALID);
        }
        world.change(place).detach(attribute.id);
        if result.is_null() { Ok(OK) } else { give_face(&mut world, Some(attribute), result) }
    }
    fn tags(this: Face, name: *const u16, result: *mut usize) {
        let name = crate::values::text(name);
        let (new, language) = {
            let mut world = WORLD.lock();
            let owner = world.place(this).owner;
            (world.owner(owner).new, world.owner(owner).language)
        };
        let what = if name == "*" || check_name(&name).is_ok() {
            lists::What::Tags(name)
        } else if new || language != Language::Pattern {
            return Err(FAILED);
        } else {
            // MSXML 3 nimmt hier auch ein Muster.
            lists::What::Query(lists::query(this, &alloc::format!(".//{name}"))?)
        };
        lists::give(this, what, result)
    }
    fn normalize(this: Face) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        world.change(place).normalize(place.id);
        Ok(OK)
    }

    // ---- Inhalt als Text
    fn data(this: Face, result: *mut *mut u16) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        give(&world.dom(place).value(place.id), result)
    }
    fn set_data(this: Face, value: *const u16) {
        let value = crate::values::text(value);
        let mut world = WORLD.lock();
        let place = world.place(this);
        world.change(place).set_value(place.id, &value);
        Ok(OK)
    }
    fn length(this: Face, result: *mut i32) {
        tell(units(this).len() as i32, result)
    }
    fn part(this: Face, at: i32, count: i32, result: *mut *mut u16) {
        let units = units(this);
        let (start, end) = range(&units, at, count)?;
        give(&String::from_utf16_lossy(&units[start..end]), result)
    }
    fn append_data(this: Face, more: *const u16) {
        let end = units(this).len() as i32;
        splice(this, end, 0, more)
    }
    fn insert_data(this: Face, at: i32, more: *const u16) {
        splice(this, at, 0, more)
    }
    fn delete_data(this: Face, at: i32, count: i32) {
        splice(this, at, count, NOWHERE)
    }
    fn replace_data(this: Face, at: i32, count: i32, more: *const u16) {
        splice(this, at, count, more)
    }
    fn split_text(this: Face, at: i32, result: *mut usize) {
        let result = need(result)?;
        result.write(0);
        let units = units(this);
        let (start, _) = range(&units, at, 0)?;
        if start == units.len() {
            return Ok(NO);
        }
        let mut world = WORLD.lock();
        let place = world.place(this);
        let dom = world.change(place);
        dom.set_value(place.id, &String::from_utf16_lossy(&units[..start]));
        let new = dom.create(dom.kind(place.id), "", "", &String::from_utf16_lossy(&units[start..]));
        if let Some(parent) = dom.parent(place.id) {
            let next = dom.position(place.id).and_then(|at| dom.children(parent).get(at + 1).copied());
            _ = dom.insert(parent, new, next);
        }
        give_face(&mut world, Some(Place { id: new, ..place }), result)
    }
}
unsafe fn units(this: *mut Face) -> Vec<u16> {
    let mut world = WORLD.lock();
    let place = world.place(this);
    world.dom(place).value(place.id).encode_utf16().collect()
}
/// Anfang und Ende. Zu viele Zeichen sind erlaubt, ein Anfang dahinter nicht.
fn range(units: &[u16], at: i32, count: i32) -> Result<(usize, usize), u32> {
    let (Ok(at), Ok(count)) = (usize::try_from(at), usize::try_from(count)) else { return Err(INVALID) };
    if at > units.len() { Err(INVALID) } else { Ok((at, at.saturating_add(count).min(units.len()))) }
}
unsafe fn splice(this: *mut Face, at: i32, count: i32, more: *const u16) -> Result<u32, u32> {
    let mut units = units(this);
    let (start, end) = range(&units, at, count)?;
    units.splice(start..end, crate::values::text(more).encode_utf16());
    let mut world = WORLD.lock();
    let place = world.place(this);
    world.change(place).set_value(place.id, &String::from_utf16_lossy(&units));
    Ok(OK)
}

/// Die 43 Methoden, mit denen jede Tabelle beginnt, und danach die eigenen
#[macro_export]
macro_rules! node_table {
    ($($own:expr),*) => {{
        use $crate::{faces, node};
        com::Table([faces::find as *const (), faces::hold as *const (), faces::release as *const (), faces::no_types as *const (), com::refuse::<4> as *const (), com::refuse::<6> as *const (),
            com::refuse::<9> as *const (), node::node_name as *const (), node::value as *const (), node::set_value as *const (), node::kind as *const (), node::parent as *const (),
            node::children as *const (), node::first as *const (), node::last as *const (), node::previous as *const (), node::next as *const (), node::attributes as *const (),
            node::insert_before as *const (), node::replace_child as *const (), node::remove_child as *const (), node::append as *const (), node::has_children as *const (),
            node::owner as *const (), node::clone_node as *const (), node::kind_text as *const (), node::text as *const (), node::set_text as *const (), node::specified as *const (),
            node::definition as *const (), node::typed as *const (), node::set_typed as *const (), node::get_data_type as *const (), node::set_data_type as *const (),
            node::write as *const (), com::refuse::<3> as *const (), node::select as *const (), node::select_one as *const (), node::parsed as *const (), node::space as *const (),
            node::prefix as *const (), node::local as *const (), node::TRANSFORM_TO, $($own as *const ()),*])
    }};
}
/// `transformNodeToObject` bekommt einen VARIANT als Wert. Bei 32 Bit sind das vier Worte, sonst ein Zeiger.
pub const TRANSFORM_TO: *const () = if size_of::<usize>() == 4 { refuse::<6> as *const () } else { refuse::<3> as *const () };

pub static PLAIN: Table<43> = node_table!();
pub static ELEMENT: Table<52> = node_table!(node_name, get_attribute, set_attribute, remove_attribute, get_attribute_node, set_attribute_node, remove_attribute_node, tags, normalize);
pub static ATTRIBUTE: Table<46> = node_table!(node_name, value, set_value);
pub static COMMENT: Table<51> = node_table!(data, set_data, length, part, append_data, insert_data, delete_data, replace_data);
pub static TEXT: Table<52> = node_table!(data, set_data, length, part, append_data, insert_data, delete_data, replace_data, split_text);
pub static INSTRUCTION: Table<46> = node_table!(node_name, data, set_data);
