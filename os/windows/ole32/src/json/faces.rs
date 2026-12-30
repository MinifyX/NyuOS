// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Schnittstellen dazu. Was bei einem Fehler im Ergebnis steht, ist gemessen: mal 0, mal bleibt es, wie es war.
use super::*;

const FACTORY: Guid = guid(0x35, 0, 0, SYSTEM);
pub const VALUE: Guid = guid(0xa321_9ecb, 0xf0b3, 0x4dcd, [0xbe, 0xee, 0x19, 0xd4, 0x8c, 0xd3, 0xed, 0x1e]);
const VALUE_STATICS: Guid = guid(0x5f6b_544a, 0x2f53, 0x48e1, [0x91, 0xa3, 0xf7, 0x8b, 0x50, 0xa6, 0x34, 0x5c]);
const VALUE_STATICS_2: Guid = guid(0x1d9e_cbe4, 0x3fe8, 0x4335, [0x83, 0x92, 0x93, 0xd8, 0xe3, 0x68, 0x65, 0xf0]);
pub const OBJECT: Guid = guid(0x064e_24dd, 0x29c2, 0x4f83, [0x9a, 0xc1, 0x9e, 0xe1, 0x15, 0x78, 0xbe, 0xb3]);
const OBJECT_STATICS: Guid = guid(0x2289_f159, 0x54de, 0x45d8, [0xab, 0xcc, 0x22, 0x60, 0x3f, 0xa0, 0x66, 0xa0]);
pub const DEFAULTS: Guid = guid(0xd960_d2a2, 0xb7f0, 0x4f00, [0x8e, 0x44, 0xd8, 0x2c, 0xf4, 0x15, 0xea, 0x13]);
pub const ARRAY: Guid = guid(0x08c1_ddb6, 0x0cbd, 0x4a9a, [0xb5, 0xd3, 0x2f, 0x85, 0x2d, 0xc3, 0x7e, 0x81]);
const ARRAY_STATICS: Guid = guid(0xdb14_34a9, 0xe164, 0x499f, [0x93, 0xe2, 0x8a, 0x8f, 0x49, 0xbb, 0x90, 0xba]);
const ERROR_STATICS: Guid = guid(0x4040_30da, 0x87d0, 0x436c, [0x83, 0xab, 0xfc, 0x7b, 0x12, 0xc0, 0xcc, 0x26]);
pub const STRINGABLE: Guid = guid(0x9636_9f54, 0x8eb6, 0x48f0, [0xab, 0xce, 0xc1, 0xb2, 0x11, 0xe6, 0x27, 0xc3]);
/// `IMap`, `IMapView`, `IIterable`, `IIterator` und `IKeyValuePair` für Text und `IJsonValue`
pub const MAP: Guid = guid(0xc9d9_a725, 0x786b, 0x5113, [0xb4, 0xb7, 0x9b, 0x61, 0x76, 0x4c, 0x22, 0x0b]);
const MAP_VIEW: Guid = guid(0xeecd_690c, 0x1ff3, 0x529f, [0x92, 0x3f, 0x9b, 0x1c, 0x31, 0xfd, 0x3d, 0x0f]);
pub const PAIRS: Guid = guid(0xdfab_b6e1, 0x0411, 0x5a8f, [0xaa, 0x87, 0x35, 0x4e, 0x71, 0x10, 0xf0, 0x99]);
const EACH_PAIR: Guid = guid(0xf948_eac5, 0x33eb, 0x50f5, [0xb5, 0xaf, 0xe7, 0xce, 0xcf, 0x0e, 0x45, 0x01]);
const PAIR: Guid = guid(0x4dee_cc89, 0xb0b8, 0x5ee8, [0xa5, 0x1d, 0x1c, 0x25, 0xad, 0x9a, 0x5b, 0x01]);
/// `IVector`, `IVectorView`, `IIterable` und `IIterator` für `IJsonValue`
pub const LIST: Guid = guid(0xd446_62bc, 0xdce3, 0x59a8, [0x92, 0x72, 0x4b, 0x21, 0x0f, 0x33, 0x90, 0x8b]);
const LIST_VIEW: Guid = guid(0xcffa_bb0f, 0x6bc4, 0x5ff6, [0x9b, 0x9e, 0x7a, 0x9d, 0xf6, 0xc6, 0x87, 0xc8]);
pub const ITEMS: Guid = guid(0xcb04_92b6, 0x4113, 0x55cf, [0xb2, 0xc5, 0x99, 0xeb, 0x42, 0x8b, 0xa4, 0x93]);
const EACH_ITEM: Guid = guid(0x189e_b512, 0x5a20, 0x5ec6, [0x98, 0x66, 0x60, 0xaf, 0x96, 0xf0, 0xd2, 0x3b]);

