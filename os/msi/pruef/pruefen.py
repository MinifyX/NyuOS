# SPDX-License-Identifier: GPL-2.0-or-later
"""Liest mit der `msi.dll` von Windows, was NyuOS geschrieben hat. Vorher den Kistentest mit `MSI_ZIEL=ORDNER` laufen lassen.

  python pruefen.py ORDNER
"""
import sys
from ctypes import c_wchar_p
from pathlib import Path

from windows import MSI, TRANSACT, Database

HERE, folder = Path(__file__).resolve().parent, Path(sys.argv[1])
TABLES = [f"SELECT * FROM `{name}`" for name in ("Property", "T", "Wide", "_Columns")]


def rows(database, sql):
    """Ob eine Spalte aus einer Transformation das Bit 0x100 hat, hängt bei Windows davon ab, was vorher geladen war."""
    all = [row.split("|") for row in database.run(sql)]
    return sorted("|".join(row[:-1] + [str(int(row[-1]) & ~0x100)] if "_Columns" in sql else row) for row in all)


own, wanted = Database(folder / "eigen.msi", TRANSACT), Database(HERE / "alt.msi")
for sql in TABLES:
    assert rows(own, sql) == rows(wanted, sql), (sql, own.run(sql), wanted.run(sql))
wanted.close(False)
assert MSI.MsiDatabaseApplyTransformW(own.handle, c_wchar_p(str(folder / "eigen.mst")), 0) == 0, own.problem()
wanted = Database(HERE / "neu.msi")
for sql in TABLES + ["SELECT * FROM `Da`"]:
    assert rows(own, sql) == rows(wanted, sql), (sql, own.run(sql), wanted.run(sql))
own.close()
wanted.close(False)
print("Windows liest alles richtig.")
