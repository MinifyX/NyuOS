# SPDX-License-Identifier: GPL-2.0-or-later
"""Misst, wie flüssig NyuOS ist: ein Fenster zwei Sekunden lang schnell hin und her ziehen und Menüs öffnen.

  python messen.py                       1280 x 800 und 1920 x 1080, je drei Läufe, Median
  python messen.py 1920x1080 --laeufe=5
  python messen.py --beschleuniger=tcg   ohne Hilfe der CPU, wie in den Tests
  python messen.py --leiste=0x4000       mit dieser Taskleiste (hier Glas, siehe nt::option::BAR_*), gezogen wird das Fenster über ihr
  python messen.py --karte=3d            mit einer Karte, die 3D kann (egl-headless), --karte=zusammen lässt sie auch die Fenster zusammensetzen
  python messen.py --bilder=vorher       zusätzlich Aufnahmen in build/messen/vorher, immer mit derselben Uhrzeit
  python messen.py --bilder=nachher --vergleich=vorher   und Punkt für Punkt vergleichen

Die Zeiten kommen aus dem Kernel (`desktop/timing.rs`): vom Interrupt der Maus, bis das Ergebnis im Bildspeicher steht.
Was danach das Fenster von QEMU braucht, ist nicht dabei. Mit Rückschritten endet das Programm mit 1."""
import json, re, shutil, socket, statistics, subprocess, sys, time

import probe
import run

PORT = 45874
# Höchstens so viele Millisekunden, sonst gilt es als Rückschritt: Zeit von Bild zu Bild, Verzögerung, bis das Menü steht
LIMITS = {"Bild zu Bild": 17.0, "Verzögerung": 17.0, "Menü": 33.0, "Startmenü": 33.0}
STEP = 0.008  # Eine gewöhnliche USB-Maus meldet sich 125-mal je Sekunde.


