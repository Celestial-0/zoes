/// What a read of the design is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Reading {
    Reload,
    Reconcile,
}

/// The read the pane waits on. Other documents of the design come too, as for its thumbnail, and may be older.
#[derive(Default)]
pub(super) struct Reads {
    open: Option<Reading>,
    request: Option<String>,
}

impl Reads {
    pub(super) fn want(&mut self, reading: Reading) {
        (self.open, self.request) = (Some(reading), None);
    }

    pub(super) fn sent(&mut self, request: String) {
        self.request = Some(request);
    }

    pub(super) fn cancel(&mut self) {
        *self = Self::default();
    }

    pub(super) fn waiting(&self) -> bool {
        self.open.is_some()
    }

    pub(super) fn answered(&mut self, request: &str) -> Option<Reading> {
        self.request.take_if(|r| r == request)?;
        self.open.take()
    }
}

#[cfg(test)]
mod tests {
    use super::{Reading, Reads};

    #[test]
    fn only_the_answer_to_its_own_request_ends_a_read() {
        let mut reads = Reads::default();
        reads.want(Reading::Reload);
        assert_eq!(reads.answered("thumbnail"), None, "before its own request is out");
        reads.sent("d2".into());
        assert_eq!(reads.answered("thumbnail"), None);
        assert!(reads.waiting());
        assert_eq!(reads.answered("d2"), Some(Reading::Reload));
        assert!(!reads.waiting());
    }

    #[test]
    fn a_read_asked_again_takes_only_the_newest_answer() {
        let mut reads = Reads::default();
        reads.want(Reading::Reload);
        reads.sent("d1".into());
        reads.want(Reading::Reconcile);
        reads.sent("d2".into());
        assert_eq!(reads.answered("d1"), None);
        assert_eq!(reads.answered("d2"), Some(Reading::Reconcile));
    }
}
