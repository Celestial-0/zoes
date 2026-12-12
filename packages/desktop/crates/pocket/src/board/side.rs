use super::logic::Reach;
use crate::bots::origin::Filer;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use theme::Token;
use ui::Face;

pub(crate) struct Extra {
    pub(crate) reach: Reach,
    pub(crate) key: Option<String>,
    pub(crate) branch: Option<String>,
    pub(crate) activity: Option<String>,
    pub(crate) asking: Option<String>,
    pub(crate) answer: Option<String>,
    pub(crate) question: bool,
    pub(crate) pr: Option<Pr>,
    pub(crate) diff: Option<(usize, usize)>,
    pub(crate) filer: Option<Filer>,
}

/// A bot the Board can filter by and hand a ticket to.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct BotChoice {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) face: Face,
    pub(crate) paused: bool,
}

pub(crate) struct Pr {
    pub(crate) glyph: (&'static str, Token),
    pub(crate) number: u32,
    pub(crate) green: bool,
}

pub(crate) struct Project {
    pub(crate) name: String,
    pub(crate) mark: ui::Mark,
}

#[derive(Default)]
pub(crate) struct Side {
    pub(crate) extras: HashMap<String, Extra>,
    pub(crate) detail: Option<Detail>,
    pub(crate) pickable: Vec<String>,
    pub(crate) projects: HashMap<String, Project>,
    pub(crate) labels: HashMap<String, String>,
    pub(crate) installed: HashSet<&'static str>,
    pub(crate) offered: Vec<&'static str>,
    pub(crate) bots: Vec<BotChoice>,
    pub(crate) views: Vec<String>,
    pub(crate) view_on: Option<usize>,
    pub(crate) can_save_view: bool,
    pub(crate) composer_repo: bool,
    /// pocketd takes a status picked by hand, which starts nothing.
    pub(crate) pick_offered: bool,
}

pub(crate) struct Detail {
    pub(crate) repo: Option<Arc<git::Repo>>,
    pub(crate) totals: (usize, usize),
    pub(crate) ask: Option<agents::Permission>,
    pub(crate) machine: String,
    pub(crate) run: Option<Run>,
    pub(crate) pr: Option<(u32, i64)>,
}

pub(crate) struct Run {
    pub(crate) started: i64,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
    pub(crate) access: Option<String>,
}

pub(super) static NO_EXTRA: Extra = Extra {
    reach: Reach { session: false, tree: false },
    key: None,
    branch: None,
    activity: None,
    asking: None,
    answer: None,
    question: false,
    pr: None,
    diff: None,
    filer: None,
};
