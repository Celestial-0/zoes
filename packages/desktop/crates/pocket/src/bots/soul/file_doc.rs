//! One bot file open in the editor: its text, the revision a save names as its base, the read or write in flight, and
//! the conflict when the file changed on disk since it was loaded.

use agents::bots::{BotFile, STALE_FILE};
use serde_json::Value;

/// A save to send: `content` over the file at revision `base`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Write {
    pub(crate) content: String,
    pub(crate) base: String,
}

/// After a stale save: read the file again to show the owner theirs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reread;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum DocStatus {
    Loading,
    Saved,
    Unsaved,
    Saving,
    /// The file changed on disk since it was loaded; the owner picks Keep mine or Use theirs.
    Conflict,
    Failed(String),
}

impl DocStatus {
    pub(crate) fn label(&self) -> String {
        match self {
            DocStatus::Loading => "Loading…".into(),
            DocStatus::Saved => "Saved".into(),
            DocStatus::Unsaved => "Unsaved".into(),
            DocStatus::Saving => "Saving…".into(),
            DocStatus::Conflict => "Changed on disk".into(),
            DocStatus::Failed(why) => format!("Couldn't save: {why}"),
        }
    }
}

/// The file on disk after a stale save, once the read brings its text.
#[derive(Clone, Debug, PartialEq)]
struct Theirs {
    revision: String,
    content: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FileDoc {
    pub(crate) bot_id: String,
    pub(crate) path: String,
    loaded: bool,
    /// The revision `saved` is at; a save names it as its base.
    base: String,
    /// The text as pocketd holds it at `base`.
    saved: String,
    /// The text in the editor.
    text: String,
    read: Option<String>,
    /// The write in flight: its request id and the text it sent.
    write: Option<(String, String)>,
    theirs: Option<Theirs>,
    failed: Option<String>,
}

impl FileDoc {
    pub(crate) fn new(bot_id: &str, path: &str) -> Self {
        Self {
            bot_id: bot_id.into(),
            path: path.into(),
            loaded: false,
            base: String::new(),
            saved: String::new(),
            text: String::new(),
            read: None,
            write: None,
            theirs: None,
            failed: None,
        }
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) fn read_only(&self) -> bool {
        read_only(&self.path)
    }

    /// A `bot.file.read` for this file went out as `request`.
    pub(crate) fn reading(&mut self, request: &str) {
        self.read = Some(request.into());
    }

    /// A `bot.file.write` of `content` went out as `request`.
    pub(crate) fn writing(&mut self, request: &str, content: &str) {
        self.write = Some((request.into(), content.into()));
        self.failed = None;
    }

    pub(crate) fn edit(&mut self, text: &str) {
        self.text = text.into();
    }

    /// Whether `request` is one of this file's.
    pub(crate) fn owns(&self, request: &str) -> bool {
        self.read.as_deref() == Some(request) || self.write.as_ref().is_some_and(|(id, _)| id == request)
    }

    /// pocketd sent the file for `request`. Returns the text the editor must now show, if it changes.
    pub(crate) fn on_file(&mut self, request: &str, file: &BotFile) -> Option<String> {
        if self.read.as_deref() == Some(request) {
            self.read = None;
            if self.theirs.is_some() {
                if file.content == self.text {
                    self.settle(&file.revision, &file.content);
                } else {
                    self.theirs = Some(Theirs { revision: file.revision.clone(), content: Some(file.content.clone()) });
                }
                return None;
            }
            self.loaded = true;
            self.settle(&file.revision, &file.content);
            self.text = file.content.clone();
            return Some(self.text.clone());
        }
        if self.write.as_ref().is_some_and(|(id, _)| id == request) {
            let (_, sent) = self.write.take().unwrap_or_default();
            self.settle(&file.revision, &sent);
        }
        None
    }

    /// pocketd refused `request` with `code`. A stale save asks for a read of theirs.
    pub(crate) fn on_error(&mut self, request: &str, code: &str, message: &str, detail: &Value) -> Option<Reread> {
        if self.read.as_deref() == Some(request) {
            self.read = None;
            self.failed = Some(message.into());
            return None;
        }
        if !self.write.as_ref().is_some_and(|(id, _)| id == request) {
            return None;
        }
        self.write = None;
        if code == STALE_FILE {
            let revision = detail.as_str().unwrap_or_default().to_string();
            self.theirs = Some(Theirs { revision, content: None });
            return Some(Reread);
        }
        self.failed = Some(message.into());
        None
    }

