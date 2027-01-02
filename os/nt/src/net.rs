// SPDX-License-Identifier: GPL-2.0-or-later
//! Netzwerk zwischen Kernel und Programmen. Adressen und Ports stehen hier als gewöhnliche Zahlen, nicht in Netzreihenfolge.

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SocketAddress {
    /// IPv6, oder IPv4 als `::ffff:a.b.c.d`
    pub ip: [u8; 16],
    pub port: u32,
    /// Frei. Es gibt nur eine Karte, also ist bei Adressen des eigenen Netzes immer sie gemeint.
    pub zone: u32,
}
impl SocketAddress {
    pub const fn v4(ip: u32, port: u32) -> Self {
        SocketAddress { ip: (0xffff_0000_0000 | ip as u128).to_be_bytes(), port, zone: 0 }
    }
    pub fn as_v4(&self) -> Option<u32> {
        let ip = u128::from_be_bytes(self.ip);
        (ip >> 32 == 0xffff).then_some(ip as u32)
    }
}

/// Merkmale für `NyuCreateSocket`: TCP statt UDP, IPv6 statt IPv4
pub const SOCKET_STREAM: u32 = 1;
pub const SOCKET_SIX: u32 = 2;

/// Aufträge für `NyuControlSocket`
pub const SOCKET_BIND: u32 = 1;
/// Beginnt nur. Ob es geklappt hat, zeigt der Zustand.
pub const SOCKET_CONNECT: u32 = 2;
/// Wert: so viele Verbindungen dürfen auf Abholung warten
pub const SOCKET_LISTEN: u32 = 3;
/// Wert: 1 nichts mehr lesen, 2 nichts mehr schreiben
pub const SOCKET_SHUT: u32 = 4;
/// Wert: 1 schickt auch kleine Stücke sofort
pub const SOCKET_NODELAY: u32 = 5;
/// Wert: 1 nimmt an einem Anschluss für IPv6 auch IPv4 an. Nur, bevor er eine Adresse hat.
pub const SOCKET_BOTH: u32 = 6;
/// Wert: 1 wartet auch beim Schicken nicht auf den Benutzer, wenn die Firewall fragt
pub const SOCKET_HURRIED: u32 = 7;
/// Signs of life. Value: 1 asks a silent peer whether it is still there
pub const SOCKET_ALIVE: u32 = 8;
/// Value: milliseconds of silence before the first question
pub const SOCKET_ALIVE_AFTER: u32 = 9;
/// Value: milliseconds between two questions
pub const SOCKET_ALIVE_EVERY: u32 = 10;
/// Value: after so many unanswered questions the connection ends
pub const SOCKET_ALIVE_TRIES: u32 = 11;

/// For `NyuCancelRequest` in place of `own_thread`: The handle is a thread, and what ends is the pipe it is waiting for without `OVERLAPPED`.
pub const CANCEL_THREAD: u32 = 2;

/// Zustand, siehe `netz`
pub const STATE_READABLE: u32 = 1;
pub const STATE_WRITABLE: u32 = 2;
pub const STATE_INCOMING: u32 = 4;
pub const STATE_FAILED: u32 = 8;
pub const STATE_CONNECTED: u32 = 16;
pub const STATE_FINISHED: u32 = 32;
pub const STATE_DATA: u32 = 64;
/// Die Verbindung kam nie zustande.
pub const STATE_UNOPENED: u32 = 128;

