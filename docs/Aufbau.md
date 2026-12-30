# Aufbau

Diese Seite ist für dich, wenn du dich im Quelltext zurechtfinden willst. Alles vom System liegt unter `os/`.

## Die Schichten

```text
Windows-Programm (.exe, unverändert)
        |
kernel32, user32, gdi32 und viele mehr     os/windows
        |
ntdll                                      os/windows/ntdll
        |  Systemaufruf
Kernel                                     os/kernel
        |
Geräte: Festplatte, Netzwerkkarte, Bildschirm
```

1. **Der Starter** (`os/boot`) ist ein UEFI-Programm. UEFI ist die Firmware, die ein PC beim Einschalten ausführt. Der Starter hat den Kernel eingebaut und übergibt ihm Speicher, Bildschirm und Uhrzeit. Was dabei übergeben wird, steht in `os/bootinfo`.
2. **Der Kernel** (`os/kernel`) verwaltet Speicher, Prozesse, Dateien, Netzwerk und Rechte. Auch Fenster, Taskleiste und Startmenü zeichnet er zurzeit selbst, siehe `os/kernel/src/desktop`. Mehr steht unter [Kernel](Kernel.md).
3. **Die Windows-Bibliotheken** (`os/windows`) laufen im Prozess des Programms. Nur die `ntdll` spricht mit dem Kernel, die anderen bauen auf ihr auf. Mehr steht unter [Windows-Programme](Windows-Programme.md).
4. **Die Programme** benutzen dieselben Bibliotheken wie fremde Software. Auch Dateien, Fotos und die Einstellungen sind normale `.exe`-Dateien. Mehr steht unter [Apps](Apps.md).

Was Kernel und Bibliotheken gemeinsam kennen müssen, steht nur einmal in `os/nt`: Fehlercodes, Rechte, Strukturen und die Liste der Systemaufrufe.

## Ordner unter os

Jeder Ordner mit einer `Cargo.toml` ist eine Crate, so heißt in Rust ein Paket.

| Ordner | Inhalt |
|---|---|
| `boot`, `bootinfo` | Starter und Übergabe an den Kernel |
| `kernel` | Der Kernel samt Oberfläche |
| `nt` | Gemeinsame Konstanten, Strukturen und Systemaufrufe |
| `windows` | Windows-Bibliotheken und die mitgelieferten Programme |
| `programs` | Winzige Prüfprogramme, die direkt mit dem Kernel sprechen |
| `fremd` | Testprogramme, die fremd sind oder mit fremden Compilern gebaut wurden, mit Herkunft und Lizenz |
| `disk` | Kommt unverändert auf Laufwerk C |
| `eigene` | Deine Programme zum Ausprobieren, legst du selbst an, steht nicht in Git |
| `daten` | Zertifikate, Gerätenamen und andere Daten |
| `auszug` | Macht aus Teilen eigene Repos, siehe [Apps](Apps.md) |

## Bausteine ohne Kernel

Viele Teile sind eigene Crates und wissen nichts vom Kernel. Uhr, Zufall und Geräte bekommen sie von außen. So laufen ihre Tests auf jedem Rechner, ohne virtuelle Maschine.

| Bereich | Crates |
|---|---|
| Zeichnen und Schrift | `grafik`, `truetype`, `schriftsatz` (Umbruch und Schreibrichtung), `bilder` (WebP und TIFF lesen) |
| Netzwerk | `netz`, `http`, `ssh`, `nts` (sichere Uhrzeit) |
| Verschlüsselung | `krypto`, `tls`, `zert` (Zertifikate) |
| Konten und Protokolle | `konten`, `ereignisse`, `aufgaben` (geplante Aufgaben) |
| Virenschutz | `signaturen` |
| Ton | `klang` |
| Kern der Apps | `ordner` (Dateien), `mediathek` (Fotos) |
| Formate für Windows-Programme | `xml`, `dom`, `typen`, `verbund` (Verbunddateien, etwa alte Office-Dateien und MSI-Pakete) |

`grafik` benutzen sowohl der Kernel als auch die `gdi32`, also die Zeichenbibliothek für Programme. Deshalb sehen Rahmen und Fensterinhalt gleich aus.

## Wie daraus ein System wird

`os/run.py` übersetzt alles, legt die Dateien auf ein Laufwerksabbild und startet QEMU:

- Bibliotheken mit 64 Bit kommen nach `C:\Windows\System32`, die mit 32 Bit nach `C:\Windows\SysWOW64`. Beide entstehen aus demselben Quelltext.
- Programme kommen nach `C:\Programme`.
- Laufwerk C ist mit FAT32 formatiert. Das Abbild schreibt `os/fat32.py`, eine ISO baut `os/iso.py`.

## Außerhalb von os

| Ordner | Inhalt |
|---|---|
| `docs` | Diese Seiten |
| `schutz` | Prüft vor jedem Commit auf Schlüssel und Kennwörter, siehe [Mitmachen](Mitmachen.md) |
| `web` | Die Webseite |
| `logo` | Logo und Symbole |
