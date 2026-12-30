// SPDX-License-Identifier: GPL-2.0-or-later
//! Sammlungen von Schriften: Familien, ihre Schnitte und deren Namen
use crate::{face::{ranges, Face, FontMetrics, FontMetrics1, BOLD, OBLIQUE}, file::File, sets::{Reference, Set, HERE}};
use com::{kind, object::{Ref, This}};
use alloc::vec::Vec;
use base::text::slice;
use client::{kernel32::*, NO_HANDLE};
use com::{guid, Guid, INVALID, OK};
use core::{ptr::null_mut, sync::atomic::{AtomicBool, Ordering::Relaxed}};

const COLLECTION: Guid = guid(0xa84c_ee02, 0x3eea, 0x4eee, [0xa8, 0x27, 0x87, 0xc1, 0xa0, 0x2a, 0x0f, 0xcc]);
const COLLECTION_1: Guid = guid(0x5358_5141, 0xd9f8, 0x4095, [0x83, 0x21, 0xd7, 0x3c, 0xf6, 0xbd, 0x11, 0x6c]);
const LIST_1: Guid = guid(0xda20_d8ef, 0x812a, 0x4c43, [0x98, 0x02, 0x62, 0xec, 0x4a, 0xbd, 0x7a, 0xde]);
const FAMILY_1: Guid = guid(0xda20_d8ef, 0x812a, 0x4c43, [0x98, 0x02, 0x62, 0xec, 0x4a, 0xbd, 0x7a, 0xdf]);
const LIST: Guid = guid(0x1a0d_8438, 0x1d97, 0x4ec1, [0xae, 0xf9, 0xa2, 0xfb, 0x86, 0xed, 0x6a, 0xcb]);
const FAMILY: Guid = guid(0xda20_d8ef, 0x812a, 0x4c43, [0x98, 0x02, 0x62, 0xec, 0x4a, 0xbd, 0x7a, 0xdd]);
const FONT: Guid = guid(0xacd1_6696, 0x8c14, 0x4f5d, [0x87, 0x7e, 0xfe, 0x3f, 0xc1, 0xd3, 0x27, 0x37]);
const FONT_1: Guid = guid(0xacd1_6696, 0x8c14, 0x4f5d, [0x87, 0x7e, 0xfe, 0x3f, 0xc1, 0xd3, 0x27, 0x38]);
/// Das ist auch die Nummer von `IDWriteFont3`.
const FONT_2: Guid = guid(0x2974_8ed6, 0x8c9c, 0x4a6a, [0xbe, 0x0b, 0xd9, 0x12, 0xe8, 0x53, 0x89, 0x44]);
const STRINGS: Guid = guid(0x0825_6209, 0x099a, 0x4b34, [0xb8, 0x6d, 0xc2, 0x2b, 0x11, 0x0e, 0x77, 0x71]);
const NO_FONT: u32 = 0x8898_5002;
const NOWHERE: u32 = u32::MAX;

