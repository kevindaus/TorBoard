//! A segment is a plain text file of records, one per line, ordered by time
//! and then ID. It never changes and is named by its SHA-256 hash.

use anyhow::{Context, Result, ensure};
use torboard_core::{Body, Community, Record, RecordId, id::sha256};

pub fn seal<'a>(records: impl Iterator<Item = &'a Record>) -> Vec<u8> {
    let mut records: Vec<_> = records.collect();
    records.sort_by_key(|r| r.order());
    records.iter().flat_map(|r| [r.line.as_bytes(), b"\n"].concat()).collect()
}

/// Checks a whole segment file. A single changed byte fails.
pub fn verify(bytes: &[u8], expected: &RecordId, community: &Community) -> Result<Vec<Record>> {
    let actual = sha256(bytes);
    ensure!(actual == *expected, "the file's hash is {actual}, not {expected}");
    let text = std::str::from_utf8(bytes).context("not a text file")?;
    ensure!(text.ends_with('\n'), "the file is cut short");
    let mut records: Vec<Record> = Vec::new();
    for (at, line) in text.lines().enumerate() {
        let check = || -> Result<Record> {
            let record = Record::parse(line)?;
            if matches!(record.body, Body::Genesis(_)) {
                ensure!(record.id == community.id, "belongs to another community");
            } else {
                community.check_alone(&record)?;
            }
            if let Some(last) = records.last() {
                ensure!(last.order() < record.order(), "out of order, or repeated");
            }
            Ok(record)
        };
        records.push(check().with_context(|| format!("line {}", at + 1))?);
    }
    Ok(records)
}

/// The hash in a segment's file name.
pub fn hash_in_name(name: &str) -> Option<RecordId> {
    name.strip_suffix(".jsonl")?.rsplit('_').next()?.parse().ok()
}
