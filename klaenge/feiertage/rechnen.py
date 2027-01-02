# SPDX-License-Identifier: GPL-2.0-or-later
"""Sounds of the holiday mode: python klaenge/feiertage/rechnen.py

Calculated only, no recordings, with the tools of ../rechnen.py. Mini approved all 24 on 2 January 2027.
Numpy and ffmpeg are needed. Nothing plays them yet, that comes with step HM4 in PLAN.md."""
import io, re, subprocess, wave
from pathlib import Path
import numpy as np
HERE = Path(__file__).parent
src = (HERE.parent / 'rechnen.py').read_text(encoding='utf-8')
# only the functions, not the sounds that are calculated between them
exec(src[:src.index('# ---- An und aus ----')])
for n in ('klopf','klack','glocke','holz','leer','tick','wisch'):
    exec(re.search(r'^def '+n+r'\(.*?(?=^\S)',src[src.index('def '+n+'('):],re.S|re.M)[0])
K={}
def put(tag,was,ziel,y,rt=1.6,an=.4,hell=3500,oben=9000): K[f'{tag}-{was}']=(halle(y,rt,an,hell,oben),ziel)
def schellen(y,z,st,n=3,mitte=.5):
    """Small sleigh bells: several tiny metal tones close together"""
    for k in range(n):
        for f in (4300,5150,6020,7350): klack(y,z+k*.018+Z.uniform(0,.006),st*(.5+.5*(k==0)),5000,11000,.006,mitte,[(f*Z.uniform(.98,1.02),.5,.05)])
def funkeln(y,z,lang,st,n):
    for k in range(n):
        t=z+lang*Z.uniform(0,1)**1.4; tick(y,t,st*Z.uniform(.3,1)*(1-(t-z)/lang*.7),2500,12000,.002,Z.uniform(.15,.85))
