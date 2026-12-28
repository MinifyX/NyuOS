// SPDX-License-Identifier: GPL-2.0-or-later
//! Textfelder mit Aussehen (RichEdit)
use crate::{api::*, richdata::{JPEG, PNG}, wide, Random};
use alloc::{format, string::String, vec, vec::Vec};
use core::{ptr::null, sync::atomic::{AtomicU32, Ordering::SeqCst}};
use gui::*;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn SetForegroundWindow(window: u64) -> i32;
}
const CHANGED: u32 = 1;
const SELECTED: u32 = 2;
const LINKED: u32 = 4;
const PROTECTED: u32 = 8;
const RESIZE: u32 = 0x10;
const FILTERED: u32 = 0x20;
static SEEN: AtomicU32 = AtomicU32::new(0);
/// 1 = nächste Änderung zerstört das Feld, 2 = Tasten schlucken, 4 = Geschütztes erlauben
static ORDER: AtomicU32 = AtomicU32::new(0);

#[bridge::callback]
unsafe extern "system" fn parent_proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x111 if first >> 16 == 0x300 => {
            SEEN.fetch_or(CHANGED, SeqCst);
            if ORDER.load(SeqCst) == 1 {
                DestroyWindow(second as u64);
            }
        }
        0x4e => {
            // NMHDR, dahinter auf 4 Bytes gepackt
            let data = second as *const u32;
            let text = (HEAD + 4 + 2 * size_of::<nt::Word>()) / 4;
            let order = ORDER.load(SeqCst);
            match notice(second).1 {
                0x700 => {
                    SEEN.fetch_or(FILTERED, SeqCst);
                    return i64::from(order == 2);
                }
                0x701 => drop(SEEN.fetch_or(RESIZE, SeqCst)),
                0x702 => drop(SEEN.fetch_or(SELECTED, SeqCst)),
                0x704 => {
                    SEEN.fetch_or(PROTECTED, SeqCst);
                    return i64::from(order != 4);
                }
                0x70b => {
                    assert!(data.add(HEAD / 4).read() == 0x202 && [data.add(text).read(), data.add(text + 1).read()] == [5, 24]);
                    SEEN.fetch_or(LINKED, SeqCst);
                    return 1;
                }
                _ => {}
            }
        }
        _ => {}
    }
    DefWindowProcW(window, message, first, second)
}
fn seen() -> u32 {
    SEEN.swap(0, SeqCst)
}
struct Field(u64);
impl Field {
    unsafe fn new(parent: u64, class: &str, style: u32) -> Self {
        let field = CreateWindowExW(0, wide(class).as_ptr(), null(), 0x5000_0000 | style, 10, 10, 300, 200, parent, 7, 0, 0);
        assert!(field != 0, "{class}: Fehler {}", GetLastError());
        Field(field)
    }
    unsafe fn send(&self, message: u32, first: u64, second: i64) -> i64 {
        SendMessageW(self.0, message, first, second)
    }
    unsafe fn set(&self, text: &str) {
        assert!(self.send(0xc, 0, wide(text).as_ptr() as i64) == 1);
    }
    unsafe fn text(&self) -> String {
        let mut buffer = vec![0u16; self.send(0xe, 0, 0) as usize + 1];
        let length = self.send(0xd, buffer.len() as u64, buffer.as_mut_ptr() as i64) as usize;
        // Mit Tabellen verspricht das Feld mehr, als es liefert, so wie bei Windows.
        assert!(length < buffer.len());
        String::from_utf16_lossy(&buffer[..length])
    }
    unsafe fn select(&self, from: i32, to: i32) {
        self.send(0x437, 0, &[from, to] as *const _ as i64);
    }
    unsafe fn selection(&self) -> [i32; 2] {
        let mut range = [0; 2];
        self.send(0x434, 0, range.as_mut_ptr() as i64);
        range
    }
    unsafe fn chosen(&self) -> String {
        let mut buffer = [0u16; 200];
        let length = self.send(0x43e, 0, buffer.as_mut_ptr() as i64) as usize;
        String::from_utf16_lossy(&buffer[..length])
    }
    unsafe fn write(&self, text: &str) {
        for unit in text.encode_utf16() {
            if unit == 13 { self.key(13) } else { self.send(0x102, unit.into(), 0); }
        }
    }
    /// Eine Taste. Die Zeichen dazu wirken bei Steuertasten nicht noch einmal.
    unsafe fn key(&self, key: u64) {
        self.send(0x100, key, 1);
        if matches!(key, 8 | 9 | 13 | 27) {
            self.send(0x102, key, 1);
        }
    }
    /// Text, wie ihn das Feld speichert (EM_GETTEXTEX mit GT_RAWTEXT)
    unsafe fn raw(&self) -> String {
        let mut buffer = vec![0u16; 4000];
        let order = [8000u32, 4, 1200, 0, 0, 0, 0, 0];
        let length = self.send(0x45e, &raw const order as u64, buffer.as_mut_ptr() as i64) as usize;
        String::from_utf16_lossy(&buffer[..length])
    }
    /// Derselbe Text mit `<` und `>` um Zeilen von Tabellen, `|` hinter Zellen, `/` für neue Absätze
    unsafe fn shown(&self) -> String {
        [("\u{fff9}\r", "<"), ("\u{fffb}\r", ">"), ("\u{7}", "|"), ("\r", "/")].iter().fold(self.raw(), |text, (from, to)| text.replace(from, to))
    }
    /// CHARFORMAT2W: Maske, Wirkungen, Höhe, Farbe
    unsafe fn look(&self) -> [u32; 4] {
        let mut format = [0u32; 29];
        format[0] = 116;
        let mask = self.send(0x43a, 1, format.as_mut_ptr() as i64) as u32;
        assert!(mask == format[1]);
        [mask, format[2], format[3], format[5]]
    }
    unsafe fn set_look(&self, which: u64, mask: u32, effects: u32, height: u32, color: u32) {
        let mut format = [0u32; 29];
        (format[0], format[1], format[2], format[3], format[5]) = (116, mask, effects, height, color);
        assert!(self.send(0x444, which, format.as_ptr() as i64) == 1);
    }
    unsafe fn para(&self) -> [i32; 47] {
        let mut format = [0i32; 47];
        format[0] = 188;
        self.send(0x43d, 0, format.as_mut_ptr() as i64);
        format
    }
    unsafe fn load(&self, kind: u64, data: &[u8]) -> (i64, u32) {
        let mut source = Source { data, at: 0 };
        let mut stream = Stream { cookie: (&raw mut source as u64) as nt::Word, error: 0, callback: feed };
        let count = self.send(0x449, kind, &raw mut stream as i64);
        (count, stream.error)
    }
    unsafe fn save(&self, kind: u64) -> Vec<u8> {
        let mut target: Vec<u8> = Vec::new();
        let mut stream = Stream { cookie: (&raw mut target as u64) as nt::Word, error: 0, callback: collect };
        let count = self.send(0x44a, kind, &raw mut stream as i64);
        assert!(count as usize == target.len() && { stream.error } == 0);
        target
    }
}
/// FINDTEXTEXW
#[repr(C)]
struct Order {
    range: [i32; 2],
    what: *const u16,
    found: [i32; 2],
}
struct Source<'a> {
    data: &'a [u8],
    at: usize,
}
#[repr(C, packed(4))]
struct Stream {
    cookie: nt::Word,
    error: u32,
    callback: unsafe extern "system" fn(nt::Word, *mut u8, i32, *mut i32) -> u32,
}
/// Liefert in ungeraden Stücken.
#[bridge::callback]
unsafe extern "system" fn feed(cookie: u64, target: *mut u8, room: i32, count: *mut i32) -> u32 {
    let source = &mut *(cookie as *mut Source);
    let part = &source.data[source.at..source.data.len().min(source.at + (room as usize).min(37))];
    core::ptr::copy_nonoverlapping(part.as_ptr(), target, part.len());
    source.at += part.len();
    count.write(part.len() as i32);
    0
}
#[bridge::callback]
unsafe extern "system" fn collect(cookie: u64, data: *mut u8, length: i32, count: *mut i32) -> u32 {
    (*(cookie as *mut Vec<u8>)).extend_from_slice(core::slice::from_raw_parts(data, length as usize));
    count.write(length);
    0
}
const TEXT: u64 = 1;
const RTF: u64 = 2;
const SELECTION: u64 = 0x8000;
const FIELD: u32 = 4 | 0x40 | 0x100 | 0x1000 | 0x20_0000; // mehrzeilig, Auswahl immer sichtbar, Eingabetaste, Leiste

