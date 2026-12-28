"""Bildschirme mit dem Handy erkennen: Probe mit künstlichen Fotos (PLAN.md, Abschnitt 12).

Zeichnet Monitore mit ArUco-Marken, macht daraus gestörte Fotos (Unschärfe, Rauschen, Spiegelung,
Verzeichnung, unbekannte Brennweite), rechnet die Anordnung zurück und vergleicht mit der Vorgabe.
Aufruf: python bildschirm-foto.py [NUMMER 0..4], ohne Nummer alle Aufstellungen gleichzeitig.
Braucht numpy, scipy und opencv-contrib-python-headless.
"""
import cv2,numpy as np
from scipy.optimize import least_squares
D=cv2.aruco.getPredefinedDictionary(cv2.aruco.DICT_4X4_50)
det=cv2.aruco.ArucoDetector(D); p=det.getDetectorParameters(); p.cornerRefinementMethod=cv2.aruco.CORNER_REFINE_SUBPIX; det.setDetectorParameters(p)
W,H=4032,3024
# Zoll zu Breite und Hoehe in cm
def size(z,a=16/9): h=z*2.54/np.hypot(a,1); return h*a,h
def screen(i,w,h):  # Bild des Monitors, 20 px je cm; quer gespeichert, Marken in den Ecken
    s=20; im=np.full((round(h*s),round(w*s),3),235,np.uint8); m=round(min(w,h)*.24*s); q=round(m*.25); pts={}
    for k,(x,y) in enumerate([(q,q),(im.shape[1]-q-m,q),(im.shape[1]-q-m,im.shape[0]-q-m),(q,im.shape[0]-q-m)]):
        im[y:y+m,x:x+m]=cv2.aruco.generateImageMarker(D,i*4+k,m)[...,None]
        c=np.array([[x,y],[x+m,y],[x+m,y+m],[x,y+m]],float)/s-[w/2,h/2]; pts[i*4+k]=c
    return im,pts
