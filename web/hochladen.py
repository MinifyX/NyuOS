# SPDX-License-Identifier: GPL-2.0-or-later
"""Baut nyuos.de und bringt die Seite per SSH auf den Webserver: python web/hochladen.py [--nur-bauen]

Wohin, steht in der Umgebungsvariable NYUOS_WEB_ZIEL (ein Name aus der SSH-Konfiguration). Zum Bauen allein braucht es sie nicht.
Fragen und Antworten für Suchmaschinen kommen aus der Seite selbst, so passen beide immer zusammen."""
import hashlib, html, io, json, os, re, shutil, subprocess, sys, tarfile
from datetime import date, timedelta
from pathlib import Path

WEB = Path(__file__).parent
OUT = WEB.parent / "os/build/web"
SITE, FOLDER = "https://nyuos.de/", "/var/www/vhosts/nyuos.de"
LOOKS = ["hell", "dunkel", "rosa", "nacht"]
PAGES = {"": "NyuOS", "was-laeuft/": "Was läuft", "downloads/": "Downloads", "fragen/": "Fragen"}
# Die Startseite für alle, die kein Deutsch lesen. Sie hat ihr eigenes kurzes Menü.
ENGLISH = "en/"
FILES = [*(f"{part}index.html" for part in (*PAGES, ENGLISH)), "404.html", "impressum/index.html", "datenschutz/index.html", "robots.txt", "llms.txt", "text.css", "seite.css", "seite.js", "ring.js", "hallo.js",
         "logo.svg", "favicon.svg", "favicon.ico", "apple-touch-icon.png", "vorschau.png", "notepad.webp", "nyu.webp", "uwu-sans.woff2", "OFL.txt",
         "7zip.webp", "putty.webp", "startmenue.webp", "anmelden.webp", "speicherplatz.webp", "dateien.webp", "karte-netz.webp", "karte-virus.webp",
         "agent-einstellungen.webp", "agent-ziel.webp", "agent-stoppen.webp", "zeiger.webp", *(f"ring-{look}.webp" for look in LOOKS), "mondnacht.webp",
         *(f"laden/nyuos-ring-{look}{size}.png" for look in LOOKS for size in ("", "-ultrawide", "-superwide", "-macbook")),
         *(f"laden/nyuos-mondnacht{size}.png" for size in ("", "-ultrawide", "-macbook")),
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
                   "programmingLanguage": "Rust", "creativeWorkStatus": "In Entwicklung", "codeRepository": "https://github.com/MinifyX/NyuOS",
                   "license": "https://spdx.org/licenses/GPL-2.0-or-later.html", "author": {"@id": maker["@id"]},
                   "keywords": "Betriebssystem, Rust, Kernel, Windows-Programme, KI-Agenten, Sandbox"}]
    else:
        own = {"@type": "WebPage", "@id": SITE + part, "url": SITE + part, "name": title, "description": about, "inLanguage": "en" if part == ENGLISH else "de",
               "isPartOf": {"@id": site["@id"]}, "dateModified": str(date.today())}
        if part == "fragen/":
            asks = re.findall(r"<summary>(.+?)</summary><p>(.+?)</p>", page)
            assert len(asks) >= 5, "Fragen nicht gefunden"
            own |= {"@type": "FAQPage", "mainEntity": [
                {"@type": "Question", "name": text(ask), "acceptedAnswer": {"@type": "Answer", "text": text(answer)}} for ask, answer in asks]}
        things = [site, own, {"@type": "BreadcrumbList", "itemListElement": [
            {"@type": "ListItem", "position": n, "name": name, "item": SITE + path} for n, (path, name) in enumerate((("", "NyuOS"), (part, PAGES.get(part, "English"))), 1)]}]
    return {"@context": "https://schema.org", "@graph": [maker, *things]}


