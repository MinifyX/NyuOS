// SPDX-License-Identifier: GPL-2.0-or-later
//! 3D mit der Karte der VM: Kontexte, Flächen auf der Karte, Zeichenbefehle und Zäune (Virtual I/O Device 1.x, „Device Operation: controlq (3d)“).
//!
//! Ein Zaun ist ein Auftrag, den die Karte erst beantwortet, wenn sie mit allem davor fertig ist. Was in den Befehlen steht, prüft sie
//! selbst und sagt nicht, ob es ihr gefallen hat. Ob ein Bild stimmt, weiß deshalb nur, wer es mit `fetch` zurückholt.
use super::*;
use crate::scheduler::Mutex;

const CREATE_CONTEXT: u32 = 0x200;
const DESTROY_CONTEXT: u32 = 0x201;
const JOIN: u32 = 0x202;
const LEAVE: u32 = 0x203;
const CREATE_3D: u32 = 0x204;
const TO_CARD: u32 = 0x205;
const FROM_CARD: u32 = 0x206;
const SUBMIT: u32 = 0x207;
const GET_SKILL: u32 = 0x108;
const GET_SKILL_DATA: u32 = 0x109;
const SKILL: u32 = 0x1102;
const SKILL_DATA: u32 = 0x1103;
/// Schalter im Kopf: erst antworten, wenn alles davor fertig ist
const FENCED: u32 = 1;

/// Zeichenbefehle je Auftrag: 64 KB, davon geht der Kopf ab.
const STREAM_ORDER: usize = 4;
const STREAM_ROOM: usize = (PAGE as usize) << STREAM_ORDER;
const STREAM_HEAD: usize = HEAD + 8;
pub const MOST_WORDS: usize = (STREAM_ROOM - STREAM_HEAD) / 4;
/// Mehr Fähigkeiten merken wir uns nicht.
const MOST_SKILLS: usize = 8;

/// Welche Befehle die Karte versteht („capset“)
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Skill {
    pub kind: u32,
    pub version: u32,
    /// Länge ihrer Beschreibung in Bytes
    pub size: u32,
}
impl Skill {
    pub const VIRGL: u32 = 1;
    pub const VIRGL_2: u32 = 2;
    pub fn name(&self) -> &'static str {
        match self.kind {
            Self::VIRGL => "virgl",
            Self::VIRGL_2 => "virgl 2",
            3 => "gfxstream",
            4 => "Venus",
            5 => "cross-domain",
            6 => "DRM",
            _ => "unbekannt",
        }
    }
}
/// Was sich aus der Beschreibung für virgl lesen lässt
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Version der Sprache für Schattierer, 130 = 1.30
    pub language: u32,
    /// Lassen sich Bilder mit `CLEAR` lesen und beschreiben?
    pub reads: bool,
    pub paints: bool,
}

pub(super) struct Three {
    streams: [u64; STREAMS],
    passed: Event,
    next_context: AtomicU32,
    /// Kleine Fläche für `nudge`, seit dem ersten Kontext
    probe: Mutex<Option<Image>>,
}
impl Three {
    pub fn new() -> Option<Self> {
        let mut streams = [0; STREAMS];
        for at in 0..STREAMS {
            let Some(room) = frames::allocate(STREAM_ORDER) else {
                streams[..at].iter().for_each(|&room| unsafe { frames::free(room, STREAM_ORDER) });
                return None;
            };
            streams[at] = room;
        }
        Some(Three { streams, passed: Event::new(false), next_context: AtomicU32::new(0), probe: Mutex::new(None) })
    }
}

/// Eigener Bereich auf der Karte: Was in einem liegt, sieht der andere nicht.
pub struct Context(u32);
impl Context {
    /// Gehört zu keinem.
    pub const NONE: Self = Context(0);
}
/// Nummer eines Zauns
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fence(u64);

