# SPDX-License-Identifier: GPL-2.0-or-later
"""Baut die Prüfpakete und misst, was die `msi.dll` von Windows aus Abfragen macht. Braucht Windows, installiert aber nichts.

  python erzeugen.py
"""
import random
import tempfile
from pathlib import Path

import windows
from windows import CREATE, TRANSACT, Database

HERE = Path(__file__).resolve().parent
TEMP = Path(tempfile.mkdtemp())
# Ein `?` am Ende bekommt den Wert dahinter.
QUERIES = (HERE / "abfragen.sql").read_text(encoding="utf-8").splitlines()


def tables(database):
    database.do("CREATE TABLE `Component` (`Component` CHAR(72) NOT NULL, `Guid` CHAR(38), `Dir` CHAR(72) NOT NULL, `Attr` SHORT NOT NULL PRIMARY KEY `Component`)")
    database.do("CREATE TABLE `File` (`File` CHAR(72) NOT NULL, `Component_` CHAR(72) NOT NULL, `Size` LONG NOT NULL, `Name` CHAR(255) NOT NULL LOCALIZABLE, `Seq` SHORT PRIMARY KEY `File`)")
    database.do("CREATE TABLE `FC` (`F_` CHAR(38) NOT NULL, `C_` CHAR(72) NOT NULL PRIMARY KEY `F_`, `C_`)")
    for at, name in enumerate("cabde"):
        database.do("INSERT INTO `Component` (`Component`,`Guid`,`Dir`,`Attr`) VALUES (?,?,?,?)", name, None if at % 2 else f"G{at}", f"D{at % 3}", at - 1)
    for at, (name, component) in enumerate((("f3", "a"), ("f1", "b"), ("f2", "a"), ("f4", "zz"), ("f5", "c"), ("f6", "e"), ("a", "b"))):
        database.do("INSERT INTO `File` (`File`,`Component_`,`Size`,`Name`,`Seq`) VALUES (?,?,?,?,?)", name, component, 100 - at, f"n{at % 3}", None if at == 3 else at)
    for feature, component in (("F", "a"), ("F", "b"), ("G", "a"), ("G", "e"), ("c", "c")):
        database.do("INSERT INTO `FC` (`F_`,`C_`) VALUES (?,?)", feature, component)


def chance(dice):
    """Eine zufällige Abfrage über eine bis drei Tabellen"""
    columns = {"Component": ("Component", "Guid", "Dir", "Attr"), "File": ("File", "Component_", "Size", "Name", "Seq"), "FC": ("F_", "C_")}
    used = dice.sample(sorted(columns), dice.choice((1, 1, 2, 2, 3)))
    names = [name for table in used for name in columns[table]]
    numbers = {"Attr", "Size", "Seq"}

    def test(depth):
        if depth and dice.random() < 0.6:
            joined = f"{test(depth - 1)} {dice.choice(('AND', 'AND', 'OR'))} {test(depth - 1)}"
            return f"({joined})" if dice.random() < 0.5 else joined
        name = dice.choice(names)
        kind = dice.random()
        if kind < 0.15:
            return f"`{name}` IS {dice.choice(('', 'NOT '))}NULL"
        if kind < 0.4:
            other = dice.choice([other for other in names if (other in numbers) == (name in numbers)])
            return f"`{name}` {dice.choice(('=', '=', '<>'))} `{other}`"
        if name in numbers:
            return f"`{name}` {dice.choice(('=', '<>', '<', '>', '<=', '>='))} {dice.choice((-1, 0, 1, 2, 3, 96, 98))}"
        return f"`{name}` {dice.choice(('=', '<>'))} '{dice.choice(('a', 'b', 'c', 'D1', 'f1', 'n1', 'F', 'G0', '', 'nie'))}'"
    joins = {("Component", "File"): "`Component` = `Component_`", ("Component", "FC"): "`C_` = `Component`", ("FC", "File"): "`Component_` = `C_`"}
    tests = [joins[pair] for pair in joins if set(pair) <= set(used) and dice.random() < 0.8]
    if dice.random() < 0.6 or not tests:
        tests.append(test(2))
    query = f"SELECT {'DISTINCT ' if dice.random() < 0.2 else ''}" + ", ".join(f"`{name}`" for name in dice.sample(names, dice.randint(1, min(3, len(names)))))
    query += " FROM " + ", ".join(f"`{table}`" for table in used) + " WHERE " + " AND ".join(tests)
    if dice.random() < 0.4:
        query += " ORDER BY " + ", ".join(f"`{name}`" for name in dice.sample(names, dice.randint(1, 2)))
    return query


