# SPDX-License-Identifier: GPL-2.0-or-later
"""Gibt unseren Schriften ein leeres Zeichen ohne Breite für alles, was man nicht sehen soll: Verbinder, Schreibrichtung, Auswahl der Form.

Ohne das zeichnen Programme wie Firefox dort ein Kästchen mit der Nummer, etwa „200B“. Braucht fontTools, läuft nur beim Ändern der Schriften:
    python grafik/schrift/unsichtbar.py
"""
import pathlib
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables._g_l_y_f import Glyph

UNSEEN = [*range(0x200B, 0x2010), *range(0x202A, 0x202F), *range(0x2060, 0x206A), *range(0xFE00, 0xFE10), 0xFEFF]
NAME = "unsichtbar"

for file in sorted(pathlib.Path(__file__).parent.glob("UwU[SC]*.ttf")):
    font = TTFont(file, recalcTimestamp=False)
    if NAME not in font.getGlyphOrder():
        font.setGlyphOrder([*font.getGlyphOrder(), NAME])
        font["glyf"][NAME] = Glyph()
        font["hmtx"][NAME] = (0, 0)
    for table in font["cmap"].tables:
        if table.isUnicode():
            for code in UNSEEN:
                table.cmap.setdefault(code, NAME)
    font.save(file)
    print(file.name, len(font.getGlyphOrder()))