/// Für `SocketInfo::family`: nur IPv4, nur IPv6, beides
pub const FAMILY_FOUR: u32 = 0;
pub const FAMILY_SIX: u32 = 1;
pub const FAMILY_BOTH: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SocketInfo {
    pub state: u32,
    /// Warum die Verbindung zu Ende ist, als `Status`
    pub error: u32,
    /// So viele Bytes liegen zum Lesen bereit.
    pub available: u32,
    /// 1 bei TCP, 0 bei UDP
    pub stream: u32,
    pub family: u32,
    pub local: SocketAddress,
    pub peer: SocketAddress,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SocketPoll {
    pub socket: u64,
    pub wanted: u32,
    pub state: u32,
}
pub const MOST_POLLED: u32 = 1024;

/// Ereignisse für `NyuWatchSocket`, mit den Werten von Winsock
pub const EVENT_READ: u32 = 1;
pub const EVENT_WRITE: u32 = 2;
pub const EVENT_ACCEPT: u32 = 8;
pub const EVENT_CONNECT: u32 = 16;
pub const EVENT_CLOSE: u32 = 32;
pub const EVENT_ALL: u32 = 59;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct NetworkInfo {
    /// 1, wenn es eine Netzwerkkarte gibt
    pub card: u32,
    /// 0, solange sie keine Adresse hat
    pub ip: u32,
    pub mask: u32,
    pub gateway: u32,
    pub names: [u32; 2],
    /// So viele Pakete hat die Firewall von außen abgewiesen.
    pub refused: u64,
    pub mac: [u8; 8],
    /// IPv6: die Adresse nur für das eigene Netz, die übrigen, der Router und die Nameserver. Alles 0 = gibt es nicht
    pub link: [u8; 16],
    pub addresses: [[u8; 16]; 4],
    pub gateway6: [u8; 16],
    pub names6: [[u8; 16]; 2],
    /// 1, wenn der Rechner am Netz hängen will. 0: Der Benutzer hat ihn getrennt.
    pub line: u32,
    /// Die Art des Netzes wie in den Regeln: `RULE_PRIVATE` und die übrigen, aber ohne `RULE_ALLOW` und um 8 Bits nach rechts. 0 = noch nicht erkannt
    pub kind: u32,
    /// So nennt es sein Router, mit Nullen aufgefüllt
    pub name: [[u8; 8]; 5],
    /// Ist die IPv4-Adresse selbst eingetragen? 0, `ADDRESS_HERE` oder `ADDRESS_ALL`
    pub own: u32,
    /// So viele Millisekunden hat der Router noch, neue Werte zu bestätigen. 0 = es läuft keine Probe
    pub trial: u32,
    /// Seit so vielen Sekunden hat er diese Adresse.
    pub since: u64,
    /// Was für eine Karte es ist, mit Nullen aufgefüllt
    pub chip: [[u8; 8]; 4],
    /// So heißt dieser PC, und der kurze Name für alte Programme, beide mit Nullen aufgefüllt. Gilt auch ohne Karte.
    pub computer: [[u8; 8]; 8],
    pub short: [u8; 16],
    /// Die echte Adresse der Karte. In `mac` steht die, mit der sich der PC gerade zeigt.
    pub real: [u8; 8],
    /// Was für dieses Netz gewählt ist, und für alle ohne eigene Wahl: `MAC_AUTO`, `MAC_REAL` oder `MAC_RANDOM`
    pub choice: u32,
    pub choice_all: u32,
    /// 1, wenn der PC in diesem Netz seinen Namen nennt
    pub named: u32,
    /// Was darauf hindeutet, dass jemand mithört: `SIGN_ROUTERS` und so weiter. 0 heißt nur, dass nichts zu sehen ist.
    pub signs: u32,
}
/// Zwei Geräte geben sich als Router aus.
pub const SIGN_ROUTERS: u32 = 1;
/// Mitten in der Verbindung antwortet ein anderer Router.
pub const SIGN_ROUTER: u32 = 2;
/// Ein zweites Gerät verteilt Adressen.
pub const SIGN_SERVERS: u32 = 4;
/// Das Netz nennt plötzlich einen fremden Nameserver.
pub const SIGN_NAMES: u32 = 8;
/// Jemand schiebt einen Vermittler unter.
pub const SIGN_PROXY: u32 = 16;
/// Diesem PC wurde ein Stammzertifikat hinzugefügt, das nicht von NyuOS kommt.
pub const SIGN_ROOT: u32 = 32;
/// In privaten Netzen und Domänen die echte Adresse, sonst eine zufällige
pub const MAC_AUTO: u32 = 0;
pub const MAC_REAL: u32 = 1;
pub const MAC_RANDOM: u32 = 2;
impl NetworkInfo {
    pub fn computer(&self) -> &str {
        text(self.computer.as_flattened())
    }
    pub fn short(&self) -> &str {
        text(&self.short)
    }
}
fn text(bytes: &[u8]) -> &str {
    let end = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());
    core::str::from_utf8(&bytes[..end]).unwrap_or_default()
}
/// Nur in diesem Netz, oder in allen
pub const ADDRESS_HERE: u32 = 1;
pub const ADDRESS_ALL: u32 = 2;

/// Ein Stück Speicher des Programms, wie WSABUF
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SocketBuffer {
    pub length: u32,
    pub unused: u32,
    pub data: u64,
}
pub const MOST_BUFFERS: u32 = 256;

