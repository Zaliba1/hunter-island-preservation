/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! In-memory Hunter Island menu and localization fixes and optional Expansion gameplay repairs.

use plist::{Dictionary, Value};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Translations = BTreeMap<String, BTreeMap<String, String>>;

const EXECUTABLE: &str = "HunterIsland";
const ARMV7_SHA256: &str = "5b9572690e5dba80c3f6244c2e45d1c50479b46ed91045f6fd036780178e3b08";
// Equivalent Thumb source is saved alongside the localization edits.
const CAPTURE_DISPLAY: [u8; 40] = [
    0x10,0xb5,0x9d,0xed,0x7a,0x0a,0x10,0xee,0x10,0x4a,0x1e,0xf3,0x6e,0xed,
    0x00,0x23,0xc4,0xf2,0xc8,0x23,0x98,0x42,0x06,0xd1,0x00,0x23,0xc3,0xf6,
    0x80,0x73,0x9c,0x42,0x01,0xd2,0xc4,0xf2,0xc6,0x20,0x10,0xbd,
];
const DUNGEON_BONUS_LABEL: [u8; 18] = [
    0x10,0xb5,0x16,0x9c,0x42,0xf2,0x10,0x7c,0x64,0x45,0x01,0xd2,0x1e,0xf3,0xfe,0xeb,
    0x10,0xbd,
];
const SIGNED_ELEMENT_CACHE: [u8; 24] = [
    0xbd,0xee,0xc0,0x0a,0x10,0xee,0x10,0x5a,0x00,0x2d,0x04,0xda,
    0x07,0x2c,0x01,0xd3,0x0c,0x2c,0x00,0xd9,0x00,0x25,0x70,0x47,
];
const ELEMENT_PERCENT: [u8; 66] = [
    0x00,0x28,0x04,0xd4,0x40,0xec,0x30,0x0b,0xbb,0xff,0x20,0x06,0x70,0x47,
    0x64,0x30,0x48,0xbf,0x00,0x20,0x00,0xee,0x10,0x0a,0xf8,0xee,0xc0,0x0b,
    0x00,0xee,0x10,0x5a,0xf8,0xee,0xc0,0x1b,0x60,0xee,0xa1,0x0b,0x64,0x20,
    0x00,0xee,0x10,0x0a,0xf8,0xee,0xc0,0x1b,0xc0,0xee,0xa1,0x0b,0xbd,0xee,
    0xe0,0x0b,0x10,0xee,0x10,0x5a,0xb0,0xf0,0x68,0xbc,
];
const SIGNED_ELEMENT_CACHE_CALL: [u8; 12] = [
    0x4f,0xf7,0xa8,0xfb,0xaf,0xf3,0x00,0x80,0xaf,0xf3,0x00,0x80,
];
const ELEMENT_PERCENT_CALL: [u8; 8] = [
    0x4f,0xf7,0x92,0xfb,0xaf,0xf3,0x00,0x80,
];
const MAX_HP_CLAMP: [u8; 34] = [
    0x01,0x68,0x99,0x42,0xc8,0xbf,0x03,0x60,
    0x00,0xbf,0x00,0xbf,0x00,0xbf,0x00,0xbf,0x00,0xbf,0x00,0xbf,
    0x00,0xbf,0x00,0xbf,0x00,0xbf,0x00,0xbf,0x00,0xbf,0x00,0xbf,
    0x03,0x9d,
];

#[derive(Deserialize)]
struct LocalizationEdits {
    replace: Translations,
    add: Translations,
}

fn get_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?))
}

fn find_armv7(bytes: &[u8]) -> Option<std::ops::Range<usize>> {
    if get_u32(bytes, 0)? != 0xcafe_babe {
        return None;
    }
    let count = get_u32(bytes, 4)?;
    if count > 32 {
        return None;
    }
    for index in 0..count as usize {
        let entry = 8 + index * 20;
        if get_u32(bytes, entry)? == 12 && get_u32(bytes, entry + 4)? == 9 {
            let start = get_u32(bytes, entry + 8)? as usize;
            let end = start.checked_add(get_u32(bytes, entry + 12)? as usize)?;
            return (end <= bytes.len()).then_some(start..end);
        }
    }
    None
}

