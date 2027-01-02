# Fremde Teile

NyuOS ist selbst geschrieben und benutzt keine fremden Bausteine im Kernel. Ein paar Daten, Schriften und Rechenwege kommen aber von anderen. Diese Seite sagt, von wem, und unter welchen Bedingungen.

| Teil | Wofür | Von wem | Lizenz |
| --- | --- | --- | --- |
| `os/tonleser/src/opus` | Opus abspielen | Xiph.Org und andere (libopus), Stephen Berry und restsend.com (opus-pure) | BSD-3-Clause, Text unten |
| `os/tonleser/src/tables.rs` | MP3 abspielen | Tabellen in der Form von minimp3 | CC0, also gemeinfrei |
| `os/klangblatt` | Vorlage für Aufbau und Bedienung des Players, umgebaut und in unserem Aussehen | [VLC-Entwurf von Juxtopposed](https://www.figma.com/community/file/1691465999134370980) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| `os/ordner/src/archive` (`rar*.rs`) | RAR entpacken | nach den Lesern von libarchive: Tim Kientzle, Andres Mejia, Grzegorz Antoniak | BSD-2-Clause, Text unten |
| `os/ordner/src/archive` (`lzma`, `filter`, `seven`, `ppmd`) | 7z, LZMA und PPMd entpacken | nach dem LZMA SDK von Igor Pavlov und PPMd von Dmitry Shkarin | gemeinfrei |
| `os/grafik/schrift` | Schriften und Emojis | UwU Sans und UwU Console nach Atkinson Hyperlegible, Noto Sans, Noto Sans CJK, Noto Emoji | SIL Open Font License 1.1, Texte liegen daneben |
| `os/daten` | Gerätenamen und Zertifikate | siehe [Liste](https://github.com/MinifyX/NyuOS/blob/main/os/daten/README.md) | steht dort je Datei |
| `os/nt` | Tastaturen | Unicode | Unicode-Lizenz, `os/nt/LICENSE-Unicode.txt` |
| `os/windows/kernel32/laender` | Wie andere Länder Datum, Uhrzeit, Zahlen und Geld schreiben | Unicode CLDR 48 | Unicode-3.0, `LICENSE-Unicode.txt` liegt daneben |
| `os/fremd` | Prüfprogramme für die Tests, nicht Teil von NyuOS | siehe [Liste](https://github.com/MinifyX/NyuOS/blob/main/os/fremd/README.md) | steht dort je Programm |

Alles andere steht unter [GPL-2.0-or-later](https://github.com/MinifyX/NyuOS/blob/main/LICENSE).

## RAR

Der Leser ist für NyuOS neu geschrieben. Wie RAR packt, steht in den beiden Lesern von libarchive, und danach richtet er sich. Dafür gilt:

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

Der Leser ist für NyuOS neu geschrieben. Er folgt dem Weg von libopus und opus-pure und benutzt ihre Tabellen. Dafür gilt:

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
