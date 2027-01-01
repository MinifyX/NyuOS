// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Einstellungen des Schreibtischs für `NyuSetOption`. Sie gelten bis zum Abmelden, merken muss sie sich das Programm.

/// Verlauf der Zwischenablage: 0 aus, 1 an
pub const OPTION_HISTORY: u32 = 1;
/// Nach so vielen Sekunden vergisst er etwas, höchstens nach einem Tag. 0 = erst beim Abmelden
pub const OPTION_HISTORY_LASTS: u32 = 2;
/// Leert die Zwischenablage samt Verlauf. Der Wert ist 0.
pub const OPTION_HISTORY_CLEAR: u32 = 3;
/// Taskleiste und Uhr. Der Wert besteht aus den Teilen darunter, 0 ist der Anfang. Er steht auch in `NtUserGetDesktopInfo`.
pub const OPTION_BAR: u32 = 4;

/// An welchem Rand sie liegt
pub const BAR_SIDE: u32 = 3;
pub const BAR_BOTTOM: u32 = 0;
pub const BAR_TOP: u32 = 1;
pub const BAR_LEFT: u32 = 2;
pub const BAR_RIGHT: u32 = 3;
/// Start am Anfang und Programme mittig, beides mittig, beides am Anfang. Alle Bits zusammen gibt es nicht.
pub const BAR_ORDER: u32 = 0xc;
pub const BAR_APART: u32 = 0;
pub const BAR_MIDDLE: u32 = 4;
pub const BAR_FIRST: u32 = 8;
pub const BAR_SECONDS: u32 = 0x10;
pub const BAR_NO_DATE: u32 = 0x20;
/// Blendet sich aus, bis der Zeiger den Rand berührt.
pub const BAR_HIDES: u32 = 0x40;
/// Zwölf Stunden mit AM und PM, das gilt für jede Uhrzeit im System.
pub const BAR_TWELVE: u32 = 0x80;
/// Der Kalender hinter der Uhr: ohne Kalenderwochen, ohne die Tage der Nachbarmonate
pub const BAR_NO_WEEKS: u32 = 0x100;
pub const BAR_NO_BESIDE: u32 = 0x200;
/// Womit die Woche beginnt: 0 = nach Region, sonst 1 (Montag) bis 7 (Sonntag). Das gilt überall im System.
pub const BAR_WEEK: u32 = 0x1c00;
pub const BAR_WEEK_ONE: u32 = 0x400;
/// Statt der Leiste ein Dock, und Glas statt Milchglas
pub const BAR_DOCK: u32 = 0x2000;
pub const BAR_GLASS: u32 = 0x4000;
/// Oder gar nicht durchsichtig. Glas und dicht zugleich gibt es nicht.
pub const BAR_SOLID: u32 = 0x4_0000;
pub const BAR_PANE: u32 = BAR_GLASS | BAR_SOLID;
/// Weniger Bewegung: Menüs, Fenster, Leiste und Sperrbild sind sofort da. Nur Ladezeichen drehen sich weiter.
pub const BAR_CALM: u32 = 0x8_0000;
/// Wie Startmenü und Kalender aufgehen: 0 nacheinander, 1 aufklappen, 2 hochgleiten, 3 als Kreis, 4 ohne Bewegung. Mehr gibt es nicht.
pub const BAR_MOTION: u32 = 0x38000;
pub const BAR_MOTION_ONE: u32 = 0x8000;
pub const BAR_MOTION_NONE: u32 = 4 * BAR_MOTION_ONE;
/// Höhe von Leiste und Dock, siehe `bar_height` und `bar_height_bits`. 0 ist die gewöhnliche.
pub const BAR_HEIGHT: u32 = 0x1f0_0000;
const BAR_HEIGHT_ONE: u32 = 0x10_0000;
pub const BAR_LOW: i32 = 40;
pub const BAR_USUAL: i32 = 50;
pub const BAR_HIGH: i32 = 68;
/// Was sich meldet, kommt als Karte nach unten rechts statt in die Pille oben in der Mitte.
pub const BAR_NO_PILL: u32 = 0x200_0000;
/// Wie das Sperrbild zum Schreibtisch wird: 0 durch den Ring, 1 zum Startknopf, 2 überblenden, 3 hochgleiten, 4 nacheinander, 5 sofort.
/// Mehr gibt es nicht. Beim Sperren läuft dasselbe zurück.
pub const BAR_UNLOCK: u32 = 0x1c00_0000;
pub const BAR_UNLOCK_ONE: u32 = 0x400_0000;
pub const BAR_UNLOCK_NONE: u32 = 5 * BAR_UNLOCK_ONE;
/// Wie schnell: 0 normal, 1 gemütlich, 2 flott. Beide Bits zusammen gibt es nicht.
pub const BAR_PACE: u32 = 0x6000_0000;
pub const BAR_PACE_SLOW: u32 = 0x2000_0000;
pub const BAR_PACE_FAST: u32 = 0x4000_0000;
pub const BAR_ALL: u32 = 0x1fff | BAR_DOCK | BAR_PANE | BAR_MOTION | BAR_CALM | BAR_HEIGHT | BAR_NO_PILL | BAR_UNLOCK | BAR_PACE;