fn replace_once(bytes: &mut [u8], expected: &[u8], replacement: &[u8]) -> Result<()> {
    let mut positions = bytes.windows(expected.len()).enumerate()
        .filter_map(|(offset, window)| (window == expected).then_some(offset));
    let offset = positions.next().ok_or("Missing original byte pattern")?;
    if positions.next().is_some() || expected.len() != replacement.len() {
        return Err("Unexpected original byte layout".into());
    }
    bytes[offset..offset + expected.len()].copy_from_slice(replacement);
    Ok(())
}

fn patch_executable(bytes: &mut [u8]) -> Result<()> {
    let slice = find_armv7(bytes).ok_or("Missing original ARMv7 slice")?;
    let arm = &mut bytes[slice];
    if crate::preservation::hex(&crate::preservation::hash(arm)) != ARMV7_SHA256 {
        return Err("Unsupported Hunter Island executable for Expansion repairs".into());
    }
    // JobLevelProp load. Round the serialized fractional level back to the
    // nearest whole XP with VCVTR, using the default VFP rounding mode.
    let offset = 0xb469c - 0x4000;
    let instruction = &mut arm[offset..offset + 4];
    if *instruction != [0xbc, 0xee, 0xe0, 0x0b] {
        return Err("Unexpected JobLevelProp load instruction".into());
    }
    instruction[2] = 0x60;
    replace_once(arm, b"0/100\0prog", b"--/--\0prog")?;
    // Heal's result dictionary originally boxes r5, the rolled amount.
    // The heal has already been applied and r0 contains the actual delta.
    let healing_label = &mut arm[0xa73d6 - 0x4000..0xa73dc - 0x4000];
    if *healing_label != [0x4e, 0xf2, 0x52, 0x50, 0x2a, 0x46] {
        return Err("Unexpected healing result instruction".into());
    }
    healing_label.copy_from_slice(&[0x02, 0x46, 0x4e, 0xf2, 0x52, 0x50]);
    // Keep the original display rounding except when it turns a probability
    // below one into 100%. The decision and random draw use other routines.
    let display_call = &mut arm[0x1a2362 - 0x4000..0x1a2366 - 0x4000];
    if *display_call != [0x81, 0xf1, 0xc2, 0xed] {
        return Err("Unexpected capture percentage display instruction".into());
    }
    display_call.copy_from_slice(&[0x63, 0xf6, 0x4d, 0xf8]);
    let padding = &mut arm[0x1400..0x1400 + CAPTURE_DISPLAY.len()];
    if padding.iter().any(|byte| *byte != 0) {
        return Err("Original executable padding is occupied".into());
    }
    padding.copy_from_slice(&CAPTURE_DISPLAY);

    // At finishEnter's final addChild:z:, the next bonus floor is in
    // [sp, #0x50]. When it is past the dungeon cap, leave this label unmounted.
    let dungeon_call = &mut arm[0x12c1a4 - 0x4000..0x12c1a8 - 0x4000];
    if *dungeon_call != [0xf7, 0xf1, 0x52, 0xed] {
        return Err("Unexpected Infinite Dungeon label instruction".into());
    }
    dungeon_call.copy_from_slice(&[0xd9, 0xf6, 0x4c, 0xf9]);
    let padding = &mut arm[0x1440..0x1440 + DUNGEON_BONUS_LABEL.len()];
    if padding.iter().any(|byte| *byte != 0) {
        return Err("Original executable padding is occupied".into());
    }
    padding.copy_from_slice(&DUNGEON_BONUS_LABEL);

    // Living.valueForCachedStat: clamps negatives and later passes the
    // percentage to a general helper that treats negatives as divisors.
    // Keep signed element modifiers here and apply a direct percent reduction
    // to the resolved stat. Other stats and other users of the helper keep
    // the original rules.
    let elemental_stat_edits: [(usize, &[u8], &[u8]); 4] = [
        (0x5480, &[0; SIGNED_ELEMENT_CACHE.len()], &SIGNED_ELEMENT_CACHE),
        (0x54a0, &[0; ELEMENT_PERCENT.len()], &ELEMENT_PERCENT),
        (0xb5d2c, &[0xc6,0xbf,0xbb,0xff,0x00,0x07,0x10,0xee,0x10,0x5a,0x00,0x25], &SIGNED_ELEMENT_CACHE_CALL),
        (0xb5d78, &[0x40,0xec,0x30,0x0b,0xbb,0xff,0x20,0x06], &ELEMENT_PERCENT_CALL),
    ];
    for (address, original, replacement) in elemental_stat_edits {
        let offset = address - 0x4000;
        let instructions = &mut arm[offset..offset + original.len()];
        if instructions != original {
            return Err(format!("Unexpected original elemental stat instructions at {address:#x}").into());
        }
        instructions.copy_from_slice(replacement);
    }

    // The integer in r5 already includes the flat and elemental modifiers.
    // Preserve it through the cache write and use it to cap current HP only
    // when current HP exceeds that final maximum. Restore r5 on both paths.
    let max_hp_edits: [(usize, &[u8], &[u8]); 3] = [
        (0xb5de4, &[0x03,0x9d], &[0x2b,0x46]),
        (0xb5dea, &[0x17,0xd1], &[0x16,0xd1]),
        (0xb5dfa, &[0x90,0xed,0x00,0x0a,0xbb,0xff,0x00,0x06,
            0xb4,0xee,0xc0,0x8a,0xf1,0xee,0x10,0xfa,0x48,0xbf,0xb0,0xee,0x48,0x0a,
            0xbb,0xff,0x00,0x07,0x80,0xed,0x00,0x0a,0x20,0xef,0x10,0x01], &MAX_HP_CLAMP),
    ];
    for (address, original, replacement) in max_hp_edits {
        let offset = address - 0x4000;
        let instructions = &mut arm[offset..offset + original.len()];
        if instructions != original {
            return Err(format!("Unexpected original HP stat instructions at {address:#x}").into());
        }
        instructions.copy_from_slice(replacement);
    }
    Ok(())
}

