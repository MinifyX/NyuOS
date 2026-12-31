# Sicherheit und Datenschutz

Diese Seite erklärt, was NyuOS für dich schützt und wo der Schutz noch Lücken hat. Wie es innen funktioniert, steht unter [Sicherheit im Kernel](Kernel-Sicherheit.md).

NyuOS ist jung und von niemandem außerhalb geprüft. Verlass dich noch nicht mit wichtigen Daten darauf.

## Konten

- Jeder Benutzer hat eigene Ordner unter `C:\Benutzer`.
- Das erste Konto ist Administrator und hat erst einmal kein Kennwort. Setz eins, wenn andere an den Rechner kommen.
- Dein Kennwort steht nirgends im Klartext. Gespeichert ist nur ein Wert, aus dem es sich nur sehr mühsam erraten lässt.
- Ab dem fünften falschen Versuch musst du warten, jedes Mal länger, bis zu fünf Minuten.
- Eine PIN gibt es zusätzlich, wenn dein Konto ein Kennwort hat. Sechs Zeichen oder mehr sind empfohlen, vier gehen nach einem Hinweis auch. Einfache wie 1234 oder 123456 nimmt NyuOS nicht. Sie gilt nur auf diesem Rechner und erst, wenn du dich seit dem Einschalten einmal mit dem Kennwort angemeldet hast. Damit es mit der letzten Ziffer aufgeht, merkt sich NyuOS, wie lang die PIN ist, und jeder sieht das am Ring. Der Schalter „PIN ohne Eingabetaste“ stellt das ab.
- Programme können kleine Geheimnisse mit deinem Kennwort verschlüsseln lassen. Setzt jemand anderes dein Kennwort zurück, sind diese Geheimnisse verloren.

Geplant: Anmelden mit Finger, Gesicht und Sicherheitsschlüssel.

## Wenn ein Programm mehr Rechte will

Programme laufen mit normalen Rechten, auch bei Administratoren. Will eins mehr, wird der Desktop dunkel und eine Karte fragt dich. Kein Programm kann diese Karte sehen oder für dich anklicken.

Auf der Karte steht, welches Programm fragt, was es vorhat und wer es unterschrieben hat. Bei „Niemand hat dieses Programm unterschrieben“ solltest du genau hinschauen. Kennt NyuOS das Programm nicht, musst du „Ja“ eintippen. Ist dein Konto kein Administrator, muss einer sein Kennwort eingeben.

Antwortest du zwei Minuten lang nicht, gilt das als Nein. Nach dem dritten Nein darf das Programm zehn Minuten lang nicht mehr fragen.

## Dein Browser bleibt dein Browser

Womit sich Links öffnen, wählst du in den Einstellungen unter „Standardprogramme“. Nur dort lässt es sich ändern. Ein anderes Programm kann sich nicht selbst eintragen, auch nicht mit Administratorrechten.

Manche Programme öffnen Links so, dass immer Edge aufgehen soll. NyuOS öffnet sie trotzdem in dem Browser, den du gewählt hast. Startet ein Programm Edge direkt, geht Edge auf.

Für Dateien gilt dasselbe: Hast du für `.pdf` oder `.html` ein Programm gewählt, bleibt es dabei, auch wenn sich ein neu installiertes dafür einträgt. Ändern kannst du es in den Einstellungen, in den Eigenschaften einer Datei oder mit „Öffnen mit“ und dem Häkchen „Immer“. Hast du noch nichts gewählt, darf sich ein Programm als Vorschlag eintragen.

## Firewall

- Will ein Programm zum ersten Mal ins Internet, fragt NyuOS dich. Nur eigene Programme von NyuOS wie `curl` und `ssh` dürfen ohne Frage hinaus.
- Will es Verbindungen von außen annehmen, fragt es noch einmal extra. Ohne dein Ja erreicht es niemand.
- Für private, öffentliche und Firmennetze gelten eigene Regeln. Ein unbekanntes Netz behandelt NyuOS wie ein öffentliches.
- Eine Erlaubnis gilt für genau diese Programmdatei. Ändert sich die Datei, fragt NyuOS wieder.

Erlaubte Programme und den Verlauf der Verbindungen findest du in den Einstellungen unter „Netzwerk“. Den Verlauf kannst du löschen oder abschalten. Dort trennst du auch die Verbindung.

Willst du es genauer, geht es im Admin Center unter „Firewall“ nach Port, Protokoll und Adresse. Wie das geht, steht unter [Bedienung](Bedienung.md).

## Mikrofon

- Will ein Programm zum ersten Mal zuhören, fragt NyuOS dich. Ohne dein Ja hört es nur Stille.
- Die Antwort gilt für dein Konto und genau diese Programmdatei. Ändern kannst du sie in den Einstellungen unter „Ton“ und „Mikrofon“.
- Solange ein Programm zuhört, steht neben der Uhr ein Mikrofon. Das zeichnet der Kernel, kein Programm kann es verstecken.

