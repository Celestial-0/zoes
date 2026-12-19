//! The export bundle for pinned revisions of one or more designs, which is also the shape a team upload would take.

use serde::Serialize;

/// The manifest's `formatVersion`.
pub const FORMAT_VERSION: u32 = 1;

/// One design at the revision to export, with that revision's exact bytes. Nothing else about a design goes into a bundle.
#[derive(Clone, Copy, Debug)]
pub struct Pinned<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub content_rev: i64,
    pub document: &'a [u8],
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Empty,
    BadId(String),
    Repeated(String),
}

/// A manifest and the files it names, by path inside the bundle.
#[derive(Debug, PartialEq, Eq)]
pub struct Bundle {
    pub manifest: Vec<u8>,
    pub files: Vec<(String, Vec<u8>)>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Manifest<'a> {
    format_version: u32,
    designs: Vec<Entry<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry<'a> {
    id: &'a str,
    title: &'a str,
    content_rev: i64,
    entrypoint: String,
}

/// The bundle of `designs`, in the order given. Each document is its own file at `<id>/index.html`.
pub fn bundle(designs: &[Pinned<'_>]) -> Result<Bundle, Refused> {
    if designs.is_empty() {
        return Err(Refused::Empty);
    }
    let mut entries = Vec::with_capacity(designs.len());
    let mut files: Vec<(String, Vec<u8>)> = Vec::with_capacity(designs.len());
    for d in designs {
        if d.id.is_empty() || !d.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(Refused::BadId(d.id.to_string()));
        }
        if entries.iter().any(|e: &Entry| e.id == d.id) {
            return Err(Refused::Repeated(d.id.to_string()));
        }
        let entrypoint = format!("{}/index.html", d.id);
        files.push((entrypoint.clone(), d.document.to_vec()));
        entries.push(Entry { id: d.id, title: d.title, content_rev: d.content_rev, entrypoint });
    }
    let manifest =
        serde_json::to_vec_pretty(&Manifest { format_version: FORMAT_VERSION, designs: entries }).expect("a manifest of strings and numbers serializes");
    Ok(Bundle { manifest, files })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const A: &str = "0192f6a0-0000-7000-8000-000000000001";
    const B: &str = "0192f6a0-0000-7000-8000-000000000002";

    fn pinned<'a>(id: &'a str, title: &'a str, rev: i64, document: &'a [u8]) -> Pinned<'a> {
        Pinned { id, title, content_rev: rev, document }
    }

    #[test]
    fn a_bundle_is_a_versioned_manifest_and_each_pinned_revisions_exact_bytes() {
        let odd = [b'<', 0xff, 0x00, b'\r', b'\n', b'>'];
        let out = bundle(&[pinned(A, "Kyoto", 3, b"<h1>Kyoto</h1>\n"), pinned(B, "Form ../etc", 1, &odd)]).unwrap();
        let manifest: Value = serde_json::from_slice(&out.manifest).unwrap();
        assert_eq!(
            manifest,
            json!({"formatVersion": 1, "designs": [
                {"id": A, "title": "Kyoto", "contentRev": 3, "entrypoint": format!("{A}/index.html")},
                {"id": B, "title": "Form ../etc", "contentRev": 1, "entrypoint": format!("{B}/index.html")},
            ]})
        );
        assert_eq!(out.files, [(format!("{A}/index.html"), b"<h1>Kyoto</h1>\n".to_vec()), (format!("{B}/index.html"), odd.to_vec())]);
    }

    #[test]
    fn nothing_but_the_manifest_fields_leaves_the_machine() {
        let out = bundle(&[pinned(A, "Kyoto", 1, b"x")]).unwrap();
        let manifest: Value = serde_json::from_slice(&out.manifest).unwrap();
        let mut top: Vec<_> = manifest.as_object().unwrap().keys().cloned().collect();
        top.sort();
        assert_eq!(top, ["designs", "formatVersion"]);
        let mut entry: Vec<_> = manifest["designs"][0].as_object().unwrap().keys().cloned().collect();
        entry.sort();
        assert_eq!(entry, ["contentRev", "entrypoint", "id", "title"]);
    }

    #[test]
    fn the_same_pins_make_the_same_bytes() {
        let pins = [pinned(A, "Kyoto", 2, b"x"), pinned(B, "Form", 5, b"y")];
        assert_eq!(bundle(&pins), bundle(&pins));
    }

    #[test]
    fn nothing_to_export_a_repeated_design_or_an_id_that_could_name_a_path_is_refused() {
        assert_eq!(bundle(&[]), Err(Refused::Empty));
        assert_eq!(bundle(&[pinned(A, "a", 1, b"x"), pinned(A, "a", 2, b"y")]), Err(Refused::Repeated(A.into())));
        for id in ["", "../x", "a/b", "a b"] {
            assert_eq!(bundle(&[pinned(id, "a", 1, b"x")]), Err(Refused::BadId(id.into())));
        }
    }
}
