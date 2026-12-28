# stk.py LOG PROZESS BASIS DLL: Rücksprungadressen aus dem Stapel des Absturzes in der DLL (nur nach einem call), dazu Funktionsanfang
import sys,re,struct,bisect
log,p,base,dll=sys.argv[1],sys.argv[2],int(sys.argv[3],16),sys.argv[4]
d=open(dll,'rb').read(); pe=struct.unpack_from('<I',d,0x3c)[0]; n,opt=struct.unpack_from('<H',d,pe+6)[0],struct.unpack_from('<H',d,pe+20)[0]
image=struct.unpack_from('<Q',d,pe+48)[0]; size=struct.unpack_from('<I',d,pe+80)[0]
sec=[struct.unpack_from('<IIII',d,pe+24+opt+40*i+8) for i in range(n)]
def off(r):
    for vs,va,rs,ro in sec:
        if va<=r<va+rs: return ro+r-va
ex,es=struct.unpack_from('<II',d,pe+24+112+8*3); o=off(ex)
fn=[struct.unpack_from('<III',d,o+i) for i in range(0,es,12)]; st=[f[0] for f in fn]
print('Image',hex(image),'Größe',hex(size))
t=[l for l in open(log,encoding='utf8',errors='replace') if l.startswith(f'SPUR {p} AUSNAHME')][0]
for x in re.findall(r'\b[0-9a-f]{9,12}\b',t):
    r=int(x,16)-base
    if 0<r<size and off(r):
        i=bisect.bisect_right(st,r)-1; o=off(r); b=d[o-7:o]
        call=b[2]==0xe8 or b[5]==0xff or b[4]==0xff or b[1]==0xff or b[0]==0xff or b[3]==0xff
        f=fn[i] if st[i]<=r<fn[i][1] else None
        print(hex(r),hex(image+r),'Fkt',hex(f[0]) if f else '-', 'call' if call else '')
