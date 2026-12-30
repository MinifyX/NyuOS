# Try it

There are no ready-made downloads yet. You build NyuOS from source and start it in a virtual machine. A single script does that.

## What you need

- **Python 3** for the script `run.py`.
- **QEMU**, the program for the virtual machine.
- **Rust** with four additional targets. A target tells the compiler what to compile for.

```sh
rustup target add x86_64-unknown-none x86_64-unknown-uefi x86_64-pc-windows-msvc i686-pc-windows-msvc
```

The virtual machine gets 4 GB of memory and up to eight processor cores, but at most half of yours.

**Windows:** Turn on the feature "Windows Hypervisor Platform". NyuOS runs much smoother with it, and `run.py` uses it on its own.

**macOS:** You get QEMU with `brew install qemu`. The Python command there is `python3`.

**Message "UEFI-Firmware edk2-x86_64-code.fd nicht gefunden" (UEFI firmware edk2-x86_64-code.fd not found):** This file belongs to QEMU, and the virtual machine does not start without it. The script looks for it in the folder `share` next to the QEMU program and in `share/qemu` one level above. Some QEMU packages put it somewhere else or give it a different name.

## Starting

```sh
cd os
python run.py
```

The first run takes a while because everything gets compiled. Then a window with NyuOS opens. The first time, the [setup](Using-NyuOS.md#first-start) comes up. There you enter your name and a password if you want one. If you only click "Weiter" (Next), the account is called "Nutzer" (User) and has none. It is always an administrator.

What comes next is described in [Using NyuOS](Using-NyuOS.md).

## What survives a restart

Drive C is stored in the file `os/build/c.img`. If you start `run.py` again, your folders under `C:\Benutzer`, the accounts and the programs you installed in NyuOS are kept. The files of NyuOS itself are renewed.

If the drive is damaged, the script creates a new one and keeps the old one as `c-alt.img`.

You attach a second drive with `python run.py --laufwerk`. What is on it is kept too.

## Getting your own programs in

1. Create the folder `os/eigene`.
2. Copy your program into it, ideally into a subfolder with all of its files.
3. Start `python run.py` again.

In NyuOS it is then under `C:\Programme`. You find it in the start menu, or you start it by its name on the command line. Programs that run without installation have the best chance.

Two folder names have a meaning: if Notepad++ is in `os/eigene/npp`, NyuOS opens text files with it. If 7-Zip is in `os/eigene/7zip`, it opens archives with it.

You put other files into `os/disk`. They end up directly on drive C.

If a program does not start, run it from the command line. It often says there which function or library is missing. Feel free to send that message to [ideas@nyuos.de](mailto:ideas@nyuos.de).

## On a real PC

```sh
python run.py --iso
```

The result is `os/build/nyuos.iso`. You can boot it from a USB stick, for example with Ventoy.

Good to know:

- It has hardly been tested on real PCs. It may not start on yours.
- You cannot install NyuOS yet. Drive C only lives in memory, so everything is gone after shutting down.
- Networking only works over cable and only with cards from Intel.
- Back up your data first and unplug drives you don't need.
