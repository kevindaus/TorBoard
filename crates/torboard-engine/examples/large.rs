//! Measures how a large community behaves:
//! `cargo run --release --example large -p torboard-engine -- 100000`

use std::time::Instant;
use torboard_core::{
    Account, Body, Community, Outcome, Time,
    record::{Genesis, Post, Topic},
};
use torboard_engine::{Replica, sync::Asker};
use torboard_store::Home;

fn main() -> anyhow::Result<()> {
    let count: i64 = std::env::args().nth(1).map_or(Ok(100_000), |n| n.parse())?;
    let folder = tempfile::tempdir()?;
    let home = Home::open(folder.path())?;
    let accounts: Vec<_> = (0..200).map(|_| Account::create().0).collect();
    let genesis = Genesis {
        name: "Large".into(),
        description: "".into(),
        founder: accounts[0].id(),
        post_seconds: 0,
        join_minutes: 0,
        new_account_posts_per_day: 10,
        forked_from: None,
        nonce: "1".into(),
    };
    let start = Time(1_700_000_000);
    let replica = Replica::found(&home, &accounts[0], genesis, start, &false.into())?;
    let id = replica.community.id;
    let mut community = Community::new(&replica.folder().genesis()?)?;
    let mut lines = Vec::new();
    let mut topic = id;
    for n in 0..count {
        let (account, now) = (&accounts[n as usize % accounts.len()], Time(start.0 + n * 60));
        let (nickname, text, files) = ("someone".into(), "word ".repeat(100), vec![]);
        let body = if n % 50 == 0 {
            Body::Topic(Topic { nickname, main_topic: None, title: format!("Topic {n}"), text, files })
        } else {
            Body::Post(Post { nickname, topic, reply_to: topic, text, files })
        };
        let draft = community.draft(&account.id(), now);
        let record = draft.finish(account, body, &false.into())?.expect("not cancelled");
        if n % 50 == 0 {
            topic = record.id;
        }
        lines.push(record.line.clone());
        assert!(matches!(community.insert(record, now)?, Outcome::Added(_)));
    }
    let lines: Vec<_> = lines.iter().map(String::as_str).collect();
    let bytes = replica.folder().append("recent.jsonl", 0, &lines)?;
    println!("{count} records, {} MiB", bytes >> 20);

    let timed = Instant::now();
    let replica = Replica::open(&home, &id, None)?;
    println!("open and check every signature: {:.1} s", timed.elapsed().as_secs_f64());
    let timed = Instant::now();
    println!("{} threads built in {:.2} s", replica.community.threads().len(), timed.elapsed().as_secs_f64());
    let timed = Instant::now();
    Asker::start(&replica.offered(false, Time::now()))?;
    println!("prepare one sync: {:.2} s", timed.elapsed().as_secs_f64());
    Ok(())
}
