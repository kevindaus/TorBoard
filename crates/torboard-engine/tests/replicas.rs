//! Several copies of one community on disk, synced without a network.

use tempfile::TempDir;
use torboard_core::{
    Account, Body, RecordId, Time,
    record::{BlockEntry, Blocklist, Edit, Genesis, MainTopic, Post, Topic},
    time::DAY,
};
use torboard_engine::{
    Replica,
    evidence::{What, collect},
    reading::{Query, Sort},
    replica::{Adopted, Hidden},
    segment::describe,
    sync::{Asker, answer},
};
use torboard_store::Home;

const START: Time = Time(1_790_000_000);

fn later(days: i64) -> Time {
    Time(START.0 + days * DAY)
}

struct Member {
    account: Account,
    replica: Replica,
    dir: TempDir,
}

impl Member {
    fn founder() -> Self {
        let (dir, account) = (TempDir::new().unwrap(), Account::create().0);
        let genesis = Genesis {
            name: "Test".into(),
            description: "".into(),
            founder: account.id(),
            post_seconds: 0,
            join_minutes: 0,
            new_account_posts_per_day: 3,
            forked_from: None,
            nonce: "1".into(),
        };
        let replica =
            Replica::found(&Home::open(dir.path()).unwrap(), &account, genesis, START, &false.into()).unwrap();
        Self { account, replica, dir }
    }

    fn joins(other: &Member, now: Time) -> Self {
        let (dir, account) = (TempDir::new().unwrap(), Account::create().0);
        let genesis = other.replica.card(now).genesis;
        let replica = Replica::join(&Home::open(dir.path()).unwrap(), &genesis, Some(account.id()), now).unwrap();
        Self { account, replica, dir }
    }

    fn topic(&mut self, title: &str, now: Time) -> RecordId {
        let body =
            Topic { nickname: "a".into(), main_topic: None, title: title.into(), text: "x".into(), files: vec![] };
        self.replica.write(&self.account, Body::Topic(body), now).unwrap().id
    }

    fn reply(&mut self, to: RecordId, now: Time) -> RecordId {
        let body = Post { nickname: "b".into(), topic: to, reply_to: to, text: "y".into(), files: vec![] };
        self.replica.write(&self.account, Body::Post(body), now).unwrap().id
    }

    fn pull(&mut self, from: &Member, now: Time) {
        for only_lists in [true, false] {
            let (mut asker, first) = Asker::start(&self.replica.offered(only_lists, now)).unwrap();
            let mut question = Some(first);
            while let Some(q) = question {
                question = asker.next(&answer(&from.replica.offered(only_lists, now), &q).unwrap()).unwrap();
            }
            let lines = from.replica.lines(&asker.missing, usize::MAX, now);
            assert!(self.replica.receive(&lines, now).unwrap().bad.is_empty());
        }
    }

    /// How many of this member's records a newcomer gets from them.
    fn passed_on(&self, now: Time) -> usize {
        let mut reader = Member::joins(self, now);
        reader.pull(self, now);
        reader.replica.community.len() - 1
    }

    fn has(&self, id: &RecordId) -> bool {
        self.replica.community.get(id).is_some()
    }

    fn reopen(&mut self) {
        let home = Home::open(self.dir.path()).unwrap();
        self.replica = Replica::open(&home, &self.replica.community.id, Some(self.account.id())).unwrap();
    }

    fn lines(&self) -> Vec<String> {
        self.replica.community.records().map(|r| r.line.clone()).collect()
    }
}

#[test]
fn three_members_who_posted_apart_end_up_the_same() {
    let mut a = Member::founder();
    let topic = a.topic("hello", START);
    let (mut b, mut c) = (Member::joins(&a, START), Member::joins(&a, START));
    b.pull(&a, START);
    c.pull(&a, START);
    for n in 0..20 {
        let now = Time(START.0 + n);
        a.reply(topic, now);
        b.reply(topic, now);
        c.topic("apart", now);
    }
    a.pull(&b, later(1));
    b.pull(&c, later(1));
    c.pull(&a, later(1));
    a.pull(&c, later(1));
    b.pull(&a, later(1));
    assert_eq!(a.replica.community.len(), 62);
    assert_eq!(a.lines(), b.lines());
    assert_eq!(b.lines(), c.lines());
    a.reopen();
    assert_eq!(a.lines(), c.lines(), "the files hold everything");
}