pub static VALUE_TABLE: Table<13> = inspectable!(kind, stringify, as_text, as_number, as_truth, as_array, as_object);
pub static TEXT_TABLE: Table<7> = inspectable!(stringify);
pub static OBJECT_TABLE: Table<13> = inspectable!(named_value, set_named, named::<12, Word>, named::<11, Word>, named::<8, Word>, named::<9, f64>, named::<10, u8>);
pub static DEFAULTS_TABLE: Table<12> = inspectable!(value_or, object_or::<12>, text_or, object_or::<11>, number_or, truth_or);
pub static MAP_TABLE: Table<13> = inspectable!(lookup, map_size, has_key, map_view, insert, remove_key, clear_map);
pub static PAIRS_TABLE: Table<7> = inspectable!(pairs);
pub static ARRAY_TABLE: Table<11> = inspectable!(at::<12, Word>, at::<11, Word>, at::<8, Word>, at::<9, f64>, at::<10, u8>);
pub static LIST_TABLE: Table<18> = inspectable!(get_at, list_size, list_view, index_of, set_at, insert_at, remove_at, append, remove_last, clear_list, get_many, replace_all);
pub static ITEMS_TABLE: Table<7> = inspectable!(items);

/// Gehört dieser `IJsonValue` zu einer unserer Klassen?
pub unsafe fn is_own(value: u64) -> bool {
    (value as *const *const ()).read() == table(&VALUE_TABLE)
}
/// Die Schnittstelle `at` desselben Objekts, mit einer eigenen Bindung
unsafe fn face_of(head: &Head, at: usize) -> Held {
    Held::new(head.face(at))
}
unsafe fn put<T>(place: *mut T, value: T) -> u32 {
    if place.is_null() {
        return NULL_POINTER;
    }
    place.write(value);
    OK
}
unsafe fn put_text(place: *mut *mut Header, text: &[u16]) -> u32 {
    if place.is_null() { NULL_POINTER } else { build(&[text], place) }
}

// `IJsonValue` und `IStringable`
unsafe extern "system" fn kind(this: *const Face, result: *mut u32) -> u32 {
    put(result, match seen(this) {
        Seen::Null => 0,
        Seen::Truth(_) => 1,
        Seen::Number(_) => 2,
        Seen::Text(_) => 3,
        Seen::Array(_) => 4,
        Seen::Object(_) => 5,
    })
}
unsafe extern "system" fn stringify(this: *const Face, result: *mut *mut Header) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    match write::write(this) {
        Ok(text) => put_text(result, &text),
        Err(error) => error,
    }
}
unsafe extern "system" fn as_text(this: *const Face, result: *mut *mut Header) -> u32 {
    if let Seen::Text(text) = seen(this) { put_text(result, text) } else { BAD_CALL }
}
unsafe extern "system" fn as_number(this: *const Face, result: *mut f64) -> u32 {
    if let Seen::Number(number) = seen(this) { put(result, number) } else { BAD_CALL }
}
unsafe extern "system" fn as_truth(this: *const Face, result: *mut u8) -> u32 {
    if let Seen::Truth(truth) = seen(this) { put(result, truth) } else { BAD_CALL }
}
unsafe extern "system" fn as_array(this: *const Face, result: *mut Word) -> u32 {
    match seen(this) {
        Seen::Array(_) if result.is_null() => NULL_POINTER,
        Seen::Array(array) => face_of(&array.store.head, 0).give(result),
        _ => BAD_CALL,
    }
}
unsafe extern "system" fn as_object(this: *const Face, result: *mut Word) -> u32 {
    match seen(this) {
        Seen::Object(_) if result.is_null() => NULL_POINTER,
        Seen::Object(object) => face_of(&object.store.head, 0).give(result),
        _ => BAD_CALL,
    }
}
/// Fragt einen Wert mit einer der fünf Fragen nach dem Inhalt. Auch das Programm darf eigene Werte einsetzen.
unsafe fn ask<T>(value: &Held, number: usize, result: *mut T) -> u32 {
    bridge::call!(address(value.0, number); unsafe extern "system" fn(u64, *mut T) -> u32; value.0, result)
}

