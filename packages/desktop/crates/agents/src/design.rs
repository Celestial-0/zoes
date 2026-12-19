//! The Design library pocketd keeps: folders and designs as a catalog this client mirrors, and the requests that change it.

pub mod agent;
pub mod editing;
pub mod export;
pub mod follow;
pub mod patch;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher, Hasher};
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

/// The capability of a pocketd that keeps a Design library.
pub const DESIGN_CAP: &str = "design.v1";

/// Starts every request id this module sends, so its acks and refusals are told from every other feature's.
pub(crate) const REQUEST: &str = "design-";

/// A document is at most this many bytes decoded.
pub const MAX_DOCUMENT: usize = 512 * 1024;

/// A folder name is at most this many characters.
pub const MAX_FOLDER_NAME: usize = 60;

/// The name Unfiled is reserved for the designs in no folder.
pub const UNFILED: &str = "Unfiled";

/// A list that keeps being answered with a moved catalog gives up after this many restarts.
const MAX_RESTARTS: u32 = 5;

#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub created_at: i64,
}

#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Design {
    pub id: String,
    /// `None` once the project left the registry.
    #[serde(default)]
    pub project_id: Option<String>,
    /// `None` is Unfiled.
    #[serde(default)]
    pub folder_id: Option<String>,
    pub title: String,
    pub content_rev: i64,
    #[serde(default)]
    pub origin_host_id: String,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

/// Why pocketd refused a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// The catalog or the design moved since the request was built.
    Conflict,
    Invalid,
    NotFound,
    TooLarge,
    NoProject,
    NoPage,
    /// The design is in another project, or from another host, than the chat's.
    Forbidden,
    /// A code a newer pocketd added, or none.
    Other,
}

impl Code {
    fn parse(code: &str) -> Self {
        match code {
            "design_conflict" => Self::Conflict,
            "design_invalid" => Self::Invalid,
            "design_not_found" => Self::NotFound,
            "design_too_large" => Self::TooLarge,
            "design_no_project" => Self::NoProject,
            "design_no_page" => Self::NoPage,
            "design_forbidden" => Self::Forbidden,
            _ => Self::Other,
        }
    }
}

/// What a request asked, kept until pocketd answers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pending {
    List {
        cursor: Option<String>,
    },
    Get {
        design_id: String,
    },
    Import {
        agent_id: String,
        call_id: String,
    },
    Save {
        design_id: String,
        expected_rev: i64,
        document: Vec<u8>,
    },
    FolderCreate {
        create_id: String,
        name: String,
        design_ids: Vec<String>,
    },
    FolderRename {
        folder_id: String,
        name: String,
    },
    FolderDelete {
        folder_id: String,
    },
    Move {
        design_ids: Vec<String>,
        folder_id: Option<String>,
    },
    /// The owner chose this design for the chat.
    Bind {
        design_id: String,
        agent_id: String,
    },
}

impl Pending {
    fn writes(&self) -> bool {
        !matches!(self, Self::List { .. } | Self::Get { .. } | Self::Bind { .. })
    }
}

/// A request to send: its id, which the reply carries back, and what it asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub request: String,
    pub pending: Pending,
    /// The catalog version the request was built against; 0 for those that carry none.
    pub expected_version: i64,
}

/// What an ack of a write says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Acked {
    pub design_id: Option<String>,
    pub folder_id: Option<String>,
    pub content_rev: Option<i64>,
    pub catalog_version: Option<i64>,
}

/// A frame of pocketd's, as `decode` reads it.
#[derive(Debug)]
pub enum Reply {
    Page { request: String, version: i64, folders: Vec<Folder>, designs: Vec<Design>, next: Option<String> },
    Document { request: String, design: Design, bytes: Vec<u8> },
    Ack { request: String, acked: Acked },
    Refused { request: String, code: Code, message: String },
    Changed { version: i64, design_id: Option<String>, content_rev: Option<i64> },
}