type Names = Vec<(&'static str, Vec<u16>)>;

/// Ein Schnitt
struct Cut {
    face: Ref<Face>,
    weight: u16,
    stretch: u16,
    italic: bool,
}
struct Group {
    names: Names,
    cuts: Vec<Cut>,
}
pub struct Collection {
    groups: Vec<Group>,
    /// So viele Familien am Ende findet nur, wer nach ihrem Namen fragt.
    hidden: usize,
}
kind!(Collection, [COLLECTION, COLLECTION_1], 9, [collection_count, collection_family, collection_find, collection_font, collection_set, collection_family]);

/// Namen einer Schrift, der erste vorhandene aus `numbers`
fn names(face: &Face, numbers: &[u16]) -> Names {
    let found = numbers.iter().map(|&number| face.font.names(number)).find(|names| !names.is_empty()).unwrap_or_default();
    let mut names: Names = Vec::new();
    for (language, text) in found {
        if let Some(known) = LANGUAGES.iter().find(|known| known.0 == language) {
            names.push((known.1, text));
        } else if names.is_empty() {
            names.push(("en-us", text));
        }
    }
    names
}
/// Kürzel einer Sprache, die niemand eingestellt hat. Windows nimmt es für Prüftexte.
const NO_LANGUAGE: &str = "qps-ploc";
/// Zweitnamen einer Familie. Unsere eigenen Schriften nennen so die Namen, die Programme fest eingebaut haben, siehe `schriftnamen.py`. Sie stehen
/// unter einer Sprache, die Windows für eigene Zwecke freihält.
pub fn others(face: &Face) -> impl Iterator<Item = Vec<u16>> {
    const OWN_LANGUAGE: u16 = 0x200;
    let names = FAMILY_NAMES.iter().map(|&number| face.font.names(number)).find(|names| !names.is_empty()).unwrap_or_default();
    names.into_iter().filter(|name| name.0 & 0x3ff == OWN_LANGUAGE).map(|name| name.1)
}
const FAMILY_NAMES: [u16; 3] = [21, 16, 1];
const FACE_NAMES: [u16; 3] = [22, 17, 2];
fn lower(c: u16) -> u16 {
    char::from_u32(c.into()).and_then(|c| c.to_lowercase().next()).and_then(|c| u16::try_from(u32::from(c)).ok()).unwrap_or(c)
}
pub fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&a, &b)| lower(a) == lower(b))
}
const fn wide<const LENGTH: usize>(text: &str) -> [u16; LENGTH] {
    let mut wide = [0; LENGTH];
    let mut at = 0;
    while at < LENGTH {
        wide[at] = text.as_bytes()[at] as u16;
        at += 1;
    }
    wide
}
/// Chrome fragt fest nach der ersten und bekommt dann die zweite. Beim Durchzählen der installierten Schriften fehlt sie mit Absicht: Firefox sucht
/// nur dort, kann ihre Bilder aber nicht zeichnen und malte statt seiner eigenen Emojis schwarze Kästen. Chrome sieht danach in der Tabelle der Schrift nach, ob
/// sie wirklich so heißt. Dort steht der Name, aber erst, wenn jemand nach ihm gefragt hat, siehe `WANTED`.
const EMOJIS: ([u16; 14], [u16; 16]) = (wide("Segoe UI Emoji"), wide("Noto Color Emoji"));
/// Hat das Programm nach dem Namen von Windows für die Emojis gefragt?
pub static WANTED: AtomicBool = AtomicBool::new(false);
impl Collection {
    pub fn family(&self, name: &[u16]) -> Option<usize> {
        let find = |name: &[u16]| self.groups.iter().position(|group| group.names.iter().any(|known| same(&known.1, name)));
        find(name).or_else(|| {
            let found = if same(name, &EMOJIS.0) { find(&EMOJIS.1) } else { None };
            WANTED.fetch_or(found.is_some(), Relaxed);
            found
        })
    }
    pub unsafe fn of(files: impl IntoIterator<Item = Ref<File>>) -> Ref<Collection> {
        Collection::with(Collection::open(files))
    }
    unsafe fn open(files: impl IntoIterator<Item = Ref<File>>) -> impl Iterator<Item = Ref<Face>> {
        files.into_iter().flat_map(|file| {
            let count = file.data().ok().and_then(|data| truetype::count(&data)).unwrap_or(0);
            (0..count.min(256)).filter_map(move |index| Face::open(file.clone(), index, 0).ok())
        })
    }
    /// Alle Schnitte, eine Familie nach der anderen
    pub fn faces(&self) -> impl Iterator<Item = &Ref<Face>> {
        self.groups.iter().flat_map(|group| group.cuts.iter().map(|cut| &cut.face))
    }
    pub fn with(faces: impl IntoIterator<Item = Ref<Face>>) -> Ref<Collection> {
        Ref::new(Collection { groups: Collection::groups(faces), hidden: 0 })
    }
    fn groups(faces: impl IntoIterator<Item = Ref<Face>>) -> Vec<Group> {
        let mut groups: Vec<Group> = Vec::new();
        for face in faces {
            let names = names(&face, &FAMILY_NAMES);
            let (weight, stretch, italic) = face.font.style();
            let Some(first) = names.first() else { continue };
            let cut = Cut { face, weight, stretch, italic };
            match groups.iter_mut().find(|group| group.names.iter().any(|name| same(&name.1, &first.1))) {
                Some(group) => group.cuts.push(cut),
                None => groups.push(Group { names, cuts: Vec::from([cut]) }),
            }
        }
        // Eine Schrift, die wirklich so heißt, geht vor.
        for at in 0..groups.len() {
            for name in others(&groups[at].cuts[0].face).collect::<Vec<_>>() {
                if !groups.iter().any(|group| group.names.iter().any(|known| same(&known.1, &name))) {
                    groups[at].names.push((NO_LANGUAGE, name));
                }
            }
        }
        groups.sort_by_cached_key(|group| group.names[0].1.iter().map(|&c| lower(c)).collect::<Vec<_>>());
        for group in &mut groups {
            group.cuts.sort_by_key(|cut| (cut.stretch, cut.weight, cut.italic));
        }
        groups
    }
    /// Alle Dateien in `C:\Windows\Fonts`
    pub unsafe fn system() -> Ref<Collection> {
        const FOLDER: &str = r"C:\Windows\Fonts\";
        let path = |name: &[u16]| FOLDER.encode_utf16().chain(name.iter().copied()).chain([0]).collect::<Vec<u16>>();
        let mut found = client::Found::EMPTY;
        let search = FindFirstFileW(path(&[b'*'.into()]).as_ptr(), &mut found);
        let mut files = Vec::new();
        if search != NO_HANDLE {
            loop {
                let name = found.name();
                let ending: Vec<u16> = name[name.len().saturating_sub(4)..].iter().map(|&c| lower(c)).collect();
                if [".ttf", ".ttc", ".otf", ".otc"].iter().any(|known| known.encode_utf16().eq(ending.iter().copied())) {
                    files.push(File::at(path(name).as_ptr(), Some(found.written())));
                }
                if FindNextFileW(search, &mut found) == 0 {
                    break;
                }
            }
            FindClose(search);
        }
        let mut groups = Collection::groups(Collection::open(files));
        let is_emoji = |group: &Group| group.names.iter().any(|name| same(&name.1, &EMOJIS.1));
        groups.sort_by_key(is_emoji);
        let hidden = groups.iter().filter(|group| is_emoji(group)).count();
        Ref::new(Collection { groups, hidden })
    }
}
/// Auswählen in einer Sammlung. Die Ergebnisse halten sie fest, darum braucht es den Zeiger darauf.
pub trait Choice {
    /// Alle Schnitte einer Familie, die passendsten zuerst
    fn sorted(&self, name: &[u16], wish: (u32, u32, u32)) -> Vec<Ref<Face>>;
    fn font_of(&self, family: usize, wish: (u32, u32, u32)) -> Ref<FontObject>;
    /// Erste Familie mit diesem Zeichen, darin der Schnitt, der am besten passt. Symbolschriften nur, wenn es sonst keine hat, und bunte zuletzt:
    /// Die haben auch Ziffern und das Leerzeichen. Mit `colored` kommen sie zuerst.
    fn covering(&self, code: u32, wish: (u32, u32, u32), colored: bool) -> Option<Ref<FontObject>>;
}
impl Choice for Ref<Collection> {
    fn sorted(&self, name: &[u16], (weight, stretch, style): (u32, u32, u32)) -> Vec<Ref<Face>> {
        let Some(index) = self.family(name) else { return Vec::new() };
        let order = Family { from: self.clone(), index }.sorted(weight, stretch, style);
        order.into_iter().map(|(cut, _)| self.groups[index].cuts[cut].face.clone()).collect()
    }
    fn font_of(&self, family: usize, (weight, stretch, style): (u32, u32, u32)) -> Ref<FontObject> {
        let family = Family { from: self.clone(), index: family };
        // Jede Familie hat mindestens einen Schnitt.
        family.font(family.sorted(weight, stretch, style)[0])
    }
    fn covering(&self, code: u32, wish: (u32, u32, u32), colored: bool) -> Option<Ref<FontObject>> {
        let has = |test: fn(&Cut) -> bool| self.groups.iter().position(|group| group.cuts.iter().any(|cut| test(cut) && cut.face.font.glyph(code) != 0));
        let colors = || has(|cut| cut.face.font.has_images());
        let family = if colored { colors() } else { None };
        family.or_else(|| has(|cut| !cut.face.font.has_images() && !cut.face.font.is_symbol())).or_else(|| has(|cut| !cut.face.font.has_images())).or_else(colors)
            .map(|family| self.font_of(family, wish))
    }
}
unsafe extern "system" fn collection_count(this: This<Collection>) -> u32 {
    let all = &(*this).inner;
    (all.groups.len() - all.hidden) as u32
}
unsafe extern "system" fn collection_family(this: This<Collection>, index: u32, result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    if index as usize >= (*this).inner.groups.len() {
        return INVALID;
    }
    Ref::new(Family { from: Ref::of(this), index: index as usize }).give(result)
}
unsafe extern "system" fn collection_find(this: This<Collection>, name: *const u16, index: *mut u32, exists: *mut i32) -> u32 {
    let found = (*this).inner.family(slice(name));
    index.write(found.map_or(NOWHERE, |at| at as u32));
    exists.write(found.is_some().into());
    OK
}
unsafe extern "system" fn collection_font(this: This<Collection>, face: *mut (), result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    let Some(face) = Ref::<Face>::known(face) else { return INVALID };
    let is = |cut: &Cut| cut.face.index == face.index && cut.face.file.key == face.file.key && cut.face.file.loader.raw() == face.file.loader.raw();
    for (group, all) in (*this).inner.groups.iter().enumerate() {
        if let Some(cut) = all.cuts.iter().position(is) {
            return Ref::new(FontObject { from: Ref::of(this), group, cut, simulations: face.simulations }).give(result);
        }
    }
    NO_FONT
}

