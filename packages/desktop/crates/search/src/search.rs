//! Finding text across a folder's files, and replacing what was found.

use ignore::overrides::{Override, OverrideBuilder};
use ignore::{Walk, WalkBuilder};
use regex::{Captures, RegexBuilder};
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

pub use regex::Regex;

/// A search stops once it has found this many matches.
pub const LIMIT: usize = 5000;
/// Larger files are skipped: generated or data files, rarely what a search is for.
const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// Bytes of a line kept before a match, so the match shows even far into a long line.
const LEAD: usize = 40;
/// Bytes of a line kept from where its snippet starts.
const SNIPPET: usize = 240;
/// Files read per batch; a dropped search stops between batches.
const BATCH: usize = 64;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub text: String,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    /// Comma-separated globs; when any are given, only files they match are searched.
    pub include: String,
    /// Comma-separated globs of files and folders to leave out.
    pub exclude: String,
}

impl Query {
    /// The pattern the text stands for, or why it isn't one.
    pub fn matcher(&self) -> Result<Regex, String> {
        let pattern = if self.regex { self.text.clone() } else { regex::escape(&self.text) };
        let pattern = if self.word { format!(r"\b(?:{pattern})\b") } else { pattern };
        RegexBuilder::new(&pattern).case_insensitive(!self.case).build().map_err(|e| e.to_string().lines().last().unwrap_or_default().trim().to_string())
    }

    /// Comma-separated `globs`, each kept or (`not` = "!") left out.
    fn globs(root: &Path, globs: &str, not: &str) -> Result<Override, String> {
        let mut built = OverrideBuilder::new(root);
        for glob in globs.split(',').map(str::trim).filter(|g| !g.is_empty()) {
            built.add(&format!("{not}{glob}")).map_err(|e| e.to_string())?;
            // Adding a slash anchors a bare name at the root. Keep its descendants
            // matching at any depth too, while respecting explicit paths like /src.
            let folder = glob.strip_suffix('/').unwrap_or(glob);
            let prefix = if folder.contains('/') || folder.is_empty() { "" } else { "**/" };
            built.add(&format!("{not}{prefix}{folder}/**")).map_err(|e| e.to_string())?;
        }
        built.build().map_err(|e| e.to_string())
    }
}

/// One match.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// 0-based.
    pub line: usize,
    /// Where the match starts in its line: in bytes, to replace it, and in characters, to put the cursor there.
    pub start: usize,
    pub column: usize,
    /// The part of the line shown, and the match's range in it.
    pub snippet: String,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileHits {
    pub path: PathBuf,
    pub hits: Vec<Hit>,
}

/// Lines as both `find` and `replace` count them, without their line endings.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l))
}

