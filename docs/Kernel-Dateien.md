# Kernel: Dateien

NyuOS speichert Dateien zurzeit auf FAT32. Das ist ein altes, einfaches Dateisystem, das fast jedes Gerät lesen kann. Rechte, Sperren und Freigaben kennt FAT32 nicht. Darum kümmert sich der Kernel zusätzlich. Der Code liegt in `os/kernel/src/fat.rs` und `os/kernel/src/fat/`.

| Modul | Aufgabe |
|---|---|
| `partition` | Findet die Laufwerke auf einem Datenträger |
| `fat` | Liest und schreibt FAT32 selbst |
| `tree` | Offene Dateien und Ordner, Rechte, Laufwerksbuchstaben |
| `name` | Lange und kurze Dateinamen |
| `file` | Eine geöffnete Datei mit ihrer Lesestelle |
| `locks` | Sperren auf Teilen einer Datei |
| `watch` | Meldet Programmen, was sich in einem Ordner ändert |

## Vom Datenträger zum Laufwerk

Ein Datenträger ist meist in Partitionen geteilt. `partition` liest beide üblichen Arten, GPT und das ältere MBR. Bei GPT gibt es die Tabelle zweimal. Ist die erste kaputt, nimmt der Kernel die zweite. Partitionen, die sich überschneiden oder über das Ende hinausragen, übergeht er.

Laufwerke werden nur Partitionen für gewöhnliche Daten. Die Startpartition und versteckte Partitionen bekommen keinen Buchstaben. Ein Datenträger darf auch ganz ohne Partitionen nur aus einem Laufwerk bestehen. C ist immer das Systemlaufwerk, weitere bekommen Buchstaben ab D.

## FAT32

Was auf dem Datenträger steht, gilt als nicht vertrauenswürdig. Jede Nummer wird geprüft, und jede Kette hat eine Obergrenze. Ein kaputter USB-Stick darf den Kernel nicht aufhängen.

Grenzen, die von FAT32 selbst kommen:

- Eine Datei ist kleiner als 4 GiB.
- Namen haben höchstens 255 Zeichen.
- Es gibt keine Rechte und keine Links.

### Wenn der Strom ausfällt

Geschrieben wird in einer festen Reihenfolge. Neues legt der Kernel erst vollständig an und trägt es dann ein. Altes trägt er erst aus und gibt es dann frei. Fällt dazwischen der Strom aus, geht höchstens etwas Platz verloren. Beim Umbenennen gibt es kurz zwei Namen für denselben Inhalt. Deshalb merkt sich der Kernel vorher in einem freien Sektor vor den Dateitabellen, was er umbenennt, und räumt den alten Namen beim nächsten Einhängen weg.

Das gilt für den Aufbau des Dateisystems. Was ein Programm gerade halb geschrieben hat, bleibt halb geschrieben.

Einstellungen, die dem Kernel gehören, schreibt er mit `fat::replace`. Der neue Inhalt entsteht daneben und wird erst am Ende getauscht. Nimm das auch, wenn du eigene Einstellungen ergänzt.

Ein Test schaltet nach jedem einzelnen Sektor den Strom ab und prüft, was übrig bleibt.

Geplant: Btrfs statt FAT32, dazu Lesen und Schreiben von NTFS.

## Offene Dateien

Zu jeder offenen Datei gibt es im Kernel genau einen Knoten, `Node`, egal wie viele Programme sie offen haben. An ihm hängen Größe, Freigaben, Sperren und das Ergebnis des Virenschutzes.

- **Freigaben:** Wer eine Datei öffnet, sagt, was andere solange dürfen. Passt das nicht zusammen, kommt `SHARING_VIOLATION`, wie unter Windows.
- **Sperren:** Ein Programm kann Teile einer Datei sperren, geteilt oder nur für sich. Datenbanken wie SQLite brauchen das. Mit dem Schließen enden die Sperren.
- **Gleichzeitig:** Viele dürfen zugleich lesen, schreiben darf immer nur einer.

## Rechte

Jede Datei kann eine Zugriffsliste haben, wie bei NTFS. Weil FAT32 dafür keinen Platz hat, führt der Kernel eigene Dateien darüber. Er schreibt abwechselnd in zwei davon. So bleibt nach einem Stromausfall immer eine gültige übrig. Hat eine Datei keinen eigenen Eintrag, gilt der des nächsten Ordners darüber.

