# SPDX-License-Identifier: GPL-2.0-or-later
"""Kleines Netz für die Tests. Es hängt über 127.0.0.1 an der VM, nichts davon verlässt diesen Rechner.

Darin stehen ein Router mit DHCP und Nameserver (192.0.2.1) und dahinter ein Server (192.0.2.200): Port 7 schickt alles zurück,
Port 9 lehnt ab, 80 und 443 sind ein Webserver, 444 einer, der nur TLS 1.0 kann. Beide haben auch Adressen für IPv6. Daneben stehen drei Zeitserver, der erste kann seine Antworten unterschreiben, siehe gegenzeit.py. Auf das Wort "angriff" an UDP-Port 5000 versucht er, von außen in die VM zu kommen. Was die VM selbst schickt,
wird streng geprüft, Auffälliges steht danach in `wrong`."""
import gzip, hashlib, pathlib, random, socket, ssl, struct, threading, time, zlib

import gegensmb
import gegenzeit

ROUTER, VM, SERVER = "192.0.2.1", "192.0.2.50", "192.0.2.200"
# Zeitserver. Der zweite lügt um ein Jahr, einen vierten gibt es nicht. Alle anderen gehen absichtlich weit vor.
# Bei IPv6 sucht sich die VM ihre Adresse selbst, der Router sagt nur das Netz an.
LINK6, NET6, ROUTER6, SERVER6 = "fe80::1", "2001:db8:1::", "2001:db8:1::1", "2001:db8:2::200"
EVERYONE, REPORTS, EVERYONE_MAC = "ff02::1", "ff02::16", bytes.fromhex("333300000001")
CLOCKS = {"ptbtime1.ptb.de": "192.0.2.201", "ptbtime2.ptb.de": "192.0.2.202", "ptbtime3.ptb.de": "192.0.2.203"}
# So weit gehen sie vor, und wie sich der erste ausweist. Mit der zweiten Karte unterschreibt keiner. Mit der dritten gilt sein Zertifikat erst ab
# 2040, nach der Uhr der VM also noch nicht. 2036 läuft dazwischen die Zählung von NTP über.
KINDS = {"e1000e": (100 * 86400, None), "igb": (15 * 365 * 86400, "zeit-2040.pem")}
USUAL = (100 * 86400, "zeit.pem")
NOBODY = "192.0.2.9"  # Unter dieser Adresse antwortet niemand.
SHARES = {"nas.test": SERVER, "stumm.test": NOBODY}  # Der Dateiserver und einer, der aus ist
NAME = "heim.test"  # So nennt der Router sein Netz.
# Jemand, der sich dazwischendrängt, und ein eigener Nameserver wie ein Pi-hole
EVIL, EVIL_MAC, OWN_NAMES = "192.0.2.66", bytes.fromhex("020000000066"), "10.0.0.53"
MASK = "255.255.255.128"  # Der Server liegt außerhalb, der Weg dorthin führt über den Router.
MAC, ALL = bytes.fromhex("020000000001"), b"\xff" * 6
FIN, SYN, RST, PSH, ACK = 1, 2, 4, 8, 16
ICMP6, IPV6 = 58, 0x86DD
SEGMENT = 1400
SEGMENT6 = 1220  # So viel passt überall durch, mehr darf die VM über IPv6 nicht auf einmal schicken.


def ip(text):
    return socket.inet_pton(socket.AF_INET6 if ":" in text else socket.AF_INET, text)


def name(address):
    return socket.inet_ntop(socket.AF_INET6 if len(address) == 16 else socket.AF_INET, address)


def pseudo(source, target, protocol, length):
    """Diesen Kopf gibt es nur in der Prüfsumme."""
    return source + target + (struct.pack(">BBH", 0, protocol, length) if len(source) == 4 else struct.pack(">II", length, protocol))


def checksum(data):
    data += b"\0" * (len(data) % 2)
    total = sum(struct.unpack(f">{len(data) // 2}H", data))
    while total >> 16:
        total = (total & 0xFFFF) + (total >> 16)
    return ~total & 0xFFFF


def pieces(name):
    """Zertifikate, Sperrlisten, Auskünfte und Programme aus zert/pruef/widerruf.py oder Vertrauenslisten aus listen.py"""
    rest, all = (pathlib.Path(__file__).parent / f"zert/pruef/{name}.bin").read_bytes(), {}
    while rest:
        end = 1 + rest[0]
        size = struct.unpack_from("<I", rest, end)[0]
        all[rest[1:end].decode()] = rest[end + 4:end + 4 + size]
        rest = rest[end + 4 + size:]
    return all


