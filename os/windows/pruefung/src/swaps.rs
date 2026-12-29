// SPDX-License-Identifier: GPL-2.0-or-later
//! Ersatzschriften in DirectWrite. Welche Schriften es gibt, hängt vom PC ab, geprüft wird deshalb nur, was überall gleich sein muss.
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryA(name: *const u8) -> u64;
    fn GetFileAttributesA(name: *const u8) -> u32;
    fn GetProcAddress(library: u64, name: *const u8) -> u64;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn SystemParametersInfoW(action: u32, number: u32, target: *mut u32, change: u32) -> i32;
}
type Guid = (u32, u16, u16, [u8; 8]);
const FACTORY_2: Guid = (0x0439_fc60, 0xca44, 0x4994, [0x8d, 0xee, 0x3a, 0x9a, 0xf7, 0xb7, 0x32, 0xec]);
type Object = *mut *const usize;

/// Unser Text. `step` = so viele Zeichen gibt er höchstens auf einmal her.
#[repr(C)]
struct Source {
    table: *const usize,
    text: *const u16,
    length: u32,
    step: u32,
}
unsafe extern "system" fn query(this: *mut Source, kind: *const Guid, result: *mut *mut Source) -> u32 {
    let known = matches!((*kind).0, 0 | 0x688e_1a58); // IUnknown und IDWriteTextAnalysisSource
    result.write(if known { this } else { null_mut() });
    if known { 0 } else { 0x8000_4002 }
}
unsafe extern "system" fn count(_this: *mut Source) -> u32 {
    1
}
unsafe extern "system" fn text(this: *mut Source, at: u32, part: *mut *const u16, length: *mut u32) -> u32 {
    let source = &*this;
    let left = source.length.saturating_sub(at).min(source.step);
    part.write(if left == 0 { null() } else { source.text.add(at as usize) });
    length.write(left);
    0
}
unsafe extern "system" fn before(_this: *mut Source, _at: u32, part: *mut *const u16, length: *mut u32) -> u32 {
    part.write(null());
    length.write(0);
    0
}
unsafe extern "system" fn direction(_this: *mut Source) -> u32 {
    0
}
unsafe extern "system" fn language(this: *mut Source, _at: u32, length: *mut u32, name: *mut *const u16) -> u32 {
    static GERMAN: [u16; 6] = [b'd' as u16, b'e' as u16, b'-' as u16, b'D' as u16, b'E' as u16, 0];
    length.write((*this).length);
    name.write(GERMAN.as_ptr());
    0
}
unsafe extern "system" fn digits(this: *mut Source, _at: u32, length: *mut u32, digits: *mut *mut ()) -> u32 {
    length.write((*this).length);
    digits.write(null_mut());
    0
}
macro_rules! call {
    ($object:expr, $at:literal; ($($kind:ty),*) -> $result:ty; $($value:expr),*) => {{
        let object: Object = $object;
        let method = core::mem::transmute::<usize, unsafe extern "system" fn(Object $(, $kind)*) -> $result>((*object).add($at).read());
        method(object $(, $value)*)
    }};
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say { ($($part:tt)*) => { { out += &format!($($part)*); out.push('\n'); } } }
    let create = GetProcAddress(LoadLibraryA(c"dwrite.dll".as_ptr().cast()), c"DWriteCreateFactory".as_ptr().cast());
    let create = core::mem::transmute::<usize, unsafe extern "system" fn(u32, *const Guid, *mut Object) -> u32>(create as usize);
    let (mut factory, mut fallback, mut fonts, mut family, mut names) = (null_mut(), null_mut(), null_mut(), null_mut(), null_mut());
    say!("Fabrik {:x}", create(1, &FACTORY_2, &mut factory));
    say!("Ersatz {:x} {}", call!(factory, 26; (*mut Object) -> u32; &mut fallback), !fallback.is_null());
    // Irgendeine Familie, die „a“ kennt
    call!(factory, 3; (*mut Object, i32) -> u32; &mut fonts, 0);
    let mut name = Vec::new();
    for at in 0..call!(fonts, 3; () -> u32;) {
        call!(fonts, 4; (u32, *mut Object) -> u32; at, &mut family);
        let (mut font, mut has) = (null_mut(), 0);
        call!(family, 7; (u32, u32, u32, *mut Object) -> u32; 400, 5, 0, &mut font);
        call!(font, 12; (u32, *mut i32) -> u32; 'a'.into(), &mut has);
        let symbol = call!(font, 7; () -> i32;);
        call!(font, 2; () -> u32;);
        if has != 0 && symbol == 0 {
            call!(family, 6; (*mut Object) -> u32; &mut names);
            name = alloc::vec![0u16; 100];
            call!(names, 8; (u32, *mut u16, u32) -> u32; 0, name.as_mut_ptr(), 100);
            call!(names, 2; () -> u32;);
            call!(family, 2; () -> u32;);
            break;
        }
        call!(family, 2; () -> u32;);
    }
    let table = [query as *const () as usize, count as *const () as usize, count as *const () as usize, text as *const () as usize, before as *const () as usize, direction as *const () as usize, language as *const () as usize, digits as *const () as usize];
    let missing = [0xe123u16, 0xe124, 0xe125];
    for (what, words, named, from, length, step) in [("Text", "Hallo Welt".encode_utf16().collect::<Vec<_>>(), true, 0u32, 10u32, 99u32), ("in Stücken", "Hallo Welt".encode_utf16().collect(), true, 0, 10, 3),
        ("Mitte", "Hallo Welt".encode_utf16().collect(), true, 2, 4, 99), ("ohne Familie", "Hallo".encode_utf16().collect(), false, 0, 5, 99), ("unbekannte Familie", "Hallo".encode_utf16().collect(), true, 0, 5, 99),
        ("leer", Vec::new(), true, 0, 0, 99), ("eigene Zeichen", missing.to_vec(), true, 0, 3, 99)] {
        let mut source = Source { table: table.as_ptr(), text: words.as_ptr(), length: words.len() as u32, step };
        let other: Vec<u16> = "Gibt es nicht\0".encode_utf16().collect();
        let base = if !named { null() } else if what == "unbekannte Familie" { other.as_ptr() } else { name.as_ptr() };
        let (mut mapped, mut font, mut scale) = (77u32, null_mut(), 7.0f32);
        let status = call!(fallback, 3; (*mut Source, u32, u32, Object, *const u16, u32, u32, u32, *mut u32, *mut Object, *mut f32) -> u32;
            &mut source, from, length, null_mut(), base, 400, 0, 5, &mut mapped, &mut font, &mut scale);
        let mut has = 0;
        if !font.is_null() && !words.is_empty() {
            call!(font, 12; (u32, *mut i32) -> u32; words[from as usize].into(), &mut has);
        }
        // Eigene Zeichen kennt hier vielleicht eine Schrift, dort nicht.
        if what == "eigene Zeichen" {
            say!("{what}: {status:x} {}", mapped > 0);
        } else {
            say!("{what}: {status:x} {mapped} {} {has}", !font.is_null());
        }
        if !font.is_null() {
            call!(font, 2; () -> u32;);
        }
    }
    // Namen, die Programme fest eingebaut haben: gefunden, und die Familie nennt sie selbst
    for wanted in ["Arial", "segoe ui", "Consolas", "Courier New", "Tahoma", "Verdana", "Segoe Fluent Icons", "Segoe MDL2 Assets", "Gibt es nicht"] {
        let wide: Vec<u16> = wanted.encode_utf16().chain([0]).collect();
        let (mut at, mut exists, mut named) = (0u32, 0i32, false);
        let status = call!(fonts, 5; (*const u16, *mut u32, *mut i32) -> u32; wide.as_ptr(), &mut at, &mut exists);
        if exists != 0 {
            call!(fonts, 4; (u32, *mut Object) -> u32; at, &mut family);
            call!(family, 6; (*mut Object) -> u32; &mut names);
            for number in 0..call!(names, 3; () -> u32;) {
                let mut text = [0u16; 100];
                call!(names, 8; (u32, *mut u16, u32) -> u32; number, text.as_mut_ptr(), 100);
                named |= String::from_utf16_lossy(&text).trim_end_matches('\0').eq_ignore_ascii_case(wanted);
            }
            call!(names, 2; () -> u32;);
            // Die Zeichen für Fensterknöpfe, die Firefox und andere daraus holen: klein, groß, zurück, zu, danach dieselben für hohen Kontrast
            if wanted.ends_with("Icons") || wanted.ends_with("Assets") {
                let mut font = null_mut();
                call!(family, 7; (u32, u32, u32, *mut Object) -> u32; 400, 5, 0, &mut font);
                let known = [0xe921, 0xe922, 0xe923, 0xe8bb, 0xef2d, 0xef2e, 0xef2f, 0xef2c].map(|code| {
                    let mut has = 0;
                    call!(font, 12; (u32, *mut i32) -> u32; code, &mut has);
                    has
                });
                say!("{wanted}: Fensterknöpfe {known:?}");
                call!(font, 2; () -> u32;);
            }
            call!(family, 2; () -> u32;);
        }
        say!("{wanted}: {status:x} {exists} {named}");
    }
    // Ob es die Methode gibt oder nicht: Sie setzt nur das Ergebnis und lässt die Werte davor in Ruhe. NyuOS schrieb einmal in den Namen der
    // Sprache, damit stürzte in Firefox jeder Tab ab, dem ein Zeichen fehlte.
    let family: Vec<u16> = "Arial\0".encode_utf16().collect();
    let mut language: Vec<u16> = "de-DE\0\0\0\0\0".encode_utf16().collect();
    let own = language.clone();
    let (start, length) = (language.as_mut_ptr(), language.len());
    let mut told = |what: &str, status: u32, result: Object| {
        let fits = result as usize != 7 && result.is_null() == ((status as i32) < 0);
        out += &format!("{what}: Ergebnis {fits}, Sprache {}\n", core::slice::from_raw_parts(start, length) == own);
        start.copy_from_nonoverlapping(own.as_ptr(), length);
        if fits && !result.is_null() {
            call!(result, 2; () -> u32;);
        }
    };
    let fresh = 7 as Object;
    let mut result = fresh;
    let status = call!(factory, 15; (*const u16, Object, u32, u32, u32, f32, *mut u16, *mut Object) -> u32;
        family.as_ptr(), null_mut(), 400, 0, 5, 16.0, start, &mut result);
    told("Textformat", status, result);
    result = fresh;
    let status = call!(factory, 22; (u32, *mut u16, i32, *mut Object) -> u32; 0, start, 1, &mut result);
    told("Ziffern", status, result);
    for (what, at) in [("Typografie", 16), ("GDI", 17), ("Auswertung", 21)] {
        result = fresh;
        let method = core::mem::transmute::<usize, unsafe extern "system" fn(Object, *mut Object) -> u32>((*factory).add(at).read());
        let status = method(factory, &mut result);
        told(what, status, result);
    }
    // Geglättet, und zwar mit ClearType, Streifen rot zuerst. Danach entscheiden Programme, ob Zeichen zwischen zwei Bildpunkten stehen dürfen.
    for action in [0x4a, 0x200a, 0x2012, 0x1048] {
        let mut value = 77;
        let status = SystemParametersInfoW(action, 0, &mut value, 0);
        say!("Glättung {action:x}: {status} {value}");
    }
    let mut contrast = 77;
    let status = SystemParametersInfoW(0x200c, 0, &mut contrast, 0);
    say!("Kontrast: {status} {}", (1000..=2200).contains(&contrast));
    for object in [fallback, fonts, factory] {
        call!(object, 2; () -> u32;);
    }
    out
}

