# SPDX-License-Identifier: GPL-2.0-or-later
"""Erzeugt nt/src/keyboard/tables.rs: python nt/layouts.py cldr-keyboards-43.1.zip

Die Zeichen kommen aus Unicode CLDR 43.1 (https://unicode.org/Public/cldr/43.1/, neuere Fassungen haben diese Daten nicht mehr). Was dort
fehlt, wird an Windows gemessen: die Nummern der Tasten, welche tot sind und was die Feststelltaste tut. Gelesen werden dafür nur die
Tabellen der installierten Layouts, das der Tastatur ändert sich nicht. Weicht etwas ab, bricht es ab."""
import ctypes, re, sys, winreg, zipfile
import xml.etree.ElementTree as ET
from pathlib import Path

# Name, Art, Kürzel neben der Uhr, Datei bei CLDR, Nummer bei Windows. Das erste gilt ab Werk, der Rest steht nach dem Namen.
LAYOUTS = [
    ("Deutsch", "QWERTZ, Deutschland und Österreich", "DE", "de", "00000407"),
    ("Albanisch", "QWERTZ", "SQ", "sq", "0000041c"),
    ("Dänisch", "QWERTY", "DA", "da", "00000406"),
    ("Deutsch (Schweiz)", "QWERTZ", "CH", "de-CH", "00000807"),
    ("Englisch (Dvorak)", "Dvorak, USA", "DV", "en-t-k0-windows-dvorak", "00010409"),
    ("Englisch (Großbritannien)", "QWERTY", "GB", "en-GB", "00000809"),
    ("Englisch (Irland)", "QWERTY", "IE", "ga", "00001809"),
    ("Englisch (USA)", "QWERTY", "US", "en", "00000409"),
    ("Englisch (USA, international)", "QWERTY mit Tottasten", "INT", "en-t-k0-windows-extended", "00020409"),
    ("Estnisch", "QWERTY", "ET", "et", "00000425"),
    ("Färöisch", "QWERTY", "FO", "fo", "00000438"),
    ("Finnisch", "QWERTY", "FI", "fi", "0000040b"),
    ("Französisch", "AZERTY, Frankreich", "FR", "fr", "0000040c"),
    ("Französisch (Belgien)", "AZERTY", "BE", "fr-BE", "0000080c"),
    ("Französisch (Kanada)", "QWERTY", "CA", "fr-CA-t-k0-windows-var", "00001009"),
    ("Französisch (Schweiz)", "QWERTZ", "CH", "fr-CH", "0000100c"),
    ("Isländisch", "QWERTY", "IS", "is", "0000040f"),
    ("Italienisch", "QWERTY", "IT", "it", "00000410"),
    ("Kroatisch", "QWERTZ", "HR", "sl", "0000041a"),
    ("Lettisch", "QWERTY", "LV", "lv-t-k0-windows-extended", "00020426"),
    ("Litauisch", "QWERTY", "LT", "lt", "00010427"),
    ("Maltesisch", "QWERTY", "MT", "mt", "0001043a"),
    ("Niederländisch", "QWERTY", "NL", "nl", "00000413"),
    ("Norwegisch", "QWERTY", "NO", "nb", "00000414"),
    ("Polnisch", "QWERTY", "PL", "pl-t-k0-windows-extended", "00000415"),
    ("Portugiesisch (Portugal)", "QWERTY", "PT", "pt-PT", "00000816"),
    ("Rumänisch", "QWERTY", "RO", "ro", "00010418"),
    ("Schwedisch", "QWERTY", "SV", "sv", "0000041d"),
    ("Serbisch (lateinisch)", "QWERTZ", "SR", "sr-Latn", "0000081a"),
    ("Slowakisch", "QWERTZ", "SK", "sk", "0000041b"),
    ("Slowenisch", "QWERTZ", "SL", "sl", "00000424"),
    ("Spanisch", "QWERTY, Spanien", "ES", "es", "0000040a"),
    ("Spanisch (Lateinamerika)", "QWERTY", "LA", "es-419", "0000080a"),
    ("Tschechisch", "QWERTZ", "CS", "cs", "00000405"),
    ("Türkisch", "QWERTY", "TR", "tr", "0000041f"),
    ("Ungarisch", "QWERTZ", "HU", "hu", "0000040e"),
]
# Hier fehlt CLDR ein Zeichen, das Windows hat: (Datei, Taste, Ebene)
KNOWN = {("fr-CA-t-k0-windows-var", 0x12, 2)}
# Tottasten stehen in der Tabelle als verbindendes Zeichen, siehe `DEAD` in keyboard.rs. Ein paar verbinden nur in ihrer Sprache so.
DEAD = dict(zip("`´^~˘˙¨°˝ˇ¸˛‚", "\u0300\u0301\u0302\u0303\u0306\u0307\u0308\u030a\u030b\u030c\u0327\u0328\u0326"))
OWN = {"INT": {"'": "\u030d", '"': "\u030e"}, "LV": {"'": "\u0304", '"': "\u0305", "´": "\u0331", "¨": "\u0332"}, "PL": {"~": "\u0334"}}
KEYS = [*range(2, 0xe), *range(0x10, 0x1c), *range(0x1e, 0x2a), *range(0x2b, 0x36), 0x56]
NORMAL, SHIFT, ALT_GR, BOTH, CAPS, CAPS_SHIFT = range(6)


