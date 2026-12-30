// SPDX-License-Identifier: GPL-2.0-or-later
//! `IDWriteTextLayout`: ein Absatz, dessen Teile verschieden aussehen dürfen. Gesetzt wird er erst, wenn jemand nach Maßen fragt oder ihn malt, das
//! macht `set`. Dazu das Auslassungszeichen, das gekürzte Zeilen beendet.
use crate::{face::{Face, Run, BOLD, TOO_SMALL}, fonts::Collection, format::*, format_table, set::{self, Cluster, Frame, ObjectSize, Part, Row, Set, Style}};
use alloc::{sync::Arc, vec::Vec};
use base::text::slice;
use client::Mutex;
use com::{guid, kind, object::{Held, Ref, This}, Guid, INVALID, OK};
use core::ptr::{null, null_mut};
use schriftsatz::bidi;

const LAYOUT: Guid = guid(0x5373_7037, 0x6d14, 0x410b, [0x9b, 0xfe, 0x0b, 0x18, 0x2b, 0xb7, 0x09, 0x61]);
const LAYOUT_1: Guid = guid(0x9064_d822, 0x80a7, 0x465c, [0xa9, 0x86, 0xdf, 0x65, 0xf7, 0x8b, 0x8f, 0xeb]);
const LAYOUT_2: Guid = guid(0x1093_c18f, 0x8d5e, 0x43f0, [0xb0, 0x64, 0x09, 0x17, 0x31, 0x1b, 0x52, 0x5e]);
const LAYOUT_3: Guid = guid(0x07dd_cd52, 0x020e, 0x4de8, [0xac, 0x33, 0x6c, 0x95, 0x3d, 0x83, 0xf9, 0x2d]);
const INLINE: Guid = guid(0x8339_fde3, 0x106f, 0x47ab, [0x83, 0x73, 0x1c, 0x62, 0x95, 0xeb, 0x10, 0xb3]);

/// DWRITE_TEXT_RANGE
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Range {
    from: u32,
    length: u32,
}
pub struct Layout {
    text: Vec<u16>,
    values: Mutex<Values>,
    /// Lückenlos von 0 bis `u32::MAX`
    parts: Mutex<Vec<Part>>,
    room: Mutex<[f32; 2]>,
    done: Mutex<Option<Arc<Set>>>,
    gdi: Option<(f32, bool)>,
    system: Ref<Collection>,
}
impl Holder for Layout {
    fn values(&self) -> &Mutex<Values> {
        &self.values
    }
    fn changed(&self) {
        let old = self.done.lock().take();
        drop(old);
    }
}
format_table!(Layout, [FORMAT, LAYOUT, LAYOUT_1, LAYOUT_2, LAYOUT_3], 84, [set_width, set_height, set_fonts, set_family, set_weight, set_style, set_stretch, set_size, set_under, set_strike, set_effect, set_inline, set_features,
    set_language, width, height, fonts_at, family_length_at, family_at, weight_at, style_at, stretch_at, size_at, under_at, strike_at, effect_at, inline_at, features_at, language_length_at, language_at,
    draw, lines, metrics, overhang, clusters, least_width, hit_point, hit_text, hit_range,
    set_kerning, kerning_at, set_spacing_at, spacing_at,
    metrics_1, set_upright::<Layout>, upright::<Layout>, set_wraps_last::<Layout>, wraps_last::<Layout>, set_optical::<Layout>, optical::<Layout>, set_fallback::<Layout>, fallback::<Layout>,
    renew, set_spacing_2::<Layout>, spacing_2::<Layout>, lines_1]);