/// What a reply that matched a request came to, for the screen to show.
#[derive(Debug, PartialEq, Eq)]
pub enum Done {
    /// The projection was swapped for a whole fresh catalog.
    Listed,
    /// A refresh failed; the last good projection stays.
    ListFailed(String),
    Document {
        design: Design,
        bytes: Vec<u8>,
    },
    DocumentFailed {
        design_id: String,
        code: Code,
        message: String,
    },
    Acked {
        pending: Pending,
        acked: Acked,
    },
    Refused {
        pending: Pending,
        code: Code,
        message: String,
    },
    /// A design's content moved: an open document of it is to be read again.
    Changed {
        design_id: String,
        content_rev: i64,
    },
    /// The connection dropped with this write unanswered; whether it landed is known once the catalog is read again.
    Unknown(Pending),
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Load {
    /// Nothing asked for yet.
    #[default]
    Idle,
    /// The first read of the catalog is under way.
    Loading,
    Ready,
    /// The first read failed; with the last good catalog kept, a failed refresh is `stale` instead.
    Failed(String),
}

#[derive(Debug)]
struct Paging {
    version: Option<i64>,
    folders: Vec<Folder>,
    designs: Vec<Design>,
    restarts: u32,
}

/// The library as this client sees it: the last whole catalog pocketd sent, kept while the next is read.
#[derive(Debug, Default)]
pub struct Catalog {
    offered: bool,
    up: bool,
    generation: u64,
    /// Counts the projections swapped in, so a view rebuilds only when the catalog is new.
    revision: u64,
    version: i64,
    folders: Vec<Folder>,
    designs: Vec<Design>,
    load: Load,
    stale: bool,
    dirty: bool,
    paging: Option<Paging>,
    /// By request id. A new connection forgets them all, so a late reply to an earlier one finds nothing to answer.
    pending: HashMap<String, Pending>,
    asks: VecDeque<Ask>,
    done: VecDeque<Done>,
}

impl Catalog {
    /// A pocketd said hello: Design is offered when it lists the capability. Whatever was in flight is lost with the old connection.
    pub fn connected(&mut self, caps: &[String]) {
        self.lose_requests();
        self.offered = caps.iter().any(|c| c == DESIGN_CAP);
        self.up = true;
        self.dirty = self.offered;
        self.stale |= self.offered && self.load != Load::Idle;
        if !self.offered {
            *self = Self { generation: self.generation, revision: self.revision + 1, done: std::mem::take(&mut self.done), ..Self::default() };
        }
    }

    /// The link dropped: the projection stays as the last good one, marked behind.
    pub fn link_down(&mut self) {
        self.lose_requests();
        self.up = false;
        self.stale = self.load != Load::Idle;
    }

    fn lose_requests(&mut self) {
        self.generation += 1;
        self.paging = None;
        self.asks.clear();
        let mut lost: Vec<_> = self.pending.drain().filter(|(_, p)| p.writes()).collect();
        lost.sort_by(|a, b| a.0.cmp(&b.0));
        self.done.extend(lost.into_iter().map(|(_, p)| Done::Unknown(p)));
        if self.load == Load::Loading {
            self.load = Load::Idle;
        }
    }

    pub fn offered(&self) -> bool {
        self.offered
    }

    /// Whether requests can go out: pocketd offers Design and the link is up.
    pub fn online(&self) -> bool {
        self.offered && self.up
    }

    pub fn version(&self) -> i64 {
        self.version
    }

    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    pub fn designs(&self) -> &[Design] {
        &self.designs
    }

    pub fn load(&self) -> &Load {
        &self.load
    }

    /// Whether what is shown may be behind pocketd: offline, or a refresh failed.
    pub fn stale(&self) -> bool {
        self.stale
    }

