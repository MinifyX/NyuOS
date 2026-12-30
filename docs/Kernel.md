# Kernel

Der Kernel ist der Teil von NyuOS, der direkt auf der Hardware läuft. Er teilt Speicher und Rechenzeit auf, spricht mit den Geräten und passt auf, dass kein Programm einem anderen in die Quere kommt. Diese Seiten sind für dich, wenn du verstehen oder ändern willst, wie er das macht.

Der Kernel ist in Rust geschrieben, ohne Linux darunter und ohne die Standardbibliothek von Rust. Sein Code liegt in `os/kernel`. Er steht unter der GPL, Version 2 oder neuer.

## Was ihn besonders macht

Er versteht von sich aus, was Windows-Programme erwarten. Prozesse, Handles, Zugriffsrechte und Statuscodes haben dieselbe Form wie im Kernel von Windows, der NT heißt. Deshalb gibt es keine Übersetzung in ein anderes System dazwischen. Die Windows-Bibliotheken, die Programme laden, sind trotzdem eigene. Mehr dazu steht unter [Windows-Programme](Windows-Programme.md).

## Alle Seiten zum Kernel

| Seite | Worum es geht |
|---|---|
| [Start](Kernel-Start.md) | Vom Einschalten bis zum Schreibtisch |
| [Speicher](Kernel-Speicher.md) | Seiten, Adressräume, Heap, gemeinsamer Speicher |
| [Prozesse](Kernel-Prozesse.md) | Threads, Scheduler, Handles, Jobs, Pipes, Zeit |
| [Systemaufrufe](Kernel-Systemaufrufe.md) | Wie Programme mit dem Kernel sprechen |
| [Dateien](Kernel-Dateien.md) | FAT32, Partitionen, Rechte, Registry |
| [Geräte](Kernel-Geraete.md) | Datenträger, USB, Netzwerkkarten, Grafik |
| [Grafikkarte](Kernel-Grafikkarte.md) | 3D in der VM, Zusammensetzen, wie es weitergeht |
| [Netzwerk](Kernel-Netzwerk.md) | TCP/IP, Sockets, Firewall |
| [Sicherheit](Kernel-Sicherheit.md) | Tokens, Sandbox, Schutz in der CPU |
| [Entwickeln](Kernel-Entwickeln.md) | Bauen, testen, Fehler suchen, Regeln |

Neu hier? Dann lies zuerst [Aufbau](Aufbau.md), danach [Start](Kernel-Start.md) und [Systemaufrufe](Kernel-Systemaufrufe.md).

## Karte der Module

Alle Pfade liegen unter `os/kernel/src`. Fast jede Datei beginnt mit einem Absatz, der erklärt, wofür sie da ist.

| Bereich | Module |
|---|---|
| Start und Ausgabe | `main.rs`, `splash.rs`, `console.rs`, `serial.rs`, `input.rs` |
| Prozessor | `cpu.rs`, `cores.rs`, `interrupts.rs`, `apic.rs`, `port.rs` |
| Speicher | `memory/` |
| Prozesse und Threads | `process.rs`, `scheduler.rs`, `sync.rs`, `object.rs`, `job.rs`, `pe.rs`, `resource.rs`, `inspect.rs`, `helper.rs` |
| Nachrichten und Zeit | `pipe.rs`, `pipe/`, `delivery.rs`, `time.rs`, `timer.rs`, `clock.rs`, `alarm.rs`, `times.rs`, `care.rs` |
| Systemaufrufe | `syscall.rs`, `rules.rs` |
| Dienste und Protokolle | `services.rs`, `events.rs`, `trace.rs` |
| Dateien und Registry | `fat.rs`, `fat/`, `registry.rs` |
| Geräte | `pci.rs`, `virtio.rs`, `virtio/`, `usb.rs`, `usb/`, `intel.rs`, `acpi.rs`, `devices.rs`, `keyboard.rs`, `layouts.rs`, `mouse.rs`, `power.rs` |
| Ton | `sound.rs`, `sound/` |
| Netzwerk | `network.rs`, `network/`, `adapter.rs`, `computer.rs`, `identity.rs`, `watch.rs`, `firewall.rs`, `history.rs` |
| Rechte und Schutz | `security.rs`, `accounts.rs`, `rights.rs`, `agents.rs`, `signature.rs`, `revocation.rs`, `shield.rs`, `shield/`, `random.rs` |
| Oberfläche | `desktop.rs`, `desktop/`, `shell.rs`, `shell/`, `station.rs`, `clipboard.rs`, `atoms.rs`, `screen.rs`, `font.rs` |
| Tests und Messungen | `selftest.rs`, `selftest/`, `measure.rs` |

Einige Teile brauchen den Kernel gar nicht und sind deshalb eigene Pakete in `os/`. `netz` ist zum Beispiel das Netzwerk ohne Hardware, `krypto` die Verschlüsselung. Solche Pakete lassen sich einzeln prüfen.

## Was heute noch im Kernel steckt

Schreibtisch, Fensterrahmen, Taskleiste, Startmenü, Kalender und Sperrbildschirm zeichnet zurzeit der Kernel selbst. Das ist einfach und schnell, macht ihn aber größer, als er sein müsste. Ein Fehler in der Oberfläche kann so das ganze System anhalten.

Anderes ist schon draußen und läuft als normales Programm:

- die Eingabezeile
- der Virenschutz, soweit er Dateien untersucht
- die Apps, zum Beispiel Dateien und Einstellungen

Geplant:

- Schreibtisch, Fenster und Startmenü ziehen in eigene Prozesse um. Deshalb soll nichts Neues mehr in den Kernel, was nur die Oberfläche braucht.
- Den Kernel gibt es dann auch einzeln, mit einem kleinen Beispielsystem.
- Treiber, die nicht überall gebraucht werden, werden vom Kernel getrennt.

Auf die Fragen der Firewall und nach Administratorrechten muss man sich auch danach verlassen können. Kein Programm darf sie nachmachen oder selbst beantworten.

## Was noch nicht fest ist

Die Systemaufrufe gehören nur dem Kernel und den mitgelieferten Bibliotheken. Ihre Nummern und Parameter können sich jederzeit ändern. Programme sollen deshalb die Windows-Schnittstellen benutzen und nie direkt den Kernel.
