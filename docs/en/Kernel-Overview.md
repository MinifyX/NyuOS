# Kernel

The kernel is the part of NyuOS that runs directly on the hardware. It hands out memory and CPU time, talks to the devices and makes sure that no program gets in another's way. These pages are for you if you want to understand or change how it does that.

The kernel is written in Rust, without Linux underneath and without the Rust standard library. Its code is in `os/kernel`. It is licensed under the GPL, version 2 or later.

## What makes it different

It natively understands what Windows programs expect. Processes, handles, access rights and status codes have the same form as in the Windows kernel, which is called NT. So there is no translation to another system in between. The Windows libraries that programs load are still our own. More on this in [Windows Programs](Windows-Programs.md).

## All kernel pages

| Page | What it covers |
|---|---|
| [Boot](Kernel-Boot.md) | From power-on to the desktop |
| [Memory](Kernel-Memory.md) | Pages, address spaces, heap, shared memory |
| [Processes](Kernel-Processes.md) | Threads, scheduler, handles, jobs, pipes, time |
| [System calls](Kernel-System-Calls.md) | How programs talk to the kernel |
| [Files](Kernel-Files.md) | FAT32, partitions, access rights, registry |
| [Devices](Kernel-Devices.md) | Disks, USB, network cards, graphics |
| [Graphics card](Kernel-Graphics-Card.md) | 3D in the VM, composing, how to continue |
| [Network](Kernel-Network.md) | TCP/IP, sockets, firewall |
| [Security](Kernel-Security.md) | Tokens, sandbox, CPU protections |
| [Development](Kernel-Development.md) | Building, testing, debugging, rules |

New here? Then read [Architecture](Architecture.md) first, then [Boot](Kernel-Boot.md) and [System calls](Kernel-System-Calls.md).

## Module map

All paths are under `os/kernel/src`. Almost every file starts with a paragraph that explains what it is for.

| Area | Modules |
|---|---|
| Boot and output | `main.rs`, `splash.rs`, `console.rs`, `serial.rs`, `input.rs` |
| Processor | `cpu.rs`, `cores.rs`, `interrupts.rs`, `apic.rs`, `port.rs` |
| Memory | `memory/` |
| Processes and threads | `process.rs`, `scheduler.rs`, `sync.rs`, `object.rs`, `job.rs`, `pe.rs`, `resource.rs`, `inspect.rs`, `helper.rs` |
| Messages and time | `pipe.rs`, `pipe/`, `delivery.rs`, `time.rs`, `timer.rs`, `clock.rs`, `alarm.rs`, `times.rs`, `care.rs` |
| System calls | `syscall.rs`, `rules.rs` |
| Services and logs | `services.rs`, `events.rs`, `trace.rs` |
| Files and registry | `fat.rs`, `fat/`, `registry.rs` |
| Devices | `pci.rs`, `virtio.rs`, `virtio/`, `usb.rs`, `usb/`, `intel.rs`, `acpi.rs`, `devices.rs`, `keyboard.rs`, `layouts.rs`, `mouse.rs`, `power.rs` |
| Sound | `sound.rs`, `sound/` |
| Network | `network.rs`, `network/`, `adapter.rs`, `computer.rs`, `identity.rs`, `watch.rs`, `firewall.rs`, `history.rs` |
| Rights and protection | `security.rs`, `accounts.rs`, `rights.rs`, `agents.rs`, `signature.rs`, `revocation.rs`, `shield.rs`, `shield/`, `random.rs` |
| User interface | `desktop.rs`, `desktop/`, `shell.rs`, `shell/`, `station.rs`, `clipboard.rs`, `atoms.rs`, `screen.rs`, `font.rs` |
| Tests and measurements | `selftest.rs`, `selftest/`, `measure.rs` |

Some parts do not need the kernel at all, so they are separate packages in `os/`. For example, `netz` is the network stack without hardware and `krypto` is the cryptography. Such packages can be tested on their own.

## What is still inside the kernel today

The kernel currently draws the desktop, window frames, taskbar, start menu, calendar and lock screen itself. This is simple and fast, but it makes the kernel bigger than it needs to be. A bug in the user interface can stop the whole system.

Other things have already moved out and run as normal programs:

- the command line
- the malware protection, as far as it scans files
- the apps, for example Files and Settings

Planned:

- Desktop, windows and start menu will move into their own processes. So nothing new that only the user interface needs should go into the kernel.
- The kernel will then also be available on its own, with a small example system.
- Drivers that are not needed everywhere will be separated from the kernel.

You must still be able to rely on the firewall prompts and the administrator rights prompts after that. No program may imitate them or answer them itself.

## What is not stable yet

The system calls belong only to the kernel and the bundled libraries. Their numbers and parameters can change at any time. So programs should use the Windows interfaces and never call the kernel directly.
