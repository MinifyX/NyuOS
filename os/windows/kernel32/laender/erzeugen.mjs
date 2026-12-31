// SPDX-License-Identifier: GPL-2.0-or-later
// laender.txt: GPL-2.0-or-later AND Unicode-3.0, Copyright © 1991-2025 Unicode, Inc., siehe LICENSE-Unicode.txt
// Schreibt laender.txt: wie jedes Land Datum, Uhrzeit, Zahlen und Geld schreibt. Die Angaben stammen aus der CLDR von Unicode, node bringt sie mit.
//   node erzeugen.mjs > laender.txt
// Eine Zeile je Sprache, Felder durch Tabulatoren getrennt, Listen durch „|“. Die Reihenfolge steht unten in `line` und in src/lands.rs.
import { readFileSync } from 'node:fs'
const NAMES = `ar-SA bg-BG ca-ES zh-CN cs-CZ da-DK el-GR en-US es-ES fi-FI fr-FR he-IL hu-HU is-IS it-IT ja-JP ko-KR nl-NL nb-NO pl-PL pt-BR ro-RO ru-RU hr-HR
sk-SK sq-AL sv-SE th-TH tr-TR ur-PK id-ID uk-UA be-BY sl-SI et-EE lv-LV lt-LT fa-IR vi-VN hi-IN zh-TW de-CH en-GB es-MX fr-BE it-CH nl-BE nn-NO pt-PT zh-HK
de-AT en-AU fr-CA de-LU en-CA fr-CH de-LI en-NZ en-IE de-DE`.split(/\s+/)
// Kürzel mit drei Buchstaben: Sprache nach ISO 639-2, Land nach ISO 3166, Währung nach ISO 4217
const LANGUAGES = { ar: 'ara', bg: 'bul', ca: 'cat', zh: 'zho', cs: 'ces', da: 'dan', de: 'deu', el: 'ell', en: 'eng', es: 'spa', fi: 'fin', fr: 'fra', he: 'heb', hu: 'hun',
  is: 'isl', it: 'ita', ja: 'jpn', ko: 'kor', nl: 'nld', nb: 'nob', nn: 'nno', pl: 'pol', pt: 'por', ro: 'ron', ru: 'rus', hr: 'hrv', sk: 'slk', sq: 'sqi', sv: 'swe', th: 'tha',
  tr: 'tur', ur: 'urd', id: 'ind', uk: 'ukr', be: 'bel', sl: 'slv', et: 'est', lv: 'lav', lt: 'lit', fa: 'fas', vi: 'vie', hi: 'hin' }
const LANDS = { SA: 'SAU SAR', BG: 'BGR EUR', ES: 'ESP EUR', CN: 'CHN CNY', CZ: 'CZE CZK', DK: 'DNK DKK', GR: 'GRC EUR', US: 'USA USD', FI: 'FIN EUR', FR: 'FRA EUR', IL: 'ISR ILS',
  HU: 'HUN HUF', IS: 'ISL ISK', IT: 'ITA EUR', JP: 'JPN JPY', KR: 'KOR KRW', NL: 'NLD EUR', NO: 'NOR NOK', PL: 'POL PLN', BR: 'BRA BRL', RO: 'ROU RON', RU: 'RUS RUB', HR: 'HRV EUR',
  SK: 'SVK EUR', AL: 'ALB ALL', SE: 'SWE SEK', TH: 'THA THB', TR: 'TUR TRY', PK: 'PAK PKR', ID: 'IDN IDR', UA: 'UKR UAH', BY: 'BLR BYN', SI: 'SVN EUR', EE: 'EST EUR', LV: 'LVA EUR',
  LT: 'LTU EUR', IR: 'IRN IRR', VN: 'VNM VND', IN: 'IND INR', TW: 'TWN TWD', CH: 'CHE CHF', GB: 'GBR GBP', MX: 'MEX MXN', BE: 'BEL EUR', PT: 'PRT EUR', HK: 'HKG HKD', AT: 'AUT EUR',
  DE: 'DEU EUR', AU: 'AUS AUD', CA: 'CAN CAD', LU: 'LUX EUR', LI: 'LIE CHF', NZ: 'NZL NZD', IE: 'IRL EUR' }
