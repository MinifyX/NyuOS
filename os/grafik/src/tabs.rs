// SPDX-License-Identifier: GPL-2.0-or-later
//! Tabs in der Titelleiste, daneben die Knöpfe des Fensters. „Dateien“ und die Konsole benutzen dasselbe.
use crate::{mix, shift::Shift, sign::{sign, Stroke}, theme::*, Canvas, Color, Path, Rect, TextCache, BOLD, NORMAL};
use alloc::vec::Vec;

/// Höhe der ganzen Leiste
pub const HEIGHT: i32 = 42;
const TOP: i32 = 8;
const LEFT: i32 = 10;
/// Rechts neben den Knöpfen
const RIGHT: i32 = 8;
const WIDEST: i32 = 212;
const NARROWEST: i32 = 88;
/// Darunter hat nur noch der vordere Tab ein Kreuz.
const CROSSES: i32 = 120;
const RADIUS: i32 = 9;
const PLUS: i32 = 32;
const MENU: i32 = 24;
const ARROW: i32 = 24;
/// So viel bleibt immer frei, um das Fenster zu ziehen.
const FREE: i32 = 34;
const ICON: i32 = 18;

const PLUS_SIGN: &[Stroke] = &[Stroke::Line(&[(100, 50), (100, 150)]), Stroke::Line(&[(50, 100), (150, 100)])];
const CROSS_SIGN: &[Stroke] = &[Stroke::Line(&[(60, 60), (140, 140)]), Stroke::Line(&[(140, 60), (60, 140)])];
const DOWN_SIGN: &[Stroke] = &[Stroke::Line(&[(55, 80), (100, 125), (145, 80)])];

