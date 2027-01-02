# Was läuft

Stand: 2. Januar 2027. Alles hier gilt für NyuOS in einer virtuellen Maschine.

## Das geht

**Windows-Programme**

- Unveränderte Programme mit 64 und 32 Bit, zum Beispiel Notepad++, 7-Zip mit seinem Dateimanager und PuTTY. In der Konsole laufen auch Git, die Git Bash und Node.js. Die Git Bash geht auch in ihrem eigenen Fenster auf. Dort zeigt `git log` noch nichts an, mit `git --no-pager log` geht es. In der Konsole geht beides.
- Visual Studio Code öffnet Dateien, schreibt, speichert und sucht. Das eingebaute Terminal läuft mit der Eingabeaufforderung, PowerShell fehlt noch. Es braucht viel Arbeitsspeicher: Mit 4 GB wird es knapp, auf einem großen Bildschirm stürzt es damit ab. Mit 8 GB läuft es.
- VLC spielt Filme mit H.264 und VP9 und Musik als MP3, auch im Vollbild. In der virtuellen Maschine hat der Ton manchmal kurze Lücken.
- Discord kommt bis zu seinem Startfenster. Angemeldet hat sich dort noch niemand, Chats und Anrufe sind also nicht geprüft.
- Programme, die mit AVX und AVX2 rechnen. AVX-512 fehlt noch.
- Programme, die über Direct2D und DirectWrite zeichnen, bisher auf dem Prozessor. Direct2D ab 1.1 fehlt.
- Skripte mit `.bat` und `.cmd`.

**Oberfläche**

- Eine Einrichtung beim ersten Start: Tastatur, Zeitzone, Konto, Name des PCs, Aussehen und Schutz.
- Fenster, Taskleiste oder Dock, Startmenü, Suche mit Rechner, Mitteilungen, Kontrollzentrum und Einstellungen.
- Programme lassen sich an die Leiste oder ans Dock anheften.
- Scharfe Darstellung auf hochauflösenden Bildschirmen und mehrere Bildschirme.
- Hell, gedämpft oder dunkel: von Hand, nach Uhrzeit oder nach dem Sonnenstand. Der Hintergrund blendet dabei vom Bild für den Tag in das für den Abend. Browser und Webseiten machen mit.
- Effekte für Desktop und Sperrbildschirm, die du aufs Bild malst: Das Wasser wogt, Schnee fällt, eine Linie leuchtet.
- Griechisch, Kyrillisch, Vietnamesisch, Chinesisch, Japanisch, Koreanisch und bunte Emojis, in NyuOS selbst und in Programmen. Schriften wie Arabisch, Hebräisch, Thai oder Hindi fehlen noch.
- Links öffnen sich in dem Browser, den du gewählt hast, auch wenn ein Programm Edge erzwingen will.
- Mehrere Benutzer mit Kennwort oder PIN, eigenen Ordnern und Sperrbildschirm.

**Eigene Programme**

- Dateien mit einer Startseite für Laufwerke, zuletzt Benutztes und Favoriten, dazu Fotos, Systemmonitor und Admin Center mit Geräte-Manager.
- „Dateien“ entpackt ZIP, 7z, RAR, TAR, GZ, BZ2, XZ, ZST, CAB und ISO und packt ZIP und 7z, auch mit Kennwort. RAR aus der Zeit vor Fassung 2.9 geht nicht.
- Speicherplatz, das zeigt, was den Platz belegt, und alte Dateien aufräumt. Wird ein Laufwerk knapp, kommt eine Mitteilung.
- Eine Eingabezeile mit Tabs, eigener `cmd.exe` und SSH (damit bedienst du andere Rechner aus der Ferne).
- Automationen: Abläufe aus Bausteinen, die zu einer Uhrzeit, bei neuen Dateien, Datenträgern oder Programmen von selbst laufen.
- Ein Aufgabenplaner, der Programme zu festen Zeiten, beim Anmelden oder in ruhigen Momenten startet. Er liest auch Aufgaben aus Windows, außer solchen, die auf ein Ereignis warten.

**Netzwerk und Schutz**

- Internet über IPv4 und IPv6.
- Eine Firewall, die für jedes Programm einzeln fragt. Im Admin Center legst du eigene Regeln nach Port und Adresse an und siehst live, was blockiert wird.
- Ordner auf einem NAS oder anderen PC als Laufwerk (SMB). Verbunden wird in „Dateien“ unter „Netzwerk“ oder in der Konsole, siehe [Bedienung](Bedienung.md).
- In fremden Netzen eine zufällige Adresse und kein Name, dazu eine Meldung, wenn etwas auf Mithören hindeutet.
- Getrennte Programme, Rechte für Dateien und ein Schutz vor Programmen, die plötzlich viele Dateien verschlüsseln. Mehr dazu unter [Sicherheit und Datenschutz](Sicherheit-und-Datenschutz.md).

**Technik**

- Mehrere Prozessorkerne, mehrere Laufwerke und die Grafikkarte der virtuellen Maschine.

## Das fehlt oder ist wacklig

