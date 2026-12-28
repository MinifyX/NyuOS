# Übergabe

Stand 27.12.2026. Netzwerkfrage, PIN mit Bestätigungskarte (E1), Agentenraum (A1), der Netzwerkadapter für IPv4 und der Geräte-Manager sind fertig, ebenso 36 Tastaturlayouts mit Erkennung (T1) und die Tastenkürzel samt Vorlagen für Windows und macOS (T2).
Der Plan steht in [PLAN.md](PLAN.md), hier steht nur, wo gerade was liegt und wie es weitergeht.

## Wo was liegt

Der gültige Stand ist `main`. Der Verlauf vor dem ersten Commit und alte Zwischenstände liegen in einem privaten Archiv.

Der letzte volle Testlauf (28.12., `VMS=2`, mit 36 Layouts und globalen Tastenkürzeln): **88 von 88**. `ps2maus` braucht auch allein rund 55 Sekunden, da ist wenig Luft. Testkerne sind ausgerichtet (`run.py`, `aligned`): Liegt eine viel benutzte Schleife oder Funktion über einer Seitengrenze, ist QEMU dort mehrfach langsamer, und Tests reißen zufällig die Zeitgrenze. Die Zeitgrenze von 60 Sekunden ist knapp, vor allem bei `normal`, `fruehtippen`, `usb` und den Netztests. Läuft dort noch anderes, reißen einzelne nur daran, deshalb nicht mehr als `VMS=2`. Offen: `dateien-32` blieb einmal nach den Eigenschaften stehen (20 Sekunden für `pruefung dateimanager`, normal sind etwa 15). In 60 Wiederholungen kam das nicht wieder. Seitdem meldet der Test auch, wann die Vorschau fertig ist.

## Als Nächstes

### 1. Tastaturlayouts mit Erkennung (T1, freigegeben)

Entwurf: `tastatur.png`, Plan in PLAN.md, Abschnitt 12, „Tastatur“. Fertig sind Tottasten, 36 Layouts mit lateinischer Schrift (`nt/src/keyboard/tables.rs`, erzeugt von `nt/layouts.py`) samt Suche, das Layout je Tastatur (`kernel/src/layouts.rs`), die Seiten in den Einstellungen (`windows/einstellungen/src/keys.rs`), der Wechsel mit Starttaste+Leertaste und die Erkennung (`detect.rs`, `guess.rs`, die Mitteilung in `kernel/src/desktop/notice.rs`). Es fehlen andere Schriften (Kyrillisch, Griechisch), Brasilien und eigene Layouts für Apple-Tastaturen.

Vom Entwurf `geraete-adapter.png` ist noch etwas offen. Der Geräte-Manager (`windows/admincenter/src/devices.rs`, `kernel/src/devices.rs`) schaltet bisher nur Netzwerkkarte, USB-Tastatur und USB-Maus aus, und USB-Geräte heißen nur nach ihrer Art. Treiber kommen mit X3. Beim Netzwerkadapter ist die eigene IPv4-Adresse gebaut (Einstellungen, „Netzwerk“, „Adapter“, oder `ncpa.cpl`). Es fehlen IPv6, weitere Adressen und Gateways je Adapter und virtuelle Adapter (`mehrere-ips.png`).

### 2. Tastenkürzel (T2, freigegeben)

Entwürfe: `tastenkuerzel.png` und `tastenkuerzel-vorlagen.png`. Fertig sind die Tabelle (`nt/src/shortcut.rs`), das Speichern je Benutzer (`kernel/src/desktop/shortcuts.rs`, Datei `C:\Windows\Kuerzel.txt`), die Seite (`windows/einstellungen/src/keymap.rs`) und die Fenster zum Umlegen und Belegen (`rebind.rs`). Wer ein Kürzel in einem Text nennt, holt es mit `client::shortcuts::text`. Geprüft wird das mit `kuerzel`. Ungeprüft ist eine Verknüpfung (`.lnk`) auf einer Taste, im Testabbild gibt es keine. Kürzel, die nur in „Dateien“, im Systemmonitor oder in den Einstellungen gelten, haben ein Bit für das Programm (`IN_FILES` und so weiter), die Programme fragen sie mit `gui::pressed` ab.

