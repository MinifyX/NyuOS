# SPDX-License-Identifier: GPL-2.0-or-later
"""More languages for nyuos.de. Each page is made from the English one and a table of texts in web/texte/LANGUAGE.txt.

    python web/sprachen.py            lists what is missing or no longer used in every language
    python web/sprachen.py --new fr   prints the missing texts of one language, ready to fill in

A table is pairs of lines, English first, with an empty line in between. Tags inside a text are only numbered: <1>like this</1>, or <2/> for
one without content. Links, pictures and everything else come from the English page, so a translation can never break them."""
import html, re, sys
from pathlib import Path

WEB = Path(__file__).parent
# Folder, what the browser calls it, what people call it, for Facebook and the like
LANGUAGES = {"fr": ("fr", "Français", "fr_FR"), "es": ("es", "Español", "es_ES"), "pt-br": ("pt-BR", "Português", "pt_BR"), "ja": ("ja", "日本語", "ja_JP"), "zh": ("zh-Hans", "简体中文", "zh_CN")}
# These belong to the words around them.
INLINE = {"a", "b", "i", "em", "strong", "code", "span", "br", "small", "kbd"}
EMPTY = {"br", "img", "meta", "link", "input", "hr", "source"}
TOKEN = re.compile(r"<!--.*?-->|<script\b.*?</script>|<style\b.*?</style>|<svg\b.*?</svg>|<canvas\b.*?</canvas>|<[^>]+>|[^<]+", re.S)
ATTRIBUTE = re.compile(r'(?<= )((?:alt|aria-label|data-text|title|placeholder)=")([^"]+)(")')
ABOUT = re.compile(r'(<meta name="description" content=")([^"]+)(")')


def name(tag):
    found = re.match(r"</?([\w-]+)", tag)
    return found[1].lower() if found else ""


def is_tag(one):
    return one[0] == "<"


def is_alone(one):
    """Has no end of its own: pictures, signs, comments, line breaks"""
    return one.startswith(("<svg", "<canvas", "<!", "<script", "<style")) or name(one) in EMPTY


def translate(page, find):
    """`find(text)` gives each text in the other language."""
    parts = TOKEN.findall(page)
    # Where each tag ends, and which inline tags hold only words
    ends, inline, open_ones = {}, set(), []
    for at, one in enumerate(parts):
        if not is_tag(one):
            continue
        if is_alone(one):
            if name(one) == "br" or one.startswith("<svg"):
                inline.add(at)
            else:
                open_ones = [(start, False) for start, _ in open_ones]
        elif one.startswith("</"):
            start, plain = open_ones.pop()
            assert name(parts[start]) == name(one), f"{parts[start]} ends with {one}"
            ends[start] = at
            if plain and name(one) in INLINE:
                inline |= {start, at}
            else:
                open_ones = [(start, False) for start, _ in open_ones]
        else:
            open_ones.append((at, True))
    out = list(parts)

    def work(first, last):
        """Words and inline tags from `first` to before `last`"""
        while first < last and not parts[first].strip():
            first += 1
        while first < last and not parts[last - 1].strip():
            last -= 1
        # Side by side without words in between, such as links in a row: each one is a text of its own.
        pieces, at, words = [], first, False
        while at < last:
            if is_tag(parts[at]):
                end = ends.get(at, at)
                pieces.append((at, end))
                at = end + 1
            else:
                words |= bool(parts[at].replace("&nbsp;", "").strip())
                at += 1
        if not words:
            for start, end in pieces:
                if end > start:
                    work(start + 1, end)
            return
        # A sign in front of the words or behind them is not part of them.
        while first < last and is_tag(parts[first]) and not any(one.strip() for one in parts[first:ends.get(first, first) + 1] if not is_tag(one)):
            first = ends.get(first, first) + 1
        starts = {end: start for start, end in ends.items()}
        while first < last and is_tag(parts[last - 1]) and not any(one.strip() for one in parts[starts.get(last - 1, last - 1):last] if not is_tag(one)):
            last = starts.get(last - 1, last - 1)
        tags, text, numbers = [], "", {}
        for at in range(first, last):
            one = parts[at]
            if not is_tag(one):
                text += one
            elif one.startswith("</"):
                text += f"</{numbers[at]}>"
            else:
                tags.append(one)
                alone = at not in ends
                text += f"<{len(tags)}{'/' * alone}>"
                if not alone:
                    numbers[ends[at]] = len(tags)
            out[at] = ""
        before, text, after = re.fullmatch(r"(\s*)(.*?)(\s*)", text, re.S).groups()
        text = re.sub(r"\s+", " ", text)
        new = find(text)
        assert sorted(re.findall(r"</?\d+/?>", new)) == sorted(re.findall(r"</?\d+/?>", text)), f"Tags do not match: {new}"
        new = re.sub(r"<(\d+)/?>", lambda at: tags[int(at[1]) - 1], new)
        out[first] = before + re.sub(r"</(\d+)>", lambda at: f"</{name(tags[int(at[1]) - 1])}>", new) + after

    start = None
    for at in range(len(parts) + 1):
        if at < len(parts) and (not is_tag(parts[at]) or at in inline):
            start = at if start is None else start
        elif start is not None:
            work(start, at)
            start = None
    page = "".join(out)
    for which in (ATTRIBUTE, ABOUT):
        page = which.sub(lambda at: at[1] + find(at[2]) + at[3], page)
    return page


def table(language):
    file = WEB / f"texte/{language}.txt"
    parts = [part.split("\n") for part in re.split(r"\n\s*\n", file.read_text("utf-8").strip())] if file.exists() else []
    parts = [part for part in parts if not part[0].startswith("#")]
    wrong = [part for part in parts if len(part) != 2]
    assert not wrong, f"{file.name}: not two lines: {wrong[0]}"
    return dict(parts)


# Called the same everywhere
NAMES = {"Spark", "Firefox", "Notepad++", "7-Zip", "PuTTY", "VS Code", "VLC", "Git Bash", "MacBook", "Ultrawide", "Super-Ultrawide", "Admin Center", "Wiki", "Design", "NyuOS", "Instagram", "GitHub", "ideas@nyuos.de", "security@nyuos.de", "nyuos@nyuos.de"}


# No words: numbers, names, signs
def is_same(text):
    return text in NAMES or re.fullmatch(r"4K, JPG|ZIP, (GitHub|[\d.]+ [KM]B)", text) or not re.search(r"[A-Za-z]{2}", re.sub(r"</?\d+/?>|&\w+;", "", text))


class Texts:
    """Finds the texts of one language. Anything missing stays English and is remembered."""
    def __init__(self, language):
        self.table, self.missing, self.used = table(language), {}, set()

    def __call__(self, text):
        if is_same(text):
            return text
        # Every sound has a button that says what it downloads.
        if text.endswith(" download") and text[0] != "…":
            return self("… download").replace("…", self(text[:-9]))
        if text not in self.table:
            self.missing[text] = None
            return text
        self.used.add(text)
        return self.table[text]


if __name__ == "__main__":
    import hochladen
    for language in LANGUAGES:
        pages, texts = hochladen.foreign(language)
        for path, page in pages.items():
            hochladen.frame(path, page)
        if sys.argv[1:] == ["--new", language]:
            sys.stdout.reconfigure(encoding="utf-8")
            print("\n\n".join(texts.missing))
        elif len(sys.argv) == 1:
            print(f"{language}: {len(texts.missing)} missing, {len(set(texts.table) - texts.used)} no longer used")
