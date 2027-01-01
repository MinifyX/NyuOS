# Kernel: Grafikkarte

Diese Seite beschreibt, was NyuOS mit der Grafikkarte der virtuellen Maschine in 3D kann, wie schnell das ist und wie es weitergehen könnte. Das Anzeigen von Bildern steht unter [Geräte](Kernel-Geraete.md).

## Kurz gesagt

- Der Treiber kann 3D mit `virgl`: Zeichenbefehle schicken, Flächen anlegen, auf das Ergebnis warten.
- Der Schreibtisch kann Hintergrund, Fenster und Schatten auf der Karte zusammensetzen. Das Bild ist dabei Punkt für Punkt gleich.
- Ab Werk ist das aus. Die Zahlen dazu stehen unten.
- Programme haben noch kein 3D. Dafür fehlt Vulkan oder Direct3D.

## Was QEMU unter Windows kann

Geprüft mit QEMU 11.2.0 unter Windows 11 mit einer Karte von NVIDIA. `virtio-vga-gl` ist die Karte mit VGA-Teil, `virtio-gpu-gl-pci` dieselbe ohne ihn. Mit der Hilfe der CPU (WHPX) und ohne sie (tcg) kam überall dasselbe heraus.

| Anzeige | Ergebnis |
|---|---|
| `sdl,gl=on` | läuft |
| `gtk,gl=on` und `gtk,gl=es` | läuft, warnt nur wegen fehlendem DMABUF |
| `egl-headless` | läuft ohne Fenster, damit arbeiten Test und Messung |
| `sdl,gl=es` | stürzt beim Start ab |
| `sdl` und `none` ohne `gl` | startet nicht, weil OpenGL fehlt |

Ohne VGA-Teil meldet QEMU einen Fehler, solange noch die Firmware zeichnet. Bildschirmfotos über QEMU gehen nur, solange die Firmware zu sehen ist: Sobald NyuOS sein Bild auf der 3D-Karte zeigt, antwortet QEMU mit „no surface“. Für NyuOS nehmen wir deshalb `virtio-vga-gl`.

QEMU rechnet dabei mit OpenGL ES 3.1. Die Karte bietet zwei Fähigkeiten an, `virgl` und `virgl 2`. **Vulkan gibt es damit nicht.** Die Option `venus=on` ist zwar da, die Bibliothek darunter (`virglrenderer`) wurde für Windows aber ohne den nötigen Teil gebaut („Render server support was not enabled“).

## Der Treiber

| Datei | Wofür |
|---|---|
| `virtio/gpu.rs` | Bilder zeigen, Warteschlange, Antworten prüfen |
| `virtio/gpu/three.rs` | Kontexte, Flächen, `SUBMIT_3D`, Zäune |
| `virtio/gpu/virgl.rs` | Schreibt die Zeichenbefehle |
| `virtio/gpu/test.rs` | Test `karte-3d` |
| `desktop/card.rs` | Setzt den Schreibtisch auf der Karte zusammen |

- Ein **Kontext** ist ein eigener Bereich auf der Karte. Was ein Kontext falsch macht, stört die anderen nicht.
- Eine **Fläche** ist ein Bild auf der Karte mit gleich großem Speicher in NyuOS.
- Ein **Zaun** ist eine Nummer an einem Auftrag. Meldet die Karte sie zurück, ist alles davor fertig.

Der Kernel glaubt der Karte nichts. Er begrenzt Anzahl und Länge jeder Antwort, und ein falscher Zaun zählt als Fehler. Kann eine Karte kein 3D, läuft alles wie bisher.

Fehler in den Zeichenbefehlen meldet `virgl` nicht zurück. Deshalb holt der Test das fertige Bild von der Karte und vergleicht jeden Punkt mit derselben Rechnung auf dem Prozessor.

### Fallen bei virgl

Diese Dinge meldet niemand als Fehler. Das Bild ist dann einfach falsch oder leer, oder es dauert ewig.