#[derive(Deserialize)]
struct LanguageRepair {
    source_sha256: String,
    replace: BTreeMap<String, String>,
    add: BTreeMap<String, String>,
    fragments: BTreeMap<String, [String; 2]>,
    words: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    speakers: BTreeMap<String, String>,
    #[serde(default)]
    expansion_only: BTreeMap<String, String>,
}

fn replace_words(input: &str, fixes: &BTreeMap<String, String>) -> Result<String> {
    // Limit repairs to complete words inside the affected Spanish entry.
    // In particular a standalone middle dot can be a valid quest separator.
    let mut result = String::with_capacity(input.len());
    let mut start = 0;
    let mut found = std::collections::BTreeSet::new();
    for (i, ch) in input.char_indices().chain(std::iter::once((input.len(), '\0'))) {
        if ch.is_alphanumeric() || "_·ÈÌÛ˙Ò¸°ø".contains(ch) { continue; }
        let word = &input[start..i];
        if let Some(replacement) = fixes.get(word) {
            found.insert(word);
            result.push_str(replacement);
        } else {
            result.push_str(word);
        }
        if i < input.len() { result.push(ch); }
        start = i + ch.len_utf8();
    }
    if found.len() != fixes.len() { return Err("Missing localized word".into()); }
    Ok(result)
}

