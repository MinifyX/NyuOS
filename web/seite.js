// SPDX-License-Identifier: GPL-2.0-or-later
import { ring } from "./ring.js";
const tap = (what, ...parts) => { what.down(...parts); what.up(true); };
if (document.querySelector(".big")) home();
const bar = document.querySelector(".bar"), start = bar.querySelector(".home"), more = bar.querySelector(".more"), small = ring(start.querySelector("canvas"), { pad: 1.2, depth: 0.12, ink: () => getComputedStyle(bar).color });
start.onpointerdown = (e) => { if (e.button === 0) small.down("inner", "outer"); };
start.onpointerleave = start.onpointercancel = () => small.up(false);
start.onclick = (e) => {
  if (e.detail) small.up(true); else tap(small, "inner", "outer");
  menu(false);
  if (scrollY > 200) scrollTo({ top: 0 });
};
const menu = (open) => more.setAttribute("aria-expanded", bar.classList.toggle("open", open));
more.onclick = () => menu();
addEventListener("keydown", (e) => { if (e.key === "Escape" && bar.classList.contains("open")) { menu(false); more.focus(); } });
addEventListener("pointerdown", (e) => { if (!bar.contains(e.target)) menu(false); });
const links = [...bar.querySelectorAll("a")];
for (const link of links) link.onclick = () => menu(false);
// Der bunte Strich steht unter der offenen Seite und gleitet zu dem Eintrag, auf den man zeigt.
const mark = bar.querySelector(".strich");
let current = links.find((a) => a.pathname === location.pathname && !a.hash) ?? null, shown = null, spot = 0;
const move = (jump, link = current) => {
  const first = !shown;
  shown = link;
  mark.classList.toggle("da", !!link);
  if (!link?.offsetWidth) return; // Eingeklapptes Menü
  const wide = link.parentElement.clientWidth, list = link.offsetTop && link.offsetHeight > 50;
  const left = link.offsetLeft + (list ? 14 : (link.offsetWidth - 20) / 2);
  mark.classList.toggle("fest", !!jump || first); // Beim ersten Mal blendet er ein, statt von irgendwo heranzufliegen.
  mark.classList.toggle("links", left < spot);
  Object.assign(mark.style, { left: `${left}px`, right: `${wide - left - 20}px`, top: `${link.offsetTop + link.offsetHeight - 7}px` });
  spot = left;
};
for (const link of links) {
  link.onpointerenter = (e) => { if (e.pointerType === "mouse") move(false, link); };
  link.onfocus = () => { if (link.matches(":focus-visible")) move(false, link); };
  link.onblur = () => move();
}
bar.querySelector("div").onpointerleave = () => move();
current?.setAttribute("aria-current", "page");
// „Über mich“ steht ganz unten und kommt nie bis zur Mitte, deshalb zählt dort schon die untere Hälfte.
for (const [hash, below] of [["#ki", "-49%"], ["#wer", "0px"]]) {
  const part = document.querySelector(hash), link = links.find((a) => a.hash === hash);
  if (part) new IntersectionObserver(([{ isIntersecting }]) => {
    if (isIntersecting) current = link; else if (current === link) current = null;
    if (isIntersecting) link.setAttribute("aria-current", "true"); else link.removeAttribute("aria-current");
    move();
  }, { rootMargin: `-50% 0px ${below} 0px` }).observe(part);
}
new ResizeObserver(() => move(true)).observe(bar);
// Bilder umschalten, auch mit den Pfeiltasten
for (const dock of document.querySelectorAll(".dock")) {
  const tabs = [...dock.children], part = dock.closest("section"), name = part.querySelector("#was");
  const show = (tab) => {
    for (const other of tabs) {
      other.setAttribute("aria-selected", other === tab);
      other.tabIndex = other === tab ? 0 : -1;
      document.getElementById(other.getAttribute("aria-controls")).hidden = other !== tab;
    }
    part.querySelector(".say").textContent = tab.dataset.text;
    if (name) name.textContent = tab.textContent;
  };
  tabs.forEach((tab, i) => {
    tab.onclick = () => show(tab);
    tab.onkeydown = (e) => {
      const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
      if (!step) return;
      const next = tabs[(i + step + tabs.length) % tabs.length];
      show(next), next.focus();
    };
  });
}
// Zwölf Etappen als Ring
const colors = ["#ff4d8d", "#ff9a3c", "#ffd93b", "#3ddc84"], at = (a) => [Math.sin(a) * 84, -Math.cos(a) * 84].map((v) => v.toFixed(2)).join(" ");
const way = document.querySelector(".way svg");
if (way) way.innerHTML = Array.from({ length: 12 }, (_, i) => {
  const from = (i / 12) * 2 * Math.PI + 0.2, to = ((i + 1) / 12) * 2 * Math.PI - 0.12, half = from + (to - from) * 0.4;
  const line = (a, b, c) => `<path d="M${at(a)}A84 84 0 0 1 ${at(b)}" stroke="${c}" stroke-width="22" stroke-linecap="round" fill="none"/>`;
  return line(from, to, colors[i] ?? "#bcc2ce") + (i === 4 ? line(from, half, "#38b6ff") : "");
}).join("") + '<circle r="23" fill="#1b1a1f"/>';