# ---- Christmas: glass, small bells, warm ground ----
T='weihnachten'
y=leer(5.2)
for f,s in (('F2',.5),('C3',.45),('A3',.3)): ton(y,.002,f,s,rein=.5,aus=.9,farbe=VOLL,steigt=.01)
for z,f,s in ((.1,'F5',.5),(.42,'C5',.45),(.74,'D5',.45),(1.06,'A4',.5),(1.5,'Bb4',.4),(1.82,'C5',.42),(2.14,'F5',.5),(2.16,'A5',.25)): glocke(y,z,f,s*.55,.8,.35+.08*(z*7%4),.1)
for z in (.1,.74,1.5,2.14): schellen(y,z,.09,3,.6)
put(T,'start',-25,y,2.4,.45)
y=leer(2.4)
for z,f in ((0,'C5'),(.14,'F5'),(.3,'A5')): glocke(y,z+.002,f,.4,.55,.5,.1)
ton(y,.002,'F3',.4,rein=.08,aus=.35,farbe=VOLL); schellen(y,.3,.1); put(T,'anmelden',-28,y,1.8)
y=leer(1.5); glocke(y,.002,'C5',.45,.3,.4,.12); glocke(y,.11,'F5',.45,.4,.6,.12); schellen(y,.11,.08,2); put(T,'dran',-29,y,1.2,.34)
y=leer(1.5); glocke(y,.002,'F5',.45,.3,.6,.12); glocke(y,.11,'C5',.45,.4,.4,.12); put(T,'weg',-29,y,1.2,.34)
y=leer(1.7); glocke(y,.002,'A5',.35,.35,.45,.1); glocke(y,.13,'D5',.4,.5,.55,.1); schellen(y,.002,.07,2); put(T,'mitteilung',-29,y,1.4)
y=leer(1.7)
for k in range(9): schellen(y,.02+k*.06,.1*(1-k*.08),2,.25+.06*k)
glocke(y,.58,'F4',.3,.35,.5,.1); put(T,'papierkorb',-31,y,1.)
# ---- St. Nicholas: a knock at the door, wood, one warm bell ----
T='nikolaus'
def tuer(y,z,st): klopf(y,z,150,st,.045,.25,.45); holz(y,z,'D3',st*.5,.05,.5)
y=leer(4.6)
for z,s in ((.05,.9),(.3,.8),(.55,1.)): tuer(y,z,s)
for f,s in (('G2',.45),('D3',.4)): ton(y,.9,f,s,rein=.4,aus=.8,farbe=VOLL,steigt=.01)
for z,f in ((1.,'D4'),(1.22,'G4'),(1.44,'B4'),(1.74,'A4'),(1.96,'D5')): holz(y,z,f,.6,.2,.4+.05*(z*5%3))
glocke(y,2.24,'G4',.35,1.,.5,.1); put(T,'start',-25,y,2.)
y=leer(2.2); tuer(y,.002,.7); tuer(y,.17,.8); holz(y,.38,'D4',.6,.18); holz(y,.5,'G4',.6,.22); glocke(y,.62,'B4',.25,.6,.5,.1); put(T,'anmelden',-28,y,1.5)
y=leer(1.3); holz(y,.002,'D4',.7,.12,.4); holz(y,.1,'G4',.7,.16,.6); put(T,'dran',-29,y,1.,.32)
y=leer(1.3); holz(y,.002,'G4',.7,.12,.6); holz(y,.1,'D4',.7,.16,.4); put(T,'weg',-29,y,1.,.32)
y=leer(1.6); tuer(y,.002,.55); tuer(y,.13,.65); glocke(y,.27,'D5',.3,.5,.5,.1); put(T,'mitteilung',-29,y,1.3)
y=leer(1.5)
for z,f,s in ((0,'G3',.6),(.05,'B3',.5),(.11,'E3',.6),(.18,'D4',.45),(.24,'A3',.5),(.33,'G3',.35),(.4,'D3',.45)): holz(y,z+.002,f,s,.06,.25+z*1.2)     # nuts rolling into a boot
put(T,'papierkorb',-31,y,.7,.28)
# ---- Halloween: hollow, sliding, a little wrong ----
T='halloween'
HOHL=(1,.05,.34,.03,.14)
y=leer(5.4)
for f,s in (('D2',.6),('A2',.4),('Ab3',.18)): ton(y,.002,f,s,rein=.9,aus=1.1,farbe=VOLL,steigt=0,wiege=.008,weit=14)
wasser(y,0,3.4,.09,250,900,.5)
ton(y,.5,'D4',.42,rein=.18,aus=.7,farbe=REIN,steigt=0,wiege=.014,gleit=('F4',.5)); ton(y,1.5,'Ab4',.4,rein=.16,aus=.8,farbe=REIN,steigt=0,wiege=.016,gleit=('D4',.9))
glocke(y,2.5,'D3',.35,1.2,.5,.12); put(T,'start',-25,y,3.,.5,2400,6000)
y=leer(2.6); ton(y,.002,'D3',.5,rein=.12,aus=.4,farbe=HOHL,steigt=0); ton(y,.18,'F4',.4,rein=.08,aus=.4,farbe=REIN,wiege=.014,steigt=0,gleit=('Ab4',.3)); glocke(y,.5,'D4',.25,.6,.5,.1); put(T,'anmelden',-28,y,2.2,.45,2400,6000)
y=leer(1.5); ton(y,.002,'D4',.6,rein=.02,aus=.1,farbe=HOHL,steigt=0); ton(y,.11,'Ab4',.5,rein=.02,aus=.14,farbe=HOHL,steigt=0); put(T,'dran',-29,y,1.5,.4,2400,6000)
y=leer(1.5); ton(y,.002,'Ab4',.5,rein=.02,aus=.1,farbe=HOHL,steigt=0); ton(y,.11,'D4',.6,rein=.02,aus=.16,farbe=HOHL,steigt=0,gleit=('Db4',.2)); put(T,'weg',-29,y,1.5,.4,2400,6000)
y=leer(1.9); ton(y,.002,'A4',.5,rein=.05,aus=.22,farbe=REIN,wiege=.018,steigt=0,gleit=('F4',.35)); ton(y,.03,'D4',.35,rein=.05,aus=.25,farbe=HOHL,steigt=0); put(T,'mitteilung',-29,y,1.9,.45,2400,6000)
y=leer(1.7)
for k in range(9): klack(y,.02+k*.052+.012*(k%2),.5*(1-k*.06),1200,5200,.004,.25+.06*k,[(1500+170*(k*5%4),.35,.012)])     # rattling bones
ton(y,.5,'D3',.4,rein=.04,aus=.16,farbe=HOHL,steigt=-.02); put(T,'papierkorb',-31,y,1.2,.35,2600,7000)
# ---- New Year: cork, glasses, rocket ----
T='silvester'
def rakete(y,z,st=1.):
    m=N(.55); a=N(z); u=np.arange(m)/SR; f=700+1500*(u/.55)**1.5; t=.12*st*np.sin(2*np.pi*np.cumsum(f)/SR)*(u/.55)**.5*np.minimum((.55-u)/.03,1); y[0,a:a+m]+=t*.6; y[1,a:a+m]+=t*.8
    wisch(y,z,.55,.05*st,2500,8000,True); klopf(y,z+.57,95,.9*st,.07,.3); funkeln(y,z+.62,.9,.16*st,46)
