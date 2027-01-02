// SPDX-License-Identifier: GPL-2.0-or-later
//! NT-Konstanten, die Kernel und Programme gemeinsam nutzen. Werte aus der öffentlichen
//! Microsoft-Dokumentation (MS-ERREF, Windows SDK).
#![no_std]
mod letters;
pub use letters::upper;
pub mod hearing;
pub mod afd;
pub mod account;
pub mod agent;
pub mod device;
pub mod layout;
pub mod notify;
pub mod option;
pub mod registry;
pub mod space;
pub mod shield;
pub mod shortcut;
pub mod share;
pub mod sound;
pub mod sounds;
pub mod energy;
pub mod event;
pub mod lock;
pub mod job;
pub mod clock;
pub mod net;
pub mod package;
pub mod pipe;
mod calls;
pub mod window;
pub mod keyboard;
pub mod sun;
pub mod zone;
pub mod system;
pub use calls::{far, Attributes, Far, NativeText, Text};
#[cfg(target_arch = "x86")]
pub use calls::Widen;

/// Was bei Windows so breit ist wie ein Zeiger, also auch Handles. Der Kernel selbst rechnet immer mit 64 Bit.
#[cfg(not(target_arch = "x86"))]
pub type Word = u64;
#[cfg(target_arch = "x86")]
pub type Word = u32;
/// Dasselbe mit Vorzeichen, etwa die Antwort einer Fensterfunktion
#[cfg(not(target_arch = "x86"))]
pub type SignedWord = i64;
#[cfg(target_arch = "x86")]
pub type SignedWord = i32;
/// In Signaturen, die `bridge` übersetzt: hat auch bei 32-Bit-Programmen 64 Bit, etwa eine Dateigröße.
pub type Full = u64;
/// MEM_EXTENDED_PARAMETER: Art und Wert, immer 16 Byte
pub type Wish = [u64; 2];
/// Hands the list to `work` the way the kernel reads it. In 32-bit programs the limits behind it are shorter.
///
/// # Safety
/// `list` holds `count` entries.
#[cfg(target_arch = "x86")]
pub unsafe fn wishing(list: *const Wish, count: u32, work: impl FnOnce(*const Wish) -> Status) -> Status {
    let (mut reach, mut own) = ([0u64; 3], [[0u64; 2]; 2]);
    if list.is_null() || count as usize > own.len() {
        return work(list);
    }
    for i in 0..count as usize {
        own[i] = list.add(i).read_unaligned();
        // Anything may stand behind a short value.
        own[i][1] &= u64::from(u32::MAX);
        if own[i][0] == 1 {
            let given = own[i][1] as usize as *const [u32; 3];
            if given.is_null() {
                return Status::ACCESS_VIOLATION;
            }
            reach = given.read_unaligned().map(u64::from);
            // No 32-bit program reaches the last 64 KiB. The kernel could not tell, it sees only long addresses.
            if reach[0].max(reach[1]) >= 0xffff_0000 {
                return Status::INVALID_PARAMETER;
            }
            own[i][1] = reach.as_ptr() as usize as u64;
        }
    }
    core::hint::black_box(&reach);
    work(own.as_ptr())
}
/// # Safety
/// None needed, it is only the same as with 32 bits.
#[cfg(not(target_arch = "x86"))]
pub unsafe fn wishing(list: *const Wish, _count: u32, work: impl FnOnce(*const Wish) -> Status) -> Status {
    work(list)
}
pub type FullSigned = i64;
/// Einstieg eines Threads
#[cfg(any(windows, not(target_arch = "x86_64")))]
pub type ThreadEntry = extern "system" fn(Word) -> !;
/// Dieselbe Aufrufart, ohne Windows als Ziel heißt sie aber anders.
/// Auf anderen Prozessoren, etwa im Build-Skript auf einem Mac mit ARM, gibt es sie nicht.
#[cfg(all(not(windows), target_arch = "x86_64"))]
pub type ThreadEntry = extern "win64" fn(Word) -> !;

/// Ergebnis eines Systemaufrufs.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Status(pub u32);