    /// Whether a refresh of the catalog is under way.
    pub fn refreshing(&self) -> bool {
        self.paging.is_some()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn design(&self, id: &str) -> Option<&Design> {
        self.designs.iter().find(|d| d.id == id)
    }

    pub fn folder(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    /// The requests to send now, oldest first.
    pub fn take_asks(&mut self) -> Vec<Ask> {
        if self.paging.is_none() && self.dirty && self.online() {
            self.start_listing();
        }
        self.asks.drain(..).collect()
    }

    /// What replies came to since last taken.
    pub fn take_done(&mut self) -> Vec<Done> {
        self.done.drain(..).collect()
    }

    /// Whether something is waiting for `take_asks` or `take_done`.
    pub fn waiting(&self) -> bool {
        !self.asks.is_empty() || !self.done.is_empty() || (self.dirty && self.paging.is_none() && self.online())
    }

    /// Reads the catalog again, the first time or after it changed; one read runs at a time, a change meanwhile reads once more after.
    pub fn refresh(&mut self) {
        self.dirty = true;
    }

    fn start_listing(&mut self) {
        self.dirty = false;
        let restarts = self.paging.take().map_or(0, |p| p.restarts);
        self.paging = Some(Paging { version: None, folders: Vec::new(), designs: Vec::new(), restarts });
        if matches!(self.load, Load::Idle | Load::Failed(_)) {
            self.load = Load::Loading;
        }
        self.queue(Pending::List { cursor: None });
    }

    fn track(&mut self, pending: Pending, expected_version: i64) -> Ask {
        let request = request_id();
        self.pending.insert(request.clone(), pending.clone());
        Ask { request, pending, expected_version }
    }

    fn queue(&mut self, pending: Pending) {
        let ask = self.track(pending, 0);
        self.asks.push_back(ask);
    }

    fn ask(&mut self, pending: Pending) -> Option<Ask> {
        let expected = self.version;
        self.online().then(|| self.track(pending, expected))
    }

    pub fn get(&mut self, design_id: &str) -> Option<Ask> {
        self.ask(Pending::Get { design_id: design_id.into() })
    }

    /// Binds the chat to the design, and makes this desktop where its reviews and activity go. Sent again after a reconnect: nothing of it outlives the connection.
    pub fn bind(&mut self, design_id: &str, agent_id: &str) -> Option<Ask> {
        self.ask(Pending::Bind { design_id: design_id.into(), agent_id: agent_id.into() })
    }

    pub fn import(&mut self, agent_id: &str, call_id: &str) -> Option<Ask> {
        self.ask(Pending::Import { agent_id: agent_id.into(), call_id: call_id.into() })
    }

    pub fn save(&mut self, design_id: &str, expected_rev: i64, document: Vec<u8>) -> Option<Ask> {
        self.ask(Pending::Save { design_id: design_id.into(), expected_rev, document })
    }

    /// Makes a folder, with `design_ids` moved into it in the same step. `create_id` is kept by the caller to send the same request again.
    pub fn create_folder(&mut self, create_id: &str, name: &str, design_ids: Vec<String>) -> Option<Ask> {
        self.ask(Pending::FolderCreate { create_id: create_id.into(), name: name.into(), design_ids })
    }

    pub fn rename_folder(&mut self, folder_id: &str, name: &str) -> Option<Ask> {
        self.ask(Pending::FolderRename { folder_id: folder_id.into(), name: name.into() })
    }

    pub fn delete_folder(&mut self, folder_id: &str) -> Option<Ask> {
        self.ask(Pending::FolderDelete { folder_id: folder_id.into() })
    }

    /// `folder_id` of `None` is Unfiled.
    pub fn move_designs(&mut self, design_ids: Vec<String>, folder_id: Option<&str>) -> Option<Ask> {
        self.ask(Pending::Move { design_ids, folder_id: folder_id.map(str::to_string) })
    }

    /// Takes what pocketd sent. A reply to a request of an earlier connection, or to none this client sent, is dropped.
    pub fn apply(&mut self, reply: Reply) {
        match reply {
            Reply::Changed { version, design_id, content_rev } => {
                if !self.offered {
                    return;
                }
                if version > self.version {
                    self.dirty = true;
                }
                if let (Some(design_id), Some(content_rev)) = (design_id, content_rev) {
                    self.done.push_back(Done::Changed { design_id, content_rev });
                }
            }
            Reply::Page { request, version, folders, designs, next } => {
                let Some(Pending::List { .. }) = self.answered(&request) else { return };
                self.page(version, folders, designs, next);
            }
            Reply::Document { request, design, bytes } => {
                let Some(Pending::Get { design_id }) = self.answered(&request) else { return };
                if design.id == design_id {
                    self.done.push_back(Done::Document { design, bytes });
                }
            }
            Reply::Ack { request, acked } => {
                let Some(pending) = self.answered(&request) else { return };
                if acked.catalog_version.is_some_and(|v| v > self.version) {
                    self.dirty = true;
                }
                self.done.push_back(Done::Acked { pending, acked });
            }
            Reply::Refused { request, code, message } => {
                let Some(pending) = self.answered(&request) else { return };
                self.refused(pending, code, message);
            }
        }
    }

    fn answered(&mut self, request: &str) -> Option<Pending> {
        self.pending.remove(request)
    }

    fn page(&mut self, version: i64, folders: Vec<Folder>, designs: Vec<Design>, next: Option<String>) {
        let Some(mut paging) = self.paging.take() else { return };
        if paging.version.is_some_and(|v| v != version) {
            self.paging = Some(paging);
            return self.restart();
        }
        paging.version = Some(version);
        if paging.folders.is_empty() {
            paging.folders = folders;
        }
        paging.designs.extend(designs);
        match next {
            Some(cursor) => {
                self.paging = Some(paging);
                self.queue(Pending::List { cursor: Some(cursor) });
            }
            None => {
                self.version = version;
                self.folders = paging.folders;
                self.designs = paging.designs;
                self.revision += 1;
                self.load = Load::Ready;
                self.stale = false;
                self.done.push_back(Done::Listed);
            }
        }
    }

    fn restart(&mut self) {
        let restarts = self.paging.as_ref().map_or(0, |p| p.restarts) + 1;
        if restarts > MAX_RESTARTS {
            self.paging = None;
            return self.list_failed("The library keeps changing. Try again.".into());
        }
        self.start_listing();
        if let Some(p) = self.paging.as_mut() {
            p.restarts = restarts;
        }
    }

    fn list_failed(&mut self, message: String) {
        match self.load {
            Load::Ready => self.stale = true,
            _ => self.load = Load::Failed(message.clone()),
        }
        self.done.push_back(Done::ListFailed(message));
    }

    fn refused(&mut self, pending: Pending, code: Code, message: String) {
        match pending {
            Pending::List { .. } if code == Code::Conflict => self.restart(),
            Pending::List { .. } => {
                self.paging = None;
                self.list_failed(message);
            }
            Pending::Get { design_id } => self.done.push_back(Done::DocumentFailed { design_id, code, message }),
            pending => {
                if code == Code::Conflict {
                    self.dirty = true;
                }
                self.done.push_back(Done::Refused { pending, code, message });
            }
        }
    }
}

/// A fresh request id.
pub fn request_id() -> String {
    format!("{REQUEST}{}", crate::ids::NEXT.fetch_add(1, Ordering::Relaxed))
}

/// An id for a folder this client creates: a UUIDv7, so ids from several machines sort by time and never meet.
pub fn new_id() -> String {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let state = std::collections::hash_map::RandomState::new();
    let word = |salt: u64| {
        let mut h = state.build_hasher();
        h.write_u64(salt ^ ms);
        h.finish()
    };
    let (a, b) = (word(1), word(2));
    format!("{:08x}-{:04x}-7{:03x}-{:04x}-{:012x}", (ms >> 16) & 0xffff_ffff, ms & 0xffff, a & 0xfff, 0x8000 | (b >> 48) & 0x3fff, b & 0xffff_ffff_ffff)
}

/// Go's `unicode.SimpleFold` orbits have no counterpart in std, so the characters pocketd's `fold` changes come from a
/// table its tests keep current.
fn fold_target(c: char) -> char {
    static TABLE: OnceLock<Vec<(char, char)>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let hex = |s: &str| char::from_u32(u32::from_str_radix(s, 16).expect("fold.txt holds hex")).expect("fold.txt holds characters");
        include_str!("design/fold.txt").lines().filter_map(|l| l.split_once(' ')).map(|(from, to)| (hex(from), hex(to))).collect()
    });
    table.binary_search_by_key(&c, |&(from, _)| from).map_or(c, |i| table[i].1)
}

/// The key two folder names share when they differ only by case, as pocketd computes it.
fn fold(s: &str) -> String {
    s.chars().map(fold_target).collect()
}

/// Why a folder can't be named `name`, with `others` the names of the folders already there; none when it can.
pub fn folder_name_problem<'a>(name: &str, mut others: impl Iterator<Item = &'a str>) -> Option<&'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Some("Give the folder a name.");
    }
    if name.chars().count() > MAX_FOLDER_NAME {
        return Some("Use 60 characters or fewer.");
    }
    if name.chars().any(char::is_control) {
        return Some("Use a name without control characters.");
    }
    let key = fold(name);
    if key == fold(UNFILED) {
        return Some("Unfiled is reserved for designs in no folder.");
    }
    others.any(|o| fold(o.trim()) == key).then_some("A folder with that name already exists.")
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Frame {
    id: String,
    catalog_version: i64,
    folders: Vec<Folder>,
    designs: Vec<Design>,
    next_cursor: Option<String>,
    design: Option<Design>,
    document: String,
    design_id: Option<String>,
    folder_id: Option<String>,
    content_rev: Option<i64>,
    message: String,
    code: String,
}

