# SPDX-License-Identifier: GPL-2.0-or-later
"""Macht aus Teilen dieses Repos eigenständige Repos, siehe PLAN.md, Abschnitt 11, „Unsere Apps auch für Windows“.

    python auszug.py basis ZIEL
        Gemeinsame Kisten (Fenster, Zeichnen, Windows-Aufrufe). Ihre Heimat bleibt hier, der Auszug wird nur erneuert.
    python auszug.py app ZIEL --name NyuPhotos --programm fotos --version 0.1.0 [--marke v1] KISTE...
        Einmalig beim Umzug einer App, zum Beispiel mit `mediathek windows/fotos`. Danach ist ihr Repo die Heimat.

Kopiert wird nur, was Git kennt. Der Verlauf dieses Repos geht nicht mit."""
import argparse, re, shutil, subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
OS = HERE.parent
SOURCE = "https://github.com/MinifyX/NyuKit"
SHARED = ["nt", "grafik", "ordner", "bilder", "windows/base", "windows/bridge", "windows/client", "windows/gui", "windows/papierkorb"]
# Der Unterbau steckt auch im Kernel und behält dessen Lizenz. Für die Apps gilt die neuere, so verträgt sich auch Code unter Apache 2.0.
KERNEL, APPS = "GPL-2.0-or-later", "GPL-3.0-or-later"
PACKAGE = """[workspace.package]
version = "{version}"
edition = "2021"
license = "{license}"
repository = "{source}"
"""
PROFILE = """
[profile.dev]
panic = "abort"
opt-level = 1

[profile.release]
panic = "abort"
overflow-checks = true
"""


def tracked(folder):
    out = subprocess.run(["git", "ls-files", "-z", folder], cwd=OS, check=True, capture_output=True).stdout
    return [Path(name) for name in out.decode().split("\0") if name]


def copy(folder, target):
    """Kopiert eine Kiste. `target` ersetzt, was dort lag, damit Gelöschtes auch im Auszug verschwindet."""
    files = tracked(folder)
    if not files:
        raise SystemExit(f"{folder}: kennt Git nicht")
    shutil.rmtree(target, ignore_errors=True)
    for file in files:
        place = target / file.relative_to(folder)
        place.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(OS / file, place)


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")


def common(target):
    write(target / ".gitattributes", "* text=auto eol=lf\n")
    # Der Schutz gegen Schlüssel im Repo, siehe schutz/schutz.py: in jedem Repo dieselben Regeln und dieselbe Prüfung bei GitHub
    ignored = (OS.parent / ".gitignore").read_text(encoding="utf-8")
    write(target / ".gitignore", "/target/\n/ausgabe/\n\n" + ignored[ignored.index("# Schlüssel und Zugangsdaten"):])
    for name in (".gitleaks.toml", ".github/workflows/schutz.yml"):
        write(target / name, (OS.parent / name).read_text(encoding="utf-8"))
    # Ohne den ersten Teil von NyuOS (Kernel), aber mit demselben Linker, den Rust mitbringt
    config = (OS / ".cargo/config.toml").read_text(encoding="utf-8")
    write(target / ".cargo/config.toml", config[config.index("# Unsere Windows-Bibliotheken"):])


def basis(target):
    target.mkdir(parents=True, exist_ok=True)
    for folder in SHARED:
        copy(folder, target / folder)
        for path in re.findall(r'path = "([^"]+)"', (target / folder / "Cargo.toml").read_text(encoding="utf-8")):
            needed = (OS / folder / path).resolve().relative_to(OS).as_posix()
            if needed not in SHARED:
                raise SystemExit(f"{folder} braucht {needed}, das fehlt in SHARED")
    members = "".join(f'    "{folder}",\n' for folder in SHARED)
    write(target / "Cargo.toml", f'[workspace]\nresolver = "2"\nmembers = [\n{members}]\n\n' + PACKAGE.format(version="0.1.0", source=SOURCE, license=KERNEL) + PROFILE)
    common(target)
    shutil.copyfile(OS.parent / "LICENSE", target / "LICENSE")
    shutil.copyfile(HERE / "basis.md", target / "README.md")


def app(target, name, program, version, mark, folders):
    if (target / "Cargo.toml").exists():
        raise SystemExit(f"{target} ist schon umgezogen, seine Heimat ist jetzt dort")
    values = {"NAME": name, "PROGRAMM": program, "FASSUNG": version, "KISTE": Path(folders[0]).name}
    for file in (HERE / "vorlage").rglob("*"):
        if file.is_file():
            text = file.read_text(encoding="utf-8")
            for key, value in values.items():
                text = text.replace(f"@{key}@", value)
            write(target / file.relative_to(HERE / "vorlage"), text)
    places = {folder: Path(folder).name for folder in folders}
    for folder, place in places.items():
        copy(folder, target / place)

        def moved(match):
            needed = (OS / folder / match[1]).resolve().relative_to(OS).as_posix()
            if needed in places:
                return f'path = "../{places[needed]}"'
            if needed in SHARED:
                return "workspace = true"
            raise SystemExit(f"{folder} braucht {needed}, das gehört weder zur App noch zur Basis")
        for file in (target / place).rglob("*.rs"):
            write(file, file.read_text(encoding="utf-8").replace(f"SPDX-License-Identifier: {KERNEL}", f"SPDX-License-Identifier: {APPS}"))
        file = target / place / "Cargo.toml"
        write(file, re.sub(r'path = "([^"]+)"', moved, file.read_text(encoding="utf-8")))
    members = ", ".join(f'"{place}"' for place in places.values())
    # Ein fester Stand der Basis: Eine Änderung in NyuOS bricht so nie eine App.
    shared = "".join(f'{Path(folder).name} = {{ git = "{SOURCE}", tag = "{mark}" }}\n' for folder in SHARED)
    write(target / "Cargo.toml", f'[workspace]\nresolver = "2"\nmembers = [{members}]\n\n'
          + PACKAGE.format(version=version, source=f"https://github.com/MinifyX/{name}", license=APPS) + f"\n[workspace.dependencies]\n{shared}" + PROFILE)
    common(target)
    # Die Schrift steckt im Programm, ihre Lizenz verlangt ihren Text daneben.
    for file in (OS / "grafik/schrift").glob("OFL-*.txt"):
        shutil.copyfile(file, target / "installer" / file.name)


parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
kinds = parser.add_subparsers(dest="kind", required=True)
one = kinds.add_parser("basis")
one.add_argument("ziel", type=Path)
two = kinds.add_parser("app")
two.add_argument("ziel", type=Path)
two.add_argument("--name", required=True)
two.add_argument("--programm", required=True)
two.add_argument("--version", default="0.1.0")
two.add_argument("--marke", default="v1")
two.add_argument("kisten", nargs="+")
given = parser.parse_args()
if given.kind == "basis":
    basis(given.ziel)
else:
    app(given.ziel, given.name, given.programm, given.version, given.marke, given.kisten)
