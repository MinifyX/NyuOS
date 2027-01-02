# Kernel: Sicherheit

Diese Seite erklärt Entwicklern, wie der Kernel Programme voneinander und von sich selbst trennt. Was das für dich als Nutzer heißt, steht unter [Sicherheit und Datenschutz](Sicherheit-und-Datenschutz.md).

NyuOS ist jung und nicht von außen geprüft. Hast du eine Lücke gefunden, schreib bitte an security@nyuos.de und nicht öffentlich.

## Tokens: wer bist du?

Jeder Prozess hat ein Token. Darin steht, für wen er läuft und was er darf. Der Code steht in `os/kernel/src/security.rs`, das Format ist das öffentlich beschriebene von Windows.

| Teil | Bedeutung |
|---|---|
| Benutzer und Gruppen | Wer du bist und wozu du gehörst |
| Privilegien | Einzelne Sonderrechte. Man kann sie abgeben, aber nie dazubekommen |
| Integritätsstufe | Wie weit dem Programm vertraut wird |
| Einschränkungen | Jeder Zugriff muss zusätzlich auch mit ihnen allein erlaubt sein |
| Container | Die Sandbox, falls es in einer läuft |

## Zugriffslisten

An Objekten wie Dateien, Prozessen und benannten Ereignissen hängt eine Liste, wer was darf. Der Kernel geht sie der Reihe nach durch. Steht ein Verbot weiter vorn, gewinnt es. Eine leere Liste lässt niemanden hinein. Fehlt die Liste ganz, darf jeder hinein, außer Containern. Kennt der Kernel einen Eintrag nicht, lehnt er die ganze Liste ab. Sonst könnte er ein Verbot übersehen.

## Integritätsstufen

| Stufe | Wer sie hat |
|---|---|
| Niedrig | Programme in einer Sandbox |
| Mittel | Normale Programme, auch bei Administratoren |
| Hoch | Programme, denen du Administratorrechte gegeben hast |
| System | Das System selbst |

Ein Programm darf nichts verändern, was über ihm steht, auch nicht beim selben Benutzer. Ein Prozess kann seine Stufe senken, aber nicht anheben.

Will ein Programm Administratorrechte, zeichnet der Kernel die Frage selbst, siehe `os/kernel/src/rights.rs`. Solange sie zu sehen ist, bekommt kein Programm Eingaben. Antworten zählen erst kurz nachdem sie gezeichnet ist, damit niemand blind etwas erlaubt. Ohne Antwort heißt es nach einer Weile nein.

## AppContainer

Ein AppContainer ist die strengste Sandbox. Das Programm darf nur, was die Zugriffsliste ausdrücklich dem Container erlaubt, und nie mehr als der Benutzer.

- Heraus kommt es nicht, auch nicht in einen anderen Container.
- Namen von Objekten hat es in einem eigenen Bereich.
- Ins Netz darf es nur mit der passenden Fähigkeit. Andere Programme auf demselben Rechner erreicht es über das Netz nie.

NyuOS nutzt das auch für eigene Teile, die fremde Daten lesen: die Vorschau von Dateien, den Virenschutz, das Programm, das den Schlüssel für die Uhrzeit holt, und das, das nach zurückgezogenen Zertifikaten fragt.

## Schutzregeln

Programme können sich selbst oder ihren Kindern Dinge verbieten. Unter Windows heißen sie Mitigation Policies. Browser nutzen das für ihre Tabs. Regeln kommen nur dazu, keine lässt sich zurücknehmen. Der Code steht in `os/kernel/src/rules.rs`.

| Regel | Wirkung |
|---|---|
| Kein neuer Code | Ausführbarer Speicher entsteht nur noch durch das Laden von Dateien |
| Strenge Handles | Ein falsches Handle löst eine Ausnahme aus, nicht nur einen Fehlercode |
| Keine Fensteraufrufe | Der ganze Teil für Fenster ist gesperrt |
| Nur Bibliotheken des Systems | Fremde lassen sich nicht laden |
| Keine Bibliotheken niedriger Stufe | Was ein Programm aus einem Container geschrieben haben könnte, lässt sich nicht laden |
| Kein Speculative Store Bypass | Das Programm läuft mit SSBD, falls die CPU es kann |
| Keine Kinder | Es darf keine Prozesse starten |

Dass Daten nicht ausführbar sind, gilt immer. Dafür braucht es keine Regel.

## Virenschutz

Der Virenschutz besteht aus zwei Teilen. Der Kernel entscheidet, wann geprüft wird, und hält Programme an. Die Dateien untersucht ein eigener Dienst, `virenschutz.exe`.

Dateien aus dem Internet zu zerlegen ist riskant. Deshalb steckt der Dienst in einem Container ohne Netz. Er bekommt den Inhalt, aber keine Dateinamen. Greift ein anderes Programm in ihn ein, vertraut der Kernel ihm nicht mehr und startet ihn neu.