unsafe fn text(parent: u64) {
    let field = Field::new(parent, "RichEdit20W", FIELD);
    field.set("Erste Zeile\r\nzweite\nDritte 😀");
    assert!(field.text() == "Erste Zeile\r\nzweite\r\nDritte 😀" && field.send(0xba, 0, 0) == 3 && field.send(0xb8, 0, 0) == 0);
    // Intern zählt ein Zeilenende als ein Zeichen.
    assert!(field.send(0xbb, 1, 0) == 12 && field.send(0x436, 0, 12) == 1 && field.send(0xc9, 11, 0) == 0 && field.send(0xc1, 0, 0) == 11);
    for (flags, page, wanted) in [(0u32, 1200u32, 28), (1, 1200, 60), (0x10, 1200, 56), (0, 65001, 30)] {
        let count = field.send(0x45f, &[flags, page] as *const _ as u64, 0);
        assert!(count == wanted, "{flags} {page}: {count}");
    }
    let mut line = [0u16; 20];
    line[0] = 20;
    assert!(field.send(0xc4, 1, line.as_mut_ptr() as i64) == 7 && line[..7] == wide("zweite\r")[..7]);
    field.select(6, 11);
    assert!(field.chosen() == "Zeile" && field.send(0x442, 0, 0) == 5);
    field.select(0, -1);
    assert!(field.selection() == [0, 29]);
    // Suchen, vorwärts und rückwärts, ganze Wörter, genau
    let find = |flags: u64, from: i32, to: i32, what: &str| {
        let what = wide(what);
        let mut order = Order { range: [from, to], what: what.as_ptr(), found: [0; 2] };
        let at = field.send(0x47c, flags, &raw mut order as i64);
        assert!(at == -1 || i64::from(order.found[0]) == at);
        (at, order.found[1])
    };
    assert!(find(1, 0, -1, "zeile") == (6, 11) && find(5, 0, -1, "zeile").0 == -1 && find(3, 0, -1, "zeil").0 == -1);
    assert!(find(1, 7, -1, "e") == (7, 8) && find(1, 8, -1, "e") == (10, 11) && find(0, 28, 0, "e") == (24, 25) && find(1, 0, -1, "").0 == -1);
    // Tippen, zurück und wieder vor, in mehreren Schritten
    field.set("");
    field.write("Hallo Welt");
    field.select(5, 5);
    field.write(",\rx");
    assert!(field.text() == "Hallo,\r\nx Welt" && field.send(0xb8, 0, 0) == 1 && field.send(0x456, 0, 0) == 1);
    assert!(field.send(0xc7, 0, 0) == 1 && field.text() == "Hallo Welt" && field.selection() == [5, 5]);
    assert!(field.send(0xc7, 0, 0) == 1 && field.text().is_empty() && field.send(0xc6, 0, 0) == 0 && field.send(0xc7, 0, 0) == 0);
    assert!(field.send(0x454, 0, 0) == 1 && field.send(0x454, 0, 0) == 1 && field.text() == "Hallo,\r\nx Welt" && field.send(0x455, 0, 0) == 0);
    field.select(0, 8);
    field.send(0xc2, 1, wide("A\r\nB\r\nC").as_ptr() as i64);
    assert!(field.text() == "A\r\nB\r\nC Welt" && field.send(0xba, 0, 0) == 3 && field.selection() == [5, 5]);
    field.key(8);
    field.key(0x2e);
    assert!(field.text() == "A\r\nB\r\nWelt");
    // Schreibgeschützt und Grenze
    field.send(0xcf, 1, 0);
    field.write("x");
    field.key(0x2e);
    assert!(field.text() == "A\r\nB\r\nWelt");
    field.send(0xcf, 0, 0);
    field.set("");
    field.send(0x435, 0, 5);
    field.write("1234567");
    assert!(field.text() == "12345" && field.send(0xd5, 0, 0) == 5);
    DestroyWindow(field.0);

    let field = Field::new(parent, "RICHEDIT50W", 0x20);
    field.write("geheim\rx");
    assert!(field.text() == "geheimx" && field.send(0xba, 0, 0) == 1);
    field.select(0, -1);
    field.send(0x301, 0, 0);
    DestroyWindow(field.0);
    // Die alte Klasse liefert einzelne Bytes.
    let field = Field::new(parent, "RichEdit20A", FIELD);
    field.set("Grüße");
    field.select(0, 3);
    let mut bytes = [0u8; 10];
    assert!(field.send(0x43e, 0, bytes.as_mut_ptr() as i64) == 4 && bytes.starts_with("Grü\0".as_bytes()));
    DestroyWindow(field.0);
}

unsafe fn looks(parent: u64) {
    let field = Field::new(parent, "RichEdit20W", FIELD);
    field.set("normal fett bunt\rzwei\rdrei");
    field.select(7, 11);
    field.set_look(1, 1, 1, 0, 0);
    assert!(field.look()[0] & 1 != 0 && field.look()[1] & 1 != 0);
    field.select(5, 9);
    assert!(field.look()[0] & 1 == 0, "gemischt");
    field.select(12, 16);
    field.set_look(1, 0xc000_0000, 0, 400, 0x0000ff);
    assert!(field.look()[2..] == [400, 0xff] && field.look()[1] & 0x4000_0000 == 0);
    // Größere Schrift, höhere Zeile
    let place = |at: i64| {
        let at = field.send(0xd6, at as u64, 0);
        (low(at), high(at))
    };
    assert!(place(17).1 > 24 && place(22).1 - place(17).1 < place(17).1);
    // Ohne Auswahl gilt es für das nächste Zeichen.
    field.select(0, 0);
    field.set_look(1, 2, 2, 0, 0);
    field.write("k");
    field.select(0, 1);
    assert!(field.look()[1] & 2 != 0);
    field.select(1, 2);
    assert!(field.look()[1] & 2 == 0);
    assert!(field.send(0xc7, 0, 0) == 1 && field.send(0xc7, 0, 0) == 1);
    field.select(12, 16);
    assert!(field.look()[3] == 0 && field.text().starts_with("normal"));
    // Absätze
    field.select(18, 24);
    let mut para = field.para();
    (para[1], para[3], para[5], para[6]) = (0x8 | 0x1 | 0x4, 720, 360, 3);
    assert!(field.send(0x447, 0, para.as_ptr() as i64) == 1);
    let para = field.para();
    assert!((para[3], para[5], para[6] & 0xffff) == (720, 360, 3), "{:?}", &para[..8]);
    assert!(place(17).0 > 80);
    field.select(0, 0);
    assert!(field.para()[3] == 0 && field.para()[6] & 0xffff == 1);
    // Umbruch: schmaler heißt mehr Zeilen, und jede Stelle findet zu sich zurück.
    let long = "Ein längerer Text, der in mehreren Zeilen steht. ".repeat(8);
    field.set(&long);
    let count = field.send(0xba, 0, 0);
    SetWindowPos(field.0, 0, 0, 0, 150, 200, 0x16);
    let more = field.send(0xba, 0, 0);
    assert!(count > 4 && more > count, "{count} und {more}");
    for at in (0..100u64).filter(|&at| long.encode_utf16().nth(at as usize) != Some(32)) {
        let mut spot = [0i32; 2];
        field.send(0xd6, &raw mut spot as u64, at as i64);
        assert!(field.send(0xd7, 0, &raw const spot as i64) as u64 == at, "{at}: {spot:?}");
    }
    assert!(field.send(0x448, 0, 1) == 1 && field.send(0xba, 0, 0) == 1);
    assert!(field.send(0x448, 0, 0) == 1 && field.send(0xba, 0, 0) == more);
    assert!(field.send(0x4e1, 2, 1) == 1 && field.send(0xba, 0, 0) > more && field.send(0x4e1, 100, 1) == 0 && field.send(0x4e1, 0, 0) == 1);
    field.select(-1, -1);
    field.select(390, 390);
    assert!(field.send(0xce, 0, 0) > 0);
    // Rollen hält an den Enden an.
    field.send(0xb6, 0, -1000);
    assert!(field.send(0xce, 0, 0) == 0);
    DestroyWindow(field.0);
}

