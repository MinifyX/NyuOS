# SPDX-License-Identifier: GPL-2.0-or-later
"""So sind die Klänge gerechnet, ohne eine einzige fremde Aufnahme. Gültig sind die FLAC-Dateien daneben, denn genau die wurden angehört und ausgesucht.

Nach einer Änderung schreibt `python rechnen.py NAME …` nur die genannten neu. „Lautstaerke“ (Strömung) und „Bildschirmfoto“ (der Verschluss einer FX3, selbst aufgenommen) entstehen nicht hier.
"""
import re, zlib
import numpy as np
SR=48000; Z=np.random.default_rng(7)
def N(s): return int(s*SR)
def hz(name):
    m=re.fullmatch(r'([A-G])(b|#)?(\d)',name); h={'C':0,'D':2,'E':4,'F':5,'G':7,'A':9,'B':11}[m[1]]+{'b':-1,'#':1,None:0}[m[2]]
    return 440*2**((h+12*(int(m[3])+1)-69)/12)
def band(x,lo,hi):
    F=np.fft.rfft(x); f=np.fft.rfftfreq(len(x),1/SR)
    return np.fft.irfft(F/np.sqrt(1+(lo/np.maximum(f,1))**4)/np.sqrt(1+(f/hi)**4),len(x))
def huelle(u,rein,aus): return np.where(u<rein,.5-.5*np.cos(np.pi*np.minimum(u/rein,1)),1)*np.exp(-np.maximum(u-rein*.6,0)/aus)
WARM=(1,.28,.12,.05); GLAS=(1,.1,.16,.03,.05); REIN=(1,.06); VOLL=(1,.4,.16,.06)
def ton(y,start,f,stark,rein=.05,aus=.13,steigt=.03,farbe=WARM,weit=8,wiege=.005,gleit=None,mitte=.5):
    """Drei Stimmen, links und rechts verschieden. Obertöne kommen später und gehen früher. gleit: (Zielhöhe, Dauer)"""
    f=hz(f) if isinstance(f,str) else f
    a=N(start); m=min(N(rein+aus*8),y.shape[1]-a)
    if m<=0: return
    u=np.arange(m)/SR
    lauf=1+steigt*(1-np.exp(-u/(rein*2)))
    if gleit: lauf=lauf*(((hz(gleit[0]) if isinstance(gleit[0],str) else gleit[0])/f)**(1-(1-np.clip(u/gleit[1],0,1))**3))
    for cent,links in ((-weit,.8),(0,.5),(weit*1.1,.2)):
        links=np.clip(links+mitte-.5,.05,.95)
        ph=2*np.pi*np.cumsum(f*2**(cent/1200)*(lauf+wiege*np.sin(2*np.pi*5.2*u+cent)))/SR+Z.uniform(0,.6)
        t=np.zeros(m)
        for k,o in enumerate(farbe,1):
            if k*f<9000: t+=o*huelle(np.clip(u-(k-1)*rein*.25,0,None),rein*(1+.3*(k-1)),aus*.6**(k-1))*np.sin(k*ph)
        y[0,a:a+m]+=stark*t*np.sqrt(links); y[1,a:a+m]+=stark*t*np.sqrt(1-links)
def perle(y,start,f,stark,links=.5,hoch=.25):
    """Winzige Luftblase, deren Ton steigt"""
    f=hz(f) if isinstance(f,str) else f; a=N(start); m=min(N(.2),y.shape[1]-a); u=np.arange(m)/SR
    t=stark*huelle(u,.01,.02)*np.sin(2*np.pi*f*(u*(1+hoch)-hoch*.02*(1-np.exp(-u/.02))))
    y[0,a:a+m]+=t*np.sqrt(links); y[1,a:a+m]+=t*np.sqrt(1-links)
def wasser(y,start,lang,stark,lo,hi,rein=.4):
    """Leises Rauschen, wie Wasser, das vorbeizieht"""
    a=N(start); m=min(N(lang),y.shape[1]-a); u=np.linspace(0,1,m); h=np.where(u<rein,np.sin(np.pi/2*u/rein)**2,np.cos(np.pi/2*(u-rein)/(1-rein))**2)
    for s in range(2): y[s,a:a+m]+=stark*h*band(Z.standard_normal(m),lo,hi)