- Gefragt wird der Dienst vor dem Laden von Code und nach dem Schreiben einer Datei. Das Ergebnis gilt, bis sich der Inhalt ändert.
- Ohne Ergebnis startet nichts Fremdes. Kommt der Dienst voran, wartet der Kernel, auch bei großen Dateien. Programme von NyuOS selbst starten immer.
- Funde kommen verschlüsselt in die Quarantäne. Programme, die daraus laufen, werden beendet. Funde unter den Systemdateien werden nur gemeldet.
- `os/kernel/src/shield/behavior.rs` achtet auf Verhalten. Verschlüsselt ein Programm massenhaft Dateien oder spricht es viele Geräte an, wird es angehalten und du wirst gefragt. Dasselbe gilt, wenn ein unbekanntes Programm ohne Fenster lange die CPU auslastet.
- Geschützte Ordner kannst du einschalten. Dann schreiben dort nur das System und Programme, die du erlaubt hast.
- Lockern lässt sich das alles nur in den Einstellungen und mit Administratorrechten.

Signaturen für bekannte Schädlinge fehlen noch. Der Virenschutz erkennt also vor allem Verhalten.

## Unterschriften und Zertifikate

Der Kernel prüft Unterschriften unter Programmen selbst, siehe `os/kernel/src/signature.rs` und die Kiste `os/zert`. Ob ein Aussteller ein Zertifikat zurückgezogen hat, muss jemand im Netz nachfragen. Das macht `widerruf.exe` in einem Container.

- Es bekommt vom Kernel den Weg vom Zertifikat bis zum Stammzertifikat und fragt nur bei bekannten Stammzertifikaten nach. Sonst könnte ein Programm so an der Firewall vorbei etwas verschicken.
- `os/kernel/src/revocation.rs` merkt sich die Antworten im Arbeitsspeicher. Es dürfen nur wenige zugleich fragen.
- Unklares heißt immer „unbekannt“, nie „gut“.
- Zwei Listen sagen, wem NyuOS glaubt: eine bei Verbindungen, die andere bei Programmen, Paketen und Zeitstempeln. In der zweiten steht bei jedem Aussteller, wofür er bürgt.
- Programme fragen mit `NyuCheckRevoked`. Bequemer geht es mit `revoked` in `os/windows/secure`.

Welchen Ausstellern NyuOS bei Programmen glaubt, steht im Microsoft Trusted Root Program. Von dort kommen zwei Listen: Aussteller mit ihren Regeln (`authroot.stl`) und gesperrte Zertifikate (`disallowedcert.stl`).

- Die erste gilt nur für Programme und Zeitstempel. Bei verschlüsselten Verbindungen gilt weiter die Liste von Mozilla. Die Sperrliste gilt überall. Lässt sie sich nicht lesen, gilt gar kein Zertifikat.
- NyuOS bringt eine Fassung mit und holt einmal am Tag die neue. Das macht `aussteller.exe` in einem Container.
- Ob eine Liste wirklich von Microsoft und neuer ist, prüft der Kernel selbst, siehe `os/kernel/src/authorities.rs` und `os/zert/src/lists.rs`. Eine ältere nimmt er nie an.
- Abschalten geht wie bei Windows: `DisableRootAutoUpdate` = 1 unter `HKLM\Software\Policies\Microsoft\SystemCertificates\AuthRoot`.
- Laufende Programme lesen neue Listen erst nach einem Neustart des Programms, der Kernel sofort.

## Pakete

Pakete (MSIX) installiert nur der Kernel, siehe `os/kernel/src/packages.rs`. Ein Programm kann mit `NyuChangePackage` darum bitten.

- `paketdienst.exe` liest das Archiv, nicht der Kernel. Es darf nicht ins Netz und führt nichts aus dem Paket aus.
- Der Kernel zeigt eine Karte mit Hersteller und Rechten. Nach dem Ja installiert er nur ein Paket mit genau dieser Unterschrift. Wer die Datei inzwischen tauscht, erreicht nichts.
- In `C:\Programme\WindowsApps` schreibt nur das System, auch kein Administrator.
- Unterschriften aus dem Microsoft Store gelten. In ihren Zertifikaten steht eine eigene Liste der erlaubten Zwecke (1.3.6.1.4.1.311.21.10). `zert` liest sie streng: Ein Zertifikat darf nur, was beide Listen erlauben, und eine beschädigte oder doppelte Liste macht es ungültig.
- Als Hersteller steht in solchen Zertifikaten nur eine Nummer. Die Karte zeigt dann den Namen aus dem Manifest, und daneben, dass Microsoft ihn bestätigt.
- Namen für die Konsole liegen in `C:\Programme\WindowsApps\Namen`. Der Ordner steht als letzter in `Path`, ein Paket kann also keinen Befehl des Systems ersetzen.

