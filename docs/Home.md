# NyuOS

NyuOS ist ein eigenes Betriebssystem, geschrieben in Rust. Es führt Windows-Programme aus, ohne dass jemand sie dafür anpassen muss. Der Kernel (der innerste Teil, der Speicher, Programme und Geräte verwaltet), die Oberfläche und die Windows-Bibliotheken sind selbst geschrieben.

NyuOS ist noch in Arbeit. Es läuft in einer virtuellen Maschine, also in einem nachgebildeten Computer in einem Fenster. Auf echten PCs ist es kaum getestet. Nimm es zum Ausprobieren und nicht für Daten, die du brauchst.

## Du willst es benutzen

| Seite | Darum geht es |
|---|---|
| [Was läuft](Was-laeuft.md) | Was geht, was fehlt und was geplant ist |
| [Ausprobieren](Ausprobieren.md) | Was du brauchst und wie du es startest |
| [Bedienung](Bedienung.md) | Anmelden, Desktop, Tastenkürzel, Eingabezeile |
| [Sicherheit und Datenschutz](Sicherheit-und-Datenschutz.md) | Konten, Firewall, Virenschutz, Rechte |
| [Fragen und Antworten](Fragen.md) | Was oft gefragt wird |

## Du willst in den Code schauen

| Seite | Darum geht es |
|---|---|
| [Aufbau](Aufbau.md) | Die Schichten und die Ordner |
| [Windows-Programme](Windows-Programme.md) | Wie eine unveränderte `.exe` läuft und wie du eine fehlende Funktion ergänzt |
| [Apps](Apps.md) | Die mitgelieferten Programme, NyuKit und NyuPhotos |
| [Bauen und Testen](Bauen-und-Testen.md) | `run.py`, die Tests, `probe.py` und `messen.py` |
| [Mitmachen](Mitmachen.md) | Ideen, Regeln für Quellen, Lizenz |
| [Kernel](Kernel.md) | Alles über den Kernel |

## Drei Repos

- **NyuOS** ist das System selbst.
- **[NyuKit](https://github.com/MinifyX/NyuKit)** ist der gemeinsame Unterbau der Apps: Fenster, Zeichnen und Windows-Aufrufe.
- **[NyuPhotos](https://github.com/MinifyX/NyuPhotos)** ist die Foto-App, auch einzeln für Windows 10 und 11. Ein fertiges Setup gibt es noch nicht, du musst sie selbst bauen.

NyuOS gehört nicht zu Microsoft und wird von Microsoft nicht unterstützt. Windows ist eine Marke von Microsoft.
