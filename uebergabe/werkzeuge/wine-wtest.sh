# wtest.sh DLL CPU: übersetzt jede Testdatei von Wine als eigenes Programm nach bau/CPU/DLL_NAME.exe
W=$O/wine-quelle; D=$1; CPU=${2:-x64}
VS=$(ls -d "/c/Program Files (x86)/Microsoft Visual Studio/2022/"*/VC/Tools/MSVC/* | tail -1); KIT="/c/Program Files (x86)/Windows Kits/10"; V=$(ls "$KIT/Include" | tail -1)
export INCLUDE="$(cygpath -w $W/h);$(cygpath -w $W/wine/include);$(cygpath -w "$VS/include");$(for p in ucrt um shared winrt; do cygpath -w "$KIT/Include/$V/$p"; done | tr '\n' ';')$(cygpath -w $W/wine/dlls/$D/tests)"
export LIB="$(cygpath -w "$VS/lib/$CPU");$(for p in ucrt um; do cygpath -w "$KIT/Lib/$V/$p/$CPU"; done | tr '\n' ';')"
export PATH="$VS/bin/Hostx64/$CPU:$VS/bin/Hostx64/x64:$KIT/bin/$V/x64:$PATH" MSYS2_ARG_CONV_EXCL='*'
(cd $W/h; cl /nologo /c /O1 dbg.c /Fodbg-$CPU.obj; lib /nologo /def:mehr.def /machine:$CPU /out:mehr-$CPU.lib) > $W/h/vorab.txt 2>&1
one() { F=$1; N=$D"_"$(basename $F .c); B=$W/bau/$CPU/$N.d; mkdir -p $B; cd $B
  cl /nologo /Zc:preprocessor /O1 /MD /utf-8 /w /DSTANDALONE /D_CRT_SECURE_NO_WARNINGS /D_CRT_NONSTDC_NO_WARNINGS /FI"$(cygpath -w $W/h/vor.h)" "$(cygpath -w $F)" "$(cygpath -w $W/h/dbg-$CPU.obj)" /Fe$N.exe /link /Brepro user32.lib gdi32.lib advapi32.lib ole32.lib ntdll.lib shell32.lib "$(cygpath -w $W/h/mehr-$CPU.lib)" > cl.txt 2>&1 && cp $N.exe ../ && echo "ok $N" || echo "FEHLT $N $(grep -c error cl.txt)"; }
export -f one; export W D CPU
ls $W/wine/dlls/$D/tests/*.c | grep -v 'testdll\|dummy' | xargs -P 3 -I{} bash -c 'one {}'
