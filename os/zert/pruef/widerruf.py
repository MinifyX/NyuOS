# SPDX-License-Identifier: GPL-2.0-or-later
"""Erzeugt widerruf.bin für die Tests von zert und gegennetz.py: python widerruf.py. Braucht openssl ab 3.4. Die Schlüssel verfallen danach, nur die
der Webserver in ../../tls/pruef/widerruf-*.pem bleiben, sie gelten nirgends sonst.

Aufbau: je Stück die Länge des Namens (1 Byte), der Name, die Länge (4 Bytes) und der Inhalt. `.der` sind Zertifikate, `.crl` Sperrlisten, `.ocsp`
Auskünfte und `.exe` Programme. Zurückgezogen sind „gesperrt“ und „gefragt-gesperrt“ seit dem 1. März 2026. Der Schlüssel war da schon einen Monat verloren."""
import pathlib, struct, subprocess, tempfile

HERE = pathlib.Path(__file__).parent
# Unterschreiben kann programme.py schon. Von dort zählt nur, was vor der eigentlichen Arbeit steht.
exec((HERE / "programme.py").read_text(encoding="utf-8").split("\nwith tempfile")[0])
WEB = "http://www.example.test"
CA = "basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n"
START, END, SOON, LATE = "20260101000000Z", "20600101000000Z", "20260201000000Z", "20590101000000Z"

