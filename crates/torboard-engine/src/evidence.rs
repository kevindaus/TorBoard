//! Copies a post, a thread or an account's records out of TorBoard, so that
//! anyone can check who signed them without it.

use crate::{
    Replica,
    reading::{nickname, title},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write,
    sync::Arc,
};
use torboard_core::{AccountId, Body, Record, RecordId, Time};

const HOW_TO: &str = include_str!("evidence/how-to-verify.txt");
const CHECK: &str = include_str!("evidence/check.py");

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum What {
    Thread {
        community: RecordId,
        post: RecordId,
    },
    /// One post or reply, with the post it is under and what it answers.
    Message {
        community: RecordId,
        post: RecordId,
        message: RecordId,
    },
    /// All that an account signed in the joined communities.
    Account {
        account: AccountId,
    },
}

/// What one community holds of it.
pub struct Part {
    community: String,
    title: String,
    /// The founding record first, then by time.
    records: Vec<Arc<Record>>,
    /// Accounts that signed two different histories.
    split: HashSet<AccountId>,
}

impl Replica {
    /// Includes what the reader hides, and texts from before an edit.
    pub fn evidence(&self, what: &What) -> Option<Part> {
        let community = &self.community;
        let mut wanted = HashSet::new();
        let mut parents = |post: &Record| {
            if let Body::Post(p) = &post.body {
                wanted.extend([p.topic, p.reply_to]);
            }
            wanted.insert(post.id);
        };
        let name = match what {
            What::Thread { post, .. } => {
                let topic = community.get(post)?;
                let under = |r: &&Arc<Record>| matches!(&r.body, Body::Post(p) if p.topic == *post);
                community.records().filter(under).for_each(|r| parents(r));
                wanted.insert(*post);
                title(topic).0
            }
            What::Message { post, message, .. } => {
                let (topic, message) = (community.get(post)?, community.get(message)?);
                parents(message);
                format!("{} in {}", nickname(message), title(topic).0)
            }
            What::Account { account } => {
                community.by_author(account).for_each(|r| parents(r));
                if wanted.is_empty() {
                    return None;
                }
                format!("{} {}", self.latest_name(account), account.tag())
            }
        };
        let changes: Vec<_> = community
            .records()
            .filter(|r| target(r).is_some_and(|t| wanted.contains(&t) && self.wrote(&t, &r.author())))
            .map(|r| r.id)
            .collect();
        wanted.extend(changes);
        wanted.remove(&community.id);
        let founding = community.get(&community.id).into_iter();
        Some(Part {
            community: community.genesis.name.clone(),
            title: name,
            records: founding.chain(community.records().filter(|r| wanted.contains(&r.id))).cloned().collect(),
            split: community.split_accounts(),
        })
    }

    fn wrote(&self, record: &RecordId, author: &AccountId) -> bool {
        self.community.get(record).is_some_and(|r| r.author() == *author)
    }
}

/// What an edit changes, or a retraction takes back.
fn target(record: &Record) -> Option<RecordId> {
    match &record.body {
        Body::Edit(e) => Some(e.target),
        Body::Retract(r) => Some(r.target),
        _ => None,
    }
}

const fn breaks_line(c: char) -> bool {
    matches!(c, '\n' | '\u{2028}' | '\u{2029}')
}

/// A name or title on one line.
fn line(text: &str) -> String {
    text.replace(breaks_line, " ")
}

/// Marks each line, so that no text can pass as another message.
fn quote(out: &mut String, text: &str) {
    for line in text.split(breaks_line).filter(|_| !text.is_empty()) {
        _ = writeln!(out, "    | {line}");
    }
}

fn clock(time: Time) -> String {
    time.to_string().replace('T', " ").replace('Z', " UTC")
}