def cldr(archive, name):
    """Taste und Ebene, dann das Zeichen"""
    read = lambda file: ET.fromstring(archive.read(f"keyboards/windows/{file}.xml"))
    scans = {one.get("iso"): int(one.get("keycode")) for one in read("_platform").iter("map")}
    plain = lambda text: re.sub(r"\\u\{([0-9A-Fa-f ]+)\}", lambda found: "".join(chr(int(c, 16)) for c in found[1].split()), text)
    levels = {(): NORMAL, ("shift",): SHIFT, ("altR",): ALT_GR, ("altR", "shift"): BOTH, ("caps",): CAPS, ("caps", "shift"): CAPS_SHIFT}
    chars = {}
    for part in read(name if "-t-" in name else name + "-t-k0-windows").iter("keyMap"):
        for held in (part.get("modifiers") or "").split(" "):
            held = [key for key in held.split("+") if key]
            sure, maybe = sorted(key for key in held if key[-1] != "?"), [key[:-1] for key in held if key[-1] == "?"]
            for more in [[], *([key] for key in maybe)]:
                level = levels.get(tuple(sorted(sure + more)))
                if level is not None:
                    chars.update({(scans[one.get("iso")], level): plain(one.get("to")) for one in part.iter("map")})
    return chars


def windows(number):
    """Nummer jeder Taste, Zeichen je Ebene (mit `True`, wenn sie tot ist), Merker der Feststelltaste und der Punkt auf dem Ziffernblock"""
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, rf"SYSTEM\CurrentControlSet\Control\Keyboard Layouts\{number}") as key:
        file, handle = winreg.QueryValueEx(key, "Layout File")[0], int(number, 16) & 0xffff
        if int(number, 16) > 0xffff:
            handle = 0xf000 | int(winreg.QueryValueEx(key, "Layout Id")[0], 16)
    get = ctypes.WinDLL(rf"C:\Windows\System32\{file}").KbdLayerDescriptor
    get.restype = ctypes.c_void_p
    byte, word, long = (lambda at, kind=kind: kind.from_address(at).value for kind in (ctypes.c_uint8, ctypes.c_uint16, ctypes.c_uint64))
    table = get()
    held, sets, numbers = long(table), long(table + 8), long(table + 48)
    columns = [byte(held + 10 + i) for i in range(word(held + 8) + 1)]
    chars, marks = {}, {}
    while long(sets):
        entry, count, size = long(sets), byte(sets + 8), byte(sets + 9)
        while byte(entry):
            if byte(entry) != 0xff:
                cells = [(word(entry + 2 + 2 * i), word(entry + size + 2 + 2 * i)) for i in range(count)]
                assert all(c != 0xf002 for c, _ in cells), "Eine Taste schreibt mehrere Zeichen"
                found = [(chr(after), True) if c == 0xf001 else ("\0" if c == 0xf000 or c < 32 else chr(c), False) for c, after in cells]
                chars.setdefault(byte(entry), found)
                marks.setdefault(byte(entry), byte(entry + 1))
            entry += size
        sets += 16
    keys = {}
    for scan in KEYS:
        code = word(numbers + 2 * scan) & 0xff
        cells = chars.get(code, [])
        at = [columns[held] if held < len(columns) else 15 for held in (0, 1, 6, 7)]
        keys[scan] = code, [cells[i] if i < len(cells) else ("\0", False) for i in at], marks.get(code, 0)
    return handle, keys, chars[0x6e][0][0]


def letter(c, upper):
    """Dieselbe Regel wie `follows_caps` in keyboard.rs"""
    return c.isalpha() and c.upper() == upper


def rust(text):
    named = {"\0": "\\0", "\n": "\\n", '"': '\\"', "\\": "\\\\"}
    return "".join(named.get(c) or (f"\\u{{{ord(c):x}}}" if 0x300 <= ord(c) < 0x370 or c in "\xa0\xad\u202f" else c) for c in text)


