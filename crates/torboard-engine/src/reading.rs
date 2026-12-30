//! What a reader sees: main topics, posts as cards, and whole threads. A post
//! here is a topic record, and its replies are post records.

use crate::{Replica, replica::Hidden};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use torboard_core::{
    AccountId, Body, Record, RecordId, Time,
    community::{Message, Thread, same_name},
    plain, plain_name,
    record::BlockEntry,
};

/// Characters of a post shown on its card.
const EXCERPT: usize = 400;
/// Characters shown of a message that someone replies to.
const QUOTE: usize = 120;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MainTopic {
    pub name: String,
    pub description: String,
    pub posts: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    LatestReply,
    Newest,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Query {
    /// All posts without one.
    pub main_topic: Option<String>,
    pub sort: Sort,
    pub limit: usize,
    /// Also list posts by accounts the reader has hidden.
    pub show_hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Author {
    pub account: AccountId,
    pub nickname: String,
    /// Which account it is, whatever its nickname.
    pub tag: String,
    /// Two different histories are signed with this account's key.
    pub split: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Card {
    pub id: RecordId,
    pub author: Author,
    pub main_topic: Option<String>,
    pub title: String,
    pub excerpt: String,
    pub time: Time,
    /// Of the newest reply that is not hidden, or the post itself.
    pub latest: Time,
    pub replies: usize,
    pub withdrawn: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Posts {
    pub cards: Vec<Card>,
    /// How many there are, beyond any limit.
    pub total: usize,
    pub hidden: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Quote {
    /// Empty if the message is hidden or missing.
    pub nickname: String,
    pub text: String,
}

/// A post or a reply.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub id: RecordId,
    pub author: Author,
    pub time: Time,
    pub text: String,
    /// What it said before its author edited it.
    pub original: Option<String>,
    pub withdrawn: bool,
    /// Why the reader does not want to see it.
    pub hidden: Option<String>,
    pub quote: Option<Quote>,
    /// How many other computers are known to hold it. Only for the reader's own.
    pub received: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Whole {
    pub title: String,
    pub main_topic: Option<String>,
    /// The post, then its replies by time.
    pub entries: Vec<Entry>,
}

/// Something that an account posted.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Written {
    pub community: RecordId,
    /// The post, or the one that this reply is under.
    pub post: RecordId,
    pub title: String,
    pub reply: bool,
    pub time: Time,
    /// Empty if its author took it back.
    pub excerpt: String,
    pub withdrawn: bool,
}

/// What this computer knows about an account.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Person {
    pub account: AccountId,
    pub tag: String,
    /// Every nickname it used and when it last did, the latest first.
    pub names: Vec<(String, Time)>,
    /// What it says about itself.
    pub about: Option<(String, Time)>,
    pub split: bool,
    /// Why the reader does not want to see it.
    pub hidden: Option<String>,
    /// The reader blocked it, whatever block lists say.
    pub blocked: bool,
    /// Block lists never hide it.
    pub always_shown: bool,
    /// The latest first.
    pub written: Vec<Written>,
    /// How many there are, beyond any limit.
    pub total: usize,
}

impl Person {
    pub fn unknown(account: AccountId) -> Self {
        let (names, written) = (vec![], vec![]);
        Self {
            account,
            tag: account.tag(),
            names,
            about: None,
            split: false,
            hidden: None,
            blocked: false,
            always_shown: false,
            written,
            total: 0,
        }
    }

    /// Adds what another community shows about the same account.
    pub fn and(mut self, other: Self) -> Self {
        for (name, time) in other.names {
            match self.names.iter_mut().find(|(known, _)| *known == name) {
                Some((_, last)) => *last = time.max(*last),
                None => self.names.push((name, time)),
            }
        }
        self.names.sort_by_key(|(_, time)| std::cmp::Reverse(*time));
        let when = |about: &Option<(String, Time)>| about.as_ref().map(|(_, time)| *time);
        if when(&other.about) > when(&self.about) {
            self.about = other.about;
        }
        self.split |= other.split;
        self.blocked |= other.blocked;
        self.always_shown |= other.always_shown;
        if self.hidden.is_none() || other.blocked {
            self.hidden = other.hidden.or(self.hidden);
        }
        self.written.extend(other.written);
        self.written.sort_by_key(|w| std::cmp::Reverse(w.time));
        self.total += other.total;
        self
    }
}

/// An account that a block list names.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Listed {
    pub account: AccountId,
    pub tag: String,
    /// Empty if it never wrote here.
    pub nickname: String,
    pub reason: String,
}

/// A block list that a member published.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct List {
    pub community: RecordId,
    pub publisher: AccountId,
    pub tag: String,
    pub nickname: String,
    pub title: String,
    pub time: Time,
    pub entries: Vec<Listed>,
    /// The reader follows it.
    pub followed: bool,
}

pub(crate) fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.to_owned(),
    }
}

