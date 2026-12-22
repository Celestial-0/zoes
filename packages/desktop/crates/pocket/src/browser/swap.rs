use std::time::{Duration, Instant};

/// How long a covered page waits for its picture: a hung page may never give one, and would sit over the cover.
const LIMIT: Duration = Duration::from_millis(300);
/// Draws a page stays up for once its picture came. The window presents a draw apart from the page's hiding, so hiding
/// it in the draw that first holds the picture can show neither.
const DRAWS: u8 = 2;

/// A page's swap for the picture drawn in its place while a cover parks it. The page is over the picture, so it
/// parks only once the picture is on screen.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) enum Swap {
    #[default]
    Idle,
    Asked(Instant),
    Drawing {
        draws_left: u8,
    },
}

impl Swap {
    pub(crate) fn ask(&mut self, now: Instant) {
        *self = Self::Asked(now);
    }

    pub(crate) fn answered(&mut self, pictured: bool) {
        if let Self::Asked(_) = self {
            *self = if pictured { Self::Drawing { draws_left: DRAWS } } else { Self::Idle };
        }
    }

    /// Steps one draw; true while the page must stay up through it.
    pub(crate) fn step(&mut self, now: Instant) -> bool {
        *self = match *self {
            Self::Asked(at) if now.duration_since(at) < LIMIT => Self::Asked(at),
            Self::Drawing { draws_left } if draws_left > 0 => Self::Drawing { draws_left: draws_left - 1 },
            _ => Self::Idle,
        };
        self.pending()
    }

    pub(crate) fn pending(self) -> bool {
        self != Self::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::{LIMIT, Swap};
    use std::time::{Duration, Instant};

    #[test]
    fn a_covered_page_stays_up_until_its_picture_has_been_drawn() {
        let now = Instant::now();
        let mut swap = Swap::default();
        swap.ask(now);
        assert!(swap.step(now), "the picture is still being taken");
        assert!(swap.step(now + LIMIT / 2));
        swap.answered(true);
        assert!(swap.step(now), "the draw that first holds the picture");
        assert!(swap.step(now), "the draw that presents it");
        assert!(!swap.step(now));
    }

    #[test]
    fn a_page_that_gives_no_picture_parks_at_once() {
        let now = Instant::now();
        let mut swap = Swap::default();
        swap.ask(now);
        swap.answered(false);
        assert!(!swap.step(now));
    }

    #[test]
    fn a_page_that_never_answers_parks_at_the_limit_and_a_late_picture_does_not_bring_it_back() {
        let now = Instant::now();
        let mut swap = Swap::default();
        swap.ask(now);
        assert!(swap.step(now + LIMIT - Duration::from_millis(1)));
        assert!(!swap.step(now + LIMIT));
        swap.answered(true);
        assert!(!swap.step(now + LIMIT));
    }

    #[test]
    fn a_page_no_picture_was_asked_of_parks_at_once() {
        assert!(!Swap::default().step(Instant::now()));
    }
}
