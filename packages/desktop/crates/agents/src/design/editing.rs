//! A design being edited: what is committed, what is being saved, and the undo and redo that go with it, as plain values.

use std::collections::VecDeque;
use std::sync::Arc;

/// A document, shared between the editor, its history and a save in flight.
pub type Doc = Arc<Vec<u8>>;

pub const MAX_STEPS: usize = 50;

/// The most bytes all the documents of one design's history may hold.
pub const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Saved,
    Saving,
    /// pocketd holds a newer revision than the one this change was made on; the change is kept as a draft.
    Conflict,
    Disconnected,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Edit,
    Undo,
    Redo,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Save {
    pub expected_rev: i64,
    pub document: Doc,
}

#[derive(Default)]
pub struct History {
    past: VecDeque<Doc>,
    future: Vec<Doc>,
}

impl History {
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// An edit landed; `before` is the document it replaced. What could have been redone is gone.
    pub fn did(&mut self, before: Doc) {
        self.future.clear();
        self.past.push_back(before);
        self.trim();
    }

    /// An undo landed; `from` is the document it left.
    pub fn undone(&mut self, from: Doc) {
        self.past.pop_back();
        self.future.push(from);
    }

    /// A redo landed; `from` is the document it left.
    pub fn redone(&mut self, from: Doc) {
        self.future.pop();
        self.past.push_back(from);
        self.trim();
    }

    pub fn clear(&mut self) {
        self.past.clear();
        self.future.clear();
    }

    /// How many steps there are to undo and to redo.
    pub fn steps(&self) -> (usize, usize) {
        (self.past.len(), self.future.len())
    }

    fn undo_target(&self) -> Option<&Doc> {
        self.past.back()
    }

    fn redo_target(&self) -> Option<&Doc> {
        self.future.last()
    }

    fn bytes(&self) -> usize {
        self.past.iter().chain(&self.future).map(|d| d.len()).sum()
    }

    fn trim(&mut self) {
        while self.past.len() > MAX_STEPS || (self.past.len() > 1 && self.bytes() > MAX_BYTES) {
            self.past.pop_front();
        }
    }
}

struct Flight {
    kind: Kind,
    expected_rev: i64,
    next: Doc,
}

/// One design as the pane edits it. A change goes out as one save against the revision held, and is kept as a draft
/// until pocketd acknowledges it; undo and redo are saves too, so history moves only on an acknowledgement.
pub struct Editing {
    rev: i64,
    doc: Doc,
    history: History,
    phase: Phase,
    flight: Option<Flight>,
    draft: Option<(Kind, Doc)>,
    /// Whether the last save's outcome is unknown: the document pocketd holds says whether it landed.
    reconciling: bool,
}

impl Editing {
    pub fn new(rev: i64, doc: Doc) -> Self {
        Self { rev, doc, history: History::default(), phase: Phase::Saved, flight: None, draft: None, reconciling: false }
    }

    pub fn rev(&self) -> i64 {
        self.rev
    }

