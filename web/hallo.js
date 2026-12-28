// SPDX-License-Identifier: GPL-2.0-or-later
// Läuft vor dem ersten Bild: Wer die Seite frisch öffnet, bekommt den Vorspann. Neu laden, zurückgehen oder von einer
// Unterseite kommen zeigt ihn nicht noch einmal. Gespeichert wird nur nach einem Ja im Dialog, siehe seite.js.
// Alte Adressen aus der Zeit, als alles auf einer Seite stand
const moved = { "#stand": "/was-laeuft/", "#weg": "/was-laeuft/#weg", "#laden": "/downloads/", "#fragen": "/fragen/" }[location.hash];
if (moved) location.replace(moved);
try {
  // Eine frühere Fassung hat ungefragt eine 1 gespeichert. Das war keine Einwilligung und kommt weg.
  if (localStorage.getItem("begruesst") === "1") localStorage.removeItem("begruesst");
  if (localStorage.getItem("begruesst") === "ja") document.documentElement.dataset.merken = "ja";
} catch { /* Der Browser erlaubt keinen Speicher. */ }
if (performance.getEntriesByType("navigation")[0]?.type === "navigate" && !document.referrer.startsWith(location.origin + "/")
  && !document.documentElement.dataset.merken && !location.hash && !matchMedia("(prefers-reduced-motion: reduce)").matches)
  document.documentElement.classList.add("neu");
