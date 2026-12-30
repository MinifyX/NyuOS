// SPDX-License-Identifier: GPL-2.0-or-later
// Der Regler von NyuOS: ein Knopf aus Glas auf einem Strich aus zähem Wasser. Herkunft: NyuOS-Design, entwuerfe/regler-klar.html
const BUNT=['#ff4d8d','#ff9a3c','#ffd93b','#3ddc84','#38b6ff','#9b5cff'].map(e=>[1,3,5].map(i=>parseInt(e.slice(i,i+2),16)));
const misch=(a,b,t)=>a.map((x,i)=>x+(b[i]-x)*t),rgb=(f,a=1)=>`rgba(${f.map(Math.round)},${a})`,WEISS=[255,255,255],SCHWARZ=[20,18,34];
const kreis=wo=>{wo=((wo%6)+6)%6;return misch(BUNT[Math.floor(wo)],BUNT[(Math.floor(wo)+1)%6],wo%1)};
const EASE=t=>t>=1?1:1-2**(-10*t);
// Farben mischen, wie das Auge sie sieht (Oklab). Sonst liegt zwischen Grün und Orange ein schmutziges Grau.
const hin=f=>{const [r,g,b]=f.map(v=>(v/=255)<=.04045?v/12.92:((v+.055)/1.055)**2.4),l=Math.cbrt(.4122214708*r+.5363325363*g+.0514459929*b),m=Math.cbrt(.2119034982*r+.6806995451*g+.1073969566*b),s=Math.cbrt(.0883024619*r+.2817188376*g+.6299787005*b);
  return[.2104542553*l+.793617785*m-.0040720468*s,1.9779984951*l-2.428592205*m+.4505937099*s,.0259040371*l+.7827717662*m-.808675766*s]};
const her=([L,a,b])=>{const l=(L+.3963377774*a+.2158037573*b)**3,m=(L-.1055613458*a-.0638541728*b)**3,s=(L-.0894841775*a-1.291485548*b)**3;
  return[4.0767416621*l-3.3077115913*m+.2309699292*s,-1.2684380046*l+2.6097574011*m-.3413193965*s,-.0041960863*l-.7034186147*m+1.707614701*s].map(v=>255*Math.max(0,Math.min(1,v<=.0031308?12.92*v:1.055*v**(1/2.4)-.055)))};
