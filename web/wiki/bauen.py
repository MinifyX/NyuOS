# SPDX-License-Identifier: GPL-2.0-or-later
"""Baut wiki.nyuos.de aus docs/ und bringt es per SSH auf den Webserver: python web/wiki/bauen.py [--nur-bauen]

Dieselben Seiten landen mit docs/wiki.py im Wiki auf GitHub. Reihenfolge und Gruppen stehen in docs/_Sidebar.md.
Kann nur, was docs/ braucht: Überschriften, Absätze, Listen, Tabellen, Code, Fettes und Links. Bei allem anderen bricht es ab."""
import hashlib, html, importlib.util, json, os, re, shutil, subprocess, sys
from datetime import date
from pathlib import Path

HERE = Path(__file__).parent
WEB, REPO = HERE.parent, HERE.parent.parent
DOCS, OUT = REPO / "docs", REPO / "os/build/wiki"
SITE, FOLDER, CODE = "https://wiki.nyuos.de/", "/var/www/vhosts/wiki.nyuos.de", "https://github.com/MinifyX/NyuOS"


def slug(name):
    """was-laeuft/ für Was-laeuft, die Startseite liegt ganz oben"""
    return "" if name == "Home" else name.lower() + "/"


def anchor(text, seen):
    """Wie bei GitHub, damit Links auf Abschnitte in beiden Wikis gehen"""
    name = re.sub(r"[^\w\- ]", "", text.lower()).replace(" ", "-")
    count = seen[name] = seen.get(name, -1) + 1
    return f"{name}-{count}" if count else name


def inline(text):
    codes = []
    def keep(found):
        codes.append(f"<code>{html.escape(found[1], quote=False)}</code>")
        return f"\0{len(codes) - 1}\0"
    def link(found):
        words, to = found[1], found[2]
        page = re.fullmatch(r"([\w-]+)\.md(#.*)?", to)
        if page:
            to = f"/{slug(page[1])}{page[2] or ''}"
        elif not re.match(r"https://|mailto:|#", to):
            raise SystemExit(f"Unbekannter Link: {to}")
        return f'<a href="{to}">{words}</a>'
    text = html.escape(re.sub(r"`([^`]+)`", keep, text), quote=False)
    text = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", link, text)
    text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", text)
    return re.sub("\0(\\d+)\0", lambda found: codes[int(found[1])], text)


def plain(text):
    return html.unescape(re.sub(r"<[^>]+>", "", text))


def items(lines, at, depth):
    """Eine Liste ab dieser Zeile, eingerückte darin gehören zum Punkt davor."""
    point = re.compile(r"( *)([-*]|\d+\.) +(.*)")
    kind, parts = "ol" if point.match(lines[at])[2][0].isdigit() else "ul", []
    while at < len(lines) and lines[at].strip():
        found = point.match(lines[at])
        if found and len(found[1]) > depth:
            inner, at = items(lines, at, len(found[1]))
            parts[-1] += inner
        elif found and len(found[1]) < depth:
            break
        elif found:
            parts.append(inline(found[3]))
            at += 1
        else:
            parts[-1] += " " + inline(lines[at].strip())
            at += 1
    return f"<{kind}>" + "".join(f"<li>{part}</li>" for part in parts) + f"</{kind}>", at


