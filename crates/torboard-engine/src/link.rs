use std::{fmt, str::FromStr};
use torboard_core::RecordId;
use torboard_net::Address;

/// What people share to invite others:
/// `torboard:<community id>?peer=<address>&peer=<address>`.
#[derive(Debug, Clone, PartialEq)]
pub struct CommunityLink {
    pub community: RecordId,
    pub peers: Vec<Address>,
}

impl fmt::Display for CommunityLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "torboard:{}", self.community)?;
        for (n, peer) in self.peers.iter().enumerate() {
            write!(f, "{}peer={peer}", if n == 0 { '?' } else { '&' })?;
        }
        Ok(())
    }
}

impl FromStr for CommunityLink {
    type Err = String;

    /// Also accepts a bare community ID.
    fn from_str(s: &str) -> Result<Self, String> {
        let (id, query) = s.strip_prefix("torboard:").unwrap_or(s).split_once('?').unwrap_or((s, ""));
        let id = id.strip_prefix("torboard:").unwrap_or(id);
        let peers = query.split('&').filter_map(|part| part.strip_prefix("peer="));
        Ok(Self {
            community: id.parse()?,
            peers: peers.map(|p| p.parse().map_err(|e| format!("{p}: {e}"))).collect::<Result<_, _>>()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_survive_a_round_trip() {
        let id = RecordId([7; 32]);
        for link in [
            format!("torboard:{id}"),
            format!("torboard:{id}?peer=/ip4/10.0.0.1/udp/4001/quic-v1&peer=/ip4/10.0.0.2/tcp/4001"),
        ] {
            assert_eq!(link.parse::<CommunityLink>().unwrap().to_string(), link);
        }
        assert_eq!(id.to_string().parse::<CommunityLink>().unwrap().community, id);
        assert!("torboard:nonsense".parse::<CommunityLink>().is_err());
    }
}
