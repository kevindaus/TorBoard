//! What a member is doing, for its owner to see. Kept in memory only.

use serde::Serialize;
use std::{collections::VecDeque, sync::Mutex};
use torboard_core::{RecordId, Time};

/// Events that are remembered.
const EVENTS: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum What {
    /// Fetched records that were missing here.
    Synced { community: RecordId, records: usize },
    /// Records arrived the moment they were written.
    Arrived { community: RecordId, records: usize },
    /// Records from this computer went out. `sent` is false if nobody was
    /// there to take them.
    Written { community: RecordId, records: usize, sent: bool },
    /// Someone connected.
    Connected,
    /// A history file is offered over BitTorrent.
    Sharing { community: RecordId },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    pub time: Time,
    #[serde(flatten)]
    pub what: What,
}

/// How one community compares with other members' copies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Syncing {
    /// Records fetched and wanted, while some are on their way.
    pub progress: Option<(usize, usize)>,
    /// When this copy was last complete, since the program started.
    pub last: Option<Time>,
}

#[derive(Default)]
pub(crate) struct Log(Mutex<VecDeque<Event>>);

impl Log {
    /// Adds an event. Arrivals in a row become one line.
    pub fn note(&self, what: What, time: Time) {
        let mut events = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let (What::Arrived { community, records }, Some(last)) = (&what, events.back_mut())
            && let What::Arrived { community: same, records: sum } = &mut last.what
            && same == community
        {
            *sum += records;
            last.time = time;
            return;
        }
        if events.len() == EVENTS {
            events.pop_front();
        }
        events.push_back(Event { time, what });
    }

    /// The newest first.
    pub fn events(&self) -> Vec<Event> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrivals_in_a_row_are_counted_together() {
        let (a, b, log) = (RecordId([1; 32]), RecordId([2; 32]), Log::default());
        for (at, community) in [a, a, b].into_iter().enumerate() {
            log.note(What::Arrived { community, records: 1 }, Time(at as i64));
        }
        let found: Vec<_> = log.events().into_iter().map(|e| (e.time.0, e.what)).collect();
        let arrived = |community, records| What::Arrived { community, records };
        assert_eq!(found, [(2, arrived(b, 1)), (1, arrived(a, 2))]);
        (0..200).for_each(|n| log.note(What::Connected, Time(n)));
        assert_eq!(log.events().len(), EVENTS);
    }
}
