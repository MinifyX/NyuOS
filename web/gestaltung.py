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


# Alle Klänge der Reihe nach. Die deutschen Namen stehen in `sounds.rs`, hier die englischen.
SOUNDS = [
    ("Start und Anmelden", "Start and sign-in", {"SystemStart": "Startup, Pearls", "SystemStart-Auftauchen": "Startup, Surfacing", "SystemStart-ZweiToene": "Startup, Two Notes", "WindowsLogon": "Sign in", "WindowsUnlock": "Unlock",
        "WindowsLogoff": "Sign out", "SystemExit": "Shut down"}),
    ("Hinweise und Nachrichten", "Notices and messages", {"SystemAsterisk": "Information", "SystemExclamation": "Warning", "SystemHand": "Error", "WindowsUAC": "Administrator", "AppGPFault": "Program crashed", "Virus": "Virus found",
        "Fertig": "Done", "Notification.Default": "Notification", "Notification.SMS": "Text message", "MailBeep": "New email in the program", "Notification.Reminder": "Reminder", "MessageNudge": "Nudge", "PrintComplete": "Printing done"}),
    ("Geräte und Akku", "Devices and battery", {"DeviceConnect": "Device plugged in", "DeviceDisconnect": "Device unplugged", "DeviceFail": "Device does not work", "LowBatteryAlarm": "Battery low", "CriticalBatteryAlarm": "Battery almost empty",
        "ProximityConnection": "Tap, connected", "Notification.Proximity": "Tap, done", "Lautstaerke": "Volume changed", "MikrofonAus": "Microphone muted", "MikrofonAn": "Microphone back on", "Bildschirmfoto": "Screenshot"}),
    ("Fenster und Menüs", "Windows and menus", {"Open": "Program opens", "Close": "Program closes", "Maximize": "Window maximized", "Minimize": "Window minimized", "RestoreUp": "Window brought back", "RestoreDown": "Window made smaller again",
        "MenuPopup": "Menu opens", "MenuCommand": "Menu item chosen", "CCSelect": "Something selected", "MoveMenuItem": "Menu item moved", "ShowBand": "Toolbar shown", "ChangeTheme": "Appearance changed"}),
    ("Dateien und Browser", "Files and browser", {"EmptyRecycleBin": "Recycle bin emptied", "Navigating": "Page or folder loading", "ActivatingDocument": "Page or folder ready", "BlockedPopup": "Pop-up blocked", "SecurityBand": "Notice bar", "FeedDiscovered": "Feed found"}),
    ("Spracherkennung", "Speech recognition", {"HubOnSound": "Listening", "HubOffSound": "No longer listening", "HubSleepSound": "Waiting", "MisrecoSound": "Not understood", "DisNumbersSound": "Which one, with numbers"}),
    ("Wecker", "Alarms", dict(zip(["Notification.Looping.Alarm", *(f"Notification.Looping.Alarm{i}" for i in range(2, 11))], "Morning,Dewdrops,Getting Up,Brook,Bells,Leap,Tides,Rain,Urgent,Upwards".split(",")))),
    ("Klingeltöne", "Ringtones", dict(zip(["Notification.Looping.Call", *(f"Notification.Looping.Call{i}" for i in range(2, 11))], "Waves,Spring,Evening,Dolphin,Lantern,Pebbles,Trill,Lagoon,Cascade,Shell".split(",")))),
]


def around(key):
    """How long one round of an alarm or ring tone takes, for the page. Everything else plays once."""
    if ".Looping." not in key:
        return ""
    head = (CODE.parents[2] / f"klaenge/{key}.flac").read_bytes()[18:26]
    value = int.from_bytes(head, "big")
    assert value & (1 << 36) - 1, f"{key}.flac does not say how long it is"
    return f' data-runde="{(value & (1 << 36) - 1) / (value >> 44):.6f}"'


def sounds():
    """Die Liste aller Klänge, noch mit beiden Sprachen"""
    names = dict(re.findall(r'\n    \("([^"]+)", "([^"]+)"\)', (CODE.parent.parent / "nt/src/sounds.rs").read_text("utf-8").split("pub const FILES")[1].split("];")[0]))
    listed = [key for *_, group in SOUNDS for key in group]
    assert sorted(listed) == sorted(names), f"Klänge passen nicht: {set(listed) ^ set(names)}"
    # Wecker und Klingeltöne heißen als Datei mit Nummer.
    row = lambda key, english: f'<button type="button" data-klang="/laden/klang/{key}.mp3"{around(key)}>%PLAY%<span>{{{{{re.sub("^(Wecker|Klingelton) [0-9]+ ", "", names[key])}||{english}}}}}</span></button>'
    return "".join(f'<h4>{{{{{german}||{english}}}}}</h4><div>{"".join(row(*one) for one in group.items())}</div>' for german, english, group in SOUNDS), len(names)


ARROW = '<svg viewBox="0 0 200 200" aria-hidden="true"><path d="M100 34L100 128M62 92L100 130L138 92M42 166L158 166"/></svg>'


