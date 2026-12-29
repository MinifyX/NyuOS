# SPDX-License-Identifier: GPL-2.0-or-later
"""Baut das Soundpaket für Windows: python klaenge/paket.py ZIEL.zip

Darin liegen die Töne als WAV und zwei kleine Skripte. Sie ändern nur die Soundeinstellungen des angemeldeten Benutzers, Rechte braucht es keine.
Was bei Windows ab Werk still ist, bleibt es auch hier, die Töne dafür liegen aber bei. Zum Umwandeln muss ffmpeg da sein."""
import json, subprocess, sys, zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).parent
MAP = json.loads((HERE / "zuordnung.json").read_text(encoding="utf-8"))
# Diese drei Gruppen kennt Windows.
EXPLORER = "ActivatingDocument BlockedPopup EmptyRecycleBin FeedDiscovered MoveMenuItem Navigating SecurityBand".split()
SPEECH = "DisNumbersSound HubOffSound HubOnSound HubSleepSound MisrecoSound PanelSound".split()
# Dafür hat Windows keinen Anlass. Die Dateien liegen trotzdem bei. Den Startton hält Windows in einer Systemdatei fest.
OWN = "SystemStart SystemStart-Auftauchen SystemStart-ZweiToene Lautstaerke Bildschirmfoto MikrofonAus MikrofonAn Virus Fertig".split()
HEAD = """@echo off
setlocal
chcp 65001 >nul
set "PLAN=HKCU\\AppEvents\\Schemes"
set "ORT=%LOCALAPPDATA%\\NyuOS\\Klaenge"
"""
INSTALL = """if not exist "%~dp0Klaenge\\NyuOS Information.wav" (
  echo Bitte das Zip erst ganz entpacken. / Please extract the whole zip first.
  pause
  exit /b 1
)
mkdir "%ORT%" 2>nul
rem Nur beim ersten Mal sichern, sonst waeren es beim zweiten schon unsere.
if not exist "%ORT%\\vorher.reg" reg export "%PLAN%" "%ORT%\\vorher.reg" /y >nul || goto fehler
copy /y "%~dp0Klaenge\\*.wav" "%ORT%\\" >nul || goto fehler
copy /y "%~dp0Entfernen.cmd" "%ORT%\\" >nul || goto fehler
reg add "%PLAN%\\Names\\NyuOS" /ve /d "NyuOS" /f >nul || goto fehler
{lines}
reg add "%PLAN%" /ve /d "NyuOS" /f >nul || goto fehler
echo.
echo Fertig, Windows klingt jetzt wie NyuOS.
echo Zurueck geht es mit Entfernen.cmd oder in den Soundeinstellungen.
echo.
echo Done, Windows now sounds like NyuOS.
echo To go back, run Entfernen.cmd or pick another scheme in the sound settings.
start "" /min powershell -NoProfile -Command "(New-Object Media.SoundPlayer '%ORT%\\NyuOS Systemstart Perlen.wav').PlaySync()"
pause
exit /b 0
:ton
rem Gruppe, Anlass, Datei
set "DATEI="
if not "%~3"=="" set "DATEI=%ORT%\\NyuOS %~3.wav"
reg add "%PLAN%\\Apps\\%~1\\%~2\\NyuOS" /ve /d "%DATEI%" /f >nul || set "SCHLECHT=1"
reg add "%PLAN%\\Apps\\%~1\\%~2\\.Current" /ve /d "%DATEI%" /f >nul || set "SCHLECHT=1"
exit /b 0
:fehler
echo Das hat nicht geklappt. / Something went wrong.
pause
exit /b 1
"""
REMOVE = """if not exist "%ORT%\\vorher.reg" (
  echo Das Soundpaket ist nicht installiert. / The sound pack is not installed.
  pause
  exit /b 1
)
rem Wer inzwischen etwas anderes gewaehlt hat, behaelt es.
reg query "%PLAN%" /ve | "%SystemRoot%\\System32\\findstr.exe" /e "NyuOS" >nul && reg import "%ORT%\\vorher.reg" >nul 2>&1
reg delete "%PLAN%\\Names\\NyuOS" /f >nul 2>&1
{lines}
del /q "%ORT%\\*.wav" "%ORT%\\vorher.reg"
echo Entfernt, deine alten Toene sind wieder da. / Removed, your previous sounds are back.
pause
rem Loescht sich am Ende selbst, falls es aus dem Ordner dort laeuft.
(goto) 2>nul & del /q "%ORT%\\Entfernen.cmd" & rmdir "%ORT%" 2>nul & rmdir "%LOCALAPPDATA%\\NyuOS" 2>nul
"""
READ = """NyuOS-Klänge für Windows

Zip ganz entpacken und Installieren.cmd doppelt anklicken. Rechte als Administrator braucht es nicht.
Warnt Windows vor einer unbekannten Datei: "Weitere Informationen", dann "Trotzdem ausführen". Du kannst beide Skripte vorher mit dem Editor ansehen.

Deine jetzigen Töne werden vorher gesichert. Entfernen.cmd holt sie zurück.
In den Soundeinstellungen von Windows steht danach das Schema "NyuOS". Dort kannst du jeden Ton einzeln tauschen, alle Dateien fangen mit "NyuOS" an.
Der Startton von Windows steckt in einer Systemdatei, den ändert das Paket nicht.

---

NyuOS sounds for Windows

Extract the whole zip and double-click Installieren.cmd. No administrator rights needed.
If Windows warns about an unknown file: "More info", then "Run anyway". You can read both scripts in Notepad first.

Your current sounds are saved first. Entfernen.cmd brings them back.
In the Windows sound settings you will find the scheme "NyuOS". There you can change every sound, all files start with "NyuOS".
The Windows startup sound lives in a system file, this pack does not touch it.

https://nyuos.de/   GPL-2.0-or-later, https://github.com/MinifyX/NyuOS/tree/main/klaenge
"""


