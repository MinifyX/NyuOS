// SPDX-License-Identifier: GPL-2.0-or-later
//! Farben und Maße der Oberfläche. Aufbau und Verhältnisse stammen aus dem Design der
//! UwUSuite, die Farben sind wie dort beim Akzent Graphit neutral.
use crate::Color;

/// Hintergrund von Programmen
pub const CANVAS: Color = 0xf5f5f7;
/// Rund um die Inhaltsfläche und unter der Seitenleiste
pub const FRAME: Color = 0xe9ecf2;
/// Hinter Tabs, etwas dunkler als der Rahmen, dazu der Strich zwischen ihnen und der Tab unter dem Mauszeiger
pub const TAB_BACK: Color = 0xdce0e9;
pub const TAB_LINE: Color = 0xcfced6;
pub const TAB_HOVER: Color = 0xf8f8fa;
/// Titelleisten, Listen, Karten
pub const SURFACE: Color = 0xffffff;
/// Unter dem Mauszeiger
pub const ELEVATED: Color = 0xefeff2;
pub const INK: Color = 0x1b1a1f;
/// Text zweiter Ordnung
pub const MUTED: Color = 0x6b6a72;
pub const FAINT: Color = 0xa2a1a9;
/// Trennlinien
pub const HAIRLINE: Color = 0xe8e8ec;
/// Rand von Fenstern, Knöpfen, Menüs
pub const BORDER: Color = 0xd9d9df;
/// Rand von allem, was Eingaben annimmt
pub const CONTROL: Color = 0x86858e;
/// Wichtigste Aktion und Auswahl
pub const ACCENT: Color = 0x5f5d66;
/// Eine Stufe neben `SURFACE`, das sieht niemand. So weiß `washed`, dass es Schrift ist, die im Dunkeln dunkel wird.
pub const ON_ACCENT: Color = 0xfffffe;
/// Auf kräftigen Farben bleibt Weiß immer weiß.
pub const WHITE: Color = 0xfffffd;
/// Eingeschalteter Schalter
pub const ON: Color = 0x1f9d76;
pub const DANGER: Color = 0xd92d44;
/// Hinweis: Schrift und Fläche
pub const CAUTION: Color = 0x8e5510;
pub const CAUTION_BACK: Color = 0xfdf0d6;
/// Gewählte Zeile
pub const SELECTED: Color = 0xe2e1e7;
/// Schreibtisch, oben und unten
pub const DESKTOP_COLORS: (Color, Color) = (0xeef0f4, 0xccd1db);
/// Konsole
pub const TERMINAL: Color = 0x16151a;
pub const TERMINAL_INK: Color = 0xececf0;
/// Farben der Konsole: Name, dann die 16 der Programme (Schwarz, Rot, Grün, Gelb, Blau, Lila, Türkis, Weiß, danach heller), Hintergrund und Text.
/// Wo der Hintergrund hell ist, sind Weiß und die helleren dunkel, sonst wäre Text darin nicht zu lesen.
pub const SCHEMES: [(&str, [Color; 18]); 4] = [
    ("NyuOS", [0x26252c, 0xff4d8d, 0x3ddc84, 0xffd93b, 0x38b6ff, 0xb98cff, 0x4fe0d8, 0xc9c8d1,
        0x7d7b88, 0xff7fac, 0x74eba8, 0xffe677, 0x74ccff, 0xd0b0ff, 0x8aeee8, 0xffffff, TERMINAL, TERMINAL_INK]),
    ("Hell", [0x1b1a1f, 0xc2185b, 0x1a7f45, 0x9a6a00, 0x1565c0, 0x7b1fa2, 0x00757d, 0x73717d,
        0x5f5d68, 0xa3124b, 0x146436, 0x7a5400, 0x0f4d94, 0x611880, 0x005a61, 0x3c3a44, 0xffffff, 0x1b1a1f]),
    // Dieselben Werte wie in der Konsole von Windows
    ("Klassisch", [0x0c0c0c, 0xc50f1f, 0x13a10e, 0xc19c00, 0x0037da, 0x881798, 0x3a96dd, 0xcccccc,
        0x767676, 0xe74856, 0x16c60c, 0xf9f1a5, 0x3b78ff, 0xb4009e, 0x61d6d6, 0xf2f2f2, 0x0c0c0c, 0xcccccc]),
    ("Kontrast", [0x000000, 0xff6b6b, 0x00ff00, 0xffff00, 0x5cc8ff, 0xff8cff, 0x00ffff, 0xffffff,
        0xc0c0c0, 0xff9c9c, 0x7dff7d, 0xffff8a, 0x9addff, 0xffb8ff, 0x8affff, 0xffffff, 0x000000, 0xffffff]),
];

/// Breite von Verkleinern, Vergrößern, Schließen
pub const TITLE_BUTTON: i32 = 31;
/// Farben ihrer Zeichen. Im Fenster dahinter sind alle grau.
pub const MINIMIZE_COLOR: Color = 0xe59a00;
pub const MAXIMIZE_COLOR: Color = 0x1fae58;
pub const CLOSE_COLOR: Color = 0xee3f46;
pub const RESTING_COLOR: Color = 0x8b8a93;
pub const WINDOW_RADIUS: i32 = 12;
pub const CONTROL_RADIUS: i32 = 8;
/// Die Taskleiste schwebt: Höhe, Abstand nach unten und zu den Seiten, Rundung
pub const BAR: i32 = 50;
/// So breit ist sie, wenn sie links oder rechts steht.
pub const BAR_WIDE: i32 = 64;
pub const BAR_BELOW: i32 = 10;
pub const BAR_BESIDE: i32 = 12;
pub const BAR_RADIUS: i32 = 16;
/// So viel bleibt unten für sie frei.
pub const TASKBAR: i32 = BAR + BAR_BELOW + 8;
pub const TEXT_SIZE: i32 = 14;
/// Statuszeilen
pub const SMALL_SIZE: i32 = 13;
