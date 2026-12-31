# Kernel: Boot

Between power-on and the desktop, two programs run one after the other. The boot loader in `os/boot` brings the kernel into memory. Then the kernel in `os/kernel/src/main.rs` takes over.

## The boot loader

UEFI is the firmware of a PC. It looks for a program on the boot medium and runs it. `os/boot` is such a program. The built kernel is already inside it, so it does not have to search for it first.

It does the following, in order:

1. It collects randomness from the CPU, the firmware and the timestamp counter.
2. It looks for free memory for the kernel and puts it there. The address the kernel later runs at is random on every boot. This is called KASLR and makes attacks harder.
3. It builds page tables. They define which address belongs to which memory and what is allowed there. Code is executable but not writable. Data is never executable.
4. If the boot medium has the file `\NYUOS\C.IMG`, it loads it into RAM, in pieces of 1 MiB wherever there is room. The kernel puts them together. This way NyuOS boots from an ISO or a USB stick without touching the hard disk.
5. It sets up the screen. It prefers the resolution that the monitor itself reports as its best.
6. It reads the clock, the ACPI tables and information about the machine.
7. It exits the firmware and jumps into the kernel.

If something is wrong, "Startfehler:" (boot error:) appears with the reason and the PC halts. This happens, for example, if the CPU cannot protect data from being executed.

Press T a few times once "NyuOS wird geladen" appears and you see the kernel messages instead of the splash screen.

## What is handed over

Both programs use the same description from `os/bootinfo`:

| Field | Content |
|---|---|
| `magic` | Magic number. It contains the version of the handover |
| `framebuffer` | Where the framebuffer is and how it is laid out |
| `memory_map` | Which memory is free and which is not |
| `acpi`, `smbios` | Where the hardware tables are |
| `edid` | What the monitor says about itself |
| `time` | Date and time from the firmware |
| `disk`, `disk_size` | List of the pieces of the RAM disk and its size, if there is one |
| `show_text` | Whether messages are shown instead of the splash screen |
| `seed` | Seed for the random generator. The kernel erases it after reading |

If you change anything here, increase the version in `MAGIC`. Then the kernel notices immediately if the boot loader does not match it.

## The kernel takes over

The entry point is `_start`. It switches to its own stack, which has a guard page below it, and calls `kernel_main`. There everything comes up in a fixed order:

| Step | What is then available |
|---|---|
| Interrupts, randomness, console | Faults are reported from now on |
| Memory, CPU protection | Heap, own page tables, protection features of the CPU |
| ACPI, APIC, time | Hardware information, device interrupts, clock |
| Keyboard, mouse | Input over PS/2 |
| Scheduler, other cores | Threads on all processor cores |
| Splash screen | Runs on the side. The boot never waits for it |
| Power off, USB, virtio, disks | Drive C and further drives |
| Accounts, clock, malware protection, logging | Services that need files |
| Network, sound, pipes, timers | Everything programs need to communicate |
| User interface | The desktop comes last. On the first boot it opens the setup |

The order is not arbitrary. For example, the heap needs randomness first, and threads need a clock.

Once everything is ready, the kernel writes "Grundsystem: OK" (base system: OK) to the serial output. The tests also wait for this line.

## Which drive

If there is a RAM disk, it becomes C. Otherwise the kernel takes the first disk. It does not fall back to another one by itself. Otherwise a plugged-in drive could secretly provide the system. Further drives get letters from D on.

## The other cores

At boot only one processor core is running. `cores.rs` wakes the others one after the other. Each one starts in an ancient 16-bit mode and is brought to 64-bit with a few instructions. Then the kernel compares the timestamp counters. If the counter of a core cannot be synchronized, the core stays off, because otherwise time could run backwards.

## When the boot fails

On a kernel fault everything stops and the screen shows "KERNEL-FEHLER" (kernel error) with the reason and the location. How to continue from there is described in [Development](Kernel-Development.md).
