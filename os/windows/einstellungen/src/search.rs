// SPDX-License-Identifier: GPL-2.0-or-later
//! Suche in den Einstellungen und Adressen wie `ms-settings:dateandtime`, mit denen Programme einen Bereich öffnen
use crate::{DAY, MICROPHONE, MODELS, name, owner, ADAPTER, ADAPTERS, AGENTS, FINDS, GUARDED, KEPT, SHIELD, SOUND, SPARED, ABOUT, ACCESS, ACCOUNT, BAR, BROWSER, CLOCK, COLORS, CONSOLE, DISPLAY, ENDINGS, ENERGY, KEYMAP, KEYS, KINDS, LOCK, LOOK, MAIL, MEDIA, MOTION, NETWORK, NEWS, PICTURE, PICTURES, PLACES, FRESH, PROGRAMS, PROVE, SAFETY, SCALE, SCREEN, SET, SIGNIN, STORAGE, TEMPLATE, TONES, TEXTS, TINTS, TRAFFIC, WEB, ZONES};
use alloc::{format, string::String, vec::Vec};

/// So öffnet das Startmenü die Bereiche im Admin Center: `ms-settings:nyu-1000` ist der erste in `CENTER`.
pub const CENTER_PAGES: usize = 1000;
/// Die Bereiche dort: Name, andere Wörter dafür, was es dort gibt, Farbe und Befehlszeile
pub const CENTER: [(&str, &str, &str, u32, &str); 10] = [
    ("Dienste", "services hintergrund starten beenden services.msc", "Was im Hintergrund läuft und wie es startet", 0x1597a5, "/dienste"),
    ("Aufgabenplaner", "aufgabenplanung task scheduler zeitplan aufgaben automatisch starten taskschd.msc", "Programme, die von selbst starten", 0xe5722b, "/aufgaben"),
    ("Automationen auf diesem PC", "automationen workflows verwalten", "Alle Automationen mit letztem Lauf und Rechten", 0xe0604a, "/automationen"),
    ("Ereignisse", "ereignisanzeige event viewer log protokoll fehler absturz eventvwr", "Was auf dem PC passiert ist", 0xe58a2b, "/ereignisse"),
    ("Geräte-Manager", "gerätemanager geräte-manager device manager treiber hardware usb pci devmgmt.msc", "Alles, was im PC steckt oder daran hängt", 0xe8628f, "/geräte"),
    ("Benutzer auf diesem PC", "konten lokale benutzer und gruppen local users anmelden lusrmgr.msc", "Alle Konten und wer angemeldet ist", 0x4f6bd8, "/benutzer"),
    ("Firewall-Regeln", "firewall windows defender advanced security port adresse regel blockieren erlauben erweitert wf.msc", "Eigene Regeln für Programme, Ports und Adressen", 0x1f9d76, "/firewall"),
    ("Umgebungsvariablen", "path pfad variablen environment umgebung java_home sysdm.cpl", "Eigene Variablen und der Suchpfad für Programme", 0x5aa86a, "/variablen"),
    ("Hosts-Datei", "hosts namen adresse dns umleiten sperren etc", "Welcher Name zu welcher Adresse führt", 0x8a5ce6, "/hosts"),
    ("Registrierung", "registry registrierungs-editor editor regedit reg eintragen schlüssel werte", "Was eine .reg-Datei ändert, bevor sie es tut", 0x3f8f9f, "/registrierung"),
];
/// Meint die Adresse einen Bereich im Admin Center? Das steht dann auf seiner Befehlszeile.
pub fn center(address: &str) -> Option<&'static str> {
    let page = address.strip_prefix("ms-settings:nyu-")?.parse::<usize>().ok()?;
    CENTER.get(page.checked_sub(CENTER_PAGES)?).map(|one| one.4)
}