fn floor(s: &str, mut i: usize) -> usize {
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The first `limit` matches in `text`, top to bottom.
pub fn find(text: &str, re: &Regex, limit: usize) -> Vec<Hit> {
    let mut hits = Vec::new();
    for (line, content) in lines(text).enumerate() {
        // Counted on from the last match, so a long line of matches isn't rescanned from its start for each.
        let (mut at, mut column) = (0, 0);
        for m in re.find_iter(content).filter(|m| !m.is_empty()) {
            if hits.len() == limit {
                return hits;
            }
            column += content[at..m.start()].chars().count();
            at = m.start();
            hits.push(hit(line, content, m.range(), column));
        }
    }
    hits
}

fn hit(line: usize, content: &str, m: Range<usize>, column: usize) -> Hit {
    let from = floor(content, m.start.saturating_sub(LEAD));
    let from = from + content[from..m.start].len() - content[from..m.start].trim_start().len();
    let to = floor(content, (from + SNIPPET).min(content.len()));
    Hit { line, start: m.start, column, snippet: content[from..to].to_string(), range: m.start - from..m.end.min(to) - from }
}

/// What one batch of a search found.
pub struct Batch {
    pub files: Vec<FileHits>,
    pub done: bool,
    /// Stopped at `LIMIT`.
    pub truncated: bool,
}

/// A search through the files under a folder, read a batch at a time so its results can show as they come.
pub struct Search {
    walk: Walk,
    /// Checked on each file rather than handed to the walk, where it would bring back what `.gitignore` leaves out.
    include: Override,
    re: Regex,
    found: usize,
}

impl Search {
    /// Skips what `.gitignore` leaves out, `.git`, and any file or folder whose name `shows` turns down.
    pub fn new(root: &Path, query: &Query, shows: impl Fn(&str) -> bool + Send + Sync + 'static) -> Result<Self, String> {
        let re = query.matcher()?;
        let walk = WalkBuilder::new(root)
            .hidden(false)
            .overrides(Query::globs(root, &query.exclude, "!")?)
            .sort_by_file_name(|a, b| a.cmp(b))
            .filter_entry(move |e| e.depth() == 0 || (e.file_name() != ".git" && shows(&e.file_name().to_string_lossy())))
            .build();
        Ok(Self { walk, include: Query::globs(root, &query.include, "")?, re, found: 0 })
    }

    pub fn next_batch(&mut self) -> Batch {
        let mut files = Vec::new();
        for _ in 0..BATCH {
            let Some(entry) = self.walk.next() else { return Batch { files, done: true, truncated: false } };
            let Ok(entry) = entry else { continue };
            if !entry.file_type().is_some_and(|t| t.is_file()) || self.include.matched(entry.path(), false).is_ignore() {
                continue;
            }
            let Some(text) = read_text(entry.path()) else { continue };
            let hits = find(&text, &self.re, LIMIT - self.found);
            if hits.is_empty() {
                continue;
            }
            self.found += hits.len();
            files.push(FileHits { path: entry.into_path(), hits });
            if self.found >= LIMIT {
                return Batch { files, done: true, truncated: true };
            }
        }
        Batch { files, done: false, truncated: false }
    }
}

/// The file's text, unless it is large, binary, or not UTF-8.
fn read_text(path: &Path) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// `text` with the matches starting at `at` (line, byte in line) replaced by `with`, and how many were.
/// A match no longer where it was found is left alone. Only a regex replacement expands groups (`$1`).
pub fn replace(text: &str, re: &Regex, at: &HashSet<(usize, usize)>, with: &str, regex: bool, keep: bool) -> (String, usize) {
    let lines: HashSet<usize> = at.iter().map(|(line, _)| *line).collect();
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    for (line, raw) in text.split_inclusive('\n').enumerate() {
        if !lines.contains(&line) {
            out.push_str(raw);
            continue;
        }
        let body = raw.strip_suffix('\n').unwrap_or(raw);
        let content = body.strip_suffix('\r').unwrap_or(body);
        let mut last = 0;
        for caps in re.captures_iter(content) {
            let Some(m) = caps.get(0).filter(|m| !m.is_empty() && at.contains(&(line, m.start()))) else { continue };
            out.push_str(&content[last..m.start()]);
            out.push_str(&replacement(&caps, with, regex, keep));
            last = m.end();
            count += 1;
        }
        out.push_str(&raw[last..]);
    }
    (out, count)
}

/// What the match of `re` at `at` in `line` becomes, as `replace` would write it.
pub fn replacement_for(re: &Regex, line: &str, at: Range<usize>, with: &str, regex: bool, keep: bool) -> String {
    let caps = re.captures_at(line, at.start).filter(|c| c.get(0).is_some_and(|m| m.range() == at));
    caps.map_or_else(|| with.to_string(), |caps| replacement(&caps, with, regex, keep))
}

fn replacement(caps: &Captures, with: &str, regex: bool, keep: bool) -> String {
    let mut out = String::new();
    if regex {
        caps.expand(with, &mut out);
    } else {
        out.push_str(with);
    }
    if keep { keep_case(&caps[0], &out) } else { out }
}

/// `with` in the case `matched` is in: all caps, all lower case, or capitalized.
pub fn keep_case(matched: &str, with: &str) -> String {
    let letters = || matched.chars().filter(|c| c.is_alphabetic());
    if letters().count() > 1 && letters().all(char::is_uppercase) {
        return with.to_uppercase();
    }
    if letters().next().is_some() && letters().all(char::is_lowercase) {
        return with.to_lowercase();
    }
    let mut rest = with.chars();
    match (matched.chars().next().is_some_and(char::is_uppercase), rest.next()) {
        (true, Some(first)) => first.to_uppercase().chain(rest).collect(),
        _ => with.to_string(),
    }
}

/// Replaces in the file at `path` as `replace` does, writing it only when something changed.
pub fn replace_file(path: &Path, re: &Regex, at: &HashSet<(usize, usize)>, with: &str, regex: bool, keep: bool) -> std::io::Result<usize> {
    let text = std::fs::read_to_string(path)?;
    let (out, count) = replace(&text, re, at, with, regex, keep);
    if count > 0 {
        std::fs::write(path, out)?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::{Batch, Hit, LIMIT, Query, Search, find, keep_case, replace, replacement_for};
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};

    fn query(text: &str) -> Query {
        Query { text: text.into(), ..Query::default() }
    }

    fn found(text: &str, q: &Query) -> Vec<(usize, usize)> {
        find(text, &q.matcher().unwrap(), LIMIT).iter().map(|h| (h.line, h.start)).collect()
    }

    #[test]
    fn a_match_knows_its_line_and_its_column_in_characters() {
        let hits = find("fn a() {}\n  let é = needle;\r\n", &query("needle").matcher().unwrap(), LIMIT);
        assert_eq!(hits, [Hit { line: 1, start: 11, column: 10, snippet: "let é = needle;".into(), range: 9..15 }]);
    }

    #[test]
    fn finding_stops_at_the_limit_and_counts_columns_along_a_line() {
        let hits = find("é a a a", &query("a").matcher().unwrap(), 2);
        assert_eq!(hits.iter().map(|h| (h.start, h.column)).collect::<Vec<_>>(), [(3, 2), (5, 4)]);
    }

    #[test]
    fn case_and_whole_word_narrow_what_matches() {
        let text = "Needle needles needle";
        assert_eq!(found(text, &query("needle")), [(0, 0), (0, 7), (0, 15)]);
        assert_eq!(found(text, &Query { case: true, ..query("needle") }), [(0, 7), (0, 15)]);
        assert_eq!(found(text, &Query { word: true, ..query("needle") }), [(0, 0), (0, 15)]);
    }

    #[test]
    fn plain_text_matches_itself_and_a_bad_pattern_says_why() {
        assert_eq!(found("a.b axb", &query("a.b")), [(0, 0)]);
        assert_eq!(found("a.b axb", &Query { regex: true, ..query("a.b") }), [(0, 0), (0, 4)]);
        assert_eq!(Query { regex: true, ..query("(") }.matcher().unwrap_err(), "error: unclosed group");
    }

    #[test]
    fn a_match_far_into_a_long_line_shows_near_the_start_of_its_snippet() {
        let line = format!("{}needle{}", "x".repeat(5000), "y".repeat(5000));
        let hit = &find(&line, &query("needle").matcher().unwrap(), LIMIT)[0];
        assert_eq!((hit.start, hit.range.clone(), hit.snippet.len()), (5000, 40..46, 240));
        assert_eq!(&hit.snippet[hit.range.clone()], "needle");
    }

    #[test]
    fn replacing_swaps_only_the_matches_asked_for_and_keeps_line_endings() {
        let re = query("a").matcher().unwrap();
        let at = HashSet::from([(0, 2), (1, 0)]);
        assert_eq!(replace("a a\r\na\nend a", &re, &at, "b", false, false), ("a b\r\nb\nend a".into(), 2));
    }

    #[test]
    fn a_match_that_moved_since_the_search_is_left_alone() {
        let re = query("a").matcher().unwrap();
        assert_eq!(replace("xa", &re, &HashSet::from([(0, 0)]), "b", false, false), ("xa".into(), 0));
    }

    #[test]
    fn only_a_regex_replacement_expands_groups() {
        let re = Query { regex: true, ..query(r"(\w+)@") }.matcher().unwrap();
        let at = HashSet::from([(0, 0)]);
        assert_eq!(replace("me@", &re, &at, "$1!", true, false).0, "me!");
        assert_eq!(replace("me@", &re, &at, "$1!", false, false).0, "$1!");
    }

    #[test]
    fn a_replacement_can_keep_each_matchs_case() {
        let re = query("foo").matcher().unwrap();
        let at = HashSet::from([(0, 0), (0, 4), (0, 8)]);
        assert_eq!(replace("FOO Foo foo", &re, &at, "bar", false, true).0, "BAR Bar bar");
    }

    #[test]
    fn a_previewed_replacement_expands_groups_and_keeps_case_as_the_write_will() {
        let re = Query { regex: true, ..query(r"(\w+)@") }.matcher().unwrap();
        assert_eq!(replacement_for(&re, "Me@", 0..3, "$1 at", true, true), "Me at");
        assert_eq!(replacement_for(&re, "Me@", 0..3, "$1 at", false, false), "$1 at");
        let inside = Query { regex: true, ..query(r"\B(foo)") }.matcher().unwrap();
        assert_eq!(replacement_for(&inside, "xfoo", 1..4, "$1!", true, false), "foo!");
    }

    #[test]
    fn keeping_case_follows_all_caps_lower_case_and_capitalized() {
        assert_eq!(keep_case("FOO", "bar"), "BAR");
        assert_eq!(keep_case("foo", "Bar"), "bar");
        assert_eq!(keep_case("Foo", "bar"), "Bar");
        assert_eq!(keep_case("F", "bar"), "Bar");
        assert_eq!(keep_case("fOO", "bar"), "bar");
        assert_eq!(keep_case("_1", "bar"), "bar");
    }

    fn scratch(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("search-{name}-{}", std::process::id()));
        for (path, bytes) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        dir
    }

    fn run(root: &Path, q: &Query) -> (Vec<String>, Batch) {
        let mut search = Search::new(root, q, |name| !name.starts_with('.') || name == ".gitignore").unwrap();
        let mut files = Vec::new();
        loop {
            let batch = search.next_batch();
            files.extend(batch.files.iter().map(|f| f.path.strip_prefix(root).unwrap().to_string_lossy().to_string()));
            if batch.done {
                return (files, batch);
            }
        }
    }

    #[test]
    fn a_search_skips_ignored_hidden_binary_and_excluded_files() {
        let root = scratch(
            "skips",
            &[
                (".gitignore", b"target/\nsecret.rs\n"),
                ("secret.rs", b"needle"),
                ("target/out.rs", b"needle"),
                (".env", b"needle"),
                ("bin.dat", b"needle\0"),
                ("src/a.rs", b"needle"),
                ("src/vendor/b.rs", b"needle"),
                ("docs/c.md", b"needle"),
                (".git/HEAD", b"needle"),
            ],
        );
        assert_eq!(run(&root, &query("needle")).0, ["docs/c.md", "src/a.rs", "src/vendor/b.rs"]);
        assert_eq!(run(&root, &Query { include: "src".into(), exclude: "vendor".into(), ..query("needle") }).0, ["src/a.rs"]);
        assert_eq!(run(&root, &Query { include: "*.md, *.txt".into(), ..query("needle") }).0, ["docs/c.md"]);
        assert_eq!(run(&root, &Query { include: "*.rs".into(), ..query("needle") }).0, ["src/a.rs", "src/vendor/b.rs"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_bare_folder_includes_its_contents_at_any_depth() {
        let root = scratch("nested", &[("pkg/src/lib/a.rs", b"needle"), ("src/b.rs", b"needle"), ("pkg/doc/c.rs", b"needle")]);
        assert_eq!(run(&root, &Query { include: "src".into(), ..query("needle") }).0, ["pkg/src/lib/a.rs", "src/b.rs"]);
        assert_eq!(run(&root, &Query { include: "src/".into(), ..query("needle") }).0, ["pkg/src/lib/a.rs", "src/b.rs"]);
        assert_eq!(run(&root, &Query { include: "/src".into(), ..query("needle") }).0, ["src/b.rs"]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_search_stops_at_the_limit() {
        let many = "needle\n".repeat(LIMIT + 10);
        let root = scratch("limit", &[("a.txt", many.as_bytes()), ("b.txt", b"needle")]);
        let mut search = Search::new(&root, &query("needle"), |_| true).unwrap();
        let batch = search.next_batch();
        assert!(batch.done && batch.truncated);
        assert_eq!(batch.files.iter().map(|f| f.hits.len()).collect::<Vec<_>>(), [LIMIT]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
