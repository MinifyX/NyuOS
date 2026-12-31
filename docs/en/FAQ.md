# FAQ

## What is NyuOS?

Its own operating system that runs Windows programs. Kernel, user interface and Windows libraries are written from scratch.

## Can I try it already?

Yes, if you don't mind a few commands in the terminal. There is no ready-made download yet, you build it from source. How that works is described in [Try it](Try-It.md). It is not meant for everyday use yet.

## Can I install it on my PC?

No. You can boot it from a USB stick, then it only runs in memory. It has hardly been tested on real PCs.

## Can I switch from Windows or from the Mac and take my data with me?

Not yet. Three ways are planned:

- **Plug in the old disk:** During setup NyuOS reads your data from the Windows disk and changes nothing there. With BitLocker (the encryption of Windows) you need the recovery key, or you turn BitLocker off beforehand.
- **Over your own network:** The old computer is still running and sends everything over LAN or Wi-Fi. This needs neither internet nor an account and also works from the Mac.
- **On the same PC:** A small program for Windows sets up NyuOS alongside it. Windows stays until you remove it yourself.

Files, photos and bookmarks are meant to come along. Installed programs cannot simply be copied, NyuOS is meant to reinstall them from a list.

## Do all Windows programs run?

No, and it will never be that way. Many smaller programs already run, and six browsers show pages and play videos. Programs with their own drivers are left out. What currently works is described in [What works](What-Works.md).

## Do games run?

Not yet. Above all, 3D graphics are missing. Games that require an anti-cheat in the kernel will only run if the maker joins in. NyuOS does not get around such things. A way without the kernel is planned: NyuOS protects the game itself and answers fixed questions from the anti-cheat. It then no longer sits as deep as a rootkit.

## Is this a Linux?

No. NyuOS has its own kernel.

## What is the difference to Wine and ReactOS?

Wine runs Windows programs on another system, mostly on Linux. ReactOS rebuilds Windows as exactly as possible, including drivers. NyuOS wants to run Windows programs, but goes its own way with the system underneath, for example with the user interface, firewall and permissions.

## Is there code from Microsoft in it?

No. NyuOS does not ship any files from Microsoft and uses no leaked source code. The rules are in [Contributing](Contributing.md).

## Am I being watched?

No. There is no tracking and no advertising. More in [Security and privacy](Security-and-Privacy.md).

## Do I still need a virus scanner?

NyuOS has its own protection, but still without detection lists for real malware. So only start programs you trust.

## Can I remove programs completely?

Not yet. For installations it recognizes, NyuOS already records what is created and changed. Planned: With that, all of it can later be removed again.

## Does it cost anything?

No. NyuOS is free software under the GPL. You may use, change and share it.

## Are the apps also available for Windows?

NyuPhotos is the first one being worked on for that. There is no ready-made setup yet, but you can [build it yourself](https://github.com/MinifyX/NyuPhotos). Planned: more apps.

## Who is behind it?

Mini. He decides what gets built and how it looks. The AI Claude writes almost all of the code.

## Where do I report bugs and ideas?

To [ideas@nyuos.de](mailto:ideas@nyuos.de). Security holes please to [security@nyuos.de](mailto:security@nyuos.de) and not in public.