/// The reply a Design frame of `kind` makes, `raw` being the whole frame; an `ack` or `error` only if it answers a request of this module.
pub(crate) fn decode(kind: &str, raw: &str) -> Option<crate::Event> {
    if !matches!(kind, "design.list" | "design.get" | "design.changed" | "ack" | "error") {
        return None;
    }
    let f: Frame = serde_json::from_str(raw).ok()?;
    let reply = match kind {
        "design.list" => {
            Reply::Page { request: f.id, version: f.catalog_version, folders: f.folders, designs: f.designs, next: f.next_cursor.filter(|c| !c.is_empty()) }
        }
        "design.get" => Reply::Document { request: f.id, design: f.design?, bytes: STANDARD.decode(f.document).ok()? },
        "design.changed" => Reply::Changed { version: f.catalog_version, design_id: f.design_id, content_rev: f.content_rev },
        _ if !f.id.starts_with(REQUEST) => return None,
        "ack" => Reply::Ack {
            request: f.id,
            acked: Acked {
                design_id: f.design_id,
                folder_id: f.folder_id,
                content_rev: f.content_rev,
                catalog_version: (f.catalog_version > 0).then_some(f.catalog_version),
            },
        },
        _ => Reply::Refused { request: f.id, code: Code::parse(&f.code), message: f.message },
    };
    Some(crate::Event::Design(reply))
}

