# Kernel: Geräte

Der Kernel hat nur wenige eigene Treiber. Sie reichen für eine virtuelle Maschine. Auf echten PCs ist NyuOS kaum getestet.

| Bereich | Was geht |
|---|---|
| Datenträger | virtio, dazu ein Laufwerk im Arbeitsspeicher |
| Netzwerk | virtio und einige Karten von Intel |
| Grafik | virtio, sonst das Bild der Firmware |
| Ton | HD Audio, nur Ausgabe |
| USB | Tastaturen, Mäuse und Verteiler an xHCI |
| Ohne USB | Tastatur und Maus über PS/2 |

Für Festplatten und SSDs echter PCs, also NVMe und SATA, gibt es noch keinen Treiber. Dort läuft NyuOS deshalb nur vom Laufwerk im Arbeitsspeicher. WLAN und 3D auf echten Grafikkarten fehlen ebenfalls.

## Geräte finden: PCI und ACPI

Fast alle Geräte hängen am PCI-Bus. `pci.rs` fragt ihn ab und liefert Hersteller, Art und Adressen jedes Geräts.

ACPI sind Tabellen der Firmware, die den Rest beschreiben. `acpi.rs` liest daraus die Prozessorkerne, die Verteilung der Interrupts und wie man den PC ausschaltet. ACPI enthält auch kleine Programme in einer eigenen Sprache. Die führt der Kernel nicht aus, er sucht darin nur die Werte zum Ausschalten.

## Interrupts: APIC

Mit einem Interrupt meldet ein Gerät, dass es etwas zu tun gibt. `apic.rs` leitet diese Meldungen an den ersten Prozessorkern. Dort passiert nur das Nötigste, die Arbeit macht danach ein Thread. Auch der Zeitgeber für den Scheduler sitzt hier.

## Ton: HD Audio

`sound.rs` ist der Mischer, `sound/hda.rs` der Treiber für die Karte. HD Audio ist ein offener Standard, nach dem fast jeder PC seinen Ton ausgibt.

- **Form:** Der Kernel kennt nur eine: 48000 Paare in der Sekunde, links und rechts, je 16 Bit. Alles andere rechnen die Windows-Bibliotheken vorher um, siehe `os/windows/sysmisc/src/sound`.
- **Mischen:** Jedes Programm öffnet eigene Ströme und schreibt hinein. Ein Thread mit hohem Vorrang legt alle 10 ms ein neues Stück zusammen und hält der Karte 30 ms voraus. Spielt eine Sekunde lang niemand etwas, ruht die Karte.
- **Karte:** Der Treiber sucht von jedem Ausgang aus den Weg zurück zu einem Wandler und öffnet ihn. Was die Karte dabei antwortet, wird geprüft, bevor es jemand benutzt.
- **Klänge des Systems:** `sound/events.rs` spielt sie. Wer einen auslöst, legt nur einen Auftrag ab, ein eigener Thread liest die Datei mit den Rechten des Benutzers. Welche Anlässe es gibt und wo Änderungen stehen, zeigt `os/nt/src/sounds.rs`. Die Orte in der Registry sind dieselben wie bei Windows. Die Aufnahmen liegen als FLAC in `klaenge/`, beim Bauen macht `os/klaenge.py` daraus WAV-Dateien.
- **Ausprobieren:** Der Test `ton` spielt drei bekannte Töne und mehrere Klänge des Systems. QEMU nimmt alles auf, und `run.py` vergleicht es.
- **Aufnehmen:** `sound/ear.rs` verteilt, was vom Mikrofon kommt, an alle, die zuhören. Die Karte nimmt nur auf, solange jemand zuhört. Hat die Karte, die spielt, kein Mikrofon, sucht der Kernel es an den anderen Tonkarten. `hearing.rs` entscheidet, wer etwas hört. Alle anderen bekommen Stille im gleichen Takt, ein Programm merkt also nicht, dass es nichts darf.

HDMI, USB-Kopfhörer und Bluetooth gehen noch nicht.

## virtio

virtio ist eine Norm für Geräte, die es nur in virtuellen Maschinen gibt. QEMU bringt sie mit.

