// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Schlüssel: seine Eigenschaften, wie er entsteht, eingelesen, ausgegeben und gespeichert wird
use crate::{engine::{Engine, Work}, files, numbers, pkcs8, *};

#[derive(Clone, Copy, PartialEq)]
pub enum Curve {
    P256,
    P384,
    X25519,
}
impl Curve {
    pub fn name(self) -> &'static str {
        match self {
            Curve::P256 => "nistP256",
            Curve::P384 => "nistP384",
            Curve::X25519 => "curve25519",
        }
    }
    fn bits(self) -> u32 {
        match self {
            Curve::P256 => 256,
            Curve::P384 => 384,
            Curve::X25519 => 255,
        }
    }
    fn size(self) -> usize {
        self.bits().div_ceil(8) as usize
    }
    fn of_size(size: usize) -> Curve {
        if size == 48 { Curve::P384 } else { Curve::P256 }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Way {
    Rsa,
    Aes,
    Signs(Option<Curve>),
    Agrees(Option<Curve>),
}
/// Name, Art, Klasse und was es kann, so wie `NCryptEnumAlgorithms` es nennt
pub struct Algorithm {
    pub name: &'static str,
    pub way: Way,
    pub class: u32,
    pub operations: u32,
}
const fn algorithm(name: &'static str, way: Way, class: u32, operations: u32) -> Algorithm {
    Algorithm { name, way, class, operations }
}
/// DSA, DH, P-521, RC2, DES und die neuen Verfahren gegen Quantenrechner gibt es wie in `bcrypt` nicht.
pub static ALGORITHMS: [Algorithm; 8] = [
    algorithm("RSA", Way::Rsa, 3, 0x14),
    algorithm("ECDH", Way::Agrees(None), 4, 0x18),
    algorithm("ECDH_P256", Way::Agrees(Some(Curve::P256)), 4, 0x18),
    algorithm("ECDH_P384", Way::Agrees(Some(Curve::P384)), 4, 0x18),
    algorithm("ECDSA", Way::Signs(None), 5, 0x10),
    algorithm("ECDSA_P256", Way::Signs(Some(Curve::P256)), 5, 0x10),
    algorithm("ECDSA_P384", Way::Signs(Some(Curve::P384)), 5, 0x10),
    algorithm("AES", Way::Aes, 1, 1),
];
/// Groß und klein zählt hier.
pub fn named(name: &str) -> Option<&'static Algorithm> {
    ALGORITHMS.iter().find(|one| one.name == name)
}

/// NCRYPT_ALLOW_EXPORT_FLAG und die übrigen, offen ausgeben erlaubt das zweite.
const POLICIES: u32 = 15;
const OPEN_EXPORT: u32 = 2;
pub const MAY_DECRYPT: u32 = 1;
pub const MAY_SIGN: u32 = 2;
pub const MAY_AGREE: u32 = 4;

/// Unter diesem Namen wird er gespeichert.
#[derive(Clone)]
pub struct Place {
    pub name: String,
    pub machine: bool,
    pub replace: bool,
}
pub struct Key {
    pub algorithm: &'static Algorithm,
    /// Bei `ECDSA` und `ECDH` nennt das Programm die Kurve erst später.
    curve: Option<Curve>,
    place: Option<Place>,
    /// Diese Zahl merkt sich Windows, auch wenn sie nicht passt.
    length: u32,
    policy: u32,
    pub usage: u32,
    context: Option<Vec<u8>>,
    engine: Option<Arc<Engine>>,
    pub has_secret: bool,
    is_ready: bool,
    /// Wann er gespeichert wurde, als FILETIME
    saved: u64,
    pub mode: String,
    /// Hier geht die nächste Verschlüsselung weiter, wenn das Programm keinen Anfang nennt.
    pub chain: [u8; 16],
}

fn number(value: u32) -> Result<Vec<u8>, u32> {
    Ok(value.to_le_bytes().to_vec())
}
pub fn as_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
fn as_number(value: &[u8]) -> Result<u32, u32> {
    Ok(u32::from_le_bytes(value.try_into().map_err(|_| BAD_DATA)?))
}
fn as_text(value: &[u8]) -> String {
    let units = value.as_chunks::<2>().0.iter().map(|two| u16::from_le_bytes(*two)).take_while(|&unit| unit != 0);
    char::decode_utf16(units).map(|letter| letter.unwrap_or('?')).collect()
}

