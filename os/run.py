# SPDX-License-Identifier: GPL-2.0-or-later
"""Baut das System und startet es in QEMU.

  python run.py          mit Fenster starten
  python run.py --zweiter-bildschirm   mit zwei Bildschirmen, jeder in seinem Fenster
  python run.py --iso    build/nyuos.iso für echte PCs, zum Beispiel mit Ventoy
  python run.py --test   alle Tests ohne Fenster, Bilder landen in build/test
  python run.py --test programme smap   nur diese Tests
  python run.py --test --zeigen fremde  zum Zuschauen: nacheinander, jeder in einem Fenster
"""
import base64, cmath, threading, hashlib, json, math, operator, os, random, re, shutil, socket, struct, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timedelta, timezone
from pathlib import Path

import browserzeichen, fat32, iso, klaenge, schriftnamen
import gegennetz
from gegennetz import Net

ROOT = Path(__file__).resolve().parent
BUILD = ROOT / "build"
QEMU = shutil.which("qemu-system-x86_64") or r"C:\Program Files\qemu\qemu-system-x86_64.exe"
# Windows legt "share" neben das Programm, Homebrew neben den Ordner "bin".
FIRMWARE = next((path for path in (Path(QEMU).parent / "share" / "edk2-x86_64-code.fd",
                                   Path(QEMU).parent.parent / "share/qemu/edk2-x86_64-code.fd")
                 if path.is_file()), None)
# Größer als die Fristen im Kernel, damit der selbst sagen kann, was hängt.
TIMEOUT = 60
VISIBLE = "--zeigen" in sys.argv
OK, CRASH, END = "Grundsystem: OK", "KERNEL-FEHLER", "System angehalten."
# Name -> Texte, die in der Ausgabe stehen müssen
# In einem Stück, damit auch nichts zu viel passiert, etwa ein Klick auf ein gesperrtes Fenster
WINDOW = [OK, "Fenster sagt: Hallo Nyu!\nAntwort: 2\nZähler: 1\nZähler: 2\nGezeichnet: nein\n"
              "Zeichnung gelöscht\nGezeichnet: ja\nZähler: 3\nEigenschaften: OK\nFenster zu\n", "Hallo aus einem eigenen Prozess!"]
# Der zweite Teil der langsamen Läufe, eine eigene VM
LATER = ["Test Effekte: OK", "Test Rechte-Abfrage: OK", "Test Taskleiste: OK", "Test Aufklappmenüs: OK", "Test Ausführen: OK", "Test Mitteilungen: OK", "Test Pille: OK", "Test Kontrollzentrum: OK",
         "Test Startmenü: OK"]
NET_OK = ["netz-nein: OK\n", "Zurückgezogen: OK\n", "Unterschriften im Netz: OK\n", "Vertrauenslisten: OK\n", "Server: OK\n", "Von außen: OK\n", "\nnetz: OK\n", "netz-server: OK\n", "netz-widerruf: OK\n"]
# Netzwerkkarten, die QEMU nachbildet
CARDS = {"netz": "virtio-net-pci,disable-legacy=on", "netz-82574": "e1000e", "netz-82576": "igb"}
# These would take too long in one VM. "-1" does the first part on the same hardware, without anybody typing afterwards.
HALVED = {*CARDS, "kuerzel", "layouts", "karte-allein", "3-gb-speicher", "usb", "ausschalten", "neustart"}
FIRST = [OK, "Test Seiten: OK", "Test Heap: OK", "Test Threads: OK", "Test Fenster: OK", "Test Sperrbild: OK"]
TESTS = {
    "normal": [OK, "Test Tastenkürzel: OK", "Test Seiten: OK", "Test Heap: OK", "Test Uhr: OK", "Test Echtzeit: OK",
               "Test Threads: OK", "Tastatur: bereit", "Maus: bereit", "Test Fenster: OK", "Test Sperrbild: OK"],
    "normal-2": [OK, "Tastatur: bereit", "Maus: bereit", *LATER],
    # Startmenü und Kalender in Bewegung und das Dock. Das kostet Sekunden, darum nur hier.
    "leiste": [OK, "Test Bewegungen: OK", "Test Dock: OK", "Test Glas: OK", "Test Mitteilungen: OK", "Test Startmenü: OK"],
    "leiste-2": [OK, "Test Lautstärke: OK", "Test Pille: OK", "Test Anheften: OK", "Test Kontrollzentrum: OK"],
    # Der Übergang vom Sperrbild zum Schreibtisch, jede Art, auch auf drei Bildschirmen
    "entsperren": [OK, "Test Entsperren: OK"],
    # Mit simulierter Zeit: Windows weckt QEMU sonst oft nur alle 15,6 ms.
    "zeitgenau": [OK, "Test Uhr: OK (20 x 10 ms: 200 ms)", "Test Threads: OK", "Test Fenster: OK", "Test Sperrbild: OK"],
    "zeitgenau-2": [OK, *LATER],
    "tastatur": [OK, ", Zy {@} 123! éÔ´x\n", "\"Grüße\" gibt es nicht als Befehl", "MiB frei", "cmd.exe", "Hallo aus einem eigenen Prozess!",
                 "Willkommen.txt", "Besitzer: SYSTEM\n", "Benutzer darf: lesen, ausführen\n", "Dieses Programm greift gleich", "abgestürzt: Speicherzugriff verboten", *LATER],
    # Stellt in den Einstellungen auf Englisch um und wechselt mit Starttaste+Leertaste zurück. Getippt wird beide Male dasselbe.
    "layouts": [OK, "Tastatur 0000:0000: 409", "echo yz-\nyz-\n", "echo zyß\nzyß\n", "echo zy\nzy\n", *LATER],
    # Lässt die Tastatur erkennen. Auf Probe gilt es nur, bis das Fenster zugeht, erst übernommen bleibt es.
    "erkennen": [OK, "echo zyß\nzyß\n", "Tastatur 0000:0000: 409", "echo yz-\nyz-\n", "echo 1yz\n1yz\n", "Tastatur 0627:0001: 407", "echo 2zy\n2zy\n", "echo 3yz\n3yz\n", *LATER],
    # Die Hälfte der Prüfungen vor dem Tippen, sonst reicht auf einem ausgelasteten PC die Zeit nicht. Die andere läuft unter dem Namen ohne „-1“, ebenso bei „fruehtippen“ und „tastatur“.
    "erkennen-1": [OK, "Test Fenster: OK", "Test Sperrbild: OK"],
    "vorlage-1": [OK, "Test Fenster: OK", "Test Sperrbild: OK"],
    # Tauscht zwei Tastenkürzel, belegt eine freie Taste mit einem Programm und probiert beides aus.
    "kuerzel": [OK, "Unbekannt: pruefung", *LATER],
    # Stellt auf die Vorlage „macOS“ um. Danach kopiert ⌘C in „Dateien“, und in der Konsole bricht es nichts ab.
    "vorlage": [OK, "echo mac\nmac\n", "echo NyuOS\nNyuOS\n", *LATER],
    # Wer schon während des Starts tippt, darf Tastatur und Maus nicht lahmlegen.
    "fruehtippen": [OK, "Hallo aus einem eigenen Prozess!", *LATER],
    "fruehtippen-1": [OK, "Test Fenster: OK", "Test Sperrbild: OK"],
    "programme": [OK, "Test Grenzen: OK", "Test 32 Bit: OK", "Test Trennung: OK", "Test Programmdateien: OK",
                  "Test Gerechtigkeit: OK", "Test Fensterangriffe: OK", "Test Adressräume: OK",
                  "Test Aufräumen: OK", "Test Programme: OK"],
    # CPU mit Meltdown-Lücke und ohne SMEP/SMAP, alle Umgehungen eingeschaltet.
    "altecpu": [OK, "Test Meltdown-Schutz: OK", "Test 32 Bit: OK", "Test Trennung: OK", "Test AVX: diese CPU kann es nicht", "Test Programme: OK"],
    # Zufällige Aufrufe auf beiden
    "zufall": [OK, "Test Zufall: OK"],
    "zufall-alt": [OK, "Test Zufall: OK"],
    "datentraeger": [OK, "Test Datenträger: OK", "Test Lesefehler: OK", "Test Dateien: OK",
                     "Test Abbruch: OK", "Test Reihenfolge: OK", "Test Verspätung: OK",
                     "Test Beschädigte Datenträger: OK",
                     "Diese Datei liegt auf dem Datenträger.", "Test Etappe 2: OK"],
    "anordnung": [OK, "Test Anordnung: OK"],
    "anordnung-125": [OK, "Test Anordnung: OK"],
    "anordnung-misch": [OK, "Test Größen je Bildschirm: OK"],
    "groessen": [OK, "Test Darstellungsgrößen: OK"],
    "fremde": [OK, "Test Programmsymbole: OK", "Entladen: OK", "Kleinigkeiten 1: OK", "Test Fremde Programme: OK"],
    "fremde-2": [OK, "Kleinigkeiten 2: OK", "Direct2D: OK", "Absätze: OK", "WinRT: OK", "Json: OK", "COM ohne Anmeldung: OK", "Pakete suchen: OK", "Schreibweise: OK", "Tasten in Menüs: OK", "Stapel: OK", "Test Fremde Programme 2: OK"],
    "miteinander": [OK, "COM: OK", "WinRT-Bibliothek: OK", "Test Konsole: OK", "Test Miteinander: OK"],
    "laufzeiten": [OK, "Test Laufzeiten: OK"],
    "hintergrund": [OK, "Test Hintergrund: OK"],
    # Vier Töne auf vier Wegen. QEMU nimmt auf, was die Tonkarte bekommt, siehe `check_sound`.
    "ton": [OK, "Tonkarte: bereit", "Test Ton: OK"],
    "oberflaeche": [OK, "Test Bildschirme: OK", "Test Editor: OK", "Test Oberfläche: OK"],
    # Dateimanager und Speicherplatz
    "dateien": [OK, "dateimanager: OK", "Test Dateien: OK"],
    "dateien-2": [OK, "dateivorschau: OK", "dateiarchive: OK", "Test Dateien 2: OK"],
    "skripte": [OK, "Test Skripte: OK"],
    "schutz": [OK, "Signaturen: OK", "Virenschutz: OK", "Virenschutz, fremd: OK", "Test Virenschutz: OK"],
    # Dasselbe, wenn der Dienst hängt, abstürzt oder fehlt. Das wartet viel, darum für sich.
    "schutz-ausfall": [OK, "Test Ausfall des Virenschutzes: OK"],
    # Eigener Test, denn zusammen mit den Diensten reichte die Zeit auf einem beschäftigten Rechner nicht mehr.
    "rechte": [OK, "Jobs: OK", "Tokens: OK", "Fremder Speicher: OK", "Eigene Desktops: OK", "Schutzregeln: OK", "Zugriffslisten: OK", "AppContainer: OK", "Test Rechte: OK"],
    "dienste": [OK, "Dienste verwalten: OK", "Dienste fragen: OK", "Dienste, sc und net: OK", "Dienste, fremd: OK", "Test Dienste: OK"],
    # MSIX installieren und entfernen, auch mittendrin abgebrochen, und die Karte davor
    "pakete": [OK, "Pakete: OK"],
    # Windows Installer: Datenbanken und Pakete
    "msi": [OK, "Paketdatenbanken: OK", "Installieren: OK", "Test Windows Installer: OK"],
    # Räume der KI-Agenten, mit Netzwerkkarte am kleinen Netz aus gegennetz.py
    "agenten": [OK, "Agent, drinnen: OK", "Agent, Netz: OK", "Agent, Entzug: OK", "Test Agenten: OK"],
    # Laufwerke im Netz, gegen den Dateiserver aus gegensmb.py
    "freigaben": [OK, "Freigaben: OK", "Test Freigaben: OK"],
    "freigaben-still": [OK, "Freigaben, stiller Server: OK", "Test Freigaben: OK"],
    "verbinden": [OK, "Test Verbinden: OK"],
    "windows": [OK, "Test Installation: OK", "Test Standardorte: OK", "Test Windows-Bibliotheken: OK", "Konsole: Grüße",
                "Ende: ohne Zeilenende", "Letzter Filter: e0123456",
                "SetEnvironmentVariableX fehlt in kernel32.dll", "Bibliothek kernel99.dll fehlt",
                "Gelesen: eins 2\n", "Gelesen: zwei\n", "!\nEingabe zu Ende", "Gelesen: drei\n",
                "^C", "Hallo aus einem eigenen Prozess!"],
    "tastatur-1": [OK, "Test Tastenkürzel: OK", "Test Fenster: OK", "Test Sperrbild: OK"],
    # Ein echtes Windows-Programm mit Maus und Tastatur bedienen: Der Zeiger kommt einmal mit
    # genauer Stelle von der VM, einmal wie bei einem gewöhnlichen PC als Bewegung.
    "fenster": [*WINDOW, "Test Fenster: OK", "Test Sperrbild: OK"],
    "fenster-2": [OK, *LATER],
    "ps2maus": [*WINDOW, "Test Fenster: OK", "Test Sperrbild: OK"],
    "ps2maus-2": [OK, *LATER],
    # Dasselbe auf einem feinen Bildschirm mit 150 %. Für Programme bleibt es bei 1280 x 800.
    "fein": ["Bildschirm: 1920 x 1200", *WINDOW, "Test Fenster: OK", "Test Sperrbild: OK", "Fenster geprüft"],
    "fein-2": ["Bildschirm: 1920 x 1200", OK, *LATER],
    # Grafikkarte der VM mit eigenem Treiber: Auflösungen wechseln, danach richtet es sich nach dem Bildschirm.
    "grafikkarte": [OK, "Grafikkarte: bereit, VirtIO\n", "Auflösungen gelesen", "Auflösung gewechselt", "Test Grafikkarte: OK\n"],
    # Dieselbe Karte mit 3D: zeichnen, zurückholen und Punkt für Punkt vergleichen
    "karte-3d": [OK, "Grafikkarte: bereit, VirtIO\n", "Grafikkarte: 3D mit virgl", "Test 3D: OK\n", "Test Zusammensetzen: OK"],
    # Ganz ohne Bildspeicher der Firmware
    "karte-allein": ["Grafikkarte: bereit, VirtIO\n", *WINDOW],
    # Wie auf einem neuen PC: von der ISO, ohne PS/2, Tastatur und Maus hinter einem USB-Verteiler
    "usb": ["Tastatur: nicht gefunden", "USB: 1 Controller, 1 Tastaturen, 1 Mäuse", "Nach dem Ausschalten sind Änderungen weg", *WINDOW, *LATER],
    # Mit Netzwerkkarte am kleinen Netz aus gegennetz.py: erst die Art des Netzes, dann verbieten, in den Einstellungen erlauben, zuletzt Art ändern und trennen
    "netz": [OK, "Netzwerkkarte: bereit, VirtIO\n", *NET_OK],
    "netz-82574": [OK, "Netzwerkkarte: bereit, Intel\n", *NET_OK],
    "netz-82576": [OK, "Netzwerkkarte: bereit, Intel (neuere Reihe)\n", *NET_OK],
    # Der PC muss von selbst ausgehen und darf nicht nur neu starten. Vorher schließt ein Programm sein Fenster.
    "ausschalten": [OK, "Fenster zu\n", "PC geht aus", *LATER],
    "neustart": [OK, "PC startet neu", *LATER],
    # Vier CPU-Kerne arbeiten gleichzeitig am selben Speicher und an denselben Sperren.
    "kerne": [OK, "CPU-Kerne: 4 von 4\n", "Test Kerne: OK"],
    "3-gb-speicher": [OK, *LATER],
    **{f"{name}-1": FIRST for name in sorted(HALVED)},
    "panic": [CRASH, "absichtlicher Test"],
    "panikthread": [CRASH, "mitten im Betrieb"],
    "bildkaputt": [CRASH, "ohne Bildschirm"],
    "zeitsteht": [CRASH, "ACPI-Zeitgeber steht still"],
    "division": [CRASH, "Division durch null"],
    "befehl": [CRASH, "Ungültiger Befehl"],
    "speicher": [CRASH, "Speicher nicht vorhanden", "Adresse: ffffffff70000000"],
    "schreibschutz": [CRASH, "Schreiben verboten"],
    "codeschutz": [CRASH, "Schreiben verboten"],
    "datenausfuehren": [CRASH, "Ausführen verboten"],
    "stapel": [CRASH, "Stapel übergelaufen"],
    "threadstapel": [CRASH, "Stapel übergelaufen"],
    "schlafsperre": [CRASH, "Threadwechsel mit gehaltener Sperre"],
    "smap": [CRASH, "Ungeprüfter Zugriff auf Programmspeicher"],
    "smep": [CRASH, "Programmcode im Kernel"],
    "nullzeiger": [CRASH, "Nullzeiger"],
    "hintertuer": [CRASH, "Speicher nicht vorhanden"],
    "altezuordnung": [CRASH, "Speicher nicht vorhanden"],
    "seitedoppelt": [CRASH, "Speicher doppelt freigegeben"],
    "heapdoppelt": [CRASH, "Heap: doppelt freigegeben"],
}
# Ohne Angabe eine einfache CPU ohne SMEP und SMAP.
MODERN = "max,la57=off"
CPUS = {"programme": MODERN, "smap": MODERN, "smep": MODERN, "altecpu": "Nehalem", "zufall": MODERN, "zufall-alt": "Nehalem",
        "datentraeger": MODERN, "windows": MODERN, "oberflaeche": MODERN, "dateien": MODERN, "dateien-2": MODERN, "skripte": MODERN, "dienste": MODERN, "rechte": MODERN, "pakete": MODERN, "msi": MODERN, "agenten": MODERN, "freigaben": MODERN, "freigaben-still": MODERN, "verbinden": MODERN, "schutz": MODERN, "schutz-ausfall": MODERN, "fremde": MODERN, "fremde-2": MODERN, "miteinander": MODERN, "hintergrund": MODERN, "ton": MODERN, "grafikkarte": MODERN, "karte-3d": MODERN, "anordnung": MODERN, "anordnung-125": MODERN, "anordnung-misch": MODERN, "laufzeiten": MODERN, "groessen": MODERN}
