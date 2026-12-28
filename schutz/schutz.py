# SPDX-License-Identifier: GPL-2.0-or-later
"""Hält Schlüssel, Kennwörter und private Angaben aus den Repos heraus. Gesucht wird mit gitleaks, die Regeln stehen in .gitleaks.toml.

    python schutz/schutz.py einrichten
        Einmal je Rechner. Danach prüft Git jeden Commit und jeden Push in allen Repos unter MinifyX, auch in späteren Klonen.
        Außerhalb von MinifyX/Nyu… zählen nur Schlüssel und Kennwörter. Vorhandene Hooks in .git/hooks laufen danach weiter.
    python schutz/schutz.py alles
        Prüft den Arbeitsstand und den ganzen Verlauf aller Zweige, zum Beispiel vor dem Veröffentlichen.

Private Begriffe wie Rechnernamen stehen nur auf dem Rechner in ~/.nyu-schutz/privat.txt, einer je Zeile. Mit `git config schutz.privat warnen`
halten sie und fremde Mailadressen in einem Klon nichts mehr auf. Schlüssel brechen immer ab."""
import hashlib, io, json, os, platform, re, shutil, subprocess, sys, tarfile, tempfile, urllib.request, zipfile
from pathlib import Path

# Bei einer neuen Fassung auch .github/workflows/schutz.yml ändern
VERSION = "8.30.1"
SUMS = {
    "windows_x64.zip": "d29144deff3a68aa93ced33dddf84b7fdc26070add4aa0f4513094c8332afc4e",
    "windows_arm64.zip": "b95f5e4f5c425cedca7ee203d9afd29597e692c4924a12ed42f970537c72cc0f",
    "linux_x64.tar.gz": "551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb",
    "linux_arm64.tar.gz": "e4a487ee7ccd7d3a7f7ec08657610aa3606637dab924210b3aee62570fb4b080",
    "darwin_x64.tar.gz": "dfe101a4db2255fc85120ac7f3d25e4342c3c20cf749f2c20a18081af1952709",
    "darwin_arm64.tar.gz": "b40ab0ae55c505963e365f271a8d3846efbc170aa17f2607f13df610a9aeb6a5",
}
WINDOWS = os.name == "nt"
HOME = Path.home() / ".nyu-schutz"
TOOL = HOME / f"gitleaks-{VERSION}{'.exe' if WINDOWS else ''}"
RULES, TERMS = HOME / "gitleaks.toml", HOME / "privat.txt"
# Git vergleicht hier Groß und Klein, GitHub nicht. HTTPS und ssh://, danach die kurze Form git@github.com:…
OWNER = "[Mm][Ii][Nn][Ii][Ff][Yy][Xx]/"
# Je Datei, was sie einschaltet, und für welche Repos. schutz.nyu hat Vorrang vor „aus“, egal in welcher Reihenfolge Git die Dateien liest.
CONFIGS = {"gitconfig-minifyx": ("schutz.privat", "aus", OWNER + "*"), "gitconfig": ("schutz.nyu", "true", OWNER + "[Nn][Yy][Uu][A-Za-z]*")}
# core.hooksPath schaltet .git/hooks ab. Deshalb ruft jeder Hook hier danach den gleichnamigen des Repos auf, mit derselben Eingabe.
HOOK = """#!/bin/sh
name=$(basename "$0")
input=$(mktemp) || exit 1
trap 'rm -f "$input"' EXIT
cat >"$input"
for python in python3 python py ""; do
    "$python" -c 'import sys; sys.exit(sys.version_info < (3, 8))' >/dev/null 2>&1 && break
done
if [ -z "$python" ]; then
    echo "Schutz: Python 3 fehlt, deshalb wird nichts durchgelassen." >&2
    exit 1
fi
"$python" "$(dirname "$0")/../schutz.py" "$name" "$@" <"$input" || exit
own="$(git rev-parse --git-common-dir)/hooks/$name"
[ ! -x "$own" ] || "$own" "$@" <"$input"
"""
PASS = """#!/bin/sh
own="$(git rev-parse --git-common-dir)/hooks/$(basename "$0")"
[ ! -x "$own" ] || exec "$own" "$@"
"""
# Es fehlen push-to-checkout, das schon durch sein Dasein etwas ändert, und reference-transaction und post-index-change, die jeden Git-Befehl bremsen würden.
PASSED = """applypatch-msg pre-applypatch post-applypatch pre-merge-commit prepare-commit-msg commit-msg post-commit pre-rebase post-checkout post-merge
post-rewrite pre-auto-gc pre-receive update proc-receive post-receive post-update sendemail-validate""".split()
PRIVATE = {"privat", "mailadresse"}
# Regeln, auf die auch Zufall passt. In Bildern und Programmen fänden sie dauernd etwas.
BINARY, VAGUE = "Binärdatei ", {"mailadresse", "kennwort", "generic-api-key"}
# Ohne die Angabe zeigt Git bei Merges nichts, und was erst beim Zusammenführen dazukam, bliebe ungeprüft.
MERGES = "--diff-merges=first-parent"
# Eigene Einstellungen für die Anzeige würden gitleaks und uns beim Lesen durcheinanderbringen.
PLAIN = {"core.quotePath": "false", "color.ui": "false", "diff.noprefix": "false", "diff.mnemonicPrefix": "false"}


