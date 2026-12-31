# Apps

This page explains how the included programs are built and where their code is. How to use them is described in [Using NyuOS](Using-NyuOS.md).

## Normal Windows programs

All apps are `.exe` files and use the same libraries as third-party software. So if something is missing there, the own apps notice it too.

| App | Code |
|---|---|
| "Dateien" (Files) | `os/windows/dateien`, core in `os/ordner` |
| "Fotos" (Photos) | `os/windows/fotos`, core in `os/mediathek` |
| Settings | `os/windows/einstellungen` |
| "Uhr" (Clock) | `os/windows/uhr`, view in `os/zifferblatt`, the logic is in `os/uhrwerk`. Timers and alarms run in the kernel (`kernel/src/alarm.rs`), and so does time tracking (`kernel/src/times.rs`) |
| "Wohlbefinden" (Wellbeing) | A second program in `os/windows/uhr`, view in `os/zifferblatt/src/care.rs`, the rules are in `os/uhrwerk/src/care.rs`. The kernel does the watching (`kernel/src/care.rs`), the desktop draws the cards (`kernel/src/desktop/care.rs`) |
| "Klang bearbeiten" (Edit sound) | A third program in `os/windows/uhr`, view in `os/zifferblatt/src/sound.rs`. `os/klangwerk` finds, trims and cleans the sound. The settings enter it into the schemes (`/klang`) |
| "Editor" | `os/windows/editor`, view and behavior in `os/schreibblatt`. `os/schreibwerk` holds the text and the undo steps, `os/muster` searches with blocks, always in linear time. Window, files, clipboard and printing come from `os/windows/rahmen`, which the next programs build on too. Unsaved text is kept in `%LOCALAPPDATA%\NyuOS\Editor` |
| "Rechner" (Calculator) | `os/windows/rechner`, view and behavior in `os/rechenblatt`. `os/rechenwerk` calculates with fractions of any length, so 0.1 + 0.2 is exactly 0.3. German wage tax follows the official flow chart. Buttons, fields and menus for all our own programs are in `os/blatt`. Saved values, history and the last exchange rates are in `%LOCALAPPDATA%\NyuOS\Rechner` |
| "Bildschirmfoto" (Screenshot) | `os/windows/bildschirmfoto`, view, tools and PNG in `os/bildblatt`. The kernel takes the picture (`os/kernel/src/desktop/capture.rs`) the moment you press the key, so open menus are in it. Only this one program may have it. Windows that protect themselves are black or missing in the picture |
| "Bildgröße" (Image size) | `os/windows/bildgroesse`, view in `os/groessenblatt`, math and files in `os/groesse`. Shrinking happens in linear light so that thin bright lines do not get darker. When enlarging with "Scharf" (sharp) the math follows the edges. All processors help. Color profile, resolution and, if you like, the camera data move to the new file |
| "Malen" (Paint) | `os/windows/malen`, also as `mspaint`. Brushes, layers, files and view in `os/malblatt`. Pictures with layers are stored as OpenRaster (`.ora`), which Krita and GIMP can read too. All brushes are our own |
| "Player" | `os/windows/player`, view, library and the pictures for the music in `os/klangblatt`. `os/tonleser` reads MP3, FLAC, WAV, Ogg Vorbis and Opus, all written from scratch. Sound runs in its own thread, songs follow each other without a gap. Library and queue are in `%LOCALAPPDATA%\NyuOS\Player` |
| "Ideen" (Ideas) | `os/windows/ideen`, boards, "Heute" (Today), inbox, wheel of fortune and the quick note field in `os/ideenblatt`. Every board is a Markdown file under "Dokumente\Ideen" (Documents), pictures and files are in folders next to it. If another program changes them, you see it here a second later. Deleted boards go to the recycle bin |
| "Automationen" (Automations) | `os/windows/automationen`, the board with the blocks in `os/ablaufblatt`, the format and how a run works in `os/ablauf`. Every automation is a text file (`.ablauf`) in `%LOCALAPPDATA%\NyuOS\Automationen`. Next to it is what it is allowed to do and how the last run went. Automations that are switched on are in the task scheduler, which starts them with `/lauf NAME`. The same program waits for new files, drives and programs with `/wache`, without a window and only as long as an automation needs it |
| System monitor | `os/windows/monitor` |
| Admin center | `os/windows/admincenter`. The "Firewall" page is in `os/regelblatt` and has its own window in it, the rules themselves are in `os/netz/src/filter.rs`. "Aufgabenplaner" (Task scheduler) is in `os/aufgabenblatt` in the same way, and `os/windows/dienste` starts the tasks. "Automationen" (Automations) is in `os/laufblatt` and has `Automationen.exe /schalte` switch and schedule them |
| "Speicherplatz" (Disk usage) | `os/windows/speicherplatz` |
| Command line | `os/windows/cmd`, the window with the tabs is drawn by the kernel |
| `ssh` and `scp` | `os/windows/ssh`, protocol in `os/ssh` |
| `curl` | `os/windows/curl` |
| Small commands like `find` and `sort` | `os/windows/werkzeuge`, one program with many names |