// Nur auf der Startseite: der große Ring, die Begrüßung und die Frage, ob der Browser sie sich merken darf.
function home() {
  const big = document.querySelector(".big"), logo = ring(big.firstChild, { pad: 0.616, ink: "#fff" });
  let pushed = null;
  big.onpointerdown = (e) => {
    pushed = e.button === 0 ? logo.find(e) : null;
    if (!pushed) return e.preventDefault();
    big.setPointerCapture(e.pointerId);
    logo.down(pushed);
  };
  big.onpointermove = (e) => { big.style.cursor = pushed || logo.find(e) ? "pointer" : "default"; };
  big.onpointerup = (e) => {
    if (pushed) logo.up(pushed === "outer" && logo.find(e) === "outer");
    pushed = null;
  };
  big.onpointercancel = () => { pushed = null; logo.up(false); };
  big.onclick = (e) => { if (!e.detail) tap(logo, "outer"); }; // Tastatur
  // Erst ein Ja speichert etwas. Ein Nein löscht es wieder und wird selbst nicht gespeichert.
  const ask = document.querySelector(".frage"), choice = document.querySelector(".wahl");
  if (!ask) return; // Die englische Startseite hat keine Begrüßung.
  let back = null;
  const answer = (yes) => {
    try { if (yes) localStorage.setItem("begruesst", "ja"); else localStorage.removeItem("begruesst"); } catch { /* Der Browser erlaubt keinen Speicher. */ }
    ask.hidden = true;
    back?.focus();
    back = null;
  };
  for (const button of ask.querySelectorAll("button")) button.onclick = () => answer(button.value === "ja");
  choice.onclick = () => { ask.hidden = false; back = choice; ask.querySelector("button").focus(); };
  // Der Vorspann endet damit, dass sein Ring genau auf den großen fliegt.
  const hallo = document.querySelector(".hallo"), page = document.documentElement;
  if (page.classList.contains("neu")) {
    const others = [...document.querySelectorAll("main, .bar")], sign = hallo.querySelector("svg");
    others.forEach((part) => { part.inert = true; });
    big.style.visibility = "hidden";
    const skips = ["keydown", "wheel", "touchmove"];
    const leave = () => {
      clearTimeout(timer);
      skips.forEach((kind) => removeEventListener(kind, leave));
      hallo.onclick = null;
      const to = big.firstChild.getBoundingClientRect(), from = sign.getBoundingClientRect();
      const x = to.left + to.width / 2 - from.left - from.width / 2, y = to.top + to.height / 2 - from.top - from.height / 2;
      sign.style.transform = `translate(${x}px, ${y}px) scale(${to.width / 2.232 / from.width})`;
      hallo.classList.add("away");
      page.classList.add("auf");
      others.forEach((part) => { part.inert = false; });
      setTimeout(() => {
        big.style.visibility = "";
        page.classList.remove("neu", "auf");
        hallo.remove();
        tap(logo, "outer");
        setTimeout(() => { ask.hidden = false; }, 1800);
      }, 1080);
    };
    const timer = setTimeout(leave, 3500);
    skips.forEach((kind) => addEventListener(kind, leave, { passive: true }));
    hallo.onclick = leave;
  } else {
    hallo.remove();
    setTimeout(() => tap(logo, "outer"), 500);
  }
}

// Klänge zum Anhören. Geladen wird erst beim Klick, und es spielt immer nur einer.
let sound, playing;
const quiet = () => { const old = playing; playing = null; if (old) { old.source.stop(); old.button.classList.remove("an"); } };
for (const button of document.querySelectorAll("[data-ton]")) button.onclick = async () => {
  const again = playing?.button === button;
  quiet();
  if (again) return;
  sound ??= new AudioContext();
  sound.resume();
  const mine = playing = { button, source: sound.createBufferSource() };
  mine.source.stop = () => {}; // Bis er geladen ist, gibt es nichts anzuhalten.
  try {
    const buffer = await fetch(button.dataset.ton).then((answer) => answer.arrayBuffer()).then((data) => sound.decodeAudioData(data));
    if (playing !== mine) return;
    delete mine.source.stop;
    mine.source.buffer = buffer;
    mine.source.connect(sound.destination);
    mine.source.onended = () => { if (playing === mine) quiet(); };
    mine.source.start();
    button.classList.add("an");
  } catch { if (playing === mine) playing = null; }
};
// Auf der Seite zum Design wechseln die Farben, dann muss auch das kleine Logo neu gemalt werden.
addEventListener("farben", small.draw);