## Programmen neuen Code verbieten

Ein Programm kann sich selbst verbieten, Code zu erzeugen (`ProcessDynamicCodePolicy`). Erlaubt es dabei Ausnahmen, darf ein Thread sich mit `ThreadDynamicCodePolicy` selbst ausnehmen, sonst keiner.

Für `.msi` gibt es keinen eigenen Dienst. `msiexec.exe` installiert selbst (`os/windows/msi`, die Regeln stehen in `os/msi`), mit den Rechten dessen, der es startet.

- Reichen die nicht, startet es sich über die Karte für Administratorrechte noch einmal. Alles, was der zweite Prozess tun soll, steht auf seiner Befehlszeile und damit auf der Karte.
- Dort steht auch die Prüfsumme des Pakets. Gearbeitet wird mit einer Kopie in `C:\Windows\Installer`, wo nur Administratoren schreiben. Passt sie nicht zur Prüfsumme, endet die Installation.
- Archive neben dem Paket sind von der Prüfsumme nicht erfasst. Liegt das Paket in einem Ordner, in den andere schreiben, können sie diese Archive tauschen.
- Die Fenster eines Pakets laufen ohne diese Rechte. Was jemand darin wählt, steht danach ausgeschrieben auf der Karte.
- Bibliotheken aus dem Paket laufen in einem eigenen Prozess, mit denselben Rechten wie die Installation. Ruft ein Fenster sie auf, sind es nur die des Benutzers. Skripte lehnt NyuOS ab.
- Wege mit `..`, Gerätenamen und Netzwerkordner sind als Ziel verboten. Dateien von NyuOS ersetzt und löscht kein Paket.
- Wer keine Administratorrechte hat, kann nur für sich allein installieren. Die Einträge dafür liegen in `HKEY_CURRENT_USER`.

## Schutz in der CPU

Was davon läuft, entscheidet `os/kernel/src/cpu.rs` beim Start. Umgehungen für Fehler der CPU kommen nur dazu, wenn die CPU sie braucht, denn sie kosten Tempo.

| Schutz | Wogegen |
|---|---|
| KASLR | Der Kernel liegt bei jedem Start woanders. Ein Angreifer muss die Adresse erst herausfinden |
| W^X | Daten lassen sich nicht ausführen, Code lässt sich nicht ändern |
| SMEP | Der Kernel führt nie Code aus einem Programm aus |
| SMAP | Der Kernel greift nur dort auf Programmspeicher zu, wo er es ausdrücklich will |
| UMIP | Programme können Adressen einiger Kernel-Tabellen nicht auslesen |
| Getrennte Seitentabellen | Meltdown |
| IBRS, IBPB, STIBP | Spectre, Variante 2 |
| `lfence` nach Prüfungen | Spectre, Variante 1 |
| SSBD, solange ein eingesperrtes Programm läuft | Spectre, Variante 4 |
| IBPB und gefüllter Rücksprungstapel bei jedem Eintritt | Retbleed und SRSO auf AMD Zen 1 bis 4 |
| `verw` vor der Rückkehr | Reste in Puffern der CPU (MDS) |
| Schalter bei AMD Zen 2 | Reste in breiten Registern (Zenbleed). Gegen Downfall bei Intel hilft nur neue Firmware, fehlt sie, steht es im Protokoll |

SMEP, SMAP und UMIP gibt es nur, wenn die CPU sie kann. Der Schutz gegen Retbleed und SRSO lief am 1.1.2027 zum ersten Mal auf einem echten AMD-Rechner (Familie 19h): NyuOS startet damit bis zum Schreibtisch. Wie gut er Angriffe abhält und wie viel Tempo er kostet, ist dort noch nicht gemessen. Ob er an ist, steht beim Start in den Meldungen des Kernels. Fehlt der CPU dafür neuer Microcode, steht es dort auch, dann hilft ein BIOS-Update. Können sich zwei Threads auf demselben Kern gegenseitig belauschen, lässt der Kernel den zweiten ganz aus.

## Zufall

`random.rs` erzeugt Zufall mit ChaCha20. Der Startwert kommt aus CPU, Firmware und Taktzähler. Nach jedem Block wechselt der Schlüssel. Auch wer später den Speicher liest, kann frühere Werte nicht nachrechnen.

## Worauf du achten musst

- Frag nach dem Token des Aufrufers, nie nur nach seinem Prozess. Ein Thread kann für jemand anderen handeln.
- Neue Objekte mit Namen brauchen eine Zugriffsliste.
- Neue Dateien, die nur dem Kernel gehören, müssen in `os/kernel/src/fat/tree.rs` für Programme gesperrt werden.
- Fragen an den Nutzer zeichnet der Kernel. Wie viele es sein dürfen, braucht eine Grenze. Sonst drückt jemand irgendwann aus Ärger auf Ja.