Die Vorlagen (`Template` in `nt/src/shortcut.rs`, Seite `template.rs`) prüft `vorlage`. Bei macOS setzt `Desktop::command_key` ⌘ mit einer Taste in Strg um, wenn das System sie nicht selbst braucht. Feste Texte wie „Strg+C“ gehen durch `client::shortcuts::fixed`. In der Konsole markiert die Maus (`desktop/mark.rs`), dort kopiert ⌘C nur Markiertes und bricht nie ab. Ungeprüft ist eine echte Apple-Tastatur. `RegisterHotKey` steht in `kernel/src/desktop/hotkeys.rs`. „Ausführen“ (`desktop/run.rs`) löst bekannte Namen selbst auf, auf dem Datenträger sieht `shell/run.rs` in einem eigenen Thread nach. Ob etwas aus einem Browser kopiert wurde, erkennt `clipboard.rs` nur am Programmnamen. Es fehlen die Kürzel der Programme auf der Seite, die Frage bei der Einrichtung und das Abschalten für Fernzugriff und VM.

### 3. Danach

Chrome und Firefox fertig (PLAN 9.2), Wines Tests für ntdll, kernelbase und user32, Lücken nach Häufigkeit schließen, eine
Wine-Bibliothek zur Probe. Reihenfolge und Einzelheiten in PLAN.md.

## Freigegeben, noch nicht gebaut

