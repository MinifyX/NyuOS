# Direct2D und Text

Viele Programme für Windows zeichnen mit Direct2D und setzen ihren Text mit DirectWrite, auch Microsoft Office. Diese Seite beschreibt, was NyuOS davon kann, wie wir es prüfen und was noch fehlt.

## Kurz gesagt

- `d2d1.dll` kann Direct2D 1.0. Gezeichnet wird auf dem Prozessor.
- `dwrite.dll` setzt ganze Absätze und zeichnet sie über das Programm.
- Neuere Schnittstellen ab `ID2D1Factory1` lehnt NyuOS mit `E_NOINTERFACE` ab. Programme nehmen dann ihren alten Weg.

## Was geht

| Bereich | Umfang |
|---|---|
| Ziele | Fenster, Gerätekontexte, Bitmaps |
| Zeichnen | Flächen, Linien mit Stricharten, Verläufe, Bilder, Ausschnitte, Ebenen, Drehen und Skalieren |
| Geometrien | Rechtecke, Ellipsen, Pfade, Gruppen, Verknüpfen, Umrisse, Maße |
| Absätze | Umbruch, Ausrichtung, Blocksatz, Kürzen, Tabulatoren, Bereiche mit eigener Schrift, Striche, Bilder im Text |
| Abfragen | Maße, Zeilen, Treffer mit der Maus |
| Für eigene Absätze | `IDWriteTextAnalyzer`: Schriftart, Schreibrichtung, Umbruch, Formen und Plätze der Zeichen |
| GDI | `IDWriteGdiInterop` mit eigenem Bild |

## Wo was liegt

| Ordner | Wofür |
|---|---|
| `os/windows/d2d1` | Direct2D |
| `os/windows/dwrite` | DirectWrite |
| `os/schriftsatz` | Umbruch, Schreibrichtung und Schriftarten nach Unicode |
| `os/truetype` | Umrisse der Zeichen, dazu die Regeln aus `GSUB` und `GPOS` |

## Wie wir prüfen

Die Prüfungen `direct2d` und `absatz` in `os/windows/pruefung` laufen genauso auf echtem Windows. `direct.txt` und `paragraphs.txt` sind dort entstanden. Fehlercodes und Texte müssen genau stimmen, Maße bis auf 0,02. An weichen Kanten sind kleine Abweichungen erlaubt, die Grenze nennt der Test. In NyuOS laufen beide mit `python os/run.py --test fremde fremde-32`.

## Was noch fehlt

- Senkrechter Text und die besonderen Regeln für indische Schriften
- `IDWriteTextAnalyzer1` und neuer
- Eigene Ersatzschriften des Programms in einem Absatz. NyuOS merkt sie sich, benutzt sie aber noch nicht.
- Bunte Emojis in Direct2D
- Ziele für WIC-Bitmaps und DXGI-Flächen

## Wie es weitergeht

Direct2D 1.1 zeichnet auf eine Fläche von DXGI. Dafür braucht es diese Schritte in dieser Reihenfolge:

1. `dxgi.dll` mit Adapter, Fläche und Bilderkette, zuerst auf dem Prozessor
2. ein Gerät von Direct3D 11, das diese Flächen anlegen kann
3. `ID2D1Factory1`, `ID2D1Device` und `ID2D1DeviceContext` mit Effekten, Befehlslisten und Bildern als Ziel

Browser suchen nach denselben Bibliotheken. Ein halbes Direct3D 11 dürfen sie nicht finden, sonst nehmen sie einen Weg, der mittendrin endet. Es kommt deshalb erst, wenn es trägt. Bis dahin gibt es nur das kleine Gerät ohne Grafikkarte, das fertige Bilder zeigt, siehe [Windows-Programme](Windows-Programme.md).

Auf die Grafikkarte kommt Direct2D später über Direct3D 11, DXVK und Vulkan, siehe [Grafikkarte](Kernel-Grafikkarte.md). Umrisse und Absätze bleiben dabei, wie sie sind. Nur das Füllen wandert auf die Karte.