impl LanguageRepair {
    fn apply(&self, strings: &mut Dictionary, language: &str, expansion: bool) -> Result<()> {
        // Only Expansion applies both signs of the elemental stat modifier.
        // Use the short help for the active campaign without changing item data.
        let campaign = self.expansion_only.iter().filter(|_| expansion);
        for (key, text) in self.replace.iter().chain(campaign) {
            let item = strings.get_mut(key).ok_or_else(|| format!("Missing {language}/{key}"))?;
            *item = text.clone().into();
        }
        for (key, text) in &self.add {
            if strings.insert(key.clone(), text.clone().into()).is_some() {
                return Err(format!("Unexpected existing string {language}/{key}").into());
            }
        }
        for (key, [old, new]) in &self.fragments {
            let value = strings.get(key).and_then(Value::as_string)
                .filter(|s| s.contains(old)).ok_or_else(|| format!("Missing phrase {language}/{key}"))?;
            strings.insert(key.clone(), value.replace(old, new).into());
        }
        for (key, words) in &self.words {
            let value = strings.get(key).and_then(Value::as_string).ok_or("Missing word list entry")?;
            let changed = replace_words(value, words).map_err(|e| format!("{language}/{key}: {e}"))?;
            strings.insert(key.clone(), changed.into());
        }
        // Named characters (including Maria in Agramis) were fixed by key
        // above. Translate generic roles only in the leading speaker marker.
        if !self.speakers.is_empty() {
            for (_, value) in strings.iter_mut() {
                let Some(line) = value.as_string().and_then(|s| s.strip_prefix("&@")) else { continue };
                let Some((speaker, rest)) = line.split_once("&@") else { continue };
                if let Some(title) = self.speakers.get(speaker) {
                    *value = Value::String(format!("&@{title}&@{rest}"));
                }
            }
        }
        Ok(())
    }
}

type Tips = BTreeMap<String, BTreeMap<String, [String; 2]>>;

// The Latin dialogue renderer uses the IPA's 330-glyph Arial Narrow bitmap
// font. It silently drops typographic punctuation, including range dividers.
// Only touch the verified in-memory language table. Japanese uses system text.
pub(super) fn bitmap_punctuation(text: &str) -> Option<String> {
    let mut rendered = String::new();
    let mut start = 0;
    for (i, ch) in text.char_indices() {
        let token = match ch {
            '’' | '‘' => "'",
            '„' | '“' | '”' => "\"",
            '–' | '—' => "-",
            '…' => "...",
            _ => continue,
        };
        rendered.push_str(&text[start..i]);
        rendered.push_str(token);
        start = i + ch.len_utf8();
    }
    if start == 0 { return None; }
    rendered.push_str(&text[start..]);
    Some(rendered)
}

#[test]
fn bitmap_labels_keep_ranges_letters_and_game_tokens() {
    let line = "&@$$Assistant$$&@„1–360“ … l’arène %@ %d%%";
    assert_eq!(bitmap_punctuation(line).as_deref(),
        Some("&@$$Assistant$$&@\"1-360\" ... l'arène %@ %d%%"));
    assert!(bitmap_punctuation("Wähle die Fähigkeit von @N · %d/%d").is_none());
}

