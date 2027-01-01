// SPDX-License-Identifier: GPL-2.0-or-later
//! Was Kernel und `user32` über Fenster vereinbaren. Die Aufrufe dazu sind auch bei Windows
//! nicht dokumentiert, deshalb dürfen sie hier anders aussehen.
//!
//! Eine Nachricht besteht aus sechs Werten: Fenster, Nummer (obere Hälfte bei Tasten: das
//! geschriebene Zeichen), zwei Parameter, Zeit in ms, Mausstelle auf dem Bildschirm.

/// Der erste Parameter ist 0, wenn der Benutzer das Fenster schließt. Geht der PC aus, zählt er die Versuche.
pub const WM_CLOSE: u32 = 0x10;
/// Jemand hat die Uhr gestellt oder die Zeitzone gewechselt.
pub const WM_TIMECHANGE: u32 = 0x1e;
/// Es wird jetzt mit einem anderen Layout getippt. Der zweite Parameter ist dasselbe wie bei `GetKeyboardLayout`.
pub const WM_INPUTLANGCHANGE: u32 = 0x51;
pub const WM_KEYDOWN: u32 = 0x100;
pub const WM_HOTKEY: u32 = 0x312;
pub const WM_KEYUP: u32 = 0x101;
pub const WM_SYSKEYDOWN: u32 = 0x104;
pub const WM_SYSKEYUP: u32 = 0x105;
pub const WM_MOUSEMOVE: u32 = 0x200;
pub const WM_LBUTTONDOWN: u32 = 0x201;
pub const WM_LBUTTONUP: u32 = 0x202;
pub const WM_RBUTTONDOWN: u32 = 0x204;
pub const WM_RBUTTONUP: u32 = 0x205;
pub const WM_MBUTTONDOWN: u32 = 0x207;
pub const WM_MBUTTONUP: u32 = 0x208;
pub const WM_MOUSEWHEEL: u32 = 0x20a;
/// Nur zwischen Kernel und `user32`: neue Größe des Inhalts, neue Stelle, aktiv geworden
/// (1) oder nicht mehr (0), Maus hat das Fenster verlassen.
pub const EVENT_SIZE: u32 = 0x8000_0001;
pub const EVENT_MOVE: u32 = 0x8000_0002;
pub const EVENT_ACTIVE: u32 = 0x8000_0003;
pub const EVENT_LEAVE: u32 = 0x8000_0004;
/// Das Fenster hält die Maus nicht mehr fest, ohne dass das Programm es wollte.
pub const EVENT_RELEASE: u32 = 0x8000_0005;
/// Alles erscheint in einer anderen Größe, der erste Parameter sind die Prozent. Der Inhalt muss neu gezeichnet werden.
pub const EVENT_SCALE: u32 = 0x8000_0007;
/// Symbole und Auswahl haben eine andere Farbe.
pub const EVENT_TINT: u32 = 0x8000_0008;
/// Ohne Fenster: `NyuTakeData` hat etwas.
pub const EVENT_LETTER: u32 = 0x8000_0006;
/// Steht in `info` von `NyuTakeData` beim Fenster dabei, wenn es Dateien sind. Dann ist `first` die Stelle auf dem
/// Bildschirm und `second` das Erlaubte.
pub const LETTER_FILES: u64 = 1 << 32;
/// Ebenso, wenn es von `NyuAskWindow` kommt. Dann ist `first` das `what`.
pub const LETTER_ASKS: u64 = 1 << 33;
/// Das Elternfenster dieses eingehängten Fensters gibt es nicht mehr, also geht auch es.
pub const EVENT_ORPHAN: u32 = 0x8000_0009;
/// Die Tasten bekommt jetzt ein anderer Prozess im selben äußeren Fenster.
pub const EVENT_UNFOCUS: u32 = 0x8000_000a;
/// Der Benutzer ändert gerade die Größe. Das Programm antwortet mit `MARK_LEAST`.
pub const EVENT_LEAST: u32 = 0x8000_000b;
/// Für `NyuEmbedWindow`: Es liegt wieder für sich, oder sein Elternfenster ist verschwunden.
pub const EMBED_FREE: u64 = 0;
pub const EMBED_GONE: u64 = 1;
/// Ergebnis von `NyuQueryDrop`: über einem eigenen Fenster, über einem, das Dateien nimmt, sonst irgendwo
pub const DROP_OWN: u32 = 0;
pub const DROP_TAKES: u32 = 1;
pub const DROP_REFUSES: u32 = 2;
/// Art des Wartens für `NtWaitForMultipleObjects`: auf eines der Objekte (auch gar keines) oder
/// bis eine Nachricht für den Thread da ist. Dann ist das Ergebnis die Anzahl der Objekte.
pub const WAIT_ANY_OR_MESSAGE: u32 = 0x4e00;