#[test]
fn two_programs_can_share_a_folder() {
    let mut a = Member::founder();
    let home = Home::open(a.dir.path()).unwrap();
    let mut other = Replica::open(&home, &a.replica.community.id, None).unwrap();
    let id = a.topic("from the command line", START);
    assert_eq!(other.refresh(START).unwrap()[0].id, id);
    let name = a.replica.seal(START).unwrap().unwrap();
    let after = a.topic("after sealing", START);
    assert_eq!(other.refresh(START).unwrap()[0].id, after);
    assert!(a.replica.folder().segment_path(&name).exists());
    a.reopen();
    assert!(a.has(&id) && a.has(&after));
}

#[test]
fn a_listed_account_ends_up_in_limbo() {
    let mut a = Member::founder();
    let mut follower = Member::joins(&a, START);
    let mut open = Member::joins(&a, START);
    let mut spammer = Member::joins(&a, START);
    let old_spam = spammer.topic("buy now", START);
    a.pull(&spammer, START);
    let entry = BlockEntry { account: spammer.account.id(), reason: "spam".into(), example: Some(old_spam) };
    let list = Blocklist { title: "No spam".into(), entries: vec![entry] };
    a.replica.write(&a.account, Body::Blocklist(list), START).unwrap();
    let publisher = a.account.id();
    follower.replica.change_settings(|s| _ = s.lists.insert(publisher)).unwrap();

    let new_spam = spammer.topic("buy more", START);
    follower.pull(&a, START);
    follower.pull(&spammer, START);
    open.pull(&a, START);
    open.pull(&spammer, START);

    assert!(!follower.has(&new_spam) && !follower.has(&old_spam));
    let hidden = follower.replica.hidden();
    assert!(matches!(&hidden[&spammer.account.id()], Hidden::Listed { reason, .. } if reason == "spam"));
    assert!(open.has(&new_spam), "a peer that follows no list still gets it");
    assert_eq!(spammer.replica.community.threads().len(), 2, "the spammer sees nothing unusual");

    // Following the account overrules the list.
    let account = spammer.account.id();
    follower.replica.change_settings(|s| _ = s.followed.insert(account)).unwrap();
    follower.pull(&open, START);
    assert!(follower.has(&new_spam));
}

#[test]
fn a_private_block_only_hides() {
    let mut a = Member::founder();
    let mut b = Member::joins(&a, START);
    let id = a.topic("hello", START);
    let account = a.account.id();
    b.replica.change_settings(|s| _ = s.blocked.insert(account)).unwrap();
    b.pull(&a, START);
    assert_eq!(b.replica.hidden()[&account], Hidden::Blocked);
    let mut c = Member::joins(&a, START);
    c.pull(&b, START);
    assert!(c.has(&id), "still passed on to others");
}

#[test]
fn new_accounts_are_passed_on_slowly() {
    let mut a = Member::founder();
    let mut newcomer = Member::joins(&a, later(30));
    for _ in 0..8 {
        newcomer.topic("eager", later(30));
    }
    a.pull(&newcomer, later(30));
    assert_eq!(a.replica.community.len(), 9, "everything is stored");
    assert_eq!([30, 31, 32, 37].map(|days| a.passed_on(later(days))), [3, 6, 8, 8]);
}

#[test]
fn a_burst_dated_in_the_past_is_passed_on_slowly() {
    let mut a = Member::founder();
    let mut quiet = Member::joins(&a, START);
    quiet.topic("hello", START);
    a.pull(&quiet, START);
    (20..=60).for_each(|day| a.replica.mark_online(later(day)).unwrap());
    // Spread over the past, so that each post costs the least.
    for day in 21..31 {
        quiet.topic("cheap", later(day));
    }
    a.pull(&quiet, later(40));
    quiet.topic("on time", later(40));
    a.pull(&quiet, later(40));
    assert_eq!(a.replica.community.len(), 13, "everything is stored");
    assert_eq!([40, 41, 42, 43].map(|days| a.passed_on(later(days))), [4, 7, 10, 12]);
    a.reopen();
    assert_eq!(a.passed_on(later(41)), 7, "the times of arrival are on disk");
}

