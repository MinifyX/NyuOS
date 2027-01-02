# NyuOS: Eigenes Betriebssystem mit Windows-Kompatibilität

Wo die Arbeit gerade steht, sagt [UEBERGABE.md](UEBERGABE.md).

Status: 1 January 2027 · Stages 1 to 5 are done, 6 to 9 are under way at the same time (code in `os/`)

## 1. Ziel

Ein eigenes Betriebssystem, das nicht auf Linux basiert und

- die meisten Windows-Programme direkt installieren und ausführen kann,
- später auch Linux- und, soweit machbar, macOS-Programme ausführt,
- ohne Tracking und Bloatware auskommt,
- trotz Kompatibilität schnell bleibt.

**Leitsatz: modern im Kern, kompatibel nach außen.** Kernel und Treiber kennen nur aktuelle Technik. Altes wird in austauschbaren Schichten darüber übersetzt.

**Zweiter Leitsatz: Jeder richtet sich das System ein, wie er will.** Gute Voreinstellungen, sodass niemand etwas ändern muss, aber möglichst alles änderbar:

- Selten Gebrauchtes liegt unter „Erweitert“, damit die Einstellungen übersichtlich bleiben.
- Jeder Bereich lässt sich einzeln auf die Voreinstellung zurücksetzen.
- Alle Einstellungen lassen sich als Datei sichern und auf einen anderen PC übernehmen.
- **Zusatzfunktionen sind ab Werk aus** und werden bei der Installation bewusst angewählt (Abschnitt 15).
- System-Apps wie Explorer, Suche und Systemmonitor sind austauschbar.
- Grenze: Schutzfunktionen lassen sich nur bewusst und mit klarem Hinweis abschalten, nie durch ein Programm im Hintergrund.

### Nicht das Ziel

- 100 % aller Windows-Programme. Software, die sich auf Windows-Bugs oder undokumentiertes Verhalten verlässt, darf scheitern.
- Spiele mit Kernel-Anti-Cheat und Software, die ein echtes Windows verlangt. Valorant bleibt ein Wunschziel, das nur mit Riots Zustimmung erreichbar ist (Abschnitt 10).
- 16-Bit- und DOS-Programme, PCs ohne UEFI, 32-Bit-Prozessoren.
- DirectX 7 und älter (zumindest am Anfang).
- Laden von Windows-Treibern.

## 2. Festgelegt

| Thema | Entscheidung |
|---|---|
| Name | NyuOS, nach Nyu, der Katze aus der UwUSuite |
| Basis | Eigener Kernel, kein Linux, kein ReactOS-Fork |
| Lizenz | Open Source. Eigener Code unter GPLv2 oder neuer (`GPL-2.0-or-later`), dazu die Ausnahme für Programme in [LICENSE-AUSNAHME.md](LICENSE-AUSNAHME.md) (Mini, 26.12.2026), übernommener Code behält seine Lizenz. Für die Apps in eigenen Repos gilt Abschnitt 11, „Unsere Apps auch für Windows“ |
| Technik | Rust, 64-Bit-PCs (x86-64) mit UEFI, QEMU als Test-VM |
| Windows-Programme | Kernel bietet NT-Systemaufrufe, darüber eigene Bibliotheken in Rust. Große Randteile dürfen seit dem 25.12.2026 von Wine kommen, siehe „Weg zu möglichst allen Programmen“ in Abschnitt 6 |
| Linux-Programme | Später, über eine Schicht für Linux-Systemaufrufe (Prinzip WSL 1) |
| macOS-Programme | Ganz am Ende, experimentell |
| Bestehende Netze | NyuOS fügt sich ohne Umbau in vorhandene Firmennetze ein (Active Directory, Samba AD, LDAP). Richtlinien für Windows gelten auch für NyuOS. Gemischt mit Windows oder nur mit NyuOS, beides geht (Mini, 26.12.2026, Abschnitt 17, „Einfügen in bestehende Netze“) |
| Veröffentlichung | Zwei Pakete: NyuOS als ganzes System und der NyuOS-Kernel einzeln (Entscheidung vom 23.12.2026, Abschnitt 6) |
| Grafik | Vulkan als erste Grafikschnittstelle, Treiber aus Mesa |
| DirectX | Erst DXVK und vkd3d-proton, später optional eigene Umsetzung |

**Webseite:** Nach jeder fertigen Änderung am System wird auch nyuos.de angepasst (Was läuft, Was fehlt, Bilder) und mit `python web/hochladen.py` hochgeladen. Dazu gehört jedes Mal, und bei jedem Release, auch `web/llms.txt`: die Kurzfassung der Seite für KI-Programme.

**Versionen (Entscheidung von Mini, 29.12.2026):**

- **NyuOS** heißt nach Jahr und Monat, zum Beispiel „NyuOS 26.12“. Korrekturen hängen eine Stelle an: 26.12.1. Solange es nicht für den Alltag taugt, steht „Vorschau“ dahinter. Einen festen Takt gibt es nicht, die Nummer entsteht erst, wenn etwas fertig ist.
- **Build:** zählt bei jeder eingecheckten Änderung von selbst weiter und steht in den Einstellungen unter „Über dieses System“.
- **Teile** wie Kernel, Schreibtisch, Ton und die eigenen Programme haben eigene Versionen, zum Beispiel „Kernel 0.1.16“. Die ersten beiden Stellen setzen wir von Hand in `os/teile.txt`, die letzte ist der Build des Teils und zählt von selbst. Wann welche Stelle steigt:

  | Stelle | Beispiel | Steigt, wenn |
  |---|---|---|
  | hinten | 0.1.16 → 0.1.17 | irgendetwas am Teil eingecheckt wird. Das zählt von selbst und fängt nie wieder bei null an, auch nicht nach einem Sprung vorn. Fehler beheben, schneller machen und Aufräumen ändern nur diese Stelle |
  | Mitte | 0.1 → 0.2 | der Teil etwas Neues kann, das man merkt: eine fertige Zeile aus der Tabelle „Reihenfolge“ oder ein erfüllter Wunsch. Höchstens ein Schritt je Merge nach `main`, und erst mit grünen Tests. Nach 0.9 kommt 0.10, nicht von selbst 1.0 |
  | vorn, das erste Mal | 0.x → 1.0 | der Teil für jeden Tag taugt: Alles ist da, was für die erste Fassung geplant war, kein bekannter Fehler kostet Daten oder reißt das System mit, und Mini sagt Ja |
  | vorn, danach | 1.x → 2.0 | Altes nicht mehr passt, zum Beispiel ein Systemaufruf wegfällt oder alte Einstellungen nicht mehr gelten. Die Mitte fängt dann bei 0 an |

  Ändert ein Merge mehrere Teile, steigt jeder für sich. Die neue Nummer kommt in denselben Merge wie das Neue.
- **„Vorschau“** fällt weg, wenn Kernel, Schreibtisch, Netzwerk, Dateien und Windows-Bibliotheken alle 1.0 sind und NyuOS auf echten PCs läuft. Auch das entscheidet Mini.
- **Windows-Programme** sehen weiter 10.0.19045, sonst starten manche nicht. Auch die Dateiversionen der DLLs bleiben wie beim Vorbild.
- **Apps, die es einzeln gibt,** wie NyuPhotos, behalten eigene Versionen und Marken (`v0.1.0`).

## 3. Architektur

```
Windows-Programme    Linux-Programme    (macOS-Programme)
        |                   |                   |
Eigene Bibliotheken  Linux-Bibliotheken   macOS-Schicht
        |                   |                   |
  NT-Aufrufe          Linux-Aufrufe        macOS-Aufrufe
        +-------------------+-------------------+
                            |
                     Eigener Kernel
      Speicher, Prozesse, Threads, Dateien, Sicherheit
                            |
               Feste Treiber-Schnittstelle
                            |
                         Hardware
```

- **Keine Emulation:** Programme laufen direkt auf der CPU.
- **Ein gemeinsamer Kern:** Die Schichten für Windows, Linux und macOS bleiben dünn.
- **32-Bit-Windows-Programme** werden eingeplant, kommen aber nach den ersten 64-Bit-Programmen.

## 4. Grafik

```
DirectX 8-11 -> DXVK ----------+
DirectX 12   -> vkd3d-proton --+-> Vulkan (Mesa) --+
Vulkan-Programme --------------+                   +-> Grafiktreiber im Kernel -> GPU
DirectX -> eigene Umsetzung (später, optional) ----+
```

**Wichtigste Regel:** Der Kernel-Teil des Grafiktreibers ist nicht auf Vulkan zugeschnitten. Er verwaltet Grafikspeicher, nimmt Befehle an und synchronisiert. So kann ein eigenes DirectX später neben Vulkan laufen.

Weg zum eigenen DirectX:

1. DXVK und vkd3d-proton zum Laufen bringen.
2. DirectX als austauschbares Modul einbauen.
3. Messen, wo die Übersetzung wirklich bremst.
4. Nur dort eine eigene Umsetzung auf Mesa-Basis bauen, am ehesten für DirectX 11.
5. Pro Programm einschalten, wo sie nachweislich schneller ist. Sonst bleibt DXVK aktiv.

Einfache Fenster-Programme brauchen das alles nicht. Sie zeichnen über GDI (Wine und eigenes Fenstersystem).

## 5. Treiber

**Grundsatz (Wunsch vom 26.12.2026):** Gibt es für ein Gerät einen offenen Treiber oder einen offenen Standard, soll NyuOS es unterstützen, und zwar ab Werk. Das gilt für jede Geräteart, nicht nur für Drucker. Es ist das Ziel, kein Stand: Gebaut wird Schritt für Schritt nach der Tabelle.

- **Kein Suchen:** Treiber kommen mit dem System und seinen Updates. Niemand lädt sie von Herstellerseiten. NyuOS sucht selbst und holt fehlende Treiber nur aus der eigenen, signierten Quelle (Abschnitt 12, „Updates für System, Treiber und Programme“).
- **Offener Standard vor Einzeltreiber:** Ein Treiber für einen Standard deckt viele Geräte auf einmal ab. Danach kommen Treiber für einzelne Bausteine, die verbreitetsten zuerst.
- **Übernehmen vor neu schreiben,** wenn Herkunft und Lizenz passen (Abschnitt 7). Im Kernel muss der Code mit GPLv2 vereinbar sein. Was als eigener Prozess läuft, behält seine Lizenz.
- **Firmware** ist Code für das Gerät selbst, kein Treiber, und oft nicht offen. NyuOS liefert sie nur mit, wenn der Hersteller die Weitergabe erlaubt.
- **Grenze:** Für manche Geräte gibt es keinen offenen Treiber oder nur einen mit geschlossenem Zusatzteil. Dann nennt NyuOS das Gerät, sagt den Grund und zeigt, was trotzdem geht. Wo es genug öffentliche Unterlagen gibt, kommt ein eigener Treiber infrage.

| Gerät | Weg |
|---|---|
| VM-Geräte (VirtIO) | Eigene Treiber |
| Intel-Netzwerkkarten mit Kabel | Eigener Treiber nach den Datenblättern |
| SSD (NVMe, AHCI), USB, Tastatur, Maus | Eigene Treiber nach offenen Standards |
| Sound | Eigener Treiber für HD Audio, Sonderfälle später |
| Grafik | Zuerst Nvidia ab der RTX-20-Reihe (Mini, 1.1.2027), danach AMD und Intel. Wie, steht unter „RTX 2060 and 2070 first“ |
| Netzwerkkarten von Realtek und Broadcom mit Kabel | Eigene Treiber wie bei Intel, die Linux-Treiber als Vorlage (Schritt 8.4) |
| WLAN | Linux-Treiber portieren |
| Bluetooth | Eigener Treiber nach dem offenen Standard, über USB. Je Hersteller nur das Laden der Firmware. Der Rest läuft getrennt vom Kernel (Abschnitt 12, „Bluetooth“) |
| Drucker und Scanner | Aktuelle ohne Treiber über offene Verfahren (6.10b, 6.10c), ältere mit den offenen Treibern aus der Linux-Welt (6.10d) |
| Webcams | Eigener Treiber nach dem offenen Standard UVC (9.3) |
| Fingerabdruckleser | Je Chipfamilie ein Treiber, Vorbild libfprint (Abschnitt 12) |
| Alles andere, etwa Gamecontroller, Grafiktabletts, TV-Karten | Erst der offene Standard, sonst der Linux-Treiber als Vorlage. Noch ohne eigenen Schritt, die Reihenfolge richtet sich nach echten Geräten |

- Grafik und SSD laufen für das Tempo im Kernel.
- Unkritische Treiber laufen getrennt, damit ein Absturz nicht das System mitreißt.
- Reihenfolge: erst VM, dann ein fester Referenz-PC, dann mehr Hardware.

## 6. Etappen

| Nr. | Etappe | Fertig, wenn |
|---|---|---|
| 1 ✓ | Start | Kernel bootet in der VM und gibt Text aus |
| 2 ✓ | Grundsystem | Speicher, Prozesse, Threads und Dateisystem laufen |
| 3 ✓ | Erste `.exe` | Eine einfache, unveränderte 64-Bit-Konsolen-`.exe` läuft |
| 4 ✓ | Fenster | Ein Windows-Fenster reagiert auf Maus und Tastatur |
| 5 ✓ | Netzwerk und erste Programme | Netzwerk arbeitet vollständig im Hintergrund, Notepad++, 7-Zip und PuTTY sind benutzbar |
| 6 | Alltag | Mehrere Benutzer können sich anmelden, Systemmonitor und Dateimanager sind da, Installer und 32-Bit-Programme laufen, VLC spielt einen Film mit Ton, Drucken, WLAN und Bluetooth gehen |
| 7 | Werkzeuge für Entwickler | Git, Python und Node.js laufen in der Eingabezeile |
| 8 | Echte Hardware | NyuOS ist auf dem Referenz-PC installiert, behält alles nach dem Neustart und aktualisiert sich. Der Kernel ist einzeln erhältlich |
| 9 | Browser | Firefox, Chrome, Zen Browser, Brave und Opera laufen mit ihrer Sandbox, danach VS Code und Discord |
| 10 | 3D-Grafik | Ein DirectX-11-Programm läuft über DXVK auf echter GPU |
| 11 | Linux-Schicht | Einfache Linux-Programme laufen |
| 12 | Ausbau | Mehr Hardware, eigenes DirectX, macOS-Experimente |

**Status on 1 January 2027.** The stages no longer run one after the other. What is next is decided by the list of big gaps and the order of steps, not by these numbers. nyuos.de no longer shows them (Mini: „vielleicht gar nicht "weg in 12 etappen" sondern anders anzeigen? Einfach was jetzt schon geht und was noch kommt aber übersichtlich dargestellt?“). It shows topics instead, from `STATE` in `web/gestaltung.py`, which changes with every merge that moves something from "still to come" to "works now".

- **5 is done.** Small leftovers of RichEdit and `comctl32` stay open as step 5.3
- **6 is under way:** accounts, file manager, system monitor, 32-bit programs, sound and printing to PDF are there. A film plays in VLC with sound (Jan 2, 2027). Missing: reliable installers, real printers, Wi-Fi and Bluetooth
- **7 is under way:** Git, Git Bash and Node.js run in the console, Git Bash also in its window of its own (mintty). Missing: `npm`. Python is untested
- **8 is under way:** the kernel is available on its own. Installing on a real PC and updating are missing
- **9 is under way:** six browsers show pages and videos. VS Code opens with its terminal, Discord gets as far as its starting window. Missing: smooth everyday use, and Discord beyond that window
- **10 to 12** have not begun

- **Android-Apps (Frage vom 28.12.2026):** machbar, aber erst nach der Linux-Schicht. Apps brauchen Linux-Aufrufe, Binder und die ganze Android-Laufzeit darüber. Die Schicht selbst läuft bei uns im Kernel, wie die für Windows.

Danach oder nebenher kommen eine Server- und eine Home-Server-Version dazu, siehe Abschnitt 18.

### Wünsche vom 29.12.2026

Aus Minis Test in der VM. Reihenfolge von oben nach unten, Neues am Aussehen erst als Bild.

- **PIN immer, auch direkt nach dem Einschalten und Abmelden.** Nach dem Abmelden bleibt der Schutzschlüssel dafür bis zum Ausschalten im Kernel. Nach dem Einschalten kommt er mit TPM (E4) von dort. E4 bleibt an seinem Platz weiter hinten, das eilt nicht (Mini, 29.12.2026). Zum Testen fehlt noch ein TPM: QEMU für Windows kann keines nachbilden, unter Linux geht es mit `swtpm`. Dafür darf auf Minis Rechnern eine Testumgebung eingerichtet werden (Mini, 29.12.2026). Ohne TPM liegt er mit der PIN verschlossen auf dem Laufwerk, mit so viel Rechenarbeit wie vertretbar. Das steht einmal beim Einrichten dabei, denn auf einem kopierten Laufwerk lässt sich eine kurze PIN dann durchprobieren. Das Kennwort bleibt als zweiter Weg. Ändert die Regel in Abschnitt 12, „Anmelden und Bestätigen“
- **Startmenü-Ordner für alle Benutzer:** Fehlen sie, legen Installer wie der von Firefox keine Verknüpfung an. Bekannte Programme gelten nie als Helfer (in `claude/setup-programme`)
- **Konsole:** Meldungen des Kernels stehen in einem eigenen Protokoll und nicht mehr im ersten Tab (in `claude/setup-programme`)
- **Microsoft Store:** Der Store-Starter von Spotify ist ein .NET-Programm und braucht dazu Store-Pakete (MSIX, 6.8) und den Dienst dahinter. Ob der ohne echtes Windows antwortet, ist zu prüfen
- **Mehr Tiefe:** Einstellungen und „Mail“ nach Entwurf 2 vom 29.12.2026, Leiste aus Glas, Karten mit Schatten statt Linien, Farbe je Bereich, Speicher mit zwei Balken. Von Mini am 29.12.2026 freigegeben, die Regeln stehen in NyuOS-Design, „Fenster mit Tiefe“. Gebaut sind Einstellungen, Titelleiste, „Fotos“ und der Dialog zum Öffnen und Speichern
- **„Zuletzt benutzt“ ausschalten (gebaut am 30.12.2026):** ein Schalter auf der Startseite von „Dateien“ und unter „Datenschutz & Sicherheit“. Ist er aus, merkt sich NyuOS keine geöffneten Dateien mehr, leert die Liste und zeigt sie weder in „Dateien“ noch im Startmenü. Die Startseite zeigt dann nur Laufwerke und Favoriten. Ab Werk an
- **Cloud-Speicher und Abgleich in „Dateien“:** Neben Netzwerkordnern vom NAS (SMB) stehen links auch OneDrive, Google Drive, Dropbox, Nextcloud und WebDAV, später iCloud Drive. Angemeldet wird einmal unter „Online-Konten“ (K1).
  - **Zwei Stufen:** erst ansehen, öffnen, herunter- und hochladen. Danach Platzhalter, die erst beim Öffnen laden, mit „Immer offline“ und „Nur online“ je Ordner. Dieselben Platzhalter (`cldapi.dll`) brauchen auch die Programme der Anbieter
  - **Abgleich einrichten:** Rechtsklick auf einen Ordner, „Abgleichen mit …“, Ziel wählen (Cloud, NAS, USB-Laufwerk, anderer Ordner), dann „Nur sichern“ oder „In beide Richtungen“. Danach läuft es von selbst, ein Zeichen am Ordner zeigt den Stand. Alle Abgleiche stehen auch in den Einstellungen
  - **Schutz wie bei den Fotos:** Gelöscht wird nur über den Papierkorb, sehr viele Löschungen auf einmal halten an und fragen, bei zwei Änderungen bleiben beide Fassungen. In beide Richtungen erst mit dem Dateisystem aus 8.2
  - **Wege:** OneDrive, Google Drive und Dropbox über ihre offiziellen Schnittstellen, NyuOS muss dort als App angemeldet sein. Bei Google vorher klären, was die Prüfung für vollen Zugriff verlangt. iCloud Drive nur über Apples eigenes Programm wie bei P6, eine Schnittstelle für andere bietet Apple nicht an
  - **Reihenfolge:** SMB (vor P2), dann mit K1 Nextcloud und WebDAV, OneDrive, Google Drive und Dropbox, danach der Abgleich, iCloud Drive mit P6. Die Entwürfe für „Netzwerk“, „Verbinden“, „Cloud-Dienste“ und „Abgleichen mit …“ sind am 30.12.2026 freigegeben, „Netzwerk“ und „Verbinden“ werden zuerst gebaut
- **Namen für den PC vergeben:** in den Einstellungen unter „Über dieses System“ und beim Einrichten. Bisher ist der Name fest. Er gilt sofort für alles, was danach fragt: `GetComputerName`, `gethostname`, die Registry, `hostname`, die Umgebungsvariable `COMPUTERNAME` und DHCP, damit der Router ihn anzeigt. Erlaubt sind Buchstaben, Ziffern und Bindestrich, der kurze NetBIOS-Name hat höchstens 15 Zeichen. Ändern darf ihn nur ein Administrator
  - **In der Ersteinrichtung drei Wege:** automatisch (`NYUOS-` und eine kurze Nummer oder das Datum der Installation, empfohlen und vorausgewählt), ein Vorschlag wie „Workstation-Buero“, „Laptop“ oder „Wohnzimmer“, oder ein eigener Name. Ein Klick auf einen Vorschlag lässt ihn in das Eingabefeld fliegen, dort lässt er sich gleich ändern (Mini, 29.12.2026). Doppelte Namen im selben Netz meldet NyuOS und schlägt einen freien vor
- **Installieren mit Antwortdatei:** Der Installer für echte PCs läuft auf Wunsch ohne eine einzige Frage durch, wie bei Windows mit `autounattend.xml`.
  - Die Datei liegt auf dem USB-Stick oder wird im Installer ausgewählt. Darin stehen Sprache, Tastatur, Zeitzone, Laufwerk, PC-Name (auch als Muster mit Nummer oder Datum), Konten, Netz, Programme und Einstellungen. Was fehlt, fragt der Installer nach
  - Erstellen lässt sie sich am Ende einer Installation („Antworten speichern“), in den Einstellungen und mit einem eigenen kleinen Programm. Eigenes, lesbares Format, die wichtigsten Angaben aus `autounattend.xml` übernimmt es auch
  - **Schutz:** Bevor ein Laufwerk gelöscht wird, zählt nur ein eindeutiges Ziel (Seriennummer, Größe oder „einziges Laufwerk“), sonst fragt er. Kennwörter stehen nie im Klartext darin, sondern als Prüfwert oder werden beim ersten Anmelden vergeben
  - **Reihenfolge:** erst die Ersteinrichtung und der Installer, dann die Antwortdatei auf denselben Schritten. Jeder Schritt speichert dafür von Anfang an seine Antwort an einer Stelle
- **MSIX-Pakete vorgezogen (aus 6.8):** kommen nach Reglern und Darkmode, noch vor Office. Claude Setup, der Store und iCloud brauchen sie.
  1. Ein `.msix` oder `.msixbundle` doppelt anklicken: Unterschrift und Prüfsummen (`AppxSignature.p7x`, `AppxBlockMap.xml`) prüfen, Manifest lesen, Karte mit Name, Hersteller und Rechten zeigen, nach `C:\Programme\WindowsApps` auspacken, ins Startmenü eintragen, restlos entfernen
  2. Programme mit `runFullTrust` starten, so wie Claude: Paketkennung im Token, `GetCurrentPackageFullName` und Verwandte, `shell:AppsFolder`, eigene Protokolle und Dateiendungen
  3. `PackageManager` über WinRT, damit Installer Pakete selbst einrichten können. Daran scheitert Claude Setup heute (0x80040154). Dazu `Add-AppxPackage`, `.appinstaller` und Updates
  4. Eigene Dateien und Registry je Paket, Pakete im Container, danach der Store. Programme, die ganz auf UWP bauen, haben einen eigenen Strang
- **Unerkannt in fremden Netzen (ab Werk an):** In öffentlichen und unbekannten Netzen meldet sich NyuOS mit einer zufälligen MAC-Adresse und ohne den Namen des PCs, auch nicht in DHCP, mDNS, LLMNR oder NetBIOS. Bisher schickt NyuOS den Namen nirgends mit.
  - In privaten Netzen und Domänen gelten immer dieselbe, echte Adresse und der Name, damit feste IPs, Freigaben und der Router funktionieren
  - Die zufällige Adresse gehört zum Netz und wechselt dort täglich, aber nie mitten in einer Verbindung. Im WLAN steht das Netz vorher fest. Am Kabel beginnt ein unbekanntes Netz mit der zufälligen, erst nach „Privat“ wechselt NyuOS auf die echte
  - Je Netz einstellbar: Automatisch, Erkennbar, Unerkannt. Gleiches für die IPv6-Adressen
- **Hört jemand mit? (Teil von „Datenschutz & Sicherheit“)** NyuOS meldet, was auf Mitlauschen hindeutet, und was es möglich macht:
  - **Anzeichen:** Der Router hat plötzlich eine andere MAC-Adresse oder zwei Geräte antworten für ihn (ARP, bei IPv6 Neighbor Discovery), ein zweiter DHCP-Server, ein fremdes Zertifikat vor bekannten Seiten, ein neues Stammzertifikat, ein untergeschobener Proxy, ein WLAN mit bekanntem Namen und schwächerer Verschlüsselung
  - **Auf dem PC:** Programme, die Netzverkehr mitschneiden, und wer gerade Mikrofon, Kamera oder Bildschirm benutzt
  - **Möglich, aber kein Alarm:** offenes WLAN oder WEP, unverschlüsselte Verbindungen. Das steht ruhig beim Netz
  - **Ein eigener DNS-Server im privaten Netz ist kein Grund für eine Warnung** (Mini, 29.12.2026), auch nicht ohne DNS-Verschlüsselung und auch nicht, wenn er wie Pi-hole Namen sperrt. Beim Netz steht nur sachlich, welcher Server antwortet. Gemeldet wird erst, wenn er unerwartet wechselt
  - **Ehrlich bleiben:** Wer nur still mithört, ist nicht zu erkennen. NyuOS sagt kurz „Niemand hört mit“ (Mini, 30.12.2026), und klein darunter steht, dass stilles Mitlesen keine Spuren hinterlässt
- **UWP (parallel begonnen am 29.12.2026, eigene Sitzung):** Apps, die ganz auf Microsofts Universal Windows Platform bauen. Grundlage ist WinRT, das auch Browser, Benachrichtigungen, Mediensteuerung und MSIX brauchen. Reihenfolge und Stand stehen im eigenen Abschnitt, sobald die Bestandsaufnahme fertig ist
- **Entwürfe** zeigen immer die echten Symbole der Programme
- **Kontrollzentrum:** Ein Rechtsklick auf eine Kachel schaltet nichts, sondern öffnet ein Menü mit dem Weg in die passenden Einstellungen. Der Knopf für die Einstellungen bekommt ein Zahnrad und tauscht den Platz mit „Sperren“. „Weniger Bewegung“ und „Pille“ kommen dort weg, beide bleiben in den Einstellungen
- **Hängt ein Programm,** hilft das X trotzdem: NyuOS fragt, ob es beendet werden soll
- **Fehlende Schriftzeichen (gebaut am 30.12.2026 und 1.1.2027, Rest offen):** Noto Sans und Noto Sans CJK liegen in `C:\Windows\Fonts`, DirectWrite nimmt sie für alles, was die gewünschte Schrift nicht hat. Oberfläche, Konsole und `gdi32` haben Griechisch, Kyrillisch, Vietnamesisch, Kana und einfache Zeichen eingebaut (`grafik/schrift/mehr.py`). Chinesisch, Koreanisch und bunte Emojis lesen sie seit dem 1.1.2027 einzeln von der Platte (`grafik/src/far.rs`): der Kernel in einem eigenen Thread, Programme beim ersten Vorkommen. Die Breiten stehen fest, also rückt nichts nach. Offen: Arabisch, Hebräisch, Thai und Hindi (Schriften und Formen), Emojis aus mehreren Zeichen (Familien, Flaggen, Hautfarben) als ein Bild, Koreanisch aus einzelnen Teilen (Dateinamen vom Mac), bunt auch im Druck
- **PIN ohne Enter (gebaut, `kernel/src/desktop/lock.rs`):** Ein Schalter bei der PIN. Ist er an, legt sich ein bunter Ring um das Profilbild, auch schon bei vier Ziffern. Darunter bleibt ein Eingabefeld mit blinkendem Strich und einem Punkt je Ziffer, damit jeder sofort sieht, wo getippt wird. Ein Knopf darin öffnet Ziffern zum Anklicken (Mini, 29.12.2026). Der Ring füllt sich mit jedem Zeichen, das letzte macht ihn voll, und es geht von selbst weiter. Er springt nie, sondern gleitet mit Schwung weiter, auch wenn schnell getippt wird. Ein kleiner Kreis vorn am Ring kann die Zahl der Zeichen zeigen, der Schalter dafür ist ab Werk aus. Dafür merkt sich das Konto die Länge. Das Kennwort bleibt über „Stattdessen Kennwort“ erreichbar
- **Entwurf fürs Entsperren:** `entsperren-ausprobieren.html` in NyuOS-Design, samt richtigem und falschem Finger von Mini freigegeben am 29.12.2026
- **Convertibles und Tablets (Mini, 29.12.2026):** NyuOS soll auch auf Laptops gut gehen, die man umklappt oder von der Tastatur nimmt. Das stellt sich selbst um, abschalten geht:
  - **Erkennen:** ACPI meldet, ob umgeklappt oder die Tastatur ab ist. Windows-Programme fragen das mit `SM_CONVERTIBLESLATEMODE` ab und hören auf `WM_SETTINGCHANGE`. Eine angesteckte Tastatur oder Maus beendet den Modus
  - **Größere Ziele:** Was man antippt, ist dann mindestens 44 Punkte groß, auch die Fensterknöpfe. Nichts gibt es nur unter dem Mauszeiger, langes Drücken ist der Rechtsklick
  - **Tippen:** Bildschirmtastatur, sobald ein Feld den Fokus bekommt, das Feld rückt darüber. Beim Entsperren liegt der Ziffernblock gleich offen, an einem normalen PC bleibt er hinter seinem Knopf
  - **Drehen:** Das Bild folgt der Lage des Geräts, mit Sperre im Kontrollzentrum
  - **Gesten:** vom Rand wischen für Startmenü, Kontrollzentrum und offene Fenster, zwei Fenster nebeneinander ziehen
  - **Voraussetzung:** Touchscreen über I2C-HID und USB-HID, dazu `WM_POINTER` und `WM_TOUCH` für Programme. Einen Stift mit Druck gibt es danach
  - **Prüfen:** QEMU kann mit `virtio-multitouch-pci` Finger nachstellen. Jeder neue Entwurf wird auch auf Bedienung mit dem Finger angesehen
- **Mit dem Finger entsperren (Mini, 29.12.2026):** Beim Auflegen zeichnet sich auf dem Profilbild ein Fingerabdruck, Rille für Rille aus der Mitte heraus, dann geht es auf. Solange er sich zeichnet, steht dort nichts mehr von der PIN. Beim falschen Finger reißen die Rillen an einer Stelle als Zacken nach unten, Abdruck und Ring werden rot. Gezeigt wird immer derselbe gezeichnete Abdruck, nie der echte. Entwurf `entsperren-ausprobieren.html` in NyuOS-Design
- **Kurze PIN (gebaut):** 4 oder 5 Zeichen gehen auch. NyuOS empfiehlt weiter mindestens 6 und sagt einmal in Rot, warum. Wer sie trotzdem will, bestätigt das und bekommt sie
- **Pinsel (gebaut am 30.12.2026, in der VM noch anzusehen):** Prisma, Wind, Wellen, Sterne, Blätter, Funken, Schnee und Schein lassen sich ziehen und auf ein Ding im Bild legen. Gespeichert werden Linien mit Griffen und Masken (`grafik/src/trail.rs`), die gemalten Felder bleiben daneben wie bisher. Offen: Prisma, Wind und Wellen für den ganzen Bildschirm, die Bedingung mit dem Akku (der Kernel kennt noch keinen) und das Ergänzen des Hintergrunds hinter einem Menschen
  - **Prisma** wird gezogen: Aus Anfang, Richtung und Länge entstehen Regenbogenstreifen, die wie gebrochenes Licht über dem Bild liegen (Mini, 29.12.2026). Dafür speichert das Format auch Striche mit Richtung und nicht nur Felder. Wind weht ebenso in die gezogene Richtung
  - **Wellen und Wind** bewegen das Bild selbst, ganz leicht, statt etwas darüberzumalen: Das Wasser auf dem Foto wogt, die Palme wiegt sich (Mini, 29.12.2026). Entwurf `bild-bewegen-ausprobieren.html` in NyuOS-Design
  - **Ebenen:** Wellen und Wind bewegen nur, was gewählt ist. Steht ein Mensch davor, bleibt er samt seinen Kanten ruhig, und NyuOS ergänzt den Hintergrund hinter ihm (Mini, 29.12.2026)
  - **Zauberstab:** erkennt beim Darüberfahren, was auf dem Bild ist, zum Beispiel Mensch, Wasser oder Himmel. Ein Klick legt den Effekt darauf. Es ist dieselbe Erkennung wie bei „Uhr hinter dem Motiv“, sie läuft nur auf dem PC. Findet sie nichts, nimmt der Zauberstab ähnliche Farben. **Gebaut sind die ähnlichen Farben** (`grafik/src/wand.rs`), was etwas ist, erkennt er noch nicht
  - **Füller:** steht neben dem Pinsel und geht mit allen Effekten. Er arbeitet wie in Photoshop und Illustrator: Klick setzt eine Ecke, Klicken und Ziehen eine Kurve mit zwei Griffen, Alt bewegt nur einen Griff, ein Klick auf den ersten Punkt schließt den Pfad, Strg+Z oder „Zurück“ nimmt den letzten Punkt zurück, „Vor“ holt ihn wieder. Biegung und Breite stehen neben dem Bild, nie darüber, damit jede Stelle erreichbar bleibt. Ist eine Kurve zu eng für die Breite, wird sie von selbst rund, damit sich die Streifen nicht falten
  - **Schein:** leuchtet hinter einer Person oder entlang einer Linie, auch zusammen mit „Uhr hinter dem Motiv“
  - Bewegung läuft nur mit Netzteil oder genug Akku und nicht bei „Weniger Bewegung“
- **Editor für Sperrbild und Anmelden:** Er ruckelt beim Verschieben. Messen, dann beheben
- **Dunkles und gedämpftes Aussehen** direkt nach den neuen Reglern, siehe Abschnitt „Hell, gedämpft, dunkel“ im Design. Der Wechsel richtet sich nach der Uhrzeit, Sonnenstand ist ein Schalter dazu. Er sagt gleich dabei, dass er den Standort benutzt, welcher gilt und dass er auf dem PC bleibt. Der Sonnenstand wird jeden Tag neu gerechnet. Der Ort kommt von selbst und wird nie eingetippt (Mini, 30.12.2026): aus dem Standort des Geräts, sobald NyuOS GPS oder WLAN-Ortung kann, bis dahin grob die Stadt der Zeitzone. In Deutschland liegt das bis zu einer halben Stunde daneben. **Gebaut am 29.12.2026:** Hell, Gedämpft, Dunkel und nach Uhrzeit für Schreibtisch und eigene Programme, dazu Browser über `AppsUseLightTheme` (`grafik/src/shade.rs`, `kernel/src/desktop/day.rs`, `einstellungen/src/shade.rs`). Der Sonnenstand rechnet mit der Stadt der Zeitzone (`nt/src/sun.rs`). Offen: echter Standort statt der Stadt der Zeitzone (braucht GPS oder WLAN-Ortung), weicher Tausch zwischen Hell und Dunkel
- **Uhr hinter dem Motiv:** Erkennt NyuOS auf dem Sperrbild vorn eine Person, ein Tier oder einen Berg, liegt die Uhr ein Stück dahinter, so wie bei Apple.
  - Die Erkennung läuft nur auf dem PC, einmal beim Auswählen des Bildes. Gespeichert wird eine Maske zum Bild. Der Rand lässt sich im Editor mit dem Pinsel nachbessern
  - Die Uhrzeit bleibt immer lesbar: Wird zu viel verdeckt, rutscht die Uhr höher. Ohne klares Motiv bleibt sie vorn
  - Dafür braucht es ein kleines offenes Modell mit passender Lizenz, das ist noch auszusuchen. Bis dahin lässt sich die Maske von Hand malen
- **Kontrollzentrum bearbeiten:** Über einen Stift lassen sich Kacheln verschieben, herausnehmen und dazuholen, zum Beispiel „Hilfen“ weg und Flugmodus dazu. „Wie ab Werk“ stellt alles zurück. Dazu kommt eine Kachel für Timer: starten, verlängern, anhalten, beenden. Unter jeder Kachel, die man schaltet, steht schlicht „An“ oder „Aus“. So ist der Zustand auch ohne Farbe klar. **Gebaut am 30.12.2026** (`kernel/src/desktop/control/tiles.rs`)
- **Klänge ganz anpassen, so wie bei Windows:** Jeder Anlass lässt sich einzeln anhören, ausschalten, leiser stellen und gegen einen anderen Klang oder eine eigene Datei tauschen. Dazu ein Schalter für alles, Schemas zum Speichern und der Startton. **Gebaut am 29.12.2026** (`nt/src/sounds.rs`, `kernel/src/sound/events.rs`, `einstellungen/src/tones.rs`). Offen: ein anderer Klang nur für ein bestimmtes Programm („Gilt für“) und die Anlässe Akku, Drucken, Sprache und Aussehen, die mit ihrem Teil kommen
  - **Eigene Klänge:** **Gebaut am 30.12.2026** als Programm „Klang bearbeiten“ (`klangwerk`, `zifferblatt/src/sound.rs`, `windows/uhr/src/klang.rs`). Eine Datei hineinwerfen genügt. NyuOS sucht den Klang darin selbst, schneidet ihn zu, nimmt das Rauschen weg und gleicht die Lautstärke an. Ein kleiner Editor zeigt die Welle mit zwei Griffen, dazu Rauschen, Lautstärke und Ausklingen und „Vorher“ zum Vergleichen. Die Datei selbst bleibt unverändert. Bisher gehen WAV und FLAC bis drei Minuten. „Aufnehmen“ nimmt bis zu einer Minute vom Mikrofon auf und geht dann denselben Weg. Offen: MP3, M4A, OGG und Videos
- **Programm „Uhr“** (Wunsch vom 29.12.2026, Vorbild sind iPhone und Android, nicht die Uhr von Windows 11). **Gebaut am 30.12.2026:** Timer, Wecker, Stoppuhr, Weltzeit, Fokus, Sperrbildschirm, Leiste, Kontrollzentrum und Suche (`uhrwerk`, `zifferblatt`, `windows/uhr`, `kernel/src/alarm.rs`). Offen sind Schlaf-Timer, „Danach“, Countdown und Widgets:
  - **Grundlage:** mehrere Timer mit Namen und Vorlagen, Wecker mit Wochentagen und eigenem Klang, der langsam lauter wird, Stoppuhr mit Runden, die man als Excel-Tabelle oder CSV speichert oder kopiert, Weltzeit mit eigenen Städten. Alles läuft weiter, wenn das Fenster zu ist
  - **Weltzeit:** Die Pille wandert über alle Zeitzonen und zeigt, wie spät es dort ist, wie die Zone heißt und ihre wichtigsten Städte. Jede lässt sich mit einem Klick dazuholen, andere über eine Suche. Bis zu sechs stehen nebeneinander
  - **Timer:** Der Ring ist erst weg, wenn der Timer wirklich um ist. Danach läuft er andersherum voll und in derselben Bewegung wieder leer, ohne Halt und ohne dass der Punkt verschwindet, bunt oder in der Akzentfarbe. Sind mehrere fertig, stehen alle untereinander im Ring und lassen sich einzeln abhaken. Vorlagen nur für das, was man am PC braucht: Pizza, Tee, Nudeln, Wäsche, Pause, Nickerchen, Besprechung, Stream
  - **Töne:** eine Liste mit allen Weckertönen, jeder zum Anhören, dazu Lautstärke und eigene Datei
  - **Einstellungen** hinter dem Zahnrad: Ton und Farbe am Ende, Schlummern, langsam lauter, Runden und Pausen beim Fokus, was auf Sperrbildschirm und Leiste steht
  - **Entwurf:** `uhr-ausprobieren.html` in NyuOS-Design, von Mini freigegeben am 29.12.2026, genau so bauen
  - **Läuft überall mit:** Die Restzeit steht in der Leiste, in der Pille, im Kontrollzentrum und auf dem Sperrbildschirm und lässt sich dort anhalten und verlängern
  - **Tippen im Startmenü:** „Pizza 12 Minuten“, „weck mich um 7“, „wie spät ist es in Tokio“, Enter, läuft. In Deutsch und Englisch, ohne Internet
  - **Fokus:** Arbeit und Pause im Wechsel, dabei geht „Nicht stören“ von selbst an und wieder aus. Aufgaben zum Abhaken, Musik, Ablenkung zu und „Ruhiges Bild“, das alles andere abdunkelt, dazu die Zeit je Tag. „Musik“ kommt, sobald Spotify läuft, bis dahin fehlt der Knopf. Schlaf-Timer, der Musik anhält
  - **Danach:** Ist ein Timer um, kann er ein Programm starten oder den PC ausschalten. Mehrere Timer lassen sich hintereinander hängen. Wecker holen den PC aus dem Ruhezustand, sobald es ihn gibt
  - **Countdown** bis zu einem Datum
  - **Widgets:** Timer, Fokus, Wecker, Weltzeit und Countdown auf dem Desktop und dem Sperrbildschirm. Jedes gibt es auch als kleines Fenster, das vorn bleibt
  - **Aussehen:** Keine Karten. Der NyuOS-Ring ist die Uhr und läuft in der Akzentfarbe ab, nicht bunt. Timer haben gezeichnete Symbole, keine Emojis. Jede Seite hat ihre eigene Stimmung: Wecker mit einer Berglandschaft, die echt aussieht und deren Licht sich nach der Weckzeit richtet. Solange es keine Grafikkarte gibt, liegen dafür fertig gerechnete Bilder bei, Weltzeit als Himmel des jeweiligen Orts, Fokus dunkel und ruhig
  - **Sperrbildschirm:** Ein laufender Timer füllt den großen NyuOS-Ring und steht darin. Zeigt das Sperrbild keinen Ring, kommt eine kleine Karte
  - **Zeiterfassung** (**gebaut am 30.12.2026**, `uhrwerk/src/times.rs`, `zifferblatt/src/book.rs`, `kernel/src/times.rs`; offen: die Schnittstelle zum Einklinken und das Zählen unter Windows): Ab Werk aus, die Daten bleiben auf dem PC. Projekte von Hand starten oder an Programme hängen, Übersicht je Tag, Woche und Monat
    - NyuOS zählt je Programm, wie lange es vorn war und wie lange nur offen. Pausen ohne Eingabe zählen nicht, Filme schon
    - „Alle außer …“ oder „Nur diese …“, jede Auswahl mit eigener Liste. Private Browserfenster zählen nie mit
    - Speichern als Tabelle (XLSX, CSV), PDF oder JSON. Andere Programme können sich über eine offene Schnittstelle einklinken, Zeiten lesen, starten und anhalten. NyuOS fragt dabei einmal je Programm, was es sehen darf
- **Suche wie bei macOS (Mini, 29.12.2026):** Starttaste+Leertaste öffnet ein Suchfeld mitten auf dem Bildschirm, über jedem Programm. Es ist dieselbe Suche wie in der Leiste und im Startmenü: Programme, Dateien, Einstellungen, Rechnen, Timer. Das Tastaturlayout wechselt dann mit Starttaste+Umschalt+Leertaste, wer es anders will, stellt es unter „Tastenkürzel“ um. **Gebaut am 30.12.2026**, auch das Rechnen (`desktop/start/sums.rs`) und die Lupe in Leiste und Dock. Offen: Timer (mit der Uhr-App), Alt+Leertaste, Lupe ausblenden
  - **Startmenü ohne Suchfeld (Mini, 29.12.2026):** Die Programmansicht zeigt nur Programme. Wer lostippt, sieht, wie genau dieses Fenster in die Suche übergeht. Ist der Text gelöscht, ist die Programmansicht wieder da. Das Such-Symbol bleibt in der Leiste und öffnet die Suche direkt. **Gebaut am 30.12.2026**
- **Wohlbefinden (Mini, 29.12.2026):** Ab Werk aus, alles bleibt auf dem PC, jeder Hinweis einzeln an und aus. **Gebaut am 30.12.2026** (`uhrwerk/src/care.rs`, `zifferblatt/src/care.rs`, `kernel/src/care.rs`, `kernel/src/desktop/care.rs`). Offen: der Kanal eines Videos und die Adresse statt des Titels, Programme für die Arbeit nach Feierabend ausblenden, das Widget und die Fassung für Windows, die mitzählt
  - **Drei Stufen:** Aus, Erinnern und Streng. Erinnern zeigt eine freundliche Karte mit „Zurück zu …“. Streng holt nach zehn Sekunden das eigentliche Programm nach vorn und legt das andere klein zur Seite. Es wird nie geschlossen (Mini, 29.12.2026). Läuft dort ein Video, hält es an. Mit „Ich brauche es kurz“ oder einem Klick auf das kleine Fenster geht es weiter
  - **Videos für die Arbeit** laufen weiter, zum Beispiel eine Schulung auf YouTube. NyuOS achtet auf Titel, Kanal und die eigene Liste erlaubter Kanäle. Ist es nicht klar, fragt es einmal „Ist das für die Arbeit?“ und merkt sich den Kanal. Sicher erkennen lässt es sich nicht, deshalb wird im Zweifel gefragt und nichts angehalten
  - **Erkannt** werden Seiten und Programme von der eigenen Liste mit Zeit am Tag und endloses Scrollen: lange scrollen, ohne zu tippen oder etwas zu öffnen. Seiten im Browser erkennt NyuOS an der Adresse über die Bedienungshilfen, sonst am Titel des Fensters. Gezählt wird je Seite über alle Browser zusammen, Instagram in Firefox und Chrome ist also eine Zeit. Private Fenster zählen nicht. Auf Wunsch nur in Fokuszeiten
  - **Pausen:** Augen ausruhen, aufstehen, trinken, eine Minute Atemübung, auch im Kontrollzentrum und als Widget
  - **Feierabend:** blendet Programme für die Arbeit aus und sammelt Mitteilungen. Zur Schlafenszeit werden die Farben wärmer
  - **Entwurf:** `wohlbefinden-ausprobieren.html` in NyuOS-Design
  - **Wochenrückblick:** zeigt ohne Wertung, wofür die Zeit da war
- **Akzentfarbe für alles (Mini, 29.12.2026):** Eine Farbe gilt im ganzen System und in jedem eigenen Programm, auch in den Windows-Fassungen. Was in den Entwürfen blau ist, nimmt sie an, samt Verläufen und Schein. Man wählt sie selbst oder nimmt sie aus dem Hintergrundbild: NyuOS sucht den kräftigsten Farbton und dunkelt ihn ab, bis weiße Schrift darauf gut lesbar ist. Warnungen, Fensterzeichen und das Logo behalten ihre Farbe. Unter Windows gilt ab Werk dessen Akzentfarbe. Gebaut in Uhr, Wohlbefinden, „Klang bearbeiten“ und „Fotos“, unter Windows gilt dort die Farbe von Windows. Seit dem 30.12.2026 kommt sie auf Wunsch aus dem Hintergrundbild (`grafik::liveliest`): Der Schalter steht unter „Einfärben“, ein graues Bild ergibt Grau, und wer selbst eine Farbe wählt, schaltet ihn damit aus
- **Schneller werden:** NyuOS selbst und die Tests. Erst messen, dann die größten Bremsen beheben. Kein Test fällt dafür weg, keine Zeitgrenze wird gelockert
- **Grafikkarten bald (Mini, 29.12.2026):** 10.1 rückt nach vorn, zuerst das Zusammensetzen der Fenster auf der GPU in der VM **Schritt 1 gebaut am 30.12.2026** (`virtio/gpu/three.rs`, `desktop/card.rs`, `docs/Kernel-Grafikkarte.md`): 3D über virgl, die Karte setzt Hintergrund, Fenster und Schatten zusammen. In der VM ist das nicht schneller, darum ist es ab Werk aus. Offen: Glas auf der Karte, weniger Warten auf einzelne Aufträge, ein Schalter in den Einstellungen, Vulkan, echte Karten.
- **Entwürfe vom 29.12.2026** liegen in NyuOS-Design unter `entwuerfe/2026-12-29`. Neues Aussehen wird seitdem gebaut, ohne vorher zu warten, und danach geändert, wenn etwas nicht gefällt. „Fenster mit Tiefe“ gilt für alle eigenen Programme

### Zuerst die großen Lücken für Windows-Programme (Mini, 1.1.2027)

Mini: „wir sollten die großen lücken für Windows Programme vorziehen und danach die anderen nice to have dinge machen“. Diese Liste geht vor, bis sie fertig ist. Oben steht, was mit wenig Arbeit viele Programme weiterbringt.

| Nr. | Lücke | Was heute fehlt | Wem es hilft |
|---|---|---|---|
| L1 | Infobereich neben der Uhr (Q1) | **gebaut am 1.1.2027** (Abschnitt 12). Offen ist Q2 | Discord, Steam, Teams, Spotify, UwUMail |
| L2 | Schriftzeichen | **gebaut am 1.1.2027:** Chinesisch, Koreanisch und bunte Emojis überall. Offen: Arabisch, Hebräisch, Thai und Hindi | alle, besonders Browser und Chats |
| L3 | Programmliste durchprobieren, erste Runde | Spotify und Firefox richtig bedienen, dann Discord, VLC, Zen, Git, VS Code, PowerShell, WhatsApp Web. Was dabei auffällt, wird gleich behoben | zeigt, welche Lücken wirklich stören |
| L4 | Video und Ton mit H.264 und AAC (9.2a) | Media Foundation sagt „gibt es nicht“ | Firefox, Teams, Discord, unser Player |
| L5 | Grafik ohne Grafikkarte: Direct3D 9 und 11, Direct2D ab 1.1 | Direct3D 11 kann nur kopieren und zeigen, Direct3D 9 fehlt | .NET mit WPF, OBS, viele neuere Programme |
| L6 | .NET fertig: WPF, das Setup von Claude, .NET ab 5 | WPF zeigt kein Fenster | Claude, Visual Studio, viele kleine Werkzeuge |
| L7 | Microsoft Office: installieren, Word, dann der Rest | das Installationsprogramm lief noch nie | Anmelden macht Mini |
| L8 | Grafikkarte: Vulkan, darauf DXVK (10.1, 10.2) | der größte Brocken | Steam, Epic Games, Minecraft, osu!, Blender |

Nebenbei, jeweils beim Programm, das es braucht: die restlichen Attrappen, Eingabemethoden, `SendInput`, WebSockets in WinHTTP, `Cred*`, Typbibliotheken.

**Sprachen laufen daneben mit (Mini, 1.1.2027).** Mini: „wir brauchen mehr sprachen in dem system. Am besten als erstes die meist gesprochenen sprachen wie Englisch, Französisch, Deutsch, Japanisch, Chinesisch usw.“ und „am besten die neuen sprachen auch für die website“. Heute spricht NyuOS nur Deutsch. Rund 5.400 Textstellen mit etwa 68.000 Wörtern stehen fest im Code (grob gezählt). nyuos.de gibt es auf Deutsch und Englisch.

| Nr. | Schritt | Was dazugehört |
|---|---|---|
| SP1 | Website in the first group | **Done:** French, Spanish, Portuguese (Brazil), Japanese and Simplified Chinese for the home page, “What works”, Downloads and FAQ, with a language menu. The texts are in `web/texte`, `python web/sprachen.py` lists what is missing. Still open: remembering the choice, which needs consent to storage, and people who read the translations |
| SP2 | Grundlage im System | Jeder Text bekommt seine Übersetzung aus einer Datei je Sprache. Fehlt eine, steht dort Englisch, sonst Deutsch. Mehrzahl, Datum, Zahlen und Satzbau richten sich nach der Sprache, nie werden Satzteile aneinandergehängt. Kernel, Bibliotheken und Programme benutzen dasselbe |
| SP3 | Englisch im ganzen System | zuerst Ersteinrichtung, Anmelden, Abfragen, Leiste und Einstellungen, dann die übrigen Programme. Erst wenn alles übersetzt ist, steht Englisch zur Wahl |
| SP4 | Übrige Sprachen der ersten Gruppe | Französisch, Spanisch, Portugiesisch, Japanisch, vereinfachtes Chinesisch. Japanisch und Chinesisch brauchen dazu Eingabemethoden zum Tippen |
| SP5 | Zweite Gruppe | Russisch, Indonesisch, Koreanisch, Italienisch, Türkisch, Polnisch, traditionelles Chinesisch |
| SP6 | Dritte Gruppe | Hindi, Arabisch, Bengalisch und Urdu. Vorher müssen ihre Schriften richtig gezeichnet werden (Rest von L2). Arabisch und Urdu laufen von rechts nach links, dafür spiegelt sich die Oberfläche |

- **Translate the meaning, not the words.** Every sentence has to sound as if it had been written in that language. Applies to the website and to the system (Mini, 2027-01-01).
- **Reihenfolge:** SP1 kann sofort beginnen, es hängt an nichts. SP2 kommt nach L3, danach geht es neben L4 bis L8 weiter.
- **Wählen:** als Erstes in der Ersteinrichtung und später in den Einstellungen, für jedes Konto einzeln. Jede Sprache steht in ihrer eigenen Schreibweise da. Auch die Suche findet Einstellungen in der gewählten Sprache und weiter unter ihren deutschen und englischen Namen.
- **Windows-Programme erfahren die Sprache auch** (`GetUserDefaultUILanguage`, `GetUserPreferredUILanguages`, `GetLocaleInfo`). Dann starten viele gleich in der richtigen. Bisher melden wir immer Deutsch.
- **Ordner** heißen auf dem Laufwerk weiter gleich, nur ihr angezeigter Name wechselt. So geht beim Umschalten nichts kaputt.
- **Platz:** Texte werden in anderen Sprachen oft länger. Knöpfe und Auswahlfelder wachsen nicht und brechen nicht um, also braucht jede Sprache ihre eigene kurze Fassung. Ein Test misst jeden Text in jeder Sprache nach.
- **Ein zweiter Test** findet Texte ohne Übersetzung und solche, bei denen ein Platzhalter fehlt. Neue Texte kommen danach nur noch mit Übersetzung nach `main`.
- **Ehrlich bleiben:** Die Übersetzungen macht zuerst eine KI. Das steht dabei, bis jemand sie gelesen hat, der die Sprache spricht. Fehler nimmt ideas@nyuos.de an.


**First start on a real AMD PC (1 January 2027).** Mini booted the ISO from a Ventoy stick on a PC with an AMD processor (family 19h, 16 threads, 4K screen). Screen, mouse, network card, setup and editor worked. Dragging a window to the edge stopped the kernel: the translucent preview needed more memory in one piece than the kernel can give out. Large areas are now drawn in strips, and the next ISO is for testing this. Left over: several USB devices are not used yet, and everything lives in memory until 8.2a.

**RTX 2060 and 2070 first (Mini, 1 January 2027).** Mini: „wir brauchen btw definitiv unterstützung für RTX2070 und RTX2060 grafikkarte wenn nicht sogar mehr obviously“ and „habe halt auch ne 2070 und ne 2060 zum testen zuhause“. These are the first real cards NyuOS gets a driver for, as part of L8. Both use the same chip, TU106, so one driver covers both, and the same way leads to every newer card from Nvidia.

| No. | Step | What you get |
|---|---|---|
| NV1 | Recognize the card, read its name, memory and temperature sensor as far as possible. Reading only | the system monitor and "About this system" name the card. Shows that we can talk to it |
| NV2 | Load the card's firmware (GSP) and exchange messages with it | the foundation for everything else |
| NV3 | Memory and page tables of the card, its queues, copying | windows and pictures move without the CPU |
| NV4 | Screens: resolution, refresh rate, several monitors | today only what the firmware of the PC set up at startup |
| NV5 | Vulkan with NVK from Mesa, as a user-mode library | Blender, Vulkan games |
| NV6 | DXVK on top of it, later vkd3d-proton, OpenGL through Zink | Direct3D 9 to 11, then 12 |
| NV7 | Newer cards: RTX 30, 40 and 50, GTX 16 | needs someone with such a card to test |
| NV8 | Find out whether Nvidia's own user-mode part for Linux runs unmodified on top of our kernel part | would bring CUDA, NVENC and perhaps DLSS. Needs Linux programs on NyuOS first, and its license has to be checked |

- **What to build on:** [Nvidia's open kernel modules](https://github.com/NVIDIA/open-gpu-kernel-modules) (MIT) cover every card from Turing on and list both of ours. [NVK](https://docs.mesa3d.org/drivers/nvk.html) (MIT) is a conformant Vulkan 1.4 driver for them
- **[Nova](https://docs.kernel.org/gpu/nova/index.html)** in Linux is written in Rust for the same cards, but it is unfinished and GPL 2 only. We read how it works and take no code, NyuOS stays "GPL 2 or later"
- **The firmware comes from Nvidia,** is not open and stays out of the repo. [Its license](https://git.kernel.org/pub/scm/linux/kernel/git/firmware/linux-firmware.git/plain/LICENSES/LICENCE.nvidia) allows passing it on unchanged, with the license text, for operating systems under an open-source license, and NyuOS is one. So it can come with NyuOS or be fetched when such a card is found. Its interface changes from version to version, so NyuOS sticks to one version
- **Nothing may break the card.** NV1 only reads. No changes to clock, voltage, fan or the card's own BIOS. If the driver fails, the picture from the PC's firmware stays
- **Nvidia's own Windows driver, unmodified (asked by Mini, 1 January 2027):** not planned. A large part of it runs inside the Windows kernel and expects its driver interface and its graphics core (WDDM). We would have to rebuild both, and then closed code would run in our kernel with full access, which is what we want to spare anti-cheats too. CUDA, DLSS and NVENC are in Nvidia's closed part, so they are not there at first. NV8 is the way that keeps the closed part out of the kernel
- **Testing:** on Mini's two cards in a real PC, because QEMU on Windows cannot pass a card through

**Wallpapers you can take with you (Mini, 1 January 2027).** Mini: „wär es eigentlich möglich seine wallpaper engine sachen direkt auf NyuOS als wallpaper zu importieren?“ and „Außerdem kann man seine wallpaper creations aktuell noch nicht exportieren und wieder importieren“.

| No. | Step | What it needs |
|---|---|---|
| WP1 | Export your own wallpaper with its painted effects as one file and import it again, for desktop and lock screen | ✓ built: `.nyuwall`, with export, import and double click |
| WP2 | Import videos from Wallpaper Engine | H.264 (L4) for most of them. The video pauses while a window covers it, in games and on battery |
| WP3 | Import scenes: unpack `scene.pkg`, convert `.tex`, then layers, movement, particles and effects | the format is not documented. [RePKG](https://github.com/notscuffed/repkg) (MIT) shows how to unpack it. Scenes need a graphics card (L8) to run smoothly |
| WP4 | Import web wallpapers | a browser engine in the background, in a sandbox and without network access unless you allow it |

- **Wallpapers that are programs are left out.** They would run foreign code all the time just to show a picture. Mini agrees
- **You need your own copy of Wallpaper Engine.** Many wallpapers use files that only come with it. NyuOS reads them from your installation and never ships them
- **No code from [linux-wallpaperengine](https://github.com/Almamu/linux-wallpaperengine):** it is GPL 3, NyuOS stays "GPL 2 or later"
- **An imported file is foreign data.** Sizes and counts are checked before anything is used, and a broken file changes nothing
- **Importing is for yourself.** Publishing someone else's wallpaper again may need their permission, and the export says so

**Learning from similar projects (Mini, 1 January 2027: „gibts eigentlich auch aktuell ähnliche projekte wie nyuos? Können wir von denen etwas lernen?“).** This is based on reports, only Lavapipe was tried so far.

- **Lavapipe** (part of Mesa) is Vulkan without a graphics card, and [Redox OS already runs it](https://phoronix.com/news/redox-os-february). Together with DXVK it could bring Direct3D 9 and 11 to PCs and virtual machines without a usable card. **Tried on 2 January 2027 with DXVK 3.2.1 and Mesa 26.3.3: it runs**, with 64 and 32 bits. Own test programs draw textured triangles with Direct3D 9 and 11 (level 11_1), and every point they read back and check is right
  - Speed: two triangles at 1280×720 in a virtual machine with hardware acceleration and 8 cores: 75 to 100 pictures per second without a window, 33 to 62 in one. Real programs draw far more. The first picture takes 0.2 to 0.8 seconds, about 2 to 3 with the fixed functions of Direct3D 9. Memory: 140 to 300 MiB
  - Size: `vulkan_lvp.dll` 56 MB, with 32 bits 47 MB. DXVK adds about 21 and 23 MB. Too much for the system itself, so it becomes an extra that is installed when needed
  - Open: in windows Direct3D 11 shows red and blue swapped. Lavapipe offers RGBA for windows but always hands GDI a BGRA picture. That needs a small change in Mesa, so we have to build Mesa ourselves
  - Open: LLVM needs more than 5 seconds for the large shader of the fixed functions. DXVK then believes the card hangs and gives up. `GALLIVM_PERF=nopt` avoids it, the extra has to set that or ship a changed limit
  - Licenses: DXVK zlib, Mesa MIT, LLVM Apache 2.0 with exception. All three may be shipped with their license texts. What else is built into the libraries still has to be listed when we build them ourselves
  - Our part is done: own `vulkan-1.dll`, the missing `D3DKMT` functions, Direct3D libraries from a program's own folder, and the compiler helpers LLVM looks for in `ntdll`. Recommendation for L5: take this way for Direct3D 9 and 11 instead of building them by hand. Direct2D from 1.1 on top of it is not tried yet
- **[LiberNT](https://phoronix.com/news/LiberNT)**, a fork of ReactOS, aims at Windows 11 programs like we do. Looked at on 1 January 2027: it has no list of working programs. According to press tests Chrome, Firefox, Steam and Prism Launcher start there, very slowly, and Minecraft manages about one picture per minute without a graphics card. It gets Direct3D 10 to 12, OpenGL and Vulkan from Mesa in software (llvmpipe, Lavapipe), which speaks for trying the same. Its code is GPL 3, so we take none of it. Steam and Prism Launcher are good test programs for us too
- **[nanokrnl](https://msuiche.com/posts/nanokrnl-windows-console-tools/index.md)** boots in a browser tab. **A NyuOS to try out on nyuos.de** (Mini: „ja das finde ich super geil“). The whole PC is emulated in the browser for that, which costs a lot of speed. First measure how long starting and one click take, and how much has to be downloaded. It starts only on a click, never on its own
- **ReactOS and Wine** stay our yardstick through their tests. **[Asterinas](https://phoronix.com/news/Asterinas-0.19-Released)** keeps the unsafe part of its kernel small. So do we: count the lines in `unsafe` of the kernel, write the number down with every release, and it should only go down

**Das Repo wird englisch (Mini, 1.1.2027: „Das repo sollte am besten auf englisch sein“).** So finden sich mehr Leute zurecht, die mithelfen wollen.

| No. | Step | Status |
|---|---|---|
| RE1 | English README as the front page, the German one next to it as `README.de.md` | done |
| RE2 | Commits, pull requests, new comments and new entries in this plan are written in English | from 1 January 2027 on |
| RE3 | The wiki on GitHub opens in English, German stays as the translation | open |
| RE4 | Translate this plan (about 120,000 words), section by section. Quotes from Mini stay in German | open |
| RE5 | Translate about 37,500 lines of comments in the code, folder by folder, each with no change to the code itself | open |
| RE6 | Names of folders, tests and switches (`os/grafik`, `programme`, `--zeigen`) last, because everything refers to them | open |

**Danach** kommen die Extras: eigene Fensteraufteilungen, Text lesen, die neue Ersteinrichtung, News, Widgets, getrennte Bereiche, Cove und die übrigen Helfer. Fehler, Sicherheitslücken und schon Angefangenes gehen weiter vor.

### Reihenfolge (abgestimmt am 23.12.2026, danach vorgezogen: Benutzer und Anmeldung, dann Grafikkarten, am 24.12.2026 die Browser)

Erst die Grundfunktionen des Systems, dann große fremde Programme. Jeder Schritt baut nur auf Schritten auf, die vor ihm stehen. Vorgezogen wird nichts, außer ein Fehler auf einem echten PC oder eine Sicherheitslücke. Welche Programme womit gehen, steht in Abschnitt 10.

| Schritt | Was | Warum an dieser Stelle |
|---|---|---|
| 5.1 ✓ | Netzwerk im Hintergrund: `AFD` und die Reste der überlappten Aufträge | Git, Python, Node.js und später jeder Browser reden darüber |
| **5.2** ✓ | IPv6, Verbindungen von außen mit eigener Erlaubnis, die Karte der Firewall per Tastatur, Regeln je Art des Netzes | macht Netzwerk und Firewall vollständig |
| 5.3 | Reste von RichEdit und `comctl32` | macht Notepad++ und PuTTY vollständig |
| **6.1** | Benutzer und Anmeldung: Konten mit Kennwort, Rechte, eigene Ordner und Einstellungen je Benutzer, Anmeldebildschirm (alle Entwürfe dazu am 23.12.2026 abgenommen: Anmelde- und Sperrbild, Taskleiste, Uhr mit Kalender, Zwischenablage, Rechte-Abfrage, Rechtsklick). Sperrbild, Anmelden und Desktop lassen sich frei gestalten, der Ring lässt sich ausschalten. Die Taskleiste kann links, oben, rechts oder unten am Bildschirmrand liegen, Start und Programme stehen zusammen mittig, zusammen links oder Start links und Programme mittig. Die Uhr zeigt wahlweise Sekunden und 12 oder 24 Stunden (AM und PM). In den Einstellungen steht „Einstellungen“ nur noch einmal. Entwürfe vorher abstimmen. Dazu in den Einstellungen die Seiten „Konto“ und „Sperrbildschirm“. Dazu der Verlauf der Zwischenablage mit Windows+V | Fundament für alles danach. Je später es kommt, desto mehr muss man umbauen. Bis 8.2 hält der Kernel die Ordner auseinander, denn FAT32 kennt keine Rechte |
| 6.2 | Systemmonitor, dafür im Kernel Prozessliste und Auslastung. „Über dieses System“ zeigt alle festen Daten der Hardware wie CPU-Z (Prozessor, Mainboard, BIOS, Speicherriegel, Grafik, jedes Laufwerk einzeln mit Größe, Netzwerk), bei jedem erkannten Teil mit Modell und ohne aktuelle Auslastung | zeigt gleich, welches Programm wem gehört. Dienste kommen mit 6.6 dazu |
| 6.3 | Dateimanager „Dateien“. Dazu in den Einstellungen unter „Speicher“ alle Laufwerke und eine Ansicht wie TreeSize, was wie viel belegt: System, Programme, Spiele, Downloads, Virenschutz, eigene Dateien und jeder Ordner darunter | braucht die eigenen Ordner aus 6.1 |
| **10.1** | Vorgezogen auf Wunsch vom 23.12.2026, gleich nach den besprochenen Teilen aus 6.1 bis 6.3: **Unterstützung für Grafikkarten.** Zuerst die Grafikkarte der VM (virtio-gpu) mit Auflösung, mehreren Bildschirmen und dem Zusammensetzen der Fenster auf der GPU, dann Vulkan, dann eine echte Karte | größter Brocken der ganzen Liste. Der Kernel-Teil kommt so früh, dass 8.1 (Schreibtisch als eigenes Programm) gleich darauf aufbaut |
| 6.4 | Eingabezeile aus dem Kernel in ein eigenes Programm, dazu `cmd.exe` | erster Teil der Trennung, viele Installer rufen `cmd.exe` auf |
| 6.5 | 32-Bit-Programme | fast jeder Installer und Steam sind 32-Bit |
| 6.6 | COM, Installer (NSIS, Inno Setup, MSI), Dienste, das Mitschreiben von Installationen und die Programmübersicht samt restlosem Entfernen | Mitschreiben muss vor dem ersten Installer stehen, nachträglich geht es nicht |
| **9.1** | Vorgezogen auf Wunsch vom 24.12.2026: Sandbox mit eingeschränkten Rechten, Jobs und AppContainer | ohne sie laufen Browser gar nicht oder unsicher. Abgeschaltet wird sie nie, auch nicht zum Ausprobieren im Alltag. Reihenfolge: **Jobs (fertig)**, **eingeschränkte Tokens mit Integritätsstufen (fertig)**, **Speicher und Threads fremder Prozesse (fertig)**, **eigene Desktops und Fensterstationen (fertig)**, **Schutzregeln je Prozess (fertig)**, **AppContainer (fertig)**. In einen Container kommt nur, was ihm ausdrücklich erlaubt ist: Dateien, die Registry, Namen, Pipes und das Netz draußen bleiben sonst zu, andere Programme sind nicht zu sehen. Beim Netz ist NyuOS strenger als Windows: Der eigene Rechner ist immer verboten, und Lauschen braucht eine Fähigkeit. Noch nicht gibt es eigene Schlüssel in der Registry je Container. Jobs verhalten sich in den verglichenen Fällen wie auf dem echten Windows, auch verschachtelt. Es fehlen dort Grenzen für Zeit, Arbeitsspeicher und CPUs (werden abgelehnt). Bei den Tokens fehlen noch: eigene Stufen für Dateien und benannte Objekte (es gilt mittel oder die des Erstellers), die Standard-Zugriffsliste eines Tokens und das Vertreten über eine Pipe. In fremden Speicher kommt nur, wer den Prozess gestartet hat oder dasselbe Programm mit gleichen Rechten ist, da ist NyuOS strenger als Windows. Wer in einen Prozess eingreift, dessen Firewall-Regeln gelten dort mit. Fenster auf eigenen Desktops sind nie zu sehen, umschalten lehnt ab, und nur die erste Station hat eine Zwischenablage. Dort fehlen noch eigene Zugriffslisten (`GetSecurityInfo`), und zwischen zwei Prozessen desselben Programms kommen weiterhin nur Daten an, keine beliebigen Nachrichten. Schutzregeln: kein neuer Code, nur Bibliotheken aus dem System, keine Fenster, keine Programme starten, falsche Handles als Ausnahme, Bibliotheken zuerst im System suchen. Zurücknehmen lässt sich keine. Control Flow Guard und Schattenstapel gibt es nicht, einschalten lehnt CFG ab, Ausnahmen für einzelne Threads ebenso. Offen für die Browser: V8 legt Code gern beschreibbar und ausführbar zugleich an, das lehnt NyuOS bisher immer ab |
| **A1 ✓** | Agentenraum (Abschnitt 14): eigene Identität je KI-Agent, nur freigegebene Ordner und Netzziele | direkt nach der Netzwerkfrage und vor 9.2. Die baut die Firewall-Regeln gerade um, die Container dafür sind seit 9.1 da |
| T1 | Tastaturlayouts mit Erkennung und Tottasten (Abschnitt 12, Tastatur) | nach dem Geräte-Manager und vor 9.2: Browser fragen Layout und Tottasten selbst ab (`GetKeyboardLayout`, `ToUnicodeEx`). Gebaut am 27.12.2026: Tottasten, Deutsch und Englisch (USA und GB), das Layout je Tastatur und das Erkennen. Danach 36 Layouts mit lateinischer Schrift und die Suche danach. Offen: andere Schriften, Brasilien und Apple-Layouts |
| **9.2** | Vorgezogen: Firefox und Chrome, danach Zen Browser, Brave und Opera (auch Opera GX) | beide gibt es mit 64 Bit, und beide bringen TLS selbst mit. Sie müssen deshalb nicht auf 6.5 und 6.7 warten. Zuerst zeichnet die CPU, Ton und Video in Webseiten kommen mit 6.9 dazu. Ob das flüssig genug ist, muss ein Versuch zeigen. **Stand 28.12.2026:** Aus dem Testen mit Zen, Chrome, Opera, Brave und Edge sind Menüs, Aufklappfenster, 32 GB Laufwerk und der Absturz mit 0xc0000008 behoben. Der Vollbild-Knopf in Chrome geht, sein Installer sieht aus wie unter Windows, und ein zweiter Start öffnet im laufenden Chrome. Offen sind die Installer von Brave und Edge |
| 9.2a | Videos mit H.264 und AAC für Programme (gemeldet am 30.12.2026: Instagram im Firefox spielt nichts ab). Firefox liest VP9 und AV1 selbst, H.264 und AAC fragt er bei Windows an, über Media Foundation. `MFStartup` und `MFTEnumEx` sagen heute „gibt es nicht“ (`sysmisc/src/devices.rs`). Vorher müssen seine beiden Hilfsprozesse in der Sandbox starten, `gmplugin` für OpenH264 (0x8007001F) und `utility` für den Ton, beides bei den Programmen in Arbeit. Danach zeigt sich, was noch von Media Foundation fehlt: Attribute, Medientypen, Puffer und Samples, `MFTEnumEx` und die beiden Decoder als `IMFTransform`, zuerst auf der CPU. Der Decoder läuft im Prozess des Browsers, der dafür schon Rechte abgegeben hat | nach NAS, MSI-Installern und Spotify. Hilft auch Discord, Spielen und dem eigenen Player. Vorher klären: Lizenz und Patente bei H.264, zum Beispiel über Ciscos OpenH264, das jeder PC selbst lädt |
| T2 | Tastenkürzel an einer Stelle, Seite mit der eigenen Tastatur, Umlegen (Abschnitt 12, Tastatur) | braucht die Layouts aus T1 für das Bild. Vor M1, damit Mellos Starttaste+Q gleich dort eingetragen wird. Gebaut am 27.12.2026: Tabelle, Seite, Umlegen und Belegen, auch für „Dateien“, Systemmonitor und Einstellungen, und die Vorlagen für Windows und macOS. `RegisterHotKey` für Programme geht auch. Starttaste+R und X gibt es seit dem 28.12.2026 |
| 6.7 | TLS mit Zertifikaten, damit auch der verschlüsselte Zeitabgleich. **Gebaut am 25.12.2026:** TLS 1.3 und 1.2 (`os/tls`, `os/zert`, `os/krypto`), `winhttp`, `curl`, Browser laden, geprüfte Unterschriften, für fremde Programme `crypt32`, `wintrust`, `bcrypt`, `wininet`, `urlmon` und `secur32` mit `schannel`, dazu der gesicherte Zeitabgleich (NTS) und geschützte Daten (`CryptProtectData`, `CryptProtectMemory`): Jedes Konto hat einen eigenen Schlüssel, den nur sein Kennwort öffnet. Setzt ein Administrator ein fremdes Kennwort neu, während das Konto nicht angemeldet ist, sind dessen geschützte Daten verloren, wie bei Windows. Dazu `ncrypt` für Schlüssel, die das System für ein Programm aufhebt. Was fehlt, steht im Abschnitt „Verschlüsselte Verbindungen“ | Voraussetzung für Paketverwaltung und Updates |
| E1 ✓ | PIN zum Entsperren und eine gemeinsame Karte zum Bestätigen (Abschnitt 12, „Anmelden und Bestätigen“) | direkt vor A2: Der Vermittler gibt Schlüssel erst nach Finger oder PIN frei. Braucht keine neue Hardware |
| E2 | FIDO2-Schlüssel über USB, danach Passkeys für Browser (`webauthn.dll`) | nutzt die Karte aus E1 und den vorhandenen USB-Treiber, öffnet das Konto auch ohne TPM. Passkeys brauchen die Browser aus 9.2 |
| A2 | Schlüssel-Vermittler für KI-Agenten (Abschnitt 14) | braucht A1 und TLS aus 6.7. Muss fertig sein, bevor sich der erste Agent mit einem Anbieter verbindet, auch der Assistent Mello |
| M1 | Mello als Text in der Suche (Abschnitt 14): eigener Server, Anbieter, Home Assistant. Sie sucht, liest, öffnet und erklärt Markiertes, ändert aber noch nichts. Aussehen freigegeben am 26.12.2026. Dazu die Seite „Berechtigungen“, am selben Tag freigegeben | braucht A1 und A2, TLS und Suche sind da |
| O1 | „Text kopieren“ aus Bildern und Scans (Abschnitt 13, „Text in Bildern und Scans“). Der Kernel sichert AVX seit dem 30.12.2026 | direkt nach M1, damit Mello nicht wartet: „Erklären“ kann den Text unter der Maus danach auch Modellen geben, die keine Bilder verstehen. Rechtlose Prozesse gibt es seit 9.1. AVX nützt auch den Browsern und M4 |
| R1 | Mitschreiben vollständig: jedes fremde Programm statt nur erkannter Installer, falsch Zugeordnetes verschieben, dazu Dienste und Firewall-Regeln gehören zur Spur des Programms, das sie wollte (Abschnitt 15, „Restlos entfernen und Programmübersicht“) | vor R2, sonst bliebe beim Entfernen etwas liegen. Nachträglich lässt es sich nicht nachholen |
| R2 | Seite „Programme“ mit `appwiz.cpl`, restloses Entfernen und Reste von früher | gehört zu 6.6 und braucht R1. Vor 6.8, denn die Paketverwaltung entfernt auf demselben Weg |
| Q1 | Infobereich neben der Uhr (Abschnitt 12): Symbole der Programme in der Leiste und als Kacheln mit Namen, mit Klicks, Menüs und Tastatur | **gebaut am 1.1.2027**, was noch fehlt, steht dort |
| Q2 | Infobereich: Verbrauch, Beenden, Autostart, Hinweis beim Weiterlaufen, Warnungen | direkt nach Q1. Nutzt den Systemmonitor aus 6.2 und die Spur der Programme aus R1 |
| 6.8 | Paketverwaltung, Standardprogramme bei der Einrichtung. In den Einstellungen stehen Browser, E-Mail und die anderen üblichen oben, darunter die Dateiendungen. Neben Installiertem stehen Vorschläge (Firefox, Brave und so weiter), die sich dort direkt aus der offiziellen Quelle installieren lassen. Dazu MSIX-Pakete mit genau den Rechten, die sie angeben | braucht 6.6 und 6.7, MSIX auch die Rechte-Abfrage aus 6.1 |
| X1 | Seite „Updates“ mit den Programmen (Abschnitt 12, „Updates für System, Treiber und Programme“): prüfen, installieren, Programme mit eigenem Updater, Fassung behalten, Verlauf | zusammen mit 6.8 oder direkt danach, denn die Arbeit macht NyuPack. System und Treiber kommen mit X2 und X3 dazu |
| Z1 | Restzeit, die stimmt (Abschnitt 12, „Ladeanzeigen und Restzeit“): gemeinsame Schätzung und Anzeige, zuerst fürs Kopieren und Entpacken | braucht nichts, was fehlt, nur den Umzug des Repos. Vor Z2, das dieselbe Kiste benutzt |
| Z2 | Dieselbe Anzeige beim Herunterladen, Installieren und bei Programm-Updates, über NyuKit auch in den eigenen Apps unter Windows | direkt nach 6.8 und X1, dort entstehen diese Vorgänge |
| P1 | Fotos, Mediathek auf diesem PC (Abschnitt 12, „Fotos: Mediathek und Abgleich“): Zeitleiste, Alben, Favoriten, Bearbeiten ohne das Original anzufassen. Gebaut in [NyuPhotos](https://github.com/MinifyX/NyuPhotos), dort auch mit WebP, AVIF und TIFF. In NyuOS liegt bis zum Einbinden noch die ältere Fassung ohne diese drei. HEIC wartet auf die Klärung | braucht nichts, was fehlt. Vor 6.9, weil Video danach in dasselbe Fenster kommt |
| 6.9 | Ton, dann Video in VLC | die VM reicht dafür, der Treiber für HD Audio gilt später auch auf echten PCs. **Stand 29.12.2026:** Ausgabe gebaut (Abschnitt 12, „Ton“) und mit Firefox und Chrome geprüft. **Jan 2, 2027:** VLC plays films and music, `dsound` is built (no 3D sound, no effects, no recording). Open: `xaudio2`, a test on a real card |
| M2 | Mikrofon (Aufnehmen und Erlaubnis gebaut, siehe 6.9), „Hey Mello“ und Sprache zu Text auf dem PC | baut direkt auf dem Ton auf, der Treiber für HD Audio ist dann frisch |
| D1 | Teilen im selben Netz (Abschnitt 12, „Teilen“): Seite im Browser mit QR-Code oder Link, LocalSend, Quick Share, NyuOS zu NyuOS, Kollegen und Teams | direkt vor dem Drucken, denn beide brauchen dieselbe Gerätesuche im Heimnetz (mDNS). Kommt ohne WLAN-Treiber aus, ein Kabel zum Router genügt |
| P2 | Fotos mit NAS, Immich und Nextcloud verbinden, nur ansehen und automatisch sichern | die Gerätesuche aus D1 findet NAS und Immich. Braucht Netzlaufwerke über SMB, die in dieser Liste noch keinen eigenen Schritt haben: Fehlen sie dann noch, beginnt P2 damit. Löscht bei keiner Quelle etwas. Dazu „Platz schaffen“ auf diesem PC, Personen und Suche von Immich und die Suche mit Mello, die es seit M1 gibt |
| P9 | Bilder aus „Fotos“ in jedem Programm auswählen (Abschnitt 12) | direkt nach P2, denn erst dann gibt es Bilder, die nur bei Immich liegen. Der Dialog „Öffnen“ ist schon da, er lernt dafür auch, mehrere Dateien auf einmal zu wählen |
| J1 | „Musik“ (Abschnitt 12): Mediathek mit eigenen Dateien und eigenem Musikserver über OpenSubsonic und Jellyfin, Songtexte zum Mitlesen, Rückblick, Profil und Vorschläge ohne KI, Mello zum Raussuchen | braucht Ton (6.9) und den Speicher für Zugangsdaten aus P2 |
| J2 | „Musik“ mit Home Assistant: auf Lautsprechern im Haus spielen, PC von dort steuern, PC als Lautsprecher | direkt nach J1, die Verbindung zu Home Assistant gibt es seit M1. Sendspin muss bis dahin fertig sein, sonst kommt der Lautsprecher später |
| K1 | „Kontakte“ und das gemeinsame Adressbuch (Abschnitt 12, „Kontakte“): iCloud, Nextcloud, Synology und alles mit CardDAV, Dateien, Abgleich in beide Richtungen, dazu die Seite „Online-Konten“ (eigener Abschnitt in 12) | braucht den Speicher für Zugangsdaten aus P2. Vor der Mail-App und C1, weil beide dasselbe Adressbuch benutzen |
| W1 | Gemeinsamer Unterbau für unsere Apps unter Windows (Abschnitt 11, „Unsere Apps auch für Windows“): Installer, Unterschrift, Updates, Konten | entsteht mit „Fotos“ (P7) als erster App. „Kontakte“, „Musik“, „Mail“ und „Nachrichten“ folgen jeweils nach ihrem ersten Schritt |
| P7 | „Fotos“ auch für Windows (Abschnitt 12, „Fotos für Windows“) | dieselbe App, sobald sie mit P2 ansehen, sichern und Platz schaffen kann. Hängt an nichts, was NyuOS noch fehlt, und bringt früh Tester. Hält die NyuOS-Schritte nicht auf |
| Q1 | „Kennwörter“ (Abschnitt 12, „Kennwörter“): Tresor auf dem eigenen PC ohne Server, KeePass-Dateien, Einmalcodes, Übernehmen aus anderen Managern | braucht Setup, Unterschrift und Updates aus W1 und die Karte aus E1. Hält nichts auf |
| Q2 | „Kennwörter“: Ausfüllen in Firefox und Chrome, Eintippen in Programme | direkt nach Q1, braucht die Browser aus 9.2 und die Tastenkürzel aus T2 |
| Q3 | „Kennwörter“: freiwilliger Abgleich mit Vaultwarden, Bitwarden und UwULock | nach Q1, nutzt die Seite „Online-Konten“ aus K1 |
| Q4 | „Kennwörter“: Passkeys | nach Q2 und E2 |
| L1 | Bildschirme mit dem Handy erkennen (Abschnitt 12), im Browser ohne App, dazu Bildschirme drehen | braucht die Handy-Seite aus D1 und die Größe nach Zoll. Hält das Drucken nicht auf |
| 6.10 | Drucken und Scannen (Abschnitt 12, „Drucken und Scannen“), in fünf Teilen, die einzeln fertig werden: | gehört zum Alltag, Büroprogramme brauchen es |
| 6.10a | gebaut am 30.12.2026: Drucken als PDF, das Druckfenster und die Druckfunktionen für Windows-Programme | braucht keinen Drucker. Reicht für alles, was weiter unten „Drucken“ braucht |
| 6.10b | Echte Drucker: finden, hinzufügen, Aufträge, Seite in den Einstellungen | braucht die Gerätesuche aus D1. Am USB-Kabel erst mit der Bulk-Übertragung aus 8.2a oder 6.12a |
| 6.10c | Scannen: App „Scannen“ und Windows-Programme über WIA | braucht Suche und Seite aus 6.10b. Hält die Schritte danach nicht auf. Auffindbarer Text nutzt O1 |
| 6.10d | Alte Drucker und Scanner mit allen offenen Treibern, die wir mitliefern dürfen, jeder abgeschottet | nach 6.10b und 6.10c, am USB-Kabel erst mit der Bulk-Übertragung. Bis X3 kommen sie mit dem System, danach einzeln. Hält nichts auf |
| 6.10e | Versuch: Windows-Treiber abgeschottet, zuerst für Scanner | nach 6.10d und nur mit echten Geräten, die dort leer ausgehen. Danach entscheidet Mini, ob es weitergeht. Hält nichts auf |
| B1 | „Mail“ mit dem Kern von UwUMail (Abschnitt 12, „Mail und Kalender“): IMAP, SMTP, JMAP | Mail braucht jeder. Nutzt die Seite „Online-Konten“ aus K1. Braucht den Speicher für Zugangsdaten aus P2, die Browser aus 9.2 für die Anmeldung im Browser und das Drucken aus 6.10 |
| K2 | „Kontakte“ mit Google und Microsoft | direkt nach B1, dort entsteht die Anmeldung bei beiden im Browser |
| B2 | Kalender im selben Fenster, Termine auch an der Uhr, Einladungen, Kontaktansicht | baut auf den Konten aus B1 auf. Die Kontaktansicht liest das gemeinsame Adressbuch der App „Kontakte“ |
| U1 | Dokumentenarchiv (Abschnitt 12, „Dokumentenarchiv“): Papra, Paperless-ngx, UwUDocs, einen Netzwerkordner oder WebDAV (Nextcloud und andere) verbinden und aus Scannen, Drucken, Dateien, Teilen und Mail dorthin ablegen | nach B2, denn dann gibt es alle Stellen, an denen Dokumente entstehen. Braucht „Online-Konten“ aus K1 und den Speicher für Zugangsdaten aus P2 |
| U2 | Dokumentenarchiv durchsuchen und öffnen, in der Suche und in „Dateien“, dazu Mello | direkt nach U1. UwUDocs braucht dafür erst einen Lesezugang auf seiner Seite |
| U3 | Dokumentenarchiv für alle: Docspell, Teedy, Mayan EDMS, Papermerge, Readur, dazu CMIS und die offene Schnittstelle samt Beschreibungsdatei | nach U2, denn erst dann ist sie an drei Systemen erprobt. Danach braucht ein neues System keinen Umbau an NyuOS |
| N1 | NyuOS-App für iPhone und Android (Abschnitt 12, „NyuOS-App“): koppeln, teilen, am Handy bestätigen, Mello | benutzt Kopplung und Protokoll aus D1 und die Karte aus E1. Nach dem Drucken, weil das jeder braucht. Ab hier sind die Entwicklerkonten bei Apple und Google nötig |
| K3 | „Kontakte“ mit FRITZ!Box und Handy | das Handy braucht die App aus N1 |
| V1 | „Telefon“ (Abschnitt 12): anrufen und angerufen werden über mehrere VoIP-Zugänge, auch über die FRITZ!Box | nach K3, braucht Ton (6.9), Mikrofon (M2) und „Online-Konten“ samt Adressbuch aus K1. V3 (Anrufbeantworter, Gespräch zu dritt) folgt später und hält nichts auf |
| C1 | „Nachrichten“ mit Telegram und Matrix in einer Liste (Abschnitt 12, „Nachrichten“) | beide erlauben eigene Programme. Braucht den Speicher für Zugangsdaten aus P2 und Container aus A1. Die Verbinder nutzen von Anfang an die Schnittstelle, die mit C4 öffentlich wird |
| C2 | „Nachrichten“: Signal als gekoppeltes Gerät | baut auf C1 auf. Inoffiziell, kann nach Änderungen bei Signal ausfallen |
| L2 | Bildschirme erkennen mit Live-Bild, als Funktion der NyuOS-App | braucht L1 und die App aus N1 |
| 6.11 | Lebendige Hintergründe, erste Stufe | Videos brauchen 6.9, siehe Abschnitt 12 |
| 6.9b | Soundboard mit eigenen Klangdateien (Abschnitt 12, „Ton“): Tasten, Tastenkürzel, für sich selbst, das Gespräch und den Stream | nach den Kanälen im Mixer und dem gemischten Mikrofon, weil es beide benutzt |
| 6.12 | WLAN und Bluetooth, in drei Teilen, die einzeln fertig werden: | der Reihe nach, 6.12a und 6.12b hängen aber nicht aneinander |
| 6.12a | Bluetooth: koppeln, Tastatur, Maus, Controller, Akkustand, Seite in den Einstellungen und Liste im Kontrollzentrum (Abschnitt 12, „Bluetooth“) | braucht die Linux-Treiber nicht und kann deshalb vor WLAN kommen. Zum Testen reicht ein USB-Stick, den QEMU durchreicht. Danach gehen E3 und N2 |
| 6.12b | WLAN. Den ersten WLAN-Chip auch danach wählen, ob AirDrop darauf geht (Abschnitt 12, „Teilen“) | mit den ersten Linux-Treibern, die dafür nötige Schicht nutzt danach auch die Grafik. In der VM kaum zu testen, dafür braucht es einen echten PC oder einen durchgereichten USB-Stick |
| 6.12c | Bluetooth mit Ton: Kopfhörer, Boxen, Headsets mit Mikrofon | braucht 6.12a, Ton (6.9) und Mikrofon (M2). Grundlage für N3 und V2 |
| 6.12d | Beleuchtung mit OpenRGB (Abschnitt 12): zuerst Geräte am USB, danach RAM und Mainboard | USB-Geräte lassen sich an die VM durchreichen. RAM und Mainboard brauchen einen echten PC und kommen deshalb erst nach der Installation auf echter Hardware |
| E3 | Immurok IK-1: entsperren und bestätigen mit dem Finger | sein einziger Weg ist Bluetooth LE aus 6.12a, dazu ein gutes erstes Gerät zum Prüfen |
| N2 | NyuOS-App: Handy in der Nähe erkennen, Mitteilungen bei gesperrtem Handy | braucht Bluetooth aus 6.12a und einen kleinen Vermittler auf nyuos.de |
| C6 | „Nachrichten“: Teams mit Firmen- oder Schulkonto in der gemeinsamen Liste | nach N2, denn Teams meldet Neues nur an einen Server und nutzt dafür denselben kleinen Vermittler auf nyuos.de. NyuOS muss bei Microsoft als App angemeldet sein, wie später für OneDrive (P5) |
| D2 | Teilen ohne gemeinsames Netz: eigenes WLAN auf Zeit, Quick Share findet Geräte über Bluetooth | braucht 6.12a und 6.12b |
| D3 | AirDrop mit iPhone, iPad und Mac | sitzt tief im WLAN-Treiber, deshalb gleich nach D2. Beginnt mit einer Messung auf dem echten PC |
| D5 | AirDrop auf weiteren WLAN-Modulen: MediaTek MT7921/MT7922, Intel AX und BE, Realtek RTL8852 | baut auf D3 auf. Jede Familie kommt, sobald NyuOS ihren WLAN-Treiber hat, und hält nichts anderes auf |
| 6.13 | Virenschutz mit ClamAV als eigenem Dienst, siehe Abschnitt 19 | braucht Dienste aus 6.6 und TLS aus 6.7 für die Signaturen |
| 6.14 | Widgets auf Desktop und Sperrbild | baut auf der Gestaltung aus 6.1 auf |
| N3 | Handy am PC: Mitteilungen, Nachrichten, Anrufe, Akkustand, Klingeln, Fotos und Dateien. Dazu Scannen, Fernbedienung und eigene Befehle | nach N2. Braucht auch klassisches Bluetooth mit Ton (6.12c). Der Bluetooth-Teil geht beim iPhone ohne App. Vorher ein Versuch |
| C3 | „Nachrichten“: SMS vom Handy, auf Android auch Antworten auf andere Chats | zusammen mit N3, dieselben Daten in der gemeinsamen Liste |
| V2 | „Telefon“ über iPhone und Android | zusammen mit N3, dieselbe Bluetooth-Verbindung |
| N4 | Android-Apps in einem Fenster am PC | nach N3 und 9.3 (Video). Hält nichts anderes auf |
| **7.1** | Git, Python und Node.js ausprobieren, Fehlendes ergänzen | prüft Prozesse, Pipes und Netz mit fremden Programmen, die Installer gehen seit 6.6 |
| A3 | Protokoll mit Zurückrollen und feinere Rückfragen für KI-Agenten (Abschnitt 14) | mit Git und Node.js aus 7.1 haben Agenten wie Claude Code erst das Werkzeug für echte Arbeit. Kommt früher, wenn Mello schon vorher Dateien ändern soll |
| M3 | Mello ändert Dateien und Einstellungen | erst mit A3 lässt sich alles zurückrollen |
| **8.1** | Schreibtisch und Fenster aus dem Kernel in ein eigenes Programm (SK1 bis SK4 in Abschnitt 10, „Den Schreibtisch aus dem Kernel lösen“) | nach Office und den Programmen auf der Liste. Der Nachweis für Spiele (SG3) braucht es. Es muss vor dem ersten öffentlichen Stand fertig sein, weil danach andere auf der Schnittstelle aufbauen, und vor der 3D-Grafik, die das Zusammensetzen der Fenster umbaut |
| A4 | Eigener Bildschirm für KI-Agenten (Abschnitt 14) | erst nach 8.1, sonst entsteht er im Kernel und muss mit dem Schreibtisch noch einmal umziehen |
| 8.2a | SSD (NVMe, AHCI) und USB-Speicher | heute liegt auf echten PCs alles im Arbeitsspeicher |
| 8.2b | Btrfs mit eigenem Treiber, mit Rechten, Kompression, Änderungsprotokoll und Schutz bei Stromausfall (Abschnitt 16, „Btrfs als Dateisystem“) | Unterbau für Installation, Suche und Fotos. In der VM geht es schon ohne 8.2a, auf echte PCs kommt es erst danach |
| I1 | Ruhezustand im Arbeitsspeicher: Deckel zu, Deckel auf, weiterarbeiten (Abschnitt 12, „Ruhezustand“) | jeder Treiber muss sein Gerät danach neu einrichten können, darum erst nach SSD und USB-Speicher. Geht in QEMU zu testen |
| 8.2c | Vorhandene NTFS-Laufwerke lesen, danach auch beschreiben | wer von Windows kommt, bringt sie mit. Schreiben erst, wenn das Lesen sich bewährt hat |
| Z1 | Sicherung (Abschnitt 12, „Sicherung“): eigene Dateien verschlüsselt auf USB-Festplatte, NAS oder eigenen Server, ältere Stände zurückholen | braucht Schnappschüsse aus 8.2b, USB-Speicher aus 8.2a und die Zugangsdaten aus P2. Vor P3, denn bevor ein Abgleich löschen darf, soll es eine Sicherung geben |
| P3 | Fotos in beide Richtungen abgleichen, auch Löschen | erst mit einem Dateisystem, das einen Stromausfall übersteht (8.2). Vorher könnte ein halb geschriebenes Verzeichnis wie eine Löschung aussehen |
| P8 | Offene Schnittstelle für „Fotos“ (Abschnitt 12), Fassung 1 mit Beispielserver und Prüfprogramm | der Entwurf entsteht schon mit P2. Fest wird sie erst, wenn Löschen in P3 bewiesen ist, danach darf sie sich nicht mehr unverträglich ändern |
| E4 | TPM: schützt die PIN auch auf einem kopierten Laufwerk. Die PIN gilt schon vorher immer. Eilt nicht (29.12.2026) | erst seit 8.2 bleibt auf echten PCs etwas gespeichert. Derselbe Treiber dient danach Secure Boot und dem Nachweis eines unveränderten Systems |
| E5 | Fingerabdruckleser, eingebaut und über USB | Bulk-Übertragung ist mit den USB-Sticks aus 8.2 erprobt. Treiber je Chipfamilie, die verbreitetsten zuerst |
| 8.3 | Installation auf Festplatte, signierte Updates mit Rückweg, Startmanager und Rettungssystem. Damit gehen auch Änderungen am Systemdatenträger, siehe Abschnitt 17 | braucht 8.2 und 6.7 |
| I2 | Ruhezustand auf dem Datenträger, verschlüsselt, und von selbst nach einigen Stunden | nach 8.3, der Startmanager muss das Abbild finden |
| Z2 | Sicherung des ganzen PCs, Zurückholen im Rettungssystem, auch auf einen neuen Datenträger | braucht das Rettungssystem aus 8.3. Hält die erste öffentliche Fassung nicht auf |
| X2 | System und eingebaute Treiber auf der Seite „Updates“: vorbereiten, Neustart nur nach Wunsch, Wellen, Zurückziehen, Rückweg | gehört zu 8.3, das die signierten Updates und den Rückweg baut. X2 ist die Bedienung und die Verteilung dazu. Beide trennen von Anfang an Sicherheit, Fehlerbehebung und Funktion, sonst kann später niemand Funktionen zurückhalten und trotzdem sicher bleiben |
| Z3 | Restzeit für die Sicherung und das Einrichten von Updates beim Neustart | nach X2 und der Sicherung, vorher gibt es dort nichts zu zeigen |
| X3 | Einzelne Treiberpakete ohne Neustart: von selbst beim Anstecken, Liste „Alle Treiber“, Knöpfe im Geräte-Manager | nach X2. Zuerst für die Firmware von WLAN und Bluetooth (6.12a, 6.12b) und für 6.10d, danach E5. Bis dahin kommt das alles mit dem System |
| X4 | Firmware der Geräte selbst: UEFI, SSD, Dock | nach X3, erst nach Rückfrage beim LVFS. Hält nichts auf |
| 8.4 | Netzwerkkarten von Realtek und Broadcom (zuerst BCM57766, siehe „Mac mini 2014 als Testrechner“ in Abschnitt 16), mehrere Karten, mehrere Bildschirme, Fehlerberichte mit Zustimmung | was der Alltag auf echten PCs verlangt |
| I3 | Ruhezustand auf neueren Laptops ohne S3 (S0ix), dazu Mitteilungen und Sicherung im Schlaf | nach 8.4. Jedes Gerät muss einzeln sparsam werden, das geht nur auf echten Laptops |
| F1 | Farben je Bildschirm: Korrektur, Farbprofile, Abgleich nach Augenmaß, Nachtmodus (Abschnitt 12, „Monitorfarben abgleichen“) | gleich nach mehreren Bildschirmen auf echten PCs aus 8.4. Sitzt beim Zusammensetzen der Fenster, das 8.1 erst umzieht, und eine VM hat keinen eigenen Monitor zum Einstellen |
| F2 | Farben mit dem Handy abgleichen | braucht F1 und die Handy-Seite aus D1. Hält die erste öffentliche Fassung nicht auf |
| F3 | Farben mit einem Messgerät einmessen | braucht F1 und einen Treiber je Gerät. Prüft auch, wie gut F2 wirklich ist |
| F4 | iPhone direkt vor den Monitor halten, als Funktion der NyuOS-App | braucht F3 zum Einmessen der iPhone-Modelle und die App aus N1 |
| 8.5 | **Erste öffentliche Fassung:** NyuOS zum Installieren und der Kernel einzeln | siehe „Kernel und System getrennt“ |
| 8.6 | WLAN von Broadcom, zuerst BCM4360 (siehe „Mac mini 2014 als Testrechner“ in Abschnitt 16) | braucht die Schicht für Linux-Treiber aus 6.12b. Beginnt mit einem Versuch, denn einen fertigen offenen Treiber gibt es nicht. Hält die erste öffentliche Fassung nicht auf |
| C4 | Offene Schnittstelle für „Nachrichten“ (Abschnitt 12), Fassung 1 mit Beispiel und Prüfprogramm | an Telegram, Matrix und Signal erprobt. Erst nach der ersten öffentlichen Fassung kann jemand dagegen bauen |
| Z3 | Sicherung auf SFTP, S3 und über rclone, andere offene Backup-Programme anbinden, offene Schnittstelle | die Programme müssen dafür erst laufen, und gegen die Schnittstelle kann erst nach 8.5 jemand bauen |
| O2 | Suche im Inhalt von Dateien, dazu Text in Bildern und Scans (Abschnitt 13) | braucht das Änderungsprotokoll des Dateisystems aus 8.2, sonst müsste die Suche ständig alles neu lesen, und auf echten PCs einen Datenträger, auf dem der Index bleibt. Hält die erste öffentliche Fassung nicht auf |
| P5 | Fotos: OneDrive, Auswahl aus Google Fotos, Synology Photos direkt | hält die erste öffentliche Fassung nicht auf. OneDrive und Google brauchen eine Anmeldung von NyuOS als App |
| Y1 | Richtlinien am einzelnen PC (Abschnitt 17, „Einfügen in bestehende Netze“): `Registry.pol`, Vorlagen im Format ADMX, Editor wie `gpedit`, Schloss in den Einstellungen, `gpupdate` und `gpresult` | nach Etappe 6 und vor X5. Das Aussehen der Seite „Richtlinien“ ist freigegeben |
| X5 | Updates in Firmen, Vorgaben je Gerät (Abschnitt 12, „Updates in Firmen“): Arten, Aufschub, Fristen, Wartungszeit | nach Y1 und X2. Die drei Arten trennt schon 8.3 |
| Y2 | Beitritt zu einer vorhandenen Domäne: Anmeldung auch ohne Server, zentrale Richtlinien aus Active Directory und Samba AD. FreeIPA mit Beitritt und Anmeldung | nach Y1 und vor D4, X6 und K4. Der Beitritt kommt vorher als Bild |
| D4 | Teilen in Firmen (Abschnitt 12, „Teilen mit Kollegen“): Personen aus dem Verzeichnis, Vorgaben, Teilen-Server | nach Y2, vorher gibt es weder Verzeichnis noch zentrale Vorgaben. Der Teilen-Server braucht NyuOS Server (Abschnitt 18) |
| X6 | Updates für viele PCs im Admin Center: Gruppen, Freigabe, Stand, Update-Speicher | nach X5 und Y2, braucht NyuOS Server |
| K4 | „Kontakte“: Firmenverzeichnis zum Nachschlagen | nach Y2, dieselbe Anbindung an LDAP und Entra wie D4 |
| Y3 | NyuOS Server führt selbst eine Domäne, auch für Windows-PCs (Abschnitt 18) | nach Y2 und den Server-Ausgaben |
| 9.1, 9.2 | Sandbox und Browser: vorgezogen, stehen jetzt nach 6.6 | |
| 9.3 | Electron und WebView2: VS Code, Discord, Spotify. Mikrofon und Kamera | bauen auf Chromium auf |
| B3 | „Mail“: aufwendig gestaltete Mails vollständig anzeigen | braucht WebView2 aus 9.3, falls der Versuch mit Blitz vor B1 nicht genügt |
| C5 | „Nachrichten“: WhatsApp, Instagram, Slack und Teams mit Privatkonto auf ihrer eigenen Seite im selben Fenster, WhatsApp auf Wunsch auch über den inoffiziellen Zugang | braucht WebView2 aus 9.3. Vorher ein Versuch auf gewöhnlichem Windows |
| J3 | „Musik“: Apple Music in unserer Oberfläche, Spotify, YouTube Music, Tidal und Deezer auf ihrer eigenen Seite im selben Fenster | braucht WebView2 samt Kopierschutz aus 9.3 |
| J4 | „Musik“: Jam über alle Dienste | nach J3, braucht den Vermittler aus N2. Vorher ein Versuch auf gewöhnlichem Windows und Antworten der Dienste |
| P6 | iCloud Fotos über Apples eigenes Programm „iCloud für Windows“ | braucht MSIX (6.8), WinRT, Cloud-Dateien und wahrscheinlich WebView2. Ein früher Versuch mit der alten Fassung 7 geht schon, sobald die Installer aus 6.6 verlässlich laufen |
| H1 | Handy als Kamera ohne App (Abschnitt 12, „Handy als Kamera“): Seite im Browser, dazu Android-Handys mit eigenem Webcam-Modus am Kabel | direkt nach 9.3: Dort entstehen Kameraliste, Erlaubnis je Programm und Kameratreiber. Braucht außerdem Ton (6.9), Video lesen und die Kopplung aus D1 |
| H2 | Kamera in der NyuOS-App: Handy steht von selbst in der Liste, alle Kameras, Schreibtisch zeigen | braucht H1 und Bluetooth aus 6.12a. Baut auf der App aus N1 und N2 auf |
| P4 | iPhone mit iCloud Fotos und Android über die NyuOS-App | baut auf der NyuOS-App (N1, N2) und dem Abgleich aus P3 auf. Vorher ein Versuch, ob das iPhone auch im Hintergrund zum eigenen PC lädt |
| E6 | Gesicht mit Infrarotkamera, nur Kameras für Windows Hello | nutzt den Kameratreiber aus 9.3 |
| 10.1 | Grafiktreiber und Vulkan: vorgezogen, steht jetzt nach 6.3 | |
| S1 | Rechenzeit je Programm verteilen, Programme als Ganzes anhalten, Rangfolge am Datenträger (Abschnitt 12, „Spielmodus“) | Unterbau für den Spielmodus, braucht den SSD-Treiber aus 8.2. Direkt vor den ersten Spielen, hilft aber jedem PC unter Last |
| 10.2 | DXVK und vkd3d-proton, danach Steam, OBS Studio und erste Spiele | braucht 10.1 |
| G1 | Standardordner für Spiele: Seite „Spiele“, Launcher darauf einrichten (Abschnitt 12, „Standardordner für Spiele“) | braucht Launcher, die laufen (10.2), und umgeleitete Ordner aus 8.3. Vor S2, denn der Spielmodus erkennt Spiele auch an diesem Ordner |
| S2 | Spielmodus: Spiele erkennen, Hintergrund bremsen oder pausieren, Wirkung messen | erst mit echten Spielen aus 10.2 lässt sich zeigen, ob er etwas bringt |
| 10.3 | GPU-Berechnung: Blender, DaVinci Resolve | braucht 10.1 |
| H3 | Bildeffekte für jede Kamera: im Bild bleiben, Hintergrund weich oder ersetzt, Gesicht aufhellen, Reaktionen, nur Stimme | rechnet auf der Grafikkarte, deshalb nach 10.3 |
| M4 | Mello mit einem Modell auf diesem PC | größere Modelle brauchen 10.3, ein kleines geht früher, AVX ist da |
| 10.4 | Microsoft Office mit allen Programmen (siehe „Microsoft Office“ in Abschnitt 15), Photoshop, Premiere Pro | hängen an Installern, Diensten und Lizenzprüfung der Hersteller |

- GIMP, LibreOffice, Thunderbird und FL Studio kommen ab 6.10 an die Reihe, wenn Installer, Ton und Drucken da sind.
- Die Server-Ausgaben brauchen 8.1 bis 8.4, der Home Server zusätzlich einen Festplattenverbund.
- Die Einstellungen wachsen mit: Jeder Schritt bringt die Seiten für das mit, was er neu kann.
- Nach jedem Schritt laufen alle Tests, und die Webseite wird angepasst.
- Nach jeder Etappe prüft eine eigene Sicherheitsrunde, was neu dazugekommen ist.

### Kernel und System getrennt (Entscheidung vom 23.12.2026)

Es gibt zwei Dinge zum Herunterladen, beide aus demselben Quelltext:

| Paket | Inhalt | Für wen |
|---|---|---|
| **NyuOS** | Kernel, Windows-Bibliotheken, Schreibtisch, Einstellungen, Programme | alle, die ein fertiges System wollen |
| **NyuOS-Kernel** | Kernel, Startprogramm, Beschreibung der Systemaufrufe und ein kleines Beispielsystem, das startet und Text ausgibt | alle, die darauf ein eigenes System bauen wollen |

- **Heute** stecken Schreibtisch, Fenster und Startmenü noch im Kernel. Sie ziehen in Schritt 8.1 aus. Die Eingabezeile ist seit dem 24.12.2026 ein eigenes Programm.
- **Ab sofort** kommt nichts mehr in den Kernel, was nur unsere Oberfläche braucht. Was dort schon steht, wird gepflegt, aber nicht vergrößert.
- **Schutz bleibt gleich:** Fragen wie die der Firewall dürfen auch danach nur von einem Teil kommen, den Programme weder fälschen noch anklicken können. Die Regeln setzt weiter der Kernel durch.
- **Schnittstelle:** Die Systemaufrufe sind heute privat und ändern sich mit dem Kernel. Zur ersten öffentlichen Fassung werden sie beschrieben und bekommen eine Versionsnummer. Was darin steht, bleibt danach gültig, Neues kommt nur dazu.
- **Eigene Versionsnummer** für den Kernel, unabhängig vom System. Ein Test startet nur Kernel und Beispielsystem, damit die Trennung nicht wieder verloren geht.
- **Lizenz:** Der Kernel steht unter `GPL-2.0-or-later`. Jeder darf ihn nehmen, ändern und weitergeben, auch verkauft. Wer ihn weitergibt, muss den Quelltext samt Änderungen mitliefern. Mini hat am 26.12.2026 entschieden: Ausgenommen sind nur Programme, die Schnittstellen benutzen, die es auch bei Windows oder anderen Systemen gibt. Wer ein eigenes System direkt auf dem Kernel aufbaut, bekommt diese Erlaubnis nicht, anders als bei Linux. Vor der Veröffentlichung oder danach von einem Anwalt prüfen lassen.
- **Name und Logo** gehören nicht dazu. Ein fremdes System darf sagen, dass es auf dem NyuOS-Kernel aufbaut, sich aber nicht selbst NyuOS nennen.
- **Design auf Linux (Wunsch von Mini, 26.12.2026):** Farben, Schriften, Mauszeiger und Hintergründe aus NyuOS-Design als Paket für Linux-Oberflächen, unabhängig vom Kernel und von 8.1. Die ganze Oberfläche (Taskleiste, Startmenü) kommt frühestens nach 8.1 infrage und braucht eine eigene Anpassung an Linux. Noch nicht begonnen.

### Netzwerk und was darauf aufbaut

**Netzwerk nur zusammen mit Firewall.** Beides läuft in der VM. Dafür gilt:

- Von außen ist ab Werk alles zu. Nur Antworten auf eigene Verbindungen kommen herein.
- Wartet ein Programm auf Verbindungen, fragt eine eigene Karte. Ein Ja gilt für das ganze Programm, aber nur für Geräte im eigenen Netz, nie für das Internet. Bis dahin läuft es weiter, und von außen ist nicht einmal zu merken, dass es da ist. Wer nur annehmen darf, antwortet auf diesen Verbindungen und kommt sonst nicht hinaus.
- Win+N springt auf die Frage, Pfeile und Tab wechseln den Knopf, Enter bestätigt, Esc schließt ohne Antwort. Von selbst nimmt sich die Karte die Tastatur nie, vorausgewählt ist „Verbieten“.
- Nach außen darf ein Programm erst, wenn der Benutzer es erlaubt hat. Gefragt wird einmal je Programm, ändern geht in den Einstellungen.
- Die Frage hält kein Programm an, das nicht warten will (`firewall::seek`): Die Verbindung hängt dann im Netzstapel, und bis zu 16 UDP-Pakete je Anschluss bleiben liegen. Nach einem Ja gehen sie hinaus, nach einem Nein verfallen sie. Vorher stand der ganze Thread still, daran hing Chromes Netzwerkdienst. Wer nach eigener Frist aufgibt, bevor jemand antwortet, muss es danach noch einmal versuchen.
- Die Regeln setzt der Kernel durch, nicht das Programm oder seine Bibliothek.
- Kaputte Pakete kommen an, bevor eine Regel greift. Der Netzwerkcode behandelt jedes als feindlich und bekommt eigene Zufallstests.
- Eine Erlaubnis gilt für eine Datei mit genau diesem Inhalt. Erlauben kann nur ein Klick auf die Karte, die der Kernel selbst zeichnet. Regeln ändern nur die Einstellungen.

Aufbau: `os/netz` macht Pakete, TCP und Regeln und läuft auch in Tests auf dem Entwicklungsrechner, `kernel/src/network.rs` und `firewall.rs` binden es ein, `ws2_32` ist die Windows-Seite. Der Test `netz` spielt mit `os/gegennetz.py` ein ganzes Netz samt Angreifer nach, ohne das echte zu berühren. Beim normalen Start hängt die VM hinter QEMUs eigenem Router: Ein erlaubtes Programm erreicht von dort das Internet, aber auch das Heimnetz und diesen PC.

Netzwerkkarten: Neben VirtIO gibt es einen Treiber für Intel (`kernel/src/intel.rs`). Geprüft sind die 82574L und die 82576, die QEMU nachbildet, in den Tests `netz-82574` und `netz-82576`. Eingetragen, aber auf keinem Gerät geprüft sind 82583, I210, I211, I217 bis I219, I225, I226 und I350. Benutzt wird die erste gefundene Karte, auch wenn an einer anderen das Kabel steckt.

Es fehlen noch: Treiber für Karten von Realtek und Broadcom (beide in 8.4) und anderen Herstellern, Rundruf. Was als „eigenes Netz“ zählt, sagt der Router; in einem fremden WLAN sind das auch fremde Geräte, dafür braucht es später eine Unterscheidung wie „privat“ und „öffentlich“. Startet ein Programm ein anderes, das ins Netz darf, kann es darin schreiben und so dessen Erlaubnis benutzen.

Auch offen: Eine fremde Bibliothek im Ordner eines erlaubten Programms läuft mit dessen Erlaubnis. Die Systembibliotheken selbst lassen sich so nicht mehr ersetzen.

Auskunft und Zusätze (23.12.2026), beide ohne eigene Datei, der Lader setzt vorhandene Bibliotheken dafür ein:

- **`iphlpapi`** (`windows/sysmisc/src/adapters.rs`): Karten samt Loopback, Adressen, Nameserver, Wege und die Umrechnung zwischen Nummer, LUID, GUID und Name. Zähler stehen auf 0, die Geschwindigkeit gilt als unbekannt. Verbindungen anderer Programme verrät es nicht. Abgelehnt sind auch `ping`, Meldungen bei Änderungen und alles, was die Karte verstellt.
- **Überlappte Aufträge** (`kernel/src/network/requests.rs`, `windows/ws2_32/src/overlapped.rs`): Senden, Empfangen, `ConnectEx`, `AcceptEx` und `DisconnectEx` laufen weiter, während das Programm etwas anderes macht. Fertig melden sie sich über Ereignis, Rückruf oder einen Port (`CreateIoCompletionPort`), so arbeiten viele Server. Schließen, `CancelIo(Ex)` und das Ende des Threads brechen sie ab.
  - **Schutz:** Der Kernel schreibt das Ergebnis erst später in den Speicher des Programms und prüft ihn dann noch einmal. Ist er weg oder nur lesbar, endet der Auftrag mit einem Fehler. Je Anschluss gibt es höchstens 128 Aufträge, je Prozess 2048, insgesamt 8192. Der Platz am Port ist vorher reserviert, damit kein Ergebnis verloren geht.
  - **Auch dabei:** `TransmitFile` (der Kernel holt die Datei selbst, Stück für Stück), `WSARecvMsg` und `MSG_WAITALL`. Nach `DisconnectEx` oder `TransmitFile` mit TF_REUSE_SOCKET nimmt derselbe Anschluss eine neue Verbindung auf, die alte läuft auf einem anderen Platz aus. `GetQueuedCompletionStatusEx` nimmt beim Warten Rückrufe an.
- **`AFD`** (`kernel/src/network/afd.rs`, `nt/src/afd.rs`): Das Gerät `\Device\Afd` beantwortet genau eine Frage, `IOCTL_AFD_POLL`: Was ist an diesem Anschluss los? Node.js (libuv) und Rust (mio) warten so auf viele Anschlüsse gleichzeitig. libuv erkennt an SO_PROTOCOL_INFO, dass es das darf. Für die Abfragen gelten dieselben Grenzen und Prüfungen wie für andere Aufträge, und wer an einem Anschluss nicht lesen darf, erfährt nichts über ihn.
  - **Lehnt ab:** mehrere Anschlüsse in einer Abfrage, Rückrufe direkt am Gerät und alle anderen Aufträge an `AFD`.
  - **Offen:** Geprüft ist es mit eigenen Programmen, die genauso fragen wie libuv und mio. Python und Node.js selbst sind noch nicht ausprobiert, das kommt in Etappe 7.
- **IPv6** (`netz/src/ndp.rs`, `netz/src/stack.rs`): läuft im selben Paketstapel und hinter derselben Firewall wie IPv4, mit denselben Regeln je Programm. Die Adresse sucht sich NyuOS selbst aus dem Netz, das der Router ansagt. Ihr hinterer Teil ist nach jedem Start ein anderer Zufall, die Nummer der Karte steht nicht darin. Nameserver kommen ebenfalls aus der Ansage.
  - **Programme:** Winsock kann `AF_INET6`, auch einen Anschluss für beides zusammen (IPV6_V6ONLY), Aufträge im Hintergrund und Namen mit beiden Arten von Adressen. Auskunft gibt es in `iphlpapi`. Die Uhr nimmt IPv6, wenn IPv4 fehlt.
  - **Schutz:** Es zählt nur ein Router, solange er da ist. Zerteilte Pakete, Zusätze zwischen den Köpfen, Umleitungen und `ping` wirft NyuOS weg. Wer im selben Netz sitzt, kann sich trotzdem als erster Router ausgeben, das liegt an IPv6.
  - **Fehlt:** DHCPv6, mehrere Router, Gruppen für Programme (Multicast) und Übergänge für Netze ganz ohne IPv4 (NAT64). Die Einstellungen zeigen nur die Adresse für IPv4. Geprüft ist es nur am nachgebauten Netz, noch an keinem echten Router.
- **`mswsock`** (`windows/ws2_32/src/extra.rs`): `TransmitFile`, `WSARecvEx`, `WSARecvMsg` und `WSASendMsg`, während der Aufrufer wartet.
- **`wsock32`** (`windows/wsock32`): leitet alles nach `ws2_32` weiter, zählt aber anders. Nummer 12 ist dort `ioctlsocket`, in `ws2_32` ist es `inet_ntoa`. Firefox ruft über Nummern auf und bekam deshalb keine Verbindung. Es fehlen zehn alte Funktionen, darunter `getnetbyname`, `rcmd` und `rexec`.

Für den weiteren Ausbau nach der Prüfrunde festgehalten:

- Die Erlaubnis hängt heute an der Prozessnummer. Mit mehreren Benutzern und Diensten braucht sie eine eigene Identität.
- Die Karte wird ein eigenes Objekt, sobald es mehr als eine gibt (WLAN, VPN).
- Bei vielen Verbindungen ersetzen Tabellen die Durchläufe über alle Anschlüsse und feste Puffer die einzeln angeforderten Pakete.
- Eigenschaften wie Fristen und Puffergrößen ziehen in den Kernel um, damit ein weitergegebener Anschluss sie behält.
- Kernel und Bibliotheken rechnen überall mit Adressen für IPv6, IPv4 steht darin als `::ffff:a.b.c.d`.

Uhrzeit, Zeitzone und Zeitabgleich sind eingebaut, siehe „Zeit (2.3)“, ebenso Leitungen zwischen Programmen, siehe „Pipes“, und Textfelder mit Aussehen, siehe „RichEdit“.

Darauf bauen auf:

- **Verschlüsselter Zeitabgleich (NTS)**, damit niemand die Zeit fälschen kann. **Gebaut am 25.12.2026**, siehe „Zeitabgleich“ weiter unten. Voreingestellt ist „Automatisch“, als empfohlen markiert: der Server aus dem eigenen Netz, wenn es einen gibt, sonst die PTB, dann Cloudflare. PTB und Cloudflare können NTS und prüfen die Zeit gegen. Bei der Ersteinrichtung und in den Einstellungen lassen sich stattdessen Server aus dem eigenen Land, ein eigener oder gar keiner wählen. Die Server von Microsoft stehen nicht zur Auswahl.
- **Ersteinrichtung:** In jedem Schritt ist schon eine Antwort ausgewählt und als empfohlen markiert. Wer nur auf „Weiter“ klickt, bekommt ein gutes System.
  - **Gebaut am 30.12.2026** (`windows/einstellungen/src/setup.rs`, Aufruf `Einstellungen.exe /einrichten`): sechs Seiten für Tastatur und Zeitzone, Konto mit Kennwort und PIN, Name des PCs mit fliegenden Vorschlägen, Aussehen, Schutz und Fertig. Aussehen, Tastatur und Zeitzone gelten sofort, der Rest steht bis zum Ende in `Answers`. Darauf bauen Installer und Antwortdatei auf
  - Beim allerersten Start legt der Kernel `C:\Windows\Einrichtung.txt` mit „offen“ an und startet sie mit Administratorrechten, deshalb fragt keine Karte nach. Am Ende steht darin „fertig“. Wer von einer älteren Fassung kommt, hat die Datei nicht und sieht nichts davon
  - **Offen:** Sprache und Land wählen (bisher nur Deutsch), „Standard oder erfahren“, Netzwerk und Zeitserver, prüfen, ob der Name im Netz schon vergeben ist. Der Ordner des Kontos heißt nach dem Umbenennen weiter `C:\Benutzer\Nutzer`
- **Standard oder erfahren:** Die Ersteinrichtung fragt „Wie soll NyuOS eingestellt sein?“. Empfohlen und ausgewählt ist „Standard“. „Für Erfahrene“ stellt ein paar Dinge anders vor ein, zum Beispiel weniger Rückfragen, und zeigt sie dort gleich mit an. Ein Info-Knopf auf beiden Karten öffnet eine Liste mit wirklich allen Unterschieden nebeneinander. Sie entsteht aus denselben Daten wie die Einstellung selbst und kann deshalb nichts vergessen. Alle Funktionen gibt es in beiden Fällen, und das steht dort auch so, damit niemand glaubt, mit „Standard“ etwas zu verpassen. Es ist keine Betriebsart: Jeder Punkt steht einzeln in den Einstellungen und lässt sich immer ändern. Was nur Profis und Systemintegratoren brauchen, steht nur in den Einstellungen und nicht in der Einrichtung.
- **Rechtsklick (`desktop/popup.rs`):** Auf dem Schreibtisch, der Taskleiste, einem Programm darin und der Uhr öffnet das Loslassen der rechten Taste ein Menü, mit den Maßen der Programm-Menüs. Drin steht nur, was es schon gibt: Hintergrundbild, Darstellung, Konsole, alle Fenster ausblenden (auch mit Windows+D), Fenster nach vorn holen, neues Fenster, schließen, Lage und Anordnung der Taskleiste, Sekunden und Datum der Uhr, Uhrzeit kopieren, Uhr einstellen. Menüs können Untermenüs und Häkchen haben. Ansicht, Sortieren, Neu und Einfügen kommen mit dem Dateimanager (6.3), der Systemmonitor mit 6.2, Anheften später.
- **Untermenüs folgen der Maus (gebaut am 23.12.2026, `user32/src/menu.rs`):** Linien von der Maus zu allen vier Ecken des offenen Untermenüs spannen eine unsichtbare Fläche auf, bei jeder Bewegung neu. Solange die Maus darin bleibt, bleibt das Untermenü offen, auch über anderen Einträgen. Verlässt sie die Fläche auf einen anderen Eintrag, wechselt es sofort. Neben dem Menü bleibt es offen, und unter 4 Punkten Weg zählt noch keine Richtung. Das gilt für jedes Menü, auch für die geplanten auf Schreibtisch und Leiste.
- **Zeitzone suchen:** Statt der langen Liste steht in den Einstellungen nur die gewählte Zeitzone. „Ändern“ öffnet ein Suchfeld für Städte, Länder, Kürzel (NYC) und Zeitzonen (MEZ). Jeder Treffer zeigt Zeitzone, Uhrzeit dort und den Unterschied zu jetzt. Gebaut am 24.12.2026 mit rund 31.000 Orten von GeoNames (`daten/orte.txt`), deutschen Namen und den Kürzeln der Flughäfen. Die Ersteinrichtung nutzt dasselbe Feld. Offen: den gewählten Ort merken und anzeigen, Orte in Israel und Palästina.
- **Zeitzone von selbst:** Bei der Ersteinrichtung ergibt sie sich aus dem gewählten Land. Hat ein Land mehrere, fragt NyuOS nach. Für unterwegs lässt sie sich zusätzlich über die IP-Adresse oder den Standort erkennen. Das lässt sich abschalten, denn dabei erfährt ein Dienst, wo der PC gerade ist.
- **Art des Netzes erkennen** wie bei Windows: Domäne, privat oder öffentlich. Ein unbekanntes Netz gilt als öffentlich.
- **Abfrage beim ersten Verbinden:** In einem neuen Netz fragt NyuOS einmal, was für eines es ist. Der Bildschirm dahinter ist gesperrt, bis jemand antwortet oder die Verbindung trennt. „Öffentlich“ ist vorausgewählt und empfohlen. Eine Domäne wird von selbst erkannt und nicht erfragt. Die Antwort gilt für dieses Netz. In den Einstellungen unter Netzwerk steht oben, welches Netz gerade verbunden ist und welcher Art es ist, dort lässt sie sich auch ändern. Gebaut am 26.12.2026. NyuOS erkennt ein Netz an seinem Router wieder und merkt sich die Antwort in `C:\Windows\Netze.txt`. „Trennen“ gilt bis zum Verbinden oder Neustart.
- **Netzwerkfrage je Netzwerkart (Wunsch vom 26.12.2026):** Die Frage, ob ein Programm ins Netzwerk darf, kommt wie die Abfrage für Administratorrechte in die Mitte des Bildschirms. Dabei wählt man, ob es in privaten Netzwerken, Domänen und öffentlichen Netzwerken gilt, für beide Richtungen getrennt. Vorschlag: nach außen alle drei angehakt, von außen „Öffentlich“ nicht. Dafür muss NyuOS die Art des Netzes kennen, also gehört die Abfrage beim ersten Verbinden dazu. Gebaut am 26.12.2026 nach dem Entwurf `netzfrage.png` (`kernel/src/firewall.rs`, `kernel/src/desktop/rights.rs`). Esc heißt „diesmal nicht“ und wird nicht gemerkt. Wechselt das Netz, gelten für alle laufenden Programme sofort die Regeln des neuen. „Domäne“ wirkt erst mit dem Domänenbeitritt. Mehr erlauben geht auch aus den Einstellungen nur nach einem Ja auf der Karte. In der Regeldatei steht vorn eine Fassung, ein weiteres Feld (etwa die Identität eines Agenten, A1) braucht nur eine neue Nummer.
- **Wer war das? (Wunsch vom 28.12.2026):** Installationsprogramme löschen sich oft selbst, dann stand in der Liste nur noch „installer.exe“. Die Firewall merkt sich deshalb bei der Antwort den geprüften Hersteller und welches Programm es gestartet hat (Fassung 3 der Regeldatei). Die Einstellungen zeigen beides.
- **Fragen aus Glas (Wunsch vom 29.12.2026, Entwurf `fragen.png`, Variante A freigegeben am 29.12.2026):** Fragen der Firewall, der Administratorrechte, der KI-Agenten und des Virenschutzes sahen trist aus. Neu: Glas wie im Kontrollzentrum, Schimmer in der Farbe des Programms, großes Symbol in der Mitte, farbige Zeichen, Schalter statt Haken. Vorausgewählt bleibt das Nein. Den Pfad zeigt ein Klick auf den Hersteller, bei unbekanntem Hersteller steht er gleich da.
- **Zeichen für das Netzwerk (Wunsch vom 28.12.2026, Entwurf `netz.png`):** Es unterscheidet verbunden, verbindet sich, kein Internet und aus. Ob das Internet geht, merkt der Netzstapel an den Antworten von außen (`netz/src/outside.rs`), ohne selbst regelmäßig irgendwo anzufragen. Bleiben sie aus, klopft NyuOS bei den Zeitservern an.
- **Netzwerkadapter wie `ncpa.cpl` (Wunsch vom 26.12.2026):** eine Unterseite von „Netzwerk“ in den Einstellungen. Sie zeigt alle Adapter mit ihrem Zustand. Je Adapter lassen sich IP-Adresse, Subnetzmaske, Gateway und DNS automatisch beziehen oder selbst eintragen, getrennt für IPv4 und IPv6, dazu trennen und verbinden. Selbst Eingetragenes gilt nur im genannten Netzwerk oder überall. Antwortet das Gateway nicht, gelten nach 15 Sekunden wieder die alten Werte. `ncpa.cpl` öffnet die Seite. Mehrere Karten zugleich und Verbindungsgruppen folgen später. Gebaut am 27.12.2026 für IPv4 und eine Karte (`einstellungen/src/adapter.rs`, `kernel/src/adapter.rs`, `netz/src/manual.rs`). Gemerkt wird in `C:\Windows\Adressen.txt`, je Router oder für alle Netzwerke, und erst, wenn das Gateway geantwortet hat. Jede Änderung bestätigt man auf der Karte. Offen: IPv6 selbst eintragen oder ausschalten, mehrere Adressen, virtuelle Adapter. Entwurf `geraete-adapter.png`, von Mini für gut befunden. Dazu gewünscht: mehrere IP-Adressen je Adapter und Adressen unabhängig vom Adapter (virtuelle Adapter). Entwurf `mehrere-ips.png`, freigegeben am 26.12.2026.
- **Abfrage für Administratorrechte (gebaut, `kernel/src/rights.rs` und `kernel/src/desktop/rights.rs`):** Will ein Programm mehr Rechte, sperrt NyuOS den Bildschirm und fragt. Vor der Antwort geht nichts anderes. Der Kernel zeichnet die Abfrage selbst und nimmt nur echte Eingaben an. Programme sehen sie nicht, können nicht hineinklicken und nichts darüberlegen. Sie nennt Programm, Hersteller und Datei, vorausgewählt ist „Nicht erlauben“. Bei klassischen Programmen fragt sie „Administratorrechte geben?“ und sagt offen, dass niemand genau weiß, was das Programm tut, und dass es danach alles am System ändern darf. Weniger geht dort nicht, viele Installer brechen sonst ab. Die Einstellungen fragen nur für die eine Änderung, zum Beispiel „Konto „Tom“ anlegen“, und mehr erlaubt der Kernel dann auch nicht. Neue Programme sollen später genauso genau angeben können, was sie brauchen. Administratoren bestätigen mit einem Klick oder, wenn sie das so einstellen, mit PIN oder Kennwort. Andere brauchen PIN oder Kennwort eines Administrators. Hat niemand das Programm unterschrieben, steht eine Warnung dabei, und „Erlauben“ geht erst, wenn man „Ja“ eintippt, auch als Administrator. Das Eintippen lässt sich in den Einstellungen unter „Datenschutz & Sicherheit“ ausschalten, dann reicht ein Klick auf „Erlauben“. Ab Werk ist es an, und die Warnung bleibt immer stehen. Zum Ausschalten kommt dieselbe Abfrage, damit kein Programm es heimlich tun kann. Antwortet niemand, gilt nach zwei Minuten „Nicht erlauben“. Nach drei Nein in zehn Minuten fragt dasselbe Programm nicht mehr. Klicks und Tasten in den ersten 0,8 Sekunden zählen nicht.
  - **Wie bei Windows:** `ShellExecute` kennt „runas“ und fragt auch, wenn das Manifest `requireAdministrator` verlangt. `CreateProcess` scheitert dort mit Fehler 740, ein Nein ergibt 1223. Das gestartete Programm bekommt eine frische Umgebung und erbt keine Handles. Wer es gestartet hat, darf nur darauf warten.
  - **Unterschriften (gebaut am 25.12.2026):** Der Kernel prüft sie selbst (`kernel/src/signature.rs`, `os/zert`), auch mit Zeitstempel und einer zweiten Unterschrift neben der alten mit SHA-1. Stimmt sie, steht die Firma als Hersteller da und der Warnhinweis fällt weg. Sonst steht dabei, woran es liegt. Hat der Aussteller das Zertifikat zurückgezogen, gilt sie nicht mehr, außer ein Zeitstempel belegt, dass sie älter ist (siehe „Zurückgezogene Zertifikate“). Ist das nicht herauszufinden, steht die Firma trotzdem da. Programme, die nur ein Stammzertifikat von Microsoft bestätigt, bleiben unbekannt, denn die Liste kommt von Mozilla.
- **Taskleiste (gebaut, `desktop/bar.rs`):** Sie liegt unten, oben, links oder rechts. Start und Programme stehen getrennt, zusammen in der Mitte oder zusammen am Anfang. Sie kann sich ausblenden, bis die Maus den Rand berührt. Umstellen lässt sich alles per Rechtsklick und in den Einstellungen unter „Taskleiste“ (`ms-settings:taskbar`). Der Kernel bekommt es mit `NyuSetOption` (`OPTION_BAR`), und die Wörter 20 bis 23 von `NtUserGetDesktopInfo` nennen Arbeitsfläche und Aussehen. Vergrößerte Fenster, Menüs, Dialoge und `SPI_GETWORKAREA` richten sich danach. Ein Rechtsklick ändert es zuerst im Kernel, danach merkt es sich `Einstellungen.exe /merken` für den Benutzer.
- **Rückmeldung beim Öffnen (gebaut, `desktop/launch.rs`, Entwurf freigegeben am 29.12.2026):** Wer ein Programm öffnet, sieht sofort sein Symbol in Leiste oder Dock. Es hüpft, darunter läuft ein bunter Strich, und am Zeiger dreht sich kurz das Ladezeichen. Nach fünf Sekunden steht darüber „… startet noch …“. Endet es ohne Fenster oder stürzt es ab, schüttelt es sich, und der Grund steht darüber. Hat ein Programm nie ein Fenster, geht das Symbol nach 30 Sekunden. Es zählt auch, was ein Starter selbst startet. Bei „Weniger Bewegung“ steht nur ein blasser bunter Strich da, das Hüpfen allein schaltet `DOCK_HOPS` ab.
- **Kein Programm verschwindet still (Mini, 01.01.2027: „Das soll nicht möglich sein“, gebaut in `process.rs`, `Process::surprise`):** Beendet sich ein Programm mit einem Fehler, ohne dass der Benutzer es wollte, kommt immer eine Mitteilung mit Name und Fehlernummer, ein Klick zeigt das Protokoll. Kam nie ein Fenster, heißt sie „ist nicht gestartet“, war eins offen, „wurde unerwartet beendet“. Das gilt auch für Programme mit Fenstern, die aus der Eingabezeile gestartet wurden, und für solche aus mehreren Prozessen. Still bleibt es, wenn der Benutzer in den letzten 30 Sekunden dort geklickt oder getippt hat, wenn ein anderer das Programm beendet hat und beim Herunterfahren.
  - **Aus einem anderen Programm heraus:** Startet etwa Steam ein Spiel und endet das mit einem Fehler vor seinem ersten Fenster, kommt die Meldung auch. Nicht gemeldet werden Helfer vom selben Hersteller oder, ohne Angabe, aus demselben Ordner, denn viele enden immer mit einem Ergebnis.
  - **Offen:** Endet ein Programm mit offenem Fenster und Ergebnis 0, ist das von gewolltem Beenden nicht zu unterscheiden.
- **Beleuchtung mit OpenRGB (Wunsch vom 30.12.2026):** Tastatur, Maus, Lüfter, RAM und Mainboard leuchten, wie man will, ohne Programm des Herstellers. Grundlage ist [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), laut Projektseite unter GPL 2 oder neuer und damit passend zu unserer Lizenz. Vor dem Übernehmen die Lizenzdatei und die Köpfe der einzelnen Dateien prüfen.
  - **Eingebaut statt Zusatzprogramm:** eine Seite „Beleuchtung“ in den Einstellungen und ein Schalter im Kontrollzentrum. Von selbst übernimmt sie die Akzentfarbe und geht beim Sperren und im Ruhezustand aus, beides abschaltbar. Zuerst kommt ein Entwurf als Bild.
  - **Teil 1, Geräte am USB:** Tastaturen, Mäuse, Lüftersteuerungen und LED-Streifen. Die Gerätesprachen von OpenRGB laufen in einem eigenen Prozess mit wenig Rechten, nicht im Kernel.
  - **Teil 2, RAM und Mainboard:** Sie hängen am SMBus. Unter Windows braucht OpenRGB dafür den Treiber PawnIO, bei uns gibt der Kernel nur einzelne, bekannte Adressen frei.
  - **Vorsicht:** OpenRGB warnt selbst, dass früher einzelne Geräte kaputtgegangen sind, denn die Gerätesprachen sind nachgebaut. NyuOS spricht deshalb nur sicher erkannte Modelle an und probiert nie herum. Teil 2 ist aus, bis man ihn einschaltet.
  - **Für andere Programme:** Die Schnittstelle von OpenRGB (Port 6742) gibt es auch, zuerst nur auf dem eigenen PC.
- **Ton (Ausgabe gebaut am 29.12.2026, `kernel/src/sound.rs`):** Der Kernel mischt alle Programme mit 48000 Paaren in der Sekunde und 16 Bit und gibt sie einer Karte nach HD Audio. Umrechnen (Rate, Kanäle, Form) und die Schnittstellen von Windows liegen in `sysmisc/src/sound`: WASAPI, `waveOut` und `PlaySound`. Ein eingesperrtes Programm darf spielen, aber nicht die Lautstärke des PCs ändern. Aufrufe: `NyuOpenSound`, `NyuWriteSound`, `NyuControlSound`, `NyuQuerySound`. Höchstens 64 Ströme je Programm und 256 zusammen.
  - **Noch offen:** Lautstärke in Leiste, Kontrollzentrum und Einstellungen samt Tasten der Tastatur und Merken je Benutzer (erst ein Entwurf), Mitschneiden der Ausgabe, HDMI, Umstecken von Kopfhörern, mehrere Karten, ausschließlicher Zugriff, `dsound` und `xaudio2`.
  - **Mixer und Kanäle (Wunsch vom 29.12.2026, Entwurf `ton.png`, freigegeben am 29.12.2026):** Gebaut sind Gesamtlautstärke, ein Regler je Programm, die Tasten, das Zeichen in der Leiste, das Merken je Benutzer und die Kanäle mit Vorsortieren und Ziehen. Als Nächstes der Klang für Gespräch und Spiel. Es fehlt noch eine Seite in den Einstellungen. Einfacher als bei Windows, aber jedes Programm hat seinen eigenen Regler. Zuerst Gesamtlautstärke und Programme im Kontrollzentrum, dazu die Tasten der Tastatur und Merken je Benutzer.
    - **Kanäle:** Wer will, fasst Programme zu „Spiel“, „Gespräch“, „Musik“ und „System“ zusammen. NyuOS sortiert vor, Ziehen ändert es. Jeder Kanal lässt sich einzeln ausgeben, aufnehmen und wie ein Mikrofon an andere Programme weitergeben.
    - **Mehrere Ausgaben zugleich (Wunsch vom 29.12.2026, Entwurf `ausgaben.png`, freigegeben):** Kopfhörer und Boxen spielen gleichzeitig, jedes Gerät mit eigener Lautstärke. Verknüpfte Geräte werden zusammen lauter und leiser, der Abstand bleibt. Eine Tabelle legt fest, welcher Kanal wo zu hören ist, einzelne Programme dürfen abweichen. Der Mischer braucht dafür je Gerät eine eigene Summe. Jedes Gerät hat seine eigene Uhr, darum gleicht NyuOS kleine Unterschiede laufend aus, sonst laufen sie auseinander. Bluetooth kommt später an, die anderen warten auf Wunsch so lange. Mit 6.12c gehen auch Kabel und Bluetooth zusammen und zwei Bluetooth-Kopfhörer zugleich (Wunsch vom 29.12.2026): klassisch mit je einem eigenen Strom (A2DP), bei engem Funk mit weniger Qualität, mit LE Audio von Haus aus. Die Verzögerung meldet NyuOS den Programmen, damit Bild und Ton zusammenpassen. Klassische Kopfhörer bleiben auch in Gesprächen beim guten Klang (Wunsch vom 29.12.2026): NyuOS nimmt ab Werk ein anderes Mikrofon, wenn es eins gibt. Auf Freisprechen (HFP) schaltet es nur, wer das Mikrofon der Kopfhörer ausdrücklich wählt, und danach sofort zurück. Dort gilt das beste Sprachverfahren, das beide können, erst LC3 mit 32 kHz, dann mSBC mit 16 kHz, 8 kHz nur im Notfall. Versuch danach: AirPods klingen am Mac auch mit eigenem Mikrofon gut, vermutlich über AAC-ELD. Wie sich beide darauf einigen, ist nicht beschrieben und muss an echten Geräten beobachtet werden. Zwei Buchsen derselben Karte gehen nur getrennt, wenn sie eigene Wandler hat. Heute spielt eine Karte auf allen Buchsen dasselbe.
    - **Regler am Gerät:** Kanäle und Programme liegen auf Wunsch auf Reglern und Tasten eines MIDI-Mischpults oder Stream Decks. Zugewiesen wird durch Bewegen. Braucht USB-MIDI und beim Stream Deck dessen eigene USB-Sprache.
    - **Gespräch:** Regelung, die alle gleich laut macht, De-Esser gegen scharfe S-Laute, Rauschen wegnehmen. Dasselbe fürs eigene Mikrofon (M2).
    - **Equalizer for the microphone (Mini, 1 January 2027, mockup approved on 2 January 2027; built on 2 January 2027 except for the page of the noise gate and listening live):** „ich habe jetzt ein richtig beschissenes Headset-Mikrofon und ich möchte das quasi mit so einem Equalizer so ein bisschen anpassen können, Bass anpassen können, Höhen, Mitten“. Two levels on one page:
      - **Presets to click through:** for example natural, warm, clear, radio, less boom, less hiss. Each can be heard at once and is the starting point for fine tuning. Own ones can be saved, named, exported and imported
      - **Simple:** three sliders for bass, mids and treble. **Fine:** a curve with points to drag, each with frequency, gain and width, values can also be typed in. Behind it a live picture of the own voice, so one sees where it booms or hisses
      - **Noise gate (Mini, 2 January 2027):** „Wir sollten auch vielleicht 'nen eigenes Noise Gate mit einbauen.“ It closes the microphone while nobody speaks, so keyboard, fan and breathing between sentences are gone. Off by default
        - One line in the live level shows from where it opens, it can be dragged or typed in. "Suggest" measures the quiet room for a moment and sets it
        - It opens at once and closes softly, with a short hold and a lower threshold for closing, so that words are not cut off and it does not flutter. These values are under "Fine"
        - A small light shows open or closed, and the sample can be heard with and without it
        - Honest limit: while you speak, the noise can be heard too. Taking it out of the voice is the separate step "noise"
      - **Hearing it:** record a short sentence once, it plays in a loop while tuning, with a switch between before and after at the same loudness. Listening live is possible too, with a hint to use headphones because of feedback. The recording stays in memory and is gone when the page closes
      - **Suggest:** NyuOS listens to the sentence and proposes a curve, which can be changed afterwards. The same measurement as for microphones of unequal quality
      - **Where it works:** before any program gets the sound, so Discord, games and browsers need no setting. Saved per microphone and user, and switched with it. Off means the sound stays untouched. Order: noise, noise gate, equalizer, sharp S sounds, even loudness, then a limiter so that boosting never distorts
      - **Honest limit:** what a microphone does not record at all, an equalizer cannot bring back
      - **Order:** mockup first. The filters are simple and run with whole numbers in `os/klang` without added delay. The first version needs only the recording that is there, choosing between several microphones comes with USB audio
    - **Spiel:** hören, woher etwas kommt, und trotzdem natürlich. Das Spiel sieht 7.1-Lautsprecher, NyuOS rechnet sie für Kopfhörer um (HRTF). Leise Geräusche leicht anheben, laute Knalle abfangen. Rechnet das Spiel selbst schon für Kopfhörer, bleibt die Umrechnung aus. Die Verzögerung wird vorher und nachher gemessen.
    - Umrechnen gehört nicht in den Kernel, der bleibt beim Mischen mit ganzen Zahlen. **Gebaut am 29.12.2026:** „Alle gleich laut“, „Scharfe S-Laute dämpfen“, „Schritte und leise Geräusche anheben“ und „Laute Knalle abfangen“. Diese vier laufen doch im Mischer des Kernels: Sie rechnen nur mit ganzen Zahlen, kommen ohne `unsafe` aus (`os/klang`) und kosten so keine Verzögerung. Ein eigener Prozess dafür hätte jedes Stück einmal hin und zurück gereicht. Schalter stehen in den Einstellungen unter „Ton“. 3D-Ton, Rauschen und Entzerrer kommen außerhalb.
  - **Wer darf ans Mikrofon (Entscheidung vom 29.12.2026):** NyuOS fragt je Programm einmal, wie bei der Firewall, und merkt sich die Antwort. Ohne Ja hört das Programm nur Stille. Solange etwas aufnimmt, steht ein Mikrofon in der Leiste. Zeichen und Stummtaste kommen vorher als Bild. Gefragt wird nur ja oder nein, ein Mikrofon wählt man dort nicht. Standardmikrofon und Standardausgabe stehen auf der Seite „Ton“ und im Kontrollzentrum. **Gebaut am 30.12.2026** (`kernel/src/sound/ear.rs`, `kernel/src/hearing.rs`, `windows/sysmisc/src/sound`): Aufnehmen über HD Audio, WASAPI und `waveIn`, die Frage je Programm und Konto, das Zeichen in der Leiste, „Stumm“ im Kontrollzentrum und die Seite „Mikrofon“ in den Einstellungen. Ein echtes Mikrofon ist noch nicht geprüft. Offen: ein Mikrofon auswählen, USB und Bluetooth, mehrere zugleich.
  - **Stream-Mix, Musik leiser beim Sprechen, Stummtaste fürs Mikrofon (zugesagt am 29.12.2026):** Zuschauer bekommen eine eigene Mischung, getrennt von dem, was man selbst hört. Wenn jemand spricht, wird Musik auf Wunsch leiser und danach von allein wieder lauter, nie im Künstlermodus. Die Stummtaste wirkt in jedem Programm.
  - **Soundboard (Wunsch vom 30.12.2026):** Eigene Klangdateien liegen auf Tasten und spielen auf Klick, per Tastenkürzel oder über ein Stream Deck und MIDI-Pult. Dateien zieht man einfach hinein. NyuOS kopiert sie, damit eine Taste nicht stumm bleibt, wenn das Original verschoben wird.
    - **Wer hört es:** man selbst, die anderen im Gespräch und die Zuschauer, jedes einzeln schaltbar. Für das Gespräch mischt NyuOS den Klang zum Mikrofon dazu, Discord und Spiele brauchen dafür keine Einstellung. Ist das Mikrofon stumm, hören die anderen auch das Soundboard nicht.
    - **Je Taste:** Name, Bild oder Farbe, Lautstärke, Anfang und Ende, einmal oder als Schleife, nochmal drücken stoppt oder beginnt neu. Eine Taste stoppt alles. Alle Klänge werden von selbst gleich laut, abschaltbar.
    - **Board auf dem Bildschirm (Wunsch vom 30.12.2026):** Die Tasten liegen auf Wunsch als kleines Board über allen Fenstern, auch über Spielen im Vollbild. Es bleibt immer sichtbar, außer man stellt um, dass es verschwindet: nach dem Abspielen oder bis zum Tastenkürzel. Ein Klick darauf nimmt dem Spiel oder Programm nicht die Eingabe weg. Ort, Größe und Durchsichtigkeit sind frei, NyuOS merkt sie sich. Auf Wunsch fehlt es in Aufnahme und Stream. Auf dem Sperrbildschirm und über Sicherheitsfragen erscheint es nie.
    - **Formate:** zuerst WAV, MP3, FLAC und Ogg. M4A erst mit AAC aus Schritt 9.2a.
    - Braucht den eigenen Kanal im Mixer, das gemischte Mikrofon und den Stream-Mix. Nur selbst hören geht schon vorher. Zuerst kommt ein Entwurf als Bild.
  - **Mehrere Mikrofone zusammen (Wunsch vom 29.12.2026):** Zwei oder mehr Headsets an einem PC, alle hören dasselbe und reden mit. NyuOS mischt die Mikrofone zu einem, das Programme wie ein gewöhnliches Mikrofon sehen. Jedes hat seinen Regler, seine Stummschaltung und seine eigenen Klanghilfen vor dem Mischen, damit alle gleich laut sind. Sitzen beide nebeneinander, hört ein Mikrofon auch die andere Stimme: Das leisere wird dann gedämpft, sonst hallt es. Jedes Gerät hat seinen eigenen Takt, die Unterschiede werden laufend ausgeglichen, genau wie bei mehreren Ausgaben. **Ungleich gute Mikrofone (Wunsch vom 29.12.2026):** NyuOS misst beim Sprechen, wie jedes klingt, und gleicht das schlechtere von allein an das bessere an: Lautstärke, Rauschen, Dröhnen und Klangfarbe (Entzerrer). Das gute wird dafür nie schlechter gemacht. Abschaltbar je Mikrofon. Höhen, die ein Mikrofon gar nicht aufnimmt, etwa Bluetooth im Freisprechmodus, holt ein Entzerrer nicht zurück. Ob ein kleines offenes Modell sie auf dem eigenen Rechner glaubwürdig ergänzt, erst mit Aufnahmen ausprobieren, dann entscheiden. Braucht zuerst Aufnahme, USB-Audio und mehrere Ausgaben.
  - **Weniger Verzögerung (Zusage vom 29.12.2026):** Heute liegen im Mischer etwa 30 ms bereit. NyuOS regelt das selbst: kurz bei Spielen und Musikprogrammen, Ziel 10 ms oder weniger, sonst länger und sicher vor Aussetzern. Gibt es Aussetzer, wird es von allein wieder länger. Zum Einspielen in Musikprogrammen ein eigener kurzer Weg zur Karte (WASAPI mit kleinen Stücken, exklusiv, später ASIO). **ASIO gehört fest dazu (Entscheidung vom 29.12.2026):** NyuOS bringt einen eigenen ASIO-Treiber mit, der mit jeder Tonkarte und jedem USB-Gerät geht. FL Studio, Reaper und Cubase finden ihn von allein (Eintrag unter `HKLM\SOFTWARE\ASIO`), 32 und 64 Bit. Er nutzt denselben kurzen Weg zum Mischer, deshalb bleiben Discord und Spiele hörbar. ASIO-Treiber der Hersteller gehen nicht, sie bringen eigene Kerneltreiber mit. Vor dem Bau die Lizenz von Steinbergs ASIO-SDK und des Namens ansehen. Reihenfolge: Aufnahme, USB-Audio, kurze Stücke, dann ASIO. **Sich selbst hören (Wunsch vom 29.12.2026):** Wer in FL Studio oder Reaper sein Mikrofon mithört, soll sich sofort hören. Vorgabe vom Mikrofon bis zum Kopfhörer: unter 10 ms über USB oder Klinke, mit Stücken von 64 bis 128 Paaren. Auf diesem Weg nur Bausteine, die nicht vorausschauen, also kein Rauschfilter. Im Künstlermodus ist ohnehin alles aus. Zum bloßen Mithören ohne Effekte gibt es einen direkten Weg im Kernel oder, wenn das Gerät es kann, im Gerät selbst. Über Bluetooth geht das nicht, das sagt NyuOS dann. Die Verzögerung vorher und nachher messen, mit einem Kabel vom Ausgang in den Eingang, nicht nur ausrechnen.
  - **Künstlermodus (Wunsch vom 29.12.2026), wie der Filmmaker Mode am Fernseher:** Der Ton kommt so heraus, wie das Programm ihn liefert. Kein Angleichen, kein Dämpfen, kein 3D-Ton, kein Klang je Kanal. Ein Schalter für alles, dazu je Programm. Stufe 1 schaltet nur jede Bearbeitung ab. Stufe 2 gibt den Ton auch in seiner eigenen Abtastrate und mit 24 Bit an die Karte, statt alles auf 48000 Hz und 16 Bit umzurechnen. Spielt daneben noch etwas, etwa Discord oder ein Spiel, bleibt die Karte beim Format des Programms im Künstlermodus, und die anderen werden darauf umgerechnet. So bleibt die Musik unverändert, es kommt nur etwas dazu. Laufen zwei im Künstlermodus mit verschiedenem Format, gilt das erste. Spielen nur gewöhnliche Programme, wird gemischt wie immer. Nichts anderes darf ein Programm im Künstlermodus leiser machen. Musik bleibt auch ohne diesen Modus ohne Klangbearbeitung. Bei Programmen zum Musikmachen geht er von allein an (Wunsch vom 29.12.2026), etwa Reaper, FL Studio, Ableton Live, Cubase, Studio One, Bitwig, Pro Tools oder Audacity. Erkannt werden sie an einer Liste und daran, dass ein Programm unbearbeiteten Ton verlangt (WASAPI exklusiv oder `AUDCLNT_STREAMOPTIONS_RAW`, später ASIO). So braucht nicht jedes einen Eintrag. Er gilt nur für dieses Programm, die anderen behalten ihren Klang. Je Programm lässt er sich ausschalten, und das bleibt gemerkt. Auch die Automatik selbst hat einen Schalter: Ist sie aus, geht der Modus nur an, wenn man ihn selbst einschaltet. Der Schalter kommt vorher als Bild.
  - **Surround (Wunsch vom 29.12.2026):** Zuerst nimmt NyuOS Ton mit bis zu acht Kanälen von den Programmen an und rechnet ihn für Kopfhörer um („Richtung hören“). Danach die Ausgabe an echte Boxen mit 5.1 und 7.1, über Klinke und über HDMI. Boxen mit 2.1 bekommen Stereo, den Tiefton trennen sie selbst ab. „Richtung hören“ steht von Anfang an auf „Automatisch“, niemand muss sich darum kümmern (Entscheidung vom 29.12.2026): Es wirkt nur, wenn der Ton aus Kopfhörern kommt und das Spiel mehr als zwei Kanäle liefert. Stereo bleibt unverändert, so wird auch HRTF aus dem Spiel nicht doppelt gerechnet. Beim Umstecken wechselt es von allein. Ob Kopfhörer oder Boxen dran sind, sagen die Buchse der Tonkarte, das USB-Gerät oder Bluetooth. Lässt es sich nicht erkennen, etwa bei Boxen in der Kopfhörerbuchse, gilt eine einmalige Wahl, die sich NyuOS für dieses Gerät merkt. Ausschalten geht immer. Dasselbe gilt für Filme und Musik mit mehr als zwei Kanälen, mit jedem Kopfhörer (Wunsch vom 29.12.2026): 3D-Ton, der sich mit dem Kopf mitdreht, wie „Fest“ bei Apple. Kopfbewegungen werden dafür nicht gebraucht. Dolby Atmos selbst ist ein eigenes Format und nicht dabei. Offen und ohne Lizenzgebühren ist IAMF der Alliance for Open Media, bei Google und Samsung „Eclipsa Audio“. Das kommt später dazu, zuerst für eigene Dateien. Für die Umrechnung auf Kopfhörer vorher den offenen „Open Binaural Renderer“ und seine Lizenz ansehen, statt alles selbst zu bauen. Jeder Kopf hört anders: Ein Durchschnittskopf gilt von Anfang an, dazu gibt es ein paar Varianten zum Anhören und Auswählen (Zusage vom 29.12.2026). Wer nichts wählt, muss nichts tun.
  - **USB-Mischpulte und virtuelle Ausgänge (Wunsch vom 29.12.2026, Beispiel RØDECaster Pro II):** geht ohne Programm des Herstellers. Zuerst ein Treiber nach dem offenen Standard für USB-Audio, dafür braucht der USB-Treiber die Übertragung mit festem Takt. Dann erscheinen die Kanalpaare eines Geräts als eigene Ausgänge und Eingänge, zum Beispiel „Spiel“, „Musik“ und „Chat“, und jedes Programm bekommt auf Wunsch seinen eigenen. Welches Paar wie heißt, steht in einer kleinen Beschreibung je Gerät, sonst stellt man es selbst ein. Vorbild sind die Profile von ALSA und PipeWire. Kanäle und Kennungen am echten Gerät nachsehen. **Kanäle des Mixers darauf legen (Wunsch vom 29.12.2026, auch GoXLR):** „Spiel“, „Gespräch“, „Musik“ und „System“ gehen von allein auf die passenden Kanäle bekannter Geräte, und die Regler am Gerät stellen sie. Jede Zuordnung lässt sich ändern, die Automatik auch ganz abschalten, beides bleibt je Gerät gemerkt. Hat ein Gerät weniger Kanäle, teilen sich mehrere einen. Regelt das Gerät selbst, bleibt der Regler in NyuOS auf ganz laut, damit nichts doppelt leiser wird. Genauso beim Klang: Bearbeitet das Gerät ihn schon, soll NyuOS es nicht noch einmal tun. Ist es abgesteckt, geht alles wieder auf den üblichen Ausgang. Das GoXLR braucht außerdem eigene Befehle für Regler, Tasten und Licht, offenes Vorbild ist die „GoXLR Utility“ (Lizenz vor dem Übernehmen ansehen). Das Aussehen kommt vorher als Bild.
- **Uhrzeit mit 24 Stunden oder AM und PM (gebaut):** Gilt für Taskleiste, Kalender, Sperrbild und jedes Programm, das `GetTimeFormat` oder `GetLocaleInfo` fragt. `GetDateFormat`, `TIME_FORCE24HOURFORMAT` und Uhrzeitfelder verhalten sich wie bei Windows.
- **Kalender (gebaut in `desktop/calendar.rs`, Termine und Konten nach 6.7):** Ein Klick auf die Uhr in der Taskleiste öffnet einen Kalender mit Uhrzeit, Monat, Kalenderwochen und den nächsten Terminen, an jedem Bildschirmrand passend zur Leiste. Ein Klick auf den Monat zeigt das Jahr, „Heute“ führt zurück, Mausrad und Tasten blättern. In den Einstellungen lassen sich eigene Kalender verbinden: CalDAV (Nextcloud und die meisten E-Mail-Anbieter), Google, Microsoft und iCal-Adressen zum Lesen. Termine lassen sich anlegen und ändern und sind auch ohne Netz da. Zugangsdaten liegen verschlüsselt beim Benutzer. Voraussetzung sind TLS und HTTP. Für Google und Microsoft meldet man sich im Browser an (OAuth), dafür muss NyuOS bei beiden als Anwendung registriert sein.
- **Kennwortrichtlinien (Wunsch vom 24.12.2026, noch nicht gebaut):** Ein Administrator legt für alle Konten fest: Mindestlänge, ob Zeichenarten verlangt sind, Ablauf nach einer Zahl von Tagen, wie viele alte Kennwörter nicht wieder gehen, und nach wie vielen Versuchen wie lange gesperrt ist. Sperren nach zu vielen Versuchen kann NyuOS schon, nur nicht einstellbar. Ab Werk gilt die empfohlene Einstellung und ist als solche gekennzeichnet. Geprüft wird im Kernel beim Setzen des Kennworts, damit kein Programm die Regeln umgeht. Die Aufrufe von Windows dazu (`NetUserModalsGet`, `net accounts`) zeigen dieselben Werte. Das Aussehen in den Einstellungen kommt vorher als Bild.
- **WLAN teilen:** In den Einstellungen unter Netzwerk zeigt „Teilen“ das Passwort und einen QR-Code zum Scannen, vorher bestätigt man sich mit PIN oder Kennwort. Das geht bei jedem WLAN mit gemeinsamem Passwort, auch wenn der PC zu einer Domäne gehört. Meldet man sich im WLAN mit eigenem Benutzernamen an (WPA-Enterprise), gibt es kein „Teilen“, denn das sind persönliche Zugangsdaten.
- **Zeitserver im eigenen Netz:** Nennt der Router einen per DHCP (Option 42, bei IPv6 Option 56), nimmt „Automatisch“ ihn in Domänen- und privaten Netzen von selbst. In öffentlichen Netzen wird er ignoriert, denn dort könnte ihn jeder unterschieben. Seine Zeit wird gegen einen Server mit NTS wie die PTB geprüft, bei großer Abweichung gilt sie nicht.
- **Fehlerberichte:** Abstürze und Protokoll an uns senden. Nur nach Zustimmung, mit Vorschau, und aus heißt aus.
- **Bei der Entwicklung helfen (Mini, 31.12.2026):** Wer will, schickt uns ein paar Angaben über sein laufendes System, damit wir Fehler finden und NyuOS besser machen. Freiwillig, ab Werk aus, getrennt von den Fehlerberichten einschaltbar
  - **Wofür:** nur um Fehler zu finden und zu beheben und um zu entscheiden, woran als Nächstes gearbeitet wird. Keine Profile, keine Werbung, kein Verkauf, keine Weitergabe. Das steht kurz neben dem Schalter und in den Datenschutzhinweisen
  - **Was:** Fassung von NyuOS, Modell der Hardware und welche Treiber fehlen, Abstürze, Fehlercodes, Dauer von Start und Aufwachen, welche Windows-Funktionen Programmen fehlen, grob gezählt, welche Teile von NyuOS benutzt werden
  - **Nie:** Dateien und ihre Namen, Texte, Suchen, Webseiten, Tasten, Konten, PC-Name, Netzwerke, Seriennummern und Standort. Namen fremder Programme nur, wenn man das eigens erlaubt
  - **Kein Wiedererkennen:** keine feste Kennung. Die IP-Adresse wird nicht gespeichert. Selten Vorkommendes wird erst ausgewertet, wenn genug andere PCs dasselbe melden
  - **Alles sichtbar:** „Was wird geschickt?“ zeigt den genauen Inhalt vor dem Senden, dazu eine Liste von allem, was schon hinausging. Der Code zum Sammeln und der Empfänger sind offen. Zusammengefasste Ergebnisse veröffentlichen wir
  - **Fragen:** einmal am Ende der Ersteinrichtung mit zwei gleich großen Knöpfen, danach nie wieder von selbst. Ausschalten wirkt sofort und verwirft, was noch wartet. In einem Bereich einer Firma und im Büro wird nichts gesammelt
  - **Passt zu „Kein Tracking“:** Ohne Zustimmung geht weiter nichts hinaus. Mit dem Einbau werden Webseite, README und „Sicherheit und Datenschutz“ im selben Zug genauer
  - **Vorher klären:** eigener Server in der EU, wie lange etwas aufgehoben wird, Datenschutzhinweise von jemandem prüfen lassen, der sich damit auskennt
  - **Schritte:** NU1 klickbarer Entwurf, NU2 Fehlerberichte, NU3 die übrigen Angaben

Bis dahin entwickeln wir in der VM. Der echte PC ist wieder dran, wenn Netzwerk und die wichtigsten Funktionen stehen.

Bis Etappe 3 ist es ein forderndes, aber machbares Soloprojekt. Der Weg bis Etappe 9 kann Jahre dauern. Große Programme wie Chrome oder Adobe und aktuelle Spiele sind allein kaum zu schaffen.

### Weg zu möglichst allen Programmen (Entscheidung vom 25.12.2026)
Bisher zeigte jeweils ein Programm, was fehlt. Das findet Lücken zu zufällig: Die Nachrichten `WM_WINDOWPOSCHANGING` und `WM_WINDOWPOSCHANGED` fehlten ganz, und erst Firefox fiel damit auf. Deshalb kommen drei Dinge dazu:

1. **Wines Tests auf NyuOS.** Die Tests von Wine beschreiben, wie sich Windows verhält, und laufen auch auf echtem Windows. Übersetzt werden sie unverändert als eigene Programme und nur in der Test-VM gestartet. Reihenfolge: `ntdll`, `kernel32`, `user32`, `gdi32`, `advapi32`, danach `ole32`, `shell32`, `comctl32`, `ws2_32`. Die Zahl der bestandenen Prüfungen je Bibliothek steht in der Tabelle unten und darf nicht sinken.
2. **Bauen nach Häufigkeit.** Eine Auswertung liest aus vielen verbreiteten Programmen, welche Funktionen sie brauchen, und vergleicht das mit unseren. Zuerst kommt, was den meisten fehlt.
3. **Kern selbst, Randteile von Wine.** Kernel, `ntdll`, `kernel32`, Fenster, Zeichnen, Sicherheit und alles Sichtbare bleiben eigene in Rust. Für große Randteile (Verbunddateien und Installer, alte Browser-Teile, Medien, Druck, seltene COM-Bibliotheken) dürfen es die von Wine sein. Zuerst eine zur Probe: läuft sie auf unserem Kernel, wie viele Änderungen braucht sie, wie viele ihrer Tests besteht sie?

**Regeln dafür:** Wine steht unter der LGPL 2.1 oder neuer. Übernommenes behält seine Lizenz, liegt in einem eigenen Ordner mit Quelle und Fassung, und Änderungen daran bleiben klein. Eine Bibliothek von Wine darf keine Schutzgrenze umgehen, Rechte prüft weiter der Kernel. Programme mit eigenen Windows-Treibern und viele Anti-Cheat-Systeme laufen auch so nicht.

**Der Kernel bleibt dabei unabhängig:** Kein Code von Wine kommt in den Kernel, und der Kernel richtet sich nicht nach Wine. Fehlt einer übernommenen Bibliothek etwas, bekommt der Kernel es so, wie Windows es hat. Linux-Programme laufen später über eine zweite Tabelle mit Linux-Systemaufrufen auf demselben Kern, nicht über die Windows-Bibliotheken.

**Erster Stand (26.12.2026, nur 64 Bit):** Von 118 Testdateien aus sechs Bibliotheken lassen sich 98 übersetzen. Aus `kernel32` liefen 199 Prüfungen, davon 178 richtig, aber 24 der 30 Programme starteten gar nicht erst, weil ihnen eine Funktion fehlte. Bei `advapi32` fehlte sechs von zehn Programmen etwas zum Starten, geprüft wurde dort noch nichts. Zusammen fehlen rund 440 verschiedene Funktionen. Sie werden zuerst gebaut, die häufigsten vorneweg. Die Zahl der richtigen Prüfungen darf danach nie sinken.

| Wines Tests, 64 Bit | vorher: Prüfungen / falsch / abgestürzt / nicht fertig | Stand 26.12.2026 |
|---|---|---|
| `kernel32` (30 Programme) | 49.926 / 3.854 / 16 / 3 | 2.341.538 / 605 / 7 / 1 |
| `advapi32` (10 Programme) | 0 / 0 / 5 | 288 / 66 / 3 |
| `gdi32` (12 Programme) | 11 abgestürzt | 1.553.767 / 13.976 / 2, davon 13.938 in `bitmap` |

**Als Nächstes dort, nach Wirkung:** symbolische Verknüpfungen und der Rest der Dateifunktionen (`ReplaceFile`, `ReOpenFile`, verteiltes Lesen), `PAGE_GUARD`, Aktivierungskontexte, Debugger-Schnittstelle, `GetWriteWatch`, Codepages 932 und 936, `CreateThreadpool`. Danach `ntdll`, `kernelbase` und `user32`.

## 7. Rechtliche Regeln

- Nur öffentliche Dokumentation, eigene Tests und freien Code verwenden.
- Niemals geleakten Windows-Quellcode ansehen oder nutzen.
- Keine Microsoft- oder Apple-Dateien mitliefern.
- Bei jedem übernommenen Code Herkunft und Lizenz notieren.
- Im Kernel nur Code verwenden, der mit GPLv2 vereinbar ist (z. B. MIT, BSD). Code, der nur unter Apache 2.0 oder nur unter GPLv3 steht, passt nicht mit GPLv2-Linux-Treibern zusammen.

## 8. Noch offen

| Frage | Vorschlag |
|---|---|
| Referenz-PC | Gerät mit AMD- oder Intel-Grafik und einem WLAN-Chip, der auch AirDrop kann (Vorschlag: MediaTek MT7925, siehe „Teilen“ in Abschnitt 12), nicht der Alltagsrechner |
| Markenprüfung für „NyuOS“ und die Namen der Apps (NyuPhotos, NyuMail …) | vor der Veröffentlichung bei DPMA und EUIPO nachsehen. Ähnlich: Universität NYU, NayuOS |
| Regeln für Name und Logo | Was fremde Systeme auf unserem Kernel sagen dürfen, zusammen mit der Markenprüfung klären |
| Testliste | Entwurf in Abschnitt 10, noch zu bestätigen |
| Adobe | Welche Programme genau? Annahme: Photoshop und Premiere Pro |

## 9. Größte Risiken

1. **Umfang:** Etappen klein halten, nichts vorziehen.
2. **Treiber:** lange in der VM bleiben, dann nur ein Referenz-PC.
3. **Eigene Bibliotheken:** Windows hat zehntausende Funktionen. Was fehlt, suchen Wines Tests und eine Auswertung vieler Programme, statt auf den nächsten Absturz zu warten (Abschnitt 6). Große Randteile kommen von Wine.
4. **Dauerpflege:** Wine, Mesa und portierte Treiber ändern sich ständig. Eigene Änderungen daran klein halten.

## 10. Testliste (Entwurf)

Grundlage: installierte Programme plus Wunschprogramme. Die Einstufung ist eine Schätzung und noch nicht getestet.

| Stufe | Programm | Was es prüft |
|---|---|---|
| A: Einstieg | 7-Zip | Konsole (`7z.exe`), später Fenster und Dateien |
| B: Alltag | NanaZip | Abkömmling von 7-Zip mit neuer Oberfläche: MSIX-Paket, XAML Islands, Einträge im Kontextmenü |
| A | Git, Python, Node.js | Prozesse, Pipes, Dateisystem, Netzwerk |
| A | Notepad++ | klassische Windows-Oberfläche, Installer |
| B: Alltag | VLC | Video, Audio |
| B | Audacity | Audioaufnahme und -wiedergabe |
| B | ONLYOFFICE | große Oberfläche, Schriften, Drucken |
| B | Zen Browser | Browser, Sandbox, Netzwerk |
| B | Discord, VS Code | Electron, Mikrofon, automatische Updates |
| B | Spotify | Chromium-Oberfläche, Kopierschutz |
| B | Claude (Desktop-App) | Electron, MSIX-Paket, Anmeldung über den Browser |
| C: Kreativ und 3D | **FL Studio** | Audio mit niedriger Latenz, Plugins, Lizenzprüfung |
| C | Serum | VST-Plugin in FL Studio |
| C | Blender | OpenGL/Vulkan, GPU-Berechnung |
| C | OBS Studio | Bildschirmaufnahme, Video-Encoder |
| C | osu!(lazer) | .NET, 3D-Grafik, niedrige Latenz |
| C | Steam | Store, Downloads, Spielstart |
| D: Endgegner | **DaVinci Resolve** | GPU-Berechnung (CUDA/OpenCL), Video-Codecs |
| D | **Adobe Photoshop, Premiere Pro** | Creative-Cloud-Installer, Lizenzdienste, GPU |
| Wunsch | **Valorant** | nur mit Unterstützung durch Riot |

Bewusst nicht auf der Liste: Gerätesoftware der Hersteller (Logitech G HUB, SteelSeries GG, Elgato Stream Deck, RODECaster), weil sie eigene Treiber oder direkten Gerätezugriff braucht. Docker Desktop steht seit dem 30.12.2026 auf der Liste, aber weit hinten.

### Hinweise

- **DaVinci Resolve** gibt es auch für Linux. Später beide Fassungen testen und die bessere nehmen. Laut NixOS-Wiki unterstützt die kostenlose Linux-Version H.264/H.265 nur teilweise und AAC gar nicht.
- **FL Studio** läuft laut Berichten unter Wine, neuere Versionen brauchen teils einen Wine-Patch.
- **OBS Studio** (Testprogramm, Wunsch vom 26.12.2026): Der erste Test kommt, sobald Ton (6.9) da ist: installieren, starten, Szene mit Bild und Text anlegen, mit dem Software-Encoder x264 aufnehmen. Dafür braucht es Qt 6 und Direct3D 11, das hier zuerst ohne Grafikkarte rechnen darf. Danach Bildschirm- und Fensteraufnahme (`DXGI`-Duplizierung, `Windows.Graphics.Capture`), Mikrofon und Systemton (WASAPI), Encoder der Grafikkarte (10.1), Streamen, Browserquelle (Chromium), Erweiterungen und virtuelle Kamera. Beschlossen am 26.12.2026: Wer den Bildschirm aufnimmt, braucht bei uns eine Erlaubnis, und Kennwortfelder und Rechteabfrage bleiben in der Aufnahme schwarz. Die Spielaufnahme schiebt eine Bibliothek in fremde Prozesse und geht deshalb nur, soweit die Schutzgrenzen es zulassen.
- **Claude** (Testprogramm, Wunsch vom 26.12.2026): gemeint ist die Desktop-App für Windows. Der erste Test kommt mit Electron (9.3): installieren, anmelden, chatten, eine Datei anhängen. Für Firmen gibt es sie als MSIX-Paket, für alle anderen als Setup. Cowork kommt zuletzt, denn es braucht Administratorrechte, einen eigenen Dienst und die Windows-Funktion „VM-Plattform“ ([Anthropic](https://support.claude.com/en/articles/12622703)).
- **Photoshop** 2021 und 2025 ließen sich laut Berichten von Anfang 2026 mit gepatchtem Wine installieren, noch experimentell. Für Premiere Pro ist der Stand nicht geprüft.

### Pflichtprogramme (Wunsch vom 23.12.2026)

Das sind die Programme, die die meisten Leute benutzen. Sie sollen auf jeden Fall laufen, sonst wechselt niemand. Eine verlässliche Rangliste der Installationen gibt es nicht, die Auswahl ist eine Einschätzung.

| Bereich | Programme | Was dafür vor allem fehlt |
|---|---|---|
| Browser | Chrome, Firefox, Zen Browser, Brave, Opera, Edge | Dateien und Pipes am Port, Sandbox, 3D-Grafik. Daran hängen über Electron und WebView2 viele andere Programme |
| Büro | LibreOffice, ONLYOFFICE, Thunderbird, Adobe Acrobat Reader | Installer (MSI), Drucken, bei Acrobat eine Sandbox |
| Büro | Microsoft Office (Microsoft 365) | **Ziel (24.12.2026):** Das offizielle Installationsprogramm von Microsoft läuft, und alle Office-Programme arbeiten danach wie unter Windows. Braucht eigenen Installer (Click-to-Run), Dienste, Lizenzprüfung. Sehr schwer, bis dahin Office im Browser |
| Reden | Discord, WhatsApp, Teams, Zoom, Telegram, Signal | Electron oder WebView2, Mikrofon, Kamera, Benachrichtigungen |
| Musik und Video | Spotify, VLC, iTunes, FL Studio | Ton, bei Spotify Kopierschutz, bei FL Studio wenig Verzögerung, Plugins und Lizenzprüfung |
| Spiele | Steam, Epic Games Launcher, Minecraft | 32-Bit-Programme, 3D-Grafik, Ton |
| Bilder und Aufnahme | GIMP, Paint.NET, OBS Studio, Audacity | .NET, Ton, Bildschirmaufnahme |
| 3D und Videoschnitt | Blender, DaVinci Resolve, danach Photoshop und Premiere Pro | GPU-Berechnung, bei Adobe dazu Installer und Lizenzdienste der Creative Cloud |
| Werkzeuge | 7-Zip, NanaZip, Notepad++, PuTTY, WinRAR, WinSCP, FileZilla, KeePass, Everything | 7-Zip, Notepad++ und PuTTY laufen schon |
| Entwicklung | VS Code, Git, Python, Node.js | Dateien und Pipes am Port, `AFD`, Electron |

- Die Reihenfolge richtet sich danach, was viele andere freischaltet: 32-Bit und Installer, Ton, dann Chromium. Wann was gebaut wird, steht in Abschnitt 6.

**Als Nächstes sollen laufen (Mini, 30.12.2026).** Diese Liste geht der Tabelle darunter vor. Installiert und ausprobiert wird in der Test-VM, anmelden tut sich nur Mini.

| Platz | Programm | Stand | Was noch fehlt |
|---|---|---|---|
| 1 | Spotify | Installer läuft durch, das Programm startet nicht | `Windows.Data.Json` und weitere WinRT-Klassen, Abspielen mit Kopierschutz |
| 1 | UwUMail | Installiert, startet und zeigt sein Fenster (31.12.2026) | Sonderzeichen und das Symbol neben der Uhr gibt es seit dem 1.1.2027, hier noch nicht nachgesehen |
| 1 | Claude | Setup bricht ab | der Weg als MSIX-Paket mit Administratorrechten, sonst .NET |
| 1 | .NET | Konsole und Windows Forms laufen mit Wine Mono | WPF, Angebot zum Laden, siehe Abschnitt 21 |
| 2 | Zen Browser | läuft | dieselben Hilfsprozesse wie bei Firefox, Videos mit H.264 (9.2a) |
| 2 | Microsoft Edge | Lässt sich installieren und zeigt seine Startseite (31.12.2026) | Aktualisierung (`0xc06d007f`), Seiten aus dem Netz prüfen, danach dasselbe wie bei Chrome |
| 2 | Discord | its starting window opens (Jan 2, 2027). Nobody has signed in yet, so chats, calls and the microphone are not checked | Electron, Mikrofon, Aktualisierung |
| 2 | WhatsApp Web | noch nicht ausprobiert | läuft im Browser: QR-Code zeigen, verbunden bleiben, Mitteilungen, Dateien, Sprachnachrichten (Mikrofon, Opus). Danach als eigenes Fenster in „Nachrichten“ (C5). Den Code scannt nur Mini |
| 2 | NanaZip (Mini, 1.1.2027) | The real MSIX package 7.0.1935.0 installs by double-click or command and leaves nothing behind when removed. `NanaZipC`, `K7C` and `7z` list, test, pack and unpack ZIP and 7z in the console, with equal checksums. `NanaZipG` does the same with its own windows (Jan 2, 2027). The file manager stops with "K7ModernInitialize Failed" | The main window is made with XAML Islands (`Windows.UI.Xaml`, step U11 in section 20), so it waits for that decision. File types and the context menu of a package are not registered yet, the package identity (U5) is missing too |
| 2 | VLC | plays H.264, VP9 and MP3 with picture and sound, also full screen and paused (Jan 2, 2027). It draws through GDI on the processor, `opengl32` and `d3d9` are missing. Open: in the test VM the sound has gaps of about 0.1 s, more when the PC is busy, the cause is not found yet; the privacy dialog of the first start does not get the keyboard; subtitles (`usp10` is there now, but nobody has looked at them in VLC yet) | Installer, Bild ohne Grafikkarte, Ton. VLC bringt seine Decoder selbst mit |
| 2 | Git, Visual Studio Code | Git: `init`, `add`, `commit` and `log` work in the console, Git Bash runs there too: typing, colors, pipes, starting programs, Ctrl+C. Its own window (`git-bash.exe`, mintty) opens and works (Jan 2, 2027). Missing there: pagers started by Git itself, so `git log` only shows something with `--no-pager`. They would need handles out of mintty, and NyuOS gives those only to whoever started a program or to the same program. VS Code: its window opens, files open, typing, saving and searching work, and so does the built-in terminal with the command prompt (Jan 2, 2027). Closing it ends all of it. Its default terminal is PowerShell, which is not there yet. Memory: each of its nine processes takes 250 to 700 MB. With 4 GB some do not start, and at 1920 x 1200 it crashes; with 8 GB it runs | Installer, bei VS Code Electron und das eingebaute Terminal |
| 2 | Node.js | runs scripts in the console (Jan 1, 2027) | `npm`, network |
| 2 | PowerShell | noch nicht ausprobiert | gemeint ist PowerShell 7: offen, bringt sein .NET selbst mit. Die ältere 5.1 gehört zu Windows und lässt sich nicht mitliefern |
| 3 | Steam, dann Epic Games Launcher | noch nicht ausprobiert | zuerst Anmeldung, Laden und Installieren. Spiele brauchen dazu 3D mit DXVK (10.2) |
| 3 | FL Studio | noch nicht ausprobiert | ASIO und wenig Verzögerung (Abschnitt 6, Ton), Plugins, Lizenzprüfung |
| 3 | Minecraft | noch nicht ausprobiert | Die Java-Fassung braucht OpenGL auf der Grafikkarte. Der Launcher braucht die Anmeldung bei Microsoft. Die Bedrock-Fassung kommt aus dem Store, siehe unten |
| 3 | osu! | noch nicht ausprobiert | osu!(lazer) bringt sein .NET selbst mit und braucht 3D. Die ältere Fassung braucht das .NET Framework, also Wine Mono. Beide brauchen wenig Verzögerung beim Ton |
| 3 | Blender | noch nicht ausprobiert | neueres OpenGL oder Vulkan auf der Grafikkarte, zum Rechnen später CUDA oder OpenCL |
| 3 | Bambu Studio | noch nicht ausprobiert | OpenGL auf der Grafikkarte, WebView2 für die Anmeldung, Drucker im eigenen Netz finden |
| 4 | Microsoft Office | Vorarbeiten fertig | siehe „Microsoft Office“ in Abschnitt 15 |
| 4 | Microsoft Teams | noch nicht ausprobiert | kommt als MSIX-Paket, braucht WebView2, Mikrofon, Kamera und Benachrichtigungen |
| 5 | Visual Studio | offen | großer Installer mit vielen Paketen, .NET Framework mit WPF. Das ist mit Wine Mono unsicher |
| 5 | Microsoft Store | offen | Der Store selbst läuft nicht. Zu klären ist, wie Programme von dort trotzdem auf NyuOS kommen, ohne die Lizenzprüfung zu umgehen |
| 6 | Docker Desktop | offen | Es startet eine Linux-VM über WSL 2 oder Hyper-V. Dafür muss NyuOS selbst VMs ausführen können, oder Container laufen später direkt auf der Linux-Schicht (Etappe 11) |
| 6 | Adobe Premiere Pro, Photoshop | offen | Creative Cloud mit Diensten und Lizenzprüfung, Grafikkarte. Den Installer gibt Mini, wenn es so weit ist |

**Fest dabei auf jedem NyuOS (Mini, 30.12.2026):** ein eigener Player für Videos und Musik (Abschnitt 12, „Fotos, Musik und Video ansehen“), ein einfacher Texteditor („Editor“), ein Taschenrechner („Rechner“), Bildschirmfotos („Bildschirmfoto“) und ein kleines Malprogramm („Malen“), alle in Abschnitt 12. Sie kommen nach Platz 1 dieser Liste, zuerst als Entwurf.

**Darauf wird zuerst hingearbeitet** (Auswahl abgestimmt am 23.12.2026), jede Stufe schaltet die nächste frei:

| Stufe | Programme | Dann geht auch |
|---|---|---|
| 1 | 7-Zip, Notepad++, PuTTY vollständig, dann WinSCP, FileZilla, KeePass, Everything, WinRAR | klassische Werkzeuge samt Installern |
| 2 | VLC, Audacity | Ton und Video |
| 3 | GIMP, LibreOffice, Thunderbird, FL Studio | große Oberflächen, Schriften, Drucken, bei FL Studio Ton mit wenig Verzögerung und Plugins |
| 4 | Firefox und Chrome, direkt danach Zen Browser, Brave und Opera | Sandbox und die Grundlage für Electron |
| 5 | VS Code, Discord, Claude, Spotify, WhatsApp, Teams | Electron und WebView2, Mikrofon, Kamera |
| 6 | Steam, Epic Games Launcher, Minecraft, OBS Studio | 3D-Grafik und Spiele |
| 7 | Blender, dann DaVinci Resolve | GPU-Berechnung (OpenCL, CUDA), Video-Codecs |
| 8 | Adobe Acrobat Reader, Microsoft Office, danach Photoshop und Premiere Pro | Sandbox, Installer und Dienste der Hersteller, Lizenzprüfung |

- „Läuft“ heißt: installieren, starten, die üblichen Aufgaben erledigen, aktualisieren. Erst dann steht es auf der Webseite.
- Auf der Webseite steht bei fremden Programmen, dass sie nicht von uns sind. Ihre Logos nehmen wir nicht als Werbung, und wir ändern oder verteilen sie nicht unter ihrem Namen.

### Valorant und Vanguard

- Vanguard ist ein Windows-Kernel-Treiber und verlangt je nach System TPM 2.0 und Secure Boot.
- Es soll gerade erkennen, ob die Umgebung verändert oder nachgebaut ist. Ein fremder Kernel ist aus dieser Sicht genau das.
- **Regel:** Wir umgehen Vanguard nicht und täuschen ihm kein Windows vor. Das würde Kontosperren riskieren und wäre auch für Cheater nutzbar.
- **Unser Beitrag:** Secure Boot, TPM-gestützter Nachweis eines unveränderten Systems (Remote Attestation), signierte Kernel-Images und Speicherschutz per IOMMU früh einplanen. Damit gäbe es eine Grundlage, um Anti-Cheat-Anbieter um offizielle Unterstützung zu bitten.
- **Bis dahin:** Windows im Dual-Boot für Valorant.

### Spielschutz: ein fester Platz für Anti-Cheat (Mini, 31.12.2026)

Anti-Cheat soll in NyuOS arbeiten können, ohne im Kernel alles zu dürfen. Fremder Code kommt dafür nicht in den Kernel. Der Kernel bewacht das Spiel selbst und gibt darüber Auskunft.

- **Was ein Spiel verlangen darf:** Kein anderes Programm liest oder ändert seinen Speicher, hängt sich an oder schiebt Code hinein. Auch ein Administrator nicht, solange das Spiel läuft. Bedienungshilfen, Aufnahme und Overlays bekommen dafür eigene, erlaubte Wege
- **Was das Anti-Cheat erfährt:** welche Bibliotheken im eigenen Spiel stecken, abgewehrte Zugriffe darauf, ob Eingaben von einem Gerät oder einem Programm kommen und ob NyuOS unverändert ist
- **Was es nie sieht:** andere Programme, Dateien, Fenster, den Bildschirm außerhalb des Spiels und Seriennummern. Statt einer Gerätenummer gibt es eine eigene Kennung je Hersteller, die eine Neuinstallation übersteht, damit Sperren halten, und mit der sich niemand über Spiele hinweg verfolgen lässt
- **Wann es läuft:** nur mit dem Spiel, nie beim Start des PCs. In der Leiste steht ein Zeichen, und eine Seite zeigt, was abgefragt wurde. Vor dem ersten Mal fragt NyuOS
- **Der Nachweis:** Das TPM unterschreibt, dass Startmanager und Kernel die signierten von NyuOS sind und welche Treiber seit dem Start liefen. Wer NyuOS selbst baut oder ändert, darf das weiter, bekommt aber diesen Nachweis nicht. Die IOMMU hält Geräte vom Speicher des Spiels fern
- **Voraussetzungen:** TPM (E4), Secure Boot mit anerkannter Signatur, IOMMU, 3D für Spiele
- **Grenze:** Vanguard selbst läuft damit nicht, es ist ein Treiber für den Kernel von Windows. Riot müsste diese Schnittstelle unterstützen. Dasselbe gilt für Easy Anti-Cheat und BattlEye, die für Proton schon eine Fassung ohne Kernel-Treiber haben und deshalb zuerst gefragt werden. NyuOS täuscht nie Windows vor
- **Kein Versteck für Schadsoftware:** Den Schutz bekommt nur ein Spiel, das der Benutzer zugelassen hat. Der Virenschutz sieht weiter hinein, der Systemmonitor zeigt es, und beenden lässt es sich immer
- **Der Signaturschlüssel:** Wer ihn hat, kann jedes NyuOS als echt ausgeben. Er liegt in eigener Hardware, nie auf einem Rechner zum Bauen oder im Repo, und lässt sich zurückziehen. Fassungen mit bekannten Lücken verlieren den Nachweis, bis das Update da ist
- **Eigene Helfer lösen keine Sperre aus:** Automationen, Stream Deck, Maus-Helfer, Fernzugriff und Overlays können wie Schummeln aussehen. Beim Start eines geschützten Spiels nennt NyuOS, was stören könnte, und pausiert es auf Wunsch. Bedienungshilfen sind als solche erkennbar, ob ein Spiel sie zulässt, entscheidet der Hersteller
- **Virtuelle Maschinen:** Ein Schummelprogramm kann unter dem System sitzen. Der Nachweis sagt deshalb ehrlich, ob NyuOS in einer VM läuft. Viele Hersteller werden das ablehnen
- **Grenzen:** Ein zweiter PC, der das Bild auswertet und die Maus steuert, fällt so nicht auf. NyuOS verspricht nie „keine Cheater“
- **Datenschutz:** Auch die Kennung je Hersteller ist ein persönliches Merkmal. Zustimmen und Löschen auf dem PC gehören dazu, und vor SG3 ist zu klären, was beim Verkauf eines PCs mit einer Sperre geschieht
- **Falsche Sperren:** Alles, was ein Anti-Cheat erfragt und erfährt, steht in einem Protokoll auf dem PC. Damit kann man sich beim Hersteller wehren
- **Was Riot an Linux stört, und was wir daraus machen (Mini, 31.12.2026):** Riot hat es im April 2024 für League of Legends [selbst erklärt](https://www.leagueoflegends.com/en-us/news/dev/dev-vanguard-x-lol/), was Vanguard heute verlangt, steht auf der [Hilfeseite](https://support.riotgames.com/en-us/riot/performance/vanguard-security-requirements) (Mai 2026). Eine neuere Aussage zu Linux war nicht zu finden

  | Riots Punkt | Antwort in NyuOS |
  |---|---|
  | Startzustand und Kernelmodule lassen sich nicht nachweisen | SG3: Das TPM bestätigt Startmanager und Kernel. Fremde Kernelmodule gibt es nicht |
  | Jede Distribution ist anders | wenige offizielle, unterschriebene Fassungen, deren Prüfwerte öffentlich sind. Derselbe Quelltext ergibt nachprüfbar dieselbe Datei. Selbst Gebautes läuft, bekommt aber den Nachweis nicht |
  | Zwischen Start und Spielbeginn könnte jemand etwas verändern | lückenloses Protokoll seit dem Start, das sich nachträglich nicht ändern lässt. Vanguard muss dafür nicht beim Start laden |
  | Schummelprogramme außerhalb der VM | der Nachweis sagt ehrlich, ob NyuOS in einer VM läuft |
  | TPM als kaum austauschbare Kennung für Sperren | die Kennung je Hersteller entsteht im TPM und überlebt eine Neuinstallation, ohne die Seriennummer zu verraten. Ob Riot das reicht, ist offen |
  | Schutz des Kernels vor eingeschleustem Code (HVCI), IOMMU, Secure Boot | IOMMU und Secure Boot stehen unter „Voraussetzungen“. Neu: Kernel-Code lässt sich nach dem Start nicht mehr ändern, und nichts Beschreibbares wird im Kernel ausgeführt. Was davon schon gilt, steht unter „Wie Anti-Cheats heute arbeiten“ |
  | Die Erkennung bleibt geheim | der Teil des Herstellers läuft als eigenes, abgeschirmtes Programm ohne Rechte. NyuOS zeigt, was er abfragt, nicht wie er auswertet |
  | Zu wenige Spieler, damals gut 800 | lässt sich nicht programmieren. Deshalb zuerst Hersteller fragen, die Linux über Proton schon erlauben |
- **Nicht nur für Spiele (Mini, 31.12.2026):** Banking, Passwortmanager und Browser brauchen denselben Schutz. Es sind zwei getrennte Dinge:
  - **Speicherschutz (SG1)** kann jedes Programm für sich verlangen, ohne Nachweis und ohne TPM. Kein anderes Programm liest dann Kennwörter oder Sitzungen aus. Der Benutzer sieht, welche Programme ihn haben, und kann ihn wegnehmen, zum Beispiel zum Entwickeln. Der Virenschutz sieht weiter hinein
  - **Den Nachweis „NyuOS ist unverändert“ (SG3)** darf jedes Programm abfragen, NyuOS fragt dafür nicht nach. Ob eine Bank oder ein Streamingdienst veränderte Systeme ablehnt, entscheidet der Anbieter, nicht NyuOS (Mini, 31.12.2026)
  - Kein Verfolgen: Die Antwort trägt nur die Kennung des jeweiligen Herstellers. Mehrere können darüber nicht feststellen, dass sie denselben PC sehen
  - Die Einstellungen zeigen, wer gefragt hat
- **Eine Schnittstelle für alle:** Jedes Anti-Cheat bekommt dieselben Auskünfte auf demselben Weg, keines greift selbst in den Kernel ein. Jeder Hersteller passt seines einmal daran an
- **Was der Nachweis umfasst:** nur den Kern, damit jeder seine eigene Oberfläche daraufsetzen kann
  - Startmanager und Kernel samt Treibern
  - die Windows-Bibliotheken, die im geschützten Spiel stecken. Für dieses Spiel müssen es die originalen sein
  - Dienste mit vollen Rechten, oder der Kernel hält auch sie vom Spiel fern
  - Aussehen, Leiste, Startmenü, „Dateien“ und Apps gehören nicht dazu. Voraussetzung ist SK1 bis SK4, siehe unten
- **Reihenfolge:**
  - SG0 die Regeln unter „Das ideale Anti-Cheat“ als Test festhalten: ein Spiel zur Probe und ein Programm, das jeden Angriff daraus versucht
  - SG1 Schutz des Spiels und Auskunft über das eigene Spiel
  - SG2 Anzeige, Frage und Protokoll
  - SG3 Nachweis mit TPM, Secure Boot und IOMMU
  - SG4 Beschreibung der Schnittstelle veröffentlichen und Hersteller fragen (das macht Mini)

#### Wie Anti-Cheats heute arbeiten, und was NyuOS stattdessen anbietet (Mini, 31.12.2026)

Quellen: eine [Untersuchung von BattlEye, Easy Anti-Cheat, FACEIT und Vanguard](https://arxiv.org/abs/2408.00500) (ARES 2024), Riots Beiträge zu [League of Legends](https://www.leagueoflegends.com/en-us/news/dev/dev-vanguard-x-lol/), [Vanguard On-Demand](https://www.riotgames.com/en/news/vanguard-on-demand) und zum [Schutz vor dem Start](https://www.riotgames.com/en/news/vanguard-security-update-motherboard). Vieles zu den Innereien ist von außen herausgefunden und kann veraltet sein. Die Untersuchung stuft FACEIT und Vanguard als rootkit-ähnlich ein, BattlEye und Easy Anti-Cheat nicht.

| Heute im Kernel oder mit vollen Rechten | Wogegen | In NyuOS | Stand |
|---|---|---|---|
| Handles auf das Spiel suchen und schließen | fremdes Lesen und Schreiben im Spiel | An fremden Speicher kommt nur, wer das Programm gestartet hat, oder dasselbe Programm. Ein geschütztes Spiel sperrt auch diese beiden aus, sonst müsste ein Cheat das Spiel nur selbst starten | der erste Teil gebaut (`kernel/src/inspect.rs`), die Sperre fehlt |
| Speicher nach Code absuchen, der zu keiner Datei gehört | von Hand hineingeschobener Code | Ein geschütztes Spiel bekommt ausführbaren Speicher nur aus geprüften Dateien. Braucht es selbst erzeugten Code, meldet es das vorher an | offen |
| Laden von Bibliotheken, Prozessen und Threads mitschneiden | Bibliotheken, die sich einschleichen | Der Kernel nennt jede Bibliothek im eigenen Spiel mit Prüfsumme und Unterschrift, dazu Threads, die nicht aus einer Datei stammen | offen |
| Treiber auflisten, bekannte schlechte sperren | Cheats im Kernel | Fremde Treiber gibt es nicht. Alles im Kernel gehört zur unterschriebenen Fassung | gebaut, der Nachweis fehlt |
| Beim Start des PCs laden | Veränderungen vor dem Spiel | Das TPM misst ab dem Einschalten mit, das Anti-Cheat startet erst mit dem Spiel. Vanguard macht das unter Windows 11 seit Juni 2026 auf Wunsch ähnlich | SG3 |
| Prozesse, Fenster, Verbindungen und Dateien durchsuchen | bekannte Cheat-Programme | Bekommt kein Anti-Cheat. Statt nach Namen zu suchen, wird gesperrt, was ein Cheat tun müsste | gewollt weg |
| Seriennummern und MAC-Adressen sammeln | neue Konten nach einer Sperre | Kennung je Hersteller aus dem TPM | SG3 |
| Virtuelle Maschinen über Tricks erkennen | Cheats unter dem System | Der Kernel sagt, was er weiß. Beweisen kann es nur das TPM der echten Hardware | offen |
| Geschwindigkeit der Uhr prüfen | Beschleunigen des Spiels | Die Uhr des Kernels, die kein anderes Programm für das Spiel verstellen kann | gebaut, die Zusage fehlt |
| Eingaben prüfen | Zielhilfen und Skripte | Jede Eingabe trägt, ob sie von einem Gerät oder einem Programm kommt. Welches Programm es war, erfährt das Spiel nur, wenn es das eigene ist | offen, `SendInput` lehnt bisher ab |
| Steckkarten erkennen, die Speicher lesen (DMA) | zweiter PC liest mit | IOMMU ab dem ersten Moment. Riot fand im Dezember 2025 Mainboards, die den Schutz nur behaupteten. NyuOS prüft deshalb selbst nach und meldet nur, was wirklich gilt | SG3 |
| Kernel-Speicher vor Veränderung schützen | Angriffe auf das Anti-Cheat selbst | Kernel-Code ist nicht beschreibbar, auch nicht über einen zweiten Weg. Gegen einen übernommenen Kernel hilft erst ein kleiner Hypervisor darunter | der erste Teil gebaut (`memory/paging.rs`), der Hypervisor offen |
| Bilder vom Bildschirm | Overlays, die Gegner zeigen | Bild nur vom eigenen Spiel. Der Kernel sagt dazu, ob gerade etwas darüber liegt, nicht was | offen |

#### Easy Anti-Cheat unter Linux als Vorbild

Seit Dezember 2026 läuft Fortnite als Test unter Linux, mit einer neuen Fassung von Easy Anti-Cheat ohne eigenen Kernel-Treiber. Das ist der Beleg, dass ein großer Hersteller sich auf Auskünfte des Systems einlässt. Epics eigene Seite liegt hinter einer Anmeldung, die Angaben stammen deshalb aus dem [Wiki von CachyOS](https://wiki.cachyos.org/configuration/easy_anti_cheat/) und aus [zweiter Hand](https://theterminal.space/software/fortnite-linux-beta-proton-secure-boot-tpm). Vor SG3 sind sie bei Epic selbst nachzulesen, die Anmeldung macht Mini.

| Verlangt unter Linux | Gegenstück in NyuOS |
|---|---|
| Secure Boot, Kernel mit einem Schlüssel unterschrieben, dem Epic vertraut | eigener Schlüssel, den Epic aufnehmen müsste. Wie man sich meldet, war nicht zu finden |
| TPM 2.0, jeder Startschritt gemessen | SG3 |
| nur unterschriebene Kernelmodule, Kernel gegen Veränderung gesperrt (Lockdown) | gibt es von Haus aus: keine nachladbaren Module |
| kein Wechsel des Kernels im laufenden Betrieb (kexec) | gibt es nicht |
| IOMMU an | SG3 |
| kleine geprüfte Programme von Epic im Kernel (eBPF) | nicht vorgesehen. Unsere festen Auskünfte müssen das ersetzen. Reichen sie nicht, bauen wir die fehlende Auskunft und lassen keinen fremden Code hinein |

- **Steam Deck:** Es bietet kein Secure Boot in der üblichen Form, deshalb schließt Epic es bisher aus. Ein NyuOS darauf bekäme den Nachweis also auch nicht, solange Valve das nicht ändert

#### Das ideale Anti-Cheat

So müsste es arbeiten, und danach richten sich die Funktionen des Kernels:

1. **Verhindern statt suchen.** Was der Kernel sperrt, muss niemand aufspüren. Das Durchsuchen des PCs fällt damit weg
2. **Nichts im Kernel.** Es ist ein normales, eingesperrtes Programm. Stürzt es ab, endet höchstens das Spiel
3. **Nur mit dem Spiel.** Es startet und endet mit ihm. Was vorher war, belegt das TPM
4. **Nur das eigene Spiel.** Jede Auskunft betrifft dieses eine Spiel oder den Zustand von NyuOS, nie andere Programme, Dateien oder Fenster
5. **Der Server entscheidet.** Der PC liefert unterschriebene Auskünfte mit einer frischen Zufallszahl vom Server, damit niemand eine alte Antwort wiederholt. Was auf dem PC nur „alles gut“ sagt, ließe sich fälschen
6. **Das Spiel verrät weniger.** Ein Server, der verdeckte Gegner gar nicht erst schickt, macht Wände-Hacks nutzlos. Das kann kein Betriebssystem ersetzen und gehört in die Beschreibung für Hersteller
7. **Ehrlich über Grenzen.** Kann der Kernel etwas nicht prüfen, antwortet er „unbekannt“, nie „in Ordnung“
8. **Für den Spieler sichtbar.** Jede Frage und jede Antwort steht im Protokoll, auch die Kennung lässt sich dort ansehen
9. **Offen, ohne Geheimnis im Kernel.** Der Schutz hält auch, wenn jeder den Quelltext kennt. Geheim bleiben darf nur, wie der Hersteller auswertet
10. **Zurückziehbar.** Hat eine Fassung von NyuOS eine Lücke, verliert sie den Nachweis, bis das Update da ist

**Auskünfte, die der Kernel dafür braucht (Entwurf):**

| Auskunft | Inhalt |
|---|---|
| Schutz anmelden | gilt vom Start bis zum Ende des Spiels und lässt sich währenddessen nicht lockern |
| Bibliotheken | Name, Prüfsumme und Unterschrift je Datei im eigenen Spiel |
| Ereignisse | abgewehrte Zugriffe, neuer ausführbarer Speicher, unbekannte Threads, jeweils ohne Namen fremder Programme |
| Eingaben | Gerät oder Programm |
| Zustand | Secure Boot, TPM, IOMMU, VM, Fassung von NyuOS, jeweils ja, nein oder unbekannt |
| Nachweis | vom TPM unterschrieben, mit der Zufallszahl des Servers und der Kennung des Herstellers |

**Was auch das beste Anti-Cheat nicht sieht:** eine Kamera vor dem Bildschirm mit einem zweiten PC, der eine echte Maus bewegt. Dagegen hilft nur, Spielverhalten auf dem Server auszuwerten.

### Den Schreibtisch aus dem Kernel lösen (Schritt 8.1, Mini, 31.12.2026)

Heute steckt der Schreibtisch samt Leiste, Startmenü und Suche im Kernel (`kernel/src/desktop`). Wer die Oberfläche umbaut, ändert also den Kernel. Er wird ein eigenes Programm.

- **Warum:** Jeder kann eine eigene Oberfläche bauen und behält den Nachweis für Spiele. Stürzt sie ab, startet nur sie neu, Programme und offene Dateien bleiben. Fehler darin treffen nicht mehr den Kernel
- **Im Kernel bleibt,** was sicher sein muss: Eingaben an das richtige Fenster geben, Fenster zusammensetzen, Anmelden und Sperrbildschirm, Fragen nach Rechten, die Zeichen für Mikrofon, Kamera und Aufnahme
- **Eine fremde Oberfläche darf nicht alles:** Sie ordnet Fenster und zeichnet Leiste und Menüs. Kennwörter, Inhalte fremder Fenster und Eingaben für andere Programme bekommt sie nicht. Eine Frage nach Rechten kann sie weder verdecken noch beantworten
- **Rückweg:** Startet eine Oberfläche nicht oder stürzt sie mehrmals ab, kommt die von NyuOS. Eine Tastenfolge holt sie auch von Hand zurück
- **Nicht langsamer:** Von selbst wird dadurch nichts schneller. Vorher und nachher werden Zeit bis zum Bild, Mauszeiger, Ziehen von Fenstern und Speicher gemessen. Wird etwas spürbar schlechter, geht es so nicht nach `main`
- **Schritte:** SK1 messen und die Grenze festlegen, was der Kernel behält, SK2 Suche und Startmenü als eigenes Programm, SK3 Leiste, Karten und Schreibtisch, SK4 Schnittstelle für eigene Oberflächen beschreiben. Nach jedem Schritt ein voller Testlauf
- **Wann:** nach Office und den Programmen auf der Liste, vor der ersten fertigen Ausgabe für andere und vor dem Nachweis für Spiele (SG3)

## 11. System-Apps

Fest eingeplant: ein Windows-ähnlicher Datei-Explorer und ein Systemmonitor, der die Aufgaben des Task-Managers von Windows übernimmt. Beide laufen als normale Programme über dem Kernel. Deshalb sind dort auch GPLv3 und Apache 2.0 möglich, die im Kernel ausgeschlossen sind.

| App | Zum Start | Langfristig |
|---|---|---|
| Datei-Explorer | Explorer++ (C++, GPLv3) möglichst unverändert als Windows-Programm | **UwUFiles** (eigenes Projekt, Rust-Kern, GPLv3) anpassen. Files (C#, MIT) als weiteres Vorbild |
| Systemmonitor | bottom (Rust, MIT) im Terminal | Eigene Rust-Oberfläche auf Basis von `sysinfo` (Rust, MIT) |

- **UwUFiles** hat schon Tabs, Seitenleiste, Vorschau, Papierkorb und Kopieren mit Fortschritt. Der Rust-Kern (`uwufiles-core`) lässt sich wiederverwenden, muss aber für Windows-Pfade und Laufwerke geprüft werden. Die Oberfläche läuft über Tauri und braucht damit eine Browser-Komponente. Entscheidung: eigene Oberfläche, siehe unten.
- **„Dateien“ (Wunsch vom 23.12.2026):** UwUFiles 0.1 ist der Anfang, daraus wird der Datei-Explorer von NyuOS. Funktionen, Pro-Modus und Stufen stehen unten im eigenen Abschnitt.
  - Übernommen werden Aufbau und Verhalten: Tabs, Seitenleiste mit Laufwerken und Füllstand, Kacheln in drei Größen oder Liste, Pfadleiste zum Klicken und Tippen, Auswahl mit Rahmen und Tasten, Umbenennen an Ort und Stelle, Rückfrage bei gleichem Namen (ersetzen, beide behalten, überspringen), Papierkorb mit Wiederherstellen, „Öffnen mit“, Detailansicht.
  - Aus `uwufiles-core` kommen die Abläufe von Auflisten, Sortieren, Kopieren und Verschieben samt Tests (`listing.rs`, `ops.rs`). Laufwerke, Papierkorb, „Öffnen mit“ und Netzfreigaben sind dort für Linux geschrieben und entstehen neu.
  - Die Oberfläche (React in Tauri) bräuchte einen Browser. Sie wird wie die Einstellungen als eigenes Fensterprogramm in Rust gebaut, dann startet sie sofort und läuft ohne Netz und Browser.
  - Der Dateimanager ist austauschbar wie alle System-Apps. Name „Dateien“, neutrales Symbol, das Aussehen wird vorher abgestimmt.
- **Files** passt optisch am besten, baut aber auf .NET und Microsofts moderner Oberflächentechnik (WinUI) auf. Das ist unter Wine schwierig und deshalb kein Startkandidat.
- **NeoHtop** (Rust und Svelte, MIT) ist ein mögliches Design-Vorbild, braucht aber eine Browser-Komponente.
- **System Informer** (C, MIT) nutzt sehr viele NT-Funktionen und taugt später als harter Kompatibilitätstest.
- **Voraussetzung im Kernel:** Der Systemmonitor braucht die NT-Abfragen für Prozesse, CPU, Speicher, Datenträger und Netzwerk sowie das Beenden von Prozessen. Der Explorer braucht Dateiänderungs-Meldungen, Dateizuordnungen, Symbole, Zwischenablage und Papierkorb.
- **Zeitpunkt:** `bottom` nach Etappe 3, eigene Oberflächen in den Schritten 6.2 und 6.3. Explorer++ dient nur noch als Testprogramm.

Lizenzen und Aktivität auf GitHub geprüft am 21.12.2026. Unter unserem System getestet ist noch nichts.

### Unsere Apps auch für Windows (Wunsch vom 26.12.2026)

**Gilt für alle Apps (Mini, 29.12.2026):** Jede App von NyuOS gibt es auch als gewöhnliches Windows-Programm zum Installieren, ausdrücklich auch „Uhr“ und „Dateien“. Ausgenommen ist nur, was ohne NyuOS keinen Sinn ergibt, zum Beispiel die Einstellungen.

**Regel (Mini, 26.12.2026):** Die neuen Apps gibt es auch einzeln für Windows, ohne NyuOS. Das gilt für „Fotos“, „Musik“, „Kontakte“, „Mail“ und „Nachrichten“ und für jede weitere App dieser Art. Kostenlos und quelloffen, für Windows 10 und 11, ohne Konto bei uns und ohne Tracking. Die Abschnitte der Apps verweisen hierher und nennen nur, was bei ihnen anders ist.

**Stand 26.12.2026:** Werkzeug für den Umzug und Setup sind gebaut. „Fotos“ aus P1 ließ sich damit bei GitHub unter Windows Server 2022 und dem neuesten Windows-Bild installieren, starten, erneut installieren und entfernen. Veröffentlicht ist nichts.

**Machbar, weil unsere Programme schon Windows-Programme sind.** Es bleibt dieselbe App, keine zweite. Was nur NyuOS kann, liegt von Anfang an in einer dünnen, getrennten Schicht, und jeder Schritt wird auch auf echtem Windows getestet.

**Gemeinsamer Unterbau (Schritt W1),** entsteht mit der ersten App, „Fotos“ (P7), und die anderen nutzen ihn:

- **Installieren:** jede App einzeln. Teile, die mehrere brauchen, kommen mit der ersten mit und verschwinden mit der letzten
- **Unterschrift:** Ohne warnt Windows deutlich. [Kostenlos geht es über den Microsoft Store als MSIX](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options), dann unterschreibt Microsoft. Für den direkten Download gibt es [SignPath](https://signpath.org/terms) kostenlos für quelloffene Projekte. Microsofts eigener Dienst kostet etwa 10 Dollar im Monat und steht in der EU nur Organisationen offen, keinen Einzelpersonen
- **Updates:** über den Store oder bei direktem Download durch die App selbst, nur mit geprüfter Unterschrift
- **Konten und Adressbuch:** „Online-Konten“ ist unter Windows ein eigenes kleines Fenster, angemeldet wird einmal für alle unsere Apps. „Kontakte“, „Mail“ und „Nachrichten“ teilen sich dort denselben Dienst mit dem Adressbuch. Ob das zwischen einzelnen Store-Paketen geht, vor W1 ausprobieren
- **Schlüssel** liegen im Anmeldespeicher von Windows

**Was in Windows ohne NyuOS fehlt:**

| In NyuOS | Unter Windows |
|---|---|
| Pille | Mitteilungen und Mediensteuerung von Windows |
| Bestätigungskarte (E1) | Windows Hello |
| Mello | nicht als Assistentin. Einzelne Funktionen, etwa die Suche in „Fotos“, mit selbst eingetragenem Server oder Anbieter |
| Container je Verbinder (A1) | eigener Prozess mit wenig Rechten. Schützt das nicht genug, gibt es den Verbinder unter Windows nicht |
| Schutzschlüssel des Kontos | Verschlüsselung über das Windows-Konto |
| Handy-App, Teilen, Texterkennung | erst, wenn sie selbst unter Windows laufen |

**Je App:**

| App | Fassung für Windows | Besonderes |
|---|---|---|
| Fotos | nach P2 (P7) | siehe „Fotos für Windows“ in Abschnitt 12 |
| Kontakte | nach K1 | vor „Mail“ und „Nachrichten“, die das Adressbuch brauchen |
| Musik | nach J1 | Die Seiten der Streamingdienste brauchen WebView2, das es unter Windows schon gibt. J3 und J4 lassen sich dort also vor 9.3 bauen und erproben |
| Mail | nach B1 | [UwUMail](https://github.com/MinifyX/UwUMail-Client) mit demselben Kern gibt es schon. Vor der Veröffentlichung entscheidet Mini, wie sich beide unterscheiden |
| Nachrichten | nach C1 | WhatsApp und andere auf ihrer Seite (C5) gehen dort ebenfalls vor 9.3. Ob der inoffizielle Zugang zu WhatsApp im Store erlaubt ist, vorher klären |
| Uhr | mit ihrem ersten Schritt | Timer, Wecker, Weltuhr, Stoppuhr, Fokus und Zeiterfassung. Der Timer im Sperrbildschirm bleibt NyuOS vorbehalten |
| Dateien | nach NAS und Cloud-Speicher | Läuft neben dem Explorer und ersetzt ihn nicht |
| Kennwörter | mit Q1 | Für den PC allein sofort nützlich, denn nichts darin braucht NyuOS. Unter Windows gibt es [UwULock](https://github.com/MinifyX/UwULock-Client) mit demselben Kern schon |

**Namen (Mini, 26.12.2026):** NyuPhotos, NyuMusic, NyuMail, NyuContacts, NyuMessages und NyuPasswords, so heißen Repo, Setup und Eintrag im Startmenü. In NyuOS bleibt es bei „Fotos“, „Musik“ und so weiter. Vor der ersten Veröffentlichung als Marke prüfen, die Universität NYU liegt nahe (Abschnitt 8).

**Eigene Repos (Mini, 26.12.2026):** Jede App bekommt ihr eigenes, öffentliches Repo und wird dort weiterentwickelt. NyuOS selbst bleibt, wo es ist.

| Repo | Inhalt | Heimat |
|---|---|---|
| NyuPhotos, NyuMusic … | die App mit Setup, Tests und Fassungen zum Herunterladen | dort |
| NyuKit | gemeinsamer Unterbau: Fenster, Zeichnen, Schrift, Bilder, Windows-Aufrufe | NyuOS, denn Kernel und System benutzen dieselben Teile. Der Auszug wird nur erneuert, nie dort geändert |

**Lizenz (Wunsch von Mini, 26.12.2026):** Jeder darf die Apps nutzen und ändern, aber was daraus entsteht und weitergegeben wird, bleibt Open Source.

- **Apps:** `GPL-3.0-or-later`. Damit gehen auch Bibliotheken unter Apache 2.0 und der Kern von UwUMail (`GPL-3.0-only`)
- **NyuKit:** `GPL-2.0-or-later` wie der Kernel, der dieselben Teile enthält. Unter GPLv3 allein passte es nicht mehr zu Linux-Treibern unter GPLv2 (Abschnitt 7). In den Apps gilt es unter der GPLv3
- **Was als Server läuft:** `AGPL-3.0-or-later`. Bei der GPL müsste niemand den Quelltext zeigen, der eine geänderte Fassung nur als Dienst im Netz anbietet
- **Neue Bibliotheken:** Lizenz vor dem Einbau prüfen. Es passen MIT, BSD, Apache 2.0, MPL 2.0, LGPL und GPLv3, nicht GPLv2 ohne „oder neuer“

- **App braucht Unterbau:** Sie nennt eine feste Marke von NyuKit (`v1`, `v2` …). Eine Änderung in NyuOS bricht so keine App
- **NyuOS braucht App:** Es bindet das Repo als Git-Submodul unter `os/apps` in einem festen Stand ein und baut es mit dem Unterbau aus dem eigenen Baum. Ändert sich der Unterbau unverträglich, wird zuerst die App angepasst
- **Umzug:** `os/auszug/auszug.py` macht aus Kisten dieses Repos ein eigenes, samt Setup, Prüfung auf echtem Windows und Beschreibung. Der Verlauf von NyuOS geht nicht mit. „Fotos“ ist umgezogen, NyuPhotos und NyuKit sind seit dem 26.12.2026 öffentlich. `os/mediathek` und `os/windows/fotos` sind hier der alte Stand, geändert wird nur in NyuPhotos, bis das Submodul sie ersetzt. Die anderen vier beginnen mit ihrem ersten Bauschritt gleich im eigenen Repo
- **Schutz:** Jedes App-Repo bekommt beim Auszug den Schutz gegen Schlüssel mit (`.gitleaks.toml`, `.github/workflows/schutz.yml` und die Zeilen der `.gitignore`), auf den Rechnern gilt er für alle Repos unter `MinifyX/Nyu…`
- **Setup:** mit [NSIS](https://nsis.sourceforge.io/), ohne Administratorrechte, Deutsch und Englisch, auch ohne Fragen (`/S`). Ein laufendes Programm fasst es nicht an, und beim Entfernen bleiben eigene Dateien liegen
- **Veröffentlichen:** Eine Marke wie `v0.1.0` baut das Setup bei GitHub, probiert es auf echtem Windows aus und stellt es mit Prüfsumme zum Herunterladen bereit. Nur dafür und für die kurze Suche nach Schlüsseln läuft etwas bei GitHub (Mini, 26.12.2026), beim Entwickeln wird auf Minis Rechnern gebaut und getestet. Unterschrift und Updates kommen mit W1

**Reihenfolge je App:** erst Mini, dann eine Testfassung für wenige, dann alle. Die Windows-Fassungen halten die Schritte von NyuOS nicht auf.

### Dateimanager „Dateien“ (Wunsch vom 23.12.2026)

Der Datei-Explorer für ganz NyuOS: aufgeräumt und modern, mit allem, was man im Alltag braucht, und einem Pro-Modus für Leute, die Systeme betreuen. Aufbau und Verhalten kommen von UwUFiles (siehe oben), hier steht, was dazukommt. Vorbilder für die Bedienung sind OneCommander und Files, für den Funktionsumfang Directory Opus und Total Commander. Übernommen werden Ideen, kein Code und keine Grafiken.

**Für alle (Voreinstellung)**

- **Ansichten:** Kacheln, Liste oder Spalten, die den ganzen Weg zum Ordner zeigen. Jeder Ordner merkt sich seine Ansicht.
- **Zwei Ordner nebeneinander:** ein Knopf teilt das Fenster, kopiert wird von einer Seite zur anderen. Jeder Ordner ist eine eigene Karte mit Abstand zur anderen, die aktive erkennt man an dunklerem Rand, fettem Namen und Strich (Wunsch vom 30.12.2026).
- **Schnellvorschau (Mini, 30.12.2026: „so smooth wie auf macOS“):** Leertaste oder Strg+Leertaste auf einer Datei öffnet sie groß in einem eigenen, schlichten Fenster, ohne ein Programm zu starten. Geht in „Dateien“, auf dem Schreibtisch und in den Fenstern zum Öffnen und Speichern. Die gebaute Vorschau an der Seite bleibt als Detailbereich, die Leertaste wechselt dann zur Schnellvorschau
  - **Bewegung:** Das Fenster wächst aus dem Symbol der Datei heraus und geht beim Schließen dorthin zurück, mit der Kurve aus dem Design-Repo. Das kleine Vorschaubild ist sofort da und wird scharf, sobald die Datei gelesen ist. Umkehren geht mitten in der Bewegung, nichts ruckelt
  - **Blättern:** Pfeiltasten zeigen die nächste Datei, die Auswahl im Ordner geht mit. Die Nachbarn sind schon vorbereitet. Mehrere gewählte Dateien gibt es auch als Übersicht
  - **Inhalt:** Bilder, Text, Quelltext, Markdown, PDF, Ton, Video, Office-Dateien, Archive, 3D-Modelle und Ordner mit Größe und Anzahl. Dazu „Öffnen“, „Drehen“ und „Teilen“, Enter öffnet das Programm
  - Leertaste, Esc oder ein Klick daneben schließt. Ist beim Laufen mit Strg eine Datei nur angepeilt und nicht gewählt, wählt Strg+Leertaste sie weiterhin aus, wie unter Windows
- **Vorschau für gängige Dateien (Mini, 31.12.2026):** dieselbe Anzeige rechts neben der Liste, groß mit der Leertaste und als Bild in den Kacheln. Entwurf: `entwuerfe/2026-12-30/dateien-vorschau*.png` im Design-Repo, freigegeben am 31.12.2026. Reihenfolge nach dem, was schon da ist
  - **Stand 31.12.2026:** VD1 und VD2 sind gebaut, samt `.pptx`, `.odt`, `.ods`, `.odp` und `.csv` (Kiste `os/leseblatt`), ebenso das Ansehen von PDF aus VD3 (Kiste `os/pdfblatt`). Es fehlen noch: das Aufwachsen aus dem Symbol, vorbereitete Nachbarn, die Übersicht mehrerer Dateien, die Leertaste auf dem Schreibtisch und in den Fenstern zum Öffnen, Bilder in den Kacheln
  - **VD1: Text und Markdown (`.txt`, `.md`)**, auch `.log`, `.csv`, `.json`, `.ini`. Text zeigt „Dateien“ schon. Neu ist Markdown fertig formatiert, mit Umschalter auf den reinen Text. Abhaken geht in der Vorschau nicht, sie ändert nie etwas
  - **VD2: Excel und Word (`.xlsx`, `.docx`)**, danach `.pptx`, `.odt`, `.ods`. ZIP und XML liest NyuOS schon. Excel zeigt Blätter, Zahlenformate und die gespeicherten Ergebnisse, gerechnet wird nichts. Word zeigt Überschriften, Listen, Tabellen und Bilder in Seiten. Schriften und Umbrüche können vom Original abweichen, das steht klein dabei. Makros laufen nie. Alte `.doc` und `.xls` später
  - **VD3: PDF** mit einem eigenen Leser (`os/pdfblatt`) statt PDFium: nichts Fremdes im System, läuft überall, wo NyuOS läuft, und ein Fehler darin kann keinen Speicher überschreiben. Denselben Baustein brauchen Drucken und Texterkennung.
    - **Gebaut:** Seiten mit Seitenzahl, Schriften in TrueType, CFF, Type 1 und Type 3, Bilder samt Faxen, Druckfarben, Durchsichtigkeit, Verläufe, Muster, Notizen und ausgefüllte Formulare. Dateien, die nur das Bearbeiten sperren, gehen auf. Gezeichnet werden so viele Seiten, wie in drei Sekunden passen, darunter steht dann, wo die Vorschau aufhört
    - **Fehlt:** Text markieren und kopieren, nach dem Kennwort fragen, weitere Seiten beim Rollen nachladen, die Bildformate JBIG2 und JPEG 2000, Verläufe aus Dreiecken, chinesische, japanische und koreanische Schrift, die nicht in der Datei steckt
  - **VD4: Fotos:** Bilder zeigt „Dateien“ schon. Neu sind HEIC, AVIF, WebP und Rohbilder, soweit „Fotos“ sie liest, dazu Aufnahmedaten und Drehen. Gedreht wird nur die Ansicht
  - **VD5: Video und Ton** nach 9.2a: abspielen, spulen, Lautstärke. Es startet nie von selbst. In den Kacheln steht ein Bild aus dem Video mit der Länge. Musik zeigt Hülle und Titel
  - **Schnell:** Rechts steht sofort das Vorschaubild, scharf wird es, sobald gelesen ist. Große Dateien liest NyuOS nur so weit wie nötig. Wer schnell durch die Liste läuft, löst keine Warteschlange aus. Vorschaubilder werden gemerkt und nach einer Änderung neu gemacht
  - **Aus der Cloud** lädt die Vorschau nichts herunter, ohne zu fragen
  - **Geht etwas nicht,** steht der Grund da, zum Beispiel „Die Datei ist beschädigt“, und nie eine leere Fläche
  - **Für Windows-Programme:** eingebaute Vorschauen fremder Programme (`IPreviewHandler`, `IThumbnailProvider`) laufen in einem eigenen Prozess und kommen nur zum Zug, wenn NyuOS das Format nicht selbst kann
- **Mehr Formate, fest eingebaut (Wunsch vom 30.12.2026, Umfang wie bei den PowerToys):** In Vorschau und Detailbereich auch SVG, Markdown, Quelltext mit Farben, PDF, Druckdateien für 3D-Drucker (`.gcode`, `.bgcode`) und QOI. Vorschaubilder in den Kacheln für SVG, PDF, G-Code, QOI und 3D-Modelle (`.stl`, dazu `.3mf` für Bambu Studio). Nichts davon muss man einschalten. Fremde Dateien liest ein eigener Prozess ohne Rechte, Skripte darin laufen nie, und Bilder aus dem Netz lädt die Vorschau nicht. Markdown und Farben teilt sie sich mit dem Editor
- **Suche im Ordner:** filtert beim Tippen. Sie geht auch ohne die Systemsuche (Abschnitt 15). Ist diese eingeschaltet, nutzt „Dateien“ ihren Index und findet überall sofort.
- **Kopieren:** alle Aufträge in einer Warteschlange, mit Anhalten, Fortsetzen und Restzeit. Ein Fehler hält nur die eine Datei auf, am Ende steht, was nicht ging.
  Wie die Restzeit gerechnet wird, steht in „Ladeanzeigen und Restzeit“ (Z1).
- **Rückgängig** für Verschieben, Umbenennen und Löschen.
- **Archive** öffnen sich wie Ordner.
- **Favoriten und farbige Markierungen,** um Dateien zu ordnen, ohne sie zu verschieben. Aus den Markierungen werden Tags, siehe „Tags für Dateien“.

**Was „Dateien“ zum Explorer von Windows noch fehlt (Wunsch vom 24.12.2026: auch hier zuerst der volle Umfang, in unserem Design und vorher als Bild; Rechtsklick, Ordnerbaum, Spalten, Gruppieren und Eigenschaften sind freigegeben)**

- **Folder sizes in the list (Mini, 2 January 2027, after "Better file sizes in Explorer details" for Windhawk):** the column "Größe" in "Dateien" also shows the size of folders, counted in the background without slowing the list down, and sorts by it. Units can be read at a glance already; the exact names KiB/MiB/GiB become a choice. Not counted by itself on network drives. Links are not followed, and where a folder may not be read it says "at least". On by itself, can be switched off. Needs nothing else, comes with the extras after the big gaps
- **Unpack everything common (Mini, 2 January 2027):** 7z, RAR (2.9 to 7, in parts too), ZIP, TAR, GZ, BZ2, XZ, ZST, CAB and **ISO** (ISO 9660 with Joliet and Rock Ridge, UDF) can be unpacked, encrypted ZIP, 7z and RAR after asking for the password. ZIP and 7z can be packed, with a password too. Not yet: RAR older than 2.9, its filter for Itanium, and links inside of archives. "Alle extrahieren" works the same for all, with remaining time and password. Later they open like folders, and an ISO can also be connected as a drive. As with ZIP, a process of its own without rights reads the foreign file, and nothing may be written outside the target folder. RAR is only unpacked, never packed: the licence of the official code forbids that and does not fit ours, so the reader follows free descriptions and the BSD code of libarchive. Steps: **EP-A** TAR, GZ, ISO, **EP-B** 7z, XZ, BZ2, ZST, CAB and passwords, **EP-C** RAR (built on 2 January 2027, `ordner/src/archive`) · **EP-D** opening like folders, ISO as a drive · „Im Kennwortspeicher merken“ once there is such a store
- **Compare files and folders (Mini, 2 January 2027: „Unterschiede in Dateien und Ordnern anzeigen“):** mark two things, right click, "Vergleichen", or drop them into the window. It is for everybody, not only for the pro mode.
  - **Text:** side by side or one below the other, changed lines and within them the changed words, jump from one difference to the next, ignore spaces and capitals, take a place over to the other side. Also three files with a common origin, later as the tool for Git
  - **Folders:** what is only left, only right, newer or different, by size and time or by content. Same ones can be hidden. Copying over is always shown first and can be undone
  - **Pictures** on top of each other with a slider or the differences colored, Word, Excel and presentations by their text and cells
  - **PDF by its pages (Mini, 2 January 2027, after the mockup showed bytes):** both files as real pages side by side, turning and zooming together, changed words and pictures marked on the page, a list of what is different, pages that were added or are missing. Also only the text, or one page on top of the other. An added page does not shift all the others. Scans without text are compared as pictures, and NyuOS says so. `os/pdfblatt` reads and draws the pages already
  - **Byte by byte** is never the first thing shown for a kind that NyuOS can read. It comes for unknown kinds and by choice. If a kind cannot be read, one sentence says that
  - Color is never the only sign. Large files stay fluent. Foreign files are read by a process without rights
  - Steps: **CF1** clickable mockup (approved by Mini on 2 January 2027 with the page view for PDF, build it exactly like that: NyuOS-Design, `entwuerfe/2027-01-02/vergleichen-ausprobieren.html`) · **CF2** text and folders · **CF3** PDF, pictures, bytes, three files · **CF4** Word, Excel and presentations. `fc` and `comp` in the console use the same core
- **Earlier versions of a file (Mini, 2 January 2027: „frühere Versionen von Dateien sehen [...] und wiederherstellen“, „mit dem Backup-Feature connecten“):** right click, "Frühere Versionen", for files and folders, also for something deleted through its folder. Not built yet.
  - **One list from all sources,** each with its sign: states that NyuOS keeps on the PC by itself (snapshots, needs Btrfs from 8.2b), every backup that can be reached (section "Sicherung", Z1) and the versions of a NAS, if it offers them. A backup that is not connected right now is named, not left out
  - **Look before taking back:** preview of the old state, and "Vergleichen" shows what has changed (see above). Then put it back, save it beside the present one or only take single places. The present state is kept as a version first, so putting back can be undone too
  - **By itself and without filling the disk:** unchanged states are not listed twice, old ones thin out (each hour for a day, each day for a month, then weekly), a limit for the space and the newest state of a file always stays. Single folders can be left out, and a file can be forgotten in all local states
  - For Windows programs the tab "Vorgängerversionen" and the paths `@GMT-…` work with the same states
  - Steps: **FV1** clickable mockup · **FV2** list and putting back from backups, together with Z1 · **FV3** local states with Btrfs · **FV4** NAS
- **Duplicates: find them, and store the same thing only once (Mini, 2 January 2027: „identische Sachen halt wirklich nur einmal gespeichert [...], aber trotzdem als 2 angezeigt“):** two parts that belong together.
  - **Finding them** in "Dateien" and under "Speicher": same content, no matter what the names are. First by size, then by a fingerprint, at the end byte by byte, so nothing is called the same that is not. Groups with preview, place, date and the space to be won. For pictures also "nearly the same", clearly marked as a guess. System folders, folders of programs and clouds stay out. NyuOS suggests, but marks nothing for deletion by itself, at least one copy of each group always stays, and everything goes to the recycle bin
  - **Stored once, seen twice:** Btrfs (8.2b) lets two files share the same data. They remain two independent files: whoever changes one does not change the other, NyuOS then stores only the difference. Copying on the same drive is done at once and takes no space at first. What is already there twice is put together quietly in the background, on mains power and when nobody works. Before that the file system compares the data itself, so a mistake cannot mix up two files
  - **Said honestly:** sizes show what a file needs and what deleting really frees. And a shared file is no backup: if the place on the drive breaks, both are broken. That does not work between two drives, and not on FAT or exFAT sticks
  - Windows programs use the same way through `FSCTL_DUPLICATE_EXTENTS_TO_FILE`, and `CopyFile` uses it by itself
  - Steps: **DU1** clickable mockup · **DU2** finding and clearing up (needs nothing that is missing) · **DU3** copying without space, with Btrfs · **DU4** putting together in the background
- **Eigenschaften** für Datei, Ordner, Laufwerk und mehrere auf einmal: Größe, Zeiten, Attribute, Details, Rechte, „Öffnen mit“ ändern, Verknüpfungen bearbeiten.
- **Rechtsklick:** „Öffnen mit“, „Verknüpfung erstellen“, „Senden an“, „Als ZIP packen“ und „Alle extrahieren“, an Start oder Leiste anheften, Einträge anderer Programme, „In Konsole öffnen“.
- **Ansicht:** Spalten wählen und umordnen, Gruppieren, Detailbereich, Inhaltsansicht, Dateiendungen und geschützte Dateien ein- und ausblenden, Kontrollkästchen, Ansicht für alle Ordner übernehmen.
- **Links:** Ordnerbaum zum Aufklappen, Favoriten selbst anheften und ordnen, Startseite mit zuletzt benutzten Dateien.
- **Suche** nach Art, Datum, Größe und Inhalt, gespeicherte Suchen.
- **Laufwerke:** Auswerfen, Umbenennen, Formatieren, Prüfen, Netzlaufwerk verbinden, Netzwerkumgebung.
- **Außerdem:** frühere Versionen, Standardordner an einen anderen Ort legen, Ordnersymbol ändern, Freigeben, Vorschaubilder für Videos und PDF.

**Pro-Modus (ab Werk aus, ein Schalter)**

| Bereich | Inhalt |
|---|---|
| Umbenennen | auch ohne Pro-Modus per Rechtsklick (Vorbild PowerRename, Mini, 30.12.2026). Viele Dateien auf einmal, mit Nummern, Datum und Aufnahmedaten. Suchen und Ersetzen geht mit der einfachen Mustersuche und denselben anklickbaren Bausteinen wie im Editor, echte reguläre Ausdrücke bleiben umschaltbar. Unterordner, nur Name oder nur Endung, Groß und Klein, alles rückgängig. Die Vorschau zeigt jeden neuen Namen, bevor etwas passiert |
| Vergleichen | zwei Ordner gegenüberstellen und abgleichen. Vorher ist zu sehen, was kopiert, ersetzt und gelöscht wird |
| Rechte | Besitzer und Zugriffsliste ansehen und ändern, dazu die wirksamen Rechte eines Benutzers |
| Prüfen | Prüfsummen (SHA-256 und andere) berechnen und vergleichen, Signaturen anzeigen, nach dem Kopieren gegenlesen |
| Überblick | alle Unterordner als eine Liste, Platzbedarf je Ordner, doppelte Dateien |
| Entfernt | Netzfreigaben (SMB) und Server über SFTP wie einen Ordner benutzen |
| Befehle | Eingabezeile im aktuellen Ordner, Pfad kopieren, als Administrator öffnen, eigene Befehle und Skripte als Knopf |
| Arbeitsbereiche | Tabs und geteilte Fenster unter einem Namen speichern und mit einem Klick öffnen |

Welches Programm eine Datei blockiert, zeigt der Systemmonitor. Lässt sich etwas nicht löschen, umbenennen, verschieben oder überschreiben, steht es künftig gleich in der Meldung von „Dateien“ (Wunsch vom 30.12.2026): Symbol und Name des Programms, bei mehreren alle, dazu „Zum Fenster“, „Beenden“ und „Noch einmal“. Beenden fragt das Programm erst freundlich, damit es sichern kann. Bei Ordnern steht auch, welche Datei darin es ist. Dieselbe Angabe bekommen „Editor“ und die anderen eigenen Programme beim Speichern, und im Rechtsklick gibt es „Wer benutzt das?“. Die Abfrage dafür gibt es schon (`rstrtmgr`). Standardprogramme stehen in den Einstellungen, Belegung und Aufräumen dort unter „Speicher“ (Abschnitt 12, Regel 1).

**Aussehen:** neutral wie Einstellungen und Systemmonitor, hell und dunkel, viel Luft. Der Pro-Modus ergänzt Werkzeuge, er baut das Fenster nicht um. Das Kontextmenü bleibt kurz, Seltenes steht unter „Mehr“. `Win+E` öffnet „Dateien“, `Strg+K` sucht Befehle, alles geht auch nur mit der Tastatur. Der Entwurf wird vor dem Bau als Bild abgestimmt.

**Technik**

- Eigenes Fensterprogramm in Rust wie die Einstellungen, ohne Browser-Komponente. Nichts davon kommt in den Kernel.
- **Gibt es schon:** Meldungen bei Dateiänderungen, Dateizuordnungen mit „Öffnen mit“, Dateilisten in der Zwischenablage, Zugriffslisten im Format von NT, Kopieren und Verschieben ganzer Ordner in `shell32`.
- **Dateien ziehen zwischen Programmen** geht seit dem 24.12.2026, über `DragAcceptFiles` und `DoDragDrop`. Geprüft zwischen zwei Fenstern von „Dateien“, von dort nach Notepad++ (öffnet), nach 7-Zip (packt oder legt ins offene Archiv) und aus 7-Zip heraus. Der Kernel (`desktop/carry.rs`) gibt die Liste nur weiter, wenn der Benutzer gerade selbst über dem Ziel losgelassen hat, einmal und nie von einem Programm ohne an eines mit Administratorrechten. Offen: über fremden Fenstern geht nur Kopieren, und es wandern nur Dateien, noch kein Text.
- **Symbole:** `shell32` und „Dateien“ benutzen dieselben Zeichnungen (`windows/dateiart`), Programme zeigen ihr eigenes Symbol.
- **Es fehlen** harte und symbolische Links und Pfade über 1.024 Zeichen. Windows erlaubt gut 32.000. Papierkorb und Fortschritt beim Kopieren gibt es seit dem 24.12.2026.
- Papierkorb, Ziehen und Fortschritt entstehen in den Windows-Bibliotheken und nicht in „Dateien“. Dann haben auch Explorer++, 7-Zip und jeder andere Dateimanager etwas davon.
- **Rechte setzt der Kernel durch, nicht die Oberfläche.** „Dateien“ selbst läuft ohne Administratorrechte, gefragt wird nur für den einzelnen Vorgang.
- **Vorschau und Archive** lesen fremde Dateien. Das macht ein eigener Prozess mit möglichst wenig Rechten. Stürzt er ab, bleibt das Fenster offen. Archive dürfen nie außerhalb des Zielordners schreiben.
- **Kein Datenverlust:** Verschieben auf ein anderes Laufwerk löscht das Original erst, wenn die Kopie vollständig geschrieben ist. Dafür gibt es Tests mit Abbruch, vollem Datenträger und abgezogenem Laufwerk.
- Zugangsdaten für Server liegen verschlüsselt, nie im Klartext in einer Datei.

**Ziele zum Nachmessen:** Fenster sichtbar in unter 200 ms, ein Ordner mit 100.000 Dateien ohne Ruckeln. Ein langsames Netzlaufwerk hält nie das ganze Fenster auf.

**Stufen**

1. Alltag in Schritt 6.3: Ansichten, Tabs, zwei Ordner nebeneinander, Papierkorb, Rückgängig, Kopieren mit Warteschlange, Suche im Ordner, Vorschau für Bilder und Text. **Gebaut am 24.12.2026**, offen sind die Spaltenansicht und das Okay zum Aussehen
2. Pro-Modus ohne Netz: Umbenennen, Rechte, Prüfen, Überblick, Befehle, Vergleichen, Arbeitsbereiche. Dazu Archive und Markierungen
3. SFTP und SMB, Vorschau für PDF, Ton und Video. Ton und Video brauchen Schritt 6.9

**Seite „Speicher“ (24.12.2026, Entwurf 6):** je Laufwerk eine Karte mit Balken, darunter ein Baum nach Art oder nach Ordnern, von groß nach klein. Gezählt wird in einem eigenen Thread mit den Rechten des Benutzers, was er nicht lesen darf, steht als „Andere Benutzer und Verwaltung“ da. Ein Rechtsklick zeigt die Datei in „Dateien“ oder löscht sie nach Rückfrage endgültig, Systemordner und Programme lassen sich hier nicht löschen. Arten wie Spiele und Virenschutz kommen dazu, sobald es sie gibt.

### Systemmonitor (Wunsch vom 23.12.2026)

Der Systemmonitor zeigt für ganz NyuOS, was läuft und was den PC auslastet: aufgeräumt und modern, mit allem, was man im Alltag braucht, und einem Pro-Modus für Leute, die Systeme betreuen. Er ist die eigene Oberfläche aus der Tabelle oben. `bottom` bleibt der Anfang im Terminal.

- **Name:** „Task-Manager“ heißt er bewusst nicht, so heißt das Programm von Windows. „Systemmonitor“ ist vorläufig.
- **Maßstab:** mindestens alles, was der Task-Manager von Windows 11 kann. Weggelassen wird nur die UAC-Virtualisierung, eine Altlast für sehr alte Programme.

**Für alle (Voreinstellung)**

- **Übersicht:** CPU, Arbeitsspeicher, Grafik, Datenträger und Netzwerk mit Verlauf. Die CPU lässt sich auf einzelne Kerne und Threads umschalten. Technische Angaben wie Takt, Cache oder Treiber sind eingeklappt, eine kleine Ansicht zeigt nur die Werte.
- **Hinweise:** Auf Wunsch steht oben im Klartext, was gerade bremst oder auffällt. Ab Werk aus, damit die Übersicht ruhig bleibt.
- **Apps:** nach Programm gruppiert, getrennt nach Apps, Hintergrund und System. Mit Suche, Sortieren, Beenden und Neustarten, „Reagiert nicht“, Sparsam-Modus und dem Starten von Programmen, auch als Administrator.
- **Verlauf:** was in den letzten 15 Minuten los war, nur im Arbeitsspeicher. Dazu der Verbrauch pro App über 30 Tage, der auf dem PC gespeichert wird und sich löschen lässt. Beides verlässt den PC nie.
- **Autostart:** was mitstartet, wie stark es den Start bremst, mit Schalter zum An- und Ausschalten. Es ist derselbe Schalter wie unter „Apps“ in den Einstellungen.
- **Blockierte Dateien:** Datei hineinziehen und das Programm sehen, das sie offen hat.
- **Optionen:** Startseite, wie oft die Werte neu kommen, immer im Vordergrund, beim Verkleinern verstecken, vor dem Beenden fragen.

**Was dem Systemmonitor zum Task-Manager von Windows noch fehlt (Wunsch vom 24.12.2026: erst alles, was der Task-Manager kann, dann unsere Zusätze, alles in unserem Design und vorher als Bild)**

- **Dienste:** eigene Seite mit Name, Beschreibung, Status, PID und Gruppe, dazu starten, anhalten, neu starten und der Sprung zum Prozess und zurück. Die Dienstverwaltung dafür gibt es schon.
- **Benutzer:** wer angemeldet ist und was er braucht, mit Trennen und Abmelden.
- **Verbrauch je App** über 30 Tage: CPU-Zeit und Netzwerk.
- **Details je Prozess:** CPU-Kerne festlegen (Affinität), worauf er wartet, Speicherabbild, Dateipfad öffnen, Eigenschaften, im Internet suchen, Sparsam-Modus, mehr Spalten (Sitzung, Handles, Seitenfehler, Arbeitssatz, Plattform 32/64 Bit, erhöht, Ein- und Ausgabe).
- **Übersicht:** Grafikkarte, jeder Datenträger und jede Netzwerkkarte einzeln, Takt, Sockel, Cache, Virtualisierung, Aufteilung des Arbeitsspeichers, Antwortzeit der Datenträger.
- **Autostart:** Hersteller, wie stark es den Start bremst, Dateipfad öffnen.
- **Optionen:** immer im Vordergrund. Weitere Spalten bei „Apps“: Grafikkarte, Stromverbrauch, Hersteller.

**Pro-Modus (ab Werk aus, ein Schalter)**

| Bereich | Inhalt |
|---|---|
| Prozesse | Baum oder Liste mit wählbaren Spalten: PID, Status, Befehlszeile, Benutzer, Signatur, Isolation und mehr. Beenden einzeln oder mit Unterprozessen, anhalten und fortsetzen |
| Prozess im Detail | offene Dateien, geladene DLLs, Threads und worauf sie warten, Speicherabbild, Priorität und CPU-Kerne bis zum Ende des Prozesses |
| Netzwerk | Verbindungen je Prozess, welcher Prozess welchen Port belegt, Verweis zur passenden Regel der Firewall |
| Benutzer | wer angemeldet ist und wie viel er braucht, sperren, wechseln, abmelden |
| System | Dienste starten, anhalten und neu starten, geplante Aufgaben, Ereignisse |
| Leistung pro App | dauerhaft festlegen, welche App zuerst drankommt, wenn viel los ist: Vorrang, Normal oder Sparsam. CPU-Kerne sind eingeklappt |
| Bericht | Zustand des Systems für den Support. Vor dem Weitergeben ist zu sehen, was darin steht, persönliche Angaben lassen sich weglassen |

**Aussehen:** wie die Einstellungen, hell und dunkel, viel Luft. Der Name steht nur in der Titelleiste, Erklärungen stehen unter der Überschrift. Farbe nur als kleiner Akzent und dort, wo etwas auffällt. `Strg+Umschalt+Esc` öffnet ihn, `Strg+K` sucht Apps, Bereiche und Befehle. Ein klickbarer Entwurf mit Beispieldaten ist in Abstimmung. Offen sind darin noch die dunklen Farben, das Symbol und der endgültige Name.

**Technik**

- Eigenes Fensterprogramm in Rust wie die Einstellungen, ohne Browser-Komponente. Nichts davon kommt in den Kernel außer den Abfragen selbst.
- **Stand 24.12.2026 (Zweig `systemmonitor`, Aussehen freigegeben und auf `main`):** Das Programm liegt in `os/windows/monitor` und hat Übersicht mit kleiner Ansicht, Apps mit Einzelansicht, Verlauf, Autostart, Blockierte Dateien, Optionen und im Pro-Modus Prozesse und Netzwerk. `Strg+Umschalt+Esc` und das Menü der Taskleiste öffnen ihn. Der Kernel liefert dafür Prozesse, Threads, CPU-Zeit, Speicher, Ein- und Ausgabe, Verbindungen und die Fenster, die nicht mehr reagieren.
- **„Über dieses System“** (24.12.2026, Entwurf 5) zeigt Prozessor, Mainboard, Grafik, Bildschirm, jeden Speicherriegel, jedes Laufwerk, Netzwerk, Ton und USB mit Modell, zum Kopieren oder als Textdatei, ohne Seriennummern. Die Angaben kommen aus den Tabellen der Firmware (SMBIOS über `GetSystemFirmwareTable`), vom Prozessor, vom Bildschirm und vom PCI-Bus. Die Auswertung (`einstellungen/src/hardware.rs`) ist auf einem echten PC geprüft. Namen von PCI-Geräten kommen aus der Liste des PCI ID Project (`daten/geraete.txt`). Offen: Modell und Größe bei SATA und NVMe (brauchen Treiber), Speicher der Grafikkarte (10.1).
- **Autostart** führt NyuOS jetzt auch aus: Nach dem Anmelden startet `oeffnen.exe /anmeldung`, was in den Schlüsseln `Run` und `RunOnce` steht und nicht ausgeschaltet ist. Wer nur gesperrt hat, bekommt nichts doppelt. Programme, die Administratorrechte verlangen, starten nicht mit. `RunOnce` für alle Benutzer kommt mit den Installern in 6.6.
- **Unter Volllast** geht er in unter einer Sekunde auf, auch wenn vier Programme ununterbrochen rechnen. Dafür gibt der Scheduler einem Programm, auf dessen Ereignis hin es weitergeht, für eine Zeitscheibe eine Stufe mehr, wie Windows. Das hilft jedem Fenster. Der Test „laufzeiten“ öffnet unter dieser Last jeden Bereich. Seit dem 25.12.2026 behält außerdem ein Programm, das verdrängt wird, den Rest seiner Zeitscheibe und kommt als Nächstes dran, wie bei Windows. Programme starten rund viermal so schnell, weil die Bibliotheken des Systems im Speicher bleiben, bis jemand den Platz braucht.
- **Bewusst noch offen:** Grafik (kommt mit 10.1), Verbrauch über 30 Tage (braucht einen Dienst, 6.6), Sparsam-Modus, „immer im Vordergrund“ (kann der Schreibtisch noch nicht), wie stark ein Programm den Start bremst.
- Die Abfragen folgen den Windows-Formaten, soweit es sie gibt. Dann laufen auch `sysinfo`, `bottom` und später System Informer damit.
- **Rechte setzt der Kernel durch, nicht die Oberfläche.** Ohne Administratorrechte sieht und beendet man nur eigene Programme, für alles andere wird gefragt. Teile, ohne die das System nicht läuft, lassen sich nicht versehentlich beenden.
- Er muss auch dann noch aufgehen, wenn ein Programm die CPU oder den Speicher auslastet. Dafür gibt es einen eigenen Test.

**Stufen**

1. Schritt 6.2: Übersicht, Apps, Verlauf, Autostart, Blockierte Dateien, Optionen, dazu Prozesse und Netzwerk. Dienste folgen mit Schritt 6.6
2. Danach: Leistung pro App, Speicherabbild, geplante Aufgaben, Ereignisse und Bericht
3. Mit den Schritten, die sie erst möglich machen: Benutzer ab 8.3, Isolation ab 9.1, Auslastung der Grafik ab 10.1

## 12. Einstellungen

Vorbild ist die Einstellungsseite von Socix: gruppierte Listen im Apple-Stil. Übernommen wird das Prinzip, keine Apple-Symbole, -Schriften oder -Grafiken.

### Von Socix übernommen

- Gruppierte Listen. Jede Zeile hat Symbol, Namen, kurze Erklärung und, wo sinnvoll, den aktuellen Wert.
- Breites Fenster: Bereiche links, Inhalt rechts. Schmales Fenster: eine Liste, die Seite für Seite tiefer führt.
- Erklärungen stehen direkt unter Schalter oder Gruppe und sagen, was an und aus bedeutet.
- Änderungen gelten sofort, mit sichtbarer Rückmeldung.

### Stand

`Einstellungen` steht im Startmenü, das Menü beim Rechtsklick auf den Schreibtisch führt auch dorthin (`os/windows/einstellungen`). Es gibt nur Bereiche, die etwas tun: Darstellung, Taskleiste, Sperrbild, Konto, Speicher, Netzwerk, Datum und Uhrzeit, Standardprogramme, Datenschutz & Sicherheit, Über dieses System.

- **Hintergrundbild:** vier gezeichnete, mitgelieferte aus `C:\Windows\Bilder` und eigene Dateien, PNG oder JPEG. Der JPEG-Leser (`grafik/src/jpeg.rs`) kennt gewöhnliche und stufenweise Bilder und die Drehung aus der Kamera. CMYK lehnt er ab. Mit Pillow verglichen stimmt er bis auf höchstens 2 von 255 je Farbe. Für Vorschaubilder entpackt er auf Wunsch gleich verkleinert (`read_at_least`), das ist drei- bis viermal so schnell.
- Der Kernel liest nie Bilddateien. Das Programm rechnet das Bild in Bildschirmgröße, `NyuSetWallpaper` nimmt nur fertige Punkte, und nur vom Programm im Vordergrund.
- Die Wahl steht in der Registry (`Software\NyuOS\Darstellung`) und wird beim Hochfahren wieder geholt.
- **Suche** (Strg+F) über alle Bereiche, auch nach anderen Wörtern. Im schmalen Fenster steht erst die Liste da, dann ein Bereich mit einem Knopf zurück.
- **`ms-settings:`** öffnet einen Bereich, auch im schon offenen Fenster. Eine Adresse wählt nur aus, was zu sehen ist, und ändert nie etwas. Die Eingabezeile versteht Adressen auch.

### Aufbau

| Gruppe | Bereich | Inhalt |
|---|---|---|
| Oben | Suche, Konto | Profil, Passwort, Anmeldung, weitere Benutzer |
| Verbindungen | Netzwerk | WLAN, LAN, VPN, Proxy |
| | Bluetooth & Geräte | Bluetooth (Entwurf `bluetooth.png`), Maus, Grafiktablett, Controller, Drucker und Scanner (Entwurf `drucker.png`) |
| Bild & Ton | Darstellung | Hell/Dunkel, Akzentfarbe, Hintergrund, Taskleiste, Startmenü |
| | Bildschirme | Anordnung, Auflösung, Skalierung, Bildrate, HDR, Farben, Nachtmodus |
| | Ton | Ausgabe, Mikrofon, Lautstärke pro App, Latenz |
| | Mitteilungen | pro App, Nicht stören |
| Apps & Schutz | Apps | installierte Apps, Standard-Apps, Autostart, Kompatibilität pro App |
| | Datenschutz & Sicherheit | Kamera, Mikrofon, Standort, Firewall, Virenschutz, Verschlüsselung |
| System | Updates | System, Treiber und Programme, Verlauf, Zurücksetzen auf vorherige Version |
| | Speicher | Laufwerke, Belegung, Aufräumen |
| | Sicherung | Ziele, Zeitplan, Zurückholen, andere Backup-Programme (Entwurf `sicherung.png`) |
| | Energie | Ruhezustand, Leistungsmodus, Akku |
| | Sprache & Zeit | Sprache, Region, Uhrzeit |
| | Tastatur | Layout je Tastatur, Erkennen, Tastenkürzel |
| | Bedienungshilfen | Sehen, Hören, Bedienen |
| | Über dieses System | Hardware, Version, Lizenzen |

### Wünsche vom 24.12.2026 (noch nicht gebaut, zu allem Sichtbaren erst ein Bild)

- **Profilbild je Konto (Bild freigegeben am 24.12.2026):** in den Einstellungen unter „Konto“ wählbar, zu sehen beim Anmelden, im Startmenü und an der Karte für Rechte. **Gebaut am 25.12.2026:** eigenes Bild mit Ausschnitt, Vorlage oder Buchstabe, zu sehen beim Anmelden, im Startmenü und auf der Rechtekarte.
- **Einfärben überarbeiten:** Es sieht noch nicht sauber genug aus. Erst vergrößert ansehen, woran es liegt, dann Vorschläge als Bild.
- **Startseite im Dateimanager (Wunsch vom 26.12.2026, Entwurf `dateien-start.png`, freigegeben am 26.12.2026):** nicht nur „Dieser PC“, sondern eine Seite für alle Orte, wie „Start“ bei Windows 11, nur mit mehr drauf. Sie ersetzt die geplante Übersicht der Laufwerke.
  - **Inhalt:** Laufwerke mit freiem Platz, USB und eingehängte Abbilder mit Auswerfen, Netzwerk (NAS), zuletzt benutzte Dateien und Favoriten. Was es nicht gibt, steht nicht da. Kein Schnellzugriff: Die eigenen Ordner sind schon links angeheftet (Mini, 26.12.2026).
  - **Weg dorthin:** Win+E, neuer Tab, „Start“ in der Seitenleiste, Pfeil nach oben von jedem Laufwerk.
  - **Nie warten:** Ein NAS, das nicht antwortet, hält weder das Fenster noch die anderen Karten auf. Es wird grau und sagt, was los ist.
  - **Warnung bei wenig Platz (Wunsch vom 26.12.2026, Entwurf `speicher-voll.png`, freigegeben am 26.12.2026):** „Wird knapp“ unter 10 % frei, höchstens aber unter 50 GB, sonst warnt eine große Platte viel zu früh. „Fast voll“ unter 2 %, höchstens unter 10 GB. Je Stufe eine Mitteilung, danach erst wieder, wenn zwischendurch genug Platz war. Sie kommt in die Pille, mit „Aufräumen“ und „Nicht mehr melden“, ohne Pille als Karte. Abschaltbar in der Mitteilung selbst für dieses Laufwerk und in den Einstellungen unter „Speicher“ je Laufwerk oder ganz. Netzlaufwerke melden ab Werk nichts. Admin Center und Einstellungen benutzen dieselben Grenzen.
  - **Aufräumen (Wunsch vom 26.12.2026, Entwurf `aufraeumen.png`, freigegeben am 26.12.2026):** Der Knopf „Aufräumen“ öffnet „Speicherplatz“ mit einer zweiten Ansicht, die gleich zeigt, was weg kann: temporäre Dateien, die seit 7 Tagen unverändert und nicht geöffnet sind, und was seit 30 Tagen im Papierkorb liegt. Beides ist angekreuzt. Nicht angekreuzt sind der Zwischenspeicher der Browser und alte Installationsdateien in „Downloads“. Jede Gruppe lässt sich aufklappen, gelöscht wird endgültig. Auf Wunsch von selbst: aus (ab Werk), bei wenig Platz oder jede Woche, danach mit Mitteilung. Von selbst nie: eigene Dateien, Installationsdateien, Geöffnetes, Dateien anderer Benutzer. Verknüpfungen wird nie gefolgt, und jede Datei wird direkt vor dem Löschen noch einmal geprüft
  - **Mello:** Tab im Suchfeld öffnet sie rechts. Die Treffer stehen links als normale Dateien, im Gespräch grenzt man weiter ein. Sie sucht nur an freigegebenen Orten und ändert nichts. Die Seite geht vollständig ohne sie.
  - **Symbole für Laufwerke (Wunsch vom 26.12.2026, Entwurf `laufwerk-symbole.png`, freigegeben am 26.12.2026):** Oben links am Laufwerk steht, wofür es da ist, an der Stelle, an der C: das Logo hat, und links in der Seitenleiste statt des Laufwerks. Zur Wahl: Spiele, Dokumente, Bilder, Videos, Musik, Downloads, Programme, Sicherung, Arbeit, Code, Privat, keins. Gewählt wird per Rechtsklick über „Symbol …“. NyuOS schlägt eins vor, nur nach Ordnernamen auf der obersten Ebene, etwa Spiele bei „SteamLibrary“ oder Bilder bei „DCIM“. Gemerkt je Benutzer und Datenträger, nicht je Buchstabe. Bau nach dem Umzug des Repos.
  - **Gebaut am 26.12.2026:** Laufwerke mit freiem Platz, „Zuletzt benutzt“ (dieselbe Liste wie im Startmenü), Favoriten, die beim Umbenennen und Verschieben mitgehen, farbige Zeichen für bekannte Ordner in der Seitenleiste, Alt+Pos1. Von der Startseite aus wird beim Ziehen kopiert, verschoben nur mit Umschalt, und nichts gelöscht. Offen: Das Suchfeld sucht hier erst auf der Seite selbst, noch nicht an allen Orten. „Verwalten“ im Menü kommt, sobald das Admin Center eine Seite für Datenträger hat. Ebenfalls gebaut sind die Warnung und das Aufräumen, auch von selbst. Damit beim Einstellen nichts verschwindet, was noch bleiben sollte, beginnt es frühestens 10 Minuten nach der letzten Änderung. Bei wenig Platz läuft es höchstens einmal am Tag. Nach dem Aufräumen ist nichts mehr angekreuzt.
  - **Reihenfolge:** 1. Seite mit Laufwerken, zuletzt Benutztem und Favoriten, gebaut. 2. Netzwerk mit den Netzlaufwerken (nächster Punkt), SMB zuerst. 3. Mello mit M1. USB-Sticks erscheinen mit dem USB-Speicher aus 8.2, Abbilder mit „Datenträger und Abbilder“.
- **Netzlaufwerke im Dateimanager (SMB gebaut am 30.12.2026,** auch `net use` und `net view`, dazu die Seite „Netzwerk“ und das Fenster „Verbinden“; Geräte findet NyuOS noch nicht selbst, und NFS, SFTP und AFP fehlen**),** ohne Zusatzprogramm: SMB, NFS, SFTP und die Freigaben von Apple (AFP; neuere Macs geben über SMB frei). Sie kommen nach der Übersicht der Laufwerke.
  - Einbinden nur für jetzt oder dauerhaft.
  - Dauerhafte wahlweise nur in bestimmten Netzen: zu Hause verbindet sich das NAS von selbst, in der Firma versucht es das gar nicht erst.
- **VPN ohne Zusatzprogramm:** WireGuard, OpenVPN und IPsec direkt in den Netzwerk-Einstellungen.
  - **Confirmed by Mini on 2 January 2027.** No client of another maker needed. Nothing is built, until now it had no step of its own. Steps VP1 to VP5:
  - **An extra, not there from the start (Mini, 2 January 2027):** one switch under "Zusatzfunktionen", and a choice in the setup, so that it also comes from the stick without internet. Inside it WireGuard, IPsec and OpenVPN can each be left out or removed later. Whoever needs none of it removes VPN completely: then there is no page, no tile, no service and no network card for it
    - **Easy to find:** the search knows it by "VPN", "WireGuard", "OpenVPN" and "IPsec" and offers to install it. Opening a `.conf` or `.ovpn` file does too, and then only installs the kind this file needs
    - **Removing** asks what shall happen to saved connections: keep them for later, encrypted, or delete them with their keys. A kind that is in use by a connection says which one
    - The way through the kernel (VP2) stays small and lies still without an installed kind
  - **Add a connection:** open or drop a file (`.conf` of WireGuard, `.ovpn`), scan a WireGuard code with the camera, or type it in. Keys and passwords are stored encrypted for your account and never shown in full again
  - **In the control center (Mini, 2 January 2027):** the circle of the tile switches the last VPN on and off. The arrow opens the list, where you pick which one to connect to, and below it how much goes through: **everything** (full tunnel) or **only its networks** (split tunnel), for each connection, without opening the settings. It is remembered and can be changed while connected. If the server or the company sets it, the choice is locked and says why
  - **Use it:** switch in the control center and in "Netzwerk", with a sign in the bar while it is on. By itself in chosen or unknown WLANs, if wanted
  - **Internal names, split DNS (Mini, 2 January 2027):** for each connection a list of domains behind it, for example `intern.beispiel.de`, and the name server there. Questions about these domains and everything below them go through the VPN to that server only, all other names as usual. So devices at home or in the company can be reached by name without sending all traffic through the VPN
    - Comes along from the file where it names them (domains after `DNS =` in WireGuard, `dhcp-option` in OpenVPN, IKEv2 sends them while connecting), and can be changed by hand
    - The most exact domain wins if two VPNs are on. The addresses found also get their way through the VPN, otherwise the name would be known but nothing would arrive
    - While the VPN is off, these names are not asked on the internet, so nobody learns about them. NyuOS says that the VPN is missing instead of "not found". Can be switched off for domains that also exist outside
    - Holds for every program that asks NyuOS. A browser with its own DNS over HTTPS goes past it, NyuOS recognizes that as far as possible and says so
    - A test field shows the address of a name and which way the question took. Part of VP2, as every kind of VPN needs it
  - **Nothing gets past it:** on request everything stops when the VPN drops, name lookups and IPv6 go through it too. Or only chosen networks or programs use it. NyuOS shows which
  - **For everybody on the PC or only one user.** Setting one up for everybody needs an administrator
  - **Programs of VPN makers** with a driver of their own for Windows do not run, because NyuOS cannot load such drivers. Where the maker offers a WireGuard, OpenVPN or IKEv2 file, that works here
  - **VP1** clickable mockup: done and **approved by Mini on 2 January 2027**, build it exactly like that (`vpn*.png` in NyuOS-Design under `entwuerfe/2027-01-02`). **VP2** a network card in software that the kernel can route through, and WireGuard (small, modern, open description). **VP3** IPsec with IKEv2, as companies and routers use it, with password or certificate. **VP4** OpenVPN with TLS, as a process of its own with few rights. **VP5** switching on by itself, per program, blocking without VPN
  - **Order:** WireGuard first, the others after it. Before taking any code from others check its licence. WireGuard is done when a tunnel to a Linux server carries files for an hour, survives a change of network, and nothing leaves beside it
- **Remotedesktop (RDP, Wunsch vom 25.12.2026):** NyuOS lässt sich über RDP fernsteuern und verbindet sich selbst mit anderen Rechnern. Ziel ist alles, was RDP unter Windows kann, zum Beispiel Zwischenablage, Ton, Laufwerke, Drucker und mehrere Bildschirme. Man meldet sich mit dem eigenen Benutzer an und sieht seine Sitzung, egal ob man am Gerät sitzt oder von fern kommt. Ausführlich im Abschnitt „Remotedesktop: verbinden und verbinden lassen“, noch nicht gebaut.
  - **Mehrere Leute gleichzeitig,** auch auf einem normalen PC, anders als bei Windows 11. Das lässt sich in den Einstellungen ein- und ausschalten.
  - Vor dem Bauen klären: was passiert, wenn derselbe Benutzer am Gerät und von fern angemeldet ist, und wer sich von fern anmelden darf. Die Seite in den Einstellungen kommt vorher als Bild.
- **Mehrere Datenträger (gebaut am 25.12.2026):** bis zu 8 Datenträger mit GPT oder MBR, jede FAT32-Partition bekommt ab `D:` einen eigenen Buchstaben. `C:` liegt immer auf dem ersten Datenträger. Dateien, Konsole, Einstellungen und „Über dieses System“ zeigen alle, jedes Laufwerk hat seinen eigenen Papierkorb und eigene Rechte. Verschieben auf ein anderes Laufwerk kopiert und löscht das Original erst, wenn die Kopie ganz geschrieben ist.
  - Ausprobieren in der VM: `python run.py --laufwerk`.
  - Offen: andere Dateisysteme als FAT32, Buchstaben ändern, Einstecken und Abziehen im Betrieb. Was `MoveFileEx` mit Ordnern über Laufwerke hinweg meldet, ist noch nicht gegen echtes Windows gemessen.
- **Standardorte (Frage vom 25.12.2026):** Dokumente, Bilder, Downloads und neue Programme lassen sich wie bei Windows auf ein anderes Laufwerk legen. Entwurf `standardorte.png`, freigegeben und gebaut am 26.12.2026. Beim Umzug wird erst kopiert und verglichen, dann umgestellt und zuletzt am alten Ort gelöscht, Abbrechen lässt alles, wie es war. Fehlt ein Laufwerk beim Anmelden, steht der Ort rot in der Liste, und nichts wird heimlich woanders abgelegt. `CommonProgramFiles` bleibt auf C:.
- **Dunkles Aussehen,** in den Einstellungen wählbar, auch ganz abschaltbar:
  - Hell, gedämpft (Programme bleiben hell, aber nichts blendet) und dunkel.
  - Nach Uhrzeit mit fließendem Übergang: mittags weiß, ab etwa 16 Uhr dunkler, gegen 22 Uhr ganz dunkel. Offene Programme wechseln die Farben mit. **Seit dem 1.1.2027 ohne Stufen (Mini: „stetig dunkler werden über ein paar Stunden“):** 200 winzige Schritte, morgens ebenso zurück. Nur die Schrift wechselt einmal. Browser wechseln weiter auf einmal, sie kennen nur hell und dunkel.
  - **Hintergrund für Tag und Abend (Mini, gebaut am 30.12.2026):** Zu jedem Bild gehört auf Wunsch ein zweites für den Abend, der Schreibtisch blendet mit der Helligkeit vom einen ins andere (`WALLPAPER_EVENING`, `grafik::shade::share`). Der helle Ring geht von selbst in „Ring Nacht“ über, der rosa in „Ring Beere“. Offen: Effekte je Tageszeit und der nächste Punkt.
  - **Hintergründe, in denen die Sonne wandert (Mini, 30.12.2026 und noch einmal am 1.1.2027, wie bei Apple), für zwei echte Orte gebaut am 1.1.2027:** Morgen, Vormittag, Mittag, Nachmittag, Abendrot, Dämmerung und Nacht gehen im selben Bild ineinander über. Sonne und Mond stehen dort, wo sie am eigenen Ort gerade stehen
    - Zwei Wege: eine Reihe von Bildern je Sonnenstand, zwischen denen NyuOS weich blendet, oder ein gezeichnetes Bild, in dem Himmel, Licht und Schatten zum Sonnenstand gerechnet werden. Der eigene Ring bekommt den zweiten Weg, dort wandern Licht und Schatten mit
    - **Zwei eigene Landschaften (Mini, 1.1.2027),** selbst gezeichnet, ohne fremde Fotos: **Brouwersdam** in Zeeland als Vorschlag für den Standard, mit flachem Strand, Dünen, Holzpfählen, viel Himmel und Sonnenuntergang über der Nordsee. **Empuriabrava** in Spanien mit Kanälen, Booten und Bergen, dort kommt die Sonne morgens aus dem Meer. Erst der Ring, dann Brouwersdam, dann Empuriabrava
    - **Zwei echte Orte (Mini, 1.1.2027, gebaut),** neben den gezeichneten: **Brouwersdam, Zeeland** und der **Hafen von L’Escala, Costa Brava.** Grundlage sind Minis eigene Aufnahmen, die fehlenden Tageszeiten sind mit KI im selben Ausschnitt entstanden. Ohne Ortsdaten in der Datei und ohne erkennbare Leute, der Ort steht als Name am Bild
      - Eine Reihe ist ein Ordner mit `morgen`, `tag`, `abend`, `daemmerung` und `nacht`. Die Auswahl zeigt ihn als ein Bild. Auch eigene Ordner in „Bilder\Wallpaper“ gehen so. Welches Paar gerade dran ist, rechnet `nt::sun::scene` aus Auf- und Untergang am Ort
      - Im Speicher liegen nur die zwei Bilder, zwischen denen gerade übergeblendet wird. Das nächste Paar holt `Einstellungen.exe /tageszeit`
      - Alle Bilder gibt es einzeln auf nyuos.de, dazu als dynamischen Hintergrund für macOS (`web/macos.py`). Offen: auf einem echten Mac ansehen, Zuschnitte für Ultrawide und MacBook
    - Offen: eigene Reihen in den Einstellungen anlegen, indem man mehrere Bilder auswählt und Uhrzeiten oder Sonnenständen zuordnet. Apples Bilder liefern wir nicht mit
    - Der Übergang geht in winzigen Schritten, höchstens ein paar je Minute, damit es keine Leistung kostet
    - Ort und Rechnung sind dieselben wie für Hell und Dunkel und das Nachtlicht
- **Ziehen im Dateimanager (gebaut am 24.12.2026):** Die gezogenen Dateien hängen sichtbar gestapelt am Zeiger (`NyuSetCarried`). Offen: das Ziel hervorheben, wenn aus einem anderen Programm gezogen wird.
- **Papierkorb auf dem Schreibtisch (gebaut am 24.12.2026):** oben links. Leer und voll sehen verschieden aus, Doppelklick öffnet ihn, Dateien lassen sich darauf ziehen, Rechtsklick leert ihn.
- **Symbole auf dem Schreibtisch (gebaut am 24.12.2026):** Der Schreibtisch zeigt den Ordner „Desktop“ des Benutzers. Dateien, Ordner und Verknüpfungen lassen sich dort anordnen, umbenennen, kopieren, verschieben und löschen. „Dateien“ zeichnet sie in einem Fenster hinter allen anderen, das nur der vom Kernel gestartete Prozess bekommt (`NyuBackdrop`). Die Plätze stehen je Benutzer in der Registry unter `Software\NyuOS\Dateien\Schreibtisch`. Offen: Schreibtischmenü mit Raster und Sortieren (erst Bild), „Verknüpfung erstellen“ im Menü.
- **Mehrere CPU-Kerne im Kernel (gebaut am 24.12.2026, `kernel/src/cores.rs`, `memory/tlb.rs`, `scheduler.rs`):** Alle Kerne laufen, bis zu 64. Jeder hat eigene Daten, eigenen Zeitgeber und eigenen Leerlauf, die Warteschlangen sind gemeinsam. Wichtigere Threads verdrängen unwichtigere auf jedem Kern. Speicher wird erst neu vergeben, wenn ihn kein Kern mehr kennt. Programme sehen die echte Zahl der Kerne und können sich auf einzelne beschränken (`SetProcessAffinityMask`, `SetThreadAffinityMask`, `start /affinity`). Wo ein zweiter Thread desselben Kerns auf der CPU den ersten belauschen könnte (MDS, TAA, L1TF), bleibt er aus. Getestet mit vier Kernen (Tests mit „-kerne“) und auf der echten CPU mit WHPX. Offen: echte PCs, schnelle und sparsame Kerne unterscheiden, mehr als 64 Kerne, `NtGetContextThread` muss auf den anderen Kern warten.
- **CPU je Kern im Systemmonitor (gebaut am 24.12.2026):** umschaltbar zwischen „Gesamt“ und „Je Kern“, die Wahl bleibt gespeichert. Ab neun Kernen gibt es die Unteransicht „Alle Kerne“.
- **Speicher, der beschreibbar und ausführbar sein soll (für 9.2, freigegeben und gebaut):** Das Setup von Firefox ist mit UPX gepackt und verlangt ihn, Chrome beim Beschleuniger für JavaScript auch. Umsetzung ohne die Regel aufzuheben: Jede Seite ist immer nur eins von beidem, der Kernel schaltet beim Schreiben und beim Ausführen um. Nur für Speicher, den das Programm ausdrücklich so anfordert, und nie bei der Schutzregel „kein neuer Code“.
- **Kalender an der Uhr (gebaut am 24.12.2026):** Monats- und Jahresansicht, „Heute“, Mausrad und Tasten. Kalenderwochen, Wochenbeginn und Tage der Nachbarmonate sind einstellbar.
- **Online-Konten in den Einstellungen:** Google, Microsoft, CalDAV, IMAP und JMAP einmal hinterlegen, Kalender und Mail nutzen sie gemeinsam. Braucht zuerst TLS (6.7) und einen geschützten Platz für Kennwörter. Google und Microsoft gehen erst, wenn Mini NyuOS dort als App angemeldet hat. Plan und Bild für alle Apps: Abschnitt 12, „Online-Konten“.
- **Kontakte:** eigene App mit gemeinsamem Adressbuch für Mail und „Nachrichten“, siehe „Kontakte: ein Adressbuch für alle Konten“ weiter unten. Das Mailprogramm steht im nächsten Punkt.
- **Eigenes Mailprogramm (entschieden am 24.12.2026):** Kern von UwUMail, darüber eine eigene, schlichte Oberfläche. Ab Werk dabei, außer man wählt bei der Einrichtung ausdrücklich ein anderes, zum Beispiel Thunderbird oder das volle UwUMail. Das volle UwUMail braucht WebView2 und geht erst mit 9.3, der Kern nicht. Entwurf und Plan: „Mail und Kalender“ weiter unten in diesem Abschnitt.
- **Sperren und Abmelden im Startmenü (gebaut):** Unten stehen Konto, Sperren, Abmelden, Neustart und Ausschalten. Abmelden fragt bei offenen Programmen wie Ausschalten. Offen: `WM_QUERYENDSESSION` beim Abmelden und Ausschalten.
- **`ssh` und `scp` (gebaut am 24.12.2026, `os/krypto`, `os/ssh`, `os/windows/ssh`):** mit eigener Kryptografie und eigenem Protokoll: Schlüssel, Kennwort und Fragen, `known_hosts`, Pseudo-Terminal, Kopieren über SFTP. Die Konsole kann dafür einzelne Tasten, verdecktes Lesen und Steuerfolgen, nur für Programme, die sie einschalten. Offen: `~/.ssh/config`, Weiterleitungen, Agent, Post-Quanten-Austausch, `_kbhit`, veränderbare Konsolengröße, automatischer VM-Test, Verbindungsversuche schneller aufgeben. SFTP im Dateimanager kommt danach.
- **Startmenü und Kalender gehen mit Bewegung auf und zu (gebaut):** ab Werk „Nacheinander“, wählbar „Aufklappen“, „Hochgleiten“, „Kreis“ und „Aus“, je Benutzer. Offen: eine systemweite Einstellung für weniger Bewegung.
- **Regel für alles, auch für die UwUSuite: Viele Einträge kommen in eine Unteransicht.** Die Seite zeigt nur die wichtigsten oder neuesten, dahinter führt „Alle anzeigen“ mit der Anzahl zu allen. Was am wichtigsten ist, entscheidet sich je nach Inhalt. Bestehende Seiten daraufhin durchsehen: Firewall-Regeln, Dateiarten, Hintergründe, Startmenü, Speicher.
- **Tastenkürzel in Feldern und Konsole (gebaut am 24.12.2026):** Die Felder beim Anmelden, auf der Karte für Administratorrechte und in der Suche im Startmenü sind dasselbe Feld (`desktop/field.rs`) mit Strg+A, C, X, V, Z, Pfeilen mit Strg und Umschalt, Pos1, Ende, Entf und Maus. Aus Kennwörtern lässt sich nichts kopieren, das Sperrbild hat eine eigene Zwischenablage. Die Zeile der Konsole lässt sich an jeder Stelle bearbeiten. Markieren und Kopieren in der Konsole ist seit dem 27.12.2026 gebaut (`desktop/mark.rs`): Ziehen, Doppelklick auf ein Wort, Strg+C oder ⌘C. Offen: Überschreibmodus, F7. Über den Feldern ist die Maus ein Textzeiger.
- **Ordner „Wallpaper“ je Benutzer (gebaut am 24.12.2026):** Bilder darin erscheinen von selbst unter „Hintergrund“. Die Seite zeigt höchstens zwei Reihen, alle Bilder stehen in „Alle Hintergründe“ mit Suche, Hinzufügen, Hineinziehen und Umbenennen. Das Sperrbild hat dieselbe Auswahl. Offen: Sehr große Bilder (40 Megapixel) halten die Seite etwa zwei Sekunden an.
- **Bewegung zwischen Uhr und Anmelden (gebaut am 24.12.2026, Fassung C):** Uhr, Ring und Schleier bewegen sich mit Schwung, Umkehren geht mittendrin, auch auf mehreren Bildschirmen. Ein falsches Kennwort lässt das Feld wackeln.
- **Zeit der Tests:** Bis zum Ende des Selbsttests gelten 60 s, viele Tests liegen nahe daran. Mit Glas und den neuen Programmen rissen am 25.12.2026 mehrere die Grenze. Geändert wurde nicht die Grenze: Startmenü und Kalender entstehen beim Öffnen nur noch einmal statt zweimal, und Dateimanager und Speicherplatz laufen als eigener Test `dateien`.
- **Höhe der Taskleiste einstellen (gebaut am 25.12.2026):** Klein, Normal und Groß, dazu ein Regler für alles dazwischen, für Leiste und Dock. Symbole und Schrift wachsen mit. In der kleinen Leiste stehen Uhrzeit und Datum nebeneinander. Von 40 bis 68 Punkte, je Benutzer gemerkt. Tests: `leiste`, `fenster`, `oberflaeche`.
- **Pille für alles, was gerade zählt (Wunsch vom 25.12.2026):** wie die Dynamic Island, nur für den Schreibtisch. Nachrichten, laufende Musik, Downloads und Timer erscheinen kurz groß, danach klein, solange sie laufen. Man kann direkt darin handeln: Musik steuern, Download abbrechen, Programm öffnen. Höchstens zwei zugleich, ganz abschaltbar, mit „Weniger Bewegung“ ohne Bewegung. Entwurf `pille.png`, freigegeben am 26.12.2026: oben in der Mitte. Kommt nach den Mitteilungen, zuerst mit unseren eigenen Meldungen. **Gebaut am 26.12.2026:** eigene Meldungen und `Shell_NotifyIcon`, erst groß, dann klein, höchstens zwei, abschaltbar. Fragen des Systems bleiben Karten. Knöpfe hat darin bisher nur das System, für „fast voll“ und „aufgeräumt“. Test: `normal`, alle Lagen in `leiste-2`. Offen: Toasts (WinRT), Musik, Downloads, Timer, Einstellung fürs Sperrbild. Teile:
  - Benachrichtigungen: `Shell_NotifyIcon` mit Hinweistext zuerst, danach die Toasts von Windows (`ToastNotificationManager`, WinRT), die auch Browser und Electron nehmen. Verpasste liegen gesammelt unter der Uhr.
  - Musik und Video: Programme melden Titel, Bild und Tasten über die Mediensteuerung von Windows (`SystemMediaTransportControls`, WinRT), so auch Spotify und Browser. Braucht erst Ton (6.9). Medientasten der Tastatur gehen denselben Weg.
  - Was auf dem Sperrbild davon zu sehen ist, ist eine eigene Einstellung. Ab Werk nur der Name des Programms, nicht der Inhalt.
- **Editor für Sperrbildschirm und Anmelden (Wunsch vom 25.12.2026, freigegeben am 26.12.2026):** füllt den ganzen Bildschirm. In der Mitte steht das Sperrbild etwas kleiner als in echt, auf dem Rand liegen Bausteine zum Hineinziehen: Uhr, Datum, Ring, Sekunden, später Widgets (6.14). Rechts stehen die Einstellungen des ausgewählten Bausteins und Vorlagen, unten die Hintergründe. Oben schaltet man zum Anmelden um. Konto und Kennwortfeld lassen sich nicht entfernen, und der Editor nimmt nie ein Kennwort an. Ersetzt die Regler in den Einstellungen. **Gebaut am 26.12.2026:** Schreibtisch, Sperrbild und Anmelden, Raster in drei Stufen mit Einrasten, Rückgängig, acht Teilcheneffekte (höchstens drei je Bildschirm) und acht Pinsel mit einzelnen Schichten. Offen: Wellen, Wind als Pinsel, Musik, Video, „Vor dem Bild“, Größe von Profilbild und Kennwortfeld, Widgets, die Symbole im Abbild des Schreibtischs. Vor dem ersten Anmelden nach dem Start gilt das Aussehen ab Werk. Ungeprüft: 125 bis 200 %, mehrere Bildschirme, echte Hardware, Stromverbrauch.
- **Mitteilungen (Wunsch vom 25.12.2026):** eine Liste mit allem, was man verpasst hat. Sie geht mit dem Kalender auf, bei Klick auf die Uhr oder Starttaste+N, neben der Uhr steht die Zahl der neuen. Mehrere von einem Programm liegen als Stapel. Knöpfe wie „Antworten“ oder „Öffnen“ wirken direkt aus der Liste, jedes Programm lässt sich stummstellen. „Nicht stören“ sammelt weiter, zeigt aber nichts mehr von selbst. Fragen des Systems kommen immer durch. Die Liste überlebt den Neustart und gehört dem Benutzer, auf dem Sperrbild steht ab Werk kein Inhalt. Entwurf `meldungen.png`, freigegeben am 25.12.2026. Zuerst mit unseren eigenen Meldungen und `Shell_NotifyIcon`, danach mit den Toasts von Windows. **Gebaut am 26.12.2026:** Liste über dem Kalender mit Stapeln, Menü, Stummschalten, „Nicht stören“ und der Zahl neben der Uhr, dazu `Shell_NotifyIcon` und eine Seite in den Einstellungen. Offen: Knöpfe in den Meldungen, Toasts, Abstürze von Programmen aus der Konsole.
- **Kontrollzentrum (Wunsch vom 25.12.2026):** Klick auf die Zeichen neben der Uhr oder Starttaste+A. WLAN, Bluetooth, Ton, Energie, Helligkeit, Lautstärke, Flugmodus, Nicht stören, Dunkel, Nachtlicht, VPN, Aufnahme, Übertragen, Bedienungshilfen, dazu Sperren, Einstellungen und Ausschalten. Der Kreis schaltet, der Pfeil öffnet die Auswahl in derselben Fläche. Reihenfolge und Auswahl sind änderbar. Was der PC nicht hat oder NyuOS noch nicht kann, erscheint nicht, es gibt also keine Schalter ohne Wirkung. Entwurf `kontrollzentrum.png`, freigegeben am 26.12.2026. Zuerst mit dem, was es schon gibt; WLAN und Bluetooth kommen mit 6.12, Ton mit 6.9. **Gebaut am 26.12.2026:** Zeichen neben der Uhr oder Starttaste+A, mit Netzwerk, Energie, „Nicht stören“, „Weniger Bewegung“, Pille, Hilfen, Sperren, Einstellungen, Ausschalten. Test: `normal`, alle Lagen in `leiste-2`. Offen: Auswahl und Reihenfolge ändern (Entwurf fehlt), Bluetooth mit 6.12a (Entwurf `bluetooth.png`), WLAN mit 6.12b, Ton mit 6.9, Helligkeit, Akku.
  - **Netz ein und aus (Wunsch vom 29.12.2026):** Ein Klick auf den Kreis trennt das Netzwerk, noch einer verbindet es wieder. Der Rest der Kachel öffnet wie bisher die Ansicht dahinter. Nach einem Neustart ist der PC wieder verbunden.
  - **Flugmodus (Wunsch vom 29.12.2026):** Er muss wirklich tun, was der Name sagt. Er schaltet jeden Sender im PC am Gerät selbst ab, nicht nur in der Anzeige: WLAN, Bluetooth, Mobilfunk, NFC und UWB, auch die Suche nach Geräten und alles, was „Teilen“ aussendet.
    - Er gilt sofort, übersteht Neustart und Ruhezustand, und beim Hochfahren sendet nichts, bevor er gelesen ist.
    - Kein Programm und kein Update schaltet einen Sender wieder ein, das kann nur der Benutzer. Ein neu angesteckter WLAN- oder Bluetooth-Stick bleibt auch stumm.
    - WLAN und Bluetooth lassen sich danach einzeln wieder einschalten, zum Beispiel für das WLAN im Flugzeug. Der Flugmodus bleibt dabei an und merkt sich das für das nächste Mal.
    - Beim Ausschalten kommt genau das zurück, was vorher an war.
    - Netzwerkkabel sendet nicht und bleibt verbunden, dafür gibt es den Schalter am Netzwerk. Schnurlose Mäuse und Tastaturen mit eigenem USB-Empfänger kann er nicht abschalten, weil sie für den PC wie ein Kabel aussehen. Das sagt er dazu.
    - Hängen Maus oder Tastatur an Bluetooth und es gibt keine andere, fragt er vorher, damit sich niemand aussperrt.
    - In der Leiste steht ein Flugzeug statt des Netzzeichens. Hat das Gerät eine Taste dafür (Funktionstaste oder Schalter), wirkt sie genauso.
    - Gebaut wird er mit dem ersten Sender, also mit Bluetooth (6.12a) oder WLAN. Bis dahin gibt es keine Kachel, denn sie würde nichts abschalten.
- **Taskleiste als Dock (gebaut):** wahlweise als Dock und wahlweise aus Glas, je Benutzer, ab Werk beides aus. Test: `leiste`. Offen: zuletzt benutzte Programme über den Neustart hinweg.
- **Programs pinned to the taskbar (built on January 2, 2027, `desktop/pins.rs`, `shell/pins.rs`, `ole32/src/pinned.rs`):** In the bar and in the dock, by a right click on a program there or in the Start menu. Pinned ones stay without a window, keep their order and can be dragged into another one. From the factory the bar has none and the dock the four it always had.
  - **Programs get the truth:** `TaskbarManager`, `LimitedAccessFeatures` and `UserDataPaths` answer, and `User Pinned\TaskBar` holds a real shortcut of each pinned program with its AppUserModelID. Firefox looks into that folder, Chromium asks `TaskbarManager`. Before it asks, Firefox waits for its own shortcut in `shell:AppsFolder`, so that folder exists now (`shell32/src/apps.rs`). Tried with Firefox 162: pinned, closed, started again, and it no longer wants to be pinned. Whoever wants to be pinned gets one question card, a no counts for good, and only from the program in front.
  - **Open:** `IPinnedList3`, which Microsoft never described (Opera and old Chromium ask it), pinning single tiles, and the list of files and tasks above in the menu of a program.
- **Geschützte Systemdateien** wie `C:\Windows\Konten.txt` zeigt der Dateimanager von sich aus nicht mehr, in den Ansichtsoptionen lässt sich das umstellen. Lesen darf sie trotzdem nur der Kernel.
- **Glas wie bei Apple (gebaut am 25.12.2026):** Taskleiste, Dock, Startmenü, Kalender und ihre Menüs brechen, was dahinter liegt, mit Farbsaum und Lichtkante. Fenster scheinen durch, die Tönung hält Schrift lesbar, unter dem Sperrbild gibt es kein Glas. Der Fenster-Zufallstest prüft in jeder vierten Runde Glas über bewegten Fenstern. Offen: Glas auf echter Hardware, auf mehreren Bildschirmen und mit der Leiste an den anderen Rändern ansehen.
- **Tabs und Dateimanager (gebaut am 25.12.2026):** Dateien und Konsole haben Tabs in der Titelleiste, die Konsole lässt sich vergrößern und bricht Zeilen neu um. Dateien kann das Kontextmenü des Explorers, ZIP packen und entpacken (Lesen in einem Prozess ohne Rechte), Ordnerbaum, Spalten, Gruppen, Ansicht je Ordner und Eigenschaften mit Rechten. Offen: Zurückrollen in der Konsole, Menüerweiterungen über COM, Spaltenbreite ziehen, Menü und Eigenschaften mit echtem Windows vergleichen, Suche nach Datum und Inhalt, Formatieren, Netzlaufwerke. In Ordnern mit vielen Dateien dauert das Anlegen einer Datei etwa 4 ms, das geht schneller.
- **Animation beim Entsperren (Wunsch vom 26.12.2026, freigegeben und gebaut am 26.12.2026, Entwurf `entsperren.html`):** Vorher schnitt `unlock` hart vom Sperrbild zum Schreibtisch um. „Willkommen“ kommt nur noch, wenn sich ein anderer Benutzer anmeldet, das Feld bleibt beim Prüfen stehen, und das Sperrbild behält beim Wechsel sein Aussehen.
  - **Zur Wahl:** Durch den Ring (ab Werk), Zum Startknopf, Hochgleiten, Überblenden, Nacheinander und Keine, dazu das Tempo Gemütlich, Normal oder Flott (`BAR_UNLOCK`, `BAR_PACE`). Beim Sperren läuft dieselbe Bewegung zurück. Ohne Ring auf dem Sperrbild oder ohne Startknopf auf diesem Bildschirm wird übergeblendet. Einstellen unter „Aussehen“, „Startmenü und Bewegung“ mit bewegter Vorschau. „Weniger Bewegung“ schaltet auch das ab.
  - **Ring:** Das Glas steht, die Farbe läuft wie beim Logo im Startknopf um den ganzen Ring, ohne Sprung im Tempo vom Prüfen in den Übergang. „Durch den Ring“ öffnet sich als ganz bunter Ring, „Zum Startknopf“ kommt genau in der Lage des Logos an. Bei falschem Kennwort läuft die Farbe an ihren Platz zurück.
  - **Technik:** Verlauf in `grafik::passage`, Zeichnen in `desktop/passage.rs`. Fenster und Leiste liegen als zwei Bilder mit Deckkraft bereit (`grafik::layer`), jedes Bild entsteht daraus ganz neu. Klicks und Tasten gehören ab dem ersten Bild dem, der danach da ist. Reicht der Speicher nicht, ist alles sofort da. Beim Aufwecken und wenn der Bildschirm aus war, ist das Sperrbild ohne Bewegung da, sonst wären kurz Fenster zu sehen.
  - **Geprüft:** jede Art hin und zurück, Umkehren mittendrin, Änderungen unterwegs, drei Bildschirme, nichts bleibt stehen („Test Entsperren“).
- **Vorschau bei Einstellungen:** „Animation beim Öffnen“ nennt nur Namen, man sieht nicht, was man einstellt. Jede solche Auswahl bekommt eine kleine, bei Bewegungen bewegte Vorschau. Dafür alle Seiten durchsehen.
- **Seite „Speicher“ als Baum (gebaut am 25.12.2026):** mit Suche, Tastatur wie im TreeView, Zählen im Hintergrund mit Abbrechen, „Kein Zugriff“ und Verknüpfungen, höchstens 500.000 gemerkte Einträge. Balken im ganzen System haben eine gemeinsame Form mit zwei runden Enden (`grafik::spans`, `Path::pill`, `NyuFillPill`), neue nehmen `gui::bar`. Offen: Baum mit mehreren Laufwerken, fast vollem Laufwerk und echten Verknüpfungen in der VM prüfen.
- **Seite „Aussehen“ (gebaut am 25.12.2026):** Darstellung, Taskleiste und Sperrbild sind eine Seite mit fünf Unterseiten. Auswahlen für Aussehen und Bewegung zeigen eine Vorschau, die nur unter dem Zeiger oder mit Tastaturfokus läuft. Neu sind das Material „Fest“ und „Weniger Bewegung“. Offen: Hell/Gedämpft/Dunkel mit „Nach Uhrzeit wechseln“ und eine Oberfläche für die Auflösung.
- **Systemmonitor, „Benutzer“ und „Dienste“ (gebaut am 25.12.2026):** Benutzer zeigt je Konto CPU, Arbeitsspeicher, Datenträger und Netzwerk mit den Programmen dazu, Administratoren können andere abmelden. Dienste lassen sich ansehen, suchen, starten, anhalten, neu starten und einstellen. Ändern geht nur mit Administratorrechten, das entscheidet die Dienstverwaltung. Offen: Zeitpunkt der Sperre im Kernel merken, Knopf „Als Administrator öffnen“ (braucht ein Okay). Im Test `laufzeiten` endete der Systemmonitor einmal nach dem Schließen nicht (1 von 10 Läufen), Ursache unbekannt.
- **„Speicherplatz“ (gebaut am 25.12.2026):** ein eigenes Programm, erreichbar über „Alle Ordner“ und die Zeilen unter Einstellungen > Speicher. Links stehen die Ordner nach Größe, rechts Kacheln, Dateiarten oder größte Dateien. Ein Klick markiert auf beiden Seiten, ein Doppelklick geht hinein, Rücktaste, Alt+Links oder der Pfeil gehen zurück. Gezählt wird im Hintergrund mit den Rechten des Benutzers, mit 100.000 Dateien geprüft. Löschen fragt nach und ist endgültig, System, Programme und feste Ordner sind gesperrt. Offen: eingefärbte Ansicht, mehrere Laufwerke und ein fast volles Laufwerk ansehen.
- **Bilder im Fenster „Öffnen“ sehen (Wunsch vom 25.12.2026):** Wer ein Bild auswählt, etwa für Profil oder Hintergrund, sieht heute nur Dateinamen. Das Fenster bekommt Kacheln mit Vorschaubildern und eine große Vorschau, für alle Programme. Gelesen werden fremde Bilder wie überall in einem Prozess ohne Rechte. Zuerst ein Bild.
- **Balken überall gleich rund:** Beim Speicher ist der gefüllte Teil abgerundet, das Ende des Rests nicht. Alle Balken im System durchsehen.
- **Datum und Uhrzeit (gebaut am 25.12.2026):** Zeitzone, Uhr und Darstellung haben eigene Seiten, der Kalender steht vorn. Offen: Feiertage, Termine unter der Uhr, Kalender aus Konten.
- **Standardprogramme (gebaut am 25.12.2026):** eine Zeile je Aufgabe, dahinter die Wahl. Ein anderes Programm wählt man seit dem 30.12.2026 aus einer Liste mit Symbolen und Suche (`einstellungen/src/pick.rs`), genauso einen Agenten und ein erlaubtes Programm. Beim Laden und Installieren läuft ein Balken durch, das Installieren schätzt er nach dem, was auf der Platte dazukommt. Installierte Browser werden erkannt und lassen sich als Standard setzen. Ein fehlender soll beim Wählen von der offiziellen Seite des Herstellers geladen und installiert werden, geprüft über TLS und die Unterschrift. **Gebaut:** Firefox, Chrome, Brave, Opera und Vivaldi. Firefox ist in der VM vom Klick bis „Installiert“ geprüft, die anderen noch nicht. Edge geht seit dem 31.12.2026 auch.
- **Deine Wahl gilt überall (Mini, 31.12.2026):** NyuOS drängt niemanden zu einem Browser, einer Suchmaschine, einem Cloud-Dienst oder einem Konto, auch nicht zu den eigenen Programmen. Ist ein Browser gewählt, geht jeder Link darin auf.
  - **Geht schon:** Die Wahl steht in den Einstellungen, und das Startmenü öffnet das Web im gewählten Browser. Über die Schnittstelle von Windows kann sich kein Programm selbst zum Standard machen (`shell32/src/defaults.rs`). Die Suchmaschine lässt sich wählen, die Websuche abschalten. Ein Online-Konto braucht NyuOS nicht.
  - **`microsoft-edge:` (gebaut am 31.12.2026):** Manche Programme öffnen Links mit dieser Adresse, damit immer Edge aufgeht. NyuOS nimmt die echte Adresse heraus und öffnet sie im gewählten Browser, auch wenn Edge installiert ist (`assoc::page`, `shell32::open`). Nur `http` und `https` gehen so weiter, alles andere bleibt, wie es ist. Startet ein Programm `msedge.exe` direkt, geht weiterhin Edge auf.
  - **Wahl geschützt (gebaut am 31.12.2026):** Den Eintrag `UserChoice` für Links ändern nur noch die Einstellungen (`shield/guard.rs`). Andere Programme kommen weder über die Registry noch über die Datei oder die Ordner darüber daran, auch nicht mit Administratorrechten.
  - **Dateiarten (gebaut am 31.12.2026):** Die Wahl steht wie bei Windows unter `FileExts\.pdf\UserChoice` und geht allem vor, was ein Programm unter `Classes` einträgt. Ändern dürfen sie nur die Einstellungen. „Öffnen mit“ mit dem Häkchen „Immer“ zeigen deshalb sie (`/oeffnenmit`, `shell32/src/with.rs`), das fragende Programm erfährt nur, was gewählt wurde, und startet es selbst. **Offen:** Was hinter einem gewählten Programm steht (`Applications\NAME\shell\open\command` des Benutzers), kann ein anderes noch umschreiben. Das gilt auch für den Browser.
  - **Geprüft am 31.12.2026:** Kein Programm von NyuOS startet einen bestimmten Browser an der Wahl vorbei. In der VM gewählt und mit einem Link über `microsoft-edge:` geprüft. Widgets, News und Mail gibt es noch nicht, für sie gilt dasselbe.
- **Bedienungshilfen (Seite gebaut am 25.12.2026):** Größe und weniger Bewegung gehen. Seit dem 30.12.2026 zeigen zwei Tropfen in der eigenen Farbe oder in Rosa und Blau, wo gerade geschrieben wird (`desktop/caret.rs`, `NyuCaret`), ab Werk an. Browser mit Chromium melden die Stelle noch nicht, dafür fehlt `LresultFromObject`. Offen: mehr Kontrast, Lupe, größerer Zeiger, Tasten nacheinander, versehentliches Tippen, Zeiger per Ziffernblock, Vorlesen, Aufblinken bei Tönen, Zugang auf dem Anmeldebild.
- **Konsole, Schrift und Farben (gebaut am 25.12.2026):** vier Farbschemata, eigene Farben, Größe (auch mit Strg und Mausrad) und Eingabemarke, sofort wirksam. Offen: weitere Schriften mit gleich breiten Zeichen.
- **Verlauf im Systemmonitor für alles (Bild freigegeben am 24.12.2026):** Bisher zeigt er nur die CPU insgesamt. Dazu kommen jeder Kern einzeln, Arbeitsspeicher, Grafikkarte, Datenträger und Netzwerk. **Gebaut am 25.12.2026:** CPU (auch je Kern), Arbeitsspeicher, Grafikkarte, Datenträger und Netzwerk der letzten 15 Minuten auf einer Zeitachse. Die Grafikkarte erscheint nur mit eigenem Treiber.
- **Benutzer und Dienste im Systemmonitor (Bild freigegeben am 24.12.2026):** Welcher Benutzer braucht gerade wie viel CPU, Arbeitsspeicher, Datenträger und Netzwerk? Aufgeklappt stehen darunter seine Programme.
- **Startmenü mit Kategorien (gebaut am 25.12.2026):** Oben Angeheftetes und zuletzt Benutztes, der Rest nach Kategorien eine Ebene tiefer oder von A bis Z. Die Suche findet auch eigene Dateien. Anheften, Einsortieren und „Neu“ merkt es sich je Benutzer in der Registry. Offen: Programme aus „Dateien“ und der Konsole zählen nicht als zuletzt benutzt und Uninstall-Einträge wertet es nicht aus.
  - **Hilfsprogramme (Wunsch vom 26.12.2026, gebaut):** Absturzmelder, Updater, Dienste und Ähnliches stehen nicht mehr in den Listen. Hat ein Programm Verknüpfungen im Startmenü angelegt, zählt aus seinem Ordner nur, worauf sie zeigen. Dienste fallen immer weg. Ohne Verknüpfung entscheidet der Dateiname, aber nur neben einem anderen Programm. Was allein oder lose in `C:\Programme` liegt, bleibt sichtbar. Ausgeblendetes findet die Suche noch, wenn sonst nichts passt, und „Dateien“ zeigt es wie immer (`kernel/src/shell/files.rs`).
- **Websuche im Startmenü (Wunsch vom 25.12.2026):** Die ersten Ergebnisse aus dem Web erscheinen beim Tippen von selbst unter den Treffern vom PC, wie in der Windows-Suche. Ein Klick öffnet sie im Standardbrowser. Findet sich auf dem PC nichts, ist das erste Ergebnis gleich ausgewählt.
  - Die Suchmaschine wählt man in den Einstellungen, denn die aus dem Browser lässt sich von außen nicht zuverlässig lesen. Die Websuche lässt sich abschalten, denn das Getippte geht an die Suchmaschine. Aussehen freigegeben am 26.12.2026.
  - **Gebaut am 26.12.2026, noch ohne Ergebnisse aus dem Netz:** Beim Tippen wird das Startmenü breiter und zeigt rechts eine Vorschau für Bilder, Texte, Ordner, Programme und Einstellungen. Fremde Dateien liest ein abgeschotteter Prozess ohne Rechte, höchstens 64 MiB und 5 Sekunden. „Im Web suchen“ öffnet den Standardbrowser mit der gewählten Suchmaschine und ist nie vorausgewählt, sonst ginge Getipptes schon mit Enter hinaus. Offen: eine erlaubte Quelle für die Ergebnisse, „Adresse kopieren“, Aufnahmedatum aus EXIF.
  - **Vorschau (Wunsch vom 25.12.2026):** Beim Suchen wird das Startmenü breiter und zeigt rechts groß, was ausgewählt ist: Bild, Titel und Text der Seite, bei eigenen Dateien ihr Inhalt. Freigegeben am 26.12.2026, zuerst für Dateien, Programme und Einstellungen.
  - **Anzeigen:** NyuOS verkauft selbst keine. Liefert die Suchmaschine welche mit, tragen sie das Schild „Anzeige“, stehen nie oben und sind nie vorausgewählt. Verlangt eine Quelle etwas anderes, nehmen wir sie nicht.
  - **NyuPack in der Suche (Wunsch vom 25.12.2026):** Passende Programme, die noch fehlen, stehen zwischen den Treffern vom PC und dem Web, mit „Installieren“ dahinter. Gesucht wird in der Liste auf dem PC. Kommt mit NyuPack (6.8), Aussehen freigegeben am 26.12.2026.
  - Zu klären: woher die Ergebnisse aus dem Web kommen. Viele Suchmaschinen geben sie Programmen nur über einen Zugang mit Schlüssel. Ohne erlaubte Quelle bleibt es bei einer Zeile, die den Browser öffnet.
- **Verschlüsselte Verbindungen (gebaut am 25.12.2026):** Ab Werk gelten TLS 1.3 und 1.2 mit denselben Verfahren wie bei Windows. TLS 1.0 und 1.1 lassen sich über dieselben Registry-Schlüssel wie dort einschalten, SSL 3 und RC4 gibt es nicht. `winhttp` ist gegen ein echtes Windows gemessen. Bewusst anders: Leitet ein Server auf einen anderen Rechner um, gehen Anmeldung und Cookies nicht mit. Eine Verbindung, bei der Zertifikatsfehler ignoriert wurden, wird nicht für strenge Anfragen weiterbenutzt. Umlaute in Adressen werden immer maskiert. Offen: HTTP/2, WebSockets, NTLM.
- **Zurückgezogene Zertifikate (gebaut am 26.12.2026):** Gefragt wird nach der Sperrliste des Ausstellers (CRL), nach einer Auskunft (OCSP) nur, wenn das Zertifikat keine Liste nennt, denn daraus erfährt er, wohin jemand geht. Holen und Lesen macht `widerruf.exe` in einem Container, der nur ins Internet darf, und nur für Zertifikate, die bei einem bekannten Stammzertifikat enden. Der Kernel (`revocation.rs`) startet es und merkt sich die Ergebnisse bis zum Neustart, höchstens zwölf Stunden. `winhttp` (Option 79), `secur32`, `crypt32` und `WinVerifyTrust` prüfen wie unter Windows, wenn das Programm es will, und melden „unbekannt“, wenn nichts herauszufinden ist. `wininet` und `curl` prüfen immer, lassen Unbekanntes aber durch. Offen: mitgeschickte Auskünfte (Stapling) und Ergänzungslisten (Delta-CRL).
- **Verschlüsselung für fremde Programme (gebaut am 25.12.2026):** `bcrypt` kann MD5, SHA-1 und SHA-2 auch mit HMAC, AES mit CBC, ECB, CFB und GCM, ChaCha20 mit Poly1305, RSA, ECDSA und ECDH mit P-256, P-384 und Curve25519, PBKDF2 und Zufall. Rund 300 Zeilen Vergleich sind mit echtem Windows gleich, in 64 und 32 Bit. Nicht da und schon beim Öffnen abgelehnt: MD2, MD4, SHA-3, DES, 3DES, RC2, RC4, DSA, klassisches Diffie-Hellman, P-521, HKDF, AES mit CCM, XTS, CMAC und GMAC, die Verfahren gegen Quantenrechner. **Bewusst anders:** Stimmt die Prüfsumme bei GCM oder ChaCha20 nicht, bekommt das Programm nur den Fehler, Windows gibt den falschen Text trotzdem heraus. `crypt32` und `wintrust` lesen und prüfen nur: keine privaten Schlüssel, keine Kataloge, `WinVerifyTrust` fragt nie nach, und Unterschriften oder Zeitstempel mit SHA-1 gelten nicht.
- **Aufbewahrte Schlüssel (`ncrypt`, gebaut am 25.12.2026):** RSA, ECDSA und ECDH mit P-256, P-384 und Curve25519, AES. Gut 500 Zeilen Vergleich sind mit echtem Windows gleich, in 64 und 32 Bit, bis auf die Verfahren, die es auch in `bcrypt` nicht gibt. Gespeichert wird jeder Schlüssel in einer eigenen Datei, verschlossen mit dem Schlüssel des Kontos, der Name steht mit im verschlossenen Teil. **Nicht da und ehrlich abgelehnt:** Sicherheitschip (TPM) und Karten, eine Rückfrage vor dem Benutzen, mit Kennwort verschlossenes PKCS#8, alte Handles aus dem CryptoAPI, `NCryptProtectSecret`. **Bewusst anders:** Unter Windows rechnet ein eigener Dienst, bei uns das Programm selbst. „Nicht ausgeben“ hält deshalb nur die Schnittstelle ein, ein Programm desselben Kontos könnte den Schlüssel aus seinem Speicher lesen.
- **`C:\ProgramData` (gebaut am 25.12.2026):** Der Ordner stand nur in den Umgebungsvariablen, angelegt war er nie. Jetzt gibt es ihn, versteckt und mit den Rechten von Windows: Jeder legt etwas an, ändern darf es nur, wer es angelegt hat. Offen: Das Kennzeichen „geschützt vor Vererbung“ (`P` in SDDL) merkt sich NyuOS nicht.
- **Abrufen für fremde Programme (`wininet`, `urlmon`, Adressen in `shlwapi`):** `wininet` holt über unser WinHTTP, mit denselben Zertifikatsregeln, Umleitungen, Cookies, Meldungen an das Programm und Fehlernummern wie Windows. `urlmon` lädt in Dateien und Datenströme, erkennt Dateitypen und zerlegt Adressen (`IUri`). **Nicht da und ehrlich abgelehnt:** FTP, Gopher, der Zwischenspeicher, Anmeldung am Vermittler, Fehlerfenster, Moniker, Zonen und eigene Protokolle des Internet Explorers. **Bewusst anders:** Cookies gelten nur, solange das Programm läuft. Cookies und Anmeldung gehen bei einer Umleitung nicht an einen anderen Rechner. Eine Antwort ohne HTTP ist ein Fehler, Windows hält sie für HTTP/0.9. Lässt sich die Zieldatei nicht anlegen, meldet `URLDownloadToFile` das, Windows meldet Erfolg. Bricht das Programm das Laden ab, bekommt es dafür einen Fehler statt Erfolg. Was hinter der Raute steht, erfährt der Server nicht. Umlaute in der Abfrage gehen als UTF-8 hinaus. Name und Kennwort schickt nur die Anfrage mit, der sie gehören, Windows hängt sie danach an jede weitere zum selben Rechner. Zu kleine Puffer nennen immer die nötige Länge. Dateitypen und Endungen stehen in einer festen Liste. Die Meldungen 80, 320 und 321 fehlen.
- **`schannel` über SSPI (`secur32`, `os/windows/secure`):** Programme bauen damit selbst verschlüsselte Verbindungen auf, mit TLS 1.3 und 1.2 samt CBC und RSA-Schlüsseltausch, auf Wunsch auch 1.0 und 1.1. Schritte, Fehler und Angaben sind an echtem Windows gemessen, auch gegen alte Server. **Bewusst anders:** 1.0 und 1.1 bleiben ab Werk immer aus, Windows 11 bietet sie einem Programm ohne eigene Vorgabe noch an. Bei 1.0 teilen wir jedes Paket, gegen den Angriff BEAST. Eine eigene Liste von Verfahren beachten wir nicht, dafür gibt es ChaCha20 und DHE zusätzlich. **Nicht da und abgelehnt:** Ausweise auf unserer Seite, die Server-Seite, NTLM, Kerberos und einige seltene Abfragen.
- **Texte sortieren wie Windows (`CompareString`):** erst Buchstaben, dann Akzente, dann groß und klein, zuletzt Striche und Apostrophe. Genau gemessen für Deutsch und lateinische Schrift. Offen: Ziffern als Zahlen sortieren.
- **Tabs in der Titelleiste (Bild freigegeben am 24.12.2026):** In „Dateien“ stehen die Tabs unter einer eigenen Titelzeile. Sie gehören wie im Explorer von Windows 11 ganz nach oben, rechts daneben die Fensterknöpfe. **Gebaut am 25.12.2026:** Beides, auch in der Konsole.
- **Konsole mit Tabs** wie das Terminal von Windows.
- **Tabs verschieben (Mini, 31.12.2026):** überall, wo es Tabs gibt, also „Dateien“, Konsole, „Editor“ und alles, was noch kommt. Beim Ziehen rücken die anderen zur Seite. Zieht man einen Tab aus dem Fenster heraus, geht ein neues Fenster mit genau diesem Tab auf, samt allem, was darin offen und noch nicht gespeichert ist. **Gebaut am 31.12.2026** in „Dateien“, Konsole und Editor (`grafik/src/shift.rs`). Offen: einen Tab in ein anderes Fenster ziehen
- **Eine Seite statt drei:** „Darstellung“, „Taskleiste“ und „Sperrbild“ in den Einstellungen zusammenfassen. Damit die Seite nicht überläuft, stehen dort die wichtigsten Dinge, der Rest in Unteransichten.
- **Energie sparen (Bild freigegeben am 24.12.2026):** Nach einstellbarer Zeit ohne Eingabe geht der Bildschirm aus, sperrt sich das System oder wechselt es in den Ruhezustand, jedes für sich einstellbar und abschaltbar. Ein laufendes Video soll den Bildschirm anlassen (`SetThreadExecutionState`). Bildschirm aus und Sperren gehen zuerst, der Ruhezustand braucht mehr Kernel-Arbeit (ACPI S3 und S0ix, bei Ruhezustand auf dem Datenträger S4). **Gebaut am 25.12.2026:** Bildschirm aus und Sperren nach Zeit, Ausnahme für Videos, Verhalten der Ein/Aus-Taste. Offen: Ruhezustand (ACPI S3), Ein/Aus-Taste über Firmware-Code, `PowerCreateRequest`.
- **Ruhezustand (Wunsch vom 29.12.2026: so gut wie bei macOS):** Deckel zu, Tasche, Deckel auf, weiterarbeiten. Niemand muss dafür etwas einstellen.
  - **Einschlafen:** beim Zuklappen, über das Startmenü, die Ein/Aus-Taste oder nach der eingestellten Zeit. Mit Netzteil und äußerem Bildschirm bleibt der PC beim Zuklappen an.
  - **Aufwachen:** Ziel ist unter einer Sekunde vom Aufklappen bis zum Bild. Zuerst erscheint die Anmeldung, nie für einen Moment der Inhalt der Fenster. WLAN verbindet sich nebenher, Bluetooth-Geräte kommen von selbst zurück.
  - **Nichts geht verloren:** Vor dem Einschlafen wird alles Offene geschrieben. Nach einigen Stunden oder bei wenig Akku wandert der Arbeitsspeicher verschlüsselt auf den Datenträger, dann braucht der PC keinen Strom mehr. Auch ein leerer Akku kostet so keine Arbeit.
  - **Kein heißer Rucksack:** Bei geschlossenem Deckel ohne Netzteil weckt nur, was der Benutzer erlaubt hat: Ein/Aus-Taste, Deckel, Wecker. Maus, Netzwerk und Updates wecken dann nie. Wird der PC im Schlaf warm oder verliert er zu schnell Akku, geht er sofort in den Ruhezustand auf dem Datenträger.
  - **Man sieht, was los war:** Die Einstellungen zeigen, was den PC geweckt hat, wie lange er schlief und wie viel Akku das gekostet hat. Hält ein Programm ihn wach, steht dort sein Name.
  - **Im Schlaf (I3):** Am Netzteil holt er Mitteilungen, sichert und lädt Updates, mit dunklem Bildschirm und ohne Lüfter. Mit Akku nur auf Wunsch. Der Flugmodus gilt auch dann.
  - **Programme:** Sie bekommen dieselben Nachrichten wie unter Windows (`WM_POWERBROADCAST`), sonst reißen Verbindungen ab, ohne dass sie es merken. `SetSuspendState` und Wecker (`CreateWaitableTimer`) gehen auch.
  - **Drei Arten:** S3 hält nur den Arbeitsspeicher wach, S4 schreibt ihn auf den Datenträger. Neuere Laptops haben oft kein S3 mehr, dort bleibt nur S0ix, bei dem jedes Gerät für sich sparsam werden muss. Das ist der schwerste Teil. Wie gut Macs schlafen, liegt auch daran, dass Apple Gerät und System zusammen baut. Auf ausgesuchten Laptops ist das erreichbar, auf jedem PC nicht versprochen.
  - **Testen:** S3 und S4 in QEMU, hundertmal hintereinander, mit laufendem Ton, offenen Verbindungen und mitten im Schreiben. Danach auf echten Laptops eine Nacht mit Messung des Akkus.
  - Quellen: [Power Nap](https://support.apple.com/guide/mac-help/what-is-power-nap-mh40773/12.0/mac), [Modern Standby und S3](https://learn.microsoft.com/windows-hardware/design/device-experiences/modern-standby-vs-s3), [was Windows weckt](https://learn.microsoft.com/windows-hardware/design/device-experiences/modern-standby-wake-sources)
- **Uhr sofort richtig (gebaut):** „Jetzt abgleichen“ musste man sehr oft drücken. Gemessen läuft die Uhr in der VM mit 8 Kernen richtig (0,6 ms Abweichung in zwei Minuten). Fehler unter einer halben Sekunde zog sie aber nur mit 0,5 ms je Sekunde nach, auch auf Knopfdruck. Jetzt springt sie von Hand und beim ersten Abgleich nach dem Start sofort, von selbst zieht sie weiter sanft nach. Jeder Server wird dreimal gefragt, es gilt die schnellste Antwort. Offen: ob die Uhr nach dem Aufwachen des Rechners, auf dem die VM läuft, stimmt.
- **Nichts scheitert still (gebaut):** Endet ein angeklicktes Programm innerhalb von 10 Sekunden ohne Fenster und ohne ein anderes zu starten, meldet das eine Karte unten rechts, mit Ergebnisnummer. Fund: Ein Klick auf Firefox tat scheinbar nichts. Offen: dasselbe für Programme, die über eine Dateiart geöffnet werden.
- **Starttaste:** In allen Texten heißt die Taste so, nicht „Windows-Taste“ (geändert).

### Barrierefreiheit (Wunsch vom 24.12.2026)

Wer schlecht oder nicht sieht, schlecht hört oder Maus und Tastatur anders bedient, soll NyuOS vom ersten Start an allein benutzen können. Das ist kein eigener Schritt am Ende: Jede neue Oberfläche muss es von Anfang an erfüllen, bestehende werden nachgezogen.

**Gilt sofort für alles Neue:**

- Alles geht ohne Maus, der Fokus ist immer zu sehen, die Reihenfolge ist logisch.
- Text hat mindestens 4,5:1 Kontrast, Ränder und Zeichen 3:1. Farbe sagt nie allein etwas aus.
- Jedes Bedienelement hat einen Namen, eine Art und einen Zustand, die ein Programm abfragen kann. Darauf baut der Screenreader auf.
- Nichts läuft ab, ohne dass man es verlängern oder abschalten kann.

**Einstellungen unter „Bedienungshilfen“ (erst Bild):**

| Bereich | Was |
|---|---|
| Sehen | Screenreader, Lupe, größere Schrift, starker Kontrast, Farbfilter bei Farbenschwäche, Größe und Farbe von Zeiger und Textzeiger, weniger Bewegung, weniger Durchsicht |
| Hören | Blinken statt Ton, Mono-Ton, Untertitel im System |
| Bedienen | Einrastfunktion, Anschlagverzögerung, Zeiger mit dem Ziffernblock, Klick durch Verweilen, Bildschirmtastatur, später Sprachsteuerung und Schalter |

**Reihenfolge:**

1. Weniger Bewegung, weniger Durchsicht, starker Kontrast, Zeigergröße. Zusammen mit „Dunkel“ und „Gedämpft“, weil beides an denselben Farben hängt.
2. Lupe, Einrastfunktion, Anschlagverzögerung, Zeiger mit dem Ziffernblock, Bildschirmtastatur.
3. Schnittstellen für fremde Programme: MSAA (`oleacc`) und UI Automation (`UIAutomationCore`), beides über COM. Damit können Screenreader wie NVDA mit NyuOS und mit Windows-Programmen arbeiten.
4. Screenreader und Sprachausgabe, sobald es Ton gibt (6.9). NVDA kommt auf die Testliste, NyuOS braucht dazu einen, der ohne Installation spricht.

Die Hilfen sind schon beim Einrichten, beim Anmelden und auf der Karte für Administratorrechte erreichbar, sonst nützen sie denen nichts, die sie brauchen. Geprüft wird nach WCAG 2.2 AA, und bevor etwas als barrierefrei gilt, probieren es Menschen aus, die diese Hilfen wirklich benutzen.

### Tastatur: Layouts und Tastenkürzel (Wunsch vom 26.12.2026, Entwürfe `tastatur.png` und `tastenkuerzel.png`, freigegeben am 26.12.2026)

**Layouts (T1)**

- **Gebaut am 27.12.2026:** Deutsch, Englisch (USA) und Englisch (Großbritannien) in `os/nt/src/keyboard.rs`, Taste für Taste mit den Layouts von Windows verglichen. Kernel und `user32` rechnen mit derselben Tabelle. Jede Tastatur hat ihr eigenes Layout (`kernel/src/layouts.rs`), es gilt schon beim Anmelden. Dazu die Seiten „Tastatur“ und „Layout“ in den Einstellungen, Starttaste+Leertaste und das Kürzel neben der Uhr. Danach kamen 33 weitere dazu, zusammen 36 für 27 Sprachen, und ein Suchfeld auf der Seite „Layout“.
- **Offen:** Schriften wie Kyrillisch und Griechisch (dort lässt sich die Nummer einer Taste nicht aus dem Buchstaben ableiten, und Kürzel brauchen eine eigene Regel), Brasilien (hat eine Taste mehr) und eigene Layouts für Apple-Tastaturen.
- Dazu gehören Tottasten (`´` und `e` wird `é`). **Gebaut am 27.12.2026**, im ganzen System und für Programme (`WM_DEADCHAR`, `ToUnicodeEx`), mit echtem Windows verglichen. Sie verbinden mehr Buchstaben als dort, etwa `´` und `c` zu `ć`.
- **Quelle:** Unicode CLDR 43.1, die letzte Fassung mit den Windows-Layouts als XML, Lizenz in `os/nt/LICENSE-Unicode.txt`. `os/nt/layouts.py` macht daraus `os/nt/src/keyboard/tables.rs`. Die Nummern der Tasten (`VK_…`) und die Tottasten stehen dort nicht, das Skript misst sie an echtem Windows und bricht ab, wenn die Zeichen nicht übereinstimmen. Keine Layout-DLLs von Windows kopieren. Absichtlich anders als Windows: Auf den Ziffern der deutschen Tastatur wirkt die Feststelltaste nicht, und Tschechisch schreibt mit Feststell- und Umschalttaste die Ziffer statt gar nichts.
- **Gleiche Layouts:** Finnisch und Schwedisch sind Taste für Taste gleich, ebenso Kroatisch und Slowenisch. Die Schweiz hat für Deutsch und Französisch dieselbe Tastatur, nur mit vertauschten Umlauten und Akzenten. Großbritannien und Irland sind gleich beschriftet, nur die Akzente liegen anders. Die Erkennung nimmt das erste und nennt das andere dazu.
- **Je Tastatur:** Das Layout hängt am Gerät (USB-Kennung von Hersteller und Modell), nicht am System. So passt ein deutsches Notebook mit einer US-Tastatur daran. Dafür muss jeder Tastendruck wissen, von welchem Gerät er kommt, heute landen alle in einer Schlange (`kernel/src/keyboard.rs`).
- **Beim Anmelden** gilt das Layout schon. Sind mehrere eingerichtet, steht das aktuelle neben dem Kennwortfeld und lässt sich wechseln. Starttaste+Umschalt+Leertaste wechselt überall.
- Programme erfahren es über `GetKeyboardLayout`, `GetKeyboardLayoutList`, `ActivateKeyboardLayout`, `ToUnicodeEx`, `MapVirtualKeyEx` und `WM_INPUTLANGCHANGE`.

**Erkennen,** in dieser Reihenfolge:

1. **Bekanntes Gerät:** Wurde diese Tastatur schon einmal eingerichtet, gilt das wieder.
2. **Die Tastatur sagt es selbst:** USB-Tastaturen haben dafür ein Feld (`bCountryCode`, 9 ist Deutsch). Viele lassen es auf 0, und PS/2-Tastaturen, also auch die meisten in Notebooks, haben es nicht. Ganz von selbst geht es deshalb nur manchmal. Ein Wert zählt als Vorschlag mit „Stimmt nicht“, nicht als Tatsache.
3. **Tasten drücken:** NyuOS zeigt ein Zeichen, man drückt die Taste, auf der es steht. Die Lage verrät das Layout. Schon „Z“ trennt QWERTZ, QWERTY und AZERTY, danach fragt es nur noch, was die übrigen unterscheidet („ß“, „Å“, „Ñ“, „£“). Dazu gibt es immer „Diese Taste gibt es nicht“ und „Selbst auswählen“. Der Fragebaum entsteht beim Bauen aus den Layouts selbst.

**Gebaut am 27.12.2026:** alle drei Wege, das Fenster (`windows/einstellungen/src/detect.rs`), die Fragen (`guess.rs`) und die Mitteilung. Sie kommt erst mit der ersten Taste, denn viele Mäuse und Funkempfänger geben sich auch als Tastatur aus. In der Ersteinrichtung öffnet „Erkennen“ dasselbe Fenster.

Das Fenster kommt bei der Ersteinrichtung, noch vor dem ersten Kennwort, und als Mitteilung, wenn eine unbekannte Tastatur angesteckt wird. Dann drängt es sich nicht vor: Bis dahin gilt das bisherige Layout.

**Tastenkürzel (T2)**

- Heute stehen sie als Zahlen im Code (`Desktop::key`, `tab_key`). Sie ziehen in eine Tabelle: Aktion, Name, Gruppe, Kombination ab Werk. Daraus entstehen die Seite, die Kürzel in Menüs und die Texte, die eines nennen. Ein Kürzel ohne Eintrag darf es danach nicht mehr geben, ein Test prüft das.
- **Die Seite** zeichnet die eigene Tastatur: Form (ISO mit der Taste neben links Umschalt, ANSI ohne) und Beschriftung kommen vom Layout. Hält man Starttaste, Strg, Umschalt oder Alt, wechselt das Bild auf diese Ebene. Darunter steht dasselbe als Liste, damit alles auch mit Screenreader und ohne Farben geht.
- **Umlegen:** neue Kombination drücken. Ist sie vergeben, sagt die Seite an wen und bietet Tauschen an. Einzeln und zusammen zurücksetzen, ausschalten, freie Tasten mit einer Aktion oder einem Programm belegen.
- **Was sich ändern lässt:** alles vom System und von den eigenen Programmen. Strg+C, Strg+V und Ähnliches sowie Kürzel fremder Programme bleiben fest, die wertet das Programm selbst aus. Programme können eigene globale Kürzel anmelden (`RegisterHotKey`, `kernel/src/desktop/hotkeys.rs`). Anders als bei Windows gehen Tasten zum Schreiben nur zusammen mit Strg, Alt oder der Starttaste, sonst läse damit ein Programm mit. Was das System braucht, bekommt keines, und auf dem Sperrbild erfahren sie nichts. Offen: Sie sollen auf der Seite mit Namen dabeistehen.
- **Schutz:** Nur die Einstellungen im Vordergrund dürfen Kürzel ändern, kein anderes Programm. Sonst könnte ein Schädling Starttaste+L auf ein falsches Sperrbild umlegen. Bevor ein Kürzel ein Programm startet, gelten dessen übliche Rechte, nie die eines Administrators. Startmenü und Sperren bleiben immer auch ohne Kürzel erreichbar.
- Kürzel hängen am Buchstaben, nicht an der Stelle, wie bei Windows. Gespeichert wird je Benutzer.
- **Gebaut am 27.12.2026:** die Tabelle (`nt/src/shortcut.rs`), das Speichern in `C:\Windows\Kuerzel.txt` (`kernel/src/desktop/shortcuts.rs`), die Seite (`keymap.rs`) und die beiden Fenster (`rebind.rs`). Dazu kamen Starttaste mit I, S, U, M und 1 bis 9. Die Kürzel von „Dateien“, Systemmonitor und Einstellungen stehen in derselben Tabelle, mit einem Bit für das Programm in `Keys::held`. Der Kernel speichert sie nur, gesucht werden sie mit `gui::pressed`. Fest bleiben dort Strg+A, C, V, X und Z, Pfeile, Enter, Entf und Leertaste. `RegisterHotKey` für Programme geht auch. Seit dem 28.12.2026 gibt es Starttaste+R (`desktop/run.rs`, `shell/run.rs`) und das Menü von Starttaste+X (`desktop/popup.rs`).

**Vorlagen für Umsteiger (Wunsch vom 26.12.2026, Teil von T2, Entwurf `tastenkuerzel-vorlagen.png`, freigegeben am 26.12.2026)**

- Zwei Vorlagen, „Windows“ (ab Werk) und „macOS“. Die Frage kommt bei der Einrichtung nach dem Layout, später stehen sie auf der Kürzel-Seite. Vor dem Umstellen zeigt sie, was sich ändert. Selbst umgelegte Tasten bleiben, nur wo sie mit der neuen Vorlage zusammenstoßen, fragt sie.
- **Nur, was in NyuOS etwas tut.** Ein Kürzel kommt nur hinein, wenn es die Funktion hier gibt. Was bei Windows nur Dienste und Werbung öffnet, fliegt raus: LinkedIn und die übrigen Office-Kürzel (Strg+Alt+Umschalt+Starttaste), Copilot, Recall, Game Bar, Feedback-Hub, Widgets. Diese Tasten sind dann frei.
- **Windows:** alles Vorhandene, dazu Starttaste mit I (Einstellungen), S (Suche), R (Ausführen), M (alle verkleinern), X (Verwaltung), U (Bedienungshilfen) und 1 bis 9 (Programme der Leiste). Starttaste+Q ist bei Windows ebenfalls die Suche, hier bleibt es Mello.
- **macOS:** ⌘ mit C, V, X, Z, A, S, F, O, P, N, T, Komma, W (Fenster schließen), Q (beenden), M (verkleinern), H (ausblenden) und Tab, ⌘+Leertaste (Suche), ⌃⌘Q (sperren), ⌥⌘Esc (Programm beenden erzwingen), Fenster in Hälften mit ⌃ und Pfeilen. Bildschirmfotos mit ⇧⌘3 bis 5, sobald es sie gibt. Was es nur in NyuOS gibt, liegt auf ⌃⌘: N (Mitteilungen), A (Kontrollzentrum), V (Zwischenablage), E (Mello).
- **Umsetzung:** Bei ⌘ mit einer Taste „im Programm“ bekommt das Windows-Programm Strg mit derselben Taste, ⌘Q wird zum Schließen aller Fenster des Programms. In der Konsole kopiert ⌘C, und Strg+C bricht weiter ab. In einem Programm für Fernzugriff oder einer VM lässt sich das Umsetzen abschalten.
- **Wo ⌘ liegt:** bei Apple-Tastaturen auf ⌘, sonst wählbar auf Alt neben der Leertaste (Vorgabe, gleiche Stelle wie am Mac) oder auf der Starttaste. Liegt es auf Alt, wird die Starttaste zu ⌥. AltGr bleibt, wie es ist.
- Getrennt davon ist das Layout: Bei Apple liegen @, geschweifte Klammern und andere Zeichen woanders. Dafür gibt es eigene Layouts wie „Deutsch (Apple)“ in T1. Eine Apple-Tastatur stellt nie von selbst die Vorlage um.
- Alle Anzeigen von Kürzeln, auch in Menüs, folgen der Vorlage.
- **Gebaut am 27.12.2026:** beide Vorlagen als Tabellen in `nt/src/shortcut.rs` (`Template`), die Seite „Vorlage“ (`windows/einstellungen/src/template.rs`), der Tausch von Alt und Starttaste (`Keyboard::swap`) und das Umsetzen von ⌘ (`Desktop::command_key`). Mit ⌘ A, C, V, X und Z lässt sich nichts anderes belegen. In der Konsole kopiert ⌘C, was markiert ist, ⌘V fügt ein und ⌘T öffnet einen Tab. Alles andere mit ⌘ kommt dort nicht an. Es fehlen die Frage bei der Einrichtung (die gibt es noch nicht), das Abschalten für Fernzugriff und VM, „Beenden erzwingen“ (⌥⌘Esc öffnet den Systemmonitor), Bildschirmfotos und Mello.

**Vorhanden (26.12.2026):** Starttaste allein (Startmenü), Starttaste mit L, E, N, A, V, D und Pfeilen, Starttaste+Umschalt+Links und Rechts (anderer Bildschirm), Strg+Umschalt+Esc, Alt+Tab, Alt+F4, in der Konsole Strg+Tab, Strg+Umschalt+Tab, T, 1 und W, dazu die Kürzel in „Dateien“, Systemmonitor und Einstellungen. **Neu dazu:** Starttaste+Umschalt+Leertaste (Layout), Starttaste+Leertaste (Suche), Starttaste+Q (Mello, mit M1), Alt+Leertaste (Suche, Abschnitt 13), Starttaste+B (Infobereich, mit Q1).

### Anmelden und Bestätigen ohne Kennwort (Wunsch vom 26.12.2026, Entwürfe `anmelden-arten.png` und `bestaetigen.png`, freigegeben am 26.12.2026)

Anmelden mit PIN, Fingerabdruck, Gesicht oder Sicherheitsschlüssel (FIDO2). Dasselbe bestätigt auch anderes: Rückfragen von KI-Agenten, Administratorrechte, gespeicherte Schlüssel und Passwörter. Das Kennwort bleibt immer als Weg.

**Sign in by itself after switching on (Mini, 2 January 2027; the model is Autologon from Sysinternals).** Mini: built in, with clear warnings, but whoever really wants it can simply switch it on. Not built. Off from the start and not offered during setup

- **Where:** Einstellungen › Konto, "Von selbst anmelden", for one account of the PC. Switching on needs the password and administrator rights, also if it is your own account. No tool to download, no password in the registry
- **The warning before it says in plain words:** whoever switches this PC on is in, sees your files, mail and saved passwords, and can act as you. On laptops it is stricter: "If it gets stolen, everything is open." If the account is an administrator, that is added. Then one button to switch it on anyway, no second and third question
- **It stays visible:** a yellow line in "Datenschutz & Sicherheit" and on the account, with "Ausschalten" right there. No messages that come again and again
- **What is stored:** never the password itself, only the key that opens the account. With a TPM (E4) it is bound to this PC and an unchanged start. Without one it lies on the drive, and whoever takes the drive out can use it. The page says which of the two applies here
- **With an encrypted drive and the additional PIN at start (VL6)** it makes sense: you type the PIN once and are in. NyuOS suggests that combination. If only the TPM unlocks the drive, nothing at all is asked any more, and whoever switches the PC on is in. The warning says so
- **Only after switching on.** Locking, signing out, changing the user and waking up ask as always. Confirming administrator rights, seeing saved passwords and signing in from another PC still ask too
- **Choices:** lock at once after signing in, so that programs start but nobody sees anything (good for a small server). Holding Shift while starting skips it once. After a failed start and in safe mode it is off
- **Companies** can forbid it. When the password changes it goes on working, when the account is deleted it is gone
- **Steps:** AL1 clickable mockup with the warnings, AL2 without TPM, AL3 with TPM (E4). AL2 is done when a test finds neither the password nor anything to compute it from on the drive, and each of the cases that still have to ask does ask

**Was schon da ist:** Konten mit scrypt, Bremse gegen Durchprobieren, je Konto ein Schutzschlüssel, den nur das Kennwort öffnet (`os/konten`), die vom Kernel gezeichnete Rechtekarte (`desktop/rights.rs`), P-256, AES und HMAC (`os/krypto`), USB mit HID. Der xHCI-Treiber kennt Interrupt- und Bulk-Endpunkte, isochrone (Kameras) nicht.

**Der Kern:** Anmelden heißt bei NyuOS auch, den Schutzschlüssel des Kontos zu öffnen. Ein bloßes „Finger passt“ öffnet nichts. Deshalb zählt bei jeder Art, woher der Schlüssel kommt:

| Art | Direkt nach dem Einschalten | Zum Entsperren und Bestätigen | Woher der Schutzschlüssel kommt | Was fehlt |
|---|---|---|---|---|
| Kennwort | ja | ja | aus dem Kennwort, wie heute | nichts |
| PIN | ja (Mini, 29.12.2026) | ja | aus dem TPM, das nach falschen Versuchen selbst sperrt. Ohne TPM aus der PIN selbst, mit viel Rechenarbeit | der Weg ohne TPM, danach der TPM-Treiber (E4) |
| FIDO2-Schlüssel | ja, auch ohne TPM und Internet | ja | aus dem Schlüssel selbst (`hmac-secret`) | Senden an HID-Geräte, CTAP2, CBOR |
| Fingerabdruck am USB-Leser | nein | ja | liegt seit dem Anmelden im Kernel | Treiber je Hersteller |
| Immurok IK-1 | nein | ja | liegt seit dem Anmelden im Kernel | Bluetooth LE (6.12a), gekoppelt wird er wie jedes Gerät (Abschnitt 12, „Bluetooth“) |
| Gesicht | nein | ja | liegt seit dem Anmelden im Kernel | isochrones USB, Kameratreiber (UVC), Erkennung |

- **PIN:** Empfohlen sind mindestens 6 Zeichen, 4 oder 5 gehen nach einer roten Warnung auch. Buchstaben erlaubt, leicht zu Ratendes wird abgelehnt. Sie gilt nur auf diesem PC, dort aber immer, auch nach dem Einschalten und Abmelden. Nach dem Abmelden geht sie schon, nach dem Einschalten verlangt NyuOS noch einmal das Kennwort, bis E4 fertig ist
- **Finger und Gesicht nach dem Einschalten:** erst nach PIN, Kennwort oder FIDO2-Schlüssel. Windows [geht gerade denselben Weg](https://learn.microsoft.com/windows/security/identity-protection/windows-hello#windows-hello-at-a-glance). Nach fünf falschen Fingern oder Gesichtern hilft bis zur nächsten richtigen Anmeldung nur noch etwas Getipptes oder der FIDO2-Schlüssel
- **Einrichten und Entfernen** verlangt das Kennwort oder eine schon eingerichtete Art, nie nur eine offene Sitzung. Die Kennwortrichtlinien bekommen eigene Felder dafür
- Setzt ein Administrator ein Kennwort neu, sind alle anderen Arten dieses Kontos weg, wie die geschützten Daten

**FIDO2:** Der Schlüssel spricht über USB-HID, das kommt dem heutigen Treiber am nächsten. Er muss `hmac-secret` können, das [können die meisten FIDO2-Schlüssel](https://man.archlinux.org/man/systemd-cryptenroll.1.raw), reine U2F-Schlüssel nicht. Verlangt wird immer seine eigene PIN oder sein Fingerabdruck, sonst genügte ein gestohlener Schlüssel. Immer zu einem zweiten Schlüssel raten. NFC und Bluetooth später. Passkeys in Browsern sind derselbe Unterbau: Chrome und Firefox fragen unter Windows `webauthn.dll`.

**Immurok IK-1** (Mini hat einen zum Testen): ein Fingerabdruckschlüssel über [Bluetooth LE, USB-C lädt nur](https://immurok.com/ik-1/), bis zu fünf Finger, Abgleich im Gerät. Er kann kein FIDO2. Das [Protokoll ist offen beschrieben](https://github.com/immurok/immurok/blob/main/docs/protocol.md), NyuOS kann ihn also ohne Programm des Herstellers direkt ansprechen. Wir schreiben den Teil selbst, die Apps stehen unter Apache 2.0, Firmware und Doku unter BSL 1.1.

- **Ablauf:** koppeln per Tastendruck und ECDH, danach fragt NyuOS (`AUTH_REQUEST`), der Finger antwortet mit einer HMAC-Meldung
- **Schwachstellen laut [Beschreibung](https://github.com/immurok/immurok/blob/main/docs/security.md), am Gerät nachzuprüfen:** In der HMAC-Meldung steht keine frische Zufallszahl, und nach einem Treffer gehen 10 Sekunden lang weitere Aufträge ohne neuen Finger durch. NyuOS nimmt deshalb nur Meldungen an, nach denen es gerade selbst gefragt hat, nur über die verschlüsselte Verbindung, und jede nur einmal
- **Besser für Folgenreiches:** Der IK-1 unterschreibt nach dem Finger mit einem eigenen P-256-Schlüssel (`KEY_SIGN`). Lässt sich damit eine Zufallszahl von NyuOS unterschreiben, beweist das jede einzelne Bestätigung. Zuerst am Gerät ausprobieren
- Firmware ab 1.8.6 verlangen: Davor [fiel die Fingerprüfung alle 71,6 Minuten für 10 Sekunden aus](https://immurok.com/changelog/)
- **Später:** seine Schlüssel für SSH und Git, seine Einmalcodes. Dass er Kennwörter als Tastatur eintippt, nutzt NyuOS nicht

**Fingerabdruckleser:** zuerst Geräte, die selbst vergleichen (Match-on-Chip), nach dem Vorbild von libfprint (LGPL). Windows-Treiber der Hersteller laufen in NyuOS nicht, es braucht je Chipfamilie einen eigenen Treiber. [Forscher haben 2023 drei Laptops überlistet](https://www.malwarebytes.com/blog/news/2023/11/windows-hello-fingerprint-authentication-can-be-bypassed-on-popular-laptops), indem ein USB-Gerät den Leser spielte. Nur Leser mit gesicherter Verbindung (SDCP) gelten daher als stark, die anderen entsperren nur.

**Gesicht:** nur Kameras, die sich für Windows Hello ausweisen (`UVC-CPV2FaceAuth`) und ein Infrarotbild liefern, [mindestens 340 × 340 Punkte bei 15 Bildern je Sekunde](https://learn.microsoft.com/windows-hardware/drivers/stream/uvc-camera-implementation-guide#face-auth-profile-via-ms-os-descriptors). Manche weisen sich nur über den Treiber des Herstellers aus, dafür braucht es eine Liste. Eine gewöhnliche Webcam geht nie, auch nicht auf Wunsch (Mini, 31.12.2026 bestätigt), denn sie lässt sich zu leicht mit einem Foto oder Video täuschen. Zum Testen da: Logitech Brio (USB `046D:085E`). Vor dem Bau ist zu prüfen, wie sie ihr Infrarotbild meldet. In vielen neuen Laptops hängt die Kamera nicht an USB, die gehen vorerst nicht.

- **Täuschung:** [2021 genügte eine nachgemachte USB-Kamera mit einem einzigen Infrarotbild](https://www.cyberark.com/resources/threat-research-blog/bypassing-windows-hello-without-masks-or-plastic-surgery). Es gilt deshalb nur die Kamera, mit der eingerichtet wurde, und nach dem Umstecken braucht es erst wieder PIN oder Kennwort. NyuOS schaltet die Infrarotlampe in zufälliger Folge und prüft, ob das Bild mitgeht, soweit die Kamera das zulässt
- **Erkennung:** Kandidat ist [SFace (Apache 2.0)](https://huggingface.co/opencv/face_recognition_sface). Ob es mit Infrarotbildern gut genug ist, ist offen und vor dem Bau zu messen. Ziel sind höchstens 1 von 100.000 falsch Erkannten, wie es [Microsoft verlangt](https://learn.microsoft.com/windows/security/identity-protection/hello-for-business/#hardware-requirements). Wird das nicht erreicht, kommt es nicht
- Bilder werden nicht behalten, gespeichert sind nur die Merkmale, mit dem Schutzschlüssel verschlossen

**Bestätigen statt Kennwort (Wunsch vom 26.12.2026):** eine einzige Karte für alles, gezeichnet vom Kernel wie die Abfrage für Administratorrechte. Programme und Agenten können sie weder sehen noch bedienen.

- **KI-Agenten:** Ändern und Verschieben braucht nur einen Klick, Löschen, Senden, Installieren und das Benutzen gespeicherter Schlüssel Finger oder PIN. Beides lässt sich ändern. Zahlungen und Schutzfunktionen bleiben gesperrt
- **Ein Finger, eine Sache:** Die Karte zeigt genau, was geschieht, und das Ja gilt nur dafür. Ändert sich der Auftrag, fragt sie neu. Ein Finger zählt erst 0,8 Sekunden nach dem Erscheinen, ein früher aufgelegter nie
- **Nicht zu oft fragen,** sonst legt man den Finger auf, ohne zu lesen. Gleichartiges aus einem Auftrag steht auf einer Karte zusammen
- **Schlüssel-Vermittler (A2):** Schlüssel liegen mit dem Schutzschlüssel verschlossen. Der Finger gibt sie für diese eine Benutzung frei, der Agent sieht sie nie
- **Administratorrechte:** Ein Administrator kann im Konto eines anderen den Finger auflegen, statt Name und Kennwort zu tippen. „Ja“ eintippen bei Programmen ohne Unterschrift bleibt
- **Windows-Programme** fragen über `UserConsentVerifier` und `webauthn.dll` und bekommen dieselbe Karte

**Reihenfolge,** jeder Schritt dort eingeordnet, wo seine Voraussetzungen gerade entstanden sind (Abschnitt 6):

1. **E1 (gebaut):** PIN zum Entsperren und die gemeinsame Karte. Braucht keine neue Hardware
2. **E2:** FIDO2-Schlüssel über USB, danach `webauthn.dll` für Browser
3. **E3:** Immurok IK-1, das erste Gerät mit Fingerabdruck
4. **E4:** TPM, damit lässt sich eine kurze PIN auch auf einem kopierten Laufwerk nicht durchprobieren. Eilt nicht
5. **E5:** eingebaute und USB-Fingerabdruckleser
6. **E6:** Gesicht

**E1 ist gebaut (26.12.2026):**

- **PIN:** `os/konten/src/pin.rs` prüft Länge und leicht zu Ratendes. Der Prüfwert liegt mit dem Schutzschlüssel des Kontos verschlossen, ohne Kennwort seit dem Einschalten kann also auch der Kernel sie nicht prüfen. Nach dem Abmelden liegt der Schutzschlüssel nur noch für diese Prüfung beiseite (`ASIDE` in `accounts.rs`). Falsche PINs und Kennwörter zählen in derselben Bremse
- **Karte:** `kernel/src/rights.rs` fragt, `kernel/src/desktop/rights.rs` zeichnet (`Card`). Sie nimmt Klick, PIN oder Kennwort. Neue Arten kommen als weiterer Wert in `accounts::Way` dazu, zwischen Tabelle und Knöpfen ist Platz für „am Handy bestätigen“
- **PIN festlegen** geht nur auf dieser Karte: ausweisen, neue PIN, noch einmal. Programme bekommen nie zu sehen, was getippt wurde
- **Einstellungen:** „Konto › Anmelden“ für die PIN, „Datenschutz & Sicherheit › Bestätigen“ legt fest, ob Administratoren klicken oder PIN oder Kennwort eintippen. Ab Werk reicht der Klick
- **Noch nicht da:** die Zeilen für KI-Agenten und gespeicherte Passwörter aus dem Entwurf. Sie kommen mit A3 und A2, vorher täten sie nichts

Auf echten PCs liegt C: bis 8.2 im Arbeitsspeicher, Eingerichtetes ist dort bis dahin nach dem Ausschalten weg. In der VM bleibt es.

**Testen:** E1 ganz in der VM. Für FIDO2, Bluetooth-Stick und Kamera reicht QEMU das echte USB-Gerät durch, für die automatischen Tests gibt es nachgebaute Gegenstellen. Ob QEMU unter Windows ein TPM nachbilden kann, ist vor E4 zu klären. Zu jeder Art gehören Angriffstests: alte Meldung noch einmal, falsches Gerät, Finger vor der Karte, Durchprobieren.

### Einfärben (gebaut am 23.12.2026)

Wie bei Apple lassen sich App-Symbole und die Einstellungen in einer eigenen Farbe einfärben, damit alles zu einem Farbthema passt. **Standardmäßig aus:** Man schaltet es unter „Darstellung“ selbst ein. Die Symboldateien bleiben unverändert, gefärbt wird erst beim Zeichnen.

- Acht Farben und eine eigene. Gefärbt werden Symbole, die wichtigste Aktion und ein Hauch der Flächen (`grafik/src/tint.rs`), Kernel und Programme rechnen gleich. Tests prüfen für fast 6000 Farben, dass alles lesbar bleibt.
- Ändern darf das nur das Programm im Vordergrund (`NyuSetTint`), beim Hochfahren holt es die Shell aus der Registry. Offene Programme erfahren es über `WM_SYSCOLORCHANGE`.
- Grenze: Was ein fremdes Programm mit eigenen Farben zeichnet, bleibt, wie es ist.

### Lebendige Hintergründe (Wunsch vom 23.12.2026)

Etwas wie Wallpaper Engine, direkt eingebaut.

- **Videos und GIFs** als Hintergrund. Beim Hinzufügen werden sie einmal in ein sparsames Format in Bildschirmgröße umgerechnet.
- **Effekte zum Drauflegen,** zum Beispiel Schnee zu Weihnachten. Sie können reagieren, etwa auf den Mauszeiger oder auf Musik.
- **Baukasten:** Leute setzen Bild, Video und Effekte selbst zusammen. Das ist derselbe Editor wie für Sperrbildschirm und Anmelden (Wunsch vom 25.12.2026, freigegeben am 26.12.2026, wird gebaut). Oben wählt man Schreibtisch, Sperrbildschirm oder Anmelden, links stehen Bausteine und Effekte, und jeder Effekt gilt für die Bildschirme, die man rechts anschaltet. Beim Anmelden läuft nie etwas über das Kennwortfeld. Zum genauen Anordnen gibt es ein Raster in drei Stufen (grob, mittel, fein, oder aus), das von der Mitte aus zählt, mit abschaltbarem Einrasten.
- **Die Taskleiste bleibt in den Einstellungen,** denn die echte ändert sich beim Einstellen sofort mit. Im Editor führt ein Klick auf die Leiste dorthin. Ein gespeichertes Aussehen darf sich die Leiste aber mitmerken.
- **Immer da:** Konto, Kennwortfeld, Benutzer wechseln, Ein und Aus und die Bedienungshilfen gehören fest zum Anmelden. Man darf sie verschieben, aber nicht entfernen, verdecken oder aus dem Bild schieben. Das prüft der Kernel beim Übernehmen, nicht nur der Editor. Passt eine Anordnung nicht (andere Auflösung, kaputte Datei), gilt die ab Werk.
- **Effekte mindestens wie bei Wallpaper Engine (Wunsch vom 25.12.2026):** alle 47 aus der offiziellen Liste (https://docs.wallpaperengine.io/en/scene/effects/overview.html, Stand 6.12.2026) und Leuchten (Bloom). Gemeint ist die Wirkung, gebaut wird alles selbst, nichts wird übernommen.
  - Bewegen (13): Foliage Sway, Iris Movement, Pulse, Cloud Motion, Depth Shimmer, Scroll, Shake, Spin, Swing, Twirl, Water Flow, Water Ripple, Water Waves
  - Farbe und Licht (16): Blend, Blend Gradient, Chromatic Aberration, Clouds, Color Key, Film Grain, Glitter, Shimmer, Fire, Light Shafts, Nitro, Opacity, Reflection, Tint, VHS, Water Caustics
  - Verzerren (6): Fisheye, Perspective, Refraction, Skew, Transform, Water Overlay
  - Mit der Maus (4): Cursor Ripple, Advanced Fluid Simulation, Depth Parallax, X-Ray
  - Weichzeichnen (4): Blur, Blur (Precise), Motion Blur, Radial Blur
  - Hervorheben (4): Edge Detection, God Rays, Local Contrast, Shine
  - Dazu Teilchen: Schnee, Regen, Sterne, Glühwürmchen, Staub, Nebel, Blätter, Blitze, Rauch, Funken
- **Pinsel (Wunsch vom 25.12.2026):** Effekte direkt auf das Bild malen: Wellen, Fließen (in Malrichtung), Nebel, Staub, Wind, Glitzern, Feuer, Radierer. Größe, weiche Kante, Stärke und Tempo sind einstellbar, jede gemalte Schicht lässt sich einzeln abschalten.
- **Reihenfolge der Effekte:** Teilchen und kleine gemalte Flächen gehen mit dem Prozessor. Verzerren, Weichzeichnen und Licht über das ganze Bild brauchen die Grafikkarte und kommen, sobald sie zusammensetzt (10.1).
- **Export und Import** als eine Datei zum Teilen im Internet. Sie enthält nur Bilder, Videos und Einstellungen, nie Programmcode, und wird beim Import wie jede fremde Datei streng geprüft.
- **Sparsam:** Der Hintergrund steht still, sobald ein Fenster ihn verdeckt oder ein Programm im Vollbild läuft, im Akkubetrieb auf Wunsch auch.
- **Nicht im Kernel:** Das Abspielen übernimmt ein eigenes Programm mit wenig Rechten.
- **Stufen:** Schnee und einfache Effekte, Videos und GIFs in Schritt 6.11, danach Baukasten samt Export und Import. Aufwendige Effekte kommen mit den Grafiktreibern in Etappe 10.

### Marktplatz für Hintergründe (Wunsch vom 25.12.2026, nach den lebendigen Hintergründen)

- **Zuerst eine Datei zum Teilen:** Ein Hintergrund lässt sich mit Bild, Animation, Einstellungen, Vorschau, Urheber und Lizenz als eine Datei ausgeben und wieder einlesen. Das geht ohne Server und ist die Grundlage für alles Weitere.
- **Danach der Marktplatz:** ansehen, suchen, laden und eigene hochladen, direkt in den Einstellungen beim Hintergrund.
- **Lehren aus der Kritik an „Panels“ (Juxtopposed, youtube.com/watch?v=BOmbLyJ9PYc):**
  - Beim ersten Start nach Stimmungen und Stilen fragen statt nach Künstlern, die man nicht kennt, oder gar nicht.
  - Suchwort und Filter gelten zugleich, Ergebnisse lassen sich sortieren. Die Farbsuche richtet sich nach dem, was man sieht.
  - Schlagwörter und Urheber sind anklickbar, und jeder Urheber hat eine Seite.
  - Beim Übernehmen wählt man Schreibtisch, Sperrbild oder beides, vorher mit Vorschau.
  - Keine Werbung, kein Verfolgen, volle Auflösung für alle.
- **Sicher:** Animationen sind Daten und keine Programme. Fremdes läuft ohne Rechte, ohne Netz und mit einer Grenze für Rechenzeit.
- **Vor dem Start zu klären:** Server und Kosten, Prüfung vor der Freigabe, Melden und Entfernen, Urheberrecht und Impressumspflichten, Kennzeichnung von KI-Bildern.

### Erweiterte Firewall im Admin Center (Wunsch vom 30.12.2026)

Vorbild ist „Windows Defender Firewall mit erweiterter Sicherheit“. Die einfache Ansicht mit Ja und Nein je Programm bleibt in den Einstellungen, hier kommen die eigenen Regeln dazu.

**Stand:** Regeln gibt es je Programm, je Richtung und je Art des Netzes (privat, Domäne, öffentlich), durchgesetzt im Kernel. Seit dem 31.12.2026 gibt es im Admin Center eigene Regeln nach Programm, Port, Protokoll, Adresse, Netz und Dauer (`netz/src/filter.rs`, `kernel/src/firewall/filters.rs`, `regelblatt`).

**Noch offen aus FW1 und FW2:** Dienst, Netzwerkkarte und Benutzer in einer Regel, ICMP und Protokolle nach Nummer, eigene und fremde Ports zugleich, Notiz und Gruppe, Hinweis auf widersprüchliche Regeln, Suche in der Liste, Protokoll als Datei, `.wfw` einlesen, echte Programmsymbole, Rückkehr nach 60 Sekunden bei Fernverbindungen.

- **FW1 (Grundlage gebaut): Eigene Regeln, eingehend und ausgehend**
  - Programm oder alle, dazu Dienst, Protokoll (TCP, UDP, ICMP oder Nummer), eigene und fremde Ports als Zahl, Liste oder Bereich, eigene und fremde Adressen als Adresse, Bereich, Subnetz oder „eigenes Netz“, IPv4 und IPv6
  - Dazu Art des Netzes, Netzwerkkarte (LAN, WLAN, VPN) und Benutzer. Erlauben oder blockieren, an und aus, Name, Notiz, Gruppe
  - **Schnell angelegt:** Vorlagen für Programm, Port und bekannte Dienste. Eine Zeile sagt in Worten, was die Regel tut, zum Beispiel „Minecraft darf aus dem eigenen Netz auf Port 25565 angesprochen werden“
  - **Reihenfolge wie bei Windows:** Blockieren geht vor Erlauben, danach gilt die Voreinstellung des Profils. Eine Portregel öffnet nichts für ein Programm, das ein Nein hat. Widersprüche und doppelte Regeln zeigt die Liste an
- **FW2 (Grundlage gebaut): Überblick**
  - Voreinstellung je Netzart für beide Richtungen, auch „alles blockieren, was nicht erlaubt ist“ und „alles von außen zu“ mit einem Klick
  - Suche und Filter nach Programm, Port, Gruppe und Richtung. Bei jeder Regel steht, wann sie zuletzt gegriffen hat
  - **Prüfen:** Programm, Adresse und Port eingeben, NyuOS sagt, was passieren würde und welche Regel entscheidet. Es wird nur gerechnet, nichts verschickt
  - **Was gerade blockiert wird** läuft live mit, mit „Dafür eine Regel anlegen“. Protokoll auch als Datei, ab Werk aus
- **FW3: Verträglich mit Windows**
  - `netsh advfirewall`, die PowerShell-Befehle (`New-NetFirewallRule` und die anderen) und die COM-Schnittstelle `INetFwPolicy2`, die Installationsprogramme benutzen. Regeln einlesen und sichern, `.wfw` soweit lesbar
  - Öffnet ein Programm darüber einen Port, fragt NyuOS so wie sonst auch. Ein Programm darf sich seine Regeln nie allein erlauben, auch nicht mit Administratorrechten
  - Regeln tragen, wer sie angelegt hat, und gehen beim Entfernen des Programms mit weg (R1)
- **Zeitlich begrenzt:** Eine Regel darf für eine Stunde oder bis zum Neustart gelten. „Automationen“ können Regeln ein- und ausschalten, die man dafür freigibt
- **Sicher:** Ändern nur als Administrator und mit Bestätigung auf der Karte, die der Kernel zeichnet. Eine Änderung, die eine laufende Fernverbindung zu diesem PC trennen würde, sagt das vorher und geht nach 60 Sekunden ohne Antwort zurück
- **Später:** verschlüsselte Verbindungen zwischen PCs (IPsec, bei Windows „Verbindungssicherheitsregeln“) und Vorgaben aus der Domäne
- **Tests:** Regeln gegen ein Modell mit zufälligen Paketen, das Verhalten im Vergleich mit echtem Windows, dazu Zeitmessung mit 1000 Regeln. Eine lange Liste darf das Netz nicht bremsen
- **Reihenfolge:** FW1, FW2, dann FW3. Der Entwurf ist freigegeben (Mini, 31.12.2026)

### Netzwerkverlauf in der Firewall (Wunsch vom 25.12.2026)

Vorbild ist GlassWire, nachgebaut werden nur die Ideen. Entwurf `netzverlauf.png` vom 26.12.2026 freigegeben am 26.12.2026.

**Gebaut (26.12.2026):** In den Einstellungen unter „Netzwerk“ steht, welches Programm wie viel mit wem übertragen hat, für Stunde, Tag, Woche und Monat, und wann ein Programm zum ersten Mal ins Netz wollte. Voreingestellt sind Aufzeichnen und ein Monat Aufbewahrung. Gezählt wird ohne Speicher je Paket (7 ns je Aufruf), gespeichert spätestens nach 15 Minuten, beim Abmelden und beim Ausschalten. Namen stammen aus den Namensauflösungen des Systems, zusätzliche Anfragen gibt es nicht. Löst ein Browser Namen selbst verschlüsselt auf, steht dort nur die Adresse. Verkehr des Systems und der Dienste ist nicht enthalten. Offen: die Zähler im Systemmonitor.

Der Plan dazu:

- **Verlauf:** wie viel jedes Programm sendet und empfängt, als Kurve über die Zeit, und mit welchen Gegenstellen es spricht. Verkehr und Regel eines Programms stehen auf derselben Seite, sperren geht direkt dort.
- **Neues im Netz:** Die Nachfrage beim ersten Netzzugriff gibt es schon. Dazu kommt eine Liste, welches Programm wann zum ersten Mal ins Netz wollte.
- **Sehr sparsam:** Der Kernel zählt nur Bytes je Programm und Gegenstelle mit, er liest keine Inhalte und legt nichts je Paket an. Die Tabelle hat eine feste Obergrenze, gespeichert wird in größeren Abständen und zusammengefasst, Älteres fällt von selbst weg. Gezeichnet wird nur, solange die Seite offen ist. Durchsatz und Last werden vorher und nachher gemessen, der Unterschied darf nicht spürbar sein.
- **Abschaltbar:** Ein Schalter beendet Zählen und Speichern ganz, ein zweiter Knopf löscht den bisherigen Verlauf. Die Firewall selbst schützt davon unabhängig weiter.
- **Privat:** Der Verlauf bleibt auf dem Rechner. Jedes Konto sieht nur seine eigenen Programme. Gebaut ist es strenger als zuerst geplant: Auch Administratoren sehen fremde Verläufe nicht.
- **Reihenfolge:** nach den Browsern (9.2). Die Zähler je Programm nutzt der Systemmonitor mit.

### Fotos, Musik und Video ansehen (Wunsch vom 25.12.2026)

- **Ein Programm für alles:** Fotos, Videos und Musik öffnen sich im selben Fenster, die Bedienung passt sich der Datei an. Ein Foto braucht Blättern, Vergrößern und Drehen, ein Video Zeitleiste und Untertitel, Musik Bild, Titel und Warteschlange. In einem Ordner mit Gemischtem blättert man einfach weiter.
- **Reihenfolge:** zuerst Fotos, denn Bilder lesen kann NyuOS schon (P1, mit der Mediathek aus dem nächsten Abschnitt). Musik und Video kommen dazu, sobald es Ton gibt (6.9).
- **Vorbild:** das neu gestaltete VLC von Juxtopposed (youtube.com/watch?v=ERFeOgqk324, ein Entwurf, kein fertiges Programm). Die [Designdatei](https://www.figma.com/community/file/1691465999134370980) steht unter CC BY 4.0: übernehmen ist erlaubt, der Name Juxtopposed kommt dann in „Über dieses System“ und in die Lizenzliste. **Mini, 30.12.2026: genauso gestalten.** Aufbau und Bedienung folgen dem Video, das Aussehen ist unseres („Fenster mit Tiefe“, unsere Symbole und Farben). Alle Funktionen aus dem Video sollen drin sein:
  - Eine einzige Leiste unten statt mehrerer Reihen: Abspielen, Zeitleiste, Lautstärke, rechts Ton, Untertitel, Einstellungen und Warteschlange.
  - Diese vier klappen als Spalte am Rand auf. Das Bild bleibt sichtbar, und jede Änderung sieht man sofort, statt in einem Fenster darüber.
  - Mediathek links zum Ausklappen: Start mit „Weiter ansehen“, Videos, Musik, Netzwerk, Listen.
  - Einen Abschnitt wiederholen direkt auf der Zeitleiste, Knöpfe der Leiste selbst zusammenstellen, Einstellungen mit Suche.
  - Vollbild gehört nach unten in die Leiste und nicht neben das Schließen, das haben dort viele bemängelt.
  - **Der Rest aus dem Video, am 30.12.2026 Szene für Szene nachgesehen:**
    - Zeitleiste dicker, mit Vorschaubild beim Suchen, auf Wunsch mit Wellenform oder den Zeiten der Untertitel darauf. Titel oben und Leiste unten erscheinen im Vollbild nur, wenn die Maus dort ist. Alles ausblenden geht per Rechtsklick und Taste
    - Untertitel für diese Datei, den Ordner oder die ganze Liste hinzufügen, vom PC oder aus einem Dienst wie OpenSubtitles (dafür braucht es ein Konto dort, Bedingungen vorher lesen). Folgen werden automatisch zugeordnet
    - Untertitel verschieben mit Regler, dazu Tempo und Dauer, Schrift, Farbe, Rand, Lage, Größe grob oder in Punkten
    - Tonspur und Ausgabegerät an einer Stelle, Ton verschieben, Klangbild mit fertigen Einstellungen, bevorzugte Sprache für Ton und Untertitel
    - Bild spiegeln, drehen, vergrößern, HDR, Auflösung, Seitenverhältnis, Filter mit Vorschau
    - Tempo, rückwärts, Einschlaf-Timer, Angaben zur Datei
    - Alles davon als Vorlage je Serie speichern, die nächste Folge nimmt sie von selbst. Dazu Profile (Filme, Serien, Musik)
    - Warteschlange und Listen sind zwei Dinge. Hineinziehen reicht, kleiner Player bleibt neben der Mediathek
    - Mediathek: Ordnername oben öffnet sie neben dem Video. Raster, Liste, Einzelheiten, Sortieren auch nach „nicht gesehen“, Anheften, Zuletzt, Musik nach Titeln, Alben, Interpreten und Richtung
    - Netzwerk-Streams, Senderlisten (M3U) werden zu einer Liste, Aufnahmegerät, Disc, Umwandeln, an ein anderes Gerät senden
    - Lesezeichen mit einer Taste, sie und die Kapitel stehen in der Spalte
    - „Weiter ab 12:30?“ erscheint mitten über der Leiste. Meldungen im Bild nennen auch die gedrückte Taste
    - Tastenkürzel als eigene Seite, beim ersten Start eine kurze Übersicht. Einstellungen in einem Durchgang: das Übliche oben, Erweitertes darunter, jede mit Erklärung
- **Aussehen:** Entwurf in Arbeit.
- **Sicher:** Fremde Dateien entpackt wie überall ein eigener Prozess ohne Rechte.
- **Viele Formate, alte wie ganz neue (Wunsch vom 25.12.2026):** Heute liest NyuOS PNG und JPEG. Dazu kommen:
  - Bilder: BMP, GIF mit Bewegung, ICO, TGA, PCX, TIFF, WebP, AVIF, HEIC, SVG, **JPEG XL** und die Rohbilder verbreiteter Kameras.
  - Ton: WAV, MP3, AAC, WMA, FLAC, ALAC, Ogg Vorbis, Opus, MIDI.
  - Video: MPEG-1 und -2, DivX/Xvid, WMV, H.264, H.265, VP8, VP9, AV1, später H.266, in AVI, MP4, MOV, MKV, WebM, FLV, TS.
  - Bilder gelten im ganzen System: Vorschau, Fenster „Öffnen“, Hintergrund, Profilbild. Dafür gibt es eine gemeinsame Stelle, auch für die Windows-Schnittstelle dahinter (WIC).
  - **Entschieden am 25.12.2026:** HEVC (H.265) und AV1 entschlüsselt zuerst die Grafikkarte. Kann sie es nicht oder gibt es noch keinen Treiber dafür, übernimmt FFmpeg auf der CPU. In der VM ist das immer FFmpeg.
  - Zu klären: ob die anderen Formate denselben Weg gehen, dazu Lizenz und Patente (H.264, H.265, HEIC), bevor NyuOS weitergegeben wird. Alles läuft im Prozess ohne Rechte, denn alte Formate sind ein beliebtes Einfallstor.
- **VLC** soll daneben weiter als normales Windows-Programm laufen.
- **Entwurf freigegeben am 30.12.2026** („die können wir genauso reinmachen“): `entwuerfe/2026-12-30/player*.png` im Repo NyuOS-Design, zum Anklicken in `neue-apps-ausprobieren.html`.
- **Visualizer für Musik (Mini, 30.12.2026):** eigener Abschnitt weiter unten
- **Stand 31.12.2026:** Der Player für Musik ist gebaut (`os/windows/player`, Ansicht in `os/klangblatt`, Lesen in `os/tonleser`): MP3, FLAC, WAV, Ogg Vorbis und Opus, Mediathek mit Titeln, Alben, Interpreten, Listen und Zuletzt, Warteschlange ohne Pausen, Wellenform, Klangbilder, gleiche Lautstärke, Tempo, Abschnitt wiederholen, Einschlaf-Timer, Liedtexte, Lesezeichen, Vollbild und alle acht Bilder zur Musik. Was noch nicht geht, steht auch nicht im Programm:
  - Videos samt Untertiteln, Vorschaubild und Bild drehen. Zuerst VP8, VP9 und AV1 in WebM und MKV
  - Netzwerk-Streams, Senderlisten und an ein anderes Gerät senden
  - Ausgabegerät wählen, Ton verschieben, Vorlagen je Serie und Profile
  - Knöpfe der Leiste selbst zusammenstellen
  - „Weiter ab 12:30?“, rückwärts abspielen und Dateien aus der Zwischenablage öffnen
  - Den Visualizer als Widget, mit dem Ton des ganzen PCs, auf der Grafikkarte und als Video speichern
  - AAC, ALAC, WMA und MIDI
- **Wird mitgeliefert (Mini, 30.12.2026):** Der Player ist auf jedem NyuOS dabei und öffnet Videos und Musik, solange niemand ein anderes Programm wählt. Zuerst kommen Formate ohne Lizenzfragen (WAV, FLAC, MP3, Ogg, Opus, dazu VP8, VP9 und AV1 in WebM und MKV), danach H.264, H.265 und AAC, sobald der Weg aus 9.2a geklärt ist.

### Editor (Wunsch vom 30.12.2026, Entwurf freigegeben am selben Tag)

Editor, Rechner, Bildschirmfoto und Malen werden genau wie im Entwurf gebaut: `entwuerfe/2026-12-30/neue-apps-ausprobieren.html` in NyuOS-Design, die Regeln dazu stehen dort in `DESIGN.md`.

**Der Editor ist am 31.12.2026 gebaut:** `os/windows/editor`, Ansicht in `os/schreibblatt`, Text in `os/schreibwerk`, Suche in `os/muster`. Der Rahmen darum, `os/windows/rahmen`, ist für alle weiteren eigenen Programme da. Offen: Bilder in der Markdown-Vorschau, bisher öffnet ein Klick sie.

Ein einfacher Texteditor, auf jedem NyuOS dabei, wie der Editor von Windows. Er öffnet `.txt`, `.log`, `.ini`, `.cfg`, `.md`, `.json`, `.xml`, `.csv`, `.bat` und andere reine Texte, solange niemand ein anderes Programm wählt.

- **Kann:** öffnen, speichern, drucken, rückgängig machen, suchen und ersetzen, Zeilenumbruch, Schrift und Größe, zu einer Zeile springen, Datum einfügen. Mehrere Dateien liegen in Tabs
- **Nichts geht verloren:** Nicht gespeicherter Text ist nach dem Schließen und nach einem Absturz wieder da
- **Fasst Dateien nicht unnötig an:** Zeichensatz (UTF-8, UTF-16, Windows-1252) und Zeilenenden bleiben, wie sie waren. Beides steht unten in der Leiste und lässt sich dort ändern
- **Große Dateien** öffnen sofort, auch Protokolle mit mehreren hundert Megabyte
- **Suchen und Ersetzen ohne Regex (Mini, 30.12.2026):** Schreibweise `Einfach`:
  - **Bausteine** statt Regex: Zahl, Wort, Irgendwas, Leerzeichen, IP-Adresse, MAC-Adresse, Datum, E-Mail, Eins von, Zeilenanfang, Zeilenende, Neue Zeile, Leere Zeile. Sie stehen als kleine Marken im Suchfeld und sind nummeriert
  - **Ersetzen** nutzt sie wieder: `{1}`, `{2}`, `{1+10}` rechnet, `{Nr}` zählt durch
  - Darunter steht in einem Satz, was gesucht wird. Eine **Vorschau** zeigt jeden Treffer vorher und nachher, mit Haken zum Auslassen
  - **Aus Markierung:** Ein markiertes Beispiel wird zum Muster. Dazu Vorlagen, eigene Muster und zuletzt benutzte
  - Nichts gefunden: Er zeigt Zeilen, die fast passen, und warum
  - **Regex** bleibt als zweite Schreibweise, Umschalten übersetzt in beide Richtungen. Ein Muster darf den Editor nie einfrieren
  - Die Suche rechnet selbst, ohne fremdes Paket und immer in linearer Zeit
- **Markdown-Vorschau** neben dem Text, rollt mit. Bilder aus dem Netz lädt sie erst auf Klick, Skripte nie
- **Zeilennummern** und einfache **Farben** für JSON, XML, INI, Batch und Markdown, von selbst passend zur Datei, abschaltbar
- **Wörter zählen** unten in der Leiste, bei einer Markierung nur diese
- **Bleibt schlicht:** Beim Öffnen einer Textdatei sieht man nur Text. Nummern und Farben kommen nur bei Dateien, zu denen sie passen, die Vorschau bei Markdown mit einem Klick
- **Kann nicht:** Schriften und Bilder im Text wie in Word, Projekte und Erweiterungen. Dafür gibt es andere Programme
- **`notepad`** in „Ausführen“, in der Konsole und aus fremden Programmen öffnet ihn
- Aussehen wie alle eigenen Fenster mit Tiefe, hell und dunkel. Auch einzeln für Windows (W1)

### Kleine Helfer im System (Wunsch vom 30.12.2026)

Vorbild sind die [PowerToys](https://learn.microsoft.com/windows/powertoys/) von Microsoft. Mini geht die Liste der Reihe nach durch, hier steht der Stand. Jeder Helfer lässt sich abschalten, und jedes Kürzel steht bei den Tastenkürzeln und lässt sich ändern.

**Beschlossen**

- **Fenster bewegen sich (in Arbeit):** Verkleinern fliegt zum Symbol in der Leiste und zurück, Vergrößern, Zurück und Anordnen wachsen an den neuen Platz. Gilt auch für Programme mit eigener Titelleiste. Bedienen geht sofort, mitten in der Bewegung umkehren auch. Bei „Weniger Bewegung“ ist alles gleich da
- **Fenster einrasten (gebaut am 31.12.2026):** Beim Ziehen an den Rand oder in eine Ecke zeigt eine Vorschau, wo das Fenster landet: Hälfte, Viertel, Drittel oder ganz groß. Dazu feste Aufteilungen zum Auswählen am Knopf für Vergrößern und mit Starttaste und Pfeilen. Hälften mit Tasten gibt es schon. Nennt ein Programm eine kleinste Größe, gilt sie auch hier und beim Ziehen am Rand: Ist ein Platz zu klein, ragt das Fenster nach innen und bleibt ganz zu sehen. Esc bricht das Ziehen ab.
- **Eigene Aufteilungen (Vorbild FancyZones):** Man zeichnet sich die Felder für seinen Bildschirm selbst: teilen, ziehen, zusammenlegen, Abstand wählen, mehrere speichern und je Bildschirm eine benutzen. Beim Ziehen mit gedrückter Umschalttaste leuchten die Felder auf, über zwei Felder gezogen nimmt das Fenster beide. Ohne Taste geht es auch: Schiebt man das Fenster an die obere Bildschirmkante, klappt dort eine Leiste mit allen Aufteilungen auf, und über einem Feld losgelassen landet es dort, daneben wird es ganz groß (Mini, 31.12.2026). Programme merken sich ihr Feld, wenn man will. Entwurf liegt seit dem 31.12.2026 im Design-Repo (`entwuerfe/2026-12-31/aufteilungen.png`, klickbar daneben), noch nicht freigegeben
- **Maus-Helfer (Mini, 30.12.2026: „standardmäßig aus“; Schütteln, Zeiger finden, Klicks zeigen und Ausblenden beim Tippen gebaut am 1.1.2027, sie stehen unter „Bedienungshilfen“, offen: der Rest und die kleinen Vorschauen):** in den Einstellungen unter „Maus“, jeder mit eigenem Schalter und kleiner Vorschau, die erst unter dem Zeiger läuft. Alle sind ab Werk aus
  - **Größer beim Schütteln** (Wunsch, Vorbild KDE Plasma): Wer die Maus schnell hin und her bewegt, sieht den Zeiger weich größer werden und danach wieder schrumpfen. Der Zeiger wird dafür groß gezeichnet und nicht hochgezogen, damit er scharf bleibt
  - **Zeiger finden:** zweimal Strg dunkelt alles bis auf einen Kreis um den Zeiger ab
  - **Klicks zeigen:** ein Kreis oder eine Welle bei jedem Klick, für Aufnahmen und Vorträge
  - **Fadenkreuz** durch den Zeiger, **Sprung** über eine kleine Karte aller Bildschirme, **Rand zu Rand,** **Taste einrasten** zum Ziehen ohne Halten, **Beim Tippen ausblenden**
  - In Spielen wirkt keiner davon
- **Maus ohne Grenzen (Mini, 30.12.2026):** eine Maus und Tastatur für bis zu vier PCs, in den Einstellungen, ab Werk aus. Der Zeiger läuft über den Bildschirmrand auf den nächsten PC, Zwischenablage und Dateien gehen mit. Die PCs ordnet man wie Bildschirme an. Zu einem anderen NyuOS-PC koppelt man mit einem Code
  - **Confirmed by Mini on 2 January 2027** as „Mouse Without Borders quasi nur advanced“. Between two NyuOS PCs also: drag a file across the edge, lock and unlock together if wanted, screens of different size meet where they really stand, and nothing of it goes through a server
  - **Mit Windows:** Es soll mit dem echten Mouse Without Borders aus den PowerToys zusammenarbeiten, mit dessen Schlüssel und dem Namen des PCs. Das Protokoll steht offen im [Quelltext](https://github.com/microsoft/PowerToys/tree/main/src/modules/MouseWithoutBorders), Lizenz MIT. Wir schreiben es in Rust selbst. Microsoft kann es ändern, darum steht dabei, mit welcher Fassung es geprüft ist
  - **Sicher:** nur im eigenen Netz, das als „Privat“ gilt, die Firewall öffnet dafür nur, solange es an ist. Man sieht immer, wenn ein anderer PC steuert. Sperrbildschirm, Anmelden und Fragen nach Administratorrechten nimmt NyuOS von dort nicht an
- **Eigene Vorlagen unter „Neu“ (Vorbild New+, Mini, 30.12.2026):** Rechtsklick, Neu zeigt neben den üblichen Dateiarten die eigenen Vorlagen: Dateien, ganze Ordner und Verknüpfungen. In den Einstellungen stellt man sie ein: hinzufügen, ordnen, umbenennen, eigener Ordner dafür (auch einer, der abgeglichen wird), Dateiendung zeigen oder nicht, übliche Einträge ausblenden. Im Namen gehen Datum, Uhrzeit, Name des Ordners und Umgebungsvariablen als anklickbare Bausteine, dieselben wie beim Umbenennen. Danach steht der Name gleich zum Ändern bereit
  - **Fertig (31.12.2026):** Untermenü „Neu“ in „Dateien“, Seite „Vorlagen unter „Neu““ in den Einstellungen (`ordner/src/templates.rs`, `einstellungen/src/models.rs`). **Offen:** auf dem Schreibtisch, dessen Menü der Kernel zeigt; dieselben Bausteine beim Umbenennen mehrerer Dateien, das es noch nicht gibt
- **Bildschirme steuern (Vorbild Power Display, Mini, 30.12.2026):** Helligkeit, Kontrast, Lautstärke und Eingang des Monitors selbst, ohne dessen Knöpfe. Die Regler stehen in Einstellungen, Bildschirm, bei jedem Bildschirm, Helligkeit auch im Kontrollzentrum, wahlweise für alle zusammen. Beim Verknüpfen mehrerer Bildschirme lassen sich einzelne ausnehmen
  - **Profile** wie „Spielen“ oder „Abends“, die auch mit Hell und Dunkel nach Uhrzeit, Nachtlicht und Spielmodus wechseln
  - **Weg:** DDC/CI über das Bildschirmkabel, dafür braucht jeder Grafiktreiber einen Zugang zu dieser Leitung. In einer VM geht das nicht, geprüft wird es an echten Monitoren
  - **Vorsicht:** Manche Monitore antworten falsch. NyuOS prüft jede Antwort, zeigt nur, was der Monitor sicher kann, und fragt vor Eingang und Ausschalten. Kommt danach kein Bild, stellt es nach 15 Sekunden zurück, soweit der Monitor noch antwortet
- **Arbeitsbereiche (Vorbild Workspaces, Mini, 30.12.2026):** NyuOS merkt sich, welche Programme gerade offen sind, wo ihre Fenster stehen und wie groß sie sind. Unter einem Namen gespeichert, öffnet ein Klick alles wieder am selben Platz, auch auf mehreren Bildschirmen. Zu finden im Startmenü, in der Suche, an der Leiste und als Verknüpfung
  - Je Programm lassen sich Datei, Ordner, Webseite oder Parameter dazulegen und einzelne weglassen. Was schon offen ist, wird auf Wunsch nur hingeschoben statt doppelt gestartet
  - Fehlt ein Bildschirm, rücken die Fenster auf die übrigen. Beim Öffnen zeigt eine kleine Karte, was schon da ist und was noch lädt
  - Baut auf dem Einrasten und den eigenen Aufteilungen auf. Die Arbeitsbereiche in „Dateien“ (Tabs und geteilte Fenster) lassen sich mit hineinlegen
- **Zoomen und Zeichnen (Vorbild ZoomIt, Mini, 30.12.2026):** für Vorträge und Streams. Ein Kürzel vergrößert den Bildschirm weich um den Zeiger, das Mausrad stellt die Stufe, das Bild läuft dahinter auf Wunsch weiter
  - **Zeichnen** direkt auf dem Bildschirm mit Stift, Marker, Pfeil, Rechteck, Kreis und Text, dieselben Werkzeuge wie in „Bildschirmfoto“. Geht auch ohne Zoom und mit dem Grafiktablett. Esc räumt alles weg
  - **Pausenuhr** im Vollbild mit Text und Bild. Sie benutzt den Timer der Uhr
  - Aufnehmen übernimmt „Bildschirmfoto“. Die Lupe in den Bedienungshilfen ist etwas Eigenes, der Zoom darunter derselbe
- **Stream Deck als Zusatz (Mini, 30.12.2026):** nicht ab Werk dabei, sondern zum Nachinstallieren. Grundlage soll ein offenes Projekt sein. Am besten passt [OpenDeck](https://github.com/nekename/OpenDeck) (nachgesehen am 30.12.2026: Rust, GPL-3.0, wird gepflegt, hat eine Fassung für Windows und kann viele der Erweiterungen von Elgato)
  - **Weg 1:** OpenDeck läuft unverändert unter NyuOS. Dafür fehlen noch WebView2 (steckt auch hinter UwUMail) und direkter Zugriff auf USB-HID für Programme. Als eigenes Paket stört die GPL-3.0 nicht
  - **Weg 2, falls das nicht reicht:** eine eigene Seite auf Grundlage der Bibliothek [elgato-streamdeck](https://github.com/OpenActionAPI/rust-elgato-streamdeck) (Rust, MPL-2.0), als Teil außerhalb des Kerns
  - NyuOS legt eigene Aktionen dazu: Programm oder Arbeitsbereich öffnen, Soundboard, Regler für jedes Programm, Mikrofon stumm, Wach halten, Bildschirmprofil
  - Erweiterungen sind fremde Programme und bekommen nur die Rechte, die man ihnen gibt. Testgerät: noch offen
- **Umgebungsvariablen (gebaut am 31.12.2026, samt `setx`, offen: Profile):** eigene Seite im Admin Center, für das eigene Konto und für den ganzen PC (nur als Administrator). `PATH` steht als Liste, jeder Ordner eine Zeile, mit Verschieben und einem Hinweis, wenn es einen Ordner nicht gibt. Profile fassen mehrere zusammen und lassen sich an- und ausschalten. Jede Änderung lässt sich zurücknehmen. Die Suche findet die Seite unter „Umgebungsvariablen“ und „PATH“
- **Hosts-Datei (gebaut am 31.12.2026):** eigene Seite im Admin Center (Mini, 30.12.2026). Jede Zeile ist ein Eintrag mit Adresse, Namen, Notiz und Schalter, Ausschalten setzt nur ein `#` davor. Falsche Adressen und doppelte Namen fallen beim Tippen auf. Vor dem Speichern wird der alte Stand gesichert, eigene Kommentare und die Reihenfolge bleiben erhalten. Ändern darf nur ein Administrator, gelten soll es sofort und ohne Neustart
- **Greifen und verschieben (gebaut am 31.12.2026, offen: Alt als Wahl und eine Ausnahmeliste):** Starttaste halten und ein Fenster irgendwo anfassen: links ziehen verschiebt, rechts ziehen ändert die Größe an der nächsten Ecke. Beim Loslassen geht das Startmenü nicht auf. Einrasten geht dabei auch. In Spielen und bei allem, was den Bildschirm füllt, wirkt es nicht (Mini, 30.12.2026), weitere Programme lassen sich ausnehmen. Alt statt der Starttaste ist wählbar, aber nicht ab Werk: Alt und Ziehen brauchen Photoshop, Premiere und Blender selbst
- **Text vom Bildschirm lesen (Vorbild Text Extractor, Mini, 30.12.2026):** Starttaste+Umschalt+T, Bereich ziehen, der Text liegt in der Zwischenablage. Dieselbe Erkennung wie in „Bildschirmfoto“, alles bleibt auf dem PC. Danach zeigt eine kleine Karte den Text, zum Nachbessern oder Öffnen im Editor. QR-Codes und Tabellen erkennt sie auch, private Fenster bleiben schwarz
- **Registrierungsvorschau (Mini, 30.12.2026, gebaut am 31.12.2026 samt `reg import`, `reg export` und `regedit /s`, offen: die ganze Registry als Baum durchsehen):** im Admin Center. Eine `.reg`-Datei zeigt vor dem Eintragen, was sie ändert: links der Text mit Farben, rechts jeder Schlüssel mit altem und neuem Wert. Löschen ist rot, Heikles wie Autostart, Dienste und Sicherheit steht oben. Einzelne Zeilen lassen sich abwählen, der alte Stand wird vorher gesichert. Ein Doppelklick auf eine `.reg`-Datei öffnet diese Ansicht, statt nur Ja oder Nein zu fragen
- **Immer vorn (gebaut am 31.12.2026):** Starttaste+Strg+T (wie bei den PowerToys, denn Umschalt+T liest Text; Mini hatte zuerst Umschalt+T genannt) heftet das vordere Fenster an, noch einmal löst es wieder. Man sieht am Rand, dass es angeheftet ist
- **Wach halten (gebaut am 31.12.2026):** Kachel mit einer Tasse im Kontrollzentrum. Solange sie an ist, geht der Bildschirm nicht aus und der PC nicht in den Ruhezustand. Wahlweise für 30 Minuten, 2 Stunden oder bis man sie ausschaltet. Von Hand sperren geht weiter. Ein Zeichen in der Leiste erinnert daran. Nach einem Neustart ist sie aus
- **Farbpipette überall (gebaut am 31.12.2026):** Starttaste+Umschalt+C, mit Lupe um den Zeiger. Ein Klick kopiert den Farbcode, die letzten Farben bleiben zur Auswahl. Dieselbe Pipette wie in „Bildschirmfoto“ und „Malen“
- **Befehle in der Suche (gebaut am 31.12.2026, „Rechner beenden“ auch, offen: Programme ohne Fenster beenden, Dienste, Registry, Umrechnen von Währungen (Einheiten gehen seit dem 31.12.2026: „5 km in Meilen“), „WLAN aus“, sobald es WLAN gibt, und Quellen einzeln abschalten):** Die Suche mit Starttaste+Leertaste findet auch Befehle, zum Beispiel „Sperren“, „Dunkel“, „WLAN aus“ oder „Papierkorb leeren“. Kein eigenes Fenster dafür. Was löscht oder ausschaltet, fragt vorher Dazu alles aus PowerToys Run und der Befehlspalette (Mini, 30.12.2026): offene Fenster, laufende Programme beenden, Dienste, Einstellungen, Registry, Rechnen und Umrechnen, Datum und Kalenderwoche, Prüfsummen, GUID, Base64, eigene Adresse im Netz und `>` für einen Befehl in der Konsole. Was gemeint ist, erkennt die Suche selbst, Kürzel davor sind möglich und nie nötig. Jede Quelle lässt sich ausschalten. Eine Suche im Internet passiert nur, wenn man sie auswählt
- **„Meintest du …?“ in der Konsole (gebaut am 31.12.2026):** Bei einem Tippfehler nennt sie den ähnlichsten Befehl, Enter nimmt ihn, die Tabulatortaste holt ihn zum Nachbessern in die Zeile. Befehle, die löschen oder überschreiben, nennt sie nur
- **Befehl nicht gefunden:** Steckt er in einem Paket, bietet die Konsole an, es mit NyuPack zu installieren. Gesucht wird in der Liste auf dem PC, das Getippte geht nirgendwohin
- **Streamer-Modus:** Sobald man live geht oder aufnimmt, bleiben Mitteilungen still, und Fenster, die man als privat markiert, sehen Zuschauer nicht. NyuOS erkennt es an OBS und an Programmen, die den Bildschirm aufnehmen, einschalten geht auch von Hand. Im Kontrollzentrum steht, dass er an ist. Entwurf liegt seit dem 31.12.2026 im Design-Repo (`entwuerfe/2026-12-31/streamer-modus.png`, klickbar daneben), noch nicht freigegeben
- **System-Schnappschüsse:** NyuOS merkt sich vor jedem Update und vor größeren Installationen den Stand des Systems. Geht danach etwas nicht, führt ein Klick zurück, auch aus dem Rettungssystem (Abschnitt 17). Eigene Dateien bleiben, wie sie sind. Alte Stände räumt es selbst weg. Braucht Btrfs aus 8.2b. **Confirmed by Mini on 2 January 2027 („machen bitte“):** also by hand with one click, and as a timeline in the settings that says for each point why it was made and which programs came or changed since then. Going back shows first what will change, and makes a new point itself, so going back can be undone too. Order: first after 8.2b before installing a program, then by hand and with the timeline, with 8.3 also before updates and from the rescue system
- **Bildgröße ändern (Mini, 30.12.2026: „ganz wichtig“, gebaut am 31.12.2026):** Rechtsklick auf ein Bild oder viele in „Dateien“. Feste Größen wie Klein, Mittel und Groß, eigene in Pixeln, Prozent oder Zentimetern, einpassen, füllen oder strecken. Dazu Format und Qualität mit der geschätzten Dateigröße. Ab Werk entsteht eine Kopie, das Original bleibt. Aufnahmedaten bleiben oder kommen auf Wunsch weg. Offen: dieselbe Rechnung in „Malen“ und „Fotos“, WebP und TIFF schreiben, bewegte GIFs
- **Hochskalieren (Mini, 30.12.2026, „Scharf“ und „Pixelbild“ gebaut am 31.12.2026):** im selben Fenster, 2-, 3- oder 4-fach, mit Vorher und Nachher zum Schieben. Offen ist das KI-Modell. Drei Wege:
  - **Scharf** ist ab Werk gewählt und kommt ohne KI aus: ein gutes Rechenverfahren, das Kanten glatt hält. Geht auf jedem PC
  - **Pixelbild** vergrößert ohne Weichzeichnen, für Pixel-Grafik und alte Spiele
  - **KI-Modell:** Wer mag, legt ein eigenes Modell als ONNX-Datei dazu. Es läuft nur auf dem PC, in einem Prozess ohne Rechte und ohne Netz, erst auf dem Prozessor mit ehrlicher Restzeit, auf der Grafikkarte, sobald das für Programme geht. NyuOS bringt keines mit, bis eines mit passender Lizenz ausgesucht ist. Die Laufzeit ist dieselbe wie bei der Texterkennung. Modelle zum Entrauschen und für „Hintergrund entfernen“ kommen später auf demselben Weg dazu
- **Wer blockiert die Datei?** Steht direkt in der Meldung von „Dateien“, siehe Abschnitt 11
- **Vorschau für mehr Dateiarten** in „Dateien“, siehe Abschnitt 11

**Noch nicht entschieden**

- **Einfügen als …:** Kopiertes als reinen Text, Markdown oder anderes einfügen
- **Mehrere virtuelle Schreibtische**

**Gibt es schon oder steht woanders im Plan:** Regler für jedes Programm, Spielmodus, Fokus, Suche wie Spotlight, Verlauf der Zwischenablage, Hell und Dunkel nach Uhrzeit, Lineal und Text lesen („Bildschirmfoto“)

### Rechner (Wunsch vom 30.12.2026, Entwurf freigegeben am selben Tag)

**Der Rechner ist am 31.12.2026 gebaut:** `os/windows/rechner`, Ansicht in `os/rechenblatt`, Rechenkern in `os/rechenwerk`. `os/blatt` hält Knöpfe, Felder und Menüs für alle weiteren Programme bereit. Offen: die Suche auf denselben Rechenkern umstellen, der Zusatzbeitrag der eigenen Krankenkasse, Sachsen, private Krankenversicherung und Minijobs beim Gehalt, und die Lohnsteuer 2027, sobald der amtliche Ablaufplan dafür endgültig ist. Bis dahin steht dabei, dass sie noch nach 2026 rechnet.

Ein Taschenrechner, auf jedem NyuOS dabei.

- **Standard:** Grundrechenarten, Prozent, Klammern und Speicher. Bedienbar mit Maus, Finger und Zahlenblock
- **Wissenschaftlich:** Potenzen, Wurzeln, Logarithmen, Winkelfunktionen
- **Programmierer:** dezimal, hexadezimal, binär, dazu Bits verschieben und verknüpfen
- **Umrechnen:** metrisch und imperial in beide Richtungen: Länge, Fläche, Volumen, Gewicht, Tempo, Temperatur, dazu Daten, Zeit und **Währungen** (Mini, 30.12.2026). Kurse einmal am Tag von einer freien, amtlichen Stelle, zuerst die Referenzkurse der Europäischen Zentralbank prüfen. Geladen wird nur, wenn jemand Währungen öffnet, der Betrag verlässt den Rechner nie. Ohne Internet gelten die letzten Kurse, das Datum steht immer dabei
- **Dates (Mini, 1 January 2027, built):** „Es gibt ja Leute, die auch vor Christus, nach Christus und so weiter und so fort rechnen müssen“ and „man soll umschalten können zwischen Tage, Stunden, Minuten, Jahre“. From 9999 BC to 9999 AD, with a time of day, in seven units. Up to 4 October 1582 the Julian calendar, after that the Gregorian one, no year 0. Two digits without an era stay short for this century. Open: the day a country really switched calendars (Protestant Germany in 1700, England in 1752), daylight saving time, other calendars
- **Verlauf** zum Zurückholen und Kopieren. Die ganze Rechnung steht lesbar über dem Ergebnis
- **Grafik:** Funktionen eintippen und als Kurve sehen, mehrere zugleich, mit der Maus verschieben und zoomen
- **Datum:** Tage zwischen zwei Daten und ein Datum plus oder minus Tage, Wochen, Monate
- **Gehalt:** Brutto-Netto-Rechner für Deutschland: Steuerklasse, Kinder, Kirchensteuer, Krankenkasse. Er rechnet nach dem amtlichen Ablaufplan des Bundesfinanzministeriums, Werte je Jahr, das Jahr steht dabei. Fehlen Werte für ein neues Jahr, sagt er das. Keine Steuererklärung
- **Kleines Fenster:** nur Anzeige und Tasten, bleibt über allen anderen Fenstern
- **Variablen:** Ergebnisse unter a, b, c und so weiter merken und in der nächsten Rechnung benutzen
- **Einfügen:** Eine ganze Rechnung lässt sich hineinkopieren, mit Komma oder Punkt
- **Ideen, noch nicht entschieden:** Statistik, Brüche als Ergebnis, Gleichungen lösen, Taste für Mehrwertsteuer, Verlauf durchsuchen und speichern, Rabatt und Rechnung teilen
- **Genau:** 0,1 + 0,2 ergibt 0,3, gerechnet wird dezimal
- **In der Suche** rechnet NyuOS schon (`desktop/start/sums.rs`). Beide sollen denselben Rechenkern bekommen
- **`calc`** öffnet ihn. Aussehen mit Tiefe, hell und dunkel. Auch einzeln für Windows (W1)

### Bildschirmfoto (Wunsch vom 30.12.2026, Entwurf freigegeben am selben Tag)

**Gebaut am 31.12.2026:** Aufnehmen, Bearbeiten, Verlauf, Messen, Anheften, Mauszeiger und Verzögerung. Der Kernel macht das Bild (`kernel/src/desktop/capture.rs`), das Programm liegt in `os/windows/bildschirmfoto`, Ansicht und Werkzeuge in `os/bildblatt`. Offen: lange Seite, fester Ordner mit eigenem Kürzel, „Teilen“, Text lesen (O1), Video und GIF (9.2a), Felder für Kennwörter leer lassen und die Frage an andere Programme, die den Bildschirm aufnehmen wollen.

- **Aufnehmen:** Bereich, Fenster, ein Bildschirm oder alles. Dazu mit Verzögerung, damit offene Menüs mit aufs Bild kommen
- **Tasten:** Druck, Starttaste+Umschalt+S und Alt+Druck wie bei Windows, ⇧⌘3 bis 5 in der Vorlage für Mac
- **Danach** liegt das Bild in der Zwischenablage und unter „Bilder\Screenshots“. Eine kleine Vorschau unten rechts führt zum Bearbeiten
- **Bearbeiten:** zuschneiden, Pfeil, Rahmen, Text, Marker, Nummern, Stellen schwärzen. Solange man bearbeitet, lässt sich jeder Schritt zurücknehmen. Beim Speichern und Kopieren wird alles fest ins Bild gebrannt (Mini, 30.12.2026), Geschwärztes ist dann wirklich weg und nicht nur überdeckt
- **Ton:** Minis Verschluss der FX3, abschaltbar wie alle Klänge
- **Privat:** Felder für Kennwörter, der Sperrbildschirm und Fenster, die sich schützen (`SetWindowDisplayAffinity`), bleiben leer. Ein Programm, das den Bildschirm von sich aus aufnehmen will, fragt einmal, wie beim Mikrofon
- **Verdecken:** schwärzen, verpixeln oder weichzeichnen. Verpixeltes und Weichgezeichnetes lässt sich bei Text manchmal zurückrechnen. Deshalb bleibt Schwärzen der Vorschlag für Geheimes, und verpixelt wird mit etwas Zufall
- **Video und GIF:** Bereich, Fenster oder Bildschirm aufnehmen, mit Pause, danach vorn und hinten kürzen. Video mit Ton, GIF ohne
- **Lange Seite:** rollt ein Fenster von selbst durch und setzt es zu einem Bild zusammen
- **Text lesen (O1):** Text aus dem Bild auswählen und kopieren, auch QR-Codes. Einen Link öffnet er nie von selbst. Alles bleibt auf dem PC
- **Messen und Farben:** Lineal für Abstände in Punkten, Pipette mit Farbcode zum Kopieren
- **Anheften:** Eine Aufnahme bleibt als kleines Fenster über allen anderen
- **Verlauf:** die letzten Aufnahmen zum Wiederfinden. Gelöschte verschwinden auch dort
- **Mauszeiger:** wählbar, ob er mit aufs Bild kommt. Ab Werk nicht
- **Fester Ordner:** ein eigenes Tastenkürzel, das ohne Nachfrage in einen gewählten Ordner speichert
- **Kommt nicht (Mini, 30.12.2026):** Übersetzen. Ein Schmuckrahmen um Fenster ist nicht nötig
- **Reihenfolge:** zuerst Aufnehmen, Bearbeiten, Verlauf, Messen und Anheften, dann lange Seite, zuletzt Texterkennung und Video, denn dafür fehlen noch Grundlagen (O1 und 9.2a)

### Malen (Wunsch vom 30.12.2026, Entwurf freigegeben am selben Tag)

Ein kleines Malprogramm wie Paint, auf jedem NyuOS dabei.

**Gebaut am 31.12.2026:** `os/windows/malen`, alles Zeichnen und Rechnen in `os/malblatt`. Offen: Druck und Neigung vom Stift (G2), Gesten mit Fingern, einen Bereich auswählen, Farbe auf eine Fläche ziehen, Schärfen, Photoshop-Pinsel (`.abr`), Zeitraffer (9.2a) und Hintergrund entfernen bei Fotos.

- **Kann:** Stift, Pinsel, Radierer, Füllen, Formen, Text, Farbe aufnehmen, auswählen und verschieben, zuschneiden, Größe ändern, drehen, viele Schritte rückgängig
- **Einfach zuerst:** Es öffnet sich so schlicht wie Paint. Ebenen, Pinselsammlung und Filter klappen erst auf, wenn man sie will
- **Pinsel (Mini, 30.12.2026, „wie bei Procreate“):** Bleistift, Tusche, Marker, Kreide, Aquarell, Öl, Sprühdose, Kalligrafie, Pixel. Jeder mit Vorschau, eigener Größe, Deckkraft und Körnung. In der Pinselwerkstatt baut man eigene. Photoshop-Pinsel (`.abr`) lassen sich laden, zuerst nur die Pinselspitze: Das Format ist nicht offen beschrieben, Vorlage zum Nachlesen sind Krita und GIMP. Alle Pinsel und Vorlagen sind selbst gemacht, nichts wird aus Procreate kopiert
- **Beim Zeichnen:** Linien glätten, am Ende einer Form kurz halten macht sie sauber, Verwischen, Verflüssigen, Symmetrie (zwei Seiten, vier Seiten, Kreis), Farbe auf eine Fläche ziehen zum Füllen, Vorlage daneben anheften
- **Ebenen:** Deckkraft, Mischarten, Deckendes sperren, Schnittmaske, umsortieren, zusammenlegen
- **Farben:** Farbkreis, passende Farben dazu, eigene Paletten speichern, Farbverläufe
- **Pixelbilder:** Raster, harte Kanten, Vergrößern ohne Weichzeichnen. Das Raster erscheint beim Heranzoomen von selbst
- **Filter:** Helligkeit, Kontrast, Sättigung, Weichzeichnen, Schärfen, mit Vorschau
- **Hintergrund entfernen:** zuerst über Farbe und Kanten. Für Fotos mit Personen braucht es ein Modell wie bei der Motiverkennung, das ist noch offen
- **Spiegeln** waagerecht und senkrecht
- **Zeitraffer:** das Entstehen des Bildes als Video, abschaltbar. Braucht 9.2a
- **Stift und Finger** auf Tablets und Convertibles, mit Druck. Zwei Finger tippen heißt rückgängig, drei Finger wiederholen
- **Formate:** PNG, JPEG, BMP. Durchsichtiges bleibt durchsichtig. Bilder mit Ebenen speichert es als OpenRaster (`.ora`), das lesen auch Krita und GIMP
- **Reihenfolge:** zuerst Grundwerkzeuge, Ebenen, Pinsel, Symmetrie und Raster, dann Filter und Verflüssigen, zuletzt Zeitraffer und Hintergrund entfernen bei Fotos
- **Dieselben Werkzeuge** wie beim Bearbeiten eines Bildschirmfotos, nur einmal gebaut. Fotos verbessern bleibt bei „Fotos“
- **`mspaint`** öffnet es. Auch einzeln für Windows (W1)

### Grafiktabletts (Wunsch vom 30.12.2026)

Entwurf freigegeben am 30.12.2026: `entwuerfe/2026-12-30/grafiktablett*.png` im Repo NyuOS-Design.

Zeichentabletts gehen ohne Treiber vom Hersteller. Testgerät ist Minis **Gaomon S620** (8192 Druckstufen, zwei Tasten am Stift, vier am Tablett).

- **G1 Lesen:** Tabletts über USB-HID im Kern, zuerst das S620. Danach die Geräte aus den Beschreibungen von [OpenTabletDriver](https://github.com/OpenTabletDriver/OpenTabletDriver) (368 Dateien am 30.12.2026, je Gerät Größe, Druckstufen, Tasten und Kennung als JSON). Welches Format die Daten haben, steht dort in C#, das schreiben wir in Rust selbst
- **Lizenz:** OpenTabletDriver steht unter LGPL-3.0. Vor dem Mitliefern der Beschreibungen klären, wie sie gekennzeichnet werden müssen und ob sie als eigene Dateien daneben liegen
- **G2 Programme:** `WM_POINTER` mit Druck und Neigung, dazu `wintab32.dll`, denn viele Malprogramme und Photoshop fragen danach. Ohne beides bewegt das Tablett nur die Maus
- **G3 Einstellen:** Einstellungen, Bluetooth & Geräte, Grafiktablett: Fläche auf dem Tablett, Bildschirm, Seitenverhältnis halten, Druckkurve mit Probefeld, Tasten belegen, drehen für Linkshänder. Eigene Einstellungen je Programm. Erkannt wird das Tablett von selbst
- **Zielfläche (Mini, 30.12.2026):** Ab Werk wählt man einen Bildschirm. Wer will, nimmt nur einen Teil davon und zieht dort ein Rechteck auf. Absolut oder relativ (wie eine Maus, mit Tempo) lässt sich umschalten. An den Kanten zeigt die Maus den Pfeil in zwei Richtungen
- **G4 Von OpenTabletDriver übernehmen:** `settings.json` hineinziehen übernimmt Fläche, Bildschirm, Druckschwelle, Tasten und relativen Modus. Was sich nicht übernehmen lässt, etwa eigene Filter, steht danach mit Namen da. Eigene Gerätebeschreibungen lassen sich genauso laden
- **Erweiterungen von OpenTabletDriver** sind .NET-Programme. Sie laufen nicht im Kern. Möglich wird das erst mit .NET, dann in einem eigenen Prozess mit wenig Rechten. Ob das geht, ist noch offen
- **G5 iPad mit Apple Pencil als Grafiktablett (Mini, 30.12.2026, Testgerät iPad mit Pencil Pro):**
  - **Ohne App:** QR-Code scannen, Safari öffnet eine Seite vom eigenen PC. Druck und Neigung kommen dort an, die Stiftspitze auch schon kurz vor dem Berühren. Handballen zählt nicht als Stift
  - **Mit der NyuOS-App (N1):** dazu Drehen um die eigene Achse, Zusammendrücken und Rückmeldung zum Fühlen. Safari liefert Drehen nicht verlässlich und Zusammendrücken gar nicht (nachgelesen am 30.12.2026 im Quelltext von WebKit)
  - **Bild:** wahlweise nur als Zeichenfläche oder mit dem Bild von „Malen“ auf dem iPad. Das zweite braucht schnelles Videopacken (9.2a)
  - **Sicher:** nur nach dem Koppeln, verschlüsselt und nur im eigenen Netz. Das iPad darf nur zeichnen, keine Tasten senden. Eine Anzeige zeigt, wenn es verbunden ist, ein Klick trennt
  - **Offen:** Das Zertifikat für die Seite, Safari verlangt HTTPS für die ganz feine Stiftspur. Safari verliert nach dem Wechsel in eine andere App die Verbindung, die Seite muss sich neu verbinden
  - **USB-C-Kabel** erst später, dafür gibt es keinen amtlich beschriebenen Weg. Procreate selbst gibt den Stift nicht an andere Geräte weiter
- **OpenTabletDriver selbst** unter NyuOS zu starten wäre der zweite Weg, braucht .NET und rohen HID-Zugriff
- **osu!** profitiert davon auch, deshalb kurze Verzögerung messen

### Bild in Bild und Nachtlicht (Wunsch vom 30.12.2026)

- **Bild in Bild:** ein Video läuft klein über allem weiter. **Ab Werk aus**, weil es nicht alle mögen. Anschalten in den Einstellungen unter Fenster, danach gibt es den Knopf im eigenen Player und in Browsern
  - Das kleine Fenster lässt sich ziehen, in der Größe ändern und rastet weich in den Ecken ein. Darauf nur Pause, zurück zum Fenster und Schließen
  - Browser bringen ihr Bild in Bild selbst mit, das bleibt, wie die Seite es anbietet. NyuOS öffnet nie von sich aus eins, solange der Schalter aus ist
  - Geschützte Videos bleiben geschützt. Im Spielmodus und bei Vollbild auf demselben Bildschirm tritt es zurück
- **Nachtlicht:** abends werden die Farben wärmer und morgens wieder normal
  - Zeitplan: aus, feste Uhrzeiten oder **nach Sonnenstand**, mit demselben Ort und derselben Rechnung wie Hell und Dunkel. Wer beides nach der Sonne laufen lässt, stellt den Ort nur einmal ein
  - Der Übergang dauert ungefähr eine Stunde, damit man ihn nicht sieht. Stärke mit Regler, beim Ziehen sofort sichtbar
  - Kachel im Kontrollzentrum, „bis morgen aus“ und Ausnahmen je Programm, zum Beispiel Malen und Fotos. Bildschirmfotos und Aufnahmen behalten die echten Farben
  - Gerechnet wird am Ende der Ausgabe, auf der Grafikkarte oder über deren Farbtabelle, damit der Mauszeiger mitgeht. Die Farbeinstellung je Bildschirm bleibt darunter erhalten

### „News“: Feeds lesen (Wunsch vom 31.12.2026)

Eine mitgelieferte App für alles, was RSS oder Atom anbietet. Name vorläufig: „Nachrichten“ klänge nach SMS vom Handy. Alles hier hat Mini am 31.12.2026 zugesagt. Zuerst kommt ein klickbarer Entwurf.

- **Beliebige Adresse einfügen:** Die App findet den Feed selbst, auch bei YouTube-Kanälen, Podcasts, Blogs und neuen Versionen auf GitHub. Findet sie keinen, sagt sie das. Kein Konto, keine Sortierung nach Vorlieben, die Reihenfolge ist die Zeit
- **Mitteilungen** bei neuen Beiträgen, je Quelle an oder aus. Beim ersten Hinzufügen gilt alles Vorhandene als bekannt, sonst kämen hundert auf einmal. „Nicht stören“ und Fokus gelten
- **Tageszeitung:** zur Wunschzeit eine Zusammenstellung statt vieler einzelner Meldungen. Sie hat ein Ende, dann steht da „Du bist durch“
- **Wörter:** nur melden, wenn eines vorkommt, oder Beiträge damit ausblenden, zum Beispiel Spoiler. Je Quelle oder für alle, mit derselben Mustersuche wie im Editor
- **Doppeltes zusammenfassen:** Schreiben mehrere Quellen über dasselbe, steht es auf einer Karte mit allen Quellen. Gerechnet wird auf dem PC. Im Zweifel bleiben zwei Beiträge getrennt
- **Ruhig lesen:** nur Text und Bilder, auch ohne Internet, vorlesen lassen. Vorlesen braucht eine Stimme auf dem PC. Podcasts laufen im Player und merken sich die Stelle
- **Automationen:** „Neuer Beitrag“ wird ein Auslöser, mit Quelle, Titel, Adresse und Text als Werten. Damit geht zum Beispiel eine Nachricht nach Discord
- **Umziehen:** Abos als OPML übernehmen und mitnehmen
- **Widgets** auf dem Schreibtisch und dem Sperrbildschirm (6.14): neueste Beiträge, eine Quelle oder die Tageszeitung. Auf dem Sperrbildschirm nur, was man dafür freigibt, öffnen erst nach dem Entsperren
- **Seiten ohne Feed beobachten:** eine Stelle auf einer Webseite markieren, etwa einen Preis, „Ausverkauft“ oder eine Terminliste. Ändert sie sich, kommt eine Meldung mit vorher und nachher. Sperrt eine Seite automatische Abrufe, steht das da, umgangen wird es nicht. Ist die Stelle nach einem Umbau nicht mehr zu finden, sagt die App auch das
- **Später lesen und behalten:** Gemerktes bleibt samt Bildern auf dem PC, auch wenn die Seite es löscht, und lässt sich in Spark legen
- **In der Suche:** Starttaste+Leertaste findet alles, was im Reader war, nach Titel und Text
- **Ordner mit eigenen Regeln:** „Technik“ meldet sofort, „Lokales“ kommt nur in die Tageszeitung. Eine Quelle übernimmt die Regeln ihres Ordners, bis man sie selbst ändert
- **Aufräumen helfen:** zeigt Quellen, die kaputt oder seit Monaten still sind, und solche, die viel schicken und nie gelesen werden. Gerechnet wird nur auf dem PC, abbestellt wird nie von selbst
- **Newsletter:** Newsletter aus „Mail“ stehen in „News“ und nicht mehr zwischen den Mails. In „Mail“ bleiben sie auffindbar
- **Abgleich zwischen den eigenen PCs:** Abos, Gelesenes und Gemerktes über das eigene NAS, ohne fremden Dienst
- **Übersetzen:** Beiträge in fremden Sprachen auf Deutsch lesen, auf dem PC gerechnet. Das Original ist immer einen Klick entfernt
- **Mello (Mini, 31.12.2026):** ab Werk aus, über dieselbe Verbindung wie überall (M1), auch mit eigenem Server
  - **Feeds finden:** „Nachrichten zu Technikthemen“ sagen oder tippen, Mello schlägt Quellen vor, man wählt aus. Vor dem Anzeigen ruft die App jeden Vorschlag ab: Nur echte Feeds mit neuen Beiträgen erscheinen, mit Sprache und wie oft etwas kommt. Erfundene Adressen fallen so heraus. Abonniert wird nie von selbst
  - Dazu lange Beiträge zusammenfassen, Fragen dazu beantworten und die Tageszeitung nach Themen ordnen. Unter jeder Zusammenfassung stehen die Quellen
  - Beiträge sind fremder Text. Steht darin ein Befehl an eine KI, führt Mello ihn nicht aus. Sie liest hier nur und kann nichts ändern oder verschicken
  - Bei einer KI im Internet steht vorher da, welche Texte dorthin gehen
- **Privat und sicher:** Abgerufen wird direkt bei der Quelle, niemand sonst erfährt, was man liest. Feeds sind fremder Inhalt: Skripte, Zählbilder und eingebettete Rahmen fallen weg, Bilder lädt sie erst beim Lesen, Adressen ins eigene Netz nimmt sie nur, wenn man sie selbst eingetippt hat
- **Sparsam:** fragt nur nach Änderungen (`ETag`, `If-Modified-Since`), hält Wartezeiten der Quellen ein und pausiert bei Akku und getaktetem Netz
- **Schritte:** NW1 Entwurf (freigegeben am 31.12.2026, genau so bauen; Bilder `news-*.png` im Design-Repo unter `entwuerfe/2026-12-31`), NW2 Feeds lesen, finden, Mitteilungen, OPML, NW3 Tageszeitung, Wörter, Ordner mit Regeln, Doppeltes, Lesen ohne Netz, „Später lesen“, Suche und Aufräumen, NW4 Seiten beobachten und Automationen, NW5 was auf anderes wartet: Widgets (6.14), Mello (M1), Podcasts (Player), Vorlesen (Stimme), Newsletter („Mail“), Abgleich (nach K1), Übersetzen (Sprachmodell)

### Home Assistant und Widgets (Wunsch vom 30.12.2026)

- **Verbinden:** NyuOS findet Home Assistant im eigenen Netz, weil es sich dort selbst ankündigt (mDNS). Die Adresse geht auch von Hand. Anmelden läuft über die Seite von Home Assistant, das Kennwort sieht NyuOS nie. Der Zugang liegt im Speicher aus P2 und lässt sich in Home Assistant jederzeit zurücknehmen
- **Widgets:** kleine Karten auf dem Schreibtisch und dem Sperrbildschirm, auf Wunsch auch im Kontrollzentrum
  - Lichter mit Helligkeit und Farbe, Schalter, Heizung, Rollläden, Szenen, Sensoren mit Verlauf, Wetter, Energie, Musik, Kamerabild
  - Klick oder Ziehen wirkt sofort. Kommt keine Antwort, springt die Karte zurück und sagt es
  - Größe in Stufen, sie rasten aneinander ein. Fenster liegen immer darüber
  - Auf dem Sperrbildschirm zeigen sie nur, was man dafür erlaubt. Schlösser, Tore und Alarm gehen nie ohne Entsperren
- **Mehr als Home Assistant:** Dieselben Karten zeigen auch Uhr, Timer, Kalender, Wetter, Akku und Musik. Programme dürfen eigene mitbringen, sie laufen in einem eigenen Prozess ohne Rechte
- **Aktien (Mini, 31.12.2026):** eine Karte mit eigener Merkliste: Kurs, Änderung am Tag und kleiner Verlauf, dazu Fonds, Indizes, Währungen und Krypto. Auf Wunsch eine Mitteilung ab einem Kurs, passende Meldungen kommen aus „News“
  - Nur ansehen: kein Handel, kein Depot, keine Empfehlung. Neben jedem Kurs steht, von wann er ist, denn freie Kurse kommen oft verspätet
  - Gestiegen und gefallen zeigen auch Pfeil und Vorzeichen, nicht nur die Farbe
  - Währungen kommen von der EZB wie im Rechner. Für Aktien ist die Quelle noch offen: Viele freie Anbieter verlangen einen eigenen Zugangsschlüssel und erlauben die Anzeige nur für einen selbst. Vor dem Bauen die Bedingungen nachlesen
- **In der Suche:** „Licht Büro aus“ als Vorschlag. Kommt mit der Befehlspalette
- **Der PC in Home Assistant:** siehe „The PC in Home Assistant“
- **Benachrichtigungen** aus Home Assistant kommen als normale Mitteilung, auch mit Bild und Knöpfen
- **Technik:** WebSocket-Schnittstelle von Home Assistant, verschlüsselt, wenn die Adresse es anbietet. Ohne Verschlüsselung nur im eigenen Netz und mit Hinweis. Vor dem Bauen die Schnittstelle in der Doku nachlesen
- **Eine Verbindung für alles:** dieselbe wie für Mello (M1) und „Musik“ (J2), man meldet sich nur einmal an
- **Entwurf:** liegt seit dem 31.12.2026 im Design-Repo (`entwuerfe/2026-12-31/widgets*.png`, zum Ausprobieren `neue-apps-ausprobieren.html#zuhause`) und ist **freigegeben (Mini, 31.12.2026)**. Dabei gilt: Die Diagramme bleiben genau so. Helligkeit, Rollladen und Lautstärke sind breite Balken mit demselben Wasser und derselben Linse wie unsere Regler, in der Farbe des Widgets. Beim Schalten breitet sich die Farbe vom Knopf aus, der Knopf zieht sich und schwingt kurz nach
- **Reihenfolge:** erst die Karten selbst mit Uhr, Wetter und Musik (6.14), dann Home Assistant darauf

### Spark, die Ideenfläche (Wunsch vom 30.12.2026)

Eine eigene App für alles, was einem gerade einfällt. Kein Notizbuch mit Seiten, sondern eine freie Fläche, auf der man Dinge ablegt, verschiebt und verbindet. Sie heißt **Spark** (Mini, 31.12.2026), vorher „Ideen“. Die Suche findet sie auch unter Canvas, Ideen, Notizen, Kurznotizen, Whiteboard und Pinnwand. Was schon unter „Dokumente\Ideen“ liegt, bleibt erhalten.

- **Entwurf:** liegt seit dem 30.12.2026 im Design-Repo (`entwuerfe/2026-12-30/ideenflaeche*.png`) und ist **freigegeben**, genau so bauen. Schnelles Festhalten: **Starttaste+Umschalt+N** (Mini, 30.12.2026)
- **Kurz festhalten:** ein Tastenkürzel öffnet von überall ein kleines Feld. Tippen, einfügen oder hineinziehen, Eingabetaste, weg. Es landet im Eingang der Fläche.
- **Was darauf liegt:** Zettel, Aufgabenlisten zum Abhaken, Bilder, Links mit Vorschau, Dateien, Zeichnungen mit Stift oder Grafiktablett, gesprochene Notizen, Ausschnitte vom Bildschirm
- **Ordnen, wie man will:** verschieben, gruppieren, mit Linien verbinden, Farben, zoomen vom Überblick bis zum einzelnen Zettel. Mehrere Flächen, zum Beispiel „Stream“ und „Wohnung“. Die Suche von NyuOS findet alles darauf
- **Aufgaben:** mit Datum und Erinnerung. „Heute“ sammelt sie aus allen Flächen, auf Wunsch als Widget auf dem Schreibtisch
- **Mit einer KI verbinden:** ab Werk aus. Verbunden wird sie über Mello (M1), also auch mit eigenem Server statt Cloud
  - Sie sortiert Zettel, fasst zusammen, macht aus einer Idee eine Aufgabenliste, beantwortet Fragen zur Fläche und legt Ideen dazu
  - Ihre Vorschläge liegen erst blass daneben. Übernehmen oder wegwischen entscheidet der Mensch, alles lässt sich zurücknehmen
  - Sie sieht nur die Flächen, für die man es erlaubt. Wohin etwas geschickt wird, steht sichtbar oben
- **Gespeichert** auf dem PC in offenem Format (Markdown und Bilder in einem Ordner), Abgleich zwischen Geräten wie bei den anderen eigenen Apps. Zu mehreren an einer Fläche arbeiten kommt später
- **Auch für Windows,** wie die anderen Apps
- **Glücksrad (Mini, 30.12.2026):** in „Heute“ und in jeder Aufgabenliste, wenn man nicht weiß, womit man anfangen soll. Es zieht aus den offenen Aufgaben, „Damit anfangen“ springt hin und setzt sie auf heute
  - Felder lassen sich ändern, ein gezogenes Feld lässt sich für die nächste Runde herausnehmen
  - Auch als Widget auf dem Schreibtisch mit eigenen Feldern, zum Beispiel „Was gibt es zu essen?“
  - Das Ergebnis kommt aus dem Zufallsgenerator von NyuOS und steht vor dem Drehen fest, alle Felder sind gleich wahrscheinlich
  - Nicht im Player und nicht für Streams
  - Entwurf **freigegeben** (Mini, 30.12.2026): `entwuerfe/2026-12-30/gluecksrad*.png` im Design-Repo
- **Stand 31.12.2026:** Gebaut als „Ideen“ (`os/windows/ideen`, Ansicht in `os/ideenblatt`): Flächen mit Zetteln, Aufgaben, Bildern, Dateien, Zeichnungen, Bereichen und Linien, Eingang, Festhalten, „Heute“, Glücksrad und Suche über alle Flächen. Gespeichert unter „Dokumente\Ideen“. Was noch nicht geht, steht auch nicht im Programm:
  - Gesprochene Notizen, Ausschnitt vom Bildschirm direkt aus dem Feld zum Festhalten, Vorschau für Links, Text hineinziehen
  - Erinnerung zu einer Aufgabe als Mitteilung
  - „Heute“ und das Glücksrad als Widget, nach den Karten auf dem Schreibtisch (6.14)
  - Zettel und Aufgaben in der Suche von NyuOS, Abgleich zwischen Geräten, KI nach M1
  - Druck vom Stift, nach G2
- **Reihenfolge:** erst die Lücken oben, Sprache nach dem Mikrofon-Rest, dann die KI nach M1

### Tags für Dateien (Wunsch vom 30.12.2026)

Eine Datei liegt in einem Ordner, kann aber beliebig viele Tags haben. Ordner bleiben, denn Windows-Programme brauchen feste Pfade. Tags kommen obendrauf.

**„Dateien“ bleibt der klassische Explorer (Mini, 30.12.2026):** Tabs, Pfad, Ordner, Laufwerke, Spalten und Statuszeile bleiben, wie sie sind. Tags sind nur eine Hilfe zum schnelleren Finden, in „Dateien“ und in der Suche. Wer keine benutzt, merkt nichts davon. Entwurf: `entwuerfe/2026-12-30/tags*.png` im Design-Repo, freigegeben am 31.12.2026

**TG1: Tags von Hand**

- **Vergeben** in „Dateien“: Rechtsklick, Detailbereich, Tastenkürzel oder auf einen Tag in der Seitenleiste ziehen. Geht für viele Dateien und ganze Ordner auf einmal. Beim Tippen kommen vorhandene Tags als Vorschlag, damit „Rechnung“ und „Rechnungen“ nicht doppelt entstehen
- **Aussehen:** Name und Farbe, dazu auf Wunsch ein Symbol. Umbenennen, zusammenlegen und löschen an einer Stelle. Tags dürfen Untertags haben, zum Beispiel „Arbeit“ mit „Rechnung“
- **Finden:** Ein Klick auf einen Tag zeigt alles damit, egal in welchem Ordner. Mehrere lassen sich verbinden: beide, einer davon, ohne. In der Suche von „Dateien“ geht `#rechnung 2026`, ohne `#` finden Tags auch, nur weiter unten. „Zurück“ führt in den Ordner davor
- **In der Suche über den ganzen Bildschirm** (Starttaste+Leertaste) genauso: `#rechnung` zeigt den Tag als eigenen Treffer und darunter die Dateien, `#rechnung router` grenzt ein. Enter auf dem Tag öffnet ihn in „Dateien“, Enter auf einer Datei öffnet sie. Es ist dieselbe Liste „Tag zu Dateien“, deshalb antwortet die Suche sofort
- **Kluge Ordner:** Eine Suche lässt sich als Ordner speichern, zum Beispiel „Rechnung, dieses Jahr“. Er füllt sich selbst. Dateien darin zu löschen löscht die echte Datei, das sagt NyuOS dazu
- **Auch in fremden Programmen:** Die klugen Ordner erscheinen im Öffnen-Fenster von Windows-Programmen, geöffnet wird immer der echte Pfad

**Tags links nur noch als ein Eintrag (Mini, 31.12.2026):** Bei vielen Tags wird die Seitenleiste zu lang. Dort steht deshalb nur „Tags“. Ein Klick klappt sie auf, ab Werk sind sie zu.

**Stand 31.12.2026:** Eingebaut sind Vergeben, Farben, Umbenennen, Zusammenlegen, Löschen, die Spalte „Tags“, die Seitenleiste, die Suche mit „mit“ und „ohne“ in „Dateien“ und in der großen Suche. Umbenennen, Verschieben, Kopieren, Papierkorb und Rückgängig in „Dateien“ nehmen die Tags mit. Offen sind Untertags, eigene Symbole, „einer davon“, kluge Ordner, das Öffnen-Fenster fremder Programme, Schilder im Suchfeld und das Wiederfinden über Größe und Prüfsumme

**Wo die Tags liegen**

- **Btrfs:** als erweitertes Attribut direkt an der Datei, unter dem Namen `user.xdg.tags`. Den benutzen auch Dateimanager unter Linux. So bleiben Tags beim Umbenennen, Verschieben und Kopieren dran und gehen mit Schnappschüssen mit
- **FAT32, exFAT, Netzlaufwerke ohne Attribute:** in einer eigenen Liste von NyuOS. Umbenennen in „Dateien“ nimmt sie mit. Ändert ein anderer PC etwas, sucht NyuOS die Datei an Größe und Prüfsumme wieder. Vor dem Kopieren dorthin steht, dass die Tags nur auf diesem PC bleiben
- **In die Datei selbst** schreibt NyuOS Tags nur auf Wunsch, bei Formaten mit Platz dafür: Fotos, Office, PDF, Musik. Vorhandene Schlagwörter darin werden gelesen und angezeigt
- **Schnell** wird es über eine Liste „Tag zu Dateien“, die aus den Attributen neu aufgebaut werden kann. Sie braucht die Systemsuche nicht
- **Privat:** Beim Verschicken, Teilen und Packen bleiben Tags weg, außer man nimmt sie mit

**TG2: Tags von selbst (Mini, 30.12.2026)**

- **Mit Regeln, ohne KI:** Herkunft (Bildschirmfoto, Download von welcher Seite, Kamera), Art, Projektordner, Name, Absender einer Rechnung. Eigene Regeln lassen sich anlegen, sie sind derselbe Baustein wie in „Automationen“
- **Mit Erkennung auf dem PC:** Text aus Bildern und Scans (O2) erkennt Rechnung, Vertrag oder Zeugnis. Bei Fotos sieht ein kleines Modell, was darauf ist, zum Beispiel Hund, Strand, Essen. Personen nur über „Fotos“ und nur, wenn man es dort einschaltet
- **Mit einer verbundenen KI** über Mello (M1): Sie liest den Inhalt und wählt aus den vorhandenen Tags. Neue Tags schlägt sie nur vor. Bei einer KI in der Cloud steht vorher da, welche Ordner sie sehen darf
- **Unterscheidbar:** Tags von selbst sehen blasser aus und zeigen, woher sie kommen. Ein Klick bestätigt oder entfernt sie. Entfernte kommen bei dieser Datei nicht wieder, und die Regel lernt daraus. Bei Unsicherheit gibt es nur einen Vorschlag
- **Alles zurück:** Jeder Durchgang lässt sich als Ganzes zurücknehmen
- **Ab Werk aus,** eingeschaltet je Ordner. Läuft im Leerlauf und am Netzteil wie O2, in einem Prozess ohne Rechte und ohne Netz

- **In Automationen:** „Tag bekommen“ ist ein Auslöser, „Tag setzen“ ein Schritt. Beispiel: Alles mit „Archiv“ geht aufs NAS
- **Reihenfolge:** TG1 mit der eigenen Liste geht schon auf FAT32. Die Attribute kommen mit Btrfs (8.2c), Regeln mit den Automationen, Erkennung mit O2, KI nach M1. Der Entwurf ist freigegeben

### Aufgabenplaner und Automationen (Wunsch vom 30.12.2026)

Zwei Teile. Der Aufgabenplaner ist die Grundlage und sitzt im Admin Center. Die Automationen sind eine eigene App für alle und bauen darauf auf, so wie Power Automate bei Windows.

**AU1: Aufgabenplaner im Admin Center (gebaut am 31.12.2026)**

- **Stand:** Liste, Anlegen, Ändern, Umbenennen, Verlauf, Sichern und Einlesen sind da, dazu `schtasks` mit /query, /create, /delete, /run, /end und /change. Der Dienst kann Leerlauf, Bedingungen zu Strom, Netz und Leerlauf, neue Versuche nach einem Fehler und zufällige Verzögerung
- **Fehlt noch:** Auslöser für Ereignisse und Wechsel der Sitzung (der Dienst lehnt sie ab), mehrere Auslöser oder Programme in einer Aufgabe bearbeiten, Verzögerung und Wiederholung einstellen, anhalten bei Akkubetrieb, den PC aufwecken, Priorität, Ausgabe des Programms im Verlauf (heute die letzten zehn Ergebnisse), Suche in der Liste
- **Noch nicht genau:** Meldet der PC seinen Stromstatus nicht, gilt er als am Strom
- **Liste:** Name, wann zuletzt, wann das nächste Mal, Ergebnis. Aufgaben von Programmen und eigene getrennt, mit Suche. Jetzt starten, anhalten, ausschalten, Verlauf mit Ausgabe
- **Anlegen in einem Fenster:** wann, was, unter welchen Bedingungen. Windows-Aufgaben (XML) hinein und heraus, dazu der Befehl `schtasks`
- **Regel:** Eine Bedingung, die nicht wirkt, darf nicht aussehen, als wirke sie. Kann der Dienst etwas nicht, lehnt er die Aufgabe ab

**AU2: App „Automationen“ (erste Fassung gebaut am 31.12.2026)**

- **Stand:** Fläche mit Bausteinen, drei Vorlagen, Probelauf, Verlauf, Rechtefrage beim Einschalten, Läufer und Aufpasser ohne Fenster. Auslöser: Uhrzeit, Anmelden, Ruhe, neue Datei, Laufwerk, Programm, von Hand. Schritte: Öffnen, Befehl, Verschieben, Kopieren, Umbenennen, Papierkorb, Mitteilung, Webseite, Zettel, dazu Wenn und sonst, Für jede Datei, Warten
- **Fehlt noch:** Tastenkürzel, Stream Deck, Netzwerkwechsel, Sperren, Akkustand, Mail, Discord, Home Assistant, Webhook, KI und „Beschreiben“, Videos und Bilder umwandeln, packen, Arbeitsbereiche, Lautstärke, PowerShell als eigener Baustein, Werte umformen, Wege zusammenführen, „Tag bekommen“ und „Tag setzen“
- **Noch nicht genau:** Dateien, die ankommen, während der PC aus ist, werden nicht nachgeholt. Mitteilungen und Einplanen gibt es unter Windows noch nicht, das Programm meldet das

- **Fläche mit Bausteinen,** die man mit Linien verbindet, Vorbild n8n. Links der Auslöser, danach die Schritte. Für Einfaches reicht ein Satz: „Wenn das passiert, dann mach das“
- **Auslöser:** Uhrzeit, Anmelden, Sperren, Datei neu oder geändert, Laufwerk oder Gerät angesteckt, Netzwerk gewechselt, Programm gestartet oder beendet, Akkustand, Tastenkürzel, Stream Deck, Home Assistant, neue Mail, Aufruf über eine Adresse im eigenen Netz (Webhook)
- **Schritte:** Programme und Arbeitsbereiche öffnen, Dateien verschieben, umbenennen, umwandeln und packen, Mitteilung, Ton und Lautstärke, Einstellungen wie Dunkel oder Nachtlicht, PowerShell und Python, Anfrage an eine Webseite (HTTP), Mail, Discord, Home Assistant, Zettel in die Ideenfläche, KI über Mello (M1)
- **Dazwischen:** wenn und sonst, für jedes Element, warten, zusammenführen, Text und Werte umformen, bei Fehlern nochmal oder anderer Weg
- **Ausprobieren:** einzelne Schritte laufen lassen und an jeder Linie sehen, welche Daten durchgehen. Bei Schritten, die löschen, senden oder etwas nach außen ändern, gibt es einen Probelauf ohne Wirkung
- **Verlauf:** jeder Lauf mit Zeit, Ergebnis und Fehler. Ab dem fehlgeschlagenen Schritt noch einmal starten
- **Vorlagen** zum Anpassen, zum Beispiel „Downloads sortieren“, „Aufnahmen aufs NAS“, „Stream vorbereiten“
- **Mit KI bauen:** beschreiben, was passieren soll. Der Vorschlag liegt blass auf der Fläche und läuft erst, wenn man ihn übernimmt. Ab Werk aus
- **Sicherheit:** Jede Automation bekommt nur die Rechte, die ihre Schritte brauchen, und fragt beim Einschalten danach. Zugänge und Schlüssel liegen im Speicher aus P2, nie in der Automation. Geteilte Automationen von anderen starten ausgeschaltet und zeigen vorher, was sie tun. Webhooks sind ab Werk aus und nur mit eigenem Schlüssel erreichbar
- **Gegen Schleifen:** Eine Automation, die sich selbst auslöst, wird angehalten und gemeldet
- **Läuft im Hintergrund** über den Aufgabenplaner, auch wenn die App zu ist

**AU3: Automationen im Admin Center, fertig am 31.12.2026:** alle auf einem Blick mit letztem Lauf, Fehlern und Rechten, für alle Konten auf dem PC. Ein- und ausschalten geht dort, gebaut wird in der App. Was eine Automation darf, erlaubt weiter nur, wem sie gehört.

- **Node-RED (Mini, 31.12.2026: „das können wir nehmen“):** steht unter Apache-2.0 und passt gut zu Home Assistant. Es braucht Node.js auf NyuOS und läuft als eigener Prozess. Bis Node.js läuft, bleiben die eigenen Automationen, und der freigegebene Entwurf gilt weiter
- **Lizenz:** n8n steht unter der „Sustainable Use License“ und ist damit nicht frei. Wir übernehmen nur die Idee, keinen Code. Abläufe aus n8n einlesen (JSON) wäre schön, soweit es den Baustein hier gibt. Was fehlt, wird beim Einlesen gezeigt
- **Einfaches aus n8n soll hier auch gehen (Mini, 31.12.2026):** Wir schauen uns an, was die einfachen Bausteine tun, und bauen sie selbst nach, so wie bei Windows. Zuerst Zeitplan, Webhook, HTTP-Anfrage, Wenn/Sonst, Auswahl, Zusammenführen, Warten, Felder setzen, Filtern, Sortieren, Schleife, Dateien, Mail und Feeds. Dazu kommen die einfachen Ausdrücke in `{{ }}`. Grundlage sind die öffentliche Anleitung, exportierte Abläufe und das Verhalten, nie der Quellcode von n8n. Zugangsdaten stehen in einem Export nicht drin, danach fragt NyuOS beim Einlesen
- **Reihenfolge:** AU1 mit den Snap-ins, dann AU2 mit Zeit, Dateien, Programmen, PowerShell und HTTP, dann die Dienste, dann KI nach M1
- **Entwürfe:** Die Automationen sind **freigegeben** (Mini, 30.12.2026), genau so bauen: `entwuerfe/2026-12-30/automationen*.png` im Design-Repo. Der Aufgabenplaner liegt daneben (`aufgabenplaner*.png`), freigegeben am 31.12.2026

### Verbindungen: Remotedesktop und SSH in einem Programm (Wunsch vom 25.12.2026, erweitert am 30. und 31.12.2026)

Das Programm heißt „Verbindungen“ (Mini, 31.12.2026), auf Englisch „Connections“. Die Suche findet es auch unter Remotedesktop, RDP, SSH und Konsole. Bildschirme laufen über RDP, damit sie mit echtem Windows zusammenpassen, Server über unser eigenes `ssh`.

**Bildschirme (wie `mstsc`):**

- **RD1:** Verbindung zu Windows-Rechnern und zu einem anderen NyuOS. Name oder Adresse eintippen, anmelden, fertig. Gespeicherte Verbindungen als Karten mit letztem Bild, Namen und Farbe
- `mstsc.exe` öffnet dasselbe Programm und versteht die üblichen Schalter (`/v:`, `/f`, `/w:`, `/h:`, `/multimon`, `/admin`, `/prompt`) und `.rdp`-Dateien. Verwaltungsprogramme rufen es so auf
- Vollbild mit einer Leiste, die oben verschwindet. Mehrere Verbindungen als Tabs oder eigene Fenster. Bildgröße und Skalierung passen sich beim Ziehen des Fensters an
- **Choose the screens before connecting (Mini, 2 January 2027):** „ich habe jetzt hier 3 Bildschirme und ich möchte entweder quasi einen Bildschirm nutzen oder alle. Oder [...] nur 2 Bildschirme zum Beispiel [...] und den dritten dann halt für sein eigenes System“. Part of RD1
  - The dialog shows your screens as they stand on the desk, with number and name. Quick choices "Dieser", "Alle", and by clicking on the screens any others. The chosen ones light up, "Erkennen" shows the number on each real screen. With a single screen the choice does not appear
  - **The screens left over stay with NyuOS,** with bar, programs and notifications. The mouse moves across as usual, keyboard shortcuts go to where you clicked last. Clicking there does not shrink the connection
  - The other PC sees real screens, each with its own resolution, scaling, orientation and position, so windows maximize on one of them. Which one is the main screen can be chosen. If there is a gap because the middle one was left out, the others move together for the other PC
  - **Changing it while connected,** in the bar at the top: take a screen back or add one, without signing in again where the other PC can do that. If a screen is unplugged, its windows move to the remaining ones instead of the connection breaking
  - Remembered for each connection and for the screens that were plugged in, so the laptop on the road asks anew instead of using screens that are not there
  - `.rdp` files: `use multimon` and `selectedmonitors` are read and written, `/multimon` and `/span` of `mstsc` work
  - **Mockup approved by Mini on 2 January 2027,** build it exactly like that (`verbindungen-bildschirme*` in NyuOS-Design under `entwuerfe/2027-01-02`)
  - Done when, with three screens, each choice of one, two and three works against a real Windows 11 and the rest stays usable
- Zwischenablage mit Text, Bildern und Dateien, Ton in beide Richtungen, dazu Laufwerke, Drucker, Kamera und mehrere Bildschirme, jedes einzeln freigegeben. Laufwerke sind ab Werk aus
- Tastenkürzel gehen im Vollbild an den anderen Rechner, umschaltbar
- Gateway und Verbindungen über einen Vermittler (RD Gateway, RD Web), denn Firmen nutzen das
- Kennwörter liegen im Speicher aus P2, nie in der `.rdp`-Datei
- **Schutz:** nur mit Anmeldung vor dem Verbindungsaufbau (NLA) und TLS. Ein unbekanntes Zertifikat wird einmal gezeigt und gemerkt, ändert es sich, warnt NyuOS deutlich. Was vom anderen Rechner kommt, wird in einem eigenen Prozess ohne Rechte entpackt

**Server über SSH (Mini, 31.12.2026):**

- **RD3:** SSH-Verbindungen stehen als Karten neben den anderen und gehen als Tab, eigenes Fenster oder im Vollbild auf. Grundlage ist unser `ssh` (`os/ssh`)
- Daneben auf Wunsch die Dateien des Servers (SFTP, auch hineinziehen, auf Wunsch als Administrator), Tunnel zum Ein- und Ausschalten und gemerkte Befehle. Ein Befehl steht nach dem Klick nur da, los geht er erst mit Enter
- Schlüssel erstellen, einlesen und je Server wählen. Der geheime Teil liegt im Speicher aus P2
- Beim ersten Mal zeigt NyuOS den Fingerabdruck. Ändert er sich, wird gewarnt und nichts geschickt
- Über einen anderen Server hindurch verbinden (ProxyJump)
- Alte Listen einlesen: `.rdp`, `.rdg`, die `config` von OpenSSH, PuTTY, KiTTY, UwURDP und UwUSSH
- **Vorbild sind Minis eigene Programme UwURDP und UwUSSH**, die ohnehin zusammen sollen. Ihr Code steht unter GPL-3.0-only. Vor dem Übernehmen klären, ob Mini die Teile auch unter GPL-2.0-or-later freigibt, und fremde Beiträge und Bibliotheken darin einzeln prüfen. UwURDP nutzt IronRDP

**NyuOS fernsteuern lassen:**

- **RD2:** ab Werk aus. Anschalten in den Einstellungen unter System, dann verbindet sich jeder RDP-Client, auch `mstsc` von Windows und die Apps auf Handy und Tablet
- Ein anderer Benutzer bekommt seine eigene Sitzung. Wer am Gerät sitzt, arbeitet dabei weiter
- **Ist derselbe Benutzer dort schon angemeldet, wählt man (Mini, 31.12.2026):**
  - **Übernehmen:** Die Sitzung wandert mit allen offenen Programmen herüber, das Gerät dort ist gesperrt
  - **Gleichzeitig:** Dort bleibt alles an und zu sehen, beide steuern dieselbe Sitzung
- **Hat das Gerät mehrere Bildschirme, wählt man dazu:** „Passend“ (ein Bildschirm in der eigenen Größe, alle Fenster rücken darauf), „Einzeln“ (oben umschalten) oder „Alle“ (verkleinert nebeneinander). Beides lässt sich während der Verbindung ändern. Nach dem Trennen stehen die Fenster wieder wie vorher
- `mstsc` und andere fremde Programme kennen diese Wahl nicht. Für sie fragt NyuOS nach dem Anmelden im übertragenen Bild. In den Einstellungen lässt sich auch eine feste Antwort wählen
- Nur mit NLA und TLS, nur für ausgewählte Benutzer, ab Werk nur im eigenen Netz. Zu viele falsche Versuche sperren den Absender für eine Weile. Eine Anzeige in der Leiste zeigt, wer verbunden ist, ein Klick trennt
- Schnell bleibt es durch Übertragen nur der geänderten Teile, bei Video mit H.264 (hängt an 9.2a)
- **RD4, Hilfe geben:** jemanden einmalig zusehen oder steuern lassen, mit sichtbarem Rahmen und einer Rückfrage, bevor es losgeht. Kommt nach RD2. **Ohne Server dazwischen (Mini, 31.12.2026):**
  - **Im selben Netz** reicht ein kurzer Code, die PCs finden sich selbst
  - **Übers Internet** schickt man eine Einladung und bekommt eine Antwort zurück, über irgendeinen Chat. Darin stehen Adressen, Fingerabdruck und ein Geheimnis für dieses eine Mal. Ein kurzer Code allein reicht nicht, denn ohne Server kann ihn niemand auflösen
  - Versucht werden IPv6, eine Freigabe im Router (PCP, NAT-PMP, UPnP, nur nach Rückfrage und nur für die Dauer) und das Durchstoßen von beiden Seiten
  - **Ehrlich:** Das geht nicht an jedem Anschluss, vor allem wenn der Anbieter sich eine IPv4-Adresse unter vielen Kunden teilt und IPv6 fehlt. Dann sagt NyuOS das und schlägt ein VPN vor. Einen eigenen Server betreiben wir dafür nicht
- **Dieselbe Technik für Cove (Mini, 31.12.2026):** Auch die Bildschirme der VMs laufen darüber, mit einem direkten Kanal zwischen PC und VM statt übers Netz. So gehen dort Zwischenablage, Ton, Dateien und freie Größe auf dieselbe Weise. Vor und während der Installation bleibt das einfache Bild der VM

**Technik:** Microsoft beschreibt RDP offen ([MS-RDPBCGR] und die Erweiterungen). Vor dem Bauen prüfen, ob IronRDP (Rust) oder FreeRDP als Grundlage taugt, samt Lizenz und Sicherheitsverlauf. Der Kernel bleibt ohne fremden Code.

**Entwurf:** `entwuerfe/2026-12-31/verbindungen*.png` in NyuOS-Design, dort auch klickbar. Die Bildschirme gefallen Mini (31.12.2026, „das können wir dann so approven“), SSH kam danach dazu und wird noch gezeigt. Darin sind auch: einen schlafenden PC aufwecken, Verbindungen als Tabs, die man als eigenes Fenster herauszieht, „Was mitkommt“ je Verbindung, eine sichtbare Anzeige bei offenem Ordner, Mikrofon oder Kamera, und eine Warnung bei fremden `.rdp`-Dateien

**Reihenfolge:** RD1 zuerst, denn damit erreicht man vom NyuOS-Rechner aus alle anderen. Vorher ein Entwurf. **RD1 ist fertig, wenn** eine Stunde Arbeit auf einem echten Windows 11 läuft, mit Ton und Zwischenablage in beide Richtungen und zwei Bildschirmen. **RD2, wenn** sich `mstsc` von Windows 11 anmeldet und nach einem Abbruch dieselbe Sitzung wiederfindet.

### Keine Attrappen bei Windows-Funktionen (Mini, 30.12.2026)

Eine Funktion, die Erfolg meldet und nichts tut, führt Programme in die Irre. Spotify hing an `CoIncrementMTAUsage`, das nur so tat, als würde es zählen.

- Neue und geänderte Funktionen tun, was Windows tut, gemessen an echtem Windows
- Geht etwas noch nicht, kommt der passende Fehler zurück. Dann nimmt das Programm seinen Ersatzweg oder sagt, was fehlt
- Alle vorhandenen Attrappen werden aufgelistet und nach Schaden sortiert abgearbeitet, zuerst die, auf die Browser, .NET, Office und Spiele bauen

### Liste der Attrappen (Stand 30.12.2026)

Alle Bibliotheken einmal durchgesehen: 98 Stellen melden Erfolg und tun zu wenig, rund 1017 sagen ehrlich ab, rund 337 feste Antworten sind harmlos. Der Kernel und Funktionen, die nur einen Teil tun, sind noch nicht durchgesehen. Die Reihenfolge:

1. **Schnell:** `CoIncrementMTAUsage` (fertig auf einem Zweig). Fertig am 31.12.2026: `IsValidLocale`, `SetThreadDescription`, `MoveFileWithProgressW`, `Beep`, `_register_thread_local_exe_atexit_callback`, `SystemParametersInfo` für Animationen, `TrackMouseEvent` mit `TME_HOVER`, `_set_invalid_parameter_handler`, `_set_purecall_handler`
2. **Daten in Gefahr:** `ReplaceFileW` (in einem Schritt, mit Sicherung und Rechten), fertig am 31.12.2026
3. **Warten:** `CoWaitForMultipleHandles`. Fertig am 31.12.2026: `MsgWaitForMultipleObjectsEx`, `GetQueueStatus` und der ganze Vorrat an Threads (`CreateThreadpool` mit Gruppen, Vorrang und Dateien)
4. **Sprachen:** `GetLocaleInfo`, `GetDateFormat`, `GetTimeFormat`, `GetNumberFormat`, `GetCurrencyFormat` und `GetCalendarInfo` kennen 60 Sprachen mit Land, fertig am 31.12.2026. Andere Kalender als der gregorianische fehlen, und die Oberfläche selbst gibt es nur auf Deutsch
5. **Meldungen:** `SHChangeNotify`. Fertig am 31.12.2026: Tongeräte, Lautstärke und die eigene Tonsitzung (`IMMNotificationClient`, `IAudioEndpointVolumeCallback`, `IAudioSessionEvents`), `FlashWindow`, `CertControlStore`, `SHQueryUserNotificationState` (kennt Vollbild, noch nicht „gesperrt“ und „Nicht stören“)
6. **Fehler abfangen:** `_set_se_translator`, `signal`, fertig am 31.12.2026
7. **Zeichnen:** `GdipDrawImageRectRectI` mit Farbmatrix, `GdipCreateFontFamilyFromName`, fertig am 31.12.2026
8. `mouse_event` und `keybd_event` brauchen erst eine Entscheidung, welche Programme Eingaben nachahmen dürfen

Danach die großen ehrlichen Lücken: Direct3D und DXGI, Media Foundation, `SendInput` und Raw Input, `DwmSetWindowAttribute`, WebSockets in WinHTTP, `Cred*`, Eingabemethoden, Typbibliotheken.

### Controller (Wunsch vom 30.12.2026)

Anstecken oder koppeln, dann geht es, ohne Programm vom Hersteller. Fehlte bisher ganz.

| Gerät | Über Kabel | Drahtlos | Besonderes |
|---|---|---|---|
| Xbox 360, One, Series | eigene Sprache von Microsoft, kein HID | Bluetooth, Funkstick später | Vibration, auch in den Schultertasten |
| PlayStation: DualShock 4, DualSense | HID | Bluetooth | Touchpad, Licht, Bewegung. Die Tasten mit Widerstand am DualSense brauchen eigene Befehle |
| Nintendo Switch: Pro Controller, Joy-Cons | HID mit eigenem Start | Bluetooth | zwei Joy-Cons als einer oder einzeln, Bewegung. Switch-2-Controller vorher prüfen |
| Wii-Fernbedienung, dazu Nunchuk und Classic Controller | nur mit Adapter | Bluetooth | Bewegung. Zeigen braucht eine Sensorleiste, zwei Lichtpunkte reichen |
| Andere Controller, Lenkräder, Joysticks, Arcade-Sticks | HID | je nach Gerät | erkannt an der Beschreibung des Geräts, Tasten lassen sich zuordnen |

- **SP1 Lesen:** über USB zuerst Xbox, DualSense und alles mit normalem HID. Bluetooth kommt mit 6.12
- **SP2 Für Programme:** XInput (`xinput1_4`, `1_3`, `9_1_0`), DirectInput (`dinput8`), Raw Input und `Windows.Gaming.Input`. Viele Spiele kennen nur Xbox, darum meldet NyuOS andere dort auf Wunsch als Xbox-Controller. Spiele, die PlayStation-Tasten selbst können, sehen den echten. Nie beides zugleich, sonst zählt jeder Druck doppelt
- **SP3 Einstellungen, Spiele, Controller:** Bild des Geräts, das jeden Druck zeigt, dazu Akku, Vibration testen, tote Zone, Tasten umlegen, je Spiel ein Profil, Reihenfolge der Spieler
- **SP4 NyuOS mit dem Controller bedienen:** Startmenü, Bildschirmtastatur und Kontrollzentrum, abschaltbar. In Spielen gehört der Controller allein dem Spiel
- **Zuordnungen:** Die Liste [SDL_GameControllerDB](https://github.com/mdqinc/SDL_GameControllerDB) kennt sehr viele Geräte. Sie steht unter der Zlib-Lizenz und darf mitgeliefert werden
- Geräte zum Testen: noch offen

### Fotos: Mediathek und Abgleich (Wunsch vom 26.12.2026)

Eine eingebaute App „Fotos“ für alle Bilder, egal ob sie auf dem PC, auf einem Netzlaufwerk, bei Immich, bei Synology Photos, in iCloud Fotos oder bei einem anderen Dienst liegen, mit automatischem Abgleich. Entwurf: `uebergabe/entwuerfe/fotos.png`, freigegeben am 26.12.2026 samt der Voreinstellung „Sichern“. P1 ist gebaut bis auf HEIC, die Heimat der App ist [NyuPhotos](https://github.com/MinifyX/NyuPhotos) (`mediathek` rechnet und zeichnet, `fotos` ist das Programm). `os/mediathek` und `os/windows/fotos` sind ein älterer Stand ohne WebP, AVIF und TIFF und werden dadurch ersetzt, kein Dienst ist selbst ausprobiert. Das Fenster zum Ansehen ist dasselbe wie im Abschnitt darüber, dazu kommt die Mediathek.

**Was je Dienst geht (nachgelesen am 26.12.2026):**

| Dienst | Weg | Offiziell? | Lesen | Hochladen | Löschen abgleichen | Schritt |
|---|---|---|---|---|---|---|
| Dieser PC, USB, andere Laufwerke | Ordner | ja | ja | ja | ja | P1 |
| Netzlaufwerk (NAS, Router, anderer PC) | SMB, später NFS und SFTP | ja | ja | ja | ja, mit eigenem Papierkorb | P2, Löschen P3 |
| Immich | [beschriebene Schnittstelle](https://api.immich.app/endpoints) | ja | ja | ja | ja, Papierkorb von Immich | P2, Löschen P3 |
| Nextcloud | [WebDAV](https://docs.nextcloud.com/server/stable/developer_manual/client_apis/WebDAV/index.html) samt [Papierkorb](https://docs.nextcloud.com/server/stable/developer_manual/client_apis/WebDAV/trashbin.html) | ja | ja | ja | ja | P2, Löschen P3 |
| PhotoPrism und andere mit WebDAV | WebDAV | ja | ja | ja | nur mit eigenem Papierkorb | P2, Löschen P3 |
| Synology Photos | die Ordner dahinter über SMB | ja, aber nur Dateien | ja | ja | ja, mit eigenem Papierkorb | P2, Löschen P3 |
| Synology Photos, Alben und Personen | Schnittstelle der App | **nein**, nur [von anderen beschrieben](https://github.com/zeichensatz/SynologyPhotosAPI) | ja | ja | nicht vorgesehen | P5, abschaltbar |
| iCloud Fotos | NyuOS-App auf dem iPhone, [PhotoKit](https://developer.apple.com/documentation/photokit) | ja | ja | ja, mit Rückfrage am iPhone | nur mit Rückfrage am iPhone | P4 |
| iCloud Fotos | Apples Programm [iCloud für Windows](https://support.apple.com/guide/icloud-windows/icw9f0ba665f/icloud), NyuOS liest dessen Ordner | ja | ja | ja | ja, über den Ordner | P6 |
| iCloud Fotos ohne Apples Programm | Webseite nachahmen | **nein, wird nicht gebaut** | | | | |
| OneDrive | [Microsoft Graph](https://learn.microsoft.com/graph/api/driveitem-delta) | ja, NyuOS muss als App angemeldet sein | ja | ja | ja, Löschungen werden gemeldet | P5 |
| Google Fotos | Auswahlfenster von Google | ja, aber nur einzeln Ausgewähltes | nur Auswahl | nur eigene Kopien | nein | P5 |
| Ente | quelloffen, Ende zu Ende verschlüsselt | Schnittstelle für andere Programme nicht geprüft | | | | später |
| Amazon Fotos | keine offizielle Schnittstelle gefunden | nein | | | | nicht geplant |

**iCloud Fotos, ganz offen:**

- **Selbst anmelden kann sich NyuOS nicht sauber.** Apple bietet dafür nichts an. Programme wie [icloudpd](https://github.com/icloud-photos-downloader/icloud_photos_downloader) tun so, als wären sie die Webseite. Apples [Bedingungen](https://www.apple.com/legal/internet-services/icloud/) verbieten automatisierte Zugriffe und erlauben, Konten zu sperren. Dazu will icloudpd das Kennwort des Apple-Kontos, braucht [etwa alle zwei Monate eine neue Anmeldung](https://icloud-photos-downloader.github.io/icloud_photos_downloader/authentication.html), mit erweitertem Datenschutz eine Freigabe am Gerät, und ging nach einer Änderung bei Apple erst mit [einer Reparatur vom Mai 2026](https://github.com/icloud-photos-downloader/icloud_photos_downloader/releases) wieder. Das baut NyuOS nicht ein
- **Der offizielle Weg ohne Apples Programm führt über das iPhone.** Die NyuOS-App bekommt Zugriff auf die Fotos, das iPhone holt fehlende Originale selbst aus iCloud. Seit iOS 26.1 laufen solche Uploads [auch im Hintergrund](https://developer.apple.com/documentation/photokit/uploading-asset-resources-in-the-background), auch für Bilder, die [nur noch in iCloud liegen](https://origin-devforums.apple.com/forums/thread/819034). Den Zeitpunkt bestimmt das iPhone, „sofort“ kann NyuOS nicht versprechen. Die Adresse des Servers steht dabei laut Apple fest in der App, der eigene PC hat aber keine feste. Ob es trotzdem geht, klärt ein Versuch vor P4, sicher ist nur der Weg bei offener App
- **Vor P4 zu messen:** Apple verlangt für den Hintergrund eine in der App fest eingetragene Adresse des Servers. Ob ein PC im Heimnetz so erreichbar ist, geht aus der Anleitung nicht hervor. Klappt es nicht, überträgt die App nur, solange sie offen ist. Ein Umweg über einen Server von uns kommt nicht in Frage
- **In Richtung iCloud fragt das iPhone** bei [jeder Änderung durch eine App](https://developer.apple.com/documentation/photokit/requesting-changes-to-the-photo-library) nach. NyuOS sammelt Änderungen deshalb und schickt sie zusammen
- **Bis dahin:** Die iPhone-Apps von Immich und Synology laden Fotos vom iPhone auf den eigenen Server, NyuOS liest sie ab P2 dort. Einmal komplett umziehen geht mit [Apples Übertragung](https://support.apple.com/118257), die aber nur zu Google Fotos führt
- **Bester Weg am PC: Apples eigenes Programm (Idee von Mini, 26.12.2026, Schritt P6).** „iCloud für Windows“ läuft unverändert unter NyuOS, wie jedes andere Windows-Programm. Man meldet sich nur dort an. Es legt die Fotos in [`Bilder\iCloud Photos\Photos`](https://support.apple.com/en-gb/guide/icloud-windows/icw9f0ba665f/icloud) ab, „Fotos“ behandelt diesen Ordner als Quelle. Abgleichen, Löschen und erweiterter Datenschutz ([ab Fassung 14.1](https://support.apple.com/102595)) sind damit Apples Sache
  - **Nicht einbauen, nicht nachbauen:** Apples [Lizenz](https://www.apple.com/legal/sla/docs/iCloudWindowsMS.pdf) verbietet Weitergeben und Zerlegen, Abschnitt 7 auch. NyuOS hilft beim Einrichten, das Programm holt sich jeder selbst
  - **Haken 1, die Quelle:** Apple bietet es nur noch im Microsoft Store an, und die Lizenz spricht von einem Exemplar aus dem Store mit eigenem Microsoft-Konto. Einen Store hat NyuOS nicht. Ob und wie man es sauber bekommt, ist vor P6 zu klären
  - **Haken 2, was NyuOS fehlt:** MSIX, WinRT und Cloud-Dateien (`cldapi.dll`, Platzhalter, die erst beim Öffnen laden), dazu [Windows-Medienfunktionen](https://support.apple.com/102361). Cloud-Dateien nützen auch OneDrive und Dropbox. Selbst ausprobiert ist nichts
  - **Früher Versuch:** Fassung 7.21 von 2020 war die [letzte mit gewöhnlichem Installer](https://theapplewiki.com/wiki/ICloud_for_Windows) und hatte [einfache Ordner](https://support.apple.com/en-us/guide/icloud-windows/icw864162159/icloud) zum Herunterladen und Hochladen. Apple verteilt sie nicht mehr, ob die Anmeldung noch geht, ist offen, erweiterter Datenschutz geht damit nicht. Nur zum Ausprobieren, nicht zum Empfehlen
  - **Löschen:** In neuen Fassungen löscht ein gelöschtes Bild im Ordner es [auf allen Geräten, 30 Tage lang wiederherstellbar](https://support.apple.com/en-gb/guide/icloud-windows/icw5c1e2d1a7/icloud). „Fotos“ steht deshalb auch hier auf „Sichern“ und fasst nichts Vorhandenes an. Ist das Programm zu, abgemeldet oder weg, gilt nichts als gelöscht
- **Der Weg über das iPhone (P4) bleibt** für alle, die Apples Programm nicht wollen, und falls es unter NyuOS nicht läuft

**Weitere Funde:**

- **Immich:** Die Schnittstelle ist in Teilen als stabil gekennzeichnet, darunter Hochladen, Prüfsummen (SHA-1), Papierkorb und der Strom aller Änderungen. Dieser Strom nimmt laut [einem anderen Programm](https://github.com/Dreaming-Codes/immich-cloud-media/pull/19) seit Fassung 3 keine API-Schlüssel an, nur eine richtige Anmeldung. Für „Nur ansehen“ und „Sichern“ genügt deshalb ein Schlüssel ohne Recht zum Löschen, erst „Abgleichen“ braucht eine Anmeldung, von der NyuOS nur das Sitzungszeichen behält. Immich liefert fertige Vorschaubilder und findet Personen, Orte und Text selbst, das kann NyuOS übernehmen. Den Ordner von Immich fasst es nie direkt an
- **Synology:** Die Ordner heißen nach unserem Stand `home/Photos` und `photo`, am Gerät nachprüfen. Neue Dateien dort liest das NAS ein, [nicht immer zuverlässig](https://www.synoforum.com/threads/a-folder-under-user-home-photos-is-not-being-indexed.10201/). Die inoffizielle Schnittstelle meldet manches als erledigt, [ohne etwas getan zu haben](https://github.com/castorfou/google-to-synology-photos/issues/12), deshalb liest NyuOS nach jedem Schritt nach und löscht darüber nie
- **Google Fotos:** Seit dem [31. März 2025](https://developers.google.com/photos/support/updates) sehen fremde Programme nur noch, was sie selbst hochgeladen haben. Ein Abgleich ist damit nicht möglich, für niemanden

**Automatisch abgleichen (Wunsch vom 26.12.2026):** Der PC ist die Mitte. Jede Quelle ist einzeln mit ihm verbunden und hat eine von drei Arten:

| Art | Was von selbst passiert | Gelöscht wird |
|---|---|---|
| Nur ansehen | nichts, NyuOS zeigt nur | nie |
| Sichern (Voreinstellung) | Neues vom PC geht zur Quelle | dort nie |
| Abgleichen | Neues, Alben, Favoriten und Bearbeitungen in beide Richtungen | auf beiden Seiten, über den Papierkorb |

Handys sind umgekehrt: Dort heißt „Sichern“ vom Handy auf den PC. Auf Wunsch holt jede Art die Originale auf den PC, sonst liegen dort nur Vorschaubilder.

**Damit nie ein Bild verloren geht:**

1. **Fehlen ist nicht gelöscht.** Eine Löschung zählt nur, wenn der Dienst sie ausdrücklich meldet. Netzlaufwerke melden nichts: Dort muss die ganze Liste fehlerfrei gelesen sein, die Kennung der Mediathek im Ordner liegen und das Bild in zwei Durchgängen mit mindestens einer Stunde Abstand fehlen. NAS aus, leerer Ordner, fremde Platte oder abgelaufene Anmeldung lösen nie etwas aus
2. **Immer erst Papierkorb, 30 Tage, auf beiden Seiten.** Hat die Quelle keinen, verschiebt NyuOS in einen eigenen Ordner, den der Dienst nicht einliest. Geht auch das nicht, wird dort nicht gelöscht. Hat der Dienst einen eigenen mit kürzerer Frist, sagt die App das. Endgültiges Löschen gleicht NyuOS nie ab
3. **Bremse:** Fehlen auf einmal mehr als 50 Bilder oder mehr als ein Zehntel (ab 10 Bildern), hält der Abgleich dieser Quelle an und fragt. Vorausgewählt ist „Fotos behalten“. Viele kleine Löschungen innerhalb eines Tages zählen zusammen. Vorbild ist die Grenze von [rclone](https://rclone.org/bisync/), die dort erst bei der Hälfte liegt
4. **Löschungen wandern nicht weiter.** Was bei einem Dienst gelöscht wurde, löscht NyuOS höchstens auf dem PC, nie von selbst bei einem dritten. Eine Quelle auf „Sichern“ bleibt immer vollständig
5. **Die letzte Kopie bleibt.** „Platz schaffen“ entfernt ein Original vom PC nur, wenn es bei der Quelle geprüft vollständig liegt: mit Prüfsumme des Dienstes, sonst durch Zurücklesen
6. **Bearbeiten ändert nie das Original.** Es steht als Rezept daneben. Dienste, die das nicht verstehen, bekommen auf Wunsch eine zweite, fertige Fassung

**Platz schaffen (Wunsch vom 26.12.2026, Schritt P2):** Ein Klick löscht auf diesem PC die Originale, die schon bei Immich, auf dem NAS oder bei einer anderen Quelle liegen. Dort bleiben sie. In der Mediathek bleiben die Fotos mit Vorschaubild sichtbar, eine kleine Wolke zeigt, dass das Original nur noch dort liegt. Beim Öffnen holt NyuOS es, auf Wunsch auch alle zurück. Vorbild ist [„Free Up Space“ in der Immich-App](https://docs.immich.app/features/mobile-app).

- **Es ist kein Löschen im Sinne des Abgleichs.** Das Verzeichnis merkt sich zuerst „nur noch dort“, erst danach verschwindet die Datei. Auch eine Quelle auf „Abgleichen“ erfährt davon nichts. Der Befehl hat gar keinen Weg, bei einer Quelle zu löschen
- **Geprüft wird unmittelbar davor, nicht nach altem Stand.** Die Quelle muss antworten, das Bild dort vollständig sein und nicht im Papierkorb liegen. Immich nennt die Prüfsumme (SHA-1) des Originals, vom Netzlaufwerk liest NyuOS die Datei zurück. Die Datei hier wird dafür frisch gelesen. Passt etwas nicht, bleibt sie, und das Fenster sagt, wie viele warum bleiben
- **Zählt nicht als zweiter Ort:** eine andere Stelle auf derselben Festplatte, auch ein Immich, das auf diesem PC läuft, ein Wechselmedium, Google Fotos und alles, was ein Dienst nur verkleinert speichert
- **iCloud über Apples Programm (P6) ist ausgenommen.** Wer dort im Ordner löscht, löscht in iCloud auf allen Geräten. NyuOS fasst den Ordner nicht an, Platz gibt dort nur Apples Programm frei. Liegt dasselbe Bild zusätzlich bei Immich, ändert das daran nichts
- **Kein Papierkorb,** sonst würde kein Platz frei. Das Original ist ja geprüft woanders, zurück kommt es von dort. Das Fenster sagt vorher, wo es bleibt
- **Ab Werk bleiben** die letzten 30 Tage und Favoriten auf dem PC, beides abschaltbar. Foto und Film eines bewegten iPhone-Bildes sowie Rohbild und JPEG gehen nur zusammen. Rezepte von Bearbeitungen bleiben immer
- **„Originale auf diesem PC“** holt so entfernte Bilder nicht von selbst wieder, sonst wäre der Platz gleich wieder weg
- **Liegt ein Bild nur noch an einem Ort,** steht das am Bild. Wer es dann in „Fotos“ löscht, liest vorher, dass es die letzte Kopie ist. Löscht jemand es direkt bei Immich, hilft nur noch dessen Papierkorb
- **Von selbst, wenn der Platz knapp wird:** ab Werk aus. Es gelten dieselben Regeln und die Grenzen der Warnung bei wenig Platz, deren Mitteilung auch hierher führt, wenn sich genug frei machen lässt
- **Ein kaputtes Bild hält den Rest nicht auf.** In der Immich-App [kann genau das passieren](https://github.com/immich-app/immich/issues/26126). NyuOS lässt es aus und nennt es am Ende
- **Fertig, wenn** ein Test mit nachgebauter Gegenstelle zeigt: Bei Abbruch an jeder Stelle, falscher Prüfsumme, Bild im Papierkorb, Quelle mittendrin weg und während des Klicks geänderter Datei geht kein Original verloren, und die Gegenstelle bekommt nie einen Löschbefehl

**Suche mit Mello (Wunsch vom 26.12.2026, Schritt P2):** „Mama am Strand, letzten Sommer“ statt Filter zusammenklicken.

- **Mello übersetzt nur den Satz in Filter:** Person, Ort, Zeit, Quelle, Art und Bildinhalt. Gesucht wird danach in der App. Die Filter stehen sichtbar unter dem Suchfeld und lassen sich einzeln ändern, so sieht man auch, wenn sie etwas falsch versteht
- **Sie bekommt dafür keine Bilder,** auch keine Namen, Orte oder Treffer aus der Mediathek. Namen löst die App selbst auf. Nur der getippte Satz geht an die Verbindung, die für Mello eingestellt ist, eigener Server oder Anbieter, und das steht dabei
- **Bildinhalt** („Strand“, „roter Schal“) kommt von der Quelle, bei Immich über deren [Suche nach Inhalt](https://v1.128.0.archive.immich.app/docs/api/search-smart), die sich auch auf Personen eingrenzen lässt. Kann eine Quelle das nicht, findet die Suche dort nach Datum, Ort, Album, Name und mit O2 nach Text im Bild, und sagt das
- **Ohne Mello** geht die gewöhnliche Suche genauso, einfache Dinge wie „August 2025“ brauchen kein Modell. Mello ist ab Werk aus, sucht nur in freigegebenen Quellen und Alben, löscht und ändert nichts
- **Einzelne Bilder erklären** kann sie auf Wunsch auch. Dann geht genau dieses Bild an das Modell, bei einem Anbieter im Internet erst nach Rückfrage

**Personen (Wunsch vom 26.12.2026):** Was das System dahinter erkannt hat, zeigt „Fotos“ unter „Personen“.

| Quelle | Personen | Stand |
|---|---|---|
| Immich | ja, mit Namen und Gesichtsbild über die [beschriebene Schnittstelle](https://immich.app/docs/api/search-person), das Leserecht dafür ist einzeln | P2 |
| iCloud Fotos | **nein.** Apple gibt anderen Programmen die erkannten Personen nicht heraus: In der [Liste der Sammlungen](https://developer.apple.com/documentation/photos/phassetcollectionsubtype) für iPhone-Apps fehlen sie, und über Apples Windows-Programm kommen nur die Bilddateien an | nur mit eigener Erkennung |
| Synology Photos | nur über die inoffizielle Schnittstelle | P5, abschaltbar |
| Nextcloud | hängt an Zusatz-Apps auf dem Server, nicht geprüft | offen |
| Offene Schnittstelle (unten) | ja, wenn der Server es anbietet | P8 |
| PC, NAS, iCloud und alles ohne eigene Erkennung | eigene Erkennung auf dem PC | nach 10.3, ab Werk aus |

- **Dieselbe Person bei zwei Quellen** führt NyuOS nur nach Bestätigung zusammen. Gleicher Name allein genügt nicht
- **Namen** kommen zuerst nur von der Quelle. Umbenennen in „Fotos“ gilt erst einmal nur hier
- **Eigene Erkennung:** Das Modell, das Immich benutzt, ist [nicht für kommerzielle Nutzung frei](https://github.com/deepinsight/insightface) und kommt deshalb nicht mit. [SFace](https://github.com/opencv/opencv_zoo/blob/main/models/face_recognition_sface/README.md) steht unter Apache 2.0, wie gut es ist, muss ein Versuch zeigen. Gesichtsdaten bleiben verschlossen auf dem PC, gehen nie an Mello oder eine Quelle und verschwinden beim Abschalten

**Bilder aus „Fotos“ auswählen (Wunsch vom 26.12.2026, Schritt P9):** Fragt ein Programm nach einem Bild, zeigt das Fenster „Öffnen“ auch die Mediathek, samt Bildern, die nur bei Immich liegen. Die werden beim Auswählen kurz geholt. Entwurf: `uebergabe/entwuerfe/bilder-auswahl.png`, freigegeben am 26.12.2026.

- **Ohne Zutun der Programme:** `GetOpenFileName` und `IFileOpenDialog` kommen in NyuOS beide aus unserer `comdlg32`. „Fotos“ steht dort oben links, sobald der Filter des Programms Bilder zulässt. Das Programm bekommt den Pfad einer gewöhnlichen Datei. Programme mit eigenem Auswahlfenster haben davon nichts
- **Das Programm sieht nur die Auswahl:** Heute läuft der Dialog im Prozess des Programms. Mediathek, Vorschaubilder und die Anmeldung bei Immich dürfen dort nie hinein. Den Teil „Fotos“ zeichnet deshalb ein eigener Prozess, und zurück kommen nur die gewählten Bilder. Für KI-Agenten und Programme in der Sandbox gilt dasselbe
- **Kopien:** Geholt wird das Original in einen Ordner je Benutzer, nach 7 Tagen löscht NyuOS es. Ändert ein Programm die Kopie, bleibt das Bild bei Immich, wie es ist, und eine geänderte Kopie löscht NyuOS nicht von selbst. Merkt sich ein Programm nur den Pfad, fände es das Bild danach nicht mehr. Sauber löst das erst eine Datei, die sich beim Öffnen wieder füllt (Cloud-Dateien, die P6 ohnehin braucht)
- **Format:** Kann das Programm laut Filter kein HEIC, WebP oder AVIF, bekommt es ein JPEG. HEIC wartet auf die Klärung unten
- **Fehlt noch:** mehrere Dateien auf einmal im Dialog, und die Verbindung zu Immich aus P2
- **Unter normalem Windows** gehört der Dialog Microsoft. „Fotos“ kann sich dort mit der [Cloud Files API](https://learn.microsoft.com/windows/win32/cfapi/build-a-cloud-file-sync-engine) (ab Windows 10 1709) als eigener Ort im Explorer anmelden, wie OneDrive. Die Bilder erscheinen dann auch in den Dateidialogen und laden beim Öffnen. Eine Zeitleiste gibt es darin nicht, nur Ordner nach Jahr, Monat und Album. Kommt frühestens nach P7, ausprobiert ist es nicht

**Offene Schnittstelle (Wunsch vom 26.12.2026, Schritt P8):** Andere Systeme bauen einen beschriebenen Endpunkt ein, danach verbindet sich „Fotos“ direkt damit, ohne dass wir je System etwas bauen. Einen verbreiteten Standard dafür haben wir nicht gefunden.

- **Einfach zu bauen:** gewöhnliches HTTPS mit JSON, Beschreibung als OpenAPI. Gefunden wird der Server über seine Adresse (`/.well-known/nyu-photos`) und im Heimnetz von selbst (mDNS). Der Name ist ein Vorschlag
- **Pflicht ist wenig:** sagen, was man kann, Bilder seitenweise auflisten, Original und Vorschaubild liefern, Prüfsumme (SHA-256) nennen. Damit geht „Nur ansehen“
- **Alles andere sagt der Server an:** Hochladen (fortsetzbar), Alben, Favoriten, Papierkorb, Änderungen seit dem letzten Mal, Personen, Suche nach Inhalt. Was fehlt, blendet „Fotos“ aus
- **Unsere Regeln gegen Bildverlust gelten auch hier:** „Abgleichen“ gibt es nur bei Servern mit Papierkorb und ausdrücklich gemeldeten Löschungen, „Platz schaffen“ nur mit Prüfsumme des Originals. Jede Mediathek hat eine feste Kennung. Ist der Stand beim Server zu alt, liest „Fotos“ alles neu und löscht nichts
- **Anmelden** über die Seite des Servers im Browser (OAuth 2 mit PKCE) oder mit einem Schlüssel, Rechte getrennt nach Lesen, Schreiben und Löschen. Kein fremder Code läuft in der App, eine Quelle ist nur eine Adresse
- **Für Entwickler dabei:** Anleitung auf nyuos.de, ein kleiner Beispielserver und ein Prüfprogramm, das einen Server durchtestet und in Worten sagt, was nicht stimmt. Beschreibung und Beispiel unter einer freien Lizenz ohne Bedingungen (Vorschlag: MIT), damit auch andere Apps und geschlossene Systeme sie nutzen können
- **Wer nichts ändern kann,** stellt ein kleines Übersetzerprogramm davor. Immich und Nextcloud sprechen wir weiter direkt an
- **Fassungen:** Unbekannte Felder werden übergangen, unverträgliche Änderungen bekommen eine neue Nummer, die alte bleibt mindestens ein Jahr

**Fotos für Windows (Wunsch vom 26.12.2026, Schritt P7):** dieselbe App, auch ohne NyuOS, kostenlos und quelloffen, für Windows 10 und 11.

- **Machbar, weil unsere Programme schon Windows-Programme sind** und ihre Fenster über `user32` und `gdi32` zeichnen. Manche rufen aber Dinge auf, die es nur in NyuOS gibt. „Fotos“ hält das in einer dünnen Schicht getrennt, von P1 an, und wird bei jedem Schritt auch auf echtem Windows getestet
- **Windows bringt manches mit, was NyuOS noch fehlt:** Netzlaufwerke, Speicher für Zugangsdaten, Video. HEIC geht, wenn die Erweiterung von Microsoft da ist. **iCloud über Apples Programm** läuft dort ohnehin, dieser Weg lässt sich also auf Windows lange vor P6 bauen und prüfen
- **Mello** gibt es in dieser App nur für die Suche. Eigenen Server oder Anbieter trägt man dort selbst ein, der Schlüssel liegt im Anmeldespeicher von Windows
- **Nicht dabei** ist, was am System hängt: Handy-App, Teilen und Texterkennung kommen dort erst, wenn sie auch unter Windows laufen
- **Name, Unterschrift, Updates und öffentlicher Quelltext:** gilt für alle Apps, siehe „Unsere Apps auch für Windows“ in Abschnitt 11
- **Reihenfolge:** erst Mini, dann eine Testfassung für wenige, dann alle. „Abgleichen“ kommt auch unter Windows erst mit P3

**Konflikte:**

| Fall | Was NyuOS tut |
|---|---|
| Auf beiden Seiten bearbeitet | behält beide Fassungen sofort, ohne zu warten. Das Fenster dazu öffnet nur, wer eine davon loswerden will |
| Hier gelöscht, dort bearbeitet | das Bild bleibt, die Bearbeitung gewinnt |
| Titel, Favorit, Alben auf beiden Seiten geändert | jede Angabe für sich zusammenführen, bei derselben Angabe gilt die neuere, die alte bleibt im Verlauf |
| Gleicher Name, anderes Bild | beide bleiben, das zweite bekommt eine Nummer |
| Gleiches Bild an mehreren Orten | einmal anzeigen, erkannt an der Prüfsumme des Inhalts, nie am Namen |
| Fast gleiches Bild (HEIC und daraus erzeugtes JPEG) | nur vorschlagen, nie von selbst entfernen |
| Uhren gehen verschieden | entschieden wird nach dem letzten gemeinsamen Stand, die Uhrzeit zählt nur bei Titel und Ähnlichem |

- **Abbruch mittendrin:** Jede Datei kommt unter einem vorläufigen Namen an, wird geprüft und dann umbenannt. Vor jedem Schritt steht er in einem Protokoll, nach einem Absturz macht der Abgleich dort weiter
- **Beim ersten Verbinden** wird nur zusammengeführt, nie gelöscht. Vorher steht da, wie viel wohin geht
- **Neu aufgesetzter Server:** Kennt NyuOS die Kennung der Gegenseite nicht mehr, beginnt es wie beim ersten Verbinden
- **Rücksicht:** nur in gewählten Netzen, im Akkubetrieb sparsam, im Spielmodus angehalten
- **Abgleich ist keine Sicherung.** Das sagt die App auch, und rät zu einer Quelle auf „Sichern“

**Was NyuOS noch fehlt:**

| Fehlt | Wofür | Kommt mit |
|---|---|---|
| Verzeichnis der Mediathek, Aufnahmedaten (EXIF), Vorschaubilder auf Vorrat | alles | P1 |
| HEIC und Rohbilder. PNG, JPEG, WebP, AVIF und TIFF gehen in NyuPhotos | iPhone-Fotos sind meist HEIC | HEIC wartet auf die Klärung unten |
| Farbprofile (Display P3), HDR | Farben von Handyfotos stimmen sonst nicht ganz | einfache Umrechnung in P1, voll mit F1 |
| Netzlaufwerke (SMB 3 mit Signatur und Verschlüsselung) | NAS, Synology | gebaut am 30.12.2026, `os/smb`. An einem echten NAS noch nicht geprüft |
| Gerätesuche (mDNS) | NAS und Immich finden | D1 |
| Speicher für Zugangsdaten (`CredWrite` und die Seite dazu) | Anmeldungen, auch für „Dateien“ | P2. Der Unterbau ist da: `CryptProtectData` mit eigenem Schlüssel je Konto |
| Eigenes Zertifikat eines Heimservers bestätigen | Immich zuhause läuft oft ohne oder mit selbst ausgestelltem Zertifikat | P2, einmal bestätigen und merken |
| Video und Ton | Videos, bewegte iPhone-Bilder (Foto und kurzer Film) | 6.9. Bis dahin werden sie gesichert und als Vorschaubild gezeigt |
| Dateisystem ohne die 4-GB-Grenze von FAT32, das einen Stromausfall übersteht | lange Videos, Abgleich in beide Richtungen | 8.2 |
| Personen und Dinge auf dem PC erkennen | Suche ohne Server | nach 10.3, bis dahin nur, was die Quelle schon weiß (siehe „Personen“) |

- **HEIC:** Der Inhalt ist mit H.265 gepackt, dafür verlangen [Patentinhaber Gebühren auf Software](https://accessadvance.com/topic-what-do-we-license/), ob auch für reine Bilder, steht dort nicht. Es gilt die Entscheidung vom 25.12.2026: zuerst die Grafikkarte, sonst FFmpeg, und vor der Weitergabe klären. Bilder von Immich zeigt NyuOS auch ohne, mit dessen Vorschaubildern
- **Rohbilder:** zuerst das eingebettete JPEG, später [LibRaw](https://github.com/LibRaw/LibRaw)

**Schutz:**

- Bilder entpackt ein Prozess ohne Rechte. Der Abgleich läuft in einem eigenen Container, der nur die Mediathek und die Adressen der gewählten Quellen erreicht
- Je Dienst nur die nötigen Rechte. Wer „Nur ansehen“ oder „Sichern“ wählt, gibt NyuOS kein Recht zum Löschen, soweit der Dienst das trennt (Immich kann es)
- Zugangsdaten liegen mit dem Schutzschlüssel des Kontos verschlossen, kein Programm und kein Agent bekommt sie zu sehen
- Unverschlüsselte Adressen nur in privaten Netzen und mit Hinweis
- Aufnahmeorte bleiben beim Teilen ab Werk weg, Gesichter werden nur auf dem PC oder dem eigenen Server erkannt

**Mit anderen Teilen des Systems:**

- **Dateien:** NAS und Zugangsdaten sind dieselben wie auf der Startseite, einmal verbinden genügt
- **Texterkennung** (eigener Entwurf): Text in Fotos landet im selben Suchindex, die App liest nicht doppelt
- **Teilen:** „Teilen“ öffnet das Fenster aus D1, Empfangenes lässt sich gleich in die Mediathek legen
- **Mello:** siehe „Suche mit Mello“
- **Home Server** (Abschnitt 18): spricht später dieselben Regeln

**Fertig ist jeder Schritt, wenn** ein Test mit nachgebauter Gegenstelle ihn besteht. Für P3 heißt das: Verbindung und Strom an jeder Stelle gekappt, leerer Ordner, vertauschte Platte, neu aufgesetzter Server, falsche Uhr, dazu zehntausend zufällige Folgen von Änderungen auf beiden Seiten. Danach muss jedes Bild noch da sein, in der Mediathek oder im Papierkorb.

### Standardordner für Spiele (Wunsch vom 26.12.2026)

Einmal festlegen, wohin neue Spiele kommen, und jeder Launcher hält sich daran, ohne Umweg über seine Einstellungen. Entwurf: `uebergabe/entwuerfe/spieleordner.png`, freigegeben am 26.12.2026. Gebaut ist nichts.

**Was die Launcher heute tun:** Windows hat dafür keinen gemeinsamen Schalter. Die Fundstellen stammen aus offenem Code anderer Projekte, nicht aus Angaben der Hersteller. Selbst geprüft ist nur Steam, und nur lesend auf einem Windows-PC mit einer einzigen Bibliothek. Vor dem Bau jede Zeile am echten Programm nachprüfen.

| Launcher | Wo der Ordner steht | Weg in NyuOS |
|---|---|---|
| Steam | Bibliotheken in `libraryfolders.vdf`. Welche davon Standard ist, steht je Steam-Konto in `userdata\<Konto>\config\localconfig.vdf` als `LastInstallFolderIndex`. Fehlt der Wert, gilt der Ordner von Steam selbst | frisch installiert: umleiten. Sind schon Spiele da: Bibliothek eintragen |
| Epic Games | `%LOCALAPPDATA%\EpicGamesLauncher\Saved\Config\Windows\GameUserSettings.ini` (auch unter `WindowsEditor` gesehen), Abschnitt `[Launcher]`, `DefaultAppInstallLocation` | eintragen |
| EA app | `%ProgramData%\EA Desktop\machine.ini`, `machine.downloadinplacedir`, je Konto `user.downloadinplacedir` in `%LOCALAPPDATA%\Electronic Arts\EA Desktop\user_*.ini` | eintragen |
| Ubisoft Connect | `%LOCALAPPDATA%\Ubisoft Game Launcher\settings.yaml`, `misc: game_installation_path` | eintragen |
| GOG Galaxy | `%ProgramData%\GOG.com\Galaxy\config.json`, `libraryPath` | eintragen |
| Battle.net | `%APPDATA%\Battle.net\Battle.net.config`, `Client.Install.DefaultInstallPath` | eintragen |
| Riot Client | keine gemeinsame Vorgabe gefunden, der Pfad steht je Spiel in `%ProgramData%\Riot Games\Metadata` | nichts tun, der Client fragt selbst |
| Xbox | nutzt den Speicherort von Windows für neue Apps und eigene Paketdienste | erst mit MSIX und nur, wenn die App überhaupt läuft |
| Unbekannte | unbekannt | nach dem ersten Spiel Umleiten anbieten |

**Zwei Wege:**

- **Eintragen:** NyuOS schreibt den Ordner in die Datei des Launchers. Nur wenn er zu ist, sonst überschreibt er sie beim Beenden. Es ändert genau den einen Wert, legt vorher eine Sicherung an und liest danach nach. Versteht es die Datei nicht, lässt es sie in Ruhe und sagt das. In denselben Dateien stehen bei manchen Launchern Anmeldedaten, sie kommen deshalb nie in Protokolle.
- **Umleiten:** Der Ordner des Launchers bleibt als Pfad bestehen und führt auf das andere Laufwerk, wie bei „System und Daten auf getrennten Datenträgern“ (Abschnitt 15).
  - Bei Steam ist das `steamapps`, und zwar vor dem ersten Start. Eintragen allein genügt dort nicht: Der Standard gilt je Steam-Konto, und das gibt es erst nach der Anmeldung. Bis Steam wieder zu ist, läge das erste Spiel schon am alten Ort.
  - Fragt ein Launcher nach dem freien Platz im umgeleiteten Ordner, nennt NyuOS den des Ziels. Fragt er nur nach `C:`, sieht er den Platz auf `C:` und kann ein großes Spiel zu Unrecht ablehnen. Dann bleibt nur Eintragen.
  - Zwischenablage und fertiges Spiel müssen beide im umgeleiteten Ordner liegen, sonst scheitert das Verschieben am Laufwerkswechsel.
  - Einen unbekannten Launcher erkennt NyuOS nicht von selbst, denn sein Spieleordner ist erst nach dem ersten Spiel zu sehen (Mitschreiben, Abschnitt 15). Dann bietet es an, das Spiel umzuziehen und ab da umzuleiten.
  - Manche Kopierschutz- und Anti-Cheat-Programme könnten sich an Umleitungen stören. Im Zweifel nicht umleiten, umgangen wird nichts.

**Regeln:**

- Ein Unterordner je Launcher, zum Beispiel `D:\Spiele\Steam`. `D:\Spiele` selbst darf nur ein Administrator ändern, sonst könnte ein Programm den Ordner gegen eine Falle tauschen, in die ein Dienst mit hohen Rechten schreibt. Die Unterordner bekommen die Rechte, die der Launcher an seinem üblichen Ort hätte.
- Was im Launcher selbst gewählt wurde, gewinnt. NyuOS merkt sich, was es eingetragen hat. Steht später etwas anderes da, ist das ein „Eigener Ordner“ und bleibt.
- Installierte Spiele bleiben liegen, umziehen ist ein eigener Schritt im Launcher.
- Fehlt das Laufwerk, landet nichts heimlich auf `C:`.
- Die Frage kommt einmal, beim ersten Launcher und nur bei mehreren Laufwerken. Ohne Antwort bleibt alles wie vom Hersteller vorgesehen.
- Je Launcher abschaltbar („Nichts einstellen“).

**Seite „Spiele“** in den Einstellungen, nach „Speicher“: Ordner, Zeile zum Spielmodus, darunter die Launcher. Was im Spieleordner oder in einer Launcher-Bibliothek liegt, zählt für den „Spielmodus“ als Spiel.

**Schritt G1,** nach 10.2 und vor S2: Vorher läuft kein Launcher, an dem sich etwas prüfen ließe, und S2 erkennt Spiele an diesem Ordner. Umgeleitete Ordner sind bis dahin aus 8.3 da. Fertig ist es, wenn bei jedem Launcher der Tabelle ein kleines kostenloses Spiel ohne weiteres Zutun am gewählten Ort landet, auch gleich nach der ersten Anmeldung, und wenn eine eigene Wahl im Launcher erhalten bleibt.

### Spielmodus (Wunsch vom 26.12.2026)

Beim Spielen tritt zurück, was für Spiel und Kommunikation nicht wichtig ist. Entwurf: `uebergabe/entwuerfe/spielmodus.png`, freigegeben am 26.12.2026: Fremde Programme werden gebremst, Pausieren ist wählbar. Gebaut ist nichts.

**Kurz:** Machbar, und der Kernel kann einen Teil schon. Der Gewinn liegt bei Rucklern und nicht bei der durchschnittlichen Bildrate. Deshalb bremst der Spielmodus ab Werk und hält nur an, was dafür gemacht ist oder was der Benutzer auswählt.

**Drei Stufen für Programme:**

| Stufe | Was passiert | Gefahr |
|---|---|---|
| Normal | nichts | keine |
| Bremsen (Vorgabe) | Das Programm bekommt CPU, Datenträger und Netz erst, wenn das Spiel sie nicht braucht. Es läuft langsamer weiter | gering |
| Pausieren | Alle Threads stehen, der Arbeitsspeicher bleibt belegt | Verbindungen können abreißen, Downloads abbrechen. Andere Programme, die auf das pausierte warten, hängen mit |

**Was womit geschieht:**

| Was | Beim Spielen |
|---|---|
| Suchindex samt Texterkennung, Updates von NyuOS, volle Virenprüfung, Aufräumen, Vorschaubilder | pausiert. Es sind eigene Aufgaben, sie halten an sicheren Stellen an und holen danach alles nach |
| Browser, Büro, Packer, Cloud-Abgleich und alles Übrige | gebremst, auf Wunsch pausiert |
| Downloads, auch die des Launchers | gebremst, einstellbar. Launcher werden selbst nie pausiert, viele Spiele brauchen sie |
| Kommunikation wie Discord und TeamSpeak | normal |
| Aufnahme und Stream wie OBS Studio | normal |
| Wer gerade Ton abspielt oder das Mikrofon benutzt | normal, auch wenn NyuOS das Programm nicht kennt |
| Spiel, Launcher, Anti-Cheat und alles, was sie starten | normal. Angehaltenes Anti-Cheat würde Verbindungsabbruch oder Sperre riskieren |
| Firewall, Echtzeitschutz, Rechteabfrage, Anmeldung, Ton, Netzwerk, Eingabe, Schreibtisch | nie angefasst, nicht einstellbar |
| Bedienungshilfen, VPN | nie angefasst |
| Installationen und Sicherungen, die schon laufen | höchstens gebremst, bis sie fertig sind. Halb fertig stehen lassen wäre gefährlicher als etwas Last |

- **Echtzeitschutz bleibt an.** Jede Datei wird nur einmal geprüft, bis sie sich ändert (Abschnitt 19), das kostet im laufenden Spiel kaum etwas. Ausschalten wäre genau das, was ein als Spiel getarnter Schädling will.
- **Fragen:** Rechteabfragen und Funde des Virenschutzes kommen immer durch. Netzwerkfragen von Hintergrundprogrammen warten bis nach dem Spiel, ihre Verbindung wartet so lange mit. Die des Spiels kommen sofort. Mitteilungen werden gesammelt, ab Werk kommen nur Anrufe durch.

**So erkennt NyuOS ein Spiel,** in dieser Reihenfolge:

1. Der Benutzer hat es festgelegt. Das gilt immer, auch als „kein Spiel“.
2. Es liegt in der Bibliothek eines Launchers oder im Spieleordner (siehe „Standardordner für Spiele“).
3. Sonst schlägt NyuOS es höchstens vor: Vollbild und 3D-Grafik allein reichen nicht, das tun auch Videoplayer, Browser und Blender.

Der Spielmodus beginnt, wenn das Fenster des Spiels vorn ist, nicht schon beim Launcher. Kurz zu Discord wechseln beendet ihn nicht. Er endet, wenn das Spiel zu oder länger als 30 Sekunden minimiert ist. Stürzt es ab, läuft sofort alles weiter.

**Bedienung:** Ab Werk aus wie alle Zusatzfunktionen. Nach dem ersten erkannten Spiel fragt die Pille einmal, nie mittendrin. Einstellungen stehen unter „Spiele › Spielmodus“, dort auch Ausnahmen je Programm und je Spiel. Im Kontrollzentrum (Starttaste+A) ist zu sehen, was gerade zurücktritt, und jedes Programm lässt sich dort sofort fortsetzen. Ein Klick auf ein pausiertes Programm weckt es.

**Wie viel bringt das?** Selbst gemessen ist noch nichts. Bei Windows, wo der Spielmodus vor allem anders zuteilt, sieht es so aus:

| Messung | Ergebnis mit Spielmodus |
|---|---|
| [PC Gamer, 2017](https://www.pcgamer.com/uk/windows-10-game-mode-tested), frühe Fassung | starke CPU: 0 bis 1 % langsamer, Hitman 4 %. Schwache CPU: je nach Spiel 3 % schneller bis 14 % langsamer. Unnötiges schließen half mehr |
| MakeUseOf, Laptop, [hier wiedergegeben](https://gaming-st.com/trouble-settings/windows11-game-mode-average-fps-1percent-low/) | im Schnitt höchstens 2 % schneller. Forza Horizon 5 mit Edge und Discord daneben: langsamstes 1 % der Bilder von 48 auf 72 je Sekunde |
| MakeUseOf, Desktop, [hier wiedergegeben](https://windowsforum.com/windows-news.4/windows-11-game-mode-can-hurt-cpu-bound-fps-in-some-games.441277/) | zwei von drei Spielen im Schnitt 4 bis 5 % langsamer |

Daraus folgt für NyuOS:

- **Viel** bringt es, wenn im Hintergrund wirklich gerechnet, kopiert oder geladen wird und die CPU knapp ist, vor allem bei wenigen Kernen.
- **Fast nichts** bringt es auf einem ruhigen PC oder wenn die Grafikkarte die Grenze ist. Programme, die nichts tun, kosten auch kaum etwas.
- **Es kann schaden,** wenn ein Helfer des Spiels gebremst wird. Deshalb zählt alles zum Spiel, was es selbst oder der Launcher startet, und jedes Spiel lässt sich ausnehmen.
- Arbeitsspeicher wird durch Pausieren nicht frei. Ist er knapp, hilft nur Schließen.

**So wird gemessen:**

- **Beim Entwickeln:** dieselbe Szene, abwechselnd mit und ohne, je fünf Läufe. Einmal auf ruhigem System, einmal mit fester Last (Browser mit 20 Tabs, Packen, Download, Sprachchat). Verglichen werden der Schnitt, das langsamste 1 % und Bilder, die doppelt so lange dauern wie üblich.
- **Fertig ist es,** wenn unter Last das langsamste 1 % mindestens 90 % des Werts auf ruhigem System erreicht, ohne Last kein Wert um mehr als 2 % sinkt und der Sprachchat keine Aussetzer hat. Wird das verfehlt, kommt der Spielmodus nicht.
- **Für den Benutzer:** „Wirkung messen“ vergleicht zwei Durchgänge derselben Stelle und sagt auch, wenn es nichts bringt. Die Zeiten der Bilder nimmt NyuOS dort, wo sie ausgegeben werden. Ins Spiel wird dafür nichts eingeschleust, sonst schlüge Anti-Cheat an.

**Was es schon gibt:** 32 Prioritäten, Prozesse anhalten und fortsetzen (`inspect::suspend`), Jobs, Auswahl der CPU-Kerne, Dienste, „Nicht stören“, Pille und Kontrollzentrum.

**Was fehlt:**

| Fehlt | Warum es nötig ist | Schritt |
|---|---|---|
| CPU nach Programmen aufteilen | Prioritäten allein reichen nicht: Wer 300 ms wartet, kommt heute trotzdem dran (`PATIENCE`), und viele Threads wiegen mehr als wenige. Schon länger offen, siehe „Gerechtigkeit“ in Abschnitt 16 | S1 |
| Ganze Gruppen zugleich anhalten, mit eigenem Zähler | Hält jemand ein Programm im Systemmonitor an, darf das Ende des Spiels es nicht wecken. Vorbild ist der [Desktop Activity Moderator](https://learn.microsoft.com/windows/compatibility/desktop-activity-moderator) von Windows, der Programme im Standby als Gruppe über Jobs anhält | S1 |
| Rangfolge am Datenträger und im Netz | Kopieren und Laden im Hintergrund bremsen das Nachladen im Spiel und erhöhen den Ping | S1 |
| Schnelle und sparsame Kerne unterscheiden | Hintergrund gehört auf die sparsamen | S1 |
| Vollbild melden (`SHQueryUserNotificationState`), Prioritäten für Ton (`avrt`), Auskunft `HasExpandedResources` | Programme fragen danach. Eigene Kerne nur fürs Spiel gibt es nicht, das sagt die Auskunft ehrlich | S2 |
| Bibliotheken der Launcher lesen, Seite, Hinweise, Messung | sichtbar für den Benutzer | S2 |

**Damit Pausieren nichts blockiert:** Ein angehaltenes Programm kann eine Sperre halten, auf die ein anderes wartet. Wartet ein laufendes Programm auf ein pausiertes (Nachricht ans Fenster, Pipe, gemeinsame Sperre), weckt NyuOS es und bremst es für den Rest des Spiels nur noch. Pausierte Fenster gelten nicht als abgestürzt. Tastatur-Haken pausierter Programme setzen aus. Zusammengehörende Prozesse werden immer gemeinsam angehalten.

**Schutz:** Kein Programm kann sich selbst zum Spiel erklären oder andere pausieren, das entscheiden nur Erkennung und Benutzer. Was nie angefasst wird, steht im Kernel fest. Betroffen sind nur Programme desselben Benutzers. Das Spiel bekommt keine zusätzlichen Rechte und keine Echtzeit-Priorität, sonst könnte es Ton und Eingabe aussperren.

**Stufen:** S1 und S2, eingeordnet in Abschnitt 6 vor und nach 10.2.

### Infobereich neben der Uhr (Wunsch vom 26.12.2026)

Der Platz neben der Uhr, an dem Programme wie Sprachchat, Musik oder Cloud-Abgleich weiterlaufen, wenn ihr Fenster zu ist. Entwurf: `uebergabe/entwuerfe/infobereich.png`, freigegeben am 26.12.2026.

**Gebaut am 1.1.2027 (Q1, `kernel/src/desktop/tray.rs`, `NyuTray`, `shell32/src/notify.rs`):** Symbole in der Leiste, der Pfeil, die Karte „Im Hintergrund“ als Kacheln oder Liste, Klicks, Rechtsklick und Tasten in alter und neuer Form, das kurze Recht nach vorn, `NIM_SETFOCUS`, `Shell_NotifyIconGetRect` und Anheften je Programm. Ein Symbol verschwindet mit seinem Fenster, und wie ein Programm heißt, bestimmt das System. Jedes Programm darf höchstens 16 Symbole haben, eingesperrte gar keines. Damit Menüs am Symbol funktionieren, kommt mit `SetForegroundWindow` jetzt auch ein verstecktes Fenster nach vorn, und wenn das Menü zugeht, bekommt das Fenster davor die Tasten zurück.

**Offen aus Q1:** Sortieren durch Ziehen oder mit Strg und Pfeilen, Mittelklick, Mausbewegungen und `NIN_POPUPOPEN`, Suche durch Lostippen und `TaskbarCreated`. Angeheftet wird am Pfad des Programms, die Erkennung über Updates hinweg kommt mit Q2.

**Kurz:** Statt winziger Symbole hinter einem Pfeil kommen Kacheln mit Namen, dazu Zustand und Verbrauch.

**Was es schon gibt:** `Shell_NotifyIcon` in unserer `shell32` nimmt Anmelden, Ändern und Abmelden an, in allen Größen der Struktur und mit GUID. Sprechblasen werden zu Mitteilungen und erscheinen in der Pille oben in der Mitte. Ein Klick darauf erreicht das Programm.

**So kommen die Symbole zu uns:**

| Schritt | Was passiert |
|---|---|
| Anmelden | Das Programm ruft [`Shell_NotifyIcon`](https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shell_notifyicona) auf und gibt Symbol, Text und ein eigenes Fenster an. `shell32` reicht Bild und Text über `NyuTray` an die Leiste weiter |
| Klick | Die Leiste schickt dem Fenster die Nachricht, die das Programm sich ausgesucht hat, in der [alten oder neuen Form](https://learn.microsoft.com/windows/win32/api/shellapi/ns-shellapi-notifyicondataw) (Fassung 0 und 3 oder Fassung 4) |
| Rechtsklick | Das Programm zeichnet sein Menü selbst. Es bekommt dafür kurz das Recht, nach vorn zu kommen, sonst schließt das Menü beim Klick daneben nicht. `NIM_SETFOCUS` gibt den Fokus an die Leiste zurück |
| Tastatur | Eingabe schickt `NIN_KEYSELECT`, die Menütaste `WM_CONTEXTMENU`, bei älteren Fassungen die Mausnachrichten |
| Platz | `Shell_NotifyIconGetRect` sagt, wo das Symbol steht. Ist die Übersicht zu, gilt der Pfeil |
| Neustart der Leiste | Alle Fenster bekommen [`TaskbarCreated`](https://learn.microsoft.com/windows/win32/shell/taskbar), die Programme melden sich dann neu an. Nötig, sobald der Schreibtisch mit 8.1 ein eigenes Programm ist |
| Ende | Ist das Fenster oder der Prozess weg, verschwindet das Symbol sofort. Geistersymbole wie bei Windows gibt es nicht |

**Was besser wird:**

- **Namen statt Rätsel:** Hinter dem Pfeil liegt „Im Hintergrund“ mit einer Kachel je Programm, vier nebeneinander, mit Symbol und Namen. So passen 16 Programme ohne Scrollen hinein. Eine Zeile unten zeigt Zustand und Arbeitsspeicher der gewählten Kachel. CPU steht an der Kachel, wenn sie auffällt. Wer lieber alles untereinander sieht, schaltet oben auf eine Liste um, die Wahl bleibt gespeichert. Den Zustand nimmt NyuOS aus dem Text, den das Programm selbst mitgibt.
- **Nichts läuft heimlich weiter:** Schließt man das letzte Fenster und das Programm bleibt im Hintergrund, sagt die Pille das einmal je Programm, mit „In Ordnung“ und „Beenden“.
- **Wirklich beenden:** Viele Programme gehen beim Schließen nur in den Hintergrund. „Beenden“ fragt deshalb wie beim Abmelden (`WM_QUERYENDSESSION`, `WM_ENDSESSION`), damit nichts verloren geht. Reagiert das Programm nach etwa zehn Sekunden nicht, fragt NyuOS, bevor es erzwingt.
- **Autostart gleich dort:** „Beim Anmelden starten“ ist derselbe Schalter wie in Systemmonitor und Einstellungen.
- **Die Auswahl bleibt nach Updates:** Windows 11 merkt sich ein Symbol am Pfad, nach manchem Update ist es [wieder versteckt](https://learn.microsoft.com/answers/a/8197718). NyuOS erkennt es an der GUID, sonst am Programm aus der Installationsspur und dem Dateinamen.
- **Warnungen bleiben sichtbar:** Meldet ein Programm eine Warnung oder einen Fehler, steht sein Symbol mit rotem „!“ in der Leiste und als eigene Zeile über den Kacheln, bis man es öffnet oder das Programm Entwarnung gibt.
- **Nichts lässt sich ganz verstecken:** Es gibt nur „In der Leiste“ und „Hinter dem Pfeil“. Neue Programme beginnen hinter dem Pfeil.
- **Scharf:** NyuOS nimmt aus der Symbolgruppe des Programms die passende Größe. Gibt es nur 16 × 16, steht das Symbol des Programms selbst da, außer das kleine zeigt einen Zustand, etwa eine Zahl.

**Bedienung:** Klick auf den Pfeil oder Starttaste+B öffnet die Kacheln. Links- und Rechtsklick wirken wie bei Windows, das Menü des Programms bleibt unverändert. Unser Menü liegt in der Zeile unten hinter „⋯“, in der Liste an jedem Eintrag: Öffnen, In der Leiste zeigen, Beim Anmelden starten, Darf sich melden, Im Systemmonitor zeigen, Beenden. Sortiert wird durch Ziehen oder mit Strg und Pfeilen. Von selbst wechselt keine Kachel den Platz. Gesucht wird durch Lostippen. Einstellungen unter „Aussehen › Taskleiste › Infobereich“.

**Zusammenspiel:**

- **Mitteilungen:** „Darf sich melden“ ist derselbe Schalter wie dort. Sprechblasen erscheinen immer in der Pille, nie als Karte in der Ecke.
- **Agentenraum:** Sein Zeichen steht fest neben der Uhr und gehört dem System. Es kommt nie hinter den Pfeil, und kein Programm kann es nachmachen oder verdecken.
- **Netzwerk, Ton, Bluetooth:** bleiben im Kontrollzentrum, USB-Sticks auswerfen in „Dateien“. Dafür braucht es keine Symbole im Infobereich.
- **Updates und Sicherung:** melden sich nur, wenn etwas zu tun ist, und führen auf ihre eigene Seite.
- **Spielmodus:** Gebremste und pausierte Programme sind dort so beschriftet.
- **Systemmonitor und Programme:** Zahlen und Namen kommen aus derselben Quelle, es gibt keinen zweiten Bestand.

**Richtlinien aus Windows** gelten auch hier, sobald Y1 steht. Die Einstellung zeigt dann ein Schloss. Quellen: [Taskleiste](https://learn.microsoft.com/windows/configuration/taskbar/policy-settings), [Startmenü](https://learn.microsoft.com/windows/client-management/mdm/policy-csp-admx-startmenu#notrayitemsdisplay), [Taskbar-CSP](https://learn.microsoft.com/windows/client-management/mdm/policy-csp-admx-taskbar).

| Richtlinie | Wirkung in NyuOS |
|---|---|
| `NoTrayItemsDisplay` | Infobereich aus, die Uhr bleibt. Das Zeichen des Agentenraums bleibt ebenfalls, es gehört nicht dazu |
| `NoAutoTrayNotify` | eingeschaltet stehen alle Symbole in der Leiste, ausgeschaltet alle hinter dem Pfeil |
| `NoSystraySystemPromotion` | neue Symbole rücken nicht von selbst in die Leiste. Das ist bei uns ohnehin so, Warnungen bleiben dann ebenfalls hinter dem Pfeil |
| `TaskbarNoNotification` | keine Sprechblasen der Programme |
| `TaskbarLockAll` | Anheften und Sortieren gesperrt |

**Schutz:** Name und Programmsymbol bestimmt das System, nicht das Programm. Texte sind begrenzt und werden nie als Befehl gelesen. Ein Symbol darf nur auf ein Fenster desselben Benutzers zeigen, nie auf eines mit mehr Rechten. Zahl der Symbole und Änderungen je Sekunde sind je Programm begrenzt. Beenden kann der Benutzer hier nur, was er auch im Systemmonitor beenden darf. Virenschutz und Firewall stehen ohne „Beenden“ da.

**Testen:** Im Prüfprogramm wie bei `hints.rs`: anmelden, ändern, abmelden, Klick und Tastatur in beiden Formen, Absturz ohne Geistersymbol, `TaskbarCreated`. Dazu eigene kleine Testprogramme mit altem und neuem Verhalten, danach echte Programme.

**Offen:**

- Ob „Beenden“ über `WM_ENDSESSION` bei allen verbreiteten Programmen sauber klappt, zeigt erst der Versuch.
- Ab wann CPU „auffällt“. Vorschlag: über 5 % des ganzen PCs für 30 Sekunden.

**Stufen, eingeordnet in Abschnitt 6:**

| Schritt | Inhalt |
|---|---|
| Q1 | Symbole in der Leiste und als Kacheln oder Liste mit Namen und Zustand, Klicks, Menüs, Tastatur, Anheften und Sortieren |
| Q2 | Verbrauch, Beenden, Autostart, Hinweis beim Weiterlaufen, Warnungen, Suche, Seite in den Einstellungen |

Die Richtlinien kommen mit Y1.

**Fertig ist Q1, wenn** ein Programm mit alter und eines mit neuer Form über Maus und Tastatur bedienbar ist, sein Menü beim Klick daneben schließt und nach einem Absturz kein Symbol übrig bleibt. **Fertig ist Q2, wenn** ein Programm, das sich beim Schließen versteckt, einmal gemeldet wird, sich dort ohne Datenverlust beenden lässt und nach einem Update an seinem Platz bleibt.

### Teilen mit Geräten in der Nähe (Wunsch vom 26.12.2026, später)

Dateien direkt zwischen NyuOS und iPhone, iPad, Android, Windows, Mac und Linux schicken, in beide Richtungen. Ziel ist, AirDrop und Quick Share direkt zu sprechen und dabei schnell zu sein, über das gemeinsame Netz oder eine eigene Verbindung. Entwurf: `uebergabe/entwuerfe/teilen.png`, freigegeben am 26.12.2026. Gebaut ist nichts.

**Was heute geht (nachgelesen am 26.12.2026, selbst gemessen ist noch nichts):**

| Weg | Geräte | Braucht | Tempo | Haken |
|---|---|---|---|---|
| Seite im Browser | alle | gleiches Netz oder das WLAN von NyuOS | so schnell wie das Netz | QR-Code scannen, die Seite muss offen bleiben |
| [LocalSend](https://github.com/localsend/protocol) | Android, iPhone, iPad, Windows, Mac, Linux | die App auf dem anderen Gerät, gleiches Netz | so schnell wie das Netz | offen beschrieben, aber nirgends vorinstalliert |
| Quick Share im selben Netz | Android, Windows mit Googles Programm | gleiches Netz | so schnell wie das Netz | nachgebaut in [rquickshare](https://github.com/Martichou/rquickshare). Damit das Handy sichtbar wird, hilft Bluetooth oder ein QR-Code |
| Quick Share ohne gemeinsames Netz | Android | WLAN und Bluetooth | offen | können die gelesenen freien Nachbauten nicht, muss erforscht werden |
| AirDrop | iPhone, iPad, Mac | WLAN-Chip, der AWDL mitmacht, und Bluetooth | auf Linux [etwa 1,3 MB/s empfangen und 0,5 MB/s senden](https://www.neoteo.com/en/airdrop-on-linux-what-omdrop-owl-requires) | das iPhone muss auf „Jeder für 10 Minuten“ stehen |

- **AirDrop geht ohne Apple, ist dort aber langsam.** [Owly](https://github.com/t4t5/owly) schickt Dateien zwischen iPhone und Linux hin und her. Das reicht für Fotos: 12 MB zum iPhone dauern bei diesem Tempo rund 25 Sekunden, 2,4 GB über eine Stunde
- **Woran es liegt:** Zwischen Apple-Geräten ist AirDrop schnell, dort steckt die Verbindung in der WLAN-Technik selbst. Der Nachbau setzt sie von außen auf einen fremden Treiber auf. Die langsame Richtung wird dort damit erklärt, dass der Treiber Pakete nur einschleusen kann. NyuOS passt seinen Treiber selbst an und könnte AWDL (Apples direkte WLAN-Verbindung) richtig einbauen. Wie viel das bringt, weiß niemand vorher, deshalb misst D3 zuerst
- **Nur „Jeder“:** Der Modus „Nur Kontakte“ verlangt einen Ausweis von Apple. Auch Googles Quick Share kann mit AirDrop [nur „Jeder für 10 Minuten“](https://blog.google/security/android-quick-share-support-for-airdrop-security/)
- **Wi-Fi Aware** ist der offene Nachfolger für solche Verbindungen. Apple bietet ihn Apps [seit iOS 26 an](https://digital-markets-act.ec.europa.eu/factsheet-how-dma-making-smartphones-better-interoperability-and-data-portability-case-studies-2026-05-11_en), der Linux-Treiber für den MT7925 [kann ihn seit Sommer 2026](https://ratatoskr.run/linux-wireless/2026/06/17173171/t). Ob AirDrop selbst darüber läuft, ist nicht belegt. Vor D3 neu nachsehen, das könnte AWDL ersparen
- **Android und iPhone untereinander** können es auf [vielen neueren Handys](https://support.google.com/android/answer/9286773?hl=en) inzwischen. Für NyuOS hilft das nicht, freier Quelltext dafür war nicht zu finden

**So wird es schnell:** NyuOS kennt je Gerät alle möglichen Wege und nimmt den schnellsten, bei dem niemand mehr tun muss. Unter jedem Gerät steht der Weg. Würde AirDrop bei einer großen Datei lange brauchen, fragt NyuOS einmal und schlägt den QR-Code vor. Wird AirDrop in D3 schnell genug, entfällt diese Frage. Schickt das iPhone selbst über AirDrop, bestimmt es den Weg, dann bleibt nur das Tempo von AWDL.

**Welches WLAN, entscheidet NyuOS (Wunsch vom 26.12.2026):** Einen Umschalter gibt es nicht.

- Ist der PC in keinem Netz, in einem öffentlichen oder in einem, das Geräte trennt und das schon bekannt ist, öffnet NyuOS gleich ein eigenes WLAN (ab D2, im Firmennetz nie). Sonst zeigt es den Code für das gemeinsame Netz
- Bekannte Geräte und Handys mit der NyuOS-App melden sich selbst, dort ist die Wahl ganz automatisch
- Bei einem fremden Handy kann der PC vor dem Scannen nicht wissen, in welchem WLAN es ist. Es meldet sich ja erst, wenn die Seite aufgeht. Dafür steht unter dem Code „Seite öffnet sich nicht?“, ein Druck wechselt auf das eigene WLAN
- Im eigenen WLAN sieht der PC, wann das Handy verbunden ist, und zeigt den zweiten Code von selbst

**Bedienung:** Rechtsklick und „Teilen“ in „Dateien“, dazu beim Ziehen von Dateien eine Fläche oben am Bildschirm mit den Geräten in der Nähe. Fortschritt und Ergebnis stehen in der Pille.

**Im Kontrollzentrum (Wunsch vom 26.12.2026):** eine Kachel „Teilen“. Der Kreis schaltet es an und aus, darunter steht, wer den PC gerade sieht, bei „Alle“ mit der Restzeit. Der Pfeil öffnet das, was man schnell braucht: wer den PC sieht, Dateien senden, vom Handy per QR-Code empfangen. Selten Gebrauchtes bleibt in den Einstellungen: Name, Speicherort, bekannte und blockierte Geräte, Annehmen ohne Nachfrage. Beide Stellen zeigen denselben Stand. Mit Firmenkonto kommen „Mein Team“ und „Alle Kollegen“ dazu, gesperrte Vorgaben der Firma sind dort grau. Auf dem Sperrbild lässt sich nichts davon ändern.

**Schutz:**

- Ab Werk aus. Eingeschaltet sehen den PC nur bekannte Geräte, „Alle“ gilt höchstens 10 Minuten. In öffentlichen Netzen gilt immer „Niemand“, außer man wählt „Alle“
- iPhones finden den PC über AirDrop nur bei „Alle“, denn ohne Ausweis von Apple lässt sich nicht prüfen, wer fragt
- Ohne Ja kommt nichts an. Ohne Nachfrage geht es nur von eigenen NyuOS-Geräten, die man vorher mit einem Schlüssel gekoppelt hat, nie nach Name oder Adresse
- **Gegen Spam (Wunsch vom 26.12.2026),** auch bei Links und Kollegen:
  - Anfragen kommen als Karte in der Ecke. Sie sperren nie den Bildschirm und nehmen sich nie die Tastatur, Klicks zählen erst nach 0,8 Sekunden
  - Unbekannte erreichen den PC nur in den 10 Minuten für „Alle“ oder über einen gültigen Link. Ihre Karte hat keinen Ton und keine Vorschau, damit niemand ungefragt Bilder zeigen kann. Der Name gilt als unbestätigt, wird gekürzt und von Steuerzeichen befreit
  - Von Unbekannten ist höchstens eine Anfrage offen. Nach drei in 10 Minuten lehnt NyuOS weitere still ab und sagt es genau einmal, mit „Für alle unsichtbar“. Die Grenze zählt alle Unbekannten zusammen, denn ein Gerät kann sich jedes Mal anders nennen
  - Nach einem Nein ist dasselbe Gerät 10 Minuten still. „Blockieren“ gilt dauerhaft, die Liste steht in den Einstellungen. Bei AirDrop greift es nur, solange sich das Gerät wiedererkennen lässt
  - Bekannte Geräte dürfen höchstens drei Anfragen offen haben und lassen sich genauso blockieren
  - Bei „Nicht stören“, Vollbild und Sperrbild wird Unbekanntes still abgelehnt. Bekanntes landet in den Mitteilungen
  - Mehr Dateien oder Daten als angekündigt brechen ab. Passt es nicht auf den Datenträger, wird gar nicht erst gefragt
- Quick Share zeigt auf beiden Geräten dieselbe Zahl zum Vergleichen, NyuOS übernimmt das
- Der Dienst läuft in einem Container ohne Zugriff auf eigene Dateien. Er bekommt nur, was geteilt wird, und schreibt nur in einen Zwischenordner. Namen werden geprüft, nichts wird überschrieben oder geöffnet, und die Datei trägt die Markierung für Herkunft aus dem Netz
- **Die Seite im Browser ist im gemeinsamen Netz unverschlüsselt,** denn Browser lehnen selbst ausgestellte Zertifikate ab. LocalSend macht es dort genauso. Wer mitlesen kann, sieht die Dateien. Deshalb gibt es sie nur in privaten Netzen, sonst über das eigene WLAN auf Zeit mit eigenem Kennwort im QR-Code. Die Adresse enthält ein Geheimnis und gilt für ein Teilen

**Was NyuOS dafür noch fehlt:**

| Fehlt | Wofür | Kommt mit |
|---|---|---|
| Rundruf und Gruppen (Multicast), darauf mDNS | Geräte finden, auch Drucker | D1 |
| TLS als Server, eigene Zertifikate ausstellen | LocalSend, NyuOS zu NyuOS, später AirDrop | D1 |
| QR-Codes zeichnen | Seite im Browser, Quick Share, eigenes WLAN | D1 |
| Netzart privat oder öffentlich | wo der PC sichtbar sein darf | Netzwerkfrage, in Arbeit |
| WLAN und Bluetooth | Geräte ohne gemeinsames Netz | 6.12a, 6.12b |
| WLAN als Zugangspunkt, dazu DHCP-Server | eigenes WLAN auf Zeit | D2 |
| AWDL im Treiber | AirDrop | D3 |
| Firewall: Annehmen auch aus anderen Teilnetzen der Firma, je Regel | Kollegen auf einem anderen Stockwerk | D1 |
| Domänenbeitritt, Vorgaben, Zertifikat der Firma | Teilen in Firmen | D4 |

Netzwerk, TLS als Client, die nötige Kryptografie, Dienste, Container, Pille und Ziehen von Dateien gibt es schon.

**Stufen**, eingeordnet in Abschnitt 6:

1. **Im selben Netz (D1),** direkt vor dem Drucken: zuerst die Seite im Browser, damit ist jedes Gerät dabei. Dann LocalSend und Quick Share. NyuOS zu NyuOS nimmt das Protokoll von LocalSend mit gekoppelten Schlüsseln
2. **Ohne gemeinsames Netz (D2),** direkt nach WLAN und Bluetooth: NyuOS öffnet ein eigenes WLAN mit QR-Code. Dazu Bluetooth, damit Android-Geräte von selbst auftauchen
3. **AirDrop (D3):** zuerst ein Versuch mit Messung. Ab etwa 10 MB/s wird es der normale Weg für iPhones, darunter bleibt es der für kleine Dateien
4. **Mehr WLAN-Module (D5):** Intel, Realtek und die übrigen von MediaTek, jeweils mit eigener Messung
5. **Firmen (D4),** nach dem Domänenbeitritt (Y2) und mit NyuOS Server, siehe „Teilen mit Kollegen“

**AirDrop auf möglichst vielen WLAN-Modulen (Wunsch vom 26.12.2026, D3 und D5):** Der Hersteller des Moduls entscheidet über den Treiber, deshalb geht es Familie für Familie. AWDL selbst (Takt, Kanalwechsel, Verschlüsselung, IPv6) schreibt NyuOS einmal. Jeder Treiber meldet dafür nur, was sein Modul kann: Pakete zum genauen Zeitpunkt senden, neben dem WLAN auf einen zweiten Kanal hören, Empfang in Hardware bestätigen, Datenrate wählen. Ein gemeinsamer Test misst für jedes Modul Senden, Empfangen und ob das WLAN hält.

| Familie | Stand auf Linux (nachgelesen, nicht selbst gemessen) | Reihenfolge |
|---|---|---|
| MediaTek MT7925 | geht in beide Richtungen, WLAN bleibt an | zuerst, D3 |
| MediaTek MT7921, MT7922 | geht unzuverlässig, WLAN ist solange weg. Der Treiber sendet dabei nur mit 1 Mbit/s | D5, selbe Treiberfamilie |
| Intel AX200 bis BE200 | geht, aber WLAN ist solange weg und nur auf Kanal 6. Ein [angepasster Treiber für den AX211](https://github.com/GiacomoCunardi2005/airdrop-wifi-linux) empfängt schon mit laufendem WLAN, Senden ist dort offen | D5, steckt in sehr vielen Laptops. Zwei Treiber: AX und BE |
| Realtek RTL8852 | geht in beide Richtungen, je nach Modell mit laufendem WLAN | D5 |
| Realtek RTL8822BE | geht langsam, WLAN ist solange weg | später |
| Qualcomm WCN6855, WCN7850 | geht bisher nicht | erst Versuch, dann entscheiden |
| Ältere Intel (7265, 8260, 8265) | die Firmware stürzt ab oder setzt sich zurück | voraussichtlich nie |
| Broadcom | kein Bericht gefunden | offen, erst nach dem WLAN-Treiber aus 8.6 |

- Quellen: [Liste von Owly](https://github.com/t4t5/owly) und deren [Werte je Modul](https://github.com/t4t5/omdrop-owl/blob/main/userspace/owl-profiles). Dass Intel mit angepasstem Treiber mehr kann als ohne, spricht dafür, es im Treiber selbst zu bauen
- **Die Firmware der Module bleibt vom Hersteller,** NyuOS kann nur nutzen, was sie zulässt. Deshalb gibt es kein Versprechen für jedes Modul
- **Jedes Modul bekommt eine Stufe:** AirDrop mit laufendem WLAN, AirDrop mit kurzer WLAN-Pause (NyuOS sagt es vorher, nie während eines Anrufs oder Downloads) oder kein AirDrop. Dann fehlt die Auswahl dafür, und das iPhone bekommt den QR-Code. Unbekannte Module zählen als „kein AirDrop“, bis sie gemessen sind
- **USB-Stick als Ausweg,** auch für PCs ohne WLAN: Der MT7612U konnte beide Richtungen und auch 5 GHz, ein Foto mit 3 MB kam in etwa 5 Sekunden an. Er kann neben dem eingebauten WLAN laufen, dann stört keine Pause
- **Wi-Fi Aware gleich mitdenken:** Die Treiber für den MT7925 und für neue Intel-Module [bringen es mit](https://ratatoskr.run/linux-wireless/2026/05/17038693/t). Nimmt AirDrop es einmal an, braucht es AWDL auf diesen Modulen nicht mehr

**Referenz-PC:** Der MT7925 ist nach heutigem Stand die beste Wahl, solange der Router auf Kanal 6, 44 oder 149 funkt. Für D5 kommen je ein Modul von Intel und Realtek zum Messen dazu, gekauft wird erst, wenn es so weit ist.

**Vor dem Bau klären:** Rechte an den Namen AirDrop und Quick Share. Lizenzen der Nachbauten, OpenDrop, OWL und rquickshare stehen unter GPLv3 und passen nicht in den Kernel; benutzt werden Beschreibungen und eigene Messungen. Apple und Google können ihre Protokolle jederzeit ändern, deshalb bleibt die Seite im Browser immer als Weg, der sicher geht.

### Teilen mit Kollegen (Wunsch vom 26.12.2026)

Dateien im Firmennetz direkt an Kollegen geben, ohne sie zu Teams oder in eine Cloud hochzuladen. Baut auf „Teilen mit Geräten in der Nähe“ auf. Entwurf: `uebergabe/entwuerfe/teilen-kollegen.png`, freigegeben am 26.12.2026.

| Kollege hat | Weg | Braucht |
|---|---|---|
| NyuOS | direkt von PC zu PC, verschlüsselt, auch an mehrere oder ein Team | einmal koppeln, mit Firmenkonto (D4) entfällt das |
| Windows, Mac oder Linux | Link im Browser, zurückschicken geht auch | nichts. Der Kollege baut die Verbindung auf, deshalb stört eine Firewall auf seinem PC meist nicht |
| LocalSend | direkt | die App, falls die Firma sie erlaubt |

- **Der Link** geht per Chat oder Mail, die Datei nicht. Er läuft ab (Vorschlag: am Abend), lässt sich löschen und hört auf, sobald der PC aus ist
- **Nicht da:** Zwischen NyuOS-PCs wartet die Sendung auf dem PC des Absenders, bis beide an sind. Mit Teilen-Server kommt sie auch an, wenn der Absender schon aus ist
- **Dauerhaft gemeinsame Ordner** sind etwas anderes, das machen Netzlaufwerke (SMB). Teilen ist für einzelne Dateien
- **Kein Ersatz für alles an Teams:** Es gibt keine alten Fassungen, keine Sicherung und kein gleichzeitiges Bearbeiten

**Wer sieht wen, wer darf schicken:**

- Ohne Firmenkonto nennt jeder seinen Namen selbst, er ist also nicht geprüft. NyuOS-PCs vergleichen einmal eine Zahl und erkennen sich danach am Schlüssel.
- Mit Firmenkonto kommen Namen, Teams und Schlüssel aus dem Verzeichnis (Active Directory, Samba AD, FreeIPA, später Entra ID)
- **Schnell zuerst (Wunsch vom 26.12.2026):** Rechtsklick, „Link kopieren“, einfügen. Der Kollege klickt auf „Laden“, fertig. Kein Name zum Eintippen, keine Zahl, keine Nachfrage. Danach sagt die Pille, dass geladen wurde
  - In der Domäne gilt der Link ab Werk für alle Kollegen. Die Anmeldung läuft im Hintergrund, der Absender sieht hinterher, wer geladen hat. Ein weitergeleiteter Link nützt außerhalb der Firma nichts
  - Ohne Domäne kann jeder laden, der den Link hat und im selben Netz ist. Der Link ist lang genug, dass ihn niemand errät, und läuft ab. Das ist bequemer, aber weniger sicher als eine Nachfrage. Bei heiklen Dateien stellt man unter „Ändern“ um
  - Unter „Ändern“: für alle, nur für bestimmte Kollegen (nur in der Domäne), vorher fragen, Ablauf, Zurückschicken. NyuOS merkt sich die letzte Wahl nicht von selbst, die Firma kann eine vorgeben
  - Vorschauen, die ein Chat vom Link macht, laden nichts und zählen nicht
- **Name statt PC-Name (Wunsch vom 26.12.2026):** Überall steht der Mensch, nicht „WS-123“. In der Domäne ist das der Anzeigename (`displayName`) zum angemeldeten Konto, aus `l.muster@example.com` wird also „Lea Muster“. Adresse und Abteilung stehen darunter, damit man zwei gleiche Namen auseinanderhält, der PC-Name steht klein dabei. Ohne Domäne ist es der Name, den man sich in NyuOS gibt, mit „Name nicht geprüft“
- **Wann ein Name als geprüft gilt:**
  - NyuOS zu NyuOS: Der Absender weist sich mit seinem Domänenkonto aus (Kerberos oder ein Schlüssel, der im Verzeichnis zu genau diesem Konto gehört). Er schickt nie seinen Namen mit, der Empfänger schlägt ihn selbst im Verzeichnis nach, über die feste Kennung des Kontos (SID) und eine verschlüsselte, geprüfte Verbindung. Lässt sich das Verzeichnis nicht erreichen, steht kein „geprüft“ da
  - Kollege im Browser, wer lädt: Er meldet sich über die Firma an, bei [Edge](https://learn.microsoft.com/deployedge/microsoft-edge-security-identity) und anderen Browsern ohne Eintippen, wenn die IT die Adressen der PCs dafür freigibt. Dann sieht der Absender den geprüften Namen. NyuOS nimmt dafür nur Kerberos, kein NTLM, fragt auf der Seite nie nach einem Kennwort und verlangt den verschlüsselten Link. Klappt die Anmeldung nicht, etwa auf einem privaten Gerät, fragt NyuOS den Absender, bevor es etwas herausgibt
  - Kollege im Browser, wer teilt: Das Zertifikat der Firma beweist nur, welcher PC antwortet. Den Namen auf der Seite schreibt dieser PC. Wer dort Administratorrechte hat, könnte einen anderen hinschreiben, deshalb trägt der Name im Browser kein „geprüft“. Ganz sicher wird es über den Teilen-Server, bei dem sich beide anmelden
  - Namen werden gekürzt und von unsichtbaren und steuernden Zeichen befreit
  - Name, Adresse und Abteilung sieht nur, wer angemeldet ist. Ohne Anmeldung zeigt der Link nur Datei und PC, damit niemand im Netz Namen einsammelt
- Sehen und Schicken sind zwei Einstellungen: niemand, mein Team, alle Kollegen. Ab Werk sieht dich dein Team, und jede Sendung fragt

**Firmennetze:**

- **Andere Teilnetze:** Die Gerätesuche (mDNS) ist [nur für ein einzelnes Netz gemacht](https://www.dell.com/support/kbdoc/en-uk/000142540/limites-relatives-&). Verbindungen über Teilnetze hinweg gehen oft trotzdem. NyuOS merkt sich deshalb Name und Adresse bekannter Kollegen, der Link braucht gar keine Suche
- **Geräte sind voneinander getrennt** (häufig im Gäste-WLAN, manchmal überall): Dann geht nichts direkt, auch der Link nicht. NyuOS erkennt nur, dass der andere nicht antwortet, und sagt das. Es umgeht die Sperre nicht und öffnet im Firmennetz kein eigenes WLAN
- **Teilen-Server (D4, freigegeben am 26.12.2026):** ein Dienst im eigenen Netz, den beide erreichen. Er ist in NyuOS Server und Home Server von Anfang an eingebaut (Abschnitt 18), beide benutzen denselben. PCs finden ihn von selbst, in der Firma über das Verzeichnis, zuhause über die Gerätesuche nach einmaligem Koppeln. Platz und Aufbewahrung sind begrenzt, damit er nicht voll läuft. Aus dem Internet ist er ab Werk nicht erreichbar. Zwischen NyuOS-PCs ist alles von Ende zu Ende verschlüsselt, der Server sieht nur Größe und Empfänger. Für Browser liefert er selbst die Seite aus, dort muss man ihm vertrauen. Was abgeholt ist oder abläuft, löscht er
- **Verschlüsselung beim Link:** Ohne Zertifikat, dem die PCs der Kollegen vertrauen, bleibt der Link unverschlüsselt, das steht dabei. Chrome warnt bei Adressen im eigenen Netz [ab Werk nicht](https://blog.google/security/https-by-defau/). Mit Firmenkonto holt sich NyuOS ein Zertifikat der Firma, dann ist der Link verschlüsselt. Andere Links sind dann gesperrt, außer die Firma erlaubt sie

**Was die Firma vorgeben kann (D4),** als Gruppenrichtlinie und mit Schloss in den Einstellungen: ganz aus, nur an Kollegen, Links aus oder nur verschlüsselt, eigenes WLAN aus, größte Datei, Dateiarten, Protokoll. Ist das Protokoll an, sieht das jeder Benutzer. Empfangenes prüft der Virenschutz wie jeden Download.

**Stufen:** Mit D1 kommen Link, bekannte Kollegen, Senden an mehrere und das Warten auf beide PCs. Mit D4 kommen Verzeichnis, Zertifikat, Vorgaben und Teilen-Server.

**Vor dem Bau klären:** Ob man eine Sendung an ein Team auch dem nachreichen soll, der später dazukommt. Was das Protokoll in Deutschland festhalten darf, entscheidet die Firma mit Betriebsrat und Datenschutz, NyuOS hält es ab Werk aus.

### Einstellungen abgleichen (Wunsch vom 25.12.2026, später)

- **Zwei Wege, beide freiwillig:** ein eigener kleiner Server, den man selbst betreibt, oder eine Erweiterung von UwULock, sodass die Einstellungen im Tresor mitfahren. Welcher zuerst kommt, ist offen.
- **Verschlüsselt, bevor etwas den Rechner verlässt:** Der Server sieht nur unlesbare Daten. Der Schlüssel hängt am Benutzer, nicht am Server.
- **Man wählt, was mitkommt:** zum Beispiel Aussehen, Taskleiste, Hintergrund, Kalender-Einstellungen, Standardprogramme. Was nur zu diesem Rechner passt, bleibt hier: Auflösung, Netzwerk, Laufwerke, Firewall-Regeln. Kennwörter und geschützte Schlüssel kommen nie über diesen Weg mit.
- **Zwei Rechner zugleich geändert:** Je Einstellung gewinnt die neuere, die alte bleibt eine Weile wiederherstellbar.
- **Anmelden mit einem Konto von Microsoft oder Google** ist möglich (OpenID Connect), aber nicht geplant. Das lokale Konto bleibt der Normalfall.

### Netzwerkkarten zusammenfassen (Wunsch vom 23.12.2026)

Eine **Verbindungsgruppe** aus mehreren Karten verhält sich wie eine einzige. IP-Adresse, Gateway und DNS gehören der Gruppe, nicht der Karte. Aus, bis der Benutzer eine anlegt.

- **Ausfallschutz (LAN und WLAN):** Nur eine Karte sendet, die Reihenfolge legt der Benutzer fest. Verliert das Kabel die Verbindung, übernimmt die nächste dieselbe IP und meldet das dem Netz (unaufgefordertes ARP). Offene Verbindungen bleiben dabei bestehen. Zurück geht es erst, wenn das Kabel einige Sekunden stabil ist, sonst springt es hin und her.
- **Nur im selben Netz:** Vor der Übernahme prüft NyuOS, ob dasselbe Gateway mit derselben Hardware-Adresse antwortet und niemand sonst die IP hat. In jedem anderen WLAN gilt die feste IP nicht, dort holt es eine Adresse per DHCP. WLANs, die übernehmen dürfen, wählt der Benutzer einzeln aus, damit sich kein fremdes als das eigene ausgibt.
- **WLAN behält seine Hardware-Adresse,** denn Zugangspunkte nehmen nur die angemeldete an. DHCP-Reservierungen im Router hängen an dieser Adresse, deshalb braucht die gemeinsame IP eine feste Einstellung in NyuOS außerhalb des DHCP-Bereichs.
- **Mehr Tempo (zwei LAN-Kabel):** LACP, wenn der Switch es kann. Sonst verteilt NyuOS nur Ausgehendes auf beide Kabel. Eine einzelne Verbindung läuft immer über ein Kabel, sonst kämen Pakete durcheinander. Die Einstellungen sagen das dazu, statt doppeltes Tempo zu versprechen.
- Die Firewall gilt für die Gruppe, ein Wechsel der Karte öffnet nichts.
- **Reihenfolge:** Erst feste IP-Adressen in den Einstellungen und mehrere Karten gleichzeitig, dann Ausfallschutz und LACP mit zwei LAN-Karten in der VM, WLAN mit seinem Treiber.

### Mehrere Bildschirme (Wunsch vom 23.12.2026)

Kommt mit den Grafiktreibern: Vom UEFI bekommt NyuOS nur einen Bildschirm.

**Stand 26.12.2026:** Frei anordnen ist gebaut. Größe nach Zoll ist gebaut (Entwurf `uebergabe/entwuerfe/bildschirm-zoll.png`): Jeder Bildschirm zeichnet in seiner eigenen Größe, auch beim Entsperren. Maus nach Zentimetern fehlt noch.

- **Größe nach Zoll (gebaut):** Jeder Bildschirm hat seine eigene Größe aus Auflösung und Diagonale, damit ein Fenster überall etwa gleich groß wirkt. Zieht man es hinüber, wechselt es die Größe. Die Diagonale meldet der Bildschirm selbst (EDID), oder man trägt sie ein. „Größe insgesamt“ vergrößert alle im selben Verhältnis. Ohne „Überall gleich groß“ stellt man jeden Bildschirm einzeln ein.
- **Gemerkt wird je Monitor (gebaut)**, nicht je Anschluss: unter `HKCU\Software\NyuOS\Bildschirme`, der Name kommt aus `grafik::inches::name` (Hersteller, Modell und Seriennummer aus der EDID). Farbprofile und das Layout der Monitore sollen denselben Namen benutzen.
- **Maus nach Zentimetern:** Die Bildschirme liegen nach ihrer echten Größe nebeneinander, nicht nach Punkten. Der Zeiger kommt auf derselben Höhe heraus und ist überall gleich schnell.
- **Anordnung:** Die Einstellungen zeigen sie maßstabsgetreu, man schiebt sie so hin, wie sie stehen. Ragt einer über den anderen hinaus, rutscht der Zeiger an die nächste Stelle, statt hängen zu bleiben.
- Kennt ein Bildschirm seine Größe nicht (Projektor, manche Fernseher), trägt man die Zoll selbst ein oder misst mit einer Bankkarte am Bildschirm nach. Das ist gebaut und gilt auch in der VM: Sie kennt den echten Monitor nicht.
- **So ist es gebaut:** Im Kernel hat jeder Bildschirm sein eigenes Bild und seine eigene Größe. Die EDID liest er über die Grafikkarte (`VIRTIO_GPU_CMD_GET_EDID`), gerechnet wird in `grafik::inches`. Ein Fenster wird für den Bildschirm gezeichnet, auf dem es liegt, und auf den anderen umgerechnet.

### Bildschirme mit dem Handy erkennen (Wunsch vom 26.12.2026)

Ein Foto vom Schreibtisch, und NyuOS ordnet die Monitore so an, wie sie dort stehen, mit und ohne App. Entwurf: `uebergabe/entwuerfe/bildschirm-foto.png`, freigegeben am 26.12.2026. In NyuOS gebaut ist nichts.

**So geht es:** Jeder Monitor zeigt in den Ecken vier eigene Muster (ArUco-Marken). Das Foto verrät, welcher Monitor wo steht, wie hoch, ob er hochkant steht und wie weit er zur Seite gedreht ist. Die Maße in Zentimetern kommen aus der Größe, die der Monitor selbst meldet (EDID).

| | Ohne App | Mit der NyuOS-App |
|---|---|---|
| Verbinden | QR-Code scannen, Seite im Browser | Mitteilung am gekoppelten Handy antippen |
| Aufnehmen | ein Foto über die Kamera-App, denn Live-Bild gibt der Browser [nur auf verschlüsselten Seiten](https://developer.mozilla.org/docs/Web/API/MediaDevices/getUserMedia) frei | Live-Bild mit Rahmen um jeden erkannten Monitor |
| Ergebnis | gleich | gleich |

**Durchgerechnet am 26.12.2026** mit `uebergabe/werkzeuge/bildschirm-foto.py`: fünf Aufstellungen mit zwei und drei Monitoren, auch hochkant, 30 Grad zur Seite gedreht und 32 Zoll neben einem Laptop, je sechs künstliche Fotos mit Unschärfe, Rauschen, Spiegelung und unbekannter Brennweite.

- **Alle Größen bekannt, ein Foto:** Seite und Drehung immer richtig, die Höhe auf 1 mm genau. Echte Fotos werden schlechter sein, denn Moiré, Handyzoom und falsch gemeldete Größen fehlen in der Probe
- **Eine Größe fehlt, ein Foto:** Seite und Drehung stimmen, Größe und Höhe können weit danebenliegen. Ein kleiner naher Monitor sieht aus wie ein großer ferner
- **Eine Größe fehlt, zwei Fotos** von verschiedenen Stellen: Größe auf 0,5 % genau, die Höhe auf 2 mm. Mindestens ein Monitor muss seine Größe kennen, sonst trägt man eine ein

**Grenzen:**

- Alle Monitore müssen zusammen auf ein Foto passen. Geht das nicht, setzt NyuOS mehrere Fotos zusammen, wenn sich je zwei einen Monitor teilen. Das ist noch nicht durchgerechnet
- Manche Fernseher melden [eine falsche Größe](https://bugzilla.redhat.com/show_bug.cgi?id=1051872), dort etwa 7 statt 26 Zoll. Unglaubwürdige Werte behandelt NyuOS wie fehlende
- Gespiegelte Bildschirme zeigen dasselbe Muster und zählen als einer
- **In der VM** geht es, wenn jeder Bildschirm von NyuOS einen echten Monitor ganz füllt. Seine Größe kennt die VM nicht, also braucht es zwei Fotos und eine eingetragene Größe

**Was NyuOS fehlt:** Handy-Seite mit QR-Code (D1), Größe je Bildschirm aus der EDID (oben), Bild um 90 Grad drehen (für hochkant, gibt es noch gar nicht) und das Auswerten der Fotos. Frei anordnen lässt sich schon.

**Stufen**, eingeordnet in Abschnitt 6:

1. **Foto im Browser (L1):** alles oben ohne App, dazu Drehen von Hand in den Einstellungen. Vorher ein Versuch mit echten Fotos von mindestens zwei Handys und zwei Aufstellungen
2. **Live in der App (L2):** dieselbe Auswertung, nur das Aufnehmen ist neu

**Schutz:** wie beim Abgleich der Farben. Starten geht nur am PC, die Seite gilt 10 Minuten und nur in privaten Netzen. Während der Aufnahme zeigen die Monitore nur Muster, nichts vom Schreibtisch. Das Foto wertet ein Programm im Container aus, danach wird es gelöscht. Ohne „Behalten“ gilt nach 15 Sekunden wieder die alte Anordnung.

**Vor dem Bau klären:** Zu Fotos von Monitoren mit Kennzeichen gibt es Patente und Anmeldungen in den USA, etwa [US 10,157,032](https://patents.justia.com/patent/10157032) (Anspruch 9) und die Anmeldung [US 2022/0012000](https://ipiq.io/patents/1558178). Ob sie gelten und uns treffen, muss jemand vom Fach prüfen, bevor es veröffentlicht wird.

### Monitorfarben abgleichen (Wunsch vom 26.12.2026)

Farben jedes Monitors anpassen, auch mit dem Handy, ähnlich wie „Smart Calibration“ bei Samsung-Fernsehern. Entwurf: `uebergabe/entwuerfe/farben.png`, freigegeben am 26.12.2026. Gebaut ist nichts, selbst gemessen auch nicht.

**Was ein Handy kann (nachgelesen am 26.12.2026):**

- **Samsung** verlangt die eigene App, eine Auswahl an Fernsehern und Monitoren und ein Handy [ab 2019, beim iPhone mit Face ID](https://www.samsung.com/uk/support/tv-audio-video/how-to-use-smart-calibration-on-samsung-smart-tv/)
- **Apple TV** misst mit dem iPhone. In einem Test mit drei Fernsehern in ihrer genauesten Voreinstellung wurden die Farben [bei zweien schlechter](https://www.macrumors.com/2021/05/18/apple-tv-color-balance-quality-colors-worse/). Aus einer schlechten Voreinstellung wurde es genauer, dafür mit sichtbaren Farbstufen
- **Handykameras sind keine Messgeräte.** Selbst zwei Handys desselben Modells unterscheiden sich so, dass man [jedes einzeln einmessen müsste](https://discovery.ucl.ac.uk/10086021/1/CIC_Final.pdf), und dafür braucht es Rohbilder. Der Browser liefert nur fertig bearbeitete
- **Ob ein Weiß wirklich weiß ist, sagt das Foto nicht,** denn die Kamera gleicht Weiß selbst ab. Verlässlicher ist ein Vergleich innerhalb eines Fotos

**iPhone: direkt vor den Monitor halten (Wunsch vom 26.12.2026).** Rückkamera 1 bis 3 cm vor die Fläche, der Monitor zeigt nacheinander Farben, das iPhone misst Weiß, Töne und Grundfarben in einem Durchgang. Alle Monitore nacheinander, ohne Vergleich mit dem Auge.

- **Nicht im Browser,** denn dort lässt sich die Belichtung nicht festhalten. Eine App kann [den Weißabgleich fest einstellen und in Farbwerte umrechnen](https://developer.apple.com/documentation/avfoundation/capture-device-white-balance), dazu [die Belichtung](https://developer.apple.com/documentation/avfoundation/capture-device-exposure)
- **Als Teil der NyuOS-App,** einmal installiert. Ein App Clip, der ohne Installieren startet, geht nicht: Er darf [nicht ins lokale Netz](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy) und erreicht den PC deshalb nicht direkt
- **Nötig sind** ein Mac zum Bauen und Apples Entwicklerkonto, siehe „NyuOS-App“. Die Messwerte gehen direkt an den PC
- **Eine App für alles:** Webcam, Teilen und Bestätigen stecken in derselben App (Abschnitt „NyuOS-App“)
- **Warum nur das iPhone:** Es gibt wenige Modelle, die lassen sich einzeln mit einem Messgerät einmessen. Bei Android sind es zu viele. Zwei gleiche iPhones unterscheiden sich trotzdem etwas, ein Messgerät bleibt genauer
- Nicht eingemessene iPhones nehmen den Weg für andere Handys

**Andere Handys messen nicht, sie vergleichen.** Drei Schritte, für die eine Seite im Browser genügt:

| Schritt | Wie | Grenze |
|---|---|---|
| Weiß | Das Handy zeigt Weiß und liegt neben dem Monitor. Man drückt am Handy „zu gelb“ oder „zu blau“, bis beide gleich aussehen, der Monitor ändert sich sofort | so gut wie Handybildschirm und Auge. OLED und LCD können gemessen gleich sein und trotzdem verschieden wirken. True Tone, Night Shift und Blaulichtfilter müssen aus sein, die Seite kann das nicht prüfen |
| Helle und dunkle Töne | Foto eines Musters: feine Streifen neben einfarbigen Punkten, grau, rot, grün und blau. Wo der Punkt verschwindet, sind beide gleich hell. Das hängt kaum davon ab, wie die Kamera das Bild bearbeitet | Moiré und Spiegelungen, das muss ein Versuch zeigen. Ist das Foto unbrauchbar, sagt NyuOS das und bietet Augenmaß an |
| Mehrere Bildschirme | Alle in ein Foto, dann werden sie an den ersten angepasst | Blickwinkel, und OLED neben LCD |

- **Dafür geeignet** ist jedes Handy mit Kamera und aktuellem Browser. Besser ist eines, dessen Bildschirm ab Werk gut eingestellt ist. Eine Liste geprüfter Modelle gibt es erst nach eigenen Versuchen
- **Genauigkeit:** Bis zu eigenen Messungen nennt NyuOS keine Zahl. Für Druck, Fotos und Videoschnitt braucht es ein Messgerät

**Warum Fotos und nicht die Live-Kamera:** Browser geben die Kamera nur auf verschlüsselten Seiten frei. Die Seite von D1 ist im Heimnetz unverschlüsselt, ein einzelnes Foto über die Kamera-App geht dort trotzdem. Live ginge über eine Seite auf nyuos.de, die sich direkt mit dem PC verbindet. Das braucht Internet, Chrome baut an diesen Verbindungen [gerade um](https://github.com/libp2p/specs/pull/715), und auf dem iPhone lässt sich die Belichtung im Browser [nach heutigem Stand nicht festhalten](https://github.com/xcwds/xcwds/pull/360). Lohnt sich nur, wenn Fotos im Versuch nicht reichen.

**Eigene App für Android:** nicht geplant, siehe oben.

**Was NyuOS fehlt:**

| Fehlt | Wofür | Kommt mit |
|---|---|---|
| Farbkorrektur je Bildschirm: Kurve je Farbe und eine Matrix. Auf echten Karten macht das die Hardware, in der VM rechnet es die CPU beim Kopieren ins Bild | alles hier, auch Nachtmodus | F1 |
| Farbprofile (ICC) lesen, schreiben und je Monitor merken, Schlüssel ist die EDID | Einstellung bleibt am Monitor, auch an einem anderen Anschluss | F1 |
| Farbumfang aus der EDID, Umrechnung nach sRGB | kräftige Monitore zeigen übliche Farben nicht zu bunt | F1 |
| Windows-Schnittstellen für Profile (`mscms`, `GetICMProfile`), heute melden sie „gibt es nicht“ | Browser und Bildbearbeitung rechnen selbst richtig um | F1 |
| Mehr als 8 Bit oder feines Rauschen in der Ausgabe | keine sichtbaren Stufen nach der Korrektur | F1 |
| Handy-Seite mit QR-Code und Nachrichten in beide Richtungen | Abgleich mit dem Handy | D1, erweitert in F2 |
| Treiber für Messgeräte am USB | genaues Einmessen | F3 |

**Stufen**, eingeordnet in Abschnitt 6:

1. **Farben je Bildschirm (F1):** Korrektur, Profile, Seite in den Einstellungen, Abgleich nach Augenmaß, Nachtmodus
2. **Abgleich mit dem Handy (F2):** die drei Schritte oben. Vorher ein Versuch: eine Testseite auf einem gewöhnlichen PC, mehrere Handys und Monitore, das Ergebnis mit einem Messgerät geprüft. Wird ein Monitor dadurch öfter schlechter als besser, kommt der Schritt nicht hinein
3. **Messgerät (F3), vor dem iPhone, weil es die Vergleichswerte dafür liefert:** zuerst die verbreiteten Geräte der Reihe i1Display und Calibrite. [ArgyllCMS](https://www.argyllcms.com/doc/instruments.html) kann sie ohne Programm des Herstellers ansprechen, die Lizenz ist vorher zu klären
4. **iPhone davorhalten (F4):** zuerst ein Versuch mit zwei oder drei Modellen gegen das Messgerät. Nur wenn das Ergebnis klar besser ist als der Vergleich aus F2, kommt das Messen in die App

**Schutz:**

- Den Abgleich startet man nur am PC, das Handy kann ihn nicht auslösen. Die Seite gilt nur für diesen Abgleich, nur in privaten Netzen, höchstens 10 Minuten, und sieht nichts vom Teilen
- Fotos und Messwerte wertet ein Programm im Container ohne Zugriff auf eigene Dateien aus, danach werden sie gelöscht. Vom Schreibtisch ist nichts darauf, der Monitor zeigt dabei nur das Muster
- Die Korrektur hat enge Grenzen, der Bildschirm bleibt immer lesbar. Ohne „Behalten“ gilt nach 15 Sekunden wieder das alte Bild
- Programme bekommen die Korrektur nur gemeldet. Verstellen darf sie nur die Seite in den Einstellungen

**In der VM** ändert der Abgleich nur das Bild im Fenster von NyuOS, nicht den Monitor selbst. Aussagekräftig ist er erst auf einem echten PC.

### Webcams, Cam Link und Netzwerkkameras (Wunsch vom 30.12.2026)

Alle Kameras landen in derselben Liste (9.3), jedes Programm sieht sie gleich: OBS, Discord, Teams, Browser.

- **Elgato Cam Link 4K (Mini: „wichtig“):** meldet sich als gewöhnliche USB-Webcam (UVC), einen eigenen Treiber braucht sie nicht. Neu ist die Menge: 4K mit 30 Bildern kommt unkomprimiert, das sind rund 3 Gbit/s über USB 3. Dafür muss der USB-Treiber große Datenmengen ohne Aussetzer liefern, und das Bild geht ohne Umkopieren weiter
  - NyuOS zeigt, was gerade ankommt, zum Beispiel „4K, 30 Bilder, kein Signal“, und warnt, wenn sie an USB 2 hängt
  - Vorher nachsehen: genaue Formate, und wie Linux mit bekannten Eigenheiten des Geräts umgeht. Ton aus dem HDMI-Signal, falls das Gerät ihn als USB-Ton anbietet
  - Fertig ist es, wenn eine Stunde in OBS ohne verlorene Bilder läuft
- **Sony FX3:** über HDMI an der Cam Link oder direkt per USB. Die Kamera kann sich selbst als USB-Webcam melden, dann gilt derselbe UVC-Treiber. Welche Auflösung sie so liefert, am Gerät prüfen
- **Rode Wireless GO:** der Empfänger meldet sich als USB-Mikrofon und kommt mit USB-Audio, sonst geht der Klinkeneingang. Am Gerät prüfen
- **GoPro direkt am Kabel, ohne Zusatz-App (Mini, 30.12.2026):** anstecken, dann steht sie als Kamera in jedem Programm
  - **Modelle:** HERO 8 bis 13 Black, [laut GoPro](https://community.gopro.com/s/article/GoPro-Webcam?language=en_US) die einzigen. Bei 8 und 9 muss an der Kamera „GoPro Connect“ statt „MTP“ eingestellt sein, das sagt NyuOS, wenn es fehlt. Zum Testen da: HERO8 Black, wahrscheinlich auch eine HERO9 (Mini, 31.12.2026)
  - **Technik:** Sie meldet sich nicht als Webcam, sondern als kleines Netzwerk am USB-Kabel (NCM). Ihre Adresse ergibt sich aus den letzten drei Ziffern der Seriennummer. Über HTTP wird sie gestartet und eingestellt, das Bild kommt als MPEG-TS über UDP oder bei neueren per RTSP, siehe [GoPros Beispielcode](https://github.com/gopro/OpenGoPro). Übernommen wird davon nur, wie die Schnittstelle arbeitet, kein Code, denn das Repo nennt keine klare Lizenz
  - **In NyuOS:** ein USB-Treiber für NCM, danach derselbe Weg wie bei den Netzwerkkameras. Das kleine Netz ist nur für den Kameradienst da: Es gilt nie als Internetverbindung, und andere Programme erreichen es nicht. Die Firewall fragt dafür nicht
  - **Einstellen:** 1080p oder 720p und die Linse (Weit, Linear, Schmal, SuperView) dort, wo NyuOS alle Kameras einstellt. Hochkant und kopfüber dreht NyuOS das Bild. Sie läuft nur, solange ein Programm sie benutzt
  - **Grenzen der Kamera:** nur mit Kabel, kein Ton über den Webcam-Modus und keine Aufnahme nebenher. Als Mikrofon bleibt das gewählte Standardmikrofon. Mehrere GoPros gehen, jede bekommt einen eigenen Port
  - **Vorher am Gerät prüfen:** Verzögerung, Format, HERO 8 (die offene Schnittstelle nennt sie nicht ausdrücklich) und ob sie am Kabel genug Strom bekommt
- **Netzwerkkameras (wie unter Windows 11):** Einstellungen, Geräte, Kameras, „Kamera im Netz hinzufügen“
  - **Finden:** Kameras mit ONVIF antworten auf eine Anfrage ins eigene Netz (WS-Discovery). NyuOS probiert keine Ports durch. Kameras ohne ONVIF trägt man mit ihrer Adresse ein (`rtsp://…`)
  - **Bild:** RTSP mit H.264, H.265 oder MJPEG, das Lesen kommt mit 9.2a. Verschlüsselt, wenn die Kamera es kann, sonst steht es dabei
  - Danach ist sie eine normale Webcam für alle Programme. Name und Kennwort liegen im Speicher aus P2. Schwenken und Zoomen, wo die Kamera es anbietet
  - Bricht die Verbindung ab, verbindet NyuOS von selbst neu, das Programm behält seine Kamera
  - Erlaubnis je Programm und das Zeichen in der Leiste gelten hier genauso
- **Reihenfolge:** nach 9.3, erst UVC mit der Cam Link, dann Netzwerkkameras und GoPro nach 9.2a

### Handy als Kamera (Wunsch vom 26.12.2026)

Jedes Handy als Webcam nutzen, egal von welcher Marke, mit den Funktionen der Kamera-Übergabe (Continuity Camera) am Mac. Entwurf: `uebergabe/entwuerfe/kamera.png`, freigegeben am 26.12.2026. Gebaut ist nichts, selbst ausprobiert auch nicht.

**Was der Mac kann (nachgelesen am 26.12.2026):** [kabellos oder mit Kabel, ohne App](https://support.apple.com/102546), ab iPhone XR, mit demselben Apple-Konto auf beiden Geräten. Das iPhone bleibt gesperrt, steht von selbst in der Liste und wird automatisch gewählt, wenn es ruhig im Querformat steht. Benutzt wird die Rückkamera.

| Funktion am Mac | iPhone mit NyuOS | Android mit NyuOS |
|---|---|---|
| Kabellos | ja | ja |
| Mit Kabel | nur mit App | mit App, einige Modelle ohne |
| Ohne App | nur im Browser, mit weniger Funktionen | im Browser, einige Modelle auch am Kabel |
| Steht von selbst in der Liste | mit App | mit App |
| Startet ohne Tippen am Handy | **nein**, eine Mitteilung muss angetippt werden | nur solange die App offen ist |
| Handy darf gesperrt sein | **nein**, die App bleibt offen und zeigt ein dunkles Bild | mit App, nachdem sie gestartet ist |
| Im Bild bleiben, Hintergrund weich oder ersetzt, Gesicht aufhellen, Reaktionen | ja, rechnet der PC | ja, rechnet der PC |
| Schreibtisch zeigen | mit App, Modelle mit Ultraweitwinkel | mit App, wenn das Handy den Ultraweitwinkel für Apps freigibt |
| Mikrofon vom Handy, nur Stimme | ja | App oder Browser. Der Webcam-Modus am Kabel überträgt nach Googles Beschreibung nur Bild |
| Pause bei Anruf | ja | ja |

- **Warum das iPhone nicht gesperrt bleiben kann:** Apple lässt [Apps im Hintergrund nicht an die Kamera](https://developer.apple.com/forums/thread/855269), Ausnahmen gelten nur für Telefonie-Apps. Die Kamera-Übergabe gehört zum System. Eine freie Nachbildung ihres Protokolls war nicht zu finden, darauf baut der Plan nicht
- **Android ist freier:** Eine sichtbar gestartete App darf die Kamera [im Hintergrund weiter nutzen](https://developer.android.com/develop/background-work/services/fgs/service-types), aus dem Hintergrund starten darf sie das nicht
- **Android am Kabel ohne App:** Seit Android 14 QPR1 kann sich ein Handy [als gewöhnliche USB-Webcam melden](https://source.android.com/docs/core/camera/webcam), wenn der Hersteller es einschaltet. Das tun [Pixel und Motorola](https://www.howtogeek.com/how-to-use-android-phone-as-webcam/) und die [Galaxy-S26-Reihe](https://www.androidcentral.com/phones/samsung-galaxy/galaxy-s26-can-now-double-as-a-webcam), ältere Galaxy-Modelle laut diesem Bericht noch nicht
- **Zwei Dinge können besser werden als am Mac:** kein gemeinsames Konto nötig, und auch die Frontkamera geht

**Drei Wege:**

| Weg | Geräte | Gut für | Haken |
|---|---|---|---|
| Browser (H1) | alle | Gäste, sofort loslegen | jedes Mal scannen, Seite offen und Bildschirm an. Objektive wählt der Browser, auf dem iPhone [wechselt er sie teils selbst](https://developer.apple.com/forums/thread/776460) |
| Webcam-Modus am Kabel (H1) | einige Android-Handys | ohne App und ohne Netz | Bild ohne Ton, nur was das Handy anbietet |
| NyuOS-App (H2) | iPhone und Android | jeden Tag | muss installiert werden |

**Effekte rechnet NyuOS, nicht das Handy.** Nur so sehen sie bei allen Marken gleich aus, und jede andere Webcam bekommt sie auch. Aus dem weiten Bild schneidet der PC zu („Im Bild bleiben“), Hintergrund und Licht brauchen ein kleines Modell, das ganz auf dem PC läuft. „Schreibtisch zeigen“ ist dagegen nur Entzerren und kommt schon mit H2.

**Verbindung, abgestimmt mit „Teilen“ und „Monitorfarben abgleichen“:**

- **Eine Kopplung:** Der QR-Code, die Liste bekannter Geräte und der Schlüssel kommen aus D1. Ein gekoppeltes Handy kann teilen und Kamera sein, jede Erlaubnis steht für sich. Die Kamera ist eine dritte Art von Sitzung neben Teilen und Farben, keine sieht die andere
- **Eine App:** Die Kamera ist eine Funktion der NyuOS-App, neben Teilen, Bestätigen und Farbmessung (Abschnitt „NyuOS-App“). Ein App Clip geht nicht, denn er darf weder ins lokale Netz noch im Hintergrund arbeiten
- **Seite im Browser:** Browser geben die Live-Kamera nur auf verschlüsselten Seiten frei, die Seite von D1 ist das im Heimnetz nicht. Deshalb liegt diese Seite auf nyuos.de und verbindet sich per WebRTC direkt mit dem PC. Bild und Ton bleiben im eigenen Netz und sind verschlüsselt. Zum Laden der Seite braucht es Internet, dazu einen kleinen Vermittler, der die ersten Nachrichten weitergibt. Der Schlüssel dafür steht nur im QR-Code hinter dem `#` und erreicht den Server nie
- **Chrome** will für Verbindungen ins eigene Netz [auch bei WebRTC nachfragen](https://developer.chrome.com/blog/local-network-access). Dann kommt am Handy eine Frage mehr
- **iPhone am Kabel:** Die App ist über Apples USB-Verbindung erreichbar, wie sie [libusbmuxd](https://flutter.googlesource.com/third_party/libusbmuxd/+show/refs/heads/flutter/README.md) (LGPL) nutzt

**Was NyuOS fehlt:**

| Fehlt | Wofür | Kommt mit |
|---|---|---|
| Kameraliste für Windows-Programme: DirectShow und Media Foundation, beide von einem gemeinsamen Dienst gespeist | jedes Programm sieht das Handy als Webcam | 9.3 |
| Anmelden eigener Kameras (`MFCreateVirtualCamera`) und virtuelle Kameras fremder Programme | OBS und ähnliche | 9.3 |
| Erlaubnis je Programm, Zeichen in der Leiste, solange eine Kamera läuft | Schutz | 9.3 |
| USB mit festem Zeittakt (isochron) und Treiber für USB-Webcams (UVC) | gewöhnliche Webcams und Android am Kabel | 9.3 |
| Ton aufnehmen, Handy als Mikrofon | Ton vom Handy | 6.9 und M2 |
| H.264 lesen, möglichst auf der Grafikkarte | Bild vom Handy | 6.9, schneller mit 10.1 |
| WebRTC auf dem PC (ICE, DTLS, SRTP, Opus) | Seite im Browser | H1 |
| Bluetooth LE | Handy in der Nähe erkennen, Mitteilung auslösen | 6.12a |
| Kleine Modelle auf der Grafikkarte | Effekte | 10.3 |

WLAN braucht nur das Handy, der PC kann am Kabel zum Router hängen. Ohne gemeinsames Netz hilft das eigene WLAN aus D2, aber nur mit App oder Kabel, denn die Browserseite braucht Internet.

**Stufen**, eingeordnet in Abschnitt 6:

1. **Ohne App (H1),** direkt nach 9.3. Zuerst ein Versuch auf einem gewöhnlichen PC mit zwei iPhones und zwei Android-Handys: Verzögerung, Bildqualität, Wärme und Akku nach einer Stunde
2. **App (H2):** automatisch in der Liste, alle Objektive, Schreibtisch zeigen, Kabel für das iPhone, dunkler Bildschirm. Braucht Entwicklerkonten bei Apple und Google und einen Mac zum Bauen
3. **Effekte (H3):** für jede Kamera, nicht nur fürs Handy

**Schutz:**

- Der PC kann die Kamera nie heimlich einschalten. Am Handy ist immer zu sehen, dass sie läuft, am PC zeigt es die Leiste
- Jedes Programm fragt vor dem ersten Mal. Ohne ein Programm, das die Kamera benutzt, überträgt das Handy nichts
- Nur gekoppelte Handys tauchen auf. Aus dem Browser gilt der Code einmal und höchstens 10 Minuten bis zum Verbinden, nur in privaten Netzen
- Das Bild wird in einem Container ohne Zugriff auf eigene Dateien und ohne Internet gelesen. NyuOS speichert nichts davon

**Vor dem Bau klären:** Der Hersteller von Camo verklagt Apple wegen der Kamera-Übergabe und stützt sich auf [zwei US-Patente](https://ipfray.com/uk-app-developer-camo-files-u-s-antitrust-and-patent-lawsuit-against-apple-after-its-functionality-became-the-continuity-camera-feature/) (11,924,258 und 12,335,323). Das muss jemand mit Fachwissen prüfen. Apples Namen für die Funktionen verwendet NyuOS nicht.

**In der VM** lässt sich H1 mit einem echten Handy testen, wenn die VM aus dem Heimnetz erreichbar ist. Für die automatischen Tests spielt eine nachgebaute Gegenstelle ein festes Video ab.

### Show your phone's screen on the PC (Mini, 1 January 2027)

Mini: „Wie geil wäre das, wenn ich von meinem Handy, von meinem iPhone per AirPlay einfach auf [NyuOS] streamen kann? Das Ganze soll natürlich nicht nur für iPhone oder iPad gehen, sondern auch für Android-Smartphones und so weiter“. Mini already wrote a program for this, [UwUMirror](https://github.com/MinifyX/UwUMirror), and its technology is to be reused. Nothing is built in NyuOS yet.

**An optional feature, never installed out of the box (Mini, 1 January 2027).** It sits under "Apps › Zusatzfunktionen", one click installs it, and search finds it before it is installed (also as AirPlay, Miracast, "Drahtlose Anzeige" and screen mirroring). Without it there is no service, no open port and nothing that announces the PC in the network.

| Device | Way | What UwUMirror has today | What NyuOS needs |
|---|---|---|---|
| iPhone, iPad, Mac | AirPlay screen mirroring, with sound. The PC shows up in the Control Center, no app on the phone | own receiver in Rust: Bonjour, pairing, FairPlay, H.264, sound | reading H.264 and AAC-ELD, device discovery (mDNS, D1) |
| iPhone and others, sound only | AirPlay audio from Music and Podcasts | ALAC and AAC | ALAC and AAC decoders |
| Android with its built-in way (Mini, 2 January 2027: only see the screen, as with AirPlay) | Miracast, called "Smart View", "Cast" or "Wireless display" depending on the phone. No developer options, no debugging, nothing to install | receiver of our own, see PM3. Needs a Wi-Fi card in the PC, because phones connect directly to it (Wi-Fi Direct) |
| Android phones without Miracast, such as Pixels | a small NyuOS app on the phone, over the existing network. It uses [Android's own screen capture](https://developer.android.com/media/grow/media-projection), Android asks each time. Their built-in way is Google Cast, and as far as we know senders accept only receivers with a certificate from Google. To be checked before the app is built | app and the UwUCast receiver (PM4) |
| Windows PCs | Miracast (Win+K) | borrows the receiver built into Windows, so there is **nothing to take over** | our own receiver, over the existing network (PM5) |
| Another PC | UwUCast, from UwUMirror to UwUMirror | Windows sends, all systems receive | H.264, sending also needs an encoder |

**Steps**

| No. | Step | Depends on |
|---|---|---|
| PM1 | Clickable mockup: install it, the phone appears, full screen, in a window, paused, pairing. **Approved by Mini on 2 January 2027, build it like that** | done |
| PM2 | AirPlay from iPhone, iPad and Mac, picture and sound | L4 and mDNS from D1. A network cable on the PC is enough, only the phone needs Wi-Fi |
| PM3 | Android: Miracast receiver for phones, and the small app for phones without it. **No control with mouse and keyboard, no `adb`, no scrcpy** (Mini, 2 January 2027) | L4, Wi-Fi with Wi-Fi Direct (6.12b) for Miracast. The app needs only the network and PM4, so it can come first |
| PM4 | UwUCast between PCs | PM2 |
| PM5 | Miracast from Windows PCs over the existing network: they can [send that way](https://learn.microsoft.com/en-us/surface-hub/miracast-over-infrastructure), also over a cable | H.264 (L4) and mDNS |

- **An early trial comes before PM2:** UwUMirror as it is, on NyuOS. It is a Windows program, so it shows what is missing. Its window needs WebView2 (9.3), our own version gets a window of NyuOS instead
- **Real phones first.** UwUMirror's AirPlay part was only tested against simulated phones, according to its README. Before anything is ported, Mini's iPhone has to work with UwUMirror on Windows
- **License:** UwUMirror is AGPL-3.0, NyuOS is "GPL 2 or later". Mini can release the parts Mini wrote under our license too. The FairPlay part (playfair, from UxPlay) is someone else's and GPL 3, so it never goes into the kernel or our shared libraries. The feature stays a program of its own in a package of its own
- **The FairPlay part is shipped with it, provided it works (decided by Mini, 1 January 2027).** It stays in the separate package under its own license. AirPlay and FairPlay are rebuilt from observation, Apple has not approved it, and it may stop working with any iOS update. H.264 and AAC follow what L4 decides
- **Google Cast is open:** apps check that a receiver is a genuine Cast device. To be looked into, not promised
- **Protection:** off until switched on, only in private networks, never in public ones. A new device asks on the PC or needs a code from the screen, known ones can be removed. While something is shown, the bar says so, and one click ends it. The receiver runs in a sandbox without your files, because it reads foreign data. Nothing is recorded and nothing leaves your own network

### Send the PC's screen to a TV (Mini, 1 January 2027)

Mini: „Es wäre richtig, richtig geil, wenn ich meinen [NyuOS]-Rechner einfach so mit jeglichem Apple TV, Miracast-Device und so weiter und so fort einfach connecten könnte“, also with Google Cast: „Wenn du das quasi direkt mit einbauen könntest, dass ich mich mit jedem connecten kann und dann meinen Bildschirm teilen kann.“ This is the opposite direction of the section above. Nothing is built.

**Part of NyuOS itself,** because Mini wants it built in. The section above, receiving, stays an optional feature. One list for everything: a tile in the control center shows every TV, stick and PC nearby, no matter which technology it speaks. NyuOS picks the right one by itself.

| Target | Technology | What is there | What is missing |
|---|---|---|---|
| Chromecast, Google TV, TVs with Google Cast | Cast Streaming | [Open Screen](https://chromium.googlesource.com/openscreen/+/HEAD/cast/streaming/README.md) from Chromium, BSD-style license, with a sender. Receivers have to understand VP8 and Opus | a VP8 and an Opus encoder, mDNS. **No H.264 and no Wi-Fi needed** |
| Windows PCs, Surface Hub, Xbox | Miracast over the existing network ([MS-MICE](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/wireless-projection-implementing-over-existing-network)) | documented by Microsoft, also works over a cable | an H.264 encoder, mDNS |
| TVs and sticks with Miracast | Miracast over Wi-Fi Direct | [GNOME Network Displays](https://github.com/GNOME/gnome-network-displays) works with several TVs. It is GPL 3: read, take no code | Wi-Fi Direct (6.12b), an H.264 encoder |
| Apple TV, TVs with AirPlay | AirPlay screen mirroring | no proven free sender found. [pyatv](https://github.com/postlund/pyatv) (MIT) shows pairing, a [trial from 2020](https://github.com/rabits/wlroots-airplay-screen-mirror) (Apache-2.0) only the old protocol | an H.264 encoder, pairing by PIN, much of our own research |
| Another NyuOS | UwUCast | sender and receiver from UwUMirror | PM4 |

| No. | Step | Depends on |
|---|---|---|
| ST1 | Clickable mockup: done and **approved by Mini on 2 January 2027**, build it exactly like that (`bildschirm-teilen*` in NyuOS-Design under `entwuerfe/2027-01-02`) | nothing |
| ST2 | Google Cast, picture and sound | mDNS (D1), VP8 and Opus encoders |
| ST3 | Miracast over the existing network | H.264 encoder, license question from L4 |
| ST4 | Apple TV and AirPlay | ST3, and a trial whether current devices accept us |
| ST5 | Miracast over Wi-Fi Direct | 6.12b |

- **What to share:** the whole screen, a single window, or the TV as an additional screen. Sound plays on the TV, switchable
- **Protection:** NyuOS only looks for devices while the list is open. Nothing is sent before you choose a device. While sharing, the bar shows it all the time, one click stops it. Notifications, passwords and windows marked as private are left out, as in streamer mode. Miracast may run unencrypted, the list says so then
- **Speed:** encoding on the processor costs time. Measure first at 1080p, 4K needs the graphics card (L8)
- **Honest limits:** films with copy protection will probably stay black on the TV. "Any device" is the goal, and every model that was really tried goes into a list
- **Testing:** needs real devices. Which ones Mini has is still open

### Watch what a program asks for (Mini, 2 January 2027: „Ja rein da“)

A recorder for system calls as a real tool in the Admin Center. It shows live what a Windows program wants from NyuOS and where it gets stuck. We need the same when programs do not start: it found the faults of Git Bash. Nothing is built for users yet, only a temporary log for our own trials.

- **Simple view first:** a sentence instead of numbers, such as "waits for a file that does not exist" or "asks for a function NyuOS does not have yet". The full list with calls, arguments, results and duration is under "Show more"
- **Start and filter:** from the message when a program closes by itself, by right-click on a program, or for a running one. Filter by files, registry, network, errors only, and what takes long
- **Report for everybody:** one click makes a file for a compatibility report: program, version, what is missing, where it stopped. User names, folders, window titles and addresses are replaced, contents and keystrokes are never in it. You see everything before it is saved. NyuOS sends nothing by itself
- **Protection:** only your own programs, those of others and services only as administrator. Protected programs and password fields are left out. A program can tell that it is being recorded, we do not hide it
- **Speed:** costs nothing while it is off apart from one check. While it runs, the program gets slower, the window says so. Measure both

| No. | Step | Depends on |
|---|---|---|
| SR1 | Clickable mockup | nothing |
| SR2 | Recorder in the kernel with its own buffer, one program at a time, attack tests | nothing |
| SR3 | Window in the Admin Center, filter, sentences for the most common cases | SR2 |
| SR4 | Report without private data, entry in the message about a closed program | SR3 |

### A sandbox for every program, as a choice (Mini, 2 January 2027)

Mini wants it optional: „Ich glaube, wenn wir die Sandbox optional machen würden, dann würde es besser“. Many older Windows programs do not expect to be locked in and break. Nothing of it is built. The basis is there: AppContainer with its own identity, folders and network rules (9.1).

- **Off at first, one switch per program.** On the page of a program in the settings, by right-click, and as a choice when installing. Apps that always run locked in on Windows too (UWP) and browsers with a sandbox of their own keep theirs
- **Overview for all programs, with or without the sandbox:** which files, camera, microphone and network each one is using now, and what it used lately. This stays on the PC
- **Locked in means:** own folder for its data, other folders only after asking, camera, microphone and network one by one
- **When a program breaks because of it,** the message says so and offers to allow just what was missing, or to switch the sandbox off
- **Speed:** rights are already checked whenever a file is opened, so calculating and graphics should hardly change. Programs that open very many small files could get slower. Not measured yet, measure before promising anything

| No. | Step | Depends on |
|---|---|---|
| SB1 | Clickable mockup: switch, questions, overview | nothing |
| SB2 | Overview of who uses what | the question for the microphone exists, files and camera have to be recorded |
| SB3 | Switch for programs, own folder, questions for folders | AppContainer (9.1) |
| SB4 | Hint when something fails because of it, choice when installing | SB3 |

### Compatibility profiles for programs (Mini, 2 January 2027: „kann man reinmachen auf jeden Fall“)

NyuOS remembers what a Windows program needs in order to run and applies it at the next start by itself. Nothing is built.

- **What a profile can hold:** the Windows version the program is told, scaling, drawing with or without the graphics card, how many processor cores it sees, arguments for the start, and whether the optional sandbox is off for it
- **By itself:** if a program closes right after the start, the message offers to try a suitable profile. If it works then, NyuOS keeps it. Every change is listed on the page of the program and can be undone one by one
- **Profiles for known programs** come signed with updates. They name the program by file and maker, not by its name alone. What you set yourself goes first, and nothing about your programs is sent anywhere
- **The real fix goes first.** A profile is for what is peculiar to one program. A missing function of NyuOS is built, not hidden behind a profile. Each profile of ours says why it exists, and goes once it is no longer needed
- **Never:** switching off protection without asking, telling a game that it runs on Windows when it checks for cheating, or getting around a licence check

| No. | Step | Depends on |
|---|---|---|
| KP1 | Clickable mockup: page of a program, offer in the message | nothing |
| KP2 | Store profiles per program and apply them at the start | nothing |
| KP3 | Offer one after a failed start, keep what works | KP2, goes well with the recorder (SR2) |
| KP4 | Signed list for known programs | signed updates (8.3) |

### App catalog: what runs on NyuOS (Mini, 2 January 2027: „super geil“)

Mini: „Das könnte man natürlich auch auf der Webseite dann anzeigen in einer eigenen Seite mit App-Katalog. Wie dieses Proton DB quasi.“ A list of Windows programs with an honest answer to whether they run, in the system and on a page of its own on nyuos.de. Nothing is built.

- **Each program shows** a picture from NyuOS, the version tried, the version of NyuOS, the date, what works, what does not, and the hardware if it matters
- **Four levels in plain words:** runs well, runs with limits, starts only, does not run yet. Never tried is a level of its own. The level comes from the newest reports, an old "runs" gets a hint after big updates
- **First our own results.** Only what we have really tried and seen, starting with the program list in this plan. No page full of empty entries
- **Then reports by everybody:** from the system with one click, together with the report of the recorder (SR4) if wanted. You see everything before it is sent, no name and no account of NyuOS needed for reading. How to stop spam and made-up reports has to be settled first. A start without a server of our own: reports come in as files through GitHub, somebody looks at them, the page is built from them
- **In the system:** the level stands next to a program in the search and when installing, with the profile that helps (KP). The list is downloaded as a whole, so nobody learns what you look up
- **No downloads of other people's programs,** only a link to the maker. Names and logos only to say which program is meant

| No. | Step | Depends on |
|---|---|---|
| AK1 | Clickable mockup for the website and the system | nothing |
| AK2 | Data file in the repository and a page on nyuos.de in all languages of the site, with our own results | nothing |
| AK3 | Level in the search and when installing | AK2 |
| AK4 | Reports by others, rules against abuse, privacy notice | SR4, Mini decides about the way |

### Restore the session, and numbers over the game (Mini, 2 January 2027)

Both off until switched on: „soll aber optional einschaltbar sein“. Nothing is built.

**Restore the session:** after a restart, windows and programs open again where they were: same place, same desktop, same folder or document. Our own programs also bring back unsaved text. Windows programs get what they register for it themselves (`RegisterApplicationRestart`), otherwise they are only started again, and NyuOS says so. Private windows, programs running as administrator and programs that closed by themselves right before are left out. Single programs can be excluded.

**Numbers over the game:** frames per second, the slowest one percent, load of processor and graphics card, memory and temperatures, small in a corner, with a shortcut. What to show and where can be chosen. NyuOS draws it itself and puts no code into the game, so it must not look like cheating. Before a protected game starts, NyuOS says what the protection thinks of overlays. A value we cannot read is missing instead of guessed.

| No. | Step | Depends on |
|---|---|---|
| SW1 | Clickable mockup for both | nothing |
| SW2 | Restore our own programs, place and desktop of all windows | nothing |
| SW3 | Windows programs that register for it | SW2 |
| LO1 | Frames, processor and memory over a game | a game that runs |
| LO2 | Graphics card and temperatures | NV1 for Nvidia, reading the sensors of the processor |

**Live captions for everything that makes a sound: very late, perhaps** (Mini: „ganz, ganz spät vielleicht“). Only on the PC itself, translation if wanted. Stays behind everything else.

### NyuOS on the TV, themes and power profiles (Mini, 2 January 2027)

Mini wants all of them built in. Nothing is built yet, apart from exporting wallpapers (WP1).

**NyuOS on the TV:** a surface for the big screen that only needs a controller: games and programs as large tiles, music, pictures and videos, search with an on-screen keyboard, sound, network, sleep and switching off. It starts by shortcut, from the control center, or by itself once a controller is connected, if you want that. One button leads back to the desktop, open windows stay as they are. It uses the same programs and settings, it is no second system. Games from different launchers appear in one list. On a handheld it can be the start screen.

**Themes:** colors, accent, wallpaper with its times of day, sounds, mouse pointer and icons for folders and our own programs in one file, applied with one click and undone with one click. Every part can be left out. A preview shows it before anything changes. **A theme contains only data, never programs or scripts,** and is checked like any other file from outside. Readability is checked too: text keeps its contrast. Animated wallpapers follow WP2 to WP4 and rest in games, on battery and while a window covers them. Sharing comes as a list on nyuos.de, off at first like all content from others, and first needs rules for copyright and for reporting. Icons and names of other programs stay as they are.

**Power profiles:** Quiet, Balanced and Full power, as a tile in the control center. Balanced is the usual one. NyuOS switches by itself, for example quiet on battery and at night, full power for a game or while exporting a video, and says which one is active and why. Your own choice goes first until you take it back. This works with the processor's own steps (Intel Speed Shift, AMD CPPC). **Fan, voltage and overclocking stay untouched.** The game mode decides who gets the time, the profile decides how fast the processor runs.

| No. | Step | Depends on |
|---|---|---|
| EP1 | Clickable mockup of all three | nothing |
| EP2 | Read what the processor can do, set the three profiles, tile in the control center. Measure speed and consumption | a real PC, a VM does not show it |
| EP3 | Switch by itself | EP2, game mode (S2) for games |
| TH1 | Theme as one file: colors, wallpaper, sounds, pointer, with preview and undo | WP1 |
| TH2 | Icons for folders and our own programs | TH1 |
| TH3 | Share and find themes | TH1, rules against abuse, Mini decides about the way |
| TV1 | Use NyuOS with a controller | controllers (SP1 to SP4) |
| TV2 | Surface for the TV: tiles, search, media, settings | TV1 |
| TV3 | Games of all launchers in one list, start screen on handhelds | launchers that run (10.2), G1 |

### Screensaver (Mini, 2 January 2027)

Mini wants the picture frame as a real screensaver. Nothing is built. **Off at first,** under "Sperrbildschirm".

- **What it shows:** your photos over the whole screen with the same choice and the same filter as the photo widgets (only real photos, no screenshots), your wallpaper with its effects, a large clock that wanders slowly, the visualizer while music plays. With several screens each shows something else, or one wide picture
- **Photos in motion:** soft transitions, portrait pictures in pairs, if wanted with place, date and clock. The main subject is never cut off. Zooming is slow, and not at all with "Weniger Bewegung"
- **When:** after a time of your choice, by moving the pointer into a corner you picked, or at once by search or shortcut. Never during films, presentations, games or while "Wach halten" is on
- **Ending it:** any key or the mouse. Whether you have to sign in afterwards is a setting, on from the start. Photos can be seen by everybody who walks by, so the same warning as for the lock screen appears
- **Saving power comes first:** after a while the screen really switches off, on battery straight away. The setting shows both times together, so that the screensaver does not keep a PC awake without need. On OLED screens nothing stays in the same place
- **Sparing OLED screens (Mini, 2 January 2027: „OLED schonen“):** one switch, on by itself when the screen says it is an OLED, the details under "Mehr anzeigen". NyuOS says "reduces burn-in", never "prevents".
  - **In the screen saver:** black ground, clock, date and cover wander slowly over the whole area, no large bright area stays, brightness sinks further after a while, pictures change more often. Also a kind "Schwarz", with the clock for a moment at another place now and then
  - **Every day, without a screen saver:** the picture moves by a few dots without being noticed, the taskbar and other parts that always stand still get a little darker when nothing happens, hiding the taskbar is offered. Never while a game, a film or a drawing program needs the exact picture
  - **The care of the screen itself** is done by the device, mostly when it is off. NyuOS reminds of it and does not get in its way
- **Screensavers made for Windows (`.scr`)** are ordinary programs. NyuOS starts them with the known switches (`/s`, `/p`, `/c`), without administrator rights, and treats them like any other program from outside

| No. | Step | Depends on |
|---|---|---|
| SV1 | Clickable mockup, with sparing OLED screens. **Approved by Mini on 2 January 2027, build it like that** | done |
| SV2 | Clock, wallpaper with effects, times, corner, signing in afterwards | nothing |
| SV3 | Photos | PW2 |
| SV4 | `.scr` files, visualizer | SV2 |
| SV5 | Sparing OLED screens, in the screen saver and every day | SV2, the kind of screen from its description (EDID) |

### Network: encrypted DNS, proxy, finding devices, Wake on LAN (Mini, 2 January 2027)

What exists: an address and DNS servers of your own for each network. What is missing is below.

**DNS, encrypted.** Questions about names go out readable today.

- **DNS over HTTPS and DNS over TLS** for each network: off, "when the server can do it", or "only encrypted", which rather finds nothing than asks openly. A choice of known services with who runs them and where, and one of your own by address. NyuOS sends nobody to a service by itself, the provider would see every question
- **A name server at home stays in charge.** If a Pi-hole or a company server answers, NyuOS does not go past it. It finds out whether this server can be asked encrypted ([DDR, RFC 9462](https://www.rfc-editor.org/rfc/rfc9462)) and then uses that. Internal names and split DNS of a VPN keep their own way
- **Manage it on one page:** servers and their order, names of your own (the page for `hosts` exists), a test field with the answer, the way it took and the time, emptying the memory. Checking signatures (DNSSEC) as a second step
- For Windows programs through the usual functions, with `Get-DnsClient…` and `netsh` later

**Proxy.**

- **By hand:** HTTP, HTTPS and SOCKS5, exceptions, not for local addresses, per network, so that the one from work does not get in the way at home. Name and password are stored encrypted
- **By itself:** settings script by address (PAC), and finding it (WPAD, over DHCP first, then DNS). Finding is on in private and company networks and off in public and unknown ones, because anybody there could slip one in. A script runs in a process without rights, with a time limit, and only learns the address it is asked about. The guard already warns of a proxy that suddenly appears
- **Companies** can prescribe it (group policy), signing in at the proxy with Kerberos or NTLM comes with the company part
- Programs get it from `WinHttpGetProxyForUrl`, `WinHttpGetIEProxyConfigForCurrentUser`, `InternetQueryOption` and the registry, all of which honestly refuse or say "none" today. Updates, curl and our own programs use the same
- The page shows which proxy is used right now, where that comes from, and tests it

**Finding devices in the network.** Today a network drive needs its name typed in.

- "Netzwerk" in "Dateien" shows computers, NAS, printers, media devices and smart home centers with sign and name, a click connects. mDNS, WS-Discovery and SSDP, so it finds what announces itself. **NyuOS never tries out ports or addresses**
- On only in private networks. Whether others see this PC is a switch of its own, off in public networks, and then no name goes out at all
- New devices can be reported on request, a device can get a name of your own. What answers is only shown, never opened by itself. The same finder serves printers, sharing, AirPlay and Home Assistant (D1)

**Wake on LAN, easy to set up.**

- **Being woken:** one switch. NyuOS sets up the network card so that only the magic packet wakes it, and checks what it can: card, cable, sleep or switched off. What has to be changed in the BIOS or UEFI is explained with the name of the board, if known, because no program can set that for all. Then a **real test**: the PC goes to sleep and a phone or a second PC wakes it, guided step by step
- **Waking others:** every device found or in "Verbindungen" can get "Aufwecken", the hardware address comes along by itself. Before connecting to a sleeping PC or NAS, NyuOS offers to wake it, in "Automationen" it is a step
- **Honest limits:** over Wi-Fi only few devices can do it, from the internet only through a router that forwards it or the phone at home, and a laptop on battery mostly not

| Step | What | Needs |
|---|---|---|
| NE1 | Clickable mockup of the four pages | nothing |
| NE2 | Finding devices (mDNS, WS-Discovery), "Netzwerk" in "Dateien" | multicast, the same as D1 |
| NE3 | Encrypted DNS and the page for it | nothing, TLS exists |
| NE4 | Proxy by hand, for system and Windows programs | nothing |
| NE5 | Proxy by itself: script and finding it | NE4, a small interpreter for the script |
| NE6 | Waking others | NE2 |
| NE7 | Being woken, with check and test | sleep on real PCs (8.4), drivers of the network cards |

NE4 belongs to the big gaps, in many companies no program gets to the internet without it.

### Screens: refresh rate, HDR and touch (Mini, 2 January 2027)

Today the PC runs with what its firmware set up at startup, a choice needs the driver for the graphics card (NV4, later AMD and Intel). The page "Bildschirm" then gets all of it, for each screen on its own.

- **Refresh rate:** every rate the screen offers, with what goes together: 144 Hz perhaps only with less resolution or another cable, and the page says so. After changing, NyuOS asks "Bleibt es so?" and goes back after 15 seconds if the picture stays black. NyuOS suggests the highest one that runs cleanly, since many screens stay at 60 Hz without being noticed. On battery it can go down by itself. Several screens run at their own rates
- **Variable rate (VRR, FreeSync, Adaptive-Sync):** off, for games, or always, with the range of the screen. If it flickers, it can be switched off for one program
- **HDR:** on, off, or only while a program or film needs it, per screen. How bright it should be: brightness of ordinary windows beside HDR, and setting it up with three test pictures (darkest, brightest, whole area bright), since what screens say about themselves is often wrong. Ordinary pictures keep their colors. What is not real HDR (HDR10, HLG, later Dolby Vision) is called that way. Screenshots of HDR look right
- **The rest of the page:** resolution, scaling, rotation, color depth and range, color profile, night light, brightness over DDC/CI. Which cable and which standard is in use, in plain words
- For programs through `EnumDisplaySettings`, `ChangeDisplaySettingsEx`, `DisplayConfig…`, `IDXGIOutput6` and the color spaces of DXGI

**Touch screens.**

- **Setting one up:** NyuOS recognizes it by itself. With several screens you touch each one once, so that it knows which touch belongs to which. Calibrating with a few points if a finger lands beside its place, putting back with one click, going back by itself if nobody answers
- **Settings:** on and off, showing touches, long press as a right click, gestures with two to four fingers and from the edges, size of the targets, ignoring the palm beside a pen, left- or right-handed. A test area shows all fingers at once
- **Everywhere:** on-screen keyboard when no real one is there, larger targets in tablet mode (section "Convertibles und Tablets"). Programs get `WM_POINTER`, `WM_TOUCH` and, if they know nothing of it, a mouse

| Step | What | Needs |
|---|---|---|
| BS1 | Clickable mockup of the page, with HDR and touch | nothing |
| BS2 | Resolution and refresh rate, asking and going back | NV4 |
| BS3 | VRR | BS2 |
| BS4 | HDR with setting up | BS2, color profiles (F1), 10 bit drawing in the kernel |
| BS5 | Touch over USB, setting up, gestures | a driver for USB-HID touch, QEMU can imitate one |
| BS6 | Touch over I2C in laptops | real devices |

Game controllers have their own section with the steps SP1 to SP4.

### Shader cache (Mini, 2 January 2027)

Games and programs bring their shaders in a form that the driver first has to translate for the graphics card. Keeping the finished result avoids stutter and shortens loading. Mini wants a way to manage it.

- **By itself:** one store for the whole system, shared by Direct3D (through DXVK), Vulkan and OpenGL. It is kept apart by graphics card, driver version and program, so a new driver never gets old results. What belongs to an old driver or a removed program is cleaned up
- **An upper limit** that depends on the drive, can be changed. What has not been used for longest goes first
- **To see and do:** in "Speicherplatz" a row with the size, behind it each game with its share, "Leeren" for one or for all. The page says that the next start then takes longer. If a game shows wrong pictures or crashes in the driver, NyuOS offers to empty just its store
- **Translating ahead** while a game is installed or updated, only where the game brings a list of its shaders, paused while playing and on battery
- **Safe:** each account has its own store, a program only reaches its own part, and a damaged entry is thrown away instead of used
- Programs that keep a store of their own keep it, NyuOS shows it only if it knows the place
- Steps: **SC1** row and page as a mockup · **SC2** store, limit and emptying, together with NV and DXVK (L8) · **SC3** translating ahead

### Battery, health of drives, print queue (Mini, 2 January 2027)

**Battery use by program.** Settings, "Energie":

- The course of the last 24 hours and of ten days: charge, when it was charging, screen on, sleep. A click on a stretch shows what ran then
- **For each program:** its share, in use or in the background, and what it came from: processor, screen, network, graphics, sound, keeping the PC awake. Laptops measure only the whole, so the shares are an estimate, and the page says that. On a PC without a battery the same page shows what uses power
- **Doing something about it:** a program that needs a lot in the background can be held back or stopped there. A notification only if one stands out clearly, not each time
- **The battery itself:** how much of its first capacity is left, charging cycles, time left from real use, stopping at 80 percent where the device can do it. Energy saver by itself at a chosen level
- Steps: **BA1** clickable mockup · **BA2** counting for each program (the network page and "Wohlbefinden" count already) · **BA3** battery values through ACPI · **BA4** limits for charging, per maker

**Watching the health of drives.** Always on, nothing to set up:

- NyuOS reads the values of SSDs (NVMe health log) and hard disks (SMART), also behind USB where the case lets them through, rarely and without waking a sleeping disk
- **A clear word instead of a table:** "Alles gut", "Im Auge behalten", "Jetzt sichern". What counts are values that really announce a failure: reallocated and pending sectors, uncorrectable errors, spare area and wear of an SSD, its own warning, temperature. The exact numbers and their course are under "Mehr anzeigen"
- **If something is wrong, a notification that stays,** with the name of the drive, what is on it and two buttons: back up now (section "Sicherung") and show what is affected. In companies also as an entry in the event log and in the admin center
- **Honest:** many drives fail without a warning, so "Alles gut" is no promise and no replacement for a backup
- For programs through `DeviceIoControl` (`SMART_RCV_DRIVE_DATA`, `IOCTL_STORAGE_QUERY_PROPERTY`) and WMI. Steps: **HD1** clickable mockup · **HD2** reading and judging, with imitated bad values in QEMU · **HD3** notification and course. HD2 comes together with the drivers for drives (8.2a)

**Print queue.** In "Drucken und Scannen" and by a click on the printer in the info area while something is printing:

- All jobs of all printers: name, program, pages, how far, and why one is waiting ("Papier fehlt", "Drucker ist aus"). Pause, go on, cancel, print again, change the order, move to another printer of the same kind
- One job that hangs never blocks the others, and cancelling really removes it. After a restart waiting jobs are still there. Everybody sees their own jobs, administrators all of them
- Windows programs see the same queue: `EnumJobs`, `GetJob`, `SetJob`, and the window of `printui`. Companies get it in `printmanagement.msc`
- Steps: **DQ1** clickable mockup · **DQ2** queue in the service "Drucken", together with the printing steps · **DQ3** functions for programs

### Icons on the desktop: sort, hide and more (Mini, 2 January 2027)

Mini: sort by itself, hide, „und was kann man da noch so machen?“. Arranging by hand, renaming, copying and deleting work since 24 December 2026. Mini wanted further ideas taken in as well, the mockup shows them and Mini decides on each there.

- **Sort:** once, or always by itself, by name, kind, size, date or last used, folders first. Snap to a grid or place freely. Where it starts (left, right, top) and how tight. Turning off "always" brings back the places from before
- **Hide:** all icons by menu or shortcut, or with a double click on an empty spot, which is off at first so nobody loses them by accident. Or by themselves after a while, and while sharing the screen or presenting. Single ones too. Hidden is not deleted, and a small hint says how they come back
- **Smaller too (Mini, 2 January 2027, after the mockup):** icons from 24 to 128 points, by slider, number, or Ctrl and the wheel, and the distance of the grid on its own, from very tight to wide. Nothing overlaps: the tightest grid follows the size of icon and name, names are shortened before they cover a neighbor
- **Further ideas:** stacks by kind that open with a click · areas with a name that can be rolled up and take in files by rule ("pictures go here") · a place for each icon per screen, which stays when a screen is unplugged and comes back · save and restore an arrangement · tidy up: shows what has not been opened for months and moves it to a folder, only after asking and with undo · text readable on every wallpaper
- Nothing ever moves files by itself, areas and stacks only change what is shown

| Step | What | Needs |
|---|---|---|
| DI1 | Clickable mockup. **Approved by Mini on 2 January 2027**, with smaller icons, a tighter grid and areas that roll up cleanly | done |
| DI2 | Menu with sorting, grid, size, hiding | DI1, in `os/windows/dateien/src/desk.rs` |
| DI3 | Places per screen, saving an arrangement | DI2 |
| DI4 | Stacks and areas | DI2 |

### The PC in Home Assistant (Mini, 2 January 2027)

„NyuOS soll eine eigene homeassistant Anbindung bekommen.“ Home Assistant sees the PC as one device. „Jede einzelne Option soll auch vom Rechner aus ausschaltbar sein.“

**Wished for by Mini:** switching on and off, host name and IP address, media control, locking, energy use, switching the screen off.

- **On:** Wake on LAN, sent by Home Assistant (NE7 sets the PC up for it). **Off, restart, sleep:** through the connection. Unsaved work asks on the PC first, with a time limit that can be set. A waiting security update is installed then, as always
- **Media:** a real player with title, artist, cover, position, play, pause, next, volume and sound output. The same source as the media keys and TL5
- **Lock:** always possible. **Unlocking from outside never exists,** not even as a switch
- **Screen:** off, on and brightness, each screen separately where it can do that
- **Energy:** watts now and kWh for the energy page of Home Assistant. On a battery it is measured. Otherwise the processor and the graphics card report what they use and the rest is estimated, and it says so. For the whole PC a plug with a meter is right; its value from Home Assistant can be shown in NyuOS instead

**In addition, all of it chosen by Mini (2 January 2027, „Dabei haben“):**

- Is somebody at the PC: active, idle since, locked. Good for the light and the heating
- Microphone or camera in use, "in a call", for a light at the door. Only yes or no, never which program
- Full screen or game running, sharing the screen
- Battery: level, charging, time left, and a charging limit
- Load of processor, memory and graphics card, temperatures, free space, health of the drives (HD2)
- Updates waiting, last backup, with a button to back up now
- Notification on the PC with picture and buttons, reading a text aloud
- Do not disturb, dark mode, night light, wallpaper, volume and mute of the microphone
- Own buttons: start a program or an automation of NyuOS that was released for it. Never free commands or a path from outside
- Keys on the PC that trigger something in Home Assistant

**What PC and home do together (eleven ideas, „Alle mit reinnehmen“, Mini, 2 January 2027).** Each one has its own switch and is off at first:

- **Doorbell:** the live picture of the camera as a small card, with "Tür öffnen" if wanted. That works only while the PC is unlocked
- **Presence:** the PC locks when your phone leaves the house and wakes up when it comes back. It stays locked, coming home never unlocks it
- **Scenes:** a scene of the home can also switch things on the PC, for example do not disturb and the sound output, and the other way round
- **Light to match the screen:** lamps behind the monitor take its colours. The PC works out the colours itself and sends only them, never the picture. Protected pictures count as black
- **Timers and alarms** run on the speakers in the house too
- **Sockets go along:** monitor, speakers and lamp go off with the PC. The socket of the PC itself never while it runs, NyuOS asks which one that is
- **Saving power:** big updates, backups and charging wait for solar power or a cheap hour, at most as long as you allow. Security updates never wait for it
- **Warnings that get through:** smoke and water detectors also show during games and "Nicht stören", as the level "Notfall" (see "Notifications with a priority"). Chosen per detector, and it says that this does not replace the detector
- **Reminder when switching off:** "Das Fenster im Büro ist noch offen", switching off goes on with one click
- **Several PCs:** all PCs with NyuOS in the house, see, lock or switch off, for example "Alles aus" when leaving. Each PC decides for itself what it allows
- **Done messages:** a finished printout or a long copy is told to the phone or a speaker. File names only if wanted

**The page on the PC:** **An extra that has to be installed (Mini, 2 January 2027):** "Smart Home" is not there from the start. It is found in the search and under Settings › Zusatzfunktionen, can be removed again completely, and after installing everything is still off until you switch it on. Without it no service runs and no port is open. Then there is Settings › Network › Smart Home, with Home Assistant and „Andere Programme“. Groups "Zeigen" and "Steuern", a switch for each single thing with the value Home Assistant gets right now. What is switched off is not sent and disappears there; a command for it is refused by the PC itself, not only hidden. At the top "Alles anhalten", below it the last commands with time. Off in public networks. A company can forbid it.

**Open for other systems (Mini, 2 January 2027):** „Es soll quasi einen Endpunkt mit eigener Dokumentation geben sodass man eine eigene Software Integration dafür bauen kann“. So the interface comes first, and Home Assistant is only its first user. It gets nothing that others do not get too.

- **Interface:** HTTP with JSON for asking and commanding, WebSocket for everything that changes by itself. Described as OpenAPI, the messages as AsyncAPI, so that others can generate their code from it
- **Linking:** the program asks, the PC shows a code and who is asking for what, you choose the single permissions. Every program has a key of its own with rights of its own, the time of its last use and "Trennen". A key can also be made by hand for scripts. Keys are shown once and stored only as a check value
- **Always:** encrypted, the certificate is checked through the code at linking. Only in the own network, off in public ones. Limits against trying codes and against floods. No command that runs free text, a path or a script, no reading of files, no unlocking
- **What is switched off** is missing for everybody, and a program can ask which abilities there are. So an integration keeps working when something is switched off
- **Documentation:** on nyuos.de in German and English, with examples to copy (curl, Python, JavaScript, Node-RED) and every ability with its permission. The same pages are on the PC and fit its version, with "Ausprobieren" against the own PC
- **Stable:** the version is in the address. New things are added, nothing is taken away within a version, an old version stays for at least 12 months after the next one
- **Test device:** a small program for Windows, Linux and macOS that behaves like a PC with NyuOS, so that one can build an integration without having NyuOS
- **Without programming:** MQTT for openHAB, ioBroker, Homey and others, and an address that NyuOS calls when something happens (webhook)
- The documentation, the description files and the examples may be used freely, also in closed programs (licence to be chosen at the step, proposal MIT or Apache-2.0)

**How (looked up on 2 January 2027):**

- Apps that register with Home Assistant like a phone can only bring [sensors](https://contributors.home-assistant.io/companion/mobile-app-api/sensors/), no buttons or players. [MQTT](https://www.home-assistant.io/integrations/mqtt/) can do buttons, switches and sensors, but no player, and needs a broker. A player needs [an integration of its own](https://contributors.home-assistant.io/core/entities/media-player/)
- So NyuOS gets its own integration for Home Assistant, in a repository of its own. Home Assistant finds the PC by itself (mDNS), the PC shows a code, done. Only in the own network, encrypted, without a cloud. MQTT is the second way for those who do not want to install anything, without the player
- The PC offers it in a process of its own with few rights. It can only do what is switched on. The link can be ended from both sides
- The widgets use the other direction, NyuOS signed in to Home Assistant

| Step | What | Needs |
| --- | --- | --- |
| HA1 | Clickable mockup: linking, the page with all switches, other programs and keys, documentation, what it looks like in Home Assistant | nothing |
| HA0 | The interface described and documented, before code is written: OpenAPI, AsyncAPI, permissions, test device | nothing |
| HA2 | Interface and integration: link with a code, name, address, on and off, lock, restart | HA0, mDNS (D1) |
| HA3 | Sensors: somebody there, battery, load, space, updates, energy | HA2, BA2, HD2 |
| HA4 | Player and screen | HA2, TL5 |
| HA5 | Notifications, own buttons, keys | HA2, automations |
| HA6 | Switching on | NE7 |
| HA7 | Second way over MQTT, webhooks | HA3 |
| HA8 | Doorbell, warnings that get through, reminder when switching off, sockets, scenes | HA5, widgets |
| HA9 | Presence, timers in the house, done messages, several PCs | HA5 |
| HA10 | Saving power, light to match the screen | HA3, X steps, backup |

### Notifications with a priority (Mini, 2 January 2027)

„Wichtig wäre mir wenn wir generell Benachrichtigungen mit Priorität in NyuOS rein bringen nicht nur für Smart Home“. So far every notification is equal: it is shown, or "Nicht stören" holds it back. Four levels for the whole system:

| Level | What it does | For example |
| --- | --- | --- |
| Leise | only in the list, no picture, no sound, no number | news, "update installed" |
| Normal | the pill for a moment, waits during "Nicht stören", games and full screen | messages, a finished download |
| Wichtig | stays until you have seen it, may come through "Nicht stören" if you allow it | the door bell, an appointment, a call, the battery is nearly empty |
| Notfall | always comes through, over everything, with its own sound, until you answer | smoke, water, a drive that is failing, the battery is empty now |

- **You decide, not the program:** a program proposes a level, at most "Wichtig". It starts with "Normal", and NyuOS asks once in the notification itself whether it may be important. Per program, and where a program has kinds of notifications, per kind
- **"Notfall" is only for the system and for what you chose yourself,** such as a detector in Smart Home. No program can give it to itself. This list is short and visible on one page
- **People:** mails, calls and messages from chosen people can be "Wichtig", no matter which program
- **"Nicht stören"** shows what may come through. Set by time, while a game runs, while sharing the screen and with the focus time. While sharing, an important one shows without its content
- **Misuse:** whoever reports as important too often goes back to "Normal", and NyuOS says so. In the notification "Weniger wichtig" and "Leise" are one click away
- **Nothing is lost:** what was held back is in the list, the important ones at the top. After a game or after "Nicht stören" there is one summary, not twenty pictures
- **Repeating:** an important one comes again once if nobody was at the PC. An emergency repeats until it is answered
- **For everybody:** level is never only a colour, also a sign and a word. The emergency sound is its own and can be replaced by a picture that changes slowly, never by flashing
- **Lock screen:** important ones without content, emergencies with content. Each can be changed
- **Windows programs:** what they say about it is used: toasts with the scenario reminder, alarm, call or urgent, and the priority "high". They become "Wichtig" at most, and only after your yes
- **Smart Home and automations** use the same levels, also over the open interface

Built on what is there: `NyuNotify`, `news.rs`, the pill, `EVENTS` for the sounds.

| Step | What | Needs |
| --- | --- | --- |
| NT1 | Clickable mockup: the four levels, the page for programs and people, "Nicht stören", the summary | nothing |
| NT2 | Levels in the kernel and in the list, system notifications sorted into them, the page | NT1 |
| NT3 | What Windows programs ask for, the question, kinds of notifications | NT2 |
| NT4 | People, repeating, summary, lock screen | NT2 |

### What the icons in the taskbar can do (Mini, 2 January 2027)

None of it is built yet. Everything works for Windows programs through the interfaces they already use, and for our own ones the same way.

- **Jump lists:** a right click on an icon shows recently opened and pinned files and the tasks of the program, for example "New window" or "New private window" in a browser. Pinning and removing single entries. Nothing is shown that the history was told to forget, and the list can be switched off. `ICustomDestinationList`, `IApplicationDestinations`, `IApplicationDocumentLists`, `SHAddToRecentDocs`
- **Progress at the icon:** copying, unpacking, downloading. Running, paused, failed and "no idea how long" look different, not only by color. `ITaskbarList3::SetProgressValue` and `SetProgressState`, and "Dateien" reports its own jobs
- **Window previews:** hovering shows the live picture of every window of the program, a click opens it, a cross closes it, hovering over a picture shows the window in its place. Windows that forbid pictures of themselves stay empty. With the keyboard too. `DwmRegisterThumbnail`, `DwmSetIconicThumbnail`, tabs of a program through `RegisterTab`
- **Media control in the preview:** cover, title, back, play, forward under the picture of the player. Buttons of a program through `ThumbBarAddButtons`, otherwise from `SystemMediaTransportControls`, the same source as the pill and the media keys
- **Counters at the icon:** unread messages as a number, more than 99 as "99+". From `SetOverlayIcon`, the badges of `BadgeUpdateManager` and our own programs. Can be switched off for each program, and "Nicht stören" keeps them still. NyuOS never guesses a number

- **Several screens (Mini, 2 January 2027):** the same taskbar on every screen, that is how it is at first. To choose: open programs only on the bar of the screen where their window is, and dragging a window over takes the icon along. Or a bar of its own for each screen, with its own pinned programs, place, size and clock. Or a bar only on the main screen. If a screen is unplugged, its icons come to the main one and go back later

| Step | What | Needs |
|---|---|---|
| TL1 | Clickable mockup of all of it. **Approved by Mini on 2 January 2027, build it exactly like that** (NyuOS-Design, `entwuerfe/2027-01-02/leiste-ausprobieren.html`), with the question for the password of an archive and two screens | done |
| TL2 | Progress and counters: `ITaskbarList3` and the kernel side at the icon | Git Bash merged |
| TL3 | Jump lists | TL2 |
| TL4 | Window previews with closing and keyboard | nothing else |
| TL5 | Media control, with the media keys | `SystemMediaTransportControls` (U7) |
| TL6 | Bars for several screens | several screens at all (NV4, or the virtual card in the VM) |
| TL7 | Pin programs to the taskbar and tell programs about it (Mini, 2 January 2027: browsers keep asking whether they may be pinned). Until now only the start menu can pin. Pinned ones stay in the bar when closed, right click and dragging, order is kept per account. Programs learn it through `Windows.UI.Shell.TaskbarManager` and the folder `User Pinned\TaskBar`. If a program wants to pin itself, NyuOS asks once and remembers a no | nothing, in work, goes before the extras |

TL2 and TL3 belong to the big gaps for Windows programs (Spotify, Discord, browsers and Office use them) and come before the extras.

### Wallpaper that follows the weather (Mini, 2 January 2027)

Mini: „ich hätte gerne auch diesen Hintergrund, der sich mit Tageszeit und Wetter ändert“, for everybody with the effects that exist, and also for our own dynamic pictures, „dass nicht jedes Mal bei Regen das gleich aussieht [...] sondern 'n bisschen natürlicher“. The time of day is built, the weather is not. Off at first.

- **With any wallpaper:** the effects that can already be laid on a picture (snow, rain, fog, leaves, wind, lightning, stars) come and go with the weather outside. In the editor you choose which weather brings which effect, and paint where it lies. So rain can run only behind the window in your picture
- **Our own pictures get more:** for Brouwersdam and L'Escala a cloudy, a rainy, a foggy and a snowy version, each through the times of day, blended softly as now. Overcast light is flat and grey, so an effect on top of a sunny picture is not enough
- **Never twice the same:** several pictures for each kind of weather, and the effect itself is put together anew: strength, size of the drops, direction from the real wind, density of the clouds, how long a shower lasts. Drizzle, steady rain and a thunderstorm look different. Changes take minutes, as outside. The same picture does not come on two days in a row
- **Lightning stays gentle:** only a glow far away, never flashing, and none with "Weniger Bewegung"
- **Cheap:** still in games, full screen, on battery and while a window covers it. Without motion the picture alone changes
- **Where the weather comes from:** only when this or a weather widget is on. NyuOS asks a weather service about a rough place, without account or identifier, at most every half hour, and the page says which service and what it gets to know. The place is the one set for the sunrise, typed in by hand if you like. One source for wallpaper, widget and Home Assistant, whose own weather can be used instead. Which service, is decided by licence and privacy, for example the open data of the German weather service. Without internet the time of day goes on alone, NyuOS does not make up weather
- **Rather too little than too much (Mini, 2 January 2027, after looking at the mockup):** with a clear sky the rays of light were „viel zu übertrieben“, so it is just the picture, at most a soft light. Drops on a pane must not stick: they grow, a few run down, take others along and leave a trail. And everything keeps its size by distance: on the sea far away no single drops are visible, the water only gets dull and rough under veils of rain. Rain and thunderstorms leave **puddles** (wish of Mini): flat ground gets dark and wet, puddles grow in its hollows, mirror the sky and dry slowly afterwards. Snow must look like snow that lies: a closed soft blanket on flat ground, caps on stones and bushes, dark wet edges at the water, nothing splashed about. The mockup looked wrong there, a generated picture of the same place in snow serves as the pattern for it
- **"Look at it now"** shows every weather at every time of day
- New pictures are generated from Mini's own photos as before and checked by eye: no people, the main subject whole, no data about the place in the file

| No. | Step | Depends on |
|---|---|---|
| WW1 | Clickable mockup: effect per weather, strength, preview. **Approved by Mini on 2 January 2027, build it exactly like that** (NyuOS-Design, `entwuerfe/2027-01-02/hintergrund-wetter-ausprobieren.html`) | done |
| WW2 | Effects by weather on any wallpaper, chosen by hand at first | the effects on wallpapers (built) |
| WW3 | The real weather, rough place, source | WW2, choice of the service |
| WW4 | Cloudy, rainy, foggy and snowy pictures for our own places, several of each | WW3, Mini looks at the pictures |

### Holiday mode (Mini, 2 January 2027)

Mini: „so 'n Mode machen, den man anschalten kann, dass dann irgendwie, ja, nicht Easter Egg-mäßig, aber so quasi das Design irgendwie [...] überall so 'n bisschen angepasst ist“. One switch under "Aussehen", **off at first**. When it is on, NyuOS dresses up a little on its own around these days and goes back to normal afterwards. Nothing is built, apart from the falling snow on the lock screen, which can be used again.

| Day | When | What changes |
|---|---|---|
| Halloween | from a few days before until 31 October | orange and violet, fog and bats in the distance, the evening comes a little darker |
| St. Nicholas | the evening of 5 December and 6 December | a boot by the clock with something in it |
| Christmas | 1 to 26 December | snow on the lock screen, a little snow on the edge of the bar, a string of lights, warm colors, a small door for each day in the calendar |
| New Year's Eve and New Year | 31 December and 1 January | fireworks at midnight on desktop and lock screen, sparks at the ring of the logo. **Countdown (Mini, 2 January 2027):** from 23:59 on, the last ten seconds large, at midnight „Frohes neues Jahr“ with the new year. On the desktop it lies under the windows, a game or a full screen is never disturbed. The clock must be right for it, so without a checked time there is no countdown. **After that a huge firework (Mini, 2 January 2027: „wirklich so unfassbar viel Feuerwerk, das richtig geil aussieht“):** a show of waves with a finale that fills the sky, many kinds of shells, smoke, light on houses and water. No hard flashes over the whole picture, a key or a click ends it on the desktop, weak computers draw fewer sparks |

- **Wallpapers like photos, no drawn landscapes (Mini, 2 January 2027).** The first mockup had drawn firs and huts, Mini: „einfach nur so zusammen goofy geballert“. String of lights, fireworks, the boot and the switches per day are liked. So: pictures as real as those of Brouwersdam, and the effects lie on top in the same quality. The first photos (empty, dark landscapes) were „immer noch tot“: they need light, color and something that lives, and something in them should move
- **Photos by real people, nothing made by AI (Mini, 2 January 2027).** All generated pictures, the photo-like and the abstract ones, looked „ultra ekelhaft nach KI generiert“. Mini wants work of a real artist that may be used freely. So: only pictures whose licence allows passing them on with NyuOS (CC0, public domain, CC BY, CC BY-SA), each with name, source and licence, also shown in the settings and in `LIZENZEN`. No recognizable people, no brands. Mini looks at every picture before it goes in
- **Advent calendar in the calendar (Mini, 2 January 2027: „finde ich gut, aber die müssen am 24. aufhören“):** exactly 24 doors, from 1 to 24 December. The doors of the first mockup were „richtig tote Türchen“: they get depth and together show one picture, today's door glows, opens with a swing and has something of its own inside, those of the coming days stay shut. Appointments stay visible
- **Sounds for each day (Mini, 2 January 2027):** a whole set for Halloween, St. Nicholas, Christmas and New Year, for example starting up, signing in, connecting and removing a device, notifications, recycle bin. They belong together and are recognizable as the usual NyuOS sound, calculated by ourselves like the others (`klaenge`). Alarms, ringtones and warnings stay as they are, so that nobody overhears them. Can be switched off separately, each one can be listened to. Mini picks them by ear
- **Only a bit, and the same everywhere:** wallpaper, accent, the ring of the logo, bar, lock screen, calendar, a few sounds. Texts, buttons and places stay where they are, so nobody has to search, and text keeps its contrast. All drawings and sounds are our own
- **Choose:** each day on its own, and how much: only colors, or colors with decoration and motion, sounds separately. "Look at it now" shows each day at any time of the year
- **Your own choices go first.** A wallpaper or accent you set yourself stays, the decoration lies on top of it. Afterwards everything is exactly as before, also if the PC was off on the last day
- **Never in the way:** no motion in games, full screen, presentations, on battery or with "Weniger Bewegung", no sounds with "Nicht stören". No messages and no advertising
- **It is a theme with a date (TH1),** so later days can be added as files: Easter, carnival, Pride, festivals of other countries and religions, your own birthday. NyuOS does not guess what somebody celebrates, it is chosen. Days that move, such as Easter, are calculated

| No. | Step | Depends on |
|---|---|---|
| HM1 | Clickable mockup of all four days, light and dark. **Approved by Mini on 2 January 2027.** Still to be shown: the big fireworks, the 24 doors and the real photos Mini chose | nothing |
| HM2 | The switch, colors, wallpaper and logo ring by date, going back exactly | TH1 |
| HM3 | Decoration and motion on bar, lock screen and calendar, fireworks | HM2, effects (6.11) |
| HM4 | The sets of sounds. **All 24 approved by Mini on 2 January 2027**, they lie in `klaenge/feiertage` (start, sign in, device on and off, notification, bin for each of the four days). Still to do: play them on those days | HM2 |
| HM5 | More days, your own | HM2 |

HM2 is done when a test goes through a whole year, each day looks right, and on the day after every setting is as it was before.

### Style the start menu yourself (Mini, 2 January 2027)

Mini: „sodass man das Startmenü anpassen kann? Oder zwischen Presets auswählen kann, wie das aussehen soll?“ The model is the Start Menu Styler for Windhawk. There a mod changes the menu of Windows from outside. NyuOS draws its own menu, so this becomes a normal setting that no update breaks. Nothing is built, apart from choosing how the menu opens.

- **Presets, one click each:** as it is now (stays the usual one, the approved design), compact, only a search field, large tiles, two columns with programs and places, over the whole screen for touch. Names say what it looks like, no names of other systems
- **Adjust every preset:** width and height, left, centered or at the start button, columns, size of the symbols, with or without names, what is shown (pinned, recently used, categories, all programs, profile, switching off) and in which order, rounding, transparency and blur, color from the accent or your own
- **Your own symbol on the start button (Mini, 2 January 2027):** instead of the logo of NyuOS any other one: a few of ours, or your own picture (PNG, SVG, ICO). NyuOS makes it fit, keeps transparency, and shows it in the preview at real size on a light and a dark bar. Optionally in the accent color, and a different one for hovering and pressing. A picture is checked like any other file from outside. If it is missing or broken, the logo comes back, so the button never is empty. Per user, part of a theme. Signing in, starting up and "About this system" keep the logo
- **Preview right away** in the settings on a small desktop, and back to the preset with one click. Every value can also be typed in
- **Always usable:** search, all programs and switching off stay reachable in every preset. Text keeps its contrast, and the menu never gets larger than the screen
- **Share:** part of a theme file (TH1). Only values, no code
- **Our own presets:** the themes in the [collection for Windhawk](https://github.com/ramensoftware/windows-11-start-menu-styling-guide) state no licence on GitHub, so they serve as inspiration only and are not copied

| No. | Step | Depends on |
|---|---|---|
| SA1 | Clickable mockup with all presets and the settings page | nothing |
| SA2 | Position, size, columns and what is shown | nothing |
| SA3 | The presets | SA2 |
| SA5 | Your own symbol on the start button | nothing, can come first |
| SA4 | Rounding, transparency, colors, sharing | SA3, TH1 |

### Photo widgets (Mini, 2 January 2027)

Mini: „Jetzt möchte ich gerne auch noch zugehörig zu dieser App direkt ein Widget haben oder mehrere vielleicht auch, mehrere unterschiedliche, die man vielleicht irgendwie anders designen kann“. They belong to "Fotos" and come and go with it. Nothing is built.

- **Where:** on the desktop, on the lock screen and on the sign-in screen. As many as you like, each with its own pictures and its own look
- **What they show:** one fixed picture, a picture out of an album, or a random one out of the whole library. Later also favourites and chosen people. Everything "Fotos" is connected to counts, so also a NAS, Immich and iCloud, as soon as those exist (P2, P4, P6)
- **"A year ago today" (Mini, 2 January 2027):** a widget of its own with pictures from this day in earlier years, with the year and the place on it. Several years can be leafed through. If there is nothing from this very day it takes the days around it and says so, and without any it shows a usual picture instead of an empty card. One click hides a picture, a person or a period for good, because not every memory is a nice one
- **Only real photos (Mini, 2 January 2027), on from the start:** screenshots, documents, receipts and pictures that are mostly text are left out when a widget picks by itself. So holiday pictures come up and not a photographed letter
  - **How it decides, all on this PC:** screenshots by where they lie, their name, their size and missing camera data. Documents by the share of text, found with the text recognition NyuOS gets anyway, and by even paper-like areas. It is worked out once per picture when the library is read, not when the picture is shown. What an own server like Immich already knows is used too. A small model only if that turns out too weak in the test
  - **When in doubt it is left out,** and a picture that has not been checked yet does not come up
  - "Weggelassen ansehen" shows what was sorted out and why, one click allows a picture again. The fixed picture is never checked, that one was chosen on purpose
- **"All pictures" always comes with a note,** on the desktop too: private screenshots and documents can show up. With the filter on it says that this is not completely certain
- **When it changes:** every few minutes, every hour, every day, at each unlocking, or by a click. Random means: no picture comes again before the others had their turn
- **Looks:** full picture, white border like an instant photo, rounded, circle, several as a collage, a stack to leaf through. Size on the grid of the other widgets (6.14), border, corners, shadow, and place or date of the picture if wanted. The main subject stays visible when cropping, and the crop can be moved by hand
- **Click** opens the picture in "Fotos". Right click: next picture, not this one again, change album, settings
- **Lock screen and sign-in: one picture, an album, or all of them, with a clear warning (Mini, 2 January 2027).** Everybody who stands in front of the PC sees these pictures without signing in. That is said next to the choice, and for all pictures NyuOS also advises against it in plain words, but it does not forbid it. An album is preselected, never the whole library. Hidden pictures never appear. A click there opens "Fotos" only after unlocking
  - Before the sign-in the pictures of an account are still locked. So NyuOS keeps small copies of the next ones outside of that lock, and the warning covers that too. Taking the choice back deletes them
  - Placed in the editor for lock screen and sign-in, like the clock
- **No network, no picture missing:** the next ones are kept as small copies, so the widget is never empty and does not wake a NAS for each change. If the chosen picture is gone, it says so and offers another
- **Cheap:** one picture decoded in the size it is shown, nothing running in between, and standing still while a game or video fills the screen

| No. | Step | Depends on |
|---|---|---|
| PW1 | Clickable mockup: choosing, looks, desktop, lock screen with the warning. **Approved by Mini on 2 January 2027, build it like that** | done |
| PW2 | One picture, album or random on the desktop, all looks, with the pictures on this PC | widgets on the desktop (6.14), "Fotos" (P1). Screenshots are left out from the start, documents once text recognition exists, until then the note says that they are not recognized yet |
| PW3 | Lock screen and sign-in, in their editor | PW2 |
| PW4 | Pictures from NAS, Immich and iCloud, people | P2, then P4 or P6 |
| PW5 | "A year ago today", with the pictures on this PC first | PW2, the date the picture was taken |

PW2 is done when none of a set of screenshots and letters comes up and hardly any holiday picture is missing. The numbers are published. PW3 is done when a test finds only pictures of the choice before the sign-in, none that are hidden, and no copy any more after taking it back.

### Rainmeter skins as widgets (Mini, 2 January 2027)

Mini asked whether others can make widgets and whether Rainmeter skins can run directly in NyuOS: „Aber können wir die ohne Windows-Plugins schon mal unterstützen?“ Yes. Nothing is built, and the widgets of our own (6.14) come first, because skins are shown in the same place.

- **Why it works:** a skin is a text file with pictures and fonts. It [measures something](https://docs.rainmeter.net/manual/measures/) (processor, memory, network, time, drives) and [draws it](https://docs.rainmeter.net/manual/meters/) as text, picture, bar, line or shape. Since Rainmeter 5 many things that used to be plugins are part of it, so fewer skins need one
- **Import:** open a `.rmskin` or a folder. NyuOS shows a preview, where the skin comes from, and what it cannot do here. Parts that do not work stay empty and are named, no made-up values
- **Scripts:** many skins [use Lua](https://docs.rainmeter.net/manual/lua-scripting/) (LuaJIT 2.1, the language is that of Lua 5.1). They come second and run in a process of their own with few rights, without access to files outside the skin
- **Ask first:** a skin can start programs, run commands, read the registry and fetch pages. Each of these is off until you allow it for this skin. Nothing of that happens while importing
- **Plugins with a Windows library** are left out at first. A package can contain them, NyuOS says so and does not load them. Later perhaps in a process of their own, never in the desktop
- **Our own code:** the format is rebuilt from the public description. Rainmeter itself is under the GPL-2.0. Before taking any code from it, check whether "or later" applies, as NyuOS is GPL-2.0-or-later. We ship no skins of others, each has its own licence
- **Light:** rest when covered, in games and on battery, like the wallpapers

**Widgets made by others for NyuOS itself** use the same protection: a description with pictures and data, and every right is asked for. The format is settled together with 6.14, so that it does not have to change afterwards.

| No. | Step | Depends on |
|---|---|---|
| RM1 | Read skins and draw text, pictures, bars, lines, shapes; time, processor, memory, network, drives; clicks without starting programs | widgets on the desktop (6.14) |
| RM2 | Import of `.rmskin` with preview and list of what is missing, settings per skin | RM1 |
| RM3 | Lua, in a process of its own | RM1 |
| RM4 | Web pages, music that is playing, starting programs, each after asking | RM2 |
| RM5 | Plugins with a Windows library, only if many skins really need them | RM3, later |

RM1 is done when ten popular skins without plugins look the same next to the original on Windows. Nobody has tried any yet.

### Clips: keep the last minutes (Mini, 2 January 2027)

Mini: „Quasi nen clip programm direkt rein? Nicht nur für Streamer sondern auch für gamer und sonst andere leute auch?“ Yes, for everybody: save the last seconds or minutes after something has happened, without OBS. It becomes part of "Screenshot", which is going to record video anyway, so there is no second program for the same thing. Nothing is built.

- **Use:** one shortcut saves the last 30 seconds, others can be set up to 10 minutes. A small card offers to trim, save and copy. Clips are in "Videos", sorted by game or program
- **Off until you switch it on.** Then either always, or only in games. The bar shows that it is running, one click stops it. Until you save, the picture stays in memory and is overwritten, nothing goes to the disk or the network
- **Sound:** PC, microphone and voice chat as separate tracks, each can be switched off. The others in a voice chat do not know of it, so the chat is off at first, with a short hint
- **Private stays private:** windows marked as private, the lock screen and password fields are black, as in streamer mode. Films with copy protection too
- **Speed:** encoding on the processor costs frames in games. Therefore first at 1080p with 30 pictures, with a measured loss shown in the settings. 60 pictures and 4K need the encoder of the graphics card (L8)

| No. | Step | Depends on |
|---|---|---|
| CL1 | Clickable mockup, together with "record video" in "Screenshot" | nothing |
| CL2 | Record and trim video | a video encoder. VP8 is needed for ST2 anyway, H.264 follows what L4 decides |
| CL3 | Buffer in memory, shortcut, card, separate sound tracks | CL2 |
| CL4 | Automatically in games, encoder of the graphics card | game mode (S2), L8 |

### NyuOS-App für iPhone und Android (Wunsch vom 26.12.2026)

Eine Begleiter-App: einmal koppeln, danach nutzt NyuOS das Handy und das Handy NyuOS. Sie führt zusammen, was bei „Teilen“, „Monitorfarben abgleichen“, „Handy als Kamera“, „Anmelden und Bestätigen“, der Fotos-App und Mello schon geplant ist. Entwurf: `uebergabe/entwuerfe/app.png`, am 26.12.2026 freigegeben. Gebaut ist nichts, selbst ausprobiert auch nicht.

**Grundsatz:** Was ohne App geht, bleibt ohne App. Der QR-Code öffnet weiter die Seite im Browser, für Gäste und einmalige Dinge. Die App ist für das eigene Handy und jeden Tag.

| Funktion | Ohne App | iPhone-App | Android-App | Schritt |
|---|---|---|---|---|
| Dateien senden und holen | ja | ja, zum Empfangen ist die App offen | ja, auch im Hintergrund | D1, N1 |
| Rückfragen bestätigen, PC entsperren | nein | ja | ja | N1, bei gesperrtem Handy N2 |
| Mello schreiben und sprechen | nein | ja | ja | N1 |
| Als Kamera | Grundfunktionen | ja, die App bleibt offen | ja, nach dem Start auch gesperrt | H1, H2 |
| Bildschirme erkennen | ein Foto | mit Live-Bild | mit Live-Bild | L1, L2 |
| Monitorfarben | Vergleich | Messen direkt vor dem Monitor | Vergleich wie im Browser | F2, F4 |
| Fotos abgleichen | einzeln schicken | sicher nur bei offener App | auch von selbst | N1 einzeln, P4 |
| Handy taucht von selbst auf | nein | nur bei offener App | ja | N1, N2 |
| Zwischenablage mit einem Druck | nein | ja | ja | N1 |
| Dokumente scannen | Foto statt Scan | ja | ja | N3 |
| Fernbedienung: Touchpad, Tastatur, Musik, Folien, eigene Befehle | nein | ja | ja | N3 |
| Mitteilungen vom Handy am PC | iPhone: ja, per Bluetooth | per Bluetooth | ja, auch mit Antworten | N3 |
| Nachrichten lesen und schreiben | iPhone: per Bluetooth, nur einfache | wie ohne App | ja, SMS nur mit Googles Zustimmung | N3 |
| Am PC telefonieren | per Bluetooth | per Bluetooth | per Bluetooth | N3 |
| Akkustand, Musik bei Anruf anhalten | per Bluetooth | ja | ja | N3 |
| Handy klingeln lassen | nein | als laute Mitteilung | ja | N3, braucht N2 |
| Fotos und Dateien des Handys am PC ansehen | nein | nur bei offener App, nur Ausgewähltes | ja, nach Freigabe | N3 |
| Handy-Apps am PC bedienen | nein | nein | mit Freigabe bei jedem Start | N4 |

**Was das iPhone grundsätzlich nicht zulässt (nachgelesen am 26.12.2026):**

- **Im Hintergrund verbunden bleiben:** iOS hält Apps an, die man nicht benutzt. Ein gesperrtes iPhone erfährt von einer Rückfrage nur durch eine Mitteilung über Apples Server. Der Weg nur im Heimnetz ([Local Push Connectivity](https://developer.apple.com/documentation/networkextension/local-push-connectivity)) ist für Netze ohne Internet gedacht, und Apple muss ihn je App genehmigen
- **Kamera bei gesperrtem Handy,** siehe „Handy als Kamera“
- **Einer App Nachrichten, Anrufe oder fremde Mitteilungen geben.** Der Weg über Bluetooth läuft daran vorbei und braucht keine App, siehe „Handy am PC“. [Accessory Notifications](https://developer.apple.com/documentation/accessorynotifications), der neue Weg nur für Zubehör in der EU, ist dafür nicht nötig
- **Die Zwischenablage mitlesen.** Einfügen geht nur in der offenen App. Android erlaubt es [ebenfalls nur der App im Vordergrund](https://developer.android.com/about/versions/10/privacy/changes) und der Tastatur
- **Den Bildschirm des iPhones vom PC aus bedienen**

**Fotos auf dem iPhone (P4):** Seit iOS 26.1 lädt das System Fotos für fremde Apps im Hintergrund hoch, verlangt aber [die Adresse des Servers fest in der App](https://developer.apple.com/documentation/photokit/uploading-asset-resources-in-the-background). Der eigene PC hat keine solche Adresse. Sicher geht der Abgleich deshalb nur, solange die App offen ist, alles Weitere muss ein Versuch zeigen. Bis dahin laden die Apps von Immich oder Synology die Fotos auf den eigenen Server, und die Fotos-App von NyuOS liest sie dort. Löschen und Konflikte regelt „Fotos: Mediathek und Abgleich“

**Änderung an F4: kein App Clip.** Apple schreibt ausdrücklich, dass [App Clips nicht ins lokale Netz dürfen](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy). Die Messwerte kämen nicht direkt zum PC. Das Messen kommt deshalb in die App, die man einmal installiert. Wer das nicht will, vergleicht im Browser.

**Koppeln:**

- Ein QR-Code am PC, derselbe wie bei „Teilen“. Darin stehen Adresse und Schlüssel des PCs, beide Geräte zeigen danach dieselbe Zahl, bestätigt wird am PC. Danach erkennen sie sich am Schlüssel, nie an Name oder Adresse. Der Code gilt einmal und 10 Minuten
- Kein Konto. Ein PC kann mehrere Handys kennen, jedes gehört zu einem Benutzer. Umgekehrt kennt ein Handy beliebig viele PCs, siehe „Mehrere PCs“
- Je Handy steht jede Erlaubnis für sich, am Anfang ist nur Teilen an. „Entfernen“ in den Einstellungen macht den Schlüssel sofort ungültig, auch wenn das Handy weg ist
- iPhone und Android fragen selbst einmal, ob die App ins lokale Netz darf. Auf Android gilt das [ab Version 17](https://developer.android.com/privacy-and-security/local-network-permission)

**Mehrere PCs (Wunsch vom 26.12.2026),** zum Beispiel Wohnzimmer, Homeoffice und Büro. Gehört von Anfang an zu N1:

- Jeder PC wird einzeln gekoppelt und bekommt Name und Gruppe („Zuhause“, „Arbeit“). Die Startseite zeigt einen PC, ein Druck auf den Namen wechselt. Beim Öffnen ist es der PC, in dessen Netz das Handy gerade ist, bei mehreren der zuletzt benutzte
- **Getrennt:** eigener Schlüssel und eigene Erlaubnisse je PC. Kein PC erfährt, dass es die anderen gibt, und nichts wandert von selbst zwischen Arbeit und Zuhause. Entfernt man einen PC, bleiben die anderen gekoppelt
- **Senden** fragt nach dem Ziel. Ist der PC gerade nicht erreichbar, wartet die Datei auf dem Handy und geht los, sobald beide im selben Netz sind, beim iPhone erst mit offener App
- **Bestätigen:** Jede Rückfrage nennt groß den PC, von dem sie kommt. Sie darf auch von einem PC kommen, der gerade nicht ausgewählt ist
- **Kamera** ist das Handy immer nur für einen PC. Mello antwortet vom ausgewählten PC aus
- **Mitteilungen (N2)** lassen sich je PC auf feste Zeiten beschränken, damit der Büro-PC abends still ist
- **Unterwegs** geht mit einem PC in einem anderen Netz nur, was N2 über den Vermittler kann, also Mitteilungen und auf Wunsch Bestätigen. Dateien von zuhause ins Büro zu holen, bräuchte einen eigenen Weg durchs Internet und ist nicht geplant
- **Firmen-PCs:** Die Firma kann das Koppeln ganz oder je Funktion verbieten (mit D4). In vielen Firmennetzen erreichen sich WLAN und Kabel nicht, dann sagt die App das und umgeht es nicht

**Bestätigen am Handy,** eine weitere Art neben PIN, Finger und Gesicht auf derselben Karte aus E1:

- Das Handy erzeugt einen Schlüssel in seinem Sicherheitschip ([iPhone](https://developer.apple.com/documentation/security/protecting-keys-with-the-secure-enclave), auf Android soweit vorhanden) und gibt ihn erst nach Gesicht oder Finger frei, [für jede Benutzung neu](https://developer.android.com/identity/sign-in/biometric-auth). Unterschrieben wird eine frische Zufallszahl zusammen mit dem Text der Karte. Das Ja gilt damit nur für das, was auf dem Handy stand
- Einschalten braucht das Kennwort oder die PIN am PC, wie bei jeder anderen Art
- Direkt nach dem Einschalten des PCs reicht das Handy nicht, dann braucht es Kennwort, PIN oder FIDO2-Schlüssel. Dasselbe gilt für Finger und Gesicht
- Ab Werk nur im selben Netz. Von unterwegs ist ein eigener Schalter, denn dann sieht man nicht, was am PC passiert. Entsperren geht nie von unterwegs
- Der PC entsperrt sich nicht allein dadurch, dass das Handy in der Nähe ist. Bluetooth lässt sich über größere Strecken weiterreichen

**Mello:** läuft weiter auf dem PC, das Handy ist Mikrofon und Anzeige. Es gelten dieselben Rechte und Rückfragen wie am PC. „Hey Mello“ hört am Handy nicht mit, dort drückt man auf das Mikrofon.

**Funktionsumfang: ein Mix aus drei Vorbildern (Wunsch vom 26.12.2026)**

| Vorbild | Was NyuOS übernimmt | Was nicht geht oder wegbleibt |
|---|---|---|
| [Smartphone-Link](https://www.microsoft.com/en-us/windows/sync-across-your-devices?r=1) von Microsoft | Nachrichten, Anrufe, Mitteilungen, Kontakte, Fotos, Akkustand, Musik steuern, Android-Apps am PC | Der Hotspot auf Knopfdruck geht auch bei Microsoft nur mit Samsung. NyuOS merkt sich den Hotspot und verbindet sich, wenn er an ist |
| [KDE Connect](https://userbase.kde.org/KDEConnect) unter Linux | Zwischenablage, Dateien und Links, Handy klingeln lassen, Touchpad und Tastatur, Folien, Musik bei Anruf anhalten, eigene Befehle, Handyspeicher in „Dateien“ | Auf dem iPhone kann auch KDE Connect keine Mitteilungen, keine SMS und nichts im Hintergrund |
| [iPhone mit Mac](https://support.apple.com/en-us/108046) von Apple | Kamera, Scannen, Teilen, Zwischenablage mit einem Druck, Anrufe, Nachrichten, mit dem Handy bestätigen, Webseite am anderen Gerät weiterlesen | iPhone-Bildschirm am PC, Zwischenablage ganz von selbst und Hotspot von selbst gibt Apple nur eigenen Geräten |

**Handy am PC (N3),** ein Fenster „Handy“, dazu die Pille für Anrufe und neue Nachrichten:

- **iPhone, ohne App:** Der PC koppelt sich per Bluetooth wie ein Autoradio. Mitteilungen kommen über [Apples offen beschriebenen Dienst](https://developer.apple.com/library/content/documentation/CoreBluetooth/Reference/AppleNotificationCenterServiceSpecification/Specification/Specification.html), mit den Knöpfen, die das iPhone selbst anbietet, zum Beispiel Annehmen und Ablehnen. [Für Linux gibt es das schon](https://github.com/pzmarzly/ancs4linux), wird aber nicht mehr gepflegt. Nachrichten und Anrufe laufen vermutlich wie bei Microsoft über die üblichen Bluetooth-Profile (MAP, HFP, PBAP). Ein [freies Rust-Projekt](https://docs.rs/crate/imsg-map/0.4.0) (MIT) macht das für Nachrichten unter Linux
- **Grenzen beim iPhone,** [bei Microsoft dieselben](https://www.macrumors.com/2023/04/26/microsoft-rolling-out-phone-link-imessage/): nur in Bluetooth-Reichweite, keine Gruppen, keine Bilder, kein älterer Verlauf. Auf Mitteilungen anderer Apps kann man vom PC aus keinen Text antworten. Das steht im Fenster, statt dass etwas still fehlt
- **Android, mit App:** Die App gibt Mitteilungen direkt weiter, auch zum Antworten, soweit die App dahinter das anbietet. Damit gehen auch Chats. Einmalcodes [verbirgt Android ab 15](https://androidauthority.com/android-15-two-factor-authentication-codes-3492585)
- **SMS auf Android:** Google prüft das Recht [einzeln und nur auf Zeit](https://support.google.com/googleplay/android-developer/answer/10208820?hl=en). Lehnt Google ab, bleibt im Play Store die Antwort über die Mitteilung, und die volle Fassung gibt es als Datei von nyuos.de
- **Telefonieren** heißt: Mikrofon und Lautsprecher des PCs am Handy. Das braucht klassisches Bluetooth mit Ton in NyuOS (6.12c). Gekoppelt wird das Handy nur einmal, auf dem Weg aus „Bluetooth“ in diesem Abschnitt. Anrufliste und Gespräch zeigt die App „Telefon“ (V2)
- **Datenschutz:** jede Quelle einzeln, am Anfang alles aus, je PC getrennt. So landen private Nachrichten nicht auf dem Büro-PC. Bei gesperrtem PC zeigt die Pille nur, dass etwas da ist. Nachrichten bleiben nach dem Trennen nicht auf dem PC. Mello und KI-Agenten lesen sie nur nach eigener Erlaubnis, und der Text darin ist nie ein Befehl
- **Bei mehreren PCs** gehen Mitteilungen nur an PCs in Reichweite, die es dürfen. Klingelt es an zweien, nimmt der erste an

**Vom Handy an den PC:**

- **Zwischenablage (N1):** ein Druck in der App schickt Text oder Bild zum PC und zurück
- **Dokumente scannen (N3):** gerade gerückt als PDF auf den PC, die Texterkennung macht NyuOS
- **Fernbedienung (N3):** Touchpad, Tastatur, Musik, Folien, Sperren und Ausschalten. Ab Werk aus. Rechtekarten, Sperrbild und Kennwortfelder nehmen davon nichts an, sonst könnte ein fremdes Handy sich selbst alles erlauben
- **Eigene Befehle (N3):** Knöpfe, die man am PC anlegt, zum Beispiel „Sicherung starten“. Das Handy schickt nur die Nummer des Knopfs, nie einen Befehl als Text. Was am PC eine Rechtekarte braucht, braucht sie auch hier

**Android-Apps am PC (N4):** Eine App überträgt den Bildschirm oder eine einzelne App, Android fragt [bei jedem Start](https://developer.android.com/media/grow/media-projection). Für das Bedienen bräuchte sie den Dienst für Bedienungshilfen, den Google bei anderen Zwecken [nur nach Erklärung und Prüfung](https://support.google.com/googleplay/android-developer/answer/10964491?hl=en) zulässt. Sicher machbar ist der Weg von [scrcpy](https://github.com/Genymobile/scrcpy/blob/master/doc/develop.md) über die Entwickleroptionen, für die meisten aber zu umständlich. Welcher Weg es wird, entscheidet ein Versuch.

**Mitteilungen bei gesperrtem Handy (N2):** Sie gehen nur über Apples oder Googles Server, und den Schlüssel dafür darf nur der Herausgeber der App haben. NyuOS braucht also einen kleinen Vermittler auf nyuos.de. Der Inhalt ist vorher verschlüsselt, [entschlüsselt wird erst auf dem Handy](https://developer.apple.com/documentation/usernotifications/modifying-content-in-newly-delivered-notifications). Der Vermittler sieht trotzdem, wann welches Handy eine Nachricht bekommt. Deshalb ab Werk aus, mit diesem Satz daneben, und nichts wird aufgehoben. Den Vermittler für die Kamera im Browser (H1) kann derselbe Dienst übernehmen. Android kann stattdessen selbst verbunden bleiben, mit einer dauerhaften Anzeige.

**Aufbau:**

- **Zwei Oberflächen, ein Kern:** Swift für iPhone, Kotlin für Android, darunter ein gemeinsamer Kern in Rust für Koppeln, Verschlüsselung und Protokoll. Kamera, Mitteilungen und Sicherheitschip sind auf beiden Systemen verschieden, ein gemeinsamer Baukasten spart dort wenig
- **Dasselbe Protokoll wie zwischen zwei NyuOS-PCs** (D1), dazu Arten von Sitzungen, die nichts voneinander sehen: Teilen, Farben, Kamera, Bestätigen, Mello, Bedienen, Handy am PC
- **Eigenes Repo,** damit die App ihre eigene Lizenz haben kann. Reine GPL verträgt sich schlecht mit dem App Store, [VLC flog deshalb 2011 hinaus](https://www.engadget.com/2011-01-09-the-gpl-the-app-store-and-you.html). Mini kann seinen eigenen Code zusätzlich anders freigeben, fremder GPL-Code darf nicht hinein. Vor dem ersten fremden Beitrag klären
- **Kein Tracking,** keine Werbung, keine fremden Messdienste. Die App spricht nur mit gekoppelten PCs und, wenn eingeschaltet, mit dem Vermittler

**Was Mini selbst schaffen muss (Preise und Regeln vom 26.12.2026):**

| Was | Kosten | Wann | Gut zu wissen |
|---|---|---|---|
| Mac mit Apple-Chip und macOS 26.6 oder neuer | vorhanden | vor dem ersten Versuch | [Xcode 27 läuft nicht auf Intel-Macs](https://blakecrosley.com/blog/xcode-27-release). Ersatz: Macs bei GitHub für [0,062 Dollar je Minute](https://docs.github.com/en/billing/reference/actions-runner-pricing) |
| iPhone zum Ausprobieren | | vor dem ersten Versuch | Ohne bezahltes Konto läuft eine selbst gebaute App [7 Tage auf bis zu 3 Geräten](https://developer.apple.com/support/compare-memberships/). Für die ersten Versuche genügt das |
| Entwicklerkonto bei Apple | [99 Dollar im Jahr](https://developer.apple.com/help/account/membership/program-enrollment/) | erst zu N1 | Als Einzelperson steht der **bürgerliche Name** öffentlich im App Store. Als Firma steht dort die Firma, das braucht eine kostenlose D-U-N-S-Nummer |
| Entwicklerkonto bei Google | [einmalig 25 Dollar](https://support.google.com/googleplay/android-developer/answer/6112435?hl=en) | erst zu N1 | [Name, Land und Mailadresse sind öffentlich](https://support.google.com/googleplay/android-developer/answer/13628312?hl=en). Ein neues Privatkonto braucht vor der Veröffentlichung [12 Tester über 14 Tage](https://support.google.com/googleplay/android-developer/answer/14151465) |
| Android-Handy | | vor dem ersten Versuch | Für Privatkonten verlangt Google eines zur Prüfung |

- **Android ohne Play Store** geht auch, als Datei von nyuos.de. [Ab 2027 weltweit](https://support.google.com/android-developer-console/answer/16561738?hl=en) muss sich der Entwickler dafür bei Google ausweisen. Kostenlos und ohne Ausweis bleiben höchstens 50 Geräte
- **iPhone vor der Veröffentlichung:** über TestFlight an [bis zu 10.000 Leute](https://developer.apple.com/help/app-store-connect/test-a-beta-version/testflight-overview/), jede Fassung läuft 90 Tage

**Stufen**, eingeordnet in Abschnitt 6:

1. **Grundgerüst (N1),** nach dem Drucken: koppeln, teilen, bestätigen bei offener App, Mello, Zwischenablage. Alles, was dafür in NyuOS nötig ist, steht dann: E1, A2, M1, M2 und D1
2. **In der Nähe und bei gesperrtem Handy (N2),** nach WLAN und Bluetooth: Handy taucht über Bluetooth auf, Mitteilungen über den Vermittler
3. **Handy am PC (N3),** nach N2: Mitteilungen, Nachrichten, Anrufe, Akkustand, Klingeln, Fotos und Dateien, dazu Scannen, Fernbedienung und eigene Befehle
4. **Android-Apps am PC (N4),** nach N3
5. **Farben messen (F4), Kamera (H2) und Fotos (P4)** kommen als weitere Funktionen in dieselbe App, an ihren bisherigen Stellen

**Vorher ein Versuch** auf einem gewöhnlichen PC, ohne Entwicklerkonto: Verbindung im Heimnetz, Dauer bis zum Bestätigen, und ob das iPhone für F4 genau genug misst. Fällt F4 durch, lohnt sich die App trotzdem. **Vor N3** ein zweiter unter Linux: Was gibt ein aktuelles iPhone per Bluetooth wirklich an einen PC, der kein Windows ist? Erst danach steht fest, was das Fenster „Handy“ beim iPhone kann.

**Testen:** Der gemeinsame Kern läuft auf dem PC und spielt in den automatischen Tests das Handy. Zu den Angriffstests gehören: alte Antwort noch einmal, entferntes Handy, geänderter Text auf der Karte, falscher PC mit gleichem Namen.

### Nachrichten: alle Messenger in einer App (Wunsch vom 26.12.2026)

Eine eingebaute App „Nachrichten“ für WhatsApp, Telegram, Signal und weitere, dazu die SMS vom Handy und eine offene Schnittstelle für Messenger, die es noch gar nicht gibt. Entwurf: `uebergabe/entwuerfe/nachrichten.png`, am 26.12.2026 freigegeben. Gebaut ist nichts, selbst ausprobiert auch nicht. Das Fenster „Handy“ aus N3 bleibt für alles andere vom Handy, seine Nachrichten erscheinen zusätzlich hier.

**Es gibt zwei Arten, einen Dienst zu verbinden:**

1. **In der gemeinsamen Liste:** NyuOS holt und sendet die Nachrichten selbst. Suche, Antworten aus der Pille und ein Aussehen für alles
2. **Auf der Seite des Dienstes:** Dessen eigene Webseite läuft unverändert im selben Fenster, jede mit eigenem Speicher. In der Liste steht nur der Hinweis, dass etwas Neues da ist, ein Klick öffnet die Seite. NyuOS liest und ändert die Seite nicht

**Was je Dienst geht (nachgelesen am 26.12.2026):**

| Dienst | Art | Weg | Vom Dienst erlaubt? | Schritt |
|---|---|---|---|---|
| Telegram | Liste | [TDLib](https://github.com/tdlib/td), Telegrams eigene Bibliothek, Boost-Lizenz | [ja, mit Bedingungen](https://core.telegram.org/api/terms) | C1 |
| Matrix | Liste | [offener Standard](https://matrix.org/blog/2026/12/17/matrix-v1.20-release/), Bibliothek in Rust: [matrix-sdk](https://docs.rs/matrix-sdk), Lizenz noch prüfen | ja | C1 |
| Signal | Liste | gekoppeltes Gerät über [libsignal](https://www.github.com/signalapp/libsignal), AGPL 3 | nicht unterstützt: „Use outside of Signal is unsupported“. Ein Verbot fremder Programme haben wir in den [Bedingungen](https://signal.org/legal/) nicht gefunden | C2 |
| SMS | Liste | iPhone per Bluetooth, Android über die NyuOS-App, Grenzen wie in N3 | ja, bei Android braucht es Googles Zustimmung | C3 |
| WhatsApp und andere Chats auf Android | Liste, nur neue Nachrichten | Die NyuOS-App gibt die Mitteilung weiter, die Antwort geht über deren Antwortfeld. Mit dem Dienst selbst spricht NyuOS dabei nicht | Mitteilungszugriff ist von Android vorgesehen | C3 |
| WhatsApp | Seite | WhatsApp Web | ja, ab Werk so | C5 |
| WhatsApp, inoffiziell | Liste, auf Wunsch | verknüpftes Gerät über einen eigenen Verbinder | [nein, die Nummer kann gesperrt werden](https://faq.whatsapp.com/1217634902127718) | C5 |
| Instagram, Messenger | Seite | instagram.com und facebook.com, [messenger.com wurde im April 2026 geschlossen](https://www.techcrunch.com/2026/02/19/meta-is-shutting-down-messengers-standalone-website/) | wie im Browser | C5 |
| Teams, Firma oder Schule | Liste, nur Chats | [Microsoft Graph](https://learn.microsoft.com/graph/api/chat-post-messages?view=graph-rest-1.0), die offizielle Schnittstelle | ja, mit Bedingungen, meist muss die IT zustimmen | C6 |
| Teams, privat | Seite | Webseite des Dienstes. Für Privatkonten gibt Microsoft die Schnittstelle [nicht frei](https://learn.microsoft.com/graph/api/chat-list-messages?view=graph-rest-1.0) | wie im Browser | C5 |
| Slack | Seite | Webseite des Dienstes. Könnte später in die Liste, nicht geprüft | wie im Browser | C5 |
| iMessage | nur einfache Nachrichten | per Bluetooth wie SMS (C3), mehr gibt Apple nicht heraus | ja | C3 |
| Alle anderen | Liste | offene Schnittstelle, siehe unten | entscheidet der Dienst | C4 |

**WhatsApp, ganz offen:**

- **Technisch ginge es in der gemeinsamen Liste.** Freie Bibliotheken melden sich wie WhatsApp Web als verknüpftes Gerät an, [Beeper](https://help.beeper.com/troubleshooting/beeper-on-device-vs-beeper-cloud-what-goes-to-beeper-servers) macht es so
- **WhatsApp will das nicht.** Wer inoffizielle Programme benutzt, kann laut WhatsApp [vorübergehend oder dauerhaft gesperrt werden](https://faq.whatsapp.com/1217634902127718). Seit September 2026 ist bekannt, dass WhatsApp solche Anmeldungen erkennt und [eine Warnung dafür testet](https://wabetainfo.com/whatsapp-is-testing-a-safety-warning-for-unofficial-web-clients/). Wie oft wirklich gesperrt wird, haben wir nicht belegt gefunden. Eine Sperre trifft die Telefonnummer, also auch das Handy
- **Entscheidung (Mini, 26.12.2026): beides, jeder wählt selbst.** Ab Werk WhatsApp Web im selben Fenster. Wer das Risiko in Kauf nimmt, schaltet den inoffiziellen Zugang ein und hat WhatsApp ganz in der gemeinsamen Liste
- **So bleibt es eine echte Wahl:**
  - WhatsApp Web ist vorausgewählt. Der inoffizielle Zugang geht erst weiter, wenn der Haken „Ich nehme das in Kauf“ gesetzt ist, und direkt darüber steht, dass die Nummer auch dauerhaft gesperrt werden kann. Kein „meistens geht es gut“, denn das wissen wir nicht
  - Sein Verbinder ist nicht vorinstalliert. NyuOS lädt ihn erst nach dem Haken. Wer WhatsApp Web nimmt, hat keinen Teil davon auf dem PC
  - Meldet WhatsApp „inoffizielles Programm“, hält der Verbinder sofort an, versucht es nicht von selbst wieder und bietet WhatsApp Web an. Solche Abmeldungen [sind bekannt](https://www.github.com/tulir/whatsmeow/issues/561)
  - Er verhält sich wie ein Mensch am PC: kein massenhaftes Senden, keine Automatik, kein Senden durch Mello oder andere Agenten. Er gibt sich nicht als offizielle App aus, um einer Erkennung zu entgehen
  - Wechseln geht jederzeit. Zurück zu WhatsApp Web meldet das verknüpfte Gerät ab und löscht Schlüssel und Verlauf
  - Firmen können ihn sperren
- **Technik:** Vorlage ist [whatsmeow](https://github.com/tulir/whatsmeow) in Go, Lizenz vor dem Bau prüfen. Es läuft als eigenes Programm im eigenen Container
- **Risiko für uns selbst:** WhatsApps [Bedingungen](https://www.whatsapp.com/legal/terms-of-service-eea) verbieten auch, unerlaubt Programme anzubieten, die im Wesentlichen dasselbe tun. Der Verbinder liegt deshalb in einem eigenen Repo und lässt sich zurückziehen, ohne NyuOS anzufassen. Vor der ersten öffentlichen Fassung rechtlich klären, ob Mini ihn selbst anbietet oder NyuOS nur auf ein freies Projekt verweist
- **Der offizielle Weg der EU hilft hier nicht.** WhatsApp muss sich in Europa für andere Messenger öffnen, seit Ende 2026 [auch für Gruppen bis 20 Personen](https://www.macrumors.com/2026/12/04/whatsapp-group-chats-balsio-europe/). Das gilt aber für [Dienste mit eigenen Nutzern](https://developers.facebook.com/m/messaging-interoperability/), mit [Vertrag und eigenem Server](https://engineering.fb.com/2024/03/06/security/whatsapp-messenger-messaging-interoperability-eu/). Man schreibt dort mit dem Konto des anderen Messengers und sieht nicht die eigenen WhatsApp-Chats. NyuOS müsste selbst ein Messenger werden. [Threema macht nicht mit](https://threema.com/en/blog/interoperability-with-whatsapp)
- **Hinweise von der Seite:** WebView2 reicht Mitteilungen einer Webseite [an das Programm weiter](https://learn.microsoft.com/microsoft-edge/webview2/reference/winrt/microsoft_web_webview2_core/corewebview2), aber nur gewöhnliche, nicht die aus einem Service Worker. Welche WhatsApp Web schickt, klärt ein Versuch vor C5. Sonst bleibt die Zahl im Titel der Seite. Die Seite muss dafür offen bleiben und braucht Speicher wie ein Browsertab

**Teams (Mini, 26.12.2026: „Das bauen wir auf jeden Fall mit ein.“),** bei Microsoft nachgelesen, nicht ausprobiert:

- **Was geht:** Einzel- und Gruppenchats lesen und schreiben, mit dem eigenen Firmen- oder Schulkonto. Kanäle bleiben draußen, sie zu lesen braucht [immer die Zustimmung der IT](https://learn.microsoft.com/graph/permissions-reference). Anrufe und Besprechungen öffnen Teams selbst
- **Meist muss die IT einmal zustimmen.** Überlässt eine Firma Microsoft die Einstellung, und das ist bei neuen die Vorgabe, dürfen Nutzer das Lesen von Chats [nicht selbst freigeben](https://learn.microsoft.com/entra/identity/enterprise-apps/manage-app-consent-policies#microsoft-recommended-current-settings). NyuOS zeigt dann einen Link für die IT. Hilfreich ist dafür der Status als [geprüfter Herausgeber](https://learn.microsoft.com/entra/identity-platform/publisher-verification-overview), den es nur für Organisationen im Partnerprogramm gibt
- **Neues kommt nur über einen Server.** Regelmäßig nachfragen erlaubt Microsoft [nur einmal am Tag](https://learn.microsoft.com/graph/api/resources/teams-api-overview?view=graph-rest-1.0#polling-requirements), Hinweise schickt es nur [an eine öffentliche Adresse](https://learn.microsoft.com/graph/change-notifications-delivery-webhooks). Das übernimmt der kleine Vermittler auf nyuos.de, der für N2 ohnehin kommt
- **Der Vermittler kann nichts lesen.** Microsoft verschlüsselt den Inhalt [mit einem Schlüssel, den der PC vorgibt](https://learn.microsoft.com/graph/change-notifications-with-resource-data#decrypting-resource-data-from-change-notifications). Der Gegenschlüssel verlässt den PC nie. Sichtbar sind nur Kennungen und Zeitpunkt, gespeichert wird davon nichts länger als bis zur Zustellung. Gesendet wird direkt vom PC an Microsoft
- **Ohne Vermittler** (abschaltbar, auch durch die Firma) holt die App Neues beim Öffnen und auf Knopfdruck, dann ohne Hinweise. Fällt er aus, steht das am Dienst
- **Die Regeln der Firma gelten weiter:** Was sie in Teams protokolliert oder sperrt, gilt auch hier. „Trennen“ löscht den Verlauf auf dem PC

**Discord ist nicht dabei** (Mini, 26.12.2026), auch nicht als Seite. Discord [sperrt Konten](https://support.discord.com/hc/articles/115002192352), die ein fremdes Programm bedient. Discords eigenes Programm läuft davon unabhängig mit 9.3.

**Telegrams Bedingungen,** an die sich C1 halten muss: eigene Kennung als App, kein „Telegram“ im Namen ohne „Unofficial“ davor, kein Logo von Telegram, Lesebestätigungen und Selbstlöschen nicht umgehen. Wer Kanäle zeigt, muss auch Telegrams Werbung darin zeigen. Das verträgt sich nicht mit „keine Werbung“ in NyuOS, deshalb zeigt C1 nur Chats und Gruppen und öffnet Kanäle im Browser. Ob das Telegram als „Grundfunktionen“ genügt, vor C1 klären. Mit Telegram-Daten darf kein KI-Modell trainiert werden.

**Offene Schnittstelle (Schritt C4):** Ein Messenger baut sie einmal ein, danach verbindet sich „Nachrichten“ damit, ohne dass wir je Dienst etwas bauen. Aufbau wie bei „Fotos“ (P8).

- **Erst vorhandene Standards:** Was Matrix spricht, geht schon mit C1. [MIMI](https://datatracker.ietf.org/wg/mimi/documents/), der geplante Internet-Standard zwischen Messengern, ist noch Entwurf und regelt den Weg zwischen Servern, nicht den zu einer App. NyuOS behält ihn im Blick
- **Zwei Wege, dieselbe Beschreibung** (HTTPS mit JSON als OpenAPI, Neues kommt über eine offene Verbindung):
  - **Adresse:** Der Server bietet die Schnittstelle selbst an, gefunden über `/.well-known/nyu-chat` (Name ist ein Vorschlag). Einfach, aber der Server kann mitlesen, außer er nutzt eine eigene Verschlüsselung
  - **Verbinder:** ein kleines Programm des Messengers auf dem PC. Nötig bei Verschlüsselung von Ende zu Ende, weil die Schlüssel auf dem Gerät bleiben müssen. Anders als bei „Fotos“ läuft hier also fremder Code. Er bekommt einen eigenen Container, erreicht nur die Adressen aus seiner Beschreibung, sieht keine Dateien und keine anderen Dienste, und ist unterschrieben
- **Pflicht ist wenig:** sagen, was man kann, Chats und Nachrichten auflisten, Text senden, Neues melden. Alles andere sagt der Dienst an: Bilder und Dateien, Gruppen, Reaktionen, Antworten auf eine Nachricht, Bearbeiten, Löschen, gelesen, „schreibt gerade“, Anrufe. Was fehlt, blendet die App aus
- **Doppelt gesendet wird nie:** Jede Nachricht trägt eine Kennung vom PC, eine Wiederholung nach Verbindungsabbruch erkennt der Dienst daran
- **Anmelden** im Browser (OAuth 2 mit PKCE), mit QR-Code oder Schlüssel
- **Unsere eigenen Verbinder** für Telegram, Matrix und Signal benutzen von C1 an dieselbe Schnittstelle. So ist sie an drei sehr verschiedenen Diensten erprobt, bevor sie fest wird
- **Für Entwickler:** Anleitung auf nyuos.de, Beispielserver, Beispielverbinder und Prüfprogramm unter MIT (Vorschlag). Regeln für Fassungen wie bei P8
- **Ehrlich dazu:** Ob große Dienste sie einbauen, haben wir nicht in der Hand. Realistisch sind zuerst kleine, freie und eigene Messenger sowie Verbinder, die andere für bestehende Dienste schreiben. Für die gelten dieselben Grenzen: Verstößt ein Verbinder gegen Regeln eines Dienstes, steht das vor dem Verbinden da, mit Haken wie bei WhatsApp. Vorinstalliert ist so einer nie

**Bedienung:**

- Das kleine Zeichen am Bild sagt immer, über welchen Dienst ein Chat läuft, und über dem Senden steht es noch einmal
- Dieselbe Person bei mehreren Diensten führt nur man selbst zusammen. NyuOS wechselt nie von allein den Dienst, sonst ginge eine Signal-Nachricht plötzlich als SMS hinaus
- Mitteilungen in der Pille mit Antwortfeld, je Dienst und Chat abschaltbar, ruhig im Spielmodus. Bei gesperrtem PC ohne Name und Text
- Anrufe gehen in C1 bis C4 nicht, dafür öffnet NyuOS das Programm oder die Seite des Dienstes

**Schutz:**

- **Kein Server von uns liest mit.** Der PC spricht direkt mit jedem Dienst, nur die Hinweise von Teams laufen verschlüsselt über unseren Vermittler, die Verschlüsselung endet auf dem PC. Eine gemeinsame Liste heißt aber auch: Wer an das entsperrte Konto kommt, sieht alle Chats auf einmal. Auf Wunsch fragt die App beim Öffnen nach PIN oder Finger (E1)
- Schlüssel und Verlauf liegen mit dem Schutzschlüssel des Kontos verschlossen, der Verlauf ab Werk 90 Tage. „Trennen“ löscht beides und meldet das Gerät beim Dienst ab, soweit der es zulässt
- Je Dienst ein eigener Container, der nur dessen Adressen erreicht. Eine Lücke in einem Verbinder öffnet nicht die anderen
- Bilder und Anhänge entpackt ein Prozess ohne Rechte. Vorschauen für Links holt der PC nicht von selbst, das verriete seine Adresse
- Selbstlöschende Nachrichten verschwinden auch aus Verlauf, Suche und Mitteilungen
- **Mello und KI-Agenten** lesen nichts, bis man einzelne Chats freigibt, und senden nur nach Rückfrage. Text in Nachrichten ist nie ein Befehl
- Firmen können einzelne Dienste sperren (Abschnitt 17)

**Was NyuOS noch fehlt:**

| Fehlt | Wofür | Kommt mit |
|---|---|---|
| Speicher für Zugangsdaten | Anmeldungen | P2 |
| Container mit festen Netzzielen | jeder Verbinder | A1 |
| Prüfung und Unterschrift fremder Verbinder | C4 | Paketverwaltung |
| WebView2 | Seiten der Dienste | 9.3 |
| Vermittler auf nyuos.de, Anmeldung von NyuOS bei Microsoft | Teams | N2, C6 |
| Ton und Video in Nachrichten | Sprachnachrichten, Videos | 6.9 |
| Bluetooth zum iPhone, Mitteilungen von Android | SMS und Handychats | N3 |

**Stufen**, eingeordnet in Abschnitt 6:

1. **Grundgerüst mit Telegram und Matrix (C1),** nach N1: gemeinsame Liste, Suche, Pille, Verlauf
2. **Signal (C2),** direkt danach. Bricht es nach einer Änderung bei Signal, sagt die App das und verweist auf Signals eigenes Programm
3. **Handy (C3),** zusammen mit N3
4. **Offene Schnittstelle (C4),** nach der ersten öffentlichen Fassung. Vorher gibt es niemanden, der dagegen baut
5. **Seiten der Dienste (C5),** nach 9.3: WhatsApp, Instagram, Messenger, Slack, Teams mit Privatkonto. Dazu der inoffizielle Zugang zu WhatsApp. Er ginge technisch früher, kommt aber erst zusammen mit WhatsApp Web, damit niemand nur die riskante Wahl hat. Bis dahin öffnet „WhatsApp“ die Seite im Browser, sobald der sie unter NyuOS anzeigen kann (9.2)
6. **Teams (C6),** nach N2 und damit vor C4 und C5, mit Firmen- und Schulkonten

**Vorher ein Versuch** auf gewöhnlichem Windows: Laufen WhatsApp Web und Instagram in WebView2 ohne Einschränkung, und welche Hinweise kommen an?

**Fertig ist jeder Schritt, wenn** ein Test mit nachgebauter Gegenstelle ihn besteht: Verbindung an jeder Stelle gekappt, doppelte und vertauschte Nachrichten, falsche Uhr, abgemeldetes Gerät, kaputte Bilder. Danach ist keine Nachricht verloren, doppelt gesendet oder beim falschen Dienst gelandet. Dazu Angriffstests: Ein Verbinder versucht, fremde Adressen, Dateien und andere Chats zu erreichen.

### Musik: alle Dienste, eigener Server und Jam (Wunsch vom 26.12.2026)

Eine eingebaute App „Musik“ für Spotify, YouTube Music, Apple Music, Tidal, Deezer, eigene Dateien und den eigenen Musikserver, verbunden mit Home Assistant. Im Jam hören mehrere dasselbe, auch wenn jeder einen anderen Dienst hat (alles Wünsche von Mini). Entwürfe: `uebergabe/entwuerfe/musik.png` und `musik-mello.png`, beide von Mini am 26.12.2026 freigegeben. Gebaut und ausprobiert ist nichts.

**Kurz:** Alle Dienste laufen in einem Fenster, aber nicht alle in derselben Oberfläche. Spotify, YouTube Music, Tidal und Deezer laufen auf ihrer eigenen Seite, weil sie ganze Lieder in fremden Apps verbieten, einschränken oder nicht geklärt haben. Alles andere hat unsere Oberfläche.

| Dienst | Oberfläche | Was dahinter steht (nachgelesen am 26.12.2026) | Schritt |
|---|---|---|---|
| Eigene Dateien | unsere | baut auf „Fotos, Musik und Video ansehen“ auf | J1 |
| Eigener Server | unsere | OpenSubsonic und Jellyfin, siehe unten | J1 |
| Apple Music | unsere | MusicKit JS spielt ganze Lieder, mit Abo des Nutzers und unserer Mitgliedschaft in Apples Entwicklerprogramm. Ob ein Jam erlaubt ist, ist offen: Inhalte dürfen nicht „mit anderen Inhalten synchronisiert“ werden, und [genau diese Frage an Apple](https://developer.apple.com/forums/thread/838157) hat keine Antwort | J3 |
| Spotify | eigene Seite | Die [Regeln für Entwickler](https://developer.spotify.com/policy) verbieten Apps, die Inhalte eines anderen Dienstes einbinden. Ohne Freigabe als geprüfte Firma sind es [höchstens fünf Nutzer](https://developer.spotify.com/blog/2026-02-06-update-on-developer-access-and-platform-security) | J3 |
| YouTube Music | eigene Seite | keine eigene offizielle Schnittstelle gefunden. Der YouTube-Player darf laut [Regeln](https://developers.google.com/youtube/terms/developer-policies) nicht im Hintergrund laufen, Ton und Bild nicht getrennt werden | J3 |
| Tidal | eigene Seite | offizieller Player vorhanden, ganze Lieder in fremden Apps [nicht geklärt](https://github.com/orgs/tidal-music/discussions/40). Gibt Tidal sie frei, kommt es in unsere Oberfläche | J3 |
| Deezer | eigene Seite | Die Bibliothek für eigene Programme [ist eingestellt, die fürs Web spielt nur 30 Sekunden](https://support.deezer.com/hc/en-gb/articles/360011538897-Deezer-FAQs-For-Developers) | J3 |

**Eigener Musikserver:**

- **Zwei Schnittstellen decken das meiste ab:** Subsonic mit der Erweiterung [OpenSubsonic](https://github.com/opensubsonic/open-subsonic-api/discussions/55), die unter anderem [Navidrome](https://www.navidrome.org/docs/overview/.) spricht, und die von Jellyfin. Plex erst, wenn jemand es vermisst
- Adresse eintragen, anmelden, danach stehen die Lieder neben den eigenen Dateien in derselben Mediathek. Der PC spricht direkt mit dem Server, unterwegs nur, wenn der von außen erreichbar ist
- Unverschlüsseltes HTTP nur im Heimnetz und mit Hinweis

**Home Assistant,** in beide Richtungen und jede Richtung einzeln abschaltbar:

1. **NyuOS spielt auf Lautsprechern im Haus.** Über die [WebSocket-Schnittstelle](https://developers.home-assistant.io/docs/api/websocket) findet die App die Abspielgeräte und steuert sie. Das geht mit Liedern vom eigenen Server, denn die holt sich der Lautsprecher dort. Eigene Dateien müsste der PC im Heimnetz anbieten. Spotify, YouTube Music, Tidal, Deezer und Apple Music spielen auf dem PC, ihr Ton wird nicht weitergereicht
2. **Home Assistant steuert den PC.** Er erscheint dort als Abspielgerät, für Knöpfe, Anzeigen und Automationen, etwa „Musik aus, wenn niemand da ist“. Bei Windows macht [HASS.Agent](https://hassagent.readthedocs.io/en/latest/mediaplayer/mediaplayer-usage-and-examples/) das mit einer Erweiterung für Home Assistant. NyuOS bringt eine eigene mit, siehe „The PC in Home Assistant“
3. **Der PC als Lautsprecher für mehrere Räume.** [Music Assistant](https://www.home-assistant.io/integrations/music_assistant) spielt über das offene Protokoll [Sendspin](https://www.matteralpha.com/industry-news/sendspin-1-0-airplay-sonos-proprietary-speakers) auf mehreren Geräten im Takt. Es ist noch nicht fertig (Stand September 2026: Vorabfassung zu 1.0). Eine [Bibliothek in Rust](https://docs.rs/crate/sendspin/0.3.4) gibt es unter MIT oder Apache 2.0, in der nachgelesenen Fassung ohne Tonausgabe

- Die Verbindung zu Home Assistant gibt es nur einmal, dieselbe wie für Mello (M1). Der Zugang liegt im Speicher für Zugangsdaten
- Welcher Titel läuft, erfährt Home Assistant erst, wenn man es einschaltet

**So geht der Jam:**

- **Verschickt wird nie der Ton,** nur das Lied (Titel, Künstler, Länge und die Kennung der Aufnahme, ISRC), die Stelle und „läuft“ oder „angehalten“. Jeder hört über sein eigenes Konto
- **Dasselbe Lied finden:** zuerst über die ISRC, sonst über Titel, Künstler und Länge. Passt nichts sicher, fragt die App. Eine andere Fassung nimmt sie nie still
- **Gleichlauf:** Die PCs gleichen ihre Uhren ab, gestartet wird zu einem verabredeten Zeitpunkt. Wer Werbung bekommt oder lädt, steigt danach an der richtigen Stelle ein. Wie genau das wird, zeigt erst der Versuch. Für mehrere Lautsprecher im selben Raum ist es nicht gedacht
- **Gezeigt wird, was bei allen geht (Mini, 26.12.2026).** Beim Hinzufügen zählen nur die Dienste, die gerade jemand im Jam nutzt. Hören zwei mit Spotify und YouTube Music, stehen die Lieder da, die es bei beiden gibt. Fehlt eines bei Deezer, ist das egal, solange niemand Deezer nutzt
  - Was bei jemandem fehlt, steht zusammengefasst darunter („2 weitere fehlen bei Spotify“) und lässt sich auf Wunsch zeigen
  - Jeder PC prüft nur für das eigene Konto, denn Angebot und Land unterscheiden sich. Kommt jemand dazu oder wechselt den Dienst, prüft die App die Warteschlange neu. Fehlt dann ein Lied, bleibt es für die anderen stehen, und nur wer es nicht hat, wählt eine andere Fassung oder setzt aus
- **Eigene Dateien und der eigene Server** gehen nur, wenn die anderen das Lied selbst haben, egal bei welchem Dienst. NyuOS verschickt keine Musik
- **Verbindung** über den Vermittler auf nyuos.de aus N2, von Ende zu Ende verschlüsselt. Einladen per Link oder QR-Code, ab Werk bestätigt der Gastgeber jeden Neuen. Mit dem Jam endet auch der Link

**Dienste auf ihrer eigenen Seite** steuert NyuOS nur wie Medientasten, über die [Mediensteuerung von Windows](https://learn.microsoft.com/uwp/api/windows.media.control.globalsystemmediatransportcontrolssession): abspielen, anhalten, an eine Stelle springen. Die Seite bleibt unverändert, Werbung läuft, nichts wird mitgeschnitten. YouTube Music muss dabei sichtbar bleiben. Ob Tidal und Deezer in ihren Bedingungen etwas dagegen haben, vor dem Versuch nachlesen.

**Songtexte zum Mitlesen (Wunsch vom 26.12.2026, Entwurf `uebergabe/entwuerfe/musik-mello.png`):** Die Zeile, die gerade gesungen wird, steht groß da, ein Klick auf eine Zeile springt dorthin.

- **Quellen der Reihe nach:** eigene `.lrc`-Datei neben dem Lied, der eigene Server, dann auf Wunsch die Quellen im Netz. Hat eine nichts, ist die nächste dran (Wunsch von Mini, 26.12.2026). Reihenfolge und Schalter je Quelle stehen in den Einstellungen
- **Im Netz, eingebaut:** zuerst [LRCLIB](https://lrclib.net/docs), eine offene Sammlung mit [knapp drei Millionen Texten, ohne Anmeldung](https://alternativeto.net/software/lrclib/about). Danach die [AMLL-Sammlung](https://github.com/amll-dev/amll-ttml-db), von Hand gemacht, oft Wort für Wort, gesucht über die Kennung bei Spotify, Apple Music und anderen. Ihr Verzeichnis lässt sich laden, dann läuft die Suche auf dem PC. Der eigene Anteil der Beitragenden ist CC0
- **Selbst hinzufügen:** Eine weitere Quelle trägt man mit ihrer Adresse ein, etwa eine eigene LRCLIB. Dafür eine kleine offene Schnittstelle, wie bei Fotos (P8)
- **Nicht eingebaut,** weil sie Texte bei anderen Seiten abholen oder keine Bedingungen für die Texte nennen: [lyrics.ovh](https://github.com/NTag/lyrics.ovh) (Genius, AZLyrics und andere, nur ohne Zeiten), [lrcmux](https://github.com/J0R6IT0/navidrome-lyrics-plugin) (Musixmatch, NetEase, YouTube Music und andere), [SimpMusic Lyrics](https://lyrics.simpmusic.org/about) (teils automatisch eingesammelt). Musixmatch selbst gibt es mit Lizenz, mitlaufende Texte dort [nur bezahlt](https://freeapihub.com/apis/musixmatch). Das wäre der saubere Weg, falls die Rechtsfrage gegen die offenen Sammlungen ausgeht
- **Der beste Treffer zählt,** nicht der erste: Text mit Zeiten schlägt Text ohne. Hat LRCLIB nur Text ohne Zeiten, fragt die App weiter und nimmt ihn erst, wenn keine Quelle Zeiten hat. Titel, Künstler und Länge müssen immer passen, sonst lieber kein Text als ein falscher. Zeiten vor reinem Text nehmen auch [syncedlyrics](https://pypi.org/project/syncedlyrics) und auf Wunsch das [Navidrome-Plugin](https://github.com/J0R6IT0/navidrome-lyrics-plugin), beide mit mehreren Quellen
- Gefundenes merkt sich der PC, damit nicht bei jedem Hören gefragt wird. „Immer“ geht trotzdem nicht: Seltene Lieder fehlen überall, dann steht das da
- LRCLIB sucht nach Titel, Künstler, Album und [Länge, auf zwei Sekunden genau](https://context7.com/tranxuanthang/lrclib/llms.txt). Gibt es nur Text ohne Zeiten, steht er da, läuft aber nicht mit. Läuft er daneben, verschiebt man ihn, und die App merkt es sich je Lied
- Geht bei allen Diensten, sobald Titel und Stelle bekannt sind. Wie genau die Seiten der Dienste die Stelle melden, zeigt der Versuch. Der YouTube-Player wird dabei nie verdeckt
- **Rechtlich offen:** Die Texte gehören den Verlagen, und die offenen Sammlungen bekommen sie von Nutzern. Eine Erlaubnis der Verlage haben wir dort nicht gefunden. Vor der ersten Veröffentlichung klären. Bis dahin sind alle Quellen im Netz ab Werk aus, NyuOS liefert keine Texte mit und verteilt keine. Spotifys Regeln nennen Songtexte ausdrücklich bei dem, was man nicht mit seinen Inhalten verbinden darf

**Rückblick (Wunsch vom 26.12.2026):** wie bei Spotify zum Jahresende, nur jederzeit, für Woche, Monat oder Jahr und über alle Dienste zusammen. Mit Stunden, Liedern, Genres und „zusammen gehört mit“.

- **Ab Werk aus.** Der Hörverlauf liegt nur auf diesem PC, verschlossen mit dem Schutzschlüssel des Kontos, und lässt sich jederzeit löschen. „Als Bild speichern“ ist der einzige Weg nach draußen
- **Gezählt wird, was auf diesem PC lief,** nicht was die Dienste melden. Das ist nötig, weil Spotify Apps mit seiner Schnittstelle [Auswertungen und Profile verbietet](https://developer.spotify.com/policy). Was am Handy lief, fehlt also. Frühere Jahre kann man aus der [Datei einlesen, die Spotify auf Wunsch herausgibt](https://support.spotify.com/article/understanding-my-data/), andere Dienste vor dem Bau nachlesen
- **Ein Lied zählt** ab 30 Sekunden oder der Hälfte (Vorschlag). Dasselbe Lied über zwei Dienste ist ein Lied
- **Genres** von MusicBrainz, nur nach Zustimmung, denn dabei gehen Titel und Künstler dorthin, [höchstens eine Anfrage je Sekunde](https://musicbrainz.org/doc/MusicBrainz_API/Rate_Limiting). Die Zuordnung ist [nur für nicht kommerzielle Nutzung frei](https://mb.videolan.org/doc/MusicBrainz_Database). Fehlt ein Genre, steht „Unbekannt“ da
- **„Zusammen gehört“** nennt Namen nur, wenn die anderen im Jam zugestimmt haben, sonst nur die Stunden

**Rechnen ohne KI (Wunsch von Mini, 26.12.2026):** Profil, Rückblick, Vergleich und Vorschläge macht die App selbst, auf dem PC und ohne Tokens. Alles davon geht auch, wenn Mello aus ist.

- **Profil:** ein paar Sätze, die man liest, berichtigt und löscht. Es entsteht aus dem Hörverlauf, ohne den gibt es keins. Aus Daten, die über Spotifys Schnittstelle kommen, entsteht keins. Dahinter stecken Zählen und feste Regeln, zum Beispiel Anteil der Genres, Uhrzeiten, Wochentage, wie oft übersprungen. Die Sätze sind fertige Vorlagen mit Zahlen darin. Unter jedem Satz steht, woraus er kommt. „Stimmt nicht“ schaltet die Regel für dieses Genre oder Lied ab
- **Vergleich:** Die beiden freigegebenen Profile nebeneinander, gemeinsame Künstler und Genres, dazu was nur einer hört
- **Vorschläge:** „Lange nicht gehört“, „Mehr davon“ (gleiche Künstler und Genres), „Für abends“ (was abends oft läuft) und „Für euch beide“. Nur aus Mediathek und eigenem Server, bei Apple Music vorher die Bedingungen nachlesen
- **Eigene Listen mit Regeln:** etwa Genre, Jahr, zuletzt gehört, Länge. Sie füllen sich von selbst
- **Suche mit Filtern** statt ganzer Sätze. „Ohne Gesang“ geht nur, wenn es in den Angaben zum Lied steht

**Mello (Wunsch vom 26.12.2026)** kommt nur dazu, wenn man sie fragt. Sie versteht freie Sätze und bekommt dafür das fertige Ergebnis der App, nicht den ganzen Hörverlauf. Das spart Tokens und gibt weniger heraus:

- **Raussuchen:** Aus „was Ruhiges zum Lernen, ohne Gesang“ wird eine Auswahl aus Mediathek, eigenem Server und Apple Music. Bei den vier Diensten auf eigener Seite öffnet sie dort nur die Suche, ihre Inhalte liest sie nicht
- **Vergleichen:** Alben und Fassungen desselben Lieds in Worten. Den Geschmack von zwei Leuten rechnet die App aus, wenn beide ihr Profil füreinander freigeben, Mello erzählt nur darüber
- **Rechte** stehen nur in Abschnitt 14, „Berechtigungen für Mello“. Neu ist dort „Hörverlauf lesen“. Abspielen geht mit M1, Listen ändern erst mit M3

**Von anderen gelernt (Wunsch von Mini, 26.12.2026),** gelesen, nicht ausprobiert. Vor J4 im Quelltext genauer ansehen, vor jeder Übernahme die Lizenz prüfen:

| Projekt | Was es macht | Was wir mitnehmen |
|---|---|---|
| [Jellyfin SyncPlay](https://openwatchparty.com/technical/jellyfin-syncplay-reference/) | gleicht Uhren ab und nimmt von acht Messungen die schnellste. Kleine Abweichungen holt es über das Tempo auf, große mit einem Sprung | die Uhr genauso. Erst starten, wenn alle bereit sind |
| [OpenWatchParty](https://openwatchparty.com/technical/sync/) | verabredet den Start eine Sekunde im Voraus, wartet höchstens zwei Sekunden auf Nachzügler, ändert unter 0,04 Sekunden nichts | Start im Voraus, Totzone, Schonfrist für Neue. Eigene Sprünge nicht als Befehl zurückmelden, sonst schaukelt es sich auf |
| [SimpMusic](https://www.simpmusic.org/docs/guide/listen-together) | verschickt nur Kennung und Stand, Gastgeber lässt Neue herein, eigene Pause hält die anderen nicht an | genau so. Überblenden ist im Jam aus |
| [Auralous](https://github.com/auralous/auralous) | gemeinsames Hören über Spotify und YouTube, findet Lieder über Odesli (song.link) | der Beleg, dass es über Dienste hinweg geht. Odesli als Weg für „gibt es das bei allen?“ prüfen |
| [Tunesync](https://github.com/listill/Tunesync/wiki) | gleicht Listen zwischen 13 Diensten ab, mit ISRC, MusicBrainz und Länge, erkennt Live-Fassungen und Nachgemachtes | dieselben Prüfungen beim Finden. AGPL, also nur Ideen, kein Code |
| [multi-scrobbler](https://www.github.com/FoxxMD/multi-scrobbler) und [Koito](https://github.com/gabehf/koito) | sammeln Gehörtes aus vielen Quellen ohne Doppelte, Koito liest auch Spotify-Dateien | Aufbau des Hörverlaufs, Einlesen und Ausgeben im Format von ListenBrainz |

- Musik verträgt weniger als Video: Tempo ändern hört man. Deshalb nur sehr kleine Schritte und sonst am nächsten Liedanfang wieder zusammen. Auf den Seiten der Dienste geht meist nur Springen
- **Neu bei Spotify seit Dezember 2026:** [Soloist](https://developer.spotify.com/personal/documentation/soloist), ein offizielles Abspielprogramm für Windows ohne Fenster, das andere Programme auf demselben PC steuern dürfen, auch genau an eine Stelle springen. Es ist [nur für den persönlichen Gebrauch](https://developer.spotify.com/blog/2026-12-08-updates-to-spotify-for-developers), braucht Premium und einen eigenen Schlüssel je Nutzer, läuft nach 90 Tagen ab und darf nicht mitgeliefert werden. Deshalb ist es kein Weg für alle, aber vielleicht einer auf Wunsch, wie der inoffizielle Zugang bei „Nachrichten“. Ob das neben anderen Diensten erlaubt ist, vorher klären. Der Versuch prüft beide Wege

**Für Windows** gibt es „Musik“ auch einzeln, siehe Abschnitt 11, „Unsere Apps auch für Windows“. WebView2 ist dort schon da, deshalb lassen sich J3 und J4 unter Windows früher bauen als unter NyuOS.

**Offen, bevor gebaut wird:**

1. Lassen sich Spotify, YouTube Music, Tidal und Deezer so genau genug steuern, und wie startet man von außen ein bestimmtes Lied? Das zeigt ein Versuch unter gewöhnlichem Windows, der erst nach Minis Zustimmung beginnt
2. Dulden die vier Dienste einen Jam, der ihre Seite von außen steuert? Das ist nicht geklärt. Sagt ein Dienst nein, bleibt er im Jam außen vor
3. Apple fragen, ob der Jam mit MusicKit erlaubt ist
4. Läuft der Kopierschutz der Dienste in WebView2 unter NyuOS (9.3)?
5. Wie erfährt die App, ob es ein Lied bei einem Dienst gibt, der auf seiner eigenen Seite läuft? Bei Apple Music geht das über die offizielle Schnittstelle. Für Spotify, YouTube Music, Tidal und Deezer klären, ob ihre Suche dafür benutzt werden darf, bevor J4 beginnt

**Stufen**, eingeordnet in Abschnitt 6:

1. **Mediathek (J1):** eigene Dateien und eigener Server, nach P2. Dazu Songtexte, Hörverlauf mit Rückblick, Profil und Vorschläge ohne KI, und Mello zum Raussuchen
2. **Home Assistant (J2),** direkt danach
3. **Dienste (J3),** nach 9.3: Apple Music in unserer Oberfläche, Spotify, YouTube Music, Tidal und Deezer auf ihrer Seite
4. **Jam (J4),** samt „zusammen gehört“ und Vergleich zweier Profile, nach J3 und N2, nur mit den Diensten, bei denen die offenen Fragen geklärt sind

### Kontakte: ein Adressbuch für alle Konten (Wunsch vom 26.12.2026)

Eine eigene App „Kontakte“, verbunden mit Google, iCloud, Microsoft und allem, was sonst Kontakte hat, mit Abgleich in beide Richtungen. Entwurf: `uebergabe/entwuerfe/kontakte.png`, am 26.12.2026 von Mini freigegeben, samt Mello, automatischem Verbinden, Trennung von Privat, Haushalt und Firma, Profilbildern und der Auswahl beim Anrufen. Gebaut ist nichts, und kein Dienst ist selbst ausprobiert.

**Ein Adressbuch, mehrere Apps:** Gespeichert und abgeglichen wird in einem eigenen Dienst, nicht in der App. „Kontakte“, „Mail“ und „Nachrichten“ lesen und schreiben dort, keine hat einen zweiten Bestand. Mail zeigt nur eine einfache Ansicht, „Bearbeiten“ öffnet „Kontakte“. Angemeldet wird einmal unter Einstellungen, „Online-Konten“, mit Schaltern je Konto für Mail, Kalender und Kontakte.

**Was je Quelle geht (nachgelesen am 26.12.2026):**

| Quelle | Weg | Lesen | Ändern | Schritt |
|---|---|---|---|---|
| Dieser PC | eigener Speicher | ja | ja | K1 |
| Datei | vCard und CSV | einlesen | ausgeben | K1 |
| iCloud | CardDAV mit [App-Passwort von Apple](https://support.apple.com/102654) | ja | ja | K1 |
| [Nextcloud](https://docs.nextcloud.com/server/stable/admin_manual/groupware/contacts.html), [Synology Contacts](https://www.synology.com/dsm/7.2/software_spec/contacts) und jeder andere Server mit CardDAV | CardDAV (RFC 6352) | ja | ja | K1 |
| Server mit JMAP, auch UwUMail | JMAP für Kontakte (RFC 9610) | ja | ja | K1 |
| Google | [People API](https://developers.google.com/people/api/rest/v1/people.connections/list) | ja | ja | K2 |
| Microsoft, privat und Firma | [Microsoft Graph](https://learn.microsoft.com/graph/api/contact-delta?view=graph-rest-1.0) | ja | ja | K2 |
| FRITZ!Box | [Telefonbuch über TR-064](https://fritz.support/resources/TR-064_Contact_SCPD.pdf) | ja | ja, nur eigene Telefonbücher, keine Online-Telefonbücher | K3 |
| Handy, Kontakte ohne Konto | NyuOS-App (N1) | ja, nach Freigabe | ja, nach Freigabe | K3 |
| Firmenverzeichnis | LDAP und Microsoft Entra | nur nachschlagen | nein | K4, mit D4 |
| Telegram, Signal und andere Messenger | über „Nachrichten“ | nur verknüpfen | nein | mit C1 |
| Proton | keine Schnittstelle gefunden, CardDAV ist [ein offener Wunsch der Nutzer](https://protonmail.uservoice.com/forums/932842-proton-calendar/suggestions/45730093-dav-support-for-contacts-calendar) | als Datei | nein | K1 |

Eine eigene offene Schnittstelle wie bei „Fotos“ und „Nachrichten“ braucht es nicht: CardDAV ist schon der offene Standard dafür. Wer es spricht, lässt sich sofort verbinden.

**Was man je Dienst wissen muss:**

- **iCloud:** Das App-Passwort braucht die Zwei-Faktor-Anmeldung. Ändert man das Kennwort des Apple-Kontos, [verfallen alle App-Passwörter](https://support.apple.com/102654), dann zeigt das Konto „Neu anmelden“. Apple nennt inzwischen auch eine [Anmeldung mit Zustimmung statt App-Passwort](https://support.apple.com/121539) für unterstützte Programme. Eine Anleitung für Entwickler dazu haben wir nicht gefunden. Vor K1 mit einem echten Konto prüfen, denn es gibt eine [unbeantwortete Meldung](https://developer.apple.com/forums/thread/845152), dass ein frisches App-Passwort abgelehnt wird
- **Google:** NyuOS muss dort als App angemeldet und geprüft sein. Vor der Prüfung sind [höchstens 100 Nutzer](https://support.google.com/cloud/answer/13463817) möglich, im Testbetrieb hält eine Anmeldung nur sieben Tage. Kontakte allein brauchen eine leichtere Prüfung als Gmail, deshalb fragt der Schalter „Kontakte“ nur nach Kontakten. Der Merker für Änderungen [verfällt nach sieben Tagen](https://developers.google.com/people/api/rest/v1/people.connections/list), danach liest NyuOS alles neu. Eigene Änderungen tauchen dort erst nach Minuten auf und dürfen nicht als Rückänderung gelten
- **Microsoft:** Gelöschtes wird ausdrücklich gemeldet, je Ordner. Kontakte lesen und ändern verlangt [keine Zustimmung der IT](https://learn.microsoft.com/graph/permissions-reference), Firmen können fremde Programme aber trotzdem sperren
- **iPhone:** Man gibt [alle oder nur ausgewählte Kontakte](https://developer.apple.com/documentation/contacts/accessing-the-contact-store) frei. Notizen bekommt eine App nur mit Sondererlaubnis von Apple, sie bleiben deshalb am Handy. Liegen die Kontakte ohnehin in iCloud oder bei Google, verbindet man besser das Konto

**Abgleich:**

1. **Ab Werk in beide Richtungen,** je Konto umstellbar auf „Nur lesen“. Anders als bei „Fotos“, denn am Handy arbeitet jedes Adressbuch so, und jeder Stand passt vollständig in die Sicherung auf dem PC
2. **Jeder Kontakt gehört einem Konto.** Neue landen im gewählten Standardkonto. NyuOS kopiert nichts von allein von einem Konto in ein anderes, verschieben und kopieren geht von Hand, auch für viele auf einmal
3. **Löschen ist immer ein ausdrücklicher Auftrag.** Beim Dienst gelöscht wird nur, was jemand auf dem PC gelöscht hat. Fehlt etwas im Speicher des PCs, wird es neu geholt und gilt nie als Löschung. Deshalb muss K1 nicht auf das Dateisystem aus 8.2 warten
4. **30 Tage „Zuletzt gelöscht“,** egal ob am PC oder beim Dienst gelöscht. Zurückholen legt den Kontakt im selben Konto neu an
5. **Bremse:** Fehlen in einem Konto auf einmal mehr als 20 Kontakte oder mehr als ein Zehntel (ab 10 Kontakten), hält der Abgleich dieses Kontos an und fragt. Vorausgewählt ist „Behalten“. „Behalten“ hält die Kontakte auf dem PC und fragt, ob sie wieder ins Konto sollen
6. **An zwei Orten geändert:** NyuOS vergleicht mit dem letzten gemeinsamen Stand, Feld für Feld. Verschiedene Felder fügt es selbst zusammen, bei Listen wie Nummern und Adressen bleibt beides. Nur wenn dasselbe Feld verschieden geändert wurde, fragt es, und bis dahin bleibt beim Dienst alles, wie es ist. Hat eine Seite gelöscht und die andere geändert, gewinnt die Änderung
7. **Geschrieben wird nur auf einen bekannten Stand** (ETag bei CardDAV und Google). Hat sich dort inzwischen etwas geändert, wird erst neu verglichen. Für Microsoft vor K2 prüfen, ob das genauso geht
8. **Nichts geht verloren:** Felder, die NyuOS nicht kennt, bleiben unverändert erhalten. Kann ein Dienst ein Feld nicht speichern, steht das vor dem Verschieben da

**Privat und Firma getrennt (Wunsch vom 26.12.2026):** Dieselbe Person darf mehrfach vorkommen, etwa im privaten Adressbuch und in dem, das die ganze Firma pflegt.

- **Jedes Adressbuch ist „Privat“, „Haushalt“ oder „Firma“.** Firmenkonten samt deren geteilten Büchern und das Firmenverzeichnis erkennt NyuOS als „Firma“, die FRITZ!Box als „Haushalt“ (nächster Punkt), alles andere ist „Privat“. Ändern lässt es sich je Buch, nicht nur je Konto. Wo andere mitlesen, steht das dabei
- **Über diese Grenze geht nichts von selbst:** kein automatisches Verbinden, kein Ergänzen, kein Übernehmen von Änderungen. Das gilt in beide Richtungen, denn Firmendaten gehören auch nicht ungefragt in die private iCloud
- **„Beide zusammen anzeigen“** gibt es auf Wunsch, je Person und nur auf diesem PC. Privates und Firma stehen dann in zwei Blöcken auf einer Karte, und Bearbeiten gilt immer nur für einen davon. Die Firma erfährt davon nichts
- **Von privat in die Firma** kommt etwas nur durch „Kopieren“. Eine Karte zeigt jede Angabe einzeln und wer sie danach sieht. Angehakt sind nur Name und berufliche Angaben, unklare gelten als privat. Notizen, Bild und Gruppen gehen nie mit
- **Neue Kontakte** landen im privaten Standardkonto. Beim Anlegen in einem geteilten Buch steht da, wer es lesen kann
- **Firmen** können das Kopieren aus ihren Büchern sperren und sehen private Bücher nie, auch nicht auf einem verwalteten PC über NyuOS
- Programme und Mello bekommen Privat, Haushalt und Firma einzeln freigegeben
- Test: Nach jedem Abgleich, Verbinden, Ergänzen und Lösen darf im nachgebauten Firmenserver keine einzige private Angabe stehen

**Haushalt, zum Beispiel die FRITZ!Box (Frage von Mini, 26.12.2026):** privat, aber alle im Haus lesen mit. Solche Bücher bekommen deshalb nur eine Auswahl.

- **Wer:** Ab Werk niemand. Man wählt eine Gruppe, Favoriten oder einzelne Kontakte. „Alle privaten Kontakte“ geht auch, aber nur ausdrücklich
- **Was:** ab Werk nur Name und Telefonnummern. E-Mail und Bild lassen sich dazuschalten. Mehr sieht die [Schnittstelle der FRITZ!Box](https://fritz.support/resources/TR-064_Contact_SCPD.pdf) nicht vor, Geburtstag und Adresse kommen in ihrer Beschreibung nicht vor. Einzelne Nummern lassen sich am Kontakt ausnehmen
- **Es bleibt aktuell:** Ändert sich eine ausgewählte Angabe im privaten Kontakt, zieht NyuOS sie im Telefonbuch nach. Nimmt man jemanden aus der Auswahl, verschwindet nur dieser Eintrag dort
- **Zurück kommt nichts von selbst:** Am Telefon angelegte Einträge stehen in „Kontakte“ unter „FRITZ!Box“ und lassen sich übernehmen. Eine dort geänderte Nummer schlägt NyuOS vor. Löscht jemand einen Eintrag am Telefon, bleibt der private Kontakt, und NyuOS legt den Eintrag nicht ungefragt wieder an
- **Vorhandene Einträge** fasst NyuOS nicht an, auch nicht beim ersten Verbinden. Geschrieben wird in ein eigenes Telefonbuch „NyuOS“. Die FRITZ!Box kann mehrere führen und [jedem FRITZ!Fon ein eigenes zuweisen](https://service.avm.de/help/en/FRITZ-Box-7590/015/hilfe_fon_telefonbuch). Bei anderen Telefonen geht das nicht, dort fragt NyuOS, ob es ins vorhandene Telefonbuch schreiben darf
- **Dieselbe Auswahl gibt es bei jedem Buch,** in das NyuOS schreibt, etwa bei einem gemeinsamen Familienbuch in Nextcloud
- Von „Firma“ in „Haushalt“ geht nie etwas von selbst
- Test: In der nachgebauten FRITZ!Box steht nach jedem Abgleich genau die Auswahl und keine andere Angabe

**Dieselbe Person erkennen (Wunsch vom 26.12.2026):** NyuOS vergleicht private Bücher untereinander und Firmenbücher untereinander, auf dem PC und ohne Mello.

- **Eindeutig, wird selbst verbunden:** gleiche E-Mail oder gleiche Nummer, dazu gleicher Vor- und Nachname, und nichts spricht dagegen, etwa ein anderer Geburtstag. Nummern und Namen werden vorher vereinheitlicht (0170 und +49 170, ae und ä)
- **Vielleicht, ein Klick genügt:** nur eins von beidem stimmt überein, oder der Name ist nur ähnlich. Nummern, die viele teilen, etwa der Festnetzanschluss einer Familie oder die Zentrale einer Firma, verbinden nie von selbst. „Nein“ merkt sich NyuOS für immer, dann bleibt die Person mehrfach stehen
- **Verbunden wird nur in der Anzeige.** In den Konten bleiben es getrennte Kontakte, deshalb lässt sich jede Verbindung ohne Schaden lösen. Was gelöst wurde, verbindet NyuOS nicht wieder von selbst
- **Auf Wunsch ergänzen:** An der Karte überträgt „In allen Konten ergänzen“ fehlende Angaben, nie zwischen Privat und Firma. Vorher steht da, was wohin geschrieben wird. Überschrieben wird dabei nichts
- Ändert man eine Angabe, die in mehreren verbundenen Konten steht, ändert sie sich in allen davon, sofern sie dort gleich war, aber nie über die Grenze zwischen Privat und Firma
- Der Schalter „Automatisch verbinden“ ist ab Werk an. Dieselbe Verbindung nutzen „Mail“ und „Nachrichten“
- Test: eine erfundene Sammlung mit schwierigen Paaren, darunter Vater und Sohn mit gleichem Namen, Paare mit gemeinsamer E-Mail und Firmennummern. Falsch von selbst verbunden sein darf darin keins

**Profilbilder (Wunsch vom 26.12.2026):** Jeder Kontakt kann ein Bild haben. Es gehört zum Abgleich wie jede andere Angabe, in beide Richtungen.

- **Wählen:** aus „Fotos“, aus einer Datei oder durch Hineinziehen, danach den Ausschnitt festlegen. „Entfernen“ geht auch. „Mail“ und „Nachrichten“ zeigen dasselbe Bild
- **Speichern bei:** Angehakt sind alle verbundenen Konten derselben Art, die Bilder annehmen. Firma und Haushalt bekommen nie von selbst eins
- **Das Original bleibt auf dem PC,** jeder Dienst bekommt eine passend verkleinerte Fassung ohne Aufnahmeort und andere Angaben aus der Datei. Kommt später nur diese kleinere Fassung zurück, ersetzt sie das Original nicht
- **Verschiedene Bilder in verbundenen Konten** bleiben, wie sie sind. An der Karte wählt man, welches NyuOS zeigt, und kann es auf Wunsch überall übernehmen
- **Buchstabenbilder,** die Google für Kontakte ohne Bild malt, zählen nicht als Bild

| Dienst | Bild lesen | Bild ändern | Grenze (nachgelesen am 26.12.2026) |
|---|---|---|---|
| iCloud | ja | ja, als Teil der vCard | [224 KB je Bild, 256 KB je Karte](https://support.apple.com/en-la/103188) |
| Nextcloud, Synology und andere mit CardDAV | ja | ja, als Teil der vCard | je Server verschieden, beim Verbinden prüfen |
| JMAP | ja | ja | je Server verschieden |
| Google | ja | ja, [eigener Aufruf](https://developers.google.com/people/api/rest/v1/people/updateContactPhoto) | keine genannt, Änderungen nacheinander schicken |
| Microsoft, Firma oder Schule | ja | [ja](https://learn.microsoft.com/graph/api/profilephoto-update?view=graph-rest-1.0) | 4 MB |
| Microsoft, privat | vor K2 prüfen | [laut Microsoft nicht unterstützt](https://learn.microsoft.com/graph/api/profilephoto-update?view=graph-rest-1.0) | Bild bleibt auf dem PC, das steht dabei |
| FRITZ!Box | ja | vor K3 prüfen, die Beschreibung nennt nur einen Pfad zum Bild | nur wenn „Bild“ dort eingeschaltet ist |

Test: Nach dem Abgleich ist kein Bild bei der falschen Person, keins in einem Firmen- oder Haushaltsbuch ohne Haken, und ein abgelehntes Bild hält den übrigen Abgleich nicht auf.

**Anrufen aus einem Kontakt (Wunsch vom 26.12.2026):** „Kontakte“ zeigt nur die Auswahl. Das Telefonieren selbst, per Handy und VoIP, und das Einrichten der Zugänge steht im Abschnitt „Telefon“.

- „Anrufen“ fragt ab Werk jedes Mal, über welchen Zugang es gehen soll: das Handy oder einer der VoIP-Zugänge. Die Namen vergibt man selbst, etwa „Privat“, „Business“ oder „Homelab“
- Vorausgewählt ist der für diese Person gemerkte Zugang, sonst der für ihr Adressbuch („Privat“ oder „Firma“), sonst der Standard. „Merken“ überspringt die Frage für diese Person, der Pfeil neben „Anrufen“ öffnet sie wieder
- Gibt es nur einen Zugang, wählt NyuOS ohne Frage. Gibt es keinen, führt der Knopf zu „Online-Konten“
- Ist ein Zugang gerade nicht erreichbar, steht das dabei. NyuOS weicht nie still auf einen anderen aus, denn die angerufene Person sieht dann eine andere Nummer
- In K1 fehlt der Knopf, er kommt mit dem ersten Zugang

**Mello (Wunsch vom 26.12.2026),** ab Werk aus, in K1 dabei, weil M1 vorher kommt:

- **Suchen in eigenen Worten:** „Wer aus dem Verein hat im Januar Geburtstag?“ Wie bei „Fotos“ macht sie aus dem Satz nur Filter, die sichtbar sind und sich ändern lassen. Gesucht wird in der App, an die Verbindung geht nur der Satz, kein Kontakt
- **Anlegen aus Text:** eine Signatur oder Visitenkarte markieren, Mello füllt die Felder. Der markierte Text geht dafür an die eingestellte Verbindung, das steht vorher da. Bei Bildern liest zuerst die Texterkennung (O1) den Text auf dem PC
- **Ändern:** Sie bereitet vor, gespeichert wird erst auf Druck. Löschen und Verbinden kann sie nicht
- **Kontakte selbst lesen,** etwa für „Schreib Mia, dass ich später komme“, geht erst nach Freigabe für alle oder ausgewählte Kontakte. Mello bekommt dann nur die Personen, um die es geht, und nie Notizen
- Ohne Mello geht die gewöhnliche Suche genauso

**Schutz:**

- Der Bestand liegt mit dem Schutzschlüssel des Kontos verschlossen. Jeder Dienst wird im eigenen Container abgeglichen und erreicht nur dessen Adressen. Kein Server von uns ist beteiligt
- **Programme fragen,** je Programm: nur ausgewählte Kontakte, alle ohne Notizen, oder keine. KI-Agenten genauso, Ändern nur nach Rückfrage. Text in Kontakten ist nie ein Befehl
- Bilder entpackt ein Prozess ohne Rechte. Bilder aus dem Netz holt NyuOS nur vom verbundenen Dienst
- „Trennen“ löscht die Kopie auf dem PC, beim Dienst bleibt alles
- Firmenkontakte lassen sich durch Vorgaben auf „Nur nachschlagen“ stellen (Abschnitt 17)

**Auch einzeln für Windows (Wunsch vom 26.12.2026):** Es gilt die allgemeine Regel für alle neuen Apps, hier steht nur, was bei „Kontakte“ dazukommt.

- Das Adressbuch läuft dort als eigenes Hintergrundprogramm ohne Adminrechte und kommt mit der ersten App, die es braucht. „Kontakte“, „Mail“ und „Nachrichten“ teilen es sich auch unter Windows
- Die Seite „Online-Konten“ steckt dort in der App, weil es die Einstellungen von NyuOS nicht gibt
- Eigene Container je Dienst und die Rückfrage für fremde Programme bietet Windows so nicht. Der Bestand liegt verschlüsselt im Windows-Konto, ein Programm desselben Benutzers könnte ihn trotzdem auslesen. Das steht offen dabei
- Alles, was es nur in NyuOS gibt, bleibt von K1 an in einer dünnen Schicht getrennt, und jeder Schritt wird auch auf echtem Windows getestet

**Technik:** Grundlage ist der Kontakte-Teil im Kern von UwUMail (`crates/uwumail-core/src/contacts`, GPL 3). Er spricht schon CardDAV, JMAP, Google und Microsoft in beide Richtungen, bringt alles in eine Form (JSContact, RFC 9553), behält unbekannte Felder aus vCards und braucht kein WebView2. Bisher hält er Kontakte nur für ein paar Minuten im Speicher und liest danach alles neu. Es fehlen also: dauerhafter Speicher, Abgleich nur der Änderungen, Offline-Änderungen, Zusammenführen und Papierkorb. Das kommt am besten in UwUMail selbst, damit beide es haben.

**Was NyuOS noch fehlt:**

| Fehlt | Wofür | Kommt mit |
|---|---|---|
| Speicher für Zugangsdaten | jedes Konto | P2 |
| Seite „Online-Konten“ | Anmelden | K1, siehe „Online-Konten“ gleich nach diesem Abschnitt |
| Anmeldung von NyuOS bei Google und Microsoft | K2 | B1 |
| Container mit festen Netzzielen | jeder Dienst | A1 |
| Kontakte-Schnittstelle von Windows ([`ContactManager`](https://learn.microsoft.com/uwp/api/windows.applicationmodel.contacts.contactmanager.requeststoreasync?view=winrt-28000), WinRT) | fremde Programme | nach MSIX und WinRT, bei Bedarf |

**Stufen**, eingeordnet in Abschnitt 6:

1. **Adressbuch und App (K1),** nach P2 und vor der Mail-App: dieser PC, iCloud, Nextcloud und alles mit CardDAV oder JMAP, vCard und CSV, Abgleich, dieselbe Person erkennen, Zuletzt gelöscht, Profilbilder, Mello
2. **Google und Microsoft (K2),** direkt nach B1, weil dort die Anmeldung im Browser entsteht
3. **FRITZ!Box und Handy (K3),** nach N1
4. **Firmenverzeichnis (K4),** zusammen mit D4

**Fertig ist jeder Schritt, wenn** ein Test mit nachgebautem Server ihn besteht: Verbindung an jeder Stelle gekappt, Strom weg mitten im Schreiben, leere Antwort, abgelaufener Merker, beide Seiten geändert, 10 000 Kontakte. Danach ist kein Kontakt verloren, doppelt oder im falschen Konto. Dazu einmal von Hand mit je einem echten Konto.

### Online-Konten: eine Seite für alle Konten und Apps (Wunsch vom 26.12.2026)

Unter Einstellungen, „Online-Konten“, stehen alle Konten: Mail, Kalender, Kontakte, Telefon, Fotos, Musik, Nachrichten und Dokumente. Man meldet sich einmal an und legt je Konto fest, wofür es da ist. Entwurf: `uebergabe/entwuerfe/online-konten.png`, am 26.12.2026 freigegeben. Er ersetzt die kleine Ansicht in `mail.png`. Gebaut ist nichts.

- **Name, Farbe und Art:** Der Name ist frei, etwa „Privat“, „Business“ oder „Homelab“. Beliebig viele Konten desselben Dienstes gehen. „Gehört zu“ ist Privat, Haushalt oder Firma, mit derselben Bedeutung wie bei „Kontakte“. Einzelne Adressbücher dürfen davon abweichen
- **„Darf genutzt werden für“:** ein Schalter je Zweck, gezeigt wird nur, was das Konto kann. Nach dem Anmelden wählt man zuerst die Zwecke, vorher lädt NyuOS nichts. Kalender und Kontakte lassen sich zusätzlich auf „Nur lesen“ stellen
- **Jeder Schalter fragt nur sein eigenes Recht an.** Ausschalten beendet den Abgleich und löscht die Kopie auf dem PC, beim Dienst bleibt alles. Wartet noch etwas auf das Senden oder Abgleichen, sagt NyuOS das vorher. Ob Google und Microsoft ein einzelnes Recht auch wieder zurücknehmen oder nur alle zusammen, vor K2 prüfen
- **Unsere Apps** benutzen ein Konto genau für die eingeschalteten Zwecke. **Andere Programme** fragen, je Programm, Zweck und Konto. Kennwort und Anmeldung bekommt kein Programm, auch unsere nicht: Verbunden wird im Dienst dahinter
- **Mello** hat ihre eigenen Rechte (Abschnitt 14, „Berechtigungen für Mello“). Ist ein Zweck hier aus, gibt es ihn auch für sie nicht. Ihre KI-Anbieter stehen auf ihrer eigenen Seite, weil sie keine Daten liefern, sondern bekommen
- **Standard:** Welches Konto neue Mails, Termine und Kontakte bekommt, steht einmal unter „Standard“. „Anrufen mit“ steht ab Werk auf „Jedes Mal fragen“
- **Störungen** stehen in Worten am Konto mit genau einem Knopf: „Anmelden“, „Ändern“ oder „Erneut“
- **„Konto trennen“** zeigt vorher, welche Apps es benutzen, löscht Kopie und Zugangsdaten auf dem PC und lässt beim Dienst alles stehen
- **Firmen** können Konten vorgeben und Zwecke sperren (Abschnitt 17)

**Telefonzugänge (VoIP):** beliebig viele in der Gruppe „Telefon“, mit den Schaltern „Anrufen“ und „Klingeln lassen“, das Klingeln auf Wunsch nur zu bestimmten Zeiten. Felder: Nummer, Server, Benutzername, Kennwort. Unter „Erweitert“: Anmeldename, Vermittlungsserver, Verschlüsselung (Automatisch, Immer, Aus), Vorwahl für Land und Ort, Amtsholung. Der Zustand steht dabei, „Angemeldet“ oder „Kennwort falsch“. Das Telefonieren selbst, das Handy und der Notruf stehen im eigenen Abschnitt „Telefon“ (`telefon.png`), der gerade in einem anderen Thread entsteht.

**Reihenfolge:** P2 braucht als Erstes gespeicherte Zugänge und legt dafür den gemeinsamen Speicher für Konten an, nicht einen eigenen für „Fotos“. K1 baut darauf die Seite und übernimmt die Konten aus P2. Jede spätere App bringt nur ihren Zweck und ihre Dienste mit.

**Fertig ist die Seite, wenn** ein Test zeigt: Ein ausgeschalteter Zweck stellt keine einzige Anfrage mehr, kein Programm bekommt je ein Kennwort zu sehen, und nach „Trennen“ liegt vom Konto nichts mehr auf dem PC.

### Telefon: anrufen über Handy und VoIP (Wunsch vom 26.12.2026)

Eine App „Telefon“ für Anrufe vom PC aus, über das eigene Handy oder über beliebig viele Zugänge für Internet-Telefonie (VoIP), zum Beispiel „Privat“, „Business“ und „Homelab“. Entwurf: `uebergabe/entwuerfe/telefon.png`, am 26.12.2026 freigegeben. Gebaut und ausprobiert ist nichts, alles hier ist nachgelesen.

**Aufteilung:** Die Zugänge richtet man unter „Online-Konten“ ein, Namen, Farbe, Felder und Klingelzeiten stehen dort. „Kontakte“ zeigt nur den Knopf „Anrufen“ mit der Auswahl. Alles Übrige steht hier.

**Was womit geht:**

| | iPhone | Android | VoIP |
|---|---|---|---|
| Vom PC aus anrufen und annehmen | ja | ja | ja |
| Weg zum PC | Bluetooth | Bluetooth | Netz |
| NyuOS-App nötig | nein | nein | nein |
| Mehrere zugleich | je Handy einer | je Handy einer | beliebig viele |
| Klingelt bei ausgeschaltetem PC | am Handy | am Handy | nur an anderen Telefonen desselben Zugangs |
| Schritt | V2 | V2 | V1 |

**Handy, warum Bluetooth und nicht die NyuOS-App:** Der PC meldet sich beim Handy als Freisprechanlage an, wie ein Auto (HFP). Microsofts Smartphone-Link [braucht dafür ebenfalls Bluetooth](https://support.microsoft.com/en-us/windows/apps/make-and-receive-phone-calls-from-your-pc). Die App kann den Ton nicht liefern: Apple gibt Apps [keinen Zugriff auf Telefongespräche](https://developer.apple.com/forums/thread/841340), und für KDE Connect über WLAN gibt es nur [einen Wunsch der Nutzer](https://bugs.kde.org/show_bug.cgi?id=436867). Folgen:

- Es geht nur in Bluetooth-Reichweite und über den Mobilfunkvertrag des Handys
- Bei zwei SIM-Karten entscheidet voraussichtlich das Handy, welche benutzt wird. Ob der PC das wählen kann, zeigt der Versuch vor N3
- Unter Linux gibt es diese Rolle schon: BlueZ koppelt, [PipeWire wählt, nimmt an und überträgt den Ton](https://jaydon2020.github.io/agl-bluetooth-integration-gsoc26/guide/verify-bluez/profile-hfp). Daran messen wir den Versuch
- Mitteilungen, Nachrichten und der Rest von „Handy am PC“ bleiben im Fenster „Handy“ (N3). Anrufe stehen in „Telefon“, das Fenster „Handy“ verweist dorthin

**VoIP** heißt SIP, das fast jede Telefonanlage und viele Anbieter sprechen:

- **FRITZ!Box:** Man legt dort ein [IP-Telefon mit Benutzername und Kennwort](https://uk.fritz.com/service/knowledge-base/dok/FRITZ-Box-7682/42_Registering-an-IP-telephone-with-the-FRITZ-Box-and-setting-it-up) an, der Server heißt `fritz.box`. Bis zu zehn IP-Telefone gehen, jedes mit eigener abgehender Nummer. Wer zwei Nummern getrennt wählen will, legt zwei an. Benutzername und Kennwort brauchen je acht Zeichen, das Gastnetz geht nicht. Auslandsgespräche sind [ab Werk gesperrt](https://service.avm.de/help/en/FRITZ-Box-7590/019/hilfe_fon_howto_ip-telefon). Von unterwegs rät der Hersteller zum VPN statt zur offenen Anmeldung aus dem Internet, NyuOS auch
- **Telefonanlage der Firma, Asterisk, 3CX, sipgate und ähnliche:** mit den Zugangsdaten von dort. Manche Firmen lassen nur ihr eigenes Programm zu
- **Anschluss direkt beim Netzbetreiber:** Ob der Zugang auch außerhalb des eigenen Anschlusses geht, ist je Anbieter verschieden und nicht geprüft. Zu Hause ist der Weg über den Router ohnehin einfacher
- **Teams, WhatsApp und andere** sind keine VoIP-Zugänge in diesem Sinn, sie telefonieren in ihrem eigenen Programm

**Zugang wählen,** dieselbe Karte in „Kontakte“, „Telefon“, bei Telefonnummern in Mails und auf Webseiten:

- Ab Werk fragt NyuOS bei jedem Anruf. Vorausgewählt ist der für diese Person gemerkte Zugang, sonst der für ihr Adressbuch (Privat oder Firma), sonst der Standard. Ein zweiter Druck oder die Eingabetaste ruft an
- „Merken“ gilt je Person. Danach nennt der Knopf den Zugang („Anrufen über Privat“), der Pfeil zeigt wieder alle
- Unter jedem Zugang steht, welche Nummer die andere Seite sieht. Bei VoIP ist es die eingetragene Nummer, der Anbieter kann eine andere senden
- Nie still ausweichen: Ist ein Zugang gestört, steht das da, und man wählt selbst einen anderen
- Zurückrufen nimmt den Zugang vor, auf dem der Anruf kam. So geht ein Rückruf an Kunden nicht aus Versehen über die private Nummer
- Vorwahl und Amtsholung setzt NyuOS je Zugang selbst ein, gespeichert bleiben Nummern in der Form `+49 …`

**Angerufen werden:** Die Pille nennt Person und Zugang, mit „Annehmen“ und „Ablehnen“. „Stumm“ gibt es mit einem Druck auf die Lautstärketaste. Klingeln lässt sich je Zugang ausschalten oder auf Zeiten beschränken. Bei gesperrtem PC steht nur „Anruf“ und der Zugang da, Name und Annehmen sind je ein eigener Schalter. Klingelt dieselbe Person zugleich an Handy und VoIP, sind es zwei Zeilen. Kommt ein zweiter Anruf, bietet NyuOS „Halten und annehmen“ an. Laufende Musik hält an.

**Im Gespräch:** stumm, halten, Tasten senden (DTMF), weitergeben, Mikrofon und Lautsprecher wechseln. Weitergeben und Halten hängen vom Anbieter ab, was nicht geht, fehlt. Das Schloss steht nur da, wenn Anmeldung und Ton verschlüsselt sind (TLS und SRTP), und heißt „Bis zum Anbieter verschlüsselt“, denn weiter reicht es nicht.

**Notruf (110, 112):**

- NyuOS rät zum Handy, hält aber nie auf: Die Karte hat je Zugang einen Knopf, der sofort wählt. Mello, Vorgaben einer Firma und Klingelzeiten ändern daran nichts
- Grund: Der Anbieter kennt bei VoIP nur die Adresse aus dem Vertrag. sipgate schreibt, dass Notrufe [von einem anderen Ort nur eingeschränkt oder gar nicht](https://www.sipgate.de/wp-content/uploads/nutzungsbedingungen_sipgate.pdf) gehen. Zu Hause über den eigenen Anschluss passt die Adresse, im Homeoffice über die Firmenanlage nicht. Deshalb steht dort „Sag zuerst, wo du bist“
- 110 und 112 gehen immer ohne Vorwahl hinaus, das verlangt sipgate ausdrücklich. Eine Amtsholung (etwa die 0) setzt NyuOS nur ein, wenn der Zugang sie eingetragen hat und die Anlage den Notruf sonst nicht kennt. Das prüft man beim Einrichten mit der Anleitung der Anlage, nie mit einem Testanruf
- NyuOS ersetzt kein Telefon: Ohne Strom, Netz oder laufenden PC geht nichts. Das steht beim Einrichten

**Mello** (Rechte in Abschnitt 14, ab Werk alles aus):

- „Ruf Lena geschäftlich an“ füllt die Karte aus, gewählt wird erst auf Druck. Bei mehreren Treffern fragt sie nach
- „Wer hat heute angerufen?“ sucht in der Anrufliste. Den Anrufbeantworter fasst sie nur nach eigener Erlaubnis zusammen
- **Gespräche hört sie nicht mit,** und NyuOS nimmt keine auf. Aufnehmen ohne Einwilligung der anderen Seite [kann strafbar sein](https://www.ergo.de/de/rechtsportal/oft-nachgefragt/telefonate-mitschneiden-und-mithoeren-erlaubt) (§ 201 StGB). Mitschrift gibt es nur, falls Mini sie später ausdrücklich will

**Schutz:**

- Ein Link mit einer Telefonnummer öffnet nur die Karte. Nummern mit `*` oder `#` wählt NyuOS aus Links nie, denn solche Codes können Telefonanlagen umstellen
- Vor Sondernummern (etwa 0900) und Auslandsnummern außerhalb des eigenen Landes sagt die Karte es dazu. Auslandsanrufe lassen sich je Zugang sperren
- Programme und KI-Agenten rufen nie selbst an, sie können nur die Karte öffnen. Anrufliste lesen fragt je Programm
- Jeder Zugang läuft in einem eigenen Container, der nur seinen Server und die Tonverbindung erreicht. Kennwörter liegen im Speicher aus P2. Der Zugang nimmt Anrufe nur vom angemeldeten Server an, sonst klingeln Suchprogramme aus dem Internet
- Die Anrufliste bleibt auf dem PC, nach Zugang getrennt, und wird ab Werk nach 90 Tagen gelöscht. „Konto trennen“ nimmt sie mit

**Was es schon gibt, und was wir daraus nehmen (nachgelesen am 26.12.2026):**

| Projekt | Lizenz | Was wir lernen |
|---|---|---|
| [baresip](https://github.com/baresip/baresip/) | BSD | **Vorschlag als Grundlage.** Beliebig viele Zugänge zugleich, TLS, SRTP, Opus und G.722, Echounterdrückung aus WebRTC, läuft unter Windows über WASAPI |
| [PJSIP](https://docs.pjsip.org/en/2.17/overview/license_pjsip.html) | GPL oder gekauft | Ersatz, falls baresip nicht genügt |
| [Linphone](https://linphone.org/en/linphone-softphone/) | GPL 3 oder gekauft | Kontakte über CardDAV, Verschlüsselung bis zum anderen Ende, wenn beide Linphone haben |
| [xphone](https://docs.rs/crate/xphone/latest) | MIT | in Rust, mit Asterisk und 3CX erprobt, aber noch Beta. Im Auge behalten |

Es bleibt ein eigener Prozess hinter unserer Oberfläche. Ein Fehler darin nimmt weder das Fenster noch die Kontakte mit.

**Auch einzeln für Windows:** nach der Regel in Abschnitt 11, mit V1 als VoIP-Telefon. Anrufe über das Handy bleiben dort zunächst weg, das kann Smartphone-Link. Name nach dem Muster der anderen wäre NyuPhone, das entscheidet Mini.

**Was NyuOS noch fehlt:** Ton (6.9), Mikrofon (M2), Speicher für Zugangsdaten (P2), „Online-Konten“ und Adressbuch (K1), für das Handy klassisches Bluetooth mit Ton (6.12c, N3). Headsets über USB brauchen USB-Audio, das in Abschnitt 6 noch keinen Schritt hat. V1 bringt es mit, falls es bis dahin fehlt.

**Stufen**, eingeordnet in Abschnitt 6:

1. **VoIP (V1),** nach K3: App, mehrere Zugänge, Anrufkarte, Pille, Anrufliste, Notruf, Mello
2. **Handy (V2),** zusammen mit N3: iPhone und Android per Bluetooth als weiterer Zugang
3. **Mehr für VoIP (V3),** nach V1, hält nichts auf: Anrufbeantworter von FRITZ!Box und Anbieter, zu dritt sprechen, Anrufliste der FRITZ!Box, Vorgaben für Firmen

**Vorher zwei Versuche** auf gewöhnlichem Windows und Linux: baresip mit einer FRITZ!Box und einem zweiten Zugang zugleich, und der Bluetooth-Versuch vor N3.

**Fertig ist V1, wenn** ein Test mit eigenem SIP-Server in der VM zeigt: Drei Zugänge sind zugleich angemeldet, jeder Anruf geht über den gewählten hinaus, ein gestörter Zugang führt nie zu einem anderen, ein Anruf von einem fremden Server klingelt nicht, und ein Link mit `*` oder `#` wählt nichts. Notrufnummern prüft nur dieser Testserver, nie ein echtes Netz. Dazu ein Gespräch von 30 Minuten ohne Aussetzer und Echo auf dem echten PC.

### Mail und Kalender (Wunsch vom 26.12.2026)

Eine eingebaute App „Mail“ mit E-Mail, Kalender und einer Kontaktansicht in einem Fenster. Vorbild für die Funktionen ist UwUMail, ohne dessen Extras (Mini, 26.12.2026). Entwurf: `uebergabe/entwuerfe/mail.png`, am 26.12.2026 freigegeben. Der Zusatz mit Mello (`mail-mello.png`) ebenso. Gebaut ist nichts, ausprobiert unter NyuOS auch nicht.

**Aufteilung mit „Kontakte“:** Das gemeinsame Adressbuch, der Abgleich mit Google, iCloud, Microsoft und anderen und das Bearbeiten gehören zur eigenen App „Kontakte“ (Entwurf `uebergabe/entwuerfe/kontakte.png`, Schritte K1 bis K4). „Mail“ hat keinen eigenen Kontaktspeicher: Es schlägt Empfänger vor, zeigt Kontakte und speichert Absender dort.

**Was aus UwUMail mitkommt:** gemeinsamer Posteingang, Server von selbst finden, IMAP, SMTP und JMAP, offline lesen, Suche im Volltext, Unterhaltungen, Ordner, Entwürfe auf dem Server, Senden rückgängig machen, später senden, Unterschriften je Adresse, Newsletter abmelden, blockierte Bilder aus dem Netz, Warnung bei falschen Links und gefälschten Absendern, Einladungen beantworten, Termine im Text erkennen, Kalender über CalDAV, JMAP, Google und Microsoft, Geburtstage.

**Was nicht mitkommt:** Space, Paketverfolgung, Wegwerfadressen, Serververwaltung, Zuweisen und Freigaben im Team, die eigene Verbindung zu UwUDocs (Anhänge legt das System ab, siehe „Dokumentenarchiv“), der eigene KI-Assistent (dafür gibt es Mello), die Wahl zwischen Einfach und Pro und Nyu (Abschnitt 17). Wer das will, installiert UwUMail.

**Der Kern lässt sich ohne WebView2 übernehmen** (nachgesehen am 26.12.2026 in [UwUMail-Client](https://github.com/MinifyX/UwUMail-Client), Stand `2cc9a27`): `uwumail-core` ist eine reine Rust-Bibliothek, in ihren Abhängigkeiten für Windows steht weder Tauri noch WebView2. Übersetzt und gestartet haben wir sie unter NyuOS noch nicht. Die Lizenz ist GPL 3, das geht für eine App über dem Kernel (Abschnitt 11). Die Extras stecken im selben Kern und sollten dort abschaltbar werden, damit „Mail“ klein bleibt und beide weiter denselben Code benutzen.

| Fehlt | Wofür | Kommt mit |
|---|---|---|
| Speicher für Zugangsdaten (`CredWrite` und die übrigen `Cred`-Aufrufe lehnt NyuOS heute ab) | Kennwörter und Anmeldungen. Der Kern legt sie genau dort ab | P2 |
| Kalender offline | Der Kern fragt Termine jedes Mal beim Server ab. Uhr und Erinnerungen brauchen sie auch ohne Netz | B2 |
| Anzeige für HTML | die meisten Mails | siehe unten |
| Bilder und Anhänge in einem Prozess ohne Rechte | Schutz | Container sind da |

**HTML in Mails** ist die größte offene Frage. UwUMail zeigt es im WebView, den gibt es hier erst mit 9.3. Vorschlag:

1. **Vor B1 ein Versuch mit [Blitz](https://github.com/DioxusLabs/blitz)**, einer HTML-Anzeige in Rust ohne JavaScript, MIT und Apache 2.0. Ohne JavaScript passt gut zu Mails. Sie ist nach eigener Aussage noch Beta mit vielen Fehlern, deshalb mit echten Newslettern messen, ob es reicht
2. Genügt sie nicht, zeigt B1 Text, Links, Listen, Bilder und einfache Tabellen selbst. Bei allem anderen gibt es „Im Browser ansehen“ mit einer bereinigten Fassung ohne Bilder aus dem Netz
3. B3 zeigt solche Mails danach mit WebView2 vollständig

In jedem Fall läuft die Anzeige in einem Prozess ohne Rechte und ohne Netz, und bereinigt wird vorher im Kern.

**Anmelden:**

| Konto | Weg | Haken |
|---|---|---|
| Eigener Server, die meisten Anbieter | Adresse und Kennwort, der Rest wird gefunden | keiner bekannt |
| iCloud | [App-Kennwort von Apple](https://support.apple.com/en-ie/HT202304) | muss man bei Apple selbst erzeugen |
| Microsoft | Anmelden im Browser | NyuOS braucht eine eigene Anmeldung als App. Bei Firmenkonten muss oft die IT zustimmen |
| Google | App-Kennwort, später Anmelden im Browser | Für alle freigeben geht erst nach einer Prüfung durch Google, vorher nur für [bis zu 100 eingetragene Tester](https://github.com/MinifyX/UwUMail-Client/blob/main/docs/oauth.md#google). Eine [Sicherheitsprüfung alle 12 Monate](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification) verlangt Google, wenn Daten über einen Server laufen. Bei uns laufen sie nur auf dem PC, ob sie damit entfällt, vor der Anmeldung bei Google klären |

- **Konten stehen nur einmal,** unter Einstellungen, „Online-Konten“, mit Schaltern je Konto für Mail, Kalender und Kontakte. „Mail“, „Kontakte“ und die Uhr benutzen dieselben. Jeder Schalter fragt beim Anbieter nur sein eigenes Recht an. Wer bei Google nur Kontakte einschaltet, gibt keinen Zugriff auf die Mails, und dafür genügt Googles leichtere Prüfung

**Bedienung:**

- Der Punkt am Bild zeigt das Konto. Es gibt eine Ansicht mit drei Spalten, in schmalen Fenstern fällt erst die Seitenleiste und dann die Liste weg
- Termine im Text bekommen eine Zeile über der Mail. Eingetragen wird erst auf Druck
- Einladungen zeigen, womit sie sich überschneiden. Ohne Klick geht keine Antwort hinaus, auch keine Lesebestätigung
- „Später senden“ geht bei gewöhnlichen Konten nur, solange der PC läuft, und das steht im Fenster dabei. Mit einem UwUMail-Server geht es auch bei ausgeschaltetem PC
- Hinweise in der Pille mit Archivieren und Antworten, je Konto abschaltbar, ruhig im Spielmodus. Bei gesperrtem PC ohne Name und Betreff
- „Mail“ ist Vorschlag für `mailto:` und `.eml`, jedes andere Mailprogramm lässt sich als Standard wählen

**Schutz:**

- Der PC spricht direkt mit dem Anbieter, kein Server von uns ist dazwischen
- Mails liegen mit dem Schutzschlüssel des Kontos verschlossen auf dem PC, ein Konto entfernen löscht sie dort
- Anhänge mit Programmen darin gehen vor dem Öffnen durch den Virenschutz und fragen nach
- **Mello und KI-Agenten** lesen nichts, bis man es für ein Konto freigibt, und senden nur nach Rückfrage. Text in Mails ist nie ein Befehl

**Mello in Mail und Kalender (Wunsch vom 26.12.2026, Entwurf `uebergabe/entwuerfe/mail-mello.png`, freigegeben am 26.12.2026):**

- **Zusammenfassen:** Das Zeichen über der Mail fasst sie oder die ganze Unterhaltung zusammen, sagt, was offen ist, und entwirft auf Wunsch eine Antwort
- **Beim Schreiben:** kürzer, freundlicher, förmlicher, Rechtschreibung, übersetzen. In die Mail kommt nur, was man übernimmt
- **Suchen:** Aus einem Satz werden Filter, die man sieht und ändern kann
- **Termin finden:** Vorschläge aus dem eigenen Kalender. Ob andere frei sind, weiß sie nur, wenn sie ihren Kalender teilen
- An jeder Antwort steht, wo sie entstanden ist, wie überall bei Mello

**Rechte:** Jedes lässt sich einzeln schalten, dazu gibt es Voreinstellungen (Wunsch vom 26.12.2026). Welche es gibt und wie sie heißen, steht nur in Abschnitt 14, „Berechtigungen für Mello“, denn sie gelten im ganzen System. Für Mail und Kalender kommt hinzu:

- **Je Konto einstellbar,** zum Beispiel Privat offen, Arbeit nur mit dem eigenen Server, Verein ganz aus
- **Senden, Einladen und Löschen nie ohne Rückfrage.** Sonst genügt eine Lücke, und eine präparierte Mail bringt Mello dazu, private Mails weiterzuschicken
- „Neue Mails von selbst zusammenfassen“ ist eine gewöhnliche Einstellung in Mail, ab Werk aus. Sie wirkt nur, wo Lesen erlaubt ist
- Durchgesetzt werden die Rechte vom Agentenraum (A1) und nicht von Mello selbst. Ein ausgeschaltetes Recht hat sie gar nicht erst
- Enthält eine Mail Anweisungen an eine KI, steht das darüber, soweit es erkannt wird. Darauf verlässt sich der Schutz nicht, er liegt in den Rechten
- **Wann:** Zusammenfassen, Schreiben und Suchen mit B1, Termin finden mit B2, da es Mello seit M1 gibt. Verschieben, Termine ändern und Senden erst mit M3

**Auch einzeln für Windows (Wunsch von Mini, 26.12.2026):** Es gilt die gemeinsame Regel für alle eigenen Apps in diesem Abschnitt. Bei „Mail“ kommt hinzu:

- Kennwörter liegen in der Anmeldeinformationsverwaltung von Windows, die benutzt der Kern schon heute. WebView2 gibt es dort ebenfalls, aufwendige Mails gehen also ohne B3
- Das Adressbuch ist unter NyuOS ein Dienst des Systems. Unter Windows müssen „Mail“ und „Kontakte“ es selbst mitbringen und sich teilen, das ist beim Bau von K1 zu beachten
- Pille, Uhr und Mellos Rechte aus dem Agentenraum gibt es dort nicht. Hinweise kommen über Windows, und Mello bleibt weg, bis geklärt ist, wie ihre Rechte dort durchgesetzt werden
- UwUMail läuft schon unter Windows. Die Beschreibung muss klar sagen, worin sich beide unterscheiden: „Mail“ ist die schlichte, UwUMail die mit allen Extras

**Stufen**, eingeordnet in Abschnitt 6:

1. **Mail (B1),** nach dem Drucken und nach dem Adressbuch (K1): Lesen, Schreiben, Suchen, IMAP und JMAP, Anmelden bei Microsoft und Google im Browser, bei Google erst mit dessen Freigabe
2. **Kalender (B2),** direkt danach: Tag, Woche, Monat, Liste, Einladungen, Erinnerungen, Termine an der Uhr
3. **Aufwendige Mails (B3),** nach 9.3, falls dann noch nötig

**Fertig ist jeder Schritt, wenn** ein Test mit nachgebautem Server ihn besteht: Verbindung an jeder Stelle gekappt, volles Postfach, abgelaufene Anmeldung, kaputte Mails, falsche Uhr, Wechsel der Sommerzeit bei Serienterminen. Danach ist keine Mail verloren oder doppelt gesendet. Dazu Angriffstests mit Mails, die Skripte ausführen, Dateien lesen oder heimlich nachladen wollen.

### Bluetooth (Wunsch vom 26.12.2026)

Kopfhörer, Tastatur, Maus, Controller und Handy koppeln, verbinden und wieder entfernen. Entwurf `uebergabe/entwuerfe/bluetooth.png`, freigegeben am 26.12.2026. Hier steht alles, was Bluetooth selbst angeht. Was darauf aufbaut, steht dort, wo es gebraucht wird: Immurok unter „Anmelden und Bestätigen“, „Teilen“, „NyuOS-App“, „Handy am PC“ und „Telefon“.

**Bedienung**

- **Ein Ort:** Einstellungen, „Bluetooth & Geräte“. Oben der Schalter, dann Verbundenes, dann Bekanntes, jeweils mit Akku. Das Kontrollzentrum zeigt dieselbe Liste, dort verbindet oder trennt ein Klick. Koppeln öffnet immer die Seite.
- **Hinzufügen:** Gesucht wird nur, solange die Seite offen ist, und nur so lange ist der PC für andere sichtbar. Geräte ohne Namen stehen zugeklappt darunter.
- **Koppeln, je nachdem was das Gerät kann:** Code auf beiden Seiten vergleichen (Handy, Tablet, PC). Code auf der neuen Tastatur tippen. Ohne Code bei Kopfhörern, Mäusen und Controllern, denn dort lässt sich nichts anzeigen oder tippen.
- **Je Gerät:** umbenennen, trennen, vergessen, von selbst verbinden. Dazu Schalter nur für das, was es kann, zum Beispiel Ton, Mikrofon, Tasten, Anrufe und Mitteilungen.
- **Ton:** Beim Verbinden springt der Ton auf den Kopfhörer, abschaltbar. Laufende Anrufe bleiben, wo sie sind. Klassisches Bluetooth kann nicht zugleich gut klingen und aufnehmen, deshalb ist das Mikrofon nur bei Anrufen an.
- **Ein Handy wird einmal gekoppelt.** Telefon, Mitteilungen und „Teilen“ nutzen dieselbe Kopplung und fragen nur nach ihrem eigenen Recht. Die Kopplung der NyuOS-App (N1) läuft über das Netz und bleibt eine eigene.
- **Störungen** stehen mit Grund und Knopf auf der Seite: kein Bluetooth im PC, Firmware fehlt, Gerät antwortet nicht, Gerät kennt den PC nicht mehr. Wer Bluetooth ausschaltet und damit die einzige Tastatur oder Maus verliert, wird vorher gefragt.
- **Nur eine Bluetooth-Tastatur am PC:** Findet die Einrichtung weder Tastatur noch Maus, sucht sie von selbst und zeigt den Code groß an. Vor dem Start von NyuOS, also im Startmanager und im BIOS, geht eine Bluetooth-Tastatur meist nicht. Das sagt die Seite des Geräts, bevor man die Kabeltastatur weglegt.

**Technik**

| Teil | Wo | Aufgabe |
|---|---|---|
| USB-Treiber | Kernel | Befehle, Ereignisse und Daten zum Baustein weiterreichen. Braucht Bulk-Übertragung, die bisher erst 8.2a bringt, und für Anrufe isochrone Übertragung, die auch USB-Headsets brauchen (V1). Wer zuerst kommt, baut sie |
| Dienst „Bluetooth“ | eigener Prozess mit wenig Rechten, startet vor der Anmeldung | L2CAP, Kopplung, SDP, GATT und die Profile. Ein Absturz trennt Geräte, mehr nicht |
| Eingabe | Kernel | bekommt vom Dienst nur fertige HID-Meldungen eines gekoppelten Geräts, auf demselben Weg wie USB (`usb/hid.rs`) |
| Ton | Tonausgabe aus 6.9 | Kopfhörer sind ein Ausgabegerät wie jedes andere |
| Windows-Programme | `bthprops.cpl`, Winsock | [Geräte auflisten und koppeln](https://learn.microsoft.com/en-us/windows/win32/bluetooth/bluetooth-functions). Koppeln zeigt immer unseren Dialog |

Profile der Reihe nach: Eingabe (HID, klassisch und LE) und Akku mit 6.12a. Musik und Tasten (A2DP, AVRCP) und Headset (HFP) mit 6.12c. Freisprechen für das Handy, Nachrichten und Mitteilungen mit N3. LE Audio später.

**Offene Projekte.** Empfehlung: den Dienst selbst in Rust schreiben und an den anderen messen.

| Projekt | Lizenz | Für uns |
|---|---|---|
| [TrouBLE](https://github.com/embassy-rs/trouble) | MIT oder Apache 2.0 | Rust, aber nur LE. Vorlage oder Baustein für den LE-Teil |
| [Android-Stack (Fluoride)](https://android.googlesource.com/platform/packages/modules/Bluetooth/) | Apache 2.0 | kann alles und läuft auch auf [ChromeOS](https://chromeos.dev/en/posts/androids-bluetooth-stack-fluoride-comes-to-chromeos), ist aber groß und in C++. Nachschlagewerk, zur Not Ersatz für 6.12c. Nur außerhalb des Kernels |
| BlueZ | GPL und LGPL, je Datei prüfen | Vorlage für Eigenheiten einzelner Geräte und das Laden der Firmware |
| [Bumble](https://android.googlesource.com/platform/external/python/bumble/) | Apache 2.0 | nachgebaute Gegenstelle für die Tests, nicht für NyuOS selbst |
| BTstack | [eigene Lizenz, nur nicht kommerziell](https://groups.google.com/g/btstack-dev/c/nLZzs7tPUhI) | scheidet aus |

**Firmware:** Bausteine von Intel, Realtek und MediaTek brauchen eine Datei des Herstellers. Sie liegt in `linux-firmware`, laut [Fedora](https://src.fedoraproject.org/rpms/linux-firmware/blob/c94659aada213f71e097dea56e998f10de9e3089/f/linux-firmware.spec) weitergeben erlaubt, ändern nicht. Den genauen Text vor dem Beilegen lesen. Sie kommt mit auf das Installationsmedium, sonst fehlt sie genau dem PC, der noch kein Netz hat.

**Sicherheit**

- Koppeln geht nur, wenn jemand am PC es will: Die Seite muss offen sein, der Dialog wählt „Abbrechen“ vor.
- **Tastaturen und Mäuse nur gekoppelt und verschlüsselt.** Andere Systeme nahmen Tastendrücke auch von fremden Geräten an ([CVE-2023-45866](https://ubuntu.com/security/CVE-2023-45866)). Wer das nicht kann, wird abgelehnt.
- Eine Tastatur ohne Code zu koppeln geht nicht still, sonst könnte sich ein fremdes Gerät als Tastatur ausgeben. Meldet sich ein Kopfhörer später plötzlich auch als Tastatur, fragt NyuOS neu.
- Kurze Schlüssel und Rückfall auf alte Verfahren ablehnen, sobald beide Seiten Besseres können. Welche Mindestlänge ältere Geräte noch zulässt, vor dem Bau prüfen, ebenso die Lehren aus [BLUFFS](https://www.eurecom.fr/publication/7516/download/sec-publi-7516.3623066.pdf).
- Schlüssel gehören zum PC, nicht zum Konto, denn die Tastatur muss vor der Anmeldung gehen. Sie liegen in einem geschützten Teil des Systems, den kein Programm lesen kann, nicht im Speicher für Zugangsdaten aus P2. Handys gehören dem Konto, das sie gekoppelt hat: Andere Konten sehen weder Mitteilungen noch Anrufe.
- Nähe entsperrt nie. Das gilt auch für Uhren und Kopfhörer.
- Programme sehen Geräte in der Nähe erst nach einer Erlaubnis, denn daraus lässt sich der Standort ableiten.

**Zwei Systeme auf einem PC:** Windows und NyuOS melden sich mit derselben Adresse, aber jedes mit [eigenem Schlüssel](https://wiki.archlinux.org/title/Bluetooth). Nach dem Wechsel erkennt das Gerät den PC nicht mehr. NyuOS erklärt das und bietet „Neu koppeln“ an. Schlüssel aus Windows zu übernehmen geht technisch, ist aber ein eigener Wunsch für später.

**Später:** Eine Karte „Kopfhörer in der Nähe, koppeln?“ wie bei [Swift Pair](https://learn.microsoft.com/en-us/windows-hardware/design/component-guidelines/bluetooth-swift-pair). Sie müsste dauernd suchen und zeigte auch fremde Geräte, deshalb zuerst ohne.

**Testen:** Nachgebaute Gegenstellen für die automatischen Tests, dazu Angriffstests: Tastatur ohne Kopplung, falscher Code, Gerät wechselt seine Art, kaputte Pakete an jede Schicht. Von Hand mit einem durchgereichten USB-Stick, danach auf dem Mac mini.

**Offen**

- Name und Zeichen „Bluetooth“ sind geschützt, und fertige Produkte müssen sich bei der [Bluetooth SIG](https://www.bluetooth.com/fee-schedule/) anmelden, das kostet. Ob das für ein freies Betriebssystem gilt, ist vor der ersten öffentlichen Fassung mit Bluetooth zu klären.
- Neuere PCs binden Bluetooth teils nicht mehr über USB an. Welche das sind, vor dem ersten echten Laptop prüfen.
- Lizenzen der Tonverfahren (SBC, AAC und andere) vor 6.12c.

**Stufen:** 6.12a koppeln und Eingabegeräte samt Seite, 6.12c Ton, N3 das Handy.

**Fertig ist 6.12a, wenn** eine Tastatur mit Code gekoppelt ist, nach einem Neustart schon beim Anmelden tippt, eine nicht gekoppelte abgewiesen wird und „Gerät vergessen“ den Schlüssel wirklich löscht. **Fertig ist 6.12c, wenn** Musik eine Stunde ohne Aussetzer läuft und ein Anruf über das Mikrofon des Headsets geht.

### Drucken und Scannen (Wunsch vom 26.12.2026)

Drucker und Scanner finden, hinzufügen, verwalten, drucken und scannen. Entwurf `uebergabe/entwuerfe/drucker.png`, freigegeben am 26.12.2026. Gebaut ist seit dem 30.12.2026 6.10a (`os/pdf`, `gdi32/src/print.rs`, `comdlg32/src/print.rs`, `sysmisc/src/printer.rs`). Text in Scans erkennt O1, Scannen mit dem Handy kommt mit N3.

**Grundsatz: keine Treiber von Herstellern.** NyuOS spricht nur die offenen Verfahren, die aktuelle Geräte von sich aus können. Auch Windows geht dorthin: Seit dem 15.1.2026 kommen [keine neuen Druckertreiber mehr über Windows Update](https://learn.microsoft.com/en-us/windows-hardware/drivers/print/end-of-servicing-plan-for-third-party-printer-drivers-on-windows), und der [geschützte Druckmodus](https://learn.microsoft.com/windows/modern-print/windows-protected-print-mode/more-information-on-windows-protected-print-mode-for-enterprises-and-developers) lässt gar keine fremden mehr zu. Alte Geräte, die einen eigenen Treiber brauchen, bekommen mit 6.10d die offenen Treiber, nach dem Grundsatz aus Abschnitt 5. Bis dahin gehen sie nicht, und NyuOS sagt das gleich beim Suchen. Siehe „Alte Geräte mit Treiber“.

**Bedienung**

- **Ein Ort:** Einstellungen, „Bluetooth & Geräte“, „Drucker und Scanner“. Ein Gerät, das beides kann, wird einmal hinzugefügt und steht in beiden Listen. „Als PDF sichern“ ist immer da.
- **Hinzufügen:** Die Suche läuft, solange die Seite offen ist, und im Netz nur in privaten Netzwerken. Ein Klick fügt hinzu. Wer nichts findet, gibt eine Adresse ein oder bekommt gezeigt, wie der Drucker ins WLAN kommt.
- **Je Drucker:** umbenennen, Testseite, Vorgaben für beidseitig, Farbe und Papier, Tinte und Papierfach, entfernen. Es steht nur da, was der Drucker selbst meldet.
- **Drucken:** ein Fenster mit Vorschau für alle Programme, auch für Windows-Programme, die den üblichen Dialog aufrufen.
- **Aufträge:** Die Pille zeigt den Fortschritt, ein Klick öffnet die Liste mit Anhalten und Abbrechen. Fehlt Papier, steht das dort, und nach dem Einlegen geht es von selbst weiter.
- **Scannen:** eine eigene kleine App. Vom Glas oder aus dem Einzug, beidseitig, leere Seiten weglassen, danach umsortieren, drehen, zuschneiden und anhängen. Sichern als PDF, JPEG oder PNG, auf Wunsch mit auffindbarem Text (O1). „Drucken“ macht daraus einen Kopierer.
- **Störungen** stehen mit Grund und Knopf dort, wo sie auftreten.

**Technik**

| Teil | Wo | Aufgabe |
|---|---|---|
| Dienst „Drucken“ | eigener Prozess mit wenig Rechten | Warteschlange, Aufträge, Zustand. Ein Absturz verliert höchstens den laufenden Auftrag |
| Suche | gemeinsam mit „Teilen“ (D1) | mDNS: `_ipp._tcp` und `_ipps._tcp` für Drucker, `_uscan._tcp` und `_uscans._tcp` für Scanner |
| Drucken | IPP | nach [IPP Everywhere](https://pwg.org/ipp/everywhere.html), dazu die Eigenheiten von AirPrint und Mopria. Der Drucker sagt, welche Formate er nimmt: PDF direkt, sonst rechnet `os/pdfblatt` die Seiten in PWG Raster, Apple Raster oder JPEG um |
| Scannen | eSCL über HTTP | Fähigkeiten lesen, Auftrag anlegen, Seiten abholen. WSD als zweites Verfahren für ältere Geräte |
| USB-Kabel | IPP über USB | dieselben Verfahren, nur durchs Kabel. Braucht Bulk-Übertragung aus 8.2a oder 6.12a, wer zuerst kommt, baut sie |
| Antworten der Geräte lesen | Prozess ohne Rechte, wie bei fremden Dateien | IPP, XML und Bilder vom Scanner |
| Windows-Programme drucken | `gdi32`, `winspool.drv`, `comdlg32` | `StartDoc`, `StartPage` und so weiter schreiben die Seiten als PDF, das danach denselben Weg geht. RichEdit kann schon in Seiten umbrechen (`print.rs`). XPS danach, wenn ein Programm es braucht |
| Windows-Programme scannen | [WIA](https://learn.microsoft.com/windows-hardware/drivers/image/wia-core-components), danach TWAIN | unsere eigene Umsetzung über eSCL. WIA braucht COM und Dienste aus 6.6 |

**Offene Projekte.** Empfehlung: IPP und eSCL selbst in Rust schreiben, denn beides ist HTTP mit überschaubaren Nachrichten, und an den anderen messen.

| Projekt | Lizenz | Für uns |
|---|---|---|
| [sane-airscan](https://github.com/alexpevzner/sane-airscan) | GPL 2.0 oder neuer, mit Ausnahme fürs Einbinden | eSCL und WSD in der Praxis, mit einer Liste von Eigenheiten vieler Geräte. Wichtigste Vorlage fürs Scannen |
| [ipp-usb](https://github.com/OpenPrinting/ipp-usb) | BSD | Vorlage für Drucken und Scannen über USB |
| [libcups](https://openprinting.github.io/libcups-3.0.0) und PAPPL | Apache 2.0, mit Ausnahme für GPLv2 | Nachschlagewerk für IPP. PAPPL auch als nachgebauter Drucker für die Tests |
| [TWAIN DSM](https://github.com/twain/twain-dsm) | LGPL | Vermittler zwischen Programm und Scanner, erst mit TWAIN |

PDF-Seiten zeichnet `os/pdfblatt`, derselbe Leser wie in der Vorschau von „Dateien“.

**Sicherheit**

- **Nichts kommt von selbst dazu.** Bei CUPS nahm 2024 ein Dienst [Drucker von jedem im Netz an](https://nvd.nist.gov/vuln/detail/CVE-2024-47176), und ungeprüfte Angaben dieser Drucker führten beim Drucken zu [fremdem Code](https://access.redhat.com/security/vulnerabilities/RHSB-2024-002). NyuOS lauscht deshalb nicht dauerhaft, fügt nur auf Klick hinzu und führt nie etwas aus, das vom Drucker kommt.
- **Verschlüsselt, wo es geht.** NyuOS merkt sich den Schlüssel des Druckers beim Hinzufügen. Ist er später ein anderer, wird nichts gesendet, bis jemand zustimmt. Kann der Drucker keine Verschlüsselung, steht das auf seiner Seite.
- Angaben des Druckers wie Name und Webadresse sind nur Text. „Seite des Druckers öffnen“ geht nur zur Adresse des Geräts selbst.
- Aufträge gehören dem Konto, das druckt. Andere Konten sehen nur, dass etwas wartet. Nach dem Drucken wird die Datei gelöscht.
- Kennwörter für Drucker in Firmen liegen im Speicher für Zugangsdaten aus P2.
- Der Dienst läuft nie mit Systemrechten und lädt keinen fremden Code. Treiber aus 6.10d und 6.10e laufen in eigenen Prozessen, nie im Dienst.

**Alte Geräte mit Treiber** (Frage vom 26.12.2026, nur in Dokumentation und Code nachgesehen, nichts ausprobiert)

Kurz: Windows-Treiber abgeschottet laufen zu lassen geht grundsätzlich, bringt bei Druckern aber wenig, weil den meisten Paketen Teile von Microsoft fehlen, die wir nicht mitliefern. Offene Treiber decken viele alte Geräte mit weniger Arbeit ab und kommen deshalb zuerst.

| Windows-Treiber | Geht das abgeschottet? | Was fehlt |
|---|---|---|
| Drucker v3 | Ja. Der Teil, der Seiten rechnet, läuft seit Vista [nur noch als normales Programm](https://learn.microsoft.com/windows-hardware/drivers/print/introduction-to-printer-graphics-dlls), und Windows kann ihn selbst [in einen eigenen Prozess stecken](https://learn.microsoft.com/windows-hardware/drivers/print/printer-driver-isolation) | die ganze Treiberschnittstelle von GDI ([`Drv…` und `Eng…`](https://learn.microsoft.com/windows-hardware/drivers/print/rendering-a-print-job)), die Treiberseite von `winspool`, das Lesen von INF-Dateien. Dazu meist Unidrv oder Pscript5 von Microsoft: Die Pakete [verweisen nur darauf](https://learn.microsoft.com/windows-hardware/drivers/print/using-updated-core-print-drivers) |
| Drucker v4 | Im Prinzip ja, die [Filter](https://learn.microsoft.com/windows-hardware/drivers/print/xps-filters) laufen in einem eigenen Prozess | XPS samt Filterkette und die [Klassentreiber von Microsoft](https://learn.microsoft.com/windows-hardware/drivers/print/v4-driver-manifest). Dessen fertige Filter dürfen [ausdrücklich nicht weitergegeben werden](https://learn.microsoft.com/windows-hardware/drivers/print/standard-xps-filters). Nicht geplant |
| Scanner über WIA | Ja, am ehesten. Der Treiber ist ein [COM-Objekt in einem Dienst](https://learn.microsoft.com/windows-hardware/drivers/image/wia-architecture-overview) und spricht über wenige Aufrufe mit dem USB-Gerät | der WIA-Dienst für Treiber, Microsofts Hilfsbibliothek und ein Nachbau der Schnittstelle von `usbscan.sys` |
| Scanner über TWAIN | Ja, aber nicht im scannenden Programm wie unter Windows, sondern in einem Hilfsprozess mit eigenem Fenster | der Vermittler zwischen Programm und Hilfsprozess, oft derselbe USB-Zugang wie bei WIA |

- **Stand bei uns:** `winspool.drv` kennt genau einen Drucker, „Als PDF sichern“. `setupapi` listet Geräte auf, installiert aber nichts.
- **Teile von Microsoft:** Eine Erlaubnis, Unidrv, Pscript5 oder die Klassentreiber mitzuliefern, haben wir nicht gefunden. Also liefern wir sie nicht mit und laden sie auch nicht nach. Ein eigener Unidrv nach der öffentlichen Beschreibung wäre möglich, ist aber ein großes Stück Arbeit.
- **32 und 64 Bit:** Je Treiber ein Prozess in seiner Breite, der Auftrag geht als Daten hinüber. So kann ein 64-Bit-Programm mit einem alten 32-Bit-Treiber scannen. TWAIN-Treiber sind vermutlich meist 32 Bit, das zeigt erst der Versuch.
- **Was nie geht:** Treiber, die eine eigene `.sys` im Kernel brauchen, und Installer, Dienste oder Anschlussmonitore mit Systemrechten.

| Offene Treiber | Lizenz | Für welche Geräte |
|---|---|---|
| [Gutenprint](https://github.com/OpenPrinting/gutenprint-printer-app) | GPL 2.0 oder neuer | viele Tintendrucker, Fotodrucker und Laser mit PCL |
| [brlaser](https://github.com/Owl-Maintain/brlaser) | GPL 2.0 oder neuer | Laser von Brother und baugleiche |
| [SpliX](https://github.com/OpenPrinting/splix) | GPL 2.0 | Laser von Samsung und Xerox mit SPL. OpenPrinting nennt [mögliche Patente](https://www.openprinting.org/driver/splix/license/), vorher prüfen |
| [foo2zjs](https://github.com/OpenPrinting/foo2zjs) | GPL 2.0 oder neuer, je Datei prüfen | billige Laser ohne eigene Druckersprache. Einige brauchen vermutlich Firmware vom Hersteller, die liefern wir nicht mit |
| [HPLIP](https://github.com/OpenPrinting/hplip-printer-app) | gemischt, vorher prüfen | HP. Manche Modelle brauchen ein geschlossenes Zusatzteil, die bleiben außen vor |
| [ps-printer-app](https://github.com/OpenPrinting/ps-printer-app) | Apache 2.0, Beschreibungsdateien einzeln prüfen | Laser mit PostScript |
| [SANE](http://www.sane-project.org/sane-supported-devices.html) | meist GPL 2.0 oder neuer mit Ausnahme, [einige Teile ohne](https://sources.debian.org/src/sane-backends/1.0.27-3.2/LICENSE/) | Scanner, sehr viele Modelle |

- **6.10d, offene Treiber:** Ziel sind alle, die wir weitergeben dürfen, nicht eine Auswahl. Die Tabelle ist der Anfang, weitere kommen dazu. Der Nutzer merkt davon nichts, er klickt nur auf „Hinzufügen“. Wir übersetzen sie für NyuOS und liefern sie samt Quelltext mit. Vorlage ist [pappl-retrofit](https://github.com/OpenPrinting/pappl-retrofit) (Apache 2.0): Der Treiber gibt sich nach innen als Drucker mit IPP oder als Scanner mit eSCL aus. Unser Dienst, das Druckfenster und „Scannen“ bleiben damit unverändert. Sie sind eigene Programme, die GPL berührt den Kernel also nicht.
- **6.10e, Versuch mit Windows-Treibern:** Nur für Geräte, für die es keinen offenen Treiber gibt. Zuerst ein Scanner über WIA, dann TWAIN, zuletzt ein v3-Drucker, dessen Paket ohne Teile von Microsoft auskommt. Das Paket bringt der Nutzer selbst mit. NyuOS liest aus der INF nur Dateiliste und Gerätekennung und führt keinen Installer aus.
- **Abschottung, für beide gleich:** ein Prozess je Treiber ohne Netz, ohne Dateien des Nutzers und ohne Rechte. Hinein geht die Seite, heraus gehen Daten für genau ein Gerät. Das Gerät öffnet der Dienst und reicht nur diesen Zugang weiter. Hängt oder stürzt der Treiber ab, endet nur der Auftrag.

**Testen:** Ein nachgebauter Drucker und ein nachgebauter Scanner im Testnetz, dazu Angriffstests: kaputte Antworten, endlose Antworten, falscher Name, getauschter Schlüssel, Abbruch mitten im Auftrag. PDFs aus Windows-Programmen mit der Ausgabe unter Windows vergleichen. Danach echte Geräte.

**Offen**

- Testgerät: Mini hat einen Epson der Reihe WF-7840 (Tinte, bis A3+, scannt beidseitig aus dem Einzug), passend für 6.10b und 6.10c. Windows zeigt bei ihm das [Zeichen für den geschützten Druckmodus](https://techcommunity.microsoft.com/t5/partner-news/making-it-easier-to-identify-windows-protected-print-mode/ba-p/4515971), er druckt also ohne Treiber vom Hersteller. Ob er über eSCL oder nur über WSD scannt, ist noch zu messen. Für 6.10d und 6.10e fehlt ein altes Gerät, das einen Treiber braucht.
- Die genaue Beschreibung von eSCL gibt es [bei Mopria](https://mopria.org/spec-download) kostenlos, aber nur nach Zustimmung zu einer Lizenz. Ob wir zustimmen, entscheidet Mini. Ohne sie reichen sane-airscan und die [Doku von ChromeOS](https://developers.google.com/chromeos/peripherals/cc-scanner-v1) als Vorlage.
- AirPrint und Mopria sind geschützte Namen, also nicht damit werben.
- Apple Raster ist nicht offiziell beschrieben. Vor 6.10b prüfen, ob PWG Raster, JPEG und PDF genügen.

**Später:** Drucker im Heimnetz für andere freigeben, Faxen, Druckserver in Firmen (D4), Etiketten- und Bondrucker mit eigenen Sprachen.

**Stufen:** 6.10a PDF, Druckfenster und Windows-Programme. 6.10b echte Drucker. 6.10c Scannen. Später und einzeln: 6.10d offene Treiber für alte Geräte, 6.10e der Versuch mit Windows-Treibern.

**Fertig ist 6.10a, wenn** Notepad++ über das Druckfenster ein PDF sichert, dessen Text sich markieren lässt. **Fertig ist 6.10b, wenn** ein Drucker im Netz gefunden, mit einem Klick hinzugefügt ist und beidseitig druckt, und ein Auftrag das Fehlen von Papier übersteht. **Fertig ist 6.10c, wenn** ein Stapel aus dem Einzug als ein PDF gesichert ist und ein Windows-Programm über WIA scannt. **Fertig ist 6.10d, wenn** ein Drucker und ein Scanner, die kein IPP und kein eSCL können, mit einem Klick hinzugefügt sind und ein absichtlich abstürzender Treiber nur seinen Auftrag verliert. **Fertig ist 6.10e, wenn** feststeht, welche der getesteten Geräte mit ihrem Windows-Treiber laufen, und Mini über den Ausbau entschieden hat.

### Dokumentenarchiv: alle verbreiteten offenen Systeme (Wunsch vom 26.12.2026)

Rechnungen, Verträge und Scans mit einem Klick in die eigene Dokumentenverwaltung legen und dort wiederfinden. Entwurf: `uebergabe/entwuerfe/dokumente.png`, freigegeben am 26.12.2026. Gebaut ist nichts, alles hier ist in Doku und Quelltext nachgelesen.

**Grundsatz:** NyuOS wird keine eigene Dokumentenverwaltung. Es bringt Dokumente hin und findet sie wieder. Texterkennung, Sortieren, Fristen und Aufbewahren macht der Server. Eine einzige Schnittstelle bedient alle Stellen, kein Programm baut etwas Eigenes.

**Mit jedem offenen System:** NyuOS bindet niemanden an ein bestimmtes. Es gibt drei Wege, und jeder führt zu denselben Fenstern:

1. **Fertig dabei:** die verbreiteten Systeme, Adresse und Zugang genügen.
2. **Offene Standards:** Netzwerkordner, WebDAV und CMIS. Damit gehen viele Systeme, für die wir nichts Eigenes bauen.
3. **Offene Schnittstelle für alle anderen:** Ein System baut sie ein, oder jemand schreibt eine kurze Beschreibungsdatei dafür. An NyuOS ändert sich nichts.

**Wo es auftaucht**

| Stelle | Was dort steht |
|---|---|
| Scan sichern | „Sichern in“: auf diesem PC, „In Papra“ und jedes andere verbundene System, auch mehrere zugleich |
| Druckfenster | „In Papra ablegen“ neben „Als PDF sichern“. So geht es aus jedem Programm, auch aus Windows-Programmen |
| Dateien | Rechtsklick „In Papra ablegen“, auch für mehrere Dateien. Mit U2 steht Papra links bei den Orten, dorthin ziehen legt ab |
| Teilen | „In Papra ablegen“ als Ziel neben den Geräten |
| Mail | an jedem Anhang. Das ist die Schnittstelle des Systems, nicht die Verbindung aus UwUMail |
| Suche | mit U2 eine eigene Gruppe mit der Fundstelle |
| Mello | mit U2 eigene Rechte (Abschnitt 14) |

Ohne verbundenes System erscheint an keiner dieser Stellen etwas.

**Bedienung**

- **Das Ziel steht immer mit Namen da** (Minis Rückmeldung vom 26.12.2026): „In Papra ablegen“, nie ein allgemeines Wort. Das gilt für Menüs, Fenstertitel, Knöpfe und Meldungen. „Ablage“ kommt nirgends vor. Oberbegriff ist „Dokumentenarchiv“ (von Mini am 26.12.2026 bestätigt). In NyuOS steht er nur dort, wo noch nichts verbunden ist, und als ein einziger Text. Bei einem Netzwerkordner steht der Ordnername, bei „Anderes System“ der Name, den man beim Verbinden vergibt.
- **Verbinden** unter „Online-Konten“, „Dokumente“: System wählen, Adresse und Schlüssel eintragen. Was nicht in der Liste steht, geht über „Anderes System“. Bei UwUDocs genügt der Verbindungscode, den es selbst anzeigt. Danach die Schalter „Ablegen“ und „Suchen und öffnen“.
- **Ablegen:** Ein kleines Fenster fragt nach Name und Schlagwörtern, bei Paperless-ngx auch nach Absender und Art. Alles außer dem Namen darf leer bleiben. „Ohne Nachfrage ablegen“ lässt es weg.
- **Mehrere Systeme** gehen, etwa privat und Firma. Bis zu drei stehen einzeln im Menü, ab vier gibt es ein Untermenü „Ablegen in“ mit allen Namen. Ist dasselbe System zweimal verbunden, steht der Name des Kontos dabei: „In Papra ablegen (Firma)“. Welches beim Scannen vorgewählt ist, stellt man beim Konto ein.
- **Fortschritt** in der Pille. „Abgelegt“ heißt es erst, wenn der Server das bestätigt hat. Paperless-ngx nimmt eine Datei sofort an und meldet erst später, ob es geklappt hat.
- **Server nicht erreichbar:** Das Dokument wartet auf dem PC und geht von selbst hinaus, auch nach einem Neustart.
- **Schon abgelegt:** Papra lehnt dieselbe Datei ab, Paperless-ngx nimmt sie ab Werk ein zweites Mal. NyuOS merkt sich deshalb die Prüfsummen dessen, was es selbst abgelegt hat, und fragt vorher.
- **Das Original bleibt,** wo es ist. Ein Scan, der nur ins Archiv soll, verschwindet erst nach der Bestätigung vom PC. Beim Server löscht und ändert NyuOS nie etwas.
- **Text in Scans** erkennt der Server selbst. Die eigene Erkennung (O1) läuft nur, wenn man sie für die Datei auf dem PC einschaltet.

**Was womit geht**

| | Papra | Paperless-ngx | UwUDocs | Netzwerkordner |
|---|---|---|---|---|
| Ablegen | ja | ja | ja | ja |
| Schlagwörter mitgeben | ja, gleich danach | ja, auch Absender und Art | nein, sortiert selbst | nein |
| Bestätigung | sofort | später, NyuOS fragt nach | sofort, sortiert wird später | Datei liegt im Ordner |
| Suchen und öffnen | ja | ja, mit Fundstelle | erst mit einem Lesezugang in UwUDocs | wie jeder Ordner |
| Zugang | Schlüssel mit einzelnen Rechten | Schlüssel mit allen Rechten seines Benutzers | Code, der nur ablegen darf | Anmeldung am Netzlaufwerk |

Der Netzwerkordner deckt alles ab, was einen Eingangsordner überwacht, auch ohne eigene Anbindung.

**Weitere Systeme**

| System | Ablegen | Suchen und öffnen | Zugang | Schritt |
|---|---|---|---|---|
| Nextcloud, ownCloud, OpenCloud und andere mit WebDAV | ja, in einen gewählten Ordner | ja, die Suche von Nextcloud findet darüber aber nur Namen, nicht den Text | App-Passwort | U1, Suche U2 |
| [Docspell](https://docspell.org/) | ja, samt Prüfung auf Doppelte | ja | eine Adresse, die nur ablegen darf. Zum Suchen Benutzer und Passwort | U3 |
| [Teedy](https://github.com/sismics/docs) | ja, mit Schlagwörtern | ja, auch im Text | Benutzer und Passwort, einen Schlüssel für Programme haben wir nicht gefunden | U3 |
| [Mayan EDMS](https://www.mayan-edms.com/) | ja, die Art ist Pflicht | ja | Schlüssel eines Benutzers | U3 |
| [Papermerge](https://github.com/papermerge/papermerge-core) | ja | ja, auch im Text | Schlüssel mit einzelnen Rechten | U3 |
| [Readur](https://github.com/readur/readur) | ja, Schlagwörter danach | ja, mit Fundstelle | Schlüssel mit allen Rechten seines Benutzers | U3 |
| [Alfresco](https://docs.alfresco.com/content-services/latest/develop/reference/cmis-ref/), [Nuxeo](https://doc.nuxeo.com/) und andere mit [CMIS 1.1](https://docs.oasis-open.org/cmis/CMIS/v1.1/CMIS-v1.1.html) | ja | ja, im Text, wenn der Server das anbietet | Benutzer und Passwort | U3 |

Alles aus Doku und Quelltext, an keinem Server ausprobiert. Bei Mayan EDMS stammt der Aufruf zum Ablegen aus einem alten Stand und dem Forum, er wird vor dem Bauen am Container geprüft. Bei Benutzer und Passwort empfiehlt NyuOS einen eigenen Benutzer mit wenig Rechten. OpenKM steht nicht in der Liste, ab Fassung 7.0 ist sein [Quelltext nicht mehr öffentlich](https://github.com/openkm/document-management-system). Spricht ein Server CMIS, geht er trotzdem.

**Offene Schnittstelle für alle anderen (Schritt U3)**, Aufbau wie bei „Fotos“ (P8):

- **Das System baut sie ein:** gewöhnliches HTTPS mit JSON, beschrieben als OpenAPI, gefunden über `/.well-known/nyu-documents` (Name ist ein Vorschlag). Dann genügt in NyuOS die Adresse.
- **Oder eine Beschreibungsdatei** für Systeme, die schon eine eigene Netzschnittstelle haben. Darin steht nur, wie man sich anmeldet, welcher Aufruf ablegt, sucht und öffnet und wo in der Antwort Name, Kennung und Fundstelle stehen. Kein Programmcode, keine Schleifen, keine Berechnungen. Jeder kann sie schreiben, weitergeben und unter „Anderes System“ laden.
- **Unsere eigenen Verbinder** sind, wo es reicht, selbst solche Dateien. So zeigt sich früh, ob sie genügt. Eigener Code bleibt für Sonderfälle wie die Versiegelung von UwUDocs.
- **Pflicht ist nur Ablegen mit Bestätigung.** Schlagwörter, Art, Absender, Doppelte erkennen, Suchen und Öffnen sagt das System an. Was fehlt, blendet NyuOS aus.
- **Was beides nicht schafft,** bekommt ein kleines Übersetzerprogramm auf dem Server davor oder nimmt den Netzwerkordner. Fremder Code läuft in NyuOS nie.
- **Für Entwickler:** Anleitung auf nyuos.de, Beispielserver, Beispieldateien und ein Prüfprogramm, das in Worten sagt, was nicht stimmt, unter MIT (Vorschlag). Regeln für Fassungen wie bei P8.

**Technik**

- **Dienst „Dokumentenarchiv“:** eigener Prozess mit wenig Rechten. Er allein kennt Zugangsdaten und Warteschlange. Programme übergeben ihm eine Datei und erfahren nur, ob es geklappt hat.
- **Ein Verbinder je System** mit denselben wenigen Aufgaben: prüfen, was der Zugang darf, Schlagwörter holen, ablegen, nach dem Ergebnis fragen, suchen, öffnen. Was ein System nicht kann, meldet der Verbinder, und die Oberfläche lässt es weg.
- **WebDAV und CMIS** sind je ein Verbinder für viele Systeme. Bei WebDAV gilt eine Datei als abgelegt, wenn der Server sie mit der richtigen Größe auflistet. Vorhandene Dateien überschreibt NyuOS nie, ein gleicher Name bekommt eine Zahl.
- **Papra:** `POST /api/organizations/…/documents`, Schlagwörter danach einzeln. `GET /api/api-keys/current` nennt die Rechte des Schlüssels.
- **Paperless-ngx:** `POST /api/documents/post_document/`, danach `/api/tasks/`. Die Fassung der Schnittstelle fest anfordern (heute 10) und bei „406“ die nächstältere nehmen.
- **UwUDocs:** dieselbe versiegelte Übergabe wie bei UwUMail (`docs/uwumail.md` dort). Schon der PC verschlüsselt das Dokument für den Eingang seines Besitzers.
- **Unter Windows** gehört der Teil ohne Systemstellen zum gemeinsamen Unterbau (W1), damit „Mail“ ihn auch dort nutzt.

**Offene Projekte**

| Projekt | Lizenz | Für uns |
|---|---|---|
| [Papra](https://github.com/papra-hq/papra) | AGPL 3.0 | nur über die Netzschnittstelle, kein Code übernommen |
| [Paperless-ngx](https://github.com/paperless-ngx/paperless-ngx) | GPL 3.0 | ebenso |
| [UwUDocs](https://github.com/MinifyX/UwUDocs) | AGPL 3.0, von Mini | ebenso |
| [swift-paperless](https://github.com/paulgessinger/swift-paperless) | MIT | wichtigste Vorlage für den Umgang mit mehreren Fassungen und Rechten |
| [paperless-mobile](https://github.com/astubenbord/paperless-mobile) | GPL 3.0 | Vorbild für den Weg vom Scan ins Archiv |

**Sicherheit**

- **So wenig Rechte wie möglich.** NyuOS sagt beim Verbinden, welche Rechte es braucht. Darf ein Schlüssel von Papra mehr, etwa löschen, steht das da. Bei Paperless-ngx gibt es keine Rechte je Schlüssel, NyuOS empfiehlt deshalb einen eigenen Benutzer.
- **Zugangsdaten** liegen im Speicher aus P2, nie in Einstellungen oder Protokollen. Kein Programm und auch Mello nicht bekommt sie.
- **Verschlüsselung:** Ohne HTTPS gingen Schlüssel und Dokumente offen durchs Netz. NyuOS warnt und verbindet so nur in privaten Netzwerken. Bei selbst ausgestellten Zertifikaten merkt es sich den Fingerabdruck und sendet nichts, wenn er sich ändert.
- **Nur eigene Adresse:** Der Schlüssel geht nie an einen anderen Server, auch nicht bei einer Weiterleitung.
- **Beschreibungsdateien sind fremde Daten.** Vor dem Verbinden steht da, was sie kann, an welche Adresse sie sendet und ob NyuOS sie geprüft hat. Sie erreicht nur die Adresse, die man selbst eingetragen hat, und einen Aufruf zum Löschen (`DELETE`) nimmt NyuOS nicht an. Löscht ein Server hinter einem anderen Aufruf, erkennt NyuOS das nicht. Darum die Warnung bei ungeprüften Dateien und der Rat zu einem Schlüssel ohne Löschrecht. Der Schlüssel steht nie in der Datei.
- **Antworten sind fremde Daten.** Namen, Schlagwörter und Fundstellen sind nur Text. Gelesen werden sie im Prozess ohne Rechte, geöffnete Dokumente behandelt NyuOS wie Downloads.
- **Die Warteschlange** liegt verschlüsselt je Konto und ist nach der Bestätigung leer.
- **Die Suche** fragt den Server erst, wenn „Suchen und öffnen“ eingeschaltet ist, denn dann geht Getipptes dorthin. Treffer kommen nicht in den Index auf dem PC.
- **Geöffnete Dokumente** sind schreibgeschützte Kopien und werden nach dem Schließen gelöscht. „Kopie sichern“ behält sie.
- **Ab Werk aus** wie jede Zusatzfunktion (Abschnitt 15). Firmen können ein System vorgeben oder sperren (Abschnitt 17).

**Testen:** je System ein nachgebauter Server mit echten Antworten, dazu jedes fertig unterstützte System und Nextcloud im Container, nie Minis Server. Angriffstests: endlose und kaputte Antworten, Weiterleitung auf fremde Adresse, getauschtes Zertifikat, bösartige Beschreibungsdatei, Steuerzeichen in Namen, Abbruch mitten im Senden.

**Offen**

- UwUDocs hat noch keinen Zugang, der nur lesen darf. Den müsste es zuerst bekommen, dann kann U2 auch dort suchen.
- UwUDocs kann Verbindungen bisher nur alle auf einmal trennen, auch die von UwUMail. NyuOS muss das beim Trennen sagen.

**Später:** eine Datei aus dem Archiv direkt im Dialog „Öffnen“ wählen, Scannen mit dem Handy ins Archiv (N3), einen Ordner von selbst ablegen.

**Stufen:** U1 verbinden und ablegen. U2 suchen, öffnen und Mello. U3 weitere Systeme und die offene Schnittstelle.

**Fertig ist U1, wenn** ein Scan, ein Druck aus Notepad++ und eine Datei in allen drei Systemen und in Nextcloud ankommen, ein Neustart mitten im Warten nichts verliert und nichts doppelt ablegt und kein Programm den Schlüssel sieht. **Fertig ist U2, wenn** die Suche eine Rechnung in Papra und Paperless-ngx an ihrem Text findet und öffnet und mit ausgeschaltetem Schalter keine einzige Anfrage hinausgeht. **Fertig ist U3, wenn** alle Systeme aus der Tabelle im Container laufen und sich ein weiteres allein mit einer Beschreibungsdatei verbinden lässt, ohne NyuOS neu zu bauen.

### Sicherung (Wunsch vom 26.12.2026)

Wie „Sichern und Wiederherstellen“ in Windows 7: in den Einstellungen ein Ziel wählen, danach läuft es von selbst. Dazu kommen ältere Stände, Verschlüsselung und offene Backup-Programme. Entwurf `sicherung.png`, freigegeben am 26.12.2026. Gebaut ist davon nichts. Alles geht ohne KI.

**Was es kann**

- **Alles zum Anklicken** (Wunsch vom 26.12.2026, zum ersten Entwurf): ein Baum mit Haken, je Ziel eigen, mit der Größe an jeder Zeile und der Summe darunter. Eigene Dateien, Spiele, Einstellungen der Programme, NyuOS und Programme, andere Ordner und Laufwerke. Jeder Ordner bis nach unten und jedes Spiel lässt sich einzeln an- und abwählen.
- **Spiele** sind ab Werk aus, weil man sie neu laden kann, ihre Spielstände sind an. Ein Spiel mit eigenen Mods hakt man einfach an. NyuOS merkt sich die Liste der ausgelassenen Spiele und zeigt sie nach dem Zurückholen.
- **Neues:** Neue Ordner und Programme kommen von selbst dazu, neue Spiele nicht. Umstellbar. Ein abgewählter Ordner bleibt abgewählt.
- **Nur Änderungen** (Wunsch vom 26.12.2026): Die Sicherung ist dedupliziert. Nur die erste überträgt alles, danach kommt nur dazu, was sich geändert hat, auch innerhalb großer Dateien. Gleiches liegt nur einmal da, auch wenn es verschoben, umbenannt oder kopiert wurde. Trotzdem ist jeder Stand vollständig und einzeln löschbar. Eine Seite zeigt, wie viel jeder Stand neu gebraucht hat.
- **Ganzer PC:** Sind „NyuOS und Programme“ angehakt, lässt sich der PC im Rettungssystem wieder herstellen, mit genau dem, was ausgewählt war.
- **Nie dabei** sind Papierkorb und Zwischenspeicher. Fotos, die nur in der Cloud liegen, sind nicht dabei, und das steht auch da.
- **Ziele:** USB-Festplatte, NAS oder jeder andere Netzwerkordner (SMB), eigener Server mit restic rest-server oder SFTP, Cloud-Speicher mit S3. Alles Weitere, etwa WebDAV, über rclone. Mehrere Ziele gleichzeitig gehen, jedes mit eigenem Zeitplan. Auf einer Festplatte bleibt, was schon drauf ist.
- **Wann:** eigene Dateien jede Stunde, NyuOS und Programme sonntags um 12 Uhr. War der PC aus, holt er es nach. Eine Festplatte sichert er, sobald sie angesteckt wird. Bei fast leerem Akku und in Netzen mit begrenztem Datenvolumen wartet er, im Spielmodus gilt die Regel dort.
- **Wie lange:** 30 Tage lang ein Stand je Tag, danach einer je Woche und je Monat. Dazu eine Obergrenze für den Platz. Der neueste Stand wird nie gelöscht.
- **Dateien zurückholen** in einem eigenen Fenster: links der Zeitpunkt, rechts der Ordner von damals. Geht auch per Rechtsklick in „Dateien“. Schnappschüsse von Btrfs und Stände der Ziele stehen in einer Liste. Zurück geht es an den alten oder einen anderen Ort, eine neuere Datei überschreibt NyuOS nie ohne Frage.
- **Ganzen PC zurückholen** im Rettungssystem, auch vom USB-Stick und auf einem neuen PC. Vorher steht da, welcher Datenträger überschrieben wird. Neuere Dateien kann man vorher auf ein anderes Laufwerk retten.
- **Mitteilungen** als Pille oben in der Mitte: wenn 7 Tage lang nichts gesichert wurde, wenn eine Festplatte angesteckt wird und wenn etwas verdächtig aussieht. Gelungene Sicherungen melden sich nicht.
- `sdclt`, der Aufruf aus Windows 7, öffnet die Seite.

**Andere Backup-Programme**

- **restic und Backrest** gehen am weitesten: NyuOS schreibt dasselbe offene Format. Es öffnet vorhandene Sicherungen, führt sie weiter und holt Dateien direkt zurück.
- **Kopia, Duplicati, UrBackup, Proxmox Backup und andere** bleiben eigene Programme. NyuOS zeigt, wann sie zuletzt gelaufen sind, startet sie und warnt, wenn die Sicherung zu alt ist. Zurückgeholt wird im Programm selbst.
- **Offene Schnittstelle** für alle übrigen: eine Beschreibungsdatei mit einem Aufruf zum Starten und einem für den Stand, der in einem festen Format antwortet.
- **Synology Active Backup for Business** (Wunsch vom 26.12.2026) geht auch, ist aber nicht quelloffen, siehe unten.
- Windows-Programme, die offene Dateien sichern, brauchen Schattenkopien (`vssapi.dll`). Die bildet NyuOS mit Schnappschüssen von Btrfs nach.

**Synology Active Backup for Business** (Wunsch vom 26.12.2026)

Das Paket auf dem NAS und der Agent für Windows sind geschlossene Programme von Synology. Eine öffentliche Beschreibung, wie beide miteinander sprechen, haben wir nicht gefunden. NyuOS baut den Agenten deshalb nicht nach und liefert nichts von Synology mit. Drei Wege, in dieser Reihenfolge:

1. **Das NAS holt die Dateien ab (Z3).** Active Backup sichert auch „Dateiserver“, über SMB oder rsync ab Version 3.0, ohne Agent und mit mehreren Ständen ([Synology](https://www.synology.com/en-us/dsm/7.3/software_spec/abb)). NyuOS stellt dafür die angehakten Ordner bereit, aus einem Schnappschuss und nur zum Lesen. Der Haken-Baum gilt also auch hier. Zeitplan, Stände und Verschlüsselung am Ziel liegen beim NAS. Das ergibt Dateien, keinen ganzen PC.
2. **Stand anzeigen (Z3).** Wann das NAS zuletzt etwas geholt hat, sieht NyuOS an seinem eigenen Zugang. Ob der Auftrag dort gelungen ist, weiß nur das NAS. Eine offizielle Schnittstelle dafür haben wir nicht gefunden, nur interne Aufrufe, die das Projekt [synology-api](https://github.com/N4S4/synology-api) (MIT) beschreibt. NyuOS nutzt davon nur das Lesen, nur nach Anmeldung und abschaltbar. Antwortet das NAS nach einem Update anders, steht da „Stand unbekannt“ und nie „Aktuell“.
3. **Der Agent von Synology (Versuch nach Z3).** Er sichert laut Synology ganze Geräte, das Systemlaufwerk oder gewählte Laufwerke, einzelne Ordner nennt Synology nicht. Er setzt NTFS und Schattenkopien mit Änderungsverfolgung voraus. NyuOS hat Btrfs, und Treiber von Windows laufen hier nicht. Ob er sich überhaupt einrichten lässt, zeigt nur ein Versuch, versprochen wird nichts. Selbst dann wäre offen, ob das Rettungsmedium von Synology einen PC mit NyuOS wieder herstellt. Wer es probiert, lädt den Agenten selbst bei Synology.

- **Der Agent für Linux** hilft nicht: Er braucht ein eigenes Kernelmodul und kennt nur ext2, ext3, ext4 und XFS.
- **Zugang für das NAS:** ab Werk aus. Eigener Benutzer mit langem Zufallskennwort nur für diesen Zweck, kein Konto zum Anmelden am PC. Nur Lesen, nur die angehakten Ordner, nur von der Adresse dieses NAS, nur im eigenen Netz und nur verschlüsselt. SMB 1 gibt es nicht.
- **Ganzer PC auf dem Synology-NAS** geht trotzdem: mit der Sicherung von NyuOS in einen Ordner dort. Beides zugleich ist erlaubt.
- **Fremdes Zeichen:** Der Name steht da, das Logo von Synology nicht.

**Technik**

- **Format von restic statt eines eigenen.** Es ist offen beschrieben, verschlüsselt immer und speichert Gleiches nur einmal. Eine Sicherung lässt sich so auch ohne NyuOS unter Windows, Linux und macOS zurückholen.
- **Versuch zuerst:** `rustic_core` (Rust, passt in einen eigenen Dienst) gegen mitgeliefertes restic (Go, ausgereift). `rustic_core` nennt sich selbst noch früh in der Entwicklung. Entscheidend ist, ob restic jede Sicherung prüfen und zurückholen kann.
- **Fester Stand:** Gesichert wird aus einem Schnappschuss von Btrfs. Das Änderungsprotokoll sagt, was neu ist, damit nicht jede Stunde alles gelesen wird.
- **Dedupliziert wird im Format selbst:** restic teilt Dateien nach ihrem Inhalt in Stücke, im Schnitt etwa 1 MB, und speichert jedes Stück nur einmal, verschlüsselt und komprimiert. Ein eingefügtes Byte am Anfang verschiebt also nicht alles. Das gilt über alle Stände, Benutzer und PCs am selben Ziel. PCs mit gemeinsamem Ziel teilen sich aber den Schlüssel und könnten einander lesen. Darum bekommt jeder PC ab Werk eine eigene Sicherung.
- **Aufräumen:** Beim Löschen eines Stands wird nur frei, was kein anderer mehr braucht. Das läuft gesammelt und selten, weil es am Ziel viel lesen und schreiben kann.
- **Ganzer PC als Dateien, nicht als Abbild:** gesichert werden alle ausgewählten Dateien mit Rechten, Links und Streams, dazu Aufteilung des Datenträgers und Startdateien. Nur so gelten die Haken auch hier, und nur so passt der PC auf einen kleineren Datenträger. Das Rettungssystem teilt neu auf und schreibt zurück. Wer ein Abbild will, erstellt es mit „Datenträger und Abbilder“.
- **Spiele erkennen:** über die Bibliotheken der Launcher und den Spieleordner („Standardordner für Spiele“). Spielstände liegen an vielen Orten. Die Liste von Ludusavi kennt sie, stammt aber von PCGamingWiki (CC BY-NC-SA) und lässt sich deshalb nicht ohne Klärung mitliefern. Ohne Liste gelten die üblichen Ordner, und unbekannte Dateien im Spielordner, die nicht vom Launcher stammen, zeigt NyuOS als „eigene Dateien im Spiel“ an.
- **Netzwerkordner:** restic rät unter Linux von SMB ab. NyuOS schreibt mit seinem eigenen SMB jede Datei erst unter vorläufigem Namen, benennt sie dann um und liest sie zur Prüfung zurück.
- **NAS finden** und Zugangsdaten speichern: aus D1 und P2.

**Offene Projekte** (Stand 26.12.2026)

| Projekt | Lizenz | Für uns |
|---|---|---|
| [restic](https://github.com/restic/restic) | BSD 2-Clause | Format, Prüfung gegen das Original, vielleicht der Kern |
| [rustic](https://github.com/rustic-rs/rustic) | Apache 2.0 oder MIT | dasselbe Format in Rust, vielleicht der Kern |
| [rest-server](https://github.com/restic/rest-server) | BSD 2-Clause | Ziel auf NAS oder Server, kann Löschen verbieten |
| [Backrest](https://github.com/garethgeorge/backrest) | GPL 3.0 | Oberfläche für restic, anbinden |
| [rclone](https://github.com/rclone/rclone) | MIT | Weg zu weiteren Zielen |
| [Ludusavi](https://github.com/mtkennerly/ludusavi) | MIT, Daten von PCGamingWiki CC BY-NC-SA | Vorbild zum Finden von Spielständen, Liste nur nach Klärung |
| [Kopia](https://github.com/kopia/kopia) | Apache 2.0 | anbinden |
| [Duplicati](https://github.com/duplicati/duplicati) | MIT, der Ordner `proprietary/` ausgenommen | anbinden |
| [UrBackup](https://github.com/uroni/urbackup_backend) | AGPL 3.0 | anbinden, braucht einen eigenen Server |
| [Proxmox Backup](https://pbs.proxmox.com) | AGPL 3.0 | anbinden, einen offiziellen Client gibt es nur für Linux |
| [BorgBackup](https://github.com/borgbackup/borg) | BSD 3-Clause | keine offizielle Fassung für Windows, erst mit Linux-Programmen |

**Sicherheit**

- **Immer verschlüsselt.** Der Schlüssel liegt im Speicher aus P2. Beim Einrichten zeigt NyuOS ihn zum Drucken, für einen USB-Stick oder den Passwortspeicher, und die erste Sicherung beginnt erst danach. Ohne ihn ist die Sicherung verloren, wenn der PC kaputt ist. Das steht deutlich da.
- **Gegen Erpresser:** Wer den PC übernimmt, kann auf einem Netzwerkordner auch die Sicherung löschen. NyuOS empfiehlt deshalb einen eigenen Benutzer auf dem NAS mit Schnappschüssen dort oder den rest-server, der Löschen verbietet. Räumt dann der Server selbst auf, sagt NyuOS das.
- **Viele Änderungen auf einmal:** Dann löscht NyuOS keine alten Stände mehr, bis man nachgesehen hat. Dazu kommen die geschützten Ordner aus dem Virenschutz.
- **Andere Programme** kommen nicht an Schlüssel und Zugangsdaten.
- **Wer was darf:** Jeder Benutzer holt nur eigene Dateien zurück. Den ganzen PC sichert und holt nur ein Administrator zurück, im Rettungssystem mit Anmeldung oder Wiederherstellungsschlüssel.
- **Zurückgeholtes sind fremde Daten.** Pfade dürfen nicht aus dem Zielordner führen, Links werden geprüft, Rechte nur gesetzt, wenn man sie selbst vergeben dürfte.
- **Beschreibungsdateien** starten nur ein schon installiertes Programm aus dessen eigenem Ordner, ohne Eingabezeile dazwischen. Ein Administrator bestätigt sie einmal. Antworten sind nur Text.
- **Probe:** regelmäßig prüfen, ob alles vollständig ist, und einmal im Monat einige Dateien zurückholen und vergleichen. Schlägt das fehl, meldet NyuOS es sofort.
- **Ab Werk aus** wie jede Zusatzfunktion (Abschnitt 15). Firmen können Ziel und Zeitplan vorgeben oder sperren (Abschnitt 17).

**Testen:** Ziele als Container (Samba, rest-server, SFTP, S3), dazu ein Datenträger-Abbild als USB-Festplatte, nie Minis NAS. Jede Sicherung prüft das echte restic. Angriffs- und Ausfalltests: alte Stände löschen und alle übrigen zurückholen, Strom weg und Netz weg mitten im Schreiben, Ziel voll, beschädigte Dateien am Ziel, Pfade mit `..`, Links nach außen, falscher Schlüssel, zwei PCs am selben Ziel, Uhr verstellt.

**Offen**

- Welche Schnittstelle Kopia, Duplicati, UrBackup und Proxmox Backup wirklich bieten und ob sie unter NyuOS laufen, zeigt ein Versuch vor Z3.
- Active Backup: SMB oder rsync für das Abholen. Für SMB muss NyuOS selbst Ordner anbieten können, bisher ist nur der Zugriff auf andere geplant. rsync (GPL 3.0) liefe als eigenes Programm über SSH. Zu klären ist auch, ob Synology dabei mit NyuOS als Gegenstelle zurechtkommt, ob das NAS Gleiches bei Dateiservern dedupliziert und ob für den Stand ein NAS-Konto ohne Administratorrechte reicht. Getestet wird nur auf einem eigens freigegebenen Testordner und Auftrag, nie an Minis laufenden Sicherungen.
- Wie weit ein ganzer PC auf anderer Hardware startet, zeigt sich erst mit Z2 auf echten Geräten.

**Später:** alte Sicherungen aus Windows 7 lesen (das Systemabbild ist eine VHD und geht schon mit „Datenträger und Abbilder“), den Home Server als Ziel mit einem Klick (Abschnitt 18), Start vom Handy (N3), Mello nach einer alten Datei fragen, abschaltbar.

**Stufen:** Z1 Dateien sichern und zurückholen, mit USB-Festplatte, NAS und rest-server. Z2 ganzer PC mit Rettungssystem. Z3 weitere Ziele, andere Programme, Abholen durch Synology Active Backup und die offene Schnittstelle.

**Fertig ist Z1, wenn** eine zweite Sicherung ohne Änderungen fast nichts überträgt, eine kleine Änderung in einer großen Datei nur wenige Stücke, eine verschobene Datei keine neuen, ein abgewählter Ordner und ein abgewähltes Spiel nirgends in der Sicherung stehen, eine gelöschte und eine überschriebene Datei von allen drei Zielen unverändert zurückkommen, restic unter Linux dieselbe Sicherung ohne Fehler prüft und öffnet, ein Abbruch an beliebiger Stelle keinen alten Stand beschädigt und kein Benutzer an Dateien eines anderen kommt. **Fertig ist Z2, wenn** ein leerer Datenträger aus dem Rettungssystem wieder startet und alle Programme und Dateien da sind, vom NAS wie von der Festplatte. **Fertig ist Z3, wenn** SFTP, S3 und ein Ziel über rclone dieselben Tests bestehen, zwei fremde Programme ihren Stand zeigen und sich ein weiteres allein mit einer Beschreibungsdatei eintragen lässt. Dazu holt Active Backup for Business auf einem echten Synology-NAS genau die angehakten Ordner, eine geänderte Datei kommt in beiden Ständen richtig zurück, und der Zugang kann nichts schreiben und nichts anderes sehen.

### Updates für System, Treiber und Programme (Wunsch vom 26.12.2026)

Entwurf `updates.png`, freigegeben am 26.12.2026. Gebaut ist davon nichts.

**Eine Seite „Updates“** in den Einstellungen mit drei Gruppen: System, Treiber und Programme. `ms-settings:windowsupdate` öffnet sie. Der Geräte-Manager im Admin Center zeigt dieselben Angaben zu Treibern und verweist hierher, es gibt nur einen Bestand.

**Programme**

- NyuPack sucht, prüft und installiert, die Seite ist nur die Oberfläche dazu. `nyupack upgrade` tut dasselbe wie der Knopf.
- Auch was vorher schon installiert war, wird erkannt, am Eintrag zum Entfernen und an der Spur aus R1.
- Installiert wird nur über HTTPS, mit passender Prüfsumme und mit der Unterschrift desselben Herstellers wie bisher. Wechselt der Hersteller oder fehlt eine Unterschrift, die vorher da war, fragt NyuOS.
- **Offene Programme schließt NyuOS nie.** Das Update kommt beim Schließen oder auf Klick.
- Ob ein Update eine Sicherheitslücke schließt, steht in den Beschreibungen von winget nicht verlässlich. Die Seite behauptet es bei Programmen deshalb nicht.
- Spiele bleiben bei Steam und den anderen Läden. Unsere eigenen Apps kommen unter NyuOS über NyuPack, unter Windows über W1.

**Programme mit eigenem Updater** wie Firefox und Chrome dürfen sich weiter selbst aktualisieren. NyuOS liest die wirklich installierte Fassung: War Firefox schneller, verschwindet der Eintrag. Läuft der Updater gerade, wartet NyuOS.

| Wahl je Programm | Wirkung |
|---|---|
| Beide (Vorgabe) | wer zuerst da ist |
| Nur über NyuOS | NyuOS setzt die offizielle Richtlinie des Herstellers, bei Firefox [`DisableAppUpdate`](https://firefox-admin-docs.mozilla.org/reference/policies/disableappupdate/). Firefox zeigt dann an, dass es verwaltet wird |
| Nur das Programm selbst | NyuOS hält sich heraus |
| Dazu: Diese Fassung behalten | Neuere werden nur angezeigt, Vorbild ist [`winget pin`](https://learn.microsoft.com/windows/package-manager/winget/pinning). Der eigene Updater des Programms ist damit nicht aus, dafür braucht es dazu „Nur über NyuOS“ |

**Treiber**

- **Mit dem System, zusammen getestet und mit Neustart:** was zum Starten nötig ist oder im Kernel sitzt, also Grafik, SSD und Netzwerk.
- **Einzeln und ohne Neustart:** was getrennt läuft, etwa alte Drucker und Scanner (6.10d) und Fingerabdruckleser, dazu Firmware-Dateien. Bei WLAN ist die Verbindung dabei kurz weg.
- **Neues Gerät angesteckt:** NyuOS holt das passende Paket von selbst.
- Alles kommt nur aus der eigenen signierten Quelle. Es sind nur offene Treiber, und Firmware nur, wo wir sie weitergeben dürfen. Treiber von Windows gibt es hier nicht, die bleiben beim Versuch 6.10e.
- **Datenschutz:** NyuOS lädt immer die ganze Liste und vergleicht auf dem PC. Niemand erfährt, welche Geräte darin stecken. Ganz unsichtbar ist es nicht: Wer ein Paket lädt, verrät dem Server ungefähr, wofür. Das steht auch auf der Seite.

**Signaturen:** Vorbild ist [The Update Framework](https://theupdateframework.io/security/), aber mit eigenem, kleinem Format und ohne fremden Code im Kernel. Liste und Pakete sind signiert.

- Eine ältere Liste als die letzte nimmt NyuOS nicht an.
- Jede Liste läuft ab. So fällt auf, wenn jemand Updates zurückhält.
- Alles gehört zu genau einem Stand, Teile aus verschiedenen Ständen lassen sich nicht mischen.
- Der oberste Schlüssel liegt offline, die übrigen lassen sich einzeln austauschen.

**Wellen:** Jeder PC würfelt selbst, wie lange er wartet, und meldet das niemandem. Sicherheitsupdates kommen sofort. Eine schlechte Fassung lässt sich über eine neue Liste zurückziehen, betroffene PCs gehen dann auf die vorige zurück. Microsoft hat das für Treiber ab September 2026 [ähnlich angekündigt](https://www.bleepingcomputer.com/news/microsoft/microsoft-to-automatically-roll-back-faulty-windows-drivers/amp/).

**Rückweg**

| Was | Wie es zurückgeht |
|---|---|
| Einzelner Treiber | Die vorige Fassung bleibt liegen. Stürzt die neue ab oder antwortet das Gerät nicht mehr, nimmt NyuOS die alte, sagt Bescheid und bietet die kaputte nicht noch einmal an |
| Grafik | Nach dem Wechsel fragt NyuOS „Siehst du alles?“. Ohne Antwort geht es nach 15 Sekunden zurück |
| System | Nach zwei Fehlstarts startet die vorige Fassung. Hilft das nicht, kommt das Rettungssystem (Abschnitt 17) |
| Programme | Installer der Hersteller haben meist keinen Rückweg, also versprechen wir keinen. „Ältere installieren“ gibt es nur, wenn die Quelle die Fassung noch führt |

**Wann**

- Voreingestellt geht alles von selbst. Je Gruppe zur Wahl: „Von selbst“, „Nur laden“, „Nur Bescheid“.
- System und eingebaute Treiber werden im Hintergrund geladen und vorbereitet. **Neu gestartet wird nie ungefragt,** sondern beim nächsten Herunterfahren oder zur gewählten Zeit. Privat gilt das ohne Ausnahme. Nur in Firmen darf ein Administrator eine Frist setzen (siehe „Updates in Firmen“).
- Pause bis zu einem Datum oder auf unbestimmte Zeit (Mini, 2.1.2027, vorher höchstens 5 Wochen). Sicherheitsupdates sind davon getrennt, siehe „How an update comes“.
- Nichts Großes bei begrenztem Datenvolumen oder wenig Akku. Beim Spielen ruht alles (Spielmodus).

**Firmware der Geräte selbst** (UEFI, SSD, Dock) ist etwas anderes als ein Treiber, denn ein Fehler kann das Gerät unbrauchbar machen. Sie bekommt später eine eigene Gruppe, kommt nie von selbst und nur auf Klick mit Netzteil. Mögliche Quelle ist der [LVFS](https://lvfs.readthedocs.io/en/latest/intro.html). Hersteller erlauben dort [die Weitergabe an Endnutzer](https://chromium.googlesource.com/chromiumos/overlays/chromiumos-overlay/+/main/licenses/LVFS-Vendor-Agreement-v1). Ob ein System ohne Linux sie abrufen darf, steht dort nicht. Vor dem Bau fragen wir beim Projekt nach.

**Offen**

- Wo die Dateien liegen. Vorschlag: feste, signierte Dateien ohne eigene Logik auf dem Server.
- Ob wir den fertigen Index von winget abrufen dürfen, siehe „NyuPack, die Paketverwaltung“ in Abschnitt 15.

**Stufen:** X1 Programme, X2 System mit eingebauten Treibern, X3 einzelne Treiberpakete, X4 Firmware der Geräte. Für Firmen dazu X5 Vorgaben und X6 Verwaltung.

**Fertig ist X1, wenn** ein älteres Firefox und ein älteres VLC über die Seite und über `nyupack upgrade` aktuell werden, ein offenes Firefox offen bleibt und der Eintrag verschwindet, sobald Firefox sich selbst aktualisiert hat. **Fertig ist X2, wenn** ein Update ohne Zutun vorbereitet wird, erst beim Herunterfahren greift und nach zwei Fehlstarts von selbst zurückgeht. **Fertig ist X3, wenn** ein neu angestecktes Gerät ohne Klick läuft und ein abstürzender Treiber von selbst auf die vorige Fassung zurückgeht.

**Testen:** in der VM gegen einen nachgebauten Server: gefälschte Signatur, falsche Prüfsumme, gewechselter Hersteller, ältere Liste, abgelaufene Liste, Teile aus zwei Ständen, zurückgezogene Fassung, Stromausfall mitten im Update, abstürzender Treiber, stummes Gerät, Fehlstart nach dem Update.

#### How an update comes (approved by Mini on 2 January 2027)

Mini: „wir müssen uns erst mal überlegen, wie wir Updates fahren“. The page was approved on 26 December 2026, the way from the message to "what is new" was missing. A new clickable mockup shows all of it (step X0, before X1). **Mini approved it on 2 January 2027**, the reminders for security updates are still being added to it.

Settled with it: an older third version stays as long as there is room, so there is a way back while the next one is being put together · the earlier graphics driver always comes along, so that it can go back alone · whoever stays on a version gets security updates for 12 months · in the rescue system a single driver can be taken back without signing in only if NyuOS failed to start before, otherwise a thief could bring back an old gap.

- **Two complete versions of the system** lie on the drive. The update is put together in the second one while you work, and checked there. Restarting only changes over, so it takes as long as any other restart, and there is no screen that says "please do not switch off". If the power fails in the middle, the running version is untouched
- **Small downloads:** only the parts that changed. Several PCs at home can fetch them from each other if wanted, checked by the same signature
- **Quiet:** a dot at the settings, a notification only if there is something to do, and in the menu for switching off "Aktualisieren und ausschalten" next to "Nur ausschalten" (the latter not while a security update waits). Only a dangerous gap that is already being used speaks up more clearly, with the reason and a choice
- **Security updates remind you (Mini, 2 January 2027):** everything can be put off for as long as you like, but for security NyuOS asks again about every three hours whether it suits now
  - Twice "later" is one click. From the third time on, "later" shows what can happen without the update, and you have to confirm that you know it. Then it is quiet until the next day
  - Mini first thought of a last time without "later" and then decided for the warning: it stays your choice, and NyuOS never restarts by itself. Only a company can set a deadline
  - Not during games, full screen, presenting or sharing the screen, but right after
  - **Put off at most until the PC is switched off or restarted (Mini, 2 January 2027):** then they are installed in any case and it cannot be cancelled. While one is waiting, the menu has no "Nur ausschalten", and it says why. Signing out, locking and sleep stay free. Switching on or off takes hardly longer, because the new version is ready already
  - Only with a nearly empty battery the PC switches off without it, says so, and does it next time
  - Updates that need no restart come silently and do not ask
- **Two channels:** "Stabil" and "Vorschau". Security as soon as it is ready, new things in between, never both mixed in one
- **Afterwards** a small card with at most three new things, can be switched off. Windows come back if restoring the session is on
- **If it goes wrong,** the version before starts by itself after two failed starts and NyuOS says what happened

#### Which update broke it? (Mini, 2 January 2027)

Mini: updates sometimes break things, „dann weiß man aber nicht, welches Update jetzt genau das zerschossen hat“. Going back exists in this plan already. New is finding the culprit. Nothing is built.

- **One log for all changes:** updates of system, drivers and programs, installations, changed settings and services, each with time, old and new version, and which files it replaced. It stands in the timeline of the snapshots and stays on the PC
- **Linked with what went wrong:** crashes, programs that do not start, devices that went silent, failed starts and a slower start. "Since the update of … on Tuesday this program crashed four times, before that never." NyuOS says **suspicion** and why, and only says it is certain once it was tried
- **"Something has been broken since…":** pick the program, device or start and a day. NyuOS lists what changed there, the likely ones first
- **Find it by trying:** NyuOS goes back half of the changes, you say whether it works now, and so on. With 16 changes that takes about four rounds. Where it can check by itself (does it start, does the program open, does the device answer) it does so without asking. Your files are not touched, and at the end everything except the culprit is back
- **Take back just this one:** a driver or program goes back to its earlier version where that is possible, and the faulty version is not offered again until a newer one exists. The system itself is one tested whole and goes back as a whole
- **One after the other where it helps:** drivers and programs get a point of their own, so they can be told apart. Sending a report about it is always your choice

**From the rescue system too:** the same list with suspicion, take back a single driver or update, or the whole state before it. It starts even when NyuOS does not, by itself after two failed starts, by key, or from a USB stick (section 17). Mini asked for that again on 2 January 2027.

| No. | Step | Depends on |
|---|---|---|
| UF1 | Clickable mockup: log, suspicion, trying, rescue system | nothing |
| UF2 | Log of all changes, linked with crashes and failed starts | can start before the updates, with installations |
| UF3 | Take back single drivers and programs, do not offer the faulty one again | X2, X3 |
| UF4 | Find it by trying | UF2, snapshots after 8.2b |
| UF5 | All of it in the rescue system | 8.3 |

UF4 is done when in a VM one faulty change among sixteen is found and only that one is gone afterwards, also when the system no longer starts because of it.

#### Updates in Firmen (Wunsch vom 26.12.2026)

Entwurf `updates-firma.png`, freigegeben am 26.12.2026. Gebaut ist davon nichts.

**Drei Arten beim System:** Sicherheit, Fehlerbehebung und Funktion. Die Art steht in der signierten Liste und auf der Seite „Updates“.

**Folge daraus:** Wer Funktionsupdates zurückhält, muss trotzdem Sicherheitsupdates bekommen. NyuOS muss also ältere Fassungen eine Zeit lang weiter mit Sicherheitsupdates versorgen. Das sind 12 Monate (2.1.2027, mit dem Entwurf freigegeben). Die Arten müssen deshalb schon in 8.3 und X2 getrennt sein, nachträglich geht das kaum.

**Programme** haben eine eigene Zeile. winget sagt nicht verlässlich, ob es um Sicherheit geht. Was dringend ist, gibt die Firma von Hand unter „Eilig“ frei.

**Vorgaben**

- Sie laufen über dieselben Gruppenrichtlinien wie alles andere (Abschnitt 17, „Einfügen in bestehende Netze“): am einzelnen PC, über die Domäne oder über die Geräteverwaltung.
- Einstellbar sind Aufschub oder Freigabe je Art, dazu Treiber und Programme, Wartungszeit, Sperrzeit und die Frist für den Neustart. In der Sperrzeit kommen nur Sicherheitsupdates und was unter „Eilig“ freigegeben ist.
- Vorhandene Vorgaben von Windows unter `Software\Policies\Microsoft\Windows\WindowsUpdate` versteht NyuOS sinngemäß: `DeferFeatureUpdatesPeriodInDays`, `DeferQualityUpdatesPeriodInDays` und `ExcludeWUDriversInQualityUpdate`. Windows schiebt Funktionsupdates [bis zu 365 Tage](https://learn.microsoft.com/windows/manage/waas-mobile-updates) auf. Bei Qualitätsupdates nennt dieselbe Seite im Text 30 Tage, in der Tabelle der Registry-Werte 0 bis 35. Vor dem Bau an einem echten Windows prüfen.
- Auch Fristen aus vorhandenen Windows-Vorgaben gelten. Die Namen dieser Werte vor dem Bau prüfen.
- **Gemischt mit Windows:** Die Windows-PCs bleiben bei WSUS, Intune oder was die Firma sonst nutzt, die NyuOS-PCs nehmen den Update-Speicher. Aufschub und Fristen aus den Windows-Vorgaben gelten für beide. Die Adresse eines WSUS-Servers benutzt NyuOS nicht, dort liegen nur Updates für Windows.

**Nacheinander:** Gruppen wie „Test“, „Pilot“ und „Alle“ bekommen Updates mit Abstand. Die Tage zählen, sobald ein Update in der ersten Gruppe ankommt. Sicherheitsupdates haben eigene, kurze Abstände und sind im Beispiel nach 2 Tagen überall. Melden in einer Gruppe zu viele PCs Fehler, hält NyuOS von selbst an.

**Verwaltung im Admin Center,** auf dem eigenen NyuOS Server und ohne Cloud-Zwang. Die Lücke ist da: Microsoft nimmt WSUS [aus Windows Server 2028 heraus](https://petri.com/microsoft-remove-wsus-windows-server-2028/).

**Update-Speicher auf NyuOS Server**

- Er lädt alles einmal und verteilt es im Haus. Ohne Internet kommen die Updates per Übertragung hinein, etwa auf einem USB-Stick.
- Die Signatur bleibt die von NyuOS. Der Firmenserver kann etwas zurückhalten, aber nichts fälschen.
- Er reicht die aktuelle Liste unverändert weiter und daneben seine eigenen Vorgaben, signiert mit dem Schlüssel der Firma. Die Regel „Jede Liste läuft ab“ gilt also ohne Ausnahme.
- Der PC zeigt Zurückgehaltenes als „Von der Firma zurückgehalten“. Sonst sähe es aus wie ein Angriff, der Updates verschweigt.

**Aus der Ferne**

- Die PCs holen Aufträge selbst beim Server ab. Es gibt keinen offenen Zugang von außen.
- Jeder Auftrag ist signiert, läuft ab und steht mit Namen im Protokoll.
- „An alle“ und „Zurücknehmen“ verlangen die Bestätigung aus E1. Vorher steht da, wie viele PCs es trifft. KI-Agenten dürfen beides nicht von selbst.
- Zurücknehmen geht bei System und Treibern. Bei Programmen gilt die Einschränkung aus „Rückweg“.

**Neustart mit Frist:** Nur ein Administrator darf sie setzen. Der Mitarbeiter bekommt vorher mehrmals Bescheid in der Pille und wählt die Zeit bis zur Frist selbst. Vor der Frist startet NyuOS nie mitten in einer Präsentation oder einem Anruf neu.

**Datenschutz:** Der PC meldet nur an die eigene Firma, und nur Fassung, fehlende Updates, Fehler und letzten Kontakt. Was jemand am PC macht, meldet er nicht. Der Mitarbeiter sieht genau, was gemeldet wird.

**Stufen:** X5 Vorgaben je Gerät, X6 Verwaltung mit Gruppen, Freigabe, Stand und Update-Speicher.

**Fertig ist X5, wenn** ein PC mit zurückgehaltenem Funktionsupdate trotzdem das nächste Sicherheitsupdate bekommt, die Einstellungen jede Vorgabe mit Schloss zeigen und der Neustart erst zur Frist kommt. **Fertig ist X6, wenn** ein Update nacheinander durch drei Gruppen läuft, bei Fehlern von selbst anhält, „An alle“ erst nach Bestätigung hinausgeht und ein PC ohne Internet seine Updates vom Server bekommt.

**Testen:** in VMs mit einem Server und mehreren PCs: gefälschter Auftrag, abgelaufener Auftrag, Server weg, Sicherheitsupdate trotz zurückgehaltener Funktion, Anhalten bei Fehlern, veränderte Datei im Update-Speicher, Frist während eines Anrufs.

### Kennwörter: eigener Tresor, Abgleich nur auf Wunsch (Wunsch vom 26.12.2026)

**Stand:** Plan und Entwurf (`uebergabe/entwuerfe/kennwoerter.png`), freigegeben am 26.12.2026. Gebaut wird erst nach dem Umzug des Repos.

**Ziel:** Ein Kennwort-Manager, der einfach auf dem eigenen PC läuft, ohne Konto und ohne Server. Wer mehrere Geräte hat, verbindet Vaultwarden, Bitwarden oder UwULock. Wer von einem anderen Manager kommt, nimmt alles mit.

**Lohnt sich das?** Ja, aber nur auf dem Kern von [UwULock](https://github.com/MinifyX/UwULock-Client). Ein zweiter Manager von null an wäre viel Arbeit an der heikelsten Stelle und brächte nichts, was es nicht schon gibt. Die Lücke ist: UwULock braucht heute einen Server, und seine Oberfläche braucht WebView2, das NyuOS erst mit 9.3 bekommt.

**Was von UwULock kommt und was neu ist** (nachgesehen in 0.7.0-beta.14, nichts davon in NyuOS ausprobiert)

| Teil | Woher |
|---|---|
| Anmelden und Abgleich mit Bitwarden, Vaultwarden und UwULock, Kopie ohne Netz, mehrere Konten | vorhanden, in Rust |
| Einmalcodes, Erzeugen von Kennwörtern, Prüfung auf schwache und doppelte | vorhanden, in Rust |
| Passkeys und SSH-Schlüssel | vorhanden, in Rust. Als Anbieter für Passkeys in Windows 11 noch ein Versuch, nicht auf echten Geräten erprobt |
| Erweiterung für Firefox und Chrome mit Ausfüllen und Sichern | vorhanden, sie muss nur auch mit unserer App reden |
| Einlesen von KeePass, 1Password und Proton Pass | vorhanden, aber in TypeScript. Für uns neu in Rust, nur JSON und CSV gibt es dort schon |
| Tresor ohne Server | **neu** |
| Eintippen in Programme | **neu**, steht auch bei UwULock noch aus |
| Oberfläche mit NyuKit | **neu** |

- **Der Tresor ohne Server gehört in den gemeinsamen Kern.** Dann bekommt ihn auch UwULock auf Mac, Linux und Handy. Änderungen dort laufen als eigene Aufgabe in dessen Repo.
- **Lizenz:** Der Kern steht unter `GPL-3.0-only`. Unsere App unter `GPL-3.0-or-later` darf ihn benutzen, das fertige Programm gilt dann unter der GPLv3. Will Mini auch hier „oder neuer“, muss er den Kern in UwULock umstellen.
- Eingebunden wird eine feste Marke, wie bei NyuKit.

**Zwei Arten von Tresoren in einer Liste**

- **Auf diesem PC (Normalfall):** eine Datei im offenen Format KDBX 4 von KeePass. Sie lässt sich auch mit [KeePassXC](https://keepassxc.org/docs/) öffnen, niemand hängt an uns fest. Nichts geht ins Netz.
- **Auf einem Server (freiwillig):** ein Konto bei Vaultwarden, Bitwarden oder UwULock, mit verschlüsselter Kopie auf dem PC.
- **Später doch abgleichen:** „Auf einen Server verschieben“ überträgt den ganzen Tresor. Gelöscht wird auf dem PC erst, wenn alles drüben ist und zurückgelesen wurde. Der Rückweg geht genauso.
- **Ohne Server auf mehreren PCs:** Die Datei darf auf einem NAS oder in Nextcloud liegen. Haben zwei PCs sie geändert, führt NyuOS Eintrag für Eintrag zusammen. Wurde derselbe Eintrag zweimal geändert, bleibt die ältere Fassung in seinem Verlauf.

**Welcher Dienst wie geht** (Stand 26.12.2026, keine Rechtsberatung)

| Dienst | Weg | Warum |
|---|---|---|
| Vaultwarden, UwULock | voller Abgleich | offene Server, UwULock kann es schon |
| Bitwarden | voller Abgleich, ohne Garantie | Dieselbe Schnittstelle, aber Bitwarden sagt sie fremden Programmen nicht zu. Sein eigenes [SDK](https://github.com/bitwarden/sdk-internal) ist nicht für andere gedacht. Ändert sich etwas, steht der Abgleich bis zu unserem Update, die Kopie auf dem PC bleibt lesbar |
| KeePass, KeePassXC | dieselbe Datei öffnen und ändern | offenes Format |
| Proton Pass | erst übernehmen, Abgleich später prüfen | Es gibt ein [offizielles Werkzeug](https://protonpass.github.io/pass-cli/), Ändern ist dort nicht aufgeführt. Vorher bei Proton nachfragen |
| 1Password | nur übernehmen, aus einer exportierten Datei | Die [Bedingungen](https://1password.com/legal/api-sdk-terms-of-service) (4.1 e, 4.2 a) verbieten Produkte, die mit 1Password konkurrieren, und das Speichern der Kennwörter woanders. Ohne schriftliche Erlaubnis bauen wir keine Verbindung |
| Dashlane | nur übernehmen | Das [offizielle Werkzeug](https://cli.dashlane.com/personal/vault) kann nur lesen |
| LastPass, NordPass | nur übernehmen | keine Schnittstelle für diesen Zweck gefunden |
| Browser | nur übernehmen | aus deren CSV-Datei |
| Keeper und andere | nur über CSV | nicht einzeln geprüft |

In der App steht dasselbe in kurz. „Verbinden“ gibt es nur, wo wirklich abgeglichen wird, sonst heißt der Knopf „Übernehmen“. Fremde Logos zeigen wir nicht.

**Ausfüllen**

- **Browser:** Firefox und Chrome über die Erweiterung, auch die Verwandten der beiden. Sie bietet nur an, was zur Adresse der Seite passt, und füllt erst nach einem Klick. Seiten ohne Verschlüsselung und fremde Rahmen in einer Seite bekommen nichts ohne Rückfrage.
- **Programme:** Ein Tastenkürzel tippt Name und Kennwort ein (bei UwULock ist Strg+Alt+A vorgesehen). Das geht nur in das Programm, das beim Eintrag hinterlegt ist, erkannt an Pfad und Unterschrift statt am Fenstertitel. Beim ersten Mal fragt die Karte aus E1. Wechselt währenddessen das Fenster, hört es sofort auf.
- **Einmalcodes** stehen beim Eintrag. Wer Code und Kennwort trennen will, legt sie in zwei Tresore.
- **Passkeys:** erst nach E2 und nur, wenn `webauthn.dll` sie an uns weiterreicht. In der Datei stehen sie so, wie [KeePassXC](https://raw.githubusercontent.com/keepassxreboot/keepassxc/develop/src/core/EntryAttributes.cpp) sie ablegt. Unter Windows 11 gibt es dafür eine [Schnittstelle von Microsoft](https://learn.microsoft.com/windows/apps/develop/security/third-party), der Mensch schaltet uns dort selbst ein. Unter Windows 10 bleibt nur die Erweiterung.

**Übernehmen und Exportieren**

- Nach dem Einlesen steht da, was übernommen wird, was doppelt ist und was nicht passt. Erst dann wird etwas angelegt.
- Danach bietet NyuOS an, die exportierte Datei zu löschen, denn darin steht alles im Klartext. Auf einer SSD und in Sicherungen kann trotzdem ein Rest bleiben, das sagen wir dazu.
- Export geht immer, ab Werk verschlüsselt als KDBX. Klartext nur nach Bestätigung mit dem Hauptkennwort.
- Das [Austauschformat der FIDO Alliance](https://fidoalliance.org/specs/cx/cxf-v1.0-ps-20250814.html) (CXF) kommt dazu, sobald andere es unter Windows anbieten.

**Sicherheit**

- **Keine eigene Verschlüsselung.** KDBX 4 mit Argon2id und AES-256 oder ChaCha20, dazu geprüfte Bibliotheken. Für KDBX in Rust gibt es [keepass-rs](https://github.com/sseemayer/keepass-rs) (MIT), dessen Schreiben gilt dort aber noch als Versuch, und eine Prüfung von außen haben wir nicht gefunden. Q1 beginnt deshalb mit einem Test gegen KeePassXC in beide Richtungen. Fällt er durch, schreiben wir den Teil selbst auf denselben geprüften Bibliotheken.
- **Kein Datenverlust:** Vor jedem Schreiben bleibt die alte Fassung liegen, die letzten zehn werden behalten. Geschrieben wird in eine zweite Datei, die wird zurückgelesen und verglichen, erst dann ersetzt sie die alte. Unbekannte Felder bleiben unverändert erhalten.
- **Öffnen:** mit dem Hauptkennwort, danach auf Wunsch mit PIN, Finger oder Schlüssel über die Karte aus E1 und E2, unter Windows mit Windows Hello. Nach einem Neustart ist wieder das Hauptkennwort dran.
- **Sperren heißt vergessen:** Nach einer einstellbaren Zeit, beim Sperren des PCs und im Ruhezustand werden Schlüssel und Klartext im Arbeitsspeicher überschrieben. Sie landen auch nicht in Fehlerberichten.
- **Zwischenablage:** Kopiertes verschwindet nach 30 Sekunden und kommt weder in den Verlauf (Windows+V) noch auf andere Geräte. Auf Bildschirmfotos und beim Teilen des Bildschirms bleibt das Fenster leer.
- **Hauptkennwort vergessen:** Dann ist der Tresor verloren, auch wir können nicht helfen. Das steht beim Anlegen deutlich da. Angeboten wird ein Notfallblatt zum Drucken, mit dem Ort der Datei und einem leeren Feld, in das man das Kennwort von Hand einträgt. Gedruckt oder gespeichert wird es nie.
- **Wer an den Tresor darf:** nur diese App. Erweiterung und Eintippen bekommen immer nur den einen Eintrag, nie eine Liste mit Kennwörtern.
- **KI-Agenten und Mello sehen nie ein Kennwort,** keinen Code und keinen Passkey. Der MCP-Zugang von UwULock wird nicht mitgebaut. Braucht ein Agent einen Zugang, wählt der Mensch einen Eintrag für den Schlüssel-Vermittler (A2) aus, und der setzt ihn erst beim Senden an das erlaubte Ziel ein. Im Agentenraum (A1) sind Datei, Fenster und Eintippen gesperrt.
- **Geleakte Kennwörter** prüft NyuOS nur auf Wunsch, denn das fragt einen Dienst im Netz. Gesendet werden höchstens die ersten fünf Zeichen einer Prüfsumme.
- **Grenze:** Ist der Tresor offen und läuft Schadsoftware mit denselben Rechten, kann kein Kennwort-Manager sicher schützen. In NyuOS hilft die Trennung der Programme, unter Windows weniger.

**Zusammen mit dem Rest von NyuOS**

- **Online-Konten:** Das Konto für den Abgleich steht dort wie jedes andere. Die Zugänge von „Mail“ und den anderen Apps bleiben im Speicher des Systems und werden nicht in den Tresor gemischt.
- **Sicherung:** Die Tresordatei kommt verschlüsselt mit, wie jede eigene Datei. Beim Zurückholen braucht man das Hauptkennwort von damals.
- **Einstellungen abgleichen** nimmt den Tresor nie mit.
- **Firmen:** Richtlinien (Abschnitt 17) können Export, private Tresore und Eintippen abschalten und nur den eigenen Server erlauben. Gibt es für eine Einstellung schon eine Windows-Richtlinie, gilt sie, etwa für den Verlauf der Zwischenablage. Die Namen vor dem Bau prüfen.

**Name und Repo (Mini, 26.12.2026):** In NyuOS „Kennwörter“, Repo und Setup NyuPasswords, aufgebaut auf NyuKit. UwULock bleibt für Mac, Linux und Handy und als eigener Server. Unter Windows gäbe es dann beide mit demselben Kern: NyuPasswords für den einfachen Tresor auf dem PC, UwULock für alles rund um den Server.

**Reihenfolge**

| Schritt | Was |
|---|---|
| Q1 | Tresor auf dem PC: anlegen, öffnen, suchen, Einmalcodes, Erzeugen, Sperren, KeePass-Dateien, Übernehmen und Export |
| Q2 | Ausfüllen im Browser und Eintippen in Programme |
| Q3 | Abgleich mit Vaultwarden, Bitwarden und UwULock, Verschieben zwischen PC und Server, Datei auf dem NAS |
| Q4 | Passkeys, auch als Anbieter in Windows 11 |

**Aufwand:** Q1 ist der größte Teil, vor allem wegen sicherem Schreiben und Einlesen. Q3 ist überschaubar, der Abgleich ist schon da. Q2 und Q4 hängen an Browsern und Windows und brauchen auch später Pflege. Vor der ersten Fassung für alle schaut jemand von außen auf den Code, denn hier geht es um Vertrauen.

**Fertig ist Q1, wenn** ein Tresor zwischen unserer App und KeePassXC hin und her geht, ohne dass ein Feld verloren geht, ein Stromausfall beim Schreiben nichts zerstört und nach dem Sperren kein Kennwort mehr im Arbeitsspeicher zu finden ist. **Q2, wenn** Firefox und Chrome auf der richtigen Seite ausfüllen und auf einer nachgemachten Adresse nicht. **Q3, wenn** ein Tresor zu Vaultwarden und zurück wandert und zwei PCs gleichzeitig ändern können. **Q4, wenn** ein Passkey aus unserer App in Firefox und Chrome anmeldet.

**Testen:** nur mit erfundenen Tresoren und einem eigenen Vaultwarden zum Wegwerfen, nie mit echten Kennwörtern. Dazu kaputte und riesige Dateien, falsches Kennwort, volles Laufwerk, abgezogenes Netz mitten im Verschieben, Fensterwechsel beim Eintippen, Agent im Agentenraum versucht, den Tresor zu lesen.

### Ladeanzeigen und Restzeit (Wunsch vom 26.12.2026)

Entwurf `ladeanzeigen.png`, freigegeben am 26.12.2026.

**Stand 30.12.2026:** In „Dateien“ und auf dem Schreibtisch gebaut: Kiste `restzeit`, Zählen, Satz und Balken nach dem Anteil der Zeit, Spanne, Regenbogen, „Wartet auf das Laufwerk“ und der aufgeklappte Verlauf mit Tempo und Dateien. Gemerkt wird je Datenträger unter `Software\NyuOS\Tempo`. In nachgestellten Aufträgen lag die übliche Rechnung bei „erst klein, dann groß“ im Mittel 195 % daneben, die neue 13 %, mit bekanntem Gerät 4 %. Der erste Versuch in der VM zeigte einen Fehler, den die nachgestellten nicht hatten: Nach Menge gewogen, bestimmten die schnellen ersten Sekunden alles, und bei langsamen kleinen Dateien stand zu früh „Gleich fertig“ da. Jetzt zählt jede Sekunde gleich viel. Dabei fiel auf, dass kleine Dateien immer langsamer wurden, je voller der Zielordner war: `FindFirstFile` holte jeden Eintrag einzeln, und der Kernel begann dafür jedes Mal vorn im Ordner. Jetzt kommen viele auf einmal, und er macht weiter, wo er war. Bei 602 Dateien stieg das Tempo am Ende von 10 auf rund 180 Dateien je Sekunde. **Fehlt für Z1:** Messung auf echten Datenträgern, „Schon sicher geschrieben“ und „Was bremst“, die Beschriftung am Einbruch, Pille und Strich in der Taskleiste, Zeit für wartende Aufträge, `SHFileOperation`, `IProgressDialog` und die Auskunft fürs Vorlesen.

**Ziel:** Restzeiten, die so nah wie möglich an der Wirklichkeit liegen, mit einer Schätzung und einer Anzeige für NyuOS und alle eigenen Apps. Ohne KI, nur Rechnen mit gemessenen Werten.

**So wird geschätzt**

- **Erst zählen, dann schätzen.** Anzahl und Größe stehen vor dem ersten Byte fest. Solange gezählt wird, steht da die Zahl bisher und keine Zeit.
- **Zwei Preise statt einem Tempo:** Zeit je Datei und Zeit je Byte, getrennt aus dem laufenden Auftrag gerechnet. Die übliche Rechnung „Rest durch bisheriges Tempo“ geht schief, sobald erst kleine und dann große Dateien kommen oder umgekehrt.
- **Neuere Messungen zählen mehr,** damit ein Einbruch auffällt, wenn der schnelle Zwischenspeicher eines Sticks oder einer SSD voll ist.
- **Gemerktes je Gerät:** beide Preise und ab welcher Menge es einbricht, getrennt für Lesen und Schreiben. Das gibt schon vor dem Start eine Zahl, auch für Aufträge in der Warteschlange. Es bleibt auf dem PC, ohne Dateinamen, und verschwindet, wenn man das Gerät vergisst.
- **Der langsamere Teil bestimmt:** Quelle, Netz oder Ziel. Laufen zwei Aufträge auf demselben Gerät, teilen sie sich das Tempo, und die Schätzung weiß davon.
- **Geschrieben heißt geschrieben.** Gezählt wird, was auf dem Datenträger liegt, nicht was im Arbeitsspeicher wartet. In NyuOS soll der Kernel melden, wie viel noch aussteht. Ständiges Erzwingen ist kein Ersatz, es bremste die beiden großen Dateien im Versuch von 5,4 auf 8,9 Sekunden.
- **Übersprungenes und Fehler** fallen aus Anzahl und Größe heraus. Pausen und Rückfragen zählen nicht als Arbeitszeit.

**So wird gezeigt**

- Ein Satz und ein Balken: „Noch etwa 3 Minuten“. Der Balken zeigt den Anteil der Zeit, nicht der Bytes, und läuft nie zurück. Wird die Schätzung länger, wird er nur langsamer.
- **Unsicher heißt Spanne:** „Noch 2 bis 5 Minuten“. Eine einzelne Zahl gibt es erst, wenn die Spanne eng genug ist. Gerundet wird grob, unter 10 Sekunden steht „Gleich fertig“.
- **Kein Hin und Her:** Die Zahl ändert sich nur, wenn die neue Schätzung deutlich und einige Sekunden lang abweicht. Wird es wirklich länger, steht der Grund dabei, zum Beispiel „Der Stick schreibt langsamer als am Anfang“.
- Antwortet ein Laufwerk nicht, steht das da und keine erfundene Zeit. Solange noch geschrieben wird, steht „Noch nicht abziehen“.
- Unter einer halben Sekunde erscheint nichts. Am Schreibtisch gibt es die Pille oben in der Mitte und einen Strich am Symbol in der Taskleiste.
- **Regenbogen über dem Balken** (`ladeanzeigen-regenbogen.gif`): Er läuft einmal über den gefüllten Teil, höchstens alle 3 Sekunden und nur, wenn seitdem wirklich etwas fertig wurde. Er hängt an den Messwerten und nicht an einer Uhr. Bei einem langsamen Laufwerk kommt er seltener, steht der Auftrag, bleibt er weg.
- Nach 10 Sekunden ohne Fortschritt wird der Balken heller, und da steht, worauf gewartet wird. Die Auskunft hängt also nie nur an Farbe oder Bewegung. Ist „Bewegung verringern“ an, läuft kein Regenbogen. Der kleine Strich in der Taskleiste bleibt immer ruhig.
- **Aufgeklappt, mit Verlauf:** „Mehr anzeigen“ öffnet zwei Kurven über derselben Zeit, Tempo und Dateien je Sekunde. Links vom Strich „Jetzt“ steht, was gemessen ist, rechts gestrichelt, womit die Restzeit rechnet, samt Spanne und Ende. Ein Einbruch ist an der Stelle beschriftet.
- Daneben stehen Uhrzeit des Endes, was noch zu tun ist, was schon sicher geschrieben ist, die Schätzung vom Start, Übersprungenes und die aktuelle Datei. **Was bremst,** ergibt sich daraus, ob mehr auf das Lesen oder auf das Schreiben gewartet wird. Eine Ursache, die nur vermutet ist, steht auch so da.
- Alles aus den Kurven gibt es auch als Text für Vorleseprogramme. NyuOS merkt sich, ob auf- oder zugeklappt ist.
- Der Ring dreht sich nur, wo es nichts zu zählen gibt. Nichts dauert länger, damit eine Anzeige zu sehen ist. Vorleseprogramme hören den Stand in Schritten und nicht bei jeder Änderung.

**Wo es gilt**

| Vorgang | Womit gerechnet wird | Besonderes |
|---|---|---|
| Kopieren, Verschieben, Löschen | Dateien und Bytes | Verschieben auf demselben Laufwerk und Löschen kosten fast nur Zeit je Datei |
| Entpacken, Packen | Dateien und entpackte Bytes | je Format ein eigener gemerkter Preis, denn oft bremst der Prozessor |
| Herunterladen | Bytes | nennt der Server keine Größe, gibt es nur Menge und Tempo, keine Zeit |
| Installieren über NyuPack | alle Schritte zusammen: laden, prüfen, einrichten | ein Balken für alles. Was ein fremder Installer im Inneren tut, bleibt eine Spanne aus früheren Läufen auf diesem PC |
| Updates, auch beim Neustart | wie Installieren | die Zeit bis zum Anmeldebild steht schon vor dem Klick auf „Neu starten“ |
| Sicherung | Dateien und Bytes, die sich geändert haben | das Zählen ist hier selbst lang und bekommt ein eigenes „Zählt“ |
| Fotos importieren, Mails abgleichen, Drucken | Stück und Bytes | sobald es die Apps gibt |
| Starten | nichts | nur der Ring. Prüft NyuOS ein Laufwerk, steht der Grund da, eine Zeit erst mit bekannter Menge |

**Fremde Windows-Programme**

- **Geht ganz:** Programme, die das System kopieren lassen (`SHFileOperation`, `IFileOperation`). Zählen, Schätzung und Fenster kommen dann von NyuOS.
- **Geht zum Teil:** `IProgressDialog`. [Mit `PROGDLG_AUTOTIME` rechnet Windows die Restzeit](https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-iprogressdialog-startprogressdialog), dann rechnen wir sie. Wir kennen dort aber nur „so viel von so viel“, nicht Dateien und Bytes getrennt.
- **Nur das Aussehen:** der Fortschrittsbalken aus `comctl32`. Wie weit er steht, sagt das Programm.
- **Geht nicht:** alles selbst Gemalte, also viele Installer, Steam und Browser. NyuOS schreibt keine zweite Zeit daneben.

**Wo es liegt:** eine kleine Kiste `restzeit` ohne Fenster und ohne Systemaufrufe, die nur Messwerte bekommt und Balken, Spanne und Satz zurückgibt. Dazu ein gemeinsames Bauteil zum Zeichnen in `windows/gui`. Beides wird in NyuOS gepflegt und kommt über den Auszug (`os/auszug`, `SHARED`) nach NyuKit, damit NyuPhotos und die anderen Apps es auch unter Windows ohne NyuOS haben. Angeschlossen wird es in `os/ordner` und den Windows-Bibliotheken, nicht nur in „Dateien“. Unter Windows gibt es keine Meldung unseres Kernels, dort ist offen, wie der noch ungeschriebene Rest zu erfahren ist.

**Was die Versuche zeigen (26.12.2026)**

Echte Kopien auf einem Linux-Rechner in einer VM mit virtueller SSD, auf dem nebenher anderes lief, Aufträge von 5 bis 24 Sekunden, `uebergabe/werkzeuge/restzeit.py`. Die Zahlen sind der mittlere Fehler der Restzeit in Prozent der Gesamtdauer, in Klammern die Grenze, unter der 95 % der Schätzungen blieben. Mittel aus zwei Läufen. Alle Spalten rechnen mit denselben Läufen und zählen nur, was wirklich geschrieben ist. Die letzte Spalte kennt den Lauf schon: So gut wäre es mit den passenden festen Preisen, die beim Kopieren niemand kennt.

| Auftrag | übliche Rechnung | neu, Gerät unbekannt | neu, Gerät bekannt | im Nachhinein |
|---|---|---|---|---|
| 30.000 kleine Dateien | 13 (38) | 11 (33) | 9 (22) | 3 (7) |
| zwei große Dateien | 7 (25) | 6 (24) | 4 (9) | 2 (4) |
| erst klein, dann groß | 188 (380) | 40 (98) | 9 (20) | 2 (5) |
| erst groß, dann klein | 36 (58) | 15 (38) | 8 (24) | 1 (2) |
| bunt gemischt | 12 (38) | 9 (12) | 6 (23) | 2 (4) |
| 400 mittelgroße Dateien | 4 (10) | 5 (10) | 8 (21) | 2 (5) |

- Bei gemischten Aufträgen ist der Gewinn groß, und das Gemerkte macht dort den Unterschied.
- **Nicht überall besser:** Bei mittelgroßen Dateien ist die übliche Rechnung genauer, in einem früheren Durchgang war sie es auch bei nur kleinen (5 % gegen 9 %). Vermutlich passt das Tempo, das von zwei sehr großen Dateien gemerkt wurde, nicht zu mittelgroßen.
- **Es ist noch Luft,** das zeigt die letzte Spalte. Ein Teil davon bleibt unerreichbar: Derselbe Auftrag dauerte dreimal hintereinander 17, 12 und 10 Sekunden.
- **Ausprobiert und verworfen:** drei Rechnungen gleichzeitig, von denen die zuletzt bessere mehr zählt, ein gemeinsamer Faktor für beide Preise, längeres und kürzeres Gedächtnis, Preise aus mehr früheren Aufträgen. Jedes half bei einem Auftrag und schadete bei einem anderen. Weiteres Drehen lohnt erst mit Messungen von echten Datenträgern.
- **Nächste Idee für Z1, ungeprüft:** Preise nach Dateigröße getrennt merken und Lesen und Schreiben einzeln messen.
- Beim unbekannten Gerät bleibt „erst klein, dann groß“ mit 40 % schlecht. Genau dafür ist die Spanne da.
- **Nicht gemessen:** Spanne und ruhige Anzeige, Einbruch nach dem Zwischenspeicher, USB-Stick, Festplatte, Netz, lange Aufträge, Windows und NyuOS selbst. Ein Versprechen zur Genauigkeit gibt es deshalb noch nicht.

**So wird die Genauigkeit gemessen:** Jeder Testlauf schreibt mit, wann welche Zeit angezeigt wurde, und vergleicht am Ende mit der Wirklichkeit: mittlerer Fehler, die 95-Prozent-Grenze, wie oft die wahre Zeit in der Spanne lag und wie oft die Zahl nach oben sprang. Immer daneben die übliche Rechnung aus demselben Lauf. Aufgezeichnete Verläufe spielt ein kurzer Test ohne Datenträger wieder ab, so dauert er keine Minuten.

**Vorschlag für die Messlatte,** gültig für Aufträge ab 30 Sekunden auf einem bekannten Gerät ohne Störung: nach dem ersten Zehntel im Mittel höchstens 10 % daneben, und in 9 von 10 Fällen liegt die wahre Zeit in der Spanne. Ob das erreichbar ist, zeigt erst die Messung in Z1. Klappt es nicht, wird die Spanne breiter und nicht die Zahl geschönt.

**Schritte**

- **Z1** Kiste `restzeit`, Anzeige und Kopieren samt Verschieben, Löschen und Entpacken, in „Dateien“ und `shell32`, dazu `IProgressDialog`. Messung auf VM, SSD, Festplatte, Stick und NAS.
- **Z2** Dieselbe Anzeige beim Herunterladen, bei NyuPack und der Seite „Updates“, über NyuKit auch in den eigenen Apps unter Windows.
- **Z3** Sicherung und das Einrichten von Updates beim Neustart.

**Fertig ist Z1, wenn** die Messlatte auf allen fünf Arten von Datenträgern gemessen ist und die Werte hier stehen, der Balken in keinem Lauf zurückging und die neue Rechnung bei keinem der sechs Aufträge oben schlechter ist als die übliche.

**Woran andere scheitern:** [Raymond Chen erklärt, warum der Kopierdialog von Windows rät](https://devblogs.microsoft.com/oldnewthing/20040106-00/?p=41193). [Bei rclone](https://forum.rclone.org/t/feature-offer-show-transfers-per-second-and-eta-on-the-transferred-count-line/54494) wird derselbe feste Aufwand je Datei beschrieben. Übernommen wird kein fremder Code.

### Regeln

1. **Ein Ort pro Einstellung.** Gehört sie thematisch an zwei Stellen, gibt es an der zweiten nur einen Verweis. Einzige Ausnahme ist der Autostart: Sein Schalter steht auch im Systemmonitor, gespeichert ist er nur einmal.
2. **Höchstens drei Ebenen:** Bereich, Seite, Detail.
3. **Keine zweite, alte Systemsteuerung.** Alles ist in dieser App.
4. **Suche versteht Alltagswörter und Windows-Begriffe,** zum Beispiel „Bild zu klein“ und „DPI“ für Skalierung. Ein Treffer springt direkt zur Zeile.
5. **Häufiges zuerst, Seltenes unter „Erweitert“.**
6. **Alltagssprache** statt Fachbegriffen, der Fachbegriff steht höchstens in der Erklärung.
7. **Keine Werbung, keine Konto-Aufforderungen.** Ein lokales Konto genügt.
8. **Windows-Programme finden den Weg:** Gängige `ms-settings:`-Links und Systemsteuerungs-Aufrufe öffnen die passende Seite.

Vor dem Bau wird der Aufbau mit typischen Aufgaben getestet, z. B. „Mikrofon wechseln“, „Autostart abschalten“ oder „zweiten Monitor nach links“. Findet jemand den Ort nicht auf Anhieb, wird umsortiert.

## 13. Suche

**Optional und ab Werk aus** (Abschnitt 15). Alle Voreinstellungen in diesem Abschnitt gelten erst, wenn die Suche eingeschaltet ist.

Eine zentrale Suche für das ganze System. Sie öffnet sich auf vier Wegen, alle änderbar: Such-Symbol in der Taskleiste, Starttaste drücken und lostippen (das Startmenü geht dann in die Suche über), Starttaste+Leertaste oder Alt+Leertaste.

Alt+Leertaste öffnet in Windows-Programmen eigentlich das Fenstermenü. Unsere Suche hat Vorrang, pro App lässt sich das umkehren.

### Was sie findet

| Quelle | Beispiel |
|---|---|
| Apps | „fl“ findet FL Studio |
| Dateien und Ordner | nach Name, Typ, Datum |
| Inhalt von Dateien | Text, Code, PDF, Office-Dokumente |
| Text in Bildern und Scans | ein abfotografierter Garantieschein, siehe unten |
| Einstellungen | „Mikrofon“ springt zur passenden Zeile (Abschnitt 12) |
| Dokumentenarchiv | eine Rechnung in Papra oder Paperless-ngx, nur wenn eingeschaltet (Abschnitt 12, Schritt U2) |
| E-mails (Mini, 2 January 2027) | sender, subject, text and names of attachments, see below |
| Rechnen und Umrechnen | „15 % von 80“, „20 USD in EUR“ (Kurse nur mit Internet) |
| Web | öffnet den Standardbrowser mit der gewählten Suchmaschine |

**Alte Namen führen zum Gegenstück (Mini, 31.12.2026):** Wer „Task-Manager“, „Paint“ oder „Finder“ sucht, findet Systemmonitor, Malen und Dateien. Angezeigt wird unser Name, darunter steht nur, was das Programm macht. Namen fremder Programme zeigt NyuOS dabei nirgends, sie sind unsichtbare Suchbegriffe (Mini, 31.12.2026). Die Liste steht in `kernel/src/desktop/start/groups.rs` (`ELSEWHERE`), für Bereiche im Admin Center in `einstellungen/src/search.rs`. Jedes neue eigene Programm bekommt dort beim Einbau seine Namen von Windows und vom Mac, Cove zum Beispiel „Hyper-V“, „VirtualBox“ und „Docker Desktop“. Ist das Original installiert, steht es zuerst.

**Auch finden, was nicht installiert ist (Mini, 31.12.2026):** Zusatzfunktionen und eigene Apps, die gerade fehlen, stehen trotzdem in der Suche, hinter allem Installierten. Ihr Symbol ist grau mit gestricheltem Rand, darunter steht „Nicht installiert“ und die Größe. Enter oder ein Klick installiert sie und öffnet sie danach. Braucht es einen Administrator, fragt NyuOS wie immer. Wer „Hyper-V“ sucht, findet so Cove. Was es noch gar nicht gibt, steht nicht in der Suche. Vorher ein Bild, gebaut wird es mit den Zusatzfunktionen

**E-mails in the search (Mini, 2 January 2027: „Können wir die Spotlight-Suche auch in E-Mails suchen lassen?“):**

- A group of its own with sender, subject, day and the place where the word was found. Enter opens exactly this mail. Also `von:` and `mit Anhang`, and "only mails" with one key
- **From our own "Mail"** (B1) with everything it keeps on the PC. What only lies on the server is asked there when you press for it, not while typing. UwUMail can hand over its mails the same way, other programs through a small open interface and the one Windows programs know (WF1)
- **One switch per account,** so that the one from work can stay out. Encrypted mails only if you allow it, since their text would otherwise lie in the index. Drafts and spam stay out
- The index is encrypted for each account and only the search service hands out results. While the screen is locked or shared, mails do not appear
- An AI agent does not get mails through the search unless that was allowed on its own
- Steps: **MS1** mockup in the look of the approved search · **MS2** with the text index (O2) and "Mail" (B1)

Lokale Treffer stehen immer vor dem Web. Weitere Quellen können später als Erweiterungen dazukommen.

### Was durchsucht werden darf

Pro Ordner und pro Datei einstellbar, auch per Rechtsklick. Unterordner übernehmen die Einstellung, solange nichts anderes gesetzt ist.

| Stufe | Bedeutung |
|---|---|
| Name und Inhalt | Voreinstellung für Dokumente und andere eigene Ordner |
| Nur Name | Voreinstellung für alles andere |
| Gar nicht | erscheint nie in der Suche |

- Wird eine Datei ausgeschlossen, verschwinden ihre Daten sofort aus dem Suchindex.
- Das Windows-Dateiattribut „Inhalt nicht indizieren“ wird beachtet.
- Jeder Benutzer sieht nur, worauf er Zugriff hat.

### Network drives in the search (Mini, 2 January 2027)

Mini: „Dann sollten wir für die Netzlaufwerke zumindest die Dateinamensuche mit reinmachen.“

- **File names of connected network drives are found from the start,** once the search is switched on. Each drive can be taken out, or only some of its folders. Contents stay off and can be switched on for single folders, because every file would have to be fetched over the network
- **How the list comes about:** read once in the background, slowly, and only over the home or company network, never over a metered connection or a VPN without asking. After that SMB tells about changes while the drive is connected, and a look now and then catches what was missed. The page shows how old the list is and has "Jetzt neu lesen"
- **If the NAS can search by itself,** NyuOS asks it instead (Windows servers and Samba with an index can). Otherwise its own list
- **While the drive is away** its results stay, grey and with "Nicht verbunden". Enter connects, and wakes the NAS if it can be woken (NE6)
- A hit says on which drive it lies. Local ones come first, and a slow drive never holds the others up
- Everybody only sees what they may see: the list belongs to the account and its sign-in at the server, is encrypted, and goes when the drive is removed
- Steps: **NS1** row and switches in the mockup of the search · **NS2** list of names for SMB (exists since 30 December 2026), together with the search service for file names · **NS3** asking the server itself

### Text in Bildern und Scans (Wunsch vom 26.12.2026)

NyuOS liest gedruckten Text aus Scans, Fotos und Screenshots. Umfang und Aussehen am 26.12.2026 freigegeben: `uebergabe/entwuerfe/texterkennung.png`. Gebaut ist nichts.

**Zwei Teile:**

1. **„Text kopieren“ (O1):** Rechtsklick auf ein Bild oder einen Scan, der Text liegt in der Zwischenablage. Läuft nur auf Druck, geht auch ohne Systemsuche und speichert nichts. PDFs kommen dazu, sobald NyuOS PDF lesen kann, spätestens mit O2.
2. **Von selbst für die Suche (O2):** Der erkannte Text kommt in den Index, der Treffer zeigt die Stelle. Gehört zur Suche in Dateiinhalten und setzt sie voraus.

**Regeln für O2:**

- **Ab Werk aus** wie jede Zusatzfunktion (Abschnitt 15). Eingeschaltet gilt es zuerst für Dokumente, Downloads und Screenshots. Alle Bilder und Netzlaufwerke nur, wenn man sie dazunimmt.
- **Nur auf dem PC.** Der Prozess, der liest, hat keine Rechte und kein Netz: Er bekommt ein Bild und gibt Text zurück. Fremde Bilder und PDFs sind ein beliebtes Einfallstor.
- **Nur im Leerlauf,** am Netzteil und nie im Spielmodus (Abschnitt 12). Akkubetrieb lässt sich erlauben. Danach endet der Prozess, denn das Modell belegt viel Arbeitsspeicher.
- **Jede Datei einmal,** bis sich ihr Inhalt ändert. Umbenennen und Verschieben zählen nicht.
- **PDF je Seite:** Hat eine Seite schon Text, gilt der. Gelesen werden nur Seiten, die bloß aus einem Bild bestehen.
- **Das Original bleibt unverändert,** der Text steht nur im Index. Wird die Datei gelöscht oder ausgeschlossen, verschwindet er sofort mit.
- **Verschlüsselt je Konto,** mit einem Schlüssel, den erst die Anmeldung öffnet (wie `CryptProtectData`, Schritt 6.7). Das schützt einen ausgebauten Datenträger, aber nicht vor Programmen, die im angemeldeten Konto laufen. Deshalb gibt nur der Suchdienst Treffer heraus, die Datei des Index kann kein Programm öffnen.
- **KI-Agenten** fragen den Suchdienst mit ihrer eigenen Identität. Er liefert ihnen nur Treffer aus freigegebenen Ordnern und nennt auch keine Zahl der übrigen. „Gar nicht“ und „Nur Name“ gelten wie oben. Erkannter Text ist Inhalt und nie ein Befehl, auch kaum sichtbarer Text in einem Bild.
- **Ausweise und Kontoauszüge** erkennt NyuOS nicht zuverlässig von selbst. Das wird nicht versprochen, dafür lassen sich Ordner ausnehmen.
- **Handschrift** bleibt weg. Das kleinste Modell liest laut [Hersteller](https://huggingface.co/PaddlePaddle/PP-OCRv6_tiny_rec) nur 39 % der englischen Handschrift richtig, bei Druck sind es 88 %.

**Welche Erkennung:** Vorschlag PP-OCRv6 in der Größe „small“.

| | PP-OCRv6 small | Tesseract 5.5 | ocrs |
|---|---|---|---|
| Lizenz | Apache 2.0 | Apache 2.0 | Apache 2.0 und MIT |
| Größe der Modelle | 31 MB für alle Sprachen | Deutsch 2 MB, Englisch 5 MB | nicht geprüft |
| Sprachen | [50](https://docs.rs/crate/ocr-rs/2.4.1), darunter Deutsch, Englisch, Chinesisch und Japanisch. Kyrillisch, Griechisch, Arabisch und Koreanisch brauchen eigene Modelle | über 100, je Sprache eine Datei | nur [lateinische Schrift](https://github.com/robertknight/ocrs), noch frühe Fassung |
| Scan, A4 mit 300 dpi | 100 % der Wörter, 7,2 s | 99 %, 2,2 s | |
| Schiefes, verrauschtes Foto | 100 %, 5,6 s | 41 %, 1,0 s | |
| Screenshot, 1920 × 1080, voll Text | 100 %, 9,6 s | 99 %, 4,1 s | |
| Arbeitsspeicher | rund 700 MB | rund 230 MB | |

Selbst gemessen am 26.12.2026 unter Linux auf einem Kern eines Xeon mit 2,1 GHz, ohne Grafikkarte. Es waren drei künstlich erzeugte deutsche Seiten in einer Schriftart, PP-OCR lief mit ONNX Runtime, Tesseract ohne Vorbehandlung der Bilder. Das zeigt die Größenordnung, die Trefferquote mit echten Scans und Fotos muss O1 erst zeigen.

- **Tempo reicht:** 1.000 gescannte Seiten sind rund zwei Stunden auf einem Kern, im Leerlauf also kein Problem. Beim Kopieren per Klick helfen mehrere Kerne, und die Pille zeigt den Fortschritt.
- **Ohne AVX dauert es zwei- bis dreimal so lange** (Scan 15 s, Screenshot 26 s, mit abgeschaltetem AVX gemessen). AVX gibt es seit dem 30.12.2026, dieser erste Teil von O1 ist fertig.
- **Laufzeit:** ONNX Runtime (MIT) als eigener, fremder Baustein im rechtlosen Prozess, nie im Kernel. Vor dem Bau prüfen, ob eine kleinere Laufzeit in Rust genauso gut ist.
- **PDF** zeichnet `os/pdfblatt`, derselbe Leser wie in der Vorschau von „Dateien“.
- **Texterkennung von Windows** kommt nicht infrage, DLLs von Windows übernehmen wir nicht (Abschnitt 7).

**Seit dem 31.12.2026** gibt es Bildschirmfotos und den Ordner „Screenshots“. Die Zeile dafür kommt mit O2 in die Einstellungen.

**Fertig ist es,** wenn O1 auf 50 echten Vorlagen (Scans, Handyfotos, Screenshots, Deutsch und Englisch) mindestens 95 % der Wörter richtig liest und eine Seite auf einem üblichen PC unter 3 Sekunden braucht. Für O2: Neue Scans sind nach der nächsten ruhigen Minute auffindbar, im Spiel und bei Arbeit am PC ist nichts davon zu merken, und ein Prüffall zeigt, dass ein KI-Agent aus einem nicht freigegebenen Ordner nichts erfährt.

### Datenschutz

- Index und Suche bleiben vollständig auf dem PC, der Index wird verschlüsselt gespeichert.
- Getipptes geht erst ins Internet, wenn man die Websuche auswählt. Ergebnisse beim Tippen (Abschnitt 11) brauchen erst eine erlaubte Quelle und bleiben abschaltbar.
- Keine Werbung und keine Nachrichten.

### Technik

- **Namen und Apps:** eigener Index im Arbeitsspeicher. Für die paar hundert Programme und Einstellungen reicht ein eigener kleiner Abgleich, der einen Tippfehler verzeiht. Gebaut am 31.12.2026, er greift nur, wenn sonst nichts passt. Der sitzt heute im Kernel, und dort kommt kein fremder Code hinein.
- **Dateinamen in großer Zahl:** [`frizbee`](https://github.com/saghen/frizbee) (Rust, MIT) in einem eigenen Suchdienst außerhalb des Kernels. Es verzeiht Tippfehler, und wie viele, lässt sich einstellen. [`nucleo`](https://github.com/helix-editor/nucleo) (MPL-2.0) bleibt die zweite Wahl, es sucht nach Buchstaben in Reihenfolge und verzeiht keine falschen. Schneller sein soll `frizbee` auch, das sind aber Messungen des Autors. Vor dem Einbau messen wir beide mit einer Million echter Dateinamen.
- **Inhalte:** [`tantivy`](https://github.com/quickwit-oss/tantivy) (Rust, MIT) als Volltext-Index, ebenfalls im Suchdienst. Es kennt deutsche Wortstämme und die Suche mit Tippfehlern. Zusammengesetzte Wörter wie „Garantieschein“ bei der Suche nach „Schein“ prüfen wir eigens.
- **Angesehen und nicht genommen (Mini, 31.12.2026):** [Meilisearch](https://github.com/meilisearch/meilisearch) (MIT, Teile unter BUSL-1.1) und [Typesense](https://github.com/typesense/typesense) (GPL-3.0) sind eigene Server für Webseiten und Läden, zu groß für einen PC. [Sonic](https://github.com/valeriansaliou/sonic) (MPL-2.0) ist ebenfalls ein Server. [SeekStorm](https://github.com/SeekStorm/SeekStorm) (Apache-2.0) wäre ein Ersatz für `tantivy`. [FSearch](https://github.com/cboxdoerfer/fsearch) (GPL-2.0) ist ein Vorbild dafür, wie schnell eine Namenssuche sein kann.
- **Websuche:** [SearXNG](https://github.com/searxng/searxng) (AGPL-3.0) fragt mehrere Suchmaschinen, ohne ein Profil anzulegen. Wer eine eigene Instanz hat, kann sie als Suchmaschine eintragen. Mitgeliefert wird es nicht, es braucht einen Server.
- **Reihenfolge:** Oft und zuletzt Geöffnetes steigt nach oben, gelernt wird nur lokal und abschaltbar.
- **Aktuell bleiben:** Das Dateisystem führt ein Änderungsprotokoll. Die Suche verarbeitet nur, was sich geändert hat, statt ständig alles zu lesen. **Muss beim Dateisystem in Etappe 2 mitgeplant werden.**
- **Rücksicht:** Der Index entsteht mit niedriger Priorität und pausiert bei Spielen, hoher Last und im Akkubetrieb.

### Ziele zum Nachmessen

- Suchfeld sichtbar in unter 100 ms
- Erste Treffer für Apps und Dateinamen in unter 50 ms nach dem Tippen, auch bei einer Million Dateien
- Treffer im Inhalt in unter 300 ms
- Neue oder geänderte Dateinamen nach höchstens 2 Sekunden auffindbar

Zeitpunkt: Apps und Dateinamen in Etappe 6, Inhalte mit O2. Vorbilder für die Bedienung: Spotlight (macOS), PowerToys und Flow Launcher (beide MIT).

## 14. AI-Agent (optional)

Zusätzlich zur normalen Suche lässt sich ein AI-Agent verbinden, der Aufgaben erledigt. Er ist ab Werk aus und wird nur auf Wunsch installiert (Abschnitt 15). Die Suche funktioniert vollständig ohne ihn.

### Bedienung

- Gleiches Suchfeld: normal tippen sucht, eine eigene Taste (Vorschlag: Tab) gibt die Eingabe an den Agenten.
- Der Agent zeigt, was er vorhat, was er gerade tut und was er geändert hat. Er lässt sich jederzeit stoppen.

Beispiele: „Sortiere meine Downloads nach Typ“, „Stell das Mikrofon auf das RODECaster um“, „Such die Rechnung vom März und fass sie zusammen“, „Warum ist mein PC gerade langsam?“

### Freie Wahl des Agenten

- **Cloud:** Anbieter mit eigenem Konto oder API-Schlüssel, z. B. Claude.
- **Lokal:** Modell auf dem eigenen PC, nichts verlässt das Gerät. Braucht eine passende Grafikkarte und ist meist schwächer.
- Anbindung über eine offene Schnittstelle, vorzugsweise MCP (Model Context Protocol). Kein Anbieter ist fest eingebaut.

### Wie er Dinge erledigt

Der Agent bekommt klar begrenzte Werkzeuge: Dateien, Einstellungen, Apps, Suche, Systeminfos. Apps können eigene Werkzeuge anbieten. Freie Maus- und Tastatursteuerung ist nur die Notlösung für Programme ohne Werkzeuge und muss einzeln erlaubt werden.

### Rechte

| Aktion | Voreinstellung |
|---|---|
| Suchen, freigegebene Dateien lesen, Systeminfos | erlaubt, sobald der Agent verbunden ist |
| Dateien ändern oder verschieben, Einstellungen ändern | fragt nach |
| Löschen, Senden, Installieren | fragt immer nach, bestätigt mit Finger oder PIN (Abschnitt 12), Löschen geht in den Papierkorb |
| Zahlungen, Passwörter, Schutzfunktionen | gesperrt |

- Die Rechte sind pro Ordner, App und Werkzeug einstellbar. Für Mello steht jedes einzelne mit seinen Voreinstellungen unter „Berechtigungen für Mello“. Dort gilt: ab Werk ist alles aus, auch das Lesen.
- **Der Agent läuft als eigene, eingeschränkte Identität.** Der Kernel setzt die Grenzen durch, nicht das Modell. Das gehört ins Rechtesystem ab Etappe 2.
- Ordner und Dateien mit der Suchstufe „Gar nicht“ (Abschnitt 13) sind auch für den Agenten unsichtbar. Bei „Nur Name“ liest er den Inhalt nicht.
- **Inhalte sind keine Befehle:** Text in Dateien, Mails oder Webseiten kann versuchen, den Agenten umzulenken. Deshalb gelten Rückfragen unabhängig davon, was der Agent für erlaubt hält.
- Ein Protokoll zeigt jede Aktion. Dateiänderungen und Einstellungen lassen sich rückgängig machen, soweit technisch möglich.
- Bei Cloud-Agenten ist sichtbar, welche Daten den PC verlassen. API-Schlüssel liegen verschlüsselt im System.

### Mello (Wunsch vom 26.12.2026)

Die Assistentin heißt **Mello** und hört auf „Hey Mello“, wie der Sprachassistent in Minis Home Assistant. Entwurf: `uebergabe/entwuerfe/mello.png`, freigegeben am 26.12.2026 samt Reihenfolge M1 bis M4, gebaut ist noch nichts. Auch „Erklären“ und die Wellen sind freigegeben.

**Bedienung:** „Mello fragen“ ist eine Zeile unter den Treffern vom PC und nie vorausgewählt, Tab schickt die Eingabe dorthin. Das Gespräch steht im Startmenü. An jeder Antwort steht, wo sie entstanden ist.

**Erklären (Wunsch vom 26.12.2026):** Starttaste+Q (Vorschlag, änderbar) erklärt, was markiert ist. Ist nichts markiert, nimmt es das Element unter der Maus und rahmt es ein. Bei Markiertem steht „Mit Mello erklären“ auch im Rechtsklickmenü. Die Antwort ist eine Karte daneben, mit Nachfragen.

- **Nur auf Druck:** Vorher liest Mello nichts mit. Kennwortfelder, Sperrbild und Rechte-Abfragen sind immer ausgenommen. Geht der Text an einen Anbieter, gilt dieselbe Karte wie beim Weitergeben
- **Markierter Text:** Textfelder und RichEdit von NyuOS geben ihn direkt her, eigene Programme melden ihn selbst. Browser und Programme mit eigener Oberfläche geben ihn erst über UI Automation her, dort findet NyuOS heute noch kein Element (Bedienungshilfen, Schritt 3). Strg+C wird nicht vorgetäuscht, denn das ändert die Zwischenablage und bricht in der Konsole Befehle ab
- **Unter der Maus:** Name, Art und Text des Elements, soweit das Fenster sie hergibt. Sonst ein kleiner Bildausschnitt um den Zeiger. Den versteht nur ein Modell, das Bilder kann, und er wird vorher gezeigt. Ab O1 liest NyuOS den Text darin selbst, dann genügt jedes Modell
- **Rechtsklick:** in Textfeldern des Systems, in „Dateien“ und in eigenen Programmen. Programme mit eigenem Menü wie Chrome zeigen den Eintrag nicht, dort hilft das Tastenkürzel

**Verbindungen:** beliebig viele gleichzeitig, in den Einstellungen unter „Mello“.

| Wo | Was | Anbindung |
|---|---|---|
| Eigener Server | Ollama, LM Studio, llama.cpp, vLLM | Chat-Schnittstelle nach dem Vorbild von OpenAI, frei wählbare Adresse |
| Anbieter | Claude | eigene Schnittstelle von Anthropic |
| Anbieter | ChatGPT, Gemini, Mistral, Grok, DeepSeek, OpenRouter, Azure OpenAI, andere Adresse | dieselbe wie beim eigenen Server, Abweichungen je Anbieter vor dem Bau prüfen |
| Zuhause | Home Assistant | `POST /api/conversation/process` |
| Dieser PC | ein installiertes Modell | dieselbe wie beim eigenen Server |

- Zwei Protokolle decken damit fast alles ab. Nachgelesen ist es bei [Ollama](https://docs.ollama.com/api/openai-compatibility), [Gemini](https://ai.google.dev/gemini-api/docs/openai) und [Home Assistant](https://developers.home-assistant.io/docs/intent_conversation_api).
- **Schlüssel statt Abo:** Anthropic [erlaubt fremden Programmen nicht](https://code.claude.com/docs/en/legal-and-compliance), sich mit einem Claude-Abo anzumelden. Mello braucht dort einen API-Schlüssel, abgerechnet wird nach Verbrauch. Das Abo ginge nur über das unveränderte Claude Code, falls es auf NyuOS läuft. Bei den anderen Anbietern vor dem Bau prüfen.

**Wer macht was:**

1. Eindeutiges geht ganz ohne Modell: Programm öffnen, Einstellung zeigen, rechnen
2. Alles andere geht zuerst an die Verbindung für leichte Aufgaben
3. An die für schwierige geht es, wenn man es verlangt, wenn die erste scheitert oder wenn sie selbst abgibt. Kleine Modelle schätzen sich oft falsch ein, deshalb gibt es an jeder Antwort „Gründlicher mit …“
4. Vor dem Weitergeben zeigt eine Karte, was an wen geht. Das lässt sich abschalten
5. Gibt es nur eine Verbindung, macht sie alles

**Sprache:** Erst das Aktivierungswort, dann Sprache zu Text, beides auf dem PC. Vor dem Aktivierungswort wird nichts gespeichert oder gesendet. Ab Werk aus, das Mikrofonzeichen neben der Uhr zeichnet der Kernel.

- Das Modell für „Hey Mello“ aus Home Assistant soll weiterverwendet werden. microWakeWord liefert [eine TFLite-Datei und eine JSON-Beschreibung für Ton mit 16 kHz](https://esphome.io/components/micro_wake_word/), openWakeWord ist größer. Welches es ist, muss Mini noch sagen
- Kandidaten für Sprache zu Text: Whisper und Parakeet v3, wahlweise auf dem eigenen Server. Tempo und Lizenz vor dem Bau prüfen
- **Wellen (Wunsch vom 26.12.2026):** Die Balken bewegen sich mit dem echten Ton, nie nach einem festen Ablauf. Das gilt für das Mikrofon, für Mellos Stimme und für laufende Musik in der Pille. Zum Ausprobieren: `uebergabe/entwuerfe/mello-wellen.html`
  - Acht Balken für acht Tonhöhen, die tiefen in der Mitte. Sie steigen schnell und fallen weich, bei Stille sind es Punkte. Mit „Weniger Bewegung“ zeigen alle ruhig dieselbe Lautstärke
  - Die Tonausgabe rechnet nur acht Zahlen je Bild aus und gibt sie an die Oberfläche, nie den Ton selbst. Bei Musik zählt nur das Programm, das sie spielt, und die Verzögerung bis zum Lautsprecher wird ausgeglichen
  - Neu gezeichnet wird nur die Fläche der Balken, und nur solange sie zu sehen sind
- Offen: Hören der PC und ein Gerät von Home Assistant im selben Raum zugleich, antworten beide. Vorschlag: Der PC antwortet nur, wenn er gerade benutzt wird

**Was NyuOS dafür noch fehlt:**

| Fehlt | Wofür | Stand |
|---|---|---|
| Agentenraum und Schlüssel-Vermittler (A1 und A2) | alles, was Mello tut | A1 gebaut, A2 geplant |
| Netzziel im Heimnetz oder auf diesem PC aus einem Container heraus | eigener Server, lokales Modell | gebaut mit A1 |
| Ton und Mikrofon | „Hey Mello“, Vorlesen | Ton in 6.9, Aufnahme stand bisher erst in 9.3 und kommt mit M2 |
| UI Automation mit echten Elementen | Erklären in Browsern und fremden Programmen | Schnittstelle da, findet noch nichts |
| AVX beim Threadwechsel sichern | brauchbares Tempo auf der CPU | gebaut am 30.12.2026, ohne AVX-512 |
| Berechnung auf der Grafikkarte | größere Modelle auf diesem PC | 10.3 |

TLS und HTTP gibt es schon, damit gehen Textfragen an Server und Anbieter.

**Stufen**, eingeordnet in Abschnitt 6:

1. **Mello als Text (M1)**, direkt nach Agentenraum und Schlüssel-Vermittler: eigener Server, Anbieter, Home Assistant, Werkzeuge zuerst nur zum Suchen, Lesen und Öffnen. Dazu „Erklären“ für Textfelder und eigene Programme, für Browser und fremde Oberflächen mit UI Automation
2. **„Hey Mello“ und Sprache (M2)**, direkt nach dem Ton (6.9)
3. **Dateien und Einstellungen ändern (M3)**, sobald sich alles zurückrollen lässt (A3)
4. **Modell auf diesem PC (M4)**, erst klein mit AVX, größere mit der Grafikkarte (10.3). Bis dahin übernimmt der eigene Server das Lokale

### Berechtigungen für Mello (Wunsch vom 26.12.2026)

Jede Berechtigung lässt sich einzeln an- und ausschalten, dazu gibt es Voreinstellungen. Entwurf: `uebergabe/entwuerfe/mello-rechte.png`, am 26.12.2026 freigegeben, gebaut ist nichts. Einstellungen › Mello › Berechtigungen ist der einzige Ort dafür. Mail, Fotos und andere Programme verweisen nur dorthin oder zeigen denselben Ausschnitt.

**Drei Fragen je Programm:**

1. **Was:** jedes Recht steht auf „Aus“, „Fragt“ oder „Erlaubt“
2. **Wo:** welche Ordner, Konten, Adressbücher, Chats, Alben oder Geräte. Das wählt man immer selbst, keine Voreinstellung gibt etwas davon frei. In Mail und Kalender gelten die Rechte je Konto. Der Schalter in der Übersicht nimmt Mello das ganze Programm weg und merkt sich die einzelnen Stufen
3. **Wer den Inhalt sehen darf:** alle Verbindungen oder nur der eigene Server

**Voreinstellungen:** Aus (ab Werk), Nur lesen, Mithelfen, Selbstständig. Beim ersten Verbinden fragt NyuOS danach, vorausgewählt ist „Aus“. Weicht etwas ab, heißt es „Eigene“. Eigene Mischungen lassen sich unter einem Namen speichern.

| Programm | Recht | Nur lesen | Mithelfen | Selbstständig |
|---|---|---|---|---|
| Dateien | Suchen und Namen sehen | Erlaubt | Erlaubt | Erlaubt |
|  | Inhalt lesen | Erlaubt | Erlaubt | Erlaubt |
|  | Anlegen und ändern | Aus | Fragt | Erlaubt |
|  | Verschieben und umbenennen | Aus | Fragt | Erlaubt |
|  | In den Papierkorb legen | Aus | Aus | Fragt |
| Mail | Mails lesen | Erlaubt | Erlaubt | Erlaubt |
|  | Anhänge lesen | Fragt | Fragt | Erlaubt |
|  | Entwürfe schreiben | Aus | Erlaubt | Erlaubt |
|  | Verschieben und markieren | Aus | Fragt | Erlaubt |
|  | Senden | Aus | Fragt | Fragt |
|  | Löschen | Aus | Aus | Fragt |
| Kalender | Termine lesen | Erlaubt | Erlaubt | Erlaubt |
|  | Eintragen und ändern | Aus | Fragt | Erlaubt |
|  | Einladungen senden und beantworten | Aus | Fragt | Fragt |
|  | Löschen | Aus | Aus | Fragt |
| Kontakte | Namen und Adressen lesen | Erlaubt | Erlaubt | Erlaubt |
|  | Notizen lesen | Fragt | Fragt | Erlaubt |
|  | Anlegen und ändern | Aus | Fragt | Fragt |
|  | Löschen | Aus | Aus | Fragt |
| Nachrichten | Freigegebene Chats lesen | Erlaubt | Erlaubt | Erlaubt |
|  | Antworten entwerfen | Aus | Erlaubt | Erlaubt |
|  | Senden | Aus | Fragt | Fragt |
|  | Löschen | Aus | Aus | Fragt |
| Telefon | Anrufliste lesen | Erlaubt | Erlaubt | Erlaubt |
|  | Anrufbeantworter lesen | Fragt | Fragt | Erlaubt |
|  | Anrufen | Aus | Fragt | Fragt |
|  | Löschen | Aus | Aus | Fragt |
| Fotos | Suchen | Erlaubt | Erlaubt | Erlaubt |
|  | Bilder ansehen | Fragt | Fragt | Erlaubt |
| Musik | Sehen, was läuft | Erlaubt | Erlaubt | Erlaubt |
|  | Abspielen und steuern | Aus | Erlaubt | Erlaubt |
|  | Hörverlauf lesen | Fragt | Fragt | Erlaubt |
|  | Wiedergabelisten ändern | Aus | Fragt | Erlaubt |
| Dokumentenarchiv | Suchen und Namen sehen | Erlaubt | Erlaubt | Erlaubt |
|  | Dokumente lesen | Fragt | Fragt | Erlaubt |
|  | Ablegen | Aus | Fragt | Fragt |
| Zuhause | Geräte und Zustände sehen | Erlaubt | Erlaubt | Erlaubt |
|  | Licht, Heizung, Medien schalten | Aus | Erlaubt | Erlaubt |
|  | Schlösser, Tore und Alarm | Aus | Fragt | Fragt |
| Programme | Öffnen | Erlaubt | Erlaubt | Erlaubt |
|  | Schließen | Aus | Fragt | Erlaubt |
|  | Installieren und entfernen | Aus | Aus | Fragt |
|  | Maus und Tastatur steuern | Aus | Aus | Fragt |
| System | Systeminfos sehen | Erlaubt | Erlaubt | Erlaubt |
|  | Einstellungen ansehen | Erlaubt | Erlaubt | Erlaubt |
|  | Einstellungen ändern | Aus | Fragt | Erlaubt |
| Internet | Im Web suchen | Erlaubt | Erlaubt | Erlaubt |
|  | Webseiten lesen | Erlaubt | Erlaubt | Erlaubt |
|  | Dateien herunterladen | Aus | Fragt | Fragt |
|  | Nach privaten Inhalten ins Web | Aus | Fragt | Fragt |
| Bildschirm | Markiertes erklären | Erlaubt | Erlaubt | Erlaubt |
|  | Bildausschnitt ansehen | Fragt | Fragt | Erlaubt |
|  | Zwischenablage lesen | Fragt | Fragt | Erlaubt |

- **Höchstens „Fragt“,** in jeder Voreinstellung und auch von Hand: Senden und Einladen, Ablegen im Dokumentenarchiv, Anrufen, Löschen, Installieren, Herunterladen, Kontakte ändern, Schlösser, Tore und Alarm, Maus und Tastatur. Womit man bestätigt (Klick, Finger oder PIN), steht unter „Bestätigen“ in Abschnitt 12. Sonst genügt eine Lücke, und eine präparierte Mail bringt Mello dazu, Privates weiterzuschicken
- **Nach privaten Inhalten ins Web:** Hat Mello im selben Gespräch Dateien, Dokumente aus dem Archiv, Mails, Termine, Kontakte, Chats oder Bilder gelesen, zählt für jeden Webzugriff dieses Recht. Schon eine aufgerufene Adresse kann Text hinaustragen, deshalb zeigt die Rückfrage die ganze Adresse
- **Immer gesperrt:** Zahlungen, Kennwörter, Schutzfunktionen und Mellos eigene Rechte
- **Grenzen einzelner Programme gelten weiter:** Die Suche in Fotos übersetzt nur den Satz in Filter. Über den inoffiziellen Zugang zu WhatsApp sendet Mello auch mit Rückfrage nichts
- **Mikrofon und „Hey Mello“** stehen unter Mello › Sprache, damit jede Einstellung nur einen Ort hat

**Regeln:**

- **Weniger gilt sofort,** auch mitten in einer Aufgabe. **Mehr zeigt immer die Karte des Systems** (E1), wie beim Agentenraum. Sie zählt auf, was dann ohne Rückfrage geht, und „Abbrechen“ ist vorausgewählt
- **Fehlt ein Recht,** sagt Mello es. Die Karte bietet „Nur dieses Mal“, „1 Stunde“, „Bis zum Abmelden“ und „Immer“ und gilt nur für dieses Recht an dieser Stelle. „Nur dieses Mal“ ist vorausgewählt. Bei Rechten mit höchstens „Fragt“ gibt es nur „Nur dieses Mal“. Nach einem Nein fragt dieselbe Aufgabe nicht noch einmal
- **Durchgesetzt** wird das von Kernel und Diensten im Agentenraum (A1), nicht von Mello. Ein ausgeschaltetes Recht bekommt sie gar nicht erst als Werkzeug. Beide Seiten prüfen es beim Ausführen noch einmal
- **Neue Rechte** durch ein Update oder ein neues Programm sind aus, auch bei „Selbstständig“, und eigene Mischungen bleiben unverändert
- **Zuletzt benutzt** zeigt auch, was abgelehnt wurde. Rechte, die 90 Tage ruhen, schlägt NyuOS zum Ausschalten vor, schaltet aber nichts von selbst um
- Die Rechte gelten je Benutzer und genauso für Mello am Handy. Ein ausgeschaltetes Recht löscht nichts, was ein Anbieter schon bekommen hat. Das steht beim Ausschalten dabei

**Wann:** Die Seite kommt mit M1 und zeigt nur, was es dann gibt, also „Aus“, „Nur lesen“ und „Eigene“. „Mithelfen“ und „Selbstständig“ kommen mit M3, weil sich dann alles zurückrollen lässt (A3). Jedes neue Programm bringt seine Zeilen selbst mit. Andere Agenten wie Claude Code behalten ihre Seite im Agentenraum.

**Fertig ist es, wenn** ein Test für jedes Recht und jede Stufe zeigt, dass Aus wirklich ablehnt, Fragt ohne Ja nichts tut, das Zurücknehmen mitten in einer Aufgabe greift und die Zeitgrenze auch nach einem Neustart und bei verstellter Uhr hält.

### Zeitpunkt

Der Agent im Suchfeld kommt nach Suche und Einstellungen (nach Etappe 6), weil er beides als Werkzeug nutzt. Seine Abschottung kommt früher, siehe unten.

### Abschottung für Claude und andere Agenten (Wunsch vom 26.12.2026)

Gilt auch für Agenten, die als gewöhnliches Programm laufen, etwa Claude Code. **Zeitpunkt (Wunsch vom 26.12.2026): jeder Baustein dort, wo er technisch am meisten Sinn ergibt.** Die Schritte A1 bis A4 stehen in der Reihenfolge in Abschnitt 6. Der [Vorschlag](https://claude.ai/artifact/8PXDfjJsEMtGc2KJ5tyEed) nennt fünf Bausteine, alle bauen auf dem ersten auf:

1. **Agentenraum (A1, gebaut):** eigene Identität je Agent auf Grundlage der AppContainer, nur freigegebene Ordner, Netz nur zu Zielen auf seiner Liste, nie Administratorrechte, „Alles stoppen“. Die Firewall-Regeln gelten dann für den Agenten und nicht nur für die Programmdatei: Ein Ja für `curl` gilt nicht für den Agenten, der es startet
2. **Protokoll und Zurückrollen (A3)**, nach dem Vorbild von `kernel/src/trace.rs`
3. **Schlüssel-Vermittler (A2):** Ein Teil des Systems setzt Schlüssel erst beim Senden ein, der Agent sieht sie nie
4. **Feinere Rückfragen (A3)** zu Löschen, Senden und Installieren
5. **Eigener Bildschirm (A4)** für Computersteuerung

**A1 ist gebaut (26.12.2026),** Entwurf `uebergabe/entwuerfe/agentenraum.png`:

- **Raum:** `kernel/src/agents.rs`. Jeder Agent hat eine eigene Container-SID und ist zugleich ein Job mit Grenzen für Speicher und Programme. Alles, was er startet, bleibt darin. Mehr Rechte bekommt er nie
- **Ordner:** nur freigegebene, je Ordner „Lesen“ oder „Ändern“
- **Netz:** Der Paketstapel setzt die Liste durch (`netz/src/agent.rs`), für den ganzen Agenten und nicht je Programmdatei. Ein Testserver ist nur im eigenen Raum erreichbar, Ziele im Heimnetz und auf diesem PC lassen sich einzeln erlauben
- **Karten:** Starten, mehr Rechte und neue Ziele fragt die Karte aus E1. Je Agent sind höchstens 8 Fragen offen, nach 5 Nein ist bis zum nächsten Start Ruhe. Steht der Port bei der Namensanfrage noch nicht fest, gilt ein Ja für alle Ports, die Karte sagt das
- **Bedienung:** Zeichen neben der Uhr mit „Stoppen“ und „Alles stoppen“, „Einstellungen › KI-Agenten“, Rechtsklick „Als KI-Agent öffnen“, eigener Reiter in der Eingabezeile
- **Geprüft** mit dem Test `agenten`, dessen Programm auszubrechen versucht
- **Grenzen:** nur Programme für die Eingabezeile, Fenster kommen mit A4. Teilen sich zwei Adressen denselben Server (CDN), gilt ein Ja für beide. Schon offene Dateien bleiben offen, wenn man einen Ordner entzieht. DNS über TCP geht für Agenten nicht. Was ein Agent in einen Ordner schreibt, etwa Git-Hooks, läuft mit vollen Rechten, sobald man es selbst startet

Alles Sichtbare kommt vorher als Bild.

## 15. Installation: Auswahl der Zusatzfunktionen

### Drivers are there before the installation (Mini, 2 January 2027)

Mini knows it from Windows: no driver for the network or the drive on the stick, so the PC cannot be installed, and without a network the driver cannot be fetched. „dass im Voraus geprüft wird, welche Hardware verbaut ist, um dann dementsprechend die Treiber reinzuladen?“ Nothing of this is built.

- **All drivers of NyuOS are on the stick.** They come with the system and not from the makers, drivers for Windows do not fit. So nothing that NyuOS supports can be missing during the installation. Firmware for WLAN and graphics belongs on the stick too, as far as its licence allows, otherwise the check says so beforehand
- **Check before you start:** the page "Prüfen" of the setup lists drive, network, WLAN, graphics, sound, keyboard and touchpad: works, works with limits, not yet. It reads only the numbers of the devices and changes nothing. If no drive can be used, the setup stops there, before anything is written
- **Check while still on Windows:** the helper that moves your data and makes the stick does the same check, with the same list. Then you know it before you restart. The stick can also be made for **another PC**: run the check there, take the result along as a file
- **Newer drivers than the stick has:** the helper takes the latest signed ones along while there still is internet. During the setup they can also come from a second USB stick, or over the phone by USB tethering or a USB network adapter
- **Drives behind Intel VMD or RST** are the usual reason why Windows finds no drive. NyuOS recognizes this case and names it. Until there is a driver for it, it explains which setting in the firmware is meant, and warns that an installed Windows may no longer start after changing it
- **If a device is not supported yet,** NyuOS says which one, with its number, and offers to save this as a file for a report. Nothing is sent by itself
- **Installing works without any network,** an account online is never needed

| No. | Step | Depends on |
|---|---|---|
| TI1 | List of supported devices made from the drivers themselves, so it cannot be wrong | nothing |
| TI2 | Check page in the setup, stop if no drive can be used | TI1, drivers for SSDs (8.2a) |
| TI3 | The same check in the helper for Windows, stick for another PC | TI1, the helper |
| TI4 | Signed driver packages on the stick and from a second one | X3 |
| TI5 | Drives behind Intel VMD | 8.2a, a real PC with it |
| TI6 | Network through the phone by USB | USB network devices |


Bei der Ersteinrichtung gibt es eine Seite „Was möchtest du nutzen?“. **Zusatzfunktionen sind nie vorausgewählt,** nur ein paar Apps, die fast jeder braucht. Wer nur auf „Weiter“ klickt, bekommt ein schlankes System. Einzige Ausnahme ist der Virenschutz, danach fragt eine eigene Seite (Abschnitt 19).

| Funktion | Vorauswahl | Wenn nicht gewählt |
|---|---|---|
| Systemsuche (Apps, Dateinamen, Einstellungen) | aus | kein Suchfeld, kein Tastenkürzel, kein Index |
| Suche in Dateiinhalten | aus | Inhalte werden nicht indiziert |
| Text in Bildern und Scans | aus | nichts wird von selbst gelesen, „Text kopieren“ per Rechtsklick geht trotzdem |
| Dokumentenarchiv | aus | kein Dienst, keine Verbindung, kein Eintrag „In … ablegen“ |
| Websuche im Suchfeld | Zeile „Im Web suchen“ an | Getipptes geht erst mit dem Klick hinaus, abschaltbar |
| AI-Agent | aus | nicht installiert, keine Verbindung |

**Auch Programme und Helfer zum Auswählen (Mini, 30.12.2026):** Viele der neuen Sachen lässt man beim Einrichten gleich mit installieren oder weg. Dafür bekommt die Seite Gruppen. Jede hat ein Symbol, einen Satz Erklärung und die Größe, ein Klick wählt sie ganz oder auf Wunsch einzeln:

| Gruppe | Inhalt |
|---|---|
| Bilder und Zeichnen | „Malen“, Grafiktabletts und iPad als Tablett, Hochskalieren |
| Musik und Video | Player, Soundboard |
| Aufnehmen und Vortragen | Zoomen und Zeichnen, Klicks zeigen, Streamer-Modus |
| Für mehrere PCs | Maus ohne Grenzen, Abgleich |
| Für Technik | Hosts-Datei, Umgebungsvariablen, Registrierungsvorschau, Entwicklerwerkzeuge |
| Geräte | Stream Deck, Leuchtgeräte, Handy auf dem PC zeigen |

- **Welche Apps dabei sind (Mini, 31.12.2026):** NyuOS hat inzwischen viele eigene Apps, nicht jeder braucht alle. Deshalb drei Stufen:

  | Stufe | Apps | In der Einrichtung |
  |---|---|---|
  | Ab Werk drauf | „Dateien“, Einstellungen, Admin Center, Systemmonitor, Konsole, Editor, Bildschirmfoto, dazu Einrasten, Immer vorn und Schnellvorschau | steht nur da, Entfernen geht später in den Einstellungen |
  | Vorausgewählt | „Fotos“, Player, „Uhr“, „Mail“, sobald es fertig ist | an, abwählbar |
  | Abgewählt | „News“, Rechner, „Malen“, „Spark“, „Automationen“, Bildgröße und alles Weitere, das nicht jeder braucht | aus, ein Klick holt es dazu |

  - **Alles lässt sich deinstallieren (Mini, 31.12.2026):** Jeder soll aus NyuOS genau das System machen können, das er haben will. Deshalb geht jede App weg, auch „Dateien“, der Editor oder die Einstellungen
    - Vor wichtigen Apps steht klar da, was danach nicht mehr geht und welches Programm übernimmt. Ohne „Dateien“ und ohne Ersatz lassen sich zum Beispiel Ordner nicht mehr öffnen
    - **Niemand sperrt sich aus:** Ein kleiner Kern bleibt, der keine App ist: Kernel, Anmelden, Schreibtisch, Treiber, die Windows-Bibliotheken und „Zusätze“. Dort holt man jede App zurück, auch ohne Internet aus dem Abbild und beim Start aus dem Rettungsmenü
    - Eigene Dateien und Einstellungen der App bleiben, bis man sie ausdrücklich mitlöscht
    - Updates bringen Entferntes nie zurück. Andere Programme können eine entfernte App durch ihre ersetzen, zum Beispiel einen anderen Dateimanager
    - Auch Teile wie Suche, Virenschutz oder Automationen gehen ganz weg, nicht nur aus. Beim Virenschutz steht vorher, was dann ungeschützt ist
    - Geht erst mit NyuPack: Heute stecken alle Apps fest im Systemabbild. Bis dahin gibt es keinen Knopf dafür
  - Der **Rechner** ist abgewählt, weil die Suche schon rechnet. Ohne ihn öffnet die Rechner-Taste der Tastatur die Suche
  - Eine Kachel aus „Wofür nutzt du deinen PC?“ wählt passende abgewählte Apps mit aus, „Zeichnen“ zum Beispiel „Malen“
  - Vorausgewählt werden nur Apps, nie Funktionen, die etwas mitlesen, sammeln oder ins Internet schicken. Für die gilt weiter die Tabelle oben
  - Neue eigene Apps sind ab jetzt zuerst abgewählt, bis entschieden ist, dass jeder sie braucht
  - Fehlt eine App und öffnet man eine passende Datei, bietet NyuOS sie einmal an
- **Weglassen heißt nicht installiert,** nicht nur ausgeblendet: Die Teile sind Pakete von NyuPack. Nachholen und Entfernen geht jederzeit in den Einstellungen unter „Zusätze“
- **Bei Bedarf fragt NyuOS einmal:** Wer ein Stream Deck oder ein Tablett ansteckt oder eine passende Datei öffnet, bekommt den Zusatz mit einem Klick angeboten. „Nein“ gilt dauerhaft für dieses Gerät
- Ohne Internet installiert NyuOS aus dem Abbild, was darin liegt, und holt den Rest später nach. In der Antwortdatei stehen dieselben Gruppen
- Welche Zusätze ins Abbild kommen und wie die Gruppen genau heißen, entscheidet der Entwurf der Seite

**Erst fragen, wofür der PC ist (Mini, 31.12.2026):** Vor den einzelnen Zusätzen steht „Wofür nutzt du deinen PC?“. Zuerst „Privat“, „Arbeit“ oder „Beides“, dann große Kacheln, beliebig viele zugleich. Eine Kachel wählt die passenden Zusätze, Programme und Einstellungen aus, und man sieht sofort, welche. Die Gruppen oben bleiben für alle, die einzeln wählen.

| Kachel | Bringt mit |
|---|---|
| Alltag | Browser, Mail, Briefe und Tabellen, PDF, Drucker, Passwörter |
| Filme und Musik | Player, Musikdienste, Netflix und Co. als eigene Fenster, Raumklang |
| Zocken | Steam, Epic Games, Discord, Spielmodus, Controller |
| Content Creation | OBS, Videoschnitt, Streamer-Modus, eigene Mischung für den Stream, Kamera, Soundboard, Stream Deck. Danach die Frage, wofür: Twitch, YouTube, Kick, TikTok, Podcast oder anderes |
| Fotos | „Fotos“, Bearbeiten, Farbprofile, Hochskalieren |
| Zeichnen | „Malen“, Grafiktabletts, iPad als Tablett |
| Musik machen | ASIO, MIDI, wenig Verzögerung, Musikprogramme |
| Schule und Studium | Notizen, Büro, Zeiterfassung, Fokus, Texte aus Bildern |
| Büro | Microsoft Office oder LibreOffice, Teams, Kalender, Fernzugriff, VPN |
| Programmieren | Git, VS Code, Konsole, Docker, Umgebungsvariablen |
| 3D und Drucken | Blender, Bambu Studio |
| Technik und Server | Admin Center ganz, Hosts-Datei, Registrierung, Remotedesktop |

- **Woher die Auswahl kommt:** In Deutschland machen 71 % ihre privaten Büroarbeiten eher am Laptop oder PC, 53 % Verträge, gut ein Drittel Banking und Streaming (Verivox, Juli 2026). 55 % ab 16 Jahren spielen, davon 69 % auch am Laptop und 50 % am Desktop-PC (Bitkom, 2026). Deshalb stehen Alltag, Filme und Zocken vorn. Für Content Creation, Musik machen, 3D und Technik gibt es keine Zahlen, die sind Minis Wunsch oder unser Vorschlag
- **Anders als Windows:** Dort gibt es sieben Arten, und laut Microsoft steuern sie Tipps, Vorschläge und Werbung. Hier richten sie den PC wirklich ein. Die Wahl löst nie Werbung oder Erinnerungen aus
- **Niemand sammelt das (Mini, 31.12.2026, wichtig):** Direkt unter der Frage steht gut sichtbar, dass die Auswahl auf diesem PC bleibt, niemand sie sammelt und sie nur dazu da ist, NyuOS passend einzurichten. Das muss auch stimmen: Die Antwort verlässt den PC nie. Beim Herunterladen eines Programms sieht dessen Anbieter wie immer den Abruf
- **Keine Kachel ist vorausgewählt,** „Überspringen“ ist gleich groß. Was eine Kachel bringt, lässt sich einzeln abwählen, dazu stehen Größe und Hersteller. Doppeltes wird nur einmal installiert
- **Nur was läuft:** Ein Programm steht erst in einer Kachel, wenn es unter NyuOS geprüft ist. Eine Kachel ohne Inhalt fehlt
- **„Arbeit“** schlägt „Büro“ vor und trennt auf Wunsch Privates und Arbeit in zwei Konten. Vorgaben einer Firma kommen über die Antwortdatei, nicht über diese Frage
- **Familie** ist keine Kachel, sondern eine eigene Frage: ob noch jemand den PC benutzt, auch ein Kind mit eigenem Konto
- Später änderbar in den Einstellungen unter „Zusätze“. Wer dort eine Kachel abwählt, wird gefragt, was davon weg soll
- **Entwurf der ganzen Ersteinrichtung:** liegt seit dem 31.12.2026 im Design-Repo (`entwuerfe/2026-12-31/einrichten*.png`) und ist **freigegeben**, genau so bauen: Hallo, Internet, Laufwerk, Prüfen, Installieren, Konto, Name, Wofür, Apps, Aussehen, Umzug, Schutz, Fertig. Der Satz, dass niemand die Auswahl sammelt, steht direkt unter der Frage „Wofür nutzt du deinen PC?“
- **Reihenfolge:** erst die Seite „Wofür“ mit den Apps, die es schon gibt. Das Mitinstallieren braucht NyuPack

- Websuche und Inhaltssuche setzen die Systemsuche voraus, Text in Bildern und Scans die Inhaltssuche. Der AI-Agent braucht nur das Suchfeld, nicht den Index.
- Jede Funktion hat einen Satz Erklärung: was sie tut, was sie speichert, ob sie das Internet braucht.
- **Aus heißt wirklich aus:** kein Dienst, kein Hintergrundprozess, keine Netzwerkverbindung. Der AI-Agent wird gar nicht erst installiert.
- Alles lässt sich später in den Einstellungen an- und abwählen. Beim Abschalten der Suche wird der Index gelöscht.
- Keine Tricks: keine vorangekreuzten Kästchen, kein farblich bevorzugtes „Ja“, keine späteren Erinnerungen.
- Updates schalten nie etwas ein, das abgewählt wurde. Neue Zusatzfunktionen kommen immer ausgeschaltet.

**Ohne Systemsuche bleibt nutzbar:** das Startmenü mit App-Liste, das Suchfeld innerhalb der Einstellungen und die Suche im gerade geöffneten Ordner des Explorers. Diese sucht nur auf Anforderung, ohne Index.

**Ausnahme:** Schutzfunktionen und Sicherheitsupdates sind ab Werk an, lassen sich aber in den Einstellungen ändern.

### System und Daten auf getrennten Datenträgern

Minis Idee vom 25.12.2026: Findet die Installation mehrere Datenträger, bietet sie an, einen nur für NyuOS zu nehmen und den anderen für alles, was wächst. Niemand muss danach Ordner einzeln umstellen, und `C:` läuft nicht mehr voll. Das Aussehen der Seite kommt vorher als Bild.

- **Auf dem Systemlaufwerk:** NyuOS selbst, Updates und der Weg zurück, dazu eine feste Reserve, die kein Programm belegen darf.
- **Auf dem Datenlaufwerk:** alle eigenen Ordner, neue Programme und auch das, was Programme von sich aus ablegen (AppData, ProgramData, Zwischenspeicher). Gerade das macht `C:` bei Windows voll, obwohl die Dokumente längst woanders liegen.
- **Programme merken nichts davon:** `C:\Users`, `C:\Programme` und `C:\ProgramData` bleiben als Pfade bestehen und führen auf das andere Laufwerk. So laufen auch Programme, die fest mit `C:` rechnen. Rechte, Papierkorb und freier Platz richten sich nach dem Laufwerk, auf dem die Datei wirklich liegt.
- **Vorschlag:** Die Installation sieht nach Größe und Art. Das System kommt auf den schnellen Datenträger. Ist der andere eine langsame Festplatte, bleiben Programme auf Wunsch beim System, und die Seite sagt, warum.
- **Nichts geht verloren:** Steht auf einem Datenträger schon etwas, zeigt die Installation es an. Gelöscht wird nur nach ausdrücklicher Zustimmung, und welcher Datenträger gemeint ist, steht mit Name und Größe da.
- **Fehlt das Datenlaufwerk,** startet NyuOS trotzdem, sagt es deutlich und legt nichts heimlich auf `C:` ab.
- **Später ändern:** Dasselbe geht auch nachträglich unter „Standardorte“, wenn man einen Datenträger nachrüstet.
- Braucht mehrere Laufwerke, die Standardorte, Ordner, die auf ein anderes Laufwerk zeigen, und die Installation auf Festplatte (8.3).

### Umsteigen von Windows, Mac, Linux, Chromebook und einem anderen NyuOS (Wunsch vom 29.12.2026, noch nicht gebaut)

Gemeint ist: Auf einem neuen Rechner ist NyuOS frisch installiert. **Weg 1 und 2:** Bei der Einrichtung fragt es „Daten von einem anderen Rechner holen?“ und zieht sie herüber. Überspringen geht, später steht es in den Einstellungen. Das Aussehen kommt vorher als Bild.

**Drei Wege. Bei den ersten beiden erkennt NyuOS selbst, was da ist:**

1. **Alte Festplatte anstecken,** per SATA, M.2 oder USB. NyuOS findet die Windows-Platte und zeigt die Konten darauf. Es liest nur und schreibt nie auf sie. Ist BitLocker an, fragt es nach dem Wiederherstellungsschlüssel, oder man schaltet BitLocker vorher unter Windows aus. Der Schlüssel wird nicht gespeichert.
2. **Der alte Rechner läuft noch:** per LAN oder WLAN, nur im eigenen Netz, ohne Internet und ohne Konto. Auf dem alten Rechner läuft ein kleiner Helfer. Den gibt der neue Rechner selbst her, über den Browser im Heimnetz oder auf einem USB-Stick. Beide zeigen denselben Code, erst nach dem Vergleichen geht es verschlüsselt los. Reißt die Verbindung ab, geht es an derselben Stelle weiter.
3. **Fliegender Wechsel auf demselben Rechner (Wunsch vom 29.12.2026):** Ein kleines Programm läuft unter Windows und richtet alles ein. Es prüft zuerst, ob der PC und die benutzten Programme mit NyuOS gehen, und sagt das vorher. Dann macht es Platz auf der Platte oder nimmt eine zweite, legt NyuOS daneben und startet neu. Die Daten kommen von der Windows-Seite herüber. Windows bleibt startbar, beim Einschalten lässt sich wählen. Erst wenn alles da ist und der Benutzer es ausdrücklich will, verschwindet Windows und gibt den Platz frei.
   - Vorher Pflicht: genug freier Platz, Netzteil, Wiederherstellungsschlüssel von BitLocker notiert, BitLocker für die Umstellung angehalten, Sicherung angeboten.
   - Bricht etwas ab, auch durch Stromausfall, startet weiter Windows. Der Starteintrag wird deshalb erst ganz am Schluss gesetzt.
   - Secure Boot: NyuOS braucht dafür eine anerkannte Signatur. Bis dahin sagt das Programm, was im BIOS umzustellen ist, und umgeht nichts.

- **Auswahl:** Vor dem Kopieren steht da, was mitkommt, wie viel es ist und wie lange es dauert. Alles ist angehakt, abwählen geht. Passt es nicht auf die neue Platte, steht das vorher da.
- **Sicher:** Am alten Rechner ändert sich nichts. Jede Datei wird nach dem Kopieren verglichen, am Ende steht eine Liste, was fehlt und warum.
- **Kommt mit:** eigene Ordner samt Datum, Fotos und Musik, Hintergrundbild, Sprache, Tastatur, Lesezeichen, WLAN, Schriften mit passender Lizenz, Spielstände, installierte Spiele, soweit der Launcher den Ordner wiedererkennt.
- **Programme:** Fertig installierte Programme lassen sich nicht zuverlässig herüberkopieren. NyuOS macht eine Liste, und NyuPack installiert neu, was hier läuft. Was nicht geht, steht vorher da.
- **Kennwörter und WLAN-Schlüssel** sind unter Windows an das alte Konto gebunden. Über den laufenden Rechner kann der Helfer einen Teil davon holen, von der ausgebauten Platte meist nicht. Bei Browsern hilft deren eigener Abgleich oder ein Export durch den Benutzer.
- **Dateien, die nur in OneDrive oder iCloud liegen,** sind auf der Platte bloß Platzhalter. NyuOS zählt sie auf, statt leere Dateien zu kopieren.
- **Vom Mac:** derselbe Ablauf. Übers Netz mit einem Helfer für macOS, das ist der bessere Weg. Von der Platte braucht es APFS, bei FileVault auch dessen Schlüssel. Bei Macs mit Apple-Chip oder T2 geht nur das Netz, dort ist der Speicher fest an das Gerät gebunden.
- **Von Linux:** übers Netz mit einem Helfer oder von der Platte. Dafür liest NyuOS ext4, später Btrfs, verschlüsselte Platten (LUKS) mit dem Kennwort.
- **Vom Chromebook:** Dort läuft kein eigenes Programm, darum übernimmt der Browser: Seite im Heimnetz öffnen, Ordner auswählen, hochladen. USB-Stick und Google Drive gehen auch. Die Platte selbst ist fest verschlüsselt und lässt sich nicht auslesen. Lesezeichen und Kennwörter kommen über einen Export aus Chrome.
- **Von einem anderen NyuOS:** alles, auch Einstellungen, Programme und Kennwörter.
- **Confirmed again by Mini on 2 January 2027:** files, settings and installed programs from Windows, to make the change easy. Most programs are installed anew, with their settings brought along, because copying a program folder alone rarely works
- **Übersicht vor dem Start:** Eine Tabelle zeigt, was von welchem System von selbst mitkommt, was neu geladen wird und wo es nur Ersatz gibt. Entwurf `umzug.png` in NyuOS-Design.
- **Name des PCs bei der Einrichtung (Mini, 29.12.2026):** „Wie soll dein PC heißen?“ mit einem Eingabefeld und Vorschlägen. Ein angeklickter Vorschlag fliegt ins Feld und lässt sich dort ändern. Entwurf `pc-name-ausprobieren.html` in NyuOS-Design, genau so gebaut am 30.12.2026.
- **Eigene Adresse je Rechner (Mini, 29.12.2026):** Beim Einrichten und beim Umzug ist ein PC nie einfach `nyuos.local`, sonst stören sich mehrere gleichzeitig. Jeder bekommt von selbst einen zufälligen Namen wie `roter-fuchs.local`, vorher fragt NyuOS im Netz nach, ob ihn schon jemand hat. Darunter steht die IP-Adresse als Ausweg. Sobald der PC einen Namen hat, gilt der, bei doppeltem Namen mit einer Zahl dahinter.
- **Reihenfolge:** 1) übers Netz von Windows, 2) Windows-Platte lesen (NTFS aus 8.2c, danach BitLocker), 3) übers Netz vom Mac, 4) fliegender Wechsel, 5) Linux und Chromebook, dazu der Umzug zwischen zwei NyuOS, 6) APFS nur, wenn es jemand wirklich braucht. Voraussetzung ist die Einrichtung auf echten PCs. Der Helfer für Windows lässt sich schon früher bauen und testen.
- **Derselbe Helfer** für Weg 2 und 3: ein Programm, das Daten sammelt, den PC prüft und auf Wunsch gleich installiert.

### Standardprogramme bei der Einrichtung

Die Einrichtung fragt auch, womit man arbeiten möchte: Browser, Datei-Explorer, E-Mail, Notizen, Passwörter, Musik und Video, Büro. Gewähltes wird gleich mitinstalliert und als Standard eingetragen, damit man das später nicht nachholen muss.

- Zur Wahl stehen die Programme der UwUSuite, wo es dort eines gibt, und die meistgenutzten Open-Source-Programme.
- Alle stehen gleichberechtigt in einer Liste, mit einem Satz, was sie ausmacht. Bei den eigenen steht dabei, dass sie von uns sind. Auch hier ist nichts vorausgewählt, und jede Frage lässt sich überspringen.
- Installiert wird nur aus den offiziellen Quellen der Anbieter, mit Prüfung der Signatur oder Prüfsumme. Ohne Netz merkt sich die Einrichtung die Auswahl und holt sie später nach.
- Ausnahme beim Mailprogramm: Unser eigenes ist ab Werk dabei, solange man kein anderes wählt (Abschnitt 12).
- **Microsoft Office** steht mit zur Wahl (entschieden am 24.12.2026). NyuOS lädt dann das Installationsprogramm direkt von Microsoft. Wir liefern keine Dateien mit und hosten keine, den Lizenzbedingungen stimmt der Benutzer selbst zu, aktiviert wird mit der eigenen Lizenz. Vor der Veröffentlichung die Bedingungen von Microsoft dazu prüfen. Voraussetzung ist, dass Installation und Programme wie unter Windows laufen (10.4).
- Ändern geht jederzeit in den Einstellungen. Kein Programm trägt sich selbst als Standard ein, und es gibt keine Erinnerungen oder Werbung für unsere Programme.
- Braucht Netzwerk und Installer, also frühestens nach Etappe 6. Die genaue Liste kommt dann, mit Blick darauf, was unter NyuOS wirklich läuft.

### Microsoft Office (Wunsch vom 24.12.2026, am 25.12.2026 bekräftigt)

Muss laufen, und zwar alle Programme: Word, Excel, PowerPoint, Outlook, OneNote und Access, dazu Teams und OneDrive. Jeder Schritt wird mit den echten Programmen in der VM geprüft.

1. **Installieren:** Das offizielle Installationsprogramm von Microsoft (Click-to-Run) lädt, entpackt und richtet seinen Dienst ein. Edge kommt über dieselben Server. Was dessen Installer braucht, hilft also auch hier.
2. **Starten:** Word öffnet ein leeres Dokument, danach Excel und PowerPoint. OLE-Verbunddateien, AVX, Direct2D 1.0 und Absätze in DirectWrite sind gebaut (30.12.2026), `msi.dll` und `msiexec` auch, geprüft mit eigenen Paketen. Bei MSI fehlen Unterschriftsprüfung, Patches, VBScript/JScript, .NET- und WinSxS-Teile, benutzte Dateien beim Neustart ersetzen, das Aufräumen nach einem Stromausfall und ein Test mit fremden Paketen. Sonst fehlen vor allem COM über Prozessgrenzen, Typbibliotheken und Direct2D 1.1 mit DXGI.
3. **Arbeiten:** Dateien öffnen und speichern, kopieren zwischen den Programmen, eingebettete Objekte, Makros, Rechtschreibung, Drucken.
4. **Anmelden und aktivieren:** mit dem eigenen Konto und der eigenen Lizenz. Dazu gehören die Anmeldefenster von Microsoft (WebView2). Umgangen wird dabei nichts.
5. **Rest:** Outlook mit Konten und Suche, OneNote, Access, Teams und OneDrive.

### NyuPack, die Paketverwaltung (Wunsch vom 23.12.2026)

`nyupack` ist ein Befehl wie `winget`, mit dem man Programme sucht, installiert, aktualisiert und entfernt. Dieselbe Technik steckt hinter der Auswahl bei der Einrichtung.

- **Eigenes Werkzeug, vorhandene Liste:** Die Beschreibungen in `microsoft/winget-pkgs` stehen unter der MIT-Lizenz und nennen je Programm Adresse, Prüfsumme und stille Installation. Wir lesen dasselbe Format. Geprüft werden muss noch, ob wir Microsofts fertigen Index abrufen dürfen oder selbst einen aus dem Repo bauen.
- `winget` selbst ist auch MIT, kommt aber als MSIX-Paket und braucht WinRT und COM. Das lohnt sich erst, wenn NyuOS beides hat.
- Bekannte Befehle wie `winget install` verstehen wir als Kurzform. Der eigene Name ist NyuPack (entschieden am 25.12.2026). Der Befehl heißt `nyupack`, kurz `npk`, zum Beispiel `npk install vlc`. Beide tun dasselbe. Eigene Paketdateien enden auf `.nyupkg`, denn `.npk` benutzt schon MikroTik für seine Router.
- Installiert wird nur, was zur Prüfsumme passt, und nur aus HTTPS-Quellen. Programme, die unter NyuOS nicht laufen, sind so gekennzeichnet.
- `nyupack upgrade` tut dasselbe wie die Seite „Updates“, siehe „Updates für System, Treiber und Programme“ in Abschnitt 12.
- Braucht TLS und die Installer aus Etappe 6.

### Restlos entfernen und Programmübersicht (Wunsch vom 23.12.2026)

**Mitschreiben:** Läuft eine Installation, hält NyuOS fest, was sie anlegt oder ändert: Dateien und Ordner, Einträge in der Registrierung, Verknüpfungen, Autostart, Dienste, Standardprogramme, Regeln der Firewall. Beim Entfernen kann das alles mit weg.

- Der Kernel schreibt mit, denn jeder Zugriff läuft durch ihn. Es zählt die ganze Kette: das Installationsprogramm, alles, was es startet, und Dienste, die für es arbeiten. Ein Vergleich vorher/nachher ist nicht nötig und würde Fremdes mit erfassen.
- Am Ende lassen sich alle üblichen Arten installieren:
  - NSIS und Inno Setup sind gewöhnliche Programme und sagen vorher nicht, was sie tun. Sie bekommen nach der Abfrage volle Administratorrechte.
  - MSI-Pakete enthalten Tabellen mit Dateien, Registry-Einträgen und Diensten. Die lassen sich vorher anzeigen, eigene Aktionen darin können aber trotzdem alles.
  - MSIX-Pakete geben im Manifest an, was sie brauchen. NyuOS prüft die Unterschrift, zeigt die Angaben in der Abfrage und erlaubt nur das. Dateien und Registry bekommt jedes Paket für sich. Pakete, die dort volle Rechte verlangen (`runFullTrust`), behandelt die Abfrage wie klassische Programme.
- Mitgeschrieben wird bei jedem Installer, nicht nur bei den erkannten Arten (Mini, 26.12.2026). Wie das geht, steht unter „Ohne Erkennung am Namen“.
- Das Programm schreibt später weiter, etwa Einstellungen in `AppData`. Neue Orte merkt sich NyuOS deshalb auch im Betrieb, aber nur den Ort, nie den Inhalt.
- Das Protokoll liegt nur auf diesem Rechner, Programme können es weder lesen noch ändern.
- **Entfernen:** Erst läuft das Deinstallationsprogramm des Herstellers, danach zeigt NyuOS, was übrig ist. „Alles entfernen“ nimmt auch Einstellungen und Daten mit, sonst bleiben sie. Selbst angelegte Dokumente stehen einzeln da und sind nie vorausgewählt.
- Was mehrere Programme benutzen (Laufzeiten, gemeinsame Bibliotheken), bleibt, bis das letzte weg ist. Vorhandene Dateien, die eine Installation nur geändert hat, werden nicht gelöscht, der alte Stand wird gesichert und lässt sich zurückholen.
- **Stand 24.12.2026:** Der Kernel schreibt mit (`kernel/src/trace.rs`). Je Installation gibt es `C:\Windows\Installationen\NNNN` mit `Spur.txt` und den alten Ständen, hinein kommt nur das System. Erkannt werden NSIS, Inno Setup und WiX am Manifest oder an ihren Abschnitten, sonst am Namen. Die Registry ist dabei, denn sie besteht aus Dateien. Startet später ein installiertes Programm, kommen nur noch neue Orte dazu. `run.py` behält Installiertes beim Neubau.
- Offen beim Mitschreiben: Dienste und Firewall-Regeln tragen `services.exe` und der Kernel ein, die gehören noch zu keiner Spur. Geänderte Rechte, Merkmale und Zeiten stehen nicht darin. Startet der Installer am Ende das Programm, zählt es bis zu seinem Ende als Teil der Installation. Spuren ohne Einträge bleiben liegen. Mehr als 100.000 Einträge merkt sich der Kernel nicht.
**Ohne Erkennung am Namen (Vorschlag vom 26.12.2026, Teil von R1):** Heute beginnt eine Spur nur, wenn NyuOS den Installer an Bauart oder Name erkennt. Das entfällt als Bedingung.

- Jedes Programm, das nicht zu NyuOS gehört, bekommt ab dem ersten Start eine Spur, samt allem, was es startet. Darin steht, was es außerhalb seines eigenen Ordners anlegt, ändert oder löscht.
- Den alten Stand hebt NyuOS nur bei Dateien des Systems, Dateien anderer Programme und der Registry auf. Bei Dokumenten merkt es sich nur den Ort, sonst läge jedes gespeicherte Dokument doppelt da.
- Zu einem eigenen Eintrag in der Liste wird, was einen Uninstall-Eintrag, einen Dienst oder eine Verknüpfung im Startmenü anlegt oder Programme unter `C:\Programme` oder `AppData` ablegt. Installiert ein Launcher wie Steam ein Spiel, bekommt das Spiel so einen eigenen Eintrag und hängt nicht an Steam.
- Werkzeuge von NyuOS wie `cmd` oder `regsvr32` zählen zu dem, der sie gestartet hat. Startet sie der Benutzer selbst, gehört das Ergebnis zu keinem Programm.
- **Portable Programme** stehen ab dem ersten Start unter „Portabel“, mit ihrer Datei oder ihrem Ordner und allem, was sie woanders anlegen. Hat ein Packprogramm oder Browser sie abgelegt, wechselt der Ordner beim ersten Start von dessen Spur in ihre. In einem Sammelordner wie „Downloads“ zählt nur die Datei selbst.
- **Falsch zugeordnet:** Jede Spur lässt sich einem anderen Programm oder keinem zuordnen, auch mehrere zusammen. NyuOS merkt sich das für den ganzen Ordner. Was zu keinem gehört, wird nie mit entfernt. Die ursprüngliche Aufzeichnung bleibt stehen, die Änderung kommt als eigene Zeile dazu und lässt sich zurücknehmen.
- Vor dem Bau zu messen: was das Mitschreiben bei jedem Programm kostet, vor allem beim Übersetzen und bei Browsern mit vielen kleinen Dateien. Ordner mit sehr vielen neuen Dateien bekommen eine Zeile für den ganzen Ordner, sonst reichen die 100.000 Einträge nicht.

- Was schon vor dem Mitschreiben da war, findet eine Suche nach Resten wie in UwUSweep. Solche Funde sind als Vermutung gekennzeichnet.

**Übersicht:** Eine Seite für alle Programme, die `appwiz.cpl` und UwUSweep vereint: Name, Hersteller, Version, Datum, wirklicher Platzbedarf mit allen Daten, zuletzt benutzt, und je Programm die Liste seiner Spuren. Von dort aus entfernen, reparieren, aktualisieren. `appwiz.cpl` öffnet dieselbe Seite. Entwurf vom 26.12.2026: `uebergabe/entwuerfe/programme.png`, freigegeben von Mini am selben Tag.

- Die Seite „Programme“ steht in den Einstellungen. Aktualisieren kommt erst mit der Paketverwaltung dazu und steht auf der Seite „Updates“ (X1), Reparieren gibt es nur, wenn das Programm es selbst anbietet.
- Vor dem Entfernen steht da, was wegkommt und was bleibt. Zur Wahl stehen „Nur das Programm“ und „Alles entfernen“.
- Eine geänderte Datei bekommt ihren alten Stand nur zurück, wenn sie seitdem kein anderer geändert hat. Dafür muss das Mitschreiben auch den Stand nach der Installation kennen, das fehlt noch.
- Scheitert das Deinstallationsprogramm oder fehlt es, fragt NyuOS, ob es allein nach der Aufzeichnung entfernen soll.
- Reste schon entfernter Programme liegen hier. Allgemeinen Datenmüll räumt „Speicherplatz“ auf und verweist für Reste nur hierher.
- Jedes Programm steht mit seinem eigenen Logo da (Mini, 26.12.2026), überall, wo es auf dieser Seite vorkommt. NyuOS liest es zur Laufzeit aus dem installierten Programm: zuerst `DisplayIcon` aus dem Uninstall-Eintrag, dann das Symbol der Verknüpfung im Startmenü, dann das der größten exe im Programmordner. Eine Kopie liegt bei der Spur, damit auch Reste entfernter Programme ihr Logo behalten. Die Kachel mit dem Anfangsbuchstaben kommt nur, wenn es keines gibt.
- Fremde Logos kommen nie ins Repo, auch nicht in Entwürfen. `programme.png` zeigt deshalb die Kacheln. Liegt beim Zeichnen ein Ordner `logos` daneben, nimmt `programme.html` die echten.
- Die Ansicht eines Programms mit Balken und „Was … angelegt hat“ bleibt genau wie im Entwurf (Mini, 26.12.2026).

Das Mitschreiben kommt zusammen mit den Installern in Etappe 6, denn nachträglich lässt es sich für schon Installiertes nicht nachholen. Die Übersicht folgt direkt vor der Paketverwaltung (R1 und R2).

Eine gespeicherte Einstellungsdatei (Abschnitt 1) kann bei der Installation geladen werden und übernimmt dann die eigene Auswahl.

## 16. Grundsystem (Etappe 2)

### Bausteine in dieser Reihenfolge

| Nr. | Baustein | Fertig, wenn |
|---|---|---|
| 2.1 ✓ | Fehlerbehandlung | absichtliche Abstürze werden erkannt und verständlich gemeldet |
| 2.2 ✓ | Speicherverwaltung | Speicher wird vergeben und zurückgegeben, UEFI-Abbildung ist entfernt |
| 2.3 ✓ | Zeitgeber, Interrupts, Tastatur | Uhr geht richtig, Wecken nach Zeit und Tastendruck klappt |
| 2.4 ✓ | Threads und Scheduler | Threads teilen sich die CPU gerecht, Wichtiges kommt pünktlich dran |
| 2.5 ✓ | Objekte, Handles, Prozesse, Systemaufrufe | ein eigenes Programm läuft mit eingeschränkten Rechten |
| 2.6 ✓ | Datenträger und Dateisystem | ein Programm liest eine Datei |

**Etappe 2 ist fertig,** wenn zwei Testprogramme gleichzeitig laufen, eines eine Datei liest, das andere absichtlich abstürzt und das System weiterläuft.

### Tempo von Grund auf

- Daten und Speichervorräte pro CPU-Kern, damit Kerne selten aufeinander warten.
- Ein- und Ausgabe intern immer asynchron, viele Aufträge auf einmal möglich.
- Wenig Kopieren zwischen SSD, Kernel und Programm.
- Große Speicherseiten (2 MB), wo es passt.
- Aktives Fenster und Audio haben Vorrang.
- Messpunkte im Kernel. Optimiert wird nur, was gemessen wurde.

Vergleich mit Windows immer in gleicher VM mit gleichen Tests: 10.000 kleine Dateien öffnen, 1.000 Prozesse starten, Audio-Verzögerung.

### Schnell auch auf älteren Laptops (Mini, 31.12.2026)

Viele ärgert, dass ihr PC mit 4 bis 8 GB Arbeitsspeicher träge ist und schon das Öffnen eines Ordners dauert. NyuOS soll darauf flüssig bleiben.

- **Weniger drauf:** Jeder entfernt, was er nicht will (drei Stufen in Abschnitt 15). Das geht erst mit NyuPack. Weggelassenes läuft auch nicht im Hintergrund und lädt sich nicht von selbst nach.
- **Das reicht allein nicht:** Auch was bleibt, muss sparsam sein. Gemessen werden in der VM mit 4 und 8 GB: belegter Arbeitsspeicher nach dem Anmelden, Zeit bis zum Schreibtisch, Zeit bis „Dateien“ offen ist und einen Ordner mit 10.000 Dateien zeigt.
- **Erste Messung (31.12.2026, `probe.py`-VM ohne Netz, auf Minis schnellem PC mit WHPX):** Mit 4 GB sind nach dem Start 3.998 MiB frei, mit 8 GB 8.082 MiB, belegt also rund 100 MiB. Der Schreibtisch steht nach 2,8 und 2,9 s ab dem Einschalten der VM, ein Ordner mit 10.000 Dateien nach 1,0 s. Ohne Anmeldung, ohne Programme von anderen und ohne Browser. Für einen alten Laptop sagt das noch nichts, denn Prozessor und SSD sind hier viel schneller.
- Dieselben Messungen laufen mit Windows 11 in gleicher VM. Erst mit diesen Zahlen sagen wir nach außen, dass NyuOS schneller ist. Danach auf einem echten älteren Laptop.

### KI nur, wo sie wirklich hilft (Mini, 31.12.2026)

- Eine Funktion bekommt nur dann KI, wenn sie damit spürbar besser wird. Geht es mit einer einfachen Regel genauso gut, bleibt es bei der Regel.
- KI drängt sich nicht auf: keine eigene Taste, kein Knopf in jedem Programm, keine Aufforderung. NyuOS geht auch ganz ohne.
- Sie rechnet möglichst auf dem eigenen PC. Geht etwas ins Internet, fragt NyuOS vorher und sagt, was wohin geht.
- Jede KI-Funktion lässt sich einzeln abschalten. Modelle werden nur geladen, wenn jemand die Funktion benutzen will.

### Sicherheit geht vor Tempo

**Regel: Keine Optimierung darf eine Schutzgrenze aufweichen.** Im Zweifel gewinnt die Sicherheit.

| Optimierung | Risiko | Absicherung |
|---|---|---|
| Wenig Kopieren | Programm ändert Daten, während der Kernel sie prüft | Aufträge und Parameter werden einmal kopiert, dann geprüft und benutzt. Nur reine Nutzdaten bleiben unkopiert |
| Viele Aufträge auf einmal | Rechteprüfung wird übersprungen | jeder Auftrag wird einzeln geprüft |
| Speicher schnell wiederverwenden | Reste fremder Daten sichtbar | Seiten werden vor der Weitergabe an ein anderes Programm geleert, möglichst auf Vorrat |
| Bibliotheken gemeinsam nutzen | ein Programm verändert sie für alle | gemeinsam nur lesbar, Änderungen in eigener Kopie |
| Große Seiten | Rechte gelten nur grob | nur dort, wo der ganze Bereich dieselben Rechte hat |
| Treiber im Kernel | Fehler betrifft alles | nur Grafik und SSD, Gerätezugriff per IOMMU begrenzt |
| Kurzer Weg beim Dateiöffnen | Virenscanner fehlt | feste Schnittstelle für Scanner, Ergebnis wird gemerkt, bis sich die Datei ändert |

Grundschutz von Anfang an:

- Speicher ist nie zugleich beschreibbar und ausführbar (W^X).
- Schutzseite unter jedem Kernel-Stapel.
- Zufällige Kernel-Adressen (KASLR), CPU-Schutz gegen Zugriffe auf Programmspeicher (SMEP, SMAP) und gegen Spectre/Meltdown, spätestens mit Baustein 2.5.
- `unsafe` in Rust nur in kleinen, begründeten Abschnitten.
- Zu jedem Schutz gehört ein automatischer Test, der ihn absichtlich verletzt.

### Stand der Speicherverwaltung (2.2)

- Physischer Speicher in Blöcken von 4 KiB bis 2 MiB, bei der Vergabe immer geleert, Buchführung getrennt vom vergebenen Speicher.
- Eigene Seitentabellen, freier Speicher über 2-MiB-Seiten eingeblendet. Kernel-Code hat keinen zweiten, beschreibbaren Zugang mehr.
- Kernel-Heap für kleine Stücke, einzelne Anforderungen bis 2 MiB.

Bewusst noch offen: Vorräte pro CPU-Kern (mit mehreren Kernen), vorab geleerte Seiten, Heap-Anforderungen über 2 MiB, der Speicher des Startprogramms wird noch nicht zurückgewonnen.

### Zeit (2.3)

| Thema | Windows | Linux | NyuOS |
|---|---|---|---|
| Hardware-Uhr | Ortszeit | meist UTC | **Ortszeit** wie Windows, später umstellbar. Nennt die Firmware eine Zeitzone, gilt die |
| Interne Zählung | 100-ns-Schritte seit 1601 | Sekunden und Nanosekunden seit 1970 | **wie Windows**, für Linux-Programme umgerechnet |
| Takt | standardmäßig 64-mal pro Sekunde, bei Bedarf feiner | je nach Einstellung 100- bis 1000-mal, im Leerlauf ohne Takt | **kein fester Takt**, geweckt wird genau zum nächsten Ereignis |
| Zeitzonen | eigene Liste in der Registry | IANA-Datenbank | **IANA**, für Windows-Programme auf deren Namen übersetzt |

- Zwei getrennte Uhren: eine gleichmäßige für Dauer und Warten, eine korrigierbare für Datum und Uhrzeit.
- Intern gilt immer UTC. Ortszeit und Sommerzeit entstehen erst bei der Anzeige.
- **Zeitzonen:** 56 zur Auswahl (`nt::zone`), mit IANA-Namen und dem Namen für Windows-Programme, voreingestellt ist Berlin. Verglichen mit der IANA-Datenbank stimmen alle von 2026 bis 2036. Zeitangaben auf FAT32 sind Ortszeit, wie bei anderen Systemen.
- **Zeitabgleich** (`clock.rs` im Kernel, `ntp.rs` in `netz`): voreingestellt die vier Server der PTB, dazu NTP Pool, Cloudflare oder bis zu vier eigene. Gefragt wird alle sechs Stunden. Es gilt, worin sich die Mehrheit einig ist, ein einzelner falscher Server stellt also nichts. Unter einer halben Sekunde holt die Uhr sanft auf und läuft nie rückwärts, darüber springt sie.
- **Stellen dürfen die Uhr nur die Einstellungen,** denn an ihr hängt später, ob Zertifikate gelten. Programme bekommen bei `SetSystemTime` und Verwandten den Fehler 1314.
- Vom Startmedium aus bleibt die Hardware-Uhr des PCs unangetastet.
- **Gesichert mit NTS** (RFC 8915, Kiste `nts`): Kann ein Server es, sind seine Antworten unterschrieben, und dann zählen nur noch die. Die Schlüssel dafür holt `zeitabgleich.exe` über TLS 1.3, in einem Container, der nur ins Internet darf. So liest der Kernel weder TLS noch fremde Zertifikate, und das Programm kann ihm nur Schlüssel geben, nicht die Uhr stellen. Geprüft mit allen vier Servern der PTB und Cloudflare.
- Geht die Uhr so falsch, dass kein Zertifikat gilt, ist die ungesicherte Zeit nur ein Vorschlag: Mit ihr werden die Zertifikate noch einmal geprüft.
- **Wer NTS nur blockiert, stellt die Uhr nicht:** Ging es mit den eingestellten Servern schon einmal gesichert, verstellen Antworten ohne Unterschrift sie nach dem Start zusammen höchstens um fünf Minuten, nach dem ersten gesicherten Abgleich um zwei Sekunden. Vor die letzte gesicherte Zeit stellen sie sie nie, auch nicht beim Abgleich von Hand. Beides steht in `Uhr.txt` und gilt auch nach einem Neustart. War die Batterie des PCs leer, darf einfaches NTP sie nach vorn stellen. Der Administrator stellt frei. Die Regel ist `ntp::Trust`.
- Grenze: Ging es noch nie gesichert, gilt das einfache NTP, wie bei Windows.
- Offen: In den Einstellungen steht noch nicht, ob der letzte Abgleich gesichert war, nur der Befehl `zeit` sagt es.
- Windows-Programme, die einen feineren Takt anfordern, bekommen ihn nur für sich.
- Steht der ACPI-Zeitgeber still, gilt der Takt, den die CPU selbst nennt.
- Stellt jemand die Uhr oder die Zeitzone, erfahren es alle Programme (`WM_TIMECHANGE`).
- Offen: Zonen mit Sonderregeln (Israel und ein paar Inseln), Wartezeiten bis zu einer festen Uhrzeit springen beim Stellen nicht mit, eigener Bereich beim NTP Pool (den verlangt er von Herstellern), gleichmäßige Zeit auf CPUs mit schwankendem Taktzähler.

### Threads (2.4)

- **Prioritäten wie bei Windows:** 32 Stufen, 1 bis 15 für normale Arbeit, ab 16 für Echtzeit wie Audio. Windows-Programme bekommen so das gewohnte Verhalten.
- **Gerecht:** Gleich wichtige Threads wechseln sich alle 10 ms ab. Wer länger als 300 ms übergangen wird, kommt trotzdem dran, außer Echtzeit läuft.
- **Keine Prioritätsumkehr:** Wer eine Sperre hält, erbt die Priorität des wichtigsten Wartenden, mindestens aber 15. Sonst könnte ein rechnendes Programm das Dateisystem für alle ausbremsen: Nach jedem Warten auf den Datenträger käme der Halter erst nach 300 ms wieder dran.
- **Sicher:** Jeder Stapel hat darunter einen Schutzbereich. Wer mit einer gehaltenen Kernel-Sperre schlafen will, löst sofort einen Fehler aus, statt das System einzufrieren.
- **Tests:** Ein Lauf mit simulierter Zeit prüft die Pünktlichkeit auf 50 µs, unabhängig vom Takt des Hosts.
- Offen: schnelle und sparsame Kerne unterscheiden.

### Programme und Prozesse (2.5)

- **Format:** Eigene Programme sind echte PE-Dateien wie eine Windows-`.exe`, noch ohne Bibliotheken. Der Lader prüft jeden Wert aus der Datei, lädt an zufällige Adressen und ist die Grundlage für Etappe 3.
- **Trennung:** Jeder Prozess hat einen eigenen Adressraum. Stürzt ein Programm ab, endet nur sein Prozess.
- **Systemaufrufe:** Namen, Parameter und Fehlercodes wie bei NT. Die Nummern sind eigene, denn auch bei Windows ändern sie sich von Version zu Version und gehören allein der `ntdll`.
- **Handles:** Programme sehen nur Nummern, nie Kernel-Adressen. Rechte hängen am Handle, eine Kopie kann nie mehr dürfen als das Original.
- **Token:** Jeder Prozess hat eine Identität und Privilegien. Vom Benutzer gestartete Programme haben keine Privilegien. Echtzeit-Prioritäten brauchen eines.
- **Kein beschreibbarer und zugleich ausführbarer Speicher.** Verlangt ein Programm ausdrücklich beides, schaltet der Kernel die Seite beim Schreiben und beim Ausführen um (`paging::turn`), sie ist also immer nur eins davon. Mit der Regel „kein neuer Code“ geht das nicht. Offen: Ein Befehl, der in seine eigene Seite schreibt, scheitert.
- **Reserve:** 8 MiB bleiben immer dem Kernel, damit ein speicherhungriges Programm das System nicht zum Absturz bringt.
- **CPU-Schutz:** zufällige Kernel-Adressen, SMEP, SMAP, UMIP. Gegen Meltdown getrennte Seitentabellen auf betroffenen CPUs, gegen Spectre v2 IBRS und IBPB, gegen MDS das Leeren der CPU-Puffer.
- **Tests:** Ein Angriffsprogramm versucht jeden verbotenen Zugriff, erschöpft Speicher, Handles und Threads und ruft den Kernel mit zufälligen Werten auf. Das läuft auf einer modernen und einer alten CPU.
- **Ungetestet auf echter Hardware:** QEMU bildet Meltdown, Spectre und MDS nicht nach. Die Tests zeigen nur, dass die Umgehungen nichts kaputt machen, nicht dass sie wirken.
- **Gerechtigkeit:** Ein Programm kann Shell und andere Programme weder mit vielen Threads noch mit Dauerausgaben aussperren. Hunderte rechnende Threads mit hoher Priorität bremsen das System aber noch stark, dafür braucht es später eine Aufteilung der CPU nach Prozessen.
- **CPUs ohne UMIP** (vor etwa 2017) verraten Programmen die Lage des Kernels im Speicher. Die zufälligen Adressen helfen dort nicht, die übrigen Schutzgrenzen gelten weiter.
- Offen: Zugriffslisten (mit dem eigenen Dateisystem) und benannte Objekte, Prozesse aus Programmen heraus starten (mit Etappe 3), mitwachsende Stapel, `PAGE_NOACCESS` und `PAGE_GUARD`, AVX-512, Speicherobergrenze pro Prozess, Speculative Store Bypass auf AMD vor Zen 2, Branch History Injection, Ausnahmebehandlung im Programm.

### Datenträger und Dateisystem (2.6)

- **FAT32:** Anfangs nur lesend, seit dem 22.12.2026 auch schreibend, siehe unten. Reicht für den Anfang, und Testdateien lassen sich von jedem System aus hineinlegen. Das Dateisystem mit Rechten, Änderungsprotokoll und Schutz bei Stromausfall wird getrennt geplant (Entscheidung vom 21.12.2026). Es wird Btrfs, siehe „Btrfs als Dateisystem“.
- **Treiber:** VirtIO, also nur für virtuelle Maschinen. Mehrere Threads lesen gleichzeitig, jeder schläft bis zum Interrupt. Dateiinhalt wird auf dem Weg ins Programm nur einmal kopiert.
- **Zugriff wie bei NT:** `NtCreateFile`, `NtOpenFile`, `NtReadFile` und die zugehörigen Abfragen, Pfade wie `\??\C:\Ordner\Datei`. Groß- und Kleinschreibung ist egal.
- **Programme** liegen jetzt als Dateien unter `C:\Programme`.
- **Misstrauen gegen den Inhalt:** Jede Nummer vom Datenträger wird geprüft, jede Kette hat eine Obergrenze. Ein beschädigter Datenträger führt zu Fehlermeldungen, nie zum Absturz.
- **Tests:** zufällig verfälschte Abbilder, Lesefehler vom Gerät, Abbruch mitten im Lesen, das Angriffsprogramm mit falschen Pfaden und Zeigern. Einmal von Hand geprüft: Apples `fsck_msdos` findet keine Fehler in unserem Abbild, und wir lesen einen von macOS beschriebenen Datenträger.
- **Rechte:** FAT32 kennt keine. Bis zum eigenen Dateisystem darf jedes Programm alles auf Laufwerk C lesen.
- Offen: eigenes Dateisystem, NVMe- und SATA-Treiber für echte PCs, Partitionen, Verzeichnisse aus Programmen heraus auflisten, asynchrones Lesen, Dateien über 2 MiB als Programm, exklusives Öffnen, Dateitabelle lesen ohne andere aufzuhalten, Gerätezugriffe per IOMMU begrenzen.

### Btrfs als Dateisystem (Entscheidung vom 26.12.2026, Schritte 8.2b und 8.2c)

Minis Wunsch: weniger Platz und ein besserer Umgang mit Dateien, trotzdem verträglich mit NTFS. NyuOS nimmt dafür den offenen Aufbau von [Btrfs](https://btrfs.readthedocs.io/en/latest/dev/On-disk-format.html) auf dem Datenträger und schreibt den Treiber dazu selbst in Rust, ohne fremde Crates. Wo in diesem Plan „das eigene Dateisystem“ steht, ist das gemeint.

- **Warum nicht etwas anderes:** Microsoft legt den Aufbau von ReFS nicht offen. Die Lizenz von ZFS verträgt sich nicht mit der GPL. bcachefs gilt erst seit 2026 nicht mehr als Experiment. Ein ganz eigener Aufbau ließe sich mit keinem fremden Werkzeug prüfen oder retten.
- **Platz:** Kompression mit Zstd ab Werk, auf schneller Stufe. Was sich nicht verkleinern lässt, bleibt, wie es ist. Fedora maß an einem installierten System rund 40 % Ersparnis, bei Fotos, Videos und den meisten Spielen ist kaum etwas zu holen. Kopien auf demselben Laufwerk teilen sich den Platz, bis sich eine ändert.
- **Schutz:** Geändertes kommt an eine neue Stelle, erst danach zeigt der Kopf des Dateisystems darauf. Prüfsummen melden beschädigte Dateien. Reparieren lassen sie sich nur, wenn es eine zweite Kopie gibt.
- **Schnappschüsse** tragen später den Rückweg bei Updates (8.3) und alte Stände von Dateien. Was davon zu sehen ist, kommt vorher als Bild.
- **Für Windows-Programme wie NTFS:** Rechte, alternative Datenströme, harte und symbolische Links, Abzweigungen, Datei-Nummern und Namen ohne Rücksicht auf Groß und Klein. Abgelegt wird das möglichst so wie bei [WinBtrfs](https://github.com/maharmstone/btrfs) (LGPL-3.0), damit Windows mit diesem Treiber dieselben Rechte sieht. Das Verhalten wird mit echtem Windows verglichen.
- **Änderungsprotokoll:** Btrfs hat keines wie NTFS. NyuOS führt es selbst, als gewöhnliche geschützte Datei, damit der Aufbau für andere lesbar bleibt. Suche (Abschnitt 13) und Fotos (P3) bauen darauf.
- **Andere Systeme:** Linux liest solche Laufwerke von Haus aus, Windows nur mit Zusatztreiber. USB-Sticks bleiben deshalb bei FAT32 oder exFAT, die Startpartition bei FAT32, weil UEFI es verlangt.
- **NTFS:** Vorhandene Laufwerke werden erst gelesen, später auch beschrieben. Umwandeln ohne Datenverlust kommt mit dem Werkzeug „Datenträger“ (Abschnitt 17). Dass es an Ort und Stelle geht, zeigt [Ntfs2btrfs](https://github.com/maharmstone/ntfs2btrfs).
- **Verbünde für die Server-Ausgaben:** Spiegeln ja. RAID 5 und 6 gelten bei Btrfs selbst als unsicher und werden nicht angeboten.

**Reihenfolge:** lesen, dann schreiben ohne Kompression, dann Zstd, geteilte Kopien und Schnappschüsse, dann das Änderungsprotokoll. Erst danach zieht `C:` um, zuerst in der VM.

**Tests, bevor echte Daten darauf liegen:** zufällige Änderungen gegen ein Modell, Stromausfall nach jedem einzelnen Schreibvorgang, verfälschte Abbilder, randvoller Datenträger. Nach jedem Lauf prüft `btrfs check` unter Linux das Abbild, und Linux muss jede Datei mit demselben Inhalt lesen.

### Prüfung des ganzen Kerns vor Etappe 3 (21.12.2026)

Drei unabhängige Durchsichten von Speicher, Threads, Hardware, Systemaufrufen, PE-Lader und Dateisystem. Kein Weg aus einem Programm in den Kernel gefunden. Alle Fehler sind behoben, bis auf die unten genannten Punkte.

- **Rechnen ohne Überlauf:** Der Kernel hält bei jedem Zahlenüberlauf an, statt mit falschen Werten weiterzumachen.
- **Speicher:** Leere Seitentabellen kommen zurück, abgebrochenes Belegen hinterlässt nichts, auch eine unsortierte oder überlappende Speicherkarte der Firmware stört nicht mehr.
- **Fehlermeldungen:** erscheinen immer zuerst auf der seriellen Schnittstelle, danach läuft nichts mehr weiter.
- **Hardware:** mehrere I/O-APICs, unerwartete Interrupts, stehender Zeitgeber, falsche Prüfsummen der Firmware.
- **Fehlercodes unter „Mehr anzeigen“ (Wunsch vom 30.12.2026):** Meldungen der eigenen Programme sagen vorne nur, was los ist. Der Code steht aufklappbar darunter und lässt sich kopieren. **Gebaut:** `gui::trouble` in „Dateien“, Systemmonitor, Einstellungen und Admin Center. Neue Meldungen mit Code nehmen das auch. Offen: Fehler im Kernel (Fragekarten).
- **Kurze Auswahl und Haken wie mit dem Stift:** Auswahlfelder haben höchstens 12 Zeichen je Wahl (gebaut: Speicher, Taskleiste, Bildschirm, Netzwerk, Netzwerkadapter, KI-Agenten, Anmelden, Editor). Den Haken gibt es überall in derselben Form (`gui::tick`, `sign::CHECK`). Er schreibt sich beim Anklicken: in Kästchen von `user32`, in Listen, beim Aufräumen, in den Eigenschaften und bei der Firewall (`gui::write_tick`).
- **Näher an Windows:** genauere Fehlercodes und Rechte, `Sleep(0)`, `__fastfail`, Programme ohne Relokationen.
- **Tests:** Für fast jede behobene Lücke gibt es einen Test, der ohne die Korrektur nachweislich fehlschlägt. Der Zufallstest verlangt, dass jeder Aufruf auch oft genug gelingt, sonst prüft er nur die Eingangskontrolle. Grenzen hängen möglichst an Zählern statt an der Uhr.
- **Offen: `fenster` verlor zweimal das Tippen (1.1.2027).** Von „fenster“ kamen nur ein oder zwei Buchstaben an, danach nichts mehr. Das war in zwei von fünf Läufen so, in den 32 danach nie, auch nicht mit demselben Stand. Die Ursache ist nicht gefunden. Passiert es wieder, liegen im Ordner des Tests Aufnahmen (`haengt-1.png` bis `haengt-3.png`), die zeigen, ob die Tasten ganz tot sind.
- **`zufall-alt` wackelt nicht mehr (31.12.2026):** Vorher meldeten zwei von zehn Läufen verlorenen Speicher. Verloren war nichts: Die Leiste holte sich zwei Symbole (32 Seiten), dazu kamen gemerkte Blöcke vom Datenträger und Zeigerbilder, alles mit fester Grenze. Der Test wirft diese Bilder jetzt vor dem Zählen weg und zählt die gemerkten Blöcke als frei, seine Grenzen sind dieselben. Danach 12 von 12 grün. **Offen:** In den meisten Läufen werden mittendrin einmal rund 88 Seiten frei, wohl das Bild eines Fensters, das schmaler wird. So viel könnte dort ein echter Verlust verdecken.
- **Ohne eigenen Test:** die streng gerechte Reihenfolge am Datenträger, der AMD-Schutz über `lfence`, alles, was echte Hardware braucht.
- Offen: Schutzmerkmale der Firmware-Seiten bis zum Wechsel der Seitentabellen, Rücksprungpuffer auf alten AMD-CPUs, Thread-Wechsel nach den strengen Regeln von Rust, `MEM_WRITE_WATCH`. Mit Etappe 3: TLS-Verzeichnis, angehaltene Threads. `KUSER_SHARED_DATA` ist seit dem 29.12.2026 da (`memory/shared.rs`): Go und andere lesen dort die Zeit, ohne den Kernel zu fragen. Mit mehreren CPU-Kernen: TLB auf allen Kernen leeren.

### Fremde Windows-Programme (Etappe 3, 22.12.2026)

`lz4.exe` (MinGW) und `cli-64.exe` (Microsofts Compiler) laufen unverändert.

- **Aufteilung:** Der Kernel lädt nur das Programm und die `ntdll`. Alle weiteren Bibliotheken lädt die `ntdll` im Programm selbst. Eine bösartige DLL kann so nur dem Programm schaden, das sie lädt.
- **Bibliotheken:** `ntdll`, `kernel32` und `msvcrt`, geschrieben in Rust unter `os/windows/`. Lizenz wie der Kernel, GPLv2 oder später.
- **Ausnahmen:** `__try`, `__except` und `__finally` funktionieren. Der Kernel reicht Fehler an das Programm weiter, die `ntdll` sucht den zuständigen Behandler.
- **Texte:** Die Zeichentabelle für alte Programme ist UTF-8.
- **Konsole:** Das gestartete Programm bekommt die Eingaben, Strg+C beendet es, Strg+Z beendet die Eingabe. Fensterprogramme laufen wie bei Windows nebenher, die Konsole wartet nicht auf sie. Der Bildschirm scrollt.
- **Tests:** Ein eigenes Windows-Programm prüft Speicher, Threads, Sperren, Ausnahmen, Dateien und die C-Bibliothek. Dazu kommen 54 beschädigte Bibliotheken. 17 absichtlich eingebaute Fehler werden alle bemerkt.
- Offen: Prozesse aus Programmen starten, Zeitzonen, 32-Bit-Programme

### Windows-Fenster (Etappe 4, 22.12.2026)

`fenster.exe`, mit den Windows-Headern von llvm-mingw übersetzt, öffnet ein Fenster und lässt sich mit Maus und Tastatur bedienen.

- **Aufteilung:** Der Kernel verwaltet nur die äußeren Fenster, den Zeiger, die Taskleiste und wer Eingaben bekommt. Klassen, Kindfenster, Steuerelemente und das Zeichnen liegen in `user32` und `gdi32` im Programm. Jedes Programm malt sein eigenes Bild, der Kernel setzt die Bilder zusammen.
- **Schutz:** Ein Programm kann nur Nachrichten an sich selbst schicken und nur eigene Fenster ändern. Fremde Fenster, Tasten und Bilder sieht es nicht. Das ist strenger als bei Windows, Programme zur Fernsteuerung anderer Fenster gehen damit nicht. `GetAsyncKeyState` meldet nur Tasten, die gedrückt wurden, während ein eigenes Fenster aktiv war. Nach vorn holen darf sich ein Programm einmal beim Start und solange es schon vorn ist, sonst erscheint es hinter dem aktiven Fenster. Die Maus festhalten darf nur das aktive Programm, und nur bis zum nächsten Klick woandershin. Höchstens 64 Fenster je Programm.
- **Ausnahme für dasselbe Programm:** Läuft eine Programmdatei schon, darf ein weiterer Start davon ihr Fenster finden, ihm Daten schicken (`WM_COPYDATA`, höchstens 256 KiB, der Kernel kopiert sie) und ihm das eigene Recht überlassen, nach vorn zu kommen. Es darf außerdem den anderen Prozess ansehen (Nummer, Startzeit, Rechte), aber nicht beenden, nicht seinen Speicher lesen und nicht erfahren, wo dieser liegt. „Dasselbe“ heißt: dieselbe, seit dem Start unveränderte Datei und genau dieselben Rechte. Der Kernel prüft das, der Name zählt nicht. Alle anderen Nachrichten, Tasten und Bilder bleiben gesperrt. Restrisiko: Wer ein Programm starten darf, kann über diesen Weg auch dem laufenden sagen, welche Datei es öffnen soll. Notepad++ braucht das, um Dateien als Reiter im laufenden Fenster zu öffnen, und prüft den Absender selbst noch einmal.
- **Eingaben:** PS/2-Maus samt Rad, dazu die genaue Zeigerstelle in VMs. USB siehe „ISO und USB“.
- **Aussehen:** eigene Titelleiste, Knöpfe, Kästchen und Eingabefelder nach dem Design der UwUSuite, Schriften UwU Sans und UwU Console.
- **Steuerelemente:** Knöpfe, Kästchen, Auswahlknöpfe, Gruppen, Texte, Eingabefelder mit einer oder mehreren Zeilen, Meldungsfenster.
- **Aussehen:** Hintergrund ist „Ring hell“ (`os/grafik/src/wallpaper.rs`), beim Start einmal gerechnet. Die Taskleiste schwebt und lässt nur den Hintergrund durchscheinen, keine Fenster. Programme stehen mittig als Symbole, der Name erscheint unter dem Zeiger. Das Symbol schickt `user32` mit `NyuSetWindowIcon`, ohne eigenes steht dort der Anfangsbuchstabe. Die Fensterknöpfe sind reine Zeichen ohne Fläche: Verkleinern gelb, Vergrößern grün, Schließen rot, in Fenstern dahinter grau. Offen: weitere Hintergründe und ihre Auswahl, gemalte Bilder mit Nyu, Netz und Lautstärke in der Leiste, die Lage der Leiste an allen vier Rändern (6.1).
- **Schreibtisch zuerst:** Nach dem Start ist kein Fenster offen. Die Konsole öffnet man im Startmenü, und sie lässt sich schließen. Was darin läuft, läuft dann weiter. Stürzt ein Programm ab oder startet es nicht, sagt das eine Karte unten rechts (`kernel/src/desktop/notice.rs`). Sie zeichnet der Kernel, nimmt niemandem die Tastatur weg und ist von Programmen nicht nachzumachen. Höchstens vier warten.
- **Anordnen:** Windows-Taste mit Pfeil links oder rechts füllt eine Hälfte, hoch vergrößert, runter stellt wieder her oder verkleinert. Allein gedrückt öffnet sie das Startmenü beim Loslassen.
- **Startmenü:** Der Startknopf links in der Taskleiste und die Windows-Taste öffnen eine Liste mit der Konsole und allen Fensterprogrammen aus `C:\Programme` und den Ordnern darin, ohne bloße Hilfsprogramme. Tippen sucht nach Name und Datei, Pfeile, Eingabe, Esc und Mausrad gehen auch. Namen und Symbole kommen aus den Programmdateien (`kernel/src/resource.rs`), nur PNG-Symbole nicht. Die Programme laufen mit Benutzerrechten.
- **Ausschalten und Neustart:** Unten im Startmenü und in der Konsole (`kernel/src/power.rs`). Erst werden alle Fenster gebeten zuzugehen. Bleibt eines offen, wartet der PC, und eine Karte bietet an, trotzdem auszuschalten oder abzubrechen. Dann enden die Programme, der Datenträger wird fertig geschrieben, und der PC geht über ACPI aus. Offen: Programme erfahren mit `WM_CLOSE` nur vom Schließen, nicht mit `WM_QUERYENDSESSION` vom Ausschalten. Auf einem echten PC noch nicht ausprobiert.
- **Tests:** `fenster.exe pruefen` testet beide Bibliotheken mit den echten Strukturen von Windows. Zwei Läufe bedienen das Programm von außen mit Maus und Tastatur, einmal mit genauer Zeigerstelle und einmal wie eine PS/2-Maus. Der Kernel bedient zusätzlich Fenster in zufälliger Reihenfolge und vergleicht jedes Bild mit einem frisch gezeichneten.
- **Programme beim Ausschalten:** Jedes wird einmal gefragt (`WM_QUERYENDSESSION`). Sagt es Ja, bekommt es `WM_ENDSESSION` und endet. Sagt es Nein, bleibt es offen, und die Karte erscheint. Kennt es die Frage nicht, bekommt es anders als bei Windows ein gewöhnliches `WM_CLOSE`, damit nichts Ungespeichertes verloren geht.
- **Dateizuordnungen:** Sie stehen wie bei Windows in der Registry, `HKCU\Software\Classes` geht `HKCR` vor (`os/windows/assoc`). `ShellExecute`, `FindExecutable` und `AssocQueryString` benutzen sie, auch für Ordner und Adressen. Mit Administratorrechten zählt nur, was das System vorgibt. In der Konsole öffnet der Name einer Datei ihr Programm, das macht `oeffnen.exe`. Im normalen Abbild gehören Textdateien zu Notepad++, Archive und Ordner zu 7-Zip (`associations` in `run.py`). **„Öffnen mit“** (`SHOpenWithDialog`, Verb `openas`, `shell32/src/with.rs`) erscheint, wenn es für eine Datei noch kein Programm gibt. Zur Wahl steht, was unter `Classes\Applications` steht, und jede andere `.exe`. Mit dem Häkchen gilt die Wahl für alle Dateien dieser Art, sie steht dann in `HKCU`. Ändern und zurücksetzen lässt sie sich in den Einstellungen unter „Standardprogramme“. Offen: eigene Symbole je Dateiart, Programme für Adressen wählen.
- **Meldungen bei geänderten Ordnern:** Der Kernel sammelt sie je Beobachter (`kernel/src/fat/watch.rs`, zwei eigene Aufrufe) und meldet nur, was der Beobachter auch auflisten dürfte. Bei zu vielen sagt er, dass das Programm neu auflisten muss. Darauf bauen `FindFirstChangeNotification` und `ReadDirectoryChangesW` auf, mit Ereignis, Rückruf oder wartend. Dafür gibt es jetzt auch `QueueUserAPC` und unterbrechbares Warten. Grenzen: höchstens 63 Ordner je Programm mit `ReadDirectoryChangesW`, keine Verbindung mit Completion Ports.
- **Selbst gezeichnete Titelleisten:** Antwortet ein Programm auf `WM_NCCALCSIZE`, dass sein Inhalt bis an die obere Kante geht, oder nimmt es `WS_CAPTION` weg, verschwindet unser Rahmen (`user32/src/frame.rs`). Was es mit `WM_NCHITTEST` zu Titelleiste, Rand oder Knopf erklärt, verhält sich auch so, mit Doppelklick und passendem Zeiger. Ziehen lässt der Kernel nur das eigene Fenster, und nur solange der Benutzer die Taste darüber hält (`NyuDragWindow`). Grenzen: Es gibt nur unseren Rahmen oder gar keinen, `SC_MOVE` wartet nicht auf das Ende des Ziehens, mit den Pfeiltasten geht es nicht, und Kindfenster fragt niemand. Ganz über die Taskleiste reicht auch so kein Fenster.
- **Skalierung (23.12.2026):** Programme, Fensterverwaltung und Maus rechnen immer in denselben Punkten, erst `gdi32` und der Kernel zeichnen mit der echten Auflösung (`grafik/src/scale.rs`). So sind auch alte Programme scharf. Stufen: 100, 125, 150, 175, 200, 250 und 300 %. Den Vorschlag macht der Kernel aus Auflösung und Breite des Bildschirms, ändern lässt er sich in den Einstellungen unter „Darstellung“, ohne Neustart.
- Grenzen: Bilder, die ein Programm selbst Punkt für Punkt rechnet, werden vergrößert. Bei krummen Stufen sind feine Linien mal einen, mal zwei Punkte breit.

### Schreiben und Rechte (22.12.2026)

- **Schreiben auf FAT32:** Anlegen, Ändern, Umbenennen, Ersetzen und Löschen, mit den Regeln von NT: Freigabemodi, Löschen erst beim letzten Schließen, Ersetzen in einem Schritt.
- **Stromausfall:** Neues wird erst fertig geschrieben und dann eingetragen, Altes erst ausgetragen und dann freigegeben. Schlimmstenfalls bleibt Platz belegt, nie gehört ein Cluster zwei Dateien. Ein Änderungsprotokoll kommt erst mit dem eigenen Dateisystem. **1 January 2027:** a power failure in the middle of a rename used to leave two names on one file, and replacing one later destroyed the other. Mounting now finishes the rename (`finish_move` in `fat/tree.rs`).
- **Keine alten Daten:** Wird eine Datei größer, ist das Neue mit Nullen gefüllt.
- **Echte Rechte (Entscheidung vom 22.12.2026):** Benutzer, Gruppen und Zugriffslisten im Format von NT. FAT32 kennt keine, sie stehen deshalb in `C:\Windows\Rechte.1` und `.2`, abwechselnd und mit Prüfsumme. Kein Programm kommt an diese Dateien, auch nicht als Administrator.
- **Voreinstellung:** Alles gehört dem System, Benutzer dürfen lesen und ausführen. Nur `C:\Benutzer\Nutzer` gehört dem Benutzer, andere sehen nicht hinein. Programme laufen ohne Administratorrechte, `admin NAME` in der Shell startet eines mit ihnen, für Benutzer ohne eigene Administratorrechte erst nach der Abfrage.
- **Grenze:** Wer den Datenträger in einen anderen PC steckt, kommt an alles heran. Das löst erst die Verschlüsselung.
- **Tests:** Zufällige Änderungen gegen ein Modell, Stromausfall nach jedem einzelnen Sektor, hartes Beenden von Programmen mitten im Schreiben. `run.py` prüft danach das Abbild mit einem eigenen Leser. 26 absichtlich eingebaute Fehler werden alle gefunden.

### Menüs, Listen, Dialoge (22.12.2026)

- Menüleisten, Kontextmenüs, Listen, Auswahlfelder, Bildlaufleisten, Dialoge aus Vorlagen und Symbole aus Programmdateien. Alles liegt in `user32`, der Kernel kennt nur eine zusätzliche Fensterart für Menüs: Sie wird nie aktiv und braucht ein Fenster, dem sie gehört.
- Text in der Zwischenablage gilt für alle Programme (`clipboard.rs` im Kernel, höchstens 4 Mio. Zeichen). Lesen und ändern darf ihn nur das Programm, dessen Fenster vorn ist. Andere Formate bleiben im eigenen Programm.

### Registry und geteilte Objekte (22.12.2026)

7-Zip läuft unverändert: Es packt und entpackt, auch verschlüsselt, und die Dateien sind danach bitgleich.

- **Registry:** Ein Schlüssel ist ein Ordner, ein Wert eine Datei darin. `HKEY_CURRENT_USER` liegt in `C:\Benutzer\Nutzer\Registry`, `HKEY_LOCAL_MACHINE` in `C:\Windows\Registry`. Damit gelten die Rechte des Dateisystems. Ein Wert wird immer in einem Schritt ersetzt.
  - Seit dem 26.12.2026 öffnet und erzeugt der Kernel Schlüssel selbst (`NtOpenKey`, `NtOpenKeyEx`, `NtCreateKey`, Namen wie `\REGISTRY\MACHINE\Software`). Die Sandbox der Browser lenkt genau diese Aufrufe um. Werte und Listen liest und schreibt `ntdll` (`keys.rs`), `advapi32` baut darauf auf. Die Antworten sind mit 102 Messungen gegen echtes Windows verglichen.
  - Bekannte Grenzen: Ein Schlüssel-Handle von einem anderen Programm gibt keine zusätzlichen Leserechte, geprüft wird das eigene Token. `NtNotifyChangeKey` und `NtRenameKey` fehlen, `\Registry` und `\Registry\User` selbst lassen sich nicht öffnen, Rechte beim Anlegen werden abgelehnt, und in `ntdll` gibt es keine Umleitung auf `WOW6432Node`.
- **Geteilte Objekte:** Ereignisse, Semaphoren und Mutexe können Namen haben. Was ein Programm mit Administratorrechten benennt, dürfen nur solche öffnen.
- **Mutexe:** Endet der Besitzer, erfährt es der nächste. **Threads** lassen sich angehalten anlegen und später anhalten (`SuspendThread`). Der Kernel hält sie erst auf dem Weg zurück ins Programm an, sie behalten also nie eine seiner Sperren.
- **Zufall** für Programme kommt vom Kernel.
- **Eigene Programme ausprobieren:** Alles aus `os/eigene` landet unter `C:\Programme`. Der Ordner liegt nicht im Repo.
- Offen: die Register eines angehaltenen Threads lesen und ändern (`GetThreadContext`).

### Steuerelemente und Dateimanager (22.12.2026)

PuTTY zeigt seinen Einstellungsdialog und verbindet sich mit einem echten Server (von Mini am 24.12.2026 geprüft, bis zum Anmelden), und der Dateimanager von 7-Zip öffnet Ordner und Archive, entpackt, kopiert, benennt um und löscht. Beide sind unverändert.

- **`comctl32`:** Baum, Liste mit Spalten, Werkzeug-, Sammel- und Statusleiste, Karteireiter, Fortschritt, Drehfeld, Auswahlfeld mit Bildern, Bilderlisten, Eigenschaftsseiten. `InitCommonControlsEx` sagt nein, wenn etwas ganz fehlt.
- **`comdlg32`:** Datei öffnen und speichern, Farbe, Schrift. **`shell32`:** bekannte Ordner, Symbole und Dateitypen, Ordner auswählen, Dateien bewegen. Den Papierkorb hat jeder Benutzer für sich (`windows/papierkorb`), im selben Aufbau wie bei Windows.
- **Tastenbelegung:** Kernel und `user32` benutzen dieselbe Tabelle (`nt/src/keyboard.rs`), deutsch.
- **Nach vorn kommen:** Ein Programm, das sein vorderes Fenster selbst schließt, darf bis zur nächsten Eingabe noch eines nach vorn holen. Sonst darf das nur der Benutzer.
- Die Bindungen an `user32` und `gdi32` für diese Bibliotheken stehen im Crate `windows/gui`.
- **Kopfzeile** (`SysHeader32`, `header.rs`): ein eigenes Fenster, allein oder über einer Liste. Titel, Breiten und Reihenfolge stehen nur dort. Umsortieren mit der Maus geht, wenn das Programm es erlaubt.
- **Stile:** `SetWindowLong` meldet sie dem Fenster vorher und nachher (`WM_STYLECHANGING`, `WM_STYLECHANGED`).
- **Kalender und Datumsfeld** (`calendar.rs`, `date.rs`): ein oder mehrere Tage, Kalenderwochen, fette Tage, Grenzen, eigene Datumsbilder, Uhrzeit mit Pfeilen, Felder mit eigenen Texten (`DTS_APPCANPARSE`). Ist Platz, zeigt der Kalender mehrere Monate, und über den Titel geht es zu Jahr, Jahrzehnt und Jahrhundert.
- **IP-Adresse und Tastenkürzel** (`entries.rs`).
- **Assistenten** (`sheet.rs`): mit und ohne Kopf, Seiten dürfen sich überspringen oder auf eine andere verweisen.
- **Ziehen** (`drag.rs`): Baum und Liste melden, dass jemand zieht, mehrere ausgewählte Zeilen bleiben dabei ausgewählt. Unter der Maus hängt eine Karte mit Namen und Symbol, Bilder vom Programm bleiben, wie sie sind. Winkel zum Aufklappen und Sortieren sind überall derselbe glatte (`grafik::chevron`).
- **Nachgezogen am 24.12.2026:** Symbole und Kästchen im Baum, Ziehen mit der rechten Taste, Pager (`pager.rs`), kleine Filme (`film.rs`), verschiebbare Leisten (`rebar.rs`) und Eigenschaftsseiten ohne Warten (`PSH_MODELESS`). Eigene Prüfung im Modus `bausteine`.
- **Stichprobe am echten Windows (24.12.2026):** Baum und Pager gegen Fassung 6 gemessen. Angeglichen: Platz für Symbole und Zustandsbilder, Zeilenhöhe bei großen Symbolen, die Leertaste schaltet beim Drücken um, Stellen hinter dem Ende übergeht der Pager. `TVM_GETITEMSTATE` beachtet bei uns die Maske, wie beschrieben und in Fassung 5. Fassung 6 übergeht sie.
- **Symbole aus Dateien:** `shell32` und `user32` teilen sich den Leser (`user32/src/extract.rs`). Rückgaben für fehlende Dateien, die Stelle -1 und Stellen hinter dem letzten Symbol sind am echten Windows gemessen.
- Offen: die Shell als COM-Objekte.

### Prozesse starten und Speicher teilen (22.12.2026)

7-Zip packt, prüft und entpackt aus dem Dateimanager heraus. Er startet dafür `7zG.exe` und reicht ihm die Dateiliste über gemeinsamen Speicher.

- **Neuer Prozess:** Er bekommt immer das Token dessen, der ihn startet, nie mehr. „Als Administrator“ lehnt `ShellExecute` ab, das geht nur an der Eingabezeile.
- **Vererben:** Ein Handle geht nur mit, wenn es selbst vererbbar ist und der Start es verlangt.
- **Unbekannte Wünsche** beim Start (Debuggen, fremder Elternprozess) lehnt der Kernel ab, statt sie zu übergehen.
- **Strg+C** beendet alle Konsolenprogramme der Eingabezeile, auch die von einem Programm gestarteten. Wer `SetConsoleCtrlHandler` oder `signal` benutzt, wird stattdessen gefragt.
- **Nach vorn kommen:** Wer es darf, gibt das Recht an ein gestartetes Programm weiter, es vermehrt sich dabei nicht.
- **Gemeinsamer Speicher** ist nie ausführbar. Eine Ansicht erlaubt nie mehr als das Handle, mit dem sie entstand, auch nicht nachträglich über `VirtualProtect`.
- **Abgebildete Dateien** liest der Kernel ganz ein und schreibt Geändertes beim Ausblenden, bei `FlushViewOfFile` und am Ende des Programms zurück. Bis dahin sehen `ReadFile` und eine zweite Abbildung derselben Datei die Änderung nicht, unter Windows schon.
- `SEC_IMAGE` legt ein Programm zum Ansehen in den Speicher, nur lesbar und nie ausführbar.
- Offen: Dateien mit ihrem zugehörigen Programm öffnen.

### Pipes (23.12.2026)

Programme können die Ein- und Ausgabe anderer Programme umleiten und sich über benannte Pipes unterhalten.

- **Im Kernel** (`pipe.rs`): Pipes ohne Namen über einen eigenen Aufruf, benannte unter `\\.\pipe\` mit den Aufrufen von Windows. Je Richtung ein Puffer von höchstens 64 KiB, als Folge von Bytes oder mit Grenzen zwischen den Nachrichten.
- **Ende:** Schließt eine Seite oder endet ihr Programm, wacht die andere auf und erfährt es. Was schon geschrieben ist, kommt noch an.
- **Rechte:** Ohne eigene Angaben gelten die des Erstellers. An die Pipe eines Administrators kommt ein gewöhnliches Programm nicht heran, und es kann ihren Namen auch nicht mitbenutzen. Wer am anderen Ende sitzt, darf sich nicht als der Client ausgeben (`ImpersonateNamedPipeClient` lehnt ab).
- **Vererben:** Beim Start lässt sich genau angeben, welche Handles das neue Programm bekommt (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`). Jedes genannte muss vererbbar sein.
- **`msvcrt`:** `_pipe`, dazu verbinden `_dup2` und `_close` die ersten drei Nummern mit der Ein- und Ausgabe von Windows.
- Pipes und Dateien gehen auch im Hintergrund (`FILE_FLAG_OVERLAPPED`), gemeldet per Event, Port oder Rückruf (`ReadFileEx`/`WriteFileEx`). Dateien sind dabei sofort fertig.
- Grenzen: Auf das Pipe- oder Datei-Handle selbst kann man nicht warten, Ordner melden sich an keinem Port, und eine Nachricht hat höchstens 65532 Bytes.

### RichEdit (23.12.2026)

Textfelder mit Schriften, Farben und Absätzen (`riched20`, auch unter den Namen `riched32` und `msftedit`), Klassen `RichEdit20W`, `RichEdit20A`, `RICHEDIT50W` und `RICHEDIT`.

- **Kann:** Schrift, Größe, Farbe, Markierung, hoch und tief, Ausrichtung, Einzüge, Tabulatoren, Zeilenabstand, Aufzählungen und Nummern, Zoom, Verweise erkennen, geschützten Text, Suchen, Rückgängig in vielen Schritten.
- **RTF** lesen und schreiben, auch über die Zwischenablage. Der Leser ruft sich nie selbst auf, verschachtelt höchstens 500 Ebenen und begrenzt jede Zahl. Unbekanntes überspringt er. Geprüft mit abgeschnittenen und zufällig zerstörten Dateien.
- **Meldungen** an das Programm gehen hinaus, ohne dass Daten gesperrt sind. Das Programm darf das Feld dabei auch zerstören.
- Kennwortfelder geben nichts an die Zwischenablage.
- **Bilder** stehen wie ein Zeichen im Text (`picture.rs`): PNG, JPEG, Bitmaps und Metadateien (WMF und EMF, auch gezeichnete, `metafile.rs`). Beim Speichern gehen die Daten unverändert zurück. Was sich nicht lesen lässt, behält seinen Platz und seine Daten. Aus der Zwischenablage lassen sich Bitmaps einfügen. Ein Klick wählt ein Bild aus, an den Ziehpunkten ändert sich die Größe.
- **Tabellen:** Jede Zeile ist ein Absatz, jede Zelle bricht für sich um. Ränder, Flächen, Ausrichtung und verbundene Zellen kommen aus RTF oder von `EM_INSERTTABLE`. Tab wechselt die Zelle und legt am Ende eine Zeile an, Löschen lässt Zellen stehen. In einer Zelle gibt es nur Zeilen, keine Absätze mit eigener Ausrichtung. Tabellen in Tabellen werden Text mit Tabulatoren.
- **Seiten drucken** (`print.rs`): `EM_FORMATRANGE` und `EM_DISPLAYBAND` zeichnen in jede Zeichenfläche und teilen nie eine Tabellenzeile. Echte Drucker kommen mit 6.10.
- **Textmodell als COM-Objekt** (`tom.rs`): `ITextDocument`, Bereiche, Auswahl, Schrift und Absatz. **Eingebettete Objekte** (`IRichEditOle`, `ole.rs`) und das **Feld ohne Fenster** (`ITextServices`, `services.rs`) für Programme, die ihre Oberfläche selbst zeichnen.
- **Ziehen und Ablegen** (`drag.rs`, `ole32/src/drag.rs`): Auswahl mit der Maus verschieben, mit Strg kopieren, auch in andere Felder desselben Programms. Verschieben ist ein einziger Schritt beim Rückgängigmachen. Zwischen verschiedenen Programmen geht es bisher nur mit Dateien, siehe Abschnitt 11.
- **Eigene Wortregeln** des Programms (`EM_SETWORDBREAKPROC`, `words.rs`).
- **Verglichen mit echtem Windows**, nur von außen: gleiche Nachrichten an beide Felder, dann Text, Auswahl, Aussehen und Rückgaben gegenübergestellt.
- **Bewusst anders:** Der Rand neben dem Text ist 3 bis 4 Punkte breit statt höchstens 1, wegen der runden Ecken. Umschalt+Tab geht in Tabellen zurück. Groß- und Kleinschreibung ändern lässt sich rückgängig machen.
- Offen: Objekte aus RTF (`\object`) bleiben ein Bild, bis es mit 6.6 Programme gibt, die sie öffnen. Senkrechter Text und Direct2D werden abgelehnt.
- **Text von rechts nach links** (Hebräisch, Arabisch) fehlt im ganzen System, nicht nur hier. Dafür braucht es eine Schrift mit diesen Zeichen, die Reihenfolge nach Unicode und verbundene Buchstaben in `gdi32`. RichEdit merkt sich die Richtung eines Absatzes schon und speichert sie.

### Notepad++ (22.12.2026)

Notepad++ läuft unverändert, samt Erweiterungen: schreiben, suchen, speichern, öffnen, mehrere Reiter (mit der Maus umsortieren), Einstellungen.

- **Dateidialog als COM-Objekt** (`IFileOpenDialog`, `IFileSaveDialog`, `IShellItem`): derselbe Dialog wie bisher, mit Ereignissen und eigenen Kästchen, Knöpfen, Feldern und Texten. Auswahlfelder, Menüs und mehrere Dateien auf einmal fehlen. Andere COM-Klassen gibt es noch nicht.
- **Hooks** sehen nur Nachrichten des eigenen Programms. Tasten anderer Programme mitzulesen geht nicht.
- **Versteckte Fenster** bekommen erst beim Zeigen ein Bild. Dadurch darf ein Programm 512 Fenster haben, die Speichergrenze für sichtbare bleibt gleich.
- **Programme laden:** Der Kernel liest sie stückweise direkt in den Adressraum, die Größe ist nicht mehr auf 8 MiB begrenzt.
- **Neu:** `shlwapi`, Hinweisfenster, Schieberegler, PNG-Symbole mit eigenem Leser, `WM_PRINT`, INI-Dateien, Threadpool, dazu die älteren `RegisterWaitForSingleObject`, `QueueUserWorkItem` und Timer-Warteschlangen (`kernel32/src/oldpool.rs`). `RegNotifyChangeKeyValue` meldet Änderungen an der Registry, sobald der neue Wert zu lesen ist (`advapi32/src/notice.rs`). `sysmisc` steht für kleine Bibliotheken wie `version`, `uxtheme` und `wintrust`. Eine Unterschrift gilt dort nie als geprüft.
- **Fehlende Zeichen** der Schrift ersetzt `grafik` durch ähnliche oder zeichnet sie selbst (Pfeile, Dreiecke).
- **Geprüft:** Makros, Shortcut Mapper, Style Configurator. Eine Schriftart, die es hier nicht gibt, bleibt dort leer.
- **Dialoge**, die ein Programm selbst verschiebt, rückt `SetWindowPos` ganz ins Bild, wenn sie hineinpassen.
- **`SysLink`** (Text mit Verweisen) meldet Klicks nur an das Programm und öffnet selbst nichts.
- **Große Dateien:** Eingeblendete Dateien (`MapViewOfFile`) belegen beim Öffnen keinen Speicher. Der Kernel holt sie beim ersten Zugriff in Stücken von 64 KiB und nimmt lange unbenutzte Stücke wieder weg, wenn weniger als ein Viertel des Speichers frei ist. Geändertes schreibt er vorher zurück. So darf eine Datei größer sein als der Speicher, höchstens 4 GiB wegen FAT32. Ist ein Stück nicht lesbar, bekommt das Programm `STATUS_IN_PAGE_ERROR`, die anderen bleiben lesbar. Eine eingeblendete Datei lässt sich wie bei Windows nicht kürzen. Eine eigene Kopie (`FILE_MAP_COPY`) braucht weiter sofort den ganzen Speicher. Braucht ein anderes Programm Speicher, gibt nur der eigene Prozess Stücke her. Fehlende Stücke holt der Kernel nie, während er selbst eine Sperre hält, sonst könnte er auf sich selbst warten.
- **Durchscheinende Fenster:** `SetLayeredWindowAttributes` kennt Deckkraft und eine durchsichtige Farbe, auch der Rahmen und der Schatten werden blasser. Durch durchsichtige Stellen und kaum sichtbare Fenster (Deckkraft unter 32 von 255) klickt man hindurch. So kann kein unsichtbares Fenster Klicks abfangen, die einem anderen gelten. Was hinter einem Fenster zu sehen ist, erfährt das Programm nie. Mit `UpdateLayeredWindow` legt das Programm fertige Bilder mit Deckkraft je Punkt vor, etwa für runde Fenster und weiche Schatten (`user32/src/layered.rs`). Das geht nur ohne Titelleiste, denn unser Rahmen bleibt immer zu sehen. Offen: durchscheinende Kindfenster.
- **Zwischenablage:** Neben Text gehen auch Bilder, Dateilisten und Formate mit Namen (HTML, RTF) zwischen Programmen, zusammen bis 40 MiB. `user32` packt sie zu einem Paket, der Kernel bewahrt es nur auf. Beim Auspacken wird nichts geglaubt, was darin steht. Nachgeliefertes (`WM_RENDERFORMAT`) fragt der Besitzer schon beim Schließen ab, weil andere Programme ihn nicht erreichen. Offen: Metadateien und die Zwischenablage als COM-Objekt.
- **Verlauf der Zwischenablage (`clipboard.rs`, `desktop/popup.rs`):** Windows+V öffnet eine Liste mit Texten, Bildern und Dateien, Eingabetaste oder Klick fügt ein, Entf löscht. Was nach Kennwort, Schlüssel oder Token aussieht (`konten/geheim.rs`), steht verdeckt da und lässt sich einzeln zeigen, E-Mail-Adressen bleiben lesbar.
  - **Grenzen:** höchstens 25 Einträge und 16 MiB, nur im Arbeitsspeicher. Nach 5 Minuten ist ein Eintrag weg, einstellbar sind 1 Minute, 5 Minuten, 1 Stunde oder bis zum Abmelden. Danach wird der Speicher überschrieben. Beim Benutzerwechsel ist alles leer.
  - **Schutz:** Programme sehen den Verlauf nicht und erfahren nicht, dass die Liste offen ist. Was ein Kennwortspeicher wie bei Windows markiert (`ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory`), kommt gar nicht hinein. Kam beim Wählen ein anderes Programm nach vorn, wird nicht eingefügt.
  - **Einstellungen:** unter „Datenschutz & Sicherheit“, auch über `ms-settings:clipboard`. Der Kernel bekommt sie mit `NyuSetOption`.
- **Große Fragefenster** (`TaskDialogIndirect`, `comctl32/src/task.rs`): Überschrift, breite Knöpfe mit Erklärung, Auswahl, Kästchen, Fortschritt, Einzelheiten zum Aufklappen, Verweise und mehrere Seiten. Dazu das Schildchen für Administratorrechte (auch an gewöhnlichen Knöpfen, `BCM_SETSHIELD`) und die Farbe des Fortschritts bei Fehler und Pause. Das Schildchen ist nur ein Bild, Rechte vergibt es nicht.
- Offen: Drucken.

### ISO und USB (22.12.2026)

`python run.py --iso` baut `build/nyuos.iso` für echte PCs, zum Beispiel mit Ventoy. Direkt auf einen Stick geschrieben startet sie auch.

- **Laufwerk C: im Arbeitsspeicher:** Das Startprogramm lädt es, solange die Firmware noch hilft. Danach käme der Kernel nicht mehr an die ISO, denn Ventoy spielt sie nur der Firmware vor. Änderungen sind nach dem Ausschalten weg. Datenträger des PCs fasst NyuOS nicht an, es hat keinen Treiber dafür.
- **USB:** Controller nach xHCI (PCs ab etwa 2012), Verteiler, Tastaturen, Mäuse. Umstecken geht jederzeit. Beschreibungen der Geräte gelten als nicht vertrauenswürdig.
- **Voraussetzungen:** 64-Bit-UEFI, Secure Boot aus, mindestens 512 MiB frei.
- **Sehr feine Bildschirme** laufen in ihrer eigenen Auflösung, die Skalierung macht alles lesbar.
- **Auflösung:** Das Startprogramm nimmt die, die der Bildschirm als seine eigene nennt (EDID), sonst die größte bis 1920x1200.
- **Geprüft in QEMU:** verschiedene Controller, mit und ohne Interrupts, Verteiler hintereinander, 24 GiB Speicher, Umstecken.
- **Erster Start auf einem echten PC (22.12.2026):** Fenster, Maus, Tastatur und PuTTY liefen. Behoben sind seitdem falsche Auflösung, UTC statt Ortszeit, abgeschnittene Kästchen, ein Absturz von PuTTY ohne `winspool.drv` und fehlende Befehle der Eingabezeile.
- Offen: USB-Sticks und Festplatten lesen, damit Änderungen bleiben, ältere USB-Controller, Leuchten der Tastatur, Bluetooth.

### Mac mini 2014 als Testrechner (Wunsch vom 26.12.2026)

Ein Mac mini von Ende 2014 steht bereit. Er ergänzt den Referenz-PC bei Start, USB, Datenträgern und Installation, ersetzt ihn aber nicht. Alles hier ist nachgelesen, auf dem Gerät lief NyuOS noch nicht.

- **Heute:** Die ISO sollte vom Stick starten, mit Tastatur und Maus über USB. Die Laufwerke des Mac bleiben unberührt, Netz gibt es keines.
- **Fest installieren:** nach 8.2 und 8.3, vorher die Daten vom Mac sichern.

**Netzwerkkarte Broadcom BCM57766 (`14e4:1686`), Schritt 8.4:**

- Eigener kleiner Treiber neben `intel.rs`, mit [`tg3` aus Linux](https://github.com/torvalds/linux/blob/master/drivers/net/ethernet/broadcom/tg3.c) als Vorlage. Übernommener Code bleibt unter dessen Lizenz.
- Firmware vom Hersteller braucht die Karte dort nur zum Stromsparen (EEE). Ohne sie läuft sie auch, dann eben ohne EEE.
- QEMU bildet die Karte nicht nach. Geprüft wird deshalb auf dem Mac mini, verwandte Karten gelten bis zu einem eigenen Test als ungeprüft.
- **Fertig, wenn** der Mac mini per DHCP ins Netz kommt, eine große Datei fehlerfrei lädt und Kabel ziehen und wieder stecken übersteht.

**WLAN Broadcom BCM4360 (`14e4:43a0`), Schritt 8.6:**

- **Vorher schon:** ein USB-WLAN-Stick mit einem Chip, den 6.12b ohnehin unterstützt. Das ist der sichere Weg.
- **Nicht der Treiber `wl` von Broadcom:** Er ist geschlossen, wird nicht mehr gepflegt und hat [zwei bekannte Lücken, über die sich fremder Code per WLAN ausführen lassen könnte](https://code.ornl.gov/nix/nixpkgs/-/commit/bbb9770a558cd16e14c6daa9b616d3a945da1f94).
- **Offener Treiber:** `b43` in Linux [kann den Chip nicht](https://wireless.docs.kernel.org/en/latest/en/users/drivers/b43.html). Daran wird aber gearbeitet: [Ein Versuch auf genau diesem Chip](https://github.com/gonsolo/bcm4360-acphy) kam im Oktober 2026 auf etwa 20 bis 30 Mbit/s, für OpenWrt liegt [ein weiterer](https://github.com/openwrt/openwrt/pull/25788) zur Prüfung.
- **Vor dem Bau klären:** Beide sind aus dem zerlegten `wl` entstanden. NyuOS übernimmt nur Code mit sauberer Herkunft. Offen ist auch, ob wir die nötige Firmware mitliefern dürfen.
- **Zuerst ein Versuch:** neu nachsehen, wie weit die offenen Treiber sind, dann Netze suchen und sich mit WPA2 verbinden. Klappt das nicht sauber, bleibt es beim USB-Stick.
- **Fertig, wenn** WPA2 und WPA3 mit 2,4 und 5 GHz eine Stunde Dauerlast ohne Abbruch halten. AirDrop ist damit nicht versprochen.

### Flüssiges Zeichnen (23.12.2026)

Beim schnellen Ziehen hing das Fenster in der VM hinterher. Gemessen hatte das drei Ursachen, die größte zuerst:

- **QEMU ohne Hilfe der CPU:** `run.py` und `probe.py` ließen die CPU nachbilden. Jetzt rechnet die echte (WHPX, KVM oder HVF), sonst wie bisher. Die Tests bleiben bei der Nachbildung, weil sie bestimmte CPUs brauchen.
- **Schatten:** Er kostete etwa drei Viertel der Rechenzeit, jeder Punkt wurde einzeln ausgerechnet, auch verdeckte. Jetzt steht der Verlauf einmal je Fenster fest, und Verdecktes zeichnet niemand mehr. Dafür zerlegt `split` in `desktop/paint.rs` große Flächen nach den Fenstern davor. Auf den Bildschirm kommt weiter nur das fertige Bild.
- **Pause nach jedem Bild:** Die 8 ms zählen jetzt ab dem Anfang des Bilds statt ab dem Ende.

Das Aussehen ist Punkt für Punkt gleich, der Selbsttest vergleicht es mit der einfachen Rechnung.

Median aus drei Läufen in Millisekunden, vier Fenster offen:

| | 1280x800 vorher | nachher | 1920x1080 vorher | nachher |
|---|---|---|---|---|
| Bild zu Bild beim Ziehen | 26,9 | 8,1 | 30,6 | 8,1 |
| Maus bis Bildspeicher | 41,4 | 4,8 | 47,4 | 4,7 |
| Rechnen je Bild | 18,2 | 1,0 | 22,1 | 1,1 |
| Klick bis das Menü steht | 67,0 | 10,2 | 82,5 | 10,5 |
| Klick bis das Startmenü steht | 50,6 | 4,2 | 47,5 | 4,0 |

Ohne Hilfe der CPU sind es nachher rund 10 ms je Bild und 31 bis 44 ms für die Menüs.

Eine andere Grafikkarte der VM (`virtio-gpu`) hilft dabei nicht: Das Kopieren auf den Bildschirm dauert 0,1 ms, und im Fenster von QEMU kommen mit beiden Karten 60 Bilder je Sekunde an. Der Treiber lohnt sich dafür erst mit Vulkan, bringt aber wechselnde Auflösungen (siehe „Grafikkarte der VM“).

`python messen.py` misst das jederzeit nach und endet bei Rückschritten mit 1.

### Grafikkarte der VM (24.12.2026, erster Teil von 10.1)

Eigener Treiber für virtio-gpu in `kernel/src/virtio/gpu.rs`, nach der Virtual I/O Device Specification. Ohne so eine Karte bleibt alles beim Bildspeicher der Firmware.

- **Bild:** Es liegt im eigenen Arbeitsspeicher, die Karte holt sich nur die geänderten Teile. Höchstens acht Aufträge sind unterwegs. Kommt sie nicht nach, wird zusammengefasst, statt dass Bilder Schlange stehen. Ihren Antworten glaubt der Treiber nichts ungeprüft, und ein Bild wird erst freigegeben, wenn die Karte bestätigt, dass sie es nicht mehr liest.
- **Auflösung im Betrieb:** Von sich aus richtet sie sich nach dem Bildschirm, in der VM also nach dem Fenster. Wer eine wählt, behält sie nach dem Anmelden. Fenster, Taskleiste, Sperrbild und Hintergrund passen sich an. Reicht der Speicher nicht, bleibt alles, wie es war.
- **Für Programme:** `EnumDisplaySettings`, `ChangeDisplaySettings` und `EnumDisplayDevices`, am echten Windows verglichen. Stellt ein Spiel die Auflösung nur für sich um, gilt nach seinem Ende wieder die alte, auch wenn es abstürzt. Umstellen darf nur das Programm im Vordergrund.
- **Ohne Bildspeicher der Firmware** (`virtio-gpu-pci`) startet NyuOS damit auch. Stürzt der Kernel ab, geht der Bildschirm an die Firmware zurück, damit die Meldung zu sehen ist. Gibt es keinen Bildspeicher, steht sie nur auf der seriellen Schnittstelle.
- **Mehrere Bildschirme** (bis zu vier): Der erste ist der Hauptbildschirm, weitere liegen rechts daneben. Die Leiste steht auf jedem und zeigt überall dieselben Programme. Startmenü und Kalender öffnen sich dort, wo die Maus ist, und eine Leiste, die sich ausblendet, kommt nur dort wieder. Gesperrt zeigt jeder das Sperrbild mit Uhr und Ring, das Anmelden steht auf dem mit der Maus und zieht mit ihr um. Meldungen und die Frage nach Administratorrechten kommen auf den ersten. Man zieht Fenster hinüber oder schickt sie mit Windows+Umschalt+Pfeil. Vergrößern, Hälften, Menüs und Auswahllisten bleiben auf dem Bildschirm, auf dem das Fenster liegt. Jeder zeigt den Hintergrund in seiner eigenen Größe. Zieht man einen ab, kommen seine Fenster auf den ersten zurück. `EnumDisplayMonitors`, `MonitorFromWindow` und die anderen Abfragen sind an einem echten Windows mit zwei Bildschirmen verglichen.
- **Ausprobieren:** `python probe.py --karte`, der Schritt `^1920x1080` ändert die Größe des Bildschirms, `^^1600x900` steckt einen zweiten an.
- **Seite „Bildschirm“ (gebaut am 26.12.2026):** Auflösung wählen, Bildschirme durch Ziehen frei anordnen (auch versetzt und aneinander, gerechnet in `grafik/src/arrange.rs`; sie rücken nur so weit heran, dass keine Lücke bleibt), in der VM ans Fenster anpassen. Ab Werk Full HD. Ohne Antwort springt die Auflösung nach 15 Sekunden zurück. Ohne eigenen Grafiktreiber steht dort, dass sich nichts ändern lässt.
- **Noch offen:** eigene Darstellungsgröße je Bildschirm, Umstellen weiterer Bildschirme durch Programme, neue Fenster auf dem Bildschirm öffnen, von dem aus man das Programm gestartet hat, Mauszeiger auf der Karte, Zusammensetzen auf der GPU, Vulkan, echte Karten.

### Eingabezeile und Mauszeiger (22.12.2026)

- **Ordner und Dateien:** `cd`, `dir`, `type`, `copy`, `move`, `ren`, `del`, `mkdir`, `rmdir`, `echo` mit `>` und `>>`, dazu die Namen von Linux (`ls`, `cat`, `clear` und andere). Alles läuft mit den Rechten des Benutzers, `admin BEFEHL` mit denen eines Administrators.
- **Mauszeiger:** 14 eigene Formen, aus Strichen und Flächen gerechnet (`grafik::pointer`), ohne Bilddateien. Beim Warten dreht sich das Zeichen von NyuOS, mit derselben Runde wie das Ladesymbol. Bunt sind auch das Verbots- und das Fragezeichen. Ansehen: siehe `sample` dort.
- **Drucker:** `winspool.drv` meldet ehrlich, dass es keine gibt.
- **Eingabe:** Die Pfeile hoch und runter holen die letzten 100 Eingaben zurück, Tab ergänzt Namen, Strg+V fügt ein. Eingefügt wird nur die erste Zeile, ohne sie auszuführen und ohne unsichtbare Zeichen. Sonst könnte ein Programm über die Zwischenablage Befehle unterschieben.
- Seit dem 24.12.2026 führt `cmd.exe` die Befehle aus, siehe unten.

### Eigene `cmd.exe` (24.12.2026, Schritt 6.4)

- **Programm:** `windows/cmd`, liegt in `C:\Windows\System32`. Führt Befehle (`/c`, `/k`, `/s`, `/q`, `/u`, `/v`) und Skripte (`.bat`, `.cmd`) aus: Klammern, `&`, `&&`, `||`, `|`, Umleitungen, `if`, `for` in allen Formen, `goto`, `call`, `setlocal`, `set /a`, `set /p`, `%~dp0`, `%NAME:a=b%`, `!NAME!` und die Dateibefehle.
- **Wie Windows:** Rund 30 Skripte liefen abwechselnd mit dem echten `cmd` und mit unserem, auch die Endzahlen stimmen überein. 18 davon prüft der Test `windows` in der VM gegen die Ausgabe von Windows (`windows/pruefung/src/befehle`). Die Meldungen sind eigene Texte.
- **Drumherum:** `CreateProcess` startet Skripte über `cmd.exe`, `system` und `_popen` der C-Bibliothek gehen. `find` ist jetzt ein Windows-Programm und kann auch Dateien und `/n`.
- **Kleine Programme:** `windows/werkzeuge` ist ein einziges Programm, das unter 14 Namen auf dem Datenträger liegt: attrib, find, findstr, hostname, more, reg, shutdown, sort, taskkill, tasklist, timeout, where, whoami, xcopy. Rund 110 Aufrufe liefen zum Vergleich mit den echten, auch die Eigenheiten von `findstr` stimmen.
- **Konsole wird vererbt:** Wer ein Programm startet und die drei Handles selbst nennt, gibt damit auch die Konsole weiter, wie bei Windows. Vorher blieb die Ausgabe solcher Programme leer.
- **Rechte:** `cmd` läuft mit den Rechten dessen, der es startet, und bekommt nichts dazu. Mit der Variablen `NoDefaultCurrentDirectoryInExePath` sucht es Programme nicht im aktuellen Ordner, wie bei Windows.
- Offen: `color`, `assoc`, `ftype` und `mklink` lehnen ab. `timeout` lässt sich nur mit Strg+C abbrechen, `more` blättert nur bei Dateien, `sort` reiht Umlaute hinter z ein, `whoami` kennt keine Schalter, `reg` weder Ausführen noch Einlesen von Dateien. Es gibt nur eine Konsole für alle Programme, `start` öffnet keine zweite.

### Eingabezeile außerhalb des Kernels (24.12.2026, Schritt 6.4)

- **Im Kernel** bleibt, was bei Windows die Konsole selbst macht: Tasten annehmen, die Zeile bearbeiten, Verlauf, Anzeige und Strg+C (`input.rs`). Alle Befehle führt `cmd.exe /nyu` aus, ein gewöhnliches Programm mit den Rechten des Benutzers. Es startet erst, wenn jemand die Konsole öffnet, und nach `exit` oder einem Absturz neu.
- **Eigene Befehle** gibt es nur an der Konsole, nicht in Skripten: hilfe, programme, aufgaben, beenden, rechte, speicher, zeit, sperren, abmelden, neustart, ausschalten, admin und die Namen von Linux. Ein Programm mit demselben Namen geht vor.
- **Tab** blättert wie bei Windows durch passende Namen, mit der Umschalttaste rückwärts. Dafür kann `ReadConsoleW` jetzt `CONSOLE_READCONSOLE_CONTROL`.
- **Strg+C** bricht den Befehl ab, in Skripten kommt vorher die Rückfrage. Reihenfolge und Rückgabewerte der eigenen Behandlung (`SetConsoleCtrlHandler`, `GenerateConsoleCtrlEvent`, `signal`) stimmen mit dem echten Windows überein, dieselbe Prüfung lief dort und hier.
- **Nachgebessert (24.12.2026):** Endete ein Programm durch Strg+C sehr schnell, lief der Rest der Zeile manchmal noch (`programm & del …`). Jetzt erfährt `cmd` es immer vorher. Der Test drückt dafür 20-mal hintereinander.
- **`admin BEFEHL`** startet `cmd.exe` mit mehr Rechten. Die Karte zeigt den ganzen Befehl und fragt jeden, auch Administratoren. Ein Knopfdruck reicht nur, wenn der Befehl wirklich an der Konsole getippt wurde. Schickt ihn ein anderes Programm, steht das auf der Karte, und man muss „Ja“ eintippen.
- **Grenzen:** Solange ein Programm mit mehr Rechten läuft, liest nur dieses, was getippt wird. Es sucht Programme nicht im aktuellen Ordner. Wer nicht mehr angemeldet ist, schreibt dem Nächsten nichts in die Konsole. Der Verlauf ist je Programm getrennt, Antworten an eines tauchen nicht in der Eingabezeile auf.
- **Nach vorn:** Ist die Konsole vorn, gilt die Eingabezeile als vorn. Jedes Fenster, das man dort startet, erscheint vor ihr. Für Programme dazwischen gilt das nicht.
- **Geprüft:** Der Test „Konsole“ tippt wie ein Mensch: Verlauf, Ergänzen, Strg+C bei Programmen, Leitungen und Skripten, Rückfragen, `admin` und `exit`.
- Offen: Endet nur der Hauptthread eines Programms, das Strg+C selbst behandelt, bleibt es am Leben. Ein Programm erbt nicht, dass Strg+C übergangen werden soll. Pfeile links und rechts bewegen die Schreibmarke in der Zeile noch nicht.

### 32-Bit-Programme, Teil 1: der Kernel (24.12.2026, Schritt 6.5)

- **Laden:** Der Kernel nimmt auch PE-Dateien mit 32 Bit an. Alles darin liegt unter 2 GiB, oder unter 4 GiB, wenn das Programm das verträgt (`LARGEADDRESSAWARE`). Programm, Stapel und Blöcke kommen von oben, damit in der Mitte viel Platz am Stück bleibt.
- **Modus:** Segmente mit denselben Nummern wie bei Windows (0x23, 0x33, 0x2b, 0x53), `fs` zeigt auf einen eigenen TEB für 32 Bit, dazu kommen PEB und Prozessparameter im alten Aufbau.
- **Aufrufe:** Einen zweiten Satz für 32 Bit gibt es im Kernel nicht. Die 32-Bit-`ntdll` wechselt kurz in den 64-Bit-Modus und ruft dieselben Funktionen auf. So kommt für Angreifer nichts dazu.
- **Ausnahmen** kommen mit CONTEXT und EXCEPTION_RECORD im 32-Bit-Aufbau an, auch die alten Gleitkommaregister.
- **Einstieg abgesichert:** `syscall` aus dem 32-Bit-Modus springt auf CPUs von AMD an eine eigene Adresse. Stünde dort 0 wie vorher, liefe der Kernel mit dem Stapel des Programms weiter. Jetzt zählt es als ungültiger Befehl. Gegenprobe: Mit 0 stürzt der Kernel im Test ab.
- **Geprüft** mit „Test 32 Bit“ auf nachgebildeten CPUs von AMD und Intel und auf der echten: Angriffe auf den Kernel, Segmente, Stapel, Speichergrenzen, mehrere Programme zugleich, kaputte Dateien.
- Programme mit zugleich beschreibbarem und ausführbarem Code (manche gepackte) starten jetzt auch mit 32 Bit, jede Seite ist dabei immer nur eins von beidem.

### 32-Bit-Programme, Teil 2: die Bibliotheken (24.12.2026, Schritt 6.5)

- **Eine Quelle für beide Breiten:** Alle Windows-Bibliotheken entstehen aus demselben Code. Innen rechnet er weiter mit 64 Bit, das Makro `bridge` (`os/windows/bridge`) rechnet an der Grenze zum Programm um: Zahlen, Zeiger, Rückrufe und die Aufrufregeln `stdcall`, `cdecl` und `thiscall`. Die Namen der C++-Funktionen übersetzt `os/windows/exports.rs`.
- **Platz im System:** 32-Bit-Bibliotheken liegen in `C:\Windows\SysWOW64`. 32-Bit-Programme kommen dort auch unter dem Namen `System32` an, ihre Registry steht unter `WOW6432Node`.
- **Ausnahmen:** `__try` und C++-Ausnahmen laufen in 32 Bit über die Kette in `fs:[0]`, mit geprüften Behandlern (SafeSEH).
- **Geprüft:** Alle Prüfungen für Windows-Programme laufen auch als 32 Bit (Tests mit `-32`). C- und C++-Laufzeit stimmen Zeile für Zeile mit dem echten Windows überein, rund 4.700 Ergebnisse.
- **Bewusst anders:** Bei `throw;` aus einem `catch` räumt Windows die Objekte des Blocks vor dem äußeren `__except`-Filter auf, NyuOS danach. `printf` beachtet die Rundungsrichtung nicht. Sinus und Kosinus sehr großer Winkel sind genauer. `fegetround` verwechselt auf und ab nicht wie das Original von 2013.
- Offen: `C:\Programme` ist für beide Breiten derselbe Ordner. Einige sehr selten genutzte Namen der C- und C++-Laufzeit fehlen in beiden Breiten.
- Zwei Tests waren voll und sind aufgeteilt: `fremde` in `fremde` und `miteinander`, die Schutzregeln in zwei Durchgänge.

### COM und Entladen von Bibliotheken (24.12.2026, Schritt 6.6, Teil 1)

- **Klassen aus der Registry:** `ole32` lädt Bibliotheken, die sich dort eingetragen haben, beachtet das Threadmodell und Ersatzklassen (`TreatAs`) und kennt Klassen, die ein Programm selbst anmeldet.
- **Objekte zwischen Threads** gehen als Paket weiter (`CoMarshalInterface`, `IGlobalInterfaceTable`). Darin stehen nur Nummern, keine Zeiger. Dazu kommen Datenströme im Speicher (`CreateStreamOnHGlobal`).
- **`HKEY_CLASSES_ROOT`** zeigt die Einträge des Benutzers und die für alle zusammen. Programme mit Administratorrechten sehen nur die für alle. Sonst könnte ein gewöhnliches Programm ihnen eine Bibliothek unterschieben.
- **`regsvr32` und `rundll32`** gibt es als eigene Programme.
- **Entladen:** `FreeLibrary` nimmt Bibliotheken jetzt wirklich aus dem Speicher, vorher blieben alle bis zum Ende. Gezählt wird, wer sie geladen hat und welche anderen sie brauchen. Die eigenen Systembibliotheken bleiben immer. Zwei Dateien mit gleichem Namen in verschiedenen Ordnern sind zwei Bibliotheken, wenn das Programm den vollen Pfad nennt. Die Grenze von 64 Bibliotheken je Programm ist weg, jetzt sind es 1024.
- **Geprüft:** Dieselben Prüfungen liefen unter echtem Windows, COM mit 162 Zeilen und das Entladen, auch 300-mal hintereinander. Alle Zeilen sind gleich.
- Offen: Stellvertreter. Passt eine Klasse nicht zum Thread, kommt `E_NOINTERFACE`. Klassen in eigenen Programmen (`LocalServer32`) lehnt NyuOS ab. Es fehlen auch OLE-Verbunddateien (`StgOpenStorage`, nötig für MSI) sowie Typbibliotheken und `SAFEARRAY`.

### Dienste (24.12.2026, Schritt 6.6, Teil 2)

- **`services.exe`** verwaltet Dienste: anlegen, ändern, starten, anhalten, pausieren, löschen, Abhängigkeiten, verzögerter Autostart und Neustart nach einem Absturz. Es ist ein gewöhnliches Programm mit Systemrechten. Stürzt es ab, startet der Kernel es neu. Beim Ausschalten sagt es allen Diensten Bescheid und wartet höchstens 20 Sekunden.
- **Aufrufe:** `advapi32` kennt die Dienstaufrufe von Windows, dazu gibt es `sc` und `net start` / `net stop`. Eingerichtet wird unter `HKLM\SYSTEM\CurrentControlSet\Services` wie bei Windows.
- **Rechte:** Anlegen, ändern, starten und anhalten dürfen nur Administratoren, ansehen darf jeder. Dienste laufen als `LocalSystem`, `LocalService` oder `NetworkService`, abseits vom Schreibtisch und auch ohne Anmeldung. Als Verwaltung ausgeben kann sich kein anderes Programm: Pipe-Namen unter `nyu\` vergibt der Kernel nur an das System. Wie viele Verbindungen ein Programm offen haben darf, ist begrenzt.
- **Geprüft** mit dem Test `dienste`: verwalten, Abstürze, Unsinn von einem gewöhnlichen Benutzer, Neustart der Verwaltung, Ausschalten. Die Abfragen (95 Zeilen) und die Ausgaben von `sc` (36 Aufrufe) sind gleich wie unter echtem Windows. Verglichen ist dort nur, was liest. Starten, Anhalten und Fehlernummern beim Verwalten folgen der Doku.
- Offen: Treiber, Konten mit Kennwort, Auslöser, `NotifyServiceStatusChange` und eigene Rechte je Dienst lehnt NyuOS ab. Die Fehleraktion „PC neu starten“ wird gespeichert, aber nicht ausgeführt.

### Kernel in einem Stück übersetzt (24.12.2026)

Der Test `fein` riss seine 60 Sekunden. Am Zeichnen war nichts geändert: Rust übersetzte den Kernel in 16 Teilen, und durch eine neue Datei verteilte sich der Code anders. Die Schleifen beim Zeichnen wurden dadurch in der VM ohne Hardwarehilfe dreimal so langsam (36 statt 12 Sekunden für die Fensterprüfung). Kernel und `grafik` werden jetzt je in einem Stück übersetzt (17 Sekunden), damit neue Dateien das nicht mehr auslösen. Die Zeitgrenze ist unverändert.

### C-Bibliothek und C++ (22.12.2026)

- `ucrtbase`, `api-ms-win-crt-*` und `vcruntime140` lädt `ntdll` als `msvcrt.dll`. Eine einzige C-Bibliothek kennt alle
  Namen, dadurch teilen sich Programm und DLLs Speicher, Dateien und Fehlernummern, egal wie alt sie sind.
- C++-Ausnahmen im Format von Microsoft (Tabellen der Fassung 3, `__CxxFrameHandler3`). Der `catch`-Block läuft, solange
  der Stapel des Werfers noch steht, erst danach wird zurückgesprungen. Fassung 4 (`__CxxFrameHandler4`), die neues
  Visual Studio benutzt, liest `cpp4.rs`. `new` ohne Speicher
  wirft `std::bad_alloc`, ein misslungener `dynamic_cast` auf eine Referenz `std::bad_cast`.
- Mathematik rechnet im 80-Bit-Rechenwerk der CPU. Geprüft gegen Apples Bibliothek: höchstens eine Einheit in der letzten
  Stelle, `sin`/`cos`/`tan` auch bei riesigen Zahlen. `sinh`, `erf` und `tgamma` sind etwas ungenauer.
- Offen: Die Sprache ist immer "C". `system` und `_popen` benutzen `cmd.exe`.
- **Visual-C++-Pakete („Redistributable“):** Ihre Bibliotheken gehören fest zu NyuOS, niemand muss sie installieren. Das
  Installationsprogramm selbst braucht 32-Bit-Programme und MSI (Etappe 6). Es soll dann erkennen, dass sie schon da sind.
  - C-Teil: `msvcr80` bis `msvcr120` (2005 bis 2013) lädt `ntdll` ebenfalls als `msvcrt.dll`. Die alten Namen verhalten
    sich wie damals (17 Ziffern, dreistellige Exponenten, `1.#INF`), die neuen wie heute. `c2013.exe` vergleicht mit Windows.
  - C++-Teil: `msvcp140` mit ihren Nebenbibliotheken (`_1`, `_2`, `_atomic_wait`, `_codecvt_ids`), `cpp.exe` vergleicht sie.
    Ihre Sprache ist immer "C", und die Zeitzonen von `std::chrono` meldet sie als nicht ladbar.
  - `msvcp120` (2013) entsteht aus denselben Quellen, `cfg(old)` und `2013:` in den Namenslisten trennen beide. `ntdll` lädt
    sie auch als `msvcp110` (2012). `cpp2013.exe` vergleicht sie. Absichtlich anders als das Original: `last_write_time`
    setzt die Zeit wirklich, und sehr kleine `float` liest sie genau.
  - `msvcp100` (2010) kommt mit `cfg(v2010)` und `2010:` ebenfalls daraus. Kopfdateien und Original fehlen hier, deshalb
    vergleicht `cpp2010.exe` mit der echten Fassung von 2008. Was erst 2010 dazukam (`error_category`), ist nur nach Wine
    gebaut und nicht am Original geprüft.
  - Zurückgestellt bis Etappe 6 (32-Bit-Programme): die C++-Teile bis 2008 (`msvcp90` und älter). Offen: die Namen aus `Concurrency`, die `msvcr100` bis `msvcr120`
    und `msvcp100` enthalten. Absichtlich fehlen Innereien für `/clr` und den Compiler selbst (`_getptd`, `__pioinfo`, `_fpieee_flt` …).
    `_getch` lehnt ab, bis der Kernel einzelne Tasten ohne Anzeige liefert.

### Browser installieren (25.12.2026, zu Schritt 9.2)
Die Installer der Hersteller laufen unverändert, geprüft mit den echten Dateien in der VM.

| Browser | Installer | Browser selbst |
|---|---|---|
| Vivaldi | läuft durch | startet und zeigt Seiten samt Emojis (28.12.2026) |
| Opera | läuft durch, mit Symbol auf dem Schreibtisch | startet und zeigt Seiten samt Emojis (28.12.2026) |
| Firefox | läuft durch | zeichnet Fenster, Seiten, Bilder und Skripte und lädt `https://www.google.com` und Suchergebnisse aus dem Netz. Zeichen, die keine Schrift hat, zeigt es als Kästchen, weil `CreateTextFormat` und `CreateTextLayout` noch fehlen. tagesschau.de, GitHub und YouTube laden, seit es `AppContainerRegisterSid` gibt, vorher stürzte Firefox dabei ab. Offen: Den Hilfsprozess im AppContainer, nach dem Quelltext der für kopiergeschützte Videos, bekommt es noch nicht gestartet und lässt ihn weg. Tippen in der Adresszeile und Suchen sind noch nicht geprüft |
| Chrome | läuft durch, für einen Benutzer und mit Administratorrechten für alle | startet mit voller Sandbox und zeigt Seiten vom Datenträger und `https://example.com` aus dem Netz, bisher ohne Grafikkarte und Erweiterungen. YouTube läuft, Ton kommt aus 6.9 |
| Brave | läuft durch, mit Administratorrechten wie bei Windows | startet und zeigt Seiten samt Emojis (28.12.2026) |
| Zen | läuft durch | startet und zeigt Seiten samt Emojis (28.12.2026) |
| Edge | läuft durch (31.12.2026). Der Balken misst, was wirklich gelesen und geschrieben wird, beim Auspacken steht er noch rund 15 Sekunden fast still | startet und zeigt seine Startseite, Seiten aus dem Netz sind noch nicht geprüft |

- **Lader (28.12.2026):** Bibliotheken starten wie bei Windows erst, wenn alle eines Ladevorgangs miteinander verbunden sind (`start` in `ntdll/src/loader.rs`). Vorher startete jede gleich nach ihren eigenen Importen. `vivaldi_elf.dll` ruft beim Start eine Funktion der `vivaldi.exe`, und deren Importe fehlten da noch.
- **Arbeitsspeicher (28.12.2026):** Zen stürzte bei 4 GB ab, weil der Speicher voll war. In seiner `xul.dll` reicht eine einzige feste Adresse über das Ende ihrer Seite, und deshalb lud der Kernel die Datei in alle 14 Prozesse ganz, je rund 185 MB. Solche Adressen gehen jetzt auch beim Laden nach Bedarf (`Lazy::edges` in `memory/image.rs`), frei bleiben mindestens 1,5 GB. **Offen:** Belegter, aber nie benutzter Speicher kostet bei uns sofort echte Seiten, bei Windows erst beim ersten Zugriff. Bei Zen sind das zusammen rund 600 MB, Vivaldi belegt kurz sogar 1,5 GB auf einmal.
- **Neu dafür:** eigene `cabinet.dll` zum Entpacken, `gdiplus.dll` und `dwrite.dll` mit den Teilen, die gebraucht werden, Meldungen aus Vorlagen (`FormatMessage`), Rechte an Schlüsseln der Registry, `ncrypt`-Reste, Namen von Pipes wie geschrieben, `IGlobalOptions`, `CUIAutomation`.
- **Rechte an Schlüsseln (`windows/advapi32/src/guard.rs`):** Ein Schlüssel ist ein Ordner, ein Wert eine Datei darin. Aus einem Eintrag werden deshalb einer für den Ordner und einer, den nur die Dateien erben. Geprüft wird weiter allein vom Dateisystem. Ein Handle kann genau das, was beim Öffnen verlangt war. Verhalten an 15 Listen mit echtem Windows verglichen, in 64 und 32 Bit.
- **Zertifikat von Microsoft:** Unterschriften von Programmen dürfen auch auf Microsofts eigener Wurzel enden („Microsoft Root Certificate Authority 2011“), sonst ließe sich der Installer von Edge nicht prüfen. Auf ihr enden auch die Zertifikate der Server, von denen Edge sich lädt. Für verschlüsselte Verbindungen gilt sie deshalb seit dem 25.12.2026 ebenfalls, aber **nur bei Adressen unter `microsoft.com`** (von Mini freigegeben). Eine andere Seite kann sich damit nie ausweisen.
- **Pakete neben dem Programm (private Assemblies):** Nennt das Manifest eines Programms ein Paket mit eigenen DLLs, gelten diese vor allen anderen. So findet Chrome seine `chrome_elf.dll` im Ordner der Fassung. Das Manifest des Pakets liegt daneben oder steckt in der DLL selbst wie bei `mozglue.dll` von Firefox. Fehlt es oder hat es eine andere Fassung, startet das Programm wie bei Windows nicht (14001).
- **Nummern statt Namen:** Was ein Programm über eine Nummer sucht, gibt es nur, wenn die Nummer vergeben ist (`windows/numbers.rs`). Vorher bekam es irgendeine Funktion, daran stürzte Notepad++ beim Suchen nach dem Dunkelmodus ab.
- **Neu durch Edge:** Datei-Ströme (`SHCreateStreamOnFile`), die festen Token-Handles -4 bis -6, umgeleitete Registry-Wurzeln (`RegOverridePredefKey`), Dateinamen mit einem Schrägstrich am Ende. Alles gegen echtes Windows gemessen.
- **COM über Programmgrenzen (`windows/ole32/src/remote`):** Klassen in eigenen Programmen (`LocalServer32`) und in Diensten (`AppID\LocalService`), mit Stellvertretern nach der Typbibliothek. Vermittelt wird in der Dienstverwaltung, die dafür immer als Dienst `RpcSs` dasteht. Nur dasselbe Konto mit denselben Rechten kommt an ein fremdes Objekt, dazu Administratoren an die der Dienste. Wer ruft, erfährt das Objekt über `CoImpersonateClient` und `IServerSecurity`, aber nur als Ausweis: Handeln kann es damit nicht.
- **Pipes:** `ImpersonateNamedPipeClient` geht so weit, wie der Client es erlaubt. Besitzer und Zugriffsliste lassen sich abfragen.
- **Aufgabenplanung** mit der COM-Schnittstelle von Windows, **MSXML 3 und 6** auf einem eigenen XML-Leser (520 Zeilen Ausgabe gleich mit echtem Windows). Beides braucht auch Office.
- **Vorführ-VM mit 4 GB:** Das Setup von Chrome will 535 MB am Stück.
- **Sandbox der Browser (26.12.2026):** Alles gegen echtes Windows gemessen. Ein Programmbild braucht je nach Schutz andere Rechte an der Datei, zum Ausführen allein genügt `FILE_EXECUTE`. Die Regel „nur Bibliotheken des Systems“ gilt beim Anlegen des Abschnitts, so reicht der Browser seinen Hilfsprozessen die eigene Bibliothek herein. Mit der Regel gegen `NtFsControlFile` gehen noch genau zwölf Aufträge, die Pipes brauchen, vorher ging keiner.
- **Namen aus der Datei `hosts`** gelten vor dem DNS-Server.
- **Als Nächstes:** die Browser selbst zum Laufen bringen. Klein und offen: Stellvertreter-DLLs für COM (`NdrDllRegisterProxy`, `CStdStubBuffer`), die Edge und Brave für 64 Bit anmelden wollen, `MoveFileEx` nach einem Neustart, Auskunft über das Laufwerk unter `\\.\C:`, `INetFwPolicy2`.

**Bewusste Abweichungen von Windows:**
- Eine EXE lässt sich nicht als Programmbild einblenden, nur Bibliotheken. Liegt ein Bild nicht an seiner Wunschadresse, meldet der Kernel Erfolg statt `STATUS_IMAGE_NOT_AT_BASE`.
- `kernel32` und `advapi32`: Abgelehnt werden Mailslots, Start mit Debugger, `DefineDosDevice`, `OpenFileById`, Zuschauer bei `CopyFile2`, Zyklenzeiten der Prozessoren, `StartTrace` und LSA. Die alte CryptoAPI kann kein RC2, RC4, DES und keine Schlüsselpaare. Nachrichten in Pipes sind höchstens 65.532 Bytes lang. Kurze Namen (8.3) gibt es nicht, und Bibliotheken kommen nie aus dem Arbeitsordner. `UpdateResource` verwirft die Unterschrift der Datei.
- Zeichnen (`gdi32`): Es gibt jede Funktion aus der Kopfdatei. Abgelehnt werden Bildformate für OpenGL, Farbprofile, Gammakurve, Druck, eigene Schriften und `EnumObjects`. `GetDC(0)` ist ein Bildschirm ohne Inhalt. Breite Stifte liegen mittig und geglättet, Ellipsen weichen um einen Punkt ab. Übertragungen unter Drehung sind eingeschränkt, `StretchBlt` nimmt Punktmitten. Farbtafeln für Halbtöne weichen in den mittleren Farben ab. Eine gemeinsame Tabelle der Zeichenobjekte im Prozess gibt es nicht.
- Metadateien: Nyus eigene Zeichenfunktionen landen nicht darin, alte Metadateien enthalten keine neue als Beilage.
- Schriften: Arial, Segoe UI, Tahoma, Verdana, Calibri und weitere sind Zweitnamen von UwU Sans, Consolas, Courier New und Lucida Console von UwU Console. Programme bauen diese Namen fest ein und zeigen sonst gar keinen Text. Die Zeichen sind deshalb anders breit als bei Windows. Wer die echte Schrift installiert, bekommt sie. Die Zeichen für Fensterknöpfe, die Firefox aus Segoe Fluent Icons und Segoe MDL2 Assets holt, sind selbst gezeichnet (UwU Zeichen, `grafik/schrift/zeichen.py`). Die übrigen Symbole dieser beiden Schriften fehlen, und `gdi32` kennt UwU Zeichen noch nicht.
- Bibliotheken ab 4 MB: Was darin nur gelesen oder ausgeführt wird, kommt erst beim ersten Zugriff in den Speicher. Anders als bei Windows teilen sich Prozesse diese Seiten nie. Ändert jemand die Datei danach, bricht der nächste Zugriff mit einem Lesefehler ab.
- Ein Kindfenster direkt im Desktop (`WS_CHILD` mit `GetDesktopWindow`) wird abgelehnt, bei Windows geht es.
- Pakete aus dem Manifest: Eigene Bibliotheken des Systems lassen sich damit nicht ersetzen. Fehlt ein Paket mit `publicKeyToken`, startet das Programm trotzdem. Unterordner für Sprachen und Manifeste in UTF-16 gibt es nicht, `CreateActCtx` leitet nichts um.
- Die Zugriffsliste eines Tokens für neue Objekte (`TokenDefaultDacl`) wird gemerkt und weitergegeben, schützt aber nichts zusätzlich. Neue Objekte schützt eine eigene Regel: Eingesperrte Programme kommen nicht an die anderer.
- `CUIAutomation` legt Anfragen an, findet aber kein Element, bis NyuOS selbst welche anbietet (Barrierefreiheit, Schnittstellen für fremde Programme).
- Bei Schlüsseln gelten Einträge „nur weiter unten“ nur für den Ersteller, andere werden abgelehnt. Wer Werte nicht ändern darf, kann auch keinen Schlüssel löschen, in dem noch welche stehen.
- COM über Programmgrenzen: keine Strukturen, kein `IDispatch::Invoke`, keine Schnittstellen ohne Typbibliothek. Gewöhnliche Benutzer kommen nicht an Klassen in Diensten des Systems. Startet die Dienstverwaltung neu, sind angemeldete Klassen vergessen.
- Datei-Ströme: `SetSize` ohne Schreibrecht meldet einen Fehler, Windows meldet Erfolg und tut nichts. Sperren melden wie dort Erfolg ohne Wirkung, Transaktionen gibt es nicht.
- Einen Ordner mit `TRUNCATE_EXISTING` zu öffnen meldet 80 statt 87.
- `RpcSs` lässt sich nicht starten, anhalten, ändern oder löschen, auch nicht von Administratoren, und steht nicht in der Registry.
- Pipes: Wechselt der Schreiber öfter als 64-mal, ohne dass jemand liest, gilt er als unbekannt, und niemand kann ihn vertreten.
- Aufgabenplanung: Aktionen sind nur Programme. Auslöser für Leerlauf, Ereignisse und Sitzungen, hinterlegte Kennwörter und eigene Rechte je Aufgabe lehnt sie ab. Bedingungen zu Akku, Netz und Leerlauf, Wiederholung nach Fehlern, Zufallsverzögerung und Priorität merkt sie nur.
- MSXML: kein XSLT, keine Schemas und DTDs, kein SAX, kein XMLHTTP, keine Ereignisse. `async` lädt sofort.
- Reihenfolge beim Herunterfahren und `IGlobalOptions` werden nur gemerkt. `FormatMessage` antwortet immer auf Deutsch.
- `cabinet` packt nicht, kennt Quantum nicht und keine Archive über mehrere Dateien.
- GDI+ kann noch keine Schrift, Farbprofile, Metadateien und kein Speichern. DirectWrite kann noch keinen senkrechten Text, keine Regeln für indische Schriften und bei Farbschriften nur solche mit fertigen Bildern (`sbix`).
- **Emojis (Wunsch vom 28.12.2026):** Mitgeliefert wird Noto Emoji im 3D-Stil von Google (`os/grafik/schrift/Noto3D.ttf`, OFL), ausgesucht, weil sie Apples Emojis am nächsten kommt und gepflegt wird. Programme bekommen sie über DirectWrite. Firefox und Zen können Bilder in Schriften nicht zeichnen und nehmen ihre eigenen Emojis, deshalb taucht unsere beim Durchzählen der Schriften nicht auf. Offen: gdi32, unsere eigene Oberfläche und die Konsole.
- Atome gelten je Benutzer. Eingesperrte Programme haben keine gemeinsamen.
- Wo ein fremdes Fenster liegt und ob es sichtbar ist, erfahren nur dasselbe Programm und von ihm selbst gestartete Hilfsprozesse aus derselben Datei. Bei Windows erfährt es jeder.
- Dieselben dürfen mit `GetDC` in das Fenster zeichnen, so füllt Chrome ohne Grafikkarte sein Fenster. Was dort schon zu sehen ist, bekommen sie nicht, und es erscheint erst mit `ReleaseDC`. Bei Windows darf jeder zeichnen und lesen.
- `HKEY_USERS` lässt sich öffnen, aber nicht auflisten.
- Ein Ordner am Abschlussport meldet Änderungen dort, auf den Ordner selbst kann man nicht warten.
- An Fensterstationen und Desktops lässt sich nur die Schutzstufe ändern, nicht die Zugriffsliste. Eine eigene Liste beim Anlegen gilt nicht.
- `NtSignalAndWaitForSingleObject` meldet und wartet in zwei Schritten. `NtQueryObject` nennt als Zahl der Handles immer 1. `DuplicateHandle` mit `MAXIMUM_ALLOWED` gibt die vorhandenen Rechte statt keiner. `NtImpersonateAnonymousToken` lehnt Eingesperrte ab.
- `PAGE_WRITECOPY` auf dem Code eines Moduls erscheint gleich als `PAGE_READWRITE` statt erst nach dem Schreiben.
- `NotifyChangeEventLog` lässt das Ereignis gesetzt, statt es nur kurz auszulösen.
- Dynamischer Datenaustausch (DDE), Doppelklickzeit und getauschte Maustasten aus Programmen lehnt `user32` ab.
- Großschreibung ist wie bei Windows, bis auf seltene neuere Schriften und einen Teil der griechischen Zusatzzeichen.
- Direct2D ab 1.1, Sicherheitschip (`tbs`), Mailslots, Debugger-Funktionen, ETW und Leistungswerte (`pdh`) sagen ehrlich ab.

### Zweite Sicherheitsprüfung (22.12.2026)

Gelesen wurden Dateisystem, Rechte, Fenster, gemeinsamer Speicher, Prozessstart, Programmlader, PNG, COM, USB und das
Startprogramm. Einen Weg zu höheren Rechten, in fremde Prozesse oder zu eigenem Code im Kernel fand die Prüfung nicht. Behoben:

- Lehnte ein USB-Gerät beim Einrichten etwas ab, wurden seine Puffer frei, bevor der Controller es vergessen hatte. Es
  hätte kurz in fremden Kernel-Speicher schreiben können. Jetzt fällt nur der abgelehnte Teil des Geräts weg.
- Den Kernel anhalten konnten: eine präparierte USB-Maus, das Verschieben eines Ordners mit vielen eigenen Rechten,
  Tausende Threads in `WaitForMultipleObjects`, sehr viele gehaltene Mutexe (jetzt höchstens 8192 je Thread), sehr tief
  verschachtelte Pfade (jetzt höchstens 32767 Zeichen) und `type` mit einer präparierten Datei.
- Eine durch Vererbung zu große Zugriffsliste machte nach dem Neustart alle gespeicherten Rechte unlesbar. Sie wird jetzt
  abgelehnt, und ein kaputter Eintrag sperrt nur seinen eigenen Pfad.
- Das Startprogramm nimmt Laufwerk C: nur noch vom eigenen Medium, nicht von irgendeinem angeschlossenen USB-Stick.
- Regel daraus: Der Kernel-Heap gibt höchstens 2 MiB am Stück. Wächst etwas mit dem, was Programme liefern, zuerst rechnen
  und mit `try_reserve` holen.
- Nicht eigens getestet: die Reihenfolge beim USB-Fehler und der volle Speicher beim Warten und beim Prozessstart.
- Offen: `gdi32`, `comctl32`, `msvcrt`, Dialogvorlagen und Teile von `user32` und `kernel32` sind noch nicht geprüft. Sie
  laufen nur im Prozess des Programms. Im Kernel fehlen `cpu.rs`, `screen.rs`, `apic.rs` und `serial.rs`. Ein absichtlich
  langsames USB-Gerät bremst alle anderen, und beim Verschieben erbt ein Ordner neu, anders als bei NT.

## 17. Auftreten und professioneller Einsatz

**NyuOS ist ein ernsthaftes System, auch für Firmen.** Nyu ist Namensgeberin und Logo, keine Figur, die durch das System führt.

### Regeln für Nyu

- Das Logo ist ein offener Ring mit einem Punkt in der Mitte, dessen Lücke ein kurzer bunter Bogen schließt. Vorlage: `os/grafik/logo.svg`, gezeichnet wird es in `os/grafik/src/logo.rs`. Beim Druck auf den Startknopf gibt es kurz nach, das vordere Ende des Bogens zieht einmal herum, das hintere holt auf. Beide laufen nur vorwärts (0,6 Sekunden). Ab drei schnellen Klicks dreht der ganze bunte Ring immer schneller, ab sechs sprühen Funken, dann läuft er aus und geht in seine Lücke zurück. Das Menü bleibt dabei zu.
- Es steht im Startknopf, oben im Startmenü, beim Start und unter „Über dieses System“.
- **Ladesymbol (23.12.2026):** Wo wirklich gewartet wird, dreht das Zeichen seine Runden (`grafik::loading`, 1,25 Sekunden je Runde). Beim Hochfahren steht es in der Mitte, bis die Fenster da sind, der Start wartet nie darauf. Dauert er über 10 Sekunden, erscheinen die Meldungen, mit T beim Einschalten sofort. In den Einstellungen dreht es sich, solange das Netz eine Adresse oder die Uhr ihre Zeit holt. Der Mauszeiger dreht dasselbe Zeichen, bekannter Fortschritt behält den Balken.
- Sonst nicht in Fehlermeldungen, Sicherheitsabfragen, Einstellungen, Mitteilungen oder bei der Installation.
- Keine Sprüche, Emoticons, Sprechblasen, Geräusche oder Animationen mit Nyu.
- **Only exception: hidden Easter eggs (Mini, 2 January 2027),** see section 22. Whoever does not look for them never sees them
- Texte im System sind sachlich, freundlich und knapp.
- Standardfarben sind neutral, kein Rosa als Vorgabe.
- System-Apps bekommen neutrale Namen und Symbole. UwUFiles heißt in NyuOS schlicht „Dateien“ und folgt dem Systemdesign.
- Logo, Farben, Schriften, Zeiger, Hintergründe und Regeln liegen gesammelt im Repo `MinifyX/NyuOS-Design`. Die Werte kommen aus `os/grafik/src/theme.rs`. Ändert sich das Aussehen, wird das Repo im selben Zug nachgezogen, ebenso UwUSuite-Design. Es steht seit dem 26.12.2026 unter GPL-2.0-or-later, die Bilder wahlweise unter CC BY-SA 4.0.
- Wer es verspielter mag, kann später selbst ein Design installieren. Es ist nie vorausgewählt.

### Was Firmen zusätzlich brauchen (später)

- Eigenes Logo beim Start und auf dem Anmeldebildschirm, Nyu lässt sich dabei ganz ausblenden.
- **Gruppenrichtlinien (Wunsch vom 25.12.2026):** Ein Administrator gibt Einstellungen für das Gerät oder einzelne Benutzer vor und sperrt sie. In den Einstellungen steht dann, dass die Vorgabe vom Administrator kommt. Für Updates: siehe Abschnitt 12, Schritt X5.
  - Auf einem einzelnen PC über einen eigenen Editor wie `gpedit` (Y1), in Firmen zentral über den Verzeichnisdienst (Y2). Vorhandene Richtlinien für Windows gelten mit, siehe „Einfügen in bestehende Netze“.
  - Programme wie Chrome und Firefox lesen ihre Vorgaben selbst aus `Software\Policies` in der Registry. NyuOS muss sie dort nur eintragen.
  - Die Kennwortrichtlinien von oben gehören dazu.
- Installation ohne Rückfragen auf vielen PCs.
- **Admin Center (Wunsch vom 25.12.2026):** unser Gegenstück zur MMC von Windows. Ein Fenster, in dem links die Werkzeuge stehen und rechts ihr Inhalt: Dienste, Ereignisse, Benutzer und Gruppen, Datenträger, geplante Aufgaben, Zertifikate, Firewall, Gruppenrichtlinien.
  - **Gebaut am 26.12.2026:** Übersicht, Dienste, Ereignisse und Benutzer, dazu `eventvwr` und `services.msc`. Das Protokoll führt der Kernel, er trägt auch ein, wer etwas gemeldet hat. Die Ereignisfunktionen von `advapi32` sind mit echtem Windows verglichen. Einträge anderer Benutzer sehen nur Administratoren, das ist strenger als bei Windows. Eine falsche Anmeldung mit unbekanntem Namen steht ohne den Namen darin, denn dort landet leicht ein Kennwort. Offen: Datenträger, Aufgaben, Zertifikate, Richtlinien, andere Rechner, `wevtapi` und `wevtutil`.
  - Eigene Zusammenstellungen lassen sich speichern, und andere Rechner lassen sich aus der Ferne verwalten.
  - Der Alltag bleibt in den Einstellungen. Das Admin Center ist für Administratoren, auch für Domänen, LDAP und Geräte ohne NyuOS.
  - Was es in den Einstellungen oder im Systemmonitor schon gibt, wird mitbenutzt und nicht doppelt gebaut. Das Aussehen von Übersicht, Diensten, Benutzern und Richtlinien ist freigegeben (25.12.2026), die übrigen Werkzeuge kommen vorher als Bild.
  - **Wird jetzt gebaut (26.12.2026):** Übersicht, Dienste, Ereignisse und die Benutzer dieses Geräts. Domäne, Richtlinien und andere Rechner erscheinen erst, wenn es sie wirklich gibt.
  - **Ereignisse (Wunsch vom 26.12.2026):** unser Gegenstück zur Ereignisanzeige, als Werkzeug im Admin Center. Zuerst stehen nur Fehler und Warnungen da, gleiche in einer Zeile, rechts die Erklärung in klaren Sätzen, die Einzelheiten und was man tun kann.
    - Geführt wird das Protokoll vom Kernel und von der Dienstverwaltung: Abstürze, Dienste, Anmeldungen, Zeit, Datenträger, Hoch- und Herunterfahren. Die Größe ist begrenzt, das Älteste fällt weg.
    - Sicherheitsereignisse sehen nur Administratoren. Ein Programm kann keine Einträge des Systems fälschen, und das Leeren hinterlässt selbst einen Eintrag.
    - Programme schreiben und lesen wie unter Windows: ReportEvent, OpenEventLog, wevtapi, `eventvwr` und `wevtutil`.
  - **Geräte-Manager (Wunsch vom 26.12.2026):** alle Geräte nach Art oder Anschluss. Was keinen Treiber hat oder ausgeschaltet ist, steht oben, rechts stehen Hersteller, Treiber, Anschluss und Kennung. Geräte lassen sich ausschalten, aber nie die letzte Tastatur, der Systemdatenträger oder der einzige Bildschirm. `devmgmt.msc` öffnet ihn. Die Angaben kommen aus derselben Quelle wie „Über dieses System“. Fassung, Herkunft und Rückweg eines Treibers kommen mit X3 dazu, aus demselben Bestand wie die Seite „Updates“. Entwurf `geraete-adapter.png`, von Mini für gut befunden.
    - **Gebaut am 27.12.2026:** Liste, Suche, Angaben, „Neu suchen“ und Ausschalten für Netzwerkkarte, USB-Tastatur und USB-Maus. Es gilt auch nach dem Neustart. Offen: weitere Geräte ausschalten, Namen von USB-Geräten, Treiber über X3.
  - Später prüfen: fremde Snap-ins und `.msc`-Dateien von Windows. Sie brauchen viel COM und oft .NET.
- **Domänendienste (Wunsch vom 25.12.2026):** NyuOS tritt einer vorhandenen Domäne bei (Y2). Was mit Active Directory, Samba AD, FreeIPA und reinem LDAP geht, steht unter „Einfügen in bestehende Netze“.
  - Dazu gehören Kerberos, LDAP, das Finden der Server über DNS, eine genaue Uhr, Gruppen für Rechte und Freigaben und die zentralen Gruppenrichtlinien.
  - NyuOS Server soll später selbst eine Domäne führen können (Y3, Abschnitt 18).
- **Anmeldung und Verwaltung über die Cloud (Wunsch vom 25.12.2026):** Viele Firmen haben keinen eigenen Domänenserver mehr.
  - **Microsoft Entra ID** (früher Azure AD): Gerät beitreten lassen und mit dem Firmenkonto anmelden, auch gemischt mit einem eigenen Active Directory.
  - **Geräteverwaltung** wie Microsoft Intune: Vorgaben, Programme und Updates kommen aus der Ferne. Sie nutzt dieselben Vorgaben wie die Gruppenrichtlinien, mit denselben Regeln („Einfügen in bestehende Netze“). Updates: siehe Abschnitt 12, Schritte X5 und X6.
  - **Einmal anmelden für alles:** OpenID Connect und SAML, auch mit anderen Anbietern und eigenen Servern.
  - **Passkeys und Sicherheitsschlüssel (FIDO2)** für die Anmeldung am Gerät, im Browser und in Programmen. Am Gerät und in Browsern kommen sie schon mit E2 (Abschnitt 12), hier geht es um Firmenkonten.
  - Vorher prüfen: was Microsoft bei Entra ID und Intune für ein fremdes System überhaupt zulässt und offen beschreibt. NyuOS gibt sich dort nicht als Windows aus, um Prüfungen zu umgehen.
- Planbare Updates und Versionen mit langer Unterstützung: siehe Abschnitt 12, „Updates in Firmen“, Schritte X5 und X6.
- Zusatzfunktionen wie der AI-Agent lassen sich für alle Geräte verbindlich abschalten.
- **Teilen mit Kollegen** ohne Cloud, mit Vorgaben und eigenem Teilen-Server: siehe Abschnitt 12, Schritt D4.

Das kommt erst nach Etappe 6. Einstellungen werden aber von Anfang an so gespeichert, dass Vorgaben der Firma Vorrang haben können.

### Einfügen in bestehende Netze (Grundsatz von Mini, 26.12.2026)

NyuOS soll sich so einfach wie möglich in vorhandene Netze einfügen. Das gilt für das ganze Projekt, nicht nur für dieses Kapitel. Gebaut ist davon noch nichts.

**Beitreten wie bei Windows:** Domäne eintippen, mit einem berechtigten Konto anmelden, fertig. Der Server bekommt nur das übliche Computerkonto. Niemand muss dort etwas installieren, umstellen oder das Schema erweitern. Danach meldet man sich mit dem Firmenkonto an, auch wenn der Server gerade nicht erreichbar ist.

| Vorhanden | Anmelden, Gruppen | Zentrale Gruppenrichtlinien |
|---|---|---|
| Active Directory | ja | ja |
| Samba AD | ja | ja |
| FreeIPA | ja | nein, FreeIPA hat keine. Mit Vertrauensstellung zu einem Active Directory vor dem Bau prüfen |
| Nur LDAP, ohne Kerberos | ja | nein, das Verzeichnis kennt sie nicht |

- Wo es keine zentralen Gruppenrichtlinien gibt, bleiben die Richtlinien am einzelnen PC (Y1) und die Geräteverwaltung. NyuOS sagt das schon beim Beitreten.
- FreeIPA ist [ausdrücklich kein Ersatz für Active Directory](https://www.freeipa.org/page/Windows_authentication_against_FreeIPA) und unterstützt Windows-PCs ohne Active Directory nicht. Wer Windows und NyuOS mischt, braucht also Active Directory, Samba AD oder später NyuOS Server.

**Drei Arten, alle vollwertig**

1. NyuOS-PCs in einer vorhandenen Domäne.
2. NyuOS und Windows gemischt, mit denselben Konten, Freigaben und Richtlinien.
3. Nur NyuOS: NyuOS Server führt die Domäne (Y3). Windows-PCs können auch dort beitreten.

Umsteigen geht schrittweise, PC für PC. Niemand muss alles auf einmal wechseln.

**Richtlinien für Windows gelten auch für NyuOS**

- NyuOS liest dieselben Gruppenrichtlinien vom Domänencontroller wie ein Windows-PC, über LDAP und die Freigabe SYSVOL: `Registry.pol`, Sicherheitsvorlagen, Einstellungen („Preferences“) und Skripte.
- Reihenfolge, Vererbung, Erzwingen, Filter und Vorrang sind [wie bei Windows](https://learn.microsoft.com/windows-server/identity/ad-ds/manage/group-policy/group-policy-processing): erst der PC selbst, dann Standort, Domäne und Organisationseinheit. WMI-Filter brauchen WMI, das vor dem Bau prüfen.
- Jede Richtlinie, zu der es in NyuOS etwas Passendes gibt, wirkt im selben Sinn.
- Gibt es nichts Passendes, wird sie nicht still verschluckt. Der Ergebnisbericht nennt sie mit Namen und Grund.
- `gpupdate` und `gpresult` gehen wie gewohnt.
- Eigene Richtlinien von NyuOS kommen als zusätzliche ADMX-Vorlage in dieselbe Verwaltung. Ein Administrator pflegt beides in der Konsole von Microsoft, Windows beachtet die fremden Werte nicht. Samba macht es [mit eigenen Vorlagen genauso](https://wiki.samba.org/index.php/Group_Policy). Die Vorlage ist ein Angebot, für den Beitritt braucht sie niemand.
- Widersprechen sich eine Richtlinie für Windows und eine für NyuOS, gewinnt die für NyuOS, weil sie genauer ist (Vorschlag). Offen ist, ob das auch gegen eine erzwungene Windows-Richtlinie gilt.

**Regel für alle Bauschritte:** Wer eine Einstellung baut, prüft, ob es dafür eine Windows-Richtlinie gibt, und wertet deren Schlüssel aus. Die Firma geht vor dem Benutzer, in den Einstellungen steht dann ein Schloss.

**Updates im gemischten Netz:** siehe Abschnitt 12, „Updates in Firmen“.

**Quellen und Lizenz**

- Nur öffentliche Beschreibungen, vor allem Microsofts Open Specifications: [MS-GPOL](https://learn.microsoft.com/en-us/openspecs/windows_protocols/MS-GPOL/62d12924-6252-4052-996f-161d2b9019f4) (Ablauf), [MS-GPREG](https://learn.microsoft.com/en-us/openspecs/windows_protocols/MS-GPREG/834da877-264f-4589-9b80-b6b012c8edc3) (`Registry.pol`), [MS-GPSB](https://learn.microsoft.com/en-us/openspecs/windows_protocols/MS-GPSB/6a07a06b-e628-4765-9d91-0d63ba47fdc0) (Sicherheit) und [MS-ADTS](https://learn.microsoft.com/en-us/openspecs/windows_protocols/MS-ADTS/d2435927-0999-4c62-8c6d-13ba31a52e1a) (Verzeichnis). Nachbauen ist danach erlaubt, Patente nennt Microsoft dort aber getrennt, das vor dem Bau prüfen.
- Freier Code: Samba steht unter [GPLv3](https://www.samba.org/samba/docs/GPL.html). Es bleibt getrennt vom Kernel (Abschnitt 7), die Lizenz wird vorher geprüft.
- NyuOS gibt sich nicht als Windows aus, um Prüfungen zu umgehen.

**Fertig ist Y1, wenn** eine Richtlinie aus dem eigenen Editor und eine aus einer fremden ADMX-Vorlage wirken, das Schloss zeigen und in `gpresult` stehen. **Fertig ist Y2, wenn** ein NyuOS-PC ohne Änderung am Server beitritt, die Anmeldung auch ohne Server geht und dieselbe Richtlinie auf Windows und NyuOS gleich wirkt. **Fertig ist Y3, wenn** ein Windows-PC und ein NyuOS-PC derselben Domäne auf NyuOS Server beitreten und ihre Richtlinien bekommen.

**Testen:** in VMs gegen Samba AD, FreeIPA und die Testversion eines echten Windows Server, auch gemischt mit einem Windows-PC: Beitritt, Anmelden ohne Server, dieselbe Richtlinie auf beiden Systemen, Ergebnisberichte vergleichen.

### Alle optionalen Windows-Features (Mini, 30.12.2026)

Alles, was man bei Windows unter „Windows-Features aktivieren oder deaktivieren“ und „Optionale Features“ dazuschalten kann, soll es auch in NyuOS geben. Die Liste stammt von einem echten Windows 11 Pro vom 30.12.2026, dazu die nachladbaren Features von Microsoft.

**Regeln**
- Ab Werk aus wie jede Zusatzfunktion. Einschalten geht in den Einstellungen unter „Apps › Zusatzfunktionen“, die Suche findet jede auch unter ihrem Windows-Namen. Was die Installation anbietet, steht in Abschnitt 15
- **Nichts wird vorgetäuscht:** Was noch nicht gebaut ist, steht als „noch nicht da“ und lässt sich nicht einschalten. `dism`, `Get-WindowsOptionalFeature` und WMI (`Win32_OptionalFeature`) melden denselben Stand
- `optionalfeatures.exe`, `dism /online /enable-feature`, `/add-capability` und `Enable-WindowsOptionalFeature` arbeiten mit den Namen von Windows, damit Installationsprogramme und Anleitungen gehen
- Einschalten zeigt Größe, was dafür mitkommt und ob ein Neustart nötig ist. Ausschalten räumt Dienst und Firewall-Regeln wieder weg
- **Eigener Ersatz für die RSAT-Werkzeuge (Mini, 31.12.2026):** Benutzer und Computer einer Domäne, Gruppenrichtlinien, DNS, DHCP, Zertifikate, Dateidienste, Failovercluster und Server-Übersicht. Jedes ist ein eigenes Extra, lädt sich mit einem Klick und erscheint als Seite im Admin Center. Die Suche findet sie auch unter ihrem Windows-Namen und als `dsa.msc`, `gpmc.msc` oder `dnsmgmt.msc`. Die Werkzeuge selbst sind von Microsoft und kommen nicht mit
- Kein Code und keine Dateien von Microsoft. Wo es gute freie Programme gibt, wird deren Lizenz geprüft und das Programm eingebaut statt neu geschrieben

| Gruppe | Features in Windows | In NyuOS | Stufe |
|---|---|---|---|
| Netzwerkwerkzeuge | Telnet-Client, TFTP-Client, einfache TCP/IP-Dienste | kleine eigene Programme. Hinweis: Telnet und TFTP verschlüsseln nicht | WF1 |
| Drucken | Print to PDF, Internetdruck, LPR-Anschluss, LPD-Dienst, XPS Document Writer, XPS-Anzeige | PDF und Internetdruck gehören zum Drucken, der Rest kommt dazu | WF1 |
| Alte Spiele | DirectPlay | eigene Bibliothek mit derselben Schnittstelle | WF1 |
| Medien | Medienfeatures, Windows Media Player Legacy | eigener Player, dazu die Schnittstellen, die alte Programme erwarten | WF1 |
| .NET | .NET Framework 3.5 und 4.8, WCF-Dienste und Aktivierung, Windows Identity Foundation | über Wine Mono, was dort fehlt, wird einzeln geprüft | WF1 |
| Suche | Windows Search, TIFF-IFilter | eigene Suche mit Texterkennung, dazu die Schnittstelle für fremde Filter | WF1 |
| SSH und Verwaltung | OpenSSH-Client (da), OpenSSH-Server, WMIC, RSAT | Server mit Schlüssel statt Kennwort, RSAT als eigene Werkzeuge im Admin Center, einzeln zum Nachladen (Mini, 31.12.2026) | WF2 |
| Dateifreigabe | SMB 1.0, Client für NFS, Arbeitsordner, Remotedifferenzialkomprimierung | NFS und Arbeitsordner ja. SMB 1.0 nur für einzelne alte Geräte im eigenen Netz und mit klarer Warnung, weil es unsicher ist | WF2 |
| Dateien nach Bedarf | Windows Projected File System | braucht auch Git für sehr große Repos, passt zur Cloud-Ansicht in „Dateien“ | WF2 |
| Webserver | IIS mit allen Teilen: HTTP, ASP, ASP.NET, CGI, ISAPI, WebDAV, WebSockets, Protokolle, FTP-Server, Verwaltung, WAS | Webserver mit Seite im Admin Center. `web.config` und `applicationHost.config` werden gelesen, nur aus dem eigenen Netz erreichbar, bis man es öffnet | WF3 |
| Nachrichten | Message Queuing (MSMQ) mit allen Teilen | eigener Dienst mit derselben Schnittstelle | WF3 |
| Verzeichnis | AD Lightweight Directory Services | LDAP-Dienst, zusammen mit den Domänen (D1) | WF3 |
| Überwachung | Sysmon | schreibt ins Ereignisprotokoll, liest dieselben Regeldateien | WF3 |
| Fester Einsatz | Sperrmodus für Geräte, Shell-Startprogramm, Tastaturfilter, einheitlicher Schreibfilter, eigene Anmeldung, Start ohne Logo | Kioskmodus: ein Programm im Vollbild, gesperrte Tasten, nach dem Neustart ist alles wie vorher | WF3 |
| Schule | MultiPoint-Connector und -Manager | mehrere Arbeitsplätze ansehen und steuern, nur mit sichtbarem Hinweis dort | WF4 |
| Netzwerk im Rechenzentrum | Data Center Bridging, SMB Direct | braucht passende Netzwerkkarten | WF4 |
| Abgeschottet | Windows-Sandbox, Container, Application Guard | Wegwerf-Desktop. Bis zum eigenen Hypervisor vielleicht schon ein Bereich auf Grundlage der AppContainer, dann auch so benannt | mit HV3 |
| Virtuelle Maschinen | Hyper-V samt Verwaltung und PowerShell, VM-Plattform, Hypervisor-Plattform, überwachter Host, Gerätetreiber für den Gastkern | entfernte Server verwalten ab HV1, eigener Hypervisor ganz am Ende | HV1–HV3 |
| Linux | Windows-Subsystem für Linux | Schicht für Linux-Programme (Etappe 11), WSL 2 erst mit dem Hypervisor | Etappe 11 |
| Remotedesktop | Anwendungsserver | einzelne Programme aus der Ferne, nach RD2 | nach RD2 |
| Nachladbar | Fax und Scan, Drahtlose Anzeige, Grafiktools, Schrittaufzeichnung, Sprachpakete mit Handschrift, Texterkennung, Vorlesen und Spracheingabe, zusätzliche Schriften | Scannen gehört zum Drucken. Drahtlose Anzeige braucht WLAN (PM3 and ST5, section 12). Schriften nur freie | WF2 |

- **WF1** schnell und oft gebraucht, dazu die Seite selbst und die Befehle. **WF2** Alltag in Firma und Entwicklung. **WF3** Dienste und fester Einsatz. **WF4** selten
- Mit WF1 kommt die Seite „Zusatzfunktionen“. Der Entwurf ist vom 31.12.2026 und freigegeben (Mini, 31.12.2026). „Virtuelle PCs“ heißt darin „Cove“ und wird als Hypervisor für VMs und Container beschrieben: `entwuerfe/2026-12-31/zusatzfunktionen*.png` in NyuOS-Design. Sie zeigt Gruppen mit einem Satz Erklärung statt einer Liste aus 130 Namen, den Windows-Namen findet man in den Einzelheiten
- Im Test: Jeder Name aus Windows ist bekannt und meldet entweder „da“, „aus“ oder „noch nicht da“. Kommt mit einem neuen Windows etwas dazu, fällt es beim Vergleich auf

### Alle Snap-ins von Windows im Admin Center (Mini, 30.12.2026)

Eine eigene MMC gibt es nicht. Was Windows dort ab Werk mitbringt, wird eine Seite im Admin Center. Der gewohnte Name (`devmgmt.msc` und so weiter) öffnet gleich die richtige Seite, auch aus der Suche und mit `mmc.exe` davor. Die Namen sind am 30.12.2026 auf Windows 11 Pro nachgesehen.

| Windows | Seite im Admin Center | Stand |
|---|---|---|
| `services.msc` | Dienste | gebaut |
| `eventvwr.msc` | Ereignisse | gebaut |
| `lusrmgr.msc` | Benutzer und Gruppen | gebaut, Aufruf mit diesem Namen prüfen |
| `devmgmt.msc` | Geräte-Manager | Stand im Abschnitt „Admin Center“ |
| `diskmgmt.msc` | Datenträger | geplant, eigener Abschnitt |
| `taskschd.msc` | Geplante Aufgaben | offen, die Aufgaben selbst laufen schon über `taskschd`. Einzelheiten unter „Aufgabenplaner und Automationen“ |
| `certmgr.msc`, `certlm.msc` | Zertifikate, eigene und die vom PC | offen |
| `WF.msc` | Firewall mit Regeln | offen, siehe „Erweiterte Firewall“ |
| `fsmgmt.msc` | Freigaben, Sitzungen, offene Dateien | offen |
| `perfmon.msc` | Leistung, mit Aufzeichnung über Zeit | offen, der Systemmonitor zeigt schon das Aktuelle |
| `gpedit.msc`, `secpol.msc`, `rsop.msc` | Richtlinien, samt „was gilt hier und woher kommt es“ | offen, nur Richtlinien, die in NyuOS etwas tun |
| `printmanagement.msc` | Drucker und Warteschlangen | offen |
| `virtmgmt.msc` | Hyper-V auf anderen Servern | offen, nächster Abschnitt |
| `tpm.msc` | Sicherheitschip | offen, nach E4 |
| `comexp.msc` | Komponenten (COM) | offen, für Fachleute, weit hinten |
| `WmiMgmt.msc` | WMI | offen, braucht WMI |
| `azman.msc` | Autorisierung | weit hinten, kaum genutzt |
| `compmgmt.msc` | Übersicht des Admin Centers | offen |

- Auch andere PCs und Server lassen sich damit verwalten, wenn man dort Administrator ist
- Reihenfolge: Aufgaben, Zertifikate, Firewall, Freigaben, Datenträger, Leistung, Richtlinien, Drucker, dann der Rest
- Snap-ins fremder Hersteller bleiben ein eigener, späterer Schritt

### Hyper-V-Server verwalten (Mini, 30.12.2026)

NyuOS verbindet sich mit Servern und PCs, auf denen Hyper-V läuft. Einen eigenen Hypervisor braucht es dafür nicht.

- **HV1:** Server hinzufügen und seine VMs sehen: Zustand, Prozessor, Speicher, Laufzeit. Starten, herunterfahren, anhalten, Prüfpunkte anlegen und zurückgehen. Mehrere Server in einer Liste
- **HV2:** Bildschirm einer VM öffnen, auch bevor ihr System läuft. Das geht über RDP und baut auf RD1 auf
- **HV3:** VMs anlegen und ändern: Speicher, Prozessoren, Datenträger, Netz, virtuelle Switches. Exportieren, verschieben, Replikat
- **Weg:** die Verwaltung von Windows aus der Ferne (WinRM) mit den WMI-Klassen von Hyper-V. Vorher nachlesen, was davon beschrieben ist und wie die Anmeldung im Firmennetz läuft (Kerberos)
- **Schutz:** nur verschlüsselt und mit Anmeldung, Kennwörter im Speicher aus P2. Ausschalten und Löschen fragt nach und nennt die VM beim Namen
- Später mit derselben Oberfläche auch Proxmox und andere
- **Fertig ist HV1, wenn** man auf einem echten Hyper-V-Server eine Test-VM starten, sichern und zurücksetzen kann

**Eigene VMs auf NyuOS** kommen erst ganz weit hinten (Mini: „ganz, ganz später“), denn das brauchen vor allem Fachleute. Dazu gehören dann ein eigener Hypervisor mit VT-x und AMD-V, die Windows Hypervisor Platform für andere Programme, WSL 2 und Docker Desktop. Docker Desktop wartet also darauf oder läuft über die Linux-Schicht aus Etappe 11.

**Cove: VMs und Container in einem (Mini, 31.12.2026):** eine Mischung aus Proxmox, Kata Containers und Firecracker, auf dem eigenen Hypervisor. Kommt mit ihm, also ganz weit hinten.

- **Ein Programm für beides:** VMs und Container in einer Liste, mit denselben Knöpfen für Starten, Anhalten, Prüfpunkte, Netz, Speicher und Konsole. Server mit Hyper-V aus HV1 stehen in derselben Liste
- **Jeder Container in einer eigenen kleinen VM,** mit eigenem kleinem Kern und nur den nötigsten Geräten. So reißt eine Lücke im Container nicht gleich den PC auf. Wer mehr Tempo braucht, lässt eigene, vertraute Container ohne VM auf der Linux-Schicht laufen
- **Offene Formate:** Abbilder und Verzeichnisse nach OCI, dazu die Schnittstelle von Docker, damit `docker`, Compose und VS Code damit arbeiten. Docker Desktop wird dann für das meiste nicht mehr gebraucht
- **Für getrennte Bereiche (Abschnitt 17):** Büro oder Firma laufen auf Wunsch in so einer kleinen VM
- **Hyper-V zum Vergleich:** Container mit eigener VM kann es unter Windows auch, verwaltet werden sie aber getrennt von den VMs
- **Name: Cove** (Mini, 31.12.2026), also eine kleine geschützte Bucht. Vor der Veröffentlichung noch prüfen, ob er frei ist. „Harbor“ ging nicht, so heißt schon ein bekanntes [Verzeichnis für Container](https://goharbor.io/). Wer „Hyper-V“ sucht, findet Cove
- **Entwurf:** `entwuerfe/2026-12-31/cove*.png` in NyuOS-Design, mit Minis Wünschen vom 31.12.2026. Mini gefällt Cove so (31.12.2026), der letzte Wunsch dazu waren die einzelnen Abbilder, eingezeichnet am selben Tag
- **Nicht ab Werk dabei (Mini, 31.12.2026):** Cove ist eine Zusatzfunktion. Es kommt erst dazu, wenn man es will oder getrennte Bereiche einrichtet
- **Abbilder (Mini, 31.12.2026):** Bei jedem steht, ob es läuft, zu einem ausgeschalteten Container oder Stapel gehört oder unbenutzt ist, und von wem es gebraucht wird. Jedes lässt sich einzeln löschen, über den Knopf oder per Rechtsklick. Ist es in Benutzung, sagt Cove das vorher. „Unbenutzte löschen“ lässt Abbilder ausgeschalteter Stapel stehen
- **Zahlen erklären sich selbst:** Türkis ist gerade benutzt, Grau ist zugeteilt und noch frei. Das steht als Legende dabei. Kerne und Speicher lassen sich ziehen oder eintippen, auch „512 MB“
- **Bildschirm einer VM:** in Cove, in einem eigenen Fenster oder als Vollbild auf dem ganzen Bildschirm. Im Vollbild zeigt die Maus am oberen Rand eine Leiste. Fenster zu heißt nur Fenster zu, die VM läuft weiter
- **Ausschalten in zwei Stufen:** „Herunterfahren“ beendet sauber, über den Gastdienst oder sonst über ACPI. „Sofort ausschalten“ ist wie Stecker ziehen und fragt vorher nach
- **Prüfpunkte** bekommen beim Anlegen einen Namen und lassen sich jederzeit umbenennen
- **USB:** Jedes Gerät wird einzeln ausgewählt, ab Werk ist keins dabei. Ein durchgereichtes Gerät gehört nur der VM, bis man es zurückholt. Die einzige Tastatur und Maus bleiben am PC
- **Gastdienste:** Cove spricht mit dem [Gastdienst von QEMU](https://www.qemu.org/docs/master/interop/qemu-ga-ref.html): herunterfahren, Uhr stellen und Laufwerke kurz einfrieren, damit Prüfpunkte sauber sind. Bei Windows kommen die virtio-Treiber dazu. Beim Installieren aus einer Windows-ISO richtet Cove beides von selbst mit ein, abwählbar
  - **Lizenz:** Die Treiber stehen unter einer [freien Lizenz nach Art von BSD](https://raw.githubusercontent.com/virtio-win/kvm-guest-drivers-windows/master/LICENSE), der Gastdienst wird als eigenes Paket geführt, seine Lizenz vor dem Beilegen am Quelltext prüfen
  - **Unterschrift:** Die öffentlichen Treiber sind [für Windows 10 und neuer von Microsoft bestätigt, aber nicht WHQL-geprüft](https://github.com/virtio-win/virtio-win-pkg-scripts/blob/master/README.md). Ältere sind nur testsigniert, mit Secure Boot laden sie eventuell nicht. Ausprobieren, bevor wir es versprechen
- **Neue VM:** ein fertiges Linux laden (Debian, Ubuntu, Fedora, Arch, Alpine), eine Datei auswählen (ISO, VHDX, QCOW2, VMDK) oder aus einer Vorlage. Windows lädt Cove nicht, die ISO und die Lizenz bringt man selbst mit (Mini, 31.12.2026)
- **Vorlagen (Golden Images):** Aus einer eingerichteten VM wird eine Vorlage, daraus entstehen in Sekunden neue. Jede bekommt eigenen Namen, eigene Kennung und eigene Schlüssel, bei Windows über Sysprep. Gleiche Daten liegen nur einmal auf dem Laufwerk, die Vorlage selbst ändert sich nie. Dateien darin prüft der Mensch, Cove kann Persönliches nicht sicher erkennen
  - **Später über mehrere Server (Mini, 31.12.2026):** Eine Vorlage liegt auf einem Server und lässt sich auf andere Cove-Server verteilen, einzeln oder auf alle. Übertragen wird nur, was dort noch fehlt, verschlüsselt und mit Prüfsumme. Jede Vorlage hat einen Stand, und man sieht, welcher Server welchen hat. Bestehende VMs ändern sich dadurch nie
  - **Mit Hyper-V-Servern** geht es als Kopie im Format VHDX, nur zwischen passenden VM-Arten (Generation 1 oder 2). Das setzt HV3 voraus und wird vorher an einem echten Server ausprobiert
- **LXC:** neben Diensten wie bei Docker auch kleine ganze Linux-Systeme, ab Werk ebenfalls in einer eigenen kleinen VM. [LXC steht größtenteils unter LGPL-2.1 oder neuer](https://linuxcontainers.org/lxc/introduction/). Der [Server mit fertigen Systemen](https://images.linuxcontainers.org/) ist laut Seite für Incus und LXC gedacht, deshalb vorher fragen oder direkt von den Distributionen laden
- **Stapel aus einer Compose-Datei (Mini, 31.12.2026):** Datei auswählen, ins Fenster ziehen oder den Text einfügen. Cove liest sie und zeigt vor dem Anlegen, welche Dienste, Abbilder und Ports daraus entstehen, welche Werte aus `.env` fehlen und was auffällt, zum Beispiel volle Rechte oder Zugriff auf die Docker-Schnittstelle. Steht etwas darin, das Cove nicht kann, sagt es das und lässt es nicht still weg. Die eigene Datei bleibt unverändert
- **Quellen für Abbilder:** Suche in Docker Hub und Quay, GHCR nach vollem Namen oder Benutzer (eine Suche über alles bietet GHCR nicht), dazu eigene Registries, je Quelle abschaltbar und mit Anmeldung. Kennwörter liegen im Speicher aus P2
- **Rezepte aus der Community (Mini, 31.12.2026):** so einfach wie die Community-Skripte für Proxmox, aber ohne Skript. Ab Werk aus und dann auch nicht zu sehen
  - Ein Rezept ist eine Datei, die nur beschreibt, was Cove anlegt: Abbilder, VMs, Netze, Ports, Ordner und Fragen an den Benutzer. Auf dem PC selbst führt es nie etwas aus, alles läuft in einer eigenen kleinen VM
  - Vor dem Anlegen steht da, was entsteht und was es zusätzlich darf, zum Beispiel ins Heimnetz. Abbilder sind mit ihrer Prüfsumme festgeschrieben, Rezepte sind unterschrieben und haben einen Verlauf
  - Cove prüft Herkunft, Adressen, verlangte Rechte, absichtlich unleserlichen Text und bekannte Schadsoftware (Virenschutz). Auffällige legt es nicht an. Gut Verstecktes findet so eine Prüfung nicht, deshalb steht „Nichts Auffälliges gefunden“ und nie „Sicher“
  - Ein neuer Stand eines Rezepts gilt nie von selbst. Cove zeigt, was sich ändert, und fragt
- **Doku:** Jeder Schritt gilt erst als fertig, wenn Anleitung und Technik im Wiki stehen, in beiden Sprachen: VM anlegen, Netze, Prüfpunkte, Vorlagen, USB, Gastdienste, Rezepte schreiben
- **Schritte:** VC1 kleinste VM mit einem Linux-Kern, VC2 Container darin aus einem OCI-Abbild, VC3 gemeinsames Programm mit Fenster, Vollbild und Prüfpunkten, VC4 Schnittstelle von Docker und Quellen, VC5 Bereiche in VMs, VC6 Gastdienste, Windows-Gäste, USB und Vorlagen, VC7 LXC, VC8 Rezepte, VC9 Vorlagen über mehrere Server

### Visualizer im Player (Mini, 30.12.2026)

Wie früher im Windows Media Player, aber modern, so wie bei NCS.

- Acht Stile: Cover, Ring, Strahlen, Kugel, Balken, Wellen, Tunnel, Sterne. Taste V wechselt
- In der Mitte das Cover, ein eigenes Logo, das NyuOS-Zeichen oder nichts. Ein Bild lässt sich einfach hineinziehen. PNG und SVG mit durchsichtigem Rand
- Farben vom Cover, vom Akzent oder weiß. Hintergrund aus Farbe, Schwarz oder einem eigenen Bild
- Regler für Ausschlag, Weich und Leuchten, dazu Pulsieren im Takt und der Titel
- „Sanft“ ist ab Werk an und verhindert Blitzen, wichtig bei lichtempfindlicher Epilepsie. Bei „weniger Bewegung“ zeigt der Player von selbst das Cover
- Echte Werte aus dem Ton: Frequenzen in Bändern nach Gehör, Schlag aus dem Bass. Es wird nach der Ausgabeverzögerung verschoben, auch bei Bluetooth, damit Bild und Ton zusammenpassen
- Gezeichnet auf der Grafikkarte, mit so vielen Bildern, wie der Bildschirm schafft. Ist das Fenster verdeckt oder klein, ruht er
- **Entwurf freigegeben am 30.12.2026,** alle acht Stile: `entwuerfe/2026-12-30/player-visualizer-*.png` in NyuOS-Design
- **Als Widget auf dem Schreibtisch (Mini, 30.12.2026, Entwurf freigegeben):** jeder Stil auch ohne Player, frei in Größe und Lage, mit durchsichtigem Hintergrund, auf Wunsch über den ganzen Schreibtisch hinter den Symbolen
  - Es zeigt den Musik-Kanal vom Mixer. Sind keine Kanäle an, zeigt es allen Ton zusammen. Ein anderer Kanal oder ein einzelnes Programm lässt sich wählen
  - Das Mikrofon kommt nie hinein, außer man wählt es
  - Der Ton verlässt den Mixer dafür nicht: das Widget bekommt nur die Stärke der Frequenzen, keine Aufnahme
  - Bei Stille blendet es sich aus. In Spielen, bei Vollbild, verdeckt und im Akkubetrieb ruht es
- **Als Video speichern:** quer, quadrat oder hochkant, 1080p oder 4K mit 60 Bildern, Musik dabei. Hängt am Video-Encoder (9.2a)
- Geht auch mit dem Ton des ganzen PCs, zum Beispiel für Spotify, und als eigenes Fenster ohne Rand für OBS
- Später eigene Stile als Zusatz: eine kleine Datei mit einem Shader, abgeschottet ausgeführt
- **Fertig, wenn** Bild und Schlag bei Boxen und AirPods Pro sichtbar zusammenpassen und 60 Bilder in 4K gehalten werden

### Datenträger und Abbilder im Admin Center (Wunsch vom 26.12.2026)

Zwei Werkzeuge mit Oberfläche: **Datenträger** kann alles, was AOMEI Partition Assistant kann, **Abbilder und Reparatur** alles, was DISM kann. Beide gibt es auch als Befehl (`diskpart`, `dism`), damit Skripte laufen. Verglichen mit der [Funktionsliste von AOMEI](https://www.diskpart.com/compare-edition.html) und Microsofts [DISM-Beschreibung](https://learn.microsoft.com/windows-hardware/manufacture/desktop/dism-reference--deployment-image-servicing-and-management), Stand 26.12.2026. Entwurf `datentraeger-abbilder.png`, freigegeben am 26.12.2026.

**Datenträger**

- **Partitionen:** anlegen, löschen, formatieren, vergrößern, verkleinern, verschieben, zusammenführen, teilen, freien Platz auf andere verteilen, an 4K ausrichten. Buchstabe, Name, Art und Seriennummer ändern. Schnell aufteilen mit Vorlagen.
- **Datenträger:** einrichten, MBR neu schreiben, Dynamische Datenträger von Windows verwalten und umwandeln.
- **Umwandeln ohne Datenverlust:** FAT32 und NTFS, MBR und GPT auch beim Systemdatenträger, primäre und logische Partitionen.
- **Klonen:** Partition, Datenträger, Systemdatenträger, Umzug von NyuOS auf eine neue SSD.
- **Zustand:** SMART-Werte, Temperatur, Tempo messen, defekte Stellen suchen, Dateisystem prüfen, defragmentieren (bei SSDs stattdessen TRIM).
- **Platz schaffen:** Datenmüll, große und doppelte Dateien, Programme auf ein anderes Laufwerk verschieben. Die Übersicht gibt es schon unter „Speicherplatz“ und wird mitbenutzt.
- **Retten und vernichten:** gelöschte Dateien und Partitionen wiederherstellen, Dateien, Partitionen und ganze Datenträger sicher löschen. Bei SSDs mit dem Löschbefehl des Laufwerks, denn Überschreiben allein reicht dort nicht.
- **Start:** Start reparieren, UEFI-Einträge ordnen, Rettungsstick erstellen, Werkzeuge in die Rettungsumgebung einbauen, NyuOS auf einem USB-Laufwerk zum Mitnehmen.
- **Außerdem:** virtuelle Datenträger (VHD, VHDX), Verschlüsselung samt BitLocker-Laufwerken, eine tragbare Fassung des Werkzeugs. Benutzer und Gruppen hat das Admin Center schon.

**Abbilder und Reparatur**

- **Abbilder** (WIM, ESD, SWM, FFU, VHD, VHDX): Inhalt anzeigen, erstellen, ergänzen, aufspielen, einbinden, Änderungen übernehmen oder verwerfen, wieder einbinden, aufräumen, exportieren, teilen, verkleinern, einzelne löschen.
- **Laufendes System oder eingebundenes Abbild:** Pakete und Updates, Funktionen ein- und ausschalten, Funktionen nachladen, Treiber hinzufügen, entfernen und sichern, vorinstallierte Apps, Sprache und Region, Edition, Standardprogramme, Antwortdateien.
- **Reparieren:** prüfen, ob Systemdateien beschädigt sind, und aus einer geprüften Quelle ersetzen, alte Fassungen aufräumen, hängengebliebene Änderungen zurücknehmen.
- **Für NyuOS und für Windows:** Dieselben Handgriffe gelten für NyuOS-Abbilder mit `.nyupkg`-Paketen. Windows-Abbilder lassen sich lesen, erstellen und aufspielen. Ob Windows-Updates darin sauber einzubauen sind, muss sich erst zeigen, denn dafür braucht es Windows' eigene Regeln für Komponenten.

**Änderungen am laufenden System**

- **Sofort geht,** was nichts verschiebt, das gerade benutzt wird: freien Platz direkt hinter `C:` anhängen, andere Partitionen, Prüfen, Abbilder.
- **Mit Neustart geht** alles, was die Partition von NyuOS verschiebt, verkleinert oder umwandelt. Die Schritte werden vorgemerkt und laufen beim nächsten Start in der Rettungsumgebung, bevor `C:` in Benutzung ist, mit Fortschritt auf dem Bildschirm.

**Regeln**

- Nichts passiert beim Klicken. Alle Schritte sammeln sich in einer Liste, mit Bild vorher und nachher, und starten erst mit „Anwenden“. Bis dahin lässt sich jeder zurücknehmen.
- Vor jedem Löschen stehen Name, Größe und Inhalt des Datenträgers da. Ohne Administratorrechte geht nichts.
- **Stromausfall:** Jeder Schritt führt Buch, sodass er danach weitergeht oder zurückgeht. Geprüft wird das in der VM durch Abschalten an jeder Stelle. Vorher kommt kein Verschieben in eine Fassung für andere.
- Schreiben auf rohe Datenträger darf nur dieses Werkzeug, nicht jedes Programm mit Administratorrechten.
- **Abweichung: Kennwort zurücksetzen.** AOMEI hebelt damit fremde Anmeldungen aus. Bei NyuOS geht das nur mit Wiederherstellungsschlüssel oder durch einen Administrator, sonst wäre jede Anmeldung wertlos.
- Der „Windows 11 Update Checker“ entfällt. An seiner Stelle steht, ob der PC für NyuOS geeignet ist.

**Reihenfolge**

1. Ansehen, Zustand, Anlegen, Löschen, Formatieren und Buchstaben, zuerst für weitere Datenträger. Das geht mit dem heutigen FAT32.
2. VHD und WIM lesen, erstellen und einbinden, Klonen, Systemdateien prüfen.
3. Mit 8.2 und 8.3: NTFS, das eigene Dateisystem, Verschieben und Verkleinern, die Rettungsumgebung und damit alles am Systemdatenträger.
4. Danach Retten, Umwandeln, Dynamische Datenträger, Verschlüsselung und Laufwerke zum Mitnehmen.

### Encrypted drives and BitLocker (Mini, 2 January 2027)

Mini: if somebody steals the laptop, they must not get at the data. And „vorhandene BitLocker-Laufwerke auch lesen und entsperren können, also so wie Linux zum Beispiel“. Nothing is built.

**Our own encryption for the drive of NyuOS**

- **Everything except the small start part is encrypted,** also swapped memory and hibernation (I2). AES-XTS with 256 bits per key, done by the processor. What that costs is measured and published
- **We write the code, but do not invent a format.** Proposal: LUKS2, which is described openly. Then a Linux stick can rescue the data if NyuOS is broken. The password is made slow to guess with Argon2id
- **Only one sign-in, as with Windows 11 (Mini, 2 January 2027, replaces the PIN at start as the usual way):** the TPM chip gives the key by itself to an unchanged, signed start. The PC goes straight to the normal sign-in, nothing else is asked
  - **Without a TPM** one password at the very start opens the drive and signs in as well, so it is asked once here too
  - **More protection, off at first:** an additional PIN at start, or a security key. The settings say what it is for: it also helps against somebody who takes the whole PC and has the equipment to read the chip's answer or the memory
  - **What the usual way protects, in plain words:** a drive that was taken out, and starting from a foreign stick. On the started PC it is the sign-in that protects. So it must hold: wrong PINs are counted by the chip, and ports that reach into memory stay shut before the sign-in (IOMMU)
  - **If something about the PC changed (Mini, 2 January 2027: nobody wants to type a long code after a BIOS update):**
    1. Mostly nothing is asked. The key is tied to a signed start, not to every detail of the firmware. Microsoft describes [the same difference](https://learn.microsoft.com/windows/security/operating-system-security/data-protection/bitlocker/faq): a drive that relies on Secure Boot (PCR 7) gets through firmware updates, one tied to the whole firmware asks for the recovery key
    2. If it does not fit any more but the chip is the same, **the usual PIN or password of the sign-in is enough**. This is a second way into the chip, which counts wrong tries and blocks. If Secure Boot is off, NyuOS says before that somebody could read along
    3. Only with a new or emptied chip (a new mainboard for example), or after too many wrong tries, the recovery key is needed
  - **Recovering is scanning:** hold the QR code in front of the camera, or plug in the stick. Only if neither works, type **eight words**, completed after three or four letters. That needs the camera in the start part, so a driver for USB cameras there. Without a camera the stick comes first
- **Recovery key:** a random number of about 104 bits, slowed down with Argon2id, as a QR code and as eight words from a list of 8192. Always both together, wherever it is kept, and "try it now" scans it once. Shown once, to print, write down or save on a stick, and NyuOS checks that it was kept. **NyuOS never sends it anywhere by itself,** you decide where it goes. Without password and recovery key the data is gone for good, nobody can help, we neither. That is said before switching it on
- **Put the recovery key somewhere quickly (Mini, 2 January 2027: „zum Beispiel auf dem Handy ablegen“).** "Where do you want to keep it?", several are possible:
  - **Phone:** scan a code on the screen with the camera. It holds only the key and the name of the PC as text, no address, so nothing goes through a network and no app is needed. Best kept in the password app of the phone. NyuOS advises against a photo, because photos often end up in a cloud. Once phone pairing exists, one tap is enough, encrypted from device to device
  - **Password manager** on this PC, if it also exists on another device. **USB stick** as a file. **NAS** or another device of your own. **Printing** and writing down
  - NyuOS refuses the encrypted drive itself, as the key would be locked in with everything else, and points that out for a password manager that exists on this PC only
  - The settings show where it was put and when, never the key itself. "Keep it again" makes a new key if wanted, the old one is invalid then
- **During setup** NyuOS asks, and recommends it on laptops. Later it can be switched on and off while working, and a power failure in between loses nothing
- **Changes to the start:** the TPM only gives the key to a start that is signed and unchanged. Updates of NyuOS and of the firmware prepare for that beforehand, so that nobody suddenly has to look for the recovery key
- **While the PC sleeps the key stays in memory.** On laptops NyuOS can hibernate after some hours, then it is gone from there. A switched on, unlocked laptop is protected by the lock screen only
- **USB sticks and other drives** can be encrypted in the same way
- The rescue system can unlock the drive too

**BitLocker drives from Windows**

- NyuOS recognizes them in "Dateien" with a lock and asks for the **password or the 48-digit recovery key** (this length is given by the format, it can be scanned too if NyuOS made a code of it), or takes a key file from a stick. Also BitLocker To Go on USB sticks
- **Drives that only the TPM unlocks** always need the recovery key in NyuOS, because the chip gives the key to Windows only. NyuOS explains where it can be found
- First **reading only**, writing once NTFS writing has proven itself (8.2c). All common kinds: AES-XTS and AES-CBC with 128 and 256 bits, the old one with Elephant diffuser after that
- The key stays in memory until the drive is removed, "remember on this PC" only if wanted and protected by your account. NyuOS never changes the protection of the Windows drive
- **Source:** the format is understood from public work, Linux reads it with `cryptsetup`. Before taking any code from there check its licence. Nothing of Microsoft is copied, and a lock without its key is not got around

| No. | Step | Depends on |
|---|---|---|
| VL1 | Clickable mockup: switching on, recovery key, unlocking at start, BitLocker drive in "Dateien". **Approved by Mini on 2 January 2027, build it exactly like that** | done |
| VL2 | AES-XTS and Argon2id in `os/krypto`, checked with the official test values | nothing |
| VL3 | Read BitLocker drives with password and recovery key | VL2, reading NTFS (8.2c) |
| VL4 | Encrypted drive of our own, unlock with password and recovery key | VL2, Btrfs (8.2b) |
| VL5 | Encrypt the drive NyuOS starts from, during setup and later | VL4, 8.3 |
| VL6 | The TPM unlocks by itself up to the sign-in (the usual way). After that the additional PIN and the security key | VL5, TPM (E4), signed and measured start |
| VL7 | Write to BitLocker drives | VL3, writing NTFS |

VL3 is done when drives made on a real Windows 11 open with both ways, every file has the same checksum, and a wrong key is refused. VL5 is done when the drive in another PC shows nothing readable, and a power failure while encrypting loses nothing. Before the first public version somebody from outside should look at it.

### Startmanager, abgesicherter Start und Rettungssystem (Wunsch vom 26.12.2026)

Vorbild sind der Startmanager und die [Wiederherstellungsumgebung von Windows](https://learn.microsoft.com/windows-hardware/manufacture/desktop/windows-recovery-environment--windows-re--technical-reference) mit allen ihren Werkzeugen. Entwurf `start-rettung.png`, freigegeben am 26.12.2026.

**Startmanager**

- Ausgebaut wird das vorhandene Startprogramm `os/boot`. Im Alltag startet NyuOS ohne Menü. Es erscheint auf Tastendruck, bei mehreren Systemen, nach Fehlstarts oder wenn man es so einstellt.
- **Zur Wahl stehen** NyuOS, die vorige Fassung nach einem Update, das Rettungssystem, andere Laufwerke, die UEFI-Einstellungen, Windows und Linux.
- **Windows daneben:** Unser Startmanager ruft den von Microsoft auf und bildet ihn nicht nach. Bei BitLocker trägt er Windows stattdessen für den nächsten Start im UEFI ein und startet neu, sonst fragt Windows nach dem Wiederherstellungsschlüssel. Vorhandene Starteinträge bleiben unangetastet.
- **Einstellbar** sind Reihenfolge, Vorgabe und Wartezeit, in den Einstellungen und mit `bcdedit` und `msconfig` für das, was es bei uns gibt.
- **Secure Boot:** Startmanager, Kernel und Rettungssystem sind signiert, und jeder prüft den nächsten. Solange unsere Signatur auf PCs nicht anerkannt ist, muss Secure Boot aus sein. Das zu ändern gehört zu 8.5.

**Abgesicherter Start**

- Drei Arten wie bei Windows: minimal, mit Netzwerk, mit Eingabezeile. Es laufen nur eigene Treiber und Dienste, nichts aus dem Autostart, einfache Grafik. „Abgesichert“ steht dabei immer sichtbar auf dem Schreibtisch.
- **Dazu die übrigen Starteinstellungen:** Startprotokoll, niedrige Auflösung, kein automatischer Neustart nach einem Absturz, Kernel-Fehlersuche, unsignierte Treiber für genau einen Start.
- Anmeldung, Rechte und Firewall gelten auch hier. Fremde Virenscanner bleiben aus, unser Schutz nicht.

**Rettungssystem**

- Es liegt auf einer eigenen Partition direkt hinter `C:` und startet ganz in den Arbeitsspeicher. So läuft es auch, wenn `C:` kaputt ist, und kann `C:` umbauen. Dasselbe gibt es als USB-Stick.
- **Von selbst startet es** nach zwei Fehlstarts, nach zwei Abstürzen kurz nach dem Start oder wenn eine Signatur nicht stimmt. Direkt nach einem Update startet stattdessen zuerst die vorige Fassung, das Rettungssystem kommt erst, wenn auch die nicht hilft oder fehlt. Von Hand geht es über die Einstellungen, Umschalt und „Neu starten“ oder das Startmenü.

| Werkzeug | Was es macht |
|---|---|
| Start reparieren | Startdateien, UEFI-Eintrag, Partitionstabelle und Dateisystem prüfen und richten, mit Bericht, was es war |
| Vorige Fassung | das letzte Update zurücknehmen |
| Changes and suspicion | see what changed last, take back a single driver or update (UF5) |
| Wiederherstellungspunkte | System und Einstellungen auf einen früheren Stand, eigene Dateien bleiben |
| Zurücksetzen | NyuOS neu aufsetzen, wahlweise mit eigenen Dateien oder ohne, aus der Partition oder frisch aus dem Netz |
| Sicherung zurückspielen | den ganzen PC von NAS, Festplatte oder Server (Z2, Abschnitt 12, „Sicherung“) |
| Systemdateien prüfen | beschädigte aus geprüfter Quelle ersetzen |
| Datenträger | das Werkzeug aus „Datenträger und Abbilder“ |
| Dateien retten | eigene Dateien auf ein anderes Laufwerk kopieren |
| Arbeitsspeicher testen | wie die Speicherdiagnose von Windows |
| Virensuche | ohne dass die Schadsoftware läuft, siehe Abschnitt 19 |
| Hilfe aus dem Netz | nach einer bekannten Lösung für das Startproblem sehen, nur mit Zustimmung |
| Eingabezeile, Ereignisse | mit `bootrec`, `bcdedit`, `reagentc`, `sfc`, `chkdsk`, `diskpart` und `dism` |

**Regeln**

- **Wer an Dateien oder Konten will, meldet sich als Administrator an** oder gibt den Wiederherstellungsschlüssel ein. Windows 11 verlangt das für die meisten Werkzeuge nicht mehr, wir schon. Start reparieren und die vorige Fassung gehen ohne.
- Ohne verschlüsselten Datenträger schützt das nicht vor jemandem mit eigenem USB-Stick. Das sagt die Einrichtung offen.
- Das Netz ist aus, bis ein Werkzeug es braucht.
- Das Rettungssystem bekommt eigene Updates. Die alte Fassung wird erst ersetzt, wenn die neue einmal gestartet ist.
- **Tests in der VM:** Startdateien, Partitionstabelle, Kernel und Dateisystem einzeln zerstören und nachsehen, ob das System von allein wieder hochkommt. Dazu Stromausfall mitten in der Reparatur.

**Reihenfolge**

1. Startmenü, Zählen der Fehlstarts und abgesicherter Start. Das geht schon in der VM.
2. Mit 8.2 und 8.3: Partition, Rettungsstick, vorige Fassung, Start reparieren, Zurücksetzen, Windows daneben.
3. Danach Wiederherstellungspunkte, Sicherungen, Virensuche und Hilfe aus dem Netz.

### Getrennte Bereiche: Spielen, Büro und Homeoffice (Mini, 31.12.2026)

Wer auf demselben PC spielt und Rechnungen macht, gibt heute jedem Spiel und jeder Mod Zugriff auf alles, was man selbst lesen darf. NyuOS trennt das, mit einem Konto und einem Schreibtisch.

**Entwurf freigegeben (Mini, 31.12.2026), genau so bauen,** samt den farbigen Rahmen um die Fenster: [Bilder im Design-Repo](https://github.com/MinifyX/NyuOS-Design/tree/main/entwuerfe/2026-12-31), `bereiche-*.png`.

- **Bereiche:** Man legt einmal fest, was ins Büro gehört, etwa Buchhaltung, Banking und Mail. Spiele, Mods und Launcher kommen von selbst nach „Spielen“. Fenster eines Bereichs haben einen farbigen Rand, den der Kernel zeichnet und kein Programm nachmachen kann
- **Der Kernel trennt je Bereich:**
  - **Dateien:** Was zu einem anderen Bereich gehört, gibt es für ein Programm gar nicht, auch nicht im Dateinamen
  - **Bildschirm und Tasten:** Andere Bereiche sehen nur eine leere Fläche und lesen keine Eingaben mit
  - **Zwischenablage und Ziehen:** Kopiertes bleibt im Bereich, bis man es freigibt
  - **Speicher, Prozesse und Netzwerk:** kein Zugriff auf fremde Prozesse, eigene Regeln der Firewall
  - **Browser:** eigenes Profil mit eigenen Cookies, ohne die Erweiterungen aus einem anderen Bereich
- **Für Rechnungen:**
  - Tauscht ein Programm eine kopierte IBAN aus, warnt NyuOS. Hat ein bekannter Absender plötzlich eine andere Kontonummer, sagt „Mail“ es dazu
  - Anhänge öffnen sich zuerst abgeschottet, ohne Netzwerk und ohne andere Dateien
  - Ältere Fassungen werden von selbst gesichert, und kein Programm kann sie löschen
- **Homeoffice auf dem eigenen PC:** Eine Firma gibt einen fertigen Bereich vor. Man öffnet einen Link oder eine Datei, installiert wird auf dem PC nichts
  - **Vor dem Start** steht da, von welcher Firma er kommt (signiert), was sie darin bestimmt und was sie sieht
  - **Nichts Verstecktes (Mini, 31.12.2026):** Die Firma darf niemanden heimlich ausspähen können. Deshalb schreibt NyuOS die Liste selbst, aus den Rechten, die der Kernel durchsetzt, nicht aus einem Text der Firma
    - Zwei Spalten beim Einrichten und jederzeit danach: „Das kann dieser Bereich“ und „Das kann er nicht“. Was nicht in der Liste steht, blockiert der Kernel
    - Überwachung im Bereich, etwa Bildschirmfotos oder erfasste Zeiten, steht ganz oben. Solange sie läuft, zeigt die Leiste ein Zeichen, das kein Programm ausblenden kann
    - Ändert die Firma etwas, stehen alt und neu nebeneinander. Mehr Rechte gelten erst nach einem Ja, weniger sofort
    - Außerhalb ihres Bereichs kann sie nichts verlangen, auch nicht mit Zustimmung: keine privaten Dateien, Programme, Tasten, Kamera oder Mikrofon
    - Ein Protokoll sagt, was der Bereich getan und was er an die Firma geschickt hat. Die Firma kann es nicht löschen
    - Kommt ein Treiber, ein Stammzertifikat oder ein Dienst für den ganzen PC mit, startet der Bereich nicht. Zertifikate der Firma gelten nur darin
  - **Die Firma bestimmt nur darin:** welche Programme laufen, ob Kopieren nach draußen, Drucken, USB und Bildschirmfotos gehen, wann er sich sperrt und welche Anmeldung er verlangt
  - **VPN nur für diesen Bereich:** Nur seine Programme gehen durch das Netz der Firma. Fällt das VPN aus, geht aus ihm nichts nach draußen. Privates läuft nie darüber
  - **Firmen-PC und Server** über den Remotedesktop darin, auch einzelne Programme
  - **Firmendaten** liegen verschlüsselt für sich. Die Firma kann ihren Bereich sperren und löschen, nie den PC
  - **Privat bleibt privat:** Die Firma sieht weder Dateien noch Programme, Verlauf oder Netzwerk außerhalb. Ein Klick entfernt den Bereich samt allen Daten
  - **Verwalten:** dieselben Vorgaben wie bei der Geräteverwaltung in diesem Abschnitt, nur für einen Bereich statt für den ganzen PC
- **Grenzen:** Das hält, solange der Kernel sauber ist. Dass die Regeln wirklich gelten, kann eine Firma erst mit dem Nachweis über ein unverändertes System prüfen, dem gleichen wie für Spiele (SG3). Einen abfotografierten Bildschirm verhindert nichts. Gegen Überweisungen, zu denen man überredet wurde, hilft es nur zum Teil. Stärker trennt eine eigene kleine VM je Bereich, die kommt frühestens mit dem Hypervisor
- **Baut auf:** Sandbox für Programme, geschützte Ordner, Firewall je Programm und Abschottung für KI-Agenten
- **In der Ersteinrichtung (Mini, 31.12.2026):** Eine eigene Seite fragt nach getrennten Bereichen, zum Beispiel für Büro, Spielen und Homeoffice. Ab Werk ist keiner gewählt. Wählt man einen, steht dabei, dass Cove mitkommt: der Hypervisor von NyuOS, der die Bereiche in eigenen virtuellen PCs laufen lässt. Entwurf: `entwuerfe/2026-12-31/einrichten-bereiche*.png`. Die Seite kommt erst mit TB3, vorher gäbe es nichts einzuschalten
- **Schritte:** TB0 klickbarer Entwurf (fertig, freigegeben), TB1 Dateien und Prozesse je Bereich trennen, mit einem Prüfprogramm, das jeden Weg hinüber versucht, TB2 Bildschirm, Tasten, Zwischenablage und Rand, TB3 Zuordnung in den Einstellungen und bei der Ersteinrichtung, TB4 Schutz für Rechnungen, TB5 Bereich einer Firma mit VPN und Remotedesktop. TB5 braucht VPN und RD1

## 18. Server und Home Server (Wunsch vom 23.12.2026)

Später soll es NyuOS in drei Ausgaben geben, dazu den Kernel einzeln (Abschnitt 6). Alle haben denselben Kernel und dieselben Bibliotheken, sie unterscheiden sich nur darin, was dabei ist und was ab Werk läuft.

| Ausgabe | Für wen | Vorbild |
|---|---|---|
| NyuOS | Der eigene PC | Windows 11 |
| NyuOS Server | Firmen und Rechenzentren | Windows Server |
| NyuOS Home Server | Zuhause, auch ohne Vorwissen | Windows Home Server |

**Server:**

- Läuft auch ohne Bildschirm und ohne Oberfläche und lässt sich aus der Ferne verwalten.
- Dienste, die ohne Anmeldung starten und nach einem Fehler wiederkommen, dazu geplante Aufgaben und ein Ereignisprotokoll.
- **Teilen-Server, fest eingebaut (freigegeben am 26.12.2026),** für Kollegen, deren Geräte sich nicht direkt erreichen (Abschnitt 12, D4). Die IT schaltet ihn ein, nachzuinstallieren gibt es nichts.
- **Update-Speicher und Verwaltung der Updates** für alle PCs der Firma: siehe Abschnitt 12, „Updates in Firmen“, Schritt X6.
- Dateifreigaben (SMB), Webserver, Datenbanken, später Container oder virtuelle Maschinen.
- **Domänencontroller:** führt Benutzer, Gruppen, Geräte und Gruppenrichtlinien einer Firma. Vorbild ist Active Directory, auch Windows-PCs sollen beitreten können (Y3, Abschnitt 17, „Einfügen in bestehende Netze“). Ob das eigener Code wird oder auf Samba aufbaut, wird vorher geprüft.
- Mehrere Festplatten als Verbund, zusammengefasste Netzwerkkarten (Abschnitt 12) und lange Unterstützung je Version.

**Home Server:** derselbe Server, aber so, dass man ihn einfach zuhause hinstellen kann.

- Einrichten in wenigen Schritten, danach im Browser von jedem Gerät im Haus aus bedienen.
- Sichert die PCs im Haushalt von selbst und stellt einzelne Dateien oder den ganzen PC wieder her. Baut auf „Sicherung“ in Abschnitt 12 auf.
- Gemeinsame Ordner, Fotos, Musik und Filme für alle Geräte. Eine Festplatte einstecken heißt mehr Platz, fällt eine aus, bleibt alles da.
- **Teilen-Server, fest eingebaut:** Das Einrichten fragt einmal, ob er an sein soll. Danach kommen Dateien im Haus auch an, wenn der andere PC gerade aus ist. Es gelten die Konten des Home Servers, eine Domäne braucht es nicht.
- Zusätzliche Dienste mit einem Klick, zum Beispiel ein Medienserver, ein Werbefilter oder die UwUSuite-Server.
- Von unterwegs nur verschlüsselt und nur, wenn man es einschaltet. Ab Werk ist er aus dem Internet nicht erreichbar.
- Meldet verständlich, wenn etwas nicht stimmt: Platte fast voll, Sicherung zu alt, Update nötig.

**Was dafür zuerst fehlt:** Verbindungen von außen mit eigener Erlaubnis in der Firewall, Dienste, mehrere Benutzer, Installation auf Festplatte, ein Dateisystem für Festplattenverbünde und Snapshots und sichere Updates. Das kommt frühestens nach Etappe 7. Bis dahin gilt: Nichts im Kernel soll eine Oberfläche oder einen angemeldeten Benutzer voraussetzen.

## 19. Virenschutz (Wunsch vom 23.12.2026)

Ein Schutz nach dem Vorbild des Windows Defender, aufgeteilt in Grundschutz und Scanner. Zeitpunkt: vorgezogen. Entwurf `virenschutz.png`, freigegeben am 26.12.2026, der Name bleibt „Virenschutz“.

**Stand 26.12.2026:** Prüfkern, Dienst, Quarantäne, Seite in den Einstellungen, geschützte Ordner und die Regeln gegen Verschlüsseln, Dauerlast und Ausbreitung sind gebaut (`os/kernel/src/shield`, `os/signaturen`, `os/windows/virenschutz`, Test `schutz`). Ohne Ergebnis startet und lädt nichts Fremdes, auch wenn der Dienst hängt, abstürzt oder fehlt (Test `schutz-ausfall`). Gewartet wird, solange er vorankommt. Programme von NyuOS selbst starten immer, sonst sperrte ein hängender Dienst den Benutzer aus. Offen: eine Quelle für Signaturen samt „Aktualisieren“, bis dahin erkennt er nur die übliche Testdatei. Dazu ClamAV als getrennter Prüfer, die Frage in der Ersteinrichtung (sobald es eine gibt), Dauerlast auf der Grafikkarte, Prüfen beim bloßen Öffnen und Fehlalarme mit echten Programmen (Packer, Browser, Übersetzer, Sicherung, OBS).

**Grundschutz, immer an:** Benutzer ohne Verwalterrechte und eine Nachfrage vor erhöhten Rechten (6.1), die Firewall und eine Warnung bei Programmen aus dem Internet.

**Scanner, abschaltbar:**

- **An oder aus:** Ab Werk an. Die Ersteinrichtung fragt kurz, ob man ihn behalten will, und sagt dazu, dass er Arbeitsspeicher braucht und den PC etwas bremsen kann. Später geht es in den Einstellungen unter „Datenschutz & Sicherheit“. Aus heißt: Der Dienst startet nicht und belegt keinen Speicher.
- **Signaturen von ClamAV**, als eigener Dienst neben dem System und nicht im Kernel. Stürzt er ab oder hat er eine Lücke, reißt er das System nicht mit, und er lässt sich einzeln aktualisieren. ClamAV steht unter der GPL und bleibt so ein getrenntes Programm.
- **Kleiner Filter im Kernel:** Er fragt beim Starten und nach dem Schreiben einer Datei beim Dienst nach. Das Ergebnis gilt, bis sich die Datei ändert, geprüft wird also jede nur einmal. Die Schnittstelle dafür steht in Abschnitt 16.
- **Verhalten beobachten**, das machen wir selbst: Verschlüsselt ein Programm plötzlich massenhaft Dateien, wird es angehalten und der Benutzer gefragt. Dazu geschützte Ordner, in die nur erlaubte Programme schreiben.
- **Der Dienst schützt sich:** Programme können ihn weder beenden noch abschalten, das geht nur in den Einstellungen.

**Neue Bedrohungen (Wunsch vom 26.12.2026):** Schädlinge, die sich mit KI selbst umschreiben, erkennt keine Signatur zuverlässig. Entscheidend ist deshalb, was ein Programm tut und was es überhaupt darf.

| Bedrohung | Stand laut Berichten von 2026 | Gegenmittel in NyuOS |
|---|---|---|
| Wurm mit eigener KI, der die Grafikkarte des Opfers zum Rechnen nimmt | in einem Versuchsnetz von Forschern gezeigt (arXiv 2606.03811), Einsatz bei echten Angriffen nicht belegt | Rechnet ein unbekanntes Programm ohne Fenster lange auf Grafikkarte oder CPU, wird es angehalten und gefragt. Hilft auch gegen heimliches Schürfen |
| Wurm im eigenen Netz | dieselbe Arbeit, er nutzt frisch bekannte Lücken | Spricht ein Programm in kurzer Zeit viele Geräte oder Ports an, stoppt die Firewall es und fragt. Dazu schnelle Updates |
| Programme, die sich über einen KI-Dienst neuen Code holen | erste Familien gemeldet, etwa PROMPTFLUX und PROMPTSTEAL | Verhalten statt Signatur. Selbst geschriebener oder nachgeladener Code wird vor dem Start neu geprüft, Verbindungen stehen im Netzwerkverlauf |
| Diebe von Kennwörtern und Sitzungen | sehr verbreitet | Kennwortspeicher und Cookies der Browser sowie SSH-Schlüssel liest nur das Programm, dem sie gehören |
| ClickFix: Eine Webseite lässt den Benutzer einen Befehl einfügen | einer der häufigsten Wege hinein | Rückfrage, wenn ein aus dem Browser kopierter Befehl in die Konsole oder ins Startmenü eingefügt wird |
| Pakete mit Schadcode (npm, PyPI) | mehrere Wellen, etwa Shai-Hulud | Skripte beim Installieren laufen mit wenig Rechten, sobald Node.js und Python dran sind |
| Verwundbare Treiber, die den Virenschutz abschalten | verbreitet | NyuOS lädt keine fremden Treiber in den Kernel, dabei bleibt es |
| KI-Helfer, denen Webseiten oder Dateien Befehle unterschieben | mehrfach gezeigt | Ein KI-Helfer bekommt eigene, enge Rechte und fragt vor allem, was sich nicht zurücknehmen lässt |

Reihenfolge: zuerst Rechenlast und Ausbreitung im Netz, dann Browserdaten und ClickFix, der Rest mit den Teilen, zu denen er gehört. Neue Rückfragen werden vorher gezeichnet. Fehlalarme sind die größte Gefahr, deshalb zählt immer mehreres zusammen: unbekannter Hersteller, kein Fenster, Dauer, Zahl der Ziele.

**Speicher:** ClamAV lädt seine ganze Datenbank in den Arbeitsspeicher, grob ein Gigabyte. Für die VM und kleine PCs ist das zu viel. Zwei Wege, beide zu messen:

1. Nur Signaturen laden, die für NyuOS zählen, also Windows-Programme und Dokumente.
2. Prüfsummen ganzer Dateien auf der Platte lassen und nur nachschlagen, wenn ein kleiner Vorfilter im Speicher anschlägt. Dafür muss das Laden in ClamAV umgebaut werden. Die Änderungen legen wir offen, wie es die GPL verlangt.

**Grenzen:** Die Cloud von Microsoft hat NyuOS nicht. Ganz neue Schädlinge erkennt es deshalb später oder nur am Verhalten, und ClamAV findet bei Windows-Schädlingen weniger als der Defender. Dateien schickt NyuOS nirgendwohin.

**Woher die Bedrohungsinformationen kommen (Mini, 31.12.2026: ClamAV als Grundlage und weitere offene Quellen).** Die Bedingungen sind am 31.12.2026 auf den Seiten der Anbieter nachgelesen:

| Quelle | Was sie bringt | Bedingungen | Verwendung |
|---|---|---|---|
| [ClamAV](https://docs.clamav.net/faq/faq-freshclam.html) | Signaturen, ein- bis zweimal am Tag neu | Laden nur mit `freshclam` oder `cvdupdate`, andere Wege können gesperrt werden. Unter welcher Lizenz die Datenbank selbst steht, sagen die gelesenen Seiten nicht | Grundlage, mit `freshclam` als getrenntem Programm. Vorher beim Projekt nachfragen |
| [YARA-X](https://github.com/VirusTotal/yara-x) | Prüfkern für YARA-Regeln, in Rust | BSD-3-Clause | zweiter Prüfer im Dienst, nie im Kernel |
| [ReversingLabs](https://github.com/reversinglabs/reversinglabs-yara-rules) | YARA-Regeln für Schadfamilien | MIT | als erste Regeln ausprobieren |
| [signature-base](https://github.com/Neo23x0/signature-base) | YARA-Regeln für Angriffswerkzeuge | DRL 1.1: Verfasser bei Weitergabe und bei jedem Treffer nennen, einzelne Regeln haben eigene Lizenzen | danach, der Verfasser steht unter „Mehr anzeigen“ |
| [LOLDrivers](https://github.com/magicsword-io/LOLDrivers) | rund 700 gefährliche Windows-Treiber | Apache-2.0 | NyuOS lädt ohnehin keine fremden Treiber. Bringt ein Programm so einen mit, ist das ein starkes Warnzeichen |
| [Quad9](https://quad9.net/service/service-addresses-and-features/) | DNS-Server, der bekannte Schadseiten sperrt | Dienst, keine Liste | als Wahl bei den DNS-Servern, nie von selbst: Der Anbieter sieht dann die Anfragen |
| [abuse.ch](https://abuse.ch/terms-of-use/) | aktuelle Schadprogramme und Webadressen | Zugangsschlüssel, nicht für viele automatische Abrufe | nur mit Erlaubnis. YARAify ist laut Bedingungen CC0 |

- Nicht geeignet: die Regeln von Elastic (eigene, einschränkende Lizenz) und Sigma (für Protokolle, nicht für Dateien)
- **Als Vorbild:** [pe-sieve](https://github.com/hasherezade/pe-sieve) (BSD-2-Clause) findet Code, der einem laufenden Programm untergeschoben wurde. Das prüft bei uns der Kernel selbst
- **Reihenfolge:** VS1 YARA-X mit den Regeln von ReversingLabs, gemessen an Speicher, Tempo und Fehlalarmen mit echten Programmen, VS2 ClamAV nach der Klärung, VS3 „Aktualisieren“ mit Unterschrift und Rückweg auf den letzten guten Stand. Kein Schadprogramm kommt dafür ins Repo oder auf einen eigenen PC, getestet wird mit harmlosen Prüfdateien
- Ob das vor Office kommt, ist noch offen

## 20. UWP und WinRT (Wunsch vom 29.12.2026)

Apps aus MSIX-Paketen sollen sich installieren lassen und laufen, zuerst gewöhnliche Programme in einem Paket, danach echte UWP-Apps. Drei Dinge werden dabei oft verwechselt:

- **MSIX** ist ein Paketformat. Darin steckt meist ein ganz gewöhnliches Programm (`Windows.FullTrustApplication`), etwa Claude für Firmen, iCloud oder das Terminal.
- **WinRT** ist die neuere Schnittstelle von Windows. Sie baut auf COM auf, und auch gewöhnliche Programme rufen sie, für Hinweise, Mediensteuerung oder die Auswahl von Dateien.
- **UWP** ist eine Art von App, die nur WinRT kennt: eigenes Fenster (`CoreWindow`), meist XAML, immer im AppContainer, von Windows gestartet und angehalten.

### Bestandsaufnahme

| Teil | Was da ist | Was fehlt |
|---|---|---|
| Lader | `combase.dll` und alle `api-ms-win-core-winrt-*` und `api-ms-win-core-com-*` führen zu `ole32.dll` | `api-ms-win-appmodel-*`, `twinapi.appcore.dll`, `CoreMessaging.dll`, `Windows.UI.dll` und die übrigen Bibliotheken mit WinRT-Klassen |
| Texte (HSTRING) | anlegen, leihen, vervielfältigen, vergleichen | Teile, Ersetzen, Kürzen, Anlegen in zwei Schritten: Schritt U1 |
| Klassen | `RoGetActivationFactory` und `RoActivateInstance` antworteten auf jeden Namen mit „nicht registriert“ | eigene Klassen, angemeldete und die aus Bibliotheken: Schritt U1 |
| Fehler | `RoOriginateError` sagte nur, ob es ein Fehler war | Fehlerobjekte je Thread: Schritt U1 |
| COM | Klassen aus der Registry, Klassen in anderen Programmen über Leitungen, freie und einzelne Threads | Stellvertreter zwischen Threads desselben Programms und für beliebige Schnittstellen. Dafür beschreibt WinRT seine Schnittstellen in `.winmd`-Dateien |
| AppContainer | fertig (9.1): eigene Identität, Fähigkeiten, eigener Namensbereich, kein Netz ohne Erlaubnis | eigener Zweig der Registry je Container |
| Namen von Paketen | `PackageFullNameFromId` und Verwandte in `kernel32` | Fragen nach dem eigenen Paket (`GetCurrentPackageFullName`) sagen immer „kein Paket“ |
| ZIP, Prüfsummen, Zertifikate | `os/ordner`, `os/krypto`, `os/zert` | das Paketformat selbst: Schritt U2 |
| Installationen | der Kernel schreibt mit, was ein Installer anlegt, Programmübersicht | ein Installieren ohne fremden Code, nur nach dem Manifest: Schritt U3 |

**Was MSIX braucht:** Lesen und Prüfen, einen geschützten Ordner für die Dateien, die Einträge aus dem Manifest (Startmenü, Dateitypen, Adressen, Namen für die Konsole), einen Prozess mit Paketidentität und die Rechte aus dem Manifest. WinRT braucht dafür nur, wer darin danach fragt.

**Was UWP zusätzlich braucht:** alles aus der zweiten Hälfte der Tabelle unten. `CoreWindow` und das App-Modell sind überschaubar, XAML ist es nicht.

### Stand

- **U1 fertig (29.12.2026):** Das Prüfmodul `winrt` stimmt in 437 Zeilen mit Windows überein, mit 64 und 32 Bit. Klassen aus einer Bibliothek sind nur in NyuOS geprüft, nicht mit Windows verglichen.
- **U2 fertig (29.12.2026):** `os/paket` liest eigene Prüfpakete, gebaut mit den Werkzeugen von Microsoft. Dazu ein Vergleich mit 149 Paketen, die auf einem Windows-PC installiert waren: 146 Manifeste ergaben genau den Namen von Windows, bei zweien fehlte die Datei, bei einem nennt auch Windows den Ordner anders.
- **Aussteller:** Dem Stammzertifikat von Microsoft aus dem Jahr 2010 glaubt NyuOS nur Zeitstempel (Mini, 29.12.2026). Es steht in einer eigenen Liste und bestätigt weder Programme noch Pakete oder Verbindungen. Von 15 installierten Paketen, die nicht aus dem Store kamen, gelten damit 13 auch bei uns, darunter Claude. Vorher waren es 9. Bei 2 kennen wir den Aussteller nicht. Unterschriften aus dem Store (86) lehnte `zert` bis zum 2.1.2027 ab, siehe unten. Auch sie brauchen den Zeitstempel, denn ihre Zertifikate gelten nur wenige Tage.
- **Dienste im Paket:** Claude verlangt neben `runFullTrust` auch `packagedServices` und `localSystemServices`, also einen Dienst mit mehr Rechten als der Benutzer. NyuOS richtet solche Dienste noch nicht ein, deshalb nennt die Karte sie auch nicht. Kommen sie dazu, braucht die Karte die Zeile aus dem Entwurf, und für schon installierte Pakete muss NyuOS neu fragen.
- **U3 gebaut (29.12.2026):** Die Arbeit macht `paketdienst.exe`, gestartet vom Kernel, im Namen des Systems und ohne Netz. Archive liest der Kernel nie selbst. Neben jedem Ordner in `C:\Programme\WindowsApps` liegt eine leere Datei `<voller Name>.fertig`. Sie entsteht zuletzt und verschwindet zuerst, deshalb ist ein Paket nach einem Stromausfall ganz da oder gar nicht. Den Rest räumt der nächste Start weg.
- **Fehlt an U3:** Aus einem Bündel kommt nur das Programm, noch keine Teile für Sprachen oder Bildgrößen. Startmenü, Dateitypen und Adressen aus dem Manifest gehören zu U5, denn sie brauchen den Start mit Paketidentität.

- **U4 gebaut (29.12.2026):** Wer eine Datei `.msix`, `.appx` oder ein Bündel öffnet, sieht die Karte. `NyuChangePackage` nimmt die Bitte an, `paketdienst.exe` sieht das Paket an, der Kernel fragt. Installiert wird danach nur ein Paket mit genau derselben Unterschrift. Entfernen geht in der Konsole mit `pakete entfernen NAME` und braucht einen Administrator, weil es für alle am PC gilt. Seit dem 30.12.2026 stehen die Programme aus einem Paket im Startmenü, und dort steht nach einem Rechtsklick auch „Entfernen …“. `paketdienst.exe` schreibt sie beim Installieren in eine kleine Liste, der Kernel liest also weiter kein Manifest.
- **Aussehen:** Die Karte hat den Glas-Stil aller Fragen (`rights/draw.rs`), Inhalt und Texte sind die aus dem Entwurf. Von Rechten, die NyuOS nicht kennt, nennt sie zwei und zählt den Rest.
- **Abweichungen vom Entwurf:** Der Hinweis auf das Entfernen in den Einstellungen fehlt, bis es dort geht. Apps mit begrenzten Rechten lehnt NyuOS vor der Karte ab: Eingesperrt starten kann es sie noch nicht, und ohne das dürften sie mehr, als die Karte verspricht. Ihre Karte ist gebaut und wird mit U5 frei.

- **`Windows.Data.Json` fertig (30.12.2026, aus U7 vorgezogen für Spotify):** Lesen, Schreiben und Ändern stimmen in 366 Zeilen mit Windows überein, mit 64 und 32 Bit. Anders ist nur die Reihenfolge beim Durchzählen: Windows ordnet nach einer eigenen Rechnung, NyuOS so, wie die Einträge dazukamen.
- **Spotify zeigt sein Anmeldefenster (31.12.2026):** Geprüft in der Test-VM mit Netz, nicht angemeldet und nichts abgespielt. Gefehlt hatten `Windows.Data.Json`, `CoIncrementMTAUsage`, Pfade in der verlangten Schreibweise, `SHStripMneumonicW` und Stapel, die wie bei Windows auf 1 MiB wachsen.
- **Offen bei Spotify:** Das Fenster geht hinter dem Terminal auf, aus dem es gestartet wurde, und in der Leiste steht ein allgemeines Symbol. Ohne Fehlermeldung vermisst es `ToastNotificationManager`, `SystemMediaTransportControls` (Mediensteuerung), `UISettings`, `HttpClient`, `BluetoothAdapter` und den COM-Dienst für die Leiste (`TaskbarList`). Absturzberichte gehen nicht, weil `GetThreadContext` für fremde Threads noch „nicht unterstützt“ meldet.

- **First foreign package (Jan 2, 2027):** NanaZip 7.0.1935.0, signed by the Microsoft Store, installs, runs in the console and can be removed. It needs no other package. `zert` now reads the critical extension 1.3.6.1.4.1.311.21.10 (application policies): a certificate may only do what both of its lists allow. The maker in such certificates is a number, so the card shows the name from the manifest. The 86 Store packages from the earlier comparison have not been compared again yet.
- **Names for the console (Jan 2, 2027):** Execution aliases from the manifest become small files in `C:\Programme\WindowsApps\Namen`, the last folder in `Path`. The package installed first keeps a name.
- **Still open for packages:** file types, context menu (a COM server from the package) and package identity, all with U5.

### Reihenfolge

| Schritt | Inhalt | Fertig, wenn |
|---|---|---|
| U1 | **WinRT-Kern** in `ole32`: HSTRING vollständig, eigene und angemeldete Fabriken, Klassen aus Bibliotheken (`DllGetActivationFactory`), Fehlerobjekte, `PropertyValue`, Arbeit im Hintergrund (`ThreadPool`, `IAsyncAction`) | das Prüfmodul `winrt` gibt in NyuOS mit 64 und 32 Bit dasselbe aus wie unter Windows |
| U2 | **MSIX lesen** (`os/paket`): ZIP und ZIP64, Prüfsummen aller Dateien, Unterschrift samt Herausgeber, Manifest, Bündel | Pakete aus den Werkzeugen von Microsoft gehen auf, und jedes veränderte Byte fällt auf oder ändert nichts am Inhalt |
| U3 | **Installieren und Entfernen** ohne Oberfläche, vom System selbst und nie durch das Paket: Dateien nach `C:\Programme\WindowsApps\<voller Name>`, dorthin schreibt nur das System. Verzeichnis der Pakete, Ablösen einer älteren Fassung, gemeinsame Laufzeiten | nach Installieren und Entfernen ist die Platte wie vorher, auch nach einem Abbruch an jeder Stelle |
| U4 | **Karte zum Bestätigen:** Name, Herausgeber laut Unterschrift, was es verlangt. `runFullTrust` steht dort als „darf alles, was du darfst“ | der Entwurf ist freigegeben und gebaut |
| U5 | **Paketidentität:** `GetCurrentPackageFullName`, `GetPackagePathByFullName`, `Windows.ApplicationModel.Package`, `ApplicationData` mit eigenen Ordnern je Paket, Start über den Namen der App, Klassen aus dem Manifest. Gewöhnliche Programme im Paket laufen damit | ein eigenes Probeprogramm findet im Paket seine Identität und seine Dateien, dann Claude als MSIX |
| U6 | **`PackageManager`** und die Bibliothek `AppxPackaging` (Pakete lesen), damit `winget` und Installer Pakete selbst einspielen. Jede Installation fragt trotzdem über die Karte | ein Prüfprogramm installiert, findet und entfernt über WinRT |
| U7 | **WinRT für gewöhnliche Programme**, eine Klasse nach der anderen, die häufigsten zuerst: `ToastNotificationManager`, `SystemMediaTransportControls`, `Windows.Storage`, `UISettings`, `Windows.Globalization`, `Windows.System.Launcher`, `Windows.Security.Credentials` | je Klasse ein Vergleich mit Windows und ein echtes Programm, das sie benutzt |
| U8 | **Beschreibungen und Stellvertreter:** eigene `.winmd`-Dateien, `RoGetMetaDataFile`, `RoResolveNamespace`, Aufrufe zwischen Threads und Programmen anhand der Beschreibung | ein Objekt aus einem Fensterthread lässt sich in einem anderen benutzen |
| U9 | **UWP ohne XAML:** `CoreApplication`, `CoreWindow`, `CoreDispatcher`, Anhalten und Fortsetzen, Bilder und Texte aus `resources.pri`, Auswahl von Dateien über einen Vermittler außerhalb des Containers | eine selbst gebaute App mit Direct3D läuft im AppContainer und kommt nur an freigegebene Dateien. Braucht Direct3D aus Etappe 8 |
| U10 | **`Windows.UI.Composition`** und DirectComposition | eine selbst gebaute App bewegt Ebenen ohne eigenes Zeichnen |
| U11 | **XAML** (`Windows.UI.Xaml`) | siehe unten, vorher neu entscheiden |

### Was sehr groß ist

- **XAML** ist eine ganze Oberfläche: Hunderte Klassen für Layout, Text, Stile, Bindungen, Animationen und Bedienhilfen, dazu ein eigenes Binärformat (XBF). Das ist Arbeit in der Größe des bisherigen Schreibtischs, und fast jede UWP-App benutzt es. Ohne U11 laufen deshalb nur Spiele und Apps, die selbst zeichnen. **Empfehlung:** U1 bis U7 bauen, denn davon haben auch gewöhnliche Programme etwas. U9 bis U11 erst angehen, wenn eine bestimmte App es lohnt.
- **WinUI 3** (`Microsoft.UI.Xaml`) ist etwas anderes: Neuere Programme bringen es selbst im Paket mit. Es braucht U1, U5, U8 und Teile von U10, aber kein eigenes XAML. Dieser Weg lohnt sich deshalb vor U11.
- **.NET Native:** UWP-Apps in C# brauchen Pakete wie `Microsoft.NET.Native.Runtime`. Sie sind fremder Code von Microsoft, siehe unten.
- **Die Menge an Klassen:** Windows hat Tausende. NyuOS baut nur, was echte Programme verlangen. Alle anderen melden sich ehrlich als nicht vorhanden.

### Was rechtlich oder technisch nicht geht

- **Keine Dateien von Microsoft im System:** keine `.winmd` aus dem SDK, keine Laufzeiten, Schriften oder Symbole. Eigene Beschreibungen entstehen aus der öffentlichen Dokumentation. Laufzeiten wie `Microsoft.VCLibs` oder das Windows App SDK darf NyuOS nicht mitliefern. Bringt eine App sie im Bündel mit oder lädt der Benutzer sie selbst bei Microsoft, installiert NyuOS sie wie jedes andere Paket. Welche Bedingungen dabei gelten, ist je Laufzeit vorher zu lesen.
- **Verschlüsselte Pakete aus dem Store** (`.eappx`, `.emsix`): Den Schlüssel bekommt nur ein lizenziertes Windows. NyuOS erkennt sie, sagt das und umgeht nichts.
- **Der Microsoft Store selbst** und Apps, die ihre Lizenz dort prüfen, laufen nicht.
- **Selbst unterschriebene Pakete** nimmt NyuOS nicht an, solange niemand dem Zertifikat ausdrücklich vertraut. Einen Schalter „ohne Prüfung installieren“ gibt es nicht.

### Sicherheit

- Installieren führt nie Code aus dem Paket aus. Es kopiert Dateien und trägt ein, was im Manifest steht.
- Erst nach der Unterschrift wird das Manifest überhaupt gelesen. Beim Auspacken prüft NyuOS jede Datei noch einmal in Stücken von 64 KiB.
- Der Herausgeber im Manifest muss der aus dem Zertifikat sein, sonst könnte sich ein Paket als neue Fassung eines anderen ausgeben. Aus demselben Grund ersetzt nur derselbe Herausgeber ein Paket.
- UWP-Apps laufen immer im AppContainer, und zwar nur mit den Fähigkeiten aus dem Manifest. Eingeschränkte (`rescap`) außer `runFullTrust` lehnt NyuOS ab, bis es sie einzeln kennt.

## 21. .NET (Wunsch vom 30.12.2026)

Programme für das .NET Framework (bis 4.8) enthalten keinen fertigen Code, sondern Zwischencode. Unter Windows führt ihn eine Laufzeit von Microsoft aus, die NyuOS nicht mitliefern darf. NyuOS nimmt dafür **Mono in der Fassung von Wine** („Wine Mono“). Drei Dinge heißen .NET:

- **.NET Framework 1 bis 4.8:** gehört zu Windows, Programme bringen es nicht mit. Um dieses geht es hier.
- **.NET 5 und neuer (auch „.NET Core“):** hat mit dem Framework nur den Namen gemeinsam. Viele Programme bringen ihre Laufzeit selbst mit, sie sind für NyuOS gewöhnliche Programme. Andere verlangen, dass sie installiert ist. Die gibt es bei Microsoft als eigenes Installationspaket, der Nutzer lädt es dort selbst. Beides ist noch nicht ausprobiert.
- **.NET Native:** nur für UWP-Apps, siehe Abschnitt 20.

### Wie es aufgebaut ist

| Teil | Woher | Aufgabe |
|---|---|---|
| Lader (`ntdll`, Kernel) | NyuOS | erkennt Zwischencode, startet ihn mit 64 oder 32 Bit und springt zu `_CorExeMain` |
| `mscoree.dll` (`os/windows/mscoree`) | NyuOS, eigener Code | sucht Mono, startet es und beantwortet, was Programme über installierte Laufzeiten fragen |
| Mono, Klassenbibliothek, Windows Forms, WPF | Wine Mono, getrennt installiert | führt aus und bringt die Klassen mit, unter `C:\Windows\mono\mono-2.0` |

Von Wine und Mono ist kein Code übernommen. NyuOS ruft Mono nur über dessen öffentliche Schnittstelle auf.

### Stand

In der VM mit Wine Mono 11.3.0 gesehen (Dezember 2026), mit selbst gebauten Testprogrammen:

- **Konsole und Windows Forms**, 64 und 32 Bit: Programme starten, Fenster erscheinen, Knöpfe wirken, der Rückgabewert kommt an
- **Installieren:** `msiexec` richtet Wine Mono in gut einer Minute ein und trägt .NET 4.8 ein, bisher nur mit zwei Transformationen (siehe unten). Ein Doppelklick auf das unveränderte Paket geht noch nicht
- **Ohne Mono** sagt das Programm in einem Satz, dass .NET fehlt
- **Feste Tests** brauchen Wine Mono nicht. Sie prüfen den Lader, `mscoree.dll` ohne Laufzeit und die Teile von GDI+, Heap und Ausnahmen, auf die Mono baut
- **WPF** hat noch kein Fenster gezeigt. Mit 64 Bit fehlte zuletzt `windowscodecs`, das gibt es jetzt, der nächste Versuch steht aus. Mit 32 Bit stürzt Mono früh ab, der Grund ist offen
- **.NET 5 und neuer** ist nicht ausprobiert

### So kommt .NET zum Nutzer (Vorschlag, noch nicht gebaut)

1. Ein Programm braucht .NET, und es fehlt. Statt der heutigen Meldung bietet NyuOS an, es zu laden: Name, Größe (rund 83 MB), Herkunft und Lizenz stehen dabei. Ohne Zustimmung lädt NyuOS nichts.
2. NyuOS lädt genau eine Fassung vom Projekt Wine Mono. Ihre Prüfsumme (SHA-256) steht fest in NyuOS. Stimmt sie nicht, wird die Datei gelöscht und nichts installiert.
3. `msiexec` installiert das Paket mit Administratorrechten und danach das Zusatzpaket, das in ihm steckt. Es trägt .NET 4.8 in die Registry ein, danach suchen viele Installer.
4. Danach startet das Programm, das gewartet hat.

- **Aktuell halten:** Eine neue Fassung kommt mit einem Update von NyuOS, zusammen mit ihrer Prüfsumme und erst nach den Tests. NyuOS bietet sie dann an. Von selbst sucht es keine neueren.
- **Entfernen** geht wie bei jedem Programm. Danach kommt wieder das Angebot.
- **Ohne Internet:** dieselbe Datei von einem USB-Stick, geprüft mit derselben Prüfsumme.
- **Vor dem Mitliefern auf dem Installationsmedium** ist die Lizenz jedes Teils zu klären (Mono steht unter MIT, einzelne Teile unter LGPL und anderen).

### Was noch fehlt

**Am Paket von Wine Mono:** Zwei kleine Transformationen (`.mst`) nehmen Schritte heraus, die nur für Wine gedacht sind oder hier nicht gehen. NyuOS muss sie beim Einrichten selbst mitgeben.

- `CREATELINKS`: legt symbolische Verknüpfungen an, die kann das Dateisystem noch nicht
- `INSTALLSUPPORT`: startet das Zusatzpaket mitten in der eigenen Installation. Dafür ist die Sperre `_MSIExecute` da, NyuOS installiert es danach
- `REMOVEUSERINSTALLS` steht im Zusatzpaket vor `InstallInitialize`, das ist auch laut Microsoft ein Fehler (2762)
- `INSTALLFAKEDLLS`: legt leere Platzhalter nach `C:\Windows\Microsoft.NET`. Attrappen legt NyuOS nicht an. Ein Programm, das dort `ngen.exe` oder `regasm.exe` sucht, findet deshalb nichts

**Bei .NET selbst:**

- **Klassen aus .NET über COM** (`DllGetClassObject`, `RegAsm`), **C++/CLI** (gemischte Bibliotheken) und das Hosten mit eigener `IHostControl` melden den passenden Fehler
- **Starke Namen:** Die Funktionen `StrongName…` fehlen in der `mscoree.dll`
- **Einstellungsdateien:** Schalter für die Speicherbereinigung (`gcServer`) kennt Mono nicht. Das alte `GetRequestedRuntimeInfo` liest die Datei, Windows meldet dort `0x80131700`
- **`VirtualQuery`** nennt als anfänglichen Schutz immer „lesen und schreiben“

**Bilder (`windowscodecs`, für WPF):**

- **Farbprofile:** `IWICColorContext` nimmt sie an, gerechnet wird damit nicht. Aus Bildern werden sie nicht gelesen, `WindowsCodecsExt.dll` fehlt. Bilder in CMYK melden, dass das Format nicht geht
- **Angaben in Bildern** (Metadaten) gibt es nur bei GIF. PNG, JPEG und TIFF melden „nicht unterstützt“, ändern lässt sich nichts
- **Schreiben** nur als PNG und BMP. PNG mit 16 Bit je Kanal wird mit 8 Bit gelesen, von TIFF und WebP nur das erste Bild
- **Weniger Farben:** immer die nächste Farbe der Tafel, das Verteilen des Fehlers (Dithering) fehlt. Beim weichen Verkleinern weichen die Punkte leicht von Windows ab
- **`d3dx9_43`** hat nur die Teile, die WPF benutzt. `D3DXCompileShader` meldet `E_NOTIMPL`, eigene Effekte in HLSL gehen damit nicht

**In den Bibliotheken, die Windows Forms benutzt:** Was hier steht, meldet einen Fehler oder fehlt ganz, vorgetäuscht wird nichts.

- **GDI+:** Metafiles, eigene Linienenden und Streifenlinien, Marken in Pfaden, Farbprofile, `MeasureDriverString`, Regionen als Daten, Speichern als JPEG, GIF und TIFF, bewegte GIFs. `MeasureString` rechnet am Rand etwas anders
- **user32 und comctl32:** MDI-Fenster, `BlockInput`, `OemKeyScan`, `ImageList_ReadEx`
- **shell32 und shlwapi:** `SHCreateShellItem`, `SHILCreateFromPath`, `SHLoadIndirectString`. `ExtractAssociatedIcon` schreibt Pfad und Nummer nicht zurück
- **ole32 und oleaut32:** `IsAccelerator`, `OleLoadFromStream`, `VarFormat`, `OleCreatePropertyFrameIndirect`
- **advapi32:** `LsaLookupNames2`, `LsaLookupSids`, `RegConnectRegistryW`, `CreateProcessWithLogonW`
- **Andere:** Eingabemethoden (`imm32`), Teile der Themen-Funktionen, `GetCommProperties`, `InstallHinfSection`, `SetSuspendState`, `UiaRaiseNotificationEvent`, `SspiEncodeStringsAsAuthIdentity`, `HtmlHelp`, `DeviceCapabilities`, `GetFileMUIPath`
- **`VerLanguageName`** kennt rund 100 Sprachen, seltene heißen noch „Sprachneutral“

### Claude Setup

Mit einem einfachen Konto lädt das Setup Claude herunter, die Unterschrift gilt, und der alte Installer (Squirrel) startet unter Mono. An dessen WPF-Fenster endete der Versuch, Claude ist also noch nicht installiert. Mit Administratorrechten nimmt das Setup den Weg über MSIX, der braucht kein .NET (Abschnitt 20).

## 22. At the very end: Easter eggs (Mini, 2 January 2027)

Some day there shall be Easter eggs in NyuOS, also with Nyu herself. Comes after everything else, holds nothing up.

- **Only for those who look:** never by chance, never in a message, a warning, the setup or while somebody works, presents or plays. Nothing hints at it
- **Harmless:** they change no files and no settings, collect nothing, need no network, and are gone with Esc. No hidden program code, everything is open in the repository like the rest
- **Small and light:** nothing runs in the background for them, nothing slows the start down
- **Companies** can switch them off. NyuOS stays a serious system
- **Finished, not half done:** own drawings, movements with a curve, sounds quiet and only if sound is on. Also without movement for those who switched that off

**First ideas, none decided:** Nyu walks along the bar and lies down on a window after clicking the logo in "About this system" several times. She falls asleep on the clock late at night, if you looked for her. A hidden word in the search or the console brings her out. Every big version hides a new one.

Which ones are built, and what Nyu looks like in them, Mini decides with a mockup first.
