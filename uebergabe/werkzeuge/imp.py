import struct,sys,os
def pe(path):
    d=open(path,'rb').read(); p=struct.unpack_from('<I',d,60)[0]; n,=struct.unpack_from('<H',d,p+6); o,=struct.unpack_from('<H',d,p+20)
    wide=struct.unpack_from('<H',d,p+24)[0]==0x20b; dirs=p+24+(112 if wide else 96)
    sec=[struct.unpack_from('<4I',d,p+24+o+40*i+8) for i in range(n)]
    def at(r):
        for vs,va,rs,ro in sec:
            if va<=r<va+max(vs,rs): return r-va+ro
        return r
    def s(o): return d[o:d.index(b'\0',o)].decode('latin1')
    return d,wide,[struct.unpack_from('<II',d,dirs+8*i) for i in range(16)],at,s
def imports(path):
    d,wide,dirs,at,s=pe(path); out=[]
    for which,step,names in ((1,20,(3,0,4)),(13,32,(1,4,3))):
        r=dirs[which][0]
        if not r: continue
        o=at(r)
        while True:
            f=struct.unpack_from('<%dI'%(step//4),d,o); o+=step
            if not f[names[0]]: break
            lib=s(at(f[names[0]])).lower(); t=at(f[names[1]] or f[names[2]]); w=8 if wide else 4
            while True:
                v=int.from_bytes(d[t:t+w],'little'); t+=w
                if not v: break
                out.append((lib,v&0xffff if v>>(w*8-1) else s(at(v)+2),which==13))
    return wide,out
def exports(path):
    d,_,dirs,at,s=pe(path); r=dirs[0][0]
    if not r: return set()
    o=at(r); base,nf,nn,af,an,ao=struct.unpack_from('<6I',d,o+16)
    e={s(at(struct.unpack_from('<I',d,at(an)+4*i)[0])) for i in range(nn)}
    e|={base+i for i in range(nf) if struct.unpack_from('<I',d,at(af)+4*i)[0]}
    return e
