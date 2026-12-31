# Kernel: Netzwerk

Das Netzwerk besteht aus drei Schichten. Unten sitzt der Treiber der Karte. In der Mitte arbeitet das Paket `netz`, das die Protokolle kennt. Oben bekommen Programme Sockets, so wie sie es von Windows gewohnt sind.

```text
Programm
ws2_32                     Windows-Bibliothek für Sockets
network.rs, network/afd    Sockets und Warten im Kernel
os/netz                    TCP, UDP, IP, DNS, Firewall
virtio/net oder intel      Netzwerkkarte
```

## os/netz: Netzwerk ohne Hardware

`netz` weiß nichts vom Kernel, von Karten, von der Uhr oder vom Zufall. Das alles bekommt es von außen. So lässt es sich ohne virtuelle Maschine prüfen, sogar mit verlorenen Paketen.

| Modul | Aufgabe |
|---|---|
| `wire` | Liest und baut Pakete: Ethernet, ARP, IPv4, IPv6, UDP, TCP |
| `stack` | Hält alles zusammen und führt die Sockets |
| `tcp` | Verbindungen, Wiederholungen, Tempo |
| `dhcp` | Holt eine IPv4-Adresse vom Router |
| `manual` | Liest und schreibt selbst eingetragene Adressen |
| `ndp` | Findet Nachbarn und Adressen bei IPv6 |
| `identity` | Wählt je Netz die MAC-Adresse |
| `watch` | Sucht Anzeichen fürs Mithören |
| `dns` | Fragt zu einem Namen die Adresse ab |
| `sha256` | Rechnet den Fingerabdruck von Programmen aus |
| `ntp` | Fragt die Uhrzeit ab |
| `firewall` | Entscheidet je Paket |
| `agent` | Vergleicht, welche Ordner und Ziele im Netz ein KI-Agent darf |
| `outside` | Merkt an den Antworten, ob das Internet erreichbar ist. Eigene Pakete schickt es nie |
| `meter`, `history` | Zählen, wer wie viel überträgt |

Bei TCP steht im Kopf der Datei, welche RFCs gelten. RFCs sind die öffentlichen Normen des Internets.

Was es noch nicht gibt:

- Zerteilte Pakete werden verworfen.
- DHCP für IPv6 fehlt. Die Adresse entsteht aus dem, was der Router ankündigt.
- Bei IPv6 zählt nur ein Router.

## network.rs: die Verbindung zum Kernel

`os/kernel/src/network.rs` sucht zuerst eine Karte von virtio, dann eine von Intel. Ein eigener Thread holt Pakete ab und gibt sie an `netz`. Kommt sehr viel an, legt er kurze Pausen ein, damit der Rest des Systems weiterläuft.

Jeder Socket gehört dem Prozess, der ihn geöffnet hat. Endet der Prozess, schließt der Kernel seine Sockets. Ohne Netzwerkkarte können Programme auf demselben Rechner trotzdem miteinander reden.

## Eigene IPv4-Adresse

Normalerweise vergibt der Router die Adresse. In den Einstellungen unter „Netzwerk“, „Adapter“ kannst du sie auch selbst eintragen, für dieses Netzwerk oder für alle.

`os/kernel/src/adapter.rs` fragt vorher auf der Karte nach und probiert die Werte aus. Antwortet das Gateway nicht in 15 Sekunden, gelten wieder die alten. Erst danach merkt sich der Kernel die Adresse in `C:\Windows\Adressen.txt`. Ein Netzwerk erkennt er an seinem Router.

## Name des PCs

Der Name gehört dem Kernel. `os/kernel/src/computer.rs` liest ihn beim Start aus der Registry, unter `Tcpip\Parameters`, und hält dort alle Stellen gleich. Alles andere fragt beim Kernel nach: `hostname`, `GetComputerName` und die Anmeldung am Router. Ändern dürfen ihn nur Administratoren, und er gilt sofort.

Erlaubt sind Buchstaben ohne Umlaute, Ziffern und Bindestriche. Der kurze Name für alte Programme entsteht daraus: große Buchstaben und höchstens 15 Zeichen.

