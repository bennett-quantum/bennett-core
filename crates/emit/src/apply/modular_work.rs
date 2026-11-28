//! Work shared by the speculative modular constructions in one apply.

/// Counts work independently of the run-time clock. A proof can spend this
/// allowance only once, including unsuccessful candidates.
pub(super) struct Work {
    remaining: usize,
}

impl Default for Work {
    fn default() -> Self {
        Self { remaining: 1 << 26 }
    }
}

impl Work {
    #[cfg(test)]
    pub(super) fn with_limit(remaining: usize) -> Self {
        Self { remaining }
    }

    pub(super) fn charge(&mut self, units: usize) -> Option<()> {
        self.remaining = match self.remaining.checked_sub(units) {
            Some(remaining) => remaining,
            None => {
                self.remaining = 0;
                return None;
            }
        };
        Some(())
    }
}