def git(*args, given=None, check=True):
    done = subprocess.run(["git", *args], input=given, stdin=None if given is not None else subprocess.DEVNULL, capture_output=True)
    if check and done.returncode:
        raise SystemExit(f"Schutz: git {args[0]} ging nicht, deshalb Abbruch.\n{done.stderr.decode(errors='replace')}")
    return done.stdout if not done.returncode else b""


def lines(*args, **more):
    return git(*args, **more).decode(errors="replace").splitlines()


def gitleaks(rules, *args, given=None):
    done = subprocess.run([TOOL, *args, "-c", rules, "--no-banner", "--no-color", "--log-level=error", "--redact", "--ignore-gitleaks-allow", "--exit-code=0",
                           "--report-format=json", "--report-path=-"], input=given, stdin=None if given is not None else subprocess.DEVNULL, capture_output=True)
    # Auch eine Meldung ohne Fehlercode heißt, dass vielleicht nicht alles gelesen wurde.
    if done.returncode or done.stderr.strip():
        raise SystemExit(f"Schutz: gitleaks ging nicht, deshalb Abbruch.\n{done.stderr.decode(errors='replace')}")
    return json.loads(done.stdout)


def only_keys():
    """In Repos außerhalb von MinifyX/Nyu… sind private Angaben kein Thema."""
    return git("config", "schutz.privat", check=False).strip() == b"aus" and not git("config", "schutz.nyu", check=False)


def rules(folder):
    """Die Regeln des Repos, sonst die mitgelieferten, dazu die privaten Begriffe von diesem Rechner."""
    own = Path(git("rev-parse", "--show-toplevel").decode().rstrip("\r\n")) / ".gitleaks.toml"
    # Zusammengefügt statt mit [extend]: Darüber gingen die Ausnahmen für einzelne Dateien verloren.
    text = (own if own.exists() else RULES).read_text(encoding="utf-8")
    if not own.exists() and only_keys():
        # Die Ausnahmen gelten Dateien von NyuOS. Eine gleichnamige hier könnte einen echten Schlüssel enthalten.
        text = re.sub(r"(?ms)^\[\[allowlists\]\].*?(?=^\[|\Z)", "", text)
    terms = [line.strip() for line in TERMS.read_text(encoding="utf-8-sig").splitlines()] if TERMS.exists() else []
    found = "|".join(re.escape(term) for term in terms if term and not term.startswith("#"))
    if found:
        found = json.dumps(rf"(?i)(?:^|[^\pL\pN_])(?:{found})(?:$|[^\pL\pN_])", ensure_ascii=False)
        text += f"\n[[rules]]\nid = 'privat'\ndescription = 'Privater Begriff aus privat.txt'\nregex = {found}\n"
    file = Path(folder) / "regeln.toml"
    file.write_text(text, encoding="utf-8")
    return file


def strings(name, place):
    """Der lesbare Text einer Datei, die Git für binär hält. Git zeigt gitleaks davon nichts."""
    data = git("cat-file", "blob", place)
    text = "\n".join(run.decode() for run in re.findall(rb"[\t\r\n -~]{8,}", data.replace(b"\0", b"")))
    # UTF-16, zum Beispiel aus der PowerShell, ist ganz normaler Text.
    return (name if data[:2] in (b"\xff\xfe", b"\xfe\xff") else BINARY + name, text)


def binaries(*args):
    return [line.split("\t", 2)[2] for line in lines(*args, "--numstat", "--no-renames", "--diff-filter=d") if line.startswith("-\t-\t")]


