# Third-Party Parts

NyuOS is written from scratch and uses no third-party components in the kernel. Some data, fonts and algorithms do come from others. This page says from whom, and under which terms.

| Part | What for | From whom | License |
| --- | --- | --- | --- |
| `os/tonleser/src/opus` | Playing Opus | Xiph.Org and others (libopus), Stephen Berry and restsend.com (opus-pure) | BSD-3-Clause, text below |
| `os/tonleser/src/tables.rs` | Playing MP3 | Tables in the form used by minimp3 | CC0, public domain |
| `os/klangblatt` | Model for the layout and controls of the player, changed and in our own look | [VLC redesign by Juxtopposed](https://www.figma.com/community/file/1691465999134370980) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| `os/ordner/src/archive` (`rar*.rs`) | Unpacking RAR | after the readers of libarchive: Tim Kientzle, Andres Mejia, Grzegorz Antoniak | BSD-2-Clause, text below |
| `os/ordner/src/archive` (`lzma`, `filter`, `seven`, `ppmd`) | Unpacking 7z, LZMA and PPMd | after the LZMA SDK by Igor Pavlov and PPMd by Dmitry Shkarin | public domain |
| `os/grafik/schrift` | Fonts and emoji | UwU Sans and UwU Console based on Atkinson Hyperlegible, Noto Sans, Noto Sans CJK, Noto Emoji | SIL Open Font License 1.1, texts are next to the files |
| `os/daten` | Device names and certificates | see the [list](https://github.com/MinifyX/NyuOS/blob/main/os/daten/README.md) | listed there per file |
| `os/nt` | Keyboard layouts | Unicode | Unicode license, `os/nt/LICENSE-Unicode.txt` |
| `os/windows/kernel32/laender` | How other countries write dates, times, numbers and money | Unicode CLDR 48 | Unicode-3.0, `LICENSE-Unicode.txt` next to it |
| `os/fremd` | Test programs, not part of NyuOS | see the [list](https://github.com/MinifyX/NyuOS/blob/main/os/fremd/README.md) | listed there per program |

Everything else is licensed under [GPL-2.0-or-later](https://github.com/MinifyX/NyuOS/blob/main/LICENSE).

## RAR

The reader was newly written for NyuOS. How RAR packs is described by the two readers of libarchive, and it follows them. These terms apply:

```text
Copyright (c) 2003-2007 Tim Kientzle
Copyright (c) 2011 Andres Mejia
Copyright (c) 2018 Grzegorz Antoniak (http://antoniak.org)
All rights reserved.

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following
conditions are met:
1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer
   in the documentation and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE AUTHOR(S) ``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE AUTHOR(S) BE
LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF
THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## Opus

The decoder was newly written for NyuOS. It follows libopus and opus-pure and uses their tables. These terms apply:

```text
Copyright 2026 Stephen Berry

Copyright 2026 restsend.com

Copyright 2001-2023 Xiph.Org, Skype Limited, Octasic,
                    Jean-Marc Valin, Timothy B. Terriberry,
                    CSIRO, Gregory Maxwell, Mark Borgerding,
                    Erik de Castro Lopo, Mozilla, Amazon

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

- Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.

- Redistributions in binary form must reproduce the above copyright
notice, this list of conditions and the following disclaimer in the
documentation and/or other materials provided with the distribution.

- Neither the name of Internet Society, IETF or IETF Trust, nor the
names of specific contributors, may be used to endorse or promote
products derived from this software without specific prior written
permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER
OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

Opus is subject to the royalty-free patent licenses which are
specified at:

Xiph.Org Foundation:
https://datatracker.ietf.org/ipr/1524/

Microsoft Corporation:
https://datatracker.ietf.org/ipr/1914/

Broadcom Corporation:
https://datatracker.ietf.org/ipr/1526/
```
