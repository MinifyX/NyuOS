#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
# Übersetzt fenster.exe mit dem Compiler von Visual Studio 2022. Es braucht nur die alte msvcrt.dll, die Bibliothek dazu entsteht
# hier aus den Namen. Aufruf aus fremd/: sh fenster.sh
set -e
VS=$(ls -d "/c/Program Files (x86)/Microsoft Visual Studio/2022/"*/VC/Tools/MSVC/* | tail -1)
KIT="/c/Program Files (x86)/Windows Kits/10"
VERSION=$(ls "$KIT/Include" | tail -1)
export INCLUDE="$(cygpath -w "$VS/include");$(for part in ucrt um shared; do cygpath -w "$KIT/Include/$VERSION/$part"; done | tr '\n' ';')"
export LIB="$(cygpath -w "$VS/lib/x64");$(cygpath -w "$KIT/Lib/$VERSION/um/x64")"
export PATH="$VS/bin/Hostx64/x64:$KIT/bin/$VERSION/x64:$PATH" MSYS2_ARG_CONV_EXCL='*'
SOURCE=$(pwd -W)
cd "${WORK:-$(mktemp -d)}"
printf '%s\n' "LIBRARY msvcrt.dll" EXPORTS __iob_func fflush printf puts sprintf strchr strcmp strlen strstr wcsstr memset memcpy > alt.def
# Die Header von heute holen stdout über eine Funktion, die es dort noch nicht gibt.
echo 'char *__iob_func(void); void *__acrt_iob_func(unsigned i) { return __iob_func() + 48 * i; }' > alt.c
lib /nologo /def:alt.def /machine:x64 /out:alt.lib
rc /nologo /c65001 /fo fenster.res /i "$SOURCE" "$SOURCE/fenster.rc"
cl /nologo /O2 /GS- /utf-8 /c /DWIN32_LEAN_AND_MEAN /D_NO_CRT_STDIO_INLINE "$SOURCE/fenster.c" alt.c
link /nologo /Brepro /nodefaultlib /entry:start /subsystem:console /out:fenster.exe fenster.obj alt.obj fenster.res alt.lib gdi32.lib user32.lib kernel32.lib
cp fenster.exe "$SOURCE"
