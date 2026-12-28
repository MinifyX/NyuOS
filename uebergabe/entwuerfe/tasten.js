// Tastaturbild für die Entwürfe: Lage und Beschriftung der Tasten, ISO und ANSI
const REIHEN={de:['^1234567890ß´','qwertzuiopü+','asdfghjklöä#','<yxcvbnm,.-'],us:['`1234567890-=','qwertyuiop[]',"asdfghjkl;'\\",'zxcvbnm,./'],fr:['²&é"\'(-è_çà)=','azertyuiop^$','qsdfghjklmù*','<wxcvbn,;:!']};
const OBEN={de:['°!"§$%&/()=?`','','',''],us:['~!@#$%^&*()_+','','',''],fr:['','','','']};
const NAMEN={de:{esc:'Esc',back:'⟵',tab:'Tab',caps:'Feststell',enter:'↵',shift:'Umschalt',ctrl:'Strg',alt:'Alt',gr:'AltGr',space:'Leertaste',nav:['Druck','Rollen','Pause','Einfg','Pos1','Bild ↑','Entf','Ende','Bild ↓']},us:{esc:'Esc',back:'⟵',tab:'Tab',caps:'Caps',enter:'↵',shift:'Shift',ctrl:'Ctrl',alt:'Alt',gr:'Alt',space:'Space',nav:['PrtSc','ScrLk','Pause','Ins','Home','PgUp','Del','End','PgDn']}};
const SYM={ordner:'<path d="M3 5.500h5l1.500 2H17v8.500H3z"/>',schloss:'<rect x="4.500" y="9" width="11" height="7.500" rx="1.600"/><path d="M7 9V6.600a3 3 0 0 1 6 0V9"/>',glocke:'<path d="M5 14V9a5 5 0 0 1 10 0v5l1.200 1.200H3.800zM8.500 17.500h3"/>',regler:'<path d="M3 7h14M3 13h14"/><circle cx="12.500" cy="7" r="2" fill="currentColor"/><circle cx="7.500" cy="13" r="2" fill="currentColor"/>',ablage:'<path d="M7 4.500H5V17h10V4.500h-2M7.500 3h5v3h-5z"/>',desktop:'<rect x="3" y="4" width="14" height="9.500" rx="1.500"/><path d="M7.500 16.500h5"/>',frage:'<path d="M7.300 7.500a2.700 2.700 0 1 1 4 2.400c-.9.500-1.300 1-1.300 2M10 15v.1"/>',app:'<rect x="3.500" y="4" width="13" height="12" rx="2"/><path d="M3.500 7.500h13"/>',plus:'<path d="M10 4.500v11M4.500 10h11"/>',zu:'<path d="M5.500 5.500l9 9M14.500 5.500l-9 9"/>',puls:'<path d="M2.500 10.500h3.500l2.500-6 3.500 11 2-5h3.500"/>'};
// Liefert [Kennung, Beschriftung, x, y, Breite, Höhe] in Einheiten einer Taste
const tasten=(l,nav=true,mac)=>{const iso=l!='us',n=NAMEN[l=='us'?'us':'de'],r=REIHEN[l],o=OBEN[l],k=[],F=.25;
 k.push(['esc',n.esc,0,0,1]);[2,3,4,5,6.5,7.5,8.5,9.5,11,12,13,14].forEach((x,i)=>k.push(['F'+(i+1),'F'+(i+1),x,0,1]));
 [...r[0]].forEach((c,i)=>k.push([c,c.toUpperCase()==c||c=='ß'?c:l=='fr'?c:c.toUpperCase(),i,1+F,1,1,o[0][i]]));k.push(['back',n.back,13,1+F,2]);
 k.push(['tab',n.tab,0,2+F,1.5]);[...r[1]].forEach((c,i)=>k.push([c,c.toUpperCase(),1.5+i,2+F,1]));
 k.push(['caps',n.caps,0,3+F,1.75]);[...r[2]].slice(0,iso?12:11).forEach((c,i)=>k.push([c,c.toUpperCase(),1.75+i,3+F,1]));
 if(iso)k.push(['enter',n.enter,13.5,2+F,1.5,2]);else k.push(['\\','\\',13.5,2+F,1.5],['enter',n.enter,12.75,3+F,2.25]);
 k.push(['shift',iso&&!nav?'⇧':n.shift,0,4+F,iso?1.25:2.25]);[...r[3]].forEach((c,i)=>k.push([c,c.toUpperCase(),(iso?1.25:2.25)+i,4+F,1]));k.push(['shift2',n.shift,12.25,4+F,2.75]);
 if(mac)k.push(['fn','fn',0,5+F,1],['ctrl','⌃ ctrl',1,5+F,1],['alt','⌥ alt',2,5+F,1.25],['cmd','⌘ cmd',3.25,5+F,1.5],['space',' ',4.75,5+F,5.25],['cmd2','⌘ cmd',10,5+F,1.5],['alt2','⌥ alt',11.5,5+F,1.25],['left','←',12.75,5+F,.75],['up','↑↓',13.5,5+F,.75],['right','→',14.25,5+F,.75]);
 else{[['ctrl',n.ctrl],['win','win'],['alt',n.alt]].forEach(([a,b],i)=>k.push([a,b,1.25*i,5+F,1.25]));k.push(['space',n.space,3.75,5+F,6.25]);[['gr',n.gr],['win2','win'],['menu','☰'],['ctrl2',n.ctrl]].forEach(([a,b],i)=>k.push([a,b,10+1.25*i,5+F,1.25]))}
 if(nav){n.nav.forEach((b,i)=>k.push([['druck','rollen','pause','einfg','pos1','bildauf','entf','ende','bildab'][i],b,15.25+i%3,i<3?0:1+F+Math.floor(i/3)-1,1]));k.push(['up','↑',16.25,4+F,1],['left','←',15.25,5+F,1],['down','↓',16.25,5+F,1],['right','→',17.25,5+F,1])}
 return k};
