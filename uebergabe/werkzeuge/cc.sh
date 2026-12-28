# cc.sh DATEI.c [ARGUMENTE…]: übersetzt mit 64 und 32 Bit und führt auf diesem Windows aus
F=$(cd $(dirname $1); pwd -W)/$(basename $1); N=$(basename $1 | sed 's/\.[^.]*$//'); shift
VS=$(ls -d "/c/Program Files (x86)/Microsoft Visual Studio/2022/"*/VC/Tools/MSVC/* | tail -1); KIT="/c/Program Files (x86)/Windows Kits/10"; V=$(ls "$KIT/Include" | tail -1)
for CPU in ${CPUS:-x64 x86}; do ( W=$(mktemp -d); cd $W
export INCLUDE="$(cygpath -w "$VS/include");$(for p in ucrt um shared winrt; do cygpath -w "$KIT/Include/$V/$p"; done | tr '\n' ';')"
export LIB="$(cygpath -w "$VS/lib/$CPU");$(for p in ucrt um; do cygpath -w "$KIT/Lib/$V/$p/$CPU"; done | tr '\n' ';')"
export PATH="$VS/bin/Hostx64/$CPU:$VS/bin/Hostx64/x64:$KIT/bin/$V/x64:$PATH" MSYS2_ARG_CONV_EXCL='*'
cl /nologo /O1 /MD /utf-8 /W3 $CLX "$F" /link /Brepro $LNK > cl.txt || { cat cl.txt; exit 1; }
echo "== $CPU"; ./$N.exe "$@"; echo "endet mit $?"
if [ -n "$NACH" ]; then [ $CPU = x64 ] && cp $N.exe "$NACH/" || cp $N.exe "$NACH/32/"; fi ); done
