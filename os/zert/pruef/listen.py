# SPDX-License-Identifier: GPL-2.0-or-later
"""Erzeugt listen.bin für die Tests von zert: python listen.py. Braucht openssl ab 3.4. Die Schlüssel verfallen danach.

Listen wie die aus dem Microsoft Trusted Root Program, aber mit eigenen Schlüsseln. Jedes Stück hat seinen Namen (Länge in einem Byte) und
seine Länge (4 Bytes) davor. „anker“ ist die Wurzel, der die Listen vertrauen, „wurzel“ die, um die es darin geht."""
import datetime, hashlib, pathlib, struct, subprocess, tempfile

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
LIST, ROOTS, BLOCKED = "1.3.6.1.4.1.311.10.1", "1.3.6.1.4.1.311.10.3.9", "1.3.6.1.4.1.311.10.3.30"
SHA256 = der(SEQ, oid("2.16.840.1.101.3.4.2.1"), der(5))
PROGRAMS, STAMPS, SERVERS = "1.3.6.1.5.5.7.3.3", "1.3.6.1.5.5.7.3.8", "1.3.6.1.5.5.7.3.1"


def field(raw, at):
    """Anfang des Inhalts und Ende des Stücks, das bei `at` beginnt"""
    length, start = raw[at + 1], at + 2
    if length & 128:
        start += length & 127
        length = int.from_bytes(raw[at + 2:start], "big")
    return start, start + length


def seal(content, leaf, key, others):
    """Unterschreibt nach PKCS #7"""
    attributes = sorted([der(SEQ, oid("1.2.840.113549.1.9.3"), der(SET, oid(LIST))),
                         der(SEQ, oid("1.2.840.113549.1.9.4"), der(SET, der(4, hashlib.sha256(content).digest())))])
    (folder / "message").write_bytes(der(SET, *attributes))
    signature = subprocess.run(["openssl", "dgst", "-sha256", "-sign", key, folder / "message"], check=True, capture_output=True).stdout
    at = field(leaf, field(leaf, 0)[0])[0]
    serial = field(leaf, at)[1]
    number = field(leaf, serial)[1]
    issuer = field(leaf, number)[1]
    end = field(leaf, issuer)[1]
    signer = der(SEQ, der(2, b"\1"), der(SEQ, leaf[issuer:end], leaf[serial:number]), SHA256, der(0xA0, *attributes),
                 der(SEQ, oid("1.2.840.10045.4.3.2")), der(4, signature))
    return der(SEQ, oid("1.2.840.113549.1.7.2"), der(0xA0, der(SEQ, der(2, b"\1"), der(SET, SHA256), der(SEQ, oid(LIST), der(0xA0, der(SEQ, content))),
               der(0xA0, leaf, *others), der(SET, signer))))


def moment(year):
    """Der 1. Januar, gezählt wie bei Windows"""
    return struct.pack("<Q", int((datetime.datetime(year, 1, 1) - datetime.datetime(1601, 1, 1)).total_seconds()) * 10**7)


def purposes(*all):
    return der(SEQ, *map(oid, all))


def entry(name, **properties):
    """`p98` ist die Eigenschaft 98."""
    return der(SEQ, der(4, name), *([der(SET, *(der(SEQ, oid("1.3.6.1.4.1.311.10.11." + number[1:]), der(SET, der(4, value))) for number, value in properties.items()))]
                                    if properties else []))


def listing(usage, names, number, time, *entries):
    return der(SEQ, oid(usage)) + der(2, bytes([number])) + der(23, time) + der(SEQ, oid(names), der(5)) + der(SEQ, *entries)