def staged():
    texts = [("Dateiname", "\n".join(lines("diff", "--cached", "--name-only"))),
             ("Name oder Mailadresse für Commits", "\n".join(lines("var", "GIT_AUTHOR_IDENT") + lines("var", "GIT_COMMITTER_IDENT")))]
    return ["--staged"], texts + [strings(name, f":{name}") for name in binaries("diff", "--cached")]


def commits(*span):
    texts = []
    for commit in git("log", "--format=%x00%h%n%an <%ae>%n%cn <%ce>%n%B", "--name-only", MERGES, *span).decode(errors="replace").split("\0")[1:]:
        name, text = commit.split("\n", 1)
        texts.append((f"Commit {name}: Text, Autor oder Dateiname", text))
    commit = ""
    for line in lines("log", "--format=%h", "--numstat", "--no-renames", "--diff-filter=d", MERGES, *span):
        if line.startswith("-\t-\t"):
            name = line.split("\t", 2)[2]
            texts.append(strings(f"{name} (Commit {commit})", f"{commit}:{name}"))
        elif line and "\t" not in line:
            commit = line
    return [f"--log-opts={' '.join((MERGES, *span))}"], texts


def check(*parts):
    """Sucht in Commits oder Vorgemerktem und in den Texten, die gitleaks dort nicht selbst liest. Endet mit einem Fehler, wenn etwas gefunden wurde."""
    if not TOOL.exists():
        raise SystemExit(f"Schutz: gitleaks {VERSION} fehlt, deshalb wird nichts durchgelassen. Bitte `python schutz/schutz.py einrichten` ausführen.")
    found = {}
    with tempfile.TemporaryDirectory() as folder:
        file = rules(folder)
        for options, texts in parts:
            for leak in gitleaks(file, "git", *options, "."):
                commit = f" (Commit {leak['Commit'][:9]})" if leak["Commit"] else ""
                found[f"{leak['File']}:{leak['StartLine']}{commit}: {leak['Description']}"] = leak["RuleID"]
            owners, joined = [], []
            for owner, text in texts:
                rows = text.split("\n")
                owners += [owner] * len(rows)
                joined += rows
            for leak in gitleaks(file, "stdin", given="\n".join(joined).encode()):
                owner = owners[leak["StartLine"] - 1]
                if not (owner.startswith(BINARY) and leak["RuleID"] in VAGUE):
                    found[f"{owner}: {leak['Description']}"] = leak["RuleID"]
    if only_keys():
        found = {place: rule for place, rule in found.items() if rule not in PRIVATE}
    warn = git("config", "schutz.privat", check=False).strip() == b"warnen"
    stop = [place for place, rule in found.items() if not (warn and rule in PRIVATE)]
    for place in found:
        print(f"Schutz: {'' if place in stop else 'nur Warnung, '}{place}", file=sys.stderr)
    if not stop:
        return
    print("\nAbgebrochen, die Werte selbst stehen hier absichtlich nicht.", file=sys.stderr)
    if any(found[place] not in PRIVATE for place in stop):
        print("Schlüssel oder Kennwort herausnehmen, auch aus schon gemachten Commits. War es schon irgendwo hochgeladen, zuerst zurückziehen und neu erzeugen.", file=sys.stderr)
    if any(found[place] in PRIVATE for place in stop):
        print("Private Angaben entfernen. Für Commits passt die Adresse …@users.noreply.github.com aus den Einstellungen bei GitHub (git config user.email).", file=sys.stderr)
    print("Nie mit --no-verify umgehen. Ein echter Fehlalarm bekommt eine enge Ausnahme in .gitleaks.toml.", file=sys.stderr)
    raise SystemExit(1)


def push(url):
    pushed = [line.split() for line in sys.stdin.read().splitlines()]
    tips = [local for _, local, _, _ in pushed if local.strip("0")]
    if not tips:
        return
    # Was der Server wirklich hat. Die gemerkten Zweige könnten noch von einem anderen Repo stammen, wenn sich die Adresse geändert hat.
    there = [line.split()[0] for line in lines("ls-remote", url, check=False)]
    known = [line.split()[0] for line in lines("cat-file", "--batch-check", given="\n".join(there).encode()) if not line.endswith(" missing")]
    new = lines("rev-list", "--boundary", "--stdin", given="\n".join(tips + ["^" + name for name in known]).encode())
    names = [(f"Name von {name}", name) for _, _, name, _ in pushed]
    tags = [(f"Marke {name}", git("cat-file", "tag", tip).decode(errors="replace")) for name, tip, _, _ in pushed
            if tip in tips and git("cat-file", "-t", tip).strip() == b"tag"]
    # Die Ränder allein grenzen genau dieselben Commits ein und passen immer in eine Befehlszeile.
    span = [*tips, *("^" + line[1:] for line in new if line.startswith("-"))]
    # Ohne neuen Commit bleiben der Name des Zweigs und die Marke zu prüfen.
    options, texts = commits(*span) if any(not line.startswith("-") for line in new) else commits("-0")
    check((options, texts + names + tags))


