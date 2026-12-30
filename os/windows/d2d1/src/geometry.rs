// SPDX-License-Identifier: GPL-2.0-or-later
//! `ID2D1Geometry` in allen sechs Arten und die Senke, in die ein Programm seinen Pfad schreibt
use crate::{area, factory::*, math::*, path::*, raster::Edge, stroke, style, WRONG_FACTORY, WRONG_STATE};
use alloc::vec::Vec;
use com::{guid, kind, object::{Kind, Ref, This}, Guid, INVALID, OK};
use core::{cell::{Cell, RefCell}, ptr::null_mut};

const fn own(first: u32) -> Guid {
    guid(first, 0x12e2, 0x11dc, [0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9])
}
const GEOMETRY: Guid = own(0x2cd9_06a1);
const SIMPLE_SINK: Guid = own(0x2cd9_069e);
const SINK: Guid = own(0x2cd9_069f);

/// Der Pfad eines Programms, solange und nachdem es ihn schreibt
#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Fresh,
    Open,
    Done,
    Broken,
}
pub struct Draft {
    stage: Cell<Stage>,
    path: RefCell<Path>,
    segments: Cell<u32>,
}
enum Form {
    Rectangle([f32; 4]),
    Rounded([f32; 6]),
    Ellipse([f32; 4]),
    Group(u32, Vec<Ref<PathShape>>),
    Moved(Ref<PathShape>, [f32; 6]),
    Path(Draft),
}
pub struct Shape {
    factory: Ref<Factory>,
    form: Form,
}
impl Shape {
    /// Der Umriss, wenn er fertig ist
    fn outline(&self) -> Result<Path, u32> {
        Ok(match &self.form {
            Form::Rectangle(area) => Path::rectangle(area.map(f64::from)),
            Form::Rounded(about) => {
                let [left, top, right, bottom, x, y] = about.map(f64::from);
                Path::rounded([left, top, right, bottom], x, y)
            }
            Form::Ellipse(about) => Path::ellipse(about.map(f64::from)),
            Form::Group(winding, parts) => {
                let mut all = Path { figures: Vec::new(), winding: *winding == 1 };
                for part in parts {
                    all.figures.append(&mut part.0.outline()?.figures);
                }
                all
            }
            Form::Moved(source, matrix) => source.0.outline()?.moved(&M(matrix.map(f64::from))),
            Form::Path(draft) => {
                if draft.stage.get() != Stage::Done {
                    return Err(WRONG_STATE);
                }
                draft.path.borrow().clone()
            }
        })
    }
    /// Das Rechteck, wenn die Form eins ist
    pub fn rectangle(&self) -> Option<[f32; 4]> {
        if let Form::Rectangle(area) = &self.form { Some(*area) } else { None }
    }
}
// Alle Arten sehen im Speicher gleich aus und unterscheiden sich nur in der Tabelle. `PathShape` steht deshalb auch für eine beliebige.
macro_rules! shapes {
    ($($name:ident $guid:literal $count:literal [$($more:expr),*];)*) => { $(
        #[repr(transparent)]
        pub struct $name(pub Shape);
        kind!($name, [RESOURCE, GEOMETRY, own($guid)], $count, [any_factory, bounds, wide_bounds, stroke_contains, fill_contains, compare, simplify, tessellate, combine, outline,
            size, length, point_at, widen_into $(, $more)*]);
    )*
    fn is_shape(table: *const *const ()) -> bool {
        [$($name::table()),*].contains(&table)
    } };
}
shapes! {
    RectangleShape 0x2cd9_06a2 18 [rectangle_get];
    RoundedShape 0x2cd9_06a3 18 [rounded_get];
    EllipseShape 0x2cd9_06a4 18 [ellipse_get];
    GroupShape 0x2cd9_06a6 20 [group_mode, group_count, group_parts];
    MovedShape 0x2cd9_06bb 19 [moved_source, moved_matrix];
    PathShape 0x2cd9_06a5 21 [path_open, path_stream, path_segments, path_figures];
}
type Any = This<PathShape>;
/// Eine unserer Formen, egal welche
pub unsafe fn known(object: *mut ()) -> Option<Ref<PathShape>> {
    let ours = !object.is_null() && is_shape(object.cast::<*const *const ()>().read());
    ours.then(|| Ref::of(object.cast()))
}
/// Umriss einer Form, die ein Programm uns gibt, und der Fehler, wenn es keiner wird
pub unsafe fn outline_of(object: *mut (), factory: &Ref<Factory>) -> Result<Path, u32> {
    let shape = known(object).ok_or(INVALID)?;
    if shape.0.factory.raw() != factory.raw() {
        return Err(WRONG_FACTORY);
    }
    shape.0.outline()
}
pub fn rectangle(factory: Ref<Factory>, area: [f32; 4]) -> Ref<RectangleShape> {
    Ref::new(RectangleShape(Shape { factory, form: Form::Rectangle(area) }))
}
pub fn rounded(factory: Ref<Factory>, about: [f32; 6]) -> Ref<RoundedShape> {
    Ref::new(RoundedShape(Shape { factory, form: Form::Rounded(about) }))
}
pub fn ellipse(factory: Ref<Factory>, about: [f32; 4]) -> Ref<EllipseShape> {
    Ref::new(EllipseShape(Shape { factory, form: Form::Ellipse(about) }))
}
pub unsafe fn group(factory: Ref<Factory>, winding: u32, parts: &[*mut ()]) -> Result<Ref<GroupShape>, u32> {
    if winding > 1 {
        return Err(INVALID);
    }
    let parts = parts.iter().map(|&part| related(part, &factory)).collect::<Result<_, _>>()?;
    Ok(Ref::new(GroupShape(Shape { factory, form: Form::Group(winding, parts) })))
}
pub unsafe fn moved(factory: Ref<Factory>, source: *mut (), matrix: *const [f32; 6]) -> Result<Ref<MovedShape>, u32> {
    let source = related(source, &factory)?;
    Ok(Ref::new(MovedShape(Shape { factory, form: Form::Moved(source, M::read(matrix).small()) })))
}
unsafe fn related(object: *mut (), factory: &Ref<Factory>) -> Result<Ref<PathShape>, u32> {
    let shape = known(object).ok_or(INVALID)?;
    if shape.0.factory.raw() == factory.raw() { Ok(shape) } else { Err(WRONG_FACTORY) }
}
pub fn path(factory: Ref<Factory>) -> Ref<PathShape> {
    let draft = Draft { stage: Cell::new(Stage::Fresh), path: RefCell::default(), segments: Cell::new(0) };
    Ref::new(PathShape(Shape { factory, form: Form::Path(draft) }))
}

