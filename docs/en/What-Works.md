# What works

As of January 2, 2027. Everything here applies to NyuOS in a virtual machine.

## This works

**Windows programs**

- Unmodified 64-bit and 32-bit programs, for example Notepad++, 7-Zip with its file manager and PuTTY. Git, Git Bash and Node.js run in the console too. Git Bash also opens in its own window. `git log` shows nothing there yet, `git --no-pager log` works. In the console both do.
- Visual Studio Code opens files, edits, saves and searches. Its built-in terminal runs with the command prompt, PowerShell is still missing. It needs a lot of memory: 4 GB is tight, and on a large screen it crashes with that. With 8 GB it runs.
- VLC plays films in H.264 and VP9 and music as MP3, also full screen. In the virtual machine the sound sometimes has short gaps.
- Discord gets as far as its starting window. Nobody has signed in there yet, so chats and calls are untested.
- Programs that use AVX and AVX2. AVX-512 is still missing.
- Programs that draw with Direct2D and DirectWrite, for now on the processor. Direct2D 1.1 and newer is missing.
- Scripts with `.bat` and `.cmd`.

**User interface**

- A setup at the first start: keyboard, time zone, account, name of the PC, look and protection.
- Windows, taskbar or dock, start menu, search with a calculator, notifications, control center and settings.
- Programs can be pinned to the taskbar or the dock.
- Sharp display on high-resolution screens and several screens.
- Light, dimmed or dark: by hand, by time of day or by the position of the sun. The wallpaper fades from the picture for the day to the one for the evening. Browsers and websites follow along.
- Effects for desktop and lock screen that you paint onto the picture: water sways, snow falls, a line glows.
- Greek, Cyrillic, Vietnamese, Chinese, Japanese, Korean and colorful emoji, in NyuOS itself and in programs. Scripts such as Arabic, Hebrew, Thai or Hindi are still missing.
- Links open in the browser you chose, even if a program wants to force Edge.
- Several users with password or PIN, their own folders and a lock screen.

**Own programs**

- "Dateien" (Files) with a home page for drives, recently used items and favorites, plus photos, system monitor and admin center with device manager.
- "Dateien" unpacks ZIP, 7z, RAR, TAR, GZ, BZ2, XZ, ZST, CAB and ISO and packs ZIP and 7z, with a password too. RAR files from before version 2.9 do not work.
- "Speicherplatz" (Disk usage), which shows what takes up space and cleans up old files. If a drive runs low, you get a notification.
- A command line with tabs, its own `cmd.exe` and SSH (with it you control other computers remotely).
- "Automationen" (Automations): workflows made of blocks that run on their own at a set time or when a file, drive or program shows up.
- A task scheduler that starts programs at set times, at sign-in or when nothing is going on. It also reads tasks from Windows, except those that wait for an event.

**Network and protection**

- Internet over IPv4 and IPv6.
- A firewall that asks for every program separately. In the admin center you create your own rules by port and address and see live what gets blocked.
- Folders on a NAS or another PC as a drive (SMB). You connect them in "Dateien" (Files) under "Netzwerk" or in the console, see [Using NyuOS](Using-NyuOS.md).
- A random address and no name in networks you don't know, plus a warning when something points to someone listening in.
- Separated programs, file permissions and protection against programs that suddenly encrypt many files. More in [Security and privacy](Security-and-Privacy.md).

**Technology**

- Several processor cores, several drives and the graphics card of the virtual machine.

## This is missing or shaky

