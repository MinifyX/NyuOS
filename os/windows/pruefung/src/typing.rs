// SPDX-License-Identifier: GPL-2.0-or-later
//! Textdienste (`msctf`), solange keine Eingabehilfe läuft. Darüber binden Browser die Tastatur an: Sie legen für jede Art von Eingabefeld ein
//! Dokument an und sagen, welches gerade den Fokus hat. Fehlen die Dienste, stürzen sie beim ersten Klick ab.
//! Auch das läuft unter Windows genauso und muss dort dasselbe ausgeben.
use alloc::{format, string::String};
use com::{guid, object::{Kind, Ref, This}, Guid};
use core::ptr::{null, null_mut};
use nt::Word;

const THREADS: Guid = guid(0x529a_9e6b, 0x6587, 0x4f23, [0xab, 0x9e, 0x9c, 0x7d, 0x68, 0x3e, 0x3c, 0x50]);
const PROFILES: Guid = guid(0x33c5_3a50, 0xf456, 0x4884, [0xb0, 0x49, 0x85, 0xfd, 0x64, 0x3e, 0xcf, 0xed]);
const CATEGORIES: Guid = guid(0xa4b5_44a1, 0x438d, 0x4b41, [0x93, 0x25, 0x86, 0x95, 0x23, 0xe2, 0xd6, 0xc7]);
const LOOKS: Guid = guid(0x3ce7_4de4, 0x53d3, 0x4d74, [0x8b, 0x83, 0x43, 0x1b, 0x38, 0x28, 0xba, 0x53]);
const TAIL: [u8; 8] = [0x93, 0xe0, 0, 0x60, 0xb0, 0x67, 0xb8, 0x6e];
const fn old(first: u32) -> Guid {
    guid(first, 0x2021, 0x11d2, TAIL)
}
const MANAGER: Guid = old(0xaa80_e801);
const MANAGER_EX: Guid = guid(0x3e90_ade3, 0x7594, 0x4cb0, [0xbb, 0x58, 0x69, 0x62, 0x8f, 0x5f, 0x45, 0x8c]);
const KEYS: Guid = old(0xaa80_e7f0);
const PUMP: Guid = guid(0x8f1b_8ad8, 0x0b6b, 0x4874, [0x90, 0xc5, 0xbd, 0x76, 1, 0x1e, 0x8f, 0x7c]);
const SOURCE: Guid = guid(0x4ea4_8a35, 0x60ae, 0x446f, [0x8f, 0xd6, 0xe6, 0xa8, 0xd8, 0x24, 0x59, 0xf7]);
const SINGLE: Guid = guid(0x7313_1f9c, 0x56a9, 0x49dd, [0xb0, 0xee, 0xd0, 0x46, 0x63, 0x3f, 0x75, 0x28]);
const ELEMENTS: Guid = guid(0xea1e_a135, 0x19df, 0x11d7, [0xa6, 0xd2, 0, 6, 0x5b, 0x84, 0x43, 0x5c]);
const CLIENTS: Guid = guid(0xd60a_7b49, 0x1b9f, 0x4be2, [0xb7, 2, 0x47, 0xe9, 0xdc, 5, 0xde, 0xc3]);
const COMPARTMENTS: Guid = guid(0x7dcf_57ac, 0x18ad, 0x438b, [0x82, 0x4d, 0x97, 0x9b, 0xff, 0xb7, 0x4b, 0x7c]);
const COMPOSITION: Guid = guid(0xd40c_8aae, 0xac92, 0x4fc7, [0x9a, 0x11, 0x0e, 0xe0, 0xe2, 0x3a, 0xa3, 0x9b]);
const OWNER: Guid = guid(0x8646_2810, 0x593b, 0x4916, [0x97, 0x64, 0x19, 0xc0, 0x8e, 0x9c, 0xe1, 0x10]);
const PROFILE_MANAGER: Guid = guid(0x71c6_e74c, 0x0f28, 0x11d8, [0xa8, 0x2a, 0, 6, 0x5b, 0x84, 0x43, 0x5c]);
const STORE: Guid = guid(0x2888_8fe3, 0xc2a0, 0x483a, [0xa3, 0xea, 0x8c, 0xb1, 0xce, 0x51, 0xff, 0x3d]);
const STORE_SINK: Guid = guid(0x22d4_4c94, 0xa419, 0x4542, [0xa2, 0x72, 0xae, 0x26, 9, 0x3e, 0xce, 0xcf]);
const EDIT_SINK: Guid = guid(0x8127_d409, 0xccd3, 0x4683, [0x96, 0x7a, 0xb4, 0x3d, 0x5b, 0x48, 0x2b, 0xf7]);
/// `GUID_COMPARTMENT_KEYBOARD_DISABLED` und `GUID_COMPARTMENT_EMPTYCONTEXT`
const DISABLED: Guid = guid(0x71a5_b253, 0x1951, 0x466b, [0x9f, 0xbc, 0x9c, 0x88, 8, 0xfa, 0x84, 0xf2]);
const EMPTY: Guid = guid(0xd748_7dbf, 0x804e, 0x41c5, [0x89, 0x4d, 0xad, 0x96, 0xfd, 0x4e, 0xea, 0x13]);
const KEY_TRACE: Guid = guid(0x1cd4_c13b, 0x1c36, 0x4191, [0xa7, 0x0a, 0x7f, 0x3e, 0x61, 0x1f, 0x36, 0x7d]);
const SESSION: Guid = old(0xaa80_e803);
const KEYBOARDS: Guid = guid(0x3474_5c63, 0xb2f0, 0x4784, [0x8b, 0x67, 0x5e, 0x12, 0xc8, 0x70, 0x1a, 0x31]);

