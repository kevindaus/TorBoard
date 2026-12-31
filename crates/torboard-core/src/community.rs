//! One community's records and what follows from them.

use crate::{
    Account, AccountId, Body, Error, Kind, Record, RecordId, Result, Time, plain,
    record::{Blocklist, Draft, Genesis, MainTopic, Reference},
    time::DAY,
    work::EFFORT_PER_SECOND,
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    sync::{Arc, atomic::AtomicBool},
};

/// How far ahead of this computer's clock a record may be dated.
pub const MAX_AHEAD: i64 = 10 * 60;
/// Room for records whose predecessor has not arrived yet.
pub const MAX_WAITING: usize = 16 * 1024 * 1024;
/// Active references one account can have in a community.
pub const MAX_REFERENCES: usize = 16;

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Accepted, along with any waiting records it unblocked.
    Added(Vec<Arc<Record>>),
    Known,
    /// The author's previous record has not arrived yet.
    Waiting(RecordId),
    /// Dated too far ahead. It can be offered again later.
    Early,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub record: Arc<Record>,
    /// The text of the latest edit, or the original.
    pub text: String,
    pub edited: bool,
    pub retracted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Thread {
    pub topic: Message,
    pub replies: Vec<Message>,
}

/// Two spellings of a main topic's name are the same if this is.
pub fn same_name(name: &str) -> String {
    plain(name).to_lowercase()
}

pub struct Community {
    pub id: RecordId,
    pub genesis: Genesis,
    records: HashMap<RecordId, Arc<Record>>,
    ordered: BTreeSet<(Time, RecordId)>,
    chains: HashMap<AccountId, BTreeMap<u64, Vec<RecordId>>>,
    /// Keyed by the missing record.
    waiting: HashMap<RecordId, Vec<Arc<Record>>>,
    waiting_order: VecDeque<(RecordId, RecordId)>,
    waiting_ids: HashSet<RecordId>,
    waiting_bytes: usize,
}

impl Community {
    pub fn new(genesis_line: &str) -> Result<Self> {
        let record = Record::parse(genesis_line)?;
        let Body::Genesis(genesis) = record.body.clone() else {
            return Err(Error::Invalid("this record does not found a community"));
        };
        record.check_work(join_effort(&genesis))?;
        let mut community = Self {
            id: record.id,
            genesis,
            records: HashMap::new(),
            ordered: BTreeSet::new(),
            chains: HashMap::new(),
            waiting: HashMap::new(),
            waiting_order: VecDeque::new(),
            waiting_ids: HashSet::new(),
            waiting_bytes: 0,
        };
        community.store(Arc::new(record));
        Ok(community)
    }

    /// Creates a genesis. Solving the founder's joining puzzle takes
    /// `join_minutes`.
    pub fn found(genesis: Genesis, account: &Account, now: Time, cancel: &AtomicBool) -> Result<Option<Record>> {
        let effort = join_effort(&genesis);
        Draft { community: None, number: 1, previous: None, time: now, effort }.finish(
            account,
            Body::Genesis(genesis),
            cancel,
        )
    }

    pub fn insert(&mut self, record: Record, now: Time) -> Result<Outcome> {
        if self.knows(&record.id) {
            return Ok(Outcome::Known);
        }
        self.check_alone(&record)?;
        if record.header.time.0 > now.0 + MAX_AHEAD {
            return Ok(Outcome::Early);
        }
        let record = Arc::new(record);
        if let Some(previous) = record.header.previous
            && !self.records.contains_key(&previous)
        {
            self.wait_for(previous, record);
            return Ok(Outcome::Waiting(previous));
        }
        self.check_chain(&record)?;
        self.store(record.clone());
        let mut added = vec![record];
        let mut next = 0;
        while next < added.len() {
            for child in self.take_waiting(&added[next].id) {
                // A bad child is dropped. It does not make its parent bad.
                if self.check_chain(&child).is_ok() {
                    self.store(child.clone());
                    added.push(child);
                }
            }
            next += 1;
        }
        Ok(Outcome::Added(added))
    }

    /// The checks that need no other record. Enough for block lists and
    /// references, which are useful before their author's history arrives.
    pub fn check_alone(&self, record: &Record) -> Result<()> {
        if record.header.community != Some(self.id) {
            return Err(Error::WrongCommunity);
        }
        let first = record.header.number == 1;
        record.check_work(if first { join_effort(&self.genesis) } else { post_effort(&self.genesis, 0) })
    }

    fn check_chain(&self, record: &Record) -> Result<()> {
        let Some(previous) = record.header.previous else { return Ok(()) };
        let previous = &self.records[&previous];
        if previous.author() != record.author() || previous.header.number + 1 != record.header.number {
            return Err(Error::Invalid("does not follow its author's previous record"));
        }
        if previous.header.time > record.header.time {
            return Err(Error::Invalid("dated before its author's previous record"));
        }
        let recent = self.recent_count(previous, record.header.time);
        record.check_work(post_effort(&self.genesis, recent))
    }