def queries():
    """Jede Abfrage mit `>`, darunter die Antwort von Windows"""
    database = Database(TEMP / "abfragen.msi", CREATE)
    tables(database)
    dice, out = random.Random(4), []
    for line in [chance(dice) for _ in range(400)] + QUERIES:
        sql, *values = line.split("\t")
        out += ["> " + line, *database.run(sql, *(int(value) if value.lstrip("-").isdigit() else value for value in values))]
    database.close()
    (HERE / "abfragen.txt").write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")
    # Dieselbe Datei nach dem Schließen, so wie Windows sie geschrieben hat
    (HERE / "abfragen.msi").write_bytes((TEMP / "abfragen.msi").read_bytes())
    database = Database(TEMP / "abfragen.msi")
    out = []
    for sql in ("SELECT `Name` FROM `_Tables`", "SELECT * FROM `_Columns`", "SELECT * FROM `Component`", "SELECT * FROM `File`", "SELECT * FROM `FC`", "SELECT * FROM `Lang`"):
        out += ["> " + sql, *database.run(sql)]
    (HERE / "gelesen.txt").write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")
    database.close(False)


def transforms():
    """Zwei Datenbanken und die Transformation von Windows dazwischen"""
    old = Database(TEMP / "alt.msi", CREATE)
    old.do("CREATE TABLE `Property` (`Property` CHAR(72) NOT NULL, `Value` LONGCHAR NOT NULL LOCALIZABLE PRIMARY KEY `Property`)")
    for name, value in (("ProductCode", "{00000000-0000-0000-0000-00000000000A}"), ("ProductVersion", "1.2.3"), ("ProductLanguage", "1033"), ("UpgradeCode", "{00000000-0000-0000-0000-00000000000C}")):
        old.do("INSERT INTO `Property` (`Property`,`Value`) VALUES (?,?)", name, value)
    old.do("CREATE TABLE `T` (`K` CHAR(20) NOT NULL, `N` SHORT NOT NULL, `L` LONG, `S` CHAR(50), `B` OBJECT, `M` SHORT PRIMARY KEY `K`, `N`)")
    old.do("CREATE TABLE `Weg` (`K` CHAR(20) NOT NULL PRIMARY KEY `K`)")
    old.do("INSERT INTO `Weg` (`K`) VALUES ('w')")
    old.do("CREATE TABLE `Wide` (" + ", ".join(f"`C{at}` SHORT{'' if at else ' NOT NULL'}" for at in range(20)) + " PRIMARY KEY `C0`)")
    old.do("INSERT INTO `Wide` (`C0`,`C1`) VALUES (1,2)")
    for at, name in enumerate("abcd"):
        old.do("INSERT INTO `T` (`K`,`N`,`L`,`S`,`B`,`M`) VALUES (?,?,?,?,?,?)", name, at, at * 100, "text" + name, b"daten" + name.encode() if at < 2 else None, at)
    old.summary(_1=1252, _7="Intel;1033", _9="{00000000-0000-0000-0000-000000000001}", _14=200, _15=2)
    old.close()
    (TEMP / "neu.msi").write_bytes((TEMP / "alt.msi").read_bytes())
    new = Database(TEMP / "neu.msi", TRANSACT)
    new.do("UPDATE `T` SET `S`='neu', `M`=7 WHERE `K`='a'")
    new.do("DELETE FROM `T` WHERE `K`='c'")
    new.do("INSERT INTO `T` (`K`,`N`,`L`,`S`,`B`,`M`) VALUES (?,?,?,?,?,?)", "e", 9, -5, "dazu", b"frisch", None)
    new.do("UPDATE `T` SET `L`=NULL WHERE `K`='d'")
    new.do("UPDATE `T` SET `B`=? WHERE `K`='b'", b"anders")
    new.do("ALTER TABLE `T` ADD `Z` CHAR(30)")
    new.do("UPDATE `T` SET `Z`='zz' WHERE `K`='b'")
    new.do("DROP TABLE `Weg`")
    new.do("CREATE TABLE `Da` (`I` LONG NOT NULL, `J` CHAR(9) PRIMARY KEY `I`)")
    new.do("INSERT INTO `Da` (`I`,`J`) VALUES (5,'fünf')")
    new.do("UPDATE `Wide` SET `C1`=5, `C15`=15, `C16`=16, `C19`=19")
    new.do("INSERT INTO `Wide` (`C0`,`C19`) VALUES (7,8)")
    new.do("UPDATE `Property` SET `Value`='2.0' WHERE `Property`='ProductVersion'")
    new.close()
    old, new = Database(TEMP / "alt.msi"), Database(TEMP / "neu.msi")
    windows.transform(new, old, TEMP / "neu.mst", 0x1F, 0x823)
    old.close(False)
    new.close(False)
    for name in ("alt.msi", "neu.msi", "neu.mst"):
        (HERE / name).write_bytes((TEMP / name).read_bytes())


queries()
transforms()
for path in windows.KEPT:
    Path(path).unlink()