unsafe fn rtf(parent: u64) {
    let field = Field::new(parent, "RICHEDIT50W", FIELD);
    let source = concat!(r"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\fnil UwU Sans;}{\f1\fmodern Courier New;}}",
        r"{\colortbl ;\red200\green0\blue10;}{\*\generator Etwas;}{\info{\title Nicht zeigen}}{\pict\bin5 }}{{abc}\pard\f0\fs24 Gr\'fc\'dfe ",
        r"{\b fett {\i beides}} \cf1 rot\cf0\par\pard\qc\li720\fi-360 Mitte\u8364?\u-10179?\u-8704?\par",
        r"\pard{\pntext\'B7\tab}{\*\pn\pnlvlblt{\pntxtb\'B7}}\f1 Punkt\{\}\\\tab x\line y\par}");
    let (count, error) = field.load(RTF, source.as_bytes());
    assert!(field.text() == "Grüße fett beides rot\r\nMitte€😀\r\nPunkt{}\\\tx\r\ny" && (count, error) == (43, 0), "{:?} {count} {error}", field.text());
    let check = |field: &Field| {
        field.select(6, 10);
        assert!(field.look()[1] & 3 == 1 && field.look()[2] == 240);
        field.select(11, 17);
        assert!(field.look()[1] & 3 == 3);
        field.select(18, 21);
        assert!(field.look()[3] == 0x0a00c8 && field.look()[1] & 3 == 0);
        field.select(25, 25);
        let para = field.para();
        assert!((para[6] & 0xffff, para[3], para[5]) == (3, 360, 360), "{:?}", &para[..8]);
        field.select(33, 33);
        assert!(field.para()[2] & 0xffff == 1 && field.para()[6] & 0xffff == 1);
    };
    check(&field);
    // Hin und zurück, dann zum zweiten Mal genau dasselbe
    let (saved, old) = (field.save(RTF), field.text());
    let other = Field::new(parent, "RichEdit20W", FIELD);
    let result = other.load(RTF, &saved);
    assert!(result == (43, 0) && other.text() == old, "{result:?} {:?}\n{}", other.text(), String::from_utf8_lossy(&saved));
    check(&other);
    assert!(other.save(RTF) == saved, "{}", String::from_utf8_lossy(&saved));
    assert!(String::from_utf8(other.save(TEXT)).unwrap() == old);
    // Nur die Auswahl, mitten hinein
    other.select(6, 10);
    let part = other.save(RTF | SELECTION);
    other.set("vorn hinten");
    other.select(5, 5);
    assert!(other.load(RTF | SELECTION, &part) == (4, 0) && other.text() == "vorn fetthinten");
    other.select(5, 9);
    assert!(other.look()[1] & 1 != 0);
    other.select(0, 5);
    assert!(other.look()[1] & 1 == 0 && other.send(0xc7, 0, 0) == 1 && other.text() == "vorn hinten");
    assert!(other.load(RTF, b"kein RTF").1 != 0 && other.text() == "vorn hinten");
    assert!(other.load(TEXT, "a\r\nüber".as_bytes()) == (6, 0) && other.text() == "a\r\nüber");
    other.send(0x461, &[0u32, 65001] as *const _ as u64, c"{\\rtf1 neu {\\b x}}".as_ptr() as i64);
    assert!(other.text() == "neu x");

    // Kaputtes: abgeschnitten, tief verschachtelt, riesige Zahlen, zufällig verändert
    for end in 0..source.len() {
        other.load(RTF, &source.as_bytes()[..end]);
    }
    let deep: Vec<u8> = b"{\\rtf1 ".iter().copied().chain([b'{'; 5000]).chain(*b"tief").chain([b'}'; 5000]).chain(*b" flach}").collect();
    assert!(other.load(RTF, &deep).1 == 0 && other.text() == " flach");
    other.load(RTF, br"{\rtf1\bin99999999999 \fs2147483647\li-2147483648\fi2147483647\sl-99999999999\slmult1\up999999\uc99999 a\u99999999999 b\tx2147483647\tab c\par}");
    let mut random = Random(77);
    for _ in 0..400 {
        let mut broken = saved.clone();
        for _ in 0..1 + random.below(12) {
            let at = random.below(broken.len() as u64) as usize;
            match random.below(4) {
                0 => broken[at] = random.below(256) as u8,
                1 => drop(broken.remove(at)),
                2 => broken.insert(at, b"{}\\;-9"[random.below(6) as usize]),
                _ => {
                    let part = broken[at..broken.len().min(at + random.below(60) as usize)].to_vec();
                    let to = random.below(broken.len() as u64) as usize;
                    broken.splice(to..to, part);
                }
            }
        }
        other.load(RTF, &broken);
        other.select(random.below(40) as i32, random.below(60) as i32);
        other.load(RTF | SELECTION, &broken);
        other.save(RTF);
        for _ in 0..3 {
            other.send([0xc7, 0x454][random.below(2) as usize], 0, 0);
        }
    }
    DestroyWindow(other.0);
    DestroyWindow(field.0);
}

unsafe fn news(parent: u64) {
    let field = Field::new(parent, "RichEdit20W", FIELD);
    field.set("ohne");
    assert!(seen() == 0);
    // Änderung, Auswahl, Größe, Tasten, Geschütztes, Verweise
    assert!(field.send(0x445, 0, 0x42d_0001) == 0 && field.send(0x43b, 0, 0) == 0x42d_0001);
    field.write("x\r");
    let news = seen();
    assert!(news == CHANGED | SELECTED | RESIZE | FILTERED, "{news:x}");
    ORDER.store(2, SeqCst);
    field.write("y");
    assert!(field.text() == "x\r\nohne" && seen() == FILTERED);
    ORDER.store(0, SeqCst);
    // Verweise: Die Satzzeichen gehören nicht dazu.
    assert!(field.send(0x45b, 1, 0) == 0);
    field.set("Mehr https://example.com. www.");
    field.select(5, 24);
    assert!(field.look()[1] & 0x20 != 0 && field.look()[0] & 0x20 != 0);
    field.select(24, 30);
    assert!(field.look()[1] & 0x20 == 0);
    let spot = field.send(0xd6, 10, 0) + 2 + (3 << 16);
    seen();
    field.send(0x202, 0, spot);
    assert!(seen() & LINKED != 0);
    // Geschützter Text: fragt nach
    field.set("fest lose");
    field.select(0, 4);
    field.set_look(1, 0x10, 0x10, 0, 0);
    field.write("x");
    assert!(field.text() == "fest lose" && seen() & PROTECTED != 0);
    ORDER.store(4, SeqCst);
    field.write("x");
    assert!(field.text() == "x lose");
    // Das Programm darf das Feld aus der Meldung heraus zerstören.
    ORDER.store(1, SeqCst);
    field.write("weg");
    assert!(IsWindow(field.0) == 0);
    ORDER.store(0, SeqCst);
    seen();
}

unsafe fn clipboard(parent: u64) {
    SetForegroundWindow(parent);
    let [from, to] = ["RichEdit20W", "RICHEDIT50W"].map(|class| Field::new(parent, class, FIELD));
    from.set("eins zwei\rdrei");
    from.select(5, 9);
    from.set_look(1, 1, 1, 0, 0);
    from.select(0, -1);
    from.send(0x301, 0, 0);
    assert!(to.send(0x432, 0, 0) == 1);
    to.send(0x302, 0, 0);
    assert!(to.text() == "eins zwei\r\ndrei");
    to.select(5, 9);
    assert!(to.look()[1] & 1 != 0);
    // Nur als Text, dann ein gewöhnliches Textfeld
    to.set("");
    to.send(0x440, 13, 0);
    to.select(5, 9);
    assert!(to.text() == "eins zwei\r\ndrei" && to.look()[1] & 1 == 0);
    let plain = Field::new(parent, "Edit", 4);
    plain.send(0x302, 0, 0);
    assert!(plain.text() == "eins zwei\r\ndrei");
    // Ausschneiden
    to.send(0x300, 0, 0);
    assert!(to.text() == "eins \r\ndrei" && to.send(0x456, 0, 0) == 4);
    [from, to, plain].into_iter().for_each(|field| { DestroyWindow(field.0); });
}

