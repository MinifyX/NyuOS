#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Macht aus den Listen des PCI ID Project und von GeoNames die Dateien, die NyuOS mitbringt.

    python bauen.py geraete PCI.IDS
    python bauen.py orte CITIES15000.ZIP LAENDER

Quellen: https://pci-ids.ucw.cz/ (GPL-2.0-or-later oder BSD) und https://download.geonames.org/export/dump/ (CC BY 4.0).
LAENDER enthält je Zeile Kürzel und deutschen Namen, durch einen Tabulator getrennt."""
import datetime, functools, re, sys, unicodedata, zipfile, zoneinfo
from pathlib import Path

HERE = Path(__file__).parent


def devices(source):
    """Hersteller am Zeilenanfang, darunter eingerückt seine Geräte. Untergeräte und Klassen fallen weg."""
    text = Path(source).read_text("utf-8")
    version = re.search(r"Version: (\S+)", text)[1]
    lines = [f"# PCI-Geräte, Stand {version}. Quelle: PCI ID Project, https://pci-ids.ucw.cz/",
             "# Copyright Martin Mares, Albert Pool. GPL-2.0-or-later oder 3-Klausel-BSD"]
    for line in text.split("\n"):
        if re.match(r"\t?[0-9a-f]{4}  \S", line):
            lines.append(line.replace("  ", " ", 1).rstrip())
    (HERE / "geraete.txt").write_text("\n".join(lines) + "\n", "utf-8", newline="\n")
    print(len(lines), "Zeilen")


@functools.lru_cache(None)
def rules(name, now):
    """Abstand zu UTC an jedem Tag der nächsten zwölf Monate"""
    zone = zoneinfo.ZoneInfo(name)
    return tuple((now + datetime.timedelta(days=day)).astimezone(zone).utcoffset() for day in range(365))


# Orte, die auf Deutsch anders heißen als in der Liste: Name dort, Land, deutscher Name
GERMAN = """
Algiers DZ Algier|Athens GR Athen|Baghdad IQ Bagdad|Beijing CN Peking|Belgrade RS Belgrad|Brussels BE Brüssel
Bucharest RO Bukarest|Cairo EG Kairo|Cape Town ZA Kapstadt|Copenhagen DK Kopenhagen|Damascus SY Damaskus|Florence IT Florenz
Geneva CH Genf|Genoa IT Genua|Havana CU Havanna|Kyiv UA Kiew|Kolkata IN Kalkutta|Kuwait City KW Kuwait-Stadt
Lisbon PT Lissabon|Luxembourg LU Luxemburg|Mexico City MX Mexiko-Stadt|Milan IT Mailand|Mogadishu SO Mogadischu|Moscow RU Moskau
Munich DE München|Naples IT Neapel|New York City US New York|Nice FR Nizza|Nuremberg DE Nürnberg|Odesa UA Odessa
Panama City PA Panama-Stadt|Prague CZ Prag|Pyongyang KP Pjöngjang|Riyadh SA Riad|Rome IT Rom|Saint Petersburg RU Sankt Petersburg
Singapore SG Singapur|Strasbourg FR Straßburg|Tashkent UZ Taschkent|Tbilisi GE Tiflis|Tehran IR Teheran|The Hague NL Den Haag
Tokyo JP Tokio|Turin IT Turin|Ulan Bator MN Ulaanbaatar|Vatican City VA Vatikanstadt|Venice IT Venedig|Vienna AT Wien
Warsaw PL Warschau|Wrocław PL Breslau|Gdańsk PL Danzig|Kraków PL Krakau|Yerevan AM Eriwan|Antwerp BE Antwerpen
Brugge BE Brügge|Gent BE Gent|Liège BE Lüttich|Khartoum SD Khartum|Addis Ababa ET Addis Abeba|Bishkek KG Bischkek
Dushanbe TJ Duschanbe|Ashgabat TM Aschgabat|Jeddah SA Dschidda|Makkah SA Mekka|Muscat OM Maskat|Marrakesh MA Marrakesch
Tangier MA Tanger|Tripoli LY Tripolis|Ho Chi Minh City VN Ho-Chi-Minh-Stadt|Yangon MM Rangun|Hong Kong HK Hongkong|Nicosia CY Nikosia
Chisinau MD Kischinau|Vilnius LT Wilna|Kharkiv UA Charkiw|Lviv UA Lwiw|Yekaterinburg RU Jekaterinburg|Novosibirsk RU Nowosibirsk
Vladivostok RU Wladiwostok|Nizhniy Novgorod RU Nischni Nowgorod|Chelyabinsk RU Tscheljabinsk|Krasnoyarsk RU Krasnojarsk|Yakutsk RU Jakutsk|Piraeus GR Piräus
Guatemala City GT Guatemala-Stadt|Djibouti DJ Dschibuti|Reykjavík IS Reykjavik|Montréal CA Montreal|San Juan PR San Juan
"""


def german():
    found = {}
    for entry in GERMAN.replace("\n", "|").split("|"):
        if hit := re.fullmatch(r"\s*(.+?) ([A-Z]{2}) (.+?)\s*", entry):
            found[hit[1], hit[2]] = hit[3]
    return found


def plain(text):
    """Klein und ohne Striche, wie es auch das Programm mit der Eingabe macht"""
    text = text.lower().replace("ß", "ss").replace("ø", "o").replace("ł", "l").replace("æ", "ae").replace("ı", "i").replace("đ", "d").replace("’", "'")
    return "".join(c for c in unicodedata.normalize("NFKD", text) if not unicodedata.combining(c))


def places(source, countries):
    """Je Zeile Ort, Land, Stelle der Zeitzone (mit ~, wenn deren Name dort nicht gilt) und andere Namen zum Suchen, große Orte zuerst. Oben stehen Länder und Zeitzonen.
    Die Zeitzone ist die aus `nt/src/zone.rs`, die in den nächsten zwölf Monaten dieselben Regeln hat."""
    code = (HERE.parent / "nt/src/zone.rs").read_text("utf-8")
    keys = re.findall(r'Place \{ key: "([^"]+)"', code)
    now = datetime.datetime.now(datetime.timezone.utc).replace(hour=12)
    known, names, spoken = {}, german(), {}
    for key in keys:
        known.setdefault(rules(key, now), []).append(key)
    rows, missing = [], {}
    for line in zipfile.ZipFile(source).read("cities15000.txt").decode("utf-8").rstrip("\n").split("\n"):
        _, name, _, others, _, _, _, kind, country, *_, people, _, _, zone, _ = line.split("\t")
        people = int(people)
        if kind in ("PPLX", "PPLH", "PPLQ", "PPLW", "PPLA5") or re.match(r"Paris \d", name):  # Stadtteile und verlassene Orte
            continue
        same = known.get(rules(zone, now)) if zone else None
        if not same:
            missing[zone] = missing.get(zone, 0) + 1
            continue
        key = zone if zone in same else next((key for key in same if key.split("/")[0] == zone.split("/")[0]), same[0])
        # „MST“ in Manila ist eine andere Zeit als in Denver, und viele Zonen haben gar kein Kürzel. Dann steht nur der Abstand zu UTC da.
        letters = {name: zoneinfo.ZoneInfo(name).tzname(now) for name in (zone, key)}
        named = zone == key or letters[zone] == letters[key] and letters[key].isalpha()
        shown = names.pop((name, country), name)
        # Andere Schreibweisen nur bei großen Orten, sonst findet man vor allem Unerwartetes.
        more = {plain(name)} | {plain(other) for other in others.split(",") if people >= 200_000 and re.fullmatch(r"[a-z]{3,}([ -][a-z]{3,})?", plain(other))
                                or people >= 1_000_000 and re.fullmatch("[A-Z]{2,3}", other)}
        more = sorted(more - {plain(shown)})
        rows.append((-people, f"{shown}\t{country}\t{'' if named else '~'}{keys.index(key)}\t{','.join(more)}".rstrip("\t")))
        spoken[country] = True
    rows.sort()
    listed = dict(line.split("\t") for line in Path(countries).read_text("utf-8").splitlines())
    today = datetime.date.today()
    lines = [f"# Orte zur Suche nach der Zeitzone, Stand {today}. Quelle: GeoNames, https://www.geonames.org/, CC BY 4.0, gekürzt und eingedeutscht",
             "# Namen der Länder: Unicode CLDR",
             "=" + "|".join(keys), *(f"@{country}\t{listed[country]}" for country in sorted(spoken)), *(row[1] for row in rows)]
    (HERE / "orte.txt").write_text("\n".join(lines) + "\n", "utf-8", newline="\n")
    print(len(rows), "Orte. Ohne passende Zeitzone:", missing, "Nicht gefunden:", sorted(names))


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["geraete", source]:
            devices(source)
        case ["orte", source, countries]:
            places(source, countries)
        case _:
            sys.exit(__doc__)
