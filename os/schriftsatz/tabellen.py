# SPDX-License-Identifier: GPL-2.0-or-later
"""Schreibt `src/tables.rs` aus den Daten von Unicode, die Python und fontTools mitbringen.

    python os/schriftsatz/tabellen.py

Die Klassen für den Zeilenumbruch stehen dort nicht. Sie entstehen hier aus der Art des Zeichens und den Ausnahmen aus Anhang 14 von Unicode.
"""
import pathlib, unicodedata
from fontTools import unicodedata as more

MOST = 0x110000
BIDI = "L R AL EN ES ET AN CS NSM BN B S WS ON LRE LRO RLE RLO PDF LRI RLI FSI PDI".split()
BREAK = "AL BK CR LF SP ZW WJ GL ZWJ CM BA BB B2 HY OP CL CP QU EX IS SY NU PR PO IN NS ID H2 H3 JL JV JT HL RI EB EM SA CB".split()
AROUND = {**{c: "BK" for c in (0xb, 0xc, 0x85, 0x2028, 0x2029)}, 0xd: "CR", 0xa: "LF", 0x20: "SP", 0x200b: "ZW", 0x2060: "WJ", 0xfeff: "WJ", 0x200d: "ZWJ",
          **{c: "GL" for c in (0xa0, 0x202f, 0x2007, 0x2011, 0x34f, 0x180e, 0xf08, 0xf0c, 0xf12, *range(0x35c, 0x363))},
          **{c: "BA" for c in (9, 0xad, 0x58a, 0x5be, 0x7c, 0x2010, 0x2012, 0x2013, 0x2027, 0x1680, 0x3000, 0x205f, 0xf0b, 0x964, 0x965, *range(0x2000, 0x2007), *range(0x2008, 0x200b))},
          0xb4: "BB", 0x2c8: "BB", 0x2cc: "BB", 0x2014: "B2", 0x2d: "HY", 0xa1: "OP", 0xbf: "OP", 0x22: "QU", 0x27: "QU", 0x29: "CP", 0x5d: "CP", 0xfffc: "CB",
          **{c: "EX" for c in (0x21, 0x3f, 0xff01, 0xff1f, 0x61b, 0x61e, 0x61f, 0x6d4)}, **{c: "IS" for c in (0x2c, 0x2e, 0x3a, 0x3b, 0x37e, 0x589, 0x60c, 0x60d, 0x2044)}, 0x2f: "SY",
          **{c: "CL" for c in (0x3001, 0x3002, 0xff0c, 0xff0e, 0xff61, 0xff64)}, **{c: "PR" for c in (0x2b, 0x5c, 0xb1, 0x2116, 0x2212, 0x2213)},
          **{c: "PO" for c in (0x25, 0xa2, 0xb0, 0x609, 0x60a, 0x66a, *range(0x2030, 0x2038), 0x20a7, 0x2103, 0x2109, 0xfdfc, 0xff05, 0xffe0)}, **{c: "IN" for c in (0x2024, 0x2025, 0x2026, 0x22ef, 0xfe19)},
          **{c: "NS" for c in (0x17d6, 0x203c, 0x203d, 0x2047, 0x2048, 0x2049, 0x3005, 0x301c, 0x303b, 0x303c, 0x309b, 0x309c, 0x309d, 0x309e, 0x30a0, 0x30fb, 0x30fc, 0x30fd, 0x30fe, 0xff1a, 0xff1b, 0xff65)},
          **{c: "NS" for c in map(ord, "ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶ")}, **{c: "EM" for c in range(0x1f3fb, 0x1f400)}, **{c: "RI" for c in range(0x1f1e6, 0x1f200)}, 0x23: "AL", 0x26: "AL", 0x2a: "AL", 0x40: "AL"}
