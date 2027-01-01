// SPDX-License-Identifier: GPL-2.0-or-later
//! Was es bei uns noch nicht gibt. Programme brauchen die Namen zum Starten und bekommen eine
//! ehrliche Absage, statt dass etwas so tut, als ob.
use crate::*;

macro_rules! missing {
    ($($result:ty = $value:expr, $error:expr => $($name:ident($words:literal))*;)*) => { $($(
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> $result {
            fail($error);
            $value
        }
    )*)* };
}
const NOT_READY: u32 = 21; // Laufwerk oder Anschluss ist nicht da
missing! {
    // Was im Heap eines Programms liegt, zählt niemand mit.
    i32 = 0, ERROR_NOT_SUPPORTED => Heap32ListFirst(2) Heap32ListNext(2) Heap32First(3) Heap32Next(1);
    // Abgestürzte Programme neu starten
    u32 = 0x8000_4005, ERROR_NOT_SUPPORTED => RegisterApplicationRestart(2) UnregisterApplicationRestart(0);
    u32 = 0x8007_0490, ERROR_NOT_SUPPORTED => GetApplicationRestartSettings(4);
    u32 = 0x8000_4001, ERROR_NOT_SUPPORTED => WerRegisterRuntimeExceptionModule(2) WerUnregisterRuntimeExceptionModule(2);
    // Eigenschaften eines Threads oder Programms wie Stromsparen, und Aufräumen im Heap
    i32 = 0, ERROR_NOT_SUPPORTED => SetThreadInformation(4) GetThreadInformation(4) SetProcessInformation(4) GetProcessInformation(4);
    // Schattenstapel nutzen wir nicht. Daten ausführen darf ohnehin kein Programm, das lässt sich nicht ändern.
    i32 = 0, 0 => IsUserCetAvailableInEnvironment(1);
    i32 = 0, ERROR_NOT_SUPPORTED => SetProcessDEPPolicy(1);
    u64 = 0, ERROR_NOT_SUPPORTED => HeapCompact(2);
    // Es gibt nur eine Konsole, und an die ist jeder angeschlossen, der sie haben darf.
    i32 = 0, 6 => AttachConsole(1);
    i32 = 0, 5 => AllocConsole(0);
    // Der Kernel meldet nicht, wenn der Speicher knapp wird.
    i32 = 0, ERROR_NOT_SUPPORTED => QueryMemoryResourceNotification(2) K32QueryWorkingSet(3);
    u64 = 0, ERROR_NOT_SUPPORTED => CreateMemoryResourceNotification(1);
    // Zeichen gleichmachen, die dasselbe bedeuten
    i32 = 0, ERROR_NOT_SUPPORTED => FoldStringW(5);
    // Den Rechner wach halten
    u64 = INVALID_HANDLE, ERROR_NOT_SUPPORTED => PowerCreateRequest(1);
    i32 = 0, 6 => PowerSetRequest(2) PowerClearRequest(2);
    // Register eines 32-Bit-Threads, aus einem 64-Bit-Programm heraus
    i32 = 0, ERROR_NOT_SUPPORTED => Wow64GetThreadContext(2) Wow64SetThreadContext(2);
    // Aufträge ohne `Overlapped` bricht nichts ab, das meldet Windows genauso, wenn es keinen gibt.
    i32 = 0, 1168 => CancelSynchronousIo(1);
    // Speicher vergessen, ohne ihn zurückzugeben. Der Fehler ist auch das Ergebnis.
    u32 = ERROR_NOT_SUPPORTED, ERROR_NOT_SUPPORTED => DiscardVirtualMemory(2) OfferVirtualMemory(3) ReclaimVirtualMemory(2);
    // Fremde Programme überwachen und anhalten, wie es ein Debugger tut. Browser brauchen das nur für Berichte über Abstürze.
    i32 = 0, ERROR_NOT_SUPPORTED => DebugActiveProcess(1) DebugActiveProcessStop(1) WaitForDebugEvent(2) ContinueDebugEvent(3);
    // Briefkästen, an die jeder kurze Nachrichten schicken kann
    u64 = INVALID_HANDLE, ERROR_NOT_SUPPORTED => CreateMailslotW(4);
    // Ereignisse zu Dateien im Fadenvorrat. Programme für .NET warten dann selbst.
    // Serielle Anschlüsse
    i32 = 0, NOT_READY => GetCommProperties(2) GetCommState(2) SetCommState(2) SetCommTimeouts(2) GetCommTimeouts(2) SetCommBreak(1) ClearCommBreak(1)
        TransmitCommChar(2) ClearCommError(3) PurgeComm(2) SetCommMask(2) WaitCommEvent(3) GetCommModemStatus(2) EscapeCommFunction(2);
    // Bandlaufwerke gibt es nicht, also ist auch kein Handle eines. Der Fehler ist auch das Ergebnis.
    u32 = 6, 6 => CreateTapePartition(4) EraseTape(3) GetTapeParameters(4) GetTapePosition(5) GetTapeStatus(1) PrepareTape(3) SetTapeParameters(3)
        SetTapePosition(6) WriteTapemark(4);
    // Kennt FAT32 nicht.
    i32 = 0, ERROR_NOT_SUPPORTED => CreateHardLinkA(3) CreateHardLinkW(3) CreateSymbolicLinkA(3) CreateSymbolicLinkW(3)
        FindNextStreamW(2);
    u64 = INVALID_HANDLE, ERROR_INVALID_PARAMETER => FindFirstStreamW(4);
}
/// Aus dem Store ist nichts installiert.
#[bridge::export]
pub unsafe extern "system" fn GetPackagesByPackageFamily(family: *const u16, count: *mut u32, _names: *mut *mut u16, length: *mut u32, _buffer: *mut u16) -> u32 {
    if family.is_null() || count.is_null() || length.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    count.write(0);
    length.write(0);
    0
}
/// Wer gerade gewartet hat, bekommt bei uns nie kurz Vorrang. „Aus“ stimmt also immer, einschalten geht nicht.
#[bridge::export]
pub unsafe extern "system" fn GetThreadPriorityBoost(_thread: u64, is_off: *mut i32) -> i32 {
    if is_off.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    is_off.write(1);
    1
}
#[bridge::export]
pub extern "system" fn SetThreadPriorityBoost(_thread: u64, off: i32) -> i32 {
    if off != 0 { 1 } else { fail(ERROR_NOT_SUPPORTED) }
}
#[bridge::export]
pub unsafe extern "system" fn GetProcessPriorityBoost(_process: u64, is_off: *mut i32) -> i32 {
    GetThreadPriorityBoost(0, is_off)
}
#[bridge::export]
pub extern "system" fn SetProcessPriorityBoost(_process: u64, off: i32) -> i32 {
    SetThreadPriorityBoost(0, off)
}
/// Berichte über Abstürze gehen nirgendwohin. Programme fragen aber ab, was sie dafür eingestellt haben.
static REPORTS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[bridge::export]
pub extern "system" fn WerSetFlags(flags: u32) -> u32 {
    REPORTS.store(flags, core::sync::atomic::Ordering::Relaxed);
    0
}
#[bridge::export]
pub unsafe extern "system" fn WerGetFlags(_process: u64, flags: *mut u32) -> u32 {
    if flags.is_null() {
        return 0x8007_0057; // E_INVALIDARG
    }
    flags.write(REPORTS.load(core::sync::atomic::Ordering::Relaxed));
    0
}

