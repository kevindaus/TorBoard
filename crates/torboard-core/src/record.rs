//! A record is one line of canonical JSON: a header, a signature and a body.

use crate::{
    Account, AccountId, Error, RecordId, Result, Time, account, canonical,
    id::{hash, sha256},
    work,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::AtomicBool;

pub const VERSION: u32 = 1;
pub const MAX_BODY: usize = 16 * 1024;
/// A body plus room for the header and signature.
pub const MAX_LINE: usize = MAX_BODY + 2 * 1024;
/// Characters in the name of a main topic.
const MAX_MAIN_TOPIC: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Genesis,
    #[serde(rename = "main_topic")]
    MainTopic,
    Topic,
    Post,
    Edit,
    Retract,
    Profile,
    Reference,
    Blocklist,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub version: u32,
    /// Empty only in a genesis, whose own ID becomes the community ID.
    pub community: Option<RecordId>,
    pub kind: Kind,
    pub author: AccountId,
    /// 1 for an author's first record in a community, then 2, 3 and so on.
    pub number: u64,
    pub previous: Option<RecordId>,
    pub time: Time,
    pub body_hash: RecordId,
    pub work: String,
}

impl Header {
    fn id(&self) -> Result<RecordId> {
        Ok(RecordId(hash("torboard/1/record", canonical::to_string(self)?.as_bytes())))
    }

