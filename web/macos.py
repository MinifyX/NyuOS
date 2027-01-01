#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Packt fünf Bilder vom selben Ort in einen dynamischen Hintergrund für macOS: python web/macos.py ORDNER ZIEL.heic

Im Ordner liegen morgen, tag, abend, daemmerung und nacht, als .png oder .jpg. Der Mac wählt nach dem Stand der Sonne. Braucht ffmpeg mit libx265."""
import base64, plistlib, struct, subprocess, sys
from pathlib import Path

# Das Bild, das ohne Dynamik zu sehen ist, steht vorn. Dahinter Höhe und Richtung der Sonne in Grad, 180 ist Süden.
SUN = {"tag": (40, 180), "morgen": (4, 95), "abend": (4, 265), "daemmerung": (-7, 285), "nacht": (-30, 0)}


def box(kind: str, *parts: bytes) -> bytes:
    body = b"".join(parts)
    return struct.pack(">I", 8 + len(body)) + kind.encode() + body


def full(kind: str, version: int, flags: int, *parts: bytes) -> bytes:
    return box(kind, struct.pack(">I", version << 24 | flags), *parts)


def encode(picture: Path) -> tuple[bytes, bytes, tuple[int, int]]:
    """Das Bild als HEVC, dazu seine Beschreibung und Größe"""
    size = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "stream=width,height", "-of", "csv=p=0", str(picture)], check=True, capture_output=True, text=True).stdout
    width, height = map(int, size.strip().split(",")[:2])
    stream = subprocess.run(["ffmpeg", "-v", "error", "-i", str(picture), "-frames:v", "1", "-map_metadata", "-1",
        "-vf", "scale=out_color_matrix=bt709:out_range=full,format=yuv420p", "-c:v", "libx265", "-preset", "slow",
        "-x265-params", "crf=19:keyint=1:info=0:range=full:colorprim=bt709:transfer=iec61966-2-1:colormatrix=bt709:log-level=error", "-f", "hevc", "-"],
        check=True, capture_output=True).stdout
    # Annex B: Jeder Abschnitt beginnt mit 00 00 01, davor darf noch eine Null stehen.
    units = [unit.rstrip(b"\0") for unit in stream.split(b"\0\0\1")[1:]]
    kinds = {32: [], 33: [], 34: []}
    picture_units = []
    for unit in units:
        kind = unit[0] >> 1 & 63
        if kind in kinds:
            kinds[kind].append(unit)
        elif kind < 32:
            picture_units.append(unit)
    assert picture_units and all(len(found) == 1 for found in kinds.values())
    # Profil und Stufe stehen im SPS hinter drei Bytes. 00 00 03 ist dort nur Füllung.
    profile = kinds[33][0].replace(b"\0\0\3", b"\0\0")[3:15]
    config = b"\1" + profile + bytes([0xF0, 0, 0xFC, 0xFD, 0xF8, 0xF8, 0, 0, 0x0F, 3])
    for kind, (unit,) in kinds.items():
        config += struct.pack(">BHH", 0x80 | kind, 1, len(unit)) + unit
    return b"".join(struct.pack(">I", len(unit)) + unit for unit in picture_units), config, (width, height)


def about(names: list[str]) -> bytes:
    """Was der Mac über die Bilder wissen muss. Hell und dunkel gelten, wenn jemand die Dynamik ausschaltet."""
    plan = {"ap": {"l": names.index("tag"), "d": names.index("nacht")},
            "si": [{"i": at, "a": float(SUN[name][0]), "z": float(SUN[name][1])} for at, name in enumerate(names)]}
    packed = base64.b64encode(plistlib.dumps(plan, fmt=plistlib.FMT_BINARY)).decode()
    return ('<?xpacket begin="\ufeff" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">'
            f'<rdf:Description rdf:about="" xmlns:apple_desktop="http://ns.apple.com/namespace/1.0/" apple_desktop:solar="{packed}"/></rdf:RDF></x:xmpmeta><?xpacket end="w"?>').encode()


def build(folder: Path) -> bytes:
    names = list(SUN)
    pictures = [encode(next(path for ending in (".png", ".jpg") if (path := folder / (name + ending)).exists())) for name in names]
    text, last = about(names), len(names) + 1
    entries = [full("infe", 2, 0, struct.pack(">HH4s", at + 1, 0, b"hvc1"), b"\0") for at in range(len(names))]
    entries.append(full("infe", 2, 1, struct.pack(">HH4s", last, 0, b"mime"), b"\0application/rdf+xml\0\0"))
    shared = [box("colr", b"nclx", struct.pack(">HHHB", 1, 13, 1, 0x80)), full("pixi", 0, 0, bytes([3, 8, 8, 8]))]
    own, uses = [], []
    for at, (_, config, size) in enumerate(pictures):
        own += [box("hvcC", config), full("ispe", 0, 0, struct.pack(">II", *size))]
        uses.append(struct.pack(">HB4B", at + 1, 4, 0x80 | 3 + 2 * at, 4 + 2 * at, 1, 2))
    data = [stream for stream, *_ in pictures] + [text]
    start = box("ftyp", b"heic\0\0\0\0mif1heic")

    def meta(first: int) -> bytes:
        places, offset = b"", first
        for at, part in enumerate(data):
            places += struct.pack(">HHHII", at + 1, 0, 1, offset, len(part))
            offset += len(part)
        return full("meta", 0, 0, full("hdlr", 0, 0, b"\0\0\0\0pict" + bytes(13)), full("pitm", 0, 0, struct.pack(">H", 1)),
            full("iloc", 0, 0, struct.pack(">HH", 0x4400, len(data)), places), full("iinf", 0, 0, struct.pack(">H", len(entries)), *entries),
            full("iref", 0, 0, box("cdsc", struct.pack(">HHH", last, 1, 1))),
            box("iprp", box("ipco", *shared, *own), full("ipma", 0, 0, struct.pack(">I", len(uses)), *uses)))

    return start + meta(len(start) + len(meta(0)) + 8) + box("mdat", *data)


if __name__ == "__main__":
    target = Path(sys.argv[2])
    target.write_bytes(build(Path(sys.argv[1])))
    print(target, target.stat().st_size >> 10, "KB")
