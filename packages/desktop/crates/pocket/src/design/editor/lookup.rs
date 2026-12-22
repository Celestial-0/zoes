/// Which pick is being looked up in the source. The answer counts only while nothing has taken that pick's place.
#[derive(Default)]
pub(super) struct Lookup {
    last: u64,
    open: bool,
}

impl Lookup {
    pub(super) fn ask(&mut self) -> u64 {
        self.last += 1;
        self.open = true;
        self.last
    }

    pub(super) fn cancel(&mut self) {
        self.open = false;
    }

    pub(super) fn answered(&mut self, ask: u64) -> bool {
        let wanted = self.open && ask == self.last;
        self.open &= !wanted;
        wanted
    }
}

#[cfg(test)]
mod tests {
    use super::Lookup;

    #[test]
    fn an_answer_counts_once() {
        let mut lookup = Lookup::default();
        let ask = lookup.ask();
        assert!(lookup.answered(ask) && !lookup.answered(ask));
    }

    #[test]
    fn an_answer_that_comes_after_the_pick_was_dropped_is_not_taken() {
        let mut lookup = Lookup::default();
        let ask = lookup.ask();
        lookup.cancel();
        assert!(!lookup.answered(ask));
    }

    #[test]
    fn only_the_last_of_two_picks_is_taken_whichever_is_answered_first() {
        let mut lookup = Lookup::default();
        let (first, second) = (lookup.ask(), lookup.ask());
        assert!(!lookup.answered(first) && lookup.answered(second) && !lookup.answered(first));
    }
}
