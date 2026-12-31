// SPDX-License-Identifier: GPL-2.0-or-later
//! Was es gibt: Auskunft über Leser, Schreiber und Bildformate (`IWICComponentInfo` und alles darunter)
use crate::{decode, encode, format::Format, *};

const COMPONENT: Guid = guid(0x23bc_3f0a, 0x698b, 0x4357, [0x88, 0x6b, 0xf2, 0x4d, 0x50, 0x67, 0x13, 0x34]);
const CODEC: Guid = guid(0xe87a_44c4, 0xb76e, 0x4c47, [0x8b, 0x09, 0x29, 0x8e, 0xb1, 0x2a, 0x27, 0x14]);
const DECODER: Guid = guid(0xd8cd_007f, 0xd08f, 0x4191, [0x9b, 0xfc, 0x23, 0x6e, 0xa7, 0xf0, 0xe4, 0xb5]);
const ENCODER: Guid = guid(0x94c9_b4ee, 0xa09f, 0x4f92, [0x8a, 0x1e, 0x4a, 0x9b, 0xce, 0x7e, 0x76, 0xfb]);
const PIXELS: Guid = guid(0xe8ed_a601, 0x3d48, 0x431a, [0xab, 0x44, 0x69, 0x05, 0x9b, 0xe8, 0x8b, 0xbe]);
const PIXELS_2: Guid = guid(0xa9db_33a2, 0xaf5f, 0x43c7, [0xb6, 0x79, 0x74, 0xf5, 0x98, 0x4b, 0x5a, 0xa4]);
const MICROSOFT: Guid = guid(0xf0e7_49ca, 0xedef, 0x4589, [0xa7, 0x3a, 0xee, 0x0e, 0x62, 0x6a, 0x2a, 0x2b]);

