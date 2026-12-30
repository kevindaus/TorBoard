use std::sync::atomic::AtomicBool;
use torboard_core::{
    Account, Body, Community, Error, Outcome, Record, RecordId, Time,
    community::same_name,
    record::{Edit, Genesis, MainTopic, Post, Reference, Retract, Topic},
};

const NOW: Time = Time(1_798_000_000);

fn founded(account: &Account, post_seconds: u64) -> Community {
    let genesis = Genesis {
        name: "Linux Community".into(),
        description: "Test".into(),
        founder: account.id(),
        post_seconds,
        join_minutes: 0,
        new_account_posts_per_day: 10,
        forked_from: None,
        nonce: "1".into(),
    };
    let record = Community::found(genesis, account, NOW, &AtomicBool::new(false)).unwrap().unwrap();
    Community::new(&record.line).unwrap()
}

fn write(c: &Community, account: &Account, body: Body, now: Time) -> Record {
    c.draft(&account.id(), now).finish(account, body, &AtomicBool::new(false)).unwrap().unwrap()
}

fn topic(text: &str) -> Body {
    Body::Topic(Topic {
        nickname: "kevin".into(),
        main_topic: None,
        title: "Hello".into(),
        text: text.into(),
        files: vec![],
    })
}

fn reply(to: RecordId, text: &str) -> Body {
    Body::Post(Post { nickname: "ann".into(), topic: to, reply_to: to, text: text.into(), files: vec![] })
}

fn add(c: &mut Community, account: &Account, body: Body, now: Time) -> RecordId {
    let record = write(c, account, body, now);
    let id = record.id;
    assert!(matches!(c.insert(record, now).unwrap(), Outcome::Added(_)));
    id
}

#[test]
fn changing_any_single_byte_is_noticed() {
    let (account, _) = Account::create();
    let community = founded(&account, 0);
    let record = write(&community, &account, topic("Readable in any text editor."), NOW);
    assert!(record.line.contains("Readable in any text editor."));
    let bytes = record.line.as_bytes();
    for at in 0..bytes.len() {
        for flip in [1, 0x20] {
            let mut changed = bytes.to_vec();
            changed[at] ^= flip;
            if let Ok(line) = std::str::from_utf8(&changed) {
                assert!(Record::parse(line).is_err(), "byte {at} was changed unnoticed: {line}");
            }
        }
    }
}

#[test]
fn a_record_has_one_spelling() {
    let (account, _) = Account::create();
    let community = founded(&account, 0);
    let line = write(&community, &account, topic("Hi"), NOW).line;
    assert_eq!(Record::parse(&format!(" {line}")), Err(Error::NotCanonical));
    let repeated = line.replacen("\"files\":[]", "\"files\":[],\"files\":[]", 1);
    assert_eq!(Record::parse(&repeated), Err(Error::NotCanonical));
    let at = line.find("\"signature\":\"").unwrap() + 13;
    let loud = format!("{}{}{}", &line[..at], line[at..at + 128].to_uppercase(), &line[at + 128..]);
    assert_eq!(Record::parse(&loud), Err(Error::NotCanonical));
}

#[test]
fn control_codes_and_files_are_refused() {
    let (account, _) = Account::create();
    let community = founded(&account, 0);
    let refuse = |body| {
        let draft = community.draft(&account.id(), NOW);
        assert!(draft.finish(&account, body, &AtomicBool::new(false)).is_err());
    };
    refuse(topic("\u{1b}[2Jcleared your terminal"));
    refuse(topic(&"x".repeat(17_000)));
    let fake_name = Topic {
        nickname: "\u{202e}nivek".into(),
        main_topic: None,
        title: "a".into(),
        text: "b".into(),
        files: vec![],
    };
    refuse(Body::Topic(fake_name));
    let file =
        Topic { nickname: "a".into(), main_topic: None, title: "a".into(), text: "b".into(), files: vec!["x".into()] };
    refuse(Body::Topic(file));
}

#[test]
fn records_settle_the_same_way_in_any_order() {
    let (kevin, _) = Account::create();
    let (ann, _) = Account::create();
    let mut original = founded(&kevin, 0);
    let first = add(&mut original, &kevin, topic("one"), NOW);
    let answer = add(&mut original, &ann, reply(first, "typo"), Time(NOW.0 + 5));
    add(&mut original, &ann, Body::Edit(Edit { target: answer, text: "fixed".into() }), Time(NOW.0 + 6));
    add(&mut original, &ann, Body::Edit(Edit { target: first, text: "not mine".into() }), Time(NOW.0 + 7));
    let gone = add(&mut original, &kevin, reply(first, "oops"), Time(NOW.0 + 8));
    add(&mut original, &kevin, Body::Retract(Retract { target: gone }), Time(NOW.0 + 9));

    let genesis = original.get(&original.id).unwrap().line.clone();
    let mut backwards = Community::new(&genesis).unwrap();
    for record in original.records().rev().filter(|r| r.id != original.id) {
        backwards.insert((**record).clone(), Time(NOW.0 + 60)).unwrap();
    }
    assert_eq!(backwards.len(), original.len());
    assert_eq!(backwards.threads(), original.threads());

    let thread = &backwards.threads()[0];
    assert_eq!(thread.topic.text, "one", "only the author can edit a post");
    assert_eq!((thread.replies[0].text.as_str(), thread.replies[0].edited), ("fixed", true));
    assert!(thread.replies[1].retracted);
}