- `SV[0]` mit der Nummer der Ecke muss gleich zur Gleitkommazahl werden (`U2F`). Rechnet man vorher mit ihr als ganzer Zahl, wird sie zu 0.
- Ein Minus vor einer ganzen Zahl (`-TEMP[0]`) gilt als Minus einer Gleitkommazahl. Stattdessen mit -1 malnehmen.
- Bilder für den Bildschirm liegen auf der Karte verkehrt herum. `Stream::target` und `Stream::scissor` drehen das um.
- Bilder für den Bildschirm brauchen die Kennzeichnung dafür (`SCANOUT`). Sonst lehnt QEMU unter Windows sie beim Zeigen ab, und stehen bleibt das Bild der Firmware.
- Solche Bilder brauchen dort ein Format mit Deckkraft. Ohne scheitert jedes Hochladen, ohne dass die Karte einen Fehler meldet.
- Ein Zaun fällt manchmal erst, wenn die Karte wieder etwas anderes tut. `Gpu::wait_for` liest dann einen Punkt zurück, das schiebt sie an.

## Zusammensetzen auf der Karte

Jedes Fenster liegt als eigene Fläche auf der Karte, samt Rahmen und runden Ecken. Bewegt es sich nur, wandert sein Inhalt nicht noch einmal dorthin. Der Schattierer rechnet mit ganzen Zahlen und denselben Formeln wie der Kernel.

Diese Teile macht weiter der Prozessor:

- Leiste, Startmenü, Menüs, Mitteilungen und den Mauszeiger
- Glas, denn dafür muss er wissen, was dahinter liegt
- durchsichtige Fenster und alles, was gerade auf- oder zugeht
- das ganze Bild bei Größen wie 125 oder 150 Prozent und beim Sperrbild

Lehnt die Karte etwas ab, zeichnet ab dann der Prozessor.

### Einschalten

```
reg add HKCU\Software\NyuOS\Bildschirm /v Grafikkarte /t REG_DWORD /d 1 /f
```

Danach neu starten. Einen Schalter in den Einstellungen gibt es noch nicht.

### Messung

Auf diesem PC ist das Zusammensetzen auf der Karte nicht schneller, bei den Menüs sogar langsamer. Deshalb ist es ab Werk aus.

Gemessen mit `messen.py` und WHPX, Median aus drei Läufen, in Millisekunden. Andere Programme durften nebenher übersetzen, kleine Unterschiede sagen deshalb nichts.

| Bildschirm | Zusammensetzen | Bild zu Bild | Verzögerung | Rechnen je Bild | Startmenü | Menü |
|---|---|---:|---:|---:|---:|---:|
| 1280 x 800 | Prozessor, Karte ohne 3D | 8,10 | 5,04 | 1,15 | 5,43 | 9,40 |
| 1280 x 800 | Prozessor, Karte mit 3D | 8,10 | 4,94 | 1,41 | 6,60 | 9,63 |
| 1280 x 800 | Karte | 8,10 | 5,22 | 1,54 | 14,51 | 13,49 |
| 1920 x 1080 | Prozessor, Karte ohne 3D | 8,11 | 4,97 | 1,39 | 5,27 | 9,61 |
| 1920 x 1080 | Prozessor, Karte mit 3D | 8,11 | 4,54 | 1,30 | 5,40 | 9,57 |
| 1920 x 1080 | Karte | 8,10 | 5,30 | 1,53 | 9,78 | 14,71 |
| 1920 x 1080, Leiste aus Glas | Prozessor, Karte mit 3D | 8,10 | 5,92 | 2,30 | 13,61 | 10,46 |
| 1920 x 1080, Leiste aus Glas | Karte | 8,10 | 5,95 | 2,43 | 19,80 | 15,99 |

- Die Karte nimmt dem Prozessor Schatten und Fenster fast ganz ab. Bei 1920 x 1080 ohne Glas sind das zusammen etwa 0,7 ms je Bild.
- Dafür kostet der Weg zur Karte etwa 1,3 ms je Bild, mit Glas 2,2 ms: hochladen, Befehle schicken und warten. Ohne Zusammensetzen braucht das Zeigen nur etwa 0,1 bis 0,2 ms.
- Glas, Leiste, Menüs und Zeiger zeichnet weiter der Prozessor.

