# Apps

Diese Seite erklärt, wie die mitgelieferten Programme gebaut sind und wo ihr Code liegt. Wie man sie bedient, steht unter [Bedienung](Bedienung.md).

## Normale Windows-Programme

Alle Apps sind `.exe`-Dateien und benutzen dieselben Bibliotheken wie fremde Software. Fehlt dort etwas, merken es die eigenen Apps also auch.

| App | Code |
|---|---|
| Dateien | `os/windows/dateien`, Kern in `os/ordner` |
| Fotos | `os/windows/fotos`, Kern in `os/mediathek` |
| Einstellungen | `os/windows/einstellungen` |
| „Uhr“ | `os/windows/uhr`, Ansicht in `os/zifferblatt`, gerechnet wird in `os/uhrwerk`. Timer und Wecker laufen im Kernel (`kernel/src/alarm.rs`), die Zeiterfassung auch (`kernel/src/times.rs`) |
| Wohlbefinden | Zweites Programm in `os/windows/uhr`, Ansicht in `os/zifferblatt/src/care.rs`, die Regeln in `os/uhrwerk/src/care.rs`. Hingesehen wird im Kernel (`kernel/src/care.rs`), die Karten zeichnet der Schreibtisch (`kernel/src/desktop/care.rs`) |
| „Klang bearbeiten“ | Drittes Programm in `os/windows/uhr`, Ansicht in `os/zifferblatt/src/sound.rs`. Suchen, zuschneiden und säubern macht `os/klangwerk`. In die Schemas trägt es „Einstellungen“ ein (`/klang`) |
| Editor | `os/windows/editor`, Ansicht und Bedienung in `os/schreibblatt`. Den Text und das Rückgängigmachen hält `os/schreibwerk`, die Suche mit Bausteinen macht `os/muster`, immer in linearer Zeit. Fenster, Dateien, Zwischenablage und Drucken kommen aus `os/windows/rahmen`, darauf bauen auch die nächsten Programme auf. Ungespeichertes liegt in `%LOCALAPPDATA%\NyuOS\Editor` |
| Rechner | `os/windows/rechner`, Ansicht und Bedienung in `os/rechenblatt`. Gerechnet wird in `os/rechenwerk` mit Brüchen beliebiger Länge, darum ist 0,1 + 0,2 genau 0,3. Die Lohnsteuer folgt dem amtlichen Ablaufplan. Knöpfe, Felder und Menüs für alle eigenen Programme liegen in `os/blatt`. Merkzettel, Verlauf und die letzten Kurse stehen in `%LOCALAPPDATA%\NyuOS\Rechner` |
| Bildschirmfoto | `os/windows/bildschirmfoto`, Ansicht, Werkzeuge und PNG in `os/bildblatt`. Das Bild vom Bildschirm macht der Kernel (`os/kernel/src/desktop/capture.rs`) schon beim Druck auf die Taste, darum sind offene Menüs mit drauf. Bekommen darf es nur dieses eine Programm. Fenster, die sich schützen, sind auf der Aufnahme schwarz oder fehlen |
| Bildgröße | `os/windows/bildgroesse`, Ansicht in `os/groessenblatt`, Rechnung und Dateien in `os/groesse`. Verkleinert wird in linearem Licht, damit feine helle Linien nicht dunkler werden. Beim Vergrößern mit „Scharf“ folgt die Rechnung den Kanten. Alle Prozessoren helfen mit. Farbprofil, Auflösung und auf Wunsch die Aufnahmedaten ziehen in die neue Datei um |
| Malen | `os/windows/malen`, auch als `mspaint`. Pinsel, Ebenen, Dateien und Ansicht in `os/malblatt`. Bilder mit Ebenen liegen in OpenRaster (`.ora`), das lesen auch Krita und GIMP. Alle Pinsel sind selbst gemacht |
| Player | `os/windows/player`, Ansicht, Mediathek und die Bilder zur Musik in `os/klangblatt`. MP3, FLAC, WAV, Ogg Vorbis und Opus liest `os/tonleser`, alles selbst geschrieben. Der Ton läuft in einem eigenen Thread, Lieder gehen ohne Pause ineinander über. Mediathek und Warteschlange liegen in `%LOCALAPPDATA%\NyuOS\Player` |
| Ideen | `os/windows/ideen`, Flächen, „Heute“, Eingang, Glücksrad und das Feld zum Festhalten in `os/ideenblatt`. Jede Fläche ist eine Markdown-Datei unter „Dokumente\Ideen“, Bilder und Dateien liegen in Ordnern daneben. Wer sie in einem anderen Programm ändert, sieht das nach einer Sekunde auch hier. Gelöschte Flächen gehen in den Papierkorb |
| Automationen | `os/windows/automationen`, die Fläche mit den Bausteinen in `os/ablaufblatt`, das Format und der Ablauf eines Laufs in `os/ablauf`. Jede Automation ist eine Textdatei (`.ablauf`) in `%LOCALAPPDATA%\NyuOS\Automationen`. Daneben liegt, was sie darf und wie der letzte Lauf ausging. Eingeschaltete stehen in der Aufgabenplanung und starten dort mit `/lauf NAME`. Auf neue Dateien, Datenträger und Programme wartet dasselbe Programm mit `/wache`, ohne Fenster und nur, solange es eine Automation braucht |
| Systemmonitor | `os/windows/monitor` |
| Admin Center | `os/windows/admincenter`. Die Seite „Firewall“ liegt in `os/regelblatt` und hat darin ein eigenes Fenster, die Regeln selbst stehen in `os/netz/src/filter.rs`. Genauso liegt „Aufgabenplaner“ in `os/aufgabenblatt`, gestartet werden die Aufgaben von `os/windows/dienste`. „Automationen“ liegt in `os/laufblatt` und lässt `Automationen.exe /schalte` umschalten und einplanen |
| Speicherplatz | `os/windows/speicherplatz` |
| Eingabezeile | `os/windows/cmd`, das Fenster mit den Tabs zeichnet der Kernel |
| `ssh` und `scp` | `os/windows/ssh`, Protokoll in `os/ssh` |
| `curl` | `os/windows/curl` |
| Kleine Befehle wie `find` und `sort` | `os/windows/werkzeuge`, ein Programm mit vielen Namen |