unsafe extern "system" fn collection_set(this: This<Collection>, result: *mut *mut ()) -> u32 {
    Set::of(&Ref::of(this)).give(result)
}

pub struct Family {
    from: Ref<Collection>,
    index: usize,
}
kind!(Family, [LIST, FAMILY, FAMILY_1], 12, [family_collection, family_count, family_font, family_names, family_match, family_matches, family_locality, family_font, family_reference]);
impl Family {
    fn group(&self) -> &Group {
        &self.from.groups[self.index]
    }
    /// Schnitte, die besten zuerst: erst die Breite, dann ob schräg, dann die Stärke
    fn sorted(&self, weight: u32, stretch: u32, style: u32) -> Vec<(usize, u32)> {
        let cuts = &self.group().cuts;
        let far = |cut: &Cut| {
            let own = u32::from(cut.weight);
            // Bei gleichem Abstand gewinnt für dünne Wünsche das Dünnere, für kräftige das Kräftigere.
            let wrong_side = (own < weight) == (weight >= 500);
            (u32::from(cut.stretch).abs_diff(stretch), cut.italic != (style != 0), own.abs_diff(weight), wrong_side)
        };
        let mut order: Vec<usize> = (0..cuts.len()).collect();
        order.sort_by_key(|&at| far(&cuts[at]));
        order.into_iter().map(|at| {
            let bold = if weight >= 600 && cuts[at].weight < 550 { BOLD } else { 0 };
            (at, bold | if style != 0 && !cuts[at].italic { OBLIQUE } else { 0 })
        }).collect()
    }
    fn font(&self, (cut, simulations): (usize, u32)) -> Ref<FontObject> {
        Ref::new(FontObject { from: self.from.clone(), group: self.index, cut, simulations })
    }
}
unsafe extern "system" fn family_collection(this: This<Family>, result: *mut *mut ()) -> u32 {
    (*this).inner.from.clone().give(result)
}
unsafe extern "system" fn family_count(this: This<Family>) -> u32 {
    (*this).inner.group().cuts.len() as u32
}
unsafe extern "system" fn family_font(this: This<Family>, index: u32, result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    if index as usize >= (*this).inner.group().cuts.len() {
        return INVALID;
    }
    (*this).inner.font((index as usize, 0)).give(result)
}
unsafe extern "system" fn family_names(this: This<Family>, result: *mut *mut ()) -> u32 {
    Ref::new(Strings((*this).inner.group().names.clone())).give(result)
}
unsafe extern "system" fn family_match(this: This<Family>, weight: u32, stretch: u32, style: u32, result: *mut *mut ()) -> u32 {
    let family = &(*this).inner;
    // Jede Familie hat mindestens einen Schnitt.
    family.font(family.sorted(weight, stretch, style)[0]).give(result)
}
unsafe extern "system" fn family_matches(this: This<Family>, weight: u32, stretch: u32, style: u32, result: *mut *mut ()) -> u32 {
    let family = &(*this).inner;
    let fonts = family.sorted(weight, stretch, style).into_iter().map(|one| family.font(one)).collect();
    Ref::new(FontList { from: family.from.clone(), fonts }).give(result)
}
/// 0: So viele gibt es nicht.
unsafe extern "system" fn family_locality(this: This<Family>, index: u32) -> u32 {
    if index < family_count(this) { HERE } else { 0 }
}
unsafe extern "system" fn family_reference(this: This<Family>, index: u32, result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    (*this).inner.group().cuts.get(index as usize).map_or(INVALID, |cut| Reference::of(&cut.face).give(result))
}
pub struct FontList {
    from: Ref<Collection>,
    fonts: Vec<Ref<FontObject>>,
}
kind!(FontList, [LIST, LIST_1], 9, [list_collection, list_count, list_font, list_locality, list_font, list_reference]);
unsafe extern "system" fn list_collection(this: This<FontList>, result: *mut *mut ()) -> u32 {
    (*this).inner.from.clone().give(result)
}
unsafe extern "system" fn list_count(this: This<FontList>) -> u32 {
    (*this).inner.fonts.len() as u32
}
unsafe extern "system" fn list_font(this: This<FontList>, index: u32, result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    match (&(*this).inner.fonts).get(index as usize) {
        Some(font) => font.clone().give(result),
        None => INVALID,
    }
}
unsafe extern "system" fn list_locality(this: This<FontList>, index: u32) -> u32 {
    if index < list_count(this) { HERE } else { 0 }
}
unsafe extern "system" fn list_reference(this: This<FontList>, index: u32, result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    (&(*this).inner.fonts).get(index as usize).map_or(INVALID, |font| font.reference().give(result))
}

