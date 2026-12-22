//! The language Zoes' own labels are shown in. English text is the key: a phrase a language has no translation for
//! shows in English, so a missing entry never leaves a label blank.

use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::LazyLock;

mod zh_hans;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Language {
    /// The first language the system prefers that Zoes has, else English.
    #[default]
    #[serde(rename = "auto")]
    System,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "zh-Hans")]
    ChineseSimplified,
}

impl Language {
    /// In the order Settings lists them.
    pub const ALL: [Language; 3] = [Language::System, Language::English, Language::ChineseSimplified];

    /// Each choice by its own name, so a reader finds theirs whatever the labels show.
    pub const fn native_name(self) -> &'static str {
        match self {
            Language::System => "Follow system",
            Language::English => "English",
            Language::ChineseSimplified => "简体中文",
        }
    }

    /// The labels this choice shows, given the system's preferred languages as BCP 47 tags, most wanted first.
    pub fn locale<'a>(self, system: impl IntoIterator<Item = &'a str>) -> Locale {
        match self {
            Language::System => system.into_iter().find_map(Locale::from_tag).unwrap_or_default(),
            Language::English => Locale::English,
            Language::ChineseSimplified => Locale::ChineseSimplified,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Locale {
    #[default]
    English,
    ChineseSimplified,
}

impl Locale {
    /// The locale a BCP 47 tag names, if Zoes has it. Traditional Chinese isn't Simplified, so it reads as unknown.
    fn from_tag(tag: &str) -> Option<Locale> {
        let tag = tag.replace('_', "-").to_ascii_lowercase();
        let mut parts = tag.split('-');
        match parts.next()? {
            "en" => Some(Locale::English),
            "zh" => {
                let rest: Vec<&str> = parts.collect();
                let traditional = !rest.contains(&"hans") && rest.iter().any(|p| matches!(*p, "hant" | "tw" | "hk" | "mo"));
                (!traditional).then_some(Locale::ChineseSimplified)
            }
            _ => None,
        }
    }
}

/// The languages the system prefers, most wanted first.
pub fn system_tags() -> Vec<String> {
    sys_locale::get_locales().collect()
}

/// `text` in `locale`, or `text` itself when the locale has no translation of it.
pub fn translate(locale: Locale, text: &str) -> &str {
    match locale {
        Locale::English => text,
        Locale::ChineseSimplified => ZH_HANS.get(text).copied().unwrap_or(text),
    }
}

static ZH_HANS: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| zh_hans::phrases().collect());

thread_local! {
    /// Labels are drawn on the UI thread; a test thread starts in English and sets its own.
    static SHOWN: Cell<Locale> = const { Cell::new(Locale::English) };
}

/// Makes `t` translate into `locale` on this thread.
pub fn set(locale: Locale) {
    SHOWN.set(locale);
}

pub fn current() -> Locale {
    SHOWN.get()
}

pub fn t(text: &str) -> &str {
    translate(current(), text)
}

/// `template` translated, with each `{}` filled by the next of `args`.
pub fn tf(template: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut args = args.iter();
    let mut parts = t(template).split("{}");
    out.push_str(parts.next().unwrap_or_default());
    for part in parts {
        out.push_str(args.next().copied().unwrap_or_default());
        out.push_str(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phrase_with_no_translation_shows_in_english() {
        assert_eq!(translate(Locale::ChineseSimplified, "A phrase nobody translated"), "A phrase nobody translated");
    }

    #[test]
    fn simplified_chinese_translates_a_known_phrase() {
        assert_eq!(translate(Locale::ChineseSimplified, "Settings"), "设置");
        assert_eq!(translate(Locale::English, "Settings"), "Settings");
    }

    #[test]
    fn t_follows_the_language_set_on_this_thread() {
        set(Locale::ChineseSimplified);
        let shown = t("General");
        set(Locale::English);
        assert_eq!((shown, t("General")), ("通用", "General"));
    }

    #[test]
    fn tf_fills_the_translated_template() {
        set(Locale::ChineseSimplified);
        let shown = tf("Reset {} to defaults?", &["通用"]);
        set(Locale::English);
        assert_eq!(shown, "将通用恢复为默认设置？");
        assert_eq!(tf("Reset {} to defaults?", &["General"]), "Reset General to defaults?");
    }

    #[test]
    fn following_the_system_picks_its_first_language_zoes_has() {
        let pick = |tags: &[&str]| Language::System.locale(tags.iter().copied());
        assert_eq!(pick(&["zh-Hans-CN", "en-US"]), Locale::ChineseSimplified);
        assert_eq!(pick(&["zh"]), Locale::ChineseSimplified);
        assert_eq!(pick(&["zh_CN"]), Locale::ChineseSimplified);
        assert_eq!(pick(&["fr-FR", "zh-CN"]), Locale::ChineseSimplified);
        assert_eq!(pick(&["zh-Hant-TW", "en-GB"]), Locale::English);
        assert_eq!(pick(&["zh-HK"]), Locale::English);
        assert_eq!(pick(&["zh-Hans-HK", "en-US"]), Locale::ChineseSimplified);
        assert_eq!(pick(&["fr"]), Locale::English);
        assert_eq!(pick(&[]), Locale::English);
    }

    #[test]
    fn a_picked_language_ignores_the_system() {
        assert_eq!(Language::English.locale(["zh-CN"]), Locale::English);
        assert_eq!(Language::ChineseSimplified.locale(["en-US"]), Locale::ChineseSimplified);
    }

    #[test]
    fn the_choice_saves_as_its_language_tag() {
        let saved: Vec<String> = Language::ALL.iter().map(|l| serde_json::to_string(l).unwrap()).collect();
        assert_eq!(saved, [r#""auto""#, r#""en""#, r#""zh-Hans""#]);
        assert_eq!(serde_json::from_str::<Language>(r#""zh-Hans""#).unwrap(), Language::ChineseSimplified);
    }

    #[test]
    fn every_translation_is_written_once_and_says_something() {
        let mut seen = std::collections::HashSet::new();
        for (en, zh) in zh_hans::phrases() {
            assert!(seen.insert(en), "{en:?} is translated twice");
            assert!(!zh.trim().is_empty(), "{en:?} translates to nothing");
            assert_ne!(en, zh, "{en:?} translates to itself; leave it out");
        }
    }

    fn wrapped_phrases(source: &str) -> Vec<String> {
        let mut found = Vec::new();
        for call in ["t(\"", "tf(\""] {
            for (at, _) in source.match_indices(call) {
                if source[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let mut text = String::new();
                let mut chars = source[at + call.len()..].chars();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('u') => {
                                let hex: String = chars.by_ref().skip(1).take_while(|c| *c != '}').collect();
                                text.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                            }
                            Some('n') => text.push('\n'),
                            Some(other) => text.push(other),
                            None => {}
                        },
                        c => text.push(c),
                    }
                }
                found.push(text);
            }
        }
        found
    }

    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn every_phrase_the_views_wrap_reads_in_simplified_chinese() {
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        for dir in ["pocket/src", "ui/src"] {
            rust_files(&crates.join(dir), &mut files);
        }
        let mut missing = std::collections::BTreeSet::new();
        for file in files {
            let source = std::fs::read_to_string(&file).unwrap();
            let source = source.split("#[cfg(test)]").next().unwrap_or_default();
            missing.extend(wrapped_phrases(source).into_iter().filter(|p| translate(Locale::ChineseSimplified, p) == p && p.chars().any(char::is_alphabetic)));
        }
        assert!(missing.is_empty(), "{} wrapped with no translation:\n{}", missing.len(), missing.into_iter().collect::<Vec<_>>().join("\n"));
    }

    #[test]
    fn a_wrapped_phrase_is_read_as_the_program_sees_it() {
        let source = r#"t("Couldn\u{2019}t save") i18n::tf("{} \"x\"", &[a]) set("no") format("no")"#;
        assert_eq!(wrapped_phrases(source), ["Couldn’t save", "{} \"x\""]);
    }

    #[test]
    fn a_translation_keeps_every_placeholder() {
        for (en, zh) in zh_hans::phrases() {
            for mark in ["{}", "%s", "⌘"] {
                assert_eq!(en.matches(mark).count(), zh.matches(mark).count(), "{en:?} → {zh:?} changes the {mark}s");
            }
        }
    }
}