    pub fn doc(&self) -> &Doc {
        &self.doc
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// The change pocketd has not taken, kept until it does or the user lets it go.
    pub fn draft(&self) -> Option<&Doc> {
        self.draft.as_ref().map(|(_, d)| d)
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    pub fn busy(&self) -> bool {
        self.flight.is_some()
    }

    pub fn reconciling(&self) -> bool {
        self.reconciling
    }

    pub fn can_edit(&self) -> bool {
        self.flight.is_none() && self.draft.is_none()
    }

    pub fn can_undo(&self) -> bool {
        self.can_edit() && self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.can_edit() && self.history.can_redo()
    }

    /// Sends `next` in place of the document held; none while another change is pending or when it changes nothing.
    pub fn edit(&mut self, next: Doc) -> Option<Save> {
        if !self.can_edit() || next == self.doc {
            return None;
        }
        Some(self.send(Kind::Edit, next))
    }

    pub fn undo(&mut self) -> Option<Save> {
        let next = self.history.undo_target().filter(|_| self.can_edit())?.clone();
        Some(self.send(Kind::Undo, next))
    }

    pub fn redo(&mut self) -> Option<Save> {
        let next = self.history.redo_target().filter(|_| self.can_edit())?.clone();
        Some(self.send(Kind::Redo, next))
    }

    /// Sends the draft again, against the revision it was made on; none while its first outcome is unknown.
    pub fn retry(&mut self) -> Option<Save> {
        if self.reconciling || self.phase == Phase::Conflict {
            return None;
        }
        let (kind, next) = self.draft.take()?;
        Some(self.send(kind, next))
    }

    fn send(&mut self, kind: Kind, next: Doc) -> Save {
        self.phase = Phase::Saving;
        self.flight = Some(Flight { kind, expected_rev: self.rev, next: next.clone() });
        Save { expected_rev: self.rev, document: next }
    }

    /// pocketd took the change as revision `rev`.
    pub fn saved(&mut self, rev: i64) {
        let Some(Flight { kind, next, .. }) = self.flight.take() else { return };
        let before = std::mem::replace(&mut self.doc, next);
        match kind {
            Kind::Edit => self.history.did(before),
            Kind::Undo => self.history.undone(before),
            Kind::Redo => self.history.redone(before),
        }
        self.rev = rev;
        self.draft = None;
        self.reconciling = false;
        self.phase = Phase::Saved;
    }

    fn keep(&mut self, phase: Phase) {
        if let Some(Flight { kind, next, .. }) = self.flight.take() {
            self.draft = Some((kind, next));
        }
        self.phase = phase;
    }

    /// pocketd holds a newer revision than the change was made on.
    pub fn conflicted(&mut self) {
        self.keep(Phase::Conflict);
    }

    /// pocketd refused the change.
    pub fn failed(&mut self, why: String) {
        self.keep(Phase::Failed(why));
    }

    /// No answer came for the change: it may or may not have landed.
    pub fn lost(&mut self) {
        let sent = self.flight.is_some();
        self.keep(Phase::Failed("Zoes didn't confirm the save.".into()));
        self.reconciling |= sent;
    }

    pub fn disconnected(&mut self) {
        if self.flight.is_none() && self.draft.is_none() {
            return;
        }
        let sent = self.flight.is_some();
        self.keep(Phase::Disconnected);
        self.reconciling |= sent;
    }

    /// The connection is back: a draft that waited for it is offered again.
    pub fn reconnected(&mut self) {
        if self.phase == Phase::Disconnected && !self.reconciling && self.draft.is_some() {
            self.phase = Phase::Failed("Zoes is back. Retry to save.".into());
        }
    }

    /// The document pocketd holds, read after an unknown outcome: whether the change landed, did not, or lost to another.
    pub fn reconcile(&mut self, rev: i64, doc: Doc) {
        if !self.reconciling {
            return;
        }
        self.reconciling = false;
        match self.draft.take() {
            Some((kind, next)) if doc == next => {
                self.flight = Some(Flight { kind, expected_rev: self.rev, next });
                self.saved(rev);
            }
            Some(draft) if rev == self.rev => {
                self.draft = Some(draft);
                self.phase = Phase::Failed("The save didn't reach Zoes.".into());
            }
            Some(draft) => {
                self.draft = Some(draft);
                self.phase = Phase::Conflict;
            }
            None => {}
        }
    }

    /// pocketd says the design's content is now at `rev`. True when it is to be read now: nothing here is pending to lose.
    pub fn changed(&mut self, rev: i64) -> bool {
        if rev <= self.rev {
            return false;
        }
        if self.reconciling || self.flight.as_ref().is_some_and(|f| rev == f.expected_rev + 1) {
            return false;
        }
        self.history.clear();
        if self.draft.is_some() {
            self.phase = Phase::Conflict;
            self.reconciling = false;
        }
        self.flight.is_none() && self.draft.is_none()
    }

    /// Takes the document pocketd holds in place of everything here: the draft, the history, the revision.
    pub fn reloaded(&mut self, rev: i64, doc: Doc) {
        if self.flight.is_some() {
            return;
        }
        (self.rev, self.doc, self.draft, self.reconciling, self.phase) = (rev, doc, None, false, Phase::Saved);
        self.history.clear();
    }

    pub fn discard_draft(&mut self) {
        self.draft = None;
        self.reconciling = false;
        if self.flight.is_none() {
            self.phase = Phase::Saved;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> Doc {
        Arc::new(text.as_bytes().to_vec())
    }

    fn editing() -> Editing {
        Editing::new(7, doc("a"))
    }

    fn edited(e: &mut Editing, text: &str, rev: i64) {
        assert!(e.edit(doc(text)).is_some());
        e.saved(rev);
    }

    #[test]
    fn an_edit_is_saved_against_the_revision_it_was_made_on_and_is_not_saved_until_acknowledged() {
        let mut e = editing();
        let save = e.edit(doc("b")).unwrap();
        assert_eq!((save.expected_rev, save.document.as_slice()), (7, b"b".as_slice()));
        assert_eq!(e.phase(), &Phase::Saving);
        assert_eq!((e.rev(), e.doc().as_slice()), (7, b"a".as_slice()));
        e.saved(8);
        assert_eq!((e.rev(), e.doc().as_slice(), e.phase()), (8, b"b".as_slice(), &Phase::Saved));
    }

    #[test]
    fn nothing_is_saved_while_a_save_is_in_flight_and_nothing_changes_for_the_same_document() {
        let mut e = editing();
        assert!(e.edit(doc("a")).is_none());
        e.edit(doc("b"));
        assert!(e.edit(doc("c")).is_none());
        assert!(e.undo().is_none() && e.redo().is_none());
        assert!(!e.can_edit() && !e.can_undo());
    }

    #[test]
    fn undo_and_redo_are_fresh_saves_against_the_current_revision() {
        let mut e = editing();
        edited(&mut e, "b", 8);
        edited(&mut e, "c", 9);
        let undo = e.undo().unwrap();
        assert_eq!((undo.expected_rev, undo.document.as_slice()), (9, b"b".as_slice()));
        e.saved(10);
        assert_eq!((e.rev(), e.doc().as_slice()), (10, b"b".as_slice()));
        let redo = e.redo().unwrap();
        assert_eq!((redo.expected_rev, redo.document.as_slice()), (10, b"c".as_slice()));
        e.saved(11);
        assert_eq!(e.doc().as_slice(), b"c");
        assert_eq!(e.history().steps(), (2, 0));
    }

    #[test]
    fn history_moves_only_when_the_save_is_acknowledged() {
        let mut e = editing();
        edited(&mut e, "b", 8);
        e.undo();
        assert_eq!(e.history().steps(), (1, 0));
        e.conflicted();
        assert_eq!(e.history().steps(), (1, 0));
    }

    #[test]
    fn a_new_edit_after_an_undo_clears_what_could_be_redone() {
        let mut e = editing();
        edited(&mut e, "b", 8);
        e.undo();
        e.saved(9);
        assert!(e.can_redo());
        edited(&mut e, "z", 10);
        assert!(!e.can_redo());
        assert!(e.can_undo());
    }

    #[test]
    fn history_keeps_the_latest_fifty_steps() {
        let mut e = editing();
        for n in 0..60 {
            edited(&mut e, &format!("v{n}"), 8 + n);
        }
        assert_eq!(e.history().steps().0, MAX_STEPS);
        let mut undone = 0;
        while e.undo().map(|_| e.saved(100 + undone)).is_some() {
            undone += 1;
        }
        assert_eq!(undone, MAX_STEPS as i64);
        assert_eq!(e.doc().as_slice(), b"v9");
    }

    #[test]
    fn history_drops_its_oldest_documents_past_the_byte_budget_but_keeps_one() {
        let mut h = History::default();
        let big = || Arc::new(vec![b'x'; MAX_BYTES / 2 + 1]);
        h.did(big());
        h.did(big());
        assert_eq!(h.steps().0, 1);
        h.did(Arc::new(vec![b'y'; MAX_BYTES * 2]));
        assert_eq!(h.steps().0, 1);
    }

    #[test]
    fn a_conflict_keeps_the_draft_and_blocks_new_edits_until_it_is_reloaded_or_discarded() {
        let mut e = editing();
        e.edit(doc("b"));
        e.conflicted();
        assert_eq!(e.phase(), &Phase::Conflict);
        assert_eq!(e.draft().map(|d| d.as_slice()), Some(b"b".as_slice()));
        assert!(e.edit(doc("c")).is_none() && e.retry().is_none());
        e.reloaded(9, doc("theirs"));
        assert_eq!((e.rev(), e.doc().as_slice(), e.phase(), e.draft()), (9, b"theirs".as_slice(), &Phase::Saved, None));
        assert!(e.edit(doc("c")).is_some());
    }

    #[test]
    fn a_failed_save_can_be_retried_with_the_same_draft_against_the_same_revision() {
        let mut e = editing();
        e.edit(doc("b"));
        e.failed("disk full".into());
        assert_eq!(e.phase(), &Phase::Failed("disk full".into()));
        assert!(e.edit(doc("c")).is_none(), "a draft is not overwritten");
        let again = e.retry().unwrap();
        assert_eq!((again.expected_rev, again.document.as_slice()), (7, b"b".as_slice()));
        e.saved(8);
        assert_eq!((e.phase(), e.draft()), (&Phase::Saved, None));
    }

    #[test]
    fn a_retried_undo_is_still_an_undo_when_it_lands() {
        let mut e = editing();
        edited(&mut e, "b", 8);
        e.undo();
        e.failed("offline".into());
        e.retry();
        e.saved(9);
        assert_eq!((e.doc().as_slice(), e.history().steps()), (b"a".as_slice(), (0, 1)));
    }

    #[test]
    fn a_discarded_draft_leaves_the_committed_document_as_it_was() {
        let mut e = editing();
        e.edit(doc("b"));
        e.failed("x".into());
        e.discard_draft();
        assert_eq!((e.doc().as_slice(), e.rev(), e.phase()), (b"a".as_slice(), 7, &Phase::Saved));
        assert!(e.edit(doc("c")).is_some());
    }

    #[test]
    fn a_save_whose_outcome_is_unknown_is_checked_against_the_document_pocketd_holds() {
        let mut landed = editing();
        landed.edit(doc("b"));
        landed.lost();
        assert!(landed.reconciling() && landed.retry().is_none());
        landed.reconcile(8, doc("b"));
        assert_eq!((landed.phase(), landed.rev(), landed.reconciling()), (&Phase::Saved, 8, false));

        let mut missed = editing();
        missed.edit(doc("b"));
        missed.lost();
        missed.reconcile(7, doc("a"));
        assert!(matches!(missed.phase(), Phase::Failed(_)) && !missed.reconciling());
        assert!(missed.retry().is_some(), "it did not land, so it may be sent once more");

        let mut moved = editing();
        moved.edit(doc("b"));
        moved.lost();
        moved.reconcile(9, doc("theirs"));
        assert_eq!(moved.phase(), &Phase::Conflict);
        assert_eq!(moved.draft().map(|d| d.as_slice()), Some(b"b".as_slice()));
    }

    #[test]
    fn a_change_seen_while_a_save_is_unaccounted_for_waits_for_the_read_back() {
        let mut e = editing();
        e.edit(doc("b"));
        e.disconnected();
        assert!(!e.changed(8));
        e.reconcile(8, doc("b"));
        assert_eq!((e.phase(), e.rev(), e.draft()), (&Phase::Saved, 8, None));
    }

    #[test]
    fn a_connection_lost_mid_save_leaves_the_draft_and_an_unknown_outcome() {
        let mut e = editing();
        e.edit(doc("b"));
        e.disconnected();
        assert_eq!(e.phase(), &Phase::Disconnected);
        assert!(e.reconciling());
        assert_eq!(e.draft().map(|d| d.as_slice()), Some(b"b".as_slice()));
    }

    #[test]
    fn a_draft_kept_offline_is_offered_for_retry_when_the_connection_returns() {
        let mut e = editing();
        e.disconnected();
        assert_eq!(e.phase(), &Phase::Saved, "nothing unsaved, so nothing to say");
        e.edit(doc("b"));
        e.disconnected();
        e.reconcile(7, doc("a"));
        e.reconnected();
        assert!(matches!(e.phase(), Phase::Failed(_)));
        assert!(e.retry().is_some());
    }

    #[test]
    fn a_change_from_elsewhere_clears_history_and_asks_for_a_reload_when_nothing_is_pending() {
        let mut e = editing();
        edited(&mut e, "b", 8);
        assert!(e.changed(9));
        assert!(!e.can_undo());
        e.reloaded(9, doc("theirs"));
        assert!(!e.changed(9), "a revision already held is no change");
        assert!(!e.changed(3));
    }

    #[test]
    fn the_echo_of_our_own_save_is_not_a_change_from_elsewhere() {
        let mut e = editing();
        edited(&mut e, "b", 8);
        e.edit(doc("c"));
        assert!(!e.changed(9), "the next revision while ours is in flight is ours");
        e.saved(9);
        assert!(e.can_undo());
        assert!(!e.changed(9));
    }

    #[test]
    fn a_change_from_elsewhere_while_a_draft_waits_never_replaces_the_draft() {
        let mut e = editing();
        e.edit(doc("b"));
        e.failed("x".into());
        assert!(!e.changed(9));
        assert_eq!(e.phase(), &Phase::Conflict);
        assert_eq!(e.draft().map(|d| d.as_slice()), Some(b"b".as_slice()));
    }

    #[test]
    fn a_reload_in_the_middle_of_a_save_is_ignored() {
        let mut e = editing();
        e.edit(doc("b"));
        e.reloaded(9, doc("theirs"));
        assert_eq!((e.rev(), e.phase()), (7, &Phase::Saving));
    }
}