#[test]
fn records_wait_for_the_one_they_follow() {
    let (kevin, _) = Account::create();
    let mut source = founded(&kevin, 0);
    let genesis = source.get(&source.id).unwrap().line.clone();
    let one = write(&source, &kevin, topic("one"), NOW);
    source.insert(one.clone(), NOW).unwrap();
    let two = write(&source, &kevin, topic("two"), NOW);

    let mut late = Community::new(&genesis).unwrap();
    assert_eq!(late.insert(two.clone(), NOW), Ok(Outcome::Waiting(one.id)));
    assert_eq!(late.insert(two, NOW), Ok(Outcome::Known));
    assert_eq!(late.len(), 1);
    let Outcome::Added(added) = late.insert(one, NOW).unwrap() else { panic!() };
    assert_eq!(added.len(), 2);
}

#[test]
fn copied_keys_are_flagged_and_nothing_is_lost() {
    let (kevin, _) = Account::create();
    let mut c = founded(&kevin, 0);
    let (a, b) = (write(&c, &kevin, topic("from my laptop"), NOW), write(&c, &kevin, topic("from a thief"), NOW));
    c.insert(a, NOW).unwrap();
    assert!(c.split_accounts().is_empty());
    c.insert(b, NOW).unwrap();
    assert!(c.split_accounts().contains(&kevin.id()));
    assert_eq!(c.threads().len(), 2);
}

#[test]
fn dates_cannot_run_ahead_or_backwards() {
    let (kevin, _) = Account::create();
    let mut c = founded(&kevin, 0);
    let ahead = write(&c, &kevin, topic("from the future"), Time(NOW.0 + 3600));
    assert_eq!(c.insert(ahead.clone(), NOW), Ok(Outcome::Early));
    assert!(matches!(c.insert(ahead, Time(NOW.0 + 3600)), Ok(Outcome::Added(_))));
    let mut draft = c.draft(&kevin.id(), NOW);
    draft.time = NOW;
    let back = draft.finish(&kevin, topic("backdated"), &AtomicBool::new(false)).unwrap().unwrap();
    assert!(c.insert(back, Time(NOW.0 + 3600)).is_err());
}

#[test]
fn posting_without_solving_the_puzzle_is_refused() {
    let (kevin, _) = Account::create();
    let mut c = founded(&kevin, 1);
    let mut draft = c.draft(&kevin.id(), NOW);
    assert!(draft.effort > 0);
    draft.effort = 0;
    let free = draft.finish(&kevin, topic("free"), &AtomicBool::new(false)).unwrap().unwrap();
    assert_eq!(c.insert(free, NOW), Err(Error::Work));
    add(&mut c, &kevin, topic("paid"), NOW);
}

#[test]
fn the_newest_reference_counts() {
    let (kevin, _) = Account::create();
    let mut c = founded(&kevin, 0);
    let target = RecordId([7; 32]);
    let link = |active| {
        Body::Reference(Reference { community: target, label: "Other".into(), note: "".into(), hints: vec![], active })
    };
    add(&mut c, &kevin, link(true), NOW);
    assert_eq!(c.references().len(), 1);
    add(&mut c, &kevin, link(false), NOW);
    assert_eq!(c.references().len(), 0);
}

#[test]
fn main_topics_come_from_members_and_can_be_taken_back() {
    let ((kevin, _), (ann, _)) = (Account::create(), Account::create());
    let mut c = founded(&kevin, 0);
    let main = |name: &str| Body::MainTopic(MainTopic { name: name.into(), description: "".into() });
    add(&mut c, &kevin, main("Coffee"), NOW);
    let mistake = add(&mut c, &ann, main("Cofee"), Time(NOW.0 + 1));
    add(&mut c, &kevin, Body::Retract(Retract { target: mistake }), Time(NOW.0 + 2));
    assert_eq!(c.main_topics().len(), 2, "only its author can take one back");
    add(&mut c, &ann, Body::Retract(Retract { target: mistake }), Time(NOW.0 + 3));
    assert_eq!(c.main_topics().iter().map(|(_, m)| m.name.as_str()).collect::<Vec<_>>(), ["Coffee"]);
    assert_eq!(same_name(" Local  COFFEE "), same_name("local coffee"));

    let inside = |main_topic: Option<String>| Topic {
        nickname: "ann".into(),
        main_topic,
        title: "Beans".into(),
        text: "Hi".into(),
        files: vec![],
    };
    let with = write(&c, &ann, Body::Topic(inside(Some("Coffee".into()))), Time(NOW.0 + 4)).line;
    assert!(with.contains("\"main_topic\":\"Coffee\""));
    let without = write(&c, &ann, Body::Topic(inside(None)), Time(NOW.0 + 4)).line;
    assert!(!without.contains("main_topic"));
    let null = without.replacen("\"nickname\"", "\"main_topic\":null,\"nickname\"", 1);
    assert_eq!(Record::parse(&null), Err(Error::NotCanonical));
}