// `IJsonObject`
unsafe extern "system" fn named_value(this: *const Face, name: *const Header, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    (*owner::<Object>(this)).get(text(name)).map_or(NOT_FOUND, |found| found.give(result))
}
/// Ohne Wert verschwindet der Eintrag.
unsafe extern "system" fn set_named(this: *const Face, name: *const Header, value: Word) -> u32 {
    let object = &*owner::<Object>(this);
    drop(if value == 0 { object.remove(text(name)) } else { object.set(text(name), Held::new(client::sign(value))) });
    OK
}
unsafe extern "system" fn named<const NUMBER: usize, T>(this: *const Face, name: *const Header, result: *mut T) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    (*owner::<Object>(this)).get(text(name)).map_or(NOT_FOUND, |found| ask(&found, NUMBER, result))
}

// `IJsonObjectWithDefaultValues`: Der Ersatz gilt nur, wenn es den Namen nicht gibt, nicht bei der falschen Art.
unsafe extern "system" fn value_or(this: *const Face, name: *const Header, other: Word, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    (*owner::<Object>(this)).get(text(name)).unwrap_or_else(|| Held::new(client::sign(other))).give(result)
}
unsafe extern "system" fn object_or<const NUMBER: usize>(this: *const Face, name: *const Header, other: Word, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    match (*owner::<Object>(this)).get(text(name)) {
        Some(found) => ask(&found, NUMBER, result),
        None => Held::new(client::sign(other)).give(result),
    }
}
unsafe extern "system" fn text_or(this: *const Face, name: *const Header, other: *const Header, result: *mut *mut Header) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    match (*owner::<Object>(this)).get(text(name)) {
        Some(found) => ask(&found, 8, result.cast::<Word>()),
        None => put_text(result, text(other)),
    }
}
unsafe extern "system" fn number_or(this: *const Face, name: *const Header, other: f64, result: *mut f64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    (*owner::<Object>(this)).get(text(name)).map_or_else(|| put(result, other), |found| ask(&found, 9, result))
}
unsafe extern "system" fn truth_or(this: *const Face, name: *const Header, other: u8, result: *mut u8) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    (*owner::<Object>(this)).get(text(name)).map_or_else(|| put(result, other), |found| ask(&found, 10, result))
}

// `IMap`
unsafe fn find_in(object: &Object, name: *const Header, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    object.get(text(name)).map_or(BOUNDS, |found| found.give(result))
}
unsafe extern "system" fn lookup(this: *const Face, name: *const Header, result: *mut Word) -> u32 {
    find_in(&*owner(this), name, result)
}
unsafe extern "system" fn map_size(this: *const Face, result: *mut u32) -> u32 {
    put(result, (*owner::<Object>(this)).map.lock().order.len() as u32)
}
unsafe extern "system" fn has_key(this: *const Face, name: *const Header, result: *mut u8) -> u32 {
    put(result, (*owner::<Object>(this)).map.lock().names.contains_key(text(name)).into())
}
unsafe extern "system" fn insert(this: *const Face, name: *const Header, value: Word, replaced: *mut u8) -> u32 {
    if value == 0 {
        return INVALID_ARGUMENT;
    }
    if replaced.is_null() {
        return NULL_POINTER;
    }
    let old = (*owner::<Object>(this)).set(text(name), Held::new(client::sign(value)));
    put(replaced, old.is_some().into())
}
/// Auch wenn es den Namen nicht gibt, ist das kein Fehler.
unsafe extern "system" fn remove_key(this: *const Face, name: *const Header) -> u32 {
    drop((*owner::<Object>(this)).remove(text(name)));
    OK
}
unsafe extern "system" fn clear_map(this: *const Face) -> u32 {
    (*owner::<Object>(this)).clear();
    OK
}

