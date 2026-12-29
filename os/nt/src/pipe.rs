// SPDX-License-Identifier: GPL-2.0-or-later
//! Leitungen zwischen Programmen: `NtCreateNamedPipeFile`, `NtFsControlFile` und unser eigener Aufruf `NyuCreatePipe`
/// Wohin Daten fließen dürfen, aus Sicht des Servers
pub const PIPE_INBOUND: u32 = 0;
pub const PIPE_OUTBOUND: u32 = 1;
pub const PIPE_DUPLEX: u32 = 2;
/// Recht, unter einem vorhandenen Namen einen weiteren Anschluss anzubieten
pub const FILE_CREATE_PIPE_INSTANCE: u32 = 4;
pub const PIPE_DISCONNECTED_STATE: u32 = 1;
pub const PIPE_LISTENING_STATE: u32 = 2;
pub const PIPE_CONNECTED_STATE: u32 = 3;
pub const PIPE_CLOSING_STATE: u32 = 4;
/// Zwei Zahlen: Art des Lesens (1 = einzelne Nachrichten), Warten (1 = nie)
pub const FILE_PIPE_INFORMATION: u32 = 23;
/// Zehn Zahlen, siehe FILE_PIPE_LOCAL_INFORMATION
pub const FILE_PIPE_LOCAL_INFORMATION: u32 = 24;
pub const FSCTL_PIPE_DISCONNECT: u32 = 0x11_0004;
pub const FSCTL_PIPE_LISTEN: u32 = 0x11_0008;
/// Antwort: Zustand, Bytes, Nachrichten, Rest der ersten Nachricht samt dem, was dahinter kopiert ist
pub const FSCTL_PIPE_PEEK: u32 = 0x11_400c;
/// Eine Nachricht hin, eine zurück
pub const FSCTL_PIPE_TRANSCEIVE: u32 = 0x11_c017;
/// Wartezeit (8 Bytes), Länge des Namens, ist die Wartezeit gemeint (1 Byte), ab 14 der Name
pub const FSCTL_PIPE_WAIT: u32 = 0x11_0018;
/// Nur am Ende des Servers: Der Thread handelt ab jetzt im Namen dessen am anderen Ende, wie `NtSetInformationThread` mit einem Token.
pub const FSCTL_PIPE_IMPERSONATE: u32 = 0x11_001c;
/// Eigene Ergänzung: Nummern der Prozesse, Server und Client
pub const FSCTL_PIPE_PROCESSES: u32 = 0x11_3ffc;
/// Eigene Ergänzung, nur am Ende des Servers: Nummer des Prozesses, der sich gemeldet hat, und seine Rechte dabei (0 = gewöhnlich,
/// 1 = Administrator, 2 = System). Mit Platz für 12 Bytes dahinter die Nummer seines Kontos, 0 für Dienste und für alles, was eingesperrt ist.
pub const FSCTL_PIPE_CLIENT: u32 = 0x11_3ff8;
/// So beginnen Namen, die nur das System anbieten darf.
pub const SYSTEM_NAMES: &str = r"nyu\";
pub const PEEK_HEAD: usize = 16;
pub const WAIT_HEAD: usize = 14;