## Unerkannt in fremden Netzen

Jede Netzwerkkarte hat eine feste Adresse, die MAC-Adresse. Daran lässt sich ein PC überall wiedererkennen. In öffentlichen und unbekannten Netzen nimmt NyuOS deshalb eine zufällige und nennt seinen Namen nicht.

- Eine zufällige Adresse gilt je Netz und Tag. Mitten in einer Verbindung wechselt sie nie.
- In privaten Netzen und Domänen zeigt sich der PC mit echter Adresse und Namen.
- Steckst du ein Kabel ein, ist das Netz noch unbekannt. NyuOS fängt zufällig an und wechselt, sobald du „Privat“ wählst. Beim nächsten Mal kennt es das Netz.
- Je Netz gibt es Automatisch, Erkennbar und Unerkannt. Erkennbar heißt immer dieselbe, echte Adresse. Unerkannt heißt jeden Tag eine andere und kein Name.

Die Regeln stehen in `os/netz/src/identity.rs`, der Kernelteil in `os/kernel/src/identity.rs`. Gemerkt wird alles in `C:\Windows\Netzadressen.txt`.

Grenzen: Die Karte von virtio kann nicht nach einer anderen Adresse filtern und lässt solange alles durch. Verteilt ein Netz nur an bekannte Geräte Adressen, brauchst du dort „Erkennbar“. Täuscht jemand deinen bekannten Router samt seiner MAC-Adresse vor, bekommt er die echte Adresse zu sehen.

## Hört jemand mit?

`os/netz/src/watch.rs` und `os/kernel/src/watch.rs` suchen nach Spuren von jemandem, der sich dazwischendrängt:

| Anzeichen | Wann es zählt |
|---|---|
| Zwei Geräte antworten für den Router | Immer |
| Ein bekannter Router hat eine andere MAC-Adresse | In privaten Netzen nur im Ereignisprotokoll, dort ist es meist ein neuer Router |
| Ein zweiter Server verteilt Adressen | Wenn er andere Router oder Nameserver nennt |
| Andere Nameserver als sonst | Nicht bei einem eigenen Server im privaten Netz |
| Neuer Proxy | Aus einem öffentlichen Netz oder neu in der Registry |
| Neues Stammzertifikat | Wenn es nicht von NyuOS kommt |

Ein eigener Nameserver im privaten Netz, zum Beispiel mit einer Sperrliste, ist nie ein Anzeichen. Lieber fehlt eine Meldung, als dass viele falsche kommen.

Wer nur still mitliest, hinterlässt keine Spuren. Ist nichts aufgefallen, steht da „Niemand hört mit“, und klein darunter dieser Hinweis. Nameserver über IPv6 prüft NyuOS noch nicht.

## AFD: Warten auf viele Verbindungen

Server und Browser warten auf viele Verbindungen zugleich. Unter Windows geht das über das Gerät `\Device\Afd`. Manche Programme sprechen es direkt an, ohne den Umweg über die übliche Bibliothek. Deshalb gibt es dieses Gerät auch in NyuOS, in `os/kernel/src/network/afd.rs`. Es meldet im Hintergrund, sobald sich an einem Socket etwas tut.

Senden und Empfangen im Hintergrund erledigt `os/kernel/src/network/requests.rs`.

## Firewall

Alle Pakete kommen an der Firewall vorbei, in beide Richtungen. Sie sitzt an zwei Stellen: `os/netz/src/firewall.rs` entscheidet über Pakete, `os/kernel/src/firewall.rs` kennt die Regeln und fragt dich. Eigene Regeln nach Port und Adresse stehen in `filter.rs` und `firewall/filters.rs` daneben.

| Richtung | Regel |
|---|---|
| Nach außen | Erst, wenn du es dem Programm erlaubt hast |
| Antworten von außen | Kommen herein, wenn das Programm vorher gefragt hat |
| Neue Verbindungen von außen | Zu, bis du es eigens erlaubst. Und auch dann nur aus dem eigenen Netz |
| Auf demselben Rechner | Erlaubt, außer für Programme in einer Sandbox |

