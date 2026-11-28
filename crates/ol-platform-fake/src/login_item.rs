use std::sync::{Mutex, MutexGuard, PoisonError};

use ol_platform_api::{LoginItem, LoginItemError};

#[derive(Default)]
struct State {
    on: bool,
    fail_reads: bool,
    fail_writes: bool,
    ignore_writes: bool,
    reads: usize,
    writes: Vec<bool>,
}

// The answer is kept in memory and starts off; a test can make reads or writes fail, or have Windows keep its answer whatever is set.
#[derive(Default)]
pub struct MemoryLoginItem {
    state: Mutex<State>,
}

impl MemoryLoginItem {
    pub fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // Turned on outside the app, as an earlier run or Task Manager does: no write is counted.
    pub fn turn_on_by_hand(&self) {
        self.state().on = true;
    }

    pub fn fail_reads(&self, fail: bool) {
        self.state().fail_reads = fail;
    }

    pub fn fail_writes(&self, fail: bool) {
        self.state().fail_writes = fail;
    }

    pub fn ignore_writes(&self, ignore: bool) {
        self.state().ignore_writes = ignore;
    }

    pub fn is_on(&self) -> bool {
        self.state().on
    }

    // How often the answer was asked, failed reads included.
    pub fn reads(&self) -> usize {
        self.state().reads
    }

    // Every set asked, in order, failed ones included.
    pub fn writes(&self) -> Vec<bool> {
        self.state().writes.clone()
    }
}

impl LoginItem for MemoryLoginItem {
    fn starts_at_login(&self) -> Result<bool, LoginItemError> {
        let mut state = self.state();
        state.reads += 1;
        if state.fail_reads {
            return Err(LoginItemError::Read);
        }
        Ok(state.on)
    }

    fn set(&self, on: bool) -> Result<(), LoginItemError> {
        let mut state = self.state();
        state.writes.push(on);
        if state.fail_writes {
            return Err(LoginItemError::Write);
        }
        if !state.ignore_writes {
            state.on = on;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_starts_off_and_remembers_the_last_set() {
        let item = MemoryLoginItem::new();
        assert_eq!(item.starts_at_login(), Ok(false));
        assert_eq!(item.set(true), Ok(()));
        assert_eq!(item.starts_at_login(), Ok(true));
        assert_eq!(item.set(false), Ok(()));
        assert_eq!(item.starts_at_login(), Ok(false));
        assert_eq!(item.reads(), 3);
        assert_eq!(item.writes(), [true, false]);
    }

    #[test]
    fn a_failing_port_says_so_in_words_that_name_no_path() {
        let item = MemoryLoginItem::new();
        item.turn_on_by_hand();
        item.fail_reads(true);
        item.fail_writes(true);
        assert_eq!(item.starts_at_login(), Err(LoginItemError::Read));
        assert_eq!(item.set(false), Err(LoginItemError::Write));
        assert!(item.is_on());
        for error in [LoginItemError::Read, LoginItemError::Write] {
            let words = error.to_string();
            assert!(!words.contains(['\\', '/', ':']), "{words}");
        }
    }

    #[test]
    fn writes_windows_ignores_leave_the_answer_as_it_was() {
        let item = MemoryLoginItem::new();
        item.ignore_writes(true);
        assert_eq!(item.set(true), Ok(()));
        assert_eq!(item.starts_at_login(), Ok(false));
        assert_eq!(item.writes(), [true]);
    }
}
