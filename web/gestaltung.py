# SPDX-License-Identifier: GPL-2.0-or-later
"""Baut die Seite zum Design in beiden Sprachen aus design/vorlage.html. Farben und Zeichen kommen aus dem Quellcode von NyuOS, so stimmen sie immer."""
import json, math, re
from pathlib import Path

CODE = Path(__file__).parent.parent / "os/grafik/src"
STROKE = re.compile(r"Stroke::(Line|Curve|Arc|Dot)\(")
# Diese Farben zeigt die Seite: Name im Quellcode, Name als CSS-Variable, wofür (Deutsch, Englisch)
SHOWN = [("CANVAS", "canvas", "Hintergrund in Fenstern", "Background in windows"), ("SURFACE", "surface", "Karten, Listen, Felder", "Cards, lists, fields"),
         ("ELEVATED", "elevated", "Unter dem Mauszeiger", "Under the pointer"), ("SELECTED", "selected", "Gewählte Zeile", "Selected row"),
         ("INK", "ink", "Text", "Text"), ("MUTED", "muted", "Text zweiter Ordnung", "Secondary text"), ("FAINT", "faint", "Zeichen, die nichts tun", "Icons that do nothing"),
         ("BORDER", "border", "Rand von Knöpfen und Menüs", "Edge of buttons and menus"), ("CONTROL", "control", "Rand von Eingaben", "Edge of inputs"),
         ("ACCENT", "accent", "Wichtigste Aktion", "Main action"), ("ON_ACCENT", "on-accent", "Schrift darauf", "Text on top of it"),
         ("DANGER", "danger", "Fehler und Löschen", "Errors and deleting"), ("CAUTION", "caution", "Hinweis, Schrift", "Notice, text"),
         ("CAUTION_BACK", "caution-back", "Hinweis, Fläche", "Notice, surface")]
HIDDEN = [("FRAME", "frame"), ("HAIRLINE", "hairline")]
# In dieser Reihenfolge im Raster. Der Name im Quellcode steht darunter.
SIGNS = """GEAR SLIDERS LENS BELL MORE CHECK PLUS PEN BIN WIPE LOAD RESTART POWER LOCK SIGN_OUT KEY PIN FINGER FACE SHIELD PERSON SUN MOON TIMER PLAY PULSE BOLT CALM GLOBE NET INFO WARNING
SCREEN DRIVE CHIP DIRECTORY CONSOLE PROMPT KEYBOARD LIST SUM BUBBLE SOUND SOUND_LOUD SOUND_OFF MICROPHONE MICROPHONE_OFF HEADSET NOTE GAMEPAD EYE BACK FORWARD""".split()


def number(value):
    return f"{value:.1f}".rstrip("0").rstrip(".")


def sign(name, code):
    """Ein Zeichen als SVG, 200 breit wie im Quellcode"""
    body = re.search(rf"pub const {name}: &\[Stroke\] = &\[(.+?)\];\n", code, re.S)
    assert body, f"Zeichen {name} fehlt"
    line, dots = "", ""
    for kind, rest in re.findall(r"Stroke::(Line|Curve|Arc|Dot)\((.+?)(?=, Stroke::|,\s+Stroke::|$)", body[1], re.S):
        n = [int(one) for one in re.findall(r"-?\d+", rest)]
        if kind == "Line":
            line += "M" + "L".join(f"{x} {y}" for x, y in zip(n[::2], n[1::2])) + ("z" if n[:2] == n[-2:] else "")
        elif kind == "Curve":
            line += "M{} {}C{} {} {} {} {} {}".format(*n)
        elif kind == "Dot":
            dots += '<circle cx="{}" cy="{}" r="{}"/>'.format(*n)
        else:
            x, y, radius, start, length = n
            at = lambda angle: f"{number(x + radius * math.sin(math.radians(angle)))} {number(y - radius * math.cos(math.radians(angle)))}"
            # Ein ganzer Kreis braucht in SVG zwei Bögen.
            parts = [length / 2] * 2 if length == 360 else [length]
            line += f"M{at(start)}"
            for part in parts:
                start += part
                line += f"A{radius} {radius} 0 {int(part > 180)} 1 {at(start)}"
    return f'<svg viewBox="0 0 200 200" aria-hidden="true">{f"""<path d="{line}"/>""" if line else ""}{dots}</svg>'


def tones():
    """Hell, gedämpft, dunkel, ganz dunkel je Farbe"""
    first = {name: int(value, 16) for name, value in re.findall(r"pub const (\w+): Color = 0x([0-9a-f]{6});", (CODE / "theme.rs").read_text("utf-8"))}
    # ON_ACCENT liegt eine Stufe neben reinem Weiß, damit der Quellcode beides unterscheiden kann.
    first["ON_ACCENT"] = 0xffffff
    rest = re.findall(r"\[(\w+), 0x(\w{6}), 0x(\w{6}), 0x(\w{6})\]", (CODE / "shade.rs").read_text("utf-8"))
    return {name: [f"#{first[name]:06x}", *(f"#{one}" for one in more)] for name, *more in rest}


def pages():
    """Beide Seiten, noch ohne Kopf, Leiste und Fuß"""
    page = (Path(__file__).parent / "design/vorlage.html").read_text("utf-8")
    code, tone = (CODE / "sign.rs").read_text("utf-8"), tones()
    page = re.sub(r"%([A-Z_]+)%", lambda found: sign(found[1], code), page)
    page = page.replace("<!-- ZEICHEN -->", "".join(f'<figure>{sign(name, code)}<figcaption>{name.lower().replace("_", " ")}</figcaption></figure>' for name in SIGNS))
    page = page.replace("<!-- FARBEN -->", "".join(f"--{css}:{tone[name][0]};" for name, css, *_ in (*SHOWN, *HIDDEN)))
    out = {}
    for at, path in enumerate(("design/index.html", "en/design/index.html")):
        values = {"farben": [[css, tone[name], [german, english][at]] for name, css, german, english in SHOWN], "weitere": [[css, tone[name]] for name, css in HIDDEN]}
        text = re.sub(r"\{\{(.*?)\|\|(.*?)\}\}", lambda found: found[at + 1], page, flags=re.S)
        assert "{{" not in text and "||" not in text, "Übersetzung unvollständig"
        out[path] = text.replace("<!-- WERTE -->", json.dumps(values, ensure_ascii=False)).encode()
    return out