# Beim Ansehen rechnet die echte CPU, das ist rund achtmal so schnell. Geht das auf diesem PC nicht, nimmt QEMU das Nächste
# in der Reihe. Unter Windows braucht es das Feature „Windows-Hypervisor-Plattform“. Die Tests rechnen weiter ohne, denn
# sie bilden bestimmte CPUs nach, auch alte mit Lücken.
FAST = [part for name in ({"win32": "whpx", "linux": "kvm", "darwin": "hvf"}.get(sys.platform), "tcg") if name
        for part in ("-accel", name)]
# Die übrigen Tests prüfen nebenbei, dass es auch ohne Datenträger geht.
# Was nach dem Start der Shell getippt wird
KEYS = {
    "tastatur": "shift+g r bracket_left minus e x backspace comma spc shift+y z spc "
                "alt_r+7 alt_r+q alt_r+0 spc 1 2 3 shift+1 spc equal e grave_accent shift+o equal x ret s p e i c h e r ret "
                "a u f g a b e n ret "
                "d i r spc c shift+dot alt_r+minus ret r e c h t e spc alt_r+minus ret s t a r t spc h a l l o ret s t a r t spc a b s t u r y ret",
    "fruehtippen": "ret h a l l o ret",
    # Eingaben für ein Programm: Strg+Z beendet sie, Strg+C das Programm. Danach liest wieder die Shell.
    "windows": "p r u e f u n g spc e i n g a b e ret e i n s spc 2 ret y w e i ret ctrl+y ret "
               "p r u e f u n g spc e i n g a b e ret d r e i ret",
}
# Strg+C beendet das Programm sofort. Seine Antwort muss vorher da sein, auch wenn der Rechner viel zu tun hat.
AFTER_ANSWER = {"windows": ("Gelesen: drei\n", "x x ctrl+c h a l l o ret")}
# Hier wird viel geschrieben, danach wird das Abbild geprüft.
CHECKED = {*CARDS, "agenten", "freigaben", "freigaben-still", "verbinden", "layouts", "erkennen", "kuerzel", "vorlage", "datentraeger", "programme", "zufall", "windows", "oberflaeche", "dateien", "dateien-2", "skripte", "dienste", "rechte", "pakete", "msi", "schutz", "schutz-ausfall", "ausschalten", "neustart"}
WITH_DISK = {*CARDS, *(f"{name}-1" for name in HALVED - {"3-gb-speicher", "usb"}), "agenten", "freigaben", "freigaben-still", "verbinden", "ton", "grafikkarte", "anordnung", "anordnung-125", "anordnung-misch", "karte-allein", "fruehtippen", "fruehtippen-1", "fenster", "fenster-2", "ps2maus", "ps2maus-2", "fein", "fein-2", "tastatur", "tastatur-1", "layouts", "erkennen", "erkennen-1", "kuerzel", "vorlage", "vorlage-1", "programme", "altecpu", "zufall", "zufall-alt", "datentraeger", "windows", "oberflaeche", "dateien", "dateien-2", "skripte", "dienste", "rechte", "pakete", "msi", "schutz", "schutz-ausfall", "fremde", "fremde-2", "miteinander", "hintergrund", "laufzeiten", "groessen", "ausschalten", "neustart"}
# Dieselben Prüfungen noch einmal mit dem 32-Bit-Prüfprogramm, das liegt auf einem eigenen Datenträger unter gleichem Namen.
for name in ("windows", "fremde", "fremde-2", "miteinander", "ton", "dienste", "rechte", "skripte", "oberflaeche", "dateien", "dateien-2", "laufzeiten", "freigaben", "freigaben-still", "verbinden", "msi"):
    TESTS[f"{name}-32"], CPUS[f"{name}-32"] = TESTS[name], CPUS[name]
    WITH_DISK.add(f"{name}-32")
    for places in (KEYS, AFTER_ANSWER):
        if name in places:
            places[f"{name}-32"] = places[name]
    if name in CHECKED:
        CHECKED.add(f"{name}-32")