// u = Breite einer Taste, h = Höhe, wer = {Kennung: [Text, Farbe, Klasse]}
const tastatur=(l,u,h,wer={},o={})=>{const g=o.g||5,q=tasten(l,o.nav!==false,o.mac),W=Math.max(...q.map(k=>k[2]+k[4]));
 return`<div class="tast ${o.klein?'kl':''}" style="width:${W*u-g}px;height:${6.25*h-g}px">`+q.map(([id,t,x,y,b,z=1,ob])=>{const a=wer[id],w=b*u-g,H=z*h-g,s=`left:${x*u}px;top:${y*h}px;width:${w}px;height:${H}px;`,lab=t=='win'?`<svg width="${o.klein?11:17}" height="${o.klein?11:17}" viewBox="0 0 64 64"><circle cx="32" cy="32" r="22" fill="none" stroke="currentColor" stroke-width="10"/><circle cx="32" cy="32" r="6" fill="currentColor"/></svg>`:t.replace('<','&lt;');
  const m=(o.mod||[]).includes(id);
  if(id=='enter'&&z==2){const i=.25*u,r=7;return`<div class="ta ${m?'mod':''} iso" style="${s}"><svg width="${w}" height="${H}" style="position:absolute;inset:0;overflow:visible"><path d="M${r} .5H${w-r}Q${w-.5} .5 ${w-.5} ${r}V${H-r}Q${w-.5} ${H-.5} ${w-r} ${H-.5}H${i+r}Q${i+.5} ${H-.5} ${i+.5} ${H-r}V${h-g}H${r}Q.5 ${h-g} .5 ${h-g-r}V${r}Q.5 .5 ${r} .5z" class="isop"/></svg><b>${lab}</b></div>`}
  return`<div class="ta ${a?'hat '+(a[2]||''):''} ${m?'mod':''} ${o.nur&&o.nur.includes(id)?'ziel':''}" style="${s}${a?'--k:'+a[1]:''}"><b>${lab}</b>${a?(a[0][0]=='#'?`<svg class="z sy" width="17" height="17" viewBox="0 0 20 20">${SYM[a[0].slice(1)]}</svg>`:`<span>${a[0]}</span>`):''}</div>`}).join('')+`</div>`};
document.head.insertAdjacentHTML('beforeend',`<style>
.tast{position:relative;margin:0 auto}.ta{position:absolute;border:1px solid var(--border);border-radius:8px;background:var(--surface);color:var(--muted);padding:5px 8px;overflow:hidden}.ta b{font-weight:600;font-size:14px;line-height:19px;display:block;white-space:nowrap}
.ta .sy{position:absolute;right:6px;bottom:6px;color:color-mix(in srgb,var(--k) 75%,var(--ink))}.ta span{position:absolute;left:7px;right:1px;bottom:6px;font-size:12px;line-height:14px;color:var(--ink);font-weight:500}
.ta.hat{background:color-mix(in srgb,var(--k) 13%,var(--surface));border-color:color-mix(in srgb,var(--k) 55%,var(--border));color:var(--ink)}.ta.hat b{font-weight:700}
.ta.on{box-shadow:0 0 0 2px var(--surface),0 0 0 4px var(--ink)}.ta.mod{background:var(--accent);border-color:var(--accent);color:var(--on)}
.iso{border:0;background:none!important}.isop{fill:var(--surface);stroke:var(--border)}.iso b{position:relative}
.tast.kl .ta{border-radius:5px;padding:0;display:grid;place-items:center}.tast.kl .ta b{font-size:11.5px;line-height:14px}.tast.kl .iso b{left:3px}
.ziel{background:var(--accent)!important;color:var(--on)!important;border-color:var(--accent)!important}</style>`);
