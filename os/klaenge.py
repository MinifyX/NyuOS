# SPDX-License-Identifier: GPL-2.0-or-later
"""Macht aus den Aufnahmen in `klaenge/` die WAV-Dateien für `C:\\Windows\\Media`.

Im Repo liegen sie als FLAC, das ist verlustfrei und nur ein Fünftel so groß. Gelesen wird hier nur, was diese Aufnahmen brauchen, und
jedes Stück darin hat eine Prüfsumme. Fertige bleiben in `build/klaenge` liegen."""
import hashlib, re, struct, sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent
SOURCE, READY = ROOT.parent / "klaenge", ROOT / "build" / "klaenge"
def summed(value):
    for _ in range(8):
        value = value << 1 ^ (0x18005 if value & 0x8000 else 0)
    return value


SUMS = [summed(byte << 8) for byte in range(256)]
FIXED = {0: (), 1: (1,), 2: (2, -1), 3: (3, -3, 1), 4: (4, -6, 4, -1)}


class Bits:
    def __init__(self, data):
        self.text, self.at = bin(int.from_bytes(b"\1" + data, "big"))[3:], 0

    def take(self, count):
        self.at += count
        return int(self.text[self.at - count:self.at], 2) if count else 0

    def signed(self, count):
        value = self.take(count)
        return value - (1 << count) if count and value >> count - 1 else value

    def ones(self):
        """Zählt die Nullen bis zur nächsten Eins und nimmt sie mit."""
        start, self.at = self.at, self.text.index("1", self.at) + 1
        return self.at - start - 1


def rest(bits, count, order):
    """Was die Vorhersage nicht getroffen hat"""
    kind, parts = bits.take(2), 1 << bits.take(4)
    width, whole = (4, 15) if kind == 0 else (5, 31)
    out, text = [], bits.text
    for part in range(parts):
        size, much = bits.take(width), count // parts - (order if part == 0 else 0)
        if size == whole:
            size = bits.take(5)
            out += [bits.signed(size) for _ in range(much)]
            continue
        at = bits.at
        for _ in range(much):
            one = text.index("1", at)
            end = one + 1 + size
            value = (one - at << size) + (int(text[one + 1:end], 2) if size else 0)
            out.append(-(value + 1 >> 1) if value & 1 else value >> 1)
            at = end
        bits.at = at
    return out


def channel(bits, count, depth):
    bits.take(1)
    kind = bits.take(6)
    waste = bits.ones() + 1 if bits.take(1) else 0
    depth -= waste
    if kind == 0:
        out = [bits.signed(depth)] * count
    elif kind == 1:
        out = [bits.signed(depth) for _ in range(count)]
    else:
        order = kind - 31 if kind >= 32 else kind - 8
        out = [bits.signed(depth) for _ in range(order)]
        shift, factors = 0, FIXED.get(order, ())
        if kind >= 32:
            fine = bits.take(4) + 1
            shift = bits.signed(5)
            factors = [bits.signed(fine) for _ in range(order)]
        factors = tuple(reversed(factors))
        for value in rest(bits, count, order):
            out.append(value + (sum(map(int.__mul__, factors, out[-order:])) >> shift) if order else value)
    return [value << waste for value in out] if waste else out


def checksum(data):
    value = 0
    for byte in data:
        value = (value << 8 & 0xffff) ^ SUMS[value >> 8 ^ byte]
    return value


def decode(data):
    """Liefert die Töne als WAV-Datei."""
    if data[:4] != b"fLaC":
        raise ValueError("Keine FLAC-Datei")
    at, last, info = 4, False, None
    while not last:
        last, kind, size = data[at] >> 7, data[at] & 127, int.from_bytes(data[at + 1:at + 4], "big")
        if kind == 0:
            info = data[at + 4:at + 4 + size]
        at += 4 + size
    head = int.from_bytes(info[10:18], "big")
    rate, channels, depth = head >> 44, (head >> 41 & 7) + 1, (head >> 36 & 31) + 1
    if (rate, channels, depth) != (48000, 2, 16):
        raise ValueError(f"{rate} Hertz, {channels} Kanäle, {depth} Bit")
    data = data[at:]
    bits, out = Bits(data), []
    while bits.at < 8 * len(data):
        start = bits.at // 8
        if bits.take(15) != 0x7ffc:
            raise ValueError("Kein Anfang eines Stücks")
        bits.take(1)
        size, speed, layout = bits.take(4), bits.take(4), bits.take(4)
        bits.take(4)
        first = bits.take(8)  # Die Nummer des Stücks ist aufgebaut wie ein Zeichen in UTF-8.
        while first & 0xc0 == 0xc0:
            bits.take(8)
            first = first << 1 & 0xff
        count = {1: 192, 6: 0, 7: 0}.get(size) if size < 8 and size not in (2, 3, 4, 5) else 256 << size - 8 if size >= 8 else 576 << size - 2
        count = bits.take(8) + 1 if size == 6 else bits.take(16) + 1 if size == 7 else count
        bits.take({12: 8, 13: 16, 14: 16}.get(speed, 0))
        bits.take(8)
        a = channel(bits, count, depth + (layout == 9))
        b = channel(bits, count, depth + (layout in (8, 10)))
        if layout == 8:
            b = [x - y for x, y in zip(a, b)]
        elif layout == 9:
            a = [x + y for x, y in zip(a, b)]
        elif layout == 10:
            a, b = [(2 * x + (y & 1) + y) >> 1 for x, y in zip(a, b)], [(2 * x + (y & 1) - y) >> 1 for x, y in zip(a, b)]
        bits.at = -(-bits.at // 8) * 8 + 16
        if checksum(data[start:bits.at // 8]) != 0:
            raise ValueError("Die Prüfsumme stimmt nicht")
        out.append(struct.pack(f"<{2 * count}h", *(value for pair in zip(a, b) for value in pair)))
    sound = b"".join(out)
    return b"RIFF" + struct.pack("<I", 36 + len(sound)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 2, 48000, 192000, 4, 16) + b"data" + struct.pack("<I", len(sound)) + sound


def ready(name):
    return READY / f"{name}-{hashlib.sha256((SOURCE / f'{name}.flac').read_bytes()).hexdigest()[:16]}.wav"


def convert(name):
    place = ready(name)
    beside = place.with_suffix(".neu")
    beside.write_bytes(decode((SOURCE / f"{name}.flac").read_bytes()))
    beside.replace(place)


def names():
    text = (ROOT / "nt/src/sounds.rs").read_text(encoding="utf-8")
    return re.findall(r'^    \("([^"]+)", "([^"]+)"\),$', text, re.M)


def shipped(short=False):
    """Name auf dem Datenträger und Inhalt. `short` lässt weg, was in den Tests niemand abspielt: Wecker, Klingeltöne und den Startton."""
    wanted = [(source, name) for source, name in names() if not short or not re.match("Notification.Looping|SystemStart", source)]
    READY.mkdir(parents=True, exist_ok=True)
    places = [ready(source) for source, _ in wanted]
    if missing := [source for (source, _), place in zip(wanted, places) if not place.exists()]:
        with ProcessPoolExecutor() as pool:
            list(pool.map(convert, missing))
    for old in set(READY.glob("*.wav")) - set(places) if not short else ():
        old.unlink()
    return {f"Windows/Media/{name}.wav": place.read_bytes() for (_, name), place in zip(wanted, places)}


if __name__ == "__main__":
    print(sum(map(len, shipped().values())), "Bytes")
