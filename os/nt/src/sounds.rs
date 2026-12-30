// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Klänge des Systems: wann welcher kommt und wie er ab Werk klingt.
//!
//! Was jemand ändert, steht dort, wo es auch Windows hat: unter `HKEY_CURRENT_USER\AppEvents\Schemes\Apps`, je Anlass ein Schlüssel und darin
//! unter `.Current` der Pfad, leer heißt still. Fehlt der Schlüssel, gilt diese Tabelle. Wie laut ein Klang ist und ob überhaupt etwas zu
//! hören sein soll, kennt Windows so nicht, das steht unter `OWN`.

/// Darin liegen die Klänge.
pub const MEDIA: &str = r"C:\Windows\Media";
pub const SCHEME: &str = r"AppEvents\Schemes\Apps";
/// Je Anlass, der leiser sein soll, seine Prozente, dazu `SILENT`
pub const OWN: &str = r"Software\NyuOS\Klänge";
/// "1": Alles still. Wecker klingeln trotzdem.
pub const SILENT: &str = "Still";
/// So laut wie der Kanal „System“, in Prozent. Lauter geht einer allein nicht.
pub const LOUDEST: u32 = 100;

pub const GROUPS: [&str; 6] = ["System", "Geräte", "Mitteilungen", "Fenster und Menüs", "Dateien und Internet", "Sprache"];