// So nennt Windows die Sprachen im Namen mancher Dateien, etwa `…ENU.DLL`
const FILES = Object.fromEntries(`ar-SA ARA, be-BY BEL, bg-BG BGR, ca-ES CAT, cs-CZ CSY, da-DK DAN, de-AT DEA, de-CH DES, de-DE DEU, de-LI DEC, de-LU DEL, el-GR ELL, en-AU ENA, en-CA ENC,
  en-GB ENG, en-IE ENI, en-NZ ENZ, en-US ENU, es-ES ESN, es-MX ESM, et-EE ETI, fa-IR FAR, fi-FI FIN, fr-BE FRB, fr-CA FRC, fr-CH FRS, fr-FR FRA, he-IL HEB,
  hi-IN HIN, hr-HR HRV, hu-HU HUN, id-ID IND, is-IS ISL, it-CH ITS, it-IT ITA, ja-JP JPN, ko-KR KOR, lt-LT LTH, lv-LV LVI, nb-NO NOR, nl-BE NLB, nl-NL NLD,
  nn-NO NON, pl-PL PLK, pt-BR PTB, pt-PT PTG, ro-RO ROM, ru-RU RUS, sk-SK SKY, sl-SI SLV, sq-AL SQI, sv-SE SVE, th-TH THA, tr-TR TRK, uk-UA UKR, ur-PK URD,
  vi-VN VIT, zh-CN CHS, zh-HK ZHH, zh-TW CHT`.split(/,\s+/).map(one => one.split(' ')))
