// SPDX-License-Identifier: MPL-2.0
use serde::Deserialize;
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Deserialize)]
pub(super) struct Text {
    pub stats: String,
    pub close: String,
    pub defeats: String,
    pub encounters: String,
    pub wins: String,
    pub retreats: String,
    pub battle_tiles: String,
    pub farmed: String,
    pub hit: String,
    pub visited: String,
    pub unavailable: String,
    pub heading: String,
    pub help: String,
    pub unlocked: String,
    pub in_progress: String,
    pub last_stand: String,
    pub convoy_replay: String,
    pub other_awards: String,
    pub collection: String,
    pub casper: String,
    achievements: BTreeMap<String, [String; 2]>,
}

impl Text {
    pub(super) fn achievement(&'static self, index: usize) -> (&'static str, &'static str) {
        let [title, condition] = &self.achievements[crate::hunter_statistics::achievement_id(index)];
        (title.as_str(), condition.as_str())
    }
}

fn translations() -> &'static BTreeMap<String, Text> {
    static TEXT: OnceLock<BTreeMap<String, Text>> = OnceLock::new();
    TEXT.get_or_init(|| serde_json::from_str(include_str!("../expedition_text.json")).unwrap())
}

pub(super) fn supported_text_for(tag: &str) -> Option<&'static Text> {
    let languages = translations();
    let language = tag.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    languages.get(&language)
}

pub(super) fn english() -> &'static Text {
    &translations()["en"]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ipa_language_has_all_achievement_names_and_conditions() {
        let languages = translations();
        assert_eq!(languages.keys().collect::<Vec<_>>(), ["de", "en", "es", "fr", "it", "ja"]);
        for text in languages.values() {
            assert_eq!(text.achievements.len(), crate::hunter_statistics::ACHIEVEMENT_COUNT);
            for index in 0..crate::hunter_statistics::ACHIEVEMENT_COUNT {
                let (name, description) = text.achievement(index);
                assert!(!name.trim().is_empty() && !description.trim().is_empty());
            }
        }
        assert_eq!(supported_text_for("ja-JP").unwrap().heading, "実績");
        assert_eq!(supported_text_for("de_DE").unwrap().heading, "Erfolge");
        assert!(supported_text_for("nl-BE").is_none());
    }
}