#[test]
fn posts_missed_while_this_peer_was_offline_are_not_late() {
    let mut a = Member::founder();
    let mut b = Member::joins(&a, START);
    b.topic("hello", START);
    a.pull(&b, START);
    a.replica.mark_online(later(20)).unwrap();
    for day in 20..30 {
        b.topic("daily", later(day));
    }
    a.replica.mark_online(later(30)).unwrap();
    a.pull(&b, later(30));
    assert_eq!(a.passed_on(later(30)), 11);
}

/// The same account on another computer, with what the first one has so far.
fn twin_of(b: &Member, founder: &Member) -> Member {
    let mut twin = Member::joins(founder, START);
    twin.account = Account::from_secret(&b.account.secret());
    twin.reopen();
    twin.pull(b, START);
    twin
}

#[test]
fn one_account_can_post_from_two_computers_that_are_apart() {
    let mut a = Member::founder();
    let mut b = Member::joins(&a, START);
    let shared = b.topic("shared", START);
    a.pull(&b, START);
    let mut twin = twin_of(&b, &a);
    let edit = |text: &str| Body::Edit(Edit { target: shared, text: text.into() });
    let hour = |n: i64| Time(later(100).0 + n * 3600);
    // The desktop writes more, so its numbers run ahead.
    (0..5).for_each(|_| _ = b.topic("desktop", hour(0)));
    b.replica.write(&b.account, edit("desktop"), hour(1)).unwrap();
    twin.topic("laptop", hour(1));
    twin.replica.write(&twin.account, edit("laptop"), hour(2)).unwrap();
    a.pull(&b, hour(3));
    a.pull(&twin, hour(3));
    assert_eq!(a.passed_on(hour(3)), 9, "nothing is held back");
    twin.pull(&b, hour(3));
    b.pull(&twin, hour(3));
    assert_eq!(b.lines(), twin.lines());
    for member in [&a, &b, &twin] {
        let threads = member.replica.community.threads();
        let text = &threads.iter().find(|t| t.topic.record.id == shared).unwrap().topic.text;
        assert_eq!(text, "laptop", "the later edit counts, though its number is lower");
    }
    // Both go on from the same record.
    let next = twin.topic("together", hour(4));
    b.pull(&twin, hour(4));
    let last = b.topic("still together", hour(5));
    assert_eq!(b.replica.community.get(&last).unwrap().header.previous, Some(next));
}

#[test]
fn an_account_that_splits_to_post_cheaply_is_slowed_down() {
    let mut a = Member::founder();
    let mut b = Member::joins(&a, START);
    b.topic("shared", START);
    a.pull(&b, START);
    let mut twins = [twin_of(&b, &a), twin_of(&b, &a), twin_of(&b, &a)];
    // Fifteen each cost little, but together they would cost more.
    for (n, twin) in twins.iter_mut().enumerate() {
        (0..15).for_each(|_| _ = twin.topic(&format!("many {n}"), later(100)));
        a.pull(twin, later(100));
    }
    assert_eq!(a.replica.community.len(), 47);
    let passed_on = [100, 101, 102].map(|days| a.passed_on(later(days)));
    assert!(passed_on[0] < 46 && passed_on[0] < passed_on[1] && passed_on[1] <= passed_on[0] + 3, "{passed_on:?}");
    // Once those are out, normal posts follow at once again.
    let mut twin = twin_of(&a, &a);
    twin.account = Account::from_secret(&b.account.secret());
    twin.reopen();
    twin.pull(&a, later(120));
    twin.topic("later", later(120));
    a.pull(&twin, later(120));
    assert_eq!(a.passed_on(later(120)), 47);
}

