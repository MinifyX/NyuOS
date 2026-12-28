# Kernel: Speicher

Jedes Programm glaubt, den Speicher für sich allein zu haben. In Wirklichkeit verteilt der Kernel ihn in Stücken von 4 KiB, den Seiten. Diese Seite zeigt, wie das von unten nach oben aufgebaut ist. Der Code liegt in `os/kernel/src/memory`.

| Modul | Aufgabe |
|---|---|
| `frames` | Verteilt den echten Speicher |
| `paging` | Seitentabellen: welche Adresse wohin zeigt und was dort erlaubt ist |
| `heap` | Kleine Stücke für den Kernel selbst |
| `space` | Der Adressraum eines Programms |
| `section` | Speicher, den sich mehrere teilen, auch Dateien im Speicher |
| `image` | Große Bibliotheken, die nur nach und nach geladen werden |
| `kept` | Bibliotheken des Systems, die im Speicher bleiben |
| `stacks` | Stapel für Threads, je mit einem Schutzbereich |
| `tlb` | Sagt den anderen Kernen, dass sich eine Zuordnung geändert hat |
| `user` | Der einzige Weg an den Speicher eines Programms |

## Echter Speicher: Rahmen

Ein Rahmen ist eine Seite im echten Speicher. `frames` verwaltet sie nach dem Buddy-Verfahren. Dabei wird ein großer Block so lange halbiert, bis er passt. Beim Freigeben wachsen Nachbarn wieder zusammen. Blöcke gibt es von 4 KiB bis 2 MiB.

- Jede Seite wird geleert, bevor sie jemand bekommt. So sieht kein Programm Reste eines anderen.
- Die Buchführung liegt getrennt vom Speicher. Wird etwas doppelt freigegeben, fällt das sofort auf und der Kernel hält an.
- Ein Teil bleibt für den Kernel zurückgelegt. Programme können ihm den Speicher also nicht ganz wegnehmen. Für sie gibt es `allocate_user`, das nie an diese Reserve geht.

## Seitentabellen und W^X

W^X heißt: Speicher ist beschreibbar oder ausführbar, aber nie beides. Wer Daten einschleust, kann sie dann nicht einfach starten. Das gilt im Kernel und in Programmen.

Manche Programme übersetzen Code erst beim Laufen, zum Beispiel Browser mit JavaScript. Sie verlangen oft Speicher, der alles darf. Den bekommen sie nur scheinbar. Schreibt das Programm, nimmt der Kernel das Ausführen weg. Führt es etwas aus, nimmt er das Schreiben weg. Beides zugleich gibt es auf keinem Prozessorkern.

Hat eine Programmdatei Abschnitte, die beides sein wollen, gilt dort dasselbe. Gepackte Programme brauchen das.

## Wie die Adressen aufgeteilt sind

Die untere Hälfte gehört dem Programm, die obere dem Kernel. In der oberen Hälfte liegen getrennt voneinander:

- der Kernel selbst, bei jedem Start woanders
- eine Abbildung des ganzen Speichers, ebenfalls zufällig verschoben. Dort, wo der Kernel liegt, hat sie eine Lücke
- die Geräte
- die Stapel des Kernels, je mit einem Schutzbereich daneben. Läuft ein Stapel über, gibt es sofort einen Fehler statt stiller Schäden

Auf Prozessoren mit der Lücke Meltdown hat jedes Programm eine zweite Seitentabelle. Darin steht vom Kernel nur das kleine Stück, das ein Systemaufruf zum Hineinkommen braucht.

## Heap des Kernels

Der Heap gibt dem Kernel kleine und mittlere Stücke. Bis 1 KiB kommen sie aus Seiten mit gleich großen Fächern. Größeres sind ganze Seitenblöcke bis 2 MiB.

Welche Fächer frei sind, steht in einer Bitkarte am Anfang der Seite. In freien Fächern liegen keine Zeiger. Wer über ein Fach hinausschreibt, kann so die Verwaltung nicht umlenken. Doppelte und falsche Freigaben erkennt der Heap.

## Adressraum eines Programms

`space` führt Buch über alle Bereiche eines Programms. Wie bei Windows gibt es drei Zustände:

| Zustand | Bedeutung |
|---|---|
| frei | Hier ist nichts |
| reserviert | Der Platz ist vergeben, kostet aber noch keinen Speicher |
| belegt | Dahinter steckt echter Speicher |

Bereiche beginnen auf Vielfachen von 64 KiB, weil Windows-Programme sich darauf verlassen. Wo sie liegen, ist je Prozess zufällig. 32-Bit-Programme bekommen Adressen, die in 32 Bit passen.

## Sections: geteilter Speicher und Dateien

Eine Section ist ein Stück Speicher, das mehrere Programme gleichzeitig einblenden können. Sie kann leer beginnen oder den Inhalt einer Datei zeigen. Unter Windows kennst du das als `CreateFileMapping`.

- Die Seiten gehören der Section, nicht dem Programm. Sie bleiben, solange jemand sie benutzt.
- Teile einer Datei werden erst geladen, wenn jemand darauf zugreift.
- Wird der Speicher knapp, können sie wieder weichen und kommen später aus der Datei zurück.
- Änderungen landen spätestens in der Datei, wenn das Programm die Ansicht schließt.
- Eine solche Ansicht ist nie ausführbar.

Große Bibliotheken lädt der Kernel ebenfalls nur so weit, wie sie gebraucht werden. Die mitgelieferten behält er im Speicher, damit Programme schneller starten. Wird der Platz knapp, gibt er sie wieder her.

## Mehrere Kerne

Jeder Prozessorkern merkt sich Zuordnungen in einem eigenen Zwischenspeicher, dem TLB. Nimmt der Kernel eine Seite weg, müssen alle Kerne sie dort vergessen. Erst danach darf der Speicher neu vergeben werden. Der Typ `Removed` sorgt dafür, dass man diese Reihenfolge nicht aus Versehen vertauscht.

## Zugriff auf Programmspeicher

Zeiger von Programmen sind nie vertrauenswürdig. Der Kernel fasst sie nur über `memory::user` an. Wie das geht, steht unter [Systemaufrufe](Kernel-Systemaufrufe.md).

## Wenn du hier etwas änderst

Halte die Reihenfolge der Sperren ein. Sie steht im Kopf der jeweiligen Datei. Bei Sections ist sie zum Beispiel: erst Adressraum, dann Section, dann Datei. Andersherum können zwei Threads für immer aufeinander warten.
