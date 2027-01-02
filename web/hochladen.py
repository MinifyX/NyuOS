# SPDX-License-Identifier: GPL-2.0-or-later
"""Baut nyuos.de und bringt die Seite per SSH auf den Webserver: python web/hochladen.py [--nur-bauen]

Wohin, steht in der Umgebungsvariable NYUOS_WEB_ZIEL (ein Name aus der SSH-Konfiguration). Zum Bauen allein braucht es sie nicht.
Fragen und Antworten für Suchmaschinen kommen aus der Seite selbst, so passen beide immer zusammen."""
import hashlib, html, importlib.util, io, json, os, re, shutil, subprocess, sys, tarfile, tempfile
from concurrent.futures import ThreadPoolExecutor
from datetime import date, timedelta
from pathlib import Path

import gestaltung, sprachen

WEB = Path(__file__).parent
OUT = WEB.parent / "os/build/web"
SITE, FOLDER = "https://nyuos.de/", "/var/www/vhosts/nyuos.de"
LOOKS = ["hell", "dunkel", "rosa", "nacht"]
PAGES = {"": "NyuOS", "was-laeuft/": "Was läuft", "downloads/": "Downloads", "design/": "Design", "fragen/": "Fragen"}
# Dieselben Seiten für alle, die kein Deutsch lesen, in derselben Reihenfolge
ENGLISH = {"en/": "NyuOS", "en/what-works/": "What works", "en/downloads/": "Downloads", "en/design/": "Design", "en/faq/": "FAQ"}
# And in more languages, made from the English ones with the texts in web/texte/. The design page stays German and English.
MORE = {f"{folder}/{path[3:]}": (folder, path) for folder in sprachen.LANGUAGES for path in ENGLISH if path != "en/design/"}


def twins(part):
    """The same page in every language: what browsers call the language, what people call it, and the path"""
    english = MORE[part][1] if part in MORE else part if part in ENGLISH else dict(zip(PAGES, ENGLISH))[part]
    german = dict(zip(ENGLISH, PAGES))[english]
    return [("de", "Deutsch", german), ("en", "English", english), *((*sprachen.LANGUAGES[folder][:2], path) for path, (folder, of) in MORE.items() if of == english)]


# Das entsteht beim Bauen aus klaenge/: das Soundpaket und ein paar Töne zum Anhören.
SOUNDS = {"laden/ton-start.mp3": "SystemStart", "laden/ton-nachricht.mp3": "Notification.Default", "laden/ton-geraet.mp3": "DeviceConnect", "laden/ton-fertig.mp3": "Fertig", "laden/ton-wecker.mp3": "Notification.Looping.Alarm3"}
PACK = "laden/nyuos-klaenge-windows.zip"
# Diese Bilder bringt das System selbst mit, sie liegen nur dort.
SCENES = {f"laden/nyuos-{key}-{time}.jpg": WEB.parent / f"os/disk/Windows/Bilder/{folder}/{time}.jpg"
          for key, folder in (("brouwersdam", "Brouwersdam, Zeeland"), ("lescala", "L'Escala, Costa Brava")) for time in ("morgen", "tag", "abend", "daemmerung", "nacht")}
