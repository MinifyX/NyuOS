# SPDX-License-Identifier: GPL-2.0-or-later
"""Schreibt ein startfähiges ISO-Abbild (ISO 9660 mit El Torito für UEFI), ohne fremde Werkzeuge.

Die Dateien liegen nur einmal darin, in einem FAT32-Bereich für die Firmware. Die Verzeichnisse der
CD zeigen in diesen Bereich hinein. Vorn steht außerdem eine Partitionstabelle, damit das Abbild auch
direkt auf einen USB-Stick geschrieben startet."""
import struct

import fat32

BLOCK = 2048
START = 32  # Hier beginnt der FAT32-Bereich.
DATE = bytes([126, 1, 1, 0, 0, 0, 0])


def both(value, size=4):
    return value.to_bytes(size, "little") + value.to_bytes(size, "big")


def record(name, block, length, folder):
    data = both(block) + both(length) + DATE + bytes([2 if folder else 0, 0, 0]) + both(1, 2)
    data += bytes([len(name)]) + name + b"\0" * (len(name) % 2 == 0)
    return bytes([len(data) + 2, 0]) + data


def write(path, files):
    """`files`: Pfad mit / als Trenner -> Inhalt. Namen nur groß und im Format 8.3."""
    count = sum(len(content) // 512 + 8 for content in files.values())
    area = path.with_suffix(".fat")
    places = fat32.write(area, files, max(66_000, count + 1000), align=BLOCK // 512)
    folders = sorted({"/".join(name.split("/")[:i]) for name in files for i in range(name.count("/") + 1)},
                     key=lambda name: (name.count("/") if name else -1, name))
    blocks = {name: 22 + i for i, name in enumerate(folders)}
    assert 22 + len(folders) <= START
    size = area.stat().st_size
    total = START + -(-size // BLOCK)

    def parent(name):
        return name.rpartition("/")[0]

    tables = []
    for order in ("<", ">"):
        tables.append(b"".join(
            struct.pack(f"{order}BBIH", len(own), 0, blocks[name], folders.index(parent(name)) + 1)
            + own + b"\0" * (len(own) % 2)
            for name in folders for own in [name.rpartition("/")[2].encode() or b"\0"]))
    root = record(b"\0", blocks[""], BLOCK, True)
    volume = struct.pack("<B5sBB32s32s8s8s32s4s4s4s8sIIII34s", 1, b"CD001", 1, 0, b" " * 32, b"NYUOS".ljust(32),
                         b"", both(total), b"", both(1, 2), both(1, 2), both(BLOCK, 2), both(len(tables[0])), 19, 0,
                         int.from_bytes((20).to_bytes(4, "little"), "big"), 0, root)
    volume += b" " * (128 * 4 + 37 * 3) + (b"2026122200000000\0" * 2 + b"0" * 16 + b"\0" + b"0" * 16 + b"\0") + b"\1\0"
    check = struct.pack("<BBH24sHBB", 1, 0xEF, 0, b"NyuOS", 0, 0x55, 0xAA)
    check = check[:28] + (-sum(struct.unpack("<16H", check)) & 0xFFFF).to_bytes(2, "little") + check[30:]
    # Größe 1 heißt: bis zum Ende. Mehr als 32 MiB passen nicht in das Feld.
    catalog = check + struct.pack("<BBHBBHI", 0x88, 0, 0, 0, 0, 1, START)
    partition = struct.pack("<B3sB3sII", 0x80, b"\xfe\xff\xff", 0xEF, b"\xfe\xff\xff", START * 4, size // 512)

    with open(path, "wb") as image:
        def put(block, content):
            image.seek(block * BLOCK)
            image.write(content)
        put(0, (b"\0" * 446 + partition).ljust(510, b"\0") + b"\x55\xaa")
        put(16, volume.ljust(BLOCK, b"\0"))
        put(17, struct.pack("<B5sB32s32sI", 0, b"CD001", 1, b"EL TORITO SPECIFICATION", b"", 21).ljust(BLOCK, b"\0"))
        put(18, b"\xffCD001\1".ljust(BLOCK, b"\0"))
        put(19, tables[0])
        put(20, tables[1])
        put(21, catalog)
        for name in folders:
            inside = [(own, blocks[other], BLOCK, True) for other in folders
                      if other and parent(other) == name for own in [other.rpartition("/")[2].encode()]]
            inside += [(own.rpartition("/")[2].encode() + b";1", START + places[own] * 512 // BLOCK, len(content), False)
                       for own, content in files.items() if parent(own) == name]
            put(blocks[name], (record(b"\0", blocks[name], BLOCK, True)
                               + record(b"\1", blocks[parent(name)], BLOCK, True)
                               + b"".join(record(*item) for item in sorted(inside))).ljust(BLOCK, b"\0"))
        with open(area, "rb") as content:
            put(START, content.read())
        image.truncate(total * BLOCK)
    area.unlink()
