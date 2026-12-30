# Ausprobieren

Fertige Downloads gibt es noch nicht. Du baust NyuOS aus dem Quelltext und startest es in einer virtuellen Maschine. Das macht ein einziges Skript.

## Was du brauchst

- **Python 3** für das Skript `run.py`.
- **QEMU**, das Programm für die virtuelle Maschine.
- **Rust** mit vier zusätzlichen Zielen. Ein Ziel sagt dem Compiler, wofür er übersetzt.

```sh
rustup target add x86_64-unknown-none x86_64-unknown-uefi x86_64-pc-windows-msvc i686-pc-windows-msvc
```

Die virtuelle Maschine bekommt 4 GB Arbeitsspeicher und bis zu acht Prozessorkerne, höchstens aber die Hälfte von deinen.

**Windows:** Schalte das Feature „Windows-Hypervisor-Plattform“ ein. Damit läuft NyuOS viel flüssiger, und `run.py` benutzt es von selbst.

**macOS:** QEMU kommt mit `brew install qemu`. Der Befehl für Python heißt dort `python3`.

**Meldung „UEFI-Firmware edk2-x86_64-code.fd nicht gefunden“:** Diese Datei gehört zu QEMU, und ohne sie startet die virtuelle Maschine nicht. Das Skript sucht sie im Ordner `share` neben dem QEMU-Programm und in `share/qemu` eine Ebene darüber. Manche QEMU-Pakete legen sie woanders ab oder nennen sie anders.

## Starten

```sh
cd os
python run.py
```

Der erste Lauf dauert, weil alles übersetzt wird. Danach öffnet sich ein Fenster mit NyuOS. Beim ersten Mal kommt die [Einrichtung](Bedienung.md#beim-ersten-start). Dort gibst du dir einen Namen und auf Wunsch ein Kennwort. Klickst du nur auf „Weiter“, heißt das Konto „Nutzer“ und hat keins. Es ist immer Administrator.

Wie es weitergeht, steht unter [Bedienung](Bedienung.md).

## Was beim Neustart bleibt

Laufwerk C liegt in der Datei `os/build/c.img`. Startest du `run.py` neu, bleiben deine Ordner unter `C:\Benutzer`, die Konten und Programme, die du in NyuOS installiert hast. Die Dateien von NyuOS selbst werden erneuert.

Ist das Laufwerk beschädigt, legt das Skript ein neues an und hebt das alte als `c-alt.img` auf.

Ein zweites Laufwerk hängst du mit `python run.py --laufwerk` an. Was darauf liegt, bleibt auch.

## Eigene Programme hineinbekommen

1. Lege den Ordner `os/eigene` an.
2. Kopiere dein Programm hinein, am besten in einen Unterordner mit allen seinen Dateien.
3. Starte `python run.py` neu.

In NyuOS liegt es dann unter `C:\Programme`. Du findest es im Startmenü, oder du startest es in der Eingabezeile mit seinem Namen. Am ehesten klappt es mit Programmen, die ohne Installation laufen.

Zwei Ordnernamen haben eine Bedeutung: Liegt Notepad++ in `os/eigene/npp`, öffnet NyuOS damit Textdateien. Liegt 7-Zip in `os/eigene/7zip`, öffnet es damit Archive.

Andere Dateien legst du nach `os/disk`. Sie landen direkt auf Laufwerk C.

Startet ein Programm nicht, ruf es in der Eingabezeile auf. Dort steht dann oft, welche Funktion oder Bibliothek fehlt. Schick diese Meldung gerne an [ideas@nyuos.de](mailto:ideas@nyuos.de).

## Auf einem echten PC

```sh
python run.py --iso
```

Das Ergebnis ist `os/build/nyuos.iso`. Du kannst es zum Beispiel mit Ventoy von einem USB-Stick starten.

Gut zu wissen:

- Es ist kaum auf echten PCs getestet. Vielleicht startet es bei dir nicht.
- Installieren kannst du NyuOS noch nicht. Laufwerk C liegt nur im Arbeitsspeicher, nach dem Ausschalten ist alles weg.
- Netzwerk geht nur über Kabel und nur mit Karten von Intel.
- Sichere vorher deine Daten und zieh Laufwerke ab, die du nicht brauchst.
