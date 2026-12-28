# SPDX-License-Identifier: GPL-2.0-or-later
"""Probiert den Schutz in Wegwerf-Repos aus: python schutz/probe.py. Benutzerprofil und „Server“ liegen im Temp-Ordner, nichts geht ins Netz außer dem
Herunterladen von gitleaks. Die Testschlüssel entstehen erst beim Lauf."""
import base64, os, random, string, subprocess, sys, tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
CLEAN = "1+mini@users.noreply.github.com"
# Zusammengesetzt, sonst fände der Schutz sie auch hier
OTHER = "privat@" + "firma.localhost"


def chance(count, letters=string.ascii_letters + string.digits):
    return "".join(random.SystemRandom().choice(letters) for _ in range(count))


def run(folder, *args, good=True, mail=CLEAN):
    done = subprocess.run(args, cwd=folder, env={**env, "GIT_AUTHOR_EMAIL": mail, "GIT_COMMITTER_EMAIL": mail}, capture_output=True, text=True, encoding="utf-8")
    if good is not None and (done.returncode == 0) != good:
        raise SystemExit(f"FEHLER: {' '.join(args)} endete mit {done.returncode}\n{done.stdout}{done.stderr}")
    return done.stdout + done.stderr


def repo(name, url):
    folder, server = root / name, root / f"{name}.git"
    run(root, "git", "init", "-q", "--bare", str(server))
    run(root, "git", "init", "-q", "-b", "main", str(folder))
    # Git erkennt das Repo an der Adresse und schickt trotzdem alles nur in den Ordner nebenan.
    run(folder, "git", "remote", "add", "origin", url)
    run(folder, "git", "remote", "set-url", "--push", "origin", str(server))
    return folder


def stopped(what, folder, name, data, secret, mail=CLEAN, message="Probe", at_commit=True):
    """Beim Commit gestoppt, und mit --no-verify erzwungen spätestens beim Push. Der Wert steht nie in der Meldung."""
    start = run(folder, "git", "rev-parse", "HEAD").strip()
    (folder / name).write_bytes(data)
    run(folder, "git", "add", "-f", name)
    if at_commit:
        text = run(folder, "git", "commit", "-m", message, good=False, mail=mail)
        assert "Abgebrochen" in text and secret not in text, text
    run(folder, "git", "commit", "--no-verify", "-m", message, mail=mail)
    text = run(folder, "git", "push", "origin", "main", good=False)
    assert "Abgebrochen" in text and secret not in text, text
    run(folder, "git", "reset", "-q", "--hard", start)
    print("gestoppt:", what)