/// The title and main topic, as shown.
pub(crate) fn title(record: &Record) -> (String, Option<String>) {
    match &record.body {
        Body::Topic(t) => (
            Some(plain(&t.title)).filter(|t| !t.is_empty()).unwrap_or("Untitled".into()),
            t.main_topic.as_deref().map(plain),
        ),
        _ => (String::new(), None),
    }
}

/// The author's name in this record, as shown.
pub(crate) fn nickname(record: &Record) -> String {
    match &record.body {
        Body::Topic(t) => plain_name(&t.nickname),
        Body::Post(p) => plain_name(&p.nickname),
        Body::Profile(p) => plain_name(&p.nickname),
        _ => String::new(),
    }
}

fn original(record: &Record) -> &str {
    match &record.body {
        Body::Topic(t) => &t.text,
        Body::Post(p) => &p.text,
        _ => "",
    }
}

fn reason(hidden: &Hidden) -> String {
    match hidden {
        Hidden::Blocked => "You blocked this account.".into(),
        Hidden::Listed { list, reason, .. } if reason.is_empty() => format!("Hidden by the list “{list}”."),
        Hidden::Listed { list, reason, .. } => format!("Hidden by the list “{list}”: {reason}"),
    }
}

struct Reader<'a> {
    replica: &'a Replica,
    hidden: HashMap<AccountId, Hidden>,
    split: HashSet<AccountId>,
}

impl<'a> Reader<'a> {
    fn new(replica: &'a Replica) -> Self {
        Self { replica, hidden: replica.hidden(), split: replica.community.split_accounts() }
    }

    fn hides(&self, message: &Message) -> bool {
        self.hidden.contains_key(&message.record.author())
    }

    fn author(&self, record: &Record) -> Author {
        let author = record.author();
        Author { account: author, nickname: nickname(record), tag: author.tag(), split: self.split.contains(&author) }
    }

    fn card(&self, thread: &Thread) -> Card {
        let topic = &thread.topic;
        let (title, main_topic) = title(&topic.record);
        let seen = || thread.replies.iter().filter(|r| !self.hides(r) && !r.retracted);
        let time = topic.record.header.time;
        Card {
            id: topic.record.id,
            author: self.author(&topic.record),
            main_topic: main_topic.map(Into::into),
            title: title.into(),
            excerpt: if topic.retracted { String::new() } else { cut(&topic.text, EXCERPT) },
            time,
            latest: seen().map(|r| r.record.header.time).max().map_or(time, |latest| latest.max(time)),
            replies: seen().count(),
            withdrawn: topic.retracted,
        }
    }

    fn entry(&self, message: &Message, thread: &Thread) -> Entry {
        let record = &message.record;
        Entry {
            id: record.id,
            author: self.author(record),
            time: record.header.time,
            text: message.text.clone(),
            original: message.edited.then(|| original(record).into()),
            withdrawn: message.retracted,
            hidden: self.hidden.get(&record.author()).map(reason),
            quote: match &record.body {
                Body::Post(p) if p.reply_to != p.topic => Some(self.quote(&p.reply_to, thread)),
                _ => None,
            },
            received: self.replica.receipts(record),
        }
    }

    fn quote(&self, target: &RecordId, thread: &Thread) -> Quote {
        match thread.replies.iter().find(|r| r.record.id == *target) {
            Some(r) if !self.hides(r) && !r.retracted => {
                let name = Some(nickname(&r.record)).filter(|n| !n.is_empty());
                Quote { nickname: name.unwrap_or("No name".into()), text: cut(&r.text, QUOTE) }
            }
            _ => Quote { nickname: String::new(), text: String::new() },
        }
    }
}

impl Replica {
    /// Main topics that somebody added or that a visible post is in, those with
    /// the most posts first.
    pub fn main_topics(&self) -> Vec<MainTopic> {
        let hidden = self.hidden();
        let mut found: HashMap<String, MainTopic> = HashMap::new();
        for (record, main) in self.community.main_topics() {
            if !hidden.contains_key(&record.author()) {
                let topic = MainTopic { name: plain(&main.name), description: main.description.clone(), posts: 0 };
                found.entry(same_name(&main.name)).or_insert(topic);
            }
        }
        for thread in self.community.threads() {
            let topic = &thread.topic;
            if let (_, Some(name)) = title(&topic.record)
                && !topic.retracted
                && !hidden.contains_key(&topic.record.author())
            {
                let key = same_name(&name);
                let new = || MainTopic { name, description: String::new(), posts: 0 };
                found.entry(key).or_insert_with(new).posts += 1;
            }
        }
        let mut found: Vec<_> = found.into_iter().collect();
        found.sort_by(|(a, x), (b, y)| y.posts.cmp(&x.posts).then_with(|| a.cmp(b)));
        found.into_iter().map(|(_, topic)| topic).collect()
    }