| Area | Status |
|---|---|
| Browsers | Chrome, Brave, Firefox, Zen, Vivaldi and Opera can be installed. Firefox, Zen, Chrome, Brave, Opera and Vivaldi start and show pages from the internet, including emojis. Videos play too, with sound, but not everywhere: Instagram does not work in Firefox yet. Edge can be installed too and shows its start page, nothing more is tested there yet. All of them still draw without a graphics card, and extensions are untested. |
| Installers | Do not run reliably yet. NyuOS installs, repairs and removes MSI packages (the package format of Windows), so far only tested with our own packages. It shows a package's own windows too. Patches and actions in VBScript or JScript are still missing. The Spotify installer finishes, then Spotify starts and shows its sign-in window. Signing in and playing music have not been tested yet. MSIX packages with ordinary programs can be installed and then show up in the start menu. Unencrypted packages with a signature from the Microsoft Store work too, tested with NanaZip. Its commands for the console run, for example `NanaZipC`, and the windows of `NanaZipG`. Its main window does not open, because NyuOS lacks the XAML interface for it. |
| Programs using .NET | The groundwork is there: simple programs for the .NET Framework, with and without windows, ran in our trials. They need Wine Mono for that, and NyuOS does not set it up by itself yet. Without it, NyuOS tells you that .NET is missing. Programs using WPF do not work yet, .NET 5 and newer is untested. |
| Sound | Programs and browsers play sound, several at once. Volume for everything, for every program and if you want for four channels, plus easier to understand conversations and games. NyuOS has its own sounds, and each one can be replaced, made quieter or turned off. So far this has only been tested in the virtual machine. Recording works through the PC's microphone jack, but no real microphone has been tested yet. There is an equalizer for it in the settings. HDMI, USB and Bluetooth are still missing. |
| Printing and scanning | Programs can save their pages as PDF, with text you can select. Real printers and scanning are still missing. |
| Wi-Fi and Bluetooth | Missing. |
| 3D and games | Still missing for programs. A program that brings its own Direct3D and a Vulkan driver can draw with them, NyuOS ships neither yet. In the virtual machine NyuOS itself can already use 3D on the graphics card, turned off by default. |
| Real PCs | Hardly tested. Only network cards from Intel work there. |
| Malware protection | Checks programs and watches their behavior, but has no detection lists for real malware yet. |
| Signing in | Only with password or PIN. |
| Photos | Only shows JPEG and PNG from folders on the device. The standalone app [NyuPhotos](https://github.com/MinifyX/NyuPhotos) already handles more formats and is meant to replace the built-in one later. |
| Keyboard | 36 layouts for 27 languages with Latin script, adjustable per keyboard. A few key presses reveal which one fits. Keyboard shortcuts can be remapped, and if you want they are laid out as on macOS. Programs can register their own shortcuts that apply everywhere. |

## This is planned

There are no dates for it.

- Planned: Signing in with finger, face and security key.
- Planned: Switching from Windows and from the Mac. The data comes from the old disk or over your own network, without internet and without an account. More in the [FAQ](FAQ.md).
- Planned: Several headphones and speakers at once, several microphones at once and a separate mix for the stream.
- Planned: 3D sound over headphones. Plus an artist mode that changes nothing about the sound.
- Planned: A built-in soundboard for your own sound files, heard by you, in calls and on stream. If you like, its buttons stay visible on top of all windows.
- Planned: Lighting for keyboard, mouse, fans and RAM with OpenRGB, without the vendor's software.
- Planned: Mixing consoles like the RØDECaster Pro II, controls over MIDI and Stream Deck, ASIO and Bluetooth headphones.
- Before a program may use the microphone, NyuOS asks you. While it is listening, there is a sign in the bar.
- Planned: Reading and writing drives with Btrfs and NTFS.
- Planned: More keyboard layouts.
- Planned: Real printers, scanning and a place to store documents.
- Planned: Installing programs centrally and removing them completely. Installations are already being recorded.
- Planned: Updates for system, drivers and programs in one place, also for many PCs in companies.
- Planned: Apps for music, contacts, mail and messages and a connection to the phone.
- Planned: Mello, an AI assistant. It stays off until you turn it on.
- Planned: Linux programs through a layer of their own.
- Planned: Versions for servers.

## This will never be complete

Not every Windows program will run. Some bring their own drivers for the Windows kernel, others rely on bugs in Windows. Games with copy protection or anti-cheat in the kernel belong here too. NyuOS does not get around such locks.
