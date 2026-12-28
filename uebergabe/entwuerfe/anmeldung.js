Object.assign(zs,{fi:'<path d="M4.300 8.200A6 6 0 0 1 14.700 6M16 9.300c.2 1.900 0 3.700-.5 5.300M4 11.300c0 1.300-.2 2.300-.6 3.200M6.700 15.900c.6-1.500.8-3 .8-5.400a2.500 2.500 0 0 1 5 0c0 2.600-.3 4.600-1.100 6.500M10 10.500c0 2.800-.3 4.700-1.200 6.600"/>',
 ge:'<path d="M3.500 6.800V4.800a1.300 1.300 0 0 1 1.300-1.300h2M13.200 3.500h2a1.300 1.300 0 0 1 1.300 1.300v2M16.500 13.200v2a1.300 1.300 0 0 1-1.300 1.300h-2M6.800 16.500h-2a1.300 1.300 0 0 1-1.300-1.300v-2M7.400 7.700v1.100M12.600 7.700v1.100M7.300 12.300a4 4 0 0 0 5.400 0"/>',
 sl:'<circle cx="6.500" cy="10" r="3.300"/><path d="M9.800 10H17M14 10v2.800M16.800 10v2"/>',pin:'<path d="M5 5h.1M10 5h.1M15 5h.1M5 10h.1M10 10h.1M15 10h.1M5 15h.1M10 15h.1M15 15h.1" stroke-width="2.600"/>',ke:'<rect x="2.800" y="6" width="14.400" height="8" rx="2"/><path d="M6 10h.1M10 10h.1M14 10h.1" stroke-width="2.200"/>',
 ki:'<path d="M3.500 4.500h13v9h-7l-3.500 3v-3H3.500zM7 9h.1M10 9h.1M13 9h.1"/>'});
Object.assign(pg,{Aussehen:pg.Darstellung});
const sb=side('Konto',['Aussehen','Konto','Speicher','Netzwerk','Datum und Uhrzeit','Standardprogramme','Datenschutz & Sicherheit','Über dieses System']);
const m=t=>`<span class=m>${t}</span>`,lt=n=>`<span class=lt>${z(n)}</span>`,r=(i,n,s,e)=>`<div class=row>${i}<div class=g>${n}${s?`<small>${s}</small>`:''}</div>${e||''}</div>`;
const sw=on=>`<span class="sw ${on?'on':''}"></span>`,btn=(t,c='')=>`<span class="btn ${c}">${t}</span>`,dd=t=>`<span class=dd>${t}${z('down',16)}</span>`,gut=t=>`<span class=gut>${z('check',16)}${t}</span>`;
const zeig=(l)=>document.getElementById('g').innerHTML=l.map(([a,b,c])=>`<div><h2>${a}</h2><p class=cap>${b}</p>${c}</div>`).join('');
const dunkel=(k,x)=>`<div class="sc ${k}"><div class=dk></div><div class=dlg>${x}</div></div>`;