def singles(english):
    """Jeder Klang einzeln zum Anhören und Laden. Was lange läuft, steht vorn, das nimmt man am ehesten als Wecker oder Klingelton."""
    names = dict(re.findall(r'\n    \("([^"]+)", "([^"]+)"\)', (CODE.parent.parent / "nt/src/sounds.rs").read_text("utf-8").split("pub const FILES")[1].split("];")[0]))
    code = (CODE / "sign.rs").read_text("utf-8")
    play, kinds = sign("PLAY", code), {6: ("Wecker", "Alarm"), 7: ("Klingelton", "Ringtone")}
    out = []
    for at in (6, 7, *range(6)):
        *title, group = SOUNDS[at]
        rows = ""
        for key, foreign in group.items():
            name = foreign if english else re.sub("^(Wecker|Klingelton) [0-9]+ ", "", names[key])
            file = " ".join(("NyuOS", *([kinds[at][english]] if at in kinds else []), name.replace(",", "")))
            rows += (f'<div><button type="button" data-ton="/laden/klang/{key}.mp3"{around(key)}>{play}<span>{name}</span></button>'
                     f'<a href="/laden/klang/{key}.m4a" download="{file}.m4a" aria-label="{name}{" download" if english else " herunterladen"}">{ARROW}</a></div>')
        out.append(f'<details{" open" if at == 6 else ""}><summary>{title[english]}</summary><div class="einzeln">{rows}</div></details>')
    return "".join(out)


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


# Was auf der Startseite kein eigenes Bild hat: Zeichen, Farbe, Name und ein kurzer Satz, deutsch und englisch
PRINTER = '<svg viewBox="0 0 200 200" aria-hidden="true"><path d="M58 78L58 34L142 34L142 78M58 142L34 142L34 78L166 78L166 142L142 142M58 116L142 116L142 168L58 168z"/></svg>'
REST = [
    ("SLIDERS", "e8628f", "Einrichtung", "In sechs kurzen Schritten fertig", "Setup", "Done in six short steps"),
    ("PULSE", "1f9d76", "Systemmonitor", "Zeigt, was deinen PC bremst", "System monitor", "Shows what slows your PC down"),
    ("CHIP", "4f6bd8", "Admin Center", "Dienste, Geräte und Ereignisse", "Admin Center", "Services, devices and events"),
    ("PROMPT", "3b3a42", "Eingabezeile", "Mit cmd.exe und SSH", "Terminal", "With cmd.exe and SSH"),
    ("BELL", "e58a2b", "Kontrollzentrum", "Schalter und Mitteilungen", "Control center", "Switches and notifications"),
    (None, "2f8fe0", "Drucken", "Sichert Dokumente als PDF", "Printing", "Saves documents as a PDF"),
    ("CALM", "8a5ce6", "Wohlbefinden", "Hilft gegen endloses Scrollen", "Wellbeing", "Helps against endless scrolling"),
    ("PLAY", "c2527f", "Hintergründe", "Können sich auch bewegen", "Wallpapers", "They can move, too"),
    ("PERSON", "4f6bd8", "Mehrere Benutzer", "Jeder mit PIN oder Kennwort", "Several users", "Each with a PIN or password"),
    ("SCREEN", "1597a5", "Bildschirme", "Auch mehrere nebeneinander", "Displays", "Several side by side, too"),
    ("DRIVE", "2f8fe0", "Laufwerke", "Zeigen, was noch frei ist", "Drives", "They show what is still free"),
    ("KEYBOARD", "c2527f", "Tastatur", "Viele Sprachen, eigene Kürzel", "Keyboard", "Many languages, your own shortcuts"),
]


def rest(english):
    """Die Kärtchen unter den großen Bildern der Startseite"""
    code = (CODE / "sign.rs").read_text("utf-8")
    return '<ul class="rest">' + "".join(f'<li style="--f:#{color}"><i>{sign(name, code) if name else PRINTER}</i><div><h3>{words[2 * english]}</h3><p>{words[2 * english + 1]}</p></div></li>'
        for name, color, *words in REST) + "</ul>"