# Und einige noch einmal mit vier CPU-Kernen. Die übrigen Tests rechnen mit einem, dort lässt sich vieles genauer prüfen.
CORES = 4
# Beim Ansehen: So bleibt auf diesem PC genug für alles andere.
VIEW_CORES = max(1, min(8, (os.cpu_count() or 2) // 2))
for name in ("programme", "altecpu", "panikthread", "zufall", "zufall-alt", "windows", "oberflaeche", "dateien", "dateien-2", "skripte", "dienste", "rechte", "pakete", "fremde", "fremde-2", "miteinander", "hintergrund", "datentraeger"):
    TESTS[f"{name}-kerne"], CPUS[f"{name}-kerne"] = [*TESTS[name], f"CPU-Kerne: {CORES} von {CORES}\n"], CPUS.get(name, "qemu64")
    if name in WITH_DISK:
        WITH_DISK.add(f"{name}-kerne")
    for places in (KEYS, AFTER_ANSWER):
        if name in places:
            places[f"{name}-kerne"] = places[name]
    if name in CHECKED:
        CHECKED.add(f"{name}-kerne")
USB = ["-machine", "i8042=off,vmport=off", "-device", "qemu-xhci", "-device", "usb-hub,port=1",
       "-device", "usb-kbd,port=1.1", "-device", "usb-mouse,port=1.2"]
# Nur beim Ansehen: Die VM kommt wie ein gewöhnliches Programm dieses PCs ins Netz, von außen ist sie nicht zu erreichen.
NETWORK = ["-netdev", "user,id=netz,ipv6=off", "-device", "virtio-net-pci,netdev=netz,disable-legacy=on,romfile="]
def sound_card(driver):
    """Tonkarte der VM. `driver`: wohin QEMU den Ton gibt"""
    # Das Mikrofon hängt an einer eigenen Karte: Sitzen zwei Bausteine auf derselben, verschluckt QEMU 11.2 Teile vom Ton. In den Tests hört es nur Stille,
    # beim Ansehen das Mikrofon dieses PCs, aber erst, wenn darin jemand aufnimmt.
    still = [] if driver in ("sdl", "coreaudio") else ["-audiodev", "none,id=still"]
    return ["-audiodev", f"{driver},id=ton,out.frequency=48000", *still, "-device", "ich9-intel-hda", "-device", "hda-output,audiodev=ton",
        "-device", "ich9-intel-hda,id=aufnahme", "-device", f"hda-micro,bus=aufnahme.0,audiodev={'still' if still else 'ton'}"]
def speakers():
    """Beim Ansehen kommt der Ton aus den Lautsprechern dieses PCs. Hat er gerade keine, startet NyuOS trotzdem.
    `dsound` bräuchte unter Windows auch ein Mikrofon, das fehlt oft, etwa über Remotedesktop."""
    driver = "coreaudio" if sys.platform == "darwin" else "sdl"
    trial = subprocess.Popen([QEMU, "-M", "none", "-display", "none", "-audiodev", f"{driver},id=ton"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        trial.wait(1)
    except subprocess.TimeoutExpired:
        # Es läuft, also geht der Ton.
        trial.kill()
        trial.wait()
        return sound_card(driver)
    print("Dieser PC hat gerade keine Tonausgabe, NyuOS läuft ohne Ton.")
    return sound_card("none")
PROGRAMS = ["hallo", "absturz", "endlos", "lesen"]
# Unsere eigenen Windows-Bibliotheken
LIBRARIES = ["ntdll", "kernel32", "kernelbase", "msvcrt", "msvcp140", "msvcp120", "msvcp100", "gdi32", "user32", "advapi32", "ole32", "oleaut32", "imm32", "msctf",
             "ws2_32", "wsock32", "comctl32", "shell32", "comdlg32", "shlwapi", "riched20", "winhttp", "crypt32", "bcrypt", "ncrypt", "dwrite", "d2d1", "gdiplus", "usp10", "cabinet", "msi", "taskschd", "msxml3", "wininet", "urlmon", "secur32", "mpr", "mscoree", "d3dx9_43", "windowscodecs", "vulkan-1", "sysmisc"]


# Dieselben mit 32 Bit
LIBRARIES_32 = LIBRARIES


# Was auf dem Datenträger mit dem 32-Bit-Prüfprogramm anders ist
NARROW = {}
def missing(program):
    """Das Prüfprogramm mit einer Funktion, die es nicht gibt, und mit einer fehlenden Bibliothek"""
    return {"Test/funktion.exe": program.replace(b"SetEnvironmentVariableA", b"SetEnvironmentVariableX"),
            "Test/bibliothek.exe": program.replace(b"kernel32.dll", b"kernel99.dll"),
            "Programme/paket-fehlt.exe": program, "Programme/paket-fassung.exe": program}


def with_manifest(library, text):
    """Hängt einer Bibliothek ein Manifest als Nummer 2 an, ihre übrigen Beigaben gelten dann nicht mehr."""
    data = bytearray(library)
    header = int.from_bytes(data[0x3C:0x40], "little")
    count, optional = struct.unpack_from("<H12xH", data, header + 6)
    start = header + 24
    page, = struct.unpack_from("<I", data, start + 32)
    place, = struct.unpack_from("<I", data, start + 56)
    step = struct.Struct("<12xHHII").pack
    inside = step(0, 1, 24, 0x80000018) + step(0, 1, 2, 0x80000030) + step(0, 1, 1033, 0x48) + struct.pack("<4I", place + 0x58, len(text), 0, 0) + text
    data += bytes(-len(data) % 512)
    entry = start + optional + 40 * count
    assert not any(data[entry:entry + 40]), "kein Platz für einen Abschnitt"
    struct.pack_into("<8s6I2HI", data, entry, b".nyu", len(inside), place, -(-len(inside) // 512) * 512, len(data), 0, 0, 0, 0, 0x40000040)
    struct.pack_into("<H", data, header + 6, count + 1)
    struct.pack_into("<I", data, start + 56, place + -(-len(inside) // page) * page)
    directories = start + (112 if data[start:start + 2] == b"\x0b\x02" else 96)
    struct.pack_into("<2I", data, directories + 2 * 8, place, len(inside))
    return bytes(data + inside + bytes(-len(inside) % 512))


def packages(library):
    """Manifeste und Bibliotheken in Unterordnern, siehe windows/ntdll/src/assembly.rs"""
    def manifest(inside):
        return f"<?xml version='1.0'?><assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'>{inside}</assembly>".encode()

    def needs(*names, version="1.0.0.0"):
        return manifest("<!-- <file name='weg.dll'/> -->" + "".join(
                            f"<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name='{name}' version = '{version}'/></dependentAssembly></dependency>"
                            for name in names) +
                        # Die Steuerelemente von Windows gibt es immer, auch ohne Ordner.
                        "<dependency><asmv1:dependentAssembly><asmv1:assemblyIdentity name='Microsoft.Windows.Common-Controls' version='6.0.0.0' "
                        "publicKeyToken='6595b64144ccf1df'></asmv1:assemblyIdentity></asmv1:dependentAssembly></dependency>")
    own = "<assemblyIdentity type='win32' name='NyuPaket' version='1.0.0.0'/>"

    def alone(name):
        return with_manifest(library, manifest(own.replace("NyuPaket", name) + f"<file name='{name}.dll'/>"))

    def wrong(name):
        return manifest(own.replace("NyuPaket", name).replace("1.0.0.0", "3.0.0.0"))
    return {"Programme/pruefung.exe.manifest": needs("NyuPaket", "NyuAllein", "NyuTief"),
            # Das Manifest in der Bibliothek geht vor, die Datei daneben hat eine falsche Fassung.
            "Programme/NyuAllein.dll": alone("NyuAllein"), "Programme/NyuAllein.manifest": wrong("NyuAllein"),
            "Programme/NyuTief/NyuTief.dll": alone("NyuTief"), "Programme/NyuTief/NyuTief.manifest": wrong("NyuTief"),
            "Programme/NyuPaket/NyuPaket.manifest": manifest(own + "<file name='Beipack.dll'/><file name='weg.dll' hash='>'/>"),
            "Programme/beipack.dll": b"nicht diese", "Programme/paket-fehlt.exe.manifest": needs("NyuFehlt"),
            "Programme/paket-fassung.exe.manifest": needs("NyuFassung", version="2.0.0.0"),
            "Programme/NyuFassung.manifest": manifest(own.replace("NyuPaket", "NyuFassung"))}


BROKEN = 48  # so viele beschädigte Bibliotheken, steht auch in selftest/windows.rs


def pe_tables(data):
    """Kopf und Verzeichnisse einer Bibliothek als (Stelle in der Datei, Größe)."""
    header = int.from_bytes(data[0x3C:0x40], "little")
    sections, optional = struct.unpack_from("<H12xH", data, header + 6)
    first = header + 24 + optional
    places = [struct.unpack_from("<4I", data, first + 40 * i + 8) for i in range(sections)]
    tables = [(header, first + 40 * sections - header)] * 2
    for index in (0, 1, 3, 5, 9):  # Exporte, Importe, Rückverfolgung, Anpassungen, TLS
        at, size = struct.unpack_from("<2I", data, header + 136 + 8 * index)
        for virtual_size, address, raw_size, raw in places:
            if size and address <= at < address + virtual_size:
                tables.append((raw + at - address, min(size, 400)))
    return tables


def package_endings():
    """Registry: Pakete installiert der Kernel, nachdem er gefragt hat. Gilt auch in den Tests, `packages::test` öffnet so eins."""
    classes = "Windows/Registry/Software/Classes"
    return {f"{classes}/.{ending}/=": struct.pack("<I", 1) + "Nyu.Paket\0".encode("utf-16-le") for ending in ("msix", "appx", "msixbundle", "appxbundle")} | {
        f"{classes}/Nyu.Paket/shell/open/command/=": struct.pack("<I", 1) + '"C:\\Windows\\System32\\oeffnen.exe" /paket "%1"\0'.encode("utf-16-le")}


def installer_endings():
    """Registry: Ein Doppelklick auf ein Paket des Windows Installers fragt erst und installiert dann."""
    classes = "Windows/Registry/Software/Classes"
    text = lambda value: struct.pack("<I", 1) + (value + "\0").encode("utf-16-le")
    command = '"C:\\Windows\\System32\\msiexec.exe" '
    return {f"{classes}/.msi/=": text("Msi.Package"), f"{classes}/Msi.Package/=": text("Installationspaket"), f"{classes}/Msi.Package/shell/open/command/=": text(command + '/i "%1" %*'),
            f"{classes}/Msi.Package/shell/Repair/command/=": text(command + '/f "%1" %*'), f"{classes}/Msi.Package/shell/Uninstall/command/=": text(command + '/x "%1" %*'),
            f"{classes}/Msi.Package/shell/Repair/=": text("Reparieren"), f"{classes}/Msi.Package/shell/Uninstall/=": text("Entfernen")}


def associations(files):
    """Registry: welches der mitgelieferten Programme welche Dateien öffnet. Aufbau siehe advapi32/src/registry.rs"""
    classes, found = "Windows/Registry/Software/Classes", {}
    for path, name, endings in (
            ("Programme/npp/notepad++.exe", "Text", "txt log ini cfg conf md xml json c h cpp hpp cs rs py js css html htm bat cmd ps1 "
             "sh yml yaml toml csv sql"),
            ("Programme/Editor.exe", "Notiz", "txt log ini cfg conf md markdown xml json yml yaml toml csv ps1"),
            ("Programme/7zip/7zFM.exe", "Archiv", "7z zip rar gz tgz xz tar bz2 cab iso wim zst"),
            ("Programme/Player.exe", "Musik", "mp3 flac wav ogg oga opus"),
            ("Programme/Automationen.exe", "Ablauf", "ablauf"),
            ("Programme/Fotos.exe", "Bild", "jpg jpeg jpe jfif png")):
        if path not in files:
            continue
        def value(key, text):
            found[f"{classes}/{key}/="] = struct.pack("<I", 1) + (text + "\0").encode("utf-16-le")
        shown = {"Text": "Notepad++", "Archiv": "7-Zip", "Bild": "Fotos", "Notiz": "Editor", "Musik": "Player", "Ablauf": "Automationen"}[name]
        command = '"C:\\' + path.replace("/", "\\") + '" "%1"'
        value(f"Nyu.{name}/shell/open/command", command)
        # Damit steht es auch unter "Öffnen mit".
        program = "Applications/" + path.rsplit("/", 1)[1]
        value(f"{program}/shell/open/command", command)
        found[f"{classes}/{program}/=FriendlyAppName"] = struct.pack("<I", 1) + (shown + "\0").encode("utf-16-le")
        for ending in endings.split():
            # Steht dort schon ein anderes Programm, bleibt es dabei.
            if f"{classes}/.{ending}/=" not in found:
                value(f".{ending}", f"Nyu.{name}")
            # Für alles andere schlagen die Einstellungen es nicht vor.
            found[f"{classes}/{program}/SupportedTypes/=.{ending}"] = struct.pack("<I", 1) + "\0".encode("utf-16-le")
    if "Programme/Dateien.exe" in files:
        found[f"{classes}/Folder/shell/open/command/="] = (
            struct.pack("<I", 1) + '"C:\\Programme\\Dateien.exe" "%1"\0'.encode("utf-16-le"))
    if "Programme/Admin Center.exe" in files:
        # Die Konsolen von Windows, die es hier als Bereich gibt. Bei jeder anderen sagt das Admin Center das.
        found[f"{classes}/.msc/="] = struct.pack("<I", 1) + "Nyu.Konsole\0".encode("utf-16-le")
        found[f"{classes}/Nyu.Konsole/shell/open/command/="] = (
            struct.pack("<I", 1) + '"C:\\Programme\\Admin Center.exe" "%1"\0'.encode("utf-16-le"))
        # Vor dem Eintragen zeigt es, was die Datei ändert.
        found[f"{classes}/.reg/="] = struct.pack("<I", 1) + "Nyu.Registrierung\0".encode("utf-16-le")
        found[f"{classes}/Nyu.Registrierung/shell/open/command/="] = (
            struct.pack("<I", 1) + '"C:\\Programme\\Admin Center.exe" "%1"\0'.encode("utf-16-le"))
        found |= {f"Windows/System32/{name}.msc": "Öffnet das Admin Center.\r\n".encode() for name in ("eventvwr", "services", "lusrmgr", "devmgmt", "wf", "taskschd")}
    if "Programme/Einstellungen.exe" in files:
        # Von den Seiten der Systemsteuerung gibt es nur die mit den Netzwerkadaptern.
        found[f"{classes}/.cpl/="] = struct.pack("<I", 1) + "Nyu.Systemsteuerung\0".encode("utf-16-le")
        found[f"{classes}/Nyu.Systemsteuerung/shell/open/command/="] = (
            struct.pack("<I", 1) + '"C:\\Programme\\Einstellungen.exe" "%1"\0'.encode("utf-16-le"))
        # A wallpaper someone exported opens in the editor.
        found[f"{classes}/.nyuwall/="] = struct.pack("<I", 1) + "Nyu.Hintergrund\0".encode("utf-16-le")
        found[f"{classes}/Nyu.Hintergrund/shell/open/command/="] = (
            struct.pack("<I", 1) + '"C:\\Programme\\Einstellungen.exe" "%1"\0'.encode("utf-16-le"))
        found["Windows/System32/ncpa.cpl"] = "Öffnet die Netzwerkadapter in den Einstellungen.\r\n".encode()
        found[f"{classes}/ms-settings/=URL Protocol"] = struct.pack("<I", 1) + "\0".encode("utf-16-le")
        found[f"{classes}/ms-settings/shell/open/command/="] = (
            struct.pack("<I", 1) + '"C:\\Programme\\Einstellungen.exe" "%1"\0'.encode("utf-16-le"))
    return found


def aged(program):
    """Gibt sich als Programm für Windows XP aus."""
    at = struct.unpack_from("<I", program, 0x3c)[0] + 24 + 48
    return program[:at] + struct.pack("<HH", 5, 1) + program[at + 4:]


def signed_programs():
    """Ein Stammzertifikat und kleine Programme, die damit unterschrieben sind, siehe zert/pruef/programme.py"""
    rest, all = (ROOT / "zert/pruef/programme.bin").read_bytes(), []
    while rest:
        size = struct.unpack_from("<I", rest)[0]
        all.append(rest[4:4 + size])
        rest = rest[4 + size:]
    return all


PACKAGE_ROOTS = ("wurzel.bin", "names-root.bin")


def roots(selftest):
    """Stammzertifikate zum schnellen Lesen: hintereinander, vor jedem die Länge. In den Tests gehört die Wurzel des Webservers in gegennetz.py dazu."""
    text = (ROOT / "daten/stammzertifikate.pem").read_text(encoding="utf-8")
    all = [base64.b64decode(one) for one in re.findall(r"-----BEGIN CERTIFICATE-----(.*?)-----END", text, re.S)]
    if selftest:
        all += [(ROOT / "tls/pruef/wurzel.der").read_bytes(), signed_programs()[0], gegennetz.PIECES["wurzel.der"]]
    # Die Wurzel der Pakete liegt schon in dieser Form da.
    own = b"".join((ROOT / "paket/pruef" / name).read_bytes() for name in PACKAGE_ROOTS) if selftest else b""
    return b"".join(struct.pack("<I", len(one)) + one for one in all) + own


def shipped_roots():
    """Prüfsummen aller Stammzertifikate von NyuOS. Daran erkennt der Kernel, ob jemand eins dazugelegt hat."""
    sums = b""
    # In der Liste von Microsoft steht vorn ein Kopf und vor jedem Zertifikat noch eine Regel, siehe `zert::lists`.
    for rest, rule in [(roots(False), 0), (authorities(False)[32:], 32)]:
        while rest:
            start = 4 + rule
            end = start + struct.unpack_from("<I", rest)[0]
            sums += hashlib.sha256(rest[start:end]).digest()
            rest = rest[end:]
    file = ROOT / "daten" / "stammzertifikate.sum"
    if not file.exists() or file.read_bytes() != sums:
        file.write_bytes(sums)


def authorities(selftest):
    """Wem NyuOS bei Programmen vertraut. In den Tests kommen deren eigene Wurzeln dazu, ohne Einschränkungen (`zert::lists::Rule::FREE`)."""
    # `wurzel.bin` hat seine Länge schon vorn stehen.
    more = [signed_programs()[0], gegennetz.PIECES["wurzel.der"], *((ROOT / "paket/pruef" / name).read_bytes()[4:] for name in PACKAGE_ROOTS)] if selftest else []
    return (ROOT / "daten/aussteller.bin").read_bytes() + b"".join(struct.pack("<I", len(one)) + b"\xff" * 32 + one for one in more)


# Wert in der Registry und was darin steht, dieselbe Fassung wie in `windows/ntdll/src/version.rs`
WINDOWS = {"CurrentBuild": "19045", "CurrentBuildNumber": "19045", "CurrentVersion": "6.3", "CurrentType": "Multiprocessor Free", "CurrentMajorVersionNumber": 10, "CurrentMinorVersionNumber": 0,
    "UBR": 1, "ReleaseId": "2009", "DisplayVersion": "22H2", "EditionID": "Professional", "InstallationType": "Client", "ProductName": "Windows 10 Pro", "SystemRoot": "C:\\Windows", "PathName": "C:\\Windows"}


def build(selftest=False, measure=False):
    # Eigener Ordner, damit der normale Kernel nie Testcode enthält.
    shipped_roots()
    out = ROOT / "target" / ("t" if selftest else "n")  # kurz wegen Windows-Pfadlänge

    def cargo(package, target, *extra, **env):
        subprocess.run(["cargo", "build", "--release", "-p", package, "--target", target,
                        "--target-dir", str(out), *extra],
                       cwd=ROOT, env={**os.environ, **env}, check=True)
        return out / target / "release"

    # Ohne Beschleunigung ist QEMU bei Schleifen und kleinen Funktionen über einer Seitengrenze mehrfach langsamer. Wo die liegen, ändert
    # sich mit jeder Zeile, und dann reißt zufällig irgendein Test die Zeitgrenze. In Testkernen sind sie deshalb ausgerichtet.
    aligned = ["--config", 'target.x86_64-unknown-none.rustflags=["-C", "llvm-args=-align-all-functions=8 -align-loops=32"]'] if selftest else []
    features = ["--features", "selftest"] if selftest else ["--features", "measure"] if measure else []
    names = PROGRAMS + ["angriff"] * selftest
    folder = cargo("programs", "x86_64-unknown-uefi", *(f"--bin={name}" for name in names))
    attack = (folder / "angriff.efi").read_bytes() if selftest else b""
    paths = {"PROGRAM_ANGRIFF": str(folder / "angriff.efi")} if selftest else {}
    files = {f"Programme/{name}.exe": (folder / f"{name}.efi").read_bytes() for name in PROGRAMS}
    folder = cargo(LIBRARIES[0], "x86_64-pc-windows-msvc", *(f"-p{name}" for name in LIBRARIES[1:]))
    files |= {f"Windows/System32/{name}.dll": (folder / f"{name.replace('-', '_')}.dll").read_bytes() for name in LIBRARIES}
    # Unsere Schriften für Programme, die Text selbst setzen. Die Lizenz verlangt ihren Text daneben.
    files |= {f"Windows/Fonts/{file.name}": schriftnamen.shipped(file) for file in (ROOT / "grafik" / "schrift").iterdir() if file.suffix in (".ttf", ".txt")}
    files |= klaenge.shipped(selftest)
    # Die Tests sollen ohne Internet gleich ausgehen.
    files |= {} if selftest else browserzeichen.shipped()
    folder = cargo(LIBRARIES_32[0], "i686-pc-windows-msvc", *(f"-p{name}" for name in LIBRARIES_32[1:] + ["cmd", "regsvr32", "msiexec", "oeffnen", "werkzeuge"]))
    files |= {f"Windows/SysWOW64/{name}.dll": (folder / f"{name.replace('-', '_')}.dll").read_bytes() for name in LIBRARIES_32}
    files |= {f"Windows/SysWOW64/{name}.exe": (folder / f"{program}.exe").read_bytes()
              for name, program in (("cmd", "cmd"), ("oeffnen", "oeffnen"), ("regsvr32", "regsvr32"), ("rundll32", "regsvr32"), ("msiexec", "msiexec"))}
    tools_32 = (folder / "werkzeuge.exe").read_bytes()
    folder = cargo("oeffnen", "x86_64-pc-windows-msvc")
    files["Windows/System32/oeffnen.exe"] = (folder / "oeffnen.exe").read_bytes()
    # Auch das ist ein Programm unter zwei Namen.
    folder = cargo("regsvr32", "x86_64-pc-windows-msvc")
    files |= {f"Windows/System32/{name}.exe": (folder / "regsvr32.exe").read_bytes() for name in ("regsvr32", "rundll32")}
    files["Windows/System32/msiexec.exe"] = (cargo("msiexec", "x86_64-pc-windows-msvc") / "msiexec.exe").read_bytes()
    files["Windows/System32/services.exe"] = (cargo("dienste", "x86_64-pc-windows-msvc") / "services.exe").read_bytes()
    files["Windows/System32/cmd.exe"] = (cargo("cmd", "x86_64-pc-windows-msvc") / "cmd.exe").read_bytes()
    remote = (cargo("ssh-programm", "x86_64-pc-windows-msvc") / "ssh.exe").read_bytes()
    files |= {f"Windows/System32/{name}.exe": remote for name in ("ssh", "scp")}
    files["Windows/System32/curl.exe"] = (cargo("curl", "x86_64-pc-windows-msvc") / "curl.exe").read_bytes()
    files["Windows/System32/aussteller.exe"] = (cargo("aussteller", "x86_64-pc-windows-msvc") / "aussteller.exe").read_bytes()
    files["Windows/System32/widerruf.exe"] = (cargo("widerruf", "x86_64-pc-windows-msvc") / "widerruf.exe").read_bytes()
    files["Windows/System32/zeitabgleich.exe"] = (cargo("zeitabgleich", "x86_64-pc-windows-msvc") / "zeitabgleich.exe").read_bytes()
    # Anders als die Crate, sonst verdeckt es `pakete` in der Konsole.
    files["Windows/System32/paketdienst.exe"] = (cargo("pakete", "x86_64-pc-windows-msvc") / "pakete.exe").read_bytes()
    files["Windows/System32/virenschutz.exe"] = (cargo("virenschutz", "x86_64-pc-windows-msvc") / "virenschutz.exe").read_bytes()
    # Bis es eine Quelle für Signaturen gibt, kennt er nur die übliche Prüfdatei, und die nur als Prüfsumme.
    files |= {f"Windows/Virenschutz/Signaturen/{file.name}": file.read_bytes() for file in (ROOT / "daten/signaturen").iterdir()}
    files["Windows/Stammzertifikate.bin"] = roots(selftest)
    files["Windows/Aussteller.bin"] = authorities(selftest)
    files["Windows/Gesperrt.bin"] = (ROOT / "daten/gesperrt.bin").read_bytes()
    files |= package_endings()
    files |= installer_endings()
    # Ein Programm unter vielen Namen, siehe windows/werkzeuge
    tools = (cargo("werkzeuge", "x86_64-pc-windows-msvc") / "werkzeuge.exe").read_bytes()
    names = re.findall(r'^    \("(\w+)", \w+::', (ROOT / "windows/werkzeuge/src/tool.rs").read_text(encoding="utf-8"), re.M)
    files |= {f"Windows/{place}/{name}{'.com' if name == 'more' else '.exe'}": program for name in names
              for place, program in (("System32", tools), ("SysWOW64", tools_32))}
    folder = cargo("einstellungen", "x86_64-pc-windows-msvc")
    files |= {f"Windows/{name}.txt": (ROOT / f"daten/{name.lower()}.txt").read_bytes() for name in ("Geraete", "Orte")}
    files["Programme/Einstellungen.exe"] = (folder / "einstellungen.exe").read_bytes()
    folder = cargo("systemmonitor", "x86_64-pc-windows-msvc")
    files["Programme/Systemmonitor.exe"] = (folder / "systemmonitor.exe").read_bytes()
    folder = cargo("speicherplatz", "x86_64-pc-windows-msvc")
    files["Programme/Speicherplatz.exe"] = (folder / "speicherplatz.exe").read_bytes()
    folder = cargo("fotos", "x86_64-pc-windows-msvc")
    files["Programme/Fotos.exe"] = (folder / "fotos.exe").read_bytes()
    folder = cargo("uhr", "x86_64-pc-windows-msvc")
    files["Programme/Uhr.exe"] = (folder / "uhr.exe").read_bytes()
    files["Programme/Wohlbefinden.exe"] = (folder / "wohlbefinden.exe").read_bytes()
    files["Programme/Klang bearbeiten.exe"] = (folder / "klangbearbeiten.exe").read_bytes()
    folder = cargo("editor", "x86_64-pc-windows-msvc")
    # Viele Programme rufen „notepad“ mit einer Datei auf.
    files |= {name: (folder / "editor.exe").read_bytes() for name in ("Programme/Editor.exe", "Windows/notepad.exe", "Windows/System32/notepad.exe", "Windows/SysWOW64/notepad.exe")}
    folder = cargo("rechner", "x86_64-pc-windows-msvc")
    files |= {name: (folder / "rechner.exe").read_bytes() for name in ("Programme/Rechner.exe", "Windows/System32/calc.exe", "Windows/SysWOW64/calc.exe")}
    folder = cargo("bildschirmfoto", "x86_64-pc-windows-msvc")
    files["Programme/Bildschirmfoto.exe"] = (folder / "bildschirmfoto.exe").read_bytes()
    folder = cargo("bildgroesse", "x86_64-pc-windows-msvc")
    files["Programme/Bildgröße.exe"] = (folder / "bildgroesse.exe").read_bytes()
    folder = cargo("malen", "x86_64-pc-windows-msvc")
    files |= {name: (folder / "malen.exe").read_bytes() for name in ("Programme/Malen.exe", "Windows/System32/mspaint.exe", "Windows/SysWOW64/mspaint.exe")}
    folder = cargo("ideen", "x86_64-pc-windows-msvc")
    files["Programme/Spark.exe"] = (folder / "ideen.exe").read_bytes()
    folder = cargo("automationen", "x86_64-pc-windows-msvc")
    files["Programme/Automationen.exe"] = (folder / "automationen.exe").read_bytes()
    folder = cargo("player", "x86_64-pc-windows-msvc")
    files["Programme/Player.exe"] = (folder / "player.exe").read_bytes()
    folder = cargo("admincenter", "x86_64-pc-windows-msvc")
    files["Programme/Admin Center.exe"] = files["Windows/System32/eventvwr.exe"] = files["Windows/regedit.exe"] = (folder / "admincenter.exe").read_bytes()
    folder = cargo("dateien", "x86_64-pc-windows-msvc")
    files["Programme/Dateien.exe"] = (folder / "dateien.exe").read_bytes()
    # Fremde Programme, unverändert. Herkunft siehe fremd/README.md.
    files |= {f"Programme/{file.name}": file.read_bytes() for file in (ROOT / "fremd").glob("*.exe")}
    # Diesen Schlüssel gibt es unter Windows immer. Dort landen 32-Bit-Programme, die `Software` öffnen.
    # Auch diese gibt es immer, Programme überwachen sie.
    files |= {f"Windows/Registry/System/CurrentControlSet/Services/{name}/Parameters": {} for name in ("Tcpip", "Tcpip6", "Dnscache")}
    files["Windows/System32/drivers/etc/hosts"] = ("# Eigene Namen für Adressen, eine Zeile je Adresse. Das geht vor der Frage beim Nameserver.\r\n"
        "# 192.0.2.10    drucker.example.com\r\n" + ("192.0.2.77  hosts.test  Zweiter.hosts.test # geprüft\r\n2001:db8::77 hosts.test\r\n" if selftest else "")).encode()
    # Auch `Run` ist immer da, für den Benutzer legt ihn der Kernel an.
    files["Windows/Registry/Software/Microsoft/Windows/CurrentVersion/Run"] = {}
    # Installer lesen den Suchpfad von hier und hängen ihren Ordner an.
    files["Windows/Registry/System/CurrentControlSet/Control/Session Manager/Environment/=Path"] = struct.pack("<I", 2) + "%SystemRoot%\\System32;C:\\Programme;C:\\Programme\\WindowsApps\\Namen\0".encode("utf-16-le")
    for view in ("", "WOW6432Node/"):
        for name, path in (("ProgramFilesDir", "C:\\Programme"), ("CommonFilesDir", "C:\\Programme\\Common Files")):
            files[f"Windows/Registry/Software/{view}Microsoft/Windows/CurrentVersion/={name}"] = struct.pack("<I", 1) + f"{path}\0".encode("utf-16-le")
        # Welches Windows das ist. Viele lesen es hier statt mit einem Aufruf, `NppShell.dll` bricht ohne die Nummer ab.
        for name, value in WINDOWS.items():
            value = struct.pack("<II", 4, value) if isinstance(value, int) else struct.pack("<I", 1) + f"{value}\0".encode("utf-16-le")
            files[f"Windows/Registry/Software/{view}Microsoft/Windows NT/CurrentVersion/={name}"] = value
        # Firefox builds a token out of this before it asks to be pinned to the taskbar. NyuOS needs no token, so the value is our own and nobody checks it.
        files[f"Windows/Registry/Software/{view}Microsoft/Windows/CurrentVersion/AppModel/LimitedAccessFeatures/com.microsoft.windows.taskbar.pin/="] = struct.pack("<I", 1) + "NyuOS\0".encode("utf-16-le")
    if not selftest:
        # Eigene Programme zum Ausprobieren, liegen nicht im Repo.
        own = ROOT / "eigene"
        files |= {f"Programme/{file.relative_to(own).as_posix()}": file.read_bytes()
                  for file in own.rglob("*") if file.is_file() and not file.name.startswith(".")}
        # Leere Ordner sollen auch zu sehen sein.
        files |= {f"Programme/{folder.relative_to(own).as_posix()}": {} for folder in own.rglob("*") if folder.is_dir() and not any(folder.iterdir())}
        files |= associations(files)
    if selftest:
        files["Test/angriff.exe"] = attack
        # Den Schlüssel Software gibt es unter Windows immer.
        files["Windows/Registry/Software/Nyu Test/="] = struct.pack("<I", 1) + "\0".encode("utf-16-le")
        _, good, _, server, _, stamped, expired, *_ = signed_programs()
        files |= {"Test/unterschrieben.exe": good, "Test/veraendert.exe": stamped.replace(b"Hallo", b"Hollo"), "Test/abgelaufen.exe": expired, "Test/fremd.exe": server}
        files |= {f"Test/widerruf-{name}": gegennetz.PIECES[name] for name in ("gut.exe", "gesperrt.exe", "vorher.exe", "nachher.exe")}
        files |= {f"Test/listen-{name}.der": gegennetz.TRUST[name] for name in ("anker", "eigenes")}
        files["Test/foto.jpg"] = (ROOT / "grafik/pruefbilder/stufen.jpg").read_bytes()
        folder = cargo("pruefung", "i686-pc-windows-msvc")
        narrow = {"Programme/pruefung.exe": (folder / "pruefung.exe").read_bytes(), "Test/verlangt.exe": (folder / "verlangt.exe").read_bytes(),
                  "Test/probe.dll": (cargo("probe", "i686-pc-windows-msvc") / "probe.dll").read_bytes()}
        narrow["Programme/NyuPaket/beipack.dll"] = narrow["Programme/weg.dll"] = narrow["Test/probe.dll"]
        narrow |= {name: file for name, file in packages(narrow["Test/probe.dll"]).items() if name.endswith(".dll") and name not in narrow}
        narrow |= {f"Programme/{file.name}": file.read_bytes() for file in (ROOT / "fremd/32").glob("*.exe")}
        narrow["Test/alt.exe"] = aged(narrow["Programme/pruefung.exe"])
        NARROW.update(missing(narrow["Programme/pruefung.exe"]), **narrow)
        folder = cargo("pruefung", "x86_64-pc-windows-msvc")
        program = (folder / "pruefung.exe").read_bytes()
        files["Programme/pruefung.exe"] = program
        files["Test/alt.exe"] = aged(program)
        files["Test/probe.dll"] = (cargo("probe", "x86_64-pc-windows-msvc") / "probe.dll").read_bytes()
        files["Programme/NyuPaket/beipack.dll"] = files["Programme/weg.dll"] = files["Test/probe.dll"]
        files |= packages(files["Test/probe.dll"])
        files["Test/verlangt.exe"] = (folder / "verlangt.exe").read_bytes()
        # Funde für den Virenschutz: gewöhnliche Programme, hinter denen ein harmloses Muster steht
        harmless = b"NyuOS harmloses Pruefmuster 4711"
        files |= {f"Test/{name}.exe": program + harmless for name in ("muster", "spaet", "aus", "Ausnahme/muster", "Ausnahme2/muster")}
        files["Test/muster.dll"] = files["Test/probe.dll"] + harmless
        files["Windows/Virenschutz/Signaturen/probe.ndb"] = f"Nyu.Pruefmuster:0:*:{harmless.hex()}\n".encode()
        files |= missing(program)
        # Beschädigte Bibliotheken: Kopf und Tabellen treffen, jedes Mal gleich
        chance = random.Random(1)
        library = files["Windows/System32/msvcrt.dll"]
        tables = pe_tables(library)
        # Gezielt: Anpassungen mit Länge 0, zu lang und außerhalb, Abschnitt außerhalb und zu groß
        header, fixes = tables[0][0], tables[-1][0]  # msvcrt hat kein TLS
        first = header + 24 + int.from_bytes(library[header + 20:header + 22], "little")
        for i, (at, value) in enumerate([(fixes + 4, 0), (fixes + 4, 0x7FFFFFF0), (fixes, 0x7FFFF000),
                                         (first + 12, 0x7FFFF000), (first + 8, 0x7FFFF000), (header + 80, 0x2000)]):
            files[f"Test/kaputt/g{i}.dll"] = library[:at] + value.to_bytes(4, "little") + library[at + 4:]
        for i in range(BROKEN):
            broken = bytearray(library)
            for _ in range(chance.choice([1, 2, 8])):
                start, size = chance.choice(tables)
                at = start + chance.randrange(size)
                broken[at] = chance.choice([0, 1, 0x7F, 0x80, 0xFF, chance.randrange(256)])
            files[f"Test/kaputt/k{i}.dll"] = bytes(broken[:chance.randrange(len(broken))] if i % 8 == 0 else broken)
    if measure:
        out = ROOT / "target" / "m"  # Auch die Messpunkte gehören nicht in den normalen Kernel.
    kernel = cargo("kernel", "x86_64-unknown-none", *aligned, *features, **paths) / "kernel"
    return cargo("boot", "x86_64-unknown-uefi", KERNEL_ELF=str(kernel)) / "boot.efi", files


def enlarge(program, gap):
    """Dasselbe Programm mit `gap` leeren Bytes zwischen den Köpfen und dem Inhalt"""
    def number(at, size=4):
        return int.from_bytes(program[at:at + size], "little")
    header = number(0x3C)
    first, start = header + 24 + number(header + 20, 2), number(header + 24 + 60)
    head = bytearray(program[:start])
    for at in range(first + 20, first + 20 + 40 * number(header + 6, 2), 40):
        head[at:at + 4] = (number(at) + gap).to_bytes(4, "little")
    return bytes(head) + bytes(gap) + program[start:]


def keep(old, files, shipped):
    """Was vom alten Datenträger bleibt: alles vom Benutzer und alles, was Programme installiert haben. Was NyuOS selbst
    mitbringt, kommt neu. `shipped` nennt, was beim letzten Mal dabei war, sonst bliebe liegen, was es nicht mehr gibt."""
    own = ("Benutzer/", "Windows/Rechte.", "Windows/Konten.")
    if shipped is None:  # Datenträger aus der Zeit vor dieser Liste
        return {name: content for name, content in old.items() if name.startswith(own)}
    # Groß- und Kleinschreibung zählt auf dem Datenträger nicht.
    ours = {name.lower() for name in [*shipped, *files]}
    return {name: content for name, content in old.items() if name.startswith(own) or name.lower() not in ours}


def make_disk(path, files, selftest=False, room=2, samples=True):
    """Laufwerk C: alles aus dem Ordner disk, dazu Programme und beim Testen Testdateien. Ohne `samples` fehlen die, dann passt es
    auch in wenig Arbeitsspeicher."""
    files = files | {file.relative_to(ROOT / "disk").as_posix(): file.read_bytes()
                     for file in sorted((ROOT / "disk").rglob("*"))
                     if file.is_file() and file.name != ".DS_Store" and not file.name.startswith("._")}
    if selftest and samples:
        def pattern(size):
            words = (i * 0x9E3779B1 & 0xFFFFFFFF for i in range(size // 4 + 1))
            return b"".join(word.to_bytes(4, "little") for word in words)[:size]
        small, empty, deep = (path.with_name(name) for name in ("klein.img", "frei.img", "tief.img"))
        fat32.write(empty, {}, 200)
        fat32.write(deep, {}, 1500)
        fat32.write(small, {"a.txt": b"a" * 10, "Ein langer Name.txt": b"b" * 1000, "leer": b"",
                            "Ordner/c.txt": b"c" * 2000, "Ordner/Unterordner/d": b"d" * 6,
                            "Ordner/Unterordner/Noch einer/e": b"e"}, 100, ["Ordner/c.txt"])
        files |= {
            "Test/muster.bin": pattern(4 * 1024 * 1024 + 1234),
            "Test/verstreut.bin": pattern(200_003),
            "Test/defekt.bin": pattern(20_000),
            "Test/leer.bin": b"",
            "Test/gross.exe": enlarge(files["Programme/hallo.exe"], 9 << 20),
            "Test/zeilen.txt": b"eins\r\nzw\rei\r\n\r\nletzte\x1aunsichtbar",
            "Test/lang.txt": b"".join(b"x" * (i % 23) + b"\r\n" for i in range(3000)),
            "Test/probe.lz4": (ROOT / "fremd/probe.lz4").read_bytes(),
            **{f"Test/{file.name}": file.read_bytes() for file in (ROOT / "paket/pruef").glob("*.msix*")},
            "Test/klein.img": small.read_bytes(),
            "Test/frei.img": empty.read_bytes(),
            "Test/tief.img": deep.read_bytes(),
            "Test/Ein sehr langer Dateiname mit ÄÖÜß, der mehrere Einträge braucht.txt": b"lang",
            **{f"Test/viele/datei{i:03}.txt": f"{i:03}".encode() for i in range(300)},
        }
    used = sum(len(content) // 4096 + 2 for content in files.values())
    if selftest:
        # Größere Cluster als im kleinen Abbild und auf dem normalen Laufwerk. Rund 16 MiB bleiben frei: genug für die
        # Tests und wenig genug, um den Datenträger schnell zu füllen.
        return fat32.write(path, files, used + 4_000, ["Test/verstreut.bin"], size=8)
    # `room` GiB bleiben frei, damit sich große Programme wie Browser installieren lassen. Leerer Platz wird nicht geschrieben.
    return fat32.write(path, files, used + room * 262_144, size=8)


def make_second_disk(path, clusters=(4000, 300)):
    """Ein weiterer Datenträger mit je einer Partition pro Eintrag in `clusters`, bei NyuOS also D: und E:"""
    parts, table, start = [], b"", 2048
    for i, count in enumerate(clusters):
        part = path.with_name(f"teil{i}.img")
        fat32.write(part, {"Daten/liesmich.txt": f"Laufwerk {i}".encode()}, count, size=8)
        content = part.read_bytes()
        part.unlink()
        sectors = len(content) // 512
        # Nicht startfähig, FAT32 mit Sektornummern, dann Anfang und Länge
        table += bytes([0, 254, 255, 255, 0x0c, 254, 255, 255]) + start.to_bytes(4, "little") + sectors.to_bytes(4, "little")
        parts.append((start, content))
        start += -(-sectors // 2048) * 2048
    with path.open("wb") as file:
        file.write(b"\0" * 446 + table.ljust(64, b"\0") + b"\x55\xaa")
        for at, content in parts:
            file.seek(at * 512)
            file.write(content)
        file.truncate(start * 512)


def second_disk(path, keep=False):
    return ["-drive", f"if=none,id=d,snapshot={'off' if keep else 'on'},format=raw,file={path}",
            "-device", "virtio-blk-pci,drive=d,disable-legacy=on"]


def disk_options(path, broken_sector=None, keep=True):
    """`broken_sector` meldet beim Lesen einen Fehler. Ohne `keep` sind nach dem Ende alle
    Änderungen weg, so können sich mehrere VMs ein Abbild teilen."""
    file = "file"
    options = f"if=none,id=c,snapshot={'off' if keep else 'on'},driver=raw"
    if broken_sector is not None:
        options += (",file.driver=blkdebug,file.inject-error.0.event=read_aio"
                    f",file.inject-error.0.sector={broken_sector}")
        file = "file.image"
    return ["-drive", f"{options},{file}.driver=file,{file}.filename={path}",
            "-device", "virtio-blk-pci,drive=c,disable-legacy=on"]


def make_iso(path, boot, disk):
    """Startfähiges Abbild. Das Laufwerk C: kommt beim Start in den Arbeitsspeicher, der leere Platz am
    Ende fehlt deshalb in der Datei."""
    content = disk.read_bytes().rstrip(b"\0")
    content += b"\0" * (-len(content) % 512)
    iso.write(path, {"EFI/BOOT/BOOTX64.EFI": boot.read_bytes(), "NYUOS/C.IMG": content})


def german_time(now):
    """Die Hardware-Uhr der VM zeigt Ortszeit, wie bei einem PC mit Windows."""
    def last_sunday(month):
        day = datetime(now.year, month, 31, 1, tzinfo=timezone.utc)
        return day - timedelta(days=(day.weekday() + 1) % 7)
    return now + timedelta(hours=2 if last_sunday(3) <= now < last_sunday(10) else 1)


def command(boot, folder, *extra, memory="256M", cd=None):
    if not FIRMWARE:
        sys.exit(f"UEFI-Firmware edk2-x86_64-code.fd nicht gefunden (QEMU: {QEMU})")
    target = folder / "esp" / "EFI" / "BOOT" / "BOOTX64.EFI"
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(boot, target)
    esp = (folder / "esp").relative_to(ROOT).as_posix()
    return [QEMU, "-name", "NyuOS", "-machine", "q35", "-m", memory, *([] if "-netdev" in extra else ["-net", "none"]), "-no-reboot",
            "-rtc", f"base={german_time(datetime.now(timezone.utc)):%Y-%m-%dT%H:%M:%S}",
            "-drive", f"if=pflash,format=raw,readonly=on,file={FIRMWARE}",
            *(["-cdrom", cd] if cd else ["-drive", f"format=raw,file=fat:rw:{esp}"]), *extra]


# Zeichnet mit der Grafikkarte dieses PCs, ohne Fenster. Bilder davon macht `screenshot` wie sonst auch.
HIDDEN_3D = ["-display", "egl-headless"]


def display(folder, width, height, millimeters=0, card=False, screens=2, three=False):
    """Ein Bildschirm mit dieser Auflösung. Die Firmware der VM verrät ihn nicht, deshalb liest es das Startprogramm selbst."""
    memory = 1
    while memory << 20 < width * height * 4:
        memory *= 2
    (folder / "bildschirm").write_bytes(b"".join(value.to_bytes(4, "big") for value in (width, height, millimeters)))
    device = f"virtio-vga{'-gl' if three else ''},id=karte,max_outputs={screens}" if card else "VGA"  # mit eigenem Treiber oder nur mit dem Bildspeicher der Firmware
    return ["-vga", "none", "-device", f"{device},edid=on,xres={width},yres={height}{'' if card else f',vgamem_mb={memory}'}",
            "-fw_cfg", f"name=opt/os/bildschirm,file={(folder / 'bildschirm').relative_to(ROOT).as_posix()}"]


def resize_screen(port, width, height):
    """Ändert die Größe des Bildschirms, wie wenn jemand das Fenster der VM größer zieht. Das geht über VNC (RFB 3.8, Abschnitt
    „SetDesktopSize“). Vorher muss der Betrachter sagen, dass er andere Größen versteht, und das erste Bild abholen."""
    with socket.create_connection(("127.0.0.1", port), 5) as connection:
        stream = connection.makefile("rwb")
        stream.read(12)
        stream.write(b"RFB 003.008\n")
        stream.flush()
        stream.read(stream.read(1)[0])
        stream.write(b"\x01")  # ohne Kennwort
        stream.flush()
        stream.read(4)
        stream.write(b"\x01")  # andere dürfen auch zusehen
        stream.flush()
        stream.read(20)
        stream.read(int.from_bytes(stream.read(4), "big"))
        stream.write(struct.pack(">BxH2i", 2, 2, 0, -308) + struct.pack(">BB4H", 3, 0, 0, 0, 1, 1))
        stream.write(struct.pack(">BxHHBx", 251, width, height, 1) + struct.pack(">I4HI", 0, 0, 0, width, height, 0))
        stream.flush()
        time.sleep(1.5)


def second_screen(port):
    """Betrachter für den zweiten Bildschirm der Karte. Erst wenn dort jemand eine Größe meldet, gilt er als angeschlossen."""
    return ["-vnc", f"127.0.0.1:{port - 5900},display=karte,head=1"]


def check_sound(path):
    """Misst in Schritten von 10 ms, ob die vier Töne aus `sound.rs` in der Aufnahme sind: Höhe und Lautstärke je Seite. Liefert, was fehlt."""
    data = Path(path).read_bytes()[44:]
    data = data[:len(data) // 1920 * 1920]
    values = struct.unpack(f"<{len(data) // 2}h", data)
    # Je Ton: links Hertz und Höhe, rechts dasselbe
    wanted = {"WASAPI": ((400, 16384), None), "waveOut": (None, (800, 8000)), "DirectSound": ((600, 8000), (600, 4000)), "PlaySound": ((1000, 16384), (1000, 16384))}
    waves = {hertz: [cmath.exp(-2j * math.pi * hertz * at / 48000) for at in range(480)] for hertz in (400, 600, 800, 1000)}
    def is_tone(side, tone):
        power = sum(value * value for value in side) / 480
        if not tone:
            return power < 4
        height = abs(sum(map(operator.mul, side, waves[tone[0]]))) / 240
        # Fast die ganze Leistung steckt in diesem einen Ton.
        return abs(height - tone[1]) < tone[1] * 0.03 and height * height / 2 > power * 0.995
    found = dict.fromkeys(wanted, 0)
    for at in range(0, len(values), 960):
        sides = values[at:at + 960:2], values[at + 1:at + 960:2]
        if any(map(any, sides)):
            for name, tones in wanted.items():
                found[name] += all(map(is_tone, sides, tones))
    # Jeder Ton dauert 50 Schritte, an den Rändern und bei einer Lücke zählt einer nicht.
    missing = [f"{name}: {count} von 50 Schritten" for name, count in found.items() if count < 40]
    # Klänge des Systems kommen unverändert heraus, die lauteste Stelle muss also genau so in der Aufnahme stehen. „Information“ hat der Test
    # gegen einen anderen getauscht, „Herunterfahren“ ist ab Werk aus.
    for name, source in ({name: source for source, name in klaenge.names()}).items():
        if (expected := name in ("Fehler", "Achtung", "Textnachricht")) or name in ("Information", "Herunterfahren"):
            sound = klaenge.ready(source).read_bytes()[44:]
            loudest = max(range(0, len(sound) - 1920, 1920), key=lambda at: max(map(abs, struct.unpack("<960h", sound[at:at + 1920]))))
            if (sound[loudest:loudest + 1920] in data) != expected:
                missing.append(f"{name}: {'nicht' if expected else 'trotzdem'} zu hören")
    return ", ".join(missing)


def png_size(path):
    return struct.unpack(">2I", Path(path).read_bytes()[16:24])


def qmp(port, *requests, pause=0.0):
    """Schickt Befehle an die laufende VM."""
    with socket.create_connection(("127.0.0.1", port), 5) as connection:
        stream = connection.makefile("rw", encoding="utf-8")
        stream.readline()
        for name, arguments in (("qmp_capabilities", {}), *requests):
            stream.write(json.dumps({"execute": name, "arguments": arguments}) + "\n")
            stream.flush()
            while True:
                answer = json.loads(stream.readline())
                if "error" in answer:
                    raise RuntimeError(answer["error"])
                if "return" in answer:
                    break
            time.sleep(pause)


def screenshot(port, path, head=0):
    qmp(port, ("screendump", {"filename": path, "format": "png" if path.endswith("png") else "ppm", **({"device": "karte", "head": head} if head else {})}))


def type_keys(port, keys):
    """Tasten nach ihrer Lage auf einer US-Tastatur, + verbindet gleichzeitige Tasten."""
    qmp(port, *(("send-key", {"hold-time": 20, "keys": [
        {"type": "qcode", "data": key} for key in combination.split("+")]})
        for combination in keys.split()), pause=0.06)


def burst(port):
    """Viele Tasten und Mausbewegungen so schnell, dass die Puffer voll sind."""
    key = [{"type": "key", "data": {"down": down, "key": {"type": "qcode", "data": "x"}}} for down in (True, False)]
    move = [{"type": "rel", "data": {"axis": "x", "value": value}} for value in (1, -1)]
    qmp(port, *[("input-send-event", {"events": [event]}) for event in key + move] * 10)


# Knöpfe und Haken der Netzwerkfragen und Stellen in den Einstellungen bei 1280 x 800
YES, NO = (755, 607), (524, 607)
IN_DOMAIN, IN_PUBLIC = (640, 457), (640, 513)
KIND_PRIVATE, KIND_PUBLIC, KIND_NEXT = (640, 395), (640, 451), (755, 562)
SETTINGS_NETWORK, SETTINGS_PROGRAM, SETTINGS_ALLOW = (281, 382), (700, 449), (875, 342)
SETTINGS_LINE, SETTINGS_KIND = (1016, 151), (1016, 211)
# So viele Stücke liegen zwischen dem Adapter und den Programmen „Unerkannt in fremden Netzen“ und „Hört jemand mit?“.
SETTINGS_GUARD = 8
# Die Seite „Tastatur“, ihre erste Zeile und „Hinzufügen“, auf „Layout“ Englisch und „Übernehmen“
PILL_DETECT = 640, 40
SETTINGS_KEYS, KEYS_BOARD, KEYS_ADD, KEYS_DETECT, LAYOUT_FIND = (281, 256), (700, 154), (999, 552), (1008, 445), (700, 141)
# Auf „Tastenkürzel“ zwei Tasten und die Knöpfe darunter, beim vollen Bildschirm die Auswahl, wo es gilt
MAP_SCOPE, MAP_SCOPE_CONSOLE, MAP_RESET = (333, 163), (600, 122), (1001, 87)
MAP_SCOPE_BELOW, MAP_BOTH, MAP_N, MAP_CHANGE_ABOVE = (925, 179), (513, 139), (767, 437), (903, 554)
MAP_E, MAP_J, MAP_CHANGE, MAP_ASSIGN = (616, 370), (792, 427), (903, 592), (1010, 592)
# Von dort zur Seite „Vorlage“, darauf macOS und „Umstellen“
MAP_TEMPLATE, TEMPLATE_MAC, TEMPLATE_TAKE = (515, 219), (700, 196), (1000, 640)
# Die Seiten „Adapter“ und „LAN“
ADAPTER_LAN, ADAPTER_AUTO, ADAPTER_OWN, ADAPTER_GATEWAY, ADAPTER_TAKE = (700, 154), (926, 218), (1023, 218), (940, 369), (1012, 554)
# Im Admin Center der Bereich „Geräte-Manager“
ADMIN_DEVICES = (268, 332)
# Dort die Netzwerkkarte und ihre Knöpfe. „Ausschalten“ steht unter „Adapter einstellen“, „Einschalten“ ganz oben.
DEVICE_MOUSE, DEVICE_MOUSE_OFF = (500, 422), (966, 365)
DEVICE_CARD, DEVICE_OFF, DEVICE_ON = (500, 422), (966, 430), (966, 390)
ADAPTER_TAKE_AUTO, CHANGE_YES = (1012, 504), (755, 556)
HISTORY_YEAR, HISTORY_VIEW, HISTORY_PROGRAM = (1024, 656), (700, 494), (700, 434)
SETTINGS_CLOCK, SETTINGS_SEARCH, SETTINGS_ZONE = (281, 424), (300, 82), (994, 154)


class Mouse:
    """Bedient ein Fenster. Stellen zählen ab der Ecke seines Inhalts."""

    def __init__(self, port, relative, corner, screen=(1280, 800)):
        self.port, self.relative, self.corner, self.at = port, relative, corner, (0, 0)
        self.screen = screen
        if relative:  # In die Ecke, danach ist die Stelle bekannt.
            self.slide(-1500, -1000)

    @staticmethod
    def axes(kind, place):
        return [{"type": kind, "data": {"axis": axis, "value": value}} for axis, value in zip("xy", place)]

    def send(self, *events):
        qmp(self.port, ("input-send-event", {"events": list(events)}), pause=0.04)

    def slide(self, x, y):
        # In kleinen Schritten, sonst bleibt ein Teil im Puffer von QEMU hängen.
        count = max(abs(x), abs(y)) // 100 + 1
        steps = [(x * i // count, y * i // count) for i in range(count + 1)]
        qmp(self.port, *(("input-send-event", {"events": self.axes("rel", (b[0] - a[0], b[1] - a[1]))})
                         for a, b in zip(steps, steps[1:])), pause=0.01)

    def move(self, x, y):
        x, y = x + self.corner[0], y + self.corner[1]
        if self.relative:
            self.slide(x - self.at[0], y - self.at[1])
        else:
            self.send(*self.axes("abs", (x * 32767 // (self.screen[0] - 1), y * 32767 // (self.screen[1] - 1))))
        self.at = x, y

    def button(self, down, name="left"):
        self.send({"type": "btn", "data": {"down": down, "button": name}})

    def wheel(self, x, y):
        """Ein Stück nach unten"""
        self.move(x, y)
        self.button(True, "wheel-down")
        self.button(False, "wheel-down")

    def wheel_up(self, x, y):
        self.move(x, y)
        self.button(True, "wheel-up")
        self.button(False, "wheel-up")

    def drag(self, *places, hold=False):
        self.move(*places[0])
        self.button(True)
        for place in places[1:]:
            self.move(*place)
        if not hold:
            self.button(False)


def use_window(port, relative, wait, path):
    type_keys(port, "f e n s t e r ret")
    opened = re.search(r"Fenster offen: 644 x 424 bei (\d+), (\d+)", wait("Fenster offen: .+"))
    if not opened:
        # Selten kommt schon das Tippen nicht an. Die Aufnahmen zeigen, ob die Tasten ganz tot sind oder nur kurz fehlten.
        screenshot(port, f"{path}/haengt-1.png")
        type_keys(port, "a b c")
        time.sleep(1)
        screenshot(port, f"{path}/haengt-2.png")
        type_keys(port, "esc d e f")
        time.sleep(1)
        screenshot(port, f"{path}/haengt-3.png")
        return
    mouse = Mouse(port, relative, (int(opened[1]), int(opened[2])))
    mouse.drag((100, 100))  # Namensfeld
    type_keys(port, "shift+n z u")
    mouse.drag((80, 142))  # Begrüßen, danach steht das Meldungsfenster davor.
    wait("Fenster sagt: .+")
    screenshot(port, f"{path}/meldung.png")
    mouse.drag((157, 142))  # Der Rand des Zählers ist zu sehen, nimmt aber nichts an.
    type_keys(port, "esc")
    wait("Antwort: .+")
    mouse.drag((207, 142))
    mouse.drag((207, 142))
    wait("Zähler: 2")
    mouse.drag((310, 290), (100, 284))  # Das Loslassen über einem Knopf gehört trotzdem der Zeichenfläche.
    mouse.drag((100, 284))  # Zeichnung löschen
    mouse.drag((60, 184))  # Dicker Stift
    mouse.drag((40, 214))  # Rot
    mouse.drag((340, 100), (400, 250), (460, 100), (520, 250), (580, 100))
    wait("Gezeichnet: ja")
    mouse.drag((150, -47), (200, 0), (250, 13))  # An der Titelleiste verschieben
    mouse.corner = mouse.corner[0] + 100, mouse.corner[1] + 60
    mouse.drag((207, 142))
    wait("Zähler: 3")
    # Menü mit der Maus, Dialog aus einer Vorlage mit der Tastatur
    mouse.drag((30, -15))
    screenshot(port, f"{path}/menü.png")
    mouse.drag((60, 48))
    time.sleep(0.5)
    screenshot(port, f"{path}/dialog.png")
    type_keys(port, "shift+n z u tab down down ret")
    wait("Eigenschaften: OK")
    mouse.drag((100, 246))
    time.sleep(0.3)
    screenshot(port, f"{path}/auswahl.png")
    type_keys(port, "esc")
    screenshot(port, f"{path}/fenster.png")
    mouse.drag((621, -47))  # Schließen
    wait("Fenster zu")
    type_keys(port, "h a l l o ret")
    wait("eigenen Prozess!")


def serve_network(port, net, wait, path):
    """Ein Programm wartet auf Verbindungen. Erst nach einem Ja mit der Tastatur erreichen es Geräte aus dem eigenen Netz."""
    type_keys(port, "p r u e f u n g spc n e t y slash s e r v e r ret")
    wait("Wartet auf Geräte")
    wait(r"Frage: Dürfen andere Geräte pruefung\.exe erreichen\?")
    time.sleep(1.2)
    screenshot(port, f"{path}/annehmen.png")
    if net.call(gegennetz.ROUTER, 41000, 0.7) is not None:
        net.wrong.append("Verbindung ohne Erlaubnis angenommen")
    # Vorausgewählt ist „Nicht erlauben“, und „Öffentlichen Netzwerken“ ist hier nicht angehakt.
    type_keys(port, "right")
    time.sleep(0.3)
    screenshot(port, f"{path}/tastatur.png")
    type_keys(port, "ret")
    time.sleep(0.5)
    # Auch jetzt nichts aus dem Internet, nicht einmal eine Absage.
    for number, far in enumerate((gegennetz.SERVER, gegennetz.SERVER6)):
        if net.call(far, 41001 + number, 0.5) is not None:
            net.wrong.append(f"Verbindung von {far} angenommen")
    for number, near in enumerate((gegennetz.ROUTER, gegennetz.ROUTER6)):
        if (got := net.call(near, 41010 + number, 10)) != b"zurueck":
            net.wrong.append(f"{near} bekommt {got} statt einer Antwort")
    wait("netz-server: OK")
    type_keys(port, "e i n s t e l l u n g e n ret")
    time.sleep(1.5)
    Mouse(port, False, (0, 0)).drag(SETTINGS_NETWORK)
    time.sleep(0.7)
    screenshot(port, f"{path}/listen.png")
    for _ in range(SETTINGS_GUARD + 1):
        Mouse(port, False, (0, 0)).wheel(700, 500)
    time.sleep(0.5)
    # Eine andere Aufbewahrung speichert den Verlauf gleich, sonst käme er erst nach einer Viertelstunde auf den Datenträger.
    for step, place in zip(("jahr", "verlauf", "programm"), (HISTORY_YEAR, HISTORY_VIEW, HISTORY_PROGRAM)):
        Mouse(port, False, (0, 0)).drag(place)
        time.sleep(0.7)
        screenshot(port, f"{path}/{step}.png")
    type_keys(port, "alt+f4")
    time.sleep(0.5)


REAL = bytes.fromhex("525400123456")  # So gibt QEMU die Karte aus.


def is_stranger(net, leases, when):
    """Hat sich die VM nur mit zufälliger Adresse und ohne Namen gezeigt?"""
    if not leases or any(mac[0] & 3 != 2 or mac == REAL or called is not None for mac, called in leases):
        net.wrong.append(f"{when} nicht unerkannt: {[(mac.hex(), called) for mac, called in leases]}")


def shows_itself(net, before, mac, called, when, seconds=5):
    """Wartet, bis die VM nach einer neuen Adresse fragt, und prüft, wie sie sich dabei zeigt."""
    limit = time.time() + seconds
    while len(net.leases) < before + 2 and time.time() < limit:
        time.sleep(0.05)
    if len(net.leases) < before + 2 or any(lease != (mac, called) for lease in net.leases[before:]):
        net.wrong.append(f"{when}: {[(mac.hex(), called) for mac, called in net.leases[before:]]} statt {mac.hex()}, {called}")


def change_network(port, net, wait, path):
    """Macht aus dem privaten Netz ein öffentliches, trennt den PC und verbindet ihn wieder. Danach kennt er das Netz noch."""
    mouse = Mouse(port, False, (0, 0))
    type_keys(port, "e i n s t e l l u n g e n ret")
    time.sleep(1.5)
    mouse.drag(SETTINGS_NETWORK)
    time.sleep(0.7)
    mouse.drag(SETTINGS_KIND)
    if not wait(r"(?s)Frage: Was für ein Netzwerk.*Frage: Was für ein Netzwerk"):
        net.wrong.append("Die Art des Netzes lässt sich nicht ändern")
    time.sleep(1.2)
    screenshot(port, f"{path}/art-neu.png")
    mouse.drag(KIND_PUBLIC)
    before = len(net.leases)
    mouse.drag(KIND_NEXT)
    time.sleep(1.5)
    # In einem öffentlichen Netz zeigt sich der PC sofort wieder als Fremder, und zwar bis Mitternacht als derselbe.
    is_stranger(net, net.leases[before:], "Nach „Öffentlich“")
    if len(net.leases) < before + 2 or net.leases[before][0] == net.leases[0][0]:
        net.wrong.append("Die Uhr ist seit dem Start weit gesprungen, trotzdem ist es am neuen Tag dieselbe zufällige Adresse")
    stranger = net.leases[-1][0]
    screenshot(port, f"{path}/oeffentlich.png")
    mouse.drag(SETTINGS_LINE)
    time.sleep(1.2)
    screenshot(port, f"{path}/getrennt.png")
    net.seen.clear()
    if net.call(gegennetz.ROUTER, 41020, 0.5) is not None or net.seen:
        net.wrong.append(f"Getrennt, und trotzdem gesendet: {net.seen}")
    net.guest6 = None  # Beim Verbinden würfelt NyuOS eine neue Adresse, danach gilt nur noch die.
    before = len(net.leases)
    mouse.drag(SETTINGS_LINE)
    limit = time.time() + 10
    while not net.seen and time.time() < limit:
        time.sleep(0.1)
    if not net.seen:
        net.wrong.append("Nach dem Verbinden kommt nichts")
    shows_itself(net, before, stranger, None, "Neu verbunden")
    time.sleep(2)
    screenshot(port, f"{path}/verbunden.png")
    type_keys(port, "alt+f4")
    time.sleep(0.5)
    own_address(port, net, wait, path)


def switch_card(port, net, wait, path):
    """Schaltet die Netzwerkkarte im Geräte-Manager aus und wieder ein."""
    mouse = Mouse(port, False, (0, 0))
    open_devices(port, mouse, f"{path}/geraete.png")
    # Die Namen der Karten von Intel brauchen zwei Zeilen, darunter rutscht alles tiefer.
    lower = 0 if path.endswith("/netz") else 22
    mouse.drag(DEVICE_CARD)
    time.sleep(0.5)
    mouse.drag((DEVICE_OFF[0], DEVICE_OFF[1] + lower))
    time.sleep(1.2)
    screenshot(port, f"{path}/geraet-frage.png")
    if re.search("Gerät .*: ausgeschaltet", (ROOT / path / "serial.log").read_text("utf-8", "replace")):
        net.wrong.append("Das Gerät ging ohne Bestätigen aus")
    mouse.drag(CHANGE_YES)
    if not wait("Gerät .*: ausgeschaltet"):
        net.wrong.append("Das Gerät lässt sich nicht ausschalten")
    time.sleep(1)
    screenshot(port, f"{path}/geraet-aus.png")
    net.seen.clear()
    if net.call(gegennetz.ROUTER, 41021, 0.5) is not None or net.seen:
        net.wrong.append(f"Ausgeschaltet, und trotzdem gesendet: {net.seen}")
    net.guest6 = None
    # Bis hierher war alles in Ordnung, auch der eigene Nameserver. Ab jetzt drängt sich jemand dazwischen.
    signs = lambda: re.findall("Anzeichen fürs Mithören: (.*)", (ROOT / path / "serial.log").read_text("utf-8", "replace"))
    if signs():
        net.wrong.append(f"Fehlalarm: {signs()}")
    net.rival = True
    # Jetzt steht die Karte ganz oben und ist noch gewählt.
    mouse.drag((DEVICE_ON[0], DEVICE_ON[1] + lower))
    time.sleep(1.2)
    mouse.drag(CHANGE_YES)
    if not wait("Gerät .*: eingeschaltet"):
        net.wrong.append("Das Gerät lässt sich nicht wieder einschalten")
    limit = time.time() + 10
    while not net.seen and time.time() < limit:
        time.sleep(0.1)
    if not net.seen:
        net.wrong.append("Nach dem Einschalten kommt nichts")
    time.sleep(1)
    screenshot(port, f"{path}/geraet-an.png")
    type_keys(port, "alt+f4")
    for _ in range(4):
        net.pretend()
        time.sleep(0.7)
    wanted = {f"83 {gegennetz.ROUTER} {gegennetz.EVIL}", f"81 {gegennetz.ROUTER} {gegennetz.MAC.hex('-')} {gegennetz.EVIL_MAC.hex('-')}"}
    limit = time.time() + 5
    while {*signs()} != wanted and time.time() < limit:
        time.sleep(0.1)
    if sorted(signs()) != sorted(wanted):
        net.wrong.append(f"Anzeichen: {signs()} statt {wanted}")
    screenshot(port, f"{path}/anzeichen.png")


def open_devices(port, mouse, picture):
    type_keys(port, "e v e n t v w r ret")
    time.sleep(2)
    mouse.drag(ADMIN_DEVICES)
    time.sleep(1)
    screenshot(port, picture)


def own_address(port, net, wait, path):
    """Trägt die Adresse selbst ein: erst richtig, dann mit einem Gateway, das es nicht gibt, und zuletzt wieder automatisch."""
    mouse = Mouse(port, False, (0, 0))
    type_keys(port, "e i n s t e l l u n g e n spc n c p a dot c p l ret")
    time.sleep(1.5)
    screenshot(port, f"{path}/adapter.png")
    mouse.drag(ADAPTER_LAN)
    time.sleep(0.7)
    screenshot(port, f"{path}/lan.png")
    mouse.drag(ADAPTER_OWN)
    time.sleep(0.5)

    def take(place, name, result, seconds):
        mouse.drag(place)
        time.sleep(2)  # Die Karte nimmt ein Ja erst nach einer kurzen Zeit an.
        screenshot(port, f"{path}/{name}-frage.png")
        mouse.drag(CHANGE_YES)
        time.sleep(1.5)
        screenshot(port, f"{path}/{name}.png")
        if not wait(result, seconds):
            net.wrong.append(f"Eigene Adresse, {name}: {result} fehlt")

    take(ADAPTER_TAKE, "eigene", "Eigene Adresse: gespeichert", 10)
    mouse.drag(ADAPTER_GATEWAY)
    type_keys(port, "ctrl+a 1 9 2 dot 0 dot 2 dot 9")
    take(ADAPTER_TAKE, "stumm", "Eigene Adresse: Der Router antwortet nicht", 25)
    time.sleep(1)
    screenshot(port, f"{path}/zurueck.png")
    if net.silent < 5:
        net.wrong.append(f"Nach dem fehlenden Gateway nur {net.silent}-mal gefragt")
    mouse.drag(ADAPTER_AUTO)
    time.sleep(0.5)
    take(ADAPTER_TAKE_AUTO, "automatisch", "Eigene Adresse: entfernt", 10)
    time.sleep(1.5)
    screenshot(port, f"{path}/wieder.png")
    type_keys(port, "alt+f4")
    time.sleep(0.5)
    switch_card(port, net, wait, path)


def use_network(port, net, wait, path):
    """Sagt, was für ein Netz es ist, verbietet einem Programm das Netz, erlaubt es dann in den Einstellungen und lässt es arbeiten."""
    mouse = Mouse(port, False, (0, 0))
    if not wait(f"Frage: Was für ein Netzwerk ist „{re.escape(gegennetz.NAME)}“"):
        return
    time.sleep(1.2)  # Die Karte nimmt eine Antwort erst nach einer kurzen Zeit an.
    screenshot(port, f"{path}/art.png")
    # Bis zur Antwort ist es ein fremdes Netz. Ist es privat, zeigt sich der PC mit echter Adresse und Namen.
    is_stranger(net, net.leases, "Vor der Antwort")
    before = len(net.leases)
    mouse.drag(KIND_PRIVATE)
    mouse.drag(KIND_NEXT)
    shows_itself(net, before, REAL, "nyuos", "Nach „Privat“")
    time.sleep(0.5)
    type_keys(port, "p r u e f u n g spc n e t y slash n e i n ret")
    wait("Verbindet, ohne zu warten\\s+(?:Frage: .*\\s+)?Will ins Netzwerk")
    wait(r"Frage: pruefung\.exe ins Netzwerk lassen\?")
    time.sleep(1.2)  # Die Karte nimmt ein Ja erst nach einer kurzen Zeit an.
    screenshot(port, f"{path}/frage.png")
    mouse.drag(NO)
    if not wait("netz-nein: OK"):
        return
    # Beim zweiten Mal steht die Antwort schon fest.
    type_keys(port, "p r u e f u n g spc n e t y slash n e i n ret")
    if not wait("(?s)netz-nein: OK.*netz-nein: OK"):
        net.wrong.append("Das gemerkte Nein wirkt beim zweiten Mal anders")
    if any(protocol != 17 or place != 67 for protocol, _, place in net.seen):
        net.wrong.append(f"Trotz Verbot gesendet: {net.seen}")
    type_keys(port, "e i n s t e l l u n g e n ret")
    time.sleep(1.5)
    mouse.drag(SETTINGS_NETWORK)
    time.sleep(0.7)
    screenshot(port, f"{path}/netz.png")
    for _ in range(SETTINGS_GUARD):
        mouse.wheel(700, 500)
    time.sleep(0.5)
    screenshot(port, f"{path}/regeln.png")
    mouse.drag(SETTINGS_PROGRAM)
    time.sleep(0.7)
    mouse.drag(SETTINGS_ALLOW)
    if not wait(r"(?s)Frage: pruefung\.exe ins Netzwerk.*Frage: pruefung\.exe ins Netzwerk"):
        net.wrong.append("Das Erlauben in den Einstellungen fragt nicht nach")
    time.sleep(1.2)  # Die Karte nimmt ein Ja erst nach einer kurzen Zeit an.
    # Angehakt ist nur, was in den Einstellungen gewählt wurde. Der Rest kommt hier dazu.
    mouse.drag(IN_DOMAIN)
    mouse.drag(IN_PUBLIC)
    screenshot(port, f"{path}/erlauben.png")
    mouse.drag(YES)
    time.sleep(0.5)
    screenshot(port, f"{path}/erlaubt.png")
    type_keys(port, "alt+f4")
    time.sleep(0.5)
    type_keys(port, "p r u e f u n g spc n e t y ret")
    wait("\nnetz: OK", 40)
    if not net.attacked:
        net.wrong.append("Kein Angriff")
    if not net.found:
        net.wrong.append("Die VM sagt ihren Nachbarn nicht, wo sie über IPv6 zu finden ist")
    type_keys(port, "p r u e f u n g spc n e t y slash w i d e r r u f ret")
    wait("netz-widerruf: OK", 40)
    wait("Vertrauenslisten: OK", 40)  # Das prüft der Kernel gleichzeitig.
    serve_network(port, net, wait, path)
    # Die Uhr ging hundert Tage nach. In den Einstellungen kommt eine andere Zeitzone dazu.
    if not wait("Zeitabgleich mit " + (r"ptbtime1\.ptb\.de, gesichert" if net.secured else r"ptbtime[13]\.ptb\.de:"), 30):
        net.wrong.append("Kein Zeitabgleich")
    type_keys(port, "e i n s t e l l u n g e n ret")
    time.sleep(1.5)
    mouse.drag(SETTINGS_CLOCK)
    time.sleep(0.7)
    screenshot(port, f"{path}/uhr.png")
    # Die Zeitzone hat eine eigene Seite, die Suche führt hin.
    mouse.drag(SETTINGS_SEARCH)
    type_keys(port, "y e i t y o n e ret")
    time.sleep(0.7)
    mouse.drag(SETTINGS_ZONE)
    type_keys(port, "h o n o l u l u ret")
    time.sleep(0.7)
    screenshot(port, f"{path}/zeitzone.png")
    type_keys(port, "alt+f4")
    time.sleep(0.5)
    type_keys(port, "y e i t ret")
    wait("Honolulu, gesichert abgeglichen um" if net.secured else "Honolulu, abgeglichen um")
    wanted = datetime.now(timezone.utc) + timedelta(seconds=net.ahead, hours=-10)
    found = re.search(r"(\S+ [0-9:]{8}), läuft seit .*\nHonolulu, (?:gesichert )?abgeglichen um", (ROOT / path / "serial.log").read_text("utf-8", "replace"))
    if not found or abs(datetime.strptime(found[1], "%d.%m.%Y %H:%M:%S") - wanted.replace(tzinfo=None)) > timedelta(seconds=5):
        net.wrong.append(f"Falsche Uhrzeit: {found and found[1]} statt {wanted}")
    change_network(port, net, wait, path)


def change_layout(port, path):
    """Wählt für die Tastatur Englisch, nimmt Deutsch zum Wechseln dazu und tippt mit beiden dasselbe."""
    mouse = Mouse(port, False, (0, 0))
    type_keys(port, "e i n s t e l l u n g e n ret")
    time.sleep(1.5)
    # Die Suche nimmt mit der Eingabetaste den ersten Treffer, noch einmal übernimmt ihn.
    for step, place, keys in (("tastatur", SETTINGS_KEYS, ""), ("layout", KEYS_BOARD, ""), ("suche", LAYOUT_FIND, "f r a n"),
                              ("treffer", LAYOUT_FIND, "ctrl+a u s a"), ("englisch", None, "ret ret"),
                              ("dazu", KEYS_ADD, ""), ("treffer-dazu", LAYOUT_FIND, "d e u t s c h"), ("fertig", None, "ret ret")):
        if place:
            mouse.drag(place)
            time.sleep(0.7)
        if keys:
            type_keys(port, keys)
            time.sleep(0.7)
        screenshot(port, f"{path}/{step}.png")
    type_keys(port, "alt+f4")
    time.sleep(0.5)
    type_keys(port, "e c h o spc y z minus ret")
    time.sleep(0.5)
    type_keys(port, "meta_l+shift+spc e c h o spc y z minus ret")
    time.sleep(0.7)
    screenshot(port, f"{path}/deutsch.png")
    # Auch auf dem Sperrbild lässt sich wechseln.
    type_keys(port, "meta_l+l")
    time.sleep(1.5)
    type_keys(port, "meta_l+shift+spc spc")
    time.sleep(1.5)
    screenshot(port, f"{path}/anmelden.png")
    type_keys(port, "ret")
    time.sleep(2)
    type_keys(port, "e c h o spc z y ret")
    time.sleep(1)


def detect_layout(port, path):
    """Beantwortet die Fragen wie mit einer deutschen und einer amerikanischen Tastatur. QEMU benennt die Tasten nach der amerikanischen."""
    mouse = Mouse(port, False, (0, 0))

    def ask():
        type_keys(port, "e i n s t e l l u n g e n ret")
        time.sleep(1.5)
        for place in (SETTINGS_KEYS, KEYS_DETECT):
            mouse.drag(place)
            time.sleep(1.5)

    def answer(keys, step):
        type_keys(port, keys)
        time.sleep(0.7)
        screenshot(port, f"{path}/{step}.png")

    ask()
    screenshot(port, f"{path}/frage.png")
    # Z, ! und * liegen nur bei der deutschen so.
    german = "y 1 bracket_right"
    answer(german, "deutsch")
    answer("tab ret z", "zweite")
    # Z, + und kein €
    american = "equal tab tab ret"
    answer(f"{american} y z", "englisch")
    # Zu, ohne zu übernehmen: Es bleibt bei Deutsch.
    type_keys(port, "esc")
    time.sleep(0.7)
    answer("alt+f4", "zu")
    type_keys(port, "e c h o spc y z minus ret")
    time.sleep(0.5)
    ask()
    type_keys(port, f"z {american} ret")
    time.sleep(0.7)
    answer("alt+f4", "danach")
    type_keys(port, "e c h o spc y z minus ret")
    time.sleep(1)
    # Eine zweite kommt dazu und bekommt ein eigenes Layout, die erste behält ihres.
    qmp(port, ("device_add", {"driver": "usb-kbd", "id": "neu"}))
    time.sleep(2)
    answer("e c h o spc 1 y z ret", "neu")
    mouse.drag(PILL_DETECT)
    time.sleep(1.5)
    answer(german, "neu-deutsch")
    type_keys(port, "ret")
    time.sleep(0.7)
    type_keys(port, "e c h o spc 2 y z ret")
    time.sleep(0.5)
    qmp(port, ("device_del", {"id": "neu"}))
    time.sleep(1.5)
    answer("e c h o spc 3 y z ret", "ab")


def change_shortcuts(port, path):
    """Legt Tastenkürzel um. Auf der Seite selbst wechselt das Bild, solange jemand eine Taste wie Strg hält."""
    mouse = Mouse(port, False, (0, 0))

    def shot(step):
        time.sleep(0.7)
        screenshot(port, f"{path}/{step}.png")

    # ms-settings:keyboard-shortcuts
    type_keys(port, "e i n s t e l l u n g e n spc m s slash s e t t i n g s shift+dot k e z b o a r d slash s h o r t c u t s ret")
    time.sleep(1.5)
    shot("seite")
    mouse.move(*MAP_E)
    shot("name")
    type_keys(port, "meta_l+up")
    shot("breit")
    mouse.drag(MAP_SCOPE)
    time.sleep(0.5)
    type_keys(port, "down down ret")
    shot("konsole")
    mouse.drag(MAP_SCOPE_CONSOLE)
    time.sleep(0.5)
    type_keys(port, "down ret")
    shot("zurueck")
    type_keys(port, "meta_l+down")
    time.sleep(0.5)
    # Ausschalten und alles wieder wie ab Werk
    mouse.drag(MAP_E)
    mouse.drag(MAP_ASSIGN)
    shot("aus")
    mouse.drag(MAP_RESET)
    shot("frage")
    type_keys(port, "ret")
    shot("werk")
    # Dateien und Suche tauschen
    mouse.drag(MAP_E)
    mouse.drag(MAP_CHANGE)
    time.sleep(1.5)
    type_keys(port, "meta_l+s")
    shot("tauschen")
    type_keys(port, "ret")
    shot("getauscht")
    mouse.drag(MAP_J)
    shot("frei")
    mouse.drag(MAP_ASSIGN)
    time.sleep(1.5)
    shot("belegen")
    type_keys(port, "p r u e f")
    shot("treffer")
    type_keys(port, "ret")
    shot("belegt")
    # In „Dateien“ kommt ein neuer Ordner auf F7.
    mouse.drag(MAP_SCOPE_BELOW)
    time.sleep(0.5)
    type_keys(port, "down down down ret")
    shot("in-dateien")
    mouse.drag(MAP_BOTH)
    mouse.drag(MAP_N)
    mouse.drag(MAP_CHANGE_ABOVE)
    time.sleep(1.5)
    type_keys(port, "f7")
    shot("f7")
    type_keys(port, "ret")
    shot("ordner-belegt")
    # Wer eine Taste nur hält, sieht ihre Ebene.
    def hold(*keys, down):
        qmp(port, ("input-send-event", {"events": [{"type": "key", "data": {"down": down, "key": {"type": "qcode", "data": key}}} for key in keys]}))
    hold("ctrl", "shift", down=True)
    shot("gehalten")
    hold("ctrl", "shift", down=False)
    shot("losgelassen")
    type_keys(port, "alt+f4")
    time.sleep(0.5)
    type_keys(port, "meta_l+s")
    time.sleep(1)
    shot("dateien")
    # Das alte Kürzel tut nichts mehr, das neue legt einen Ordner an.
    type_keys(port, "ctrl+l")
    time.sleep(0.5)
    type_keys(port, "c shift+dot alt_r+minus b e n u t y e r alt_r+minus n u t y e r ret")
    time.sleep(1)
    type_keys(port, "ctrl+shift+n")
    time.sleep(1)
    type_keys(port, "f7")
    time.sleep(1)
    type_keys(port, "k u r y ret")
    shot("ordner")
    # Umschalt+F10 öffnet das Menü zum Ordner. Darin steht „Kopieren“ als Zweites.
    type_keys(port, "shift+f10")
    shot("menue")
    type_keys(port, "down right ret")
    time.sleep(0.5)
    type_keys(port, "ctrl+v")
    time.sleep(1)
    shot("kopiert")
    type_keys(port, "alt+f4")
    time.sleep(0.5)
    type_keys(port, "meta_l+e")
    shot("suche")
    type_keys(port, "esc")
    time.sleep(0.5)
    type_keys(port, "meta_l+j")
    time.sleep(1)
    shot("programm")


def use_template(port, path):
    """Stellt die Kürzel auf macOS um. ⌘ liegt danach auf Alt, ⌥ auf der Starttaste."""
    mouse = Mouse(port, False, (0, 0))

    def shot(step):
        time.sleep(0.7)
        screenshot(port, f"{path}/{step}.png")

    # ms-settings:keyboard-shortcuts
    type_keys(port, "e i n s t e l l u n g e n spc m s slash s e t t i n g s shift+dot k e z b o a r d slash s h o r t c u t s ret")
    time.sleep(1.5)
    shot("kuerzel")
    mouse.drag(MAP_TEMPLATE)
    shot("windows")
    mouse.drag(TEMPLATE_MAC)
    shot("macos")
    mouse.drag(TEMPLATE_TAKE)
    shot("umgestellt")
    # ⌘Q beendet, ⌘ allein öffnet kein Startmenü, ⌘ mit Leertaste die Suche.
    type_keys(port, "alt+q")
    time.sleep(0.5)
    type_keys(port, "alt")
    shot("beendet")
    type_keys(port, "alt+spc")
    time.sleep(1)
    shot("suche")
    type_keys(port, "d a t e i e n ret")
    time.sleep(1.5)
    type_keys(port, "alt+l")
    time.sleep(0.5)
    type_keys(port, "c shift+dot alt_r+minus b e n u t y e r alt_r+minus n u t y e r ret")
    time.sleep(1)
    # Zweimal ein neuer Ordner, der Name des zweiten kommt aus der Zwischenablage.
    type_keys(port, "alt+shift+n")
    time.sleep(1)
    type_keys(port, "m a c alt+a alt+c ret")
    time.sleep(1)
    type_keys(port, "alt+shift+n")
    time.sleep(1)
    type_keys(port, "alt+v 2 ret")
    shot("ordner")
    type_keys(port, "alt+q")
    time.sleep(0.5)
    # In der Konsole bricht ⌘C nichts ab, und ⌘T öffnet einen Tab.
    type_keys(port, "alt+t")
    time.sleep(1)
    type_keys(port, "e c h o spc alt+c alt+v ret")
    shot("konsole")
    # Mit der Maus markiert, kopiert ⌘C auch dort. Groß liegt das Fenster immer an derselben Stelle.
    type_keys(port, "ctrl+up")
    time.sleep(0.7)
    mouse.drag((14, 63), (40, 63), (57, 63))
    shot("markiert")
    type_keys(port, "alt+c e c h o spc alt+v ret")
    shot("kopiert")
    # Die Kürzelseite zeigt jetzt die Tasten von macOS.
    type_keys(port, "e i n s t e l l u n g e n spc m s slash s e t t i n g s shift+dot k e z b o a r d slash s h o r t c u t s ret")
    time.sleep(1.5)
    type_keys(port, "ctrl+up")
    shot("tasten")


def pause_between_writes(port, disk):
    """Hält die VM an. Schreibt gerade jemand etwas Neues, ist sein Platz schon belegt, aber noch nicht eingetragen, oder er steht erst in
    einer der beiden Dateitabellen. Das darf nach einem Stromausfall übrig bleiben, aber nicht auf Dauer: Es bekommt kurz Zeit, fertig zu
    werden. Jeder andere Schaden zählt sofort."""
    for _ in range(10):
        qmp(port, ("stop", {}))
        try:
            fat32.read(disk)
            return
        except (fat32.Lost, fat32.Behind):
            qmp(port, ("cont", {}))
            time.sleep(0.3)
        except (ValueError, OSError):
            return
    qmp(port, ("stop", {}))


def full_speed(vm):
    """Windows drosselt Programme ohne Fenster, dann dauert alles anderthalbmal so lange. Eine Test-VM nimmt sich davon aus."""
    if os.name == "nt":
        import ctypes
        # PROCESS_POWER_THROTTLING_STATE: Tempo und genaue Zeitgeber selbst bestimmen (1 | 4), beides ungedrosselt (0)
        state = (ctypes.c_ulong * 3)(1, 1 | 4, 0)
        ctypes.windll.kernel32.SetProcessInformation(ctypes.c_void_p(int(vm._handle)), 4, state, ctypes.sizeof(state))


def run_test(boot, name, broken_sector):
    folder = BUILD / "test" / name
    path = folder.relative_to(ROOT).as_posix()
    log = folder / "serial.log"
    folder.mkdir(parents=True, exist_ok=True)
    log.unlink(missing_ok=True)
    shared = disk = f"build/test/{'c32' if name.endswith('-32') else 'c'}.img"
    if own_disk := name in CHECKED:
        disk = f"{path}/c.img"
        shutil.copyfile(ROOT / shared, ROOT / disk)
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    with socket.socket() as probe, socket.socket() as other:
        probe.bind(("127.0.0.1", 0))
        other.bind(("127.0.0.1", 0))
        viewer, viewer2 = probe.getsockname()[1], other.getsockname()[1]
    net = None
    hardware = name.removesuffix("-1") if name.removesuffix("-1") in HALVED else name
    if hardware in CARDS or name == "agenten" or name.startswith(("freigaben", "verbinden")):
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
            probe.bind(("127.0.0.1", 0))
            net = Net(probe.getsockname()[1], lossy=True, card=CARDS.get(hardware, CARDS["netz"]))
    vm = subprocess.Popen(
        command(boot, folder, *(net.options() if net else []), *(HIDDEN_3D if name == "karte-3d" else [] if VISIBLE else ["-display", "none"]), "-serial", f"file:{path}/serial.log",
                "-fw_cfg", f"name=opt/os/test,string={'normal-1' if name == 'normal' or name != hardware else 'normal-2' if name in HALVED else name if name == 'laufzeiten-32' else name.removesuffix('-32').removesuffix('-kerne') if CRASH in TESTS[name] or name in CPUS or name in ('zeitgenau', 'zeitgenau-2', 'ps2maus', 'ps2maus-2', 'kerne', 'leiste', 'leiste-2', 'entsperren', 'fenster', 'fenster-2', 'fein', 'fein-2', 'erkennen', 'erkennen-1', 'vorlage', 'vorlage-1', 'fruehtippen', 'fruehtippen-1', 'normal-2', 'tastatur', 'tastatur-1') else 'normal'}",
                "-qmp", f"tcp:127.0.0.1:{port},server=on,wait=off",
                *(disk_options(disk, broken_sector if name.startswith("datentraeger") else None, own_disk)
                  if name in WITH_DISK else []),
                *(second_disk("build/test/d.img") if name.startswith(("datentraeger", "windows")) else []),
                *(["-cpu", CPUS[name]] if name in CPUS else []),
                *(["-smp", str(CORES)] if name.endswith("kerne") else []),
                *(["-icount", "shift=3,sleep=off"] if name.startswith("zeitgenau") else []),
                *(["-machine", "vmport=off"] if name.startswith("ps2maus") else []),
                *(["-action", "reboot=reset"] if name in ("ausschalten", "neustart") else []),
                *(display(folder, 1920, 1200, 295) if name in ("fein", "fein-2") else []),
                *(["-vnc", f"127.0.0.1:{viewer - 5900}", *second_screen(viewer2)] if name == "grafikkarte" else []),
                *(display(folder, 1280, 800, card=True) if name == "grafikkarte" else []),
                *(display(folder, 1280, 800, card=True, three=True) if name == "karte-3d" else []),
                *(["-vga", "none", "-device", "virtio-gpu-pci"] if hardware == "karte-allein" else []),
                *(["-device", "qemu-xhci"] if name.startswith("erkennen") else []),
                *(sound_card(f"wav,path={path}/ton.wav") if name.startswith("ton") else []),
                *(sound_card("none") if name.startswith("zufall") else []),
                *(USB if hardware == "usb" else []), cd="build/test/nyuos.iso" if hardware == "usb" else None,
                # Vom USB-Stick liegt das ganze Laufwerk C: im Arbeitsspeicher, dort zählt jedes mitgelieferte Programm mit.
                memory="3G" if hardware == "3-gb-speicher" else "384M" if hardware == "usb" else "256M"), cwd=ROOT)
    full_speed(vm)
    started, text, wrong = time.time(), "", ""
    try:
        while time.time() - started < TIMEOUT and vm.poll() is None:
            text = log.read_text("utf-8", "replace") if log.exists() else ""
            if any(end in text for end in (OK, END, "Startfehler")):
                break
            if name.startswith("fruehtippen") and text and "Maus:" not in text:
                burst(port)
            else:
                time.sleep(0.2)
        if name in KEYS and OK in text:
            type_keys(port, KEYS[name])
            if name in AFTER_ANSWER:
                answer, keys = AFTER_ANSWER[name]
                deadline = time.time() + 5
                while answer not in log.read_text("utf-8", "replace") and time.time() < deadline:
                    time.sleep(0.05)
                type_keys(port, keys)
            deadline = time.time() + 5
            while not all(part in text for part in TESTS[name]) and time.time() < deadline:
                time.sleep(0.2)
                text = log.read_text("utf-8", "replace")
        if set(WINDOW) <= set(TESTS[name]) and OK in text:
            def wait(pattern):
                limit = time.time() + 5
                while not re.search(pattern, current := log.read_text("utf-8", "replace")) and time.time() < limit:
                    time.sleep(0.05)
                return current
            use_window(port, name not in ("fenster", "fein", "karte-allein"), wait, path)
            if name == "usb":
                mouse = Mouse(port, True, (0, 0))
                open_devices(port, mouse, f"{path}/geraete.png")
                for number in range(4):
                    mouse.wheel(560, 500)
                time.sleep(0.5)
                screenshot(port, f"{path}/geraete-unten.png")
                for number in range(4):
                    mouse.wheel_up(560, 500)
                mouse.drag(DEVICE_MOUSE)
                time.sleep(0.5)
                mouse.drag(DEVICE_MOUSE_OFF)
                time.sleep(1.2)
                screenshot(port, f"{path}/maus-frage.png")
                mouse.drag(CHANGE_YES)
                time.sleep(1.5)
                # Ausgeschaltet darf sie nichts mehr wählen, auch nicht den Bereich „Dienste“.
                sides = []
                for picture in ("maus-aus.ppm", "maus-danach.ppm"):
                    screenshot(port, f"{path}/{picture}")
                    # Nur die Leiste links im Admin Center, woanders laufen Uhr und Schreibmarke.
                    pixels = (ROOT / path / picture).read_bytes()[-1280 * 800 * 3:]
                    sides.append([pixels[3 * (1280 * y + 165):3 * (1280 * y + 390)] for y in range(70, 690)])
                    mouse.drag((268, 164))
                    time.sleep(1)
                if sides[0] != sides[1]:
                    wrong = "\nDie ausgeschaltete Maus bewegt noch etwas"
                screenshot(port, f"{path}/maus-aus.png")
                text = log.read_text("utf-8", "replace")
                if not re.search("Gerät .*: ausgeschaltet", text):
                    wrong = "\nDie Maus lässt sich nicht ausschalten"
            if name == "fein":
                type_keys(port, "f e n s t e r spc p r u e f e n ret")
                wait("Fenster geprüft|Fehler in Zeile")
            text = log.read_text("utf-8", "replace")
        if name == "grafikkarte" and OK in text:
            for size in ((1500, 900), (1111, 777), (1920, 1080)):
                resize_screen(viewer, *size)
                screenshot(port, f"{path}/{size[0]}.png")
                if png_size(f"{path}/{size[0]}.png") != size:
                    wrong = f"\nFalsche Größe: {png_size(f'{path}/{size[0]}.png')} statt {size}"
            # Ein zweiter Bildschirm kommt dazu und wird größer, der erste bleibt, wie er ist.
            for size in ((1024, 768), (1600, 900)):
                resize_screen(viewer2, *size)
                screenshot(port, f"{path}/zweiter.ppm", 1)
                screenshot(port, f"{path}/erster.png")
                _, sizes, _, pixels = Path(f"{path}/zweiter.ppm").read_bytes().split(b"\n", 3)
                if tuple(map(int, sizes.split())) != size or png_size(f"{path}/erster.png") != (1920, 1080):
                    wrong = f"\nFalsche Größe am zweiten Bildschirm: {sizes} statt {size}"
                # Bis in die letzte Ecke ist der helle Hintergrund zu sehen.
                if min(pixels[-3:]) < 100 or len(set(pixels[::999])) < 8:
                    wrong = "\nDer zweite Bildschirm zeigt den Hintergrund nicht."
        if name in CARDS and OK in text:
            def wait(pattern, seconds=15):
                limit = time.time() + seconds
                while not re.search(pattern, log.read_text("utf-8", "replace")) and time.time() < limit and vm.poll() is None:
                    time.sleep(0.05)
                return time.time() < limit
            use_network(port, net, wait, path)
            text = log.read_text("utf-8", "replace")
        if name == "layouts" and OK in text:
            change_layout(port, path)
            text = log.read_text("utf-8", "replace")
        if name == "erkennen" and OK in text:
            detect_layout(port, path)
            text = log.read_text("utf-8", "replace")
        if name == "kuerzel" and OK in text:
            change_shortcuts(port, path)
            text = log.read_text("utf-8", "replace")
        if name == "vorlage" and OK in text:
            use_template(port, path)
            text = log.read_text("utf-8", "replace")
        if name in ("ausschalten", "neustart") and OK in text:
            type_keys(port, "s t a r t spc f e n s t e r ret")
            limit = time.time() + 10
            while "Fenster offen" not in log.read_text("utf-8", "replace") and time.time() < limit:
                time.sleep(0.1)
            if name == "ausschalten":
                # Die Taste am Gehäuse öffnet das Startmenü, dort ist das Ausschalten schon gewählt.
                qmp(port, ("system_powerdown", {}))
                time.sleep(1.5)
                type_keys(port, "ret")
            else:
                type_keys(port, "alt+tab " + " ".join(name) + " ret")
            while vm.poll() is None and text.count("Bildschirm:") < 2 and time.time() < limit + 10:
                time.sleep(0.1)
                text = log.read_text("utf-8", "replace")
            text = log.read_text("utf-8", "replace")
        if END in text:
            # Danach muss Ruhe sein, sonst läuft trotz des Fehlers noch etwas.
            time.sleep(0.5)
            text = log.read_text("utf-8", "replace")
        # Ein unbehandelter Fehler startet den PC neu, QEMU beendet sich dann.
        alive = vm.poll() is None
        if name == "ausschalten":
            alive = not alive and text.count("Bildschirm:") == 1
        elif name == "neustart":
            alive = alive and text.count("Bildschirm:") == 2
        elif alive:
            # Zeigt die Karte ein Bild aus ihrem eigenen Speicher, macht QEMU davon keine Aufnahme. Der Test holt es selbst und vergleicht es.
            if name != "karte-3d":
                screenshot(port, f"{path}/screen.png")
            if own_disk and OK in text:
                pause_between_writes(port, ROOT / disk)
    finally:
        vm.kill()
        vm.wait()
        if net:
            net.close()
    if name.startswith("ton") and OK in text and (missing := check_sound(ROOT / path / "ton.wav")):
        wrong = f"\nFalscher Ton: {missing}"
    if name == "agenten":
        # Was ein Agent nicht darf, verlässt den PC nicht einmal als Frage nach dem Namen.
        for protocol, place, to_port in {*net.seen}:
            if (protocol, to_port) != (17, 67) and (to_port != 53 or place not in (gegennetz.ROUTER, gegennetz.ROUTER6)) and (place, to_port) not in ((gegennetz.SERVER, 80), (gegennetz.SERVER6, 80)):
                net.wrong.append(f"Vom Agenten nach draußen: {place}:{to_port}")
        if strange := {asked for asked in net.names if asked != "server.test" and not asked.startswith("ptbtime")}:
            net.wrong.append(f"Vom Agenten gefragt: {strange}")
    if net and net.wrong:
        text += "\nAuf der Leitung: " + "\n".join(net.wrong[:9]) + f"\nNach einer Adresse gefragt: {', '.join(net.leased)}"
    text += wrong
    # Die VM wurde hart beendet. Trotzdem muss der Datenträger in Ordnung sein.
    if own_disk and OK in text:
        try:
            content = fat32.read(ROOT / disk)
            if name.startswith("windows") and not content.get("Benutzer/Nutzer/geprüft.txt", b"").endswith(b"bleibt\n"):
                raise ValueError("Geschriebenes fehlt")
            if name == "layouts" and content.get("Windows/Tastaturen.txt") != b"NyuOS Tastaturen 1\r\n00000000 00000409\r\nauch 00000407\r\n":
                raise ValueError(f"Layouts nicht gespeichert: {content.get('Windows/Tastaturen.txt')}")
            if name == "kuerzel":
                lines = content.get("Windows/Kuerzel.txt", b"").decode("utf-8").split("\r\n")
                if lines != ["NyuOS Tastenkürzel 1", "000003e8 0145 4", "000003e8 0153 1", "000003e8 014a >C:\\Programme\\pruefung.exe", "000003e8 164e -", "000003e8 1076 34", ""]:
                    raise ValueError(f"Tastenkürzel nicht gespeichert: {lines}")
                if content.get("Benutzer/Nutzer/kurz") != {} or any(name.startswith("Benutzer/Nutzer/Neuer Ordner") for name in content):
                    raise ValueError("F7 legt in „Dateien“ keinen Ordner an, oder das alte Kürzel tut es noch")
                if not any(name.startswith("Benutzer/Nutzer/kurz ") for name in content):
                    raise ValueError("Umschalt+F10 öffnet in „Dateien“ kein Menü, oder „Kopieren“ darin tut nichts")
            if name == "vorlage":
                if content.get("Windows/Kuerzel.txt") != "NyuOS Tastenkürzel 1\r\n000003e8 vorlage 1\r\n".encode():
                    raise ValueError(f"Vorlage nicht gespeichert: {content.get('Windows/Kuerzel.txt')}")
                if content.get("Benutzer/Nutzer/mac") != {} or content.get("Benutzer/Nutzer/mac2") != {}:
                    raise ValueError("⌘C und ⌘V kopieren in „Dateien“ nicht")
            if name == "erkennen" and content.get("Windows/Tastaturen.txt") != b"NyuOS Tastaturen 1\r\n00000000 00000409\r\n00010627 00000407\r\n":
                raise ValueError(f"Erkanntes Layout nicht gespeichert: {content.get('Windows/Tastaturen.txt')}")
            program = hashlib.sha256(content["Programme/pruefung.exe"]).hexdigest()
            if name in CARDS and f"\nja {program} C:\\Programme\\pruefung.exe\n".encode() not in content.get("Windows/Firewall.txt", b""):
                raise ValueError(f"Regel fehlt: {content.get('Windows/Firewall.txt')}")
            if name in CARDS and f"herein-ja:3 {program} C:\\Programme\\pruefung.exe\n".encode() not in content["Windows/Firewall.txt"]:
                raise ValueError(f"Regel für Verbindungen von außen fehlt: {content['Windows/Firewall.txt']}")
            if name in CARDS and content.get("Windows/Netze.txt") != f"NyuOS Netze 1\nöffentlich {gegennetz.MAC.hex()} {gegennetz.NAME}\n".encode():
                raise ValueError(f"Art des Netzes nicht gespeichert: {content.get('Windows/Netze.txt')}")
            history = b"".join(data for file, data in content.items() if file.startswith("Windows/Netzverlauf."))
            if name in CARDS and not all(part in history for part in (b"C:\\Programme\\pruefung.exe", b"server.test")):
                raise ValueError(f"Netzwerkverlauf fehlt: {history[:300]}")
            if name in CARDS and b"Zeitzone Pacific/Honolulu\nAbgleich ja\nServer ptbtime1" not in content.get("Windows/Uhr.txt", b""):
                raise ValueError(f"Zeitzone nicht gespeichert: {content.get('Windows/Uhr.txt')}")
            # Das muss den nächsten Start überstehen, sonst könnte dann wieder jeder die Uhr stellen.
            if name in CARDS and (re.search(rb"\nGesichert 1\d{17}\nUnterschrift ja\n", content["Windows/Uhr.txt"]) is None) == bool(net.secured):
                raise ValueError(f"Gesicherte Zeit falsch gespeichert: {content['Windows/Uhr.txt']}")
        except (ValueError, OSError) as error:
            alive, text = False, f"{text}\nDatenträger beschädigt: {error}"
        else:
            (ROOT / disk).unlink()
    clock = re.search(r"Uhrzeit: (.+), UTC([+-]\d+)", text)
    if name == "zeitgenau":
        late = re.search(r"höchstens (\d+) us zu spät", text)
        on_time = bool(late) and int(late[1]) <= 50
    elif name == "zeitgenau-2":
        on_time = True  # Die Uhr prüft der erste Teil.
    elif clock:
        shown = datetime.strptime(clock[1], "%d.%m.%Y %H:%M:%S").replace(tzinfo=timezone(timedelta(hours=int(clock[2]))))
        # Muss in den Zeitraum des Tests fallen, die Hardware-Uhr kennt nur ganze Sekunden.
        # Im Netztest kann der Zeitabgleich schon vorher durch sein, dessen Server gehen genau um `net.ahead` vor.
        on_time = any(started - 2 <= shown.timestamp() - ahead <= time.time() + 1 for ahead in ((0, net.ahead) if net else (0,)))
    else:
        on_time = CRASH in TESTS[name]
    passed = alive and on_time and not wrong and not (net and net.wrong) and all(part in text for part in TESTS[name]) \
        and (CRASH in TESTS[name]) == (CRASH in text) \
        and (END not in text or text.rstrip().endswith(END))
    if not any(end in text for end in (OK, END, "Startfehler")):
        text += "\nZeit abgelaufen" if alive else "\nQEMU hat sich selbst beendet"
    return name, passed, time.time() - started, text


def endless(library):
    """Funktionen, die nur auf sich selbst springen. Der Übersetzer erkennt manche Rechnung als Aufruf von `ceilf`, auch in `ceilf` selbst."""
    number = lambda kind, at: struct.unpack_from("<" + kind, library, at)[0]
    head = number("I", 60) + 24
    first = head + number("H", head - 4)
    sections = [struct.unpack_from("<III", library, first + 40 * i + 12) for i in range(number("H", head - 18))]
    place = lambda at: next((at - start + file for start, size, file in sections if start <= at < start + size), None)
    exports = number("I", head + (112 if number("H", head) == 0x20b else 96))
    if not exports:
        return []
    names, functions, listed, numbers = struct.unpack_from("<IIII", library, place(exports) + 24)
    found = []
    for i in range(names):
        code = place(number("I", place(functions) + 4 * number("H", place(numbers) + 2 * i)))
        if code and (library[code:code + 2] == b"\xeb\xfe" or library[code:code + 5] == b"\xe9\xfb\xff\xff\xff"):
            name = place(number("I", place(listed) + 4 * i))
            found.append(library[name:library.index(0, name)].decode())
    return found


def test(names):
    boot, files = build(selftest=True)
    if stuck := {name: found for name, data in files.items() if name.endswith(".dll") and data[:2] == b"MZ" and not name.startswith("Test/kaputt/") and (found := endless(data))}:
        sys.exit(f"Diese Funktionen rufen nur sich selbst auf: {stuck}")
    (BUILD / "test").mkdir(parents=True, exist_ok=True)
    places = make_disk(BUILD / "test" / "c.img", files, selftest=True)
    make_second_disk(BUILD / "test" / "d.img")
    if any(name.endswith("-32") for name in names):
        make_disk(BUILD / "test" / "c32.img", files | NARROW, selftest=True)
    if {"usb", "usb-1"} & set(names):
        # Dieses Laufwerk liegt ganz im Arbeitsspeicher der VM. Die Programme für andere Tests nähmen dort nur Platz weg.
        make_disk(BUILD / "test" / "usb.img", {name: data for name, data in files.items() if not name.startswith(("Test/", "Programme/paket-fehlt", "Programme/paket-fassung"))}, selftest=True, samples=False)
        make_iso(BUILD / "test/nyuos.iso", boot, BUILD / "test/usb.img")
    broken_sector = places["Test/defekt.bin"] + 9
    # Deutlich unter der halben Zahl der Threads: Zwei davon teilen sich einen echten Kern, und auf dem Rechner läuft noch anderes.
    # Mit acht VMs auf acht echten Kernen brauchte jede fast doppelt so lange.
    # VMS: weniger zugleich, wenn der PC nebenher anderes rechnet. Sonst reißen Tests ihre Zeitgrenze nur deshalb.
    most = 1 if VISIBLE else int(os.environ.get("VMS") or max(4, (os.cpu_count() or 4) * 3 // 8))
    # Eine VM mit mehreren Kernen belegt auch hier so viele. Alle zusammen bekommen nie mehr, als es echte gibt.
    room = max(CORES, (os.cpu_count() or 8) // 2)
    waiting, results, change = list(names), {}, threading.Condition()

    def work():
        nonlocal room
        cost = lambda name: CORES if name.endswith("kerne") else 1
        while True:
            with change:
                while waiting and not any(cost(name) <= room for name in waiting):
                    change.wait()
                if not waiting:
                    return
                # Die breiten zuerst, sonst blieben sie übrig und liefen am Ende fast allein. Zwei davon ließen aber für andere nichts übrig.
                fits = [name for name in waiting if cost(name) <= room]
                name = next((name for name in fits if cost(name) > 1 and wide.acquire(blocking=False)), None) \
                    or next((name for name in fits if cost(name) == 1), None)
                if not name:
                    change.wait()
                    continue
                waiting.remove(name)
                room -= cost(name)
            try:
                results[name] = run_test(boot, name, broken_sector)
            finally:
                with change:
                    room += cost(name)
                    if cost(name) > 1:
                        wide.release()
                    change.notify_all()
    wide = threading.Semaphore(1)
    with ThreadPoolExecutor(most) as pool:
        for done in [pool.submit(work) for _ in range(most)]:
            done.result()
    results = [results[name] for name in names]
    for name, passed, seconds, text in results:
        print(f"{'OK    ' if passed else 'FEHLER'} {name} ({seconds:.1f} s)")
        if not passed:
            print(text)
    # Der Kernel muss bei jedem Start woanders liegen.
    bases = re.findall(r"Kernel ab ([0-9a-f]+)", "".join(text for *_, text in results))
    if len(set(bases)) < len(bases) - 1 or len(names) == len(TESTS) and len(bases) < 10:
        print(f"FEHLER Kernel-Adressen fehlen oder wiederholen sich: {bases}")
        return 1
    failed = sum(not passed for _, passed, _, _ in results)
    print(f"{len(results) - failed} von {len(results)} Tests bestanden")
    return 1 if failed else 0


if __name__ == "__main__":
    # Umgeleitet kann Python unter Windows sonst nicht alle Zeichen ausgeben.
    sys.stdout.reconfigure(encoding="utf-8")
    if os.name == "nt" and sys.stdout.isatty():
        # NyuOS schreibt sein Protokoll in UTF-8, das Terminal liest sonst eine alte Zeichentabelle und zeigt keine Umlaute.
        import atexit, ctypes
        console = ctypes.windll.kernel32
        atexit.register(console.SetConsoleOutputCP, console.GetConsoleOutputCP())
        console.SetConsoleOutputCP(65001)
    if "--test" in sys.argv:
        chosen = [name for name in sys.argv[1:] if name not in ("--test", "--zeigen")]
        if unknown := set(chosen) - TESTS.keys():
            sys.exit(f"Unbekannte Tests: {', '.join(unknown)}")
        sys.exit(test(chosen or TESTS))
    boot, files = build()
    BUILD.mkdir(exist_ok=True)
    if "--iso" in sys.argv:
        make_disk(BUILD / "live.img", files)
        make_iso(BUILD / "nyuos.iso", boot, BUILD / "live.img")
        (BUILD / "live.img").unlink()
        sys.exit(print(f"Fertig: {BUILD / 'nyuos.iso'}"))
    image, kept = BUILD / "c.img", {}
    listed = BUILD / "mitgeliefert.txt"
    if image.exists():
        try:
            kept = keep(fat32.read(image, spare=True), files, listed.read_text("utf-8").splitlines() if listed.exists() else None)
        except ValueError as error:
            # Was schon beiseiteliegt, bleibt auch.
            old = next(old for number in range(1, 1000) if not (old := BUILD / f"c-alt{number if number > 1 else ''}.img").exists())
            image.replace(old)
            print(f"Datenträger beschädigt ({error}), aufgehoben als {old.name}")
    make_disk(image, files | kept, room=32)
    listed.write_text("\n".join(files), "utf-8")
    # Mit `--laufwerk` hängt ein zweiter Datenträger daran. Was darauf liegt, bleibt.
    more = []
    if "--laufwerk" in sys.argv:
        if not (BUILD / "d.img").exists():
            make_second_disk(BUILD / "d.img", (524_288,))
        more = second_disk("build/d.img", keep=True)
    subprocess.run(command(boot, BUILD, *display(BUILD, 1920, 1080, card=True, screens=2 if "--zweiter-bildschirm" in sys.argv else 1), *disk_options("build/c.img"), *more, "-serial", "stdio",
                           "-cpu", MODERN, "-smp", str(VIEW_CORES), *FAST, *NETWORK, *speakers(), memory="4G"), cwd=ROOT, check=True)