    pub fn posts(&self, query: &Query) -> Posts {
        let reader = Reader::new(self);
        let wanted = query.main_topic.as_deref().map(same_name);
        let mut threads = self.community.threads();
        threads.retain(|t| wanted.is_none() || title(&t.topic.record).1.as_deref().map(same_name) == wanted);
        let before = threads.len();
        let hidden = before - threads.iter().filter(|t| !reader.hides(&t.topic)).count();
        if !query.show_hidden {
            threads.retain(|t| !reader.hides(&t.topic));
        }
        let mut cards: Vec<_> = threads.iter().map(|t| reader.card(t)).collect();
        cards.sort_by_key(|c| std::cmp::Reverse((if query.sort == Sort::Newest { c.time } else { c.latest }, c.id)));
        let total = cards.len();
        cards.truncate(query.limit);
        Posts { cards, total, hidden }
    }

    /// The latest name that an account used here, or nothing.
    pub fn latest_name(&self, account: &AccountId) -> String {
        self.community.by_author(account).rev().map(|r| nickname(r)).find(|n| !n.is_empty()).unwrap_or_default()
    }

    /// Block lists that name somebody, and those the reader follows.
    pub fn lists(&self) -> Vec<List> {
        let publishers: HashSet<_> = self.community.accounts().chain(&self.settings.lists).collect();
        let list = |publisher: &AccountId| {
            let (record, list) = self.community.blocklist(publisher)?;
            let entry = |e: &BlockEntry| Listed {
                account: e.account,
                tag: e.account.tag(),
                nickname: self.latest_name(&e.account),
                reason: e.reason.clone(),
            };
            Some(List {
                community: self.community.id,
                publisher: *publisher,
                tag: publisher.tag(),
                nickname: self.latest_name(publisher),
                title: plain(&list.title),
                time: record.header.time,
                entries: list.entries.iter().map(entry).collect(),
                followed: self.settings.lists.contains(publisher),
            })
        };
        let mut lists: Vec<_> = publishers.into_iter().filter_map(list).collect();
        lists.retain(|l| l.followed || !l.entries.is_empty());
        lists.sort_by_key(|l| (std::cmp::Reverse(l.time), l.publisher));
        lists
    }

    pub fn person(&self, account: &AccountId) -> Person {
        let mut person = Person::unknown(*account);
        person.split = self.community.split_accounts().contains(account);
        person.hidden = self.hidden().get(account).map(reason);
        person.blocked = self.settings.blocked.contains(account);
        person.always_shown = self.settings.followed.contains(account);
        for record in self.community.by_author(account) {
            let (name, time) = (nickname(record), record.header.time);
            if !name.is_empty() {
                person = person.and(Person { names: vec![(name, time)], ..Person::unknown(*account) });
            }
            // By number, so the last one counts, whatever time it claims.
            if let Body::Profile(p) = &record.body {
                person.about = Some((p.text.clone(), time));
            }
        }
        for thread in self.community.threads() {
            let (title, _) = title(&thread.topic.record);
            for message in std::iter::once(&thread.topic).chain(&thread.replies) {
                if message.record.author() == *account {
                    person.written.push(Written {
                        community: self.community.id,
                        post: thread.topic.record.id,
                        title: title.clone(),
                        reply: message.record.id != thread.topic.record.id,
                        time: message.record.header.time,
                        excerpt: if message.retracted { String::new() } else { cut(&message.text, EXCERPT) },
                        withdrawn: message.retracted,
                    });
                }
            }
        }
        person.written.sort_by_key(|w| std::cmp::Reverse(w.time));
        person.total = person.written.len();
        person
    }

    /// One post with all its replies. Hidden ones are marked, not left out.
    pub fn whole(&self, topic: &RecordId) -> Option<Whole> {
        let reader = Reader::new(self);
        let thread = self.community.threads().into_iter().find(|t| t.topic.record.id == *topic)?;
        let (title, main_topic) = title(&thread.topic.record);
        let messages = std::iter::once(&thread.topic).chain(&thread.replies);
        Some(Whole { title, main_topic, entries: messages.map(|m| reader.entry(m, &thread)).collect() })
    }
}