// `IJsonArray`
unsafe extern "system" fn at<const NUMBER: usize, T>(this: *const Face, at: u32, result: *mut T) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    (*owner::<Array>(this)).get(at).map_or(BOUNDS, |found| ask(&found, NUMBER, result))
}

// `IVector`
unsafe fn get_from(array: &Array, at: u32, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    array.get(at).map_or(BOUNDS, |found| found.give(result))
}
unsafe extern "system" fn get_at(this: *const Face, at: u32, result: *mut Word) -> u32 {
    get_from(&*owner(this), at, result)
}
unsafe extern "system" fn list_size(this: *const Face, result: *mut u32) -> u32 {
    put(result, (*owner::<Array>(this)).list.lock().len() as u32)
}
/// Sucht dasselbe Objekt, nicht den gleichen Inhalt.
unsafe fn search(array: &Array, value: Word, at: *mut u32, found: *mut u8) -> u32 {
    if value == 0 {
        return INVALID_ARGUMENT;
    }
    if at.is_null() || found.is_null() {
        return NULL_POINTER;
    }
    let place = array.list.lock().iter().position(|entry| entry.0 == client::sign(value));
    at.write(place.unwrap_or(0) as u32);
    put(found, place.is_some().into())
}
unsafe extern "system" fn index_of(this: *const Face, value: Word, at: *mut u32, found: *mut u8) -> u32 {
    search(&*owner(this), value, at, found)
}
/// Ändert die Liste. Was dabei herausfällt, wird erst ohne die Sperre freigegeben.
unsafe fn edit<T>(this: *const Face, fits: impl FnOnce(usize) -> bool, work: impl FnOnce(&mut Vec<Held>) -> T) -> u32 {
    let array = &*owner::<Array>(this);
    let old = {
        let mut list = array.list.lock();
        if !fits(list.len()) {
            return BOUNDS;
        }
        array.store.change();
        work(&mut list)
    };
    drop(old);
    OK
}
unsafe extern "system" fn set_at(this: *const Face, at: u32, value: Word) -> u32 {
    if value == 0 {
        return INVALID_ARGUMENT;
    }
    let value = Held::new(client::sign(value));
    edit(this, |length| (at as usize) < length, |list| core::mem::replace(&mut list[at as usize], value))
}
unsafe extern "system" fn insert_at(this: *const Face, at: u32, value: Word) -> u32 {
    if value == 0 {
        return INVALID_ARGUMENT;
    }
    let value = Held::new(client::sign(value));
    edit(this, |length| at as usize <= length, |list| list.insert(at as usize, value))
}
unsafe extern "system" fn remove_at(this: *const Face, at: u32) -> u32 {
    edit(this, |length| (at as usize) < length, |list| list.remove(at as usize))
}
unsafe extern "system" fn append(this: *const Face, value: Word) -> u32 {
    if value == 0 {
        return INVALID_ARGUMENT;
    }
    let value = Held::new(client::sign(value));
    edit(this, |_| true, |list| list.push(value))
}
unsafe extern "system" fn remove_last(this: *const Face) -> u32 {
    edit(this, |length| length != 0, Vec::pop)
}
unsafe extern "system" fn clear_list(this: *const Face) -> u32 {
    edit(this, |_| true, take)
}
unsafe extern "system" fn replace_all(this: *const Face, count: u32, values: *const Word) -> u32 {
    if values.is_null() && count != 0 {
        return NULL_POINTER;
    }
    let new: Vec<Word> = (0..count as usize).map(|at| values.add(at).read()).collect();
    if new.contains(&0) {
        return INVALID_ARGUMENT;
    }
    let new: Vec<Held> = new.into_iter().map(|value| Held::new(client::sign(value))).collect();
    edit(this, |_| true, |list| core::mem::replace(list, new))
}
unsafe fn many_from(array: &Array, start: u32, room: u32, places: *mut Word, count: *mut u32) -> u32 {
    if count.is_null() || places.is_null() && room != 0 {
        return NULL_POINTER;
    }
    count.write(0);
    let all = array.all();
    let Some(rest) = all.get(start as usize..) else { return BOUNDS };
    let given = rest.iter().take(room as usize).cloned().enumerate().map(|(at, value)| value.give(places.add(at))).count();
    put(count, given as u32)
}
unsafe extern "system" fn get_many(this: *const Face, start: u32, room: u32, places: *mut Word, count: *mut u32) -> u32 {
    many_from(&*owner(this), start, room, places, count)
}