    /// Records this chain holds in the 24 hours before `time`, counting back
    /// from `last`. Only the record's own ancestors count, so that every peer
    /// reaches the same answer whatever else it holds.
    fn recent_count(&self, last: &Arc<Record>, time: Time) -> u64 {
        let mut count = 0;
        let mut at = Some(last);
        while let Some(record) = at
            && record.header.time.0 > time.0 - DAY
        {
            count += 1;
            at = record.header.previous.and_then(|id| self.records.get(&id));
        }
        count
    }

    fn store(&mut self, record: Arc<Record>) {
        let same_number = self.chains.entry(record.author()).or_default().entry(record.header.number).or_default();
        same_number.push(record.id);
        same_number.sort();
        self.ordered.insert(record.order());
        self.records.insert(record.id, record);
    }

    fn wait_for(&mut self, previous: RecordId, record: Arc<Record>) {
        self.waiting_bytes += record.line.len();
        self.waiting_order.push_back((previous, record.id));
        self.waiting_ids.insert(record.id);
        self.waiting.entry(previous).or_default().push(record);
        while self.waiting_bytes > MAX_WAITING
            && let Some((previous, id)) = self.waiting_order.pop_front()
        {
            if let Some(list) = self.waiting.get_mut(&previous)
                && let Some(at) = list.iter().position(|r| r.id == id)
            {
                self.waiting_bytes -= list.remove(at).line.len();
                self.waiting_ids.remove(&id);
                if list.is_empty() {
                    self.waiting.remove(&previous);
                }
            }
        }
    }

    fn take_waiting(&mut self, previous: &RecordId) -> Vec<Arc<Record>> {
        let list = self.waiting.remove(previous).unwrap_or_default();
        self.waiting_bytes -= list.iter().map(|r| r.line.len()).sum::<usize>();
        if !list.is_empty() {
            list.iter().for_each(|r| _ = self.waiting_ids.remove(&r.id));
            self.waiting_order.retain(|(p, _)| p != previous);
        }
        list
    }

    /// Fills in the number, time and cost of an account's next record.
    pub fn draft(&self, author: &AccountId, now: Time) -> Draft {
        let last =
            self.chains.get(author).and_then(|chain| chain.last_key_value()).map(|(_, ids)| &self.records[&ids[0]]);
        match last {
            None => Draft {
                community: Some(self.id),
                number: 1,
                previous: None,
                time: now,
                effort: join_effort(&self.genesis),
            },
            Some(last) => {
                let time = now.max(last.header.time);
                Draft {
                    community: Some(self.id),
                    number: last.header.number + 1,
                    previous: Some(last.id),
                    time,
                    effort: post_effort(&self.genesis, self.recent_count(last, time)),
                }
            }
        }
    }

