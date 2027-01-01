// SPDX-License-Identifier: GPL-2.0-or-later
// Runs before the first paint, on nyuos.de and in the wiki: whoever comes from outside gets the page in their language, the first one of the
// browser that we have, else English. Whoever switches here comes from one of our own pages and stays with that. Nothing is stored.
// Search engines see every page as it is. They know all versions from the hreflang entries.
{
  const own = /^https:\/\/(\w+\.)?nyuos\.de\//.test(document.referrer) || document.referrer.startsWith(location.origin + "/");
  const all = [...document.querySelectorAll('link[rel="alternate"][hreflang]')];
  // "pt" takes "pt-BR", and "zh-CN" takes "zh-Hans". Traditional Chinese is another script, so that one does not.
  const fits = (want, have) => have.toLowerCase().split("-")[0] === want.toLowerCase().split("-")[0] && !/^zh-(hant|tw|hk|mo)/i.test(want);
  const find = (want) => all.find((link) => fits(want, link.hreflang));
  const other = navigator.languages.map(find).find(Boolean) ?? find("en");
  if (other && document.documentElement.lang !== other.hreflang && !own && !/bot|crawl|spider|slurp|preview|lighthouse/i.test(navigator.userAgent))
    location.replace(new URL(other.href).pathname);
}