macro_rules! statuses {
    ($($name:ident = $value:literal, $text:literal;)*) => {
        impl Status {
            $(pub const $name: Status = Status($value);)*

            pub fn text(self) -> &'static str {
                match self {
                    $(Status::$name => $text,)*
                    _ => "unbekannter Status",
                }
            }
        }
    };
}
statuses! {
    SUCCESS = 0, "erfolgreich";
    ALERTED = 0x101, "geweckt";
    NOT_ALL_ASSIGNED = 0x106, "nicht jedes Privileg vorhanden";
    USER_APC = 0xc0, "unterbrochen";
    TIMEOUT = 0x102, "Zeit abgelaufen";
    PENDING = 0x103, "läuft noch";
    NOTIFY_CLEANUP = 0x10b, "der überwachte Ordner ist geschlossen";
    NOTIFY_ENUM_DIR = 0x10c, "zu viele Änderungen, neu auflisten";
    CANCELLED = 0xc000_0120, "abgebrochen";
    HEAP_CORRUPTION = 0xc000_0374, "eigener Speicher beschädigt";
    NOT_FOUND = 0xc000_0225, "nicht gefunden";
    GUARD_PAGE_VIOLATION = 0x8000_0001, "Warnseite berührt";
    DATATYPE_MISALIGNMENT = 0x8000_0002, "Falsche Ausrichtung";
    BUFFER_OVERFLOW = 0x8000_0005, "es ist noch mehr da";
    NO_MORE_ENTRIES = 0x8000_001a, "keine weiteren Einträge";
    MORE_ENTRIES = 0x0000_0105, "es gibt noch mehr Einträge";
    NO_MORE_FILES = 0x8000_0006, "keine weiteren Dateien";
    INSTANCE_NOT_AVAILABLE = 0xc000_00ab, "alle Anschlüsse der Pipe sind vergeben";
    PIPE_NOT_AVAILABLE = 0xc000_00ac, "die Pipe ist besetzt";
    INVALID_PIPE_STATE = 0xc000_00ad, "dafür ist die Pipe nicht im richtigen Zustand";
    PIPE_BUSY = 0xc000_00ae, "in der Pipe liegt noch etwas anderes";
    PIPE_DISCONNECTED = 0xc000_00b0, "die Pipe ist getrennt";
    PIPE_CLOSING = 0xc000_00b1, "am anderen Ende liest niemand mehr";
    PIPE_CONNECTED = 0xc000_00b2, "die Pipe ist schon verbunden";
    PIPE_LISTENING = 0xc000_00b3, "die Pipe wartet noch auf jemanden";
    PIPE_EMPTY = 0xc000_00d9, "die Pipe ist leer";
    PIPE_BROKEN = 0xc000_014b, "das andere Ende der Pipe ist zu";
    BREAKPOINT = 0x8000_0003, "Haltepunkt";
    SINGLE_STEP = 0x8000_0004, "Einzelschritt";
    DEVICE_BUSY = 0x8000_0011, "wird gerade benutzt";
    PARTIAL_COPY = 0x8000_000d, "nicht alles ließ sich kopieren";
    NOT_IMPLEMENTED = 0xc000_0002, "nicht vorhanden";
    INFO_LENGTH_MISMATCH = 0xc000_0004, "falsche Länge";
    UNSUCCESSFUL = 0xc000_0001, "Das Gerät funktioniert nicht";
    ACCESS_VIOLATION = 0xc000_0005, "Speicherzugriff verboten";
    IN_PAGE_ERROR = 0xc000_0006, "eingeblendete Datei nicht lesbar";
    INVALID_INFO_CLASS = 0xc000_0003, "unbekannte Abfrage";
    INVALID_HANDLE = 0xc000_0008, "ungültiges Handle";
    INVALID_CID = 0xc000_000b, "Thread gibt es nicht";
    INVALID_PARAMETER_MIX = 0xc000_0030, "Parameter passen nicht zusammen";
    ENTRYPOINT_NOT_FOUND = 0xc000_0139, "Funktion fehlt in einer Bibliothek";
    ORDINAL_NOT_FOUND = 0xc000_0138, "Funktion fehlt in einer Bibliothek";
    DLL_INIT_FAILED = 0xc000_0142, "Bibliothek startet nicht";
    CONTROL_C_EXIT = 0xc000_013a, "mit Strg+C abgebrochen";
    INVALID_PARAMETER = 0xc000_000d, "ungültiger Parameter";
    INVALID_PARAMETER_1 = 0xc000_00ef, "ungültiger erster Parameter";
    INVALID_PARAMETER_2 = 0xc000_00f0, "ungültiger zweiter Parameter";
    INVALID_PARAMETER_3 = 0xc000_00f1, "ungültiger dritter Parameter";
    REVISION_MISMATCH = 0xc000_0059, "andere Version";
    NO_MEMORY = 0xc000_0017, "zu wenig Speicher";
    CONFLICTING_ADDRESSES = 0xc000_0018, "Adressen schon vergeben";
    UNABLE_TO_FREE_VM = 0xc000_001a, "Speicher nicht freigebbar";
    NOT_MAPPED_VIEW = 0xc000_0019, "hier ist nichts eingeblendet";
    UNABLE_TO_DELETE_SECTION = 0xc000_001b, "gehört zu gemeinsamem Speicher";
    INVALID_VIEW_SIZE = 0xc000_001f, "Ausschnitt zu groß";
    INVALID_FILE_FOR_SECTION = 0xc000_0020, "Datei lässt sich nicht einblenden";
    SECTION_TOO_BIG = 0xc000_0040, "größer als die Datei";
    SECTION_PROTECTION = 0xc000_004e, "mehr, als beim Einblenden erlaubt war";
    MAPPED_FILE_SIZE_ZERO = 0xc000_011e, "Datei ist leer";
    MAPPED_ALIGNMENT = 0xc000_0220, "Stelle ist kein Vielfaches von 64 KiB";
    INVALID_SYSTEM_SERVICE = 0xc000_001c, "unbekannter Systemaufruf";
    NO_SUCH_DEVICE = 0xc000_000e, "dieses Gerät gibt es nicht";
    INVALID_DEVICE_REQUEST = 0xc000_0010, "hier nicht möglich";
    END_OF_FILE = 0xc000_0011, "Ende der Datei";
    ILLEGAL_INSTRUCTION = 0xc000_001d, "Ungültiger Befehl";
    ACCESS_DENIED = 0xc000_0022, "Zugriff verweigert";
    BUFFER_TOO_SMALL = 0xc000_0023, "Puffer zu klein";
    OBJECT_TYPE_MISMATCH = 0xc000_0024, "falsche Objektart";
    NOT_COMMITTED = 0xc000_002d, "Speicher nicht belegt";
    OBJECT_NAME_INVALID = 0xc000_0033, "ungültiger Name";
    OBJECT_NAME_NOT_FOUND = 0xc000_0034, "nicht gefunden";
    OBJECT_NAME_COLLISION = 0xc000_0035, "gibt es schon";
    OBJECT_PATH_NOT_FOUND = 0xc000_003a, "Ordner nicht gefunden";
    OBJECT_PATH_SYNTAX_BAD = 0xc000_003b, "ungültiger Pfad";
    QUOTA_EXCEEDED = 0xc000_0044, "Grenze erreicht";
    COMMITMENT_LIMIT = 0xc000_012d, "Grenze für den Speicher erreicht";
    PROCESS_NOT_IN_JOB = 0x123, "in keinem solchen Job";
    PROCESS_IN_JOB = 0x124, "im Job";
    MUTANT_NOT_OWNED = 0xc000_0046, "Mutex gehört einem anderen";
    MUTANT_LIMIT_EXCEEDED = 0xc000_0191, "Mutex zu oft genommen";
    ABANDONED = 0x80, "Besitzer ist beendet";
    OBJECT_NAME_EXISTS = 0x4000_0000, "gab es schon";
    SEMAPHORE_LIMIT_EXCEEDED = 0xc000_0047, "Semaphore zu hoch";
    INVALID_PAGE_PROTECTION = 0xc000_0045, "ungültiger Speicherschutz";
    NO_TOKEN = 0xc000_007c, "handelt in keinem anderen Namen";
    BAD_IMPERSONATION_LEVEL = 0xc000_00a5, "das Token weist nur aus";
    CANNOT_IMPERSONATE = 0xc000_010d, "am anderen Ende hat sich noch niemand gezeigt";
    CANT_OPEN_ANONYMOUS = 0xc000_00a6, "wer namenlos handelt, hat kein Token";
    NO_IMPERSONATION_TOKEN = 0xc000_005c, "das Token handelt nicht für jemanden";
    GENERIC_NOT_MAPPED = 0xc000_00e6, "allgemeine Rechte sind nicht übersetzt";
    BAD_TOKEN_TYPE = 0xc000_00a8, "falsche Art von Token";
    PRIVILEGE_NOT_HELD = 0xc000_0061, "Privileg fehlt";
    INVALID_LABEL = 0xc000_0446, "Schutzstufe nicht erlaubt";
    INVALID_IMAGE_FORMAT = 0xc000_007b, "kein gültiges Programm";
    TOO_LATE = 0xc000_0189, "zu spät, schon benutzt";
    INVALID_IMAGE_HASH = 0xc000_0428, "nicht aus dem System";
    CHILD_PROCESS_BLOCKED = 0xc000_049d, "darf keine Programme starten";
    INTEGER_DIVIDE_BY_ZERO = 0xc000_0094, "Division durch null";
    INTEGER_OVERFLOW = 0xc000_0095, "Überlauf";
    PRIVILEGED_INSTRUCTION = 0xc000_0096, "Befehl nur für den Kernel";
    INSUFFICIENT_RESOURCES = 0xc000_009a, "zu wenig Systemressourcen";
    FREE_VM_NOT_AT_BASE = 0xc000_009f, "Adresse nicht am Anfang des Bereichs";
    MEMORY_NOT_ALLOCATED = 0xc000_00a0, "Speicher nicht vergeben";
    FILE_LOCK_CONFLICT = 0xc000_0054, "dieser Teil ist gesperrt";
    LOCK_NOT_GRANTED = 0xc000_0055, "dieser Teil ist schon gesperrt";
    RANGE_NOT_LOCKED = 0xc000_007e, "dieser Teil ist nicht gesperrt";
    INVALID_LOCK_RANGE = 0xc000_01a1, "Teil zu groß";
    SHARING_VIOLATION = 0xc000_0043, "wird gerade benutzt";
    DELETE_PENDING = 0xc000_0056, "wird gerade gelöscht";
    INVALID_OWNER = 0xc000_005a, "ungültiger Besitzer";
    NO_SUCH_LOGON_SESSION = 0xc000_005f, "nicht angemeldet";
    INVALID_ACCOUNT_NAME = 0xc000_0062, "dieser Name geht nicht";
    USER_EXISTS = 0xc000_0063, "den Namen gibt es schon";
    NO_SUCH_USER = 0xc000_0064, "Konto nicht gefunden";
    LAST_ADMIN = 0xc000_0069, "ein Administrator muss bleiben";
    WRONG_PASSWORD = 0xc000_006a, "falsches Kennwort";
    ILL_FORMED_PASSWORD = 0xc000_006b, "zu leicht zu raten";
    PASSWORD_RESTRICTION = 0xc000_006c, "dieses Kennwort geht nicht";
    PWD_TOO_SHORT = 0xc000_025a, "zu kurz";
    ELEVATION_REQUIRED = 0xc000_042c, "braucht Administratorrechte";
    ACCOUNT_LOCKED_OUT = 0xc000_0234, "zu viele Versuche, bitte warten";
    INVALID_ACL = 0xc000_0077, "ungültige Zugriffsliste";
    INVALID_SID = 0xc000_0078, "ungültige Kennung";
    INVALID_SECURITY_DESCR = 0xc000_0079, "ungültige Rechte";
    DISK_FULL = 0xc000_007f, "Datenträger ist voll";
    DIRECTORY_NOT_EMPTY = 0xc000_0101, "Ordner ist nicht leer";
    KEY_DELETED = 0xc000_017c, "den Schlüssel gibt es nicht mehr";
    INVALID_PARAMETER_4 = 0xc000_00f2, "vierte Angabe ungültig";
    CANNOT_DELETE = 0xc000_0121, "lässt sich nicht löschen";
    MEDIA_WRITE_PROTECTED = 0xc000_00a2, "Datenträger ist schreibgeschützt";
    DEVICE_NOT_READY = 0xc000_00a3, "gerade nicht möglich";
    INVALID_BUFFER_SIZE = 0xc000_0206, "zu lang für ein Paket";
    CONNECTION_REFUSED = 0xc000_0236, "Verbindung abgelehnt";
    CONNECTION_RESET = 0xc000_020d, "Verbindung getrennt";
    GRACEFUL_DISCONNECT = 0xc000_0237, "Verbindung ist geschlossen";
    ADDRESS_ALREADY_EXISTS = 0xc000_020a, "Adresse wird schon benutzt";
    CONNECTION_INVALID = 0xc000_023a, "nicht verbunden";
    CONNECTION_ACTIVE = 0xc000_023b, "schon verbunden";
    NETWORK_UNREACHABLE = 0xc000_023c, "kein Netz oder kein Weg dorthin";
    BAD_NETWORK_PATH = 0xc000_00be, "der andere Rechner ist nicht zu erreichen oder nicht verbunden";
    BAD_NETWORK_NAME = 0xc000_00cc, "diese Freigabe gibt es dort nicht";
    INVALID_NETWORK_RESPONSE = 0xc000_00c3, "der andere Rechner antwortet falsch";
    NETWORK_NAME_DELETED = 0xc000_00c9, "die Verbindung zum anderen Rechner ist weg";
    NETWORK_CREDENTIAL_CONFLICT = 0xc000_0195, "dort schon mit einem anderen Namen angemeldet";
    LOGON_FAILURE = 0xc000_006d, "Benutzername oder Kennwort ist falsch";
    IO_TIMEOUT = 0xc000_00b5, "Datenträger antwortet nicht";
    FILE_IS_A_DIRECTORY = 0xc000_00ba, "ist ein Ordner";
    NOT_SUPPORTED = 0xc000_00bb, "nicht unterstützt";
    EAS_NOT_SUPPORTED = 0xc000_004f, "das Laufwerk merkt sich keine erweiterten Merkmale";
    NOT_SAME_OBJECT = 0xc000_01ac, "nicht dasselbe Objekt";
    NOT_SAME_DEVICE = 0xc000_00d4, "liegt auf einem anderen Laufwerk";
    STACK_OVERFLOW = 0xc000_00fd, "Stapel übergelaufen";
    FILE_CORRUPT = 0xc000_0102, "Dateisystem ist beschädigt";
    NOT_A_DIRECTORY = 0xc000_0103, "ist kein Ordner";
    NAME_TOO_LONG = 0xc000_0106, "Pfad zu lang";
    PROCESS_IS_TERMINATING = 0xc000_010a, "Prozess wird beendet";
    TOO_MANY_THREADS = 0xc000_0129, "zu viele Threads";
    THREAD_IS_TERMINATING = 0xc000_004b, "Thread wird beendet";
    SUSPEND_COUNT_EXCEEDED = 0xc000_004a, "zu oft angehalten";
    DLL_NOT_FOUND = 0xc000_0135, "Bibliothek fehlt";
    UNRECOGNIZED_VOLUME = 0xc000_014f, "unbekanntes Dateisystem";
    INVALID_DEVICE_STATE = 0xc000_0184, "das Gerät ist ausgeschaltet";
    IO_DEVICE_ERROR = 0xc000_0185, "Lesefehler auf dem Datenträger";
    SXS_CANT_GEN_ACTCTX = 0xc015_0002, "ein Paket aus dem Manifest fehlt";
    STACK_BUFFER_OVERRUN = 0xc000_0409, "Programm hat sich selbst gestoppt";
    FLOAT_ERROR = 0xc000_02b5, "Gleitkommafehler";
    USER_MAPPED_FILE = 0xc000_0243, "Datei ist noch eingeblendet";
    FILE_TOO_LARGE = 0xc000_0904, "Datei zu groß";
    VIRUS_INFECTED = 0xc000_0906, "vom Virenschutz blockiert";
    // Win32 1260. So lehnt der Virenschutz ab, was er nicht prüfen konnte: Gefunden hat er ja nichts.
    ACCESS_DISABLED_BY_POLICY_DEFAULT = 0xc000_0361, "ließ sich nicht prüfen";
    DYNAMIC_CODE_BLOCKED = 0xc000_0604, "Speicher darf nicht beschreibbar und ausführbar sein";
}

