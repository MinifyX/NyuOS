<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="logo/schriftzug/nyuos-schriftzug-farbig-auf-dunkel.svg">
    <img src="logo/schriftzug/nyuos-schriftzug-farbig-auf-hell.svg" width="340" alt="NyuOS">
  </picture>
</p>

<p align="center">
  Ein eigenes Betriebssystem in Rust, das Windows-Programme ausführt.<br>
  Eigener Kernel, kein Linux, kein Tracking.
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="https://nyuos.de/">Webseite</a> · <a href="https://wiki.nyuos.de/">Wiki</a> · <a href="https://instagram.com/nyuos.de/">Instagram</a> · <a href="PLAN.md">Plan</a> · <a href="#starten">Starten</a> · <a href="#mitmachen">Mitmachen</a>
</p>

<p align="center">
  <img src="web/firefox.webp" width="860" alt="Firefox in einem Fenster von NyuOS, darin die Seite nyuos.de">
</p>

> **NyuOS ist mitten im Bau.** Es läuft in einer virtuellen Maschine. Auf echten PCs ist es noch kaum getestet und nichts für den Alltag.
>
> **Wie es weitergeht:** Der Code ist offen, und ich baue nebenbei weiter dran. Ich kann aber nicht versprechen, dass es immer so schnell vorangeht. Einen eigenen Kernel und ein OS zu haben, das Windows direkt kann und später auch Linux und so, find ich einfach geil. Ich hab nur so viele andere Projekte, dass mir dafür oft die Zeit fehlt, auch mit KI. Wenn du Bock hast, das zum Teil zu übernehmen, bin ich offen dafür: [nyuos@nyuos.de](mailto:nyuos@nyuos.de)

## Warum

Mich haben Programme genervt, also hab ich mir eigene gebaut. NyuOS ist dasselbe, nur gleich das ganze Betriebssystem. Ich will eins, auf dem alles läuft, egal für welches System es mal gebaut wurde, und das mir nicht hinterherspioniert.

## Was läuft