/// Die Emojis, die NyuOS mitbringt. Wer die Schrift nicht hat, prüft hier nichts.
pub unsafe fn emojis() {
    const FACE_4: Guid = (0x27f2_a904, 0x4eb8, 0x441d, [0x96, 0x78, 0x05, 0x63, 0xf5, 0x3e, 0x3e, 0x2f]);
    let create = GetProcAddress(LoadLibraryA(c"dwrite.dll".as_ptr().cast()), c"DWriteCreateFactory".as_ptr().cast());
    let create = core::mem::transmute::<usize, unsafe extern "system" fn(u32, *const Guid, *mut Object) -> u32>(create as usize);
    let (mut factory, mut fallback, mut fonts) = (null_mut(), null_mut(), null_mut());
    create(1, &FACTORY_2, &mut factory);
    call!(factory, 26; (*mut Object) -> u32; &mut fallback);
    call!(factory, 3; (*mut Object, i32) -> u32; &mut fonts, 0);
    let (mut at, mut exists) = (0, 0);
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    call!(fonts, 5; (*const u16, *mut u32, *mut i32) -> u32; wide("Noto Color Emoji").as_ptr(), &mut at, &mut exists);
    // Gibt es die Datei, muss es auch die Familie geben. Sonst überspränge sich die Prüfung von selbst.
    assert!(exists != 0 || GetFileAttributesA(c"C:\\Windows\\Fonts\\Noto3D.ttf".as_ptr().cast()) == u32::MAX);
    if exists != 0 {
        // Beim Durchzählen fehlt sie, sonst malt Firefox damit schwarze Kästen. Öffnen lässt sie sich trotzdem.
        assert!(at >= call!(fonts, 3; () -> u32;));
        let mut family = null_mut();
        assert!(call!(fonts, 4; (u32, *mut Object) -> u32; at, &mut family) == 0);
        call!(family, 2; () -> u32;);
        let table = [query as *const () as usize, count as *const () as usize, count as *const () as usize, text as *const () as usize, before as *const () as usize, direction as *const () as usize, language as *const () as usize, digits as *const () as usize];
        // Text und welche Stücke bunt sind. Ziffern und das Leerzeichen hat die bunte Schrift auch, bekommen darf sie die nur auf Wunsch.
        for (words, wanted) in [("a✨b", &[(1, false), (1, true), (1, false)][..]), ("12 3", &[(4, false)]), ("5\u{fe0f}\u{20e3}5", &[(3, true), (1, false)]), ("👩🏽‍💻❤\u{fe0f}", &[(9, true)]),
            ("🇩🇪", &[(4, true)]), ("🏴\u{e0067}\u{e0062}\u{e007f} x", &[(8, true), (2, false)])] {
            let units: Vec<u16> = words.encode_utf16().collect();
            let mut source = Source { table: table.as_ptr(), text: units.as_ptr(), length: units.len() as u32, step: 99 };
            let mut from = 0;
            for &(length, colored) in wanted {
                let (mut mapped, mut font, mut scale) = (0u32, null_mut(), 0.0f32);
                call!(fallback, 3; (*mut Source, u32, u32, Object, *const u16, u32, u32, u32, *mut u32, *mut Object, *mut f32) -> u32;
                    &mut source, from, units.len() as u32 - from, null_mut(), wide("Arial").as_ptr(), 400, 0, 5, &mut mapped, &mut font, &mut scale);
                assert!((mapped, call!(font, 18; () -> i32;) != 0) == (length, colored), "{words} ab {from}: {mapped}");
                call!(font, 2; () -> u32;);
                from += mapped;
            }
        }
        let (mut family, mut font, mut face, mut newer) = (null_mut(), null_mut(), null_mut(), null_mut());
        call!(fonts, 4; (u32, *mut Object) -> u32; at, &mut family);
        call!(family, 7; (u32, u32, u32, *mut Object) -> u32; 400, 5, 0, &mut font);
        call!(font, 13; (*mut Object) -> u32; &mut face);
        assert!(call!(face, 0; (*const Guid, *mut Object) -> u32; &FACE_4, &mut newer) == 0 && call!(newer, 30; () -> i32;) == 1);
        // Jede Größe bekommt das kleinste Bild, das reicht. Ziffern haben allein keins.
        let mut glyphs = [0u16; 2];
        call!(newer, 11; (*const u32, u32, *mut u16) -> u32; ['✨'.into(), '1'.into()].as_ptr(), 2, glyphs.as_mut_ptr());
        for (size, own, side) in [(10, 34, 40), (34, 34, 40), (35, 55, 64), (200, 55, 64)] {
            // Zeiger, Länge, Nummer, Schriftgröße, Breite, Höhe, dann vier Punkte
            #[repr(C)]
            #[derive(Default)]
            struct Image(usize, [u32; 5], [[i32; 2]; 4]);
            let (mut image, mut context) = (Image::default(), 0usize);
            let status = call!(newer, 51; (u16, u32, u32, *mut Image, *mut usize) -> u32; glyphs[0], size, 16, &mut image, &mut context);
            let [length, _, size_there, width, height] = image.1;
            assert!(status == 0 && (size_there, width, height) == (own, side, side) && length > 500 && (image.0 as *const [u8; 4]).read() == *b"\x89PNG", "Bild für {size}");
            // Es steht auf der Zeile, ein Stück darunter wie das g.
            assert!(image.2[0][0] == 0 && (side as i32 * 2 / 3..side as i32).contains(&image.2[0][1]), "Lage {:?}", image.2[0]);
            call!(newer, 52; (usize) -> (); context);
        }
        for (glyph, first, last, wanted) in [(0, 0, u32::MAX, 16), (0, 34, 34, 16), (0, 60, 99, 0), (1, 0, u32::MAX, 0)] {
            let mut formats = 77;
            let status = call!(newer, 49; (u16, u32, u32, *mut u32) -> u32; glyphs[glyph], first, last, &mut formats);
            assert!((status, formats) == (0, wanted), "Bilder {glyph} {first}: {status:x} {formats}");
        }
        for object in [newer, face, font, family] {
            call!(object, 2; () -> u32;);
        }
    }
    for object in [fonts, fallback, factory] {
        call!(object, 2; () -> u32;);
    }
}
