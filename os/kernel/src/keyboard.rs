// SPDX-License-Identifier: GPL-2.0-or-later
//! PS/2-Tastatur. Die Belegung kommt aus `layouts`. USB-Tastaturen liefern über `usb` dieselben Tastencodes.
//! Die Maus hängt am selben Controller, ihre Bytes gehen an `mouse`.
use crate::{layouts, mouse, port, scheduler::Event, sync::SpinLock};
use alloc::collections::VecDeque;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use nt::keyboard as tables;

const DATA: u16 = 0x60;
const CONTROL: u16 = 0x64;
const LIMIT: usize = 128;
/// `VK_PACKET`: ein Zeichen ohne eigene Taste
const PACKET: u8 = 0xe7;

/// Wird gesetzt, sobald Tastencodes oder Mausmeldungen bereitliegen.
pub static INPUT: Event = Event::new(false);

/// Am alten Anschluss hat schon jemand getippt.
static USED: AtomicBool = AtomicBool::new(false);
pub fn was_used() -> bool {
    USED.load(Relaxed)
}

/// Codes gingen verloren.
static OVERFLOW: AtomicBool = AtomicBool::new(false);
/// Und von welcher Tastatur sie kommen, siehe `layouts`
static CODES: SpinLock<VecDeque<(u8, u32)>> = SpinLock::new(VecDeque::new());

/// Wartet begrenzt, denn viele neue PCs haben diesen Controller nicht mehr.
unsafe fn send(port: u16, value: u8) -> Option<()> {
    for _ in 0..100_000 {
        if port::read8(CONTROL) & 2 == 0 {
            port::write8(port, value);
            return Some(());
        }
    }
    None
}
unsafe fn receive() -> Option<u8> {
    (0..100_000).find_map(|_| (port::read8(CONTROL) & 1 != 0).then(|| port::read8(DATA)))
}
/// Antwort der Maus. Was die Tastatur gerade schickt, zählt nicht.
unsafe fn receive_mouse() -> Option<u8> {
    (0..100_000).find_map(|_| {
        let status = port::read8(CONTROL);
        if status & 1 == 0 {
            return None;
        }
        let byte = port::read8(DATA);
        (status & 0x20 != 0).then_some(byte)
    })
}

/// Ändert die Einstellungen des Controllers und schaltet danach die Tastatur ein. Solange muss
/// sie still sein, sonst gilt eine gerade gedrückte Taste als Einstellung.
unsafe fn configure(clear: u8, set: u8) -> Option<()> {
    send(CONTROL, 0xad)?;
    for _ in 0..1024 {
        if port::read8(CONTROL) & 1 == 0 {
            break;
        }
        port::read8(DATA);
    }
    send(CONTROL, 0x20)?;
    let config = receive()?;
    send(CONTROL, 0x60)?;
    send(DATA, config & !(clear | 0b0001_0000) | set)?;
    send(CONTROL, 0xae)
}

/// Liefert `None`, wenn keine PS/2-Tastatur antwortet.
///
/// # Safety
/// Nur einmal beim Start aufrufen, Interrupts müssen aus sein.
pub unsafe fn init() -> Option<()> {
    // Platz vorab holen: In der Interrupt-Routine soll nichts angefordert werden.
    CODES.lock().reserve(LIMIT);
    if port::read8(CONTROL) == 0xff {
        return None;
    }
    send(CONTROL, 0xa7)?; // Maus aus
    // Tastatur-Interrupt an, Maus-Interrupt aus, einheitliche Tastencodes
    configure(0b0010_0010, 0b0100_0001)?;
    send(DATA, 0xf4)?; // Tasten melden
    // Vor der Antwort können noch Tasten kommen, die jemand gerade drückt.
    (0..64).find_map(|_| match receive() {
        Some(0xfa) => Some(Some(())),
        Some(_) => None,
        None => Some(None),
    })?
}