/// Zufällige Nachrichten mit gültigen Zeigern. Danach muss das Feld noch heil sein.
/// Nur das Komma trennt Wörter.
unsafe extern "system" fn comma(text: *const u16, at: i32, length: i32, code: i32) -> i32 {
    let text = core::slice::from_raw_parts(text, length as usize);
    let at = at as usize;
    (match code {
        2 => usize::from(text[at] == 44),
        3 => 0,
        0 | 4 | 6 => (1..=at).rev().find(|&at| text[at - 1] == 44).unwrap_or(0),
        _ => (at..length as usize).find(|&at| text[at] == 44).map_or(length as usize, |at| at + 1),
    }) as i32
}
/// Eigene Wortregeln des Programms, und was dafür nach Windows-Art zurückkommt
unsafe fn own_words(parent: u64) {
    let field = Field::new(parent, "RICHEDIT50W", FIELD);
    field.set("eins zwei,drei vier und noch viel mehr bis hierhin,ende");
    assert!(field.send(0xd1, 0, 0) == 0 && field.send(0x44c, 5, 0) == 5);
    field.send(0xd0, 0, comma as *const () as i64);
    assert!(field.send(0xd1, 0, 0) == comma as *const () as i64);
    // Über mehrere Stücke hinweg, in beide Richtungen
    let found = [(5, 0), (5, 10), (4, 9), (4, 40), (4, 53), (2, 9), (2, 8)].map(|(code, at)| field.send(0x44c, code, at));
    assert!(found == [10, 51, 0, 10, 51, 1, 0], "{found:?}");
    field.send(0xd0, 0, 0);
    assert!(field.send(0x44c, 5, 0) == 5 && field.send(0x459, 1, 0) == 0x8000_ffffu32 as i32 as i64);
    DestroyWindow(field.0);
}
/// Anmelden als Ziel zum Ablegen
unsafe fn targets(parent: u64) {
    let field = Field::new(parent, "RICHEDIT50W", FIELD);
    // Ein Feld meldet sich selbst an, nur zum Lesen meldet es sich wieder ab.
    assert!(RevokeDragDrop(field.0) == 0 && RevokeDragDrop(field.0) == 0x8004_0100);
    let field = Field::new(parent, "RichEdit20W", FIELD);
    field.send(0xcf, 1, 0);
    assert!(RevokeDragDrop(field.0) == 0x8004_0100);
    field.send(0xcf, 0, 0);
    assert!(RevokeDragDrop(field.0) == 0 && RevokeDragDrop(12345) == 0x8004_0102);
    // ES_NOOLEDRAGDROP
    let field = Field::new(parent, "RICHEDIT50W", FIELD | 8);
    assert!(RevokeDragDrop(field.0) == 0x8004_0100);
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn RevokeDragDrop(window: u64) -> u32;
}
unsafe fn chance(parent: u64) {
    let field = Field::new(parent, "RichEdit20W", FIELD | 0x10_0000);
    let mut random = Random(4711);
    let mut data = [0u32; 64];
    let texts = ["", "a", "ü😀\r\n\t", "https://example.com ", "Ein Wort und noch eins\r\r", "{\\rtf1 \\b x\\par}"].map(wide);
    for _ in 0..6000 {
        for word in &mut data {
            *word = match random.below(5) { 0 => 0, 1 => u32::MAX, 2 => random.below(40) as u32, 3 => random.below(1 << 32) as u32, _ => random.below(2000) as u32 };
        }
        let small = random.below(60);
        let place = data.as_mut_ptr() as i64;
        let any = [0, 1, small, u64::MAX, random.below(1 << 32)][random.below(5) as usize];
        let (message, first, second) = match random.below(36) {
            0 => (0xc, 0, texts[random.below(6) as usize].as_ptr() as i64),
            1..=4 => (0xc2, random.below(2), texts[random.below(6) as usize].as_ptr() as i64),
            5 | 6 => (0x437, 0, place),
            7 => (0xb1, any, small as i64),
            8..=10 => {
                data[0] = [60, 84, 92, 116][random.below(4) as usize];
                (0x444, random.below(8), place)
            }
            11 | 12 => {
                data[0] = [156, 188][random.below(2) as usize];
                (0x447, 0, place)
            }
            13 => (0x43a, random.below(2), {
                data[0] = 116;
                place
            }),
            14 => (0x43d, 0, {
                data[0] = 188;
                place
            }),
            15..=17 => {
                let key = [8, 9, 13, 26, 25, 65, 0x20, 127, 2][random.below(9) as usize];
                (if matches!(key, 8 | 13) { 0x100 } else { 0x102 }, key, 0)
            }
            18..=20 => (0x100, 0x21 + random.below(14), 0),
            21 => (0x201, 0, random.below(1 << 32) as i64),
            22 => (0x203, 0, (small | small << 16) as i64),
            23 => (0x202, 0, 0),
            24 => ([0xc7, 0x454][random.below(2) as usize], 0, 0),
            25 => (0x4e1, 1 + small, 1 + random.below(60) as i64),
            26 => (0x448, 0, random.below(2) as i64),
            27 => (0xb6, any, random.below(1 << 32) as i64),
            28 => (0x115, random.below(8), 0),
            29 => (0xd3, 3, (small | small << 16) as i64),
            30 => (0xb3, 0, if small < 20 { place } else { 0 }),
            31 => (0x45b, random.below(2), 0),
            32 => ([0xbb, 0xc1, 0xc9, 0xd6][random.below(4) as usize], any & 0xffff_ffff | if any > 1 << 32 { 0 } else { 0 }, small as i64),
            33 => (0x44c, random.below(9), any as i64),
            34 => (0x4de, 0, place),
            _ => (0x30, 0, 0),
        };
        // Eine Zahl, die kein Zeiger ist, meint bei EM_POSFROMCHAR nur im Text eine Stelle.
        if message == 0xd6 && first as i64 > field.send(0x45f, &[0u32, 1200] as *const _ as u64, 0) {
            continue;
        }
        field.send(message, first, second);
        // `WM_PAINT` läuft sonst erst in der Nachrichtenschleife.
        if random.below(20) == 0 {
            field.send(0xf, 0, 0);
        }
    }
    field.set("Ende");
    assert!(field.text() == "Ende");
    DestroyWindow(field.0);
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}
/// Bitmap mit Kopf, wie sie in der Zwischenablage liegt. Die Farbe hängt von der Stelle ab.
fn dib(width: i32, height: i32, color: impl Fn(i32, i32) -> u32) -> Vec<u8> {
    let head = [40, width as u32, height as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
    let pixels = (0..height).rev().flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| color(x, y));
    head.into_iter().chain(pixels).flat_map(u32::to_le_bytes).collect()
}
/// Metadatei mit nichts als dieser Bitmap (META_DIBSTRETCHBLT)
fn wmf(dib: &[u8]) -> Vec<u8> {
    let half = |values: &[u16]| values.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>();
    let words = 13 + dib.len() as u32 / 2;
    [half(&[1, 9, 0x300]), (9 + words + 3).to_le_bytes().to_vec(), half(&[0]), words.to_le_bytes().to_vec(), half(&[0]), words.to_le_bytes().to_vec(),
        half(&[0x0b41, 0x20, 0xcc, 2, 2, 0, 0, 2, 2, 0, 0]), dib.to_vec(), 3u32.to_le_bytes().to_vec(), half(&[0])].concat()
}
impl Field {
    unsafe fn place(&self, at: i64) -> (i32, i32) {
        let mut spot = [0i32; 2];
        self.send(0xd6, &raw mut spot as u64, at);
        (spot[0], spot[1])
    }
    /// Zeichnet das Feld in ein Bild und liest einen Punkt daraus.
    unsafe fn pixel(&self, x: i32, y: i32) -> u32 {
        self.picture()[(y * 300 + x) as usize] & 0xff_ffff
    }
    /// Das ganze Feld, 300 x 200 Punkte
    unsafe fn picture(&self) -> Vec<u32> {
        let (dc, bitmap) = (CreateCompatibleDC(0), CreateBitmap(300, 200, 1, 32, null()));
        SelectObject(dc, bitmap);
        self.send(0x318, dc, 0);
        let mut pixels = vec![0u32; 300 * 200];
        NyuCopyBitmap(bitmap, pixels.as_mut_ptr(), 300, 200);
        DeleteDC(dc);
        DeleteObject(bitmap);
        pixels
    }
}
unsafe fn pictures(parent: u64) {
    let field = Field::new(parent, "RICHEDIT50W", FIELD);
    let small = dib(2, 2, |x, y| [0xff0000, 0x00ff00, 0x0000ff, 0x123456][(2 * y + x) as usize]);
    let source = format!(r"{{\rtf1\ansi a{{\*\shppict{{\pict\pngblip\picw8\pich4\picwgoal1200\pichgoal600 {PNG}}}}}{{\nonshppict{{\pict\wmetafile8 00}}}}b{{\pict\jpegblip {JPEG}}}c{{\pict\dibitmap0\picscalex2000\picscaley2000 {}}}d{{\pict\wmetafile8\picwgoal300\pichgoal300 {}}}e{{\pict\pngblip\picw10\pich10 1234}}f\par}}",
        hex(&small), hex(&wmf(&small)));
    let (count, error) = field.load(RTF, source.as_bytes());
    assert!((count, error) == (11, 0) && field.text() == "a b c d e f", "{count} {error} {:?}", field.text());
    // Größe im Text: aus den Twips, aus dem Bild selbst, vergrößert. Kaputtes behält seinen Platz.
    for (at, wanted) in [(1, 80), (3, 16), (5, 40), (7, 20), (9, 10)] {
        let wide = field.place(at + 1).0 - field.place(at).0;
        assert!(wide == wanted, "{at}: {wide}");
    }
    let (x, y) = field.place(5);
    // Sie stehen unten auf derselben Linie, das höchste ist 40 hoch.
    assert!([field.pixel(x + 5, y + 5), field.pixel(x + 35, y + 5), field.pixel(x + 5, y + 35), field.pixel(x + 35, y + 35)] == [0xff0000, 0x00ff00, 0x0000ff, 0x123456]);
    assert!(field.pixel(field.place(7).0 + 3, y + 23) == 0xff0000);
    // Hin und zurück
    let saved = field.save(RTF);
    let other = Field::new(parent, "RichEdit20W", FIELD);
    assert!(other.load(RTF, &saved) == (11, 0) && other.save(RTF) == saved && other.place(6) == field.place(6));
    // Ein Klick wählt das Bild, danach ist getippter Text kein Bild.
    let spot = i64::from(y + 20) << 16 | i64::from(x + 20);
    field.send(0x201, 1, spot);
    field.send(0x202, 0, spot);
    assert!(field.selection() == [5, 6]);
    // An den Punkten lässt es sich ziehen. Eine Ecke behält das Verhältnis, die Seite nicht, Escape bricht ab.
    let wide = || field.place(6).0 - field.place(5).0;
    let point = |x: i32, y: i32| i64::from(y) << 16 | i64::from(x);
    let pull = |from: i64, to: i64| {
        field.send(0x201, 1, from);
        field.send(0x200, 1, to);
        field.send(0x202, 0, to);
    };
    pull(point(x + 40, y + 40), point(x + 80, y + 60));
    assert!(wide() == 80 && field.selection() == [5, 6] && field.send(0xb8, 0, 0) == 1, "{}", wide());
    let corner = field.place(5);
    pull(point(corner.0 + 80, corner.1 + 40), point(corner.0 + 60, corner.1 + 40));
    assert!(wide() == 60 && field.send(0xc7, 0, 0) == 1 && wide() == 80 && field.send(0xc7, 0, 0) == 1 && wide() == 40);
    field.select(5, 6);
    field.send(0x201, 1, point(x + 40, y + 40));
    field.send(0x200, 1, point(x + 90, y + 90));
    field.key(27);
    field.send(0x202, 0, point(x + 90, y + 90));
    assert!(wide() == 40);
    field.send(0xcf, 1, 0);
    pull(point(x + 40, y + 40), point(x + 80, y + 80));
    assert!(wide() == 40);
    field.send(0xcf, 0, 0);
    field.select(5, 6);
    field.send(0x301, 0, 0);
    field.write("xy");
    assert!(field.text() == "a b cxyd e f");
    field.select(2, 2);
    field.write("z");
    assert!(field.text() == "a zb cxyd e f" && field.place(3).0 - field.place(2).0 < 20);
    // Aussehen ändern lässt es stehen, Rückgängig holt es zurück.
    field.select(0, -1);
    field.set_look(1, 1, 1, 0, 0);
    assert!(field.place(2).0 - field.place(1).0 == 80);
    field.key(8);
    assert!(field.text().is_empty() && field.send(0xc7, 0, 0) == 1 && field.place(2).0 - field.place(1).0 == 80);
    // Zwischenablage: als RTF, dann nur das Bild
    other.set("");
    other.send(0x302, 0, 0);
    assert!(other.text() == " " && other.place(1).0 - other.place(0).0 == 40);
    other.send(0x440, 8, 0);
    assert!(other.text() == "  " && other.place(2).0 - other.place(1).0 == 2);
    // Zerstörte Bilder
    let mut random = Random(5);
    for _ in 0..150 {
        let mut broken = source.clone().into_bytes();
        for _ in 0..1 + random.below(8) {
            let at = random.below(broken.len() as u64) as usize;
            broken[at] = b"0123456789abcdef{}\\"[random.below(19) as usize];
        }
        other.load(RTF, &broken);
        other.send(0xf, 0, 0);
        other.save(RTF);
    }
    DestroyWindow(other.0);
    DestroyWindow(field.0);
}