/// The frame that sends `ask`.
pub(crate) fn frame(ask: &Ask) -> serde_json::Value {
    use serde_json::json;
    let id = &ask.request;
    let expected = ask.expected_version;
    match &ask.pending {
        Pending::List { cursor: None } => json!({"type": "design.list", "id": id}),
        Pending::List { cursor: Some(cursor) } => json!({"type": "design.list", "id": id, "cursor": cursor}),
        Pending::Get { design_id } => json!({"type": "design.get", "id": id, "designId": design_id}),
        Pending::Import { agent_id, call_id } => json!({"type": "design.import", "id": id, "agentId": agent_id, "callId": call_id}),
        Pending::Save { design_id, expected_rev, document } => {
            json!({"type": "design.save", "id": id, "designId": design_id, "expectedContentRev": expected_rev, "document": STANDARD.encode(document)})
        }
        Pending::FolderCreate { create_id, name, design_ids } => {
            let mut m = json!({"type": "design.folder.create", "id": id, "createId": create_id, "name": name, "expectedCatalogVersion": expected});
            if !design_ids.is_empty() {
                m["designIds"] = json!(design_ids);
            }
            m
        }
        Pending::FolderRename { folder_id, name } => {
            json!({"type": "design.folder.rename", "id": id, "folderId": folder_id, "name": name, "expectedCatalogVersion": expected})
        }
        Pending::FolderDelete { folder_id } => json!({"type": "design.folder.delete", "id": id, "folderId": folder_id, "expectedCatalogVersion": expected}),
        Pending::Move { design_ids, folder_id } => {
            json!({"type": "design.move", "id": id, "designIds": design_ids, "folderId": folder_id, "expectedCatalogVersion": expected})
        }
        Pending::Bind { design_id, agent_id } => agent::bind_frame(id, design_id, agent_id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, Outbox};
    use serde_json::Value;

    macro_rules! golden_text {
        ($name:literal) => {
            include_str!(concat!("../../../../pocketd/internal/proto/testdata/golden/", $name))
        };
    }

    fn golden(name: &str) -> Value {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../pocketd/internal/proto/testdata/golden/");
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}{name}")).unwrap()).unwrap()
    }

    fn catalog() -> Catalog {
        let mut c = Catalog::default();
        c.connected(&[DESIGN_CAP.into()]);
        c
    }

    fn reply(kind: &str, raw: &str) -> Reply {
        match decode(kind, raw) {
            Some(Event::Design(r)) => r,
            _ => panic!("not a design reply"),
        }
    }

    fn design(id: &str, rev: i64) -> Design {
        Design {
            id: id.into(),
            project_id: Some("p".into()),
            folder_id: None,
            title: id.into(),
            content_rev: rev,
            origin_host_id: "h1".into(),
            created_at: 1,
            updated_at: 2,
        }
    }

    fn page(request: &str, version: i64, designs: Vec<Design>, next: Option<&str>) -> Reply {
        Reply::Page {
            request: request.into(),
            version,
            folders: vec![Folder { id: "f1".into(), name: "Editorial".into(), created_at: 1 }],
            designs,
            next: next.map(str::to_string),
        }
    }

    fn first(c: &mut Catalog) -> Ask {
        c.refresh();
        c.take_asks().remove(0)
    }

    #[test]
    fn the_golden_list_decodes_with_a_design_whose_project_is_gone() {
        let Reply::Page { request, version, folders, designs, next } = reply("design.list", golden_text!("server/design_list.json")) else { panic!("no page") };
        assert_eq!((request.as_str(), version, folders.len(), designs.len(), next.as_deref()), ("d1", 21, 1, 2, Some("c2")));
        assert_eq!(
            (designs[0].project_id.as_deref(), designs[0].folder_id.as_deref(), designs[0].content_rev),
            (Some("p-zoes"), Some("0194b3a0-0000-7000-8000-0000000000f1"), 8)
        );
        assert_eq!((&designs[1].project_id, &designs[1].folder_id, designs[1].title.as_str()), (&None, &None, "Orbit"));
        assert_eq!(folders[0].created_at, 1797650000000);
    }

    #[test]
    fn the_golden_document_decodes_to_its_exact_bytes() {
        let Reply::Document { request, design, bytes } = reply("design.get", golden_text!("server/design_get.json")) else { panic!("no document") };
        assert_eq!((request.as_str(), design.content_rev, bytes.as_slice()), ("d2", 8, b"<h1>Kyoto</h1>".as_slice()));
    }

    #[test]
    fn the_golden_ack_and_change_decode() {
        let raw = golden_text!("server/design_ack.json").replace(r#""d5""#, r#""design-5""#);
        let Reply::Ack { request, acked } = reply("ack", &raw) else { panic!("no ack") };
        assert_eq!(request, "design-5");
        assert_eq!((acked.folder_id.as_deref(), acked.catalog_version, acked.design_id), (Some("0194b3a0-0000-7000-8000-0000000000f1"), Some(22), None));
        let Reply::Changed { version, design_id, content_rev } = reply("design.changed", golden_text!("server/design_changed.json")) else {
            panic!("no change")
        };
        assert_eq!((version, design_id.as_deref(), content_rev), (22, Some("0194b3a0-0000-7000-8000-000000000001"), Some(8)));
    }

    #[test]
    fn only_acks_and_errors_of_this_modules_requests_are_taken() {
        assert!(decode("ack", golden_text!("server/design_ack.json")).is_none());
        assert!(decode("error", r#"{"type":"error","id":"board-3","message":"no","code":"design_conflict"}"#).is_none());
        let Reply::Refused { code, message, .. } = reply("error", r#"{"type":"error","id":"design-3","message":"stale","code":"design_conflict"}"#) else {
            panic!("no refusal")
        };
        assert_eq!((code, message.as_str()), (Code::Conflict, "stale"));
        let Reply::Refused { code, .. } = reply("error", r#"{"type":"error","id":"design-4","message":"x","code":"design_new_thing"}"#) else {
            panic!("no refusal")
        };
        assert_eq!(code, Code::Other);
    }

    #[test]
    fn every_verb_sends_the_golden_frame_but_its_id() {
        let strip = |mut v: Value| {
            v.as_object_mut().unwrap().remove("id");
            v
        };
        let ask = |pending, expected_version| Ask { request: "x".into(), pending, expected_version };
        let doc = b"<h1>Kyoto</h1>".to_vec();
        let (one, two) = ("0194b3a0-0000-7000-8000-000000000001".to_string(), "0194b3a0-0000-7000-8000-000000000002".to_string());
        let folder = "0194b3a0-0000-7000-8000-0000000000f1".to_string();
        let cases = [
            ("client/design_list.json", ask(Pending::List { cursor: Some("c2".into()) }, 0)),
            ("client/design_get.json", ask(Pending::Get { design_id: one.clone() }, 0)),
            ("client/design_import.json", ask(Pending::Import { agent_id: "a1".into(), call_id: "call_7".into() }, 0)),
            ("client/design_save.json", ask(Pending::Save { design_id: one.clone(), expected_rev: 7, document: doc }, 0)),
            (
                "client/design_folder_create.json",
                ask(Pending::FolderCreate { create_id: folder.clone(), name: "Summer".into(), design_ids: vec![one.clone()] }, 21),
            ),
            ("client/design_folder_rename.json", ask(Pending::FolderRename { folder_id: folder.clone(), name: "Summer 2027".into() }, 22)),
            ("client/design_folder_delete.json", ask(Pending::FolderDelete { folder_id: folder }, 23)),
            ("client/design_move.json", ask(Pending::Move { design_ids: vec![one.clone(), two], folder_id: None }, 24)),
            ("client/design_bind.json", ask(Pending::Bind { design_id: one, agent_id: "a1".into() }, 0)),
        ];
        for (name, ask) in cases {
            assert_eq!(strip(frame(&ask)), strip(golden(name)), "{name}");
        }
    }

    #[test]
    fn the_first_list_has_no_cursor_and_a_new_folder_without_designs_has_no_list() {
        let first = frame(&Ask { request: "x".into(), pending: Pending::List { cursor: None }, expected_version: 0 });
        assert!(first.get("cursor").is_none());
        let create = frame(&Ask {
            request: "x".into(),
            pending: Pending::FolderCreate { create_id: "c".into(), name: "A".into(), design_ids: vec![] },
            expected_version: 3,
        });
        assert!(create.get("designIds").is_none());
    }

    #[test]
    fn the_outbox_does_not_need_the_catalog_to_send() {
        let (tx, rx) = std::sync::mpsc::channel::<Value>();
        let out = Outbox::from(tx);
        let mut c = catalog();
        let ask = c.get("d1").unwrap();
        out.design(&ask);
        assert_eq!(rx.try_recv().unwrap()["designId"], "d1");
    }

    #[test]
    fn the_projection_is_swapped_after_the_last_page_and_not_before() {
        let mut c = catalog();
        let a = first(&mut c);
        assert_eq!(c.load(), &Load::Loading);
        c.apply(page(&a.request, 21, vec![design("a", 1)], Some("c2")));
        assert!(c.designs().is_empty() && c.load() == &Load::Loading);
        let more = c.take_asks();
        assert_eq!(more[0].pending, Pending::List { cursor: Some("c2".into()) });
        c.apply(page(&more[0].request, 21, vec![design("b", 1)], None));
        assert_eq!((c.designs().len(), c.version(), c.load()), (2, 21, &Load::Ready));
        assert_eq!(c.take_done(), [Done::Listed]);
    }

    #[test]
    fn a_refresh_keeps_the_last_good_catalog_until_it_is_whole() {
        let mut c = catalog();
        let a = first(&mut c);
        c.apply(page(&a.request, 21, vec![design("a", 1)], None));
        c.take_done();
        let b = first(&mut c);
        assert!(c.refreshing());
        assert_eq!(c.designs().len(), 1);
        c.apply(page(&b.request, 22, vec![design("a", 2), design("b", 1)], None));
        assert_eq!((c.designs().len(), c.version()), (2, 22));
    }

    #[test]
    fn a_catalog_that_moved_mid_paging_restarts_from_the_first_page() {
        let mut c = catalog();
        let a = first(&mut c);
        c.apply(page(&a.request, 21, vec![design("a", 1)], Some("c2")));
        let second = c.take_asks().remove(0);
        c.apply(Reply::Refused { request: second.request, code: Code::Conflict, message: "moved".into() });
        let again = c.take_asks();
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].pending, Pending::List { cursor: None });
        c.apply(page(&again[0].request, 23, vec![design("z", 1)], None));
        assert_eq!((c.designs()[0].id.as_str(), c.version()), ("z", 23));
    }

    #[test]
    fn a_catalog_that_keeps_moving_gives_up_with_the_last_good_one_kept() {
        let mut c = catalog();
        let a = first(&mut c);
        c.apply(page(&a.request, 21, vec![design("a", 1)], None));
        c.take_done();
        let mut ask = first(&mut c);
        for _ in 0..=MAX_RESTARTS {
            c.apply(Reply::Refused { request: ask.request.clone(), code: Code::Conflict, message: "moved".into() });
            match c.take_asks().pop() {
                Some(next) => ask = next,
                None => break,
            }
        }
        assert_eq!((c.designs().len(), c.stale(), c.load()), (1, true, &Load::Ready));
        assert!(matches!(c.take_done().as_slice(), [Done::ListFailed(_)]));
    }

    #[test]
    fn a_first_load_that_fails_is_failed_not_empty() {
        let mut c = catalog();
        let a = first(&mut c);
        c.apply(Reply::Refused { request: a.request, code: Code::Other, message: "boom".into() });
        assert_eq!(c.load(), &Load::Failed("boom".into()));
        assert!(c.designs().is_empty());
    }

    #[test]
    fn a_reply_of_an_earlier_connection_is_dropped() {
        let mut c = catalog();
        let a = first(&mut c);
        c.link_down();
        c.connected(&[DESIGN_CAP.into()]);
        c.take_done();
        c.apply(page(&a.request, 21, vec![design("old", 1)], None));
        assert!(c.designs().is_empty());
        assert_eq!(c.load(), &Load::Idle);
        let again = c.take_asks();
        assert_eq!(again.len(), 1, "a reconnect reads the catalog again");
    }

    #[test]
    fn a_reply_nobody_asked_for_is_dropped() {
        let mut c = catalog();
        c.apply(page("design-999", 21, vec![design("a", 1)], None));
        assert!(c.designs().is_empty());
    }

    #[test]
    fn a_write_unanswered_when_the_link_drops_is_unknown_and_not_replayed() {
        let mut c = catalog();
        let ask = c.move_designs(vec!["a".into()], None).unwrap();
        c.link_down();
        assert_eq!(c.take_done(), [Done::Unknown(ask.pending)]);
        assert!(c.take_asks().is_empty());
        assert!(c.move_designs(vec!["a".into()], None).is_none(), "nothing is sent while offline");
    }

    #[test]
    fn going_down_keeps_the_catalog_and_marks_it_behind() {
        let mut c = catalog();
        let a = first(&mut c);
        c.apply(page(&a.request, 21, vec![design("a", 1)], None));
        c.link_down();
        assert_eq!((c.designs().len(), c.stale(), c.online()), (1, true, false));
        c.connected(&[DESIGN_CAP.into()]);
        assert!(c.stale(), "still behind until read again");
        let again = c.take_asks().remove(0);
        c.apply(page(&again.request, 21, vec![design("a", 1)], None));
        assert!(!c.stale());
    }

    #[test]
    fn a_daemon_without_the_capability_offers_no_design_and_forgets_the_catalog() {
        let mut c = catalog();
        let a = first(&mut c);
        c.apply(page(&a.request, 21, vec![design("a", 1)], None));
        c.connected(&[]);
        assert!(!c.offered() && c.designs().is_empty() && c.take_asks().is_empty());
        assert!(c.get("a").is_none());
    }

    #[test]
    fn a_change_invalidates_once_and_only_a_content_change_reaches_the_open_document() {
        let mut c = catalog();
        let a = first(&mut c);
        c.apply(page(&a.request, 21, vec![design("a", 1)], None));
        c.take_done();
        c.apply(Reply::Changed { version: 22, design_id: None, content_rev: None });
        c.apply(Reply::Changed { version: 23, design_id: None, content_rev: None });
        assert_eq!(c.take_asks().len(), 1, "invalidations coalesce into one read");
        assert!(c.take_done().is_empty());
        c.apply(Reply::Changed { version: 24, design_id: Some("a".into()), content_rev: Some(2) });
        assert_eq!(c.take_done(), [Done::Changed { design_id: "a".into(), content_rev: 2 }]);
    }

    #[test]
    fn a_change_mid_refresh_reads_once_more_after_it() {
        let mut c = catalog();
        let a = first(&mut c);
        c.apply(Reply::Changed { version: 22, design_id: None, content_rev: None });
        assert!(c.take_asks().is_empty(), "one read at a time");
        c.apply(page(&a.request, 21, vec![], None));
        assert_eq!(c.take_asks().len(), 1);
    }

    #[test]
    fn our_own_acked_write_is_read_back_and_a_conflict_is_reported_after_a_read_is_asked() {
        let mut c = catalog();
        let a = first(&mut c);
        c.apply(page(&a.request, 21, vec![design("a", 1)], None));
        c.take_done();
        let ask = c.move_designs(vec!["a".into()], Some("f1")).unwrap();
        assert_eq!(ask.expected_version, 21);
        c.apply(Reply::Ack { request: ask.request, acked: Acked { catalog_version: Some(22), ..Default::default() } });
        assert!(matches!(c.take_done().as_slice(), [Done::Acked { .. }]));
        let read = c.take_asks();
        assert_eq!(read.len(), 1);
        c.apply(page(&read[0].request, 22, vec![design("a", 1)], None));
        c.take_done();
        let late = c.move_designs(vec!["a".into()], None).unwrap();
        c.apply(Reply::Refused { request: late.request, code: Code::Conflict, message: "stale".into() });
        assert!(matches!(c.take_done().as_slice(), [Done::Refused { code: Code::Conflict, .. }]));
        assert_eq!(c.take_asks().len(), 1);
    }

    #[test]
    fn a_document_of_another_design_than_asked_is_dropped() {
        let mut c = catalog();
        let ask = c.get("a").unwrap();
        c.apply(Reply::Document { request: ask.request, design: design("b", 1), bytes: vec![] });
        assert!(c.take_done().is_empty());
    }

    #[test]
    fn folder_names_are_checked_the_way_pocketd_checks_them() {
        let long = "é".repeat(61);
        let ok = "é".repeat(60);
        // Mirrors folderNameCases in pocketd's internal/design/fold_test.go.
        let cases: [(&str, &[&str], bool); 25] = [
            ("Summer", &["Editorial", " Launch assets "], false),
            ("   ", &[], true),
            ("bad\0name", &[], true),
            ("bad\u{7f}name", &[], true),
            ("bad\u{85}name", &[], true),
            ("\u{85}Trimmed\u{85}", &[], false),
            ("unfiled", &[], true),
            ("UNFILED ", &[], true),
            ("unf\u{131}led", &[], false),
            ("editorial", &["Editorial"], true),
            ("launch ASSETS", &[" Launch assets "], true),
            ("STRASSE", &["straße"], false),
            ("straße", &["STRASSE"], false),
            ("STRAẞE", &["straße"], true),
            ("İstanbul", &["istanbul"], false),
            ("ıstanbul", &["ISTANBUL"], false),
            ("istanbul", &["İstanbul"], false),
            ("ΟΔΟΣ", &["οδος"], true),
            ("οδοσ", &["οδος"], true),
            ("\u{212A}", &["k"], true),
            ("\u{17F}", &["S"], true),
            ("µ", &["μ"], true),
            ("ǅ", &["ǆ"], true),
            (&ok, &[], false),
            (&long, &[], true),
        ];
        for (name, others, problem) in cases {
            let got = folder_name_problem(name, others.iter().copied()).is_some();
            assert_eq!(got, problem, "{name:?} against {others:?}");
        }
    }

    #[test]
    fn fold_agrees_with_pocketds_for_every_character() {
        let table: std::collections::HashMap<char, char> = include_str!("design/fold.txt")
            .lines()
            .map(|l| {
                let (from, to) = l.split_once(' ').unwrap();
                (char::from_u32(u32::from_str_radix(from, 16).unwrap()).unwrap(), char::from_u32(u32::from_str_radix(to, 16).unwrap()).unwrap())
            })
            .collect();
        for c in (0..=0x10FFFF).filter_map(char::from_u32) {
            let want = table.get(&c).copied().unwrap_or(c);
            assert_eq!(fold(&c.to_string()).chars().next(), Some(want), "U+{:04X}", c as u32);
        }
    }

    #[test]
    fn a_new_id_is_a_uuid_v7_and_never_repeats() {
        let a = new_id();
        let b = new_id();
        assert_ne!(a, b);
        let parts: Vec<_> = a.split('-').map(str::len).collect();
        assert_eq!(parts, [8, 4, 4, 4, 12]);
        assert_eq!(a.as_bytes()[14], b'7');
        assert!(matches!(a.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
    }
}
