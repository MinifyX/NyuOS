// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Zahlen der Kurven, wie `ECCParameters` sie ausgibt: Fassung, Art der Kurve, Länge der Zahlen, dann p, a, b, der Startpunkt, seine
//! Ordnung und der Kofaktor. Aus FIPS 186-4 und RFC 7748
const P256: &str = "01000000010000000000000020000000200000000100000000000000ffffffff00000001000000000000000000000000ffffffffffffffffffffffffffffffff0000000100000000000000\
    0000000000fffffffffffffffffffffffc5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a1\
    3945d898c2964fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc63255101";
const P384: &str = "01000000010000000000000030000000300000000100000000000000fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffeffffffff0000000000000000ffffff\
    fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffeffffffff0000000000000000fffffffcb3312fa7e23ee7e4988e056be3f82d19181d9c6efe8141120314\
    088f5013875ac656398d8a2ed19d2a85c8edd3ec2aefaa87ca22be8b05378eb1c71ef320ad746e1d3b628ba79b9859f741e082542a385502f25dbf55296c3a545e3872760ab73617de4a96\
    262c6f5d9e98bf9292dc29f8f41dbd289a147ce9da3113b5f0b8c00a60b1ce1d7e819d7a431d7c90ea0e5fffffffffffffffffffffffffffffffffffffffffffffffffc7634d81f4372ddf\
    581a0db248b0a77aecec196accc5297301";
const X25519: &str = "010000000300000000000000200000002000000001000000000000007fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffed000000000000000000000000000000\
    0000000000000000000000000000076d0600000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
    00000000000920ae19a1b8a086b4e01edd2c7748d14c923d4d7e6d7c61b229e9c5a27eced3d91000000000000000000000000000000014def9dea2f79cd65812631a5cf5d3ed08";

pub fn numbers(curve: crate::Curve) -> alloc::vec::Vec<u8> {
    let text = match curve {
        crate::Curve::P256 => P256,
        crate::Curve::P384 => P384,
        crate::Curve::X25519 => X25519,
    };
    let digit = |byte: u8| if byte > b'9' { byte - b'a' + 10 } else { byte - b'0' };
    text.as_bytes().as_chunks::<2>().0.iter().map(|pair| digit(pair[0]) << 4 | digit(pair[1])).collect()
}
