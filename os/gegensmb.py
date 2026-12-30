# SPDX-License-Identifier: GPL-2.0-or-later
"""Ein kleiner Dateiserver mit SMB 2.1 bis 3.1.1 für die Tests von `smb`. Rechnet alles selbst, damit ein Fehler in `krypto` oder `smb` auffällt.

Alles liegt nur im Speicher. `Server` ist der Rechner mit seinen Freigaben, `Line` eine Verbindung dazu, ohne Socket: Bytes hinein, Bytes heraus.
`python gegensmb.py FASSUNG [LÜGE]` stellt ihn für `cargo test -p smb` auf 127.0.0.1 und nennt den Port."""
import hashlib, hmac, os, struct, sys, time

from gegenzeit import BOX

USER, PASSWORD = "nutzer", "Käsekuchen 7"
NAME = "NAS"
(NEGOTIATE, SETUP, LOGOFF, TREE, LEAVE, CREATE, CLOSE, FLUSH, READ, WRITE, LOCK, CONTROL, CANCEL, ECHO, LIST, NOTIFY, QUERY, SET) = range(18)
FINE, PENDING, OVERFLOW, NO_MORE, MORE = 0, 0x103, 0x80000005, 0x80000006, 0xC0000016
INVALID, END, DENIED, NOT_FOUND, EXISTS, NO_PATH = 0xC000000D, 0xC0000011, 0xC0000022, 0xC0000034, 0xC0000035, 0xC000003A
SHARING, LOCKED, DELETING, LOGON, NOT_SUPPORTED, IS_FOLDER = 0xC0000043, 0xC0000055, 0xC0000056, 0xC000006D, 0xC00000BB, 0xC00000BA
NO_SHARE, NOT_EMPTY, NO_FOLDER, CLOSED = 0xC00000CC, 0xC0000101, 0xC0000103, 0xC0000128
FOLDER, PLAIN = 0x10, 0x20


# AES mit Tabellen, sonst dauert ein Megabyte eine Minute.
TWICE = [x << 1 ^ (0x11B if x & 0x80 else 0) for x in range(256)]
TABLES = [[int.from_bytes(bytes((row * 2)[4 - turn:8 - turn]), "big") for row in ([TWICE[s], s, s, TWICE[s] ^ s] for s in BOX)] for turn in range(4)]


class Aes:
    def __init__(self, key):
        size, words, number = len(key) // 4, list(struct.unpack(f">{len(key) // 4}I", key)), 1
        swap = lambda word: int.from_bytes(bytes(BOX[byte] for byte in word.to_bytes(4, "big")), "big")
        self.rounds = size + 6
        for i in range(size, 4 * self.rounds + 4):
            word = words[-1]
            if i % size == 0:
                word = swap((word << 8 | word >> 24) & 0xFFFFFFFF) ^ number << 24
                number = TWICE[number]
            elif size > 6 and i % size == 4:
                word = swap(word)
            words.append(words[-size] ^ word)
        self.words = words

    def __call__(self, block):
        w, (t0, t1, t2, t3) = self.words, TABLES
        a, b, c, d = (x ^ y for x, y in zip(struct.unpack(">4I", block), w))
        for i in range(4, 4 * self.rounds, 4):
            a, b, c, d = (t0[a >> 24] ^ t1[b >> 16 & 255] ^ t2[c >> 8 & 255] ^ t3[d & 255] ^ w[i], t0[b >> 24] ^ t1[c >> 16 & 255] ^ t2[d >> 8 & 255] ^ t3[a & 255] ^ w[i + 1],
                          t0[c >> 24] ^ t1[d >> 16 & 255] ^ t2[a >> 8 & 255] ^ t3[b & 255] ^ w[i + 2], t0[d >> 24] ^ t1[a >> 16 & 255] ^ t2[b >> 8 & 255] ^ t3[c & 255] ^ w[i + 3])
        last = lambda p, q, r, s, key: (BOX[p >> 24] << 24 | BOX[q >> 16 & 255] << 16 | BOX[r >> 8 & 255] << 8 | BOX[s & 255]) ^ key
        return struct.pack(">4I", last(a, b, c, d, w[-4]), last(b, c, d, a, w[-3]), last(c, d, a, b, w[-2]), last(d, a, b, c, w[-1]))


