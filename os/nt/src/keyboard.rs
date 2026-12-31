// SPDX-License-Identifier: GPL-2.0-or-later
//! Tastaturlayouts: welche Nummer (`VK_…`) und welches Zeichen eine Taste hat. Kernel und
//! `user32` benutzen dieselben Tabellen, sonst passten Tastendruck und Zeichen nicht zusammen.
//! Tottasten stehen darin als Zeichen, die sich mit einem anderen verbinden (ab U+0300).

mod tables;
pub use tables::LAYOUTS;

/// Nummern bei Windows für die Tasten 0x3a bis 0x58
const OTHER_KEYS: [u8; 31] = [0x14, 0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x90, 0x91,
    0x67, 0x68, 0x69, 0x6d, 0x64, 0x65, 0x66, 0x6b, 0x61, 0x62, 0x63, 0x60, 0x6e, 0, 0, 0xe2, 0x7a, 0x7b];
/// Und mit vorangestelltem 0xe0 ab 0x47
const MOVE_KEYS: [u8; 13] = [0x24, 0x26, 0x21, 0, 0x25, 0, 0x27, 0, 0x23, 0x28, 0x22, 0x2d, 0x2e];

/// Eine Belegung. Die Texte gelten für die Tasten 0x02 bis 0x35, `\0` heißt nichts.
pub struct Layout {
    /// Wie bei Windows, 0x407 ist Deutsch
    pub id: u32,
    /// Obere Hälfte von `HKL`, bei den meisten dieselbe Sprache noch einmal
    pub handle: u16,
    pub name: &'static str,
    /// Steht in der Auswahl unter dem Namen.
    pub kind: &'static str,
    /// Steht neben der Uhr.
    pub short: &'static str,
    normal: &'static str,
    shifted: &'static str,
    /// Die Taste neben links Umschalt, auch mit Umschalttaste
    extra: [char; 2],
    /// Mit AltGr: Taste, Zeichen, Zeichen mit Umschalttaste. Leer: Rechts Alt ist wie links.
    pub alt_gr: &'static [(u8, char, char)],
    /// Nummern der Tasten, die weder Buchstabe noch Ziffer sind
    signs: &'static [(u8, u8)],
    /// Komma oder Punkt auf dem Ziffernblock
    point: char,
    caps: Caps,
}
/// Was die Feststelltaste tut. Buchstaben schreibt sie überall groß, wenn der große auf derselben Taste liegt.
enum Caps {
    Letters,
    /// Auch auf diesen Tasten wirkt sie wie die Umschalttaste, etwa auf den Ziffern in Frankreich.
    Also(&'static [u8]),
    /// Liegt mit der Umschalttaste etwas anderes darauf, schreibt sie trotzdem groß, etwa Ü in der Schweiz.
    Upper,
}
impl Layout {
    pub fn find(id: u32) -> Option<&'static Layout> {
        LAYOUTS.iter().find(|layout| layout.id == id)
    }
    /// Wie `HKL`: Unten steht die Sprache, oben das Layout. Hat eine Sprache mehrere, steht oben eine eigene Nummer, die mit `f` anfängt.
    pub fn hkl(&self) -> u32 {
        u32::from(self.handle) << 16 | self.id & 0xffff
    }
    /// Schreibt rechts Alt eigene Zeichen?
    pub fn has_alt_gr(&self) -> bool {
        !self.alt_gr.is_empty()
    }
}

const NUMBERS: &str = "789-456+1230";

/// Nummer der Taste bei Windows
pub fn number(layout: &Layout, scan: u8, extended: bool) -> Option<u8> {
    let number = match scan {
        0x47..=0x53 if extended => MOVE_KEYS[usize::from(scan) - 0x47],
        0x1c => 0x0d,
        0x1d => 0x11,
        0x38 => 0x12,
        0x35 if extended => 0x6f,
        0x5b if extended => 0x5b,
        0x5c if extended => 0x5c,
        0x5d if extended => 0x5d,
        // Stumm, leiser, lauter
        0x20 if extended => 0xad,
        0x2e if extended => 0xae,
        0x30 if extended => 0xaf,
        // Druck, mit gehaltenem Alt schickt eine alte Tastatur 0x54.
        0x37 if extended => 0x2c,
        0x54 if !extended => 0x2c,
        _ if extended => 0,
        0x01 => 0x1b,
        0x0e => 0x08,
        0x0f => 0x09,
        0x2a | 0x36 => 0x10,
        0x37 => 0x6a,
        0x39 => 0x20,
        0x56 => layout.signs.iter().find(|sign| sign.0 == scan).map_or(0xe2, |sign| sign.1),
        0x3a..=0x58 => OTHER_KEYS[usize::from(scan) - 0x3a],
        0x02..=0x35 => match layout.signs.iter().find(|sign| sign.0 == scan) {
            Some(sign) => sign.1,
            // Ziffern liegen fast überall gleich, auch wo man sie nur mit der Umschalttaste schreibt.
            None if scan <= 0x0b => b'0' + (scan - 1) % 10,
            None => u8::try_from(layout.normal.chars().nth(usize::from(scan) - 2)?.to_ascii_uppercase()).ok()?,
        },
        _ => 0,
    };
    (number != 0).then_some(number)
}
/// Umgekehrt: die Taste zu einer Nummer
pub fn scan(layout: &Layout, number: u8) -> Option<(u8, bool)> {
    [false, true].into_iter().flat_map(|extended| (1..=0x5d).map(move |scan| (scan, extended)))
        .find(|&(scan, extended)| self::number(layout, scan, extended) == Some(number))
}

