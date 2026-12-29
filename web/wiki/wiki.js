// SPDX-License-Identifier: GPL-2.0-or-later
const german = document.documentElement.lang === "de";

// Menü auf kleinen Bildschirmen
const more = document.querySelector(".mehr"), field = document.querySelector(".suche input"), list = document.querySelector("#treffer");
const menu = (open) => more.setAttribute("aria-expanded", document.body.classList.toggle("offen", open));
more.onclick = () => menu();

// Die Leiste links springt zur offenen Seite, falls die weiter unten steht.
const side = document.querySelector("#seiten"), open = side.querySelector("[aria-current]");
if (open && side.clientHeight && open.offsetTop + open.offsetHeight > side.clientHeight - 40) side.scrollTop = open.offsetTop - side.clientHeight / 2;

// „Auf dieser Seite“ zeigt, wo man gerade liest.
const places = [...document.querySelectorAll(".hierauf a")].map((link) => [link, document.getElementById(decodeURIComponent(link.hash.slice(1)))]);
const where = () => {
  const end = innerHeight + scrollY >= document.documentElement.scrollHeight - 2;
  const now = end ? places.at(-1) : places.findLast(([, head]) => head.getBoundingClientRect().top < 140);
  for (const place of places) place[0].classList.toggle("da", place === now);
};
if (places.length) addEventListener("scroll", where, { passive: true }), where();

// Suche. Die Liste kommt erst, wenn jemand das Feld benutzt. Gesucht wird nur hier im Browser.
let pages = null, chosen = -1;
const simple = (text) => text.toLowerCase().replaceAll("ä", "ae").replaceAll("ö", "oe").replaceAll("ü", "ue").replaceAll("ß", "ss");
const load = () => pages ??= fetch(field.dataset.liste).then((answer) => answer.ok ? answer.json() : Promise.reject()).then((all) => all.map(([to, page, part, text]) => ({ to, page, part, text, head: simple(`${page} ${part}`), all: simple(`${page} ${part} ${text}`) }))).catch(() => (pages = null));
field.onfocus = load;
const close = () => { list.hidden = true; chosen = -1; field.setAttribute("aria-expanded", false); field.removeAttribute("aria-activedescendant"); };
// Ein Stück Text um das erste gefundene Wort, die Wörter darin hervorgehoben
const excerpt = (text, words) => {
  const parts = words.map((word) => word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&").replace(/ae|ä/g, "(?:ä|ae)").replace(/oe|ö/g, "(?:ö|oe)").replace(/ue|ü/g, "(?:ü|ue)").replace(/ss|ß/g, "(?:ß|ss)"));
  const find = new RegExp(`(${parts.join("|")})`, "gi"), first = Math.max(0, text.search(find)), from = first < 50 ? 0 : text.lastIndexOf(" ", first - 40) + 1;
  const small = document.createElement("small");
  small.append(from ? "… " : "", ...text.slice(from, from + 130).split(find).map((bit, i) => i % 2 ? Object.assign(document.createElement("mark"), { textContent: bit }) : bit), text.length > from + 130 ? " …" : "");
  return small;
};
const search = async () => {
  const typed = field.value.trim(), words = simple(typed).split(/\s+/).filter(Boolean);
  if (!words.length) return close();
  const all = await load();
  if (field.value.trim() !== typed) return;
  const found = (all ?? []).filter((one) => words.every((word) => one.all.includes(word)))
    .map((one) => [words.filter((word) => one.head.includes(word)).length * 2 + (one.part ? 0 : 1), one]).sort((a, b) => b[0] - a[0]).slice(0, 12);
  chosen = -1;
  field.removeAttribute("aria-activedescendant");
  list.replaceChildren(...found.map(([, one], i) => {
    const item = Object.assign(document.createElement("li"), { id: `treffer-${i}`, role: "option" }), link = Object.assign(document.createElement("a"), { href: one.to, tabIndex: -1 });
    link.append(Object.assign(document.createElement("b"), { textContent: one.part ? `${one.page}: ${one.part}` : one.page }), one.text ? excerpt(one.text, words) : "");
    link.onclick = () => { close(); field.blur(); };
    item.append(link);
    return item;
  }));
  if (!found.length) list.append(Object.assign(document.createElement("li"), { className: "leer", textContent: all ? german ? `Nichts gefunden zu „${typed}“` : `Nothing found for "${typed}"` : german ? "Die Suche lädt gerade nicht. Versuch es gleich noch einmal." : "Search is not loading right now. Please try again in a moment." }));
  list.hidden = false;
  field.setAttribute("aria-expanded", true);
};
field.oninput = search;
field.onkeydown = (e) => {
  const items = [...list.querySelectorAll("[role=option]")];
  if (e.key === "Escape") { if (list.hidden) field.blur(); else close(); }
  else if (e.key === "Enter" && items.length && !list.hidden) items[Math.max(chosen, 0)].firstChild.click();
  else if ((e.key === "ArrowDown" || e.key === "ArrowUp") && items.length) {
    e.preventDefault();
    chosen = (chosen + (e.key === "ArrowDown" ? 1 : chosen < 0 ? 0 : -1) + items.length) % items.length;
    items.forEach((item, i) => item.setAttribute("aria-selected", i === chosen));
    items[chosen].scrollIntoView({ block: "nearest" });
    field.setAttribute("aria-activedescendant", items[chosen].id);
  }
};
addEventListener("pointerdown", (e) => { if (!e.target.closest(".suche")) close(); });
addEventListener("keydown", (e) => {
  if (e.key === "/" && !e.ctrlKey && !e.altKey && !e.metaKey && !e.target.closest("input, textarea")) { e.preventDefault(); field.focus(); }
  if (e.key === "Escape" && document.body.classList.contains("offen")) { menu(false); more.focus(); }
});