- **Datenträger** (`virtio.rs`): Mehrere Aufträge laufen gleichzeitig. Das Gerät schreibt nur in eigene Puffer des Treibers, nie direkt in fremden Speicher. Antwortet es zu lange nicht, gilt es als gestört.
- **Netzwerk** (`virtio/net.rs`)
- **Grafik** (`virtio/gpu.rs`): Der Kernel zeichnet in den Speicher und sagt der Karte, welche Teile sich geändert haben. Die holt sie sich dann. Mehrere Bildschirme gehen auch. 3D steht unter [Grafikkarte](Kernel-Grafikkarte.md).

Der Kernel prüft auch, was ein Gerät antwortet. Falsche Angaben dürfen ihn nicht zum Absturz bringen.

## Bildschirm ohne virtio

Gibt es keine Grafikkarte von virtio, zeichnet der Kernel in den Bildspeicher, den die Firmware eingerichtet hat. Die Auflösung steht dann seit dem Start fest. Ein Treiber für Grafikkarten echter PCs fehlt noch.

## USB

`usb.rs` kümmert sich um die Geräte, `usb/xhci.rs` um den Controller. xHCI ist die Bauart, die alle neueren PCs haben. Ältere Controller gehen nicht.

- Tastaturen und Mäuse funktionieren, auch hinter mehreren Verteilern.
- An- und Abstecken geht im laufenden Betrieb.
- USB-Sticks erkennt der Kernel noch nicht als Laufwerk.
- Was ein Gerät über sich schreibt, wird geprüft. Ein USB-Gerät kann schließlich jeder bauen.

## Netzwerkkarten von Intel

`intel.rs` kennt zwei Familien:

| Familie | Karten |
|---|---|
| Ältere | 82574, 82583, I217 bis I219 |
| Neuere | 82576, I350, I210, I211, I225, I226 |

Geprüft sind bisher nur der 82574L und der 82576, beide in QEMU. Hast du eine der anderen Karten in einem PC, freuen wir uns über einen Bericht an ideas@nyuos.de.

Geplant: Karten von Realtek und Broadcom, dazu das WLAN von Broadcom.

## Eingabe

`keyboard.rs` und `mouse.rs` lesen PS/2, das virtuelle Maschinen und manche Laptops benutzen. USB landet an derselben Stelle. Fenster merken also nicht, woher eine Taste kommt. In einer virtuellen Maschine kann die Maus ihre genaue Stelle melden. Dann bleibt der Zeiger nicht im Fenster gefangen.

## Geräte-Manager

`devices.rs` sammelt für das Admin Center alle Geräte von PCI, USB und PS/2. Ein Treiber meldet sein Gerät mit `claim()` aus `pci.rs`, sonst steht es dort ohne Treiber.

Netzwerkkarten, USB-Tastaturen und USB-Mäuse lassen sich ausschalten. Das darf nur das Admin Center, und es fragt vorher auf der Karte nach. Was aus ist, steht in `C:\Windows\Ausgeschaltet.txt` und bleibt auch nach einem Neustart aus. Die einzige Tastatur bleibt immer an.

## Ausschalten

`power.rs` bittet erst die Programme, sich zu schließen. Bleibt eins offen, fragt eine Karte nach. Danach schreibt der Kernel alle Datenträger zu Ende und schaltet den PC über ACPI aus. Geht das nicht, sagt er dir, dass du selbst ausschalten kannst.

## Einen Treiber ergänzen

1. Schau dir `intel.rs` an. Dort siehst du alles an einem Beispiel.
2. Such dein Gerät mit `pci.rs` und ruf `claim()` auf, sobald es läuft.
3. Trau dem Gerät nicht. Prüfe jede Länge und jede Nummer, die es liefert, und warte nie ohne Zeitgrenze.
4. Gib ihm nur Speicher, der sonst niemandem gehört.
5. Netzwerkkarten erfüllen das Trait `Card` aus `network.rs`. Ein Trait ist in Rust eine Liste von Fähigkeiten, die ein Typ haben muss.
6. Kann QEMU das Gerät nachbilden, ergänze einen Test in `os/run.py`.

Halte dich an öffentliche Datenblätter. Code aus fremden Treibern darf nur hinein, wenn seine Lizenz passt, siehe [Mitmachen](Mitmachen.md).