const auge=(a,b,t)=>t<=0?a:t>=1?b:her(misch(hin(a),hin(b),t));
// Wasser in einer Rinne: gedämpfte Wellengleichung, eine Zelle alle zwei Punkte. Das Tempo ist fest, wie weit eine Welle zu sehen ist, hängt nur davon ab, wie kräftig sie begann.
const ZELLE=2,TEMPO=210,TAKT=1/240,DAEMPFUNG=3.4,ZAEH=2600;
class Wasser{
  constructor(breite){this.n=Math.ceil(breite/ZELLE)+1;this.h=new Float32Array(this.n);this.v=new Float32Array(this.n);this.rest=0}
  schritt(dt){this.rest=Math.min(this.rest+dt,.05);const {h,v,n}=this,k=(TEMPO/ZELLE)**2*TAKT,z=ZAEH/ZELLE**2*TAKT,alt=this.alt||=new Float32Array(n);
    while(this.rest>=TAKT){this.rest-=TAKT;alt.set(v);
      for(let i=0;i<n;i++){const l=i?i-1:0,r=i<n-1?i+1:i,rand=Math.max(0,1-Math.min(i,n-1-i)/14);
        // Zäh wie Seide: Nachbarn nehmen einander mit, kurze Kräusel verschwinden. An den Enden läuft die Welle aus, statt zurückzukommen.
        v[i]+=(h[l]+h[r]-2*h[i])*k+(alt[l]+alt[r]-2*alt[i])*Math.min(.2,z);v[i]*=1-(DAEMPFUNG+40*rand)*TAKT}
      for(let i=0;i<n;i++){const rand=Math.max(0,1-Math.min(i,n-1-i)/14);h[i]=(h[i]+v[i]*TAKT)*(1-(1.1+16*rand)*TAKT)}}
  }
  // Der Knopf schiebt Wasser vor sich her, dahinter fehlt es.
  schiebe(x,dx){const w=15;for(let i=0;i<this.n;i++){const d=(i*ZELLE-x)/w;if(Math.abs(d)<4)this.h[i]+=dx*.019*d*Math.exp(.5-d*d/2)}}
  // Beim Loslassen läuft die Bugwelle in diese Richtung weiter. 0: ein Tropfen fällt hinein, die Ringe laufen nach beiden Seiten.
  loslassen(x,wohin,stark){const w=13+7*stark;for(let i=0;i<this.n;i++){const d=(i*ZELLE-x)/w;if(Math.abs(d)>4)continue;const g=stark*Math.exp(-d*d/2);this.h[i]+=g;if(wohin)this.v[i]+=wohin*TEMPO*g*d/w}}
  hoehe(x){const p=Math.max(0,Math.min(this.n-1.001,x/ZELLE)),i=Math.floor(p),t=p-i;const h=Math.tanh(this.h[i]*(1-t)+this.h[i+1]*t);return h<0?h*.2:h}
  ruht(){for(let i=0;i<this.n;i++)if(Math.abs(this.h[i])>.004||Math.abs(this.v[i])>.2)return false;return true}
}
// Macht aus einer Leinwand mit `data-wert` und `data-anfang` (Farbe der ersten Welle) einen Regler. `ruhe()` sagt, ob sich nichts bewegen soll, `dunkel()`, ob der Grund dunkel ist.
export function regler(c,ruhe,dunkel){
  const wert0=+c.dataset.wert,anfang=+c.dataset.anfang,eigen=c.dataset.farbe?[1,3,5].map(i=>parseInt(c.dataset.farbe.slice(i,i+2),16)):null;
  const aus=c.parentElement.querySelector('output'),s=c.getContext('2d'),rand=17;
  let B=0,wasser,wert=wert0,zeigt=wert0,ab=null,griff=0,drueck=0,haelt=false,drueber=false,nah=0,von=wert0,offen=null,laeuft=false,davor=0;
  const X=w=>rand+(B-2*rand)*w/100,farbe=(x,ende)=>eigen||misch(kreis(5*x/Math.max(ende,1)),WEISS,.02);
  function streifen(x0,x1,oben,unten,fuell){// Genau eine Spalte je Bildpunkt, sonst sieht man feine Streifen.
    const f=devicePixelRatio||1;for(let i=Math.round(x0*f);i<Math.round(x1*f);i++){const x=(i+.5)/f;s.fillStyle=fuell(x);s.fillRect(i/f,oben(x),1/f,unten(x)-oben(x))}}
  // Farbe bekommen nur die Berge, im Tal bleibt das Wasser, wie es ist.
  const berg=h=>{const q=Math.max(0,Math.min(1,(h-.03)*2.2));return q*q*(3-2*q)},bunt=(x,k)=>kreis(anfang+Math.abs(x-k)/24);
  function male(){
    const f=devicePixelRatio||1;c.width=Math.round(B*f);c.height=Math.round(72*f);s.scale(f,f);const k=X(zeigt),m=36;aus.textContent=Math.round(wert)+' %';c.setAttribute('aria-valuenow',Math.round(wert));
    const D=7,hub=3.2,leer=dunkel()?[200,196,230]:[60,52,96],eigene=farbe(k,k);
    const ende=x=>{const e=Math.min(x,B-x),r=D/2;return e<=0?0:e<r?Math.sqrt(r*r-(r-e)**2):r};
    const linie=x=>ende(x)+Math.max(0,Math.min(1,(Math.min(x,B-x)-3)/18))*wasser.hoehe(x)*hub;
    // Der Übergang von voll zu leer ist weich, wie ein Wasserrand am Glas. Unter dem Knopf sieht man ihn nur durch die Linse.
    const voll=x=>Math.max(0,Math.min(1,(k-x)/9+.5));
    const male1=(halb,a=0,b=B)=>{
      streifen(a,b,x=>m-halb(x),x=>m+halb(x),x=>rgb(leer,(dunkel()?.22:.13)*(1-voll(x))));
      streifen(a,b,x=>m-halb(x),x=>m+halb(x),x=>{const q=berg(wasser.hoehe(x)),v=voll(x);return v>.001?rgb(q?auge(farbe(Math.min(x,k),k),bunt(x,k),q):farbe(Math.min(x,k),k),v+(1-v)*q):rgb(bunt(x,k),q)})};
    const pille=(b,h)=>{s.beginPath();s.roundRect(-b/2,-h/2,b,h,h/2)};
    const z=Math.max(-.16,Math.min(.16,drueck));
    male1(linie);
    const b=(30+10*griff)*(1+Math.abs(z)),h=(18+7*griff)*(1-Math.abs(z)*.5),glas=Math.min(1,griff*1.6);
    s.save();s.translate(k,m);
    // Der Schatten reicht ein Stück unter das Glas, sonst bleibt an der Kante eine Naht.
    s.save();s.beginPath();s.rect(-70,-36,140,72);s.roundRect(-b/2+1,-h/2+1,b-2,h-2,h/2);s.clip('evenodd');
    for(const [wo,weich,a] of [[.5,1.5,.16],[3+2*griff,10+6*griff,.24]]){s.shadowColor=rgb(misch([44,34,92],eigene,.3),a);s.shadowBlur=weich*f;s.shadowOffsetY=wo*f;pille(b-.6,h-.6);s.fillStyle='#fff';s.fill()}s.restore();
    // Körper: in Ruhe weiß, angefasst eine Linse
    pille(b,h);s.fillStyle='#fff';s.fill();
    if(glas>.01){
      s.save();pille(b,h);s.clip();s.globalAlpha=glas;s.translate(-k,-m);
      // In der Mitte ruhe() vergrößert, nur auf den letzten Punkten biegt sich alles zur Kante hin.
      const quer=x=>Math.min(1,Math.abs(x-k)/(b/2)),durch=x=>k+(x-k)*(.72+.28*quer(x)**4),hoch=x=>linie(durch(x))*(1.7-.7*quer(x)**4);
      streifen(k-b/2,k+b/2,x=>m-hoch(x),x=>m+hoch(x),x=>{const y=durch(x),q=berg(wasser.hoehe(y)),v=voll(y);return rgb(auge(auge(misch(WEISS,leer,.15),farbe(Math.min(y,k),k),v),bunt(y,k),q))});
      s.restore();
      // Wölbung: weicher Schatten innen unten, wie bei einem Tropfen auf einem Blatt
      s.save();pille(b,h);s.clip();s.beginPath();s.rect(-70,-60,140,120);s.roundRect(-b/2,-h/2,b,h,h/2);
      s.shadowColor=rgb(misch([44,34,92],eigene,.55),.3*glas);s.shadowBlur=5*f;s.shadowOffsetY=-1.5*f;s.fillStyle='#fff';s.fill('evenodd');s.restore();
    }
    // Rand: eine einzige Linie, genau auf der Kante
    s.lineWidth=1;pille(b-1,h-1);
    {
      const g=s.createLinearGradient(-b/2,0,b/2,0),links=farbe(k-b/2,k),rechts=griff>.02?bunt(k+b/2,k):eigene;
      g.addColorStop(0,rgb(misch(links,WEISS,.1),.75));g.addColorStop(.55,rgb(misch(eigene,WEISS,.25),.6));g.addColorStop(1,rgb(misch(auge(eigene,rechts,berg(wasser.hoehe(k+b/2))),WEISS,.35),.5));s.strokeStyle=g;s.stroke();
    }
    s.restore();
  }
  function bild(jetzt){
    const dt=Math.min(.05,Math.max(0,(jetzt-davor)/1000));davor=jetzt;const alt=zeigt;
    if(ab){const t=(jetzt-ab.seit)/420;zeigt=wert+(ab.von-wert)*(1-EASE(t));if(t>=1)ab=null}else zeigt=wert;
    const dx=X(zeigt)-X(alt);if(dx&&!ruhe())wasser.schiebe(X(zeigt),dx);
    // Losgelassen zählt erst, wenn der Knopf angekommen ist.
    if(offen&&!haelt&&Math.abs(zeigt-wert)<.4){if(!ruhe()){const weit=Math.abs(offen.um)/100;wasser.loslassen(X(wert),Math.sign(offen.um),offen.um?.16+.8*Math.sqrt(weit):.36)}offen=null}
    if(!ruhe())wasser.schritt(dt);else{wasser.h.fill(0);wasser.v.fill(0)}
    nah+=((drueber||haelt?1:0)-nah)*(1-Math.exp(-dt*16));griff+=((haelt?1:0)-griff)*(1-Math.exp(-dt*18));drueck+=((ruhe()?0:dx/Math.max(dt,.004)/4200)-drueck)*(1-Math.exp(-dt*11));
    male();
    if(haelt||ab||offen||!wasser.ruht()||Math.abs(griff-(haelt?1:0))>.01||Math.abs(nah-(drueber||haelt?1:0))>.01||Math.abs(drueck)>.004)requestAnimationFrame(bild);else laeuft=false}
  const los=()=>{if(!laeuft){laeuft=true;davor=performance.now();requestAnimationFrame(bild)}};
  const nach=x=>Math.max(0,Math.min(100,(x-c.getBoundingClientRect().left-rand)/(B-2*rand)*100));let neben=0;
  c.onpointerdown=e=>{if(e.button)return;e.preventDefault();c.focus({focusVisible:false});haelt=true;von=wert;offen=null;const x=e.clientX-c.getBoundingClientRect().left-X(zeigt);
    if(Math.abs(x)<=16)neben=x;else{neben=0;if(!ruhe())ab={von:zeigt,seit:performance.now()};wert=nach(e.clientX)}los()};
  addEventListener('pointermove',e=>{if(haelt){wert=nach(e.clientX-neben);los()}});
  for(const t of['pointerup','pointercancel','blur'])addEventListener(t,()=>{if(haelt){haelt=false;offen={um:Math.round(wert)-Math.round(von)};los()}});
  c.onpointerenter=()=>{drueber=true;los()};c.onpointerleave=()=>{drueber=false;los()};
  c.onkeydown=e=>{const um={ArrowRight:5,ArrowUp:5,ArrowLeft:-5,ArrowDown:-5}[e.key];if(!um)return;e.preventDefault();const alt=wert;ab=ruhe()?null:{von:zeigt,seit:performance.now()};wert=Math.max(0,Math.min(100,wert+um));offen={um:wert-alt};los()};
  new ResizeObserver(()=>{if(c.clientWidth!==B){B=c.clientWidth;wasser=new Wasser(B);male()}}).observe(c);
  return () => { if (wasser) male(); };
}
