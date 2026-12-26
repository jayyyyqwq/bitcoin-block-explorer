use std::{fmt, str::FromStr};

use serde::{Serialize, Serializer};
use sha2::{Digest, Sha256};

use crate::{hex, DecodeError};

/// A 32-byte hash, stored in the order it appears inside transactions and
/// blocks. Bitcoin displays these hashes backwards, and so does `Display`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct Hash32(pub [u8; 32]);

impl fmt::Display for Hash32 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut reversed = self.0;
        reversed.reverse();
        f.write_str(&hex::encode(&reversed))
    }
}

impl FromStr for Hash32 {
    type Err = DecodeError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut bytes = hex::decode(text)?;
        bytes.reverse();
        bytes
            .try_into()
            .map(Self)
            .map_err(|bytes: Vec<u8>| DecodeError::UnexpectedEnd {
                offset: bytes.len(),
                needed: 32usize.saturating_sub(bytes.len()),
            })
    }
}

impl Serialize for Hash32 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// SHA-256 applied twice to the given pieces joined together.
pub fn sha256d(pieces: &[&[u8]]) -> Hash32 {
    let mut first = Sha256::new();
    for piece in pieces {
        first.update(piece);
    }
    Hash32(Sha256::digest(first.finalize()).into())
}