def korken(y,z,st=1.): klopf(y,z,330,.8*st,.014,-.5); tick(y,z,.25*st,900,5000,.004); wisch(y,z+.02,.3,.05*st,4000,12000,False)
def glaeser(y,z,f,st): 
    for v,s in ((f,1),(f*1.007,.7)): 
        for r,q,d in ((1,.6,.5),(2.32,.35,.3),(4.25,.16,.14)):
            a=N(z); m=min(N(2),y.shape[1]-a); u=np.arange(m)/SR; t=st*s*q*np.minimum(u/.0012,1)*np.exp(-u/d)*np.sin(2*np.pi*v*r*u); y[0,a:a+m]+=t*.65; y[1,a:a+m]+=t*.75
y=leer(5.)
rakete(y,.05)
for f,s in (('Bb2',.55),('F3',.45)): ton(y,.64,f,s,rein=.15,aus=.9,farbe=VOLL,steigt=.01)
for z,f in ((.66,'Bb4'),(.8,'D5'),(.94,'F5'),(1.1,'Bb5')): ton(y,z,f,.4,rein=.015,aus=.5,farbe=GLAS)
funkeln(y,1.3,1.5,.1,40); put(T,'start',-24.5,y,2.4,.4,4000,11000)
y=leer(2.4); korken(y,.01); glaeser(y,.3,1244,.3); glaeser(y,.37,1480,.25); ton(y,.3,'Bb3',.4,rein=.04,aus=.3,farbe=VOLL); put(T,'anmelden',-28,y,1.5,.34,4500,11000)
y=leer(1.3); korken(y,.01,1.); ton(y,.08,'F4',.45,rein=.015,aus=.1,farbe=GLAS); put(T,'dran',-29,y,.9,.28,4000,11000)
y=leer(1.3); ton(y,.002,'F4',.5,rein=.015,aus=.08,farbe=GLAS); ton(y,.1,'Bb3',.5,rein=.015,aus=.13,farbe=GLAS); funkeln(y,.14,.4,.05,12); put(T,'weg',-29,y,.9,.28,4000,11000)
y=leer(1.7); glaeser(y,.002,1318,.34); glaeser(y,.075,1568,.28); put(T,'mitteilung',-29,y,1.3,.34,4500,11000)
y=leer(1.8); wisch(y,.01,.3,.3,1500,7000,True); klopf(y,.3,110,.5,.05); funkeln(y,.32,.8,.2,40); put(T,'papierkorb',-31,y,1.,.3,4000,11000)
def raus(y,pfad,mehr):
    b=io.BytesIO(); w=wave.open(b,'wb'); w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000); w.writeframes(np.round(y.T*32767).clip(-32768,32767).astype('<i2').tobytes()); w.close()
    subprocess.run(['ffmpeg','-v','error','-y','-i','pipe:0',*mehr,pfad],input=b.getvalue(),check=True)
for name,(y,ziel) in K.items():
    y=y*10**((ziel-laut(y))/20); spitze=abs(y).max(); y=y*min(1,.85/spitze)
    ende=max(abs(y[:,-200:]).max(),1e-9)
    raus(y,HERE/f'{name}.flac',['-compression_level','12']); print(f'{name:26} {y.shape[1]/SR:4.1f} s  Spitze {min(spitze,.85):.2f}  Ende {ende:.5f}  laut {laut(y):.1f}')