def frame(part, page):
    """Kopf, Leiste und Fuß sind auf allen Seiten gleich und stehen nur hier."""
    title, about = re.search(r"<title>(.+?)</title>", page)[1], re.search(r'name="description" content="(.+?)"', page)[1]
    english = part == ENGLISH
    shown = "Welcome to NyuOS" if english else title if part else "Willkommen bei NyuOS"
    alt = "Das NyuOS-Logo, ein offener Ring mit einem bunten Stück, neben Notepad++ in einem Fenster von NyuOS"
    # Welche Seite dieselbe in der anderen Sprache ist
    twins = "".join(f'<link rel="alternate" hreflang="{lang}" href="{SITE}{path}">\n' for lang, path in (("de", ""), ("en", ENGLISH), ("x-default", ENGLISH))) if part in ("", ENGLISH) else ""
    if english:
        alt = "The NyuOS logo, an open ring with a colorful piece, next to Notepad++ in a window on NyuOS"
    block = json.dumps(data(part, page), ensure_ascii=False).replace("<", "\\u003c")
    head = f"""<meta name="robots" content="index, follow, max-image-preview:large">
<meta name="author" content="MinifyX">
<link rel="canonical" href="{SITE}{part}">
{twins}<meta name="theme-color" content="#f3f4f7">
<meta property="og:type" content="website">
<meta property="og:site_name" content="NyuOS">
<meta property="og:locale" content="{"en_US" if english else "de_DE"}">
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
        links = '<a href="#how">How it works</a><a href="https://wiki.nyuos.de/">Wiki (German)</a>'
    code, other = ("Source code", '<a href="/" hreflang="de" lang="de">Deutsch</a>') if english else ("Quellcode", f'<a href="/{ENGLISH}" hreflang="en" lang="en">English</a>')
    # Auf der Startseite dreht der Knopf den Ring und führt nach oben, sonst führt er zurück zu ihr.
    logo = "<span><canvas></canvas></span>NyuOS"
    start = f'<a class="home" href="/" aria-label="NyuOS, zur Startseite">{logo}</a>' if part else f'<button class="home" type="button" aria-label="NyuOS, nach oben">{logo}</button>'
    bar = f"""<nav class="bar" aria-label="Seite">
  {start}
  <button class="more" type="button" aria-label="Menü" aria-expanded="false" aria-controls="menue"><i></i><i></i><i></i></button>
  <div id="menue">{links}<a href="https://github.com/MinifyX/NyuOS">{code}</a>{other}<i class="strich fest"></i></div>
</nav>"""
    choice = "" if part else '<button class="wahl" type="button">Speicher-Einstellung</button>'
    foot = f"""<footer class="wide">
    <span>NyuOS ist ein Projekt von <a href="https://minifyx.de/">MinifyX</a> und gehört nicht zu Microsoft, Apple oder der Linux Foundation. Notepad++, 7-Zip, PuTTY, Claude Code und Codex sind Programme anderer Entwickler, die mit uns nichts zu tun haben.</span>
    <a href="https://github.com/MinifyX/NyuOS">Quellcode</a><a href="https://wiki.nyuos.de/">Wiki</a><a href="/impressum/">Impressum</a><a href="/datenschutz/">Datenschutz</a>{choice}
  </footer>"""
    if english:
        foot = """<footer class="wide">
    <span>NyuOS is a project by <a href="https://minifyx.de/">MinifyX</a> and is not affiliated with Microsoft, Apple or the Linux Foundation. Notepad++, 7-Zip and PuTTY are programs by other developers who have nothing to do with us.</span>
    <a href="https://github.com/MinifyX/NyuOS">Source code</a><a href="/impressum/">Legal notice (German)</a><a href="/datenschutz/">Privacy (German)</a>
  </footer>"""
        bar = bar.replace('aria-label="Seite"', 'aria-label="Page"').replace("NyuOS, zur Startseite", "NyuOS, German home page").replace("Menü", "Menu")
    for mark, filled in (("KOPF", head), ("LEISTE", bar), ("FUSS", foot)):
        assert page.count(f"<!-- {mark} -->") == 1, f"{mark} fehlt in {part or 'der Startseite'}"
        page = page.replace(f"<!-- {mark} -->", filled)
    return page


def build():
    shutil.rmtree(OUT, ignore_errors=True)
    content = {name: (WEB / name).read_bytes() for name in FILES}
    mark = lambda name: name + "?v=" + hashlib.sha256(content[name]).hexdigest()[:10]
    # Erst was andere einbinden, sonst passt die Prüfsumme nicht mehr.
    def link(name, *parts):
        page = content[name].decode()
        for part in parts:
            page, count = re.subn(rf"(?<=[\"'(/]){re.escape(part)}(?=[\"')])", mark(part), page)
            assert count, f"{part} fehlt in {name}"
        content[name] = page.encode()
    link("seite.js", "ring.js")
    for name in ("text.css", "seite.css"):
        link(name, "uwu-sans.woff2")
    for part in (*PAGES, ENGLISH):
        name = f"{part}index.html"
        content[name] = frame(part, content[name].decode()).encode()
    fixed = {"robots.txt", "llms.txt", "OFL.txt"}
    for name in [name for name in FILES if name.endswith(".html")]:
        page = content[name].decode()
        used = {path for path in re.findall(r'(?:href|src)="(?:%s|/)([^"#?]+)"' % re.escape(SITE), page) if not path.endswith("/")}
        assert used <= set(FILES), f"{name} verweist auf {used - set(FILES)}"
        assert all(f"{path}index.html" in FILES for path in re.findall(r'href="/((?:[^"#?]+/)?)["#]', page)), f"{name} verweist auf eine Seite, die es nicht gibt"
        link(name, *(used - fixed), *(["vorschau.png"] if "vorschau.png" in page else []))
    pages = "".join(f"<url><loc>{SITE}{part}</loc><lastmod>{date.today()}</lastmod></url>" for part in (*PAGES, ENGLISH, "impressum/", "datenschutz/"))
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
