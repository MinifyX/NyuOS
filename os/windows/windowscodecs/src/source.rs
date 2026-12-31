// SPDX-License-Identifier: GPL-2.0-or-later
//! Alles, was Bildpunkte liefert (`IWICBitmapSource`): Bilder im Speicher, Umrechnen, Verkleinern, Ausschneiden und Drehen. Außer dem Bild
//! selbst hält nichts davon Punkte: Wer liest, bekommt sie jedes Mal frisch aus der Quelle.
use crate::{format::{Format, Target}, palette::Palette, *};
use core::{cell::UnsafeCell, sync::atomic::{AtomicI32, Ordering::SeqCst}};

pub const SOURCE: Guid = wic(0x120);
const BITMAP: Guid = wic(0x121);
const LOCK: Guid = wic(0x123);
pub const CONVERTER: Guid = wic(0x301);
const SCALER: Guid = wic(0x302);
const CLIPPER: Guid = guid(0xe4fb_cf03, 0x223d, 0x4e81, [0x93, 0x33, 0xd6, 0x35, 0x55, 0x6d, 0xd1, 0xb5]);
const ROTATOR: Guid = guid(0x5009_834f, 0x2d6a, 0x41ce, [0x9e, 0x1b, 0x17, 0xc5, 0xaf, 0xf7, 0xa7, 0x82]);
/// Größer wird kein Bild.
pub const MOST_BYTES: usize = 1 << 30;

/// WICRect
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}
impl Area {
    fn all([width, height]: [u32; 2]) -> Area {
        Area { x: 0, y: 0, width: width as i32, height: height as i32 }
    }
    /// Der verlangte Teil, ohne Angabe alles. Er muss ganz im Bild liegen.
    unsafe fn read(area: *const Area, size: [u32; 2]) -> Result<Area, u32> {
        if area.is_null() {
            return Ok(Area::all(size));
        }
        let area = area.read();
        let fits = |start: i32, length: i32, most: u32| start >= 0 && length > 0 && start as i64 + length as i64 <= most.into();
        if fits(area.x, area.width, size[0]) && fits(area.y, area.height, size[1]) { Ok(area) } else { Err(INVALID) }
    }
}
/// Wohin die Punkte kommen
#[derive(Clone, Copy)]
pub struct Out {
    pub stride: usize,
    pub data: *mut u8,
}
impl Out {
    unsafe fn row(&self, y: usize, bytes: usize) -> &mut [u8] {
        core::slice::from_raw_parts_mut(self.data.add(y * self.stride), bytes)
    }
}
pub trait Source: Kind {
    fn size(&self) -> Result<[u32; 2], u32>;
    fn format(&self) -> Result<Guid, u32>;
    fn density(&self) -> Result<[f64; 2], u32>;
    fn palette(&self) -> Result<(u32, Vec<u32>), u32>;
    /// `area` liegt im Bild, und `out` hat genug Platz.
    ///
    /// # Safety
    /// Das muss stimmen.
    unsafe fn pixels(&self, area: Area, out: Out) -> Result<(), u32>;
}

pub unsafe extern "system" fn size<T: Source>(this: This<T>, width: *mut u32, height: *mut u32) -> u32 {
    if width.is_null() || height.is_null() {
        return INVALID;
    }
    answer((*this).inner.size().map(|size| {
        width.write(size[0]);
        height.write(size[1]);
    }))
}
pub unsafe extern "system" fn pixel_format<T: Source>(this: This<T>, result: *mut Guid) -> u32 {
    (*this).inner.format().map_or_else(|error| error, |format| put(result, format))
}
pub unsafe extern "system" fn density<T: Source>(this: This<T>, x: *mut f64, y: *mut f64) -> u32 {
    if x.is_null() || y.is_null() {
        return INVALID;
    }
    answer((*this).inner.density().map(|both| {
        x.write_unaligned(both[0]);
        y.write_unaligned(both[1]);
    }))
}
pub unsafe extern "system" fn copy_palette<T: Source>(this: This<T>, target: *mut ()) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    answer((*this).inner.palette().and_then(|palette| palette::fill(target, palette)))
}
pub unsafe extern "system" fn copy_pixels<T: Source>(this: This<T>, area: *const Area, stride: u32, room: u32, data: *mut u8) -> u32 {
    let source = &(*this).inner;
    answer((|| {
        if data.is_null() {
            return Err(INVALID);
        }
        let area = Area::read(area, source.size()?)?;
        let (row, stride) = (format::find(&source.format()?)?.row(area.width as u32), stride as usize);
        if stride < row {
            return Err(INVALID);
        }
        if (area.height as usize - 1).checked_mul(stride).and_then(|all| all.checked_add(row)).is_none_or(|all| all > room as usize) {
            return Err(BUFFER);
        }
        source.pixels(area, Out { stride, data })
    })())
}