# Bei diesen Webservern ist etwas über zurückgezogene Zertifikate zu erfahren, oder eben nicht.
REVOKED = ("gut", "gesperrt", "fehlt", "ohne", "gefragt-gut", "gefragt-gesperrt", "unter-tot")
HOSTS = ("ctldl.windowsupdate.com", "example.com", "server.test", "www.example.test", "falsch.test", *(f"{name}.test" for name in REVOKED))
PIECES, TRUST = pieces("widerruf"), pieces("listen")
LISTS = {b"/mitte.crl": "mitte.crl", b"/wurzel.crl": "wurzel.crl", b"/gefragt-gut.ocsp": "gefragt-gut.ocsp", b"/gefragt-gesperrt.ocsp": "gefragt-gesperrt.ocsp"}



def cabinet(data):
    """Ein Archiv mit einer Datei, gepackt wie die Listen von Microsoft"""
    packer = zlib.compressobj(9, zlib.DEFLATED, -15)
    packed = b"CK" + packer.compress(data) + packer.flush()
    file = struct.pack("<IIHHHH", len(data), 0, 0, 0, 0, 32) + b"liste.stl\0"
    start = 44 + len(file)
    return (struct.pack("<4sIIIIIBBHHHHH", b"MSCF", 0, start + 8 + len(packed), 0, 44, 0, 3, 1, 1, 1, 0, 0, 0) + struct.pack("<IHH", start, 1, 1)
            + file + struct.pack("<IHH", 0, len(packed), len(data)) + packed)


# Was es der Reihe nach gibt: erst Listen von jemand anderem, dann gute, danach nur noch ältere
TRUSTED = b"/msdownload/update/v3/static/trustedr/en/"
RENEWED = {b"authrootstl.cab": ["von-fremdem", "neuer", "liste-frei"], b"disallowedcertstl.cab": ["sperre-falscher-zweck", "sperre-eigenes", "sperre-andere"]}


class Web:
    """Webserver ohne Socket: Bytes hinein, Bytes heraus"""

    def __init__(self, port, renewed):
        """`renewed`: was von `RENEWED` noch aussteht"""
        self.renewed = renewed
        self.asked, self.ended, self.tls = b"", False, None
        if port != 80:
            context = self.context("server")
            if port == 444:
                context.set_ciphers("ALL:@SECLEVEL=0")
                context.minimum_version = context.maximum_version = ssl.TLSVersion.TLSv1
            else:
                context.sni_callback = self.choose
            self.input, self.output = ssl.MemoryBIO(), ssl.MemoryBIO()
            self.tls = context.wrap_bio(self.input, self.output, server_side=True)

    def context(self, name):
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(pathlib.Path(__file__).parent / f"tls/pruef/{name}.pem")
        context.set_alpn_protocols(["http/1.1"])
        return context

    def choose(self, line, host, _):
        name = (host or "").removesuffix(".test")
        if name in REVOKED:
            line.context = self.context(f"widerruf-{name}")

    def feed(self, data):
        if not self.tls:
            return self.answer(data)
        self.input.write(data)
        try:
            self.tls.do_handshake()
            while plain := self.tls.read(1 << 16):
                if out := self.answer(plain):
                    self.tls.write(out)
        except ssl.SSLWantReadError:
            pass
        except ssl.SSLError:
            self.ended = True  # Die VM hat aufgelegt oder will nicht.
        return self.output.read()

    def answer(self, data):
        self.asked += data
        out = b""
        while (end := self.asked.find(b"\r\n\r\n")) >= 0:
            head = self.asked[:end + 4]
            length = next((int(line.split(b":")[1]) for line in head.lower().split(b"\r\n") if line.startswith(b"content-length:")), 0)
            if len(self.asked) < len(head) + length:
                break
            whole, self.asked = self.asked[:len(head) + length], self.asked[len(head) + length:]
            path = head.split(b" ")[1]
            kind = {b"/um": b"302 Weiter", b"/fehlt": b"404 Fehlt"}.get(path, b"200 OK")
            extra, body = b"", whole
            if path == b"/um":
                extra = b"Location: https://www.example.test/stueck\r\nSet-Cookie: weg=1; Path=/\r\n"
            elif path == b"/gross":
                body = bytes(at % 251 for at in range(300_000))
            elif path.startswith(TRUSTED):
                name = path[len(TRUSTED):]
                if name in self.renewed:
                    left = self.renewed[name]
                    body = cabinet(TRUST[left.pop(0) if len(left) > 1 else left[0]])
                elif name == hashlib.sha1(TRUST["wurzel"]).hexdigest().encode() + b".crt":
                    body = TRUST["wurzel"]
                else:
                    kind = b"404 Fehlt"
            elif path in LISTS:
                body = PIECES[LISTS[path]]
                question = PIECES.get(LISTS[path].replace(".ocsp", ".frage"), b"") if path.endswith(b".ocsp") else b""
                if whole[len(head):] != question or head.startswith(b"POST") != bool(question):
                    kind = b"400 Falsch gefragt"
            elif path == b"/lahm":
                continue  # Darauf kommt nie etwas.
            if path == b"/stueck":
                packed = gzip.compress(whole)
                parts = b"".join(b"%x\r\n%s\r\n" % (len(part), part) for part in (packed[at:at + 50] for at in range(0, len(packed), 50)))
                out += b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nTransfer-Encoding: chunked\r\n\r\n" + parts + b"0\r\n\r\n"
            else:
                out += b"HTTP/1.1 " + kind + b"\r\n" + extra + b"Content-Length: %d\r\n\r\n" % len(body) + (b"" if head.startswith(b"HEAD") else body)
        return out