/// Name, andere Wörter dafür, Bereich
pub const TOPICS: [(&str, &str, usize); 103] = [
    ("Tastatur", "keyboard tasten usb eingabe ausprobieren", KEYS),
    ("Tastaturlayout", "belegung sprache deutsch englisch französisch spanisch italienisch polnisch schweiz qwertz qwerty azerty dvorak umlaute wechseln", KEYS),
    ("Tastenkürzel", "tastenkombination shortcut hotkey starttaste strg alt umlegen belegen ändern kürzel", KEYMAP),
    ("Vorlage für Tastenkürzel", "macos mac apple windows cmd befehlstaste umsteiger griffe", TEMPLATE),
    ("Hintergrundbild", "wallpaper desktop schreibtisch design darstellung", PICTURE),
    ("Eigenes Bild", "hintergrund png jpg jpeg foto datei auswählen", PICTURE),
    ("Freier Platz", "laufwerk festplatte ssd datenträger belegt", STORAGE),
    ("Vorlagen unter „Neu“", "rechtsklick kontextmenü neue datei neuer ordner vorlage template textdatei anlegen datum name bausteine", MODELS),
    ("Standardorte", "dokumente bilder musik videos downloads neue programme laufwerk ordner verschieben umziehen speicherort festplatte", PLACES),
    ("Verbindung", "internet lan ip adresse router trennen verbinden", NETWORK),
    ("Netzwerkadapter", "netzwerkkarte lan ethernet karte mac adresse ncpa", ADAPTERS),
    ("IP-Adresse, Gateway und DNS", "ipv4 fest statisch eintragen dhcp subnetzmaske nameserver adapter", ADAPTER),
    ("Art des Netzwerks", "privat öffentlich domäne wlan zu hause", NETWORK),
    ("Firewall", "schutz sicherheit programme erlauben verbieten regeln verbindungen annehmen server port", NETWORK),
    ("Programme mit Netzwerkzugriff", "firewall internet erlaubt blockiert apps regel entfernen", PROGRAMS),
    ("Netzwerkverlauf", "verlauf verkehr datenverbrauch datenvolumen menge empfangen gesendet download upload traffic internet gegenstellen", TRAFFIC),
    ("Neu im Netz", "zum ersten mal programme internet firewall verlauf erlaubt blockiert", FRESH),
    ("Verlauf aufzeichnen", "netzwerk datenverbrauch aufbewahren löschen abschalten privatsphäre", NETWORK),
    ("Uhr stellen", "uhrzeit zeit datum von hand", SET),
    ("Zeitabgleich", "zeitserver ntp ptb automatisch synchronisieren uhr", SET),
    ("Zeitzone", "utc ort stadt land sommerzeit winterzeit uhr", ZONES),
    ("Version", "nyuos info", ABOUT),
    ("Prozessor und Speicher", "cpu ram arbeitsspeicher hardware pc gerät modell takt kerne cache riegel ddr", ABOUT),
    ("Mainboard und BIOS", "motherboard hersteller uefi firmware sockel modell", ABOUT),
    ("Grafikkarte", "gpu grafik nvidia amd intel modell", ABOUT),
    ("Eingebaute Laufwerke", "ssd festplatte nvme sata modell", ABOUT),
    ("Auflösung", "bildschirm monitor display full hd 4k wqhd bildpunkte pixel scharf", SCREEN),
    ("Mehrere Bildschirme", "anordnen zweiter monitor erweitern links rechts lage", SCREEN),
    ("Überall gleich groß", "zoll diagonale monitor bildschirmgröße unterschiedlich größe passend", SCREEN),
    ("Ans Fenster anpassen", "auflösung virtuelle maschine vm fenstergröße automatisch", SCREEN),
    ("Bildschirm", "monitor display modell anschluss", ABOUT),
    ("Programme für Dateiarten", "öffnen mit standard zuordnung endung txt zip notepad", ENDINGS),
    ("Webbrowser", "standardbrowser default browser internet links webseiten http https firefox chrome edge brave opera vivaldi zen installieren herunterladen", BROWSER),
    ("Suchmaschine", "websuche startmenü internet suchen duckduckgo ecosia startpage google bing eigene adresse", WEB),
    ("E-Mail", "mail mailto thunderbird outlook nachrichten standardprogramm default", MAIL),
    ("Bilder", "fotos png jpg jpeg anzeigen bildbetrachter standardprogramm default", PICTURES),
    ("Text", "txt log editor notepad schreiben standardprogramm default", TEXTS),
    ("Musik und Video", "lieder filme mp3 mp4 player abspielen wiedergabe standardprogramm default", MEDIA),
    ("Größe von Text und Fenstern", "skalierung dpi zoom bildschirm groß klein prozent lesbar darstellung", SCALE),
    ("Schrift und Farben der Konsole", "konsole eingabeaufforderung terminal cmd schriftgröße eingabemarke cursor block strich schema", CONSOLE),
    ("Eigene Farben der Konsole", "konsole terminal cmd hintergrund text farbe", COLORS),
    ("Hell, gedämpft oder dunkel", "darkmode dark mode dunkelmodus dunkles design nachtmodus helligkeit weiß schwarz augen abends", LOOK),
    ("Dunkel nach Uhrzeit", "darkmode automatisch abends nachts zeitplan sonnenuntergang wechsel", DAY),
    ("Einfärben", "farbe farben farbig akzent akzentfarbe hintergrundbild thema theme erscheinungsbild symbole apps icons design darstellung", TINTS),
    ("Sperrbild", "sperrbildschirm lockscreen anmeldebild uhr ring vorlage hintergrund motiv schrift", LOCK),
    ("Benutzer beim Anmelden", "namen verstecken anmeldebild login", LOCK),
    ("Sperren und Anmelden gestalten", "editor bausteine raster verschieben anordnen effekte pinsel schnee regen nebel sterne", LOCK),
    ("Effekte und Pinsel", "editor gestalten schreibtisch schnee regen nebel staub glitzern funken blätter glühwürmchen feuer malen animation", PICTURE),
    ("Hintergrund exportieren und importieren", "wallpaper nyuwall teilen weitergeben sichern speichern laden datei eigene", PICTURE),
    ("Kennwort", "passwort ändern setzen anmelden sicherheit", SIGNIN),
    ("PIN", "anmelden einrichten ändern entfernen hello ziffern code entsperren kurz statt kennwort eingabetaste enter sofort ring zahl mitzählen ziffernblock", SIGNIN),
    ("Fingerabdruck, Gesicht und Sicherheitsschlüssel", "anmelden hello finger kamera fido2 fido passkey yubikey biometrie", SIGNIN),
    ("Konten", "benutzer anlegen hinzufügen entfernen umbenennen administrator rechte familie", ACCOUNT),
    ("Administratorrechte", "uac abfrage ja eintippen unbekannter hersteller benutzerkontensteuerung sicherheit", SAFETY),
    ("Bestätigen", "administratorrechte pin kennwort klick abfrage uac zustimmen erlauben", PROVE),
    ("Virenschutz", "virus viren defender antivirus schädling malware trojaner prüfen scannen sicherheit schutz", SHIELD),
    ("Name dieses PCs", "umbenennen rechnername computername hostname gerätename heißen netz", ABOUT),
    ("Unerkannt in fremden Netzen", "mac adresse zufällig wechselnd echt erkennbar unerkannt tracking privatsphäre anonym wlan hotel name", NETWORK),
    ("Hört jemand mit?", "abhören mitlesen mitlauschen router spoofing arp nameserver dns stammzertifikat proxy sicherheit angriff", NETWORK),
    ("KI-Agenten", "agent claude code codex ki künstliche intelligenz abschotten sandbox erlauben ordner internet stoppen ai", AGENTS),
    ("Quarantäne", "virus fund weggesperrt wiederherstellen löschen bedrohung", KEPT),
    ("Geschützte Ordner", "ransomware erpressung verschlüsseln überwachter ordnerzugriff virus schutz", GUARDED),
    ("Ausnahmen vom Virenschutz", "ausschluss ausschließen virus nicht prüfen ordner", SPARED),
    ("Zuletzt benutzte Dateien", "verlauf merken ausschalten leeren privatsphäre recent files startmenü datenschutz", SAFETY),
    ("Zwischenablage", "verlauf windows v kopieren einfügen vergessen leeren clipboard", SAFETY),
    ("Sperren und Abmelden", "windows l benutzer wechseln ausloggen", ACCOUNT),
    ("Lage der Taskleiste", "leiste oben unten links rechts rand anordnung start mittig mitte zentriert", BAR),
    ("Höhe der Taskleiste", "leiste dock größe groß klein breite dicke symbole", BAR),
    ("Automatisch ausblenden", "taskleiste verstecken einblenden rand", BAR),
    ("Nicht stören", "ruhe stumm fokus mitteilungen benachrichtigungen meldungen fokusassistent", NEWS),
    ("Pille", "oben mitte mitteilungen meldungen insel island popup karte unten rechts", NEWS),
    ("Mitteilungen von Programmen", "benachrichtigungen meldungen stummschalten stumm notifications hinweise", NEWS),
    ("Leiste oder Dock", "taskleiste form symbole vergrößern zoom hüpfen papierkorb zuletzt benutzt größe", BAR),
    ("Fest, Milchglas oder Glas", "material taskleiste dock durchsichtig transparenz transparent dicht", MOTION),
    ("Animation beim Öffnen", "startmenü kalender bewegung aufklappen hochgleiten nacheinander kreis aus effekte", MOTION),
    ("Entsperren und Sperren", "animation übergang sperrbildschirm anmelden ring startknopf überblenden hochgleiten tempo schnell langsam bewegung", MOTION),
    ("Weniger Bewegung", "animation animationen effekte ruhig abschalten barrierefreiheit flackern", MOTION),
    ("Zeiger finden", "maus mauszeiger cursor suchen weg verloren strg spotlight scheinwerfer maus-helfer bedienungshilfen", ACCESS),
    ("Zeiger größer beim Schütteln", "maus mauszeiger cursor finden wackeln schütteln groß maus-helfer bedienungshilfen", ACCESS),
    ("Klicks zeigen", "maus mausklick ring kreis markieren vortrag präsentation aufnahme maus-helfer bedienungshilfen", ACCESS),
    ("Zeiger beim Tippen ausblenden", "maus mauszeiger cursor verstecken schreiben maus-helfer bedienungshilfen", ACCESS),
    ("Fenster überall anfassen", "verschieben greifen starttaste maus ziehen größe ändern alt bedienungshilfen", ACCESS),
    ("Fenster am Rand einrasten", "anordnen snap aero hälfte viertel drittel ecke andocken ziehen nebeneinander teilen bedienungshilfen", ACCESS),
    ("Schreibstelle zeigen", "schreibstrich strich cursor textcursor eingabefeld textfeld tippen tropfen markierung farbe bedienungshilfen", ACCESS),
    ("Sehen, Hören und Bedienen", "bedienungshilfen barrierefreiheit barrierefrei hilfe lupe kontrast vorlesen screenreader zeiger tasten einrasten ziffernblock größer", ACCESS),
    ("Warnung bei wenig Platz", "speicher voll knapp melden mitteilung laufwerk festplatte abschalten", STORAGE),
    ("Automatisch aufräumen", "temporäre dateien papierkorb leeren löschen datenmüll cache zwischenspeicher speicheroptimierung", STORAGE),
    ("Was Platz braucht", "ordner größe groß voll aufräumen löschen treesize speicherplatz belegung", STORAGE),
    ("Schreibweise der Uhrzeit", "format 24 12 stunden am pm sekunden datum anzeige darstellung uhr", DISPLAY),
    ("Kalender", "kalenderwochen kw woche beginnt wochenbeginn montag sonntag samstag tage nachbarmonate uhr", CLOCK),
    ("Profilbild", "bild konto avatar foto vorlage ausschnitt benutzerbild anfangsbuchstabe", ACCOUNT),
    ("Kanäle", "ton audio sound mixer lautstärke spiel gespräch musik system programme", SOUND),
    ("Mikrofon", "ton audio aufnehmen aufnahme zuhören mithören erlauben programme datenschutz micro headset", MICROPHONE),
    ("Klang vom Mikrofon", "equalizer eq bass höhen stimme dumpf dröhnen zischen radio podcast headset vorlage probe aufnehmen", SOUND),
    ("Klänge", "ton sound töne signalton piepen schema hinweis meldung aus still stumm windows systemklänge anhören", TONES),
    ("Startton", "klang sound einschalten hochfahren perlen auftauchen musik", TONES),
    ("Alle gleich laut", "ton audio gespräch stimmen kompressor discord teams anruf leise laut", SOUND),
    ("Scharfe S-Laute dämpfen", "ton audio gespräch de-esser zischen stimme", SOUND),
    ("Schritte und leise Geräusche anheben", "ton audio spiel gaming hören", SOUND),
    ("Laute Knalle abfangen", "ton audio spiel gaming explosion limiter ohren", SOUND),
    ("Bildschirm ausschalten", "energie strom sparen aus zeit minuten dunkel ruhezustand schlafen standby video akku", ENERGY),
    ("Automatisch sperren", "energie sperrbildschirm zeit minuten kennwort abwesend", ENERGY),
    ("Ein-/Aus-Taste", "energie knopf gehäuse ausschalten herunterfahren drücken power", ENERGY),
];
/// Was zu allen Wörtern passt, zuerst Treffer im Namen. `None`, wenn nichts dasteht
pub fn find(text: &str) -> Option<Vec<usize>> {
    let text = text.to_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let mut found: Vec<(bool, usize)> = TOPICS.iter().enumerate().filter_map(|(i, (topic, more, page))| {
        let topic = topic.to_lowercase();
        let all: String = format!("{topic} {more} {} {}", name(*page), name(owner(*page))).to_lowercase();
        words.iter().all(|word| all.contains(word)).then(|| (!words.iter().all(|word| topic.contains(word)), i))
    }).collect();
    found.sort();
    Some(found.into_iter().map(|one| one.1).collect())
}
/// Bereich zu einer Adresse. Unbekannte öffnen nur das Fenster.
pub fn page(address: &str) -> Option<usize> {
    // So heißt die Seite in der Systemsteuerung von Windows.
    if address.rsplit('\\').next().is_some_and(|file| file.eq_ignore_ascii_case("ncpa.cpl")) {
        return Some(ADAPTERS);
    }
    let (scheme, name) = address.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("ms-settings") {
        return None;
    }
    let name = name.split(['?', '&', '/']).next().unwrap_or("").to_ascii_lowercase();
    // So nennt `web::tell` dem Startmenü jede Seite.
    if let Some(number) = name.strip_prefix("nyu-") {
        return number.parse().ok().filter(|page| (0..crate::PAGES.len()).contains(page) || (crate::SUB..crate::SUB + crate::SUBS.len()).contains(page));
    }
    // Das erste, das passt, gilt.
    const NAMES: [(&str, usize); 46] = [("vorlagen", MODELS), ("privacy-microphone", MICROPHONE), ("sounds", TONES), ("sound", SOUND), ("keyboard-shortcuts", KEYMAP), ("keyboard", KEYS), ("typing", KEYS), ("regionlanguage", KEYS), ("agents", AGENTS), ("virenschutz-ordner", GUARDED), ("virenschutz-quarantaene", KEPT), ("virenschutz-verlauf", FINDS), ("personalization-background", PICTURE), ("personalization-colors", TINTS), ("personalization-start", MOTION),
        ("easeofaccess-visualeffects", MOTION), ("easeofaccess", ACCESS), ("console", CONSOLE), ("personalization", LOOK), ("colors", TINTS), ("themes", LOOK), ("storage", STORAGE), ("savelocations", PLACES), ("disksandvolumes", STORAGE),
        ("datausage", TRAFFIC), ("network-ethernet", ADAPTERS), ("network", NETWORK), ("windowsdefender", SHIELD), ("dateandtime", CLOCK), ("about", ABOUT), ("deviceinfo", ABOUT), ("display", SCREEN),
        ("screenrotation", SCREEN), ("system", ABOUT), ("defaultbrowser", BROWSER), ("defaultapps", KINDS),
        ("lockscreen", LOCK), ("signinoptions", SIGNIN), ("yourinfo", ACCOUNT), ("privacy", SAFETY), ("clipboard", SAFETY), ("powersleep", ENERGY), ("taskbar", BAR), ("notifications", NEWS), ("quiethours", NEWS), ("search", WEB)];
    NAMES.iter().find(|(start, _)| name.starts_with(start)).map(|one| one.1)
}