/// Aufträge, die der Kernel zu Ende bringt, während das Programm weiterläuft
pub const REQUEST_RECEIVE: u32 = 0;
pub const REQUEST_SEND: u32 = 1;
/// Verbindet einen Anschluss mit festem Port und schickt danach, was in den Puffern steht.
pub const REQUEST_CONNECT: u32 = 2;
/// Nimmt eine Verbindung in `target` an. Mit Puffern wartet er auch noch auf die ersten Daten.
pub const REQUEST_ACCEPT: u32 = 3;
/// Schaltet beide Richtungen ab.
pub const REQUEST_SHUT: u32 = 4;
/// Schickt den ersten Puffer, dann ein Stück der Datei `target`, dann den zweiten. Wo es in der Datei beginnt, steht im
/// OVERLAPPED, wie viel davon in `size`. `target` 0 = keine Datei.
pub const REQUEST_TRANSMIT: u32 = 5;
/// Für `SocketRequest::flags`: Die Daten bleiben liegen.
pub const REQUEST_KEEP: u32 = 1;
/// Erst fertig, wenn alle Puffer voll sind oder nichts mehr kommt
pub const REQUEST_ALL: u32 = 2;
/// Nach REQUEST_TRANSMIT beide Richtungen abschalten
pub const REQUEST_LEAVE: u32 = 4;
/// Nach dem Abschalten ist der Anschluss wieder frei für eine neue Verbindung.
pub const REQUEST_REUSE: u32 = 8;
/// Für `NyuBindSocket`: Was sofort klappt, kommt nicht an den Port.
pub const SKIP_PORT_ON_SUCCESS: u32 = 1;
/// Und setzt auch kein Ereignis am Anschluss selbst. Das tun wir nie.
pub const SKIP_EVENT: u32 = 2;

/// Für `NyuStartRequest`. Zeiger stehen hier als Zahlen.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SocketRequest {
    pub kind: u32,
    pub flags: u32,
    /// OVERLAPPED: Status, Bytes, frei, Ereignis. Muss auf 8 Bytes genau liegen und bis zum Ende bestehen bleiben.
    pub overlapped: u64,
    pub buffers: u64,
    pub count: u32,
    pub unused: u32,
    /// Ziel, Port 0 = keins
    pub address: SocketAddress,
    /// Hierhin kommen Absender oder Gegenseite als SOCKADDR_IN oder SOCKADDR_IN6 und deren Länge, dazu die eigene Adresse. 0 = nicht nötig
    pub from: u64,
    pub from_length: u64,
    pub local: u64,
    /// Hierhin kommt `CUT`, wenn ein Paket nicht ganz hineinpasste, sonst 0. 0 = nicht nötig
    pub cut: u64,
    pub target: u64,
    /// Für REQUEST_TRANSMIT: so viel aus der Datei, 0 = bis zum Ende
    pub size: u64,
    /// Eigener Port nur für diesen Auftrag, statt des Ereignisses und des Ports am Anschluss
    pub port: u64,
    pub key: u64,
}

/// Nummer der Netzwerkkarte, wie `iphlpapi` sie nennt
pub const NETWORK_CARD: u32 = 2;
/// MSG_TRUNC
pub const CUT: u32 = 0x100;

/// Für `NyuChangeFirewall`
pub const RULE_DENY: u32 = 0;
/// Zusammen mit den Netzen, in denen es gelten soll. Sind es mehr als bisher, muss der Benutzer es auf einer Karte des Systems bestätigen.
pub const RULE_ALLOW: u32 = 1;
pub const RULE_FORGET: u32 = 2;
/// Dazu: Es geht um Verbindungen von außen.
pub const RULE_INCOMING: u32 = 4;
pub const RULE_PRIVATE: u32 = 0x100;
pub const RULE_DOMAIN: u32 = 0x200;
pub const RULE_PUBLIC: u32 = 0x400;
/// So steht es auch in den Regeln und in `NetworkInfo`.
pub const RULE_NETS: u32 = 8;
/// Auch für `NyuChangeFirewall`, ohne Pfad: der Netzwerkverlauf des Benutzers. Aufzeichnen oder nicht, alles löschen, wie lange aufbewahren
pub const HISTORY_OFF: u32 = 0x10;
pub const HISTORY_ON: u32 = 0x11;
pub const HISTORY_CLEAR: u32 = 0x12;
pub const HISTORY_WEEK: u32 = 0x18;
pub const HISTORY_MONTH: u32 = 0x19;
pub const HISTORY_YEAR: u32 = 0x1a;
/// Ebenso: den PC trennen, wieder verbinden, und nach der Art des Netzes fragen, auf einer Karte des Systems
pub const NETWORK_OFF: u32 = 0x20;
pub const NETWORK_ON: u32 = 0x21;
pub const NETWORK_KIND: u32 = 0x22;
/// Statt des Pfads `hier` oder `alle`, dann Adresse, Maske, Router und zwei Nameserver, mit Leerzeichen dazwischen, 0.0.0.0 = keiner.
/// Ohne Text kommt die IPv4-Adresse wieder von selbst. Der Benutzer bestätigt das auf einer Karte.
pub const NETWORK_ADDRESS: u32 = 0x23;
/// Statt des Pfads der neue Name des PCs. Das dürfen Administratoren, und die Einstellungen, wenn der Benutzer es bestätigt.
pub const NETWORK_NAME: u32 = 0x24;
/// Statt des Pfads `hier` oder `alle`, dann `automatisch`, `echt` oder `zufaellig`: mit welcher Adresse der Karte sich der PC zeigt.
/// Der Benutzer bestätigt das auf einer Karte.
pub const NETWORK_MAC: u32 = 0x25;