/// Welche Umschalttasten gelten
#[derive(Clone, Copy, Default)]
pub struct Shift {
    pub shift: bool,
    pub caps: bool,
    pub alt_gr: bool,
}
/// Tottasten: das Zeichen aus der Tabelle, das Zeichen für sich allein und was es mit Buchstaben ergibt, immer paarweise
const DEAD: [(char, char, &str); 20] = [
    ('\u{300}', '`', "aàeèiìoòuùnǹwẁyỳüǜıì"),
    ('\u{301}', '´', "aáeéiíoóuúyýcćgǵkḱlĺmḿnńpṕrŕsśwẃzźüǘæǽøǿåǻıí"),
    ('\u{302}', '^', "aâeêiîoôuûcĉgĝhĥjĵsŝwŵyŷzẑıî"),
    ('\u{303}', '~', "aãnñoõeẽiĩuũyỹvṽ"),
    ('\u{306}', '˘', "aăeĕgğiĭoŏuŭ"),
    ('\u{307}', '˙', "zżcċeėgġ"),
    ('\u{308}', '¨', "aäeëiïoöuüyÿhḧwẅxẍıï"),
    ('\u{30a}', '°', "aåuů"),
    ('\u{30b}', '˝', "oőuű"),
    ('\u{30c}', 'ˇ', "cčdďeěgǧhȟiǐjǰkǩlľnňoǒrřsštťuǔzž"),
    ('\u{327}', '¸', "cçsşgģkķlļnņrŗtţeȩhḩdḑ"),
    ('\u{328}', '˛', "aąeęiįoǫuų"),
    // Diese gibt es nur in einer Sprache: international mit US-Tastatur, Lettisch, Polnisch und Serbisch.
    ('\u{30d}', '\'', "aáeéiíoóuúyýcç"),
    ('\u{30e}', '"', "aäeëiïoöuüyÿ"),
    ('\u{304}', '\'', "aācčeēgģiīkķlļnņoōrŗsšuūzž"),
    ('\u{305}', '"', "aĀcČeĒgĢiĪkĶlĻnŅoŌrŖsŠuŪzŽ"),
    ('\u{331}', '´', "aācčeēgģiīkķlļnņoōrŗsšuūzž"),
    ('\u{332}', '¨', "aĀcČeĒgĢiĪkĶlĻnŅoŌrŖsŠuŪzŽ"),
    ('\u{334}', '~', "aącćeęlłnńoósśxźzż"),
    ('\u{326}', '‚', "cçsş"),
];
/// Das Zeichen einer Tottaste für sich allein, `None` bei allen anderen
pub fn alone(dead: char) -> Option<char> {
    DEAD.iter().find(|one| one.0 == dead).map(|one| one.1)
}
/// Tottaste und das Zeichen danach. `None`: Beide stehen einzeln da.
pub fn combine(dead: char, c: char) -> Option<char> {
    let &(_, alone, pairs) = DEAD.iter().find(|one| one.0 == dead)?;
    if c == ' ' {
        return Some(alone);
    }
    let small = c.to_lowercase().next()?;
    let mut pairs = pairs.chars();
    let found = loop {
        let (from, to) = (pairs.next()?, pairs.next()?);
        if from == small {
            break to;
        }
    };
    if small == c {
        return Some(found);
    }
    // Manches gibt es groß nicht als ein Zeichen.
    large(found)
}

/// Der große Buchstabe, wenn es ihn als ein Zeichen gibt
fn large(c: char) -> Option<char> {
    let mut large = c.to_uppercase();
    large.next().filter(|_| large.next().is_none())
}
fn follows_caps(normal: char, shifted: char) -> bool {
    normal.is_alphabetic() && large(normal) == Some(shifted)
}

/// Was eine Taste schreibt. `\n` ist die Eingabetaste, `\u{8}` die Rücktaste.
pub fn character(layout: &Layout, scan: u8, extended: bool, Shift { shift, caps, alt_gr }: Shift) -> Option<char> {
    if extended {
        return match scan {
            0x1c => Some('\n'),
            0x35 => Some('/'),
            _ => None,
        };
    }
    if alt_gr {
        let &(_, normal, shifted) = layout.alt_gr.iter().find(|one| one.0 == scan)?;
        let upper = shift != (caps && normal.is_alphabetic() && shifted.is_alphabetic());
        return Some(if upper { shifted } else { normal }).filter(|&c| c != '\0');
    }
    match scan {
        0x01 => Some('\u{1b}'),
        0x0e => Some('\u{8}'),
        0x0f => Some('\t'),
        0x39 => Some(' '),
        0x37 => Some('*'),
        0x56 => Some(layout.extra[usize::from(shift)]),
        0x53 => Some(layout.point),
        0x47..=0x52 => NUMBERS.chars().nth(scan as usize - 0x47),
        0x02..=0x35 => {
            let index = scan as usize - 2;
            let normal = layout.normal.chars().nth(index)?;
            let shifted = layout.shifted.chars().nth(index)?;
            let follows = follows_caps(normal, shifted) || matches!(layout.caps, Caps::Also(keys) if keys.contains(&scan));
            let c = if shift != (caps && follows) { shifted } else { normal };
            let c = if caps && !follows && normal.is_alphabetic() && matches!(layout.caps, Caps::Upper) { large(c).unwrap_or(c) } else { c };
            (c != '\0').then_some(c)
        }
        _ => None,
    }
}