FILES = [*(f"{part}index.html" for part in (*PAGES, *ENGLISH)), "404.html", "impressum/index.html", "datenschutz/index.html", "robots.txt", "llms.txt", "text.css", "seite.css", "seite.js", "ring.js", "hallo.js", "sprache.js",
         "logo.svg", "favicon.svg", "favicon.ico", "apple-touch-icon.png", "vorschau.png", "firefox.webp", "notepad.webp", "player.webp", "spark.webp", "automationen.webp", "nyu.webp", "uwu-sans.woff2", "OFL.txt",
         "design.css", "design.js", "regler.js", "uwu-console.woff2", "design-firefox.webp",
         "7zip.webp", "putty.webp", "vscode.webp", "vlc.webp", "startmenue.webp", "suche.webp", "sperrbild.webp", "uhr.webp", "klaenge.webp", "dunkel.webp", "speicherplatz.webp", "dateien.webp", "karte-netz.webp", "karte-virus.webp",
         "agent-einstellungen.webp", "agent-ziel.webp", "agent-stoppen.webp", "zeiger.webp", *(f"ring-{look}.webp" for look in LOOKS), "mondnacht.webp",
         *(f"laden/nyuos-ring-{look}{size}.png" for look in LOOKS for size in ("", "-ultrawide", "-superwide", "-macbook")),
         *(f"laden/nyuos-mondnacht{size}.png" for size in ("", "-ultrawide", "-macbook")),
         *(name for place in ("brouwersdam", "lescala") for time in ("morgen", "tag", "abend", "daemmerung", "nacht") for name in (f"{place}-{time}.webp", f"laden/nyuos-{place}-{time}.jpg")),
         # Aus denselben Bildern gepackt mit macos.py
         "laden/nyuos-brouwersdam-macos.heic", "laden/nyuos-lescala-macos.heic",
         "laden/nyu-cursors-windows.zip", "laden/nyu-cursors-macos.zip"]


def data(part, page):
    """Angaben für Suchmaschinen nach schema.org"""
    text = lambda part: html.unescape(re.sub(r"<[^>]+>", "", part)).strip()
    title, about = text(re.search(r"<title>(.+?)</title>", page)[1]), text(re.search(r'name="description" content="(.+?)"', page)[1])
    maker = {"@type": "Organization", "@id": SITE + "#minifyx", "name": "MinifyX", "url": "https://minifyx.de/"}
    site = {"@type": "WebSite", "@id": SITE + "#seite", "url": SITE, "name": "NyuOS", "inLanguage": "de", "publisher": {"@id": maker["@id"]}}
    if not part:
        things = [site | {"description": about},
                  {"@type": "SoftwareSourceCode", "@id": SITE + "#nyuos", "name": "NyuOS", "url": SITE, "description": about, "image": SITE + "vorschau.png",
                   "programmingLanguage": "Rust", "creativeWorkStatus": "In Entwicklung", "codeRepository": "https://github.com/MinifyX/NyuOS", "sameAs": ["https://instagram.com/nyuos.de/"],
                   "license": "https://spdx.org/licenses/GPL-2.0-or-later.html", "author": {"@id": maker["@id"]},
                   "keywords": "Betriebssystem, Rust, Kernel, Windows-Programme, KI-Agenten, Sandbox"}]
    else:
        own = {"@type": "WebPage", "@id": SITE + part, "url": SITE + part, "name": title, "description": about, "inLanguage": sprachen.LANGUAGES[MORE[part][0]][0] if part in MORE else "en" if part in ENGLISH else "de",
               "isPartOf": {"@id": site["@id"]}, "dateModified": str(date.today())}
        if part == "fragen/" or part.endswith("/faq/"):
            asks = re.findall(r"<summary>(.+?)</summary><p>(.+?)</p>", page)
            assert len(asks) >= 5, "Fragen nicht gefunden"
            own |= {"@type": "FAQPage", "mainEntity": [
                {"@type": "Question", "name": text(ask), "acceptedAnswer": {"@type": "Answer", "text": text(answer)}} for ask, answer in asks]}
        things = [site, own, {"@type": "BreadcrumbList", "itemListElement": [
            {"@type": "ListItem", "position": n, "name": name, "item": SITE + path} for n, (path, name) in enumerate((("", "NyuOS"), (part, PAGES.get(part) or (next(name for _, name, path in twins(part) if path == part) if part.count("/") == 1 else title))), 1)]}]
    return {"@context": "https://schema.org", "@graph": [maker, *things]}