class Machine:
    """Offene Verbindung zur VM. `run.qmp` baut sie jedes Mal neu auf, dafür sind zwei Sekunden Schütteln zu kurz."""

    def __init__(self, screen):
        self.socket = socket.create_connection(("127.0.0.1", PORT), 5)
        self.stream, self.screen = self.socket.makefile("rw", encoding="utf-8"), screen
        self.stream.readline()
        self.call("qmp_capabilities")

    def call(self, name, **arguments):
        self.stream.write(json.dumps({"execute": name, "arguments": arguments}) + "\n")
        self.stream.flush()
        while "return" not in (answer := json.loads(self.stream.readline())):
            if "error" in answer:
                raise RuntimeError(answer["error"])

    def move(self, x, y):
        places = (x * 32767 // (self.screen[0] - 1), y * 32767 // (self.screen[1] - 1))
        self.call("input-send-event", events=run.Mouse.axes("abs", places))

    def button(self, down):
        self.call("input-send-event", events=[{"type": "btn", "data": {"down": down, "button": "left"}}])

    def keys(self, combinations):
        for combination in combinations.split():
            keys = [{"type": "qcode", "data": key} for key in combination.split("+")]
            self.call("send-key", **{"hold-time": 20, "keys": keys})
            time.sleep(0.06)

    def click(self):
        self.button(True)
        time.sleep(0.05)
        self.button(False)

    def shake(self, start, reach, seconds=2.0):
        """Greift bei `start` zu und fährt schnell hin und her, eine Richtung dauert 200 ms."""
        self.move(*start)
        time.sleep(0.15)
        self.button(True)
        time.sleep(0.15)
        begin = time.perf_counter()
        count = int(seconds / STEP)
        for i in range(1, count + 1):
            place = abs((i * STEP / 0.2 + 1) % 2 - 1)
            self.move(start[0] + int(reach[0] * place), start[1] + int(reach[1] * place))
            time.sleep(max(0.0, begin + i * STEP - time.perf_counter()))
        self.move(*start)
        time.sleep(0.2)
        self.button(False)


def frames(text):
    """Alle Bilder als Zahlen: 4 Zeitpunkte, Fläche, wird gezogen, Menü, Zeit je Abschnitt"""
    return [tuple(map(int, line.split()[1:])) for line in re.findall(r"^BILD .*$", text, re.M)]


def measure(boot, disk, screen, accelerator, pictures=None, earlier=None, bar=None, card=None):
    name = f"messen/{screen[0]}x{screen[1]}"
    folder = run.BUILD / name
    folder.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(disk, folder / "c.img")
    log = folder / "log.txt"
    log.unlink(missing_ok=True)
    arguments = run.command(boot, folder, *run.disk_options(f"build/{name}/c.img"), "-serial", f"file:build/{name}/log.txt",
                            "-accel", accelerator, "-cpu", run.MODERN, *(run.HIDDEN_3D if card else ["-display", "none"]), *run.display(folder, *screen, card=bool(card), three=bool(card)),
                            "-qmp", f"tcp:127.0.0.1:{PORT},server=on,wait=off", memory="1G")
    # Einstellungen, die erst nach einem Neustart gelten
    settings = [("Taskleiste", "Aussehen", bar)] * (bar is not None) + [("Bildschirm", "Grafikkarte", 1)] * (card == "zusammen")
    if settings:
        arguments.remove("-no-reboot")
    # Immer dieselbe Uhrzeit, damit Aufnahmen vergleichbar sind.
    arguments[arguments.index("-rtc") + 1] = "base=2026-12-24T12:00:01"
    vm = subprocess.Popen(arguments, cwd=run.ROOT, stderr=(folder / "qemu.txt").open("w"))

    def text():
        return log.read_text("utf-8", "replace") if log.exists() else ""

    def wait(ready, what, seconds=30):
        limit = time.time() + seconds
        while not ready(text()):
            if vm.poll() is not None or time.time() > limit:
                state = "läuft noch" if vm.poll() is None else f"endete mit {vm.poll()}"
                sys.exit(f"{text()[-3000:]}\n{what} kam nicht, QEMU {state}")
            time.sleep(0.05)

    def shot(label):
        if pictures:
            time.sleep(0.4)
            pictures.mkdir(parents=True, exist_ok=True)
            file = f"{screen[0]}x{screen[1]}-{label}.ppm"
            for _ in range(8):
                machine.call("screendump", filename=str(pictures / file))
                # Die Schreibmarke blinkt, einmal muss es aber genau passen.
                if not earlier or (pictures / file).read_bytes() == (earlier / file).read_bytes():
                    break
                time.sleep(0.17)

    def during(work):
        """Was der Kernel während `work` gemessen hat"""
        time.sleep(1.2)
        begin = len(text())
        work()
        # Die Schreibmarke blinkt und meldet sich auch dazwischen.
        ends = text().count("MESSUNG ENDE")
        wait(lambda now: now.count("MESSUNG ENDE") > ends, "Messung")
        time.sleep(0.6)
        return frames(text()[begin:])
    try:
        wait(lambda now: "Grundsystem: OK" in now, "Start")
        time.sleep(0.5)
        machine = Machine(screen)
        machine.keys("meta_l down ret")
        time.sleep(0.6)
        # Beim Start stehen dort gemessene Zeiten, die sind jedes Mal anders.
        if settings:
            for key, name_, value in settings:
                machine.keys(probe.keys(f"reg add HKCU\\Software\\NyuOS\\{key} /v {name_} /t REG_DWORD /d {value} /f\n"))
                time.sleep(1)
            # Beim Hochfahren holt der Kernel die Einstellungen zurück.
            machine.keys(probe.keys("neustart\n"))
            wait(lambda now: now.count("Grundsystem: OK") == 2, "Neustart", 60)
            time.sleep(3)
            machine.keys("meta_l down ret")
            time.sleep(1)
        machine.keys("c l s ret")
        # Drei Fenster hinter dem, das gezogen wird: Konsole, Einstellungen und dasselbe Programm noch einmal
        for program in ("einstellungen", "fenster"):
            machine.keys("s t a r t spc " + " ".join(program) + " ret")
            time.sleep(1.5)
            machine.keys("alt+tab")
            time.sleep(0.3)
        machine.keys("s t a r t spc f e n s t e r ret")
        wait(lambda now: now.count("Fenster offen") == 2, "fenster.exe")
        time.sleep(1)
        places = re.findall(r"Fenster offen: 644 x 424 bei (\d+), (\d+)", text())
        x, y = map(int, places[-1])
        machine.move(5, 5)
        shot("fenster")
        opened = {}
        for name, place in (("Startmenü", (40, screen[1] - 34)), ("Menü", (x + 30, y - 15))):
            machine.move(*place)
            opened[name] = []
            for number in range(5):
                found = [frame[6] / 1e6 for frame in during(machine.click) if frame[6]]
                opened[name].append(found[0] if found else float("inf"))
                if number == 0:
                    shot(name.lower().replace("ü", "ue"))
                machine.keys("esc" if name == "Startmenü" else "esc esc")
                time.sleep(0.4)
        # Weit genug, dass auch die anderen Fenster dahinter immer wieder auftauchen.
        start, reach = (x + 200, y - 47), (screen[0] // 4, screen[1] // 8)
        if bar is not None:
            low = (start[0], screen[1] - 250)
            for place, down in ((start, True), (low, False)):
                machine.move(*place)
                time.sleep(0.2)
                machine.button(down)
                time.sleep(0.2)
            start, reach = low, (screen[0] // 4, 60)
            time.sleep(1.5)  # Diese Bilder sollen fertig gemeldet sein, bevor es zählt.
        drag = during(lambda: machine.shake(start, reach))
        machine.move(5, 5)
        shot("gezogen")
    finally:
        vm.kill()
        vm.wait()
    drag = [frame for frame in drag if frame[5]]
    if len(drag) < 5:
        sys.exit("Das Fenster hat sich nicht bewegt")
    millis = lambda values: statistics.median(values) / 1e6
    late = [f[3] - f[0] for f in drag if f[0]]
    gaps = [b[3] - a[3] for a, b in zip(drag, drag[1:])]
    result = {
        "Bild zu Bild": millis(gaps),
        "  95 von 100 darunter": sorted(gaps)[len(gaps) * 95 // 100] / 1e6,
        "Verzögerung": millis(late),
        "  95 von 100 darunter ": sorted(late)[len(late) * 95 // 100] / 1e6,
        "Rechnen je Bild": millis([f[3] - f[1] for f in drag]),
        "Tausend Punkte je Bild": statistics.median(f[4] for f in drag) / 1e3,
    }
    names = re.search(r"^MESSUNG (hinter.*)$", text(), re.M)[1].split()
    for at, name in enumerate(names):
        result[f"  davon {name}"] = millis([f[7 + at] for f in drag])
    result |= {name: statistics.median(times) for name, times in opened.items()}
    return result


def compare(old, new):
    """Zahl der Punkte, die sich zwischen gleichnamigen Aufnahmen unterscheiden"""
    differences = 0
    for file in sorted(new.glob("*.ppm")):
        a, b = ((folder / file.name).read_bytes() for folder in (old, new))
        count = -1 if len(a) != len(b) else sum(a[i:i + 3] != b[i:i + 3] for i in range(0, len(a), 3)) if a != b else 0
        print(f"{file.name}: {'andere Größe' if count < 0 else f'{count} Punkte anders'}")
        differences += abs(count)
    return differences


def main(arguments):
    options = dict(argument[2:].partition("=")[::2] for argument in arguments if argument.startswith("--"))
    screens = [tuple(map(int, a.split("x"))) for a in arguments if not a.startswith("--")] or [(1280, 800), (1920, 1080)]
    accelerator, count = options.get("beschleuniger", "whpx"), int(options.get("laeufe", 3))
    pictures = run.BUILD / "messen" / options["bilder"] if "bilder" in options else None
    earlier = run.BUILD / "messen" / options["vergleich"] if "vergleich" in options else None
    bar = int(options["leiste"], 0) if "leiste" in options else None
    card = options.get("karte")
    if card not in (None, "3d", "zusammen"):
        sys.exit("--karte=3d oder --karte=zusammen")
    boot, files = run.build(measure=True)
    (run.BUILD / "messen").mkdir(parents=True, exist_ok=True)
    disk = run.BUILD / "messen/c.img"
    run.make_disk(disk, files)
    slow = 0
    for screen in screens:
        all_runs = [measure(boot, disk, screen, accelerator, pictures, earlier, bar, card) for _ in range(count)]
        print(f"\n{screen[0]} x {screen[1]}, {accelerator}, Median aus {count} Läufen, in Millisekunden")
        for name in all_runs[0]:
            value = statistics.median(one[name] for one in all_runs)
            bad = not value <= LIMITS.get(name, float("inf"))
            slow += bad
            print(f"  {name:28}{value:9.2f}{'  zu langsam' if bad else ''}")
    if earlier:
        slow += compare(earlier, pictures)
    return 1 if slow else 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.exit(main(sys.argv[1:]))
