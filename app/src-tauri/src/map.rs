//! The map of communities that link to each other.

use serde::Serialize;
use std::collections::HashSet;
use torboard_core::{
    RecordId,
    discover::{Graph, Status},
};
use torboard_engine::CommunityLink;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Known {
    Joined,
    /// A member who has it answered.
    Found,
    /// Nobody was asked yet, or nobody answered.
    Unreachable,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Place {
    pub id: RecordId,
    /// From the community itself, or else what the link to it says.
    pub name: String,
    pub description: String,
    /// Links away from a joined community.
    pub steps: u32,
    pub known: Known,
    /// For joining it.
    pub link: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Map {
    pub places: Vec<Place>,
    pub links: Vec<(RecordId, RecordId)>,
    /// Groups of communities that lead back to each other.
    pub loops: Vec<Vec<RecordId>>,
    /// There is more to find further away.
    pub more: bool,
}

impl Map {
    pub fn new(graph: &Graph, joined: &HashSet<RecordId>) -> Self {
        let place = |(id, node): (&RecordId, &torboard_core::discover::Node)| {
            let (name, description, known) = match &node.status {
                Status::Found(genesis) => (Some(genesis.name.clone()), genesis.description.clone(), Known::Found),
                Status::Unreachable | Status::Invalid => (None, String::new(), Known::Unreachable),
            };
            let hints = node.link.iter().flat_map(|l| &l.hints);
            let peers = hints.filter_map(|h| h.parse().ok()).collect();
            Place {
                id: *id,
                name: name.or_else(|| node.link.as_ref().map(|l| l.label.clone())).unwrap_or_default(),
                description,
                steps: node.depth,
                known: if joined.contains(id) { Known::Joined } else { known },
                link: CommunityLink { community: *id, peers }.to_string(),
            }
        };
        // Links to places beyond the limits have nowhere to point.
        let shown = |(from, to): &&(RecordId, RecordId)| graph.nodes.contains_key(from) && graph.nodes.contains_key(to);
        Self {
            places: graph.nodes.iter().map(place).collect(),
            links: graph.edges.iter().filter(shown).copied().collect(),
            loops: graph.loops(),
            more: graph.truncated,
        }
    }
}
