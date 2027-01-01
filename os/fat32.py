# SPDX-License-Identifier: GPL-2.0-or-later
"""Schreibt Dateien in ein neues FAT32-Abbild, ohne fremde Werkzeuge."""
import struct
import sys

SECTOR = 512
END = 0x0FFFFFFF


def short_name(name, number):
    """Alter Name im Format 8.3, durch die Nummer im Verzeichnis eindeutig."""
    stem, _, extension = name.rpartition(".") if "." in name else (name, "", "")
    clean = ["".join(c for c in part.upper() if c.isascii() and c.isalnum())
             for part in (stem, extension)]
    tail = f"~{number}"
    return (clean[0][:8 - len(tail)] + tail).ljust(8).encode() + clean[1][:3].ljust(3).encode()


def entry(short, attributes, cluster, size):
    date = (2026 - 1980) << 9 | 1 << 5 | 1
    return struct.pack("<11sBBBHHHHHHHI", short, attributes, 0, 0, 0, date, date,
                       cluster >> 16, 0, date, cluster & 0xFFFF, size)


def long_entries(name, short):
    checksum = 0
    for byte in short:
        checksum = ((checksum & 1) << 7 | checksum >> 1) + byte & 0xFF
    units = name.encode("utf-16-le")
    if len(units) % 26:
        units += b"\0\0"
    units = units.ljust(-(-len(units) // 26) * 26, b"\xff")
    parts = [units[i:i + 26] for i in range(0, len(units), 26)]
    for number in range(len(parts), 0, -1):
        part = parts[number - 1]
        last = 0x40 if number == len(parts) else 0
        yield struct.pack("<B10sBBB12sH4s", number | last, part[:10], 0x0F, 0, checksum,
                          part[10:22], 0, part[22:])


def sparse(file):
    """Unter Windows belegt eine Datei sonst auch dort Platz, wo noch nie etwas stand."""
    if sys.platform == "win32":
        import ctypes
        import msvcrt
        control = ctypes.windll.kernel32.DeviceIoControl
        control.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32,
                            ctypes.c_void_p, ctypes.c_void_p]
        # FSCTL_SET_SPARSE. Kann das Dateisystem es nicht, belegt sie eben alles.
        control(msvcrt.get_osfhandle(file.fileno()), 0x900C4, None, 0, None, 0, ctypes.byref(ctypes.c_uint32()), None)


def write(path, files, clusters=66000, scattered=(), size=1, align=1):
    """`files`: Pfad mit / als Trenner -> Inhalt, {} für einen leeren Ordner. Dateien in `scattered` liegen mit
    rückwärts laufenden Clustern auf dem Datenträger. `size` sind die Sektoren pro
    Cluster. Jede Datei beginnt bei einem Vielfachen von `align` Sektoren. Liefert den ersten
    Sektor je Datei."""
    table_sectors = -(-(clusters + 2) * 4 // SECTOR)
    data = 32 + 2 * table_sectors
    table = [0x0FFFFFF8, END]
    written, places = [], {}
    bytes_each = size * SECTOR

    def sector(cluster):
        return data + (cluster - 2) * size

    def store(content, backwards=False):
        count = -(-len(content) // bytes_each)
        if not count:
            return 0
        while sector(len(table)) % align:
            table.append(0)
        chain = list(range(len(table), len(table) + count))
        table.extend([END] * count)
        if backwards:
            chain.reverse()
        for here, following in zip(chain, chain[1:]):
            table[here] = following
        for i, cluster in enumerate(chain):
            written.append((sector(cluster), content[i * bytes_each:(i + 1) * bytes_each]))
        return chain[0]

    tree = {}
    for name, content in files.items():
        *folders, last = name.split("/")
        at = tree
        for folder in folders:
            at = at.setdefault(folder, {})
        if content == {}:
            at.setdefault(last, {})  # leerer Ordner, vielleicht steht inzwischen etwas darin
        else:
            at[last] = content

    # Verzeichnisse brauchen die Nummern ihrer Unterordner und umgekehrt, deshalb steht
    # ihre Größe zuerst fest.
    def folder(content, prefix, parent):
        parts = [(name, short_name(name, i + 1)) for i, name in enumerate(content)]
        length = sum(1 + len(list(long_entries(*part))) for part in parts) + (3 if prefix else 1)
        first = store(b"\0" * (length * 32))
        raw = b""
        if prefix:
            raw = entry(b".".ljust(11), 0x10, first, 0) + entry(b"..".ljust(11), 0x10, parent, 0)
        for name, short in parts:
            value = content[name]
            if isinstance(value, dict):
                cluster = folder(value, f"{prefix}{name}/", first if prefix else 0)
                own = entry(short, 0x10, cluster, 0)
            else:
                cluster = store(value, prefix + name in scattered)
                places[prefix + name] = sector(cluster)
                own = entry(short, 0x20, cluster, len(value))
            raw += b"".join(long_entries(name, short)) + own
        written.extend((sector(first) + i // SECTOR, raw[i:i + SECTOR])
                       for i in range(0, len(raw), SECTOR))
        return first

    root = folder(tree, "", 0)
    if len(table) > clusters + 2:
        raise ValueError(f"{path}: Dateien passen nicht ins Abbild")
    total = data + clusters * size
    boot = struct.pack("<3s8sHBHBHHBHHHII", b"\xeb\x58\x90", b"NYUOS   ", SECTOR, size, 32, 2, 0, 0,
                       0xF8, 0, 63, 255, 0, total)
    boot += struct.pack("<IHHIHH12sBBBI11s8s", table_sectors, 0, 0, root, 1, 6, b"", 0x80, 0, 0x29,
                        0x4E59554F, b"NYUOS      ", b"FAT32   ")
    boot = boot.ljust(510, b"\0") + b"\x55\xaa"
    free = clusters + 2 - len(table) + table.count(0)
    info = b"RRaA".ljust(484, b"\0") + struct.pack("<4sII12xI", b"rrAa", free, len(table),
                                                  0xAA550000)
    packed = struct.pack(f"<{len(table)}I", *table)
    with open(path, "wb") as image:
        sparse(image)
        # Ungenutzter Platz bleibt unbelegt. `truncate` schriebe ihn unter Windows mit Nullen voll.
        image.seek(total * SECTOR - 1)
        image.write(b"\0")
        for at, content in [(0, boot), (1, info), (6, boot), (7, info), (32, packed),
                                (32 + table_sectors, packed), *written]:
            image.seek(at * SECTOR)
            image.write(content)
    return places


class Lost(ValueError):
    """Belegter Platz, der keiner Datei gehört"""


class Behind(ValueError):
    """Die zweite Dateitabelle ist nicht auf dem Stand der ersten."""


def unfinished(image, table, data, size):
    """Where the old entry is if the VM was stopped in the middle of a rename. Mounting takes it away, see `finish_move` in fat/tree.rs."""
    image.seek(10 * SECTOR)
    note = image.read(84)
    old, cluster, before, after = struct.unpack("<8xQI32s32s", note)
    first = lambda raw: raw[20:22] + raw[26:28]
    if not note.startswith(b"NyuMoved") or first(before) == bytes(4) or first(before) != first(after):
        return None
    image.seek(old)
    if image.read(32) != before:
        return None
    while 2 <= cluster < len(table):
        place = (data + (cluster - 2) * size) * SECTOR
        image.seek(place)
        raw = image.read(size * SECTOR)
        if any(raw[at:at + 32] == after and place + at != old for at in range(0, len(raw), 32)):
            return old
        cluster = table[cluster]
    return None


def read(path, spare=False):
    """Liest ein Abbild und prüft es dabei. Liefert Pfad -> Inhalt, bei leeren Ordnern {}.
    Meldet jeden Schaden mit `ValueError`, auch belegten Platz, der keiner Datei gehört.
    Der schadet den Dateien nicht, mit `spare` ist er erlaubt. Er bleibt zurück, wenn die VM mitten im Schreiben ausgeht."""
    with open(path, "rb") as image:
        boot = image.read(SECTOR)
        size, reserved, count = struct.unpack_from("<BHB", boot, 13)
        total, table_sectors, _, _, root = struct.unpack_from("<IIHHI", boot, 32)
        if boot[510:] != b"\x55\xaa" or count != 2:
            raise ValueError("kein FAT32")
        image.seek(reserved * SECTOR)
        first, second = (image.read(table_sectors * SECTOR) for _ in range(2))
        if first != second:
            raise Behind("Dateitabellen verschieden")
        data = reserved + 2 * table_sectors
        clusters = (total - data) // size
        table = [value & END for value in struct.unpack_from(f"<{clusters + 2}I", first)]
        used, files = set(), {}
        gone = unfinished(image, table, data, size)

        def load(cluster, name):
            parts = []
            while 2 <= cluster < clusters + 2:
                if cluster in used:
                    raise ValueError(f"{name}: Cluster {cluster} ist doppelt vergeben")
                used.add(cluster)
                place = (data + (cluster - 2) * size) * SECTOR
                image.seek(place)
                part = image.read(size * SECTOR)
                if gone is not None and place <= gone < place + len(part):
                    part = part[:gone - place] + b"\xe5" + part[gone - place + 1:]
                parts.append(part)
                cluster = table[cluster]
            if parts and cluster < 0x0FFFFFF8:
                raise ValueError(f"{name}: Kette reißt ab")
            return b"".join(parts)

        def folder(cluster, prefix):
            raw, units, names, shorts = load(cluster, prefix or "Wurzel"), {}, set(), set()
            for at in range(0, len(raw), 32):
                item = raw[at:at + 32]
                if item[0] == 0:
                    break
                if item[0] == 0xE5 or item[11] == 0x08:
                    units = {}
                    continue
                if item[11] == 0x0F:
                    units[item[0] & 0x3F] = item[1:11] + item[14:26] + item[28:32]
                    continue
                short = item[:8].decode("cp437").rstrip() + ("." + item[8:11].decode("cp437")).rstrip(". ")
                long = b"".join(units[i] for i in sorted(units)).decode("utf-16-le").split("\0")[0]
                name, units = long or short, {}
                if item[0] == 0x2E:
                    continue
                if name.upper() in names or item[:11] in shorts:
                    raise ValueError(f"{prefix}{name} gibt es doppelt")
                names.add(name.upper())
                shorts.add(item[:11])
                start = struct.unpack_from("<H", item, 20)[0] << 16 | struct.unpack_from("<H", item, 26)[0]
                length = struct.unpack_from("<I", item, 28)[0]
                if item[11] & 0x10:
                    if not folder(start, f"{prefix}{name}/"):
                        files[prefix + name] = {}
                    continue
                content = load(start, prefix + name)
                if len(content) < length:
                    raise ValueError(f"{prefix}{name}: Inhalt fehlt")
                files[prefix + name] = content[:length]
            return names

        folder(root, "")
        if (lost := sum(value != 0 for value in table[2:]) - len(used)) and not spare:
            raise Lost(f"{lost} Cluster gehören keiner Datei")
    return files