/// Die Kanten zum Füllen. Offene Figuren schließen sich dabei von selbst.
pub fn edges(flat: &[Flat]) -> Vec<Edge> {
    let mut out = Vec::new();
    for figure in flat.iter().filter(|figure| !figure.hollow) {
        out.extend(figure.pieces.iter().map(|piece| [piece.from, piece.to]));
        if let Some(last) = figure.pieces.last().filter(|last| last.to != figure.start) {
            out.push([last.to, figure.start]);
        }
    }
    out
}
fn inside(count: i32, winding: bool) -> bool {
    if winding { count != 0 } else { count & 1 != 0 }
}
/// Liegt der Punkt in der Fläche? Ihr Rand gehört dazu.
fn contains(edges: &[Edge], winding: bool, spot: V) -> bool {
    let mut count = 0;
    for &[a, b] in edges {
        let way = b - a;
        let size = way.dot(way);
        let near = if size > 0.0 { a + way * ((spot - a).dot(way) / size).clamp(0.0, 1.0) } else { a };
        if (spot - near).length() < 1e-5 {
            return true;
        }
        if (a.y <= spot.y) != (b.y <= spot.y) && a.x + (spot.y - a.y) * way.x / way.y < spot.x {
            count += if way.y > 0.0 { 1 } else { -1 };
        }
    }
    inside(count, winding)
}
/// Der Umriss einer Form im Raum hinter `matrix`
unsafe fn seen(this: Any, matrix: *const [f32; 6]) -> Result<Path, u32> {
    Ok((*this).inner.0.outline()?.moved(&M::read(matrix)))
}
/// Schreibt ein Ergebnis oder reicht den Fehler weiter.
unsafe fn tell<T>(found: Result<T, u32>, to: *mut T) -> u32 {
    match found {
        Ok(_) if to.is_null() => INVALID,
        Ok(value) => {
            to.write(value);
            OK
        }
        Err(status) => status,
    }
}
fn small(area: Option<[f64; 4]>) -> [f32; 4] {
    // Eine leere Form hat bei Direct2D dieses verkehrte Rechteck.
    area.map_or([f32::INFINITY, f32::INFINITY, f32::MAX, f32::MAX], |area| area.map(|value| value as f32))
}
unsafe fn widened(this: Any, width: f32, pen: *mut (), matrix: *const [f32; 6], tolerance: f32) -> Result<Vec<Edge>, u32> {
    let (path, matrix) = ((*this).inner.0.outline()?, M::read(matrix));
    let tolerance = f64::from(tolerance) / matrix.stretch().max(1e-6);
    let mut edges = stroke::stroke(&path.flat(tolerance), &style::pen(pen, width), tolerance);
    edges.iter_mut().for_each(|edge| *edge = edge.map(|spot| matrix.apply(spot)));
    Ok(edges)
}

