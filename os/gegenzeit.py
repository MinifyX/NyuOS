# SPDX-License-Identifier: GPL-2.0-or-later
"""Ein Zeitserver mit Unterschrift (NTS, RFC 8915) für gegennetz.py. Rechnet alles selbst, damit ein Fehler in `krypto` oder `nts` auffällt.

Die Geheimnisse der TLS-Verbindung verrät Python nur über die Protokolldatei für Mitschnitte. Für die Tests reicht das."""
import hashlib, hmac, os, pathlib, ssl, struct, tempfile

PORT = 4460


def substitution():
    """Die S-Box: Kehrwert im Körper mit 256 Elementen, danach die Bits gemischt"""
    box, p, q = [0] * 256, 1, 1
    while True:
        p ^= (p << 1 ^ (0x1B if p & 0x80 else 0)) & 0xFF
        for shift in (1, 2, 4):
            q ^= q << shift & 0xFF
        q ^= 0x09 if q & 0x80 else 0
        box[p] = q ^ (q << 1 | q >> 7) & 0xFF ^ (q << 2 | q >> 6) & 0xFF ^ (q << 3 | q >> 5) & 0xFF ^ (q << 4 | q >> 4) & 0xFF ^ 0x63
        if p == 1:
            box[0] = 0x63
            return box


BOX = substitution()


def aes(key, block):
    """Ein Block mit AES-128"""
    twice = lambda x: x << 1 ^ (0x11B if x & 0x80 else 0)
    words, round_number = [list(key[i:i + 4]) for i in range(0, 16, 4)], 1
    for i in range(4, 44):
        word = words[-1]
        if i % 4 == 0:
            word = [BOX[x] for x in word[1:] + word[:1]]
            word[0] ^= round_number
            round_number = twice(round_number)
        words.append([a ^ b for a, b in zip(words[-4], word)])
    state = [a ^ b for a, b in zip(block, sum(words[:4], []))]
    for number in range(1, 11):
        state = [BOX[state[(i + 4 * (i % 4)) % 16]] for i in range(16)]
        if number < 10:
            for at in range(0, 16, 4):
                a = state[at:at + 4]
                state[at:at + 4] = [twice(a[i]) ^ twice(a[(i + 1) % 4]) ^ a[(i + 1) % 4] ^ a[(i + 2) % 4] ^ a[(i + 3) % 4] for i in range(4)]
        state = [a ^ b for a, b in zip(state, sum(words[4 * number:4 * number + 4], []))]
    return bytes(state)