/// Unsere Systemaufrufe. Namen und Parameter wie bei NT. Die Nummern sind eigene, denn
/// auch unter Windows ändern sie sich mit jeder Version und gehören nur der `ntdll`.
#[macro_export]
macro_rules! syscalls {
    ($($use:tt)*) => {
        $($use)*! {
            0 NtClose;
            1 NtTerminateProcess;
            2 NtTerminateThread;
            3 NtCreateThreadEx;
            4 NtWriteFile;
            5 NtAllocateVirtualMemory;
            6 NtFreeVirtualMemory;
            7 NtProtectVirtualMemory;
            8 NtCreateEvent;
            9 NtSetEvent;
            10 NtResetEvent;
            11 NtWaitForSingleObject;
            12 NtDelayExecution;
            13 NtYieldExecution;
            14 NtDuplicateObject;
            15 NtQuerySystemTime;
            16 NtQueryInformationProcess;
            17 NtSetInformationThread;
            18 NtOpenProcessToken;
            19 NtQueryInformationToken;
            20 NtCreateFile;
            21 NtOpenFile;
            22 NtReadFile;
            23 NtQueryInformationFile;
            24 NtSetInformationFile;
            25 NtQueryVirtualMemory;
            26 NtQueryPerformanceCounter;
            27 NtWaitForMultipleObjects;
            28 NtCreateSemaphore;
            29 NtReleaseSemaphore;
            30 NtAlertThreadByThreadId;
            31 NtWaitForAlertByThreadId;
            32 NtCreateIoCompletion;
            33 NtSetIoCompletion;
            34 NtRemoveIoCompletion;
            35 NtRaiseException;
            36 NtQueryDirectoryFile;
            37 NtQueryVolumeInformationFile;
            38 NtQueryInformationThread;
            39 NtUserCreateWindowEx;
            40 NtUserDestroyWindow;
            41 NtUserGetMessage;
            42 NtUserPostThreadMessage;
            43 NtUserSetWindowPos;
            44 NtUserSetWindowText;
            45 NtUserPresent;
            46 NtUserGetWindowInfo;
            47 NtUserGetDesktopInfo;
            48 NtUserSetCursor;
            49 NtUserSetCapture;
            50 NtFlushBuffersFile;
            51 NtQuerySecurityObject;
            52 NtSetSecurityObject;
            53 NtResumeThread;
            54 NtCreateMutant;
            55 NtReleaseMutant;
            56 NtOpenEvent;
            57 NtOpenSemaphore;
            58 NtOpenMutant;
            59 NtQuerySystemInformation;
            60 NtCreateSection;
            61 NtOpenSection;
            62 NtMapViewOfSection;
            63 NtUnmapViewOfSection;
            64 NtFlushVirtualMemory;
            65 NtCreateUserProcess;
            66 NtSetInformationObject;
            67 NtQueryObject;
            68 NyuSetClipboard;
            69 NyuGetClipboard;
            70 NyuSetWindowIcon;
            71 NyuWatchDirectory;
            72 NyuReadWatch;
            73 NyuFindWindow;
            74 NyuSendData;
            75 NyuTakeData;
            76 NyuAnswerData;
            77 NyuReadAnswer;
            78 NyuQueryWindowOwner;
            79 NyuOpenProgram;
            80 NyuSetWindowOpacity;
            81 NyuSetWallpaper;
            82 NyuCreateSocket;
            83 NyuControlSocket;
            84 NyuAcceptSocket;
            85 NyuSendSocket;
            86 NyuReceiveSocket;
            87 NyuQuerySocket;
            88 NyuPollSockets;
            89 NyuWatchSocket;
            90 NyuReadSocketEvents;
            91 NyuQueryNetwork;
            92 NyuQueryFirewall;
            93 NyuChangeFirewall;
            94 NyuQueryClock;
            95 NyuChangeClock;
            96 NtCreateNamedPipeFile;
            97 NtFsControlFile;
            98 NyuCreatePipe;
            99 NyuDragWindow;
            100 NyuSetScale;
            101 NyuSetTint;
            102 NtSuspendThread;
            103 NyuStartRequest;
            104 NyuCancelRequest;
            105 NyuBindSocket;
            106 NyuWaitRequest;
            107 NtDeviceIoControlFile;
            108 NyuRemoveCompletion;
            109 NyuQueryAccounts;
            110 NyuChangeAccount;
            111 NyuSetLockLook;
            112 NyuEndSession;
            113 NyuSetOption;
            114 NtOpenProcess;
            115 NtSuspendProcess;
            116 NtResumeProcess;
            117 NtSetInformationProcess;
            118 NyuAcceptFiles;
            119 NyuQueryDrop;
            120 NyuDropFiles;
            121 NyuSetMode;
            122 NyuQueryMode;
            123 NyuQueryScreens;
            124 NyuReadConsole;
            125 NyuWaitBreak;
            126 NtCreateJobObject;
            127 NtOpenJobObject;
            128 NtAssignProcessToJobObject;
            129 NtTerminateJobObject;
            130 NtIsProcessInJob;
            131 NtQueryInformationJobObject;
            132 NtSetInformationJobObject;
            133 NtOpenThreadToken;
            134 NtDuplicateToken;
            135 NtFilterToken;
            136 NtSetInformationToken;
            137 NtReadVirtualMemory;
            138 NtWriteVirtualMemory;
            139 NyuOpenPlace;
            140 NyuQueryPlace;
            141 NyuSetPlace;
            142 NyuClosePlace;
            143 NtUserGetObjectInformation;
            144 NtUserBuildNameList;
            145 NtCreateLowBoxToken;
            146 NtFlushProcessWriteBuffers;
            147 NyuControlConsole;
            148 NyuBackdrop;
            149 NyuSetCarried;
            150 NtCreateTimer;
            151 NtOpenTimer;
            152 NtSetTimer;
            153 NtCancelTimer;
            154 NtOpenThread;
            155 NtLockFile;
            156 NtUnlockFile;
            157 NyuSetConsoleTitle;
            158 NyuSetFace;
            159 NyuQueryFace;
            160 NtSetThreadExecutionState;
            161 NyuOpenConsole;
            162 NtSetVolumeInformationFile;
            163 NtAccessCheck;
            164 NyuQueryGuard;
            165 NtQuerySection;
            166 NtOpenProcessTokenEx;
            167 NtOpenThreadTokenEx;
            168 NtImpersonateAnonymousToken;
            169 NtQueryAttributesFile;
            170 NtQueryFullAttributesFile;
            171 NtAddAtom;
            172 NtFindAtom;
            173 NtDeleteAtom;
            174 NtQueryInformationAtom;
            175 NyuNotify;
            176 NyuWriteEvent;
            177 NyuQueryEvents;
            178 NyuClearEvents;
            179 NtAdjustPrivilegesToken;
            180 NtOpenKeyEx;
            181 NtCreateKey;
            182 NtOpenKey;
            183 NtCompareObjects;
            184 NyuShieldWork;
            185 NyuQueryShield;
            186 NyuChangeShield;
            187 NyuQueryAgents;
            188 NyuChangeAgent;
            189 NyuCheckRevoked;
            190 NyuChangeDevice;
            191 NyuChangeLayout;
            192 NyuChangeShortcut;
            193 NyuHotKey;
            194 NyuLastWords;
            195 NyuOpenSound;
            196 NyuWriteSound;
            197 NyuControlSound;
            198 NyuQuerySound;
            199 NyuTimers;
            200 NyuChangeShare;
            201 NyuQueryShares;
            202 NyuChangePackage;
            203 NyuReadSound;
            204 NyuMicrophone;
            205 NyuCaret;
            206 NyuCapture;
            207 NyuMarkWindow;
            208 NyuOrderFirewall;
            209 NyuEmbedWindow;
            210 NyuQueryEmbedded;
            211 NyuGiveKeys;
            212 NyuAskWindow;
            213 NyuTray;
            214 NyuConsoleKeys;
            215 NtCreateDirectoryObject;
            216 NtOpenDirectoryObject;
            217 NtQueryDirectoryObject;
            218 NtCreateSymbolicLinkObject;
            219 NtOpenSymbolicLinkObject;
            220 NtQuerySymbolicLinkObject;
            221 NtQueryEvent;
            222 NtQuerySemaphore;
            223 NtQueryMutant;
            224 NtQueryTimer;
            225 NtAllocateVirtualMemoryEx;
            226 NtMapViewOfSectionEx;
        }
    };
}
/// Einstellungen der Konsole, dieselben Bits wie bei `SetConsoleMode`
pub mod console {
    /// Eingabe: Strg+C bricht ab, ganze Zeilen, Anzeige, Tasten als Steuerfolgen
    pub const PROCESSED: u32 = 1;
    pub const LINES: u32 = 2;
    pub const ECHO: u32 = 4;
    pub const KEYS_AS_TEXT: u32 = 0x200;
    /// Auch melden, wenn die Konsole eine andere Größe bekommt. Nur für `NyuConsoleKeys`
    pub const SIZES: u32 = 8;
    pub const USUAL_INPUT: u32 = PROCESSED | LINES | ECHO;
    /// Ausgabe: Steuerzeichen, Umbruch, Steuerfolgen, und ein Zeilenvorschub geht nur nach unten
    pub const SEQUENCES: u32 = 4;
    pub const ONLY_DOWN: u32 = 8;
    pub const USUAL_OUTPUT: u32 = 3;
    /// Nichts ändern, nur fragen
    pub const KEEP: u32 = u32::MAX;
    /// More for `NyuControlConsole`. A new pseudo console: `handle` is the pipe with the input, the first two values of `state` are the
    /// handle of the pipe for the output and become the new handle, `mode` is its size, columns below, rows above. With 1 in the third
    /// value it goes on where the cursor of the other side is.
    pub const PSEUDO_NEW: u32 = 16;
    /// Another size for the pseudo console in `handle`
    pub const PSEUDO_SIZE: u32 = 17;
    /// From now on it ends with the last program inside, even while somebody still has the handle.
    pub const PSEUDO_RELEASE: u32 = 18;
    /// Whoever shows it has removed everything, with 1 as the mode except for the line with the cursor.
    pub const PSEUDO_CLEAR: u32 = 19;
    /// Was `NyuConsoleKeys` tut: nur ansehen, holen (und auf die erste warten), alles vergessen, sich selbst welche hineinlegen
    pub const KEYS_PEEK: u32 = 0;
    pub const KEYS_TAKE: u32 = 1;
    pub const KEYS_FLUSH: u32 = 2;
    pub const KEYS_PUT: u32 = 3;
    /// Art, dann bei einer Taste ihre Nummer (oben die der Tastatur), eine Einheit UTF-16 und was gehalten wird, bei einer neuen Größe
    /// Spalten und Zeilen
    pub type KeyRecord = [u32; 4];
    pub const RECORD_KEY: u32 = 1;
    pub const RECORD_SIZE: u32 = 4;
    /// Gedrückt, nicht losgelassen
    pub const RECORD_DOWN: u32 = 1 << 31;
}
#[allow(non_upper_case_globals)]
pub mod number {
    macro_rules! constants {
        ($($number:literal $name:ident;)*) => { $(pub const $name: u32 = $number;)* };
    }
    crate::syscalls!(constants);
}
macro_rules! names {
    ($($number:literal $name:ident;)*) => { &[$(stringify!($name)),*] };
}
macro_rules! numbers {
    ($($number:literal $name:ident;)*) => { [$($number as u32),*] };
}
/// Namen in der Reihenfolge ihrer Nummern
pub const CALL_NAMES: &[&str] = syscalls!(names);
pub const SYSCALLS: u32 = CALL_NAMES.len() as u32;
/// Hinter einer Lücke hielte der Kernel die Nummern für ungültig.
const _: () = {
    let (numbers, mut at) = (syscalls!(numbers), 0);
    while at < numbers.len() {
        assert!(numbers[at] == at as u32, "Die Nummern der Aufrufe haben eine Lücke");
        at += 1;
    }
};