unsafe extern "system" fn any_factory(this: Any, result: *mut *mut ()) {
    (*this).inner.0.factory.clone().give(result);
}
unsafe extern "system" fn bounds(this: Any, matrix: *const [f32; 6], to: *mut [f32; 4]) -> u32 {
    tell(seen(this, matrix).map(|path| small(path.bounds())), to)
}
unsafe extern "system" fn wide_bounds(this: Any, width: f32, pen: *mut (), matrix: *const [f32; 6], tolerance: f32, to: *mut [f32; 4]) -> u32 {
    tell(widened(this, width, pen, matrix, tolerance).map(|edges| {
        let mut area = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        edges.iter().for_each(|edge| widen(&mut area, edge[0]));
        small((!edges.is_empty()).then_some(area))
    }), to)
}
unsafe extern "system" fn stroke_contains(this: Any, spot: Spot, width: f32, pen: *mut (), matrix: *const [f32; 6], tolerance: f32, to: *mut i32) -> u32 {
    tell(widened(this, width, pen, matrix, tolerance).map(|edges| contains(&edges, true, spot.into()).into()), to)
}
unsafe extern "system" fn fill_contains(this: Any, spot: Spot, matrix: *const [f32; 6], tolerance: f32, to: *mut i32) -> u32 {
    tell(seen(this, matrix).map(|path| contains(&edges(&path.flat(tolerance.into())), path.winding, spot.into()).into()), to)
}
/// Zwei Formen, zum Verrechnen in Geraden zerlegt
struct Pair {
    edges: [Vec<Edge>; 2],
    winding: [bool; 2],
}
impl Pair {
    unsafe fn new(this: Any, other: *mut (), matrix: *const [f32; 6], tolerance: f32) -> Result<Pair, u32> {
        let (one, other) = ((*this).inner.0.outline()?, outline_of(other, &(*this).inner.0.factory)?.moved(&M::read(matrix)));
        Ok(Pair { winding: [one.winding, other.winding], edges: [one, other].map(|path| edges(&path.flat(tolerance.into()))) })
    }
    fn border(&self, keep: impl Fn(bool, bool) -> bool) -> Vec<Edge> {
        area::border([&self.edges[0], &self.edges[1]], |[one, other]| keep(inside(one, self.winding[0]), inside(other, self.winding[1])))
    }
}
unsafe extern "system" fn compare(this: Any, other: *mut (), matrix: *const [f32; 6], tolerance: f32, to: *mut u32) -> u32 {
    const DISJOINT: u32 = 1;
    const CONTAINED: u32 = 2;
    const CONTAINS: u32 = 3;
    const OVERLAP: u32 = 4;
    tell(Pair::new(this, other, matrix, tolerance).map(|pair| {
        // Was dünner ist als die Genauigkeit, zählt nicht.
        let near = f64::from(tolerance).max(1e-6);
        let is_empty = |edges: Vec<Edge>| area::size(&edges) <= near * edges.iter().map(|edge| (edge[1] - edge[0]).length()).sum::<f64>() / 2.0;
        if is_empty(pair.border(|one, other| one && other)) {
            DISJOINT
        } else if is_empty(pair.border(|one, other| one && !other)) {
            CONTAINED
        } else if is_empty(pair.border(|one, other| other && !one)) {
            CONTAINS
        } else {
            OVERLAP
        }
    }), to)
}
unsafe extern "system" fn simplify(this: Any, option: u32, matrix: *const [f32; 6], tolerance: f32, sink: *mut ()) -> u32 {
    if sink.is_null() {
        return INVALID;
    }
    match seen(this, matrix) {
        Ok(path) => {
            pour(&if option == 1 { path.straight(tolerance.into()) } else { path }, sink);
            OK
        }
        Err(status) => status,
    }
}
unsafe extern "system" fn tessellate(this: Any, matrix: *const [f32; 6], tolerance: f32, sink: *mut ()) -> u32 {
    if sink.is_null() {
        return INVALID;
    }
    let path = match seen(this, matrix) {
        Ok(path) => path,
        Err(status) => return status,
    };
    let border = area::border([&edges(&path.flat(tolerance.into())), &[]], |[count, _]| inside(count, path.winding));
    let triangles: Vec<[Spot; 3]> = area::triangles(&border).into_iter().map(|triangle| triangle.map(V::spot)).collect();
    if !triangles.is_empty() {
        com::method::<unsafe extern "system" fn(*mut (), *const [Spot; 3], u32)>(sink as u64, 3)(sink, triangles.as_ptr(), triangles.len() as u32);
    }
    OK
}
unsafe extern "system" fn combine(this: Any, other: *mut (), mode: u32, matrix: *const [f32; 6], tolerance: f32, sink: *mut ()) -> u32 {
    if sink.is_null() || mode > 3 {
        return INVALID;
    }
    match Pair::new(this, other, matrix, tolerance) {
        Ok(pair) => {
            let border = pair.border(|one, other| match mode {
                0 => one || other,
                1 => one && other,
                2 => one != other,
                _ => one && !other,
            });
            pour(&loops(&border), sink);
            OK
        }
        Err(status) => status,
    }
}
fn loops(border: &[Edge]) -> Path {
    let figures = area::rings(border).into_iter().map(|ring| {
        Figure { start: ring[0], parts: ring[1..].iter().map(|&spot| (Part::Line(spot), 0)).collect(), hollow: false, closed: true }
    }).collect();
    Path { figures, winding: false }
}
unsafe extern "system" fn outline(this: Any, matrix: *const [f32; 6], tolerance: f32, sink: *mut ()) -> u32 {
    if sink.is_null() {
        return INVALID;
    }
    match seen(this, matrix) {
        Ok(path) => {
            let mut around = loops(&area::border([&edges(&path.flat(tolerance.into())), &[]], |[count, _]| inside(count, path.winding)));
            // Was keine Fläche hat, bleibt, wie es ist.
            around.figures.extend(path.straight(tolerance.into()).figures.into_iter().filter(|figure| figure.hollow));
            pour(&around, sink);
            OK
        }
        Err(status) => status,
    }
}
unsafe extern "system" fn size(this: Any, matrix: *const [f32; 6], tolerance: f32, to: *mut f32) -> u32 {
    tell(seen(this, matrix).map(|path| area::size(&area::border([&edges(&path.flat(tolerance.into())), &[]], |[count, _]| inside(count, path.winding))) as f32), to)
}
unsafe extern "system" fn length(this: Any, matrix: *const [f32; 6], tolerance: f32, to: *mut f32) -> u32 {
    tell(seen(this, matrix).map(|path| crate::path::length(&path.flat(tolerance.into())) as f32), to)
}
unsafe extern "system" fn point_at(this: Any, far: f32, matrix: *const [f32; 6], tolerance: f32, spot: *mut Spot, way: *mut Spot) -> u32 {
    let found = match seen(this, matrix) {
        Ok(path) => at_length(&path.flat(tolerance.into()), far.into()),
        Err(status) => return status,
    };
    let (at, toward) = found.unwrap_or((v(f64::NAN, f64::NAN), v(f64::NAN, f64::NAN)));
    if !spot.is_null() {
        spot.write(at.spot());
    }
    if !way.is_null() {
        way.write(toward.spot());
    }
    OK
}
unsafe extern "system" fn widen_into(this: Any, width: f32, pen: *mut (), matrix: *const [f32; 6], tolerance: f32, sink: *mut ()) -> u32 {
    if sink.is_null() {
        return INVALID;
    }
    match widened(this, width, pen, matrix, tolerance) {
        Ok(edges) => {
            pour(&loops(&area::border([&edges, &[]], |[count, _]| count != 0)), sink);
            OK
        }
        Err(status) => status,
    }
}