/// Höhe in Punkten. `None`, wenn es sie nicht gibt
pub const fn bar_height(bar: u32) -> Option<i32> {
    match ((bar & BAR_HEIGHT) / BAR_HEIGHT_ONE) as i32 {
        0 => Some(BAR_USUAL),
        step if step + BAR_LOW - 1 <= BAR_HIGH && step + BAR_LOW - 1 != BAR_USUAL => Some(step + BAR_LOW - 1),
        _ => None,
    }
}
/// Die Bits dazu. Was zu klein oder zu groß ist, landet am Rand.
pub const fn bar_height_bits(height: i32) -> u32 {
    match height {
        BAR_USUAL => 0,
        ..=BAR_LOW => BAR_HEIGHT_ONE,
        BAR_HIGH.. => (BAR_HIGH - BAR_LOW + 1) as u32 * BAR_HEIGHT_ONE,
        _ => (height - BAR_LOW + 1) as u32 * BAR_HEIGHT_ONE,
    }
}
/// Steht das Datum neben der Uhrzeit? In einer niedrigen liegenden Leiste passt es nicht darunter.
pub const fn bar_is_flat(bar: u32) -> bool {
    matches!(bar_height(bar), Some(..44)) && bar & BAR_SIDE < BAR_LEFT
}
/// Seite der Symbole bei dieser Höhe: 20, 24 und 36 bei klein, gewöhnlich und groß, dazwischen gleichmäßig
pub const fn bar_icon(height: i32) -> i32 {
    if height < BAR_USUAL { 24 - (BAR_USUAL - height) * 4 / (BAR_USUAL - BAR_LOW) } else { 24 + (height - BAR_USUAL) * 12 / (BAR_HIGH - BAR_USUAL) }
}

/// Das Dock. Der Wert besteht aus den Teilen darunter, am Anfang ist er `DOCK_FIRST`.
pub const OPTION_DOCK: u32 = 5;
/// Seite eines Symbols: 30 Punkte und je Stufe 2 mehr, bis 17
pub const DOCK_SIZE: u32 = 0x1f;
pub const DOCK_SIZES: u32 = 17;
/// Unter der Maus wächst es auf das 1,1-Fache und je Stufe ein Zehntel mehr, bis 8. Ohne `DOCK_ZOOMS` gar nicht
pub const DOCK_ZOOM: u32 = 0x1e0;
pub const DOCK_ZOOM_ONE: u32 = 0x20;
pub const DOCK_ZOOM_MOST: u32 = 8;
pub const DOCK_ZOOMS: u32 = 0x200;
/// Symbole hüpfen, wenn ihr Programm startet.
pub const DOCK_HOPS: u32 = 0x400;
/// Verkleinerte Fenster liegen im Symbol ihres Programms, sonst neben dem Papierkorb.
pub const DOCK_INTO: u32 = 0x800;
/// Zuletzt benutzte Programme und der Papierkorb am Ende
pub const DOCK_RECENT: u32 = 0x1000;
pub const DOCK_BIN: u32 = 0x2000;
pub const DOCK_ALL: u32 = 0x3fff;
pub const DOCK_FIRST: u32 = 7 | 5 * DOCK_ZOOM_ONE | DOCK_ZOOMS | DOCK_HOPS | DOCK_INTO | DOCK_BIN;