/// Liefert `None`, wenn keine Maus antwortet.
///
/// # Safety
/// Wie `init`, und erst danach.
pub unsafe fn init_mouse() -> Option<()> {
    send(CONTROL, 0xa8)?; // Anschluss der Maus an
    configure(0b0010_0000, 0b0000_0010)?; // ihr Interrupt an
    mouse::init(|byte| {
        send(CONTROL, 0xd4)?; // das nächste Byte geht an die Maus
        send(DATA, byte)?;
        receive_mouse()
    }, || receive_mouse())
}

/// Holt ab, was beide Geräte geschickt haben. Hier wird nur gesammelt, nichts verarbeitet.
/// Bleibt etwas liegen, meldet sich der Controller nie wieder. Deshalb wird er ganz geleert, und
/// `desktop` ruft das auch ohne Interrupt gelegentlich auf. Liefert, ob etwas da war. Begrenzt nur, falls er defekt ist.
pub fn collect() -> bool {
    static PORT: SpinLock<()> = SpinLock::new(());
    let _port = PORT.lock();
    for i in 0..1024 {
        let status = unsafe { port::read8(CONTROL) };
        if status & 1 == 0 || status == 0xff {
            return i > 0;
        }
        let byte = unsafe { port::read8(DATA) };
        if status & 0x20 != 0 { mouse::push(byte) } else { push(byte) }
    }
    true
}
/// Eine Taste einer USB-Tastatur mit dieser Kennung. 0x100 = mit vorangestelltem 0xe0
pub fn add(board: u32, scan: u16, down: bool) {
    let code = scan as u8 | if down { 0 } else { 0x80 };
    push_all(board, &[0xe0, code][usize::from(scan & 0x100 == 0)..]);
}
fn push(code: u8) {
    USED.store(true, Relaxed);
    push_all(0, &[code]);
}
fn push_all(board: u32, new: &[u8]) {
    let mut codes = CODES.lock();
    if codes.len() + new.len() > LIMIT {
        // Fehlt ein Loslassen, bliebe die Taste für immer gedrückt. Lieber neu anfangen.
        codes.clear();
        OVERFLOW.store(true, Relaxed);
    }
    codes.extend(new.iter().map(|&code| (code, board)));
}

/// Lässt den Puffer überlaufen, während Strg gedrückt ist.
#[cfg(feature = "selftest")]
pub fn test_overflow() {
    let mut keyboard = Keyboard::default();
    let codes = |codes: &[u8]| codes.iter().for_each(|&code| push(code));
    codes(&[0x1d]);
    assert!(keyboard.next().is_some_and(|key| key.code == 0x11) && keyboard.control);
    codes(&[0x9d]); // Loslassen, geht gleich verloren
    codes(&[0x1e; LIMIT]);
    assert!(keyboard.next().is_some_and(|key| key.c == Some('a')) && !keyboard.control, "Strg klemmt");
    assert!(keyboard.next().is_none());

    // Nummern der Tasten wie bei Windows
    let mut press = |bytes: &[u8]| {
        codes(bytes);
        let key = core::iter::from_fn(|| keyboard.next()).last().unwrap();
        (key.code, key.down, key.c)
    };
    assert!(press(&[0x15]) == (b'Z', true, Some('z')) && press(&[0x95]) == (b'Z', false, None));
    assert!(press(&[0xe0, 0x4b]) == (0x25, true, None) && press(&[0x4b]) == (0x64, true, Some('4')));
    assert!(press(&[0x1a]) == (0xba, true, Some('ü')) && press(&[0x3b]) == (0x70, true, None));
    assert!(press(&[0x1c]) == (0x0d, true, Some('\n')) && press(&[0xe0, 0x53]) == (0x2e, true, None));
    assert!(press(&[0x1d, 0x2e]) == (b'C', true, Some('\u{3}')) && press(&[0x9d]) == (0x11, false, None));
    // Alt nennt das Zeichen, AltGr meldet zusätzlich Strg und schreibt.
    assert!(press(&[0x38]) == (0x12, true, None) && press(&[0x26]) == (b'L', true, Some('l')));
    assert!(press(&[0xb8]) == (0x12, false, None));
    let mut all = |bytes: &[u8]| {
        codes(bytes);
        core::iter::from_fn(|| keyboard.next()).map(|key| (key.code, key.down, key.c)).collect::<alloc::vec::Vec<_>>()
    };
    assert!(all(&[0xe0, 0x38, 0x08]) == [(0x11, true, None), (0x12, true, None), (b'7', true, Some('{'))]);
    assert!(all(&[0xe0, 0xb8, 0x08]) == [(0x11, false, None), (0x12, false, None), (b'7', true, Some('7'))]);
    // Tottasten: ´ und e, ` und A, ^ und Leertaste, ´ und x, zweimal ^
    assert!(all(&[0x0d]) == [(0xdd, true, None)] && all(&[0x8d, 0x12]) == [(0xdd, false, None), (b'E', true, Some('é'))]);
    assert!(all(&[0x2a, 0x0d, 0x1e, 0xaa]).iter().filter_map(|key| key.2).eq(['À']));
    for (bytes, wanted) in [([0x29, 0x39], "^"), ([0x0d, 0x2d], "´x"), ([0x29, 0x29], "^^"), ([0x29, 0x1e], "â")] {
        assert!(all(&bytes).iter().filter_map(|key| key.2).eq(wanted.chars()), "Tottaste: {wanted}");
    }
    let mut press = |bytes: &[u8]| all(bytes).pop().unwrap();
    assert!(press(&[0x01]) == (0x1b, true, Some('\u{1b}')) && press(&[0x0f]) == (9, true, Some('\t')));
}