impl Key {
    pub fn new(algorithm: &'static Algorithm, place: Option<Place>) -> Self {
        let curve = if let Way::Signs(curve) | Way::Agrees(curve) = algorithm.way { curve } else { None };
        let length = match algorithm.way {
            Way::Rsa => 1024,
            Way::Aes => 256,
            _ => curve.map_or(0, Curve::bits),
        };
        Key { algorithm, curve, place, length, policy: 0, usage: 0xff_ffff, context: None, engine: None, has_secret: true, is_ready: false, saved: 0,
            mode: "ChainingModeCBC".into(), chain: [0; 16] }
    }
    fn work(&self) -> Result<Work, u32> {
        Ok(match self.algorithm.way {
            Way::Rsa => Work::Rsa,
            Way::Aes => Work::Aes,
            Way::Signs(_) => Work::Signs(self.curve.ok_or(INVALID)?),
            Way::Agrees(_) => Work::Agrees(self.curve.ok_or(INVALID)?),
        })
    }
    /// Nennt nur das Verfahren selbst keine Kurve?
    fn is_open(&self) -> bool {
        matches!(self.algorithm.way, Way::Signs(None) | Way::Agrees(None))
    }
    pub fn engine(&self) -> Option<Arc<Engine>> {
        self.engine.clone().filter(|_| self.is_ready)
    }

    fn lengths(&self) -> [u32; 4] {
        match (self.algorithm.way, self.curve) {
            (Way::Rsa, _) => [512, 16384, 8, 1024],
            (Way::Aes, _) => [128, 256, 64, 256],
            (_, Some(curve)) => [curve.bits(), curve.bits(), 0, curve.bits()],
            _ => [112, 528, 1, 0],
        }
    }
    fn is_length(&self, bits: u32) -> bool {
        let [least, most, mut step, _] = self.lengths();
        // Windows nennt bei RSA 8, nimmt beim Setzen aber nur Vielfache von 64.
        if self.algorithm.way == Way::Rsa {
            step = 64;
        }
        (least..=most).contains(&bits) && (step == 0 || (bits - least) % step == 0)
    }
    pub fn property(&self, name: &str) -> Result<Vec<u8>, u32> {
        let (is_rsa, is_aes) = (self.algorithm.way == Way::Rsa, self.algorithm.way == Way::Aes);
        match name {
            "Name" => self.place.as_ref().map(|place| as_bytes(&place.name)).ok_or(NOT_SUPPORTED),
            "Unique Name" => self.place.as_ref().filter(|_| self.is_ready).map(|place| as_bytes(&files::file_name(&place.name))).ok_or(NOT_SUPPORTED),
            "Algorithm Name" => Ok(as_bytes(self.algorithm.name)),
            "Algorithm Group" => Ok(as_bytes(self.algorithm.name.split('_').next().unwrap_or_default())),
            "Length" => number(self.length),
            "Lengths" => Ok(self.lengths().iter().flat_map(|one| one.to_le_bytes()).collect()),
            "Block Length" if is_rsa => number(self.length.div_ceil(8)),
            "Block Length" if is_aes => number(16),
            "Export Policy" => number(self.policy),
            "Key Usage" => number(self.usage),
            "Key Type" => number(if self.place.as_ref().is_some_and(|place| place.machine) { MACHINE } else { 0 }),
            "Modified" if self.saved != 0 => Ok(self.saved.to_le_bytes().to_vec()),
            "Use Context" => self.context.clone().ok_or(NO_VALUE),
            "Modified" | "UI Policy" => Err(NO_VALUE),
            "ECCCurveName" => self.curve.filter(|_| self.is_open()).map(|curve| as_bytes(curve.name())).ok_or(NO_VALUE),
            "SignatureLength" | "PublicKeyLength" | "ECCParameters" if is_aes => Err(if self.is_ready { NOT_SUPPORTED } else { WRONG_HANDLE }),
            "SignatureLength" | "PublicKeyLength" if is_rsa => number(if name == "PublicKeyLength" { self.length } else { self.length.div_ceil(8) }),
            "SignatureLength" if matches!(self.algorithm.way, Way::Agrees(_)) => Err(WRONG_HANDLE),
            "SignatureLength" => number(2 * self.curve.ok_or(INVALID)?.size() as u32),
            "PublicKeyLength" => number(self.curve.ok_or(INVALID)?.bits()),
            "ECCParameters" if !is_rsa => Ok(numbers::numbers(self.curve.ok_or(INVALID)?)),
            "Chaining Mode" if is_aes => if self.is_ready { Ok(as_bytes(&self.mode)) } else { Err(NO_KEY) },
            _ => Err(NOT_SUPPORTED),
        }
    }
    pub fn set(&mut self, name: &str, value: &[u8]) -> Result<(), u32> {
        match name {
            "Length" => {
                let bits = as_number(value)?;
                let is_fixed = matches!(self.algorithm.way, Way::Rsa | Way::Aes);
                if !is_fixed && self.curve.is_none() {
                    self.length = bits;
                    return Err(INVALID);
                }
                self.length = bits;
                if !self.is_length(bits) || is_fixed && self.is_ready { Err(NOT_SUPPORTED) } else { Ok(()) }
            }
            "Export Policy" => {
                let policy = as_number(value)?;
                if policy & !POLICIES != 0 {
                    return Err(NOT_SUPPORTED);
                }
                self.policy = policy;
                Ok(())
            }
            "Key Usage" => {
                self.usage = as_number(value)?;
                Ok(())
            }
            "Use Context" => {
                self.context = Some(value.to_vec());
                Ok(())
            }
            // Fragen vor dem Benutzen zeigt hier niemand. Ohne Fragen ist es recht, sonst wäre der Schlüssel weniger geschützt als gedacht.
            "UI Policy" => match value.get(4..8) {
                None => Err(BAD_DATA),
                Some([0, 0, 0, 0]) => Ok(()),
                _ => Err(NOT_SUPPORTED),
            },
            "HWND Handle" => Ok(()),
            "ECCCurveName" => {
                if !self.is_open() || self.is_ready {
                    return Err(WRONG_HANDLE);
                }
                let curve = match (as_text(value).as_str(), self.algorithm.way) {
                    ("nistP256", _) => Curve::P256,
                    ("nistP384", _) => Curve::P384,
                    ("curve25519", Way::Agrees(_)) => Curve::X25519,
                    ("curve25519", _) => return Err(NOT_SUPPORTED),
                    _ => return Err(INVALID),
                };
                (self.curve, self.length) = (Some(curve), curve.bits());
                Ok(())
            }
            "Chaining Mode" if self.algorithm.way == Way::Aes => {
                let engine = self.engine().ok_or(NO_KEY)?;
                let mode = as_text(value);
                engine.set("ChainingMode", &mode)?;
                self.mode = mode;
                Ok(())
            }
            _ => Err(NOT_SUPPORTED),
        }
    }

