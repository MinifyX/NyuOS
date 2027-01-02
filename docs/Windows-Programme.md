# Windows-Programme

Hier steht, wie eine unveränderte `.exe` auf NyuOS läuft und wie du eine fehlende Funktion ergänzt.

## Die Idee

Ein Windows-Programm ruft den Kernel normalerweise nicht direkt auf. Es benutzt Bibliotheken wie `kernel32.dll` oder `user32.dll`. Das sind Dateien mit Funktionen, die sich viele Programme teilen. NyuOS bringt eigene Fassungen davon mit, geschrieben in Rust. Für das Programm heißen die Funktionen gleich und verhalten sich gleich.

Es wird also kein Prozessor nachgeahmt und nichts übersetzt. Der Code des Programms läuft direkt.

## Vom Doppelklick bis zum Fenster

1. **Prüfen:** Der Kernel lässt die Datei vom Virenschutz ansehen.
2. **Laden:** `os/kernel/src/pe.rs` liest die Datei. PE heißt das Format von `.exe` und `.dll`. Der Kernel lädt nur das Programm selbst und die `ntdll.dll`. Er behandelt die Datei, als wäre sie bösartig, und prüft jede Angabe.
3. **Bibliotheken suchen:** Den Rest lädt die `ntdll` im Prozess des Programms, siehe `os/windows/ntdll/src/loader.rs`. Eine kaputte Bibliothek kann so nur diesem Programm schaden.
4. **Verbinden:** Die `ntdll` trägt für jede gewünschte Funktion die Adresse ein. Fehlt eine, startet das Programm nicht.
5. **Starten:** Das Programm läuft los.

Speicher ist nie gleichzeitig beschreibbar und ausführbar. Verlangt ein Programm beides, bekommt jede Seite (ein Stück von 4 KB) immer nur eins davon, und der Kernel schaltet bei Bedarf um.

## Systemaufrufe

Mit einem Systemaufruf bittet ein Programm den Kernel um etwas. Namen und Parameter sind wie bei Windows NT, etwa `NtCreateFile`. Die Nummern dahinter sind eigene. Auch bei Windows ändern sie sich mit den Versionen, Programme gehen deshalb über die `ntdll`.

Die Liste steht in `os/nt/src/lib.rs` im Makro `syscalls!`. Daraus entstehen die Aufrufe in der `ntdll` und die Nummern für den Kernel. Mehr steht unter [Systemaufrufe](Kernel-Systemaufrufe.md).

## 32 Bit

Alte Programme rechnen mit 32 Bit. Für sie gibt es alle Bibliotheken ein zweites Mal, aus demselben Quelltext.

- Innen rechnen die Funktionen mit 64 Bit. Das Makro `#[bridge::export]` aus `os/windows/bridge` baut für 32 Bit eine schmale Hülle darum.
- Die 32-Bit-`ntdll` schaltet für einen Systemaufruf kurz auf 64 Bit um. Der Kernel braucht deshalb keine zweite Liste.
- `C:\Windows\System32` zeigt sich diesen Programmen als `SysWOW64`, wie bei Windows.

## Wer macht was

| Bibliothek | Aufgabe |
|---|---|
| `ntdll` | Systemaufrufe, Laden, Heap, Sperren, Ausnahmen |
| `kernel32` | Dateien, Prozesse, Threads, dünn über der `ntdll` |
| `user32`, `gdi32` | Fenster, Knöpfe, Menüs, Zeichnen |
| `comctl32`, `comdlg32` | Listen, Leisten, Dialoge zum Öffnen und Speichern |
| `shell32`, `shlwapi` | Dateien öffnen, Symbole, Ordner |
| `advapi32` | Registry, Rechte, Dienste |
| `ole32`, `oleaut32` | COM, damit benutzen Programme Bausteine voneinander |
| `msvcrt`, `msvcp140` | Laufzeit für C und C++, auch für ältere Jahrgänge |
| `ws2_32`, `winhttp`, `wininet` | Netzwerk |
| `crypt32`, `bcrypt`, `secur32` | Zertifikate und Verschlüsselung |
| `vulkan-1` | Findet einen Vulkan-Treiber und reicht die Aufrufe weiter. Ohne Treiber meldet sie, dass es kein Gerät gibt |
| `sysmisc` | Viele kleine Bibliotheken in einer, der Lader ordnet die Namen zu |

Die `user32` kümmert sich selbst um Knöpfe und Textfelder. Der Kernel kennt nur ganze Fenster.

## Fenster in fremden Fenstern

WebView2 zeigt die Seite eines Browsers mitten in einem Programm. Der Browser läuft dabei in eigenen Prozessen, sein Fenster hängt nur im Programm (`SetParent`).

