# Bedienung

Wer Windows kennt, findet sich schnell zurecht. Diese Seite zeigt, wo was ist.

## Beim ersten Start

NyuOS stellt dir sechs kurze Seiten. Überall ist schon etwas Gutes gewählt, du kannst also einfach auf „Weiter“ klicken.

1. **Hallo:** Tastatur und Zeitzone. Weißt du nicht, welche Tastatur du hast, hilft „Erkennen“. Den Ort suchst du mit dem Namen einer Stadt.
2. **Konto:** dein Name, ein Kennwort, wenn du willst, und dazu eine PIN.
3. **Name des PCs:** So findest du ihn im Netzwerk wieder. Klick einen Vorschlag an und tippe gleich weiter.
4. **Aussehen:** hell, gedämpft, dunkel oder nach Uhrzeit, dazu Hintergrund und Farbe. Du siehst es sofort.
5. **Schutz:** Virenschutz und die Liste der zuletzt benutzten Dateien.
6. **Fertig:** noch einmal alles auf einen Blick.

Alles davon änderst du später in den Einstellungen. Schaltest du den PC mittendrin aus, kommt die Einrichtung beim nächsten Start wieder.

## Anmelden

Nach dem Start siehst du eine Uhr. Drück eine Taste oder klick, dann kommt das Anmelden. Hat dein Konto kein Kennwort, genügt der Knopf.

Ab dem fünften falschen Versuch musst du kurz warten, danach jedes Mal länger, höchstens fünf Minuten. Ganz gesperrt wird ein Konto nie.

Neue Konten, Kennwort und Bild stellst du in den Einstellungen unter „Konto“ ein.

Statt des Kennworts geht auch eine PIN. Besteht sie aus Ziffern, geht es mit der letzten von selbst auf, ohne Eingabetaste. Mit jeder Ziffer füllt sich ein Ring. Die Zahl an seiner Spitze lässt sich in den Einstellungen unter „Anmelden“ ausschalten. Dort legst du auch die PIN fest. Mit ihr entsperrst du und bestätigst Fragen nach Administratorrechten. Nach dem Einschalten braucht NyuOS einmal das Kennwort, danach geht auch die PIN.

Mit jeder Ziffer füllt sich der Ring um dein Bild, und mit der letzten geht es von selbst auf. Der Knopf im Feld öffnet einen Ziffernblock zum Anklicken. Willst du lieber mit der Eingabetaste bestätigen oder am Ring sehen, wie viele Ziffern du schon hast, schaltest du das unter „Anmelden“ um.

## Desktop