    /// Erzeugt ihn, falls er nicht schon eingelesen ist, und speichert ihn, wenn er einen Namen hat.
    pub fn finish(&mut self) -> Result<(), u32> {
        if self.is_ready {
            return Err(WRONG_HANDLE);
        }
        if self.engine.is_none() {
            let work = self.work()?;
            let bits = self.curve.map_or(self.length, Curve::bits);
            if !self.is_length(bits) {
                return Err(NOT_SUPPORTED);
            }
            // `bcrypt` misst Curve25519 mit den Bits der Kurve.
            self.engine = Some(Arc::new(Engine::generate(work, bits)?));
        }
        self.save()?;
        self.is_ready = true;
        Ok(())
    }

    fn public_kind(&self) -> &'static str {
        if self.algorithm.way == Way::Rsa { "RSAPUBLICBLOB" } else { "ECCPUBLICBLOB" }
    }
    fn secret_kind(&self) -> &'static str {
        match self.algorithm.way {
            Way::Rsa => "RSAPRIVATEBLOB",
            Way::Aes => "KeyDataBlob",
            _ => "ECCPRIVATEBLOB",
        }
    }
    pub fn export(&self, kind: &str) -> Result<Secret, u32> {
        let engine = self.engine().ok_or(OTHER_STATE)?;
        let is_curve = matches!(self.algorithm.way, Way::Signs(_) | Way::Agrees(_));
        let (is_rsa, is_aes) = (self.algorithm.way == Way::Rsa, self.algorithm.way == Way::Aes);
        let open = |wanted: bool| if wanted && self.has_secret && self.policy & OPEN_EXPORT != 0 { Ok(()) } else { Err(NOT_SUPPORTED) };
        match kind {
            "RSAPUBLICBLOB" | "RSAPRIVATEBLOB" | "RSAFULLPRIVATEBLOB" if !is_rsa => Err(WRONG_KIND),
            "ECCPUBLICBLOB" | "ECCPRIVATEBLOB" if !is_curve => Err(WRONG_KIND),
            "PUBLICBLOB" if is_aes => Err(WRONG_HANDLE),
            "PUBLICBLOB" if self.curve == Some(Curve::X25519) => {
                let short = engine.export(self.public_kind())?;
                let mut blob = whole_head();
                blob.extend(&short[8..]);
                Ok(blob)
            }
            "RSAPUBLICBLOB" | "ECCPUBLICBLOB" | "PUBLICBLOB" => engine.export(self.public_kind()),
            "RSAPRIVATEBLOB" | "RSAFULLPRIVATEBLOB" | "ECCPRIVATEBLOB" => open(true).and_then(|()| engine.export(kind)),
            "PRIVATEBLOB" => open(!is_aes).and_then(|()| engine.export(self.secret_kind())),
            "PKCS8_PRIVATEKEY" => {
                open(!is_aes && self.curve != Some(Curve::X25519))?;
                let Some(curve) = self.curve else { return write_rsa(&engine.export("RSAFULLPRIVATEBLOB")?).ok_or(INTERNAL) };
                let blob = engine.export("ECCPRIVATEBLOB")?;
                let (point, secret) = blob[8..].split_at(2 * curve.size());
                pkcs8::write_curve(point, secret, matches!(self.algorithm.way, Way::Signs(_))).ok_or(INTERNAL)
            }
            "KeyDataBlob" => open(is_aes).and_then(|()| engine.export(kind)),
            "CipherKeyBlob" => {
                open(is_aes)?;
                let (data, name) = (engine.export("KeyDataBlob")?, as_bytes(self.algorithm.name));
                let mut blob = Secret::default();
                [16, CIPHER, name.len() as u32, data.len() as u32].iter().for_each(|number| blob.extend(&number.to_le_bytes()));
                blob.extend(&name);
                blob.extend(&data);
                Ok(blob)
            }
            "OpaqueTransport" => Err(OTHER_STATE),
            _ => Err(INVALID),
        }
    }
    pub fn import(kind: &str, blob: &[u8], place: Option<Place>) -> Result<Self, u32> {
        let mark = blob.first_chunk().map_or(0, |mark| u32::from_le_bytes(*mark));
        let known = |name| named(name).ok_or(INTERNAL);
        let mut key = match kind {
            "RSAPUBLICBLOB" | "RSAPRIVATEBLOB" | "RSAFULLPRIVATEBLOB" => return Self::import_rsa(blob, place),
            "PUBLICBLOB" | "PRIVATEBLOB" if RSA_MARKS.contains(&mark) => return Self::import_rsa(blob, place),
            "PUBLICBLOB" if blob.starts_with(&whole_head()) => {
                let mut key = Key::new(known("ECDH")?, place);
                key.set("ECCCurveName", &as_bytes("curve25519"))?;
                let short = [b"ECKP\x20\0\0\0", &blob[whole_head().len()..]].concat();
                (key.engine, key.has_secret) = (Some(Arc::new(Engine::import(key.work()?, "ECCPUBLICBLOB", &short)?)), false);
                return Ok(key);
            }
            "ECCPUBLICBLOB" | "PUBLICBLOB" | "ECCPRIVATEBLOB" | "PRIVATEBLOB" => {
                let (name, has_secret) = match &mark.to_le_bytes() {
                    b"ECS1" => ("ECDSA_P256", false),
                    b"ECS2" => ("ECDSA_P256", true),
                    b"ECS3" => ("ECDSA_P384", false),
                    b"ECS4" => ("ECDSA_P384", true),
                    b"ECK1" => ("ECDH_P256", false),
                    b"ECK2" => ("ECDH_P256", true),
                    b"ECK3" => ("ECDH_P384", false),
                    b"ECK4" => ("ECDH_P384", true),
                    _ => return Err(INVALID),
                };
                if has_secret != kind.ends_with("PRIVATEBLOB") {
                    return Err(INVALID);
                }
                let mut key = Key::new(known(name)?, place);
                key.engine = Some(Arc::new(Engine::import(key.work()?, if has_secret { "ECCPRIVATEBLOB" } else { "ECCPUBLICBLOB" }, blob)?));
                key.has_secret = has_secret;
                key
            }
            "PKCS8_PRIVATEKEY" => match pkcs8::read(blob).ok_or(BAD_ENCODING)? {
                pkcs8::Found::Rsa([n, e, p, q]) => {
                    let mut blob = Secret::default();
                    let bits = 8 * n.len() as u32 - n.first().map_or(0, |first| first.leading_zeros());
                    [RSA_MARKS[1], bits, e.len() as u32, n.len() as u32, p.len() as u32, q.len() as u32].iter().for_each(|number| blob.extend(&number.to_le_bytes()));
                    [e, n, p, q].iter().for_each(|part| blob.extend(part));
                    return Self::import_rsa(&blob, place);
                }
                pkcs8::Found::Curve(point, secret, agrees) => {
                    let curve = Curve::of_size(secret.len());
                    let last = if curve == Curve::P384 { 4 } else { 2 };
                    let mut blob = Secret::new(&[b'E', b'C', if agrees { b'K' } else { b'S' }, b'0' + last, secret.len() as u8, 0, 0, 0]);
                    // Fehlt der Punkt, rechnet `bcrypt` ihn aus.
                    match point {
                        Some(point) => blob.extend(point),
                        None => blob.extend(&vec![0; 2 * secret.len()]),
                    }
                    blob.extend(secret);
                    return Self::import("ECCPRIVATEBLOB", &blob, place);
                }
            },
            "CipherKeyBlob" => {
                let numbers: Vec<u32> = blob.get(..16).ok_or(BAD_DATA)?.as_chunks().0.iter().map(|part| u32::from_le_bytes(*part)).collect();
                let rest = &blob[16..];
                let (name, data) = rest.split_at_checked(numbers[2] as usize).ok_or(BAD_DATA)?;
                if numbers[..2] != [16, CIPHER] || data.len() != numbers[3] as usize || as_text(name) != "AES" {
                    return Err(BAD_DATA);
                }
                let mut key = Key::new(known("AES")?, place);
                key.engine = Some(Arc::new(Engine::import(Work::Aes, "KeyDataBlob", data).map_err(|_| BAD_DATA)?));
                key
            }
            _ => return Err(NOT_SUPPORTED),
        };
        key.is_ready = false;
        Ok(key)
    }
    fn import_rsa(blob: &[u8], place: Option<Place>) -> Result<Self, u32> {
        let head = blob.get(..8).ok_or(BAD_DATA)?.as_chunks().0;
        let [mark, bits] = [0, 1].map(|at: usize| u32::from_le_bytes(head[at]));
        let kind = match RSA_MARKS.iter().position(|&one| one == mark) {
            Some(0) => "RSAPUBLICBLOB",
            Some(1) => "RSAPRIVATEBLOB",
            Some(_) => "RSAFULLPRIVATEBLOB",
            None => return Err(NOT_SUPPORTED),
        };
        let mut key = Key::new(named("RSA").ok_or(INTERNAL)?, place);
        (key.engine, key.has_secret, key.length) = (Some(Arc::new(Engine::import(Work::Rsa, kind, blob)?)), mark != RSA_MARKS[0], bits);
        Ok(key)
    }
    /// Zum Unterschreiben. Auch ein Schlüssel zum Aushandeln darf das unter Windows, `bcrypt` will ihn dafür aber anders genannt haben.
    pub fn signer(&self, engine: Arc<Engine>, with_secret: bool) -> Result<Arc<Engine>, u32> {
        let (Way::Agrees(_), Some(curve)) = (self.algorithm.way, self.curve) else { return Ok(engine) };
        if curve == Curve::X25519 {
            return Err(NOT_SUPPORTED);
        }
        let kind = if with_secret { "ECCPRIVATEBLOB" } else { "ECCPUBLICBLOB" };
        let mut blob = engine.export(kind)?;
        blob[2] = b'S';
        Ok(Arc::new(Engine::import(Work::Signs(curve), kind, &blob)?))
    }

    /// Fassung, Zahlen, dann Name, Kurve, Zweck und der Schlüssel selbst, jeweils mit der Länge davor
    fn save(&mut self) -> Result<(), u32> {
        let (Some(place), Some(engine)) = (&self.place, &self.engine) else { return Ok(()) };
        let mut out = Secret::default();
        let saved = files::now();
        [1, self.length, self.policy, self.usage, saved as u32, (saved >> 32) as u32].iter().for_each(|number| out.extend(&number.to_le_bytes()));
        let kind = if self.has_secret { self.secret_kind() } else { self.public_kind() };
        let blob = engine.export(kind)?;
        for part in [self.algorithm.name.as_bytes(), self.curve.map_or("", Curve::name).as_bytes(), self.context.as_deref().unwrap_or(&[]), kind.as_bytes(), &blob] {
            out.extend(&(part.len() as u32).to_le_bytes());
            out.extend(part);
        }
        files::save(&place.name, place.machine, &out, place.replace)?;
        self.saved = saved;
        Ok(())
    }
    /// Geänderte Rechte eines schon gespeicherten
    pub fn save_again(&mut self) -> Result<(), u32> {
        if let Some(place) = self.place.as_mut().filter(|_| self.is_ready) {
            place.replace = true;
            return self.save();
        }
        Ok(())
    }
    pub fn load(name: &str, machine: bool) -> Result<Self, u32> {
        let (name, content) = files::load(name, machine)?;
        Self::read(name, machine, &content).ok_or(OTHER_STATE)
    }
    pub fn read(name: String, machine: bool, content: &[u8]) -> Option<Self> {
        let (head, mut rest) = content.split_at_checked(24)?;
        let numbers: Vec<u32> = head.as_chunks().0.iter().map(|part| u32::from_le_bytes(*part)).collect();
        let mut part = || {
            let (length, after) = rest.split_first_chunk()?;
            let (part, after) = after.split_at_checked(u32::from_le_bytes(*length) as usize)?;
            rest = after;
            Some(part)
        };
        let [algorithm, curve, context, kind, blob] = [part()?, part()?, part()?, part()?, part()?];
        if numbers[0] != 1 {
            return None;
        }
        let mut key = Key::new(named(core::str::from_utf8(algorithm).ok()?)?, Some(Place { name, machine, replace: true }));
        key.curve = [Curve::P256, Curve::P384, Curve::X25519].into_iter().find(|one| one.name().as_bytes() == curve);
        let kind = core::str::from_utf8(kind).ok()?;
        key.engine = Some(Arc::new(Engine::import(key.work().ok()?, kind, blob).ok()?));
        (key.length, key.policy, key.usage) = (numbers[1], numbers[2], numbers[3]);
        (key.saved, key.has_secret, key.is_ready) = (u64::from(numbers[4]) | u64::from(numbers[5]) << 32, !kind.contains("PUBLIC"), true);
        key.context = (!context.is_empty()).then(|| context.to_vec());
        Some(key)
    }
    /// Löscht die Datei dazu, wenn es eine gibt.
    pub fn delete(&self) -> Result<(), u32> {
        self.place.as_ref().filter(|_| self.is_ready).map_or(Ok(()), |place| files::delete(&place.name, place.machine))
    }
}