/// Handles, die immer den eigenen Prozess und den eigenen Thread meinen.
pub const CURRENT_PROCESS: u64 = -1i64 as u64;
pub const CURRENT_THREAD: u64 = -2i64 as u64;
/// Feste Handles für Tokens, gut nur zum Ansehen: das des Programms, das des Threads (wenn er jemanden vertritt), das gerade gilt
pub const CURRENT_PROCESS_TOKEN: u64 = -4i64 as u64;
pub const CURRENT_THREAD_TOKEN: u64 = -5i64 as u64;
pub const EFFECTIVE_TOKEN: u64 = -6i64 as u64;

pub mod access {
    pub const SECTION_QUERY: u32 = 0x1;
    pub const SECTION_MAP_WRITE: u32 = 0x2;
    pub const SECTION_MAP_READ: u32 = 0x4;
    pub const SECTION_MAP_EXECUTE: u32 = 0x8;
    pub const SECTION_ALL: u32 = 0xf_001f;
    pub const PROCESS_TERMINATE: u32 = 0x1;
    pub const PROCESS_CREATE_THREAD: u32 = 0x2;
    pub const PROCESS_VM_OPERATION: u32 = 0x8;
    pub const PROCESS_VM_READ: u32 = 0x10;
    pub const PROCESS_VM_WRITE: u32 = 0x20;
    pub const PROCESS_DUP_HANDLE: u32 = 0x40;
    pub const PROCESS_SET_QUOTA: u32 = 0x100;
    pub const PROCESS_SET_INFORMATION: u32 = 0x200;
    pub const PROCESS_SUSPEND_RESUME: u32 = 0x800;
    pub const PROCESS_QUERY_INFORMATION: u32 = 0x400;
    pub const PROCESS_QUERY_LIMITED: u32 = 0x1000;
    pub const PROCESS_ALL: u32 = 0x1f_ffff;
    pub const THREAD_TERMINATE: u32 = 0x1;
    pub const THREAD_SUSPEND_RESUME: u32 = 0x2;
    pub const THREAD_GET_CONTEXT: u32 = 0x8;
    pub const THREAD_SET_CONTEXT: u32 = 0x10;
    pub const THREAD_SET_INFORMATION: u32 = 0x20;
    pub const MUTANT_ALL: u32 = 0x1f_0001;
    pub const THREAD_ALL: u32 = 0x1f_ffff;
    pub const EVENT_MODIFY_STATE: u32 = 0x2;
    pub const EVENT_ALL: u32 = 0x1f_0003;
    pub const SEMAPHORE_MODIFY_STATE: u32 = 0x2;
    pub const SEMAPHORE_ALL: u32 = 0x1f_0003;
    pub const TIMER_MODIFY_STATE: u32 = 0x2;
    pub const TIMER_ALL: u32 = 0x1f_0003;
    pub const DIRECTORY_QUERY: u32 = 1;
    pub const DIRECTORY_ALL: u32 = 0xf_000f;
    pub const SYMBOLIC_LINK_QUERY: u32 = 1;
    pub const SYMBOLIC_LINK_ALL: u32 = 0xf_0001;
    pub const IO_COMPLETION_MODIFY_STATE: u32 = 0x2;
    pub const IO_COMPLETION_ALL: u32 = 0x1f_0003;
    pub const THREAD_QUERY_INFORMATION: u32 = 0x40;
    pub const THREAD_QUERY_LIMITED: u32 = 0x800;
    pub const THREAD_SET_THREAD_TOKEN: u32 = 0x80;
    pub const THREAD_IMPERSONATE: u32 = 0x100;
    pub const FILE_READ_DATA: u32 = 0x1;
    pub const FILE_WRITE_DATA: u32 = 0x2;
    pub const FILE_READ_EA: u32 = 0x8;
    pub const FILE_WRITE_EA: u32 = 0x10;
    pub const FILE_ALL: u32 = 0x1f_01ff;
    /// Bei Ordnern: Datei darin anlegen
    pub const FILE_ADD_FILE: u32 = 0x2;
    /// Nur anhängen. Bei Ordnern: Unterordner anlegen
    pub const FILE_APPEND_DATA: u32 = 0x4;
    pub const FILE_EXECUTE: u32 = 0x20;
    pub const FILE_DELETE_CHILD: u32 = 0x40;
    pub const FILE_READ_ATTRIBUTES: u32 = 0x80;
    pub const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
    /// Lesen und Ausführen, Inhalt und Eigenschaften
    pub const FILE_READ_EXECUTE: u32 = 0x12_00a9;
    pub const DELETE: u32 = 0x1_0000;
    pub const READ_CONTROL: u32 = 0x2_0000;
    pub const WRITE_DAC: u32 = 0x4_0000;
    pub const WRITE_OWNER: u32 = 0x8_0000;
    pub const TOKEN_ASSIGN_PRIMARY: u32 = 0x1;
    pub const TOKEN_DUPLICATE: u32 = 0x2;
    pub const TOKEN_IMPERSONATE: u32 = 0x4;
    pub const TOKEN_QUERY: u32 = 0x8;
    pub const TOKEN_ADJUST_PRIVILEGES: u32 = 0x20;
    pub const TOKEN_ADJUST_DEFAULT: u32 = 0x80;
    pub const TOKEN_ALL: u32 = 0xf_01ff;
    pub const SYNCHRONIZE: u32 = 0x10_0000;
    pub const MAXIMUM_ALLOWED: u32 = 0x200_0000;
    pub const GENERIC_ALL: u32 = 0x1000_0000;
    pub const GENERIC_EXECUTE: u32 = 0x2000_0000;
    pub const GENERIC_WRITE: u32 = 0x4000_0000;
    pub const GENERIC_READ: u32 = 0x8000_0000;
}