- **Taskleiste oder Dock:** Unten liegt die Leiste mit deinen Programmen. In den Einstellungen unter „Aussehen“ machst du ein Dock daraus oder legst sie an einen anderen Rand.
- **An die Leiste anheften:** Rechtsklick auf ein Programm in der Leiste oder im Startmenü und „An die Leiste anheften“. Dann bleibt es dort, auch wenn es zu ist, und ein Klick öffnet es. Die Reihenfolge änderst du durch Ziehen, „Von der Leiste lösen“ nimmt es wieder weg. Möchte ein Programm selbst dorthin, fragt dich NyuOS. Sagst du Nein, darf es nicht noch einmal fragen.
- **Hell, gedämpft, dunkel:** Das wählst du in den Einstellungen ganz oben unter „Aussehen“. „Nach Uhrzeit“ wird von 16 bis 22 Uhr ganz langsam und gleichmäßig dunkler. Es gibt dabei keine Stufen, nur die Schrift wechselt einmal von dunkel zu hell. Der Strich mit dem Punkt zeigt, wo der Tag gerade steht. Morgens geht es genauso sanft zurück: Ab 3 Uhr wird es heller, um 7 Uhr ist es ganz hell. Verschiebst du „hell“, geht der ganze Morgen mit. Die vier Zeiten ziehst du auf der Seite „Nach Uhrzeit“ dorthin, wo sie passen. Mit „Nach Sonnenstand“ richten sie sich nach der Sonne: Rund um den Untergang wird es dunkler, rund um den Aufgang wieder heller. Als Ort gilt die Stadt deiner Zeitzone, er bleibt auf diesem PC. Beim Tippen und im Vollbild wartet der Wechsel der Schrift, bis du eine Pause machst. Browser und Webseiten machen mit, andere fremde Programme bleiben hell. „Fremde Programme dämpfen“ lässt sie mit dem Abend dunkler werden.
- **Deine Farbe:** In den Einstellungen unter „Aussehen“ und „Einfärben“ wählst du „Eine Farbe“. Sie gilt für Symbole, Knöpfe und die Programme von NyuOS. Mit „Aus dem Hintergrundbild“ nimmt NyuOS die kräftigste Farbe deines Bilds und wechselt sie mit ihm. Wählst du selbst eine Farbe, bleibt es bei der.
- **Programm öffnen:** Das Symbol hüpft in der Leiste, bis das Fenster da ist. Dauert es länger oder klappt es nicht, steht es darüber.
- **Programm geht von selbst zu:** Endet ein Programm mit einem Fehler, ohne dass du es geschlossen hast, sagt dir NyuOS Bescheid. In der Mitteilung stehen Name und Fehlernummer, ein Klick zeigt das Protokoll.
- **Programm meldet sich:** Möchte ein Programm im Hintergrund etwas von dir, hüpft sein Symbol einmal. Der Strich darunter bleibt orange, bis du es ansiehst.
- **Suche:** Starttaste und Leertaste oder die Lupe in der Leiste öffnen sie in der Mitte des Bildschirms. Sie findet Programme, Einstellungen und Dateien, und sie rechnet: `149 € - 19 %` ergibt gleich das Ergebnis, Enter kopiert es. Einheiten rechnet sie um, zum Beispiel `5 km in Meilen` oder `20 °C in °F`. `Rechner beenden` schließt alle Fenster eines Programms, wie mit dem Kreuz. Auch gewohnte Namen führen ans Ziel: „Task-Manager“ findet den Systemmonitor, „Paint“ findet Malen und „Finder“ findet Dateien. Im Internet sucht sie erst, wenn du diese Zeile wählst. Ein Tippfehler macht nichts: „rehcner“ findet den Rechner, wenn sonst nichts passt.
- **Befehle in der Suche:** Tipp, was du willst: „sperren“, „neustart“, „dunkel“, „wach halten“, „ton“, „papierkorb leeren“ oder den Namen eines offenen Fensters. Was ausschaltet oder abmeldet, fragt in derselben Zeile noch einmal nach. `>` davor führt einen Befehl in der Konsole aus. „kw“ nennt die Kalenderwoche, „ip“ deine Adresse im Netz, „guid“ macht eine neue, und `sha256 text`, `md5 text` oder `base64 text` rechnen gleich um. Enter kopiert die Antwort.
- **Startmenü:** Hier stehen angeheftete, neue und zuletzt benutzte Programme und darunter alle nach Kategorien. Zum Suchen tippst du einfach los, dann geht das Menü in die Suche über. Löschst du den Text, ist es wieder da. Rechtsklick auf ein Programm zeigt „Anheften“, „Als Administrator öffnen“ und „In andere Kategorie verschieben“.
- **Kontrollzentrum:** Das Symbol neben der Uhr. Dort sind Netzwerk, Energie, Lautstärke, „Nicht stören“, „Dunkel“ und die Bedienungshilfen, unten Einstellungen, Sperren und Ausschalten. Ein Rechtsklick schaltet nichts um, er führt in die passenden Einstellungen. Über den Stift verschiebst du Kacheln, nimmst welche heraus und holst andere dazu. „Wie ab Werk“ stellt alles zurück. In der Kachel „Timer“ startest du einen und hältst ihn an, ohne die Uhr zu öffnen. „Durchatmen“ holst du über den Stift dazu: Eine Minute lang wird ein Kreis größer und kleiner, und du atmest mit.
- **Lautstärke:** Der Regler steht im Kontrollzentrum, die Tasten der Tastatur gehen auch. Der Pfeil daneben öffnet den Mixer: Jedes Programm mit Ton hat dort seinen eigenen Regler, ein Klick auf sein Symbol schaltet es stumm. NyuOS merkt sich alles je Benutzer.
- **Wach halten:** Die Kachel mit der Tasse im Kontrollzentrum. Ein Klick auf den Kreis lässt den Bildschirm an, ein Klick daneben wählt 30 Minuten, 2 oder 8 Stunden oder bis du es ausschaltest. Solange steht die Tasse neben der Uhr. Gesperrt wird dann nur von Hand, nach einem Neustart ist es aus.
- **Kanäle:** „Kanäle nutzen“ im Mixer fasst Programme zu Spiel, Gespräch, Musik und System zusammen, jeder Kanal mit eigenem Regler. NyuOS sortiert bekannte Programme vor. Ein anderer Kanal geht mit Ziehen oder mit der Eingabetaste auf dem Symbol.
- **Klang:** Mit Kanälen macht NyuOS in Gesprächen alle gleich laut und dämpft scharfe S-Laute. In Spielen hebt es leise Geräusche an und fängt laute Knalle ab. Jedes davon schaltest du in den Einstellungen unter „Ton“ aus. Musik und System bleiben unverändert.
- **Klänge des Systems:** In den Einstellungen unter „Ton“ und „Klänge“ steht jeder Anlass, vom Startton bis zum angesteckten Gerät. Du hörst ihn mit dem runden Knopf an, schaltest ihn aus, machst ihn leiser oder nimmst einen eigenen. Deine Änderungen kommen in ein eigenes Schema, mit „NyuOS“ ist alles wieder wie ab Werk.
- **Mikrofon:** Solange ein Programm zuhört, steht neben der Uhr ein Mikrofon. Im Kontrollzentrum siehst du, welches es ist, und schaltest das Mikrofon mit einem Klick für alle stumm. Welche Programme es benutzen dürfen, änderst du in den Einstellungen unter „Ton“ und „Mikrofon“.
- **Eigener Klang:** „Eigene Datei …“ öffnet „Klang bearbeiten“. Zieh eine Aufnahme hinein, WAV oder FLAC bis drei Minuten, oder nimm mit „Aufnehmen“ gleich selbst eine auf. NyuOS findet den Klang darin, schneidet ihn zu, nimmt das Rauschen weg und macht ihn so laut wie die anderen. Passt etwas nicht, ziehst du an den Griffen oder den Reglern. „Vorher“ spielt zum Vergleich das Original. Deine Datei bleibt, wie sie ist, der fertige Klang liegt unter `%APPDATA%\NyuOS\Klänge`.
- **Im Hintergrund:** Manche Programme laufen weiter, wenn ihr Fenster zu ist. Dann steht neben der Uhr ein Pfeil. Ein Klick darauf oder Start + B zeigt sie mit Namen, und unten steht, was das gewählte gerade tut. Ein Klick öffnet das Programm, ein Rechtsklick sein Menü. Über die drei Punkte holst du ein Programm ganz in die Leiste. Oben rechts wechselst du zwischen Kacheln und Liste.
- **Mitteilungen:** Neue erscheinen oben in der Mitte in der „Pille“. Schaltest du sie in den Einstellungen unter „Mitteilungen“ aus, kommen sie als Karten unten rechts. Ein Klick auf die Uhr öffnet die Liste mit dem Kalender. Mit einem Rechtsklick stellst du dort ein Programm eine Stunde oder für immer stumm.
- **Timer und Wecker:** Tipp in der Suche einfach „Pizza 12 Minuten“ oder „Weck mich um 7“ und Enter. Oder öffne „Uhr“, dort gibt es auch Stoppuhr und Weltzeit. Ein Timer läuft weiter, wenn das Fenster zu ist. Die Restzeit steht neben der Uhr in der Leiste und groß auf dem Sperrbildschirm, dort hältst du ihn auch an. Die Runden der Stoppuhr speicherst du als Excel-Tabelle oder CSV.
- **Fokus:** In „Uhr“ arbeitest du in Runden von 25, 50 oder 90 Minuten, dazwischen kommen Pausen. Solange eine Runde läuft, ist „Nicht stören“ an, in der Pause ist es wieder aus. „Ruhiges Bild“ macht alles außer deinem Fenster dunkler. „Ablenkung zu“ legt YouTube, Instagram und Co. in der Runde gleich zur Seite. Bis zu vier Aufgaben hakst du dort ab, und du siehst, wie lange du an den letzten sieben Tagen gearbeitet hast.
- **Zeiten:** Auf der Seite „Zeiten“ in „Uhr“ schaltest du die Zeiterfassung ein. NyuOS zählt dann mit, welches Programm vorn war und welche nur offen, für Tag, Woche und Monat. Fünf Minuten ohne Eingabe sind eine Pause, ein laufender Film zählt weiter. Ein Klick auf ein Programm ordnet es einem Projekt zu. Unter „Was zählt?“ nimmst du Programme aus oder zählst nur bestimmte, private Browserfenster zählen nie. „Weitergeben“ speichert alles als Excel-Tabelle, CSV, PDF oder JSON. Die Zeiten bleiben auf diesem PC, und „Alles löschen“ löscht sie ganz.
- **Wohlbefinden:** Das Programm hilft dir, wenn du beim Scrollen hängen bleibst. Ab Werk ist alles aus. „Erinnern“ zeigt eine Karte, wenn du zehn Minuten am Stück scrollst oder deine Zeit für eine Seite um ist. „Streng“ holt nach zehn Sekunden dein anderes Programm nach vorn, hält ein Video an und legt das Fenster klein an den Rand. Geschlossen wird dabei nie etwas, und mit „Ich brauche es kurz“ bleiben dir zwei Minuten. Bei einem Video fragt NyuOS einmal, ob es für die Arbeit ist. Gezählt wird je Seite über alle Browser zusammen, private Fenster zählen nie.
- **Fokuszeiten und Pausen:** In „Wohlbefinden“ legst du Zeiten fest, in denen „Nicht stören“ von selbst an ist, und welche Programme trotzdem melden dürfen. Unter „Gut zu dir“ erinnert dich NyuOS ans Ausruhen der Augen, ans Aufstehen und ans Trinken. Nach „Feierabend“ ist Ruhe, und die Farben werden wärmer.
- **Name des PCs:** Den änderst du in den Einstellungen unter „Über dieses System“. Er gilt sofort, ohne Neustart. Dafür brauchst du Administratorrechte.
- **Hintergrund:** Rechtsklick auf den Desktop, dann „Hintergrundbild ändern“. Wird es dunkel, geht der helle Ring langsam in seine Nachtfassung über. Für jedes andere Bild wählst du unter „Im Dunkeln“ ein zweites, dann blendet NyuOS über den Abend vom einen ins andere. Ohne zweites wird dein Bild nur dunkler.
- **Hintergrund mit der Sonne:** „Brouwersdam, Zeeland“ und „L’Escala, Costa Brava“ zeigen denselben Ort vom Morgen bis in die Nacht. NyuOS richtet sich nach Auf- und Untergang der Sonne bei dir und blendet langsam weiter. Eigene gehen auch: Leg im Ordner „Wallpaper“ in deinem Benutzerordner einen Ordner mit fünf Bildern an, die `morgen`, `tag`, `abend`, `daemmerung` und `nacht` heißen, alle als `.jpg` oder alle als `.png`. Die Bilder der beiden Orte sind von [Lorin Vinzenz](https://minifyx.de), das steht auch in den Einstellungen unter „Hintergrundbild“.
- **Hintergrund weitergeben:** Im Editor für Desktop und Sperrbildschirm speichert „Exportieren …“ den gezeigten Bildschirm als eine Datei mit der Endung `.nyuwall`: Bild, Effekte, alles Gemalte und beim Sperrbildschirm auch die Uhr. Ort und Kamera entfernt NyuOS vorher aus deinem Foto. „Importieren …“ oder ein Doppelklick holt so eine Datei in den Editor, und erst mit „Fertig“ gilt sie. Ist das Bild nicht von dir, frag vor dem Weitergeben.
- **Bild bewegen:** Unter „Pinsel“ im Editor für Desktop und Sperrbildschirm malst du Effekte auf das Bild. Der „Zauberstab“ zeigt beim Darüberfahren, was zusammengehört, etwa Himmel oder Wasser, ein Klick legt den Effekt darauf. Der „Pinsel“ malt frei. Mit dem „Füller“ setzt du Punkte: Klicken macht eine Ecke, Ziehen eine Kurve, Enter beendet die Linie. „Wellen“ und „Wind“ bewegen das Bild selbst, „Prisma“ zieht Regenbogenstreifen, „Schein“ leuchtet.

Ausschalten, Neustart, Sperren und Abmelden stehen im Startmenü. Sind noch Programme offen, fragt NyuOS nach.

Zieh ein Fenster an den linken oder rechten Rand, und es nimmt die Hälfte ein. In den Ecken ist es ein Viertel, oben die ganze Fläche und unten ein Drittel, je nachdem, ob du links, in der Mitte oder rechts loslässt. Vorher zeigt eine Fläche, wo es landet. Ziehst du es wieder weg, hat es seine alte Größe. Esc beim Ziehen bricht ab, dann liegt es wieder wie vorher. Ausschalten kannst du das unter „Bedienungshilfen“.

Dort gibt es auch vier Helfer für die Maus. Ab Werk sind alle aus, und in Spielen und im Vollbild tun sie nichts:
- **Zeiger finden:** Drück zweimal Strg, und alles außer einem Kreis um den Zeiger wird dunkel. Ein Klick oder eine Taste beendet es.
- **Größer beim Schütteln:** Beweg die Maus schnell hin und her, und der Zeiger wird kurz groß.
- **Klicks zeigen:** Bei jedem Klick läuft ein Ring nach außen, gut für Vorträge.
- **Beim Tippen ausblenden:** Der Zeiger ist weg, bis du die Maus bewegst.

Bleibst du mit der Maus kurz auf dem Knopf zum Vergrößern, klappt eine Karte mit fertigen Aufteilungen auf. Ein Klick auf ein Feld legt das Fenster dorthin. Mit Start + Z öffnest du sie für das Fenster vorn.

Hältst du die Starttaste, fasst du ein Fenster überall an: Links ziehen verschiebt es, rechts ziehen ändert die Größe an der nächsten Ecke. Was den ganzen Bildschirm füllt, etwa ein Spiel, bleibt, wie es ist.

Beim Verkleinern fliegt ein Fenster in sein Symbol unten in der Leiste und kommt beim Öffnen von dort zurück. Beim Vergrößern und beim Anordnen am Rand gleitet es an seinen neuen Platz. Wer es ruhiger mag, stellt unter „Bedienungshilfen“ weniger Bewegung ein.

## Tastenkürzel

„Start“ ist die Starttaste. Auf den meisten Tastaturen ist das die Taste mit dem Windows-Logo, bei Apple ist es ⌘.

| Tasten | Was passiert |
|---|---|
| Start | Startmenü |
| Start + A | Kontrollzentrum |
| Lauter, leiser, stumm | Lautstärke für alles, auch auf dem Sperrbild |
| Start + N | Mitteilungen und Kalender |
| Start + B | Was im Hintergrund läuft |
| Start + V | Verlauf der Zwischenablage |
| Druck, Start + Umschalt + S | Bildschirmfoto von einem Bereich |
| Start + Druck, Alt + Druck | Den ganzen Bildschirm oder das Fenster vorn aufnehmen |
| Start + Umschalt + N | Etwas schnell festhalten |
| Start + Umschalt + C | Eine Farbe vom Bildschirm kopieren |
| Start + E | Dateien |
| Start + Leertaste oder Start + S | Suchen |
| Start + R | Ausführen |
| Start + X | Verwaltung, auch mit Rechtsklick auf den Startknopf |
| Start + I | Einstellungen |
| Start + U | Bedienungshilfen |
| Start + Umschalt + Leertaste | Tastaturlayout wechseln |
| Start + L | Sperren |
| Start + D | Alle Fenster verstecken oder zurückholen |
| Start + M | Alle Fenster in die Leiste |
| Start + 1 bis 9 | Programm an dieser Stelle der Leiste |
| Start + Links oder Rechts | Fenster auf die halbe Fläche |
| Start + Hoch | Fenster groß, aus einer Hälfte wird das obere Viertel |
| Start + Runter | Großes Fenster wieder normal, aus einer Hälfte wird das untere Viertel, normales Fenster in die Leiste |
| Start + Z | Karte mit fertigen Aufteilungen für das Fenster vorn |
| Start halten und ziehen | Fenster überall anfassen, links verschiebt, rechts ändert die Größe |
| Start + Strg + T | Fenster bleibt vor allen anderen, noch einmal löst es |
| Start + Umschalt + Links oder Rechts | Fenster auf den nächsten Bildschirm |
| Alt + Tab | Zum vorigen Fenster |
| Alt + F4 | Fenster schließen |
| Strg + Umschalt + Esc | Systemmonitor |

Alle Kürzel stehen in den Einstellungen unter „Tastatur“, „Tastenkürzel“ auf einem Bild deiner Tastatur. Dort kannst du sie tauschen, ausschalten und freie Tasten mit einem Programm belegen. Hältst du Strg, Alt, Umschalt oder die Starttaste, siehst du, was dann darauf liegt. Neben den Ebenen wählst du, wo die Kürzel gelten: überall, in der Konsole, in „Dateien“, im Systemmonitor oder in den Einstellungen.

Kommst du vom Mac, stell unter „Tastatur“, „Vorlage“ auf macOS um. Dann kopiert ⌘C, ⌘ mit der Leertaste sucht, ⌘Q beendet ein Programm und ⌃⌘Q sperrt. Programme von Windows bekommen für ⌘C ganz normal Strg+C. Ohne Apple-Tastatur liegt ⌘ auf Alt neben der Leertaste oder auf der Windows-Taste, wie du willst. Vor dem Umstellen siehst du, was sich ändert, und deine eigenen Kürzel bleiben.

## Ausführen

Mit Start + R tippst du ein Programm, einen Ordner oder eine Adresse ein. Darunter steht gleich, was aufgeht. Die Eingabetaste öffnet es, Strg + Umschalt + Eingabe öffnet es als Administrator.

Viele Namen aus Windows gehen auch hier: `taskmgr` öffnet den Systemmonitor, `control` die Einstellungen, `ncpa.cpl` die Netzwerkadapter und `services.msc` die Dienste. `%appdata%` und ähnliche Ordner kennt es auch. Vertippst du dich, schlägt es etwas vor.

Solange das Feld leer ist, steht dort, was du zuletzt geöffnet hast. Mit Entf nimmst du eine Zeile heraus.

Hast du etwas aus dem Browser kopiert, warnt NyuOS vorher. Echte Webseiten verlangen nie, dass du hier etwas einfügst. Ordner im Netzwerk (`\\server\ordner`) öffnet „Dateien“.

## Eingabezeile

Das Programm heißt „Konsole“ und hat Tabs. Zieh einen Tab, um ihn zu verschieben. Ziehst du ihn aus dem Fenster heraus, bekommt er ein eigenes, und was darin läuft, läuft weiter. „Dateien“ und der Editor können das auch. Es versteht die üblichen Befehle der Windows-Eingabeaufforderung und einige eigene.

Meldungen von NyuOS selbst stehen nicht darin, sondern im Protokoll. Scheitert ein Programm, öffnet ein Klick auf die Mitteilung das Protokoll in einem eigenen Tab. Dort steht meist auch, was gefehlt hat.

| Befehl | Was er macht |
|---|---|
| `hilfe` | Nennt die Befehle |
| `cd ORDNER`, `dir` | Ordner wechseln und anzeigen |
| `programme` | Zeigt, was du starten kannst |
| `NAME` | Startet ein Programm oder öffnet eine Datei |
| `aufgaben`, `beenden NUMMER` | Laufende Programme zeigen und beenden |
| `pakete`, `pakete entfernen NAME` | Installierte Pakete (MSIX) zeigen und entfernen |
| `net use`, `net view` | Ordner auf einem NAS oder anderen PC verbinden, siehe unten |
| `rechte DATEI` | Zeigt, wer was mit der Datei darf |
| `admin BEFEHL` | Führt etwas mit Administratorrechten aus, nach Rückfrage |
| `zeit`, `speicher` | Uhrzeit und freier Speicher |
| `sperren`, `abmelden`, `neustart`, `ausschalten` | Wie im Startmenü |
| `ssh nutzer@example.com` | Anderen Rechner bedienen |
| `scp`, `curl` | Dateien übertragen und laden |

Mit `|` gibst du die Ausgabe an das nächste Programm weiter, zum Beispiel `dir | find "txt"`. Mit `>` landet sie in einer Datei, mit `>>` an deren Ende. `<` liest aus einer Datei, `2>` nimmt nur die Fehlermeldungen.

Vertippst du dich, fragt die Konsole „Meintest du …?“. Enter auf der leeren Zeile nimmt den Vorschlag, die Tabulatortaste setzt ihn zum Nachbessern ein. Befehle, die etwas löschen, überschreiben oder beenden, nennt sie nur, die tippst du selbst noch einmal.

Tasten in der Konsole:

| Tasten | Was passiert |
|---|---|
| Tab | Namen ergänzen, mit Umschalt rückwärts |
| Strg + C | Kopieren, wenn etwas markiert ist, sonst abbrechen |
| Strg + V | Einfügen |
| Strg + Umschalt + T | Neuer Tab |
| Strg + Umschalt + W | Tab schließen |
| Strg + Tab | Nächster Tab |
| Strg + Mausrad | Schriftgröße |

Mit der Maus markierst du Text, ein Doppelklick nimmt das ganze Wort. Esc oder ein Klick hebt die Markierung wieder auf. Hast du auf die Vorlage macOS umgestellt, kopiert ⌘C, und Strg + C bricht immer ab.

## Pakete installieren

Manche Programme kommen als Paket, mit der Endung `.msix`, `.appx`, `.msixbundle` oder `.appxbundle`. Ein Doppelklick genügt. NyuOS prüft das Paket und zeigt dir, von wem es ist und was es danach darf. Erst mit „Installieren“ kommt es auf den PC.

- Ohne gültige Unterschrift installiert NyuOS kein Paket.
- Verschlüsselte Pakete aus dem Microsoft Store gehen nicht.
- Apps, die nur begrenzte Rechte wollen, kann NyuOS noch nicht starten. Es sagt das und installiert sie nicht.
- Ein installiertes Programm steht im Startmenü. Mit Rechtsklick und „Entfernen …“ verschwindet es wieder, NyuOS fragt vorher nach.
- Zum Entfernen gibst du in der Konsole `pakete entfernen` und den Namen ein. Die Namen zeigt `pakete`.
- Bringt ein Paket eigene Namen für die Konsole mit, startest du seine Programme dort damit, von jedem Ordner aus. Gibt es einen Namen schon, behält ihn das zuerst installierte Paket.

Ältere Programme kommen oft als `.msi`, dem Paket des Windows Installers. Auch da genügt ein Doppelklick.

- NyuOS zeigt eine Karte mit dem Namen des Pakets. Erst mit deinem Ja installiert es für alle. Von wem das Paket kommt, kann NyuOS bei `.msi` noch nicht prüfen, deshalb tippst du das Ja ein.
- Bringt das Paket eigene Fenster mit, kommen die zuerst. Dort wählst du etwa den Ordner und was installiert wird. Erst danach fragt die Karte.
- Geht etwas schief, nimmt NyuOS alles zurück, bis auf das, was eigene Programme des Pakets getan haben.
- Reparieren und entfernen kannst du das Programm in der Konsole, mit `msiexec /f` oder `msiexec /x` und dahinter der Datei. `msiexec /?` zeigt mehr.

## Ordner im Netz

Ordner auf einem NAS oder einem anderen PC stehen in „Dateien“ links unter „Netzwerk“.

1. Klick auf „Netzwerk“ und dann auf „Verbinden“.
2. Gib den Namen oder die IP-Adresse ein, dazu deinen Benutzernamen und dein Kennwort auf dem Gerät.
3. Hake an, welche Freigaben du brauchst. Den Laufwerksbuchstaben kannst du ändern.

- Die Seite „Netzwerk“ zeigt verbundene Laufwerke und die Geräte, bei denen du schon einmal warst. Dort siehst du ihre Freigaben, meldest dich an und wieder ab.
- NyuOS sucht nicht von selbst nach Geräten im Netz. Beim ersten Mal gibst du die Adresse also ein.
- Antwortet ein Gerät nicht, hört NyuOS nach einigen Sekunden auf. Abbrechen geht jederzeit.
- Mit „Anmeldung merken“ liegt dein Kennwort verschlüsselt in deinem Konto.

In der Konsole geht es auch:

| Befehl | Was er macht |
|---|---|
| `net use Z: \\nas\daten /user:NAME` | Verbindet die Freigabe „daten“ als Laufwerk Z:. Nach dem Kennwort fragt er, beim Tippen siehst du es nicht |
| `net use` | Zeigt, was verbunden ist |
| `net view \\nas` | Zeigt, was der Rechner freigibt, sobald du dort angemeldet bist |
| `net use Z: /delete` | Trennt das Laufwerk und vergisst es |

- Das Laufwerk ist nach dem Anmelden wieder da. Mit `/persistent:no` gilt es nur bis dahin.
- NyuOS speichert dein Kennwort verschlüsselt und verbindet nur in dem Netz, in dem du das Laufwerk eingerichtet hast.
- Es geht mit SMB 2.1 bis 3.1.1. Die Übertragung ist immer unterschrieben, und ab SMB 3 verschlüsselt, wenn der Server das kann.

## Kopieren und Verschieben

Dauert etwas länger, siehst du in „Dateien“ unten einen Streifen mit Balken und Restzeit. Auf dem Schreibtisch ist es eine kleine Karte.

- NyuOS zählt zuerst, wie viel es ist. Danach rechnet es mit der Zeit je Datei und je Byte. Viele kleine Dateien dauern nämlich länger als eine große.
- Ist die Schätzung noch unsicher, steht dort eine Spanne wie „Noch 2 bis 5 Minuten“.
- Läuft ein Regenbogen über den Balken, ist seit dem letzten Mal wirklich etwas fertig geworden. Kommt nichts mehr, steht das da.
- Das Zeichen mit der Kurve klappt den Verlauf auf: Tempo, Dateien je Sekunde und wann es fertig ist.

NyuOS merkt sich je Laufwerk, wie schnell es war. Das bleibt auf deinem PC, Dateinamen stehen nicht dabei.

## Mitgelieferte Programme

- **Dateien:** Die Startseite zeigt Laufwerke mit freiem Platz, zuletzt Benutztes und deine Favoriten, Alt + Pos1 bringt dich dorthin zurück. Links stehen angeheftete Ordner und der Papierkorb. Packt ZIP und 7z ein, entpackt dazu RAR, TAR, GZ, BZ2, XZ, ZST, CAB und ISO, fragt bei Bedarf nach dem Kennwort und macht den letzten Schritt rückgängig. Soll sich NyuOS keine Dateien merken, schaltest du „Zuletzt benutzt“ mit einem Rechtsklick auf der Startseite aus, oder in den Einstellungen unter „Datenschutz & Sicherheit“. Mit der Leertaste siehst du eine Datei groß an, ohne ein Programm zu öffnen, mit den Pfeilen geht es zur nächsten. Alt + P zeigt die Vorschau rechts neben der Liste. Das geht mit Bildern, PDF, Texten, Markdown, Word, Excel, PowerPoint, OpenDocument und CSV. An der Datei ändert die Vorschau nie etwas, und Makros laufen nicht. Von langen PDF-Dateien zeigt sie die ersten Seiten. Videos fehlen noch.
- **Tags:** Eine Datei liegt in einem Ordner, kann aber beliebig viele Tags haben. Du vergibst sie in „Dateien“ mit einem Rechtsklick, mit Strg + G oder indem du die Datei links auf einen Tag ziehst. Ein Klick auf einen Tag zeigt alles damit, egal in welchem Ordner. Im Suchfeld und in der großen Suche geht `#rechnung router`, mit `-#archiv` lässt du etwas weg. Umbenennen, Verschieben und Kopieren in „Dateien“ nimmt die Tags mit. Verschiebt ein anderes Programm die Datei, gehen sie verloren. Brauchst du keine, blendest du sie links über das Menü mit den drei Punkten aus.
- **Eigene Vorlagen unter „Neu“:** Rechtsklick auf eine freie Fläche in „Dateien“, dann „Neu“. Neben Ordner und Textdatei stehen dort deine eigenen Vorlagen, das können Dateien, ganze Ordner und Verknüpfungen sein. „Vorlagen verwalten …“ öffnet die Einstellungen: Dort fügst du welche hinzu, ordnest sie, benennst sie um und wählst, wo sie liegen. Im Namen gehen Bausteine: Aus „Rechnung {Datum}“ wird „Rechnung 2026-12-31“. Es gibt Datum, Uhrzeit, Ordner und Benutzer. Der neue Name lässt sich danach gleich ändern.
- **Fotos:** Zeigt deine Bilder nach Zeit und in Alben. Beim Bearbeiten bleibt das Original, wie es ist. Knöpfe und Auswahl nehmen deine Akzentfarbe an, ebenso in „Uhr“, „Wohlbefinden“ und „Klang bearbeiten“.
- **Editor:** Öffnet Texte und Markdown, jede Datei in einem eigenen Tab. Tabs kannst du verschieben und als eigenes Fenster herausziehen, auch mit Ungespeichertem. Was du noch nicht gespeichert hast, ist nach dem Schließen wieder da. Beim Suchen setzt du Muster aus Bausteinen zusammen, etwa „Zahl“ oder „Datum“, und siehst vor dem Ersetzen jede Stelle vorher und nachher. Bei Markdown gibt es daneben eine Vorschau. „notepad“ öffnet ihn auch.
- **Rechner:** Ein Klick auf den Namen oben wechselt zwischen Standard, Wissenschaft, Programmierer, Grafik, Umrechnen, Datum und Gehalt, Alt+1 bis Alt+7 auch. Strg+H zeigt den Verlauf, ein Klick darin holt eine Zahl zurück. Du kannst ganze Rechnungen einfügen, und das kleine Fenster bleibt vor allen anderen. „Datum“ zählt, was zwischen zwei Tagen liegt, von 9999 v. Chr. bis 9999 n. Chr. und auf Wunsch mit Uhrzeit, zum Beispiel „15.3.44 v. Chr.“ oder „30.12.2026 14:30“. Zeigen lässt es sich in Jahren, Monaten, Wochen, Tagen, Stunden, Minuten oder Sekunden. Bis zum 4. Oktober 1582 gilt der julianische Kalender, die Zeitumstellung zählt nicht mit. „Gehalt“ rechnet ungefähr aus, was in Deutschland vom Brutto übrig bleibt. „calc“ öffnet ihn auch.
- **Bildschirmfoto:** Druck oder Start+Umschalt+S friert den Bildschirm ein, dann ziehst du einen Bereich auf oder wählst oben Fenster, Bildschirm oder alles. Start+Druck nimmt gleich den ganzen Bildschirm, Alt+Druck das Fenster vorn. In der Vorlage für Mac sind es ⇧⌘3 bis 5. Das Bild liegt danach in der Zwischenablage und unter „Bilder\Screenshots“. Ein Klick auf die Karte unten rechts öffnet es zum Bearbeiten: Pfeil, Rahmen, Marker, Stift, Text, Nummern, Lineal, Farbe aufnehmen, Schwärzen, Verpixeln, Weichzeichnen und Zuschneiden. Beim Kopieren und Speichern wird alles fest ins Bild gerechnet, Geschwärztes ist dann wirklich weg. „Anheften“ lässt ein Bild vor allen Fenstern schweben.
- **Farbpipette:** Start+Umschalt+C friert den Bildschirm ein und zeigt am Zeiger eine Lupe mit dem Farbcode. Ein Klick kopiert ihn, die Pfeile gehen Punkt für Punkt weiter, mit Umschalt zehn auf einmal. Oben wählst du HEX, RGB oder HSL und nimmst eine der letzten acht Farben noch einmal.
- **Bildgröße:** Rechtsklick auf ein oder mehrere Bilder in „Dateien“, dann „Größe ändern …“. Klein, Mittel und Groß sind fertig eingestellt, „Eigene“ nimmt Punkte, Prozent oder Zentimeter und kann einpassen, füllen oder strecken. Darunter stehen die neuen Maße und wie groß die Datei wird. „Vergrößern“ macht Bilder zwei-, drei- oder viermal so groß und zeigt Vorher und Nachher zum Schieben: „Scharf“ für Fotos und Grafik, „Pixelbild“ für alte Spiele. Ab Werk entsteht eine Kopie neben dem Original. Schaltest du das aus, liegt das Original danach im Papierkorb. JPEG, PNG, WebP, TIFF, BMP und GIF liest es, heraus kommt JPEG oder PNG. Von bewegten GIFs nimmt es nur das erste Bild.
- **Malen:** Links liegen die Werkzeuge, oben Farben und Dicke. Ein zweiter Klick auf „Pinsel“ zeigt neun Pinsel und deine eigenen: Das Plus macht aus dem gewählten einen neuen, dann stellst du Deckkraft, Körnung und Glätten ein. Die drei Zeichen oben rechts sind Symmetrie, Filter und Ebenen, ein Klick auf die große Farbe öffnet den Farbkreis. Hältst du am Ende einer Form kurz still, wird sie sauber. Unter „Bild“ kannst du spiegeln, drehen, zuschneiden, die Größe ändern und ein anderes Bild als Vorlage anheften. Strg und Mausrad vergrößern, ganz nah siehst du ein Raster. Tasten: S Stift, B Pinsel, E Radierer, G Füllen, I Farbe aufnehmen, T Text, V Ebene verschieben, C Zuschneiden, Plus und Minus für die Dicke. Ebenen bleiben nur in einer ORA-Datei erhalten
- **Player:** Spielt MP3, FLAC, WAV, Ogg und Opus. Die Mediathek links zeigt alles aus deinem Ordner „Musik“ nach Titeln, Alben und Interpreten, weitere Ordner nimmst du über das kleine Menü oben links dazu. Unten rechts stehen Klangbild, Bild zur Musik, Liedtext, Ablauf und Warteschlange, jedes klappt rechts als Spalte auf. Acht Bilder bewegen sich zur Musik, in die Mitte kommt das Cover, ein eigenes Bild oder das NyuOS-Zeichen. „Sanft“ ist ab Werk an und verhindert, dass es blitzt. Unter „Ablauf“ stellst du Tempo, Wiederholen und einen Timer zum Einschlafen ein. Tasten: Leertaste hält an, Pfeile spulen und ändern die Lautstärke, N und P wechseln das Lied, V das Bild, Q zeigt die Warteschlange, B setzt ein Lesezeichen, F ist Vollbild. Videos kommen später.
- **Spark:** Eine freie Fläche für alles, was dir einfällt. Ein Doppelklick legt einen Zettel hin, unten in der Mitte gibt es dazu Aufgaben, Stift, Bilder, Dateien und farbige Bereiche. Dateien kannst du auch hineinziehen und Bilder einfügen. Der Punkt rechts an einem Zettel zieht eine Linie zu einem anderen, ins Leere gezogen entsteht dort gleich ein neuer. Das Mausrad vergrößert, Ziehen verschiebt die Fläche, ein Klick auf die Prozentzahl zeigt alles. Hinter einer Aufgabe heißt „@morgen“, „@freitag“ oder „@24.12.“, wann sie dran ist. „Heute“ sammelt sie von allen Flächen. Weißt du nicht, womit du anfangen sollst, dreh dort das Glücksrad. Start+Umschalt+N öffnet von überall ein kleines Feld: schreiben, Eingabetaste, fertig. Das liegt dann im Eingang, bis du es auf eine Fläche legst. Tasten: V Auswählen, N Zettel, T Aufgaben, P Stift, B Bild oder Datei, R Bereich, Entf löscht, Strg+Z nimmt zurück, Strg+F sucht auf allen Flächen. Sprachnotizen, Widgets und eine KI kommen später.
- **Automationen:** Hier baust du Abläufe, die von selbst laufen. Fang mit einer der drei Vorlagen an, „Downloads sortieren“, „USB-Stick sichern“ oder „Webseite beobachten“, oder mit „Neu“. Links steht der Auslöser: eine Uhrzeit, das Anmelden, eine neue Datei, ein angestecktes Laufwerk, ein Programm oder ein ruhiger Moment. Das Plus an einem Baustein hängt den nächsten Schritt an, zum Beispiel Dateien verschieben, kopieren oder umbenennen, etwas öffnen, einen Befehl ausführen, eine Webseite abfragen, eine Mitteilung zeigen oder einen Zettel in „Ideen“ ablegen. Mit „Wenn … sonst“ trennen sich die Wege, „Für jede Datei“ geht einen ganzen Ordner durch. Werte aus früheren Schritten setzt du mit einem Klick in den Text ein. „Probelauf“ ist erst an: Dann siehst du, was passieren würde, ohne dass sich etwas ändert. Nach einem Lauf zeigt ein Klick auf eine Linie, was dort durchging. Beim Einschalten steht da, was die Automation dürfen soll, und erst mit deinem Ja läuft sie. Änderst du sie so, dass sie mehr darf, fragt sie noch einmal. Danach läuft sie auch, wenn das Fenster zu ist. „Verlauf“ zeigt jeden Lauf, was nicht geklappt hat, startest du von dort noch einmal. Löst sich eine immer wieder selbst aus, hält sie an und sagt Bescheid. Dateien, die ankommen, während der PC aus ist, holt sie nicht nach. Tastenkürzel, Mail, Home Assistant und eine KI kommen später.
- **Systemmonitor:** Laufende Apps, Prozesse, Dienste, Netzwerk, Autostart und ein Verlauf. Hier beendest du Programme oder hältst sie an.
- **Programm auswählen:** Ob Standardprogramm, KI-Agent oder erlaubtes Programm, du suchst es aus einer Liste mit Namen und Symbol. Fehlt es dort, nimmst du unten „Datei auswählen …“.
- **Speicherplatz:** Zeigt, was den Platz auf dem Laufwerk belegt, nach Ordnern, nach Art und nach Größe. „Aufräumen“ löscht alte temporäre Dateien und den alten Papierkorb, auf Wunsch auch den Zwischenspeicher der Browser und alte Setups. **Das löscht endgültig**, schau die Auswahl also vorher durch.
- **Admin Center:** Übersicht, Dienste, Aufgabenplaner, Automationen, Ereignisse, Geräte-Manager, Benutzer, Firewall, Variablen, Hosts-Datei und Registrierung. Anschauen darfst du alles, Änderungen fragen nach.
- **Aufgabenplaner im Admin Center:** Startet Programme von selbst, „taskschd.msc“ öffnet ihn auch. „Neue Aufgabe“ fragt nur nach dem Programm, den Rest stellst du rechts ein: täglich, an Wochentagen, einmal im Monat, nur einmal, beim Anmelden oder wenn gerade nichts los ist. Unter „Nur, wenn“ wartet eine Aufgabe auf Strom, auf Netzwerk oder darauf, dass du zehn Minuten nichts am PC machst. „Jetzt starten“ lässt sie sofort laufen, „Letzte Läufe“ zeigt, wie es ausging. Was Programme eingerichtet haben, steht mit in der Liste. Hat eine Zeile ein Schloss, gehört sie zum ganzen PC oder jemand anderem, dann brauchst du Administratorrechte. Über „…“ sicherst du eine Aufgabe als Datei, „Einlesen …“ holt sie wieder herein, auch Aufgaben aus Windows. Gehört eine Aufgabe zu einer Automation, bringt dich „In Automationen öffnen“ dorthin. In der Konsole geht das alles mit `schtasks`.
- **Automationen im Admin Center:** Alle auf diesem PC auf einen Blick, mit Konto, letztem Lauf und Ergebnis. Rechts steht, was schiefging und was sie darf. Ein- und ausschalten geht hier, gebaut werden sie im Programm „Automationen“. Die der anderen Konten zeigt „Als Administrator öffnen“. Erlauben, was eine Automation darf, kann nur, wem sie gehört.
- **Umgebungsvariablen im Admin Center:** Unter „Variablen“ stehen deine eigenen und die für den ganzen PC, die nur ein Administrator ändert. Der Suchpfad `Path` ist eine Liste: Ordner dazu, weg oder verschieben, und fehlt einer, steht es dabei. „Rückgängig“ nimmt die letzte Änderung zurück. Programme aus dem Startmenü bekommen sie gleich, schon offene erst nach einem Neustart. Programme mit Administratorrechten bekommen nur die für den ganzen PC. In der Konsole geht es mit `setx NAME WERT`, für den ganzen PC mit `/m`.
- **Hosts-Datei im Admin Center:** Welcher Name zu welcher Adresse führt, als Liste mit Notiz und Schalter. Eine falsche Adresse oder ein doppelter Name fällt schon beim Tippen auf. Kommentare und Reihenfolge der Datei bleiben, der alte Stand liegt daneben als `hosts.sicher`. Ändern darf sie nur ein Administrator, und es gilt sofort.
- **Registrierung im Admin Center:** Eine `.reg`-Datei zeigt nach einem Doppelklick erst, was sie ändert: links den Text, rechts jeden Eintrag mit altem und neuem Wert. Löschen ist rot, und bei Autostart, Diensten und Sicherheit steht ein Hinweis. Was du nicht willst, wählst du ab. Vor dem Eintragen sichert NyuOS den alten Stand, „Rückgängig“ stellt ihn wieder her, und auch später findest du die Sicherung auf dieser Seite. Einträge für den ganzen PC ändert nur ein Administrator. In der Konsole gibt es dazu `reg import` und `reg export`, und Installationen können mit `regedit /s` still eintragen, mit denselben Rechten wie sonst.
- **Firewall im Admin Center:** Eigene Regeln für Programme, Ports und Adressen, „wf.msc“ öffnet sie auch. „Neue Regel“ hat fertige Vorlagen. Eine neue Regel ist erst aus: Stell sie in Ruhe ein, dann schaltest du sie an. Ein Satz oben sagt immer, was sie tut. Sie kann auch nur eine Stunde oder bis zum Neustart gelten. Blockieren geht immer vor Erlauben. „Blockiert“ zeigt live, was gerade nicht durchkommt, das Plus macht daraus eine Regel. „Prüfen“ rechnet aus, ob eine Anfrage durchkäme und welche Regel das entscheidet. Mit „Sichern …“ legst du deine Regeln in eine Datei oder liest sie wieder ein, eingelesene sind erst mal aus.
- **Einstellungen:** Aussehen, Bildschirm, Ton, Tastatur, Konto, Speicher, Netzwerk, Datum und Uhrzeit, Energie, Bedienungshilfen, Standardprogramme, Datenschutz und Sicherheit.

**Wo schreibe ich gerade?** Zwei kleine Tropfen in deiner Akzentfarbe, ohne eigene Farbe in Rosa und Blau, zeigen von oben und unten auf den Schreibstrich, in den Programmen von NyuOS und in Firefox. Stören sie dich, schaltest du sie unter „Bedienungshilfen“, „Schreibstelle zeigen“ aus.

Unter „Netzwerk“, „Adapter“ trägst du bei Bedarf eine eigene IPv4-Adresse ein. Antwortet das Gateway nicht, gelten nach 15 Sekunden wieder die alten Werte.

Der Geräte-Manager (`devmgmt.msc`) zeigt oben, was keinen Treiber hat oder ausgeschaltet ist. Netzwerkkarte, USB-Tastatur und USB-Maus lassen sich dort ausschalten, die einzige Tastatur nicht.

Eine neue Auflösung gilt erst zur Probe. Bestätigst du sie nicht in 15 Sekunden, kommt die alte zurück.

## Wenn der Platz knapp wird

Ist auf einem Laufwerk wenig frei, meldet sich NyuOS: erst mit „Wird knapp“, später mit „Fast voll“. Die Meldung schaltest du je Laufwerk ab, direkt in der Mitteilung oder in den Einstellungen unter „Speicher“.

Auf Wunsch räumt NyuOS von selbst auf, jede Woche oder wenn der Platz knapp wird. Ab Werk ist das aus. Eigene Dateien, Setups und offene Dateien fasst es dabei nie von selbst an.