def one(c):
    return "'" + ("\\'" if c == "'" else rust(c).replace('\\"', '"')) + "'"


def build(archive, name, kind, short, file, number):
    given, (handle, keys, point) = cldr(archive, file), windows(number)
    table, caps, same, upper, signs, alt_gr = {}, [], [], False, [], []
    for scan, (code, cells, mark) in keys.items():
        chars = []
        for level, (c, dead) in enumerate(cells):
            theirs = given.get((scan, level), "\0")
            assert c == theirs or (file, scan, level) in KNOWN, f"{name}: Taste {scan:#x}, Ebene {level}: Windows {c!r}, CLDR {theirs!r}"
            chars.append((OWN.get(short, {}).get(c) or DEAD[c]) if dead else c)
        table[scan] = chars
        low, high = chars[:2]
        # Was die Feststelltaste laut CLDR ergibt. Auf deutschen Ziffern wirkt sie bei Windows auch, bei uns mit Absicht nicht.
        if short != "DE":
            now = [given.get((scan, level), "\0") for level in (CAPS, CAPS_SHIFT)]
            plain = [cells[0][0], cells[1][0]]
            if mark & 2:
                # Tschechisch schreibt mit Umschalttaste dann gar nichts, bei uns bleibt die Ziffer.
                assert now[0] == low.upper() and now[1] in (high.upper(), "\0"), f"{name}: Feststelltaste auf {scan:#x}: {now}"
                upper = True
            elif now == plain[::-1] and plain[0] != plain[1]:
                if not letter(low, high):
                    caps.append(scan)
            else:
                assert now == plain and not letter(low, high), f"{name}: Feststelltaste auf {scan:#x}: {plain} wird {now}"
                same.append((scan, plain))
            assert bool(mark & 4) == (chars[2].isalpha() and chars[3].isalpha()) or not cells[2][0].isalpha(), f"{name}: AltGr mit Feststelltaste auf {scan:#x}"
        if chars[2:] != ["\0", "\0"]:
            alt_gr.append(f"({scan:#04x}, {one(chars[2])}, {one(chars[3])})")
        usual = 0xe2 if scan == 0x56 else ord("0") + (scan - 1) % 10 if scan <= 0xb else ord(low.upper()) if low.isascii() and low.isalpha() else 0
        if code != usual:
            signs.append(f"({scan:#04x}, {code:#04x})")
    gaps = {0x1c: "\n"}
    row = lambda level: rust("".join(table[scan][level] if scan in table else gaps.get(scan, "\0") for scan in range(2, 0x36)))
    how = "Caps::Upper" if upper else f"Caps::Also(&[{', '.join(f'{scan:#04x}' for scan in caps)}])" if caps else "Caps::Letters"
    assert not upper or not caps and not any(plain[0].isalpha() for _, plain in same), f"{name}: Große Buchstaben nur auf manchen Tasten: {same}"
    wrap = lambda entries: "&[" + ", ".join(entries) + "]"
    return f"""    Layout {{
        id: {int(number, 16):#x},
        handle: {handle:#x},
        name: "{name}",
        kind: "{kind}",
        short: "{short}",
        normal: "{row(NORMAL)}",
        shifted: "{row(SHIFT)}",
        extra: [{one(table[0x56][0])}, {one(table[0x56][1])}],
        alt_gr: {wrap(alt_gr)},
        signs: {wrap(signs)},
        point: '{point}',
        caps: {how},
    }},
"""


if __name__ == "__main__":
    with zipfile.ZipFile(sys.argv[1]) as archive:
        parts = [build(archive, *layout) for layout in LAYOUTS]
    text = f"""// SPDX-License-Identifier: GPL-2.0-or-later AND Unicode-DFS-2016
//! Erzeugt von `nt/layouts.py`, nicht von Hand ändern. Die Zeichen kommen aus Unicode CLDR 43.1, Copyright © 1991-2022 Unicode, Inc.,
//! Lizenz in `nt/LICENSE-Unicode.txt`.
use super::{{Caps, Layout}};

/// Das erste gilt, solange niemand etwas anderes wählt, die anderen stehen nach dem Namen.
pub static LAYOUTS: [Layout; {len(parts)}] = [
{"".join(parts)}];
"""
    out = Path(__file__).parent / "src/keyboard/tables.rs"
    out.parent.mkdir(exist_ok=True)
    out.write_text(text, "utf-8", newline="\n")
    print(f"{len(parts)} Layouts in {out}")
