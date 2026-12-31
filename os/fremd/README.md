# Fremde Programme für die Tests

Unveränderte Windows-Programme. An ihnen zeigt sich, ob NyuOS echte `.exe`-Dateien
ausführt. Sie gehören nicht zu NyuOS und behalten ihre eigenen Lizenzen.

| Datei | Herkunft | Lizenz | SHA-256 |
|---|---|---|---|
| `lz4.exe` | lz4 1.10.0, `lz4_win64_v1_10_0.zip` von github.com/lz4/lz4, gebaut mit MinGW | GPL-2.0-or-later | `c2b1ecab4289b72ce97257c699d497d3b34387e04f935fb7524c4fa17b05f248` |
| `cli-64.exe` | setuptools 65.5.0, gebaut mit Microsofts Compiler | MIT | `28b001bb9a72ae7a24242bfab248d767a1ac5dec981c672a3944f7a072375e9a` |

`fenster.exe` ist die Ausnahme: Es ist unser eigenes Programm, aber mit einem fremden Compiler (Visual Studio 2022) und dessen
Windows-Headern übersetzt. Der Quelltext steht in `fenster.c`, der Befehl in `fenster.sh`. `fenster` zeigt das Fenster, `fenster pruefen`
testet `user32` und `gdi32`.

Menüs, Dialog, Texte und Symbol stehen in `fenster.rc`, `fenster.ico` ist selbst gezeichnet.

`probe.lz4` ist selbst erzeugt: 270.016 Bytes Zufallswörter, gepackt mit `lz4 -9`.

## Eigene Prüfprogramme mit fremdem Compiler

Bis auf `alltag.exe`, `editorhilfen.exe`, `cpp.exe`, `steuerung.exe`, `c2013.exe`, `cpp2013.exe`, `sprache.exe` und `abfangen.exe` alle mit llvm-mingw (Clang 23) übersetzt, `B` ist dessen Ordner `bin`.

**`crt.exe`** (`crt pruefen`) vergleicht unsere C-Bibliothek mit der von Apple. Dasselbe Programm schreibt auf dem Mac
seine Ergebnisse nach `crt.txt`, die Windows-Fassung enthält sie und muss auf dieselben kommen. Es startet über die
`ucrtbase` wie heutige Programme.

```
cc -O1 -fno-builtin -w -o /tmp/crt crt.c && /tmp/crt > crt.txt
$B/x86_64-w64-mingw32-clang -O1 -fno-builtin -w -s -o crt.exe crt.c -Wl,--no-insert-timestamp
```

**`cpp.exe`** (`cpp pruefen`) vergleicht genauso unsere C++-Bibliothek `msvcp140.dll` mit der von Windows: Ströme,
Regionen, Zahlen, Zeiten, Kodierungen, Dateien, Threads und Ausnahmen, gut 2.300 Ergebnisse. Es ist mit dem Compiler von
Microsoft übersetzt (Visual Studio 2022), wie die meisten Programme, die diese Bibliothek brauchen. Dessen Tabellen für
Ausnahmen (`__CxxFrameHandler4`) kommen sonst in keinem Prüfprogramm vor. Ein erster Lauf auf Windows schreibt `cpp.txt`:

```
echo 1 10 "cpp.txt" > cpp.rc
cl /nologo /std:c++20 /O1 /MD /EHsc /utf-8 /w /c cpp.cpp
rc /nologo cpp.rc && link /nologo /Brepro /out:cpp.exe cpp.obj cpp.res
del cpp.txt && cpp
rc /nologo cpp.rc && link /nologo /Brepro /out:cpp.exe cpp.obj cpp.res
```

**`c2013.exe`** (`c2013 pruefen`) prüft, was ältere Programme von `msvcr120.dll` (Visual C++ 2013) erwarten, knapp 700
Ergebnisse: Textausgabe mit ihren alten Eigenheiten, Zahlen, Zeichen, Zeiten, Dateien, Programmstart, Ausnahmeklassen. Es
lädt die Bibliothek selbst und fragt jede Funktion einzeln ab. Befehle wie bei `cpp.exe`, der erste Lauf braucht ein
Windows mit dem Paket von 2013.

**`cpp2013.exe`** (`cpp2013 pruefen`) macht dasselbe mit `msvcp120.dll`, der C++-Bibliothek von 2013, gut 1000 Ergebnisse.
Den Compiler dazu gibt es hier nicht, deshalb baut das Programm die Klassen von Hand nach und ruft alles über den Namen.
`cpp2013 zeigen msvcp110` fragt die Fassung von 2012: Sie liest keine Sechzehner-Kommazahlen, und Fehlertexte stehen dort
einfach statt doppelt.

