//! Stable channel. The signed message binds both Windows packages and their
//! version. Never accept an executable URL or command from the release feed.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Security::Cryptography::*;

pub(super) const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub(super) const FEED: &str =
    "https://github.com/dormonf/Silicon/releases/latest/download/Silicon-Update.json";
pub(super) const LIMIT: usize = 64 * 1024 * 1024;
const INVALID: &str = "Silicon could not verify this update. Nothing was installed.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub version: String,
    msi: String,
    zip: String,
    signature: String,
}

fn version(input: &str) -> Result<[u16; 3], String> {
    let mut parts = input.split('.');
    let mut tuple = [0; 3];
    for field in &mut tuple {
        let part = parts.next().ok_or(INVALID)?;
        *field = part.parse().map_err(|_| INVALID)?;
        if part != field.to_string() {
            return Err(INVALID.into());
        }
    }
    if parts.next().is_some() || tuple[0] > 255 || tuple[1] > 255 {
        return Err(INVALID.into());
    }
    Ok(tuple)
}

fn verify(key: &[u8], text: &[u8], signature: &[u8]) -> bool {
    if signature.len() != 64 || key.len() != 72 {
        return false;
    }
    let hash = Sha256::digest(text);
    unsafe {
        let mut provider = null_mut();
        if BCryptOpenAlgorithmProvider(&mut provider, BCRYPT_ECDSA_P256_ALGORITHM, null(), 0) < 0 {
            return false;
        }
        let mut handle = null_mut();
        let imported = BCryptImportKeyPair(
            provider,
            null_mut(),
            BCRYPT_ECCPUBLIC_BLOB,
            &mut handle,
            key.as_ptr(),
            key.len() as u32,
            0,
        );
        let valid = if imported >= 0 {
            let status = BCryptVerifySignature(
                handle,
                null(),
                hash.as_ptr(),
                32,
                signature.as_ptr(),
                signature.len() as u32,
                0,
            );
            BCryptDestroyKey(handle);
            status == 0
        } else {
            false
        };
        BCryptCloseAlgorithmProvider(provider, 0);
        valid
    }
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let manifest: Self = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        version(&manifest.version)?;
        for hash in [&manifest.msi, &manifest.zip] {
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(INVALID.into());
            }
        }
        let body = format!(
            "Silicon Windows x64 stable\n{}\n{}\n{}\n",
            manifest.version, manifest.msi, manifest.zip
        );
        let public = STANDARD
            .decode(include_str!("public-key.txt").trim())
            .map_err(|_| INVALID)?;
        let sig = STANDARD.decode(&manifest.signature).map_err(|_| INVALID)?;
        if !verify(&public, body.as_bytes(), &sig) {
            return Err(INVALID.into());
        }
        Ok(manifest)
    }

    pub fn newer(&self) -> Result<bool, String> {
        Ok(version(&self.version)? > version(CURRENT)?)
    }

    pub fn url(&self, msi: bool) -> String {
        let extension = if msi { "msi" } else { "zip" };
        format!("https://github.com/dormonf/Silicon/releases/download/v{}/Silicon-Windows-x64.{extension}",self.version)
    }

    pub fn check(&self, bytes: &[u8], msi: bool) -> Result<(), String> {
        let expected = if msi { &self.msi } else { &self.zip };
        if bytes.is_empty()
            || bytes.len() > LIMIT
            || &format!("{:x}", Sha256::digest(bytes)) != expected
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_numeric_versions_only() {
        assert!(version("1.10.0").unwrap() > version("1.9.9").unwrap());
        for v in [
            "",
            "1.2",
            "0.1.2.3",
            "1.2.3-rc1",
            "1.2.+3",
            "1.02.3",
            "1.0.65536",
            "256.0.0",
            "1.0.0/other",
        ] {
            assert!(version(v).is_err(), "{v}");
        }
    }
    #[test]
    fn reject_untrusted_manifests_and_substitution() {
        let bytes = b"test";
        let hash = format!("{:x}", Sha256::digest(bytes));
        let doc = serde_json::json!({"version":"1.0.0","msi":hash,"zip":"0".repeat(64),"signature":STANDARD.encode([0;64])});
        assert!(Manifest::parse(doc.to_string().as_bytes()).is_err());
        let mut m: Manifest = serde_json::from_value(doc).unwrap();
        assert!(!m.newer().unwrap());
        m.version = CURRENT.to_owned();
        assert!(!m.newer().unwrap());
        assert!(m.check(bytes, true).is_ok());
        assert!(m.check(bytes, false).is_err());
        assert!(m.check(b"altered", true).is_err());
    }
    #[test]
    #[ignore = "Hosted release network check only"]
    fn real_github_release_redirect() {
        let text = super::super::http::get(
            "https://github.com/dormonf/Silicon/releases/download/v1.0.0/SHA256SUMS.txt",
            4096,
        )
        .unwrap();
        assert!(String::from_utf8(text)
            .unwrap()
            .contains("3d30af74f88731130ef473e3b8e0d17c27468c0e75c3f3c64022a3c2ec6892cf"));
    }
}
