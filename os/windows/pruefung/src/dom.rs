// SPDX-License-Identifier: GPL-2.0-or-later
//! XML-Dokumente über `IXMLDOMDocument`, in den Fassungen 3 und 6. Läuft genauso auf echtem Windows, `dom.txt` ist von dort.
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoCreateInstance(class: *const u8, outer: u64, context: u32, interface: *const u8, result: *mut u64) -> u32;
    fn CLSIDFromProgID(name: *const u16, class: *mut Guid) -> u32;
    fn CreateStreamOnHGlobal(memory: u64, free: i32, stream: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysAllocString(text: *const u16) -> *mut u16;
    fn SysFreeString(text: *mut u16);
    fn SysStringLen(text: *const u16) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn DeleteFileW(name: *const u16) -> i32;
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
}
type Guid = [u8; 16];
/// VARIANT
#[repr(C)]
#[derive(Clone, Copy)]
struct Variant {
    kind: u16,
    gap: [u16; 3],
    value: [usize; 2],
}
const fn variant(kind: u16, value: usize) -> Variant {
    Variant { kind, gap: [0; 3], value: [value, 0] }
}
const NOTHING: Variant = variant(0, 0);
const fn interface(number: u8) -> [u8; 16] {
    [number, 0xbf, 0x33, 0x29, 0x36, 0x7b, 0xd2, 0x11, 0xb2, 0x0e, 0, 0xc0, 0x4f, 0x98, 0x3e, 0x60]
}
const UNKNOWN: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
type P = usize;
unsafe fn method<T: Copy>(object: P, number: usize) -> T {
    core::mem::transmute_copy(&(object as *const *const usize).read().add(number).read())
}
unsafe fn done(object: P) -> u32 {
    if object == 0 { 0 } else { method::<unsafe extern "system" fn(P) -> u32>(object, 2)(object) }
}
/// Ein Text für einen Aufruf. Er bleibt liegen, das Programm endet gleich.
unsafe fn b(text: &str) -> P {
    SysAllocString(crate::wide(text).as_ptr()) as P
}
unsafe fn s(text: &str) -> Variant {
    variant(8, b(text))
}
fn shown(text: &str) -> String {
    text.replace('\r', "\\r").replace('\n', "\\n").replace('\t', "\\t")
}
/// Texte, Zahlen und Wahrheitswerte lesen: Antwort und Wert
unsafe fn text(object: P, at: usize) -> String {
    if object == 0 {
        return "null".into();
    }
    let mut value: *mut u16 = core::ptr::null_mut();
    let error = method::<unsafe extern "system" fn(P, *mut *mut u16) -> u32>(object, at)(object, &mut value);
    from(error, value)
}
unsafe fn from(error: u32, value: *mut u16) -> String {
    if value.is_null() {
        return format!("{error:x}/-");
    }
    let all = String::from_utf16_lossy(core::slice::from_raw_parts(value, SysStringLen(value) as usize));
    SysFreeString(value);
    if error == 0 { format!("[{}]", shown(&all)) } else { format!("{error:x}/[{}]", shown(&all)) }
}
unsafe fn number(object: P, at: usize) -> String {
    if object == 0 {
        return "null".into();
    }
    let mut value = -7i32;
    let error = method::<unsafe extern "system" fn(P, *mut i32) -> u32>(object, at)(object, &mut value);
    format!("{error:x}/{value}")
}
unsafe fn truth(object: P, at: usize) -> String {
    if object == 0 {
        return "null".into();
    }
    let mut value = 7i16;
    let error = method::<unsafe extern "system" fn(P, *mut i16) -> u32>(object, at)(object, &mut value);
    format!("{error:x}/{value}")
}
unsafe fn any(value: Variant) -> String {
    match value.kind {
        8 => from(0, value.value[0] as *mut u16),
        2 | 11 => format!("{}:{}", value.kind, value.value[0] as i16),
        3 => format!("3:{}", value.value[0] as i32),
        17 => format!("17:{}", value.value[0] as u8),
        kind => format!("{kind}"),
    }
}
unsafe fn value(object: P, at: usize) -> String {
    if object == 0 {
        return "null".into();
    }
    let mut value = NOTHING;
    let error = method::<unsafe extern "system" fn(P, *mut Variant) -> u32>(object, at)(object, &mut value);
    // Was nach einem Fehler dasteht, hat keine Bedeutung.
    if error as i32 >= 0 { format!("{error:x}/{}", any(value)) } else { format!("{error:x}") }
}
/// Aufrufe mit 0 bis 3 Werten, die alle so breit wie ein Zeiger sind
unsafe fn call(object: P, at: usize) -> u32 {
    if object == 0 {
        return 99;
    }
    method::<unsafe extern "system" fn(P) -> u32>(object, at)(object)
}
unsafe fn put(object: P, at: usize, value: P) -> u32 {
    if object == 0 {
        return 99;
    }
    method::<unsafe extern "system" fn(P, P) -> u32>(object, at)(object, value)
}
unsafe fn put_any(object: P, at: usize, value: Variant) -> u32 {
    if object == 0 {
        return 99;
    }
    method::<unsafe extern "system" fn(P, Variant) -> u32>(object, at)(object, value)
}
unsafe fn get(object: P, at: usize) -> P {
    if object == 0 {
        return 0;
    }
    let mut result = 0;
    method::<unsafe extern "system" fn(P, *mut P) -> u32>(object, at)(object, &mut result);
    result
}
unsafe fn with(object: P, at: usize, value: P) -> (u32, P) {
    if object == 0 {
        return (99, 0);
    }
    let mut result = 0;
    (method::<unsafe extern "system" fn(P, P, *mut P) -> u32>(object, at)(object, value, &mut result), result)
}
unsafe fn with_two(object: P, at: usize, one: P, two: P) -> (u32, P) {
    if object == 0 {
        return (99, 0);
    }
    let mut result = 0;
    (method::<unsafe extern "system" fn(P, P, P, *mut P) -> u32>(object, at)(object, one, two, &mut result), result)
}
unsafe fn insert(object: P, child: P, before: Variant) -> (u32, P) {
    if object == 0 {
        return (99, 0);
    }
    let mut result = 0;
    (method::<unsafe extern "system" fn(P, P, Variant, *mut P) -> u32>(object, 18)(object, child, before, &mut result), result)
}
unsafe fn create(document: P, kind: Variant, name: &str, space: &str) -> (u32, P) {
    let mut result = 0;
    (method::<unsafe extern "system" fn(P, Variant, P, P, *mut P) -> u32>(document, 56)(document, kind, b(name), b(space), &mut result), result)
}
unsafe fn find(object: P, kind: &[u8; 16]) -> (u32, P) {
    if object == 0 {
        return (99, 0);
    }
    let mut result = 0;
    let error = method::<unsafe extern "system" fn(P, *const u8, *mut P) -> u32>(object, 0)(object, kind.as_ptr(), &mut result);
    (error, result)
}
unsafe fn load(document: P, source: Variant) -> String {
    let mut good = 7i16;
    let error = method::<unsafe extern "system" fn(P, Variant, *mut i16) -> u32>(document, 58)(document, source, &mut good);
    format!("{error:x}/{good}")
}
unsafe fn read(document: P, text: &str) -> String {
    let mut good = 7i16;
    let error = method::<unsafe extern "system" fn(P, P, *mut i16) -> u32>(document, 65)(document, b(text), &mut good);
    format!("{error:x}/{good}")
}
unsafe fn make(version: u32) -> P {
    let class: [u8; 16] = if version == 6 { [0x05, 0x6a, 0xd9, 0x88, 0x92, 0xf1, 0xd4, 0x11, 0xa6, 0x5f, 0, 0x40, 0x96, 0x32, 0x51, 0xe5] }
        else { [0x11, 0x0f, 0xd9, 0xf6, 0x73, 0x9c, 0xd3, 0x11, 0xb3, 0x2e, 0, 0xc0, 0x4f, 0x99, 0x0b, 0xb4] };
    let mut document = 0;
    CoCreateInstance(class.as_ptr(), 0, 1, interface(if version == 6 { 0x96 } else { 0x95 }).as_ptr(), &mut document);
    if document != 0 {
        put(document as P, 63, 0);
    }
    document as P
}
unsafe fn with_text(version: u32, text: &str) -> P {
    let document = make(version);
    read(document, text);
    document
}
/// Fehler ohne den Text, der ist auf jedem System anders.
unsafe fn fault(document: P) -> String {
    let fault = get(document, 60);
    let reason = text(fault, 9);
    let answer = format!("{} {} Grund {} Text {} Zeile {} Stelle {} Datei {}", number(fault, 7).replace('-', ""), text(fault, 8), if reason.starts_with('[') { "da" } else { &reason }, text(fault, 10),
        number(fault, 11), number(fault, 12), number(fault, 13));
    done(fault);
    answer
}
/// Dasselbe Objekt über die Schnittstelle, deren Methoden gebraucht werden. Windows hat für jede eine eigene Tabelle.
unsafe fn cast(object: P, kind: u8) -> P {
    find(object, &interface(kind)).1
}
unsafe fn describe(node: P) -> String {
    if node == 0 {
        return "nichts".into();
    }
    format!("{} {} {} {} {} {} {} {} {} {}", text(node, 7), number(node, 10), text(node, 25), value(node, 8), text(node, 39), text(node, 40), text(node, 41), text(node, 26), truth(node, 22), text(node, 34))
}

