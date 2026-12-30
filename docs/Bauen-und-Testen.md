# Bauen und Testen

Was du dafür installieren musst, steht unter [Ausprobieren](Ausprobieren.md). Alle Befehle laufen im Ordner `os`.

## run.py

| Befehl | Was er macht |
|---|---|
| `python run.py` | Bauen und mit Fenster starten |
| `python run.py --laufwerk` | Dazu ein zweites Laufwerk, dessen Inhalt bleibt |
| `python run.py --zweiter-bildschirm` | Mit zwei Bildschirmen, jeder in seinem Fenster |
| `python run.py --iso` | `build/nyuos.iso` für echte PCs bauen |
| `python run.py --test` | Alle Tests ohne Fenster |
| `python run.py --test programme tastatur` | Nur einzelne Tests |
| `python run.py --test --zeigen fenster` | Mit Fenster, zum Zuschauen |

Die serielle Ausgabe des Kernels erscheint in deinem Terminal. Dort stehen Meldungen und Abstürze.

Ergebnisse liegen in `build`, Übersetztes in `target`. Beides darfst du löschen. In `build/c.img` steckt aber auch dein Laufwerk C aus NyuOS.

## Tests in der virtuellen Maschine

Jeder Test startet eine eigene virtuelle Maschine mit einem Kernel, der zusätzlich Prüfungen enthält. Er besteht, wenn alle erwarteten Texte in der Ausgabe stehen. Am Ende steht je Test „OK“ oder „FEHLER“ mit der Dauer.

- Die Namen und die erwarteten Texte stehen in `run.py` unter `TESTS`.
- Namen mit `-32` prüfen dasselbe mit 32-Bit-Programmen.
- Namen mit `-kerne` laufen mit mehreren Prozessorkernen.
- Mehrere Maschinen laufen gleichzeitig. Wie viele, bestimmst du mit der Umgebungsvariable `VMS`. Wird dein Rechner zu langsam, nimm weniger:

```sh
VMS=2 python run.py --test programme
```

Ein voller Lauf dauert lange. Beim Arbeiten genügen die Tests, die zu deiner Änderung passen.

Die Tests nehmen auch Programme aus `os/fremd`. Manche sind fremd, andere sind eigene, die ein fremder Compiler übersetzt hat. Woher sie kommen und wie sie gebaut sind, steht in `os/fremd/README.md`.

## Tests ohne virtuelle Maschine

Bausteine wie `netz`, `krypto`, `ssh` oder `mediathek` haben normale Rust-Tests. Unter Linux genügt der normale Befehl:

```sh
cargo test --manifest-path xml/Cargo.toml
```

Für Windows ist `os/.cargo/config.toml` auf Programme ohne Standardbibliothek eingestellt. Dort überschreibst du die Einstellungen, hier mit den Buildtools von Visual Studio:

```sh
RUSTFLAGS="" cargo test --manifest-path netz/Cargo.toml --target x86_64-pc-windows-msvc --config 'target.x86_64-pc-windows-msvc.linker="link"'
```

Die Schreibweise mit `RUSTFLAGS=""` davor braucht eine Shell wie Git Bash.

## probe.py: etwas ausprobieren

`probe.py` startet NyuOS und spielt Tastatur und Maus. Jede Angabe dahinter ist ein Schritt.

```sh
python probe.py "C:\Programme\hallo.exe" offen
python probe.py --unsichtbar "C:\Programme\hallo.exe" +2 @bild.png
```

| Schritt | Bedeutung |
|---|---|
| `TEXT` | In die Konsole tippen, dann Enter |
| `=TEXT` | Nur tippen, ohne Enter |
| `~TASTEN` | Tasten drücken |
| `!X,Y` | Klick |
| `%X,Y` | Doppelklick |
| `?X,Y` | Rechtsklick |
| `>X,Y>X,Y` | Ziehen |
| `<X,Y<X,Y` | Maus bewegen |
| `+SEKUNDEN` | Warten |
| `@DATEI` | Bildschirmfoto |
| `^BxH` | Größe des Bildschirms ändern, nur mit `--karte` |
| `offen` | Am Ende offen lassen |

Nützliche Optionen:

| Option | Bedeutung |
|---|---|
| `--unsichtbar` | Ohne Fenster |
| `--karte` | Mit der Grafikkarte der virtuellen Maschine und eigenem Treiber |
| `--netz` | Mit Netzwerk |
| `--laufwerk` | Mit zweitem Laufwerk |
| `--bildschirm=1024x768` | Andere Auflösung |

Die Koordinaten gelten für 1280 x 800, wenn du nichts anderes angibst. Das Laufwerk ist jedes Mal frisch. Das Protokoll liegt in `build/probe/log.txt`. Alle Schritte und Optionen stehen oben in `probe.py`.

## messen.py: läuft es flüssig?

`messen.py` zieht Fenster, öffnet Menüs und misst, wie lange der Kernel für jedes Bild braucht. Ist etwas zu langsam, endet es mit einem Fehler.

```sh
python messen.py
python messen.py 1920x1080 --laeufe=5
```

Eingestellt ist die Beschleunigung von Windows. Unter Linux hängst du `--beschleuniger=kvm` an, auf einem Mac mit Intel-Prozessor `--beschleuniger=hvf`. Mit `--beschleuniger=tcg` geht es überall, nur viel langsamer.

Beim Umbauen am Zeichnen hilft ein Vergleich. Damit siehst du, ob sich die Bilder geändert haben:

```sh
python messen.py --bilder=vorher
# jetzt umbauen
python messen.py --bilder=nachher --vergleich=vorher
```

Vergleiche Zeiten nur auf demselben Rechner und schließ vorher andere große Programme.

## Wenn etwas klemmt

| Problem | Das hilft |
|---|---|
| UEFI-Firmware nicht gefunden | Siehe [Ausprobieren](Ausprobieren.md) |
| Sehr langsam | Hardware-Beschleunigung einschalten, unter Windows die „Windows-Hypervisor-Plattform“. Bei `--test` hilft das nicht, die Tests laufen immer ohne. |
| Ein Programm startet nicht | In der Konsole aufrufen und die Meldung lesen, siehe [Windows-Programme](Windows-Programme.md) |
| „Unbekannte Tests“ | Name mit der Liste `TESTS` in `run.py` vergleichen |