pub struct FontObject {
    from: Ref<Collection>,
    group: usize,
    cut: usize,
    simulations: u32,
}
kind!(FontObject, [FONT, FONT_1, FONT_2], 24, [font_family, font_weight, font_stretch, font_style, font_symbol, font_names, font_strings, font_simulations, font_metrics,
    font_has, font_face, font_metrics_1, font_panose, font_ranges, font_fixed, font_color,
    font_face, font_equals, font_reference, font_has_3, font_locality]);
impl FontObject {
    pub fn has(&self, code: u32) -> bool {
        self.cut().face.font.glyph(code) != 0
    }
    fn reference(&self) -> Ref<Reference> {
        let face = &self.cut().face;
        Reference::new(face.file.clone(), face.index, self.simulations)
    }
    pub fn is_colored(&self) -> bool {
        self.cut().face.font.has_images()
    }
    /// Dieselbe Schrift, auch wenn es zwei Objekte dafür gibt
    pub fn is(&self, other: &FontObject) -> bool {
        (self.from.raw(), self.group, self.cut, self.simulations) == (other.from.raw(), other.group, other.cut, other.simulations)
    }
    pub fn family_name(&self) -> &[u16] {
        // Jede Familie hat mindestens einen Namen.
        &self.from.groups[self.group].names[0].1
    }
    pub fn weight(&self) -> u32 {
        if self.simulations & BOLD != 0 { 700 } else { self.cut().weight.into() }
    }
    pub fn is_italic(&self) -> bool {
        self.cut().italic || self.simulations & OBLIQUE != 0
    }
    pub fn is_in(&self, collection: &Ref<Collection>) -> bool {
        self.from.raw() == collection.raw()
    }
    pub unsafe fn open(&self) -> Result<Ref<Face>, u32> {
        let face = &self.cut().face;
        if self.simulations == 0 { Ok(face.clone()) } else { Face::open(face.file.clone(), face.index, self.simulations) }
    }
    fn cut(&self) -> &Cut {
        &self.from.groups[self.group].cuts[self.cut]
    }
}
unsafe extern "system" fn font_family(this: This<FontObject>, result: *mut *mut ()) -> u32 {
    let font = &(*this).inner;
    Ref::new(Family { from: font.from.clone(), index: font.group }).give(result)
}
unsafe extern "system" fn font_weight(this: This<FontObject>) -> u32 {
    (*this).inner.weight()
}
unsafe extern "system" fn font_stretch(this: This<FontObject>) -> u32 {
    (*this).inner.cut().stretch.into()
}
/// 0 = gerade, 1 = schräg gestellt, 2 = kursiv
unsafe extern "system" fn font_style(this: This<FontObject>) -> u32 {
    let font = &(*this).inner;
    if font.cut().italic { 2 } else { (font.simulations & OBLIQUE != 0).into() }
}
unsafe extern "system" fn font_symbol(this: This<FontObject>) -> i32 {
    (*this).inner.cut().face.font.is_symbol().into()
}
unsafe extern "system" fn font_names(this: This<FontObject>, result: *mut *mut ()) -> u32 {
    Strings::cut(&(*this).inner.cut().face).give(result)
}
/// DWRITE_INFORMATIONAL_STRING_ID: welche Nummern in der Schrift dazugehören
const TEXTS: [&[u16]; 20] = [&[], &[0], &[5], &[7], &[8], &[9], &[12], &[10], &[11], &[13], &[14], &[1], &[2], &[16, 1], &[17, 2], &[19], &[4], &[6], &[20], &FAMILY_NAMES];
unsafe extern "system" fn font_strings(this: This<FontObject>, id: u32, result: *mut *mut (), exists: *mut i32) -> u32 {
    Strings::about(&(*this).inner.cut().face, id, result, exists)
}
unsafe extern "system" fn font_simulations(this: This<FontObject>) -> u32 {
    (*this).inner.simulations
}
unsafe extern "system" fn font_metrics(this: This<FontObject>, target: *mut FontMetrics) {
    target.write(FontMetrics::of(&(*this).inner.cut().face.font.metrics()));
}
unsafe extern "system" fn font_metrics_1(this: This<FontObject>, target: *mut FontMetrics1) {
    target.write(FontMetrics1::of(&(*this).inner.cut().face.font.metrics()));
}
unsafe extern "system" fn font_has(this: This<FontObject>, code: u32, exists: *mut i32) -> u32 {
    exists.write(((*this).inner.cut().face.font.glyph(code) != 0).into());
    OK
}
unsafe extern "system" fn font_face(this: This<FontObject>, result: *mut *mut ()) -> u32 {
    let font = &(*this).inner;
    match font.open() {
        Ok(face) => face.give(result),
        Err(status) => {
            result.write(null_mut());
            status
        }
    }
}
unsafe extern "system" fn font_panose(this: This<FontObject>, target: *mut [u8; 10]) {
    target.write((*this).inner.cut().face.font.panose());
}
unsafe extern "system" fn font_ranges(this: This<FontObject>, room: u32, target: *mut (u32, u32), count: *mut u32) -> u32 {
    ranges(&(*this).inner.cut().face.font, room, target, count)
}
unsafe extern "system" fn font_fixed(this: This<FontObject>) -> i32 {
    (*this).inner.cut().face.font.is_fixed().into()
}
unsafe extern "system" fn font_color(this: This<FontObject>) -> i32 {
    (*this).inner.is_colored().into()
}
unsafe extern "system" fn font_equals(this: This<FontObject>, other: *mut ()) -> i32 {
    Ref::<FontObject>::known(other).is_some_and(|other| (*this).inner.is(&other)).into()
}
unsafe extern "system" fn font_reference(this: This<FontObject>, result: *mut *mut ()) -> u32 {
    (*this).inner.reference().give(result)
}
unsafe extern "system" fn font_has_3(this: This<FontObject>, code: u32) -> i32 {
    (*this).inner.has(code).into()
}
unsafe extern "system" fn font_locality(_this: This<FontObject>) -> u32 {
    HERE
}