/// Kopf mit Kontext und vielleicht einem Zaun, dahinter die Werte
fn headed<const N: usize>(kind: u32, fence: u64, context: u32, values: [u32; N]) -> impl Iterator<Item = u32> {
    [kind, if fence == 0 { 0 } else { FENCED }, fence as u32, (fence >> 32) as u32, context, 0].into_iter().chain(values)
}
/// Wofür eine Fläche gedacht ist: hineinzeichnen, daraus lesen, zeigen
const TARGET: u32 = 1 << 1;
const READ: u32 = 1 << 3;
const SCREEN: u32 = 1 << 18;
/// Auftrag für eine Fläche mit Breite und Höhe
fn flat(id: u32, width: i32, height: i32, format: u32, purpose: u32, top_first: u32) -> impl Iterator<Item = u32> {
    headed(CREATE_3D, 0, 0, [id, 2, format, purpose, width as u32, height as u32, 1, 1, 0, 0, top_first, 0])
}
/// Quader für eine Übertragung, dahinter Stelle im Speicher, Fläche, Stufe, Zeilenlänge und Lagenlänge
fn transfer(image: &Image, area: &Rect) -> [u32; 12] {
    let [x, y, w, h] = rect(area);
    let line = image.width as u32 * 4;
    let start = u64::from(y) * u64::from(line) + u64::from(x) * 4;
    [x, y, 0, w, h, 1, start as u32, (start >> 32) as u32, image.id, 0, line, 0]
}

impl Image {
    pub fn id(&self) -> u32 {
        self.id
    }
    pub fn bounds(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }
    /// Füllt einen Teil des eigenen Speichers, `fill` bekommt Zeile, erste Spalte und die Punkte. Auf die Karte kommt er mit `Gpu::upload`.
    pub fn fill(&mut self, area: &Rect, mut fill: impl FnMut(i32, i32, &mut [u32])) {
        let area = area.meet(&self.bounds());
        for y in if area.is_empty() { 0..0 } else { area.top..area.bottom } {
            fill(y, area.left, unsafe { core::slice::from_raw_parts_mut(self.at(area.left, y), area.width() as usize) });
        }
    }
    /// Liest eine Zeile aus dem eigenen Speicher, nach `Gpu::fetch`.
    #[cfg(feature = "selftest")]
    pub fn line(&self, y: i32) -> &[u32] {
        assert!((0..self.height).contains(&y));
        unsafe { core::slice::from_raw_parts(self.at(0, y), self.width as usize) }
    }
    fn at(&self, x: i32, y: i32) -> *mut u32 {
        let piece = pointer(self.pieces[(y / self.rows) as usize]).cast::<u32>();
        unsafe { piece.add(((y % self.rows) * self.width + x) as usize) }
    }
}