**`cpp2010.exe`** (`cpp2010 pruefen`) prüft `msvcp100.dll` von 2010: Ströme, eigene Puffer und Facetten, Ausnahmen, Aufbau
der Klassen. Die Klassen stehen im Programm selbst. Das Soll `cpp2010.txt` stammt von der echten `msvcp90.dll` (2008), mit
`-DV90` übersetzt und ausgegeben ohne Argument, ohne die Zeilen `42` und `43` von `cout`. Importbibliotheken entstehen
mit `lib /def` aus den Namen der jeweiligen DLL.

**`sprache.exe`** (`sprache pruefen`) prüft, was der Compiler von Microsoft selbst aus der Laufzeit braucht: `__try`,
C++-Ausnahmen, Typabfragen, Rechnen mit 64 Bit und Gleitkomma. `rechnen.c` steckt zweimal darin, einmal für das alte
Rechenwerk und einmal für SSE. `sprache beenden` und `sprache niemand` enden absichtlich mit einem Absturz.

**`abfangen.exe`** (`abfangen pruefen`) prüft, ob Fehler im Code zu C++-Ausnahmen (`_set_se_translator`) und zu Signalen (`signal`, `raise`)
werden. Übersetzt mit `/EHa`. `abfangen niemand` endet absichtlich mit einem Absturz.

**32 Bit:** In `32/` liegen `sprache`, `c2013`, `cpp`, `cpp2013` und `abfangen` als 32-Bit-Programme mit eigenem Soll. Alle fünf
übersetzt `sh uebersetzen.sh`, mit `BITS=64` die für 64 Bit. Das Soll schreibt jeweils ein Lauf auf dem echten Windows.
`cpp2013_32.h` nennt zu jedem Namen aus `cpp2013.cpp` den der 32-Bit-Bibliothek.

**`steuerung.exe`** prüft Baumansicht, Datei-, Farb- und Schriftdialog, Tastenbelegung, Farbtabellen und die Befehlszeile.
`sh steuerung.sh` übersetzt es mit Visual Studio 2022. Seit es alle anderen Klassen gibt, fragt es nach `NativeFontCtl`, die fehlt. Diese eine
Zahl (`ICC_NATIVEFNTCTL_CLASS`) ist im fertigen Programm von Hand getauscht, der nächste Lauf des Compilers ergibt dasselbe.

**`leisten.exe`** prüft Liste, Leisten, Karteireiter, Eigenschaftsseiten und das Bewegen von Dateien (`leisten.c`,
derselbe Befehl). Seit es einen Papierkorb gibt, scheitert Löschen mit `FOF_ALLOWUNDO` nicht mehr. An der Stelle steht jetzt Umbenennen
ohne Ziel, auch diese eine Zahl (`FO_DELETE` zu `FO_RENAME`) ist im fertigen Programm von Hand getauscht.

**`prozesse.exe`** prüft das Starten von Programmen, Vererben von Handles, gemeinsamen Speicher und Abbildungen von
Dateien (`prozesse.c`, GPL-2.0-or-later). Es startet dafür sich selbst. Übersetzt wie `leisten.exe`.
Seit es die Abfrage für Administratorrechte gibt, scheitert „runas“ bei einem fehlenden Programm mit Fehler 2 statt 5. Auch
diese Zahl ist im fertigen Programm von Hand getauscht.

**`editorhilfen.exe`** prüft, was Notepad++ zusätzlich braucht: Dateidialog als COM-Objekt, Hooks, `WM_PRINT`, Hinweise,
Schieberegler, INI-Dateien, Threadpool und `shlwapi` (`editorhilfen.c`, übersetzt mit `sh editorhilfen.sh`).

**`alltag.exe`** prüft, was beim Durchspielen echter Programme gefehlt hat: Zwischenablage zwischen zwei Programmen und
das Kontextmenü über die Tastatur (`alltag.c`, dort steht der Befehl).

**`ausnahmen.exe`** prüft C++-Ausnahmen in dem Format, das der Compiler von Microsoft erzeugt. `m.lib` und `k.lib`
nennen nur die benutzten Funktionen aus `msvcrt.dll` und `kernel32.dll`, erzeugt mit `llvm-dlltool -m i386:x86-64`.

```
$B/clang++ --no-default-config --target=x86_64-pc-windows-msvc -O2 -fexceptions -fcxx-exceptions -nostdinc -c -o a.obj ausnahmen.cpp
$B/lld-link /entry:start /subsystem:console /nodefaultlib /Brepro /out:ausnahmen.exe a.obj m.lib k.lib
```
