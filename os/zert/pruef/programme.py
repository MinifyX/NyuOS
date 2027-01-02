# SPDX-License-Identifier: GPL-2.0-or-later
"""Erzeugt programme.bin für die Tests von zert: python programme.py. Braucht openssl ab 3.4. Die Schlüssel verfallen danach.

Jedes Stück hat seine Länge (4 Bytes) davor: das Stammzertifikat, dann vier kleine PE-Dateien, unterschrieben von „Beispiel GmbH“ (RSA),
„Beispiel GmbH“ (P-384), jemandem mit einem Zertifikat nur für Server und jemandem mit einem, das nicht sagt, wofür es ist.
Danach sechs mit einem Zertifikat, das nur 2020 galt: mit gültigem Zeitstempel, ohne, mit einem von 2022, mit dem für ein anderes
Programm, mit einem von jemandem, der keine ausstellen darf, und eins, dessen Zertifikat Zeitstempel ausschließt.

`python programme.py zeitstempel` erzeugt stattdessen nur zeitstempel.bin: zwei Stammzertifikate, dann eine Datei vom ersten mit einem Zeitstempel vom zweiten
und eine umgekehrt. Die Zertifikate der Programme galten nur 2020.

`python programme.py policies` only makes policies.bin: a root, then programs whose certificate carries Microsoft's critical list of application policies.
See `application_policies` in the tests for their order."""
import hashlib, pathlib, struct, subprocess, sys, tempfile

HERE = pathlib.Path(__file__).parent