// Wo nicht in Metern gemessen wird
const INCHES = ['US']
// Hier hat die erste Woche im Jahr mindestens vier Tage davon, sonst ist es die mit dem 1. Januar. node verrät das nicht.
const FOUR = 'AT BE BG CH CZ DE DK EE ES FI FR GB GR HU IE IS IT LI LT LU NL NO PL PT RU SE SK'.split(' ')
const day = (n, options, name) => new Intl.DateTimeFormat(name, { ...options, timeZone: 'UTC' }).format(Date.UTC(2024, 0, n)) // der 1. war ein Montag
const month = (n, options, name, pick) => {
  const parts = new Intl.DateTimeFormat(name, { ...options, timeZone: 'UTC' }).formatToParts(Date.UTC(2024, n, 1))
  return parts.filter(part => pick ? part.type === pick : true).map(part => part.value).join('')
}
const quote = text => /\p{L}/u.test(text) ? text.replace(/[\p{L}.][\p{L}\p{M}. ]*[\p{L}.]|\p{L}/gu, word => `'${word}'`) : text
/** Ein Muster wie bei Windows, `dd.MM.yyyy` */
function picture(name, options) {
  const format = new Intl.DateTimeFormat(name + '-u-ca-gregory-nu-latn', { ...options, timeZone: 'UTC' })
  const has24 = !format.resolvedOptions().hour12
  let text = ''
  for (const { type, value } of format.formatToParts(Date.UTC(2003, 1, 4, 5, 6, 7))) {
    const digits = /^\d+$/.test(value)
    text += type === 'weekday' ? (options.weekday === 'short' ? 'ddd' : 'dddd')
      : type === 'day' ? (value.length > 1 ? 'dd' : 'd')
      : type === 'month' ? (digits ? (value.length > 1 ? 'MM' : 'M') : 'MMMM')
      : type === 'year' ? 'yyyy' : type === 'hour' ? (has24 ? 'H' : 'h').repeat(value.length)
      : type === 'minute' ? 'mm' : type === 'second' ? 'ss' : type === 'dayPeriod' ? 'tt' : type === 'era' ? '' : quote(value)
  }
  return text.replace(/[\u200e\u200f]/g, '').replace(/[\u202f\u00a0]/g, ' ').trim()
}
const separator = text => text.replace(/'[^']*'/g, '').match(/[^\p{L}]+/u)?.[0].trim() || ':'
function line(name) {
  const [language, land] = name.split('-'), [iso, money] = LANDS[land].split(' ')
  const latin = name + '-u-ca-gregory-nu-latn'
  const number = new Intl.NumberFormat(latin, { minimumFractionDigits: 2, useGrouping: 'always' }).formatToParts(-1234567.5)
  const cash = value => new Intl.NumberFormat(latin, { style: 'currency', currency: money, useGrouping: 'always' }).formatToParts(value)
  const part = (parts, type) => parts.find(one => one.type === type)?.value ?? ''
  // 1 steht für die Zahl, $ für das Zeichen, wie in language.rs
  const shape = parts => parts.map(({ type, value }) => type === 'currency' ? '$' : type === 'minusSign' ? '-' : type === 'integer' ? '1' : type === 'literal' ? value.replace(/[\u200e\u200f]/g, '').replace(/\s/g, ' ') : '').join('').replace(/1+/g, '1')
  const POSITIVE = ['$1', '1$', '$ 1', '1 $']
  const NEGATIVE = ['($1)', '-$1', '$-1', '$1-', '(1$)', '-1$', '1-$', '1$-', '-1 $', '-$ 1', '1 $-', '$ 1-', '$ -1', '1- $', '($ 1)', '(1 $)']
  const place = (list, parts) => { const at = list.indexOf(shape(parts)); if (at < 0) throw name + ' ' + shape(parts); return at }
  const groups = number.filter(one => one.type === 'integer').map(one => one.value.length)
  const date = picture(name, { dateStyle: 'short' }), clock = picture(name, { timeStyle: 'short' })
  const short = picture(name, { timeStyle: 'medium' })
  const half = hour => part(new Intl.DateTimeFormat(latin, { hour: 'numeric', hour12: true, timeZone: 'UTC' }).formatToParts(Date.UTC(2024, 0, 1, hour)), 'dayPeriod')
  const list = (count, make) => Array.from({ length: count }, (_, at) => make(at)).join('|')
  const of = (type, code, own) => new Intl.DisplayNames(own ? name : 'en', { type }).of(code)
  const week = new Intl.Locale(name).getWeekInfo?.() ?? new Intl.Locale(name).weekInfo
  const point = part(number, 'decimal')
  return [name, LANGUAGES[language], iso, money, part(cash(1), 'currency').replace(/[\u200e\u200f]/g, ''), point, part(number, 'group'), groups.at(-2) === 2 ? '3;2;0' : '3;0',
    part(cash(1.5), 'decimal') || point, part(cash(1234567), 'group'), new Intl.NumberFormat('en', { style: 'currency', currency: money }).resolvedOptions().maximumFractionDigits,
    place(POSITIVE, cash(1)), place(NEGATIVE, cash(-1)), point === ',' ? ';' : ',', separator(date), separator(clock.replace(/^tt\s*/, '')), date,
    picture(name, { dateStyle: 'full' }), picture(name, { year: 'numeric', month: 'long' }), picture(name, { month: 'long', day: 'numeric' }),
    clock, short, half(5), half(17), INCHES.includes(land) ? 1 : 0, week.firstDay - 1, FOUR.includes(land) ? 2 : 0,
    list(7, at => day(at + 1, { weekday: 'long' }, latin)), list(7, at => day(at + 1, { weekday: 'short' }, latin)),
    list(12, at => month(at, { month: 'long' }, latin)), list(12, at => month(at, { month: 'short' }, latin)).replace('Mär|', name === 'de-DE' ? 'Mrz|' : 'Mär|'),
    list(12, at => month(at, { month: 'long', day: 'numeric' }, latin, 'month')),
    of('language', language), of('region', land), of('language', language, true), of('region', land, true), of('currency', money), of('currency', money, true), FILES[name]].map(String).join('\t')
}
// Programme rechnen mit der Form, die sie von Windows kennen. Wo die CLDR eine andere hat, steht die gemessene in windows.txt: Name, dann Feld=Wert.
const MEASURED = new Map(readFileSync(new URL('windows.txt', import.meta.url), 'utf8').trim().split('\n').map(one => [one.slice(0, one.indexOf('\t')), one.split('\t').slice(1)]))
const fitted = name => {
  const fields = line(name).split('\t')
  for (const one of MEASURED.get(name) ?? []) fields[parseInt(one)] = one.slice(one.indexOf('=') + 1)
  return fields.join('\t')
}
console.log(NAMES.map(fitted).join('\n'))