/// Zeiten für Bildschirm und Sperren, siehe `energy::ENERGY_…`. Der Wert ist am Anfang `ENERGY_FIRST`.
pub const OPTION_ENERGY: u32 = 6;
/// Die Ein/Aus-Taste, siehe `energy::BUTTON_…`. `NOT_SUPPORTED`, wenn dieser PC sie nicht meldet
pub const OPTION_BUTTON: u32 = 7;

/// Die Konsole. Der Wert besteht aus den Teilen darunter, am Anfang ist er `CONSOLE_FIRST`. Er steht auch in `NtUserGetDesktopInfo`.
pub const OPTION_CONSOLE: u32 = 8;
/// Welche Farben: eine Nummer aus `grafik::theme::SCHEMES` oder die eigenen
pub const CONSOLE_COLORS: u32 = 7;
pub const CONSOLE_OWN: u32 = 4;
/// Eingabemarke: Strich davor, ganzes Feld, Strich darunter. Alle Bits zusammen gibt es nicht.
pub const CONSOLE_CURSOR: u32 = 0x18;
pub const CONSOLE_BLOCK: u32 = 8;
pub const CONSOLE_LINE: u32 = 0x10;
/// Höhe der Schrift in Punkten
pub const CONSOLE_SIZE: u32 = 0x3f00;
pub const CONSOLE_SIZE_ONE: u32 = 0x100;
pub const CONSOLE_LEAST: u32 = 8;
pub const CONSOLE_MOST: u32 = 32;
pub const CONSOLE_FIRST: u32 = 14 * CONSOLE_SIZE_ONE;
/// Eine der eigenen Farben: oben ihre Nummer, 0 bis 15 die der Programme, 16 Hintergrund, 17 Text, darunter die Farbe
pub const OPTION_CONSOLE_COLOR: u32 = 9;

