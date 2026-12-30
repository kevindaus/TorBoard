//! Plain text output.

use std::fmt::Write;
use torboard_core::{
    Body,
    community::Message,
    discover::{Graph, Status},
};
use torboard_engine::{Replica, replica::Hidden};

pub fn community(replica: &Replica, all: bool) -> String {
    let community = &replica.community;
    let hidden = replica.hidden();
    let split = community.split_accounts();
    let mut out = format!("{}\n{}\n", community.genesis.name, community.genesis.description);
    let mut skipped = 0;
    for thread in community.threads() {
        let messages = [&thread.topic].into_iter().chain(&thread.replies);
        for (n, message) in messages.enumerate() {
            let author = message.record.author();
            if let Some(why) = hidden.get(&author)
                && !all
            {
                skipped += 1;
                if n == 0 {
                    _ = writeln!(out, "\n== hidden topic ({})", reason(why));
                }
                continue;
            }
            out.push_str(&show(message, split.contains(&author)));
        }
    }
    if skipped > 0 {
        _ = writeln!(out, "\n{skipped} hidden. Use --all to show them.");
    }
    out
}

fn reason(hidden: &Hidden) -> String {
    match hidden {
        Hidden::Blocked => "you blocked this account".into(),
        Hidden::Listed { list, publisher, reason } => format!("on \"{list}\" by {}: {reason}", publisher.tag()),
    }
}

fn show(message: &Message, split: bool) -> String {
    let record = &message.record;
    let (nickname, title) = match &record.body {
        Body::Topic(t) => (&t.nickname, Some(&t.title)),
        Body::Post(p) => (&p.nickname, None),
        _ => return String::new(),
    };
    let mut out = String::new();
    let indent = if let Some(title) = title {
        let main = if let Body::Topic(t) = &record.body { t.main_topic.as_deref() } else { None };
        _ = writeln!(out, "\n== {title}{}", main.map(|m| format!(" ({m})")).unwrap_or_default());
        ""
    } else {
        "    "
    };
    let id = &record.id.to_string()[..8];
    _ = write!(out, "{indent}[{id}] {nickname} · {} at {}", record.author().tag(), record.header.time);
    if message.edited {
        out.push_str(" (edited)");
    }
    if split {
        out.push_str(" (warning: this account's key is in use in two places)");
    }
    out.push('\n');
    let text = if message.retracted { "(taken back by its author)" } else { &message.text };
    for line in text.lines() {
        _ = writeln!(out, "{indent}{line}");
    }
    out
}

pub fn graph(graph: &Graph) -> String {
    let mut out = String::new();
    for (id, node) in &graph.nodes {
        let what = match &node.status {
            Status::Found(genesis) => genesis.name.as_str(),
            Status::Unreachable => "(nobody answered)",
            Status::Invalid => "(sent a wrong founding record)",
        };
        _ = writeln!(out, "{}  {} steps away  {what}", &id.to_string()[..8], node.depth);
    }
    for (from, to) in &graph.edges {
        _ = writeln!(out, "{} -> {}", &from.to_string()[..8], &to.to_string()[..8]);
    }
    let loops = graph.loops();
    _ = writeln!(out, "{} communities, {} links, {} loops", graph.nodes.len(), graph.edges.len(), loops.len());
    if graph.truncated {
        out.push_str("There is more beyond the limits.\n");
    }
    out
}