R=lambda v:cv2.Rodrigues(np.array(v,float))[0]
# Kuenstliches Foto aller Monitore
def photo(mons,cam,f,light,seed):
    r=np.random.default_rng(seed); img=np.full((H,W,3),70,np.uint8)
    Rc,tc=cam
    for i,(w,h,c,yaw,roll) in enumerate(mons):
        im,_=screen(i,w,h); Rm=R([0,np.radians(yaw),0])@R([0,0,np.radians(roll)])
        q=np.array([[-w/2,-h/2,0],[w/2,-h/2,0],[w/2,h/2,0],[-w/2,h/2,0]])@Rm.T+c
        cc=q@Rc.T+tc; u=np.c_[cc[:,0]/cc[:,2]*f+W/2,cc[:,1]/cc[:,2]*f+H/2]
        M=cv2.getPerspectiveTransform(np.float32([[0,0],[im.shape[1],0],[im.shape[1],im.shape[0]],[0,im.shape[0]]]),np.float32(u))
        w2=cv2.warpPerspective(im,M,(W,H),flags=cv2.INTER_AREA); ma=cv2.warpPerspective(np.full(im.shape[:2],255,np.uint8),M,(W,H))>127
        img[ma]=w2[ma]
    # Verzeichnung der Linse, die der Rechner NICHT kennt
    yy,xx=np.mgrid[0:H,0:W].astype(np.float32); x=(xx-W/2)/f;y=(yy-H/2)/f;k=1+light['dist']*(x*x+y*y)
    img=cv2.remap(img,x*k*f+W/2,y*k*f+H/2,cv2.INTER_LINEAR); del xx,yy
    img=cv2.GaussianBlur(img,(0,0),light['blur']); 
    if light['glare']:
        g=np.zeros((H//8,W//8),np.uint8); cv2.circle(g,(int(W/8*.42),int(H/8*.5)),30,200,-1); g=cv2.resize(cv2.GaussianBlur(g,(0,0),9),(W,H)); img=cv2.add(img,cv2.merge([g]*3))
    n=np.empty_like(img,np.int16); cv2.randn(n,0,light['noise']); img=np.clip(img.astype(np.int16)+n,0,255).astype(np.uint8)
    return cv2.imdecode(cv2.imencode('.jpg',img,[1,82])[1],1)
# Standorte des Handys: ein Foto von vorn oder zwei seitlich versetzte
def cams(n,dist,mid,r):
    o=[]
    for j in range(n):
        ang=(r.uniform(-8,8) if n==1 else [-18,18][j]+r.uniform(-4,4)); 
        Rc=R([np.radians(r.uniform(-8,8)),0,0])@R([0,np.radians(ang),0])@R([0,0,np.radians(r.uniform(-4,4))]); o.append((Rc,-Rc@np.array(mid)+[r.uniform(-5,5),r.uniform(-5,5),dist]))
    return o
# Mehrere Startgroessen, die beste gewinnt: mit nur einer lief ein Laptop neben 32 Zoll falsch
def solve(imgs,mons,known):
    L=[solve1(imgs,mons,known,z) for z in ((24,) if all(known) else (14,24,42))]; L=[a for a in L if a]
    return min(L,key=lambda a:a[0])[1] if L else None
# Brennweite, Standorte, Lagen und fehlende Groessen gemeinsam ausgleichen
def solve1(imgs,mons,known,z0):
    obs=[];seen=set()
    for j,im in enumerate(imgs):
        c,ids,_=det.detectMarkers(im)
        if ids is None: return None
        for a,b in zip(c,ids.ravel()):
            if b<len(mons)*4: obs.append((j,int(b),a[0]));seen.add((j,int(b)//4))
    if len(seen)<len(imgs)*len(mons): return None
    N=len(mons);J=len(imgs); base=[screen(i,m[0],m[1])[1] for i,m in enumerate(mons)]
    # unbekannte Groesse: Start mit 24 Zoll statt echter
    s0=[1 if k else size(z0)[0]/max(m[0],m[1]) for k,m in zip(known,mons)]
    f0=W*26/36; K=np.array([[f0,0,W/2],[0,f0,H/2],[0,0,1.]])
    def pose(j,i):
        P=[];U=[]
        for a,b,c in obs:
            if a==j and b//4==i: P+=[[*x,0] for x in base[i][b]*s0[i]];U+=list(c)
        P=np.array(P,float);U=np.array(U,float)
        ok,rv,tv,_=cv2.solvePnPGeneric(P,U,K,None,flags=cv2.SOLVEPNP_IPPE); return rv[0].ravel(),tv[0].ravel()
    ref=[pose(j,0) for j in range(J)]; x=[np.log(f0)]
    for a,b in ref: x+=[*a,*b]
    for i in range(1,N):
        a,b=pose(0,i); Rr=R(ref[0][0]); x+=[*cv2.Rodrigues(Rr.T@R(a))[0].ravel(),*(Rr.T@(b-ref[0][1]))]
    ui=[i for i in range(N) if not known[i]]; x+=[np.log(s0[i]) for i in ui]
    def fn(x):
        f=np.exp(x[0]); e=[(x[0]-np.log(f0))*20]
        for j,b,c in obs:
            i=b//4; s=np.exp(x[1+6*J+6*(N-1)+ui.index(i)]) if i in ui else 1
            P=np.c_[base[i][b]*s,np.zeros(4)]
            if i: o=1+6*J+6*(i-1); P=P@R(x[o:o+3]).T+x[o+3:o+6]
            P=P@R(x[1+6*j:4+6*j]).T+x[4+6*j:7+6*j]
            e+=list(((np.c_[P[:,0]/P[:,2],P[:,1]/P[:,2]]*f+[W/2,H/2]-c)).ravel())
        return np.array(e)
    s=least_squares(fn,x,loss='soft_l1',x_scale='jac',max_nfev=60); x=s.x; out=[]
    for i in range(1,N):
        o=1+6*J+6*(i-1);Q=R(x[o:o+3]);t=x[o+3:o+6]; roll=np.degrees(np.arctan2(Q[1,0],Q[1,1])); out.append((t,roll,np.exp(x[1+6*J+6*(N-1)+ui.index(i)]) if i in ui else 1))
    return s.cost,out
# Aufstellung: Zoll, Hoehenversatz in cm, Winkel zur Seite, Drehung
def mk(zs,off,yaws,rolls):
    ms=[];w0,h0=size(zs[0]);ms.append((w0,h0,np.zeros(3),0,0));xr=w0/2+1;zr=0
    for z,o,y,r in zip(zs[1:],off,yaws,rolls):
        w,h=size(z); ew=h if r else w; a=np.radians(y); d=np.array([np.cos(a),0,-np.sin(a)])
        c=np.array([xr+1,o,zr])+d*ew/2; ms.append((w,h,c,y,r)); e=c+d*ew/2; xr,zr=e[0],e[2]
    return ms
S={'zwei nebeneinander':([27,24],[4],[0],[0]),'zweiter hochkant':([27,24],[-3],[0],[90]),'zweiter 30 Grad gedreht':([27,24],[5],[30],[0]),
'drei, aussen gedreht':([27,27,24],[2,-6],[15,30],[0,90]),'gross und Laptop':([32,14],[14],[15],[0])}
import subprocess,sys
if len(sys.argv)<2:
    sys.exit(max(p.wait() for p in [subprocess.Popen([sys.executable,__file__,str(i)]) for i in range(len(S))]))
cv2.setNumThreads(1)
for name,a in [list(S.items())[int(sys.argv[1])]]:
  ms=mk(*a); mid=np.mean([m[2] for m in ms],0)
  for mode,n in (('Groesse bekannt',1),('Groesse unbekannt',1),('Groesse unbekannt',2)):
    E=[];Rr=[];Z=[];fail=0;order=0;T=6
    for t in range(T):
        r=np.random.default_rng(100+t); L=dict(dist=r.uniform(-.02,.02),blur=r.uniform(.8,2.5),noise=r.uniform(3,14),glare=t%2)
        f=W*r.uniform(23,28)/36; span=max(abs(m[2][0]-mid[0])+m[0]/2 for m in ms)*2; dist=span*f/W*1.45
        im=[photo(ms,c,f,L,t) for c in cams(n,dist,mid,r)]
        o=solve(im,ms,[True]+[mode=='Groesse bekannt']*(len(ms)-1))
        if o is None: fail+=1;continue
        for (tr,ro,s),m in zip(o,ms[1:]):
            E.append(abs(tr[1]-m[2][1]));Rr.append(abs((ro-m[4]+180)%360-180));Z.append(abs(s-1)*100);order+=(tr[0]>0)
    print(f"{name:26}{mode:18}Fotos {n}: Hoehe max {max(E):6.2f} cm, Drehung max {max(Rr):5.2f} Grad, Groesse max {max(Z):5.1f} %, Seite richtig {order}/{len(E)}, nicht erkannt {fail}/{T}",flush=True)