/// Hell oder dunkel. Der Wert besteht aus den Teilen darunter, 0 ist der Anfang. Die Stufe, die gerade gilt, steht in `NtUserGetDesktopInfo`.
pub const OPTION_SHADE: u32 = 10;
pub const SHADE_MODE: u32 = 3;
pub const SHADE_LIGHT: u32 = 0;
pub const SHADE_DIM: u32 = 1;
pub const SHADE_DARK: u32 = 2;
/// Nach Uhrzeit, siehe `OPTION_SHADE_TIMES`
pub const SHADE_DAY: u32 = 3;
/// Das Hintergrundbild bleibt, wie es ist.
pub const SHADE_KEEPS_PICTURE: u32 = 4;
/// Der Wechsel wartet nicht, bis niemand mehr tippt.
pub const SHADE_AT_ONCE: u32 = 8;
/// Statt der festen Zeiten gelten Auf- und Untergang der Sonne, siehe `sun`.
pub const SHADE_SUN: u32 = 16;
/// Fremde Programme, die im Dunkeln hell bleiben, blenden weniger.
pub const SHADE_CALM_OTHERS: u32 = 32;
pub const SHADE_ALL: u32 = 63;
/// Ab wann es hell ist, langsam ruhiger wird, dunkel und ganz dunkel, je ein Byte in Schritten von zehn Minuten. Hell steht ganz unten.
pub const OPTION_SHADE_TIMES: u32 = 11;
/// Ob Programme hell oder dunkel sein sollen, steht neu in der Registry. Jedes Fenster bekommt WM_SETTINGCHANGE mit `SHADE_TOLD` und dazu den Namen,
/// auf den Browser hören. Dafür ist der Wert 0. Mit 1 sagt ein Programm, dass es selbst dunkel zeichnet.
pub const OPTION_SHADE_TELL: u32 = 12;
pub const SHADE_TOLD: u64 = 0x4e59;
/// Beides steht unter `HKCU\Software\NyuOS\Aussehen`. Der Schreibtisch rechnet daraus aus, was Browser erfahren, 0 = sie bleiben hell.
pub const SHADE_KEY: &str = r"Software\NyuOS\Aussehen";
pub const SHADE_BROWSERS: &str = "Browser";
pub const SHADE_TIMES_FIRST: u32 = shade_times([7 * 6, 16 * 6, 20 * 6, 22 * 6]);
pub const SHADE_STEPS: u32 = 24 * 6;
pub const fn shade_times(times: [u32; 4]) -> u32 {
    times[0] | times[1] << 8 | times[2] << 16 | times[3] << 24
}
/// Die vier Zeiten, wenn sie in dieser Reihenfolge kommen und zwischen je zweien wenigstens ein Schritt liegt
pub const fn shade_parts(times: u32) -> Option<[u32; 4]> {
    let all = [times & 255, times >> 8 & 255, times >> 16 & 255, times >> 24];
    let mut at = 0;
    while at < 4 {
        // Ab der ersten gezählt, sie dürfen über Mitternacht gehen.
        if all[at] >= SHADE_STEPS || at > 0 && (all[at] + SHADE_STEPS - all[0]) % SHADE_STEPS <= if at == 1 { 0 } else { (all[at - 1] + SHADE_STEPS - all[0]) % SHADE_STEPS } {
            return None;
        }
        at += 1;
    }
    Some(all)
}
/// So viele Minuten vorher fängt es morgens an, gleichmäßig heller zu werden. Zur eingestellten Zeit ist es ganz hell. Ist die Nacht kürzer, dauert auch der Morgen nur so lange.
const DAWN: u32 = 240;
fn dawn(times: [u32; 4]) -> u32 {
    DAWN.min(1440 - (times[3] * 10 + 1440 - times[0] * 10) % 1440)
}
/// Minute nach Mitternacht, ab der es morgens heller wird
pub fn shade_morning(times: [u32; 4]) -> u32 {
    (times[0] * 10 + 1440 - dawn(times)) % 1440
}
/// Diese Stufe ist um die Zeit „dunkel“ erreicht, 200 um die Zeit „Nacht“. Ab Werk wird es damit über den ganzen Abend fast gleich schnell dunkler.
const SHADE_EVENING: u32 = 140;
/// Stufe um diese Minute des Tags, siehe `grafik::shade`: 0 hell, 200 Nacht. Sie ändert sich höchstens um ein paar von 200, das sieht niemand.
pub fn shade_at(times: [u32; 4], minute: u32) -> u32 {
    let since = |time: u32| (time * 10 + 1440 - times[0] * 10) % 1440;
    let now = (minute + 1440 - times[0] * 10) % 1440;
    let [calmer, dark, night] = [1, 2, 3].map(|at| since(times[at]));
    let part = |from: u32, to: u32, way: u32| (now - from) * way / (to - from);
    let (left, dawn) = (1440 - now, dawn(times));
    match now {
        _ if now < calmer => 0,
        _ if now < dark => part(calmer, dark, SHADE_EVENING),
        _ if now < night => SHADE_EVENING + part(dark, night, 200 - SHADE_EVENING),
        _ if left < dawn => (left * 200).div_ceil(dawn),
        _ => 200,
    }
}
/// In der Breite von `NyuSetWallpaper`: Dieses Bild ist das für den Abend. Es kommt vor dem anderen, sonst wäre kurz das falsche zu sehen.
pub const WALLPAPER_EVENING: u32 = 1 << 31;
/// Ebenso: Das Bild für den Abend von eben gehört dazu. Ohne das verschwindet es.
pub const WALLPAPER_PAIR: u32 = 1 << 30;
/// Ebenso: Es gehört zu Bildern, die mit der Sonne wandern. Welche beiden es sind, steht in der Höhe ab `WALLPAPER_SCENE_AT`, siehe `sun::scene`:
/// je vier Bit, erst das, das schon da ist, dann das, in das es übergeht.
pub const WALLPAPER_SCENE: u32 = 1 << 29;
pub const WALLPAPER_SCENE_AT: u32 = 24;
/// Setzt die Grafikkarte die Fenster zusammen? 0 nein, 1 ja, sofern sie 3D kann
pub const OPTION_CARD: u32 = 13;
/// Zeigen zwei Tropfen, wo gerade geschrieben wird? 0 nein, 1 ja
pub const OPTION_CARET: u32 = 14;
/// Rasten Fenster ein, die der Benutzer an den Rand zieht? 0 nein, 1 ja
pub const OPTION_SNAP: u32 = 40;
/// Verschiebt die Starttaste mit der Maus ein Fenster, egal wo es angefasst wird? 0 nein, 1 ja
pub const OPTION_GRAB: u32 = 41;
/// Helfer für die Maus, `MOUSE_…` zusammengezählt. Ab Werk ist keiner an.
pub const OPTION_MOUSE: u32 = 42;
/// Zweimal Strg zeigt, wo der Zeiger ist.
pub const MOUSE_FIND: u32 = 1;
/// Ein Ring bei jedem Klick
pub const MOUSE_CLICKS: u32 = 2;
/// Schnell hin und her bewegt, wird der Zeiger groß.
pub const MOUSE_SHAKE: u32 = 4;
/// Beim Tippen ist der Zeiger weg, bis sich die Maus bewegt.
pub const MOUSE_TYPING: u32 = 8;
pub const MOUSE_ALL: u32 = 15;