| Bereich | Stand |
|---|---|
| Browser | Chrome, Brave, Firefox, Zen, Vivaldi und Opera lassen sich installieren. Firefox, Zen, Chrome, Brave, Opera und Vivaldi starten und zeigen Seiten aus dem Internet, auch Emojis. Videos laufen auch mit Ton, nur nicht überall: Instagram geht im Firefox noch nicht. Auch Edge lässt sich installieren und zeigt seine Startseite, mehr ist dort noch nicht geprüft. Alle zeichnen noch ohne Grafikkarte, und Erweiterungen sind nicht geprüft. |
| Installationsprogramme | Laufen noch nicht zuverlässig. MSI-Pakete (das Paketformat von Windows) installiert, repariert und entfernt NyuOS, geprüft bisher nur mit eigenen Paketen. Auch die Fenster eines Pakets zeigt es. Patches und Aktionen in VBScript oder JScript fehlen noch. Der Installer von Spotify läuft durch, danach startet Spotify und zeigt sein Anmeldefenster. Anmelden und Musik hören sind noch nicht geprüft. MSIX-Pakete mit gewöhnlichen Programmen lassen sich installieren und stehen danach im Startmenü. Auch unverschlüsselte Pakete mit einer Unterschrift aus dem Microsoft Store gehen, geprüft mit NanaZip. Davon laufen die Befehle für die Konsole, zum Beispiel `NanaZipC`, und die Fenster von `NanaZipG`. Sein Hauptfenster geht nicht auf, denn dafür fehlt NyuOS die Oberfläche XAML. |
| Programme mit .NET | Die Grundlage steht: Einfache Programme für das .NET Framework, mit und ohne Fenster, liefen im Versuch. Sie brauchen dafür Wine Mono, und das richtet NyuOS noch nicht selbst ein. Ohne sagt NyuOS, dass .NET fehlt. Programme mit WPF gehen noch nicht, .NET 5 und neuer ist nicht ausprobiert. |
| Ton | Programme und Browser spielen Ton ab, mehrere zugleich. Lautstärke für alles, für jedes Programm und auf Wunsch für vier Kanäle, dazu besser verständliche Gespräche und Spiele. NyuOS hat eigene Klänge, jeder lässt sich tauschen, leiser stellen und ausschalten. Das ist bisher nur in der virtuellen Maschine geprüft. Aufnehmen geht über den Mikrofon-Anschluss des PCs, ein echtes Mikrofon ist noch nicht geprüft. Einen Equalizer dafür gibt es in den Einstellungen. HDMI, USB und Bluetooth fehlen noch. |
| Drucken und Scannen | Programme können ihre Seiten als PDF sichern, der Text darin lässt sich markieren. Echte Drucker und Scannen fehlen noch. |
| WLAN und Bluetooth | Fehlen. |
| 3D und Spiele | Fehlen für Programme noch. Bringt ein Programm sein eigenes Direct3D und einen Vulkan-Treiber mit, kann es damit zeichnen, NyuOS liefert beides noch nicht. In der virtuellen Maschine kann NyuOS selbst schon 3D auf der Grafikkarte nutzen, ab Werk ist das aus. |
| Echte PCs | Kaum getestet. Netzwerkkarten gehen dort nur von Intel. |
| Virenschutz | Prüft Programme und beobachtet ihr Verhalten, hat aber noch keine Erkennungslisten für echte Viren. |
| Anmelden | Nur mit Kennwort oder PIN. |
| Fotos | Zeigt nur JPEG und PNG aus Ordnern auf dem Gerät. Die einzelne App [NyuPhotos](https://github.com/MinifyX/NyuPhotos) kann schon mehr Formate und soll die eingebaute später ersetzen. |
| Tastatur | 36 Belegungen für 27 Sprachen mit lateinischer Schrift, je Tastatur einstellbar. Ein paar Tastendrücke verraten, welche passt. Tastenkürzel lassen sich umlegen, auf Wunsch liegen sie wie bei macOS. Programme können eigene Kürzel anmelden, die überall gelten. |

## Das ist geplant

Termine gibt es dafür nicht.

- Geplant: Anmelden mit Finger, Gesicht und Sicherheitsschlüssel.
- Geplant: Umsteigen von Windows und vom Mac. Die Daten kommen von der alten Festplatte oder übers eigene Netz, ohne Internet und ohne Konto. Mehr dazu unter [Fragen und Antworten](Fragen.md).
- Geplant: Mehrere Kopfhörer und Boxen zugleich, mehrere Mikrofone auf einmal und eine eigene Mischung für den Stream.
- Geplant: 3D-Ton über Kopfhörer. Dazu ein Künstlermodus, der nichts am Ton ändert.
- Geplant: Ein eingebautes Soundboard für eigene Klangdateien, zu hören für dich, im Gespräch und im Stream. Auf Wunsch liegen die Tasten immer sichtbar über allen Fenstern.
- Geplant: Beleuchtung von Tastatur, Maus, Lüftern und RAM mit OpenRGB, ohne Programm des Herstellers.
- Geplant: Mischpulte wie das RØDECaster Pro II, Regler über MIDI und Stream Deck, ASIO und Bluetooth-Kopfhörer.
- Bevor ein Programm ans Mikrofon darf, fragt NyuOS dich. Solange es zuhört, steht ein Zeichen in der Leiste.
- Geplant: Laufwerke mit Btrfs und NTFS lesen und beschreiben.
- Geplant: Weitere Tastaturbelegungen.
- Geplant: Echte Drucker, Scannen und eine Ablage für Dokumente.
- Geplant: Programme zentral installieren und restlos entfernen. Mitgeschrieben wird eine Installation schon.
- Geplant: Updates für System, Treiber und Programme an einer Stelle, auch für viele PCs in Firmen.
- Geplant: Apps für Musik, Kontakte, Mail und Nachrichten und eine Verbindung zum Handy.
- Geplant: Mello, ein KI-Assistent. Er bleibt aus, bis du ihn einschaltest.
- Geplant: Linux-Programme über eine eigene Schicht.
- Geplant: Fassungen für Server.

## Das kommt nie ganz

Nicht jedes Windows-Programm wird laufen. Manche bringen eigene Treiber für den Windows-Kernel mit, andere verlassen sich auf Fehler in Windows. Spiele mit Kopierschutz oder Anti-Cheat im Kernel gehören auch dazu. NyuOS umgeht solche Sperren nicht.