def events():
    """(Gruppe, Anlass, Name der Datei oder leer)"""
    names = [name for name in MAP["namen"] if name not in OWN] + list(MAP["gleich"]) + MAP["stumm"]
    for name in sorted(names):
        file = "" if name in MAP["aus"] or name in MAP["stumm"] else MAP["namen"][MAP["gleich"].get(name, name)]
        yield "Explorer" if name in EXPLORER else "sapisvr" if name in SPEECH else ".Default", name, file


def wav(file):
    return subprocess.run(["ffmpeg", "-v", "error", "-i", str(file), "-map_metadata", "-1", "-fflags", "+bitexact", "-c:a", "pcm_s16le", "-f", "wav", "pipe:1"], check=True, capture_output=True).stdout


def fix(data):
    """In eine Leitung kann ffmpeg die Länge nicht eintragen."""
    at = data.index(b"data")
    size = len(data) - at - 8
    return data[:4] + (len(data) - 8).to_bytes(4, "little") + data[8:at + 4] + size.to_bytes(4, "little") + data[at + 8:]


def build(target):
    files = {file.stem: file for file in HERE.glob("*.flac")}
    assert set(files) == set(MAP["namen"]), set(files) ^ set(MAP["namen"])
    with ThreadPoolExecutor(6) as pool:
        sounds = dict(zip(files, pool.map(lambda name: fix(wav(files[name])), files)))
    calls = "\n".join(f'call :ton "{group}" "{name}" "{file}"' for group, name, file in events()) + '\nif defined SCHLECHT goto fehler'
    gone = "\n".join(f'reg delete "%PLAN%\\Apps\\{group}\\{name}\\NyuOS" /f >nul 2>&1' for group, name, _ in events())
    script = lambda text: (HEAD + text).replace("\n", "\r\n").encode("ascii")
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as pack:
        def add(name, data):
            info = zipfile.ZipInfo(f"NyuOS-Klaenge/{name}", (2026, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            pack.writestr(info, data)
        add("Installieren.cmd", script(INSTALL.replace("{lines}", calls)))
        add("Entfernen.cmd", script(REMOVE.replace("{lines}", gone)))
        add("Lies mich - Read me.txt", ("\ufeff" + READ).replace("\n", "\r\n").encode())
        for name, data in sorted(sounds.items()):
            add(f"Klaenge/NyuOS {MAP['namen'][name]}.wav", data)
    print(f"{target}: {len(sounds)} Töne, {Path(target).stat().st_size // 1024} KiB")


if __name__ == "__main__":
    build(sys.argv[1])
