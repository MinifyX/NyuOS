# NyuKit

Der gemeinsame Unterbau der Apps von [NyuOS](https://nyuos.de/): Fenster, Zeichnen, Bilder, Schriften und Windows-Aufrufe in Rust, ohne Laufzeitbibliothek. Damit gebaute Programme laufen unter NyuOS und auch unter Windows, solange sie dort nichts benutzen, was es nur in NyuOS gibt: alle Aufrufe, die mit `Nyu` beginnen, und was darauf aufbaut, also `gui::pill`, `gui::toggle`, `gui::bar` und `client::place`.

**[Zur Doku im Wiki](https://github.com/MinifyX/NyuKit/wiki):** einbinden, Fenster, Zeichnen, Bilder und Archive, mit Beispielen.

**Am Code wird hier nichts geändert.** Er kommt automatisch aus NyuOS, jede Änderung hier ginge beim nächsten Mal verloren. Nur die Doku in `docs` wird hier gepflegt. Jede App nennt eine feste Marke (`v1`, `v2` …), eine neue Marke bricht also nichts.

| Kiste | Inhalt |
|---|---|
| `nt` | Konstanten und Aufbau der Windows-Daten |
| `grafik` | Zeichnen, Schrift, PNG und JPEG |
| `bilder` | WebP und TIFF lesen |
| `ordner` | Namen, Pfade, ZIP und Cabinet |
| `windows/client`, `windows/gui` | Aufrufe von Windows und Fenster |
| `windows/base`, `windows/bridge`, `windows/papierkorb` | Kleinteile, die die anderen brauchen |

Lizenz: `GPL-2.0-or-later`, wie der Kernel von NyuOS, der dieselben Teile benutzt. Wer mag, nimmt sie also auch unter der GPLv3, so machen es die Apps. Die Schriften in `grafik/schrift` stehen unter der SIL Open Font License, ihr Text liegt daneben.
