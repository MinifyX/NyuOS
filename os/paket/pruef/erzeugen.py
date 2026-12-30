# SPDX-License-Identifier: GPL-2.0-or-later
"""Baut die Pakete für die Tests neu, mit openssl und den Werkzeugen aus dem Windows SDK (makeappx, signtool).

Die Schlüssel entstehen jedes Mal neu in einem Wegwerfordner und verschwinden danach. In den Paketen steckt nur, was hier steht."""
import glob, os, pathlib, random, re, shutil, subprocess, tempfile

HERE = pathlib.Path(__file__).resolve().parent
KIT = pathlib.Path(sorted(glob.glob(os.environ["ProgramFiles(x86)"] + r"\Windows Kits\10\bin\10.*\x64\makeappx.exe"))[-1]).parent
CONFIG = """[req]
distinguished_name=d
prompt=no
[d]
C=DE
O=NyuOS, Pruefung
CN={}
[ca]
basicConstraints=critical,CA:TRUE
keyUsage=critical,keyCertSign
[e]
basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature
extendedKeyUsage=codeSigning
"""
MANIFEST = """<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10" xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10" xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities" IgnorableNamespaces="uap rescap">
  <Identity Name="NyuOS.Pruefung" Version="1.2.3.4" Publisher="CN=NyuOS Paketpruefung, O=&quot;NyuOS, Pruefung&quot;, C=DE" ProcessorArchitecture="{}"/>
  <Properties><DisplayName>Prüfung</DisplayName><PublisherDisplayName>NyuOS</PublisherDisplayName><Logo>Logo.png</Logo></Properties>
  <Resources><Resource Language="de-de"/></Resources>
  <Dependencies><TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.17763.0" MaxVersionTested="10.0.26100.0"/></Dependencies>
  <Capabilities><Capability Name="internetClient"/><rescap:Capability Name="runFullTrust"/></Capabilities>
  <Applications><Application Id="App" Executable="Programm.exe" EntryPoint="Windows.FullTrustApplication"><uap:VisualElements DisplayName="Prüfung" Description="Nur ein Test" BackgroundColor="transparent" Square150x150Logo="Logo.png" Square44x44Logo="Logo.png"/></Application></Applications>
</Package>
"""


# Eine neuere Fassung, die eine Laufzeit braucht, und diese Laufzeit
NEWER = MANIFEST.replace('Version="1.2.3.4"', 'Version="1.3.0.0"').replace("</Dependencies>", '<PackageDependency Name="NyuOS.Rahmen" MinVersion="2.0.0.0" Publisher="CN=NyuOS Paketpruefung, O=&quot;NyuOS, Pruefung&quot;, C=DE"/></Dependencies>')
FRAME = re.sub("  <(Capabilities|Applications)>.*\n", "", MANIFEST).replace("NyuOS.Pruefung", "NyuOS.Rahmen").replace("1.2.3.4", "2.1.0.0").replace("<Properties>", "<Properties><Framework>true</Framework>")


def run(*command, **more):
    subprocess.run([str(part) for part in command], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT, **more)


def fill(folder, architecture, manifest=MANIFEST):
    (folder / "Unter").mkdir(parents=True)
    (folder / "AppxManifest.xml").write_text(manifest.format(architecture), encoding="utf-8", newline="\n")
    (folder / "Programm.exe").write_bytes(b"kein Programm, nur Text. " * 8000)
    (folder / "Unter" / "Größe mit Leerzeichen & Prozent %20.txt").write_bytes(b"hallo")
    (folder / "leer.txt").write_bytes(b"")
    random.seed(1)
    (folder / "Logo.png").write_bytes(bytes(random.randrange(256) for _ in range(500)))


with tempfile.TemporaryDirectory() as name:
    top = pathlib.Path(name)
    for who in ("NyuOS Pruefwurzel", "NyuOS Paketpruefung"):
        (top / f"{who[6:]}.cnf").write_text(CONFIG.format(who))
    root, own = top / "Pruefwurzel.cnf", top / "Paketpruefung.cnf"
    run("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", top / "w.key", "-out", top / "w.pem", "-days", 7300, "-config", root, "-extensions", "ca", "-sha256")
    run("openssl", "req", "-newkey", "rsa:2048", "-nodes", "-keyout", top / "e.key", "-out", top / "e.csr", "-config", own)
    run("openssl", "x509", "-req", "-in", top / "e.csr", "-CA", top / "w.pem", "-CAkey", top / "w.key", "-CAcreateserial", "-days", 7300, "-sha256", "-extfile", own, "-extensions", "e", "-out", top / "e.pem")
    run("openssl", "pkcs12", "-export", "-inkey", top / "e.key", "-in", top / "e.pem", "-certfile", top / "w.pem", "-passout", "pass:", "-out", top / "e.pfx")
    run("openssl", "x509", "-in", top / "w.pem", "-outform", "DER", "-out", top / "w.der")
    whole = (top / "w.der").read_bytes()
    (HERE / "wurzel.bin").write_bytes(len(whole).to_bytes(4, "little") + whole)
    (top / "teile").mkdir()
    for architecture in ("x64", "x86"):
        fill(top / architecture, architecture)
        run(KIT / "makeappx.exe", "pack", "/o", "/d", top / architecture, "/p", top / "teile" / f"{architecture}.msix")
    run(KIT / "makeappx.exe", "pack", "/o", "/h", "SHA512", "/d", top / "x64", "/p", HERE / "lang.msix")
    run(KIT / "makeappx.exe", "bundle", "/o", "/d", top / "teile", "/bv", "1.2.3.4", "/p", HERE / "bund.msixbundle")
    shutil.copy(top / "teile" / "x64.msix", HERE / "ohne.msix")
    shutil.copy(top / "teile" / "x64.msix", HERE / "gut.msix")
    for name, manifest in (("neu", NEWER), ("rahmen", FRAME)):
        fill(top / name, "x64", manifest)
        (top / name / "leer.txt").unlink()
        (top / name / "Unter" / name).mkdir()
        (top / name / "Unter" / name / "tief.txt").write_bytes(name.encode())
        run(KIT / "makeappx.exe", "pack", "/o", "/d", top / name, "/p", HERE / f"{name}.msix")
    for kind, files in (("SHA256", ("gut.msix", "neu.msix", "rahmen.msix", "bund.msixbundle")), ("SHA512", ("lang.msix",))):
        run(KIT / "signtool.exe", "sign", "/fd", kind, "/f", top / "e.pfx", *(HERE / file for file in files))
