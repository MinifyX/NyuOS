// SPDX-License-Identifier: GPL-2.0-or-later
// Seite zum Design: rechnet die Farben wie NyuOS selbst (grafik/src/shade.rs und tint.rs) und lässt alles ausprobieren.
import { ring } from "./ring.js";
import { regler } from "./regler.js";

const $ = (what) => document.querySelector(what), all = (what) => [...document.querySelectorAll(what)];
const page = document.documentElement, german = page.lang === "de", { farben, weitere } = JSON.parse($("#werte").textContent);
const say = (de, en) => (german ? de : en);
const parts = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)), hex = (color) => "#" + color.map((v) => Math.round(v).toString(16).padStart(2, "0")).join("");
const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
// 0 hell bis 200 Nacht. Flächen werden gleichmäßig dunkler, nur die Schrift wechselt zwischen 100 und 101.
const shaded = ([light, dim, dark, night], shade) => shade <= 100 ? mix(parts(light), parts(dim), shade / 100) : mix(parts(dark), parts(night), (shade - 101) / 99);
const bright = (color) => color.map((v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
const contrast = (a, b) => { const [low, high] = [bright(a), bright(b)].sort((x, y) => x - y); return (high + 0.05) / (low + 0.05); };
// So dunkel, dass weiße Schrift darauf zu lesen ist
const readable = (color) => { for (let i = 0; i <= 64; i++) { const now = mix(color, [0, 0, 0], i / 64); if (bright(now) <= 0.183) return now; } return [0, 0, 0]; };

let shade = 0, tint = null, tones = {};
const calm = $("#ruhe"), redraw = [];
const quiet = () => calm.checked;

const list = $("#toene");
for (const [name, , use] of farben) {
  const one = document.createElement("button");
  one.type = "button";
  one.innerHTML = `<i style="background:var(--${name})"></i><b>${name}<code></code></b><small>${use}</small>`;
  one.onclick = async () => {
    const code = one.querySelector("code"), value = hex(tones[name]);
    try { await navigator.clipboard.writeText(value); } catch { return; }
    code.textContent = say("kopiert", "copied");
    setTimeout(() => { code.textContent = hex(tones[name]); }, 1200);
  };
  list.append(one);
}
const PAIRS = [["ink", "surface", 4.5, "Text", "Text"], ["muted", "canvas", 4.5, "Text zweiter Ordnung", "Secondary text"], ["on-accent", "accent", 4.5, "Gefüllter Knopf", "Filled button"],
  ["danger", "surface", 4.5, "Fehler", "Error"], ["caution", "caution-back", 4.5, "Hinweis", "Notice"], ["control", "surface", 3, "Rand von Eingaben", "Edge of inputs"]];
const boxes = PAIRS.map(([ink, back, , de, en]) => {
  const box = document.createElement("div");
  box.style.cssText = `background:var(--${back});color:var(--${ink})`;
  box.innerHTML = `<b></b><span>${say(de, en)}</span>`;
  $("#kontrast").append(box);
  return box;
});

function paint(soft) {
  tones = Object.fromEntries([...farben, ...weitere].map(([name, steps]) => [name, shaded(steps, shade)]));
  if (tint) [tones.accent, tones["on-accent"]] = [mix(readable(parts(tint)), [0, 0, 0], (shade <= 100 ? shade / 100 : (200 - shade) / 99) * 0.47), [255, 255, 255]];
  page.classList.toggle("weich", soft && !quiet());
  page.classList.toggle("dunkel", shade > 100);
  for (const [name, color] of Object.entries(tones)) page.style.setProperty(`--${name}`, hex(color));
  // So viel bleibt vom Hintergrundbild übrig, mit etwas mehr Blau.
  const night = shade <= 100 ? mix([255, 255, 255], [149, 151, 177], shade / 100) : mix([149, 151, 177], [46, 50, 80], (shade - 100) / 100);
  page.style.setProperty("--nacht", hex(night));
  all("#toene button").forEach((one, i) => { one.querySelector("code").textContent = hex(tones[farben[i][0]]); });
  PAIRS.forEach(([ink, back, least], i) => {
    const value = contrast(tones[ink], tones[back]);
    boxes[i].firstChild.textContent = `${(Math.floor(value * 10) / 10).toLocaleString(page.lang)} : 1 ${value >= least ? "✓" : "✗"}`;
    boxes[i].title = say(`Nötig: ${least.toLocaleString("de")} : 1`, `Required: ${least} : 1`);
  });
  for (const draw of redraw) draw();
}
// Farben sollen weich wechseln, dafür muss der Browser wissen, dass es welche sind.
for (const [name, steps] of [...farben, ...weitere, ["nacht", ["#ffffff"]]]) try { CSS.registerProperty({ name: `--${name}`, syntax: "<color>", inherits: true, initialValue: steps[0] }); } catch { /* Dann wechseln sie sofort. */ }

// Auswahlreihen, auch mit den Pfeiltasten
function choices(row, chosen) {
  const buttons = [...row.querySelectorAll("[role=radio]")];
  const pick = (one) => { buttons.forEach((other) => { other.setAttribute("aria-checked", other === one); other.tabIndex = other === one ? 0 : -1; }); if (one) chosen?.(one); else buttons[0].tabIndex = 0; };
  buttons.forEach((one, i) => {
    one.tabIndex = one.getAttribute("aria-checked") === "true" ? 0 : -1;
    one.onclick = () => pick(one);
    one.onkeydown = (e) => {
      const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
      if (!step) return;
      e.preventDefault();
      const next = buttons[(i + step + buttons.length) % buttons.length];
      next.focus(), pick(next);
    };
  });
  return (test) => pick(buttons.find(test));
}
const TINTS = [["#5f5d66", "Graphit", "Graphite"], ["#e8628f", "Rosa", "Pink"], ["#d9534f", "Rot", "Red"], ["#e58a2b", "Orange", "Orange"], ["#1f9d76", "Grün", "Green"], ["#2f8fe0", "Blau", "Blue"], ["#8a5ce6", "Lila", "Purple"]];
$("#akzente").innerHTML = TINTS.map(([color, de, en], i) => `<button type="button" role="radio" aria-checked="${!i}" aria-label="${say(de, en)}" title="${say(de, en)}" style="--c:${color}"></button>`).join("");
choices($("#akzente"), (one) => { const at = [...one.parentElement.children].indexOf(one); tint = at ? TINTS[at][0] : null; paint(true); });
const step = choices($("#stufen"), (one) => { shade = +one.dataset.stufe; paint(true); });
all("#bausteine .wahlreihe").forEach((row) => choices(row));

// Ein Tag: hell ab 7, von 16 bis 22 Uhr gleichmäßig dunkler, die vier Stunden vor 7 wird es ebenso wieder hell.
const at = (minute) => {
  const now = (minute + 1440 - 420) % 1440, left = 1440 - now;
  if (now < 540) return 0;
  if (now < 780) return Math.floor((now - 540) * 140 / 240);
  if (now < 900) return 140 + Math.floor((now - 780) / 2);
  return left >= 240 ? 200 : Math.ceil(left * 200 / 240);
};
const strip = $(".streifen canvas"), day = $("#tag");
strip.width = 288, strip.height = 1;
const steps = farben.find(([name]) => name === "surface")[1], pen = strip.getContext("2d");
for (let x = 0; x < 288; x++) {
  pen.fillStyle = hex(shaded(steps, at(x * 5)));
  pen.fillRect(x, 0, 1, 1);
}
const clock = (minute) => [minute / 60 | 0, minute % 60].map((v) => String(v).padStart(2, "0")).join(":");
day.setAttribute("aria-valuetext", clock(+day.value));
day.oninput = () => {
  const time = clock(+day.value), was = shade;
  $("#uhrzeit").textContent = time;
  day.setAttribute("aria-valuetext", time);
  shade = at(+day.value);
  step(() => false);
  paint(was > 100 !== shade > 100);
};

// Wo man gerade liest
const links = all(".inhalt a"), sections = all("section");
let here = null;
const look = () => {
  const end = innerHeight + scrollY > document.body.scrollHeight - 40;
  const now = end ? sections.at(-1) : sections.findLast((part) => part.getBoundingClientRect().top < innerHeight * 0.4);
  if (now === here) return;
  here = now;
  for (const link of links) {
    const on = !!now && link.hash === `#${now.id}`;
    if (on) link.setAttribute("aria-current", "true"); else link.removeAttribute("aria-current");
    const row = link.parentElement;
    if (on && row.scrollWidth > row.clientWidth) row.scrollTo({ left: link.offsetLeft - 20, behavior: quiet() ? "auto" : "smooth" });
  }
};
addEventListener("scroll", look, { passive: true });
look();

const big = $("#ring"), logo = ring(big.firstChild, { pad: 0.45, ink: () => hex(tones.ink ?? [27, 26, 31]) });
big.onpointerdown = (e) => { if (e.button === 0) logo.down("inner", "outer"); };
big.onpointerleave = big.onpointercancel = () => logo.up(false);
big.onclick = (e) => { if (!e.detail) logo.down("inner", "outer"); logo.up(true); };
// Der kleine in der Leiste gehört seite.js. Seine Farbe wandert mit, also malt er bis zum Ende des Wechsels.
let after;
redraw.push(logo.draw, () => { dispatchEvent(new Event("farben")); clearTimeout(after); after = setTimeout(() => dispatchEvent(new Event("farben")), 460); });

const tabs = all("#demo [role=tab]");
tabs.forEach((tab, i) => {
  tab.tabIndex = i === 1 ? 0 : -1;
  tab.onclick = () => tabs.forEach((other) => {
    other.setAttribute("aria-selected", other === tab);
    other.tabIndex = other === tab ? 0 : -1;
    $(`#${other.getAttribute("aria-controls")}`).hidden = other !== tab;
  });
  tab.onkeydown = (e) => {
    const way = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!way) return;
    e.preventDefault();
    const next = tabs[(i + way + tabs.length) % tabs.length];
    next.focus(), next.click();
  };
});
for (const slider of all(".regler canvas")) { const draw = regler(slider, quiet, () => shade > 100); redraw.push(draw); }

// Der Stand kommt in Sprüngen, der Balken holt ihn weich ein und zeigt nie mehr.
const fill = $(".balken i"), percent = $("#prozent"), stage = $("#schritt"), stages = stage.dataset.schritte.split("|");
let done = 0, shown = 0, before = 0, next = 0, runs = false;
const load = (time) => {
  const dt = Math.max(0, Math.min(0.05, (time - before) / 1000));
  before = time;
  if (time > next && done < 100) {
    // Wie im System: Laden bis 60, Installieren mit Erwartetem bis 94, fertig erst am Ende
    const more = done + 6 + Math.random() * 14;
    [done, next] = [done < 60 ? Math.min(60, more) : done < 94 ? Math.min(94, more) : 100, time + 250 + Math.random() * 600];
  }
  shown = quiet() ? done : shown + (done - shown) * (1 - Math.exp(-dt * 3.2));
  if (done === 100 && shown > 99.8) shown = 100;
  fill.style.translate = `${shown - 100}%`;
  percent.textContent = `${Math.floor(shown)} %`;
  fill.parentElement.setAttribute("aria-valuenow", Math.floor(shown));
  stage.textContent = stages[shown === 100 ? 2 : done < 60 || shown < 59 ? 0 : 1];
  runs = shown < 100;
  if (runs) requestAnimationFrame(load);
};
const begin = () => { [done, shown, next, before] = [0, 0, 0, performance.now()]; if (!runs) runs = true, requestAnimationFrame(load); };
$("#laden").onclick = begin;
const tracks = $("#bahnen"), run = () => tracks.classList.toggle("hin");
tracks.querySelector("button").onclick = run;
// Beides läuft einmal, sobald man es sieht.
const seen = new IntersectionObserver((found) => { for (const one of found) if (one.isIntersecting) { seen.unobserve(one.target); one.target === tracks ? run() : begin(); } }, { threshold: 0.6 });
seen.observe(tracks), seen.observe($(".balken").parentElement);

// Alle Klänge: einzeln, mit den Pfeilen weiter oder alle nacheinander
const pieces = all("[data-klang]"), player = $(".spieler"), [prior, later, whole] = player.children;
let piece = -1, chain = 0, wait, speaker, source;
const chained = (on) => { chain = on; whole.textContent = on ? whole.dataset.an : whole.dataset.aus; };
const hush = () => { clearTimeout(wait); if (source) source.onended = null, source.disconnect(), source = null; };
const hear = async (i) => {
  hush();
  $("[data-ton].an")?.click();
  pieces[piece]?.removeAttribute("aria-current");
  piece = (i + pieces.length) % pieces.length;
  const one = pieces[piece];
  one.setAttribute("aria-current", "true");
  one.scrollIntoView({ block: "nearest", behavior: quiet() ? "auto" : "smooth" });
  player.querySelector("output").textContent = `${one.textContent}, ${piece + 1} ${say("von", "of")} ${pieces.length}`;
  speaker ??= new AudioContext();
  speaker.resume();
  const mine = source = speaker.createBufferSource();
  try {
    const data = await fetch(one.dataset.klang).then((answer) => answer.arrayBuffer()).then((bytes) => speaker.decodeAudioData(bytes));
    if (source !== mine) return;
    mine.buffer = data;
    mine.connect(speaker.destination);
    mine.onended = () => { if (chain) piece + 1 < pieces.length ? wait = setTimeout(() => hear(piece + 1), 500) : chained(false); };
    // Alarms and ring tones go round, but only once when everything plays in a row.
    const round = +one.dataset.runde;
    if (round && !chain) Object.assign(mine, { loop: true, loopStart: round / 2, loopEnd: round * 1.5 });
    if (round && chain) mine.start(0, 0, round); else mine.start();
  } catch { if (source === mine) chained(false); }
};
pieces.forEach((one, i) => {
  one.onclick = () => { chained(false); hear(i); };
  one.onkeydown = (e) => {
    const way = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!way) return;
    e.preventDefault();
    chained(false), hear(i + way), pieces[piece].focus({ preventScroll: true });
  };
});
prior.onclick = () => hear(piece < 0 ? -1 : piece - 1);
later.onclick = () => hear(piece + 1);
whole.onclick = () => {
  if (chain) { hush(), chained(false); return; }
  chained(true), hear(piece + 1);
};
for (const one of all("[data-ton]")) one.addEventListener("click", (e) => { if (e.isTrusted) hush(), chained(false); });
$(".klaenge").ontoggle = (e) => { if (!e.target.open) hush(), chained(false); };

const time = $("#uhr"), tell = () => { time.textContent = new Date().toLocaleTimeString("de"); };
tell(), setInterval(tell, 1000);
calm.checked = matchMedia("(prefers-reduced-motion: reduce)").matches;
calm.onchange = () => page.classList.toggle("ruhe", calm.checked);
calm.onchange();
paint(false);

// Fertige Aufteilungen: Das Fenster gleitet auf das gewählte Feld.
const places = all("[data-platz]");
for (const place of places) {
  place.onclick = () => {
    const window = $(".flaeche i").style;
    [window.left, window.top, window.width, window.height] = place.dataset.platz.split(" ").map((part) => part + "%");
    for (const other of places) other.setAttribute("aria-pressed", other === place);
  };
}
