<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="logo/schriftzug/nyuos-schriftzug-farbig-auf-dunkel.svg">
    <img src="logo/schriftzug/nyuos-schriftzug-farbig-auf-hell.svg" width="340" alt="NyuOS">
  </picture>
</p>

<p align="center">
  An operating system written from scratch in Rust that runs Windows programs.<br>
  Its own kernel, no Linux underneath, no tracking.
</p>

<p align="center">
  <a href="README.de.md">Deutsch</a> · <a href="https://nyuos.de/en/">Website</a> · <a href="https://wiki.nyuos.de/en/">Wiki</a> · <a href="https://instagram.com/nyuos.de/">Instagram</a> · <a href="PLAN.md">Plan</a> · <a href="#try-it">Try it</a> · <a href="#helping-out">Helping out</a>
</p>

<p align="center">
  <img src="web/firefox.webp" width="860" alt="Firefox in a window on NyuOS, showing nyuos.de">
</p>

> **NyuOS is a work in progress.** It runs in a virtual machine. It has hardly been tested on real PCs and is not ready for everyday use.
>
> The code is open and I keep working on it on the side, but I can't promise how fast it will go. If you'd like to take over a part of it, write to me: [nyuos@nyuos.de](mailto:nyuos@nyuos.de)

## Why

Programs annoyed me, so I built my own. NyuOS is the same thing, just with the whole operating system. I want one that runs everything, no matter which system it was made for, and that doesn't spy on me.

## How it works

This is not Linux with Wine on top. The kernel offers NT system calls, and the Windows libraries (`ntdll`, `kernel32`, `user32` and so on) are written from scratch in Rust. An unmodified `.exe` is loaded and runs against them. Results are compared with real Windows, and leaked Windows source code is neither used nor looked at.

## What works

- **Unmodified Windows programs**, 64-bit and 32-bit, among them Notepad++, 7-Zip with its file manager, PuTTY, Git with Git Bash, Visual Studio Code with its terminal, and VLC, which plays films with sound. Discord gets as far as its starting window, nobody has signed in there yet
- **Browsers:** Firefox, Zen, Chrome, Brave, Opera and Vivaldi show pages from the internet and play videos with sound. Edge installs and shows its start page. They all still draw without a graphics card, and extensions are untested
- **Its own desktop** with windows, taskbar or dock, start menu, search, notifications, control center, its own sounds and settings, sharp on high-resolution screens. Searching for "Task Manager" or "Paint" takes you to the matching NyuOS program
- **Icons next to the clock** for programs that keep running in the background
- **Light, dimmed or dark**, by hand, by time of day or by the position of the sun. Browsers and websites follow along, and the wallpaper moves through the day too
- **Pictures that move:** paint effects onto your wallpaper and lock screen with a magic wand, brush or pen. Water ripples, snow falls, a line glows
- **Text from around the world:** Greek, Cyrillic, Chinese, Japanese, Korean and color emojis, in the interface, in the console and in programs. Arabic, Hebrew, Thai and Hindi are still missing
- **Several users** with passwords, their own folders and a lock screen. A PIN works for unlocking and for confirming administrator rights
- **Its own apps:** file manager with tabs, tags and previews that unpacks ZIP, 7z, RAR, TAR, ISO and more, photos, text editor, calculator, screenshots, painting, image resizing, music player, a free canvas for notes, automations, clock, wellbeing, disk usage, system monitor, admin center and a console with `cmd.exe` and SSH
- **Your browser stays yours:** links open in the browser you chose, even if a program wants to force Edge. The same goes for PDFs and other files
- **Sound** with a mixer that has a slider for every program and groups them into game, chat, music and system. A program only gets the microphone if you say yes
- **Network** with IPv4, IPv6 and a firewall that asks before a program goes online, at home and in a café separately if you like. A history shows how much each program exchanges with whom
- **Folders on a NAS** or another PC as a drive, over SMB 2.1 to 3.1.1, signed or encrypted
- **MSIX and MSI packages:** install, repair and remove. For MSIX you see the maker and the rights first. MSI has only been tested with our own packages
- **Unrecognized on the go:** in networks you don't know, the PC uses a random address and doesn't give away its name
- **Protection:** programs run apart from each other, with file permissions, a sandbox and malware protection that stops programs that encrypt files in bulk. Signatures for known malware are still missing
- **Several screens** where windows and text have the same physical size on each of them
- **A space for AI agents:** a program only gets the folders and network targets you allow, never administrator rights, and can be stopped at any time. So far only for command line programs
- **Several processor cores**, several drives and the graphics card of the virtual machine