/// Eine Ansicht zum Lesen. Sobald sich das Original ändert, antwortet sie nur noch mit `CHANGED`.
#[repr(C)]
struct View {
    head: Head,
    /// Erste Schnittstelle des Objekts oder der Liste
    from: Held,
    version: u32,
}
static MAP_VIEW_TABLE: Table<10> = inspectable!(view_lookup, view_map_size, view_has_key, split);
static VIEW_PAIRS_TABLE: Table<7> = inspectable!(view_each);
static LIST_VIEW_TABLE: Table<10> = inspectable!(view_get_at, view_list_size, view_index_of, view_get_many);
static MAP_VIEW_CLASS: Class = Class {
    name: "Windows.Foundation.Collections.IMapView`2<String, Windows.Data.Json.IJsonValue>",
    kinds: &[(MAP_VIEW, 0), (WEAK_SOURCE, 1), (PAIRS, 2)],
    modern: true,
    free: free::<View>,
};
static LIST_VIEW_CLASS: Class = Class {
    name: "Windows.Foundation.Collections.IVectorView`1<Windows.Data.Json.IJsonValue>",
    kinds: &[(LIST_VIEW, 0), (ITEMS, 1), (WEAK_SOURCE, 2)],
    modern: true,
    free: free::<View>,
};
unsafe fn view(store: &Store, head: Head, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let made = View { head, from: face_of(&store.head, 0), version: store.version.load(SeqCst) };
    Held(Box::leak(Box::new(made)).head.face(0)).give(result)
}
unsafe extern "system" fn map_view(this: *const Face, result: *mut Word) -> u32 {
    view(&*owner(this), Head::new(&MAP_VIEW_CLASS, [table(&MAP_VIEW_TABLE), table(&SOURCE_TABLE), table(&VIEW_PAIRS_TABLE)]), result)
}
unsafe extern "system" fn list_view(this: *const Face, result: *mut Word) -> u32 {
    view(&*owner(this), Head::new(&LIST_VIEW_CLASS, [table(&LIST_VIEW_TABLE), table(&VIEW_PAIRS_TABLE), table(&SOURCE_TABLE)]), result)
}
/// Das Original, solange es noch so ist wie am Anfang
unsafe fn same<'a, T>(from: &Held, version: u32) -> Option<&'a T> {
    let this = from.0 as *const Face;
    ((*owner::<Store>(this)).version.load(SeqCst) == version).then(|| &*owner::<T>(this))
}
unsafe fn original<'a, T>(this: *const Face) -> Option<&'a T> {
    let view = &*owner::<View>(this);
    same(&view.from, view.version)
}
/// Bei einem Fehler steht im Ergebnis 0.
unsafe fn emptied<T: Default>(place: *mut T) -> u32 {
    let answer = put(place, T::default());
    if answer == OK { CHANGED } else { answer }
}
unsafe extern "system" fn view_lookup(this: *const Face, name: *const Header, result: *mut Word) -> u32 {
    original(this).map_or_else(|| emptied(result), |object| find_in(object, name, result))
}
unsafe extern "system" fn view_map_size(this: *const Face, result: *mut u32) -> u32 {
    original::<Object>(this).map_or(CHANGED, |object| put(result, object.map.lock().order.len() as u32))
}
unsafe extern "system" fn view_has_key(this: *const Face, name: *const Header, result: *mut u8) -> u32 {
    original::<Object>(this).map_or_else(|| emptied(result), |object| put(result, object.map.lock().names.contains_key(text(name)).into()))
}
/// Geteilt wird nie, das darf eine Ansicht so entscheiden.
unsafe extern "system" fn split(this: *const Face, first: *mut Word, second: *mut Word) -> u32 {
    if first.is_null() || second.is_null() {
        return NULL_POINTER;
    }
    first.write(0);
    second.write(0);
    if original::<Object>(this).is_some() { OK } else { CHANGED }
}
unsafe extern "system" fn view_get_at(this: *const Face, at: u32, result: *mut Word) -> u32 {
    original(this).map_or_else(|| emptied(result), |array| get_from(array, at, result))
}
unsafe extern "system" fn view_list_size(this: *const Face, result: *mut u32) -> u32 {
    original::<Array>(this).map_or_else(|| emptied(result), |array| put(result, array.list.lock().len() as u32))
}
unsafe extern "system" fn view_index_of(this: *const Face, value: Word, at: *mut u32, found: *mut u8) -> u32 {
    original(this).map_or(CHANGED, |array| search(array, value, at, found))
}
unsafe extern "system" fn view_get_many(this: *const Face, start: u32, room: u32, places: *mut Word, count: *mut u32) -> u32 {
    original(this).map_or_else(|| emptied(count), |array| many_from(array, start, room, places, count))
}