- Programmübersicht wie `appwiz.cpl` mit restlosem Entfernen und den eigenen Logos der Programme (`programme.png`), Schritte R1 und R2. Plan in PLAN.md, Abschnitt 15, „Restlos entfernen und Programmübersicht“
- Startseite in „Dateien“: Laufwerke, zuletzt Benutztes und Favoriten sind gebaut (`windows/dateien/src/start.rs`). Ebenso die Warnung bei wenig Platz (`kernel/src/shell/space.rs`) und das Aufräumen (`windows/speicherplatz/src/clean.rs`). Es fehlen NAS, USB, Abbilder, die Suche an allen Orten und Mello (`dateien-start.png`), dazu die freigegebenen Symbole für Laufwerke (`laufwerk-symbole.png`). Plan in PLAN.md, Abschnitt 12, „Startseite im Dateimanager“
- Btrfs als Dateisystem mit eigenem Treiber, dazu NTFS lesen und schreiben, Schritte 8.2b und 8.2c, ohne Entwurf. Plan in PLAN.md, Abschnitt 16, „Btrfs als Dateisystem“
- Datenträger und Abbilder (`datentraeger-abbilder.png`)
- Startmanager und Rettungssystem (`start-rettung.png`)
- Mello, die Assistentin in der Suche (`mello.png` und `mello-wellen.html`, Schritte M1 bis M4 in PLAN.md). M1 braucht noch A2, A1 ist gebaut. Offen ist nur das Modell für „Hey Mello“ aus Home Assistant
- Berechtigungen für Mello, jede einzeln schaltbar, mit Voreinstellungen, für alle Programme (`mello-rechte.png`). Plan in PLAN.md, Abschnitt 14, „Berechtigungen für Mello“. Die Seite kommt mit M1, „Mithelfen“ und „Selbstständig“ mit M3
- Tastatur: Layouts mit Erkennung (`tastatur.png`) und Tastenkürzel mit der eigenen Tastatur als Bild (`tastenkuerzel.png`), Schritte T1 und T2. Plan in PLAN.md, Abschnitt 12, „Tastatur“
- Anmelden mit Finger, Gesicht und FIDO2-Schlüssel samt Immurok IK-1 (`anmelden-arten.png`, `bestaetigen.png`), Schritte E2 bis E6. E1, also PIN und gemeinsame Karte, ist gebaut. Plan in PLAN.md, Abschnitt 12, „Anmelden und Bestätigen ohne Kennwort“
- Spielmodus (`spielmodus.png`): bremst oder pausiert beim Spielen den Hintergrund, Schritte S1 und S2. Plan in PLAN.md, Abschnitt 12, „Spielmodus“
- Handy als Kamera wie am Mac, für iPhone und Android (`kamera.png`), Schritte H1 bis H3. Plan in PLAN.md, Abschnitt 12, „Handy als Kamera“
- Standardordner für Spiele (`spieleordner.png`): einmal festlegen, NyuOS richtet Steam, Epic und andere Launcher darauf ein, Schritt G1. Plan in PLAN.md, Abschnitt 12, „Standardordner für Spiele“
- Text in Bildern und Scans (`texterkennung.png`): „Text kopieren“ per Rechtsklick und Finden über die Suche, Schritte O1 und O2. Plan in PLAN.md, Abschnitt 13
- Monitorfarben abgleichen, auch mit dem Handy (`farben.png`), Schritte F1 bis F4. Plan in PLAN.md, Abschnitt 12, „Monitorfarben abgleichen“
- NyuOS-App für iPhone und Android (`app.png`), mit mehreren PCs und Handy am PC, Schritte N1 bis N4, trägt auch F4, H2 und P4. Plan in PLAN.md, Abschnitt 12, „NyuOS-App“
- Fotos-App mit Mediathek und automatischem Abgleich für PC, NAS, Immich, Synology, iCloud und weitere, dazu „Platz schaffen“, Suche mit Mello, Personen, offene Schnittstelle und eine Fassung für Windows (`fotos.png`), Schritte P1 bis P8. Plan in PLAN.md, Abschnitt 12, „Fotos: Mediathek und Abgleich“. P1 ist gebaut, in NyuPhotos auch mit WebP, AVIF und TIFF (in NyuOS noch die ältere Fassung, nicht mehr ändern), Voreinstellung für neue Quellen ist „Sichern“
- Bilder aus „Fotos“ in jedem Programm auswählen, auch von Immich (`bilder-auswahl.png`), Schritt P9. Plan in PLAN.md, Abschnitt 12, „Bilder aus Fotos auswählen“
- „Nachrichten“, alle Messenger in einer App (`nachrichten.png`), Schritte C1 bis C6 samt offener Schnittstelle. Teams mit Firmen- oder Schulkonto kommt in die gemeinsame Liste, Discord ist nicht dabei (Mini, 26.12.2026). WhatsApp auf beiden Wegen (Mini, 26.12.2026): ab Werk WhatsApp Web, auf Wunsch mit Warnung der inoffizielle Zugang. Plan in PLAN.md, Abschnitt 12, „Nachrichten“
- Größe nach Zoll, überall gleich groß (`bildschirm-zoll.png`), ist gebaut. Die Maus nach Zentimetern fehlt noch. Plan in PLAN.md, Abschnitt 12, „Mehrere Bildschirme“
- Bildschirme mit dem Handy erkennen, mit und ohne App (`bildschirm-foto.png`), Schritte L1 und L2. Plan in PLAN.md, Abschnitt 12, „Bildschirme mit dem Handy erkennen“. Probe mit künstlichen Fotos: `werkzeuge/bildschirm-foto.py`
- Teilen mit Geräten in der Nähe, wie AirDrop (`teilen.png`), und mit Kollegen im Firmennetz (`teilen-kollegen.png`), Schritte D1 bis D5. Plan in PLAN.md, Abschnitt 12, „Teilen“
- Neuer Aufbau von nyuos.de, online seit 26.12.2026: Startseite mit echten Bildern, dazu `was-laeuft/`, `downloads/` und `fragen/`. Kopf, Leiste und Fuß stehen nur in `web/hochladen.py`, ansehen lässt sich die Seite deshalb erst nach `python web/hochladen.py --nur-bauen` in `os/build/web`. Die Bilder darauf liegen unverkleinert in `uebergabe/webbilder/`, Stand 26.12.2026. Hochladen immer erst nach Minis Ja
- „Kontakte“, ein Adressbuch für Google, iCloud, Microsoft, CardDAV, FRITZ!Box und Handy, das Mail und „Nachrichten“ mitbenutzen (`kontakte.png`), Schritte K1 bis K4. Private und Firmenbücher bleiben getrennt, die FRITZ!Box bekommt nur ausgewählte Kontakte mit Name und Nummer. Profilbilder werden mit abgeglichen, wo der Dienst sie annimmt. Erkennt dieselbe Person in mehreren Konten und verbindet sie, Mello hilft beim Suchen und Anlegen. Plan in PLAN.md, Abschnitt 12, „Kontakte“
- „Mail“ mit Kalender und Kontaktansicht, Kern aus UwUMail (`mail.png`), Schritte B1 bis B3. Plan in PLAN.md, Abschnitt 12, „Mail und Kalender“. Die eigene App „Kontakte“ mit dem gemeinsamen Adressbuch entsteht in einem anderen Thread
- Mello in „Mail“ und Kalender samt einzelnen Rechten (`mail-mello.png`). Plan in PLAN.md, Abschnitt 12, „Mail und Kalender“
- Seite „Online-Konten“ für alle Apps, mit Telefonzugängen und Schaltern je Konto (`online-konten.png`). Plan in PLAN.md, Abschnitt 12, „Online-Konten“. Gebaut wird sie mit K1, der Speicher dahinter mit P2
- „Musik“ für Spotify, YouTube Music, Apple Music, Tidal, Deezer, eigene Dateien und eigenen Server, mit Home Assistant und Jam über alle Dienste (`musik.png`), dazu Songtexte, Rückblick und Mello (`musik-mello.png`), Schritte J1 bis J4. Von Mini am 26.12.2026 freigegeben. Gebaut wird in neuen Threads, J1 nach P2. Vor J3 kommt der Versuch unter Windows, wie genau sich die Dienste steuern lassen, dafür fehlt noch Minis Ja. Plan in PLAN.md, Abschnitt 12, „Musik“
- Bluetooth: Geräte koppeln, verbinden, entfernen, Liste im Kontrollzentrum (`bluetooth.png`), Schritte 6.12a und 6.12c. Freigegeben am 26.12.2026, Bau in neuen Threads. Plan in PLAN.md, Abschnitt 12, „Bluetooth“
- Drucker und Scanner: finden, hinzufügen, drucken, scannen (`drucker.png`), Schritte 6.10a bis 6.10c, alte Geräte mit Treiber später in 6.10d und 6.10e. Freigegeben am 26.12.2026, Bau in neuen Threads. Plan in PLAN.md, Abschnitt 12, „Drucken und Scannen“
- Dokumentenarchiv: die verbreiteten offenen Systeme, WebDAV, CMIS und eine offene Schnittstelle für alle übrigen, ablegen aus Scannen, Drucken, Dateien, Teilen und Mail, wiederfinden über die Suche (`dokumente.png`), Schritte U1 bis U3. Freigegeben am 26.12.2026, Bau in neuen Threads. Plan in PLAN.md, Abschnitt 12, „Dokumentenarchiv“
- Updates für System, Treiber und Programme (`updates.png`), Schritte X1 bis X4. Freigegeben am 26.12.2026, Bau in neuen Threads. Plan in PLAN.md, Abschnitt 12, „Updates für System, Treiber und Programme“
- Updates für viele PCs in Firmen (`updates-firma.png`, freigegeben am 26.12.2026), Schritte X5 und X6, nach Y1 und Y2. Plan in PLAN.md, Abschnitt 12, „Updates in Firmen“. Offen: wie lange ältere Fassungen Sicherheitsupdates bekommen, Vorschlag 12 Monate
- Sicherung auf NAS, Festplatte oder eigenen Server, mit älteren Ständen, ganzem PC und Anschluss für andere Backup-Programme, auch Synology Active Backup for Business (`sicherung.png`), Schritte Z1 bis Z3. Freigegeben am 26.12.2026, Bau in neuen Threads. Plan in PLAN.md, Abschnitt 12, „Sicherung“
- Infobereich neben der Uhr (`infobereich.png`), Schritte Q1 und Q2. Freigegeben am 26.12.2026, Bau nach dem Umzug des Repos. Plan in PLAN.md, Abschnitt 12, „Infobereich neben der Uhr“
- „Kennwörter“, eigener Tresor auf dem PC, Abgleich mit Vaultwarden, Bitwarden und UwULock nur auf Wunsch (`kennwoerter.png`), Schritte Q1 bis Q4. Freigegeben am 26.12.2026, gebaut wird erst nach dem Umzug des Repos. Repo und Setup heißen NyuPasswords (Mini, 26.12.2026). Plan in PLAN.md, Abschnitt 12, „Kennwörter“

