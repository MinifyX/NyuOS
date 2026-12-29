// SPDX-License-Identifier: GPL-2.0-or-later
// Läuft vor dem ersten Bild, auf nyuos.de und im Wiki: Wer von außen kommt, bekommt die Seite in seiner Sprache. Deutsch, wenn der Browser
// auf Deutsch steht, sonst Englisch. Wer hier umschaltet, kommt von einer eigenen Seite und bleibt bei seiner Wahl. Gespeichert wird nichts.
// Suchmaschinen sehen jede Seite so, wie sie ist. Beide Fassungen kennen sie aus den hreflang-Angaben.
{
  const own = /^https:\/\/(\w+\.)?nyuos\.de\//.test(document.referrer) || document.referrer.startsWith(location.origin + "/");
  const wanted = /^de\b/i.test(navigator.language) ? "de" : "en";
  const other = document.querySelector(`link[rel="alternate"][hreflang="${wanted}"]`);
  if (other && document.documentElement.lang !== wanted && !own && !/bot|crawl|spider|slurp|preview|lighthouse/i.test(navigator.userAgent))
    location.replace(new URL(other.href).pathname);
}