pub unsafe fn run() -> String {
    CoInitializeEx(0, 0);
    let mut out = String::new();
    let mut line = |label: &str, text: String| out += &format!("{label}: {text}\n");
    for name in ["Msxml2.DOMDocument", "Msxml2.DOMDocument.3.0", "Msxml2.DOMDocument.6.0", "Microsoft.XMLDOM", "Msxml2.FreeThreadedDOMDocument.6.0"] {
        let (mut class, mut document) = ([0u8; 16], 0);
        let error = CLSIDFromProgID(crate::wide(name).as_ptr(), &mut class);
        let made = CoCreateInstance(class.as_ptr(), 0, 1, interface(0x81).as_ptr(), &mut document);
        line(name, format!("{error:x} {class:02x?} {made:x} {}", document != 0));
        done(document as P);
    }
    for version in [3, 6] {
        line("Fassung", format!("{version}"));
        let document = make(version);
        if document == 0 {
            line("Dokument", "fehlt".into());
            continue;
        }
        nodes(version, &mut line);
        changes(version, &mut line);
        files(version, &mut line);
        settings(version, &mut line);
        done(document);
    }
    out
}
const SAMPLE: &str = "<?xml version='1.0'?><!--k--><r xmlns:p=\"urn:p\" xmlns=\"urn:d\" a=\"1\" p:b=\" 2 \">\n<b>eins</b><p:c/> <![CDATA[<x>]]><?z  i ?>t&amp;u</r>";
unsafe fn nodes(version: u32, line: &mut dyn FnMut(&str, String)) {
    let empty = make(version);
    line("leer", format!("{} Wurzel {:x} Kinder {} Zustand {}", describe(empty), get(empty, 45), truth(empty, 22), number(empty, 59)));
    line("leer Fehler", fault(empty));
    let document = make(version);
    line("lesen", read(document, SAMPLE));
    line("Fehler", fault(document));
    line("Adresse", text(document, 61));
    line("Dokument", describe(document));
    let root = get(document, 45);
    line("Wurzel", describe(root));
    // Alle Knoten der Reihe nach, erst neben, dann unter der Wurzel
    for parent in [document, root] {
        let mut at = get(parent, 13);
        while at != 0 {
            line("Knoten", describe(at));
            let next = get(at, 16);
            line("davor", text_or(get(next, 15), next != 0));
            done(at);
            at = next;
        }
    }
    let map = get(root, 17);
    line("Attribute", number(map, 11));
    for at in 0..5 {
        let (error, attribute) = with(map, 10, at);
        line("Attribut", format!("{error:x} {}", describe(attribute)));
        if attribute != 0 {
            line("Attribut Umfeld", format!("{:?} {} {} {} {}", get(attribute, 11) != 0, get(attribute, 16), number(get(attribute, 12), 8), describe(get(attribute, 13)), text(get(attribute, 23), 7)));
        }
        done(attribute);
    }
    for (name, space) in [("b", "urn:p"), ("b", ""), ("a", ""), ("p", "http://www.w3.org/2000/xmlns/"), ("xmlns", "http://www.w3.org/2000/xmlns/")] {
        let (error, found) = with_two(map, 12, b(name), b(space));
        line("qualified", format!("{name} {space} {error:x} {}", found != 0));
    }
    for kind in [0x80, 0x81, 0x95, 0x96, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x8b, 0x8e, 0x8f] {
        let mut all = Vec::new();
        for node in [document, root, map, get(root, 13), get(get(root, 13), 13), get(document, 14), get(document, 13), get(root, 12)] {
            let (error, found) = find(node, &interface(kind));
            done(found);
            all.push(error == 0);
        }
        line("Schnittstelle", format!("{kind:x} {}", all.iter().map(|&good| if good { '1' } else { '0' }).collect::<String>()));
    }
    // Derselbe Knoten ist immer dasselbe Objekt.
    let (one, two) = (get(root, 13), get(root, 13));
    line("gleich", format!("{} {}", find(one, &UNKNOWN).1 == find(two, &UNKNOWN).1, find(get(one, 23), &UNKNOWN).1 == find(document, &UNKNOWN).1));
    let list = get(root, 12);
    line("Liste", format!("{} {:x} {:x} {}", number(list, 8), with(list, 7, 99).0, with(list, 7, -1i32 as u32 as P).0, text(with(list, 7, 1).1, 7)));
    let mut names = String::new();
    loop {
        let node = get(list, 9);
        if node == 0 {
            break;
        }
        names += &text(node, 7);
        done(node);
    }
    call(list, 10);
    line("der Reihe nach", format!("{names} dann {}", text(get(list, 9), 7)));
    for query in ["//b", "b", "//*", "/", "//@*", "quatsch(", "", "//nichts", "p:c"] {
        let ((error, list), (one, node)) = (with(document, 36, b(query)), with(root, 37, b(query)));
        line("suchen", format!("{query} {error:x} {} {one:x} {}", if list != 0 { number(list, 8) } else { "-".into() }, if node != 0 { text(node, 7) } else { "-".into() }));
    }
    for name in ["b", "*", "p:c", "c", "", "r/b", "1"] {
        let ((error, list), (second, inner)) = (with(document, 55, b(name)), with(root, 50, b(name)));
        line("Tags", format!("{name} {error:x} {} {second:x} {}", if list != 0 { number(list, 8) } else { "-".into() }, if inner != 0 { number(inner, 8) } else { "-".into() }));
    }
    line("Sonstiges", format!("{} {} {:x} {:x} {}", truth(root, 28), truth(root, 38), put(root, 29, 0) & 0xffff_0000, with(document, 57, b("x")).0, get(document, 43)));
    line("Bindungen", format!("{} {}", done(empty), done(list)));
}
unsafe fn text_or(node: P, wanted: bool) -> String {
    if wanted { text(node, 7) } else { "-".into() }
}
unsafe fn changes(version: u32, line: &mut dyn FnMut(&str, String)) {
    let fresh = |text: &str| with_text(version, text);
    // Anlegen
    let document = fresh("<a/>");
    for (kind, name, space) in [(1, "x", ""), (1, "p:x", "urn:p"), (1, "p:x", ""), (1, "1", ""), (1, "", ""), (2, "y", "urn:y"), (2, "p:y", "urn:y"), (2, "xmlns", ""), (2, "xmlns:p", ""), (3, "", ""), (3, "n", ""), (4, "", ""), (5, "e", ""), (6, "e", ""),
        (7, "z", ""), (7, "", ""), (8, "", ""), (9, "", ""), (10, "d", ""), (11, "", ""), (12, "n", ""), (13, "n", ""), (0, "n", "")] {
        let (error, node) = create(document, variant(3, kind), name, space);
        line("createNode", format!("{kind} {name} {space} {error:x} {}", describe(node)));
    }
    let (error, node) = create(document, s("element"), "x", "");
    line("createNode Text", format!("{error:x} {} {:x} {:x}", describe(node), create(document, s("quark"), "x", "").0, create(document, s("1"), "x", "").0));
    for (at, one, two) in [(47, "x", None), (47, "p:x", None), (47, "a b", None), (47, "a:b:c", None), (47, ":a", None), (49, "a<b", None), (50, "k", None), (50, "a--b", None), (50, "a-", None), (51, "d", None), (51, "]]>", None),
        (52, "z", Some("i")), (52, "z", Some("a?>")), (52, "xml", Some("version=\"1.0\"")), (52, "xml", Some("quatsch")), (53, "y", None), (53, "p:y", None), (54, "e", None), (54, "1", None)] {
        let (error, node) = match two {
            Some(two) => with_two(document, at, b(one), b(two)),
            None => with(document, at, b(one)),
        };
        line("anlegen", format!("{at} {one} {} {error:x} {}", two.unwrap_or(""), describe(node)));
    }
    for content in ["version=\"1.1\"", "", "version='1.0'", "version=\"1.0\" encoding=\"quark\"", "encoding=\"utf-8\"", "version=\"1.0\" standalone=\"maybe\""] {
        let (error, node) = with_two(document, 52, b("xml"), b(content));
        line("XML-Zeile", format!("{content} {error:x} {}", text(node, 34)));
    }
    line("Bruchstück", describe(get(document, 48)));
    // Einhängen
    let document = fresh("<a><b/><c/></a>");
    let root = get(document, 45);
    let new = with(document, 47, b("n")).1;
    let xml = |document| text(document, 34);
    line("davor", format!("{:x} {}", insert(root, new, variant(9, get(root, 14))).0, xml(document)));
    line("davor Null", format!("{:x} {}", insert(root, new, variant(1, 0)).0, xml(document)));
    line("davor Null-Objekt", format!("{:x} {}", insert(root, get(root, 13), variant(9, 0)).0, xml(document)));
    line("davor es selbst", format!("{:x} {}", insert(root, new, variant(9, new)).0, xml(document)));
    line("davor Zahl", format!("{:x}", insert(root, new, variant(3, 1)).0));
    line("davor fremd", format!("{:x}", insert(root, new, variant(9, root)).0));
    line("Nullzeiger", format!("{:x} {:x} {:x}", insert(root, 0, NOTHING).0, with(root, 20, 0).0, with_two(root, 19, 0, 0).0));
    line("anhängen ohne Ergebnis", format!("{:x}", method::<unsafe extern "system" fn(P, P, P) -> u32>(root, 21)(root, get(root, 13), 0)));
    let (error, old) = with_two(root, 19, with(document, 47, b("m")).1, get(root, 13));
    line("ersetzen", format!("{error:x} {} {}", text(old, 7), xml(document)));
    let (error, old) = with_two(document, 19, with(document, 47, b("w")).1, root);
    line("Wurzel ersetzen", format!("{error:x} {} {} {}", text(old, 7), xml(document), text(old, 34)));
    let text_node = with(document, 49, b("t")).1;
    line("Text statt Wurzel", format!("{:x} {}", with_two(document, 19, text_node, get(document, 45)).0, xml(document)));
    line("documentElement", format!("{:x} {} {:x}", put(document, 46, cast(old, 0x86)), xml(document), put(document, 46, cast(text_node, 0x86))));
    line("documentElement leer", format!("{:x} {}", put(document, 46, 0), xml(document)));
    let (error, gone) = with(document, 20, get(document, 45));
    line("Wurzel weg", format!("{error:x} {} {} {}", text(gone, 7), xml(document), get(document, 45)));
    // Zwischen Dokumenten
    let (one, two) = (fresh("<a><b x='1'>t</b></a>"), fresh("<z/>"));
    let (inner, outer) = (cast(get(get(one, 45), 13), 0x86), get(two, 45));
    let attribute = with(inner, 47, b("x")).1;
    line("umziehen", format!("{:x} {} {}", with(outer, 21, inner).0, xml(one), xml(two)));
    line("umgezogen", format!("{} {} {}", text(attribute, 34), text(get(attribute, 23), 34), find(get(outer, 13), &UNKNOWN).1 == find(inner, &UNKNOWN).1));
    done(one);
    line("danach", text(inner, 34));
    let (error, copy) = with_two(cast(two, 0x96), 83, get(fresh("<q><r/></q>"), 45), -1i16 as u16 as P);
    line("importNode", format!("{error:x} {} {} {}", text(copy, 34), get(copy, 11), text(get(copy, 23), 34)));
    // Neu laden, alte Knoten leben weiter.
    let old = get(two, 45);
    read(two, "<neu/>");
    line("alter Knoten", format!("{} {} {}", text(old, 34), text(get(old, 23), 34), text(get(old, 13), 7)));
    // Attribute
    let document = fresh("<a x=\"1\"/>");
    let root = get(document, 45);
    let set = |name: &str, value: Variant| method::<unsafe extern "system" fn(P, P, Variant) -> u32>(root, 45)(root, b(name), value);
    line("setAttribute", format!("{:x} {:x} {:x} {:x} {:x} {:x} {:x} {:x} {}", set("i", variant(3, 5)), set("t", variant(11, 0xffff)), set("n", variant(1, 0)), set("e", NOTHING), set("o", variant(9, root)), set("1", s("x")),
        set("x", s("neu")), set("s", variant(2, 0xffff)), xml(document)));
    let fetch = |name: &str| {
        let mut value = NOTHING;
        let error = method::<unsafe extern "system" fn(P, P, *mut Variant) -> u32>(root, 44)(root, b(name), &mut value);
        format!("{error:x}/{}", any(value))
    };
    line("getAttribute", format!("{} {} {} {} {}", fetch("x"), fetch("zz"), fetch(""), fetch("1"), fetch("a b")));
    line("removeAttribute", format!("{:x} {:x} {}", put(root, 46, b("i")), put(root, 46, b("zz")), xml(document)));
    let node = with(root, 47, b("x")).1;
    line("Attributknoten", format!("{} {:x} {} {:x}", text(node, 43), put_any(node, 45, s("mehr")), xml(document), with(root, 47, b("zz")).0));
    line("noch dran", format!("{:x}", with(root, 48, node).0));
    let other = with(document, 53, b("x")).1;
    put_any(other, 45, s("anders"));
    let (error, old) = with(root, 48, other);
    line("setAttributeNode", format!("{error:x} {} {}", text(old, 34), xml(document)));
    line("neues Attribut", format!("{} {}", truth(other, 22), truth(with(document, 53, b("v")).1, 22)));
    line("setAttributeNode neu", format!("{:x} {:x}", with(root, 48, with(document, 53, b("v")).1).0, with(root, 48, with(document, 47, b("v")).1).0));
    let (error, old) = with(root, 49, other);
    line("removeAttributeNode", format!("{error:x} {} {:x}", text(old, 34), with(root, 49, other).0));
    let map = get(root, 17);
    let (error, given) = with(map, 8, other);
    line("setNamedItem", format!("{error:x} {} {}", text(given, 34), xml(document)));
    line("getNamedItem", format!("{:x} {:x}", with(map, 7, b("x")).0, with(map, 7, b("zz")).0));
    let (error, gone) = with(map, 9, b("x"));
    line("removeNamedItem", format!("{error:x} {} {:x}", text(gone, 34), with(map, 9, b("x")).0));
    line("removeQualifiedItem", format!("{:x} {:x}", with_two(map, 13, b("zz"), b("")).0, with_two(map, 13, b("s"), b("")).0));
    line("Liste lebt", format!("{} {} {}", number(map, 11), text(get(map, 14), 7), xml(document)));
    // Texte
    let document = fresh("<a>hallo</a>");
    let node = cast(get(get(document, 45), 13), 0x87);
    let part = |at: i32, count: i32| {
        let mut value = core::ptr::null_mut();
        let error = method::<unsafe extern "system" fn(P, i32, i32, *mut *mut u16) -> u32>(node, 46)(node, at, count, &mut value);
        from(error, value)
    };
    line("substringData", format!("{} {} {} {} {} {}", part(1, 2), part(3, 99), part(5, 1), part(6, 1), part(-1, 1), part(1, -1)));
    line("data", format!("{:x} {} {} {}", put(node, 44, b("hallo welt")), text(node, 43), number(node, 45), xml(document)));
    line("ändern", format!("{:x} {:x} {:x} {:x} {}", put(node, 47, b("!")), three(node, 48, 0, 0, b(">"), 2), three(node, 49, 1, 1, 0, 2), three(node, 50, 0, 1, b("##"), 3), text(node, 43)));
    line("zu weit", format!("{:x} {:x} {:x}", three(node, 48, 99, 0, b(">"), 2), three(node, 49, 99, 1, 0, 2), three(node, 50, 0, -1i32 as u32 as P, b("#"), 3)));
    let (error, rest) = with(node, 51, 3);
    line("splitText", format!("{error:x} {} {} {} {:x} {:x}", text(node, 43), text(cast(rest, 0x87), 43), number(get(get(document, 45), 12), 8), with(node, 51, 99).0, with(node, 51, 3).0));
    line("normalize", format!("{:x} {} {}", call(get(document, 45), 51), number(get(get(document, 45), 12), 8), xml(document)));
    // Inhalt setzen
    let document = fresh("<a><b/><!--k--><?p i?></a>");
    let root = get(document, 45);
    line("nodeValue setzen", format!("{:x} {:x} {:x} {}", put_any(root, 9, s("x")), put_any(get(root, 14), 9, s("neu")), put_any(document, 9, s("x")), xml(document)));
    line("text setzen", format!("{:x} {:x} {:x} {}", put(get(root, 14), 27, b("pi")), put(document, 27, b("x")), put(root, 27, b("<")), xml(document)));
    line("Null setzen", format!("{:x} {:x} {:x}", put_any(get(root, 13), 9, variant(1, 0)), put_any(get(root, 13), 9, NOTHING), put_any(root, 31, variant(1, 0))));
    line("text leer", format!("{:x} {} {}", put(root, 27, 0), xml(document), truth(root, 22)));
    // Kopien
    let document = fresh("<a x='1'><b>t</b></a>");
    let root = get(document, 45);
    for deep in [0, 0xffff] {
        let ((one, copy), (two, whole)) = (with(root, 24, deep), with(document, 24, deep));
        line("cloneNode", format!("{one:x} {} {} {two:x} {} {}", text(copy, 34), get(copy, 11), text(whole, 34), get(cast(whole, 0x81), 45) != root));
    }
    // Datentypen
    for (kind, content) in [("uuid", "333C7BC4-460F-11D0-BC04-0080C7055A83"), ("boolean", "2"), ("int", " 5 "), ("int", "+5"), ("int", ""), ("number", "x"), ("uri", " a "), ("bin.hex", "xy"), ("int", "99999999999"), ("bin.base64", "QUJD"), ("bin.hex", "0aff"), ("int", "12"), ("int", "x"), ("i4", "-3"), ("boolean", "1"), ("boolean", "true"), ("string", " a "), ("number", "1.5"), ("uri", "u"), ("uuid", "q"), ("quark", "1"), ("INT", "7")] {
        let node = with(document, 47, b("d")).1;
        put(node, 27, b(content));
        let error = put(node, 33, b(kind));
        line("Datentyp", format!("{kind} {error:x} {} {} {}", value(node, 32), value(node, 30), text(node, 34)));
    }
    line("ohne Datentyp", format!("{} {} {:x}", value(root, 32), value(root, 30), put(document, 33, b("int"))));
    let read_in = fresh("<a xmlns:dt=\"urn:schemas-microsoft-com:datatypes\" dt:dt=\"int\">5</a>");
    line("gelesener Datentyp", format!("{} {}", value(get(read_in, 45), 32), value(get(read_in, 45), 30)));
}
/// Zwei oder drei Werte
unsafe fn three(object: P, at: usize, one: P, two: P, text: P, count: u32) -> u32 {
    if count == 3 {
        return method::<unsafe extern "system" fn(P, P, P, P) -> u32>(object, at)(object, one, two, text);
    }
    method::<unsafe extern "system" fn(P, P, P) -> u32>(object, at)(object, one, if text != 0 { text } else { two })
}
/// Zurück an den Anfang. Der Abstand ist 64 Bit breit, bei 32 Bit also zwei Worte.
unsafe fn rewind(stream: P) {
    #[cfg(target_pointer_width = "64")]
    method::<unsafe extern "system" fn(P, i64, u32, P) -> u32>(stream, 5)(stream, 0, 0, 0);
    #[cfg(target_pointer_width = "32")]
    method::<unsafe extern "system" fn(P, u32, u32, u32, P) -> u32>(stream, 5)(stream, 0, 0, 0, 0);
}
unsafe fn files(version: u32, line: &mut dyn FnMut(&str, String)) {
    let mut folder = [0u16; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let folder = String::from_utf16_lossy(&folder[..length]);
    let path = format!("{folder}nyu dom.xml");
    let tidy = |text: String| text.replace(&folder.replace('\\', "/"), "T/").replace(&folder, "T/");
    let document = with_text(version, "<?xml version=\"1.0\" encoding=\"iso-8859-1\"?><a>\u{e4}\n<b/></a>");
    line("speichern", format!("{:x} {}", put_any(document, 66, s(&path)), text(document, 61)));
    let other = make(version);
    line("laden", format!("{} {} {}", load(other, s(&path)), text(other, 34), tidy(text(other, 61))));
    line("laden Fehler", tidy(fault(other)));
    let address = format!("file:///{}nyu%20dom.xml", folder.replace('\\', "/"));
    line("laden Adresse", format!("{} {}", load(other, s(&address)), text(other, 34)));
    DeleteFileW(crate::wide(&path).as_ptr());
    line("fehlt", format!("{} {} {}", load(other, s(&path)), tidy(fault(other)), text(other, 34)));
    line("Ordner fehlt", format!("{} {}", load(other, s(&format!("{folder}gibtsnicht\\x.xml"))), tidy(fault(other))));
    line("speichern Ordner fehlt", format!("{:x}", put_any(document, 66, s(&format!("{folder}gibtsnicht\\x.xml")))));
    line("laden falsch", format!("{} {} {}", load(other, s("")), load(other, NOTHING), load(other, variant(9, 0))));
    line("laden leer", format!("{} {} {}", load(other, s("")), fault(other), text(other, 34)));
    line("speichern falsch", format!("{:x} {:x}", put_any(document, 66, s("")), put_any(document, 66, NOTHING)));
    // Über einen Datenstrom
    let out = |document: P| {
        let mut stream = 0;
        CreateStreamOnHGlobal(0, 1, &mut stream);
        let stream = stream as P;
        let saved = put_any(document, 66, variant(13, stream));
        rewind(stream);
        let (mut bytes, mut count) = ([0u8; 300], 0u32);
        method::<unsafe extern "system" fn(P, *mut u8, u32, *mut u32) -> u32>(stream, 3)(stream, bytes.as_mut_ptr(), 300, &mut count);
        rewind(stream);
        (stream, format!("{saved:x} {}", bytes[..count as usize].iter().map(|&byte| if byte.is_ascii_graphic() { (byte as char).into() } else { format!("\\{byte:02x}") }).collect::<String>()))
    };
    // MSXML 3 schreibt in einen Datenstrom nichts, wenn ein Zeichen fehlt, und meldet trotzdem Erfolg. Das machen wir nicht nach.
    for encoding in if version == 6 { &["iso-8859-1", "windows-1252", "UTF-16", "utf-8"][..] } else { &["UTF-16", "utf-8"] } {
        let document = make(version);
        let read = read(document, &format!("<?xml version=\"1.0\" encoding=\"{encoding}\"?><a b=\"\u{20ac}\"><!--\u{e4}-->\u{e4}\u{20ac}\u{1f600}</a>"));
        line("Zeichensatz", format!("{encoding} {read} {}", out(document).1));
    }
    let (stream, written) = out(document);
    line("in den Strom", written);
    line("aus dem Strom", format!("{} {}", load(other, variant(13, stream)), text(other, 34)));
    line("aus leerem Strom", format!("{} {}", load(other, variant(13, stream)), fault(other)));
    line("Dokument als Quelle", format!("{} {} {:x}", load(other, variant(9, document)), text(other, 34), put_any(document, 66, variant(9, make(version)))));
    for text in ["<a><b></a>", "<a/><b/>", "", "<a>\n  <b x=1/>\n</a>", "<!DOCTYPE a><a/>", "<a>\u{e4}\u{1f600}<b c='1' c='2'/></a>", "<p:a/>", "<a>&nix;</a>", "x"] {
        let answer = read(other, text);
        if !(version == 3 && text.contains("DOCTYPE")) {
            line("schlecht", format!("{} {answer} {}", shown(text), fault(other)));
        }
    }
}
unsafe fn settings(version: u32, line: &mut dyn FnMut(&str, String)) {
    let document = make(version);
    let all = [62, 67, 69, 71].map(|at| truth(document, at)).join(" ");
    line("Einstellungen", format!("{all} {:x} {:x} {:x}", put(document, 72, 0xffff), put(document, 68, 0), call(document, 64)));
    line("danach", format!("{} {}", truth(document, 71), truth(document, 67)));
    let get_property = |name: &str| {
        let mut value = NOTHING;
        let error = method::<unsafe extern "system" fn(P, P, *mut Variant) -> u32>(document, 81)(document, b(name), &mut value);
        format!("{error:x}/{}", any(value))
    };
    let set_property = |name: &str, value: Variant| method::<unsafe extern "system" fn(P, P, Variant) -> u32>(document, 80)(document, b(name), value);
    for name in ["SelectionLanguage", "SelectionNamespaces", "ProhibitDTD", "ServerHTTPRequest", "MaxXMLSize", "MaxElementDepth", "AllowDocumentFunction", "AllowXsltScript", "ForcedResync", "NewParser", "ResolveExternals",
        "MultipleErrorMessages", "NormalizeAttributeValues", "UseInlineSchema", "ValidateOnParse", "quark", "prohibitdtd"] {
        line("Eigenschaft", format!("{name} {}", get_property(name)));
    }
    for (name, value) in [("SelectionLanguage", s("XPath")), ("SelectionLanguage", s("XSLPattern")), ("SelectionLanguage", s("xpath")), ("SelectionLanguage", variant(3, 1)), ("SelectionNamespaces", s("xmlns:p='urn:p'")), ("SelectionNamespaces", s("")),
        ("SelectionNamespaces", s("x='1'")), ("ProhibitDTD", variant(11, 0)), ("ProhibitDTD", s("true")), ("ProhibitDTD", variant(3, 1)), ("MaxElementDepth", variant(3, 7)), ("MaxElementDepth", s("8")), ("quark", variant(11, 0))] {
        line("setzen", format!("{name} {:x} {}", set_property(name, value), get_property(name)));
    }
    // Suchen mit Vorsilbe
    read(document, "<a xmlns='urn:p'><b/><b/></a>");
    set_property("SelectionLanguage", s("XPath"));
    set_property("SelectionNamespaces", s("xmlns:q='urn:p'"));
    line("suchen mit Vorsilbe", format!("{} {:x} {:x}", number(with(document, 36, b("//q:b")).1, 8), with(document, 36, b("//z:b")).0, with(document, 37, b("//b")).0));
    let list = with(document, 36, b("//q:b")).1;
    let selection = [0xc7, 0x4f, 0x63, 0xaa, 0x88, 0x58, 0xa7, 0x44, 0xa2, 0x57, 0x3a, 0x47, 0x15, 0x0d, 0x3a, 0x0e];
    let (error, selection) = find(list, &selection);
    line("Auswahl", format!("{error:x} {} {}", text(get(selection, 14), 7), text(get(selection, 16), 7)));
    line("alle weg", format!("{:x} {} {}", call(selection, 19), text(document, 34), number(list, 8)));
    let features = get(document, 44);
    let has = |name: &str, version: &str| {
        let mut value = 7i16;
        let error = method::<unsafe extern "system" fn(P, P, P, *mut i16) -> u32>(features, 7)(features, b(name), b(version), &mut value);
        format!("{error:x}/{value}")
    };
    line("hasFeature", [("XML", "1.0"), ("xml", "1.0"), ("DOM", "1.0"), ("MS-DOM", "1.0"), ("MS-DOM", "2.0"), ("MS-DOM", "3.0"), ("DOM", ""), ("X", "1.0")].map(|(name, version)| has(name, version)).join(" "));
    line("Ereignis", format!("{:x}", put_any(document, 73, variant(9, 0))));
}