/// Was die anderen Layouts anders machen als das deutsche
#[cfg(feature = "selftest")]
pub fn test_layouts() {
    use tables::{alone, character, combine, number, Layout, Shift, LAYOUTS};
    for (at, layout) in LAYOUTS.iter().enumerate() {
        let name = layout.name;
        assert!(LAYOUTS[..at].iter().all(|other| (other.id, other.name) != (layout.id, name) && (other.id as u16, other.handle) != (layout.id as u16, layout.handle)), "{name}");
        // Ohne Eingabetaste, links Strg und links Umschalt
        for scan in (0x02..=0x0d).chain(0x10..=0x1b).chain(0x1e..=0x29).chain(0x2b..=0x35).chain([0x56]) {
            let read = |shift, alt_gr| character(layout, scan, false, Shift { shift, caps: false, alt_gr });
            assert!(number(layout, scan, false).is_some_and(|code| code != 0) && read(false, false).is_some(), "{name}: {scan:x}");
            // Jede Tottaste muss mit der Leertaste ihr eigenes Zeichen geben.
            for c in [read(false, false), read(true, false), read(false, true), read(true, true)].into_iter().flatten() {
                assert!(!('\u{300}'..'\u{370}').contains(&c) || alone(c).is_some(), "{name}: {scan:x} {:x}", u32::from(c));
            }
        }
    }
    let write = |id, scan, shift, caps| character(Layout::find(id).unwrap(), scan, false, Shift { shift, caps, alt_gr: false });
    // Frankreich: Ziffern nur mit der Umschalttaste oder der Feststelltaste
    assert!([(false, false), (true, false), (false, true), (true, true)].map(|(shift, caps)| write(0x40c, 0x03, shift, caps)) == [Some('é'), Some('2'), Some('2'), Some('é')]);
    // Schweiz: ü und è auf einer Taste, die Feststelltaste macht beide groß. Tschechien genauso auf den Ziffern
    assert!([(false, false), (true, false), (false, true), (true, true)].map(|(shift, caps)| write(0x807, 0x1a, shift, caps)) == [Some('ü'), Some('è'), Some('Ü'), Some('È')]);
    assert!(write(0x405, 0x03, false, true) == Some('Ě') && write(0x405, 0x03, true, true) == Some('2'));
    // Italien und Deutschland: Da bleibt es klein.
    assert!(write(0x410, 0x1a, false, true) == Some('è') && write(0x407, 0x0c, false, true) == Some('ß') && write(0x407, 0x02, false, true) == Some('1'));
    assert!(write(0x41f, 0x17, false, true) == Some('I') && write(0x41f, 0x28, false, true) == Some('İ'));
    assert!(number(Layout::find(0x40e).unwrap(), 0x0b, false) == Some(0xc0) && number(Layout::find(0x40c).unwrap(), 0x10, false) == Some(b'A'));
    for (dead, c, wanted) in [('\u{328}', 'e', 'ę'), ('\u{30d}', 'e', 'é'), ('\u{30e}', 'U', 'Ü'), ('\u{334}', 'x', 'ź'), ('\u{304}', 'g', 'ģ'), ('\u{301}', 'ı', 'í')] {
        assert!(combine(dead, c) == Some(wanted), "{:x} {c}", u32::from(dead));
    }
}