pub const DUPLICATE_CLOSE_SOURCE: u32 = 1;
pub const DUPLICATE_SAME_ACCESS: u32 = 2;
pub const DUPLICATE_SAME_ATTRIBUTES: u32 = 4;

pub const MEM_COMMIT: u32 = 0x1000;
pub const MEM_RESERVE: u32 = 0x2000;
pub const MEM_DECOMMIT: u32 = 0x4000;
pub const MEM_RELEASE: u32 = 0x8000;
/// Inhalt nicht mehr gebraucht. Darf stehen bleiben.
/// So viele Bytes nimmt die Zwischenablage neben dem Text: ein Bild mit 3840 mal 2160 Punkten und etwas mehr.
pub const CLIPBOARD_LIMIT: usize = 40 << 20;
pub const MEM_RESET: u32 = 0x8_0000;
/// Placeholders, only with `NtAllocateVirtualMemoryEx` and `NtMapViewOfSectionEx`: reserve one, or put something where one is
pub const MEM_RESERVE_PLACEHOLDER: u32 = 0x4_0000;
pub const MEM_REPLACE_PLACEHOLDER: u32 = 0x4000;
/// Together with `MEM_RELEASE`: make one out of several, or leave one behind
pub const MEM_COALESCE_PLACEHOLDERS: u32 = 1;
pub const MEM_PRESERVE_PLACEHOLDER: u32 = 2;
/// Only here, for `NtFreeVirtualMemory`: unmaps a view and leaves a placeholder behind. That is how `NtUnmapViewOfSectionEx` does it.
pub const MEM_UNMAP_PRESERVE: u32 = 0x4e00_0002;
/// Wunsch nach hohen Adressen, bei zufälligen ohne Bedeutung.
pub const MEM_TOP_DOWN: u32 = 0x10_0000;
pub const MEM_FREE: u32 = 0x1_0000;
pub const MEM_PRIVATE: u32 = 0x2_0000;
pub const MEM_MAPPED: u32 = 0x4_0000;
/// `NtQueryVirtualMemory`: Welche Seiten einer Liste sind im Speicher?
pub const MEMORY_WORKING_SET_EX: u32 = 4;
/// Programm oder Bibliothek
pub const MEM_IMAGE: u32 = 0x100_0000;
pub const PAGE_NOACCESS: u32 = 0x1;
pub const PAGE_READONLY: u32 = 0x2;
pub const PAGE_READWRITE: u32 = 0x4;
/// Eigene Kopie beim Schreiben
pub const PAGE_WRITECOPY: u32 = 0x8;
pub const PAGE_EXECUTE: u32 = 0x10;
pub const PAGE_EXECUTE_READ: u32 = 0x20;
pub const PAGE_EXECUTE_READWRITE: u32 = 0x40;
pub const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;

