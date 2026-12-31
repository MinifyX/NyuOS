# Fragen und Antworten

## Was ist NyuOS?

Ein eigenes Betriebssystem, das Windows-Programme ausführt. Kernel, Oberfläche und Windows-Bibliotheken sind selbst geschrieben.

## Kann ich es schon ausprobieren?

Ja, wenn dir ein paar Befehle im Terminal nichts ausmachen. Einen fertigen Download gibt es noch nicht, du baust es aus dem Quelltext. Wie das geht, steht unter [Ausprobieren](Ausprobieren.md). Für den Alltag ist es noch nicht gedacht.

## Kann ich es auf meinem PC installieren?

Nein. Du kannst es von einem USB-Stick starten, dann läuft es nur im Arbeitsspeicher. Auf echten PCs ist es kaum getestet.

## Kann ich von Windows oder vom Mac umsteigen und meine Daten mitnehmen?

Noch nicht. Geplant sind drei Wege:

- **Alte Festplatte anstecken:** NyuOS liest deine Daten beim Einrichten von der Windows-Platte und ändert dort nichts. Bei BitLocker (der Verschlüsselung von Windows) brauchst du den Wiederherstellungsschlüssel, oder du schaltest BitLocker vorher aus.
- **Übers eigene Netz:** Der alte Rechner läuft noch und schickt alles per LAN oder WLAN. Das braucht weder Internet noch ein Konto und geht auch vom Mac.
- **Auf demselben PC:** Ein kleines Programm für Windows richtet NyuOS daneben ein. Windows bleibt, bis du es selbst entfernst.

Dateien, Fotos und Lesezeichen sollen mitkommen. Installierte Programme lassen sich nicht einfach kopieren, die soll NyuOS aus einer Liste neu installieren.

## Laufen alle Windows-Programme?

Nein, und das wird auch nie so sein. Viele kleinere Programme laufen schon, und sechs Browser zeigen Seiten und spielen Videos ab. Programme mit eigenen Treibern bleiben außen vor. Was gerade geht, steht unter [Was läuft](Was-laeuft.md).

## Laufen Spiele?

Noch nicht. Es fehlt vor allem 3D-Grafik. Spiele, die ein Anti-Cheat im Kernel verlangen, laufen nur, wenn der Hersteller mitmacht. NyuOS umgeht so etwas nicht. Geplant ist ein Weg ohne Kernel: NyuOS schützt das Spiel selbst und beantwortet dem Anti-Cheat feste Fragen. Es sitzt dann nicht mehr so tief wie ein Rootkit.

## Ist das ein Linux?

Nein. NyuOS hat einen eigenen Kernel.

## Was ist der Unterschied zu Wine und ReactOS?

Wine führt Windows-Programme auf einem anderen System aus, meist auf Linux. ReactOS baut Windows möglichst genau nach, samt Treibern. NyuOS will Windows-Programme ausführen, geht beim System darunter aber eigene Wege, etwa bei Oberfläche, Firewall und Rechten.

## Steckt Code von Microsoft darin?

Nein. NyuOS liefert keine Dateien von Microsoft mit und benutzt keinen durchgesickerten Quelltext. Die Regeln stehen unter [Mitmachen](Mitmachen.md).

## Werde ich beobachtet?

Nein. Es gibt kein Tracking und keine Werbung. Mehr steht unter [Sicherheit und Datenschutz](Sicherheit-und-Datenschutz.md).

## Brauche ich noch einen Virenscanner?

NyuOS hat einen eigenen Schutz, aber noch ohne Erkennungslisten für echte Viren. Starte deshalb nur Programme, denen du vertraust.

## Kann ich Programme restlos entfernen?

Noch nicht. NyuOS schreibt bei erkannten Installationen schon mit, was angelegt und geändert wird. Geplant: Damit lässt sich später alles davon wieder entfernen.

## Kostet es etwas?

Nein. NyuOS ist freie Software unter der GPL. Du darfst es nutzen, ändern und weitergeben.

## Gibt es die Apps auch für Windows?

Als erste ist NyuPhotos dafür in Arbeit. Ein fertiges Setup gibt es noch nicht, du kannst sie aber [selbst bauen](https://github.com/MinifyX/NyuPhotos). Geplant: weitere Apps.

## Wer steckt dahinter?

Mini. Er entscheidet, was gebaut wird und wie es aussieht. Fast den ganzen Code schreibt die KI Claude.

## Wo melde ich Fehler und Ideen?

An [ideas@nyuos.de](mailto:ideas@nyuos.de). Sicherheitslücken bitte an [security@nyuos.de](mailto:security@nyuos.de) und nicht öffentlich.