GLOBE = '<svg viewBox="0 0 200 200" aria-hidden="true"><path d="M100 30A70 70 0 1 1 100 170A70 70 0 1 1 100 30M30 100L170 100M100 30C60 75 60 125 100 170M100 30C140 75 140 125 100 170"/></svg>'
BY_AI = 'This page was translated by AI. Does something sound wrong? Write to <a href="mailto:nyuos@nyuos.de">nyuos@nyuos.de</a>.'
TEXTS = {folder: sprachen.Texts(folder) for folder in sprachen.LANGUAGES}


def here(page, folder):
    """Links to pages that exist in this language go there."""
    return re.sub(r'href="/en/([^"]*)"', lambda at: f'href="/{folder}/{at[1]}"' if f"{folder}/{at[1].split('#')[0]}" in MORE else at[0], page)


def foreign(folder):
    """The pages of one language, still without head, bar and foot, and its texts"""
    texts, pages = TEXTS[folder], {}
    for path, (of, english) in MORE.items():
        if of == folder:
            page = (WEB / english / "index.html").read_text("utf-8")
            for mark, made in (("REST", gestaltung.rest), ("STAND", gestaltung.state), ("EINZELN", gestaltung.singles)):
                page = page.replace(f"<!-- {mark} -->", made(1))
            page = page.replace('<html lang="en">', f'<html lang="{sprachen.LANGUAGES[folder][0]}">')
            pages[path] = here(sprachen.translate(page, texts), folder)
    return pages, texts