- **Windows-Programme**, unverändert, mit 64 und 32 Bit. Darunter Notepad++, 7-Zip mit seinem Dateimanager, PuTTY, Git mit der Git Bash, Visual Studio Code mit seinem Terminal und VLC, das Filme mit Ton spielt. Discord kommt bis zu seinem Startfenster, angemeldet hat sich dort noch niemand
- **Eine eigene Oberfläche** mit Fenstern, Taskleiste, Startmenü, Suche, Mitteilungen, Kontrollzentrum, eigenen Klängen und Einstellungen, scharf auf hochauflösenden Bildschirmen. Wer „Task-Manager“ oder „Paint“ sucht, landet beim passenden Programm von NyuOS
- **Hell, gedämpft oder dunkel**, von Hand, nach Uhrzeit oder nach dem Sonnenstand. Browser und Webseiten machen mit, und der Hintergrund blendet vom Bild für den Tag in das für den Abend
- **Bilder, die sich bewegen:** Mit Zauberstab, Pinsel und Füller malt man Effekte aufs Hintergrundbild und aufs Sperrbild. Das Wasser wogt, Schnee fällt, eine Linie leuchtet
- **Schrift aus aller Welt:** Griechisch, Kyrillisch, Chinesisch, Japanisch, Koreanisch und bunte Emojis, in der Oberfläche, in der Konsole und in Programmen. Arabisch, Hebräisch, Thai und Hindi fehlen noch
- **Mehrere Benutzer** mit Kennwort, eigenen Ordnern und Sperrbild, dazu sechs Übergänge zum Schreibtisch zur Wahl. Entsperren und Administratorrechte bestätigen geht auch mit einer PIN
- **Eigene Programme:** Dateimanager mit Startseite für Laufwerke, zuletzt Benutztes und Favoriten und mit Restzeit beim Kopieren, Tags, eigenen Vorlagen unter „Neu“ und Vorschau für Bilder, Markdown und Office-Dateien, Fotos, Editor mit Tabs zum Herausziehen, Suche aus Bausteinen und Vorschau für Markdown, Rechner mit Kurven, Einheiten, Währungen und Brutto-Netto, Bildschirmfoto mit Pfeilen, Nummern, Lineal und Schwärzen, Malen mit Pinseln, Ebenen und Symmetrie, Bildgröße zum Verkleinern und Vergrößern vieler Bilder auf einmal, Player für Musik mit Mediathek und Bildern im Takt, Spark als freie Fläche für Zettel, Aufgaben und Skizzen, Automationen für Abläufe, die von selbst laufen, Uhr mit Timer, Wecker, Stoppuhr, Weltzeit, Fokus und Zeiterfassung, Wohlbefinden mit Hilfe gegen endloses Scrollen, Speicherplatz mit Warnung und Aufräumen, Systemmonitor, Admin Center mit Geräte-Manager, Firewall und Aufgabenplaner sowie eine Eingabezeile mit `cmd.exe` und SSH
- **Dein Browser bleibt deiner:** Links gehen in dem Browser auf, den du gewählt hast, auch wenn ein Programm dafür Edge erzwingen will. Womit PDFs und andere Dateien aufgehen, bestimmst auch nur du. Ändern lässt sich beides nur in den Einstellungen und unter „Öffnen mit“
- **Eigene Klänge** für 50 Anlässe, vom Startton bis zum angesteckten USB-Stick. Jeder lässt sich tauschen, leiser stellen und ausschalten, auch gegen eine eigene Aufnahme
- **Netzwerk** mit IPv4, IPv6 und Firewall. Ein Programm kommt erst raus, wenn man es erlaubt, zu Hause und im Café auf Wunsch getrennt, und ein Verlauf zeigt, wie viel es mit wem überträgt. Eigene Regeln nach Port und Adresse gibt es im Admin Center. Die IPv4-Adresse kommt vom Router, oder man trägt sie selbst ein
- **Ordner auf dem NAS** oder einem anderen PC als Laufwerk, über SMB 2.1 bis 3.1.1, signiert oder verschlüsselt. Verbunden wird in „Dateien“ unter „Netzwerk“ oder in der Konsole mit `net use`
- **MSIX-Pakete:** Ein Doppelklick zeigt Hersteller und Rechte, erst danach wird installiert. Gewöhnliche Programme im Paket stehen danach im Startmenü und lassen sich dort mit einem Rechtsklick wieder entfernen
- **MSI-Pakete** lassen sich installieren, reparieren und wieder entfernen, auch mit den Fenstern aus dem Paket. Geprüft ist das bisher nur mit eigenen Paketen
- **Unerkannt unterwegs:** In fremden Netzen nimmt der PC eine zufällige Adresse und nennt seinen Namen nicht. Deutet etwas auf Mithören hin, meldet NyuOS es
- **Schutz:** Jedes Programm läuft für sich getrennt, dazu Rechte für Dateien, eine Sandbox und ein Virenschutz, der verschlüsselnde und sich ausbreitende Programme anhält. Signaturen für bekannte Schädlinge fehlen ihm noch
- **Mehrere Bildschirme**, frei anzuordnen. Fenster, Schrift und Symbole sind auf jedem gleich groß, auch wenn die Monitore verschieden groß sind. Die Diagonale erkennt NyuOS selbst, oder man trägt sie ein
- **Agentenraum für KI-Agenten:** Rechtsklick auf ein Programm, „Als KI-Agent öffnen“. Es kommt dann nur an die Ordner und Netzwerkziele, die man ihm gibt, bekommt nie Administratorrechte und lässt sich jederzeit stoppen. Das geht bisher nur mit Programmen für die Eingabezeile
- **Mehrere Prozessorkerne**, mehrere Laufwerke und die Grafikkarte der virtuellen Maschine

## Was fehlt