/// Merge the campaign, gravestone aliases and language repairs before the one
/// binary-plist serialization. Unrecognized stock tables are left untouched.
pub(super) fn localize(
    archive: &mut zip::ZipArchive<std::fs::File>, prefix: &str,
    mut tables: BTreeMap<String, Value>, output: &mut BTreeMap<String, Vec<u8>>,
    expansion: bool, codes: bool, cooldown: Option<bool>,
) -> Result<()> {
    let extra: Option<LocalizationEdits> = if cooldown.is_some() {
        Some(serde_json::from_str(include_str!("expansion_fixes/localizations.json"))?)
    } else { None };
    let tips: Option<Tips> = if expansion && cooldown.is_some() {
        Some(serde_json::from_str(include_str!("expansion_fixes/battle_tips.json"))?)
    } else { None };
    // Handim identifies the target in this line. Correct his portrait and
    // localized name together, never a custom or unrecognized chat catalog.
    let portrait = if !expansion && cooldown.is_some() {
        match archive.by_name(&format!("{prefix}Chats.plist")) {
            Ok(raw) => {
                let bytes = super::read(raw)?;
                (crate::preservation::hex(&crate::preservation::hash(&bytes)) == STOCK_CHATS)
                    .then_some(bytes)
            }
            Err(zip::result::ZipError::FileNotFound) => None,
            Err(error) => return Err(error.into()),
        }
    } else { None };
    let changes: BTreeMap<String, LanguageRepair> =
        serde_json::from_str(include_str!("expansion_fixes/language_repairs.json"))?;
    let unlocked: BTreeMap<String, String> =
        serde_json::from_str(include_str!("expansion_fixes/arena_unlocked.json"))?;
    for (language, hint) in crate::gravestone::PROMPTS {
        let name = format!("{language}.lproj/Localizable.strings");
        let delta = changes.get(language).ok_or("Missing localization patch")?;
        let (mut value, recognized) = if expansion {
            // The campaign builder has already verified the stock resource hash.
            (tables.remove(&name).ok_or("Missing Expansion localization")?, true)
        } else {
            if !codes && cooldown.is_none() { continue; }
            let raw = match archive.by_name(&format!("{prefix}{name}")) {
                Ok(file) => super::read(file)?,
                Err(zip::result::ZipError::FileNotFound) if !codes => continue,
                Err(err) => return Err(err.into()),
            };
            let known = crate::preservation::hex(&crate::preservation::hash(&raw)) == delta.source_sha256;
            if !known && !codes { continue; }
            (Value::from_reader(Cursor::new(raw))?, known)
        };
        let strings = value.as_dictionary_mut().ok_or("Invalid localization")?;
        if let Some(edits) = extra.as_ref().filter(|_| recognized) {
            edit_strings(strings, language, edits, tips.as_ref(), expansion || portrait.is_some())?;
        }
        if let Some(no_wait) = cooldown.filter(|_| recognized) {
            delta.apply(strings, language, expansion)?;
            if no_wait {
                let text = unlocked.get(language).ok_or("Missing arena help")?;
                strings.insert("TournamentTutorialChat1Key".into(), text.clone().into());
            }
        }
        if codes {
            for (original,alias) in [("MonsterJoin","GravestoneJoin"), ("SpiritTotem","GravestoneTotem")] {
                let format = strings.get(&format!("Renderable{original}NameKey"))
                    .ok_or("Missing localized pickup name")?.clone();
                strings.insert(format!("Renderable{alias}NameKey"), format);
            }
            let question = "DI.DIQuestionChatKey";
            let prompt = strings.get(question).and_then(Value::as_string).ok_or("Missing gravestone question")?;
            strings.insert(question.into(), format!("{prompt} {hint}").into());
        }
        if recognized && cooldown.is_some() && language != "ja" {
            for (_, entry) in strings.iter_mut() {
                if let Some(text) = entry.as_string().and_then(bitmap_punctuation) {
                    *entry = Value::String(text);
                }
            }
        }
        output.insert(name,encode(&value)?);
    }
    if cooldown.is_some() && (expansion || portrait.is_some()) && !output.is_empty() {
        let name = format!("{prefix}woosh.m4a");
        if !archive.file_names().any(|entry| entry.eq_ignore_ascii_case(&name)) {
            menu_swipe::supply(output)?;
        }
    }
    if let Some(raw) = portrait.filter(|_| !output.is_empty()) {
        let mut chats = Value::from_reader(Cursor::new(raw))?;
        correct_portrait(&mut chats)?;
        output.insert("Chats.plist".into(), encode(&chats)?);
    }
    if !tables.is_empty() { return Err("Unhandled campaign localization".into()); }
    Ok(())
}

#[path = "expansion_fixes/menu_swipe.rs"]
mod menu_swipe;

const STOCK_CHATS: &str = "904fb27cf82df337b181da07e628631a3e86731e99e989d346574f32fa17ef99";

fn correct_portrait(chats: &mut Value) -> Result<()> {
    let portraits = chats.as_dictionary_mut()
        .and_then(|quests| quests.get_mut("Quests")).and_then(Value::as_dictionary_mut)
        .and_then(|quests| quests.get_mut("FindBabeStart1Chat")).and_then(Value::as_dictionary_mut)
        .and_then(|chat| chat.get_mut("images")).and_then(Value::as_array_mut)
        .ok_or("Missing Handim dialogue portraits")?;
    if portraits.get(4).and_then(Value::as_string) != Some("$$AssistantImage$$")
        || portraits.get(2).and_then(Value::as_string) != Some("Handim.png") {
        return Err("Unexpected Handim portrait order".into());
    }
    portraits[4] = "Handim.png".into();
    Ok(())
}