/// Titelleiste und Rand
pub const CAPTION: u32 = 1;
pub const CLOSABLE: u32 = 2;
pub const MINIMIZABLE: u32 = 4;
pub const RESIZABLE: u32 = 8;
pub const VISIBLE: u32 = 0x10;
pub const MINIMIZED: u32 = 0x20;
pub const MAXIMIZED: u32 = 0x40;
/// Nimmt nichts an, weil ein Dialog davor offen ist.
pub const DISABLED: u32 = 0x80;
/// Knopf zum Vergrößern auf den ganzen Bildschirm
pub const MAXIMIZABLE: u32 = 0x100;
/// Menü oder aufgeklappte Liste: bekommt nie die Tastatur, das tut sein Besitzer.
pub const POPUP: u32 = 0x200;
/// Titelleiste und Rand zeichnet das Programm selbst, der Inhalt geht bis an die Kante. Nur mit `CAPTION`.
pub const BARE: u32 = 0x400;
pub const ALL_STYLES: u32 = 0x7ff;
/// Nur im Kernel, für die Konsole: Statt einer Titelleiste hat es Tabs.
pub const TABS: u32 = 0x800;
/// Nur im Kernel: Das Programm hat Titelleiste und Rand ganz abgelegt, etwa für das volle Bild. Nur mit `BARE`.
pub const PLAIN: u32 = 0x1000;
pub const TAB_BAR: i32 = 42;

/// `NyuSetWindowOpacity`: keine Farbe ist ganz durchsichtig.
pub const NO_KEY: u32 = u32::MAX;
/// Statt einer Farbe: Jeder Punkt bringt oben seine Deckkraft mit, die Farben sind schon damit malgenommen.
pub const PER_PIXEL: u32 = u32::MAX - 1;
/// Blassere Fenster sieht man kaum. Die Maus geht durch sie hindurch.
pub const FAINT_ALPHA: u8 = 32;

/// `NyuMarkWindow`: wie das Fenster auf Aufnahmen des Bildschirms erscheint, wie bei `SetWindowDisplayAffinity`
pub const MARK_CAPTURE: u32 = 0;
pub const CAPTURE_SHOWN: u32 = 0;
pub const CAPTURE_BLACK: u32 = 1;
pub const CAPTURE_GONE: u32 = 0x11;
/// `NyuMarkWindow`: 1 = bleibt vor allen anderen
pub const MARK_FRONT: u32 = 1;
/// `NyuMarkWindow`: 1 = der Zeiger steht auf dem Knopf für Vergrößern, den das Fenster selbst zeichnet
pub const MARK_ZOOM: u32 = 2;
/// `NyuMarkWindow`: Kleiner darf der Benutzer das Fenster nicht machen. Unten steht die Breite, ab Bit 16 die Höhe.
pub const MARK_LEAST: u32 = 3;
/// Als Wert: nur fragen
pub const MARK_ASK: u32 = u32::MAX;

/// `NyuCapture`: Nimmt alle Bildschirme auf. `result` beginnt mit ihrer Zahl.
pub const CAPTURE_TAKE: u32 = 0;
/// Dasselbe, aber gern das Bild von dem Moment, in dem jemand das Kürzel gedrückt hat
pub const CAPTURE_PRESSED: u32 = 1;
/// Liest den Bildschirm `screen`, gezählt wie bei `NyuQueryScreens`. `result` wird Ecke und Größe in echten Punkten. Mit `count` 0 nur das.
pub const CAPTURE_READ: u32 = 2;
/// Nur das Stück mit dem Zeiger
pub const CAPTURE_POINTER: u32 = 3;
pub const CAPTURE_FORGET: u32 = 4;

