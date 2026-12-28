# SPDX-License-Identifier: GPL-2.0-or-later
"""Nimmt sitzungen.bin für die Tests von tls neu auf: python aufnehmen.py AUFNEHMEN.exe. Braucht openssl.

Der Server läuft nur auf diesem PC. Zertifikate und Schlüssel sind nur für die Aufnahme da, die Schlüssel verfallen danach.
AUFNEHMEN.exe ist das Beispiel `aufnehmen` aus diesem Paket."""
import concurrent.futures, pathlib, subprocess, sys, tempfile, time

HERE, NOW = pathlib.Path(__file__).parent, 1_782_864_000
RECORD = str(pathlib.Path(sys.argv[1]).resolve())
KINDS = {"rsa": ["RSA", "-pkeyopt", "rsa_keygen_bits:2048"], "p256": ["EC", "-pkeyopt", "ec_paramgen_curve:P-256"], "ed": ["ED25519"]}
LOW = ":@SECLEVEL=0"
SESSIONS = [
    ("1.3 AES-128", "rsa", ["-tls1_3", "-ciphersuites", "TLS_AES_128_GCM_SHA256"], ""),
    ("1.3 AES-256, zweites Hello", "p256", ["-tls1_3", "-ciphersuites", "TLS_AES_256_GCM_SHA384", "-groups", "P-384"], ""),
    ("1.3 ChaCha20, Ausweis erbeten", "ed", ["-tls1_3", "-ciphersuites", "TLS_CHACHA20_POLY1305_SHA256", "-verify", "1"], ""),
    ("1.3 neue Schluessel", "rsa", ["-tls1_3"], "eins\nK\nzwei\nk\ndrei\nQ\n"),
    ("1.3 kleine Pakete", "rsa", ["-tls1_3", "-split_send_frag", "512", "-max_send_frag", "512"], ""),
    ("1.2 ECDHE-GCM", "p256", ["-tls1_2", "-cipher", "ECDHE-ECDSA-AES128-GCM-SHA256"], ""),
    ("1.2 DHE-GCM", "rsa", ["-tls1_2", "-cipher", "DHE-RSA-AES256-GCM-SHA384"], ""),
    ("1.2 ECDHE-CBC-SHA384", "rsa", ["-tls1_2", "-cipher", "ECDHE-RSA-AES256-SHA384"], ""),
    ("1.2 RSA-CBC-SHA, kein EMS", "rsa", ["-tls1_2", "-cipher", "AES128-SHA", "-no_ems"], ""),
    ("1.2 neu aushandeln", "rsa", ["-tls1_2"], "eins\nr\nzwei\nQ\n"),
    ("1.1 RSA-CBC", "rsa", ["-tls1_1", "-cipher", "AES256-SHA" + LOW], ""),
    ("1.0 ECDHE-CBC", "p256", ["-tls1", "-cipher", "ECDHE-ECDSA-AES128-SHA" + LOW], ""),
    ("1.0 RSA-CBC", "rsa", ["-tls1", "-cipher", "AES128-SHA" + LOW], ""),
]
with tempfile.TemporaryDirectory() as folder:
    folder = pathlib.Path(folder)

    def openssl(*words):
        subprocess.run(["openssl", *words], check=True, capture_output=True, cwd=folder)

    def record(job):
        number, (name, kind, options, typed) = job
        port, own, old = str(47300 + number), folder / f"{number}.bin", "1" if name < "1.2" else "0"
        server = subprocess.Popen(["openssl", "s_server", "-accept", "127.0.0.1:" + port, "-cert", kind + ".pem", "-key", kind + ".key", *options,
                                   *([] if typed else ["-www"])], cwd=folder, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        try:
            while b"ACCEPT" not in server.stdout.readline():
                pass
            client = subprocess.Popen([RECORD, kind + ".der", port, str(NOW), old, str(own)], cwd=folder, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            for line in typed.splitlines(True):
                time.sleep(0.5)
                server.stdin.write(line.encode())
                server.stdin.flush()
            text = client.communicate(timeout=20)[0].decode()
            assert client.returncode == 0, name + ": " + text
            print(name, text.strip())
            return own.read_bytes()
        finally:
            server.kill()

    for kind, words in KINDS.items():
        openssl("genpkey", "-algorithm", *words, "-out", kind + ".key")
        openssl("req", "-new", "-key", kind + ".key", "-subj", "/CN=example.test", "-out", kind + ".csr")
        (folder / "ext").write_text("subjectAltName=DNS:example.test\nbasicConstraints=critical,CA:TRUE\n")
        openssl("x509", "-req", "-in", kind + ".csr", "-signkey", kind + ".key", "-not_before", "20260101000000Z", "-not_after", "20360101000000Z",
                "-extfile", "ext", "-out", kind + ".pem")
        openssl("x509", "-in", kind + ".pem", "-outform", "DER", "-out", kind + ".der")
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        found = list(pool.map(record, enumerate(SESSIONS)))

    def part(content):
        return len(content).to_bytes(4, "little") + content

    (HERE / "sitzungen.bin").write_bytes(part(NOW.to_bytes(8, "little")) + b"".join(part(one[0].encode()) + file for one, file in zip(SESSIONS, found)))
