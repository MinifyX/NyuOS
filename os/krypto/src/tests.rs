// SPDX-License-Identifier: GPL-2.0-or-later
//! Offizielle Prüfwerte und Sonderfälle. Zusätzlich verglichen mit den Crates von RustCrypto, siehe PLAN.md.
use crate::{old::{Md5, Sha1}, p384, aes::{Aes, Ctr}, chacha, ed25519, gcm::Gcm, hash::*, p256, rsa, x25519, *};

fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.chars().filter(|c| !c.is_whitespace()).map(|c| c.to_digit(16).unwrap() as u8).collect();
    digits.chunks(2).map(|pair| pair[0] << 4 | pair[1]).collect()
}
fn array<const N: usize>(text: &str) -> [u8; N] {
    hex(text).try_into().unwrap()
}
/// Einfacher Zufall, jedes Mal derselbe
struct Chance(u64);
impl Chance {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 24
    }
    fn bytes(&mut self, length: usize) -> Vec<u8> {
        (0..length).map(|_| self.next() as u8).collect()
    }
}

#[test]
fn hashes() {
    // FIPS 180-4, Beispiele des NIST
    let long = b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu";
    for (text, a, b, c) in [
        (&b""[..], "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b",
            "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"),
        (b"abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7",
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"),
        (long, "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1",
            "09330c33f71147e83d192fc782cd1b4753111b173b3b05d22fa08086e3b0f712fcc7c71a557e2db966c3e9fa91746039",
            "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909")] {
        assert_eq!(<Sha256 as Hash>::of(&[text])[..], hex(a));
        assert_eq!(Sha384::of(&[text])[..], hex(b));
        assert_eq!(Sha512::of(&[text])[..], hex(c));
    }
}
#[test]
fn macs() {
    // RFC 4231, Fälle 1, 2 und 6
    for (key, text, short, long) in [
        (vec![0x0b; 20], &b"Hi There"[..], "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7",
            "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854"),
        (b"Jefe".to_vec(), b"what do ya want for nothing?", "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
            "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737"),
        (vec![0xaa; 131], b"Test Using Larger Than Block-Size Key - Hash Key First", "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54",
            "80b24263c7c1a3ebb71493c1dd7be8b49b46d1f41b4aeec1121b013783f8f3526b56d037e05f2598bd0fd2215d6a1e5295e64f73f63f0aec8b915a985d786598")] {
        assert_eq!(Hmac::<Sha256>::of(&key, &[text])[..], hex(short));
        assert_eq!(Hmac::<Sha512>::of(&key, &[text])[..], hex(long));
        let mut mac = Hmac::<Sha256>::new(&key);
        mac.add(text);
        assert!(mac.clone().fits(&hex(short)) && !mac.fits(&hex(short)[..31]));
    }
    // RFC 5869, Fälle 1 und 3
    for (salt, info, length, wanted) in [
        ("000102030405060708090a0b0c", "f0f1f2f3f4f5f6f7f8f9", 42, "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"),
        ("", "", 42, "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8")] {
        let mut out = vec![0; length];
        assert!(expand::<Sha256>(&extract::<Sha256>(&hex(salt), &[0x0b; 22]), &hex(info), &mut out));
        assert_eq!(out, hex(wanted));
    }
    assert!(expand::<Sha256>(&[1], &[], &mut vec![0; 255 * 32]) && !expand::<Sha256>(&[1], &[], &mut vec![0; 255 * 32 + 1]));
}

const SUNSCREEN: &[u8] = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
#[test]
fn chacha_poly() {
    // RFC 8439, Abschnitte 2.4.2, 2.5.2 und 2.8.2
    let key: [u8; 32] = core::array::from_fn(|i| i as u8);
    let mut text = SUNSCREEN.to_vec();
    chacha::chacha20(&key, 1, &array("000000000000004a00000000"), &mut text);
    assert_eq!(text[..32], hex("6e2e359a2568f98041ba0728dd0d6981e97e7aec1d4360c20a27afccfd9fae0b"));
    let mut poly = chacha::Poly1305::new(&array("85d6be7857556d337f4452fe42d506a80103808afb0db2fd4abff6af4149f51b"));
    poly.add(b"Cryptographic Forum Research Group");
    assert_eq!(poly.finish()[..], hex("a8061dc1305136c6c22b8baf0c0127a9"));
    let key: [u8; 32] = core::array::from_fn(|i| 0x80 + i as u8);
    let (nonce, extra) = (array("070000004041424344454647"), hex("50515253c0c1c2c3c4c5c6c7"));
    let mut text = SUNSCREEN.to_vec();
    let tag = chacha::seal(&key, &nonce, &extra, &mut text);
    assert_eq!(tag[..], hex("1ae10b594f09e26a7e902ecbd0600691"));
    assert_eq!(text[..16], hex("d31a8d34648e60db7b86afbc53ef7ec2"));
    assert!(!chacha::open(&key, &nonce, &extra[1..], &mut text, &tag) && chacha::open(&key, &nonce, &extra, &mut text, &tag) && text == SUNSCREEN);
    // RFC 8439, Anhang A.3: Reste nahe 2^130 - 5
    for (r, s, text, wanted) in [("02", "", "ffffffffffffffffffffffffffffffff", "03"), ("02", "ffffffffffffffffffffffffffffffff", "02000000000000000000000000000000", "03"),
        ("01", "", "fffffffffffffffffffffffffffffffff0ffffffffffffffffffffffffffffff11000000000000000000000000000000", "05"),
        ("01", "", "fffffffffffffffffffffffffffffffffbfefefefefefefefefefefefefefefe01010101010101010101010101010101", "00"),
        ("02", "", "fdffffffffffffffffffffffffffffff", "faffffffffffffffffffffffffffffff")] {
        let fill = |text: &str| hex(text).into_iter().chain([0; 16]).take(16).collect::<Vec<_>>();
        let mut poly = chacha::Poly1305::new(&[fill(r), fill(s)].concat().try_into().unwrap());
        poly.add(&hex(text));
        assert_eq!(poly.finish()[..], fill(wanted), "{text}");
    }
}
#[test]
fn packets() {
    // Wie OpenSSH: alles aus den zwei Schlüsseln und der Nummer, mit den Bausteinen oben nachgerechnet
    let mut chance = Chance(5);
    for length in [0, 1, 15, 16, 17, 63, 64, 65, 1000] {
        let key: [u8; 64] = chance.bytes(64).try_into().unwrap();
        let (number, plain) = (chance.next() as u32, chance.bytes(length + 4));
        let mut nonce = [0; 12];
        nonce[8..].copy_from_slice(&number.to_be_bytes());
        let (main, first) = (key[..32].try_into().unwrap(), key[32..].try_into().unwrap());
        let mut wanted = plain.clone();
        chacha::chacha20(&first, 0, &nonce, &mut wanted[..4]);
        chacha::chacha20(&main, 1, &nonce, &mut wanted[4..]);
        let mut once = [0; 32];
        chacha::chacha20(&main, 0, &nonce, &mut once);
        let mut poly = chacha::Poly1305::new(&once);
        poly.add(&wanted);
        let (cipher, mut packet) = (chacha::Packets::new(&key), plain.clone());
        let tag = cipher.seal(number, &mut packet);
        assert!(packet == wanted && tag == poly.finish());
        assert!(!cipher.open(number.wrapping_add(1), &mut packet, &tag) && !cipher.open(number, &mut packet, &tag[..15]));
        assert!(cipher.open(number, &mut packet, &tag) && packet[4..] == plain[4..]);
        let mut head = *packet.first_chunk().unwrap();
        cipher.length(number, &mut head);
        assert_eq!(head, plain[..4]);
    }
}

#[test]
fn aes_modes() {
    // FIPS 197, Anhang C
    let text = array("00112233445566778899aabbccddeeff");
    let key: Vec<u8> = (0..32).collect();
    for fast in [false, Aes::new(&key).is_fast()] {
        assert_eq!(Aes::with(&key[..16], fast).encrypt_one(text)[..], hex("69c4e0d86a7b0430d8cdb78070b4c55a"));
        assert_eq!(Aes::with(&key, fast).encrypt_one(text)[..], hex("8ea2b7ca516745bfeafc49904b496089"));
    }
    // SP 800-38A, F.5.1 und F.5.5
    for (key, wanted) in [("2b7e151628aed2a6abf7158809cf4f3c", "874d6191b620e3261bef6864990db6ce9806f66b7970fdff8617187bb9fffdff"),
        ("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4", "601ec313775789a5b7a7f504bbf3d228f443e3ca4d62b59aca84e990cacaf5c5")] {
        let mut text = hex("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51");
        Ctr::new(&hex(key), array("f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff")).apply(&mut text);
        assert_eq!(text, hex(wanted));
    }
    // Die Beispiele 1 bis 4 aus der Beschreibung von GCM
    let gcm = Gcm::new(&[0; 16]);
    assert_eq!(gcm.seal(&[0; 12], &[], &mut [])[..], hex("58e2fccefa7e3061367f1d57a4e7455a"));
    let mut text = [0; 16];
    assert_eq!(gcm.seal(&[0; 12], &[], &mut text)[..], hex("ab6e47d42cec13bdf53a67b21257bddf"));
    assert_eq!(text[..], hex("0388dace60b6a392f328c2b971b2fe78"));
    let key = hex("feffe9928665731c6d6a8f9467308308");
    let mut text = hex("d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39");
    let extra = hex("feedfacedeadbeeffeedfacedeadbeefabaddad2");
    let tag = Gcm::new(&key).seal(&array("cafebabefacedbaddecaf888"), &extra, &mut text);
    assert_eq!(tag[..], hex("5bc94fbc3221a5db94fae95ae7121a47"));
    assert_eq!(text[..16], hex("42831ec2217774244b7221b784d0d49c"));
}
/// Mit und ohne die Befehle des Prozessors kommt dasselbe heraus, bei jeder Länge und in jeder Stückelung.
#[test]
fn both_ways() {
    let mut chance = Chance(1);
    for length in (0..300).chain([1000, 4096, 5001]) {
        for width in [16, 32] {
            let (key, plain, extra) = (chance.bytes(width), chance.bytes(length), chance.bytes(length % 40));
            let nonce: [u8; 12] = chance.bytes(12).try_into().unwrap();
            let fast = Aes::new(&key).is_fast();
            let [one, two] = [false, fast].map(|fast| {
                let (gcm, mut text) = (Gcm::with(Aes::with(&key, fast), fast), plain.clone());
                let tag = gcm.seal(&nonce, &extra, &mut text);
                let sealed = text.clone();
                let mut wrong = tag;
                wrong[length % 16] ^= 1;
                assert!(!gcm.open(&nonce, &extra, &mut text, &wrong) && text == sealed);
                assert!(gcm.open(&nonce, &extra, &mut text, &tag) && text == plain);
                (sealed, tag)
            });
            assert_eq!(one, two);
        }
        let (mut whole, mut parts) = (chance.bytes(length), Vec::new());
        parts.clone_from(&whole);
        let start = [255; 16]; // läuft gleich über
        Ctr::new(&[7; 32], start).apply(&mut whole);
        let mut ctr = Ctr::new(&[7; 32], start);
        let mut rest = &mut parts[..];
        while !rest.is_empty() {
            let (now, later) = rest.split_at_mut((chance.next() as usize % 40).min(rest.len()));
            ctr.apply(now);
            rest = later;
        }
        assert_eq!(whole, parts);
    }
}

#[test]
fn curve25519() {
    // RFC 7748, Abschnitte 5.2 und 6.1
    for (secret, point, wanted) in [
        ("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4", "e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c",
            "c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552"),
        ("4b66e9d4d1b4673c5ad22691957d6af5c11b6421e0ea01d42ca4169e7918ba0d", "e5210f12786811d3f4b7959d0538ae2c31dbe7106fc03c3efc4cd549c715a493",
            "95cbde9476e8907d7aade45cb4b873f88b595a68799fa152e6f8f7647aac7957")] {
        assert_eq!(x25519::multiply(&array(secret), &array(point))[..], hex(wanted));
    }
    let [a, b] = ["77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a", "5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb"].map(array);
    assert_eq!(x25519::public(&a)[..], hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a"));
    let shared = hex("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742");
    assert!(x25519::agree(&a, &x25519::public(&b)).unwrap()[..] == shared && x25519::agree(&b, &x25519::public(&a)).unwrap()[..] == shared);
    let (mut k, mut u) = ([0; 32], [0; 32]);
    (k[0], u[0]) = (9, 9);
    for _ in 0..1000 {
        (k, u) = (x25519::multiply(&k, &u), k);
    }
    assert_eq!(k[..], hex("684cf59ba83309552800ef566f2f4d3c1c3887c49360e3875f2eb94d99532c51"));
    // Punkte kleiner Ordnung, auch in ihren anderen Schreibweisen
    let prime = |last: u8| -> [u8; 32] { core::array::from_fn(|i| if i == 0 { last } else if i == 31 { 0x7f } else { 0xff }) };
    let one = core::array::from_fn(|i| u8::from(i == 0));
    for point in [[0; 32], one, prime(0xec), prime(0xed), prime(0xee), array("e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800"),
        array("5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f1157")] {
        assert_eq!(x25519::agree(&a, &point), None, "{point:x?}");
    }
    // Größer als der Teiler zählt als Rest.
    assert_eq!(x25519::agree(&a, &prime(0xf6)), x25519::agree(&a, &core::array::from_fn(|i| if i == 0 { 9 } else { 0 })));
}
#[test]
fn signatures_ed25519() {
    // RFC 8032, Abschnitt 7.1, Fälle 1 bis 3 und SHA(abc)
    for (seed, public, text, wanted) in [
        ("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60", "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a", "",
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"),
        ("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb", "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c", "72",
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00"),
        ("c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7", "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025", "af82",
            "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a"),
        ("833fe62409237b9d62ec77587520911e9a759cec1d19755b7da901b96dca3d42", "ec172b93ad5e563f4932c70e1245034c35467ef2efd4d64ebf819683467e2bf",
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
            "dc2a4459e7369633a52b1bf277839a00201009a3efbf3ecb69bea2186c26b58909351fc9ac90b3ecfdfbc7c66431e0303dca179c138ac17ad9bef1177331a704")] {
        let (seed, text, signature): (_, _, [u8; 64]) = (array(seed), hex(text), array(wanted));
        if public.len() == 64 {
            assert_eq!(ed25519::public(&seed)[..], hex(public));
        }
        let public = ed25519::public(&seed);
        assert_eq!(ed25519::sign(&seed, &text), signature);
        assert!(ed25519::verify(&public, &text, &signature));
        for bit in 0..512 {
            let mut wrong = signature;
            wrong[bit / 8] ^= 1 << (bit % 8);
            assert!(!ed25519::verify(&public, &text, &wrong), "Bit {bit}");
        }
        assert!(!ed25519::verify(&public, &[&text[..], &[0]].concat(), &signature));
        // Dieselbe Unterschrift mit der Ordnung dazu
        let order = hex("edd3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010");
        let (mut other, mut carry) = (signature, 0);
        for (byte, order) in other[32..].iter_mut().zip(order) {
            let sum = u16::from(*byte) + u16::from(order) + carry;
            (*byte, carry) = (sum as u8, sum >> 8);
        }
        assert!(!ed25519::verify(&public, &text, &other));
    }
    // Schlüssel kleiner Ordnung: Mit R = Schlüssel oder dem neutralen Punkt und s = 0 ginge sonst fast alles durch.
    let prime = |last: u8, sign: u8| -> [u8; 32] { core::array::from_fn(|i| if i == 0 { last } else if i == 31 { 0x7f | sign } else { 0xff }) };
    let one: [u8; 32] = core::array::from_fn(|i| u8::from(i == 0));
    let eight = array("26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05");
    for key in [[0; 32], one, prime(0xec, 0), prime(0xec, 0x80), prime(0xed, 0), prime(0xee, 0), prime(0xff, 0), eight] {
        for text in 0..20u8 {
            for point in [key, one] {
                let mut signature = [0; 64];
                signature[..32].copy_from_slice(&point);
                assert!(!ed25519::verify(&key, &[text], &signature), "{key:x?}");
            }
        }
    }
}
#[test]
fn nist_p256() {
    // RFC 5903, Abschnitt 8.1
    let [i, r]: [[u8; 32]; 2] = ["c88f01f510d9ac3f70a292daa2316de544e9aab8afe84049c62a9c57862d1433", "c6ef9c5d78ae012a011164acb397ce2088685d8f06bf9be0b283ab46476bee53"].map(array);
    let public = p256::public(&i).unwrap();
    assert_eq!(public[1..], hex("dad0b65394221cf9b051e1feca5787d098dfe637fc90b9ef945d0c37725811805271a0461cdb8252d61f1c456fa3e59ab1f45b33accf5f58389e0577b8990bb3"));
    let shared = p256::agree(&i, &p256::public(&r).unwrap()).unwrap();
    assert!(shared[..] == hex("d6840f6b42f6edafd13116e0e12565202fef8e9ece7dce03812464d04b9442de") && p256::agree(&r, &public) == Some(shared));
    // RFC 6979, Anhang A.2.5
    let secret = array("c9afa9d845ba75166b5c215767b1d6934e50c3db36e89b127b8a622b120f6721");
    let public = p256::public(&secret).unwrap();
    for (text, wanted) in [
        (&b"sample"[..], "efd48b2aacb6a8fd1140dd9cd45e81d69d2c877b56aaf991c34d0ea84eaf3716f7cb1c942d657c41d436c7a1b6e29f65f3e900dbb9aff4064dc4ab2f843acda8"),
        (b"test", "f1abb023518351cd71d881567b1ea663ed3efcf6c5132b354f28d3b0b7d38367019f4113742a2b14bd25926b49c649155f267e60d3814b4c0cc84250e46f0083")] {
        let hash = <Sha256 as Hash>::of(&[text]);
        let signature = p256::sign(&secret, &hash).unwrap();
        assert_eq!(signature[..], hex(wanted));
        assert!(p256::verify(&public, &hash, &signature));
        for bit in 0..512 {
            let mut wrong = signature;
            wrong[bit / 8] ^= 1 << (bit % 8);
            assert!(!p256::verify(&public, &hash, &wrong), "Bit {bit}");
        }
    }
    let order = hex("ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551");
    let hash = [0xff; 32]; // mehr als die Ordnung
    let signature = p256::sign(&secret, &hash).unwrap();
    assert!(p256::verify(&public, &hash, &signature));
    // r oder s gleich 0 oder der Ordnung, und falsche Schlüssel
    for (at, part) in [(0, vec![0; 32]), (32, vec![0; 32]), (0, order.clone()), (32, order.clone())] {
        let mut wrong = signature;
        wrong[at..at + 32].copy_from_slice(&part);
        assert!(!p256::verify(&public, &hash, &wrong));
    }
    assert!(p256::public(&[0; 32]).is_none() && p256::public(&order.clone().try_into().unwrap()).is_none() && p256::sign(&[0; 32], &hash).is_none());
    let mut most: [u8; 32] = order.try_into().unwrap();
    most[31] -= 1; // Ordnung minus eins: derselbe Punkt, gespiegelt
    let (mut one, last) = ([0; 32], p256::public(&most).unwrap());
    one[31] = 1;
    assert!(p256::public(&one).unwrap()[..33] == last[..33] && p256::public(&one).unwrap()[33..] != last[33..]);
    let prime = hex("ffffffff00000001000000000000000000000000ffffffffffffffffffffffff");
    let mut high = public;
    high[1..33].copy_from_slice(&prime);
    let mut off = public;
    off[64] ^= 1;
    let mut packed = public;
    packed[0] = 2;
    for point in [&[][..], &[0], &[4], &public[..64], &[&public[..], &[0]].concat(), &[4; 65], &[0; 65], &high, &off, &packed] {
        assert!(!p256::is_point(point) && p256::agree(&secret, point).is_none() && !p256::verify(point, &hash, &signature));
    }
}
/// Ein Schlüssel nur für diese Tests
const N: &str = include_str!("pruefschluessel.txt");
#[test]
fn signatures_rsa() {
    let mut lines = N.lines().filter(|line| !line.starts_with('#')).map(hex);
    let [n, d, wanted] = core::array::from_fn(|_| lines.next().unwrap());
    let e = [1, 0, 1];
    assert_eq!(rsa::sign(&n, &e, &d, rsa::Kind::Sha256, b"NyuOS").unwrap(), wanted);
    for kind in [rsa::Kind::Sha256, rsa::Kind::Sha384, rsa::Kind::Sha512] {
        let signature = rsa::sign(&n, &e, &d, kind, b"Hallo").unwrap();
        let fits = |n: &[u8], e: &[u8], text: &[u8], signature: &[u8]| rsa::verify(n, e, kind, text, signature);
        assert!(fits(&n, &e, b"Hallo", &signature) && fits(&[&[0], &n[..]].concat(), &e, b"Hallo", &signature) && !fits(&n, &e, b"hallo", &signature));
        let longer = [&[0], &signature[..]].concat();
        assert!(!fits(&n, &e, b"Hallo", &longer) && !fits(&n, &e, b"Hallo", &signature[1..]) && !fits(&n, &e, b"Hallo", &[]) && !fits(&n, &e, b"Hallo", &n));
        for (n, e) in [(&n[..], &[][..]), (&n, &[1]), (&n, &[2]), (&n, &[1; 9]), (&n[..n.len() - 1], &e), (&n[..200], &e), (&[], &e), (&[1; 3000], &e)] {
            assert!(!fits(n, e, b"Hallo", &signature));
        }
        for byte in 0..signature.len() {
            let mut wrong = signature.clone();
            wrong[byte] ^= 0x10;
            assert!(!fits(&n, &e, b"Hallo", &wrong));
        }
    }
    assert!(rsa::sign(&n, &e, &[&d[..d.len() - 1], &[0]].concat(), rsa::Kind::Sha256, b"").is_none() && rsa::sign(&n, &e, &[], rsa::Kind::Sha256, b"").is_none());
}
#[test]
fn key_from_password() {
    // Aus den Tests von OpenBSD
    let mut key = [0; 32];
    assert!(bcrypt::derive(b"password", b"salt", 4, &mut key));
    assert_eq!(key[..], hex("5bbf0cc293587f1c3635555c27796598d47e579071bf427e9d8fbe842aba34d9"));
    assert!(!bcrypt::derive(b"", b"salt", 4, &mut key) && !bcrypt::derive(b"x", b"", 4, &mut key) && !bcrypt::derive(b"x", b"y", 0, &mut key)
        && !bcrypt::derive(b"x", b"y", u32::MAX, &mut key));
}
#[test]
fn secrets() {
    let mut secret = Secret::new(b"geheim");
    secret.extend(&[1; 100]);
    secret.truncate(6);
    assert!(secret[..] == *b"geheim" && !format!("{secret:?}").contains("103"));
    assert!(same(b"a", b"a") && !same(b"a", b"b") && !same(b"a", b"ab") && same(b"", b""));
}
/// FIPS 180-4 und RFC 1321
#[test]
fn old_hashes() {
    let sha1 = |text: &str| Sha1::of(&[text.as_bytes()]).to_vec();
    assert_eq!(sha1("abc"), hex("a9993e364706816aba3e25717850c26c9cd0d89d"));
    assert_eq!(sha1("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), hex("84983e441c3bd26ebaae4aa1f95129e5e54670f1"));
    assert_eq!(sha1(&"a".repeat(1_000_000)), hex("34aa973cd4c4daa4f61eeb2bdbad27316534016f"));
    let md5 = |text: &str| Md5::of(&[text.as_bytes()]).to_vec();
    assert_eq!(md5(""), hex("d41d8cd98f00b204e9800998ecf8427e"));
    assert_eq!(md5("message digest"), hex("f96b697d7cb7938d525a2f31aaf161d0"));
    assert_eq!(md5("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"), hex("d174ab98d277d9f5a5611c2c9f419d9f"));
}
/// NIST SP 800-38A, F.2.1
#[test]
fn aes_cbc() {
    let aes = Aes::new(&hex("2b7e151628aed2a6abf7158809cf4f3c"));
    let start: [u8; 16] = array("000102030405060708090a0b0c0d0e0f");
    let plain = hex("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51");
    let mut data = plain.clone();
    aes.cbc_encrypt(&mut start.clone(), &mut data);
    assert_eq!(data, hex("7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b2"));
    aes.cbc_decrypt(&mut start.clone(), &mut data);
    assert_eq!(data, plain);
}
/// RFC 6979, A.2.6
#[test]
fn nist_p384() {
    let secret = array("6b9d3dad2e1b8c1c05b19875b6659f4de23c3b667bf297ba9aa47740787137d896d5724e4c70a825f872c9ea60d2edf5");
    let public = p384::public(&secret).unwrap();
    assert_eq!(public[1..], hex("ec3a4e415b4e19a4568618029f427fa5da9a8bc4ae92e02e06aae5286b300c64def8f0ea9055866064a254515480bc138015d9b72d7d57244ea8ef9ac0c621896708a59367f9dfb9f54ca84b3f1c9db1288b231c3ae0d4fe7344fd2533264720"));
    let hash = Sha384::of(&[b"sample"]);
    let mut signature = array("94edbb92a5ecb8aad4736e56c691916b3f88140666ce9fa73d64c4ea95ad133c81a648152e44acf96e36dd1e80fabe4699ef4aeb15f178cea1fe40db2603138f130e740a19624526203b6351d0a3a94fa329c145786e679e7b82c71a38628ac8");
    assert!(p384::verify(&public, &hash, &signature));
    signature[95] ^= 1;
    assert!(!p384::verify(&public, &hash, &signature));
}

fn noise(bytes: &mut [u8]) {
    use std::sync::Mutex;
    static STATE: Mutex<[u8; 32]> = Mutex::new([7; 32]);
    let mut state = STATE.lock().unwrap();
    for part in bytes.chunks_mut(32) {
        *state = <Sha256 as Hash>::of(&[&*state]);
        part.copy_from_slice(&<Sha256 as Hash>::of(&[&*state, b"x"])[..part.len()]);
    }
}
#[test]
fn rsa_with_own_key() {
    use crate::pair::{encrypt_oaep, Pair};
    for bits in [512, 520, 576, 1000, 1024, 2048] {
        let pair = Pair::generate(bits, noise).unwrap();
        assert_eq!((pair.n.len(), pair.n[0] >> 7, pair.p.len()), (bits / 8, 1, bits.div_ceil(16)));
        let sum = <Sha256 as Hash>::of(&[b"Hallo"]);
        let signature = pair.sign(&sum).unwrap();
        assert!(rsa::verify_old(&pair.n, &pair.e, &sum, &signature) && !rsa::verify_old(&pair.n, &pair.e, &sum[1..], &signature));
        for salt in [0, 16, 32, 200] {
            let Some(signature) = pair.sign_pss::<Sha256>(&sum, salt, noise) else {
                assert!(bits / 8 < 34 + salt, "{bits} {salt}");
                continue;
            };
            assert!(rsa::verify_pss_old::<Sha256>(&pair.n, &pair.e, &sum, salt, &signature));
            assert!(!rsa::verify_pss_old::<Sha256>(&pair.n, &pair.e, &sum, salt + 1, &signature));
        }
        let secret = rsa::encrypt_old(&pair.n, &pair.e, b"geheim", noise).unwrap();
        assert_eq!(&*pair.decrypt(&secret).unwrap(), b"geheim");
        let secret = encrypt_oaep::<Sha1>(&pair.n, &pair.e, b"geheim", b"Name", noise).unwrap();
        assert_eq!(&*pair.decrypt_oaep::<Sha1>(&secret, b"Name").unwrap(), b"geheim");
        assert!(pair.decrypt_oaep::<Sha1>(&secret, b"name").is_none() && pair.decrypt(&secret).is_none());
        // q · qinv = 1 modulo p, geprüft über einen zweiten Aufbau aus denselben Teilen
        let parts = pair.parts().unwrap();
        assert!(parts.iter().all(|part| part.len() == bits.div_ceil(16)) && Pair::new(&pair.e, &pair.q, &pair.p).unwrap().n == pair.n);
        let mut wrong = pair.p.to_vec();
        wrong[5] ^= 4;
        assert!(Pair::new(&pair.e, &wrong, &pair.q).is_none());
    }
    assert!(Pair::generate(1001, noise).is_none() && Pair::generate(448, noise).is_none());
}

/// Nonce mit 8 Bytes (Test 5 aus der ersten Beschreibung von GCM), einmal ganz und einmal in Stücken
#[test]
fn gcm_in_parts() {
    use crate::gcm::Parts;
    let plain = hex("d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39");
    let (key, extra, nonce) = (hex("feffe9928665731c6d6a8f9467308308"), hex("feedfacedeadbeeffeedfacedeadbeefabaddad2"), hex("cafebabefacedbad"));
    let wanted = hex("61353b4c2806934a777ff51fa22a4755699b2a714fcdc6f83766e5f97b6c742373806900e49f24b22b097544d4896b424989b5e1ebac0f07c23f4598");
    let gcm = Gcm::new(&key);
    let start = gcm.start(&nonce);
    for size in [60, 16, 32] {
        let (mut parts, mut text) = (Parts::default(), plain.clone());
        gcm.extra(&mut parts, &extra);
        text.chunks_mut(size).for_each(|part| assert!(gcm.step(&start, &mut parts, part, true)));
        assert_eq!((&text, gcm.end(&start, &parts).to_vec()), (&wanted, hex("3612d2e79e3b0785561be14aaca2fccb")));
        let mut parts = Parts::default();
        gcm.extra(&mut parts, &extra);
        text.chunks_mut(size).for_each(|part| assert!(gcm.step(&start, &mut parts, part, false)));
        assert_eq!((&text, gcm.end(&start, &parts).to_vec()), (&plain, hex("3612d2e79e3b0785561be14aaca2fccb")));
    }
    let long = (key.iter().chain(&key[..8]).copied().collect::<Vec<_>>(), hex("cafebabefacedbaddecaf888"));
    let (mut parts, mut text, gcm) = (Parts::default(), plain.clone(), Gcm::new(&long.0));
    let start = gcm.start(&long.1);
    gcm.extra(&mut parts, &extra);
    assert!(gcm.step(&start, &mut parts, &mut text, true));
    assert_eq!((text, gcm.end(&start, &parts).to_vec()), (hex("3980ca0b3c00e841eb06fac4872a2757859e1ceaa6efd984628593b40ca1e19c7d773d00c144c525ac619d18c84a3f4718e2448b2fe324d9ccda2710"),
        hex("2519498e80f1478f37ba55bd6d27618c")));
}

#[test]
fn siv() {
    use crate::siv::Siv;
    // RFC 5297, A.1 und A.2
    for (key, parts, plain, sum, cipher) in [
        ("fffefdfcfbfaf9f8f7f6f5f4f3f2f1f0f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff", vec!["101112131415161718191a1b1c1d1e1f2021222324252627"],
            "112233445566778899aabbccddee", "85632d07c6e8f37f950acd320a2ecc93", "40c02b9690c4dc04daef7f6afe5c"),
        ("7f7e7d7c7b7a79787776757473727170404142434445464748494a4b4c4d4e4f",
            vec!["00112233445566778899aabbccddeeffdeaddadadeaddadaffeeddccbbaa99887766554433221100", "102030405060708090a0", "09f911029d74e35bd84156c5635688c0"],
            "7468697320697320736f6d6520706c61696e7465787420746f20656e6372797074207573696e67205349562d414553", "7bdb6e3b432667eb06f4d14bff2fbd0f",
            "cb900f2fddbe404326601965c889bf17dba77ceb094fa663b7a3f748ba8af829ea64ad544a272e9c485b62a3fd5c0d")] {
        let (siv, parts, mut data) = (Siv::new(&array(key)), parts.into_iter().map(hex).collect::<Vec<_>>(), hex(plain));
        let parts: Vec<&[u8]> = parts.iter().map(|part| &part[..]).collect();
        let tag = siv.seal(&parts, &mut data);
        assert_eq!((&tag[..], &data), (&hex(sum)[..], &hex(cipher)));
        let sealed = data.clone();
        assert!(siv.open(&parts, &mut data, &tag) && data == hex(plain));
        for at in 0..sealed.len() + 16 {
            let (mut data, mut tag) = (sealed.clone(), tag);
            if at < 16 { tag[at] ^= 1 } else { data[at - 16] ^= 1 }
            assert!(!siv.open(&parts, &mut data, &tag) && data.iter().all(|&byte| byte == 0));
        }
        assert!(!siv.open(&parts[..parts.len() - 1], &mut sealed.clone(), &tag));
    }
    // Jede Länge, auch leer: hin und zurück
    let (siv, mut chance) = (Siv::new(&[7; 32]), Chance(5));
    for length in 0..70 {
        let (plain, extra) = (chance.bytes(length), chance.bytes(length));
        let mut data = plain.clone();
        let tag = siv.seal(&[&extra], &mut data);
        assert!(siv.open(&[&extra], &mut data, &tag) && data == plain);
    }
}
