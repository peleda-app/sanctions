use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{CoreError, Identifier};

/// Number of range buckets: keys are grouped by their first 16 bits.
pub const BUCKETS: usize = 1 << 16;

/// The lookup key of an identifier: `SHA-256(kind || 0x00 || normalized value)`.
///
/// The same identifier gives the same key on every client and server. A client asking the range
/// API sends only [`Key::prefix`]; the full key never leaves it. Serialized as 64 lowercase hex
/// characters.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Key([u8; 32]);

impl Key {
    /// The key of an identifier.
    pub fn of(identifier: &Identifier) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(identifier.kind().as_str().as_bytes());
        hasher.update([0]);
        hasher.update(identifier.value().as_bytes());
        Key(hasher.finalize().into())
    }

    /// The key of an exact name key (normalized, sorted tokens): `SHA-256("name" || 0x00 || key)`.
    pub fn of_name(name_key: &str) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(b"name\0");
        hasher.update(name_key.as_bytes());
        Key(hasher.finalize().into())
    }

    /// The raw bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Builds a key from raw bytes, such as a snapshot's key table.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Key(bytes)
    }

    /// The range bucket: the first 16 bits, big-endian, below [`BUCKETS`].
    pub fn bucket(&self) -> u16 {
        u16::from_be_bytes([self.0[0], self.0[1]])
    }

    /// The bucket as the 4 lowercase hex characters a client sends to the range API.
    pub fn prefix(&self) -> String {
        format!("{:04x}", self.bucket())
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Key({self})")
    }
}

impl FromStr for Key {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.as_bytes();
        if s.len() != 64 {
            return Err(CoreError::InvalidKey);
        }
        let mut out = [0u8; 32];
        for (i, pair) in s.as_chunks::<2>().0.iter().enumerate() {
            let hi = hex_digit(pair[0]).ok_or(CoreError::InvalidKey)?;
            let lo = hex_digit(pair[1]).ok_or(CoreError::InvalidKey)?;
            out[i] = hi << 4 | lo;
        }
        Ok(Key(out))
    }
}

fn hex_digit(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

impl TryFrom<String> for Key {
    type Error = CoreError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<Key> for String {
    fn from(value: Key) -> Self {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_is_sha256_of_kind_nul_value() {
        let id = Identifier::email("jane@example.com").unwrap();
        let mut h = Sha256::new();
        h.update(b"email\0jane@example.com");
        let expected: [u8; 32] = h.finalize().into();
        assert_eq!(Key::of(&id).as_bytes(), &expected);
    }

    #[test]
    fn spellings_share_a_key_and_kinds_do_not() {
        let a = Key::of(&Identifier::domain("https://www.Example.org/x").unwrap());
        let b = Key::of(&Identifier::domain("example.org").unwrap());
        assert_eq!(a, b);
        let e = Key::of(&Identifier::email("a@example.org").unwrap());
        assert_ne!(a, e);
    }

    #[test]
    fn hex_round_trip_and_prefix() {
        let k = Key::of(&Identifier::bic("EXAMPL2A").unwrap());
        let s = k.to_string();
        assert_eq!(s.len(), 64);
        assert_eq!(s.parse::<Key>().unwrap(), k);
        assert_eq!(s.to_uppercase().parse::<Key>().unwrap(), k);
        assert_eq!(k.prefix(), s[..4]);
        assert_eq!(u16::from_str_radix(&k.prefix(), 16).unwrap(), k.bucket());
        let json = serde_json::to_string(&k).unwrap();
        assert_eq!(serde_json::from_str::<Key>(&json).unwrap(), k);
        assert!("zz".repeat(32).parse::<Key>().is_err());
        assert!("ab".parse::<Key>().is_err());
    }
}