pub struct Codec {
    pub short: &'static str,
    name: &'static str,
    pub container: Guid,
    reads: Guid,
    /// Nur PNG und BMP schreiben wir auch.
    pub writes: Option<Guid>,
    mime: &'static str,
    ends: &'static str,
    starts: &'static [&'static [u8]],
    is_animated: bool,
    is_lossless: bool,
    is_multiple: bool,
}
const fn png_like(a: u32, b: u16, c: u16, d: [u8; 8]) -> Option<Guid> {
    Some(guid(a, b, c, d))
}
static CODECS: [Codec; 7] = [
    Codec { short: "bmp", name: "BMP", container: guid(0x0af1_d87e, 0xfcfe, 0x4188, [0xbd, 0xeb, 0xa7, 0x90, 0x64, 0x71, 0xcb, 0xe3]),
        reads: guid(0x6b46_2062, 0x7cbf, 0x400d, [0x9f, 0xdb, 0x81, 0x3d, 0xd1, 0x0f, 0x27, 0x78]),
        writes: png_like(0x69be_8bb4, 0xd66d, 0x47c8, [0x86, 0x5a, 0xed, 0x15, 0x89, 0x43, 0x37, 0x82]),
        mime: "image/bmp", ends: ".bmp,.dib,.rle", starts: &[b"BM"], is_animated: false, is_lossless: true, is_multiple: false },
    Codec { short: "png", name: "PNG", container: guid(0x1b7c_faf4, 0x713f, 0x473c, [0xbb, 0xcd, 0x61, 0x37, 0x42, 0x5f, 0xae, 0xaf]),
        reads: guid(0x389e_a17b, 0x5078, 0x4cde, [0xb6, 0xef, 0x25, 0xc1, 0x51, 0x75, 0xc7, 0x51]),
        writes: png_like(0x2794_9969, 0x876a, 0x41d7, [0x94, 0x47, 0x56, 0x8f, 0x6a, 0x35, 0xa4, 0xdc]),
        mime: "image/png", ends: ".png", starts: &[b"\x89PNG\r\n\x1a\n"], is_animated: false, is_lossless: true, is_multiple: false },
    Codec { short: "ico", name: "ICO", container: guid(0xa3a8_60c4, 0x338f, 0x4c17, [0x91, 0x9a, 0xfb, 0xa4, 0xb5, 0x62, 0x8f, 0x21]),
        reads: guid(0xc61b_fcdf, 0x2e0f, 0x4aad, [0xa8, 0xd7, 0xe0, 0x6b, 0xaf, 0xeb, 0xcd, 0xfe]), writes: None,
        mime: "image/ico,image/x-icon", ends: ".ico,.icon", starts: &[b"\0\0\x01\0"], is_animated: false, is_lossless: true, is_multiple: true },
    Codec { short: "jpg", name: "JPEG", container: guid(0x19e4_a5aa, 0x5662, 0x4fc5, [0xa0, 0xc0, 0x17, 0x58, 0x02, 0x8e, 0x10, 0x57]),
        reads: guid(0x9456_a480, 0xe88b, 0x43ea, [0x9e, 0x73, 0x0b, 0x2d, 0x9b, 0x71, 0xb1, 0xca]), writes: None,
        mime: "image/jpeg,image/jpe,image/jpg", ends: ".jpeg,.jpe,.jpg,.jfif,.exif", starts: &[b"\xff\xd8\xff"], is_animated: false, is_lossless: false, is_multiple: false },
    Codec { short: "gif", name: "GIF", container: guid(0x1f8a_5601, 0x7d4d, 0x4cbd, [0x9c, 0x82, 0x1b, 0xc8, 0xd4, 0xee, 0xb9, 0xa5]),
        reads: guid(0x381d_da3c, 0x9ce9, 0x4834, [0xa2, 0x3e, 0x1f, 0x98, 0xf8, 0xfc, 0x52, 0xbe]), writes: None,
        mime: "image/gif", ends: ".gif", starts: &[b"GIF87a", b"GIF89a"], is_animated: true, is_lossless: true, is_multiple: true },
    Codec { short: "tiff", name: "TIFF", container: guid(0x163b_cc30, 0xe2e9, 0x4f0b, [0x96, 0x1d, 0xa3, 0xe9, 0xfd, 0xb7, 0x88, 0xa3]),
        reads: guid(0xb54e_85d9, 0xfe23, 0x499f, [0x8b, 0x88, 0x6a, 0xce, 0xa7, 0x13, 0x75, 0x2b]), writes: None,
        mime: "image/tiff,image/tif", ends: ".tiff,.tif", starts: &[b"II*\0", b"MM\0*"], is_animated: false, is_lossless: true, is_multiple: true },
    Codec { short: "webp", name: "WebP", container: guid(0xe094_b0e2, 0x67f2, 0x45b3, [0xb0, 0xea, 0x11, 0x53, 0x37, 0xca, 0x7c, 0xf3]),
        reads: guid(0x7693_e886, 0x51c9, 0x4070, [0x84, 0x19, 0x9f, 0x70, 0x73, 0x8e, 0xc8, 0xfa]), writes: None,
        mime: "image/webp", ends: ".webp", starts: &[b"RIFF"], is_animated: true, is_lossless: true, is_multiple: true },
];
pub fn recognize(file: &[u8]) -> Option<&'static Codec> {
    CODECS.iter().find(|codec| codec.starts.iter().any(|start| file.starts_with(start)) && (codec.short != "webp" || bilder::webp::is_webp(file)))
}
pub fn of_container(container: &Guid) -> Option<&'static Codec> {
    CODECS.iter().find(|codec| codec.container == *container)
}
/// Kurze Namen für Formate und ihre Angaben
pub fn short_names() -> impl Iterator<Item = (&'static str, Guid)> {
    CODECS.iter().map(|codec| (codec.short, codec.container)).chain(decode::PARTS)
}

