// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Dokument selbst (`IXMLDOMDocument` bis `IXMLDOMDocument3`), der letzte Lesefehler und `IXMLDOMImplementation`
use crate::{faces::*, files, methods, node, values::*};
use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use com::{drop_count, guid, refuse, Guid, Table, FAILED, INVALID, NO, NOT_IMPLEMENTED, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use dom::{path::{self, Language}, Dom, Kind};
use xml::{Error, Options, Problem};

#[derive(Clone, Copy, PartialEq)]
pub enum Setting {
    Truth(bool),
    Number(i32),
}
pub fn defaults(new: bool) -> (Language, Vec<(&'static str, Setting)>) {
    use Setting::*;
    let mut all = vec![("ProhibitDTD", Truth(new)), ("ServerHTTPRequest", Truth(false)), ("MaxXMLSize", Number(0)), ("MaxElementDepth", Number(if new { 256 } else { 5000 })),
        ("AllowDocumentFunction", Truth(!new)), ("AllowXsltScript", Truth(!new)), ("ForcedResync", Truth(true))];
    if new {
        all.extend([("NewParser", Truth(false)), ("ResolveExternals", Truth(false)), ("MultipleErrorMessages", Truth(false)), ("NormalizeAttributeValues", Truth(false)),
            ("UseInlineSchema", Truth(false)), ("ValidateOnParse", Truth(false))]);
    }
    (if new { Language::Path } else { Language::Pattern }, all)
}

/// Warum das letzte Laden scheiterte. Leer, wenn es klappte.
#[derive(Clone, Default)]
pub struct Fault {
    pub code: u32,
    pub address: String,
    reason: &'static str,
    source: String,
    line: i32,
    column: i32,
    place: i32,
}
impl Fault {
    pub fn new(code: u32, address: &str, reason: &'static str) -> Self {
        Fault { code, address: address.into(), reason, ..Self::default() }
    }
    fn from_reader(error: Error, text: &str, address: &str) -> Self {
        let (code, reason) = explain(error.problem);
        let fault = Self::new(code, address, reason);
        if matches!(error.problem, Problem::NoRoot | Problem::Unclosed) {
            return fault;
        }
        let mut at = error.at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        let start = text[..at].rfind('\n').map_or(0, |end| end + 1);
        let units = |text: &str| text.encode_utf16().count() as i32;
        let source = text[start..].split(['\r', '\n']).next().unwrap_or("");
        let before = text[..at].strip_prefix('\u{feff}').unwrap_or(&text[..at]);
        Fault { source: source.trim_start_matches('\u{feff}').into(), line: text[..start].matches('\n').count() as i32 + 1, column: units(&text[start..at].replace('\u{feff}', "")) + 1, place: units(before), ..fault }
    }
}
/// Fehlernummern von MSXML und was sie bedeuten
fn explain(problem: Problem) -> (u32, &'static str) {
    use Problem::*;
    let (code, reason) = match problem {
        Equals => (0x501, "Hier fehlt ein Gleichheitszeichen."),
        Quote => (0x502, "Hier fehlt ein Anführungszeichen."),
        Comment => (0x503, "Der Kommentar ist falsch geschrieben."),
        NameStart => (0x504, "So darf ein Name nicht anfangen."),
        Name => (0x505, "Das Zeichen darf in einem Namen nicht vorkommen."),
        Less => (0x506, "In einem Attribut muss < als &lt; stehen."),
        Declaration => (0x507, "Die XML-Zeile am Anfang ist falsch geschrieben."),
        Character | Encoding => (0x508, "Der Text enthält ein ungültiges Zeichen."),
        Space => (0x509, "Hier fehlt ein Leerzeichen."),
        TagEnd => (0x50a, "Hier fehlt >."),
        Semicolon => (0x50d, "Hier fehlt ein Semikolon."),
        Digit => (0x50e, "Das Zeichen gehört nicht in diese Zahl."),
        Section => (0x511, "Der CDATA-Abschnitt ist falsch geschrieben."),
        Gap => (0x513, "Hier darf kein Leerzeichen stehen."),
        Colons => (0x51c, "Ein Name darf nur einen Doppelpunkt haben."),
        Number => (0x51f, "Dieses Zeichen gibt es in XML nicht."),
        DeclarationSpace => (0x520, "In der XML-Zeile am Anfang fehlt ein Leerzeichen."),
        Closing => (0x552, "Zu diesem Endtag ist kein Element offen."),
        Unclosed => (0x553, "Mindestens ein Element ist nicht geschlossen."),
        Twice => (0x554, "Dieses Attribut steht schon da."),
        SecondRoot => (0x555, "Außen darf nur ein Element stehen."),
        TopLevel => (0x556, "Außerhalb des äußersten Elements ist das nicht erlaubt."),
        DeclarationPlace => (0x557, "Die XML-Zeile muss ganz am Anfang stehen."),
        NoRoot => (0x558, "Das Dokument hat kein Element."),
        OpenEntity => (0x559, "Das Dokument endet mitten in einer Entität."),
        SectionEnd => (0x55c, "]]> ist im Text nicht erlaubt."),
        OpenInstruction => (0x55d, "Eine Anweisung ist nicht geschlossen."),
        OpenTag => (0x55e, "Ein Tag ist nicht geschlossen."),
        OpenClosing => (0x55f, "Ein Endtag ist nicht geschlossen."),
        OpenText => (0x560, "Ein Text in Anführungszeichen ist nicht geschlossen."),
        OpenComment => (0x561, "Ein Kommentar ist nicht geschlossen."),
        OpenLess => (0x562, "Das Dokument endet mitten in einem Tag."),
        OpenData => (0x564, "Ein CDATA-Abschnitt ist nicht geschlossen."),
        Markup => (0x565, "Nach <! steht etwas Unbekanntes."),
        Reserved => (0x568, "Dieser Name ist für XML selbst reserviert."),
        NoVersion => (0x569, "In der XML-Zeile am Anfang fehlt die Fassung."),
        DeclarationName => (0x56c, "Diese Angabe gehört nicht in die XML-Zeile am Anfang."),
        Mismatch => (0x56d, "Das Endtag passt nicht zum offenen Element."),
        Target => (0x576, "Eine Anweisung darf nicht so heißen."),
        Standalone => (0x579, "Bei standalone geht nur yes oder no."),
        Version => (0x57f, "Diese XML-Fassung wird nicht unterstützt."),
        Doctype => (0x584, "Dokumenttypen (DTD) werden nicht unterstützt."),
        Depth => (0x586, "Die Elemente sind zu tief verschachtelt."),
        Prefix => (0x01d, "Zu dieser Vorsilbe fehlt der Namensraum."),
        EmptySpace => (0x027, "Eine Vorsilbe braucht einen Namensraum."),
        Entity => (0x002, "Diese Entität ist nicht festgelegt."),
        Limit => return (com::NO_MEMORY, "Das Dokument ist zu groß."),
    };
    (0xc00c_e000 | code, reason)
}

/// Liest Text in das Dokument. Klappt es nicht, ist es danach leer, und der Grund steht in `parseError`.
pub unsafe fn read(this: *mut Face, text: &str, address: &str) -> bool {
    let options = {
        let mut world = WORLD.lock();
        let owner = world.place(this).owner;
        let owner = world.owner(owner);
        let deepest = owner.properties.iter().find_map(|&(name, value)| if let ("MaxElementDepth", Setting::Number(most)) = (name, value) { Some(most) } else { None });
        Options { keep: owner.keep, raw: true, deepest: deepest.filter(|&most| most > 0).map_or(usize::MAX, |most| most as usize) }
    };
    // Lesen kann dauern, so lange sollen andere weiterkommen.
    match Dom::read(text, &options) {
        Ok(dom) => {
            finish(this, dom, Fault::default(), address);
            true
        }
        Err(error) => {
            finish(this, Dom::new(), Fault::from_reader(error, text, address), address);
            false
        }
    }
}
pub unsafe fn finish(this: *mut Face, dom: Dom, fault: Fault, address: &str) {
    let mut world = WORLD.lock();
    let owner = world.place(this).owner;
    world.replace(owner, dom);
    let owner = world.owner(owner);
    owner.fault = fault;
    owner.address = address.into();
}
/// Knoten, der noch nirgends hängt
unsafe fn create(this: *mut Face, kind: Kind, name: &str, space: &str, value: &str, result: *mut usize) -> Result<u32, u32> {
    let result = need(result)?;
    let mut world = WORLD.lock();
    let place = world.place(this);
    let id = world.change(place).create(kind, name, space, value);
    give_face(&mut world, Some(Place { id, ..place }), result)
}
unsafe fn flag(this: *mut Face, which: impl FnOnce(&mut Owner) -> &mut bool, result: *mut i16) -> Result<u32, u32> {
    let mut world = WORLD.lock();
    let owner = world.place(this).owner;
    tell_truth(*which(world.owner(owner)), result)
}
unsafe fn set_flag(this: *mut Face, which: impl FnOnce(&mut Owner) -> &mut bool, value: i16) -> Result<u32, u32> {
    let mut world = WORLD.lock();
    let owner = world.place(this).owner;
    *which(world.owner(owner)) = value != 0;
    Ok(OK)
}

methods! {
    fn doctype(_this: Face, result: *mut usize) {
        tell(0, result).map(|_| NO)
    }
    fn implementation(_this: Face, result: *mut usize) {
        tell(Box::into_raw(Box::new(Small { table: (&raw const FEATURES).cast(), count: AtomicU32::new(1), kind: interface(0x8f), fault: Fault::default() })) as usize, need(result)?)
    }
    fn root(this: Face, result: *mut usize) {
        let mut world = WORLD.lock();
        let place = world.place(this);
        let found = world.dom(place).root().map(|id| Place { id, ..place });
        give_face(&mut world, found, result)
    }
    /// Ersetzt das äußerste Element oder setzt das erste.
    fn set_root(this: Face, element: usize) {
        let mut world = WORLD.lock();
        let (place, new) = (world.place(this), world.place(ours(element)?));
        if world.dom(new).kind(new.id) != Kind::Element {
            return Err(INVALID);
        }
        let old = world.dom(place).root();
        drop(world);
        let mut old_face = 0;
        if old.is_some() {
            root(this, &mut old_face);
        }
        let answer = match old_face {
            0 => node::append(this, element, core::ptr::null_mut()),
            old => node::replace_child(this, element, old, core::ptr::null_mut()),
        };
        if old_face != 0 {
            release(old_face as *mut Face);
        }
        Ok(answer)
    }
    fn create_element(this: Face, name: *const u16, result: *mut usize) {
        let name = text(name);
        node::check_name(&name)?;
        create(this, Kind::Element, &name, "", "", result)
    }
    fn create_fragment(this: Face, result: *mut usize) {
        create(this, Kind::Fragment, "", "", "", result)
    }
    fn create_text(this: Face, value: *const u16, result: *mut usize) {
        create(this, Kind::Text, "", "", &text(value), result)
    }
    fn create_comment(this: Face, value: *const u16, result: *mut usize) {
        let value = text(value);
        if value.contains("--") || value.ends_with('-') {
            return Err(INVALID);
        }
        create(this, Kind::Comment, "", "", &value, result)
    }
    fn create_data(this: Face, value: *const u16, result: *mut usize) {
        let value = text(value);
        if value.contains("]]>") {
            return Err(INVALID);
        }
        create(this, Kind::Data, "", "", &value, result)
    }
    fn create_instruction(this: Face, target: *const u16, value: *const u16, result: *mut usize) {
        let (target, value) = (text(target), text(value));
        node::check_name(&target)?;
        if value.contains("?>") {
            return Err(INVALID);
        }
        if target == "xml" {
            // Dieselben Regeln wie beim Lesen
            Dom::read(&format!("<?xml {value}?><a/>"), &Options { keep: false, raw: true, deepest: usize::MAX }).map_err(|error| explain(error.problem).0)?;
        }
        create(this, Kind::Instruction, &target, "", &value, result)
    }
    fn create_attribute(this: Face, name: *const u16, result: *mut usize) {
        let name = text(name);
        node::check_name(&name)?;
        create(this, Kind::Attribute, &name, space_of(&name), "", result)
    }
    fn create_reference(this: Face, name: *const u16, result: *mut usize) {
        let name = text(name);
        node::check_name(&name)?;
        create(this, Kind::Reference, &name, "", "", result)
    }
    fn create_node(this: Face, kind: Variant, name: *const u16, space: *const u16, result: *mut usize) {
        let (name, space) = (text(name), text(space));
        let named = match kind.direct() {
            Variant { kind: 8, value, .. } => text(value[0] as *const u16),
            _ => String::new(),
        };
        let all = [Kind::Element, Kind::Attribute, Kind::Text, Kind::Data, Kind::Reference, Kind::Instruction, Kind::Comment, Kind::Fragment];
        let number = kind.integer();
        let kind = all.into_iter().find(|&kind| number == Some(kind as i32) || kind.text() == named).ok_or(INVALID)?;
        if matches!(kind, Kind::Element | Kind::Attribute | Kind::Reference | Kind::Instruction) {
            node::check_name(&name)?;
        }
        if !matches!(kind, Kind::Element | Kind::Attribute) {
            return create(this, kind, if matches!(kind, Kind::Reference | Kind::Instruction) { &name } else { "" }, "", "", result);
        }
        let prefix = xml::split(&name).0;
        if !prefix.is_empty() && space.is_empty() && !matches!(prefix, "xml" | "xmlns") {
            return Err(FAILED);
        }
        let space = match &*space {
            "" if name == "xmlns" && !is_new(this) => "xmlns",
            "" => space_of(&name),
            space => space,
        };
        create(this, kind, &name, space, "", result)
    }
    fn from_id(_this: Face, _id: *const u16, result: *mut usize) {
        tell(0, result).map(|_| NO)
    }
    fn load(this: Face, source: Variant, result: *mut i16) {
        if !result.is_null() {
            result.write(0);
        }
        let good = files::load(this, source)?;
        if !result.is_null() {
            tell_truth(good, result)?;
        }
        Ok(if good { OK } else { NO })
    }
    fn state(_this: Face, result: *mut i32) {
        tell(4, result)
    }
    fn fault(this: Face, result: *mut usize) {
        let mut world = WORLD.lock();
        let owner = world.place(this).owner;
        give_fault(world.owner(owner).fault.clone(), result)
    }
    fn address(this: Face, result: *mut *mut u16) {
        let mut world = WORLD.lock();
        let owner = world.place(this).owner;
        give_some(Some(&*world.owner(owner).address).filter(|address| !address.is_empty()), result)
    }
    fn asynchronous(this: Face, result: *mut i16) {
        flag(this, |owner| &mut owner.asynchronous, result)
    }
    fn set_asynchronous(this: Face, value: i16) {
        set_flag(this, |owner| &mut owner.asynchronous, value)
    }
    fn abort(_this: Face) {
        Ok(OK)
    }
    fn load_text(this: Face, value: *const u16, result: *mut i16) {
        let good = read(this, &text(value), "");
        if !result.is_null() {
            tell_truth(good, result)?;
        }
        Ok(if good { OK } else { NO })
    }
    fn save(this: Face, target: Variant) {
        files::save(this, target)
    }
    fn validates(this: Face, result: *mut i16) {
        flag(this, |owner| &mut owner.validate, result)
    }
    fn set_validates(this: Face, value: i16) {
        set_flag(this, |owner| &mut owner.validate, value)
    }
    fn resolves(this: Face, result: *mut i16) {
        flag(this, |owner| &mut owner.resolve, result)
    }
    fn set_resolves(this: Face, value: i16) {
        set_flag(this, |owner| &mut owner.resolve, value)
    }
    fn keeps(this: Face, result: *mut i16) {
        flag(this, |owner| &mut owner.keep, result)
    }
    fn set_keeps(this: Face, value: i16) {
        set_flag(this, |owner| &mut owner.keep, value)
    }
    /// Ein Schema gibt es nie, also ist auch nichts geprüft.
    fn validate(_this: Face, result: *mut usize) {
        give_fault(Fault::new(0xc00c_e224, "", "Zu diesem Dokument gibt es kein Schema."), result).map(|_| NO)
    }
    fn set_property(this: Face, name: *const u16, value: Variant) {
        let name = text(name);
        let mut world = WORLD.lock();
        let owner = world.place(this).owner;
        let owner = world.owner(owner);
        match &*name {
            "SelectionLanguage" => {
                owner.language = match &*value.text()? {
                    "XPath" => Language::Path,
                    "XSLPattern" if !owner.new => Language::Pattern,
                    _ => return Err(FAILED),
                };
            }
            "SelectionNamespaces" => {
                let value = value.text()?;
                let spaces = path::spaces(&value);
                // Der Text gilt auch dann als gesetzt, wenn er nicht stimmt.
                owner.spaces_text = value;
                owner.spaces = spaces.ok_or(FAILED)?;
            }
            _ => {
                let (_, setting) = owner.properties.iter_mut().find(|known| known.0 == name).ok_or(FAILED)?;
                *setting = match setting {
                    Setting::Truth(_) => Setting::Truth(value.is_true().ok_or(FAILED)?),
                    Setting::Number(_) => Setting::Number(value.integer().filter(|&number| number >= 0).ok_or(FAILED)?),
                };
            }
        }
        Ok(OK)
    }
    fn property(this: Face, name: *const u16, result: *mut Variant) {
        let (name, result) = (text(name), need(result)?);
        result.write(Variant::EMPTY);
        let mut world = WORLD.lock();
        let owner = world.place(this).owner;
        let owner = world.owner(owner);
        result.write(match &*name {
            "SelectionLanguage" => Variant::from_text(if owner.language == Language::Path { "XPath" } else { "XSLPattern" })?,
            "SelectionNamespaces" => Variant::from_text(&owner.spaces_text)?,
            _ => match owner.properties.iter().find(|known| known.0 == name).ok_or(FAILED)?.1 {
                Setting::Truth(value) => Variant::truth(value),
                Setting::Number(value) => Variant::number(value),
            },
        });
        Ok(OK)
    }
    /// Kopie eines Knotens aus einem anderen Dokument, die noch nirgends hängt
    fn import(this: Face, node: usize, deep: i16, result: *mut usize) {
        let result = need(result)?;
        let mut copy = 0;
        let from = ours(node)?;
        if world_kind(from) == Kind::Document {
            return Err(INVALID);
        }
        let answer = node::clone_node(from, deep, &mut copy);
        if copy == 0 {
            return Err(answer);
        }
        let mut world = WORLD.lock();
        let (place, from) = (world.place(this), world.place(copy as *const Face));
        world.adopt(from, place);
        result.write(copy);
        Ok(OK)
    }
}
unsafe fn is_new(face: *mut Face) -> bool {
    let mut world = WORLD.lock();
    let owner = world.place(face).owner;
    world.owner(owner).new
}
unsafe fn world_kind(face: *mut Face) -> Kind {
    let mut world = WORLD.lock();
    let place = world.place(face);
    world.dom(place).kind(place.id)
}
/// Namensraum, der sich schon aus dem Namen ergibt
fn space_of(name: &str) -> &'static str {
    match name.split_once(':').map_or(name, |parts| parts.0) {
        "xmlns" => dom::XMLNS,
        "xml" if name.contains(':') => dom::XML,
        _ => "",
    }
}
/// Ereignisse gibt es nicht. Keins haben zu wollen, geht.
unsafe extern "system" fn set_event(_this: usize, handler: Variant) -> u32 {
    if handler.is_nothing() || handler.object().is_none() && matches!(handler.direct().kind, 9 | 13) { OK } else { NOT_IMPLEMENTED }
}
unsafe extern "system" fn no_schemas(_this: usize, result: *mut Variant) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(Variant::NULL);
    NO
}
unsafe extern "system" fn set_schemas(_this: usize, schemas: Variant) -> u32 {
    if schemas.is_nothing() { OK } else { NOT_IMPLEMENTED }
}