/// Echtzeit-Prioritäten (ab 16) nur mit diesem Privileg.
pub const SE_ASSIGN_PRIMARY_TOKEN: u32 = 3;
pub const SE_INCREASE_BASE_PRIORITY: u32 = 14;
/// Durch Ordner hindurchgehen, in die man nicht hineinsehen darf. Jeder hat es.
pub const SE_CHANGE_NOTIFY: u32 = 23;
pub const SE_IMPERSONATE: u32 = 29;
pub const THREAD_PRIORITY: u32 = 2;
/// Abstand zur Klasse des Prozesses
pub const THREAD_BASE_PRIORITY: u32 = 3;
/// Als Abstand bei `THREAD_BASE_PRIORITY`: sich selbst in den Hintergrund stellen und wieder zurück
pub const THREAD_BACKGROUND_BEGIN: u32 = 0x1_0000;
pub const THREAD_BACKGROUND_END: u32 = 0x2_0000;
/// Auf welchen Kernen er laufen darf, ein Bit je Kern
pub const THREAD_AFFINITY_MASK: u32 = 4;
/// Eigene Klasse, lesen und setzen: alle Register im Format der Art des Prozesses. Windows hat dafür zwei eigene Aufrufe.
pub const THREAD_REGISTERS: u32 = 0x4e01;
pub const PROCESS_BASIC_INFORMATION: u32 = 0;
/// Zwei Zahlen: welche Schutzregel, und ihre Bits
pub const PROCESS_MITIGATION_POLICY: u32 = 52;
pub const TOKEN_USER: u32 = 1;
pub const TOKEN_GROUPS: u32 = 2;
pub const TOKEN_PRIVILEGES: u32 = 3;
pub const TOKEN_OWNER: u32 = 4;
pub const TOKEN_PRIMARY_GROUP: u32 = 5;
pub const TOKEN_DEFAULT_DACL: u32 = 6;
pub const TOKEN_TYPE: u32 = 8;
pub const TOKEN_IMPERSONATION_LEVEL: u32 = 9;
pub const TOKEN_STATISTICS: u32 = 10;
pub const TOKEN_RESTRICTED_SIDS: u32 = 11;
pub const TOKEN_SESSION_ID: u32 = 12;
/// Ob der Benutzer Administrator werden könnte: 1 = da gibt es nichts zu unterscheiden, 2 = er ist es gerade, 3 = gerade nicht
pub const TOKEN_ELEVATION_TYPE: u32 = 18;
pub const TOKEN_ELEVATION: u32 = 20;
pub const TOKEN_HAS_RESTRICTIONS: u32 = 21;
pub const TOKEN_UI_ACCESS: u32 = 26;
pub const TOKEN_MANDATORY_POLICY: u32 = 27;
pub const TOKEN_LOGON_SID: u32 = 28;
pub const TOKEN_IS_APP_CONTAINER: u32 = 29;
pub const TOKEN_CAPABILITIES: u32 = 30;
pub const TOKEN_APP_CONTAINER_SID: u32 = 31;
pub const TOKEN_APP_CONTAINER_NUMBER: u32 = 32;
/// Hat eine Liste, die jeden Zugriff zusätzlich begrenzt
pub const TOKEN_IS_RESTRICTED: u32 = 40;
/// Lesen lässt es sich wie bei Windows nicht. Setzen macht einen Container streng.
pub const TOKEN_IS_LESS_PRIVILEGED: u32 = 46;
pub const TOKEN_IS_SANDBOXED: u32 = 47;
/// Nur bei NyuOS: die Umgebungsvariablen, mit denen ein neues Programm für diesen Benutzer anfängt, als Text in UTF-16 wie im Prozess
pub const TOKEN_ENVIRONMENT: u32 = 0x4e01;
/// Dasselbe ohne das, was sich der Benutzer selbst eingestellt hat
pub const TOKEN_ENVIRONMENT_FOR_ALL: u32 = 0x4e02;
pub const TOKEN_INTEGRITY: u32 = 25;