    /// The save to send now, if the text changed and nothing else is in the way.
    pub(crate) fn save(&self) -> Option<Write> {
        let blocked = !self.loaded || self.read_only() || self.write.is_some() || self.theirs.is_some();
        (!blocked && self.text != self.saved).then(|| Write { content: self.text.clone(), base: self.base.clone() })
    }

    /// Keep mine: save the owner's text over the file as it is now.
    pub(crate) fn keep_mine(&mut self) -> Option<Write> {
        let revision = self.theirs.take()?.revision;
        self.base = revision;
        self.saved = String::new();
        self.save().or_else(|| Some(Write { content: self.text.clone(), base: self.base.clone() }))
    }

    /// Use theirs: drop the owner's text for the file as it is now. Returns the text the editor must show.
    pub(crate) fn use_theirs(&mut self) -> Option<String> {
        let Theirs { revision, content } = self.theirs.clone()?;
        let content = content?;
        self.theirs = None;
        self.settle(&revision, &content);
        self.text = content.clone();
        Some(content)
    }

    pub(crate) fn status(&self) -> DocStatus {
        if !self.loaded {
            self.failed.clone().map_or(DocStatus::Loading, DocStatus::Failed)
        } else if self.theirs.is_some() {
            DocStatus::Conflict
        } else if self.write.is_some() {
            DocStatus::Saving
        } else if let Some(why) = &self.failed {
            DocStatus::Failed(why.clone())
        } else if self.text != self.saved {
            DocStatus::Unsaved
        } else {
            DocStatus::Saved
        }
    }

    /// Whether the conflict bar can offer its buttons: theirs has arrived.
    pub(crate) fn theirs_ready(&self) -> bool {
        self.theirs.as_ref().is_some_and(|t| t.content.is_some())
    }

    pub(crate) fn conflict_line(&self) -> String {
        format!("{} changed on disk.", self.path.rsplit('/').next().unwrap_or(&self.path))
    }