impl Layout {
    pub unsafe fn create(system: Ref<Collection>, text: *const u16, length: u32, format: *mut (), room: [f32; 2], gdi: Option<(f32, bool)>) -> Result<Ref<Layout>, u32> {
        if text.is_null() && length > 0 || room.iter().any(|&side| side.is_nan() || side < 0.0) {
            return Err(INVALID);
        }
        let values = Format::read(format).ok_or(INVALID)?;
        let text = if length == 0 { Vec::new() } else { core::slice::from_raw_parts(text, length as usize).to_vec() };
        let parts = Vec::from([Part { from: 0, to: u32::MAX, style: Style::of(&values) }]);
        Ok(Ref::new(Layout { text, values: Mutex::new(values), parts: Mutex::new(parts), room: Mutex::new(room), done: Mutex::new(None), gdi, system }))
    }
    /// Der gesetzte Absatz. Fremde Bilder nennen dabei ihre Größe, deshalb gilt währenddessen keine Sperre.
    unsafe fn set(&self) -> Arc<Set> {
        if let Some(done) = &*self.done.lock() {
            return done.clone();
        }
        let (values, parts, room) = (self.values.lock().clone(), self.parts.lock().clone(), *self.room.lock());
        let new = Arc::new(set::set(&self.text, &Frame { values: &values, parts: &parts, room, gdi: self.gdi, system: &self.system }));
        let old = self.done.lock().replace(new.clone());
        drop(old);
        new
    }
    unsafe fn change(&self, range: Range, set: impl Fn(&mut Style)) -> u32 {
        if range.length == 0 {
            return OK;
        }
        let Some(to) = range.from.checked_add(range.length).or(if range.length == u32::MAX { Some(u32::MAX) } else { None }) else { return INVALID };
        // Altes erst loslassen, wenn die Sperre weg ist. Es kann dem Programm gehören.
        let old = {
            let mut parts = self.parts.lock();
            let mut new: Vec<Part> = Vec::with_capacity(parts.len() + 2);
            for part in parts.iter() {
                for (from, to, is_in) in [(part.from, part.to.min(range.from), false), (part.from.max(range.from), part.to.min(to), true), (part.from.max(to), part.to, false)] {
                    if from >= to {
                        continue;
                    }
                    let mut style = part.style.clone();
                    if is_in {
                        set(&mut style);
                    }
                    match new.last_mut() {
                        Some(last) if last.style.same(&style) => last.to = to,
                        _ => new.push(Part { from, to, style }),
                    }
                }
            }
            core::mem::replace(&mut *parts, new)
        };
        drop(old);
        self.changed();
        OK
    }
    /// Der Wert an einer Stelle und wie weit dort alles gleich aussieht
    unsafe fn ask<T>(&self, at: u32, range: *mut Range, get: impl Fn(&Style) -> T) -> T {
        let parts = self.parts.lock();
        let own = &parts[parts.partition_point(|part| part.to <= at).min(parts.len() - 1)];
        if !range.is_null() {
            range.write(Range { from: own.from, length: own.to - own.from });
        }
        get(&own.style)
    }
}
macro_rules! own {
    ($this:expr) => { &(*$this).inner };
}
unsafe extern "system" fn set_width(this: This<Layout>, value: f32) -> u32 {
    set_side(own!(this), 0, value)
}
unsafe extern "system" fn set_height(this: This<Layout>, value: f32) -> u32 {
    set_side(own!(this), 1, value)
}
unsafe fn set_side(own: &Layout, side: usize, value: f32) -> u32 {
    if value.is_nan() || value < 0.0 {
        return INVALID;
    }
    own.room.lock()[side] = value;
    own.changed();
    OK
}
unsafe extern "system" fn width(this: This<Layout>) -> f32 {
    own!(this).room.lock()[0]
}
unsafe extern "system" fn height(this: This<Layout>) -> f32 {
    own!(this).room.lock()[1]
}
unsafe extern "system" fn set_fonts(this: This<Layout>, fonts: *mut (), range: Range) -> u32 {
    let own = own!(this);
    let fonts = if fonts.is_null() { own.system.clone() } else if let Some(fonts) = Ref::<Collection>::known(fonts) { fonts } else { return INVALID };
    own.change(range, |style| style.fonts = fonts.clone())
}
unsafe extern "system" fn set_family(this: This<Layout>, name: *const u16, range: Range) -> u32 {
    if name.is_null() {
        return INVALID;
    }
    own!(this).change(range, |style| style.family = slice(name).to_vec())
}
unsafe extern "system" fn set_language(this: This<Layout>, name: *const u16, range: Range) -> u32 {
    if name.is_null() {
        return INVALID;
    }
    own!(this).change(range, |style| style.language = lower(slice(name)))
}
macro_rules! setters {
    ($($set:ident $get:ident $field:ident $kind:ty, $test:expr;)*) => { $(
        unsafe extern "system" fn $set(this: This<Layout>, value: $kind, range: Range) -> u32 {
            let is_fine: fn($kind) -> bool = $test;
            if !is_fine(value) { INVALID } else { own!(this).change(range, |style| style.$field = value) }
        }
        unsafe extern "system" fn $get(this: This<Layout>, at: u32, value: *mut $kind, range: *mut Range) -> u32 {
            value.write(own!(this).ask(at, range, |style| style.$field));
            OK
        }
    )* };
}
setters! {
    set_weight weight_at weight u32, |value| is_look(value, 0, 5);
    set_style style_at style u32, |value| is_look(400, value, 5);
    set_stretch stretch_at stretch u32, |value| is_look(400, 0, value);
    set_size size_at size f32, is_size;
}
macro_rules! switches {
    ($($set:ident $get:ident $field:ident)*) => { $(
        unsafe extern "system" fn $set(this: This<Layout>, value: i32, range: Range) -> u32 {
            own!(this).change(range, |style| style.$field = value != 0)
        }
        unsafe extern "system" fn $get(this: This<Layout>, at: u32, value: *mut i32, range: *mut Range) -> u32 {
            value.write(own!(this).ask(at, range, |style| style.$field).into());
            OK
        }
    )* };
}
switches! { set_under under_at under set_strike strike_at strike set_kerning kerning_at kerning }
macro_rules! objects {
    ($($set:ident $get:ident $field:ident)*) => { $(
        unsafe extern "system" fn $set(this: This<Layout>, object: *mut (), range: Range) -> u32 {
            let object = (!object.is_null()).then(|| Held::new(object));
            own!(this).change(range, |style| style.$field = object.clone())
        }
        unsafe extern "system" fn $get(this: This<Layout>, at: u32, result: *mut *mut (), range: *mut Range) -> u32 {
            let found = own!(this).ask(at, range, |style| style.$field.clone());
            give(found, result)
        }
    )* };
}
objects! { set_effect effect_at effect set_inline inline_at inline }
unsafe extern "system" fn set_features(this: This<Layout>, object: *mut (), range: Range) -> u32 {
    // Was das Programm danach noch hinzufügt, gilt hier nicht mehr. Es bekommt aber sein eigenes Objekt zurück.
    let features = Ref::<Typography>::known(object);
    if features.is_none() && !object.is_null() {
        return INVALID;
    }
    own!(this).change(range, |style| style.features = features.clone())
}
unsafe extern "system" fn features_at(this: This<Layout>, at: u32, result: *mut *mut (), range: *mut Range) -> u32 {
    match own!(this).ask(at, range, |style| style.features.clone()) {
        Some(features) => features.give(result),
        None => {
            result.write(null_mut());
            OK
        }
    }
}
unsafe extern "system" fn fonts_at(this: This<Layout>, at: u32, result: *mut *mut (), range: *mut Range) -> u32 {
    own!(this).ask(at, range, |style| style.fonts.clone()).give(result)
}
unsafe extern "system" fn family_length_at(this: This<Layout>, at: u32, length: *mut u32, range: *mut Range) -> u32 {
    length.write(own!(this).ask(at, range, |style| style.family.clone()).len() as u32);
    OK
}
unsafe extern "system" fn family_at(this: This<Layout>, at: u32, target: *mut u16, room: u32, range: *mut Range) -> u32 {
    copy(&own!(this).ask(at, range, |style| style.family.clone()), target, room)
}
unsafe extern "system" fn language_length_at(this: This<Layout>, at: u32, length: *mut u32, range: *mut Range) -> u32 {
    length.write(own!(this).ask(at, range, |style| style.language.clone()).len() as u32);
    OK
}
unsafe extern "system" fn language_at(this: This<Layout>, at: u32, target: *mut u16, room: u32, range: *mut Range) -> u32 {
    copy(&own!(this).ask(at, range, |style| style.language.clone()), target, room)
}
unsafe extern "system" fn set_spacing_at(this: This<Layout>, before: f32, after: f32, least: f32, range: Range) -> u32 {
    if !(least >= 0.0 && before.is_finite() && after.is_finite()) {
        return INVALID;
    }
    own!(this).change(range, |style| style.spacing = [before, after, least])
}
unsafe extern "system" fn spacing_at(this: This<Layout>, at: u32, before: *mut f32, after: *mut f32, least: *mut f32, range: *mut Range) -> u32 {
    let spacing = own!(this).ask(at, range, |style| style.spacing);
    before.write(spacing[0]);
    after.write(spacing[1]);
    least.write(spacing[2]);
    OK
}
unsafe extern "system" fn renew(this: This<Layout>) -> u32 {
    own!(this).changed();
    OK
}

