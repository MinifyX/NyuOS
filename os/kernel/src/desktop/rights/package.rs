// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Karte, bevor ein Paket installiert wird: was es ist, wer dafür bürgt und was es dann darf
use super::*;

/// Seitlich vom Rand der Karte bis zum Rahmen, und vom Rahmen bis zum Text
const SIDE: i32 = 24;
const INSIDE: i32 = 13;
const LOGO: i32 = 48;
/// Zeichen vor einem Recht, und wo danach der Text beginnt
const SIGN: i32 = 20;
const TEXT: i32 = INSIDE + SIGN + 13;

pub struct Package {
    /// Fassung und Größe
    pub about: String,
    /// Kantenlänge und Punkte. Ohne Bild steht dort das Zeichen für ein Programm.
    pub picture: Option<(i32, Vec<Color>)>,
    pub rights: Vec<Right>,
}
/// Etwas, das es dann darf
pub struct Right {
    pub sign: &'static [Stroke],
    pub title: Cow<'static, str>,
    pub about: Cow<'static, str>,
}
impl Right {
    fn lines(&self) -> Vec<&str> {
        wrap_small(&self.about, WIDTH - 2 * SIDE - TEXT - INSIDE)
    }
    fn height(&self) -> i32 {
        20 + LINE + HINT_LINE * self.lines().len() as i32
    }
}

impl Desktop {
    /// `word` ist die Oberkante von „Das darf es dann“.
    pub(super) fn package_places<'a>(&self, card: &'a Card, package: &'a Package) -> Places<'a> {
        let (left, inner) = ((self.bounds.right - WIDTH) / 2, WIDTH - 2 * SIDE);
        let table = 22 + LOGO + 16;
        let rows: Vec<_> = card.rows.iter().enumerate().map(|(at, (label, text))| (table + CHOICE_ROW * at as i32, *label, alloc::vec![&**text])).collect();
        let frame = Rect::sized(left + SIDE, table, inner, CHOICE_ROW * rows.len() as i32);
        let word = frame.bottom + 16;
        let mut y = word + LINE + 9 + package.rights.iter().map(Right::height).sum::<i32>();
        let hint = (!card.hint.is_empty()).then(|| (y + 14, wrap_small(card.hint, inner - 4)));
        if let Some((top, lines)) = &hint {
            y = top + HINT_LINE * lines.len() as i32;
        }
        y += 16;
        let (mut parts, mut right) = (Vec::new(), left + WIDTH - SIDE);
        let [no, yes] = card.buttons.unwrap_or_default();
        for (part, text) in [(Part::Yes, yes), (Part::No, no)] {
            let width = NORMAL.width(text, TEXT_SIZE) + 30;
            parts.push((part, Rect::sized(right - width, y, width, BUTTON)));
            right -= width + 10;
        }
        y += BUTTON + 22;
        let top = ((self.bounds.bottom - y) / 2).max(0);
        parts.iter_mut().for_each(|part| part.1 = part.1.moved(0, top));
        Places { area: Rect::sized(left, top, WIDTH, y), question: top + 22, title: Vec::new(), about: Vec::new(), frame: Some(frame.moved(0, top)),
            rows: rows.into_iter().map(|row| (row.0 + top, row.1, row.2)).collect(), person: None, word: Some(word + top), hint: hint.map(|(y, lines)| (y + top, lines)), parts }
    }
}
/// Deckt ein Bild mit durchsichtigen Stellen darüber.
fn picture_into(canvas: &mut Canvas, area: &Rect, side: i32, pixels: &[Color]) {
    let real = canvas.scale().rect(area);
    let wide = real.width().max(real.height());
    let pixels = grafik::icon::scaled(side, side, pixels, wide);
    canvas.real().rows(&real, |y, first, row| {
        let own = &pixels[((y - real.top) * wide + first - real.left) as usize..];
        row.iter_mut().zip(own).for_each(|(under, &over)| *under = mix(*under, over & 0xff_ffff, over >> 24));
    });
}
pub(super) fn into(canvas: &mut Canvas, cache: &mut TextCache, ask: &Ask, package: &Package, places: &Places, accent: Color) {
    let (left, right) = (places.area.left + SIDE, places.area.right - SIDE);
    let logo = Rect::sized(left, places.question, LOGO, LOGO);
    match &package.picture {
        Some((side, pixels)) => picture_into(canvas, &logo, *side, pixels),
        None => {
            canvas.rounded(&logo, 12, ELEVATED);
            sign::drawn(canvas, WINDOW, logo.left + 10, logo.top + 10, 28, MUTED, 16);
        }
    }
    let text = logo.right + 14;
    // Der Name kommt aus dem Paket. Er darf die Frage nicht aus der Karte schieben und nicht anders aussehen, als er ist.
    let (question, width) = (" installieren?", |text: &str| BOLD.width(text, 18));
    let title = notice::shorten(&notice::plain(&ask.card.name), right - text - width(question), width) + question;
    canvas.text(cache, &BOLD, 18, text, logo.top + 2, &title, INK);
    canvas.text(cache, &NORMAL, TEXT_SIZE, text, logo.top + 26, &package.about, MUTED);
    if let Some(frame) = &places.frame {
        canvas.field(frame, 10, BORDER, SURFACE);
    }
    for (at, (top, label, lines)) in places.rows.iter().enumerate() {
        if at > 0 {
            canvas.fill(&Rect::new(left + INSIDE, *top, right - INSIDE, top + 1), HAIRLINE);
        }
        let y = top + (CHOICE_ROW - NORMAL.line(TEXT_SIZE)) / 2;
        let end = canvas.text(cache, &NORMAL, TEXT_SIZE, left + INSIDE, y, label, INK);
        let value = notice::shorten(&notice::plain(lines.first().copied().unwrap_or("")), right - INSIDE - end - 20, |text| NORMAL.width(text, TEXT_SIZE));
        canvas.text(cache, &NORMAL, TEXT_SIZE, right - INSIDE - NORMAL.width(&value, TEXT_SIZE), y, &value, MUTED);
    }
    if let Some(top) = places.word {
        canvas.text(cache, &BOLD, TEXT_SIZE, left + 2, top, "Das darf es dann", INK);
        let mut y = top + LINE + 9;
        canvas.field(&Rect::new(left, y, right, y + package.rights.iter().map(Right::height).sum::<i32>()), 10, BORDER, SURFACE);
        for (at, one) in package.rights.iter().enumerate() {
            let height = one.height();
            if at > 0 {
                canvas.fill(&Rect::new(left + INSIDE, y, right - INSIDE, y + 1), HAIRLINE);
            }
            sign::drawn(canvas, one.sign, left + INSIDE, y + (height - SIGN) / 2, SIGN, MUTED, 16);
            canvas.text(cache, &NORMAL, TEXT_SIZE, left + TEXT, y + 10, &one.title, INK);
            for (i, line) in one.lines().iter().enumerate() {
                canvas.text(cache, &NORMAL, SMALL, left + TEXT, y + 10 + LINE + HINT_LINE * i as i32, line, MUTED);
            }
            y += height;
        }
    }
    if let Some((top, lines)) = &places.hint {
        for (i, line) in lines.iter().enumerate() {
            canvas.text(cache, &NORMAL, SMALL, left + 2, top + HINT_LINE * i as i32, line, MUTED);
        }
    }
    let [no, yes] = ask.buttons();
    for (part, place) in &places.parts {
        let main = *part == Part::Yes;
        button_into(canvas, cache, place, if main { yes } else { no }, (main, true, ask.focus == *part, ask.under == *part), accent);
    }
}