/// Umschalttasten und Umrechnung in Zeichen.
#[derive(Default)]
pub struct Keyboard {
    extended: bool,
    pub shift: [bool; 2],
    pub alt: bool,
    pub alt_gr: bool,
    pub control: bool,
    caps: bool,
    /// Kommt als Nächstes, siehe AltGr und Tottasten in `translate`.
    pending: [Option<Key>; 2],
    /// Diese Tottaste wartet auf ein Zeichen.
    dead: Option<char>,
    /// Alt und die Starttaste sind vertauscht, damit ⌘ neben der Leertaste liegt.
    swapped: bool,
    /// Diese davon sind unten. Solange bleibt es, wie es ist, sonst klemmt eine.
    outer: u8,
}

/// Eine gedrückte oder losgelassene Taste
#[derive(Clone, Copy)]
pub struct Key {
    /// Nummer wie bei Windows (`VK_…`)
    pub code: u8,
    /// Nummer von der Tastatur
    pub scan: u8,
    pub extended: bool,
    pub down: bool,
    /// Was sie schreibt. `\n` = Eingabe, `\u{8}` = Rücktaste, mit Strg Steuerzeichen wie
    /// `\u{3}` = Strg+C. Mit Alt schreibt sie nichts, das Zeichen wählt aber ein Menü.
    pub c: Option<char>,
    /// Eine Tottaste schreibt erst mit der nächsten Taste etwas.
    pub dead: Option<char>,
}
impl Keyboard {
    /// Nur Strg ist unten.
    #[cfg(feature = "selftest")]
    pub fn control() -> Self {
        Keyboard { control: true, ..Default::default() }
    }
    /// Was bei dieser Taste gehalten wird, in den Bits von Windows (`dwControlKeyState`)
    pub fn held(&self, key: &Key) -> u32 {
        const RIGHT_ALT: u32 = 1;
        const LEFT_ALT: u32 = 2;
        const LEFT_CONTROL: u32 = 8;
        const SHIFT: u32 = 0x10;
        const CAPS: u32 = 0x80;
        const EXTENDED: u32 = 0x100;
        [(self.alt_gr, RIGHT_ALT | LEFT_CONTROL), (self.alt && !self.alt_gr, LEFT_ALT), (self.control, LEFT_CONTROL), (self.shift != [false; 2], SHIFT),
            (self.caps, CAPS), (key.extended, EXTENDED)].iter().filter(|(on, _)| *on).fold(0, |all, (_, bit)| all | bit)
    }
    /// Dasselbe, aber mit Strg, siehe `Desktop::command_key`
    pub fn as_control(&self) -> Self {
        Keyboard { control: true, shift: self.shift, alt: self.alt, ..Self::default() }
    }
    pub fn next(&mut self) -> Option<Key> {
        if let Some(key) = self.pending.iter_mut().find_map(Option::take) {
            return Some(key);
        }
        loop {
            let (code, board) = {
                let mut codes = CODES.lock();
                if OVERFLOW.swap(false, Relaxed) {
                    *self = Keyboard { caps: self.caps, ..Keyboard::default() };
                }
                codes.pop_front()?
            };
            if let Some(key) = self.translate(code, board) {
                return Some(key);
            }
        }
    }

