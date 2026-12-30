//! What is new for the owner: replies in posts they follow, and new posts in
//! main topics they follow.

use crate::{
    Replica,
    reading::{Author, cut, nickname, title},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use torboard_core::{
    RecordId, Time,
    community::{Message, Thread, same_name},
};

/// Characters shown of what is new.
const EXCERPT: usize = 200;
/// How far another computer's clock may be behind.
const CLOCKS: i64 = 60 * 60 * 1000;

/// What the owner follows and has read, in every community. Never shared.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Following {
    /// Posts, and since when.
    pub posts: BTreeMap<RecordId, Time>,
    /// Posts the owner wrote in but does not want to follow.
    pub muted: BTreeSet<RecordId>,
    /// Main topics in each community, by [`same_name`].
    pub main_topics: BTreeMap<RecordId, BTreeMap<String, Time>>,
    /// When each post was last open.
    pub read: BTreeMap<RecordId, Time>,
    pub all_read: Option<Time>,
    /// Show no system notifications.
    pub quiet: bool,
}

/// A post with something new in it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct News {
    pub community: RecordId,
    pub post: RecordId,
    pub title: String,
    pub main_topic: Option<String>,
    /// How many replies are new. With none, the post itself is.
    pub replies: usize,
    /// Of the newest one.
    pub author: Author,
    pub excerpt: String,
    /// When the newest one reached this computer.
    pub time: Time,
}

impl Following {
    pub fn follow_post(&mut self, post: RecordId, follow: bool, now: Time) {
        if follow {
            self.muted.remove(&post);
            self.posts.entry(post).or_insert(now);
        } else {
            self.posts.remove(&post);
            self.muted.insert(post);
        }
    }

    pub fn follow_main_topic(&mut self, community: RecordId, name: &str, follow: bool, now: Time) {
        let topics = self.main_topics.entry(community).or_default();
        if follow {
            topics.entry(same_name(name)).or_insert(now);
        } else {
            topics.remove(&same_name(name));
        }
    }

    pub fn has_main_topic(&self, community: &RecordId, name: &str) -> bool {
        self.main_topics.get(community).is_some_and(|t| t.contains_key(&same_name(name)))
    }
}

impl Replica {
    /// When the owner began to follow a post. Writing in it counts.
    fn followed_since(&self, thread: &Thread, following: &Following) -> Option<Time> {
        let id = &thread.topic.record.id;
        if following.muted.contains(id) {
            return None;
        }
        let messages = std::iter::once(&thread.topic).chain(&thread.replies);
        let own = messages.filter(|m| Some(m.record.author()) == self.me()).map(|m| self.arrival(&m.record)).min();
        [following.posts.get(id).copied(), own].into_iter().flatten().min()
    }

    pub fn follows(&self, post: &RecordId, following: &Following) -> bool {
        let threads = self.community.threads();
        threads.iter().any(|t| t.topic.record.id == *post && self.followed_since(t, following).is_some())
    }

    /// The newest first.
    pub fn news(&self, following: &Following) -> Vec<News> {
        let (hidden, split) = (self.hidden(), self.community.split_accounts());
        let topics = following.main_topics.get(&self.community.id);
        let mut news = Vec::new();
        for thread in self.community.threads() {
            let id = thread.topic.record.id;
            let (title, main_topic) = title(&thread.topic.record);
            let read = following.read.get(&id).copied().max(following.all_read);
            let is_new = |message: &Message, since: Time| {
                let (author, arrival) = (message.record.author(), self.arrival(&message.record));
                Some(author) != self.me()
                    && !message.retracted
                    && !hidden.contains_key(&author)
                    && Some(arrival) > read
                    && arrival >= since
                    // History that is only now being fetched is not news.
                    && message.record.header.time.0 > since.0 - CLOCKS
            };
            let since = main_topic.and_then(|name| topics?.get(&same_name(name)));
            let post = since.filter(|s| !following.muted.contains(&id) && is_new(&thread.topic, **s));
            let since = self.followed_since(&thread, following);
            let replies: Vec<_> = thread.replies.iter().filter(|r| since.is_some_and(|s| is_new(r, s))).collect();
            let newest = replies.iter().copied().max_by_key(|r| (self.arrival(&r.record), r.record.id));
            if let Some(newest) = newest.or(post.map(|_| &thread.topic)) {
                let account = newest.record.author();
                news.push(News {
                    community: self.community.id,
                    post: id,
                    title: title.into(),
                    main_topic: main_topic.map(Into::into),
                    replies: replies.len(),
                    author: Author {
                        account,
                        nickname: nickname(&newest.record).into(),
                        tag: account.tag(),
                        split: split.contains(&account),
                    },
                    excerpt: cut(&newest.text, EXCERPT),
                    time: self.arrival(&newest.record),
                });
            }
        }
        news.sort_by_key(|n| (std::cmp::Reverse(n.time), n.post));
        news
    }
}