    /// What the puzzle is solved over: the header with `work` left empty.
    fn work_subject(&self) -> Result<Vec<u8>> {
        let blank = Self { work: String::new(), ..self.clone() };
        Ok(canonical::to_string(&blank)?.into_bytes())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Genesis {
    pub name: String,
    pub description: String,
    pub founder: AccountId,
    pub post_seconds: u64,
    pub join_minutes: u64,
    pub new_account_posts_per_day: u64,
    pub forked_from: Option<RecordId>,
    pub nonce: String,
}

/// Suggests a subject to sort topics under. Any member can add one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MainTopic {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Topic {
    pub nickname: String,
    /// Named rather than linked, so that two members who add the same main
    /// topic share it. Left out for a topic that belongs to none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_topic: Option<String>,
    pub title: String,
    pub text: String,
    /// Always empty until file sharing exists.
    pub files: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Post {
    pub nickname: String,
    pub topic: RecordId,
    /// The post being answered, or the topic itself.
    pub reply_to: RecordId,
    pub text: String,
    pub files: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub target: RecordId,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Retract {
    pub target: RecordId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub nickname: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub community: RecordId,
    pub label: String,
    pub note: String,
    /// Addresses to try first. Not trusted.
    pub hints: Vec<String>,
    /// `false` withdraws an earlier reference to the same community.
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blocklist {
    pub title: String,
    pub entries: Vec<BlockEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockEntry {
    pub account: AccountId,
    pub reason: String,
    pub example: Option<RecordId>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Body {
    Genesis(Genesis),
    MainTopic(MainTopic),
    Topic(Topic),
    Post(Post),
    Edit(Edit),
    Retract(Retract),
    Profile(Profile),
    Reference(Reference),
    Blocklist(Blocklist),
}

impl Body {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Genesis(_) => Kind::Genesis,
            Self::MainTopic(_) => Kind::MainTopic,
            Self::Topic(_) => Kind::Topic,
            Self::Post(_) => Kind::Post,
            Self::Edit(_) => Kind::Edit,
            Self::Retract(_) => Kind::Retract,
            Self::Profile(_) => Kind::Profile,
            Self::Reference(_) => Kind::Reference,
            Self::Blocklist(_) => Kind::Blocklist,
        }
    }

    fn read(kind: Kind, value: Value) -> Result<Self> {
        fn typed<T: serde::de::DeserializeOwned>(value: Value) -> Result<T> {
            serde_json::from_value(value).map_err(|e| Error::Json(e.to_string()))
        }
        Ok(match kind {
            Kind::Genesis => Self::Genesis(typed(value)?),
            Kind::MainTopic => Self::MainTopic(typed(value)?),
            Kind::Topic => Self::Topic(typed(value)?),
            Kind::Post => Self::Post(typed(value)?),
            Kind::Edit => Self::Edit(typed(value)?),
            Kind::Retract => Self::Retract(typed(value)?),
            Kind::Profile => Self::Profile(typed(value)?),
            Kind::Reference => Self::Reference(typed(value)?),
            Kind::Blocklist => Self::Blocklist(typed(value)?),
        })
    }

    /// Finds mistakes before anyone spends time on the puzzle.
    pub fn validate(&self) -> Result<()> {
        self.check()?;
        let size = canonical::to_string(self)?.len();
        if size > MAX_BODY { Err(Error::TooLarge(size)) } else { Ok(()) }
    }

    fn check(&self) -> Result<()> {
        match self {
            Self::Genesis(g) => {
                label(&g.name, 80)?;
                text(&g.description, false)?;
                label(&g.nonce, 64)?;
                let limits =
                    g.post_seconds <= 600 && g.join_minutes <= 120 && (1..=1000).contains(&g.new_account_posts_per_day);
                ensure(limits, "a community setting is out of range")
            }
            Self::MainTopic(m) => {
                label(&m.name, MAX_MAIN_TOPIC)?;
                text(&m.description, false)
            }
            Self::Topic(t) => {
                label(&t.nickname, 40)?;
                t.main_topic.iter().try_for_each(|name| label(name, MAX_MAIN_TOPIC))?;
                label(&t.title, 200)?;
                text(&t.text, true)?;
                ensure(t.files.is_empty(), "files are not supported yet")
            }
            Self::Post(p) => {
                label(&p.nickname, 40)?;
                text(&p.text, true)?;
                ensure(p.files.is_empty(), "files are not supported yet")
            }
            Self::Edit(e) => text(&e.text, true),
            Self::Retract(_) => Ok(()),
            Self::Profile(p) => {
                label(&p.nickname, 40)?;
                text(&p.text, false)
            }
            Self::Reference(r) => {
                label(&r.label, 80)?;
                text(&r.note, false)?;
                ensure(r.hints.len() <= 8, "too many address hints")?;
                r.hints.iter().try_for_each(|h| label(h, 300))
            }
            Self::Blocklist(b) => {
                label(&b.title, 80)?;
                b.entries.iter().try_for_each(|e| text(&e.reason, false))
            }
        }
    }
}

fn ensure(ok: bool, why: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(Error::Invalid(why)) }
}

/// Characters that change how surrounding text is displayed, such as
/// right-to-left overrides, could make one name look like another.
fn reorders_text(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// A single line, such as a name or a title.
fn label(s: &str, max_chars: usize) -> Result<()> {
    ensure(!s.trim().is_empty(), "a name or title is empty")?;
    ensure(s.chars().count() <= max_chars, "a name or title is too long")?;
    ensure(!s.chars().any(|c| c.is_control() || reorders_text(c)), "a name or title has control characters")
}

/// Free text. Terminal and editor control codes are refused.
fn text(s: &str, required: bool) -> Result<()> {
    ensure(!required || !s.trim().is_empty(), "the text is empty")?;
    ensure(!s.chars().any(|c| c.is_control() && c != '\n' && c != '\t'), "the text has control characters")
}

/// A record whose size, encoding, fields, body hash and signature are correct.
/// The puzzle depends on the community, so [`crate::Community`] checks it.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub id: RecordId,
    pub header: Header,
    pub body: Body,
    /// The exact line, without the line break.
    pub line: String,
}

#[derive(Serialize)]
struct Envelope<'a> {
    header: &'a Header,
    signature: &'a str,
    body: &'a Body,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEnvelope {
    header: Header,
    signature: String,
    body: Value,
}

impl Record {
    pub fn parse(line: &str) -> Result<Self> {
        if line.len() > MAX_LINE {
            return Err(Error::TooLarge(line.len()));
        }
        let raw: RawEnvelope = serde_json::from_str(line).map_err(|e| Error::Json(e.to_string()))?;
        if raw.header.version != VERSION {
            return Err(Error::Version(raw.header.version));
        }
        let body = Body::read(raw.header.kind, raw.body)?;
        // Writing it back must give the same bytes. This also catches repeated
        // fields, odd spacing, uppercase hashes and other second spellings.
        let envelope = Envelope { header: &raw.header, signature: &raw.signature, body: &body };
        if canonical::to_string(&envelope)? != line {
            return Err(Error::NotCanonical);
        }
        check_header(&raw.header, &body)?;
        let body_text = canonical::to_string(&body)?;
        if body_text.len() > MAX_BODY {
            return Err(Error::TooLarge(body_text.len()));
        }
        if sha256(body_text.as_bytes()) != raw.header.body_hash {
            return Err(Error::BodyHash);
        }
        body.check()?;
        let id = raw.header.id()?;
        // The signature is outside the ID, so it needs one spelling too.
        if raw.signature.bytes().any(|b| b.is_ascii_uppercase()) {
            return Err(Error::NotCanonical);
        }
        account::verify(&raw.header.author, &id.0, &raw.signature)?;
        Ok(Self { id, header: raw.header, body, line: line.to_owned() })
    }

    /// Whether the puzzle was solved with at least this effort.
    pub fn check_work(&self, effort: u64) -> Result<()> {
        work::verify(&self.header.work_subject()?, &self.header.work, effort)
    }

    pub fn author(&self) -> AccountId {
        self.header.author
    }

    /// The order used in segments, sync and threads.
    pub fn order(&self) -> (Time, RecordId) {
        (self.header.time, self.id)
    }
}

fn check_header(h: &Header, body: &Body) -> Result<()> {
    ensure(h.number >= 1, "record numbers start at 1")?;
    ensure((h.number == 1) == h.previous.is_none(), "only an author's first record has no previous one")?;
    match body {
        Body::Genesis(g) => {
            ensure(h.community.is_none(), "a genesis cannot name a community")?;
            ensure(h.number == 1, "a genesis must be its author's first record")?;
            ensure(g.founder == h.author, "a genesis must be signed by its founder")
        }
        _ => ensure(h.community.is_some(), "the community is missing"),
    }
}

/// Everything about a record that is settled before its puzzle is solved.
pub struct Draft {
    pub community: Option<RecordId>,
    pub number: u64,
    pub previous: Option<RecordId>,
    pub time: Time,
    pub effort: u64,
}

impl Draft {
    /// Solves the puzzle and signs. `None` means it was cancelled.
    pub fn finish(self, account: &Account, body: Body, cancel: &AtomicBool) -> Result<Option<Record>> {
        let body_text = canonical::to_string(&body)?;
        let mut header = Header {
            version: VERSION,
            community: self.community,
            kind: body.kind(),
            author: account.id(),
            number: self.number,
            previous: self.previous,
            time: self.time,
            body_hash: sha256(body_text.as_bytes()),
            work: String::new(),
        };
        // Find mistakes before spending seconds on the puzzle.
        check_header(&header, &body)?;
        body.check()?;
        if body_text.len() > MAX_BODY {
            return Err(Error::TooLarge(body_text.len()));
        }
        let Some(work) = work::solve(&header.work_subject()?, self.effort, cancel) else {
            return Ok(None);
        };
        header.work = work;
        let signature = account.sign(&header.id()?.0);
        let line = canonical::to_string(&Envelope { header: &header, signature: &signature, body: &body })?;
        Record::parse(&line).map(Some)
    }
}