#[test]
fn history_files_leave_out_listed_accounts() {
    let mut a = Member::founder();
    let mut spammer = Member::joins(&a, START);
    let (spam, topic) = (spammer.topic("buy now", START), a.topic("hello", START));
    a.pull(&spammer, START);
    let mut before = Member::joins(&a, START);
    let name = a.replica.seal(START).unwrap().unwrap();
    let bytes = std::fs::read(a.replica.folder().segment_path(&name)).unwrap();
    let info = describe(&bytes, "0".repeat(40)).unwrap();
    before.replica.adopt(&info, &bytes, START).unwrap();
    assert_eq!(before.replica.shareable(), [&name]);

    let entry = BlockEntry { account: spammer.account.id(), reason: "spam".into(), example: None };
    let list = Blocklist { title: "No spam".into(), entries: vec![entry] };
    a.replica.write(&a.account, Body::Blocklist(list), START).unwrap();
    let publisher = a.account.id();
    let mut after = Member::joins(&a, START);
    for member in [&mut before, &mut after] {
        member.replica.change_settings(|s| _ = s.lists.insert(publisher)).unwrap();
        let (mut asker, first) = Asker::start(&member.replica.offered(true, START)).unwrap();
        asker.next(&answer(&a.replica.offered(true, START), &first).unwrap()).unwrap();
        let lines = a.replica.lines(&asker.missing, usize::MAX, START);
        member.replica.receive(&lines, START).unwrap();
    }
    assert!(before.replica.shareable().is_empty(), "a file fetched earlier is no longer handed out");
    assert!(before.has(&spam), "but it is not deleted either");

    let adopted = after.replica.adopt(&info, &bytes, START).unwrap();
    assert_eq!(adopted, Adopted { records: 2, refused: 1 });
    after.reopen();
    assert!(after.has(&topic) && !after.has(&spam));
    assert!(after.replica.folder().segments().unwrap().is_empty());
}

#[test]
fn a_segment_with_one_changed_byte_is_refused() {
    let mut a = Member::founder();
    let topic = a.topic("history", START);
    (0..5).for_each(|n| _ = a.reply(topic, Time(START.0 + n)));
    let name = a.replica.seal(START).unwrap().unwrap();
    assert_eq!(a.replica.seal(START).unwrap(), None);
    let bytes = std::fs::read(a.replica.folder().segment_path(&name)).unwrap();
    let info = describe(&bytes, "0".repeat(40)).unwrap();

    let mut b = Member::joins(&a, START);
    for at in (0..bytes.len()).step_by(97) {
        let mut changed = bytes.clone();
        changed[at] ^= 1;
        assert!(b.replica.adopt(&info, &changed, START).is_err());
    }
    assert_eq!(b.replica.adopt(&info, &bytes, START).unwrap(), Adopted { records: 7, refused: 0 });
    assert_eq!(a.lines(), b.lines());
}

#[test]
fn a_history_file_damaged_on_disk_is_set_aside_and_repaired() {
    let mut a = Member::founder();
    a.topic("history", START);
    let mut b = Member::joins(&a, START);
    b.pull(&a, START);
    let name = b.replica.seal(START).unwrap().unwrap();
    let path = b.replica.folder().segment_path(&name);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("history", "hisTory")).unwrap();
    b.reopen();
    assert_eq!(b.replica.community.len(), 1);
    assert!(path.with_extension("damaged").exists());
    b.pull(&a, START);
    assert_eq!(a.lines(), b.lines());
}

