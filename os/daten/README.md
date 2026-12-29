# Mitgelieferte Listen

`bauen.py` macht sie aus den Dateien der Anbieter. `stammzertifikate.sum` schreibt `run.py`, daran erkennt der Kernel fremde Stammzertifikate. Zum Auffrischen neu laden und noch einmal laufen lassen. Die Stammzertifikate liegen unverändert hier, `run.py` packt sie beim Bauen um.

| Datei | Wofür | Quelle | Lizenz |
|---|---|---|---|
| `geraete.txt` | Namen von PCI-Geräten unter „Über dieses System“ | [PCI ID Project](https://pci-ids.ucw.cz/), Martin Mares und Albert Pool | GPL-2.0-or-later oder 3-Klausel-BSD |
| `orte.txt` | Suche nach der Zeitzone | [GeoNames](https://www.geonames.org/), gekürzt und eingedeutscht. Ländernamen aus Unicode CLDR | CC BY 4.0, Unicode-3.0 |
| `stammzertifikate.pem` | Wem NyuOS bei verschlüsselten Verbindungen vertraut | [Mozilla](https://curl.se/docs/caextract.html), aufbereitet vom curl-Projekt, Stand 3. Dezember 2026 | MPL-2.0 |
| `programmzertifikate.pem` | Wem NyuOS nur bei Unterschriften von Programmen zusätzlich vertraut, nie bei Verbindungen | [Microsoft](http://www.microsoft.com/pki/certs/MicRooCerAut2011_2011_03_22.crt), SHA-256 847DF6A7…07ED7C61 | Zertifikat |
| `zeitstempelzertifikate.pem` | Wem NyuOS nur glaubt, wann etwas unterschrieben wurde. Programme, Pakete und Verbindungen bestätigt es nicht | [Microsoft](http://www.microsoft.com/pki/certs/MicRooCerAut_2010-06-23.crt), SHA-256 DF545BF9…6F3C163E | Zertifikat |