/// Gruppen eines Stücks, die in einer Zeile nebeneinander stehen
struct Segment {
    first: usize,
    last: usize,
    level: u8,
    /// Leerraum am Ende der Zeile
    is_blank: bool,
    x: f32,
    width: f32,
}
impl Layout {
    /// Oberkante des Absatzes im Kasten
    fn top(&self, set: &Set) -> f32 {
        let free = self.room.lock()[1] - set.height;
        match self.values.lock().paragraph {
            1 => free,
            2 => free / 2.0,
            _ => 0.0,
        }
    }
    /// Die Teile einer Zeile von links nach rechts
    fn segments(&self, set: &Set, row: &Row, with_all: bool) -> Vec<Segment> {
        let base = u8::from(self.values.lock().reading == 1);
        // Leerraum am Ende läuft in die Richtung des Absatzes und steht für sich.
        let blank = row.last - set.clusters[row.first..row.last].iter().rev().take_while(|cluster| set::is_loose(cluster)).count();
        let level = |i: usize| if i >= blank || set.clusters[i].is_tab { base } else { set.pieces[set.clusters[i].piece].level };
        let mut all: Vec<Segment> = Vec::new();
        let is_seen = |i: usize| with_all || i < row.shown || i >= row.tail;
        for i in (row.first..row.last).filter(|&i| is_seen(i)) {
            let (cluster, level) = (&set.clusters[i], level(i));
            match all.last_mut() {
                Some(own) if own.level == level && own.last == i && i != blank && set.clusters[own.first].piece == cluster.piece => (own.last, own.width) = (i + 1, own.width + cluster.width),
                _ => all.push(Segment { first: i, last: i + 1, level, is_blank: i >= blank, x: 0.0, width: cluster.width }),
            }
        }
        let order = bidi::order(&all.iter().map(|one| one.level).collect::<Vec<_>>());
        let mut x = row.left;
        // Von rechts nach links ragt der Leerraum am Ende links hinaus.
        if base == 1 {
            x -= all.iter().filter(|one| one.is_blank).map(|one| one.width).sum::<f32>();
        }
        for at in order {
            // Hinter der Lücke geht es nach dem Auslassungszeichen weiter.
            if row.is_cut && !with_all && all[at].first == row.tail {
                x += set.sign.map_or(0.0, |sign| sign.width);
            }
            all[at].x = x;
            x += all[at].width;
        }
        all
    }
    /// Links und rechts einer Gruppe
    fn place(&self, set: &Set, segments: &[Segment], at: usize) -> [f32; 2] {
        let Some(own) = segments.iter().find(|one| (one.first..one.last).contains(&at)) else { return [0.0; 2] };
        let before: f32 = set.clusters[own.first..at].iter().map(|cluster| cluster.width).sum();
        let width = set.clusters[at].width;
        if own.level % 2 == 1 { [own.x + own.width - before - width, own.x + own.width - before] } else { [own.x + before, own.x + before + width] }
    }
}
/// DWRITE_GLYPH_RUN_DESCRIPTION
#[repr(C)]
struct About {
    language: *const u16,
    text: *const u16,
    length: u32,
    map: *const u16,
    from: u32,
}
/// DWRITE_UNDERLINE
#[repr(C)]
struct Underline {
    width: f32,
    thick: f32,
    offset: f32,
    height: f32,
    reading: u32,
    flow: u32,
    language: *const u16,
    measuring: u32,
}
/// DWRITE_STRIKETHROUGH
#[repr(C)]
struct Strike {
    width: f32,
    thick: f32,
    offset: f32,
    reading: u32,
    flow: u32,
    language: *const u16,
    measuring: u32,
}
/// `IDWriteTextRenderer` des Programms
struct Painter {
    object: *mut (),
    context: *mut (),
    /// Matrix und Punkte je Einheit, wenn Schreiblinien auf ganze Bildpunkte fallen sollen
    snap: Option<([f32; 6], f32)>,
}
impl Painter {
    unsafe fn new(object: *mut (), context: *mut ()) -> Painter {
        let mut painter = Painter { object, context, snap: None };
        let (mut is_loose, mut matrix, mut dots) = (0i32, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 1.0f32);
        painter.method::<unsafe extern "system" fn(*mut (), *mut (), *mut i32) -> u32>(3)(object, context, &mut is_loose);
        if is_loose == 0 {
            painter.method::<unsafe extern "system" fn(*mut (), *mut (), *mut [f32; 6]) -> u32>(4)(object, context, &mut matrix);
            painter.method::<unsafe extern "system" fn(*mut (), *mut (), *mut f32) -> u32>(5)(object, context, &mut dots);
            // Gedreht gibt es keine Zeilen von Bildpunkten.
            if matrix[1] == 0.0 && matrix[2] == 0.0 && matrix[3] != 0.0 && dots > 0.0 {
                painter.snap = Some((matrix, dots));
            }
        }
        painter
    }
    unsafe fn method<F: Copy>(&self, number: usize) -> F {
        com::method(self.object as u64, number)
    }
    fn row(&self, y: f32) -> f32 {
        match self.snap {
            Some(([.., scale, _, move_y], dots)) => (truetype::paint::floor((y * scale + move_y) * dots + 0.5) / dots - move_y) / scale,
            None => y,
        }
    }
    /// Rundet einen Abstand auf ganze Bildpunkte.
    fn length(&self, value: f32) -> f32 {
        match self.snap {
            Some(([.., scale, _, _], dots)) => truetype::paint::floor(value * scale.abs() * dots + 0.5) / (dots * scale.abs()),
            None => value,
        }
    }
}
type DrawGlyphs = unsafe extern "system" fn(*mut (), *mut (), f32, f32, u32, *const Run, *const About, *mut ()) -> u32;
type DrawLine<T> = unsafe extern "system" fn(*mut (), *mut (), f32, f32, *const T, *mut ()) -> u32;
type DrawObject = unsafe extern "system" fn(*mut (), *mut (), f32, f32, *mut (), i32, i32, *mut ()) -> u32;
unsafe extern "system" fn draw(this: This<Layout>, context: *mut (), object: *mut (), x: f32, y: f32) -> u32 {
    if object.is_null() {
        return INVALID;
    }
    let own = own!(this);
    let (set, values, parts) = (own.set(), own.values.lock().clone(), own.parts.lock().clone());
    let painter = Painter::new(object, context);
    let measuring = own.gdi.map_or(0, |(_, natural)| if natural { 2 } else { 1 });
    let top = y + own.top(&set);
    let rows: Vec<(&Row, f32, Vec<Segment>)> = set.rows.iter().map(|row| (row, top + row.top + row.base, own.segments(&set, row, false))).collect();
    // Erst alle Zeichen, dann die Bilder und zuletzt die Striche
    for (_, base, segments) in &rows {
        for segment in segments {
            let style = &parts[set.pieces[set.clusters[segment.first].piece].part].style;
            let status = own.draw_piece(&set, segment, &painter, x, painter.row(*base), measuring, style);
            if (status as i32) < 0 {
                return status;
            }
        }
    }
    for (row, base, segments) in &rows {
        let base = painter.row(*base);
        for segment in segments {
            let piece = &set.pieces[set.clusters[segment.first].piece];
            let style = &parts[piece.part].style;
            let (Some(size), Some(inline)) = (piece.object, &style.inline) else { continue };
            let status = painter.method::<DrawObject>(9)(painter.object, context, x + segment.x, base - size.base, inline.raw(), 0, (segment.level % 2).into(), effect_of(style));
            if (status as i32) < 0 {
                return status;
            }
        }
        if let (true, Some(sign), Some(size)) = (row.is_cut, &values.sign, set.sign) {
            let status = painter.method::<DrawObject>(9)(painter.object, context, x + row.left + row.sign_at, base - size.base, sign.raw(), 0, 0, null_mut());
            if (status as i32) < 0 {
                return status;
            }
        }
    }
    for is_under in [true, false] {
        for (_, base, segments) in &rows {
            let status = own.draw_strokes(&set, segments, &parts, &painter, x, *base, measuring, &values, is_under);
            if (status as i32) < 0 {
                return status;
            }
        }
    }
    OK
}
fn effect_of(style: &Style) -> *mut () {
    style.effect.as_ref().map_or(null_mut(), |effect| effect.raw())
}
impl Layout {
    unsafe fn draw_piece(&self, set: &Set, segment: &Segment, painter: &Painter, x: f32, base: f32, measuring: u32, style: &Style) -> u32 {
        let own = &set.clusters[segment.first..segment.last];
        let piece = &set.pieces[own[0].piece];
        let Some(face) = piece.face.as_ref().filter(|_| piece.object.is_none()) else { return OK };
        let (first, end) = (own[0].first as usize, own.iter().map(|cluster| cluster.first + cluster.count).max().unwrap_or(0) as usize);
        let (from, to) = (own[0].from, own[own.len() - 1].from + own[own.len() - 1].length);
        // Ohne Zeichen, etwa bei einem Zeilenende, zählt jede Stelle für sich.
        let map: Vec<u16> = if first == end { (0..(to - from) as u16).collect() } else { own.iter().flat_map(|cluster| (0..cluster.length).map(move |_| cluster.first as u16)).map(|glyph| glyph - first as u16).collect() };
        let name: Vec<u16> = style.language.iter().copied().chain([0]).collect();
        let run = Run { face: face.raw(), size: style.size, count: (end - first) as u32, glyphs: piece.glyphs[first..].as_ptr(), steps: piece.steps[first..].as_ptr(), offsets: piece.offsets[first..].as_ptr(), sideways: 0,
            level: segment.level.into() };
        let about = About { language: name.as_ptr(), text: self.text[from as usize..].as_ptr(), length: to - from, map: map.as_ptr(), from };
        let start = if segment.level % 2 == 1 { segment.x + segment.width } else { segment.x };
        painter.method::<DrawGlyphs>(6)(painter.object, painter.context, x + start, base, measuring, &run, &about, effect_of(style))
    }
    unsafe fn draw_strokes(&self, set: &Set, segments: &[Segment], parts: &[Part], painter: &Painter, x: f32, base: f32, measuring: u32, values: &Values, is_under: bool) -> u32 {
        // Nebeneinander und mit demselben Pinsel: ein Strich. Dicke und Abstand sind der Durchschnitt nach der Breite.
        let mut lines: Vec<(f32, f32, [f32; 3], &Style)> = Vec::new();
        for segment in segments {
            let piece = &set.pieces[set.clusters[segment.first].piece];
            let style = &parts[piece.part].style;
            let Some(face) = piece.face.as_ref().filter(|_| if is_under { style.under } else { style.strike }) else { continue };
            // Unter Leerraum am Ende der Zeile läuft kein Strich.
            if segment.width == 0.0 || segment.is_blank {
                continue;
            }
            let m = face.font.metrics();
            let scale = style.size / f32::from(m.units);
            let (offset, thick) = if is_under { m.underline } else { m.strike };
            let own = [f32::from(thick) * scale, -f32::from(offset) * scale, f32::from(m.capital) * scale];
            match lines.last_mut() {
                Some((x, width, sizes, last)) if (*x + *width - segment.x).abs() < 0.01 && effect_of(last) == effect_of(style) && last.language == style.language => {
                    let all = *width + segment.width;
                    *sizes = [0, 1].map(|i| (sizes[i] * *width + own[i] * segment.width) / all).into_iter().chain([sizes[2].max(own[2])]).collect::<Vec<_>>().try_into().unwrap_or(own);
                    *width = all;
                }
                _ => lines.push((segment.x, segment.width, own, style)),
            }
        }
        for (place, width, [thick, offset, height], style) in lines {
            let name: Vec<u16> = style.language.iter().copied().chain([0]).collect();
            let place = x + place;
            let status = if is_under {
                let line = Underline { width, thick, offset: painter.length(offset), height, reading: values.reading, flow: values.flow, language: name.as_ptr(), measuring };
                painter.method::<DrawLine<Underline>>(7)(painter.object, painter.context, place, painter.row(base), &line, effect_of(style))
            } else {
                // Durchgestrichen wird genau, ohne Rücksicht auf ganze Bildpunkte.
                let line = Strike { width, thick, offset, reading: values.reading, flow: values.flow, language: name.as_ptr(), measuring };
                painter.method::<DrawLine<Strike>>(8)(painter.object, painter.context, place, base, &line, effect_of(style))
            };
            if (status as i32) < 0 {
                return status;
            }
        }
        OK
    }
}

