# SPDX-License-Identifier: GPL-2.0-or-later
"""Zeichen, die UwU Sans und UwU Console fehlen, für alles, was NyuOS selbst zeichnet: Griechisch, Kyrillisch, alle lateinischen Buchstaben, Lautschrift, Kana und Zeichen.

Nimmt sie aus Noto und schreibt NotoSans-mehr.schrift, das Format steht in `umrisse.swift`. Chinesisch, Koreanisch und Emojis wären dafür zu groß, die liest `far.rs` einzeln von der Platte.
Mit `holen ORDNER` macht es vorher aus den Dateien des Noto-Projekts die festen Fassungen in diesem Ordner:
    NotoSans[wdth,wght].ttf aus github.com/google/fonts (ofl/notosans), NotoSansCJKjp-VF.ttf aus github.com/notofonts/noto-cjk (Sans/Variable/TTF)
Aufruf: python mehr.py [holen ORDNER] (braucht fontTools)
"""
import pathlib
import struct
import sys
from fontTools.pens.basePen import BasePen
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

HERE = pathlib.Path(__file__).parent
SOURCES = {"NotoSans.ttf": ("NotoSans[wdth,wght].ttf", {"wght": 400, "wdth": 100}), "NotoSansCJK.ttf": ("NotoSansCJKjp-VF.ttf", {"wght": 400})}
RANGES = {
    "NotoSans.ttf": [(0x180, 0x36F), (0x370, 0x3FF), (0x400, 0x52F), (0x1E00, 0x1EFF), (0x2000, 0x22FF)],
    "NotoSansCJK.ttf": [(0x2000, 0x27BF), (0x2900, 0x2BFF), (0x3000, 0x30FF), (0xFF61, 0xFF9F), (0xFFE0, 0xFFE6)],
}


class Shape(BasePen):
    def __init__(self, glyphs, units):
        super().__init__(glyphs)
        self.data, self.units = bytearray(), units

    def put(self, command, *points):
        self.data.append(command)
        for x, y in points:
            self.data += struct.pack("<2h", round(x * 1000 / self.units), round(y * 1000 / self.units))

    def _moveTo(self, point):
        self.put(1, point)

    def _lineTo(self, point):
        self.put(2, point)

    def _qCurveToOne(self, a, end):
        self.put(3, a, end)


def main():
    if sys.argv[1:2] == ["holen"]:
        for name, (source, where) in SOURCES.items():
            instancer.instantiateVariableFont(TTFont(pathlib.Path(sys.argv[2]) / source), where).save(HERE / name)
    known = {name: TTFont(HERE / name).getBestCmap() for name in ("UwUSans-Regular.ttf", "UwUConsole-Regular.ttf")}
    found = {}
    for name, ranges in RANGES.items():
        font = TTFont(HERE / name)
        glyphs, codes, units = font.getGlyphSet(), font.getBestCmap(), font["head"].unitsPerEm
        for code in (code for first, last in ranges for code in range(first, last + 1)):
            if code in codes and code not in found and not all(code in own for own in known.values()):
                pen = Shape(glyphs, units)
                glyphs[codes[code]].draw(pen)
                found[code] = (round(glyphs[codes[code]].width * 1000 / units), bytes(pen.data) + b"\0")
    table, shapes = b"", b""
    for code, (width, shape) in sorted(found.items()):
        table += struct.pack("<I2HI", code, width, 0, len(shapes))
        shapes += shape
    data = b"NYSF" + struct.pack("<4H", 1000, 1069, 293, len(found)) + table + shapes
    (HERE / "NotoSans-mehr.schrift").write_bytes(data)
    print(len(found), "Zeichen,", len(data), "Bytes")


main()