Der Kern einer App ist von Fenstern und Dateien getrennt. So lässt er sich ohne virtuelle Maschine testen.

## Vorsicht mit fremden Dateien

Bilder und Archive aus dem Internet können darauf aus sein, Fehler in Programmen auszunutzen. Deshalb liest die Fotos-App jedes Bild in einem eigenen Prozess mit wenigen Rechten. Dateien macht es beim Auspacken von Archiven genauso.

Baust du etwas, das fremde Formate liest, halte es ebenso.

## NyuKit

[NyuKit](https://github.com/MinifyX/NyuKit) ist der gemeinsame Unterbau der Apps. Damit laufen sie auf NyuOS und auf Windows.

| Crate | Aufgabe |
|---|---|
| `nt` | Konstanten und Strukturen |
| `grafik` | Zeichnen, Farben, Schrift |
| `bilder` | WebP und TIFF lesen |
| `ordner` | Pfade, Ordner, Archive |
| `restzeit` | Wie lange etwas noch dauert |
| `muster` | Suchen und Ersetzen mit Bausteinen wie `{Zahl}`, dazu reguläre Ausdrücke, die nie hängen bleiben |
| `schreibwerk` | Text bearbeiten: Rückgängig, Markierung, Zeichensätze, Zeilenenden, auch sehr große Dateien |
| `windows/base`, `windows/client` | Grundlage für Programme ohne Standardbibliothek |
| `windows/bridge` | Aufrufe für 64 und 32 Bit |
| `windows/gui` | Fenster |
| `windows/papierkorb` | Papierkorb |

**Die Heimat dieser Crates ist das NyuOS-Repo.** In NyuKit steht eine Kopie, die immer wieder erneuert wird. Änderungen direkt dort gingen beim nächsten Mal verloren. Eine App legt sich in ihrer `Cargo.toml` auf eine feste Marke von NyuKit fest, zum Beispiel `v1`, oder auf einen festen Commit. So ändert sich nichts unter ihr weg.

## NyuPhotos

[NyuPhotos](https://github.com/MinifyX/NyuPhotos) ist die Fotos-App mit eigenem Repo, für Windows 10 und 11. Auf Windows ist sie kaum getestet, und ein fertiges Setup gibt es noch nicht. So baust du sie mit Rust und NSIS (einem Programm, das Setups erstellt):

```sh
rustup target add x86_64-pc-windows-msvc
cargo build --release -p fotos --target x86_64-pc-windows-msvc
makensis -DFASSUNG=0.1.0 installer/setup.nsi
```

Das Setup liegt danach in `ausgabe`.

Bei NyuPhotos ist es umgekehrt wie bei NyuKit: Seit dem Umzug geht es im eigenen Repo weiter. Was im NyuOS-Repo unter `os/windows/fotos` und `os/mediathek` liegt, ist der ältere Stand. Geplant: NyuOS holt sich die Apps aus ihren Repos.

## Der Auszug

Den Umzug macht `os/auszug/auszug.py`. Es kopiert nur Dateien, die Git kennt. Der Verlauf kommt nicht mit. Die Befehle laufen im Ordner `os/auszug`.

```sh
# NyuKit erneuern
python auszug.py basis ZIEL

# Eine App umziehen, einmalig
python auszug.py app ZIEL --name NyuPhotos --programm fotos --version 0.1.0 --marke v1 mediathek windows/fotos
```

Dabei ändert sich auch die Lizenz: NyuKit bleibt bei `GPL-2.0-or-later`, weil derselbe Code im Kernel steckt. Die Apps stehen unter `GPL-3.0-or-later`.