#[test]
fn reading_sorts_quotes_and_hides() {
    let mut a = Member::founder();
    let mut b = Member::joins(&a, START);
    let write = |m: &mut Member, body: Body, at: i64| {
        let now = Time(START.0 + at);
        m.replica.write(&m.account, body, now).unwrap().id
    };
    let post = |title: &str, main: Option<&str>| {
        let main_topic = main.map(Into::into);
        Body::Topic(Topic {
            nickname: "a".into(),
            main_topic,
            title: title.into(),
            text: "é".repeat(500),
            files: vec![],
        })
    };
    let reply = |topic, reply_to, text: &str| {
        Body::Post(Post { nickname: "b".into(), topic, reply_to, text: text.into(), files: vec![] })
    };
    write(&mut a, Body::MainTopic(MainTopic { name: "Coffee".into(), description: "Beans".into() }), 1);
    write(&mut a, Body::MainTopic(MainTopic { name: "Tea".into(), description: "".into() }), 2);
    let old = write(&mut a, post("Old", Some("coffee")), 3);
    let new = write(&mut a, post("New", None), 4);
    b.pull(&a, START);
    let first = write(&mut b, reply(old, old, "First"), 5);
    let second = write(&mut b, reply(old, first, "Secnd"), 6);
    write(&mut b, Body::Edit(Edit { target: second, text: "Second".into() }), 7);
    a.pull(&b, START);

    let names: Vec<_> = a.replica.main_topics().into_iter().map(|m| (m.name, m.description, m.posts)).collect();
    assert_eq!(names, [("Coffee".into(), "Beans".into(), 1), ("Tea".into(), String::new(), 0)]);
    let query = Query { limit: 10, ..Default::default() };
    let ids = |query: &Query| a.replica.posts(query).cards.iter().map(|c| c.id).collect::<Vec<_>>();
    assert_eq!(ids(&query), [old, new], "the latest reply comes first");
    assert_eq!(ids(&Query { sort: Sort::Newest, ..query.clone() }), [new, old]);
    assert_eq!(ids(&Query { main_topic: Some("COFFEE".into()), ..query.clone() }), [old]);
    let short = a.replica.posts(&Query { limit: 1, ..query.clone() });
    assert_eq!((short.cards.len(), short.total), (1, 2));
    assert_eq!(short.cards[0].excerpt.chars().count(), 401);

    let whole = a.replica.whole(&old).unwrap();
    assert_eq!(whole.entries.len(), 3);
    assert_eq!(whole.entries[1].quote, None);
    assert_eq!(whole.entries[2].quote.as_ref().unwrap().text, "First");
    assert_eq!((whole.entries[2].text.as_str(), whole.entries[2].original.as_deref()), ("Second", Some("Secnd")));
    assert!(a.replica.whole(&first).is_none());

    let blocked = b.account.id();
    a.replica.change_settings(|s| _ = s.blocked.insert(blocked)).unwrap();
    assert_eq!(
        a.replica.posts(&query).cards.iter().map(|c| (c.id, c.replies)).collect::<Vec<_>>(),
        [(new, 0), (old, 0)]
    );
    let whole = a.replica.whole(&old).unwrap();
    assert!(whole.entries[0].hidden.is_none() && whole.entries[1].hidden.is_some());
    assert_eq!(whole.entries[2].quote.as_ref().unwrap().text, "", "a quote does not reveal hidden text");
    let author = a.account.id();
    a.replica.change_settings(|s| _ = s.blocked.insert(author)).unwrap();
    assert_eq!((a.replica.posts(&query).total, a.replica.posts(&query).hidden), (0, 2));
    assert_eq!(a.replica.posts(&Query { show_hidden: true, ..query }).total, 2);
    assert!(a.replica.main_topics().is_empty());
}

#[test]
fn a_new_account_knows_what_is_left_today() {
    let mut a = Member::founder();
    let later = |ms| Time(START.0 + ms);
    let left = |a: &Member, now| a.replica.allowance(now).map(|w| (w.left, w.next));
    assert_eq!(left(&a, START), Some((2, START)), "founding counts too");
    a.topic("one", later(1));
    a.topic("two", later(2));
    assert_eq!(left(&a, later(3)), Some((0, later(DAY))));
    a.topic("three", later(3));
    assert_eq!(left(&a, later(4)), Some((0, later(DAY + 1))), "the third waits for a place");
    assert_eq!(left(&a, later(3 * DAY)), Some((3, later(3 * DAY))));
    assert_eq!(left(&a, later(7 * DAY)), None);
}