    fn settle(&mut self, revision: &str, content: &str) {
        self.base = revision.into();
        self.saved = content.into();
        self.theirs = None;
        self.failed = None;
    }
}

/// Whether clients may only read `path`: a skill changes only through a draft the owner approves, and pocketd writes
/// MEMORY.md from the facts.
pub(crate) fn read_only(path: &str) -> bool {
    path != "SOUL.md"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn file(content: &str, revision: &str) -> BotFile {
        BotFile { bot_id: "bot_a".into(), path: "SOUL.md".into(), content: content.into(), revision: revision.into() }
    }

    /// A soul loaded at revision r1 holding "v1".
    fn loaded() -> FileDoc {
        let mut d = FileDoc::new("bot_a", "SOUL.md");
        d.reading("q1");
        assert_eq!(d.on_file("q1", &file("v1", "r1")), Some("v1".to_string()));
        d
    }

    #[test]
    fn a_file_shows_once_its_read_answers_and_nothing_saves_before() {
        let mut d = FileDoc::new("bot_a", "SOUL.md");
        assert_eq!(d.status(), DocStatus::Loading);
        d.edit("typed too early");
        assert_eq!(d.save(), None);
        d.reading("q1");
        assert_eq!(d.on_file("other", &file("x", "r9")), None);
        assert_eq!(d.on_file("q1", &file("v1", "r1")), Some("v1".to_string()));
        assert_eq!(d.status(), DocStatus::Saved);
    }

    #[test]
    fn an_edit_saves_on_blur_against_the_revision_it_was_loaded_from() {
        let mut d = loaded();
        assert_eq!(d.save(), None, "nothing changed");
        d.edit("v2");
        assert_eq!(d.status(), DocStatus::Unsaved);
        assert_eq!(d.save(), Some(Write { content: "v2".into(), base: "r1".into() }));
        d.writing("w1", "v2");
        assert_eq!(d.status(), DocStatus::Saving);
        assert_eq!(d.save(), None, "one write at a time");
        assert_eq!(d.on_file("w1", &file("v2", "r2")), None);
        assert_eq!(d.status(), DocStatus::Saved);
        d.edit("v3");
        assert_eq!(d.save(), Some(Write { content: "v3".into(), base: "r2".into() }));
    }

    #[test]
    fn typing_while_a_save_is_out_leaves_the_rest_unsaved() {
        let mut d = loaded();
        d.edit("v2");
        d.writing("w1", "v2");
        d.edit("v2 and more");
        d.on_file("w1", &file("v2", "r2"));
        assert_eq!(d.status(), DocStatus::Unsaved);
        assert_eq!(d.save(), Some(Write { content: "v2 and more".into(), base: "r2".into() }));
    }

    #[test]
    fn a_stale_save_reads_theirs_and_waits_for_the_owner() {
        let mut d = loaded();
        d.edit("mine");
        d.writing("w1", "mine");
        assert_eq!(d.on_error("w1", STALE_FILE, "", &json!("r2")), Some(Reread));
        d.reading("q2");
        assert_eq!(d.on_file("q2", &file("theirs", "r2")), None, "the editor keeps the owner's text");
        assert_eq!(d.status(), DocStatus::Conflict);
        assert_eq!(d.save(), None, "no save while the bar asks");
        assert_eq!(d.conflict_line(), "SOUL.md changed on disk.");
    }

    #[test]
    fn keep_mine_saves_the_owners_text_over_theirs() {
        let mut d = loaded();
        d.edit("mine");
        d.writing("w1", "mine");
        d.on_error("w1", STALE_FILE, "", &json!("r2"));
        d.reading("q2");
        d.on_file("q2", &file("theirs", "r2"));
        assert_eq!(d.keep_mine(), Some(Write { content: "mine".into(), base: "r2".into() }));
        d.writing("w2", "mine");
        d.on_file("w2", &file("mine", "r3"));
        assert_eq!(d.status(), DocStatus::Saved);
    }

    #[test]
    fn use_theirs_puts_their_text_in_the_editor_and_drops_mine() {
        let mut d = loaded();
        d.edit("mine");
        d.writing("w1", "mine");
        d.on_error("w1", STALE_FILE, "", &json!("r2"));
        d.reading("q2");
        d.on_file("q2", &file("theirs", "r2"));
        assert_eq!(d.use_theirs(), Some("theirs".to_string()));
        assert_eq!(d.status(), DocStatus::Saved);
        assert_eq!(d.save(), None);
    }

    #[test]
    fn a_conflict_over_the_same_text_settles_itself() {
        let mut d = loaded();
        d.edit("same");
        d.writing("w1", "same");
        d.on_error("w1", STALE_FILE, "", &json!("r2"));
        d.reading("q2");
        assert_eq!(d.on_file("q2", &file("same", "r2")), None);
        assert_eq!(d.status(), DocStatus::Saved);
    }

    #[test]
    fn any_other_refusal_keeps_the_text_and_says_why() {
        let mut d = loaded();
        d.edit("v2");
        d.writing("w1", "v2");
        assert_eq!(d.on_error("w1", "", "The bot is gone", &json!(null)), None);
        assert_eq!(d.status(), DocStatus::Failed("The bot is gone".into()));
        assert_eq!(d.status().label(), "Couldn't save: The bot is gone");
        d.edit("v2!");
        assert_eq!(d.save(), Some(Write { content: "v2!".into(), base: "r1".into() }));
    }

    #[test]
    fn only_the_soul_is_written_by_clients() {
        assert!(!read_only("SOUL.md"));
        assert!(read_only("MEMORY.md"));
        assert!(read_only("skills/deploy/SKILL.md"));
        let mut d = FileDoc::new("bot_a", "skills/deploy/SKILL.md");
        d.reading("q1");
        d.on_file("q1", &file("Run it.", "r1"));
        d.edit("changed");
        assert_eq!(d.save(), None);
    }

    #[test]
    fn a_save_says_where_it_stands() {
        assert_eq!([DocStatus::Saving, DocStatus::Unsaved, DocStatus::Saved].map(|s| s.label()), ["Saving…", "Unsaved", "Saved"]);
    }
}
