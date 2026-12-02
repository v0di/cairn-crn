use std::{
    collections::VecDeque,
    sync::{
        Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use crate::{RunResult, codec::Id, wallet::random};

const MAX_WATCHERS: usize = 2;
const WATCH_WAIT: Duration = Duration::from_secs(4);
const RELAY_LOG: usize = 256;

#[derive(Default)]
struct Revision {
    number: u64,
    relay: VecDeque<(u64, Id)>,
}

pub(crate) struct Updates {
    epoch: Option<String>,
    revision: Mutex<Revision>,
    changed: Condvar,
    watchers: AtomicUsize,
}

struct WatchPermit<'a>(&'a AtomicUsize);

impl Drop for WatchPermit<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            epoch: random::<8>().ok().map(hex::encode),
            revision: Mutex::default(),
            changed: Condvar::new(),
            watchers: AtomicUsize::new(0),
        }
    }
}

impl Updates {
    pub(crate) fn publish(&self, transaction: Option<Id>) {
        // The state change itself has already committed. Keep notifications
        // advisory if this separate lock has been poisoned.
        if let Ok(mut state) = self.revision.lock() {
            state.number = state.number.wrapping_add(1);
            if let Some(id) = transaction {
                if state.relay.len() == RELAY_LOG {
                    state.relay.pop_front();
                }
                let number = state.number;
                state.relay.push_back((number, id));
            }
            self.changed.notify_all();
        }
    }

    pub(crate) fn watch(&self, known: Option<&str>) -> RunResult<String> {
        let epoch = self.epoch.as_deref().ok_or("wallet-events-unavailable")?;
        let state = self.revision.lock().map_err(|_| "node-state")?;
        let number = state.number;
        let revision = format!("{epoch}{number:016x}");
        if known != Some(&revision) {
            return Ok(revision);
        }
        self.watchers
            .try_update(Ordering::AcqRel, Ordering::Relaxed, |count| {
                (count < MAX_WATCHERS).then_some(count + 1)
            })
            .map_err(|_| "wallet-events-busy")?;
        let _permit = WatchPermit(&self.watchers);
        let (state, _) = self
            .changed
            .wait_timeout_while(state, WATCH_WAIT, |state| state.number == number)
            .map_err(|_| "node-state")?;
        Ok(format!("{epoch}{:016x}", state.number))
    }

    pub(crate) fn recent_transactions(&self, after: u64) -> RunResult<Vec<(u64, Id)>> {
        let state = self.revision.lock().map_err(|_| "node-state")?;
        Ok(state
            .relay
            .iter()
            .filter(|(number, _)| *number > after)
            .take(32)
            .copied()
            .collect())
    }
}