fn edit_strings(
    strings: &mut Dictionary,
    language: &str,
    edits: &LocalizationEdits,
    tips: Option<&Tips>,
    handim: bool,
) -> Result<()> {
    if matches!(language, "es" | "fr") {
        let first = "StrangeArkadionStart4Chat1Key";
        let second = "StrangeArkadionStart4Chat2Key";
        let first_line = strings.get(first).ok_or(first)?.clone();
        let second_line = strings.get(second).ok_or(second)?.clone();
        strings.insert(first.into(), second_line);
        strings.insert(second.into(), first_line);
    }
    if handim && matches!(language, "de" | "fr") {
        let key = "FindBabeStart1Chat5Key";
        let line = strings.get(key).and_then(Value::as_string)
            .and_then(|line| line.strip_prefix("&@$$Assistant$$&@")).ok_or(key)?;
        strings.insert(key.into(), format!("&@Handim&@{line}").into());
    }
    for (key, translations) in &edits.replace {
        // Only corrections unrelated to Expansion battle rules and resources
        // are shared with the stock campaign.
        if tips.is_none() && !matches!(key.as_str(),
            "DefendWallCompleteChat1Key" | "CasperWelcomeChat1Key" | "NarvenChat1Key"
            | "FirstEncounterChat1Key" | "DI.DIRightAnswerChatKey" | "PadeChat1Key"
            | "PadeChat2Key" | "TavernQuestsAllFinishedChatKey" | "NoReplacementMembersTitleKey"
            | "NoReplacementMembersMessageKey" | "KnockbackKey" | "RemoveOnTurnEndKey"
            | "NumberEnemyTargetsFormatKey" | "DamageMatchingElementsAbilityComponentKey"
            | "StunKey" | "StunEffectFormatKey" | "DeathTriggerAllMessageKey"
            // Stock RemoveOnHurt also consumes a blocked hit before HP loss.
            | "RemoveOnHurtKey" | "RemoveOnHurtXTimesFormatKey"
        ) { continue; }
        if let Some(text) = translations.get(language) {
            if !strings.contains_key(key) {
                return Err(format!("Missing original localized string {language}/{key}").into());
            }
            strings.insert(key.clone(), text.clone().into());
        }
    }
    let Some(tips) = tips else { return Ok(()) };
    for (key, translations) in &edits.add {
        if strings.contains_key(key) {
            return Err(format!("Localized string already present {language}/{key}").into());
        }
        let text = translations.get(language).ok_or("Missing repair translation")?;
        strings.insert(key.clone(), text.clone().into());
    }
    strings.insert(
        "Generic.QuestLimitReachedChatKey".into(),
        strings["TavernQuestsFullChatKey"].clone(),
    );
    for (number, translations) in tips {
        if let Some([title, message]) = translations.get(language) {
            for (kind, text) in [("Title", title), ("Message", message)] {
                let key = format!("BattleLostHint{number}{kind}Key");
                if !strings.contains_key(&key) {
                    return Err(format!("Missing original localized tip {language}/{key}").into());
                }
                strings.insert(key, text.clone().into());
            }
        }
    }
    Ok(())
}

fn encode(value: &Value) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    value.to_writer_binary(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn mount(ipa: &Path, overlay: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(ipa)?)?;
    let prefix = archive.file_names().find(|name| name.starts_with("Payload/")
        && name.ends_with(".app/overworld.tmx") && name.split('/').count() == 3)
        .ok_or("Missing Hunter Island map")?.trim_end_matches("overworld.tmx").to_owned();
    let mut original = |name: &str| -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        archive.by_name(&format!("{prefix}{name}"))?.read_to_end(&mut bytes)?;
        Ok(bytes)
    };

    // Keep an unmodified terrain reference in the in-memory mount. The
    // overview uses it to distinguish edited shorelines from stock artwork.
    overlay.insert("HunterOverviewBase.tmx".into(), original("overworld.tmx")?);

    let mut chats = Value::from_reader(Cursor::new(
        overlay.get("Chats.plist").ok_or("Missing Expansion dialogue catalog")?,
    ))?;
    correct_portrait(&mut chats)?;
    overlay.insert("Chats.plist".into(), encode(&chats)?);

    let mut executable = original(EXECUTABLE)?;
    patch_executable(&mut executable)?;
    overlay.insert(EXECUTABLE.into(), executable);
    // The tournament close button is localized after decoding its NIB, so
    // translated titles no longer need to fit a six-byte archive field.
    Ok(())
}
