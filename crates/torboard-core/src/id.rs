use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fmt, str::FromStr};

macro_rules! hex_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(into = "String", try_from = "String")]
        pub struct $name(pub [u8; 32]);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&hex::encode(self.0))
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&hex::encode(&self.0[..4]))
            }
        }

        impl FromStr for $name {
            type Err = &'static str;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                let mut bytes = [0; 32];
                hex::decode_to_slice(s, &mut bytes).map_err(|_| "expected 64 hex digits")?;
                Ok(Self(bytes))
            }
        }

        impl TryFrom<String> for $name {
            type Error = &'static str;
            fn try_from(s: String) -> Result<Self, Self::Error> {
                s.parse()
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> String {
                id.to_string()
            }
        }
    };
}

hex_id!(
    /// A SHA-256 hash. Names a record, a community (the hash of its founding
    /// record), a body or a segment file.
    RecordId
);
hex_id!(
    /// An account: an Ed25519 public key.
    AccountId
);

impl AccountId {
    /// Shown beside a nickname so that a copied nickname does not pass as the
    /// original. 64 bits, because 32 could be matched by trying keys for a few
    /// minutes.
    pub fn tag(&self) -> String {
        let h = hex::encode(&self.0[..8]);
        format!("{}-{}-{}-{}", &h[..4], &h[4..8], &h[8..12], &h[12..])
    }
}

/// SHA-256 of a label, a zero byte and the data. The label keeps a hash made
/// for one purpose from being valid for another.
pub fn hash(label: &str, data: &[u8]) -> [u8; 32] {
    Sha256::new().chain_update(label).chain_update([0]).chain_update(data).finalize().into()
}

/// Plain SHA-256, as `sha256sum` prints it.
pub fn sha256(data: &[u8]) -> RecordId {
    RecordId(Sha256::digest(data).into())
}
