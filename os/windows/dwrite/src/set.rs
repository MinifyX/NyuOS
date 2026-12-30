// SPDX-License-Identifier: GPL-2.0-or-later
//! Setzt einen Absatz: Text in Stücke einer Schrift zerlegen, daraus Gruppen und Zeilen machen und beides ausmessen
use crate::{analysis::{breakpoints, scripts_of, snapped}, face::Face, fallback::choose, fonts::{Choice, Collection}, format::*, shape::{self, Rules}};
use alloc::vec::Vec;
use com::object::{Held, Ref};
use schriftsatz::bidi;
use truetype::{layout::Feature, Metrics};

/// Wie ein Stück Text aussieht
#[derive(Clone)]
pub struct Style {
    pub fonts: Ref<Collection>,
    pub family: Vec<u16>,
    pub language: Vec<u16>,
    pub weight: u32,
    pub style: u32,
    pub stretch: u32,
    pub size: f32,
    pub under: bool,
    pub strike: bool,
    pub effect: Option<Held>,
    pub inline: Option<Held>,
    pub features: Option<Ref<Typography>>,
    /// Gilt nur für die alte Tabelle `kern`. Unterschnitten nach `GPOS` wird immer.
    pub kerning: bool,
    /// Vor und nach jedem Zeichen, und so breit ist es mindestens
    pub spacing: [f32; 3],
}
impl Style {
    /// Dieselbe Schrift in derselben Größe und Sprache. Striche, Farbe und Abstand ändern an der Form nichts.
    fn looks_like(&self, other: &Style) -> bool {
        self.inline.is_none() && other.inline.is_none() && self.fonts.raw() == other.fonts.raw() && self.family == other.family && self.language == other.language
            && (self.weight, self.style, self.stretch, self.size, self.kerning) == (other.weight, other.style, other.stretch, other.size, other.kerning)
    }
}
impl Style {
    pub fn of(values: &Values) -> Style {
        Style { fonts: values.fonts.clone(), family: values.family.clone(), language: values.language.clone(), weight: values.weight, style: values.style, stretch: values.stretch, size: values.size,
            under: false, strike: false, effect: None, inline: None, features: None, kerning: false, spacing: [0.0; 3] }
    }
    pub fn same(&self, other: &Style) -> bool {
        let raw = |held: &Option<Held>| held.as_ref().map(|held| held.raw());
        self.fonts.raw() == other.fonts.raw() && self.family == other.family && self.language == other.language && (self.weight, self.style, self.stretch) == (other.weight, other.style, other.stretch)
            && self.size == other.size && (self.under, self.strike, self.kerning, self.spacing) == (other.under, other.strike, other.kerning, other.spacing)
            && raw(&self.effect) == raw(&other.effect) && raw(&self.inline) == raw(&other.inline)
            && self.features.as_ref().map(|own| own.raw()) == other.features.as_ref().map(|own| own.raw())
    }
}
/// Ein Bereich des Textes mit seinem Aussehen, `to` gehört nicht mehr dazu.
#[derive(Clone)]
pub struct Part {
    pub from: u32,
    pub to: u32,
    pub style: Style,
}
/// DWRITE_INLINE_OBJECT_METRICS
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ObjectSize {
    pub width: f32,
    pub height: f32,
    pub base: f32,
    pub sideways: i32,
}
/// Text mit einer Schrift, einer Richtung und einem Aussehen
pub struct Piece {
    pub from: u32,
    pub to: u32,
    pub level: u8,
    pub part: usize,
    /// Fehlt nur bei Bildern.
    pub face: Option<Ref<Face>>,
    pub object: Option<ObjectSize>,
    pub glyphs: Vec<u16>,
    pub steps: Vec<f32>,
    pub offsets: Vec<[f32; 2]>,
    /// Zu welcher Stelle im Text jedes Zeichen gehört
    pub starts: Vec<u32>,
    pub ascent: f32,
    pub descent: f32,
}
/// Was zusammenbleibt: ein Buchstabe mit seinen Akzenten, eine Ligatur, ein Bild
#[derive(Clone, Copy)]
pub struct Cluster {
    pub from: u32,
    pub length: u32,
    pub width: f32,
    pub piece: usize,
    /// Seine Zeichen im Stück
    pub first: u32,
    pub count: u32,
    pub may_break: bool,
    pub must_break: bool,
    pub is_blank: bool,
    pub is_end: bool,
    pub is_hyphen: bool,
    pub is_tab: bool,
}
/// Eine Zeile aus den Gruppen `first..last`
#[derive(Clone, Default)]
pub struct Row {
    pub first: usize,
    pub last: usize,
    pub from: u32,
    pub length: u32,
    /// Leerraum am Ende samt Zeilenende, und das Zeilenende allein
    pub blank: u32,
    pub end: u32,
    pub height: f32,
    pub base: f32,
    pub top: f32,
    pub left: f32,
    pub width: f32,
    pub width_all: f32,
    pub is_cut: bool,
    /// Bis hier sind die Gruppen zu sehen, dahinter steht das Auslassungszeichen.
    pub shown: usize,
    /// Ab hier ist wieder etwas zu sehen, nach dem Auslassungszeichen
    pub tail: usize,
    pub sign_at: f32,
}
#[derive(Default)]
pub struct Set {
    pub pieces: Vec<Piece>,
    pub clusters: Vec<Cluster>,
    pub rows: Vec<Row>,
    pub width: f32,
    pub width_all: f32,
    pub height: f32,
    pub left: f32,
    pub sign: Option<ObjectSize>,
}
/// Was außer dem Text noch zählt
pub struct Frame<'a> {
    pub values: &'a Values,
    pub parts: &'a [Part],
    pub room: [f32; 2],
    /// Bildpunkte je Einheit, wenn alles auf ganze Punkte fallen soll wie bei GDI
    /// und ob dabei die natürlichen Breiten gelten
    pub gdi: Option<(f32, bool)>,
    pub system: &'a Ref<Collection>,
}
pub fn heights(face: &Face, size: f32, gdi: Option<f32>) -> [f32; 2] {
    let m: Metrics = face.font.metrics();
    let scale = size / f32::from(m.units);
    // Der Durchschuss kommt über die Schrift.
    let all = [f32::from(m.ascent) + f32::from(m.gap), f32::from(m.descent)].map(|value| value * scale);
    gdi.map_or(all, |dots| all.map(|value| snapped(value, dots)))
}
/// Die Schrift eines Bereichs, wenn alles darin vorkommt
pub unsafe fn plain_face(style: &Style, system: &Ref<Collection>) -> Option<Ref<Face>> {
    let wish = (style.weight, style.stretch, style.style);
    let family = style.fonts.family(&style.family);
    let font = match family {
        Some(family) => style.fonts.font_of(family, wish),
        None => system.covering(' '.into(), wish, false)?,
    };
    font.open().ok()
}
pub unsafe fn object_size(object: &Held) -> ObjectSize {
    let mut size = ObjectSize::default();
    let status = object.method::<unsafe extern "system" fn(*mut (), *mut ObjectSize) -> u32>(4)(object.raw(), &mut size);
    if (status as i32) < 0 { ObjectSize::default() } else { size }
}
unsafe fn object_breaks(object: &Held) -> [u32; 2] {
    let mut breaks = [0; 2];
    let [before, after] = &mut breaks;
    object.method::<unsafe extern "system" fn(*mut (), *mut u32, *mut u32) -> u32>(6)(object.raw(), before, after);
    breaks
}