/// Gezeichnete Metadateien: Flächen, Linien, gedrehte Schrift
unsafe fn drawings(parent: u64) {
    let words = |values: &[i32]| values.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>();
    let record = |kind: i32, values: &[i32]| words(&[&[kind, 8 + 4 * values.len() as i32], values].concat());
    // 100 x 100 Punkte zu 0,25 mm
    let mut head = vec![0, 0, 99, 99, 0, 0, 2500, 2500, 0x464d_4520, 0x1_0000, 0, 0, 1, 0, 0, 0, 1000, 1000, 250, 250];
    head.resize(25, 0);
    let mut font = vec![3, -40, 0, 900, 900, 700, 0, 0];
    font.resize(24 + 60, 0);
    let text: Vec<i32> = [0, 0, 99, 99, 1, 0, 0, 90, 95, 3, 76, 0, 0, 0, 0, 0, 0].into_iter().chain([0x48_0048, 0x48]).collect();
    let emf = [record(1, &head), record(39, &[1, 0, 0x0000ff, 0]), record(38, &[2, 0, 4, 0, 0xff0000]), record(37, &[1]), record(37, &[2]),
        record(43, &[10, 10, 50, 50]), record(37, &[0x8000_0005u32 as i32]), record(27, &[60, 10]), record(54, &[60, 60]),
        record(18, &[1]), record(22, &[24]), record(82, &font), record(37, &[3]), record(24, &[0x008000]), record(84, &text), record(14, &[0, 16, 20])].concat();
    let half = |values: &[i16]| values.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>();
    let part = |kind: i16, values: &[i16]| [words(&[3 + values.len() as i32]), half(&[kind]), half(values)].concat();
    let wmf = [half(&[1, 9, 0x300, 0, 0, 2, 0, 0, 0]), part(0x20b, &[0, 0]), part(0x20c, &[100, 100]), part(0x2fc, &[0, 0xff, 0, 0]), part(0x12d, &[0]),
        part(0x2fa, &[5, 0, 0, 0, 0]), part(0x12d, &[1]), part(0x324, &[3, 10, 10, 90, 10, 10, 90]), part(0, &[])].concat();
    let field = Field::new(parent, "RICHEDIT50W", FIELD);
    let source = format!(r"{{\rtf1{{\pict\emfblip\picwgoal1500\pichgoal1500 {}}}{{\pict\wmetafile8\picwgoal1500\pichgoal1500 {}}}}}", hex(&emf), hex(&wmf));
    assert!(field.load(RTF, source.as_bytes()) == (2, 0));
    let ((x, y), (right, _)) = (field.place(0), field.place(1));
    let ink = |dx: i32, dy: i32| field.pixel(x + dx, y + dy);
    assert!(right - x == 100 && [ink(30, 30), ink(10, 30), ink(60, 30), ink(97, 30)] == [0xff0000, 0x0000ff, 0x0000ff, 0xffffff],
        "{:06x} {:06x} {:06x} {:06x}", ink(30, 30), ink(10, 30), ink(60, 30), ink(97, 30));
    // Die Schrift steht senkrecht, von unten nach oben und links der Grundlinie.
    let shot = field.picture();
    let green = |xs: core::ops::Range<i32>, ys: core::ops::Range<i32>| xs.flat_map(|x| ys.clone().map(move |y| (x, y))).filter(|&(dx, dy)| shot[((y + dy) * 300 + x + dx) as usize] & 0xff_ffff == 0x008000).count();
    assert!(green(66..96, 60..96) > 20 && green(0..60, 60..100) == 0, "{} {}", green(66..96, 60..96), green(0..60, 60..100));
    let drawn = |dx: i32, dy: i32| field.pixel(right + dx, y + dy);
    assert!([drawn(30, 30), drawn(80, 80), drawn(5, 5)] == [0xff0000, 0xffffff, 0xffffff]);
    let saved = field.save(RTF);
    assert!(field.load(RTF, &saved) == (2, 0) && ink(30, 30) == 0xff0000 && field.save(RTF) == saved);
    DestroyWindow(field.0);
}

const TABLE: &str = concat!(r"{\rtf1\ansi{\colortbl;\red200\green0\blue0;\red230\green240\blue250;}vor\par",
    r"\trowd\trgaph100\trleft0\clbrdrl\brdrs\brdrw15\brdrcf1\clbrdrt\brdrs\brdrw15\clcbpat2\cellx1500\clvertalb\cellx3600\pard\intbl eins\cell\qr zwei\cell\row",
    r"\pard\intbl drei drei drei drei drei drei drei drei\cell\qc vier\par f\'fcnf\cell\row\pard nach\par}");