/// Der Reihe nach durch ein Objekt oder eine Liste
#[repr(C)]
struct Each {
    head: Head,
    from: Held,
    version: u32,
    /// Bei einer Liste ohne Namen
    all: Vec<(Option<Vec<u16>>, Held)>,
    at: Mutex<usize>,
}
#[repr(C)]
struct Pair {
    head: Head,
    name: Vec<u16>,
    value: Held,
}
static EACH_TABLE: Table<10> = inspectable!(current, has_current, move_next, each_many);
static PAIR_TABLE: Table<8> = inspectable!(pair_name, pair_value);
static EACH_PAIR_CLASS: Class = Class {
    name: "Windows.Foundation.Collections.IIterator`1<Windows.Foundation.Collections.IKeyValuePair`2<String, Windows.Data.Json.IJsonValue>>",
    kinds: &[(EACH_PAIR, 0), (WEAK_SOURCE, 1)],
    modern: true,
    free: free::<Each>,
};
static EACH_ITEM_CLASS: Class =
    Class { name: "Windows.Foundation.Collections.IIterator`1<Windows.Data.Json.IJsonValue>", kinds: &[(EACH_ITEM, 0), (WEAK_SOURCE, 1)], modern: true, free: free::<Each> };
static PAIR_CLASS: Class = Class {
    name: "Windows.Foundation.Collections.IKeyValuePair`2<String, Windows.Data.Json.IJsonValue>",
    kinds: &[(PAIR, 0), (WEAK_SOURCE, 1)],
    modern: true,
    free: free::<Pair>,
};
unsafe fn each(from: *const Face, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let store = &*owner::<Store>(from);
    // Erst die Zahl, dann der Inhalt: Ändert ihn jemand dazwischen, fällt es beim ersten Schritt auf.
    let version = store.version.load(SeqCst);
    let (class, all) = if store.head.is(&OBJECT_CLASS) {
        (&EACH_PAIR_CLASS, (*owner::<Object>(from)).all().into_iter().map(|(name, value)| (Some(name), value)).collect())
    } else {
        (&EACH_ITEM_CLASS, (*owner::<Array>(from)).all().into_iter().map(|value| (None, value)).collect())
    };
    let made = Each { head: Head::new(class, [table(&EACH_TABLE), table(&SOURCE_TABLE)]), from: face_of(&store.head, 0), version, all, at: Mutex::new(0) };
    Held(Box::leak(Box::new(made)).head.face(0)).give(result)
}
unsafe extern "system" fn pairs(this: *const Face, result: *mut Word) -> u32 {
    each(this, result)
}
unsafe extern "system" fn items(this: *const Face, result: *mut Word) -> u32 {
    each(this, result)
}
unsafe extern "system" fn view_each(this: *const Face, result: *mut Word) -> u32 {
    let view = &*owner::<View>(this);
    if same::<Store>(&view.from, view.version).is_none() { emptied(result) } else { each(view.from.0 as *const Face, result) }
}
impl Each {
    unsafe fn is_same(&self) -> bool {
        same::<Store>(&self.from, self.version).is_some()
    }
    fn entry(&self, at: usize) -> Option<Held> {
        let (name, value) = self.all.get(at)?;
        let Some(name) = name else { return Some(value.clone()) };
        let head = Head::new(&PAIR_CLASS, [table(&PAIR_TABLE), table(&SOURCE_TABLE)]);
        Some(Held(Box::leak(Box::new(Pair { head, name: name.clone(), value: value.clone() })).head.face(0)))
    }
}
unsafe extern "system" fn current(this: *const Face, result: *mut Word) -> u32 {
    let each = &*owner::<Each>(this);
    if !each.is_same() {
        return emptied(result);
    }
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let at = *each.at.lock();
    each.entry(at).map_or(BOUNDS, |entry| entry.give(result))
}
unsafe extern "system" fn has_current(this: *const Face, result: *mut u8) -> u32 {
    let each = &*owner::<Each>(this);
    if !each.is_same() {
        return emptied(result);
    }
    put(result, (*each.at.lock() < each.all.len()).into())
}
unsafe extern "system" fn move_next(this: *const Face, result: *mut u8) -> u32 {
    let each = &*owner::<Each>(this);
    if !each.is_same() {
        return emptied(result);
    }
    if result.is_null() {
        return NULL_POINTER;
    }
    let mut at = each.at.lock();
    let there = *at < each.all.len();
    *at += usize::from(there);
    result.write((*at < each.all.len()).into());
    if there { OK } else { BOUNDS }
}
unsafe extern "system" fn each_many(this: *const Face, room: u32, places: *mut Word, count: *mut u32) -> u32 {
    let each = &*owner::<Each>(this);
    if !each.is_same() {
        return emptied(count);
    }
    if count.is_null() || places.is_null() && room != 0 {
        return NULL_POINTER;
    }
    let mut at = each.at.lock();
    let given = (each.all.len() - *at).min(room as usize);
    for number in 0..given {
        if let Some(entry) = each.entry(*at + number) {
            entry.give(places.add(number));
        }
    }
    *at += given;
    put(count, given as u32)
}
unsafe extern "system" fn pair_name(this: *const Face, result: *mut *mut Header) -> u32 {
    put_text(result, &(*owner::<Pair>(this)).name)
}
unsafe extern "system" fn pair_value(this: *const Face, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    (*owner::<Pair>(this)).value.clone().give(result)
}