unsafe extern "system" fn rectangle_get(this: Any, to: *mut [f32; 4]) {
    if let Form::Rectangle(area) = &(*this).inner.0.form {
        to.write(*area);
    }
}
unsafe extern "system" fn rounded_get(this: Any, to: *mut [f32; 6]) {
    if let Form::Rounded(about) = &(*this).inner.0.form {
        to.write(*about);
    }
}
unsafe extern "system" fn ellipse_get(this: Any, to: *mut [f32; 4]) {
    if let Form::Ellipse(about) = &(*this).inner.0.form {
        to.write(*about);
    }
}
unsafe extern "system" fn group_mode(this: Any) -> u32 {
    if let Form::Group(winding, _) = &(*this).inner.0.form { *winding } else { 0 }
}
unsafe extern "system" fn group_count(this: Any) -> u32 {
    if let Form::Group(_, parts) = &(*this).inner.0.form { parts.len() as u32 } else { 0 }
}
unsafe extern "system" fn group_parts(this: Any, to: *mut *mut (), count: u32) {
    let Form::Group(_, parts) = &(*this).inner.0.form else { return };
    for i in 0..count as usize {
        match parts.get(i) {
            Some(part) => {
                part.clone().give(to.add(i));
            }
            None => to.add(i).write(null_mut()),
        }
    }
}
unsafe extern "system" fn moved_source(this: Any, to: *mut *mut ()) {
    if let Form::Moved(source, _) = &(*this).inner.0.form {
        source.clone().give(to);
    }
}
unsafe extern "system" fn moved_matrix(this: Any, to: *mut [f32; 6]) {
    if let Form::Moved(_, matrix) = &(*this).inner.0.form {
        to.write(*matrix);
    }
}
unsafe fn draft<'a>(this: Any) -> &'a Draft {
    match &(*this).inner.0.form {
        Form::Path(draft) => draft,
        // Diese Methoden stehen nur in der Tabelle von Pfaden.
        _ => unreachable!(),
    }
}
unsafe extern "system" fn path_open(this: Any, result: *mut *mut ()) -> u32 {
    let draft = draft(this);
    if draft.stage.get() != Stage::Fresh {
        return answer::<Sink>(Err(WRONG_STATE), result);
    }
    draft.stage.set(Stage::Open);
    answer(Ok(Ref::new(Sink { path: Ref::of(this), work: RefCell::default() })), result)
}
unsafe extern "system" fn path_stream(this: Any, sink: *mut ()) -> u32 {
    simplify(this, 0, core::ptr::null(), 0.25, sink)
}
unsafe extern "system" fn path_segments(this: Any, to: *mut u32) -> u32 {
    let draft = draft(this);
    tell(if draft.stage.get() == Stage::Done { Ok(draft.segments.get()) } else { Err(WRONG_STATE) }, to)
}
unsafe extern "system" fn path_figures(this: Any, to: *mut u32) -> u32 {
    let draft = draft(this);
    tell(if draft.stage.get() == Stage::Done { Ok(draft.path.borrow().figures.len() as u32) } else { Err(WRONG_STATE) }, to)
}