def der(tag, *parts):
    body = b"".join(parts)
    length = bytes([len(body)]) if len(body) < 128 else (lambda raw: bytes([128 + len(raw)]) + raw)(len(body).to_bytes((len(body).bit_length() + 7) // 8, "big"))
    return bytes([tag]) + length + body


def oid(text):
    first, second, *rest = map(int, text.split("."))
    out = bytes([first * 40 + second])
    for number in rest:
        part = [number & 127]
        while number := number >> 7:
            part.insert(0, number & 127 | 128)
        out += bytes(part)
    return der(6, out)


SEQ, SET = 0x30, 0x31
SUM = "1.3.6.1.4.1.311.2.1.4"
SHA256 = der(SEQ, oid("2.16.840.1.101.3.4.2.1"), der(5))


def field(raw, at):
    """Anfang des Inhalts und Ende des Stücks, das bei `at` beginnt"""
    length, start = raw[at + 1], at + 2
    if length & 128:
        start += length & 127
        length = int.from_bytes(raw[at + 2:start], "big")
    return start, start + length


def program():
    """Eine kleine gültige PE-Datei für 64 Bit, die sofort endet, ohne Unterschrift"""
    head = b"MZ".ljust(0x3C, b"\0") + struct.pack("<I", 64) + b"PE\0\0" + struct.pack("<HHIIIHH", 0x8664, 1, 0, 0, 0, 240, 0x22)
    # Fassung, Größen, Einstieg, Ort im Speicher, Ausrichtung, Fassungen, Größe im Speicher und des Kopfs, Prüfsumme, Konsole, Stapel und Heap
    head += struct.pack("<HBBIIIIIQIIHHHHHHIIIIHHQQQQII", 0x20B, 14, 0, 512, 0, 0, 0x1000, 0x1000, 0x140000000, 0x1000, 512, 6, 0, 0, 0, 6, 0, 0,
                        0x2000, 512, 0, 3, 0x8100, 1 << 20, 4096, 1 << 20, 4096, 0, 16) + bytes(128)
    head += b".text".ljust(8, b"\0") + struct.pack("<IIIIIIHHI", 512, 0x1000, 512, 512, 0, 0, 0, 0, 0x60000020)
    return bytearray(head.ljust(512, b"\0") + b"\x31\xc0\xc3 Hallo, ich bin ein Programm.".ljust(512, b"\0"))


def seal(kind, content, wrapped, leaf, key, others, extra=None):
    """Unterschreibt nach PKCS #7. `wrapped` ist der Inhalt mit seiner Kennung, `extra` macht aus der Unterschrift etwas zum Anhängen."""
    attributes = sorted([der(SEQ, oid("1.2.840.113549.1.9.3"), der(SET, oid(kind))),
                         der(SEQ, oid("1.2.840.113549.1.9.4"), der(SET, der(4, hashlib.sha256(content).digest())))])
    (folder / "message").write_bytes(der(SET, *attributes))
    signature = subprocess.run(["openssl", "dgst", "-sha256", "-sign", key, folder / "message"], check=True, capture_output=True).stdout
    # Aussteller und Nummer stehen im Zertifikat nach der Fassung: Nummer, Verfahren, Aussteller.
    at = field(leaf, field(leaf, 0)[0])[0]
    serial = field(leaf, at)[1]
    number = field(leaf, serial)[1]
    issuer = field(leaf, number)[1]
    end = field(leaf, issuer)[1]
    method = der(SEQ, oid("1.2.840.113549.1.1.1"), der(5)) if key.name == "RSA.key" else der(SEQ, oid("1.2.840.10045.4.3.2"))
    after = [der(0xA1, extra(signature))] if extra else []
    signer = der(SEQ, der(2, b"\1"), der(SEQ, leaf[issuer:end], leaf[serial:number]), SHA256, der(0xA0, *attributes), method, der(4, signature), *after)
    return der(SEQ, oid("1.2.840.113549.1.7.2"), der(0xA0, der(SEQ, der(2, b"\1"), der(SET, SHA256), der(SEQ, oid(kind), der(0xA0, wrapped)),
               der(0xA0, leaf, *others), der(SET, signer))))


def stamp(time, leaf, key, others, about=None):
    """Zeitstempel nach RFC 3161, `about` statt der Unterschrift, zu der er gehört"""
    def make(signature):
        info = der(SEQ, der(2, b"\1"), oid("1.3.6.1.4.1.99999.1"), der(SEQ, SHA256, der(4, hashlib.sha256(about or signature).digest())), der(2, b"\7"), der(24, time))
        return der(SEQ, oid("1.3.6.1.4.1.311.3.3.1"), der(SET, seal("1.2.840.113549.1.9.16.1.4", info, der(4, info), leaf, key, others)))
    return make


def signed(leaf, key, others, extra=None):
    file = program()
    entry = 64 + 24 + 112 + 32
    digest = hashlib.sha256(file[:64 + 24 + 64] + file[64 + 24 + 68:entry] + file[entry + 8:]).digest()
    content = der(SEQ, oid("1.3.6.1.4.1.311.2.1.15"), der(SEQ, der(3, b"\0"))) + der(SEQ, SHA256, der(4, digest))
    everything = seal(SUM, content, der(SEQ, content), leaf, key, others, extra)
    table = (struct.pack("<IHH", 8 + len(everything), 0x200, 2) + everything)
    table = table.ljust((len(table) + 7) // 8 * 8, b"\0")
    file[entry:entry + 8] = struct.pack("<II", len(file), len(table))
    return bytes(file) + table


with tempfile.TemporaryDirectory() as folder:
    folder = pathlib.Path(folder)

    def make(name, issuer, kind, extra, start="20260101000000Z", end="20360101000000Z"):
        key, wish, out = (folder / f"{name}.{end_}" for end_ in ("key", "csr", "der"))
        run = lambda *words: subprocess.run(["openssl", *map(str, words)], check=True, capture_output=True)
        run("genpkey", "-algorithm", *kind, "-out", key)
        run("req", "-new", "-key", key, "-subj", "/C=DE/O=Beispiel GmbH/CN=" + name, "-out", wish)
        (folder / "ext").write_text(extra)
        signer = ["-signkey", key] if issuer is None else ["-CA", folder / f"{issuer}.der", "-CAkey", folder / f"{issuer}.key"]
        run("x509", "-req", "-in", wish, *signer, "-not_before", start, "-not_after", end, "-extfile", folder / "ext", "-outform", "DER", "-out", out)
        return out.read_bytes(), key

    RSA, EC = ["RSA", "-pkeyopt", "rsa_keygen_bits:2048"], ["EC", "-pkeyopt", "ec_paramgen_curve:P-384"]
    CA = "basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign\n"
    LONG = {"start": "20190101000000Z"}
    root = make("Wurzel", None, RSA, CA, **LONG)[0]
    middle = make("Mitte", "Wurzel", EC, CA + "extendedKeyUsage=codeSigning\n", **LONG)[0]
    if sys.argv[1:] == ["zeitstempel"]:
        make("Uhr", None, RSA, CA, **LONG)
        pair, parts = ("Wurzel", "Uhr"), []
        for name in pair:
            parts.append((folder / f"{name}.der").read_bytes())
        for name, other in (pair, pair[::-1]):
            own = make(f"Programm {name}", name, EC, "extendedKeyUsage=codeSigning\n", start="20200101000000Z", end="20210101000000Z")
            clock = make(f"Zeit {other}", other, EC, "extendedKeyUsage=critical,timeStamping\n", **LONG)
            parts.append(signed(*own, [], stamp(b"20200601120000Z", *clock, [])))
        (HERE / "zeitstempel.bin").write_bytes(b"".join(struct.pack("<I", len(part)) + part for part in parts))
        sys.exit()
    if sys.argv[1:] == ["policies"]:
        def listed(*purposes, raw=None):
            body = raw if raw is not None else der(SEQ, *(der(SEQ, oid(one)) for one in purposes))
            return "1.3.6.1.4.1.311.21.10=critical,DER:" + ":".join(f"{byte:02x}" for byte in body) + "\n"
        SIGN, STORE, ANY, LIFE, SERVER = "1.3.6.1.5.5.7.3.3", "1.3.6.1.4.1.311.76.3.1", "1.3.6.1.4.1.311.10.12.1", "1.3.6.1.4.1.311.10.3.13", "1.3.6.1.5.5.7.3.1"
        usual, year = "extendedKeyUsage=critical,codeSigning\n", {"start": "20200101000000Z", "end": "20210101000000Z"}
        strict = make("Strenge Mitte", "Wurzel", EC, CA + usual + listed(SERVER), **LONG)[0]
        clock = (*make("Zeit", "Wurzel", EC, "extendedKeyUsage=critical,timeStamping\n" + listed("1.3.6.1.5.5.7.3.8"), **LONG), [])
        parts = [root]
        for name, extra in [("Beide", usual + listed(SIGN, STORE)), ("Alle", usual + listed(ANY)), ("Nur Laden", usual + listed(STORE)),
                            ("Andere", "extendedKeyUsage=serverAuth\n" + listed(SIGN)), ("Leer", usual + listed()), ("Kaputt", usual + listed(raw=b"\x30\x03\x06\x01"))]:
            parts.append(signed(*make(name, "Mitte", EC, extra), [middle]))
        parts.append(signed(*make("Unter", "Strenge Mitte", EC, usual), [strict]))
        for name, purposes in [("Alt", [SIGN, STORE]), ("Kurz", [SIGN, LIFE])]:
            parts.append(signed(*make(name, "Mitte", EC, usual + listed(*purposes), **year), [middle], stamp(b"20200601120000Z", *clock)))
        (HERE / "policies.bin").write_bytes(b"".join(struct.pack("<I", len(part)) + part for part in parts))
        sys.exit()
    parts = [root]
    for name, kind, extra in [("RSA", RSA, "extendedKeyUsage=critical,codeSigning"), ("EC", EC, "extendedKeyUsage=codeSigning"), ("Server", EC, "extendedKeyUsage=serverAuth"),
                              ("Ohne", EC, "basicConstraints=CA:FALSE")]:
        parts.append(signed(*make(name, "Mitte", kind, extra + "\n"), [middle]))
    clock = (*make("Zeit", "Wurzel", EC, "extendedKeyUsage=critical,timeStamping\n", **LONG), [])
    wrong = (*make("Falsch", "Wurzel", EC, "extendedKeyUsage=codeSigning\n", **LONG), [])
    year = {"start": "20200101000000Z", "end": "20210101000000Z"}
    old = (*make("Alt", "Mitte", EC, "extendedKeyUsage=codeSigning\n", **year), [middle])
    short = (*make("Kurz", "Mitte", EC, "extendedKeyUsage=codeSigning,1.3.6.1.4.1.311.10.3.13\n", **year), [middle])
    good = b"20200601120000.123Z"
    parts += [signed(*old, stamp(good, *clock)), signed(*old), signed(*old, stamp(b"20220601120000Z", *clock)), signed(*old, stamp(good, *clock, b"anderes")),
              signed(*old, stamp(good, *wrong)), signed(*short, stamp(good, *clock))]
    (HERE / "programme.bin").write_bytes(b"".join(struct.pack("<I", len(part)) + part for part in parts))