/// Zerlegt den Text und sucht zu jedem Stück die Zeichen.
unsafe fn cut(text: &[u16], frame: &Frame) -> Vec<Piece> {
    let codes = shape::codes(text);
    let numbers: Vec<u32> = codes.iter().map(|code| code.0).collect();
    const LEFTWARD: u32 = 1;
    let levels = bidi::levels(&numbers, (frame.values.reading == LEFTWARD).into());
    let scripts = scripts_of(&codes);
    let mut pieces = Vec::new();
    let mut start = 0;
    while start < codes.len() {
        let from = codes[start].1;
        let part = frame.parts.partition_point(|part| part.to <= from).min(frame.parts.len() - 1);
        let own = &frame.parts[part];
        const TAB: u32 = 9;
        let key = |i: usize| (levels[i].1, scripts[i], codes[i].0 == TAB);
        // Teile mit derselben Schrift werden zusammen geformt, auch wenn etwa nur einer unterstrichen ist. Danach trennen wir sie wieder.
        let more = frame.parts[part..].iter().take_while(|next| next.style.looks_like(&own.style)).count().max(1);
        let stop = frame.parts[part + more - 1].to.min(text.len() as u32);
        let is_picture = own.style.inline.is_some();
        let end = (start + 1..codes.len()).find(|&i| codes[i].1 >= stop || !is_picture && (key(i) != key(start) || codes[i].0 == TAB)).unwrap_or(codes.len());
        let to = codes.get(end).map_or(text.len() as u32, |code| code.1);
        let level = levels[start].1;
        if let Some(object) = &own.style.inline {
            let size = object_size(object);
            pieces.push(Piece { from, to, level, part, face: None, object: Some(size), glyphs: Vec::new(), steps: Vec::new(), offsets: Vec::new(), starts: Vec::new(), ascent: size.base, descent: size.height - size.base });
        } else if scripts[start].shapes != 0 {
            let mut piece = Piece { from, to, level, part, face: plain_face(&own.style, frame.system), object: None, glyphs: Vec::new(), steps: Vec::new(), offsets: Vec::new(), starts: Vec::new(), ascent: 0.0, descent: 0.0 };
            if let Some(face) = &piece.face {
                [piece.ascent, piece.descent] = heights(face, own.style.size, frame.gdi.map(|gdi| gdi.0));
            }
            pieces.push(piece);
        } else {
            let mut at = from;
            let wish = (own.style.weight, own.style.stretch, own.style.style);
            let first = own.style.fonts.family(&own.style.family).map(|family| own.style.fonts.font_of(family, wish));
            while at < to {
                let (done, font) = choose(&text[at as usize..to as usize], first.as_ref(), frame.system, wish);
                let face = font.flatten().or_else(|| first.clone()).and_then(|font| font.open().ok()).or_else(|| plain_face(&own.style, frame.system));
                let next = (at + done.max(1)).min(to);
                shaped(text, frame, part, face, at, next, level, scripts[start].number as u8, &mut pieces);
                at = next;
            }
        }
        start = end;
    }
    pieces
}
/// Formt ein Stück mit einer Schrift und teilt es danach an den Grenzen der Teile.
#[allow(clippy::too_many_arguments)]
unsafe fn shaped(text: &[u16], frame: &Frame, part: usize, face: Option<Ref<Face>>, from: u32, to: u32, level: u8, script: u8, pieces: &mut Vec<Piece>) {
    let style = &frame.parts[part].style;
    let new = |part: usize, from: u32, to: u32| Piece { from, to, level, part, face: None, object: None, glyphs: Vec::new(), steps: Vec::new(), offsets: Vec::new(), starts: Vec::new(), ascent: 0.0, descent: 0.0 };
    let Some(face) = face else {
        pieces.push(new(part, from, to));
        return;
    };
    let mut features: Vec<Feature> = Vec::new();
    for own in frame.parts[part..].iter().take_while(|own| own.from < to) {
        if let Some(list) = &own.style.features {
            let place = |at: u32| at.max(from).min(to) - from;
            features.extend(list.0.lock().iter().map(|&[name, value]| Feature { name: name.to_le_bytes(), value, from: place(own.from), to: place(own.to) }));
        }
    }
    // Gemessen: Hat ein Teil eigene Merkmale, wird im ganzen Stück nicht mehr unterschnitten.
    if !features.is_empty() {
        features.push(Feature { name: *b"kern", value: 0, from: 0, to: u32::MAX });
    }
    let rules = Rules { leftward: level % 2 == 1, script, language: &style.language, features: &features };
    let own = &text[from as usize..to as usize];
    let mut shaped = shape::glyphs(&face, own, &rules);
    let (steps, offsets) = shape::place(&face, &mut shaped, own, &rules, style.size, frame.gdi);
    let [ascent, descent] = heights(&face, style.size, frame.gdi.map(|gdi| gdi.0));
    let line = &shaped.line;
    let (mut at, mut glyph) = (from, 0);
    while at < to {
        let part = frame.parts.partition_point(|part| part.to <= at).min(frame.parts.len() - 1);
        // Eine Grenze mitten in einem zusammengesetzten Zeichen rückt dahinter.
        let end = line[glyph..].iter().position(|one| from + one.from >= frame.parts[part].to).map_or(line.len(), |count| glyph + count);
        let next = line.get(end).map_or(to, |one| from + one.from);
        pieces.push(Piece {
            face: Some(face.clone()), ascent, descent,
            glyphs: line[glyph..end].iter().map(|one| one.glyph).collect(), steps: steps[glyph..end].to_vec(), offsets: offsets[glyph..end].to_vec(),
            starts: line[glyph..end].iter().map(|one| from + one.from).collect(), ..new(part, at, next)
        });
        (at, glyph) = (next, end);
    }
}
/// Teilt die Zeichen eines Stücks in Gruppen.
fn groups(text: &[u16], breaks: &[u8], number: usize, piece: &mut Piece, style: &Style, all: &mut Vec<Cluster>) {
    let new = |from: u32, to: u32, width: f32, first: usize, count: usize| {
        let (c, after) = (text[from as usize], breaks[to as usize - 1]);
        Cluster { from, length: to - from, width, piece: number, first: first as u32, count: count as u32, may_break: after >> 2 & 3 == 1, must_break: after >> 2 & 3 == 3, is_blank: after & 0x10 != 0,
            is_end: matches!(c, 0xa..=0xd | 0x85 | 0x2028 | 0x2029), is_hyphen: after & 0x20 != 0, is_tab: c == 9 }
    };
    if let Some(object) = piece.object {
        all.push(new(piece.from, piece.to, object.width, 0, 0));
        return;
    }
    if piece.starts.is_empty() {
        all.extend((piece.from..piece.to).map(|at| new(at, at + 1, 0.0, 0, 0)));
        return;
    }
    let mut first = 0;
    while first < piece.starts.len() {
        let from = piece.starts[first];
        let last = piece.starts[first..].iter().position(|&other| other != from).map_or(piece.starts.len(), |at| first + at);
        let to = piece.starts.get(last).copied().unwrap_or(piece.to);
        let mut width: f32 = piece.steps[first..last].iter().sum();
        let [before, after, least] = style.spacing;
        if style.spacing != [0.0; 3] && width > 0.0 {
            // Der Platz davor schiebt alle Zeichen der Gruppe, der danach zählt zum letzten.
            piece.offsets[first..last].iter_mut().for_each(|offset| offset[0] += before);
            let wanted = (width + before + after).max(least);
            piece.steps[last - 1] += wanted - width;
            width = wanted;
        }
        all.push(new(from, to, width, first, last - first));
        first = last;
    }
}
/// Leerraum, der am Ende einer Zeile nicht zählt. Ein Tabulator behält seinen Platz.
pub fn is_loose(cluster: &Cluster) -> bool {
    cluster.is_blank && !cluster.is_tab
}
/// Setzt den ganzen Absatz.
pub unsafe fn set(text: &[u16], frame: &Frame) -> Set {
    let values = frame.values;
    let mut out = Set { pieces: cut(text, frame), ..Set::default() };
    let mut breaks = breakpoints(text, true);
    // Ein Bild sagt selbst, ob davor und danach Schluss sein darf: 0 egal, 1 darf, 2 darf nicht, 3 muss.
    for piece in out.pieces.iter().filter(|piece| piece.object.is_some()) {
        if let Some(object) = &frame.parts[piece.part].style.inline {
            let [before, after] = object_breaks(object);
            let last = piece.to as usize - 1;
            let join = |old: u8, new: u32| match (old, new) { (3, _) | (_, 3) => 3, (2, _) | (_, 2) => 2, (1, _) | (_, 1) => 1, _ => 0 };
            breaks[last] = breaks[last] & 0x03 | join(breaks[last] >> 2 & 3, after) << 2;
            if piece.from > 0 {
                let place = piece.from as usize - 1;
                breaks[place] = breaks[place] & !0x0c | join(breaks[place] >> 2 & 3, before) << 2;
            }
        }
    }
    for (number, piece) in out.pieces.iter_mut().enumerate() {
        groups(text, &breaks, number, piece, &frame.parts[piece.part].style, &mut out.clusters);
    }
    wrap(&mut out, values, frame.room[0].max(0.0));
    measure(&mut out, text, frame);
    trim(&mut out, text, frame);
    align(&mut out, frame);
    out
}
/// Verteilt die Gruppen auf Zeilen.
fn wrap(out: &mut Set, values: &Values, room: f32) {
    let count = out.clusters.len();
    let mut first = 0;
    while first < count {
        let mut width = 0.0;
        // Die letzte Stelle, an der die Zeile enden darf
        let mut good = None;
        let mut last = count;
        for i in first..count {
            let cluster = &mut out.clusters[i];
            if cluster.is_tab {
                let next = truetype::paint::floor(width / values.tab + 1.0) * values.tab;
                cluster.width = next - width;
            }
            let cluster = *cluster;
            width += cluster.width;
            // Leerraum darf über den Rand ragen.
            if values.wrap != NO_WRAP && width > room && !cluster.is_blank {
                let here = match values.wrap {
                    CHARACTER => Some(i),
                    WHOLE_WORD => good,
                    _ => good.or(Some(i)),
                };
                if let Some(at) = here.filter(|&at| at > first).or(if values.wrap == WHOLE_WORD { None } else { Some(first + 1) }) {
                    if at <= i {
                        last = at;
                        break;
                    }
                }
            }
            if cluster.must_break {
                last = i + 1;
                break;
            }
            if cluster.may_break {
                good = Some(i + 1);
            }
        }
        out.rows.push(Row { first, last, ..Row::default() });
        first = last;
    }
    // Nach dem letzten Zeilenende steht noch eine leere Zeile, und auch leerer Text hat eine.
    if out.clusters.last().is_none_or(|last| last.is_end) {
        out.rows.push(Row { first: count, last: count, ..Row::default() });
    }
}
unsafe fn measure(out: &mut Set, text: &[u16], frame: &Frame) {
    let mut top = 0.0;
    for number in 0..out.rows.len() {
        let (first, last) = (out.rows[number].first, out.rows[number].last);
        let own = &out.clusters[first..last];
        let mut row = Row { first, last, top, shown: last, tail: last, ..Row::default() };
        row.from = own.first().map_or(text.len() as u32, |cluster| cluster.from);
        row.length = own.iter().map(|cluster| cluster.length).sum();
        let blanks = own.iter().rev().take_while(|cluster| is_loose(cluster));
        row.blank = blanks.clone().map(|cluster| cluster.length).sum();
        row.end = own.iter().rev().take_while(|cluster| cluster.is_end).map(|cluster| cluster.length).sum();
        row.width_all = own.iter().map(|cluster| cluster.width).sum();
        row.width = own[..own.len() - blanks.count()].iter().map(|cluster| cluster.width).sum();
        let mut sizes = [0f32; 2];
        for cluster in own {
            let piece = &out.pieces[cluster.piece];
            sizes = [sizes[0].max(piece.ascent), sizes[1].max(piece.descent)];
        }
        if own.is_empty() {
            let part = &frame.parts[frame.parts.partition_point(|part| part.to < text.len() as u32).min(frame.parts.len() - 1)];
            if let Some(face) = plain_face(&part.style, frame.system) {
                sizes = heights(&face, part.style.size, frame.gdi.map(|gdi| gdi.0));
            }
        }
        let spacing = frame.values.spacing;
        (row.height, row.base) = match spacing.method {
            1 => (spacing.height, spacing.base),
            2 => ((sizes[0] + sizes[1]) * spacing.height, sizes[0] * spacing.base),
            _ => (sizes[0] + sizes[1], sizes[0]),
        };
        top += row.height;
        out.rows[number] = row;
    }
    out.height = top;
}
/// Kürzt Zeilen, die nicht passen.
unsafe fn trim(out: &mut Set, text: &[u16], frame: &Frame) {
    let how = frame.values.trimming;
    if how.how == 0 {
        return;
    }
    let sign = frame.values.sign.as_ref().map(|sign| object_size(sign));
    out.sign = sign;
    let sign = sign.map_or(0.0, |sign| sign.width);
    for row in &mut out.rows {
        if row.width <= frame.room[0] {
            continue;
        }
        let own = &out.clusters[row.first..row.last];
        // Ab dem gewünschten Zeichen, von hinten gezählt, bleibt das Ende stehen, etwa der Name einer Datei hinter ihrem Ordner.
        let mut tail = own.len();
        if how.delimiter != 0 && how.count > 0 {
            let is_mark = |cluster: &Cluster| shape::codes(&text[cluster.from as usize..(cluster.from + cluster.length) as usize]).first().is_some_and(|code| code.0 == how.delimiter);
            tail = own.iter().enumerate().rev().filter(|(_, cluster)| is_mark(cluster)).nth(how.count as usize - 1).map_or(own.len(), |(at, _)| at);
        }
        let mut end: f32 = own[tail..].iter().map(|cluster| cluster.width).sum();
        if end + sign > frame.room[0] {
            (tail, end) = (own.len(), 0.0);
        }
        let room = frame.room[0] - sign - end;
        let (mut width, mut shown, mut good) = (0.0, 0, 0);
        for (i, cluster) in own[..tail].iter().enumerate() {
            width += cluster.width;
            if width > room {
                break;
            }
            shown = i + 1;
            if cluster.may_break {
                good = i + 1;
            }
        }
        const WORD: u32 = 2;
        if how.how == WORD && good > 0 {
            shown = good;
            shown -= own[..shown].iter().rev().take_while(|cluster| is_loose(cluster)).count();
        }
        (row.is_cut, row.shown, row.tail) = (true, row.first + shown, row.first + tail);
        row.sign_at = own[..shown].iter().map(|cluster| cluster.width).sum();
        row.width = row.sign_at + sign + end;
        row.width_all = row.width;
    }
}
fn align(out: &mut Set, frame: &Frame) {
    let values = frame.values;
    let room = frame.room[0].max(0.0);
    let is_leftward = values.reading == 1;
    let count = out.rows.len();
    // Links, rechts und dasselbe mit dem Leerraum am Ende
    let mut sides = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
    for number in 0..count {
        let row = out.rows[number].clone();
        if values.align == JUSTIFIED && number + 1 < count && row.end == 0 && row.width < room {
            justify(out, number, room - row.width, frame);
        }
        let row = &mut out.rows[number];
        let free = room - row.width;
        row.left = match values.align {
            CENTER => free / 2.0,
            RIGHT if !is_leftward => free,
            RIGHT => 0.0,
            _ if is_leftward => free,
            _ => 0.0,
        };
        let blank = row.width_all - row.width;
        let (before, after) = if is_leftward { (blank, 0.0) } else { (0.0, blank) };
        let right = row.left + row.width;
        sides = [sides[0].min(row.left), sides[1].max(right), sides[2].min(row.left - before), sides[3].max(right + after)];
    }
    (out.left, out.width, out.width_all) = (sides[0], sides[1] - sides[0], sides[3] - sides[2]);
}
/// Verteilt den freien Platz: zuerst auf die Leerzeichen, höchstens ein halbes Geviert je Stück, dann auf beide Seiten der Buchstaben, höchstens ein
/// Achtel, und was dann noch bleibt, wieder auf die Leerzeichen. So am echten Windows gemessen.
fn justify(out: &mut Set, number: usize, free: f32, frame: &Frame) {
    let (first, last) = (out.rows[number].first, out.rows[number].last);
    let end = last - out.clusters[first..last].iter().rev().take_while(|cluster| is_loose(cluster)).count();
    if end == first {
        return;
    }
    let size = |out: &Set, i: usize| frame.parts[out.pieces[out.clusters[i].piece].part].style.size;
    let is_space = |out: &Set, i: usize| out.clusters[i].is_blank && !out.clusters[i].is_tab;
    // Seiten, auf denen ein Buchstabe Platz bekommen darf. Am Rand der Zeile keinen
    let sides = |out: &Set, i: usize| if out.clusters[i].is_blank || out.clusters[i].count == 0 { [0.0; 2] } else { [f32::from(i > first), f32::from(i + 1 < end)] };
    let (mut spaces, mut most_space, mut most_side, mut all_sides) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for i in first..end {
        if is_space(out, i) {
            spaces += 1.0;
            most_space += size(out, i) / 2.0;
        }
        let own: f32 = sides(out, i).iter().sum();
        all_sides += own;
        most_side += own * size(out, i) / 8.0;
    }
    let in_spaces = free.min(most_space);
    let in_sides = if spaces == 0.0 { free } else { (free - in_spaces).min(most_side) };
    let rest = if spaces == 0.0 { 0.0 } else { (free - in_spaces - in_sides) / spaces };
    let share_space = if most_space > 0.0 { in_spaces / most_space } else { 0.0 };
    let share_side = if most_side > 0.0 { in_sides / most_side } else { 0.0 };
    if spaces == 0.0 && all_sides == 0.0 {
        return;
    }
    for i in first..end {
        let (before, after) = if is_space(out, i) { (0.0, size(out, i) / 2.0 * share_space + rest) } else {
            let [before, after] = sides(out, i).map(|side| side * size(out, i) / 8.0 * share_side);
            (before, after)
        };
        let cluster = &mut out.clusters[i];
        cluster.width += before + after;
        let piece = &mut out.pieces[cluster.piece];
        let own = cluster.first as usize..(cluster.first + cluster.count) as usize;
        piece.offsets[own.clone()].iter_mut().for_each(|offset| offset[0] += before);
        if let Some(step) = piece.steps[own].last_mut() {
            *step += before + after;
        }
    }
    let row = &mut out.rows[number];
    (row.width, row.width_all) = (row.width + free, row.width_all + free);
}
