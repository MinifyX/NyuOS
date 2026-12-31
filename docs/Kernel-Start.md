# Kernel: Start

Zwischen dem Einschalten und dem Schreibtisch arbeiten zwei Programme nacheinander. Das Startprogramm in `os/boot` holt den Kernel in den Speicher. Danach übernimmt der Kernel in `os/kernel/src/main.rs`.

## Das Startprogramm

UEFI ist die Firmware eines PCs. Sie sucht auf dem Startmedium nach einem Programm und führt es aus. `os/boot` ist so ein Programm. Der fertige Kernel steckt schon darin, es muss ihn also nicht erst suchen.

Es macht der Reihe nach das hier:

1. Es sammelt Zufall aus der CPU, der Firmware und dem Taktzähler.
2. Es sucht freien Speicher für den Kernel und legt ihn dorthin. An welcher Adresse der Kernel später läuft, ist bei jedem Start zufällig. Das heißt KASLR und macht Angriffe schwerer.
3. Es baut Seitentabellen. Sie legen fest, welche Adresse zu welchem Speicher gehört und was man dort darf. Code ist ausführbar, aber nicht beschreibbar. Daten sind nie ausführbar.
4. Liegt auf dem Startmedium die Datei `\NYUOS\C.IMG`, lädt es sie in den Arbeitsspeicher, in Stücken zu 1 MiB, wo gerade Platz ist. Der Kernel setzt sie zusammen. So startet NyuOS von einer ISO oder einem USB-Stick, ohne die Festplatte anzufassen.
5. Es stellt den Bildschirm ein. Am liebsten nimmt es die Auflösung, die der Monitor selbst als seine beste meldet.
6. Es liest Uhr, ACPI-Tabellen und Angaben zum Gerät.
7. Es verabschiedet die Firmware und springt in den Kernel.

Passt etwas nicht, erscheint „Startfehler:“ mit dem Grund und der PC bleibt stehen. Das passiert zum Beispiel, wenn die CPU Daten nicht vor dem Ausführen schützen kann.

Drückst du ein paarmal T, sobald „NyuOS wird geladen“ dasteht, siehst du statt des Startbilds die Meldungen des Kernels.

## Was übergeben wird

Beide Programme benutzen dieselbe Beschreibung aus `os/bootinfo`:

| Feld | Inhalt |
|---|---|
| `magic` | Erkennungszahl. Sie enthält die Version der Übergabe |
| `framebuffer` | Wo der Bildspeicher liegt und wie er aufgebaut ist |
| `memory_map` | Welcher Speicher frei ist und welcher nicht |
| `acpi`, `smbios` | Wo die Tabellen zur Hardware liegen |
| `edid` | Was der Monitor über sich sagt |
| `time` | Datum und Uhrzeit der Firmware |
| `disk`, `disk_size` | Liste der Stücke des Laufwerks im Arbeitsspeicher und seine Größe, falls es eins gibt |
| `show_text` | Ob Meldungen statt des Startbilds kommen |
| `seed` | Startwert für den Zufall. Der Kernel löscht ihn nach dem Lesen |

Änderst du hier etwas, erhöhe die Version in `MAGIC`. Dann merkt der Kernel sofort, wenn das Startprogramm nicht zu ihm passt.

## Der Kernel übernimmt

Der Einsprung heißt `_start`. Er wechselt auf einen eigenen Stapel, unter dem eine Schutzseite liegt, und ruft `kernel_main` auf. Dort kommt alles in fester Reihenfolge:

| Schritt | Was bereitsteht |
|---|---|
| Interrupts, Zufall, Konsole | Fehler werden ab jetzt gemeldet |
| Speicher, CPU-Schutz | Heap, eigene Seitentabellen, Schutzfunktionen der CPU |
| ACPI, APIC, Zeit | Angaben zur Hardware, Interrupts der Geräte, Uhr |
| Tastatur, Maus | Eingaben über PS/2 |
| Scheduler, weitere Kerne | Threads auf allen Prozessorkernen |
| Startbild | Läuft nebenher. Der Start wartet nie darauf |
| Ausschalten, USB, virtio, Datenträger | Laufwerk C und weitere Laufwerke |
| Konten, Uhr, Virenschutz, Protokoll | Dienste, die Dateien brauchen |
| Netzwerk, Ton, Pipes, Zeitgeber | Alles, was Programme zum Reden brauchen |
| Oberfläche | Zum Schluss kommt der Schreibtisch. Beim ersten Start öffnet er die Einrichtung |

Die Reihenfolge ist nicht beliebig. Der Heap braucht zum Beispiel vorher Zufall, und Threads brauchen eine Uhr.

Ist alles bereit, schreibt der Kernel „Grundsystem: OK“ in die serielle Ausgabe. Auf diese Zeile warten auch die Tests.

## Von welchem Laufwerk

Gibt es ein Laufwerk im Arbeitsspeicher, wird es C. Sonst nimmt der Kernel den ersten Datenträger. Er weicht nicht von selbst auf einen anderen aus. Sonst könnte ein angestecktes Laufwerk heimlich das System stellen. Weitere Laufwerke bekommen Buchstaben ab D.

## Die weiteren Kerne

Beim Start läuft nur ein Prozessorkern. `cores.rs` weckt die anderen nacheinander. Jeder beginnt in einem uralten 16-Bit-Modus und wird mit wenigen Befehlen auf 64 Bit gebracht. Danach vergleicht der Kernel die Taktzähler. Lässt sich der Zähler eines Kerns nicht angleichen, bleibt er aus, denn sonst könnte die Zeit rückwärts laufen.

## Wenn der Start scheitert

Bei einem Fehler im Kernel hält alles an und der Bildschirm zeigt „KERNEL-FEHLER“ mit Grund und Stelle. Wie du damit weiterkommst, steht unter [Entwickeln](Kernel-Entwickeln.md).