## What's missing

- **Other languages.** The interface is only available in German so far. English, French, Spanish, Portuguese, Japanese and Chinese are planned first
- **3D graphics** and therefore games
- **Printers, Wi-Fi and Bluetooth.** Saving as PDF works
- **Reliable installers** and programs that need .NET
- **Real PCs.** Only network cards from Intel work there so far
- **Dependable everyday use** of the browsers, for example Instagram videos in Firefox

Also planned, among many other things:

- Moving over from Windows or a Mac, without internet and without an account
- Signing in with fingerprint, face or a security key
- A place for anti-cheat outside the kernel: the kernel protects the game and answers questions, so the anti-cheat no longer needs rights like a rootkit. Makers have to adapt to it
- Apps for mail, contacts, messages and music, and an app for iPhone and Android that pairs with your PC. Some of the apps will also come to Windows, starting with [NyuPhotos](https://github.com/MinifyX/NyuPhotos)
- Btrfs as the file system, with NTFS drives still usable

Not every program will ever run. Anything that brings its own Windows drivers or relies on bugs in Windows will cause trouble. The full list and its order are in the [plan](PLAN.md), which is still in German.

## Try it

You need Python 3, QEMU and Rust with four additional targets:

```sh
rustup target add x86_64-unknown-none x86_64-unknown-uefi x86_64-pc-windows-msvc i686-pc-windows-msvc
cd os
python run.py          # start it in a window
python run.py --iso    # build/nyuos.iso for real PCs, for example with Ventoy
```

On Windows it runs much smoother with the feature "Windows Hypervisor Platform" turned on. On macOS use `python3` and install QEMU with `brew install qemu`. Put your own Windows programs into `os/eigene`, and you'll find them under `C:\Programme`.

<details>
<summary>Testing</summary>

```sh
python run.py --test                      # all tests without a window
python run.py --test programme tastatur   # only some of them
python run.py --test --zeigen fenster     # watch them run
```

Tests and folders have German names, the [build and test guide](docs/en/Build-and-Test.md) explains them.

</details>

## Keep keys out

Once per computer, after cloning:

```sh
python schutz/schutz.py einrichten   # python3 on macOS and Linux
```

From then on, Git looks for keys, passwords and private mail addresses before every commit and push. If it stops something, take it out of the commit. If a key was already uploaded, revoke it first and create a new one. `--no-verify` is never the answer. A real false alarm gets a narrow exception in `.gitleaks.toml`.

## Structure

| Folder | What's inside |
|---|---|
| `os/boot`, `os/bootinfo` | UEFI boot program and what it hands to the kernel |
| `os/kernel` | the kernel, for now including desktop and windows |
| `os/windows` | the Windows libraries and the built-in programs |
| `os/grafik`, `os/netz`, `os/krypto`, `os/konten`, `os/ssh` | drawing, network, cryptography, users and SSH |
| `os/bilder` | reads WebP and TIFF for the apps |
| `os/nt` | system calls and NT constants for kernel and programs |
| `os/programs`, `os/fremd` | test programs |
| `os/disk` | contents of drive C |
| `os/run.py` | build, start, test |
| `schutz` | keeps keys out of the repos |
| `docs/en` | the docs for users and developers, including the [kernel](docs/en/Kernel-Overview.md) |
| `web`, `logo` | nyuos.de and the logo |

## Helping out

- **Take over a part:** write to [nyuos@nyuos.de](mailto:nyuos@nyuos.de) and we'll see what fits.
- **Pull requests** without talking to me first are not accepted yet.
- **Ideas and bugs:** [ideas@nyuos.de](mailto:ideas@nyuos.de)
- **Security issues:** please not in public, but to [security@nyuos.de](mailto:security@nyuos.de)

The code is made with AI: Claude writes almost all of it, and I decide what gets built and what it looks like. A full test run starts about 120 virtual machines, and many results are compared with real Windows.

## License

[GPL-2.0-or-later](LICENSE). An [exception](LICENSE-AUSNAHME.md) lets Windows programs have any license. Fonts, third-party test programs and Unicode's keyboard data keep their own licenses. If you publish your own version, please don't call it NyuOS and use a different logo.

NyuOS is not affiliated with Microsoft.