unsafe fn tables(parent: u64) {
    let field = Field::new(parent, "RICHEDIT50W", FIELD);
    let start = "vor/<eins|zwei|><drei drei drei drei drei drei drei drei|vier/fünf|>nach";
    assert!(field.load(RTF, TABLE.as_bytes()).1 == 0 && field.shown() == start, "{:?}", field.raw());
    assert!(field.text() == "vor\r\neins\tzwei\r\ndrei drei drei drei drei drei drei drei\tvier\r\nfünf\r\nnach", "{:?}", field.text());
    let at = |what: &str| {
        let text = field.raw();
        text[..text.find(what).unwrap()].encode_utf16().count() as i64
    };
    let place = |what: &str| field.place(at(what));
    // Zellen stehen nebeneinander, jede bricht für sich um. „zwei“ steht rechts, „vier“ mit „fünf“ unten.
    let (one, two, three, four, five, after) = (place("eins"), place("zwei"), place("drei"), place("vier"), place("fünf"), place("nach"));
    assert!(one.1 == two.1 && two.0 > one.0 + 150 && three.1 < four.1 && three.0 == one.0 && five.1 > four.1 && after.1 > five.1 && after.0 < one.0,
        "{one:?} {two:?} {three:?} {four:?} {five:?} {after:?}");
    assert!(field.pixel(one.0 + 60, one.1 + 3) == 0xe6f0fa && field.pixel(4, one.1 + 5) == 0xc80000);
    // Jede Stelle findet zu sich zurück.
    for what in ["eins", "zwei", "vier", "fünf", "nach"] {
        let spot = field.place(at(what) + 1);
        assert!(field.send(0xd7, 0, &[spot.0, spot.1 + 4] as *const _ as i64) == at(what) + 1, "{what}");
    }
    // Hin und zurück
    let saved = field.save(RTF);
    let other = Field::new(parent, "RICHEDIT50W", FIELD);
    assert!(other.load(RTF, &saved).1 == 0 && other.shown() == start && other.save(RTF) == saved, "{}", String::from_utf8_lossy(&saved));
    // Tabulator: zur nächsten Zelle, mit ihr als Auswahl. Pfeile bleiben in der Spalte.
    field.select(at("eins") as i32, at("eins") as i32);
    field.key(9);
    assert!(field.chosen() == "zwei");
    field.key(9);
    assert!(field.chosen().starts_with("drei"));
    field.select(at("zwei") as i32 + 4, at("zwei") as i32 + 4);
    field.key(0x28);
    assert!(i64::from(field.selection()[0]) == at("vier") + 4);
    // Über Zeilen hinweg gelten ganze Zeilen.
    field.select(at("eins") as i32 + 1, at("drei") as i32 + 5);
    field.key(8);
    assert!(field.shown() == "vor/nach", "{:?}", field.shown());
    assert!(field.send(0xc7, 0, 0) == 1 && field.shown() == start);
    for (from, key) in [("eins", 8), ("zwei", 8), ("drei", 8), ("nach", 8)] {
        field.select(at(from) as i32, at(from) as i32);
        field.key(key);
        assert!(field.shown() == start, "{from}: {:?}", field.text());
    }
    field.select(3, 3);
    field.key(0x2e);
    assert!(field.shown().starts_with("<voreins|zwei|><drei") && field.send(0xc7, 0, 0) == 1 && field.shown() == start, "{:?}", field.shown());
    field.select(1, at("eins") as i32 + 2);
    field.write("X");
    assert!(field.shown().starts_with("vX/<drei"), "{:?}", field.shown());
    field.send(0xc7, 0, 0);
    // Davor kommt neuer Text in einen eigenen Absatz.
    field.select(at("eins") as i32, at("drei") as i32 - 2);
    field.write("X");
    assert!(field.shown().starts_with("vor/X/<drei"), "{:?}", field.shown());
    field.send(0xc7, 0, 0);
    field.select(at("eins") as i32, at("drei") as i32 - 2);
    field.key(8);
    assert!(field.shown().starts_with("vor/<drei"), "{:?}", field.shown());
    field.send(0xc7, 0, 0);
    // Die Eingabetaste macht in der Zelle eine neue Zeile, eingefügte Absätze auch.
    field.select(at("zwei") as i32, at("zwei") as i32);
    field.write("a\r");
    field.send(0xc2, 1, wide("b\r\nc\r\n").as_ptr() as i64);
    assert!(field.shown().starts_with("vor/<eins|a/b/c/zwei|><drei"), "{:?}", field.shown());
    // Hinter der letzten Zelle entsteht eine Zeile.
    field.load(RTF, TABLE.as_bytes());
    field.select(at("vier") as i32, at("vier") as i32);
    field.key(9);
    field.write("neu");
    assert!(field.shown().ends_with("fünf|><neu||>nach"), "{:?}", field.shown());
    // Ausrichtung gilt für die Zelle.
    let mut para = field.para();
    assert!(para[6] & 0xffff == 1);
    (para[1], para[6]) = (8, 2);
    let before = field.place(at("neu")).0;
    assert!(field.send(0x447, 0, para.as_ptr() as i64) == 1 && field.para()[6] & 0xffff == 2 && field.place(at("neu")).0 > before);
    // Zeilen kopieren und in Text und in eine Zelle einfügen
    field.select(at("eins") as i32 + 1, at("nach") as i32);
    let rows = field.save(RTF | SELECTION);
    other.set("oben");
    other.select(2, 2);
    other.load(RTF | SELECTION, &rows);
    assert!(other.shown().starts_with("ob/<eins|zwei|><drei") && other.shown().ends_with("|>en"), "{:?}", other.shown());
    other.select(6, 6);
    other.load(RTF | SELECTION, &rows);
    assert!(other.shown().starts_with("ob/<e/<eins|zwei|><drei"), "{:?}", other.shown());
    // EM_INSERTTABLE: zwei Zeilen mit drei Zellen
    other.set("ab");
    other.select(1, 1);
    let mut cells = [0u32; 30];
    for cell in cells.chunks_mut(10) {
        (cell[0], cell[2], cell[3]) = (1000, 15 | 15 << 16, 15 | 15 << 16);
    }
    let row = [28 | 40 << 8 | 3 << 16 | 2 << 24, 100, 0, 0, 0, u32::MAX, 0];
    assert!(other.send(0x4e8, &raw const row as u64, &raw const cells as i64) == 0 && other.shown() == "a/<|||><|||>b" && other.selection() == [16, 16], "{:?}", other.shown());
    other.select(4, 4);
    other.write("x");
    assert!(other.shown() == "a/<x|||><|||>b" && other.send(0x4e8, &raw const row as u64, 0) != 0);
    // Eine Tabelle ganz am Anfang bekommt mit der Eingabetaste einen Absatz davor.
    other.load(RTF, br"{\rtf1\trowd\cellx1000\intbl z\cell\row}");
    assert!(other.shown() == "<z|>");
    other.select(0, 0);
    other.write("\rk");
    assert!(other.shown() == "k/<z|>", "{:?}", other.shown());
    nested_tables(&field, &other);
    // Die alten Klassen kennen keine Ränder und in jeder Zelle nur einen Absatz. Die Eingabetaste macht dort eine Zeile.
    let old = Field::new(parent, "RichEdit20W", FIELD);
    assert!(old.load(RTF, TABLE.as_bytes()).1 == 0 && old.text() == "vor\r\neins\tzwei\t\r\ndrei drei drei drei drei drei drei drei\tvier fünf\t\r\nnach", "{:?}", old.text());
    old.select(6, 6);
    old.key(13);
    assert!(old.text().starts_with("vor\r\neins\tzwei\t\r\n\t\t\r\ndrei") && old.selection() == [15, 15], "{:?} {:?}", old.text(), old.selection());
    old.select(6, 20);
    old.write("X");
    assert!(old.text().starts_with("vor\r\nXnach"), "{:?}", old.text());
    old.load(RTF, NESTED.as_bytes());
    assert!(old.text() == "links rechts einück\tdavor i1i2danach\t\r\nEnde", "{:?}", old.text());
    // Unfertige, zu lange und zerstörte Tabellen
    for end in 0..TABLE.len() {
        other.load(RTF, &TABLE.as_bytes()[..end]);
    }
    let wide_row = format!(r"{{\rtf1\trowd{}\intbl{}\row}}", r"\cellx100".repeat(200), r" a\cell".repeat(200));
    other.load(RTF, wide_row.as_bytes());
    let mut random = Random(99);
    for round in 0..600 {
        let other = [&other, &old][round % 2];
        let mut broken = saved.clone();
        for _ in 0..random.below(12) {
            let at = random.below(broken.len() as u64) as usize;
            let part = broken[at..broken.len().min(at + random.below(40) as usize)].to_vec();
            match random.below(3) {
                0 => drop(broken.drain(at..at + part.len())),
                1 => broken[at] = b"0123456789{}\\-; "[random.below(16) as usize],
                _ => {
                    let to = random.below(broken.len() as u64) as usize;
                    broken.splice(to..to, part);
                }
            }
        }
        if random.below(3) == 0 {
            other.load(RTF, &broken);
        }
        for _ in 0..6 {
            let length = other.send(0x45f, &[0u32, 1200] as *const _ as u64, 0) as u64 + 2;
            other.select(random.below(length) as i32, random.below(length) as i32);
            match random.below(10) {
                0 => drop(other.load(RTF | SELECTION, &broken)),
                1 => other.key([8, 13, 9][random.below(3) as usize]),
                9 => other.write("A"),
                2 => drop(other.send(0x100, [0x2e, 0x26, 0x28, 0x25, 0x27, 0x23][random.below(6) as usize], 0)),
                3 => drop(other.send([0xc7, 0x454][random.below(2) as usize], 0, 0)),
                4 => drop(other.send(0x4e8, &raw const row as u64, &raw const cells as i64)),
                5 => drop(other.save(RTF | SELECTION)),
                6 => drop(other.send(0x201, 1, random.below(200 << 16) as i64)),
                7 => drop(other.send(0xc2, 1, wide("q\r\nw").as_ptr() as i64)),
                _ => drop(other.send(0xf, 0, 0)),
            }
        }
    }
    DestroyWindow(old.0);
    DestroyWindow(other.0);
    DestroyWindow(field.0);
}

const NESTED: &str = concat!(r"{\rtf1\ansi\trowd\trgaph50\cellx1800\cellx4200\pard\intbl links\par\qr rechts\par\ql\li300 ein\'fcck\cell",
    r"\pard\intbl davor\par\pard\intbl\itap2 i1\nestcell{\nonesttables\tab}\qr i2\nestcell{\nonesttables\tab}{\*\nesttableprops\trowd\trgaph50\cellx900\cellx2000\nestrow}{\nonesttables\par}",
    r"\pard\intbl danach\cell\row\pard Ende\par}");