## Gezeigt, noch nicht freigegeben

- „Telefon“, anrufen über Handy und mehrere VoIP-Zugänge (`telefon.png`), Schritte V1 bis V3. Freigegeben am 26.12.2026, Bau in neuen Threads. Plan in PLAN.md, Abschnitt 12, „Telefon“
- Ladeanzeigen mit einer Restzeit, die stimmt, für NyuOS und alle eigenen Apps (`ladeanzeigen.png`), Schritte Z1 bis Z3. Freigegeben am 26.12.2026, Bau nach dem Umzug des Repos in neuen Threads. Messung dazu: `uebergabe/werkzeuge/restzeit.py`. Plan in PLAN.md, Abschnitt 12, „Ladeanzeigen und Restzeit“

Alles in `uebergabe/entwuerfe/`. Die HTML-Dateien daneben sind die Quellen, einige Hintergründe darin kommen aus dem Repo NyuOS-Design.

## Regeln

- Neue Apps wie „Fotos“, „Musik“, „Kontakte“, „Mail“ und „Nachrichten“ gibt es auch einzeln für Windows (Mini, 26.12.2026). Was nur NyuOS kann, von Anfang an in eine getrennte Schicht. PLAN.md, Abschnitt 11, „Unsere Apps auch für Windows“. Jede App hat ein eigenes Repo (NyuPhotos, NyuMusic, NyuMail, NyuContacts, NyuMessages), der gemeinsame Unterbau wird mit `os/auszug/auszug.py` nach NyuKit ausgezogen und nur hier geändert. „Fotos“ ist schon umgezogen: `os/mediathek` und `os/windows/fotos` hier nicht mehr ändern, sondern in NyuPhotos
- Neues Aussehen erst als Bild zeigen und das Okay abwarten. Vorhandenes und Freigegebenes selbst bauen, testen, pushen und mergen
- NyuOS fügt sich ohne Umbau in bestehende Netze ein, gemischt mit Windows oder allein (Mini, 26.12.2026). Wer eine Einstellung baut, prüft, ob es dafür eine Windows-Richtlinie gibt, und wertet sie aus. PLAN.md, Abschnitt 17, „Einfügen in bestehende Netze“
- Fertiges immer committen, pushen und auf `main` bringen
- Vor `main` den vollen Testlauf. Nie einen Prüffall streichen oder eine Zeitgrenze lockern, sondern die Ursache suchen
- Die Webseite nyuos.de samt SEO, GEO (Auffindbarkeit in KI-Suchen), `web/llms.txt` und die README bleiben immer aktuell. Nach jeder Änderung Webseite (`python web/hochladen.py`, vorher `PYTHONIOENCODING=utf-8` und in `NYUOS_WEB_ZIEL` den SSH-Namen des Webservers setzen), `web/llms.txt` und README nachführen, Designänderungen auch in NyuOS-Design und UwUSuite-Design
- Kein geleakter Windows-Quellcode, keine DLLs von Windows zerlegen oder kopieren. Keine Schutzgrenze schwächen
- Kernel ohne fremde Crates. Große Randteile dürfen von Wine kommen, mit Lizenz, Quelle und Fassung in eigenem Ordner
- Fremde Programme, Browser und Wines Tests nur in der VM. Den EICAR-Text nie im Klartext ablegen
- In Beispielen nur reservierte Domains und Adressen
- Das Repo ist für alle gedacht. Deshalb nichts Privates hineinschreiben: keine Zugangsdaten, keine Namen von Rechnern oder Servern, keine Pfade mit Benutzernamen
- Commits auf Deutsch