/// Knopf eines Fensters
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Button {
    Minimize,
    Maximize,
    Close,
}
impl Button {
    pub fn color(self, active: bool) -> Color {
        match self {
            _ if !active => RESTING_COLOR,
            Button::Minimize => MINIMIZE_COLOR,
            Button::Maximize => MAXIMIZE_COLOR,
            Button::Close => CLOSE_COLOR,
        }
    }
    /// Zeichen in der Mitte von `area`, 12 mal 12 Punkte und zwei breit, damit die Farbe zu sehen ist
    pub fn draw(self, canvas: &mut Canvas, restores: bool, area: &Rect, color: Color) {
        let scale = canvas.scale();
        // Alles in echten Punkten, sonst wären gegenüberliegende Striche verschieden dick.
        let (canvas, area, wide) = (&mut canvas.real(), &scale.rect(area), scale.size(2));
        let [side, small, gap] = [12, 9, 3].map(|value| scale.size(value));
        let (x, y) = (area.left + (area.width() - side) / 2, area.top + (area.height() - side) / 2);
        let outline = |canvas: &mut Canvas, r: Rect| {
            canvas.fill(&Rect::new(r.left, r.top, r.right, r.top + wide), color);
            canvas.fill(&Rect::new(r.left, r.bottom - wide, r.right, r.bottom), color);
            canvas.fill(&Rect::new(r.left, r.top + wide, r.left + wide, r.bottom - wide), color);
            canvas.fill(&Rect::new(r.right - wide, r.top + wide, r.right, r.bottom - wide), color);
        };
        match self {
            Button::Minimize => canvas.fill(&Rect::sized(x, y + (side - wide) / 2, side, wide), color),
            Button::Maximize if restores => {
                outline(canvas, Rect::sized(x, y + side - small, small, small));
                canvas.fill(&Rect::sized(x + gap, y, side - gap, wide), color);
                canvas.fill(&Rect::sized(x + side - wide, y + wide, wide, small - wide), color);
            }
            Button::Maximize => outline(canvas, Rect::sized(x, y, side, side)),
            Button::Close => {
                for flip in [false, true] {
                    // Schräger Strich, zwei Punkte breit
                    let (thin, whole) = (wide * 181, side * 256);
                    let points = [(0, thin), (thin, 0), (whole, whole - thin), (whole - thin, whole)];
                    let mut path = Path::default();
                    path.polygon(points.map(|(px, py)| (x * 256 + if flip { whole - px } else { px }, y * 256 + py)));
                    canvas.path(path, color);
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Tab(usize),
    Close(usize),
    New,
    /// Pfeil neben dem Plus
    Menu,
    /// Eine Seite weiter vorn oder hinten
    Back,
    Forward,
    Button(Button),
}

/// Wo was liegt, ab der linken oberen Ecke der Leiste
#[derive(Clone, Debug)]
pub struct Strip {
    width: i32,
    count: usize,
    active: usize,
    /// Breite eines Tabs
    pub tab: i32,
    /// Hier sind Tabs zu sehen.
    pub view: Rect,
    pub scroll: i32,
    arrows: bool,
    menu: bool,
    /// Von rechts nach links
    buttons: &'static [Button],
}
impl Strip {
    pub const ALL: &'static [Button] = &[Button::Close, Button::Maximize, Button::Minimize];

    pub fn new(width: i32, count: usize, active: usize, scroll: i32, menu: bool, buttons: &'static [Button]) -> Self {
        let taken = LEFT + RADIUS + PLUS + if menu { MENU } else { 0 } + FREE + buttons.len() as i32 * TITLE_BUTTON + RIGHT;
        let (room, all) = ((width - taken).max(NARROWEST), count.max(1) as i32);
        let arrows = room / all < NARROWEST && count > 1;
        let (left, room) = if arrows { (LEFT + ARROW + RADIUS, (room - 2 * ARROW - RADIUS).max(NARROWEST)) } else { (LEFT, room) };
        let tab = if arrows { NARROWEST } else { (room / all).min(WIDEST) };
        let view = Rect::new(left, TOP, left + room.min(tab * all), HEIGHT);
        Strip { width, count, active, tab, view, scroll: scroll.clamp(0, tab * all - view.width()), arrows, menu, buttons }
    }
    /// So weit gerollt ist der vordere Tab ganz zu sehen.
    pub fn revealed(&self) -> i32 {
        let left = self.active as i32 * self.tab;
        self.scroll.clamp((left + self.tab - self.view.width()).max(0), left.max(0))
    }
    /// Eine Seite weiter, aber mindestens ein Tab
    pub fn page(&self, forward: bool) -> i32 {
        let by = (self.view.width() / self.tab - 1).max(1) * self.tab;
        self.scroll + if forward { by } else { -by }
    }
    /// Der ganze Tab, auch wenn er nicht oder nur halb zu sehen ist
    pub fn place(&self, at: usize) -> Rect {
        Rect::sized(self.view.left - self.scroll + at as i32 * self.tab, TOP, self.tab, HEIGHT - TOP)
    }
    /// Zieht den Tab `at`, siehe `Shift::drag`. Zurück kommt seine neue Stelle.
    pub fn drag(&self, shift: &mut Shift, at: usize, from: i32, to: (i32, i32), now: u64) -> usize {
        let places: Vec<(i32, i32)> = (0..self.count).map(|at| (self.place(at).left, self.tab)).collect();
        shift.drag(&places, 0, at, from, to, (self.view.left, self.view.right), HEIGHT, now)
    }
    fn close(&self, at: usize) -> Option<Rect> {
        let wide = self.tab >= CROSSES;
        let right = self.place(at).right - if wide { 5 } else { 1 };
        (wide || at == self.active).then(|| Rect::sized(right - 22, TOP + 6, 22, 22))
    }
    fn arrow(&self, forward: bool) -> Rect {
        let left = if forward { self.view.right + RADIUS } else { LEFT };
        Rect::sized(left, TOP + 5, ARROW, ARROW)
    }
    fn plus(&self) -> Rect {
        let left = if self.arrows { self.arrow(true).right } else { self.view.right + 8 };
        Rect::sized(left, 9, PLUS, PLUS)
    }
    pub fn menu(&self) -> Rect {
        Rect::sized(self.plus().right, 9, MENU, PLUS)
    }
    /// Der letzte Knopf reicht bis in die Ecke, dorthin trifft man ohne Zielen.
    fn button(&self, at: usize) -> Rect {
        let right = self.width - RIGHT - at as i32 * TITLE_BUTTON;
        Rect::new(right - TITLE_BUTTON, 0, if at == 0 { self.width } else { right }, HEIGHT)
    }
    /// Alles, was man anklicken kann. Was weiter vorn steht, liegt oben.
    pub fn parts(&self) -> impl Iterator<Item = (Rect, Part)> + '_ {
        let buttons = self.buttons.iter().enumerate().map(|(i, &button)| (self.button(i), Part::Button(button)));
        let closes = (0..self.count).filter_map(|i| Some((self.close(i)?.meet(&self.view), Part::Close(i))));
        let tabs = (0..self.count).map(|i| (self.place(i).meet(&self.view), Part::Tab(i)));
        let arrows = [(self.arrow(false), Part::Back), (self.arrow(true), Part::Forward)].into_iter().filter(|_| self.arrows);
        let others = [(self.plus(), Part::New), (self.menu(), Part::Menu)].into_iter().take(1 + usize::from(self.menu));
        buttons.chain(closes).chain(tabs).chain(arrows).chain(others).filter(|(area, _)| !area.is_empty())
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<Part> {
        self.parts().find(|(area, _)| area.contains(x, y)).map(|(_, part)| part)
    }
}

#[derive(Clone, Copy)]
pub struct Colors {
    pub back: Color,
    /// Der vordere Tab und alles darunter
    pub front: Color,
    pub ink: Color,
    /// Name des vorderen Tabs, im vorderen und in jedem anderen Fenster
    pub text: [Color; 2],
    pub muted: Color,
    pub line: Color,
    /// Unter dem Zeiger, ein Tab dahinter
    pub hover: Color,
}
pub const LIGHT: Colors = Colors { back: ELEVATED, front: SURFACE, ink: INK, text: [INK, MUTED], muted: MUTED, line: TAB_LINE, hover: TAB_HOVER };
pub const DARK: Colors = Colors { back: 0x26252c, front: TERMINAL, ink: TERMINAL_INK, text: [TERMINAL_INK, 0xa9a8b2], muted: 0xa9a8b2, line: 0x45434e, hover: 0x34333c };

pub struct State<'a> {
    pub colors: Colors,
    /// Ist es das vordere Fenster?
    pub active: bool,
    pub maximized: bool,
    pub hot: Option<Part>,
    pub pressed: bool,
    /// Was gerade gezogen wird oder noch auf seinen Platz gleitet
    pub shift: &'a Shift,
}
/// Zeichnet die ganze Leiste. `icon` malt das Symbol eines Tabs, 18 mal 18 Punkte.
pub fn draw(canvas: &mut Canvas, cache: &mut TextCache, strip: &Strip, state: &State, titles: &[&str], icon: &mut dyn FnMut(&mut Canvas, usize, i32, i32)) {
    let Colors { back, front, ink, text, muted, line, hover } = state.colors;
    let hot = |part: Part| state.hot == Some(part);
    canvas.fill(&Rect::sized(0, 0, strip.width, HEIGHT), back);
    // Der vordere kommt zuletzt, beim Ziehen liegt er über den anderen.
    let front_last = (0..titles.len()).filter(|&i| i != strip.active).chain(Some(strip.active).filter(|&i| i < titles.len()));
    for i in front_last.filter(|&i| !state.shift.is_out(i)) {
        let (usual, title, here) = (strip.place(i), titles[i], i == strip.active);
        let by = state.shift.left(i, usual.left) - usual.left;
        let place = usual.moved(by, 0);
        // Die Füße des vorderen Tabs ragen über seinen Platz hinaus.
        let seen = if here { Rect { left: strip.view.left - RADIUS, right: strip.view.right + RADIUS, ..strip.view } } else { strip.view };
        if (Rect { left: place.left - RADIUS, right: place.right + RADIUS, ..place }).meet(&seen).is_empty() {
            continue;
        }
        let mut canvas = canvas.clipped(&seen);
        let canvas = &mut canvas;
        let lit = !here && (hot(Part::Tab(i)) || hot(Part::Close(i)));
        if here || lit {
            shape(canvas, &place, here, if here { front } else { hover });
        } else if i + 1 != strip.active {
            canvas.fill(&Rect::sized(place.right - 1, place.top + 9, 1, 16), line);
        }
        let wide = strip.tab >= CROSSES;
        let (left, gap) = if wide { (12, 8) } else { (9, 6) };
        icon(canvas, i, place.left + left, place.top + 8);
        let (x, close) = (place.left + left + ICON + gap, strip.close(i).map(|close| close.moved(by, 0)));
        let end = close.map_or(place.right - 6, |close| close.left - 2);
        let font = if here { &BOLD } else { &NORMAL };
        let color = if here { text[usize::from(!state.active)] } else { muted };
        canvas.text_within(cache, font, SMALL_SIZE, x, place.top + (place.height() - font.line(SMALL_SIZE)) / 2, end - x, title, color);
        if let Some(close) = close {
            if hot(Part::Close(i)) {
                canvas.rounded(&close, 6, if here { mix(front, text[0], 28) } else { mix(hover, ink, 28) });
            }
            sign(canvas, CROSS_SIGN, close.left + 3, close.top + 3, 16, color);
        }
    }
    for (area, part) in strip.parts() {
        let (strokes, size, color) = match part {
            Part::New => (PLUS_SIGN, 18, ink),
            Part::Menu => (DOWN_SIGN, 16, ink),
            Part::Back => (crate::sign::BACK, 16, if strip.scroll > 0 { ink } else { line }),
            Part::Forward => (crate::sign::FORWARD, 16, if strip.scroll < strip.tab * strip.count as i32 - strip.view.width() { ink } else { line }),
            Part::Button(button) => {
                let (place, color) = (Rect::sized(area.left + 3, 13, 24, 24), button.color(state.active));
                if hot(part) {
                    canvas.rounded(&place, 6, mix(back, color, if state.pressed { 72 } else { 36 }));
                }
                button.draw(canvas, state.maximized, &place, color);
                continue;
            }
            _ => continue,
        };
        if hot(part) {
            canvas.rounded(&area, CONTROL_RADIUS, hover);
        }
        sign(canvas, strokes, area.left + (area.width() - size) / 2, area.top + (area.height() - size) / 2, size, color);
    }
}
/// Oben runde Ecken, unten läuft der vordere Tab in das aus, was darunter liegt.
fn shape(canvas: &mut Canvas, place: &Rect, feet: bool, color: Color) {
    let scale = canvas.scale();
    let (area, radius) = (scale.rect(place), scale.size(RADIUS) * 256);
    let [left, top, right, bottom] = [area.left, area.top, area.right, area.bottom].map(|value| value * 256);
    let near = radius - radius * 141 / 256;
    let mut path = Path::default();
    if feet {
        path.go(left - radius, bottom);
        path.curve((left - near, bottom), (left, bottom - near), (left, bottom - radius));
    } else {
        path.go(left, bottom);
    }
    path.line(left, top + radius);
    path.curve((left, top + near), (left + near, top), (left + radius, top));
    path.line(right - radius, top);
    path.curve((right - near, top), (right, top + near), (right, top + radius));
    if feet {
        path.line(right, bottom - radius);
        path.curve((right, bottom - near), (right + near, bottom), (right + radius, bottom));
    } else {
        path.line(right, bottom);
    }
    path.close();
    canvas.real().path(path, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Scale, Surface};

    #[test]
    fn nothing_overlaps_at_any_width() {
        for width in (480..2000).step_by(37) {
            for count in 1..40 {
                for menu in [false, true] {
                    for scroll in [0, 100, 10_000] {
                        let strip = Strip::new(width, count, count / 2, scroll, menu, Strip::ALL);
                        let mut at = Vec::new();
                        for (area, part) in strip.parts().filter(|one| !matches!(one.1, Part::Close(_))) {
                            assert!(area.left >= 0 && area.right <= width && area.bottom <= HEIGHT, "{part:?} {area:?}");
                            assert!(at.iter().all(|other: &Rect| other.meet(&area).is_empty()), "{width} {count}: {part:?}");
                            at.push(area);
                        }
                        let last = if menu { strip.menu() } else { strip.plus() };
                        let free = strip.button(2).left - last.right;
                        assert!(free >= FREE - 1, "{width} {count}: {free}");
                        assert_eq!(strip.arrows, strip.tab * count as i32 > strip.view.width(), "{width} {count}");
                        assert!(strip.hit(last.right + 5, 20).is_none());
                    }
                }
            }
        }
    }
    #[test]
    fn the_front_tab_comes_into_view() {
        for active in 0..20 {
            for scroll in [0, 500, 9999] {
                let strip = Strip::new(800, 20, active, scroll, false, Strip::ALL);
                let strip = Strip::new(800, 20, active, strip.revealed(), false, Strip::ALL);
                let place = strip.place(active);
                assert_eq!(place.meet(&strip.view), place);
                assert_eq!(strip.hit(place.left + 20, 20), Some(Part::Tab(active)));
                // Nur der vordere hat hier ein Kreuz.
                assert_eq!(strip.parts().filter(|one| matches!(one.1, Part::Close(_))).count(), 1);
            }
        }
        let strip = Strip::new(822, 3, 0, 0, false, Strip::ALL);
        assert_eq!((strip.tab, strip.arrows, strip.place(1).left), (WIDEST, false, LEFT + WIDEST));
        assert_eq!(strip.hit(821, 0), Some(Part::Button(Button::Close)));
    }
    #[test]
    fn it_draws_at_every_scale() {
        for scale in Scale::STEPS.map(Scale::new) {
            let mut image = Surface::scaled(800, HEIGHT, scale, 0).unwrap();
            let strip = Strip::new(800, 3, 1, 0, true, Strip::ALL);
            let state = State { colors: LIGHT, active: true, maximized: false, hot: Some(Part::Tab(2)), pressed: false, shift: &Shift::default() };
            draw(&mut Canvas::new(&mut image), &mut TextCache::new(), &strip, &state, &["Eins", "Zwei", "Drei"], &mut |_, _, _, _| {});
            let at = |x: i32, y: i32| image.read(scale.to(y))[scale.to(x) as usize];
            let (tab, hot) = (strip.place(1), strip.place(2));
            assert_eq!(at(tab.left + 100, tab.top + 2), LIGHT.front);
            // Unten ist er breiter als oben, die Ecken oben sind rund.
            assert_eq!((at(tab.left - 3, HEIGHT - 1), at(tab.left - 3, TOP + 10), at(tab.left, TOP)), (LIGHT.front, LIGHT.back, LIGHT.back));
            assert_eq!(at(hot.left + 100, hot.top + 2), LIGHT.hover);
            assert_eq!(at(700, 3), LIGHT.back);
        }
    }
    #[test]
    fn a_dragged_tab_lies_above_the_others() {
        let mut image = Surface::new(800, HEIGHT, 0).unwrap();
        let (strip, mut shift) = (Strip::new(800, 3, 0, 0, false, Strip::ALL), Shift::default());
        let (first, second) = (strip.place(0), strip.place(1));
        assert_eq!(strip.drag(&mut shift, 0, first.left + 30, (first.left + 110, 20), 0), 0);
        let mut paint = |shift: &Shift| {
            let state = State { colors: LIGHT, active: true, maximized: false, hot: None, pressed: false, shift };
            draw(&mut Canvas::new(&mut image), &mut TextCache::new(), &strip, &state, &["", "", ""], &mut |_, _, _, _| {});
            [first.left + 40, second.left + 60].map(|x| image.read(TOP + 3)[x as usize])
        };
        assert_eq!(paint(&shift), [LIGHT.back, LIGHT.front]);
        strip.drag(&mut shift, 0, first.left + 30, (first.left + 110, 300), 0);
        shift.step(9999, true);
        assert_eq!(paint(&shift), [LIGHT.back; 2]);
    }
}
