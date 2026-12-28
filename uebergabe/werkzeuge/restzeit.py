#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Prüft das Schätzverfahren für die Restzeit (PLAN.md, „Ladeanzeigen und Restzeit“) an echten Kopien.

restzeit.py ORDNER         misst in ORDNER, schreibt dort die Verläufe (*.json) und wertet sie aus
restzeit.py ORDNER --nur   wertet vorhandene Verläufe noch einmal aus
"""
import json, os, random, shutil, sys, time

MB = 1 << 20
SAVE = 64 * MB  # So viel Neues höchstens, bis geprüft wird, was wirklich auf dem Datenträger ist


def make(folder, sizes):
    os.makedirs(folder)
    block = os.urandom(4 * MB)
    for number, size in enumerate(sizes):
        with open(f"{folder}/{number:06}", "wb") as file:
            left = size
            while left > 0:
                start = random.randrange(MB)
                left -= file.write(block[start:start + min(left, 3 * MB)])


def copy(source, target, sizes, durable):
    """Verlauf: Zeit, fertige Dateien, fertige Bytes. `durable` zählt nur, was wirklich geschrieben ist."""
    os.makedirs(target)
    for name in os.listdir(source):
        with open(f"{source}/{name}", "rb") as file:
            os.posix_fadvise(file.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)
    start, done, saved, points, shown = time.monotonic(), 0, 0, [(0.0, 0, 0)], 0.0
    folder = os.open(target, os.O_RDONLY)
    for number in range(len(sizes)):
        with open(f"{source}/{number:06}", "rb") as read, open(f"{target}/{number:06}", "wb") as write:
            while part := read.read(MB):
                write.write(part)
                done += len(part)
                if durable and done - saved >= SAVE:
                    write.flush()
                    os.fdatasync(write.fileno())
                    saved = done
                    points.append((time.monotonic() - start, number, done))
                elif not durable and time.monotonic() - start - shown > .1:
                    shown = time.monotonic() - start
                    points.append((shown, number, done))
        if (durable and number % 200 == 199) or number == len(sizes) - 1:
            os.sync()
            saved = done
        if number % 200 == 199 or number == len(sizes) - 1:
            points.append((time.monotonic() - start, number + 1, done))
    os.close(folder)
    return points


class Average:
    """Bisher übliche Rechnung: Rest geteilt durch das bisherige Mittel"""
    def __init__(self, files, size, known=None): self.size = size
    def see(self, t, f, b): self.t, self.b = t, b
    def left(self): return self.t * (self.size - self.b) / self.b if self.b else None


class Model:
    """Zeit je Datei und Zeit je Byte getrennt, neuere Messungen zählen mehr, Start mit dem Wissen über das Gerät"""
    def __init__(self, files, size, known=None):
        self.files, self.size, self.last = files, size, (0, 0, 0)
        self.known = known or (.0005, 1 / (100 * MB))
        self.trust = .5 if known else .02  # Sekunden Erfahrung, so viel wiegt der Anfangswert
        self.ff = self.fb = self.bb = self.ft = self.bt = 0.0
        self.a, self.b = self.known
    def see(self, t, f, b):
        dt, df, db = t - self.last[0], f - self.last[1], b - self.last[2]
        if dt <= 0 or df + db == 0: return
        self.last = (t, f, b)
        keep, weight = .5 ** (dt / 8), 1 / dt
        self.ff, self.fb, self.bb = self.ff * keep + df * df * weight, self.fb * keep + df * db * weight, self.bb * keep + db * db * weight
        self.ft, self.bt = self.ft * keep + df, self.bt * keep + db
        a0, b0 = self.known
        pf, pb = self.trust / a0 ** 2, self.trust / b0 ** 2
        ff, bb, ft, bt = self.ff + pf, self.bb + pb, self.ft + pf * a0, self.bt + pb * b0
        det = ff * bb - self.fb ** 2
        a, b = (ft * bb - bt * self.fb) / det, (bt * ff - ft * self.fb) / det
        if a < 0: a, b = 0, bt / bb
        if b < 0: a, b = ft / ff, 0
        self.a, self.b = a, b
    def left(self): return self.a * (self.files - self.last[1]) + self.b * (self.size - self.last[2])


class Fixed:
    """Nur zum Vergleich: die im Nachhinein passenden festen Preise dieses Laufs. Beim Kopieren kennt sie niemand"""
    def __init__(self, points):
        steps = [(w[0] - q[0], w[1] - q[1], w[2] - q[2]) for q, w in zip(points, points[1:]) if w[0] > q[0]]
        ff, fb, bb = (sum(s[i] * s[j] / s[0] for s in steps) for i, j in ((1, 1), (1, 2), (2, 2)))
        self.end, self.files, self.size = points[-1]
        det = ff * bb - fb ** 2
        a, b = max(0, self.files * bb - self.size * fb) / det, max(0, self.size * ff - self.files * fb) / det
        scale = self.end / (a * self.files + b * self.size)
        self.a, self.b = a * scale, b * scale
    def see(self, t, f, b): self.last = f, b
    def left(self): return self.a * (self.files - self.last[0]) + self.b * (self.size - self.last[1])


def judge(points, make_model):
    """Mittlere Abweichung der Restzeit, gemessen an der wahren Gesamtdauer, und die Grenze, unter der 95 % bleiben, ab 3 % der Dauer"""
    end, errors, at = points[-1][0], [], 0
    model = make_model(points[-1][1], points[-1][2])
    for step in range(1, 1000):
        now = end * step / 1000
        while at < len(points) and points[at][0] <= now:
            model.see(*points[at]); at += 1
        if step < 30: continue
        left = model.left()
        if left is not None:
            seen = points[at - 1][0]
            errors.append(abs(max(0, left - (now - seen)) - (end - now)) / end)
    errors.sort()
    return sum(errors) / len(errors), errors[int(len(errors) * .95)]


def fit(points):
    model = Model(points[-1][1], points[-1][2])
    for point in points: model.see(*point)
    return model.a, model.b


def main():
    base = sys.argv[1]
    random.seed(7)
    small = [random.randrange(2_000, 40_000) for _ in range(30000)]
    big = [1500 * MB, 1500 * MB]
    loads = {"viele kleine": small, "zwei große": big, "klein, dann groß": small + big, "groß, dann klein": big + small}
    # Gegenprobe: An diesen beiden wurde beim Verbessern nichts eingestellt
    mixed = small[:15000] + [random.randrange(MB, 60 * MB) for _ in range(60)]
    random.shuffle(mixed)
    loads |= {"bunt gemischt": mixed, "mittelgroße": [random.randrange(MB, 12 * MB) for _ in range(400)]}
    if "--nur" not in sys.argv:
        for number, (name, sizes) in enumerate(loads.items()):
            if os.path.exists(f"{base}/{number}-1-2.json"): continue  # schon gemessen
            make(f"{base}/q", sizes)
            os.sync()
            for durable in (False, True):
                for turn in range(3):
                    points = copy(f"{base}/q", f"{base}/z", sizes, durable)
                    json.dump(points, open(f"{base}/{number}-{int(durable)}-{turn}.json", "w"))
                    shutil.rmtree(f"{base}/z"); os.sync()
            shutil.rmtree(f"{base}/q")
    # Wissen über das Gerät nur aus den ersten beiden Aufgaben, geprüft an Wiederholungen, die darin nicht stecken
    load = lambda n, d, r: json.load(open(f"{base}/{n}-{d}-{r}.json"))
    known = (fit(load(0, 1, 0))[0], fit(load(1, 1, 0))[1])
    print(f"gemerkt: {known[0] * 1000:.2f} ms je Datei, {1 / known[1] / MB:.0f} MB/s")
    print(f"{'Aufgabe':18}{'Dauer':>8} | Fehler der Restzeit in % der Gesamtdauer, Mittel und 95 %")
    for number, name in enumerate(loads):
        for label, durable, model in (("üblich, gepuffert", 0, Average), ("üblich, geschrieben", 1, Average),
                                      ("neu, Gerät fremd", 1, Model), ("neu, Gerät bekannt", 1, lambda f, s: Model(f, s, known)),
                                      ("im Nachhinein", 1, None)):
            runs = [load(number, durable, turn) for turn in (1, 2)]
            marks = [judge(points, model or (lambda f, s: Fixed(points))) for points in runs]
            print(f"{name:18}{sum(p[-1][0] for p in runs) / 2:7.1f}s | {label:20}{50 * sum(m[0] for m in marks):6.1f}{50 * sum(m[1] for m in marks):7.1f}")


if __name__ == "__main__":
    main()
