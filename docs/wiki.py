# SPDX-License-Identifier: GPL-2.0-or-later
"""Bringt die Seiten aus docs/ und docs/en/ in das GitHub-Wiki desselben Repos.

    python docs/wiki.py [REPO]

REPO ist der Ordner des Repos, ohne Angabe dieses hier. Geändert wird nur in docs/, was jemand direkt im Wiki schreibt, geht dabei verloren.
Das Wiki muss es schon geben: GitHub legt es erst an, wenn auf der Webseite die erste Seite gespeichert wurde."""
import re, subprocess, sys, tempfile
from pathlib import Path

LINK = re.compile(r"\]\((?!\w+:|/|#)([^)#\s]+)\.md(#[^)\s]*)?\)")


def git(folder, *args):
    return subprocess.run(["git", "-C", str(folder), *args], check=True, capture_output=True, text=True, encoding="utf-8").stdout.strip()


def pages(docs):
    """Alle Seiten, Links ohne .md wie im Wiki. Zeigt ein Link ins Leere, bricht es ab."""
    files = sorted(docs.glob("*.md")) + [file for file in sorted((docs / "en").glob("*.md")) if file.name != "_Sidebar.md"]
    found = {file.name: file.read_text(encoding="utf-8") for file in files}
    if len(found) != len(files):
        raise SystemExit("Einen Namen gibt es in beiden Sprachen, im Wiki ist aber nur Platz für einen")
    # Das Wiki hat nur eine Leiste. Beide Sprachen stehen darin untereinander.
    english = docs / "en/_Sidebar.md"
    if english.exists():
        found["_Sidebar.md"] = "\n\n---\n\n".join([found["_Sidebar.md"].strip(), re.sub(r"^# .*\n+", "", english.read_text(encoding="utf-8")).strip()]) + "\n"
    if "Home.md" not in found:
        raise SystemExit(f"{docs}: Home.md fehlt")
    dead = [f"{name}: {link[1]}.md" for name, text in found.items() for link in LINK.finditer(text) if f"{link[1]}.md" not in found]
    if dead:
        raise SystemExit("Links ins Leere:\n" + "\n".join(dead))
    return {name: LINK.sub(lambda link: f"]({link[1]}{link[2] or ''})", text) for name, text in found.items()}


def publish(repo):
    if git(repo, "status", "--porcelain", "docs"):
        raise SystemExit("docs/ hat Änderungen, die noch nicht committet sind")
    git(repo, "fetch", "origin", "main")
    if git(repo, "diff", "--name-only", "HEAD", "FETCH_HEAD", "--", "docs"):
        raise SystemExit("docs/ ist nicht auf dem Stand von main")
    new = pages(repo / "docs")
    origin = git(repo, "remote", "get-url", "origin").removesuffix(".git")
    with tempfile.TemporaryDirectory() as place:
        wiki = Path(place) / "wiki"
        subprocess.run(["git", "clone", "-q", "--depth", "1", origin + ".wiki.git", str(wiki)], check=True)
        for key in ("user.name", "user.email"):
            git(wiki, "config", key, git(repo, "config", key))
        for old in wiki.glob("*.md"):
            old.unlink()
        for name, text in new.items():
            (wiki / name).write_text(text, encoding="utf-8", newline="\n")
        git(wiki, "add", "-A")
        if not git(wiki, "status", "--porcelain"):
            return print("Das Wiki ist schon aktuell")
        subprocess.run(["git", "-C", str(wiki), "commit", "-q", "-m", f"Stand {git(repo, 'rev-parse', '--short', 'HEAD')} aus docs/"], check=True)
        subprocess.run(["git", "-C", str(wiki), "push", "-q"], check=True)
    print(f"{len(new)} Seiten im Wiki: {origin}/wiki")


if __name__ == "__main__":
    publish(Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).parent.parent).resolve())