## Schutz gegen Schlüssel

- Auf jedem Rechner einmal `python schutz/schutz.py einrichten`, nach jeder Änderung an `schutz/` oder `.gitleaks.toml` noch einmal. Nie `--no-verify`
- Er gilt in allen Repos unter `MinifyX`. Außerhalb von `MinifyX/Nyu…` stoppen nur Schlüssel und Kennwörter, private Begriffe und Mailadressen nicht
- Hooks in `.git/hooks` laufen nach dem Schutz weiter, außer `push-to-checkout`, `reference-transaction` und `post-index-change`. Hat ein Repo ein eigenes `core.hooksPath`, etwa durch husky, greift der Schutz dort nicht
- Bei einem Fund: herausnehmen. War der Schlüssel schon hochgeladen, zuerst zurückziehen und neu erzeugen. Fehlalarme eng in `.gitleaks.toml` ausnehmen, eine Regel und eine Datei
- Vor dem Veröffentlichen `python schutz/schutz.py alles`. `python schutz/probe.py` prüft den Schutz selbst
- `.gitleaks.toml` und `.github/workflows/schutz.yml` liegen auch in NyuOS-Design, Änderungen dort nachziehen. Neue App-Repos bekommen sie über `os/auszug/auszug.py`

## Bauen und testen

