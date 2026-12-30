# Architecture

This page is for you if you want to find your way around the source code. Everything of the system is under `os/`.

## The layers

```text
Windows program (.exe, unmodified)
        |
kernel32, user32, gdi32 and many more      os/windows
        |
ntdll                                      os/windows/ntdll
        |  system call
Kernel                                     os/kernel
        |
Devices: disk, network card, screen
```

1. **The boot loader** (`os/boot`) is a UEFI program. UEFI is the firmware a PC runs when it is switched on. The boot loader has the kernel built in and hands it memory, screen and time. What is handed over is defined in `os/bootinfo`.
2. **The kernel** (`os/kernel`) manages memory, processes, files, network and permissions. It currently also draws windows, taskbar and start menu itself, see `os/kernel/src/desktop`. More in [Kernel](Kernel-Overview.md).
3. **The Windows libraries** (`os/windows`) run inside the program's process. Only `ntdll` talks to the kernel, the others build on it. More in [Windows programs](Windows-Programs.md).
4. **The programs** use the same libraries as third-party software. "Dateien" (Files), "Fotos" (Photos) and the settings are normal `.exe` files too. More in [Apps](Built-in-Apps.md).

What kernel and libraries both need to know is defined only once in `os/nt`: error codes, permissions, structures and the list of system calls.

## Folders under os

Every folder with a `Cargo.toml` is a crate, which is what a package is called in Rust.

| Folder | Contents |
|---|---|
| `boot`, `bootinfo` | Boot loader and handover to the kernel |
| `kernel` | The kernel including the user interface |
| `nt` | Shared constants, structures and system calls |
| `windows` | Windows libraries and the included programs |
| `programs` | Tiny check programs that talk directly to the kernel |
| `fremd` | Test programs that are third-party or were built with third-party compilers, with origin and license |
| `disk` | Goes unchanged onto drive C |
| `eigene` | Your programs for trying out, you create it yourself, it is not in Git |
| `daten` | Certificates, device names and other data |
| `auszug` | Turns parts into their own repos, see [Apps](Built-in-Apps.md) |

## Building blocks without a kernel

Many parts are their own crates and know nothing about the kernel. They get clock, randomness and devices from outside. That way their tests run on any computer, without a virtual machine.

| Area | Crates |
|---|---|
| Drawing and fonts | `grafik`, `truetype`, `schriftsatz` (line breaking and writing direction), `bilder` (reading WebP and TIFF) |
| Network | `netz`, `http`, `ssh`, `nts` (secure time) |
| Encryption | `krypto`, `tls`, `zert` (certificates) |
| Accounts and logs | `konten`, `ereignisse`, `aufgaben` (scheduled tasks) |
| Malware protection | `signaturen` |
| Sound | `klang` |
| Core of the apps | `ordner` (files), `mediathek` (photos) |
| Formats for Windows programs | `xml`, `dom`, `typen`, `verbund` (compound files, such as old Office files and MSI packages) |

`grafik` is used both by the kernel and by `gdi32`, the drawing library for programs. That is why frames and window contents look the same.

## How this becomes a system

`os/run.py` compiles everything, puts the files onto a disk image and starts QEMU:

- 64-bit libraries go to `C:\Windows\System32`, 32-bit ones to `C:\Windows\SysWOW64`. Both come from the same source code.
- Programs go to `C:\Programme`.
- Drive C is formatted with FAT32. The image is written by `os/fat32.py`, an ISO is built by `os/iso.py`.

## Outside of os

| Folder | Contents |
|---|---|
| `docs` | These pages |
| `schutz` | Checks for keys and passwords before every commit, see [Contributing](Contributing.md) |
| `web` | The website |
| `logo` | Logo and icons |