# Darauf darf eine Hautfarbe folgen.
PEOPLE = {0x261d, 0x26f9, *range(0x270a, 0x270e), 0x1f385, *range(0x1f3c2, 0x1f3c5), 0x1f3c7, *range(0x1f3ca, 0x1f3cd), 0x1f442, 0x1f443, *range(0x1f446, 0x1f451), *range(0x1f466, 0x1f479), 0x1f47c,
          *range(0x1f481, 0x1f484), *range(0x1f485, 0x1f488), 0x1f4aa, 0x1f590, 0x1f595, 0x1f596, *range(0x1f645, 0x1f648), *range(0x1f64b, 0x1f650), 0x1f6b4, 0x1f6b5, 0x1f6b6, *range(0x1f918, 0x1f920), 0x1f926,
          *range(0x1f930, 0x1f93a), *range(0x1f9d1, 0x1f9de)}


def bidi(c):
    kind = unicodedata.bidirectional(chr(c))
    if kind:
        return kind
    # Was es noch nicht gibt, richtet sich nach seiner Umgebung.
    if 0x600 <= c < 0x7c0 or 0x860 <= c < 0x900 or 0xfb50 <= c < 0xfe00 or 0xfe70 <= c < 0xff00 or 0x1ec70 <= c < 0x1ecc0 or 0x1ed00 <= c < 0x1ed50 or 0x1ee00 <= c < 0x1ef00:
        return "AL"
    if 0x590 <= c < 0x600 or 0x7c0 <= c < 0x860 or 0xfb1d <= c < 0xfb50 or 0x10800 <= c < 0x11000 or 0x1e800 <= c < 0x1f000:
        return "R"
    return "ET" if 0x20a0 <= c < 0x20d0 else "BN" if c & 0xfffe == 0xfffe or 0xfdd0 <= c < 0xfdf0 or 0xe0000 <= c < 0xe1000 else "L"


def breaking(c):
    if c in AROUND:
        return AROUND[c]
    if c in PEOPLE:
        return "EB"
    sign = chr(c)
    kind, wide = unicodedata.category(sign), unicodedata.east_asian_width(sign) in "WF"
    if 0xac00 <= c < 0xd7a4:
        return "H2" if (c - 0xac00) % 28 == 0 else "H3"
    if 0x1100 <= c < 0x1160 or 0xa960 <= c < 0xa980:
        return "JL"
    if 0x1160 <= c < 0x11a8 or 0xd7b0 <= c < 0xd7cb:
        return "JV"
    if 0x11a8 <= c < 0x1200 or 0xd7cb <= c < 0xd800:
        return "JT"
    script = more.script(sign)
    if script in ("Thai", "Laoo", "Khmr", "Mymr", "Tale", "Talu") and kind[0] in "LM":
        return "SA"
    if kind in ("Mn", "Mc", "Me", "Cc", "Cf"):
        return "CM"
    if kind == "Nd" and not wide:
        return "NU"
    if kind in ("Ps", "Pe"):
        return "OP" if kind == "Ps" else "CL"
    if kind in ("Pi", "Pf"):
        return "QU"
    if kind == "Sc":
        return "PR"
    if script == "Hebr" and kind == "Lo":
        return "HL"
    if wide or 0x2e80 <= c < 0x3000 or 0x3400 <= c < 0xa000 or 0x1f000 <= c < 0x1fb00 and kind in ("So", "Cn") or 0x20000 <= c < 0x3fffe or c in (0x231a, 0x231b, 0x2600, 0x2601, 0x2602, 0x2603, 0x2614, 0x2615):
        return "ID"
    return "AL"


def joining():
    """Arabische Buchstaben: 1 = verbindet sich nur mit dem davor, 2 = mit beiden, 3 = verlängert. Das verraten die fertigen Formen."""
    forms = {}
    for c in (*range(0xfb50, 0xfe00), *range(0xfe70, 0xff00)):
        parts = unicodedata.decomposition(chr(c)).split()
        if len(parts) == 2:
            forms.setdefault(int(parts[1], 16), set()).add(parts[0])
    kinds = {c: 2 if "<initial>" in own else 1 for c, own in forms.items() if "<final>" in own}
    kinds.update({0x640: 3, 0x200d: 3})
    return kinds