/// Erster Tag der Woche, Montag ist 0. Region ist Deutschland, dort beginnt sie am Montag.
pub const fn first_day(bar: u32) -> u32 {
    ((bar & BAR_WEEK) / BAR_WEEK_ONE).saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_gets_dark_step_by_step() {
        let times = shade_parts(SHADE_TIMES_FIRST).unwrap();
        for (hour, shade) in [(7, 0), (12, 0), (16, 0), (18, 70), (20, 140), (21, 170), (22, 200), (0, 200), (3, 200), (4, 150), (5, 100), (6, 50)] {
            assert_eq!(shade_at(times, hour * 60), shade, "{hour} Uhr");
        }
        // Von einer Minute zur nächsten ändert es sich nie um mehr als eine Stufe, abends nur dunkler, morgens nur heller.
        assert_eq!(shade_morning(times), 180);
        for minute in 0..1440 {
            let (now, next) = (shade_at(times, minute), shade_at(times, (minute + 1) % 1440));
            let fits = if (180..420).contains(&minute) { next <= now } else { next >= now };
            assert!(fits && now.abs_diff(next) <= 1, "{minute}: {now} zu {next}");
        }
        // Eine Nacht von zehn Minuten
        let short = shade_parts(shade_times([42, 96, 120, 41])).unwrap();
        assert_eq!([shade_at(short, 410), shade_at(short, 415), shade_at(short, 420)], [200, 100, 0]);
        assert_eq!(shade_morning(short), 410);
        // Über Mitternacht
        let late = shade_parts(shade_times([60, 120, 143, 3])).unwrap();
        assert_eq!([shade_at(late, 359), shade_at(late, 1430), shade_at(late, 10), shade_at(late, 30)], [200, 140, 170, 200]);
        assert!(shade_parts(shade_times([42, 42, 120, 132])).is_none() && shade_parts(shade_times([42, 96, 90, 132])).is_none() && shade_parts(shade_times([42, 96, 120, 144])).is_none());
    }
}
