# Kernel: Devices

The kernel has only a few drivers of its own. They are enough for a virtual machine. NyuOS has hardly been tested on real PCs.

| Area | What works |
|---|---|
| Disks | virtio, plus a RAM disk |
| Network | virtio and some cards from Intel |
| Graphics | virtio, otherwise the image from the firmware |
| Sound | HD Audio, output only |
| USB | Keyboards, mice and hubs on xHCI |
| Without USB | Keyboard and mouse over PS/2 |

There is no driver yet for the hard disks and SSDs of real PCs, that is, NVMe and SATA. So there NyuOS only runs from the RAM disk. Wi-Fi and 3D on real graphics cards are also missing.

## Finding devices: PCI and ACPI

Almost all devices sit on the PCI bus. `pci.rs` queries it and returns vendor, type and addresses of every device.

ACPI are firmware tables that describe the rest. `acpi.rs` reads from them the processor cores, the interrupt routing and how to power off the PC. ACPI also contains small programs in its own language. The kernel does not execute them, it only searches them for the values needed to power off.

## Interrupts: APIC

A device uses an interrupt to report that there is something to do. `apic.rs` routes these interrupts to the first processor core. Only the bare minimum happens there, a thread does the work afterwards. The timer for the scheduler also lives here.

## Sound: HD Audio

`sound.rs` is the mixer, `sound/hda.rs` the driver for the card. HD Audio is an open standard that almost every PC uses to output sound.

- **Format:** The kernel knows only one: 48000 pairs per second, left and right, 16 bits each. The Windows libraries convert everything else beforehand, see `os/windows/sysmisc/src/sound`.
- **Mixing:** Every program opens its own streams and writes into them. A high-priority thread mixes a new chunk every 10 ms and stays 30 ms ahead of the card. If nobody plays anything for a second, the card rests.
- **Card:** The driver searches from every output for the path back to a converter and opens it. What the card answers is checked before anyone uses it.
- **System sounds:** `sound/events.rs` plays them. Whoever triggers one only leaves a request, and a separate thread reads the file with the rights of the user. `os/nt/src/sounds.rs` shows which events exist and where changes are stored. The places in the registry are the same as in Windows. The recordings are FLAC files in `klaenge/`, and `os/klaenge.py` turns them into WAV files during the build.
- **Trying it out:** The test `ton` plays three known tones and several system sounds. QEMU records everything, and `run.py` compares it.
- **Recording:** `sound/ear.rs` hands what comes from the microphone to everyone who is listening. The card only records while someone listens. If the card that plays has no microphone, the kernel looks for one on the other sound cards. `hearing.rs` decides who hears anything. Everyone else gets silence at the same pace, so a program does not notice that it isn't allowed.

HDMI, USB headphones and Bluetooth do not work yet.

## virtio

virtio is a standard for devices that only exist in virtual machines. QEMU provides them.

- **Disk** (`virtio.rs`): Several requests run at the same time. The device only writes into the driver's own buffers, never directly into other memory. If it takes too long to answer, it is considered faulty.
- **Network** (`virtio/net.rs`)
- **Graphics** (`virtio/gpu.rs`): The kernel draws into memory and tells the card which parts have changed. The card then fetches them. Multiple screens work too. 3D is described in [Graphics card](Kernel-Graphics-Card.md).

The kernel also checks what a device answers. Wrong values must not crash it.

## Screen without virtio

If there is no virtio graphics card, the kernel draws into the framebuffer that the firmware has set up. The resolution is then fixed from boot on. A driver for the graphics cards of real PCs is still missing.

## USB

`usb.rs` handles the devices, `usb/xhci.rs` the controller. xHCI is the controller type that all newer PCs have. Older controllers do not work.

- Keyboards and mice work, also behind several hubs.
- Plugging and unplugging works while the system is running.
- The kernel does not recognize USB sticks as drives yet.
- What a device says about itself is checked. After all, anyone can build a USB device.

## Intel network cards

`intel.rs` knows two families:

| Family | Cards |
|---|---|
| Older | 82574, 82583, I217 to I219 |
| Newer | 82576, I350, I210, I211, I225, I226 |

So far only the 82574L and the 82576 have been tested, both in QEMU. If you have one of the other cards in a PC, we would be happy to get a report at ideas@nyuos.de.

Planned: cards from Realtek and Broadcom, plus Broadcom Wi-Fi.

## Input

`keyboard.rs` and `mouse.rs` read PS/2, which virtual machines and some laptops use. USB ends up in the same place. So windows do not notice where a key comes from. In a virtual machine the mouse can report its exact position. Then the pointer does not stay captured in the window.

## Device manager

`devices.rs` collects all PCI, USB and PS/2 devices for the Admin Center. A driver claims its device with `claim()` from `pci.rs`, otherwise it is listed there without a driver.

Network cards, USB keyboards and USB mice can be disabled. Only the Admin Center may do this, and it asks first with a confirmation card. What is disabled is stored in `C:\Windows\Ausgeschaltet.txt` and stays disabled after a reboot. The only keyboard always stays on.

## Power off

`power.rs` first asks the programs to close. If one stays open, a confirmation card asks what to do. Then the kernel finishes writing all disks and powers off the PC via ACPI. If that does not work, it tells you that you can switch it off yourself.

## Adding a driver

1. Look at `intel.rs`. There you see everything in one example.
2. Find your device with `pci.rs` and call `claim()` as soon as it is running.
3. Do not trust the device. Check every length and every number it delivers, and never wait without a timeout.
4. Only give it memory that belongs to nobody else.
5. Network cards implement the trait `Card` from `network.rs`. In Rust, a trait is a list of capabilities that a type must have.
6. If QEMU can emulate the device, add a test in `os/run.py`.

Stick to public datasheets. Code from other drivers may only go in if its license fits, see [Contributing](Contributing.md).
