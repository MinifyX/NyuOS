# SPDX-License-Identifier: GPL-2.0-or-later
"""Zweitnamen für unsere Schriften in C:\\Windows\\Fonts.

Viele Programme haben Namen wie Arial oder Consolas fest eingebaut. Chrome zeigt ohne sie gar keinen Text und prüft auch in der Datei nach, ob die
Schrift so heißt. Deshalb stehen sie dort zusätzlich, unter Sprachen, die Windows für eigene Zwecke freihält. Der erste Name bleibt der echte.
"""
import struct

SANS = ("Arial", "Helvetica", "Segoe UI", "Tahoma", "Verdana", "Calibri", "Microsoft Sans Serif", "MS Sans Serif", "MS Shell Dlg", "MS Shell Dlg 2")
CONSOLE = ("Consolas", "Courier New", "Courier", "Lucida Console")
# Daraus holen Programme die Zeichen für ihre Fensterknöpfe.
SIGNS = ("Segoe Fluent Icons", "Segoe MDL2 Assets")
EAST = ("Yu Gothic UI", "Yu Gothic", "Meiryo UI", "Meiryo", "MS Gothic", "MS PGothic", "MS UI Gothic", "Microsoft YaHei UI", "Microsoft YaHei", "SimSun", "Microsoft JhengHei UI", "Microsoft JhengHei", "Malgun Gothic")
EMOJIS = ("Segoe UI Emoji",)
# Hier stehen die Namen ohne die zusätzlichen. Unsere Bibliotheken nehmen dann diese, siehe `Font::plain_names` in `truetype`.
PLAIN_NAMES = b"NyuN"
WINDOWS, UNICODE, OWN_LANGUAGE = 3, 1, 0x200


def checksum(data):
    data += bytes(-len(data) % 4)
    return sum(struct.unpack(f">{len(data) // 4}I", data)) & 0xffffffff


def name_table(table, names):
    """Hängt die Namen dort an, wo der Name der Familie steht: unter Nummer 16, sonst unter 1."""
    _, count, start = struct.unpack_from(">3H", table)
    entries = [struct.unpack_from(">6H", table, 6 + 12 * at) for at in range(count)]
    texts = table[start:]
    number = 16 if any(entry[0] == WINDOWS and entry[3] == 16 for entry in entries) else 1
    for at, name in enumerate(names):
        text = name.encode("utf-16-be")
        entries.append((WINDOWS, UNICODE, OWN_LANGUAGE | at + 1 << 10, number, len(text), len(texts)))
        texts += text
    entries.sort(key=lambda entry: entry[:4])
    return struct.pack(">3H", 0, len(entries), 6 + 12 * len(entries)) + b"".join(struct.pack(">6H", *entry) for entry in entries) + texts


def with_names(font, names, secret=False):
    kind, count = struct.unpack_from(">4sH", font)
    parts = [struct.unpack_from(">4s3I", font, 12 + 16 * at) for at in range(count)]
    tables = {tag: font[offset:offset + length] for tag, _, offset, length in parts}
    if secret:
        tables[PLAIN_NAMES] = tables[b"name"]
    tables[b"name"] = name_table(tables[b"name"], names)
    tables[b"head"] = tables[b"head"][:8] + bytes(4) + tables[b"head"][12:]
    listing, data, offset = b"", b"", 12 + 16 * len(tables)
    start = font[:4] + struct.pack(">H", len(tables)) + font[6:12]
    for tag in sorted(tables):
        table = tables[tag]
        listing += struct.pack(">4s3I", tag, checksum(table), offset + len(data), len(table))
        data += table + bytes(-len(table) % 4)
    result = bytearray(start + listing + data)
    head = result.index(b"head", 12)
    at = struct.unpack_from(">I", result, head + 8)[0] + 8
    struct.pack_into(">I", result, at, (0xb1b0afba - checksum(bytes(result))) & 0xffffffff)
    return bytes(result)


def shipped(file):
    """Inhalt einer Datei aus grafik/schrift, wie sie ausgeliefert wird"""
    data = file.read_bytes()
    if file.suffix != ".ttf":
        return data
    # Chrome sucht Emojis nur unter dem Namen von Windows. Firefox kann ihre Bilder nicht zeichnen und nähme sie dann statt seiner eigenen.
    if file.stem == "Noto3D":
        return with_names(data, EMOJIS, secret=True)
    if file.stem == "NotoSans":
        return data
    return with_names(data, {"UwUConsole": CONSOLE, "UwUZeichen": SIGNS, "NotoSansCJK": EAST}.get(file.stem.split("-")[0], SANS))
