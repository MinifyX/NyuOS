# Namen von Windows-Funktionen als Text in Programmen, die es bei uns nicht gibt. Bekannte Namen kommen aus den Importbibliotheken des SDK.
import re,glob,sys,struct,os
kits=glob.glob(r'C:\Program Files (x86)\Windows Kits\10\Lib\*\um\x64')[-1]
def exports(p):
    d=open(p,'rb').read(); pe=struct.unpack_from('<I',d,60)[0]; n=struct.unpack_from('<H',d,pe+6)[0]; o=struct.unpack_from('<H',d,pe+20)[0]
    secs=[struct.unpack_from('<4I',d,pe+24+o+40*i+8) for i in range(n)]
    f=lambda a:next((a-v+r for vs,v,rs,r in secs if v<=a<v+max(vs,rs)),0)
    e=f(struct.unpack_from('<I',d,pe+24+112)[0]); c,na=struct.unpack_from('<I',d,e+24)[0],f(struct.unpack_from('<I',d,e+32)[0])
    out=set()
    for i in range(c):
        a=f(struct.unpack_from('<I',d,na+4*i)[0]); out.add(d[a:d.index(0,a)].decode())
    return out
own={}
for p in glob.glob('target/n/x86_64-pc-windows-msvc/release/*.dll'): own[os.path.basename(p)[:-4]]=exports(p)
everything=set().union(*own.values())
text=set()
for p in sys.argv[1:]: text|=set(m.decode() for m in re.findall(rb'(?<=\0)[A-Z][A-Za-z0-9_]{4,60}(?=\0)',open(p,'rb').read()))
for lib in ('ntdll','kernel32','user32','gdi32','advapi32','shell32','ole32','dwmapi','uxtheme','shcore','combase','ws2_32','iphlpapi','bcrypt','powrprof','propsys','dbghelp','psapi','userenv','wtsapi32','setupapi','cfgmgr32','avrt','d3d11','dxgi','dcomp','winmm'):
    p=kits+'\\'+lib+'.lib'
    if not os.path.exists(p): continue
    names=set(m.decode() for m in re.findall(rb'__imp_([A-Za-z0-9_]+)\0',open(p,'rb').read()))
    miss=sorted((names&text)-everything)
    if miss: print(lib+':',' '.join(miss))
