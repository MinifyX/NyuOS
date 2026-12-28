# SPDX-License-Identifier: GPL-2.0-or-later
"""Erzeugt ketten.bin für die Tests von zert: python erzeugen.py. Braucht openssl ab 3.4. Die Schlüssel verfallen danach.

Aufbau: je Kette die Länge des Namens (1 Byte), der Name, die Zahl der Zertifikate (1 Byte), dann jedes mit seiner Länge (4 Bytes) davor.
„wurzeln“ sind die Stammzertifikate. Alles gilt vom 1. Januar 2026 bis zum 1. Januar 2036, sofern nichts anderes dasteht."""
import pathlib, subprocess, tempfile

HERE = pathlib.Path(__file__).parent
NAMES = "subjectAltName=DNS:www.example.test,DNS:*.stern.test,IP:192.0.2.7,IP:2001:db8::7"
CA = "basicConstraints=critical,CA:TRUE"
SIGNS = "keyUsage=critical,keyCertSign"
SERVER = "extendedKeyUsage=serverAuth"
KINDS = {"rsa": ["RSA", "-pkeyopt", "rsa_keygen_bits:2048"], "p256": ["EC", "-pkeyopt", "ec_paramgen_curve:P-256"],
         "p384": ["EC", "-pkeyopt", "ec_paramgen_curve:P-384"], "ed": ["ED25519"]}
LIMITS = "nameConstraints=critical,permitted;DNS:example.test,permitted;DNS:stern.test,permitted;IP:192.0.2.0/255.255.255.0,permitted;IP:2001:db8::/ffff:ffff::,excluded;DNS:nein.example.test"

with tempfile.TemporaryDirectory() as folder:
    folder = pathlib.Path(folder)

    def openssl(*words):
        subprocess.run(["openssl", *map(str, words)], check=True, capture_output=True)

    def make(name, issuer, kind="p256", extra=(NAMES, SERVER), start="20260101000000Z", end="20360101000000Z", more=(), subject=None):
        key, wish, out = (folder / f"{name}.{end_}" for end_ in ("key", "csr", "pem"))
        openssl("genpkey", "-algorithm", *KINDS[kind], "-out", key)
        openssl("req", "-new", "-key", key, "-subj", f"/O=NyuOS Test/CN={subject or name}", "-out", wish)
        (folder / "ext").write_text("\n".join(extra) + "\n")
        signer = ["-signkey", key] if issuer is None else ["-CA", folder / f"{issuer}.pem", "-CAkey", folder / f"{issuer}.key"]
        openssl("x509", "-req", "-in", wish, *signer, "-not_before", start, "-not_after", end, "-extfile", folder / "ext", "-out", out, *more)

    make("wurzel", None, "rsa", (CA, SIGNS))
    make("wurzel384", None, "p384", (CA, SIGNS))
    make("fremd", None, "p256", (CA, SIGNS))
    make("mitte", "wurzel", "p256", (CA + ",pathlen:0", SIGNS))
    make("tief", "mitte", "p256", (CA, SIGNS))
    make("alt", "wurzel", "p256", (CA, SIGNS), "20200101000000Z", "20210101000000Z")
    make("grenzen", "wurzel384", "p384", (CA, SIGNS, LIMITS))
    make("stumm", "wurzel", "p256", (CA, "keyUsage=critical,digitalSignature"))
    make("gut", "mitte", "p256")
    chains = {"wurzeln": ["wurzel", "wurzel384"], "gut": ["gut", "mitte"], "verkehrt": ["gut", "fremd", "wurzel", "mitte"], "luecke": ["gut"]}

    def chain(name, issuer, *others, **options):
        make(name, issuer, **options)
        chains[name] = [name, *others]

    chain("rsa", "wurzel", kind="rsa")
    chain("pss", "wurzel", more=("-sigopt", "rsa_padding_mode:pss", "-sigopt", "rsa_pss_saltlen:32"))
    chain("ed25519", "wurzel384", kind="ed")
    chain("p384", "wurzel384", kind="p384", more=("-sha384",))
    chain("begrenzt", "grenzen", "grenzen")
    chain("fremder", "fremd", "fremd")
    chain("selbst", None)
    chain("abgelaufen", "mitte", "mitte", start="20200101000000Z", end="20210101000000Z")
    chain("zu-frueh", "mitte", "mitte", start="20350101000000Z")
    chain("alte-mitte", "alt", "alt")
    chain("kein-aussteller", "gut", "gut", "mitte")
    chain("stummer", "stumm", "stumm")
    chain("zu-tief", "tief", "tief", "mitte")
    chain("client", "mitte", "mitte", extra=(NAMES, "extendedKeyUsage=clientAuth"))
    chain("ohne-namen", "mitte", "mitte", extra=(SERVER,), subject="www.example.test")
    chain("ausserhalb", "grenzen", "grenzen", extra=("subjectAltName=DNS:www.example.test,DNS:example.com", SERVER))
    chain("verboten", "grenzen", "grenzen", extra=("subjectAltName=DNS:www.nein.example.test,DNS:www.example.test", SERVER))
    chain("stern-verboten", "grenzen", "grenzen", extra=("subjectAltName=DNS:*.example.test", SERVER))
    chain("sha1", "wurzel", more=("-sha1",))
    chain("unbekanntes", "mitte", "mitte", extra=(NAMES, SERVER, "1.3.6.1.4.1.99999.1=critical,ASN1:UTF8String:x"))

    out = bytearray()
    for name, parts in chains.items():
        out += bytes([len(name)]) + name.encode() + bytes([len(parts)])
        for part in parts:
            openssl("x509", "-in", folder / f"{part}.pem", "-outform", "DER", "-out", folder / "der")
            der = (folder / "der").read_bytes()
            out += len(der).to_bytes(4, "little") + der
    (HERE / "ketten.bin").write_bytes(out)
    print(len(chains), "Ketten,", len(out), "Bytes")
