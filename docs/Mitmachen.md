# Mitmachen

## Was gerade geht

- **Ideen und Fehler:** Schreib an [ideas@nyuos.de](mailto:ideas@nyuos.de). Bei Fehlern hilft es zu wissen, was du gemacht hast, was passiert ist und was die Konsole gemeldet hat.
- **Sicherheitslücken:** Schreib an [security@nyuos.de](mailto:security@nyuos.de), bitte nicht öffentlich.
- **Pull Requests:** Ohne Absprache nehmen NyuOS und NyuPhotos noch keine an. NyuKit wird nie direkt geändert, es kommt aus NyuOS. Mini baut gerade allein und nebenbei, ohne Garantie, wie schnell es vorangeht.
- **Einen Teil übernehmen:** Dafür ist Mini offen. Schreib an [nyuos@nyuos.de](mailto:nyuos@nyuos.de).
- **Etwas Eigenes daraus bauen:** Darfst du jetzt schon. Gibst du deine Fassung weiter, muss ihr Quelltext offen sein. Nenn sie nicht NyuOS und nimm ein eigenes Logo.

Fast der ganze Code kommt von der KI Claude. Mini entscheidet, was gebaut wird und wie es aussieht.

## Regeln für Quellen

NyuOS verhält sich wie Windows, ist aber keine Kopie davon. Damit das rechtlich sauber bleibt, gelten feste Regeln. Sie gelten auch später für jeden Beitrag.

**Erlaubt**

- Öffentliche Dokumentation, zum Beispiel die von Microsoft.
- Eigene kleine Testprogramme, die auf echtem Windows zeigen, wie sich eine Funktion verhält.
- Freier Code mit passender Lizenz, wenn Herkunft und Lizenz dabeistehen.

**Nicht erlaubt**

- Durchgesickerter Quelltext von Windows. Auch nicht zum Nachschauen.
- Bibliotheken von Windows zerlegen oder daraus kopieren.
- Dateien von Microsoft oder Apple mitliefern.

**Im Kernel ist es strenger:** Er kommt ohne fremde Crates aus. Übernommener Code muss zur GPL 2 passen, zum Beispiel MIT oder BSD. Code nur unter Apache 2.0 oder nur unter GPL 3 geht dort nicht. Größere Teile außerhalb des Kernels dürfen aus Wine kommen. Sie liegen dann im eigenen Ordner, mit Quelle und Version.

## Schlüssel bleiben draußen

Kennwörter und Schlüssel gehören nicht in Git. Ein Schutz prüft das vor jedem Commit und jedem Push. Einmal je Rechner einrichten, im Hauptordner des Repos:

```sh
python schutz/schutz.py einrichten
```

| Befehl | Was er macht |
|---|---|
| `python schutz/schutz.py alles` | Prüft das ganze Repo |
| `python schutz/probe.py` | Prüft, ob der Schutz selbst funktioniert |

- Der Schutz gilt danach für die Repos von NyuOS und seinen Apps. Hooks (Skripte, die Git selbst startet) in `.git/hooks` laufen weiter. Setzt ein Repo einen eigenen `core.hooksPath`, greift der Schutz dort nicht.
- Nach dem Hochladen prüft GitHub noch einmal mit `.github/workflows/schutz.yml`.
- Eigene Begriffe, die nie veröffentlicht werden sollen, stehen in `~/.nyu-schutz/privat.txt`, eine Datei nur auf deinem Rechner.

**Der Schutz schlägt an?** Nimm die Stelle aus dem Commit. Umgeh ihn nicht mit `--no-verify`. Ist es ein Fehlalarm, trag eine enge Ausnahme in `.gitleaks.toml` ein.

**Ein Schlüssel ist schon hochgeladen?** Sperr ihn sofort und mach einen neuen. Löschen allein hilft nicht, denn jemand kann ihn schon kopiert haben.

## Diese Seiten ändern

Die Seiten liegen als Markdown im Ordner `docs`, auf Englisch in `docs/en`. Änderst du eine, zieh die andere bitte mit: Haben beide nicht dieselben Abschnitte, baut das Wiki nicht. [wiki.nyuos.de](https://wiki.nyuos.de/) und das Wiki auf GitHub sind nur Kopien davon. `web/wiki/bauen.py` und `docs/wiki.py` übertragen sie. Was jemand direkt im Wiki auf GitHub ändert, geht dabei verloren.

## Lizenz

NyuOS steht unter der `GPL-2.0-or-later`, der Text liegt in `LICENSE`. Du darfst es nutzen, ändern und weitergeben. Gibst du eine geänderte Fassung weiter, muss auch ihr Quelltext offen sein, unter derselben Lizenz.

**Die Ausnahme:** Programme, die auf NyuOS laufen, dürfen jede Lizenz haben. Das gilt, solange sie nur Schnittstellen benutzen, die es auch bei Windows oder einem anderen System gibt. Ein normales Windows-Programm ist also nicht betroffen.

Die Ausnahme gilt nicht für:

- Änderungen an NyuOS und daraus kopierten Code
- Treiber im Kernel
- Programme, die Schnittstellen benutzen, die nur NyuOS hat, zum Beispiel NyuKit

Verbindlich ist der englische Text in `LICENSE-AUSNAHME.md`.

Schriften, fremde Testprogramme und die Tastaturdaten von Unicode (`os/nt/LICENSE-Unicode.txt`) behalten ihre eigenen Lizenzen. NyuPhotos steht unter der `GPL-3.0-or-later`.