/// DWRITE_LINE_METRICS und die Ergänzung dahinter
#[repr(C)]
struct LineMetrics {
    length: u32,
    blank: u32,
    end: u32,
    height: f32,
    base: f32,
    is_cut: i32,
}
unsafe extern "system" fn lines(this: This<Layout>, target: *mut LineMetrics, room: u32, count: *mut u32) -> u32 {
    let set = own!(this).set();
    count.write(set.rows.len() as u32);
    if set.rows.len() > room as usize {
        return TOO_SMALL;
    }
    for (i, row) in set.rows.iter().enumerate() {
        target.add(i).write(LineMetrics { length: row.length, blank: row.blank, end: row.end, height: row.height, base: row.base, is_cut: row.is_cut.into() });
    }
    OK
}
unsafe extern "system" fn lines_1(this: This<Layout>, target: *mut (LineMetrics, [f32; 2]), room: u32, count: *mut u32) -> u32 {
    let set = own!(this).set();
    count.write(set.rows.len() as u32);
    if set.rows.len() > room as usize {
        return TOO_SMALL;
    }
    for (i, row) in set.rows.iter().enumerate() {
        target.add(i).write((LineMetrics { length: row.length, blank: row.blank, end: row.end, height: row.height, base: row.base, is_cut: row.is_cut.into() }, [0.0; 2]));
    }
    OK
}
/// DWRITE_TEXT_METRICS
#[repr(C)]
struct TextMetrics {
    left: f32,
    top: f32,
    width: f32,
    width_all: f32,
    height: f32,
    room: [f32; 2],
    depth: u32,
    lines: u32,
}
impl Layout {
    unsafe fn metrics(&self) -> TextMetrics {
        let set = self.set();
        // So oft wechselt die Richtung in einer Zeile höchstens.
        let runs = |row| self.segments(&set, row, false).chunk_by(|a, b| a.level == b.level).count() as u32;
        let depth = set.rows.iter().map(runs).max().unwrap_or(1).max(1);
        TextMetrics { left: set.left, top: self.top(&set), width: set.width, width_all: set.width_all, height: set.height, room: *self.room.lock(), depth, lines: set.rows.len() as u32 }
    }
}
unsafe extern "system" fn metrics(this: This<Layout>, target: *mut TextMetrics) -> u32 {
    target.write(own!(this).metrics());
    OK
}
unsafe extern "system" fn metrics_1(this: This<Layout>, target: *mut (TextMetrics, f32)) -> u32 {
    let metrics = own!(this).metrics();
    let height = metrics.height;
    target.write((metrics, height));
    OK
}
/// Wie weit die Umrisse eines Stücks reichen: links, oben, rechts, unten, gemessen von seinem Anfang
unsafe fn ink(face: &Face, size: f32, glyphs: &[u16], steps: &[f32], offsets: &[[f32; 2]], leftward: bool) -> Option<[f32; 4]> {
    let scale = size / f32::from(face.font.units());
    let run = Run { face: null_mut(), size, count: glyphs.len() as u32, glyphs: glyphs.as_ptr(), steps: steps.as_ptr(), offsets: offsets.as_ptr(), sideways: 0, level: leftward.into() };
    // Nachgemachtes Fett wächst auch nach oben.
    let higher = if face.simulations & BOLD != 0 { size / 50.0 } else { 0.0 };
    let mut all: Option<[f32; 4]> = None;
    for (glyph, x, y) in run.places(&face.font) {
        let Some([left, bottom, right, top]) = face.font.bounds(glyph) else { continue };
        let own = [x + f32::from(left) * scale, y - f32::from(top) * scale - higher, x + f32::from(right) * scale, y - f32::from(bottom) * scale];
        if left == right {
            continue;
        }
        all = Some(join(all, own));
    }
    all
}
fn join(all: Option<[f32; 4]>, own: [f32; 4]) -> [f32; 4] {
    all.map_or(own, |all| [all[0].min(own[0]), all[1].min(own[1]), all[2].max(own[2]), all[3].max(own[3])])
}
unsafe extern "system" fn overhang(this: This<Layout>, target: *mut [f32; 4]) -> u32 {
    let own = own!(this);
    let set = own.set();
    let parts = own.parts.lock().clone();
    let (top, room) = (own.top(&set), *own.room.lock());
    let mut all: Option<[f32; 4]> = None;
    for row in &set.rows {
        let base = top + row.top + row.base;
        for segment in own.segments(&set, row, false) {
            let clusters = &set.clusters[segment.first..segment.last];
            let piece = &set.pieces[clusters[0].piece];
            let start = if segment.level % 2 == 1 { segment.x + segment.width } else { segment.x };
            let style = &parts[piece.part].style;
            if let (Some(size), Some(inline)) = (piece.object, &style.inline) {
                let mut over = [0f32; 4];
                inline.method::<unsafe extern "system" fn(*mut (), *mut [f32; 4]) -> u32>(5)(inline.raw(), &mut over);
                let y = base - size.base;
                all = Some(join(all, [segment.x - over[0], y - over[1], segment.x + size.width + over[2], y + size.height + over[3]]));
            } else if let Some(face) = piece.face.as_ref().filter(|_| !piece.glyphs.is_empty()) {
                let (first, end) = (clusters[0].first as usize, clusters.iter().map(|cluster| cluster.first + cluster.count).max().unwrap_or(0) as usize);
                if let Some(ink) = ink(face, style.size, &piece.glyphs[first..end], &piece.steps[first..end], &piece.offsets[first..end], segment.level % 2 == 1) {
                    let mut own_ink = [ink[0] + start, ink[1] + base, ink[2] + start, ink[3] + base];
                    if let Some((dots, _)) = own.gdi {
                        use truetype::paint::{ceil, floor};
                        own_ink = [floor(own_ink[0] * dots), floor(own_ink[1] * dots + 0.5), ceil(own_ink[2] * dots), floor(own_ink[3] * dots + 0.5)].map(|value| value / dots);
                    }
                    all = Some(join(all, own_ink));
                }
            }
        }
        let sign = own.values.lock().sign.clone();
        if let (true, Some(sign), Some(size)) = (row.is_cut, sign, set.sign) {
            let mut over = [0f32; 4];
            sign.method::<unsafe extern "system" fn(*mut (), *mut [f32; 4]) -> u32>(5)(sign.raw(), &mut over);
            let (x, y) = (row.left + row.sign_at, base - size.base);
            all = Some(join(all, [x - over[0], y - over[1], x + size.width + over[2], y + size.height + over[3]]));
        }
    }
    target.write(all.map_or([0.0, 0.0, -room[0], -room[1]], |[left, top, right, bottom]| [-left, -top, right - room[0], bottom - room[1]]));
    OK
}
/// DWRITE_CLUSTER_METRICS
#[repr(C)]
struct ClusterMetrics {
    width: f32,
    length: u16,
    marks: u16,
}
unsafe extern "system" fn clusters(this: This<Layout>, target: *mut ClusterMetrics, room: u32, count: *mut u32) -> u32 {
    let own = own!(this);
    let set = own.set();
    count.write(set.clusters.len() as u32);
    if set.clusters.len() > room as usize {
        return TOO_SMALL;
    }
    for (i, one) in set.clusters.iter().enumerate() {
        // Von „\r\n“ beendet erst das zweite Zeichen die Zeile.
        let is_first_half = own.text[one.from as usize..].starts_with(&[0xd, 0xa]);
        let marks = u16::from(one.may_break || one.must_break) | u16::from(one.is_blank) << 1 | u16::from(one.is_end && !is_first_half) << 2 | u16::from(one.is_hyphen) << 3 | u16::from(set.pieces[one.piece].level % 2 == 1) << 4;
        target.add(i).write(ClusterMetrics { width: one.width, length: one.length as u16, marks });
    }
    OK
}
/// So schmal darf der Absatz werden, ohne ein Wort zu trennen.
unsafe extern "system" fn least_width(this: This<Layout>, target: *mut f32) -> u32 {
    let set = own!(this).set();
    let (mut widest, mut width, mut blank) = (0f32, 0f32, 0f32);
    for one in &set.clusters {
        if one.is_blank { blank += one.width } else { (width, blank) = (width + blank + one.width, 0.0) }
        widest = widest.max(width);
        if one.may_break || one.must_break {
            (width, blank) = (0.0, 0.0);
        }
    }
    target.write(widest);
    OK
}