/// `NyuBackdrop`: Das versteckte Fenster ohne Rahmen liegt ab jetzt hinter allen anderen und reicht über alle Bildschirme. Das darf nur, wen
/// der Kernel selbst dafür gestartet hat. Sein Inhalt ist wie bei `PER_PIXEL`.
pub const BACKDROP_BE: u32 = 0;
/// Ist der Hintergrund in `area` eher hell? 1 oder 0
pub const BACKDROP_LIGHT: u32 = 1;
/// Zeigt das Menü des Schreibtischs am Zeiger.
pub const BACKDROP_MENU: u32 = 2;

/// Als Lage oder Größe: Das System entscheidet.
pub const AUTOMATIC: i32 = i32::MIN;

pub const SET_PLACE: u32 = 1;
pub const SET_SIZE: u32 = 2;
pub const SET_SHOWN: u32 = 4;
pub const SET_HIDDEN: u32 = 8;
pub const SET_ACTIVE: u32 = 0x10;
pub const SET_MINIMIZED: u32 = 0x20;
pub const SET_MAXIMIZED: u32 = 0x40;
pub const SET_RESTORED: u32 = 0x80;
pub const SET_ENABLED: u32 = 0x100;
pub const SET_DISABLED: u32 = 0x200;
/// Rahmen vom Programm oder wieder von uns
pub const SET_BARE: u32 = 0x400;
pub const SET_FRAMED: u32 = 0x800;
/// Macht in der Leiste auf sich aufmerksam, bis es nach vorn kommt, oder lässt es wieder.
pub const SET_ALERT: u32 = 0x1000;
pub const SET_QUIET: u32 = 0x2000;
/// Mit `SET_BARE`: auch keine runden Ecken und kein Rand zum Ziehen, denn das Fenster hat gerade gar keinen Rahmen.
pub const SET_PLAIN: u32 = 0x4000;
/// Mit `SET_ACTIVE`: auch ein verstecktes Fenster. Programme im Infobereich holen so ihr unsichtbares nach vorn, damit ihr Menü die Tasten bekommt.
pub const SET_UNSEEN: u32 = 0x8000;

pub const TITLE_BAR: i32 = 34;
/// Seite der Symbole in der Taskleiste, in echten Punkten entsprechend mehr
pub const ICON_SIDE: i32 = 24;
pub const ICON_MOST: u32 = 96;
/// So viele Werte liefert `NtUserGetDesktopInfo`: Breite, Höhe, Höhe ohne Taskleiste, Zeiger, aktives Fenster, Maustasten,
/// Skalierung in Prozent, gedrückte Tasten (8), dann Breite und Höhe in echten Punkten, empfohlene Skalierung, Farbe wie bei `NyuSetTint`,
/// linker, oberer und rechter Rand des Platzes neben der Taskleiste und ihre Einstellung wie bei `OPTION_BAR`, dann die Konsole wie bei
/// `OPTION_CONSOLE` dann das Layout der Tastatur wie `keyboard::Layout::id`, die Stufe zwischen hell und dunkel und die Einstellung dazu wie bei `OPTION_SHADE`.
/// Bis auf die beiden echten zählt alles in den Punkten der Programme.
pub const INFO_WORDS: usize = 28;
/// So viele Bildschirme liefert `NyuQueryScreens`.
pub const MOST_SCREENS: usize = 4;
/// Je Bildschirm: Fläche, Platz ohne Leiste, Breite und Höhe in echten Punkten, Darstellungsgröße in Prozent, Ausgang der Karte. Gibt es ihn nicht,
/// ist alles 0.
pub const SCREEN_WORDS: usize = 12;
/// Für `NyuSetMode`: bis der Benutzer etwas anderes wählt, nur solange das Programm läuft, nur nachsehen, bis zum Abmelden
pub const MODE_KEEP: u32 = 0;
pub const MODE_BRIEF: u32 = 1;
pub const MODE_TEST: u32 = 2;
pub const MODE_SESSION: u32 = 3;
/// Als Breite und Höhe bei `MODE_KEEP`: immer so groß, wie der Bildschirm es gerade am liebsten hat, in der VM also wie ihr Fenster
pub const MODE_FOLLOW: u32 = 1;
/// Statt der Größe: Breite sagt, an welcher Seite welches Bildschirms und wie weit verschoben (`grafik::arrange::Wish`, 0 bis 3 = Seite des
/// Hauptbildschirms), Höhe ist der Ausgang, der dort liegen soll. Gilt wie `MODE_KEEP`.
pub const MODE_PLACE: u32 = 4;
/// Statt der Größe: Breite sagt in Prozent, wie groß auf diesem Bildschirm alles erscheint (100 bis 300, auch zwischen den Stufen, 0 = wie auf dem
/// Hauptbildschirm und bei ihm wie empfohlen), Höhe ist sein Ausgang. Passt das nicht darauf, gilt das Größte, was passt. Bis zum Abmelden.
pub const MODE_SCALE: u32 = 5;
pub const SIDE_RIGHT: u32 = 0;
pub const SIDE_LEFT: u32 = 1;
pub const SIDE_ABOVE: u32 = 2;
pub const SIDE_BELOW: u32 = 3;
/// So weit oben steht in `kind` der Ausgang. Der erste ist der Hauptbildschirm, für die anderen gibt es kein `MODE_SESSION` und `MODE_FOLLOW`.
pub const MODE_OUTPUT: u32 = 8;
/// So viele Werte liefert `NyuQueryMode`.
pub const MODE_WORDS: usize = 8 + 5 * (MOST_SCREENS - 1);
/// Der letzte Wert: in welcher Sekunde seit dem Start zuletzt jemand Maus oder Tasten benutzt hat. Genauer sagt es der Kernel nicht, sonst ließe sich
/// am Abstand der Tasten erraten, was jemand tippt.
pub const MODE_TOUCHED: usize = MODE_WORDS - 1;
/// Darin beginnt hier ein weiterer Ausgang: was sein Bildschirm am liebsten hat (0 = keiner da), was der Benutzer gewählt hat, und seine Lage wie bei `MODE_PLACE`
pub const fn mode_other(output: usize) -> usize {
    7 + 5 * (output - 1)
}
/// Übliche Auflösungen
pub const MODES: [[u32; 2]; 22] = [[800, 600], [1024, 768], [1152, 864], [1280, 720], [1280, 768], [1280, 800], [1280, 960], [1280, 1024], [1360, 768], [1366, 768],
    [1440, 900], [1600, 900], [1600, 1200], [1680, 1050], [1920, 1080], [1920, 1200], [1920, 1440], [2560, 1080], [2560, 1440], [2560, 1600], [3440, 1440], [3840, 2160]];