// Fabriken
const VALUES_KIND: u8 = 0;
const OBJECTS_KIND: u8 = 1;
const ARRAYS_KIND: u8 = 2;
/// Leer angelegt: `null`, `{}` oder `[]`
fn fresh(kind: u8) -> Held {
    match kind {
        OBJECTS_KIND => object(),
        ARRAYS_KIND => array(Vec::new()),
        _ => value(Content::Null),
    }
}
/// Ein Text darf nur zu dem werden, wonach gefragt ist.
unsafe fn parsed(kind: u8, source: *const Header) -> Result<Held> {
    let found = read::read(text(source))?;
    match (kind, seen(found.0 as *const Face)) {
        (VALUES_KIND, _) => Ok(found),
        (OBJECTS_KIND, Seen::Object(object)) => Ok(face_of(&object.store.head, 0)),
        (ARRAYS_KIND, Seen::Array(array)) => Ok(face_of(&array.store.head, 0)),
        _ => Err(BAD_TEXT),
    }
}
unsafe extern "system" fn activate<const KIND: u8>(_this: *const Face, result: *mut Word) -> u32 {
    if result.is_null() { NULL_POINTER } else { fresh(KIND).give(result) }
}
unsafe extern "system" fn parse<const KIND: u8>(_this: *const Face, source: *const Header, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    match parsed(KIND, source) {
        Ok(found) => found.give(result),
        Err(error) => error,
    }
}
/// Falscher Text ist hier kein Fehler: Dann gibt es etwas Leeres und ein Nein dazu. Unmögliche Zahlen bleiben einer.
unsafe extern "system" fn try_parse<const KIND: u8>(_this: *const Face, source: *const Header, result: *mut Word, fine: *mut u8) -> u32 {
    if result.is_null() || fine.is_null() {
        return NULL_POINTER;
    }
    let found = parsed(KIND, source);
    fine.write(found.is_ok().into());
    match found {
        Ok(found) => found.give(result),
        Err(BAD_TEXT) => fresh(KIND).give(result),
        Err(error) => error,
    }
}
unsafe fn create(content: Content, result: *mut Word) -> u32 {
    if result.is_null() { NULL_POINTER } else { value(content).give(result) }
}
unsafe extern "system" fn create_truth(_this: *const Face, truth: u8, result: *mut Word) -> u32 {
    create(Content::Truth(truth), result)
}
unsafe extern "system" fn create_number(_this: *const Face, number: f64, result: *mut Word) -> u32 {
    create(Content::Number(number), result)
}
unsafe extern "system" fn create_text(_this: *const Face, source: *const Header, result: *mut Word) -> u32 {
    create(Content::Text(text(source).into()), result)
}
unsafe extern "system" fn create_null(_this: *const Face, result: *mut Word) -> u32 {
    create(Content::Null, result)
}
/// `JsonError` hat keine Objekte.
unsafe extern "system" fn no_error(_this: *const Face, result: *mut Word) -> u32 {
    let answer = put(result, 0);
    if answer == OK { NOT_IMPLEMENTED } else { answer }
}
/// Übersetzt einen Fehler in `JsonErrorStatus`.
unsafe extern "system" fn error_status(_this: *const Face, error: u32, result: *mut u32) -> u32 {
    put(result, match error {
        BAD_TEXT => 1,
        BAD_NUMBER => 2,
        NOT_FOUND => 3,
        _ => 0,
    })
}
macro_rules! factories {
    ($($name:ident $class:ident: $($kind:ident $table:ident $length:literal [$($method:expr),*]),*;)*) => {$(
        $(static $table: Table<$length> = inspectable!($($method),*);)*
        static $class: Class = Class { name: "", kinds: &factories!(@places $($kind)*), modern: true, free: keep };
        pub static $name: Head = Head::new(&$class, [$(table(&$table)),*]);
    )*};
    (@places $a:ident $b:ident) => { [($a, 0), ($b, 1)] };
    (@places $a:ident $b:ident $c:ident) => { [($a, 0), ($b, 1), ($c, 2)] };
}
factories! {
    OBJECTS OBJECTS_CLASS: FACTORY NEW_OBJECT 7 [activate::<OBJECTS_KIND>], OBJECT_STATICS READ_OBJECT 8 [parse::<OBJECTS_KIND>, try_parse::<OBJECTS_KIND>];
    ARRAYS ARRAYS_CLASS: FACTORY NEW_ARRAY 7 [activate::<ARRAYS_KIND>], ARRAY_STATICS READ_ARRAY 8 [parse::<ARRAYS_KIND>, try_parse::<ARRAYS_KIND>];
    VALUES VALUES_CLASS: FACTORY NEW_VALUE 7 [activate::<VALUES_KIND>],
        VALUE_STATICS READ_VALUE 11 [parse::<VALUES_KIND>, try_parse::<VALUES_KIND>, create_truth, create_number, create_text], VALUE_STATICS_2 NULL_VALUE 7 [create_null];
    ERRORS ERRORS_CLASS: FACTORY NEW_ERROR 7 [no_error], ERROR_STATICS READ_ERROR 7 [error_status];
}
