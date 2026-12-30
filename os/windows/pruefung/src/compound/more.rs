// SPDX-License-Identifier: GPL-2.0-or-later
//! Verbunddateien, zweiter Teil: Ersetzen, Zeiten, Zeiger auf nichts, Beschädigtes und mehrere Schreiber. `more.txt` ist von echtem Windows.
use super::*;

#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn StgSetTimes(name: *const u16, created: *const nt::Full, read: *const nt::Full, changed: *const nt::Full) -> u32;
    fn WriteFmtUserTypeStg(storage: u64, format: u32, kind: *const u16) -> u32;
    fn ReadFmtUserTypeStg(storage: u64, format: *mut u32, kind: *mut *mut u16) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
}

/// Alles in einem Strom, lesbar
unsafe fn whole_stream(object: u64, name: &str) -> String {
    let (answer, stream) = open_stream(object, name, READ | ALONE);
    let text = if answer == 0 { read(stream, 5000) } else { format!("{answer:x}") };
    release(stream);
    text
}
unsafe fn fill(object: u64, name: &str, data: &[u8]) -> String {
    let (answer, stream) = new_stream(object, name, CREATE | BOTH | ALONE);
    let text = if answer == 0 { write(stream, data) } else { format!("{answer:x}") };
    release(stream);
    text
}
/// Zeiten eines Eintrags: selbst gesetzt, neu oder keine
unsafe fn times(object: u64, name: &str) -> String {
    list(object).iter().find(|line| line.starts_with(&format!("{name:?}"))).map_or(String::from("fehlt"), |line| line.split("Zeiten ").nth(1).unwrap_or("").split(" Zugriff").next().unwrap_or("").into())
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say {
        ($($text:tt)*) => {{ out.push_str(&format!($($text)*)); out.push('\n'); }};
    }
    let mut folder = [0u16; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let files = Files { folder: String::from_utf16_lossy(&folder[..length]) };
    let (one, two) = ("nyu-verbund3.ole", "nyu-verbund4.ole");
    let whole = BOTH | ALONE;
    const CONVERT: u32 = 0x2_0000;

    // Was es schon gibt: ersetzen und umwandeln
    let (_, root) = files.create(one, CREATE | whole);
    for (label, mode) in [("ohne", whole), ("neu", CREATE | whole), ("um", CONVERT | whole), ("beides", CREATE | CONVERT | whole)] {
        for (what, stream) in [("Strom", true), ("Ordner", false)] {
            destroy(root, "x");
            if stream { fill(root, "x", b"alter Inhalt"); } else {
                let (_, inner) = new_storage(root, "x", whole);
                fill(inner, "y", b"innen");
                release(inner);
            }
            let (a, new) = new_stream(root, "x", mode);
            let told = if a >> 31 == 0 { state(new, 12, 0) } else { format!("{new}") };
            release(new);
            destroy(root, "x");
            if stream { fill(root, "x", b"alter Inhalt"); } else {
                let (_, inner) = new_storage(root, "x", whole);
                fill(inner, "y", b"innen");
                release(inner);
            }
            let (b, new) = new_storage(root, "x", mode);
            let kids = if b >> 31 == 0 { format!("{} {}", names(new), whole_stream(new, "CONTENTS")) } else { format!("{new}") };
            release(new);
            say!("{label} über {what}: Strom {a:x} {told} | Ordner {b:x} {kids}");
        }
    }
    destroy(root, "x");
    fill(root, "x", b"alt");
    let (_, held) = open_stream(root, "x", whole);
    say!("offenes ersetzen {:x} {:x} {}", { let (answer, new) = new_stream(root, "x", CREATE | whole); release(new); answer }, { let (answer, new) = new_stream(root, "x", whole); release(new); answer }, read(held, 3));
    release(held);
    // Zeiger auf nichts und falsche Schalter
    let storage = |number: usize, name: *const u16, mode: u32, first: u32, second: u32, result: *mut u64| ask!(root, number; unsafe extern "system" fn(u64, *const u16, u32, u32, u32, *mut u64) -> u32; root, name, mode, first, second, result);
    let name = wide("n");
    let mut result = 77;
    say!("nichts {:x} {:x} {:x} {:x}", storage(3, null(), whole, 0, 0, &mut result), storage(3, name.as_ptr(), whole, 0, 0, null_mut()), storage(5, null(), whole, 0, 0, &mut result), storage(5, name.as_ptr(), whole, 0, 0, null_mut()));
    say!("vorbehalten {:x} {:x} {:x} {:x} {result}", storage(3, name.as_ptr(), whole, 1, 0, &mut result), storage(3, name.as_ptr(), whole, 0, 1, &mut result), storage(5, name.as_ptr(), whole, 1, 0, &mut result), storage(5, name.as_ptr(), whole, 0, 1, &mut result));
    let open = |number: usize, name: *const u16, between: u64, mode: u32, last: u32, result: *mut u64| if number == 4 {
        ask!(root, 4; unsafe extern "system" fn(u64, *const u16, u64, u32, u32, *mut u64) -> u32; root, name, between, mode, last, result)
    } else {
        ask!(root, 6; unsafe extern "system" fn(u64, *const u16, u64, u32, u64, u32, *mut u64) -> u32; root, name, between, mode, 0, last, result)
    };
    let x = wide("x");
    say!("öffnen {:x} {:x} {:x} {:x} {:x}", open(4, null(), 0, whole, 0, &mut result), open(4, x.as_ptr(), 0, whole, 0, null_mut()), open(4, x.as_ptr(), 0, whole, 1, &mut result), open(6, null(), 0, whole, 0, &mut result), open(6, x.as_ptr(), 0, whole, 1, &mut result));
    say!("Angaben {} {} {} {}", state(root, 17, 2), state(root, 17, 3), state(root, 17, 4), { let (_, stream) = open_stream(root, "x", whole); let line = state(stream, 12, 2); release(stream); line });
    say!("ohne Platz {:x}", ask!(root, 17; unsafe extern "system" fn(u64, *mut u8, u32) -> u32; root, null_mut(), 0));
    say!("aufzählen {:x} {:x}", ask!(root, 11; unsafe extern "system" fn(u64, u32, u64, u32, *mut u64) -> u32; root, 1, 0, 0, &mut result), ask!(root, 11; unsafe extern "system" fn(u64, u32, u64, u32, *mut u64) -> u32; root, 0, 0, 0, null_mut()));
    say!("weg {:x} umbenennen {:x} {:x}", ask!(root, 12; unsafe extern "system" fn(u64, *const u16) -> u32; root, null()), ask!(root, 13; unsafe extern "system" fn(u64, *const u16, *const u16) -> u32; root, null(), x.as_ptr()), ask!(root, 13; unsafe extern "system" fn(u64, *const u16, *const u16) -> u32; root, x.as_ptr(), null()));
    say!("Klasse {:x} kopieren {:x} verschieben {:x} {:x}", ask!(root, 15; unsafe extern "system" fn(u64, *const Guid) -> u32; root, null()), copy_to(root, &[], 0), move_to(root, "x", 0, "y", 0), move_to(root, "x", root, "y", 2));
    say!("fertig {:x} {:x}", commit(root, 9, 32), { let (_, stream) = open_stream(root, "x", whole); let answer = commit(stream, 8, 16); release(stream); answer });
    let (_, stream) = open_stream(root, "x", whole);
    say!("Strom {:x} {:x} {:x} {:x}", ask!(stream, 3; unsafe extern "system" fn(u64, *mut u8, u32, *mut u32) -> u32; stream, null_mut(), 2, null_mut()),
        ask!(stream, 4; unsafe extern "system" fn(u64, *const u8, u32, *mut u32) -> u32; stream, null(), 2, null_mut()),
        ask!(stream, 5; unsafe extern "system" fn(u64, nt::FullSigned, u32, *mut nt::Full) -> u32; stream, 1, 0, null_mut()),
        ask!(stream, 13; unsafe extern "system" fn(u64, *mut u64) -> u32; stream, null_mut()));
    let mut sums = [77u64; 2];
    say!("übertragen {:x} {sums:?}", ask!(stream, 7; unsafe extern "system" fn(u64, u64, nt::Full, *mut nt::Full, *mut nt::Full) -> u32; stream, 0, 5, &mut sums[0], &mut sums[1]));
    // Weit hinaus
    say!("weit {} {} {} {}", seek(stream, 0x1_0000_0000, 0), write(stream, b"x"), state(stream, 12, 1), read(stream, 1));
    say!("groß {:x} {:x} {}", resize(stream, 0x1_0000_0000), resize(stream, 0x8000_0000), state(stream, 12, 1));
    release(stream);
    release(root);

    // Zeiten: was ändert sie
    let some = [0x1_0000_0000u64, 0x2_0000_0000, 0x3_0000_0000];
    let (_, root) = files.create(one, CREATE | whole);
    let (_, inner) = new_storage(root, "o", whole);
    let reset = |label: &str, out: &mut String| {
        out.push_str(&format!("Zeit {label}: {}\n", times(root, "o")));
        set_times(root, Some("o"), some);
    };
    say!("offen setzen {:x}", set_times(root, Some("o"), some));
    reset("offen", &mut out);
    release(inner);
    set_times(root, Some("o"), some);
    let (_, inner) = open_storage(root, "o", whole);
    reset("geöffnet", &mut out);
    fill(inner, "s", b"neu");
    reset("Strom", &mut out);
    let (_, stream) = open_stream(inner, "s", whole);
    write(stream, b"mehr");
    release(stream);
    reset("geschrieben", &mut out);
    set_class(inner, &CLASS);
    reset("Klasse", &mut out);
    rename(inner, "s", "t");
    reset("umbenannt", &mut out);
    destroy(inner, "t");
    reset("gelöscht", &mut out);
    commit(inner, 9, 0);
    reset("fertig", &mut out);
    release(inner);
    reset("zu", &mut out);
    rename(root, "o", "p");
    say!("Zeit umbenannt {}", times(root, "p"));
    let only = |name: &str, which: usize| {
        let name = wide(name);
        let mut places = [null::<u64>(); 3];
        if which < 3 { places[which] = &some[2 - which] }
        ask!(root, 14; unsafe extern "system" fn(u64, *const u16, *const nt::Full, *const nt::Full, *const nt::Full) -> u32; root, name.as_ptr(), places[0], places[1], places[2])
    };
    for which in 0..4 { say!("nur {which}: {:x} {}", only("p", which), times(root, "p")); }
    release(root);
    say!("Datei {:x} {:x}", StgSetTimes(files.path(one).as_ptr(), &some[0], &some[1], &some[2]), StgSetTimes(files.path("nyu-gibts-nicht").as_ptr(), &some[0], &some[1], &some[2]));

    // Wann ein Ordner seine Zeit ändert
    let (_, root) = files.create(one, CREATE | whole);
    fill(root, "s", b"Strom");
    release(new_storage(root, "o", whole).1);
    for (label, mode, change, done) in [("nur geöffnet", whole, false, false), ("geändert und zu", whole, true, false), ("nur fertig", whole, false, true), ("mit Transaktion zu", TRANSACTED | whole, true, false),
        ("mit Transaktion nur fertig", TRANSACTED | whole, false, true), ("mit Transaktion fertig", TRANSACTED | whole, true, true)] {
        set_times(root, Some("o"), some);
        let (_, inner) = open_storage(root, "o", mode);
        if change { fill(inner, "s", b"neu"); }
        if done { commit(inner, 9, 0); }
        let own = state(inner, 17, 1);
        release(inner);
        say!("Zeit {label}: {} {}", own.split("Zeiten ").nth(1).unwrap_or("").split(" Zugriff").next().unwrap_or(""), times(root, "o"));
    }
    set_times(root, Some("o"), some);
    let (_, inner) = open_storage(root, "o", whole);
    let (_, deep) = new_storage(inner, "tief", whole);
    fill(deep, "t", b"t");
    release(deep);
    release(inner);
    say!("Zeit tiefer: {} Strom {:x} {}", times(root, "o"), set_times(root, Some("s"), some), times(root, "s"));
    release(root);

    // Was der Vater darf, was das Kind
    let (_, root) = files.create(one, CREATE | whole);
    fill(root, "s", b"Strom");
    release(new_storage(root, "o", whole).1);
    release(root);
    for mode in [READ | ALONE, WRITE | ALONE, TRANSACTED | READ, TRANSACTED | READ | ALONE, TRANSACTED | WRITE | ALONE] {
        let (_, root) = files.open(one, mode);
        for child in [READ | ALONE, WRITE | ALONE, whole, TRANSACTED | READ | ALONE, TRANSACTED | whole, TRANSACTED | BOTH] {
            let ((a, stream), (b, storage)) = (open_stream(root, "s", child), open_storage(root, "o", child));
            let line = if a == 0 { write(stream, b"S") } else { String::new() };
            let more = if b == 0 { let (answer, new) = new_stream(storage, "neu", whole); release(new); format!("{answer:x} {:x}", commit(storage, 9, 0)) } else { String::new() };
            release(stream);
            release(storage);
            let (c, new) = new_stream(root, "neu", child);
            release(new);
            say!("{mode:x} Kind {child:x}: Strom {a:x} {line} Ordner {b:x} {more} neu {c:x}");
        }
        say!("{mode:x}: {:x} {:x} {:x} {:x}", set_class(root, &CLASS), destroy(root, "neu"), rename(root, "s", "s2"), commit(root, 9, 0));
        release(root);
    }

    // Kopieren über Vorhandenes, mit Offenem und Ausnahmen beim Namen
    files.gone(two);
    let ((_, root), (_, target)) = (files.create(one, CREATE | whole), files.create(two, CREATE | whole));
    for (place, text) in [(root, &b"von hier"[..]), (target, &b"schon da, und laenger"[..])] {
        fill(place, "s", text);
        fill(place, "t", text);
        let (_, inner) = new_storage(place, "o", whole);
        fill(inner, if place == root { "eins" } else { "zwei" }, text);
        fill(inner, "s", text);
        if place == root { set_class(inner, &CLASS); }
        release(inner);
    }
    let without = |target: u64, names: &[&str]| {
        let texts: Vec<Vec<u16>> = names.iter().map(|name| wide(name)).collect();
        let list: Vec<nt::Word> = texts.iter().map(|text| text.as_ptr() as usize as nt::Word).chain([0]).collect();
        ask!(root, 7; unsafe extern "system" fn(u64, u32, *const Guid, u64, u64) -> u32; root, 0, null(), list.as_ptr() as u64, target)
    };
    say!("ohne S und eins {:x} {} {} {}", without(target, &["S", "eins"]), whole_stream(target, "s"), whole_stream(target, "t"), { let (_, inner) = open_storage(target, "o", whole); let line = format!("{} {} {}", names(inner), whole_stream(inner, "s"), state(inner, 17, 1)); release(inner); line });
    let (_, held) = open_stream(root, "s", whole);
    say!("Quelle offen {:x} {}", copy_to(root, &[], target), whole_stream(target, "s"));
    release(held);
    fill(target, "s", b"alt");
    let (_, held) = open_stream(target, "s", whole);
    say!("Ziel offen {:x} {} {}", copy_to(root, &[], target), read(held, 50), whole_stream(target, "t"));
    release(held);
    destroy(target, "o");
    fill(target, "o", b"Strom statt Ordner");
    say!("andere Art {:x} {}", copy_to(root, &[], target), names(target));
    // Verschieben auf Vorhandenes und im selben Ordner
    say!("verschieben {:x} {} {}", move_to(root, "s", target, "t", 0), names(root), whole_stream(target, "t"));
    fill(root, "s", b"wieder");
    say!("selber Ordner {:x} {:x} {:x} {}", move_to(root, "s", root, "s", 0), move_to(root, "s", root, "neu", 0), move_to(root, "neu", root, "doppelt", 1), names(root));
    say!("in sich {:x} {}", { let (_, inner) = open_storage(root, "o", whole); let answer = move_to(root, "o", inner, "o", 0); release(inner); answer }, names(root));
    // Eine Aufzählung überlebt ihren Speicher nicht
    let (_, inner) = open_storage(root, "o", whole);
    let mut all = 77;
    ask!(inner, 11; unsafe extern "system" fn(u64, u32, u64, u32, *mut u64) -> u32; inner, 0, 0, 0, &mut all);
    let next = |all: u64, count: u32, states: *mut u8, got: *mut u32| ask!(all, 3; unsafe extern "system" fn(u64, u32, *mut u8, *mut u32) -> u32; all, count, states, got);
    let (mut states, mut got): ([State; 3], u32) = (core::mem::zeroed(), 77);
    say!("nichts {:x} {got} {:x} {:x}", next(all, 0, states.as_mut_ptr().cast(), &mut got), next(all, 1, null_mut(), &mut got), next(all, 2, states.as_mut_ptr().cast(), null_mut()));
    say!("danach {}", release(inner));
    say!("allein {:x} {got}", next(all, 1, states.as_mut_ptr().cast(), &mut got));
    release(all);
    release(root);
    release(target);

    // Mehrere Schreiber
    let (_, root) = files.create(one, CREATE | whole);
    fill(root, "a", &sample(5000, 1));
    release(root);
    let ((a, first), (b, second)) = (files.open(one, TRANSACTED | BOTH | FREE), files.open(one, TRANSACTED | BOTH | FREE));
    fill(first, "erster", b"1");
    fill(second, "zweiter", b"2");
    say!("beide {a:x} {b:x}: {:x} {:x} {:x}", commit(first, 9, 2), commit(second, 9, 2), commit(second, 9, 0));
    fill(first, "nochmal", b"3");
    say!("wieder {:x} {}", commit(first, 9, 2), names(first));
    release(first);
    release(second);
    let (_, root) = files.open(one, READ | ALONE);
    say!("bleibt {} {}", names(root), whole_stream(root, "a"));
    release(root);

    // Einfache Art
    const SIMPLE: u32 = 0x800_0000;
    let (answer, root) = files.create(two, SIMPLE | CREATE | whole);
    say!("einfach {answer:x} {}", state(root, 17, 1));
    release(root);
    for mode in [SIMPLE | whole, SIMPLE | READ | ALONE] {
        let (answer, root) = files.open(two, mode);
        release(root);
        say!("einfach öffnen {mode:x}: {answer:x}");
    }
    // Umwandeln, was schon eine ist
    let (answer, root) = files.create(one, CONVERT | whole);
    say!("umwandeln {answer:x} {}", if answer >> 31 == 0 { names(root) } else { String::new() });
    release(root);
    files.put(two, b"nur Text");
    let (answer, root) = files.create(two, CONVERT | TRANSACTED | whole);
    say!("umwandeln mit Transaktion {answer:x} {} {}", names(root), whole_stream(root, "CONTENTS"));
    release(root);
    say!("nicht fertig: {:x} {}", StgIsStorageFile(files.path(two).as_ptr()), files.get(two).len());

    // Klasse und Art in Worten
    let (_, root) = files.create(two, CREATE | whole);
    let own = RegisterClipboardFormatW(wide("Nyu Verbund").as_ptr());
    let mut class = [7; 16];
    say!("Klasse {:x} {} ohne Zeiger {:x} {:x}", ReadClassStg(root, &mut class), { class[0] }, ReadClassStg(root, null_mut()), ReadClassStg(0, &mut class));
    let read_kind = |format: Option<&mut u32>, text: bool| {
        let mut kind = null_mut();
        let answer = ReadFmtUserTypeStg(root, format.map_or(null_mut(), |format| format), if text { &mut kind } else { null_mut() });
        let line = if kind.is_null() { String::from("nichts") } else {
            let units: Vec<u16> = (0..).map(|i| *kind.add(i)).take_while(|&c| c != 0).collect();
            CoTaskMemFree(kind);
            String::from_utf16_lossy(&units)
        };
        format!("{answer:x} {line:?}")
    };
    say!("Art {}", read_kind(Some(&mut 0), true));
    for (format, text) in [(1, "Text"), (own, "Eigene Art mit Ünterschied"), (0, "ohne"), (3, "")] {
        let answer = WriteFmtUserTypeStg(root, format, wide(text).as_ptr());
        let mut back = 77;
        let line = read_kind(Some(&mut back), true);
        let (_, stream) = open_stream(root, "\u{1}CompObj", READ | ALONE);
        let mut data = [0u8; 300];
        let mut count = 0;
        ask!(stream, 3; unsafe extern "system" fn(u64, *mut u8, u32, *mut u32) -> u32; stream, data.as_mut_ptr(), 300, &mut count);
        release(stream);
        say!("Art {answer:x} {line} {} | {count} {:x?}", back == format, &data[..count as usize]);
    }
    say!("nur Format {} nur Text {} Klasse danach {}", read_kind(Some(&mut 0), false), read_kind(None, true), { ReadClassStg(root, &mut class); class[0] });
    WriteClassStg(root, &CLASS);
    let (_, stream) = open_stream(root, "\u{1}CompObj", READ | ALONE);
    say!("Klasse im Strom {}", { seek(stream, 12, 0); read(stream, 1) });
    release(stream);
    WriteFmtUserTypeStg(root, 1, wide("Text").as_ptr());
    say!("Strom neu {}", { let (_, stream) = open_stream(root, "\u{1}CompObj", READ | ALONE); seek(stream, 12, 0); let line = read(stream, 1); release(stream); line });
    say!("nichts {:x} {:x}", WriteClassStg(root, null()), WriteFmtUserTypeStg(root, 1, null()));
    release(root);
    files.put(one, b"kein Verbund");
    let missing = [GetClassFile(files.path("nyu-gibts-nicht.ole").as_ptr(), &mut class), GetClassFile(files.path(one).as_ptr(), &mut class), GetClassFile(files.path(two).as_ptr(), &mut class)];
    say!("Klasse der Datei {missing:x?} {}", class[0]);

    // Eine andere Datei dafür
    files.gone(one);
    let (_, root) = files.create(two, CREATE | TRANSACTED | whole);
    fill(root, "a", b"da");
    commit(root, 9, 0);
    fill(root, "b", b"noch nicht fertig");
    let (answer, switch) = query(root, own_kind(18));
    let to = wide(&format!("{}{one}", files.folder));
    say!("wechseln {answer:x} {:x}", ask!(switch, 3; unsafe extern "system" fn(u64, *const u16) -> u32; switch, to.as_ptr()));
    release(switch);
    fill(root, "c", b"danach");
    say!("fertig {:x} {}", commit(root, 9, 0), state(root, 17, 0));
    release(root);
    for name in [one, two] {
        let (answer, root) = files.open(name, READ | ALONE);
        say!("{answer:x} {}", names(root));
        release(root);
    }

    // Im Arbeitsspeicher: was geht noch
    let mut bytes = 77;
    CreateILockBytesOnHGlobal(0, 1, &mut bytes);
    let mut root = 77;
    say!("leer öffnen {:x}", StgOpenStorageOnILockBytes(bytes, 0, whole, 0, 0, &mut root));
    for mode in [whole, TRANSACTED | whole, CREATE | BOTH, CONVERT | whole, CREATE | TRANSACTED | BOTH, CREATE | TRANSACTED | whole, CREATE | whole] {
        let answer = StgCreateDocfileOnILockBytes(bytes, mode, 0, &mut root);
        say!("anlegen {mode:x}: {answer:x} {}", if answer == 0 { state(root, 17, 0) } else { format!("{root}") });
        if answer == 0 { release(root); }
        say!("  {}", state(bytes, 9, 1));
    }
    for mode in [READ | ALONE, READ | NO_WRITERS, whole, BOTH | FREE, TRANSACTED | BOTH | FREE, GONE | whole] {
        let answer = StgOpenStorageOnILockBytes(bytes, 0, mode, 0, 0, &mut root);
        say!("öffnen {mode:x}: {answer:x}");
        if answer == 0 { release(root); }
    }
    let mut second = 77;
    say!("zweimal {:x} {:x}", StgOpenStorageOnILockBytes(bytes, 0, whole, 0, 0, &mut root), StgOpenStorageOnILockBytes(bytes, 0, whole, 0, 0, &mut second));
    if second > 1000 { release(second); }
    release(root);
    say!("sperren {:x} {:x} spülen {:x}", ask!(bytes, 7; unsafe extern "system" fn(u64, nt::Full, nt::Full, u32) -> u32; bytes, 0, 1, 2), ask!(bytes, 8; unsafe extern "system" fn(u64, nt::Full, nt::Full, u32) -> u32; bytes, 0, 1, 2), ask!(bytes, 5; unsafe extern "system" fn(u64) -> u32; bytes));
    say!("nichts {:x} {:x} {:x}", CreateILockBytesOnHGlobal(0, 1, null_mut()), StgIsStorageILockBytes(0), StgCreateDocfileOnILockBytes(0, whole, 0, &mut root));
    release(bytes);

    // Beschädigt: was wird aus der Datei
    let (_, root) = files.create(two, CREATE | whole);
    fill(root, "gross", &sample(9000, 4));
    fill(root, "klein", b"wenig");
    release(new_storage(root, "o", whole).1);
    release(root);
    let good = files.get(two);
    let mut damage = |label: &str, change: &dyn Fn(&mut Vec<u8>)| {
        let mut data = good.clone();
        change(&mut data);
        files.put(two, &data);
        let (answer, root) = files.open(two, READ | ALONE);
        let line = if answer == 0 { format!("{} | {} | {}", names(root), whole_stream(root, "klein"), whole_stream(root, "gross")) } else { String::new() };
        say!("kaputt {label}: ist eine {:x}, öffnen {answer:x} {line}", StgIsStorageFile(files.path(two).as_ptr()));
        release(root);
    };
    damage("heil", &|_| {});
    damage("nur Kennung", &|data| data.truncate(8));
    damage("nur Kopf", &|data| data.truncate(512));
    damage("halber Kopf", &|data| data.truncate(300));
    damage("Fassung 9", &|data| data[26] = 9);
    damage("Nebenfassung", &|data| data[24] = 0x21);
    damage("Reihenfolge", &|data| data[28] = 0);
    damage("Block 8", &|data| data[30] = 8);
    damage("kleiner Block 7", &|data| data[32] = 7);
    damage("Grenze", &|data| data[57] = 0x20);
    damage("Klasse im Kopf", &|data| data[9] = 5);
    damage("Verzeichnis weit weg", &|data| data[48..52].copy_from_slice(&0x1000u32.to_le_bytes()));
    damage("Tabelle weit weg", &|data| data[76..80].copy_from_slice(&0x1000u32.to_le_bytes()));
    damage("eine Tabelle zu viel", &|data| data[44] = 2);
    damage("Liste weit weg", &|data| { data[44] = 200; data[68..72].copy_from_slice(&0x1000u32.to_le_bytes()); });
    // Wo im Verzeichnis was steht, entscheidet jeder selbst.
    let entry = |data: &[u8], name: &str| {
        let wanted: Vec<u8> = name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        let first = (data[48] as usize + 1) * 512;
        (first..data.len()).step_by(128).find(|&at| data[at..].starts_with(&wanted)).unwrap_or(0)
    };
    damage("Strom beginnt weit weg", &|data| { let at = entry(data, "gross"); data[at + 116..at + 120].copy_from_slice(&0x1000u32.to_le_bytes()); });
    damage("Strom zu groß", &|data| { let at = entry(data, "gross"); data[at + 121] = 0x7f; });
    damage("kleiner Strom zu groß", &|data| { let at = entry(data, "klein"); data[at + 121] = 1; });
    damage("Strom im Kreis", &|data| { let at = entry(data, "gross"); let start = data[at + 116] as usize; let table = (data[76] as usize + 1) * 512; data[table + start * 4..table + start * 4 + 4].copy_from_slice(&(start as u32).to_le_bytes()); });
    damage("Art 7", &|data| { let at = entry(data, "gross"); data[at + 66] = 7; });
    damage("Wurzel fehlt", &|data| { let at = entry(data, "Root Entry"); data[at + 66] = 1; });
    // Was andere mit der Datei tun dürfen, solange sie offen ist
    files.put(two, &good);
    for make in [false, true] {
        for transacted in [0, TRANSACTED] {
            for access in [READ, WRITE, BOTH] {
                for share in [ALONE, NO_WRITERS, 0x30, FREE] {
                    let mode = access | share | transacted;
                    if make { files.gone(two); }
                    let (answer, root) = if make { files.create(two, CREATE | mode) } else { files.open(two, mode) };
                    if answer != 0 {
                        continue;
                    }
                    let others = [(0x8000_0000, 7), (0x4000_0000, 7), (0x8000_0000, 1), (0x8000_0000, 3), (0x1_0000, 7)].map(|(access, share)| {
                        let file = CreateFileW(files.path(two).as_ptr(), access, share, 0, 3, 0, 0);
                        CloseHandle(file);
                        file as i32 != -1
                    });
                    say!("offen {make} {mode:x}: ist eine {:x}, lesen, schreiben, lesen ohne Schreiber, lesen mit Schreiber, löschen {others:?} leer {}", StgIsStorageFile(files.path(two).as_ptr()), files.get(two).is_empty());
                    release(root);
                }
            }
        }
    }
    // Zweimal dieselbe Datei: Jede Zeile ist, wie sie schon offen ist, jede Spalte, wie jemand sie noch öffnen will.
    files.put(two, &good);
    let modes = [0x10, 0x20, 0x11, 0x12, 0x1_0010, 0x1_0020, 0x1_0030, 0x1_0040, 0x1_0011, 0x1_0021, 0x1_0031, 0x1_0041, 0x1_0012, 0x1_0022, 0x1_0032, 0x1_0042];
    say!("zweimal {modes:x?}");
    for first in modes {
        let (answer, root) = files.open(two, first);
        let line: Vec<u32> = modes.iter().map(|&second| { let (answer, other) = files.open(two, second); release(other); answer & 0xffff }).collect();
        let (made, other) = files.create(two, CREATE | whole);
        release(other);
        say!("zweimal {first:x} {answer:x}: {line:x?} neu {made:x}");
        release(root);
        files.put(two, &good);
    }
    // Umwandeln und Schreiben im Speicher, danach die Größe
    let mut bytes = 77;
    CreateILockBytesOnHGlobal(0, 1, &mut bytes);
    let (answer, inner) = { let mut root = 77; (StgCreateDocfileOnILockBytes(bytes, CREATE | whole, 0, &mut root), root) };
    let times = |object: u64| state(object, 17, 1);
    say!("Zeiten im Speicher {answer:x} {} {:x} {}", times(inner), set_times(inner, None, some), times(inner));
    release(inner);
    release(bytes);
    // Verschieben auf einen Ordner, den es schon gibt, und Texte, die nicht in die alte Tabelle passen
    let (_, root) = files.create(one, CREATE | whole);
    for name in ["a", "b"] {
        let (_, inner) = new_storage(root, name, whole);
        fill(inner, name, b"x");
        release(inner);
    }
    let (_, target) = files.create(two, CREATE | whole);
    release(new_storage(target, "a", whole).1);
    say!("Ordner auf Ordner {:x} {}", move_to(root, "a", target, "a", 0), { let (_, inner) = open_storage(target, "a", whole); let line = names(inner); release(inner); line });
    say!("doppelt {:x} {:x} {:x}", move_to(root, "a", root, "b", 1), move_to(root, "a", root, "A", 1), move_to(root, "a", root, "b", 0));
    fill(root, "s", b"neu");
    fill(root, "t", b"alt und lang");
    say!("Strom auf Strom {:x} {}, andere Art {:x} {:x}", move_to(root, "s", root, "t", 1), whole_stream(root, "t"), move_to(root, "s", root, "a", 1), move_to(root, "a", root, "s", 1));
    let answer = WriteFmtUserTypeStg(target, 1, wide("Привет").as_ptr());
    say!("fremde Schrift {answer:x} {} {}", read_kind_of(target), dump(target, "\u{1}CompObj"));
    release(root);
    release(target);
    files.gone(one);
    files.gone(two);
    let all = letters();
    say!("Buchstaben {} Summe {:x}", all.lines().count(), all.bytes().fold(7u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte.into())));
    out
}
unsafe fn read_kind_of(storage: u64) -> String {
    let mut kind = null_mut();
    let answer = ReadFmtUserTypeStg(storage, null_mut(), &mut kind);
    if kind.is_null() {
        return format!("{answer:x}");
    }
    let units: Vec<u16> = (0..).map(|i| *kind.add(i)).take_while(|&c| c != 0).collect();
    CoTaskMemFree(kind);
    format!("{answer:x} {:?}", String::from_utf16_lossy(&units))
}
unsafe fn dump(storage: u64, name: &str) -> String {
    let (_, stream) = open_stream(storage, name, READ | ALONE);
    let (mut data, mut count) = ([0u8; 300], 0);
    ask!(stream, 3; unsafe extern "system" fn(u64, *mut u8, u32, *mut u32) -> u32; stream, data.as_mut_ptr(), 300, &mut count);
    release(stream);
    format!("{:x?}", &data[..count as usize])
}
const fn own_kind(number: u8) -> Guid {
    own(number)
}
/// Welche Buchstaben bei Namen als gleich gelten, anders als `nt::upper`
pub(super) unsafe fn letters() -> String {
    let mut out = String::new();
    let (mut bytes, mut root) = (0, 0);
    CreateILockBytesOnHGlobal(0, 1, &mut bytes);
    StgCreateDocfileOnILockBytes(bytes, CREATE | BOTH | ALONE, 0, &mut root);
    let same = |a: u16, b: u16| {
        let (a, b, mut result) = ([a, 0], [b, 0], 0);
        ask!(root, 3; unsafe extern "system" fn(u64, *const u16, u32, u32, u32, *mut u64) -> u32; root, a.as_ptr(), BOTH | ALONE, 0, 0, &mut result);
        release(result);
        let answer = ask!(root, 4; unsafe extern "system" fn(u64, *const u16, u64, u32, u32, *mut u64) -> u32; root, b.as_ptr(), 0, BOTH | ALONE, 0, &mut result);
        if answer == 0 { release(result); }
        ask!(root, 12; unsafe extern "system" fn(u64, *const u16) -> u32; root, a.as_ptr());
        answer == 0
    };
    for c in 0x80..0xffffu16 {
        let ours = nt::upper(c);
        let plain = char::from_u32(c.into()).and_then(|c| { let mut all = c.to_uppercase(); let first = all.next(); if all.next().is_none() { first } else { None } }).map_or(c, |c| c as u32 as u16);
        for (other, wanted) in [(ours, true), (plain, plain == ours)] {
            if other != c && same(c, other) != wanted { out.push_str(&format!("{c:x} {other:x} soll {wanted}\n")); }
        }
    }
    release(root);
    release(bytes);
    out
}
