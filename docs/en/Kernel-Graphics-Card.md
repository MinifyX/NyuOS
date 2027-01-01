# Kernel: graphics card

This page describes what NyuOS can do in 3D with the graphics card of the virtual machine, how fast that is and how it could continue. Showing images is described in [Devices](Kernel-Devices.md).

## In short

- The driver can do 3D with `virgl`: send drawing commands, create surfaces, wait for the result.
- The desktop can put together background, windows and shadows on the card. The picture is the same, pixel by pixel.
- By default this is off. The numbers are below.
- Programs have no 3D yet. Vulkan or Direct3D is missing for that.

## What QEMU on Windows can do

Checked with QEMU 11.2.0 on Windows 11 with an NVIDIA card. `virtio-vga-gl` is the card with a VGA part, `virtio-gpu-gl-pci` the same one without it. With help from the CPU (WHPX) and without it (tcg) the result was the same everywhere.

| Display | Result |
|---|---|
| `sdl,gl=on` | works |
| `gtk,gl=on` and `gtk,gl=es` | works, only warns about missing DMABUF |
| `egl-headless` | works without a window, test and measurement use it |
| `sdl,gl=es` | crashes at start |
| `sdl` and `none` without `gl` | does not start because OpenGL is missing |

Without the VGA part QEMU reports an error while the firmware is still drawing. Screenshots through QEMU only work while the firmware is visible: once NyuOS shows its image on the 3D card, QEMU answers with "no surface". So we use `virtio-vga-gl` for NyuOS.

QEMU works with OpenGL ES 3.1 here. The card offers two capabilities, `virgl` and `virgl 2`. **There is no Vulkan this way.** The option `venus=on` exists, but the library below it (`virglrenderer`) was built for Windows without the necessary part ("Render server support was not enabled").

## The driver

| File | What for |
|---|---|
| `virtio/gpu.rs` | Show images, queue, check answers |
| `virtio/gpu/three.rs` | Contexts, surfaces, `SUBMIT_3D`, fences |
| `virtio/gpu/virgl.rs` | Writes the drawing commands |
| `virtio/gpu/test.rs` | Test `karte-3d` |
| `desktop/card.rs` | Puts the desktop together on the card |

- A **context** is a separate area on the card. What one context does wrong does not disturb the others.
- A **surface** is an image on the card with memory of the same size in NyuOS.
- A **fence** is a number on a job. When the card reports it back, everything before it is done.

The kernel does not trust the card. It limits the count and length of every answer, and a wrong fence counts as an error. If a card has no 3D, everything runs as before.

`virgl` does not report errors in the drawing commands. So the test fetches the finished picture from the card and compares every pixel with the same calculation on the processor.

### Traps with virgl

Nobody reports these things as errors. The picture is then simply wrong or empty, or it takes forever.

- `SV[0]` with the number of the corner has to become a floating point number right away (`U2F`). If you calculate with it as a whole number first, it becomes 0.
- A minus in front of a whole number (`-TEMP[0]`) counts as the minus of a floating point number. Multiply by -1 instead.
- Images for the screen are upside down on the card. `Stream::target` and `Stream::scissor` turn that around.
- Images for the screen need the mark for that (`SCANOUT`). Otherwise QEMU on Windows refuses them when showing, and the image from the firmware stays.
- There, such images need a format with alpha. Without it every upload fails, and the card reports no error.
- A fence sometimes only passes once the card does something else again. `Gpu::wait_for` then reads back one pixel, which pushes the card on.

## Composing on the card

Every window is its own surface on the card, including frame and round corners. If it only moves, its content is not sent again. The shader calculates with whole numbers and the same formulas as the kernel.

The processor still does these parts:

- taskbar, start menu, menus, notifications and the mouse pointer
- glass, because it has to know what is behind it
- transparent windows and everything that is just opening or closing
- the whole picture at sizes such as 125 or 150 percent and on the lock screen

If the card refuses something, the processor draws from then on.

### Turning it on

```
reg add HKCU\Software\NyuOS\Bildschirm /v Grafikkarte /t REG_DWORD /d 1 /f
```

Then restart. There is no switch in the settings yet.

### Measurement

On this PC composing on the card is not faster, and menus are even slower. That is why it is off by default.

Measured with `messen.py` and WHPX, median of three runs, in milliseconds. Other programs were allowed to compile at the same time, so small differences mean nothing.