/// Absätze in Zellen, Tabellen in Tabellen, Aufbau abfragen und ändern
unsafe fn nested_tables(field: &Field, other: &Field) {
    let start = "<links/rechts/einück|davor/<i1|i2|>danach|>Ende";
    assert!(field.load(RTF, NESTED.as_bytes()).1 == 0 && field.shown() == start, "{:?}", field.shown());
    let at = |what: &str| {
        let text = field.raw();
        text[..text.find(what).unwrap()].encode_utf16().count() as i32
    };
    let place = |what: &str| field.place(at(what).into());
    // Jeder Absatz hat seine Ausrichtung und seinen Einzug, die innere Tabelle steht in ihrer Zelle.
    let [left, right, indent, before, one, two, after, end] = ["links", "rechts", "einück", "davor", "i1", "i2", "danach", "Ende"].map(place);
    assert!(right.0 > left.0 + 30 && indent.0 == left.0 + 20 && right.1 > left.1 && indent.1 > right.1 && before.1 == left.1, "{left:?} {right:?} {indent:?} {before:?}");
    assert!(one.1 == two.1 && one.1 > before.1 && one.0 > before.0 && two.0 > one.0 + 60 && after.1 > one.1 && after.0 == before.0 && end.1 > after.1, "{one:?} {two:?} {after:?} {end:?}");
    for what in ["links", "rechts", "einück", "davor", "i1", "i2", "danach", "Ende"] {
        let spot = field.place(i64::from(at(what)) + 1);
        assert!(field.send(0xd7, 0, &[spot.0, spot.1 + 4] as *const _ as i64) == i64::from(at(what)) + 1, "{what}");
    }
    let saved = field.save(RTF);
    assert!(other.load(RTF, &saved).1 == 0 && other.shown() == start && other.save(RTF) == saved, "{}", String::from_utf8_lossy(&saved));
    // Pfeile gehen durch die innere Tabelle, Tabulator bleibt in ihr und verlängert sie.
    field.select(at("davor"), at("davor"));
    // Unter der Tabelle reicht der Text nicht so weit nach rechts, da ist es sein Ende.
    for (wanted, more) in [("i1", 0), ("danach", 0), ("Ende", 4)] {
        field.key(0x28);
        assert!(field.selection()[0] == at(wanted) + more, "{wanted}: {:?}", field.selection());
    }
    for wanted in ["danach", "i1", "davor"] {
        field.key(0x26);
        assert!(field.selection()[0] == at(wanted), "{wanted}: {:?}", field.selection());
    }
    field.select(at("i1"), at("i1"));
    field.key(9);
    assert!(field.chosen() == "i2");
    field.key(9);
    field.write("i3");
    assert!(field.shown().contains("i2|><i3||>danach"), "{:?}", field.shown());
    field.send(0xc7, 0, 0);
    field.send(0xc7, 0, 0);
    assert!(field.shown() == start, "{:?}", field.shown());
    // Ausrichtung nur für einen Absatz in der Zelle
    let mut para = field.para();
    field.select(at("links"), at("links"));
    para[0] = 188;
    (para[1], para[6]) = (8, 3);
    field.send(0x447, 0, para.as_ptr() as i64);
    assert!(place("links").0 > left.0 && place("einück") == indent && place("davor") == before);
    field.send(0xc7, 0, 0);
    // Aus einer inneren Zelle über den Rand hinaus gewählt: Kopiert wird die ganze innere Tabelle, gelöscht auch.
    field.select(at("i1") + 1, at("danach") + 2);
    let part = field.save(RTF | SELECTION);
    other.set("");
    other.load(RTF | SELECTION, &part);
    assert!(other.shown() == "<i1|i2|>da", "{:?}", other.shown());
    field.key(8);
    assert!(field.shown().contains("|davor/nach|>Ende"), "{:?}", field.shown());
    field.send(0xc7, 0, 0);
    // Aufbau: abfragen, breiter machen, eine Zelle dazu und wieder weg
    let mut row = [28 | 40 << 8 | 63 << 16, 0, 0, 0, 0, 0, 0];
    let mut cells = [0u32; 10 * 63];
    let ask = |row: &mut [u32; 7], cells: &mut [u32; 630], place: i32| {
        (row[0], row[5]) = (28 | 40 << 8 | 63 << 16, place as u32);
        field.send(0x509, row.as_mut_ptr() as u64, cells.as_mut_ptr() as i64)
    };
    assert!(ask(&mut row, &mut cells, at("links") - 2) == 0 && row[0] >> 16 == 2 && row[1] == 50 && row[6] & 255 == 1 && [cells[0], cells[10]] == [1800, 2400], "{row:?}");
    assert!(ask(&mut row, &mut cells, at("i1") - 2) == 0 && row[6] & 255 == 2 && [cells[0], cells[10]] == [900, 1100]);
    assert!(ask(&mut row, &mut cells, at("Ende")) != 0);
    ask(&mut row, &mut cells, at("links") - 2);
    cells.copy_within(10..20, 20);
    cells[0] = 1200;
    cells[10] = 600;
    (row[0], row[6]) = (28 | 40 << 8 | 3 << 16 | 1 << 24, 1 << 8);
    assert!(field.send(0x533, row.as_ptr() as u64, cells.as_ptr() as i64) == 0 && field.shown().contains("einück||davor"), "{:?}", field.shown());
    (row[0], row[6]) = (28 | 40 << 8 | 2 << 16 | 1 << 24, 2 << 8);
    assert!(field.send(0x533, row.as_ptr() as u64, cells.as_ptr() as i64) == 0 && field.shown() == "<links/rechts/einück||>Ende", "{:?}", field.shown());
    field.send(0xc7, 0, 0);
    field.send(0xc7, 0, 0);
    assert!(field.shown() == start && field.save(RTF) == saved);
}

/// FORMATRANGE
#[repr(C)]
struct Page {
    dc: nt::Word,
    target: nt::Word,
    area: [i32; 4],
    page: [i32; 4],
    range: [i32; 2],
}
unsafe fn pages(parent: u64) {
    let field = Field::new(parent, "RICHEDIT50W", FIELD);
    let mut text = String::from(r"{\rtf1\ansi ");
    for number in 0..60 {
        text += &format!(r"Absatz {number} mit etwas mehr Text, damit er auf dem Papier umbricht.\par ");
        if number % 10 == 5 {
            text += r"\trowd\clbrdrt\brdrs\cellx1000\cellx3000\pard\intbl a\cell b\cell\row\pard ";
        }
    }
    field.load(RTF, (text + "}").as_bytes());
    let length = field.send(0x45f, &[0u32, 1200] as *const _ as u64, 0);
    let (dc, bitmap) = (CreateCompatibleDC(0), CreateBitmap(400, 300, 1, 32, null()));
    SelectObject(dc, bitmap);
    let empty = vec![0u32; 400 * 300];
    let shot = || {
        let mut pixels = empty.clone();
        NyuCopyBitmap(bitmap, pixels.as_mut_ptr(), 400, 300);
        pixels.iter_mut().for_each(|pixel| *pixel &= 0xff_ffff);
        pixels
    };
    let clear = || fill(dc, &grafik::Rect::sized(0, 0, 400, 300), 0xff_ffff);
    // 3,5 mal 2,5 Zoll mit Rand
    let order = |from: i64| Page { dc: dc as nt::Word, target: dc as nt::Word, area: [300, 300, 5340, 3900], page: [0, 0, 5640, 4200], range: [from as i32, -1] };
    let (lines, mut from, mut count) = (field.send(0xba, 0, 0), 0, 0);
    while from < length {
        let mut page = order(from);
        let next = field.send(0x439, 0, &raw mut page as i64);
        assert!(next > from && page.area[3] <= 3900 && page.area[3] > 300, "{from} {next} {:?}", page.area);
        clear();
        assert!(field.send(0x439, 1, &mut order(from) as *mut _ as i64) == next);
        let full = shot();
        assert!(full.iter().any(|&pixel| pixel != 0xff_ffff));
        // Rand bleibt frei
        assert!(full.iter().enumerate().all(|(at, &pixel)| pixel == 0xff_ffff || (19..=357).contains(&(at % 400)) && (20..260).contains(&(at / 400))));
        // In zwei Streifen ergibt es dasselbe.
        clear();
        field.send(0x439, 0, &mut order(from) as *mut _ as i64);
        for band in [[0, 0, 5640, 1500], [0, 1500, 5640, 4200]] {
            assert!(field.send(0x433, 0, &raw const band as i64) == 1);
        }
        assert!(shot() == full);
        (from, count) = (next, count + 1);
    }
    assert!(count > 5 && from == length, "{count}");
    // Am Bildschirm hat sich nichts geändert.
    assert!(field.send(0xba, 0, 0) == lines && field.send(0x439, 0, 0) == 0 && field.send(0x433, 0, &[0i32, 0, 100, 100] as *const _ as i64) == 0);
    // Nur ein Teil, und zu wenig Platz
    let mut page = order(0);
    page.range = [5, 9];
    assert!(field.send(0x439, 1, &raw mut page as i64) == 9);
    page = order(0);
    page.area[3] = 310;
    assert!(field.send(0x439, 0, &raw mut page as i64) > 0);
    // Breite in Twips statt der des Fensters
    assert!(field.send(0x448, 0, 1500) == 1 && field.send(0xba, 0, 0) > lines && field.send(0x448, 0, 0) == 1 && field.send(0xba, 0, 0) == lines);
    DeleteDC(dc);
    DeleteObject(bitmap);
    DestroyWindow(field.0);
}

