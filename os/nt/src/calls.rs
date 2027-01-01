// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Systemaufrufe aus Sicht von Programmen.
use crate::OBJ_CASE_INSENSITIVE;

/// Deklariert alle Aufrufe. Als Attribut kann davorstehen, aus welcher Bibliothek sie kommen. 32-Bit-Programme holen sie sich
/// nicht aus einer Bibliothek: Dort heißen dieselben Funktionen gleich, haben aber andere Parameter.
#[macro_export]
macro_rules! calls {
    ($(#[$from:meta])*) => {
        $crate::declare_calls! {
            [$(#[$from])*]
            pub fn NtClose(handle: u64) -> $crate::Status;
            pub fn NtTerminateProcess(process: u64, status: $crate::Status) -> $crate::Status;
            pub fn NtTerminateThread(thread: u64, status: $crate::Status) -> $crate::Status;
            pub fn NtCreateThreadEx(handle: *mut u64, access: u32, attributes: u64, process: u64,
                entry: $crate::ThreadEntry, argument: u64, flags: u32, zero_bits: u64,
                commit: u64, reserve: u64, list: u64) -> $crate::Status;
            pub fn NtWriteFile(file: u64, event: u64, routine: u64, context: u64, result: *mut [u64; 2],
                buffer: *const u8, length: u32, offset: u64, key: u64) -> $crate::Status;
            pub fn NtAllocateVirtualMemory(process: u64, base: *mut u64, zero_bits: u64, size: *mut u64,
                kind: u32, protection: u32) -> $crate::Status;
            /// Mit Wünschen, wo der Speicher liegen soll
            pub fn NtAllocateVirtualMemoryEx(process: u64, base: *mut u64, size: *mut u64, kind: u32, protection: u32,
                wishes: *const $crate::Wish, count: u32) -> $crate::Status;
            pub fn NtFreeVirtualMemory(process: u64, base: *mut u64, size: *mut u64, kind: u32) -> $crate::Status;
            pub fn NtProtectVirtualMemory(process: u64, base: *mut u64, size: *mut u64, new: u32,
                old: *mut u32) -> $crate::Status;
            pub fn NtCreateEvent(handle: *mut u64, access: u32, attributes: u64, kind: u32, set: u8)
                -> $crate::Status;
            pub fn NtSetEvent(event: u64, previous: *mut u32) -> $crate::Status;
            pub fn NtResetEvent(event: u64, previous: *mut u32) -> $crate::Status;
            pub fn NtWaitForSingleObject(handle: u64, alertable: u8, timeout: *const i64) -> $crate::Status;
            pub fn NtDelayExecution(alertable: u8, interval: *const i64) -> $crate::Status;
            pub fn NtYieldExecution() -> $crate::Status;
            pub fn NtFlushProcessWriteBuffers() -> $crate::Status;
            /// Für das Programm, das den Schreibtisch zeichnet, `action` siehe `BACKDROP_BE`. `area` steht in den Punkten der Programme.
            pub fn NyuBackdrop(window: u32, action: u32, area: *const [i32; 4], result: *mut u32) -> $crate::Status;
            /// Hängt ein Bild an den Zeiger, solange dieses Fenster die Maus mit gedrückter linker Taste festhält. `size`: Breite, Höhe und
            /// die Ecke ab dem Zeiger, alles in echten Punkten. Jeder Punkt wie bei `PER_PIXEL`. Ohne `pixels` ist es wieder weg.
            pub fn NyuSetCarried(window: u32, pixels: *const u32, size: *const [i32; 4]) -> $crate::Status;
            /// Hier wird in diesem Fenster gerade geschrieben: der Schreibstrich, gezählt ab der Ecke des Inhalts. Ohne `line` nirgends.
            pub fn NyuCaret(window: u32, line: *const [i32; 4]) -> $crate::Status;
            /// Aufnahmen vom Bildschirm, nur für „Bildschirmfoto“, siehe `CAPTURE_TAKE`. `count` zählt Punkte.
            pub fn NyuCapture(action: u32, screen: u32, pixels: *mut u32, count: u64, result: *mut [i32; 4]) -> $crate::Status;
            /// Siehe `MARK_CAPTURE`. Nach `old` kommt, was bisher galt.
            pub fn NyuMarkWindow(window: u32, what: u32, value: u32, old: *mut u32) -> $crate::Status;
            pub fn NtDuplicateObject(from: u64, handle: u64, to: u64, target: *mut u64, access: u32,
                attributes: u32, options: u32) -> $crate::Status;
            pub fn NtQuerySystemTime(time: *mut u64) -> $crate::Status;
            pub fn NtQueryInformationProcess(process: u64, class: u32, buffer: *mut u64, length: u32,
                needed: *mut u32) -> $crate::Status;
            pub fn NtSetInformationThread(thread: u64, class: u32, buffer: *const u32, length: u32)
                -> $crate::Status;
            pub fn NtOpenProcessToken(process: u64, access: u32, token: *mut u64) -> $crate::Status;
            pub fn NtOpenThreadToken(thread: u64, access: u32, as_self: u8, token: *mut u64) -> $crate::Status;
            pub fn NtDuplicateToken(token: u64, access: u32, attributes: *const $crate::Attributes, effective: u8, kind: u32, new: *mut u64) -> $crate::Status;
            /// `attributes`: `OBJ_INHERIT` vererbt das Handle.
            pub fn NtOpenProcessTokenEx(process: u64, access: u32, attributes: u32, token: *mut u64) -> $crate::Status;
            pub fn NtOpenThreadTokenEx(thread: u64, access: u32, as_self: u8, attributes: u32, token: *mut u64) -> $crate::Status;
            /// Der Thread handelt danach als niemand. Eingesperrte dürfen das nicht, sie würden damit ihre Grenzen los.
            pub fn NtImpersonateAnonymousToken(thread: u64) -> $crate::Status;
            /// `facts`: angelegt, gelesen, geschrieben, geändert, Merkmale
            pub fn NtQueryAttributesFile(attributes: *const $crate::Attributes, facts: *mut [u64; 5]) -> $crate::Status;
            /// `facts`: angelegt, gelesen, geschrieben, geändert, belegt, Größe, Merkmale
            pub fn NtQueryFullAttributesFile(attributes: *const $crate::Attributes, facts: *mut [u64; 7]) -> $crate::Status;
            /// Gemeinsame Atome: Text gegen Nummer. `length` zählt Bytes.
            pub fn NtAddAtom(name: *const u16, length: u32, atom: *mut u16) -> $crate::Status;
            pub fn NtFindAtom(name: *const u16, length: u32, atom: *mut u16) -> $crate::Status;
            pub fn NtDeleteAtom(atom: u16) -> $crate::Status;
            /// Nur Klasse 0: wie oft, ob es bleibt, Länge in Bytes, Text mit 0 am Ende
            pub fn NtQueryInformationAtom(atom: u16, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            /// Ob zwei Handles dasselbe Objekt meinen. Rechte braucht es dafür keine.
            pub fn NtCompareObjects(first: u64, second: u64) -> $crate::Status;
            /// Listen wie `TOKEN_PRIVILEGES`. In `old` stehen die, die sich geändert haben, mit dem, was vorher galt.
            /// Schlüssel der Registry öffnen und anlegen, Namen wie `\REGISTRY\MACHINE\Software` oder unter einem geöffneten Schlüssel
            pub fn NtOpenKey(key: *mut u64, access: u32, attributes: *const $crate::Attributes) -> $crate::Status;
            pub fn NtOpenKeyEx(key: *mut u64, access: u32, attributes: *const $crate::Attributes, options: u32) -> $crate::Status;
            pub fn NtCreateKey(key: *mut u64, access: u32, attributes: *const $crate::Attributes, title: u32, class: u64, options: u32,
                made: *mut u32) -> $crate::Status;
            pub fn NtAdjustPrivilegesToken(token: u64, all_off: u8, new: *const u32, length: u32, old: *mut u32, needed: *mut u32) -> $crate::Status;
            pub fn NtFilterToken(token: u64, flags: u32, deny: *const u64, dropped: *const u32, limits: *const u64, new: *mut u64) -> $crate::Status;
            pub fn NtReadVirtualMemory(process: u64, address: u64, buffer: *mut u8, size: u64, done: *mut u64) -> $crate::Status;
            pub fn NtWriteVirtualMemory(process: u64, address: u64, buffer: *const u8, size: u64, done: *mut u64) -> $crate::Status;
            pub fn NtSetInformationToken(token: u64, class: u32, buffer: *const u8, length: u32) -> $crate::Status;
            pub fn NtQueryInformationToken(token: u64, class: u32, buffer: *mut u8, length: u32,
                needed: *mut u32) -> $crate::Status;
            pub fn NtCreateFile(file: *mut u64, access: u32, attributes: *const $crate::Attributes,
                result: *mut [u64; 2], size: u64, file_attributes: u32, share: u32, disposition: u32,
                options: u32, extended: u64, extended_length: u32) -> $crate::Status;
            pub fn NtOpenFile(file: *mut u64, access: u32, attributes: *const $crate::Attributes,
                result: *mut [u64; 2], share: u32, options: u32) -> $crate::Status;
            pub fn NtReadFile(file: u64, event: u64, routine: u64, context: u64, result: *mut [u64; 2],
                buffer: *mut u8, length: u32, offset: *const i64, key: u64) -> $crate::Status;
            pub fn NtQueryInformationFile(file: u64, result: *mut [u64; 2], buffer: *mut u64, length: u32,
                class: u32) -> $crate::Status;
            pub fn NtSetInformationFile(file: u64, result: *mut [u64; 2], buffer: *const u64, length: u32,
                class: u32) -> $crate::Status;
            pub fn NtQueryVirtualMemory(process: u64, address: u64, class: u32, buffer: *mut [u64; 6],
                length: u64, needed: *mut u64) -> $crate::Status;
            pub fn NtQueryPerformanceCounter(counter: *mut u64, frequency: *mut u64) -> $crate::Status;
            pub fn NtWaitForMultipleObjects(count: u32, handles: *const u64, kind: u32, alertable: u8,
                timeout: *const i64) -> $crate::Status;
            pub fn NtCreateSemaphore(handle: *mut u64, access: u32, attributes: u64, count: i32,
                limit: i32) -> $crate::Status;
            pub fn NtReleaseSemaphore(handle: u64, count: i32, previous: *mut u32) -> $crate::Status;
            pub fn NtAlertThreadByThreadId(thread: u64) -> $crate::Status;
            pub fn NtWaitForAlertByThreadId(address: u64, timeout: *const i64) -> $crate::Status;
            pub fn NtCreateIoCompletion(handle: *mut u64, access: u32, attributes: u64, threads: u32)
                -> $crate::Status;
            pub fn NtSetIoCompletion(port: u64, key: u64, value: u64, status: $crate::Status, information: u64)
                -> $crate::Status;
            pub fn NtRemoveIoCompletion(port: u64, key: *mut u64, value: *mut u64, result: *mut [u64; 2],
                timeout: *const i64) -> $crate::Status;
            /// `trail` ist eine eigene Ergänzung, siehe `nt::Trail`.
            pub fn NtRaiseException(record: *const u64, context: *const u8, first_chance: u8, trail: *const $crate::Trail)
                -> $crate::Status;
            pub fn NtQueryDirectoryFile(file: u64, event: u64, routine: u64, context: u64,
                result: *mut [u64; 2], buffer: *mut u8, length: u32, class: u32, single: u8, pattern: u64,
                restart: u8) -> $crate::Status;
            /// Nur der Name lässt sich ändern, und nur von einem Administrator.
            pub fn NtSetVolumeInformationFile(file: u64, result: *mut [u64; 2], buffer: *const u32, length: u32, class: u32) -> $crate::Status;
            pub fn NtQueryVolumeInformationFile(file: u64, result: *mut [u64; 2], buffer: *mut u32,
                length: u32, class: u32) -> $crate::Status;
            pub fn NtQueryInformationThread(thread: u64, class: u32, buffer: *mut [u64; 6], length: u32,
                needed: *mut u32) -> $crate::Status;
            // Fenster, siehe `window`. Nur die Namen sind wie bei Windows.
            /// `name` steht für die Klasse, siehe `NyuFindWindow`.
            pub fn NtUserCreateWindowEx(window: *mut u32, parent: u32, title: *const $crate::Text,
                frame: *const [i32; 4], style: u32, name: u64) -> $crate::Status;
            pub fn NtUserDestroyWindow(window: u32) -> $crate::Status;
            pub fn NtUserGetMessage(message: *mut [u64; 6], timeout: *const i64) -> $crate::Status;
            /// Nur an Threads des eigenen Prozesses. Die obere Hälfte von `message` ist frei.
            pub fn NtUserPostThreadMessage(thread: u32, message: u64, first: u64, second: u64)
                -> $crate::Status;
            /// Mit `SET_ACTIVE` allein geht auch ein Fenster, das `NyuFindWindow` findet. Es bekommt dann das Recht
            /// des Aufrufers, nach vorn zu kommen.
            pub fn NtUserSetWindowPos(window: u32, frame: *const [i32; 4], flags: u32) -> $crate::Status;
            pub fn NtUserSetWindowText(window: u32, title: *const $crate::Text) -> $crate::Status;
            /// `pixels` zeigt auf den ersten Punkt von `area`, `stride` zählt in Punkten.
            pub fn NtUserPresent(window: u32, area: *const [i32; 4], pixels: *const u32, stride: u32)
                -> $crate::Status;
            pub fn NtUserGetWindowInfo(window: u32, info: *mut [u32; 12]) -> $crate::Status;
            /// Aufbau siehe `nt::window::INFO_WORDS`
            pub fn NtUserGetDesktopInfo(info: *mut [u32; $crate::window::INFO_WORDS]) -> $crate::Status;
            pub fn NtUserSetCursor(window: u32, kind: u32) -> $crate::Status;
            pub fn NtUserSetCapture(window: u32) -> $crate::Status;
            /// Text für andere Programme, `units` in Zeichen, und beliebige Bytes dazu, höchstens `CLIPBOARD_LIMIT`. Nur
            /// für das aktive Programm. `info` ist Nummer des Inhalts, Zeichen und Bytes.
            pub fn NyuSetClipboard(text: *const u16, units: usize, more: *const u8, bytes: usize, number: *mut u32)
                -> $crate::Status;
            pub fn NyuGetClipboard(text: *mut u16, units: usize, more: *mut u8, bytes: usize, info: *mut [u32; 3])
                -> $crate::Status;
            /// `side` mal `side` Punkte für die Taskleiste, höchstens `ICON_MOST`, oben die Durchsichtigkeit. 0 = kein Symbol
            pub fn NyuSetWindowIcon(window: u32, pixels: *const u32, side: u32) -> $crate::Status;
            /// `flags` aus `WATCH_*`. Das neue Handle ist gesetzt, solange es etwas abzuholen gibt.
            pub fn NyuWatchDirectory(watch: *mut u64, directory: u64, filter: u32, flags: u32) -> $crate::Status;
            /// Holt Änderungen als FILE_NOTIFY_INFORMATION ab, `PENDING`, wenn es keine gibt. Ohne Namen wartet das
            /// Handle danach auf die nächste Änderung.
            pub fn NyuReadWatch(watch: u64, buffer: *mut u8, length: u32, used: *mut u32) -> $crate::Status;
            /// Sucht ein Fenster desselben Programms, auch in anderen Prozessen. `name` und `title` 0 = egal, `after` 0 =
            /// von vorn. Ergebnis 0 = keines. Fenster nur für Nachrichten haben eine gerade `name`, alle anderen eine ungerade. Bei 0 kommen
            /// sie nicht vor.
            /// `desktop` 0 = der dieses Threads
            pub fn NyuFindWindow(window: *mut u32, name: u64, title: *const $crate::Text, after: u32, desktop: u64) -> $crate::Status;
            /// Öffnet eine Fensterstation oder einen Desktop, Merkmale siehe `PLACE_CREATE`.
            pub fn NyuOpenPlace(place: *mut u64, access: u32, name: *const $crate::Text, flags: u32) -> $crate::Status;
            /// Handle des Desktops eines eigenen Threads, bei 0 das der Station. Ohne `place` prüft es nur, ob es beides gibt.
            pub fn NyuQueryPlace(place: *mut u64, thread: u32) -> $crate::Status;
            /// Der Prozess wechselt die Station oder der Thread den Desktop (`PLACE_DESKTOP`). Dessen Nummer steht dann in
            /// `number`, 0 = der, auf dem der Prozess angefangen hat.
            pub fn NyuSetPlace(place: u64, flags: u32, number: *mut u32) -> $crate::Status;
            /// Mit `NtClose` geht das nicht.
            pub fn NyuClosePlace(place: u64, flags: u32) -> $crate::Status;
            pub fn NtUserGetObjectInformation(object: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            /// Namen der Desktops einer Station, bei 0 die aller Stationen. Hinter jedem steht eine 0. `needed` in Bytes
            pub fn NtCreateLowBoxToken(new: *mut u64, token: u64, access: u32, attributes: *const $crate::Attributes, container: *const u8, count: u32,
                capabilities: *const [u64; 2], handle_count: u32, handles: *const u64) -> $crate::Status;
            pub fn NtUserBuildNameList(station: u64, buffer: *mut u16, length: u32, needed: *mut u32) -> $crate::Status;
            /// Schickt einem solchen Fenster eine Kopie der Daten. Das neue Handle ist gesetzt, sobald es geantwortet hat.
            pub fn NyuSendData(reply: *mut u64, window: u32, first: u64, second: u64, data: *const u8, length: u32)
                -> $crate::Status;
            /// Hängt ein Fenster in das eigene `host` ein, oder sagt ihm danach, wo jetzt Platz ist. `parent` ist das Elternfenster, wie es auch die andere
            /// Seite sehen soll. `area`: dessen Ecke und der Platz, beides im Inhalt von `host`. `open`: Es ist samt allem um es herum zu sehen.
            /// `host` 0 löst es wieder, `parent` ist dann `EMBED_FREE` oder `EMBED_GONE`.
            pub fn NyuEmbedWindow(window: u32, host: u32, parent: u64, area: *const [i32; 6], open: u32) -> $crate::Status;
            /// Worin ein Fenster eingehängt ist: `host`, `parent`, dessen Ecke auf dem Bildschirm und ob dort alles offen ist. Sonst lauter Nullen
            pub fn NyuQueryEmbedded(window: u32, info: *mut [u64; 5]) -> $crate::Status;
            /// Das eigene Fenster bekommt ab jetzt die Tasten. Ein eingehängtes nimmt sie seinem Gastgeber, der holt sie sich genauso zurück.
            pub fn NyuGiveKeys(window: u32) -> $crate::Status;
            /// Bittet ein fremdes Fenster um etwas, `what` und die Daten vereinbart `user32` mit sich selbst. Die Antwort kommt wie bei `NyuSendData`.
            pub fn NyuAskWindow(reply: *mut u64, window: u32, what: u64, data: *const u8, length: u32) -> $crate::Status;
            /// Holt ab, was dieser Thread bekommen hat. `info` ist Fenster, `first`, `second` und Länge.
            pub fn NyuTakeData(answer: *mut u64, info: *mut [u64; 4], buffer: *mut u8, length: u32) -> $crate::Status;
            /// Es zählt nur die erste Antwort. Schließen ohne Antwort heißt 0.
            pub fn NyuAnswerData(answer: u64, value: u64) -> $crate::Status;
            /// `PENDING`, solange es keine gibt
            pub fn NyuReadAnswer(reply: u64, value: *mut u64) -> $crate::Status;
            /// Thread und Prozess eines Fensters, das `NyuFindWindow` finden dürfte
            pub fn NyuQueryWindowOwner(window: u32, owner: *mut [u32; 2]) -> $crate::Status;
            /// Öffnet einen anderen Prozess desselben Programms, höchstens mit `PROCESS_QUERY_LIMITED`.
            pub fn NyuOpenProgram(process: *mut u64, access: u32, id: u32) -> $crate::Status;
            /// Deckkraft des ganzen Fensters bis 255. Wo der Inhalt die Farbe `key` hat, ist er ganz durchsichtig.
            pub fn NyuSetWindowOpacity(window: u32, alpha: u32, key: u32) -> $crate::Status;
            /// Der Benutzer zieht das Fenster ab jetzt mit der gedrückten linken Taste. `edges` wie beim Rand:
            /// 1 links, 2 rechts, 4 oben, 8 unten, 0 = verschieben.
            pub fn NyuDragWindow(window: u32, edges: u32) -> $crate::Status;
            /// Hintergrundbild des Schreibtischs, genau so viele echte Punkte wie der Bildschirm. Nur für das Programm im Vordergrund.
            pub fn NyuSetWallpaper(pixels: *const u32, width: u32, height: u32) -> $crate::Status;
            /// Wie groß alles erscheint, in Prozent, 0 = wie empfohlen. Nur für das Programm im Vordergrund.
            pub fn NyuSetScale(percent: u32) -> $crate::Status;
            /// Auflösung in echten Punkten, beides 0 = die von Haus aus, beides `MODE_FOLLOW` = folgt dem Bildschirm. `kind` siehe `MODE_KEEP`
            /// und `MODE_OUTPUT`. Nur für das Programm im Vordergrund, was es selbst mit `MODE_BRIEF` ausprobiert, nimmt es immer zurück.
            pub fn NyuSetMode(width: u32, height: u32, kind: u32) -> $crate::Status;
            /// Breite und Höhe jetzt, die von Haus aus, ob sich die Auflösung ändern lässt, die gewählte (0 = keine), dann siehe `mode_other`
            pub fn NyuQueryMode(state: *mut [u32; $crate::window::MODE_WORDS]) -> $crate::Status;
            /// Je Bildschirm links, oben, rechts, unten, dasselbe ohne Taskleiste, dann Breite und Höhe in echten Punkten.
            /// Der Hauptbildschirm steht vorn, nach dem letzten kommen Nullen.
            /// Liest eine Zeile der Konsole als UTF-8. `order`: So viele Bytes in `buffer` stehen schon in der Zeile, und je
            /// Steuerzeichen, das sie sofort zurückgeben soll, ein Bit. `result`: gelesene Bytes und 0, 1 (mit so einem Zeichen)
            /// oder 3 (dazu die Umschalttaste). `CANCELLED` bei Strg+C.
            pub fn NyuReadConsole(handle: u64, order: *const [u32; 2], buffer: *mut u8, length: u32, result: *mut [u32; 2]) -> $crate::Status;
            /// Stellt die Konsole für dieses Programm ein, siehe `console`. Mit seinem Ende gilt wieder das Übliche.
            /// `output` 0 für die Eingabe, 1 für die Ausgabe. `state`: Einstellung, Spalten, Zeilen, Schreibstelle (zwei), ob sie zu sehen ist
            pub fn NyuControlConsole(handle: u64, output: u32, mode: u32, state: *mut [u32; 6]) -> $crate::Status;
            /// Getippte Tasten einzeln, siehe `console::KEYS_…`, höchstens 256 auf einmal. `result`: wie viele es sind und wie viele danach noch
            /// warten. Auf das Handle der Eingabe kann man auch warten. `ACCESS_DENIED`: Die Eingabe gehört gerade nicht diesem Programm.
            pub fn NyuConsoleKeys(handle: u64, action: u32, records: *mut $crate::console::KeyRecord, count: u32, result: *mut [u32; 2]) -> $crate::Status;
            /// Benennt den Tab der Konsole. Das darf nur, wer dort gerade lesen dürfte.
            pub fn NyuSetConsoleTitle(title: *const $crate::Text) -> $crate::Status;
            /// Öffnet einen Tab der Konsole in diesem Ordner, mit den gewöhnlichen Rechten des Benutzers. Nur für das Programm im
            /// Vordergrund und den Schreibtisch.
            pub fn NyuOpenConsole(folder: *const $crate::Text) -> $crate::Status;
            /// Ab dem ersten Aufruf beendet Strg+C das Programm nicht mehr, es kümmert sich selbst darum. Wartet höchstens so
            /// viele Millisekunden, bis öfter gedrückt wurde, als in `count` steht, und schreibt die neue Zahl hinein.
            pub fn NyuWaitBreak(count: *mut u32, milliseconds: u32) -> $crate::Status;
            pub fn NyuQueryScreens(list: *mut [[i32; $crate::window::SCREEN_WORDS]; $crate::window::MOST_SCREENS]) -> $crate::Status;
            /// Färbt Symbole und Auswahl ein: 0 = aus, sonst `TINTED` und die Farbe. Nur für das Programm im Vordergrund.
            pub fn NyuSetTint(tint: u32) -> $crate::Status;
            /// `stream` 1 für TCP, 0 für UDP
            pub fn NyuCreateSocket(socket: *mut u64, kind: u32) -> $crate::Status;
            /// Aufträge siehe `net`. Will ein Programm zum ersten Mal nach außen, wartet der Aufruf auf die Antwort des Benutzers.
            pub fn NyuControlSocket(socket: u64, action: u32, address: *const $crate::net::SocketAddress, value: u32) -> $crate::Status;
            pub fn NyuAcceptSocket(listener: u64, socket: *mut u64, from: *mut $crate::net::SocketAddress) -> $crate::Status;
            /// Wartet nicht. Ist kein Platz, kommt `DEVICE_NOT_READY`. `to` nur bei UDP.
            pub fn NyuSendSocket(socket: u64, data: *const u8, length: u32, to: *const $crate::net::SocketAddress, sent: *mut u32)
                -> $crate::Status;
            /// `keep` 1 lässt die Daten liegen. Bei UDP kann `length` größer sein als der Puffer, dann fehlt der Rest.
            pub fn NyuReceiveSocket(socket: u64, data: *mut u8, room: u32, keep: u32, from: *mut $crate::net::SocketAddress,
                length: *mut u32) -> $crate::Status;
            pub fn NyuQuerySocket(socket: u64, info: *mut $crate::net::SocketInfo) -> $crate::Status;
            /// Wartet, bis einer in einem gewünschten Zustand ist.
            pub fn NyuPollSockets(entries: *mut $crate::net::SocketPoll, count: u32, timeout: *const i64) -> $crate::Status;
            /// Setzt das Ereignis, wenn etwas aus `mask` geschieht. `mask` 0 beendet es.
            pub fn NyuWatchSocket(socket: u64, event: u64, mask: u32) -> $crate::Status;
            /// Was geschehen ist und der Fehler der Verbindung. Setzt `event` zurück, wenn es nicht 0 ist.
            pub fn NyuReadSocketEvents(socket: u64, event: u64, happened: *mut [u32; 2]) -> $crate::Status;
            /// Beginnt einen Auftrag, siehe `net`. `SUCCESS`: gleich fertig, `count` Bytes. `PENDING`: Das Ergebnis kommt später.
            /// Bei einem Fehler gab es den Auftrag nie.
            pub fn NyuStartRequest(socket: u64, request: *const $crate::net::SocketRequest, count: *mut u32) -> $crate::Status;
            /// Bricht Aufträge ab, `overlapped` 0 = alle. Mit `own_thread` nur die dieses Threads. `NOT_FOUND`, wenn es keine gab.
            pub fn NyuCancelRequest(socket: u64, overlapped: u64, own_thread: u32) -> $crate::Status;
            /// Ergebnisse kommen ab jetzt an diesen Port. Das geht nur einmal. `port` 0 ändert nur `mode`.
            pub fn NyuBindSocket(socket: u64, port: u64, key: u64, mode: u32) -> $crate::Status;
            /// Wartet, bis in diesem OVERLAPPED nicht mehr `PENDING` steht.
            pub fn NyuWaitRequest(overlapped: *const u64, timeout: *const i64) -> $crate::Status;
            /// Nur `IOCTL_AFD_POLL`, siehe `afd`
            pub fn NtDeviceIoControlFile(file: u64, event: u64, routine: u64, context: u64, result: *mut [u64; 2], code: u32,
                input: *const u8, input_length: u32, output: *mut u8, output_length: u32) -> $crate::Status;
            /// Wie `NtRemoveIoCompletion`, endet aber mit `USER_APC`, sobald `event` gesetzt ist.
            pub fn NyuRemoveCompletion(port: u64, event: u64, key: *mut u64, value: *mut u64, result: *mut [u64; 2],
                timeout: *const i64) -> $crate::Status;
            pub fn NyuQueryNetwork(info: *mut $crate::net::NetworkInfo) -> $crate::Status;
            /// Alle Regeln als UTF-8-Text
            pub fn NyuQueryFirewall(buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            /// Ändert die Regel für ein Programm oder den Netzwerkverlauf, siehe `net`. Das dürfen nur die Einstellungen.
            pub fn NyuChangeFirewall(path: *const u16, units: u64, action: u32) -> $crate::Status;
            /// Die eigenen Regeln nach Port und Adresse. Auftrag und Antwort sind UTF-8-Text, siehe `kernel/src/firewall/filters.rs`. Das darf nur das Admin Center. Passt die
            /// Antwort nicht in den Puffer, steht in `needed`, wie lang sie ist.
            pub fn NyuOrderFirewall(order: *const u8, units: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            /// Zeitzone und Zeitabgleich
            pub fn NyuQueryClock(info: *mut $crate::clock::ClockInfo) -> $crate::Status;
            /// Siehe `clock`. Das dürfen nur die Einstellungen. `text` ist UTF-8.
            pub fn NyuChangeClock(action: u32, value: u64, text: *const u8, length: u64) -> $crate::Status;
            /// Hat ein Aussteller etwas auf diesem Weg zurückgezogen? `order` und die Antworten stehen in `zert::revoked`, eine für jedes Zertifikat außer
            /// dem letzten. `cached` nicht 0: nur, was schon bekannt ist, sonst dauert es ein paar Sekunden.
            pub fn NyuCheckRevoked(order: *const u8, length: u32, cached: u32, answers: *mut u8, room: u32) -> $crate::Status;
            /// Installiert oder entfernt ein Paket, siehe `package`. Wie es ausging, meldet der Kernel dem Benutzer selbst. `text` ist UTF-8.
            pub fn NyuChangePackage(action: u32, text: *const u8, length: u64) -> $crate::Status;
            /// Schaltet ein Gerät ein oder aus, siehe `device`. Das darf nur das Admin Center.
            pub fn NyuChangeDevice(key: u64, action: u32) -> $crate::Status;
            /// Welches Layout eine Tastatur hat, siehe `layout`. Das dürfen nur die Einstellungen.
            pub fn NyuChangeLayout(action: u32, board: u32, layout: u32) -> $crate::Status;
            /// Legt Tastenkürzel um, siehe `shortcut`. Das dürfen nur die Einstellungen, und nur im Vordergrund. `text` ist UTF-8.
            pub fn NyuChangeShortcut(action: u32, keys: u32, other: u32, text: *const u8, length: u64) -> $crate::Status;
            /// Meldet Tasten an, die der Thread auch hört, wenn er nicht vorn ist (`WM_HOTKEY`). `window` darf 0 sein, `keys` wie `shortcut::Keys::number`
            /// mit `HOTKEY_ONCE`, oder `HOTKEY_GONE` zum Abmelden. Tasten zum Schreiben allein gehen nicht, sonst läse damit jemand mit.
            /// Neuer Strom für Ton, siehe `sound`. `room`: so viele Paare darf er höchstens aufnehmen.
            pub fn NyuOpenSound(stream: *mut u64, room: u32) -> $crate::Status;
            /// Nimmt alle `count` Paare oder keines.
            pub fn NyuWriteSound(stream: u64, pairs: *const [i16; 2], count: u32) -> $crate::Status;
            /// `action` siehe `SOUND_RUN`. Mit 0 statt eines Stroms gilt es für den ganzen PC, das darf kein eingesperrtes Programm.
            pub fn NyuControlSound(stream: u64, action: u32, value: $crate::Full) -> $crate::Status;
            pub fn NyuQuerySound(stream: u64, state: *mut $crate::sound::SoundState) -> $crate::Status;
            /// Holt höchstens `count` Paare vom Mikrofon ab, `read` ist, wie viele es waren. Wartet nicht.
            pub fn NyuReadSound(stream: u64, pairs: *mut [i16; 2], count: u32, read: *mut u32) -> $crate::Status;
            /// Welche Programme ans Mikrofon dürfen, siehe `hearing`. Ändern dürfen es nur die Einstellungen. `buffer` ist bei `HEAR_LIST` der Platz für den
            /// Text und sonst der Pfad des Programms, beides in UTF-8. `needed` ist nur dort nötig.
            pub fn NyuMicrophone(action: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            /// Timer, Wecker und Stoppuhr des Benutzers, siehe `uhrwerk`. `order` ist ein Auftrag in UTF-8, mit `length` 0 kommt der Stand als Text nach
            /// `buffer`. In `result` steht dann, wie lang er ist, sonst die Kennung, um die es ging.
            pub fn NyuTimers(order: *const u8, length: u32, buffer: *mut u8, room: u32, result: *mut u32) -> $crate::Status;
            /// Verbindet mit einer Freigabe auf einem anderen Rechner oder trennt sie, siehe `share`. `letter` 0: ohne Laufwerk. Das kann einige
            /// Sekunden dauern.
            pub fn NyuChangeShare(action: u32, letter: u32, address: *const $crate::net::SocketAddress, text: *const u16, units: u64) -> $crate::Status;
            /// Die Verbindungen des Benutzers, je Zeile `Buchstabe|\\server\freigabe|Benutzername|Zustand|Netz|Adresse|verschlüsselt`, oder mit `server` dessen
            /// Freigaben, `Name|Art|Rechte|Bemerkung`. Rechte: `w` schreiben, `r` nur lesen, `-` kein Zutritt, leer unbekannt. Zeilen enden mit `\n`, `length` und `needed` zählen Bytes.
            pub fn NyuQueryShares(server: *const u16, units: u64, buffer: *mut u16, length: u32, needed: *mut u32) -> $crate::Status;
            pub fn NyuHotKey(window: u32, number: u32, keys: u32) -> $crate::Status;
            /// Woran eine unserer Bibliotheken gescheitert ist, gleich bevor sie das Programm beendet. Steht dann im Ereignisprotokoll. `text` ist UTF-8.
            pub fn NyuLastWords(text: *const u8, length: u64, place: u64) -> $crate::Status;
            /// Aufträge des Virenschutzes, siehe `shield`. Das darf nur der Dienst, den der Kernel selbst gestartet hat.
            pub fn NyuShieldWork(action: u32, number: u64, offset: u64, buffer: *mut u8, length: u64, result: *mut [u64; 2]) -> $crate::Status;
            /// Stand, Funde und Quarantäne als UTF-8-Text, siehe `shield`
            pub fn NyuQueryShield(buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            /// Siehe `shield`. Das dürfen nur die Einstellungen. `text` ist UTF-8.
            pub fn NyuChangeShield(action: u32, value: u64, text: *const u8, length: u64) -> $crate::Status;
            /// Alle Konten als UTF-8-Text, siehe `account`
            pub fn NyuQueryAccounts(buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            /// Siehe `account`. Das dürfen nur die Einstellungen. `text` ist UTF-8.
            pub fn NyuChangeAccount(action: u32, id: u32, text: *const u8, length: u64) -> $crate::Status;
            /// Setzt das Bild eines Kontos, `FACE_PIXELS` Punkte als 0xRRGGBB. Null entfernt es, dann steht dort der Anfangsbuchstabe.
            /// Das dürfen nur die Einstellungen, und bei einem fremden Konto bestätigt es vorher ein Administrator.
            pub fn NyuSetFace(id: u32, pixels: *const u32) -> $crate::Status;
            /// Liest es, auch das nur für die Einstellungen. `OBJECT_NAME_NOT_FOUND`: Das Konto hat keins.
            pub fn NyuQueryFace(id: u32, pixels: *mut u32) -> $crate::Status;
            /// Schlüssel, mit denen `CryptProtectData` und `CryptProtectMemory` arbeiten, 32 Bytes. `which` ist `account::GUARD_…`. Jedes Konto
            /// hat seinen eigenen, jeder Container noch einmal einen anderen. `ACCESS_DENIED`: Das Programm hat seine Rechte abgegeben.
            /// `NO_SUCH_LOGON_SESSION`: Das Konto hat sich seit dem Start nicht angemeldet, sein Schlüssel ist also noch verschlossen.
            pub fn NyuQueryGuard(which: u32, key: *mut u8) -> $crate::Status;
            /// Wie Sperrbild und Anmelden aussehen. `pixels` ist ein eigenes Bild in der Größe des Bildschirms oder null.
            pub fn NyuSetLockLook(look: *const $crate::lock::LockLook, pixels: *const u32, width: u32, height: u32) -> $crate::Status;
            /// Sperren, abmelden, ausschalten oder neu starten, siehe `lock::END_…`. Kommt sofort zurück.
            pub fn NyuEndSession(kind: u32) -> $crate::Status;
            /// Schreibt ins Ereignisprotokoll, siehe `event`.
            pub fn NyuWriteEvent(head: *const $crate::event::EventHead, text: *const u8, data: *const u8) -> $crate::Status;
            /// Alle Einträge eines Protokolls mit einer Nummer über `after`. Die über Sicherheit bekommen nur Administratoren, und wer
            /// keiner ist, sieht von anderen Benutzern nichts.
            pub fn NyuQueryEvents(channel: u32, after: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            /// Leert ein Protokoll. Das dürfen nur Administratoren, und es steht danach darin.
            pub fn NyuClearEvents(channel: u32) -> $crate::Status;
            /// Kleine Einstellungen des Schreibtischs, siehe `option`. Das darf nur das Programm vorn.
            pub fn NyuSetOption(option: u32, value: u32) -> $crate::Status;
            /// Symbole im Infobereich neben der Uhr, siehe `notify::TRAY_…`
            pub fn NyuTray(action: u32, window: u32, id: u32, message: u32, flags: u32, pixels: *const u32, tip: *const $crate::Text, place: *mut i32) -> $crate::Status;
            /// Mitteilungen von Programmen, siehe `notify`
            pub fn NyuNotify(action: u32, window: u32, value: u32, id: u32, title: *const $crate::Text, text: *const $crate::Text) -> $crate::Status;
            /// Hält Bildschirm oder PC für diesen Thread wach, siehe `energy::ES_…`. `previous`: was bisher galt
            pub fn NtSetThreadExecutionState(flags: u32, previous: *mut u32) -> $crate::Status;
            /// `id` ist CLIENT_ID, also Prozess und Thread. Ein anderes Programm lässt sich ansehen, und wenn es demselben Benutzer
            /// gehört, auch beenden, anhalten und bremsen. An Speicher und Handles kommt so niemand.
            pub fn NtOpenProcess(process: *mut u64, access: u32, attributes: *const $crate::Attributes, id: *const [u64; 2])
                -> $crate::Status;
            pub fn NtSuspendProcess(process: u64) -> $crate::Status;
            pub fn NtResumeProcess(process: u64) -> $crate::Status;
            /// `system::PROCESS_PRIORITY_CLASS` und `PROCESS_AFFINITY_MASK`
            pub fn NtSetInformationProcess(process: u64, class: u32, buffer: *const u8, length: u32) -> $crate::Status;
            /// Das Fenster nimmt Dateien, die der Benutzer aus einem anderen Programm herüberzieht, oder nicht mehr.
            pub fn NyuAcceptFiles(window: u32, on: u32) -> $crate::Status;
            /// Worüber die Maus steht, solange der Aufrufer sie festhält: `DROP_*`
            pub fn NyuQueryDrop(over: *mut u32) -> $crate::Status;
            /// Schickt eine Dateiliste (DROPFILES) dorthin, wo der Benutzer sie gerade losgelassen hat. Das geht je Loslassen
            /// einmal. `allowed`: 1 kopieren, 2 verschieben. Die Antwort kommt wie bei `NyuSendData`.
            pub fn NyuDropFiles(reply: *mut u64, data: *const u8, length: u32, allowed: u32) -> $crate::Status;
            pub fn NtCreateNamedPipeFile(file: *mut u64, access: u32, attributes: *const $crate::Attributes,
                result: *mut [u64; 2], share: u32, disposition: u32, options: u32, messages: u32, read_messages: u32,
                hasty: u32, limit: u32, inbound: u32, outbound: u32, timeout: *const i64) -> $crate::Status;
            pub fn NtFsControlFile(file: u64, event: u64, routine: u64, context: u64, result: *mut [u64; 2], code: u32,
                input: *const u8, input_length: u32, output: *mut u8, output_length: u32) -> $crate::Status;
            /// Pipe ohne Namen. `attributes` ist 0 oder OBJ_INHERIT.
            pub fn NyuCreatePipe(read: *mut u64, write: *mut u64, attributes: u32, size: u32) -> $crate::Status;
            /// `at_once`: nicht warten. `offset` und `length` dürfen hinter das Ende der Datei zeigen. Ereignis und Rückruf gibt es nicht.
            pub fn NtLockFile(file: u64, event: u64, routine: u64, context: u64, result: *mut [u64; 2], offset: *const u64, length: *const u64,
                key: u32, at_once: u8, exclusive: u8) -> $crate::Status;
            pub fn NtUnlockFile(file: u64, result: *mut [u64; 2], offset: *const u64, length: *const u64, key: u32) -> $crate::Status;
            pub fn NtFlushBuffersFile(file: u64, result: *mut [u64; 2]) -> $crate::Status;
            pub fn NtQuerySecurityObject(object: u64, parts: u32, buffer: *mut u8, length: u32,
                needed: *mut u32) -> $crate::Status;
            pub fn NtSetSecurityObject(object: u64, parts: u32, descriptor: *const u8) -> $crate::Status;
            /// Dürfte dieses Token das? Ob, steht in `result`, was genau, in `granted`. `privileges` ist ein PRIVILEGE_SET und bleibt leer.
            pub fn NtAccessCheck(descriptor: *const u8, token: u64, access: u32, mapping: *const [u32; 4], privileges: *mut u8, length: *mut u32,
                granted: *mut u32, result: *mut $crate::Status) -> $crate::Status;
            /// Hält an, bevor er wieder ins Programm zurückkehrt. Zählt mit, höchstens 127 Mal.
            pub fn NtSuspendThread(thread: u64, previous: *mut u32) -> $crate::Status;
            pub fn NtResumeThread(thread: u64, previous: *mut u32) -> $crate::Status;
            pub fn NtCreateMutant(handle: *mut u64, access: u32, attributes: *const $crate::Attributes, owned: u8)
                -> $crate::Status;
            pub fn NtCreateJobObject(handle: *mut u64, access: u32, attributes: *const $crate::Attributes) -> $crate::Status;
            pub fn NtOpenJobObject(handle: *mut u64, access: u32, attributes: *const $crate::Attributes) -> $crate::Status;
            pub fn NtAssignProcessToJobObject(job: u64, process: u64) -> $crate::Status;
            pub fn NtTerminateJobObject(job: u64, status: $crate::Status) -> $crate::Status;
            pub fn NtIsProcessInJob(process: u64, job: u64) -> $crate::Status;
            pub fn NtQueryInformationJobObject(job: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            pub fn NtSetInformationJobObject(job: u64, class: u32, buffer: *const u8, length: u32) -> $crate::Status;
            pub fn NtReleaseMutant(mutant: u64, previous: *mut i32) -> $crate::Status;
            pub fn NtOpenEvent(handle: *mut u64, access: u32, attributes: *const $crate::Attributes) -> $crate::Status;
            /// Ordner für Namen von Objekten, unter `SHARED_NAMES`. Es gibt ihn, solange jemand ein Handle hat.
            pub fn NtCreateDirectoryObject(handle: *mut u64, access: u32, attributes: *const $crate::Attributes) -> $crate::Status;
            pub fn NtOpenDirectoryObject(handle: *mut u64, access: u32, attributes: *const $crate::Attributes) -> $crate::Status;
            /// Je Eintrag Name und Art als UNICODE_STRING, dahinter ein leerer und dann die Texte. `context` zählt mit.
            pub fn NtQueryDirectoryObject(folder: u64, buffer: *mut u8, length: u32, single: u8, restart: u8, context: *mut u32, needed: *mut u32) -> $crate::Status;
            /// Ein Name, hinter dem nur ein Text steckt. Der Kernel folgt ihm nirgends.
            pub fn NtCreateSymbolicLinkObject(handle: *mut u64, access: u32, attributes: *const $crate::Attributes, target: *const $crate::Text) -> $crate::Status;
            pub fn NtOpenSymbolicLinkObject(handle: *mut u64, access: u32, attributes: *const $crate::Attributes) -> $crate::Status;
            pub fn NtQuerySymbolicLinkObject(link: u64, target: *mut $crate::Text, needed: *mut u32) -> $crate::Status;
            /// Den Stand eines Objekts, ohne zu warten. Nur Klasse 0: Art und Stand, Stand und Grenze, Stand und zwei Schalter, Restzeit und Schalter
            pub fn NtQueryEvent(event: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            pub fn NtQuerySemaphore(semaphore: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            pub fn NtQueryMutant(mutant: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            pub fn NtQueryTimer(timer: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            /// `kind`: 0 bleibt abgelaufen, bis ihn jemand neu stellt, 1 weckt genau einen.
            pub fn NtCreateTimer(handle: *mut u64, access: u32, attributes: *const $crate::Attributes, kind: u32) -> $crate::Status;
            pub fn NtOpenTimer(handle: *mut u64, access: u32, attributes: *const $crate::Attributes) -> $crate::Status;
            /// Rückrufe (`routine`) gibt es nicht. `period` in Millisekunden, 0 = nur einmal. `previous`: Er war gerade abgelaufen.
            pub fn NtSetTimer(timer: u64, due: *const i64, routine: u64, context: u64, resume: u8, period: i32, previous: *mut u8) -> $crate::Status;
            pub fn NtCancelTimer(timer: u64, state: *mut u8) -> $crate::Status;
            /// `id`: Prozess und Thread, der Prozess darf 0 sein.
            pub fn NtOpenThread(thread: *mut u64, access: u32, attributes: *const $crate::Attributes, id: *const [u64; 2]) -> $crate::Status;
            pub fn NtOpenSemaphore(handle: *mut u64, access: u32, attributes: *const $crate::Attributes)
                -> $crate::Status;
            pub fn NtOpenMutant(handle: *mut u64, access: u32, attributes: *const $crate::Attributes) -> $crate::Status;
            pub fn NtQuerySystemInformation(class: u32, buffer: *mut u8, length: u32, needed: *mut u32)
                -> $crate::Status;
            pub fn NtCreateSection(section: *mut u64, access: u32, attributes: *const $crate::Attributes,
                size: *const u64, protection: u32, kind: u32, file: u64) -> $crate::Status;
            pub fn NtOpenSection(section: *mut u64, access: u32, attributes: *const $crate::Attributes)
                -> $crate::Status;
            pub fn NtMapViewOfSection(section: u64, process: u64, base: *mut u64, zero_bits: u64, commit: u64,
                offset: *mut u64, size: *mut u64, inherit: u32, kind: u32, protection: u32) -> $crate::Status;
            pub fn NtMapViewOfSectionEx(section: u64, process: u64, base: *mut u64, offset: *mut u64, size: *mut u64, kind: u32,
                protection: u32, wishes: *const $crate::Wish, count: u32) -> $crate::Status;
            /// Nur Klasse 0: Adresse (immer 0), Art als `SEC_…`, Größe
            pub fn NtQuerySection(section: u64, class: u32, target: *mut [u64; 3], length: u64, needed: *mut u64) -> $crate::Status;
            pub fn NtUnmapViewOfSection(process: u64, address: u64) -> $crate::Status;
            pub fn NtFlushVirtualMemory(process: u64, base: *mut u64, size: *mut u64, result: *mut [u64; 2])
                -> $crate::Status;
            /// `parameters` ist RTL_USER_PROCESS_PARAMETERS, `list` PS_ATTRIBUTE_LIST.
            pub fn NtCreateUserProcess(process: *mut u64, thread: *mut u64, process_access: u32,
                thread_access: u32, process_attributes: *const $crate::Attributes,
                thread_attributes: *const $crate::Attributes, process_flags: u32, thread_flags: u32,
                parameters: *const u8, information: *mut u8, list: *const u64) -> $crate::Status;
            pub fn NtSetInformationObject(handle: u64, class: u32, buffer: *const u8, length: u32) -> $crate::Status;
            pub fn NtQueryObject(handle: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32)
                -> $crate::Status;
            /// Die KI-Agenten des Aufrufers und was sie dürfen. Der Text ist UTF-8, siehe `netz::agent::read_shown`.
            pub fn NyuQueryAgents(buffer: *mut u8, length: u32, needed: *mut u32) -> $crate::Status;
            /// `action` ist `agent::AGENT_*`. Nur für die Einstellungen und den Dateimanager
            pub fn NyuChangeAgent(action: u32, number: u32, text: *const u8, length: u32) -> $crate::Status;
        }
    };
}

#[cfg(not(target_arch = "x86"))]
#[macro_export]
macro_rules! declare_calls {
    ([$($from:tt)*] $($calls:tt)*) => {
        $($from)*
        extern "win64" {
            $($calls)*
        }
    };
}
/// Mit 32 Bit wird aus jedem Aufruf eine Funktion, die alle Parameter auf 64 Bit bringt. In den Kernel führt `nyu_gate` aus `base`.
#[cfg(target_arch = "x86")]
#[macro_export]
macro_rules! declare_calls {
    ([$($from:tt)*] $($(#[$about:meta])* pub fn $name:ident($($argument:ident: $kind:ty),* $(,)?) -> $answer:ty;)*) => {
        extern "C" {
            fn nyu_gate(number: u32, arguments: *const [u64; 16]) -> $crate::Status;
        }
        $($(#[$about])*
        #[inline(never)]
        #[allow(clippy::too_many_arguments)]
        pub unsafe fn $name($($argument: $kind),*) -> $answer {
            let mut arguments = [0u64; 16];
            let given = [$($crate::Widen::widen($argument)),*];
            arguments[..given.len()].copy_from_slice(&given);
            nyu_gate($crate::number::$name as u32, &arguments)
        })*
    };
}
/// Ein Parameter mit 64 Bit, so wie ihn der Kernel erwartet
#[cfg(target_arch = "x86")]
pub trait Widen {
    fn widen(self) -> u64;
}
#[cfg(target_arch = "x86")]
macro_rules! widen {
    ($($kind:ty)*) => { $(impl Widen for $kind {
        fn widen(self) -> u64 {
            self as u64
        }
    })* };
}
#[cfg(target_arch = "x86")]
widen!(u8 u16 u32 u64 usize i32 crate::ThreadEntry);
#[cfg(target_arch = "x86")]
impl Widen for crate::Status {
    fn widen(self) -> u64 {
        self.0.into()
    }
}
#[cfg(target_arch = "x86")]
impl<T> Widen for *const T {
    fn widen(self) -> u64 {
        self as usize as u64
    }
}
#[cfg(target_arch = "x86")]
impl<T> Widen for *mut T {
    fn widen(self) -> u64 {
        self as usize as u64
    }
}

/// Erzeugt den Code der Aufrufe: Nummer nach eax, dann in den Kernel.
/// Jedes Byte steht so da wie bei Windows: Die Sandbox von Chrome und Firefox vergleicht sie, bevor sie sich davorsetzt.
/// Danach überschreibt sie 16 Bytes, so viel Platz hat deshalb jeder Aufruf.
#[macro_export]
macro_rules! call_stubs {
    ($($number:literal $name:ident;)*) => {
        core::arch::global_asm!($(
            ".balign 16, 0x90",
            concat!(".globl ", stringify!($name)),
            concat!(stringify!($name), ":"),
            ".byte 0x4c, 0x8b, 0xd1", // mov r10, rcx
            concat!("mov eax, ", $number),
            "syscall",
            "ret",
        )*
            ".balign 16, 0x90",
        );
    };
}

/// UNICODE_STRING, so wie der Kernel ihn liest. Bei 32-Bit-Programmen ist das nicht der aus ihrem eigenen Aufbau, siehe `NativeText`.
#[repr(C)]
pub struct Text {
    pub length: u16,
    pub capacity: u16,
    #[cfg(target_arch = "x86")]
    _fill: u32,
    pub start: Far<u16>,
}
impl Text {
    pub fn new(text: &[u16]) -> Self {
        let length = size_of_val(text) as u16;
        Text {
            length,
            capacity: length,
            #[cfg(target_arch = "x86")]
            _fill: 0,
            start: far(text.as_ptr()),
        }
    }
}
/// Ein Zeiger, der auch bei 32-Bit-Programmen acht Bytes hat
#[cfg(not(target_arch = "x86"))]
pub type Far<T> = *const T;
#[cfg(target_arch = "x86")]
#[repr(transparent)]
pub struct Far<T>(u64, core::marker::PhantomData<*const T>);
#[cfg(not(target_arch = "x86"))]
pub const fn far<T>(place: *const T) -> Far<T> {
    place
}
#[cfg(target_arch = "x86")]
pub fn far<T>(place: *const T) -> Far<T> {
    Far(place as usize as u64, core::marker::PhantomData)
}
/// UNICODE_STRING und ANSI_STRING im Aufbau des Programms
#[repr(C)]
pub struct NativeText {
    pub length: u16,
    pub capacity: u16,
    pub start: *const u16,
}
impl NativeText {
    pub fn new(text: &[u16]) -> Self {
        let length = size_of_val(text) as u16;
        NativeText { length, capacity: length, start: text.as_ptr() }
    }
}
/// OBJECT_ATTRIBUTES, auch mit 32 Bit so, wie der Kernel es liest
#[repr(C, align(8))]
pub struct Attributes {
    length: u32,
    #[cfg(target_arch = "x86")]
    _fill: u32,
    root: u64,
    name: Far<Text>,
    pub flags: u32,
    #[cfg(target_arch = "x86")]
    _more: u32,
    /// Rechte für neue Objekte, SECURITY_DESCRIPTOR oder 0
    pub security: u64,
    /// SECURITY_QUALITY_OF_SERVICE: Größe, Stufe beim Vertreten, zwei Schalter
    pub quality: u64,
}
impl Attributes {
    pub fn new(name: *const Text) -> Self {
        Attributes {
            length: 48,
            #[cfg(target_arch = "x86")]
            _fill: 0,
            root: 0,
            name: far(name),
            flags: OBJ_CASE_INSENSITIVE,
            #[cfg(target_arch = "x86")]
            _more: 0,
            security: 0,
            quality: 0,
        }
    }
    /// Der Ordner, ab dem der Name zählt
    pub fn set_root(&mut self, root: u64) {
        self.root = root;
    }
    /// Ohne Namen, nur mit der Angabe, ob gestartete Programme das Handle mitbekommen
    pub fn unnamed(inherit: bool) -> Self {
        Attributes { flags: if inherit { crate::OBJ_INHERIT } else { 0 }, ..Self::new(core::ptr::null()) }
    }
}