/// Irgendeine Quelle, unsere oder eine fremde
#[derive(Clone)]
pub struct Any(Held);
impl Any {
    pub unsafe fn new(object: *mut ()) -> Result<Any, u32> {
        if object.is_null() { Err(INVALID) } else { Ok(Any(Held::new(object))) }
    }
    pub fn size(&self) -> Result<[u32; 2], u32> {
        let mut size = [0; 2];
        let [width, height] = &mut size;
        unsafe { check(self.0.method::<unsafe extern "system" fn(*mut (), *mut u32, *mut u32) -> u32>(3)(self.0.raw(), width, height))? };
        if size.iter().all(|&side| (1..=i32::MAX as u32).contains(&side)) { Ok(size) } else { Err(INVALID) }
    }
    pub fn id(&self) -> Result<Guid, u32> {
        let mut id = [0; 16];
        unsafe { check(self.0.method::<unsafe extern "system" fn(*mut (), *mut Guid) -> u32>(4)(self.0.raw(), &mut id)).map(|()| id) }
    }
    pub fn format(&self) -> Result<&'static Format, u32> {
        format::find(&self.id()?)
    }
    pub fn density(&self) -> Result<[f64; 2], u32> {
        let (mut x, mut y) = (0.0, 0.0);
        unsafe { check(self.0.method::<unsafe extern "system" fn(*mut (), *mut f64, *mut f64) -> u32>(5)(self.0.raw(), &mut x, &mut y)).map(|()| [x, y]) }
    }
    pub fn palette(&self) -> Result<(u32, Vec<u32>), u32> {
        let palette = Ref::new(Palette::default());
        unsafe { check(self.0.method::<unsafe extern "system" fn(*mut (), *mut ()) -> u32>(6)(self.0.raw(), palette.raw()))? };
        let found = palette.0.lock().clone();
        Ok(found)
    }
    /// Die Farben, wenn das Format sie braucht
    fn colors(&self, format: &Format) -> Result<Vec<u32>, u32> {
        if format.kind == format::Kind::Index { Ok(self.palette()?.1) } else { Ok(Vec::new()) }
    }
    pub unsafe fn pixels(&self, area: Area, row: usize, out: Out) -> Result<(), u32> {
        let room = (area.height as usize - 1) * out.stride + row;
        check(self.0.method::<unsafe extern "system" fn(*mut (), *const Area, u32, u32, *mut u8) -> u32>(7)(self.0.raw(), &area, out.stride as u32,
            room.min(u32::MAX as usize) as u32, out.data))
    }
    /// Ein Teil als eigener Speicher, Zeile an Zeile
    fn part(&self, area: Area) -> Result<Vec<u8>, u32> {
        let row = self.format()?.row(area.width as u32);
        let mut data = space(row.checked_mul(area.height as usize))?;
        unsafe { self.pixels(area, row, Out { stride: row, data: data.as_mut_ptr() })? };
        Ok(data)
    }
    /// Das ganze Bild in einem anderen Format
    pub fn whole(&self, wanted: &Guid) -> Result<Vec<u8>, u32> {
        let (from, to, size) = (self.format()?, format::find(wanted)?, self.size()?);
        let (source, colors) = (self.part(Area::all(size))?, self.colors(from)?);
        let row = to.row(size[0]);
        let mut out = space(row.checked_mul(size[1] as usize))?;
        for (source, out) in source.chunks_exact(from.row(size[0])).zip(out.chunks_exact_mut(row)) {
            format::convert(from, &colors, source, to, &Target { palette: &[], threshold: 0.0 }, out, size[0] as usize);
        }
        Ok(out)
    }
    pub fn raw(&self) -> *mut () {
        self.0.raw()
    }
}
/// Nullen, wenn der Speicher reicht
pub fn space(bytes: Option<usize>) -> Result<Vec<u8>, u32> {
    let bytes = bytes.filter(|&bytes| bytes <= MOST_BYTES).ok_or(NO_MEMORY)?;
    let mut all = Vec::new();
    all.try_reserve_exact(bytes).map_err(|_| NO_MEMORY)?;
    all.resize(bytes, 0);
    Ok(all)
}

