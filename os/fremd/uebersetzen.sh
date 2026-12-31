#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
# Übersetzt die Prüfprogramme für 32 Bit nach fremd/32, mit BITS=64 für 64 Bit nach fremd, mit dem Compiler von Visual Studio 2022. Das Soll kommt vom Windows dieses PCs.
# Aufruf aus fremd/: sh uebersetzen.sh [NAME…], ohne Namen alle
set -e
[ "$BITS" = 64 ] && CPU=x64 TARGET=. || CPU=x86 TARGET=32
VS=$(ls -d "/c/Program Files (x86)/Microsoft Visual Studio/2022/"*/VC/Tools/MSVC/* | tail -1)
KIT="/c/Program Files (x86)/Windows Kits/10"
VERSION=$(ls "$KIT/Include" | tail -1)
export INCLUDE="$(cygpath -w "$VS/include");$(for part in ucrt um shared; do cygpath -w "$KIT/Include/$VERSION/$part"; done | tr '\n' ';')"
export LIB="$(cygpath -w "$VS/lib/$CPU");$(for part in ucrt um; do cygpath -w "$KIT/Lib/$VERSION/$part/$CPU"; done | tr '\n' ';')"
export PATH="$VS/bin/Hostx64/$CPU:$VS/bin/Hostx64/x64:$KIT/bin/$VERSION/x64:$PATH" MSYS2_ARG_CONV_EXCL='*'
SOURCE=$(pwd -W)
WORK=${WORK:-$(mktemp -d)}
cd "$WORK"
CL="cl /nologo /O1 /MD /EHsc /utf-8 /w /c"
for name in ${@:-sprache c2013 cpp cpp2013 abfangen}; do
    objects=$name.obj
    case $name in
        sprache)
            ${CL%/EHsc*}/EHs /utf-8 /w /c /std:c++17 "$SOURCE/$name.cpp"
            $CL /DUNIT=x87 $([ $CPU = x86 ] && echo /arch:IA32) /Fox87.obj "$SOURCE/rechnen.c"
            $CL /DUNIT=sse /Fosse.obj "$SOURCE/rechnen.c"
            objects="$name.obj x87.obj sse.obj" ;;
        abfangen) ${CL%/EHsc*}/EHa /Od /utf-8 /w /c /std:c++17 "$SOURCE/$name.cpp" ;;
        *) $CL /std:c++20 "$SOURCE/$name.cpp" ;;
    esac
    rm -f $name.txt
    # Erst ohne Soll laufen lassen, dann kommt sein Ergebnis hinein.
    echo leer > $name.txt
    echo "1 10 \"$name.txt\"" > $name.rc
    for step in 1 2; do
        rc /nologo $name.rc
        link /nologo /Brepro /out:$name.exe $objects $name.res
        if [ $step = 1 ]; then rm $name.txt; ./$name.exe || { echo "$name bricht ab: $?"; exit 1; }; fi
    done
    cp $name.txt "$SOURCE/$TARGET/"
    cp $name.exe "$SOURCE/$TARGET/"
done
cd "$SOURCE"
[ -n "$KEEP" ] || rm -r "$WORK"
