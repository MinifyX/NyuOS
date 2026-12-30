// SPDX-License-Identifier: GPL-2.0-or-later
include!("../version.rs");

/// Wie bei Windows gibt es alles aus `bcrypt` auch hier. Der Lader folgt dem Verweis, eigene Funktionen sind es nicht.
const FORWARDED: &[&str] = &[
    "BCryptCloseAlgorithmProvider", "BCryptCreateHash", "BCryptDecrypt", "BCryptDeriveKey", "BCryptDeriveKeyPBKDF2", "BCryptDestroyHash",
    "BCryptDestroyKey", "BCryptDestroySecret", "BCryptDuplicateHash", "BCryptDuplicateKey", "BCryptEncrypt", "BCryptEnumAlgorithms",
    "BCryptExportKey", "BCryptFinalizeKeyPair", "BCryptFinishHash", "BCryptFreeBuffer", "BCryptGenRandom", "BCryptGenerateKeyPair",
    "BCryptGenerateSymmetricKey", "BCryptGetFipsAlgorithmMode", "BCryptGetProperty", "BCryptHash", "BCryptHashData", "BCryptImportKey",
    "BCryptImportKeyPair", "BCryptKeyDerivation", "BCryptOpenAlgorithmProvider", "BCryptSecretAgreement", "BCryptSetProperty", "BCryptSignHash",
    "BCryptVerifySignature",
];

fn main() {
    version();
    for name in FORWARDED {
        println!("cargo:rustc-link-arg=/EXPORT:{name}=bcrypt.{name}");
    }
    println!("cargo:rustc-link-arg=/NOENTRY");
}