/// DWRITE_HIT_TEST_METRICS
#[repr(C)]
#[derive(Clone, Copy)]
struct Hit {
    from: u32,
    length: u32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    level: u32,
    is_text: i32,
    is_cut: i32,
}
impl Layout {
    fn hit(&self, set: &Set, number: usize, at: usize, segments: &[Segment]) -> Hit {
        let (row, cluster): (&Row, &Cluster) = (&set.rows[number], &set.clusters[at]);
        let [left, right] = self.place(set, segments, at);
        let piece = &set.pieces[cluster.piece];
        Hit { from: cluster.from, length: cluster.length, left, top: self.top(set) + row.top, width: right - left, height: row.height, level: piece.level.into(), is_text: piece.object.is_none().into(), is_cut: 0 }
    }
    /// Hinter dem Ende einer Zeile
    fn behind(&self, set: &Set, number: usize) -> Hit {
        let row = &set.rows[number];
        let is_leftward = self.values.lock().reading == 1;
        Hit { from: row.from + row.length, length: 0, left: if is_leftward { row.left + row.width - row.width_all } else { row.left + row.width_all }, top: self.top(set) + row.top, width: 0.0, height: row.height,
            level: is_leftward.into(), is_text: 1, is_cut: 0 }
    }
    /// Das Auslassungszeichen steht für alles, was fehlt.
    fn cut(&self, set: &Set, number: usize) -> Option<Hit> {
        let row = &set.rows[number];
        let sign = set.sign.filter(|_| row.is_cut && row.shown < row.tail)?;
        let missing = &set.clusters[row.shown..row.tail];
        Some(Hit { from: missing[0].from, length: missing.iter().map(|cluster| cluster.length).sum(), left: row.left + row.sign_at, top: self.top(set) + row.top + row.base - sign.base, width: sign.width, height: sign.height, level: 0,
            is_text: 0, is_cut: 1 })
    }
}
unsafe extern "system" fn hit_point(this: This<Layout>, x: f32, y: f32, trailing: *mut i32, inside: *mut i32, target: *mut Hit) -> u32 {
    let own = own!(this);
    let set = own.set();
    let y = y - own.top(&set);
    let number = set.rows.iter().position(|row| y < row.top + row.height).unwrap_or(set.rows.len() - 1);
    let row = &set.rows[number];
    let segments = own.segments(&set, row, false);
    let in_row = y >= row.top && y < row.top + row.height;
    if let Some(hit) = own.cut(&set, number).filter(|hit| x >= hit.left && (x < hit.left + hit.width || row.tail == row.last)) {
        trailing.write((x >= hit.left + hit.width / 2.0).into());
        let height = y + own.top(&set) - hit.top;
        inside.write((x < hit.left + hit.width && height >= 0.0 && height < hit.height).into());
        target.write(hit);
        return OK;
    }
    let mut best: Option<(usize, [f32; 2])> = None;
    let shown = |at: &usize| *at < row.shown || *at >= row.tail;
    for at in (row.first..row.last - set.clusters[row.first..row.last].iter().rev().take_while(|cluster| cluster.is_end).count()).filter(shown) {
        let sides = own.place(&set, &segments, at);
        let far = |[left, right]: [f32; 2]| if x < left { left - x } else if x >= right { x - right } else { -1.0 };
        if best.is_none_or(|(_, old)| far(sides) < far(old)) {
            best = Some((at, sides));
        }
    }
    let Some((at, [left, right])) = best else {
        target.write(own.behind(&set, number));
        if set.clusters.get(row.first).is_some_and(|cluster| cluster.is_end) {
            target.write(own.hit(&set, number, row.first, &segments));
        }
        trailing.write(0);
        inside.write(0);
        return OK;
    };
    let is_left = set.pieces[set.clusters[at].piece].level % 2 == 1;
    let second_half = x >= (left + right) / 2.0;
    trailing.write((second_half != is_left).into());
    inside.write((in_row && x >= left && x < right).into());
    target.write(own.hit(&set, number, at, &segments));
    OK
}
unsafe extern "system" fn hit_text(this: This<Layout>, at: u32, trailing: i32, x: *mut f32, y: *mut f32, target: *mut Hit) -> u32 {
    let own = own!(this);
    let set = own.set();
    let found = set.clusters.iter().position(|cluster| at < cluster.from + cluster.length);
    let (hit, side) = match found {
        Some(at) => {
            let number = set.rows.partition_point(|row| row.last <= at).min(set.rows.len() - 1);
            let row = &set.rows[number];
            let hit = own.cut(&set, number).filter(|_| (row.shown..row.tail).contains(&at)).unwrap_or_else(|| own.hit(&set, number, at, &own.segments(&set, row, false)));
            let side = if (trailing != 0) != (hit.level % 2 == 1) { hit.left + hit.width } else { hit.left };
            (hit, side)
        }
        None => {
            let hit = own.behind(&set, set.rows.len() - 1);
            (hit, hit.left)
        }
    };
    x.write(side);
    y.write(hit.top);
    target.write(hit);
    OK
}
unsafe extern "system" fn hit_range(this: This<Layout>, from: u32, length: u32, x: f32, y: f32, target: *mut Hit, room: u32, count: *mut u32) -> u32 {
    let own = own!(this);
    let set = own.set();
    let to = from.saturating_add(length);
    let mut all: Vec<Hit> = Vec::new();
    for (number, row) in set.rows.iter().enumerate() {
        let segments = own.segments(&set, row, false);
        let start = all.len();
        for segment in &segments {
            for at in segment.first..segment.last {
                let cluster = &set.clusters[at];
                if cluster.from >= to || cluster.from + cluster.length <= from {
                    continue;
                }
                let hit = own.hit(&set, number, at, &segments);
                match all[start..].last_mut() {
                    // Nebeneinander und gleicher Art: ein Kasten
                    Some(last) if last.level == hit.level && last.is_text == hit.is_text && (last.from + last.length == hit.from || hit.from + hit.length == last.from) => {
                        let right = (last.left + last.width).max(hit.left + hit.width);
                        last.left = last.left.min(hit.left);
                        last.width = right - last.left;
                        last.from = last.from.min(hit.from);
                        last.length += hit.length;
                    }
                    _ => all.push(hit),
                }
            }
        }
    }
    if all.is_empty() {
        let mut one: core::mem::MaybeUninit<Hit> = core::mem::MaybeUninit::uninit();
        let (mut side, mut top) = (0.0, 0.0);
        hit_text(this, from, 0, &mut side, &mut top, one.as_mut_ptr());
        let hit = one.assume_init();
        all.push(Hit { left: side, width: 0.0, length: 0, ..hit });
    }
    count.write(all.len() as u32);
    if all.len() > room as usize {
        return TOO_SMALL;
    }
    for (i, hit) in all.iter().enumerate() {
        target.add(i).write(Hit { left: hit.left + x, top: hit.top + y, ..*hit });
    }
    OK
}