impl Gpu {
    pub fn is_3d(&self) -> bool {
        self.three.is_some()
    }
    fn three(&self) -> Result<&Three, Status> {
        self.three.as_ref().ok_or(Status::NOT_SUPPORTED)
    }
    /// Ein Wort der letzten Antwort hinter ihrem Kopf. Zu kurze Antworten sind dort 0, siehe `ask`.
    fn answered(&self, at: usize) -> u32 {
        assert!(HEAD + 4 * at < PAGE as usize);
        unsafe { pointer(self.answer + (HEAD + 4 * at) as u64).cast::<u32>().read_volatile() }
    }
    /// Alles, was die Karte von sich sagt. Was dabei nicht stimmen kann, fehlt.
    pub fn skills(&self) -> Vec<Skill> {
        let _turn = self.turn.lock();
        let count = if self.is_3d() { read!(*self.config.add(3)).min(MOST_SKILLS as u32) } else { 0 };
        (0..count).filter_map(|at| {
            let known = self.ask(words(GET_SKILL, [at, 0])) == Ok(SKILL);
            let skill = Skill { kind: self.answered(0), version: self.answered(1), size: self.answered(2) };
            (known && skill.kind != 0 && skill.size != 0).then_some(skill)
        }).collect()
    }
    /// Grenzen der Karte für virgl. Fehlt die Beschreibung oder passt sie nicht in eine Antwort, gibt es keine.
    pub fn limits(&self, skills: &[Skill]) -> Option<Limits> {
        // Vorn stehen die Version, vier Listen mit je 16 Wörtern, ein Wort mit Schaltern und die Sprache.
        const LANGUAGE: usize = 1 + 4 * 16 + 1;
        let skill = skills.iter().filter(|skill| matches!(skill.kind, Skill::VIRGL | Skill::VIRGL_2)).max_by_key(|skill| skill.kind)?;
        if (skill.size as usize) < 4 * (LANGUAGE + 1) || skill.size as usize > PAGE as usize - HEAD {
            return None;
        }
        let _turn = self.turn.lock();
        if self.ask(words(GET_SKILL_DATA, [skill.kind, skill.version])) != Ok(SKILL_DATA) {
            return None;
        }
        let knows = |list: usize, format: u32| self.answered(1 + 16 * list + format as usize / 32) & 1 << (format % 32) != 0;
        Some(Limits { language: self.answered(LANGUAGE), reads: knows(0, CLEAR), paints: knows(1, CLEAR) })
    }
    pub fn context(&self, name: &str) -> Result<Context, Status> {
        let three = self.three()?;
        {
            let mut probe = three.probe.lock();
            if probe.is_none() {
                *probe = Some(self.surface(1, 1, false)?);
            }
        }
        let _turn = self.turn.lock();
        let id = three.next_context.fetch_add(1, Ordering::Relaxed) + 1;
        let length = name.len().min(63);
        let mut label = [0u32; 16];
        name.bytes().take(length).enumerate().for_each(|(at, byte)| label[at / 4] |= u32::from(byte) << (at % 4 * 8));
        self.order(headed(CREATE_CONTEXT, 0, id, [length as u32, 0]).chain(label))?;
        Ok(Context(id))
    }
    /// Verwirft den Kontext mit allem, was darin angelegt wurde. Flächen gehören danach in `discard`.
    pub fn end(&self, context: Context) {
        let _turn = self.turn.lock();
        let _ = self.order(headed(DESTROY_CONTEXT, 0, context.0, []));
    }
    /// Eine Fläche auf der Karte mit gleich großem eigenem Speicher. Sie lässt sich lesen und mit `target` auch beschreiben.
    pub fn sheet(&self, context: &Context, width: i32, height: i32, target: bool) -> Result<Image, Status> {
        self.three()?;
        let image = self.surface(width, height, target)?;
        match self.join(context, &image) {
            Ok(()) => Ok(image),
            Err(status) => {
                self.discard(image);
                Err(status)
            }
        }
    }
    fn surface(&self, width: i32, height: i32, target: bool) -> Result<Image, Status> {
        self.make(width, height, |id| flat(id, width, height, CLEAR, if target { READ | TARGET } else { READ }, 0))
    }
    /// Ein Bild für den Bildschirm, wie `prepare`. QEMU unter Windows zeigt nur solche, die ausdrücklich dafür gedacht sind. Legt man sie mit
    /// dem Auftrag ohne 3D an, fehlt ihnen das, und die Karte lehnt sie beim Zeigen ab. Die erste Zeile ist wie dort oben.
    /// Im Format ohne Deckkraft scheitert dort jedes Hochladen, deshalb hat es welche. Am Bildschirm zählt sie nicht.
    pub(super) fn screen(&self, width: i32, height: i32) -> Result<Image, Status> {
        self.make(width, height, |id| flat(id, width, height, CLEAR, TARGET | SCREEN, 1))
    }
    /// Ab jetzt darf der Kontext diese Fläche benutzen, auch ein Bild aus `prepare`.
    pub fn join(&self, context: &Context, image: &Image) -> Result<(), Status> {
        let _turn = self.turn.lock();
        self.order(headed(JOIN, 0, context.0, [image.id, 0]))
    }
    /// Nummer des Bilds, das an diesem Ausgang zu sehen ist. `None`, solange noch keines da ist
    pub fn shown(&self, output: usize) -> Option<u32> {
        let output = self.inner.lock().outputs[output];
        (output.current.0 != 0 && !output.fresh).then_some(output.current.0)
    }
    /// Der Kontext darf in das Bild zeichnen, das an diesem Ausgang zu sehen ist.
    pub fn join_shown(&self, context: &Context, output: usize) -> Result<(), Status> {
        let images = self.images.lock();
        self.join(context, images[output].as_ref().ok_or(Status::INVALID_PARAMETER)?)
    }
    /// Und ab jetzt nicht mehr.
    pub fn part(&self, context: &Context, id: u32) {
        let _turn = self.turn.lock();
        let _ = self.order(headed(LEAVE, 0, context.0, [id, 0]));
    }
    /// Gibt eine Fläche frei, die nirgends zu sehen ist.
    pub fn discard(&self, image: Image) {
        let _turn = self.turn.lock();
        self.unref(image);
    }
    /// Bringt einen Teil des eigenen Speichers auf die Karte und wartet, bis sie ihn gelesen hat.
    pub fn upload(&self, context: &Context, image: &Image, area: &Rect) -> Result<(), Status> {
        self.carry(TO_CARD, context, image, area)
    }
    /// Holt einen Teil der Fläche in den eigenen Speicher. Alles davor ist dann gezeichnet.
    #[cfg(feature = "selftest")]
    pub fn fetch(&self, context: &Context, image: &Image, area: &Rect) -> Result<(), Status> {
        self.carry(FROM_CARD, context, image, area)
    }
    /// Wie `fetch`, für das Bild, das an diesem Ausgang zu sehen ist. `line` bekommt jede Zeile.
    #[cfg(feature = "selftest")]
    pub fn fetch_shown(&self, context: &Context, output: usize, mut line: impl FnMut(i32, &[u32])) -> Result<(), Status> {
        let images = self.images.lock();
        let image = images[output].as_ref().ok_or(Status::INVALID_PARAMETER)?;
        self.fetch(context, image, &image.bounds())?;
        (0..image.height).for_each(|y| line(y, image.line(y)));
        Ok(())
    }
    fn carry(&self, kind: u32, context: &Context, image: &Image, area: &Rect) -> Result<(), Status> {
        self.three()?;
        let area = area.meet(&image.bounds());
        if area.is_empty() {
            return Ok(());
        }
        let _turn = self.turn.lock();
        self.order(headed(kind, 0, context.0, transfer(image, &area)))
    }
    /// Schickt Zeichenbefehle, ohne auf das Ergebnis zu warten. Sind alle Plätze belegt, gibt es `DEVICE_BUSY`.
    pub fn submit(&self, context: &Context, stream: &virgl::Stream) -> Result<Fence, Status> {
        let (three, words) = (self.three()?, stream.words());
        if words.is_empty() || words.len() > MOST_WORDS {
            return Err(Status::INVALID_PARAMETER);
        }
        let mut inner = self.inner.lock();
        self.collect(&mut inner);
        let Some(at) = (0..STREAMS).find(|at| inner.free & 1 << (FIRST_STREAM + at) != 0) else {
            return Err(Status::DEVICE_BUSY);
        };
        inner.last_fence += 1;
        let fence = inner.last_fence;
        inner.fences[at] = fence;
        let room = pointer(three.streams[at]).cast::<u32>();
        let head = headed(SUBMIT, fence, context.0, [words.len() as u32 * 4, 0]);
        head.chain(words.iter().copied()).enumerate().for_each(|(at, word)| unsafe { room.add(at).write_volatile(word) });
        let slot = FIRST_STREAM + at;
        self.give(&mut inner, slot, (three.streams[at], STREAM_HEAD + words.len() * 4), (self.small + (slot * STEP + REPLY) as u64, HEAD));
        self.announce();
        Ok(Fence(fence))
    }
    /// Aus `collect`: Die Karte ist mit diesen Befehlen fertig.
    pub(super) fn collect_stream(&self, inner: &mut Inner, slot: usize) {
        let answer = pointer(self.small + (slot * STEP + REPLY) as u64).cast::<[u32; 5]>();
        let [kind, flags, low, high, _] = unsafe { answer.read_volatile() };
        let fence = core::mem::take(&mut inner.fences[slot - FIRST_STREAM]);
        // Eine Antwort auf einen anderen Zaun ist keine.
        if kind != DONE || flags & FENCED == 0 || u64::from(low) | u64::from(high) << 32 != fence {
            REFUSED.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(three) = &self.three {
            three.passed.set();
        }
    }
    pub fn has_passed(&self, fence: Fence) -> bool {
        let mut inner = self.inner.lock();
        self.collect(&mut inner);
        !inner.fences.contains(&fence.0)
    }
    /// Wartet auf einen Zaun. Nur einer zugleich
    pub fn wait_for(&self, fence: Fence) -> Result<(), Status> {
        let (three, limit) = (self.three()?, time::now() + 2 * SECOND);
        let mut pause = 15 * MILLISECOND;
        while !self.has_passed(fence) {
            if time::now() > limit {
                return Err(Status::IO_TIMEOUT);
            }
            if !three.passed.wait(time::now() + pause) && !self.has_passed(fence) {
                self.nudge(three)?;
                pause = (2 * pause).min(SECOND / 4);
            }
        }
        Ok(())
    }
    /// Unter ANGLE bleibt ein Zaun manchmal liegen, bis die Karte wieder etwas anderes tut, vor allem hinter Befehlen, die nichts zeichnen.
    /// Einen Punkt zurückzulesen, schiebt alles davor an.
    fn nudge(&self, three: &Three) -> Result<(), Status> {
        let probe = three.probe.lock();
        let Some(image) = &*probe else { return Ok(()) };
        self.carry(FROM_CARD, &Context::NONE, image, &image.bounds())
    }
}
