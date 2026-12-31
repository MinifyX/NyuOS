#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
# Übersetzt editorhilfen.c mit Visual Studio 2022. Aufruf aus fremd/: sh editorhilfen.sh
set -e
VS=$(ls -d "/c/Program Files (x86)/Microsoft Visual Studio/2022/"*/VC/Tools/MSVC/* | tail -1)
KIT="/c/Program Files (x86)/Windows Kits/10"
VERSION=$(ls "$KIT/Include" | tail -1)
export INCLUDE="$(cygpath -w "$VS/include");$(for part in ucrt um shared; do cygpath -w "$KIT/Include/$VERSION/$part"; done | tr '\n' ';')"
export LIB="$(cygpath -w "$VS/lib/x64");$(for part in ucrt um; do cygpath -w "$KIT/Lib/$VERSION/$part/x64"; done | tr '\n' ';')"
export PATH="$VS/bin/Hostx64/x64:$PATH" MSYS2_ARG_CONV_EXCL='*'
SOURCE=$(pwd -W)
WORK=$(mktemp -d)
cd "$WORK"
cl /nologo /O1 /MD /utf-8 /w "$SOURCE/editorhilfen.c" /link /Brepro /subsystem:console \
    comctl32.lib comdlg32.lib shell32.lib gdi32.lib user32.lib advapi32.lib ole32.lib uuid.lib shlwapi.lib version.lib
cp editorhilfen.exe "$SOURCE/"
cd "$SOURCE"
rm -r "$WORK"
