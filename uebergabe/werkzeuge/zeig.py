# zeig.py DLL VON BIS: Funktion mit dumpbin zerlegen, Texte und Importe daneben schreiben (Adressen ohne Image-Basis)
import sys,re,struct,subprocess,os
dll,a,b=sys.argv[1],int(sys.argv[2],16),int(sys.argv[3],16)
d=open(dll,'rb').read(); pe=struct.unpack_from('<I',d,0x3c)[0]; n,opt=struct.unpack_from('<H',d,pe+6)[0],struct.unpack_from('<H',d,pe+20)[0]
image=0x180000000
image=struct.unpack_from('<Q',d,pe+48)[0]
sec=[struct.unpack_from('<IIII',d,pe+24+opt+40*i+8) for i in range(n)]
def off(r):
    for vs,va,rs,ro in sec:
        if va<=r<va+rs: return ro+r-va
def cstr(o,w=1):
    e=d.find(b'\0'*w,o,o+400); return d[o:e]
imp={}
def table(i,step,name_at,iat,int_):
    r,_=struct.unpack_from('<II',d,pe+24+112+8*i); o=off(r) if r else None
    while o:
        v=struct.unpack_from('<8I',d,o)[:step]
        if not v[name_at]: break
        lib=cstr(off(v[name_at])).decode(); k=0
        while True:
            t=struct.unpack_from('<Q',d,off(v[int_])+8*k)[0]
            if not t: break
            imp[v[iat]+8*k]=lib+'!'+(str(t&0xffff) if t>>63 else cstr(off(t)+2).decode()); k+=1
        o+=4*step
table(1,5,3,4,0); table(13,8,1,3,4)
bin='C:/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/VC/Tools/MSVC/14.44.35207/bin/Hostx64/x64/dumpbin.exe'
out=subprocess.run([bin,'/disasm:nobytes',f'/range:0x{image+a:x},0x{image+b:x}',dll],capture_output=True,text=True).stdout
for l in out.splitlines():
    if not re.match(r'\s+[0-9A-F]{16}:',l): continue
    m=re.findall(r'\b0*1[89][0-9A-F]{7}h?\b',l[19:]); note=''
    for x in m:
        r=int(x.rstrip('h'),16)-image; o=off(r)
        if r in imp: note=' ; '+imp[r]
        elif o:
            s=cstr(o); 
            if len(s)>3 and all(32<=c<127 for c in s): note=' ; "'+s.decode()[:200]+'"'
            else:
                s=d[o:o+300].split(b'\0\0')[0]
                if len(s)>6 and all(s[i]==0 for i in range(1,len(s),2)) and all(32<=c<127 for c in s[::2]): note=' ; L"'+s[::2].decode()+'"'
    print(l.strip()[8:]+note)