with tempfile.TemporaryDirectory() as folder:
    folder = pathlib.Path(folder)
    pieces = {}

    def openssl(*words):
        subprocess.run(["openssl", *map(str, words)], check=True, capture_output=True, cwd=folder)

    def make(name, issuer, extra, serial, subject=None):
        openssl("genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256", "-out", f"{name}.key")
        openssl("req", "-new", "-key", f"{name}.key", "-subj", f"/O=Beispiel GmbH/CN={subject or name}", "-out", "csr")
        (folder / "ext").write_text(extra)
        signer = ["-signkey", f"{name}.key"] if issuer is None else ["-CA", f"{issuer}.pem", "-CAkey", f"{issuer}.key"]
        openssl("x509", "-req", "-in", "csr", *signer, "-set_serial", serial, "-not_before", START, "-not_after", END, "-extfile", "ext", "-out", f"{name}.pem")
        openssl("x509", "-in", f"{name}.pem", "-outform", "DER", "-out", f"{name}.der")
        pieces[f"{name}.der"] = (folder / f"{name}.der").read_bytes()

    def points(path):
        return f"crlDistributionPoints=URI:{WEB}/{path}\n"

    def asks(path):
        return f"authorityInfoAccess=OCSP;URI:{WEB}/{path}\n"

    make("wurzel", None, CA, 1)
    make("mitte", "wurzel", CA + points("wurzel.crl"), 0x1001)
    make("fremd", None, CA, 1, "mitte")  # Heißt genauso, hat aber einen anderen Schlüssel.
    make("stumm", "wurzel", CA.replace(",cRLSign", ""), 0x1002)
    make("tote-mitte", "wurzel", CA + points("wurzel.crl"), 0x1003)
    # Die erste Ziffer der zweiten Nummer ist groß, in DER steht also eine Null davor.
    leaves = {"gut": (points("mitte.crl"), 0x2001), "gesperrt": (points("mitte.crl"), 0x9002), "fehlt": (points("fehlt"), 0x2003), "ohne": ("", 0x2004),
              "gefragt-gut": (asks("gefragt-gut.ocsp"), 0x2005), "gefragt-gesperrt": (asks("gefragt-gesperrt.ocsp"), 0x2006)}
    for name, (extra, serial) in leaves.items():
        make(name, "mitte", f"subjectAltName=DNS:{name}.test\nextendedKeyUsage=serverAuth\n" + extra, serial)
    make("unter-stumm", "stumm", points("mitte.crl"), 0x2001)
    make("unter-tot", "tote-mitte", "subjectAltName=DNS:unter-tot.test\nextendedKeyUsage=serverAuth\n", 0x2001)
    for name, issuer in [(name, "mitte") for name in leaves] + [("unter-tot", "tote-mitte")]:
        text = "".join((folder / f"{one}.pem").read_text() for one in (name, issuer)) + (folder / f"{name}.key").read_text()
        (HERE.parent.parent / f"tls/pruef/widerruf-{name}.pem").write_text(text, newline="\n")

    # So sieht die Liste von `openssl ca` aus: Zustand, Ende, wann und warum, Nummer, Datei, Name.
    dead = {"mitte": [0x9002, 0x2006, 0x9005], "wurzel": [0x1003]}
    (folder / "nummer").write_text("01\n")
    PLACE = f"fullname=URI:{WEB}/mitte.crl\n"
    kinds = {"gut": "", "ort": "issuingDistributionPoint=critical,@ort\n[ort]\n" + PLACE, "benutzer": "issuingDistributionPoint=critical,@ort\n[ort]\n" + PLACE + "onlyuser=TRUE\n",
             "woanders": f"issuingDistributionPoint=critical,@ort\n[ort]\nfullname=URI:{WEB}/andere.crl\n", "aussteller": "issuingDistributionPoint=critical,@ort\n[ort]\nonlyCA=TRUE\n",
             "gruende": "issuingDistributionPoint=critical,@ort\n[ort]\nonlysomereasons=keyCompromise\n", "fremde": "issuingDistributionPoint=critical,@ort\n[ort]\nindirectCRL=TRUE\n",
             "ergaenzung": "2.5.29.27=critical,DER:020101\n", "unbekannt": "1.3.6.1.4.1.99999.1=critical,ASN1:UTF8String:x\n"}

    def revoke(name, issuer, kind="gut", signer=None, start=START, end=LATE, more=()):
        entries = [f"R\t{END}\t260301000000Z,keyTime,{SOON}\t{number:04X}\tunknown\t/CN=x" for number in dead[issuer]]
        (folder / "index").write_text("\n".join(entries) + "\n", newline="\n")
        (folder / "ca").write_text(f"[ca]\ndefault_ca=own\n[own]\ndatabase=index\ncrlnumber=nummer\ndefault_md=sha256\n[mehr]\nauthorityKeyIdentifier=keyid\n{kinds[kind]}")
        openssl("ca", "-config", "ca", "-gencrl", "-cert", f"{signer or issuer}.pem", "-keyfile", f"{signer or issuer}.key", "-crlexts", "mehr",
                "-crl_lastupdate", start, "-crl_nextupdate", end, "-out", "liste", *more)
        openssl("crl", "-in", "liste", "-outform", "DER", "-out", "liste.der")
        pieces[f"{name}.crl"] = (folder / "liste.der").read_bytes()

    revoke("wurzel", "wurzel")
    revoke("mitte", "mitte")
    for kind in list(kinds)[1:]:
        revoke(kind, "mitte", kind)
    revoke("alt", "mitte", end=SOON)
    revoke("fremd", "mitte", signer="fremd")
    revoke("sha1", "mitte", more=("-md", "sha1"))
    revoke("stumm", "mitte", signer="stumm")

    make("auskunft", "mitte", "extendedKeyUsage=OCSPSigning\n", 0x3001)
    make("anmassend", "mitte", "extendedKeyUsage=serverAuth\n", 0x3002)

    def answer(name, about, signer="auskunft", days=12000):
        entries = [f"{'R' if number in dead['mitte'] else 'V'}\t{END}\t{'260301000000Z' if number in dead['mitte'] else ''}\t{number:04X}\tunknown\t/CN=x"
                   for number in (0x2005, 0x2006)]
        (folder / "index").write_text("\n".join(entries) + "\n", newline="\n")
        openssl("ocsp", "-issuer", "mitte.pem", "-cert", f"{about}.pem", "-no_nonce", "-reqout", "frage")
        openssl("ocsp", "-index", "index", "-CA", "mitte.pem", "-rsigner", f"{signer}.pem", "-rkey", f"{signer}.key", "-reqin", "frage", "-ndays", days, "-respout", "antwort")
        pieces[f"{name}.ocsp"] = (folder / "antwort").read_bytes()
        pieces.setdefault(f"{about}.frage", (folder / "frage").read_bytes())

    answer("gefragt-gut", "gefragt-gut")
    answer("gefragt-gesperrt", "gefragt-gesperrt")
    answer("selbst", "gefragt-gut", "mitte")
    answer("anmassend", "gefragt-gut", "anmassend")
    answer("unbekannt", "gut")

    # Programme: vor und nach dem Widerruf unterschrieben, und eins, dessen Zertifikat gilt
    CODE = "extendedKeyUsage=codeSigning\n"
    make("programm-gut", "mitte", CODE + points("mitte.crl"), 0x2007)
    make("programm-gesperrt", "mitte", CODE + points("mitte.crl"), 0x9005)
    make("uhr", "wurzel", "extendedKeyUsage=critical,timeStamping\n", 0x1004)
    middle, clock = pieces["mitte.der"], (pieces["uhr.der"], folder / "uhr.key", [])
    for name, own, when in (("gut", "gut", None), ("gesperrt", "gesperrt", None), ("vorher", "gesperrt", b"20260115120000Z"), ("nachher", "gesperrt", b"20260215120000Z")):
        pieces[f"{name}.exe"] = signed(pieces[f"programm-{own}.der"], folder / f"programm-{own}.key", [middle], when and stamp(when, *clock))
    out = b"".join(bytes([len(name)]) + name.encode() + struct.pack("<I", len(piece)) + piece for name, piece in pieces.items())
    (HERE / "widerruf.bin").write_bytes(out)
    print(len(pieces), "Stücke,", len(out), "Bytes")
