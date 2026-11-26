use std::{fmt, str::FromStr};

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

use crate::{SnapshotError, hex};

/// An ed25519 signing key. Shown as `SecretKey(..)` in debug output, never as its bytes.
#[derive(Clone)]
pub struct SecretKey(SigningKey);

/// An ed25519 public key, 64 lowercase hex characters in text form.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PublicKey(VerifyingKey);

impl SecretKey {
    /// The key derived from 32 random bytes the caller provides.
    pub fn from_seed(seed: [u8; 32]) -> Self {
        SecretKey(SigningKey::from_bytes(&seed))
    }

    /// The 32 seed bytes as hex, for storing the key.
    pub fn to_hex(&self) -> String {
        hex(&self.0.to_bytes())
    }

    /// Reads a key stored by [`SecretKey::to_hex`]; whitespace around it is ignored.
    pub fn from_hex(s: &str) -> Result<Self, SnapshotError> {
        Ok(SecretKey::from_seed(unhex::<32>(s.trim())?))
    }

    /// The matching public key.
    pub fn public(&self) -> PublicKey {
        PublicKey(self.0.verifying_key())
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey(..)")
    }
}

impl fmt::Display for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex(&self.0.to_bytes()))
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PublicKey({self})")
    }
}

impl FromStr for PublicKey {
    type Err = SnapshotError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        VerifyingKey::from_bytes(&unhex::<32>(s.trim())?)
            .map(PublicKey)
            .map_err(|_| SnapshotError::InvalidKey)
    }
}

fn unhex<const N: usize>(s: &str) -> Result<[u8; N], SnapshotError> {
    let b = s.as_bytes();
    if b.len() != N * 2 {
        return Err(SnapshotError::InvalidKey);
    }
    let mut out = [0u8; N];
    for (i, pair) in b.as_chunks::<2>().0.iter().enumerate() {
        let s = std::str::from_utf8(pair).map_err(|_| SnapshotError::InvalidKey)?;
        out[i] = u8::from_str_radix(s, 16).map_err(|_| SnapshotError::InvalidKey)?;
    }
    Ok(out)
}

pub(crate) fn seal(kind: &str, body: &[u8], key: Option<&SecretKey>) -> Vec<u8> {
    let sig = match key {
        Some(k) => format!("ed25519 {}", hex(&k.0.sign(body).to_bytes())),
        None => "unsigned".to_string(),
    };
    let mut out = format!("sanctions-{kind}/{}\n{sig}\n", crate::FORMAT).into_bytes();
    out.extend_from_slice(body);
    out
}

pub(crate) fn unseal<'a>(
    kind: &str,
    bytes: &'a [u8],
    trusted: Option<&PublicKey>,
) -> Result<&'a [u8], SnapshotError> {
    let malformed = |what: &str| SnapshotError::Malformed(what.to_string());
    let mut lines = bytes.splitn(3, |b| *b == b'\n');
    let header = lines.next().ok_or_else(|| malformed("empty"))?;
    if header != format!("sanctions-{kind}/{}", crate::FORMAT).as_bytes() {
        return Err(malformed("unknown header"));
    }
    let sig_line = lines.next().ok_or_else(|| malformed("no signature line"))?;
    let body = lines.next().ok_or_else(|| malformed("no body"))?;
    let Some(key) = trusted else {
        return Ok(body);
    };
    let sig_hex = sig_line
        .strip_prefix(b"ed25519 ")
        .ok_or(SnapshotError::BadSignature)?;
    let sig_hex = std::str::from_utf8(sig_hex).map_err(|_| SnapshotError::BadSignature)?;
    let sig =
        Signature::from_bytes(&unhex::<64>(sig_hex).map_err(|_| SnapshotError::BadSignature)?);
    key.0
        .verify_strict(body, &sig)
        .map_err(|_| SnapshotError::BadSignature)?;
    Ok(body)
}