def frame(part, page):
    """Kopf, Leiste und Fuß sind auf allen Seiten gleich und stehen nur hier."""
    title, about = re.search(r"<title>(.+?)</title>", page)[1], re.search(r'name="description" content="(.+?)"', page)[1]
    english = part in ENGLISH or part in MORE
    home = part in ("", "en/") or part in MORE and part.count("/") == 1
    shown = {"": "Willkommen bei NyuOS", "en/": "Welcome to NyuOS"}.get(part) or (page.split("<h1>")[1].split("</h1>")[0].rstrip(".。 ") if home else title)
    alt = "Das NyuOS-Logo, ein offener Ring mit einem bunten Stück, neben Notepad++ in einem Fenster von NyuOS"
    all_of_it = twins(part)
    others = "".join(f'<link rel="alternate" hreflang="{lang}" href="{SITE}{path}">\n' for lang, _, path in (*all_of_it, ("x-default", "", all_of_it[1][2])))
    others += '<script src="/sprache.js"></script>\n'
    if english:
        alt = "The NyuOS logo, an open ring with a colorful piece, next to Notepad++ in a window on NyuOS"
    block = json.dumps(data(part, page), ensure_ascii=False).replace("<", "\\u003c")
    head = f"""<meta name="robots" content="index, follow, max-image-preview:large">
<meta name="author" content="MinifyX">
<link rel="canonical" href="{SITE}{part}">
{others}<meta name="theme-color" content="#f3f4f7">
<meta property="og:type" content="website">
<meta property="og:site_name" content="NyuOS">
<meta property="og:locale" content="{sprachen.LANGUAGES[MORE[part][0]][2] if part in MORE else "en_US" if english else "de_DE"}">
<meta property="og:url" content="{SITE}{part}">
<meta property="og:title" content="{shown}">
<meta property="og:description" content="{about}">
<meta property="og:image" content="{SITE}vorschau.png">
<meta property="og:image:type" content="image/png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="{alt}">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="{shown}">
<meta name="twitter:description" content="{about}">
<meta name="twitter:image" content="{SITE}vorschau.png">
<meta name="twitter:image:alt" content="{alt}">
<link rel="icon" href="/favicon.ico" sizes="48x48">
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
<link rel="preload" href="/uwu-sans.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/seite.css">
<script type="application/ld+json">{block}</script>"""
    links = "".join(f'<a href="/{path}">{name}</a>' for path, name in PAGES.items() if path)
    links += '<a href="/#ki">KI-Agenten</a><a href="/#wer">Über mich</a>'
    if english:
        links = "".join(f'<a href="/{path}">{name}</a>' for path, name in ENGLISH.items() if path != "en/") + '<a href="/en/#how">How it works</a><a href="https://wiki.nyuos.de/en/">Wiki</a>'
    code = "Source code" if english else "Quellcode"
    own = next(name for _, name, path in all_of_it if path == part)
    choice_of = "".join(f'<a href="/{path}" hreflang="{lang}" lang="{lang}"{' aria-current="page"' * (path == part)}>{name}</a>' for lang, name, path in all_of_it)
    other = f'<details class="sprachen"><summary aria-label="{"Language" if english else "Sprache"}: {own}">{GLOBE}<span>{own}</span></summary><div>{choice_of}</div></details>'
    # Auf der Startseite dreht der Knopf den Ring und führt nach oben, sonst führt er zurück zu ihr.
    logo = "<span><canvas></canvas></span>NyuOS"
    start = f'<a class="home" href="/" aria-label="NyuOS, zur Startseite">{logo}</a>' if not home else f'<button class="home" type="button" aria-label="NyuOS, nach oben">{logo}</button>'
    bar = f"""<nav class="bar" aria-label="Seite">
  {start}
  <button class="more" type="button" aria-label="Menü" aria-expanded="false" aria-controls="menue"><i></i><i></i><i></i></button>
  <div id="menue">{links}<a href="https://github.com/MinifyX/NyuOS">{code}</a>{other}<i class="strich fest"></i></div>
</nav>"""
    choice = "" if part else '<button class="wahl" type="button">Speicher-Einstellung</button>'
    foot = f"""<footer class="wide">
    <span>NyuOS ist ein Projekt von <a href="https://minifyx.de/">MinifyX</a> und gehört nicht zu Microsoft, Apple oder der Linux Foundation. Notepad++, 7-Zip, PuTTY, VLC, Git, Visual Studio Code, Claude Code und Codex sind Programme anderer Entwickler, die mit uns nichts zu tun haben.</span>
    <a href="https://github.com/MinifyX/NyuOS">Quellcode</a><a href="https://wiki.nyuos.de/">Wiki</a><a href="https://instagram.com/nyuos.de/">Instagram</a><a href="/impressum/">Impressum</a><a href="/datenschutz/">Datenschutz</a>{choice}
  </footer>"""
    if english:
        foot = """<footer class="wide">
    <span>NyuOS is a project by <a href="https://minifyx.de/">MinifyX</a> and is not affiliated with Microsoft, Apple or the Linux Foundation. Notepad++, 7-Zip, PuTTY, VLC, Git and Visual Studio Code are programs by other developers who have nothing to do with us.</span>
    <a href="https://github.com/MinifyX/NyuOS">Source code</a><a href="https://wiki.nyuos.de/en/">Wiki</a><a href="https://instagram.com/nyuos.de/">Instagram</a><a href="/impressum/">Legal notice (German)</a><a href="/datenschutz/">Privacy (German)</a>
  </footer>"""
        bar = bar.replace('aria-label="Seite"', 'aria-label="Page"').replace("NyuOS, zur Startseite", "NyuOS, home page").replace("NyuOS, nach oben", "NyuOS, back to top").replace('class="home" href="/"', 'class="home" href="/en/"').replace("Menü", "Menu")
    if part in MORE:
        folder = MORE[part][0]
        texts = TEXTS[folder]
        # The names of the languages stay as they are.
        bar, menu = bar.replace(other, "<hr>"), other.replace("Language:", texts("Language") + ":")
        bar, foot = (here(sprachen.translate(one, texts), folder) for one in (bar, foot.replace("</span>", "</span><span>" + BY_AI + "</span>", 1)))
        bar = bar.replace("<hr>", menu)
        head = head.replace(alt, texts(alt))
    for mark, filled in (("KOPF", head), ("LEISTE", bar), ("FUSS", foot)):
        assert page.count(f"<!-- {mark} -->") == 1, f"{mark} fehlt in {part or 'der Startseite'}"
        page = page.replace(f"<!-- {mark} -->", filled)
    return page


