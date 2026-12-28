// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Kurve P-256
crate::curve::curve!(4, 32, crate::hash::Sha256);

const PRIME: Number = [u64::MAX, 0x00000000ffffffff, 0, 0xffffffff00000001];
const ORDER: Number = [0xf3b9cac2fc632551, 0xbce6faada7179e84, u64::MAX, 0xffffffff00000000];
const B: Number = [0x3bce3c3e27d2604b, 0x651d06b0cc53b0f6, 0xb3ebbd55769886bc, 0x5ac635d8aa3a93e7];
const X: Number = [0xf4a13945d898c296, 0x77037d812deb33a0, 0xf8bce6e563a440f2, 0x6b17d1f2e12c4247];
const Y: Number = [0xcbb6406837bf51f5, 0x2bce33576b315ece, 0x8ee7eb4a7c0f9e16, 0x4fe342e2fe1a7f9b];