- Bei seinem Besitzer bleibt es ein äußeres Fenster mit eigenem Bild. Der Kernel legt es über den Gastgeber, hält es an seinem Platz und schneidet es dort ab (`desktop/embed.rs`). `user32/src/embedded.rs` sagt ihm, wo der Platz ist.
- Einhängen darf nur, wem der Gastgeber gehört, und nur Fenster aus einem Prozess, den er selbst gestartet hat, oder aus demselben Programm. Mehr Rechte als er darf der Prozess nicht haben.
- Ein eingehängtes Fenster darf selbst welche enthalten, bis zu acht Ebenen tief. Browser brauchen das für das Fenster ihres Zeichenprozesses.

Ohne Grafikkarte zeichnen Browser ihre Seite mit dem Prozessor und geben das fertige Bild an DXGI, Direct3D 11 und DirectComposition. `sysmisc/src/surfaces.rs` kann genau das: Bilder anlegen, kopieren und im Fenster austauschen. Das Gerät bekommt nur, wer ausdrücklich ohne Grafikkarte auskommt (WARP) und keine Stufe verlangt. Alle anderen hören weiter, dass es keine Grafikkarte gibt.

Bringt ein Programm in seinem Ordner eine eigene `d3d11.dll`, `d3d12.dll` oder `dxgi.dll` mit, lädt NyuOS diese statt der eigenen, wie Windows. So arbeitet etwa DXVK. Es braucht dafür einen Vulkan-Treiber, und den bringt NyuOS noch nicht mit. Treiber stehen wie bei Windows in der Registry unter `SOFTWARE\Khronos\Vulkan\Drivers`.

## Textdienste

Browser binden die Tastatur über die Textdienste von Windows an (`msctf.dll`, Text Services Framework). Für jede Art von Eingabefeld legen sie dort ein Dokument an und sagen, welches den Fokus hat. NyuOS bildet die Seite nach, die Programme benutzen: Verwalter, Dokumente, Texte, Fächer und Zuhörer. Es verhält sich wie Windows ohne eingerichtete Eingabehilfe.

Eingabehilfen selbst, etwa für Japanisch, gibt es noch nicht. Was nur sie brauchen, meldet ehrlich „nicht umgesetzt“.

## Eine fehlende Funktion finden

Leg das Programm nach `os/eigene`, starte `python run.py` und ruf es in der Konsole auf. Die `ntdll` schreibt, was fehlt:

```text
beispiel.exe: SetBeispielW fehlt in kernel32.dll
beispiel.exe: Bibliothek beispiel.dll fehlt
```

Bei Funktionen steht die ganze Liste da, nicht nur die erste. Statt eines Namens kann dort auch „Nummer 17“ stehen, denn manche Programme rufen Funktionen über eine Nummer auf.

Manche Programme fragen erst später mit `GetProcAddress` nach einer Funktion. Dazu gibt es keine Meldung. Das Programm bekommt null zurück und entscheidet selbst, wie es weitergeht.

Schneller geht es ohne Handarbeit mit `probe.py`, siehe [Bauen und Testen](Bauen-und-Testen.md).

## Eine fehlende Funktion ergänzen

1. **Nachlesen:** Was die Funktion tun soll, steht in der öffentlichen Dokumentation von Microsoft. Was dort offen bleibt, klärst du mit einem eigenen kleinen Testprogramm auf echtem Windows. Erlaubte Quellen stehen unter [Mitmachen](Mitmachen.md).
2. **Den Platz finden:** Such in `os/windows/<bibliothek>/src` nach verwandten Funktionen. Oft gibt es schon einen Helfer.
3. **Schreiben:** Die Funktion bekommt `#[bridge::export]` und ist damit für 64 und 32 Bit da.

   ```rust
   #[bridge::export]
   pub unsafe extern "system" fn SetBeispielW(name: *const u16, value: u32) -> i32 {
       if name.is_null() {
           return fail(ERROR_INVALID_PARAMETER);
       }
       // ...
       1
   }
   ```

   `u64` steht dabei für alles, was so breit wie ein Zeiger ist. Muss ein Wert auch bei 32 Bit wirklich 64 Bit haben, nimmst du `Full` aus `os/nt`. Die Regeln stehen oben in `os/windows/bridge/src/lib.rs`.
4. **Nummer eintragen:** Ist die Funktion über eine feste Nummer bekannt, kommt sie in `os/windows/numbers.rs`.
5. **Testen:** Ergänze eine Prüfung in `os/windows/pruefung`. Dieses Programm benutzt die Bibliotheken wie ein fremdes. Einige seiner Teile laufen auch auf echtem Windows, das Soll daneben in einer `.txt` stammt von dort.

### Wenn sich etwas nicht umsetzen lässt

Tu nicht so, als hätte es geklappt. Manche Programme brauchen nur den Namen zum Starten. Solche Funktionen stehen für die `kernel32` in `os/windows/kernel32/src/missing.rs` und melden ehrlich einen Fehler, meist `ERROR_NOT_SUPPORTED`. Das Programm kann dann selbst einen anderen Weg nehmen.

### Wenn der Kernel etwas Neues können muss

Dann brauchst du einen neuen Systemaufruf. Prüf vorher, ob ein vorhandener reicht. Wie es geht, steht unter [Kernel entwickeln](Kernel-Entwickeln.md).