def ranges(value):
    parts, last = [], None
    for c in range(MOST):
        now = value(c)
        if now != last:
            parts.append(c << 8 | now)
            last = now
    return parts


def table(name, what, parts):
    lines, line = [], "   "
    for part in parts:
        text = f" {part:#x},"
        if len(line) + len(text) > 158:
            lines.append(line)
            line = "   "
        line += text
    return f"/// {what}\npub const {name}: [u32; {len(parts)}] = [\n" + "\n".join([*lines, line]) + "\n];\n"


scripts = ["Zyyy", "Zinh"]
def script(c):
    own = more.script(chr(c))
    own = "Zyyy" if own == "Zzzz" else own
    if own not in scripts:
        scripts.append(own)
    return scripts.index(own)


def pairs():
    """Klammern, die zusammengehören. Offene zuerst, danach ihre schließende"""
    every = [c for c in range(MOST) if unicodedata.category(chr(c)) in ("Ps", "Pe") and unicodedata.mirrored(chr(c)) and unicodedata.bidirectional(chr(c)) == "ON"]
    names = {unicodedata.name(chr(c)): c for c in every}
    found = []
    for name, c in names.items():
        other = names.get(name.replace("LEFT", "RIGHT"))
        if "LEFT" in name and other:
            found.append((c, other))
    found += [(0x0f3a, 0x0f3b), (0x0f3c, 0x0f3d), (0x169b, 0x169c)]
    return sorted(set(found))


def composed():
    """Buchstabe und Akzent, für die es zusammen ein eigenes Zeichen gibt"""
    found = []
    for c in range(MOST):
        parts = unicodedata.decomposition(chr(c)).split()
        if len(parts) == 2 and parts[0][0] != "<" and unicodedata.normalize("NFC", chr(c)) == chr(c):
            found.append((*(int(part, 16) for part in parts), c))
    return sorted(found)


together = composed()
bidi_table = ranges(lambda c: BIDI.index(bidi(c)))
break_table = ranges(lambda c: BREAK.index(breaking(c)))
script_table = ranges(script)
join_kinds = joining()
join_table = ranges(lambda c: join_kinds.get(c, 0))
tags = [more.ot_tags_from_script(name)[0] for name in scripts]
brackets = pairs()
out = f"""// SPDX-License-Identifier: GPL-2.0-or-later
//! Von `tabellen.py` geschrieben, aus Unicode {unicodedata.unidata_version}. Jeder Eintrag gilt ab seinem Zeichen: vorn das Zeichen, in den letzten acht Bit der Wert.

{table("BIDI", "Schreibrichtung, siehe `bidi::Class`", bidi_table)}
{table("BREAKS", "Zeilenumbruch, siehe `lines::Class`", break_table)}
{table("SCRIPTS", "Schriftart als Stelle in `TAGS`", script_table)}
{table("JOINING", "Wie sich arabische Buchstaben verbinden", join_table)}
/// Namen der Schriftarten in OpenType
pub const TAGS: [&[u8; 4]; {len(tags)}] = [{", ".join(f'b"{tag:<4}"' for tag in tags)}];
/// Buchstabe, Akzent und das Zeichen für beide zusammen
pub const COMPOSED: [(u32, u32, u32); {len(together)}] = [{", ".join(f"({a:#x}, {b:#x}, {c:#x})" for a, b, c in together)}];
/// Klammern, die zusammengehören
pub const BRACKETS: [(u32, u32); {len(brackets)}] = [{", ".join(f"({a:#x}, {b:#x})" for a, b in brackets)}];
"""
(pathlib.Path(__file__).parent / "src/tables.rs").write_text(out, "utf-8", newline="\n")
print(len(bidi_table), len(break_table), len(script_table), len(join_table), len(tags), len(brackets), len(together))
