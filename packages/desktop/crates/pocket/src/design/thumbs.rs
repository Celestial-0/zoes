//! The library's previews: pictures of each design's current revision, made one by one in the background and kept
//! in a bounded cache. A picture is a cache entry only; losing it costs a new one, never the design.

use gpui_kit::RenderImage;
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

const IN_FLIGHT: usize = 2;
const KEPT: usize = 240;
pub(crate) const VIEWPORT: (u32, u32) = (1280, 860);
/// A picture is kept this wide, which is as wide as a card gets on a large display.
pub(super) const WIDTH: u32 = 480;

/// A picture's identity: whose it is, of which revision, at which viewport.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    pub(crate) host: String,
    pub(crate) design: String,
    pub(crate) rev: i64,
    pub(crate) viewport: (u32, u32),
}

impl Key {
    pub(crate) fn new(host: &str, design: &str, rev: i64) -> Self {
        Self { host: host.into(), design: design.into(), rev, viewport: VIEWPORT }
    }
}

impl From<&super::library::Card> for Key {
    fn from(c: &super::library::Card) -> Self {
        Self::new(if c.origin_host_id.is_empty() { "local" } else { &c.origin_host_id }, &c.id, c.content_rev)
    }
}

pub(crate) struct Thumbs<T = Arc<RenderImage>> {
    ready: VecDeque<(Key, T)>,
    /// What the screen shows now, in order; what is not here is dropped from the queue.
    wanted: Vec<Key>,
    started: HashSet<Key>,
    /// The connection `started` was asked on.
    generation: u64,
    /// Pictures that failed, not tried again for the same revision.
    failed: HashSet<Key>,
}

impl<T> Default for Thumbs<T> {
    fn default() -> Self {
        Self { ready: VecDeque::new(), wanted: Vec::new(), started: HashSet::new(), generation: 0, failed: HashSet::new() }
    }
}

impl<T: Clone> Thumbs<T> {
    pub(crate) fn get(&self, key: &Key) -> Option<T> {
        self.ready.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }

    /// What the screen shows now. Returns the keys to start, no more than the bound allows beside those under way; keys
    /// that left the screen before they started are forgotten.
    pub(crate) fn want(&mut self, keys: Vec<Key>) -> Vec<Key> {
        self.wanted = keys.into_iter().filter(|k| self.get(k).is_none() && !self.failed.contains(k)).collect();
        let room = IN_FLIGHT.saturating_sub(self.started.len());
        let next: Vec<Key> = self.wanted.iter().filter(|k| !self.started.contains(*k)).take(room).cloned().collect();
        self.started.extend(next.iter().cloned());
        next
    }

    /// Whether the document that came as `key` was asked for, at whatever revision: the design may have moved on since.
    pub(crate) fn arrived(&mut self, key: &Key) -> bool {
        let asked = self.started.extract_if(|k| (&k.host, &k.design) == (&key.host, &key.design)).count() > 0;
        if asked {
            self.started.insert(key.clone());
        }
        asked
    }

    /// A start ended: with a picture, kept, or without, never tried again for that revision. Whether it is still wanted decides if the picture is kept.
    pub(crate) fn done(&mut self, key: &Key, picture: Option<T>) {
        if !self.started.remove(key) {
            return;
        }
        match picture {
            Some(p) if self.wanted.contains(key) || self.ready.len() < KEPT => {
                self.ready.push_back((key.clone(), p));
                while self.ready.len() > KEPT {
                    self.ready.pop_front();
                }
            }
            Some(_) => {}
            None => _ = self.failed.insert(key.clone()),
        }
    }

    /// A start that never got going, as when the connection was down: tried again when wanted.
    pub(crate) fn cancel(&mut self, key: &Key) {
        self.started.remove(key);
    }

    /// Frees what a connection that ended was asked for: its answers never come.
    pub(crate) fn connection(&mut self, generation: u64) {
        if self.generation != generation {
            self.generation = generation;
            self.started.clear();
        }
    }

    /// `design` could not be read, so no picture of it comes.
    pub(crate) fn unread(&mut self, design: &str) {
        self.failed.extend(self.started.extract_if(|k| k.design == design));
    }

    /// Drops the pictures of `design` and anything under way for it: its content changed.
    pub(crate) fn forget(&mut self, host: &str, design: &str) {
        self.ready.retain(|(k, _)| !(k.host == host && k.design == design));
        self.started.retain(|k| !(k.host == host && k.design == design));
        self.failed.retain(|k| !(k.host == host && k.design == design));
    }

    /// Whether nothing is under way, for a capture to wait on.
    pub(crate) fn idle(&self) -> bool {
        self.started.is_empty()
    }
}