    pub fn get(&self, id: &RecordId) -> Option<&Arc<Record>> {
        self.records.get(id)
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Held, or waiting for an earlier record.
    pub fn knows(&self, id: &RecordId) -> bool {
        self.records.contains_key(id) || self.waiting_ids.contains(id)
    }

    /// Every record, by time and then ID.
    pub fn records(&self) -> impl DoubleEndedIterator<Item = &Arc<Record>> {
        self.ordered.iter().map(|(_, id)| &self.records[id])
    }

    pub fn accounts(&self) -> impl Iterator<Item = &AccountId> {
        self.chains.keys()
    }

    /// An account's records, oldest first and never one before the record it
    /// follows. With one computer that is by number. Two computers that were
    /// apart use the same numbers, so there the time decides.
    pub fn by_author(&self, author: &AccountId) -> impl DoubleEndedIterator<Item = &Arc<Record>> {
        let ids = self.chains.get(author).into_iter().flat_map(|c| c.values().flatten());
        let mut records: Vec<_> = ids.map(|id| &self.records[id]).collect();
        records.sort_by_key(|r| age(r));
        records.into_iter()
    }

    /// Accounts that signed two records with the same number. Their owners
    /// posted from two computers, or somebody copied the key.
    pub fn split_accounts(&self) -> HashSet<AccountId> {
        let split = |c: &BTreeMap<u64, Vec<RecordId>>| c.values().any(|ids| ids.len() > 1);
        self.chains.iter().filter(|(_, c)| split(c)).map(|(a, _)| *a).collect()
    }

    /// When an account was seen to post more than it paid for, earliest first,
    /// given when each record arrived. The cost only rises along one history,
    /// so somebody could start many and pay the lowest price in each. Two are
    /// fine, since people have two computers. Each pays for its own half.
    pub fn underpaid_at(&self, account: &AccountId, arrival: impl Fn(&Record) -> Time) -> Vec<Time> {
        let split = self.chains.get(account).is_some_and(|c| c.values().any(|ids| ids.len() > 1));
        if !split {
            return Vec::new();
        }
        let records: Vec<_> = self.by_author(account).collect();
        let mut found = Vec::new();
        let mut from = 0;
        for (at, record) in records.iter().enumerate() {
            let time = record.header.time;
            while records[from].header.time.0 <= time.0 - DAY {
                from += 1;
            }
            let Some(previous) = record.header.previous.and_then(|id| self.records.get(&id)) else { continue };
            let paid = doublings(self.recent_count(previous, time));
            if doublings((at - from).div_ceil(2) as u64) > paid {
                found.push(arrival(record));
            }
        }
        found.sort();
        found
    }

    /// An account's newest block list, even if its earlier records are missing.
    pub fn blocklist(&self, publisher: &AccountId) -> Option<(&Arc<Record>, &Blocklist)> {
        let waiting = self.waiting.values().flatten().filter(|r| r.author() == *publisher);
        self.by_author(publisher)
            .chain(waiting)
            .filter_map(|r| if let Body::Blocklist(b) = &r.body { Some((r, b)) } else { None })
            .max_by_key(|(r, _)| age(r))
    }

    /// Each account's active references: the newest record per target, and at
    /// most [`MAX_REFERENCES`] per account.
    pub fn references(&self) -> Vec<(&Arc<Record>, &Reference)> {
        let mut active = Vec::new();
        let mut authors: Vec<_> = self.chains.keys().collect();
        authors.sort();
        for author in authors {
            let mut targets = HashSet::new();
            let newest = self.by_author(author).rev().filter_map(|r| match &r.body {
                Body::Reference(reference) => Some((r, reference)),
                _ => None,
            });
            active.extend(
                newest.filter(|(_, r)| targets.insert(r.community)).filter(|(_, r)| r.active).take(MAX_REFERENCES),
            );
        }
        active
    }

    /// Topics by time, each with its replies by time. Replies whose topic has
    /// not arrived are left out until it does.
    pub fn threads(&self) -> Vec<Thread> {
        let mut edits: HashMap<RecordId, (Age, &str)> = HashMap::new();
        let mut retracted = HashSet::new();
        let mut replies: HashMap<RecordId, Vec<&Arc<Record>>> = HashMap::new();
        let mut topics = Vec::new();
        for record in self.records() {
            let own = |target: &RecordId| self.records.get(target).is_some_and(|t| t.author() == record.author());
            match &record.body {
                Body::Topic(_) => topics.push(record),
                Body::Post(p) => replies.entry(p.topic).or_default().push(record),
                Body::Edit(e) if own(&e.target) => {
                    let edit = (age(record), e.text.as_str());
                    let latest = edits.entry(e.target).or_insert(edit);
                    *latest = edit.max(*latest);
                }
                Body::Retract(r) if own(&r.target) => {
                    retracted.insert(r.target);
                }
                _ => {}
            }
        }
        let message = |record: &Arc<Record>, original: &str| {
            let edit = edits.get(&record.id);
            Message {
                record: record.clone(),
                text: edit.map_or(original, |(_, text)| text).to_owned(),
                edited: edit.is_some(),
                retracted: retracted.contains(&record.id),
            }
        };
        topics
            .into_iter()
            .map(|topic| Thread {
                topic: match &topic.body {
                    Body::Topic(t) => message(topic, &t.text),
                    _ => unreachable!("only topics were collected"),
                },
                replies: replies
                    .remove(&topic.id)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|r| if let Body::Post(p) = &r.body { Some(message(r, &p.text)) } else { None })
                    .collect(),
            })
            .collect()
    }

    /// Main topics that their authors have not taken back, oldest first. Some
    /// may have the same name.
    pub fn main_topics(&self) -> Vec<(&Arc<Record>, &MainTopic)> {
        let mut found = Vec::new();
        let mut retracted = HashSet::new();
        for record in self.records() {
            match &record.body {
                Body::MainTopic(main) => found.push((record, main)),
                Body::Retract(r) => _ = retracted.insert((r.target, record.author())),
                _ => {}
            }
        }
        found.retain(|(record, _)| !retracted.contains(&(record.id, record.author())));
        found
    }

    pub fn count(&self, kind: Kind) -> usize {
        self.records.values().filter(|r| r.header.kind == kind).count()
    }
}

/// Orders one account's records. Along one history the time never goes back.
type Age = (Time, u64, RecordId);

fn age(record: &Record) -> Age {
    (record.header.time, record.header.number, record.id)
}

fn join_effort(genesis: &Genesis) -> u64 {
    genesis.join_minutes * 60 * EFFORT_PER_SECOND
}

/// Doubles after 20 records in 24 hours, then after every 10 more.
fn post_effort(genesis: &Genesis, recent: u64) -> u64 {
    (genesis.post_seconds * EFFORT_PER_SECOND).saturating_mul(1 << doublings(recent).min(40))
}

fn doublings(recent: u64) -> u64 {
    if recent < 20 { 0 } else { 1 + (recent - 20) / 10 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cost_rises_with_volume() {
        let genesis = Genesis {
            name: "x".into(),
            description: String::new(),
            founder: AccountId([0; 32]),
            post_seconds: 3,
            join_minutes: 5,
            new_account_posts_per_day: 10,
            forked_from: None,
            nonce: "n".into(),
        };
        let seconds = |n| post_effort(&genesis, n) / EFFORT_PER_SECOND;
        assert_eq!([0, 19, 20, 29, 30, 40].map(seconds), [3, 3, 6, 6, 12, 24]);
        assert_eq!(join_effort(&genesis) / EFFORT_PER_SECOND, 300);
        post_effort(&genesis, u64::MAX);
    }
}