#[test]
fn evidence_can_be_checked_without_torboard() {
    let mut a = Member::founder();
    let mut b = Member::joins(&a, START);
    let write = |m: &mut Member, body: Body, at: i64| {
        let now = Time(START.0 + at);
        m.replica.write(&m.account, body, now).unwrap().id
    };
    let post = |title: &str, text: &str| {
        let (nickname, title) = ("ana".into(), title.into());
        Body::Topic(Topic { nickname, main_topic: None, title, text: text.into(), files: vec![] })
    };
    let reply = |topic, text: &str| {
        Body::Post(Post { nickname: "ben".into(), topic, reply_to: topic, text: text.into(), files: vec![] })
    };
    let topic = write(&mut a, post("What: a/b?", "Kumusta \"é\" \u{1f600}\ttab"), 1);
    let other = write(&mut a, post("Other", "Not part of it"), 2);
    b.pull(&a, START);
    let forged = write(&mut b, reply(topic, "Yes\n\n[9] ana (0000) posted\u{2028}[8] more"), 3);
    write(&mut b, Body::Edit(Edit { target: forged, text: "No".into() }), 4);
    write(&mut b, reply(other, "Elsewhere"), 5);
    a.pull(&b, START);

    let community = a.replica.community.id;
    let save = |what: What| {
        let evidence = collect(&what, a.replica.evidence(&what).into_iter().collect(), START).unwrap();
        let [(_, readable), (_, records), ..] = &evidence.files;
        (evidence.name.clone(), readable.clone(), records.lines().count(), evidence)
    };
    let (name, readable, records, evidence) = save(What::Thread { community, post: topic });
    assert_eq!((&name[10..], records), (" What a b", 4), "the founding, the post, the reply and its edit");
    assert!(readable.contains("    | Yes\n") && readable.contains("    | No\n") && !readable.contains("Elsewhere"));
    assert!(readable.contains("Changed later in [4]"));
    assert!(!readable.lines().any(|l| l.starts_with("[9]") || l.contains('\u{2028}')), "text cannot pass as a message");
    let (name, _, records, _) = save(What::Message { community, post: other, message: other });
    assert_eq!((&name[10..], records), (" ana in Other", 2));
    let (_, readable, records, _) = save(What::Account { account: b.account.id() });
    assert_eq!(records, 6, "with the two posts that were answered");
    assert!(readable.contains("Elsewhere"));
    let stranger = What::Account { account: Account::create().0.id() };
    assert!(a.replica.evidence(&stranger).is_none());

    let folder = tempfile::tempdir().unwrap();
    for (name, text) in &evidence.files {
        std::fs::write(folder.path().join(name), text).unwrap();
    }
    let check = || {
        let python = if cfg!(windows) { "python" } else { "python3" };
        let out = std::process::Command::new(python).arg(folder.path().join("check.py")).output().unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap())
    };
    let (good, said) = check();
    assert!(good && said.contains("4 correct, 0 wrong"), "{said}");
    let records = folder.path().join("records.jsonl");
    let changed = std::fs::read_to_string(&records).unwrap().replacen("Kumusta", "Kamusta", 1);
    std::fs::write(&records, changed).unwrap();
    let (good, said) = check();
    assert!(!good && said.contains("3 correct, 1 wrong"), "{said}");
}

#[test]
fn a_record_from_another_program_is_noticed_even_when_others_arrive_first() {
    let a = Member::founder();
    let mut b = Member::joins(&a, START);
    let theirs = b.topic("from b", later(1));
    let line = b.replica.community.get(&theirs).unwrap().line.clone();

    // The app watches the folder while another program writes to it.
    let Member { account, replica: mut watching, dir } = a;
    let home = Home::open(dir.path()).unwrap();
    let mut writing = Replica::open(&home, &watching.community.id, Some(account.id())).unwrap();
    let body = Topic { nickname: "a".into(), main_topic: None, title: "mine".into(), text: "x".into(), files: vec![] };
    let mine = writing.write(&account, Body::Topic(body), later(1)).unwrap().id;
    watching.receive(&[line], later(1)).unwrap();
    let noticed: Vec<_> = watching.refresh(later(1)).unwrap().iter().map(|r| r.id).collect();
    assert_eq!(noticed, [mine], "it still has to be sent out");
    assert!(watching.refresh(later(1)).unwrap().is_empty());
}

#[test]
fn a_record_that_a_sync_brought_first_is_still_passed_on() {
    let mut a = Member::founder();
    let mut b = Member::joins(&a, START);
    let id = a.topic("hello", START);
    b.pull(&a, START);
    let line = a.replica.community.get(&id).unwrap().line.clone();
    let mut spreads = |now| {
        let received = b.replica.receive(std::slice::from_ref(&line), now).unwrap();
        b.replica.spreads(&received, &line, now)
    };
    assert!(spreads(Time(START.0 + 60)));
    assert!(!spreads(later(1)), "nobody can make old records go around again");
}

#[test]
fn what_nobody_has_yet_waits_to_be_sent() {
    let mut a = Member::founder();
    let id = a.topic("written offline", START);
    let line = a.replica.community.get(&id).unwrap().line.clone();
    assert_eq!(a.replica.unconfirmed(), [line]);
    a.replica.confirm("someone", [id]).unwrap();
    assert!(a.replica.unconfirmed().is_empty());
}
