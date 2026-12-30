// SPDX-License-Identifier: GPL-2.0-or-later
//! Aussehen von Sperrbild und Anmeldung (`NyuSetLockLook`), und wie man geht (`NyuEndSession`)

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LockLook {
    /// `LOCK_…`
    pub flags: u32,
    /// 0 klein, 1 mittel, 2 groß
    pub size: u32,
    /// Kräftige Ziffern
    pub bold: u32,
    /// Mitte der Uhr in Tausendsteln des Bildschirms
    pub place: [u32; 2],
    /// Farben oben und unten, nur mit `LOCK_SKY`
    pub sky: [u32; 2],
    pub reserved: u32,
    /// Eigene Stellen, siehe `SPOT_…`: die Mitte des Teils in Tausendsteln, oder zweimal `AUTO`
    pub spots: [[u32; 2]; SPOTS],
    /// Effekte auf Schreibtisch, Sperrbild und Anmelden (`ON_…`)
    pub shows: [[Show; MOST_SHOWS]; 3],
    /// Tempo des Gemalten auf jedem davon, von 0 bis 100
    pub pace: [u32; 3],
    /// So viele Bytes gezogene Effekte liegen hinter dem Gemalten, siehe `grafik::trail`. Dann steht `cells` nicht auf 0.
    pub trails: u32,
    /// Adresse von `PAINTED` Bytes, für jeden der drei `CELLS` von links oben an, 0 = nichts gemalt. Die oberen drei Bits sind der Pinsel
    /// (`BRUSH_…`), die unteren fünf die Stärke. Jedes Byte ist erlaubt, was es nicht gibt, ist nicht zu sehen.
    pub cells: u64,
}
/// So groß ist `LockLook` in Zahlen.
pub const LOOK_WORDS: usize = size_of::<LockLook>() / 4;
impl From<[u32; LOOK_WORDS]> for LockLook {
    fn from(all: [u32; LOOK_WORDS]) -> Self {
        // Beides sind nur Zahlen ohne Lücken dazwischen, jeder Wert ist erlaubt.
        const { assert!(size_of::<LockLook>() == 4 * (8 + 2 * SPOTS + 12 * MOST_SHOWS + 4 + 2)) };
        unsafe { core::mem::transmute(all) }
    }
}
/// Ein Effekt, der über das ganze Bild geht
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Show {
    /// `SHOW_…`, 0 = keiner
    pub kind: u32,
    /// Alles von 0 bis 100
    pub amount: u32,
    pub wind: u32,
    pub speed: u32,
}
pub const SHOW_SNOW: u32 = 1;
pub const SHOW_RAIN: u32 = 2;
pub const SHOW_STARS: u32 = 3;
pub const SHOW_FIREFLIES: u32 = 4;
pub const SHOW_DUST: u32 = 5;
pub const SHOW_FOG: u32 = 6;
pub const SHOW_LEAVES: u32 = 7;
pub const SHOW_SPARKS: u32 = 8;
/// So viele zugleich
pub const MOST_SHOWS: usize = 3;
pub const ON_DESKTOP: usize = 0;
pub const ON_LOCK: usize = 1;
pub const ON_LOGIN: usize = 2;
/// Gemalt wird in einem festen Netz, egal wie groß der Bildschirm ist.
pub const CELL_COLUMNS: usize = 128;
pub const CELL_ROWS: usize = 72;
pub const CELLS: usize = CELL_COLUMNS * CELL_ROWS;
pub const PAINTED: usize = 3 * CELLS;
/// Mehr gezogene Effekte gibt es nicht.
pub const MOST_TRAIL_BYTES: usize = 120_000;
pub const BRUSH_FOG: u8 = 1;
pub const BRUSH_DUST: u8 = 2;
pub const BRUSH_GLITTER: u8 = 3;
pub const BRUSH_FIRE: u8 = 4;
pub const BRUSH_SNOW: u8 = 5;
pub const BRUSH_RAIN: u8 = 6;
pub const BRUSH_FIREFLIES: u8 = 7;
/// Steht dort, wo es ohne eigene Wahl hingehört.
pub const AUTO: u32 = u32::MAX;
pub const SPOT_DATE: usize = 0;
pub const SPOT_RING: usize = 1;
pub const SPOT_LOGIN_CLOCK: usize = 2;
pub const SPOT_LOGIN_RING: usize = 3;
/// Ab hier gehört alles zum Anmelden und ist immer zu sehen: Es gibt nichts, womit es sich abschalten ließe. Passen die Stellen nicht
/// auf den Bildschirm oder liegt eins auf dem anderen, gelten die üblichen.
/// Hier ist es die Mitte des Bilds, der Name steht rechts daneben.
pub const SPOT_PERSON: usize = 4;
pub const SPOT_INPUT: usize = 5;
pub const SPOT_LIST: usize = 6;
pub const SPOT_POWER: usize = 7;
pub const SPOTS: usize = 8;
/// Die Programme laufen weiter.
pub const END_LOCK: u32 = 0;
pub const END_SIGN_OUT: u32 = 1;
pub const END_OFF: u32 = 2;
pub const END_RESTART: u32 = 3;
/// Beendet alles von einem Benutzer, der angemeldet geblieben ist, aber nicht am PC sitzt. Seine Nummer steht ab Bit 8. Das darf nur
/// ein Administrator, und der Aufruf wartet darauf.
pub const END_OTHER: u32 = 4;
/// Ring um die Uhr
pub const LOCK_RING: u32 = 1;
pub const LOCK_SECONDS: u32 = 2;
pub const LOCK_DATE: u32 = 4;
/// Ring und Uhr auch beim Anmelden
pub const LOCK_LOGIN_RING: u32 = 8;
pub const LOCK_LOGIN_CLOCK: u32 = 16;
/// Ein Verlauf aus zwei Farben statt des Hintergrundbilds
pub const LOCK_SKY: u32 = 32;
/// Keine Uhr auf dem Sperrbild
pub const LOCK_NO_CLOCK: u32 = 64;
/// An der Spitze des Rings steht, wie viele Ziffern schon getippt sind.
pub const LOCK_COUNT: u32 = 128;

impl LockLook {
    /// So sieht es aus, bis jemand etwas ändert.
    pub const FIRST: LockLook = LockLook { flags: LOCK_RING | LOCK_DATE | LOCK_LOGIN_RING | LOCK_LOGIN_CLOCK | LOCK_SKY, size: 2, bold: 1, place: [500, 500],
        sky: [0xeef0f4, 0xccd1db], reserved: 0, spots: [[AUTO; 2]; SPOTS], shows: [[Show { kind: 0, amount: 0, wind: 0, speed: 0 }; MOST_SHOWS]; 3],
        pace: [50; 3], trails: 0, cells: 0 };
    pub fn is_fine(&self) -> bool {
        self.reserved == 0 && self.trails as usize <= MOST_TRAIL_BYTES && (self.trails == 0 || self.cells != 0) && self.flags < 256 && self.size < 3 && self.bold < 2 && self.place.iter().all(|&at| at <= 1000) && self.sky.iter().all(|&color| color <= 0xff_ffff)
            && self.spots.iter().all(|&[x, y]| x <= 1000 && y <= 1000 || [x, y] == [AUTO; 2]) && self.pace.iter().all(|&pace| pace <= 100)
            && self.shows.iter().flatten().all(Show::is_fine)
    }
}
impl Show {
    pub fn is_fine(&self) -> bool {
        self.kind <= SHOW_SPARKS && [self.amount, self.wind, self.speed].iter().all(|&value| value <= 100)
    }
}
