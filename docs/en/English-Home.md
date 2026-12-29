# NyuOS

NyuOS is its own operating system, written in Rust. It runs Windows programs without anyone having to adapt them. The kernel (the innermost part, which manages memory, programs and devices), the user interface and the Windows libraries are written from scratch.

NyuOS is still a work in progress. It runs in a virtual machine, which is a simulated computer inside a window. It has hardly been tested on real PCs. Use it to try things out, not for data you need.

## You want to use it

| Page | What it is about |
|---|---|
| [What works](What-Works.md) | What works, what is missing and what is planned |
| [Try it](Try-It.md) | What you need and how to start it |
| [Using NyuOS](Using-NyuOS.md) | Signing in, desktop, keyboard shortcuts, command line |
| [Security and privacy](Security-and-Privacy.md) | Accounts, firewall, malware protection, permissions |
| [FAQ](FAQ.md) | Questions that come up often |

## You want to look at the code

| Page | What it is about |
|---|---|
| [Architecture](Architecture.md) | The layers and the folders |
| [Windows programs](Windows-Programs.md) | How an unmodified `.exe` runs and how to add a missing function |
| [Apps](Built-in-Apps.md) | The included programs, NyuKit and NyuPhotos |
| [Build and test](Build-and-Test.md) | `run.py`, the tests, `probe.py` and `messen.py` |
| [Contributing](Contributing.md) | Ideas, rules for sources, license |
| [Kernel](Kernel-Overview.md) | Everything about the kernel |

## Three repos

- **NyuOS** is the system itself.
- **[NyuKit](https://github.com/MinifyX/NyuKit)** is the shared base of the apps: windows, drawing and Windows calls.
- **[NyuPhotos](https://github.com/MinifyX/NyuPhotos)** is the photo app, also on its own for Windows 10 and 11. There is no ready-made setup yet, you have to build it yourself.

NyuOS is not affiliated with Microsoft and is not supported by Microsoft. Windows is a trademark of Microsoft.
