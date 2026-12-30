//! What the owner wrote, kept on disk until it is signed and stored. Each
//! record needs a puzzle solved first, which may outlast the app's window.

use serde::{Deserialize, Serialize};
use torboard_core::{
    Body, Record, RecordId, Time,
    record::{BlockEntry, Blocklist, Edit, MainTopic, Post, Profile, Reference, Retract, Topic},
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Draft {
    MainTopic {
        name: String,
        description: String,
    },
    Post {
        main_topic: Option<String>,
        title: String,
        text: String,
    },
    Reply {
        post: RecordId,
        to: RecordId,
        text: String,
    },
    /// `to` is `post` itself or one of its replies.
    Edit {
        post: RecordId,
        to: RecordId,
        text: String,
    },
    TakeBack {
        post: RecordId,
        to: RecordId,
    },
    /// What the owner says about themselves in this community.
    Profile {
        text: String,
    },
    /// Replaces the owner's earlier list in this community.
    Blocklist {
        title: String,
        entries: Vec<BlockEntry>,
    },
    Link {
        to: RecordId,
        label: String,
    },
}

/// A draft that waits for its puzzle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Writing {
    pub id: u64,
    pub community: RecordId,
    pub draft: Draft,
    pub since: Time,
    /// The first record in a community costs minutes instead of seconds.
    pub first: bool,
    pub problem: Option<String>,
}

fn tidy(text: &str) -> String {
    text.trim().replace("\r\n", "\n")
}

impl Draft {
    pub fn body(&self, nickname: &str) -> Body {
        let nickname = nickname.to_owned();
        match self {
            Self::MainTopic { name, description } => {
                Body::MainTopic(MainTopic { name: tidy(name), description: tidy(description) })
            }
            Self::Post { main_topic, title, text } => Body::Topic(Topic {
                nickname,
                main_topic: main_topic.as_deref().map(tidy),
                title: tidy(title),
                text: tidy(text),
                files: vec![],
            }),
            Self::Reply { post, to, text } => {
                Body::Post(Post { nickname, topic: *post, reply_to: *to, text: tidy(text), files: vec![] })
            }
            Self::Edit { to, text, .. } => Body::Edit(Edit { target: *to, text: tidy(text) }),
            Self::TakeBack { to, .. } => Body::Retract(Retract { target: *to }),
            Self::Profile { text } => Body::Profile(Profile { nickname, text: tidy(text) }),
            Self::Blocklist { title, entries } => {
                let entry = |e: &BlockEntry| BlockEntry { reason: tidy(&e.reason), ..e.clone() };
                Body::Blocklist(Blocklist { title: tidy(title), entries: entries.iter().map(entry).collect() })
            }
            // No addresses, because this record is public and stays for good.
            Self::Link { to, label } => Body::Reference(Reference {
                community: *to,
                label: label.clone(),
                note: String::new(),
                hints: vec![],
                active: true,
            }),
        }
    }

    /// Whether this record already says it, under whatever nickname.
    pub fn is(&self, record: &Record) -> bool {
        let nickname = match &record.body {
            Body::Topic(t) => &t.nickname,
            Body::Post(p) => &p.nickname,
            Body::Profile(p) => &p.nickname,
            _ => "",
        };
        self.body(nickname) == record.body
    }
}