# What works and what comes, by topic. A "!" in front: nothing works there yet. The home page and "What works" both show it, in German and English.
STATE = [
    ("PROMPT", "4f6bd8", "Programme", "Notepad++, 7-Zip, PuTTY, Git und Node.js, unverändert, mit 64 und 32 Bit", "VLC, VS Code und Discord, danach Office. Später auch Linux-Programme",
     "Programs", "Notepad++, 7-Zip, PuTTY, Git and Node.js, unmodified, 64-bit and 32-bit", "VLC, VS Code and Discord, then Office. Linux programs later"),
    ("GLOBE", "2f8fe0", "Internet", "Firefox, Chrome und vier weitere Browser zeigen Seiten und spielen Videos mit Ton", "Browser, die im Alltag nie hängen bleiben, und mehr Videoformate",
     "Internet", "Firefox, Chrome and four more browsers show pages and play videos with sound", "Browsers that never get stuck, and more video formats"),
    ("SCREEN", "8a5ce6", "Oberfläche", "Fenster, Startmenü, Suche, Mitteilungen, hell und dunkel, mehrere Bildschirme", "Mehr Sprachen, zuerst Englisch, Französisch, Spanisch, Portugiesisch, Japanisch und Chinesisch",
     "Interface", "Windows, start menu, search, notifications, light and dark, several screens", "More languages, starting with English, French, Spanish, Portuguese, Japanese and Chinese"),
    ("DIRECTORY", "e58a2b", "Eigene Apps", "Dateien, Editor, Rechner, Fotos, Musik, Malen, Uhr und einige mehr", "Mail, Kontakte, Nachrichten und eine App fürs Handy",
     "Our own apps", "Files, editor, calculator, photos, music, painting, clock and a few more", "Mail, contacts, messages and an app for your phone"),
    ("SHIELD", "1f9d76", "Schutz", "Eine Firewall, die erst fragt, eine Sandbox, und ein Schutz vor Programmen, die Dateien verschlüsseln", "Erkennen bekannter Schädlinge und Anmelden mit Finger oder Gesicht",
     "Protection", "A firewall that asks first, a sandbox, and protection against programs that encrypt files", "Recognizing known malware, and signing in with finger or face"),
    ("DRIVE", "1597a5", "Dein PC", "Läuft in einer virtuellen Maschine, mit Ton, Netzwerk, USB und Ordnern auf dem NAS", "Installieren auf echten PCs, WLAN, Bluetooth und echte Drucker",
     "Your PC", "Runs in a virtual machine, with sound, network, USB and folders on a NAS", "Installing it on real PCs, Wi-Fi, Bluetooth and real printers"),
    ("GAMEPAD", "e8628f", "Spiele", "!Dafür fehlt die 3D-Grafik", "3D-Grafik, Controller, und Anti-Cheat ohne Rootkit",
     "Games", "!3D graphics are missing for that", "3D graphics, controllers, and anti-cheat without a rootkit"),
]


def state(english):
    """The overview of what works and what comes"""
    code = (CODE / "sign.rs").read_text("utf-8")
    now, none, later = ("Works now", "Not yet", "Still to come") if english else ("Geht schon", "Noch nichts", "Kommt noch")
    row = lambda name, color, *words: (f'<li style="--f:#{color}"><h3><i>{sign(name, code)}</i>{words[3 * english]}</h3>'
        f'<div class="{"nichts" if words[3 * english + 1][0] == "!" else "geht"}"><b>{none if words[3 * english + 1][0] == "!" else now}</b><p>{words[3 * english + 1].lstrip("!")}</p></div><div class="kommt"><b>{later}</b><p>{words[3 * english + 2]}</p></div></li>')
    return '<ul class="stand">' + "".join(row(*one) for one in STATE) + "</ul>"


def tones():
    """Hell, kurz vor und kurz nach dem Wechsel der Schrift, Nacht, je Farbe"""
    first = {name: int(value, 16) for name, value in re.findall(r"pub const (\w+): Color = 0x([0-9a-f]{6});", (CODE / "theme.rs").read_text("utf-8"))}
    # ON_ACCENT liegt eine Stufe neben reinem Weiß, damit der Quellcode beides unterscheiden kann.
    first["ON_ACCENT"] = 0xffffff
    rest = re.findall(r"\[(\w+), 0x(\w{6}), 0x(\w{6}), 0x(\w{6})\]", (CODE / "shade.rs").read_text("utf-8"))
    return {name: [f"#{first[name]:06x}", *(f"#{one}" for one in more)] for name, *more in rest}


def pages():
    """Beide Seiten, noch ohne Kopf, Leiste und Fuß"""
    page = (Path(__file__).parent / "design/vorlage.html").read_text("utf-8")
    code, tone = (CODE / "sign.rs").read_text("utf-8"), tones()
    listed, count = sounds()
    page = page.replace("<!-- KLAENGE -->", listed).replace("<!-- ANZAHL -->", str(count))
    page = re.sub(r"%([A-Z_]+)%", lambda found: sign(found[1], code), page)
    page = page.replace("<!-- ZEICHEN -->", "".join(f'<figure>{sign(name, code)}<figcaption>{name.lower().replace("_", " ")}</figcaption></figure>' for name in SIGNS))
    page = page.replace("<!-- FARBEN -->", "".join(f"--{css}:{tone[name][0]};" for name, css, *_ in (*SHOWN, *HIDDEN)))
    out = {}
    for at, path in enumerate(("design/index.html", "en/design/index.html")):
        values = {"farben": [[css, tone[name], [german, english][at]] for name, css, german, english in SHOWN], "weitere": [[css, tone[name]] for name, css in HIDDEN]}
        text = re.sub(r"\{\{(.*?)\|\|(.*?)\}\}", lambda found: found[at + 1], page, flags=re.S)
        long = [one for one in re.findall(r'role="radio"[^>]*>([^<]+)<', text) if len(one) > 12]
        assert not long, f"Höchstens 12 Zeichen je Auswahl: {long}"
        assert "{{" not in text and "||" not in text, "Übersetzung unvollständig"
        out[path] = text.replace("<!-- WERTE -->", json.dumps(values, ensure_ascii=False)).encode()
    return out
