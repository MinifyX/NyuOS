# Kernel: Entwickeln

Hier steht, wie du am Kernel arbeitest: bauen, testen, Fehler finden, und welche Regeln gelten. Die Grundlagen zu Werkzeugen und Befehlen findest du unter [Bauen und Testen](Bauen-und-Testen.md).

## Bauen

Du brauchst Rust, Python 3 und QEMU. Den Kernel baust du nicht einzeln. `run.py` im Ordner `os` übersetzt ihn, steckt ihn in das Startprogramm und startet beides:

```sh
python run.py
```

Ein paar Einstellungen sind anders als gewohnt:

- Der Kernel läuft ohne Betriebssystem darunter. Es gibt also nur `core` und `alloc`, kein `std`.
- Rechnungen, die überlaufen, halten auch im fertigen Kernel an. Lieber ein Absturz als eine falsche Länge.
- `os/kernel/linker.ld` bestimmt, was im Speicher wo liegt.

| Cargo-Feature | Wofür |
|---|---|
| `selftest` | Prüfungen und absichtliche Abstürze. Nur für `run.py --test` |
| `measure` | Zeitmessungen. Nur für `messen.py` |

## Selbsttests

Die Tests des Kernels laufen in einer echten virtuellen Maschine:

```sh
python run.py --test normal smap zufall
```

`run.py` sagt dem Kernel, welcher Test dran ist, und vergleicht die Ausgabe mit den erwarteten Texten.

| Art | Beispiel | So besteht er |
|---|---|---|
| Normaler Ablauf | `programme`, `datentraeger`, `netz` | Alles meldet OK |
| Absichtlicher Absturz | `nullzeiger`, `heapdoppelt`, `smap` | Der Kernel hält mit der richtigen Meldung an |
| Alte CPU | `altecpu` | Alle Umgehungen sind an, und es läuft trotzdem |
| Zufall | `zufall` | Der Kernel überlebt zufällige Systemaufrufe, verliert keinen Speicher, und fast jeder Aufruf gelingt auch einige Male |

Diese Tests passen zu häufigen Änderungen:

| Du änderst | Test |
|---|---|
| Speicher, Heap | `normal`, `programme`, `zufall` |
| Systemaufrufe | `programme`, `zufall`, `altecpu` |
| Dateisystem | `datentraeger`, `programme` |
| Scheduler, Sperren | `kerne` und Tests mit der Endung `-kerne` |
| Netzwerk | `netz`, `netz-82574`, `netz-82576` |
| Rechte, Sandbox | `programme`, `dienste` |
| Virenschutz | `schutz` |

### Einen Test ergänzen

- **Im Modul:** Viele Module haben eine Funktion `test()` hinter `#[cfg(feature = "selftest")]`. Für reine Logik ist das der beste Platz.
- **Absturz:** Neuer Zweig in `os/kernel/src/selftest.rs`, dazu ein Eintrag in `TESTS` in `os/run.py` mit der Meldung, die kommen muss.
- **Angriff aus einem Programm:** `os/programs/src/bin/angriff.rs`.
- **Ohne Kernel:** Steckt die Logik in einem eigenen Paket wie `netz`, reicht ein normaler Rust-Test.

## Fehler suchen

Stürzt der Kernel ab, steht „KERNEL-FEHLER“ auf dem Bildschirm und in der seriellen Ausgabe. Beim normalen Start landet sie in deinem Terminal, bei Tests in `serial.log` im Ordner des Tests unter `build`.

1. **Lies den Grund.** Bei einer verletzten Annahme steht gleich die Stelle im Quelltext dabei. Bei einem Fehler der CPU siehst du Stelle, Adresse und Register.
2. **Zieh die Basis ab.** Der Kernel liegt jedes Mal woanders. Bei einem Fehler der CPU steht deshalb „Kernel ab“ hinter der Stelle. Stelle minus diese Zahl ist der Abstand vom Anfang des Kernels. Zähl die Startadresse aus `linker.ld` dazu, dann hast du die Adresse in der ELF-Datei.
3. **Mach es kleiner.** Mit `println!` schreibst du in die serielle Ausgabe. Mit `probe.py` spielst du dieselben Schritte immer wieder ab.
4. **Halt es fest.** Schreib einen Test, der ohne deine Korrektur scheitert.

| Was du siehst | Woran es oft liegt |
|---|---|
| Alles steht, keine Meldung | Zwei Sperren in falscher Reihenfolge, oder ein `SpinLock` wird zu lange gehalten |
| Seitenfehler knapp neben einem Stapel | Zu tiefe Rekursion oder große Felder auf dem Stapel |
| Heap meldet doppelte Freigabe | Ein roher Zeiger hat zwei Besitzer |
| Nur mit mehreren Kernen | Test mit der Endung `-kerne` benutzen |
| Nur bei 32 Bit | Umrechnung in `native_32.rs` prüfen |

## Regeln für unsafe

Mit `unsafe` sagst du dem Compiler, dass du selbst für die Sicherheit sorgst. In einem Kernel geht es nicht ohne, aber es soll selten bleiben.

- Such zuerst einen vorhandenen Helfer. Für Programmspeicher ist das immer `memory::user`.
- Halte den Block klein und kapsle ihn in eine sichere Funktion.
- Funktionen, die selbst `unsafe` sind, haben einen Abschnitt `# Safety`. Dort steht, was der Aufrufer zusichern muss.
- Nichts, was von außen kommt, darf einen Zeiger, eine Länge oder einen Index bestimmen, ohne geprüft zu sein.

## Von außen kommt nur Feindliches

Programme, Dateien, Pakete und Geräte können alles Mögliche liefern. Dafür gilt überall dasselbe:

- Einmal kopieren, dann prüfen, dann nur die Kopie benutzen.
- Rechne mit `checked_add` und ähnlichen Funktionen, wenn eine Zahl von außen kommt.
- Gib einen Status zurück. Ein `unwrap` oder `assert!` ist nur für Fehler im Kernel selbst da. Kann ein Programm ihn auslösen, ist das eine Lücke.
- Alles braucht eine Obergrenze: Längen, Anzahlen, Wartezeiten, Tiefe.
- Prüfe mit `check_memory`, bevor ein Programm den Kernel etwas Großes anlegen lässt.

## Welche Prüffälle dazugehören

Zu neuem Code gehört mehr als der Fall, der klappt:

1. leer, eins, genau an der Grenze, eins darüber
2. ein Zeiger ins Leere, in den Kernel, über das Ende eines Bereichs hinaus
3. ein falsches Handle, eins der falschen Art, eins ohne das nötige Recht
4. derselbe Aufruf aus zwei Threads zugleich
5. das Programm wird mittendrin beendet
6. bei Dateien ein Stromausfall mittendrin

## Kleinigkeiten

- Jede Datei beginnt mit der Zeile zur Lizenz und einem kurzen Absatz, wofür sie da ist.
- Kommentare erklären, warum etwas so ist, auf Deutsch. Namen im Code sind englisch.
- Hält dein Code mehrere Sperren, schreib die Reihenfolge in den Kopf der Datei.
- Neues, das nur die Oberfläche braucht, gehört nicht mehr in den Kernel.

Fremde Pull Requests nimmt NyuOS noch nicht an. Wie du trotzdem helfen kannst, steht unter [Mitmachen](Mitmachen.md).
