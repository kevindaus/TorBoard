//! The rules of TorBoard: record format, signatures, posting cost, community
//! state and graph discovery. Nothing here touches the network or the disk, and
//! the same records always produce the same forum.

pub mod account;
pub mod canonical;
pub mod community;
pub mod discover;
pub mod id;
pub mod manifest;
pub mod plain;
pub mod record;
pub mod time;
pub mod work;

pub use account::Account;
pub use community::{Community, Outcome};
pub use id::{AccountId, RecordId};
pub use plain::{plain, plain_name};
pub use record::{Body, Kind, Record};
pub use time::Time;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("not valid JSON: {0}")]
    Json(String),
    #[error("not in canonical form")]
    NotCanonical,
    #[error("too large: {0} bytes")]
    TooLarge(usize),
    #[error("unsupported version {0}")]
    Version(u32),
    #[error("{0}")]
    Invalid(&'static str),
    #[error("belongs to another community")]
    WrongCommunity,
    #[error("signature does not match")]
    Signature,
    #[error("body does not match its hash")]
    BodyHash,
    #[error("puzzle not solved, or too easy")]
    Work,
    #[error("invalid recovery phrase")]
    Phrase,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