class Files:
    """Eine Verbindung zum Dateiserver"""

    def __init__(self, server, wrong):
        self.line, self.wrong, self.ended = gegensmb.Line(server), wrong, False

    def feed(self, data):
        try:
            return self.line.feed(data)
        except Exception as error:  # Was die VM falsch macht, soll im Ergebnis stehen und nicht diesen Thread beenden.
            self.wrong.append(f"SMB: {error!r}")
            self.ended = True
            return b""


class Stream:
    """Eine Verbindung zum Server"""

    def __init__(self, start, segment):
        self.segment = segment
        self.next, self.window = start + 1 & 0xFFFFFFFF, 1000
        self.first = random.getrandbits(32)  # Nummer des ersten Bytes in `out`
        self.sent, self.out, self.ended, self.time = 0, b"", False, 0.0
        self.web = None


class Net:
    def __init__(self, port, lossy=False, card="virtio-net-pci,disable-legacy=on"):
        """`port`: dort hört die VM zu."""
        self.wire = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.wire.bind(("127.0.0.1", 0))
        self.wire.settimeout(0.02)
        self.port, self.lossy, self.card = port, lossy, card
        self.wrong, self.seen, self.guest, self.streams = [], [], None, {}
        self.leased, self.began = [], time.time()
        self.names = set()  # Danach hat jemand gefragt.
        self.ahead, certificate = KINDS.get(card.split(",")[0], USUAL)
        self.secured = certificate and gegenzeit.Clock(self.wrong, certificate)
        self.silent = 0  # So oft wurde nach dem Router gefragt, den es nicht gibt.
        self.guest6, self.found = None, False  # Adresse der VM, und ob sie auf die Frage danach geantwortet hat
        self.lost, self.attacked, self.running = random.Random(7), False, True
        self.renewed = {name: list(all) for name, all in RENEWED.items()}
        self.rival = False  # Verteilt noch jemand Adressen?
        self.leases = []  # Mit welcher Adresse der Karte und welchem Namen jemand nach einer Adresse gefragt hat
        self.cards = []  # Alle Adressen der Karte, eine nach der anderen
        self.shares, self.muted = gegensmb.Server(), False
        self.calls = {}  # Eigene Verbindungen zu Port 4000 der VM
        self.thread = threading.Thread(target=self.run, daemon=True)
        self.thread.start()

    def options(self):
        """Für die Befehlszeile von QEMU"""
        place = "type=inet,{0}.host=127.0.0.1,{0}.port"
        return ["-netdev", f"dgram,id=netz,local.{place.format('local')}={self.port},remote.{place.format('remote')}="
                f"{self.wire.getsockname()[1]}", "-device", f"{self.card},netdev=netz,romfile=",
                # Hier soll nur NyuOS reden, nicht vorher schon die Firmware.
                *(part for kind in ("IPv4Support", "IPv6Support") for part in ("-fw_cfg", f"name=opt/org.tianocore/{kind},string=n"))]

    def close(self):
        self.running = False
        self.thread.join()
        self.wire.close()

    def run(self):
        while self.running:
            try:
                frame = self.wire.recv(65536)
            except (TimeoutError, ConnectionResetError):
                frame = None  # Zurückgesetzt heißt nur, dass die VM noch nicht oder nicht mehr da ist.
            try:
                # Nachbarn und Router gehen nie verloren, das würde nur dauern. Den Fall prüft die Kiste `netz`.
                neighbour = frame and frame[12:14] == b"\x86\xdd" and frame[20] in (0, ICMP6)
                gone = frame and not neighbour and self.lossy and self.lost.random() < 0.05
                # Geht etwas schief, zeigt das, ob eine Anfrage nach einer Adresse nie kam oder hier verloren ging.
                if frame and frame[12:14] == b"\x08\x00" and frame[23] == 17 and frame[36:38] == b"\0\x43":
                    self.leased.append(f"{time.time() - self.began:.1f} s{' (verloren)' if gone else ''}")
                if frame and not gone:
                    self.frame(frame)
            except (struct.error, IndexError, ValueError) as error:
                self.wrong.append(f"unlesbar: {frame.hex()} ({error})")
            for key, stream in list(self.streams.items()):
                if (stream.sent or stream.ended) and time.time() > stream.time + 0.25:
                    stream.sent = 0
                    self.push(key, stream)
                elif stream.out and not stream.window and time.time() > stream.time + 0.25:
                    # Voll. Die Meldung, dass wieder Platz ist, kann verloren gegangen sein, also mit einem Byte nachfragen.
                    stream.time = time.time()
                    self.segment(key[2], key[1], key[0], stream.first, stream.next, ACK | PSH, stream.out[:1])

    def raw(self, kind, content, to=None):
        if to or self.guest:
            frame = (to or self.guest) + MAC + struct.pack(">H", kind) + content
            self.wire.sendto(frame.ljust(60, b"\0"), ("127.0.0.1", self.port))

    def packet(self, protocol, source, content, target=None, to=None, hops=64):
        if ":" in source:
            target = target or self.guest6
            return target and self.raw(IPV6, struct.pack(">IHBB", 6 << 28, len(content), protocol, hops) + ip(source) + ip(target) + content, to)
        target = target or VM
        head = struct.pack(">BBHHHBBH4s4s", 0x45, 0, 20 + len(content), random.getrandbits(16), 0x4000, 64, protocol, 0, ip(source), ip(target))
        self.raw(0x800, head[:10] + struct.pack(">H", checksum(head)) + head[12:] + content, to)

    def datagram(self, source, port, to_port, data, target=None, to=None):
        target = target or (self.guest6 if ":" in source else VM)
        head = struct.pack(">HHHH", port, to_port, 8 + len(data), 0)
        total = checksum(pseudo(ip(source), ip(target), 17, 8 + len(data)) + head + data) or 0xFFFF
        self.packet(17, source, head[:6] + struct.pack(">H", total) + data, target, to)

    def segment(self, source, port, to_port, number, ack, flags, data=b"", options=b""):
        if self.lossy and flags & (SYN | RST) == 0 and self.lost.random() < 0.05:
            return
        head = struct.pack(">HHIIBBHHH", port, to_port, number & 0xFFFFFFFF, ack & 0xFFFFFFFF, 5 + len(options) // 4 << 4, flags, 60000, 0, 0) + options
        front = pseudo(ip(source), ip(self.guest6 if ":" in source else VM), 6, len(head) + len(data))
        self.packet(6, source, head[:16] + struct.pack(">H", checksum(front + head + data)) + head[18:] + data)

    def neighbour(self, source, target, kind, rest, to, hops=255):
        content = bytes([kind, 0, 0, 0]) + rest
        total = checksum(pseudo(ip(source), ip(target), ICMP6, len(content)) + content)
        self.packet(ICMP6, source, content[:2] + struct.pack(">H", total) + content[4:], target, to, hops)

    def announce(self, source=LINK6, net=NET6, names=ROUTER6, mac=MAC):
        """Der Router sagt sein Netz und seinen Nameserver an."""
        self.neighbour(source, EVERYONE, 134, struct.pack(">BBHII", 64, 0, 1800, 0, 0) + b"\1\1" + mac
                       + struct.pack(">BBBBIII", 3, 4, 64, 0xC0, 3600, 1800, 0) + ip(net) + struct.pack(">BBHI", 25, 3, 0, 1800) + ip(names), EVERYONE_MAC)

    def six(self, to, content):
        length, protocol, hops = int.from_bytes(content[4:6], "big"), content[6], content[7]
        source, target, content = content[8:24], content[24:40], content[40:]
        if protocol == 0:  # Nur die Anmeldung zu Gruppen hat so einen Zusatz.
            if content[:8] != bytes([ICMP6, 0, 5, 2, 0, 0, 1, 0]) or target != ip(REPORTS) or hops != 1:
                self.wrong.append(f"Zusatz bei IPv6: {content.hex()[:80]}")
            protocol, length, content = content[0], length - 8, content[8:]
        content = content[:length]
        if to != (b"\x33\x33" + target[12:] if target[0] == 255 else MAC):
            self.wrong.append(f"IPv6 nach {name(target)} an die falsche Karte {to.hex()}")
        if protocol not in (6, 17, ICMP6) or len(content) != length or checksum(pseudo(source, target, protocol, length) + content) != 0:
            return self.wrong.append(f"IPv6: Protokoll {protocol} oder falsche Prüfsumme: {content.hex()[:80]}")
        if source[13:] == self.guest[3:]:
            self.wrong.append(f"Die Nummer der Karte steht in der Adresse {name(source)}")
        if protocol == ICMP6:
            return self.asked(name(source), name(target), hops, content)
        if source[:8] != ip(NET6)[:8] or self.guest6 not in (None, name(source)):
            return self.wrong.append(f"falscher Absender {name(source)}")
        if not self.guest6:
            self.guest6 = name(source)
            self.neighbour(LINK6, "ff02::1:ff" + source[13:14].hex() + ":" + source[14:].hex(), 135,
                           bytes(4) + source + b"\1\1" + MAC, b"\x33\x33\xff" + source[13:])
        return source, target, protocol, content

    def asked(self, source, target, hops, content):
        kind, about = content[0], name(content[8:24]) if len(content) >= 24 else None
        if kind == 143 and target == REPORTS:
            return
        if hops != 255:
            self.wrong.append(f"ICMPv6 {kind} mit Zähler {hops}")
        if kind == 133:
            self.announce()
        elif kind == 135 and source == "::":  # Ist diese Adresse noch frei? Ja.
            if about == LINK6:
                self.wrong.append("Die VM will die Adresse des Routers")
        elif kind == 135 and about in (LINK6, ROUTER6):
            self.neighbour(about, source, 136, struct.pack(">I", 0xE0000000) + ip(about) + b"\2\1" + MAC, self.guest)
        elif kind == 136 and about == self.guest6 and target == LINK6 and content[24:] == b"\2\1" + self.guest:
            self.found = True
        else:
            self.wrong.append(f"unerwartet: ICMPv6 {kind} von {source} nach {target} über {about}")

    def frame(self, frame):
        to, source, kind, content = frame[:6], frame[6:12], int.from_bytes(frame[12:14], "big"), frame[14:]
        if source != self.guest:
            # Mit einer anderen Adresse der Karte ist die VM ein neues Gerät, auch über IPv6.
            self.guest, self.guest6, self.found = source, None, False
            self.cards.append(source)
        if to not in (MAC, ALL) and kind != IPV6:
            self.wrong.append(f"an unbekannte Karte: {frame.hex()}")
        if kind == 0x806:
            operation, asker, wanted = int.from_bytes(content[6:8], "big"), content[14:18], content[24:28]
            if operation == 1 and wanted == ip(ROUTER):
                self.raw(0x806, content[:6] + b"\0\2" + MAC + wanted + source + asker)
            elif operation == 1 and wanted == ip(NOBODY):
                self.silent += 1
            elif operation == 1 and wanted not in (ip(VM), ip(ROUTER)):
                self.wrong.append(f"ARP nach {socket.inet_ntoa(wanted)}")
            return
        if kind == IPV6 and content[0] >> 4 == 6:
            found = self.six(to, content)
            return found and self.deliver(*found)
        if kind != 0x800:
            return self.wrong.append(f"Rahmen der Art {kind:x}")
        length, protocol, source_ip, target = int.from_bytes(content[2:4], "big"), content[9], content[12:16], content[16:20]
        if checksum(content[:20]) != 0 or content[0] != 0x45:
            return self.wrong.append(f"kaputter IP-Kopf: {content[:20].hex()}")
        content = content[20:length]
        if protocol not in (6, 17) or checksum(pseudo(source_ip, target, protocol, len(content)) + content) != 0:
            return self.wrong.append(f"Protokoll {protocol} oder falsche Prüfsumme: {content.hex()[:80]}")
        self.deliver(source_ip, target, protocol, content)

    def deliver(self, source_ip, target, protocol, content):
        """TCP und UDP, für beide Arten von Adressen"""
        port, to_port = struct.unpack(">HH", content[:4])
        target = name(target)
        if to_port not in (123, gegenzeit.PORT):
            self.seen.append((protocol, target, to_port))
        if protocol == 17 and to_port == 67:
            return self.dhcp(content[8:])
        if len(source_ip) == 4 and source_ip != ip(VM):
            return self.wrong.append(f"falscher Absender {source_ip.hex()}")
        if protocol == 6 and port == 4000 and (target, to_port) in self.calls:
            return self.answered(target, to_port, content)
        if protocol == 17 and to_port == 53 and target in (ROUTER, ROUTER6, OWN_NAMES):
            self.dns(port, content[8:], target)
        elif protocol == 17 and to_port == 123 and target in CLOCKS.values():
            self.clock(target, port, content[8:])
        elif protocol == 17 and to_port == 5000 and target in (SERVER, SERVER6):
            if content[8:] == b"angriff":
                self.attack()
            self.datagram(target, 5000, port, b"fertig" if content[8:] == b"angriff" else self.order(content[12:]) if content[8:12] == b"smb " else content[8:])
        elif protocol == 6 and to_port == 445 and target == SERVER:
            if not self.muted:
                self.stream(port, to_port, content, target)
        elif protocol == 6 and to_port == gegenzeit.PORT and target in CLOCKS.values():
            self.stream(port, to_port, content, target)
        elif protocol == 6 and target in (SERVER, SERVER6) and to_port in (7, 9, 80, 443, 444):
            self.stream(port, to_port, content, target)
        else:
            self.wrong.append(f"unerwartet: Protokoll {protocol} von Port {port} nach {target}:{to_port}")

    def order(self, what):
        """Der Test stellt den Dateiserver um. Zurück kommt, wie oft sich bis dahin jemand angemeldet hat."""
        if what == b"auflegen":
            for key in [key for key in self.streams if key[1] == 445]:
                stream = self.streams.pop(key)
                stream.web.line.close()
                self.segment(key[2], key[1], key[0], stream.first + stream.sent, stream.next, RST | ACK)
        elif what in (b"still", b"laut"):
            self.muted = what == b"still"
        return b"%d" % len(self.shares.logons)

    def dhcp(self, content):
        options, at, kind, called = content[240:], 0, 0, None
        while options[at] != 255:
            if options[at] == 53:
                kind = options[at + 2]
            elif options[at] == 12:
                called = options[at + 2:at + 2 + options[at + 1]].decode()
            at += 1 if options[at] == 0 else 2 + options[at + 1]
        if kind not in (1, 3):
            return
        if content[28:34] != self.guest:
            self.wrong.append(f"DHCP nennt eine andere Karte als der Rahmen: {content[28:34].hex()}")
        self.leases.append((content[28:34], called))
        def option(number, value):
            return bytes([number, len(value)]) + value

        def answer(server, names):
            data = (b"\2" + content[1:4] + content[4:8] + b"\0" * 8 + ip(VM) + ip(server) + b"\0" * 4 + content[28:236] + content[236:240]
                    + option(53, b"\2" if kind == 1 else b"\5") + option(54, ip(server)) + option(51, struct.pack(">I", 3600))
                    + option(1, ip(MASK)) + option(3, ip(server)) + option(6, names) + option(15, NAME.encode()) + b"\xff")
            self.datagram(server, 67, 68, data, VM)
        # Steht neben dem Router ein eigener Nameserver, ist das in einem privaten Netz kein Grund für eine Warnung.
        answer(ROUTER, ip(ROUTER) + (ip(OWN_NAMES) if self.leases[0][0] != self.guest else b""))
        if self.rival and kind == 1:
            answer(EVIL, ip(EVIL))

    def pretend(self):
        """Behauptet ungefragt, selbst der Router zu sein. Gefragt antwortet weiter nur der echte."""
        content = bytes.fromhex("0001080006040002") + EVIL_MAC + ip(ROUTER) + self.guest + ip(VM)
        self.wire.sendto((self.guest + EVIL_MAC + b"\x08\x06" + content).ljust(60, b"\0"), ("127.0.0.1", self.port))

    def dns(self, port, question, resolver):
        labels, at = [], 12
        while question[at]:
            labels.append(question[at + 1:at + 1 + question[at]].decode())
            at += 1 + question[at]
        asked, body, six = ".".join(labels).lower(), question[12:at + 5], question[at + 1:at + 3] == b"\0\x1c"
        self.names.add(asked)
        # Von einem Namen weiß nur der Nameserver, den die VM über IPv6 erreicht.
        good, failed = asked in ("sechs.test", *HOSTS, *CLOCKS, *SHARES), asked == "sechs.test" and resolver != ROUTER6
        place_of = {"server.test": SERVER6, "sechs.test": SERVER6} if six else {**dict.fromkeys(HOSTS, SERVER), **CLOCKS, **SHARES}
        if asked.startswith("ptbtime"):
            self.seen.pop()  # Das war der Kernel, kein Programm.
        # Zuerst Fälschungen: falsche Nummer, andere Frage, fremder Absender, falscher Port auf beiden Seiten. Keine darf zählen.
        fake, other = "2001:db8::66" if six else "192.0.2.66", b"\x05other\x04test\0" + body[-4:]
        stranger = SERVER6 if resolver == ROUTER6 else SERVER
        for number, about, sender, place, to_port, address in (
                (bytes([question[0] ^ 1, question[1]]), body, resolver, 53, port, fake), (question[:2], other, resolver, 53, port, fake),
                (question[:2], body, stranger, 53, port, fake), (question[:2], body, resolver, 54, port, fake),
                (question[:2], body, resolver, 53, port ^ 1, fake), (question[:2], body, resolver, 53, port, None if failed else place_of.get(asked))):
            answer = b"\xc0\x0c" + body[-4:] + struct.pack(">IH", 60, len(ip(address))) + ip(address) if address else b""
            state = 0x8180 if address or good and not failed else 0x8182 if failed else 0x8183
            self.datagram(sender, place, to_port, number + struct.pack(">HHHHH", state, 1, int(bool(address)), 0, 0) + about + answer)

    def clock(self, server, port, question):
        is_secured = len(question) > 48 and self.secured and server == CLOCKS["ptbtime1.ptb.de"]
        if len(question) != 48 and not is_secured or question[0] != 0x23 or any(question[1:40]):
            self.wrong.append(f"Frage an den Zeitserver: {question.hex()}")
        time_now = time.time() + 2208988800 + self.ahead + (365 * 86400 if server == CLOCKS["ptbtime2.ptb.de"] else 0)
        stamp = lambda value: struct.pack(">II", int(value) & 0xFFFFFFFF, int(value % 1 * 2**32))
        reply = lambda number, value: struct.pack(">BBbb", 0x24, 1, 6, -20) + bytes(8) + b"PTB\0" + stamp(value - 9) + number + 2 * stamp(value)
        number = question[40:48]
        # Vorher Fälschungen: falsche Nummer, fremder Absender, falscher Port, zu kurz
        self.datagram(server, 123, port, reply(bytes([number[0] ^ 1]) + number[1:], time_now + 1e6))
        self.datagram(SERVER, 123, port, reply(number, time_now + 1e6))
        self.datagram(server, 124, port, reply(number, time_now + 1e6))
        self.datagram(server, 123, port, reply(number, time_now + 1e6)[:47])
        good = reply(number, time_now)
        if is_secured:
            # Ohne Unterschrift, dann mit einer, zu der die Zeit nicht passt
            self.datagram(server, 123, port, reply(number, time_now + 1e6))
            good = self.secured.answer(question, good)
            if not good:
                return
            self.datagram(server, 123, port, good[:33] + bytes([good[33] ^ 1]) + good[34:41] + bytes([good[41] ^ 1]) + good[42:])
        self.datagram(server, 123, port, good)

    def stream(self, port, to_port, content, server):
        number, ack, offset, flags, window = struct.unpack(">IIBBH", content[4:16])
        data, key = content[(offset >> 4) * 4:], (port, to_port, server)
        largest = SEGMENT6 if server == SERVER6 else SEGMENT
        if server == SERVER6 and len(data) > SEGMENT6:
            self.wrong.append(f"{len(data)} Bytes auf einmal über IPv6")
        if flags & RST:
            self.streams.pop(key, None)
            return
        if to_port == 9 or to_port == gegenzeit.PORT and not (self.secured and server == CLOCKS["ptbtime1.ptb.de"]):
            return self.segment(server, to_port, port, 0, number + 1, RST | ACK)
        if flags & SYN:
            stream = self.streams.setdefault(key, Stream(number, largest))
            if to_port != 7 and not stream.web:
                stream.web = gegenzeit.Keys(self.secured) if to_port == gegenzeit.PORT else Files(self.shares, self.wrong) if to_port == 445 else Web(to_port, self.renewed)
            return self.segment(server, to_port, port, stream.first - 1, stream.next, SYN | ACK, options=struct.pack(">BBH", 2, 4, SEGMENT))
        stream = self.streams.get(key)
        if not stream:
            return
        stream.window = window
        done = ack - stream.first & 0xFFFFFFFF
        if flags & ACK and 0 < done <= len(stream.out) + stream.ended:
            if done > len(stream.out):  # Auch unser Ende ist angekommen.
                del self.streams[key]
                return
            stream.out = stream.out[done:]
            stream.first = ack
            stream.sent, stream.time = max(0, stream.sent - done), time.time()
        if number == stream.next:
            if len(stream.out) < 200_000:
                if stream.web:
                    stream.out += stream.web.feed(data) if data else b""
                    stream.ended = stream.web.ended
                else:
                    stream.out += data
                stream.next = number + len(data) & 0xFFFFFFFF
                if flags & FIN:
                    stream.next, stream.ended = stream.next + 1 & 0xFFFFFFFF, True
        self.push(key, stream)
        if data or flags & FIN:
            self.segment(server, to_port, port, stream.first + stream.sent, stream.next, ACK)

    def push(self, key, stream):
        while stream.sent < len(stream.out) and stream.sent < min(stream.window, 20_000):
            part = stream.out[stream.sent:stream.sent + min(stream.segment, stream.window - stream.sent)]
            if stream.sent == 0:
                stream.time = time.time()
            self.segment(key[2], key[1], key[0], stream.first + stream.sent, stream.next, ACK | PSH, part)
            stream.sent += len(part)
        if stream.ended and stream.sent == len(stream.out):
            stream.time = stream.time if stream.sent else time.time()
            self.segment(key[2], key[1], key[0], stream.first + stream.sent, stream.next, ACK | FIN)

    def call(self, source, port, seconds):
        """Ruft als `source` bei Port 4000 der VM an: „hallo“ hin, „zurueck“ zurück, dann legen beide auf. Liefert, was ankam."""
        if ":" in source and not self.guest6:
            return None  # Sie hat sich über IPv6 noch nie gemeldet, also ist sie so auch nicht zu erreichen.
        call = self.calls[source, port] = {"number": 1000, "ack": 0, "got": b"", "over": False}
        end = time.time() + seconds
        while not call["over"] and time.time() < end:
            if not call["ack"]:
                self.segment(source, port, 4000, 999, 0, SYN)
            elif call["number"] == 1000:
                self.segment(source, port, 4000, 1000, call["ack"], ACK | PSH, b"hallo")
            time.sleep(0.2)
        return call["got"] if call["ack"] else None

    def answered(self, source, port, content):
        call = self.calls[source, port]
        number, ack, offset, flags = struct.unpack(">IIBB", content[4:14])
        data = content[(offset >> 4) * 4:]
        if flags & RST:
            return self.wrong.append("Die VM bricht eine angenommene Verbindung ab")
        if flags & SYN:
            call["ack"] = call["ack"] or number + 1 & 0xFFFFFFFF
            return self.segment(source, port, 4000, 1000, call["ack"], ACK)
        call["number"] = max(call["number"], ack)
        if number == call["ack"]:
            call["got"] += data
            call["ack"] = number + len(data) & 0xFFFFFFFF
            if flags & FIN:
                call["ack"], call["over"] = call["ack"] + 1 & 0xFFFFFFFF, True
        if data or flags & FIN:
            self.segment(source, port, 4000, call["number"], call["ack"], ACK | FIN if call["over"] else ACK)

    def attack(self):
        """Alles, was von außen hereinwill: Die VM darf nichts davon beantworten."""
        chance = random.Random(3)
        for source in (SERVER, ROUTER, "127.0.0.1", VM, "255.255.255.255", SERVER6, LINK6, "::1", self.guest6, EVERYONE, "::ffff:192.0.2.200"):
            for port in (4000, 135, 445):
                for flags in (SYN, ACK, FIN | ACK, SYN | FIN, RST):
                    self.segment(source, 40000, port, 1, 1, flags)
            self.datagram(source, 5000, 4001, b"unverlangt")
            if ":" in source:
                self.neighbour(source, self.guest6, 128, bytes(4), None, 64)  # Ping
            else:
                self.packet(1, source, b"\x08\0\xf7\xff\0\0\0\0")
            time.sleep(0.002)
        self.packet(1, SERVER, b"\x08\0\xf7\xff\0\0\0\0", "192.0.2.127", ALL)
        # Ein zweiter Router will übernehmen, einer von weit weg auch, und jemand leitet um.
        rival = "fe80::66"
        self.announce(rival, "2001:db8:66::", "2001:db8:66::53", bytes.fromhex("020000000066"))
        self.neighbour(LINK6, EVERYONE, 134, struct.pack(">BBHII", 64, 0, 0, 0, 0), EVERYONE_MAC, 254)
        self.neighbour(rival, self.guest6, 137, bytes(4) + ip(rival) + ip(SERVER6), None)
        self.neighbour(rival, self.guest6, 130, bytes(20), None)
        # Zerteilte Pakete und Zusätze zwischen den Köpfen
        for kind in (0, 43, 44, 60):
            self.packet(kind, SERVER6, bytes([6, 0, 0, 0, 0, 0, 0, 0]) + struct.pack(">HHIIBBHHH", 40000, 4000, 1, 0, 0x50, SYN, 60000, 0, 0))
        for number in range(300):
            if number % 16 == 0:
                time.sleep(0.002)
            self.packet(chance.choice((0, 6, 17, 43, 44, ICMP6, 60)), chance.choice((SERVER6, LINK6, rival)), chance.randbytes(chance.randrange(0, 1400)),
                        hops=chance.choice((1, 64, 255)))
        for number in range(2000):
            if number % 16 == 0:
                time.sleep(0.002)  # Sonst läuft die Leitung über, und es fehlen Pakete in der Zählung.
            kind = chance.choice((0x800, 0x806, 0x86DD, chance.getrandbits(16)))
            content = bytearray(chance.randbytes(chance.randrange(0, 1500)))
            if kind == 0x800 and len(content) > 40:
                content[:20] = struct.pack(">BBHHHBBH4s4s", 0x45, 0, len(content), 0, 0, 64, chance.choice((1, 6, 17)), 0, ip(SERVER), ip(VM))
                content[10:12] = struct.pack(">H", checksum(bytes(content[:20])))
            if kind == 0x806:
                content = content[:6]  # Heile ARP-Antworten wären keine Angriffe auf den Paketcode.
            self.raw(kind, bytes(content))
        self.attacked = True
