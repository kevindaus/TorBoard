//! Several copies of one community on disk, synced without a network.

use tempfile::TempDir;
use torboard_core::{
    Account, Body, RecordId, Time,
    record::{BlockEntry, Blocklist, Genesis, Post, Topic},
    time::DAY,
};
use torboard_engine::{
    Replica,
    replica::Hidden,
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
        let replica = Replica::found(&Home::open(dir.path()).unwrap(), &account, genesis, START).unwrap();
        Self { account, replica, dir }
    }

    fn joins(other: &Member, now: Time) -> Self {
        let (dir, account) = (TempDir::new().unwrap(), Account::create().0);
        let genesis = other.replica.card(now).genesis;
        let replica = Replica::join(&Home::open(dir.path()).unwrap(), &genesis, Some(account.id()), now).unwrap();
        Self { account, replica, dir }
    }

    fn topic(&mut self, title: &str, now: Time) -> RecordId {
        let body = Topic { nickname: "a".into(), title: title.into(), text: "x".into(), files: vec![] };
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
    let passed_on = |days| {
        let mut reader = Member::joins(&a, later(days));
        reader.pull(&a, later(days));
        reader.replica.community.len() - 1
    };
    assert_eq!([30, 31, 32, 37].map(passed_on), [3, 6, 8, 8]);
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
    assert_eq!(b.replica.adopt(&info, &bytes, START).unwrap(), 7);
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
