//! Finds communities by following references, breadth first. Each community is
//! visited once, so loops end by themselves.

use crate::{RecordId, record::Genesis};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet, VecDeque},
    future::Future,
};

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_depth: u32,
    pub max_communities: usize,
    pub max_references: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { max_depth: 3, max_communities: 200, max_references: 64 }
    }
}

/// A community's founding record and its top references, already checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub genesis: Genesis,
    pub references: Vec<Link>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub community: RecordId,
    pub label: String,
    pub hints: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Found(Genesis),
    Unreachable,
    Invalid,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub depth: u32,
    pub status: Status,
    /// The reference that led here. A start has none.
    pub link: Option<Link>,
}

#[derive(Debug, Default)]
pub struct Graph {
    pub nodes: BTreeMap<RecordId, Node>,
    pub edges: BTreeSet<(RecordId, RecordId)>,
    /// A limit was reached, so there is more to find.
    pub truncated: bool,
}

pub enum Fetched {
    Card(Card),
    Unreachable,
    Invalid,
}

/// Starts from one or more communities.
///
/// `fetch` gets a community's ID and the address hints from the reference that
/// led there. One level is fetched at a time with `at_once` requests in
/// flight, and results are used in queue order, so a slow peer cannot change
/// the outcome.
pub async fn discover<F, Fut>(
    starts: impl IntoIterator<Item = RecordId>,
    limits: Limits,
    at_once: usize,
    mut fetch: F,
) -> Graph
where
    F: FnMut(RecordId, Vec<String>) -> Fut,
    Fut: Future<Output = Fetched>,
{
    let mut graph = Graph::default();
    let mut seen = HashSet::new();
    let mut queue: VecDeque<_> =
        starts.into_iter().filter(|id| seen.insert(*id)).map(|id| (id, 0, None::<Link>)).collect();
    while let Some((_, depth, _)) = queue.front() {
        let depth = *depth;
        let mut batch = Vec::new();
        while batch.len() < at_once.max(1)
            && let Some((id, _, link)) = queue.pop_front_if(|(_, d, _)| *d == depth)
        {
            let hints = link.as_ref().map(|l| l.hints.clone()).unwrap_or_default();
            batch.push(((id, link), fetch(id, hints)));
        }
        let (visited, fetches): (Vec<_>, Vec<_>) = batch.into_iter().unzip();
        for ((id, link), fetched) in visited.into_iter().zip(join_all(fetches).await) {
            let status = match fetched {
                Fetched::Unreachable => Status::Unreachable,
                Fetched::Invalid => Status::Invalid,
                Fetched::Card(card) => {
                    for next in card.references.into_iter().take(limits.max_references) {
                        graph.edges.insert((id, next.community));
                        if seen.contains(&next.community) {
                            continue; // a loop, or already queued
                        }
                        if depth + 1 > limits.max_depth || seen.len() >= limits.max_communities {
                            graph.truncated = true;
                            continue;
                        }
                        seen.insert(next.community);
                        queue.push_back((next.community, depth + 1, Some(next)));
                    }
                    Status::Found(card.genesis)
                }
            };
            graph.nodes.insert(id, Node { depth, status, link });
        }
    }
    graph
}

/// Polls all futures together. Small enough not to need the `futures` crate.
async fn join_all<Fut: Future>(futures: Vec<Fut>) -> Vec<Fut::Output> {
    let mut slots: Vec<_> = futures.into_iter().map(|f| (Box::pin(f), None)).collect();
    std::future::poll_fn(move |cx| {
        let mut waiting = false;
        for (future, output) in &mut slots {
            if output.is_none() {
                match future.as_mut().poll(cx) {
                    std::task::Poll::Ready(value) => *output = Some(value),
                    std::task::Poll::Pending => waiting = true,
                }
            }
        }
        if waiting {
            return std::task::Poll::Pending;
        }
        std::task::Poll::Ready(slots.iter_mut().map(|(_, output)| output.take().expect("finished")).collect())
    })
    .await
}

impl Graph {
    /// Groups of communities that lead back to each other (Tarjan's strongly
    /// connected components, written without recursion).
    pub fn loops(&self) -> Vec<Vec<RecordId>> {
        let mut next: BTreeMap<RecordId, Vec<RecordId>> = BTreeMap::new();
        for (from, to) in &self.edges {
            next.entry(*from).or_default().push(*to);
        }
        let empty = Vec::new();
        let mut order: BTreeMap<RecordId, (usize, usize)> = BTreeMap::new();
        let mut stack = Vec::new();
        let mut on_stack = HashSet::new();
        let mut found = Vec::new();
        for root in self.nodes.keys() {
            if order.contains_key(root) {
                continue;
            }
            let mut work = vec![(*root, 0)];
            while let Some((id, child)) = work.pop() {
                if child == 0 {
                    order.insert(id, (order.len(), order.len()));
                    stack.push(id);
                    on_stack.insert(id);
                }
                let children = next.get(&id).unwrap_or(&empty);
                if let Some(to) = children.get(child) {
                    work.push((id, child + 1));
                    if !order.contains_key(to) {
                        work.push((*to, 0));
                    } else if on_stack.contains(to) {
                        let seen_at = order[to].0;
                        let low = &mut order.get_mut(&id).expect("visited").1;
                        *low = seen_at.min(*low);
                    }
                    continue;
                }
                let (index, low) = order[&id];
                if let Some((parent, _)) = work.last() {
                    let parent_low = &mut order.get_mut(parent).expect("visited").1;
                    *parent_low = low.min(*parent_low);
                }
                if index == low {
                    let mut group = Vec::new();
                    while let Some(member) = stack.pop() {
                        on_stack.remove(&member);
                        group.push(member);
                        if member == id {
                            break;
                        }
                    }
                    if group.len() > 1 || self.edges.contains(&(id, id)) {
                        group.sort();
                        found.push(group);
                    }
                }
            }
        }
        found
    }
}