## Bildschirmfotos

- Ein Bild vom ganzen Bildschirm bekommt nur das mitgelieferte „Bildschirmfoto“, und nur dein Tastendruck oder ein Klick darin löst es aus.
- Fenster, die sich schützen, etwa bei Passwortmanagern, sind darauf schwarz oder fehlen. Den Sperrbildschirm und die Frage nach Administratorrechten kann niemand aufnehmen.
- Geschwärztes ist nach dem Speichern und Kopieren wirklich weg. Verpixelte Schrift lässt sich manchmal zurückrechnen, nimm für Geheimes also „Schwärzen“.

## Unterwegs im fremden Netz

- **Unerkannt:** In fremden Netzen meldet sich dein PC mit einer zufälligen Adresse und nennt seinen Namen nicht. So erkennt ihn dort morgen niemand wieder. In privaten Netzen gilt immer die echte Adresse, damit Freigaben und feste Adressen weiter gehen.
- **Ein Netz lässt dich nicht rein?** Manche lassen nur bekannte Geräte zu. Stell dort auf „Immer echt“.
- **Hört jemand mit?** NyuOS meldet Anzeichen, zum Beispiel wenn sich ein zweites Gerät als Router ausgibt. Wer nur still mitliest, hinterlässt keine Spuren. Ist nichts aufgefallen, steht da „Niemand hört mit“ und darunter dieser Hinweis.

Beides findest du in den Einstellungen unter „Netzwerk“.

## Virenschutz

Der Virenschutz arbeitet auf zwei Wegen.

**Dateien prüfen:** Programme werden beim Start geprüft. Bei einer großen Datei dauert das einen Moment. Klappt die Prüfung nicht, startet das Programm nicht. Was zu NyuOS gehört, startet immer. **Hier fehlt noch etwas Wichtiges:** NyuOS hat noch keine Erkennungslisten für echte Viren. Er erkennt nur die übliche Testdatei.

**Verhalten beobachten:** Das wirkt schon jetzt. NyuOS hält ein Programm an, wenn es plötzlich viele deiner Dateien verschlüsselt, sich auf viele Geräte im Netz verbreiten will oder lange ohne Fenster den Prozessor auslastet. Du entscheidest dann zwischen „Beenden“ und „Weiterlaufen lassen“.

Dazu kommen zwei Dinge, die du selbst einstellst:

- **Geschützte Ordner:** Nur Programme, die du erlaubst, und die von NyuOS dürfen darin etwas ändern. Auch Administratorrechte helfen einem anderen Programm da nicht.
- **Ausnahmen:** Ordner oder Dateien, die nicht geprüft werden. Trag nur ein, was du wirklich kennst.

Alles steht in den Einstellungen unter „Datenschutz & Sicherheit“. Gefundene Dateien kommen verschlüsselt in Quarantäne und können dort nichts anrichten.

## Zwischenablage

Der Verlauf mit Start + V steht nur im Arbeitsspeicher und ist nach dem Abmelden weg. Einträge verschwinden normalerweise nach fünf Minuten. Programme können den Verlauf nicht lesen. Das zuletzt Kopierte bekommt nur das Programm, dessen Fenster vorn ist. Du kannst den Verlauf in den Einstellungen abschalten.

## Kein Tracking

NyuOS beobachtet dich nicht und schickt keine Nutzungsdaten weg. Ein Konto im Internet brauchst du nicht.

Von selbst holt NyuOS nur drei Dinge aus dem Netz:

- **Die Uhrzeit.** Dabei fragt es zuerst gesichert, damit niemand unterwegs die Antwort ändern kann.
- **Listen zurückgezogener Zertifikate**, wenn ein Programm oder eine Webseite sich mit einem ausweist. So fällt ein gestohlener Ausweis auf. Nur wenn es keine Liste gibt, fragt NyuOS den Aussteller nach genau diesem Zertifikat.
- **Die Listen vertrauenswürdiger und gesperrter Aussteller von Microsoft.** Sie sind von Microsoft unterschrieben, und NyuOS prüft das. Über dich verrät die Anfrage nichts.

Der Rechner holt Währungskurse von der Europäischen Zentralbank, höchstens einmal am Tag und nur, wenn du Währungen umrechnest. Dein Betrag bleibt auf dem PC.

Programme, die du startest, sprechen natürlich mit ihren eigenen Servern. Dafür ist die Firewall da.

Geplant: Berichte über Abstürze. Sie bleiben aus, bis du sie einschaltest.

## Lücke gefunden?

Schreib bitte an [security@nyuos.de](mailto:security@nyuos.de) und nicht öffentlich. Mehr steht unter [Mitmachen](Mitmachen.md).
