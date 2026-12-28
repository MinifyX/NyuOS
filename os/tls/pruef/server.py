# SPDX-License-Identifier: GPL-2.0-or-later
"""Erzeugt wurzel.der, dazu server.pem für den Webserver in gegennetz.py und zeit*.pem für den Zeitserver in gegenzeit.py: python server.py. Braucht openssl ab 3.4.

Die Schlüssel in den Dateien sind öffentlich und nur für die Tests da. Die Wurzel kommt nur ins Abbild der Tests, ihr eigener Schlüssel wird weggeworfen."""
import pathlib, subprocess, tempfile

HERE = pathlib.Path(__file__).parent
with tempfile.TemporaryDirectory() as folder:
    folder = pathlib.Path(folder)

    def make(name, extra, *signer, years=(2026, 2046)):
        key, wish, out = (folder / f"{name}.{ending}" for ending in ("key", "csr", "pem"))
        run = lambda *words: subprocess.run(["openssl", *map(str, words)], check=True, capture_output=True)
        run("genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048", "-out", key)
        run("req", "-new", "-key", key, "-subj", f"/O=NyuOS Test/CN={name}", "-out", wish)
        (folder / "ext").write_text(extra)
        run("x509", "-req", "-in", wish, *(signer or ("-signkey", key)), "-not_before", f"{years[0]}0101000000Z", "-not_after", f"{years[1]}0101000000Z", "-extfile", folder / "ext", "-out", out)
        return out, key

    root, root_key = make("wurzel", "basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign\n", years=(2026, 2060))
    subprocess.run(["openssl", "x509", "-in", root, "-outform", "DER", "-out", HERE / "wurzel.der"], check=True)
    for name, host, years in (("server", "www.example.test", (2026, 2046)), ("zeit", "ptbtime1.ptb.de", (2026, 2046)), ("zeit-2040", "ptbtime1.ptb.de", (2040, 2060))):
        server, key = make(name, f"subjectAltName=DNS:{host}\nextendedKeyUsage=serverAuth\n", "-CA", root, "-CAkey", root_key, years=years)
        (HERE / f"{name}.pem").write_text(server.read_text() + key.read_text(), newline="\n")