def everything():
    os.chdir(git("rev-parse", "--show-toplevel").decode().rstrip("\r\n"))
    if git("rev-parse", "--is-shallow-repository").strip() == b"true":
        raise SystemExit("Schutz: Der Klon hat nicht den ganzen Verlauf, zuerst `git fetch --unshallow` ausführen.")
    tags = ("Marken", "\n".join(lines("for-each-ref", "refs/tags", "--format=%(refname:short) %(taggername) %(taggeremail) %(contents)")))
    options, texts = commits("--all")
    with tempfile.TemporaryDirectory() as folder:
        # Alles vormerken, was nicht ignoriert wird, aber in einer Kopie: Das echte Vorgemerkte bleibt, wie es ist.
        index = Path(folder) / "index"
        shutil.copyfile(git("rev-parse", "--git-path", "index").decode().rstrip("\r\n"), index)
        os.environ["GIT_INDEX_FILE"] = str(index)
        git("add", "--all")
        check((options, texts + [tags]), staged())
    print("Schutz: nichts gefunden, was aufhält.")


def install():
    source = Path(__file__).resolve()
    if source.parent == HOME:
        raise SystemExit("Bitte aus dem Klon von NyuOS starten: python schutz/schutz.py einrichten")
    (HOME / "hooks").mkdir(parents=True, exist_ok=True)
    if not TOOL.exists():
        system = {"win32": "windows", "darwin": "darwin", "linux": "linux"}[sys.platform]
        machine = "arm64" if platform.machine().lower() in ("arm64", "aarch64") else "x64"
        name = f"{system}_{machine}.{'zip' if WINDOWS else 'tar.gz'}"
        with urllib.request.urlopen(f"https://github.com/gitleaks/gitleaks/releases/download/v{VERSION}/gitleaks_{VERSION}_{name}", timeout=60) as answer:
            data = answer.read()
        if hashlib.sha256(data).hexdigest() != SUMS[name]:
            raise SystemExit("Die Prüfsumme von gitleaks stimmt nicht, nichts eingerichtet.")
        if WINDOWS:
            program = zipfile.ZipFile(io.BytesIO(data)).read("gitleaks.exe")
        else:
            program = tarfile.open(fileobj=io.BytesIO(data)).extractfile("gitleaks").read()
        part = TOOL.with_suffix(".neu")
        part.write_bytes(program)
        part.chmod(0o755)
        part.replace(TOOL)
    shutil.copyfile(source, HOME / "schutz.py")
    shutil.copyfile(source.parents[1] / ".gitleaks.toml", RULES)
    for name, text in {**dict.fromkeys(PASSED, PASS), "pre-commit": HOOK, "pre-push": HOOK}.items():
        hook = HOME / "hooks" / name
        hook.write_bytes(text.encode())
        hook.chmod(0o755)
    if not TERMS.exists():
        TERMS.write_text("# Private Begriffe, einer je Zeile: Rechnernamen, Benutzernamen, Mailadressen. Diese Datei nie weitergeben.\n", encoding="utf-8")
    for name, (key, value, repos) in CONFIGS.items():
        git("config", "--file", str(HOME / name), "core.hooksPath", (HOME / "hooks").as_posix())
        git("config", "--file", str(HOME / name), key, value)
        for start in ("**/", "*:"):
            git("config", "--global", f"includeIf.hasconfig:remote.*.url:{start}{repos}.path", (HOME / name).as_posix())
    print(f"Eingerichtet in {HOME}. Private Begriffe gehören in {TERMS}.")


if __name__ == "__main__":
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8", errors="replace")
    os.environ["GIT_CONFIG_COUNT"] = str(len(PLAIN))
    for at, (key, value) in enumerate(PLAIN.items()):
        os.environ[f"GIT_CONFIG_KEY_{at}"], os.environ[f"GIT_CONFIG_VALUE_{at}"] = key, value
    kind = sys.argv[1] if len(sys.argv) > 1 else ""
    if kind == "einrichten":
        install()
    elif kind == "alles":
        everything()
    elif kind == "pre-commit":
        check(staged())
    elif kind == "pre-push":
        push(sys.argv[3])
    else:
        raise SystemExit(__doc__)
