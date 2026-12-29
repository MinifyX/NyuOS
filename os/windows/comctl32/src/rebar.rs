// SPDX-License-Identifier: GPL-2.0-or-later
//! Sammelleiste (ReBarWindow32): legt mehrere Leisten neben- und untereinander. Am Griff lassen sie sich verschieben.
use crate::{common::*, drag::Press};
use alloc::vec::Vec;
use grafik::{theme, Point, Rect};
use gui::*;
use gui::own_color as color;

const BREAK: u32 = 1;
const FIXED: u32 = 2;
const HIDDEN: u32 = 8;
/// Einen Griff gibt es immer oder nie. Sonst hat ihn jede Leiste, sobald es mehrere sind.
const GRIP: u32 = 0x80;
const NO_GRIP: u32 = 0x100;
const NO_ALIGN: u32 = 8;
const NO_RESIZE: u32 = 4;
const FIXED_ORDER: u32 = 0x800;
const DOUBLE_CLICK: u32 = 0x8000;

const GRIP_WIDTH: i32 = 10;
/// So weit neben allen Zeilen beginnt eine neue.
const OUTSIDE: i32 = 12;

/// REBARBANDINFO bis zur Breite des Titels
#[repr(C)]
#[derive(Clone, Copy)]
struct Info {
    size: u32,
    mask: u32,
    style: u32,
    colors: [u32; 2],
    text: nt::Word,
    length: u32,
    image: i32,
    child: nt::Word,
    least: [u32; 2],
    width: u32,
    back: nt::Word,
    number: u32,
    heights: [u32; 3],
    ideal: u32,
    data: nt::SignedWord,
    head: u32,
}
/// NMREBAR
#[repr(C)]
struct Event {
    header: Header,
    mask: u32,
    index: u32,
    style: u32,
    number: u32,
    data: nt::SignedWord,
}
/// Eine Leiste am Griff. Verschoben wird sie erst, wenn die Maus weit genug weg ist.
#[derive(Clone, Copy)]
struct Hold {
    press: Press<usize>,
    /// Abstand der Maus vom linken Rand
    inside: i32,
    moving: bool,
}
struct Band {
    info: Info,
    title: Vec<u16>,
    place: Rect,
    /// Platz für Griff und Titel
    head: i32,
}
struct Bar {
    bands: Vec<Band>,
    font: u64,
    height: i32,
    hold: Option<Hold>,
}
static BARS: Store<Bar> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Bar) -> T) -> Option<T> {
    BARS.with(handle, work)
}
impl Band {
    fn is_shown(&self) -> bool {
        self.info.style & HIDDEN == 0
    }
    fn has_grip(&self, several: bool) -> bool {
        self.info.style & GRIP != 0 || several && self.info.style & (NO_GRIP | FIXED) == 0
    }
    /// Schmaler wird sie nicht.
    fn least(&self) -> i32 {
        self.head + (self.info.least[0] as i32).clamp(0, 10_000)
    }
}
impl Bar {
    fn several(&self) -> bool {
        self.bands.iter().filter(|band| band.is_shown()).count() > 1
    }
    /// Die sichtbaren Leisten, Zeile für Zeile
    fn rows(&self) -> Vec<Vec<usize>> {
        let mut rows: Vec<Vec<usize>> = Vec::new();
        for (at, band) in self.bands.iter().enumerate().filter(|(_, band)| band.is_shown()) {
            match rows.last_mut() {
                Some(row) if self.bands[row[0]].place.top == band.place.top => row.push(at),
                _ => rows.push(alloc::vec![at]),
            }
        }
        rows
    }
    /// Ordnet die Leisten neu. Versteckte bleiben hinter der, auf die sie folgen. Liefert die neue Stelle von `at`.
    fn reorder(&mut self, rows: Vec<Vec<usize>>, at: usize) -> usize {
        let starts: Vec<usize> = rows.iter().skip(1).map(|row| row[0]).collect();
        let mut order: Vec<usize> = (0..self.bands.len()).take_while(|&i| !self.bands[i].is_shown()).collect();
        for shown in rows.into_iter().flatten() {
            order.push(shown);
            order.extend((shown + 1..self.bands.len()).take_while(|&i| !self.bands[i].is_shown()));
        }
        let mut old: Vec<Option<Band>> = core::mem::take(&mut self.bands).into_iter().map(Some).collect();
        for &from in &order {
            let Some(mut band) = old[from].take() else { continue };
            if band.is_shown() {
                band.info.style = band.info.style & !BREAK | if starts.contains(&from) { BREAK } else { 0 };
            }
            self.bands.push(band);
        }
        order.iter().position(|&from| from == at).unwrap_or(at)
    }
    /// Macht eine Leiste so breit. Den Platz geben die Nachbarn her, die nächsten zuerst, oder sie bekommen ihn.
    fn stretch(&mut self, at: usize, to: i32) {
        let Some(row) = self.rows().into_iter().find(|row| row.contains(&at)) else { return };
        for &i in &row {
            self.bands[i].info.width = self.bands[i].place.width().max(0) as u32;
        }
        let place = row.iter().position(|&i| i == at).unwrap_or(0);
        let mut others: Vec<usize> = row[..place].iter().rev().chain(&row[place + 1..]).copied()
            .filter(|&i| self.bands[i].info.style & FIXED == 0).collect();
        others.sort_by_key(|&i| i.abs_diff(at));
        let now = self.bands[at].info.width as i32;
        let mut more = to.max(self.bands[at].least()) - now;
        if more < 0 {
            let Some(&next) = others.first() else { return };
            self.bands[next].info.width = (self.bands[next].info.width as i32 - more) as u32;
        } else {
            let wanted = more;
            for i in others {
                let given = (self.bands[i].info.width as i32 - self.bands[i].least()).clamp(0, more);
                self.bands[i].info.width -= given as u32;
                more -= given;
            }
            more = wanted - more;
        }
        self.bands[at].info.width = (now + more) as u32;
    }
    /// Legt die gehaltene Leiste dahin, wo die Maus ist. Liefert, ob sich etwas geändert hat.
    fn follow(&mut self, x: i32, y: i32, width: i32, fixed: bool) -> bool {
        let Some(hold) = self.hold else { return false };
        let at = hold.press.item;
        let mut rows = self.rows();
        let Some(own) = rows.iter().position(|row| row.contains(&at)) else { return false };
        let place = rows[own].iter().position(|&i| i == at).unwrap_or(0);
        let alone = rows[own].len() == 1;
        let last = rows.len() - 1;
        let target = rows.iter().position(|row| (self.bands[row[0]].place.top..self.bands[row[0]].place.bottom).contains(&y));
        let start = rows[own][0];
        let mut swap = None;
        match target {
            Some(row) if row == own => {
                let half = |i: usize| self.bands[i].least() / 2;
                let before = place.checked_sub(1).map(|i| rows[own][i]);
                let after = rows[own].get(place + 1).copied();
                if let Some(before) = before.filter(|&i| !fixed && x < self.bands[i].place.left + half(i)) {
                    swap = Some((before, at));
                } else if let Some(after) = after.filter(|&i| !fixed && x > self.bands[i].place.left + half(i)) {
                    swap = Some((at, after));
                } else if let Some(before) = before {
                    if (self.bands[before].info.style | self.bands[at].info.style) & FIXED != 0 {
                        return false;
                    }
                    // Der linke Rand folgt der Maus, die davor wird schmaler oder breiter.
                    let first = self.bands[start].place.left;
                    let room: i32 = rows[own][place..].iter().map(|&i| self.bands[i].least()).sum();
                    let pushed: i32 = rows[own][..place].iter().map(|&i| self.bands[i].least()).sum();
                    let left = (x - hold.inside).min(width - room).max(first + pushed);
                    let now = self.bands[at].place.left;
                    if left == now {
                        return false;
                    }
                    if left < now {
                        // Beide Seiten einer Kante: Was die davor verlieren, bekommt diese.
                        let mut lost = now - left;
                        let old: Vec<i32> = rows[own].iter().map(|&i| self.bands[i].place.width()).collect();
                        for (i, wide) in rows[own].iter().zip(old) {
                            self.bands[*i].info.width = wide.max(0) as u32;
                        }
                        self.bands[at].info.width += lost as u32;
                        for &i in rows[own][..place].iter().rev() {
                            let given = (self.bands[i].info.width as i32 - self.bands[i].least()).clamp(0, lost);
                            self.bands[i].info.width -= given as u32;
                            lost -= given;
                        }
                    } else {
                        let mut won = left - now;
                        for &i in &rows[own] {
                            self.bands[i].info.width = self.bands[i].place.width().max(0) as u32;
                        }
                        self.bands[before].info.width += won as u32;
                        for &i in &rows[own][place..] {
                            let given = (self.bands[i].info.width as i32 - self.bands[i].least()).clamp(0, won);
                            self.bands[i].info.width -= given as u32;
                            won -= given;
                        }
                    }
                    return true;
                } else {
                    return false;
                }
            }
            _ if fixed => return false,
            Some(row) => {
                let used: i32 = rows[row].iter().map(|&i| self.bands[i].least()).sum();
                if used + self.bands[at].least() > width {
                    return false;
                }
                let to = rows[row].iter().position(|&i| x < (self.bands[i].place.left + self.bands[i].place.right) / 2).unwrap_or(rows[row].len());
                rows[row].insert(to, at);
                rows[own].remove(place);
            }
            None if y < -OUTSIDE && !(alone && own == 0) => {
                rows[own].remove(place);
                rows.insert(0, alloc::vec![at]);
            }
            None if y >= self.height + OUTSIDE && !(alone && own == last) => {
                rows[own].remove(place);
                rows.push(alloc::vec![at]);
            }
            None => return false,
        }
        if let Some((left, right)) = swap {
            // Ihre jetzigen Breiten gehen mit.
            for &i in &rows[own] {
                self.bands[i].info.width = self.bands[i].place.width().max(0) as u32;
            }
            for i in rows[own].iter_mut() {
                *i = if *i == left { right } else if *i == right { left } else { *i };
            }
        }
        rows.retain(|row| !row.is_empty());
        let new = self.reorder(rows, at);
        self.hold = self.hold.map(|hold| Hold { press: Press { item: new, ..hold.press }, ..hold });
        true
    }
}
unsafe fn width_of(handle: u64) -> i32 {
    if style(handle) & (NO_RESIZE | NO_ALIGN) == 0 { size(GetParent(handle)).right } else { size(handle).right }
}
unsafe fn arrange(handle: u64) {
    let style = style(handle);
    let width = width_of(handle);
    let Some((children, height, changed)) = with(handle, |bar| {
        let (several, font) = (bar.several(), bar.font);
        for band in &mut bar.bands {
            let title = if band.title.is_empty() { 0 } else { 10 + unsafe { measure(font, &band.title) }[0] };
            band.head = title + if band.has_grip(several) { GRIP_WIDTH } else { 0 };
        }
        let shown: Vec<usize> = (0..bar.bands.len()).filter(|&at| bar.bands[at].is_shown()).collect();
        let least: Vec<i32> = bar.bands.iter().map(Band::least).collect();
        let (mut top, mut from) = (0, 0);
        while from < shown.len() {
            // Eine Zeile endet vor einer Leiste mit RBBS_BREAK oder wenn kein Platz mehr ist.
            let (mut to, mut used) = (from + 1, least[shown[from]]);
            while to < shown.len() && bar.bands[shown[to]].info.style & BREAK == 0 && used + least[shown[to]] <= width {
                used += least[shown[to]];
                to += 1;
            }
            let height = shown[from..to].iter().map(|&at| bar.bands[at].info.least[1] as i32).max().unwrap_or(0).clamp(16, 1000) + 4;
            let mut left = 0;
            for i in from..to {
                let wanted = (bar.bands[shown[i]].info.width as i32).clamp(least[shown[i]], 40_000);
                let after: i32 = shown[i + 1..to].iter().map(|&at| least[at]).sum();
                // Die letzte Leiste bekommt den Rest.
                let right = if i + 1 == to { width } else { (left + wanted).min(width - after) };
                bar.bands[shown[i]].place = Rect { left, right: right.max(left), top, bottom: top + height };
                left = right;
            }
            top += height;
            from = to;
        }
        let children: Vec<_> = shown.iter().map(|&at| {
            let band = &bar.bands[at];
            (band.info.child, Rect { left: band.place.left + 2 + band.head, right: band.place.right - 2, ..band.place },
                band.info.least[1] as i32)
        }).collect();
        (children, top, core::mem::replace(&mut bar.height, top) != top)
    }) else {
        return;
    };
    for (child, place, height) in children.into_iter().filter(|child| child.0 != 0) {
        let height = height.clamp(1, place.height());
        SetWindowPos(client::sign(child), 0, place.left, place.top + (place.height() - height) / 2, place.width().max(0), height, 0x54);
    }
    if style & NO_RESIZE == 0 {
        // SetWindowPos meldet eine neue Größe nur, wenn sie sich ändert. So endet das hier.
        set_height(handle, height, (style & NO_ALIGN == 0).then_some((0, 0, width)));
    }
    if changed {
        simple(handle, -831); // RBN_HEIGHTCHANGE
    }
    repaint(handle);
}
unsafe fn paint(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let all = size(handle);
    fill(dc, &all, color(theme::CANVAS));
    SetBkMode(dc, 1);
    SetTextColor(dc, color(theme::MUTED));
    let look = with(handle, |bar| (bar.bands.iter().enumerate().filter(|(_, band)| band.is_shown())
        .map(|(at, band)| (band.title.clone(), band.place, band.has_grip(bar.several()), bar.hold.is_some_and(|hold| hold.press.item == at)))
        .collect::<Vec<_>>(), bar.font));
    if let Some((bands, font)) = look {
        let old = SelectObject(dc, font);
        for (title, mut place, grip, held) in bands {
            if grip {
                // Zwei Spalten feiner Punkte
                let ink = color(if held { theme::MUTED } else { theme::CONTROL });
                let count = ((place.height() - 12) / 5).clamp(2, 5);
                let top = place.top + (place.height() - (5 * count - 3)) / 2;
                for i in 0..2 * count {
                    fill(dc, &Rect::sized(place.left + 4 + i % 2 * 4, top + i / 2 * 5, 2, 2), ink);
                }
                place.left += GRIP_WIDTH;
            }
            place.left += 6;
            DrawTextW(dc, title.as_ptr(), title.len() as i32, &mut place, 0x24);
        }
        SelectObject(dc, old);
    }
    EndPaint(handle, &info);
}