/// Schreibt einen Umriss in die Senke eines Programms.
unsafe fn pour(path: &Path, sink: *mut ()) {
    macro_rules! send {
        ($number:literal, ($($kind:ty),*), $($value:expr),*) => { com::method::<unsafe extern "system" fn(*mut () $(, $kind)*)>(sink as u64, $number)(sink $(, $value)*) };
    }
    send!(3, (u32), path.winding.into());
    let mut flags = 0;
    for figure in &path.figures {
        send!(5, (Spot, u32), figure.start.spot(), figure.hollow.into());
        let mut rest = &figure.parts[..];
        while let Some(&(first, wanted)) = rest.first() {
            if wanted != flags {
                send!(4, (u32), wanted);
                flags = wanted;
            }
            // Gleiches kommt in einem Aufruf.
            let is_line = matches!(first, Part::Line(_));
            let count = rest.iter().take_while(|(part, flags)| matches!(part, Part::Line(_)) == is_line && *flags == wanted).count();
            let spots: Vec<Spot> = rest[..count].iter().flat_map(|(part, _)| match part {
                Part::Line(end) => [Some(*end), None, None],
                Part::Curve(spots) => spots.map(Some),
            }).flatten().map(V::spot).collect();
            if is_line {
                send!(6, (*const Spot, u32), spots.as_ptr(), count as u32);
            } else {
                send!(7, (*const Spot, u32), spots.as_ptr(), count as u32);
            }
            rest = &rest[count..];
        }
        send!(8, (u32), figure.closed.into());
    }
}

