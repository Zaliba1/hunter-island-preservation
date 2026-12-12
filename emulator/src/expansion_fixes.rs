/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Hunter Island repairs mounted by Zalibas Expansion.

use plist::{Dictionary, Value};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Translations = BTreeMap<String, BTreeMap<String, String>>;

const LANGUAGES: [&str; 6] = ["en", "de", "es", "fr", "it", "ja"];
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

fn edit_strings(
    strings: &mut Dictionary,
    language: &str,
    edits: &LocalizationEdits,
    tips: &BTreeMap<String, BTreeMap<String, [String; 2]>>,
) -> Result<()> {
    if matches!(language, "es" | "fr") {
        let first = "StrangeArkadionStart4Chat1Key";
        let second = "StrangeArkadionStart4Chat2Key";
        let first_line = strings.get(first).ok_or(first)?.clone();
        let second_line = strings.get(second).ok_or(second)?.clone();
        strings.insert(first.into(), second_line);
        strings.insert(second.into(), first_line);
    }
    if matches!(language, "de" | "fr") {
        let key = "FindBabeStart1Chat5Key";
        let line = strings.get(key).and_then(Value::as_string)
            .and_then(|line| line.strip_prefix("&@$$Assistant$$&@")).ok_or(key)?;
        strings.insert(key.into(), format!("&@Handim&@{line}").into());
    }
    for (key, translations) in &edits.replace {
        if let Some(text) = translations.get(language) {
            if !strings.contains_key(key) {
                return Err(format!("Missing original localized string {language}/{key}").into());
            }
            strings.insert(key.clone(), text.clone().into());
        }
    }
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

    let edits = serde_json::from_str(include_str!("expansion_fixes/localizations.json"))?;
    let tips = serde_json::from_str(include_str!("expansion_fixes/battle_tips.json"))?;
    for language in LANGUAGES {
        let name = format!("{language}.lproj/Localizable.strings");
        let mut value = Value::from_reader(Cursor::new(
            overlay.get(&name).ok_or("Missing Expansion localization")?,
        ))?;
        edit_strings(value.as_dictionary_mut().ok_or("Invalid localization")?,
            language, &edits, &tips)?;
        overlay.insert(name, encode(&value)?);
    }
    let mut chats = Value::from_reader(Cursor::new(
        overlay.get("Chats.plist").ok_or("Missing Expansion dialogue catalog")?,
    ))?;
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
    overlay.insert("Chats.plist".into(), encode(&chats)?);

    let mut executable = original(EXECUTABLE)?;
    patch_executable(&mut executable)?;
    overlay.insert(EXECUTABLE.into(), executable);
    for device in ["ipad", "iphone"] {
        for variant in ["runtime", "objects"] {
            let name = format!("TournamentPrizeListViewController~{device}.nib/{variant}.nib");
            let mut nib = original(&name)?;
            // NIBArchive inline UTF-8 property value, with its original length.
            replace_once(&mut nib, b"\x86Button", b"\x86Close ")?;
            overlay.insert(name, nib);
        }
    }
    Ok(())
}