def sounds():
    """Das Soundpaket und die Hörproben, dafür braucht es ffmpeg"""
    spec = importlib.util.spec_from_file_location("paket", WEB.parent / "klaenge/paket.py")
    pack = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(pack)
    target = WEB.parent / "os/build/klaenge.zip"
    target.parent.mkdir(parents=True, exist_ok=True)
    pack.build(target)
    # An alarm or ring tone is stored twice. The page plays the second round in a circle, so the silence an MP3 adds at its ends is never heard.
    everything = SOUNDS | {f"laden/klang/{name}.mp3": name for *_, group in gestaltung.SOUNDS for name in group}
    short = lambda name: subprocess.run(["ffmpeg", "-v", "error", "-i", str(WEB.parent / f"klaenge/{name}.flac"), *(["-af", f"aloop=1:{2 ** 31 - 1}"] if ".Looping." in name else ["-t", "6"]), "-map_metadata", "-1", "-fflags", "+bitexact", "-b:a", "160k", "-f", "mp3", "pipe:1"], check=True, capture_output=True).stdout
    singles = [name for *_, group in gestaltung.SOUNDS for name in group]
    with ThreadPoolExecutor() as pool:
        return {PACK: target.read_bytes()} | dict(zip(everything, pool.map(short, everything.values()))) | dict(zip((f"laden/klang/{name}.m4a" for name in singles), pool.map(single, singles)))