// ---- Verschieben ----

/// Was an einer Stelle ist: 1 nichts, 2 Titel, 3 Inhalt, 4 Griff
unsafe fn hit(handle: u64, x: i32, y: i32) -> Option<(usize, u32)> {
    with(handle, |bar| {
        let several = bar.several();
        let (at, band) = bar.bands.iter().enumerate().find(|(_, band)| band.is_shown() && band.place.contains(x, y))?;
        let inside = x - band.place.left;
        Some((at, if band.has_grip(several) && inside < GRIP_WIDTH { 4 } else if inside < band.head { 2 } else { 3 }))
    }).flatten()
}
unsafe fn tell(handle: u64, code: i32, at: usize) -> i64 {
    let Some((style, number, data)) = with(handle, |bar| bar.bands.get(at).map(|band| (band.info.style, band.info.number, band.info.data))).flatten()
        else { return 0 };
    notify(handle, code, &mut Event { header: Header::default(), mask: 7, index: at as u32, style, number, data })
}
unsafe fn changed(handle: u64) {
    arrange(handle);
    simple(handle, -833);
}
unsafe fn hold(handle: u64, at: usize, x: i32, y: i32) -> bool {
    let held = with(handle, |bar| {
        let inside = x - bar.bands.get(at).filter(|band| band.is_shown())?.place.left;
        bar.hold = Some(Hold { press: Press { item: at, x, y }, inside, moving: false });
        Some(())
    }).flatten().is_some();
    repaint(handle);
    held
}
/// Das Programm darf das Verschieben ablehnen.
unsafe fn start(handle: u64, at: usize) -> bool {
    if tell(handle, -835, at) != 0 {
        with(handle, |bar| bar.hold = None);
        repaint(handle);
        return false;
    }
    with(handle, |bar| bar.hold.as_mut().map(|hold| hold.moving = true)).flatten().is_some()
}
unsafe fn follow(handle: u64, x: i32, y: i32) {
    let (width, fixed) = (width_of(handle), style(handle) & FIXED_ORDER != 0);
    // Eine schnelle Maus springt über mehrere Leisten, jeder Schritt tauscht nur zwei.
    let most = with(handle, |bar| bar.bands.len() + 1).unwrap_or(0);
    let mut any = false;
    for _ in 0..most {
        if with(handle, |bar| bar.follow(x, y, width, fixed)) != Some(true) {
            break;
        }
        arrange(handle);
        any = true;
    }
    if any {
        simple(handle, -833);
    }
}
unsafe fn release(handle: u64) -> Option<Hold> {
    let hold = with(handle, |bar| bar.hold.take()).flatten()?;
    if GetCapture() == handle {
        ReleaseCapture();
    }
    repaint(handle);
    if hold.moving {
        tell(handle, -836, hold.press.item);
    }
    Some(hold)
}
/// So klein oder so groß wie möglich. `ideal`: nur so groß, wie es der Inhalt braucht.
unsafe fn resize(handle: u64, at: usize, large: bool, ideal: bool) {
    let done = with(handle, |bar| {
        let band = bar.bands.get(at).filter(|band| band.is_shown())?;
        let to = match (large, band.info.ideal) {
            (false, _) => 0,
            (true, wanted @ 1..) if ideal => band.head + wanted.min(30_000) as i32 + 4,
            _ => 30_000,
        };
        bar.stretch(at, to);
        Some(())
    }).flatten();
    if done.is_some() {
        changed(handle);
    }
}
unsafe fn toggle(handle: u64, at: usize) {
    if let Some(small) = with(handle, |bar| bar.bands.get(at).map(|band| band.place.width() <= band.least())).flatten() {
        resize(handle, at, small, true);
    }
}
/// Stelle aus einer Meldung vom Programm, -1 = da, wo die Maus ist
unsafe fn place(handle: u64, given: i64) -> (i32, i32) {
    if given as i32 != -1 {
        return (low(given), high(given));
    }
    let mut place = Point::default();
    GetCursorPos(&mut place);
    ScreenToClient(handle, &mut place);
    (place.x, place.y)
}