def siv(key, parts, text, given=None):
    """AES-SIV (RFC 5297): Prüfsumme und Text, mit `given` wird entschlüsselt."""
    double = lambda x: (x << 1 ^ (0x87 if x >> 127 else 0)) & (1 << 128) - 1
    number, xor = lambda x: int.from_bytes(x, "big"), lambda a, b: bytes(x ^ y for x, y in zip(a, b))
    pad = lambda x: (x + b"\x80").ljust(16, b"\0")
    last = double(number(aes(key[:16], bytes(16))))

    def cmac(data):
        cut = max(0, len(data) - 1) // 16 * 16
        end = data[cut:]
        end = number(end) ^ last if len(end) == 16 else number(pad(end)) ^ double(last)
        state = bytes(16)
        for block in [data[i:i + 16] for i in range(0, cut, 16)] + [end.to_bytes(16, "big")]:
            state = aes(key[:16], xor(state, block))
        return state

    def cipher(tag, data):
        start = number(tag) & ~(1 << 31 | 1 << 63)
        return xor(data, b"".join(aes(key[16:], (start + i).to_bytes(16, "big")) for i in range(len(data) // 16 + 1)))

    plain = cipher(given, text) if given else text
    state = number(cmac(bytes(16)))
    for part in parts:
        state = double(state) ^ number(cmac(part))
    if len(plain) >= 16:
        tag = cmac(plain[:-16] + xor(plain[-16:], state.to_bytes(16, "big")))
    else:
        tag = cmac((double(state) ^ number(pad(plain))).to_bytes(16, "big"))
    if given:
        return plain if tag == given else None
    return tag, cipher(tag, plain)


assert siv(bytes.fromhex("fffefdfcfbfaf9f8f7f6f5f4f3f2f1f0f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff"), [bytes(range(0x10, 0x28))],
           bytes.fromhex("112233445566778899aabbccddee"))[0].hex() == "85632d07c6e8f37f950acd320a2ecc93"


def exported(secret, algorithm, context):
    """RFC 8446, 7.5"""
    digest = lambda data: hashlib.new(algorithm, data).digest()

    def expand(secret, label, context, length):
        info = struct.pack(">HB", length, 6 + len(label)) + b"tls13 " + label + bytes([len(context)]) + context
        out = block = b""
        while len(out) < length:
            block = hmac.digest(secret, block + info + bytes([len(out) // len(digest(b"")) + 1]), algorithm)
            out += block
        return out[:length]
    return expand(expand(secret, b"EXPORTER-network-time-security", digest(b""), len(digest(b""))), b"exporter", digest(context), 32)


class Clock:
    """Gibt Marken aus, jede gilt einmal, und unterschreibt Antworten."""

    def __init__(self, wrong, certificate):
        self.wrong, self.certificate, self.cookies = wrong, certificate, {}

    def cookie(self, keys):
        cookie = os.urandom(100)
        self.cookies[cookie] = keys
        return cookie

    def fields(self, data):
        at = 0
        while at < len(data):
            kind, length = struct.unpack_from(">HH", data, at)
            yield at, kind, data[at + 4:at + length]
            at += length

    def answer(self, question, plain):
        """`plain` ist die Antwort ohne Unterschrift. Liefert, was hinausgeht, oder nichts."""
        fields = list(self.fields(question[48:]))
        if [kind for _, kind, _ in fields[:2]] != [0x104, 0x204] or fields[-1][1] != 0x404 or any(kind != 0x304 for _, kind, _ in fields[2:-1]):
            return self.wrong.append(f"Felder in der Frage nach der Zeit: {[hex(kind) for _, kind, _ in fields]}")
        (_, _, unique), (_, _, cookie), (at, _, seal) = fields[0], fields[1], fields[-1]
        keys = self.cookies.pop(cookie, None)
        if len(unique) != 32 or not keys or any(len(place) != len(cookie) for _, _, place in fields[2:-1]):
            return self.wrong.append("Marke in der Frage nach der Zeit unbekannt oder doppelt benutzt")
        if seal[:4] != b"\0\x10\0\x10" or siv(keys[0], [question[:48 + at], seal[4:20]], b"", seal[20:36]) is None:
            return self.wrong.append("Die Unterschrift unter der Frage nach der Zeit stimmt nicht")
        field = lambda kind, body: struct.pack(">HH", kind, 4 + len(body)) + body
        inside = b"".join(field(0x204, self.cookie(keys)) for _ in fields[1:-1])
        head, nonce = plain + field(0x104, unique), os.urandom(16)
        tag, inside = siv(keys[1], [head, nonce], inside)
        return head + field(0x404, struct.pack(">HH", 16, 16 + len(inside)) + nonce + tag + inside)


class Keys:
    """Gibt über TLS die Schlüssel heraus: Bytes hinein, Bytes heraus wie `gegennetz.Web`"""

    def __init__(self, clock):
        self.clock, self.asked, self.ended = clock, b"", False
        # Bricht der Client vorher ab, hält OpenSSL die Datei noch offen, dann räumt sie das System weg.
        self.folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.log = pathlib.Path(self.folder.name) / "geheim"
        context = self.context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.minimum_version = ssl.TLSVersion.TLSv1_3
        context.keylog_filename = str(self.log)
        context.load_cert_chain(pathlib.Path(__file__).parent / "tls/pruef" / clock.certificate)
        context.set_alpn_protocols(["ntske/1"])
        self.input, self.output = ssl.MemoryBIO(), ssl.MemoryBIO()
        self.tls = context.wrap_bio(self.input, self.output, server_side=True)

    def feed(self, data):
        self.input.write(data)
        try:
            self.tls.do_handshake()
            while part := self.tls.read(1 << 16):
                self.asked += part
                if self.asked == bytes.fromhex("80010002000080040002000f80000000"):
                    self.tls.write(self.answer())
                elif len(self.asked) >= 16:
                    self.clock.wrong.append(f"Bitte um Schlüssel: {self.asked.hex()}")
        except ssl.SSLWantReadError:
            pass
        except ssl.SSLError:
            self.ended = True
        return self.output.read()

    def answer(self):
        if self.tls.selected_alpn_protocol() != "ntske/1":
            self.clock.wrong.append("Bitte um Schlüssel ohne ntske/1")
        secret = next(bytes.fromhex(line.split()[2]) for line in self.log.read_text().splitlines() if line.startswith("EXPORTER_SECRET"))
        self.context.keylog_filename = None
        self.folder.cleanup()
        keys = [exported(secret, self.tls.cipher()[0].rsplit("_", 1)[1].lower(), bytes([0, 0, 0, 15, way])) for way in (0, 1)]
        record = lambda kind, body: struct.pack(">HH", kind, len(body)) + body
        return (record(0x8001, b"\0\0") + record(0x8004, b"\0\x0f") + b"".join(record(5, self.clock.cookie(keys)) for _ in range(8)) + record(0x8000, b""))