/// Was jede Auskunft kennt: Art, Kennung und Name
trait About: Kind {
    fn about(&self) -> (u32, Guid, String);
}
pub struct Reads(&'static Codec);
pub struct Writes(&'static Codec);
pub struct Pixels(&'static Format);
impl About for Reads {
    fn about(&self) -> (u32, Guid, String) {
        (1, self.0.reads, format!("{} Decoder", self.0.name))
    }
}
impl About for Writes {
    fn about(&self) -> (u32, Guid, String) {
        (2, self.0.writes.unwrap_or_default(), format!("{} Encoder", self.0.name))
    }
}
impl About for Pixels {
    fn about(&self) -> (u32, Guid, String) {
        (0x20, self.0.id, self.0.name.into())
    }
}
trait HasCodec: About {
    fn codec(&self) -> &'static Codec;
}
impl HasCodec for Reads {
    fn codec(&self) -> &'static Codec {
        self.0
    }
}
impl HasCodec for Writes {
    fn codec(&self) -> &'static Codec {
        self.0
    }
}
kind!(Reads, [DECODER, CODEC, COMPONENT], 26, [component::<Reads>, id::<Reads>, signing::<Reads>, author::<Reads>, vendor::<Reads>, version::<Reads>, version::<Reads>, name::<Reads>,
    container::<Reads>, formats::<Reads>, nothing::<Reads>, nothing::<Reads>, nothing::<Reads>, mimes::<Reads>, ends::<Reads>, animated::<Reads>, no::<Reads>, lossless::<Reads>,
    multiple::<Reads>, matches::<Reads>, com::refuse::<5>, matches_stream, make_decoder]);
kind!(Writes, [ENCODER, CODEC, COMPONENT], 24, [component::<Writes>, id::<Writes>, signing::<Writes>, author::<Writes>, vendor::<Writes>, version::<Writes>, version::<Writes>, name::<Writes>,
    container::<Writes>, formats::<Writes>, nothing::<Writes>, nothing::<Writes>, nothing::<Writes>, mimes::<Writes>, ends::<Writes>, animated::<Writes>, no::<Writes>, lossless::<Writes>,
    multiple::<Writes>, matches::<Writes>, make_encoder]);
kind!(Pixels, [PIXELS_2, PIXELS, COMPONENT], 18, [component::<Pixels>, id::<Pixels>, signing::<Pixels>, author::<Pixels>, vendor::<Pixels>, version::<Pixels>, version::<Pixels>, name::<Pixels>,
    format_id, no_context, bits, channels, mask, transparent, numbers]);

pub fn decoder(codec: &'static Codec) -> Ref<Reads> {
    Ref::new(Reads(codec))
}
pub fn encoder(codec: &'static Codec) -> Ref<Writes> {
    Ref::new(Writes(codec))
}
/// Auskunft über eine Kennung
pub unsafe fn find(class: &Guid, result: *mut *mut ()) -> u32 {
    if let Some(codec) = CODECS.iter().find(|codec| codec.reads == *class) {
        return decoder(codec).give(result);
    }
    if let Some(codec) = CODECS.iter().find(|codec| codec.writes == Some(*class)) {
        return encoder(codec).give(result);
    }
    format::find(class).map_or(NO_COMPONENT, |format| Ref::new(Pixels(format)).give(result))
}

unsafe extern "system" fn component<T: About>(this: This<T>, result: *mut u32) -> u32 {
    put(result, (*this).inner.about().0)
}
unsafe extern "system" fn id<T: About>(this: This<T>, result: *mut Guid) -> u32 {
    put(result, (*this).inner.about().1)
}
/// WICComponentSigned: Alles hier kommt aus dem System.
unsafe extern "system" fn signing<T: About>(_: This<T>, result: *mut u32) -> u32 {
    put(result, 1)
}
unsafe extern "system" fn author<T: About>(_: This<T>, room: u32, buffer: *mut u16, done: *mut u32) -> u32 {
    text_out("NyuOS", room, buffer, done, BUFFER)
}
/// Programme erkennen daran, dass es der eingebaute ist.
unsafe extern "system" fn vendor<T: About>(_: This<T>, result: *mut Guid) -> u32 {
    put(result, MICROSOFT)
}
unsafe extern "system" fn version<T: About>(_: This<T>, room: u32, buffer: *mut u16, done: *mut u32) -> u32 {
    text_out("1.0.0.0", room, buffer, done, BUFFER)
}
unsafe extern "system" fn name<T: About>(this: This<T>, room: u32, buffer: *mut u16, done: *mut u32) -> u32 {
    text_out(&(*this).inner.about().2, room, buffer, done, BUFFER)
}
unsafe extern "system" fn container<T: HasCodec>(this: This<T>, result: *mut Guid) -> u32 {
    put(result, (*this).inner.codec().container)
}
unsafe extern "system" fn formats<T: HasCodec>(this: This<T>, room: u32, list: *mut Guid, done: *mut u32) -> u32 {
    use format::{BGR, BGR32, BGRA, GRAY, INDEXED};
    let all: &[Guid] = match ((*this).inner.about().0, (*this).inner.codec().short) {
        (2, "png") => &[BGRA],
        (2, _) | (_, "bmp") => &[BGR, BGR32, BGRA],
        (_, "png") => &[INDEXED, GRAY, BGR, BGRA],
        (_, "jpg") => &[GRAY, BGR],
        (_, "gif") => &[INDEXED],
        (_, "tiff") => &[BGR, BGRA],
        _ => &[BGRA],
    };
    if done.is_null() {
        return INVALID;
    }
    done.write(all.len() as u32);
    if !list.is_null() {
        core::ptr::copy_nonoverlapping(all.as_ptr(), list, all.len().min(room as usize));
    }
    OK
}
/// Weder Farbverwaltung noch ein Gerät dazu
unsafe extern "system" fn nothing<T: HasCodec>(_: This<T>, room: u32, buffer: *mut u16, done: *mut u32) -> u32 {
    text_out("", room, buffer, done, BUFFER)
}
unsafe extern "system" fn mimes<T: HasCodec>(this: This<T>, room: u32, buffer: *mut u16, done: *mut u32) -> u32 {
    text_out((*this).inner.codec().mime, room, buffer, done, BUFFER)
}
unsafe extern "system" fn ends<T: HasCodec>(this: This<T>, room: u32, buffer: *mut u16, done: *mut u32) -> u32 {
    text_out((*this).inner.codec().ends, room, buffer, done, BUFFER)
}
unsafe extern "system" fn animated<T: HasCodec>(this: This<T>, result: *mut i32) -> u32 {
    put(result, (*this).inner.codec().is_animated.into())
}
unsafe extern "system" fn no<T: HasCodec>(_: This<T>, result: *mut i32) -> u32 {
    put(result, 0)
}
unsafe extern "system" fn lossless<T: HasCodec>(this: This<T>, result: *mut i32) -> u32 {
    put(result, (*this).inner.codec().is_lossless.into())
}
unsafe extern "system" fn multiple<T: HasCodec>(this: This<T>, result: *mut i32) -> u32 {
    put(result, (*this).inner.codec().is_multiple.into())
}
unsafe extern "system" fn matches<T: HasCodec>(this: This<T>, mime: *const u16, result: *mut i32) -> u32 {
    if mime.is_null() {
        return INVALID;
    }
    let mime = text(mime);
    put(result, (*this).inner.codec().mime.split(',').any(|known| known.eq_ignore_ascii_case(&mime)).into())
}
unsafe extern "system" fn matches_stream(this: This<Reads>, stream: *mut (), result: *mut i32) -> u32 {
    if stream.is_null() || result.is_null() {
        return INVALID;
    }
    let mut start = [0u8; 16];
    let mut done = 0;
    let error = com::method::<unsafe extern "system" fn(*mut (), *mut u8, u32, *mut u32) -> u32>(stream as u64, 3)(stream, start.as_mut_ptr(), 16, &mut done);
    com::method::<unsafe extern "system" fn(*mut (), i64, u32, *mut u64) -> u32>(stream as u64, 5)(stream, -i64::from(done), 1, core::ptr::null_mut());
    if error as i32 >= 0 { put(result, recognize(&start[..done as usize]).is_some_and(|codec| codec.container == (*this).inner.0.container).into()) } else { error }
}
unsafe extern "system" fn make_decoder(this: This<Reads>, result: *mut *mut ()) -> u32 {
    if result.is_null() { INVALID } else { decode::empty((*this).inner.0).give(result) }
}
unsafe extern "system" fn make_encoder(this: This<Writes>, result: *mut *mut ()) -> u32 {
    if result.is_null() { INVALID } else { encode::new((*this).inner.0).give(result) }
}
unsafe extern "system" fn format_id(this: This<Pixels>, result: *mut Guid) -> u32 {
    put(result, (*this).inner.0.id)
}
unsafe extern "system" fn no_context(_: This<Pixels>, _result: *mut *mut ()) -> u32 {
    UNSUPPORTED
}
unsafe extern "system" fn bits(this: This<Pixels>, result: *mut u32) -> u32 {
    put(result, (*this).inner.0.bits)
}
unsafe extern "system" fn channels(this: This<Pixels>, result: *mut u32) -> u32 {
    put(result, (*this).inner.0.channels())
}
unsafe extern "system" fn mask(this: This<Pixels>, channel: u32, room: u32, buffer: *mut u8, done: *mut u32) -> u32 {
    let format = (*this).inner.0;
    if done.is_null() || channel >= format.channels() {
        return INVALID;
    }
    let mask = format.mask(channel);
    done.write(mask.len() as u32);
    if buffer.is_null() {
        return OK;
    }
    if (room as usize) < mask.len() {
        return BUFFER;
    }
    core::ptr::copy_nonoverlapping(mask.as_ptr(), buffer, mask.len());
    OK
}
unsafe extern "system" fn transparent(this: This<Pixels>, result: *mut i32) -> u32 {
    use format::Kind;
    put(result, ((*this).inner.0.channels() == 4 || (*this).inner.0.kind == Kind::Index).into())
}
/// Nummern, ganze Zahlen ohne Vorzeichen oder Kommazahlen
unsafe extern "system" fn numbers(this: This<Pixels>, result: *mut u32) -> u32 {
    use format::Kind;
    put(result, match (*this).inner.0.kind { Kind::Index => 1, Kind::GrayFloat | Kind::Float(_) => 5, _ => 2 })
}