unsafe fn apply(handle: u64, band: &mut Band, given: &Info, wide: bool) {
    let info = &mut band.info;
    let has = |bit: u32| given.mask & bit != 0;
    if has(1) {
        info.style = given.style;
    }
    if has(4) {
        band.title = read_text(client::sign(given.text), wide);
    }
    if has(0x10) && info.child != given.child {
        info.child = given.child;
        SetParent(client::sign(given.child), handle);
    }
    if has(0x20) {
        info.least = given.least;
    }
    if has(0x40) {
        info.width = given.width;
    }
    if has(0x100) {
        info.number = given.number;
    }
    if has(0x200) {
        info.ideal = given.ideal;
    }
    if has(0x400) {
        info.data = given.data;
    }
}
/// Ältere Programme geben eine kürzere Beschreibung.
unsafe fn read(given: *const Info) -> Info {
    let mut info: Info = core::mem::zeroed();
    let size = ((*given).size as usize).min(size_of::<Info>());
    core::ptr::copy_nonoverlapping(given.cast::<u8>(), (&raw mut info).cast(), size);
    info
}
#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let index = first as usize;
    match message {
        0x81 => {
            BARS.add(handle, Bar { bands: Vec::new(), font: GetStockObject(17), height: 0, hold: None });
            return DefWindowProcW(handle, message, first, second);
        }
        0x82 => {
            BARS.remove(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        5 => arrange(handle),
        0xf => paint(handle),
        0x14 => return 1,
        0x30 => {
            with(handle, |bar| bar.font = if first == 0 { bar.font } else { first });
            arrange(handle);
        }
        // WM_SETCURSOR: Über dem Griff zeigt der Zeiger, dass sich etwas schieben lässt.
        0x20 if first == handle => {
            let (x, y) = place(handle, -1);
            if !hit(handle, x, y).is_some_and(|(_, part)| part == 4) {
                return DefWindowProcW(handle, message, first, second);
            }
            SetCursor(LoadCursorW(0, 32644 as *const u16));
            return 1;
        }
        0x201 | 0x203 => {
            let (x, y) = (low(second), high(second));
            let grip = hit(handle, x, y).filter(|(at, part)| *part == 4 || *part == 2
                && with(handle, |bar| bar.bands[*at].has_grip(bar.several())) == Some(true));
            if let Some((at, _)) = grip {
                if message == 0x203 && style(handle) & DOUBLE_CLICK != 0 {
                    toggle(handle, at);
                } else if hold(handle, at, x, y) {
                    SetCapture(handle);
                }
            }
        }
        0x200 => {
            let (x, y) = (low(second), high(second));
            if let Some(hold) = with(handle, |bar| bar.hold).flatten() {
                if hold.moving || hold.press.is_far(x, y) && start(handle, hold.press.item) {
                    follow(handle, x, y);
                } else if with(handle, |bar| bar.hold.is_none()) == Some(true) {
                    ReleaseCapture();
                }
            }
        }
        // Ein Klick auf den Griff macht die Leiste klein oder groß.
        0x202 => {
            if let Some(hold) = release(handle).filter(|hold| !hold.moving && style(handle) & DOUBLE_CLICK == 0) {
                toggle(handle, hold.press.item);
            }
        }
        0x215 => drop(release(handle)),
        // Meldungen der Leisten gehen an das Fenster darüber.
        0x4e | 0x111 | 0x2b | 0x2c => return SendMessageW(GetParent(handle), message, first, second),
        0x404 => return 1,
        0x401 | 0x40a => {
            let info = read(second as *const Info);
            let mut band = Band { info: core::mem::zeroed(), title: Vec::new(), place: Rect::default(), head: 0 };
            apply(handle, &mut band, &info, message == 0x40a);
            with(handle, |bar| {
                bar.hold = None; // Ihre Stelle stimmt nicht mehr.
                bar.bands.insert(index.min(bar.bands.len()), band);
            });
            arrange(handle);
            return 1;
        }
        0x402 => {
            let child = with(handle, |bar| (index < bar.bands.len()).then(|| {
                bar.hold = None;
                bar.bands.remove(index).info.child
            })).flatten();
            let Some(child) = child else { return 0 };
            ShowWindow(client::sign(child), 0);
            arrange(handle);
            return 1;
        }
        // RB_SETBANDINFO: Während SetParent läuft, ist nichts gesperrt.
        0x406 | 0x40b => {
            let info = read(second as *const Info);
            let taken = with(handle, |bar| bar.bands.get(index).map(|band| Band { info: band.info, title: band.title.clone(), place: band.place, head: band.head }));
            let Some(mut band) = taken.flatten() else { return 0 };
            apply(handle, &mut band, &info, message == 0x40b);
            with(handle, |bar| if let Some(place) = bar.bands.get_mut(index) {
                *place = band;
            });
            arrange(handle);
            return 1;
        }
        0x41c | 0x41d => {
            let target = &mut *(second as *mut Info);
            let Some((info, title)) = with(handle, |bar| bar.bands.get(index).map(|band| (band.info, band.title.clone()))).flatten() else { return 0 };
            if target.mask & 4 != 0 {
                write_text(&title, client::sign(target.text), target.length as usize, message == 0x41c);
            }
            // Was hier steht, gibt es auch in der kürzesten Fassung.
            (target.style, target.child, target.least, target.width, target.number) =
                (info.style, info.child, info.least, info.width, info.number);
            return 1;
        }
        // RB_HITTEST: Stelle, Teil und Leiste
        0x408 => {
            let info = second as *mut [i32; 4];
            let found = hit(handle, (*info)[0], (*info)[1]);
            ((*info)[2], (*info)[3]) = found.map_or((1, -1), |(at, part)| (part as i32, at as i32));
            return found.map_or(-1, |found| found.0 as i64);
        }
        // Das Programm zieht selbst.
        0x418 => {
            let (x, y) = place(handle, second);
            if hold(handle, index, x, y) {
                start(handle, index);
            }
        }
        0x419 => drop(release(handle)),
        0x41a => {
            let (x, y) = place(handle, second);
            if with(handle, |bar| bar.hold.is_some_and(|hold| hold.moving)) == Some(true) {
                follow(handle, x, y);
            }
        }
        0x41e => resize(handle, index, false, false),
        0x41f => resize(handle, index, true, second != 0),
        0x422 => {
            let Some(head) = with(handle, |bar| bar.bands.get(index).map(|band| band.head)).flatten() else { return 0 };
            (second as *mut Rect).write(Rect { left: head + 2, top: 2, right: 2, bottom: 2 });
        }
        0x427 => {
            let to = second as usize;
            let moved = with(handle, |bar| {
                let fits = index < bar.bands.len() && to < bar.bands.len();
                if fits {
                    bar.hold = None;
                    let band = bar.bands.remove(index);
                    bar.bands.insert(to, band);
                }
                fits
            });
            if moved != Some(true) {
                return 0;
            }
            changed(handle);
            return 1;
        }
        0x409 => {
            let Some(place) = with(handle, |bar| bar.bands.get(index).map(|band| band.place)).flatten() else { return 0 };
            (second as *mut Rect).write(place);
            return 1;
        }
        0x40c => return with(handle, |bar| bar.bands.len() as i64).unwrap_or(0),
        0x40d => return with(handle, |bar| {
            let mut tops: Vec<i32> = bar.bands.iter().filter(|band| band.info.style & HIDDEN == 0).map(|band| band.place.top).collect();
            tops.dedup();
            tops.len() as i64
        }).unwrap_or(0),
        0x40e => return with(handle, |bar| bar.bands.get(index).map_or(0, |band| band.place.height().into())).unwrap_or(0),
        0x410 => return with(handle, |bar| {
            bar.bands.iter().position(|band| band.info.number == first as u32).map_or(-1, |at| at as i64)
        }).unwrap_or(-1),
        0x41b => return with(handle, |bar| bar.height.into()).unwrap_or(0),
        0x423 => {
            let child = with(handle, |bar| bar.bands.get_mut(index).map(|band| {
                band.info.style = band.info.style & !HIDDEN | if second == 0 { HIDDEN } else { 0 };
                band.info.child
            })).flatten();
            let Some(child) = child else { return 0 };
            ShowWindow(client::sign(child), if second == 0 { 0 } else { 5 });
            arrange(handle);
            return 1;
        }
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}
