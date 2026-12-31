# SPDX-License-Identifier: GPL-2.0-or-later
"""Probelauf zum Zuschauen: startet NyuOS in einem sichtbaren Fenster, bedient es und macht Bilder.

  python probe.py "C:\\Programme\\npp\\notepad++.exe" "=Hallo" "~ctrl+f" "@bild.png"

Jede Angabe ist ein Schritt:
  TEXT       in die Eingabezeile tippen, mit Eingabetaste, und warten, bis nichts mehr kommt
             Der erste davon öffnet die Konsole über das Startmenü, sie muss dafür vorn bleiben.
  =TEXT      nur tippen (deutsche Belegung)
  ~TASTEN    Tasten nach ihrer Lage auf einer US-Tastatur, zum Beispiel ~alt+f4 oder ~ret
  !X,Y  %X,Y Klick und Doppelklick, Bildschirm sonst 1280 x 800
  !X,Y*N     N schnelle Klicks, danach geht es sofort weiter
  ?X,Y       Rechtsklick
  >X,Y>X,Y   mit gedrückter Maustaste ziehen, auch über mehrere Stellen
  >X,Y>X,Y!  dasselbe, aber die Taste bleibt unten, und . lässt sie los
  <X,Y<X,Y   Maus ohne Taste bewegen, auch über mehrere Stellen
  &DX,DY     Maus um so viele Punkte weiter, auch auf den zweiten Bildschirm. Mit ! dahinter klickt sie dort.
  @DATEI     Bildschirmfoto als PNG
  +SEKUNDEN  warten
  ^BxH       der Bildschirm bekommt eine andere Größe, nur mit --karte
  ^^BxH      dasselbe für den zweiten Bildschirm. Beim ersten Mal wird er damit angeschlossen.
  @@DATEI    Bildschirmfoto des zweiten
  offen      am Ende offen lassen, bis jemand das Fenster schließt

--unsichtbar startet ohne Fenster, --langsam ohne Hilfe der echten CPU wie in den Tests.
--netz steckt eine Netzwerkkarte ein, die VM kommt damit ins Internet und erreicht diesen Rechner unter 10.0.2.2.
--ton nimmt auf, was die Tonkarte bekommt, und legt es in build/probe/ton.wav.
--karte nimmt die Grafikkarte der VM mit eigenem Treiber statt nur ihren Bildspeicher.
--bildschirm=1024x768 meldet einen anderen Bildschirm, --bildschirm=3840x2160x600 auch seine Breite in mm. Das Laufwerk ist jedes Mal neu."""
import os, subprocess, sys, time
from pathlib import Path

import run

PORT = int(os.environ.get("PROBE_PORT", 45460))  # und die zwei danach
KEYS = {"+": "bracket_right", "*": "shift+bracket_right", '"': "shift+2", "/": "shift+7", "_": "shift+slash",
        ",": "comma", "=": "shift+0", "(": "shift+8", ")": "shift+9", ";": "shift+comma", "!": "shift+1",
        "?": "shift+minus", " ": "spc", "-": "slash", ".": "dot", ":": "shift+dot", "\\": "alt_r+minus",
        "{": "alt_r+7", "[": "alt_r+8", "]": "alt_r+9", "}": "alt_r+0", "@": "alt_r+q", "<": "less", ">": "shift+less",
        "|": "alt_r+less", "~": "alt_r+bracket_right", "#": "backslash", "'": "shift+backslash", "&": "shift+6",
        "%": "shift+5", "$": "shift+4", "ä": "apostrophe", "ö": "semicolon", "ü": "bracket_left", "ß": "minus",
        "Ä": "shift+apostrophe", "Ö": "shift+semicolon", "Ü": "shift+bracket_left",
        "z": "y", "y": "z", "Z": "shift+y", "Y": "shift+z", "\n": "ret"}


def keys(text):
    return " ".join(KEYS.get(c, "shift+" + c.lower() if c.isupper() else c) for c in text)


