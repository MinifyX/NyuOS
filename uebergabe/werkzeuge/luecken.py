# Was einem Programm an Funktionen fehlt: luecken.py ORDNER_DES_PROGRAMMS DATEI…
import os,re,sys,collections
sys.path.insert(0,os.environ['TMP']+'/ich'); from imp import imports,exports
src=open('windows/ntdll/src/loader.rs',encoding='utf8').read()
body=src[src.index('fn real_name'):src.index('const PROTECTED')]
names={}
for left,right in re.findall(r'((?:"[^"]+"\s*\|?\s*)+)=>\s*"([^"]+)"',body):
    for n in re.findall(r'"([^"]+)"',left): names[n]=right
def real(n):
    if n in names: return names[n]
    if n.startswith('api-ms-win-crt-'): return 'msvcrt.dll'
    if n.startswith('api-ms-win-security-'): return 'advapi32.dll'
    if n.startswith('api-ms-win-core-registry-'): return 'advapi32.dll'
    if n.startswith('api-ms-win-core-version-'): return 'sysmisc.dll'
    if n.startswith('api-ms-win-core-winrt-') or n.startswith('api-ms-win-core-com-'): return 'ole32.dll'
    if n.startswith('api-ms-win-core-') or n=='kernelbase.dll': return 'kernel32.dll'
    return n
cache={}
def have(lib,wide):
    k=(lib,wide)
    if k not in cache:
        p=f"target/n/{'x86_64' if wide else 'i686'}-pc-windows-msvc/release/{lib}"
        cache[k]=exports(p) if os.path.exists(p) else None
    return cache[k]
root=sys.argv[1]; all_=collections.defaultdict(lambda: collections.defaultdict(set))
for f in sys.argv[2:]:
    p=os.path.join(root,f); own={x.lower() for x in os.listdir(os.path.dirname(p))}
    wide,im=imports(p)
    for lib,name,late in im:
        r=real(lib)
        if lib in own and r not in ('msvcrt.dll','msvcp140.dll'): continue
        h=have(r,wide)
        if h is None: all_[(late,wide)][f'BIBLIOTHEK {lib}'].add(name)
        elif name not in h: all_[(late,wide)][f'{lib}'].add(name)
for (late,wide),libs in sorted(all_.items()):
    print(f"=== {'64' if wide else '32'} Bit, {'verzögert' if late else 'SOFORT'}: {sum(map(len,libs.values()))}")
    for lib,ns in sorted(libs.items()): print(f"{lib} ({len(ns)}):",' '.join(sorted(map(str,ns))))
