# SPDX-License-Identifier: GPL-2.0-or-later
"""Symbole der Browser, die NyuOS unter „Standardprogramme“ zum Installieren anbietet, damit man sie schon vorher erkennt.

Sie gehören den Herstellern und stehen deshalb nicht im Repo. Der Bau holt sie von deren eigenen Seiten und hebt sie unter `build` auf. Was sich
nicht laden lässt, fehlt eben, dann zeigt NyuOS eine Weltkugel. Edge fehlt zurzeit, Microsoft lässt nur Browser auf die Seite.
"""
import concurrent.futures
import pathlib
import re
import struct
import urllib.parse
import urllib.request

PAGES = {"firefox": "https://www.firefox.com/en-US/", "chrome": "https://www.google.com/chrome/", "brave": "https://brave.com/",
         "opera": "https://www.opera.com/", "vivaldi": "https://vivaldi.com/"}
KEPT = pathlib.Path(__file__).parent / "build" / "browserzeichen"
MOST = 1 << 20


def load(address):
    with urllib.request.urlopen(urllib.request.Request(address, headers={"User-Agent": "Mozilla/5.0"}), timeout=10) as answer:
        return answer.read(4 * MOST)


def picture(page):
    """Das größte PNG, das die Seite als ihr Symbol nennt"""
    found = []
    for link in re.findall(r"<link[^>]*rel=[\"']?[^\"'>]*icon[^>]*>", load(page).decode("utf-8", "replace")):
        address, size = re.search(r"href=[\"']?([^\"' >]+\.png)", link), re.search(r"sizes=[\"']?(\d+)x", link)
        if address and size and int(size[1]) <= 256:
            found.append((int(size[1]), urllib.parse.urljoin(page, address[1])))
    data = load(max(found)[1])
    if not data.startswith(b"\x89PNG\r\n\x1a\n") or len(data) > MOST:
        raise ValueError("kein PNG")
    return data


def icon(data):
    """Dasselbe Bild als .ico, so lesen es alle Funktionen für Symbole."""
    width, height = struct.unpack_from(">2I", data, 16)
    return struct.pack("<3H4B2H2I", 0, 1, 1, width & 255, height & 255, 0, 0, 1, 32, len(data), 22) + data


def shipped():
    def one(name):
        file = KEPT / f"{name}.png"
        try:
            if not file.exists():
                data = picture(PAGES[name])
                KEPT.mkdir(parents=True, exist_ok=True)
                file.write_bytes(data)
            return f"Windows/Symbole/{name}.ico", icon(file.read_bytes())
        except (OSError, ValueError) as error:
            print(f"Symbol von {name} fehlt: {error}")
    with concurrent.futures.ThreadPoolExecutor() as pool:
        return dict(filter(None, pool.map(one, PAGES)))


if __name__ == "__main__":
    print({name: len(data) for name, data in shipped().items()})
