// SPDX-License-Identifier: GPL-2.0-or-later
//! Ton: Jeder Strom liefert Paare (links, rechts) zu je 16 Bit, der Kernel mischt sie und gibt sie der Karte.
//! Umrechnen muss jedes Programm selbst, mit den Bibliotheken von NyuOS geschieht das von allein.

/// Paare in der Sekunde
pub const SOUND_RATE: u32 = 48_000;
/// So lang ist ein Schritt des Mischers in Paaren, 10 ms. Nach jedem setzt er das Ereignis des Stroms.
pub const SOUND_STEP: u32 = 480;
/// So viele Paare nimmt ein Strom höchstens auf, 2 Sekunden.
pub const MOST_SOUND: u32 = 2 * SOUND_RATE;
/// So viele Ströme hat ein Programm höchstens.
pub const MOST_STREAMS: usize = 64;
/// Zu `room` bei `NyuOpenSound` dazu: Der Strom kommt vom Mikrofon, `NyuReadSound` holt ihn ab. Ist er voll, fällt das Älteste weg.
pub const SOUND_HEAR: u32 = 0x8000_0000;
/// Unverändert laut
pub const SOUND_FULL: u32 = 0x1_0000;

/// Für `NyuControlSound`: 1 spielt, 0 hält an.
pub const SOUND_RUN: u32 = 1;
/// Wirft weg, was noch wartet, und zählt wieder ab 0. Nur angehalten.
pub const SOUND_FORGET: u32 = 2;
/// Wie laut, links unten und rechts oben im Wert, je 0 bis `SOUND_FULL`. Ohne Strom gilt es für alles, dort zählt nur der untere Teil.
pub const SOUND_LOUD: u32 = 3;
/// Handle eines Ereignisses oder 0
pub const SOUND_EVENT: u32 = 4;
/// Nur ohne Strom: 1 schaltet alles stumm.
pub const SOUND_MUTE: u32 = 5;
/// Nur ohne Strom: was die Kanäle am Klang ändern, siehe `HELP_…`. Es gilt für das eigene Konto.
pub const SOUND_HELP: u32 = 6;
/// Nur ohne Strom: spielt einen Klang des Systems, die Nummer steht in `sounds::EVENTS`. Mit `PLAY_ANYWAY` auch, wenn er ausgeschaltet ist.
pub const SOUND_PLAY: u32 = 7;
pub const PLAY_ANYWAY: u64 = 0x1_0000;
/// Only for a stream from the microphone: With 1 it gets the sound as it was recorded, before equalizer and gate. Only the settings may do that.
pub const SOUND_RAW: u32 = 8;

/// Gespräch: alle gleich laut, scharfe S-Laute dämpfen
pub const HELP_EVEN: u32 = 1;
pub const HELP_SOFT: u32 = 2;
/// Spiel: Schritte anheben, laute Knalle abfangen
pub const HELP_STEPS: u32 = 4;
pub const HELP_BANGS: u32 = 8;
/// Kanäle sind eingeschaltet. Ohne sie ändert sich am Klang nichts.
pub const HELP_CHANNELS: u32 = 0x10;
pub const HELP_ALL: u32 = 0x1f;
/// So fängt jedes Konto an.
pub const HELP_FIRST: u32 = HELP_EVEN | HELP_SOFT | HELP_STEPS | HELP_BANGS;

/// Antwort von `NyuQuerySound`
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct SoundState {
    /// Paare, die der Strom bekommen hat, und wie viele davon schon zu hören waren. Beim Aufnehmen: wie viele abgeholt oder verloren sind
    pub written: u64,
    pub heard: u64,
    /// Paare, die noch warten, und wie viele Platz haben
    pub waiting: u32,
    pub room: u32,
    /// Läuft er? Ohne Strom: Gibt es eine Karte?
    pub on: u32,
    /// Nur ohne Strom
    pub loud: u32,
    pub mute: u32,
    /// Lautester Wert des letzten Schritts, links und rechts, 0 bis 32768
    pub peak: [u32; 2],
    /// Nur ohne Strom: `HELP_…` des eigenen Kontos
    pub help: u32,
    /// Nur ohne Strom: Gibt es ein Mikrofon?
    pub hears: u32,
    pub reserved: u32,
}