def main(steps):
    hidden, slow = "--unsichtbar" in steps, "--langsam" in steps
    screen = next((step.split("=")[1] for step in steps if step.startswith("--bildschirm=")), "1280x800")
    screen = tuple(map(int, screen.split("x")))
    steps = [step for step in steps if not step.startswith(("--unsichtbar", "--langsam", "--bildschirm=", "--konten=", "--karte", "--netz", "--ton", "--laufwerk", "--einrichten"))]
    folder = run.BUILD / "probe"
    folder.mkdir(parents=True, exist_ok=True)
    accounts = next((step.split("=")[1] for step in sys.argv if step.startswith("--konten=")), None)
    boot, files = run.build()
    if "--einrichten" not in sys.argv:
        files["Windows/Einrichtung.txt"] = b"fertig"
    if accounts:
        files["Windows/Konten.txt"] = Path(accounts).read_bytes()
    run.make_disk(folder / "c.img", files)
    if "--laufwerk" in sys.argv:
        run.make_second_disk(folder / "d.img", (200_000, 40_000))
    log = folder / "log.txt"
    log.unlink(missing_ok=True)
    vm = subprocess.Popen(run.command(
        boot, folder, *run.disk_options("build/probe/c.img"), *(run.second_disk("build/probe/d.img") if "--laufwerk" in sys.argv else []), "-serial", "file:build/probe/log.txt", "-cpu", run.MODERN, "-smp", str(1 if slow else run.VIEW_CORES),
        *(["-accel", "tcg"] if slow else run.FAST), *(run.NETWORK if "--netz" in sys.argv else []), *(run.sound_card("wav,path=build/probe/ton.wav") if "--ton" in sys.argv else []),
        *(["-display", "none"] if hidden else []),
        *(["-vnc", f"127.0.0.1:{PORT + 1 - 5900}", *run.second_screen(PORT + 2),
           # Mit dieser Maus geht es auf den zweiten Bildschirm, die andere meldet Stellen auf dem ersten.
           "-device", "qemu-xhci", "-device", "usb-mouse"] if "--karte" in sys.argv else []),
        *run.display(folder, *screen, card="--karte" in sys.argv), "-qmp", f"tcp:127.0.0.1:{PORT},server=on,wait=off", memory="4G"),
        cwd=run.ROOT)

    def text():
        return log.read_text("utf-8", "replace") if log.exists() else ""
    try:
        limit = time.time() + 60
        while "Grundsystem: OK" not in text():
            if vm.poll() is not None or time.time() > limit:
                sys.exit(text() + "\nNyuOS ist nicht gestartet")
            time.sleep(0.2)
        time.sleep(0.5)
        begin = len(text())
        console = False
        for step in steps:
            if not console and step != "offen" and step[0] not in "@!%?<>=~+^&.":
                # Der erste Befehl öffnet die Konsole über das Startmenü.
                run.type_keys(PORT, "meta_l down ret")
                time.sleep(0.5)
                console = True
            if step == "offen":
                vm.wait()
            elif step[0] == "+":
                time.sleep(float(step[1:]))
            elif step.startswith("^^"):
                run.resize_screen(PORT + 2, *map(int, step[2:].split("x")))
            elif step.startswith("@@"):
                run.screenshot(PORT, str(Path(step[2:]).resolve()), 1)
            elif step[0] == "^":
                screen = tuple(map(int, step[1:].split("x")))
                run.resize_screen(PORT + 1, *screen)
            elif step[0] == "@":
                run.screenshot(PORT, str(Path(step[1:]).resolve()))
            elif step[0] in "!%?":
                mouse = run.Mouse(PORT, False, (0, 0), screen)
                place, _, count = step[1:].partition("*")
                mouse.move(*map(int, place.split(",")))
                name = "right" if step[0] == "?" else "left"
                for _ in range(int(count or (2 if step[0] == "%" else 1))):
                    mouse.button(True, name)
                    mouse.button(False, name)
                    time.sleep(0.1 if count else 0)
                time.sleep(0 if count else 0.8)
            elif step[0] == "&":
                mouse = run.Mouse(PORT, False, (0, 0), screen)
                mouse.slide(*map(int, step[1:].rstrip("!").split(",")))
                if step.endswith("!"):
                    mouse.button(True)
                    mouse.button(False)
                time.sleep(0.8)
            elif step == ".":
                run.Mouse(PORT, False, (0, 0), screen).button(False)
                time.sleep(0.8)
            elif step[0] in "<>":
                mouse = run.Mouse(PORT, False, (0, 0), screen)
                places = [tuple(map(int, place.split(","))) for place in step[1:].rstrip("!").split(step[0])]
                # Kleine Schritte wie bei einer echten Maus
                way = [places[0]]
                for (ax, ay), (bx, by) in zip(places, places[1:]):
                    way += [(ax + (bx - ax) * i // 20, ay + (by - ay) * i // 20) for i in range(1, 21)]
                if step[0] == ">":
                    mouse.drag(*way, hold=step.endswith("!"))
                else:
                    for place in way:
                        mouse.move(*place)
                time.sleep(0.8)
            elif step[0] in "=~":
                run.type_keys(PORT, keys(step[1:]) if step[0] == "=" else step[1:])
                time.sleep(1)
            else:
                run.type_keys(PORT, keys(step + "\n"))
                size, last, limit = len(text()), time.time(), time.time() + 25
                while time.time() < limit and time.time() - last < 2.5:
                    time.sleep(0.2)
                    if len(text()) != size:
                        size, last = len(text()), time.time()
        print(text()[begin:][-6000:])
    finally:
        vm.terminate()
        vm.wait()


if __name__ == "__main__":
    sys.stdout.reconfigure(errors="replace")
    main(sys.argv[1:] or ["offen"])