/// „CPHR“
const CIPHER: u32 = u32::from_le_bytes(*b"CPHR");
const RSA_MARKS: [u32; 3] = [u32::from_le_bytes(*b"RSA1"), u32::from_le_bytes(*b"RSA2"), u32::from_le_bytes(*b"RSA3")];
/// So beginnt ein öffentlicher Schlüssel auf Curve25519, wenn die ganze Kurve dabeisteht.
fn whole_head() -> Secret {
    let mut head = Secret::new(b"ECKP");
    head.extend(&numbers::numbers(Curve::X25519));
    head
}
/// Aus einem RSAFULLPRIVATEBLOB
fn write_rsa(blob: &[u8]) -> Option<Secret> {
    let (head, mut rest) = blob.split_at_checked(24)?;
    let sizes: Vec<usize> = head.as_chunks().0.iter().map(|part| u32::from_le_bytes(*part) as usize).collect();
    let mut part = |size: usize| {
        let (part, after) = rest.split_at_checked(size)?;
        rest = after;
        Some(part)
    };
    let (e, n, p, q) = (part(sizes[2])?, part(sizes[3])?, part(sizes[4])?, part(sizes[5])?);
    let (dp, dq, inverse, d) = (part(sizes[4])?, part(sizes[5])?, part(sizes[4])?, part(sizes[3])?);
    Some(pkcs8::write_rsa([n, e, d, p, q, dp, dq, inverse]))
}
