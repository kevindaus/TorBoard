use std::{
    collections::HashMap,
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};
use torboard_core::{
    AccountId, RecordId,
    discover::{Card, Fetched, Graph, Limits, Link, Status, discover},
    record::Genesis,
};

fn id(n: u32) -> RecordId {
    let mut bytes = [0; 32];
    bytes[..4].copy_from_slice(&n.to_be_bytes());
    RecordId(bytes)
}

fn card(links: &[u32]) -> Card {
    let genesis = Genesis {
        name: "c".into(),
        description: "".into(),
        founder: AccountId([0; 32]),
        post_seconds: 0,
        join_minutes: 0,
        new_account_posts_per_day: 10,
        forked_from: None,
        nonce: "n".into(),
    };
    let link = |n: &u32| Link { community: id(*n), label: "x".into(), hints: vec![] };
    Card { genesis, references: links.iter().map(link).collect() }
}

/// Runs a discovery and checks that nothing is fetched twice.
fn run(map: &HashMap<u32, Vec<u32>>, limits: Limits) -> (Graph, usize) {
    let mut fetched = Vec::new();
    let task = discover([id(0)], limits, 8, |at, _| {
        assert!(!fetched.contains(&at), "fetched twice");
        fetched.push(at);
        let n = u32::from_be_bytes(at.0[..4].try_into().unwrap());
        std::future::ready(map.get(&n).map_or(Fetched::Unreachable, |links| Fetched::Card(card(links))))
    });
    let mut task = pin!(task);
    let Poll::Ready(graph) = task.as_mut().poll(&mut Context::from_waker(Waker::noop())) else { panic!() };
    let count = graph.nodes.len();
    (graph, count)
}

#[test]
fn a_loop_of_three_ends() {
    let (graph, _) = run(&HashMap::from([(0, vec![1]), (1, vec![2]), (2, vec![0])]), Limits::default());
    assert_eq!((graph.nodes.len(), graph.edges.len(), graph.truncated), (3, 3, false));
    assert_eq!(graph.loops(), vec![vec![id(0), id(1), id(2)]]);
}

#[test]
fn self_links_and_missing_communities_are_handled() {
    let (graph, _) = run(&HashMap::from([(0, vec![0, 1, 1])]), Limits::default());
    assert_eq!(graph.nodes[&id(1)].status, Status::Unreachable);
    assert_eq!((graph.edges.len(), graph.loops()), (2, vec![vec![id(0)]]));
}

#[test]
fn random_graphs_stay_within_limits() {
    let mut state = 42u64;
    let mut random = |below: u64| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) % below
    };
    for _ in 0..3000 {
        let size = 1 + random(400) as u32;
        let map =
            (0..size).map(|n| (n, (0..random(9)).map(|_| random(u64::from(size) + 5) as u32).collect())).collect();
        let limits =
            Limits { max_depth: random(6) as u32, max_communities: 1 + random(60) as usize, max_references: 6 };
        let (graph, count) = run(&map, limits);
        assert!(count <= limits.max_communities);
        assert!(graph.nodes.values().all(|n| n.depth <= limits.max_depth));
        graph.loops();
    }
}