- Browser. Chrome, Brave, Firefox, Zen, Vivaldi und Opera lassen sich schon installieren. Firefox, Zen, Chrome, Brave, Opera und Vivaldi starten und zeigen Seiten aus dem Internet, auch Emojis. Videos laufen auch mit Ton, nur nicht überall: Instagram geht im Firefox noch nicht. Auch Edge lässt sich installieren und zeigt seine Startseite, mehr ist dort noch nicht geprüft. Alle zeichnen noch ohne Grafikkarte, und Erweiterungen sind nicht geprüft
- Andere Sprachen: Die Oberfläche gibt es bisher nur auf Deutsch. Geplant sind zuerst Englisch, Französisch, Spanisch, Portugiesisch, Japanisch und Chinesisch
- Verlässliche Installer, echte Drucker (als PDF sichern geht), WLAN und Bluetooth
- Für KI-Agenten: Fenster und ein eigener Bildschirm, ein Protokoll mit Zurückrollen und Schlüssel, die der Agent benutzt, ohne sie zu sehen. Node.js läuft inzwischen, Claude Code selbst ist noch nicht ausprobiert
- Umsteigen von Windows und vom Mac ist geplant: Beim Einrichten holt NyuOS deine Daten vom alten Rechner, von der angesteckten Festplatte oder übers eigene Netz, ohne Internet und ohne Konto. Für einen PC, auf dem schon Windows läuft, ist ein kleines Programm geplant, das NyuOS gleich daneben einrichtet
- Mehr beim Ton ist geplant: mehrere Kopfhörer und Boxen zugleich, mehrere Mikrofone zu einem gemischt, 3D-Ton über Kopfhörer, eine eigene Mischung für den Stream und ein Künstlermodus, der gar nichts am Ton ändert. Dazu Mischpulte wie das RØDECaster Pro II ohne Programm des Herstellers, Regler über MIDI und Stream Deck, ASIO mit wenig Verzögerung und Bluetooth-Kopfhörer, die auch im Gespräch gut klingen.
- Anmelden mit Fingerabdruck, Gesicht und FIDO2-Schlüssel ist geplant. Direkt nach dem Einschalten braucht es noch das Kennwort, die PIN gilt erst danach
- „Fotos“ kennt bisher nur Ordner auf dem PC mit JPEG und PNG. Abgleich mit NAS, Immich und weiteren Diensten, HEIC und andere Formate sind geplant, später die App auch für Windows und mit einer offenen Schnittstelle für andere Fotoserver
- Handy als Webcam, iPhone wie Android, mit und ohne App, ist geplant
- Anordnung der Monitore mit einem Handyfoto erkennen, mit und ohne App, ist geplant
- Scans, Ausdrucke und Anhänge in die eigene Dokumentenverwaltung legen und dort wiederfinden, mit Paperless-ngx, Papra, UwUDocs, Nextcloud und anderen offenen Systemen, dazu eine offene Schnittstelle für alle übrigen, ist geplant
- Ein Kennwort-Manager, der ohne Server auf dem eigenen PC läuft und sich auf Wunsch mit Vaultwarden, Bitwarden oder UwULock abgleicht, ist geplant
- Restzeiten beim Kopieren, Installieren und Aktualisieren, die näher an der Wirklichkeit liegen, überall mit derselben Anzeige, sind geplant
- Eine App für iPhone und Android zum Koppeln mit einem oder mehreren PCs ist geplant: Dateien schicken, Rückfragen am Handy bestätigen, Monitorfarben messen, Nachrichten und Anrufe am PC
- Eine App „Nachrichten“, die mehrere Messenger in einem Fenster zusammenführt, ist geplant, mit einer offenen Schnittstelle für weitere
- Eine App „Kontakte“, die Adressbücher aus Google, iCloud, Microsoft und anderen Diensten zusammenführt und abgleicht, ist geplant
- Eine Musik-App für Spotify, YouTube Music, Apple Music, Tidal, Deezer, eigene Dateien und eigene Musikserver ist geplant, mit Anschluss an Home Assistant, gemeinsamem Hören über mehrere Dienste, Songtexten zum Mitlesen und einem eigenen Rückblick
- Eine Mail-App mit Kalender auf dem Kern von UwUMail ist geplant
- Eine App „Telefon“ ist geplant: vom PC aus anrufen, über das eigene Handy oder mehrere frei benannte VoIP-Zugänge
- Eine Sicherung wie früher in Windows 7 ist geplant: zum Anklicken, was gesichert wird, gespeichert werden nur Änderungen, verschlüsselt auf NAS, Festplatte oder eigenen Server, mit älteren Ständen und Anschluss für offene Backup-Programme wie restic und Kopia. Auch Synology Active Backup for Business soll die gewählten Ordner abholen können
- Btrfs als Dateisystem statt FAT32 ist geplant: Dateien brauchen weniger Platz und überstehen einen Stromausfall. Vorhandene NTFS-Laufwerke sollen sich lesen und beschreiben lassen
- Die Apps Fotos, Musik, Kontakte, Mail und Nachrichten soll es auch einzeln für Windows geben, kostenlos und ohne NyuOS, als NyuPhotos, NyuMusic, NyuContacts, NyuMail und NyuMessages mit je einem eigenen Repo. Der Quelltext von [NyuPhotos](https://github.com/MinifyX/NyuPhotos) und dem gemeinsamen Unterbau [NyuKit](https://github.com/MinifyX/NyuKit) ist öffentlich, ein fertiges Setup zum Herunterladen gibt es noch nicht
- 3D-Grafik und damit Spiele
- Ein Platz für Anti-Cheat außerhalb des Kernels: Der Kernel schützt das Spiel und gibt Auskunft, das Anti-Cheat braucht keine Rechte wie ein Rootkit mehr. Hersteller müssen es daran anpassen. Geplant, noch nicht angefangen
- Die Installation auf echten PCs. Netzwerkkarten gehen dort bisher nur von Intel, Realtek und Broadcom sind geplant, dazu das WLAN von Broadcom, wie es etwa im Mac mini von 2014 steckt

Alle Programme werden nie laufen. Was eigene Treiber mitbringt oder sich auf Fehler in Windows verlässt, wird Probleme machen. Die ganze Liste mit Reihenfolge steht in [PLAN.md](PLAN.md).

## Mitmachen

Gerade baue ich NyuOS allein, nebenbei und ohne Garantie, wie schnell es geht. Ich hab ziemlich genau im Kopf, wie es werden soll.

- **Einen Teil übernehmen:** Wenn du darauf Bock hast, schreib mir an [nyuos@nyuos.de](mailto:nyuos@nyuos.de), dann schauen wir, was passt.
- **Pull Requests** ohne Absprache nehme ich noch nicht an.
- **Ideen und Fehler** gerne an [ideas@nyuos.de](mailto:ideas@nyuos.de).
- **Sicherheitslücken** bitte nicht öffentlich, sondern an [security@nyuos.de](mailto:security@nyuos.de).
- **Was Eigenes daraus bauen** darfst du jetzt schon, dafür ist die Lizenz da. Gibst du deine Fassung weiter, muss ihr Quelltext auch offen sein. Nenn sie dann bitte nicht NyuOS und nimm ein eigenes Logo.

Der Code entsteht mit KI: Fast alles schreibt Claude, ich entscheide, was gebaut wird und wie es aussieht. Ein Testlauf startet dafür rund 90 virtuelle Maschinen, viele Ergebnisse werden mit echtem Windows verglichen.

## Starten

Gebraucht werden Python 3, QEMU und Rust mit vier zusätzlichen Zielen:

```sh
rustup target add x86_64-unknown-none x86_64-unknown-uefi x86_64-pc-windows-msvc i686-pc-windows-msvc
cd os
python run.py          # mit Fenster starten
python run.py --iso    # build/nyuos.iso für echte PCs, zum Beispiel mit Ventoy
```

Unter Windows läuft NyuOS viel flüssiger, wenn das Feature „Windows-Hypervisor-Plattform“ an ist. `run.py` benutzt es dann von selbst. Unter macOS heißt der Befehl `python3`, QEMU kommt mit `brew install qemu`.

Eigene Windows-Programme zum Ausprobieren kommen in den Ordner `os/eigene`, sie liegen dann unter `C:\Programme`.

<details>
<summary>Eingabezeile, Dateien und Rechte</summary>

In der Eingabezeile geht es mit `cd` und `dir` durch die Ordner. `programme` zeigt, was man starten kann, ein Programm startet man mit seinem Namen. `hilfe` nennt alle Befehle. Mit `|` bekommt ein Programm die Ausgabe des vorigen: `dir | find "txt"`. `>` schreibt sie in eine Datei, `>>` ans Ende, und mit `<` liest ein Programm daraus. `2>` nimmt nur die Fehlermeldungen. Dahinter steckt eine eigene `cmd.exe`, Skripte mit `.bat` und `.cmd` laufen also auch.

Alles im Ordner `os/disk` landet beim nächsten Start auf Laufwerk C. Programme schreiben nur in den Ordner des angemeldeten Benutzers unter `Benutzer`. Beim nächsten Start bleiben die Ordner unter `Benutzer`, die Konten und installierte Programme erhalten. Die Dateien von NyuOS selbst werden erneuert. In der Eingabezeile zeigt `rechte PFAD`, wer was darf, und `admin BEFEHL` führt etwas mit den Rechten eines Administrators aus.

</details>

<details>
<summary>Testen</summary>

```sh
python run.py --test                      # alle Tests ohne Fenster
python run.py --test programme tastatur   # nur einzelne
python run.py --test --zeigen fenster     # zum Zuschauen
python probe.py "C:\Programme\hallo.exe" offen   # etwas ausprobieren, Schritte siehe probe.py
python messen.py                          # misst, wie flüssig Fenster und Menüs sind
```

</details>

## Schlüssel bleiben draußen

Einmal je Rechner, nach dem Klonen:

```sh
python schutz/schutz.py einrichten   # unter macOS und Linux python3
```

Danach sucht Git vor jedem Commit und jedem Push nach Schlüsseln, Kennwörtern und privaten Mailadressen, in allen Repos unter `MinifyX/Nyu…`. In den anderen Repos unter `MinifyX` halten nur Schlüssel und Kennwörter etwas auf. Vorhandene Hooks in `.git/hooks` laufen danach weiter, ein eigenes `core.hooksPath` im Repo schaltet den Schutz dort ab. Bei GitHub läuft dieselbe Suche für NyuOS noch einmal. Eigene Begriffe wie Rechnernamen kommen in `~/.nyu-schutz/privat.txt`, die Datei bleibt auf dem Rechner.

Hält der Schutz etwas an, nimm die Stelle aus dem Commit heraus. War ein Schlüssel schon hochgeladen, zieh ihn zuerst zurück und erzeuge einen neuen, Löschen allein reicht nicht. `--no-verify` ist nie die Lösung. Ein echter Fehlalarm bekommt eine enge Ausnahme in `.gitleaks.toml`.

## Aufbau

| Ordner | Inhalt |
|---|---|
| `os/boot`, `os/bootinfo` | UEFI-Startprogramm und was es dem Kernel übergibt |
| `os/kernel` | der Kernel, zurzeit noch mit Schreibtisch und Fenstern |
| `os/windows` | die Windows-Bibliotheken und die mitgelieferten Programme |
| `os/grafik`, `os/netz`, `os/krypto`, `os/konten`, `os/ssh` | Zeichnen, Netzwerk, Verschlüsselung, Benutzer und SSH |
| `os/bilder` | WebP und TIFF lesen, für die Apps |
| `os/nt` | Systemaufrufe und NT-Konstanten für Kernel und Programme |
| `os/programs`, `os/fremd` | Prüfprogramme für die Tests |
| `os/disk` | Inhalt von Laufwerk C |
| `os/run.py` | bauen, starten, testen |
| `schutz` | hält Schlüssel aus den Repos heraus |
| `docs` | die Doku für Nutzer und Entwickler, auch über den [Kernel](docs/Kernel.md) |
| `web`, `logo` | nyuos.de und das Logo |

## Lizenz

Der Code steht unter [GPL-2.0-or-later](LICENSE). Windows-Programme dürfen durch eine [Ausnahme](LICENSE-AUSNAHME.md) jede Lizenz haben. Was aus NyuOS selbst entsteht und weitergegeben wird, bleibt offen. Schriften, fremde Prüfprogramme und die Tastaturdaten von Unicode behalten ihre eigenen Lizenzen, sie stehen jeweils daneben. Der Leser für Opus folgt libopus (BSD-3-Clause). Alles zusammen steht unter [Fremde Teile](docs/Fremde-Teile.md).

NyuOS entsteht aus offizieller Dokumentation, eigenen Tests und freiem Code. Geleakter Windows-Quellcode wird weder benutzt noch angesehen, die Regeln dazu stehen in PLAN.md, Abschnitt 7. NyuOS gehört nicht zu Microsoft.
