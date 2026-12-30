// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichenbefehle für die 3D-Karte der VM: das Format von virgl, wie es `virglrenderer` liest. Hier entstehen nur Zahlen, geschickt werden
//! sie mit `Gpu::submit`.
//!
//! Jeder Befehl beginnt mit einem Wort aus Befehl, Art des Objekts und Länge. Schattierer stehen als Text da (TGSI).
use alloc::vec::Vec;
use grafik::Rect;

const CREATE: u32 = 1;
const BIND: u32 = 2;
const DESTROY: u32 = 3;
const VIEWPORT: u32 = 4;
const TARGET: u32 = 5;
const DRAW: u32 = 8;
const VIEWS: u32 = 10;
const CONSTANTS: u32 = 12;
const SCISSOR: u32 = 15;
const SAMPLERS: u32 = 18;
const BIND_SHADER: u32 = 31;

const BLEND: u32 = 1;
const RASTER: u32 = 2;
const DEPTH: u32 = 3;
const SHADER: u32 = 4;
const ELEMENTS: u32 = 5;
const VIEW: u32 = 6;
const SAMPLER: u32 = 7;
const SURFACE: u32 = 8;

/// Dreiecke, von denen sich jedes zwei Ecken mit dem davor teilt
const STRIP: u32 = 5;
/// Kein Befehl darf länger sein, seine Länge hat nur 16 Bit.
const MOST: usize = 0xffff;

#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u32)]
pub enum Stage {
    Vertex = 0,
    Fragment = 1,
}

/// Eine Folge von Befehlen. Nummern von Objekten vergibt, wer sie benutzt, 0 ist keine.
#[derive(Default)]
pub struct Stream {
    words: Vec<u32>,
    /// Höhe des Ziels, wenn seine erste Zeile auf der Karte die letzte ist, sonst 0
    turned: i32,
}
impl Stream {
    pub fn words(&self) -> &[u32] {
        &self.words
    }
    fn put(&mut self, command: u32, object: u32, values: &[u32]) {
        assert!(values.len() <= MOST);
        self.words.push(command | object << 8 | (values.len() as u32) << 16);
        self.words.extend_from_slice(values);
    }
    /// Legt einen Schattierer an. `text` ist TGSI.
    pub fn shader(&mut self, id: u32, stage: Stage, text: &str) {
        let length = text.len() + 1;
        // So viele Wörter, wie die Karte höchstens für ihn vorsieht. Sie rechnet mit einem je Zeichen.
        let mut values = Vec::from([id, stage as u32, length as u32, length as u32, 0]);
        let mut bytes = text.bytes().chain([0]).peekable();
        while bytes.peek().is_some() {
            values.push(u32::from_le_bytes([(); 4].map(|()| bytes.next().unwrap_or(0))));
        }
        self.put(CREATE, SHADER, &values);
    }
    pub fn use_shader(&mut self, id: u32, stage: Stage) {
        self.put(BIND_SHADER, 0, &[id, stage as u32]);
    }
    /// Alles, was für flache Bilder nie wechselt: nicht mischen, keine Tiefe, keine Rückseiten, Lesen ohne Glätten.
    pub fn flat_state(&mut self, id: u32) {
        let every = 0xf << 27;
        self.put(CREATE, BLEND, &[id, 0, 0, every, every, every, every, every, every, every, every]);
        self.put(BIND, BLEND, &[id]);
        self.put(CREATE, DEPTH, &[id + 1, 0, 0, 0, 0]);
        self.put(BIND, DEPTH, &[id + 1]);
        // Scheren, und die Mitte eines Punkts liegt bei einem halben.
        self.put(CREATE, RASTER, &[id + 2, 1 << 1 | 1 << 14 | 1 << 29, 1f32.to_bits(), 0, 0, 1f32.to_bits(), 0, 0, 0]);
        self.put(BIND, RASTER, &[id + 2]);
        self.put(CREATE, ELEMENTS, &[id + 3]);
        self.put(BIND, ELEMENTS, &[id + 3]);
        // Am Rand gilt der letzte Punkt, in allen drei Richtungen.
        let clamp = 2 | 2 << 3 | 2 << 6;
        self.put(CREATE, SAMPLER, &[id + 4, clamp | 2 << 11, 0, 0, 0, 0, 0, 0, 0]);
    }
    /// So viele Nummern belegt `flat_state`.
    pub const STATE: u32 = 5;
    /// Eine Fläche, in die gezeichnet wird
    pub fn surface(&mut self, id: u32, resource: u32, format: u32) {
        self.put(CREATE, SURFACE, &[id, resource, format, 0, 0]);
    }
    /// Eine Fläche, aus der Schattierer lesen
    pub fn view(&mut self, id: u32, resource: u32, format: u32) {
        // Rot, Grün, Blau und Deckkraft bleiben, wie sie sind.
        self.put(CREATE, VIEW, &[id, resource, format, 0, 0, 1 << 3 | 2 << 6 | 3 << 9]);
    }
    pub fn destroy_surface(&mut self, id: u32) {
        self.put(DESTROY, SURFACE, &[id]);
    }
    pub fn destroy_view(&mut self, id: u32) {
        self.put(DESTROY, VIEW, &[id]);
    }
    /// Zeichnet ab jetzt hierhin, mit `CORNERS`. Bilder aus `Gpu::prepare` liegen auf der Karte verkehrt herum, Flächen aus `sheet` nicht.
    pub fn target(&mut self, surface: u32, width: i32, height: i32, turned: bool) {
        self.turned = if turned { height } else { 0 };
        let way = 1f32.to_bits() | u32::from(turned) << 31;
        self.constants(Stage::Vertex, &[whole_bits(width as u32), whole_bits(height as u32), way, 0]);
        self.put(TARGET, 0, &[1, 0, surface]);
        let half = |side: i32| half_bits(side as u32);
        self.put(VIEWPORT, 0, &[0, half(width), half(height), 0.5f32.to_bits(), half(width), half(height), 0.5f32.to_bits()]);
    }
    /// Ab der ersten Zeile von `target` gezählt
    pub fn scissor(&mut self, area: &Rect) {
        let area = if self.turned == 0 { *area } else { Rect { top: self.turned - area.bottom, bottom: self.turned - area.top, ..*area } };
        let corner = |x: i32, y: i32| x.max(0) as u32 & 0xffff | (y.max(0) as u32) << 16;
        self.put(SCISSOR, 0, &[0, corner(area.left, area.top), corner(area.right, area.bottom)]);
    }
    /// `sampler` ist die Nummer aus `flat_state` plus vier.
    pub fn read_from(&mut self, sampler: u32, views: &[u32]) {
        let list = |fill: &dyn Fn(usize) -> u32| [Stage::Fragment as u32, 0].into_iter().chain((0..views.len()).map(fill)).collect::<Vec<_>>();
        self.put(VIEWS, 0, &list(&|at| views[at]));
        self.put(SAMPLERS, 0, &list(&|_| sampler));
    }
    /// Werte für `CONST[…]`, je vier Wörter
    pub fn constants(&mut self, stage: Stage, values: &[u32]) {
        self.put(CONSTANTS, 0, &[&[stage as u32, 0], values].concat());
    }
    /// Ein Viereck über die ganze Fläche. Wo es ankommt, bestimmt `scissor`.
    pub fn draw(&mut self) {
        self.put(DRAW, 0, &[0, 4, STRIP, 0, 1, 0, 0, 0, 0, 0, 3, 0]);
    }
}
/// Eine ganze Zahl als Gleitkommazahl
fn whole_bits(value: u32) -> u32 {
    half_bits(value) + if value == 0 { 0 } else { 1 << 23 }
}
/// Die Hälfte einer Länge als Gleitkommazahl, ohne mit solchen zu rechnen: Der Kernel benutzt ihre Register nicht.
fn half_bits(value: u32) -> u32 {
    if value == 0 {
        return 0;
    }
    let top = value.ilog2();
    assert!(top < 24);
    (top + 126) << 23 | (value << (23 - top)) & 0x7f_ffff
}