/// A folder's name, and its files by name.
pub struct Evidence {
    pub name: String,
    pub files: [(&'static str, String); 4],
}

/// Puts the parts of all communities together. `None` if there are none.
pub fn collect(what: &What, parts: Vec<Part>, now: Time) -> Option<Evidence> {
    let first = parts.first()?;
    let about = match what {
        What::Thread { .. } => "Thread: a post with all replies on this computer.",
        What::Message { .. } => "One message, with the post it is under and the message it answers.",
        What::Account { .. } => {
            "All that one account signed in the communities on this computer. \
             Messages by others are here only where it answered them."
        }
    };
    let mut out = format!("{}\n\n{about}\nSaved from TorBoard on {}.\n\n", line(&first.title), clock(now));
    out.push_str("This copy is for reading. The signed originals are in records.jsonl, and how-to-verify.txt\n");
    out.push_str("tells how to check them. Times are what each author's computer claimed.\n");
    let mut numbers = HashMap::new();
    let mut accounts = BTreeMap::new();
    let all = || parts.iter().flat_map(|p| &p.records);
    for (n, record) in all().enumerate() {
        numbers.insert(record.id, (n + 1, nickname(record)));
        accounts.entry(record.author()).or_insert(false);
    }
    let see = |id: &RecordId| match numbers.get(id) {
        Some((n, _)) => format!("[{n}]"),
        None => format!("a message that is not in this folder ({id})"),
    };
    let mut later: HashMap<RecordId, Vec<String>> = HashMap::new();
    for record in all() {
        if let Some(target) = target(record) {
            let what = if matches!(record.body, Body::Edit(_)) { "Changed later in" } else { "Taken back in" };
            later.entry(target).or_default().push(format!("{what} {}.", see(&record.id)));
        }
    }
    for part in &parts {
        _ = writeln!(out, "\n\nCOMMUNITY: {}", line(&part.community));
        for record in &part.records {
            show(&mut out, record, &numbers, &see, later.get(&record.id));
            *accounts.entry(record.author()).or_default() |= part.split.contains(&record.author());
        }
    }
    out.push_str("\n\nFULL ACCOUNT KEYS\n\n");
    for (account, split) in accounts {
        let warning = if split {
            "  Wrote from more than one computer. Its owner may have two, or the key was copied."
        } else {
            ""
        };
        _ = writeln!(out, "{}  {account}{warning}", account.tag());
    }
    let records = all().flat_map(|r| [r.line.as_str(), "\n"]).collect();
    let files = [
        ("readable.txt", out),
        ("records.jsonl", records),
        ("how-to-verify.txt", HOW_TO.into()),
        ("check.py", CHECK.into()),
    ];
    Some(Evidence { name: format!("{} {}", &now.to_string()[..10], file_name(&first.title)), files })
}

fn show(
    out: &mut String,
    record: &Record,
    numbers: &HashMap<RecordId, (usize, String)>,
    see: &impl Fn(&RecordId) -> String,
    later: Option<&Vec<String>>,
) {
    let (did, text) = match &record.body {
        Body::Genesis(g) => (format!("founded the community \"{}\"", line(&g.name)), g.description.as_str()),
        Body::MainTopic(m) => (format!("added the main topic \"{}\"", line(&m.name)), m.description.as_str()),
        Body::Topic(t) => {
            let main = t.main_topic.as_ref().map(|m| format!(" in \"{}\"", line(m))).unwrap_or_default();
            (format!("posted \"{}\"{main}", line(&t.title)), t.text.as_str())
        }
        Body::Post(p) => (format!("replied to {}", see(&p.reply_to)), p.text.as_str()),
        Body::Edit(e) => (format!("changed {} to", see(&e.target)), e.text.as_str()),
        Body::Retract(r) => (format!("took back {}", see(&r.target)), ""),
        Body::Profile(p) => ("wrote a profile".into(), p.text.as_str()),
        Body::Reference(r) if r.active => {
            (format!("linked to the community \"{}\" ({})", line(&r.label), r.community), r.note.as_str())
        }
        Body::Reference(r) => (format!("removed the link to the community {}", r.community), ""),
        Body::Blocklist(b) => (format!("published the block list \"{}\"", line(&b.title)), ""),
    };
    let named = |id: &RecordId| numbers.get(id).map(|(_, name)| name.clone()).unwrap_or_default();
    let name = target(record).as_ref().map_or_else(|| nickname(record), named);
    let space = if name.is_empty() { "" } else { " " };
    _ = writeln!(out, "\n[{}] {}{space}({}) {did}", numbers[&record.id].0, line(&name), record.author().tag());
    _ = writeln!(out, "    {}, record {}", clock(record.header.time), record.id);
    for note in later.into_iter().flatten() {
        _ = writeln!(out, "    {note}");
    }
    quote(out, text);
    if let Body::Blocklist(b) = &record.body {
        for entry in &b.entries {
            quote(out, &format!("{}: {}", entry.account, entry.reason));
        }
    }
}

/// Letters, digits, spaces and dashes, which every system allows.
fn file_name(title: &str) -> String {
    let plain: String = title.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { ' ' }).collect();
    let short: String = plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(50).collect();
    short.trim().to_owned()
}
