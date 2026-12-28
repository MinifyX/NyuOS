// SPDX-License-Identifier: GPL-2.0-or-later
//! Bereiche aus Rechtecken, die sich nicht überlappen.
use crate::*;
use grafik::Point;

pub fn within(region: &[Rect], other: &[Rect]) -> Vec<Rect> {
    region.iter().flat_map(|a| other.iter().map(|b| a.meet(b))).filter(|r| !r.is_empty()).collect()
}
/// Baut einen Bereich Zeile für Zeile auf. So liegt er immer gleich zerlegt da: Zeilen von oben nach unten, darin die
/// Stücke von links nach rechts, gleiche Zeilen übereinander in einem.
#[derive(Default)]
pub struct Rows {
    pub all: Vec<Rect>,
    band: usize,
}
impl Rows {
    /// Die Zeile ab der Stelle `start` in `all` ist fertig.
    pub fn finish(&mut self, start: usize) {
        let (above, row) = self.all[self.band..].split_at(start - self.band);
        let same = !row.is_empty() && above.len() == row.len()
            && above.iter().zip(row).all(|(a, b)| (a.left, a.right, a.bottom) == (b.left, b.right, b.top));
        if same {
            let bottom = row[0].bottom;
            self.all.truncate(start);
            self.all[self.band..].iter_mut().for_each(|part| part.bottom = bottom);
        } else if self.all.len() > start {
            self.band = start;
        }
    }
}
/// Verknüpft zwei Bereiche, beide so zerlegt wie von `Rows`.
pub fn combine(a: &[Rect], b: &[Rect], keep: impl Fn(bool, bool) -> bool) -> Vec<Rect> {
    let mut lines: Vec<i32> = a.iter().chain(b).flat_map(|r| [r.top, r.bottom]).collect();
    lines.sort_unstable();
    lines.dedup();
    let (mut rows, mut places, mut edges) = (Rows::default(), [0, 0], Vec::new());
    for pair in lines.windows(2) {
        edges.clear();
        for (list, (at, bit)) in [a, b].into_iter().zip(places.iter_mut().zip([1, 2])) {
            while list.get(*at).is_some_and(|r| r.bottom <= pair[0]) {
                *at += 1;
            }
            edges.extend(list[*at..].iter().take_while(|r| r.top <= pair[0]).flat_map(|r| [(r.left, bit), (r.right, bit)]));
        }
        edges.sort_unstable();
        let (start, mut inside) = (rows.all.len(), 0);
        for (i, &(x, bit)) in edges.iter().enumerate() {
            inside ^= bit;
            let Some(&(right, _)) = edges.get(i + 1).filter(|next| next.0 > x) else { continue };
            if keep(inside & 1 != 0, inside & 2 != 0) {
                match rows.all[start..].last_mut() {
                    Some(last) if last.right == x => last.right = right,
                    _ => rows.all.push(Rect::new(x, pair[0], right, pair[1])),
                }
            }
        }
        rows.finish(start);
    }
    rows.all
}
/// Beliebige Rechtecke, auch überlappende, als ein Bereich
pub fn united(rects: &[Rect]) -> Vec<Rect> {
    match rects {
        [] => Vec::new(),
        [one] => Some(*one).into_iter().filter(|r| !r.is_empty()).collect(),
        _ => {
            let (a, b) = rects.split_at(rects.len() / 2);
            combine(&united(a), &united(b), |a, b| a || b)
        }
    }
}
fn sorted(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    Rect::new(left.min(right), top.min(bottom), left.max(right), top.max(bottom))
}
pub fn bounds(region: &[Rect]) -> Rect {
    region.iter().fold(Rect::default(), |all, one| all.join(one))
}
/// Rückgabewert: 1 leer, 2 ein Rechteck, 3 mehrere
fn kind(region: &[Rect]) -> i32 {
    region.len().min(2) as i32 + 1
}

