# Build and test

What you need to install for this is described in [Try it](Try-It.md). All commands run in the folder `os`.

## run.py

| Command | What it does |
|---|---|
| `python run.py` | Build and start with a window |
| `python run.py --laufwerk` | Also a second drive whose contents are kept |
| `python run.py --iso` | Build `build/nyuos.iso` for real PCs |
| `python run.py --test` | All tests without a window |
| `python run.py --test programme tastatur` | Only single tests |
| `python run.py --test --zeigen fenster` | With a window, to watch |

The serial output of the kernel appears in your terminal. Messages and crashes show up there.

Results are in `build`, compiled files in `target`. You may delete both. But `build/c.img` also holds your drive C from NyuOS.

## Tests in the virtual machine

Every test starts its own virtual machine with a kernel that additionally contains checks. It passes if all expected texts are in the output. At the end each test shows "OK" or "FEHLER" (error) with the duration.

- The names and the expected texts are in `run.py` under `TESTS`.
- Names with `-32` check the same with 32-bit programs.
- Names with `-kerne` run with several processor cores.
- Several machines run at the same time. You set how many with the environment variable `VMS`. If your computer gets too slow, use fewer:

```sh
VMS=2 python run.py --test programme
```

A full run takes a long time. While working, the tests that match your change are enough.

The tests also use programs from `os/fremd`. Some are third-party, others are our own, compiled by a third-party compiler. Where they come from and how they are built is described in `os/fremd/README.md`.

## Tests without a virtual machine

Building blocks like `netz`, `krypto`, `ssh` or `mediathek` have normal Rust tests. On Linux the normal command is enough:

```sh
cargo test --manifest-path xml/Cargo.toml
```

For Windows, `os/.cargo/config.toml` is set to programs without a standard library. There you override the settings, here with the build tools of Visual Studio:

```sh
RUSTFLAGS="" cargo test --manifest-path netz/Cargo.toml --target x86_64-pc-windows-msvc --config 'target.x86_64-pc-windows-msvc.linker="link"'
```

The notation with `RUSTFLAGS=""` in front needs a shell like Git Bash.

## probe.py: trying something out

`probe.py` starts NyuOS and plays keyboard and mouse. Every argument after it is one step.

```sh
python probe.py "C:\Programme\hallo.exe" offen
python probe.py --unsichtbar "C:\Programme\hallo.exe" +2 @bild.png
```

| Step | Meaning |
|---|---|
| `TEXT` | Type into the console, then Enter |
| `=TEXT` | Only type, without Enter |
| `~TASTEN` | Press keys |
| `!X,Y` | Click |
| `%X,Y` | Double-click |
| `?X,Y` | Right-click |
| `>X,Y>X,Y` | Drag |
| `<X,Y<X,Y` | Move the mouse |
| `+SEKUNDEN` | Wait |
| `@DATEI` | Screenshot |
| `^BxH` | Change the screen size, only with `--karte` |
| `offen` | Leave open at the end |

Useful options:

| Option | Meaning |
|---|---|
| `--unsichtbar` | Without a window |
| `--karte` | With the graphics card of the virtual machine and our own driver |
| `--netz` | With network |
| `--laufwerk` | With a second drive |
| `--bildschirm=1024x768` | Different resolution |

The coordinates refer to 1280 x 800 unless you specify something else. The drive is fresh every time. The log is in `build/probe/log.txt`. All steps and options are at the top of `probe.py`.

## messen.py: does it run smoothly?

`messen.py` drags windows, opens menus and measures how long the kernel needs for every frame. If something is too slow, it ends with an error.

```sh
python messen.py
python messen.py 1920x1080 --laeufe=5
```

It is set up for the acceleration of Windows. On Linux you append `--beschleuniger=kvm`, on a Mac with an Intel processor `--beschleuniger=hvf`. With `--beschleuniger=tcg` it works everywhere, just much slower.

When you rework drawing code, a comparison helps. It shows you whether the images have changed:

```sh
python messen.py --bilder=vorher
# now make your changes
python messen.py --bilder=nachher --vergleich=vorher
```

Only compare times on the same computer and close other large programs first.

## When something is stuck

| Problem | What helps |
|---|---|
| UEFI firmware not found | See [Try it](Try-It.md) |
| Very slow | Turn on hardware acceleration, on Windows the "Windows Hypervisor Platform". With `--test` this does not help, the tests always run without it. |
| A program does not start | Run it in the console and read the message, see [Windows programs](Windows-Programs.md) |
| "Unbekannte Tests" (Unknown tests) | Compare the name with the list `TESTS` in `run.py` |
