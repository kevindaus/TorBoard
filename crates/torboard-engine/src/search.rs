//! Finds posts, replies, people and main topics in what is on this computer.

use crate::{
    Replica,
    reading::{nickname, title},
};
use serde::Serialize;
use std::{cmp::Reverse, collections::HashMap};
use torboard_core::{AccountId, RecordId, Time};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Characters shown on each side of what was found.
const AROUND: usize = 60;

/// A post or a reply that has every word.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hit {
    pub community: RecordId,
    /// The post, or the one this reply is under.
    pub post: RecordId,
    /// What to scroll to.
    pub message: RecordId,
    pub title: String,
    pub reply: bool,
    pub nickname: String,
    pub time: Time,
    /// The text before the first word found, the word, and what follows.
    pub excerpt: [String; 3],
    /// The words are in the title.
    #[serde(skip)]
    in_title: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Someone {
    pub account: AccountId,
    pub tag: String,
    pub nickname: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FoundTopic {
    pub community: RecordId,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Found {
    /// Those with the words in the title first, then the newest.
    pub posts: Vec<Hit>,
    pub people: Vec<Someone>,
    pub main_topics: Vec<FoundTopic>,
}

/// Lower case and without accents, so that "nino" finds "Niño".
fn fold(c: char) -> impl Iterator<Item = char> {
    std::iter::once(c).nfkd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase)
}

fn folded(text: &str) -> String {
    text.chars().flat_map(fold).collect()
}

/// The words to look for.
pub struct Words(Vec<String>);

impl Words {
    pub fn new(query: &str) -> Self {
        Self(query.split_whitespace().map(folded).filter(|w| !w.is_empty()).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn all_in(&self, folded: &str) -> bool {
        self.0.iter().all(|word| folded.contains(word.as_str()))
    }

    /// Cuts out the part of a text around the first word in it.
    fn excerpt(&self, text: &str) -> [String; 3] {
        // Where each folded byte comes from, since folding changes lengths.
        let (mut plain, mut from) = (String::new(), Vec::new());
        for (n, c) in text.chars().enumerate() {
            plain.extend(fold(c));
            from.resize(plain.len(), n);
        }
        let first = self.0.iter().filter_map(|w| Some((plain.find(w.as_str())?, w.len()))).min();
        let (start, end) = first.map_or((0, 0), |(at, len)| (from[at], from[at + len - 1] + 1));
        let part = |from: usize, to: usize| text.chars().skip(from).take(to - from).collect::<String>();
        let begin = start.saturating_sub(AROUND);
        let before = if begin > 0 { "…" } else { "" };
        let after = if text.chars().nth(end + AROUND * 2).is_some() { "…" } else { "" };
        [before.to_owned() + &part(begin, start), part(start, end), part(end, end + AROUND * 2) + after]
    }
}

impl Found {
    /// Adds what another community has, and keeps the best of each kind.
    pub fn and(mut self, other: Self, limit: usize) -> Self {
        self.posts.extend(other.posts);
        self.posts.sort_by_key(|h| (Reverse(h.in_title), Reverse(h.time), h.message));
        self.posts.truncate(limit);
        for person in other.people {
            if !self.people.iter().any(|p| p.account == person.account) {
                self.people.push(person);
            }
        }
        self.people.truncate(limit);
        self.main_topics.extend(other.main_topics);
        self.main_topics.truncate(limit);
        self
    }
}

impl Replica {
    /// Leaves out what is hidden or taken back.
    pub fn search(&self, words: &Words) -> Found {
        if words.is_empty() {
            return Found::default();
        }
        let hidden = self.hidden();
        let community = self.community.id;
        let mut posts = Vec::new();
        for thread in self.community.threads() {
            let post = thread.topic.record.id;
            let (title, _) = title(&thread.topic.record);
            let plain_title = folded(title);
            for message in std::iter::once(&thread.topic).chain(&thread.replies) {
                let record = &message.record;
                let reply = record.id != post;
                let in_title = !reply && words.all_in(&plain_title);
                let found = || {
                    let text = folded(&message.text);
                    words.all_in(&if reply { text } else { format!("{plain_title}\n{text}") })
                };
                if !message.retracted && !hidden.contains_key(&record.author()) && (in_title || found()) {
                    posts.push(Hit {
                        community,
                        post,
                        message: record.id,
                        title: title.into(),
                        reply,
                        nickname: nickname(record).into(),
                        time: record.header.time,
                        excerpt: words.excerpt(&message.text),
                        in_title,
                    });
                }
            }
        }
        let mut people = HashMap::new();
        for record in self.community.records() {
            let (account, name) = (record.author(), nickname(record));
            // Any name it ever used counts, and so does its tag.
            if !name.is_empty() && !hidden.contains_key(&account) && !people.contains_key(&account) {
                let tag = account.tag();
                if words.all_in(&format!("{} {tag}", folded(name))) {
                    people.insert(account, Someone { account, tag, nickname: self.latest_name(&account) });
                }
            }
        }
        let mut people: Vec<_> = people.into_values().collect();
        people.sort_by_cached_key(|p| (folded(&p.nickname), p.account));
        let topics = self.main_topics().into_iter().filter(|t| words.all_in(&folded(&t.name)));
        let main_topics = topics.map(|t| FoundTopic { community, name: t.name }).collect();
        Found { posts, people, main_topics }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_excerpt_shows_the_first_word_found() {
        let excerpt = |query, text| Words::new(query).excerpt(text);
        assert_eq!(excerpt("nino", "Si Niño ay dito"), ["Si ", "Niño", " ay dito"]);
        assert_eq!(excerpt("dito AY", "ﬁ ay dito"), ["ﬁ ", "ay", " dito"]);
        assert_eq!(excerpt("title", "Only in it"), ["", "", "Only in it"]);
        let long = format!("{}needle{}", "a".repeat(100), "b".repeat(200));
        let [before, found, after] = excerpt("needle", &long);
        assert_eq!((before.chars().count(), found.as_str(), after.chars().count()), (61, "needle", 121));
        assert!(before.starts_with('…') && after.ends_with('…'));
    }
}
