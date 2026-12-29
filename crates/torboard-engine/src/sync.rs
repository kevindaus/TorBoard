//! Finding out which records another member holds, without listing them all.
//! Uses Negentropy: both sides compare fingerprints of ranges and split only
//! the ranges that differ.

use anyhow::Result;
use negentropy::{Id, Negentropy, NegentropyStorageVector};
use std::collections::HashSet;
use torboard_core::{RecordId, Time};

/// Largest message either side sends.
pub const MAX_MESSAGE: u64 = 60_000;

fn set(records: &[(Time, RecordId)]) -> Result<Negentropy<'static, NegentropyStorageVector>> {
    let mut storage = NegentropyStorageVector::with_capacity(records.len());
    for (time, id) in records {
        storage.insert(time.0 as u64, Id::from_byte_array(id.0))?;
    }
    storage.seal()?;
    Ok(Negentropy::owned(storage, MAX_MESSAGE)?)
}

/// The side that asks. It fetches only what it is missing: the other member
/// asks for itself when its turn comes.
pub struct Asker {
    negentropy: Negentropy<'static, NegentropyStorageVector>,
    pub missing: Vec<RecordId>,
    /// What the other member does not have.
    pub lacking: HashSet<RecordId>,
}

impl Asker {
    pub fn start(records: &[(Time, RecordId)]) -> Result<(Self, Vec<u8>)> {
        let mut negentropy = set(records)?;
        let first = negentropy.initiate()?;
        Ok((Self { negentropy, missing: Vec::new(), lacking: HashSet::new() }, first))
    }

    /// Reads an answer. Returns the next question, or `None` when finished.
    pub fn next(&mut self, answer: &[u8]) -> Result<Option<Vec<u8>>> {
        let (mut have, mut need) = (Vec::new(), Vec::new());
        let next = self.negentropy.reconcile_with_ids(answer, &mut have, &mut need)?;
        self.lacking.extend(have.into_iter().map(|id| RecordId(id.to_bytes())));
        self.missing.extend(need.into_iter().map(|id| RecordId(id.to_bytes())));
        Ok(next)
    }
}

/// The side that answers. It keeps nothing between messages.
pub fn answer(records: &[(Time, RecordId)], question: &[u8]) -> Result<Vec<u8>> {
    Ok(set(records)?.reconcile(question)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_differences_take_a_few_small_messages() {
        let all: Vec<_> =
            (0..100_000u32).map(|n| (Time(i64::from(n)), torboard_core::id::sha256(&n.to_le_bytes()))).collect();
        let missing = [5, 50_000, 99_999];
        let mine: Vec<_> =
            all.iter().enumerate().filter(|(n, _)| !missing.contains(n)).map(|(_, record)| *record).collect();
        let (mut asker, first) = Asker::start(&mine).unwrap();
        let (mut question, mut rounds, mut bytes) = (Some(first), 0, 0);
        while let Some(q) = question {
            let a = answer(&all, &q).unwrap();
            rounds += 1;
            bytes += q.len() + a.len();
            question = asker.next(&a).unwrap();
        }
        let mut found = asker.missing;
        let mut expected = missing.map(|n| all[n].1).to_vec();
        found.sort();
        expected.sort();
        assert_eq!(found, expected);
        assert!(rounds <= 5 && bytes < 20_000, "{rounds} rounds, {bytes} bytes");
    }
}
