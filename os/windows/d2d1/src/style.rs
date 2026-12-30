// SPDX-License-Identifier: GPL-2.0-or-later
//! `ID2D1StrokeStyle` und `ID2D1DrawingStateBlock`: wie Linien aussehen, und der gemerkte Zustand einer Zeichenfläche
use crate::{factory::*, stroke::Pen};
use alloc::vec::Vec;
use com::{guid, kind, object::{Held, Ref, This}, Guid, INVALID};
use core::cell::RefCell;

const STYLE: Guid = guid(0x2cd9_069d, 0x12e2, 0x11dc, [0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9]);
const BLOCK: Guid = guid(0x2850_6e39, 0xebf6, 0x46a1, [0xbb, 0x47, 0xfd, 0x85, 0x56, 0x5a, 0xb9, 0x57]);

/// D2D1_STROKE_STYLE_PROPERTIES: Anfang, Ende, Striche, Ecken, Spitze, Muster, Versatz
pub type About = [u32; 7];
pub struct Style {
    factory: Ref<Factory>,
    about: About,
    dashes: Vec<f32>,
}
kind!(Style, [RESOURCE, STYLE], 13, [factory_of::<Style>, value::<0>, value::<1>, value::<2>, limit, value::<3>, offset, value::<5>, dash_count, dashes]);
impl Owned for Style {
    fn factory(&self) -> &Ref<Factory> {
        &self.factory
    }
}
pub unsafe fn create(factory: Ref<Factory>, about: *const About, dashes: *const f32, count: u32) -> Result<Ref<Style>, u32> {
    const OWN: u32 = 5;
    if about.is_null() {
        return Err(INVALID);
    }
    let about = *about;
    let own = if dashes.is_null() { &[][..] } else { core::slice::from_raw_parts(dashes, count as usize) };
    if about[..4].iter().any(|&value| value > 3) || about[5] > OWN || (about[5] == OWN) == own.is_empty() {
        return Err(INVALID);
    }
    let dashes: &[f32] = match about[5] {
        0 => &[],
        1 => &[2.0, 2.0],
        2 => &[0.0, 2.0],
        3 => &[2.0, 2.0, 0.0, 2.0],
        4 => &[2.0, 2.0, 0.0, 2.0, 0.0, 2.0],
        _ => own,
    };
    Ok(Ref::new(Style { factory, about, dashes: dashes.into() }))
}
/// Der Stift zu einer Linienart, ohne sie der übliche
pub unsafe fn pen(style: *mut (), width: f32) -> Pen {
    let width = f64::from(width).abs();
    let mut pen = Pen { half: width / 2.0, ends: [0; 3], join: 0, limit: 10.0, dashes: Vec::new(), offset: 0.0 };
    if let Some(style) = Ref::<Style>::known(style) {
        let [start, end, dash, join, limit, _, offset] = style.about;
        pen.ends = [start, end, dash];
        pen.join = join;
        pen.limit = f32::from_bits(limit).into();
        pen.dashes = style.dashes.iter().map(|&dash| f64::from(dash).max(0.0) * width).collect();
        pen.offset = f64::from(f32::from_bits(offset)) * width;
    }
    pen
}
unsafe extern "system" fn value<const AT: usize>(this: This<Style>) -> u32 {
    (*this).inner.about[AT]
}
unsafe extern "system" fn limit(this: This<Style>) -> f32 {
    f32::from_bits((*this).inner.about[4])
}
unsafe extern "system" fn offset(this: This<Style>) -> f32 {
    f32::from_bits((*this).inner.about[6])
}
unsafe extern "system" fn dash_count(this: This<Style>) -> u32 {
    (*this).inner.dashes.len() as u32
}
unsafe extern "system" fn dashes(this: This<Style>, to: *mut f32, count: u32) {
    let own = &(*this).inner.dashes;
    (0..count as usize).for_each(|i| to.add(i).write(own.get(i).copied().unwrap_or(0.0)));
}

/// D2D1_DRAWING_STATE_DESCRIPTION
#[repr(C)]
#[derive(Clone, Copy)]
pub struct State {
    pub hard: u32,
    pub text: u32,
    pub marks: [u64; 2],
    pub turn: [f32; 6],
}
impl State {
    pub const NEW: State = State { hard: 0, text: 0, marks: [0; 2], turn: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
}
pub struct StateBlock {
    factory: Ref<Factory>,
    pub state: RefCell<(State, Option<Held>)>,
}
kind!(StateBlock, [RESOURCE, BLOCK], 8, [factory_of::<StateBlock>, block_get, block_set, block_set_params, block_params]);
impl Owned for StateBlock {
    fn factory(&self) -> &Ref<Factory> {
        &self.factory
    }
}
pub unsafe fn block(factory: Ref<Factory>, state: *const State, params: *mut ()) -> Ref<StateBlock> {
    let state = if state.is_null() { State::NEW } else { *state };
    Ref::new(StateBlock { factory, state: RefCell::new((state, held(params))) })
}
/// Hält ein Objekt fest, wenn es eins gibt.
pub unsafe fn held(object: *mut ()) -> Option<Held> {
    (!object.is_null()).then(|| Held::new(object))
}
/// Gibt ein festgehaltenes Objekt noch einmal heraus.
pub unsafe fn lend(held: &Option<Held>, result: *mut *mut ()) {
    result.write(held.as_ref().map_or(core::ptr::null_mut(), |held| {
        let raw = held.raw();
        com::hold(raw as u64);
        raw
    }));
}
unsafe extern "system" fn block_get(this: This<StateBlock>, to: *mut State) {
    to.write((*this).inner.state.borrow().0);
}
unsafe extern "system" fn block_set(this: This<StateBlock>, from: *const State) {
    (*this).inner.state.borrow_mut().0 = *from;
}
unsafe extern "system" fn block_set_params(this: This<StateBlock>, params: *mut ()) {
    (*this).inner.state.borrow_mut().1 = held(params);
}
unsafe extern "system" fn block_params(this: This<StateBlock>, result: *mut *mut ()) {
    lend(&(*this).inner.state.borrow().1, result);
}