/// Zum Ansehen: ein Brief mit Bild und Tabelle
fn letter() -> String {
    let rainbow = [0xff4d8d, 0xff9a3c, 0xffd93b, 0x3ddc84, 0x2fb5ff, 0x9a5bff];
    let picture = dib(180, 90, |x, y| {
        // Achtmal so fein gerechnet und gemittelt, damit die Bögen glatt sind
        let mut sum = [0u32; 3];
        for part in 0..64 {
            let (x, y) = (8 * (x - 90) + part % 8, 8 * (82 - y) - part / 8);
            let far = (x * x + y * y).isqrt();
            let ink: u32 = if (320..608).contains(&far) && y > 0 { rainbow[((607 - far) / 48) as usize] } else { 0xf4f4f7 };
            sum.iter_mut().enumerate().for_each(|(i, sum)| *sum += ink >> (8 * i) & 255);
        }
        sum[0] / 64 | sum[1] / 64 << 8 | sum[2] / 64 << 16
    });
    let cell = |right: i32, extra: &str| format!(r"\clbrdrl\brdrs\brdrw10\brdrcf1\clbrdrt\brdrs\brdrw10\brdrcf1\clbrdrr\brdrs\brdrw10\brdrcf1\clbrdrb\brdrs\brdrw10\brdrcf1{extra}\cellx{right}");
    let row = |extra: &str| format!(r"\trowd\trgaph110\trleft0{}{}{}", cell(2300, extra), cell(4600, extra), cell(6300, extra));
    let mut text = format!(r"{{\rtf1\ansi{{\fonttbl{{\f0 UwU Sans;}}}}{{\colortbl;\red190\green190\blue198;\red238\green238\blue242;}}\f0\fs34\b Ausflug\b0\fs20\par\par {{\pict\dibitmap0 {}}} Ein Bild im Text\par\par ", hex(&picture));
    text += &format!(r"{}\pard\intbl\b Was\cell Wann\cell\qr Preis\b0\cell\row ", row(r"\clcbpat2"));
    // Eine Tabelle in der Zelle
    let inner = |right: i32| cell(right, "");
    let nested = format!(r"Samstag\par\pard\intbl\itap2 10 Uhr\nestcell Altbau\nestcell{{\*\nesttableprops\trowd\trgaph70{}{}\nestrow}}\pard\intbl\itap2 14 Uhr\nestcell Neubau\nestcell{{\*\nesttableprops\trowd\trgaph70{}{}\nestrow}}\pard\intbl",
        inner(900), inner(2000), inner(900), inner(2000));
    for (what, when, price) in [("Zugfahrt", "Samstag, 9:14 Uhr ab Gleis 3, mit Umstieg", "24,90"), ("Museum", nested.as_str(), "12,00"), ("Mittagessen", "danach", "18,50")] {
        text += &format!(r"{}\pard\intbl {what}\cell {when}\cell\qr {price}\cell\row ", row(""));
    }
    text + r"\pard\par Unter der Tabelle geht der Text weiter.\par}"
}
pub unsafe fn show_table() {
    LoadLibraryA(c"riched20.dll".as_ptr().cast());
    let parent = window();
    let field = Field::new(parent, "RICHEDIT50W", FIELD);
    SetWindowPos(field.0, 0, 0, 0, 498, 366, 0x14);
    assert!(field.load(RTF, letter().as_bytes()).1 == 0);
    SetFocus(field.0);
    // Das Bild mit seinen Ziehpunkten
    field.select(9, 10);
    wait(parent);
}
/// Dieselbe Seite, wie sie ein Drucker bekäme, in ein Fenster gezeichnet
pub unsafe fn show_page() {
    LoadLibraryA(c"riched20.dll".as_ptr().cast());
    let parent = window();
    SetWindowPos(parent, 0, 50, 50, 500, 460, 0x14);
    let field = Field::new(parent, "RICHEDIT50W", FIELD);
    ShowWindow(field.0, 0);
    assert!(field.load(RTF, letter().as_bytes()).1 == 0);
    let paper = CreateWindowExW(0, wide("Static").as_ptr(), null(), 0x5000_000e, 0, 0, 500, 430, parent, 8, 0, 0);
    let (dc, bitmap) = (CreateCompatibleDC(0), CreateBitmap(500, 430, 1, 32, null()));
    SelectObject(dc, bitmap);
    fill(dc, &grafik::Rect::sized(0, 0, 500, 430), 0xff_ffff);
    let mut page = Page { dc: dc as nt::Word, target: dc as nt::Word, area: [450, 450, 7050, 6300], page: [0, 0, 7500, 6450], range: [0, -1] };
    field.send(0x439, 1, &raw mut page as i64);
    DeleteDC(dc);
    SendMessageW(paper, 0x172, 0, bitmap as i64);
    wait(parent);
}
unsafe fn wait(parent: u64) {
    while IsWindow(parent) != 0 {
        let mut message = [0u64; 6];
        if GetMessageW(&mut message, 0, 0, 0) <= 0 {
            break;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
}

unsafe fn window() -> u64 {
    let class = wide("PruefungRichEdit");
    RegisterClassExW(&Class { size: size_of::<Class>() as u32, style: 0, proc: parent_proc, class_extra: 0, window_extra: 0, instance: 0, icon: 0, cursor: 0,
        background: 0, menu: null(), name: class.as_ptr(), small_icon: 0 });
    let parent = CreateWindowExW(0, class.as_ptr(), null(), 0x10cf_0000, 50, 50, 500, 400, 0, 0, 0, 0);
    assert!(parent != 0);
    parent
}
/// Zum Ziehen mit der Maus: zwei Felder untereinander
pub unsafe fn show_drag() {
    LoadLibraryA(c"riched20.dll".as_ptr().cast());
    let parent = window();
    let fields = [r"{\rtf1 Hier steht {\b fetter Text} im oberen Feld.}", r"{\rtf1 Das untere Feld.}"].map(|text| {
        let field = Field::new(parent, "RICHEDIT50W", FIELD);
        assert!(field.load(RTF, text.as_bytes()).1 == 0);
        field
    });
    for (field, top) in fields.iter().zip([10, 180]) {
        SetWindowPos(field.0, 0, 10, top, 465, 160, 0x14);
    }
    fields[0].select(11, 22);
    SetFocus(fields[0].0);
    wait(parent);
}
/// Zum Ansehen: ein Feld mit allem, was es kann. Läuft, bis das Fenster zugeht.
pub unsafe fn show() {
    LoadLibraryA(c"riched20.dll".as_ptr().cast());
    let parent = window();
    let field = Field::new(parent, "RICHEDIT50W", FIELD);
    SetWindowPos(field.0, 0, 10, 10, 465, 340, 0x14);
    let text = concat!(r"{\rtf1\ansi\deff0{\fonttbl{\f0 UwU Sans;}{\f1\fmodern UwU Mono;}}{\colortbl ;\red190\green40\blue90;\red255\green230\blue150;}",
        r"\pard\qc\fs40\b Text mit Aussehen\b0\fs20\par\pard\par Hier steht {\b fett}, {\i kursiv}, {\ul unterstrichen}, {\strike durchgestrichen}, ",
        r"{\cf1 farbig} und {\highlight2 markiert}. H{\sub 2}O, x{\super 2}, ein langer Satz bricht am Rand von selbst um.\par\par",
        r"{\pntext\'B7\tab}{\*\pn\pnlvlblt}\li360\fi-360 Erster Punkt\par Zweiter Punkt\par\pard{\*\pn\pnlvlbody\pndec\pnstart1}\li360\fi-360 Erstens\par Zweitens\par",
        r"\pard\par\f1 links\tab Mitte\tab rechts\f0\par\pard\qr rechtsb\'fcndig: https://example.com\par}");
    field.send(0x45b, 1, 0);
    assert!(field.load(RTF, text.as_bytes()).1 == 0);
    field.select(26, 30);
    SetFocus(field.0);
    wait(parent);
}

pub unsafe fn run() {
    // Alle drei Namen führen zur selben Bibliothek.
    let modules = [c"RICHED20.DLL", c"riched32.dll", c"Msftedit.dll"].map(|name| LoadLibraryA(name.as_ptr().cast()));
    assert!(modules[0] != 0 && modules == [modules[0]; 3], "{modules:x?}");
    let parent = window();
    text(parent);
    looks(parent);
    rtf(parent);
    news(parent);
    clipboard(parent);
    pictures(parent);
    drawings(parent);
    tables(parent);
    pages(parent);
    own_words(parent);
    targets(parent);
    chance(parent);
    DestroyWindow(parent);
}
