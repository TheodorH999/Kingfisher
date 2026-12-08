//! Undo and redo over snapshots of the editable state.
//!
//! The app feeds the current state in every frame ([`History::observe`]). A change is recorded as one
//! step once the user has finished it (mouse released, text field left), so dragging a slider or
//! typing a name is a single undo step.

pub struct History<T: Clone + PartialEq> {
    undo: Vec<T>,
    redo: Vec<T>,
    /// The state as of the last recorded step (what an undo step would go back to when `observe` sees a change).
    last: Option<T>,
    max: usize,
}

impl<T: Clone + PartialEq> History<T> {
    pub fn new(max: usize) -> Self {
        Self { undo: vec![], redo: vec![], last: None, max }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// All the states there are steps between, oldest first, and which of them is the current one.
    pub fn states(&self) -> (Vec<&T>, usize) {
        (self.undo.iter().chain(&self.last).chain(self.redo.iter().rev()).collect(), self.undo.len())
    }

    /// The state at `index` of [`History::states`], taking all the steps up to it at once. `None` if that is
    /// where we already are.
    pub fn go_to(&mut self, cur: T, index: usize) -> Option<T> {
        self.observe(cur, false);
        let index = index.min(self.undo.len() + self.redo.len());
        if index == self.undo.len() {
            return None;
        }
        let mut target = None;
        while self.undo.len() > index {
            target = self.undo(self.last.clone()?);
        }
        while self.undo.len() < index {
            target = self.redo(self.last.clone()?);
        }
        target
    }

    /// Forget all steps and take `cur` as the starting point (after something that cannot be undone).
    pub fn reset(&mut self, cur: T) {
        self.undo.clear();
        self.redo.clear();
        self.last = Some(cur);
    }

    /// Note the current state. While `settling` (an edit is still going on) a change is not recorded yet.
    pub fn observe(&mut self, cur: T, settling: bool) {
        let Some(last) = &self.last else {
            self.last = Some(cur);
            return;
        };
        if *last == cur || settling {
            return;
        }
        let before = self.last.replace(cur).expect("checked above");
        self.undo.push(before);
        self.redo.clear();
        if self.undo.len() > self.max {
            self.undo.remove(0);
        }
    }

    /// Take the state as it is after applying a step, so the application itself is not seen as an edit.
    pub fn rebase(&mut self, cur: T) {
        self.last = Some(cur);
    }

    /// The state to go back to, if any. `cur` is the state right now (an unfinished edit is kept as a step first).
    pub fn undo(&mut self, cur: T) -> Option<T> {
        self.observe(cur, false);
        let target = self.undo.pop()?;
        if let Some(now) = self.last.replace(target.clone()) {
            self.redo.push(now);
        }
        Some(target)
    }

    pub fn redo(&mut self, cur: T) -> Option<T> {
        self.observe(cur, false);
        let target = self.redo.pop()?;
        if let Some(now) = self.last.replace(target.clone()) {
            self.undo.push(now);
        }
        Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_become_steps_once_settled_and_undo_redo_walk_them() {
        let mut h = History::new(100);
        h.observe(0, false);
        assert!(!h.can_undo());
        // A drag: the value changes over several frames while the mouse is down, one step at release.
        for v in 1..=5 {
            h.observe(v, true);
        }
        assert!(!h.can_undo(), "nothing recorded while settling");
        h.observe(5, false);
        assert_eq!(h.undo.len(), 1);
        h.observe(6, false);
        assert_eq!(h.undo.len(), 2);
        // Undo goes back through the steps, redo forward again.
        assert_eq!(h.undo(6), Some(5));
        assert_eq!(h.undo(5), Some(0), "the drag undoes as one step");
        assert_eq!(h.undo(0), None);
        assert_eq!(h.redo(0), Some(5));
        assert_eq!(h.redo(5), Some(6));
        assert_eq!(h.redo(6), None);
    }

    #[test]
    fn a_new_edit_after_undo_drops_the_redo_steps_and_undo_commits_an_unfinished_edit() {
        let mut h = History::new(100);
        h.observe(1, false);
        h.observe(2, false);
        h.observe(3, false);
        assert_eq!(h.undo(3), Some(2));
        assert!(h.can_redo());
        h.observe(10, false); // an edit instead of redo
        assert!(!h.can_redo());
        assert_eq!(h.undo(10), Some(2));
        // Pressing undo in the middle of an edit keeps the edit as a step first.
        let mut h = History::new(100);
        h.observe(0, false);
        h.observe(7, true);
        assert_eq!(h.undo(7), Some(0));
        assert_eq!(h.redo(0), Some(7));
    }

    #[test]
    fn any_state_can_be_gone_to_at_once() {
        let mut h = History::new(100);
        for v in 0..=4 {
            h.observe(v, false);
        }
        let shown = |h: &History<i32>| {
            let (s, at) = h.states();
            (s.into_iter().copied().collect::<Vec<_>>(), at)
        };
        assert_eq!(shown(&h), (vec![0, 1, 2, 3, 4], 4));
        assert_eq!(h.go_to(4, 1), Some(1));
        assert_eq!(shown(&h), (vec![0, 1, 2, 3, 4], 1), "the later steps stay, to go forward to");
        assert_eq!(h.go_to(1, 1), None, "already there");
        assert_eq!(h.go_to(1, 3), Some(3));
        assert_eq!(h.go_to(3, 99), Some(4), "past the end is the end");
        assert_eq!(h.go_to(4, 0), Some(0));
        // An edit from an earlier state drops what came after it.
        h.observe(9, false);
        assert_eq!(shown(&h), (vec![0, 9], 1));
    }

    #[test]
    fn the_history_is_capped_reset_and_rebase_do_not_count_as_edits() {
        let mut h = History::new(3);
        h.observe(0, false);
        for v in 1..=10 {
            h.observe(v, false);
        }
        assert_eq!(h.undo.len(), 3);
        h.reset(99);
        assert!(!h.can_undo() && !h.can_redo());
        h.rebase(100);
        h.observe(100, false);
        assert!(!h.can_undo(), "rebased state is the new baseline");
    }
}
