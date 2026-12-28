# basis.py LOG PID DLL: Ladeadresse finden, bei der die meisten Stapelwerte hinter einem CALL stehen
import sys,re,struct
log,pid,dll=sys.argv[1:4]
d=open(dll,'rb').read(); pe=struct.unpack_from('<I',d,60)[0]; n,opt=struct.unpack_from('<H',d,pe+6)[0],struct.unpack_from('<H',d,pe+20)[0]
size=struct.unpack_from('<I',d,pe+24+56)[0]; secs=[struct.unpack_from('<IIII',d,pe+24+opt+40*i+8) for i in range(n)]
text=max(secs[:1],key=lambda s:s[0])
line=[l for l in open(log,encoding='utf8',errors='replace') if f'SPUR {pid} AUSNAHME' in l][0]
at=int(re.search(r'bei ([0-9a-f]+)',line)[1],16); words=[int(x,16) for x in line.split('Stapel',1)[1].split() if re.fullmatch('[0-9a-f]+',x)]
def call(rva):
    vs,va,rs,rp=text
    if not va+7<=rva<va+vs: return 0
    o=rva-va+rp
    if d[o-5]==0xe8: 
        t=rva+struct.unpack_from('<i',d,o-4)[0]; return 1 if va<=t<va+vs else 0
    return 1 if (d[o-6:o-4]==b'\xff\x15' or (d[o-2]==0xff and 0xd0<=d[o-1]<=0xd7) or (d[o-3]==0xff and 0x50<=d[o-2]<=0x57)) else 0
best=[]
for base in range((at-size)&~0xffff,at+1,0x10000):
    r=at-base; vs,va,rs,rp=text
    if not va<=r<va+vs: continue

    best.append((sum(call(w-base) for w in words),base,r))
best.sort(reverse=True)
for b in best[:4]: print(b[0],hex(b[1]),'RVA',hex(b[2]))