def single(name):
    """Ein Klang als M4A, das nehmen iPhone, Android, Mac und Windows. Wecker und Klingeltöne laufen mehrere Runden, aber unter 30 Sekunden, mehr nimmt das iPhone nicht."""
    rate = 48000 * 2 * 2
    sound = subprocess.run(["ffmpeg", "-v", "error", "-i", str(WEB.parent / f"klaenge/{name}.flac"), "-f", "s16le", "-ac", "2", "-ar", "48000", "pipe:1"], check=True, capture_output=True).stdout
    if ".Looping." in name:
        sound *= max(1, 29 * rate // len(sound))
    with tempfile.TemporaryDirectory() as folder:
        file = Path(folder) / "klang.m4a"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "s16le", "-ac", "2", "-ar", "48000", "-i", "pipe:0", "-fflags", "+bitexact", "-flags:a", "+bitexact", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", str(file)], input=sound, check=True)
        return file.read_bytes()


def build():
    shutil.rmtree(OUT, ignore_errors=True)
    made = gestaltung.pages()
    content = {name: made.get(name) or SCENES.get(name, WEB / name).read_bytes() for name in FILES} | sounds()
    for english, name in enumerate(("index.html", "en/index.html")):
        page = content[name].decode()
        assert page.count("<!-- REST -->") == 1, f"Platz für die Kärtchen fehlt in {name}"
        content[name] = page.replace("<!-- REST -->", gestaltung.rest(english)).encode()
    for at, name in enumerate(("index.html", "en/index.html", "was-laeuft/index.html", "en/what-works/index.html")):
        page = content[name].decode()
        assert page.count("<!-- STAND -->") == 1, f"Platz für die Übersicht fehlt in {name}"
        content[name] = page.replace("<!-- STAND -->", gestaltung.state(at % 2)).encode()
    for english, name in enumerate(("downloads/index.html", "en/downloads/index.html")):
        page = content[name].decode()
        assert page.count("<!-- EINZELN -->") == 1, f"Platz für die Klänge fehlt in {name}"
        content[name] = page.replace("<!-- EINZELN -->", gestaltung.singles(english)).encode()
    for folder in sprachen.LANGUAGES:
        pages, texts = foreign(folder)
        content |= {f"{path}index.html": page.encode() for path, page in pages.items()}
    mark = lambda name: name + "?v=" + hashlib.sha256(content[name]).hexdigest()[:10]
    # Erst was andere einbinden, sonst passt die Prüfsumme nicht mehr.
    def link(name, *parts):
        page = content[name].decode()
        for part in parts:
            page, count = re.subn(rf"(?<=[\"'(/]){re.escape(part)}(?=[\"')])", mark(part), page)
            assert count, f"{part} fehlt in {name}"
        content[name] = page.encode()
    link("seite.js", "ring.js")
    link("design.js", "ring.js", "regler.js")
    link("design.css", "uwu-console.woff2", "ring-hell.webp")
    for name in ("text.css", "seite.css"):
        link(name, "uwu-sans.woff2")
    for part in (*PAGES, *ENGLISH, *MORE):
        name = f"{part}index.html"
        content[name] = frame(part, content[name].decode()).encode()
    for folder, texts in TEXTS.items():
        if texts.missing:
            print(f"{folder}: {len(texts.missing)} texts are still English, see python web/sprachen.py")
    fixed = {"robots.txt", "llms.txt", "OFL.txt"}
    for name in [name for name in content if name.endswith(".html")]:
        page = content[name].decode()
        used = {path for path in re.findall(r'(?:href|src|data-ton|data-klang)="(?:%s|/)([^"#?]+)"' % re.escape(SITE), page) if not path.endswith("/")}
        assert used <= set(content), f"{name} verweist auf {used - set(content)}"
        assert all(f"{path}index.html" in content for path in re.findall(r'href="/((?:[^"#?]+/)?)["#]', page)), f"{name} verweist auf eine Seite, die es nicht gibt"
        link(name, *(used - fixed), *(["vorschau.png"] if "vorschau.png" in page else []))
    pages = "".join(f"<url><loc>{SITE}{part}</loc><lastmod>{date.today()}</lastmod></url>" for part in (*PAGES, *ENGLISH, *MORE, "impressum/", "datenschutz/"))
    content["sitemap.xml"] = f'<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">{pages}</urlset>\n'.encode()
    # Wohin man Sicherheitslücken meldet (RFC 9116). Das Ablaufdatum rückt mit jedem Hochladen weiter.
    content[".well-known/security.txt"] = (f"Contact: mailto:security@nyuos.de\nExpires: {date.today() + timedelta(days=360)}T00:00:00Z\n"
                                           f"Preferred-Languages: de, en\nCanonical: {SITE}.well-known/security.txt\n").encode()
    for name, part in content.items():
        (OUT / name).parent.mkdir(parents=True, exist_ok=True)
        (OUT / name).write_bytes(part)
    return content


def upload(content, target, folder=FOLDER):
    packed = io.BytesIO()
    with tarfile.open(fileobj=packed, mode="w:gz") as tar:
        for name, part in content.items():
            info = tarfile.TarInfo(name)
            info.size, info.mode = len(part), 0o644
            tar.addfile(info, io.BytesIO(part))
    # Erst ganz auspacken, dann tauschen. So ist die Seite nie halb da, und die vorige bleibt als "alt".
    script = f"set -e; cd {folder}; rm -rf neu; mkdir neu; tar xzf - -C neu; chmod -R u=rwX,go=rX neu; rm -rf alt; [ ! -d public ] || mv public alt; mv neu public"
    subprocess.run(["ssh", "-o", "BatchMode=yes", target, script], input=packed.getvalue(), check=True)


if __name__ == "__main__":
    only_build, target = "--nur-bauen" in sys.argv, os.environ.get("NYUOS_WEB_ZIEL")
    if not only_build and not target:
        sys.exit("NYUOS_WEB_ZIEL fehlt: Dort muss der SSH-Name des Webservers stehen. Nur bauen geht mit --nur-bauen.")
    ready = build()
    print(f"Gebaut: {OUT}, {sum(map(len, ready.values())) // 1024} KiB")
    if not only_build:
        upload(ready, target)
        print("Hochgeladen:", SITE)