/// Steht vor der Farbe, sonst wäre Schwarz dasselbe wie aus.
pub const TINTED: u32 = 0x100_0000;
/// Rahmen links, oben, rechts, unten
pub const fn borders(style: u32) -> [i32; 4] {
    let bar = if style & TABS != 0 { TAB_BAR } else { TITLE_BAR };
    match (style & (CAPTION | BARE) == CAPTION, style & MAXIMIZED != 0) {
        (false, _) => [0; 4],
        (true, false) => [1, bar, 1, 1],
        (true, true) => [0, bar, 0, 0],
    }
}

/// Mauszeiger
pub const CURSOR_ARROW: u32 = 0;
pub const CURSOR_TEXT: u32 = 1;
pub const CURSOR_HAND: u32 = 2;
pub const CURSOR_WAIT: u32 = 3;
pub const CURSOR_CROSS: u32 = 4;
pub const CURSOR_LEFT_RIGHT: u32 = 5;
pub const CURSOR_UP_DOWN: u32 = 6;
/// Von links oben nach rechts unten
pub const CURSOR_DIAGONAL: u32 = 7;
pub const CURSOR_OTHER_DIAGONAL: u32 = 8;
pub const CURSOR_MOVE: u32 = 9;
pub const CURSOR_NO: u32 = 10;
pub const CURSOR_HELP: u32 = 11;
/// Pfeil mit Ring: Es arbeitet noch etwas, bedienen geht trotzdem.
pub const CURSOR_BUSY: u32 = 12;
pub const CURSOR_UP: u32 = 13;
pub const CURSOR_NONE: u32 = 14;

/// Merkmale für `NyuOpenPlace`: anlegen, wenn es das noch nicht gibt, vererbbar, ein Desktop statt einer Station, und der, der gerade
/// Eingaben bekommt
pub const PLACE_CREATE: u32 = 1;
pub const PLACE_INHERIT: u32 = 2;
pub const PLACE_DESKTOP: u32 = 4;
pub const PLACE_INPUT: u32 = 8;
/// Rechte an Stationen und Desktops
pub const STATION_ENUM_DESKTOPS: u32 = 1;
pub const STATION_CREATE_DESKTOP: u32 = 8;
pub const DESKTOP_CREATE_WINDOW: u32 = 2;