with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as place:
    root = Path(place).resolve()
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    env.update(HOME=str(root), USERPROFILE=str(root), XDG_CONFIG_HOME=str(root), GIT_CONFIG_NOSYSTEM="1", GIT_AUTHOR_NAME="Mini", GIT_COMMITTER_NAME="Mini")
    (root / ".gitconfig").write_text("[alias]\n\tst = status\n")
    for _ in range(2):
        run(root, sys.executable, str(HERE / "schutz.py"), "einrichten")
    assert run(root, "git", "config", "--global", "alias.st").strip() == "status"
    assert (root / ".gitconfig").read_text().count("path =") == 4
    term = chance(12, string.ascii_lowercase)
    (root / ".nyu-schutz/privat.txt").write_text(f"# Probe\n{term}\n", encoding="utf-8")

    for at, url in enumerate(("https://github.com/MinifyX/NyuOS", "https://github.com/minifyx/nyuos.git", "git@github.com:MinifyX/NyuMail.git", "ssh://git@github.com/MinifyX/NyuKit.git")):
        assert "hooks" in run(repo(f"adresse{at}", url), "git", "config", "core.hooksPath"), url
    for at, url in enumerate(("https://github.com/andere/NyuOS.git", "git@github.com:andere/MinifyX.git")):
        other = repo(f"fremd{at}", url)
        assert not run(other, "git", "config", "core.hooksPath", good=False), url
        (other / "a.txt").write_text(f'password = "{chance(32)}"\n')
        run(other, "git", "add", ".")
        run(other, "git", "commit", "-m", term)
        run(other, "git", "push", "origin", "main")
    print("unberührt: Repos anderer Besitzer")

    ours = repo("ours", "https://github.com/MinifyX/NyuProbe.git")
    (ours / "a.txt").write_text("Hallo\n")
    run(ours, "git", "add", ".")
    run(ours, "git", "commit", "-m", "Sauber")
    run(ours, "git", "push", "origin", "main")
    print("durchgelassen: sauberer Commit")

    body = base64.b64encode(os.urandom(1200)).decode()
    key = "-----BEGIN OPENSSH " + "PRIVATE KEY-----\n" + "\n".join(body[at:at + 70] for at in range(0, len(body), 70)) + "\n-----END OPENSSH " + "PRIVATE KEY-----\n"
    github, aws, password = "ghp_" + chance(36), "AKIA" + chance(16, "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"), chance(32)
    stopped("privater SSH-Schlüssel", ours, "schluessel", key.encode(), body[:70])
    stopped("Token in der Form von GitHub", ours, "b.txt", f"x\ny\n{github}\n".encode(), github)
    stopped("Schlüssel in der Form von AWS", ours, "b.txt", f"id {aws}\n".encode(), aws)
    stopped("password = …", ours, "b.txt", f'password = "{password}"\n'.encode(), password)
    stopped("Kennwort = …", ours, "b.txt", f'Kennwort = "{password}"\n'.encode(), password)
    stopped("Token in UTF-16, für Git eine Binärdatei", ours, "b.txt", f"token {github}\n".encode("utf-16"), github)
    stopped("privater Begriff in einer Datei", ours, "b.txt", f"Rechner {term.upper()}.\n".encode(), term.upper())
    stopped("privater Begriff im Dateinamen", ours, f"{term}.txt", b"x\n", term)
    stopped("privater Begriff im Commit-Text", ours, "b.txt", b"x\n", term, message=f"Auf {term} gebaut", at_commit=False)
    stopped("Token im Commit-Text", ours, "b.txt", b"x\n", github, message=f"Mit {github}", at_commit=False)
    stopped("private Mailadresse des Autors", ours, "b.txt", b"x\n", OTHER, mail=OTHER)

    stopped("Token in einer echten Binärdatei", ours, "b.bin", b"\0\1\2\3" + github.encode() + b"\0\xff", github)

    allowed = ours / "os/kernel/src/clipboard.rs"
    allowed.parent.mkdir(parents=True)
    allowed.write_text(github)
    run(ours, "git", "add", ".")
    run(ours, "git", "commit", "-m", "Ausnahme")
    run(ours, "git", "push", "origin", "main")
    print("durchgelassen: Ausnahme für eine einzelne Datei")

    run(ours, "git", "commit", "--allow-empty", "-m", "Marke")
    run(ours, "git", "tag", "-a", "v1", "-m", f"Mit {github}")
    assert "Marke" in run(ours, "git", "push", "origin", "v1", good=False)
    run(ours, "git", "tag", "-d", "v1")
    print("gestoppt: Token im Text einer Marke")

    # Erst beim Zusammenführen dazugekommen, also in keinem der beiden Zweige
    run(ours, "git", "checkout", "-q", "-b", "seite", "HEAD~1")
    run(ours, "git", "commit", "--allow-empty", "-m", "Seite")
    run(ours, "git", "merge", "-q", "--no-ff", "--no-commit", "main")
    (ours / "a.txt").write_text(f"Hallo\n{github}\n")
    run(ours, "git", "add", ".")
    run(ours, "git", "commit", "--no-verify", "-m", "Zusammengeführt")
    text = run(ours, "git", "push", "origin", "seite", good=False)
    assert "a.txt:2 (Commit" in text, text
    print("gestoppt: Token, das erst ein Merge mitbringt, mit richtiger Zeile")
    run(ours, "git", "checkout", "-q", "-f", "main")
    run(ours, "git", "branch", "-q", "-D", "seite")

    run(ours, "git", "config", "schutz.privat", "warnen")
    (ours / "b.txt").write_text(f"Rechner {term}\n")
    run(ours, "git", "add", ".")
    assert "nur Warnung" in run(ours, "git", "commit", "-m", "Begriff")
    run(ours, "git", "push", "origin", "main")
    stopped("Schlüssel auch bei schutz.privat = warnen", ours, "c.txt", github.encode(), github)
    tool = str(root / ".nyu-schutz/schutz.py")
    run(ours, sys.executable, tool, "alles")
    (ours / "neu.txt").write_text(github)
    assert "neu.txt:1" in run(ours, sys.executable, tool, "alles", good=False)
    assert run(ours, "git", "status", "--short").strip() == "?? neu.txt"
    (ours / "neu.txt").unlink()
    print("gestoppt: Fund durch „alles“, das Vorgemerkte bleibt unverändert")

    for at, url in enumerate(("https://github.com/MinifyX/Anderes.git", "https://github.com/minifyx/nyu", "git@github.com:MinifyX/Anderes.git", "ssh://git@github.com/MinifyX/Anderes.git")):
        assert run(repo(f"minifyx{at}", url), "git", "config", "schutz.privat").strip() == "aus", url
    wide = repo("wide", "https://github.com/MinifyX/Probe.git")
    (wide / "a.txt").write_text(f"{term} {OTHER}\n")
    run(wide, "git", "add", ".")
    text = run(wide, "git", "commit", "-m", f"{term} {OTHER}", mail=OTHER) + run(wide, "git", "push", "origin", "main") + run(wide, sys.executable, tool, "alles")
    assert "Warnung" not in text, text
    print("durchgelassen: private Angaben in anderen Repos unter MinifyX, ohne Meldung")
    stopped("Token in anderen Repos unter MinifyX", wide, "b.txt", github.encode(), github)
    stopped("Kennwort in anderen Repos unter MinifyX", wide, "b.txt", f'Kennwort = "{password}"\n'.encode(), password)
    (wide / "os/kernel/src").mkdir(parents=True)
    stopped("Token in einer Datei, die nur in NyuOS ausgenommen ist", wide, "os/kernel/src/clipboard.rs", github.encode(), github)

    def hook(name, code=0, folder=wide / ".git/hooks"):
        folder.mkdir(exist_ok=True)
        (folder / name).write_bytes(f'#!/bin/sh\necho "{name} $#" >>"{log.as_posix()}"\n{"cat" if name in ("pre-push", "post-rewrite") else ":"} >>"{log.as_posix()}"\nexit {code}\n'.encode())
        (folder / name).chmod(0o755)

    def ran():
        text = log.read_text() if log.exists() else ""
        log.unlink(missing_ok=True)
        return text

    log = root / "hooks.txt"
    for name in ("pre-commit", "prepare-commit-msg", "commit-msg", "post-commit", "post-checkout", "post-merge", "post-rewrite", "pre-push"):
        hook(name)
    run(wide, "git", "commit", "--allow-empty", "-m", "Hooks")
    assert ran().split("\n") == ["pre-commit 0", "prepare-commit-msg 2", "commit-msg 1", "post-commit 0", ""]
    before = run(wide, "git", "rev-parse", "HEAD~1").strip()
    head = run(wide, "git", "rev-parse", "HEAD").strip()
    run(wide, "git", "push", "origin", "main")
    assert ran() == f"pre-push 2\nrefs/heads/main {head} refs/heads/main {before}\n"
    run(wide, "git", "checkout", "-q", "-b", "seite", "HEAD~1")
    run(wide, "git", "merge", "-q", "main")
    assert ran().split("\n") == ["post-checkout 3", "post-merge 1", ""]
    run(wide, "git", "commit", "--amend", "--allow-empty", "-m", "Neu")
    assert f"post-rewrite 1\n{head} " in ran()
    # In einem zweiten Arbeitsordner desselben Repos gelten dieselben Hooks.
    run(wide, "git", "worktree", "add", "-q", str(root / "zweiter"), "main")
    ran()
    run(root / "zweiter", "git", "commit", "--allow-empty", "-m", "Hooks")
    assert "pre-commit 0" in ran()
    for name in ("commit-msg", "pre-commit"):
        hook(name, 1)
        run(wide, "git", "commit", "--allow-empty", "-m", "Nein", good=False)
        hook(name)
    hook("pre-push", 1)
    run(wide, "git", "push", "origin", "seite", good=False)
    print("weitergereicht: vorhandene Hooks mit Argumenten, Eingabe und Fehlercode")
    hook("pre-commit", folder=wide / "eigene")
    run(wide, "git", "config", "core.hooksPath", "eigene")
    ran()
    run(wide, "git", "commit", "--allow-empty", "-m", "Eigener Ordner")
    assert ran() == "pre-commit 0\n"
    print("unberührt: Repo mit eigenem core.hooksPath")

    next((root / ".nyu-schutz").glob("gitleaks-*")).unlink()
    assert "gitleaks 8" in run(ours, "git", "commit", "--allow-empty", "-m", "Ohne Werkzeug", good=False)
    print("gestoppt: Werkzeug fehlt")
print("Alles bestanden.")
