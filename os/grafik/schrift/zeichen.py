# SPDX-License-Identifier: GPL-2.0-or-later
"""Zeichnet UwUZeichen.ttf: die Zeichen für Fensterknöpfe, die Programme wie Firefox aus den Symbolschriften von Windows holen.

Selbst gezeichnet nach den Knöpfen in unseren Titelleisten, siehe `src/tabs.rs`. Von Windows stammen nur die Nummern der Zeichen. Zehn Punkte je
Geviert: Firefox nimmt die Schrift in dieser Größe, so liegen alle Kanten genau auf Bildpunkten.
Aufruf: python zeichen.py (braucht fontTools)
"""
import pathlib
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

UNIT, SIDE, WIDE = 100, 10, 2


def box(left, top, right, bottom):
    return [(left, top), (right, top), (right, bottom), (left, bottom)]


def frame(left, top, right, bottom):
    return [box(left, top, right, bottom), box(left + WIDE, top + WIDE, right - WIDE, bottom - WIDE)[::-1]]


def cross():
    thin, middle = WIDE * 0.7071, SIDE / 2
    return [[(0, thin), (thin, 0), (middle, middle - thin), (SIDE - thin, 0), (SIDE, thin), (middle + thin, middle), (SIDE, SIDE - thin),
             (SIDE - thin, SIDE), (middle, middle + thin), (thin, SIDE), (0, SIDE - thin), (middle - thin, middle)]]


SMALL = 7  # Das hintere Fenster schaut oben rechts hervor.
SHAPES = {
    "minimize": [box(0, (SIDE - WIDE) / 2, SIDE, (SIDE + WIDE) / 2)],
    "maximize": frame(0, 0, SIDE, SIDE),
    "restore": frame(0, SIDE - SMALL, SMALL, SIDE) + [[(3, 0), (SIDE, 0), (SIDE, 7), (8, 7), (8, WIDE), (3, WIDE)]],
    "close": cross(),
}
# Je zwei Nummern, die zweite nimmt Firefox bei hohem Kontrast.
CODES = {"minimize": (0xe921, 0xef2d), "maximize": (0xe922, 0xef2e), "restore": (0xe923, 0xef2f), "close": (0xe8bb, 0xef2c)}


def glyph(contours):
    pen = TTGlyphPen(None)
    for points in contours:
        points = [(round(x * UNIT), round((SIDE - y) * UNIT)) for x, y in points]
        pen.moveTo(points[0])
        for point in points[1:]:
            pen.lineTo(point)
        pen.closePath()
    return pen.glyph()


size = SIDE * UNIT
font = FontBuilder(size, isTTF=True)
font.setupGlyphOrder([".notdef", *SHAPES])
font.setupCharacterMap({code: name for name, codes in CODES.items() for code in codes})
font.setupGlyf({".notdef": glyph(frame(0, 0, SIDE, SIDE))} | {name: glyph(shape) for name, shape in SHAPES.items()})
font.setupHorizontalMetrics({name: (size, 0) for name in font.font.getGlyphOrder()})
font.setupHorizontalHeader(ascent=size, descent=0)
font.setupNameTable({"copyright": "Copyright 2026 MinifyX", "familyName": "UwU Zeichen", "styleName": "Regular", "uniqueFontIdentifier": "UwU Zeichen 1",
                     "fullName": "UwU Zeichen", "version": "Version 1.0", "psName": "UwUZeichen-Regular"}, mac=False)
font.setupOS2(sTypoAscender=size, sTypoDescender=0, sTypoLineGap=0, usWinAscent=size, usWinDescent=0)
font.setupPost()
font.font["head"].created = font.font["head"].modified = 0
font.font.recalcTimestamp = False
font.save(pathlib.Path(__file__).with_name("UwUZeichen.ttf"))