### Für wen eine Erlaubnis gilt

- Sie gilt für eine Datei mit genau diesem Inhalt. Geprüft wird das mit SHA-256, einer Art Fingerabdruck. Ein ausgetauschtes Programm muss neu fragen.
- Sie gilt je Art des Netzes: privat, Domäne oder öffentlich. Ein unbekanntes Netz zählt als öffentlich.
- Wechselst du das Netz, gelten sofort die anderen Regeln, auch für laufende Programme.
- Hat ein Programm in ein anderes eingegriffen, brauchen beide eine Erlaubnis. So kann sich keins hinter einem erlaubten verstecken.

### Wie gefragt wird

Die Frage zeichnet der Kernel. Kein Programm kann sie selbst beantworten. Solange du nicht geantwortet hast, hängt die Verbindung. Die Einstellungen dürfen Erlaubnisse wegnehmen. Eine neue gibt es immer nur über so eine Karte. Nur Teile des Systems, die der Kernel selbst startet, dürfen ohne Frage nach draußen, zum Beispiel der Abgleich der Uhr.

Kann der Kernel die Regeln nicht lesen, darf niemand nach draußen. Im Zweifel ist also zu und nicht offen.

### Eigene Regeln

Im Admin Center legst du Regeln nach Programm, Port, Protokoll, Adresse und Netz an. Entschieden wird in dieser Reihenfolge:

1. Passt eine Regel, die blockiert, ist Schluss.
2. Steht das Netz auf „alles von außen zu“, kommt von außen nichts herein, auch nicht mit einer Regel.
3. Hat das Programm von dir ein Nein, bleibt es dabei. Keine Regel hebt das auf.
4. Passt eine Regel, die erlaubt, geht es durch.
5. Sonst gilt, was du dem Programm erlaubt hast. Zu neuen Programmen fragt NyuOS dich, oder es blockiert sie, wenn du das für dieses Netz so eingestellt hast.

- Strenger wird es sofort. Alles, was mehr durchlässt als vorher, gilt erst nach einem Ja auf der Karte vom Kernel.
- Ändern kann die Regeln nur das Admin Center (`NyuOrderFirewall`). Sie liegen in `C:\Windows\Firewall-Regeln.txt`, da kommt kein Programm heran.
- Eine Regel, die ein Programm erlaubt, gilt für genau diese Datei. Nach einem Update musst du sie einmal bestätigen.
- Lassen sich die Regeln nicht lesen, bleibt von außen alles zu.

## Verlauf

`history.rs` merkt sich je Konto, welches Programm mit wem wie viel übertragen hat. Was übertragen wurde, steht dort nicht. Der Verlauf bleibt auf dem Rechner, lässt sich abschalten und ist nur in den Einstellungen zu sehen.

## Uhrzeit

`clock.rs` gleicht die Uhr über das Internet ab. Kann der Server NTS, sind seine Antworten gesichert. NTS ist NTP mit Prüfung der Echtheit. Den Schlüssel dafür holt ein eigenes Programm in einer Sandbox. Es kann die Uhr selbst nicht stellen.

Ging es mit einem Server schon einmal gesichert, dürfen Antworten ohne Unterschrift die Uhr nur noch wenig verstellen und nie vor die letzte gesicherte Zeit. Das gilt auch nach einem Neustart. Sonst könnte jemand NTS blockieren und mit einer falschen Uhrzeit abgelaufene Zertifikate wieder gültig machen.

## Wenn du hier etwas änderst

- Neues am Protokoll gehört nach `os/netz`, mit einem Test in `os/netz/src/tests`.
- Pakete aus dem Netz sind feindlich. Prüfe jede Länge, bevor du liest.
- Jede Warteschlange braucht eine Obergrenze. Sonst füllt jemand von außen den Speicher.
- Nimm in Tests und Beispielen nur Namen wie `example.com` und Adressen aus den Netzen für Dokumentation, zum Beispiel `192.0.2.1`.