    /// Vertauscht Alt und Starttaste, wenn der Benutzer das bei der Vorlage „macOS“ so will.
    fn swap(&mut self, scan: u8, extended: bool, down: bool, board: u32, layout: &tables::Layout) -> (u8, bool) {
        let which = match (scan, extended) {
            (0x38, false) => 0,
            (0x38, true) if !layout.has_alt_gr() => 1,
            (0x5b, true) => 2,
            (0x5c, true) => 3,
            _ => return (scan, extended),
        };
        if self.outer == 0 {
            // Bei Apple (USB-Kennung 0x05ac) liegt ⌘ schon richtig.
            self.swapped = board & 0xffff != 0x05ac && crate::desktop::shortcuts::template() == nt::shortcut::Template::Mac(true);
        }
        if down { self.outer |= 1 << which } else { self.outer &= !(1 << which) }
        if self.swapped { [(0x5b, true), (0x5c, true), (0x38, false), (0x38, false)][which] } else { (scan, extended) }
    }
    fn translate(&mut self, code: u8, board: u32) -> Option<Key> {
        if code == 0xe0 {
            self.extended = true;
            return None;
        }
        let extended = core::mem::take(&mut self.extended);
        let (scan, down) = (code & 0x7f, code & 0x80 == 0);
        // Manche Tasten schicken zusätzlich ein vorgetäuschtes Umschalten.
        if extended && matches!(scan, 0x2a | 0x36) {
            return None;
        }
        let layout = layouts::of(board);
        layouts::used(board);
        let (scan, extended) = self.swap(scan, extended, down, board, layout);
        // AltGr wird losgelassen.
        let mut split = false;
        match (scan, extended) {
            (0x2a, false) => self.shift[0] = down,
            (0x36, false) => self.shift[1] = down,
            (0x1d, _) => self.control = down,
            (0x38, false) => self.alt = down,
            // Ohne eigene Zeichen ist rechts Alt wie links.
            (0x38, true) if down && layout.has_alt_gr() => self.alt_gr = true,
            (0x38, true) if !down && self.alt_gr => (self.alt_gr, split) = (false, true),
            (0x38, true) => self.alt = down,
            (0x3a, false) if down => self.caps = !self.caps,
            _ => {}
        }
        let code = tables::number(layout, scan, extended)?;
        if (scan, extended) == (0x38, true) && (down && self.alt_gr || split && !self.control) {
            // AltGr heißt bei Windows Strg und Alt zusammen. Programme unterscheiden es nur so von Alt.
            self.pending[0] = Some(Key { code, scan, extended, down, c: None, dead: None });
            return Some(Key { code: 0x11, scan: 0x1d, extended: false, down, c: None, dead: None });
        }
        let c = if !down || self.alt && self.control && !self.alt_gr {
            None
        } else if self.control && !self.alt_gr {
            // Strg mit einem Buchstaben ergibt dessen Nummer im Alphabet.
            code.is_ascii_uppercase().then(|| char::from(code - b'A' + 1))
        } else {
            tables::character(layout, scan, extended, tables::Shift { shift: self.shift[0] || self.shift[1], caps: self.caps,
                alt_gr: self.alt_gr })
        };
        let key = Key { code, scan, extended, down, c, dead: None };
        let Some(c) = c else { return Some(key) };
        if self.alt && !self.alt_gr || self.control && !self.alt_gr {
            return Some(Key { c: Some(tables::alone(c).unwrap_or(c)), ..key });
        }
        let is_dead = tables::alone(c).is_some();
        let Some(dead) = self.dead.take() else {
            if is_dead {
                self.dead = Some(c);
                return Some(Key { c: None, dead: Some(c), ..key });
            }
            return Some(key);
        };
        if let Some(both) = tables::combine(dead, c) {
            return Some(Key { c: Some(both), ..key });
        }
        // Beide einzeln. Das erste kommt wie bei Windows ein Zeichen ohne eigene Taste (`VK_PACKET`).
        let first = Key { code: PACKET, scan: 0, extended: false, down: true, c: tables::alone(dead), dead: None };
        self.pending = [Some(Key { down: false, c: None, ..first }), Some(Key { c: Some(tables::alone(c).unwrap_or(c)), ..key })];
        Some(first)
    }
}