#[derive(Default)]
struct Work {
    path: Path,
    is_open: bool,
    is_broken: bool,
    is_closed: bool,
    flags: u32,
    segments: u32,
}
/// `ID2D1GeometrySink`
pub struct Sink {
    path: Ref<PathShape>,
    work: RefCell<Work>,
}
kind!(Sink, [SIMPLE_SINK, SINK], 15, [sink_mode, sink_flags, sink_begin, sink_lines, sink_curves, sink_end, sink_close, sink_line, sink_curve, sink_quad, sink_quads, sink_arc]);
impl Sink {
    /// Hängt Stücke an die offene Figur. Ohne sie ist der Pfad kaputt, das zeigt sich beim Schließen.
    fn add(&self, segments: u32, parts: impl FnOnce(V, &mut dyn FnMut(Part))) {
        let work = &mut *self.work.borrow_mut();
        let flags = work.flags;
        match work.path.figures.last_mut() {
            Some(figure) if work.is_open => {
                let from = figure.parts.last().map_or(figure.start, |part| part.0.end());
                parts(from, &mut |part| figure.parts.push((part, flags)));
                work.segments += segments;
            }
            _ => work.is_broken = true,
        }
    }
    fn quads(&self, all: &[[Spot; 2]]) {
        self.add(all.len() as u32, |mut from, push| for &[turn, end] in all {
            let (turn, end) = (V::from(turn), V::from(end));
            push(Part::Curve([from + (turn - from) * (2.0 / 3.0), end + (turn - end) * (2.0 / 3.0), end]));
            from = end;
        });
    }
}
impl Drop for Sink {
    fn drop(&mut self) {
        // Losgelassen, ohne zu schließen
        if let Form::Path(draft) = &self.path.0.form {
            if draft.stage.get() == Stage::Open {
                draft.stage.set(Stage::Broken);
            }
        }
    }
}
unsafe extern "system" fn sink_mode(this: This<Sink>, winding: u32) {
    let work = &mut *(*this).inner.work.borrow_mut();
    // Danach ist es zu spät.
    if work.path.figures.is_empty() {
        work.path.winding = winding == 1;
    } else {
        work.is_broken = true;
    }
}
unsafe extern "system" fn sink_flags(this: This<Sink>, flags: u32) {
    (*this).inner.work.borrow_mut().flags = flags & (BARE | ROUND);
}
unsafe extern "system" fn sink_begin(this: This<Sink>, start: Spot, hollow: u32) {
    let work = &mut *(*this).inner.work.borrow_mut();
    if work.is_open {
        work.is_broken = true;
        return;
    }
    work.is_open = true;
    work.path.figures.push(Figure { start: start.into(), parts: Vec::new(), hollow: hollow == 1, closed: false });
}
unsafe extern "system" fn sink_lines(this: This<Sink>, spots: *const Spot, count: u32) {
    let spots = if spots.is_null() { &[][..] } else { core::slice::from_raw_parts(spots, count as usize) };
    (*this).inner.add(count, |_, push| spots.iter().for_each(|&spot| push(Part::Line(spot.into()))));
}
unsafe extern "system" fn sink_curves(this: This<Sink>, curves: *const [Spot; 3], count: u32) {
    let curves = if curves.is_null() { &[][..] } else { core::slice::from_raw_parts(curves, count as usize) };
    (*this).inner.add(count, |_, push| curves.iter().for_each(|curve| push(Part::Curve(curve.map(V::from)))));
}
unsafe extern "system" fn sink_end(this: This<Sink>, closed: u32) {
    let work = &mut *(*this).inner.work.borrow_mut();
    if !work.is_open {
        work.is_broken = true;
        return;
    }
    work.is_open = false;
    if let Some(figure) = work.path.figures.last_mut() {
        figure.closed = closed == 1;
        work.segments += u32::from(closed == 1);
    }
}
unsafe extern "system" fn sink_close(this: This<Sink>) -> u32 {
    let work = &mut *(*this).inner.work.borrow_mut();
    let own = &(*this).inner;
    let Form::Path(draft) = &own.path.0.form else { return WRONG_STATE };
    if work.is_closed || work.is_open || work.is_broken {
        if !work.is_closed {
            draft.stage.set(Stage::Broken);
        }
        work.is_closed = true;
        return WRONG_STATE;
    }
    work.is_closed = true;
    *draft.path.borrow_mut() = core::mem::take(&mut work.path);
    draft.segments.set(work.segments);
    draft.stage.set(Stage::Done);
    OK
}
unsafe extern "system" fn sink_line(this: This<Sink>, spot: Spot) {
    (*this).inner.add(1, |_, push| push(Part::Line(spot.into())));
}
unsafe extern "system" fn sink_curve(this: This<Sink>, curve: *const [Spot; 3]) {
    sink_curves(this, curve, 1);
}
unsafe extern "system" fn sink_quad(this: This<Sink>, quad: *const [Spot; 2]) {
    (*this).inner.quads(core::slice::from_ref(&*quad));
}
unsafe extern "system" fn sink_quads(this: This<Sink>, quads: *const [Spot; 2], count: u32) {
    (*this).inner.quads(if quads.is_null() { &[] } else { core::slice::from_raw_parts(quads, count as usize) });
}
unsafe extern "system" fn sink_arc(this: This<Sink>, about: *const Arc) {
    (*this).inner.add(1, |from, push| arc(from, &*about).into_iter().for_each(push));
}

/// Ein Umriss, den eine Schrift hineinschreibt
pub unsafe fn written(factory: &Ref<Factory>, work: impl FnOnce(*mut ()) -> u32) -> Option<Path> {
    let shape = path(factory.clone());
    let Form::Path(draft) = &shape.0.form else { return None };
    let sink = Ref::new(Sink { path: shape.clone(), work: RefCell::default() });
    if work(sink.raw()) != OK {
        return None;
    }
    // Manche Schriften schließen selbst, unsere nicht.
    if draft.stage.get() == Stage::Done {
        return Some(draft.path.take());
    }
    let mut work = sink.work.borrow_mut();
    Some(core::mem::take(&mut work.path))
}
