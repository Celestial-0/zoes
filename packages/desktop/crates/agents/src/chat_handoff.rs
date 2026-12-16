//! A preview belongs to one selection, not to the provider's settings.
//! A deliberately empty edit is different from a missing preview.
use serde::Deserialize;

pub const CAP: &str = "chat-handoff.v1";
pub(crate) const PREVIEW: &str = "context-preview-";

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Preview {
    pub revision: String,
    pub context: String,
    pub account: String,
    #[serde(default)]
    pub resume: bool,
    pub included: usize,
    pub omitted: usize,
    pub clipped: usize,
    #[serde(default)]
    pub redacted: usize,
    #[serde(default)]
    pub excluded: usize,
    pub limit: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub from_provider: String,
    pub to_provider: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub edited: bool,
    #[serde(default)]
    pub resume: bool,
    pub bytes: usize,
}

impl Preview {
    pub fn accepts(&self, body: &str) -> bool {
        !self.revision.is_empty() && body.len() <= self.limit && !body.contains('\0')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_the_transfer_is_explicit_and_the_limit_counts_utf8_bytes() {
        let p = Preview { revision: "v1".into(), limit: 4, ..Default::default() };
        assert!(p.accepts(""));
        assert!(p.accepts("aç"));
        assert!(!p.accepts("ação"));
        assert!(!Preview::default().accepts(""));
    }
}