// ---- Was es nicht gibt, was aber viele zum Starten verlangen ----
missing! {
    // Zellen des Konsolenfensters einzeln lesen und schreiben, Tasten einzeln holen. Unsere Konsole kennt nur Text und Steuerfolgen.
    i32 = 0, ERROR_NOT_SUPPORTED => FillConsoleOutputAttribute(5) FillConsoleOutputCharacterA(5) FillConsoleOutputCharacterW(5)
        FlushConsoleInputBuffer(1) FreeConsole(0) GetConsoleCursorInfo(2) GetConsoleScreenBufferInfoEx(2) GetCurrentConsoleFont(3)
        GetCurrentConsoleFontEx(3) GetNumberOfConsoleInputEvents(2) PeekConsoleInputA(4) PeekConsoleInputW(4) ReadConsoleInputA(4)
        ReadConsoleInputW(4) ReadConsoleInputExA(5) ReadConsoleInputExW(5) ReadConsoleOutputAttribute(5) ReadConsoleOutputCharacterA(5)
        ReadConsoleOutputCharacterW(5) ReadConsoleOutputA(5) ReadConsoleOutputW(5) ScrollConsoleScreenBufferA(5) ScrollConsoleScreenBufferW(5)
        SetConsoleActiveScreenBuffer(1) SetConsoleScreenBufferInfoEx(2) SetConsoleScreenBufferSize(2) SetCurrentConsoleFontEx(3)
        SetConsoleCursorInfo(2) SetConsoleWindowInfo(3) WriteConsoleInputA(4) WriteConsoleInputW(4) WriteConsoleOutputA(5)
        WriteConsoleOutputW(5) WriteConsoleOutputAttribute(5) WriteConsoleOutputCharacterA(5) WriteConsoleOutputCharacterW(5) CloseConsoleHandle(1);
    u32 = 0, ERROR_NOT_SUPPORTED => GetConsoleFontSize(2) GetLargestConsoleWindowSize(1) GetConsoleOriginalTitleA(2) GetConsoleOriginalTitleW(2)
        GetConsoleTitleA(2) GetConsoleTitleW(2) GetConsoleProcessList(2);
    u64 = INVALID_HANDLE, ERROR_NOT_SUPPORTED => CreateConsoleScreenBuffer(5) GetConsoleInputWaitHandle(0) DuplicateConsoleHandle(4) CreateMailslotA(4);
    i32 = 0, ERROR_NOT_SUPPORTED => GetMailslotInfo(5) SetMailslotInfo(2);
    // Fremde Programme steuern wie ein Debugger
    i32 = 0, ERROR_NOT_SUPPORTED => DebugBreakProcess(1) DebugSetProcessKillOnExit(1);
    // Programme und Ordner an andere Namen hängen
    i32 = 0, ERROR_NOT_SUPPORTED => DefineDosDeviceA(3) DefineDosDeviceW(3) DeleteVolumeMountPointA(1) DeleteVolumeMountPointW(1)
        SetVolumeMountPointA(2) SetVolumeMountPointW(2);
    i32 = 0, ERROR_NOT_SUPPORTED => GetFileMUIInfo(4);
    // Verteilte Puffer, Innenleben von Heap und Prozessor
    i32 = 0, ERROR_NOT_SUPPORTED => ReadFileScatter(5) WriteFileGather(5) HeapSummary(3) QueryIdleProcessorCycleTime(2)
        QueryIdleProcessorCycleTimeEx(3);
    // Serielle Anschlüsse
    i32 = 0, NOT_READY => SetupComm(3) GetDefaultCommConfigA(3) GetDefaultCommConfigW(3);
    // Von einem anderen Rechner kommt niemand, und bei Verbindungen von hier meldet das auch Windows so.
    i32 = 0, 229 => GetNamedPipeClientComputerNameA(3) GetNamedPipeClientComputerNameW(3);
}
/// Ein eigenes Fenster hat die Konsole nicht, sie ist ein Tab.
#[bridge::export]
pub extern "system" fn GetConsoleWindow() -> u64 {
    0
}