/// Wo die Punkte eines Bilds liegen
enum Memory {
    Own(UnsafeCell<Vec<u8>>),
    /// In einem Speicher, den sich Programme teilen. Er wird am Ende wieder gelöst.
    Shared { view: u64, start: *mut u8 },
}
/// Ein Bild im Speicher (`IWICBitmap`)
pub struct Bitmap {
    size: [u32; 2],
    stride: usize,
    format: &'static Format,
    memory: Memory,
    look: Mutex<([f64; 2], (u32, Vec<u32>))>,
    /// Wie viele gerade lesen, -1: einer schreibt
    locked: AtomicI32,
}
kind!(Bitmap, [BITMAP, SOURCE], 11, [size::<Bitmap>, pixel_format::<Bitmap>, density::<Bitmap>, copy_palette::<Bitmap>, copy_pixels::<Bitmap>,
    lock, set_palette, set_density]);
impl Drop for Bitmap {
    fn drop(&mut self) {
        if let Memory::Shared { view, .. } = self.memory {
            unsafe { UnmapViewOfFile(view) };
        }
    }
}
impl Bitmap {
    /// `data` hat genau `stride` mal Höhe Bytes.
    pub fn new(size: [u32; 2], format: &'static Format, stride: usize, data: Vec<u8>) -> Ref<Bitmap> {
        Bitmap::with(size, format, stride, Memory::Own(UnsafeCell::new(data)))
    }
    fn with(size: [u32; 2], format: &'static Format, stride: usize, memory: Memory) -> Ref<Bitmap> {
        Ref::new(Bitmap { size, stride, format, memory, look: Mutex::new(([0.0; 2], (0, Vec::new()))), locked: AtomicI32::new(0) })
    }
    pub fn empty(size: [u32; 2], format: &'static Format) -> Result<Ref<Bitmap>, u32> {
        if size.contains(&0) || size.iter().any(|&side| side > i32::MAX as u32) {
            return Err(INVALID);
        }
        let stride = format.row(size[0]).next_multiple_of(4);
        Ok(Bitmap::new(size, format, stride, space(stride.checked_mul(size[1] as usize))?))
    }
    pub fn shared(size: [u32; 2], format: &'static Format, stride: usize, view: u64, start: *mut u8) -> Ref<Bitmap> {
        Bitmap::with(size, format, stride, Memory::Shared { view, start })
    }
    /// Auflösung und Farben
    pub fn dress(&self, density: [f64; 2], colors: Vec<u32>) {
        *self.look.lock() = (density, (0, colors));
    }
    /// Ein Abzug von einer Quelle
    pub unsafe fn of(source: *mut (), area: Option<Area>) -> Result<Ref<Bitmap>, u32> {
        let source = Any::new(source)?;
        let (all, format) = (source.size()?, source.format()?);
        let area = match area {
            Some(area) => Area::read(&area, all)?,
            None => Area::all(all),
        };
        let bitmap = Bitmap::empty([area.width as u32, area.height as u32], format)?;
        source.pixels(area, format.row(area.width as u32), Out { stride: bitmap.stride, data: bitmap.start() })?;
        *bitmap.look.lock() = (source.density()?, (0, Vec::new()));
        if format.kind == format::Kind::Index {
            bitmap.look.lock().1 = source.palette()?;
        }
        Ok(bitmap)
    }
    fn start(&self) -> *mut u8 {
        match &self.memory {
            Memory::Own(data) => unsafe { (*data.get()).as_mut_ptr() },
            Memory::Shared { start, .. } => *start,
        }
    }
}
/// Zeilen, die um ganze Bytes versetzt sind, am Stück, sonst Punkt für Punkt
unsafe fn cut(from: Out, x: usize, y: usize, bits: usize, [width, height]: [usize; 2], out: Out) {
    let row = (width * bits).div_ceil(8);
    for line in 0..height {
        let source = core::slice::from_raw_parts(from.data.add((y + line) * from.stride), ((x + width) * bits).div_ceil(8));
        let target = out.row(line, row);
        if x * bits % 8 == 0 {
            target.copy_from_slice(&source[x * bits / 8..][..row]);
        } else {
            (0..width).for_each(|i| format::set_narrow(target, i, bits, format::narrow(source, x + i, bits)));
        }
    }
}
impl Source for Bitmap {
    fn size(&self) -> Result<[u32; 2], u32> {
        Ok(self.size)
    }
    fn format(&self) -> Result<Guid, u32> {
        Ok(self.format.id)
    }
    fn density(&self) -> Result<[f64; 2], u32> {
        Ok(self.look.lock().0)
    }
    fn palette(&self) -> Result<(u32, Vec<u32>), u32> {
        Some(self.look.lock().1.clone()).filter(|(_, colors)| !colors.is_empty()).ok_or(NO_PALETTE)
    }
    unsafe fn pixels(&self, area: Area, out: Out) -> Result<(), u32> {
        cut(Out { stride: self.stride, data: self.start() }, area.x as usize, area.y as usize, self.format.bits as usize, [area.width as usize, area.height as usize], out);
        Ok(())
    }
}
unsafe extern "system" fn set_palette(this: This<Bitmap>, new: *mut ()) -> u32 {
    answer(palette::read(new).map(|(kind, colors)| (*this).inner.look.lock().1 = (kind, palette::fitting((*this).inner.format, colors))))
}
unsafe extern "system" fn set_density(this: This<Bitmap>, x: f64, y: f64) -> u32 {
    (*this).inner.look.lock().0 = [x, y];
    OK
}
/// Direkter Zugriff auf den Speicher eines Bilds, solange es ihn gibt
struct Lock {
    bitmap: Ref<Bitmap>,
    area: Area,
    writes: bool,
}
kind!(Lock, [LOCK], 7, [lock_size, lock_stride, lock_data, lock_format]);
impl Drop for Lock {
    fn drop(&mut self) {
        self.bitmap.locked.fetch_add(if self.writes { 1 } else { -1 }, SeqCst);
    }
}
unsafe extern "system" fn lock(this: This<Bitmap>, area: *const Area, flags: u32, result: *mut *mut ()) -> u32 {
    if result.is_null() || !(1..=3).contains(&flags) {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    let area = match Area::read(area, (*this).inner.size) {
        // Ein Zeiger zeigt immer auf ein ganzes Byte.
        Ok(area) if (area.x as usize * (*this).inner.format.bits as usize).is_multiple_of(8) => area,
        Ok(_) => return INVALID,
        Err(error) => return error,
    };
    let writes = flags & 2 != 0;
    let next = |now: i32| if writes { (now == 0).then_some(-1) } else { (now >= 0).then_some(now + 1) };
    if (*this).inner.locked.try_update(SeqCst, SeqCst, next).is_err() {
        return LOCKED;
    }
    Ref::new(Lock { bitmap: Ref::of(this), area, writes }).give(result)
}
unsafe extern "system" fn lock_size(this: This<Lock>, width: *mut u32, height: *mut u32) -> u32 {
    if width.is_null() || height.is_null() {
        return INVALID;
    }
    width.write((*this).inner.area.width as u32);
    height.write((*this).inner.area.height as u32);
    OK
}
unsafe extern "system" fn lock_stride(this: This<Lock>, result: *mut u32) -> u32 {
    let lock = &(*this).inner;
    put(result, lock.bitmap.stride as u32)
}
unsafe extern "system" fn lock_data(this: This<Lock>, room: *mut u32, data: *mut *mut u8) -> u32 {
    if room.is_null() || data.is_null() {
        return INVALID;
    }
    let Lock { bitmap, area, .. } = &(*this).inner;
    let bits = bitmap.format.bits as usize;
    room.write(((area.height as usize - 1) * bitmap.stride + bitmap.format.row(area.width as u32)) as u32);
    data.write(bitmap.start().add(area.y as usize * bitmap.stride + area.x as usize * bits / 8));
    OK
}
unsafe extern "system" fn lock_format(this: This<Lock>, result: *mut Guid) -> u32 {
    let lock = &(*this).inner;
    put(result, lock.bitmap.format.id)
}

/// Eine Quelle hinter einer anderen. Ohne `Initialize` gibt es noch keine.
struct Behind<T>(Mutex<Option<(Any, T)>>);
impl<T> Default for Behind<T> {
    fn default() -> Self {
        Behind(Mutex::new(None))
    }
}
impl<T: Clone> Behind<T> {
    fn get(&self) -> Result<(Any, T), u32> {
        self.0.lock().clone().ok_or(WRONG_STATE)
    }
    unsafe fn set(&self, source: *mut (), how: impl FnOnce(&Any) -> Result<T, u32>) -> u32 {
        answer((|| {
            let source = Any::new(source)?;
            let how = how(&source)?;
            let mut place = self.0.lock();
            if place.is_some() {
                return Err(WRONG_STATE);
            }
            *place = Some((source, how));
            Ok(())
        })())
    }
}
/// Was alle davon gemeinsam haben: Auflösung und Farben kommen aus der Quelle.
macro_rules! passes_on {
    () => {
        fn density(&self) -> Result<[f64; 2], u32> {
            self.0.get()?.0.density()
        }
        fn palette(&self) -> Result<(u32, Vec<u32>), u32> {
            self.0.get()?.0.palette()
        }
    };
}

/// In ein anderes Format
#[derive(Default)]
pub struct Converter(Behind<Conversion>);
#[derive(Clone)]
struct Conversion {
    from: &'static Format,
    to: &'static Format,
    palette: (u32, Vec<u32>),
    threshold: f64,
}
kind!(Converter, [CONVERTER, SOURCE], 10, [size::<Converter>, pixel_format::<Converter>, density::<Converter>, copy_palette::<Converter>,
    copy_pixels::<Converter>, convert, can_convert]);
impl Source for Converter {
    fn size(&self) -> Result<[u32; 2], u32> {
        self.0.get()?.0.size()
    }
    fn format(&self) -> Result<Guid, u32> {
        Ok(self.0.get()?.1.to.id)
    }
    fn density(&self) -> Result<[f64; 2], u32> {
        self.0.get()?.0.density()
    }
    fn palette(&self) -> Result<(u32, Vec<u32>), u32> {
        Some(self.0.get()?.1.palette).filter(|(_, colors)| !colors.is_empty()).ok_or(NO_PALETTE)
    }
    unsafe fn pixels(&self, area: Area, out: Out) -> Result<(), u32> {
        let (source, Conversion { from, to, palette, threshold }) = self.0.get()?;
        let row = to.row(area.width as u32);
        if from.id == to.id {
            return source.pixels(area, row, out);
        }
        let (data, colors) = (source.part(area)?, source.colors(from)?);
        for (y, line) in data.chunks_exact(from.row(area.width as u32)).enumerate() {
            format::convert(from, &colors, line, to, &Target { palette: &palette.1, threshold }, out.row(y, row), area.width as usize);
        }
        Ok(())
    }
}
/// `dither` verteilt bei Windows den Fehler auf die Nachbarn. Hier gilt immer die nächste Farbe.
unsafe extern "system" fn convert(this: This<Converter>, source: *mut (), wanted: *const Guid, _dither: u32, colors: *mut (), threshold: f64, kind: u32) -> u32 {
    if wanted.is_null() {
        return INVALID;
    }
    (*this).inner.0.set(source, |source| {
        let (from, to) = (source.format()?, format::find(&*wanted)?);
        let palette = if to.kind != format::Kind::Index {
            (0, Vec::new())
        } else if from.id == to.id {
            source.palette()?
        } else if !colors.is_null() {
            palette::read(colors)?
        } else {
            let new = Ref::new(Palette::default());
            let most = 1 << to.bits;
            let make = |new: *mut ()| com::method::<unsafe extern "system" fn(*mut (), u32, i32) -> u32>(new as u64, 3)(new, kind, 0);
            match kind {
                0 => return Err(INVALID),
                1 => check(com::method::<unsafe extern "system" fn(*mut (), *mut (), u32, i32) -> u32>(new.raw() as u64, 5)(new.raw(), source.raw(), most, 0))?,
                _ => check(make(new.raw()))?,
            }
            let found = new.0.lock().clone();
            found
        };
        Ok(Conversion { from, to, palette: (palette.0, palette::fitting(to, palette.1)), threshold })
    })
}
unsafe extern "system" fn can_convert(_: This<Converter>, from: *const Guid, to: *const Guid, result: *mut i32) -> u32 {
    if from.is_null() || to.is_null() {
        return INVALID;
    }
    put(result, (format::find(&*from).is_ok() && format::find(&*to).is_ok()).into())
}

/// Ein Ausschnitt
#[derive(Default)]
pub struct Clipper(Behind<Area>);
kind!(Clipper, [CLIPPER, SOURCE], 9, [size::<Clipper>, pixel_format::<Clipper>, density::<Clipper>, copy_palette::<Clipper>, copy_pixels::<Clipper>, clip]);
impl Source for Clipper {
    fn size(&self) -> Result<[u32; 2], u32> {
        self.0.get().map(|(_, area)| [area.width as u32, area.height as u32])
    }
    fn format(&self) -> Result<Guid, u32> {
        self.0.get()?.0.id()
    }
    passes_on!();
    unsafe fn pixels(&self, area: Area, out: Out) -> Result<(), u32> {
        let (source, clip) = self.0.get()?;
        source.pixels(Area { x: clip.x + area.x, y: clip.y + area.y, ..area }, source.format()?.row(area.width as u32), out)
    }
}
unsafe extern "system" fn clip(this: This<Clipper>, source: *mut (), area: *const Area) -> u32 {
    if area.is_null() {
        return INVALID;
    }
    (*this).inner.0.set(source, |source| Area::read(area, source.size()?))
}

/// Gespiegelt und dann gedreht: 8 vertauscht links und rechts, 16 oben und unten, der Rest sind Vierteldrehungen im Uhrzeigersinn.
#[derive(Default)]
pub struct Rotator(Behind<u32>);
kind!(Rotator, [ROTATOR, SOURCE], 9, [size::<Rotator>, pixel_format::<Rotator>, density::<Rotator>, copy_palette::<Rotator>, copy_pixels::<Rotator>, rotate]);
impl Source for Rotator {
    fn size(&self) -> Result<[u32; 2], u32> {
        let (source, how) = self.0.get()?;
        source.size().map(|[width, height]| if how & 1 != 0 { [height, width] } else { [width, height] })
    }
    fn format(&self) -> Result<Guid, u32> {
        self.0.get()?.0.id()
    }
    passes_on!();
    unsafe fn pixels(&self, area: Area, out: Out) -> Result<(), u32> {
        let (source, how) = self.0.get()?;
        let (format, [width, height]) = (source.format()?, source.size()?.map(|side| side as i32));
        let turned = |x: i32, y: i32| {
            let (x, y) = match how & 3 {
                0 => (x, y),
                1 => (y, height - 1 - x),
                2 => (width - 1 - x, height - 1 - y),
                _ => (width - 1 - y, x),
            };
            (if how & 8 != 0 { width - 1 - x } else { x }, if how & 16 != 0 { height - 1 - y } else { y })
        };
        // Der Teil der Quelle, aus dem dieser Ausschnitt kommt
        let (a, b) = (turned(area.x, area.y), turned(area.x + area.width - 1, area.y + area.height - 1));
        let (left, top) = (a.0.min(b.0), a.1.min(b.1));
        let part = Area { x: left, y: top, width: (a.0 - b.0).abs() + 1, height: (a.1 - b.1).abs() + 1 };
        let (data, bits, step) = (source.part(part)?, format.bits as usize, format.row(part.width as u32));
        for y in 0..area.height {
            let row = out.row(y as usize, format.row(area.width as u32));
            for x in 0..area.width {
                let (from, line) = turned(area.x + x, area.y + y);
                let (from, x, line) = ((from - left) as usize, x as usize, &data[(line - top) as usize * step..][..step]);
                if bits < 8 {
                    format::set_narrow(row, x, bits, format::narrow(line, from, bits));
                } else {
                    row[x * bits / 8..][..bits / 8].copy_from_slice(&line[from * bits / 8..][..bits / 8]);
                }
            }
        }
        Ok(())
    }
}
unsafe extern "system" fn rotate(this: This<Rotator>, source: *mut (), how: u32) -> u32 {
    if how & !0x1b != 0 {
        return INVALID;
    }
    (*this).inner.0.set(source, |_| Ok(how))
}

/// Größer oder kleiner. Die Stufen heißen wie bei Windows, die Werte weichen bei weichen Übergängen leicht ab.
#[derive(Default)]
pub struct Scaler(Behind<([u32; 2], u32)>);
kind!(Scaler, [SCALER, SOURCE], 9, [size::<Scaler>, pixel_format::<Scaler>, density::<Scaler>, copy_palette::<Scaler>, copy_pixels::<Scaler>, scale]);
impl Source for Scaler {
    fn size(&self) -> Result<[u32; 2], u32> {
        self.0.get().map(|(_, (size, _))| size)
    }
    fn format(&self) -> Result<Guid, u32> {
        self.0.get()?.0.id()
    }
    passes_on!();
    unsafe fn pixels(&self, area: Area, out: Out) -> Result<(), u32> {
        let (source, (size, mode)) = self.0.get()?;
        let (format, from) = (source.format()?, source.size()?);
        let all = Area::all(from);
        let (data, step, bytes) = (source.part(all)?, format.row(from[0]), format.bits as usize / 8);
        let columns = weights(from[0], size[0], area.x as u32, area.width as u32, mode);
        let rows = weights(from[1], size[1], area.y as u32, area.height as u32, mode);
        for (y, (top, down)) in rows.iter().enumerate() {
            let target = out.row(y, format.row(area.width as u32));
            for (x, (left, across)) in columns.iter().enumerate() {
                let place = &mut target[x * bytes..][..bytes];
                if mode == 0 {
                    place.copy_from_slice(&data[top * step + left * bytes..][..bytes]);
                    continue;
                }
                for (channel, place) in place.iter_mut().enumerate() {
                    let sum: f32 = down.iter().enumerate().map(|(i, high)| {
                        let line = &data[(top + i) * step + left * bytes + channel..];
                        high * across.iter().enumerate().map(|(j, wide)| wide * f32::from(line[j * bytes])).sum::<f32>()
                    }).sum();
                    *place = (sum + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        }
        Ok(())
    }
}
/// Zu jedem Punkt des Ziels: der erste der Quelle und die Anteile von ihm an
fn weights(from: u32, to: u32, start: u32, count: u32, mode: u32) -> Vec<(usize, Vec<f32>)> {
    let step = f64::from(from) / f64::from(to);
    let shrinks = matches!(mode, 3 | 4) && step > 1.0;
    // Beim Verkleinern zählt jeder Punkt mit, so weit er unter dem neuen liegt.
    let spread = if shrinks { step } else { 1.0 };
    let curve = |distance: f64| {
        let x = if distance < 0.0 { -distance } else { distance };
        match mode {
            2 | 4 if x < 1.0 => 1.5 * x * x * x - 2.5 * x * x + 1.0,
            2 | 4 if x < 2.0 => -0.5 * x * x * x + 2.5 * x * x - 4.0 * x + 2.0,
            2 | 4 => 0.0,
            _ => (1.0 - x).max(0.0),
        }
    };
    (start..start + count).map(|at| {
        let middle = (f64::from(at) + 0.5) * step;
        if mode == 0 {
            return ((middle as usize).min(from as usize - 1), vec![1.0]);
        }
        let low = |value: f64| (value.max(0.0) as usize).min(from as usize - 1);
        if mode == 3 && shrinks {
            let (left, right) = (middle - step / 2.0, middle + step / 2.0);
            let (first, last) = (low(left), low(right - 1e-9));
            let parts = (first..=last).map(|i| (((i + 1) as f64).min(right) - (i as f64).max(left)).max(0.0) / step);
            return (first, parts.map(|part| part as f32).collect());
        }
        let reach = if matches!(mode, 2 | 4) { 2.0 } else { 1.0 } * spread;
        let (first, last) = (low(middle - 0.5 - reach + 1.0), low(middle - 0.5 + reach));
        let mut parts = vec![0.0; last - first + 1];
        // Was über den Rand hinausragt, zählt für den Punkt am Rand.
        let mut place = (middle - 0.5 - reach) as i64 - 1;
        let mut sum = 0.0;
        while place as f64 <= middle - 0.5 + reach {
            let part = curve((place as f64 + 0.5 - middle) / spread);
            parts[(place.clamp(first as i64, last as i64) as usize) - first] += part;
            sum += part;
            place += 1;
        }
        (first, parts.into_iter().map(|part| (part / sum) as f32).collect())
    }).collect()
}
unsafe extern "system" fn scale(this: This<Scaler>, source: *mut (), width: u32, height: u32, mode: u32) -> u32 {
    if width == 0 || height == 0 || width.max(height) > i32::MAX as u32 || mode > 4 {
        return INVALID;
    }
    (*this).inner.0.set(source, |source| {
        let format = source.format()?;
        // Nummern und gepackte Farben lassen sich nicht mischen, dafür kommt zuerst ein anderes Format.
        let mixes = format.depth == 8 && format.kind != format::Kind::Index;
        if mixes || mode == 0 && format.bits >= 8 { Ok(([width, height], mode)) } else { Err(BAD_FORMAT) }
    })
}
