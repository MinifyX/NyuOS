# Kernel: Systemaufrufe

Ein Programm darf selbst keine Datei öffnen und kein Paket senden. Es bittet den Kernel darum. So eine Bitte heißt Systemaufruf. Hier siehst du den ganzen Weg und wie du einen neuen Aufruf ergänzt.

## Der Weg eines Aufrufs

```text
Programm            CreateEventW
kernel32            wandelt in die Form von NT um
ntdll               NtCreateEvent: Nummer nach eax, dann syscall
---- Grenze zum Kernel ----
syscall_entry       Stapel wechseln, Register sichern
dispatch            Nummer und Schutzregeln prüfen
Call::run           der eigentliche Aufruf
before_return       Beenden oder Anhalten nachholen
---- zurück ins Programm ----
ntdll               Status steht in eax
```

1. In der `ntdll` hat jeder Aufruf ein winziges Stück Code. Es lädt eine Nummer und führt den Befehl `syscall` aus. Die Bytes sind so angeordnet wie unter Windows, weil die Sandbox von Chrome und Firefox sie vergleicht.
2. `syscall_entry` in `os/kernel/src/interrupts.rs` wechselt auf den Stapel des Kernels und leert die Register. Wo die CPU es braucht, kommt der Schutz gegen Spectre und Meltdown dazu.
3. `dispatch` in `os/kernel/src/syscall.rs` prüft, ob es die Nummer gibt und ob die Schutzregeln des Prozesses sie erlauben.
4. `Call::run` ist ein großes `match` mit einem Zweig je Aufruf.
5. Zurück kommt immer ein `Status`. Das ist eine Zahl mit derselben Bedeutung wie unter Windows. `Status::SUCCESS` heißt, es hat geklappt.

## Eine Beschreibung für beide Seiten

Kernel und `ntdll` müssen sich einig sein. Deshalb steht alles nur einmal, im Paket `os/nt`:

| Datei | Inhalt |
|---|---|
| `os/nt/src/lib.rs` | Liste aller Aufrufe mit Nummer (`syscalls!`), Statuscodes, Rechte |
| `os/nt/src/calls.rs` | Parameter und Typen jedes Aufrufs (`calls!`) |
| übrige Dateien | Strukturen und Konstanten je Bereich, zum Beispiel `net.rs` oder `window.rs` |

Aus diesen Listen entstehen die Einsprünge der `ntdll` und die Konstanten im Kernel von selbst.

Namen mit `Nt` gibt es auch unter Windows. Namen mit `Nyu` sind eigene. Die Nummern sind immer eigene. Auch bei Windows ändern sie sich von Version zu Version und gehen Programme nichts an.

## Zeigern nie trauen

Ein Programm kann dem Kernel jede beliebige Zahl als Zeiger geben. Es kann den Speicher dahinter auch ändern, während der Kernel noch arbeitet. Deshalb gelten drei Regeln, sie stehen auch oben in `syscall.rs`:

1. Parameter genau einmal kopieren, dann prüfen, dann nur noch die Kopie benutzen.
2. Zeiger gehen ausschließlich über `memory::user`.
3. Rechte stehen am Handle und werden bei jedem Aufruf neu geprüft.

`memory::user` prüft, ob der ganze Bereich im Programm liegt. Zeigt der Zeiger ins Leere, bekommt das Programm `ACCESS_VIOLATION` und der Kernel läuft weiter. Kopieren lassen sich nur Typen, die `Plain` erfüllen. Sie haben keine Lücken zwischen ihren Feldern, durch die sonst alter Speicherinhalt nach außen käme.

Greif nie selbst auf eine Adresse aus dem Programm zu, auch nicht „nur kurz zum Lesen“.

## So sieht ein Aufruf aus

Der einfachste Fall schreibt die Uhrzeit an eine Stelle im Programm:

```rust
NtQuerySystemTime => {
    write(self.argument(1)?, SystemTime::now().0)?;
    DONE
}
```

Das Fragezeichen bricht mit dem passenden Status ab, wenn etwas nicht geht. Diese Helfer brauchst du am häufigsten:

| Helfer | Aufgabe |
|---|---|
| `argument(n)`, `arguments()` | Parameter holen, egal ob aus Register oder Stapel |
| `get(…)`, `get_event(…)`, `get_process(…)` | Objekt zu einem Handle, mit Prüfung der Rechte |
| `give(…)` | Neues Handle anlegen und ins Programm schreiben |
| `check_memory()` | Vor Anlagen, die Speicher des Kernels kosten |

## 32-Bit-Programme

Der Kernel kennt nur Aufrufe mit 64 Bit. Ein 32-Bit-Programm lädt eine 32-Bit-`ntdll`. Sie rechnet kurze Zeiger und Strukturen um, schaltet die CPU für einen Moment auf 64 Bit und macht dann denselben Aufruf. Unter Windows heißt dieses Prinzip WOW64.

Das Umrechnen steht in `os/windows/ntdll/src/native_32.rs`, das Umschalten in `os/windows/base/src/narrow.rs`. Einen zweiten Eingang in den Kernel gibt es dafür nicht. Der Kernel verlässt sich auch nicht auf das Umrechnen und prüft wie immer alles selbst.

## Einen neuen Aufruf ergänzen

Überleg zuerst, ob es wirklich einer sein muss. Was ein Programm allein kann, gehört in eine Bibliothek.

1. Trag ihn in `os/nt/src/lib.rs` unten in `syscalls!` ein, mit der nächsten freien Nummer.
2. Schreib die Parameter in `calls!` in `os/nt/src/calls.rs`.
3. Ergänze den Zweig in `Call::run` in `os/kernel/src/syscall.rs`.
4. Hat er mit Fenstern zu tun? Dann gehört er in `is_window_call` in `os/kernel/src/rules.rs`. Sonst können Programme ohne Fensterrechte ihn benutzen.
5. Enthält er Strukturen mit Zeigern? Dann braucht `native_32.rs` eine Umrechnung.
6. Ruf ihn aus der passenden Windows-Bibliothek auf.
7. Ergänze Prüffälle in `os/programs/src/bin/angriff.rs`: falsche Zeiger, falsche Handles, fehlende Rechte, zu große Längen.

Der Test `zufall` ruft neue Aufrufe von selbst mit zufälligen Werten auf. Er verlangt, dass jeder Aufruf auch mindestens dreimal gelingt. Findet er dafür nie passende Werte, hilf ihm in `angriff.rs`. Ausnahmen stehen in `os/kernel/src/selftest/programs.rs` und brauchen einen guten Grund.