pub struct Event {
    /// So heißt der Anlass bei Windows.
    pub key: &'static str,
    /// Unter welchem Programm er dort steht
    pub app: &'static str,
    pub group: usize,
    pub name: &'static str,
    pub about: &'static str,
    /// Name der Datei ohne `.wav`
    pub file: &'static str,
    /// Ist er ab Werk zu hören? Wo Windows still ist, sind wir es auch.
    pub on: bool,
}
const ALL: &str = ".Default";
const EXPLORER: &str = "Explorer";
const SPEECH: &str = "sapisvr";
const fn event(key: &'static str, app: &'static str, group: usize, name: &'static str, about: &'static str, file: &'static str, on: bool) -> Event {
    Event { key, app, group, name, about, file, on }
}
pub const EVENTS: [Event; 50] = [
    event(".Default", ALL, 0, "Standardton", "Wenn ein Programm nur kurz piepen will", "Information", true),
    event("SystemAsterisk", ALL, 0, "Information", "Hinweise", "Information", true),
    event("SystemExclamation", ALL, 0, "Achtung", "Wenn du etwas entscheiden musst", "Achtung", true),
    event("SystemHand", ALL, 0, "Fehler", "Wenn etwas nicht geklappt hat", "Fehler", true),
    event("SystemQuestion", ALL, 0, "Frage", "Wenn ein Programm etwas fragt", "", true),
    event("WindowsUAC", ALL, 0, "Administrator", "Wenn NyuOS nach Rechten fragt", "Administrator", true),
    event("SystemStart", ALL, 0, "Startton", "Beim Einschalten", "Systemstart Perlen", true),
    event("WindowsLogon", ALL, 0, "Anmelden", "Wenn du dich anmeldest", "Anmelden", true),
    event("WindowsUnlock", ALL, 0, "Entsperren", "Wenn du wieder da bist", "Entsperren", true),
    event("WindowsLogoff", ALL, 0, "Abmelden", "Wenn du gehst", "Abmelden", false),
    event("SystemExit", ALL, 0, "Herunterfahren", "Beim Ausschalten und Neustarten", "Herunterfahren", false),
    event("AppGPFault", ALL, 0, "Programm abgestürzt", "Wenn eins nicht mehr weitermachen kann", "Programm abgestürzt", false),
    event("Virus", ALL, 0, "Virus gefunden", "Wenn der Virenschutz etwas sperrt", "Virus gefunden", true),
    event("Lautstaerke", ALL, 0, "Lautstärke eingestellt", "Zeigt, wie laut es jetzt ist", "Lautstärke eingestellt", true),
    event("DeviceConnect", ALL, 1, "Gerät angesteckt", "USB und Laufwerke", "Gerät angesteckt", true),
    event("DeviceDisconnect", ALL, 1, "Gerät abgezogen", "USB und Laufwerke", "Gerät abgezogen", true),
    event("DeviceFail", ALL, 1, "Gerät geht nicht", "Wenn ein Gerät nicht antwortet", "Gerät geht nicht", true),
    event("LowBatteryAlarm", ALL, 1, "Akku niedrig", "Kommt mit der Warnung bei leerem Akku", "Akku niedrig", true),
    event("CriticalBatteryAlarm", ALL, 1, "Akku fast leer", "Kommt mit der Warnung bei leerem Akku", "Akku fast leer", true),
    event("PrintComplete", ALL, 1, "Fertig gedruckt", "Kommt mit dem Drucken", "Fertig gedruckt", false),
    event("SystemNotification", ALL, 2, "Meldung vom System", "Von NyuOS selbst", "Information", true),
    event("Notification.Default", ALL, 2, "Mitteilung", "Von Programmen", "Benachrichtigung", true),
    event("Notification.IM", ALL, 2, "Chatnachricht", "Von Programmen", "Textnachricht", true),
    event("Notification.SMS", ALL, 2, "Textnachricht", "Von Programmen", "Textnachricht", true),
    event("Notification.Mail", ALL, 2, "Neue E-Mail", "Von Programmen", "Neue E-Mail im Programm", true),
    event("MailBeep", ALL, 2, "Neue E-Mail im Programm", "Von Mail-Programmen selbst", "Neue E-Mail im Programm", true),
    event("Notification.Reminder", ALL, 2, "Erinnerung", "Kalender und Aufgaben", "Erinnerung", true),
    event("MessageNudge", ALL, 2, "Anstupsen", "Von Programmen", "Anstupsen", true),
    event("FaxBeep", ALL, 2, "Neues Fax", "Von Programmen", "Neue E-Mail im Programm", true),
    event("Open", ALL, 3, "Programm geöffnet", "", "Programm öffnen", false),
    event("Close", ALL, 3, "Programm geschlossen", "", "Programm schließen", false),
    event("Maximize", ALL, 3, "Fenster groß", "", "Fenster groß", false),
    event("Minimize", ALL, 3, "Fenster in die Leiste", "", "Fenster in die Leiste", false),
    event("RestoreUp", ALL, 3, "Fenster zurückgeholt", "", "Fenster zurückholen", false),
    event("RestoreDown", ALL, 3, "Fenster wieder kleiner", "", "Fenster wieder kleiner", false),
    event("MenuPopup", ALL, 3, "Menü geht auf", "", "Menü geht auf", false),
    event("MenuCommand", ALL, 3, "Menüpunkt gewählt", "", "Menüpunkt gewählt", false),
    event("CCSelect", ALL, 3, "Etwas ausgewählt", "Von Programmen", "Etwas ausgewählt", false),
    event("ChangeTheme", ALL, 3, "Aussehen gewechselt", "Kommt mit Hell und Dunkel", "Aussehen gewechselt", false),
    event("EmptyRecycleBin", EXPLORER, 4, "Papierkorb geleert", "Wenn alles darin weg ist", "Papierkorb geleert", false),
    event("Navigating", EXPLORER, 4, "Seite oder Ordner lädt", "Von Programmen", "Seite oder Ordner lädt", false),
    event("ActivatingDocument", EXPLORER, 4, "Seite oder Ordner ist da", "Von Programmen", "Seite oder Ordner ist da", false),
    event("BlockedPopup", EXPLORER, 4, "Fenster blockiert", "Von Programmen", "Fenster blockiert", false),
    event("SecurityBand", EXPLORER, 4, "Hinweisleiste", "Von Programmen", "Hinweisleiste", false),
    event("FeedDiscovered", EXPLORER, 4, "Feed gefunden", "Von Programmen", "Feed gefunden", false),
    event("HubOnSound", SPEECH, 5, "Hört zu", "Kommt mit der Spracheingabe", "Hört zu", true),
    event("HubOffSound", SPEECH, 5, "Hört nicht mehr zu", "Kommt mit der Spracheingabe", "Hört nicht mehr zu", true),
    event("HubSleepSound", SPEECH, 5, "Wartet", "Kommt mit der Spracheingabe", "Wartet", true),
    event("MisrecoSound", SPEECH, 5, "Nicht verstanden", "Kommt mit der Spracheingabe", "Nicht verstanden", true),
    event("DisNumbersSound", SPEECH, 5, "Welches davon?", "Kommt mit der Spracheingabe", "Welches davon Mit Nummern", true),
];
/// Welche Aufnahme aus `klaenge/` unter welchem Namen auf dem Datenträger liegt. Die Liste liest auch `run.py`.
pub const FILES: [(&str, &str); 74] = [
    ("SystemStart", "Systemstart Perlen"),
    ("SystemStart-Auftauchen", "Systemstart Auftauchen"),
    ("SystemStart-ZweiToene", "Systemstart Zwei Töne"),
    ("WindowsLogon", "Anmelden"),
    ("WindowsUnlock", "Entsperren"),
    ("WindowsLogoff", "Abmelden"),
    ("SystemExit", "Herunterfahren"),
    ("SystemAsterisk", "Information"),
    ("SystemExclamation", "Achtung"),
    ("SystemHand", "Fehler"),
    ("WindowsUAC", "Administrator"),
    ("AppGPFault", "Programm abgestürzt"),
    ("Notification.Default", "Benachrichtigung"),
    ("Notification.SMS", "Textnachricht"),
    ("MailBeep", "Neue E-Mail im Programm"),
    ("Notification.Reminder", "Erinnerung"),
    ("MessageNudge", "Anstupsen"),
    ("PrintComplete", "Fertig gedruckt"),
    ("DeviceConnect", "Gerät angesteckt"),
    ("DeviceDisconnect", "Gerät abgezogen"),
    ("DeviceFail", "Gerät geht nicht"),
    ("LowBatteryAlarm", "Akku niedrig"),
    ("CriticalBatteryAlarm", "Akku fast leer"),
    ("ProximityConnection", "Antippen verbunden"),
    ("Notification.Proximity", "Antippen fertig"),
    ("Open", "Programm öffnen"),
    ("Close", "Programm schließen"),
    ("Maximize", "Fenster groß"),
    ("Minimize", "Fenster in die Leiste"),
    ("RestoreUp", "Fenster zurückholen"),
    ("RestoreDown", "Fenster wieder kleiner"),
    ("MenuPopup", "Menü geht auf"),
    ("MenuCommand", "Menüpunkt gewählt"),
    ("CCSelect", "Etwas ausgewählt"),
    ("MoveMenuItem", "Menüpunkt verschoben"),
    ("ShowBand", "Werkzeugleiste zeigen"),
    ("ChangeTheme", "Aussehen gewechselt"),
    ("EmptyRecycleBin", "Papierkorb geleert"),
    ("Navigating", "Seite oder Ordner lädt"),
    ("ActivatingDocument", "Seite oder Ordner ist da"),
    ("BlockedPopup", "Fenster blockiert"),
    ("SecurityBand", "Hinweisleiste"),
    ("FeedDiscovered", "Feed gefunden"),
    ("HubOnSound", "Hört zu"),
    ("HubOffSound", "Hört nicht mehr zu"),
    ("HubSleepSound", "Wartet"),
    ("MisrecoSound", "Nicht verstanden"),
    ("DisNumbersSound", "Welches davon Mit Nummern"),
    ("Lautstaerke", "Lautstärke eingestellt"),
    ("Bildschirmfoto", "Bildschirmfoto"),
    ("MikrofonAus", "Mikrofon stumm"),
    ("MikrofonAn", "Mikrofon wieder an"),
    ("Virus", "Virus gefunden"),
    ("Fertig", "Fertig"),
    ("Notification.Looping.Alarm", "Wecker 1 Morgen"),
    ("Notification.Looping.Alarm2", "Wecker 2 Tautropfen"),
    ("Notification.Looping.Alarm3", "Wecker 3 Aufstehen"),
    ("Notification.Looping.Alarm4", "Wecker 4 Bach"),
    ("Notification.Looping.Alarm5", "Wecker 5 Glocken"),
    ("Notification.Looping.Alarm6", "Wecker 6 Sprung"),
    ("Notification.Looping.Alarm7", "Wecker 7 Gezeiten"),
    ("Notification.Looping.Alarm8", "Wecker 8 Regen"),
    ("Notification.Looping.Alarm9", "Wecker 9 Dringend"),
    ("Notification.Looping.Alarm10", "Wecker 10 Aufwärts"),
    ("Notification.Looping.Call", "Klingelton 1 Wellen"),
    ("Notification.Looping.Call2", "Klingelton 2 Quelle"),
    ("Notification.Looping.Call3", "Klingelton 3 Abend"),
    ("Notification.Looping.Call4", "Klingelton 4 Delfin"),
    ("Notification.Looping.Call5", "Klingelton 5 Laterne"),
    ("Notification.Looping.Call6", "Klingelton 6 Kiesel"),
    ("Notification.Looping.Call7", "Klingelton 7 Triller"),
    ("Notification.Looping.Call8", "Klingelton 8 Lagune"),
    ("Notification.Looping.Call9", "Klingelton 9 Kaskade"),
    ("Notification.Looping.Call10", "Klingelton 10 Muschel"),
];

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut at = 0;
    while at < a.len() && at < b.len() && a[at] == b[at] {
        at += 1;
    }
    at == a.len() && at == b.len()
}
/// Die Nummer eines Anlasses. Einen, den es nicht gibt, lehnt schon der Übersetzer ab.
pub const fn number(key: &str) -> usize {
    let mut at = 0;
    while !same(EVENTS[at].key, key) {
        at += 1;
    }
    at
}
// Jeder Klang ab Werk liegt auch auf dem Datenträger.
const _: () = {
    let mut at = 0;
    while at < EVENTS.len() {
        let mut file = 0;
        while !EVENTS[at].file.is_empty() && !same(FILES[file].1, EVENTS[at].file) {
            file += 1;
        }
        at += 1;
    }
};
/// Zu welchem Anlass ein Zeichen von `MessageBox` oder `MessageBeep` gehört
pub const fn of_message(kind: u32) -> usize {
    match kind & 0xf0 {
        _ if kind == u32::MAX => number(".Default"),
        0x10 => number("SystemHand"),
        0x20 => number("SystemQuestion"),
        0x30 => number("SystemExclamation"),
        0x40 => number("SystemAsterisk"),
        _ => number(".Default"),
    }
}
