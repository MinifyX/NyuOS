# Gestaltung

So sieht NyuOS aus und so fühlt es sich an. Diese Seite ist die Kurzfassung. Alle Regeln stehen in [DESIGN.md](https://github.com/MinifyX/NyuOS-Design/blob/main/DESIGN.md) im Repo [NyuOS-Design](https://github.com/MinifyX/NyuOS-Design).

## Das Designpaket

Im Repo liegt alles, was du für etwas im Aussehen von NyuOS brauchst. Du kannst es auch [als ZIP herunterladen](https://github.com/MinifyX/NyuOS-Design/archive/refs/heads/main.zip).

| Wo | Was |
| --- | --- |
| `DESIGN.md` | Die Regeln |
| `farben.css` | Farben und Maße als CSS-Variablen |
| `logo/` | Zeichen, Schriftzug, App-Icon und Favicon als SVG und PNG |
| `schriften/` | UwU Sans und UwU Console |
| `zeiger/` | Mauszeiger für Windows und macOS |
| `hintergruende/` | Hintergründe für 16:9, Ultrawide und MacBook |
| `bewegung/ring.js` | Das Logo, das auf Klicks reagiert |
| `entwuerfe/` | Gültige Entwürfe, zum Ansehen und Durchklicken |

Alles zum Ansehen und Ausprobieren: [nyuos.de/design](https://nyuos.de/design/).

Nur Hintergründe, Mauszeiger oder Klänge? Die gibt es fertig unter [Downloads](https://nyuos.de/downloads/).

## Grundsatz

Das System ist ruhig und grau, die Programme bringen die Farbe mit. Bunt wird es nur an kleinen Stellen, vor allem am Logo. Die Regenbogenfarben stehen für die Vielfalt der Systeme, die hier zusammenkommen, und für Pride.

Auf Bildern, die wir teilen, liegt nichts hinter Logo, Name oder `nyuos.de`. Zwischen Text, Karten und Fußzeile bleiben mindestens 5 % der Bildbreite frei.

System-Programme heißen nach dem, was sie tun: „Dateien“, „Einstellungen“, „Konsole“.

## Farben

| Name | Wert | Wofür |
| --- | --- | --- |
| canvas | `#f5f5f7` | Hintergrund in Fenstern |
| surface | `#ffffff` | Titelleisten, Listen, Karten |
| ink | `#1b1a1f` | Text |
| muted | `#6b6a72` | Text zweiter Ordnung |
| border | `#d9d9df` | Rand von Fenstern, Knöpfen, Menüs |
| control | `#86858e` | Rand von allem, was Eingaben annimmt |
| accent | `#5f5d66` | Wichtigste Aktion und Auswahl, Schrift darauf weiß |
| danger | `#d92d44` | Fehler und Löschen, nur auf Weiß |

- **Regenbogen:** `#ff4d8d`, `#ff9a3c`, `#ffd93b`, `#3ddc84`, `#38b6ff` und `#9b5cff`, immer in dieser Reihenfolge. Er trägt nie allein eine Bedeutung.
- **Eigene Farbe:** In den Einstellungen lässt sich alles auf eine Farbe stimmen. Ab Werk ist das aus.
- **Schein:** Farbe leuchtet nie einfach irgendwo. In den eigenen Programmen kommt der zarte Schein immer vom Symbol neben dem Titel und hat dessen Farbe. Karten und Listen decken ihn zu und bleiben einfarbig, ohne Symbol gibt es keinen.
- **Schloss:** Darf man etwas nicht ändern, steht dort ein Schloss statt eines Schalters, daneben ein Satz warum. Nichts sieht bedienbar aus, was es nicht ist.
- **Gedämpft und Dunkel:** Gedämpft macht aus Weiß ein ruhiges Hellgrau. Dunkel hat dunkle Flächen und helle Schrift, der gefüllte Knopf wird hell. Farbige Symbole behalten ihre Farbe. Dunkle Symbole bekommen in Taskleiste und Startmenü einen feinen hellen Rand. Nach Uhrzeit wird alles über Stunden gleichmäßig dunkler, in 200 winzigen Schritten über ein violettes Dämmerlicht. Nur die Schrift wechselt einmal, dort, wo dunkle und helle gleich gut zu lesen sind. Wer von Hand umstellt, sieht ein Überblenden von 420 ms. Jede Farbe hat ihren Wert für jede Stufe in `grafik/src/shade.rs`, ein Test prüft den Kontrast in allen.

## Bewegung

Eine Bewegung antwortet auf etwas, das jemand getan hat, oder zeigt, dass gewartet wird.

- Nichts mit einem Ziel bewegt sich gleichförmig. Es fängt schnell an und kommt sanft an, mit der Kurve `cubic-bezier(0.16, 1, 0.3, 1)`.
- Ein Haken schreibt sich in 380 ms wie mit einem Stift, erst der kurze Strich, dann der lange. Weg ist er sofort.
- Ein Fortschrittsbalken zeigt den Anteil der Zeit, nicht der Bytes, und geht beim Kopieren nie zurück. Darunter steht in einem Satz, wie lange es noch dauert, bei Zweifel als Spanne.
- Der Regenbogen läuft in 1,1 s einmal durch den Balken, höchstens alle 3 s und nur, wenn wirklich etwas fertig wurde.
- Ein Fenster gleitet beim Einrasten an seinen Platz. Vorher zeigt eine Fläche in der eigenen Farbe, wo es landet, und am Knopf zum Vergrößern liegen sechs fertige Aufteilungen.
- Eine Bewegung hält nie auf. Tippen und Klicken gehen sofort, auch mittendrin.
- Mit „Weniger Bewegung“ in den Einstellungen fällt sie weg.

## Für alle bedienbar

- Text hat mindestens einen Kontrast von 4,5:1, Ränder von Eingaben mindestens 3:1.
- Alles geht auch mit der Tastatur, und der Fokus ist immer zu sehen. Wo geschrieben wird, zeigen zwei Tropfen in der eigenen Farbe oder in Rosa und Blau, einer über und einer unter dem Strich.
- Farbe sagt nie allein etwas aus.

Der Maßstab ist WCAG 2.2 AA. Noch hält NyuOS nicht alles davon ein, zum Beispiel fehlt das Vorlesen.

## Sprache

Kurz und direkt, mit Du. Knöpfe heißen nach dem, was sie tun.

- „Zurück“ führt immer zu der Seite, die man davor gesehen hat, an dieselbe Stelle. Auch wenn ein Knopf in einen ganz anderen Bereich geführt hat. Vor dem Titel steht, wohin es geht.
- Eine Auswahl sagt ohne Erklärung, was sie bewirkt: „Erkennbar“ und „Unerkannt“, nicht „Echt“ und „Zufällig“.
- Eine Auswahl nebeneinander hat höchstens 12 Zeichen je Wahl. So bricht sie nie um und bleibt immer gleich groß.
- Ein Fehler sagt, was los ist und was man tun kann. Der Fehlercode steht unter „Mehr anzeigen“ und lässt sich kopieren.

## Was als Nächstes kommt

Editor, Rechner, Bildschirmfoto, Malen, der Player für Musik, Spark und die Automationen sind fertig. Du kannst die Entwürfe dazu [als Seite ausprobieren](https://github.com/MinifyX/NyuOS-Design/blob/main/entwuerfe/2026-12-30/neue-apps-ausprobieren.html): herunterladen und im Browser öffnen.

## Rechte

| Was | Lizenz |
| --- | --- |
| Code, Regeln und CSS | GPL-2.0-or-later |
| Bilder, Zeiger und Hintergründe | wahlweise GPL-2.0-or-later oder CC BY-SA 4.0 |
| Schriften | SIL Open Font License 1.1 |

Für den Namen und das Logo NyuOS gibt es keine Markenrechte dazu. Wer eine andere Fassung herausgibt, braucht einen eigenen Namen und ein eigenes Logo.