/// Texte in mehreren Sprachen
pub struct Strings(Names);
impl Strings {
    pub fn plain(text: &str) -> Strings {
        Strings(Vec::from([("", text.encode_utf16().collect())]))
    }
    pub fn numbered(face: &Face, numbers: &[u16]) -> Strings {
        Strings(names(face, numbers))
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn has(&self, wanted: &[u16]) -> bool {
        self.0.iter().any(|name| same(&name.1, wanted))
    }
    pub fn family(face: &Face) -> Ref<Strings> {
        Ref::new(Strings(names(face, &FAMILY_NAMES)))
    }
    pub fn cut(face: &Face) -> Ref<Strings> {
        Ref::new(Strings(names(face, &FACE_NAMES)))
    }
    pub unsafe fn about(face: &Face, id: u32, result: *mut *mut (), exists: *mut i32) -> u32 {
        result.write(null_mut());
        let found = TEXTS.get(id as usize).map(|numbers| names(face, numbers)).filter(|names| !names.is_empty());
        exists.write(found.is_some().into());
        found.map_or(OK, |names| Ref::new(Strings(names)).give(result))
    }
}
kind!(Strings, [STRINGS], 9, [strings_count, strings_find, strings_language_length, strings_language, strings_length, strings_text]);
unsafe extern "system" fn strings_count(this: This<Strings>) -> u32 {
    (*this).inner.0.len() as u32
}
unsafe extern "system" fn strings_find(this: This<Strings>, language: *const u16, index: *mut u32, exists: *mut i32) -> u32 {
    let wanted = slice(language);
    let found = (*this).inner.0.iter().position(|one| same(&one.0.encode_utf16().collect::<Vec<_>>(), wanted));
    index.write(found.map_or(NOWHERE, |at| at as u32));
    exists.write(found.is_some().into());
    OK
}
unsafe extern "system" fn strings_language_length(this: This<Strings>, index: u32, length: *mut u32) -> u32 {
    let one = (&(*this).inner.0).get(index as usize);
    length.write(one.map_or(NOWHERE, |one| one.0.len() as u32));
    if one.is_some() { OK } else { INVALID }
}
unsafe extern "system" fn strings_language(this: This<Strings>, index: u32, target: *mut u16, room: u32) -> u32 {
    copy((&(*this).inner.0).get(index as usize).map(|one| one.0.encode_utf16().collect()), target, room)
}
unsafe extern "system" fn strings_length(this: This<Strings>, index: u32, length: *mut u32) -> u32 {
    let one = (&(*this).inner.0).get(index as usize);
    length.write(one.map_or(NOWHERE, |one| one.1.len() as u32));
    if one.is_some() { OK } else { INVALID }
}
unsafe extern "system" fn strings_text(this: This<Strings>, index: u32, target: *mut u16, room: u32) -> u32 {
    copy((&(*this).inner.0).get(index as usize).map(|one| one.1.clone()), target, room)
}
unsafe fn copy(text: Option<Vec<u16>>, target: *mut u16, room: u32) -> u32 {
    let Some(text) = text else { return INVALID };
    if target.is_null() || text.len() >= room as usize {
        return crate::face::TOO_SMALL;
    }
    core::ptr::copy_nonoverlapping(text.as_ptr(), target, text.len());
    target.add(text.len()).write(0);
    OK
}
/// Sprachen, in denen Schriften ihre Namen nennen
const LANGUAGES: [(u16, &str); 40] = [(0x409, "en-us"), (0x809, "en-gb"), (0x407, "de-de"), (0x807, "de-ch"), (0xc07, "de-at"), (0x40c, "fr-fr"), (0xc0c, "fr-ca"),
    (0x410, "it-it"), (0x40a, "es-es_tradnl"), (0xc0a, "es-es"), (0x80a, "es-mx"), (0x416, "pt-br"), (0x816, "pt-pt"), (0x413, "nl-nl"), (0x41d, "sv-se"),
    (0x406, "da-dk"), (0x414, "nb-no"), (0x40b, "fi-fi"), (0x415, "pl-pl"), (0x405, "cs-cz"), (0x41b, "sk-sk"), (0x40e, "hu-hu"), (0x424, "sl-si"),
    (0x418, "ro-ro"), (0x41a, "hr-hr"), (0x408, "el-gr"), (0x41f, "tr-tr"), (0x419, "ru-ru"), (0x422, "uk-ua"), (0x402, "bg-bg"), (0x40d, "he-il"),
    (0x401, "ar-sa"), (0x411, "ja-jp"), (0x412, "ko-kr"), (0x804, "zh-cn"), (0x404, "zh-tw"), (0xc04, "zh-hk"), (0x42a, "vi-vn"), (0x42d, "eu-es"), (0x403, "ca-es")];