number = lambda x: int.from_bytes(x, "big")
xor = lambda a, b: (number(a) ^ number(b)).to_bytes(len(a), "big")
padded = lambda x: x + bytes(-len(x) % 16)


def chain(aes, state, data):
    for at in range(0, len(data), 16):
        state = aes(xor(state, data[at:at + 16]))
    return state


def cmac(key, data):
    aes = Aes(key)
    double = lambda x: (x << 1 ^ (0x87 if x >> 127 else 0)) & (1 << 128) - 1
    mask, cut = double(number(aes(bytes(16)))), max(0, len(data) - 1) // 16 * 16
    end = data[cut:]
    if len(end) < 16:
        end, mask = padded(end + b"\x80"), double(mask)
    return aes(xor(xor(chain(aes, bytes(16), data[:cut]), end), mask.to_bytes(16, "big")))


def stream(aes, data, block):
    keys = b"".join(aes(block(i)) for i in range((len(data) + 15) // 16))
    return xor(data, keys[:len(data)]) if data else b""


def ccm(key, nonce, extra, data, given=None):
    aes, nonce = Aes(key), nonce[:11]
    count = lambda i: b"\x03" + nonce + struct.pack(">I", i)
    text = stream(aes, data, lambda i: count(i + 1))
    plain = data if given is None else text
    start = aes(b"\x7b" + nonce + struct.pack(">I", len(data)))
    tag = xor(chain(aes, chain(aes, start, padded(struct.pack(">H", len(extra)) + extra)), padded(plain)), aes(count(0)))
    return (text, tag) if given is None or tag == given else (None, tag)


def gcm(key, nonce, extra, data, given=None):
    aes, nonce = Aes(key), nonce[:12]
    # Vielfache des Schlüssels für jedes Byte an der ersten Stelle, der Rest geht über das Schieben.
    half = lambda x: x >> 1 ^ (0xE1 << 120 if x & 1 else 0)
    table, bits = [0] * 256, [number(aes(bytes(16)))]
    for _ in range(7):
        bits.append(half(bits[-1]))
    for i in range(256):
        for bit in range(8):
            table[i] ^= bits[bit] if i & 0x80 >> bit else 0
    fold = [0] * 256
    for i in range(256):
        x = i
        for _ in range(8):
            x = half(x)
        fold[i] = x

    def absorb(state, blocks):
        for at in range(0, len(blocks), 16):
            state ^= number(blocks[at:at + 16])
            product = 0
            for byte in state.to_bytes(16, "little"):
                product = product >> 8 ^ fold[product & 255] ^ table[byte]
            state = product
        return state

    count = lambda i: nonce + struct.pack(">I", i)
    text = stream(aes, data, lambda i: count(i + 2))
    state = absorb(absorb(0, padded(extra)), padded(data if given is not None else text))
    tag = xor(absorb(state, struct.pack(">QQ", 8 * len(extra), 8 * len(data))).to_bytes(16, "big"), aes(count(1)))
    return (text, tag) if given is None or tag == given else (None, tag)


def md4(data):
    text = data + b"\x80" + bytes((55 - len(data)) % 64) + struct.pack("<Q", 8 * len(data))
    turn, state = lambda x, n: (x << n | (x & 0xFFFFFFFF) >> 32 - n) & 0xFFFFFFFF, [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476]
    rounds = ((lambda b, c, d: b & c | ~b & d, 0, range(16), (3, 7, 11, 19)), (lambda b, c, d: b & c | b & d | c & d, 0x5A827999, [i // 4 + i % 4 * 4 for i in range(16)], (3, 5, 9, 13)),
              (lambda b, c, d: b ^ c ^ d, 0x6ED9EBA1, [int(f"{i:04b}"[::-1], 2) for i in range(16)], (3, 9, 11, 15)))
    for at in range(0, len(text), 64):
        words, (a, b, c, d) = struct.unpack("<16I", text[at:at + 64]), state
        for mix, more, order, turns in rounds:
            for i, word in enumerate(order):
                a, b, c, d = d, turn(a + mix(b, c, d) + words[word] + more & 0xFFFFFFFF, turns[i % 4]), b, c
        state = [x + y & 0xFFFFFFFF for x, y in zip(state, (a, b, c, d))]
    return struct.pack("<4I", *state)


def rc4(key, data):
    box, j, i, out = list(range(256)), 0, 0, []
    for k in range(256):
        j = (j + box[k] + key[k % len(key)]) % 256
        box[k], box[j] = box[j], box[k]
    j = 0
    for byte in data:
        i = (i + 1) % 256
        j = (j + box[i]) % 256
        box[i], box[j] = box[j], box[i]
        out.append(byte ^ box[(box[i] + box[j]) % 256])
    return bytes(out)


md5 = lambda key, data: hmac.new(key, data, "md5").digest()
derive = lambda key, label, context, size=16: hmac.new(key, b"\0\0\0\1" + label + b"\0" + context + struct.pack(">I", 8 * size), "sha256").digest()[:size]
wide = lambda text: text.encode("utf-16-le")
now = lambda: int(time.time() * 10**7) + 116444736000000000


class Node:
    def __init__(self, name, folder=False, data=b""):
        self.name, self.folder, self.data, self.inside, self.opens = name, folder, bytearray(data), {}, []
        self.times, self.attributes, self.dying = [now()] * 4, FOLDER if folder else PLAIN, False

    def info(self):
        return struct.pack("<6QI", *self.times, len(self.data) + 511 & ~511, len(self.data), self.attributes)

    def child(self, name):
        return self.inside.get(name.lower())

    def add(self, node):
        self.inside[node.name.lower()] = node
        return node


class Open:
    def __init__(self, node, parent, access, share, pipe=False):
        self.node, self.parent, self.access, self.share, self.pipe, self.listed, self.locks, self.answer = node, parent, access, share, pipe, None, [], b""


class Server:
    """`dialect`: höchste Fassung. `lie`: Was er falsch macht, siehe die Tests in `smb`."""

    def __init__(self, dialect=0x311, cipher=2, lie=""):
        self.dialect, self.cipher, self.lie = dialect, cipher, lie
        self.id, self.logons, self.calls = os.urandom(16), [], []
        self.shares = {name.lower(): Node(name, True) for name in ("Daten", "Archiv", "Gäste", "Geheim$")}
        root = self.shares["daten"]
        root.add(Node("Liesmich.txt", data="Hallo vom NAS".encode()))
        music = root.add(Node("Musik", True))
        music.add(Node("Lied.bin", data=bytes(i * i % 251 for i in range(200_000))))
        many = root.add(Node("Viele", True))
        for i in range(700):
            many.add(Node(f"Datei {i:03} mit einem langen Namen, damit nicht alle auf einmal kommen.txt"))


class Line:
    def __init__(self, server):
        self.server, self.rest, self.closed = server, b"", False
        self.sum, self.stage, self.key, self.sign, self.seal, self.session = bytes(64), 0, None, None, None, 0
        self.trees, self.files, self.next, self.used, self.count, self.client = {}, {}, 1, -1, 0, None

    def feed(self, data):
        self.rest, out = self.rest + data, b""
        while not self.closed and len(self.rest) >= 4 and len(self.rest) >= 4 + (size := number(self.rest[:4])):
            message, self.rest = self.rest[4:4 + size], self.rest[4 + size:]
            for answer in self.message(message):
                out += struct.pack(">I", len(answer)) + answer
        return out

    def close(self):
        """Die Leitung ist weg, damit auch alles, was offen war."""
        for open_file in list(self.files.values()):
            self.drop(open_file)
        self.files.clear()

    def message(self, message):
        sealed = message[:4] == b"\xfdSMB"
        if sealed:
            lock, _, key = self.seal
            assert struct.unpack_from("<IHHQ", message, 36) == (len(message) - 52, 0, 1, self.session)
            nonce = message[20:36]
            assert number(nonce[:8][::-1]) == self.count + 1, "Nonce springt"
            self.count += 1
            message, _ = lock(key, nonce, message[20:52], message[52:], message[4:20])
            assert message is not None, "Prüfsumme der Verschlüsselung"
        assert message[:6] == b"\xfeSMB\x40\0"
        charge, _, command, credits, flags, after, serial, _, tree, session = struct.unpack_from("<HIHHIIQIIQ", message, 6)
        assert after == 0 and serial == self.used + 1, f"Nachricht {serial} nach {self.used}"
        self.used += max(charge, 1)
        if self.key and command != SETUP:
            assert sealed == bool(self.seal), "Nicht verschlüsselt"
            if not sealed:
                assert flags & 8 and self.mac(message) == message[48:64], "Unterschrift stimmt nicht"
        body, self.whole = message[64:], message
        self.server.calls.append(command)
        if self.server.lie == "stumm" and self.stage == 9:
            return
        done = self.stage == 9
        if command == NEGOTIATE:
            status, answer = self.negotiate(body)
        elif command == SETUP:
            status, answer = self.setup(body)
        else:
            assert done and session == self.session
            status, answer = self.serve(command, tree, body)
        tree = self.next_tree if command == TREE and status == FINE else tree
        if status not in (FINE, MORE, OVERFLOW):
            answer = struct.pack("<HHIB", 9, 0, 0, 0)
        head = lambda status, flags: b"\xfeSMB" + struct.pack("<HHIHHIIQIIQ16x", 64, charge, status, command, max(charge, credits, 1), flags, 0, serial, 0xFEFF, tree, self.session)
        if command == READ and self.stage == 9:
            yield self.wrap(head(PENDING, 3) + struct.pack("<HHIB", 9, 0, 0, 0), False)  # Dauert noch
        answer = head(status, 1) + answer
        if command in (NEGOTIATE, SETUP) and not (command == SETUP and status == FINE):
            self.sum = hashlib.sha512(self.sum + answer).digest()
        yield self.wrap(answer, command != NEGOTIATE and self.stage == 9, plain=command == SETUP)

    def mac(self, message):
        message = message[:48] + bytes(16) + message[64:]
        return hmac.new(self.key, message, "sha256").digest()[:16] if self.dialect == 0x210 else cmac(self.sign, message)

    def wrap(self, answer, signs, plain=False):
        if self.seal and not plain and self.stage == 9:
            lock, key, _ = self.seal
            nonce = os.urandom(12 if lock is gcm else 11).ljust(16, b"\0")
            head = nonce + struct.pack("<IHHQ", len(answer), 0, 1, self.session)
            text, tag = lock(key, nonce, head, answer)
            if self.server.lie == "verändert":
                text = text[:-1] + bytes([text[-1] ^ 1])
            return b"\xfdSMB" + tag + head + text
        if signs:
            answer = answer[:16] + bytes([answer[16] | 8]) + answer[17:]
            answer = answer[:48] + self.mac(answer) + answer[64:]
            if self.server.lie == "verändert":
                answer = answer[:-1] + bytes([answer[-1] ^ 1])
        return answer

    def negotiate(self, body):
        size, count, security, _, capabilities = struct.unpack_from("<HHHHI", body)
        offers = struct.unpack_from(f"<{count}H", body, 36)
        assert size == 36 and security & 2 and self.stage == 0
        self.client = (capabilities, body[12:28], security, offers)
        fits = [offer for offer in offers if offer <= self.server.dialect]
        if not fits:
            return NOT_SUPPORTED, b""
        self.dialect, self.stage = max(fits), 1
        self.sum = hashlib.sha512(self.sum + self.whole).digest()
        able = 4 | (0x40 if self.dialect in (0x300, 0x302) and self.server.cipher else 0)
        if self.server.lie == "herabgestuft":
            able &= ~0x40  # Als hätte es jemand unterwegs gestrichen
        self.able, contexts, given = able, b"", []
        if self.dialect == 0x311:
            at, count = struct.unpack_from("<IH", body, 28)
            for _ in range(count):
                kind, length = struct.unpack_from("<HH", self.whole, at)
                given.append((kind, self.whole[at + 8:at + 8 + length]))
                at = at + 8 + length + 7 & ~7
            given = dict(given)
            assert given[1][:6] == struct.pack("<HHH", 1, 32, 1) and len(given[1]) == 38
            wanted = struct.unpack_from(f"<{given[2][0]}H", given[2], 2)
            self.cipher = self.server.cipher if self.server.cipher in wanted else 0
            for kind, data in ((1, struct.pack("<HHH", 1, 8, 1) + os.urandom(8)), (2, struct.pack("<HH", 1, self.cipher))):
                contexts += bytes(-len(contexts) % 8) + struct.pack("<HHI", kind, len(data), 0) + data
        else:
            self.cipher = 1 if able & 0x40 else 0
        answer = struct.pack("<HHHH16sIIIIQQHHI", 65, 3, self.dialect, 2 if contexts else 0, self.server.id, able, 1 << 17, 1 << 17, 1 << 17, now(), 0, 128, 0, 128 if contexts else 0)
        return FINE, answer + contexts

    def setup(self, body):
        at, size = struct.unpack_from("<HH", body, 12)
        token = self.whole[at:at + size]
        token = token[token.index(b"NTLMSSP\0"):]
        self.sum = hashlib.sha512(self.sum + self.whole).digest()
        wrap = lambda kind, data: bytes([kind]) + (bytes([len(data)]) if len(data) < 128 else b"\x82" + struct.pack(">H", len(data))) + data
        if self.stage == 1:
            assert token[8] == 1
            self.session, self.stage, self.first, self.challenge = number(os.urandom(6)), 2, token, os.urandom(8)
            name = wide(NAME)
            self.info = b"".join(struct.pack("<HH", kind, len(data)) + data for kind, data in ((2, name), (1, name), (3, wide("nas.test")), (7, struct.pack("<Q", now())), (0, b"")))
            flags = struct.unpack_from("<I", token, 12)[0]
            self.question = b"NTLMSSP\0" + struct.pack("<IHHII8s8xHHI8x", 2, len(name), len(name), 56, flags, self.challenge, len(self.info), len(self.info), 56 + len(name)) + name + self.info
            answer = wrap(0xA1, wrap(0x30, wrap(0xA0, b"\x0a\x01\x01") + wrap(0xA1, bytes.fromhex("060a2b06010401823702020a")) + wrap(0xA2, wrap(4, self.question))))
            return MORE, struct.pack("<HHHH", 9, 0, 72, len(answer)) + answer
        assert self.stage == 2 and token[8] == 3
        field = lambda at: token[struct.unpack_from("<I", token, at + 4)[0]:][:struct.unpack_from("<H", token, at)[0]]
        user, domain, response = field(36).decode("utf-16-le"), field(28), field(20)
        self.server.logons.append(user)
        own = md5(md4(wide(PASSWORD)), wide(user.upper()) + domain)
        if user.lower() != USER or md5(own, self.challenge + response[16:]) != response[:16]:
            self.stage = 1
            return LOGON, b""
        assert self.info[:-4] in response and wide("cifs/") in response, "Angaben zum Ziel fehlen"
        self.key = rc4(md5(own, response[:16]), field(52))
        assert md5(self.key, self.first + self.question + token[:72] + bytes(16) + token[88:]) == token[72:88], "Prüfsumme der Anmeldung"
        if self.server.lie == "falscher Schlüssel":
            self.key = bytes(16)
        self.stage = 9
        size = 32 if self.cipher > 2 else 16
        if self.dialect == 0x311:
            self.sign = derive(self.key, b"SMBSigningKey\0", self.sum)
            keys = derive(self.key, b"SMBS2CCipherKey\0", self.sum, size), derive(self.key, b"SMBC2SCipherKey\0", self.sum, size)
        else:
            self.sign = derive(self.key, b"SMB2AESCMAC\0", b"SmbSign\0")
            keys = derive(self.key, b"SMB2AESCCM\0", b"ServerOut\0"), derive(self.key, b"SMB2AESCCM\0", b"ServerIn \0")
        if self.cipher:
            self.seal = (gcm if self.cipher in (2, 4) else ccm, *keys)
        return FINE, struct.pack("<HHHH", 9, 1 if self.server.lie == "gast" else 0, 72, 0)

    def serve(self, command, tree, body):
        if command == TREE:
            at, size = struct.unpack_from("<HH", body, 4)
            _, _, host, share = self.whole[at:at + size].decode("utf-16-le").split("\\")
            root = None if share.upper() == "IPC$" else self.server.shares.get(share.lower())
            if share.upper() != "IPC$" and not root:
                return NO_SHARE, b""
            self.next_tree = self.next = self.next + 1
            self.trees[self.next_tree] = root
            return FINE, struct.pack("<HBBIII", 16, 1 if root else 2, 0, 0, 0, 0x1200A9 if root and root.name == "Gäste" else 0x1F01FF)  # Bei „Gäste“ nur lesen
        if command == LOGOFF:
            self.close()
            return FINE, struct.pack("<HH", 4, 0)
        if tree not in self.trees:
            return 0xC00000C9, b""  # STATUS_NETWORK_NAME_DELETED
        if command == LEAVE:
            del self.trees[tree]
            return FINE, struct.pack("<HH", 4, 0)
        if command == CREATE:
            return self.create(self.trees[tree], body)
        places = {CLOSE: 8, FLUSH: 8, READ: 16, WRITE: 16, LOCK: 8, CONTROL: 8, LIST: 8, QUERY: 24, SET: 16}
        file = body[places[command]:][:16]
        if command == CONTROL and struct.unpack_from("<I", body, 4)[0] == 0x140204:
            return self.confirm(body)
        if file not in self.files:
            return CLOSED, b""
        return {CLOSE: self.shut, FLUSH: self.flush, READ: self.read, WRITE: self.write, LOCK: self.lock, CONTROL: self.call, LIST: self.list, QUERY: self.query, SET: self.set}[command](
            self.files[file], body, file)

    def confirm(self, body):
        """Was beim Aushandeln galt, diesmal unterschrieben"""
        if self.dialect == 0x210:
            return CLOSED, b""
        at, size = struct.unpack_from("<II", body, 24)
        capabilities, client, security, offers = self.client
        assert self.whole[at:at + size] == struct.pack("<I16sHH", capabilities, client, security, len(offers)) + struct.pack(f"<{len(offers)}H", *offers)
        able = self.able | (0x40 if self.server.lie == "herabgestuft" else 0)
        return FINE, self.controlled(body, struct.pack("<I16sHH", able, self.server.id, 3, self.dialect))

    def controlled(self, body, data):
        return struct.pack("<HHI16sIIIIII", 49, 0, struct.unpack_from("<I", body, 4)[0], body[8:24], 112, 0, 112, len(data), 0, 0) + data

    def create(self, root, body):
        access, attributes, share, disposition, options, at, size = struct.unpack_from("<IIIIIHH", body, 24)
        path = self.whole[at:at + size].decode("utf-16-le")
        file, action = os.urandom(16), 1
        if root is None:
            if path != "srvsvc":
                return NOT_FOUND, b""
            self.files[file] = Open(Node(path), None, access, share, True)
        else:
            assert not path.startswith("\\") and "/" not in path
            parts, parent, node = path.split("\\") if path else [], None, root
            for i, part in enumerate(parts):
                if node is None or not node.folder:
                    return NO_PATH, b""
                parent, node = node, node.child(part)
            if node and node.dying:
                return DELETING, b""
            if node and disposition == 2:
                return EXISTS, b""
            if not node and disposition in (1, 4):
                return NOT_FOUND, b""
            if node and options & 1 and not node.folder:
                return NO_FOLDER, b""
            if node and options & 0x40 and node.folder:
                return IS_FOLDER, b""
            wants = lambda access: (1 if access & 0x90000021 else 0) | (2 if access & 6 or access & 0x50000000 else 0) | (4 if access & 0x10000 else 0)
            if node and any(wants(access) & ~other.share or wants(other.access) & ~share for other in node.opens if wants(access) and wants(other.access)):
                return SHARING, b""
            if not node:
                node, action = parent.add(Node(parts[-1], bool(options & 1))), 2
                node.attributes |= attributes & 7
            elif disposition in (0, 4, 5):
                node.data, action = bytearray(), 3
            opened = Open(node, parent, access, share)
            opened.dies = bool(options & 0x1000)
            node.opens.append(opened)
            self.files[file] = opened
        return FINE, struct.pack("<HBBI", 89, 0, 0, action) + self.files[file].node.info() + struct.pack("<I16sII", 0, file, 0, 0)

    def drop(self, opened):
        node = opened.node
        if opened.pipe:
            return
        node.opens.remove(opened)
        node.dying |= getattr(opened, "dies", False)
        if node.dying and not node.opens and not node.inside and opened.parent:
            opened.parent.inside.pop(node.name.lower(), None)

    def shut(self, opened, body, file):
        self.drop(self.files.pop(file))
        return FINE, struct.pack("<HHI", 60, 0, 0) + bytes(52)

    def flush(self, opened, body, file):
        return FINE, struct.pack("<HH", 4, 0)

    def read(self, opened, body, file):
        length, offset = struct.unpack_from("<IQ", body, 4)
        if opened.pipe:
            data, opened.answer = opened.answer[:length], opened.answer[length:]
        else:
            if not opened.access & 0x90000001:
                return DENIED, b""
            if any(other is not opened and alone and start < offset + length and offset < end for other in opened.node.opens for start, end, alone in other.locks):
                return 0xC0000054, b""
            data = opened.node.data[offset:offset + length]
        if not data:
            return END, b""
        return FINE, struct.pack("<HBBIII", 17, 80, 0, len(data), 0, 0) + data

    def write(self, opened, body, file):
        at, length, offset = struct.unpack_from("<HIQ", body, 2)
        if not opened.access & 0x50000006:
            return DENIED, b""
        node, data = opened.node, self.whole[at:at + length]
        assert len(data) == length <= 1 << 17
        if len(node.data) < offset:
            node.data += bytes(offset - len(node.data))
        node.data[offset:offset + length] = data
        node.times[2] = node.times[3] = now()
        return FINE, struct.pack("<HHIIHH", 17, 0, length, 0, 0, 0)

    def lock(self, opened, body, file):
        start, length, flags = struct.unpack_from("<QQI", body, 24)
        part = (start, start + length)
        if flags & 4:
            for held in opened.locks:
                if held[:2] == part:
                    opened.locks.remove(held)
                    return FINE, struct.pack("<HH", 4, 0)
            return 0xC000007E, b""
        if any(held[0] < part[1] and part[0] < held[1] and (held[2] or flags & 2) for other in opened.node.opens for held in other.locks):
            return LOCKED, b""
        opened.locks.append((*part, bool(flags & 2)))
        return FINE, struct.pack("<HH", 4, 0)

    def list(self, opened, body, file):
        length = struct.unpack_from("<I", body, 28)[0]
        node = opened.node
        if not node.folder:
            return INVALID, b""
        if opened.listed is None or body[3] & 1:
            opened.listed = [(".", node), ("..", node)] + [(child.name, child) for child in node.inside.values()]
            if self.server.lie == "böser Name":
                opened.listed.append(("..\\..\\böse", node))
        if not opened.listed:
            return NO_MORE, b""
        data, last = b"", None
        while opened.listed:
            name, child = opened.listed[0]
            entry = struct.pack("<II", 0, 0) + struct.pack("<6QII", *child.times, len(child.data), len(child.data) + 511 & ~511, child.attributes, 2 * len(name)) + wide(name)
            at = len(data) + 7 & ~7
            if at + len(entry) > length:
                break
            if last is not None:
                data = data[:last] + struct.pack("<I", at - last) + data[last + 4:]
            data, last = data.ljust(at, b"\0") + entry, at
            opened.listed.pop(0)
        return FINE, struct.pack("<HHI", 9, 72, len(data)) + data

    def query(self, opened, body, file):
        key, length = tuple(body[2:4]), struct.unpack_from("<I", body, 4)[0]
        label = wide("Platte im Keller")
        answers = {(1, 34): lambda: opened.node.info() + bytes(4), (2, 3): lambda: struct.pack("<QQII", 1 << 20, 1 << 18, 8, 512), (2, 1): lambda: struct.pack("<QII2x", 0, 0x1234ABCD, len(label)) + label}
        if key not in answers:
            return NOT_SUPPORTED, b""
        data = answers[key]()
        status, data = (FINE if len(data) <= length else OVERFLOW), data[:length]
        return status, struct.pack("<HHI", 9, 72, len(data)) + data

    def set(self, opened, body, file):
        kind, class_, size, at = struct.unpack_from("<BBIH", body, 2)
        data, node = self.whole[at:at + size], opened.node
        if class_ == 4:
            *times, attributes, _ = struct.unpack("<4QII", data)
            node.times = [new or old for new, old in zip(times, node.times)]
            node.attributes = attributes | (FOLDER if node.folder else 0) if attributes else node.attributes
        elif class_ == 10:
            if not opened.access & 0x10000:
                return DENIED, b""
            replace, length = data[0], struct.unpack_from("<I", data, 16)[0]
            path = data[20:20 + length].decode("utf-16-le")
            *folders, name = path.split("\\")
            parent = next(root for root in self.trees.values() if root and self.holds(root, node))
            for part in folders:
                parent = parent.child(part) if parent else None
            if not parent:
                return NO_PATH, b""
            there = parent.child(name)
            if there and there is not node and (not replace or there.folder):
                return EXISTS if not replace else DENIED, b""
            opened.parent.inside.pop(node.name.lower())
            node.name, opened.parent = name, parent
            parent.add(node)
        elif class_ == 13:
            if not opened.access & 0x10000:
                return DENIED, b""
            if data[0] and node.inside:
                return NOT_EMPTY, b""
            node.dying = bool(data[0])
        elif class_ == 20:
            size = struct.unpack("<Q", data)[0]
            node.data = node.data[:size] + bytes(max(0, size - len(node.data)))
        else:
            return NOT_SUPPORTED, b""
        return FINE, struct.pack("<H", 2)

    def holds(self, folder, node):
        return folder is node or any(self.holds(child, node) for child in folder.inside.values())

    def call(self, opened, body, file):
        """Die Pipe `srvsvc`: anmelden, dann eine Liste der Freigaben. Sie kommt absichtlich in kleinen Stücken."""
        code, at, size, most = (struct.unpack_from("<I", body, 4)[0], *struct.unpack_from("<II", body, 24), struct.unpack_from("<I", body, 44)[0])
        asked = self.whole[at:at + size]
        assert opened.pipe and code == 0x11C017 and struct.unpack_from("<H", asked, 8)[0] == size
        packet = lambda kind, flags, data: struct.pack("<BBBBIHHI", 5, 0, kind, flags, 0x10, 16 + len(data), 0, struct.unpack_from("<I", asked, 12)[0]) + data
        if asked[2] == 11:
            answer = packet(12, 3, struct.pack("<HHI", 4280, 4280, 1) + struct.pack("<H13s", 13, b"\\PIPE\\srvsvc\0") + b"\0" + struct.pack("<HHHH", 1, 0, 0, 0) + asked[-20:])
        else:
            assert asked[2] == 0 and struct.unpack_from("<H", asked, 22)[0] == 15
            shares = [(root.name, 0, "Fotos und mehr" if root.name == "Daten" else "") for root in self.server.shares.values()] + [("IPC$", 0x80000003, "")]
            text = lambda value: struct.pack("<III", len(value) + 1, 0, len(value) + 1) + (wide(value + "\0") + b"\0\0")[:(len(value) + 2) // 2 * 4]
            data = struct.pack("<IIIIII", 1, 1, 0x20000, len(shares), 0x20004, len(shares)) + b"".join(struct.pack("<III", 1, kind, 1) for _, kind, _ in shares)
            data += b"".join(text(name) + text(about) for name, _, about in shares) + struct.pack("<III", len(shares), 0, 0)
            pieces = [data[i:i + 100] for i in range(0, len(data), 100)]
            answer = b"".join(packet(2, (1 if i == 0 else 0) | (2 if i == len(pieces) - 1 else 0), struct.pack("<IHBB", len(data), 0, 0, 0) + piece) for i, piece in enumerate(pieces))
            most = 150
        opened.answer = answer[most:]
        return OVERFLOW if opened.answer else FINE, self.controlled(body, answer[:most])


def main():
    import socket
    server = Server(int(sys.argv[1], 16), int(sys.argv[2]), " ".join(sys.argv[3:]))
    with socket.create_server(("127.0.0.1", 0)) as door:
        print(door.getsockname()[1], flush=True)
        # Er nimmt eine Verbindung nach der anderen an, bis der Test ihn beendet.
        while True:
            link, _ = door.accept()
            line = Line(server)
            with link:
                while data := link.recv(1 << 20):
                    link.sendall(line.feed(data))
            line.close()


if __name__ == "__main__":
    main()