def halle(y,rt,anteil,hell,oben=3000,kreis=None):
    n=y.shape[1]; t=np.arange(n)/SR; a=[]
    for s in range(2):
        h=Z.standard_normal(n)*np.exp(-6.9*t/rt)*np.clip((t-.006)/.012,0,1); h=band(h,250,hell); h/=np.sqrt((h**2).sum())
        for k in range(5): h[int((.006+Z.uniform(.001,.022))*SR)]+=Z.choice([-1,1])*.22*.75**k
        a.append(np.fft.irfft(np.fft.rfft(y[s],2*n)*np.fft.rfft(h,2*n),2*n)[:n])
    y=y+anteil*np.stack([.8*a[0]+.35*a[1],.8*a[1]+.35*a[0]]); y=np.stack([band(s,55,oben) for s in y])
    if kreis:                                    # Der Nachklang vom Ende gehört an den Anfang, dann läuft es endlos ohne Naht.
        k=N(kreis); z=y[:,:k].copy(); rest=y[:,k:]; z[:,:rest.shape[1]]+=rest[:,:k]; return z
    e=min(N(.25),n//3); y[:,-e:]*=.5+.5*np.cos(np.linspace(0,np.pi,e)); return y
def laut(y):
    x=y.mean(0); F=np.fft.rfft(x); f=np.fft.rfftfreq(len(x),1/SR)+1e-9
    A=1.26*12194**2*f**4/((f**2+20.6**2)*np.sqrt((f**2+107.7**2)*(f**2+737.9**2))*(f**2+12194**2))
    a=np.fft.irfft(F*A,len(x)); w=min(N(.05),len(x)); return 20*np.log10(np.sqrt(np.convolve(a*a,np.ones(w)/w,'same').max())+1e-9)

def kurz(sek,noten,rt=1.,anteil=.38,hell=1500,oben=3000,perlen=(),rauschen=(),**alle):
    y=np.zeros((2,N(sek)))
    for zeit,f,stark,*mehr in noten:
        for eine in (f.split('+') if isinstance(f,str) else [f]): ton(y,zeit+.002,eine,stark,**{**alle,**(mehr[0] if mehr else {})})
    for p in perlen: perle(y,*p)
    for r in rauschen: wasser(y,*r)
    return halle(y,rt,anteil,hell,oben)
def lied(schlag,text,bass='',stark=.8,rt=1.2,anteil=.3,hell=2200,oben=5000,**alle):
    """Eine Note je Schritt, „.“ ist Pause. Läuft ohne Naht im Kreis."""
    schritte=text.replace('|',' ').split(); lang=len(schritte)*schlag; y=np.zeros((2,N(lang+2.2)))
    alle={**dict(rein=.014,aus=.2,steigt=.012,farbe=GLAS,weit=6,wiege=.003),**alle}
    for i,s in enumerate(schritte):
        if s=='.': continue
        for j,eine in enumerate(s.split('+')): ton(y,i*schlag+.002,eine,stark*(1 if i%4==0 else .82)*(1 if j==0 else .7),mitte=.5+.12*(-1)**i,**alle)
    b=bass.replace('|',' ').split()
    for i,s in enumerate(b):
        if s!='.':
            for eine in s.split('+'): ton(y,i*lang/len(b)+.002,eine,.5,rein=.08,aus=.5,steigt=.01,weit=9)
    return halle(y,rt,anteil,hell,oben,kreis=lang)

# Ring tones had one to two seconds of silence at the end and did not feel like a loop. So many seconds are left, always whole beats.
ROUND={'':20*.19,'2':20*.17,'3':32*.22,'4':20*.14,'6':24*.15,'7':20*.13,'8':20*.26,'9':24*.15}
def around(y,seconds):
    """Cuts a round short. What still rings after that goes to the start, so there is no seam."""
    k=round(seconds*SR); z=y[:,:k].copy(); rest=y[:,k:2*k]; z[:,:rest.shape[1]]+=rest; return z

S={}   # Name: (Klang, Ziel in dB). -30 ist so laut wie die gewöhnlichen Hinweise von Windows.
def neu(name,ziel,y): S[name]=(y,ziel)
schnell=dict(rein=.022,aus=.085); tief=dict(rein=.06,aus=.16)

# ---- An und aus ----
def start(form):
    y=np.zeros((2,N(4.2)))
    if form=='a':      # Auftauchen: tiefer Grund, dann öffnet sich der Akkord
        for f,s in (('Bb2',.7),('F3',.6),('Bb3',.55)): ton(y,.002,f,s,rein=.5,aus=.75,farbe=VOLL,steigt=.01,weit=9)
        for z,f,s in ((.45,'D4',.42),(.62,'F4',.42),(.82,'A4',.36),(1.08,'C5',.34)): ton(y,z,f,s,rein=.07,aus=.6,steigt=.015,weit=8)
        ton(y,1.1,'F5',.07,rein=.3,aus=.6,farbe=REIN); wasser(y,0,1.3,.05,300,1400,.6)
        return halle(y,2.2,.45,1700,4000)
    if form=='b':      # Zwei ruhige Töne, eine Quinte hinauf
        for f,s in (('Bb2',.5),('F3',.45)): ton(y,.002,f,s,rein=.25,aus=.7,farbe=VOLL,steigt=.01)
        ton(y,.12,'Bb3+'.strip('+'),.8,rein=.06,aus=.4); ton(y,.52,'F4',.8,rein=.06,aus=.6); ton(y,.56,'A4',.3,rein=.09,aus=.6); ton(y,.6,'D5',.12,rein=.12,aus=.6,farbe=REIN)
        return halle(y[:,:N(3.4)],1.9,.42,1700,4000)
    for z,f,s in ((0,'Bb3',.7),(.13,'D4',.55),(.27,'F4',.55),(.43,'A4',.5),(.62,'D5',.4)): ton(y,z+.002,f,s,rein=.03,aus=.5,farbe=GLAS,steigt=.015)
    for f,s in (('Bb2',.5),('F3',.4)): ton(y,.25,f,s,rein=.4,aus=.6,farbe=VOLL,steigt=.01)
    return halle(y[:,:N(3.6)],1.9,.4,2200,5000)
neu('SystemStart',-27,start('a')); neu('SystemStart2',-27,start('b')); neu('SystemStart3',-27,start('c'))
neu('WindowsLogon',-29,kurz(1.9,[(0,'Bb3',.8),(.16,'F4',.7),(.34,'A4+D5',.4)],1.4,rein=.05,aus=.24))
neu('WindowsUnlock',-31,kurz(1.1,[(0,'F4',.8),(.1,'Bb4',.55)],.9,rein=.03,aus=.12))
neu('WindowsLogoff',-30,kurz(1.7,[(0,'A4+D5',.4),(.17,'F4',.7),(.36,'Bb3',.8)],1.4,rein=.05,aus=.2,steigt=-.01))
neu('SystemExit',-29,kurz(3.,[(0,'F4+C5',.45),(.26,'D4',.6),(.55,'Bb3',.7),(.6,'Bb2+F3',.45,dict(rein=.3,aus=.5,farbe=VOLL))],2.,.42,rein=.06,aus=.36,steigt=-.012))
# ---- Hinweise ----
strom=[(0,233.,1),(.028,349.,.4),(.048,440.,.2,dict(farbe=REIN))]
neu('.Default',-30,kurz(1.1,strom,1.1,.4,rein=.045,aus=.1,wiege=.006,weit=9))
neu('SystemAsterisk',-30,kurz(1.3,[(0,'Bb3',.9),(.03,'F4',.4),(.14,'D5',.3)],1.1,.4,**tief))
neu('SystemExclamation',-29,kurz(1.3,[(0,'F4',.8),(.17,'F4+C4',.7)],1.,.36,rein=.03,aus=.12))
neu('SystemHand',-27.5,kurz(1.6,[(0,'F3+B3',.7),(.2,'D3+Ab3',.8)],1.2,.36,rein=.035,aus=.2,farbe=VOLL,steigt=-.01))
neu('SystemQuestion',-30,kurz(1.3,[(0,'Bb3',.8),(.15,'G4',.7)],1.1,.38,rein=.045,aus=.14,steigt=.05))
neu('SystemNotification',-31,kurz(1.1,[(0,'D4',.9),(.03,'A4',.35)],1.,.38,rein=.045,aus=.12))
neu('WindowsUAC',-27.5,kurz(1.9,[(0,'Bb2',.5),(0,'Bb3+F4',.6),(.09,'C5',.35)],1.5,.42,rein=.09,aus=.26))
neu('AppGPFault',-30,kurz(1.4,[(0,'D4',.8,dict(gleit=('Bb3',.22))),(.2,'F3',.7,dict(gleit=('D3',.25)))],1.1,.36,rein=.03,aus=.14,steigt=0))
# ---- Benachrichtigungen ----
neu('Notification.Default',-29.5,kurz(1.4,[(0,'Bb3',.8),(.02,'F4',.35),(.15,'A4',.55)],1.2,.4,rein=.04,aus=.15))
neu('Notification.IM',-30,kurz(1.,[(0,'D4',.8),(.09,'A4',.65)],.9,.34,rein=.018,aus=.085,perlen=[(.17,1100.,.07,.6)]))
neu('Notification.SMS',-30,kurz(1.,[(0,'F4',.75),(.1,'C5',.65)],.9,.34,rein=.018,aus=.09))
neu('Notification.Mail',-29.5,kurz(1.5,[(0,'Bb3',.7),(.1,'D4',.65),(.21,'A4',.6)],1.2,.4,rein=.03,aus=.15))
neu('MailBeep',-29.5,kurz(1.4,[(0,'D4',.7),(.11,'F4',.65),(.22,'C5',.5)],1.2,.4,rein=.03,aus=.14))
neu('Notification.Reminder',-28,kurz(2.,[(0,'F4',.7),(.2,'D5',.55),(.42,'C5',.6)],1.4,.38,2200,4500,rein=.016,aus=.24,farbe=GLAS))
neu('MessageNudge',-28,kurz(1.2,[(z,'Bb3+F4' if i%2==0 else 'C4+G4',.6) for i,z in enumerate((0,.085,.17,.255,.34))],.8,.3,rein=.014,aus=.05))
neu('FaxBeep',-30,kurz(1.4,[(0,'C5',.4),(.09,'C5',.45),(.2,'F4',.75)],1.1,.36,rein=.018,aus=.11))
neu('PrintComplete',-30,kurz(1.6,[(0,'F4',.6),(.09,'G4',.55),(.18,'C5',.5),(.29,'F5',.3)],1.2,.36,2000,4000,rein=.018,aus=.15,farbe=GLAS))
# ---- Geräte und Akku ----
neu('DeviceConnect',-30,kurz(1.1,[(0,'Bb3',.85),(.105,'F4',.8)],.9,.34,**schnell))
neu('DeviceDisconnect',-30,kurz(1.1,[(0,'F4',.8),(.105,'Bb3',.85)],.9,.34,steigt=-.015,**schnell))
neu('DeviceFail',-29.5,kurz(1.3,[(0,'D4',.8),(.11,'D4',.75),(.22,'Ab3',.85)],1.,.34,steigt=-.015,**schnell))
neu('LowBatteryAlarm',-29,kurz(1.6,[(0,'A4',.6),(.2,'F4',.7),(.4,'D4',.75)],1.2,.38,rein=.045,aus=.16,steigt=-.015))
neu('CriticalBatteryAlarm',-27,kurz(2.,[(z+d,f,.7) for d in (0,.62) for z,f in ((0,'F4'),(.13,'D4'),(.26,'Ab3'))],1.1,.34,rein=.025,aus=.13,farbe=VOLL,steigt=-.01))
neu('ProximityConnection',-31,kurz(1.1,[(0,'D4',.8,dict(gleit=('F4',.16)))],1.,.4,rein=.05,aus=.13))
neu('Notification.Proximity',-29,kurz(1.4,[(0,'D4',.7),(.09,'F4',.6),(.18,'Bb4',.5)],1.1,.36,rein=.02,aus=.13))
# ---- Fenster und Menüs: ganz leise, ab Werk aus ----
klein=dict(rt=.45,anteil=.24,hell=2000,oben=4500)
neu('Open',-38,kurz(.6,[(0,'Bb3',.8,dict(gleit=('F4',.12)))],rein=.02,aus=.05,**klein))
neu('Close',-38,kurz(.6,[(0,'F4',.8,dict(gleit=('Bb3',.12)))],rein=.02,aus=.05,steigt=0,**klein))
neu('Maximize',-39,kurz(.6,[(0,'F3',.7,dict(gleit=('C4',.16)))],rein=.05,aus=.05,rauschen=[(0,.24,.12,500,2000,.6)],**klein))
neu('Minimize',-39,kurz(.6,[(0,'C4',.7,dict(gleit=('F3',.16)))],rein=.04,aus=.05,steigt=0,rauschen=[(0,.24,.12,400,1500,.25)],**klein))
neu('RestoreUp',-39,kurz(.6,[(0,'Bb3',.7,dict(gleit=('D4',.12)))],rein=.035,aus=.045,rauschen=[(0,.18,.1,500,1900,.6)],**klein))
neu('RestoreDown',-39,kurz(.6,[(0,'D4',.7,dict(gleit=('Bb3',.12)))],rein=.035,aus=.045,steigt=0,rauschen=[(0,.18,.1,400,1500,.3)],**klein))
neu('MenuPopup',-42,kurz(.35,[(0,'F4',.6)],rein=.01,aus=.022,**klein))
neu('MenuCommand',-42,kurz(.35,[(0,'Bb4',.6)],rein=.008,aus=.02,**klein))
neu('CCSelect',-43,kurz(.3,[(0,'D5',.5)],rein=.007,aus=.015,farbe=REIN,**klein))
neu('MoveMenuItem',-42,kurz(.4,[(0,'C4',.6),(.045,'D4',.5)],rein=.01,aus=.02,**klein))
neu('ShowBand',-40,kurz(.5,[(0,'F4',.6),(.05,'G4',.45)],rein=.014,aus=.035,**klein))
neu('ChangeTheme',-31,kurz(2.,[(0,'Bb3',.5),(.09,'D4',.45),(.18,'G4',.42),(.28,'C5',.36),(.4,'F5',.22)],1.5,.42,2000,4500,rein=.05,aus=.22))
# ---- Dateien und Internet ----
neu('EmptyRecycleBin',-32,kurz(1.1,[(.26,'Bb3',.45,dict(rein=.05,aus=.1))],.7,.3,2200,4500,perlen=[(z,f,s,l) for z,f,s,l in ((0,520.,.5,.3),(.05,700.,.4,.7),(.09,460.,.45,.5),(.14,880.,.3,.25),(.175,610.,.35,.75),(.225,1050.,.2,.5))]))
neu('Navigating',-43,kurz(.35,[(0,'G4',.6)],rein=.008,aus=.018,**klein))
neu('ActivatingDocument',-41,kurz(.45,[(0,'G4',.5),(.05,'Bb4',.4)],rein=.01,aus=.028,**klein))
neu('BlockedPopup',-34,kurz(.8,[(0,'F4',.7),(.08,'D4',.7)],.6,.28,rein=.016,aus=.05,steigt=-.01))
neu('SecurityBand',-34,kurz(.8,[(0,'G4',.8)],.7,.32,rein=.03,aus=.07))
neu('FeedDiscovered',-36,kurz(.7,[(0,'C5',.5),(.07,'F5',.35)],.6,.3,rein=.012,aus=.05))
# ---- Sprache ----
neu('HubOnSound',-31,kurz(.9,[(0,'F4',.7),(.085,'C5',.6)],.7,.3,rein=.016,aus=.07))
neu('HubOffSound',-31,kurz(.9,[(0,'C5',.6),(.085,'F4',.7)],.7,.3,rein=.016,aus=.07,steigt=-.01))
neu('HubSleepSound',-32,kurz(1.1,[(0,'C5',.45),(.09,'F4',.55),(.2,'Bb3',.6)],.9,.36,rein=.03,aus=.09,steigt=-.015))
neu('MisrecoSound',-32,kurz(.8,[(0,'D4',.7),(.09,'C4',.75)],.7,.3,rein=.02,aus=.06,steigt=-.015))
neu('DisNumbersSound',-32,kurz(1.,[(0,'G4',.6),(.08,'G4',.55),(.18,'C5',.5)],.8,.32,rein=.016,aus=.07))
neu('PanelSound',-33,kurz(.9,[(0,'D4+G4',.5)],.8,.36,rein=.04,aus=.09))
# ---- Nur bei NyuOS ----
neu('Lautstaerke',-30,kurz(1.3,[(0,233.,1),(.028,349.,.4,dict(rein=.07)),(.048,440.,.2,dict(rein=.08,aus=.14,farbe=REIN))],1.1,.4,1500,rein=.06,aus=.15,weit=9,wiege=.006,steigt=.04))
neu('Bildschirmfoto',-32,kurz(.8,[(.03,'A4',.55),(.08,'F5',.3)],.6,.28,2500,5000,rein=.01,aus=.05,farbe=GLAS,rauschen=[(0,.09,.5,900,4000,.3)]))
neu('MikrofonAus',-31,kurz(.7,[(0,'D4',.7),(.07,'Bb3',.8)],.5,.24,rein=.014,aus=.05,steigt=-.01))
neu('MikrofonAn',-31,kurz(.7,[(0,'Bb3',.8),(.07,'D4',.7)],.5,.24,rein=.014,aus=.05))
neu('Virus',-26.5,kurz(2.,[(0,'D4+F4',.6),(.16,'D4+F4',.6),(.36,'Ab4+D4',.65)],1.2,.34,rein=.02,aus=.17,farbe=VOLL))
neu('Fertig',-30,kurz(1.6,[(0,'Bb3',.7),(.1,'F4',.6),(.21,'D5',.45)],1.3,.4,1900,4000,rein=.03,aus=.17))
# ---- Wecker: fangen sanft an, laufen im Kreis ----
A=lambda i,y,z=-23: neu('Notification.Looping.Alarm'+('' if i==1 else str(i)),z,y)
A(1,lied(.26,'Bb3 F4 A4 D5 C5 A4 F4 . G3 D4 F4 C5 A4 F4 D4 .','Bb2+F3 G2+D3'))
A(2,lied(.24,'F5 . D5 . C5 . . . A4 . C5 . D5 . . .','Bb2+F3 G2+D3',aus=.26))
A(3,lied(.19,'Bb4 Bb4 . F5 . D5 . . C5 C5 . F5 . A4 . . Bb4 Bb4 . F5 . G5 . . F5 . D5 . C5 . . .','Bb2 F3 Bb2 G2'))
A(4,lied(.15,'D4 F4 A4 F4 C5 A4 F4 A4 Bb3 D4 F4 D4 A4 F4 D4 F4 G3 D4 F4 D4 C5 A4 F4 D4 F3 C4 F4 C4 A4 F4 C4 F4','Bb2 G2 F2 F2',aus=.16))
A(5,lied(.36,'Bb3+F4+D5 . . A4 . . F5 . G3+D4+C5 . . A4 . . D5 .',aus=.5,rein=.01,rt=1.8))
A(6,lied(.17,'F4 C5 F5 . . F4 C5 F5 . . D5 . C5 . . . F4 C5 G5 . . F4 C5 F5 . . D5 . Bb4 . . .','Bb2 G2'))
A(7,lied(.5,'Bb3+D4+F4 . . A4 G3+Bb3+D4 . . F4 F3+A3+C4 . . F4 G3+C4+F4 . . .',rein=.22,aus=.5,farbe=WARM,rt=1.8,stark=.6))
A(8,lied(.13,'F5 . C5 . D5 A4 . . G5 . . F5 . C5 . . D5 . A4 . F5 . . D5 . C5 . . A4 . . .','Bb2+F3 G2+D3',aus=.12))
A(9,lied(.16,'A4 A4 A4 . A4 A4 A4 . C5 C5 C5 . F5 . . . A4 A4 A4 . A4 A4 A4 . C5 C5 C5 . D5 . . .','F3 F3 Bb2 Bb2',aus=.09),-22)
A(10,lied(.21,'Bb3 . C4 . D4 . F4 . A4 . C5 . D5 . F5 . D5 . F5 . . . . .','Bb2+F3 . F3',aus=.22))
# ---- Klingeltöne: mit Pause am Ende ----
R=lambda i,y,z=-25: neu('Notification.Looping.Call'+('' if i==1 else str(i)),z,y)
P8=' . . . . . . . .'
R(1,lied(.19,'Bb4 . F4 . A4 . D5 . C5 . A4 . F4 . . .'+P8,'Bb2+F3 . .'))
R(2,lied(.17,'F4 A4 C5 F5 . C5 A4 . F4 A4 C5 G5 . F5 . .'+P8))
R(3,lied(.22,'D5 . . C5 . . A4 . F4 . A4 . C5 . . . D5 . . C5 . . F5 . D5 . . .'+P8,'Bb2+F3 G2+D3 .',aus=.28))
R(4,lied(.14,'Bb4 D5 Bb4 D5 F5 . . . Bb4 D5 Bb4 D5 F5 . . .'+P8+P8,aus=.11))
R(5,lied(.3,'Bb3+F4 A4 C5 . G3+D4 F4 A4 . F3+C4 A4 D5 . . . . .','',aus=.4,rt=1.6))
R(6,lied(.16,'C5 . C5 F5 . . D5 . C5 . . . A4 . A4 C5 . . F4 . . . . .'+P8,'F3 . Bb2 .'))
R(7,lied(.13,'F4 F5 F4 F5 F4 F5 . . F4 F5 F4 F5 F4 F5 . .'+P8+P8,farbe=REIN,aus=.09))
R(8,lied(.26,'A4+D5 . F4 . G4+C5 . . . F4+Bb4 . D4 . F4 . . .'+P8,'Bb2 F2 .',rein=.05,aus=.34,farbe=WARM))
R(9,lied(.15,'D4 A4 D5 . F4 C5 F5 . G4 D5 G5 . F5 . C5 . . . . .'+P8+' . . . .',aus=.18))
R(10,lied(.24,'F5 D5 . . F5 D5 . . C5 A4 F4 . . . . .',aus=.3))
P8=' . . . . . . . .'
def klopf(y,start,f,stark,aus=.02,fall=.35,mitte=.5):
    """Dumpfer Schlag, dessen Ton schnell fällt"""
    a=N(start); m=min(N(aus*9),y.shape[1]-a); u=np.arange(m)/SR; ph=2*np.pi*f*(u*(1-fall)+fall*.012*(1-np.exp(-u/.012)))
    t=stark*np.minimum(u/.0015,1)*np.exp(-u/aus)*np.sin(ph); y[0,a:a+m]+=t*np.sqrt(1-mitte); y[1,a:a+m]+=t*np.sqrt(mitte)
def klack(y,start,stark,lo,hi,aus=.004,mitte=.5,metall=()):
    """Mechanischer Klick: kurzes Rauschen und etwas Metall"""
    a=N(start); m=min(N(.09),y.shape[1]-a); u=np.arange(m)/SR; t=band(Z.standard_normal(m)*np.minimum(u/.0004,1)*np.exp(-u/aus),lo,hi)
    t/=abs(t).max()
    for f,s,d in metall: t+=s*np.minimum(u/.0004,1)*np.exp(-u/d)*np.sin(2*np.pi*f*u+Z.uniform(0,6))
    y[0,a:a+m]+=stark*t*np.sqrt(1-mitte); y[1,a:a+m]+=stark*t*np.sqrt(mitte)
def glocke(y,start,f,stark,aus=1.6,mitte=.5,schlag=.25):
    """Teiltöne einer echten Glocke: Unterton, Schlagton, Mollterz, Quinte, Oktave und darüber. Je höher, desto kürzer."""
    f=hz(f) if isinstance(f,str) else f; a=N(start); m=min(N(aus*4),y.shape[1]-a); u=np.arange(m)/SR
    for r,s,d in ((.5,.45,1.3),(1,.7,1),(1.19,.42,.72),(1.5,.2,.6),(2,.6,.55),(2.52,.16,.34),(2.67,.14,.3),(3.01,.18,.25),(4.17,.1,.15),(5.4,.06,.1)):
        if f*r>9000: continue
        for seite in (0,1):
            v=f*r*(1+(.0006 if seite else -.0006)*(1+r)); t=stark*s*np.minimum(u/.0025,1)*np.exp(-u/(aus*d))*np.sin(2*np.pi*v*u+r)
            y[seite,a:a+m]+=t*np.sqrt(mitte if seite else 1-mitte)
    klack(y,start,stark*schlag,900,3500,.006,mitte)
def holz(y,start,f,stark,aus=.09,mitte=.5):
    """Marimba: Grundton und die vierte Teilschwingung, kurzer Anschlag"""
    f=hz(f) if isinstance(f,str) else f; a=N(start); m=min(N(aus*8),y.shape[1]-a); u=np.arange(m)/SR
    t=np.minimum(u/.0015,1)*(np.exp(-u/aus)*np.sin(2*np.pi*f*u)+.3*np.exp(-u/(aus*.28))*np.sin(2*np.pi*3.93*f*u)+.1*np.exp(-u/(aus*.12))*np.sin(2*np.pi*9.2*f*u))
    y[0,a:a+m]+=stark*t*np.sqrt(1-mitte); y[1,a:a+m]+=stark*t*np.sqrt(mitte); klack(y,start,stark*.1,700,2600,.004,mitte)
def leer(s): return np.zeros((2,N(s)))
def kreis(schlag,schritte): return leer(schlag*schritte+2.6),schlag*schritte
# ---- Entsperren: etwas geht auf, statt etwas zu melden ----
y=leer(1.3); klack(y,.002,.13,500,2200,.005); klopf(y,.002,150,.5,.018); wasser(y,.04,.5,.1,350,1800,.45)
for f,z,s in (('Bb3',.05,.5),('F4',.08,.42),('D5',.12,.22)): ton(y,z,hz(f)*.84,s,rein=.09,aus=.17,gleit=(hz(f),.2),steigt=0)
neu('WindowsUnlock:A',-30,halle(y,1.2,.42,2200,5000))
y=leer(1.1); klack(y,.002,.2,700,3000,.004,.42,((620,.3,.012),)); klack(y,.075,.26,500,2600,.005,.58,((410,.4,.016),)); klopf(y,.075,120,.5,.02)
for f,s in (('Bb3',.4),('F4',.34),('A4',.2)): ton(y,.1,f,s,rein=.07,aus=.15,steigt=.02)
neu('WindowsUnlock:B',-30,halle(y,1.,.36,2200,6000))
# ---- Als Administrator: bestimmt, tief, mit festem Anschlag ----
y=leer(2.2); klopf(y,.002,hz('Bb1')*1.5,.9,.05)
for f,s in (('Bb2',.9),('F3',.7),('Bb3',.75),('F4',.4)): ton(y,.002,f,s,rein=.009,aus=.34,farbe=VOLL,steigt=0,wiege=.002)
ton(y,.16,'C5',.34,rein=.012,aus=.3,steigt=0,wiege=.002); ton(y,.16,'F4',.4,rein=.012,aus=.3,steigt=0,wiege=.002)
neu('WindowsUAC:A',-24.5,halle(y,1.5,.36,1900,4500))
y=leer(2.2)
for z,g in ((0,('Bb2','F3','Bb3')),(.19,('Bb2','F3','D4','F4'))):
    klopf(y,z+.002,92,.9,.045)
    for f in g: ton(y,z+.002,f,.7,rein=.008,aus=.09 if z==0 else .32,farbe=VOLL,steigt=0,wiege=.002)
neu('WindowsUAC:B',-24.5,halle(y,1.3,.32,1900,4500))
# ---- Antippen, verbunden: zwei Töne finden zusammen, ganz sauber gestimmt ----
rein=dict(steigt=0,wiege=.002,weit=4)
y=leer(2.); ton(y,.002,'Bb3',.7,rein=.05,aus=.3,mitte=.15,**rein); ton(y,.18,'F4',.65,rein=.05,aus=.28,mitte=.85,**rein); ton(y,.4,'Bb4',.42,rein=.06,aus=.3,**rein); ton(y,.4,'D4',.3,rein=.07,aus=.3,**rein)
neu('ProximityConnection:A',-29,halle(y,1.4,.4,2000,4500))
y=leer(2.); ton(y,.002,hz('Bb3')*.9,.6,rein=.12,aus=.42,mitte=.1,gleit=('Bb3',.4),**rein); ton(y,.002,hz('F4')*1.1,.5,rein=.12,aus=.42,mitte=.9,gleit=('F4',.4),**rein); ton(y,.36,'D5',.26,rein=.06,aus=.3,farbe=GLAS,**rein)
neu('ProximityConnection:B',-29,halle(y,1.4,.42,2000,4500))
# ---- Sprache wartet: schwebt und bleibt offen, geht nicht nach unten ----
y=leer(1.6)
for i,s in enumerate((.6,.42,.28)): ton(y,.002+i*.2,'C5',s,rein=.05,aus=.09,**rein); ton(y,.002+i*.2,'G4',s*.6,rein=.05,aus=.09,**rein)
neu('HubSleepSound:A',-32,halle(y,1.1,.4,2000))
y=leer(1.7); ton(y,.002,'G4',.6,rein=.16,aus=.22,steigt=0,wiege=.007); ton(y,.002,'C5',.4,rein=.2,aus=.24,steigt=0,wiege=.007)
neu('HubSleepSound:B',-32,halle(y,1.2,.42,1800))
# ---- Bildschirmfoto: Verschluss einer Kamera ----
y=leer(.6); klack(y,.004,.75,900,6500,.0035,.45,((2350,.18,.008),(1480,.14,.01))); klopf(y,.004,210,.35,.012); klack(y,.024,.2,1800,7500,.009,.5); klack(y,.072,1.,700,5200,.0045,.55,((1900,.2,.009),(1150,.2,.012))); klopf(y,.072,165,.45,.014)
neu('Bildschirmfoto:A',-29,halle(y,.25,.12,4000,9500))
y=leer(.9); klack(y,.004,.6,700,4200,.004,.45,((1300,.2,.01),)); klopf(y,.004,190,.4,.014); klack(y,.062,.8,600,3600,.005,.55,((980,.24,.013),)); klopf(y,.062,150,.5,.016); perle(y,.13,'F5',.22); ton(y,.13,'Bb4',.12,rein=.02,aus=.07,farbe=REIN)
neu('Bildschirmfoto:B',-30,halle(y,.5,.2,3000,8000))
# ---- Wecker 3: der Startton „Perlen“, der immer weiter aufgeht ----
def perlen(takte,schlag=.15,pad=.5):
    y,l=kreis(1,len(takte)*2)
    for t,(noten,grund) in enumerate(takte):
        for i,f in enumerate(noten): ton(y,t*2+.002+i*schlag*(1+.05*i),f,.68-.05*i,rein=.018,aus=.42,farbe=GLAS,steigt=.01,mitte=.35+.08*i)
        for f in grund: ton(y,t*2+.1,f,pad,rein=.3,aus=.55,farbe=VOLL,steigt=.005)
    return halle(y,1.9,.36,2400,5500,kreis=l)
neu('Notification.Looping.Alarm3:A',-23,perlen([('Bb3 D4 F4 A4 D5'.split(),('Bb2','F3')),('G3 D4 F4 Bb4 D5'.split(),('G2','D3')),('F3 C4 F4 A4 C5'.split(),('F2','C3')),('Bb3 D4 F4 A4 D5 F5'.split(),('Bb2','F3'))]))
neu('Notification.Looping.Alarm3:B',-22.5,perlen([('Bb3 D4 F4 A4 D5 F5 D5 A4 F4 A4 D5 F5'.split(),('Bb2','F3')),('G3 Bb3 D4 F4 Bb4 D5 Bb4 F4 D4 F4 Bb4 D5'.split(),('G2','D3'))],.115))
# ---- Wecker 5: echte Glocken ----
y,l=kreis(.62,12)
for i,f in enumerate('Bb4 A4 G4 F4 . . G4 F4 D4 Bb3 . .'.split()):
    if f!='.': glocke(y,i*.62+.002,f,.6,1.5,.35+.3*(i%2))
neu('Notification.Looping.Alarm5:A',-22,halle(y,2.2,.26,3000,8000,kreis=l))
y,l=kreis(1.15,6)
for i,(gross,klein_) in enumerate((('Bb2','F4'),(None,'D4'),('F2','C4'),(None,'A4'),('Bb2','D4'),(None,'F4'))):
    if gross: glocke(y,i*1.15+.002,hz(gross)*2,.8,2.6,.5)
    glocke(y,i*1.15+.4,klein_,.4,1.2,.25+.5*(i%2))
neu('Notification.Looping.Alarm5:B',-22,halle(y,2.8,.32,2600,7000,kreis=l))
# ---- Wecker 10: steigt an und lässt nicht locker ----
def treppe(noten,schlag,holzig):
    y,l=kreis(schlag,len(noten)); 
    for i,f in enumerate(noten):
        z=i*schlag+.002
        if f!='.':
            s=.55+.35*i/len(noten)
            if holzig: holz(y,z,f,s,.12,.4+.2*(i%2)); ton(y,z,f,s*.4,rein=.006,aus=.09,farbe=VOLL,steigt=0)
            else: ton(y,z,f,s,rein=.006,aus=.11,farbe=VOLL,steigt=0,mitte=.4+.2*(i%2)); ton(y,z,hz(f)*2,s*.3,rein=.005,aus=.07,farbe=GLAS,steigt=0)
        if i%4==0: klopf(y,z,105,.55,.05)
    return halle(y,.9,.2,2800,7000,kreis=l)
neu('Notification.Looping.Alarm10:A',-20.5,treppe('Bb3 Bb3 D4 . F4 F4 A4 . Bb4 Bb4 D5 . F5 F5 F5 . F5 . D5 . F5 F5 F5 .'.split(),.15,False))
neu('Notification.Looping.Alarm10:B',-20.5,treppe('F4 Bb4 F4 Bb4 G4 C5 G4 C5 A4 D5 A4 D5 Bb4 F5 Bb4 F5 F5 . F5 . F5 F5 F5 .'.split(),.125,True))
# ---- Klingelton 5: Abendspaziergang. Gehender Bass, warme Melodie mit etwas Schwung ----
def spaziergang(melodie,bass,viertel,grillen,klavier):
    y,l=kreis(viertel,len(bass))
    for i,f in enumerate(bass):
        if f!='.': ton(y,i*viertel+.002,f,.62,rein=.012,aus=.2,farbe=VOLL,steigt=0,mitte=.45); klopf(y,i*viertel+.002,70,.1,.02)
        if i%2 and f!='.': klack(y,i*viertel+.002,.02,2500,6500,.012,.65)
    for zeit,f,lang in melodie:
        z=(int(zeit)+(.64 if zeit%1 else 0))*viertel+.002      # Achtel leicht geschaukelt
        if klavier: ton(y,z,f,.62,rein=.01,aus=.16+.13*lang,farbe=(1,.32,.1,.08),steigt=0,wiege=.002,weit=5,mitte=.58)
        else: ton(y,z,f,.6,rein=.045,aus=.14+.16*lang,farbe=WARM,steigt=.008,wiege=.006,mitte=.58)
    if grillen:
        for z in np.arange(.4,l-.3,1.37):
            for k in range(3): ton(y,z+k*.055,3950.,.012,rein=.008,aus=.012,farbe=(1,),steigt=0,weit=3,mitte=.9)
    return halle(y,1.6,.32,2200,6000,kreis=l)
M=[(0,'D5',1),(1.5,'C5',.5),(2,'A4',1),(3,'F4',1),(4,'G4',1.5),(5.5,'A4',.5),(6,'Bb4',2),(8,'A4',1),(9.5,'G4',.5),(10,'F4',1),(11,'D4',1),(12,'F4',2.5)]
W='Bb2 D3 F3 D3 G2 Bb2 D3 Bb2 C3 Eb3 G3 A2 Bb2 F3 Bb2 .'.replace('Eb3','E3').split()
W[8:12]='F2 A2 C3 A2'.split()
neu('Notification.Looping.Call5:A',-25,spaziergang(M,W,.5,True,True))
M2=[(0,'F4',1),(1,'A4',.5),(1.5,'C5',.5),(2,'D5',2),(4,'C5',1),(5.5,'A4',.5),(6,'F4',2),(8,'G4',1),(9.5,'A4',.5),(10,'C5',1),(11,'A4',1),(12,'Bb4',2.5)]
neu('Notification.Looping.Call5:B',-25,spaziergang(M2,W,.56,False,False))
# ---- Klingelton 6: Kiesel, fester ----
def kiesel(text,schlag,hoch):
    noten=text.split(); y,l=kreis(schlag,len(noten))
    for i,f in enumerate(noten):
        if f=='.': continue
        z=i*schlag+.002; holz(y,z,f,.85,.11 if hoch else .16,.35+.3*(i%2)); klopf(y,z,hz(f)/2,.22,.03)
        if hoch: klack(y,z,.1,1500,5000,.005,.5,((hz(f)*5.1,.25,.012),))
    return halle(y,.7,.2,3000,8000,kreis=l)
neu('Notification.Looping.Call6:A',-22.5,kiesel('C5 . C5 F5 . . D5 . C5 . . . A4 . A4 C5 . . F4 . . . . .'+P8,.15,True))
neu('Notification.Looping.Call6:B',-22.5,kiesel('F4 F4 . C5 . A4 . F4 Bb4 Bb4 . D5 . C5 . . F4 F4 . C5 . A4 . F5 . . . .'+P8,.14,False))
# ---- Entsperren")]); ende=src[src.index("def fertig():"):]
# ---- Entsperren: wie B, ohne Riegel, oben so hoch wie A ----
y=leer(1.2)
for f,s in (('Bb3',.4),('F4',.36),('D5',.24)): ton(y,.002,f,s,rein=.07,aus=.17,steigt=.02)
neu('WindowsUnlock:A',-30,halle(y,1.,.36,2200,6000))
y=leer(1.3)
for i,(f,s) in enumerate((('Bb3',.4),('F4',.36),('D5',.24),('F5',.1))): ton(y,.002+i*.035,f,s,rein=.06,aus=.17,steigt=.02)
neu('WindowsUnlock:B',-30,halle(y,1.1,.38,2200,6000))
y=leer(1.3)
for f,z,s in (('Bb3',.002,.45),('F4',.03,.4),('D5',.07,.26)): ton(y,z,hz(f)*.89,s,rein=.07,aus=.18,gleit=(hz(f),.12),steigt=0)
neu('WindowsUnlock:C',-30,halle(y,1.1,.38,2300,6000))
# ---- Bildschirmfoto: trocken, hell, kurz. Kein Bums, kein Blech, kein Raum. ----
def tick(y,start,stark,lo,hi,aus,mitte=.5):
    a=N(start); m=min(N(aus*10+.004),y.shape[1]-a); u=np.arange(m)/SR; r=band(Z.standard_normal(m+400),lo,hi)[200:200+m]
    t=r/np.sqrt(np.mean(r**2))*np.minimum(u/.00015,1)*np.exp(-u/aus)*stark
    y[0,a:a+m]+=t*np.sqrt(1-mitte); y[1,a:a+m]+=t*np.sqrt(mitte)
def wisch(y,start,lang,stark,lo,hi,steigt):
    """Das Rascheln der Lamellen: Rauschen, das an- oder abschwillt"""
    a=N(start); m=N(lang); u=np.arange(m)/m; r=band(Z.standard_normal(m+400),lo,hi)[200:200+m]; h=u**2*(1-u)**.3 if steigt else (1-u)**1.6*np.minimum(u*12,1)
    y[:,a:a+m]+=r/np.sqrt(np.mean(r**2))*h/h.max()*stark
y=leer(.3)      # Kompakte: ganz kurzes „tschik“
tick(y,.004,1.,2200,12000,.0016,.47); wisch(y,.006,.034,.2,3500,12000,True); tick(y,.040,.85,1800,10000,.0024,.53); tick(y,.0445,.4,3000,12000,.0015)
neu('Bildschirmfoto:A',-30,y)
y=leer(.4)      # Spiegelreflex: „ka-tschik“
for z,s,lo,hi,aus in ((.004,.8,900,7000,.0022),(.0085,.45,2000,10000,.0014),(.013,.25,2500,11000,.001),(.082,1.,1500,11000,.0026),(.087,.6,2600,12000,.0018),(.0935,.3,3000,12000,.0012)): tick(y,z,s,lo,hi,aus,.46+z)
wisch(y,.016,.06,.09,3000,11000,False); wisch(y,.092,.05,.13,3500,12000,False)
neu('Bildschirmfoto:B',-30,y)
y=leer(.35)     # Zentralverschluss: weich, „tsst-k“
wisch(y,.003,.05,.55,4000,12500,True); tick(y,.052,1.,2500,12000,.0013); tick(y,.060,.5,2000,9000,.0018); wisch(y,.062,.04,.16,4500,12500,False)
neu('Bildschirmfoto:C',-31,y)
# ---- Wecker 10: dudelüdim, dudelüdim ----
def dudel(gruppen,s16,paus,art):
    """du-de-lü schnell, dim bleibt stehen. Zweimal gleich, dann eine Stufe höher."""
    takt=s16*3+paus; y,l=kreis(takt,len(gruppen))
    for g,noten in enumerate(gruppen):
        for i,f in enumerate(noten.split()):
            z=g*takt+i*s16+.002; dim=i==3; st=(.62,.55,.75,1.)[i]
            if art=='holz': holz(y,z,f,st,.24 if dim else .1,.4+.07*i); ton(y,z,f,st*.35,rein=.005,aus=.26 if dim else .06,farbe=VOLL,steigt=0)
            elif art=='glas': ton(y,z,f,st*.8,rein=.005,aus=.34 if dim else .085,farbe=GLAS,steigt=0,mitte=.4+.07*i); holz(y,z,f,st*.35,.08)
            else: ton(y,z,f,st*.8,rein=.006,aus=.28 if dim else .075,farbe=VOLL,steigt=0,mitte=.4+.07*i); ton(y,z,hz(f)*2,st*.2,rein=.005,aus=.1 if dim else .04,farbe=GLAS,steigt=0)
            if dim: klopf(y,z,110,.5,.05); ton(y,z,hz(f)/2,.35,rein=.008,aus=.2,farbe=VOLL,steigt=0)
    return halle(y,.9,.2,2900,7500,kreis=l)
X1=['F4 A4 D5 Bb4']*2+['G4 Bb4 E5 C5']*2+['A4 C5 F5 D5']*2+['Bb4 D5 G5 F5']*2
X2=['Bb4 A4 Bb4 F5']*2+['C5 Bb4 C5 G5']*2+['D5 C5 D5 A5']*2+['F5 D5 F5 Bb5']*2
X3=['F4 Bb4 D5 F5']*2+['G4 Bb4 D5 G5']*2+['A4 C5 F5 A5']*2+['Bb4 D5 F5 Bb5']*2
neu('Notification.Looping.Alarm10:A',-20.5,dudel(X1,.105,.42,'voll'))
neu('Notification.Looping.Alarm10:B',-20.5,dudel(X2,.1,.4,'holz'))
neu('Notification.Looping.Alarm10:C',-20.5,dudel(X3,.095,.42,'glas'))
# Von diesen gab es mehrere Fassungen, das ist die Wahl.
R2,R3='WindowsUAC:A ProximityConnection:A HubSleepSound:A Notification.Looping.Alarm3:B Notification.Looping.Alarm5:A Notification.Looping.Call5:B Notification.Looping.Call6:A'.split(),'WindowsUnlock:A Notification.Looping.Alarm10:C'.split()
START={'SystemStart3':'SystemStart','SystemStart':'SystemStart-Auftauchen','SystemStart2':'SystemStart-ZweiToene'}
if __name__=='__main__':
    import io,json,subprocess,sys,wave
    HIER=__file__.replace('\\','/').rpartition('/')[0] or '.'
    gleich=json.load(open(HIER+'/zuordnung.json'))
    alle={START.get(k,k):v for k,v in S.items() if ':' not in k and k not in gleich['gleich'] and k not in gleich['stumm']}
    alle.update({k[:-2]:S[k] for k in R2+R3})
    for name in sys.argv[1:] or sys.exit('Welche? '+' '.join(sorted(alle))):
        y,ziel=alle[name]; call=name.removeprefix('Notification.Looping.Call')
        if call!=name and call in ROUND: y=around(y,ROUND[call])
        y=y*10**((ziel-laut(y))/20); y=y*min(1,.85/abs(y).max())
        s=np.round(y.T*32767).clip(-32768,32767).astype('<i2'); b=io.BytesIO(); w=wave.open(b,'wb'); w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000); w.writeframes(s.tobytes()); w.close()
        subprocess.run(['ffmpeg','-v','error','-y','-i','pipe:0',HIER+'/'+name+'.flac'],input=b.getvalue(),check=True); print(name)
