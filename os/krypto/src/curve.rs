// SPDX-License-Identifier: GPL-2.0-or-later
//! ECDH und ECDSA mit den Kurven des NIST (FIPS 186-5, SP 800-56A). Punkte nur ungekürzt: 4, x, y. Alle erfüllen y² = x³ - 3x + b und
//! unterscheiden sich nur in Länge und Zahlen.

/// `$words`: Länge in Stücken zu 64 Bit, `$bytes`: dieselbe in Bytes, `$hash`: Prüfsumme gleicher Länge. Im Modul stehen `PRIME`, `ORDER`,
/// `B` und der Grundpunkt `X`, `Y`.
macro_rules! curve {
    ($words:literal, $bytes:literal, $hash:ty) => {
        use crate::{hash::Hmac, number::{equal, is_zero, less, read, write, Modulus}, wipe};
        type Number = [u64; $words];
        const ONE: Number = {
            let mut one = [0; $words];
            one[0] = 1;
            one
        };

        /// Punkt mit x = X/Z und y = Y/Z, alles in Rechenform. Der Punkt im Unendlichen hat Z = 0.
        #[derive(Clone, Copy)]
        struct Point([Number; 3]);

        struct Curve {
            prime: Modulus,
            b: Number,
            one: Number,
        }
        impl Curve {
            fn new() -> Self {
                let mut curve = Curve { prime: Modulus::new(&PRIME), b: B, one: ONE };
                (curve.b, curve.one) = (curve.enter(&B), curve.enter(&ONE));
                curve
            }
            fn enter(&self, a: &Number) -> Number {
                let mut out = [0; $words];
                self.prime.enter(a, &mut out);
                out
            }
            fn mul(&self, a: &Number, b: &Number) -> Number {
                let mut out = [0; $words];
                self.prime.mul(a, b, &mut out);
                out
            }
            fn add(&self, a: &Number, b: &Number) -> Number {
                let mut out = [0; $words];
                self.prime.add(a, b, &mut out);
                out
            }
            fn sub(&self, a: &Number, b: &Number) -> Number {
                let mut out = [0; $words];
                self.prime.sub(a, b, &mut out);
                out
            }
            fn triple(&self, a: &Number) -> Number {
                self.add(&self.add(a, a), a)
            }
            fn neutral(&self) -> Point {
                Point([[0; $words], self.one, [0; $words]])
            }
            fn base(&self) -> Point {
                Point([self.enter(&X), self.enter(&Y), self.one])
            }
            /// Die Formeln von Renes, Costello und Batina (2016) gelten für alle Punkte, auch für gleiche und den im Unendlichen.
            fn sum(&self, a: &Point, b: &Point) -> Point {
                let ([x1, y1, z1], [x2, y2, z2]) = (&a.0, &b.0);
                let (xx, yy, zz) = (self.mul(x1, x2), self.mul(y1, y2), self.mul(z1, z2));
                // (a1 + b1)(a2 + b2) - a1a2 - b1b2
                let cross = |a1: &Number, b1: &Number, a2: &Number, b2: &Number, aa: &Number, bb: &Number| {
                    self.sub(&self.mul(&self.add(a1, b1), &self.add(a2, b2)), &self.add(aa, bb))
                };
                let (xy, yz, xz) = (cross(x1, y1, x2, y2, &xx, &yy), cross(y1, z1, y2, z2, &yy, &zz), cross(x1, z1, x2, z2, &xx, &zz));
                let part = self.triple(&self.sub(&xz, &self.mul(&self.b, &zz)));
                let (minus, plus) = (self.sub(&yy, &part), self.add(&yy, &part));
                let zz3 = self.triple(&zz);
                let u = self.triple(&self.sub(&self.sub(&self.mul(&self.b, &xz), &zz3), &xx));
                let v = self.sub(&self.triple(&xx), &zz3);
                Point([self.sub(&self.mul(&xy, &plus), &self.mul(&yz, &u)), self.add(&self.mul(&plus, &minus), &self.mul(&v, &u)),
                    self.add(&self.mul(&yz, &minus), &self.mul(&xy, &v))])
            }
            /// Aus der Tabelle wird jedes Mal alles gelesen.
            fn multiply(&self, point: &Point, factor: &Number) -> Point {
                let mut table = [self.neutral(); 16];
                for i in 1..16 {
                    table[i] = self.sum(&table[i - 1], point);
                }
                let mut sum = self.neutral();
                for step in (0..16 * $words).rev() {
                    for _ in 0..4 {
                        sum = self.sum(&sum, &sum);
                    }
                    let digit = factor[step / 16] >> (4 * (step % 16)) & 15;
                    let mut chosen = Point([[0; $words]; 3]);
                    for (i, entry) in table.iter().enumerate() {
                        let mask = equal(i as u64, digit);
                        chosen.0.as_flattened_mut().iter_mut().zip(entry.0.as_flattened()).for_each(|(x, entry)| *x |= entry & mask);
                    }
                    sum = self.sum(&sum, &chosen);
                }
                wipe(&mut table);
                sum
            }
            /// x und y als gewöhnliche Zahlen, `None` im Unendlichen
            fn place(&self, point: &Point) -> Option<[Number; 2]> {
                let [x, y, z] = &point.0;
                if is_zero(z) {
                    return None;
                }
                let mut inverse = [0; $words];
                self.prime.invert(z, &mut inverse);
                Some([x, y].map(|value| {
                    let mut out = [0; $words];
                    self.prime.leave(&self.mul(value, &inverse), &mut out);
                    out
                }))
            }
            /// Nimmt nur Punkte, die wirklich auf der Kurve liegen. Andere könnten den eigenen Schlüssel verraten.
            fn read(&self, bytes: &[u8]) -> Option<Point> {
                let (4, [x, y]) = (*bytes.first().filter(|_| bytes.len() == 1 + 2 * $bytes)?, [&bytes[1..1 + $bytes], &bytes[1 + $bytes..]].map(number)) else { return None };
                if !less(&x, &PRIME) || !less(&y, &PRIME) {
                    return None;
                }
                let (x, y) = (self.enter(&x), self.enter(&y));
                // y² = x³ - 3x + b
                let right = self.add(&self.sub(&self.mul(&self.mul(&x, &x), &x), &self.triple(&x)), &self.b);
                (self.mul(&y, &y) == right).then_some(Point([x, y, self.one]))
            }
        }
        fn number(bytes: &[u8]) -> Number {
            let mut out = [0; $words];
            let _ = read(bytes, &mut out);
            out
        }
        fn bytes(number: &Number) -> [u8; $bytes] {
            let mut out = [0; $bytes];
            write(number, &mut out);
            out
        }
        /// Der geheime Faktor, wenn er zwischen 0 und der Ordnung liegt
        fn secret_number(secret: &[u8; $bytes]) -> Option<Number> {
            Some(number(secret)).filter(|secret| !is_zero(secret) && less(secret, &ORDER))
        }

        /// `None`, wenn die Zahl nicht als Schlüssel taugt. Bei Zufall kommt das praktisch nie vor, dann neu würfeln.
        pub fn public(secret: &[u8; $bytes]) -> Option<[u8; 1 + 2 * $bytes]> {
            let (curve, mut secret) = (Curve::new(), secret_number(secret)?);
            let place = curve.place(&curve.multiply(&curve.base(), &secret));
            wipe(&mut secret);
            let mut out = [4; 1 + 2 * $bytes];
            let [x, y] = place?;
            out[1..1 + $bytes].copy_from_slice(&bytes(&x));
            out[1 + $bytes..].copy_from_slice(&bytes(&y));
            Some(out)
        }
        pub fn is_point(point: &[u8]) -> bool {
            Curve::new().read(point).is_some()
        }
        /// Gemeinsames Geheimnis. `None`, wenn der Punkt der Gegenseite keiner ist.
        pub fn agree(secret: &[u8; $bytes], point: &[u8]) -> Option<[u8; $bytes]> {
            let curve = Curve::new();
            let (point, mut secret) = (curve.read(point)?, secret_number(secret)?);
            let place = curve.place(&curve.multiply(&point, &secret));
            wipe(&mut secret);
            place.map(|[x, _]| bytes(&x))
        }

        /// Unterschreibt eine Prüfsumme. Die Einmalzahl kommt aus Schlüssel und Prüfsumme (RFC 6979), schlechter Zufall kann also nichts verraten.
        pub fn sign(secret: &[u8; $bytes], hash: &[u8; $bytes]) -> Option<[u8; 2 * $bytes]> {
            let (curve, order) = (Curve::new(), Modulus::new(&ORDER));
            let mut own = secret_number(secret)?;
            let mut short = number(hash);
            if !less(&short, &ORDER) {
                let mut borrow = false;
                for (x, m) in short.iter_mut().zip(ORDER) {
                    (*x, borrow) = x.borrowing_sub(m, borrow);
                }
            }
            let message = bytes(&short);
            let (mut key, mut value) = ([0; $bytes], [1; $bytes]);
            for step in 0..2 {
                key = Hmac::<$hash>::of(&key, &[&value, &[step], secret, &message]);
                value = Hmac::<$hash>::of(&key, &[&value]);
            }
            let result = loop {
                value = Hmac::<$hash>::of(&key, &[&value]);
                if let Some(mut once) = secret_number(&value) {
                    // r ist x modulo der Ordnung, s = (hash + r · secret) / once
                    let r = curve.place(&curve.multiply(&curve.base(), &once)).map(|[x, _]| x);
                    let [mut r1, mut own1, mut hash1, mut once1, mut inverse, mut product, mut sum, mut s] = [[0; $words]; 8];
                    order.enter(&r.unwrap_or_default(), &mut r1);
                    order.enter(&own, &mut own1);
                    order.enter(&short, &mut hash1);
                    order.enter(&once, &mut once1);
                    order.invert(&once1, &mut inverse);
                    order.mul(&r1, &own1, &mut product);
                    order.add(&hash1, &product, &mut sum);
                    order.mul(&sum, &inverse, &mut product);
                    order.leave(&product, &mut s);
                    let mut r = [0; $words];
                    order.leave(&r1, &mut r);
                    [&mut once, &mut own1, &mut once1, &mut inverse, &mut product, &mut sum].into_iter().for_each(|part| wipe(part));
                    if !is_zero(&r) && !is_zero(&s) {
                        let mut out = [0; 2 * $bytes];
                        out[..$bytes].copy_from_slice(&bytes(&r));
                        out[$bytes..].copy_from_slice(&bytes(&s));
                        break out;
                    }
                }
                key = Hmac::<$hash>::of(&key, &[&value, &[0]]);
                value = Hmac::<$hash>::of(&key, &[&value]);
            };
            wipe(&mut own);
            wipe(&mut key);
            wipe(&mut value);
            Some(result)
        }
        /// Prüft eine Unterschrift (r, dann s) unter einer Prüfsumme. Von einer längeren zählt nur der Anfang.
        #[must_use]
        pub fn verify(public: &[u8], hash: &[u8], signature: &[u8; 2 * $bytes]) -> bool {
            let curve = Curve::new();
            let Some(key) = curve.read(public) else { return false };
            let [r, s] = [&signature[..$bytes], &signature[$bytes..]].map(number);
            if [&r, &s].into_iter().any(|part| is_zero(part) || !less(part, &ORDER)) {
                return false;
            }
            let order = Modulus::new(&ORDER);
            let [mut s1, mut inverse, mut u, mut v] = [[0; $words]; 4];
            order.enter(&s, &mut s1);
            order.invert(&s1, &mut inverse);
            // Eine Seite in Rechenform, die andere nicht: Das Ergebnis ist gewöhnlich.
            order.mul(&number(&hash[..hash.len().min($bytes)]), &inverse, &mut u);
            order.mul(&r, &inverse, &mut v);
            let Some([x, _]) = curve.place(&curve.sum(&curve.multiply(&curve.base(), &u), &curve.multiply(&key, &v))) else { return false };
            let (mut x1, mut x2) = ([0; $words], [0; $words]);
            order.enter(&x, &mut x1);
            order.leave(&x1, &mut x2);
            x2 == r
        }
    };
}
pub(crate) use curve;