#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoUninitialize();
    fn CoCreateInstance(class: *const u8, outer: u64, context: u32, interface: *const u8, result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: u64, menu: u64, instance: u64, parameter: u64) -> u64;
    fn GetKeyboardLayout(thread: u32) -> u64;
    fn PostMessageW(window: u64, message: u32, first: u64, second: i64) -> i32;
    fn DestroyWindow(window: u64) -> i32;
}

/// Was die Dienste vom Text wissen wollten
static mut ASKED: String = String::new();
unsafe fn note(text: &str) {
    *(&raw mut ASKED) += text;
}
/// Ein leeres Eingabefeld (`ITextStoreACP`), dazu der Empfänger, den es von den Diensten bekommt
struct Store;
static mut SINK: u64 = 0;
type Me = This<Store>;
com::kind!(Store, [STORE], 29, [advise, unadvise, lock, status, query_insert, selection, select, text, change, formatted, embedded, can_embed, embed, insert, embed_here,
    supported, at, around, next, fetch, end, view, from_point, extent, screen, window]);
unsafe extern "system" fn advise(_: Me, kind: *const Guid, sink: *mut (), mask: u32) -> u32 {
    note(&format!(" AdviseSink({} {mask:x})", *kind == STORE_SINK));
    SINK = 0;
    let mut found: Word = 0;
    let status = com::method::<unsafe extern "system" fn(Word, *const Guid, *mut Word) -> u32>(sink as u64, 0)(sink as Word, &STORE_SINK, &mut found);
    SINK = found as u64;
    status
}
unsafe extern "system" fn unadvise(_: Me, _: *mut ()) -> u32 {
    note(" UnadviseSink");
    com::release(core::mem::take(&mut *(&raw mut SINK)));
    0
}
unsafe extern "system" fn lock(_: Me, flags: u32, session: *mut u32) -> u32 {
    note(&format!(" RequestLock({flags:x})"));
    session.write(com::method::<unsafe extern "system" fn(Word, u32) -> u32>(SINK, 8)(SINK as Word, flags & 0xf));
    0
}
unsafe extern "system" fn status(_: Me, result: *mut [u32; 2]) -> u32 {
    note(" GetStatus");
    result.write([0, 8]); // TS_SS_NOHIDDENTEXT
    0
}
unsafe extern "system" fn query_insert(_: Me, start: i32, end: i32, _: u32, from: *mut i32, to: *mut i32) -> u32 {
    note(" QueryInsert");
    from.write(start);
    to.write(end);
    0
}
unsafe extern "system" fn selection(_: Me, _: u32, _: u32, result: *mut [i32; 4], count: *mut u32) -> u32 {
    note(" GetSelection");
    result.write([0; 4]);
    count.write(1);
    0
}
unsafe extern "system" fn select(_: Me, _: u32, _: *const [i32; 4]) -> u32 {
    note(" SetSelection");
    0
}
unsafe extern "system" fn text(_: Me, _: i32, _: i32, _: *mut u16, _: u32, count: *mut u32, _: *mut [u32; 2], _: u32, runs: *mut u32, next: *mut i32) -> u32 {
    note(" GetText");
    count.write(0);
    runs.write(0);
    next.write(0);
    0
}
unsafe extern "system" fn change(_: Me, _: u32, _: i32, _: i32, _: *const u16, _: u32, _: *mut [i32; 3]) -> u32 {
    note(" SetText");
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn formatted(_: Me, _: i32, _: i32, _: *mut Word) -> u32 {
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn embedded(_: Me, _: i32, _: *const Guid, _: *const Guid, _: *mut Word) -> u32 {
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn can_embed(_: Me, _: *const Guid, _: *const (), result: *mut i32) -> u32 {
    result.write(0);
    0
}
unsafe extern "system" fn embed(_: Me, _: u32, _: i32, _: i32, _: *mut (), _: *mut [i32; 3]) -> u32 {
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn insert(_: Me, _: u32, _: *const u16, _: u32, _: *mut i32, _: *mut i32, _: *mut [i32; 3]) -> u32 {
    note(" InsertTextAtSelection");
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn embed_here(_: Me, _: u32, _: *mut (), _: *mut i32, _: *mut i32, _: *mut [i32; 3]) -> u32 {
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn supported(_: Me, _: u32, _: u32, _: *const Guid) -> u32 {
    note(" RequestSupportedAttrs");
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn at(_: Me, _: i32, _: u32, _: *const Guid, _: u32) -> u32 {
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn around(_: Me, _: i32, _: u32, _: *const Guid, _: u32) -> u32 {
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn next(_: Me, _: i32, _: i32, _: u32, _: *const Guid, _: u32, _: *mut i32, _: *mut i32, _: *mut i32) -> u32 {
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn fetch(_: Me, _: u32, _: *mut (), count: *mut u32) -> u32 {
    count.write(0);
    0
}
unsafe extern "system" fn end(_: Me, result: *mut i32) -> u32 {
    note(" GetEndACP");
    result.write(0);
    0
}
unsafe extern "system" fn view(_: Me, result: *mut u32) -> u32 {
    note(" GetActiveView");
    result.write(1);
    0
}
unsafe extern "system" fn from_point(_: Me, _: u32, _: *const [i32; 2], _: u32, _: *mut i32) -> u32 {
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn extent(_: Me, _: u32, _: i32, _: i32, area: *mut [i32; 4], cut: *mut i32) -> u32 {
    note(" GetTextExt");
    area.write([0; 4]);
    cut.write(0);
    0
}
unsafe extern "system" fn screen(_: Me, _: u32, area: *mut [i32; 4]) -> u32 {
    note(" GetScreenExt");
    area.write([0; 4]);
    0
}
unsafe extern "system" fn window(_: Me, _: u32, result: *mut Word) -> u32 {
    note(" GetWnd");
    result.write(0);
    com::NOT_IMPLEMENTED
}
/// `ITfTextEditSink`
struct Edits;
com::kind!(Edits, [EDIT_SINK], 4, [edited]);
unsafe extern "system" fn edited(_: This<Edits>, _: *mut (), _: u32, _: *mut ()) -> u32 {
    note(" OnEndEdit");
    0
}

/// `ITfKeyTraceEventSink`
struct Trace;
com::kind!(Trace, [KEY_TRACE], 5, [traced_down, traced_up]);
unsafe extern "system" fn traced_down(_: This<Trace>, key: Word, _: nt::SignedWord) -> u32 {
    note(&format!(" gedrückt {key:x}"));
    0
}
unsafe extern "system" fn traced_up(_: This<Trace>, key: Word, _: nt::SignedWord) -> u32 {
    note(&format!(" losgelassen {key:x}"));
    0
}
/// `ITfEditSession`: Damit darf eine Eingabehilfe an den Text.
struct Session;
static mut INSIDE: (Word, u32) = (0, 0);
com::kind!(Session, [SESSION], 4, [edit]);
unsafe extern "system" fn edit(_: This<Session>, cookie: u32) -> u32 {
    let (context, client) = INSIDE;
    let mut writing = 7;
    let status = call::<unsafe extern "system" fn(Word, u32, *mut i32) -> u32>(context as u64, 4)(context, client, &mut writing);
    note(&format!(" DoEditSession({} schreiben {status:x} {writing})", cookie != 0));
    1
}

type Give = unsafe extern "system" fn(Word, *mut Word) -> u32;
type Take = unsafe extern "system" fn(Word, Word) -> u32;
type Plain = unsafe extern "system" fn(Word) -> u32;
unsafe fn call<F: Copy>(object: u64, at: usize) -> F {
    com::method(object, at)
}
unsafe fn give(object: u64, at: usize) -> (u32, u64) {
    let mut result: Word = 0;
    let status = call::<Give>(object, at)(object as Word, &mut result);
    (status, result as u64)
}
/// Was es liefert: nichts, das Genannte oder etwas anderes
unsafe fn shown(object: u64, at: usize, known: u64) -> String {
    let (status, found) = give(object, at);
    let text = format!("{status:x} {}", if found == 0 { "nichts" } else if found == known { "dasselbe" } else { "etwas" });
    com::release(found);
    text
}
unsafe fn ask(object: u64, kind: &Guid) -> u64 {
    let mut result = 0;
    com::query(object, kind, &mut result);
    result
}
/// Nur ob es die Schnittstelle gibt
unsafe fn has(object: u64, kind: &Guid) -> bool {
    let found = ask(object, kind);
    if found != 0 {
        com::release(found);
    }
    found != 0
}
unsafe fn asked() -> String {
    core::mem::take(&mut *(&raw mut ASKED))
}
/// Wert eines Fachs setzen und wieder lesen
unsafe fn compartment(holder: u64, client: u32, kind: &Guid) -> String {
    type Find = unsafe extern "system" fn(Word, *const Guid, *mut Word) -> u32;
    type Set = unsafe extern "system" fn(Word, u32, *const [u64; 3]) -> u32;
    type Get = unsafe extern "system" fn(Word, *mut [u64; 3]) -> u32;
    let mut found: Word = 0;
    let status = call::<Find>(holder, 3)(holder as Word, kind, &mut found);
    let mut text = format!("{status:x}");
    if found == 0 {
        return text;
    }
    let (mut value, object) = ([9u64; 3], found as u64);
    let status = call::<Get>(object, 4)(found, &mut value);
    text += &format!(" leer {status:x} {}", value[0] as u16);
    let one = [3, 1, 0];
    let status = [call::<Set>(object, 3)(found, client, &one), call::<Set>(object, 3)(found, client + 77, &one)];
    let read = call::<Get>(object, 4)(found, &mut value);
    text += &format!(" gesetzt {status:x?} gelesen {read:x} {} {}", value[0] as u16, value[1] as u32);
    let wrong = [11, 1, 0]; // VT_BOOL
    text += &format!(" falsche Art {:x}", call::<Set>(object, 3)(found, client, &wrong));
    // Beim zweiten Mal ist es dasselbe.
    let mut again: Word = 0;
    call::<Find>(holder, 3)(holder as Word, kind, &mut again);
    let read = call::<Get>(again as u64, 4)(again, &mut value);
    text += &format!(" noch einmal {read:x} {} {}", value[0] as u16, value[1] as u32);
    let clear = call::<unsafe extern "system" fn(Word, u32, *const Guid) -> u32>(holder, 4)(holder as Word, client, kind);
    let read = call::<Get>(again as u64, 4)(again, &mut value);
    text += &format!(" geleert {clear:x} {read:x} {}", value[0] as u16);
    com::release(again as u64);
    com::release(object);
    text
}

type Create = unsafe extern "system" fn(Word, u32, u32, *mut (), *mut Word, *mut u32) -> u32;
type Associate = unsafe extern "system" fn(Word, Word, Word, *mut Word) -> u32;
type Sink = unsafe extern "system" fn(Word, *const Guid, *mut (), *mut u32) -> u32;
type Number = unsafe extern "system" fn(Word, u32) -> u32;

pub unsafe fn run() -> String {
    let started = CoInitializeEx(0, 2);
    let mut text = format!("angefangen {}\n", started < 2);
    let mut manager = 0;
    text += &format!("Verwalter {:x}\n", CoCreateInstance(THREADS.as_ptr(), 0, 1, MANAGER.as_ptr(), &mut manager));
    if manager == 0 {
        return text;
    }
    for (name, kind) in [("Ex", &MANAGER_EX), ("Tasten", &KEYS), ("Nachrichten", &PUMP), ("Quelle", &SOURCE), ("einzelne", &SINGLE), ("Oberfläche", &ELEMENTS), ("Teilnehmer", &CLIENTS),
        ("Fächer", &COMPARTMENTS)] {
        text += &format!("  {name} {}", has(manager, kind));
    }
    let mut second = 0;
    CoCreateInstance(THREADS.as_ptr(), 0, 1, MANAGER.as_ptr(), &mut second);
    text += &format!("\n  je Thread nur einer {}\n", second == manager);
    com::release(second);
    let (status, early) = give(manager, 5);
    text += &format!("Dokument vor dem Anmelden {status:x} {}\n", early != 0);
    if early != 0 {
        com::release(early);
    }
    text += &format!("Abmelden davor {:x}\n", call::<Plain>(manager, 4)(manager as Word));
    let activate = call::<unsafe extern "system" fn(Word, *mut u32) -> u32>(manager, 3);
    let (mut client, mut other) = (0, 0);
    text += &format!("Anmelden {:x} {}", activate(manager as Word, &mut client), client != 0);
    text += &format!(" noch einmal {:x} {}\n", activate(manager as Word, &mut other), other == client);
    text += &format!("wieder ab {:x}\n", call::<Plain>(manager, 4)(manager as Word));
    let mut focus = 7;
    let status = call::<unsafe extern "system" fn(Word, *mut i32) -> u32>(manager, 10)(manager as Word, &mut focus);
    text += &format!("Fokus {status:x} {} {}\n", focus == 0 || focus == 1, shown(manager, 7, 0));

    let (status, document) = give(manager, 5);
    text += &format!("Dokument {status:x} erstes {} letztes {}\n", shown(document, 7, 0), shown(document, 6, 0));
    let store = Ref::new(Store);
    let (mut context, mut cookie): (Word, u32) = (0, 0);
    let create = call::<Create>(document, 3);
    let status = create(document as Word, client, 0, store.raw(), &mut context, &mut cookie);
    let context = context as u64;
    text += &format!("Text {status:x} {} {}\n", context != 0, asked());
    for (name, kind) in [("Quelle", &SOURCE), ("Fächer", &COMPARTMENTS), ("Zusammensetzen", &COMPOSITION), ("Besitzer", &OWNER)] {
        text += &format!("  {name} {}", has(context, kind));
    }
    let push = call::<Take>(document, 4);
    text += &format!("\nauflegen {:x}{}\n", push(document as Word, context as Word), asked());
    let (one, other) = (give(document, 6), give(document, 7));
    text += &format!("oben {:x} {} unten {:x} {}\n", one.0, one.1 == context, other.0, other.1 == context);
    com::release(one.1);
    com::release(other.1);
    let (status, owner) = give(context, 16);
    text += &format!("gehört zu {status:x} {}\n", owner == document);
    com::release(owner);
    let holder = ask(context, &COMPARTMENTS);
    text += &format!("gesperrt: {}\n", compartment(holder, client, &DISABLED));
    text += &format!("leer: {}\n", compartment(holder, client, &EMPTY));
    com::release(holder);
    let holder = ask(manager, &COMPARTMENTS);
    if holder != 0 {
        text += &format!("beim Thread: {}\n", compartment(holder, client, &DISABLED));
        com::release(holder);
    }

    let source = ask(context, &SOURCE);
    let edits = Ref::new(Edits);
    let (mut number, mut other) = (0, 0);
    let status = call::<Sink>(source, 3)(source as Word, &EDIT_SINK, edits.raw(), &mut number);
    text += &format!("zuhören {status:x} {}", number != u32::MAX);
    let status = call::<Sink>(source, 3)(source as Word, &STORE, edits.raw(), &mut other);
    text += &format!(" bei etwas Fremdem {status:x}");
    text += &format!(" falsche Nummer {:x}\n", call::<Number>(source, 4)(source as Word, 0x1234_5678));

    // Der Fokus geht erst an ein Dokument, dann an ein Fenster mit einem.
    let (status, own) = (call::<Take>(manager, 8)(manager as Word, document as Word), give(manager, 7));
    text += &format!("Fokus setzen {status:x} {}\n", own.1 == document);
    com::release(own.1);
    asked(); // Nach Ansicht und Fenster fragt Windows dabei auch, das ist seine Sache.
    if SINK != 0 {
        let change = [0i32, 0, 1];
        let status = call::<unsafe extern "system" fn(Word, u32, *const [i32; 3]) -> u32>(SINK, 3)(SINK as Word, 0, &change);
        text += &format!("Text geändert {status:x}{}\n", asked());
        text += &format!("Auswahl geändert {:x}{}\n", call::<Plain>(SINK, 4)(SINK as Word), asked());
        let status = call::<unsafe extern "system" fn(Word, u32, u32) -> u32>(SINK, 5)(SINK as Word, 1, 1);
        text += &format!("Lage geändert {status:x}\n");
        asked();
        text += &format!("Sperre ungefragt {:x}{}\n", call::<Number>(SINK, 8)(SINK as Word, 2), asked());
    }
    let session = Ref::new(Session);
    INSIDE = (context as Word, client);
    type Request = unsafe extern "system" fn(Word, u32, *mut (), u32, *mut u32) -> u32;
    for (who, flags) in [(client, 3), (client, 7), (client, 2), (client, 6), (client, 1), (client + 77, 3)] {
        let mut result = 7;
        let status = call::<Request>(context, 3)(context as Word, who, session.raw(), flags, &mut result);
        text += &format!("Sitzung {flags} {status:x} {result:x}{}\n", asked());
    }
    let mut state = [7u32; 2];
    let status = call::<unsafe extern "system" fn(Word, *mut [u32; 2]) -> u32>(context, 11)(context as Word, &mut state);
    text += &format!("Zustand {status:x} {state:x?}{}\n", asked());
    let services = ask(context, &OWNER);
    if services != 0 {
        text += &format!("beenden {:x}{}\n", call::<Take>(services, 7)(services as Word, 0), asked());
        com::release(services);
    }
    text += &format!("Fokus weg {:x} {}{}\n", call::<Take>(manager, 8)(manager as Word, 0), shown(manager, 7, document), asked());
    let window = CreateWindowExW(0, crate::wide("Static").as_ptr(), null(), 0x8000_0000, 0, 0, 10, 10, 0, 0, 0, 0);
    let associate = call::<Associate>(manager, 9);
    let mut before: Word = 9;
    let status = associate(manager as Word, window as Word, document as Word, &mut before);
    text += &format!("zuordnen {status:x} vorher {}", before);
    let status = associate(manager as Word, window as Word, 0, &mut before);
    text += &format!(" lösen {status:x} vorher {}{}\n", before as u64 == document, asked());
    if before != 0 {
        com::release(before as u64);
    }
    text += &format!("falsches Fenster {:x}\n", associate(manager as Word, 0x1234, document as Word, &mut before));
    // Wer Tasten verfolgt, erfährt von jeder, die der Thread sich holt.
    let (tracing, trace, mut place) = (ask(manager, &SOURCE), Ref::new(Trace), 0);
    let status = call::<Sink>(tracing, 3)(tracing as Word, &KEY_TRACE, trace.raw(), &mut place);
    text += &format!("Tasten verfolgen {status:x}");
    for (message, second) in [(0x100, 1), (0x101, 0xc000_0001)] {
        PostMessageW(window, message, 0x41, second);
        let mut found = core::mem::zeroed();
        crate::api::PeekMessageW(&mut found, window, message, message, 1);
        text += &asked();
    }
    text += &format!(" und nicht mehr {:x}\n", call::<Number>(tracing, 4)(tracing as Word, place));
    com::release(tracing);
    DestroyWindow(window);

    // Tasten: Ohne Eingabehilfe nimmt sie niemand an.
    let keys = ask(manager, &KEYS);
    if keys != 0 {
        type Key = unsafe extern "system" fn(Word, Word, nt::SignedWord, *mut i32) -> u32;
        for at in [6, 8] {
            let mut eaten = 7;
            let status = call::<Key>(keys, at)(keys as Word, 0x41, 1, &mut eaten);
            text += &format!("Taste {status:x} {eaten}{}\n", asked());
        }
        com::release(keys);
    }
    let elements = ask(manager, &ELEMENTS);
    if elements != 0 {
        let mut found: Word = 9;
        let status = call::<unsafe extern "system" fn(Word, u32, *mut Word) -> u32>(elements, 6)(elements as Word, 1, &mut found);
        text += &format!("Element {status:x} {found}\n");
        com::release(elements);
    }

    text += &format!("nicht mehr zuhören {:x}", call::<Number>(source, 4)(source as Word, number));
    text += &format!(" noch einmal {:x}\n", call::<Number>(source, 4)(source as Word, number));
    com::release(source);
    text += &format!("abräumen {:x}{}\n", call::<Number>(document, 5)(document as Word, 1), asked());
    text += &format!("  danach oben {} mit dem alten Text {}\n", shown(document, 6, context), shown(document, 6, 0));
    com::release(context);
    com::release(document);
    text += &format!("Abmelden {:x}{}\n", call::<Plain>(manager, 4)(manager as Word), asked());
    com::release(manager);

    let mut profiles = 0;
    text += &format!("Sprachen {:x}\n", CoCreateInstance(PROFILES.as_ptr(), 0, 1, guid(0x1f02_b6c5, 0x7842, 0x4ee6, [0x8a, 0x0b, 0x9a, 0x24, 0x18, 0x3a, 0x95, 0xca]).as_ptr(), &mut profiles));
    if profiles != 0 {
        let mut language = 0u16;
        let status = call::<unsafe extern "system" fn(Word, *mut u16) -> u32>(profiles, 13)(profiles as Word, &mut language);
        text += &format!("  jetzt {status:x} {}\n", language != 0);
        text += &format!("  Quelle {} Verwalter {}\n", has(profiles, &SOURCE), has(profiles, &PROFILE_MANAGER));
        let profile = ask(profiles, &PROFILE_MANAGER);
        // TF_INPUTPROCESSORPROFILE: Art, Sprache, Klasse, Profil, Gruppe, Ersatz, Fähigkeiten, Tastatur, Flags
        let mut found = [0u32; 32];
        let status = call::<unsafe extern "system" fn(Word, *const Guid, *mut [u32; 32]) -> u32>(profile, 10)(profile as Word, &KEYBOARDS, &mut found);
        text += &format!("  Tastatur {status:x} Art {} dieselbe Sprache {} Klasse {:x?} Profil {:x?}\n", found[0], found[1] as u16 == language, &found[2..6], &found[6..10]);

        // Dahinter Gruppe, Ersatztastatur, Fähigkeiten, Tastatur und Flags
        let wide = size_of::<Word>() == 8;
        let (layout, flags) = if wide { (found[18], found[20]) } else { (found[16], found[17]) };
        text += &format!("  Gruppe {} dieselbe Tastatur {} Flags {flags:x}\n", found[10..14].iter().flat_map(|part| part.to_le_bytes()).eq(KEYBOARDS), layout == GetKeyboardLayout(0) as u32);
        let status = call::<unsafe extern "system" fn(Word, *const Guid, *mut [u32; 32]) -> u32>(profile, 10)(profile as Word, &EMPTY, &mut found);
        text += &format!("  andere Gruppe {status:x} Art {}\n", found[0]);
        com::release(profile);
        com::release(profiles);
    }
    let mut categories = 0;
    let status = CoCreateInstance(CATEGORIES.as_ptr(), 0, 1, guid(0xc3ac_efb5, 0xf69d, 0x4905, [0x93, 0x8f, 0xfc, 0xad, 0xcf, 0x4b, 0xe8, 0x30]).as_ptr(), &mut categories);
    text += &format!("Kategorien {status:x}\n");
    if categories != 0 {
        type Register = unsafe extern "system" fn(Word, *const Guid, *mut u32) -> u32;
        type Look = unsafe extern "system" fn(Word, u32, *mut Guid) -> u32;
        type Equal = unsafe extern "system" fn(Word, u32, *const Guid, *mut i32) -> u32;
        let (mut atoms, mut found, mut equal) = ([0u32; 3], [7u8; 16], [7; 2]);
        let status = [&EMPTY, &DISABLED, &EMPTY].into_iter().zip(&mut atoms).map(|(kind, atom)| call::<Register>(categories, 14)(categories as Word, kind, atom)).max();
        text += &format!("  Nummern {status:x?} {} {}\n", atoms[0] == atoms[2] && atoms[0] != atoms[1], atoms[0] != 0);
        let status = call::<Look>(categories, 15)(categories as Word, atoms[1], &mut found);
        text += &format!("  zurück {status:x} {}", found == DISABLED);
        let status = call::<Look>(categories, 15)(categories as Word, 0, &mut found);
        text += &format!(" unbekannt {status:x} {}\n", found == [0; 16]);
        let status = [call::<Equal>(categories, 16)(categories as Word, atoms[0], &EMPTY, &mut equal[0]), call::<Equal>(categories, 16)(categories as Word, atoms[0], &DISABLED, &mut equal[1])];
        text += &format!("  gleich {status:x?} {equal:?}\n");
        com::release(categories);
    }
    let mut looks = 0;
    let status = CoCreateInstance(LOOKS.as_ptr(), 0, 1, guid(0x8ded_7393, 0x5db1, 0x475c, [0x9e, 0x71, 0xa3, 0x91, 0x11, 0xb0, 0xff, 0x67]).as_ptr(), &mut looks);
    text += &format!("Aussehen {status:x}\n");
    if looks != 0 {
        let (mut found, mut owner): (Word, Guid) = (9, [7; 16]);
        let status = call::<unsafe extern "system" fn(Word, *const Guid, *mut Word, *mut Guid) -> u32>(looks, 5)(looks as Word, &EMPTY, &mut found, &mut owner);
        text += &format!("  unbekannt {status:x} {found} {}\n", owner == [0; 16]);
        com::release(looks);
    }
    CoUninitialize();
    let _ = (<Store as Kind>::KINDS, null_mut::<u8>());
    text
}