/// Gestartete Programme können dieses Handle übernehmen.
pub const OBJ_INHERIT: u32 = 0x2;
/// Gibt es den Namen schon, wird das vorhandene Objekt geöffnet.
pub const OBJ_OPENIF: u32 = 0x80;
/// Ordner der Namen, unter denen sich Programme Ereignisse, Semaphoren und Mutexe teilen
pub const SHARED_NAMES: &str = r"\BaseNamedObjects\";
/// So heißt er auch, nach der Sitzung gefragt. Es gibt nur eine.
/// Dazwischen steht die Nummer der Sitzung.
pub const SESSION_NAMES: [[&str; 2]; 2] = [[r"\Sessions\", r"\BaseNamedObjects\"], [r"\Sessions\BNOLINKS\", r"\"]];
/// Bibliotheken des Systems als abbildbare Dateien, auch für Programme, die in dessen Ordner nicht sehen dürfen
pub const KNOWN_LIBRARIES: &str = "\\KnownDlls\\";
pub const THREAD_CREATE_SUSPENDED: u32 = 1;
/// Abschnitt im Arbeitsspeicher: gleich ganz belegt oder nur reserviert. Bei uns dasselbe.
pub const SEC_RESERVE: u32 = 0x400_0000;
pub const SEC_COMMIT: u32 = 0x800_0000;
/// Meldet `NtQuerySection` bei Abschnitten aus Dateien.
pub const SEC_FILE: u32 = 0x80_0000;
/// Als Bibliothek laden, nicht als Daten
pub const SEC_IMAGE: u32 = 0x100_0000;
/// Eine Programmdatei, wie sie im Speicher läge, aber nur zum Ansehen
pub const SEC_IMAGE_NO_EXECUTE: u32 = 0x1100_0000;
/// Neue Programme sollen vererbbare Handles bekommen.
pub const PROCESS_CREATE_BREAKAWAY: u32 = 1;
pub const PROCESS_CREATE_INHERIT_HANDLES: u32 = 4;
/// Angaben für `NtCreateUserProcess`: Nummern von Prozess und Thread, Programmdatei, Handles der Konsole
pub const PS_ATTRIBUTE_CLIENT_ID: u64 = 0x1_0003;
pub const PS_ATTRIBUTE_IMAGE_NAME: u64 = 0x2_0005;
pub const PS_ATTRIBUTE_STD_HANDLE_INFO: u64 = 0x2_000a;
/// Nur diese Handles gehen auf das neue Programm über.
pub const PS_ATTRIBUTE_HANDLE_LIST: u64 = 0x2_0002;
pub const PS_ATTRIBUTE_JOB_LIST: u64 = 0x2_000d;
/// Schutzregeln: 4, 8 oder 16 Bytes mit je vier Bits für eine
pub const PS_ATTRIBUTE_MITIGATION: u64 = 0x2_0007;
/// 1 = darf selbst nichts starten
pub const PS_ATTRIBUTE_CHILDREN: u64 = 0x2_000e;
/// Welche Schutzregeln sich beim Start einschalten lassen
pub const MITIGATIONS: [u64; 2] = [0x3333_3033_3333_3303, 0x0333_0003_3003_0000];
/// Nummern aus PROCESS_MITIGATION_POLICY
pub const POLICY_DATA: u32 = 0;
pub const POLICY_ADDRESSES: u32 = 1;
pub const POLICY_CODE: u32 = 2;
pub const POLICY_HANDLES: u32 = 3;
pub const POLICY_WINDOWS: u32 = 4;
pub const POLICY_MASK: u32 = 5;
pub const POLICY_EXTENSIONS: u32 = 6;
pub const POLICY_SIGNATURE: u32 = 8;
pub const POLICY_FONTS: u32 = 9;
pub const POLICY_LIBRARIES: u32 = 10;
pub const POLICY_CHILDREN: u32 = 13;
pub const PS_ATTRIBUTE_TOKEN: u64 = 0x6_0002;
/// The program runs in this pseudo console, size 8. The value is its handle.
pub const PS_ATTRIBUTE_PSEUDO: u64 = 0x2_0016;
/// `NtSetInformationThread`: in wessen Namen er handelt
pub const THREAD_IMPERSONATION_TOKEN: u32 = 5;
/// Eigene Angabe, Größe 8, Wert 0: mit Administratorrechten. Fragt den Benutzer. Das Handle taugt danach nur zum Warten, vom Aufrufer
/// kommen nur Befehlszeile und Ordner. Bei einem Nein kommt `CANCELLED`.
pub const PS_ATTRIBUTE_ELEVATED: u64 = 0x2_4e01;
/// Eigene Angabe, Größe 8, nur für das System: Das Programm läuft als Dienst mit diesem Konto, 0 = LocalSystem, 1 = LocalService,
/// 2 = NetworkService. Es gehört zu keiner Anmeldung. Mit `SERVICE_FOR_USER` und der Nummer eines Kontos läuft es stattdessen für diesen
/// Benutzer, solange er angemeldet ist, mit `SERVICE_ELEVATED` als Administrator. So starten geplante Aufgaben.
pub const PS_ATTRIBUTE_SERVICE: u64 = 0x2_4e02;
pub const SERVICE_FOR_USER: u64 = 1 << 32;
pub const SERVICE_ELEVATED: u64 = 1 << 33;
/// Zwei Bytes: vererbbar, vor dem Schließen geschützt
pub const OBJECT_BASIC_INFORMATION: u32 = 0;
pub const OBJECT_NAME_INFORMATION: u32 = 1;
pub const OBJECT_TYPE_INFORMATION: u32 = 2;
pub const OBJECT_HANDLE_FLAG_INFORMATION: u32 = 4;
/// Eigene Auskünfte: Arbeitsspeicher (alles, frei) in Bytes, und Zufall bis 256 Bytes
pub const SYSTEM_MEMORY: u32 = 0x4e00;
pub const SYSTEM_RANDOM: u32 = 0x4e01;
/// Groß und klein ist ohnehin immer egal.
pub const OBJ_CASE_INSENSITIVE: u32 = 0x40;
/// Umleitungen auf dem Weg sind verboten. Hier gibt es keine.
pub const OBJ_DONT_REPARSE: u32 = 0x1000;
pub const FILE_SHARE_READ: u32 = 1;
pub const FILE_SHARE_WRITE: u32 = 2;
pub const FILE_SHARE_DELETE: u32 = 4;
pub const FILE_SUPERSEDE: u32 = 0;
pub const FILE_OPEN: u32 = 1;
pub const FILE_CREATE: u32 = 2;
pub const FILE_OPEN_IF: u32 = 3;
pub const FILE_OVERWRITE: u32 = 4;
pub const FILE_OVERWRITE_IF: u32 = 5;
pub const FILE_OPENED: u64 = 1;
pub const FILE_CREATED: u64 = 2;
pub const FILE_OVERWRITTEN: u64 = 3;
pub const FILE_DIRECTORY_FILE: u32 = 0x1;
pub const FILE_WRITE_THROUGH: u32 = 0x2;
pub const FILE_SEQUENTIAL_ONLY: u32 = 0x4;
pub const FILE_NO_INTERMEDIATE_BUFFERING: u32 = 0x8;
/// What of it can be asked for later
pub const FILE_MODE: u32 = FILE_WRITE_THROUGH | FILE_SEQUENTIAL_ONLY | FILE_NO_INTERMEDIATE_BUFFERING | FILE_SYNCHRONOUS_ALERT | FILE_SYNCHRONOUS_NONALERT;
pub const FILE_SYNCHRONOUS_ALERT: u32 = 0x10;
pub const FILE_SYNCHRONOUS_NONALERT: u32 = 0x20;
pub const FILE_NON_DIRECTORY_FILE: u32 = 0x40;
pub const FILE_DELETE_ON_CLOSE: u32 = 0x1000;
pub const FILE_OPEN_BY_FILE_ID: u32 = 0x2000;
/// Mehr Objekte darf ein Aufruf nicht angeben.
pub const MAXIMUM_WAIT_OBJECTS: usize = 64;
pub const PROCESS_TIMES: u32 = 4;
/// So weit hinter dem TEB liegt bei 32-Bit-Programmen der, den sie selbst kennen.
pub const BLOCK_32: u64 = 0x2000;
pub const THREAD_BASIC_INFORMATION: u32 = 0;
/// Where it began. Needs the full right to ask.
pub const THREAD_START: u32 = 9;
/// Beginn, Ende, Zeit im Kernel und im Programm, wie bei `PROCESS_TIMES`
pub const THREAD_TIMES: u32 = 1;
/// Verbrauchte Takte: zusammen und die auf dem jetzigen Kern, beide je 64 Bit
pub const THREAD_CYCLE_TIME: u32 = 23;
/// May this thread make code although the rule for its process forbids it? 1 or 0
pub const THREAD_DYNAMIC_CODE: u32 = 42;
pub const PROCESS_CYCLE_TIME: u32 = 38;
pub const FILE_DIRECTORY_INFORMATION: u32 = 1;
/// Dasselbe mit mehr dahinter: Länge der erweiterten Merkmale, kurzer Name, Nummer der Datei. `NAMES` nennt nur die Namen.
pub const FILE_FULL_DIRECTORY_INFORMATION: u32 = 2;
pub const FILE_BOTH_DIRECTORY_INFORMATION: u32 = 3;
pub const FILE_NAMES_INFORMATION: u32 = 12;
pub const FILE_ID_BOTH_DIRECTORY_INFORMATION: u32 = 37;
pub const FILE_ID_FULL_DIRECTORY_INFORMATION: u32 = 38;
/// Zusatz zum Schutz beim Ausführen: Hierher darf kein geprüfter Sprung führen. NyuOS prüft Sprünge nicht, der Zusatz ändert also nichts.
pub const PAGE_TARGETS_INVALID: u32 = 0x4000_0000;
pub const FILE_BASIC_INFORMATION: u32 = 4;
pub const FILE_INTERNAL_INFORMATION: u32 = 6;
pub const FILE_NAME_INFORMATION: u32 = 9;
/// Name des Laufwerks, zu dem die Datei gehört, wie ihn `QueryDosDevice` nennt
pub const FILE_VOLUME_NAME_INFORMATION: u32 = 58;
pub const FILE_RENAME_INFORMATION: u32 = 10;
pub const FILE_DISPOSITION_INFORMATION: u32 = 13;
pub const FILE_ALLOCATION_INFORMATION: u32 = 19;
pub const FILE_END_OF_FILE_INFORMATION: u32 = 20;
pub const FILE_FS_VOLUME_INFORMATION: u32 = 1;
/// Länge in Bytes und der Name
pub const FILE_FS_LABEL_INFORMATION: u32 = 2;
pub const FILE_FS_SIZE_INFORMATION: u32 = 3;
/// The same, and in between what of the free space the user may have
pub const FILE_FS_FULL_SIZE_INFORMATION: u32 = 7;
pub const FILE_FS_ATTRIBUTE_INFORMATION: u32 = 5;
pub const FILE_FS_DEVICE_INFORMATION: u32 = 4;
pub const FILE_DEVICE_DISK: u32 = 0x7;
pub const FILE_DEVICE_NAMED_PIPE: u32 = 0x11;
pub const FILE_DEVICE_NULL: u32 = 0x15;
pub const FILE_DEVICE_CONSOLE: u32 = 0x50;

pub const FILE_NOTIFY_CHANGE_FILE_NAME: u32 = 1;
pub const FILE_NOTIFY_CHANGE_DIR_NAME: u32 = 2;
pub const FILE_NOTIFY_CHANGE_ATTRIBUTES: u32 = 4;
pub const FILE_NOTIFY_CHANGE_SIZE: u32 = 8;
pub const FILE_NOTIFY_CHANGE_LAST_WRITE: u32 = 0x10;
pub const FILE_NOTIFY_CHANGE_LAST_ACCESS: u32 = 0x20;
pub const FILE_NOTIFY_CHANGE_CREATION: u32 = 0x40;
pub const FILE_NOTIFY_CHANGE_SECURITY: u32 = 0x100;
pub const FILE_NOTIFY_VALID_MASK: u32 = 0xfff;
pub const FILE_ACTION_ADDED: u32 = 1;
pub const FILE_ACTION_REMOVED: u32 = 2;
pub const FILE_ACTION_MODIFIED: u32 = 3;
pub const FILE_ACTION_RENAMED_OLD_NAME: u32 = 4;
pub const FILE_ACTION_RENAMED_NEW_NAME: u32 = 5;
/// Für `NyuWatchDirectory`: auch alles darunter, und mit Namen
pub const WATCH_TREE: u32 = 1;
pub const WATCH_NAMES: u32 = 2;
pub const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
pub const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
pub const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
pub const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
pub const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x20;
pub const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
/// Welche Teile von Rechten gemeint sind
pub const OWNER_SECURITY_INFORMATION: u32 = 1;
pub const GROUP_SECURITY_INFORMATION: u32 = 2;
pub const DACL_SECURITY_INFORMATION: u32 = 4;
pub const LABEL_SECURITY_INFORMATION: u32 = 0x10;
pub const FILE_STANDARD_INFORMATION: u32 = 5;
/// Die Rechte des Handles
pub const FILE_ACCESS_INFORMATION: u32 = 8;
pub const FILE_POSITION_INFORMATION: u32 = 14;
/// How it was opened, as `FILE_MODE`
pub const FILE_MODE_INFORMATION: u32 = 16;
/// Most of what the single questions say, one after the other, and the name
pub const FILE_ALL_INFORMATION: u32 = 18;

/// Abstände in PEB, TEB und Prozessparametern, soweit der Kernel sie füllt.
pub mod offset_64 {
    pub const PEB_IMAGE_BASE: u64 = 0x10;
    pub const PEB_PARAMETERS: u64 = 0x20;
    pub const PARAMETERS_FLAGS: u64 = 0x08;
    pub const PARAMETERS_STDIN: u64 = 0x20;
    pub const PARAMETERS_STDOUT: u64 = 0x28;
    pub const PARAMETERS_STDERR: u64 = 0x30;
    pub const PARAMETERS_DIRECTORY: u64 = 0x38;
    pub const PARAMETERS_IMAGE: u64 = 0x60;
    pub const PARAMETERS_COMMAND_LINE: u64 = 0x70;
    pub const PARAMETERS_ENVIRONMENT: u64 = 0x80;
    /// Wunsch für das erste Fenster, neun Zahlen: Lage, Größe, Zeichen, Farbe, Merkmale, Zustand
    pub const PARAMETERS_WINDOW: u64 = 0x88;
    /// Auf welchem Desktop es laufen soll, leer = auf dem des Aufrufers
    pub const PARAMETERS_DESKTOP: u64 = 0xc0;
    /// Titel für das erste Fenster, ohne Wunsch der Pfad des Programms
    pub const PARAMETERS_TITLE: u64 = 0xb0;
    /// Bytes from the starter, `lpReserved2` of STARTUPINFO
    pub const PARAMETERS_RUNTIME: u64 = 0xe0;
    pub const PARAMETERS_ENVIRONMENT_SIZE: u64 = 0x3f0;
    pub const PARAMETERS_SIZE: u64 = 0x480;
    pub const TEB_STACK_BASE: u64 = 0x08;
    pub const TEB_STACK_LIMIT: u64 = 0x10;
    /// Anfang des ganzen Bereichs, belegt oder nicht (`DeallocationStack`)
    pub const TEB_STACK_WHOLE: u64 = 0x1478;
    /// Was `SetThreadStackGuarantee` verlangt hat
    pub const TEB_STACK_GUARANTEE: u64 = 0x1748;
    pub const TEB_SELF: u64 = 0x30;
    pub const TEB_PROCESS_ID: u64 = 0x40;
    pub const TEB_THREAD_ID: u64 = 0x48;
    pub const TEB_PEB: u64 = 0x60;
}
/// Dasselbe für 32-Bit-Programme. Alle Werte haben vier Bytes.
pub mod offset_32 {
    pub const PEB_IMAGE_BASE: u64 = 0x08;
    pub const PEB_PARAMETERS: u64 = 0x10;
    pub const PARAMETERS_FLAGS: u64 = 0x08;
    pub const PARAMETERS_STDIN: u64 = 0x18;
    pub const PARAMETERS_STDOUT: u64 = 0x1c;
    pub const PARAMETERS_STDERR: u64 = 0x20;
    pub const PARAMETERS_DIRECTORY: u64 = 0x24;
    pub const PARAMETERS_IMAGE: u64 = 0x38;
    pub const PARAMETERS_COMMAND_LINE: u64 = 0x40;
    pub const PARAMETERS_ENVIRONMENT: u64 = 0x48;
    pub const PARAMETERS_WINDOW: u64 = 0x4c;
    pub const PARAMETERS_DESKTOP: u64 = 0x78;
    pub const PARAMETERS_TITLE: u64 = 0x70;
    /// Bytes from the starter, `lpReserved2` of STARTUPINFO
    pub const PARAMETERS_RUNTIME: u64 = 0x88;
    pub const PARAMETERS_ENVIRONMENT_SIZE: u64 = 0x290;
    pub const PARAMETERS_SIZE: u64 = 0x2a4;
    /// Kette der Ausnahmebehandlung, leer ist `u32::MAX`
    pub const TEB_EXCEPTIONS: u64 = 0x00;
    pub const TEB_STACK_BASE: u64 = 0x04;
    pub const TEB_STACK_LIMIT: u64 = 0x08;
    /// Anfang des ganzen Bereichs, belegt oder nicht (`DeallocationStack`)
    pub const TEB_STACK_WHOLE: u64 = 0xe0c;
    /// Was `SetThreadStackGuarantee` verlangt hat
    pub const TEB_STACK_GUARANTEE: u64 = 0xf78;
    pub const TEB_SELF: u64 = 0x18;
    pub const TEB_PROCESS_ID: u64 = 0x20;
    pub const TEB_THREAD_ID: u64 = 0x24;
    pub const TEB_PEB: u64 = 0x30;
}

/// Die Abstände des Programms, für das gerade übersetzt wird
#[cfg(not(target_arch = "x86"))]
pub use offset_64 as offset;
#[cfg(target_arch = "x86")]
pub use offset_32 as offset;

/// Abstände in CONTEXT, dem Zustand eines Threads bei einer Ausnahme.
pub mod context {
    pub const SIZE: usize = 0x4d0;
    pub const FLAGS: usize = 0x30;
    pub const MXCSR: usize = 0x34;
    pub const SEGMENTS: usize = 0x38;
    pub const EFLAGS: usize = 0x44;
    /// rax, rcx, rdx, rbx, rsp, rbp, rsi, rdi, r8 bis r15, rip
    pub const REGISTERS: usize = 0x78;
    pub const RSP: usize = 0x98;
    pub const RIP: usize = 0xf8;
    /// Format von `fxsave`
    pub const FLOAT: usize = 0x100;
    /// Alles außer den Debug-Registern
    pub const FULL: u32 = 0x10_000f;
}
/// Dasselbe für 32-Bit-Programme
pub mod context_32 {
    pub const SIZE: usize = 0x2cc;
    /// Altes Format von `fnsave`
    pub const FLOAT: usize = 0x1c;
    /// gs, fs, es, ds, edi, esi, ebx, edx, ecx, eax, ebp, eip, cs, eflags, esp, ss
    pub const REGISTERS: usize = 0x8c;
    /// Format von `fxsave`
    pub const EXTENDED: usize = 0xcc;
    /// Alles außer den Debug-Registern
    pub const FULL: u32 = 0x1_002f;
}
/// Steht in den Merkmalen eines Zustands, wenn dahinter noch die oberen Hälften der AVX-Register folgen (CONTEXT_XSTATE).
pub const CONTEXT_WIDE: u32 = 0x40;
/// Kopf von `xsave` und 16 Hälften zu 16 Byte
pub const WIDE_SIZE: usize = 64 + 256;
/// Sechs Zahlen, die sagen, wo was liegt (CONTEXT_EX), bis zu 63 Byte zum Ausrichten und die Hälften
pub const WIDE_ROOM: usize = 0x1a0;
/// Wo die Hälften liegen, wenn CONTEXT_EX bei `about` steht
pub const fn wide_place(about: u64) -> u64 {
    (about + 24 + 63) & !63
}
/// EXCEPTION_RECORD bei 32 Bit: fünf Zahlen und bis zu 15 Angaben
pub const EXCEPTION_RECORD_SIZE_32: usize = 0x50;
/// EXCEPTION_RECORD: Code und Merkmale, Verweis, Adresse, Anzahl, bis zu 15 Angaben
pub const EXCEPTION_RECORD_SIZE: usize = 0x98;

/// Woher ein unbehandelter Fehler kam, als Text für die Absturzmeldung: `Bibliothek+Stelle`, von innen nach außen.
/// Das Programm schreibt ihn selbst, er ist also nur ein Hinweis.
#[repr(C)]
pub struct Trail {
    /// Fremde Programme rufen ohne ihn auf, dann steht hier irgendetwas.
    pub magic: u64,
    pub text: [u8; 320],
}
pub const TRAIL_MAGIC: u64 = u64::from_le_bytes(*b"NyuTrail");

/// Steht für Werte, die niemand liest. Mit 32 Bit räumt die aufgerufene Funktion sie vom Stapel, sie muss also wissen, wie viele
/// es sind. Mit 64 Bit räumt der Aufrufer auf.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Values<const N: usize>([Word; N]);