pub static TABLE: Table<84> = crate::node_table!(doctype, implementation, root, set_root, create_element, create_fragment, create_text, create_comment, create_data, create_instruction, create_attribute,
    create_reference, node::tags, create_node, from_id, load, state, fault, address, asynchronous, set_asynchronous, abort, load_text, save, validates, set_validates, resolves, set_resolves, keeps, set_keeps,
    set_event, set_event, set_event, refuse::<2>, no_schemas, set_schemas, validate, set_property, property, refuse::<3>, import);

/// Kleine Objekte ohne Bezug zu einem Knoten: ein Lesefehler, oder die Auskunft, was es alles gibt
#[repr(C)]
pub struct Small {
    table: *const (),
    count: AtomicU32,
    kind: Guid,
    fault: Fault,
}
impl Small {
    /// Ohne Fehler gibt es auch keine Stelle.
    unsafe fn position(&self, value: i32, result: *mut i32) -> Result<u32, u32> {
        tell(value, result).map(|_| if self.fault.code == 0 { NO } else { OK })
    }
}
const FAULT: Guid = guid(0x3efa_a426, 0x272f, 0x11d2, [0x83, 0x6f, 0, 0, 0xf8, 0x7a, 0x77, 0x82]);
unsafe fn give_fault(fault: Fault, result: *mut usize) -> Result<u32, u32> {
    tell(Box::into_raw(Box::new(Small { table: (&raw const FAULTS).cast(), count: AtomicU32::new(1), kind: FAULT, fault })) as usize, need(result)?)
}
unsafe extern "system" fn small_find(this: *mut Small, kind: *const Guid, result: *mut usize) -> u32 {
    if kind.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    let known = [UNKNOWN, DISPATCH, (*this).kind].contains(&*kind);
    result.write(if known { this as usize } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    small_hold(this);
    OK
}
unsafe extern "system" fn small_hold(this: *mut Small) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn small_release(this: *mut Small) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
methods! {
    fn fault_code(this: Small, result: *mut i32) {
        let code = (*this).fault.code;
        tell(code as i32, result)?;
        Ok(if code == 0 { NO } else { OK })
    }
    fn fault_address(this: Small, result: *mut *mut u16) {
        give_some(Some(&*(*this).fault.address).filter(|text| !text.is_empty()), result)
    }
    fn fault_reason(this: Small, result: *mut *mut u16) {
        let reason = (*this).fault.reason;
        // Windows hängt an jeden Grund einen Umbruch.
        give_some(Some(format!("{reason}\r\n")).filter(|_| !reason.is_empty()).as_deref(), result)
    }
    fn fault_source(this: Small, result: *mut *mut u16) {
        give_some(Some(&*(*this).fault.source).filter(|text| !text.is_empty()), result)
    }
    fn fault_line(this: Small, result: *mut i32) {
        (*this).position((*this).fault.line, result)
    }
    fn fault_column(this: Small, result: *mut i32) {
        (*this).position((*this).fault.column, result)
    }
    fn fault_place(this: Small, result: *mut i32) {
        (*this).position((*this).fault.place, result)
    }
    fn has_feature(_this: Small, name: *const u16, version: *const u16, result: *mut i16) {
        let (name, version) = (text(name).to_ascii_uppercase(), text(version));
        tell_truth(matches!((&*name, &*version), ("XML" | "DOM" | "MS-DOM", "1.0") | ("MS-DOM", "2.0")), result)
    }
}
static FAULTS: Table<14> = Table([small_find as *const (), small_hold as *const (), small_release as *const (), no_types as *const (), refuse::<4> as *const (), refuse::<6> as *const (), refuse::<9> as *const (),
    fault_code as *const (), fault_address as *const (), fault_reason as *const (), fault_source as *const (), fault_line as *const (), fault_column as *const (), fault_place as *const ()]);
static FEATURES: Table<8> = Table([small_find as *const (), small_hold as *const (), small_release as *const (), no_types as *const (), refuse::<4> as *const (), refuse::<6> as *const (), refuse::<9> as *const (),
    has_feature as *const ()]);
