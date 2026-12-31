//! Which listings this peer holds for others: who says they are a member of
//! what. Anybody can list themselves, so no home may crowd out the rest.

use crate::home_of;
use std::{
    collections::{BTreeMap, HashMap},
    hash::Hash,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    time::{Duration, Instant},
};

/// Listed under one key. An answer has room for no more.
pub const MAX_PER_KEY: usize = 20;
/// Listings in total.
pub const MAX_LISTINGS: usize = 4096;
/// From one home, enough for a hundred communities.
const MAX_PER_HOME: usize = 256;
/// Peers list themselves again every five minutes, so one that is older has
/// left or gone offline.
pub const LISTED_FOR: Duration = Duration::from_secs(30 * 60);

/// Homes that are close to each other on the internet, and so more likely to
/// have the same owner.
fn neighbourhood(ip: IpAddr) -> IpAddr {
    match home_of(ip) {
        IpAddr::V4(ip) => Ipv4Addr::from_bits(ip.to_bits() >> 16 << 16).into(),
        IpAddr::V6(ip) => Ipv6Addr::from_bits(ip.to_bits() >> 96 << 96).into(),
    }
}

/// The newest from the most crowded home, or among equal ones the most crowded
/// neighbourhood. Relayed ones count as one home, since nothing more is known
/// about them, but only a quarter: many may be honest.
pub fn most_crowded<Id: Ord + Copy>(places: &[(Id, Option<IpAddr>)]) -> Option<Id> {
    let mut homes = HashMap::<_, usize>::new();
    let mut neighbourhoods = HashMap::<_, usize>::new();
    for (_, ip) in places {
        *homes.entry(ip.map(home_of)).or_default() += 1;
        *neighbourhoods.entry(ip.map(neighbourhood)).or_default() += 1;
    }
    let share = |ip: Option<IpAddr>, count: usize| if ip.is_some() { count } else { count.div_ceil(4) };
    let crowd =
        |ip: Option<IpAddr>| (share(ip, homes[&ip.map(home_of)]), share(ip, neighbourhoods[&ip.map(neighbourhood)]));
    places.iter().max_by_key(|(id, ip)| (crowd(*ip), *id)).map(|(id, _)| *id)
}

struct Listing<Key, Peer> {
    key: Key,
    peer: Peer,
    ip: Option<IpAddr>,
    seen: Instant,
}

/// The oldest have the lowest number.
pub struct Listings<Key, Peer> {
    next: u64,
    held: BTreeMap<u64, Listing<Key, Peer>>,
}

impl<Key: Eq + Hash + Clone, Peer: Eq + Copy> Listings<Key, Peer> {
    pub fn new() -> Self {
        Self { next: 0, held: BTreeMap::new() }
    }

    /// Whether to hold a new listing, and which ones to drop for it.
    pub fn admit(&mut self, key: &Key, peer: Peer, ip: Option<IpAddr>, now: Instant) -> (bool, Vec<(Key, Peer)>) {
        let mut dropped = Vec::new();
        if let Some(known) = self.held.values_mut().find(|l| l.peer == peer && l.key == *key) {
            (known.ip, known.seen) = (ip, now);
            return (true, dropped);
        }
        self.held.retain(|_, l| {
            let fresh = now.duration_since(l.seen) < LISTED_FOR;
            if !fresh {
                dropped.push((l.key.clone(), l.peer));
            }
            fresh
        });
        if ip.is_some() && self.held.values().filter(|l| l.ip.map(home_of) == ip.map(home_of)).count() >= MAX_PER_HOME {
            return (false, dropped);
        }
        let new = self.next;
        self.next += 1;
        self.held.insert(new, Listing { key: key.clone(), peer, ip, seen: now });
        let mut trim = |most: usize, counts: &dyn Fn(&Listing<Key, Peer>) -> bool| {
            let places: Vec<_> = self.held.iter().filter(|(_, l)| counts(l)).map(|(id, l)| (*id, l.ip)).collect();
            if places.len() > most
                && let Some(out) = most_crowded(&places).and_then(|id| self.held.remove(&id))
            {
                dropped.push((out.key, out.peer));
            }
        };
        trim(MAX_PER_KEY, &|l| l.key == *key);
        trim(MAX_LISTINGS, &|_| true);
        // The new one itself may have been the one too many.
        dropped.retain(|(k, p)| !(k == key && *p == peer));
        (self.held.contains_key(&new), dropped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(ips: &[&str]) -> Vec<(usize, Option<IpAddr>)> {
        ips.iter().map(|ip| ip.parse().ok()).enumerate().collect()
    }

    #[test]
    fn the_crowd_makes_room_first() {
        let chosen = |ips: &[&str]| most_crowded(&places(ips));
        assert_eq!(chosen(&[]), None);
        // Most from one home, and the newest of those.
        assert_eq!(chosen(&["10.0.0.1", "10.0.0.2", "10.0.0.2", "10.0.0.3"]), Some(2));
        // Equal homes, but two are close to each other.
        assert_eq!(chosen(&["10.1.0.1", "10.2.0.1", "10.2.7.1", "10.3.0.1"]), Some(2));
        // One IPv6 home can use many addresses.
        assert_eq!(chosen(&["2001:db8::1", "2001:db8::2", "10.0.0.1"]), Some(1));
        // Four relayed ones weigh as much as one that is not.
        assert_eq!(chosen(&["10.0.0.1", "10.0.0.1", "relay", "relay", "relay", "relay"]), Some(1));
        assert_eq!(chosen(&["10.0.0.1", "relay", "relay", "relay", "relay", "relay"]), Some(5));
    }

    #[test]
    fn a_home_with_many_names_leaves_room_for_real_members() {
        let now = Instant::now();
        let mut listings = Listings::new();
        let evil = "10.0.0.1".parse().ok();
        for peer in 0..100 {
            listings.admit(&"coffee", peer, evil, now);
        }
        assert_eq!(listings.held.len(), MAX_PER_KEY);
        // Each real member takes the place of a false one.
        for peer in 200..210u8 {
            let (held, dropped) = listings.admit(&"coffee", peer, format!("10.9.0.{peer}").parse().ok(), now);
            assert!(held);
            assert!(matches!(dropped[..], [("coffee", 0..100)]), "{dropped:?}");
        }
        // And the false ones cannot take it back.
        assert_eq!(listings.admit(&"coffee", 101, evil, now), (false, vec![]));
        assert_eq!(listings.held.len(), MAX_PER_KEY);
        // Listing again changes nothing.
        assert_eq!(listings.admit(&"coffee", 200, "10.9.0.200".parse().ok(), now), (true, vec![]));
    }

    #[test]
    fn made_up_communities_leave_room_for_real_ones() {
        let now = Instant::now();
        let mut listings = Listings::new();
        for n in 0..4500u32 {
            let ip = Ipv4Addr::from(0x0a00_0000 | (n / 250)).into();
            listings.admit(&n, n, Some(ip), now);
        }
        assert_eq!(listings.held.len(), MAX_LISTINGS);
        let (held, dropped) = listings.admit(&9999, 9999, "10.9.0.1".parse().ok(), now);
        assert!(held && dropped.len() == 1);
        // One home reaches its own limit long before that.
        let mut listings = Listings::new();
        let held = (0..1000).filter(|n| listings.admit(n, *n, "10.0.0.1".parse().ok(), now).0).count();
        assert_eq!(held, MAX_PER_HOME);
        // Those who left make room.
        let (held, dropped) = listings.admit(&5000, 5000, "10.0.0.1".parse().ok(), now + LISTED_FOR);
        assert!(held && dropped.len() == MAX_PER_HOME);
    }
}