/// Diesen Bereich gibt es nicht.
fn missing() -> i32 {
    client::set_last_error(6);
    0
}
fn copy_of(region: u64) -> Option<Vec<Rect>> {
    match gdi().get(region) {
        Some(Object::Region(rects)) => Some(rects.clone()),
        _ => None,
    }
}
/// Ändert einen Bereich und sagt, was daraus wurde.
fn change(region: u64, work: impl FnOnce(&mut Vec<Rect>)) -> i32 {
    match gdi().get_mut(region) {
        Some(Object::Region(rects)) => {
            work(rects);
            kind(rects)
        }
        _ => missing(),
    }
}
#[bridge::export]
pub extern "system" fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> u64 {
    gdi().add(Object::Region(united(&[sorted(left, top, right, bottom)])))
}
#[bridge::export]
pub unsafe extern "system" fn CreateRectRgnIndirect(rect: *const Rect) -> u64 {
    let rect = rect.read();
    CreateRectRgn(rect.left, rect.top, rect.right, rect.bottom)
}
#[bridge::export]
pub extern "system" fn SetRectRgn(region: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32 {
    change(region, |rects| *rects = united(&[sorted(left, top, right, bottom)])).min(1)
}
#[bridge::export]
pub extern "system" fn CombineRgn(target: u64, one: u64, two: u64, mode: i32) -> i32 {
    let (Some(a), Some(b)) = (copy_of(one), if mode == 5 { Some(Vec::new()) } else { copy_of(two) }) else { return missing() };
    let Some(result) = join(&a, &b, mode) else {
        client::set_last_error(87);
        return 0;
    };
    change(target, |rects| *rects = result)
}
fn join(a: &[Rect], b: &[Rect], mode: i32) -> Option<Vec<Rect>> {
    Some(match mode {
        1 => combine(a, b, |a, b| a && b),
        2 => combine(a, b, |a, b| a || b),
        3 => combine(a, b, |a, b| a != b),
        4 => combine(a, b, |a, b| a && !b),
        5 => a.to_vec(),
        _ => return None,
    })
}
#[bridge::export]
pub extern "system" fn EqualRgn(one: u64, two: u64) -> i32 {
    match (copy_of(one), copy_of(two)) {
        (Some(one), Some(two)) => (one == two).into(),
        _ => missing(),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetRgnBox(region: u64, rect: *mut Rect) -> i32 {
    change(region, |rects| rect.write(bounds(rects)))
}
#[bridge::export]
pub extern "system" fn PtInRegion(region: u64, x: i32, y: i32) -> i32 {
    copy_of(region).map_or(0, |rects| rects.iter().any(|r| r.contains(x, y)).into())
}
#[bridge::export]
pub unsafe extern "system" fn RectInRegion(region: u64, rect: *const Rect) -> i32 {
    let (Rect { left, top, right, bottom }, Some(rects)) = (rect.read(), copy_of(region)) else { return missing() };
    let area = sorted(left, top, right, bottom);
    if let ([r], true) = (&rects[..], area.is_empty()) {
        // Ein leeres trifft hier auch noch den Rand.
        return (area.left <= r.right && area.right >= r.left && area.top <= r.bottom && area.bottom >= r.top).into();
    }
    rects.iter().any(|r| area.left < r.right && area.right > r.left && area.top < r.bottom && area.bottom > r.top).into()
}

impl Dc {
    /// Darauf wirkt ein Ausschnitt, wenn noch keiner gesetzt ist.
    fn whole(&self, size: Option<(i32, i32)>) -> Vec<Rect> {
        let size = if self.display { Some((dc::screen()[0] as i32, dc::screen()[1] as i32)) } else { size };
        let area = size.filter(|_| self.visible.is_none()).map_or(dc::EVERYWHERE, |(width, height)| Rect::new(0, 0, width, height));
        united(&[area])
    }
    /// Ausschnitt des Programms ab der Ecke der Zeichenfläche
    fn given(&self, clip: &[Rect]) -> Vec<Rect> {
        clip.iter().map(|r| r.moved(-self.origin.0, -self.origin.1)).collect()
    }
}
/// Neuer Ausschnitt aus dem alten. `work` bekommt auch den Bereich, der ohne Ausschnitt gilt.
fn reclip(handle: u64, work: impl FnOnce(&Dc, Option<&[Rect]>, Vec<Rect>) -> Option<Vec<Rect>>) -> i32 {
    let mut gdi = gdi();
    let Some(bitmap) = gdi.dc(handle).map(|dc| dc.bitmap) else { return missing() };
    let size = gdi.bitmap(bitmap).map(|bitmap| bitmap.logical);
    let Some(dc) = gdi.dc(handle) else { return 0 };
    let new = work(dc, dc.state.clip.as_deref(), dc.whole(size));
    dc.state.clip = new;
    let shown = match (dc.state.clip.as_deref(), dc.state.frame.as_deref()) {
        (Some(clip), Some(frame)) => Some(combine(clip, frame, |a, b| a && b)),
        (clip, frame) => clip.or(frame).map(|rects| rects.to_vec()),
    };
    if gdi.is_flat(handle) {
        // Eine WMF bekommt den fertigen Ausschnitt.
        gdi.note_clip(handle, 5, shown.as_deref());
    }
    shown.as_deref().map_or(2, kind)
}
fn note_clip(dc: u64, mode: i32, rects: Option<&[Rect]>) {
    let mut gdi = gdi();
    if !gdi.is_flat(dc) {
        gdi.note_clip(dc, mode, rects);
    }
}
/// Koordinaten von Bereichen gelten ab der Ecke des DC in Punkten, ohne die Abbildung.
#[bridge::export]
pub extern "system" fn SelectClipRgn(dc: u64, region: u64) -> i32 {
    ExtSelectClipRgn(dc, region, 5)
}
/// Wie `CombineRgn` mit dem Ausschnitt, den es schon gibt. Mit 5 ersetzt er ihn.
#[bridge::export]
pub extern "system" fn ExtSelectClipRgn(dc: u64, region: u64, mode: i32) -> i32 {
    if region == 0 {
        return if mode == 5 { note_clip(dc, 5, None); reclip(dc, |_, _, _| None) } else { 0 };
    }
    let Some(rects) = copy_of(region) else { return missing() };
    if !(1..=5).contains(&mode) {
        return 0;
    }
    note_clip(dc, mode, Some(&rects));
    reclip(dc, |dc, old, whole| {
        let new: Vec<Rect> = dc.state.space.flipped(rects).iter().map(|r| r.moved(dc.origin.0, dc.origin.1)).collect();
        if mode == 5 { Some(new) } else { join(old.unwrap_or(&whole), &new, mode) }
    })
}
#[bridge::export]
pub extern "system" fn OffsetRgn(region: u64, x: i32, y: i32) -> i32 {
    change(region, |rects| rects.iter_mut().for_each(|rect| *rect = rect.moved(x, y)))
}
#[bridge::export]
pub extern "system" fn OffsetClipRgn(dc: u64, x: i32, y: i32) -> i32 {
    meta::note(dc, 26, &[x, y]);
    reclip(dc, |dc, old, _| {
        let (zero, to) = (dc.place(0, 0), dc.place(x, y));
        old.map(|old| old.iter().map(|r| r.moved(to.0 - zero.0, to.1 - zero.1)).collect())
    })
}
#[bridge::export]
pub extern "system" fn IntersectClipRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32 {
    meta::note(dc, 30, &[left, top, right, bottom]);
    reclip(dc, |dc, old, _| {
        let rect = united(&[dc.area(&Rect::new(left, top, right, bottom))]);
        Some(old.map_or_else(|| rect.clone(), |old| combine(old, &rect, |a, b| a && b)))
    })
}
#[bridge::export]
pub extern "system" fn ExcludeClipRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32 {
    meta::note(dc, 29, &[left, top, right, bottom]);
    reclip(dc, |dc, old, whole| {
        let rect = united(&[dc.area(&Rect::new(left, top, right, bottom))]);
        Some(combine(old.unwrap_or(&whole), &rect, |a, b| a && !b))
    })
}
/// Macht den Ausschnitt zum festen Rahmen, der danach nur noch kleiner werden kann.
#[bridge::export]
pub extern "system" fn SetMetaRgn(handle: u64) -> i32 {
    meta::note(handle, 28, &[]);
    let mut gdi = gdi();
    let Some(dc) = gdi.dc(handle) else { return missing() };
    let state = &mut dc.state;
    state.frame = match (state.clip.take(), state.frame.take()) {
        (Some(clip), Some(frame)) => Some(combine(&clip, &frame, |a, b| a && b)),
        (clip, frame) => clip.or(frame),
    };
    state.frame.as_deref().map_or(2, kind)
}
#[bridge::export]
pub unsafe extern "system" fn GetClipBox(dc: u64, rect: *mut Rect) -> i32 {
    let mut gdi = gdi();
    let region = united(&gdi.reach(dc));
    let Some(dc) = gdi.dc(dc) else { return missing() };
    if dc.is_old() {
        return missing();
    }
    let area = dc.scale.around(&bounds(&region)).moved(-dc.origin.0, -dc.origin.1);
    // Gespiegelt liegt der rechte Rand links, dort zählt der letzte Punkt darin.
    let more = dc.state.space.beyond();
    let (left, right) = if more != 0 { (area.right - more, area.left - more) } else { (area.left, area.right) };
    let [from, to] = [(left, area.top), (right, area.bottom)].map(|(x, y)| dc.state.space.back((x.into(), y.into())));
    rect.write(Rect::new(from.0, from.1, to.0, to.1));
    kind(&region)
}
#[bridge::export]
pub unsafe extern "system" fn RectVisible(dc: u64, rect: *const Rect) -> i32 {
    let mut gdi = gdi();
    let region = gdi.reach(dc);
    let Some(dc) = gdi.dc(dc) else { return missing() };
    let rect = dc.rect(&rect.read());
    region.iter().any(|part| !part.meet(&rect).is_empty()).into()
}
#[bridge::export]
pub unsafe extern "system" fn PtVisible(dc: u64, x: i32, y: i32) -> i32 {
    let mut gdi = gdi();
    let region = gdi.reach(dc);
    let Some(dc) = gdi.dc(dc) else { return -1 };
    let (x, y) = dc.place(x, y);
    let rect = dc.scale.rect(&Rect::sized(x, y, 1, 1));
    region.iter().any(|part| !part.meet(&rect).is_empty()).into()
}
/// 1 Ausschnitt des Programms, 2 Rahmen aus `SetMetaRgn`, 3 beides zusammen. Der sichtbare Teil auf dem Bildschirm (4) geht
/// nur bei Bildern im Speicher: Wo ein Fenster liegt, weiß nur die `user32`.
#[bridge::export]
pub extern "system" fn GetRandomRgn(dc: u64, region: u64, which: i32) -> i32 {
    give(dc, region, which, false)
}
fn give(dc: u64, region: u64, which: i32, flip: bool) -> i32 {
    let mut gdi = gdi();
    let Some((bitmap, shown)) = gdi.dc(dc).map(|dc| (dc.bitmap, dc.visible.is_some())) else { return -1 };
    let size = gdi.bitmap(bitmap).map(|bitmap| bitmap.logical);
    let Some(dc) = gdi.dc(dc) else { return -1 };
    let (clip, frame) = (dc.state.clip.as_deref(), dc.state.frame.as_deref());
    let found = match which {
        1 => clip.map(|clip| clip.to_vec()),
        2 => frame.map(|frame| frame.to_vec()),
        3 => match (clip, frame) {
            (Some(clip), Some(frame)) => Some(combine(clip, frame, |a, b| a && b)),
            _ => clip.or(frame).map(|one| one.to_vec()),
        },
        4 if !shown => Some(dc.whole(size)),
        _ => return -1,
    };
    let Some(found) = found.map(|found| dc.given(&found)) else { return 0 };
    let found = if flip { dc.state.space.flipped(found) } else { found };
    drop(gdi);
    if change(region, |rects| *rects = found) == 0 { -1 } else { 1 }
}
/// 1, wenn das Programm selbst einen Ausschnitt gesetzt hat. `region` bekommt ihn dann.
#[bridge::export]
pub extern "system" fn GetClipRgn(dc: u64, region: u64) -> i32 {
    give(dc, region, 1, true)
}
#[bridge::export]
pub extern "system" fn GetMetaRgn(dc: u64, region: u64) -> i32 {
    give(dc, region, 2, true).max(0)
}
/// RGNDATAHEADER: Größe, Art (Rechtecke), Anzahl, Bytes dahinter, Umriss
const HEAD: usize = 32;
pub fn data(rects: &[Rect]) -> Vec<u32> {
    let all = bounds(rects);
    [HEAD as u32, 1, rects.len() as u32, 16 * rects.len() as u32].into_iter()
        .chain([all].iter().chain(rects).flat_map(|r| [r.left, r.top, r.right, r.bottom]).map(|value| value as u32)).collect()
}
/// Ohne Puffer kommt die nötige Größe, in einen zu kleinen schreibt es nichts.
#[bridge::export]
pub unsafe extern "system" fn GetRegionData(region: u64, size: u32, target: *mut u8) -> u32 {
    let Some(rects) = copy_of(region) else { return missing() as u32 };
    let data = data(&rects);
    let bytes = 4 * data.len();
    if target.is_null() || (size as usize) < bytes {
        return if target.is_null() { bytes as u32 } else { 0 };
    }
    core::ptr::copy_nonoverlapping(data.as_ptr().cast(), target, bytes);
    bytes as u32
}
/// Mit `transform` (XFORM) lassen sich Rechtecke verschieben, strecken und drehen.
#[bridge::export]
pub unsafe extern "system" fn ExtCreateRegion(transform: *const [f32; 6], size: u32, data: *const u8) -> u64 {
    if data.is_null() || (size as usize) < HEAD {
        return curves::wrong() as u64;
    }
    // Stimmt am Inhalt etwas nicht, bleibt der Fehler, wie er war. Die Art prüft Windows nicht.
    let [head, _, count, _] = data.cast::<[u32; 4]>().read_unaligned();
    if head as usize != HEAD || (size as usize - HEAD) / 16 < count as usize {
        return 0;
    }
    let parts: Vec<Rect> = (0..count as usize).map(|at| data.add(HEAD).cast::<Rect>().add(at).read_unaligned()).collect();
    if transform.is_null() {
        return gdi().add(Object::Region(united(&parts)));
    }
    let change = space::Change(transform.read_unaligned().map(f64::from));
    let place = |x: i32, y: i32| change.of((x.into(), y.into()));
    let parts: Vec<Rect> = parts.iter().flat_map(|r| {
        let corners = [place(r.left, r.top), place(r.right, r.top), place(r.right, r.bottom), place(r.left, r.bottom)];
        if change.is_straight() {
            let [(a, b), _, (c, d), _] = corners.map(|(x, y)| (space::round(x), space::round(y)));
            vec![sorted(a, b, c, d)]
        } else {
            curves::Outline::polygon(corners, true).region(false)
        }
    }).collect();
    gdi().add(Object::Region(united(&parts)))
}
#[bridge::export]
pub unsafe extern "system" fn CreatePolygonRgn(points: *const Point, count: i32, mode: i32) -> u64 {
    CreatePolyPolygonRgn(points, &count, 1, mode)
}
#[bridge::export]
pub unsafe extern "system" fn CreatePolyPolygonRgn(mut points: *const Point, counts: *const i32, count: i32, mode: i32) -> u64 {
    let mut all = curves::Outline::default();
    let counts = curves::list(counts, count.max(0) as usize);
    if counts.is_empty() || counts.iter().any(|&count| count < 2) || !matches!(mode, 1 | 2) {
        return curves::wrong() as u64;
    }
    for &count in counts {
        all.append(curves::Outline::polygon(curves::list(points, count as usize).iter().map(|p| (p.x.into(), p.y.into())), true));
        points = points.add(count as usize);
    }
    gdi().add(Object::Region(all.region(mode == 1)))
}
/// Rand in dieser Zeile einer Ellipse, die so viele Punkte misst. `None`: Hier ist sie leer. Bei großen kann ein Punkt am
/// Rand anders sein als bei Windows.
fn inset(size: (i32, i32), row: i32) -> Option<i32> {
    let half = |size: i32| f64::from(size - 1) / 2.0;
    let (across, down) = (half(size.0), half(size.1));
    let y = (f64::from(row) - down) / (down + 0.11);
    let reach = (across + 0.12) * space::sqrt((1.0 - y * y).max(0.0));
    let left = -space::floor(reach - across);
    (2 * left < size.0).then_some(left)
}
/// Rechts und unten fehlt wie bei Windows eine Reihe.
#[bridge::export]
pub extern "system" fn CreateEllipticRgn(left: i32, top: i32, right: i32, bottom: i32) -> u64 {
    let area = sorted(left, top, right, bottom);
    let size = (area.width().saturating_sub(1).min(1 << 15), area.height().saturating_sub(1).min(1 << 15));
    let mut rows = Rows::default();
    for row in 0..size.1 {
        let start = rows.all.len();
        if let Some(inset) = inset(size, row) {
            rows.all.push(Rect::sized(area.left + inset, area.top + row, size.0 - 2 * inset, 1));
        }
        rows.finish(start);
    }
    gdi().add(Object::Region(rows.all))
}
#[bridge::export]
pub unsafe extern "system" fn CreateEllipticRgnIndirect(rect: *const Rect) -> u64 {
    let rect = rect.read();
    CreateEllipticRgn(rect.left, rect.top, rect.right, rect.bottom)
}
/// Rechteck mit runden Ecken, `width` und `height` gelten für die ganze Ellipse darin.
#[bridge::export]
pub extern "system" fn CreateRoundRectRgn(left: i32, top: i32, right: i32, bottom: i32, width: i32, height: i32) -> u64 {
    let area = sorted(left, top, right, bottom);
    let area = Rect { right: area.right.saturating_sub(1), bottom: area.bottom.saturating_sub(1), ..area };
    if area.is_empty() {
        return gdi().add(Object::Region(Vec::new()));
    }
    // Eine Ellipse mit gerader Breite sieht aus wie die nächstgrößere.
    let odd = |size: i32, whole: i32| if size == 0 { 0 } else { (size.saturating_abs() | 1).min(whole).min(1 << 14) };
    let size = (odd(width, area.width()), odd(height, area.height()));
    let round = if size.0 > 1 && size.1 > 1 { size.1 / 2 } else { 0 };
    let mut parts = vec![Rect { top: area.top + round, bottom: area.bottom - round, ..area }];
    for row in 0..round {
        let inset = inset(size, row).unwrap_or(size.0 / 2);
        for top in [area.top + row, area.bottom - 1 - row] {
            parts.push(Rect { left: area.left + inset, top, right: area.right - inset, bottom: top + 1 });
        }
    }
    gdi().add(Object::Region(united(&parts)))
}
/// Füllt einen Bereich in den Koordinaten des Programms, der leere gelingt auch.
fn fill(handle: u64, rects: &[Rect], brush: u64) -> i32 {
    let mut gdi = gdi();
    let brush = gdi.resolved(handle, brush);
    let Some(dc) = gdi.dc(handle) else { return missing() };
    let (mode, areas) = (dc.state.mode, rects.iter().map(|rect| dc.rect(rect)).collect::<Vec<_>>());
    areas.iter().for_each(|area| gdi.flood(handle, area, &brush, mode));
    1
}
#[bridge::export]
pub extern "system" fn FillRgn(dc: u64, region: u64, brush: u64) -> i32 {
    let Some(rects) = copy_of(region) else { return missing() };
    if gdi().note_region(dc, 71, brush, &[], &rects) {
        return 1;
    }
    fill(dc, &rects, brush)
}
#[bridge::export]
pub extern "system" fn PaintRgn(dc: u64, region: u64) -> i32 {
    let Some(rects) = copy_of(region) else { return missing() };
    let brush = dc::GetCurrentObject(dc, 2);
    if gdi().note_region(dc, 74, 0, &[], &rects) { 1 } else { fill(dc, &rects, brush) }
}
#[bridge::export]
pub extern "system" fn InvertRgn(dc: u64, region: u64) -> i32 {
    let Some(rects) = copy_of(region) else { return missing() };
    if gdi().note_region(dc, 73, 0, &[], &rects) {
        return 1;
    }
    const INVERT: u32 = 0x55_0009;
    rects.iter().all(|r| dc::PatBlt(dc, r.left, r.top, r.width(), r.height(), INVERT) != 0).into()
}
/// Rahmen nach innen: was vom Bereich übrig bleibt, wenn man ihn von allen Seiten so weit schrumpft
#[bridge::export]
pub extern "system" fn FrameRgn(dc: u64, region: u64, brush: u64, width: i32, height: i32) -> i32 {
    let Some(rects) = copy_of(region) else { return missing() };
    if gdi().note_region(dc, 72, brush, &[width as u32, height as u32], &rects) {
        return 1;
    }
    let (x, y) = (width.saturating_abs(), height.saturating_abs());
    let moved = |x: i32, y: i32| -> Vec<Rect> { rects.iter().map(|rect| rect.moved(x, y)).collect() };
    let inner = [(x, 0), (-x, 0), (0, y), (0, -y)].iter().fold(rects.clone(), |left, &(x, y)| combine(&left, &moved(x, y), |a, b| a && b));
    fill(dc, &combine(&rects, &inner, |a, b| a && !b), brush)
}
