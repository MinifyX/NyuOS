# Mitgelieferte Listen

`bauen.py` macht sie aus den Dateien der Anbieter. `stammzertifikate.sum` schreibt `run.py`, daran erkennt der Kernel fremde Stammzertifikate. Zum Auffrischen neu laden und noch einmal laufen lassen. Die Stammzertifikate liegen unverändert hier, `run.py` packt sie beim Bauen um.

| Datei | Wofür | Quelle | Lizenz |
|---|---|---|---|
| `geraete.txt` | Namen von PCI-Geräten unter „Über dieses System“ | [PCI ID Project](https://pci-ids.ucw.cz/), Martin Mares und Albert Pool | GPL-2.0-or-later oder 3-Klausel-BSD |
| `orte.txt` | Suche nach der Zeitzone | [GeoNames](https://www.geonames.org/), gekürzt und eingedeutscht. Ländernamen aus Unicode CLDR | CC BY 4.0, Unicode-3.0 |
| `stammzertifikate.pem` | Wem NyuOS bei verschlüsselten Verbindungen vertraut | [Mozilla](https://curl.se/docs/caextract.html), aufbereitet vom curl-Projekt, Stand 3. Dezember 2026 | MPL-2.0 |
| `aussteller.bin` | Wem NyuOS bei Programmen und Zeitstempeln vertraut, nie bei Verbindungen | [Microsoft Trusted Root Program](http://ctldl.windowsupdate.com/msdownload/update/v3/static/trustedr/en/authrootstl.cab), umgewandelt | Zertifikate |
| `gesperrt.bin` | Welche Zertifikate nirgends gelten | [Microsoft](http://ctldl.windowsupdate.com/msdownload/update/v3/static/trustedr/en/disallowedcertstl.cab), umgewandelt | Prüfsummen |

Die beiden letzten macht `cargo run --release -p zert --example listen -- AUTHROOT.STL DISALLOWEDCERT.STL ORDNER-MIT-CRT daten` aus den entpackten Listen. Es prüft dabei, ob Microsoft sie unterschrieben hat. Danach hält NyuOS sie selbst aktuell.