| Screen | Composed by | Frame to frame | Delay | Computing per frame | Start menu | Menu |
|---|---|---:|---:|---:|---:|---:|
| 1280 x 800 | Processor, card without 3D | 8.10 | 5.04 | 1.15 | 5.43 | 9.40 |
| 1280 x 800 | Processor, card with 3D | 8.10 | 4.94 | 1.41 | 6.60 | 9.63 |
| 1280 x 800 | Card | 8.10 | 5.22 | 1.54 | 14.51 | 13.49 |
| 1920 x 1080 | Processor, card without 3D | 8.11 | 4.97 | 1.39 | 5.27 | 9.61 |
| 1920 x 1080 | Processor, card with 3D | 8.11 | 4.54 | 1.30 | 5.40 | 9.57 |
| 1920 x 1080 | Card | 8.10 | 5.30 | 1.53 | 9.78 | 14.71 |
| 1920 x 1080, glass taskbar | Processor, card with 3D | 8.10 | 5.92 | 2.30 | 13.61 | 10.46 |
| 1920 x 1080, glass taskbar | Card | 8.10 | 5.95 | 2.43 | 19.80 | 15.99 |

- The card takes almost all of the shadows and windows off the processor. At 1920 x 1080 without glass that is about 0.7 ms per frame.
- In return the way to the card costs about 1.3 ms per frame, 2.2 ms with glass: uploading, sending commands and waiting. Without composing on the card, showing takes only about 0.1 to 0.2 ms.
- Glass, taskbar, menus and pointer are still drawn by the processor.

It will probably only pay off once fewer orders wait one by one and the glass is made on the card too. That has not been measured.

## How to continue

This is a proposal. None of it has been built or downloaded.

### Step 1: Vulkan in the virtual machine

QEMU passes Vulkan on to the card with Venus. That does not work with QEMU for Windows, see above. There are three ways:

- Use QEMU on Linux. That is where Venus is at home, and we could develop without detours.
- Build `virglrenderer` for Windows with Venus. Whether that is possible at all is open, because that part is written for Linux.
- Wait until QEMU for Windows includes it.

I suggest the first one.

The kernel needs for this:

1. Memory that card and program see at the same time (`blob` and `hostmem` in virtio)
2. Contexts with a type of their own (`context_init`), because `virgl` and Venus speak different languages
3. System calls that give a program contexts and surfaces. Each one only gets its own, and the memory it uses is limited.

On top of that comes a `vulkan-1.dll`. The part that translates Vulkan into Venus commands already exists in Mesa. It is free (MIT) but written for Linux. Adapting it is much less work than writing it again.

A useful step in between is Vulkan on the processor, for example with SwiftShader or Lavapipe. That is slow but runs everywhere. It allows testing `vulkan-1.dll`, windows and the next steps without waiting for the card.

### Step 2: Direct3D

| Project | Translates | License |
|---|---|---|
| DXVK | Direct3D 8 to 11 to Vulkan | zlib |
| vkd3d-proton | Direct3D 12 to Vulkan | LGPL 2.1 |

Both are ordinary Windows libraries and need a complete, recent Vulkan with several extensions. Which ones exactly depends on the version and has to be checked before starting. `virgl` is not enough.

DXVK would come first, with a small Direct3D 11 program that draws a triangle. After that, browsers mainly need Direct3D 11. Direct3D 12 comes last.

### Step 3: cards of real PCs

A 3D driver for a real card is by far the largest part. The smallest useful step needs no 3D:

1. Recognize the card on the PCI bus and show what it is. Only read while doing so.
2. Keep using the framebuffer of the firmware, but map it so that writing is fast (write combining).
3. After that, switch the resolution for **one** family.

| Vendor | What to go by | Obstacle |
|---|---|---|
| Intel | Public manuals and the Linux driver | Every generation is a little different |
| AMD | Open Linux driver | Very large, needs firmware from the vendor |
| NVIDIA | Open kernel modules and Nouveau, from the RTX 20 series on | Needs large firmware from the vendor (GSP) |

The first cards are the RTX 2060 and the RTX 2070 (decided by Mini on 1 January 2027). Both are there for testing and have the same chip. Steps NV1 to NV7 are in `PLAN.md`. Vendor firmware does not belong in the repo before its license has been checked.