Im Ordner `os`:

- `python run.py` startet die VM, `python run.py --test` den vollen Lauf (88 Tests, etwa 10 Minuten), `python run.py --test NAME …` einzelne
- Währenddessen nichts übersetzen und keinen Code in diesem Ordner ändern, sonst reißen Zeitgrenzen
- `python -X utf8 probe.py --unsichtbar …` macht Bilder aus der VM, die Schritte stehen am Anfang der Datei
- Tests der Kiste `netz`: `RUSTFLAGS="" cargo test --manifest-path netz/Cargo.toml --target x86_64-pc-windows-msvc --config 'target.x86_64-pc-windows-msvc.linker="link"'`
- Protokolle: `build/test/NAME/serial.log`

`uebergabe/werkzeuge/` enthält die Hilfsskripte der letzten Sitzung. Sie erwarten `$TMP/ich/` und die Arbeitskopien auf einem Windows-PC,
anderswo müssen die Pfade angepasst werden. `reg.sh TESTS…` baut und testet, `voll.sh KOPIE` macht den vollen Lauf, `oft.sh KOPIE MAL TESTS…`
wiederholt Tests unter Last, `modul.sh KOPIE MODUL` vergleicht ein Prüfmodul mit echtem Windows, `bild.sh NAME HÖHE` zeichnet Entwürfe.

Nur auf dem PC und nicht im Repo: die Testprogramme in `os/eigene` (Chrome, Firefox, Wines Tests) und die Bilder in `os/build/sammelliste`.
Die Arbeitskopien liegen im Temp-Ordner. Verschwinden sie, geht nichts verloren, die Zweige sind alle auf GitHub.

## Noch zu sagen oder zu prüfen

- Frage zur Taskleiste im Editor: Sie bleibt in den Einstellungen, weil sich die echte Leiste sofort mitändert. Einziger Vorteil im Editor wäre, dass ein gespeichertes Aussehen sie mitnimmt
- Startmenü ohne Hilfsprogramme: mit nachgestellten Ordnern geprüft, noch nicht mit einem echten Firefox. Beim nächsten Abbild nachsehen, ob unter „Weitere“ nur noch richtige Programme stehen
- Firefox: Der Willkommensdialog stimmt Mozillas Nutzungsbedingungen zu, das klickt Mini selbst
- Virenschutz: braucht eine Quelle für Signaturen, die Bedingungen von ClamAV sind zu klären. Bis dahin fehlt „Aktualisieren“
- Ohne Entwurf gebaut und Mini zu zeigen: Symbol des Admin Centers, Karten der Suche, Kacheln „Pille“ und „Weniger Bewegung“, Texte der Virenschutz-Karten zu Dauerlast und Netz, in den Einstellungen unter „Netzwerk“ das Trennen und die Art des Netzes
- NyuOS-Design und UwUSuite-Design hinken nach: Pille, Kontrollzentrum, Mitteilungen, Admin Center, Editor, Suche, Bildschirm, Standardorte, Netzwerkverlauf, Netzwerkfrage, Virenschutz, Leistenhöhe
- Zugesagte Entwürfe: Medienprogramm, Farben und Schriftstufen
