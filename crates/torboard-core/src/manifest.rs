//! A signed list of the history files (segments) someone holds. Nobody has to
//! trust it, because every record inside a segment is checked on its own.

use crate::{Account, AccountId, Error, RecordId, Result, Time, account, canonical, id::hash};
use serde::{Deserialize, Serialize};

pub const MAX_MANIFEST: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SegmentInfo {
    pub sha256: RecordId,
    /// BitTorrent v1 infohash, 40 hex digits.
    pub infohash: String,
    pub bytes: u64,
    pub records: u64,
    pub from: Time,
    pub to: Time,
}

impl SegmentInfo {
    pub fn file_name(&self) -> String {
        format!("{}_{}_{}.jsonl", self.from.compact(), self.to.compact(), self.sha256)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub community: RecordId,
    pub publisher: AccountId,
    pub number: u64,
    pub segments: Vec<SegmentInfo>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Signed {
    manifest: Manifest,
    signature: String,
}

impl Manifest {
    fn digest(&self) -> Result<[u8; 32]> {
        Ok(hash("torboard/1/manifest", canonical::to_string(self)?.as_bytes()))
    }

    pub fn sign(self, account: &Account) -> Result<String> {
        let signature = account.sign(&self.digest()?);
        canonical::to_string(&Signed { manifest: self, signature })
    }

    pub fn parse(line: &str) -> Result<Self> {
        if line.len() > MAX_MANIFEST {
            return Err(Error::TooLarge(line.len()));
        }
        let signed: Signed = serde_json::from_str(line).map_err(|e| Error::Json(e.to_string()))?;
        if canonical::to_string(&signed)? != line {
            return Err(Error::NotCanonical);
        }
        let hex40 = |s: &str| s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !signed.manifest.segments.iter().all(|s| hex40(&s.infohash)) {
            return Err(Error::Invalid("an infohash is not 40 hex digits"));
        }
        account::verify(&signed.manifest.publisher, &signed.manifest.digest()?, &signed.signature)?;
        Ok(signed.manifest)
    }
}