def convert(name, text):
    """Der Titel, der Inhalt und die Abschnitte als (Tiefe, Anker, Titel, Text)"""
    lines, out, title, seen, parts, at = text.splitlines(), [], None, {}, [], 0
    def add(block, words=None):
        out.append(block)
        parts[-1][3] += " " + (plain(block) if words is None else words)
    while at < len(lines):
        line = lines[at]
        if not line.strip():
            at += 1
        elif line.startswith("```"):
            end = lines.index("```", at + 1)
            code = "\n".join(lines[at + 1:end])
            add(f'<pre tabindex="0"><code>{html.escape(code, quote=False)}</code></pre>', code)
            at = end + 1
        elif found := re.match(r"(#{1,3}) (.+)", line):
            words = inline(found[2])
            depth, key = len(found[1]), anchor(plain(words), seen)
            parts.append([depth, key, plain(words), ""])
            if depth == 1:
                assert title is None, f"{name}: zweiter Titel"
                title = plain(words)
            else:
                out.append(f'<h{depth} id="{key}">{words}<a class="hier" href="#{key}" aria-label="Link zu diesem Abschnitt">#</a></h{depth}>')
            at += 1
        elif line.startswith("|"):
            rows = []
            while at < len(lines) and lines[at].startswith("|"):
                rows.append([inline(cell.strip()) for cell in re.split(r"(?<!\\)\|", lines[at].strip()[1:-1])])
                at += 1
            assert all(set(cell) <= set("-:") for cell in rows[1]), f"{name}: Tabelle ohne Kopf"
            head = "".join(f'<th scope="col">{cell}</th>' for cell in rows[0])
            body = "".join("<tr>" + "".join(f"<td>{cell}</td>" for cell in row) + "</tr>" for row in rows[2:])
            add(f'<div class="tafel" tabindex="0"><table><thead><tr>{head}</tr></thead><tbody>{body}</tbody></table></div>', " ".join(plain(cell) for row in rows[2:] for cell in row))
        elif re.match(r"([-*]|\d+\.) ", line):
            block, at = items(lines, at, 0)
            add(block, plain(block.replace("<li>", " ")))
        elif re.match(r"[<>!]| {4}", line):
            raise SystemExit(f"{name}: Das kann das Web-Wiki nicht: {line}")
        else:
            end = at
            while end < len(lines) and lines[end].strip() and not re.match(r"```|#{1,3} |\||[-*] |\d+\. ", lines[end]):
                end += 1
            add(f"<p>{inline(' '.join(lines[at:end]))}</p>")
            at = end
    return title, "\n".join(out), parts


def groups():
    """[(Gruppe, [(Seite, Name in der Leiste)])] aus der Seitenleiste von GitHub"""
    found = [["", []]]
    for line in (DOCS / "_Sidebar.md").read_text(encoding="utf-8").splitlines():
        if link := re.fullmatch(r"(?:- )?\[(.+)\]\(([\w-]+)\.md\)", line):
            found[-1][1].append((link[2], link[1]))
        elif group := re.fullmatch(r"\*\*(.+)\*\*", line):
            found.append([group[1], []])
    return found


def changed(name):
    day = subprocess.run(["git", "-C", str(REPO), "log", "-1", "--format=%cs", "--", f"docs/{name}.md"], check=True, capture_output=True, text=True).stdout.strip()
    return date.fromisoformat(day) if day else date.today()