| Ort | Wer darf was |
|---|---|
| `C:\`, `C:\Windows`, `C:\Programme` | Gehört dem System. Benutzer dürfen lesen und starten, Administratoren alles |
| `C:\Benutzer\Name` | Gehört diesem Benutzer. Außer ihm kommen nur Administratoren und das System hinein |
| `C:\ProgramData` | Jeder darf etwas anlegen. Ändern kann es nur, wer es angelegt hat, lesen dürfen es alle Benutzer |
| Weitere Laufwerke | Jeder angemeldete Benutzer darf ablegen und ändern, Programme in einer Sandbox nicht |

Dateien des Kernels sind für alle Programme tabu, auch für Administratoren. Das betrifft zum Beispiel Konten, Regeln der Firewall und Ereignisse.

Steckst du ein Laufwerk an ein anderes System, gelten diese Rechte dort nicht. Verschlüsselt ist nichts.

## Netzlaufwerke

Ordner auf anderen Rechnern erreicht NyuOS über SMB 2.1 bis 3.1.1. Programme öffnen sie wie jede andere Datei, als `\\server\freigabe\datei` oder über einen Laufwerksbuchstaben. Das alte, unsichere SMB 1 gibt es nicht.

| Teil | Liegt in |
|---|---|
| Das Protokoll, ohne Netz und ohne Kernel | `os/smb` |
| Verbindungen, offene Dateien und Laufwerksbuchstaben | `os/kernel/src/shares.rs` |
| Verbinden, Trennen und gemerkte Laufwerke für Programme | `os/windows/mpr` |
| Seite „Netzwerk“ und Fenster „Verbinden“ | `net.rs` und `connect.rs` in `os/windows/dateien/src` |

- **Niemand meldet sich von selbst an.** Ein Pfad allein reicht nicht. Erst wenn ein Programm die Verbindung mit Namen und Kennwort herstellt, geht etwas ins Netz. Sonst könnte schon ein Bild mit einem Pfad zu einem fremden Rechner die Anmeldung verraten.
- **Verbindungen gehören dem Benutzer.** Andere Benutzer sehen sie nicht, Programme in einem Container kommen nicht heran.
- **Jede Antwort ist unterschrieben oder verschlüsselt.** Passt das nicht, endet die Verbindung.
- **Ein stiller Server hält nichts lange auf.** Der erste Zugriff wartet höchstens zehn Sekunden. Danach scheitern alle weiteren 15 Sekunden lang sofort.
- **Gemerkte Laufwerke** stehen in der Registry unter `HKEY_CURRENT_USER\Network`, das Kennwort verschlüsselt. Nach dem Anmelden sind sie wieder da. Verbunden wird erst beim ersten Zugriff, und nur im selben Netz wie damals.

Programme direkt von einer Freigabe starten, Änderungen dort melden und verteilte Freigaben (DFS) gehen noch nicht. Die Tests heißen `freigaben`, `freigaben-still` (der Server verstummt mitten im Betrieb) und `verbinden` (das Fenster, mit der Tastatur bedient), ihr Dateiserver steht in `os/gegensmb.py`.

## Papierkorb

Jeder Benutzer hat auf jedem Laufwerk einen eigenen Bereich in `$Recycle.Bin`, aufgebaut wie bei Windows. Hinein legen Programme und Bibliotheken, der Kernel stellt nur die passenden Rechte.

## Registry

Die Registry ist der Ort, an dem Windows-Programme ihre Einstellungen ablegen. In NyuOS ist sie kein eigenes Format. Ein Schlüssel ist ein Ordner, ein Wert ist eine Datei darin, deren Name mit `=` beginnt.

| Teil | Liegt in |
|---|---|
| Für alle, `HKEY_LOCAL_MACHINE` | `C:\Windows\Registry` |
| Je Benutzer, `HKEY_CURRENT_USER` | `C:\Benutzer\Name\Registry` |

Der Kernel übersetzt die Namen und prüft die Rechte, siehe `os/kernel/src/registry.rs`. Die Werte lesen und schreiben die Windows-Bibliotheken mit den Rechten des Programms. Verknüpfte Schlüssel gibt es noch nicht.

## Wenn du hier etwas änderst

- Die Reihenfolge der Sperren steht im Kopf von `tree.rs`.
- Überleg bei jedem Schreiben, was nach einem Stromausfall genau an dieser Stelle übrig ist.
- `os/kernel/src/fat/test.rs` vergleicht das Dateisystem mit einem einfachen Modell. Ergänze dort, was du Neues baust.