The core of an app is separated from windows and files. That way it can be tested without a virtual machine.

## Careful with files from others

Images and archives from the internet may be made to exploit bugs in programs. That is why the photos app reads every image in its own process with few rights. "Dateien" (Files) does the same when unpacking archives.

If you build something that reads third-party formats, do it the same way.

## NyuKit

[NyuKit](https://github.com/MinifyX/NyuKit) is the shared base of the apps. With it they run on NyuOS and on Windows.

| Crate | Purpose |
|---|---|
| `nt` | Constants and structures |
| `grafik` | Drawing, colors, fonts |
| `bilder` | Reading WebP and TIFF |
| `ordner` | Paths, folders, archives |
| `restzeit` | How long something still takes |
| `muster` | Find and replace with blocks like `{Zahl}`, plus regular expressions that never hang |
| `schreibwerk` | Editing text: undo, selection, encodings, line endings, very large files too |
| `windows/base`, `windows/client` | Foundation for programs without a standard library |
| `windows/bridge` | Calls for 64 and 32 bit |
| `windows/gui` | Windows |
| `windows/papierkorb` | Recycle bin |

**The home of these crates is the NyuOS repo.** NyuKit holds a copy that is renewed again and again. Changes made directly there would be lost the next time. An app pins itself in its `Cargo.toml` to a fixed tag of NyuKit, for example `v1`, or to a fixed commit. That way nothing changes underneath it.

## NyuPhotos

[NyuPhotos](https://github.com/MinifyX/NyuPhotos) is the photos app with its own repo, for Windows 10 and 11. It has hardly been tested on Windows, and there is no ready-made setup yet. This is how you build it with Rust and NSIS (a program that creates setups):

```sh
rustup target add x86_64-pc-windows-msvc
cargo build --release -p fotos --target x86_64-pc-windows-msvc
makensis -DFASSUNG=0.1.0 installer/setup.nsi
```

The setup is then in `ausgabe`.

With NyuPhotos it is the other way round than with NyuKit: since the move, work continues in its own repo. What is in the NyuOS repo under `os/windows/fotos` and `os/mediathek` is the older version. Planned: NyuOS fetches the apps from their repos.

## The extraction

The move is done by `os/auszug/auszug.py`. It only copies files that Git knows. The history does not come along. The commands run in the folder `os/auszug`.

```sh
# Renew NyuKit
python auszug.py basis ZIEL

# Move an app, once
python auszug.py app ZIEL --name NyuPhotos --programm fotos --version 0.1.0 --marke v1 mediathek windows/fotos
```

This also changes the license: NyuKit stays at `GPL-2.0-or-later` because the same code is in the kernel. The apps are under `GPL-3.0-or-later`.
