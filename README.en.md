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
  <a href="README.md">Deutsch</a> · <a href="https://nyuos.de/en/">Website</a> · <a href="https://wiki.nyuos.de/en/">Wiki</a> · <a href="https://instagram.com/nyuos.de/">Instagram</a> · <a href="#try-it">Try it</a> · <a href="#helping-out">Helping out</a>
</p>

<p align="center">
  <img src="web/notepad.webp" width="860" alt="Notepad++ in a window on NyuOS">
</p>

> **NyuOS is a work in progress.** It runs in a virtual machine. It has hardly been tested on real PCs and is not ready for everyday use.
>
> The code is open and I keep working on it on the side, but I can't promise how fast it will go. If you'd like to take over a part of it, write to me: [nyuos@nyuos.de](mailto:nyuos@nyuos.de)

## Why

Programs annoyed me, so I built my own. NyuOS is the same thing, just with the whole operating system. I want one that runs everything, no matter which system it was made for, and that doesn't spy on me.

## How it works

This is not Linux with Wine on top. The kernel offers NT system calls, and the Windows libraries (`ntdll`, `kernel32`, `user32` and so on) are written from scratch in Rust. An unmodified `.exe` is loaded and runs against them. Results are compared with real Windows, and leaked Windows source code is neither used nor looked at.

## What works

- **Unmodified Windows programs**, 64-bit and 32-bit, among them Notepad++, 7-Zip with its file manager and PuTTY
- **Browsers start:** Firefox, Zen, Chrome, Brave, Opera and Vivaldi show pages from the internet and play videos with sound. They still draw without a graphics card, and extensions are untested
- **Its own desktop** with windows, taskbar or dock, start menu, search, notifications, control center and settings, sharp on high-resolution screens. Searching for "Task Manager" or "Paint" takes you to the matching NyuOS program
- **Text from around the world:** Greek, Cyrillic, Chinese, Japanese, Korean and color emojis, in the interface, in the console and in programs. Arabic, Hebrew, Thai and Hindi are still missing
- **Several screens** where windows and text have the same physical size on each of them
- **Sound** with a mixer that has a slider for every program and groups them into game, chat, music and system
- **Security:** user accounts, file permissions, a sandbox, a firewall that asks before a program goes online, and malware protection that stops programs that encrypt files in bulk. Signatures for known malware are still missing
- **A space for AI agents:** a program only gets the folders and network targets you allow and can be stopped at any time. So far only for command line programs
- **Its own apps:** file manager, photos, disk usage, system monitor, admin center and a console with `cmd.exe` and SSH

## What's missing

3D graphics and therefore games, microphone, printing, Wi-Fi, Bluetooth, reliable installers and installing it on real PCs. Programs that bring their own Windows drivers will not work. The user interface is only available in German so far. Also planned: a place for anti-cheat outside the kernel: the kernel protects the game and answers questions, so the anti-cheat no longer needs rights like a rootkit. Makers have to adapt to it. The full list and its order are in the [plan](PLAN.md) (German).

## Try it

You need Python 3, QEMU and Rust with four additional targets:

```sh
rustup target add x86_64-unknown-none x86_64-unknown-uefi x86_64-pc-windows-msvc i686-pc-windows-msvc
cd os
python run.py          # start it in a window
python run.py --iso    # build/nyuos.iso for real PCs, for example with Ventoy
```

On Windows it runs much smoother with the feature "Windows Hypervisor Platform" turned on. On macOS use `python3` and install QEMU with `brew install qemu`. Put your own Windows programs into `os/eigene`, and you'll find them under `C:\Programme`.

## Helping out

- **Take over a part:** write to [nyuos@nyuos.de](mailto:nyuos@nyuos.de) and we'll see what fits.
- **Pull requests** without talking to me first are not accepted yet.
- **Ideas and bugs:** [ideas@nyuos.de](mailto:ideas@nyuos.de)
- **Security issues:** please not in public, but to [security@nyuos.de](mailto:security@nyuos.de)

The code is made with AI: Claude writes almost all of it, and I decide what gets built and what it looks like. A test run starts about 90 virtual machines.

## License

[GPL-2.0-or-later](LICENSE). An [exception](LICENSE-AUSNAHME.md) lets Windows programs have any license. Fonts, third-party test programs and Unicode's keyboard data keep their own licenses. If you publish your own version, please don't call it NyuOS and use a different logo.

NyuOS is not affiliated with Microsoft.