with tempfile.TemporaryDirectory() as folder:
    folder = pathlib.Path(folder)

    def make(name, issuer, extra, start="20260101000000Z", end="20360101000000Z"):
        key, wish, out = (folder / f"{name}.{end_}" for end_ in ("key", "csr", "der"))
        run = lambda *words: subprocess.run(["openssl", *map(str, words)], check=True, capture_output=True)
        run("genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256", "-out", key)
        run("req", "-new", "-key", key, "-subj", "/C=DE/O=Beispiel GmbH/CN=" + name, "-out", wish)
        (folder / "ext").write_text(extra)
        signer = ["-signkey", key] if issuer is None else ["-CA", folder / f"{issuer}.der", "-CAkey", folder / f"{issuer}.key"]
        run("x509", "-req", "-in", wish, *signer, "-not_before", start, "-not_after", end, "-extfile", folder / "ext", "-outform", "DER", "-out", out)
        return out.read_bytes(), key

    CA = "basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign\n"
    parts = {}
    anchor = make("Anker", None, CA)[0]
    middle = make("Listenaussteller", "Anker", CA + f"extendedKeyUsage={ROOTS},{BLOCKED}\n")[0]
    # Gilt nur im Frühjahr. Danach zählen Listen von damals weiter, neue nicht.
    spring = {"start": "20260201000000Z", "end": "20260601000000Z"}
    for_roots = (*make("Liste", "Listenaussteller", f"extendedKeyUsage={ROOTS}\n", **spring), [middle])
    wrong_purpose = (*make("Falsch", "Listenaussteller", f"extendedKeyUsage={BLOCKED}\n", **spring), [middle])
    program_signer = (*make("Programm", "Listenaussteller", "extendedKeyUsage=codeSigning\n", **spring), [middle])
    make("Fremd", None, CA)
    stranger = (*make("Fremdliste", "Fremd", f"extendedKeyUsage={ROOTS}\n", **spring), [(folder / "Fremd.der").read_bytes()])
    root = make("Wurzel", None, CA)[0]
    own = make("Eigenes", "Wurzel", "extendedKeyUsage=codeSigning\nsubjectAltName=DNS:www.example.test\n")[0]
    server = make("Server", "Wurzel", "extendedKeyUsage=serverAuth\nsubjectAltName=DNS:www.example.test\n")[0]
    parts |= {"anker": anchor, "wurzel": root, "eigenes": own, "server": server}

    sha1, sha256 = hashlib.sha1(root).digest(), hashlib.sha256(root).digest()
    by_sha1, by_signed = "1.3.14.3.2.26", "1.3.6.1.4.1.311.10.11.15"
    march, april, july = b"260301000000Z", b"260401000000Z", b"260701000000Z"
    rules = {
        "frei": {}, "beides": {"p9": purposes(SERVERS, STAMPS, PROGRAMS)}, "nur-server": {"p9": purposes(SERVERS)}, "nur-zeit": {"p9": purposes(STAMPS)},
        "verboten": {"p122": purposes(PROGRAMS)}, "server-verboten": {"p122": purposes(SERVERS)}, "zu-ende": {"p104": moment(2025)}, "endet": {"p104": moment(2030)},
        "keine-neuen": {"p126": moment(2025)}, "neue-ab": {"p126": moment(2030)}, "aufgehoben": {"p104": b"", "p126": b""}, "aussteller-zu-ende": {"p128": moment(2025)}, "keine-neuen-server": {"p126": moment(2025), "p127": purposes(SERVERS)},
        "keine-neuen-programme": {"p126": moment(2025), "p127": purposes(PROGRAMS)}, "kaputt": {"p9": b"\x30\x05"},
    }
    for name, properties in rules.items():
        parts["liste-" + name] = seal(listing(ROOTS, by_sha1, 5, march, entry(sha1, p98=sha256, **properties)), *for_roots)
    good = entry(sha1, p98=sha256)
    parts |= {
        "neuer": seal(listing(ROOTS, by_sha1, 6, april, good), *for_roots), "zu-spaet": seal(listing(ROOTS, by_sha1, 7, july, good), *for_roots),
        "von-programm": seal(listing(ROOTS, by_sha1, 5, march, good), *program_signer), "falscher-zweck": seal(listing(ROOTS, by_sha1, 5, march, good), *wrong_purpose),
        "von-fremdem": seal(listing(ROOTS, by_sha1, 5, march, good), *stranger), "unvollstaendig": seal(listing(ROOTS, by_sha1, 5, march, good, entry(b"x" * 20, p98=b"x" * 32)), *for_roots),
        "ohne-summe": seal(listing(ROOTS, by_sha1, 5, march, entry(sha1)), *for_roots),
    }

    def signed_sum(raw):
        start = field(raw, 0)[0]
        return hashlib.sha256(raw[start:field(raw, start)[1]]).digest()

    def key_sum(raw):
        """MD5 des Schlüssels. In diesen Zertifikaten ist er das siebte Feld, ein Punkt mit 65 Bytes."""
        at = field(raw, field(raw, 0)[0])[0]
        for _ in range(6):
            at = field(raw, at)[1]
        bits = field(raw, field(raw, field(raw, at)[0])[1])
        return hashlib.md5(raw[bits[0] + 1:bits[1]]).digest()

    other = entry(b"y" * 48)
    for name, entries in {"eigenes": [other, entry(signed_sum(own))], "schluessel": [other, entry(key_sum(own))], "gekuerzt": [entry(signed_sum(own)[:16])], "wurzel": [entry(signed_sum(root))], "server": [entry(signed_sum(server))],
                          "andere": [other], "leer": [entry(b"")], "zu-kurz": [entry(signed_sum(own)[:15])]}.items():
        parts["sperre-" + name] = seal(listing(BLOCKED, by_signed, 5, march, *entries), *for_roots)
    parts["sperre-falscher-zweck"] = seal(listing(BLOCKED, by_signed, 5, march, other), *wrong_purpose)
    (HERE / "listen.bin").write_bytes(b"".join(bytes([len(name)]) + name.encode() + struct.pack("<I", len(part)) + part for name, part in parts.items()))
