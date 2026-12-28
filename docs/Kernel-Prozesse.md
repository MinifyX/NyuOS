# Kernel: Prozesse

Ein Prozess ist ein laufendes Programm mit eigenem Speicher. Darin arbeiten ein oder mehrere Threads, also Abläufe, die gleichzeitig laufen können. Diese Seite erklärt, wie der Kernel sie startet, abwechseln lässt und verbindet.

## Prozesse

Der Code steht in `os/kernel/src/process.rs`. Zu einem Prozess gehören ein Adressraum, seine Handles, ein Token mit den Rechten, seine Schutzregeln und oft ein Job.

Beim Start passiert das:

1. Der Virenschutz sieht sich die Datei an.
2. `pe.rs` prüft und lädt die `.exe`. Der Inhalt gilt als feindlich, jeder Wert wird geprüft.
3. Der Kernel legt die Strukturen an, die Windows-Programme erwarten. Das sind vor allem PEB und TEB, die Beschreibungen von Prozess und Thread.
4. Der erste Thread beginnt in der `ntdll`. Sie lädt alle weiteren Bibliotheken und ruft dann das Programm auf.

Stürzt ein Programm ab, endet nur dieses Programm. Vorher bekommt es die Gelegenheit, den Fehler selbst zu behandeln, wie unter Windows.

## Threads und Scheduler

Der Scheduler entscheidet, welcher Thread auf welchem Prozessorkern läuft. Der Code steht in `os/kernel/src/scheduler.rs`.

- Es gibt 32 Prioritäten. Bis 15 sind sie normal, ab 16 gilt Echtzeit. Die höchste gewinnt.
- Sind mehrere gleich wichtig, wechseln sie sich alle 10 Millisekunden ab.
- Alle Kerne teilen sich die Warteschlangen. Ein freier Kern nimmt den nächsten Thread, der dort laufen darf.
- Wird ein Thread mit normaler Priorität lange übergangen, kommt er trotzdem kurz dran.
- Wer auf ein Ereignis gewartet hat, bekommt kurz etwas mehr Priorität. Dadurch reagieren Programme schneller auf Eingaben.
- Der Zeitgeber läuft nicht im festen Takt. Er wird nur gestellt, wenn etwas ansteht. Das spart Strom.

Ein Thread wird nur an einer Stelle beendet oder angehalten: kurz bevor er vom Kernel ins Programm zurückkehrt. So hält er dabei nie eine Sperre des Kernels.

## Sperren im Kernel

| Sperre | Wann du sie nimmst |
|---|---|
| `sync::SpinLock` | Für ganz kurze Abschnitte und in Interrupts. Der Kern macht solange nichts anderes |
| `scheduler::Mutex` | Für alles Längere. Wer warten muss, schläft |

Hält ein unwichtiger Thread einen `Mutex`, auf den ein wichtiger wartet, bekommt er dessen Priorität geliehen. Sonst könnte der wichtige sehr lange hängen.

## Objekte und Handles

Alles, was ein Programm vom Kernel bekommt, ist ein Objekt: eine Datei, ein Thread, ein Ereignis, ein Socket. Das Programm sieht davon nur eine Nummer, das Handle. Der Code steht in `os/kernel/src/object.rs`.

- An jedem Handle steht, was man damit darf. Geprüft wird bei jedem Aufruf neu.
- Eine Kopie darf nie mehr als das Original.
- Handles gelten nur im eigenen Prozess. Kinder erben sie, wenn beide Seiten das so angeben.
- Mit dem letzten Handle verschwinden die meisten Objekte. Ein laufender Prozess läuft natürlich weiter.
- Manche Objekte haben Namen, damit zwei Programme dasselbe finden. Programme in einer Sandbox haben dafür einen eigenen Bereich.

## Jobs

Ein Job fasst Prozesse zusammen und setzt ihnen Grenzen. Browser benutzen das für ihre Sandbox. Kinder landen automatisch im selben Job. Heraus kommt man nur, wenn der Job das für neue Prozesse erlaubt. Jobs lassen sich ineinander stecken, dann gelten die Grenzen aller Ebenen.

| Geht | Geht noch nicht |
|---|---|
| Anzahl der Prozesse | Rechenzeit |
| Speicher je Prozess und zusammen | Working Set, also Speicher, der gerade benutzt wird |
| Prioritätsklasse, fest vorgegeben | Feste Prozessorkerne |
| Zugriff auf Fenster und Zwischenablage | |
| Alles beenden, wenn der Job geschlossen wird | |

Was noch nicht geht, lehnt der Kernel mit einem Fehler ab. Er tut nicht so, als hätte es geklappt.

## Pipes

Eine Pipe ist eine Leitung zwischen zwei Programmen. Was eins hineinschreibt, liest das andere. Jede Richtung hat einen Puffer fester Größe. Ist er voll, wartet der Schreiber. Benannte Pipes können viele Verbindungen gleichzeitig haben. Der Code steht in `os/kernel/src/pipe.rs`.

Aufträge können im Hintergrund weiterlaufen, unter Windows heißt das überlappt. Das Ergebnis kommt in fester Reihenfolge: erst die Daten in den Speicher, dann das Ereignis, dann die Meldung an den Port. Wer geweckt wird, findet also immer schon das Ergebnis.

## Warten

Threads warten auf Ereignisse, Semaphore, Mutanten (so heißen Mutexe bei NT), Zeitgeber oder darauf, dass ein Prozess endet. Man kann auch auf mehrere Dinge gleichzeitig warten, wahlweise auf eins davon oder auf alle. Wer wartet, braucht keine Rechenzeit.

## Zeit

| Uhr | Wofür |
|---|---|
| `time::now()` | Läuft nur vorwärts, in Nanosekunden. Für Fristen und Messungen |
| `SystemTime` | Datum und Uhrzeit in UTC, im Format von Windows |

Benutze für Wartezeiten immer `now()`. Die Systemzeit kann springen, wenn jemand die Uhr stellt oder sie sich mit dem Internet abgleicht.
