#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
# Übersetzt steuerung.c mit Visual Studio 2022. Das Programm soll wie ältere msvcrt.dll benutzen, dafür entsteht deren Importliste hier.
# Aufruf aus fremd/: sh steuerung.sh
set -e
VS=$(ls -d "/c/Program Files (x86)/Microsoft Visual Studio/2022/"*/VC/Tools/MSVC/* | tail -1)
KIT="/c/Program Files (x86)/Windows Kits/10"
VERSION=$(ls "$KIT/Include" | tail -1)
export INCLUDE="$(cygpath -w "$VS/include");$(for part in ucrt um shared; do cygpath -w "$KIT/Include/$VERSION/$part"; done | tr '\n' ';')"
export LIB="$(cygpath -w "$KIT/Lib/$VERSION/um/x64")"
export PATH="$VS/bin/Hostx64/x64:$PATH" MSYS2_ARG_CONV_EXCL='*'
SOURCE=$(pwd -W)
WORK=$(mktemp -d)
cd "$WORK"
printf '%s\n' 'LIBRARY msvcrt.dll' EXPORTS printf fflush strcmp strncmp strlen strcpy strcat strtol atoi sprintf memcmp memcpy memset > msvcrt.def
lib /nologo /def:msvcrt.def /machine:x64 /out:old.lib
cl /nologo /O1 /GS- /Gs99999 /utf-8 /w /Zl /D_NO_CRT_STDIO_INLINE /c "$SOURCE/steuerung.c"
link /nologo /Brepro /nodefaultlib /entry:start /subsystem:console /out:steuerung.exe steuerung.obj old.lib \
    comctl32.lib comdlg32.lib shell32.lib gdi32.lib user32.lib kernel32.lib
cp steuerung.exe "$SOURCE/"
cd "$SOURCE"
rm -r "$WORK"