Lohnen dürfte es sich erst, wenn weniger Aufträge einzeln warten und auch das Glas auf der Karte entsteht. Gemessen ist das nicht.

## Wie es weitergeht

Das hier ist ein Vorschlag. Nichts davon ist gebaut oder heruntergeladen.

### Schritt 1: Vulkan in der virtuellen Maschine

Vulkan reicht QEMU mit Venus an die Karte weiter. Mit dem QEMU für Windows geht das nicht, siehe oben. Es gibt drei Wege:

- QEMU unter Linux benutzen. Dort ist Venus zu Hause, und wir könnten ohne Umwege entwickeln.
- `virglrenderer` für Windows mit Venus bauen. Ob das überhaupt geht, ist offen, denn der Teil ist für Linux geschrieben.
- Warten, bis QEMU für Windows es mitbringt.

Ich schlage den ersten vor.

Der Kernel braucht dafür:

1. Speicher, den Karte und Programm zugleich sehen (`blob` und `hostmem` bei virtio)
2. Kontexte mit eigener Art (`context_init`), denn `virgl` und Venus sprechen verschiedene Sprachen
3. Systemaufrufe, mit denen ein Programm Kontexte und Flächen bekommt. Jedes bekommt nur seine eigenen, und wie viel Speicher es belegt, ist begrenzt.

Darüber kommt eine `vulkan-1.dll`. Den Teil, der Vulkan in Venus-Befehle übersetzt, gibt es fertig in Mesa. Er ist frei (MIT), aber für Linux geschrieben. Ihn anzupassen ist viel weniger Arbeit, als ihn neu zu schreiben.

Ein sinnvoller Zwischenschritt ist Vulkan auf dem Prozessor, etwa mit SwiftShader oder Lavapipe. Das ist langsam, läuft aber überall. So lassen sich `vulkan-1.dll`, Fenster und die nächsten Schritte prüfen, ohne auf die Karte zu warten.

### Schritt 2: Direct3D

| Projekt | Übersetzt | Lizenz |
|---|---|---|
| DXVK | Direct3D 8 bis 11 nach Vulkan | zlib |
| vkd3d-proton | Direct3D 12 nach Vulkan | LGPL 2.1 |

Beide sind gewöhnliche Windows-Bibliotheken und brauchen ein vollständiges, neueres Vulkan mit mehreren Erweiterungen. Welche genau, steht bei der jeweiligen Version und ist vor dem Anfang zu prüfen. `virgl` reicht dafür nicht.

Zuerst käme DXVK mit einem kleinen Direct3D-11-Programm, das ein Dreieck zeichnet. Browser brauchen danach vor allem Direct3D 11. Direct3D 12 kommt zuletzt.

### Schritt 3: Karten echter PCs

Ein 3D-Treiber für eine echte Karte ist mit Abstand der größte Teil. Der kleinste sinnvolle Schritt kommt ohne 3D aus:

1. Die Karte am PCI-Bus erkennen und anzeigen, was sie ist. Dabei nur lesen.
2. Den Bildspeicher der Firmware weiter benutzen, aber so einbinden, dass Schreiben schnell geht (Write-Combining).
3. Danach für **eine** Bauart die Auflösung wechseln.

| Hersteller | Woran man sich halten kann | Hürde |
|---|---|---|
| Intel | Öffentliche Handbücher und der Linux-Treiber | Jede Generation ist etwas anders |
| AMD | Offener Linux-Treiber | Sehr groß, braucht Firmware des Herstellers |
| NVIDIA | Offene Kernel-Module und Nouveau, ab der RTX-20-Reihe | Braucht große Firmware des Herstellers (GSP) |

Angefangen wird mit der RTX 2060 und der RTX 2070 (Entscheidung von Mini am 1.1.2027), beide sind zum Testen da und haben denselben Chip. Die Schritte NV1 bis NV7 stehen in `PLAN.md`. Firmware der Hersteller gehört nicht ins Repo, bevor ihre Lizenz geprüft ist.