/// Drei Punkte am Ende einer gekürzten Zeile
pub struct Sign {
    style: Style,
    face: Ref<Face>,
    glyph: u16,
    width: f32,
}
kind!(Sign, [INLINE], 7, [sign_draw, sign_size, sign_overhang, sign_breaks]);
impl Sign {
    pub unsafe fn create(system: Ref<Collection>, format: *mut ()) -> Result<Ref<Sign>, u32> {
        let style = Style::of(&Format::read(format).ok_or(INVALID)?);
        let face = set::plain_face(&style, &system).ok_or(com::FAILED)?;
        let glyph = face.font.glyph(0x2026);
        let width = f32::from(face.font.step(glyph).0) * style.size / f32::from(face.font.units());
        Ok(Ref::new(Sign { style, face, glyph, width }))
    }
}
unsafe extern "system" fn sign_draw(this: This<Sign>, context: *mut (), painter: *mut (), x: f32, y: f32, _sideways: i32, leftward: i32, effect: *mut ()) -> u32 {
    if painter.is_null() {
        return INVALID;
    }
    let own = &(*this).inner;
    let painter = Painter::new(painter, context);
    let name: Vec<u16> = own.style.language.iter().copied().chain([0]).collect();
    let (text, map) = ([0x2026u16], [0u16]);
    let run = Run { face: own.face.raw(), size: own.style.size, count: 1, glyphs: &own.glyph, steps: &own.width, offsets: null(), sideways: 0, level: (leftward != 0).into() };
    let about = About { language: name.as_ptr(), text: text.as_ptr(), length: 1, map: map.as_ptr(), from: 0 };
    let x = if leftward != 0 { x + own.width } else { x };
    painter.method::<DrawGlyphs>(6)(painter.object, context, x, painter.row(y), 0, &run, &about, effect)
}
unsafe extern "system" fn sign_size(this: This<Sign>, target: *mut ObjectSize) -> u32 {
    let own = &(*this).inner;
    target.write(ObjectSize { width: own.width, height: 0.0, base: 0.0, sideways: 0 });
    OK
}
unsafe extern "system" fn sign_overhang(this: This<Sign>, target: *mut [f32; 4]) -> u32 {
    let own = &(*this).inner;
    let ink = ink(&own.face, own.style.size, &[own.glyph], &[own.width], &[[0.0; 2]], false).unwrap_or_default();
    target.write([-ink[0], -ink[1], ink[2] - own.width, ink[3]]);
    OK
}
unsafe extern "system" fn sign_breaks(_this: This<Sign>, before: *mut u32, after: *mut u32) -> u32 {
    before.write(0);
    after.write(0);
    OK
}