def build():
    shutil.rmtree(OUT, ignore_errors=True)
    menu = groups()
    order = [page for _, pages in menu for page in pages]
    files = {file.stem for file in DOCS.glob("*.md")} - {"_Sidebar"}
    if files != {name for name, _ in order}:
        raise SystemExit(f"Seitenleiste und Ordner passen nicht zusammen: {files ^ {name for name, _ in order}}")
    ready = {name: convert(name, (DOCS / f"{name}.md").read_text(encoding="utf-8")) for name, _ in order}
    # Jeder Link auf eine Seite oder einen Abschnitt muss ankommen.
    known = {f"/{slug(name)}" for name in ready} | {f"/{slug(name)}#{part[1]}" for name, page in ready.items() for part in page[2]}
    for name, page in ready.items():
        for to in re.findall(r'href="([/#][^"]*)"', page[1]):
            if (to if to[0] == "/" else f"/{slug(name)}{to}") not in known:
                raise SystemExit(f"{name}: Link ins Leere: {to}")
    content = {file: (HERE / file).read_bytes() for file in ("wiki.css", "wiki.js")}
    content |= {file: (WEB / file).read_bytes() for file in ("logo.svg", "favicon.svg", "favicon.ico", "apple-touch-icon.png", "vorschau.png", "uwu-sans.woff2", "OFL.txt")}
    index = [[f"/{slug(name)}" + (f"#{part[1]}" if part[0] > 1 else ""), ready[name][0], part[2] if part[0] > 1 else "", " ".join(part[3].split())] for name, _ in order for part in ready[name][2]]
    content["suche.json"] = json.dumps(index, ensure_ascii=False, separators=(",", ":")).encode()
    mark = lambda file: f"/{file}?v={hashlib.sha256(content[file]).hexdigest()[:10]}"
    content["wiki.css"] = content["wiki.css"].replace(b"/uwu-sans.woff2", mark("uwu-sans.woff2").encode())
    frame = (HERE / "seite.html").read_text(encoding="utf-8")
    for at, (name, short) in enumerate(order):
        title, body, parts = ready[name]
        side = "".join((f"<h2>{group}</h2>" if group else "") + "<ul>" + "".join(
            f'<li><a href="/{slug(page)}"{" aria-current=\"page\"" if page == name else ""}>{label}</a></li>' for page, label in pages) + "</ul>" for group, pages in menu)
        here = "".join(f'<li class="t{part[0]}"><a href="#{part[1]}">{html.escape(part[2])}</a></li>' for part in parts if part[0] > 1)
        near = "".join(f'<a class="{kind}" href="/{slug(order[to][0])}"><small>{word}</small>{html.escape(ready[order[to][0]][0]) if order[to][0] != "Home" else order[to][1]}</a>' for kind, word, to in (("vor", "Zurück", at - 1), ("nach", "Weiter", at + 1)) if 0 <= to < len(order))
        first = re.search(r"<p>(.+?)</p>", body, re.S)
        about = plain(first[1]) if first else title
        about = about if len(about) <= 158 else about[:155].rsplit(" ", 1)[0] + " …"
        day = changed(name)
        filled = {"TITEL": html.escape(title if name != "Home" else "NyuOS Wiki"), "FENSTER": html.escape(f"{title} – NyuOS Wiki" if name != "Home" else "NyuOS Wiki"), "TEXT": html.escape(about), "ADRESSE": SITE + slug(name),
                  "LEISTE": side, "HIER": f'<nav class="hierauf" aria-label="Auf dieser Seite"><h2>Auf dieser Seite</h2><ul>{here}</ul></nav>' if here else "", "INHALT": body, "NACHBARN": near,
                  "QUELLE": f"{CODE}/blob/main/docs/{name}.md", "TAG": str(day), "STAND": f"{day.day}.{day.month}.{day.year}",
                  "CSS": mark("wiki.css"), "JS": mark("wiki.js"), "SUCHE": mark("suche.json"), "LOGO": mark("logo.svg"), "SCHRIFT": mark("uwu-sans.woff2")}
        page = re.sub(r"\{\{(\w+)\}\}", lambda found: filled[found[1]], frame)
        content[f"{slug(name)}index.html"] = page.encode()
        if name == "Home":
            lost = filled | {"TITEL": "Diese Seite gibt es nicht", "FENSTER": "Nicht gefunden – NyuOS Wiki", "HIER": "", "NACHBARN": "",
                             "INHALT": '<p>Vielleicht heißt sie jetzt anders. Such oben danach oder fang bei der <a href="/">Startseite</a> an.</p>', "LEISTE": side.replace(' aria-current="page"', "")}
            content["404.html"] = re.sub(r"\{\{(\w+)\}\}", lambda found: lost[found[1]], frame).replace("index, follow", "noindex").encode()
    pages = "".join(f"<url><loc>{SITE}{slug(name)}</loc><lastmod>{changed(name)}</lastmod></url>" for name, _ in order)
    content["sitemap.xml"] = f'<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">{pages}</urlset>\n'.encode()
    content["robots.txt"] = f"User-agent: *\nAllow: /\n\nSitemap: {SITE}sitemap.xml\n".encode()
    for name, part in content.items():
        (OUT / name).parent.mkdir(parents=True, exist_ok=True)
        (OUT / name).write_bytes(part)
    return content


if __name__ == "__main__":
    only_build, target = "--nur-bauen" in sys.argv, os.environ.get("NYUOS_WEB_ZIEL")
    if not only_build and not target:
        sys.exit("NYUOS_WEB_ZIEL fehlt: Dort muss der SSH-Name des Webservers stehen. Nur bauen geht mit --nur-bauen.")
    ready = build()
    print(f"Gebaut: {OUT}, {sum(name.endswith('index.html') for name in ready)} Seiten, {sum(map(len, ready.values())) // 1024} KiB")
    if not only_build:
        spec = importlib.util.spec_from_file_location("hochladen", WEB / "hochladen.py")
        site = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(site)
        site.upload(ready, target, FOLDER)
        print("Hochgeladen:", SITE)
