# SPDX-License-Identifier: GPL-2.0-or-later
"""Erzeugt gepackt.bin für die Tests von http: erst der Text, dann derselbe mit gzip und zlib in allen Arten von Blöcken."""
import gzip, pathlib, random, zlib

random.seed(1)
plain = b"".join(random.choice([b"NyuOS ", b"packt ", b"aus, ", bytes([random.randrange(256)]) * 3]) for _ in range(12000)) + random.randbytes(3000) + b"ende" * 9000
parts = [plain] + [gzip.compress(plain, level, mtime=0) for level in (0, 1, 9)]
for strategy in (zlib.Z_FIXED, zlib.Z_HUFFMAN_ONLY, zlib.Z_DEFAULT_STRATEGY):
    packer = zlib.compressobj(6, strategy=strategy)
    parts.append(packer.compress(plain[:9000]) + packer.flush(zlib.Z_FULL_FLUSH) + packer.compress(plain[9000:]) + packer.flush())
(pathlib.Path(__file__).parent / "gepackt.bin").write_bytes(b"".join(len(part).to_bytes(4, "little") + part for part in parts))