/// A picture made from a capture's PNG, scaled down to `widest` pixels across when it is wider.
pub(crate) fn image_of(png: &[u8], widest: u32) -> Option<Arc<RenderImage>> {
    use image::imageops::FilterType;
    let mut picture = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?;
    if picture.width() > widest {
        picture = picture.resize(widest, u32::MAX, FilterType::Triangle);
    }
    let rgba = picture.into_rgba8();
    let (w, h) = rgba.dimensions();
    let mut bgra = rgba.into_raw();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buffer = image::ImageBuffer::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(design: &str, rev: i64) -> Key {
        Key::new("h1", design, rev)
    }

    #[test]
    fn at_most_two_pictures_are_started_and_the_rest_wait_for_one_to_end() {
        let mut t = Thumbs::<u8>::default();
        let screen: Vec<Key> = (0..5).map(|n| key(&format!("d{n}"), 1)).collect();
        assert_eq!(t.want(screen.clone()), screen[..2].to_vec());
        assert_eq!(t.want(screen.clone()), vec![], "no room while two are under way");
        t.done(&screen[0], Some(1));
        assert_eq!(t.want(screen.clone()), vec![screen[2].clone()]);
        assert_eq!(t.get(&screen[0]), Some(1));
    }

    #[test]
    fn a_design_that_left_the_screen_before_its_turn_is_not_started() {
        let mut t = Thumbs::<u8>::default();
        t.want(vec![key("a", 1), key("b", 1), key("c", 1)]);
        t.done(&key("a", 1), Some(1));
        assert_eq!(t.want(vec![key("d", 1)]), vec![key("d", 1)]);
    }

    #[test]
    fn a_new_revision_is_a_new_picture_and_the_old_one_goes_when_content_changes() {
        let mut t = Thumbs::<u8>::default();
        t.want(vec![key("a", 1)]);
        t.done(&key("a", 1), Some(1));
        assert_eq!(t.want(vec![key("a", 2)]), vec![key("a", 2)]);
        assert_eq!(t.get(&key("a", 2)), None);
        t.forget("h1", "a");
        assert_eq!(t.get(&key("a", 1)), None);
        assert!(t.idle());
    }

    #[test]
    fn a_document_newer_than_the_one_asked_for_takes_over_its_place() {
        let mut t = Thumbs::<u8>::default();
        t.want(vec![key("a", 1)]);
        assert!(!t.arrived(&key("b", 1)));
        assert!(t.arrived(&key("a", 2)));
        t.done(&key("a", 2), Some(1));
        assert!(t.idle());
        assert_eq!(t.get(&key("a", 2)), Some(1));
    }

    #[test]
    fn a_failed_picture_is_not_asked_for_again_for_that_revision() {
        let mut t = Thumbs::<u8>::default();
        t.want(vec![key("a", 1)]);
        t.done(&key("a", 1), None);
        assert_eq!(t.want(vec![key("a", 1)]), vec![]);
        assert_eq!(t.want(vec![key("a", 2)]), vec![key("a", 2)]);
    }

    #[test]
    fn a_lost_connection_frees_both_starts_and_they_are_asked_for_again_on_the_next() {
        let mut t = Thumbs::<u8>::default();
        t.connection(1);
        let screen = vec![key("a", 1), key("b", 1)];
        t.want(screen.clone());
        t.connection(1);
        assert_eq!(t.want(screen.clone()), vec![], "the same connection still owes them");
        t.connection(2);
        assert_eq!(t.want(screen.clone()), screen);
    }

    #[test]
    fn a_design_that_could_not_be_read_gives_its_place_to_the_next_and_is_not_asked_for_again() {
        let mut t = Thumbs::<u8>::default();
        let screen = vec![key("a", 1), key("b", 1), key("c", 1)];
        t.want(screen.clone());
        t.unread("a");
        assert_eq!(t.want(screen), vec![key("c", 1)]);
        t.unread("c");
        t.unread("b");
        assert!(t.idle());
    }

    #[test]
    fn the_cache_keeps_the_latest_pictures_and_forgets_the_oldest() {
        let mut t = Thumbs::<usize>::default();
        for n in 0..KEPT + 10 {
            let k = key(&format!("d{n}"), 1);
            t.want(vec![k.clone()]);
            t.done(&k, Some(n));
        }
        assert_eq!(t.get(&key("d0", 1)), None);
        assert_eq!(t.get(&key(&format!("d{}", KEPT + 9), 1)), Some(KEPT + 9));
    }

    #[test]
    fn an_answer_nobody_awaits_is_ignored() {
        let mut t = Thumbs::<u8>::default();
        t.done(&key("a", 1), Some(1));
        assert_eq!(t.get(&key("a", 1)), None);
        assert!(!t.arrived(&key("a", 1)));
    }

    #[test]
    fn a_picture_wider_than_a_card_is_scaled_down_before_it_is_kept() {
        let wide = image::RgbaImage::from_pixel(1280, 860, image::Rgba([10, 20, 30, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        wide.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let made = image_of(png.get_ref(), WIDTH).unwrap();
        let size = made.size(0);
        assert_eq!((size.width.0, size.height.0), (480, 323));
        assert!(image_of(b"not a png", WIDTH).is_none());
    }
}
