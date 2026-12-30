# SPDX-License-Identifier: GPL-2.0-or-later
"""Die Datenbankfunktionen der `msi.dll` dieses Windows. Installiert wird hier nie etwas, es geht nur um Dateien."""
import ctypes
from ctypes import byref, c_int, c_ulong, c_void_p, c_wchar_p, create_unicode_buffer

MSI = ctypes.WinDLL("msi")
MSI.MsiCreateRecord.restype = MSI.MsiGetLastErrorRecord.restype = c_ulong
MSI.MsiRecordGetInteger.restype = c_int
READ, TRANSACT, DIRECT, CREATE = range(4)
NO_MORE = 259


def text(record, at):
    size = c_ulong(0)
    code = MSI.MsiRecordGetStringW(record, at, create_unicode_buffer(1), byref(size))
    if code == 1804:
        length = c_ulong(0)
        MSI.MsiRecordReadStream(record, at, None, byref(length))
        return f"<{length.value} Bytes>"
    size = c_ulong(size.value + 1)
    buffer = create_unicode_buffer(size.value)
    code = MSI.MsiRecordGetStringW(record, at, buffer, byref(size))
    return buffer.value if code == 0 else f"<Fehler {code}>"


def fields(record):
    return [text(record, at) for at in range(1, MSI.MsiRecordGetFieldCount(record) + 1)]


def make(values):
    record = MSI.MsiCreateRecord(len(values))
    for at, value in enumerate(values, 1):
        if isinstance(value, int):
            MSI.MsiRecordSetInteger(record, at, value)
        elif isinstance(value, bytes):
            import os, tempfile
            handle, path = tempfile.mkstemp()
            os.write(handle, value)
            os.close(handle)
            assert MSI.MsiRecordSetStreamW(record, at, c_wchar_p(path)) == 0
            KEPT.append(path)
        elif value is not None:
            MSI.MsiRecordSetStringW(record, at, c_wchar_p(value))
    return record


KEPT = []


class Database:
    def __init__(self, path, mode=READ):
        self.path, self.handle = str(path), c_ulong()
        code = MSI.MsiOpenDatabaseW(c_wchar_p(self.path), c_void_p(mode), byref(self.handle))
        assert code == 0, (path, code)

    def problem(self):
        record = MSI.MsiGetLastErrorRecord()
        if not record:
            return ""
        parts = fields(record)
        MSI.MsiCloseHandle(record)
        return " " + "|".join(parts[:1] + parts[2:])

    def run(self, sql, *values):
        """Eine Zeile je Ergebnis, bei einem Fehler, was Windows dazu sagt"""
        view = c_ulong()
        code = MSI.MsiDatabaseOpenViewW(self.handle, c_wchar_p(sql), byref(view))
        if code:
            return [f"! {code}{self.problem()}"]
        given = make(values) if values else 0
        code = MSI.MsiViewExecute(view, given)
        MSI.MsiCloseHandle(given)
        if code:
            answer = [f"! {code}{self.problem()}"]
            MSI.MsiCloseHandle(view)
            return answer
        rows = []
        while True:
            record = c_ulong()
            code = MSI.MsiViewFetch(view, byref(record))
            if code:
                break
            rows.append("= " + "|".join(fields(record)))
            MSI.MsiCloseHandle(record)
        MSI.MsiViewClose(view)
        MSI.MsiCloseHandle(view)
        # Ein Auftrag ohne Ergebnis meldet das beim Abholen als Fehler.
        assert code in (NO_MORE, 1627), code
        return rows

    def do(self, sql, *values):
        answer = self.run(sql, *values)
        assert not answer or not answer[0].startswith("!"), (sql, answer)
        return answer

    def summary(self, **values):
        handle = c_ulong()
        assert MSI.MsiGetSummaryInformationW(self.handle, None, 20, byref(handle)) == 0
        for name, value in values.items():
            at = int(name.lstrip("_"))
            kind = 30 if isinstance(value, str) else 3 if at != 1 else 2
            assert MSI.MsiSummaryInfoSetPropertyW(handle, at, kind, value if isinstance(value, int) else 0, None, c_wchar_p(value) if isinstance(value, str) else None) == 0, name
        assert MSI.MsiSummaryInfoPersist(handle) == 0
        MSI.MsiCloseHandle(handle)

    def close(self, commit=True):
        code = MSI.MsiDatabaseCommit(self.handle) if commit else 0
        MSI.MsiCloseHandle(self.handle)
        assert code == 0, code


def transform(new, old, path, errors, checks):
    assert MSI.MsiDatabaseGenerateTransformW(new.handle, old.handle, c_wchar_p(str(path)), 0, 0) == 0
    assert MSI.MsiCreateTransformSummaryInfoW(new.handle, old.handle, c_wchar_p(str(path)), errors, checks) == 0