/// Stellt ein Viereck über die ganze Fläche, ohne dass dafür Ecken im Speicher liegen. `CONST[0].xy` ist ihre Größe als Gleitkommazahl,
/// `z` ist -1, wenn sie verkehrt herum liegt. `Stream::target` setzt beides.
/// Der Schattierer für die Punkte bekommt damit die Stelle: `IN[0].xy`, die Mitte des ersten Punkts ist (0,5, 0,5).
///
/// Die Nummer der Ecke wird sofort zur Gleitkommazahl: `virglrenderer` reicht `SV[0]` als Bits einer solchen weiter, und so kleine Zahlen macht
/// die Karte dabei zu 0, sobald man etwas anderes mit ihr rechnet.
pub const CORNERS: &str = "VERT
DCL SV[0], VERTEXID
DCL OUT[0], POSITION
DCL OUT[1], GENERIC[0]
DCL CONST[0]
DCL TEMP[0..1]
IMM[0] FLT32 { 2.0, -1.0, 0.0, 1.0 }
IMM[1] FLT32 { 0.5, -2.0, 0.0, 0.0 }
  0: U2F TEMP[0].z, SV[0].xxxx
  1: MUL TEMP[0].y, TEMP[0].zzzz, IMM[1].xxxx
  2: FLR TEMP[0].y, TEMP[0].yyyy
  3: MAD TEMP[0].x, TEMP[0].yyyy, IMM[1].yyyy, TEMP[0].zzzz
  4: MAD TEMP[1].xy, TEMP[0].xyyy, IMM[0].xxxx, IMM[0].yyyy
  5: MUL TEMP[1].y, TEMP[1].yyyy, CONST[0].zzzz
  6: MOV TEMP[1].zw, IMM[0].zzzw
  7: MOV OUT[0], TEMP[1]
  8: MUL TEMP[0].xy, TEMP[0].xyyy, CONST[0].xyyy
  9: MOV TEMP[0].zw, IMM[0].zzzw
 10: MOV OUT[1], TEMP[0]
 11: END
";
